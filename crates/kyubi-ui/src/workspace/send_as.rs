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
use std::rc::Rc;

use gpui::{Context, Window};
use kyubi_core::send::hold_send;
use kyubi_feature_api::host::{HeldSend, HostError};
use kyubi_matrix::account::actor::{Command, SendError};
use kyubi_matrix::account::attachments::AttachmentSend;
use kyubi_matrix::account::edits::Change;
use kyubi_matrix::account::rows::{RoomKey, RowKey};
use kyubi_matrix::account::send_as::{SendAs, Target};

use super::messages_at::MessagesAt;
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::{PanelKind, Workspace};

/// A send from a timeline panel, kept while it waits for the user.
#[derive(Clone, Debug)]
pub(super) enum PendingSend {
    /// A message from the composer; a reply to the row, with the pooled-row
    /// confirmation and the row's context, when `reply` is set.
    Text {
        /// The draft.
        body: String,
        /// The reply target.
        reply: Option<(RowKey, bool, Target)>,
    },
    /// A reaction on a row.
    React {
        /// The row.
        row: RowKey,
        /// The reaction key.
        key: String,
        /// Whether the user confirmed acting on a pooled row.
        pooled: bool,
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
        /// Whether the original name is kept.
        keep_name: bool,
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
    /// A feature module's send, which the module sends again itself.
    Module {
        /// What it is, as the module names it.
        kind: &'static str,
        /// The send, taken when it goes out again.
        held: Rc<RefCell<Option<HeldSend>>>,
    },
}

impl PendingSend {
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

    /// The send's name, as snapshots give it.
    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::Text { reply: None, .. } => "message",
            Self::Text { reply: Some(_), .. } => "reply",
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
            Self::Module { kind, .. } => kind,
        }
    }
}

/// The confirmation's text: it names the account the send goes out as.
pub(super) fn confirm_text(label: &str) -> String {
    format!("Send as {label}? composer.confirm_send asks before this account sends.")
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
        // Sending from a preview keeps it (D99).
        self.keep_preview(panel, cx);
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
            } => Command::React {
                send_as,
                room,
                row,
                target,
                key,
                confirmed: pooled,
                done,
            },
            PendingSend::Attachment {
                item,
                caption,
                keep_name,
                confirmed,
            } => Command::SendAttachment {
                send_as,
                room,
                send: AttachmentSend {
                    item,
                    caption,
                    keep_name,
                    confirmed,
                },
                done,
            },
            // Carried out above.
            PendingSend::Change { .. } | PendingSend::Module { .. } => return,
        };
        if model.handle.command(command).is_err() {
            self.give_back(panel, &pending, cx);
            self.status = Some("Refused: the account has stopped".into());
            cx.notify();
            return;
        }
        if matches!(pending, PendingSend::Text { .. }) {
            self.timeline_ui.entry(panel).or_default().sending = true;
        }
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.in_place(cx, |this, window, cx| {
                let outcome = outcome.unwrap_or(Err(SendError::Gone));
                this.sent(panel, pending, outcome, window, cx);
            });
        })
        .detach();
    }

    /// Carries out the actor's answer to a send: clears the draft once the
    /// message is queued, keeps the send for a confirmation unless another
    /// waits there (D70), and otherwise says why it failed, with the reply
    /// target set again.
    fn sent(
        &mut self,
        panel: u64,
        pending: PendingSend,
        outcome: Result<(), SendError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if matches!(pending, PendingSend::Text { .. }) {
            self.timeline_ui.entry(panel).or_default().sending = false;
        }
        if let PendingSend::Attachment { item, .. } = pending
            && outcome.is_ok()
        {
            self.review_sent(panel, item, true, cx);
            // The dialog closed: focus goes back to the panel.
            self.sync_focus_from(panel, window, cx);
        }
        match outcome {
            Ok(()) => {
                if let PendingSend::Text { body, .. } = &pending
                    && let Some(composer) = self.composers.get(&panel).cloned()
                    && super::slash::sent_from(composer.read(cx).value().as_ref(), body)
                {
                    composer.update(cx, |state, cx| state.set_value("", window, cx));
                }
            }
            Err(SendError::ConfirmSend) => {
                let slot = &mut self.timeline_ui.entry(panel).or_default().send_confirm;
                if let Some(refused) = hold_in(slot, pending) {
                    self.give_back(panel, &refused, cx);
                    self.status = Some(SEND_WAITS.into());
                }
                // The dialog takes the keys: focus leaves the composer for
                // the panel.
                self.sync_focus_from(panel, window, cx);
            }
            Err(e) => {
                self.give_back(panel, &pending, cx);
                if matches!(pending, PendingSend::Attachment { .. }) {
                    self.sync_focus_from(panel, window, cx);
                }
                self.status = Some(StatusLine::failed(format!("Send failed: {e}")));
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Gives timeline panel `panel` back what a send that did not go out
    /// took: a reply's target, unless the panel has one again meanwhile, and
    /// the review dialog of an attachment, which can be changed again.
    fn give_back(&mut self, panel: u64, pending: &PendingSend, cx: &mut Context<'_, Self>) {
        match pending {
            PendingSend::Text {
                reply: Some(reply), ..
            } => {
                let ui = self.timeline_ui.entry(panel).or_default();
                if ui.reply_to.is_none() {
                    ui.reply_to = Some(*reply);
                }
            }
            PendingSend::Attachment { item, .. } => self.review_sent(panel, *item, false, cx),
            // An edit is still in the composer, and a deletion took nothing.
            PendingSend::Text { reply: None, .. }
            | PendingSend::React { .. }
            | PendingSend::Change { .. }
            | PendingSend::Module { .. } => {}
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
    /// stays in the composer, a reply's target is set again, and an
    /// attachment's review dialog has the keys again.
    pub(super) fn send_confirm_cancel(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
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
        self.data_revision += 1;
        cx.notify();
    }
}
