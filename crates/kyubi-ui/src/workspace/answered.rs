// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The message that a composer's draft answers, over the composer
//! ([D1251](../../../../docs/architecture.md#decision-records)): whom the
//! reply goes to, and below it the message on one line, as a quote shows it
//! (D696). A press leads to the message.
//!
//! A message that the timeline has loaded is read from its row, which has
//! its edits and its deletion. Its HTML is parsed off the window's thread,
//! once for each state of the row. One that is not loaded is the account's
//! to find (D692), and `quotes.rs` has it.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, Context, FontWeight, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Task,
    Window, div,
};
use kyubi_core::layout::PanelId;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::links::LinkCommand;
use kyubi_matrix::account::rows::{QuoteShown, ReplyPreview, TimelineRow};
use kyubi_matrix::account::unread::place_reply;
use kyubi_settings::theme::Token;

use super::Workspace;
use super::id_draw;
use super::messages_at::MessagesAt;
use super::page_turns::AskedBy;
use super::pointing::Shows as _;
use super::quotes::{actions, sender_said, words};
use super::reading::GONE;
use super::reply_bell::NO_REPLY;
use super::timeline_view::click_all;
use crate::a11y::Pressable as _;
use crate::accounts::{self, composer};
use crate::theme::scaled;

/// What a screen reader calls the lines that lead to the message.
const TO_ANSWERED: &str = "Go to the message you are replying to";

/// The height of each of the two lines, in design pixels.
const LINE: f32 = 17.;

/// The loaded message that the draft of a panel answers.
pub(super) struct Answered {
    /// The row it was read from.
    of: TimelineRow,
    /// What a quote of it shows, or showed before the row last changed;
    /// `None` until it is read for the first time.
    preview: Option<ReplyPreview>,
    /// Reads it, while its HTML is parsed.
    _reads: Option<Task<()>>,
}

impl Workspace {
    /// Has what the composer of `at` says of a loaded message follow its
    /// row.
    pub(super) fn read_answered(&mut self, at: MessagesAt, cx: &mut Context<'_, Self>) {
        let p = at.panel.raw();
        let reply = self.timeline_ui.get(&p).and_then(|ui| ui.reply_to);
        let Some(row) = reply.and_then(|reply| self.row_of(at, reply.row)) else {
            self.quotes.answered.remove(&p);
            return;
        };
        let held = self.quotes.answered.get(&p);
        if held.is_some_and(|held| held.of == *row) {
            return;
        }
        let of = row.clone();
        let held = self.quotes.answered.remove(&p);
        let (preview, reads) = if of.rich_html().is_none() {
            (Some(ReplyPreview::of_row(&of)), None)
        } else {
            let row = of.clone();
            let read = cx.background_spawn(async move {
                let preview = ReplyPreview::of_row(&row);
                (row, preview)
            });
            let reads = cx.spawn(async move |this, cx| {
                let (row, preview) = read.await;
                let _gone = this.update(cx, |this, cx| {
                    let held = this.quotes.answered.get_mut(&p);
                    if let Some(held) = held.filter(|held| held.of == row) {
                        held.preview = Some(preview);
                        cx.notify();
                    }
                });
            });
            let before = held.filter(|held| held.of.key == of.key);
            (before.and_then(|held| held.preview), Some(reads))
        };
        let answered = Answered {
            of,
            preview,
            _reads: reads,
        };
        self.quotes.answered.insert(p, answered);
    }

    /// What is known of the message that the draft of `at` answers, as a
    /// quote shows it, and whether its words are read: those of a loaded
    /// one may still be.
    fn answered_preview(&self, at: MessagesAt) -> (ReplyPreview, bool) {
        if self.drafts.reply_waits(at) {
            let quote = self.drafts.waiting_quote(at);
            let preview = quote.map_or_else(ReplyPreview::default, |q| (*q.preview).clone());
            return (preview, true);
        }
        match self.quotes.answered.get(&at.panel.raw()) {
            None => (ReplyPreview::default(), true),
            Some(Answered {
                preview: Some(preview),
                ..
            }) => (preview.clone(), true),
            Some(held) => (ReplyPreview::unread(&held.of), false),
        }
    }

    /// Whether the draft of `at` answers a message that this account can go
    /// to.
    pub(super) fn leads_to_answered(&self, at: MessagesAt) -> bool {
        self.replies_at(at) && self.answered_preview(at).0.shown != QuoteShown::Refused
    }

    /// The lines over the composer of `at` while its draft answers a
    /// message (D1251, D692).
    pub(super) fn render_answered(&self, at: MessagesAt) -> Option<AnyElement> {
        // An edit holds the draft aside, with what it answers.
        if !self.replies_at(at) {
            return None;
        }
        let t = &self.tokens;
        let p = at.panel.raw();
        let (reply, read) = self.answered_preview(at);
        // Only the drawn text carries a user ID (D92), as the core escapes
        // it (D124).
        let who = sender_said(&reply);
        let whom = who.as_deref().unwrap_or("a message");
        let label = if read {
            format!("Replying to {whom}: {}", words(&reply))
        } else {
            format!("Replying to {whom}")
        };
        let name = if who.is_some() {
            let by_id = reply.named_by_id.then_some(0..reply.sender_name.len());
            let name = id_draw::draw_ids(&reply.sender_name, by_id.as_slice());
            div()
                .flex_initial()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.text)
                .child(id_draw::styled(name, &[]))
        } else {
            div().flex_none().child("a message")
        };
        let id = format!("kyubi.panel.timeline.{p}.reply");
        let pointed = SharedString::from(format!("reply-{p}-pointed"));
        let line = || {
            div()
                .flex()
                .flex_row()
                .items_center()
                .h(scaled(LINE))
                .line_height(scaled(LINE))
                .gap(scaled(4.))
        };
        let to = line()
            .child(div().flex_none().child("Replying to"))
            .child(name);
        let said = line()
            .debug_selector(|| format!("composer-{p}-reply-words"))
            .children(self.pool_mark(&reply, format!("reply-{p}-keys"), &id))
            .when(read, |d| {
                d.child(
                    self.draw_said(at.account, at.room, &reply)
                        .flex_initial()
                        .min_w_0()
                        .group_hover(pointed.clone(), |d| d.text_color(t.text)),
                )
            });
        // Not to one that this account can't see.
        let leads = reply.shown != QuoteShown::Refused;
        let lines = div().min_w_0().flex_initial().flex().flex_col();
        let lines = if leads {
            let goes = format!("{id}.message");
            let then: Vec<Box<dyn gpui::Action>> = vec![
                Box::new(accounts::FocusComposer),
                Box::new(composer::GoToReplied),
            ];
            lines
                .id(SharedString::from(goes.clone()))
                .debug_selector(|| format!("composer-{p}-reply-message"))
                .role(Role::Link)
                .aria_label(TO_ANSWERED)
                .cursor_pointer()
                .pressable(goes, click_all(p, then))
                .child(to)
                .child(said)
                .into_any_element()
        } else {
            lines.child(to).child(said).into_any_element()
        };
        let failed = reply.shown == QuoteShown::Failed;
        Some(
            div()
                .id(SharedString::from(format!("reply-{p}")))
                .role(Role::Status)
                .aria_label(label)
                .accessibility_id(id.clone())
                .debug_selector(|| format!("composer-{p}-reply"))
                .group(pointed)
                .relative()
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(7.))
                .pl(scaled(8.))
                .border_l_2()
                .border_color(t.link)
                .shows(Token::Link)
                .text_size(scaled(12.))
                .text_color(t.text_muted)
                .child(lines)
                .when(failed, |d| {
                    let again = actions::LoadReplied {
                        panel: Some(p),
                        row: None,
                        draft: true,
                    };
                    d.child(self.try_again(p, format!("{id}.retry"), again))
                })
                .children(
                    reply
                        .quoted
                        .map(|quoted| self.quotes.noted(at.account, quoted)),
                )
                .into_any_element(),
        )
    }

    /// `composer::GoToReplied`: goes to the message that the draft of
    /// `panel` answers. The keyboard stays in the composer, unless the
    /// message opens in an event panel (D68).
    pub(super) fn go_to_answered(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let at = self.messages_at(panel).filter(|at| at.thread.is_none());
        let Some(at) = at.filter(|at| self.replies_at(*at)) else {
            return self.refuse(NO_REPLY, cx);
        };
        let ui = self.timeline_ui.get(&panel.raw());
        if let Some(reply) = ui.and_then(|ui| ui.reply_to) {
            self.status = None;
            if !self.jump_to_row(panel, reply.row, None, AskedBy::Press, cx) {
                self.status = Some(GONE.into());
            }
            return cx.notify();
        }
        let Some(row) = self.drafts.waiting_quote(at).map(|quote| quote.row) else {
            return self.refuse("Refused: the message is still loading", cx);
        };
        let (done, answer) = place_reply();
        let asked = Command::Links(LinkCommand::Answered {
            room: at.room,
            row,
            done,
        });
        let place = (at.account, at.room);
        self.go_where(panel, place, Some(row), (asked, answer), window, cx);
    }
}
