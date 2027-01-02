// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A reaction to a message
//! ([D614](../../../../docs/architecture.md#decision-records)), and what a
//! thread panel does with one.
//!
//! `timeline::React` and what stands for it act on the selected message of
//! a room's timeline and of a thread's alike. A timeline panel's reaction
//! goes the way of its other sends (`row_actions.rs`, `send_as.rs`). A
//! thread panel's goes through the thread's own timeline and waits behind
//! that panel's one question, for the same two reasons: another account's
//! keys decrypted the message (KS-24, D46), or `writing.composer.confirm_send` asks
//! which account sends.

use gpui::{Context, Window};
use kyubi_core::key_pool::{RowAction, needs_confirmation};
use kyubi_core::layout::PanelId;
use kyubi_matrix::account::actor::{Command, SendError};
use kyubi_matrix::account::rows::{RowKey, TimelineRow};
use kyubi_matrix::account::send_as::{SendAs, Target};

use super::Workspace;
use super::message_ticks::Taken;
use super::messages_at::MessagesAt;
use super::row_actions::{Act, confirm_text, provenance};
use super::send_as::{PANEL_GONE, SEND_WAITS};
use super::staged::InPlace as _;
use super::status::StatusLine;
use crate::accounts::Reader;

/// A reaction to a message of a thread panel.
#[derive(Clone, Debug)]
pub(super) struct ThreadReaction {
    /// The panel's messages.
    at: MessagesAt,
    /// The message.
    row: RowKey,
    /// The reaction key, such as an emoji.
    key: String,
    /// Whether the user confirmed reacting to a message that another
    /// account's keys decrypted.
    pooled: bool,
    /// Whether the user confirmed the account, as `writing.composer.confirm_send`
    /// asks.
    send_confirmed: bool,
}

/// What the user is asked before a reaction goes out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Asks {
    /// Whether to react to a message another account's keys decrypted.
    Pooled,
    /// Whether to send as the panel's account.
    SendAs,
}

impl ThreadReaction {
    /// Has it wait in panel `now`, which a loaded layout carried its panel
    /// into.
    pub(super) const fn move_to(&mut self, now: PanelId) {
        self.at.panel = now;
    }

    /// The reaction with the user's yes to `asked`.
    pub(super) const fn confirmed(mut self, asked: Asks) -> Self {
        match asked {
            Asks::Pooled => self.pooled = true,
            Asks::SendAs => self.send_confirmed = true,
        }
        self
    }
}

impl Workspace {
    /// `timeline::React`: reacts with `key` to the selected message of the
    /// focused panel, or takes that reaction back.
    pub(super) fn react(&mut self, key: String, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(at) = self.focused_messages()
            && !matches!(self.messages_taken(at.panel.raw()), Taken::Selected)
        {
            return self.react_to_ticked(at, key, window, cx);
        }
        if let Some((at, row)) = self.chosen_in_focus(cx) {
            self.react_at(at, key, &row, window, cx);
        }
    }

    /// `timeline::ToggleNthReaction`: adds or takes back the selected
    /// message's `nth` reaction, from 1, as a click on it does.
    pub(super) fn toggle_nth_reaction(
        &mut self,
        nth: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((at, row)) = self.chosen_in_focus(cx) else {
            return;
        };
        let reaction = nth.checked_sub(1).and_then(|i| row.reactions.get(i));
        match reaction.map(|reaction| reaction.key.clone()) {
            Some(key) => self.react_at(at, key, &row, window, cx),
            None => self.refuse("Refused: the message has no reaction at that place", cx),
        }
    }

    /// Reacts with `key` to `row` of `at`, or takes that reaction back.
    pub(super) fn react_at(
        &mut self,
        at: MessagesAt,
        key: String,
        row: &TimelineRow,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.act_on(at, Act::React(key), row, window, cx);
    }

    /// The same in a thread, which [`Self::act_on`] leads to.
    pub(super) fn react_in_thread(
        &mut self,
        at: MessagesAt,
        key: String,
        row: &TimelineRow,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let reaction = ThreadReaction {
            at,
            row: row.key,
            key,
            pooled: false,
            send_confirmed: false,
        };
        // The actor would refuse it, and the question is the panel's.
        if needs_confirmation(RowAction::React, provenance(row).0) {
            self.ask_reaction(reaction, Asks::Pooled, window, cx);
        } else {
            self.send_thread_reaction(reaction, window, cx);
        }
    }

    /// Has the thread panel of `reaction` ask before it goes out.
    fn ask_reaction(
        &mut self,
        reaction: ThreadReaction,
        asks: Asks,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = reaction.at.panel.raw();
        if self.threads.hold_reaction(panel, reaction, asks) {
            self.status = Some(SEND_WAITS.into());
        }
        // The question takes the keys.
        self.sync_focus_from(panel, window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// Sends `reaction` as the account of its panel, with what the user has
    /// confirmed.
    pub(super) fn send_thread_reaction(
        &mut self,
        reaction: ThreadReaction,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let at = reaction.at;
        let Some(model) = self.accounts.get(at.account) else {
            return;
        };
        let acct = model.acct;
        let (done, answer) = kyubi_matrix::account::actor::send_reply();
        let command = Command::React {
            send_as: SendAs {
                acct,
                confirmed_for: reaction.send_confirmed.then_some(acct),
            },
            room: at.room,
            thread: at.thread,
            row: reaction.row,
            target: Target {
                acct,
                room: at.room,
            },
            key: reaction.key.clone(),
            confirmed: reaction.pooled,
            done,
        };
        if model.handle.command(command).is_err() {
            return self.refuse("Refused: the account is not connected", cx);
        }
        // Sending from a preview keeps it (D99).
        self.keep_used(at.panel.raw(), cx);
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await.unwrap_or(Err(SendError::Gone));
            let _updated = this.in_place(cx, |this, window, cx| {
                this.reaction_answered(reaction, outcome, window, cx);
            });
        })
        .detach();
    }

    /// Carries out the actor's answer: the reaction shows by itself, or it
    /// waits for what the user has to confirm.
    fn reaction_answered(
        &mut self,
        reaction: ThreadReaction,
        outcome: Result<(), SendError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let asks = match outcome {
            Ok(()) => return,
            Err(SendError::ConfirmSend) => Asks::SendAs,
            Err(SendError::NeedsConfirmation) => Asks::Pooled,
            Err(e) => {
                self.status = Some(StatusLine::failed(format!("Send failed: {e}")));
                cx.notify();
                return;
            }
        };
        // Another layout may have been opened since, whose panel of the same
        // number shows something else.
        if self.messages_at(reaction.at.panel) == Some(reaction.at) {
            self.ask_reaction(reaction, asks, window, cx);
        } else {
            self.status = Some(StatusLine::failed(PANEL_GONE));
            cx.notify();
        }
    }

    /// What the panel of `reaction` asks, as `reader` knows the accounts.
    pub(super) fn reaction_question(
        &self,
        reader: Reader,
        reaction: &ThreadReaction,
        asks: Asks,
    ) -> Option<String> {
        let at = reaction.at;
        let this = self.accounts.get(at.account)?.name(reader);
        Some(match asks {
            Asks::SendAs => super::send_as::confirm_text(this),
            Asks::Pooled => {
                let by = self
                    .row_of(at, reaction.row)
                    .and_then(|row| provenance(row).1);
                let by = by.map_or_else(
                    || "another account".to_owned(),
                    |(by, _)| self.decrypter(reader, by).1,
                );
                confirm_text(&Act::React(reaction.key.clone()), 1, this, &by)
            }
        })
    }
}
