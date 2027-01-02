// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sending a bot its command from a composer (D920; `bot_commands.rs` reads
//! it).
//!
//! A command goes through the checks of any message: the actor asks the
//! core's `send_check` and refuses it in a room that is read-only, and
//! `writing.composer.confirm_send` asks before it. It goes to the thread its panel
//! shows. It answers no message, so a draft that does is refused. The draft
//! goes once the command is queued, and stays whatever else happens. The
//! command of a button that was pressed (`buttons.rs`) goes the same way and
//! leaves the draft alone.

use std::sync::Arc;

use gpui::{Context, Window};
use kyubi_core::layout::PanelId;
use kyubi_matrix::account::actor::{Command, SendError};
use kyubi_matrix::account::bots::{BotCommandSend, ButtonPress};
use kyubi_matrix::account::buttons::Pressed;
use kyubi_matrix::account::rows::RowKey;
use kyubi_matrix::account::send_as::{SendAs, Target};
use kyubi_matrix::account::threads::ThreadKey;

use super::Workspace;
use super::bot_commands::{BotName, Order};
use super::messages_at::MessagesAt;
use super::send_as::{PANEL_GONE, PendingSend, SEND_WAITS};
use super::staged::InPlace as _;
use super::status::StatusLine;
use crate::accounts::Reader;

/// What is said once a command without a message is on its way to `bot`.
fn sent_hidden(bot: &BotName) -> String {
    format!(
        "Sent to {}. This command leaves no message in the room",
        bot.said(Reader::Tree)
    )
}

/// What is said where a button would write in a thread whose first message
/// another account's keys opened, which only the thread's panel asks about.
const ASKED_IN_THREAD: &str = "Refused: this thread's first message was opened with another \
                               account's keys. Open the thread and press the button there";

/// A command to send a bot from a panel.
#[derive(Clone, Debug)]
pub(super) struct ToBot {
    /// The panel's messages.
    at: MessagesAt,
    /// The thread it goes to: the panel's, or that of the message whose button
    /// was pressed.
    thread: Option<ThreadKey>,
    order: Box<Order>,
    /// The button that was pressed, if it is no draft's (`buttons.rs`).
    pressed: Option<Pressed>,
    /// Whether the user confirmed writing in its thread, whose root another
    /// account's keys decrypted.
    root_confirmed: bool,
}

impl ToBot {
    /// What its bot is called.
    pub(super) const fn bot(&self) -> &BotName {
        &self.order.bot
    }

    /// The message whose button was pressed, if one was.
    pub(super) fn pressed_on(&mut self) -> Option<&mut RowKey> {
        self.pressed.as_mut().map(|pressed| &mut pressed.row)
    }

    /// Has it wait in panel `now`, which a loaded layout carried its panel
    /// into.
    pub(super) const fn move_to(&mut self, now: PanelId) {
        self.at.panel = now;
    }

    /// The command with the user's confirmation of writing in its thread.
    pub(super) const fn confirmed_root(mut self) -> Self {
        self.root_confirmed = true;
        self
    }
}

impl Workspace {
    /// Sends `order` from the composer of `at`, whose draft it is.
    pub(super) fn send_order(
        &mut self,
        at: MessagesAt,
        order: Order,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.order_sent(at, at.thread, order, None, window, cx);
    }

    /// Sends `order`, that of the button `pressed` of a message in `thread`.
    /// No draft goes with it.
    pub(super) fn send_pressed(
        &mut self,
        at: MessagesAt,
        thread: Option<ThreadKey>,
        order: Order,
        pressed: Pressed,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.order_sent(at, thread, order, Some(pressed), window, cx);
    }

    fn order_sent(
        &mut self,
        at: MessagesAt,
        thread: Option<ThreadKey>,
        order: Order,
        pressed: Option<Pressed>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.refuse_read_only(at.panel, cx) {
            return;
        }
        let send = ToBot {
            at,
            thread,
            order: Box::new(order),
            pressed,
            root_confirmed: thread
                .is_some_and(|thread| self.threads.root_confirmed(at.account, at.room, thread)),
        };
        self.send_to_bot(send, false, window, cx);
    }

    /// Sends `send` as the account of its panel; with `confirmed`, carrying
    /// the user's confirmation for that account.
    pub(super) fn send_to_bot(
        &mut self,
        send: ToBot,
        confirmed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let at = send.at;
        let Some(model) = self.accounts.get(at.account) else {
            return;
        };
        let acct = model.acct;
        let order = &send.order;
        let (done, answer) = kyubi_matrix::account::actor::send_reply();
        let (button, over) = match &send.pressed {
            None => (None, None),
            Some(pressed) => {
                let (over, is_over) = tokio::sync::oneshot::channel();
                let pressed = pressed.clone();
                let shown_in = at.thread;
                let press = ButtonPress {
                    pressed,
                    shown_in,
                    over,
                };
                (Some(press), Some(is_over))
            }
        };
        let command = Command::SendToBot(BotCommandSend {
            send_as: SendAs {
                acct,
                confirmed_for: confirmed.then_some(acct),
            },
            room: at.room,
            target: Target {
                acct,
                room: at.room,
            },
            thread: send.thread,
            bot: order.command.bot,
            name: Arc::clone(&order.command.name),
            parameters: Arc::clone(&order.command.parameters),
            arguments: order.arguments.clone(),
            body: order.draft.text.clone(),
            hidden: order.command.hidden,
            confirmed: send.root_confirmed,
            button,
            done,
        });
        if model.handle.command(command).is_err() {
            return self.refuse("Refused: the account has stopped", cx);
        }
        // Sending from a preview keeps it (D99).
        self.keep_used(at.panel.raw(), cx);
        self.status = None;
        match send.pressed.as_ref().zip(over) {
            Some((pressed, over)) => self.follow_press(at, pressed, over, cx),
            None => self.drafts.begin_send(at.account, at.place(), None),
        }
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await.unwrap_or(Err(SendError::Gone));
            let _updated = this.in_place(cx, |this, window, cx| {
                this.bot_answered(send, confirmed, outcome, window, cx);
            });
        })
        .detach();
    }

    /// Carries out the actor's answer to a command: its draft goes, or it
    /// waits for what the user has to confirm, or it says why it failed.
    fn bot_answered(
        &mut self,
        send: ToBot,
        send_confirmed: bool,
        outcome: Result<(), SendError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let at = send.at;
        if send.pressed.is_none() {
            let _none = self.drafts.end_send(at.account, at.place());
        }
        // Another layout may have been opened since, whose panel of the same
        // number shows something else.
        let here = self.messages_at(at.panel) == Some(at);
        if let Some(pressed) = &send.pressed {
            self.form_answered(at, pressed, outcome.as_ref().err(), window, cx);
        }
        let waits = match outcome {
            Ok(()) => {
                if send.pressed.is_none() {
                    self.command_sent(at.account, at.place(), &send.order.draft, cx);
                }
                if send.order.command.hidden {
                    self.notice = Some(sent_hidden(send.bot()).into());
                }
                None
            }
            Err(SendError::ConfirmSend | SendError::NeedsConfirmation) if !here => {
                self.status = Some(StatusLine::failed(PANEL_GONE));
                None
            }
            Err(SendError::ConfirmSend) => Some(self.hold_send_at(at, PendingSend::ToBot(send))),
            Err(SendError::NeedsConfirmation) if at.thread.is_some() => {
                let panel = at.panel.raw();
                Some(self.threads.hold_to_bot(panel, send, send_confirmed))
            }
            Err(e @ SendError::BotChanged) => {
                self.load_bots(at.account, at.room);
                let why = format!("Refused: {e}. Your draft is kept");
                self.status = Some(StatusLine::refused(why));
                None
            }
            Err(SendError::NeedsConfirmation) if send.thread.is_some() => {
                self.status = Some(StatusLine::refused(ASKED_IN_THREAD));
                None
            }
            Err(e @ SendError::ButtonOff(_)) => {
                self.status = Some(StatusLine::refused(format!("Refused: {e}")));
                None
            }
            Err(e) => {
                self.status = Some(StatusLine::failed(format!("Send failed: {e}")));
                None
            }
        };
        if let Some(waits) = waits {
            if waits {
                self.status = Some(SEND_WAITS.into());
            }
            // The dialog takes the keys.
            self.sync_focus_from(at.panel.raw(), window, cx);
        }
        self.data_revision += 1;
        cx.notify();
    }
}
