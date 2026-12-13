// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! configuration.md's worked examples of the resolution fold, end to end:
//! scope files written to disk in all three formats, read by the store,
//! converted into layers and resolved by `kyubi-core`
//! ([configuration.md, The resolution fold](../../../docs/configuration.md#the-resolution-fold)).
//!
//! Three of the examples use settings the first registry does not have yet
//! (`privacy.url_previews.client_fetch`, `privacy.media.autoload`,
//! `features.calls`). This binary registers them with the metadata
//! configuration.md gives them, so they exist only here. Worked example 6
//! needs a set with `nonempty_scopes`; its first such key,
//! `key_share.share_with`, was withdrawn by D46, so the binary registers
//! `grants.share_with` with the same metadata. Worked example 4 uses the
//! registered `key_pool.enabled`.

use std::path::{Path, PathBuf};

use kyubi_core::egress::NetworkPolicy;
use kyubi_core::network::EnvFindings;
use kyubi_core::settings::{Facts, JoinRule, Membership, ParentEvent, RoomFacts, SpaceGraph};
use kyubi_settings::schema::{FileFormat, Refusal};
use kyubi_settings::store::{
    AccountInfo, Context, FileId, Options, Origin, Place, Role, Settings, SettingsError,
};
use kyubi_settings::{SafeOrder, Setting};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Link previews (configuration.md's worked example 1).
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "privacy.url_previews", order = 1)]
pub(crate) struct UrlPreviews {
    /// Let kyubi fetch link previews itself.
    #[setting(max_scope = "account", merge = "tighten-only", safe = false, tags = ["privacy", "network", "third-party"], restricted)]
    pub client_fetch: bool,
}

/// When media loads without a click, safest first.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, SafeOrder,
)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum MediaAutoload {
    /// Never.
    Never,
    /// In joined rooms.
    #[default]
    Joined,
    /// Everywhere.
    All,
}

/// Media (worked example 3).
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "privacy.media", order = 2)]
pub(crate) struct Media {
    /// When media loads without a click.
    #[setting(safe = "variants", tags = ["privacy"])]
    pub autoload: MediaAutoload,
}

/// A set of `acct-id`s that counts only in a space's or a room's own table
/// (worked example 6), with the metadata of the withdrawn
/// `key_share.share_with`.
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "grants", order = 3)]
pub(crate) struct Grants {
    /// The accounts a grant names.
    #[setting(safe = "subset", nonempty_scopes = ["space", "room"], tags = ["security", "privacy"])]
    pub share_with: std::collections::BTreeSet<String>,
}

/// The calls module's flag (worked example 5).
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "features", order = 4)]
pub(crate) struct Features {
    /// Calls.
    #[setting(merge = "tighten-only", safe = false, tags = ["privacy", "third-party"], restricted)]
    pub calls: bool,
}

const S: &str = "!s:example.org";
const X: &str = "!x:example.org";
const Y: &str = "!y:example.org";

/// A fresh configuration directory for one test.
fn config(test: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("kyubi-settings-resolve")
        .join(test);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("the old directory goes");
    }
    std::fs::create_dir_all(&dir).expect("the directory is made");
    dir
}

fn write(config: &Path, file: &str, text: &str) {
    let path = config.join(file);
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("directories");
    std::fs::write(path, text).expect("the file is written");
}

fn plain_env() -> EnvFindings {
    EnvFindings {
        whonix_workstation_file: false,
        whonix_marker_file: false,
        tails_version_file: false,
        tor_socks_vars: false,
    }
}

fn load_with_env(config: &Path, env: EnvFindings) -> Settings {
    Settings::load(Options {
        config: config.to_owned(),
        machine_policy: Some(config.join("machine")),
        env,
        new_file_format: FileFormat::Jsonc,
    })
    .expect("the store loads")
}

fn load(config: &Path) -> Settings {
    load_with_env(config, plain_env())
}

fn account(settings: &mut Settings, acct: &str, profile: &str, network: NetworkPolicy) {
    settings.set_account(
        acct,
        AccountInfo {
            profile: profile.to_owned(),
            network,
        },
    );
}

fn facts(direct: bool, join_rule: JoinRule) -> Facts {
    Facts {
        direct,
        encrypted: false,
        join_rule,
        membership: Membership::Join,
        low_priority: false,
        favourite: false,
        thread: false,
    }
}

fn room_facts(
    id: &str,
    joined_space: bool,
    children: &[&str],
    parents: &[(&str, bool)],
) -> RoomFacts {
    RoomFacts {
        id: id.as_bytes().to_vec(),
        joined_space,
        children: children.iter().map(|c| c.as_bytes().to_vec()).collect(),
        child_level: 50,
        parents: parents
            .iter()
            .map(|(p, canonical)| ParentEvent {
                parent: p.as_bytes().to_vec(),
                canonical: *canonical,
                sender_level: 100,
            })
            .collect(),
        settings_parent: None,
    }
}

/// Space S lists rooms X and Y. X names S as its canonical parent; Y does
/// not, so only a pin brings S into Y's chain.
fn graph() -> SpaceGraph {
    SpaceGraph {
        rooms: vec![
            room_facts(S, true, &[X, Y], &[]),
            room_facts(X, false, &[], &[(S, true)]),
            room_facts(Y, false, &[], &[]),
        ],
    }
}

fn value_at(settings: &Settings, cx: &Context<'_>, key: &str) -> Value {
    settings
        .stack(cx)
        .expect("the stack builds")
        .get(key)
        .expect("the key resolves")
        .value
}

fn in_account(acct: &str) -> Context<'_> {
    Context::Account {
        account: acct,
        place: Place::Account,
    }
}

/// Worked example 1: a tighten-only setting anchors at the application
/// file, the profile tightens it, and the account cannot loosen it again.
#[test]
fn example_1_a_narrower_scope_cannot_loosen_a_tighten_only_setting() {
    let dir = config("example-1");
    write(
        &dir,
        "settings.jsonc",
        r#"{ "privacy.url_previews.client_fetch": true }"#,
    );
    write(
        &dir,
        "profiles/private/settings.yaml",
        "privacy:\n  url_previews:\n    client_fetch: false\n",
    );
    write(
        &dir,
        "accounts/acct-a/settings.toml",
        "[privacy.url_previews]\nclient_fetch = true\n",
    );
    write(&dir, "accounts/acct-b/settings.toml", "");
    let mut settings = load(&dir);
    account(&mut settings, "acct-a", "private", NetworkPolicy::Direct);
    account(&mut settings, "acct-b", "default", NetworkPolicy::Direct);
    let key = "privacy.url_previews.client_fetch";
    let stack = settings.stack(&in_account("acct-a")).expect("stack");
    let inspection = stack.inspect(key).expect("inspects");
    assert_eq!(inspection.value, json!(false));
    let roles: Vec<(Origin, Role)> = inspection
        .layers
        .iter()
        .map(|l| (l.origin.clone(), l.role))
        .collect();
    assert_eq!(
        roles,
        [
            (Origin::Application, Role::Winner),
            (
                Origin::Profile("private".to_owned()),
                Role::Met {
                    tightened: true,
                    clamped: false
                }
            ),
            (
                Origin::Account("acct-a".to_owned()),
                Role::Met {
                    tightened: false,
                    clamped: true
                }
            ),
        ]
    );
    // Without the private profile, the application's value stands.
    assert_eq!(value_at(&settings, &in_account("acct-b"), key), json!(true));
}

/// `encryption.receive_from`, a registered tighten-only setting of account
/// scope (accounts-and-crypto.md, MSC4153): an account's own `cross-signed`
/// holds in its context while the window keeps the default, and under an
/// application-wide `cross-signed` an account's `any-device` is clamped.
#[test]
fn receive_from_resolves_per_account_and_only_tightens() {
    let key = "encryption.receive_from";
    let dir = config("receive-from");
    write(
        &dir,
        "accounts/acct-strict/settings.toml",
        "[encryption]\nreceive_from = \"cross-signed\"\n",
    );
    write(
        &dir,
        "accounts/acct-loose/settings.toml",
        "[encryption]\nreceive_from = \"any-device\"\n",
    );
    let mut settings = load(&dir);
    account(
        &mut settings,
        "acct-strict",
        "default",
        NetworkPolicy::Direct,
    );
    account(
        &mut settings,
        "acct-loose",
        "default",
        NetworkPolicy::Direct,
    );
    let window = Context::Window { profile: "default" };
    assert_eq!(
        value_at(&settings, &window, key),
        json!("cross-signed-or-legacy")
    );
    assert_eq!(
        value_at(&settings, &in_account("acct-strict"), key),
        json!("cross-signed")
    );
    assert_eq!(
        value_at(&settings, &in_account("acct-loose"), key),
        json!("any-device"),
        "with no broader value set, the account's own anchors"
    );

    write(
        &dir,
        "settings.jsonc",
        r#"{ "encryption.receive_from": "cross-signed" }"#,
    );
    let mut settings = load(&dir);
    account(
        &mut settings,
        "acct-loose",
        "default",
        NetworkPolicy::Direct,
    );
    assert_eq!(
        value_at(&settings, &in_account("acct-loose"), key),
        json!("cross-signed"),
        "an account cannot loosen the application's value"
    );
}

/// Worked example 2: a space's value reaches a room only through a pinned
/// binding, and the room's own table wins over it.
#[test]
fn example_2_an_unpinned_space_cannot_loosen_a_room() {
    let dir = config("example-2");
    write(
        &dir,
        "accounts/acct-a/settings.yaml",
        &format!(
            "spaces:\n  \"{S}\":\n    privacy.receipts.public: true\nrooms:\n  \"{Y}\":\n    settings_parent: \"{S}\"\n"
        ),
    );
    let mut settings = load(&dir);
    account(&mut settings, "acct-a", "default", NetworkPolicy::Direct);
    let g = graph();
    let at = |id| Context::Account {
        account: "acct-a",
        place: Place::Room {
            id,
            facts: facts(false, JoinRule::Invite),
            graph: &g,
        },
    };
    let key = "privacy.receipts.public";
    let x = settings
        .stack(&at(X))
        .expect("stack")
        .inspect(key)
        .expect("inspects");
    assert_eq!(x.value, json!(false));
    assert_eq!(x.layers.len(), 1);
    assert!(!x.layers[0].trusted, "S is unpinned for X");
    let y = settings
        .stack(&at(Y))
        .expect("stack")
        .inspect(key)
        .expect("inspects");
    assert_eq!(y.value, json!(true));
    assert!(y.layers[0].trusted, "Y pins S");
    // Y's own table says false, and replaces the space's value.
    write(
        &dir,
        "accounts/acct-a/settings.yaml",
        &format!(
            "spaces:\n  \"{S}\":\n    privacy.receipts.public: true\nrooms:\n  \"{Y}\":\n    settings_parent: \"{S}\"\n    privacy.receipts.public: false\n"
        ),
    );
    settings.reload().expect("reloads");
    assert_eq!(value_at(&settings, &at(Y), key), json!(false));
}

/// Worked example 3: an untrusted `[dm]` block cannot loosen a
/// security-ordered setting, a `[public]` block tightens it, and the room's
/// own table may loosen it.
#[test]
fn example_3_condition_blocks_only_tighten_when_untrusted() {
    let dir = config("example-3");
    write(
        &dir,
        "accounts/acct-a/settings.jsonc",
        r#"{
  // Load everything in direct chats? Not from a block another member controls.
  "[dm]": { "privacy.media.autoload": "all" },
  "[public]": { "privacy": { "media": { "autoload": "never" } } },
  "rooms": { "!d2:example.org": { "privacy.media.autoload": "all" } }
}"#,
    );
    let mut settings = load(&dir);
    account(&mut settings, "acct-a", "default", NetworkPolicy::Direct);
    let g = SpaceGraph { rooms: Vec::new() };
    let at = |id, facts| Context::Account {
        account: "acct-a",
        place: Place::Room {
            id,
            facts,
            graph: &g,
        },
    };
    let key = "privacy.media.autoload";
    let dm = facts(true, JoinRule::Invite);
    assert_eq!(
        value_at(&settings, &at("!d1:example.org", dm), key),
        json!("joined")
    );
    let public = facts(false, JoinRule::Public);
    assert_eq!(
        value_at(&settings, &at("!p:example.org", public), key),
        json!("never")
    );
    assert_eq!(
        value_at(&settings, &at("!d2:example.org", dm), key),
        json!("all")
    );
}

/// Worked example 4: the machine policy pins the value over every layer.
#[test]
fn example_4_machine_policy_pins_the_value() {
    let dir = config("example-4");
    write(&dir, "settings.toml", "[key_pool]\nenabled = true\n");
    write(
        &dir,
        "machine/policy.toml",
        "\"key_pool.enabled\" = false\n",
    );
    let settings = load(&dir);
    let r = settings
        .stack(&Context::Window { profile: "default" })
        .expect("stack")
        .get("key_pool.enabled")
        .expect("resolves");
    assert_eq!(r.value, json!(false));
    assert!(r.locked, "the setting is managed");
}

/// Worked example 5: a Tor account's derived policy value keeps calls off
/// whatever the application file says; a direct account takes the file.
#[test]
fn example_5_derived_policy_keeps_calls_off_over_tor() {
    let dir = config("example-5");
    write(&dir, "settings.yaml", "features:\n  calls: true\n");
    let mut settings = load(&dir);
    account(&mut settings, "acct-a", "default", NetworkPolicy::Tor);
    account(&mut settings, "acct-b", "default", NetworkPolicy::Direct);
    let a = settings.stack(&in_account("acct-a")).expect("stack");
    let calls = a.inspect("features.calls").expect("inspects");
    assert_eq!(calls.value, json!(false));
    assert!(calls.locked);
    assert_eq!(
        calls.layers.last().map(|l| l.origin.clone()),
        Some(Origin::Derived)
    );
    assert_eq!(
        value_at(&settings, &in_account("acct-b"), "features.calls"),
        json!(true)
    );
}

/// D48: a proxied account never gets calls either. The derived policy
/// value pins `features.calls` off for a `proxy` account as for a Tor one.
#[test]
fn derived_policy_keeps_calls_off_behind_a_proxy() {
    let dir = config("calls-proxy");
    write(&dir, "settings.yaml", "features:\n  calls: true\n");
    let mut settings = load(&dir);
    account(&mut settings, "acct-p", "default", NetworkPolicy::Proxy);
    let p = settings.stack(&in_account("acct-p")).expect("stack");
    let calls = p.inspect("features.calls").expect("inspects");
    assert_eq!(calls.value, json!(false));
    assert!(calls.locked);
    assert_eq!(
        calls.layers.last().map(|l| l.origin.clone()),
        Some(Origin::Derived)
    );
}

/// Worked example 6: a non-empty grant counts only in a space or room
/// table, the account file's is ignored with `nonempty-scope`, and an
/// unpinned space's grant is met with the empty default.
#[test]
fn example_6_a_grant_counts_only_where_nonempty_scopes_allow() {
    let dir = config("example-6");
    write(
        &dir,
        "accounts/acct-a/settings.toml",
        &format!(
            "grants.share_with = [\"acct-b\"]\n\n[rooms.\"{Y}\"]\n\"grants.share_with\" = [\"acct-b\"]\n\n[spaces.\"{S}\"]\n\"grants.share_with\" = [\"acct-b\", \"acct-c\"]\n"
        ),
    );
    let mut settings = load(&dir);
    account(&mut settings, "acct-a", "default", NetworkPolicy::Direct);
    let file = settings
        .file(&FileId::Account("acct-a".to_owned()))
        .expect("read");
    let codes: Vec<&str> = file.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(codes, ["nonempty-scope"]);
    let g = graph();
    let at = |id| Context::Account {
        account: "acct-a",
        place: Place::Room {
            id,
            facts: facts(false, JoinRule::Invite),
            graph: &g,
        },
    };
    let key = "grants.share_with";
    assert_eq!(value_at(&settings, &in_account("acct-a"), key), json!([]));
    assert_eq!(value_at(&settings, &at(Y), key), json!(["acct-b"]));
    assert_eq!(value_at(&settings, &at(X), key), json!([]));
}

/// SR-22: the command line wins over every file scope and loses to policy;
/// a restricted setting is refused from it.
#[test]
fn the_command_line_beats_files_and_loses_to_policy() {
    let dir = config("command-line");
    write(
        &dir,
        "settings.jsonc",
        r#"{ "composer.send_key": "enter", "log.filter": "info" }"#,
    );
    write(&dir, "policy.jsonc", r#"{ "log.filter": "warn" }"#);
    let mut settings = load(&dir);
    settings
        .set_command_line("composer.send_key", json!("ctrl-enter"))
        .expect("allowed");
    settings
        .set_command_line("log.filter", json!("debug"))
        .expect("allowed");
    let window = Context::Window { profile: "default" };
    assert_eq!(
        value_at(&settings, &window, "composer.send_key"),
        json!("ctrl-enter")
    );
    assert_eq!(value_at(&settings, &window, "log.filter"), json!("warn"));
    assert!(matches!(
        settings.set_command_line("privacy.url_previews.client_fetch", json!(true)),
        Err(SettingsError::NotPermitted(Refusal::Restricted))
    ));
    assert!(matches!(
        settings.set_command_line("composer.send_key", json!(3)),
        Err(SettingsError::Value(_))
    ));
}

/// The profile chain: an account in `work` takes the values of `base`,
/// which `work` extends, and inspection names the profile that set them.
#[test]
fn a_profile_inherits_through_extends() {
    let dir = config("profiles");
    write(
        &dir,
        "profiles/base/settings.toml",
        "[composer]\nsend_key = \"ctrl-enter\"\n",
    );
    write(
        &dir,
        "profiles/work/settings.jsonc",
        r#"{ "extends": "base" }"#,
    );
    let mut settings = load(&dir);
    account(&mut settings, "acct-a", "work", NetworkPolicy::Direct);
    assert_eq!(settings.profile_chain("work"), ["base", "work"]);
    let i = settings
        .stack(&in_account("acct-a"))
        .expect("stack")
        .inspect("composer.send_key")
        .expect("inspects");
    assert_eq!(i.value, json!("ctrl-enter"));
    assert_eq!(i.layers[0].origin, Origin::Profile("base".to_owned()));
    assert!(matches!(
        settings.stack(&in_account("acct-unknown")),
        Err(SettingsError::UnknownAccount)
    ));
}

/// Tails detected: the derived policy value pins `network.require_tor`.
#[test]
fn tails_requires_tor() {
    let dir = config("tails");
    write(&dir, "settings.toml", "[network]\nrequire_tor = false\n");
    let env = EnvFindings {
        tails_version_file: true,
        ..plain_env()
    };
    let settings = load_with_env(&dir, env);
    let r = settings
        .stack(&Context::Window { profile: "default" })
        .expect("stack")
        .get("network.require_tor")
        .expect("resolves");
    assert_eq!(r.value, json!(true));
    assert!(r.locked);
}

/// The diagnostics come from the core's `permits`: a setting at a scope
/// narrower than its max scope, and one in a condition block that may hold
/// only room settings.
#[test]
fn scope_diagnostics_come_from_the_cores_answer() {
    let dir = config("diagnostics");
    write(
        &dir,
        "accounts/acct-a/settings.jsonc",
        r#"{ "log.filter": "debug", "[dm]": { "accounts.marker_tag": "W" }, "[nope]": { "composer.send_key": "enter" } }"#,
    );
    write(&dir, "settings.jsonc", "{");
    write(&dir, "policy.jsonc", "{}");
    write(&dir, "policy.toml", "");
    let settings = load(&dir);
    let codes = |id: FileId| -> Vec<&'static str> {
        let mut c: Vec<&'static str> = settings
            .file(&id)
            .expect("read")
            .diagnostics
            .iter()
            .map(|d| d.code)
            .collect();
        c.sort_unstable();
        c
    };
    assert_eq!(
        codes(FileId::Account("acct-a".to_owned())),
        ["condition-content", "max-scope", "unknown-key"]
    );
    assert_eq!(codes(FileId::Application), ["syntax"]);
    assert_eq!(codes(FileId::UserPolicy), ["two-files"]);
}

/// A typed group reads its resolved values.
#[test]
fn a_group_reads_typed_values() {
    let dir = config("typed");
    write(
        &dir,
        "settings.jsonc",
        r#"{ "privacy.media.autoload": "never" }"#,
    );
    let settings = load(&dir);
    let media: Media = settings
        .stack(&Context::Window { profile: "default" })
        .expect("stack")
        .group()
        .expect("typed");
    assert_eq!(media.autoload, MediaAutoload::Never);
}

/// Session toggles: allowed for a setting with the `session` flag, refused
/// for one without, and checked against the schema like the command line.
#[test]
fn session_toggles_follow_the_session_flag() {
    let dir = config("session");
    let mut settings = load(&dir);
    settings
        .set_session("notifications.enabled", json!(false))
        .expect("allowed");
    let window = Context::Window { profile: "default" };
    let i = settings
        .stack(&window)
        .expect("stack")
        .inspect("notifications.enabled")
        .expect("inspects");
    assert_eq!(i.value, json!(false));
    assert_eq!(i.layers[0].origin, Origin::Session);
    assert!(matches!(
        settings.set_session("composer.send_key", json!("enter")),
        Err(SettingsError::NotPermitted(Refusal::SessionFlag))
    ));
    assert!(matches!(
        settings.set_command_line("accounts.marker_tag", json!("WORK")),
        Err(SettingsError::Invalid)
    ));
    assert_eq!(
        settings.session_toggle("notifications.enabled"),
        Some(&json!(false))
    );
    settings.clear_session("notifications.enabled");
    assert_eq!(settings.session_toggle("notifications.enabled"), None);
    assert_eq!(
        value_at(&settings, &window, "notifications.enabled"),
        json!(true)
    );
}

/// An (account, space) context: the space's own table applies, trusted,
/// with the chain above it.
#[test]
fn a_space_context_reads_its_own_table() {
    let dir = config("space");
    write(
        &dir,
        "accounts/acct-a/settings.yaml",
        &format!("spaces:\n  \"{S}\":\n    privacy.receipts.public: true\n"),
    );
    let mut settings = load(&dir);
    account(&mut settings, "acct-a", "default", NetworkPolicy::Direct);
    let g = graph();
    let cx = Context::Account {
        account: "acct-a",
        place: Place::Space {
            id: S,
            facts: facts(false, JoinRule::Invite),
            graph: &g,
        },
    };
    let i = settings
        .stack(&cx)
        .expect("stack")
        .inspect("privacy.receipts.public")
        .expect("inspects");
    assert_eq!(i.value, json!(true));
    assert_eq!(i.layers[0].origin, Origin::Space(S.to_owned()));
    assert!(i.layers[0].trusted);
}

/// A joined space opened as a room reads its pin from its `rooms` table,
/// where its room layer comes from.
#[test]
fn a_space_opened_as_a_room_takes_its_rooms_pin() {
    let dir = config("space-as-room");
    let top = "!top:example.org";
    write(
        &dir,
        "accounts/acct-a/settings.yaml",
        &format!(
            "rooms:\n  \"{S}\":\n    settings_parent: \"{top}\"\nspaces:\n  \"{top}\":\n    privacy.receipts.public: true\n"
        ),
    );
    let mut settings = load(&dir);
    account(&mut settings, "acct-a", "default", NetworkPolicy::Direct);
    let mut g = graph();
    g.rooms.push(room_facts(top, true, &[S], &[]));
    let cx = Context::Account {
        account: "acct-a",
        place: Place::Room {
            id: S,
            facts: facts(false, JoinRule::Invite),
            graph: &g,
        },
    };
    assert_eq!(
        value_at(&settings, &cx, "privacy.receipts.public"),
        json!(true)
    );
}

/// `room_values` answers a room lookup as the account actor asks it (D54):
/// the room's own table decides for that room only, keys come back in the
/// order asked, and an unknown key or account resolves to nothing.
#[test]
fn room_values_take_the_rooms_own_table() {
    let dir = config("room-values");
    write(
        &dir,
        "accounts/acct-a/settings.yaml",
        &format!("rooms:\n  \"{Y}\":\n    privacy.receipts.public: true\n"),
    );
    let mut settings = load(&dir);
    account(&mut settings, "acct-a", "default", NetworkPolicy::Direct);
    let g = graph();
    let keys = [
        "privacy.receipts.public".to_owned(),
        "no.such.key".to_owned(),
    ];
    let at = |room| settings.room_values("acct-a", room, facts(false, JoinRule::Invite), &g, &keys);
    assert_eq!(at(Y), [Some(json!(true)), None]);
    assert_eq!(at(X), [Some(json!(false)), None]);
    assert_eq!(
        settings.room_values("acct-z", Y, facts(false, JoinRule::Invite), &g, &keys),
        [None, None]
    );
}

/// `forget_account`, the inverse of `set_account` (accounts-and-crypto.md,
/// Removing an account): a removed account's context resolves nothing and
/// the store holds no file of its own, while another account's context and
/// file stay as they were.
#[test]
fn a_forgotten_account_resolves_nothing_and_leaves_the_others() {
    let key = "encryption.receive_from";
    let dir = config("forget");
    write(
        &dir,
        "accounts/acct-gone/settings.toml",
        "[encryption]\nreceive_from = \"cross-signed\"\n",
    );
    write(
        &dir,
        "accounts/acct-kept/settings.toml",
        "[encryption]\nreceive_from = \"cross-signed\"\n",
    );
    let mut settings = load(&dir);
    account(&mut settings, "acct-gone", "default", NetworkPolicy::Direct);
    account(&mut settings, "acct-kept", "default", NetworkPolicy::Direct);
    assert_eq!(
        value_at(&settings, &in_account("acct-gone"), key),
        json!("cross-signed")
    );

    settings.forget_account("acct-gone");
    assert!(
        matches!(
            settings.stack(&in_account("acct-gone")),
            Err(SettingsError::UnknownAccount)
        ),
        "the forgotten account's context resolves nothing"
    );
    assert!(
        settings
            .file(&FileId::Account("acct-gone".to_owned()))
            .is_none(),
        "its file is gone from the store"
    );
    assert_eq!(
        value_at(&settings, &in_account("acct-kept"), key),
        json!("cross-signed"),
        "the other account resolves as before"
    );
    assert!(
        settings
            .file(&FileId::Account("acct-kept".to_owned()))
            .is_some()
    );
}
