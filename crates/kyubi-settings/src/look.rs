// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The scope files read again while kyubi runs
//! ([configuration.md, Watching files](../../../docs/configuration.md#watching-files)).
//!
//! A look reads every settings file but the accounts', and is compared with
//! what the store holds. One that finds nothing else changes nothing, which
//! is how a write of the store's own is told from a user's. The caller
//! decides whether to [take](Settings::take) it: a file that is gone or
//! empty may be one that a text editor is just saving
//! ([`Look::lost`]).
//!
//! What a mistake does (D533): a file that does not parse, a second file for
//! its scope and a name that leads to no file keep what the scope held
//! before. In a file that parses, a value of the wrong type is the safest
//! one where its setting has a safety order (D147), and else the one it had.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::keymap;
use crate::store::{FileId, ScopeFile, Settings, file_diagnostic, valid_profile_name};

/// What the scope files hold now, beside what the store does.
#[derive(Debug)]
pub struct Look {
    files: BTreeMap<FileId, ScopeFile>,
    changed: Vec<FileId>,
    lost: Vec<FileId>,
}

impl Look {
    /// The files that hold something else than the store does, or whose
    /// problems are others, in the store's order.
    pub fn changed(&self) -> &[FileId] {
        &self.changed
    }

    /// The files that held something and are gone or empty now, and those
    /// that cannot be opened. An editor may be between two steps of a save,
    /// so look again before taking these.
    pub fn lost(&self) -> &[FileId] {
        &self.lost
    }

    /// The look without `files`: those are as `settings` holds them.
    #[must_use]
    pub fn without(mut self, files: &[FileId], settings: &Settings) -> Self {
        for id in files {
            match settings.file(id) {
                Some(held) => self.files.insert(id.clone(), held.clone()),
                None => self.files.remove(id),
            };
            self.changed.retain(|changed| changed != id);
        }
        self
    }
}

/// Whether two reads of a scope found the same.
fn same(a: &ScopeFile, b: &ScopeFile) -> bool {
    // The chains are checked over all files once they are in the store.
    let own = |file: &ScopeFile| {
        let own = file
            .diagnostics
            .iter()
            .filter(|d| d.code != "extends-chain");
        own.cloned().collect::<Vec<_>>()
    };
    a.path == b.path && a.format == b.format && a.text == b.text && own(a) == own(b)
}

/// Whether a scope that held something has nothing now, and nothing in the
/// file's place that says why. What it held may be from before a mistake,
/// when the text at hand is not the one that was read.
fn is_lost(before: &ScopeFile, now: Option<&ScopeFile>) -> bool {
    let read = &before.read;
    let held = !before.text.trim().is_empty()
        || !read.sections.is_empty()
        || read.extends.is_some()
        || !read.unread.is_empty();
    let empty = |file: &ScopeFile| {
        file.text.trim().is_empty() && (file.path.is_some() || file.diagnostics.is_empty())
    };
    held && now.is_none_or(empty)
}

impl Settings {
    /// Reads the scope files again, the accounts' apart, and changes
    /// nothing. A file that cannot be opened is as the store holds it, with
    /// an `unreadable` diagnostic, and is lost unless the store has that
    /// already: no other file waits for it.
    pub fn look(&self) -> Look {
        let held = |id: &FileId| !matches!(id, FileId::Account(_) | FileId::Rooms(_));
        let ids = self.shared_scopes().unwrap_or_else(|_unlisted| {
            let held = self.files().map(|f| &f.id).filter(|id| held(id));
            held.cloned().collect()
        });
        let mut files = BTreeMap::new();
        let mut lost = Vec::new();
        for id in ids {
            let file = self.read_file(&id).unwrap_or_else(|_unopened| {
                let file = self.unopened(&id);
                if !self.file(&id).is_some_and(|held| same(held, &file)) {
                    lost.push(id.clone());
                }
                file
            });
            files.insert(id, file);
        }
        let mut changed = Vec::new();
        for before in self.files().filter(|f| held(&f.id)) {
            let now = files.get(&before.id);
            if is_lost(before, now) && !lost.contains(&before.id) {
                lost.push(before.id.clone());
            }
            if now.is_none_or(|now| !same(before, now)) {
                changed.push(before.id.clone());
            }
        }
        changed.extend(files.keys().filter(|id| self.file(id).is_none()).cloned());
        changed.sort();
        Look {
            files,
            changed,
            lost,
        }
    }

    /// A scope whose file cannot be opened: as it is held, or unread where
    /// nothing is.
    fn unopened(&self, id: &FileId) -> ScopeFile {
        let mut file = self.file(id).cloned().unwrap_or_else(|| {
            let mut file = ScopeFile::empty(id.clone());
            file.read.unread.file = true;
            file
        });
        file.diagnostics = vec![file_diagnostic(
            "",
            0..0,
            "unreadable",
            "the settings file cannot be opened",
        )];
        file
    }

    /// Puts what a look found in the store.
    pub fn take(&mut self, look: Look) {
        self.replace_shared(look.files);
    }

    /// The directories in which a change can change what a look or a read of
    /// the keymap file finds: those of the files, and those that their links
    /// lead to. Only directories that are there.
    pub fn watched(&self) -> Vec<PathBuf> {
        let config = self.config_dir();
        let profiles = config.join("profiles");
        let own = std::iter::once(config.to_owned())
            .chain([profiles.clone()])
            .chain(self.machine_dir().map(Path::to_owned));
        let mut directories: Vec<PathBuf> = own.collect();
        // A profile's directory without a file may get one.
        if let Ok(entries) = std::fs::read_dir(&profiles) {
            let named = entries.flatten().filter(|entry| {
                let name = entry.file_name();
                name.to_str().is_some_and(valid_profile_name)
            });
            directories.extend(named.map(|entry| entry.path()));
        }
        let files = self
            .files()
            .filter(|f| !matches!(f.id, FileId::Account(_)))
            .filter_map(|f| f.path.clone());
        let keymap = crate::store::locate(config, keymap::STEM).map_or_default(|found| found.files);
        let targets: Vec<PathBuf> = files
            .chain(keymap.into_iter().map(|(path, _)| path))
            .filter_map(|path| {
                std::fs::canonicalize(path)
                    .ok()?
                    .parent()
                    .map(Path::to_owned)
            })
            .collect();
        let mut real: Vec<PathBuf> = directories
            .into_iter()
            .chain(targets)
            .filter(|path| path.is_dir())
            .filter_map(|path| std::fs::canonicalize(path).ok())
            .collect();
        real.sort();
        real.dedup();
        real
    }
}
