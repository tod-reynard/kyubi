// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The reporting module's declaration (features-and-mscs.md, Adding a
//! module, step 13): its gate through `kyubi-core`'s `resolve` across
//! server versions, flag values and network policies; its registration,
//! claims, flag and egress declaration.

use kyubi_core::egress::{NetworkPolicy, Transport};
use kyubi_core::gate::{GateReason, ServerTier};
use kyubi_feature_api::FeatureModule as _;
use kyubi_feature_api::gate::{DestinationClass, TransportNeeds};
use kyubi_feature_api::registry::{ModuleEntry, Modules};
use kyubi_feature_reporting::{ID, REPORTING_FLAG, Reporting};
use kyubi_matrix::account::facts::{RoomFactsData, ServerFactsData};

const POLICIES: [NetworkPolicy; 4] = [
    NetworkPolicy::Tor,
    NetworkPolicy::TorExternal,
    NetworkPolicy::Proxy,
    NetworkPolicy::Direct,
];

fn modules() -> Modules {
    Modules::freeze([&Reporting as &'static dyn kyubi_feature_api::FeatureModule])
}

fn server(versions: &[(u64, u64)], policy: NetworkPolicy) -> ServerFactsData {
    ServerFactsData {
        versions: versions.to_vec(),
        // The MSCs name no flag, so a flag changes nothing.
        flags: vec![("org.matrix.msc4260".to_owned(), true)],
        capabilities: Vec::new(),
        policy,
    }
}

/// Active exactly when the flag is on and the server advertises v1.1 or
/// later (event reports), at tier `Spec`, whether or not it advertises
/// v1.13 or v1.14 (room and user reports fall back to their unstable
/// paths, which ruma picks); the network policy never matters, and no
/// room fact does.
#[test]
fn the_gate_resolves_across_tiers_flags_and_policies() {
    let servers: [(&[(u64, u64)], bool); 6] = [
        (&[], false),
        (&[(1, 0)], false),
        (&[(1, 1)], true),
        (&[(1, 12)], true),
        (&[(1, 13)], true),
        (&[(1, 14), (1, 18)], true),
    ];
    let room = RoomFactsData {
        creators_unlimited: false,
        is_creator: false,
        power: 0,
        levels: Vec::new(),
        extensible_events: false,
        encrypted: true,
        is_space: false,
    };
    for (versions, supported) in servers {
        for policy in POLICIES {
            for flag in [false, true] {
                for facts in [None, Some(&room)] {
                    let answers = modules().resolve(
                        &mut |_m: &ModuleEntry| flag,
                        &server(versions, policy),
                        facts,
                    );
                    let (id, r) = answers.first().expect("one module");
                    assert_eq!(*id, ID);
                    assert_eq!(r.active, flag && supported, "{versions:?}, flag {flag}");
                    let tier = if supported {
                        ServerTier::Spec
                    } else {
                        ServerTier::Unsupported
                    };
                    assert_eq!(r.tier, tier);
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
}

/// The module registers through `inventory`, once.
#[test]
fn the_module_is_registered() {
    let modules = Modules::collect();
    let found: Vec<_> = modules.modules().iter().filter(|m| m.id == ID).collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].flag_key.as_deref(), Some("features.reporting"));
    assert_eq!(Reporting.info().mscs, &[4151, 4260, 4277]);
}

/// Its claims: three actions and their bindings, `space r r` in the
/// navigator and `space r u` in a members view as well; no event type,
/// renderer or command, and no room predicate to watch.
#[test]
fn the_module_claims_its_actions_alone() {
    let modules = modules();
    let claims = modules.claims();
    assert_eq!(claims.ids, ["reporting"]);
    assert_eq!(claims.item_types, []);
    assert_eq!(claims.aggregation_types, []);
    assert_eq!(claims.renderer_keys, []);
    assert_eq!(claims.commands, []);
    assert_eq!(
        claims.actions,
        [
            ("reporting", "reporting::ReportRoom"),
            ("reporting", "reporting::ReportEvent"),
            ("reporting", "reporting::ReportUser"),
        ]
    );
    let keys: Vec<_> = claims.bindings.iter().map(|(_, (_, k))| *k).collect();
    assert_eq!(
        keys,
        [
            "space r r",
            "space r e",
            "space r u",
            "space r r",
            "space r u",
            "space r u"
        ]
    );
    let contexts: Vec<_> = Reporting
        .keybindings()
        .iter()
        .map(|b| (b.context, b.action))
        .collect();
    assert_eq!(
        contexts.get(3),
        Some(&("Navigator && !Input", "reporting::ReportRoom"))
    );
    assert_eq!(
        contexts.last(),
        Some(&("Person && !Input && !chat_asking", "reporting::ReportUser"))
    );
    assert_eq!(Reporting.event_types().len(), 0);
    assert_eq!(modules.send_types().len(), 0);
}

/// The flag: `features.reporting`, on by default, account scope.
#[test]
fn the_flag_is_on_by_default() {
    let meta = REPORTING_FLAG.metas.first().expect("one setting");
    assert_eq!(meta.key, "features.reporting");
    assert_eq!(
        (meta.default_value)().expect("default"),
        serde_json::Value::Bool(true)
    );
    assert_eq!(REPORTING_FLAG.feature, Some("reporting"));
    // The members, a person and the navigator offer reports by the account's
    // answer, so off can be kept no narrower (D650).
    assert_eq!(meta.max_scope, kyubi_settings::Scope::Account);
}

/// Egress: the account's homeserver alone, over TCP, HTTP only; never the
/// reported room's or user's server (D16).
#[test]
fn the_module_reaches_only_the_homeserver() {
    let gate = Reporting.gate();
    assert_eq!(gate.transport, TransportNeeds::HttpOnly);
    assert!(gate.capability.is_none());
    assert!(gate.room.is_none());
    let [need] = gate.egress else {
        unreachable!("one egress need");
    };
    assert_eq!(need.destination, DestinationClass::Homeserver);
    assert!(matches!(need.transport, Transport::Tcp));
    assert!(need.switch.is_none());
}
