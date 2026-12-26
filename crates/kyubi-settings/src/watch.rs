// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Hears of changed files in a few directories
//! ([configuration.md, Watching files](../../../docs/configuration.md#watching-files)).
//!
//! Directories are watched and not files: many editors save by writing a new
//! file and renaming it over the old one, and a watch on the old one would
//! end there. A report says only that something happened. Whoever hears it
//! waits until it is quiet and reads the files again.

use std::collections::BTreeSet;
use std::path::PathBuf;

use notify::{Config, Event, EventKindMask, RecommendedWatcher, RecursiveMode, Watcher as _};
// Nothing uses this crate any more. Named only so that cargo doesn't report
// it as unused until TODO.md's "Drop `notify-debouncer-full`" is done.
use notify_debouncer_full as _;

/// What a report names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Changed {
    /// These paths may hold something else now, or nothing.
    Paths(BTreeSet<PathBuf>),
    /// Reports were lost: anything may have changed.
    Any,
}

impl Changed {
    /// Adds what a later report says.
    pub fn add(&mut self, later: Self) {
        match (&mut *self, later) {
            (Self::Paths(all), Self::Paths(more)) => all.extend(more),
            (_, Self::Any) => *self = Self::Any,
            (Self::Any, Self::Paths(_)) => {}
        }
    }
}

/// None of the directories can be watched: they are not there or not
/// readable, or the system has no room for another watch. It holds no path, since a path can name the user,
/// and says why by a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the system does not report changes of these files")]
pub struct WatchError(pub &'static str);

/// The word for why the system does not watch something.
fn word(error: &notify::Error) -> &'static str {
    use notify::ErrorKind as Kind;
    use std::io::ErrorKind as Io;
    match &error.kind {
        Kind::MaxFilesWatch => "too_many_watches",
        Kind::PathNotFound => "file_not_found",
        Kind::Io(error) => match error.kind() {
            Io::NotFound => "file_not_found",
            Io::PermissionDenied => "permission_denied",
            _ => "io",
        },
        _ => "other",
    }
}

/// A watch, for as long as it is kept.
pub struct Watcher {
    _system: RecommendedWatcher,
    /// Why the first directory that is not watched is not.
    unwatched: Option<&'static str>,
}

impl std::fmt::Debug for Watcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Watcher").finish_non_exhaustive()
    }
}

impl Watcher {
    /// Watches what is directly in each of `directories`, and tells `heard`
    /// of every change, on a thread of the system's or of the library's.
    /// Reading a file is no change. One that cannot be watched leaves the
    /// others watched ([`Watcher::unwatched`]).
    ///
    /// # Errors
    ///
    /// None of them can be watched.
    pub fn new(
        directories: &[PathBuf],
        heard: impl Fn(Changed) + Send + 'static,
    ) -> Result<Self, WatchError> {
        let tell = move |event: notify::Result<Event>| {
            heard(match event {
                Ok(event) if !event.need_rescan() && !event.paths.is_empty() => {
                    Changed::Paths(event.paths.into_iter().collect())
                }
                _ => Changed::Any,
            });
        };
        // A look at a file must not be heard as a change of it, or each
        // report would cause the next.
        let config = Config::default().with_event_kinds(EventKindMask::CORE);
        let mut system =
            RecommendedWatcher::new(tell, config).map_err(|error| WatchError(word(&error)))?;
        let mut watched = 0_usize;
        let mut unwatched = None;
        for directory in directories {
            match system.watch(directory, RecursiveMode::NonRecursive) {
                Ok(()) => watched += 1,
                Err(error) => {
                    unwatched.get_or_insert_with(|| word(&error));
                }
            }
        }
        if watched == 0 {
            return Err(WatchError(unwatched.unwrap_or("nothing_to_watch")));
        }
        Ok(Self {
            _system: system,
            unwatched,
        })
    }

    /// Why a directory that was asked for is not watched, by a word.
    pub const fn unwatched(&self) -> Option<&'static str> {
        self.unwatched
    }
}
