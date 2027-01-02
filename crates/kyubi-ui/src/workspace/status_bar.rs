// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The status bar at the window's foot
//! ([D420](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, The status bar](../../../../docs/ui-and-keyboard.md#the-status-bar)).
//!
//! At its left stands what belongs to the focused panel: the view, the room
//! and the account that acts there, and the keys that lead on, or in their
//! stead what the last action said. At its right stands what belongs to the
//! window: "Do not disturb", the log, the background tasks, the inbox and the
//! accounts. Every part is a button that dispatches a named action (D25).
//!
//! How long a message stays, whether the bar is drawn, how an account's
//! state counts, whether routes are said, which accounts are drawn and what
//! a press on a view's button does are
//! the core's (`kyubi_core::status_bar`, BA-1 to BA-11). The shell waits for
//! the time the core gives (EX-4), and only while the window is active.

use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, App, BorrowAppContext as _, Context, FontWeight, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Role, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Task, Window, div,
};
use kyubi_core::account_state::AccountState;
use kyubi_core::action_answer::TextKind;
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::layout::{PanelId, Region, Visibility};
use kyubi_core::log_badge::LogBadge;
use kyubi_core::room_sidebar::SidebarList;
use kyubi_core::status_bar::{
    Tone, ViewPlace, ViewPress, bar_drawn, drawn_accounts, message_time, routes_said, state_tone,
    view_press,
};
use kyubi_settings::edit::EditOp;
use kyubi_settings::groups::KeymapPreset;
use kyubi_settings::write::{Edit, Target};

use self::actions::Part;
use super::badges::Badged as _;
use super::context_menu::HasMenu as _;
use super::context_menu::actions::{At, Open as OpenMenu, Subject};
use super::key_tip::Words;
use super::navigator_view::{count_text, id_text, pill};
use super::pointing::Shows as _;
use super::questions::module_action;
use super::status::{Serial, StatusLine};
use super::zoom::held_by;
use super::{PanelKind, Workspace, notifier};
use crate::a11y::{self, Pressable as _};
use crate::accounts::{self, Reader, navigator as nav_actions};
use crate::actions as workspace_actions;
use crate::assets::{Icon, icon};
use crate::settings::SettingsGlobal;
use crate::theme::{OUTLINE, Place, RADIUS_SMALL, fonts, scaled, spaced};
use crate::views::ViewKind;
use kyubi_settings::theme::Token;

/// The actions of a button that shows a view: the one that only shows it
/// and the one a press runs, which puts it away too.
pub(super) struct Ways {
    pub(super) open: Box<dyn Action>,
    pub(super) toggle: Box<dyn Action>,
}

/// The bar's height.
const HEIGHT: f32 = 25.;
/// The height of a button in it.
const BUTTON: f32 = 19.;
/// The most keys it names.
const MOST_KEYS: usize = 3;

/// The name of the log's button, with what its badge says (D814).
fn log_words(badge: Option<LogBadge>) -> String {
    let Some(LogBadge {
        warnings, errors, ..
    }) = badge
    else {
        return "Log".to_owned();
    };
    let of = |count: u64, one: &str| match count {
        0 => None,
        1 => Some(format!("1 {one}")),
        n => Some(format!("{n} {one}s")),
    };
    let new: Vec<String> = [of(errors, "error"), of(warnings, "warning")]
        .into_iter()
        .flatten()
        .collect();
    format!("Log, {} not seen yet", new.join(" and "))
}

/// The status bar's actions (D25).
pub(crate) mod actions {
    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// A part of the status bar that a setting shows or hides, or what a
    /// setting makes it do.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub(crate) enum Part {
        /// The whole bar: `interface.status_bar.shown`.
        Shown,
        /// The keys that lead on: `interface.status_bar.keys`.
        Keys,
        /// The accounts: `interface.status_bar.accounts`.
        Accounts,
        /// The button that shows the log: `interface.status_bar.log`.
        Log,
        /// The button that shows the background tasks:
        /// `interface.status_bar.tasks`.
        Tasks,
        /// Whether a message stays until it is dismissed:
        /// `interface.status_bar.keep_messages`.
        KeepMessages,
    }

    /// Show or hide a part of the status bar, by saving its setting in the
    /// file of the window's profile.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = status_bar)]
    #[expect(
        clippy::unsafe_derive_deserialize,
        reason = "gpui's Action derive writes the unsafe code, not these fields"
    )]
    pub(crate) struct Toggle {
        /// Which part.
        pub(crate) part: Part,
    }

    gpui::actions!(
        status_bar,
        [
            /// Dismiss the message in the status bar.
            Dismiss,
        ]
    );
}

impl Part {
    /// Every part, in the order the menu and the palette list them.
    pub(crate) const ALL: [Self; 6] = [
        Self::Keys,
        Self::Log,
        Self::Tasks,
        Self::Accounts,
        Self::KeepMessages,
        Self::Shown,
    ];

    /// The part's setting.
    const fn key(self) -> &'static str {
        match self {
            Self::Shown => "interface.status_bar.shown",
            Self::Keys => "interface.status_bar.keys",
            Self::Log => "interface.status_bar.log",
            Self::Tasks => "interface.status_bar.tasks",
            Self::Accounts => "interface.status_bar.accounts",
            Self::KeepMessages => "interface.status_bar.keep_messages",
        }
    }

    /// Whether `bar` has it on.
    pub(crate) const fn is_on(self, bar: &kyubi_settings::groups::StatusBar) -> bool {
        match self {
            Self::Shown => bar.shown,
            Self::Keys => bar.keys,
            Self::Log => bar.log,
            Self::Tasks => bar.tasks,
            Self::Accounts => bar.accounts,
            Self::KeepMessages => bar.keep_messages,
        }
    }

    /// Its name in an accessibility ID, and what toggling it does while it
    /// is `on`: in the bar's own menu, and in the palette.
    pub(crate) const fn words(self, on: bool) -> (&'static str, &'static str, &'static str) {
        match (self, on) {
            (Self::Shown, true) => ("shown", "Hide the status bar", "Hide the status bar"),
            (Self::Shown, false) => ("shown", "Show the status bar", "Show the status bar"),
            (Self::Keys, true) => ("keys", "Hide the keys", "Hide the keys in the status bar"),
            (Self::Keys, false) => ("keys", "Show the keys", "Show keys in the status bar"),
            (Self::Log, true) => (
                "log",
                "Hide the log button",
                "Hide the log button in the status bar",
            ),
            (Self::Log, false) => (
                "log",
                "Show the log button",
                "Show the log button in the status bar",
            ),
            (Self::Tasks, true) => (
                "tasks",
                "Hide the tasks button",
                "Hide the tasks button in the status bar",
            ),
            (Self::Tasks, false) => (
                "tasks",
                "Show the tasks button",
                "Show the tasks button in the status bar",
            ),
            (Self::Accounts, true) => (
                "accounts",
                "Hide the accounts",
                "Hide the accounts in the status bar",
            ),
            (Self::Accounts, false) => (
                "accounts",
                "Show the accounts",
                "Show the accounts in the status bar",
            ),
            (Self::KeepMessages, true) => (
                "keep_messages",
                "Let messages leave by themselves",
                "Let messages in the status bar leave by themselves",
            ),
            (Self::KeepMessages, false) => (
                "keep_messages",
                "Keep messages until dismissed",
                "Keep messages in the status bar until dismissed",
            ),
        }
    }
}

/// A key the bar names: what it leads to from where the keyboard is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Lead {
    /// To the composer.
    Write,
    /// To a thread's composer.
    WriteInThread,
    /// To a reply to the selected message.
    Reply,
    /// Ticks the selected member, to act on several.
    Select,
    /// Ticks the selected message, to act on several (D1011).
    SelectMessage,
    /// Sends the draft.
    Send,
    /// Back to the messages.
    Messages,
    /// To Vim's Normal mode.
    Normal,
    /// Opens the selected room.
    Open,
    /// Opens the selected thread.
    OpenThread,
    /// To the navigator's filter.
    Filter,
    /// To a label on everything that can be pressed.
    Hints,
}

impl Lead {
    /// In the order they are named.
    pub(super) const ALL: [Self; 12] = [
        Self::Write,
        Self::WriteInThread,
        Self::Reply,
        Self::Select,
        Self::SelectMessage,
        Self::Send,
        Self::Messages,
        Self::Normal,
        Self::Open,
        Self::OpenThread,
        Self::Filter,
        Self::Hints,
    ];

    /// What the key does, or `None` while the module it belongs to is not
    /// there.
    pub(super) fn action(self, cx: &App) -> Option<Box<dyn Action>> {
        Some(match self {
            Self::Write => Box::new(accounts::FocusComposer),
            Self::Reply => Box::new(accounts::Reply),
            Self::Select => Box::new(super::members::actions::Mark),
            Self::SelectMessage => Box::new(super::message_ticks::actions::Mark),
            Self::Send => Box::new(accounts::composer::Send::default()),
            // `escape` stays in the composer there (D568).
            Self::Messages if crate::keymap::preset(cx) == KeymapPreset::Standard => {
                Box::new(accounts::composer::LeaveUp)
            }
            Self::Messages => Box::new(accounts::composer::Leave),
            Self::Normal => Box::new(super::vim_actions::Press {
                keys: "escape".to_owned(),
            }),
            Self::Open => Box::new(nav_actions::Open),
            Self::Filter => Box::new(nav_actions::FocusFilter),
            Self::Hints => Box::new(super::hints::actions::Start),
            Self::WriteInThread => return module_action("threads::ReplyInThread", cx),
            Self::OpenThread => return module_action("threads::Open", cx),
        })
    }

    /// The word beside the key.
    const fn word(self) -> &'static str {
        match self {
            Self::Write | Self::WriteInThread => "write",
            Self::Reply => "reply",
            Self::Select | Self::SelectMessage => "select",
            Self::Send => "send",
            Self::Messages => "messages",
            Self::Normal => "normal",
            Self::Open | Self::OpenThread => "open",
            Self::Filter => "filter",
            Self::Hints => "hints",
        }
    }

    /// What it does, in full.
    const fn says(self) -> &'static str {
        match self {
            Self::Write => "Write a message",
            Self::WriteInThread => "Write a reply in the thread",
            Self::Reply => "Reply to the selected message",
            Self::Select | Self::SelectMessage => "Select this one, to act on several",
            Self::Send => "Send the message",
            Self::Messages => "Go to the messages",
            Self::Normal => "Go to Vim's Normal mode",
            Self::Open => "Open the selected room",
            Self::OpenThread => "Open the selected thread",
            Self::Filter => "Filter the rooms",
            Self::Hints => "Label everything that can be pressed",
        }
    }
}

/// The time the message on screen has left (D420): which message it is of,
/// whether messages are kept, and the wait for its end. Dropping it ends
/// the wait, so a message that was replaced takes nothing with it.
#[derive(Default)]
pub(super) struct MessageClock {
    of: Option<(Serial, bool)>,
    _wait: Option<Task<()>>,
}

/// How an account that syncs reaches its homeserver, and in a sentence.
fn route_words(policy: NetworkPolicy) -> (&'static str, &'static str) {
    match policy {
        NetworkPolicy::Tor | NetworkPolicy::TorExternal => ("Tor", "connected over Tor"),
        NetworkPolicy::Proxy => ("proxy", "connected through a proxy"),
        NetworkPolicy::Direct => ("direct", "connected directly"),
    }
}

/// What the window says of an account that does not sync.
pub(super) fn state_words(state: AccountState) -> &'static str {
    match state {
        AccountState::Syncing => "connected",
        AccountState::Starting => "connecting",
        AccountState::WaitingForTor => "waiting for Tor",
        AccountState::Paused => "paused",
        AccountState::Offline => "offline",
        AccountState::Error => "sync error",
        AccountState::Locked => "locked",
        AccountState::Unsupported => "unsupported server",
        AccountState::SoftLoggedOut => "sign in again",
        AccountState::SignedOut => "signed out",
        AccountState::Stopped => "stopped",
    }
}

impl Workspace {
    /// What the bar says: the last action's text, or else the notice that
    /// waits behind it.
    fn message(&self) -> Option<&StatusLine> {
        self.status.as_ref().or(self.notice.as_ref())
    }

    /// Whether the bar has a message to dismiss.
    pub(super) fn has_message(&self) -> bool {
        self.message().is_some()
    }

    /// Starts, keeps or ends the wait for the end of the message on screen.
    /// Its time (BA-1, BA-2) runs while the window is active, and starts
    /// again when it becomes active: `watch_composers` draws a frame then.
    pub(super) fn time_message(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        let keep = self.status_bar.keep_messages;
        let shown = self.message().filter(|_| window.is_window_active());
        let now = shown.map(|m| (m.serial(), keep));
        let same = match (self.message_clock.of, now) {
            (Some((a, a_kept)), Some((b, b_kept))) => a.is(b) && a_kept == b_kept,
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        let time = shown.and_then(|m| {
            let chars = u32::try_from(m.chars().count()).unwrap_or(u32::MAX);
            message_time(m.kind(), chars, keep)
        });
        let wait = now.zip(time).map(|((serial, _), ms)| {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(ms.into()))
                    .await;
                let _gone = this.update(cx, |this, cx| this.drop_message(serial, cx));
            })
        });
        self.message_clock = MessageClock {
            of: now,
            _wait: wait,
        };
    }

    /// Takes the message put as `serial` out of the bar, if it is there.
    pub(super) fn drop_message(&mut self, serial: Serial, cx: &mut Context<'_, Self>) {
        for held in [&mut self.status, &mut self.notice] {
            if held.as_ref().is_some_and(|m| m.serial().is(serial)) {
                *held = None;
                cx.notify();
                return;
            }
        }
    }

    /// `status_bar::Dismiss`.
    pub(super) fn dismiss_message(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(serial) = self.message().map(StatusLine::serial) {
            self.drop_message(serial, cx);
        }
    }

    /// `status_bar::Toggle`: writes the part's setting to the file of the
    /// window's profile. One that a policy, the command line or the session
    /// holds is left as it is.
    pub(super) fn toggle_status_part(
        &mut self,
        part: Part,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let on = !part.is_on(&self.status_bar);
        if !cx.has_global::<SettingsGlobal>() {
            self.refuse("Refused: settings are not loaded", cx);
            return;
        }
        let settings = &cx.global::<SettingsGlobal>().0;
        if let Some(holder) = held_by(settings, self.window_profile(), part.key()) {
            self.status = Some(format!("Refused: {holder} holds that setting").into());
            cx.notify();
            return;
        }
        let edit = Edit {
            target: Target::Profile(self.window_profile().to_owned()),
            condition: None,
            key: part.key().to_owned(),
            op: EditOp::Set(on.into()),
        };
        let written = cx.update_global::<SettingsGlobal, _>(|g, _| g.0.write(&edit));
        self.status = match written {
            Ok(()) => {
                self.apply_appearance(window, cx);
                // What brings it back is said once, where it was.
                (part == Part::Shown && !on).then(|| {
                    "The status bar is hidden; \"Show the status bar\" in the command palette brings it back"
                        .into()
                })
            }
            Err(e) => Some(StatusLine::failed(format!(
                "The setting was not saved: {e}"
            ))),
        };
        self.data_revision += 1;
        cx.notify();
    }

    /// The keys that lead on from where the keyboard is, as the keymap in
    /// force binds them there. A reply needs a message to answer, and a
    /// thread is opened from a list of them.
    pub(super) fn leads_now(&self, window: &Window, cx: &App) -> Vec<(SharedString, Lead)> {
        let panel = self.layout.focused_panel().raw();
        let handle = window
            .focused(cx)
            .or_else(|| self.focus_handles.get(&panel).cloned());
        let Some(handle) = handle else {
            return Vec::new();
        };
        // `enter` and `escape` are the modes' own keys in a composer.
        let shown = self.vim_shown(window, cx);
        Lead::ALL
            .into_iter()
            .filter(|lead| match lead {
                Lead::Reply | Lead::SelectMessage => {
                    self.active_list(panel).is_none() && self.focused_message().is_some()
                }
                Lead::Select => {
                    self.members_have_boxes(panel) && self.members_selected(panel).is_some()
                }
                Lead::OpenThread => {
                    let focused = self.panel_kind(self.layout.focused_panel());
                    (matches!(focused, PanelKind::ThreadList(..))
                        || self.active_list(panel) == Some(SidebarList::Threads))
                        && self.threads.selected_entry(panel).is_some()
                }
                _ => true,
            })
            .filter_map(|lead| {
                let action = shown.action_of(lead, cx)?;
                let keys = a11y::shortcut(&*action, &handle, window, cx).or_else(|| {
                    // Where `enter` starts a new line (D1193).
                    let sends = accounts::composer::Send { secondary: true };
                    let other = lead == Lead::Send;
                    other.then(|| a11y::shortcut(&sends, &handle, window, cx))?
                });
                Some((keys?, lead))
            })
            .collect()
    }

    /// The bar, or nothing while it is hidden and has nothing to say
    /// (BA-3). How far a message to several rooms is counts as something to
    /// say: the button that stops it is there.
    pub(super) fn render_status_bar(&self, cx: &App) -> Option<AnyElement> {
        // The media viewer lies over the bar and shows the message itself.
        let message = self.message().filter(|_| self.viewer.is_none());
        let broadcast = self.render_broadcast_status();
        if !bar_drawn(
            self.status_bar.shown,
            message.is_some() || broadcast.is_some(),
        ) {
            return None;
        }
        let t = &self.tokens;
        let focused = self.layout.focused_panel();
        let left = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(6.))
            .child(self.status_view(focused))
            .children(self.status_mode())
            .map(|d| match message {
                Some(message) => d.child(self.status_message(message)),
                // The keys have what the place leaves.
                None => d.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(scaled(6.))
                        .child(self.status_place(focused))
                        .children(self.status_keys(cx)),
                ),
            })
            .children(broadcast);
        let right = div()
            .flex_none()
            .h_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(2.))
            .children(notifier::do_not_disturb(cx).then(|| self.status_quiet()))
            .children(self.status_bar.log.then(|| self.status_log()))
            .children(self.status_bar.tasks.then(|| self.render_tasks_button()))
            .child(self.render_inbox_button())
            .children(self.status_bar.accounts.then(|| self.status_accounts()));
        let bar = div()
            .id("status-bar")
            .debug_selector(|| "status-bar".to_owned())
            .role(Role::Group)
            .aria_label("Status bar")
            .menu_of(Subject::StatusBar)
            .flex_none()
            .h(scaled(HEIGHT))
            .px(scaled(6.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .bg(t.through(Place::Bars, t.background))
            .border_t(OUTLINE)
            .border_color(t.divider)
            .text_size(scaled(11.5))
            .text_color(t.text_muted)
            .child(left)
            .child(right);
        Some(bar.into_any_element())
    }

    /// A button of the bar: no frame, and a ground under the pointer.
    pub(super) fn status_button(
        &self,
        id: &str,
        label: impl Into<SharedString>,
        press: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Stateful<gpui::Div> {
        let t = &self.tokens;
        let id = format!("kyubi.status.{id}");
        div()
            .id(SharedString::from(id.clone()))
            .debug_selector({
                let id = id.clone();
                move || id
            })
            .role(Role::Button)
            .aria_label(label.into())
            .pressable(id, press)
            .cursor_pointer()
            .flex_none()
            .h(scaled(BUTTON))
            .px(scaled(5.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(5.))
            .rounded(RADIUS_SMALL)
            .hover(|d| d.bg(t.bar_hover()).text_color(t.text))
    }

    /// The focused view's name. A click opens the panel's menu, where it has
    /// one.
    fn status_view(&self, panel: PanelId) -> AnyElement {
        let t = &self.tokens;
        let name = self.focused_view_title(panel);
        let p = panel.raw();
        let chip = |d: Stateful<gpui::Div>| {
            d.flex_none()
                .px(scaled(7.))
                .py(spaced(1.))
                .rounded(RADIUS_SMALL)
                .bg(t.accent)
                .shows(Token::Accent)
                .text_color(t.on_accent)
                .font_family(fonts::code())
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(scaled(10.5))
                .child(name)
        };
        if self.panel_kind(panel) == PanelKind::View(ViewKind::Start) {
            return chip(div().id("kyubi.status.view")).into_any_element();
        }
        let open = move |at: Option<At>| OpenMenu {
            on: Some(Subject::Panel { panel: p }),
            at,
        };
        let button = div()
            .id("kyubi.status.view")
            .debug_selector(|| "kyubi.status.view".to_owned())
            .role(Role::Button)
            .aria_label(format!("{name}: what this panel can do"))
            .pressable("kyubi.status.view", move |event, window, cx| {
                window.dispatch_action(Box::new(open(Some(at_click(event)))), cx);
            })
            .key_tipped(self.badge_tip(
                Words::say("What this panel can do"),
                None,
                Box::new(OpenMenu::default()),
            ))
            .cursor_pointer();
        chip(button).into_any_element()
    }

    /// The mode of the field that has the keyboard, with Vim's keys, and the
    /// keys of a command that is not complete, or a count.
    fn status_mode(&self) -> Option<AnyElement> {
        let shown = self.frame_keys.vim();
        let mode = shown.mode_words();
        if mode.is_none() && shown.keys.is_empty() {
            return None;
        }
        let keys = (!shown.keys.is_empty()).then(|| self.key_cap(&shown.keys));
        Some(
            div()
                .debug_selector(|| "kyubi.status.mode".to_owned())
                .flex_none()
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(5.))
                .text_color(self.tokens.text)
                .children(mode)
                .children(keys)
                .into_any_element(),
        )
    }

    /// The room of the focused panel and the account that acts there, or
    /// the panel's name where that says more than its view's. A click shows
    /// a room in the room list.
    fn status_place(&self, panel: PanelId) -> AnyElement {
        let t = &self.tokens;
        let model = self.panel_account(panel).and_then(|a| self.accounts.get(a));
        let room = self.panel_room(panel).and_then(|(account, room)| {
            let name = self.accounts.get(account)?.room_name(room);
            Some(crate::emoji::text(name).into_any_element())
        });
        let is_room = room.is_some();
        let title = self.title_for(Reader::Eye, panel);
        let named = room.or_else(|| {
            let says_more = model.is_none() && title != self.focused_view_title(panel);
            says_more.then(|| crate::emoji::text(title.clone()).into_any_element())
        });
        let account = model.map(|m| {
            let name = m.drawn_name().to_owned();
            div()
                .flex_shrink(1.)
                .min_w_0()
                .truncate()
                .text_size(scaled(11.))
                // GPUI finds where to cut a text by the widths of the
                // element's own face, not of the text's runs.
                .when(m.drawn_id().is_some(), |d| d.font_family(fonts::code()))
                .child(id_text(name, m.drawn_id().as_slice()))
        });
        let place = div()
            .id("status-line")
            .role(Role::Status)
            .aria_label(self.title_for(Reader::Tree, panel))
            .accessibility_id("kyubi.status")
            .min_w_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .children(named.map(|name| {
                // Cut only once the account beside it has no room left.
                div()
                    .flex_none()
                    .max_w_full()
                    .truncate()
                    .text_color(t.text)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name)
            }))
            .children(account);
        if !is_room {
            return place.flex_none().max_w_full().into_any_element();
        }
        let action = || Box::new(nav_actions::RevealFocused);
        self.status_button(
            "place",
            "Show in the room list",
            a11y::click_handler(None, action()),
        )
        .key_tipped(self.badge_tip(Words::say("Show in the room list"), None, action()))
        .max_w_full()
        .child(place)
        .into_any_element()
    }

    /// The bar's message for the media viewer, which covers the bar.
    pub(super) fn viewer_message(&self) -> Option<AnyElement> {
        self.message().map(|message| self.status_message(message))
    }

    /// What the last action said. A click dismisses it; one too long for
    /// the bar is whole in its tooltip.
    fn status_message(&self, message: &StatusLine) -> AnyElement {
        let t = &self.tokens;
        let again = self.offers_ask_again(message).then(|| {
            let action = Box::new(super::link_opener::actions::AskAgain);
            self.status_button(
                "ask_again",
                "Ask again which browser opens links here",
                a11y::click_handler(None, action),
            )
            .border(OUTLINE)
            .border_color(t.border)
            .text_color(t.text)
            .child("Ask again")
        });
        let said = self.status_said(message);
        if again.is_none() {
            return said;
        }
        div()
            .min_w_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(6.))
            .child(said)
            .children(again)
            .into_any_element()
    }

    /// [`Self::status_message`] without what it offers.
    fn status_said(&self, message: &StatusLine) -> AnyElement {
        let t = &self.tokens;
        let (mark, colour) = match message.kind() {
            TextKind::Said => (None, t.text),
            TextKind::Refused => (Some(Icon::Warning), t.warning),
            TextKind::Failed => (Some(Icon::Warning), t.danger),
        };
        let text = message.drawn();
        self.status_button(
            "dismiss",
            "Dismiss the message",
            a11y::click_handler(None, Box::new(actions::Dismiss)),
        )
        .tooltip(self.id_tip(format!("{text}\nClick to dismiss"), &[]))
        .flex_shrink(1.)
        .min_w_0()
        .children(mark.map(|mark| icon(mark, 13.).text_color(colour)))
        .child(
            div()
                .id("status-line")
                .role(Role::Status)
                .aria_label(message.text())
                .accessibility_id("kyubi.status")
                .min_w_0()
                .truncate()
                .text_color(t.text)
                .child(crate::emoji::text(text)),
        )
        .child(icon(Icon::Close, 9.).text_color(t.text_muted))
        .into_any_element()
    }

    /// The keys that lead on. Those that find no room wrap to a line below
    /// the bar's, which is not seen, so none is cut in half.
    fn status_keys(&self, cx: &App) -> Option<AnyElement> {
        let hints = self.frame_keys.hints();
        if !self.status_bar.keys || hints.is_empty() {
            return None;
        }
        let keys = hints.iter().take(MOST_KEYS).filter_map(|(keys, lead)| {
            let action = lead.action(cx)?;
            Some(
                self.status_button(
                    &format!("key.{}", lead.word()),
                    lead.says(),
                    a11y::click_handler(None, action),
                )
                .aria_keyshortcuts(keys.clone())
                .tooltip(self.id_tip(lead.says(), &[]))
                .child(self.key_cap(keys))
                .child(lead.word()),
            )
        });
        Some(
            div()
                .flex_1()
                .min_w_0()
                .h(scaled(BUTTON))
                .overflow_hidden()
                .flex()
                .flex_row()
                .flex_wrap()
                // Keeps the second line's caps below the edge.
                .gap_y(scaled(6.))
                // Fills the bar's line, so that the first key can wrap too.
                .child(div().h(scaled(BUTTON)))
                .children(keys)
                .into_any_element(),
        )
    }

    /// That "do not disturb" is on. A click ends it.
    fn status_quiet(&self) -> AnyElement {
        let action = || Box::new(crate::notify::actions::DoNotDisturb::default());
        let says = "Do not disturb is on; turn it off";
        self.status_button("quiet", says, a11y::click_handler(None, action()))
            .key_tipped(self.badge_tip(Words::say(says), None, action()))
            .child(icon(Icon::BellOff, 13.).text_color(self.tokens.text_muted))
            .child("Do not disturb")
            .into_any_element()
    }

    /// The number beside the log's icon (D814): as quiet as the tasks'
    /// with warnings alone, and in the danger colour behind an exclamation
    /// mark with an error among them.
    fn log_pill(&self, badge: LogBadge) -> gpui::Div {
        let t = &self.tokens;
        if badge.loud {
            pill(
                format!("!{}", count_text(badge.count)),
                t.danger,
                t.background,
            )
        } else {
            self.count_pill(badge.count)
        }
    }

    /// The log's button. A click shows the log, or puts it away.
    fn status_log(&self) -> AnyElement {
        let ways = Ways {
            open: Box::new(workspace_actions::OpenLog),
            toggle: Box::new(workspace_actions::ToggleLog),
        };
        let t = &self.tokens;
        let badge = self.log_badge();
        let says = log_words(badge);
        let ink = if badge.is_some() {
            t.text
        } else {
            t.text_muted
        };
        self.status_view_button("log", says.clone(), says, ViewKind::Log, ways)
            .child(icon(Icon::Log, 13.).text_color(ink))
            .children(badge.map(|badge| self.log_pill(badge)))
            .into_any_element()
    }

    /// A button that shows `view` and puts it away again (D436), on a
    /// ground of its own while a press would put it away. Its tooltip has
    /// the key of either action that does what a press does now.
    pub(super) fn status_view_button(
        &self,
        id: &str,
        label: impl Into<SharedString>,
        tip: impl Into<SharedString>,
        view: ViewKind,
        ways: Ways,
    ) -> Stateful<gpui::Div> {
        let shown = self.press_on(view) != ViewPress::Open;
        let Ways { open, toggle } = ways;
        let press = a11y::click_handler(None, toggle.boxed_clone());
        let tip = self.badge_tip_for(Words::say(tip), None, move |_| {
            let open = (!shown).then(|| open.boxed_clone());
            [toggle.boxed_clone()].into_iter().chain(open).collect()
        });
        self.status_button(id, label, press)
            .aria_toggled(shown.into())
            .when(shown, |d| d.bg(self.tokens.selection))
            .key_tipped(tip)
    }

    /// What a press on `view`'s button does now: the core's answer (BA-10,
    /// BA-11) for where the layout has the panel that "open" would focus, at
    /// the window's size in the last frame.
    fn press_on(&self, view: ViewKind) -> ViewPress {
        view_press(self.layout.find(view.key()).and_then(|panel| {
            let region = self.layout.region_of(self.layout.group_of(panel)?)?;
            let (em, lines) = self.window_units;
            let docks = self.layout.dock_extents(em, lines);
            Some(ViewPlace {
                region,
                visibility: self.layout.dock_visibility(region),
                on_screen: self.on_screen(panel),
                overlay: match region {
                    Region::Centre => false,
                    Region::Left => docks.left.overlay,
                    Region::Right => docks.right.overlay,
                    Region::Bottom => docks.bottom.overlay,
                },
            })
        }))
    }

    /// Whether a press on `view`'s button would put the view away.
    pub(super) fn goes_away(&self, view: ViewKind) -> bool {
        self.press_on(view) != ViewPress::Open
    }

    /// `notifications::ToggleInbox`, `workspace::ToggleLog` and
    /// `tasks::Toggle`: shows `view`, or puts its dock away while it is on screen there.
    pub(super) fn toggle_view(
        &mut self,
        view: ViewKind,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match self.press_on(view) {
            ViewPress::Open => self.open_in_bottom_dock(view, window, cx),
            ViewPress::Hide(dock) => self.edit(window, cx, |l| {
                l.set_dock_visibility(dock, Visibility::Hidden)
            }),
            // Goes to the centre from wherever the focus is, where a toggle
            // could enter a dock.
            ViewPress::Leave => self.edit(window, cx, |l| l.focus_dock(Region::Centre)),
        }
    }

    /// The accounts the core draws (BA-6 to BA-8), and a count of the rest.
    fn status_accounts(&self) -> AnyElement {
        let live = self.live_accounts();
        let of = |f: fn(&accounts::AccountModel) -> AccountState| -> Vec<AccountState> {
            live.iter()
                .filter_map(|i| self.accounts.get(*i).map(f))
                .collect()
        };
        let drawn = drawn_accounts(&of(|a| a.state));
        let routes: Vec<NetworkPolicy> = live
            .iter()
            .filter_map(|i| self.accounts.get(*i).map(|a| a.policy))
            .collect();
        let routes = routes_said(&routes);
        let marks = drawn
            .places
            .iter()
            .filter_map(|place| self.status_account(*live.get(*place)?, routes));
        let more = (drawn.more > 0).then(|| {
            let action = || Box::new(workspace_actions::OpenAccountManager);
            let says = format!("{} more accounts", drawn.more);
            self.status_button("more", says.clone(), a11y::click_handler(None, action()))
                .key_tipped(self.badge_tip(Words::say(says), None, action()))
                .child(format!("+{}", drawn.more))
        });
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(1.))
            .children(marks)
            .children(more)
            .into_any_element()
    }

    /// Account `i`: its avatar, and in words what its state (BA-4) or its
    /// route (BA-5) has to say.
    fn status_account(&self, i: usize, routes: bool) -> Option<AnyElement> {
        let t = &self.tokens;
        let model = self.accounts.get(i)?;
        let tone = state_tone(model.state);
        let (route, connected) = route_words(model.policy);
        let (word, sentence) = match tone {
            Tone::Fine => (routes.then_some(route), connected),
            Tone::Waiting | Tone::Trouble => {
                let words = state_words(model.state);
                (Some(words), words)
            }
        };
        let account = i + 1;
        let subject = Subject::Account { account };
        let menu = subject.clone();
        let tip = format!("{}: {sentence}", model.drawn_name());
        let button = self
            .status_button(
                &format!("account.{account}"),
                format!("{}: {sentence}", model.name(Reader::Tree)),
                move |event, window, cx| {
                    let open = OpenMenu {
                        on: Some(menu.clone()),
                        at: Some(at_click(event)),
                    };
                    window.dispatch_action(Box::new(open), cx);
                },
            )
            .menu_of(subject)
            .tooltip(self.id_tip(tip, model.drawn_id().as_slice()))
            .child(
                self.account_face(i, 14.)
                    .debug_selector(|| format!("status-{i}-avatar")),
            )
            .children(word.map(|word| {
                div()
                    .debug_selector(|| format!("status-{i}-word"))
                    .when(tone == Tone::Trouble, |d| d.text_color(t.warning))
                    .child(word)
            }));
        Some(button.into_any_element())
    }

    /// The name of the view that has the keys, for the bar: of the list at
    /// a room's side while it holds them.
    pub(super) fn focused_view_title(&self, panel: PanelId) -> &'static str {
        match self.active_list(panel.raw()) {
            Some(SidebarList::Members) => return "Members",
            Some(SidebarList::Threads) => return "Threads",
            None => {}
        }
        match self.panel_kind(panel) {
            PanelKind::View(kind) => kind.title(),
            PanelKind::Timeline(..) => "Timeline",
            PanelKind::Settings(_) => "Settings",
            PanelKind::SpaceBrowser(_) => "Space",
            PanelKind::Thread(..) => "Thread",
            PanelKind::ThreadList(..) => "Threads",
            PanelKind::Event(..) => "Message",
            PanelKind::Members(..) => "Members",
            PanelKind::Manage(..) => "Manage",
            PanelKind::Several(..) => "Several rooms",
            PanelKind::Search(..) => "Search",
            PanelKind::RoomInfo(..) => "Room info",
            PanelKind::Person(..) => "Profile",
            PanelKind::Verification(_) => "Verification",
            PanelKind::Source(..) => "Source",
            PanelKind::Kept(_) => "Unavailable",
        }
    }
}

/// Where a click was, for the menu it opens; a hint's is its button.
pub(super) fn at_click(event: &gpui::ClickEvent) -> At {
    let at = event.position();
    At {
        x: at.x.into(),
        y: at.y.into(),
    }
}
