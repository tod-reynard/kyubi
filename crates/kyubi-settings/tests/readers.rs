// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Every setting has a reader: the program's own source, outside this crate,
//! the settings editor and tests, names the setting's key or reads the
//! field that holds it.
//!
//! This reads source text, so it cannot tell whether what is read has any
//! effect, and a field that shares its name with another setting's can hide
//! one that nothing reads.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use kyubi_settings::{Registry, areas};

/// The settings that nothing reads yet, each with what builds it. One that
/// gets its reader leaves this list.
const UNREAD: &[(&str, &str)] = &[
    (
        "privacy.clipboard.mark_messages",
        "not in the settings editor; TODO.md, read when message text is copied",
    ),
    (
        "writing.spelling.languages",
        "TODO.md, spell checking in the composer",
    ),
];

/// What the program's source names.
#[derive(Default)]
struct Named {
    /// What stands in quotes, a key among it.
    quoted: BTreeSet<String>,
    /// Names read as a field: after a dot, and not called.
    fields: BTreeSet<String>,
}

impl Named {
    fn reads(&self, key: &str) -> bool {
        let field = key.rsplit('.').next().unwrap_or(key);
        self.quoted.contains(key) || self.fields.contains(field)
    }

    fn add(&mut self, source: &str) {
        // A test module in the file is its last item; `mod x;` is another's.
        let tests = source
            .match_indices("\n#[cfg(test)]\nmod ")
            .find(|(at, head)| {
                let rest = source.get(at + head.len()..).and_then(|s| s.lines().next());
                rest.is_some_and(|line| line.ends_with('{'))
            });
        let code: Vec<&str> = source
            .get(..tests.map_or(source.len(), |(at, _)| at))
            .unwrap_or_default()
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect();
        let code = code.join("\n");
        self.quoted.extend(
            code.split('"')
                .filter(|s| s.contains('.'))
                .map(str::to_owned),
        );
        for part in code.split('.').skip(1) {
            let end = part
                .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                .unwrap_or(part.len());
            let (name, after) = part.split_at(end);
            if !name.is_empty() && !after.starts_with('(') {
                self.fields.insert(name.to_owned());
            }
        }
    }
}

/// Adds the Rust source under `dir` that the program is built from.
fn walk(dir: &Path, named: &mut Named) {
    let entries = std::fs::read_dir(dir).expect("a directory of the workspace");
    for path in entries.map(|e| e.expect("its entry").path()) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let skipped = ["tests", "settings_editor", "kyubi-e2e", "kyubi-settings"]
            .iter()
            .any(|s| name.contains(s));
        if skipped {
            continue;
        }
        if path.is_dir() {
            walk(&path, named);
        } else if path.extension().is_some_and(|e| e == "rs") {
            named.add(&std::fs::read_to_string(&path).expect("a source file"));
        }
    }
}

#[test]
fn every_setting_is_read_by_something() {
    let crates: PathBuf = [env!("CARGO_MANIFEST_DIR"), ".."].iter().collect();
    let mut named = Named::default();
    walk(&crates, &mut named);

    let registry = Registry::collect().expect("the registered groups should form a registry");
    let unread: Vec<&str> = registry
        .settings()
        .map(|meta| meta.key)
        // Other tests of this crate register groups of their own.
        .filter(|key| {
            key.rsplit_once('.')
                .is_some_and(|(at, _)| areas::spot(at).is_some())
        })
        .filter(|key| !named.reads(key))
        .collect();
    let mut known: Vec<&str> = UNREAD.iter().map(|(key, _)| *key).collect();
    known.sort_unstable();
    let mut found = unread;
    found.sort_unstable();
    assert_eq!(
        found, known,
        "left: the settings that nothing reads; right: the list in this file. \
         Read a new setting in the change that adds it"
    );
}

/// What the source test above cannot see, a description may say: a setting
/// that is read and changes nothing has no row in the editor, which would
/// promise an effect.
#[test]
fn what_is_not_applied_yet_is_not_in_the_editor() {
    let registry = Registry::collect().expect("the registered groups should form a registry");
    let shown: Vec<&str> = registry
        .settings()
        .filter(|meta| {
            let words: Vec<&str> = meta.description.split_whitespace().collect();
            words.join(" ").contains("Not applied yet") && !meta.unlisted
        })
        .map(|meta| meta.key)
        .collect();
    assert_eq!(shown, <[&str; 0]>::default());
}

#[test]
fn a_call_a_comment_and_a_test_are_no_readers() {
    let mut named = Named::default();
    named.add(
        "// one.two.comment and x.comment\nfn f() { a.called(); b.read; }\n\
         const KEY: &str = \"one.two.quoted\";\n#[cfg(test)]\nmod tests {\n    c.tested;\n}",
    );
    for (key, read) in [
        ("one.two.comment", false),
        ("one.two.called", false),
        ("one.two.tested", false),
        ("one.two.read", true),
        ("one.two.quoted", true),
    ] {
        assert_eq!(named.reads(key), read, "{key}");
    }
}
