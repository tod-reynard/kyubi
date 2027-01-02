// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The event panel
//! ([D68](../../../../docs/architecture.md#decision-records)): an event a
//! timeline panel has not loaded, shown with its context in a panel of its
//! own, so the timeline keeps its live tail and its context.
//!
//! `timeline::GoToPinned` on a pinned-events entry, and the "in thread"
//! link (`timeline::SelectThreadRoot`), select the event among the
//! timeline's rows when it is loaded; when it is not they open an event
//! panel from the timeline panel, which the layout core places as it does a
//! room that something leads to (`one_place.rs`, D8, D960). The panel's context is its own, interned like a thread's, and its key is
//! also the number the account's actor knows the focused timeline by
//! (`kyubi_matrix::account::focused`). The panel names its event by what
//! the timeline held, a pinned entry or a thread, never by an event ID.
//!
//! The panel writes nothing: it draws the rows the actor sends with the
//! focused event selected, and has no composer, no row actions and no
//! read receipts (`receipts.rs` reports only timeline and thread panels).
//! A message's links, spoilers and `details` act as on a timeline panel
//! (D382).
//! A row the key pool decrypted carries the shared-key badge, and one it
//! hides the trust notice, as on a timeline panel (D46). Closing it closes
//! the actor's timeline at the next reconcile.
//!
//! A preview of a room the account is not in (D730, `room_preview.rs`) is
//! an event panel without an event: its rows come the same way, from the
//! actor's own task for it, under a head of its own, its list starts at the
//! newest message, and only the user asks for older ones.
//!
//! The rows are drawn through a GPUI `ListState` that holds one item for
//! each row, oldest first, drawn or not, as a timeline panel's list does
//! (`timeline_list.rs`): the rows arrive whole once, as a reset, and then
//! as diffs, each carried out by the core's `list_call` (TL-1 to TL-3). A
//! diff that does not fit has the panel ask for the timeline again. Older
//! rows are asked for when the core's `PageWatch`, one for each panel's
//! timeline, says so (TL-11 to TL-13), with the panel's rows, its first row
//! on screen as its list's latest layout of those rows drew it (the
//! timeline panel's `Record` in `timeline_list.rs`, §36 readings
//! 38 and 43) and the selected row's place. It is stepped as a timeline
//! panel's is (reading 41): after each frame in which the list was laid out
//! with the rows as they are and drew other rows on screen, or other rows,
//! than the previous step saw; at once after a move of the selection; and
//! after an answer for which `answered` says so (TL-19). Newer rows than the
//! context brought are not asked for: nothing in the actor asks for them
//! yet (TODO.md, "An event that is not loaded opens in a new panel").
//!
//! The selection moves as a timeline panel's does (D25): `event::SelectNextRow`,
//! `SelectPrevRow`, `SelectOldestRow` and `SelectNewestRow` (`j`, `k`,
//! `g g`, `shift-g`, and the arrows, `home` and `end`) go where the core's
//! `move_selection` says (TL-4 to TL-7), over the rows as the panel draws
//! them: the selection rests where it would on a timeline panel (KS-35),
//! and on a row a timeline would dispatch to a module or the fallback,
//! which this panel draws as one line of its own, a stub. The row is
//! revealed and the watch stepped with its place, so a move to the oldest
//! rows asks for older ones as a scroll there does. `j` and `k` pressed
//! while the rows have changed since the list's latest layout wait for the
//! next one (reading 44).

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::{Rc, Weak};

use eyeball_im::Vector;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement as _, ListAlignment, ListOffset,
    ListState, ParentElement as _, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, list, px,
};
use gpui_base::ElementExt as _;
use kyubi_core::key_pool::RowKind;
use kyubi_core::layout::{AcctRef, ContextKey, PanelAccounts, PanelFacts, PanelId, PanelRole};
use kyubi_core::timeline::refills_first_screen;
use kyubi_core::timeline_list::{
    ListCall, ListRow, PageOutcome, PageSeen, PageWatch, Screen, list_call, selection_after,
    selection_place,
};
use kyubi_matrix::account::actor::{Command, PageAnswer, diff_kind, page_reply};
use kyubi_matrix::account::focused::{FocusCommand, FocusEvent, FocusTarget};
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::account::rows::{RoomKey, RowContent, RowKey, RowPool, SendState, TimelineRow};

use super::changes::ChangeFrame;
use super::focused_row::Shows;
use super::rich_rows::as_said;
use super::room_preview::PreviewPanel;
use super::runs::{self, LastRuns, Run};
use super::timeline_list::{Ask, OnScreen, Record, RowMove, screen_of, waits};
use super::timeline_view::{ROW_ABOUT, RowFrame};
use super::{PanelKind, Workspace, row_actions};
use crate::accounts::Reader;
use crate::features::Looks;
use crate::scroll::{list_scroll_bar, past_inset};
use crate::snapshot::{ModelSnap, RowSnap};
use kyubi_core::changes::{Look, Place};

/// The view name of the event panel, for its accessibility IDs and key
/// context.
pub(super) const EVENT_VIEW: &str = "event";

/// How far above and below the viewport an event panel's list measures
/// rows, as a timeline panel's does.
const OVERDRAW: f32 = 400.;

/// Where an event panel's timeline stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Loading {
    /// Asked for, nothing back yet.
    Asked,
    /// Rows arrived.
    Shown,
    /// The actor could not open it.
    Failed,
}

impl Loading {
    fn name(self) -> &'static str {
        match self {
            Self::Asked => "loading",
            Self::Shown => "shown",
            Self::Failed => "failed",
        }
    }
}

/// Carries out one call of the core's on an event panel's list (TL-1), as
/// a timeline panel's list does.
fn carry_out(list: &ListState, call: ListCall) {
    match call {
        ListCall::Splice { start, end, count } => list.splice(start..end, count),
        ListCall::Replace { index } => list.splice(index..index + 1, 1),
        ListCall::Reset { count } => list.reset(count),
        ListCall::Nothing | ListCall::Unfit => {}
    }
}

/// One event panel's context and what the actor sent for it.
struct FocusedPanel {
    account: usize,
    room: RoomKey,
    /// The event it was opened on; none for a preview of a room.
    target: Option<FocusTarget>,
    /// What a preview's panel holds beside its rows (D730).
    preview: Option<PreviewPanel>,
    /// The rows, one for each item of the actor's timeline, oldest first.
    rows: Vector<TimelineRow>,
    /// The focused event's row, once loaded.
    at: Option<RowKey>,
    /// The row `event::SelectRow` selected; until then the focused
    /// event's row is the selected one.
    selected: Option<RowKey>,
    /// The row a jump led to, drawn as selected while it is (D521).
    led: Option<RowKey>,
    loading: Loading,
    /// The list GPUI draws: one item for each row.
    list: ListState,
    /// The revision of the rows: it moves with every change of them.
    revision: u64,
    /// What the list drew in its latest layout.
    record: Record,
    /// What the panel's latest step saw: the rows' revision and the rows on
    /// screen. None before its first step.
    stepped: Option<(u64, Option<Screen>)>,
    /// Moves pressed while the rows had changed since the latest layout,
    /// waiting for the next one, in order.
    waiting: VecDeque<RowMove>,
    /// When older rows are asked for (TL-11 to TL-13).
    watch: Rc<RefCell<PageWatch>>,
    /// Whether a diff did not fit the rows (TL-3): the timeline is asked
    /// for again at the next reconcile.
    unfit: bool,
    /// How the rows stood among their senders' messages when they were last
    /// drawn (D264).
    runs: LastRuns,
    /// How the settings have changes of the room shown (D1030).
    looks: Looks,
}

impl FocusedPanel {
    /// The focused event's place among the rows, once loaded.
    fn at_place(&self) -> Option<usize> {
        let at = self.at?;
        self.rows.iter().position(|r| r.key == at)
    }

    /// The message at the top of the view, where the list's own place is a
    /// row above it that is no message: how many of those there are, and
    /// its key.
    fn first_shown(&self) -> Option<(usize, RowKey)> {
        let top = self.list.logical_scroll_top().item_ix;
        let mut rows = self.rows.iter().skip(top).enumerate();
        rows.find(|(_, row)| !matches!(row.content, RowContent::Virtual(_)))
            .filter(|(above, _)| *above > 0)
            .map(|(above, row)| (above, row.key))
    }

    /// Keeps the message `held`, as [`Self::first_shown`] gave it, at the
    /// top once older rows came between it and the divider the list holds
    /// its place by. The view would show the oldest of them otherwise, and
    /// so ask for more and more until the room's first (B521).
    fn keep_first(&self, held: Option<(usize, RowKey)>) {
        let Some((above, key)) = held else {
            return;
        };
        let top = self.list.logical_scroll_top().item_ix;
        let place = self.rows.iter().position(|row| row.key == key);
        if let Some(place) = place.filter(|place| *place > top + above) {
            self.list.scroll_to(ListOffset {
                item_ix: place,
                offset_in_item: px(0.),
            });
        }
    }

    /// What the list's latest layout says of the rows on screen.
    fn on_screen(&self) -> OnScreen {
        self.record.on_screen(&self.list, self.revision)
    }

    /// The rows changed: what the list drew before is stale.
    fn changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
}

/// The event panel's selection (D25): the absolute select, what selecting
/// a row through the accessibility tree does, and the relative moves the
/// keyboard makes.
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument structs hold integers"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Select a row of the focused event panel by its interned key, as in
    /// its `.row.<k>` ID.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = event)]
    pub struct SelectRow {
        /// The row's interned key.
        pub row: u64,
    }

    gpui::actions!(
        event,
        [
            /// Select the next row of the focused event panel.
            SelectNextRow,
            /// Select the previous row of the focused event panel; older
            /// rows are asked for while it stands near the start.
            SelectPrevRow,
            /// Select the oldest loaded row of the focused event panel;
            /// older rows are asked for while it stands near the start.
            SelectOldestRow,
            /// Select the newest loaded row of the focused event panel.
            SelectNewestRow,
            /// Move the selection half a page down the focused event panel.
            HalfPageDown,
            /// Move the selection half a page up the focused event panel.
            HalfPageUp,
            /// Move the selection a page down the focused event panel.
            PageDown,
            /// Move the selection a page up the focused event panel.
            PageUp,
        ]
    );
}

impl FocusedPanel {
    /// The selected row: the one selected, or else the focused event's.
    fn chosen(&self) -> Option<RowKey> {
        self.selected.or(self.at)
    }

    /// Has the core say where the selection stands after the rows changed
    /// from those with the keys `before` (`selection_after`, TL-8 to
    /// TL-10), as a timeline panel does after a batch. `chosen` is the row
    /// that was selected; one that was not among them is kept, since the
    /// focused event may be named before its row comes.
    fn settle(&mut self, before: &[u64], chosen: Option<RowKey>) {
        let Some(chosen) = chosen.filter(|key| before.contains(&key.0)) else {
            return;
        };
        let rows = self.list_rows();
        let to = selection_after(before, &rows, Some(chosen.0))
            .and_then(|to| rows.get(to.place))
            .map(|row| RowKey(row.key));
        // The focused event stays selected without being stored as such.
        if to != self.chosen() {
            self.selected = to;
        }
    }

    /// The rows as the core's moves read them, oldest first.
    fn list_rows(&self) -> Vec<ListRow> {
        self.rows
            .iter()
            .map(|r| ListRow {
                key: r.key.0,
                kind: self.row_kind(r),
            })
            .collect()
    }

    /// The selected row's place among the rows, once loaded: the focused
    /// event's until a row is selected, wherever it stands, as the watch
    /// read it before rows could be selected.
    fn chosen_place(&self) -> Option<usize> {
        let chosen = self.chosen()?;
        self.rows.iter().position(|r| r.key == chosen)
    }
}

impl FocusedPanel {
    /// What a row is to the selection, as the event panel draws it
    /// (`row_text`): a message, an undecryptable row, a change of the room,
    /// and, for a row a timeline would dispatch to a module or the generic
    /// fallback, the fallback's stub, since this panel draws it as one line
    /// saying it does not draw it. A change the settings hide is drawn only
    /// where it is the event the panel is opened on.
    fn row_kind(&self, row: &TimelineRow) -> RowKind {
        match &row.content {
            RowContent::Virtual(_) => RowKind::Virtual,
            RowContent::Message { .. } => RowKind::Message,
            RowContent::Undecryptable => RowKind::Undecryptable,
            RowContent::Other => RowKind::Other,
            RowContent::Change(change) => {
                if self.looks.of(row, change) == Look::Hidden && self.at != Some(row.key) {
                    RowKind::Undrawn
                } else {
                    RowKind::Change
                }
            }
            RowContent::Typed { .. }
            | RowContent::OtherMessageLike { .. }
            | RowContent::UnknownMsgType { .. } => RowKind::Fallback,
        }
    }
}

/// The workspace's event panels, by their context key, which is also the
/// actor's number for the focused timeline.
#[derive(Default)]
pub(super) struct FocusedUi {
    contexts: HashMap<u64, FocusedPanel>,
    /// What the closed event panels showed, by their context key: the
    /// account, the room and the event, for a panel that comes back
    /// (`history.rs`), and none for a preview's. An account's are dropped
    /// with it.
    closed: HashMap<u64, (usize, RoomKey, Option<FocusTarget>)>,
}

impl FocusedUi {
    /// The selected row of event panel `context`.
    pub(super) fn chosen_in(&self, context: u64) -> Option<RowKey> {
        self.contexts.get(&context).and_then(FocusedPanel::chosen)
    }

    /// What preview `context`'s panel holds beside its rows, if it is one.
    pub(super) fn preview(&self, context: u64) -> Option<&PreviewPanel> {
        self.contexts.get(&context)?.preview.as_ref()
    }

    /// [`Self::preview`], to change.
    pub(super) fn preview_mut(&mut self, context: u64) -> Option<&mut PreviewPanel> {
        self.contexts.get_mut(&context)?.preview.as_mut()
    }

    /// The open preview of (`account`, `room`).
    pub(super) fn preview_of(&self, account: usize, room: RoomKey) -> Option<u64> {
        self.contexts
            .iter()
            .find(|(_, f)| f.preview.is_some() && (f.account, f.room) == (account, room))
            .map(|(context, _)| *context)
    }

    /// The account of event panel `context`.
    pub(super) fn account_of(&self, context: u64) -> Option<usize> {
        self.contexts.get(&context).map(|f| f.account)
    }

    /// What a context key names, if it is an event panel's.
    pub(super) fn kind(&self, context: u64) -> Option<PanelKind> {
        self.contexts
            .get(&context)
            .map(|f| PanelKind::Event(f.account, f.room, context))
    }

    /// Takes an actor's focus event for account `index`. The rows that
    /// open a timeline replace the list and reveal the focused event; each
    /// diff after them goes to the rows through the core's `list_call`, and
    /// a diff that does not fit, with every diff after it in the batch, is
    /// applied to nothing.
    pub(super) fn apply(&mut self, index: usize, event: FocusEvent) {
        match event {
            FocusEvent::Rows {
                focus,
                rows,
                target,
            } => {
                if let Some(panel) = self.contexts.get_mut(&focus)
                    && panel.account == index
                {
                    panel.rows = rows.into_iter().collect();
                    panel.at = target;
                    panel.loading = Loading::Shown;
                    panel.unfit = false;
                    panel.list.reset(panel.rows.len());
                    panel.watch.borrow_mut().replaced();
                    panel.changed();
                    // The event's row at the top of the panel. GPUI's
                    // `scroll_to_reveal_item` reads the rows' heights, which
                    // no row has before its first layout.
                    if let Some(place) = panel.at_place() {
                        panel.list.scroll_to(ListOffset {
                            item_ix: place,
                            offset_in_item: px(0.),
                        });
                    }
                }
            }
            FocusEvent::Timeline {
                focus,
                diffs,
                target,
            } => {
                if let Some(panel) = self.contexts.get_mut(&focus)
                    && panel.account == index
                    && !panel.unfit
                {
                    let before: Vec<u64> = panel.rows.iter().map(|r| r.key.0).collect();
                    let chosen = panel.chosen();
                    let held = panel.first_shown();
                    let mut len = panel.rows.len();
                    let mut kinds = Vec::with_capacity(diffs.len());
                    for diff in diffs {
                        let step = list_call(len, crate::accounts::list_diff(&diff));
                        if step.call == ListCall::Unfit {
                            panel.unfit = true;
                            break;
                        }
                        kinds.push(diff_kind(&diff));
                        diff.apply(&mut panel.rows);
                        len = step.len;
                        carry_out(&panel.list, step.call);
                        if step.call != ListCall::Nothing {
                            panel.changed();
                        }
                    }
                    // Whether the applied diffs replaced the rows is the
                    // core's (EF-10), as for a timeline panel.
                    if refills_first_screen(&kinds) {
                        panel.watch.borrow_mut().replaced();
                    }
                    if !panel.unfit {
                        panel.at = target;
                    }
                    panel.settle(&before, chosen);
                    panel.keep_first(held);
                }
            }
            FocusEvent::Failed { focus } => {
                if let Some(panel) = self.contexts.get_mut(&focus)
                    && panel.account == index
                {
                    panel.loading = Loading::Failed;
                }
            }
        }
    }

    /// Measures every row of every event panel's list again, as
    /// `TimelineLists::remeasure` does (D170).
    pub(super) fn remeasure(&self) {
        for panel in self.contexts.values() {
            panel.list.remeasure();
        }
    }

    /// The rows of event panel `focus`, oldest first.
    pub(super) fn rows(&self, focus: u64) -> Option<&Vector<TimelineRow>> {
        self.contexts.get(&focus).map(|f| &f.rows)
    }

    /// The row selected in event panel `focus`.
    pub(super) fn selected(&self, focus: u64) -> Option<RowKey> {
        self.contexts.get(&focus)?.chosen()
    }

    /// Selects a row of event panel `focus`, for the view tests.
    #[cfg(test)]
    pub(super) fn select(&mut self, focus: u64, row: RowKey) {
        if let Some(panel) = self.contexts.get_mut(&focus) {
            panel.selected = Some(row);
        }
    }

    /// The list of event panel `focus`.
    pub(super) fn list_of(&self, focus: u64) -> Option<&ListState> {
        self.contexts.get(&focus).map(|f| &f.list)
    }

    /// Row `place`'s element of event panel `focus`'s list, with the canvas
    /// that records where the list draws it.
    /// Measures the rows `which` picks again in each event panel of
    /// (`account`, `room`): their rich text, parsed in the background, or
    /// their image's preview changes their height.
    pub(super) fn remeasure_rows(
        &self,
        account: usize,
        room: RoomKey,
        which: &dyn Fn(&TimelineRow) -> bool,
    ) {
        for panel in self.contexts.values() {
            if (panel.account, panel.room) != (account, room) {
                continue;
            }
            for (place, _) in panel.rows.iter().enumerate().filter(|(_, r)| which(r)) {
                panel.list.remeasure_items(place..place + 1);
            }
        }
    }

    fn drawn_row(&self, focus: u64, place: usize, row: AnyElement) -> AnyElement {
        match self.contexts.get(&focus) {
            Some(panel) => panel.record.row(place, panel.revision, row),
            None => row,
        }
    }
}

/// What a row says in event panel `p`, with the spoilers it has not
/// revealed masked, and the key pool's notice for a row it hides (D46).
fn row_text(ws: &Workspace, p: u64, reader: Reader, row: &TimelineRow) -> Option<String> {
    match (&row.content, row.pool) {
        (RowContent::Message { body, .. }, _) => Some(ws.shown_body(p, row, body)),
        (RowContent::Undecryptable, Some(RowPool::Hidden { by })) => {
            Some(row_actions::hidden_text(&ws.decrypter(reader, by).1))
        }
        (RowContent::Undecryptable, _) => Some(row_actions::undecryptable_text(row)),
        (RowContent::Virtual(_), _) => None,
        (RowContent::Change(change), _) if change.is_deleted_message() => {
            super::changes::deletion(row).map(|line| line.label)
        }
        _ => Some("A message this panel does not draw".to_owned()),
    }
}

impl Workspace {
    /// Opens an event panel on `target` of (`account`, `room`) from the
    /// timeline panel `from`, where the layout core's open rules place it
    /// (D8, D17, D68), and asks the account's actor, and no other (D11),
    /// for the focused timeline. A target an event panel shows already is
    /// focused there and not asked for again, unless it failed.
    pub(super) fn open_focused(
        &mut self,
        from: PanelId,
        account: usize,
        room: RoomKey,
        target: FocusTarget,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let existing = self
            .focused
            .contexts
            .iter()
            .find(|(_, f)| f.account == account && f.room == room && f.target == Some(target))
            .map(|(key, f)| (*key, f.loading));
        let (key, ask) = if let Some((key, loading)) = existing {
            (key, loading == Loading::Failed)
        } else {
            // A panel that showed it before is the same panel, so that it
            // is not opened beside itself when the old one comes back.
            let before = self
                .focused
                .closed
                .iter()
                .find(|(_, closed)| **closed == (account, room, Some(target)))
                .map(|(key, _)| *key);
            let key = before.unwrap_or_else(|| {
                let key = self.next_context;
                self.next_context += 1;
                key
            });
            self.make_focused(key, account, room, Some(target));
            (key, true)
        };
        let opened = self.open_focused_panel(from, account, key, window, cx);
        // The homeserver is asked only once a panel shows the answer.
        if ask && opened {
            self.ask_focused(key, account, room, target);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Opens the panel of context `key`, or goes to it, from `from`, where
    /// the layout core's open rules place it, or in the one place where only
    /// asking makes a tab (D960). Whether it is there.
    pub(super) fn open_focused_panel(
        &mut self,
        from: PanelId,
        account: usize,
        key: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Ok(raw) = u32::try_from(account + 1) else {
            return false;
        };
        let facts = PanelFacts {
            context: ContextKey::new(key),
            role: PanelRole::Timeline,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: true,
        };
        self.open_like_a_room(from, facts, window, cx)
    }

    /// Makes closed event panel `context` again, if it was one, and asks
    /// its account's actor for its rows.
    pub(super) fn revive_focused(&mut self, context: u64, cx: &mut Context<'_, Self>) {
        let Some(&(account, room, target)) = self.focused.closed.get(&context) else {
            return;
        };
        self.make_focused(context, account, room, target);
        match target {
            Some(target) => self.ask_focused(context, account, room, target),
            None => self.ask_preview_again(account, context, cx),
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Forgets what account `index`'s closed event panels showed.
    pub(super) fn forget_focused_account(&mut self, index: usize) {
        self.focused
            .closed
            .retain(|_, (account, ..)| *account != index);
    }

    /// Asks account `index`'s actor, which is another than before, for every
    /// event panel of it. The rows shown stay until the new ones come. A
    /// preview asks for nothing by itself: it keeps what it shows, and the
    /// user loads it again (D731).
    pub(super) fn focused_again(&mut self, index: usize) {
        let of_it: Vec<(u64, RoomKey, Option<FocusTarget>)> = self
            .focused
            .contexts
            .iter()
            .filter(|(_, f)| f.account == index)
            .map(|(key, f)| (*key, f.room, f.target))
            .collect();
        for (key, room, target) in of_it {
            match target {
                Some(target) => self.ask_focused(key, index, room, target),
                None => self.preview_cut(key),
            }
        }
    }

    /// Makes the state of event panel `key`, which has no rows yet: a
    /// preview's where it has no `target`, whose list starts at its newest
    /// message.
    /// A scroll needs no handler: the layout that follows it steps the
    /// watch (`laid_out`).
    pub(super) fn make_focused(
        &mut self,
        key: u64,
        account: usize,
        room: RoomKey,
        target: Option<FocusTarget>,
    ) {
        self.focused.closed.remove(&key);
        let alignment = match target {
            Some(_) => ListAlignment::Top,
            None => ListAlignment::Bottom,
        };
        let list = ListState::new(0, alignment, px(OVERDRAW));
        self.focused.contexts.insert(
            key,
            FocusedPanel {
                account,
                room,
                target,
                preview: target.is_none().then(PreviewPanel::default),
                rows: Vector::new(),
                at: None,
                selected: None,
                led: None,
                loading: Loading::Asked,
                list,
                revision: 0,
                record: Record::default(),
                stepped: None,
                waiting: VecDeque::new(),
                watch: Rc::new(RefCell::new(PageWatch::idle())),
                unfit: false,
                runs: LastRuns::default(),
                looks: Looks::default(),
            },
        );
    }

    /// Asks `account`'s actor for focused timeline `key` on `target` of
    /// `room`, and marks the panel as waiting for it.
    fn ask_focused(&mut self, key: u64, account: usize, room: RoomKey, target: FocusTarget) {
        self.forget_revealed(account, room, Shows::Event(key));
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        if let Some(panel) = self.focused.contexts.get_mut(&key) {
            panel.loading = Loading::Asked;
        }
        let sent = model.handle.command(Command::Focus(FocusCommand::Open {
            room,
            target,
            focus: key,
        }));
        if sent.is_err() {
            self.status = Some("Refused: the account is not connected".into());
        }
    }

    /// Forgets the event panels no panel shows any more, and has their
    /// accounts' actors close the focused timelines. Of those shown, a
    /// timeline whose diff did not fit is asked for again.
    pub(super) fn reconcile_focused(&mut self, cx: &App) {
        let shown: Vec<u64> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|p| self.layout.facts(p).map(|f| f.context.raw()))
            .collect();
        let closed: Vec<(u64, usize)> = self
            .focused
            .contexts
            .iter()
            .filter(|(key, _)| !shown.contains(key))
            .map(|(key, f)| (*key, f.account))
            .collect();
        self.focused_looks(cx);
        for (key, account) in closed {
            // Nothing brings back a panel of a removed account (LT-32).
            let kept = self.accounts.get(account).is_some_and(|a| !a.removed);
            let gone = self.focused.contexts.remove(&key);
            let preview = gone.as_ref().is_some_and(|gone| gone.preview.is_some());
            if let Some(gone) = gone.filter(|_| kept) {
                self.focused
                    .closed
                    .insert(key, (account, gone.room, gone.target));
            }
            if preview {
                self.close_preview(account, key);
            } else if let Some(model) = self.accounts.get(account) {
                let _sent = model
                    .handle
                    .command(Command::Focus(FocusCommand::Close { focus: key }));
            }
        }
        let unfit: Vec<(u64, usize, RoomKey, Option<FocusTarget>)> = self
            .focused
            .contexts
            .iter()
            .filter(|(_, f)| f.unfit && f.loading == Loading::Shown)
            .map(|(key, f)| (*key, f.account, f.room, f.target))
            .collect();
        for (key, account, room, target) in unfit {
            self.status = Some(
                "The messages shown were out of step with the account; they are loaded again"
                    .into(),
            );
            match target {
                Some(target) => self.ask_focused(key, account, room, target),
                None => self.resend_preview(account, key),
            }
        }
    }

    /// Has each event panel show changes of the room as the settings say
    /// now.
    fn focused_looks(&mut self, cx: &App) {
        let looks: Vec<(u64, Looks)> = self
            .focused
            .contexts
            .iter()
            .map(|(key, panel)| {
                (
                    *key,
                    self.looks(panel.account, panel.room, LookupFor::Room, cx),
                )
            })
            .collect();
        for (key, looks) in looks {
            if let Some(panel) = self.focused.contexts.get_mut(&key)
                && panel.looks != looks
            {
                panel.looks = looks;
                panel.changed();
                panel.list.remeasure();
            }
        }
    }

    /// After a frame (`laid_out`): each event panel takes the moves that
    /// waited for a layout, and each whose list was laid out with its rows
    /// as they are and drew other rows on screen, or other rows, than its
    /// previous step saw, steps its watch. Gives the requests the steps
    /// asked for, unsent.
    pub(super) fn focused_laid_out(&mut self, cx: &mut Context<'_, Self>) -> Vec<Ask> {
        let keys: Vec<u64> = self.focused.contexts.keys().copied().collect();
        let mut asks = Vec::new();
        for focus in keys {
            let Some(panel) = self.focused.contexts.get_mut(&focus) else {
                continue;
            };
            let waiting: Vec<RowMove> = panel.waiting.drain(..).collect();
            for step in waiting {
                asks.extend(self.move_event_now(focus, step, cx));
            }
            let Some(panel) = self.focused.contexts.get(&focus) else {
                continue;
            };
            let OnScreen::Drawn(screen) = panel.on_screen() else {
                continue;
            };
            if panel.stepped == Some((panel.revision, screen)) {
                continue;
            }
            asks.extend(self.step_focused_paging(focus));
        }
        asks
    }

    /// Steps event panel `focus`'s paging watch with its rows, its first
    /// row on screen as its list's latest layout of those rows drew it, and
    /// the selected row's place (TL-11). Notes what the step saw, and gives
    /// the request it asked for, unsent.
    fn step_focused_paging(&mut self, focus: u64) -> Option<Ask> {
        let panel = self.focused.contexts.get_mut(&focus)?;
        let screen = screen_of(panel.on_screen());
        panel.stepped = Some((panel.revision, screen));
        // A preview asks for older messages only when the user does (D731).
        if panel.preview.is_some() {
            return None;
        }
        let seen = PageSeen {
            first_visible: screen.map(|s| s.first),
            selected: panel.chosen_place(),
        };
        let rows = panel.list_rows();
        let ask = panel.watch.borrow_mut().step(&rows, seen);
        ask.then(|| Ask::Event {
            account: panel.account,
            focus,
            watch: Rc::downgrade(&panel.watch),
        })
    }

    /// Sends the one request the watch asked for to the account's actor,
    /// and reports its outcome to that watch, a failure, a dropped answer
    /// and a command the actor could not take included (TL-12). After a
    /// loaded page the watch says whether to step again (TL-19); the panel
    /// is the only one that shows its timeline. A watch that is gone, for a
    /// panel closed, sends nothing.
    pub(super) fn paginate_focused(
        &mut self,
        focus: u64,
        account: usize,
        watch: Weak<RefCell<PageWatch>>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(alive) = watch.upgrade() else {
            return;
        };
        let (done, answer) = page_reply();
        let sent = self.accounts.get(account).is_some_and(|m| {
            m.handle
                .command(Command::Focus(FocusCommand::Paginate { focus, done }))
                .is_ok()
        });
        if !sent {
            let _again = alive.borrow_mut().answered(PageOutcome::Failed);
            return;
        }
        drop(alive);
        cx.spawn(async move |this, cx| {
            let outcome = match answer.await {
                Ok(PageAnswer::Loaded { reached_start }) => PageOutcome::Loaded { reached_start },
                Ok(PageAnswer::Failed) | Err(_) => PageOutcome::Failed,
            };
            let _updated = this.update(cx, |ws, cx| {
                let again = watch
                    .upgrade()
                    .is_some_and(|w| w.borrow_mut().answered(outcome));
                if again && let Some(ask) = ws.step_focused_paging(focus) {
                    ws.ask_in_turn(vec![ask], cx);
                }
                ws.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// An event panel's tab title.
    pub(super) fn focused_title(
        &self,
        reader: Reader,
        account: usize,
        room: RoomKey,
        focus: u64,
    ) -> String {
        if self.focused.preview(focus).is_some()
            && let Some(model) = self.accounts.get(account)
        {
            let name = self.preview_name(account, room, focus);
            return format!("Preview of {name} - {}", model.name(reader));
        }
        self.accounts.get(account).map_or_else(
            || "Event".to_owned(),
            |a| format!("Message in {} - {}", a.room_name(room), a.name(reader)),
        )
    }

    /// Draws an event panel: its state, then its rows through its list,
    /// with the focused event selected.
    pub(super) fn render_focused(
        &self,
        panel: PanelId,
        focus: u64,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let p = panel.raw();
        let Some(focused) = self.focused.contexts.get(&focus) else {
            return div().into_any_element();
        };
        let state = match focused.loading {
            // A preview's head says how it stands.
            _ if focused.preview.is_some() => None,
            Loading::Asked => Some("Loading the message and those around it"),
            Loading::Failed => Some("The message could not be loaded"),
            Loading::Shown if focused.at.is_none() => Some("The message is not among those loaded"),
            Loading::Shown => None,
        };
        let drawn = |_, row: &TimelineRow| {
            focused.row_kind(row) != RowKind::Undrawn
                && row_text(self, panel.raw(), Reader::Eye, row).is_some()
        };
        let reached = |row| self.arrived.reached(focused.account, row);
        let runs = runs::runs(&focused.rows, None, drawn, |_| true, reached);
        focused.runs.settle(&focused.list, &focused.rows, &runs);
        let rows = list(
            focused.list.clone(),
            cx.processor(move |this: &mut Self, ix: usize, _window, cx| {
                let run = runs.get(ix).copied().unwrap_or(Run::ALONE);
                let row = this.render_focused_row(panel, focus, ix, run, cx);
                this.focused.drawn_row(focus, ix, row)
            }),
        )
        .flex_1()
        .w_full();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .flex_grow(1.)
            .min_h_0()
            .children(self.render_preview_head(panel, focus, (focused.account, focused.room)))
            .when_some(state, |d, state| {
                d.child(
                    div()
                        .id(SharedString::from(format!("event-{p}-state")))
                        .role(Role::Status)
                        .aria_label(state)
                        .accessibility_id(format!("kyubi.panel.{EVENT_VIEW}.{p}.state"))
                        .text_sm()
                        .text_color(t.text_muted)
                        .child(state),
                )
            })
            .child(
                past_inset(div())
                    .id(SharedString::from(format!("event-{p}-rows")))
                    .role(Role::List)
                    .aria_label(if focused.preview.is_some() {
                        "The room's messages, oldest first"
                    } else {
                        "The message and those around it"
                    })
                    .accessibility_id(format!("kyubi.panel.{EVENT_VIEW}.{p}.rows"))
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_grow(1.)
                    .min_h_0()
                    .child(rows)
                    .child(list_scroll_bar(&focused.list, px(ROW_ABOUT)))
                    // A selection stays in its list (D207).
                    .contain_text_selection("text"),
            )
            .children(self.render_link_ask(p, false))
            .into_any_element()
    }

    /// Draws row `ix` of event panel `focus`: a row nothing draws, such as
    /// a day divider, is an item without height.
    fn render_focused_row(
        &self,
        panel: PanelId,
        focus: u64,
        ix: usize,
        run: Run,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let p = panel.raw();
        let Some(focused) = self.focused.contexts.get(&focus) else {
            return div().into_any_element();
        };
        let Some(row) = focused.rows.get(ix) else {
            return div().into_any_element();
        };
        if let RowContent::Change(change) = &row.content
            && (!change.is_deleted_message() || focused.row_kind(row) == RowKind::Undrawn)
        {
            if focused.row_kind(row) != RowKind::Change {
                return div().into_any_element();
            }
            let frame = ChangeFrame {
                view: EVENT_VIEW,
                id: format!("event-{p}-row"),
                role: Role::ListItem,
                panel: p,
                place: (focused.account, focused.room),
                at: None,
                selected: focused.chosen() == Some(row.key),
                shown: self.selection_shown(p),
                readers: None,
                select: Box::new(actions::SelectRow { row: row.key.0 }),
                workspace: cx.weak_entity(),
            };
            return self.render_change(frame, &focused.rows, ix, Place::Apart);
        }
        let (Some(text), Some(said)) = (
            row_text(self, p, Reader::Eye, row),
            row_text(self, p, Reader::Tree, row),
        ) else {
            return div().into_any_element();
        };
        let key = row.key.0;
        let selected = focused.chosen() == Some(row.key);
        let badge = match row.pool {
            Some(RowPool::Shown { by, .. }) => {
                Some(row_actions::badge_text(&self.decrypter(Reader::Tree, by).1))
            }
            _ => None,
        };
        let said = as_said(row, said);
        let mut label = format!("{}: {said}", crate::accounts::sender_label(row));
        if let Some(b) = &badge {
            label.push_str(", ");
            label.push_str(b);
        }
        let shown =
            self.selection_shown(p) || focused.led.is_some() && focused.led == focused.selected;
        let frame = RowFrame {
            view: EVENT_VIEW,
            id: format!("event-{p}-row"),
            role: Role::ListItem,
            panel: p,
            place: (focused.account, focused.room),
            row,
            at: None,
            selected,
            shown,
            label,
            // It follows nothing live (D185).
            readers: None,
            run,
            select: Box::new(actions::SelectRow { row: key }),
        };
        // A message's formatted body is drawn as the timeline draws it, and
        // its links and spoilers act (D382).
        let body = if let Some(line) = super::changes::deletion(row) {
            let at = (EVENT_VIEW, format!("event-{p}-row"), p);
            let place = (focused.account, focused.room);
            self.render_deleted(at, place, (row, selected && shown), &line, cx)
        } else if matches!(row.content, RowContent::Message { .. }) {
            self.render_panel_body(
                EVENT_VIEW,
                (p, ix),
                (focused.account, focused.room),
                row,
                text,
                cx,
            )
        } else {
            div().child(crate::emoji::text(text)).into_any_element()
        };
        self.row_frame(frame, vec![body]).into_any_element()
    }

    /// An event panel's view model: its event rows, each with how it
    /// stands in the key pool.
    pub(super) fn focused_model(&self, panel: u64, focus: u64, cx: &App) -> Option<ModelSnap> {
        let focused = self.focused.contexts.get(&focus)?;
        let model = self.accounts.get(focused.account)?;
        let rows = focused
            .rows
            .iter()
            .filter(|r| !matches!(r.content, RowContent::Virtual(_)))
            .map(|r| RowSnap {
                key: r.key.0,
                ticked: false,
                sender: r.sender.map(|s| s.0),
                own: r.own,
                state: match r.send_state {
                    SendState::Remote => "remote",
                    SendState::Sending => "sending",
                    SendState::Sent => "sent",
                    SendState::Failed(_) => "failed",
                },
                failure: match r.send_state {
                    SendState::Failed(failure) => Some(failure.name()),
                    _ => None,
                },
                text: match &r.content {
                    RowContent::Message { body, .. } => {
                        Some(as_said(r, self.shown_body(panel, r, body)))
                    }
                    RowContent::Change(change) if focused.row_kind(r) == RowKind::Change => {
                        let called = |room| self.called(focused.account, room);
                        Some(super::change_words::line(r, change, &called).label)
                    }
                    _ => None,
                },
                undecryptable: r.content == RowContent::Undecryptable,
                pinned: r.pinned,
                pool: r.pool.map(|pool| self.pool_snap(pool)),
                thread: None,
                rich: Some({
                    let mut rich = self.rich_snap(panel, (focused.account, focused.room), r, cx);
                    if focused.row_kind(r) == RowKind::Change {
                        rich.details = self.change_snap(panel, r, Place::Apart);
                    }
                    rich
                }),
                readers: 0,
                time: r.time,
            })
            .collect();
        Some(ModelSnap::Event {
            account: focused.account + 1,
            account_label: model.label.clone(),
            room: focused.room.0,
            room_name: if focused.preview.is_some() {
                self.preview_name(focused.account, focused.room, focus)
            } else {
                model.room_name(focused.room)
            },
            opened_from: match focused.target {
                Some(FocusTarget::Pinned(_)) => "pinned",
                Some(FocusTarget::Thread(_)) => "thread",
                Some(FocusTarget::Link(_)) => "link",
                None => "preview",
            },
            preview: self.preview_snap(focused.account, focused.room, focus),
            state: focused.loading.name(),
            rows,
            target: focused.at.map(|k| k.0),
            selected: focused.chosen().map(|k| k.0),
            link: self.link_snap(panel),
        })
    }

    /// `event::SelectRow`: selects row `row` of the focused event panel, if
    /// the panel shows it.
    pub(super) fn select_event_row(&mut self, row: u64, cx: &mut Context<'_, Self>) {
        let PanelKind::Event(_, _, focus) = self.panel_kind(self.layout.focused_panel()) else {
            self.status =
                Some("Refused: go to a message opened by a link or a search first".into());
            cx.notify();
            return;
        };
        match self.focused.contexts.get_mut(&focus) {
            Some(panel) if panel.rows.iter().any(|r| r.key.0 == row) => {
                panel.selected = Some(RowKey(row));
                self.status = None;
                // A move of the selection steps the watch at once.
                if let Some(ask) = self.step_focused_paging(focus) {
                    self.ask_at_press(ask, cx);
                }
            }
            _ => self.status = Some("Refused: that message is not here any more".into()),
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Selects `row` in the focused event panel, brings it into view and
    /// points it out, as a jump there. Says whether the panel lists it.
    pub(super) fn jump_in_event(&mut self, row: RowKey, cx: &mut Context<'_, Self>) -> bool {
        let PanelKind::Event(_, _, focus) = self.panel_kind(self.layout.focused_panel()) else {
            return false;
        };
        let Some(panel) = self.focused.contexts.get_mut(&focus) else {
            return false;
        };
        let rows = panel.list_rows();
        let Some(at) = selection_place(&rows, Some(row.0)) else {
            return false;
        };
        panel.selected = Some(row);
        panel.led = Some(row);
        super::timeline_list::reveal_row(&panel.list, at.place);
        // The answer that led here came after the press.
        if let Some(ask) = self.step_focused_paging(focus) {
            self.ask_in_turn(vec![ask], cx);
        }
        self.data_revision += 1;
        cx.notify();
        true
    }

    /// `event::SelectNextRow` and the other moves: moves the focused event
    /// panel's selection by `step` where the core says (TL-4 to TL-7,
    /// TL-15 to TL-18), reveals the row, and steps the panel's watch with
    /// its place (TL-11), as a timeline panel's moves do. `j`, `k` and the
    /// paging keys pressed while the rows have changed since the list's
    /// latest layout wait for the next one (§36, reading 44). Nothing moves where the panel holds no
    /// row the selection may rest on.
    pub(super) fn move_event_row(&mut self, step: impl Into<RowMove>, cx: &mut Context<'_, Self>) {
        let step = step.into();
        let PanelKind::Event(_, _, focus) = self.panel_kind(self.layout.focused_panel()) else {
            return;
        };
        let cut = self.end_slide(cx);
        if let Some(panel) = self.focused.contexts.get_mut(&focus)
            && waits(step, panel.on_screen(), cut || !panel.waiting.is_empty())
        {
            panel.waiting.push_back(step);
            // A frame is drawn, and the check after it takes the move.
            cx.notify();
            return;
        }
        if let Some(ask) = self.move_event_now(focus, step, cx) {
            self.ask_at_press(ask, cx);
        }
    }

    /// Moves event panel `focus`'s selection by `step` now, with the rows
    /// on screen as its list's latest layout drew them, none while that
    /// layout is stale, and steps the watch at once. Gives the request it
    /// asked for, unsent.
    fn move_event_now(
        &mut self,
        focus: u64,
        step: RowMove,
        cx: &mut Context<'_, Self>,
    ) -> Option<Ask> {
        let panel = self.focused.contexts.get_mut(&focus)?;
        let rows = panel.list_rows();
        let screen = screen_of(panel.on_screen());
        if let Some(to) = step.to(&rows, panel.chosen().map(|k| k.0), screen) {
            panel.selected = rows.get(to.place).map(|r| RowKey(r.key));
            let list = panel.list.clone();
            let before = self.jump_begins(&list);
            super::timeline_list::reveal_row(&list, to.place);
            self.jump_ends(before, &list, false, cx);
        }
        let ask = self.step_focused_paging(focus);
        self.data_revision += 1;
        cx.notify();
        ask
    }

    /// Shows `rows` as event panel `focus`'s, with `at` the focused event,
    /// as the actor would send them when the timeline opens.
    #[cfg(test)]
    pub(super) fn show_focused_rows(
        &mut self,
        focus: u64,
        account: usize,
        rows: Vec<TimelineRow>,
        at: Option<RowKey>,
    ) {
        self.focused.apply(
            account,
            FocusEvent::Rows {
                focus,
                rows,
                target: at,
            },
        );
    }

    /// Applies `diffs` to event panel `focus`'s rows, as the actor would
    /// send them after the timeline opened.
    #[cfg(test)]
    pub(super) fn change_focused_rows(
        &mut self,
        focus: u64,
        account: usize,
        diffs: Vec<eyeball_im::VectorDiff<TimelineRow>>,
    ) {
        // The focused event keeps its row.
        let target = self.focused.contexts.get(&focus).and_then(|f| f.at);
        self.focused.apply(
            account,
            FocusEvent::Timeline {
                focus,
                diffs,
                target,
            },
        );
    }
}
