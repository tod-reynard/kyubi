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
use std::sync::{Arc, Mutex};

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
/// readable, or the system has no room for another watch. It holds no path, since a path can name the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the system does not report changes of these files")]
pub struct WatchError;

/// A watch, for as long as it is kept.
pub struct Watcher {
    _systems: [Option<RecommendedWatcher>; 2],
    whole: bool,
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
    /// others watched ([`Watcher::whole`]).
    ///
    /// # Errors
    ///
    /// None of them can be watched.
    pub fn new(
        directories: &[PathBuf],
        heard: impl Fn(Changed) + Send + 'static,
    ) -> Result<Self, WatchError> {
        let heard = Arc::new(Mutex::new(heard));
        let tell = move |event: notify::Result<Event>| {
            heard.lock().unwrap()(match event {
                Ok(event) if !event.need_rescan() && !event.paths.is_empty() => {
                    Changed::Paths(event.paths.into_iter().collect())
                }
                _ => Changed::Any,
            });
        };
        let mut late = None;
        let (every, tell_late) = (directories.to_vec(), tell.clone());
        let careful = move |event: notify::Result<Event>| {
            // Some file systems say only here that they can't be watched so.
            if cfg!(windows) && event.is_err() && late.is_none() {
                late = system(&every, true, tell_late.clone()).0;
            }
            tell_late(event);
        };
        let (first, mut left) = system(directories, false, careful);
        let mut second = None;
        if cfg!(windows) && !left.is_empty() {
            (second, left) = system(&left, true, tell);
        }
        if left.len() == directories.len() {
            return Err(WatchError);
        }
        Ok(Self {
            _systems: [first, second],
            whole: left.is_empty(),
        })
    }

    /// Whether every directory asked for is watched.
    pub const fn whole(&self) -> bool {
        self.whole
    }
}

/// A watch on `directories` that tells `tell`, and those of them that it
/// could not be put on. On Windows a link that appears in one of them is
/// looked at itself unless `follows`: the file it names may be on another
/// computer (D1007). Only NTFS has that, so another file system needs a watch
/// that follows.
fn system(
    directories: &[PathBuf],
    follows: bool,
    tell: impl FnMut(notify::Result<Event>) + Send + 'static,
) -> (Option<RecommendedWatcher>, Vec<PathBuf>) {
    // A look at a file must not be heard as a change of it, or each report
    // would cause the next.
    let config = Config::default()
        .with_event_kinds(EventKindMask::CORE)
        .with_windows_extended_information(!follows);
    let Ok(mut system) = RecommendedWatcher::new(tell, config) else {
        return (None, directories.to_vec());
    };
    let mut fails = |directory: &&PathBuf| {
        system
            .watch(directory, RecursiveMode::NonRecursive)
            .is_err()
    };
    let left = directories.iter().filter(&mut fails).cloned().collect();
    (Some(system), left)
}
