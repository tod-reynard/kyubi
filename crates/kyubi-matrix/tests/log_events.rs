// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The pinned log event names (testing-and-automation.md, layer 7; D22):
//! the declared list against a checked-in file, the form of every name and
//! field, and a walk over kyubi's sources that every tracing event takes
//! its name from a `log_events` module and has the level and the fields it
//! declares there.

use std::collections::{BTreeMap, BTreeSet};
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

/// The declared list, one event a line (`name level field:type,…`), is
/// pinned as an insta snapshot (testing-and-automation.md, layers 6 and 7).
/// A change is a snapshot diff that its commit justifies.
#[test]
fn declared_events_match_the_pinned_list() {
    let declared: Vec<String> = EVENTS
        .iter()
        .map(|e| {
            let fields: Vec<String> = e.fields.iter().map(|(n, t)| format!("{n}:{t}")).collect();
            format!("{} {} {}", e.name, e.level, fields.join(","))
        })
        .collect();
    insta::assert_snapshot!(declared.join("\n"));
}

/// Names are unique, lowercase and dotted; no field has a denied name;
/// every field type is a JSON type.
#[test]
fn names_and_fields_have_the_required_form() {
    let mut seen = BTreeSet::new();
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

/// `text` from its first character to the bracket that closes the one before
/// it: what a macro was called with. Brackets inside a string
/// are paired in kyubi's calls, so strings are not told apart.
fn arguments(text: &str) -> &str {
    let mut depth = 1_usize;
    for (at, c) in text.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return text.get(..at).unwrap_or_default();
        }
    }
    text
}

/// The arguments one by one, without what stands around them.
fn split(arguments: &str) -> Vec<&str> {
    let (mut depth, mut from, mut out) = (0_usize, 0, Vec::new());
    for (at, c) in arguments.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                out.push(arguments.get(from..at).unwrap_or_default().trim());
                from = at + 1;
            }
            _ => {}
        }
    }
    out.push(arguments.get(from..).unwrap_or_default().trim());
    out.retain(|argument| !argument.is_empty());
    out
}

/// The events by the names of their constants, read from the two
/// `log_events` modules.
fn by_constant() -> BTreeMap<String, (&'static str, Vec<&'static str>)> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let declared: Vec<(&str, &str, Vec<&str>)> = EVENTS
        .iter()
        .map(|e| (e.name, e.level, e.fields.iter().map(|(n, _)| *n).collect()))
        .chain(
            kyubi_net::log_events::EVENTS
                .iter()
                .map(|e| (e.name, e.level, e.fields.iter().map(|(n, _)| *n).collect())),
        )
        .chain(
            kyubi_decoder::log_events::EVENTS
                .iter()
                .map(|e| (e.name, e.level, e.fields.iter().map(|(n, _)| *n).collect())),
        )
        .chain(
            kyubi_player::log_events::EVENTS
                .iter()
                .map(|e| (e.name, e.level, e.fields.iter().map(|(n, _)| *n).collect())),
        )
        .collect();
    let mut found = BTreeMap::new();
    for module in ["kyubi-matrix", "kyubi-net", "kyubi-decoder", "kyubi-player"] {
        let file = crates.join(module).join("src/log_events.rs");
        let text = std::fs::read_to_string(file).expect("the module");
        for constant in text.split("pub const ").skip(1) {
            let Some((name, rest)) = constant.split_once(": &str") else {
                continue;
            };
            let value = rest.split('"').nth(1).unwrap_or_default();
            if let Some((_, level, fields)) = declared.iter().find(|(name, ..)| *name == value) {
                found.insert(name.to_owned(), (*level, fields.clone()));
            }
        }
    }
    assert_eq!(found.len(), declared.len(), "every event has its constant");
    found
}

/// Every tracing event in kyubi's own crates names itself with a
/// constant from a `log_events` module (no string literal, no `format!`,
/// no missing `name:`), at a level that constant's event declares and with
/// the fields it declares, no more and no fewer (D770). An event with two
/// levels goes through `log_events::ended!` with both, or names one of them
/// where it stands. Test and dependency code is not walked.
#[test]
fn every_event_call_site_is_as_declared() {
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
    let events = by_constant();
    let macros = [
        ("tracing::trace!(", "trace"),
        ("tracing::debug!(", "debug"),
        ("tracing::info!(", "info"),
        ("tracing::warn!(", "warn"),
        ("tracing::error!(", "error"),
        ("tracing::event!(", ""),
        ("log_events::ended!(", ""),
    ];
    let mut used = BTreeSet::new();
    let mut wrong = Vec::new();
    for file in files {
        // The module that defines `ended!` shows a call of it.
        if file.ends_with("log_events.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&file).expect("a source file");
        // Tests may emit events of their own; they sit after `mod tests`.
        let text = text.split("mod tests {").next().unwrap_or_default();
        for (mac, level) in macros {
            for (at, _) in text.match_indices(mac) {
                let line = text.get(..at).unwrap_or_default().lines().count();
                let place = format!("{}:{line}", file.display());
                let mut given =
                    split(arguments(text.get(at + mac.len()..).unwrap_or_default())).into_iter();
                let levels: String = if mac.ends_with("ended!(") {
                    let _went_well = given.next();
                    given.next().unwrap_or_default().split(' ').collect()
                } else {
                    level.to_owned()
                };
                let constant = given
                    .next()
                    .and_then(|name| name.strip_prefix("name:"))
                    .and_then(|name| name.trim().strip_prefix("log_events::"));
                let Some((constant, (declared, fields))) =
                    constant.and_then(|constant| events.get_key_value(constant))
                else {
                    wrong.push(format!("{place}: a tracing event without a declared name"));
                    continue;
                };
                used.insert(constant.clone());
                if levels != *declared && !declared.split('|').any(|one| one == levels) {
                    wrong.push(format!("{place}: {constant} is {declared}, not {levels}"));
                }
                let mut emitted: Vec<&str> = given
                    // A static message is no field.
                    .filter(|field| !field.starts_with('"'))
                    .map(|field| field.split('=').next().unwrap_or_default().trim())
                    .map(|field| field.trim_start_matches(['%', '?']))
                    .collect();
                let mut fields = fields.clone();
                emitted.sort_unstable();
                fields.sort_unstable();
                if emitted != fields {
                    wrong.push(format!(
                        "{place}: {constant} has the fields {fields:?}, not {emitted:?}"
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let unused: Vec<&String> = events.keys().filter(|name| !used.contains(*name)).collect();
    assert!(unused.is_empty(), "declared and never emitted: {unused:?}");
}
