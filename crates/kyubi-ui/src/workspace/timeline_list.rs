// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A timeline panel's list ([verification.md §36](../../../docs/verification.md#36-timeline-list);
//! [gpui.md, The timeline](../../../docs/implementation/gpui.md#the-timeline)).
//! Each timeline panel draws its account's mirror of the timeline through a
//! GPUI `ListState` that holds one item for each row of the mirror, oldest
//! first, drawn or not: a row nothing draws is an item without height. Three
//! decisions are the core's (`kyubi_core::timeline_list`, D15): which call
//! on the list follows each diff (`list_call`, asked in
//! `AccountModel::apply_timeline`), where the selection rests and goes
//! (`selection_place`, `move_selection`, `selection_after`), and when the
//! panel asks its account's actor for older rows (`PageWatch`). This file
//! converts their inputs and carries out their answers. It compares no
//! places and decides on no page.
//!
//! **The rows on screen** are read from what the list drew in its latest
//! layout (§36, readings 38 and 43). Each row's element carries a canvas
//! that records the row's place and bounds when the list prepaints it
//! (`Record`); a render after a prepaint begins a new record, so of the
//! passes an autoscroll request makes the list prepaint in one frame only
//! the last counts (`gpui` 0.3.0, `list.rs`, `prepaint_items`). The
//! rows on screen are the recorded rows whose bounds meet the list's own
//! (`ListState::viewport_bounds`), which leaves out a focused row the list
//! draws off screen (`layout_items`). The lowest and highest of them are the
//! `Screen` that `move_selection` and the paging watch take; it is none
//! while the rows have changed since the record (a batch, or a change of
//! what they show), and none for a list never laid out.
//!
//! When the core is asked (§36, reading 41):
//!
//! - after every batch of a timeline's diffs: each panel that shows it makes
//!   the batch's calls on its list; the timeline's watch hears `replaced`
//!   when the batch replaced the list; each panel's selection is asked
//!   again (`selection_after`). No step: the layout that follows steps;
//! - after a gate or a setting changed what the rows show: each panel's
//!   selection is asked again and its list measured again, with no step;
//! - after each frame, for each panel whose list was laid out with its rows
//!   as they are and drew other rows on screen, or other rows, than the
//!   panel's previous step saw (its first layout included): the watch is
//!   stepped, deferred out of the draw;
//! - after a move of the selection (`j`, `k`, `g g`, `shift-g`) or a
//!   selection by key: following the tail is resumed for the newest row
//!   and paused for any other, which is revealed (TL-7), and the watch is
//!   stepped at once. `j` and `k` pressed while the rows have changed since
//!   the list's latest layout wait for the next layout and move by its rows
//!   on screen (reading 44);
//! - after an answer for which `answered` says so (TL-19): the watch is
//!   stepped for every panel that shows the timeline (reading 40).
//!
//! A request that a press asks for in its own handler goes at once. Every
//! other one, a layout's, an answer's and that of a move that waited for a
//! layout, takes its account's turn in the workspace's one queue
//! (`page_turns.rs`; D11, D332, reading 42).
//!
//! A timeline built again (for a new claim set, D55) gives its rows new
//! keys, and the actor sends with each batch the pairs of keys whose rows
//! stand for one event (`Keys::carry`). Before the core is asked about such
//! a batch, what the panels hold by a key (the selection, the reply target,
//! a waiting confirmation or send, the revealed spoilers and the source
//! panels' rows) moves to the new key, and the keys the list held before
//! are read through the same pairs, so the core compares the selection in
//! one set of keys. A batch that replaces the list (EF-10) drops its scroll
//! position; a list that did not follow its tail is put back at the row that
//! stood at the top of its view, by key, and as far into it. When the new
//! rows hold no row for that event the list is left at its end: where it
//! should stand then is not decided yet (TODO.md, "A timeline rebuilt for a
//! new claim set keeps its place").
//!
//! One watch serves all the panels of a timeline, so one request is
//! outstanding for it at a time (TL-12), and a timeline built again gets a
//! new one. The task that waits for an answer, and one that waits for its
//! account's turn, hold the watch weakly, so the answer reaches
//! the watch that asked and no other, and a request whose watch is gone is
//! not sent.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::{Rc, Weak};

use gpui::{
    AnyElement, Bounds, Context, FollowMode, IntoElement as _, ListAlignment, ListOffset,
    ListState, ParentElement as _, Pixels, Styled as _, canvas, div, px,
};
use kyubi_core::key_pool::RowKind;
use kyubi_core::person::Cause;
use kyubi_core::renderer::UnsupportedEvents;
use kyubi_core::timeline_list::{
    ListCall, ListRow, Move, PageMove, PageOutcome, PageSeen, PageWatch, Screen, Selected,
    move_selection, page_selection, selection_after, selection_place,
};
use kyubi_matrix::account::actor::{Command, PageAnswer, page_reply};
use kyubi_matrix::account::device_blocks::BlockOf;
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::account::rows::{RoomKey, RowKey, TimelineRow};
use kyubi_matrix::account::threads::ThreadKey;

use super::device_blocks::{Part, Parts, Why};
use super::drafts::ReplyTo;
use super::page_turns::AskedBy;
use super::person::Whom;
use super::runs::{LastRuns, Run};
use super::send_as::PendingSend;
use super::shared_rooms::Act;
use super::{PanelId, PanelKind, Workspace};
use crate::accounts::TimelineBatch;

/// How far above and below the viewport a timeline's list measures rows
/// (`ListState::new`'s overdraw).
const OVERDRAW: f32 = 400.;

/// What `timeline::ReturnToRow` says before the first jump.
pub(super) const NO_EARLIER_ROW: &str = "No other message was selected before";

/// What it says once that message has left the list.
pub(super) const EARLIER_ROW_GONE: &str = "Refused: that message is not here any more";

/// What a list drew in its latest layout.
#[derive(Default)]
struct Drawn {
    /// Whether the list has prepainted a row: it has been laid out with
    /// rows at least once.
    laid_out: bool,
    /// The revision of the rows the list was last rendered with.
    revision: u64,
    /// Whether the latest row was prepainted rather than rendered: the next
    /// render begins a pass of its own, in a new frame or after a pass an
    /// autoscroll request broke off.
    prepainted: bool,
    /// The rows the latest pass prepainted: each one's place and bounds.
    rows: Vec<(usize, Bounds<Pixels>)>,
}

/// A list's record of what it drew, shared with the canvases of its rows,
/// which write it while the list prepaints them (inside the list's own
/// borrow, so they touch nothing but the record).
#[derive(Clone, Default)]
pub(super) struct Record(Rc<RefCell<Drawn>>);

/// What a list's record says of its rows on screen.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum OnScreen {
    /// The list has not been laid out with rows.
    Never,
    /// The rows have changed since the latest layout.
    Stale,
    /// The rows on screen as the latest layout drew them, none where it
    /// drew no row in the list's view.
    Drawn(Option<Screen>),
}

impl Record {
    /// Row `place`'s element, as the list renders it while its rows are at
    /// `revision`: the row's own element, and a canvas over it that records
    /// its place and bounds when the list prepaints it.
    pub(super) fn row(&self, place: usize, revision: u64, row: AnyElement) -> AnyElement {
        {
            let mut drawn = self.0.borrow_mut();
            if drawn.prepainted {
                drawn.rows.clear();
                drawn.prepainted = false;
            }
            drawn.revision = revision;
        }
        let drawn = Rc::clone(&self.0);
        div()
            .relative()
            .w_full()
            .child(row)
            .child(
                canvas(
                    move |bounds, _window, _cx| {
                        let mut drawn = drawn.borrow_mut();
                        drawn.prepainted = true;
                        drawn.laid_out = true;
                        drawn.rows.push((place, bounds));
                    },
                    |_bounds, (), _window, _cx| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .into_any_element()
    }

    /// The rows on screen of `list`, whose rows are now at `revision`: the
    /// first and the last of the recorded rows whose bounds meet the list's.
    /// Never called inside the list's borrow.
    pub(super) fn on_screen(&self, list: &ListState, revision: u64) -> OnScreen {
        let drawn = self.0.borrow();
        // Rows that changed since the latest render are stale even when no
        // render has drawn a row yet: a list filled after an empty first
        // layout waits for the layout of its rows.
        if drawn.revision != revision {
            return OnScreen::Stale;
        }
        if !drawn.laid_out {
            return OnScreen::Never;
        }
        let view = list.viewport_bounds();
        let mut on = drawn
            .rows
            .iter()
            .filter(|(_, bounds)| bounds.intersects(&view))
            .map(|(place, _)| *place);
        let screen = on.next().map(|place| {
            let (first, last) = on.fold((place, place), |(lo, hi), p| (lo.min(p), hi.max(p)));
            Screen {
                first,
                end: last.saturating_add(1),
            }
        });
        OnScreen::Drawn(screen)
    }

    /// The places of the rows the latest pass prepainted, in order, for the
    /// view tests.
    #[cfg(test)]
    pub(super) fn prepainted(&self) -> Vec<usize> {
        self.0
            .borrow()
            .rows
            .iter()
            .map(|(place, _)| *place)
            .collect()
    }
}

/// The rows on screen as a step or a move passes them: those of the latest
/// layout, none while that layout is stale or there is none.
pub(super) fn screen_of(on: OnScreen) -> Option<Screen> {
    match on {
        OnScreen::Drawn(screen) => screen,
        OnScreen::Never | OnScreen::Stale => None,
    }
}

/// A key that moves a panel's selection: by a row or to an end, or by a
/// page.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum RowMove {
    /// `j`, `k`, `g g` and `shift-g`.
    Step(Move),
    /// `ctrl-d`, `ctrl-u`, `pagedown` and `pageup`.
    Page(PageMove),
    /// `escape` in the composer: to the newest row on screen, whatever was
    /// selected, and nothing scrolls (D863).
    FromComposer,
}

impl From<Move> for RowMove {
    fn from(step: Move) -> Self {
        Self::Step(step)
    }
}

impl From<PageMove> for RowMove {
    fn from(step: PageMove) -> Self {
        Self::Page(step)
    }
}

impl RowMove {
    /// Where the move takes a selection on `selected`, as the core says
    /// (TL-4 to TL-7, TL-15 to TL-18).
    pub(super) fn to(
        self,
        rows: &[ListRow],
        selected: Option<u64>,
        screen: Option<Screen>,
    ) -> Option<Selected> {
        match self {
            Self::Step(step) => move_selection(rows, selected, screen, step),
            Self::Page(step) => page_selection(rows, selected, screen, step),
            // From no selection `Prev` goes to the newest row on screen
            // (TL-18).
            Self::FromComposer => move_selection(rows, None, screen, Move::Prev),
        }
    }

    /// Whether it leaves the selected row for a place that has nothing to
    /// do with it, so that `timeline::ReturnToRow` leads back.
    const fn is_a_jump(self) -> bool {
        matches!(
            self,
            Self::FromComposer | Self::Step(Move::Oldest | Move::Newest)
        )
    }
}

/// Whether a move waits for the next layout (§36, reading 44): `j`, `k`, the
/// paging keys and `escape` in the composer read the rows on screen, so they wait while the rows
/// have changed since the latest layout, and every move waits behind one
/// that waits, so the keys keep their order.
pub(super) fn waits(step: RowMove, on: OnScreen, queued: bool) -> bool {
    let reads_the_screen = matches!(
        step,
        RowMove::Step(Move::Next | Move::Prev) | RowMove::Page(_) | RowMove::FromComposer
    );
    queued || (reads_the_screen && on == OnScreen::Stale)
}

/// A timeline panel's list.
pub(super) struct PanelList {
    /// The list GPUI draws.
    pub(super) list: ListState,
    /// The revision of the rows: it moves with every batch that changed
    /// them and every change of what they show.
    revision: u64,
    /// What the list drew in its latest layout.
    record: Record,
    /// What the panel's latest step saw: the rows' revision and the rows on
    /// screen. None before its first step.
    stepped: Option<(u64, Option<Screen>)>,
    /// Moves pressed while the rows had changed since the latest layout,
    /// waiting for the next one, in order.
    waiting: VecDeque<RowMove>,
    /// How its rows stood among their senders' messages when they were last
    /// drawn (D264).
    runs: LastRuns,
    /// How the changes of its rows stood when they were last drawn.
    places: super::changes::LastPlaces,
}

impl PanelList {
    fn on_screen(&self) -> OnScreen {
        self.record.on_screen(&self.list, self.revision)
    }
}

/// One request to an account's homeserver that is not sent yet: for older
/// rows, which a step asked for, or for what timelines that opened or closed
/// need. The watch is held weakly: a request whose watch is gone by its turn
/// is not sent.
pub(super) enum Ask {
    /// A timeline panel's, for its timeline's watch.
    Timeline {
        account: usize,
        room: RoomKey,
        watch: Weak<RefCell<PageWatch>>,
    },
    /// An event panel's, for its own watch.
    Event {
        account: usize,
        focus: u64,
        watch: Weak<RefCell<PageWatch>>,
    },
    /// An account's, about the person a view of another account shows (D442),
    /// for the user's act.
    Person {
        account: usize,
        whom: Whom,
        cause: Cause,
        act: Weak<Act>,
    },
    /// A thread panel's, for its thread's watch.
    Thread {
        account: usize,
        room: RoomKey,
        thread: ThreadKey,
        watch: Weak<RefCell<PageWatch>>,
    },
    /// An account's, about a person whose device it is to block and does not
    /// know (D444), for the user's act `id`.
    Block {
        account: usize,
        of: Box<BlockOf>,
        id: u64,
        parts: Weak<Parts>,
    },
    /// The next replied-to message of an account's line, for the messages
    /// that wait in it (`quotes.rs`, D690).
    Quotes {
        account: usize,
        waiting: Weak<RefCell<Vec<u64>>>,
    },
    /// One replied-to message that the user pressed *Try again* for.
    Pressed { account: usize, quote: u64 },
    /// What the timelines the account opened and closed since its last such
    /// request need: first screens, members and room subscriptions.
    Fetch { account: usize },
}

impl Ask {
    pub(super) fn account(&self) -> usize {
        match self {
            Self::Timeline { account, .. }
            | Self::Event { account, .. }
            | Self::Person { account, .. }
            | Self::Thread { account, .. }
            | Self::Block { account, .. }
            | Self::Quotes { account, .. }
            | Self::Pressed { account, .. }
            | Self::Fetch { account } => *account,
        }
    }

    /// Whether the watch that asked is still there: its timeline was neither
    /// closed nor built again. For replied-to messages, whether any waits. A
    /// fetch is always wanted: with nothing left to ask for, the actor asks
    /// nothing.
    pub(super) fn is_wanted(&self) -> bool {
        match self {
            Self::Timeline { watch, .. }
            | Self::Event { watch, .. }
            | Self::Thread { watch, .. } => watch.strong_count() > 0,
            // The view is still there and the user did not ask again since.
            Self::Person { act, .. } => act.strong_count() > 0,
            Self::Block { parts, .. } => parts.strong_count() > 0,
            Self::Quotes { waiting, .. } => waiting
                .upgrade()
                .is_some_and(|waiting| !waiting.borrow().is_empty()),
            Self::Pressed { .. } | Self::Fetch { .. } => true,
        }
    }

    /// Ends the request unsent, as a failure (TL-12): no step follows. The
    /// replied-to messages that wait go on waiting, and since they do, no
    /// frame takes another turn for them.
    pub(super) fn fail(&self) {
        if let Self::Timeline { watch, .. } | Self::Event { watch, .. } | Self::Thread { watch, .. } =
            self
            && let Some(watch) = watch.upgrade()
        {
            let _again = watch.borrow_mut().answered(PageOutcome::Failed);
        }
        if let Self::Person { account, act, .. } = self
            && let Some(act) = act.upgrade()
        {
            act.ends(*account, true);
        }
        if let Self::Block { account, parts, .. } = self
            && let Some(parts) = parts.upgrade()
        {
            let failed = Part::Failed(Why::NoTurn);
            parts.borrow_mut().insert(*account, failed);
        }
    }
}

/// The lists of the window's timeline panels and the paging watches of the
/// timelines they show.
#[derive(Default)]
pub(super) struct TimelineLists {
    /// Each timeline panel's list, by `PanelId`.
    panels: HashMap<u64, PanelList>,
    /// The paging watch of each timeline shown, by (account index, room).
    watches: HashMap<(usize, RoomKey), Rc<RefCell<PageWatch>>>,
    /// Whether the check after the frame being drawn is scheduled.
    check_due: bool,
}

impl TimelineLists {
    /// Forgets every panel's list, for a newly loaded workspace whose panel
    /// numbers mean other panels (`layouts.rs`). The paging watches are
    /// kept by timeline, not by panel, and stay.
    pub(super) fn forget_panels(&mut self) {
        self.panels.clear();
    }

    /// The paging watch of (`account`, `room`).
    fn watch(&mut self, account: usize, room: RoomKey) -> Rc<RefCell<PageWatch>> {
        let watch = self.watches.entry((account, room));
        Rc::clone(watch.or_insert_with(|| Rc::new(RefCell::new(PageWatch::idle()))))
    }

    /// Forgets the paging watch of a timeline built again: the next step
    /// starts a new one, and an answer to the old one's request reaches
    /// nothing.
    pub(super) fn rebuilt(&mut self, account: usize, room: RoomKey) {
        self.watches.remove(&(account, room));
    }

    /// Measures every row of every list again, each list keeping its place:
    /// the zoom changed every height (D170).
    pub(super) fn remeasure(&self) {
        for shown in self.panels.values() {
            shown.list.remeasure();
        }
    }

    /// Has panel `panel`'s list measure again the rows that gained or lost
    /// their head since they were last drawn (D264), and those whose change
    /// stands otherwise in its run (D1030).
    pub(super) fn settle_runs(
        &self,
        panel: u64,
        rows: &eyeball_im::Vector<TimelineRow>,
        runs: &[Run],
        stood: &[super::changes::Stood],
    ) {
        if let Some(shown) = self.panels.get(&panel) {
            shown.runs.settle(&shown.list, rows, runs);
            shown.places.settle(&shown.list, rows, stood);
        }
    }

    /// Whether panel `panel` last drew the message `key` as one that arrived
    /// late (D701).
    pub(super) fn late(&self, panel: u64, key: RowKey) -> bool {
        let shown = self.panels.get(&panel);
        shown.is_some_and(|shown| shown.runs.late(key))
    }

    /// The rows on screen of `panel` as its list's latest layout drew them,
    /// if it is a timeline panel that was drawn.
    pub(super) fn on_screen(&self, panel: u64) -> Option<OnScreen> {
        self.panels.get(&panel).map(PanelList::on_screen)
    }

    /// The revision of the rows `panel` shows, 0 before it has a list.
    pub(super) fn revision(&self, panel: u64) -> u64 {
        self.panels.get(&panel).map_or(0, |shown| shown.revision)
    }

    /// The list of `panel`, if it is a timeline panel that was drawn.
    pub(super) fn list(&self, panel: u64) -> Option<&ListState> {
        self.panels.get(&panel).map(|p| &p.list)
    }

    /// Row `place`'s element of `panel`'s list, with the canvas that
    /// records where the list draws it.
    pub(super) fn drawn_row(&self, panel: u64, place: usize, row: AnyElement) -> AnyElement {
        match self.panels.get(&panel) {
            Some(shown) => shown.record.row(place, shown.revision, row),
            None => row,
        }
    }

    /// The rows on screen of `panel` as `first..end`, for the view tests.
    #[cfg(test)]
    pub(super) fn screen_of(&self, panel: u64) -> Option<(usize, usize)> {
        let shown = self.panels.get(&panel)?;
        screen_of(shown.on_screen()).map(|s| (s.first, s.end))
    }

    /// The places of the rows `panel`'s list prepainted in its latest pass,
    /// for the view tests.
    #[cfg(test)]
    pub(super) fn prepainted(&self, panel: u64) -> Vec<usize> {
        self.panels
            .get(&panel)
            .map_or_else(Vec::new, |shown| shown.record.prepainted())
    }

    /// Where `panel`'s list stands, for a batch that replaces its rows: the
    /// key of the row at the top of its view, read from `before` (the keys
    /// the list held), and how far into that row. None when the list
    /// follows its tail or stands at its end, which the batch keeps.
    fn anchor(&self, panel: u64, before: &[u64]) -> Option<(u64, Pixels)> {
        let list = self.list(panel)?;
        if list.is_following_tail() {
            return None;
        }
        let top = list.logical_scroll_top();
        before
            .get(top.item_ix)
            .map(|key| (*key, top.offset_in_item))
    }

    /// Puts `panel`'s list back where `anchor` says it stood, at the row of
    /// `rows` with its key (as `carried` moved it), which pauses following
    /// the tail. A key no row holds leaves the list where it is.
    fn restore(
        &self,
        panel: u64,
        anchor: (u64, Pixels),
        rows: &[ListRow],
        carried: &HashMap<u64, u64>,
    ) {
        let (key, offset_in_item) = anchor;
        let key = carried.get(&key).copied().unwrap_or(key);
        let (Some(list), Some(item_ix)) =
            (self.list(panel), rows.iter().position(|r| r.key == key))
        else {
            return;
        };
        list.scroll_to(ListOffset {
            item_ix,
            offset_in_item,
        });
    }

    /// Whether `panel` draws its newest row, read from its list: it follows
    /// the tail, or it is scrolled to the end. A panel without a list draws
    /// nothing yet. GPUI takes up following again only in its next layout
    /// after the view reached the end; the end itself is known from the
    /// scroll event on, so a receipt does not wait for another frame.
    pub(super) fn at_tail(&self, panel: u64) -> bool {
        self.list(panel)
            .is_some_and(|list| list.is_following_tail() || list.is_scrolled_to_end() == Some(true))
    }
}

/// Scrolls `list` until row `place` is in view. GPUI counts a row it has
/// not measured as one without height (gpui 0.3.0, `list.rs`,
/// `scroll_to_reveal_item`), so with such a row on the way down it would stop
/// short (B520): the row goes to the top of the view then.
pub(super) fn reveal_row(list: &ListState, place: usize) {
    let top = list.logical_scroll_top().item_ix;
    if (top..=place).all(|row| list.bounds_for_item(row).is_some()) {
        list.scroll_to_reveal_item(place);
    } else {
        list.scroll_to(ListOffset {
            item_ix: place,
            offset_in_item: px(0.),
        });
    }
}

/// Carries out one call of the core's on a list (TL-1). Rows hold no focus
/// handle yet, so a replaced row is spliced with none.
fn carry_out(list: &ListState, call: ListCall) {
    match call {
        ListCall::Splice { start, end, count } => list.splice(start..end, count),
        ListCall::Replace { index } => list.splice(index..index + 1, 1),
        ListCall::Reset { count } => list.reset(count),
        ListCall::Nothing | ListCall::Unfit => {}
    }
}

impl Workspace {
    /// The timeline panels, by raw ID, that show (`account`, `room`).
    pub(super) fn panels_of(&self, account: usize, room: RoomKey) -> Vec<u64> {
        self.layout
            .panels()
            .into_iter()
            .filter(|p| self.panel_kind(*p) == PanelKind::Timeline(account, room))
            .map(|p| p.raw())
            .collect()
    }

    /// The timeline panels the layout holds, by raw ID, with what each
    /// shows.
    fn timeline_panels(&self) -> Vec<(u64, usize, RoomKey)> {
        self.layout
            .panels()
            .into_iter()
            .filter_map(|p| match self.panel_kind(p) {
                PanelKind::Timeline(account, room) => Some((p.raw(), account, room)),
                _ => None,
            })
            .collect()
    }

    /// The rows of (`account`, `room`) as the selection reads them: every
    /// row of the mirror, in its order, with its key and the kind the panel
    /// draws it by (KS-35; a module's row and the fallback's by the core's
    /// choice for the room, D55).
    pub(super) fn list_rows(&self, account: usize, room: RoomKey, cx: &gpui::App) -> Vec<ListRow> {
        self.rows_as(account, room, cx, |row, kind| ListRow {
            key: row.key.0,
            kind,
        })
    }

    /// Whether the mirror of (`account`, `room`) holds a row.
    pub(super) fn has_rows(&self, account: usize, room: RoomKey) -> bool {
        self.accounts
            .get(account)
            .and_then(|m| m.timelines.get(&room))
            .is_some_and(|rows| !rows.is_empty())
    }

    /// Every row of the mirror of (`account`, `room`), in its order, as `of`
    /// makes it of the row and the kind the panel draws it by.
    pub(super) fn rows_as<T>(
        &self,
        account: usize,
        room: RoomKey,
        cx: &gpui::App,
        of: impl Fn(&TimelineRow, RowKind) -> T,
    ) -> Vec<T> {
        let Some(model) = self.accounts.get(account) else {
            return Vec::new();
        };
        model.timelines.get(&room).map_or_else(Vec::new, |rows| {
            rows.iter()
                .zip(self.stood_now(account, room, cx))
                .map(|(row, stood)| of(row, stood.kind))
                .collect()
        })
    }

    /// How (`account`, `room`) shows an event that nothing draws.
    pub(super) fn unsupported_in(
        &self,
        account: usize,
        room: RoomKey,
        cx: &gpui::App,
    ) -> UnsupportedEvents {
        self.accounts
            .get(account)
            .map_or(UnsupportedEvents::Show, |model| {
                let acct = model.acct.to_string();
                self.features
                    .unsupported_events(account, room, LookupFor::Room, &acct, cx)
            })
    }

    /// The selected key of timeline panel `panel`.
    pub(super) fn selected_key(&self, panel: u64) -> Option<u64> {
        self.timeline_ui
            .get(&panel)
            .and_then(|u| u.selected)
            .map(|k| k.0)
    }

    /// Makes a list for every timeline panel that has none, at the length
    /// of its timeline's mirror, and drops the lists of closed panels and
    /// the watches of timelines no panel shows. Schedules the check that
    /// follows the frame being drawn (`laid_out`).
    pub(super) fn reconcile_lists(&mut self, cx: &mut Context<'_, Self>) {
        self.quotes.begin_frame();
        let shown = self.timeline_panels();
        self.lists
            .panels
            .retain(|raw, _| shown.iter().any(|(p, ..)| p == raw));
        self.lists
            .watches
            .retain(|key, _| shown.iter().any(|(_, a, r)| (*a, *r) == *key));
        for (panel, account, room) in shown {
            if self.lists.panels.contains_key(&panel) {
                continue;
            }
            let len = self
                .accounts
                .get(account)
                .and_then(|m| m.timelines.get(&room))
                .map_or(0, eyeball_im::Vector::len);
            let list = ListState::new(len, ListAlignment::Bottom, px(OVERDRAW));
            list.set_follow_mode(FollowMode::Tail);
            let this = cx.entity().downgrade();
            list.set_scroll_handler(move |_event, _window, cx| {
                // Inside the list's borrow: nothing is read, and the
                // workspace hears of it once the borrow has ended (the gpui
                // skill's gotcha 8). The receipts read whether the list
                // reached its end; the layout that follows the scroll steps
                // the watch.
                let this = this.clone();
                cx.defer(move |cx| {
                    let _heard = this.update(cx, |this, cx| {
                        this.reader_acted(panel, cx);
                        cx.notify();
                    });
                });
            });
            self.lists.panels.insert(
                panel,
                PanelList {
                    list,
                    revision: 0,
                    record: Record::default(),
                    stepped: None,
                    waiting: VecDeque::new(),
                    runs: LastRuns::default(),
                    places: super::changes::LastPlaces::default(),
                },
            );
        }
        if !self.lists.check_due {
            self.lists.check_due = true;
            let this = cx.entity().downgrade();
            cx.defer(move |cx| {
                let _checked = this.update(cx, Workspace::laid_out);
            });
        }
    }

    /// After a frame: each timeline, event and thread panel takes the moves that
    /// waited for a layout, and each whose list was laid out with its rows
    /// as they are and drew other rows on screen, or other rows, than its
    /// previous step saw, steps its watch. The requests of those moves and
    /// steps take their accounts' turns.
    fn laid_out(&mut self, cx: &mut Context<'_, Self>) {
        self.lists.check_due = false;
        let mut asks = Vec::new();
        for (panel, account, room) in self.timeline_panels() {
            let Some(shown) = self.lists.panels.get_mut(&panel) else {
                continue;
            };
            let waiting: Vec<RowMove> = shown.waiting.drain(..).collect();
            for step in waiting {
                asks.extend(self.move_now(panel, account, room, step, cx));
            }
            self.note_drawn(panel, account, room, cx);
            let Some(shown) = self.lists.panels.get(&panel) else {
                continue;
            };
            let OnScreen::Drawn(screen) = shown.on_screen() else {
                continue;
            };
            if shown.stepped == Some((shown.revision, screen)) {
                continue;
            }
            let rows = self.list_rows(account, room, cx);
            let selected = selection_place(&rows, self.selected_key(panel)).map(|s| s.place);
            asks.extend(self.step_paging(panel, account, room, &rows, selected));
        }
        asks.extend(self.focused_laid_out(cx));
        asks.extend(self.threads_laid_out(cx));
        asks.extend(self.quotes_laid_out());
        self.links_laid_out(cx);
        self.ask_in_turn(asks, cx);
    }

    /// One batch of (`account`, `room`)'s diffs, applied to the mirror:
    /// each panel that shows the timeline makes its calls and asks where
    /// its selection stands. A diff that did not fit is reported, and the
    /// timeline is opened again, which has the actor send its rows again
    /// as a reset. The watch is stepped after the layout that follows.
    pub(super) fn timeline_batch(
        &mut self,
        account: usize,
        room: RoomKey,
        batch: &TimelineBatch,
        cx: &mut Context<'_, Self>,
    ) {
        if batch.unfit {
            self.status = Some(
                "The messages shown were out of step with the account; they are loaded again"
                    .into(),
            );
            if let Some(model) = self.accounts.get(account) {
                let handle = std::sync::Arc::clone(&model.handle);
                self.features.open_timeline(account, &handle, room, cx);
                self.timelines_changed(account, cx);
            }
        }
        let changed = batch
            .calls
            .iter()
            .any(|c| !matches!(c, ListCall::Nothing | ListCall::Unfit));
        let panels = self.panels_of(account, room);
        // A batch that replaces the list drops each list's scroll position:
        // where each stood is read first.
        let anchors: Vec<(u64, (u64, Pixels))> = if batch.replaced {
            panels
                .iter()
                .filter_map(|p| Some((*p, self.lists.anchor(*p, &batch.before)?)))
                .collect()
        } else {
            Vec::new()
        };
        for panel in &panels {
            if let Some(shown) = self.lists.panels.get_mut(panel) {
                for call in &batch.calls {
                    carry_out(&shown.list, *call);
                }
                if changed {
                    shown.revision = shown.revision.wrapping_add(1);
                }
            }
        }
        if batch.replaced
            && let Some(watch) = self.lists.watches.get(&(account, room))
        {
            watch.borrow_mut().replaced();
        }
        self.readers.carry(account, room, &batch.carried);
        self.carry_keys(account, room, &batch.carried, cx);
        let before: Vec<u64> = batch
            .before
            .iter()
            .map(|k| batch.carried.get(k).copied().unwrap_or(*k))
            .collect();
        self.selection_to_runs(account, room, cx);
        let rows = self.list_rows(account, room, cx);
        for (panel, anchor) in anchors {
            self.lists.restore(panel, anchor, &rows, &batch.carried);
        }
        for panel in panels {
            self.relist_messages(panel, &rows, &batch.carried);
            let to = selection_after(&before, &rows, self.selected_key(panel));
            self.settle_selection(panel, &rows, to, false, cx);
        }
        if changed {
            self.reader_batch(account, room, cx);
            // The layout of the new rows is what steps the watch.
            cx.notify();
        }
    }

    /// The timeline of (`account`, `room`) was built again and its watch is
    /// gone, and with it the answer to a page that its readers wait for.
    pub(super) fn reader_page_lost(
        &mut self,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) {
        let lost = PageOutcome::Loaded {
            reached_start: false,
        };
        self.reader_page(account, room, lost, cx);
    }

    /// Asks for a page of rows older than the first of (`account`, `room`),
    /// for a reader that looks for where it stopped. Where a request is under
    /// way its answer serves; where there is nothing older, that is said.
    pub(super) fn ask_older(&mut self, account: usize, room: RoomKey, cx: &mut Context<'_, Self>) {
        let rows = self.list_rows(account, room, cx);
        let watch = self.lists.watch(account, room);
        // The step of a panel that shows its first row.
        let seen = PageSeen {
            first_visible: Some(0),
            selected: None,
        };
        let asks = watch.borrow_mut().step(&rows, seen);
        if asks {
            let ask = Ask::Timeline {
                account,
                room,
                watch: Rc::downgrade(&watch),
            };
            self.ask_in_turn(vec![ask], cx);
        } else if !watch.borrow().waits() {
            let start = PageOutcome::Loaded {
                reached_start: true,
            };
            self.reader_page(account, room, start, cx);
        }
    }

    /// Moves what the panels that show (`account`, `room`) hold by a row's
    /// key to the key `carried` names for it (by the old key, the new), and
    /// the source panels' rows with them. A key `carried` does not name is
    /// kept, as a removed row's key is after any batch.
    fn carry_keys(
        &mut self,
        account: usize,
        room: RoomKey,
        carried: &HashMap<u64, u64>,
        cx: &mut Context<'_, Self>,
    ) {
        if carried.is_empty() {
            return;
        }
        let moved = |key: &mut RowKey| {
            if let Some(to) = carried.get(&key.0) {
                *key = RowKey(*to);
            }
        };
        for panel in self.panels_of(account, room) {
            let Some(ui) = self.timeline_ui.get_mut(&panel) else {
                continue;
            };
            for key in [&mut ui.selected, &mut ui.earlier].into_iter().flatten() {
                moved(key);
            }
            if let Some(reply) = ui.reply_to.as_mut() {
                moved(&mut reply.row);
            }
            if let Some(pending) = ui.confirm.as_mut() {
                moved(&mut pending.row);
                pending.several.iter_mut().for_each(moved);
            }
            if let Some(PendingSend::React { several, .. }) = ui.send_confirm.as_mut() {
                let rows = several.iter_mut().flat_map(|all| &mut all.rows);
                rows.for_each(moved);
            }
            if let Some(
                PendingSend::Text {
                    reply: Some(ReplyTo { row: key, .. }),
                    ..
                }
                | PendingSend::Long {
                    reply: Some(ReplyTo { row: key, .. }),
                    ..
                }
                | PendingSend::React { row: key, .. }
                | PendingSend::Change { row: key, .. },
            ) = ui.send_confirm.as_mut()
            {
                moved(key);
            }
            if let Some(PendingSend::NonText(send)) = ui.send_confirm.as_mut()
                && let Some(key) = send.answers()
            {
                moved(key);
            }
            if let Some(PendingSend::ToBot(send)) = ui.send_confirm.as_mut()
                && let Some(key) = send.pressed_on()
            {
                moved(key);
            }
            ui.spoilers = ui
                .spoilers
                .drain()
                .map(|key| carried.get(&key.0).map_or(key, |to| RowKey(*to)))
                .collect();
            ui.codes = ui
                .codes
                .drain()
                .map(|(key, nth)| (carried.get(&key.0).map_or(key, |to| RowKey(*to)), nth))
                .collect();
            ui.details = ui
                .details
                .drain()
                .map(|(key, d)| (carried.get(&key.0).map_or(key, |to| RowKey(*to)), d))
                .collect();
        }
        self.changes.carry(account, room, carried);
        self.edits.carry(account, room, carried);
        self.drafts.carry(account, room, carried);
        self.carry_viewer((account, room), &moved, cx);
        self.source.carry(account, room, carried);
        self.reports.carry(account, room, carried);
        self.buttons.carry(account, room, carried);
        self.tasks.carry(account, room, carried);
        self.deleting.carry(account, room, carried);
    }

    /// A gate or a setting may have changed what the rows of `account`'s
    /// timelines show: each of its timeline panels asks where its selection
    /// stands and measures its rows again. No row changed places, so
    /// nothing is stepped now; the rows the panels pass may have, so the
    /// layout that follows steps.
    pub(super) fn rows_shown_changed(&mut self, account: usize, cx: &mut Context<'_, Self>) {
        self.threads.remeasure();
        let panels: Vec<(u64, RoomKey)> = self
            .timeline_panels()
            .into_iter()
            .filter(|(_, a, _)| *a == account)
            .map(|(p, _, room)| (p, room))
            .collect();
        self.threads.rows_shown_changed(account);
        for (panel, room) in panels {
            self.selection_to_runs(account, room, cx);
            let rows = self.list_rows(account, room, cx);
            let keys: Vec<u64> = rows.iter().map(|r| r.key).collect();
            self.relist_messages(panel, &rows, &HashMap::new());
            let to = selection_after(&keys, &rows, self.selected_key(panel));
            self.settle_selection(panel, &rows, to, false, cx);
            if let Some(shown) = self.lists.panels.get_mut(&panel) {
                shown.revision = shown.revision.wrapping_add(1);
                shown.list.remeasure();
            }
        }
    }

    /// Stores the key of the row at the place the core answered as
    /// `panel`'s selection, none for none. A move follows the tail again
    /// when the row is the newest, and otherwise pauses following and
    /// reveals the row (TL-7). After a batch, following is left to the
    /// list: a pause there would not hold at the end, where GPUI takes up
    /// following again in its next layout, and the receipts, read before
    /// that layout, would see the panel off its tail for that frame.
    fn settle_selection(
        &mut self,
        panel: u64,
        rows: &[ListRow],
        to: Option<Selected>,
        moved: bool,
        cx: &gpui::App,
    ) {
        let key = to.and_then(|s| rows.get(s.place)).map(|r| RowKey(r.key));
        self.timeline_ui.entry(panel).or_default().selected = key;
        let (Some(at), Some(list)) = (to, self.lists.list(panel).cloned()) else {
            return;
        };
        if !moved {
            return;
        }
        let list = &list;
        let before = self.jump_begins(list);
        if at.newest {
            list.set_follow_mode(FollowMode::Tail);
        } else {
            // A list still following would put its end back in the next
            // layout.
            list.pause_following_tail();
            reveal_row(list, at.place);
        }
        self.jump_ends(before, list, at.newest, cx);
    }

    /// Moves the selection of the focused room or thread by `step`, where the core
    /// says (TL-4 to TL-7, TL-15 to TL-18), with the rows on screen of the
    /// list's latest layout. `j`, `k` and the paging keys pressed while the
    /// rows have changed since that layout wait for the next one (§36,
    /// reading 44).
    pub(super) fn move_row(&mut self, step: impl Into<RowMove>, cx: &mut Context<'_, Self>) {
        let step = step.into();
        let panel = self.layout.focused_panel();
        if let PanelKind::Thread(..) = self.panel_kind(panel) {
            self.move_thread_row(panel, step, cx);
            return;
        }
        let PanelKind::Timeline(account, room) = self.panel_kind(panel) else {
            return;
        };
        // A key during a slide does not wait for it: the list is where the
        // slide led, and the move takes the rows that its next layout draws
        // there.
        let cut = self.end_slide(cx);
        if let Some(shown) = self.lists.panels.get_mut(&panel.raw())
            && waits(step, shown.on_screen(), cut || !shown.waiting.is_empty())
        {
            shown.waiting.push_back(step);
            // A frame is drawn, and the check after it takes the move.
            cx.notify();
            return;
        }
        if let Some(ask) = self.move_now(panel.raw(), account, room, step, cx) {
            self.ask_at_press(ask, cx);
        }
    }

    /// Moves `panel`'s selection by `step` now, with the rows on screen as
    /// its list's latest layout drew them, none while that layout is stale,
    /// and steps the watch at once. Gives the request it asked for, unsent.
    fn move_now(
        &mut self,
        panel: u64,
        account: usize,
        room: RoomKey,
        step: RowMove,
        cx: &mut Context<'_, Self>,
    ) -> Option<Ask> {
        let rows = self.list_rows(account, room, cx);
        let screen = self
            .lists
            .panels
            .get(&panel)
            .and_then(|shown| screen_of(shown.on_screen()));
        let to = step.to(&rows, self.selected_key(panel), screen);
        let before = self.selected_key(panel).map(RowKey);
        self.settle_selection(panel, &rows, to, step != RowMove::FromComposer, cx);
        if step.is_a_jump() {
            self.keep_earlier(panel, before);
        }
        if let Some(at) = self.messages_in(panel) {
            self.message_chosen(at, &rows);
        }
        let ask = self.step_paging(panel, account, room, &rows, to.map(|s| s.place));
        self.readers.point_out(panel, false);
        self.reader_acted(panel, cx);
        self.data_revision += 1;
        cx.notify();
        ask
    }

    /// After a jump from row `before` of timeline panel `panel`: keeps it
    /// for `timeline::ReturnToRow`, unless the jump led nowhere else.
    fn keep_earlier(&mut self, panel: u64, before: Option<RowKey>) {
        let ui = self.timeline_ui.entry(panel).or_default();
        if before.is_some() && before != ui.selected {
            ui.earlier = before;
        }
    }

    /// `timeline::ReturnToRow`: selects the row that was selected before
    /// the last jump and shows it, and keeps the one it leaves, so that the
    /// two change places (D863).
    pub(super) fn return_to_row(&mut self, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        if matches!(self.panel_kind(panel), PanelKind::Thread(..)) {
            self.return_to_thread_row(panel, cx);
            return;
        }
        let ui = self.timeline_ui.get(&panel.raw());
        let (before, earlier) = ui.map_or((None, None), |ui| (ui.selected, ui.earlier));
        let Some(earlier) = earlier else {
            self.status = Some(NO_EARLIER_ROW.into());
            cx.notify();
            return;
        };
        if self.select_key(panel, earlier, AskedBy::Press, cx) {
            self.keep_earlier(panel.raw(), before);
        } else {
            self.refuse(EARLIER_ROW_GONE, cx);
        }
    }

    /// Selects `key` in timeline panel `panel` as [`Self::show_key`] does,
    /// because the user chose it: an open range of ticks is over (D1010).
    pub(super) fn select_key(
        &mut self,
        panel: PanelId,
        key: RowKey,
        by: AskedBy,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let shown = self.show_key(panel, key, by, cx);
        if shown && let Some(at) = self.messages_at(panel) {
            self.message_chosen(at, &self.listed_at(at, cx));
        }
        shown
    }

    /// Selects the row of timeline panel `panel` that the selection goes to
    /// when `key`, a row the mirror holds, is one it may not rest on (TL-9):
    /// the nearest after it, or else before it. Says whether there is one.
    pub(super) fn select_beside(
        &mut self,
        panel: PanelId,
        key: RowKey,
        by: AskedBy,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let PanelKind::Timeline(account, room) = self.panel_kind(panel) else {
            return false;
        };
        let rows = self.list_rows(account, room, cx);
        let keys: Vec<u64> = rows.iter().map(|r| r.key).collect();
        let beside = selection_after(&keys, &rows, Some(key.0));
        beside
            .and_then(|at| rows.get(at.place))
            .is_some_and(|row| self.select_key(panel, RowKey(row.key), by, cx))
    }

    /// Selects `key` in timeline panel `panel`, where the core finds a row
    /// of it the selection may rest on (TL-4), reveals it and steps the
    /// watch, whose request goes at once where `by` is the press itself. Says
    /// whether it found one; nothing changes when it did not.
    pub(super) fn show_key(
        &mut self,
        panel: PanelId,
        key: RowKey,
        by: AskedBy,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let PanelKind::Timeline(account, room) = self.panel_kind(panel) else {
            return false;
        };
        // A change that is folded into a run gets its own line first.
        self.unfold_to(account, room, key, cx);
        let rows = self.list_rows(account, room, cx);
        let Some(at) = selection_place(&rows, Some(key.0)) else {
            return false;
        };
        self.settle_selection(panel.raw(), &rows, Some(at), true, cx);
        self.readers.point_out(panel.raw(), false);
        self.reader_acted(panel.raw(), cx);
        if let Some(ask) = self.step_paging(panel.raw(), account, room, &rows, Some(at.place)) {
            match by {
                AskedBy::Press => self.ask_at_press(ask, cx),
                AskedBy::Later => self.ask_in_turn(vec![ask], cx),
            }
        }
        self.data_revision += 1;
        cx.notify();
        true
    }

    /// Steps the paging watch of (`account`, `room`) with `rows`, the
    /// mirror's rows as `list_rows` gives them, `panel`'s first row on
    /// screen as its list's latest layout of those rows drew it, and the
    /// selected row's place (TL-11). Notes what the step saw, and gives the
    /// request it asked for, unsent.
    fn step_paging(
        &mut self,
        panel: u64,
        account: usize,
        room: RoomKey,
        rows: &[ListRow],
        selected: Option<usize>,
    ) -> Option<Ask> {
        let screen = match self.lists.panels.get_mut(&panel) {
            Some(shown) => {
                let screen = screen_of(shown.on_screen());
                shown.stepped = Some((shown.revision, screen));
                screen
            }
            None => None,
        };
        let watch = self.lists.watch(account, room);
        let ask = watch.borrow_mut().step(
            rows,
            PageSeen {
                first_visible: screen.map(|s| s.first),
                selected,
            },
        );
        ask.then(|| Ask::Timeline {
            account,
            room,
            watch: Rc::downgrade(&watch),
        })
    }

    /// A loaded page for which `answered` says to step again (TL-19): the
    /// watch is stepped for every panel that shows the timeline, each with
    /// its own rows on screen and selected row (§36, reading 40). A request
    /// asked here takes its account's turn: the answer's time is the
    /// server's, and may be another account's turn.
    fn step_after_answer(&mut self, account: usize, room: RoomKey, cx: &mut Context<'_, Self>) {
        let rows = self.list_rows(account, room, cx);
        let mut asks = Vec::new();
        for panel in self.panels_of(account, room) {
            let selected = selection_place(&rows, self.selected_key(panel)).map(|s| s.place);
            asks.extend(self.step_paging(panel, account, room, &rows, selected));
        }
        self.ask_in_turn(asks, cx);
    }

    /// Sends the one request the watch asked for to the account's actor,
    /// and reports its outcome to that watch, a failure, a dropped answer
    /// and a command the actor could not take included (TL-12). After a
    /// loaded page the watch says whether to step again (TL-19). A watch
    /// that is gone, for a timeline closed or built again, sends nothing.
    pub(super) fn paginate(
        &mut self,
        account: usize,
        room: RoomKey,
        watch: Weak<RefCell<PageWatch>>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(alive) = watch.upgrade() else {
            return;
        };
        let (done, answer) = page_reply();
        let sent = self
            .accounts
            .get(account)
            .is_some_and(|m| m.handle.command(Command::Paginate { room, done }).is_ok());
        if !sent {
            let _again = alive.borrow_mut().answered(PageOutcome::Failed);
            self.reader_page(account, room, PageOutcome::Failed, cx);
            return;
        }
        drop(alive);
        cx.spawn(async move |this, cx| {
            let outcome = match answer.await {
                Ok(PageAnswer::Loaded { reached_start }) => PageOutcome::Loaded { reached_start },
                Ok(PageAnswer::Failed) | Err(_) => PageOutcome::Failed,
            };
            let _updated = this.update(cx, |ws, cx| {
                if let Some(watch) = watch.upgrade() {
                    let again = watch.borrow_mut().answered(outcome);
                    ws.reader_page(account, room, outcome, cx);
                    if again {
                        ws.step_after_answer(account, room, cx);
                    }
                }
                ws.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }
}

impl TimelineLists {
    /// Whether moves of `panel`'s selection wait for its next layout.
    pub(super) fn waits(&self, panel: u64) -> bool {
        self.panels
            .get(&panel)
            .is_some_and(|shown| !shown.waiting.is_empty())
    }
}

#[cfg(test)]
impl TimelineLists {
    /// The panels this keeps state for, by what it keeps, for the
    /// workspace walk's check that each names a live panel.
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![(
            "TimelineLists.panels",
            self.panels.keys().copied().collect(),
        )]
    }
}
