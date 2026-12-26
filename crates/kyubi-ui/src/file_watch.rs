// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tells the main thread of changed files, once they are quiet
//! ([configuration.md, Watching files](../../../docs/configuration.md#watching-files)).

use std::path::PathBuf;
use std::time::Duration;

use gpui::{App, Task};
use kyubi_settings::watch::Watcher;
pub use kyubi_settings::watch::{Changed, WatchError};

/// How long nothing must be heard before a change is told: a save is several
/// steps, and what lies between them is not what the user wrote.
const QUIET: Duration = Duration::from_millis(100);

/// The most waits for quiet, so that a file something writes to all the time
/// is told of as well.
const WAITS: usize = 20;

/// A watch, for as long as it is kept.
#[derive(Debug)]
#[must_use = "dropping it ends the watch"]
pub struct FileWatch {
    watcher: Watcher,
    _telling: Task<()>,
}

impl FileWatch {
    /// Why a directory that was asked for is not watched, by a word.
    pub const fn unwatched(&self) -> Option<&'static str> {
        self.watcher.unwatched()
    }
}

/// Watches what is directly in each of `directories`, and calls `changed` on
/// the main thread some 100 ms after the last change of a burst.
///
/// # Errors
///
/// None of the directories can be watched.
pub fn watch(
    directories: &[PathBuf],
    cx: &App,
    mut changed: impl FnMut(&Changed, &mut App) + 'static,
) -> Result<FileWatch, WatchError> {
    let (tell, mut told) = tokio::sync::mpsc::unbounded_channel();
    let watcher = Watcher::new(directories, move |change| {
        // Nobody listens once the watch is dropped.
        let _sent = tell.send(change);
    })?;
    let telling = cx.spawn(async move |cx| {
        while let Some(mut all) = told.recv().await {
            for _ in 0..WAITS {
                cx.background_executor().timer(QUIET).await;
                let mut quiet = true;
                while let Ok(more) = told.try_recv() {
                    all.add(more);
                    quiet = false;
                }
                if quiet {
                    break;
                }
            }
            cx.update(|cx| changed(&all, cx));
        }
    });
    Ok(FileWatch {
        watcher,
        _telling: telling,
    })
}
