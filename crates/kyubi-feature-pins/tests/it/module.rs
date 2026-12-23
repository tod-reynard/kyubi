// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The pins module's declaration (features-and-mscs.md, Adding a module,
//! step 13): its gate through `kyubi-core`'s `resolve` across server
//! versions, flag values, network policies and room facts; its
//! registration, claims, flag and egress declaration.

use kyubi_core::egress::{NetworkPolicy, Transport};
use kyubi_core::gate::{GateReason, ServerTier};
use kyubi_feature_api::FeatureModule as _;
use kyubi_feature_api::events::{EventKind, EventRole};
use kyubi_feature_api::gate::{DestinationClass, TransportNeeds};
use kyubi_feature_api::registry::{ModuleEntry, Modules};
use kyubi_feature_pins::{ID, PINNED_EVENTS, PINS_FLAG, Pins};
use kyubi_matrix::account::facts::{RoomFactsData, SendType, ServerFactsData};

const POLICIES: [NetworkPolicy; 4] = [
    NetworkPolicy::Tor,
    NetworkPolicy::TorExternal,
    NetworkPolicy::Proxy,
    NetworkPolicy::Direct,
];

fn modules() -> Modules {
    Modules::freeze([&Pins as &'static dyn kyubi_feature_api::FeatureModule])
}

fn server(versions: &[(u64, u64)], policy: NetworkPolicy) -> ServerFactsData {
    ServerFactsData {
        versions: versions.to_vec(),
        flags: Vec::new(),
        capabilities: Vec::new(),
        policy,
    }
}

/// A room where the user has `power` and pinning needs `needed`; `listed`
/// says whether the facts list the level at all.
fn room(power: i64, needed: i64, listed: bool, creator: bool) -> RoomFactsData {
    RoomFactsData {
        creators_unlimited: creator,
        is_creator: creator,
        power,
        levels: if listed {
            vec![(
                SendType {
                    event_type: PINNED_EVENTS.to_owned(),
                    state: true,
                },
                needed,
            )]
        } else {
            Vec::new()
        },
        extensible_events: false,
        encrypted: false,
        is_space: false,
    }
}

/// Account level: the module is client-only, so it is active whenever the
/// flag is on, whatever the server or the network policy; the tier is
/// `Spec` from v1.1 and `Unstable` before. No room predicate is asked.
#[test]
fn the_account_level_gate_follows_the_flag_alone() {
    let servers: [(&[(u64, u64)], ServerTier); 4] = [
        (&[], ServerTier::Unstable),
        (&[(1, 0)], ServerTier::Unstable),
        (&[(1, 1)], ServerTier::Spec),
        (&[(1, 0), (1, 18)], ServerTier::Spec),
    ];
    for (versions, tier) in servers {
        for policy in POLICIES {
            for flag in [false, true] {
                let answers = modules().resolve(
                    &mut |_m: &ModuleEntry| flag,
                    &server(versions, policy),
                    None,
                );
                let (id, r) = answers.first().expect("one module");
                assert_eq!(*id, ID);
                assert_eq!(r.active, flag, "{versions:?}, flag {flag}");
                assert_eq!(r.tier, tier);
                assert_eq!(
                    r.reason,
                    if flag {
                        GateReason::Active(tier)
                    } else {
                        GateReason::Flag
                    }
                );
            }
        }
    }
}

/// Room level: active exactly where the user may send the state event,
/// as the core's GT-6 decides it: the level reached, or an unlimited
/// creator; a type the facts do not list cannot be sent.
#[test]
fn the_room_level_gate_is_may_send_the_state_event() {
    let cases = [
        (room(50, 50, true, false), true),
        (room(100, 50, true, false), true),
        (room(0, 50, true, false), false),
        (room(0, 0, false, false), false),
        (room(0, 100, true, true), true),
    ];
    for (facts, may) in cases {
        for flag in [false, true] {
            let answers = modules().resolve(
                &mut |_m: &ModuleEntry| flag,
                &server(&[(1, 12)], NetworkPolicy::Direct),
                Some(&facts),
            );
            let (_, r) = answers.first().expect("one module");
            assert_eq!(r.active, flag && may, "power {}, flag {flag}", facts.power);
            let reason = match (flag, may) {
                (false, _) => GateReason::Flag,
                (true, false) => GateReason::Room,
                (true, true) => GateReason::Active(ServerTier::Spec),
            };
            assert_eq!(r.reason, reason);
        }
    }
}

/// The room watch asks the actor for the pinned-events state level, so
/// the room facts carry what the predicate reads.
#[test]
fn the_room_watch_asks_for_the_state_level() {
    assert_eq!(
        modules().send_types(),
        [SendType {
            event_type: PINNED_EVENTS.to_owned(),
            state: true,
        }]
    );
}

/// The module registers through `inventory`, once.
#[test]
fn the_module_is_registered() {
    let modules = Modules::collect();
    let found: Vec<_> = modules.modules().iter().filter(|m| m.id == ID).collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].flag_key.as_deref(), Some("features.pins"));
}

/// Its claims: the two actions and their bindings, and one hidden state
/// type; no timeline item, aggregation, renderer or command.
#[test]
fn the_module_claims_its_actions_and_a_hidden_state_type() {
    let claims = modules().claims();
    assert_eq!(claims.ids, ["pins"]);
    assert_eq!(claims.item_types, []);
    assert_eq!(claims.aggregation_types, []);
    assert_eq!(claims.renderer_keys, []);
    assert_eq!(claims.commands, []);
    assert_eq!(
        claims.actions,
        [("pins", "pins::Pin"), ("pins", "pins::Unpin")]
    );
    assert_eq!(
        claims.bindings,
        [
            ("pins", ("Timeline && !Input", "space p p")),
            ("pins", ("Timeline && !Input", "space p u")),
        ]
    );
    let [spec] = Pins.event_types() else {
        unreachable!("one event type");
    };
    assert_eq!(spec.stable, PINNED_EVENTS);
    assert_eq!(spec.kind, EventKind::State);
    assert_eq!(spec.role, EventRole::Hidden);
    assert_eq!(spec.unstable, [] as [&str; 0]);
}

/// The flag: `features.pins`, on by default.
#[test]
fn the_flag_is_on_by_default() {
    let meta = PINS_FLAG.metas.first().expect("one setting");
    assert_eq!(meta.key, "features.pins");
    assert_eq!(
        (meta.default_value)().expect("default"),
        serde_json::Value::Bool(true)
    );
    assert_eq!(PINS_FLAG.feature, Some("pins"));
}

/// Egress: the account's homeserver alone, over TCP, HTTP only (D16).
#[test]
fn the_module_reaches_only_the_homeserver() {
    let gate = Pins.gate();
    assert_eq!(gate.transport, TransportNeeds::HttpOnly);
    assert!(gate.capability.is_none());
    let [need] = gate.egress else {
        unreachable!("one egress need");
    };
    assert_eq!(need.destination, DestinationClass::Homeserver);
    assert!(matches!(need.transport, Transport::Tcp));
    assert!(need.switch.is_none());
}
