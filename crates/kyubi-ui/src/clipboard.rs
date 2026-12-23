// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The plain copy: a message's source, a permalink or a link, put on the
//! clipboard unmarked, with an answer to whether it got there
//! ([privacy-and-security.md, Clipboard](../../docs/privacy-and-security.md#clipboard)).
//! A secret goes through [`crate::secret_clipboard`] instead.
//!
//! GPUI's `App::write_to_clipboard` returns nothing, so a copy made with it
//! alone cannot be reported truthfully. What each platform can say
//! (gpui 0.3.0's sources, read 2026-12-21):
//!
//! - **Windows and macOS**: the copy is made with the platform calls of
//!   [`crate::secret_clipboard`], without its markers, and each call
//!   answers. A copy is refused on Windows while a window of another
//!   program holds the clipboard open.
//! - **X11**: GPUI makes the copy, and [`Platform`] then reads the
//!   clipboard back. GPUI asks the X server who owns the selection before
//!   it answers, so the same text read back means the copy is there. One
//!   failure is missed: were GPUI's thread that serves the selection gone
//!   while its window still owned it, the read would answer from GPUI's
//!   memory.
//! - **Wayland**: not known. `wl_data_device.set_selection` has no answer,
//!   a compositor ignores one it does not accept, and GPUI returns in
//!   silence when no window of kyubi has the focus or no key or button
//!   press has reached it. So kyubi says the text was sent, never that it
//!   was copied ([`Copied::Unknown`]).
//!
//! A refused copy is not tried again.
//!
//! Input the automation endpoint sends in a session on real accounts copies
//! nothing (D156): the endpoint calls [`withhold`] around it, and then
//! [`copy`], the secret clipboard's `current` and the text fields' own copy
//! and cut each refuse. A copy made after waiting for an answer has to ask
//! [`withheld`] before it waits.
//!
//! Views copy through [`copy`], which takes the clipboard a test installed
//! ([`ClipboardGlobal`]) or the platform's. In this crate's own tests the
//! default is GPUI's test clipboard, never the operating system's.

use std::rc::Rc;

use gpui::{App, SharedString};

use crate::paste_check::{self, Origin};
pub use crate::secret_clipboard::ClipboardError;

/// What is known of a copy the clipboard did not refuse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Copied {
    /// The text is on the clipboard.
    Made,
    /// The text was handed over, and the platform does not say whether the
    /// clipboard took it.
    Unknown,
}

/// Where a plain copy goes: the platform's clipboard, or a test's.
pub trait Clipboard {
    /// Places `text` on the clipboard, unmarked.
    ///
    /// # Errors
    ///
    /// [`ClipboardError::Os`] when the copy was not made.
    fn copy(&self, text: &str, cx: &mut App) -> Result<Copied, ClipboardError>;
}

/// The clipboard a test installs; without one, views use [`Platform`].
#[derive(Clone)]
pub struct ClipboardGlobal(pub Rc<dyn Clipboard>);

impl gpui::Global for ClipboardGlobal {}

/// Present while input from the automation endpoint may copy nothing.
struct Withheld;

impl gpui::Global for Withheld {}

/// Refuses every copy from now on, or stops refusing: for the automation
/// endpoint, around the input it sends in a session whose text it may not
/// show (D156).
pub fn withhold(refuse: bool, cx: &mut App) {
    if refuse {
        cx.set_global(Withheld);
    } else if withheld(cx) {
        cx.remove_global::<Withheld>();
    }
}

/// Whether a copy asked for now is refused ([`withhold`]).
#[must_use]
pub fn withheld(cx: &App) -> bool {
    cx.has_global::<Withheld>()
}

/// The platform's clipboard.
#[derive(Clone, Copy, Debug, Default)]
pub struct Platform;

impl Clipboard for Platform {
    #[cfg(any(windows, target_os = "macos"))]
    fn copy(&self, text: &str, _cx: &mut App) -> Result<Copied, ClipboardError> {
        crate::secret_clipboard::copy_unmarked(text).map(|()| Copied::Made)
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    fn copy(&self, text: &str, cx: &mut App) -> Result<Copied, ClipboardError> {
        if cx.compositor_name() == "X11" {
            return write_and_read_back(text, cx);
        }
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.to_owned()));
        Ok(Copied::Unknown)
    }
}

/// Copies `text` through GPUI and reads the clipboard back: made only when
/// it then holds `text`.
fn write_and_read_back(text: &str, cx: &mut App) -> Result<Copied, ClipboardError> {
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.to_owned()));
    let held = cx.read_from_clipboard().and_then(|item| item.text());
    if held.as_deref() == Some(text) {
        Ok(Copied::Made)
    } else {
        Err(ClipboardError::Os)
    }
}

/// Copies `text` to the clipboard views use: the test's, if one is
/// installed, else the platform's. `from` is the account it is copied as,
/// or `None` for text of no account, such as a log line: pasted as another
/// account, it may ask first (`paste_check`, D351).
///
/// # Errors
///
/// As for [`Clipboard::copy`], and [`ClipboardError::Withheld`] while
/// copies are withheld.
pub fn copy(text: &str, from: Option<&Origin>, cx: &mut App) -> Result<Copied, ClipboardError> {
    if withheld(cx) {
        return Err(ClipboardError::Withheld);
    }
    let copied = place(text, cx)?;
    paste_check::note(text, from, cx);
    Ok(copied)
}

/// Puts `text` on that clipboard.
fn place(text: &str, cx: &mut App) -> Result<Copied, ClipboardError> {
    let installed = cx
        .try_global::<ClipboardGlobal>()
        .map(|global| Rc::clone(&global.0));
    if let Some(clipboard) = installed {
        return clipboard.copy(text, cx);
    }
    // GPUI's test platform keeps its clipboard in memory.
    if cfg!(test) {
        return write_and_read_back(text, cx);
    }
    Platform.copy(text, cx)
}

/// What the status line says of a copy of `what` ("Source", "Link"): that
/// it was made only when it was.
#[must_use]
pub fn message(what: &str, outcome: Result<Copied, ClipboardError>) -> SharedString {
    match outcome {
        Ok(Copied::Made) => format!("{what} copied"),
        Ok(Copied::Unknown) => {
            format!("{what} sent to the clipboard, which does not say whether it took it")
        }
        Err(e) => format!("{what} not copied: {e}"),
    }
    .into()
}
