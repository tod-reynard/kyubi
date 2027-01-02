// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sending what is not the composer's text: a sticker from the picker
//! (`stickers.rs`) or a file from the review dialog
//! (`attachment_review.rs`), in a room or in a thread.
//!
//! Such a send answers what the draft would answer and leaves the draft's
//! text alone. While it is on its way the draft waits, since both would
//! answer the same message. It goes through the checks of any message: the
//! actor asks the core's `send_check`, and refuses it in a room that is
//! read-only.

use gpui::{Context, Window};
use kyubi_core::layout::PanelId;
use kyubi_matrix::account::actor::{Command, SendError, StickerSend, ToThread};
use kyubi_matrix::account::attachments::AttachmentSend;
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

/// What is sent.
#[derive(Clone, Debug)]
pub(super) enum What {
    Sticker(Box<PackImage>),
    /// The prepared file of the panel's review dialog, as the user reviewed
    /// it there.
    File(AttachmentSend),
}

/// A sticker or a file to send from a panel.
#[derive(Clone, Debug)]
pub(super) struct NonText {
    /// The panel's messages.
    at: MessagesAt,
    what: What,
    /// The message it answers, if it answers one.
    reply: Option<ReplyTo>,
    /// Whether the user confirmed answering the root of its thread, which
    /// another account's keys decrypted.
    root_confirmed: bool,
}

impl NonText {
    /// Has it wait in panel `now`, which a loaded layout carried its panel
    /// into.
    pub(super) const fn move_to(&mut self, now: PanelId) {
        self.at.panel = now;
    }

    /// Whether it answers a message.
    pub(super) const fn replies(&self) -> bool {
        self.reply.is_some()
    }

    /// The row it answers, to change where the room's rows get other keys.
    pub(super) const fn answers(&mut self) -> Option<&mut RowKey> {
        match &mut self.reply {
            Some(reply) => Some(&mut reply.row),
            None => None,
        }
    }

    /// The same, with the user's confirmation of answering its thread.
    pub(super) const fn confirmed_root(mut self) -> Self {
        self.root_confirmed = true;
        self
    }

    /// The prepared item's handle, of a file.
    pub(super) const fn file(&self) -> Option<u64> {
        match &self.what {
            What::Sticker(_) => None,
            What::File(send) => Some(send.item),
        }
    }

    /// The send's name, as snapshots give it.
    pub(super) const fn name(&self) -> &'static str {
        match self.what {
            What::Sticker(_) => "sticker",
            What::File(_) => "attachment",
        }
    }
}

impl Workspace {
    /// `what`, to send from the panel of `at` as the answer its draft would
    /// be, or why it cannot be sent now.
    ///
    /// With `replies` off it answers nothing, whatever the draft does.
    pub(super) fn to_send(
        &self,
        at: MessagesAt,
        what: What,
        replies: bool,
    ) -> Result<NonText, &'static str> {
        if self.sending_at(at) {
            return Err("Refused: the last message is still being sent");
        }
        // Sent now, it might not answer the message the draft was written to.
        let reply = if replies {
            self.answered_by_draft(at)?
        } else {
            None
        };
        Ok(NonText {
            at,
            what,
            reply,
            root_confirmed: at
                .thread
                .is_some_and(|thread| self.threads.root_confirmed(at.account, at.room, thread)),
        })
    }

    /// Sends `send` as the account of its panel; with `confirmed`, carrying
    /// the user's confirmation for that account.
    pub(super) fn send_nontext(
        &mut self,
        send: NonText,
        confirmed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let at = send.at;
        let Some(model) = self.accounts.get(at.account) else {
            return;
        };
        let acct = model.acct;
        let here = Target {
            acct,
            room: at.room,
        };
        let (answers, notify, pooled, target) = match send.reply {
            Some(reply) => (Some(reply.row), reply.notify, reply.confirmed, reply.target),
            None => (None, true, false, here),
        };
        let thread = at.thread.map(|thread| ToThread {
            thread,
            confirmed: send.root_confirmed,
        });
        let send_as = SendAs {
            acct,
            confirmed_for: confirmed.then_some(acct),
        };
        let (done, answer) = kyubi_matrix::account::actor::send_reply();
        let command = match send.what.clone() {
            What::Sticker(image) => Command::SendSticker(StickerSend {
                send_as,
                room: at.room,
                target,
                thread,
                answers,
                image,
                notify,
                confirmed: pooled,
                done,
            }),
            What::File(file) => Command::SendAttachment {
                send_as,
                room: at.room,
                target,
                thread,
                answers,
                send: file,
                notify,
                confirmed: pooled,
                done,
            },
        };
        if model.handle.command(command).is_err() {
            self.give_back(at.panel.raw(), send.file(), cx);
            return self.refuse("Refused: the account is not connected", cx);
        }
        // Sending from a preview keeps it (D99).
        self.keep_used(at.panel.raw(), cx);
        self.drafts.begin_send(at.account, at.place(), send.reply);
        self.watch_send(at.account, at.place(), cx);
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await.unwrap_or(Err(SendError::Gone));
            let _updated = this.in_place(cx, |this, window, cx| {
                this.nontext_answered(send, confirmed, outcome, window, cx);
            });
        })
        .detach();
    }

    /// Carries out the actor's answer to `send`: what it answered is
    /// answered, or it waits for what the user has to confirm. A file's
    /// review dialog closes once the file is queued, waits with it, and can
    /// be changed again where the file did not go.
    fn nontext_answered(
        &mut self,
        send: NonText,
        send_confirmed: bool,
        outcome: Result<(), SendError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let at = send.at;
        let panel = at.panel.raw();
        let file = send.file();
        let answered = self.drafts.end_send(at.account, at.place());
        // Another layout may have been opened since, whose panel of the same
        // number shows something else.
        let here = self.messages_at(at.panel) == Some(at);
        let queued = outcome.is_ok();
        // Whether it waits for the user, and whether another send already
        // did where it would wait.
        let (mut held, mut asks) = (false, None);
        // The user dropped the file before the account asked about it.
        let dropped = here && file.is_some_and(|item| !self.reviews(panel, item));
        match outcome {
            Ok(()) => {
                if here {
                    self.sent_from(panel, cx);
                }
                self.draft_sent(at.account, at.place(), None, answered, cx);
            }
            Err(
                SendError::ConfirmSend
                | SendError::NeedsConfirmation
                | SendError::RootNeedsConfirmation,
            ) if !here => {
                self.status = Some(StatusLine::failed(PANEL_GONE));
            }
            Err(
                SendError::ConfirmSend
                | SendError::NeedsConfirmation
                | SendError::RootNeedsConfirmation,
            ) if dropped => {}
            Err(SendError::ConfirmSend) => {
                let waits = self.hold_send_at(at, PendingSend::NonText(send));
                (held, asks) = (!waits, Some(waits));
            }
            // A reply that a stored draft brought back, to a message another
            // account's keys decrypted: it asks now, as choosing Reply does
            // (KS-24, D46), and the user sends it again.
            Err(SendError::NeedsConfirmation)
                if answered
                    .is_some_and(|row| self.ask_for_reply(panel, at.account, at.place(), row)) =>
            {
                asks = Some(false);
            }
            Err(SendError::RootNeedsConfirmation) => {
                let waits = self.threads.hold_nontext(panel, send, send_confirmed);
                (held, asks) = (!waits, Some(waits));
            }
            Err(e) => self.status = Some(StatusLine::failed(format!("Send failed: {e}"))),
        }
        if let Some(item) = file
            && here
            && !held
        {
            self.review_sent(panel, item, queued, cx);
        }
        if let Some(waits) = asks {
            self.nontext_asks(at, waits, window, cx);
        } else if file.is_some() && here {
            // To the dialog, or to the panel where it has closed.
            self.sync_focus_from(panel, window, cx);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Gives the keys to the question the panel of `at` now asks, or says
    /// that another send `waits` there (D70).
    fn nontext_asks(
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

    /// Gives panel `panel` back what a send that did not go out took: the
    /// review dialog of `file`, which can be changed again. A sticker is
    /// picked again.
    pub(super) fn give_back(&mut self, panel: u64, file: Option<u64>, cx: &mut Context<'_, Self>) {
        if let Some(item) = file {
            self.review_sent(panel, item, false, cx);
        }
    }
}
