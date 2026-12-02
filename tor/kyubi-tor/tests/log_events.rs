// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The helper's log events, pinned (D22; testing-and-automation.md, layer
//! 7). Every `tracing` call in the helper names itself with an
//! `event = "helper.<name>"` field; this test reads the sources, checks
//! that every call has one, and compares the set with
//! `tests/golden/log-events.txt`. A new event is a diff here. The supervisor
//! passes each stderr line on as `net.tor_helper_log`.

use std::collections::BTreeSet;

const SOURCES: [&str; 4] = [
    include_str!("../src/main.rs"),
    include_str!("../src/bridge.rs"),
    include_str!("../src/tor.rs"),
    include_str!("../src/protocol.rs"),
];

/// The code before each file's `mod tests`, where tests may log freely.
fn code(source: &str) -> &str {
    source.split("mod tests {").next().unwrap_or_default()
}

#[test]
fn every_event_is_named_and_pinned() {
    let mut names = BTreeSet::new();
    for source in SOURCES.map(code) {
        for mac in ["info!(", "warn!(", "debug!(", "error!(", "trace!("] {
            for (at, _) in source.match_indices(mac) {
                let call: String = source
                    .get(at..)
                    .unwrap_or_default()
                    .chars()
                    .take(200)
                    .collect();
                let compact: String = call.split_whitespace().collect();
                let rest = compact
                    .strip_prefix(mac)
                    .and_then(|r| r.strip_prefix("event=\"helper."));
                assert!(rest.is_some(), "a helper log call without a name: {call}");
                let name: String = rest
                    .unwrap_or_default()
                    .chars()
                    .take_while(|c| c.is_ascii_lowercase() || *c == '_')
                    .collect();
                names.insert(format!("helper.{name}"));
            }
        }
    }
    let pinned: BTreeSet<String> = include_str!("golden/log-events.txt")
        .lines()
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect();
    assert_eq!(names, pinned);
}
