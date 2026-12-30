// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sends from a timeline panel under the send-as check, and the
//! confirmation `composer.confirm_send` asks for
//! ([accounts-and-crypto.md, Never sending from the wrong account](../../../docs/accounts-and-crypto.md#never-sending-from-the-wrong-account);
//! D25).
//!
//! A message, reply or reaction goes to the actor of the panel's account
//! and carries that account's `acct-id`; a reply or reaction carries the
//! (`acct-id`, room) of the panel its row was selected in, kept with the
//! reply target from the moment it is set. The actor asks the core's
//! `send_check`. When it answers that the user has to confirm, the panel
//! keeps the send and shows a dialog naming the account:
//! `send_as::Confirm` (`enter`) sends it again with the confirmation for
//! that account, `send_as::Cancel` (`escape`) drops it. The draft stays in
//! the composer until the message is queued, and a reply's target stays set
//! when the send is cancelled. A thread panel's reply asks the same way
//! (`threads.rs`). So does a module's send from a timeline or thread
//! panel, such as a poll's: the module hands the host a `HeldSend`
//! ([`Workspace::hold_module_send`]), which waits behind the same dialog,
//! and `send_as::Confirm` lets the module send it again confirmed.
//!
//! One send waits a panel (SA-15, D70): which one is the core's
//! `hold_send` ([`hold_in`]). While a send waits, a send that arrives and
//! would also have to wait is refused with a reason in the status line,
//! and treated as a send that failed: its draft stays in the composer, a
//! reply's target is set again, and a module's `HeldSend` is answered with
//! [`HostError::SendWaits`]. The send that waits and its dialog stay.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{Context, Window};
use kyubi_core::attachment::NameMode;
use kyubi_core::layout::{PanelFacts, PanelId};
use kyubi_core::send::hold_send;
use kyubi_feature_api::host::{HeldSend, HostError};
use kyubi_matrix::account::actor::{Command, SendError};
use kyubi_matrix::account::attachments::AttachmentSend;
use kyubi_matrix::account::drafts::DraftPlace;
use kyubi_matrix::account::edits::Change;
use kyubi_matrix::account::mentions::DraftText;
use kyubi_matrix::account::rows::{RoomKey, RowKey};
use kyubi_matrix::account::send_as::{SendAs, Target};

use super::bot_commands::BotName;
use super::drafts::ReplyTo;
use super::long_message::{self, LongAsk};
use super::message_tasks::{Begun, OnMessages, ReactAll};
use super::messages_at::MessagesAt;
use super::row_actions::{Act, Pending, TimelineUi};
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::stickers::Sticker;
use super::to_bot::ToBot;
use super::{PanelKind, Workspace};
use crate::accounts::Reader;

/// A send from a timeline panel, kept while it waits for the user.
#[derive(Clone, Debug)]
pub(super) enum PendingSend {
    /// A message from the composer; a reply to the row, with the pooled-row
    /// confirmation and the row's context, when `reply` is set.
    Text {
        /// The message.
        body: DraftText,
        /// The reply target.
        reply: Option<ReplyTo>,
    },
    /// The same, of a message that is long: how it goes is asked first
    /// (`long_message.rs`).
    Long {
        /// The question.
        ask: LongAsk,
        /// The message.
        body: DraftText,
        /// The reply target.
        reply: Option<ReplyTo>,
    },
    /// A reaction on a row.
    React {
        /// The row.
        row: RowKey,
        /// The reaction key.
        key: String,
        /// Whether the user confirmed acting on a pooled row.
        pooled: bool,
        /// All the rows, where it is for several: `row` is the first.
        several: Option<ReactAll>,
        /// The row's context.
        target: Target,
    },
    /// An attachment from the panel's review dialog
    /// (`attachment_review.rs`): what the user chose there.
    Attachment {
        /// The prepared item's handle.
        item: u64,
        /// The caption, if the user wrote one.
        caption: Option<String>,
        /// How the file is named.
        name: NameMode,
        /// The findings the user confirmed, by ID.
        confirmed: Vec<u64>,
    },
    /// An edit of a message, which stays in the composer meanwhile
    /// (`message_edit.rs`), or a deletion.
    Change {
        /// The panel's messages.
        at: MessagesAt,
        /// The row.
        row: RowKey,
        /// What changes.
        change: Change,
    },
    /// A sticker from the picker (`stickers.rs`).
    Sticker(Sticker),
    /// A command to a bot from the composer (`to_bot.rs`).
    ToBot(ToBot),
    /// A feature module's send, which the module sends again itself.
    Module {
        /// What it is, as the module names it.
        kind: &'static str,
        /// The send, taken when it goes out again.
        held: Rc<RefCell<Option<HeldSend>>>,
    },
}

impl PendingSend {
    /// Has it wait in panel `now`, which a loaded layout carried its panel
    /// into.
    pub(super) const fn move_to(&mut self, now: PanelId) {
        match self {
            Self::Change { at, .. } => at.panel = now,
            Self::Sticker(sticker) => sticker.move_to(now),
            Self::ToBot(send) => send.move_to(now),
            _ => {}
        }
    }

    /// Whether it is an edit, whose text is still in the composer.
    pub(super) fn is_edit(&self) -> bool {
        matches!(
            self,
            Self::Change {
                change: Change::Edit { .. },
                ..
            }
        )
    }

    /// The bot it is for, if it is a command to one.
    pub(super) const fn bot(&self) -> Option<&BotName> {
        match self {
            Self::ToBot(send) => Some(send.bot()),
            _ => None,
        }
    }

    /// The send's name, as snapshots give it.
    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::Text { reply: None, .. } | Self::Long { reply: None, .. } => "message",
            Self::Text { reply: Some(_), .. } | Self::Long { reply: Some(_), .. } => "reply",
            Self::React { .. } => "react",
            Self::Attachment { .. } => "attachment",
            Self::Change {
                change: Change::Edit { .. },
                ..
            } => "edit",
            Self::Change {
                change: Change::Delete { .. },
                ..
            } => "delete",
            Self::Change {
                change: Change::SendAgain { .. },
                ..
            } => "send_again",
            Self::Change {
                change: Change::GiveUp { .. },
                ..
            } => "give_up",
            Self::Sticker(_) => "sticker",
            Self::ToBot(_) => "bot_command",
            Self::Module { kind, .. } => kind,
        }
    }
}

/// The confirmation's text: it names the account the send goes out as.
pub(super) fn confirm_text(label: &str) -> String {
    format!("Send as {label}? composer.confirm_send asks before this account sends.")
}

/// The same for `pending`: a command to a bot names the bot too.
pub(super) fn question(pending: &PendingSend, label: &str, reader: Reader) -> String {
    pending.bot().map_or_else(
        || confirm_text(label),
        |bot| {
            let bot = bot.said(reader);
            format!(
                "Send as {label} to {bot}? composer.confirm_send asks before this account sends."
            )
        },
    )
}

/// What the status line says of a send refused because another waits
/// behind the panel's confirmation (D70).
pub(super) const SEND_WAITS: &str = "Refused: another send waits for confirmation in this panel";

/// Puts `arriving`, a send that has to wait for the user, behind the
/// confirmation of a panel whose waiting send is `slot`, as the core's
/// `hold_send` answers (SA-15): what waits goes back in the slot, and the
/// send it refused, if any, is handed back.
pub(super) fn hold_in(
    slot: &mut Option<PendingSend>,
    arriving: PendingSend,
) -> Option<PendingSend> {
    let held = hold_send(slot.take(), arriving);
    *slot = Some(held.waits);
    held.refused
}

/// The composer of a room's own draft.
pub(super) const fn whole(room: RoomKey) -> DraftPlace {
    DraftPlace { room, thread: None }
}

/// What the status line says to a draft another panel already asks about.
pub(super) const ASKED_ELSEWHERE: &str =
    "Refused: another panel already asks about sending this draft";

/// The same, of a panel in the layout that was open before.
pub(super) const ASKED_BEFORE: &str =
    "Refused: the previous layout already asks about sending this draft";

/// What the status line says of a send that waits for a confirmation in the
/// workspace that a layout opened since has replaced.
pub(super) const UNCONFIRMED: &str =
    "Not sent yet: a message waits for your confirmation in the previous layout";

/// What the status line says of a send that would have to be confirmed in a
/// panel that is gone.
pub(super) const PANEL_GONE: &str =
    "Not sent: the message needed your confirmation, and its panel has closed";

/// The number of a send from a panel, which finds the panel again when the
/// answer comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SendNumber(u64);

impl Workspace {
    /// Sends `pending` from the timeline `panel` of (`account`, `room`) as
    /// that account; with `confirmed`, carrying the user's confirmation
    /// for that account.
    #[expect(
        clippy::too_many_arguments,
        reason = "the panel, its context, the send and the confirmation, each needed once"
    )]
    pub(super) fn dispatch_send(
        &mut self,
        panel: u64,
        account: usize,
        room: RoomKey,
        pending: PendingSend,
        confirmed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let PendingSend::Change { at, row, change } = pending {
            self.send_change(at, row, change, confirmed, window, cx);
            return;
        }
        if let PendingSend::Sticker(sticker) = pending {
            self.send_sticker(sticker, confirmed, window, cx);
            return;
        }
        if let PendingSend::ToBot(send) = pending {
            self.send_to_bot(send, confirmed, window, cx);
            return;
        }
        // Sending from a preview keeps it (D99).
        self.keep_used(panel, cx);
        if let PendingSend::React {
            several: Some(ReactAll { rows, adds }),
            key,
            pooled,
            ..
        } = pending
        {
            let act = OnMessages::React { key, adds };
            let begun = Begun {
                pooled,
                sent_from: Some((panel, confirmed)),
                ..Begun::default()
            };
            self.begin_on_messages((account, room), act, &rows, begun, window, cx);
            return;
        }
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let send_as = SendAs {
            acct: model.acct,
            confirmed_for: confirmed.then_some(model.acct),
        };
        if let PendingSend::Module { held, .. } = &pending {
            // The module sends it again, confirmed when `confirmed` is.
            let taken = held.borrow_mut().take();
            if let Some(held) = taken
                && confirmed
            {
                (held.resend)(window, cx);
            }
            return;
        }
        let (done, answer) = kyubi_matrix::account::actor::send_reply();
        let command = match pending.clone() {
            PendingSend::Text { body, reply: None } => Command::SendText {
                send_as,
                room,
                body,
                done,
            },
            PendingSend::Text {
                body,
                reply: Some((row, pooled, target)),
            } => Command::SendReply {
                send_as,
                room,
                row,
                target,
                body,
                confirmed: pooled,
                done,
            },
            PendingSend::React {
                row,
                key,
                pooled,
                target,
                ..
            } => Command::React {
                send_as,
                room,
                thread: None,
                row,
                target,
                key,
                confirmed: pooled,
                done,
            },
            PendingSend::Attachment {
                item,
                caption,
                name,
                confirmed,
            } => Command::SendAttachment {
                send_as,
                room,
                send: AttachmentSend {
                    item,
                    caption,
                    name,
                    confirmed,
                },
                done,
            },
            // Carried out above.
            PendingSend::Change { .. }
            | PendingSend::Sticker(_)
            | PendingSend::ToBot(_)
            | PendingSend::Module { .. } => {
                return;
            }
            // Its own answers send it (`long_message.rs`).
            PendingSend::Long { .. } => return,
        };
        if model.handle.command(command).is_err() {
            self.give_back(panel, &pending, cx);
            self.status = Some("Refused: the account is not connected".into());
            cx.notify();
            return;
        }
        if let PendingSend::Text { reply, .. } = &pending {
            self.drafts.begin_send(account, whole(room), *reply);
            self.watch_send(account, whole(room), cx);
        }
        let number = self.next_send();
        let ui = self.timeline_ui.entry(panel).or_default();
        ui.sends.push(number);
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await.unwrap_or(Err(SendError::Gone));
            let at = (account, room, false);
            let asked = long_message::asked(&this, cx, at, outcome.as_ref().err()).await;
            let pending = match (asked, pending) {
                (Some(ask), PendingSend::Text { body, reply }) => {
                    PendingSend::Long { ask, body, reply }
                }
                (_, pending) => pending,
            };
            let _updated = this.in_place(cx, |this, window, cx| {
                this.sent(number, (account, room), pending, outcome, window, cx);
            });
        })
        .detach();
    }

    /// A number for a send, by which its answer finds the panel it came
    /// from.
    pub(super) const fn next_send(&mut self) -> SendNumber {
        self.sends += 1;
        SendNumber(self.sends)
    }

    /// Carries out the actor's answer to send `number`: clears the draft
    /// once the message is queued, keeps the send for a confirmation unless
    /// another waits there (D70), and otherwise says why it failed.
    ///
    /// The draft is found by its place, and the panel by the number of the
    /// send, never by its own: a layout opened meanwhile numbers its panels
    /// afresh (LT-12), and the panel may be in the previous workspace now, or
    /// be another in this one (D480).
    pub(super) fn sent(
        &mut self,
        number: SendNumber,
        (account, room): (usize, RoomKey),
        pending: PendingSend,
        outcome: Result<(), SendError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let answered = match pending {
            PendingSend::Text { .. } | PendingSend::Long { .. } => {
                self.drafts.end_send(account, whole(room))
            }
            _ => None,
        };
        let from = |uis: &HashMap<u64, TimelineUi>| {
            let mut all = uis.iter();
            all.find(|(_, ui)| ui.sends.contains(&number))
                .map(|(panel, _)| *panel)
        };
        let shown = from(&self.timeline_ui);
        let (panel, uis) = match (shown, &mut self.session.previous) {
            (None, Some(previous)) => {
                let uis = &mut previous.timelines.ui;
                (from(uis), uis)
            }
            _ => (shown, &mut self.timeline_ui),
        };
        let mut ui = panel.and_then(|panel| uis.get_mut(&panel));
        if let Some(ui) = &mut ui {
            ui.sends.retain(|n| *n != number);
        }
        let attachment = match &pending {
            PendingSend::Attachment { item, .. } => Some(*item),
            _ => None,
        };
        let queued = outcome.is_ok();
        // Whether the send waits for a confirmation, which has the review
        // dialog of an attachment wait with it.
        let mut held = false;
        let mut confirms = false;
        match outcome {
            Ok(()) => {
                if let (PendingSend::Text { .. } | PendingSend::Attachment { .. }, Some(panel)) =
                    (&pending, shown)
                {
                    self.sent_from(panel, cx);
                }
                if let PendingSend::Text { body, .. } = &pending {
                    self.draft_sent(account, whole(room), Some(body), answered, cx);
                }
            }
            Err(SendError::ConfirmSend | SendError::Long(_)) => match ui {
                Some(ui) => {
                    confirms = true;
                    held = hold_in(&mut ui.send_confirm, pending).is_none();
                    if !held {
                        self.status = Some(SEND_WAITS.into());
                    } else if shown.is_none() {
                        self.status = Some(StatusLine::failed(UNCONFIRMED));
                    }
                }
                None => self.status = Some(StatusLine::failed(PANEL_GONE)),
            },
            // A reply that a stored draft brought back, to a message another
            // account's keys decrypted: it asks now, as choosing Reply does,
            // and the draft waits for the answer (KS-24, D46).
            Err(SendError::NeedsConfirmation)
                if shown
                    .zip(answered)
                    .is_some_and(|(panel, row)| self.ask_for_reply(panel, account, room, row)) =>
            {
                confirms = true;
            }
            Err(e) => self.status = Some(StatusLine::failed(format!("Send failed: {e}"))),
        }
        if let Some(panel) = shown {
            if let Some(item) = attachment
                && !held
            {
                self.review_sent(panel, item, queued, cx);
            }
            // A dialog closed, or can be used again, and focus goes back to
            // it or the panel; or one opened that takes the keys, and focus
            // leaves the composer.
            if attachment.is_some() || confirms {
                self.sync_focus_from(panel, window, cx);
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Gives timeline panel `panel` back what a send that did not go out
    /// took: the review dialog of an attachment, which can be changed again.
    /// A text, the message it answers and an edit are still in the composer,
    /// and the rest took nothing.
    fn give_back(&mut self, panel: u64, pending: &PendingSend, cx: &mut Context<'_, Self>) {
        if let PendingSend::Attachment { item, .. } = pending {
            self.review_sent(panel, *item, false, cx);
        }
    }

    /// Has timeline panel `panel` ask whether to reply to row `row`, which
    /// another account's keys decrypted. Whether it does.
    pub(super) fn ask_for_reply(
        &mut self,
        panel: u64,
        account: usize,
        room: RoomKey,
        row: RowKey,
    ) -> bool {
        let shows = |at: PanelId| {
            at.raw() == panel && self.panel_kind(at) == PanelKind::Timeline(account, room)
        };
        let Some(shown) = self.layout.panels().into_iter().find(|at| shows(*at)) else {
            return false;
        };
        let rows = self.accounts.get(account).map(|m| &m.timelines);
        let loaded = rows
            .and_then(|timelines| timelines.get(&room))
            .and_then(|rows| rows.iter().find(|r| r.key == row).cloned());
        if let Some(loaded) = loaded {
            return self.asks_first(panel, &Act::Reply, &loaded);
        }
        // One that the timeline has not loaded (D692). The actor has asked
        // the core whether it takes the user's word.
        let quote = self
            .messages_at(shown)
            .and_then(|at| self.drafts.waiting_quote(at));
        let Some((by, by_room)) = quote
            .filter(|quote| quote.row == row)
            .and_then(|quote| quote.preview.by)
        else {
            return false;
        };
        self.timeline_ui.entry(panel).or_default().confirm = Some(Pending {
            act: Act::Reply,
            row,
            several: Vec::new(),
            by,
            by_room,
            others: Vec::new(),
        });
        true
    }

    /// Why the draft of `at` cannot be sent now, if it already waits for the
    /// user behind the question of another panel, shown or in the previous
    /// layout: answered in both, it would be sent twice.
    pub(super) fn asks_elsewhere(&self, at: MessagesAt) -> Option<&'static str> {
        let same = |facts: Option<PanelFacts>| {
            let place = match self.context_kind(facts?.context) {
                PanelKind::Timeline(account, room) => (account, whole(room)),
                PanelKind::Thread(account, room, thread) => {
                    let thread = Some(thread);
                    (account, DraftPlace { room, thread })
                }
                _ => return None,
            };
            (place == (at.account, at.place())).then_some(())
        };
        let shown = self.layout.panels().into_iter().any(|panel| {
            panel != at.panel
                && same(self.layout.facts(panel)).is_some()
                && match at.thread {
                    None => self
                        .timeline_ui
                        .get(&panel.raw())
                        .is_some_and(TimelineUi::asks_to_send),
                    Some(_) => self.threads.asks_to_reply(panel.raw()),
                }
        });
        let before = self.session.previous.as_ref().is_some_and(|previous| {
            let state = &previous.timelines;
            previous.layout.panels().into_iter().any(|panel| {
                same(previous.layout.facts(panel)).is_some()
                    && match at.thread {
                        None => state
                            .ui
                            .get(&panel.raw())
                            .is_some_and(TimelineUi::asks_to_send),
                        Some(_) => state.threads.asks_to_reply(panel.raw()),
                    }
            })
        });
        if shown {
            Some(ASKED_ELSEWHERE)
        } else {
            before.then_some(ASKED_BEFORE)
        }
    }

    /// `send_as::Confirm`: sends the focused panel's waiting send again,
    /// with the user's confirmation for the panel's account.
    pub(super) fn send_confirm_continue(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel();
        let (account, room) = match self.panel_kind(panel) {
            PanelKind::Timeline(account, room) => (account, room),
            PanelKind::Thread(..) => {
                self.thread_send_confirm_continue(panel, window, cx);
                return;
            }
            _ => return,
        };
        // A long message waits for its own answers.
        if self.long_ask(panel.raw()).is_some() {
            return;
        }
        let Some(pending) = self
            .timeline_ui
            .get_mut(&panel.raw())
            .and_then(|u| u.send_confirm.take())
        else {
            return;
        };
        self.dispatch_send(panel.raw(), account, room, pending, true, window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// Keeps a module's send in timeline or thread panel `panel` behind the
    /// confirmation dialog, which names the panel's account.
    ///
    /// # Errors
    ///
    /// [`HostError::NotHere`] for a panel that shows no such confirmation,
    /// and [`HostError::SendWaits`] when another send waits there: the
    /// module's send is refused and not held (D70).
    pub(super) fn hold_module_send(
        &mut self,
        panel: u64,
        held: HeldSend,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let id = self
            .layout
            .panels()
            .into_iter()
            .find(|p| p.raw() == panel)
            .ok_or(HostError::NotHere)?;
        let answer = match self.panel_kind(id) {
            PanelKind::Timeline(..) => {
                let slot = &mut self.timeline_ui.entry(panel).or_default().send_confirm;
                let arriving = PendingSend::Module {
                    kind: held.kind,
                    held: Rc::new(RefCell::new(Some(held))),
                };
                match hold_in(slot, arriving) {
                    None => Ok(()),
                    Some(_refused) => {
                        self.status = Some(SEND_WAITS.into());
                        Err(HostError::SendWaits)
                    }
                }
            }
            // A thread panel's own confirmation holds it (`threads.rs`),
            // such as a poll vote from a poll in the thread.
            PanelKind::Thread(..) => self.hold_thread_send(id, held),
            _ => return Err(HostError::NotHere),
        };
        self.sync_focus(window, cx);
        self.data_revision += 1;
        cx.notify();
        answer
    }

    /// `send_as::Cancel`: drops the focused panel's waiting send; its draft
    /// stays in the composer, with the message it answers, and an
    /// attachment's review dialog has the keys again.
    pub(super) fn send_confirm_cancel(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let long = self.long_ask(panel.raw()).is_some();
        self.thread_send_confirm_cancel(panel);
        if let Some(pending) = self
            .timeline_ui
            .get_mut(&panel.raw())
            .and_then(|ui| ui.send_confirm.take())
        {
            self.give_back(panel.raw(), &pending, cx);
            if matches!(pending, PendingSend::Attachment { .. }) {
                self.sync_focus(window, cx);
            }
        }
        if long {
            self.write_again(panel, window, cx);
        }
        self.data_revision += 1;
        cx.notify();
    }
}
