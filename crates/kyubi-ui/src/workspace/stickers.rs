// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sending a sticker from the picker
//! ([D512](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Custom emoji and stickers](../../../../docs/ui-and-keyboard.md#custom-emoji-and-stickers)).
//!
//! A sticker goes out as soon as it is taken, through the checks of any
//! message: the actor asks the core's `send_check` and refuses it in a room
//! that is read-only. It answers what the draft would answer and leaves the
//! draft's text alone. While it is on its way the draft waits, since both
//! would answer the same message.

use gpui::{Context, Window};
use kyubi_core::layout::PanelId;
use kyubi_matrix::account::actor::{Command, SendError, StickerSend};
use kyubi_matrix::account::image_packs::PackImage;
use kyubi_matrix::account::rows::RowKey;
use kyubi_matrix::account::send_as::{SendAs, Target};

use super::Workspace;
use super::drafts::ReplyTo;
use super::emoji_picker::For;
use super::messages_at::MessagesAt;
use super::send_as::{PANEL_GONE, PendingSend, SEND_WAITS};
use super::staged::InPlace as _;
use super::status::StatusLine;

/// A sticker to send from a panel.
#[derive(Clone, Debug)]
pub(super) struct Sticker {
    /// The panel's messages.
    at: MessagesAt,
    image: Box<PackImage>,
    /// What it answers, in a room's timeline.
    reply: Option<ReplyTo>,
    /// Whether the user confirmed answering the root of its thread, which
    /// another account's keys decrypted.
    root_confirmed: bool,
}

impl Sticker {
    /// `image` as the messages of `at` get it, answering nothing.
    #[cfg(test)]
    pub(super) fn to(at: MessagesAt, image: PackImage) -> Self {
        Self {
            at,
            image: Box::new(image),
            reply: None,
            root_confirmed: false,
        }
    }

    /// Has it wait in panel `now`, which a loaded layout carried its panel
    /// into.
    pub(super) const fn move_to(&mut self, now: PanelId) {
        self.at.panel = now;
    }

    /// The row it answers, to change where the room's rows get other keys.
    pub(super) const fn answers(&mut self) -> Option<&mut RowKey> {
        match &mut self.reply {
            Some((row, ..)) => Some(row),
            None => None,
        }
    }

    /// The sticker with the user's confirmation of answering its thread.
    pub(super) const fn confirmed_root(mut self) -> Self {
        self.root_confirmed = true;
        self
    }
}

impl Workspace {
    /// `composer::PickSticker`: opens the picker with the stickers for the
    /// focused panel's room.
    pub(super) fn pick_sticker(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.pick_emoji(window, cx);
        if let Some(picker) = &self.emoji_picker {
            picker.show_stickers(window, cx);
        }
    }

    /// Sends `image` where the picker was open for it.
    pub(super) fn sticker_taken(
        &mut self,
        at: MessagesAt,
        image: PackImage,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.refuse_read_only(at.panel, cx) {
            return;
        }
        if self.is_editing(at.panel.raw()) {
            return self.refuse("Refused: end the edit before you send a sticker", cx);
        }
        if self.sending_at(at) {
            return self.refuse("Refused: the last message is still being sent", cx);
        }
        // Sent now, it might not answer the message the draft was written to.
        let reply = match self.answered_by_draft(at) {
            Ok(reply) => reply,
            Err(why) => return self.refuse(why, cx),
        };
        let sticker = Sticker {
            at,
            image: Box::new(image),
            reply: reply.filter(|_| at.thread.is_none()),
            root_confirmed: at
                .thread
                .is_some_and(|thread| self.threads.root_confirmed(at.account, at.room, thread)),
        };
        self.send_sticker(sticker, false, window, cx);
    }

    /// Sends `sticker` as the account of its panel; with `confirmed`,
    /// carrying the user's confirmation for that account.
    pub(super) fn send_sticker(
        &mut self,
        sticker: Sticker,
        confirmed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let at = sticker.at;
        let Some(model) = self.accounts.get(at.account) else {
            return;
        };
        let acct = model.acct;
        let here = Target {
            acct,
            room: at.room,
        };
        let (answers, pooled, target) = match sticker.reply {
            Some((row, pooled, target)) => (Some(row), pooled, target),
            None => (None, sticker.root_confirmed, here),
        };
        let (done, answer) = kyubi_matrix::account::actor::send_reply();
        let command = Command::SendSticker(StickerSend {
            send_as: SendAs {
                acct,
                confirmed_for: confirmed.then_some(acct),
            },
            room: at.room,
            target,
            thread: at.thread,
            answers,
            image: sticker.image.clone(),
            confirmed: pooled,
            done,
        });
        if model.handle.command(command).is_err() {
            return self.refuse("Refused: the account is not connected", cx);
        }
        // Sending from a preview keeps it (D99).
        self.keep_preview(at.panel.raw(), cx);
        self.drafts
            .begin_send(at.account, at.place(), sticker.reply);
        self.watch_send(at.account, at.place(), cx);
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await.unwrap_or(Err(SendError::Gone));
            let _updated = this.in_place(cx, |this, window, cx| {
                this.sticker_answered(sticker, confirmed, outcome, window, cx);
            });
        })
        .detach();
    }

    /// Carries out the actor's answer to a sticker: what it answered is
    /// answered, or it waits for what the user has to confirm.
    fn sticker_answered(
        &mut self,
        sticker: Sticker,
        send_confirmed: bool,
        outcome: Result<(), SendError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let at = sticker.at;
        let answered = self.drafts.end_send(at.account, at.place());
        // Another layout may have been opened since, whose panel of the same
        // number shows something else.
        let here = self.messages_at(at.panel) == Some(at);
        match outcome {
            Ok(()) => {
                if here {
                    self.sent_from(at.panel.raw(), cx);
                }
                self.draft_sent(at.account, at.place(), None, answered, cx);
            }
            Err(SendError::ConfirmSend | SendError::NeedsConfirmation) if !here => {
                self.status = Some(StatusLine::failed(PANEL_GONE));
            }
            Err(SendError::ConfirmSend) => {
                let waits = self.hold_send_at(at, PendingSend::Sticker(sticker));
                self.sticker_asks(at, waits, window, cx);
            }
            Err(SendError::NeedsConfirmation) if at.thread.is_some() => {
                let panel = at.panel.raw();
                let waits = self.threads.hold_sticker(panel, sticker, send_confirmed);
                self.sticker_asks(at, waits, window, cx);
            }
            // A reply that a stored draft brought back, to a message another
            // account's keys decrypted: it asks now, as choosing Reply does
            // (KS-24, D46), and the sticker is picked again.
            Err(SendError::NeedsConfirmation)
                if answered.is_some_and(|row| {
                    self.ask_for_reply(at.panel.raw(), at.account, at.room, row)
                }) =>
            {
                self.sticker_asks(at, false, window, cx);
            }
            Err(e) => self.status = Some(StatusLine::failed(format!("Send failed: {e}"))),
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Gives the keys to the question the panel of `at` now asks, or says
    /// that another send `waits` there (D70).
    fn sticker_asks(
        &mut self,
        at: MessagesAt,
        waits: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if waits {
            self.status = Some(SEND_WAITS.into());
        }
        // A picker left open for more would lie over the question.
        let open = self.emoji_picker.as_ref();
        if open.is_some_and(|open| open.is_over(at, For::Composer)) {
            self.emoji_picker = None;
        }
        self.sync_focus_from(at.panel.raw(), window, cx);
    }
}
