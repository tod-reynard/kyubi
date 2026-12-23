// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The timeline filter's shell
//! ([features-and-mscs.md, Timeline filter composition](../../../docs/features-and-mscs.md#timeline-filter-composition)):
//! the core's protocol deny table pinned against ruma's message-like
//! types, events converted into the core's facts, the closure's three
//! terms, and what the actor extracts of an event for the generic
//! fallback.

use std::sync::Arc;

use kyubi_core::registry::EventKind;
use kyubi_core::timeline::{
    EventFacts, EventRole, EventTypeEntry, admits, claim_set, protocol_deny_list, rebuild_due,
};
use kyubi_matrix::account::filter::{TimelineClaims, admitted, event_facts};
use kyubi_matrix::account::rows::FallbackText;
use matrix_sdk::ruma::events::AnySyncTimelineEvent;
use matrix_sdk::ruma::room_version_rules::RoomVersionRules;
use serde_json::json;

/// The ruma-events version the table below was classified against.
const RUMA_EVENTS: &str = "0.36.0";

/// How a message-like type of ruma's table is handled
/// (features-and-mscs.md, the classification table).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    /// Term 1: the SDK shows it.
    Shown,
    /// The SDK aggregates it onto another item.
    Aggregated,
    /// Protocol traffic, on the core's deny table.
    Denied,
    /// Term 3: the generic fallback draws it when no module claims it.
    Fallback,
}

/// Every name of every message-like type in ruma-events 0.36.0's
/// `src/enums.rs`, stable and unstable, classified. When ruma is upgraded
/// this table is classified again against the new table: the version test
/// below fails until it is.
const MESSAGE_LIKE: &[(&str, Class)] = &[
    ("org.matrix.msc1767.audio", Class::Fallback),
    ("m.audio", Class::Fallback),
    ("m.call.answer", Class::Denied),
    ("m.call.invite", Class::Shown),
    ("m.call.hangup", Class::Denied),
    ("m.call.candidates", Class::Denied),
    ("m.call.negotiate", Class::Denied),
    ("m.call.reject", Class::Denied),
    ("m.call.sdp_stream_metadata_changed", Class::Denied),
    ("org.matrix.call.sdp_stream_metadata_changed", Class::Denied),
    ("m.call.select_answer", Class::Denied),
    ("org.matrix.msc1767.emote", Class::Fallback),
    ("m.emote", Class::Fallback),
    ("org.matrix.msc1767.encrypted", Class::Denied),
    ("m.encrypted", Class::Denied),
    ("org.matrix.msc1767.file", Class::Fallback),
    ("m.file", Class::Fallback),
    ("org.matrix.msc1767.image", Class::Fallback),
    ("m.image", Class::Fallback),
    ("m.key.verification.ready", Class::Denied),
    ("m.key.verification.start", Class::Denied),
    ("m.key.verification.cancel", Class::Denied),
    ("m.key.verification.accept", Class::Denied),
    ("m.key.verification.key", Class::Denied),
    ("m.key.verification.mac", Class::Denied),
    ("m.key.verification.done", Class::Denied),
    ("m.location", Class::Fallback),
    ("org.matrix.msc1767.message", Class::Fallback),
    ("m.message", Class::Fallback),
    ("m.poll.start", Class::Fallback),
    ("org.matrix.msc3381.poll.start", Class::Shown),
    ("m.poll.response", Class::Denied),
    ("org.matrix.msc3381.poll.response", Class::Aggregated),
    ("m.poll.end", Class::Denied),
    ("org.matrix.msc3381.poll.end", Class::Aggregated),
    ("org.matrix.msc3672.beacon", Class::Aggregated),
    ("m.beacon", Class::Aggregated),
    ("m.reaction", Class::Aggregated),
    ("m.room.encrypted", Class::Shown),
    ("m.room.message", Class::Shown),
    ("m.room.redaction", Class::Aggregated),
    ("m.sticker", Class::Shown),
    ("org.matrix.msc1767.video", Class::Fallback),
    ("m.video", Class::Fallback),
    ("org.matrix.msc3245.voice.v2", Class::Fallback),
    ("m.voice", Class::Fallback),
    ("org.matrix.msc4075.call.notify", Class::Denied),
    ("m.call.notify", Class::Denied),
    ("org.matrix.msc4075.rtc.notification", Class::Shown),
    ("m.rtc.notification", Class::Shown),
    ("org.matrix.msc4310.rtc.decline", Class::Aggregated),
    ("m.rtc.decline", Class::Aggregated),
];

/// The table above was classified against the ruma-events the lockfile
/// holds. ruma's message-like enum is non-exhaustive outside
/// `ruma_unstable_exhaustive_types`, which kyubi leaves unset, so a type a
/// new ruma adds cannot fail a `match` here: this pin on the version is
/// what makes an upgrade classify the table again.
#[test]
fn the_classification_is_of_the_locked_ruma() {
    let lock: Vec<&str> = include_str!("../../../Cargo.lock").lines().collect();
    let version = lock
        .iter()
        .position(|line| line.trim_end() == "name = \"ruma-events\"")
        .and_then(|at| lock.get(at + 1))
        .and_then(|line| line.trim_end().strip_prefix("version = \""))
        .and_then(|v| v.strip_suffix('"'));
    assert_eq!(
        version,
        Some(RUMA_EVENTS),
        "ruma-events changed: classify MESSAGE_LIKE against its src/enums.rs again"
    );
}

/// The core's deny table holds exactly the types classified as protocol
/// traffic, in both directions (EF-3).
#[test]
fn the_deny_table_is_the_protocol_class() {
    let mut denied: Vec<&str> = MESSAGE_LIKE
        .iter()
        .filter(|(_, class)| *class == Class::Denied)
        .map(|(name, _)| *name)
        .collect();
    let mut table = protocol_deny_list();
    denied.sort_unstable();
    table.sort_unstable();
    assert_eq!(table, denied);
    for name in &table {
        assert!(kyubi_core::timeline::protocol_denied(name), "{name}");
    }
    for (name, class) in MESSAGE_LIKE {
        assert_eq!(
            kyubi_core::timeline::protocol_denied(name),
            *class == Class::Denied,
            "{name}"
        );
    }
}

fn event(value: serde_json::Value) -> AnySyncTimelineEvent {
    serde_json::from_value(value).expect("the fixture is an event")
}

fn message_like(kind: &str, content: &serde_json::Value) -> AnySyncTimelineEvent {
    event(json!({
        "type": kind,
        "event_id": "$e:hs.test",
        "sender": "@alice:hs.test",
        "origin_server_ts": 1,
        "content": content,
    }))
}

/// Events become the core's facts with their kind and type as ruma
/// reports them.
#[test]
fn events_become_facts() {
    let facts = event_facts(&message_like("org.example.note", &json!({ "body": "hi" })));
    assert!(matches!(facts.kind, EventKind::MessageLike));
    assert_eq!(facts.event_type, "org.example.note");
    let state = event(json!({
        "type": "org.example.state",
        "state_key": "",
        "event_id": "$s:hs.test",
        "sender": "@alice:hs.test",
        "origin_server_ts": 1,
        "content": {},
    }));
    let facts = event_facts(&state);
    assert!(matches!(facts.kind, EventKind::State));
    assert_eq!(facts.event_type, "org.example.state");
}

/// The closure's terms: the SDK's own, then the core's claims and
/// fallback with its deny list.
#[test]
fn the_three_terms() {
    let rules = RoomVersionRules::V11;
    let none = TimelineClaims::none();
    // Term 1: a message the SDK shows.
    let text = message_like(
        "m.room.message",
        &json!({ "msgtype": "m.text", "body": "hi" }),
    );
    assert!(admitted(&text, &rules, none.claims()));
    // Term 3: an unknown type reaches the fallback; protocol traffic does
    // not.
    let note = message_like("org.example.note", &json!({ "body": "hi" }));
    assert!(admitted(&note, &rules, none.claims()));
    let step = message_like(
        "m.key.verification.done",
        &json!({ "m.relates_to": { "rel_type": "m.reference", "event_id": "$r:hs.test" } }),
    );
    assert!(!admitted(&step, &rules, none.claims()));
    // A compiled module's aggregation is never admitted, active or not;
    // its item is claimed only while it is active.
    let table = [
        EventTypeEntry {
            kind: EventKind::MessageLike,
            name: "org.example.vote".to_owned(),
            role: EventRole::Aggregation,
            module: 0,
        },
        EventTypeEntry {
            kind: EventKind::State,
            name: "org.example.board".to_owned(),
            role: EventRole::Item,
            module: 0,
        },
    ];
    let vote = message_like("org.example.vote", &json!({}));
    for active in [true, false] {
        let claims = claim_set(&table, &[active]);
        assert!(!admitted(&vote, &rules, &claims));
    }
    let claims = TimelineClaims::new(claim_set(&table, &[true]));
    assert!(admitted(&note, &rules, claims.claims()));
    assert!(!claims.same(&TimelineClaims::new(claim_set(&table, &[true]))));
    assert!(claims.same(&claims.clone()));
}

/// Whether a timeline shows an event of terms 2 and 3, by the sentences of
/// "Timeline filter composition": "A type a module only reads registers
/// nothing in the filter", the first entry that declares it as an item or an
/// aggregation decides its role, an aggregation of "a compiled module,
/// active or not" is "never an item", an item is claimed while its module is
/// active, "also when the deny table lists it", and the fallback admits any
/// other message-like event that is no protocol traffic.
fn shown(table: &[EventTypeEntry], active: &[bool], kind: EventKind, name: &str) -> bool {
    let declared = table
        .iter()
        .find(|entry| entry.kind == kind && entry.name == name && entry.role != EventRole::Hidden);
    let fallback = kind == EventKind::MessageLike && !protocol_deny_list().contains(&name);
    match declared {
        Some(entry) if entry.role == EventRole::Aggregation => false,
        Some(entry) => active[entry.module] || fallback,
        None => fallback,
    }
}

/// Every table of up to three entries, over a type of kyubi's own and one of
/// the deny table, both kinds, every role and two modules, under every gate
/// and every change of the gates; so also a type one module only reads and
/// another registers, in both orders (EF-1 as changed for audit finding
/// G-1). Written by neither Verus role (D77), from
/// features-and-mscs.md.
#[test]
fn a_type_a_module_only_reads_changes_nothing() {
    let names = ["org.example.x", "m.key.verification.done"];
    let kinds = [EventKind::MessageLike, EventKind::State];
    let gates = [[false, false], [false, true], [true, false], [true, true]];
    let mut entries = Vec::new();
    for name in names {
        for kind in kinds {
            for role in [EventRole::Item, EventRole::Aggregation, EventRole::Hidden] {
                for module in 0..2 {
                    entries.push((kind, name, role, module));
                }
            }
        }
    }
    let count = entries.len() + 1;
    for picked in 0..count.pow(3) {
        let table: Vec<EventTypeEntry> = [picked, picked / count, picked / count / count]
            .into_iter()
            .filter_map(|at| entries.get(at % count))
            .map(|(kind, name, role, module)| EventTypeEntry {
                kind: *kind,
                name: (*name).to_owned(),
                role: *role,
                module: *module,
            })
            .collect();
        let answers = gates.map(|active| {
            let claims = claim_set(&table, &active);
            let mut answers = Vec::new();
            for kind in kinds {
                for name in names {
                    let facts = EventFacts {
                        kind,
                        event_type: name.to_owned(),
                    };
                    let answer = admits(&facts, &claims);
                    assert_eq!(answer, shown(&table, &active, kind, name));
                    answers.push(answer);
                }
            }
            answers
        });
        // A timeline is built again exactly when its filter would answer
        // differently.
        for (before, old) in gates.iter().zip(&answers) {
            for (after, new) in gates.iter().zip(&answers) {
                assert_eq!(rebuild_due(&table, before, after), old != new);
            }
        }
    }
}

/// What the actor extracts of an event for the fallback: the type, the
/// `body`, the `m.text` representations and whether it replaces another.
#[test]
fn fallback_text_extraction() {
    let plain = FallbackText::from_json(
        r#"{"type":"org.example.note","content":{"body":"hello","m.text":"hello"}}"#,
    );
    assert_eq!(plain.event_type.as_deref(), Some("org.example.note"));
    assert_eq!(plain.body.as_deref(), Some("hello"));
    assert_eq!(plain.text, [(true, Arc::from("hello"))]);
    assert!(!plain.replaces);

    let reps = FallbackText::from_json(
        r#"{"type":"m.message","content":{"org.matrix.msc1767.text":[
            {"mimetype":"text/html","body":"<b>hi</b>"},
            {"body":"hi"},
            {"mimetype":"text/plain"}]}}"#,
    );
    assert_eq!(reps.body, None);
    assert_eq!(
        reps.text,
        [(false, Arc::from("<b>hi</b>")), (true, Arc::from("hi"))]
    );

    let edit = FallbackText::from_json(
        r#"{"type":"org.example.note","content":{"m.relates_to":{"rel_type":"m.replace","event_id":"$x"}}}"#,
    );
    assert!(edit.replaces);
    assert_eq!(edit.body, None);

    let broken = FallbackText::from_json("not json");
    assert_eq!(broken, FallbackText::default());
}
