// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Opening a file of kyubi's in the user's own text editor
//! ([configuration.md, Opening the files](../../../docs/configuration.md#opening-the-files)):
//! the call that a view makes for a settings file, the keymap file, or a
//! copy of something sealed that the user edits as text.

use std::path::Path;

use gpui::{App, AppContext as _, Task};
pub use kyubi_platform::Opened;

/// No program could be started. It names no file, so that it may be said and
/// logged anywhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("no program opens the file, or its folder")]
pub struct OpenError;

/// Stands in for the operating system in a test: it is given each file and
/// answers for it.
#[cfg(test)]
pub(crate) struct StandIn(pub Box<Answers>);

/// What a [`StandIn`] says of a file.
#[cfg(test)]
pub(crate) type Answers = dyn Fn(&Path) -> Result<Opened, OpenError>;

#[cfg(test)]
impl gpui::Global for StandIn {}

/// Opens the text file `path` in the user's editor, off the main thread. The
/// task gives what was started.
pub fn open(path: &Path, cx: &App) -> Task<Result<Opened, OpenError>> {
    #[cfg(test)]
    if let Some(stand_in) = cx.try_global::<StandIn>() {
        return Task::ready((stand_in.0)(path));
    }
    let path = path.to_owned();
    cx.background_spawn(async move {
        kyubi_platform::open_text(&path).map_err(|_it_may_name_the_file| OpenError)
    })
}
