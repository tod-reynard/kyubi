// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kyubi's GPUI views ([crate map](../../docs/architecture.md#crate-map)):
//! the workspace, which draws the core's layout as docks and a centre, the
//! command palette, the which-key overlay, the default keymap and the
//! light and dark themes. Milestone M1 adds them; the room list, timeline
//! and composer come with accounts ([milestones.md](../../docs/milestones.md)).

pub mod actions;
pub mod keymap;
pub mod palette;
pub mod snapshot;
pub mod theme;
pub mod views;
pub mod which_key;
pub mod workspace;

use gpui::{
    App, AppContext, Bounds, Window, WindowAppearance, WindowBounds, WindowHandle, WindowOptions,
    px, size,
};
use gpui_component::Root;
use kyubi_core::appearance::{AppearanceMode, OsAppearance, ThemeMode};

pub use workspace::Workspace;

// Linked for the views that come with accounts and settings.
use eyeball_im as _;
use kyubi_feature_api as _;
use kyubi_matrix as _;
use kyubi_settings as _;
use thiserror as _;
use tracing as _;

/// Initializes the components, then binds kyubi's keymap after theirs, so
/// kyubi's bindings win at equal depth.
pub fn init(cx: &mut App) {
    gpui_component::init(cx);
    keymap::bind_defaults(cx);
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

/// Opens the main window with a workspace in the classic default layout.
/// Returns the window and its workspace.
///
/// # Errors
///
/// When the platform cannot open a window.
pub fn open_main_window(
    cx: &mut App,
) -> anyhow::Result<(WindowHandle<Root>, gpui::Entity<Workspace>)> {
    let bounds = Bounds::centered(None, size(px(1200.), px(780.)), cx);
    let mut workspace = None;
    let window = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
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
    Ok((window, workspace))
}
