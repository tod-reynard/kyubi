// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The secret copy on Linux (and FreeBSD, where GPUI uses the same
//! backends): the text and the type `x-kde-passwordManagerHint` with the
//! value `secret` (KDE D12539, the convention password managers follow), offered on
//! the display GPUI is connected to.
//!
//! On X11 and on Wayland the clipboard holds no data: the program that owns
//! the selection hands it to each reader on request. So a copy starts a
//! thread with a connection of its own (`x11.rs`, `wayland.rs`) that serves
//! the secret until another copy takes the selection or kyubi clears it,
//! then zeroes its copy of the text and ends. The copy's number counts
//! kyubi's own secret copies; only the latest can be cleared, and only
//! while it still holds the selection.

mod wayland;
mod x11;

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use super::ClipboardError;

/// The MIME type, or X11 target, that marks the copy.
pub(super) const HINT: &str = "x-kde-passwordManagerHint";
/// The marker's value.
pub(super) const HINT_VALUE: &[u8] = b"secret";

/// The display server a secret copy goes to: the one GPUI is connected to.
#[derive(Clone, Debug)]
pub(super) enum Display {
    /// An X11 display name, such as `:0`.
    X11(String),
    /// The path of a Wayland compositor's socket.
    Wayland(PathBuf),
}

impl Display {
    /// The display `cx`'s platform is connected to, as GPUI names it; `None`
    /// while it is headless.
    pub(super) fn of(cx: &gpui::App) -> Option<Self> {
        let environment = cx.graphical_environment()?;
        match cx.compositor_name() {
            "Wayland" => Self::wayland(environment.wayland_display?, environment.xdg_runtime_dir),
            "X11" => environment.x11_display?.into_string().ok().map(Self::X11),
            _ => None,
        }
    }

    /// The socket `WAYLAND_DISPLAY` names: an absolute path, or a name in
    /// `XDG_RUNTIME_DIR` (wayland-client's `Connection::connect_to_env`
    /// resolves it the same way).
    fn wayland(
        display: std::ffi::OsString,
        runtime_dir: Option<std::ffi::OsString>,
    ) -> Option<Self> {
        let display = PathBuf::from(display);
        let socket = if display.is_absolute() {
            display
        } else {
            PathBuf::from(runtime_dir?).join(display)
        };
        Some(Self::Wayland(socket))
    }

    /// The display this process's environment names, Wayland first as GPUI
    /// prefers it: for the read-back tests, which have no GPUI platform.
    #[cfg(test)]
    pub(super) fn from_env() -> Option<Self> {
        match std::env::var_os("WAYLAND_DISPLAY").filter(|d| !d.is_empty()) {
            Some(display) => Self::wayland(display, std::env::var_os("XDG_RUNTIME_DIR")),
            None => std::env::var("DISPLAY")
                .ok()
                .filter(|d| !d.is_empty())
                .map(Self::X11),
        }
    }
}

/// A secret's bytes, zeroed when dropped (best effort, as on Windows).
pub(super) struct Secret(Vec<u8>);

impl Secret {
    fn new(text: &str) -> Self {
        Self(text.as_bytes().to_vec())
    }

    pub(super) fn bytes(&self) -> &[u8] {
        &self.0
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.fill(0);
        std::hint::black_box(&self.0);
    }
}

/// Gives up the selection if the copy still holds it, and says whether it
/// did. Each backend's copy returns one.
pub(super) type Release = Box<dyn FnOnce() -> Result<bool, ClipboardError> + Send>;

/// The latest secret copy: its number and how to give it up.
struct Live {
    sequence: u64,
    release: Release,
}

/// The latest secret copy, if it has not been cleared. An earlier one needs
/// no entry: the later copy took the selection from it, and its thread
/// ended on that.
static LIVE: Mutex<Option<Live>> = Mutex::new(None);
/// The number of secret copies made, the last one's number.
static COPIES: AtomicU64 = AtomicU64::new(0);

/// Maps an error of a display-server call, which says nothing of the
/// secret, to [`ClipboardError::Os`].
pub(super) fn os<E>(_error: E) -> ClipboardError {
    ClipboardError::Os
}

pub(super) fn copy(display: Option<&Display>, text: &str) -> Result<u64, ClipboardError> {
    let display = display.ok_or(ClipboardError::Unsupported)?;
    let secret = Secret::new(text);
    let release = match display {
        Display::X11(name) => x11::copy(name, secret)?,
        Display::Wayland(socket) => wayland::copy(socket, secret)?,
    };
    let sequence = COPIES.fetch_add(1, Ordering::Relaxed) + 1;
    *LIVE.lock().unwrap_or_else(PoisonError::into_inner) = Some(Live { sequence, release });
    Ok(sequence)
}

pub(super) fn clear_if_current(sequence: u64) -> Result<bool, ClipboardError> {
    let mut live = LIVE.lock().unwrap_or_else(PoisonError::into_inner);
    match live.take() {
        Some(current) if current.sequence == sequence => (current.release)(),
        other => {
            *live = other;
            Ok(false)
        }
    }
}
