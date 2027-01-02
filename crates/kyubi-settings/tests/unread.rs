// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What stands in for a settings file, or a part of one, that cannot be read
//! ([configuration.md, What cannot be read](../../../docs/configuration.md#what-cannot-be-read),
//! D147): files on disk, read by the store and resolved. Expected values come
//! from that section's table.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use kyubi_core::egress::NetworkPolicy;
use kyubi_core::network::EnvFindings;
use kyubi_core::settings::{
    Facts, JoinRule, Membership, ParentEvent, RoomFacts, SpaceGraph, System,
};
use kyubi_settings::accounts::MemoryVault;
use kyubi_settings::edit::EditOp;
use kyubi_settings::read::Severity;
use kyubi_settings::rooms::RoomsText;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{
    AccountInfo, Context, FileId, Inspection, Options, Origin, Place, Settings,
};
use kyubi_settings::write::{Edit, Target, WriteError};
use serde_json::{Value, json};

const ACCT: &str = "acct-a";
const ROOM: &str = "!r:example.org";
const TOR: &str = "network.tor.required";
const CAPTURE: &str = "privacy.screen_capture.exclude";
const AUTOLOAD: &str = "privacy.media.autoload";
const TYPING: &str = "privacy.activity.typing_notices";
const SPACE: &str = "!s:example.org";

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
    settings
        .open_accounts(Arc::new(MemoryVault::default()))
        .expect("the accounts open");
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
                os: System::Linux,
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
    const APPLICATION: &str = r#"{ "network.tor.required": false, "privacy.screen_capture.exclude": false, "writing.composer.send_key": "ctrl-enter" }"#;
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
                "writing.composer.confirm_send: true\n---\nnetwork.tor.required: true\n",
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
        assert_eq!(
            value(&settings, "writing.composer.send_key"),
            json!("ctrl-enter")
        );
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
                r#"{ "network.tor.required": false, "privacy.screen_capture.exclude": false }"#,
            ),
        ],
    );
    let settings = load(&dir);
    assert_eq!(value(&settings, CAPTURE), json!(false), "replace");
    assert_eq!(value(&settings, TOR), json!(true), "tighten-only");
    // The value of the one is the file's that was read, of the other the
    // lost file's.
    assert!(!inspect(&settings, &account(), CAPTURE).stands_in());
    assert!(inspect(&settings, &account(), TOR).stands_in());
    write(&dir, "policy.jsonc", r#"{ "network.tor.required": false }"#);
    assert_eq!(value(&load(&dir), TOR), json!(false), "the policy pins");
    write(&dir, "policy.jsonc", "{");
    let locked = load(&dir);
    let report = inspect(&locked, &account(), CAPTURE);
    assert_eq!(report.value, json!(true));
    assert!(report.locked);
    assert!(report.stands_in());
}

/// Where the core names no safest value, the store says that a value was
/// lost, for the setting alone, for a whole file and for nothing else.
#[test]
fn a_value_that_nothing_stands_in_for_is_lost() {
    const APART: &str = "privacy.timing.apart";
    let good = r#"{ "privacy.timing.apart": [["a", "b"]], "network.tor.required": 7 }"#;
    let one = r#"{ "privacy.timing.apart": 7, "network.tor.required": true }"#;
    for (text, lost) in [(good, false), (one, true), ("{", true), ("{}", false)] {
        let dir = config("lost", &[("settings.jsonc", text)]);
        let settings = load(&dir);
        let stack = settings.stack(&account()).expect("a stack");
        assert_eq!(stack.is_lost(APART), lost, "{text}");
        assert!(!stack.is_lost(TOR), "{text}: a value stands in for it");
    }
    // A profile's file can't set it, so nothing of it is lost with that.
    let files = [
        ("settings.jsonc", good),
        ("profiles/work/settings.jsonc", "{"),
    ];
    let settings = load(&config("lost_elsewhere", &files));
    assert!(!settings.stack(&account()).expect("a stack").is_lost(APART));
}

/// What the accounts delete by has no answer where a file may have set it and
/// could not be read: neither the default nor a broader layer's value stands in,
/// since what those had deleted would not come back with the file (D894).
#[test]
fn nothing_answers_for_a_lost_setting_that_deletes() {
    const KEYS: [&str; 3] = [
        "messages.search.history",
        "messages.search.delete_after",
        "messages.search.max_disk",
    ];
    let keys = KEYS.map(ToOwned::to_owned);
    let facts = Facts {
        os: System::Linux,
        direct: false,
        encrypted: false,
        join_rule: JoinRule::Invite,
        membership: Membership::Join,
        low_priority: false,
        favourite: false,
        thread: false,
    };
    let answers = |test: &str, files: &[(&str, &str)]| {
        let mut settings = load(&config(test, files));
        settings
            .set_rooms(ACCT, RoomsText::Text("{}".to_owned()))
            .expect("the store takes it");
        let graph = SpaceGraph { rooms: Vec::new() };
        let of_account = settings.account_values(ACCT, &keys);
        let of_room = KEYS.map(|key| {
            let mut found = settings.in_rooms(ACCT, &[(ROOM, facts)], &graph, key);
            found.remove(0).map(|found| found.value)
        });
        assert_eq!(of_account, of_room, "{test}");
        of_room
    };
    let good = r#"{ "messages.search.delete_after": "30-days", "messages.search.max_disk": 50 }"#;
    let read = [json!("ask"), json!("30-days"), json!(50)].map(Some);
    let profile = "profiles/work/settings.jsonc";
    assert_eq!(answers("deletes-read", &[(profile, good)]), read);
    assert_eq!(
        answers("deletes-lost", &[(profile, "{")]),
        [None, None, None]
    );
    let files = [("settings.jsonc", "{"), (profile, good)];
    assert_eq!(answers("deletes-above", &files), [None, None, None]);
    let one = r#"{ "messages.search.delete_after": 30, "messages.search.max_disk": 50 }"#;
    let one = answers("deletes-one", &[(profile, one)]);
    assert_eq!(one, [Some(json!("ask")), None, Some(json!(50))]);

    // What the room itself says may be lost alone.
    let mut settings = load(&config("deletes-room", &[(profile, good)]));
    settings
        .set_rooms(ACCT, RoomsText::Unread)
        .expect("the store takes it");
    let graph = SpaceGraph { rooms: Vec::new() };
    assert_eq!(
        settings.room_values(ACCT, ROOM, facts, &graph, &keys),
        [None, None, Some(json!(50))]
    );
}

/// One setting that cannot be read counts as the safest in its own layer,
/// and the settings beside it keep their values.
#[test]
fn a_key_that_cannot_be_read_counts_as_the_safest() {
    for (test, tor) in [
        ("key-type", r#""network.tor.required": "true""#),
        ("key-null", r#""network.tor.required": null"#),
        (
            "key-twice",
            r#""network.tor.required": false, "network": { "tor.required": false }"#,
        ),
        ("key-inside", r#""network.tor.required.on": false"#),
        ("key-group", r#""network": true"#),
    ] {
        let dir = config(
            test,
            &[(
                "profiles/work/settings.jsonc",
                &format!(r#"{{ {tor}, "privacy.activity.typing_notices": true }}"#),
            )],
        );
        let settings = load(&dir);
        assert_eq!(value(&settings, TOR), json!(true), "{test}");
        assert_eq!(value(&settings, TYPING), json!(true), "{test}");
    }
    // An account may not require Tor, so what its file says of it was never
    // in force; nor was a setting no kyubi has.
    let dir = config(
        "key-ignored",
        &[(
            "accounts/acct-a/settings.jsonc",
            r#"{ "network.tor.required": "true", "network.require_torr": true }"#,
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
    let loose = r#""network.tor.required": false, "privacy.screen_capture.exclude": false"#;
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
            &format!(r#"{{ "extends": "{base}", "privacy.activity.typing_notices": true }}"#),
        );
    }
    write(&dir, "profiles/i/settings.jsonc", "{}");
    let settings = load(&dir);
    assert_eq!(settings.profile_chain("work").len(), 8);
    assert_eq!(value(&settings, TOR), json!(true));
    assert_eq!(value(&settings, TYPING), json!(true), "above the lost base");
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
        &[(file, r#"{ "privacy.activity.typing_notices": true }"#)],
    );
    let mut settings = load(&dir);
    for broken in ["{", "{ \"privacy"] {
        write(&dir, file, broken);
        settings.reload().expect("reloads");
        assert_eq!(value(&settings, TYPING), json!(true));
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
            r#"{ "privacy.screen_capture.exclude": "yes", "network.tor.required": 1 }"#,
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
    assert!(text.contains(r#""network.tor.required": 1"#), "{text}");
    assert!(!text.contains("true"), "{text}");
}

/// The value in [`ROOM`], which is in [`SPACE`], or in the space itself.
fn under_space(settings: &Settings, key: &str, space_itself: bool) -> Value {
    let room = |id: &str, joined_space, children, parents| RoomFacts {
        id: id.as_bytes().to_vec(),
        joined_space,
        children,
        child_level: 50,
        parents,
        settings_parent: None,
    };
    let child = ROOM.as_bytes().to_vec();
    let parent = ParentEvent {
        parent: SPACE.as_bytes().to_vec(),
        canonical: true,
        sender_level: 100,
    };
    let graph = SpaceGraph {
        rooms: vec![
            room(ROOM, false, Vec::new(), vec![parent]),
            room(SPACE, true, vec![child], Vec::new()),
        ],
    };
    let facts = Facts {
        os: System::Linux,
        direct: false,
        encrypted: false,
        join_rule: JoinRule::Invite,
        membership: Membership::Join,
        low_priority: false,
        favourite: false,
        thread: false,
    };
    let place = if space_itself {
        Place::Space {
            id: SPACE,
            facts,
            graph: &graph,
        }
    } else {
        Place::Room {
            id: ROOM,
            facts,
            graph: &graph,
        }
    };
    let cx = Context::Account {
        account: ACCT,
        place,
    };
    inspect(settings, &cx, key).value
}

/// A lost space table counts as the safest in the space and in its rooms,
/// and a lost block or key of a room's or a space's table as the safest
/// there.
#[test]
fn a_lost_space_table_counts_as_the_safest_in_its_rooms() {
    let all = r#""privacy.media.autoload": "all""#;
    // The space's table reaches its room, and an empty one changes nothing.
    for (test, own, there) in [
        (
            "space-read",
            r#""privacy.media.autoload": "never""#,
            "never",
        ),
        ("space-empty", "", "all"),
    ] {
        let text = format!(r#"{{ {all}, "spaces": {{ "{SPACE}": {{ {own} }} }} }}"#);
        let dir = config(test, &[("accounts/acct-a/settings.jsonc", &text)]);
        let settings = load(&dir);
        for space_itself in [false, true] {
            let value = under_space(&settings, AUTOLOAD, space_itself);
            assert_eq!(value, json!(there), "{test} {space_itself}");
        }
    }

    let table = |inner: &str| format!(r#"{{ {all}, "spaces": {{ {inner} }} }}"#);
    for (test, text) in [
        ("space-list", format!(r#"{{ {all}, "spaces": [] }}"#)),
        (
            "space-lists",
            format!(r#"{{ {all}, "spaces": {{}}, "spaces": {{}} }}"#),
        ),
        ("space-table", table(&format!(r#""{SPACE}": 1"#))),
        (
            "space-twice",
            table(&format!(r#""{SPACE}": {{}}, "{SPACE}": {{}}"#)),
        ),
        (
            "space-pin",
            table(&format!(r#""{SPACE}": {{ "settings_parent": 1 }}"#)),
        ),
        (
            "space-key",
            table(&format!(
                r#""{SPACE}": {{ "privacy.media.autoload": "sometimes" }}"#
            )),
        ),
        ("space-file", "{".to_owned()),
    ] {
        let dir = config(test, &[("accounts/acct-a/settings.jsonc", &text)]);
        let settings = load(&dir);
        for space_itself in [false, true] {
            let value = under_space(&settings, AUTOLOAD, space_itself);
            assert_eq!(value, json!("never"), "{test} {space_itself}");
        }
    }
    for (test, inner) in [
        ("room-block", r#""[dm]": 1"#),
        (
            "room-block-key",
            r#""[dm]": { "privacy.media.autoload": 1 }"#,
        ),
    ] {
        let text = format!(r#"{{ {all}, "rooms": {{ "{ROOM}": {{ {inner} }} }} }}"#);
        let dir = config(test, &[("accounts/acct-a/settings.jsonc", &text)]);
        let settings = load(&dir);
        assert_eq!(in_room(&settings, AUTOLOAD, true), json!("never"), "{test}");
        assert_eq!(in_room(&settings, AUTOLOAD, false), json!("all"), "{test}");
    }
}

/// Where one of a setting's places was read and another was lost, the lost
/// one counts.
#[test]
fn a_value_read_beside_a_lost_one_does_not_hold() {
    let dir = config(
        "beside",
        &[(
            "profiles/work/settings.jsonc",
            r#"{ "network.tor.required": false, "network.tor.required.on": 1 }"#,
        )],
    );
    assert_eq!(value(&load(&dir), TOR), json!(true));
}

/// A profile chain that is cut says why on the `extends` it is cut at, and
/// counts among the unread files where a base is lost.
#[test]
fn a_cut_profile_chain_says_so() {
    let chain = |settings: &Settings, name: &str| {
        let file = settings
            .file(&FileId::Profile(name.to_owned()))
            .expect("the profile's file");
        let mut found = file
            .diagnostics
            .iter()
            .filter(|d| d.code == "extends-chain");
        let first = found
            .next()
            .and_then(|d| file.text.get(d.range.clone()))
            .map(str::to_owned);
        assert!(found.next().is_none(), "once");
        first
    };
    let dir = config(
        "chain-missing",
        &[
            ("profiles/work/settings.jsonc", r#"{ "extends": "gone" }"#),
            ("profiles/other/settings.jsonc", r#"{ "extends": "work" }"#),
        ],
    );
    let mut settings = load(&dir);
    assert_eq!(chain(&settings, "work").as_deref(), Some(r#""gone""#));
    assert_eq!(chain(&settings, "other"), None);
    let work = FileId::Profile("work".to_owned());
    assert_eq!(settings.unread_files().collect::<Vec<_>>(), [&work]);
    write(&dir, "profiles/gone/settings.jsonc", "{}");
    settings.reload().expect("reloads");
    assert_eq!(chain(&settings, "work"), None);
    assert_eq!(settings.unread_files().count(), 0);

    let dir = config(
        "chain-circle",
        &[
            ("profiles/work/settings.jsonc", r#"{ "extends": "work" }"#),
            (
                "profiles/default/settings.jsonc",
                r#"{ "extends": "work" }"#,
            ),
        ],
    );
    let settings = load(&dir);
    assert_eq!(chain(&settings, "work").as_deref(), Some(r#""work""#));
    assert_eq!(chain(&settings, "default").as_deref(), Some(r#""work""#));
    assert_eq!(settings.unread_files().count(), 0, "no base is lost");
}

/// A name that stands where a settings file would and leads to none may have
/// been a link to one, so it counts as unreadable; a linked directory or
/// file that is there is read.
#[test]
fn a_name_that_leads_to_no_file_counts_as_the_safest() {
    let file = "profiles/work/settings.jsonc";
    let dir = config("directory", &[("settings.jsonc", "{}")]);
    std::fs::create_dir_all(dir.join(file)).expect("a directory of the file's name");
    let mut settings = load(&dir);
    assert_eq!(value(&settings, TOR), json!(true));
    assert!(matches!(
        settings.write(&Edit {
            target: Target::Profile("work".to_owned()),
            condition: None,
            key: CAPTURE.to_owned(),
            op: EditOp::Set(json!(false)),
        }),
        Err(WriteError::NotAFile)
    ));

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let tor = r#"{ "network.tor.required": true, "privacy.activity.typing_notices": true }"#;
        let dir = config("links", &[("elsewhere/settings.jsonc", tor)]);
        std::fs::create_dir_all(dir.join("profiles")).expect("a directory");
        symlink(dir.join("elsewhere"), dir.join("profiles/work")).expect("a link");
        let settings = load(&dir);
        assert_eq!(value(&settings, TOR), json!(true));
        assert_eq!(value(&settings, TYPING), json!(true), "it is read");
        assert_eq!(settings.unread_files().count(), 0);

        let dir = config("link-gone", &[("settings.jsonc", "{}")]);
        std::fs::create_dir_all(dir.join("profiles")).expect("a directory");
        symlink(dir.join("gone"), dir.join("profiles/work")).expect("a link");
        assert_eq!(value(&load(&dir), TOR), json!(true), "the directory");

        let dir = config("file-link-gone", &[("profiles/work/note", "")]);
        symlink(dir.join("gone"), dir.join(file)).expect("a link");
        assert_eq!(value(&load(&dir), TOR), json!(true), "the file");
    }
}

/// `network.connections.ipv4_only` keeps a direct account from leaving over IPv6
/// beside its VPN, so a lost value counts as on.
#[test]
fn a_lost_ipv4_only_counts_as_on() {
    let key = "network.connections.ipv4_only";
    for (test, text) in [
        (
            "ipv4-type",
            r#"{ "network.connections.ipv4_only": "true" }"#,
        ),
        ("ipv4-file", "{"),
    ] {
        let dir = config(test, &[("accounts/acct-a/settings.jsonc", text)]);
        assert_eq!(value(&load(&dir), key), json!(true), "{test}");
    }
}

/// A key whose setting is gone, as the switches of finished features are
/// since D651, is
/// unknown and was never in force: each file that still holds it, one
/// room's sealed file included, draws a warning and is read as if the key
/// were not there. Nothing counts as its safest value for it.
#[test]
fn a_setting_that_is_gone_leaves_its_file_readable() {
    let gone = r#"{ "features.spaces": false, "[dm]": { "features.threads": false } }"#;
    let toml = "[features]\npins = false\npolls = true\nreporting = false\nbroadcast = false\n";
    let mut settings = load(&config(
        "gone",
        &[
            ("settings.toml", toml),
            ("profiles/work/settings.jsonc", gone),
            ("accounts/acct-a/settings.jsonc", gone),
        ],
    ));
    let table = json!({ "features.polls": false });
    let sealed = json!({ "rooms": { ROOM: table }, "spaces": { SPACE: table } });
    settings
        .set_rooms(ACCT, RoomsText::Text(sealed.to_string()))
        .expect("the store takes it");
    let sealed = &settings.rooms(ACCT).expect("given").diagnostics;
    assert_eq!(sealed.len(), 2, "the room's and the space's");
    assert!(sealed.iter().all(|d| d.code == "unknown-key"), "{sealed:?}");
    for id in [
        FileId::Application,
        FileId::Profile("work".to_owned()),
        FileId::Account(ACCT.to_owned()),
    ] {
        let file = settings.file(&id).expect("read");
        assert!(!file.diagnostics.is_empty(), "{id:?} says so");
        for found in &file.diagnostics {
            assert_eq!(found.code, "unknown-key", "{id:?}");
            assert_eq!(found.severity, Severity::Warning, "{id:?}");
        }
    }
    // As where no file holds the key: the defaults, not the safest values.
    let without = load(&config("gone-without", &[("settings.toml", "")]));
    assert_eq!(value(&settings, TOR), json!(false));
    for key in [TOR, CAPTURE, AUTOLOAD, "privacy.activity.read_receipts"] {
        assert_eq!(value(&settings, key), value(&without, key), "{key}");
        for direct in [false, true] {
            let here = in_room(&settings, key, direct);
            assert_eq!(here, in_room(&without, key, direct), "{key}");
        }
    }
    let stack = settings.stack(&account()).expect("a stack");
    for id in [
        "spaces",
        "threads",
        "pins",
        "polls",
        "reporting",
        "broadcast",
    ] {
        stack.get(&format!("features.{id}")).unwrap_err();
    }
}
