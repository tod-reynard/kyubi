// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The pinned log event names (testing-and-automation.md, layer 7; D22):
//! the declared list against a checked-in file, the form of every name and
//! field, and a walk over kyubi's sources that every tracing event takes
//! its name from a `log_events` module.

use std::path::{Path, PathBuf};

use kyubi_matrix::log_events::{ACCOUNT_SPAN, EVENTS};

/// Field names that would be meant to hold what no field may (the rust
/// skill's field rules).
const DENIED_FIELDS: &[&str] = &[
    "token",
    "access_token",
    "password",
    "body",
    "content",
    "display_name",
    "user_id",
    "room_id",
    "event_id",
    "mxid",
    "homeserver",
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

/// Names are unique, lowercase and dotted; no field has a denied name;
/// every field type is a JSON type.
#[test]
fn names_and_fields_have_the_required_form() {
    let mut seen = std::collections::BTreeSet::new();
    for event in EVENTS {
        assert!(seen.insert(event.name), "{} is declared twice", event.name);
        let parts: Vec<&str> = event.name.split('.').collect();
        assert!(parts.len() >= 2, "{} is dotted", event.name);
        assert!(
            parts
                .iter()
                .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_lowercase() || c == '_')),
            "{} is lowercase words",
            event.name
        );
        assert!(
            ["trace", "debug", "info", "warn", "error"].contains(&event.level),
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
    assert_eq!(ACCOUNT_SPAN, "account");
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Every tracing event in kyubi's own crates names itself with a
/// constant from a `log_events` module: no string literal, no `format!`,
/// no missing `name:`. Test and dependency code is not walked.
#[test]
fn every_event_call_site_uses_a_declared_name() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&crates)
        .expect("the crates directory")
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        // gpui_tokio is vendored Zed code with its own logging.
        if name.starts_with("kyubi") {
            rust_files(&entry.path().join("src"), &mut files);
        }
    }
    assert!(!files.is_empty(), "the walk found sources");
    let macros = [
        "tracing::trace!(",
        "tracing::debug!(",
        "tracing::info!(",
        "tracing::warn!(",
        "tracing::error!(",
        "tracing::event!(",
    ];
    let mut checked = 0;
    for file in files {
        let text = std::fs::read_to_string(&file).expect("a source file");
        // Tests may emit events of their own; they sit after `mod tests`.
        let text = text.split("mod tests {").next().unwrap_or_default();
        for mac in macros {
            for (at, _) in text.match_indices(mac) {
                let call = text.get(at..).unwrap_or_default();
                let head: String = call.chars().take(160).collect();
                let compact: String = head.split_whitespace().collect();
                let wanted = format!("{mac}name:log_events::");
                assert!(
                    compact.starts_with(&wanted),
                    "{}: a tracing event without a declared name",
                    file.display()
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 0, "the walk found kyubi's own events");
}
