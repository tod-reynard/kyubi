// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The conversions at the gate's boundary: a declared `Gate` into the
//! core's `CoreGate`, and the actor's fact mirrors into the core's facts.
//! They copy every field and decide nothing; `resolve` is checked here only
//! to show the converted values reach it.

use kyubi_core::egress::{NetworkPolicy, Transport};
use kyubi_core::gate::{self as core, GateReason, ServerTier};
use kyubi_feature_api::gate::{
    DestinationClass, EgressNeed, Gate, Maturity, RoomFeature, RoomPredicate, ServerRequirement,
    SpecVersion, TransportNeeds,
};
use kyubi_matrix::account::facts::{RoomFactsData, SendType, ServerFactsData, version_parts};

static PARTS: [RoomPredicate; 3] = [
    RoomPredicate::CanSend("m.poll.start"),
    RoomPredicate::CanSendState("m.room.pinned_events"),
    RoomPredicate::CanSend("m.poll.start"),
];

static ANY: [RoomPredicate; 2] = [
    RoomPredicate::IsSpace,
    RoomPredicate::RoomVersionFeature(RoomFeature::PrivilegedCreators),
];

static TIERED: Gate = Gate {
    maturity: Maturity::Accepted,
    server: ServerRequirement::Tiered {
        spec: Some(SpecVersion::new(1, 4)),
        stable_flag: Some("org.matrix.msc3440.stable"),
        unstable_flag: Some("org.matrix.msc3440"),
    },
    capability: Some("m.thread_capability"),
    transport: TransportNeeds::MediaOutsideHttp,
    egress: &[EgressNeed {
        destination: DestinationClass::Homeserver,
        transport: Transport::Tcp,
        switch: None,
    }],
    room: Some(RoomPredicate::All(&PARTS)),
};

#[test]
fn a_tiered_gate_converts_field_for_field() {
    let core = TIERED.to_core();
    match core.server {
        core::ServerRequirement::Tiered {
            version: Some(v),
            stable_flag: Some(stable),
            unstable_flag: Some(unstable),
        } => {
            assert_eq!((v.major, v.minor), (1, 4));
            assert_eq!(stable, "org.matrix.msc3440.stable");
            assert_eq!(unstable, "org.matrix.msc3440");
        }
        _ => panic!("the requirement changed shape"),
    }
    assert_eq!(core.capability.as_deref(), Some("m.thread_capability"));
    assert!(matches!(
        core.transport,
        core::TransportNeeds::MediaOutsideHttp
    ));
    match core.room {
        Some(core::RoomPredicate::All(parts)) => {
            assert_eq!(parts.len(), 3);
            assert!(matches!(&parts[0], core::RoomPredicate::CanSend(t) if t == "m.poll.start"));
            assert!(
                matches!(&parts[1], core::RoomPredicate::CanSendState(t) if t == "m.room.pinned_events")
            );
        }
        _ => panic!("the predicate changed shape"),
    }
}

#[test]
fn a_client_only_gate_and_every_predicate_convert() {
    let gate = Gate {
        maturity: Maturity::Spec,
        server: ServerRequirement::ClientOnly {
            stable_since: Some(SpecVersion::new(1, 7)),
        },
        capability: None,
        transport: TransportNeeds::Webview,
        egress: &[],
        room: Some(RoomPredicate::Any(&ANY)),
    };
    let core = gate.to_core();
    assert!(matches!(
        core.server,
        core::ServerRequirement::ClientOnly { stable_since: Some(v) } if v.major == 1 && v.minor == 7
    ));
    assert!(core.capability.is_none());
    assert!(matches!(core.transport, core::TransportNeeds::Webview));
    match core.room {
        Some(core::RoomPredicate::Any(parts)) => {
            assert!(matches!(parts[0], core::RoomPredicate::IsSpace));
            assert!(matches!(
                parts[1],
                core::RoomPredicate::RoomVersionFeature(core::RoomFeature::PrivilegedCreators)
            ));
        }
        _ => panic!("the predicate changed shape"),
    }
    for (predicate, expected) in [
        (
            RoomPredicate::RoomVersionFeature(RoomFeature::ExtensibleEvents),
            "extensible",
        ),
        (RoomPredicate::Encrypted, "encrypted"),
    ] {
        let gate = Gate {
            room: Some(predicate),
            ..gate
        };
        let converted = match gate.to_core().room {
            Some(core::RoomPredicate::RoomVersionFeature(core::RoomFeature::ExtensibleEvents)) => {
                "extensible"
            }
            Some(core::RoomPredicate::Encrypted) => "encrypted",
            _ => "other",
        };
        assert_eq!(converted, expected);
    }
}

#[test]
fn send_types_are_listed_once_in_order() {
    assert_eq!(
        TIERED.send_types(),
        vec![("m.poll.start", false), ("m.room.pinned_events", true)]
    );
    let none = Gate {
        room: None,
        ..TIERED
    };
    assert_eq!(none.send_types(), []);
}

#[test]
fn version_strings_split_into_parts() {
    assert_eq!(version_parts("v1.12"), Some((1, 12)));
    assert_eq!(version_parts("v2.0"), Some((2, 0)));
    assert_eq!(version_parts("r0.6.1"), None);
    assert_eq!(version_parts("v1"), None);
}

#[test]
fn fact_mirrors_convert_and_reach_resolve() {
    let server = ServerFactsData {
        versions: vec![(1, 3)],
        flags: vec![("org.matrix.msc3440".to_owned(), true)],
        capabilities: vec![("m.thread_capability".to_owned(), true)],
        policy: NetworkPolicy::Direct,
    };
    let core_server = server.to_core();
    assert_eq!(core_server.versions.len(), 1);
    assert_eq!(core_server.unstable_features[0].name, "org.matrix.msc3440");
    assert!(core_server.capabilities[0].enabled);
    let room = RoomFactsData {
        power: 50,
        levels: vec![
            (
                SendType {
                    event_type: "m.poll.start".to_owned(),
                    state: false,
                },
                0,
            ),
            (
                SendType {
                    event_type: "m.room.pinned_events".to_owned(),
                    state: true,
                },
                50,
            ),
        ],
        ..RoomFactsData::default()
    };
    let core_room = room.to_core();
    assert_eq!(core_room.levels.len(), 2);
    assert!(core_room.levels[1].state);
    assert_eq!(core_room.levels[1].level, 50);

    let http = Gate {
        transport: TransportNeeds::HttpOnly,
        ..TIERED
    };
    let r = core::resolve(&http.to_core(), true, &core_server, Some(&core_room));
    assert!(r.active);
    assert!(matches!(r.tier, ServerTier::Unstable));
    // The same module needs media outside HTTP: never on a Tor account.
    let tor = ServerFactsData {
        policy: NetworkPolicy::Tor,
        ..server
    };
    let r = core::resolve(&TIERED.to_core(), true, &tor.to_core(), None);
    assert!(matches!(r.reason, GateReason::NetworkPolicy));
}
