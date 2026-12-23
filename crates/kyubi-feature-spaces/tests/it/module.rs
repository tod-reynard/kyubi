// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The spaces module's declaration (features-and-mscs.md, Adding a module,
//! step 13): its gate through `kyubi-core`'s `resolve` across every server
//! tier, flag value and network policy; its registration; its event types;
//! and its egress declaration, which names the homeserver and other
//! homeservers through it, and no third party.

use kyubi_core::egress::{NetworkPolicy, Transport};
use kyubi_core::gate::{GateReason, ServerTier};
use kyubi_feature_api::FeatureModule as _;
use kyubi_feature_api::events::{EventKind, EventRole};
use kyubi_feature_api::gate::{DestinationClass, TransportNeeds};
use kyubi_feature_api::registry::{ModuleEntry, Modules};
use kyubi_feature_spaces::{ID, SPACES_FLAG, Spaces};
use kyubi_matrix::account::facts::ServerFactsData;

const POLICIES: [NetworkPolicy; 4] = [
    NetworkPolicy::Tor,
    NetworkPolicy::TorExternal,
    NetworkPolicy::Proxy,
    NetworkPolicy::Direct,
];

fn facts(versions: &[(u64, u64)], policy: NetworkPolicy) -> ServerFactsData {
    ServerFactsData {
        versions: versions.to_vec(),
        // Flags change nothing: the requirement names none.
        flags: vec![("org.matrix.msc2946".to_owned(), true)],
        capabilities: Vec::new(),
        policy,
    }
}

/// Every combination of server versions, flag and network policy: active
/// exactly when the flag is on and the server advertises v1.2 or later,
/// at tier `Spec`; the network policy never matters, as the module makes
/// HTTP requests only.
#[test]
fn the_gate_resolves_across_tiers_flags_and_policies() {
    let modules = Modules::freeze([&Spaces as &'static dyn kyubi_feature_api::FeatureModule]);
    let servers: [(&[(u64, u64)], bool); 5] = [
        (&[], false),
        (&[(1, 1)], false),
        (&[(1, 2)], true),
        (&[(1, 0), (1, 12)], true),
        (&[(2, 0)], true),
    ];
    for (versions, supported) in servers {
        for policy in POLICIES {
            for flag in [false, true] {
                let answers =
                    modules.resolve(&mut |_m: &ModuleEntry| flag, &facts(versions, policy), None);
                let (id, r) = answers.first().expect("one module");
                assert_eq!(*id, ID);
                let want = flag && supported;
                assert_eq!(r.active, want, "{versions:?}, flag {flag}");
                assert_eq!(
                    r.tier,
                    if supported {
                        ServerTier::Spec
                    } else {
                        ServerTier::Unsupported
                    }
                );
                let reason = match (flag, supported) {
                    (false, _) => GateReason::Flag,
                    (true, false) => GateReason::Server,
                    (true, true) => GateReason::Active(ServerTier::Spec),
                };
                assert_eq!(r.reason, reason);
            }
        }
    }
}

/// The module registers through `inventory`: the binary's frozen modules
/// hold it, once.
#[test]
fn the_module_is_registered() {
    let modules = Modules::collect();
    let found: Vec<_> = modules.modules().iter().filter(|m| m.id == ID).collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].flag_key, "features.spaces");
    assert_eq!(Spaces.info().mscs, &[1772, 2946]);
}

/// Its claims: no timeline item type, aggregation, renderer or command, so
/// it can clash with no other module's; the two state types it reads are
/// hidden.
#[test]
fn the_module_claims_only_hidden_state_types() {
    let modules = Modules::freeze([&Spaces as &'static dyn kyubi_feature_api::FeatureModule]);
    let claims = modules.claims();
    assert_eq!(claims.ids, ["spaces"]);
    assert_eq!(claims.item_types, []);
    assert_eq!(claims.aggregation_types, []);
    assert_eq!(claims.renderer_keys, []);
    assert_eq!(claims.commands, []);
    let types: Vec<_> = Spaces.event_types().iter().map(|t| t.stable).collect();
    assert_eq!(types, ["m.space.child", "m.space.parent"]);
    for t in Spaces.event_types() {
        assert_eq!(t.kind, EventKind::State);
        assert_eq!(t.role, EventRole::Hidden);
        assert!(t.unstable.is_empty(), "spec v1.2 names only");
    }
}

/// The browser's actions are the module's, in the `spaces::` namespace,
/// with the names the design gives them; every default binding names one
/// of them, once per (context, keystrokes); and every action is reachable
/// from a key (D25).
#[test]
fn every_action_and_binding_is_in_the_spaces_namespace() {
    let modules = Modules::freeze([&Spaces as &'static dyn kyubi_feature_api::FeatureModule]);
    let claims = modules.claims();
    let actions: Vec<&str> = claims.actions.iter().map(|(_, a)| *a).collect();
    assert_eq!(
        actions,
        [
            "spaces::OpenBrowser",
            "spaces::SelectNext",
            "spaces::SelectPrev",
            "spaces::Open",
            "spaces::LoadMore",
            "spaces::Join",
            "spaces::ConfirmJoin",
            "spaces::CancelJoin",
            "spaces::NextAccount",
            "spaces::PrevAccount",
            "spaces::Preview",
            "spaces::ClosePreview",
            "spaces::Leave",
            "spaces::ToggleLeaveRoom",
            "spaces::ConfirmLeave",
            "spaces::CancelLeave",
            "spaces::AddChild",
            "spaces::RemoveChild",
            "spaces::NextEditor",
            "spaces::ConfirmEdit",
            "spaces::CancelEdit",
            "spaces::Expand",
            "spaces::Collapse",
            "spaces::ToggleHomeSpace",
        ]
    );
    let mut seen = Vec::new();
    for binding in Spaces.keybindings() {
        assert!(actions.contains(&binding.action), "{}", binding.action);
        let key = (binding.context, binding.keystrokes);
        assert!(!seen.contains(&key), "{key:?} bound twice");
        seen.push(key);
    }
    for action in &actions {
        assert!(
            Spaces.keybindings().iter().any(|b| b.action == *action),
            "{action} has no binding"
        );
    }
    for entry in modules.actions() {
        assert_eq!(entry.palette.category, "Spaces");
    }
}

/// The flag: `features.spaces`, on by default, `replace`, room scope.
#[test]
fn the_flag_is_on_by_default() {
    let meta = SPACES_FLAG.metas.first().expect("one setting");
    assert_eq!(meta.key, "features.spaces");
    assert_eq!(
        (meta.default_value)().expect("default"),
        serde_json::Value::Bool(true)
    );
    assert_eq!(SPACES_FLAG.feature, Some("spaces"));
    assert_eq!(Spaces.settings().len(), 1);
}

/// Egress: the account's homeserver and other homeservers through it,
/// over TCP, with no switch; no third party, no UDP, HTTP only. So the
/// module needs no egress inventory row of its own (D16).
#[test]
fn the_module_reaches_no_third_party() {
    let gate = Spaces.gate();
    assert_eq!(gate.transport, TransportNeeds::HttpOnly);
    assert!(gate.capability.is_none());
    assert!(gate.room.is_none());
    let destinations: Vec<_> = gate.egress.iter().map(|e| e.destination).collect();
    assert_eq!(
        destinations,
        [
            DestinationClass::Homeserver,
            DestinationClass::OtherHomeserver
        ]
    );
    for need in gate.egress {
        assert!(matches!(need.transport, Transport::Tcp));
        assert!(need.switch.is_none());
    }
}
