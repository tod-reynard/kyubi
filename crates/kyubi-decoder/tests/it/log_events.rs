// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi-decoder`'s pinned log event names (testing-and-automation.md,
//! layer 7; D22): the declared list against a checked-in file.
//! `kyubi-matrix`'s `tests/log_events.rs` walks this crate's sources for
//! events without a declared name.

use kyubi_decoder::log_events::EVENTS;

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
    let pinned: Vec<&str> = include_str!("../golden/log-events.txt").lines().collect();
    assert_eq!(declared, pinned);
    assert!(EVENTS.iter().all(|e| e.name.starts_with("decoder.")));
}
