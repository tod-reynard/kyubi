// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kyubi's GPUI views ([crate map](../../docs/architecture.md#crate-map)):
//! the workspace, which draws the core's layout as docks and a centre, the
//! command palette, the which-key overlay, the default keymap and the
//! light and dark themes. Milestone M1 adds them; the room list, timeline
//! and composer come with accounts ([milestones.md](../../docs/milestones.md)).

pub mod a11y;
pub mod accounts;
pub mod actions;
#[cfg(test)]
mod announce_tests;
pub mod assets;
pub mod capture;
pub mod clipboard;
#[cfg(test)]
mod composer_tests;
#[cfg(test)]
mod conflict_tests;
#[cfg(test)]
mod contrast_tests;
pub mod features;
#[cfg(test)]
mod hint_tests;
pub mod html;
pub mod keymap;
#[cfg(test)]
mod log_filter_tests;
pub mod logs;
#[cfg(test)]
mod member_order_tests;
mod module_rows;
pub mod notify;
pub mod paint;
pub mod palette;
#[cfg(test)]
mod rich_text_tests;
pub mod secret_clipboard;
pub mod settings;
pub mod settings_editor;
pub mod snapshot;
pub mod theme;
pub mod views;
pub mod which_key;
pub mod widgets;
pub mod workspace;

use gpui::{
    App, AppContext, Bounds, Window, WindowAppearance, WindowBounds, WindowHandle, WindowOptions,
    px, size,
};
use gpui_component::{Root, TitleBar};
use kyubi_core::appearance::{AppearanceMode, OsAppearance, ThemeMode};

pub use workspace::{ActionAnswer, Workspace};

use thiserror as _;
use tracing as _;

/// Initializes the components, then binds kyubi's keymap after theirs, so
/// kyubi's bindings win at equal depth: the default keymap of `preset`,
/// the resolved `keymap.preset`, which takes effect at startup. `delivery`
/// says whether desktop notifications reach the operating system:
/// [`notify::Delivery::Withheld`] for an automation session,
/// [`notify::Delivery::System`] otherwise.
pub fn init(
    cx: &mut App,
    delivery: notify::Delivery,
    preset: kyubi_settings::groups::KeymapPreset,
) {
    gpui_component::init(cx);
    assets::add_fonts(cx);
    keymap::bind_preset(cx, preset);
    notify::init(cx, delivery);
}

/// The theme mode the core resolves for this window: the setting is
/// `system` until settings exist, so it follows the OS (AP-1).
pub fn current_mode(window: &Window, _cx: &App) -> ThemeMode {
    let os = match window.appearance() {
        WindowAppearance::Light | WindowAppearance::VibrantLight => OsAppearance::Light,
        WindowAppearance::Dark | WindowAppearance::VibrantDark => OsAppearance::Dark,
    };
    kyubi_core::appearance::resolve(AppearanceMode::System, os)
}

/// How the main window first appears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowPresence {
    /// Shown and focused: the normal start.
    Shown,
    /// Shown without taking focus (automation sessions only).
    Background,
    /// Shown without taking focus and minimized at once (automation sessions
    /// only). It still draws, takes actions and renders screenshots at full
    /// size. A window that was never shown would render a 1x1 screenshot,
    /// because GPUI sizes its drawing surface on the first normal show and
    /// keeps that size while minimized (gpui-pre-windows 0.3.14, `events.rs`,
    /// `handle_size_msg`).
    Minimized,
}

/// Opens the main window with a workspace in the classic default layout.
/// Returns the window and its workspace.
///
/// # Errors
///
/// When the platform cannot open a window.
pub fn open_main_window(
    cx: &mut App,
    presence: WindowPresence,
) -> anyhow::Result<(WindowHandle<Root>, gpui::Entity<Workspace>)> {
    let bounds = Bounds::centered(None, size(px(1200.), px(780.)), cx);
    let mut workspace = None;
    let window = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            show: true,
            focus: presence == WindowPresence::Shown,
            // The window bar is kyubi's own (`workspace::chrome`).
            titlebar: Some(TitleBar::title_bar_options()),
            app_owns_titlebar_drag: true,
            ..WindowOptions::default()
        },
        |window, cx| {
            let ws = cx.new(|cx| Workspace::new(window, cx));
            workspace = Some(ws.clone());
            cx.new(|cx| Root::new(ws, window, cx))
        },
    )?;
    let workspace =
        workspace.ok_or_else(|| anyhow::anyhow!("the window opened without a workspace"))?;
    // The registry's accounts, each started after its own delay.
    workspace.update(cx, Workspace::restore_accounts);
    if presence == WindowPresence::Minimized {
        window.update(cx, |_, window, _| window.minimize_window())?;
    }
    Ok((window, workspace))
}
