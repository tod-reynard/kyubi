// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Copying a secret, such as a recovery key, to the clipboard marked as
//! sensitive, and clearing it later if it is still there
//! ([privacy-and-security.md, Clipboard](../../docs/privacy-and-security.md#clipboard)).
//!
//! GPUI's clipboard cannot carry the marking. `gpui_platform_windows` 0.3.0's
//! `write_to_clipboard` puts `CF_UNICODETEXT` and its own two registered
//! formats ("GPUI internal text hash", "GPUI internal metadata") and no
//! other (`src/clipboard.rs`, read 2026-12-21; Q40). `gpui_platform_macos` 0.3.0
//! writes `NSPasteboardTypeString` and its own `zed-text-hash` and
//! `zed-metadata` types (`src/pasteboard.rs`), and `gpui_platform_linux` 0.3.0
//! offers a fixed list of text types on Wayland (`TEXT_MIME_TYPES` in
//! `src/linux/wayland/clipboard.rs`) and on X11 (`src/linux/x11/clipboard.rs`),
//! none of them a marker (all read 2026-12-13). So a secret never goes
//! through `cx.write_to_clipboard`: it goes through [`Platform`], which
//! places the text and the markers itself.
//!
//! - **Windows** opens the clipboard and places, beside the text, the
//!   registered formats `ExcludeClipboardContentFromMonitorProcessing`,
//!   `CanIncludeInClipboardHistory` (DWORD 0) and `CanUploadToCloudClipboard`
//!   (DWORD 0).
//! - **macOS** (`macos.rs`) writes the general pasteboard: the markers
//!   `org.nspasteboard.ConcealedType` and `org.nspasteboard.TransientType`
//!   (empty data, as nspasteboard.org's example has it), then the text.
//! - **Linux** (`linux.rs`) offers, beside the text, the type
//!   `x-kde-passwordManagerHint` with the value `secret`, on the display
//!   GPUI is connected to: on X11 through a connection and window of its
//!   own (`linux/x11.rs`), on Wayland through a connection of its own and
//!   the data-control protocol (`linux/wayland.rs`). A Wayland compositor
//!   without that protocol, and a GPUI without a display, refuse the copy
//!   with [`ClipboardError::Unsupported`]: a secret is never copied
//!   unmarked.
//!
//! What is kept of a copy is a number that names it, a [`SecretCopy`],
//! never the text: the clipboard's sequence number on Windows, the
//! pasteboard's change count on macOS, and on Linux the count of kyubi's
//! own secret copies. [`SecretClipboard::clear_if_current`] empties the
//! clipboard only while that copy is still its content, so a later copy by
//! the user is never wiped.
//!
//! Views reach the clipboard through [`SecretClipboardGlobal`] when a test
//! installs one, and through the platform otherwise, so a view test never
//! touches the real clipboard. The plain copy ([`crate::clipboard`]) uses the
//! same Windows and macOS calls without the markers (`copy_unmarked`), since
//! GPUI's own copy does not say whether it was made. A copy of formatted
//! text, and the reading of one, use the same calls on every platform, with
//! HTML in the markers' place (`copy_formatted` and `html`, D1332): GPUI
//! carries none. The read-back tests (`readback_tests.rs`)
//! do, and run only where CI starts them by name.

use std::rc::Rc;

mod html_format;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(all(
    test,
    any(
        target_os = "linux",
        target_os = "freebsd",
        target_os = "macos",
        windows
    )
))]
mod readback_tests;

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
use linux as platform;
#[cfg(target_os = "macos")]
use macos as platform;

/// A secret copy the clipboard may still hold: the number that names it
/// (see the module documentation). It holds nothing of the secret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SecretCopy {
    sequence: u64,
}

impl SecretCopy {
    /// A copy with this sequence number, for a test's clipboard.
    #[must_use]
    pub fn new(sequence: u64) -> Self {
        Self { sequence }
    }

    /// Its sequence number.
    #[must_use]
    pub fn sequence(self) -> u64 {
        self.sequence
    }
}

/// Why a secret was not copied or cleared. Messages hold nothing of it.
#[derive(Debug, thiserror::Error, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardError {
    /// This clipboard cannot be marked, so nothing was copied: no marking
    /// is built for the platform, GPUI has no display, or the Wayland
    /// compositor offers no data-control protocol.
    #[error("this clipboard cannot mark a secret, so nothing was copied")]
    Unsupported,
    /// The operating system or display server refused a clipboard call.
    #[error("the clipboard could not be used")]
    Os,
    /// The automation endpoint asked, in a session on real accounts (D156).
    #[error("automation may not copy from real accounts")]
    Withheld,
}

/// Where a secret copy goes: the platform's clipboard, or a test's.
pub trait SecretClipboard {
    /// Places `text` on the clipboard, marked as sensitive.
    ///
    /// # Errors
    ///
    /// [`ClipboardError::Unsupported`] where marking is not possible, and
    /// [`ClipboardError::Os`] when a clipboard call fails.
    fn copy(&self, text: &str) -> Result<SecretCopy, ClipboardError>;

    /// Empties the clipboard if `copy` is still its content; says whether it
    /// did.
    ///
    /// # Errors
    ///
    /// As for [`SecretClipboard::copy`].
    fn clear_if_current(&self, copy: SecretCopy) -> Result<bool, ClipboardError>;
}

/// The secret clipboard a test installs; without one, views use the
/// platform's ([`Platform`]).
#[derive(Clone)]
pub struct SecretClipboardGlobal(pub Rc<dyn SecretClipboard>);

impl gpui::Global for SecretClipboardGlobal {}

/// The platform's clipboard: on Linux, the one of the display GPUI is
/// connected to.
#[derive(Clone, Debug, Default)]
pub struct Platform {
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    display: Option<linux::Display>,
}

impl Platform {
    /// The clipboard of the display `cx`'s platform is connected to. On
    /// Linux that is GPUI's own choice of X11 or Wayland
    /// (`App::compositor_name`) at the socket or display name GPUI connected
    /// to (`App::graphical_environment`); headless, there is none, and a
    /// copy is refused. Elsewhere there is one clipboard.
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    #[must_use]
    pub fn of(cx: &gpui::App) -> Self {
        Self {
            display: linux::Display::of(cx),
        }
    }

    /// The platform's one clipboard (see the Linux variant).
    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    #[must_use]
    pub fn of(_cx: &gpui::App) -> Self {
        Self {}
    }
}

impl SecretClipboard for Platform {
    fn copy(&self, text: &str) -> Result<SecretCopy, ClipboardError> {
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        let sequence = platform::copy(self.display.as_ref(), text)?;
        #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
        let sequence = platform::copy(text)?;
        Ok(SecretCopy { sequence })
    }

    fn clear_if_current(&self, copy: SecretCopy) -> Result<bool, ClipboardError> {
        platform::clear_if_current(copy.sequence)
    }
}

/// A clipboard that takes no copy and still clears one made before.
struct Refusing(Rc<dyn SecretClipboard>);

impl SecretClipboard for Refusing {
    fn copy(&self, _text: &str) -> Result<SecretCopy, ClipboardError> {
        Err(ClipboardError::Withheld)
    }

    fn clear_if_current(&self, copy: SecretCopy) -> Result<bool, ClipboardError> {
        self.0.clear_if_current(copy)
    }
}

/// The clipboard views use: the test's, if one is installed, else the
/// platform's ([`Platform::of`]). While copies are withheld
/// ([`crate::clipboard::withhold`]) it refuses each.
pub fn current(cx: &gpui::App) -> Rc<dyn SecretClipboard> {
    let clipboard = cx.try_global::<SecretClipboardGlobal>().map_or_else(
        || Rc::new(Platform::of(cx)) as Rc<dyn SecretClipboard>,
        |g| Rc::clone(&g.0),
    );
    if crate::clipboard::withheld(cx) {
        return Rc::new(Refusing(clipboard));
    }
    clipboard
}

/// Places `text` on the clipboard with no marker: the plain copy of
/// [`crate::clipboard`], never a secret's.
#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn copy_unmarked(text: &str) -> Result<(), ClipboardError> {
    platform::copy_unmarked(text)
}

/// The longest HTML that is put on the clipboard or read from it, in bytes.
pub(crate) const HTML_MOST: usize = 1024 * 1024;

/// Places `text` on the clipboard with `html` beside it and no marker.
///
/// # Errors
///
/// [`ClipboardError::Unsupported`] where this clipboard takes no HTML from
/// kyubi, and [`ClipboardError::Os`] when the copy was not made.
#[cfg_attr(
    not(any(target_os = "linux", target_os = "freebsd")),
    expect(unused_variables, reason = "only there is the display a choice")
)]
pub(crate) fn copy_formatted(text: &str, html: &str, cx: &gpui::App) -> Result<(), ClipboardError> {
    if html.len() > HTML_MOST {
        return Err(ClipboardError::Os);
    }
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    return platform::copy_formatted(linux::Display::of(cx).as_ref(), text, html);
    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    platform::copy_formatted(text, html)
}

/// The HTML on the clipboard, if it holds any that is not too long and, on
/// Linux, where another program hands it over, arrives in time. `None` too
/// where kyubi cannot read HTML from this clipboard, or a call fails.
#[cfg_attr(
    not(any(target_os = "linux", target_os = "freebsd")),
    expect(unused_variables, reason = "only there is the display a choice")
)]
pub(crate) fn html(cx: &gpui::App) -> Option<String> {
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    let bytes = {
        let until = std::time::Instant::now() + std::time::Duration::from_millis(200);
        platform::html(linux::Display::of(cx).as_ref(), until).ok()?
    };
    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    let bytes = platform::html();
    html_format::decoded(&bytes?)
}

#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "Win32 clipboard calls that mark a secret copy, carry HTML and say whether a copy was made (D35, D1332; privacy-and-security.md, Clipboard)"
)]
mod platform {
    use windows::Win32::Foundation::{HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
        OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows::Win32::System::Memory::{
        GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
    };
    use windows::Win32::System::Ole::CF_UNICODETEXT;
    use windows::core::{Owned, PCWSTR, w};

    use super::{ClipboardError, HTML_MOST, html_format};

    /// The registered format that holds HTML (learn.microsoft.com, HTML
    /// Clipboard Format).
    const HTML: PCWSTR = w!("HTML Format");

    /// The registered formats that mark a copy, each with a DWORD 0
    /// (learn.microsoft.com, Clipboard Formats, "Cloud Clipboard and
    /// Clipboard History Formats").
    const MARKS: [PCWSTR; 3] = [
        w!("ExcludeClipboardContentFromMonitorProcessing"),
        w!("CanIncludeInClipboardHistory"),
        w!("CanUploadToCloudClipboard"),
    ];

    /// The clipboard, open for this thread until dropped.
    struct Open;

    impl Open {
        fn new() -> Result<Self, ClipboardError> {
            // SAFETY: no window owns the clipboard while it is open (a null
            // owner is allowed), and `Drop` closes it on every path.
            unsafe { OpenClipboard(None) }.map_err(|_os| ClipboardError::Os)?;
            Ok(Self)
        }
    }

    impl Drop for Open {
        fn drop(&mut self) {
            // SAFETY: this thread opened the clipboard in `Open::new`.
            let _closed = unsafe { CloseClipboard() };
        }
    }

    /// Hands `data` to the open clipboard as `format`, in a moveable global
    /// block the system owns once the call succeeds.
    fn put<T: Copy>(format: u32, data: &[T]) -> Result<(), ClipboardError> {
        let size = size_of_val(data);
        // SAFETY: a plain allocation of `size` bytes; the block is freed by
        // `Owned` unless the clipboard takes it below.
        let global =
            unsafe { GlobalAlloc(GMEM_MOVEABLE, size) }.map_err(|_os| ClipboardError::Os)?;
        // SAFETY: `global` is a live block this function allocated.
        let global = unsafe { Owned::new(global) };
        // SAFETY: `global` is a live moveable block; the lock is undone
        // below.
        let ptr = unsafe { GlobalLock(*global) };
        if ptr.is_null() {
            return Err(ClipboardError::Os);
        }
        // SAFETY: `ptr` points at `size` writable bytes, which `data` fills
        // exactly; the two do not overlap.
        unsafe {
            std::ptr::copy_nonoverlapping(data.as_ptr().cast::<u8>(), ptr.cast::<u8>(), size);
        }
        // SAFETY: the block was locked once above. Its result says whether
        // the lock count reached zero, which it must, and is not an error.
        let _unlocked = unsafe { GlobalUnlock(*global) };
        // SAFETY: the clipboard is open (the caller holds `Open`) and was
        // emptied by this thread, and `global` is a moveable block holding
        // the data of `format`.
        unsafe { SetClipboardData(format, Some(HANDLE(global.0))) }
            .map_err(|_os| ClipboardError::Os)?;
        // The system owns the block now.
        let _owned_by_the_system = std::mem::ManuallyDrop::new(global);
        Ok(())
    }

    /// The number of the registered format `name`, a static NUL-terminated
    /// wide string.
    fn registered(name: PCWSTR) -> Result<u32, ClipboardError> {
        // SAFETY: every caller passes a static NUL-terminated wide string.
        match unsafe { RegisterClipboardFormatW(name) } {
            0 => Err(ClipboardError::Os),
            format => Ok(format),
        }
    }

    /// Replaces the clipboard's content with `text`, the formats of `marks`
    /// and `html`.
    fn write(text: &str, marks: &[PCWSTR], html: Option<&[u8]>) -> Result<(), ClipboardError> {
        let mut wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
        let put_all = (|| {
            let _open = Open::new()?;
            // SAFETY: this thread holds the clipboard open.
            unsafe { EmptyClipboard() }.map_err(|_os| ClipboardError::Os)?;
            let placed = (|| {
                put(u32::from(CF_UNICODETEXT.0), &wide)?;
                for &name in marks {
                    put(registered(name)?, &[0_u32])?;
                }
                if let Some(html) = html {
                    put(registered(HTML)?, html)?;
                }
                Ok(())
            })();
            if placed.is_err() {
                // A copy that failed leaves nothing, never the text without
                // its marks (D108: a secret is never copied unmarked).
                // SAFETY: this thread still holds the clipboard open.
                let _emptied = unsafe { EmptyClipboard() };
            }
            placed
        })();
        // Best effort: the text's own copy here does not outlive the call.
        wide.fill(0);
        std::hint::black_box(&wide);
        put_all
    }

    pub(super) fn copy_unmarked(text: &str) -> Result<(), ClipboardError> {
        write(text, &[], None)
    }

    pub(super) fn copy_formatted(text: &str, html: &str) -> Result<(), ClipboardError> {
        write(text, &[], Some(&html_format::written(html)))
    }

    /// The HTML on the clipboard, if it holds any.
    pub(super) fn html() -> Option<Vec<u8>> {
        let format = registered(HTML).ok()?;
        let _open = Open::new().ok()?;
        // SAFETY: this thread holds the clipboard open. The handle is the
        // clipboard's and is only read, before the clipboard is closed.
        let global = HGLOBAL(unsafe { GetClipboardData(format) }.ok()?.0);
        // SAFETY: `global` is a live block for as long as the clipboard is
        // open.
        let size = unsafe { GlobalSize(global) };
        if size == 0 || size > HTML_MOST {
            return None;
        }
        // SAFETY: as above; the lock is undone below.
        let ptr = unsafe { GlobalLock(global) };
        if ptr.is_null() {
            return None;
        }
        // SAFETY: the block is locked and holds `size` bytes, which nothing
        // writes while the clipboard is open.
        let bytes = unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), size) }.to_vec();
        // SAFETY: the block was locked once above.
        let _unlocked = unsafe { GlobalUnlock(global) };
        html_format::fragment(&bytes).map(<[u8]>::to_vec)
    }

    pub(super) fn copy(text: &str) -> Result<u64, ClipboardError> {
        write(text, &MARKS, None)?;
        // Read once the clipboard is closed, so it counts every change this
        // copy made. A copy by another program in the moment between the
        // close and this read would be taken for kyubi's, and cleared later.
        // SAFETY: no precondition.
        Ok(u64::from(unsafe { GetClipboardSequenceNumber() }))
    }

    pub(super) fn clear_if_current(sequence: u64) -> Result<bool, ClipboardError> {
        let _open = Open::new()?;
        // While the clipboard is open no other program can change it, so
        // the check and the clear see the same content.
        // SAFETY: no precondition.
        if u64::from(unsafe { GetClipboardSequenceNumber() }) != sequence {
            return Ok(false);
        }
        // SAFETY: this thread holds the clipboard open.
        unsafe { EmptyClipboard() }.map_err(|_os| ClipboardError::Os)?;
        Ok(true)
    }
}

/// Platforms where no marking is built: a secret copy is refused.
#[cfg(not(any(
    windows,
    target_os = "macos",
    target_os = "linux",
    target_os = "freebsd"
)))]
mod platform {
    use super::ClipboardError;

    pub(super) fn copy(_text: &str) -> Result<u64, ClipboardError> {
        Err(ClipboardError::Unsupported)
    }

    pub(super) fn clear_if_current(_sequence: u64) -> Result<bool, ClipboardError> {
        Err(ClipboardError::Unsupported)
    }

    pub(super) fn copy_formatted(_text: &str, _html: &str) -> Result<(), ClipboardError> {
        Err(ClipboardError::Unsupported)
    }

    pub(super) fn html() -> Option<Vec<u8>> {
        None
    }
}
