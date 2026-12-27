// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What an account did in a room that the homeserver did not take
//! ([D251](../../../../docs/architecture.md#decision-records)): a message,
//! an edit, a deletion, a reaction or a vote whose send failed.
//!
//! The SDK sends a room's requests one after another, those of its threads
//! too, so nothing written after such a request goes out until it is sent
//! again or given up. What failed on the way the account sends again by
//! itself (D320), and the bar says so; what was refused waits for the user;
//! and what takes long without having failed is said with no way out (D794).
//! It may be of a message no panel shows: the row of a deleted one is not
//! drawn, and an edited one looks edited. So every timeline and thread panel
//! of the room says it over the composer, with a button for each way out. The account finds which request it is
//! (`kyubi_matrix::account::held`).

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
};
use kyubi_core::layout::PanelId;
use kyubi_matrix::account::actor::SendError;
use kyubi_matrix::account::edits::{Change, Done};
use kyubi_matrix::account::held::{Held, What};
use kyubi_matrix::account::rows::{RowKey, SendFailure, SendState, TimelineRow};

use super::Workspace;
use super::messages_at::MessagesAt;
use super::status::StatusLine;
use crate::snapshot::UnsentSnap;
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled, spaced};

/// The two ways out for what was not sent.
pub mod actions {
    gpui::actions!(
        timeline,
        [
            /// Send again what failed and holds back the room's sends.
            SendAgain,
            /// Give up what failed and holds back the room's sends; a
            /// message is taken back after a question.
            GiveUp,
        ]
    );
}

/// The row of a [`Place`](kyubi_matrix::account::edits::Place) where the
/// actor reads none.
pub(super) const NO_ROW: RowKey = RowKey(0);

/// What was not done, and why, or that it takes long.
fn not_done(held: Held) -> String {
    let Some(why) = held.why else {
        return match held.what {
            What::Message => "A message is still on its way",
            What::Edit => "An edit is still on its way",
            What::Deletion => "A message is still being deleted",
            What::Reaction => "A reaction is still on its way",
            What::Vote => "A vote is still on its way",
            What::Unknown => "Something is still on its way",
        }
        .to_owned();
    };
    let what = match held.what {
        What::Message => "A message was not sent",
        What::Edit => "An edit was not sent",
        What::Deletion => "A message was not deleted",
        What::Reaction => "A reaction was not sent",
        What::Vote => "A vote was not sent",
        What::Unknown => "Something was not sent",
    };
    format!("{what}: {}", why.text())
}

/// What the bar says of `held`: what was not done and why, whether the
/// account tries again by itself, and that the room's other sends wait.
pub(super) fn said(held: Held) -> String {
    let next = if held.retried {
        "Kyubi keeps trying. "
    } else {
        ""
    };
    format!("{}. {next}What you write after it waits.", not_done(held))
}

/// The label of what gives it up; `None` where it is not known what it is.
fn give_up_label(what: What) -> Option<&'static str> {
    match what {
        What::Message => Some("Take back"),
        What::Edit => Some("Drop the edit"),
        What::Deletion => Some("Keep the message"),
        What::Reaction => Some("Drop the reaction"),
        What::Vote => Some("Drop the vote"),
        What::Unknown => None,
    }
}

/// What a row says of an edit or a deletion of it that the homeserver does
/// not have yet, and whether that failed.
pub(super) fn change_note(row: &TimelineRow) -> Option<(String, Option<SendFailure>)> {
    let unsent = row.source.as_ref()?.unsent?;
    let text = match (unsent.done, unsent.failed) {
        (Done::Edited, None) => "sending the edit".to_owned(),
        (Done::Deleted, None) => "deleting".to_owned(),
        (Done::Edited, Some(why)) => format!("edit not sent: {}", why.text()),
        (Done::Deleted, Some(why)) => format!("not deleted: {}", why.text()),
    };
    Some((text, unsent.failed))
}

impl Workspace {
    /// The words that give up what of `row` failed to be sent, if something
    /// did.
    pub(super) fn failed_of(row: &TimelineRow) -> Option<&'static str> {
        let what = match row.send_state {
            SendState::Failed(_) => What::Message,
            SendState::Remote | SendState::Sending | SendState::Sent => {
                let unsent = row.source.as_ref()?.unsent?;
                unsent.failed?;
                match unsent.done {
                    Done::Edited => What::Edit,
                    Done::Deleted => What::Deletion,
                }
            }
        };
        give_up_label(what)
    }

    /// What holds back the sends of the room `panel` shows.
    fn held_in(&self, panel: PanelId) -> Option<(MessagesAt, Held)> {
        let at = self.messages_at(panel)?;
        let held = self.accounts.get(at.account)?.held.get(&at.room)?;
        Some((at, *held))
    }

    /// Whether something failed that holds back the sends of the room in
    /// panel `p`.
    pub(super) fn failed_in(&self, p: u64) -> bool {
        let held = self.panel_numbered(p).and_then(|panel| self.held_in(panel));
        held.is_some_and(|(_, held)| held.why.is_some())
    }

    /// [`Self::held_in`] the focused panel, where it failed, so that it can be
    /// sent again or given up.
    fn failed_here(&self) -> Option<(MessagesAt, Held)> {
        self.held_in(self.layout.focused_panel())
            .filter(|(_, held)| held.why.is_some())
    }

    /// Whether something that failed holds back the sends of the focused
    /// panel's room.
    pub(super) fn is_held(&self) -> bool {
        self.failed_here().is_some()
    }

    /// `timeline::SendAgain`.
    pub(super) fn send_again(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((at, held)) = self.failed_here() else {
            return self.refuse("Refused: nothing here failed to be sent", cx);
        };
        if self.refuse_read_only(at.panel, cx) {
            return;
        }
        let again = Change::SendAgain { held: held.id };
        self.send_change(at, NO_ROW, again, false, window, cx);
    }

    /// `timeline::GiveUp`. A message is taken back after the question every
    /// deletion asks; anything else is dropped at once, for the messages
    /// stay as everybody else sees them.
    pub(super) fn give_up(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((at, held)) = self.failed_here() else {
            return self.refuse("Refused: nothing here failed to be sent", cx);
        };
        if held.what == What::Unknown {
            self.refuse("Refused: what failed is not known; send it again", cx);
        } else if held.what == What::Message {
            self.ask_take_back(at, held.id, window, cx);
        } else {
            // Nothing leaves, so there is nothing to confirm.
            let drop = Change::GiveUp { held: held.id };
            self.send_change(at, NO_ROW, drop, true, window, cx);
        }
    }

    /// Carries out the actor's answer to a [`Change::SendAgain`] or a
    /// [`Change::GiveUp`].
    pub(super) fn held_answered(
        &mut self,
        at: MessagesAt,
        change: Change,
        outcome: Result<(), SendError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match outcome {
            // The account says what holds the room back now.
            Ok(()) => {}
            Err(SendError::ConfirmSend) => self.hold_change(at, NO_ROW, change, window, cx),
            Err(e) => {
                let what = match change {
                    Change::GiveUp { .. } => "It was not given up",
                    _ => "It was not sent again",
                };
                self.status = Some(StatusLine::failed(format!("{what}: {e}")));
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The bar over panel `p`'s composer that says what holds back its room's
    /// sends, while something does.
    pub(super) fn render_unsent(&self, p: u64) -> Option<AnyElement> {
        let (at, held) = self.held_in(self.panel_numbered(p)?)?;
        let t = &self.tokens;
        let text = said(held);
        let color = if held.retried { t.warning } else { t.danger };
        let base = format!("kyubi.panel.{}.{p}.unsent", at.view());
        Some(
            div()
                .my(scaled(5.))
                .px(scaled(11.))
                .py(spaced(6.))
                .rounded(RADIUS_CONTROL)
                .border(OUTLINE)
                .border_color(color)
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(scaled(8.))
                .child(
                    div()
                        .id(SharedString::from(format!("unsent-{p}")))
                        .role(Role::Status)
                        .aria_label(text.clone())
                        .accessibility_id(base.clone())
                        .flex_1()
                        .min_w(scaled(180.))
                        .text_size(scaled(12.))
                        .child(text),
                )
                .children(held.why.map(|_| {
                    self.text_button(
                        p,
                        format!("{base}.send_again"),
                        "Send again",
                        true,
                        Box::new(actions::SendAgain),
                    )
                }))
                .children(
                    held.why
                        .and_then(|_| give_up_label(held.what))
                        .map(|label| {
                            self.text_button(
                                p,
                                format!("{base}.give_up"),
                                label,
                                false,
                                Box::new(actions::GiveUp),
                            )
                        }),
                )
                .into_any_element(),
        )
    }

    /// What holds back the sends of panel `p`'s room, for its snapshot.
    pub(super) fn held_snap(&self, p: u64) -> Option<UnsentSnap> {
        let (_, held) = self.held_in(self.panel_numbered(p)?)?;
        Some(UnsentSnap {
            what: held.what.name(),
            failure: held.why.map_or("none", SendFailure::name),
            retried: held.retried,
        })
    }
}
