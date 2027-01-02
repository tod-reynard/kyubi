// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Examples for the settings resolver that `resolve.rs` and `unread.rs`
//! leave out: the profile named `default`, and a set written in another
//! order.
//!
//! Written by neither Verus role, without reading the specification
//! ([D77](../../../docs/architecture.md#decision-records)): the expected
//! values come from the prose of
//! [configuration.md](../../../docs/configuration.md), quoted at each test.
//! Which layers "Limited by" names is open
//! ([Q368](../../../docs/open-questions.md#for-the-user)), so nothing here
//! rests on the answer.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use kyubi_core::egress::NetworkPolicy;
use kyubi_core::network::EnvFindings;
use kyubi_core::settings::{
    Facts, JoinRule, Membership, SpaceGraph, SyncMode, System, Value as CoreValue, sync_merge,
};
use kyubi_settings::Registry;
use kyubi_settings::accounts::MemoryVault;
use kyubi_settings::convert::{meta, to_core};
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{
    AccountInfo, Context, FileId, Inspection, Options, Origin, Place, Settings,
};
use serde_json::{Value, json};

const ACCT: &str = "acct-a";
const SEND_KEY: &str = "writing.composer.send_key";
const MARKDOWN: &str = "writing.composer.markdown";
const TOR: &str = "network.tor.required";

/// The store over a fresh directory that holds `files`, with one account in
/// the profile `work`.
fn load(test: &str, files: &[(&str, &str)]) -> Settings {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("kyubi-settings-examples")
        .join(test);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("the old directory goes");
    }
    std::fs::create_dir_all(&dir).expect("the directory is made");
    for (file, text) in files {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("directories");
        std::fs::write(path, text).expect("the file is written");
    }
    let mut settings = Settings::load(Options {
        config: dir,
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

fn inspect(settings: &Settings, cx: &Context<'_>, key: &str) -> Inspection {
    settings
        .stack(cx)
        .expect("the stack builds")
        .inspect(key)
        .expect("the key inspects")
}

/// Each layer that defines the key: its origin and its role's name.
fn roles(inspection: &Inspection) -> Vec<(Origin, String)> {
    inspection
        .layers
        .iter()
        .map(|layer| (layer.origin.clone(), layer.role.name()))
        .collect()
}

fn profile(name: &str) -> Origin {
    Origin::Profile(name.to_owned())
}

/// "`default` may not have `extends`" (*extends chains*), and "an `extends`
/// in `default`" is not among what counts as unreadable (*What cannot be
/// read*). So whatever the key says, `default` resolves as if it had none:
/// its own values hold, the named profile's do not, and no base is lost. A
/// profile that extends `default` sits on it all the same.
#[test]
fn a_default_file_with_extends_resolves_as_if_it_had_none() {
    for (test, extends) in [
        ("default-extends-none", ""),
        ("default-extends-base", r#""extends": "base","#),
        ("default-extends-missing", r#""extends": "gone","#),
        ("default-extends-itself", r#""extends": "default","#),
        ("default-extends-circle", r#""extends": "work","#),
        ("default-extends-number", r#""extends": 5,"#),
    ] {
        let settings = load(
            test,
            &[
                (
                    "settings.jsonc",
                    r#"{ "writing.composer.send_key": "enter" }"#,
                ),
                (
                    "profiles/base/settings.jsonc",
                    r#"{ "writing.composer.markdown": false, "network.tor.required": true }"#,
                ),
                (
                    "profiles/default/settings.jsonc",
                    &format!(r#"{{ {extends} "writing.composer.send_key": "ctrl-enter" }}"#),
                ),
                (
                    "profiles/work/settings.jsonc",
                    r#"{ "extends": "default", "accounts.names.tag": "W" }"#,
                ),
            ],
        );
        for name in ["default", "work"] {
            let cx = Context::Window { profile: name };
            let own = inspect(&settings, &cx, SEND_KEY);
            assert_eq!(own.value, json!("ctrl-enter"), "{test}, {name}");
            assert_eq!(
                roles(&own),
                [
                    (Origin::Application, "overridden".to_owned()),
                    (profile("default"), "winner".to_owned()),
                ],
                "{test}, {name}"
            );
            for (key, value) in [(MARKDOWN, true), (TOR, false)] {
                let other = inspect(&settings, &cx, key);
                assert_eq!(other.value, json!(value), "{test}, {name}, {key}");
                assert!(other.layers.is_empty(), "{test}, {name}, {key}");
            }
        }
    }
}

/// "The profile layer is the base's layer with the profile's own values over
/// it", and "a profile without `extends` sits directly on the application
/// scope" (*extends chains*): `work` extends `default` and takes what
/// `default` says where it says nothing itself; `alone` does not extend it
/// and takes nothing from it.
#[test]
fn only_a_profile_that_extends_default_sits_on_it() {
    let settings = load(
        "sits-on-default",
        &[
            (
                "settings.jsonc",
                r#"{ "writing.composer.send_key": "enter", "appearance.colours.mode": "light" }"#,
            ),
            (
                "profiles/default/settings.jsonc",
                r#"{ "writing.composer.send_key": "ctrl-enter", "appearance.colours.mode": "dark" }"#,
            ),
            (
                "profiles/work/settings.jsonc",
                r#"{ "extends": "default", "appearance.colours.mode": "system" }"#,
            ),
            (
                "profiles/alone/settings.jsonc",
                r#"{ "writing.composer.markdown": false }"#,
            ),
        ],
    );
    let in_account = Context::Account {
        account: ACCT,
        place: Place::Account,
    };
    for cx in [&Context::Window { profile: "work" }, &in_account] {
        assert_eq!(inspect(&settings, cx, SEND_KEY).value, json!("ctrl-enter"));
        let mode = inspect(&settings, cx, "appearance.colours.mode");
        assert_eq!(mode.value, json!("system"));
        assert_eq!(
            roles(&mode),
            [
                (Origin::Application, "overridden".to_owned()),
                (profile("default"), "overridden".to_owned()),
                (profile("work"), "winner".to_owned()),
            ]
        );
    }
    let alone = Context::Window { profile: "alone" };
    for (key, value) in [(SEND_KEY, "enter"), ("appearance.colours.mode", "light")] {
        let i = inspect(&settings, &alone, key);
        assert_eq!(i.value, json!(value), "{key}");
        assert_eq!(roles(&i), [(Origin::Application, "winner".to_owned())]);
    }
}

/// "The profile named `default` always exists; its file is optional"
/// (*Profiles*), and "every setting has a default, and lookups never fail"
/// (*default*): with no file at all, a window in `default` resolves every
/// setting to its default.
#[test]
fn a_default_that_no_file_declares_resolves_every_setting() {
    let settings = load("no-files", &[]);
    assert!(settings.profiles().contains(&"default".to_owned()));
    let window = Context::Window { profile: "default" };
    let stack = settings.stack(&window).expect("the stack builds");
    let mut seen = 0;
    for setting in settings.registry().settings() {
        let default = (setting.default_value)().expect("the default serializes");
        let got = stack.get(setting.key).expect("the key resolves");
        assert_eq!(got.value, default, "{}", setting.key);
        seen += 1;
    }
    assert!(seen > 0, "the registry has settings");
}

/// "A missing base [...] is an error diagnostic on the `extends` key" and
/// "counts as a layer that cannot be read" (*extends chains*), but
/// "`default` always exists" (*Profiles*): a profile that extends a
/// `default` no file declares misses no base, so nothing is reported and no
/// setting takes its safest value.
#[test]
fn a_default_that_no_file_declares_is_no_missing_base() {
    let settings = load(
        "undeclared-default",
        &[(
            "profiles/work/settings.jsonc",
            r#"{ "extends": "default" }"#,
        )],
    );
    let work = settings
        .file(&FileId::Profile("work".to_owned()))
        .expect("the profile's file");
    assert!(work.diagnostics.is_empty(), "nothing to report");
    assert_eq!(settings.unread_files().count(), 0);
    let tor = inspect(&settings, &Context::Window { profile: "work" }, TOR);
    assert_eq!(tor.value, json!(false));
    assert!(tor.layers.is_empty(), "no layer stands in for a base");
}

/// `clamped_by` holds the "layers whose meet changed the value" (*Inspecting
/// a setting*), and the meet of an allow-list is the "intersection" (*Safety
/// orders*): an untrusted `[dm]` block that lists the room's own members in
/// another order changes nothing, so it does not limit the value, which came
/// from the room's table. `grants.share_with` is the set of worked example
/// 6, registered in `resolve.rs`.
#[test]
fn a_block_with_the_same_members_in_another_order_does_not_limit() {
    const ROOM: &str = "!r:example.org";
    let settings = load(
        "set-order",
        &[(
            "accounts/acct-a/settings.jsonc",
            r#"{ "rooms": { "!r:example.org": {
  "grants.share_with": ["acct-b", "acct-c"],
  "[dm]": { "grants.share_with": ["acct-c", "acct-b"] }
} } }"#,
        )],
    );
    let graph = SpaceGraph { rooms: Vec::new() };
    let cx = Context::Account {
        account: ACCT,
        place: Place::Room {
            id: ROOM,
            facts: Facts {
                direct: true,
                encrypted: false,
                join_rule: JoinRule::Invite,
                membership: Membership::Join,
                low_priority: false,
                favourite: false,
                thread: false,
                os: System::Linux,
            },
            graph: &graph,
        },
    };
    let i = inspect(&settings, &cx, "grants.share_with");
    let members: BTreeSet<&str> = i
        .value
        .as_array()
        .expect("a list")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(members, BTreeSet::from(["acct-b", "acct-c"]));
    let [room, block] = i.layers.as_slice() else {
        panic!("the room's table and its block, not {:?}", i.layers);
    };
    assert_eq!(room.role.name(), "winner");
    assert_eq!(block.conditions, ["dm"]);
    assert!(!block.trusted, "`[dm]` is untrusted");
    assert_ne!(block.role.name(), "limited");
}

/// The sync merge "reports a conflict exactly when both sides differ from
/// the base and from each other", and takes the remote value "only when the
/// local value equals the base" (*Properties verification.md proves*, 14).
/// An allow-list is a set (*Safety orders*), so the same members in another
/// order do not differ. The core's function is called itself: settings sync
/// is not built, so nothing in the shell calls it (2026-12-23).
/// `allow.members` is registered in `resolve.rs`.
#[test]
fn a_set_in_another_order_is_no_sync_conflict() {
    let registry = Registry::collect().expect("the registry");
    let setting = registry.get("allow.members").expect("registered");
    let meta = meta(setting).expect("the metadata converts");
    let set = |members: &[&str]| -> CoreValue {
        to_core(setting, &json!(members)).expect("the set converts")
    };
    // Base, local and remote, then whether the remote value is taken and
    // whether there is a conflict.
    for (base, local, remote, take, conflict) in [
        // Both sides added `c`, in different places.
        (
            &["a", "b"][..],
            &["a", "b", "c"][..],
            &["c", "b", "a"][..],
            false,
            false,
        ),
        // Only the remote side changed the set; the local one is reordered.
        (&["a", "b"], &["b", "a"], &["a"], true, false),
        // Only the local side changed the set; the remote one is reordered.
        (&["a", "b"], &["a"], &["b", "a"], false, false),
        // Both changed it, differently.
        (&["a", "b"], &["a"], &["b"], false, true),
    ] {
        let merged = sync_merge(
            Some(&set(base)),
            Some(&set(local)),
            Some(&set(remote)),
            &meta,
            SyncMode::Default,
            false,
        );
        let case = format!("{base:?}, {local:?}, {remote:?}");
        assert_eq!(merged.take_remote, take, "{case}");
        assert_eq!(merged.conflict, conflict, "{case}");
    }
}
