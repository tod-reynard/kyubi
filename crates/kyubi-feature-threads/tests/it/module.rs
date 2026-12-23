// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The threads module's declaration (features-and-mscs.md, Adding a
//! module, step 13): its gate through `kyubi-core`'s `resolve` across every
//! server tier, flag value and network policy; its registration; its
//! actions, bindings and settings; and its egress declaration, which names
//! the account's homeserver alone.

use kyubi_core::egress::{NetworkPolicy, Transport};
use kyubi_core::gate::{GateReason, ServerTier};
use kyubi_feature_api::FeatureModule as _;
use kyubi_feature_api::gate::{DestinationClass, TransportNeeds};
use kyubi_feature_api::registry::{ModuleEntry, Modules};
use kyubi_feature_threads::{ID, Notify, THREADS_FLAG, ThreadSettings, Threads};
use kyubi_matrix::account::facts::ServerFactsData;
use kyubi_settings::Setting as _;

const POLICIES: [NetworkPolicy; 4] = [
    NetworkPolicy::Tor,
    NetworkPolicy::TorExternal,
    NetworkPolicy::Proxy,
    NetworkPolicy::Direct,
];

/// One server: its versions, its `unstable_features` and the tier it gives.
type Server = (&'static [(u64, u64)], &'static [&'static str], ServerTier);

fn module() -> Modules {
    Modules::freeze([&Threads as &'static dyn kyubi_feature_api::FeatureModule])
}

fn facts(versions: &[(u64, u64)], flags: &[&str], policy: NetworkPolicy) -> ServerFactsData {
    ServerFactsData {
        versions: versions.to_vec(),
        flags: flags.iter().map(|f| ((*f).to_owned(), true)).collect(),
        capabilities: Vec::new(),
        policy,
    }
}

/// Every combination of server facts, flag and network policy: active
/// exactly when the flag is on and the server serves threads, at tier
/// `Spec` from v1.4 and `StableFlag` before it with
/// `org.matrix.msc3440.stable`. The MSC4306 flag alone opens nothing: the
/// module stays usable without subscriptions (TH-11). The network policy
/// never matters, as the module makes HTTP requests only.
#[test]
fn the_gate_resolves_across_tiers_flags_and_policies() {
    let modules = module();
    let servers: [Server; 6] = [
        (&[], &[], ServerTier::Unsupported),
        (&[(1, 3)], &[], ServerTier::Unsupported),
        (&[(1, 3)], &["org.matrix.msc4306"], ServerTier::Unsupported),
        (
            &[(1, 3)],
            &["org.matrix.msc3440.stable"],
            ServerTier::StableFlag,
        ),
        (&[(1, 4)], &[], ServerTier::Spec),
        (
            &[(1, 0), (1, 12)],
            &["org.matrix.msc4306"],
            ServerTier::Spec,
        ),
    ];
    for (versions, flags, tier) in servers {
        let supported = tier != ServerTier::Unsupported;
        for policy in POLICIES {
            for flag in [false, true] {
                let answers = modules.resolve(
                    &mut |_m: &ModuleEntry| flag,
                    &facts(versions, flags, policy),
                    None,
                );
                let (id, r) = answers.first().expect("one module");
                assert_eq!(*id, ID);
                assert_eq!(
                    r.active,
                    flag && supported,
                    "{versions:?} {flags:?}, flag {flag}"
                );
                assert_eq!(r.tier, tier);
                let reason = match (flag, supported) {
                    (false, _) => GateReason::Flag,
                    (true, false) => GateReason::Server,
                    (true, true) => GateReason::Active(tier),
                };
                assert_eq!(r.reason, reason);
            }
        }
    }
}

/// The module registers through `inventory`: the binary's frozen modules
/// hold it, once, with its MSCs.
#[test]
fn the_module_is_registered() {
    let modules = Modules::collect();
    let found: Vec<_> = modules.modules().iter().filter(|m| m.id == ID).collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].flag_key.as_deref(), Some("features.threads"));
    assert_eq!(Threads.info().mscs, &[3440, 3771, 3773, 4306, 4308]);
}

/// Its claims: no event type of its own (`m.thread` is a relation, which
/// the SDK reads), no renderer or command; every action in the `threads::`
/// namespace, and every default binding naming one of them, once per
/// (context, keystrokes).
#[test]
fn every_action_and_binding_is_in_the_threads_namespace() {
    let modules = module();
    let claims = modules.claims();
    assert_eq!(claims.ids, ["threads"]);
    assert_eq!(claims.item_types.len(), 0, "no {}", stringify!(item_types));
    assert_eq!(
        claims.aggregation_types.len(),
        0,
        "no {}",
        stringify!(aggregation_types)
    );
    assert_eq!(
        claims.renderer_keys.len(),
        0,
        "no {}",
        stringify!(renderer_keys)
    );
    assert_eq!(claims.commands.len(), 0, "no {}", stringify!(commands));
    let actions: Vec<&str> = claims.actions.iter().map(|(_, a)| *a).collect();
    assert_eq!(actions.len(), 17);
    for action in &actions {
        assert!(action.starts_with("threads::"), "{action}");
    }
    for name in [
        "threads::Open",
        "threads::ReplyInThread",
        "threads::Close",
        "threads::ToggleSubscription",
        "threads::NextUnread",
        "threads::PrevUnread",
    ] {
        assert!(actions.contains(&name), "the design's action {name}");
    }
    let mut seen = Vec::new();
    for binding in Threads.keybindings() {
        assert!(actions.contains(&binding.action), "{}", binding.action);
        let key = (binding.context, binding.keystrokes);
        assert!(!seen.contains(&key), "{key:?} bound twice");
        seen.push(key);
    }
    // Every action is reachable from a key (D25).
    for action in &actions {
        assert!(
            Threads.keybindings().iter().any(|b| b.action == *action),
            "{action} has no binding"
        );
    }
    // `shift-p` in a thread panel is the core's `panel::KeepOpen`.
    assert!(
        !Threads
            .keybindings()
            .iter()
            .any(|b| b.keystrokes == "shift-p")
    );
}

/// The settings `kyubi_matrix::account::Threading` reads when an account's
/// client is built are the module's flag and `threads.subscriptions`, each
/// a setting the module registers: the settings editor says a change to
/// them takes effect at the account's next start.
#[test]
fn the_flag_and_subscriptions_take_effect_at_the_next_start() {
    assert_eq!(
        Threads.start_settings(),
        ["features.threads", "threads.subscriptions"]
    );
    for key in Threads.start_settings() {
        assert!(
            Threads
                .settings()
                .iter()
                .any(|group| group.metas.iter().any(|m| m.key == *key)),
            "{key} is the module's setting"
        );
    }
}

/// The flag: `features.threads`, on by default, `replace`, account scope; the
/// module's own settings under `threads.`, with their defaults:
/// subscriptions on (D49), threads opening in a split, and replies
/// notifying for subscribed threads.
#[test]
fn the_flag_and_settings_have_their_defaults() {
    let meta = THREADS_FLAG.metas.first().expect("one setting");
    assert_eq!(meta.key, "features.threads");
    assert_eq!(
        (meta.default_value)().expect("default"),
        serde_json::Value::Bool(true)
    );
    // Hiding replies is decided for the whole account, so off can be kept no
    // narrower (D650).
    assert_eq!(meta.max_scope, kyubi_settings::Scope::Account);
    assert_eq!(meta.merge, kyubi_settings::MergeKind::Replace);
    assert_eq!(THREADS_FLAG.feature, Some("threads"));
    let group = ThreadSettings::GROUP;
    assert_eq!(group.feature, Some("threads"));
    let keys: Vec<&str> = group.metas.iter().map(|m| m.key).collect();
    assert_eq!(
        keys,
        [
            "threads.open_in",
            "threads.tab_replaces",
            "threads.subscriptions",
            "threads.notify"
        ]
    );
    let default = |key: &str| {
        let meta = group.metas.iter().find(|m| m.key == key).expect(key);
        (meta.default_value)().expect("default")
    };
    assert_eq!(default("threads.open_in"), serde_json::json!("split"));
    // D60: a thread opened as a tab replaces the earlier thread tab.
    assert_eq!(default("threads.tab_replaces"), serde_json::json!(true));
    assert_eq!(default("threads.subscriptions"), serde_json::json!(true));
    assert_eq!(default("threads.notify"), serde_json::json!("subscribed"));
    let scope = |key: &str| {
        group
            .metas
            .iter()
            .find(|m| m.key == key)
            .expect(key)
            .max_scope
    };
    assert_eq!(scope("threads.open_in"), kyubi_settings::Scope::Profile);
    assert_eq!(
        scope("threads.tab_replaces"),
        kyubi_settings::Scope::Profile
    );
    assert_eq!(
        scope("threads.subscriptions"),
        kyubi_settings::Scope::Account
    );
    assert_eq!(scope("threads.notify"), kyubi_settings::Scope::Room);
    assert_eq!(Threads.settings().len(), 2);
}

/// `threads.notify` converts one to one into the core's `ThreadNotify`.
#[test]
fn notify_converts_to_the_core() {
    use kyubi_core::thread_rules::ThreadNotify;
    assert!(matches!(
        Notify::Subscribed.to_core(),
        ThreadNotify::Subscribed
    ));
    assert!(matches!(Notify::All.to_core(), ThreadNotify::All));
    assert!(matches!(Notify::Mentions.to_core(), ThreadNotify::Mentions));
}

/// Egress: the account's homeserver alone, over TCP, with no switch; no
/// third party, no UDP, HTTP only. So the module needs no egress inventory
/// row of its own (D16).
#[test]
fn the_module_reaches_only_its_homeserver() {
    let gate = Threads.gate();
    assert_eq!(gate.transport, TransportNeeds::HttpOnly);
    assert!(gate.capability.is_none());
    assert!(gate.room.is_none());
    assert_eq!(gate.egress.len(), 1);
    for need in gate.egress {
        assert_eq!(need.destination, DestinationClass::Homeserver);
        assert!(matches!(need.transport, Transport::Tcp));
        assert!(need.switch.is_none());
    }
}
