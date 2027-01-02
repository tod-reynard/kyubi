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
mod announce_runs_tests;
#[cfg(test)]
mod announce_tests;
pub mod assets;
pub mod at_rest;
#[cfg(test)]
mod bot_command_property_tests;
#[cfg(test)]
mod broadcast_rules_tests;
pub mod capture;
#[cfg(test)]
mod capture_notices_tests;
mod change_kinds;
pub mod clipboard;
#[cfg(test)]
mod command_rules_tests;
#[cfg(test)]
mod command_search_tests;
#[cfg(test)]
mod completion_property_tests;
#[cfg(test)]
mod composer_tests;
#[cfg(test)]
mod conflict_tests;
#[cfg(test)]
mod contrast_setting_tests;
#[cfg(test)]
mod contrast_tests;
#[cfg(test)]
mod copied_tests;
pub mod decoding;
mod device_px;
mod edit_source;
mod emoji;
mod emoji_table;
pub mod features;
pub mod file_watch;
pub mod heard;
#[cfg(test)]
mod hint_tests;
pub mod html;
pub mod keymap;
pub mod link_types;
pub mod live_files;
pub mod live_region;
#[cfg(test)]
mod log_filter_tests;
#[cfg(test)]
mod log_order_tests;
pub mod logs;
mod matching;
#[cfg(test)]
mod member_order_tests;
#[cfg(test)]
mod message_edit_tests;
mod module_rows;
#[cfg(test)]
mod name_rank_tests;
pub mod notify;
pub mod os_contrast;
pub mod os_window;
pub mod paint;
pub mod palette;
pub mod paste_check;
mod picture;
pub mod platform;
#[cfg(test)]
mod profiles_tests;
#[cfg(test)]
mod reading_tests;
pub mod reports;
#[cfg(test)]
mod rich_text_tests;
mod scroll;
pub mod sealed_files;
pub mod secret_clipboard;
pub mod settings;
pub mod settings_editor;
pub mod snapshot;
pub mod stage;
#[cfg(test)]
mod switcher_order_tests;
pub mod syntax;
pub mod taskbar;
pub mod text_edit;
pub mod text_editor;
pub mod theme;
pub mod unlock;
pub mod views;
mod waking;
pub mod which_key;
pub mod widgets;
pub mod workspace;

use std::cell::Cell;
use std::rc::Rc;

use gpui::{App, AppContext, WindowDecorations, WindowHandle, WindowOptions};
use gpui_component::{Root, TitleBar};
use kyubi_settings::groups::WindowFrame;

pub use stage::{CHOOSE_PROFILE, Stage, take_brought};
pub use workspace::{ActionAnswer, Workspace, exit_settings, start_mode};

use thiserror as _;
use tracing as _;

/// Initializes the components, then binds kyubi's keymap after theirs, so
/// kyubi's bindings win at equal depth: the default keymap of `keys`,
/// the resolved `keymap` settings, which [`keymap::follow`] follows from
/// then on. `delivery` says whether desktop notifications reach the
/// operating system: [`notify::Delivery::Withheld`] for an automation
/// session, [`notify::Delivery::System`] otherwise.
pub fn init(cx: &mut App, delivery: notify::Delivery, keys: kyubi_settings::groups::Keymap) {
    gpui_component::init(cx);
    assets::add_fonts(cx);
    keymap::keep_libraries(cx);
    keymap::bind_preset(cx, keys);
    notify::init(cx, delivery);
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
    /// keeps that size while minimized (`gpui_platform_windows` 0.3.0,
    /// `events.rs`, `handle_size_msg`).
    Minimized,
}

/// What every window of kyubi's own opens with: the bar at its top is
/// kyubi's (`workspace::chrome`), and the system is asked for none.
///
/// On Linux that takes `window_decorations`: GPUI asks for the system's
/// frame where a window says nothing (`gpui` 0.3.0, `window.rs`), and the
/// window then has two bars (B1581). GPUI keeps the system's all the same on
/// an X11 desktop where a window's own frame would not work: one with no
/// compositor, or a window manager without `_GTK_FRAME_EXTENTS`.
///
/// Where `frame` asks for the system's title bar, that is asked for instead
/// (D1223).
fn own_frame(frame: WindowFrame) -> WindowOptions {
    let framed = frame == WindowFrame::System;
    FRAMED.set(framed);
    if framed {
        return WindowOptions {
            titlebar: Some(gpui::TitlebarOptions {
                title: Some("Kyubi".into()),
                ..gpui::TitlebarOptions::default()
            }),
            window_decorations: Some(WindowDecorations::Server),
            app_id: Some(notify::DESKTOP_ID.to_owned()),
            ..WindowOptions::default()
        };
    }
    WindowOptions {
        titlebar: Some(TitleBar::title_bar_options()),
        app_owns_titlebar_drag: true,
        window_decorations: Some(WindowDecorations::Client),
        app_id: Some(notify::DESKTOP_ID.to_owned()),
        ..WindowOptions::default()
    }
}

thread_local! {
    /// Whether Kyubi's window was opened with the system's title bar, which on
    /// Windows and macOS stays so as long as it is open.
    static FRAMED: Cell<bool> = const { Cell::new(false) };
}

/// Whether Kyubi's window was opened with the system's title bar.
pub(crate) fn opened_framed() -> bool {
    FRAMED.get()
}

/// Has a test's window count as opened with the system's title bar, as on
/// Linux, where GPUI's test window says so itself.
#[cfg(test)]
pub(crate) fn pretend_framed() {
    if cfg!(not(target_os = "linux")) {
        FRAMED.set(true);
    }
}

/// Asks the system for its title bar, or for none, for a window that is open.
/// Only Linux can change it then.
pub(crate) fn ask_frame(frame: WindowFrame, window: &gpui::Window) {
    let framed = frame == WindowFrame::System;
    if cfg!(target_os = "linux") && FRAMED.replace(framed) != framed {
        window.request_decorations(if framed {
            WindowDecorations::Server
        } else {
            WindowDecorations::Client
        });
    }
}

/// `appearance.window.frame` of `profile`.
fn frame_of(profile: &str, cx: &App) -> WindowFrame {
    theme::Wanted::of(profile, cx).window.frame
}

/// The main window and its stage, once open.
pub type MainWindow = (WindowHandle<Root>, gpui::Entity<Stage>);

/// Opens the main window on the profile the launch activates (D241): the
/// one `profile` names, as `kyubi --profile` gives it, or what
/// `general.start.profile` says; none when it asks, and the window then
/// shows the list of profiles. The returned task resolves to the window and
/// its stage: GPUI opens a window on a later turn of the foreground
/// executor, not inside the call (`App::open_window`, gpui 0.3.0).
///
/// The windows' saved layouts are read first, on this thread, so that a
/// `Shown` window opens in its profile's saved state and bounds with no
/// jump (D121); the same read is restored once the accounts are listed.
/// An automation window (`Background`, `Minimized`) keeps the default size
/// and centring, and writes the saved geometry back as it was read.
///
/// # Errors
///
/// The task fails when the platform cannot open a window, or the
/// application is quitting.
pub fn open_main_window(
    cx: &mut App,
    presence: WindowPresence,
    profile: Option<&str>,
) -> gpui::Task<anyhow::Result<MainWindow>> {
    let read = cx
        .try_global::<accounts::AccountsGlobal>()
        .map(|g| g.0.read_window_layouts());
    let launch = stage::launch(profile, read.as_ref(), cx);
    let entry = launch
        .as_deref()
        .map(|name| Some(name).filter(|name| *name != kyubi_core::settings::DEFAULT_PROFILE));
    let saved = read
        .as_ref()
        .zip(entry)
        .and_then(|(read, entry)| workspace::window_geometry::saved(read, entry));
    let tracks = presence == WindowPresence::Shown;
    let (window_bounds, display_id) =
        workspace::window_geometry::opening(saved.as_ref().filter(|_| tracks), cx);
    // The build closure must be `'static`, so the stage it makes comes back
    // through a shared slot rather than a borrowed local.
    let built = Rc::new(Cell::new(None));
    let built_in_window = Rc::clone(&built);
    let shown = launch
        .as_deref()
        .unwrap_or(kyubi_core::settings::DEFAULT_PROFILE);
    let frame = frame_of(shown, cx);
    let opening = cx.open_window(
        WindowOptions {
            window_bounds: Some(window_bounds),
            display_id,
            show: true,
            focus: presence == WindowPresence::Shown,
            ..own_frame(frame)
        },
        move |window, cx| {
            // The profile's accounts are listed and its saved layout is
            // restored once they are, each account started at once or after
            // its own delay.
            let stage = cx.new(|cx| {
                let mut stage = Stage::new(read, tracks, window, cx);
                // A wish for the list that came since is in time: nothing has
                // connected yet (D1340).
                let asked = stage::launch_wish(cx);
                if let Some(name) = launch.filter(|_| !asked) {
                    stage.show(&name, window, cx);
                }
                stage
            });
            built_in_window.set(Some(stage.clone()));
            cx.new(|cx| Root::new(stage, window, cx))
        },
    );
    cx.spawn(async move |cx| {
        let window = opening.await?;
        let stage = built
            .take()
            .ok_or_else(|| anyhow::anyhow!("the window opened without a stage"))?;
        if presence == WindowPresence::Minimized {
            window.update(cx, |_, window, _| window.minimize_window())?;
        }
        Ok((window, stage))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// B1581: GPUI asks Linux for the system's title bar unless told not to.
    #[test]
    fn a_window_asks_for_no_second_title_bar() {
        let frame = own_frame(WindowFrame::Integrated);
        assert_eq!(frame.window_decorations, Some(WindowDecorations::Client));
        assert!(frame.titlebar.is_some_and(|bar| bar.appears_transparent));
    }
}
