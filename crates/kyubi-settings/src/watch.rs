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
/// readable, or the system has no room for another watch. It says why by a
/// word and holds no path, since a path can name the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the system does not report changes of these files")]
pub struct WatchError(pub &'static str);

/// The word for why the system does not watch something.
fn word(error: &notify::Error) -> &'static str {
    use notify::ErrorKind as Kind;
    use std::io::ErrorKind as Io;
    /// What Unix answers where too much is open. On Linux that is also the
    /// limit on how many watchers a user has (`inotify_init(2)`).
    const EMFILE: i32 = 24;
    match &error.kind {
        Kind::MaxFilesWatch => "too_many_watches",
        Kind::PathNotFound => "file_not_found",
        Kind::WatchStartFailed => "not_started",
        Kind::Io(error) => match error.kind() {
            Io::NotFound => "file_not_found",
            Io::PermissionDenied => "permission_denied",
            _ if cfg!(unix) && error.raw_os_error() == Some(EMFILE) => "too_many_open",
            _ => "io",
        },
        _ => "other",
    }
}

/// A watch, for as long as it is kept.
pub struct Watcher {
    _systems: [Option<RecommendedWatcher>; 2],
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
        if cfg!(windows) && !left.directories.is_empty() {
            (second, left) = system(&left.directories, true, tell);
        }
        if left.directories.len() == directories.len() {
            return Err(WatchError(left.why.unwrap_or("nothing_to_watch")));
        }
        Ok(Self {
            _systems: [first, second],
            unwatched: left.why,
        })
    }

    /// Why a directory that was asked for is not watched, by a word: the
    /// first of them, where there are several. `None` if all are.
    pub const fn unwatched(&self) -> Option<&'static str> {
        self.unwatched
    }
}

/// What a watch could not be put on.
struct Left {
    directories: Vec<PathBuf>,
    /// Why the first of them is not watched; `None` if there is none.
    why: Option<&'static str>,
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
) -> (Option<RecommendedWatcher>, Left) {
    // A look at a file must not be heard as a change of it, or each report
    // would cause the next.
    let config = Config::default()
        .with_event_kinds(EventKindMask::CORE)
        .with_windows_extended_information(!follows);
    let mut system = match RecommendedWatcher::new(tell, config) {
        Ok(system) => system,
        Err(error) => {
            let left = Left {
                directories: directories.to_vec(),
                why: Some(word(&error)),
            };
            return (None, left);
        }
    };
    let mut left = Left {
        directories: Vec::new(),
        why: None,
    };
    for directory in directories {
        if let Err(error) = system.watch(directory, RecursiveMode::NonRecursive) {
            left.directories.push(directory.clone());
            left.why.get_or_insert(word(&error));
        }
    }
    (Some(system), left)
}

#[cfg(test)]
mod tests {
    use std::io;

    use notify::{Error, ErrorKind};

    use super::word;

    #[test]
    fn a_limit_and_a_refusal_have_words_of_their_own() {
        let refused = io::Error::new(io::ErrorKind::PermissionDenied, "/some/path");
        for (error, expected) in [
            (Error::new(ErrorKind::MaxFilesWatch), "too_many_watches"),
            (Error::io(refused), "permission_denied"),
            (Error::path_not_found(), "file_not_found"),
            (Error::io(io::ErrorKind::NotFound.into()), "file_not_found"),
            (Error::io(io::Error::other("/some/path")), "io"),
            (Error::generic("/some/path"), "other"),
        ] {
            assert_eq!(word(&error), expected);
        }
    }

    /// What Linux answers once a user has as many watchers as it allows.
    #[cfg(unix)]
    #[test]
    fn too_much_open_has_a_word_of_its_own() {
        let error = Error::io(io::Error::from_raw_os_error(24));
        assert_eq!(word(&error), "too_many_open");
    }
}
