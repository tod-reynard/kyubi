// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Desktop notifications through GPUI's system notifications
//! ([D62](../../docs/architecture.md#decision-records);
//! [privacy-and-security.md, OS notifications](../../docs/privacy-and-security.md#matrix-leak-controls)).
//!
//! Kyubi posts OS notifications only through `App::show_system_notification`
//! (toasts on Windows, `notify-rust` over D-Bus on Linux,
//! `UNUserNotificationCenter` on macOS, in `gpui-pre` 0.3.14). Whether one
//! is posted and what it says is `kyubi_core::notify::decide_notification`,
//! asked by each window's notifier (`workspace/notifier.rs`); this file
//! sets the process's identity, which GPUI needs before it posts anything,
//! routes an activated notification to the window that posted it as the
//! named action [`actions::Open`], and on Windows clears the toasts the
//! operating system keeps for kyubi, on exit and when notifications are
//! turned off.
//!
//! A notification's tag names the window and the event by interned
//! numbers, never by a Matrix identifier: Windows keeps the tag with the
//! toast.

use std::collections::HashMap;

use gpui::{App, Global, SharedString, SystemNotificationResponse, WindowId};

/// The notification actions (D25).
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument is a plain integer"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Open the room a desktop notification is about, through the account
    /// it names first; with no `id`, the latest notification's.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = notifications)]
    pub struct Open {
        /// The notification's number in this window; none opens the latest.
        #[serde(default)]
        pub id: Option<u64>,
    }
}

/// The identity GPUI gives the process (on Windows the `AppUserModelID`,
/// which GPUI also records under the current user's
/// `Software\Classes\AppUserModelId`). It stays on the machine.
pub const APP_ID: &str = "Kyubi";

/// The name the operating system shows for kyubi's notifications.
pub const APP_NAME: &str = "Kyubi";

/// Which window posted each notification still known, by its tag.
#[derive(Default)]
pub(crate) struct Routes(HashMap<SharedString, (WindowId, u64)>);

impl Global for Routes {}

/// The tag of notification `id` of the window numbered `window`.
pub(crate) fn tag(window: u64, id: u64) -> SharedString {
    SharedString::from(format!("{window}.{id}"))
}

/// Notes that `window` posted notification `id` under `tag`.
pub(crate) fn route(tag: SharedString, window: WindowId, id: u64, cx: &mut App) {
    cx.default_global::<Routes>().0.insert(tag, (window, id));
}

/// Sets the process's identity and the handler of activated notifications,
/// and clears kyubi's toast history when the application quits. Call it
/// once, before a window opens.
pub fn init(cx: &mut App) {
    cx.set_app_identity(APP_ID, APP_NAME);
    cx.on_system_notification_response(|response, cx| activated(&response, cx));
    cx.on_app_quit(|_cx| {
        clear_history();
        std::future::ready(())
    })
    .detach();
}

/// Carries an activated notification to the window that posted it, as
/// [`actions::Open`]: the only way a notification moves focus.
fn activated(response: &SystemNotificationResponse, cx: &mut App) {
    let Some((window, id)) = cx
        .try_global::<Routes>()
        .and_then(|routes| routes.0.get(&response.tag).copied())
    else {
        return;
    };
    let Some(handle) = cx.windows().into_iter().find(|w| w.window_id() == window) else {
        return;
    };
    let _dispatched = handle.update(cx, |_, window, cx| {
        window.dispatch_action(Box::new(actions::Open { id: Some(id) }), cx);
    });
}

/// Clears the toasts Windows keeps for kyubi (D62). Elsewhere it does
/// nothing: GPUI's Linux and macOS paths keep no history of their own.
pub fn clear_history() {
    #[cfg(windows)]
    {
        use kyubi_matrix::log_events;
        use windows::UI::Notifications::ToastNotificationManager;
        let cleared = ToastNotificationManager::History()
            .and_then(|history| history.ClearWithId(&windows::core::HSTRING::from(APP_ID)));
        tracing::info!(
            name: log_events::NOTIFICATIONS_HISTORY_CLEARED,
            ok = cleared.is_ok()
        );
    }
}
