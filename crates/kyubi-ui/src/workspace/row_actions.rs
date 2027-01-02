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
use kyubi_core::gate::Resolution;
use kyubi_core::key_pool::{
    OwnDecryption, PoolResult, Provenance, RowAction, RowKind, UtdReason, needs_confirmation,
    row_provenance, selectable,
};
use kyubi_core::layout::{AcctRef, OpenKind, PanelAccounts, PanelFacts, PanelRole};
use kyubi_core::renderer::{UnsupportedEvents, fallback_kind};
use kyubi_feature_api::ModuleId;
use kyubi_feature_api::dispatch::Choice;
use kyubi_feature_api::registry::Modules;
use kyubi_matrix::account::reporting::Subject;
use kyubi_matrix::account::rows::{RoomKey, RowContent, RowKey, RowPool, TimelineRow};
use kyubi_matrix::account::send_as::Target;
use kyubi_matrix::storage::AcctId;

use super::drafts::ReplyTo;
use super::page_turns::AskedBy;
use super::send_as::{PendingSend, SendNumber};
use super::several_messages::MessageAct;
use super::status::StatusLine;
use super::{PanelKind, Workspace};
use crate::accounts::Reader;
use crate::clipboard;

/// Why `row` is not answered, where it is no message (D1031) or one that was
/// deleted (D1033).
pub(super) fn no_message(row: &TimelineRow) -> Option<&'static str> {
    match &row.content {
        RowContent::Change(change) if change.is_deleted_message() => {
            Some("Refused: that message was deleted")
        }
        RowContent::Change(_) => Some("Refused: that is a change of the room, not a message"),
        _ => None,
    }
}

/// A timeline panel's own state beside its composer.
#[derive(Default)]
pub(super) struct TimelineUi {
    /// The selected row.
    pub(super) selected: Option<RowKey>,
    /// The row that was selected before `escape` in the composer or a jump
    /// to an end chose another, for `timeline::ReturnToRow` (D863).
    pub(super) earlier: Option<RowKey>,
    /// Whom the panel asks about before it blocks them, for what their
    /// changed identity (D1301).
    pub(super) identity: Option<super::identity_notice::BlockAsk>,
    /// Where the pointer is among the rows.
    pub(super) pointed: Pointed,
    /// The row the composer's next message replies to, whether the user
    /// confirmed acting on it, and the context of the panel it was selected
    /// in (the send-as check's relation, SA-5).
    pub(super) reply_to: Option<ReplyTo>,
    /// A send that waits for the confirmation `writing.composer.confirm_send` asks
    /// for (`send_as.rs`).
    pub(super) send_confirm: Option<PendingSend>,
    /// The sends from the panel whose answer has not come (`send_as.rs`).
    pub(super) sends: Vec<SendNumber>,
    /// An action on a pooled row that waits for the user's confirmation.
    pub(super) confirm: Option<Pending>,
    /// A link's question that waits for the user (`link_opener.rs`).
    pub(super) link: Option<super::link_opener::LinkAsk>,
    /// The open card about the selected row: who reacted to it, its emoji or
    /// who has read up to it (`who_reacted.rs`, D267, D514, D704).
    pub(super) card: Option<super::who_reacted::Card>,
    /// The drawings whose code is shown in their place, by row and place among
    /// the row's (`timeline::ToggleDrawing`, D932).
    pub(super) codes: std::collections::HashSet<(RowKey, usize)>,
    /// The rows whose spoilers are revealed (`timeline::ToggleSpoilers`).
    pub(super) spoilers: std::collections::HashSet<RowKey>,
    /// The `details` blocks shown open, by row and place among the row's
    /// `details` (`timeline::ToggleDetails`, D139).
    pub(super) details: std::collections::HashSet<(RowKey, usize)>,
    /// The ticked rows (`message_ticks.rs`, D1011).
    pub(super) ticks: super::message_ticks::MessageTicks,
}

impl TimelineUi {
    /// Whether nothing in it waits for the user or for an answer, so that
    /// nothing is lost with it but a selection. The draft and the message it
    /// answers are the room's (D412).
    pub(super) const fn is_idle(&self) -> bool {
        self.send_confirm.is_none()
            && self.confirm.is_none()
            && self.link.is_none()
            && self.sends.is_empty()
    }

    /// Whether it asks about sending the draft.
    pub(super) const fn asks_to_send(&self) -> bool {
        matches!(
            self.send_confirm,
            Some(PendingSend::Text { .. } | PendingSend::Long { .. } | PendingSend::ToBot(_))
        )
    }
}

/// Where the pointer is among a timeline panel's rows. The buttons lie over
/// their row and take the pointer from it, so the pointer is on the row or
/// on its buttons, never on both, and leaving one for the other is not
/// leaving the message.
#[derive(Clone, Copy, Default)]
pub(super) struct Pointed {
    row: Option<RowKey>,
    buttons: Option<RowKey>,
}

/// What of a message the pointer reached or left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PointedAt {
    Row,
    Buttons,
}

impl Pointed {
    /// The message the pointer is at.
    pub(super) fn message(self) -> Option<RowKey> {
        self.buttons.or(self.row)
    }

    /// Whether the pointer is on the buttons of message `key`.
    pub(super) fn at_buttons(self, key: RowKey) -> bool {
        self.buttons == Some(key)
    }

    /// The pointer reached `at` of message `key` (`over`) or left it.
    /// Whether another message is pointed at now.
    ///
    /// Reaching a row forgets another row's buttons: buttons that are gone
    /// before the pointer leaves them, with their row scrolled away, never
    /// say so.
    pub(super) fn moved(&mut self, at: PointedAt, key: RowKey, over: bool) -> bool {
        let before = self.message();
        let slot = match at {
            PointedAt::Row => &mut self.row,
            PointedAt::Buttons => &mut self.buttons,
        };
        if over {
            *slot = Some(key);
        } else if *slot == Some(key) {
            *slot = None;
        }
        if over && at == PointedAt::Row && self.buttons != Some(key) {
            self.buttons = None;
        }
        self.message() != before
    }
}

/// What the user does with a row, as the panel carries it out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Act {
    Reply,
    Quote,
    React(String),
    /// `pins::Pin` (D56).
    Pin,
    /// `pins::Unpin`.
    Unpin,
    /// `reporting::ReportEvent`, or `ReportUser` for the row's sender: opens
    /// the report dialog (D56).
    Report {
        /// Whether the report is of the row's sender.
        sender: bool,
    },
    /// `threads::Open` on the row: opens the thread it belongs to, whose
    /// panel replies to its root, so it asks first as a reply does (KS-24).
    OpenThread,
}

impl Pending {
    /// The accounts whose keys decrypted what it is about.
    pub(super) fn decrypted_by(&self) -> Vec<AcctId> {
        std::iter::once(&self.by)
            .chain(&self.others)
            .copied()
            .collect()
    }
}

impl Act {
    fn core(&self) -> RowAction {
        match self {
            // A thread panel replies to the row it opens from.
            Self::Reply | Self::OpenThread => RowAction::Reply,
            Self::Quote => RowAction::Quote,
            Self::React(_) => RowAction::React,
            Self::Pin => RowAction::Pin,
            Self::Unpin => RowAction::Unpin,
            Self::Report { .. } => RowAction::Report,
        }
    }

    /// The action's name, as snapshots give it.
    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::Reply => "reply",
            Self::Quote => "quote",
            Self::React(_) => "react",
            Self::Pin => "pin",
            Self::Unpin => "unpin",
            Self::Report { .. } => "report",
            Self::OpenThread => "open_thread",
        }
    }
}

/// An action on a pooled row that waits for the user.
#[derive(Clone, Debug)]
pub(super) struct Pending {
    pub(super) act: Act,
    pub(super) row: RowKey,
    /// The rows of an act on several (D1011), this one among them; none for
    /// one on this row alone.
    pub(super) several: Vec<RowKey>,
    /// The account whose keys decrypted the row.
    pub(super) by: AcctId,
    /// The room in that account's interner.
    pub(super) by_room: RoomKey,
    /// The other accounts whose keys decrypted messages of an act on
    /// several, each once.
    pub(super) others: Vec<AcctId>,
}

/// Which client decrypted a row, by the core's `row_provenance` (KS-33), and
/// for a row another account's key decrypted, that account and the room in
/// its interner.
pub(super) fn provenance(row: &TimelineRow) -> (Provenance, Option<(AcctId, RoomKey)>) {
    // What the row carries, as the core's facts. The actor marks a row
    // from the pool only where the core's `row_standing` stands it as
    // pooled or hidden, which it does only while the account's own
    // client is known to lack the row's key (KS-33): a missing session
    // stands for that answer. A row with no mark shows as the client
    // holds it: an undecryptable one has no answer the panel knows.
    let (own, result, by) = match row.pool {
        Some(RowPool::Shown { by, room, .. }) => (
            OwnDecryption::Failed(UtdReason::MissingSession),
            PoolResult::Shown,
            Some((by, room)),
        ),
        Some(RowPool::Hidden { .. }) => (
            OwnDecryption::Failed(UtdReason::MissingSession),
            PoolResult::Hidden,
            None,
        ),
        None if row.content == RowContent::Undecryptable => {
            (OwnDecryption::Unknown, PoolResult::Nothing, None)
        }
        None => (OwnDecryption::Decrypted, PoolResult::Nothing, None),
    };
    (row_provenance(own, result), by)
}

/// How a view draws the rows the core timeline does not draw itself.
#[derive(Clone, Copy)]
pub(crate) enum Dispatched<'a> {
    /// A timeline panel: a module's renderer or the generic fallback, as
    /// the core chooses for the room's resolutions and the resolved
    /// `messages.timeline.unsupported_events`.
    Chosen {
        /// The frozen modules.
        modules: &'a Modules,
        /// The room's resolutions.
        resolutions: &'a [(ModuleId, Resolution)],
        /// The resolved `messages.timeline.unsupported_events`.
        setting: UnsupportedEvents,
    },
    /// A view that draws none of them, such as a thread panel whose
    /// account has no model.
    NotDrawn,
}

/// The core's form of what a row shows (KS-35). A row the core timeline
/// does not draw itself is a module's row when the core chose a renderer
/// for it, and otherwise what the core's `fallback_kind` makes of the
/// fallback's row (RN-10): a row nothing draws when the fallback hides it.
pub(super) fn row_kind(row: &TimelineRow, dispatched: Dispatched<'_>) -> RowKind {
    match &row.content {
        RowContent::Message { .. } => RowKind::Message,
        RowContent::Undecryptable => RowKind::Undecryptable,
        RowContent::Other => RowKind::Other,
        RowContent::Virtual(_) => RowKind::Virtual,
        // Where a change that no module draws stands is asked for the whole
        // list, which a room's timeline does (`changes.rs`, D1030).
        RowContent::Change(_) => match dispatched {
            Dispatched::Chosen {
                modules,
                resolutions,
                setting,
            } if matches!(
                modules.choose(row, resolutions, setting),
                Some(Choice::Renderer { .. })
            ) =>
            {
                RowKind::Module
            }
            _ => RowKind::Undrawn,
        },
        RowContent::Typed { .. }
        | RowContent::OtherMessageLike { .. }
        | RowContent::UnknownMsgType { .. } => match dispatched {
            Dispatched::NotDrawn => RowKind::Undrawn,
            Dispatched::Chosen {
                modules,
                resolutions,
                setting,
            } => match modules.choose(row, resolutions, setting) {
                Some(Choice::Renderer { .. }) => RowKind::Module,
                Some(Choice::Fallback(fallback)) => fallback_kind(fallback.row),
                // `choose` answers for every row of these shapes.
                None => RowKind::Undrawn,
            },
        },
    }
}

/// The frozen modules, or none where no module set is installed (a view
/// test): the generic fallback then draws every dispatched row.
pub(super) fn modules_or_none(cx: &gpui::App) -> std::rc::Rc<Modules> {
    cx.try_global::<crate::features::ModulesGlobal>()
        .map_or_else(
            || std::rc::Rc::new(Modules::freeze(std::iter::empty())),
            |global| std::rc::Rc::clone(&global.0),
        )
}

/// Whether the selection rests on a row: the core's `selectable` (KS-35).
pub(crate) fn is_listed(row: &TimelineRow, dispatched: Dispatched<'_>) -> bool {
    selectable(row_kind(row, dispatched))
}

/// The rows a view selects, oldest first: those the core's `selectable`
/// takes (KS-35).
pub(super) fn listed<'r>(
    rows: &'r eyeball_im::Vector<TimelineRow>,
    dispatched: Dispatched<'_>,
) -> Vec<&'r TimelineRow> {
    rows.iter().filter(|r| is_listed(r, dispatched)).collect()
}

impl Workspace {
    /// The focused panel, if it is a timeline: its raw ID, account and room.
    pub(super) fn focused_timeline(&self) -> Option<(u64, usize, RoomKey)> {
        let panel = self.layout.focused_panel();
        match self.panel_kind(panel) {
            PanelKind::Timeline(account, room) => Some((panel.raw(), account, room)),
            _ => None,
        }
    }

    /// `timeline::SelectRow`: selects the focused timeline's row `row`, by
    /// its interned key, where the core finds a row of it the selection may
    /// rest on (TL-4), as `j` and `k` move the selection.
    pub(super) fn select_row(&mut self, row: u64, cx: &mut Context<'_, Self>) {
        if self.focused_timeline().is_none() {
            self.status = Some("Refused: go to a room first".into());
            cx.notify();
            return;
        }
        let panel = self.layout.focused_panel();
        if self.select_key(panel, RowKey(row), AskedBy::Press, cx) {
            self.leave_pinned(panel);
            self.status = None;
        } else {
            // What a press does next is for that message, so it finds none
            // selected rather than the one before (B615).
            self.timeline_ui.entry(panel.raw()).or_default().selected = None;
            self.status = Some("Refused: that message is not here any more".into());
        }
        cx.notify();
    }

    /// Starts `act` on the focused timeline's selected row: at once on the
    /// account's own row, or after the confirmation on a pooled one.
    pub(super) fn row_action(&mut self, act: Act, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((panel, account, room)) = self.focused_timeline() else {
            return;
        };
        let Some(row) = self.chosen_row(cx) else {
            return;
        };
        self.act_on((panel, account, room), act, &row, window, cx);
    }

    /// Carries out `act` on `row` of the focused timeline, or asks first.
    pub(super) fn act_on(
        &mut self,
        (panel, account, room): (u64, usize, RoomKey),
        act: Act,
        row: &TimelineRow,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // The actor would refuse it, once a question or a dialog was answered.
        if matches!(
            act,
            Act::Reply | Act::Quote | Act::React(_) | Act::Pin | Act::Unpin
        ) && self.refuse_read_only(self.layout.focused_panel(), cx)
        {
            return;
        }
        // Nobody wrote it to be answered.
        if let Some(why) = no_message(row)
            && !matches!(act, Act::Report { .. })
        {
            self.status = Some(why.into());
            self.data_revision += 1;
            cx.notify();
            return;
        }
        if self.asks_first(panel, &act, row) {
            self.data_revision += 1;
            cx.notify();
            return;
        }
        self.carry_out(panel, account, room, act, row, false, window, cx);
    }

    /// The focused timeline's selected row.
    pub(super) fn selected_row(&self) -> Option<&TimelineRow> {
        let (panel, account, room) = self.focused_timeline()?;
        let selected = self.timeline_ui.get(&panel)?.selected?;
        self.accounts
            .get(account)?
            .timelines
            .get(&room)?
            .iter()
            .find(|r| r.key == selected)
    }

    /// [`Self::selected_row`], or none, with the reason in the status line.
    pub(super) fn chosen_row(&mut self, cx: &mut Context<'_, Self>) -> Option<TimelineRow> {
        let row = self.selected_row().cloned();
        if row.is_none() {
            self.status = Some("Refused: select a message first".into());
            cx.notify();
        }
        row
    }

    /// `timeline::CopyText`: puts the selected message's text on the
    /// clipboard, with its spoilers masked as a quote has them, or the
    /// selected text where that takes in some of the message (D207), with
    /// its formatting beside it unless a plain copy was asked for (D1330).
    pub(super) fn copy_text(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.act_on_ticked(MessageAct::Copy, window, cx) {
            return;
        }
        // From a thread panel too, whose rows are the thread's.
        let focused = self.focused_message().map(|(_, row)| row.clone());
        let Some(row) = focused.or_else(|| self.chosen_row(cx)) else {
            return;
        };
        let panel = self.layout.focused_panel().raw();
        if let Some(selected) = self.selected_in(panel, row.key, window, cx) {
            self.copied_selection(panel, &selected, cx);
            return;
        }
        self.status = Some(match &row.content {
            RowContent::Message { body, .. } => {
                let text = self.masked_body(&row, body);
                let html = (!self.plain_copy)
                    .then(|| self.formatted_row(&row))
                    .flatten();
                let from = self.focused_origin();
                let copied = clipboard::copy_formatted(&text, html.as_deref(), from.as_ref(), cx);
                StatusLine::copied("Message", copied)
            }
            _ => "Refused: the selected message has no text to copy".into(),
        });
        cx.notify();
    }

    /// Whether `act` on `row` waits for the user's confirmation, which the
    /// core decides (`needs_confirmation`, KS-24; D46, D56). When it does,
    /// the panel's confirmation is set, and `confirm_continue` carries the
    /// action out.
    pub(super) fn asks_first(&mut self, panel: u64, act: &Act, row: &TimelineRow) -> bool {
        let (provenance, by) = provenance(row);
        if !needs_confirmation(act.core(), provenance) {
            return false;
        }
        if let Some((by, by_room)) = by {
            self.timeline_ui.entry(panel).or_default().confirm = Some(Pending {
                act: act.clone(),
                row: row.key,
                several: Vec::new(),
                by,
                by_room,
                others: Vec::new(),
            });
        }
        true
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
        // The draft still answers a message its timeline has not loaded: the
        // next send of it carries the user's word (D692).
        if matches!(pending.act, Act::Reply)
            && self
                .drafts
                .confirm_quote(account, super::send_as::whole(room), pending.row)
        {
            self.focus_composer(window, cx);
            self.data_revision += 1;
            cx.notify();
            return;
        }
        if !pending.several.is_empty() {
            self.carry_out_several(
                (panel, account, room),
                &pending.act,
                &pending.several,
                true,
                window,
                cx,
            );
            return;
        }
        let row = self
            .accounts
            .get(account)
            .and_then(|m| m.timelines.get(&room))
            .and_then(|rows| rows.iter().find(|r| r.key == pending.row).cloned());
        if let Some(row) = row {
            self.carry_out(panel, account, room, pending.act, &row, true, window, cx);
        }
    }

    /// Has `act` done to the messages `rows` of `place`, or asks first, once
    /// for them all, where the key pool decrypted any (D46, D56).
    pub(super) fn act_on_several(
        &mut self,
        place: (u64, usize, RoomKey),
        act: &Act,
        rows: &[TimelineRow],
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if matches!(act, Act::React(_) | Act::Pin | Act::Unpin)
            && self.refuse_read_only(self.layout.focused_panel(), cx)
        {
            return;
        }
        let keys: Vec<RowKey> = rows.iter().map(|row| row.key).collect();
        for row in rows {
            if self.asks_first(place.0, act, row) {
                let by = rows.iter().filter_map(|row| {
                    let (whose, by) = provenance(row);
                    needs_confirmation(act.core(), whose).then_some(by?.0)
                });
                let by: Vec<AcctId> = by.collect();
                let ui = self.timeline_ui.entry(place.0).or_default();
                if let Some(pending) = &mut ui.confirm {
                    pending.several = keys;
                    for acct in by {
                        if acct != pending.by && !pending.others.contains(&acct) {
                            pending.others.push(acct);
                        }
                    }
                }
                self.data_revision += 1;
                cx.notify();
                return;
            }
        }
        self.carry_out_several(place, act, &keys, false, window, cx);
    }

    /// Carries out `act` on `rows`, which the user confirmed where one of
    /// them asks for it.
    fn carry_out_several(
        &mut self,
        (panel, account, room): (u64, usize, RoomKey),
        act: &Act,
        rows: &[RowKey],
        confirmed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match act {
            Act::Pin | Act::Unpin => {
                let pin = *act == Act::Pin;
                if let Err(e) = self.send_pin(pin, account, room, rows.to_vec(), confirmed, cx) {
                    self.status = Some(format!("Refused: {e}").into());
                }
            }
            Act::React(key) => {
                self.send_reactions((panel, account, room), key, rows, confirmed, window, cx);
            }
            Act::Report { .. } => {
                self.open_several_report((panel, account, room), rows, confirmed, window, cx);
            }
            // Each is about one message.
            Act::Reply | Act::Quote | Act::OpenThread => {}
        }
        self.data_revision += 1;
        cx.notify();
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
        let Some(account) = self
            .accounts
            .iter()
            .position(|a| !a.removed && a.acct == pending.by)
        else {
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
        let opened = self.edited(window, cx, |l| {
            l.open(
                from,
                facts,
                OpenKind::Beside(
                    kyubi_core::layout::Axis::Horizontal,
                    kyubi_core::layout::Side::After,
                ),
            )
        });
        if opened.is_some() {
            self.ask_timeline_by(account, pending.by_room, AskedBy::Press, cx);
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
                let Some(model) = self.accounts.get(account) else {
                    return;
                };
                let target = Target {
                    acct: model.acct,
                    room,
                };
                let new = self.new_reply_notifies(account, room);
                let reply_to = &mut self.timeline_ui.entry(panel).or_default().reply_to;
                // The bell stays as it was turned where the message is the
                // same: the confirmation may come after that.
                let same = reply_to.filter(|reply| reply.row == row.key);
                *reply_to = Some(ReplyTo {
                    row: row.key,
                    confirmed,
                    target,
                    notify: same.map_or(new, |reply| reply.notify),
                });
                self.focus_composer(window, cx);
            }
            Act::Quote => {
                // A quote is sent, so it never takes a spoiler's text, even
                // one this panel has revealed.
                let text = match &row.content {
                    RowContent::Message { body, .. } => self.masked_body(row, body),
                    _ => String::new(),
                };
                let quoted = text.lines().fold(String::new(), |mut q, line| {
                    q.push_str("> ");
                    q.push_str(line);
                    q.push('\n');
                    q
                });
                if let Some(composer) = self.composers.get(&panel).cloned() {
                    let draft = self.draft_in(&composer, account, cx);
                    let draft = super::draft_text::behind(&format!("{quoted}\n"), draft);
                    self.put_draft(&composer, account, &draft, window, cx);
                    // A draft keeps the panel, and this one was not typed.
                    self.keep_used(panel, cx);
                }
                self.focus_composer(window, cx);
            }
            Act::React(key) => {
                let Some(model) = self.accounts.get(account) else {
                    return;
                };
                let pending = PendingSend::React {
                    row: row.key,
                    key,
                    pooled: confirmed,
                    several: None,
                    target: Target {
                        acct: model.acct,
                        room,
                    },
                };
                self.dispatch_send(panel, account, room, pending, false, window, cx);
            }
            Act::Pin | Act::Unpin => {
                let pin = act == Act::Pin;
                if let Err(e) = self.send_pin(pin, account, room, vec![row.key], confirmed, cx) {
                    self.status = Some(format!("Refused: {e}").into());
                }
            }
            Act::Report { sender } => {
                let subject = if sender {
                    Subject::Sender(row.key)
                } else {
                    Subject::Event(row.key)
                };
                self.open_report_dialog(subject, panel, account, room, confirmed, window, cx);
            }
            Act::OpenThread => {
                let from = self.layout.panels().into_iter().find(|p| p.raw() == panel);
                if let Some(from) = from
                    && self
                        .resolve_and_open_thread(
                            from, account, room, row.key, confirmed, window, cx,
                        )
                        .is_err()
                {
                    self.status = Some("Refused: the account is not connected".into());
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

/// What an undecryptable row says when nothing says why.
const UNDECRYPTABLE_TEXT: &str = "Unable to decrypt this message";

/// What an undecryptable row says: why, as matrix-sdk-ui guesses it
/// (`RowSource::utd`), so a key still to come, a key the sender withheld
/// and a message the account's own `security.encryption.receive_from` refused read
/// apart.
pub(crate) fn undecryptable_text(row: &TimelineRow) -> String {
    use kyubi_matrix::account::rows::Utd;
    let why = match row.source.as_deref().and_then(|s| s.utd) {
        None => return UNDECRYPTABLE_TEXT.to_owned(),
        Some(Utd::KeyMissing) => "Waiting for this message's key",
        Some(Utd::SentBeforeJoined) => {
            "Sent before this account joined the room, so it has no key; a member who can read it may share the key (/sharehistory in Kyubi)"
        }
        Some(Utd::HistoryWithoutBackup) => {
            "Sent before this device existed, and there is no key backup to read it from"
        }
        Some(Utd::HistoryOnUnverifiedDevice) => {
            "Sent before this device existed; verify this device to read it from the key backup"
        }
        Some(Utd::WithheldForThisDevice) => {
            "The sender withheld the key: this device does not meet their trust settings"
        }
        Some(Utd::WithheldBySender) => "The sender withheld the key, or could not send it",
        Some(Utd::RefusedUnsignedDevice) => {
            "Not decrypted by this account's trust setting (security.encryption.receive_from): the sender's device is not signed by its owner"
        }
        Some(Utd::RefusedUnknownDevice) => {
            "Not decrypted by this account's trust setting (security.encryption.receive_from): the sender's device is not known"
        }
        Some(Utd::RefusedIdentityChanged) => {
            "Not decrypted by this account's trust setting (security.encryption.receive_from): the sender's identity changed since it was verified"
        }
        Some(Utd::RefusedByTrust) => {
            "Not decrypted by this account's trust setting (security.encryption.receive_from): the sender's device does not meet it"
        }
        Some(Utd::Malformed) => "Unable to decrypt this message: it is malformed",
    };
    why.to_owned()
}

/// The confirmation's text: the risk D46 names, and for a pin or a report
/// the one D56 names. An act on `several` messages names how many.
pub(super) fn confirm_text(act: &Act, several: usize, this: &str, by: &str) -> String {
    let (what, seen) = match act {
        Act::Reply => ("Reply to", None),
        Act::OpenThread => ("Open a thread to reply to", None),
        Act::Quote => ("Quote", None),
        Act::React(_) => ("React to", None),
        Act::Pin => (
            "Pin",
            Some("The room's members and servers will see {this} pin"),
        ),
        Act::Unpin => (
            "Unpin",
            Some("The room's members and servers will see {this} unpin"),
        ),
        Act::Report { sender: false } => (
            "Report",
            Some("Your homeserver's administrators will see {this} report"),
        ),
        Act::Report { sender: true } => (
            "Report the sender of",
            Some("Your homeserver's administrators will see {this} report someone by"),
        ),
    };
    let seen = seen.map_or_else(
        || format!("The room's members and servers will see {this} respond to"),
        |text| text.replace("{this}", this),
    );
    if several > 1 {
        return format!(
            "{what} {several} messages, some of them decrypted with keys from {by}? {seen} \
             messages it had no key for, which can link the accounts."
        );
    }
    format!(
        "{what} a message decrypted with keys from {by}? {seen} a message it had no key for, \
         which can link the two accounts."
    )
}

impl Workspace {
    /// The names of the accounts `all`, whose keys decrypted something, as
    /// `reader` knows them.
    pub(super) fn decrypters(&self, reader: Reader, all: &[AcctId]) -> String {
        let mut names: Vec<String> = Vec::new();
        for by in all {
            let (_, name) = self.decrypter(reader, *by);
            if !names.contains(&name) {
                names.push(name);
            }
        }
        match names.split_last() {
            Some((last, [])) => last.clone(),
            Some((last, first)) => format!("{} and {last}", first.join(", ")),
            None => String::new(),
        }
    }

    /// The place on the rail (from 1) and name of the account `by`, as
    /// `reader` knows it.
    pub(super) fn decrypter(&self, reader: Reader, by: AcctId) -> (Option<usize>, String) {
        self.accounts
            .iter()
            .position(|a| !a.removed && a.acct == by)
            .map_or_else(
                || (None, "another account".to_owned()),
                |i| {
                    (
                        Some(i + 1),
                        self.accounts
                            .get(i)
                            .map_or_else(String::new, |a| a.name(reader).to_owned()),
                    )
                },
            )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use kyubi_matrix::account::edits::Replaces;
    use kyubi_matrix::account::rows::{RowSource, Shield, Utd};

    use super::{UNDECRYPTABLE_TEXT, undecryptable_text};

    /// An undecryptable row says why (`RowSource::utd`): every cause reads
    /// apart, a refusal names `security.encryption.receive_from`, and a row with no
    /// cause known says the plain text.
    #[test]
    fn an_undecryptable_row_says_why() {
        let row = |utd| {
            let mut row = super::super::view_tests::message_row(1, false);
            row.source = Some(Arc::new(RowSource {
                original: None,
                latest_edit: None,
                encrypted: true,
                shield: Shield::None,
                shared: None,
                html: None,
                caption_html: None,
                addressed: None,
                image: None,
                file: None,
                utd,
                replaces: Replaces::Nothing,
                unsent: None,
                emoji: Arc::default(),
            }));
            row
        };
        let all = [
            Utd::KeyMissing,
            Utd::SentBeforeJoined,
            Utd::HistoryWithoutBackup,
            Utd::HistoryOnUnverifiedDevice,
            Utd::WithheldForThisDevice,
            Utd::WithheldBySender,
            Utd::RefusedUnsignedDevice,
            Utd::RefusedUnknownDevice,
            Utd::RefusedIdentityChanged,
            Utd::RefusedByTrust,
            Utd::Malformed,
        ];
        let texts: Vec<String> = all
            .iter()
            .map(|u| undecryptable_text(&row(Some(*u))))
            .collect();
        for (i, text) in texts.iter().enumerate() {
            assert!(
                texts.iter().skip(i + 1).all(|other| other != text),
                "{text} is said twice"
            );
        }
        for (utd, text) in all.iter().zip(&texts) {
            let refused = matches!(
                utd,
                Utd::RefusedUnsignedDevice
                    | Utd::RefusedUnknownDevice
                    | Utd::RefusedIdentityChanged
                    | Utd::RefusedByTrust
            );
            assert_eq!(
                text.contains("security.encryption.receive_from"),
                refused,
                "{utd:?}: {text}"
            );
        }
        assert_eq!(undecryptable_text(&row(None)), UNDECRYPTABLE_TEXT);
    }
}
