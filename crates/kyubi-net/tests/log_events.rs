// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi-net`'s pinned log event names (testing-and-automation.md, layer
//! 7; D22): the declared list against a checked-in file, and the form of
//! every name and field. `kyubi-matrix`'s `tests/log_events.rs` walks every
//! crate's sources, this one's included, for events without a declared name.

use kyubi_net::log_events::EVENTS;

/// Field names that would be meant to hold what no field may.
const DENIED_FIELDS: &[&str] = &[
    "host",
    "port",
    "user",
    "pass",
    "password",
    "slot",
    "token",
    "homeserver",
    "onion",
];

/// The declared list equals the pinned file. A change is a diff here that
/// its commit justifies.
#[test]
fn declared_events_match_the_pinned_list() {
    let declared: Vec<String> = EVENTS
        .iter()
        .map(|e| {
            let fields: Vec<String> = e.fields.iter().map(|(n, t)| format!("{n}:{t}")).collect();
            format!("{} {} {}", e.name, e.level, fields.join(","))
        })
        .collect();
    let pinned: Vec<&str> = include_str!("golden/log-events.txt")
        .lines()
        .filter(|l| !l.is_empty())
        .collect();
    assert_eq!(declared, pinned);
}

/// Every name is `net.` and lowercase words; every field has a JSON type
/// and none is meant to carry a destination or a credential.
#[test]
fn names_and_fields_carry_no_data() {
    for event in EVENTS {
        assert!(
            event.name.starts_with("net."),
            "{} is kyubi-net's",
            event.name
        );
        assert!(
            event
                .name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c == '.' || c == '_'),
            "{} is lowercase words",
            event.name
        );
        assert!(
            event
                .level
                .split('|')
                .all(|level| ["trace", "debug", "info", "warn", "error"].contains(&level)),
            "{} has a level",
            event.name
        );
        for (field, ty) in event.fields {
            assert!(!DENIED_FIELDS.contains(field), "{field} may not be a field");
            assert!(
                ["string", "number", "boolean"].contains(ty),
                "{field} has a JSON type"
            );
        }
    }
}
