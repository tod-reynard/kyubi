// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Desktop notifications through GPUI's system notifications
//! ([D62](../../docs/architecture.md#decision-records);
//! [privacy-and-security.md, OS notifications](../../docs/privacy-and-security.md#matrix-leak-controls)).
//!
//! Kyubi posts OS notifications only through `App::show_system_notification`
//! (toasts on Windows, `notify-rust` over D-Bus on Linux,
//! `UNUserNotificationCenter` on macOS, in `gpui` 0.3.0). Whether one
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
//!
//! An automation session (`--automation`, which only a development build
//! with the `automation` feature accepts, and only when the core's
//! `automation_may_start` admits it) runs with [`Delivery::Withheld`]: the
//! notifier still asks the core and keeps its records, so
//! `notifications::Open` works, but nothing reaches the operating system.
//! No identity is set (on Windows, nothing is written under
//! `Software\Classes\AppUserModelId`), no toast is posted and no toast
//! history is cleared. The semantic snapshot counts what was withheld.

use std::collections::HashMap;

use gpui::{App, Entity, Global, SharedString, SystemNotificationResponse, WeakEntity, WindowId};
use kyubi_core::notify::{Delivery as CoreDelivery, body_as_markup, delivery_for, delivery_of};

use crate::workspace::Workspace;

/// The notification actions (D25).
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument is a plain integer"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Turn "do not disturb" on: no desktop notification until kyubi exits, or for `minutes` when given, or until it is turned off again. On, without `minutes`, it turns it off; with them, it starts again for that long.

    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = notifications)]
    pub struct DoNotDisturb {
        /// How many minutes it lasts; none lasts until kyubi exits.
        #[serde(default)]
        pub minutes: Option<u64>,
    }

    /// Open the message a desktop notification is about in its room, through
    /// the account it names first; with no `id`, the latest notification's.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = notifications)]
    pub struct Open {
        /// The notification's number in this window; none opens the latest.
        #[serde(default)]
        pub id: Option<u64>,
    }

    /// Which messages the inbox lists.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum FilterArg {
        /// Everything.
        All,
        /// Mentions.
        Mentions,
        /// Direct messages.
        Direct,
        /// Replies in threads.
        Threads,
    }

    /// A tab of the inbox (D437).
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum TabArg {
        /// The messages that would have notified. It was called
        /// `notifications` until 2027, and key bindings may say so still.
        #[serde(alias = "notifications")]
        Messages,
        /// The invitations.
        Invites,
        /// Who asks to join a room (D742).
        Requests,
        /// The rooms an account was removed or banned from, and its messages
        /// that somebody else deleted (D1247).
        Removals,
    }

    /// Show a tab of the inbox, and open the inbox where it is not shown.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = notifications)]
    pub struct SetTab {
        /// The tab.
        pub tab: TabArg,
    }

    /// List only one kind of message in the inbox, or all.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = notifications)]
    pub struct SetFilter {
        /// What it lists.
        pub filter: FilterArg,
    }

    /// Select a row of the inbox: a room's, a message's under it, or that of
    /// somebody who asks to join a room.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = notifications)]
    pub struct Select {
        /// A room's row, by its interned (account, room) key, as in its
        /// `.room.<k>` ID.
        #[serde(default)]
        pub room: Option<u64>,
        /// A message's row, by its number, as in its `.message.<n>` ID.
        #[serde(default)]
        pub message: Option<u64>,
        /// Another row of `room` than its own.
        #[serde(default)]
        pub row: Option<RowArg>,
        /// Who asks to join `room`, by their interned key, as in their
        /// `.room.<k>.asks.<n>` ID.
        #[serde(default)]
        pub user: Option<u64>,
    }

    /// A row of the inbox that is no message and no room's own.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum RowArg {
        /// The one that shows its other messages.
        More,
        /// The one that looks for its older messages.
        Older,
        /// The folded line of the bans from other rooms, which goes without
        /// a room.
        Bans,
        /// The line of the rooms that were not looked through, which goes
        /// without a room, too.
        Unchecked,
    }

    /// List all messages the inbox holds of a room, or only the newest five
    /// again.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = notifications)]
    pub struct ShowMore {
        /// The room, by its interned (account, room) key; the selected
        /// row's when absent.
        #[serde(default)]
        pub room: Option<u64>,
    }

    /// Look further back for unread messages of a room (D434).
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = notifications)]
    pub struct LookFurther {
        /// The room, by its interned (account, room) key; the selected
        /// row's when absent.
        #[serde(default)]
        pub room: Option<u64>,
    }

    /// Which side of the target a split opens on.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum SplitArg {
        /// To its right.
        Right,
        /// Below it.
        Down,
    }

    /// Open the inbox's selected row in a split.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = notifications)]
    pub struct SplitSelected {
        /// Where the split opens.
        pub direction: SplitArg,
    }

    /// Mark a room of the inbox read without opening it (D431).
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = notifications)]
    pub struct MarkRead {
        /// The room, by its interned (account, room) key; the selected
        /// row's when absent.
        #[serde(default)]
        pub room: Option<u64>,
    }

    /// Mark a room of the inbox read for its own account only: the other
    /// accounts that have its messages keep them unread, whatever
    /// `notifications.messages.read_together` says (D1249).
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = notifications)]
    pub struct MarkReadAlone {
        /// The room, by its interned (account, room) key; the selected
        /// row's when absent.
        #[serde(default)]
        pub room: Option<u64>,
    }

    /// Open the message of the inbox's selected row in another account that
    /// has it too (D1249).
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = notifications)]
    pub struct OpenAs {
        /// The account, by its number in the window, from 1; the first other
        /// one that has the message when absent.
        #[serde(default)]
        pub account: Option<u64>,
    }

    gpui::actions!(
        notifications,
        [
            /// Open the inbox in the bottom dock, or focus it where it is.
            OpenInbox,
            /// Show the inbox, or hide its dock while it is on screen there.
            ToggleInbox,
            /// Open the next unread room of any account, mentions first.
            OpenNextUnread,
            /// Select the inbox's next row.
            SelectNext,
            /// Select the inbox's previous row.
            SelectPrev,
            /// Select the inbox's first row.
            SelectFirst,
            /// Select the inbox's last row.
            SelectLast,
            /// Open the selected row's room, at the message for a message.
            OpenSelected,
            /// Open the selected row's room, ready to write in its composer.
            WriteSelected,
            /// Show the selected row's room as a preview and stay in the inbox.
            PreviewSelected,
            /// Mark every unread room the inbox shows as read, after a question.
            MarkAllRead,
            /// Mark the rooms read that the question names.
            ConfirmMarkAll,
            /// Close the question and mark nothing read.
            CancelMarkAll,
            /// Show the inbox's next tab.
            NextTab,
            /// Show the inbox's previous tab.
            PrevTab,
            /// List the next kind of message in the inbox.
            NextFilter,
            /// List the previous kind of message in the inbox.
            PrevFilter,
            /// Show or hide the messages already read.
            ToggleRead,
            /// Show or hide the bans from rooms you were never in (D439).
            ToggleBans,
            /// Look further back in all rooms that were not looked through
            /// (D1244).
            CheckRooms,
            /// Let the person of the selected request into the room (D742).
            LetIn,
            /// Turn the selected request down, after a question that takes a
            /// reason.
            TurnDown,
            /// Ban the person of the selected request from the room, after a
            /// question that takes a reason.
            BanAsker,
        ]
    );
}

/// The identity GPUI gives the process (on Windows the `AppUserModelID`,
/// which GPUI also records under the current user's
/// `Software\Classes\AppUserModelId`). It stays on the machine.
pub const APP_ID: &str = "Kyubi";

/// The name the operating system shows for kyubi's notifications.
pub const APP_NAME: &str = "Kyubi";

/// The name of kyubi's desktop file, without its ending. The windows carry it
/// as their application ID (`WM_CLASS` on X11), which is how a Linux desktop
/// joins them to that file, and the badge names the file (D832). Windows and
/// macOS do not read it.
pub const DESKTOP_ID: &str = "kyubi";

/// Whether the desktop's notifications are the freedesktop.org ones, which
/// `gpui_platform` posts on these systems.
const FREEDESKTOP: bool = cfg!(any(target_os = "linux", target_os = "freebsd"));

/// Whether a notification posted under the tag of an earlier one takes its
/// place. On Linux `gpui` 0.3.0 gives the notification server no ID to
/// replace (`gpui_platform_linux`, `system_notifications.rs`), so a second
/// one would stand beside the first.
pub(crate) const REPLACES: bool = !FREEDESKTOP;

/// The body to post for the plain text `body`: escaped by the core where
/// the desktop may read a body as markup, so that nobody's message or name
/// puts a link into a notification (NT-26, D321), and as it is elsewhere.
pub(crate) fn body_text(body: String) -> SharedString {
    if FREEDESKTOP {
        body_as_markup(&body).into()
    } else {
        body.into()
    }
}

/// Which window, and which workspace of it, posted each notification still
/// known, by its tag.
#[derive(Default)]
pub(crate) struct Routes(HashMap<SharedString, (WindowId, WeakEntity<Workspace>, u64)>);

impl Global for Routes {}

/// The tag of notification `id` of profile number `profile` in the window
/// numbered `window`. Two profiles may each tell of one event, which has one
/// number.
pub(crate) fn tag(window: u64, profile: u32, id: u64) -> SharedString {
    SharedString::from(format!("{window}.{profile}.{id}"))
}

/// Notes that `workspace`, in `window`, posted notification `id` under
/// `tag`.
pub(crate) fn route(
    tag: SharedString,
    window: WindowId,
    workspace: &Entity<Workspace>,
    id: u64,
    cx: &mut App,
) {
    cx.default_global::<Routes>()
        .0
        .insert(tag, (window, workspace.downgrade(), id));
}

/// Whether this process's notifications reach the operating system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    /// Posted through GPUI, with the process's identity set and kyubi's
    /// toast history cleared on exit: every session a person starts.
    System,
    /// Decided and recorded, never posted; no identity, no history
    /// cleared: automation sessions, so that `kyubi-ctl` and `just e2e`
    /// leave the machine's notification state alone.
    Withheld,
}

impl Delivery {
    /// The snapshot's name for it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Withheld => "withheld",
        }
    }

    /// The delivery a session chooses at its start: the core's
    /// `delivery_for` (NT-19, D64), which withholds exactly when the
    /// session's automation endpoint started.
    #[must_use]
    pub fn for_session(automation_started: bool) -> Self {
        Self::of(delivery_for(automation_started))
    }

    /// The core's delivery of the same name.
    const fn core(self) -> CoreDelivery {
        match self {
            Self::System => CoreDelivery::System,
            Self::Withheld => CoreDelivery::Withheld,
        }
    }

    /// The delivery of the core's name.
    const fn of(core: CoreDelivery) -> Self {
        match core {
            CoreDelivery::System => Self::System,
            CoreDelivery::Withheld => Self::Withheld,
        }
    }
}

/// The process's delivery and what went each way. A process without it
/// posts nothing: only [`init`] with [`Delivery::System`] lets a
/// notification out, which is the core's `delivery_of` (NT-19).
pub(crate) struct Deliveries {
    /// How notifications are delivered.
    pub(crate) delivery: Delivery,
    /// How many were posted to the operating system.
    pub(crate) posted: u64,
    /// How many the core said to show and were withheld.
    pub(crate) withheld: u64,
}

impl Global for Deliveries {}

/// Sets how notifications are delivered, with nothing counted yet.
pub(crate) fn set_delivery(delivery: Delivery, cx: &mut App) {
    cx.set_global(Deliveries {
        delivery,
        posted: 0,
        withheld: 0,
    });
}

/// The process's delivery, from what it chose: the core's `delivery_of`
/// (NT-19), which reads a process that never chose as withholding.
pub(crate) fn delivery(cx: &App) -> Delivery {
    let chosen = cx.try_global::<Deliveries>().map(|d| d.delivery.core());
    Delivery::of(delivery_of(chosen))
}

/// What the snapshot says of notifications: the delivery, and how many
/// were posted and withheld.
pub(crate) fn counts(cx: &App) -> (Delivery, u64, u64) {
    let delivery = delivery(cx);
    cx.try_global::<Deliveries>()
        .map_or((delivery, 0, 0), |d| (delivery, d.posted, d.withheld))
}

/// Posts `notification` when the process delivers to the operating
/// system, and otherwise counts it as withheld. The notifier's only way
/// out.
pub(crate) fn post(notification: gpui::SystemNotification, cx: &mut App) {
    // Whether it goes out is the core's reading of what the process chose.
    let delivery = delivery(cx);
    if !cx.has_global::<Deliveries>() {
        set_delivery(delivery, cx);
    }
    let system = delivery == Delivery::System;
    if system {
        cx.show_system_notification(notification);
    }
    let deliveries = cx.global_mut::<Deliveries>();
    if system {
        deliveries.posted = deliveries.posted.saturating_add(1);
    } else {
        deliveries.withheld = deliveries.withheld.saturating_add(1);
    }
}

/// Takes the notification of `tag` off the desktop, where the process
/// delivers to the operating system. One that is gone already stays so.
pub(crate) fn dismiss(tag: &str, cx: &App) {
    if delivery(cx) == Delivery::System {
        cx.dismiss_system_notification(tag).detach();
    }
}

/// Clears kyubi's toast history when the process delivers to the
/// operating system; an automation session has none to clear.
pub(crate) fn clear_history_if_delivered(cx: &App) {
    if delivery(cx) == Delivery::System {
        clear_history();
    }
}

/// Sets how notifications are delivered; with [`Delivery::System`] it also
/// sets the process's identity and clears kyubi's toast history when the
/// application quits. Activated notifications are routed either way. Call
/// it once, before a window opens.
pub fn init(cx: &mut App, delivery: Delivery) {
    set_delivery(delivery, cx);
    cx.on_system_notification_response(|response, cx| activated(&response, cx));
    if delivery == Delivery::System {
        cx.set_app_identity(APP_ID, APP_NAME);
        cx.on_app_quit(|_cx| {
            clear_history();
            std::future::ready(())
        })
        .detach();
    }
}

/// Carries an activated notification to the workspace that posted it, whose
/// profile the window shows first (D240), and otherwise as
/// [`actions::Open`]: the only way a notification moves focus.
fn activated(response: &SystemNotificationResponse, cx: &mut App) {
    let Some((window, workspace, id)) = cx
        .try_global::<Routes>()
        .and_then(|routes| routes.0.get(&response.tag).cloned())
    else {
        return;
    };
    let Some(handle) = cx.windows().into_iter().find(|w| w.window_id() == window) else {
        return;
    };
    let _dispatched = handle.update(cx, |_, window, cx| {
        // A profile disconnected since has no workspace any more.
        let Some(workspace) = workspace.upgrade() else {
            return;
        };
        let stage = workspace.read(cx).stage();
        if let Some(stage) = stage {
            let _gone = stage.update(cx, |stage, cx| {
                stage.open_notified(&workspace, id, window, cx);
            });
            return;
        }
        window.dispatch_action(Box::new(actions::Open { id: Some(id) }), cx);
    });
}

/// Clears the toasts Windows keeps for kyubi (D62). Elsewhere it does
/// nothing: GPUI's Linux and macOS paths keep no history of their own.
fn clear_history() {
    #[cfg(windows)]
    {
        use kyubi_matrix::log_events;
        use windows::UI::Notifications::ToastNotificationManager;
        let cleared = ToastNotificationManager::History()
            .and_then(|history| history.ClearWithId(&windows::core::HSTRING::from(APP_ID)));
        log_events::ended!(
            cleared.is_ok(), debug | warn,
            name: log_events::NOTIFICATIONS_HISTORY_CLEARED,
            ok = cleared.is_ok()
        );
    }
}
