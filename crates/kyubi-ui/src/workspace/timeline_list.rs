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
//!   stepped, deferred out of the draw. The requests one frame's steps ask
//!   of more than one account go out one after another by the core's
//!   `fan_out_schedule` (D11, reading 42);
//! - after a move of the selection (`j`, `k`, `g g`, `shift-g`) or a
//!   selection by key: following the tail is resumed for the newest row
//!   and paused for any other, which is revealed (TL-7), and the watch is
//!   stepped at once. `j` and `k` pressed while the rows have changed since
//!   the list's latest layout wait for the next layout and move by its rows
//!   on screen (reading 44);
//! - after an answer for which `answered` says so (TL-19): the watch is
//!   stepped for every panel that shows the timeline (reading 40).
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
//! account's turn in a fan-out, hold the watch weakly, so the answer reaches
//! the watch that asked and no other, and a request whose watch is gone is
//! not sent.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::{Rc, Weak};
use std::time::Duration;

use gpui::{
    AnyElement, Bounds, Context, FollowMode, IntoElement as _, ListAlignment, ListOffset,
    ListState, ParentElement as _, Pixels, Styled as _, canvas, div, px,
};
use kyubi_core::key_pool::RowKind;
use kyubi_core::timeline_list::{
    ListCall, ListRow, Move, PageMove, PageOutcome, PageSeen, PageWatch, Screen, Selected,
    move_selection, page_selection, selection_after, selection_place,
};
use kyubi_core::timing::{Draw, GapBounds, fan_out_schedule};
use kyubi_matrix::account::actor::{Command, PageAnswer, page_reply};
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::account::rows::{RoomKey, RowKey, TimelineRow};

use super::row_actions::{Dispatched, modules_or_none, row_kind};
use super::runs::{LastRuns, Run};
use super::send_as::PendingSend;
use super::{PanelId, PanelKind, Workspace};
use crate::accounts::TimelineBatch;

/// How far above and below the viewport a timeline's list measures rows
/// (`ListState::new`'s overdraw).
const OVERDRAW: f32 = 400.;

/// The least gap before an account's turn in a fan-out of requests for
/// older rows, in milliseconds, the unit the fan-out's gaps are waited in.
/// The core's `GapBounds` are in that unit, so its `FAN_OUT_MIN_GAP` of one
/// unit would be one millisecond here; the shell sets the floor at one
/// second. Both bounds are the shell's until the owner answers Q378 (§36,
/// reading 42).
pub(super) const FAN_OUT_MIN_GAP_MS: u32 = 1_000;

/// The longest gap before an account's turn in a fan-out of requests for
/// older rows, in milliseconds: five seconds (Q378).
pub(super) const FAN_OUT_MAX_GAP_MS: u32 = 5_000;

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
        }
    }
}

/// Whether a move waits for the next layout (§36, reading 44): `j`, `k` and
/// the paging keys read the rows on screen, so they wait while the rows
/// have changed since the latest layout, and every move waits behind one
/// that waits, so the keys keep their order.
pub(super) fn waits(step: RowMove, on: OnScreen, queued: bool) -> bool {
    let reads_the_screen = matches!(
        step,
        RowMove::Step(Move::Next | Move::Prev) | RowMove::Page(_)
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
}

impl PanelList {
    fn on_screen(&self) -> OnScreen {
        self.record.on_screen(&self.list, self.revision)
    }
}

/// One request for older rows that a step asked for and that is not sent
/// yet. The watch is held weakly: a request whose watch is gone by its turn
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
}

impl Ask {
    fn account(&self) -> usize {
        match self {
            Self::Timeline { account, .. } | Self::Event { account, .. } => *account,
        }
    }

    /// Ends the request unsent, as a failure (TL-12): no step follows.
    fn fail(&self) {
        let (Self::Timeline { watch, .. } | Self::Event { watch, .. }) = self;
        if let Some(watch) = watch.upgrade() {
            let _again = watch.borrow_mut().answered(PageOutcome::Failed);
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
    /// their head since they were last drawn (D264).
    pub(super) fn settle_runs(
        &self,
        panel: u64,
        rows: &eyeball_im::Vector<TimelineRow>,
        runs: &[Run],
    ) {
        if let Some(shown) = self.panels.get(&panel) {
            shown.runs.settle(&shown.list, rows, runs);
        }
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
        let modules = modules_or_none(cx);
        let dispatched = Dispatched::Chosen {
            modules: &modules,
            resolutions: self.features.resolutions(account, Some(room)),
            setting: self.features.unsupported_events(
                account,
                room,
                LookupFor::Room,
                &model.acct.to_string(),
                cx,
            ),
        };
        model.timelines.get(&room).map_or_else(Vec::new, |rows| {
            rows.iter()
                .map(|r| of(r, row_kind(r, dispatched)))
                .collect()
        })
    }

    /// The selected key of timeline panel `panel`.
    fn selected_key(&self, panel: u64) -> Option<u64> {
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

    /// After a frame: each timeline and event panel takes the moves that
    /// waited for a layout, and each whose list was laid out with its rows
    /// as they are and drew other rows on screen, or other rows, than its
    /// previous step saw, steps its watch. The requests those steps ask go
    /// out by `send_asks`.
    fn laid_out(&mut self, cx: &mut Context<'_, Self>) {
        self.lists.check_due = false;
        let mut asks = Vec::new();
        for (panel, account, room) in self.timeline_panels() {
            let Some(shown) = self.lists.panels.get_mut(&panel) else {
                continue;
            };
            let waiting: Vec<RowMove> = shown.waiting.drain(..).collect();
            for step in waiting {
                self.move_now(panel, account, room, step, cx);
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
        self.send_asks(asks, cx);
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
        let rows = self.list_rows(account, room, cx);
        for (panel, anchor) in anchors {
            self.lists.restore(panel, anchor, &rows, &batch.carried);
        }
        for panel in panels {
            let to = selection_after(&before, &rows, self.selected_key(panel));
            self.settle_selection(panel, &rows, to, false);
        }
        if changed {
            self.reader_batch(account, room, cx);
            // The layout of the new rows is what steps the watch.
            cx.notify();
        }
    }

    /// The timeline of (`account`, `room`) was built again: its watch goes,
    /// and with it the answer to a page that was asked for.
    pub(super) fn timeline_rebuilt(
        &mut self,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) {
        self.lists.rebuilt(account, room);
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
            self.send_asks(vec![ask], cx);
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
            if let Some(key) = ui.selected.as_mut() {
                moved(key);
            }
            if let Some((key, ..)) = ui.reply_to.as_mut() {
                moved(key);
            }
            if let Some(pending) = ui.confirm.as_mut() {
                moved(&mut pending.row);
            }
            if let Some(
                PendingSend::Text {
                    reply: Some((key, ..)),
                    ..
                }
                | PendingSend::React { row: key, .. }
                | PendingSend::Change { row: key, .. },
            ) = ui.send_confirm.as_mut()
            {
                moved(key);
            }
            ui.spoilers = ui
                .spoilers
                .drain()
                .map(|key| carried.get(&key.0).map_or(key, |to| RowKey(*to)))
                .collect();
            ui.details = ui
                .details
                .drain()
                .map(|(key, d)| (carried.get(&key.0).map_or(key, |to| RowKey(*to)), d))
                .collect();
        }
        self.edits.carry(account, room, carried);
        self.drafts.carry(account, room, carried);
        self.carry_viewer((account, room), &moved, cx);
        self.source.carry(account, room, carried);
        self.reports.carry(account, room, carried);
    }

    /// A gate or a setting may have changed what the rows of `account`'s
    /// timelines show: each of its timeline panels asks where its selection
    /// stands and measures its rows again. No row changed places, so
    /// nothing is stepped now; the rows the panels pass may have, so the
    /// layout that follows steps.
    pub(super) fn rows_shown_changed(&mut self, account: usize, cx: &mut Context<'_, Self>) {
        let panels: Vec<(u64, RoomKey)> = self
            .timeline_panels()
            .into_iter()
            .filter(|(_, a, _)| *a == account)
            .map(|(p, _, room)| (p, room))
            .collect();
        for (panel, room) in panels {
            let rows = self.list_rows(account, room, cx);
            let keys: Vec<u64> = rows.iter().map(|r| r.key).collect();
            let to = selection_after(&keys, &rows, self.selected_key(panel));
            self.settle_selection(panel, &rows, to, false);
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
    ) {
        let key = to.and_then(|s| rows.get(s.place)).map(|r| RowKey(r.key));
        self.timeline_ui.entry(panel).or_default().selected = key;
        let (Some(at), Some(list)) = (to, self.lists.list(panel)) else {
            return;
        };
        if !moved {
            return;
        }
        if at.newest {
            list.set_follow_mode(FollowMode::Tail);
        } else {
            // A list still following would put its end back in the next
            // layout.
            list.pause_following_tail();
            reveal_row(list, at.place);
        }
    }

    /// Moves the focused timeline's selection by `step`, where the core
    /// says (TL-4 to TL-7, TL-15 to TL-18), with the rows on screen of the
    /// list's latest layout. `j`, `k` and the paging keys pressed while the
    /// rows have changed since that layout wait for the next one (§36,
    /// reading 44).
    pub(super) fn move_row(&mut self, step: impl Into<RowMove>, cx: &mut Context<'_, Self>) {
        let step = step.into();
        let panel = self.layout.focused_panel();
        let PanelKind::Timeline(account, room) = self.panel_kind(panel) else {
            return;
        };
        if let Some(shown) = self.lists.panels.get_mut(&panel.raw())
            && waits(step, shown.on_screen(), !shown.waiting.is_empty())
        {
            shown.waiting.push_back(step);
            // A frame is drawn, and the check after it takes the move.
            cx.notify();
            return;
        }
        self.move_now(panel.raw(), account, room, step, cx);
    }

    /// Moves `panel`'s selection by `step` now, with the rows on screen as
    /// its list's latest layout drew them, none while that layout is stale,
    /// and steps the watch at once.
    fn move_now(
        &mut self,
        panel: u64,
        account: usize,
        room: RoomKey,
        step: RowMove,
        cx: &mut Context<'_, Self>,
    ) {
        let rows = self.list_rows(account, room, cx);
        let screen = self
            .lists
            .panels
            .get(&panel)
            .and_then(|shown| screen_of(shown.on_screen()));
        let to = step.to(&rows, self.selected_key(panel), screen);
        self.settle_selection(panel, &rows, to, true);
        self.readers.point_out(panel, false);
        self.reader_acted(panel, cx);
        if let Some(ask) = self.step_paging(panel, account, room, &rows, to.map(|s| s.place)) {
            self.send_ask(ask, cx);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Selects `key` in timeline panel `panel`, where the core finds a row
    /// of it the selection may rest on (TL-4), reveals it and steps the
    /// watch. Says whether it found one; nothing changes when it did not.
    pub(super) fn select_key(
        &mut self,
        panel: PanelId,
        key: RowKey,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let PanelKind::Timeline(account, room) = self.panel_kind(panel) else {
            return false;
        };
        let rows = self.list_rows(account, room, cx);
        let Some(at) = selection_place(&rows, Some(key.0)) else {
            return false;
        };
        self.settle_selection(panel.raw(), &rows, Some(at), true);
        self.readers.point_out(panel.raw(), false);
        self.reader_acted(panel.raw(), cx);
        if let Some(ask) = self.step_paging(panel.raw(), account, room, &rows, Some(at.place)) {
            self.send_ask(ask, cx);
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
    /// asked here goes at once, on its account's own clock.
    fn step_after_answer(&mut self, account: usize, room: RoomKey, cx: &mut Context<'_, Self>) {
        let rows = self.list_rows(account, room, cx);
        for panel in self.panels_of(account, room) {
            let selected = selection_place(&rows, self.selected_key(panel)).map(|s| s.place);
            if let Some(ask) = self.step_paging(panel, account, room, &rows, selected) {
                self.send_ask(ask, cx);
            }
        }
    }

    /// Sends the requests one frame's steps asked for. Those of one account
    /// go at once; those of several go one account after another, by the
    /// core's `fan_out_schedule` from a fresh seed of the operating
    /// system's for each account, each after its gap (D11, TM-1 to TM-4,
    /// §36 reading 42). An account no seed can be drawn for sends nothing:
    /// its requests end as failures.
    fn send_asks(&mut self, asks: Vec<Ask>, cx: &mut Context<'_, Self>) {
        let mut accounts: Vec<usize> = asks.iter().map(Ask::account).collect();
        accounts.sort_unstable();
        accounts.dedup();
        if accounts.len() < 2 {
            for ask in asks {
                self.send_ask(ask, cx);
            }
            return;
        }
        let mut by_account: HashMap<usize, Vec<Ask>> = HashMap::new();
        for ask in asks {
            by_account.entry(ask.account()).or_default().push(ask);
        }
        let mut draws = Vec::new();
        let mut named: Vec<(u128, usize)> = Vec::new();
        for account in accounts {
            let raw = self.accounts.get(account).map(|m| m.acct.as_u128());
            let seed = kyubi_matrix::storage::keys::random_seed();
            if let (Some(raw), Ok(seed)) = (raw, seed) {
                draws.push(Draw {
                    account: kyubi_core::key_pool::AcctId::new(raw),
                    seed,
                });
                named.push((raw, account));
            } else {
                for ask in by_account.remove(&account).unwrap_or_default() {
                    self.ask_failed(&ask, cx);
                }
                self.status = Some(
                    "Refused: no randomness to space the accounts' requests for older rows".into(),
                );
            }
        }
        let bounds = GapBounds {
            min: FAN_OUT_MIN_GAP_MS,
            max: FAN_OUT_MAX_GAP_MS,
        };
        let turns: Vec<(u32, Vec<Ask>)> = fan_out_schedule(&draws, bounds)
            .into_iter()
            .filter_map(|step| {
                let account = named
                    .iter()
                    .find(|(raw, _)| *raw == step.account.raw())
                    .map(|(_, account)| *account)?;
                Some((step.wait, by_account.remove(&account)?))
            })
            .collect();
        cx.spawn(async move |this, cx| {
            for (wait, asks) in turns {
                cx.background_executor()
                    .timer(Duration::from_millis(u64::from(wait)))
                    .await;
                let sent = this.update(cx, |ws, cx| {
                    for ask in asks {
                        ws.send_ask(ask, cx);
                    }
                });
                if sent.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// Ends a request unsent, as a failure, which a reader that looks for
    /// where it stopped hears too.
    fn ask_failed(&mut self, ask: &Ask, cx: &mut Context<'_, Self>) {
        ask.fail();
        if let Ask::Timeline { account, room, .. } = ask {
            self.reader_page(*account, *room, PageOutcome::Failed, cx);
        }
    }

    /// Sends one request for older rows, if its watch is still there.
    pub(super) fn send_ask(&mut self, ask: Ask, cx: &mut Context<'_, Self>) {
        match ask {
            Ask::Timeline {
                account,
                room,
                watch,
            } => self.paginate(account, room, watch, cx),
            Ask::Event {
                account,
                focus,
                watch,
            } => self.paginate_focused(focus, account, watch, cx),
        }
    }

    /// Sends the one request the watch asked for to the account's actor,
    /// and reports its outcome to that watch, a failure, a dropped answer
    /// and a command the actor could not take included (TL-12). After a
    /// loaded page the watch says whether to step again (TL-19). A watch
    /// that is gone, for a timeline closed or built again, sends nothing.
    fn paginate(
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
