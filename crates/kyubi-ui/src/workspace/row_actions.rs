// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a timeline panel does with its rows: the selection, reply, quote
//! and react, and the confirmation before acting on a row the key pool
//! decrypted with another account's keys (D46;
//! [accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md#acting-on-a-pooled-message)).
//!
//! Whether an action asks first is the core's `needs_confirmation`, asked
//! before anything else (KS-24), with the row's provenance from the core's
//! `row_provenance` (KS-33). The account's actor asks the core again and
//! refuses an unconfirmed reply or reaction that needs it. Which rows the
//! selection rests on is the core's `selectable` (KS-35).

use gpui::{Context, Window};
use kyubi_core::key_pool::{
    PoolResult, RowAction, RowKind, needs_confirmation, row_provenance, selectable,
};
use kyubi_core::layout::{AcctRef, OpenKind, PanelAccounts, PanelFacts, PanelRole};
use kyubi_core::navigator::Step;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::rows::{RoomKey, RowContent, RowKey, RowPool, TimelineRow};
use kyubi_matrix::storage::AcctId;

use super::{PanelKind, Workspace, move_in};

/// A timeline panel's own state beside its composer.
#[derive(Default)]
pub(super) struct TimelineUi {
    /// The selected row.
    pub(super) selected: Option<RowKey>,
    /// The row the composer's next message replies to, and whether the user
    /// confirmed acting on it.
    pub(super) reply_to: Option<(RowKey, bool)>,
    /// An action on a pooled row that waits for the user's confirmation.
    pub(super) confirm: Option<Pending>,
}

/// What the user does with a row, as the panel carries it out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Act {
    Reply,
    Quote,
    React(String),
}

impl Act {
    fn core(&self) -> RowAction {
        match self {
            Self::Reply => RowAction::Reply,
            Self::Quote => RowAction::Quote,
            Self::React(_) => RowAction::React,
        }
    }

    /// The action's name, as snapshots give it.
    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::Reply => "reply",
            Self::Quote => "quote",
            Self::React(_) => "react",
        }
    }
}

/// An action on a pooled row that waits for the user.
#[derive(Clone, Debug)]
pub(super) struct Pending {
    pub(super) act: Act,
    pub(super) row: RowKey,
    /// The account whose keys decrypted the row.
    pub(super) by: AcctId,
    /// The room in that account's interner.
    pub(super) by_room: RoomKey,
}

/// The core's form of what a row shows.
fn row_kind(content: &RowContent) -> RowKind {
    match content {
        RowContent::Message { .. } => RowKind::Message,
        RowContent::Undecryptable => RowKind::Undecryptable,
        RowContent::Other => RowKind::Other,
        RowContent::Virtual => RowKind::Virtual,
    }
}

/// The rows a timeline panel draws and selects, oldest first: those the
/// core's `selectable` takes (KS-35).
pub(super) fn listed(rows: &eyeball_im::Vector<TimelineRow>) -> Vec<&TimelineRow> {
    rows.iter()
        .filter(|r| selectable(row_kind(&r.content)))
        .collect()
}

impl Workspace {
    /// The focused panel, if it is a timeline: its raw ID, account and room.
    fn focused_timeline(&self) -> Option<(u64, usize, RoomKey)> {
        let panel = self.layout.focused_panel();
        match self.panel_kind(panel) {
            PanelKind::Timeline(account, room) => Some((panel.raw(), account, room)),
            _ => None,
        }
    }

    /// Moves the focused timeline's row selection, where the core says
    /// (NV-1 to NV-5).
    pub(super) fn step_row(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        let Some((panel, account, room)) = self.focused_timeline() else {
            return;
        };
        let keys: Vec<RowKey> = self
            .accounts
            .get(account)
            .and_then(|m| m.timelines.get(&room))
            .map_or_else(Vec::new, |rows| {
                listed(rows).iter().map(|r| r.key).collect()
            });
        let ui = self.timeline_ui.entry(panel).or_default();
        let at = ui.selected.and_then(|s| keys.iter().position(|k| *k == s));
        ui.selected = move_in(at, keys.len(), step).and_then(|i| keys.get(i).copied());
        self.data_revision += 1;
        cx.notify();
    }

    /// Starts `act` on the focused timeline's selected row: at once on the
    /// account's own row, or after the confirmation on a pooled one.
    pub(super) fn row_action(&mut self, act: Act, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((panel, account, room)) = self.focused_timeline() else {
            return;
        };
        let selected = self.timeline_ui.get(&panel).and_then(|u| u.selected);
        let row = selected.and_then(|s| {
            self.accounts
                .get(account)?
                .timelines
                .get(&room)?
                .iter()
                .find(|r| r.key == s)
                .cloned()
        });
        let Some(row) = row else {
            self.status = Some("Refused: no row selected".into());
            cx.notify();
            return;
        };
        // What the row carries, as the core's facts: a mark from the pool
        // means the account's own client still holds the row as
        // undecryptable.
        let (own_undecryptable, result, by) = match row.pool {
            Some(RowPool::Shown { by, room }) => (true, PoolResult::Shown, Some((by, room))),
            Some(RowPool::Hidden { .. }) => (true, PoolResult::Hidden, None),
            None => (
                row.content == RowContent::Undecryptable,
                PoolResult::Nothing,
                None,
            ),
        };
        let provenance = row_provenance(own_undecryptable, result);
        if needs_confirmation(act.core(), provenance) {
            if let Some((by, by_room)) = by {
                self.timeline_ui.entry(panel).or_default().confirm = Some(Pending {
                    act,
                    row: row.key,
                    by,
                    by_room,
                });
            }
            self.data_revision += 1;
            cx.notify();
            return;
        }
        self.carry_out(panel, account, room, act, &row, false, window, cx);
    }

    /// Goes on with the action that waits for the user, as this account.
    pub(super) fn confirm_continue(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((panel, account, room)) = self.focused_timeline() else {
            return;
        };
        let Some(pending) = self
            .timeline_ui
            .get_mut(&panel)
            .and_then(|u| u.confirm.take())
        else {
            return;
        };
        let row = self
            .accounts
            .get(account)
            .and_then(|m| m.timelines.get(&room))
            .and_then(|rows| rows.iter().find(|r| r.key == pending.row).cloned());
        if let Some(row) = row {
            self.carry_out(panel, account, room, pending.act, &row, true, window, cx);
        }
    }

    /// Drops the action that waits for the user.
    pub(super) fn confirm_cancel(&mut self, cx: &mut Context<'_, Self>) {
        if let Some((panel, ..)) = self.focused_timeline()
            && let Some(ui) = self.timeline_ui.get_mut(&panel)
        {
            ui.confirm = None;
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Opens the room in the decrypting account's context instead, beside
    /// this panel, where acting on the row needs no confirmation.
    pub(super) fn confirm_open_in_decrypter(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((panel, ..)) = self.focused_timeline() else {
            return;
        };
        let Some(pending) = self
            .timeline_ui
            .get_mut(&panel)
            .and_then(|u| u.confirm.take())
        else {
            return;
        };
        let Some(account) = self.accounts.iter().position(|a| a.acct == pending.by) else {
            self.status = Some("Refused: the decrypting account is not in this window".into());
            cx.notify();
            return;
        };
        let context = self.timeline_context(account, pending.by_room);
        let Ok(raw) = u32::try_from(account + 1) else {
            return;
        };
        let facts = PanelFacts {
            context,
            role: PanelRole::Timeline,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: true,
        };
        let from = self.layout.focused_panel();
        self.edit(window, cx, |l| {
            l.open(
                from,
                facts,
                OpenKind::Beside(
                    kyubi_core::layout::Axis::Horizontal,
                    kyubi_core::layout::Side::After,
                ),
            )
        });
        if let Some(model) = self.accounts.get(account) {
            let _sent = model.handle.command(Command::OpenTimeline {
                room: pending.by_room,
            });
        }
    }

    /// Carries out `act` on `row` through the panel's account.
    #[expect(
        clippy::too_many_arguments,
        reason = "the panel, its context and the action, each needed once"
    )]
    fn carry_out(
        &mut self,
        panel: u64,
        account: usize,
        room: RoomKey,
        act: Act,
        row: &TimelineRow,
        confirmed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match act {
            Act::Reply => {
                self.timeline_ui.entry(panel).or_default().reply_to = Some((row.key, confirmed));
                self.focus_composer(window, cx);
            }
            Act::Quote => {
                let text = match &row.content {
                    RowContent::Message { body } => body.clone(),
                    _ => String::new(),
                };
                let quoted = text.lines().fold(String::new(), |mut q, line| {
                    q.push_str("> ");
                    q.push_str(line);
                    q.push('\n');
                    q
                });
                if let Some(composer) = self.composers.get(&panel).cloned() {
                    let draft = composer.read(cx).value().to_string();
                    composer.update(cx, |state, cx| {
                        state.set_value(format!("{quoted}\n{draft}"), window, cx);
                    });
                }
                self.focus_composer(window, cx);
            }
            Act::React(key) => {
                let Some(model) = self.accounts.get(account) else {
                    return;
                };
                let (done, answer) = kyubi_matrix::account::actor::send_reply();
                let command = Command::React {
                    room,
                    row: row.key,
                    key,
                    confirmed,
                    done,
                };
                if model.handle.command(command).is_err() {
                    self.status = Some("Refused: the account has stopped".into());
                } else {
                    cx.spawn(async move |this, cx| {
                        let outcome = answer.await;
                        let _updated = this.update(cx, |this, cx| {
                            if !matches!(outcome, Ok(Ok(()))) {
                                this.status = Some("Reaction failed".into());
                            }
                            this.data_revision += 1;
                            cx.notify();
                        });
                    })
                    .detach();
                }
            }
        }
        self.data_revision += 1;
        cx.notify();
    }
}

/// The shared-key badge of a row decrypted with `label`'s keys
/// (accounts-and-crypto.md, What a pooled row shows).
pub(super) fn badge_text(label: &str) -> String {
    format!("Decrypted with keys from your account {label}")
}

/// What a row says when the key pool decrypted it but the account's trust
/// setting hides it (KS-22).
pub(super) fn hidden_text(label: &str) -> String {
    format!("Account {label} could decrypt this message, but this account's trust setting hides it")
}

/// What an undecryptable row says.
pub(super) const UNDECRYPTABLE_TEXT: &str = "Unable to decrypt this message";

/// The confirmation's text: the risk D46 names.
pub(super) fn confirm_text(act: &Act, this: &str, by: &str) -> String {
    let what = match act {
        Act::Reply => "Reply to",
        Act::Quote => "Quote",
        Act::React(_) => "React to",
    };
    format!(
        "{what} a message decrypted with keys from {by}? The room's members and servers will see \
         {this} respond to a message it had no key for, which can link the two accounts."
    )
}

impl Workspace {
    /// The place on the rail (from 1) and label of the account `by`, as
    /// this window shows it.
    pub(super) fn decrypter(&self, by: AcctId) -> (Option<usize>, String) {
        self.accounts.iter().position(|a| a.acct == by).map_or_else(
            || (None, "another account".to_owned()),
            |i| {
                (
                    Some(i + 1),
                    self.accounts
                        .get(i)
                        .map_or_else(String::new, |a| a.label.clone()),
                )
            },
        )
    }
}
