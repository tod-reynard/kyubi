// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What stands in for a settings file, or a part of one, that cannot be read
//! ([configuration.md, What cannot be read](../../../docs/configuration.md#what-cannot-be-read),
//! D147): files on disk, read by the store and resolved. Expected values come
//! from that section's table.

use std::path::{Path, PathBuf};

use kyubi_core::egress::NetworkPolicy;
use kyubi_core::network::EnvFindings;
use kyubi_core::settings::{Facts, JoinRule, Membership, RoomFacts, SpaceGraph};
use kyubi_settings::edit::EditOp;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{
    AccountInfo, Context, FileId, Inspection, Options, Origin, Place, Settings,
};
use kyubi_settings::write::{Edit, Target};
use serde_json::{Value, json};

const ACCT: &str = "acct-a";
const ROOM: &str = "!r:example.org";
const TOR: &str = "network.require_tor";
const CAPTURE: &str = "privacy.screen_capture.exclude";
const AUTOLOAD: &str = "privacy.media.autoload";
const RECEIPTS: &str = "privacy.receipts.public";

fn config(test: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("kyubi-settings-unread")
        .join(test);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("the old directory goes");
    }
    for (file, text) in files {
        write(&dir, file, text);
    }
    dir
}

fn write(dir: &Path, file: &str, text: &str) {
    let path = dir.join(file);
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("directories");
    std::fs::write(path, text).expect("the file is written");
}

/// The store over `dir`, with one account in the profile `work`.
fn load(dir: &Path) -> Settings {
    let mut settings = Settings::load(Options {
        config: dir.to_owned(),
        machine_policy: None,
        env: EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Jsonc,
    })
    .expect("the store loads");
    settings.set_account(
        ACCT,
        AccountInfo {
            profile: "work".to_owned(),
            network: NetworkPolicy::Direct,
        },
    );
    settings
}

fn account<'a>() -> Context<'a> {
    Context::Account {
        account: ACCT,
        place: Place::Account,
    }
}

fn inspect(settings: &Settings, cx: &Context<'_>, key: &str) -> Inspection {
    settings
        .stack(cx)
        .expect("the stack builds")
        .inspect(key)
        .expect("the key inspects")
}

fn value(settings: &Settings, key: &str) -> Value {
    inspect(settings, &account(), key).value
}

/// The value in one room, a direct chat or not.
fn in_room(settings: &Settings, key: &str, direct: bool) -> Value {
    let graph = SpaceGraph {
        rooms: vec![RoomFacts {
            id: ROOM.as_bytes().to_vec(),
            joined_space: false,
            children: Vec::new(),
            child_level: 50,
            parents: Vec::new(),
            settings_parent: None,
        }],
    };
    let cx = Context::Account {
        account: ACCT,
        place: Place::Room {
            id: ROOM,
            facts: Facts {
                direct,
                encrypted: false,
                join_rule: JoinRule::Invite,
                membership: Membership::Join,
                low_priority: false,
                favourite: false,
                thread: false,
            },
            graph: &graph,
        },
    };
    inspect(settings, &cx, key).value
}

/// Every way a whole profile file cannot be read puts its safest values in
/// force, where the file missing puts none; a setting without a safety order
/// keeps the broader value; and the report says which layer was lost.
#[test]
fn a_profile_file_that_cannot_be_read_counts_as_the_safest() {
    const APPLICATION: &str = r#"{ "network.require_tor": false, "privacy.screen_capture.exclude": false, "composer.send_key": "ctrl-enter" }"#;
    let broken: [(&str, &[(&str, &str)]); 5] = [
        ("syntax", &[("profiles/work/settings.jsonc", "{")]),
        ("no-object", &[("profiles/work/settings.jsonc", "[]")]),
        (
            "two-files",
            &[
                ("profiles/work/settings.jsonc", "{}"),
                ("profiles/work/settings.toml", ""),
            ],
        ),
        (
            "two-documents",
            &[(
                "profiles/work/settings.yaml",
                "composer.confirm_send: true\n---\nnetwork.require_tor: true\n",
            )],
        ),
        ("toml", &[("profiles/work/settings.toml", "network = ")]),
    ];
    for (test, files) in broken {
        let dir = config(test, files);
        write(&dir, "settings.jsonc", APPLICATION);
        let settings = load(&dir);
        assert_eq!(value(&settings, TOR), json!(true), "{test}");
        assert_eq!(value(&settings, CAPTURE), json!(true), "{test}");
        assert_eq!(value(&settings, "composer.send_key"), json!("ctrl-enter"));
        let lost = FileId::Profile("work".to_owned());
        assert_eq!(settings.unread_files().collect::<Vec<_>>(), [&lost]);
        let report = inspect(&settings, &account(), TOR);
        let marks: Vec<_> = report
            .layers
            .iter()
            .map(|l| (l.origin.clone(), l.unread))
            .collect();
        assert_eq!(
            marks,
            [
                (Origin::Application, false),
                (Origin::Profile("work".to_owned()), true)
            ],
            "{test}"
        );
        // Another profile's accounts are not affected.
        let window = Context::Window { profile: "default" };
        assert_eq!(inspect(&settings, &window, TOR).value, json!(false));
    }
    let dir = config("not-text", &[("settings.jsonc", APPLICATION)]);
    std::fs::create_dir_all(dir.join("profiles/work")).expect("a directory");
    std::fs::write(dir.join("profiles/work/settings.jsonc"), [0xff, 0xfe]).expect("bytes");
    assert_eq!(value(&load(&dir), TOR), json!(true));

    for (test, files) in [
        ("missing", &[][..]),
        ("empty", &[("profiles/work/settings.jsonc", "")][..]),
        (
            "empty-yaml",
            &[("profiles/work/settings.yaml", "# none\n")][..],
        ),
        ("empty-toml", &[("profiles/work/settings.toml", "")][..]),
    ] {
        let dir = config(test, files);
        write(&dir, "settings.jsonc", APPLICATION);
        let settings = load(&dir);
        assert_eq!(value(&settings, TOR), json!(false), "{test}");
        assert_eq!(value(&settings, CAPTURE), json!(false), "{test}");
        assert_eq!(settings.unread_files().count(), 0, "{test}");
    }
}

/// A narrower file that was read overrides a lost broader one where the
/// setting's merge kind lets it, and a policy file pins as always; a policy
/// file that is lost pins the safest value.
#[test]
fn a_lost_layer_keeps_its_place() {
    let dir = config(
        "place",
        &[
            ("settings.jsonc", "{"),
            (
                "profiles/work/settings.jsonc",
                r#"{ "network.require_tor": false, "privacy.screen_capture.exclude": false }"#,
            ),
        ],
    );
    let settings = load(&dir);
    assert_eq!(value(&settings, CAPTURE), json!(false), "replace");
    assert_eq!(value(&settings, TOR), json!(true), "tighten-only");
    write(&dir, "policy.jsonc", r#"{ "network.require_tor": false }"#);
    assert_eq!(value(&load(&dir), TOR), json!(false), "the policy pins");
    write(&dir, "policy.jsonc", "{");
    let locked = load(&dir);
    let report = inspect(&locked, &account(), CAPTURE);
    assert_eq!(report.value, json!(true));
    assert!(report.locked);
}

/// One setting that cannot be read counts as the safest in its own layer,
/// and the settings beside it keep their values.
#[test]
fn a_key_that_cannot_be_read_counts_as_the_safest() {
    for (test, tor) in [
        ("key-type", r#""network.require_tor": "true""#),
        ("key-null", r#""network.require_tor": null"#),
        (
            "key-twice",
            r#""network.require_tor": false, "network": { "require_tor": false }"#,
        ),
        ("key-inside", r#""network.require_tor.on": false"#),
        ("key-group", r#""network": true"#),
    ] {
        let dir = config(
            test,
            &[(
                "profiles/work/settings.jsonc",
                &format!(r#"{{ {tor}, "privacy.receipts.public": true }}"#),
            )],
        );
        let settings = load(&dir);
        assert_eq!(value(&settings, TOR), json!(true), "{test}");
        assert_eq!(value(&settings, RECEIPTS), json!(true), "{test}");
    }
    // An account may not require Tor, so what its file says of it was never
    // in force; nor was a setting no kyubi has.
    let dir = config(
        "key-ignored",
        &[(
            "accounts/acct-a/settings.jsonc",
            r#"{ "network.require_tor": "true", "network.require_torr": true }"#,
        )],
    );
    assert_eq!(value(&load(&dir), TOR), json!(false));
}

/// A lost account file, table, pin or condition block counts as the safest
/// where it would have applied, and nowhere else.
#[test]
fn a_lost_room_table_or_block_counts_as_the_safest_where_it_applies() {
    let all = r#""privacy.media.autoload": "all""#;
    let room = |tables: &str| format!(r"{{ {all}, {tables} }}");
    let cases = [
        ("room-list", room(r#""rooms": []"#)),
        ("room-lists", room(r#""rooms": {}, "rooms": {}"#)),
        (
            "room-table",
            room(&format!(r#""rooms": {{ "{ROOM}": 1 }}"#)),
        ),
        (
            "room-twice",
            room(&format!(r#""rooms": {{ "{ROOM}": {{}}, "{ROOM}": {{}} }}"#)),
        ),
        (
            "room-pin",
            room(&format!(
                r#""rooms": {{ "{ROOM}": {{ "settings_parent": 1, {all} }} }}"#
            )),
        ),
        (
            "room-pins",
            room(&format!(
                r#""rooms": {{ "{ROOM}": {{ "settings_parent": "!s:example.org", "settings_parent": "!t:example.org" }} }}"#
            )),
        ),
    ];
    for (test, text) in &cases {
        let dir = config(test, &[("accounts/acct-a/settings.jsonc", text)]);
        let settings = load(&dir);
        assert_eq!(
            in_room(&settings, AUTOLOAD, false),
            json!("never"),
            "{test}"
        );
        assert_eq!(value(&settings, AUTOLOAD), json!("all"), "{test}");
    }
    for (test, blocks) in [
        ("block-type", r#""[dm]": 1"#),
        ("block-twice", r#""[dm]": {}, "[dm]": {}"#),
    ] {
        let dir = config(test, &[("accounts/acct-a/settings.jsonc", &room(blocks))]);
        let settings = load(&dir);
        assert_eq!(in_room(&settings, AUTOLOAD, true), json!("never"), "{test}");
        assert_eq!(in_room(&settings, AUTOLOAD, false), json!("all"), "{test}");
    }
    // The whole account file: a room of the account, and the account.
    let dir = config(
        "account",
        &[
            ("settings.jsonc", &format!("{{ {all} }}")),
            ("accounts/acct-a/settings.jsonc", "{"),
        ],
    );
    let settings = load(&dir);
    assert_eq!(in_room(&settings, AUTOLOAD, false), json!("never"));
    assert_eq!(value(&settings, AUTOLOAD), json!("never"));
}

/// A base profile the chain names and does not reach counts as the safest,
/// below the chain's root; `default`'s `extends` and a cycle lose nothing.
#[test]
fn a_lost_base_profile_counts_as_the_safest() {
    let loose = r#""network.require_tor": false, "privacy.screen_capture.exclude": false"#;
    for (test, extends) in [
        ("base-missing", r#""extends": "gone""#),
        ("base-type", r#""extends": 5"#),
        (
            "base-twice",
            r#""extends": "default", "extends": "default""#,
        ),
    ] {
        let dir = config(
            test,
            &[("profiles/work/settings.jsonc", &format!("{{ {extends} }}"))],
        );
        let settings = load(&dir);
        let report = inspect(&settings, &account(), TOR);
        assert_eq!(report.value, json!(true), "{test}");
        assert_eq!(report.layers.len(), 1, "{test}");
        assert_eq!(report.layers[0].origin, Origin::LostBase, "{test}");
        assert!(report.layers[0].unread, "{test}");
        // The profile's own values keep their place above the lost base.
        write(
            &dir,
            "profiles/work/settings.jsonc",
            &format!("{{ {extends}, {loose} }}"),
        );
        let settings = load(&dir);
        assert_eq!(value(&settings, CAPTURE), json!(false), "{test}");
        assert_eq!(value(&settings, TOR), json!(true), "{test}");
    }
    for (test, files) in [
        (
            "base-cycle",
            [
                ("profiles/work/settings.jsonc", r#"{ "extends": "other" }"#),
                ("profiles/other/settings.jsonc", r#"{ "extends": "work" }"#),
            ],
        ),
        (
            "base-default",
            [
                (
                    "profiles/work/settings.jsonc",
                    r#"{ "extends": "default" }"#,
                ),
                ("profiles/default/settings.jsonc", r#"{ "extends": 5 }"#),
            ],
        ),
    ] {
        let dir = config(test, &files);
        assert_eq!(value(&load(&dir), TOR), json!(false), "{test}");
    }
    // Nine profiles, each the next one's base: the ninth is lost.
    let names = ["work", "b", "c", "d", "e", "f", "g", "h", "i"];
    let dir = config("base-ninth", &[]);
    for pair in names.windows(2) {
        let [name, base] = pair else { continue };
        write(
            &dir,
            &format!("profiles/{name}/settings.jsonc"),
            &format!(r#"{{ "extends": "{base}", "privacy.receipts.public": true }}"#),
        );
    }
    write(&dir, "profiles/i/settings.jsonc", "{}");
    let settings = load(&dir);
    assert_eq!(settings.profile_chain("work").len(), 8);
    assert_eq!(value(&settings, TOR), json!(true));
    assert_eq!(
        value(&settings, RECEIPTS),
        json!(true),
        "above the lost base"
    );
    let eight = Context::Window { profile: "b" };
    assert_eq!(inspect(&settings, &eight, TOR).value, json!(false));
}

/// While kyubi runs, a file that stops parsing keeps its last good values;
/// one that never parsed has none, and is read once it is repaired.
#[test]
fn a_file_that_stops_parsing_keeps_its_last_good_values() {
    let file = "profiles/work/settings.jsonc";
    let dir = config(
        "reload",
        &[(file, r#"{ "privacy.receipts.public": true }"#)],
    );
    let mut settings = load(&dir);
    for broken in ["{", "{ \"privacy"] {
        write(&dir, file, broken);
        settings.reload().expect("reloads");
        assert_eq!(value(&settings, RECEIPTS), json!(true));
        assert_eq!(value(&settings, TOR), json!(false));
        assert_eq!(settings.unread_files().count(), 0);
    }
    let mut settings = load(&dir);
    assert_eq!(value(&settings, TOR), json!(true));
    settings.reload().expect("reloads");
    assert_eq!(value(&settings, TOR), json!(true), "still never read");
    write(&dir, file, "{}");
    settings.reload().expect("reloads");
    assert_eq!(value(&settings, TOR), json!(false));
}

/// A write starts from what the file holds: a stand-in is never saved, and
/// setting a key that could not be read repairs it.
#[test]
fn a_write_never_saves_a_stand_in() {
    let file = "profiles/work/settings.jsonc";
    let dir = config(
        "write",
        &[(
            file,
            r#"{ "privacy.screen_capture.exclude": "yes", "network.require_tor": 1 }"#,
        )],
    );
    let mut settings = load(&dir);
    assert_eq!(value(&settings, CAPTURE), json!(true));
    settings
        .write(&Edit {
            target: Target::Profile("work".to_owned()),
            condition: None,
            key: CAPTURE.to_owned(),
            op: EditOp::Set(json!(false)),
        })
        .expect("the value is written");
    assert_eq!(value(&settings, CAPTURE), json!(false));
    assert_eq!(value(&settings, TOR), json!(true), "still not read");
    let text = std::fs::read_to_string(dir.join(file)).expect("the file");
    assert!(text.contains(r#""network.require_tor": 1"#), "{text}");
    assert!(!text.contains("true"), "{text}");
}
