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
//! panel from the timeline panel with the layout core's
//! `open(from, facts, OpenKind::Target)` (D8, D17), which places it. The
//! panel's context is its own, interned like a thread's, and its key is
//! also the number the account's actor knows the focused timeline by
//! (`kyubi_matrix::account::focused`). The panel names its event by what
//! the timeline held, a pinned entry or a thread, never by an event ID.
//!
//! The panel is read-only: it draws the rows the actor sends with the
//! focused event selected, and has no composer, no row actions and no
//! read receipts (`receipts.rs` reports only timeline and thread panels).
//! A row the key pool decrypted carries the shared-key badge, and one it
//! hides the trust notice, as on a timeline panel (D46). Closing it closes
//! the actor's timeline at the next reconcile.
//!
//! The rows are drawn through a GPUI `ListState` that holds one item for
//! each row, oldest first, drawn or not, as a timeline panel's list does
//! (`timeline_list.rs`): the rows arrive whole once, as a reset, and then
//! as diffs, each carried out by the core's `list_call` (TL-1 to TL-3). A
//! diff that does not fit has the panel ask for the timeline again. Older
//! rows are asked for when the core's `PageWatch`, one for each panel's
//! timeline, says so (TL-11 to TL-13): it is stepped once after the rows
//! changed, after each scroll event and after each move of the selection,
//! with the first row on screen and the selected row's place, and never on
//! a frame or on an answer. Newer rows than the context brought are not
//! asked for: the core has no rule for when to (TODO.md, "An event that is
//! not loaded opens in a new panel").
//!
//! The selection moves as a timeline panel's does (D25): `event::SelectNextRow`,
//! `SelectPrevRow`, `SelectOldestRow` and `SelectNewestRow` (`j`, `k`,
//! `g g`, `shift-g`, and the arrows, `home` and `end`) go where the core's
//! `move_selection` says (TL-4 to TL-7), over the rows as the panel draws
//! them: the selection rests where it would on a timeline panel (KS-35),
//! and on a row a timeline would dispatch to a module or the fallback,
//! which this panel draws as one line of its own, a stub. The row is
//! revealed and the watch stepped with its place, so a move to the oldest
//! rows asks for older ones as a scroll there does.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use eyeball_im::Vector;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, ListAlignment, ListOffset,
    ListState, ParentElement as _, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, list, px,
};
use kyubi_core::key_pool::RowKind;
use kyubi_core::layout::{
    AcctRef, ContextKey, OpenKind, PanelAccounts, PanelFacts, PanelId, PanelRole,
};
use kyubi_core::timeline::refills_first_screen;
use kyubi_core::timeline_list::{
    ListCall, ListRow, Move, PageOutcome, PageSeen, PageWatch, list_call, move_selection,
};
use kyubi_matrix::account::actor::{Command, PageAnswer, diff_kind, page_reply};
use kyubi_matrix::account::focused::{FocusCommand, FocusEvent, FocusTarget};
use kyubi_matrix::account::rows::{RoomKey, RowContent, RowKey, RowPool, SendState, TimelineRow};

use super::timeline_view::RowFrame;
use super::{PanelKind, Workspace, row_actions};
use crate::accounts::Reader;
use crate::snapshot::{ModelSnap, RowSnap};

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
    target: FocusTarget,
    /// The rows, one for each item of the actor's timeline, oldest first.
    rows: Vector<TimelineRow>,
    /// The focused event's row, once loaded.
    at: Option<RowKey>,
    /// The row `event::SelectRow` selected; until then the focused
    /// event's row is the selected one.
    selected: Option<RowKey>,
    loading: Loading,
    /// The list GPUI draws: one item for each row.
    list: ListState,
    /// The place of the first row on screen, as the list's latest scroll
    /// event gave it; none before the first and once the rows changed
    /// since.
    first_visible: Option<usize>,
    /// When older rows are asked for (TL-11 to TL-13).
    watch: Rc<RefCell<PageWatch>>,
    /// Whether the watch is to be stepped at the next reconcile: the rows
    /// changed since it was last stepped.
    step_due: bool,
    /// Whether a diff did not fit the rows (TL-3): the timeline is asked
    /// for again at the next reconcile.
    unfit: bool,
}

impl FocusedPanel {
    /// The focused event's place among the rows, once loaded.
    fn at_place(&self) -> Option<usize> {
        let at = self.at?;
        self.rows.iter().position(|r| r.key == at)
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
        ]
    );
}

impl FocusedPanel {
    /// The selected row: the one selected, or else the focused event's.
    fn chosen(&self) -> Option<RowKey> {
        self.selected.or(self.at)
    }

    /// The rows as the core's moves read them, oldest first.
    fn list_rows(&self) -> Vec<ListRow> {
        self.rows
            .iter()
            .map(|r| ListRow {
                key: r.key.0,
                kind: row_kind(r),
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

/// What a row is to the selection, as the event panel draws it
/// (`row_text`): a message, an undecryptable row, a membership or state
/// row as on a timeline panel, and, for a row a timeline would dispatch to
/// a module or the generic fallback, the fallback's stub, since this panel
/// draws it as one line saying it does not draw it.
fn row_kind(row: &TimelineRow) -> RowKind {
    match row.content {
        RowContent::Virtual(_) => RowKind::Virtual,
        RowContent::Message { .. } => RowKind::Message,
        RowContent::Undecryptable => RowKind::Undecryptable,
        RowContent::Other => RowKind::Other,
        RowContent::Typed { .. }
        | RowContent::OtherMessageLike { .. }
        | RowContent::OtherState { .. }
        | RowContent::UnknownMsgType { .. } => RowKind::Fallback,
    }
}

/// The workspace's event panels, by their context key, which is also the
/// actor's number for the focused timeline.
#[derive(Default)]
pub(super) struct FocusedUi {
    contexts: HashMap<u64, FocusedPanel>,
    /// What the closed event panels showed, by their context key: the
    /// account, the room and the event, for a panel that comes back
    /// (`history.rs`). An account's are dropped with it.
    closed: HashMap<u64, (usize, RoomKey, FocusTarget)>,
}

impl FocusedUi {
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
                    panel.first_visible = None;
                    panel.step_due = true;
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
                            panel.first_visible = None;
                            panel.step_due = true;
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

    /// The list of event panel `focus`, for the view tests.
    #[cfg(test)]
    pub(super) fn list_of(&self, focus: u64) -> Option<&ListState> {
        self.contexts.get(&focus).map(|f| &f.list)
    }
}

/// What a row says in the event panel, with the key pool's notice for a
/// row it hides (D46).
fn row_text(ws: &Workspace, reader: Reader, row: &TimelineRow) -> Option<String> {
    match (&row.content, row.pool) {
        (RowContent::Message { body }, _) => Some(super::rich_rows::plain_body(row, body)),
        (RowContent::Undecryptable, Some(RowPool::Hidden { by })) => {
            Some(row_actions::hidden_text(&ws.decrypter(reader, by).1))
        }
        (RowContent::Undecryptable, _) => Some(row_actions::UNDECRYPTABLE_TEXT.to_owned()),
        (RowContent::Virtual(_), _) => None,
        _ => Some("An event this panel does not draw".to_owned()),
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
        let Ok(raw) = u32::try_from(account + 1) else {
            return;
        };
        let existing = self
            .focused
            .contexts
            .iter()
            .find(|(_, f)| f.account == account && f.room == room && f.target == target)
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
                .find(|(_, closed)| **closed == (account, room, target))
                .map(|(key, _)| *key);
            let key = before.unwrap_or_else(|| {
                let key = self.next_context;
                self.next_context += 1;
                key
            });
            self.make_focused(key, account, room, target, cx);
            (key, true)
        };
        let facts = PanelFacts {
            context: ContextKey::new(key),
            role: PanelRole::Timeline,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: true,
        };
        self.edit(window, cx, |l| l.open(from, facts, OpenKind::Target));
        if ask {
            self.ask_focused(key, account, room, target);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Makes closed event panel `context` again, if it was one, and asks
    /// its account's actor for its rows.
    pub(super) fn revive_focused(&mut self, context: u64, cx: &mut Context<'_, Self>) {
        let Some(&(account, room, target)) = self.focused.closed.get(&context) else {
            return;
        };
        self.make_focused(context, account, room, target, cx);
        self.ask_focused(context, account, room, target);
        self.data_revision += 1;
        cx.notify();
    }

    /// Forgets what account `index`'s closed event panels showed.
    pub(super) fn forget_focused_account(&mut self, index: usize) {
        self.focused
            .closed
            .retain(|_, (account, ..)| *account != index);
    }

    /// Makes the state of event panel `key`, which has no rows yet.
    fn make_focused(
        &mut self,
        key: u64,
        account: usize,
        room: RoomKey,
        target: FocusTarget,
        cx: &Context<'_, Self>,
    ) {
        self.focused.closed.remove(&key);
        let list = ListState::new(0, ListAlignment::Top, px(OVERDRAW));
        let this = cx.entity().downgrade();
        list.set_scroll_handler(move |event, _window, cx| {
            // Inside the list's borrow: only the event is read, and the
            // workspace hears of it once the borrow has ended (the gpui
            // skill's gotcha 8).
            let start = event.visible_range.start;
            let this = this.clone();
            cx.defer(move |cx| {
                let _heard = this.update(cx, |ws, cx| ws.focused_scrolled(key, start, cx));
            });
        });
        self.focused.contexts.insert(
            key,
            FocusedPanel {
                account,
                room,
                target,
                rows: Vector::new(),
                at: None,
                selected: None,
                loading: Loading::Asked,
                list,
                first_visible: None,
                watch: Rc::new(RefCell::new(PageWatch::idle())),
                step_due: false,
                unfit: false,
            },
        );
    }

    /// Asks `account`'s actor for focused timeline `key` on `target` of
    /// `room`, and marks the panel as waiting for it.
    fn ask_focused(&mut self, key: u64, account: usize, room: RoomKey, target: FocusTarget) {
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
            self.status = Some("Refused: the account has stopped".into());
        }
    }

    /// Forgets the event panels no panel shows any more, and has their
    /// accounts' actors close the focused timelines. Of those shown, a
    /// timeline whose diff did not fit is asked for again, and a watch
    /// whose rows changed is stepped.
    pub(super) fn reconcile_focused(&mut self, cx: &mut Context<'_, Self>) {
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
        for (key, account) in closed {
            // Nothing brings back a panel of a removed account (LT-32).
            let kept = self.accounts.get(account).is_some_and(|a| !a.removed);
            let gone = self.focused.contexts.remove(&key);
            if let Some(gone) = gone.filter(|_| kept) {
                self.focused
                    .closed
                    .insert(key, (account, gone.room, gone.target));
            }
            if let Some(model) = self.accounts.get(account) {
                let _sent = model
                    .handle
                    .command(Command::Focus(FocusCommand::Close { focus: key }));
            }
        }
        let unfit: Vec<(u64, usize, RoomKey, FocusTarget)> = self
            .focused
            .contexts
            .iter()
            .filter(|(_, f)| f.unfit && f.loading == Loading::Shown)
            .map(|(key, f)| (*key, f.account, f.room, f.target))
            .collect();
        for (key, account, room, target) in unfit {
            self.status = Some(
                "A change to the event's context did not fit its rows; it is loaded again".into(),
            );
            self.ask_focused(key, account, room, target);
        }
        let due: Vec<u64> = self
            .focused
            .contexts
            .iter()
            .filter(|(_, f)| f.step_due)
            .map(|(key, _)| *key)
            .collect();
        for key in due {
            self.step_focused_paging(key, cx);
        }
    }

    /// Event panel `focus`'s list scrolled: its first row on screen is
    /// `start`, and its watch is stepped once.
    fn focused_scrolled(&mut self, focus: u64, start: usize, cx: &mut Context<'_, Self>) {
        if let Some(panel) = self.focused.contexts.get_mut(&focus) {
            panel.first_visible = Some(start);
            self.step_focused_paging(focus, cx);
        }
    }

    /// Steps event panel `focus`'s paging watch with what it shows, and
    /// sends one request for older rows when it asks (TL-11).
    fn step_focused_paging(&mut self, focus: u64, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.focused.contexts.get_mut(&focus) else {
            return;
        };
        panel.step_due = false;
        let seen = PageSeen {
            first_visible: panel.first_visible,
            selected: panel.chosen_place(),
        };
        let ask = panel.watch.borrow_mut().step(seen);
        if ask {
            let account = panel.account;
            let watch = Rc::downgrade(&panel.watch);
            self.paginate_focused(focus, account, watch, cx);
        }
    }

    /// Sends the one request the watch asked for to the account's actor,
    /// and reports its outcome to that watch, a failure, a dropped answer
    /// and a command the actor could not take included (TL-12). Nothing is
    /// stepped on the answer, as on a timeline panel.
    fn paginate_focused(
        &mut self,
        focus: u64,
        account: usize,
        watch: Weak<RefCell<PageWatch>>,
        cx: &mut Context<'_, Self>,
    ) {
        let report = move |watch: &Weak<RefCell<PageWatch>>, outcome: PageOutcome| {
            if let Some(watch) = watch.upgrade() {
                let _again = watch.borrow_mut().answered(outcome);
            }
        };
        let (done, answer) = page_reply();
        let sent = self.accounts.get(account).is_some_and(|m| {
            m.handle
                .command(Command::Focus(FocusCommand::Paginate { focus, done }))
                .is_ok()
        });
        if !sent {
            report(&watch, PageOutcome::Failed);
            return;
        }
        cx.spawn(async move |this, cx| {
            let outcome = match answer.await {
                Ok(PageAnswer::Loaded { reached_start }) => PageOutcome::Loaded { reached_start },
                Ok(PageAnswer::Failed) | Err(_) => PageOutcome::Failed,
            };
            report(&watch, outcome);
            let _updated = this.update(cx, |this, cx| {
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// An event panel's tab title.
    pub(super) fn focused_title(&self, reader: Reader, account: usize, room: RoomKey) -> String {
        self.accounts.get(account).map_or_else(
            || "Event".to_owned(),
            |a| format!("Event in {} - {}", a.room_name(room), a.name(reader)),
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
            Loading::Asked => Some("Loading the event and its context"),
            Loading::Failed => Some("The event could not be loaded"),
            Loading::Shown if focused.at.is_none() => Some("The event is not among the rows"),
            Loading::Shown => None,
        };
        let rows = list(
            focused.list.clone(),
            cx.processor(move |this: &mut Self, ix: usize, _window, _cx| {
                this.render_focused_row(panel, focus, ix)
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
                div()
                    .id(SharedString::from(format!("event-{p}-rows")))
                    .role(Role::List)
                    .aria_label("The event and its context")
                    .accessibility_id(format!("kyubi.panel.{EVENT_VIEW}.{p}.rows"))
                    .flex()
                    .flex_col()
                    .flex_grow(1.)
                    .min_h_0()
                    .child(rows),
            )
            .into_any_element()
    }

    /// Draws row `ix` of event panel `focus`: a row nothing draws, such as
    /// a day divider, is an item without height.
    fn render_focused_row(&self, panel: PanelId, focus: u64, ix: usize) -> AnyElement {
        let p = panel.raw();
        let Some(focused) = self.focused.contexts.get(&focus) else {
            return div().into_any_element();
        };
        let Some(row) = focused.rows.get(ix) else {
            return div().into_any_element();
        };
        let (Some(text), Some(said)) = (
            row_text(self, Reader::Eye, row),
            row_text(self, Reader::Tree, row),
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
        let mut label = format!("{}: {said}", row.sender_name);
        if let Some(b) = &badge {
            label.push_str(", ");
            label.push_str(b);
        }
        let frame = RowFrame {
            view: EVENT_VIEW,
            id: format!("event-{p}-row"),
            role: Role::ListItem,
            panel: p,
            place: (focused.account, focused.room),
            row,
            at: None,
            selected,
            shown: self.selection_shown(p),
            label,
            select: Box::new(actions::SelectRow { row: key }),
        };
        self.row_frame(frame, vec![div().child(text).into_any_element()])
            .into_any_element()
    }

    /// An event panel's view model: its event rows, each with how it
    /// stands in the key pool.
    pub(super) fn focused_model(&self, focus: u64) -> Option<ModelSnap> {
        let focused = self.focused.contexts.get(&focus)?;
        let model = self.accounts.get(focused.account)?;
        let rows = focused
            .rows
            .iter()
            .filter(|r| !matches!(r.content, RowContent::Virtual(_)))
            .map(|r| RowSnap {
                key: r.key.0,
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
                    RowContent::Message { body } => Some(super::rich_rows::plain_body(r, body)),
                    _ => None,
                },
                undecryptable: r.content == RowContent::Undecryptable,
                pinned: r.pinned,
                pool: r.pool.map(|pool| self.pool_snap(pool)),
                thread: None,
                rich: None,
                time: r.time,
            })
            .collect();
        Some(ModelSnap::Event {
            account: focused.account + 1,
            account_label: model.label.clone(),
            room: focused.room.0,
            room_name: model.room_name(focused.room),
            opened_from: match focused.target {
                FocusTarget::Pinned(_) => "pinned",
                FocusTarget::Thread(_) => "thread",
                FocusTarget::Link(_) => "link",
            },
            state: focused.loading.name(),
            rows,
            target: focused.at.map(|k| k.0),
            selected: focused.chosen().map(|k| k.0),
        })
    }

    /// `event::SelectRow`: selects row `row` of the focused event panel, if
    /// the panel shows it.
    pub(super) fn select_event_row(&mut self, row: u64, cx: &mut Context<'_, Self>) {
        let PanelKind::Event(_, _, focus) = self.panel_kind(self.layout.focused_panel()) else {
            self.status = Some("Refused: the focused panel is no event panel".into());
            cx.notify();
            return;
        };
        match self.focused.contexts.get_mut(&focus) {
            Some(panel) if panel.rows.iter().any(|r| r.key.0 == row) => {
                panel.selected = Some(RowKey(row));
                self.status = None;
            }
            _ => self.status = Some("Refused: the event panel shows no such row".into()),
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `event::SelectNextRow` and the other moves: moves the focused event
    /// panel's selection by `step` where the core says (TL-4 to TL-7),
    /// reveals the row, and steps the panel's watch with its place (TL-11),
    /// as a timeline panel's moves do. Nothing moves where the panel holds
    /// no row the selection may rest on.
    pub(super) fn move_event_row(&mut self, step: Move, cx: &mut Context<'_, Self>) {
        let PanelKind::Event(_, _, focus) = self.panel_kind(self.layout.focused_panel()) else {
            return;
        };
        let Some(panel) = self.focused.contexts.get_mut(&focus) else {
            return;
        };
        let rows = panel.list_rows();
        // As on a timeline panel, the rows on screen are not passed; the
        // panel always has a row selected once its rows are in.
        if let Some(to) = move_selection(&rows, panel.chosen().map(|k| k.0), None, step) {
            panel.selected = rows.get(to.place).map(|r| RowKey(r.key));
            panel.list.scroll_to_reveal_item(to.place);
        }
        self.step_focused_paging(focus, cx);
        self.data_revision += 1;
        cx.notify();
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
