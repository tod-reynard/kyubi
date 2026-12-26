// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Hiding the window from screen capture
//! ([privacy-and-security.md](../../docs/privacy-and-security.md#screen-capture),
//! D42): `privacy.screen_capture.exclude`, carried out on Windows with
//! `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)`. That keeps the
//! window out of Recall snapshots and blanks it in screen shares and
//! screenshots. Kyubi's own automation screenshots render offscreen from
//! GPUI's scene and are unaffected (D25).
//!
//! The window handle comes from GPUI's `HasWindowHandle for Window`, which
//! gpui 0.3.0 implements by forwarding to the platform window
//! (`src/window.rs`), and `gpui_platform_windows` 0.3.0 answers with a
//! `Win32WindowHandle` holding the `HWND` (`src/window.rs`, read
//! 2026-12-21, Q39). D35 allows this one platform call in `kyubi-ui`,
//! which holds the window. Elsewhere the setting has no effect, and
//! [`apply`] says so.

use gpui::Window;
use kyubi_core::capture::CaptureNotices;
pub(crate) use kyubi_core::capture::{CaptureCall, WindowNotice};

/// What [`apply`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capture {
    /// The window is excluded from capture.
    Excluded,
    /// The window is shown in captures.
    Shown,
    /// This platform has no mechanism kyubi uses: the setting has no
    /// effect.
    Unsupported,
}

/// Why the window's capture setting could not be applied.
#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
    /// GPUI gave no Win32 window handle.
    #[error("the window has no Win32 handle")]
    NoHandle,
    /// `SetWindowDisplayAffinity` failed.
    #[error("the window's display affinity could not be set")]
    Os,
}

#[cfg(test)]
thread_local! {
    static LAST_ASKED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// What the last [`apply`] of this thread was asked for, for the tests: only
/// Windows carries it out.
#[cfg(test)]
pub(crate) fn last_asked() -> Option<bool> {
    LAST_ASKED.get()
}

/// Sets whether `window` is excluded from screen capture.
///
/// # Errors
///
/// On Windows, when the window has no Win32 handle or the call fails.
pub fn apply(window: &Window, exclude: bool) -> Result<Capture, CaptureError> {
    #[cfg(test)]
    LAST_ASKED.set(Some(exclude));
    platform::apply(window, exclude)
}

#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "SetWindowDisplayAffinity on the window kyubi-ui holds (D35, D42)"
)]
mod platform {
    use gpui::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    };

    use super::{Capture, CaptureError};

    pub(super) fn apply(window: &Window, exclude: bool) -> Result<Capture, CaptureError> {
        let handle =
            HasWindowHandle::window_handle(window).map_err(|_handle| CaptureError::NoHandle)?;
        let RawWindowHandle::Win32(raw) = handle.as_raw() else {
            return Err(CaptureError::NoHandle);
        };
        let hwnd = HWND(raw.hwnd.get() as *mut core::ffi::c_void);
        let affinity = if exclude {
            WDA_EXCLUDEFROMCAPTURE
        } else {
            WDA_NONE
        };
        // SAFETY: `hwnd` is the live top-level window GPUI created for
        // `window`, which the borrowed handle keeps alive for this call, and
        // it belongs to this process, as SetWindowDisplayAffinity requires.
        unsafe { SetWindowDisplayAffinity(hwnd, affinity) }.map_err(|_os| CaptureError::Os)?;
        Ok(if exclude {
            Capture::Excluded
        } else {
            Capture::Shown
        })
    }
}

#[cfg(not(windows))]
mod platform {
    use gpui::Window;

    use super::{Capture, CaptureError};

    #[expect(
        clippy::unnecessary_wraps,
        reason = "the same signature as the Windows implementation"
    )]
    pub(super) fn apply(_window: &Window, _exclude: bool) -> Result<Capture, CaptureError> {
        Ok(Capture::Unsupported)
    }
}

/// Whether this process has shown the first-hidden notice (D42). Nothing
/// keeps it between runs yet: the window state file of D32 does not exist.
#[derive(Default)]
pub(crate) struct FirstHiddenShown(pub(crate) bool);

impl gpui::Global for FirstHiddenShown {}

/// The notice shown the first time in a process that a window is hidden
/// from capture (D42). It names the setting that turns it off.
pub const NOTICE: &str = "This window is hidden from screenshots, screen sharing and Windows Recall. \
     To show it, set privacy.screen_capture.exclude to false.";

/// What the status line says failed, one sentence without its full stop for
/// each failure; empty when nothing did. The first-hidden notice is none.
pub(crate) fn failures(notices: CaptureNotices) -> &'static [&'static str] {
    const UNREAD: &str = "The screen-capture setting could not be read";
    const HIDE: &str = "The window could not be hidden from screen capture and may be open to it";
    const SHOW: &str =
        "The window could not be opened to screen capture and may still be hidden from it";
    match (notices.read_failed, notices.window) {
        (_, Some(WindowNotice::StaysHidden)) => {
            &["The screen-capture setting could not be read; the window stays hidden from capture"]
        }
        (true, Some(WindowNotice::HideFailed)) => &[UNREAD, HIDE],
        (true, Some(WindowNotice::ShowFailed)) => &[UNREAD, SHOW],
        (true, Some(WindowNotice::FirstHidden) | None) => &[UNREAD],
        (false, Some(WindowNotice::HideFailed)) => &[HIDE],
        (false, Some(WindowNotice::ShowFailed)) => &[SHOW],
        (false, Some(WindowNotice::FirstHidden) | None) => &[],
    }
}
