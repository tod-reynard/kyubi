// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! configuration.md's worked examples of the resolution fold, end to end:
//! scope files written to disk in all three formats, read by the store,
//! converted into layers and resolved by `kyubi-core`
//! ([configuration.md, The resolution fold](../../../docs/configuration.md#the-resolution-fold)).
//!
//! Two of the examples use settings the registry does not have yet
//! (`privacy.url_previews.client_fetch`, `privacy.third_parties.calls`). This binary registers them with the metadata
//! configuration.md gives them, so they exist only here. Worked example 6
//! needs a set with `nonempty_scopes`; its first such key,
//! `key_share.share_with`, was withdrawn by D46, so the binary registers
//! `grants.share_with` with the same metadata. Worked example 4 uses the
//! registered `security.key_pool.enabled`. No `tighten-only` allow-list is
//! registered (2026-12-19), so the binary registers `allow.members` for
//! the inspection of a meet that leaves a value neither layer holds.
//!
//! Expected values come from configuration.md, not from the core's spec
//! functions (D77). Where configuration.md does not say which part a layer
//! played, a test follows the spec's reading in verification.md §2 and
//! says so ([Q368](../../../docs/open-questions.md#for-the-user)).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use kyubi_core::egress::NetworkPolicy;
use kyubi_core::network::EnvFindings;
use kyubi_core::settings::{
    Facts, JoinRule, Membership, ParentEvent, RoomFacts, SpaceGraph, System,
};
use kyubi_settings::Setting;
use kyubi_settings::accounts::MemoryVault;
use kyubi_settings::groups::{Media, MediaAutoload};
use kyubi_settings::rooms::RoomsText;
use kyubi_settings::schema::{FileFormat, Refusal};
use kyubi_settings::store::{
    AccountInfo, Context, FileId, Inspection, Options, Origin, Place, Role, Settings, SettingsError,
};
use serde_json::{Value, json};

/// Link previews (configuration.md's worked example 1).
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "privacy.url_previews", order = 1)]
pub(crate) struct UrlPreviews {
    /// Let kyubi fetch link previews itself.
    #[setting(max_scope = "account", merge = "tighten-only", safe = false, tags = ["privacy", "network", "third-party"], restricted)]
    pub client_fetch: bool,
}

/// A set of `acct-id`s that counts only in a space's or a room's own table
/// (worked example 6), with the metadata of the withdrawn
/// `key_share.share_with`.
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "grants", order = 3)]
pub(crate) struct Grants {
    /// The accounts a grant names.
    #[setting(safe = "subset", nonempty_scopes = ["space", "room"], identifies = false, tags = ["security", "privacy"])]
    pub share_with: std::collections::BTreeSet<String>,
}

/// The setting that turns calls on (worked example 5).
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "privacy.third_parties", order = 4)]
pub(crate) struct ThirdParties {
    /// Calls.
    #[setting(merge = "tighten-only", safe = false, tags = ["privacy", "third-party"], restricted)]
    pub calls: bool,
}

/// An allow-list that a narrower scope may only shrink: the meet is the
/// intersection (configuration.md, *Safety orders*).
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "allow", order = 2)]
pub(crate) struct Allow {
    /// The members allowed.
    #[setting(max_scope = "account", merge = "tighten-only", safe = "subset", identifies = false, tags = ["privacy"])]
    pub members: std::collections::BTreeSet<String>,
}

/// A met layer whose own value was not applied (SR-3's clamp): the editor
/// shows it as "limited".
const CLAMPED: Role = Role::Met {
    tightened: false,
    clamped: true,
};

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
    let mut settings = Settings::load(Options {
        config: config.to_owned(),
        machine_policy: Some(config.join("machine")),
        env,
        new_file_format: FileFormat::Jsonc,
    })
    .expect("the store loads");
    settings
        .open_accounts(Arc::new(MemoryVault::default()))
        .expect("the accounts open");
    settings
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
        os: System::Linux,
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

fn inspect(settings: &Settings, cx: &Context<'_>, key: &str) -> Inspection {
    settings
        .stack(cx)
        .expect("the stack builds")
        .inspect(key)
        .expect("the key inspects")
}

/// Each layer's origin and role, in application order.
fn roles(inspection: &Inspection) -> Vec<(Origin, Role)> {
    inspection
        .layers
        .iter()
        .map(|l| (l.origin.clone(), l.role))
        .collect()
}

/// Each layer's origin, condition names and role, in application order.
fn block_roles(inspection: &Inspection) -> Vec<(Origin, Vec<&'static str>, Role)> {
    inspection
        .layers
        .iter()
        .map(|l| (l.origin.clone(), l.conditions.clone(), l.role))
        .collect()
}

/// Worked example 1 (configuration.md, *The resolution fold*): a
/// tighten-only setting anchors at the application file, the profile
/// tightens it, and the account cannot loosen it again. The profile's meet
/// gives its own value, so it is the layer the value came from, the
/// inspection's `winner` (configuration.md, *Inspecting a setting*), and
/// the application is overridden. That the account is reported clamped,
/// shown as limited, is SR-3's reading, not configuration.md's: its meet
/// did not change the value (Q368).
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
    let inspection = inspect(&settings, &in_account("acct-a"), key);
    // "The `private` profile says `false`: meet gives `false`. Account A
    // then says `true`: meet keeps `false`."
    assert_eq!(inspection.value, json!(false));
    assert_eq!(
        roles(&inspection),
        [
            (Origin::Application, Role::Overridden),
            (Origin::Profile("private".to_owned()), Role::Winner),
            (Origin::Account("acct-a".to_owned()), CLAMPED),
        ]
    );
    let names: Vec<String> = inspection.layers.iter().map(|l| l.role.name()).collect();
    assert_eq!(names, ["overridden", "winner", "limited"]);
    // Without the private profile, the application's value stands.
    assert_eq!(value_at(&settings, &in_account("acct-b"), key), json!(true));
}

/// `security.encryption.receive_from`, a registered tighten-only setting of account
/// scope (accounts-and-crypto.md, MSC4153): an account's own `cross-signed`
/// holds in its context while the window keeps the default (`any-device`,
/// D135), and under an
/// application-wide `cross-signed` an account's `any-device` is clamped
/// (configuration.md, *The resolution fold*: an anchored tighten-only
/// setting takes the meet). The application, whose value stands, is the
/// winner; the account's clamp is SR-3's reading (Q368).
#[test]
fn receive_from_resolves_per_account_and_only_tightens() {
    let key = "security.encryption.receive_from";
    let dir = config("receive-from");
    write(
        &dir,
        "accounts/acct-strict/settings.toml",
        "[security.encryption]\nreceive_from = \"cross-signed\"\n",
    );
    write(
        &dir,
        "accounts/acct-loose/settings.toml",
        "[security.encryption]\nreceive_from = \"any-device\"\n",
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
    assert_eq!(value_at(&settings, &window, key), json!("any-device"));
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
        r#"{ "security.encryption.receive_from": "cross-signed" }"#,
    );
    write(
        &dir,
        "accounts/acct-loose/settings.toml",
        "[security.encryption]\nreceive_from = \"any-device\"\n",
    );
    let mut settings = load(&dir);
    account(
        &mut settings,
        "acct-loose",
        "default",
        NetworkPolicy::Direct,
    );
    let loose = inspect(&settings, &in_account("acct-loose"), key);
    assert_eq!(
        loose.value,
        json!("cross-signed"),
        "an account cannot loosen the application's value"
    );
    assert_eq!(
        roles(&loose),
        [
            (Origin::Application, Role::Winner),
            (Origin::Account("acct-loose".to_owned()), CLAMPED),
        ]
    );
}

/// `security.encryption.receive_from` (ordered `cross-signed` ⊑
/// `cross-signed-or-legacy` ⊑ `any-device`) at the application, the
/// profile `p` and the account, each case its own configuration directory.
fn receive_from_case(
    test: &str,
    application: &str,
    profile: &str,
    account_value: &str,
) -> Inspection {
    let dir = config(test);
    write(
        &dir,
        "settings.jsonc",
        &format!(r#"{{ "security.encryption.receive_from": "{application}" }}"#),
    );
    write(
        &dir,
        "profiles/p/settings.yaml",
        &format!("security.encryption:\n  receive_from: {profile}\n"),
    );
    write(
        &dir,
        "accounts/acct-a/settings.toml",
        &format!("[security.encryption]\nreceive_from = \"{account_value}\"\n"),
    );
    let mut settings = load(&dir);
    account(&mut settings, "acct-a", "p", NetworkPolicy::Direct);
    inspect(
        &settings,
        &in_account("acct-a"),
        "security.encryption.receive_from",
    )
}

/// A tighten-only setting in three orders of its values. The value in each
/// is the meet of all three, `cross-signed` (configuration.md, *The
/// resolution fold*). The layer whose meet gives its own value last is the
/// winner (configuration.md, *Inspecting a setting*: "layer the value came
/// from"). The rest are the spec's reading, not configuration.md's (SR-8's
/// facts of a meet, Q368): a layer clamped earlier stays clamped under a
/// later winner, and an earlier layer that only limited the value is
/// overridden by a later winner by a meet.
#[test]
fn receive_from_reports_each_layer_in_three_orders() {
    let acct = || Origin::Account("acct-a".to_owned());
    let prof = || Origin::Profile("p".to_owned());

    // Application `cross-signed-or-legacy`, profile `any-device`, account
    // `cross-signed`: the profile's clamp stays under the account's win.
    let i = receive_from_case(
        "receive-from-1-2-0",
        "cross-signed-or-legacy",
        "any-device",
        "cross-signed",
    );
    assert_eq!(i.value, json!("cross-signed"));
    assert_eq!(
        roles(&i),
        [
            (Origin::Application, Role::Overridden),
            (prof(), CLAMPED),
            (acct(), Role::Winner),
        ]
    );

    // The profile and the account swapped: the profile wins by its meet,
    // and the account is clamped as in worked example 1.
    let i = receive_from_case(
        "receive-from-1-0-2",
        "cross-signed-or-legacy",
        "cross-signed",
        "any-device",
    );
    assert_eq!(i.value, json!("cross-signed"));
    assert_eq!(
        roles(&i),
        [
            (Origin::Application, Role::Overridden),
            (prof(), Role::Winner),
            (acct(), CLAMPED),
        ]
    );

    // Application `any-device`, profile `cross-signed-or-legacy`, account
    // `cross-signed`: each meet tightens; the profile, which only limited
    // the value before the account's win, is overridden.
    let i = receive_from_case(
        "receive-from-2-1-0",
        "any-device",
        "cross-signed-or-legacy",
        "cross-signed",
    );
    assert_eq!(i.value, json!("cross-signed"));
    assert_eq!(
        roles(&i),
        [
            (Origin::Application, Role::Overridden),
            (prof(), Role::Overridden),
            (acct(), Role::Winner),
        ]
    );
}

/// A meet that leaves a value neither layer holds (configuration.md,
/// *Safety orders*: the meet of an allow-list is the intersection):
/// application `[a, b, c]`, profile `[b, c, d]` and account `[b]` give
/// `[b]`. The roles are the spec's reading, not configuration.md's (SR-8's
/// facts of a meet, Q368): the profile limited the value to `[b, c]` and was
/// clamped; the account's meet then gives its own value, so the account is
/// the winner, the application overridden, and the profile stays clamped,
/// shown as limited.
#[test]
fn a_clamp_that_limited_stays_clamped_under_a_later_winner() {
    let dir = config("allow-subset");
    write(
        &dir,
        "settings.jsonc",
        r#"{ "allow.members": ["a", "b", "c"] }"#,
    );
    write(
        &dir,
        "profiles/p/settings.yaml",
        "allow:\n  members: [b, c, d]\n",
    );
    write(
        &dir,
        "accounts/acct-a/settings.toml",
        "[allow]\nmembers = [\"b\"]\n",
    );
    let mut settings = load(&dir);
    account(&mut settings, "acct-a", "p", NetworkPolicy::Direct);
    let i = inspect(&settings, &in_account("acct-a"), "allow.members");
    assert_eq!(i.value, json!(["b"]));
    assert_eq!(
        roles(&i),
        [
            (Origin::Application, Role::Overridden),
            (Origin::Profile("p".to_owned()), CLAMPED),
            (Origin::Account("acct-a".to_owned()), Role::Winner),
        ]
    );
    assert_eq!(i.layers[1].role.name(), "limited");
}

/// A set in another order is the same value (S-11), the spec's reading, not
/// configuration.md's: an account that holds the application's members in
/// another order neither limits nor is limited, so the application stays
/// the winner and the account is overridden.
#[test]
fn a_set_in_another_order_is_the_same_value() {
    let dir = config("allow-order");
    write(&dir, "settings.jsonc", r#"{ "allow.members": ["a", "b"] }"#);
    write(
        &dir,
        "accounts/acct-a/settings.toml",
        "[allow]\nmembers = [\"b\", \"a\"]\n",
    );
    let mut settings = load(&dir);
    account(&mut settings, "acct-a", "default", NetworkPolicy::Direct);
    let i = inspect(&settings, &in_account("acct-a"), "allow.members");
    assert_eq!(i.value, json!(["a", "b"]));
    assert_eq!(
        roles(&i),
        [
            (Origin::Application, Role::Winner),
            (Origin::Account("acct-a".to_owned()), Role::Overridden),
        ]
    );
}

/// Worked example 2 (configuration.md, *The resolution fold*): a space's
/// value reaches a room only through a pinned binding, and the room's own
/// table wins over it. The unpinned space's meet keeps the default `false`
/// for room X, and the editor shows "Limited by: space *X* (untrusted)"
/// (configuration.md, *The settings UI*); for room Y the pinned space sets
/// `true` and is the winner until Y's own `false` replaces it, when it is
/// overridden ("Overridden by").
#[test]
fn example_2_an_unpinned_space_cannot_loosen_a_room() {
    let dir = config("example-2");
    write(
        &dir,
        "accounts/acct-a/settings.yaml",
        &format!(
            "spaces:\n  \"{S}\":\n    privacy.activity.typing_notices: true\nrooms:\n  \"{Y}\":\n    settings_parent: \"{S}\"\n"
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
    let key = "privacy.activity.typing_notices";
    let x = inspect(&settings, &at(X), key);
    assert_eq!(x.value, json!(false));
    assert_eq!(roles(&x), [(Origin::Space(S.to_owned()), CLAMPED)]);
    assert!(!x.layers[0].trusted, "S is unpinned for X");
    assert_eq!(x.layers[0].role.name(), "limited");
    let y = inspect(&settings, &at(Y), key);
    assert_eq!(y.value, json!(true));
    assert_eq!(roles(&y), [(Origin::Space(S.to_owned()), Role::Winner)]);
    assert!(y.layers[0].trusted, "Y pins S");
    // Y's own table says false, and replaces the space's value.
    write(
        &dir,
        "accounts/acct-a/settings.yaml",
        &format!(
            "spaces:\n  \"{S}\":\n    privacy.activity.typing_notices: true\nrooms:\n  \"{Y}\":\n    settings_parent: \"{S}\"\n    privacy.activity.typing_notices: false\n"
        ),
    );
    let mut settings = load(&dir);
    account(&mut settings, "acct-a", "default", NetworkPolicy::Direct);
    let y = inspect(&settings, &at(Y), key);
    assert_eq!(y.value, json!(false));
    assert_eq!(
        roles(&y),
        [
            (Origin::Space(S.to_owned()), Role::Overridden),
            (Origin::Room(Y.to_owned()), Role::Winner),
        ]
    );
}

/// A case added to worked example 2, the spec's reading, not
/// configuration.md's (SR-8: a layer that sets the value clears the record
/// of the layers before it): room X's own table says `false`, so the
/// unpinned space's clamp is no longer reported, the space is overridden
/// and X's table is the winner.
#[test]
fn example_2_room_xs_own_table_overrides_the_unpinned_space() {
    let dir = config("example-2-x-own");
    write(
        &dir,
        "accounts/acct-a/settings.yaml",
        &format!(
            "spaces:\n  \"{S}\":\n    privacy.activity.typing_notices: true\nrooms:\n  \"{X}\":\n    privacy.activity.typing_notices: false\n"
        ),
    );
    let mut settings = load(&dir);
    account(&mut settings, "acct-a", "default", NetworkPolicy::Direct);
    let g = graph();
    let cx = Context::Account {
        account: "acct-a",
        place: Place::Room {
            id: X,
            facts: facts(false, JoinRule::Invite),
            graph: &g,
        },
    };
    let x = inspect(&settings, &cx, "privacy.activity.typing_notices");
    assert_eq!(x.value, json!(false));
    assert_eq!(
        roles(&x),
        [
            (Origin::Space(S.to_owned()), Role::Overridden),
            (Origin::Room(X.to_owned()), Role::Winner),
        ]
    );
    assert!(!x.layers[0].trusted, "S is unpinned for X");
}

/// Worked example 3 (configuration.md, *The resolution fold*): an untrusted
/// `[dm]` block cannot loosen a security-ordered setting, a `[public]`
/// block tightens it, and the room's own table may loosen it. A block that
/// does not hold is inactive (configuration.md, *The initial set*), and
/// `[dm]` applies before `[public]` (*Ordering*). In a public room the
/// `[public]` block's meet gives its own value, so it is the winner
/// (*Inspecting a setting*). That the `[dm]` block is reported clamped
/// where it holds is SR-3's reading (Q368); that the room table's `all`
/// leaves it overridden, not clamped, is SR-8's (a layer that sets the
/// value clears the record of the layers before it), which fits
/// "Overridden by: room, `[dm]` in account" (*Ordering*).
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
    let acct = || Origin::Account("acct-a".to_owned());

    // "`[dm]` is untrusted, so meet keeps `joined`", in a direct chat that
    // is not public.
    let dm = facts(true, JoinRule::Invite);
    let d1 = inspect(&settings, &at("!d1:example.org", dm), key);
    assert_eq!(d1.value, json!("joined"));
    assert_eq!(
        block_roles(&d1),
        [
            (acct(), vec!["dm"], CLAMPED),
            (acct(), vec!["public"], Role::Inactive),
        ]
    );

    // "meet gives `never` in public rooms": a public room that is not a
    // direct chat.
    let public = facts(false, JoinRule::Public);
    let p = inspect(&settings, &at("!p:example.org", public), key);
    assert_eq!(p.value, json!("never"));
    assert_eq!(
        block_roles(&p),
        [
            (acct(), vec!["dm"], Role::Inactive),
            (acct(), vec!["public"], Role::Winner),
        ]
    );
    assert!(!p.layers[1].trusted, "`[public]` is untrusted");

    // "the user sets `all` in that room's table, which is trusted".
    let d2 = inspect(&settings, &at("!d2:example.org", dm), key);
    assert_eq!(d2.value, json!("all"));
    assert_eq!(
        block_roles(&d2),
        [
            (acct(), vec!["dm"], Role::Overridden),
            (acct(), vec!["public"], Role::Inactive),
            (
                Origin::Room("!d2:example.org".to_owned()),
                vec![],
                Role::Winner
            ),
        ]
    );
    assert!(d2.layers[2].trusted, "the room's own table is trusted");
}

/// A case added to worked example 3, in a public direct chat, where both
/// blocks hold: the `[public]` block's meet gives `never` and it is the
/// winner (configuration.md, *Inspecting a setting*); the `[dm]` block,
/// whose `all` was not applied, is reported clamped, SR-3's reading, not
/// configuration.md's (Q368).
#[test]
fn example_3_in_a_public_direct_chat() {
    let dir = config("example-3-public-dm");
    write(
        &dir,
        "accounts/acct-a/settings.jsonc",
        r#"{
  "[dm]": { "privacy.media.autoload": "all" },
  "[public]": { "privacy.media.autoload": "never" }
}"#,
    );
    let mut settings = load(&dir);
    account(&mut settings, "acct-a", "default", NetworkPolicy::Direct);
    let g = SpaceGraph { rooms: Vec::new() };
    let cx = Context::Account {
        account: "acct-a",
        place: Place::Room {
            id: "!pd:example.org",
            facts: facts(true, JoinRule::Public),
            graph: &g,
        },
    };
    let i = inspect(&settings, &cx, "privacy.media.autoload");
    assert_eq!(i.value, json!("never"));
    let acct = || Origin::Account("acct-a".to_owned());
    assert_eq!(
        block_roles(&i),
        [
            (acct(), vec!["dm"], CLAMPED),
            (acct(), vec!["public"], Role::Winner),
        ]
    );
}

/// Worked example 4: the machine policy pins the value over every layer.
#[test]
fn example_4_machine_policy_pins_the_value() {
    let dir = config("example-4");
    write(
        &dir,
        "settings.toml",
        "[security.key_pool]\nenabled = true\n",
    );
    write(
        &dir,
        "machine/policy.toml",
        "\"security.key_pool.enabled\" = false\n",
    );
    let settings = load(&dir);
    let r = settings
        .stack(&Context::Window { profile: "default" })
        .expect("stack")
        .get("security.key_pool.enabled")
        .expect("resolves");
    assert_eq!(r.value, json!(false));
    assert!(r.locked, "the setting is managed");
}

/// Worked example 5: a Tor account's derived policy value keeps calls off
/// whatever the application file says; a direct account takes the file.
#[test]
fn example_5_derived_policy_keeps_calls_off_over_tor() {
    let dir = config("example-5");
    write(
        &dir,
        "settings.yaml",
        "privacy.third_parties:\n  calls: true\n",
    );
    let mut settings = load(&dir);
    account(&mut settings, "acct-a", "default", NetworkPolicy::Tor);
    account(&mut settings, "acct-b", "default", NetworkPolicy::Direct);
    let a = settings.stack(&in_account("acct-a")).expect("stack");
    let calls = a.inspect("privacy.third_parties.calls").expect("inspects");
    assert_eq!(calls.value, json!(false));
    assert!(calls.locked);
    assert_eq!(
        calls.layers.last().map(|l| l.origin.clone()),
        Some(Origin::Derived)
    );
    assert_eq!(
        value_at(
            &settings,
            &in_account("acct-b"),
            "privacy.third_parties.calls"
        ),
        json!(true)
    );
}

/// D48: a proxied account never gets calls either. The derived policy
/// value pins `privacy.third_parties.calls` off for a `proxy` account as for a Tor one.
#[test]
fn derived_policy_keeps_calls_off_behind_a_proxy() {
    let dir = config("calls-proxy");
    write(
        &dir,
        "settings.yaml",
        "privacy.third_parties:\n  calls: true\n",
    );
    let mut settings = load(&dir);
    account(&mut settings, "acct-p", "default", NetworkPolicy::Proxy);
    let p = settings.stack(&in_account("acct-p")).expect("stack");
    let calls = p.inspect("privacy.third_parties.calls").expect("inspects");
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
        r#"{ "writing.composer.send_key": "enter", "advanced.logs.filter": "info" }"#,
    );
    write(
        &dir,
        "policy.jsonc",
        r#"{ "advanced.logs.filter": "warn" }"#,
    );
    let mut settings = load(&dir);
    settings
        .set_command_line("writing.composer.send_key", json!("ctrl-enter"))
        .expect("allowed");
    settings
        .set_command_line("advanced.logs.filter", json!("debug"))
        .expect("allowed");
    let window = Context::Window { profile: "default" };
    assert_eq!(
        value_at(&settings, &window, "writing.composer.send_key"),
        json!("ctrl-enter")
    );
    assert_eq!(
        value_at(&settings, &window, "advanced.logs.filter"),
        json!("warn")
    );
    assert!(matches!(
        settings.set_command_line("privacy.url_previews.client_fetch", json!(true)),
        Err(SettingsError::NotPermitted(Refusal::Restricted))
    ));
    assert!(matches!(
        settings.set_command_line("writing.composer.send_key", json!(3)),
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
        "[writing.composer]\nsend_key = \"ctrl-enter\"\n",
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
        .inspect("writing.composer.send_key")
        .expect("inspects");
    assert_eq!(i.value, json!("ctrl-enter"));
    assert_eq!(i.layers[0].origin, Origin::Profile("base".to_owned()));
    assert!(matches!(
        settings.stack(&in_account("acct-unknown")),
        Err(SettingsError::UnknownAccount)
    ));
}

/// "The profile named `default` always exists; its file is optional"
/// (configuration.md, *Profiles*): a profile that extends `default` when no
/// `default` file exists sits on it, since its base is not missing, and
/// takes its own values over the application's.
#[test]
fn a_profile_extends_the_default_profile_without_its_file() {
    let dir = config("extends-default");
    write(
        &dir,
        "settings.toml",
        "[writing.composer]\nsend_key = \"enter\"\n",
    );
    write(
        &dir,
        "profiles/work/settings.jsonc",
        r#"{ "extends": "default", "writing.composer.send_key": "ctrl-enter" }"#,
    );
    let mut settings = load(&dir);
    account(&mut settings, "acct-a", "work", NetworkPolicy::Direct);
    assert_eq!(settings.profile_chain("work"), ["default", "work"]);
    assert_eq!(settings.profile_chain("default"), ["default"]);
    let i = inspect(
        &settings,
        &in_account("acct-a"),
        "writing.composer.send_key",
    );
    assert_eq!(i.value, json!("ctrl-enter"));
    assert_eq!(
        roles(&i),
        [
            (Origin::Application, Role::Overridden),
            (Origin::Profile("work".to_owned()), Role::Winner),
        ]
    );
}

/// "`default` may not have `extends`" (configuration.md, *extends
/// chains*). What a `default` file that names a base does is the spec's
/// reading, not configuration.md's (SR-16): the base is never followed, so
/// `default` is the root of every chain it is in, and a value only the base
/// sets reaches neither an account in `default` nor one in a profile that
/// extends `default`.
#[test]
fn the_default_profile_never_takes_a_base() {
    let dir = config("default-extends");
    write(
        &dir,
        "profiles/base/settings.toml",
        "[writing.composer]\nsend_key = \"ctrl-enter\"\n",
    );
    write(
        &dir,
        "profiles/default/settings.jsonc",
        r#"{ "extends": "base" }"#,
    );
    write(
        &dir,
        "profiles/work/settings.jsonc",
        r#"{ "extends": "default" }"#,
    );
    let mut settings = load(&dir);
    account(&mut settings, "acct-d", "default", NetworkPolicy::Direct);
    account(&mut settings, "acct-w", "work", NetworkPolicy::Direct);
    assert_eq!(settings.profile_chain("default"), ["default"]);
    assert_eq!(settings.profile_chain("work"), ["default", "work"]);
    assert_eq!(settings.profile_chain("base"), ["base"]);
    for acct in ["acct-d", "acct-w"] {
        let i = inspect(&settings, &in_account(acct), "writing.composer.send_key");
        assert!(i.layers.is_empty(), "the base's value does not apply");
        assert_eq!(i.value, i.default);
    }
}

/// D145: two profiles, an account and a room each read their own value of
/// the settings that were the application's alone, and what the
/// application says stays beneath them all.
#[test]
fn each_profile_account_and_room_reads_its_own_value() {
    let dir = config("own-values");
    write(
        &dir,
        "settings.jsonc",
        r#"{ "appearance.colours.mode": "light", "appearance.icons.emoji": "twemoji", "writing.images.jpeg_quality": 60 }"#,
    );
    write(
        &dir,
        "profiles/work/settings.jsonc",
        r#"{ "appearance.colours.mode": "dark", "network.tor.required": true, "writing.images.jpeg_quality": 70 }"#,
    );
    write(
        &dir,
        "accounts/acct-w/settings.jsonc",
        r#"{ "network.connections.ipv4_only": true, "rooms": { "!x:example.org": { "writing.images.jpeg_quality": 80 } } }"#,
    );
    let mut settings = load(&dir);
    account(&mut settings, "acct-d", "default", NetworkPolicy::Direct);
    account(&mut settings, "acct-w", "work", NetworkPolicy::Direct);
    let value = |cx: &Context<'_>, key: &str| {
        settings
            .stack(cx)
            .and_then(|stack| stack.get(key))
            .expect("resolves")
            .value
    };
    let default = Context::Window { profile: "default" };
    let work = Context::Window { profile: "work" };
    for (cx, mode, tor, quality) in [
        (&default, "light", false, 60),
        (&in_account("acct-d"), "light", false, 60),
        (&work, "dark", true, 70),
        (&in_account("acct-w"), "dark", true, 70),
    ] {
        assert_eq!(value(cx, "appearance.colours.mode"), json!(mode));
        assert_eq!(
            value(cx, "appearance.icons.emoji"),
            json!("twemoji"),
            "shared"
        );
        assert_eq!(value(cx, "network.tor.required"), json!(tor));
        assert_eq!(value(cx, "writing.images.jpeg_quality"), json!(quality));
    }
    let ipv4 = "network.connections.ipv4_only";
    assert_eq!(value(&in_account("acct-w"), ipv4), json!(true));
    assert_eq!(value(&work, ipv4), json!(false), "the account's alone");
    let graph = SpaceGraph { rooms: Vec::new() };
    for (room, quality) in [(X, 80), (Y, 70)] {
        let cx = Context::Account {
            account: "acct-w",
            place: Place::Room {
                id: room,
                facts: facts(false, JoinRule::Invite),
                graph: &graph,
            },
        };
        assert_eq!(value(&cx, "writing.images.jpeg_quality"), json!(quality));
    }
}

/// Tails detected: the derived policy value pins `network.tor.required`.
#[test]
fn tails_requires_tor() {
    let dir = config("tails");
    write(&dir, "settings.toml", "[network.tor]\nrequired = false\n");
    let env = EnvFindings {
        tails_version_file: true,
        ..plain_env()
    };
    let settings = load_with_env(&dir, env);
    let r = settings
        .stack(&Context::Window { profile: "default" })
        .expect("stack")
        .get("network.tor.required")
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
        r#"{ "advanced.logs.filter": "debug", "[dm]": { "accounts.names.tag": "W" }, "[nope]": { "writing.composer.send_key": "enter" } }"#,
    );
    write(&dir, "settings.jsonc", "{");
    write(&dir, "policy.jsonc", "{}");
    write(&dir, "policy.toml", "");
    let mut settings = load(&dir);
    account(&mut settings, "acct-a", "default", NetworkPolicy::Direct);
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

/// A switch that is gone, left in a file, is only an unknown key: the file
/// counts as read, so nothing falls back to its safest value (D147), and
/// the settings beside it hold (D499).
#[test]
fn a_switch_that_is_gone_leaves_the_file_readable() {
    let flat = r#"{ "appearance.identity_colours.tab_avatar": false,
        "appearance.identity_colours.avatars": false, "appearance.colours.mode": "dark" }"#;
    let nested = "[appearance.colours]\nmode = \"dark\"\n\
        [appearance.identity_colours]\ntimeline_avatars = false\navatars = false\n";
    for (dir, name, text) in [
        ("gone-flat", "settings.jsonc", flat),
        ("gone-nested", "settings.toml", nested),
    ] {
        let dir = config(dir);
        write(&dir, name, text);
        let settings = load(&dir);
        let file = settings.file(&FileId::Application).expect("read");
        let codes: Vec<&str> = file.diagnostics.iter().map(|d| d.code).collect();
        assert_eq!(codes, ["unknown-key"], "{name}");
        let cx = Context::Window { profile: "default" };
        let stack = settings.stack(&cx).expect("stack");
        for (key, want) in [
            ("appearance.colours.mode", json!("dark")),
            ("appearance.identity_colours.avatars", json!(false)),
            ("appearance.identity_colours.tab_name", json!(true)),
            ("network.tor.required", json!(false)),
        ] {
            assert_eq!(stack.get(key).expect(key).value, want, "{name}: {key}");
        }
    }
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
        .set_session("notifications.messages.enabled", json!(false))
        .expect("allowed");
    let window = Context::Window { profile: "default" };
    let i = settings
        .stack(&window)
        .expect("stack")
        .inspect("notifications.messages.enabled")
        .expect("inspects");
    assert_eq!(i.value, json!(false));
    assert_eq!(i.layers[0].origin, Origin::Session);
    assert!(matches!(
        settings.set_session("writing.composer.send_key", json!("enter")),
        Err(SettingsError::NotPermitted(Refusal::SessionFlag))
    ));
    assert!(matches!(
        settings.set_command_line("accounts.names.tag", json!("WORK")),
        Err(SettingsError::Invalid)
    ));
    assert_eq!(
        settings.session_toggle("notifications.messages.enabled"),
        Some(&json!(false))
    );
    settings.clear_session("notifications.messages.enabled");
    assert_eq!(
        settings.session_toggle("notifications.messages.enabled"),
        None
    );
    assert_eq!(
        value_at(&settings, &window, "notifications.messages.enabled"),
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
        &format!("spaces:\n  \"{S}\":\n    privacy.activity.typing_notices: true\n"),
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
        .inspect("privacy.activity.typing_notices")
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
            "rooms:\n  \"{S}\":\n    settings_parent: \"{top}\"\nspaces:\n  \"{top}\":\n    privacy.activity.typing_notices: true\n"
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
        value_at(&settings, &cx, "privacy.activity.typing_notices"),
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
        &format!("rooms:\n  \"{Y}\":\n    privacy.activity.typing_notices: true\n"),
    );
    let mut settings = load(&dir);
    account(&mut settings, "acct-a", "default", NetworkPolicy::Direct);
    let g = graph();
    let keys = [
        "privacy.activity.typing_notices".to_owned(),
        "no.such.key".to_owned(),
    ];
    let value = settings.room_values("acct-a", Y, facts(false, JoinRule::Invite), &g, &keys);
    assert_eq!(
        value,
        [None, None],
        "the sealed settings were not given yet"
    );
    settings
        .set_rooms("acct-a", RoomsText::Missing)
        .expect("no sealed file");
    let at = |room| settings.room_values("acct-a", room, facts(false, JoinRule::Invite), &g, &keys);
    assert_eq!(at(Y), [Some(json!(true)), None]);
    assert_eq!(at(X), [Some(json!(false)), None]);
    assert_eq!(
        settings.room_values("acct-z", Y, facts(false, JoinRule::Invite), &g, &keys),
        [None, None]
    );
}

/// `space_values` answers for a space as such (D350): its own `spaces`
/// table decides, which `room_values` does not read for the space's room,
/// and what it takes as a room, from its `rooms` table, is not read.
#[test]
fn space_values_take_the_spaces_own_table() {
    let dir = config("space-values");
    write(
        &dir,
        "accounts/acct-a/settings.yaml",
        &format!(
            "rooms:\n  \"{S}\":\n    writing.composer.markdown: false\nspaces:\n  \"{S}\":\n    writing.composer.read_only: true\n"
        ),
    );
    let mut settings = load(&dir);
    account(&mut settings, "acct-a", "default", NetworkPolicy::Direct);
    let g = graph();
    let keys = [
        "writing.composer.read_only".to_owned(),
        "writing.composer.markdown".to_owned(),
    ];
    let facts = || facts(false, JoinRule::Invite);
    assert_eq!(
        settings.space_values("acct-a", S, facts(), &g, &keys),
        [None, None],
        "the sealed settings were not given yet"
    );
    settings
        .set_rooms("acct-a", RoomsText::Missing)
        .expect("no sealed file");
    assert_eq!(
        settings.space_values("acct-a", S, facts(), &g, &keys),
        [Some(json!(true)), Some(json!(true))]
    );
    assert_eq!(
        settings.room_values("acct-a", S, facts(), &g, &keys),
        [Some(json!(false)), Some(json!(false))]
    );
}

/// A `[thread]` block decides for a lookup that is for a thread and for no
/// other, in the account's file and in a room's own table
/// (configuration.md, The initial set; audit finding S-2, bug B261).
#[test]
fn a_thread_block_decides_for_threads_alone() {
    let dir = config("thread-block");
    write(
        &dir,
        "accounts/acct-a/settings.yaml",
        &format!(
            "privacy.activity.typing_notices: true\n\
             \"[thread]\":\n  privacy.activity.typing_notices: false\n\
             rooms:\n  \"{Y}\":\n    \"[thread]\":\n      writing.composer.markdown: false\n"
        ),
    );
    let mut settings = load(&dir);
    account(&mut settings, "acct-a", "default", NetworkPolicy::Direct);
    settings
        .set_rooms("acct-a", RoomsText::Missing)
        .expect("no sealed file");
    let g = graph();
    let keys = [
        "privacy.activity.typing_notices".to_owned(),
        "writing.composer.markdown".to_owned(),
    ];
    let at = |room, thread| {
        let facts = Facts {
            os: System::Linux,
            thread,
            ..facts(false, JoinRule::Invite)
        };
        settings.room_values("acct-a", room, facts, &g, &keys)
    };
    assert_eq!(at(X, false), [Some(json!(true)), Some(json!(true))]);
    assert_eq!(at(X, true), [Some(json!(false)), Some(json!(true))]);
    assert_eq!(at(Y, false), [Some(json!(true)), Some(json!(true))]);
    assert_eq!(at(Y, true), [Some(json!(false)), Some(json!(false))]);
}

/// `forget_account`, the inverse of `set_account` (accounts-and-crypto.md,
/// Removing an account): a removed account's context resolves nothing and
/// the store holds no file of its own, while another account's context and
/// file stay as they were.
#[test]
fn a_forgotten_account_resolves_nothing_and_leaves_the_others() {
    let key = "security.encryption.receive_from";
    let dir = config("forget");
    write(
        &dir,
        "accounts/acct-gone/settings.toml",
        "[security.encryption]\nreceive_from = \"cross-signed\"\n",
    );
    write(
        &dir,
        "accounts/acct-kept/settings.toml",
        "[security.encryption]\nreceive_from = \"cross-signed\"\n",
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

/// D504 took `notifications.muted` away. A file that still holds it is read
/// as before, with a note, and its other settings count.
#[test]
fn a_file_with_the_removed_mute_is_still_read() {
    let dir = config("removed-mute");
    let file = "accounts/acct-a/settings.toml";
    let text = "[notifications]\nmuted = true\n[notifications.details]\ncontent = \"sender\"\n";
    write(&dir, file, text);
    let mut settings = load(&dir);
    account(&mut settings, "acct-a", "work", NetworkPolicy::Direct);
    let found = settings
        .file(&FileId::Account("acct-a".to_owned()))
        .expect("read");
    let codes: Vec<&str> = found.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(codes, ["unknown-key"]);
    let place = Place::Account;
    let account = "acct-a";
    let stack = settings.stack(&Context::Account { account, place });
    let content = stack.expect("stack").get("notifications.details.content");
    assert_eq!(content.expect("resolves").value, json!("sender"));
}
