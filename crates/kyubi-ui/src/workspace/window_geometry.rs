// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The window's size, place and state as a saved layout keeps them (D121;
//! [ui-and-keyboard.md, Persistence](../../../../docs/ui-and-keyboard.md#persistence)):
//! GPUI's [`WindowBounds`] and displays converted to the file's whole
//! logical pixels and back. Where the window opens is
//! [`window_place::place`]'s; this module converts, calls it, and gives
//! GPUI the result. The log says the state and whether the window was
//! moved, never its bounds or its display (D22).
//!
//! GPUI 0.3.14 (`gpui-pre`) gives what is needed: `Window::window_bounds`
//! answers the state with the bounds a maximized or full-screen window
//! returns to (`window.rs` L2885; on Windows from `GetWindowPlacement`,
//! `gpui-pre-windows` `window.rs` L216-247), `WindowOptions::window_bounds`
//! opens a window in a state and `display_id` on a display (`window.rs`
//! L1685-1758), and each display names itself stably by
//! `PlatformDisplay::uuid` (`platform.rs` L678-680). On macOS a window's
//! bounds are relative to its display (`gpui-pre-macos` `window.rs`
//! L985-1002, L1118-1130), so they are moved by that display's origin
//! before they are placed among the displays and back after.

use gpui::{
    App, Bounds, DisplayId, Pixels, PlatformDisplay, Window, WindowBounds, point, px, size,
};
use kyubi_matrix::account::manager::WindowsRead;
use kyubi_matrix::log_events;

use super::session_file::{self, GeometryFile, WindowStateFile};
use super::window_place::{self, Grab, Rect};

/// The size a window opens at when its profile saved none.
const DEFAULT_WIDTH: f32 = 1200.;
const DEFAULT_HEIGHT: f32 = 780.;

/// How much of the window bar a display must show for a saved window to
/// open where it was: the bar's full height (`chrome::WINDOW_BAR`) and
/// this width, enough to grab it.
pub(super) const GRAB: Grab = Grab {
    width: 120,
    height: 36,
};

/// Whether a window's bounds are relative to its display, not to the
/// screen space of all displays.
const RELATIVE: bool = cfg!(target_os = "macos");

/// The name of a state, which is all the log says of a window's geometry.
pub(super) const fn state_name(state: WindowStateFile) -> &'static str {
    match state {
        WindowStateFile::Windowed => "windowed",
        WindowStateFile::Maximized => "maximized",
        WindowStateFile::FullScreen => "full_screen",
    }
}

/// Whole pixels, rounded and clamped so the cast keeps the value: a window
/// or display is far smaller than the clamp.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the value is rounded and clamped to plus or minus 2^24 before the cast"
)]
fn whole(value: Pixels) -> i32 {
    f32::from(value).round().clamp(-16_777_216.0, 16_777_216.0) as i32
}

/// A length in whole pixels, none below zero.
fn length(value: Pixels) -> u32 {
    u32::try_from(whole(value)).unwrap_or(0)
}

/// Pixels of a whole number, which a window's or display's size and place
/// hold exactly as an `f32` (below 2^24).
#[expect(
    clippy::cast_precision_loss,
    reason = "window coordinates are far below 2^24, which an f32 holds exactly"
)]
fn pixels(value: i64) -> Pixels {
    px(value as f32)
}

/// GPUI bounds in whole pixels.
pub(super) fn rect_of(bounds: Bounds<Pixels>) -> Rect {
    Rect {
        x: whole(bounds.origin.x),
        y: whole(bounds.origin.y),
        width: length(bounds.size.width),
        height: length(bounds.size.height),
    }
}

/// Whole pixels as GPUI bounds.
pub(super) fn bounds_of(rect: Rect) -> Bounds<Pixels> {
    Bounds {
        origin: point(pixels(rect.x.into()), pixels(rect.y.into())),
        size: size(pixels(rect.width.into()), pixels(rect.height.into())),
    }
}

/// What the file keeps of GPUI's `bounds` on the display named `display`.
pub(super) fn geometry_of(bounds: WindowBounds, display: Option<String>) -> GeometryFile {
    let (state, bounds) = match bounds {
        WindowBounds::Windowed(b) => (WindowStateFile::Windowed, b),
        WindowBounds::Maximized(b) => (WindowStateFile::Maximized, b),
        WindowBounds::Fullscreen(b) => (WindowStateFile::FullScreen, b),
    };
    let rect = rect_of(bounds);
    GeometryFile {
        state,
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
        display,
    }
}

/// The stable name of `display`, where the platform gives one.
fn display_name(display: &dyn PlatformDisplay) -> Option<String> {
    display.uuid().ok().map(|uuid| uuid.to_string())
}

/// The window's geometry now, and whether it is shown: a minimized window
/// is not, and what GPUI reports of it then is not what it returns to.
pub(super) fn read(window: &Window, cx: &App) -> (GeometryFile, bool) {
    let display = window.display(cx).and_then(|d| display_name(d.as_ref()));
    (
        geometry_of(window.window_bounds(), display),
        window.is_visible(),
    )
}

/// The geometry the default profile's entry holds in what a start read,
/// if the entry parses: a window opens in the default profile until
/// profiles can be chosen (D118, D121).
pub(crate) fn saved(read: &WindowsRead) -> Option<GeometryFile> {
    match read {
        WindowsRead::Read(bytes) => session_file::parse_profile(bytes, None)
            .ok()
            .and_then(|(own, _)| own)
            .and_then(|own| own.window),
        _ => None,
    }
}

/// The origin of `display`'s bounds, where bounds are relative to it.
fn origin(display: Option<&dyn PlatformDisplay>) -> (i32, i32) {
    match display {
        Some(d) if RELATIVE => {
            let r = rect_of(d.bounds());
            (r.x, r.y)
        }
        _ => (0, 0),
    }
}

/// How the main window opens: at the default size, centred, unless `saved`
/// names its profile's state and bounds, which [`window_place::place`]
/// keeps or moves among the current displays (D121). Answers the bounds
/// and the display to open on.
pub(crate) fn opening(saved: Option<&GeometryFile>, cx: &App) -> (WindowBounds, Option<DisplayId>) {
    let default = || {
        (
            WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(DEFAULT_WIDTH), px(DEFAULT_HEIGHT)),
                cx,
            )),
            None,
        )
    };
    let Some(saved) = saved else {
        return default();
    };
    let displays = cx.displays();
    let areas: Vec<Rect> = displays
        .iter()
        .map(|d| rect_of(d.visible_bounds()))
        .collect();
    let main = cx
        .primary_display()
        .and_then(|p| displays.iter().position(|d| d.id() == p.id()))
        .unwrap_or(0);
    let named = saved.display.as_ref().and_then(|name| {
        displays
            .iter()
            .position(|d| display_name(d.as_ref()).as_ref() == Some(name))
    });
    let (dx, dy) = origin(displays.get(named.unwrap_or(main)).map(|d| &**d));
    let rect = Rect {
        x: saved.x.saturating_add(dx),
        y: saved.y.saturating_add(dy),
        width: saved.width,
        height: saved.height,
    };
    let Some(placed) = window_place::place(rect, &areas, main, named, GRAB) else {
        return default();
    };
    let display = displays.get(placed.display);
    let (dx, dy) = origin(display.map(|d| &**d));
    let bounds = bounds_of(Rect {
        x: placed.rect.x.saturating_sub(dx),
        y: placed.rect.y.saturating_sub(dy),
        ..placed.rect
    });
    tracing::info!(
        name: log_events::LAYOUT_WINDOW_PLACED,
        state = state_name(saved.state),
        moved = placed.moved
    );
    let bounds = match saved.state {
        WindowStateFile::Windowed => WindowBounds::Windowed(bounds),
        WindowStateFile::Maximized => WindowBounds::Maximized(bounds),
        WindowStateFile::FullScreen => WindowBounds::Fullscreen(bounds),
    };
    (bounds, display.map(|d| d.id()))
}
