// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The bell on a reply, which says whether the reply notifies the person it
//! answers, and the cross that ends the reply
//! ([D695](../../../../docs/architecture.md#decision-records)).
//!
//! The choice is part of the draft (`drafts.rs`), so every panel that shows
//! the draft has it, and it is stored and sent with it. What the bell shows
//! is the core's answer (`kyubi_core::replied::reply_bell`, RP-13), which the
//! account asks for again when it adds the mention.

use gpui::{
    Action, AnyElement, Context, FocusHandle, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    div,
};
use kyubi_core::layout::PanelId;
use kyubi_core::replied::{ReplyBell, reply_bell};
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::account::rows::RoomKey;

use super::Workspace;
use super::badges::Badged as _;
use super::key_tip::Words;
use super::messages_at::MessagesAt;
use super::quotes::Whose;
use super::send_as::PendingSend;
use super::timeline_view::click_all;
use crate::a11y::Pressable as _;
use crate::accounts::{self, Reader, composer};
use crate::assets::{Icon, icon};
use crate::theme::{RADIUS_CONTROL, scaled};

/// The setting that says how the bell of a new reply stands.
pub(crate) const NOTIFY_ON_REPLY: &str = "writing.composer.notify_on_reply";

/// What the status line says of a bell or a reply that is not there.
pub(super) const NO_REPLY: &str = "Refused: you are not replying to a message";

/// The same, of a reply that a question about sending holds as it is.
const ON_ITS_WAY: &str = "Refused: this reply is already being sent";

/// What a snapshot calls the bell; nothing where none is shown.
pub(super) const fn bell_name(bell: ReplyBell) -> Option<&'static str> {
    match bell {
        ReplyBell::Hidden => None,
        ReplyBell::Notifies => Some("notifies"),
        ReplyBell::Silent => Some("silent"),
    }
}

/// What the bell's tooltip says of the person the reply answers.
fn bell_words(bell: ReplyBell, whose: &Whose, reader: Reader) -> String {
    let who = whose.person(reader);
    match bell {
        ReplyBell::Notifies => format!("{who} will be notified of this reply"),
        // Their own settings may, as in a chat of two.
        ReplyBell::Silent | ReplyBell::Hidden => {
            format!("{who} won't be notified, unless every message here notifies them")
        }
    }
}

impl Workspace {
    /// How the bell of a new reply in `room` of `account` stands.
    pub(super) fn new_reply_notifies(&self, account: usize, room: RoomKey) -> bool {
        let read = self
            .features
            .room_value(account, room, LookupFor::Room, NOTIFY_ON_REPLY);
        // One that is not read yet is the default, which the bell shows.
        read.and_then(serde_json::Value::as_bool).unwrap_or(true)
    }

    /// The bell of the reply that the draft of `at` is.
    pub(super) fn bell_at(&self, at: MessagesAt) -> ReplyBell {
        if at.thread.is_some() || self.is_editing(at.panel.raw()) {
            return ReplyBell::Hidden;
        }
        let ui = self.timeline_ui.get(&at.panel.raw());
        let loaded = ui.and_then(|ui| ui.reply_to).map(|reply| reply.notify);
        self.waiting_notify(at)
            .or(loaded)
            .map_or(ReplyBell::Hidden, |notify| {
                reply_bell(self.answered_own(at), notify)
            })
    }

    /// Whether the message that the draft of `at` answers is the account's
    /// own; `None` where that is not known.
    fn answered_own(&self, at: MessagesAt) -> Option<bool> {
        if self.drafts.reply_waits(at) {
            return self.drafts.waiting_quote(at)?.own;
        }
        let reply = self.timeline_ui.get(&at.panel.raw())?.reply_to?;
        self.row_of(at, reply.row).map(|row| row.own)
    }

    /// Whether the reply of `at`'s draft was handed over: it is on its way,
    /// or a question about it waits. It goes as it was then, so nothing about
    /// it is changed meanwhile.
    pub(super) fn reply_is_out(&self, at: MessagesAt) -> bool {
        let ui = self.timeline_ui.get(&at.panel.raw());
        let asks = ui.and_then(|ui| ui.send_confirm.as_ref());
        asks.is_some_and(PendingSend::replies)
            || self.sending_at(at)
            || self.asks_elsewhere(at).is_some()
    }

    /// Whether the draft of `at` answers a message. While a message is
    /// edited there, the draft and its reply are held aside.
    pub(super) fn replies_at(&self, at: MessagesAt) -> bool {
        if self.is_editing(at.panel.raw()) {
            return false;
        }
        let ui = self.timeline_ui.get(&at.panel.raw());
        ui.is_some_and(|ui| ui.reply_to.is_some()) || self.drafts.reply_waits(at)
    }

    /// `composer::ToggleReplyBell`: whether the reply written in `panel`
    /// notifies the person it answers.
    pub(super) fn toggle_reply_bell(&mut self, panel: PanelId, cx: &mut Context<'_, Self>) {
        let at = self.messages_at(panel).filter(|at| at.thread.is_none());
        let Some(at) = at.filter(|at| self.replies_at(*at)) else {
            return self.refuse(NO_REPLY, cx);
        };
        if self.bell_at(at) == ReplyBell::Hidden {
            let why = if self.answered_own(at) == Some(true) {
                "Refused: a reply to your own message notifies nobody"
            } else {
                "Refused: whose message you are replying to is not known"
            };
            return self.refuse(why, cx);
        }
        if self.reply_is_out(at) {
            return self.refuse(ON_ITS_WAY, cx);
        }
        self.status = None;
        self.turn_bell(at, cx);
    }

    /// Has the draft of `panel` answer no message any more, and keeps its
    /// text. Whether it answered one.
    pub(super) fn cancel_reply(&mut self, panel: PanelId, cx: &mut Context<'_, Self>) -> bool {
        let Some(at) = self.messages_at(panel).filter(|at| self.replies_at(*at)) else {
            return false;
        };
        if let Some(ui) = self.timeline_ui.get_mut(&panel.raw()) {
            ui.reply_to = None;
        }
        self.drop_waiting_reply(at, cx);
        self.data_revision += 1;
        cx.notify();
        true
    }

    /// `composer::CancelReply`.
    pub(super) fn end_reply(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let at = self.messages_at(panel).filter(|at| self.replies_at(*at));
        if at.is_some_and(|at| self.reply_is_out(at)) {
            self.refuse(ON_ITS_WAY, cx);
        } else if self.cancel_reply(panel, cx) {
            self.focus_composer_of(panel.raw(), window, cx);
        } else {
            self.refuse(NO_REPLY, cx);
        }
    }

    /// `line`, which says whom the draft of `at` answers, with the bell and
    /// the cross at its end. `places` are where their keys are looked for.
    pub(super) fn reply_bar(
        &self,
        at: MessagesAt,
        line: AnyElement,
        places: &[FocusHandle],
    ) -> AnyElement {
        let t = &self.tokens;
        let p = at.panel.raw();
        let button = |name: &str, which, label: String, words, action: Box<dyn Action>, colour| {
            let named = action.boxed_clone();
            let tip = self.badge_tip_in(words, places.to_vec(), move |_| vec![named.boxed_clone()]);
            let id = format!("kyubi.panel.timeline.{p}.reply.{name}");
            let then: Vec<Box<dyn Action>> = vec![Box::new(accounts::FocusComposer), action];
            div()
                .id(SharedString::from(id.clone()))
                .debug_selector(|| format!("reply-{name}-{p}"))
                .role(Role::Button)
                .aria_label(label)
                .key_tipped(tip)
                .pressable(id, click_all(p, then))
                .cursor_pointer()
                .flex_none()
                .size(scaled(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(RADIUS_CONTROL)
                .hover(|d| d.bg(t.hover))
                .child(icon(which, 14.).text_color(colour))
        };
        let bell = self.bell_at(at);
        let drawn = (bell != ReplyBell::Hidden).then(|| {
            let whose = self.answered_said(at).unwrap_or_default();
            let on = bell == ReplyBell::Notifies;
            let (which, colour) = if on {
                (Icon::Bell, t.text)
            } else {
                (Icon::BellOff, t.text_muted)
            };
            let words = bell_words(bell, &whose, Reader::Eye);
            button(
                "bell",
                which,
                format!("Notify {}", whose.person(Reader::Tree)),
                Words::naming(&words, whose.id().as_slice()),
                Box::new(composer::ToggleReplyBell),
                colour,
            )
            .aria_toggled(on.into())
        });
        let cross = button(
            "cancel",
            Icon::Close,
            "Cancel the reply".to_owned(),
            Words::say("Cancel the reply"),
            Box::new(composer::CancelReply),
            t.text_muted,
        );
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(4.))
            .child(div().flex_1().min_w_0().child(line))
            .children(drawn)
            .child(cross)
            .into_any_element()
    }
}
