// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Several rooms and spaces ticked in the navigator, and what is done to
//! them ([D1010, D1020](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Selecting several](../../../../docs/ui-and-keyboard.md#selecting-several)).
//!
//! Which rows a step ticks and which rooms an act takes is the core's
//! (`kyubi_core::ticks`); the box and the bar are `tick.rs`'s. The ticks
//! are of the browsed account and go when another is browsed (D11). They
//! stay while its other spaces or a filter are looked at, and a room the
//! account no longer has loses its tick.
//!
//! A ticked space is that space alone. Its rooms are ticked by
//! `navigator::MarkRoomsUnder` and `MarkSpaceRooms`, so that one tick never
//! takes in rooms nobody looked at (Q1280).

use gpui::{AnyElement, Context, InteractiveElement, Window};
use kyubi_core::layout::OpenKind;
use kyubi_core::navigator::Step;
use kyubi_core::ticks::{Counts, MenuBy, Step as TickStep, Takes, Ticks};
use kyubi_matrix::account::actor::Tab;
use kyubi_matrix::account::rows::RoomKey;

use super::tick::TickBar;
use super::{Workspace, membership, move_in};
use crate::accounts::navigator as actions;

/// The ticks of the navigator.
#[derive(Default)]
pub(super) struct NavTicks {
    ticks: Ticks,
    /// The account they are of, by its place.
    of: usize,
    /// The rows of the last step, which the start of an open range is a
    /// place in.
    rows: Vec<u64>,
}

/// Listens to the actions of the ticks on the workspace's root.
pub(super) fn on_ticks<E: InteractiveElement>(root: E, cx: &mut Context<'_, Workspace>) -> E {
    root.on_action(cx.listener(|this, _: &actions::Mark, _, cx| {
        this.tick_entries(cx, |_, at| at.map(TickStep::Tick));
    }))
    .on_action(cx.listener(|this, _: &actions::MarkNext, _, cx| {
        this.tick_entries(cx, |rows, at| {
            move_in(at, rows.len(), Step::Next).map(TickStep::Draw)
        });
    }))
    .on_action(cx.listener(|this, _: &actions::MarkPrev, _, cx| {
        this.tick_entries(cx, |rows, at| {
            move_in(at, rows.len(), Step::Prev).map(TickStep::Draw)
        });
    }))
    .on_action(cx.listener(|this, _: &actions::MarkAll, _, cx| {
        this.tick_entries(cx, |_, _| Some(TickStep::All));
    }))
    .on_action(cx.listener(|this, _: &actions::ClearMarks, _, cx| {
        this.tick_entries(cx, |_, _| Some(TickStep::Clear));
    }))
    .on_action(cx.listener(|this, a: &actions::MarkEntry, _, cx| {
        let at = this.entry_place(a.entry, a.under);
        this.tick_entries(cx, |_, _| at.map(TickStep::Tick));
    }))
    .on_action(cx.listener(|this, a: &actions::MarkTo, _, cx| {
        let at = this.entry_place(a.entry, a.under);
        this.tick_entries(cx, |_, _| at.map(TickStep::Draw));
    }))
    .on_action(cx.listener(|this, a: &actions::MarkTab, _, cx| {
        this.tick_tab(&a.tab, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::MarkSpace, _, cx| {
        this.tick_tab(&super::navigator::tab_key(this.nav.tab), cx);
    }))
    .on_action(cx.listener(|this, _: &actions::MarkRoomsUnder, _, cx| {
        let space = this.nav_selected().filter(|row| row.space);
        this.tick_rooms_of(space.map(|row| row.room), cx);
    }))
    .on_action(cx.listener(|this, _: &actions::MarkSpaceRooms, _, cx| {
        let space = match this.nav.tab {
            Tab::Space(space) => Some(space),
            Tab::Outside | Tab::Direct => None,
        };
        this.tick_rooms_of(space, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::OpenMarked, window, cx| {
        this.open_ticked(window, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::ReadMarked, _, cx| {
        this.read_ticked(cx);
    }))
}

impl Workspace {
    /// The keys of the rows the navigator shows.
    pub(super) fn entry_keys(&self) -> Vec<u64> {
        self.nav_rows().iter().map(|row| row.room.0).collect()
    }

    /// Every room and space the browsed account has.
    fn browsed_keys(&self) -> Vec<u64> {
        let model = self.accounts.get(self.nav.account);
        // The rail may come before the rooms, or stay after them.
        let model = model.filter(|model| !model.rooms.is_empty());
        model.map_or_else(Vec::new, |model| {
            let spaces = model.strip.iter().map(|s| s.space.0);
            model.rooms.iter().map(|e| e.room.0).chain(spaces).collect()
        })
    }

    /// The place of the row whose interned context key is `entry`, under
    /// the subspace `under`.
    fn entry_place(&self, entry: u64, under: Option<u64>) -> Option<usize> {
        let key = |room| self.interned_context(self.nav.account, room);
        self.nav_rows().iter().position(|row| {
            key(row.room) == Some(entry) && (under.is_none() || row.parent.and_then(key) == under)
        })
    }

    /// Tells the ticks of what the list has become since the last step: of
    /// another account they all go, and of the same one those of rooms it no
    /// longer has. While the list is away for a moment, as when it starts
    /// again, nothing goes.
    pub(super) fn settle_nav_ticks(&mut self) {
        let account = self.nav.account;
        if self.navigator.ticks.of != account {
            self.navigator.ticks = NavTicks {
                of: account,
                ..NavTicks::default()
            };
            return;
        }
        let state = &self.navigator.ticks;
        if !state.ticks.any() && state.ticks.range_start().is_none() || !self.nav_rows_here() {
            return;
        }
        let still = self.browsed_keys();
        if still.is_empty() {
            return;
        }
        let rows = self.entry_keys();
        let state = &mut self.navigator.ticks;
        let start = state
            .ticks
            .range_start()
            .and_then(|at| state.rows.get(at))
            .and_then(|key| rows.iter().position(|row| row == key));
        state.ticks.relist(&still, start);
        state.rows = rows;
    }

    /// Does to the navigator's list what `step` makes of its rows and the
    /// place of its selection, by the core's rule for ticks (TK-1 to TK-6).
    fn tick_entries(
        &mut self,
        cx: &mut Context<'_, Self>,
        step: impl FnOnce(&[u64], Option<usize>) -> Option<TickStep>,
    ) {
        self.settle_nav_ticks();
        let rows = self.entry_keys();
        let at = Some(self.nav.selection).filter(|at| *at < rows.len());
        let Some(step) = step(&rows, at) else {
            return self.refuse("Refused: the navigator lists no such room", cx);
        };
        let state = &mut self.navigator.ticks;
        let next = state.ticks.step(&rows, at, step);
        state.rows = rows;
        if let Some(next) = next
            && !matches!(step, TickStep::All | TickStep::Clear)
        {
            self.stand_on_row(next);
        }
        self.ticks_changed(cx);
    }

    fn ticks_changed(&mut self, cx: &mut Context<'_, Self>) {
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// The selection went to the row at `at` other than by a tick: an open
    /// range ends (TK-3).
    pub(super) fn moved_past_ticks(&mut self, from: usize, at: usize) {
        let rows = self.entry_keys();
        let from = Some(from).filter(|at| *at < rows.len());
        let state = &mut self.navigator.ticks;
        state.ticks.step(&rows, from, TickStep::Move(at));
        state.rows = rows;
    }

    /// `navigator::MarkTab` and `MarkSpace`: ticks the space of a tab of the
    /// rail, or takes its tick off. It stands in no row of the tree.
    fn tick_tab(&mut self, tab: &str, cx: &mut Context<'_, Self>) {
        self.settle_nav_ticks();
        let space = tab.parse::<u64>().ok();
        let Some(space) =
            space.filter(|space| self.nav_tabs().contains(&Tab::Space(RoomKey(*space))))
        else {
            return self.refuse("Refused: the navigator has no such space", cx);
        };
        let state = &mut self.navigator.ticks;
        state.ticks.step(&[space], None, TickStep::Tick(0));
        state.rows = vec![space];
        self.ticks_changed(cx);
    }

    /// `navigator::MarkRoomsUnder` and `MarkSpaceRooms`: ticks every room
    /// under `space`, through its subspaces and folded ones too, or takes
    /// their ticks off once all have one. No space is ticked.
    fn tick_rooms_of(&mut self, space: Option<RoomKey>, cx: &mut Context<'_, Self>) {
        self.settle_nav_ticks();
        let rooms = space.map_or_else(Vec::new, |space| {
            let mut under = self.space_rooms(self.nav.account, space);
            under.retain(|room| self.nav_entry(*room).is_some_and(|entry| !entry.space));
            under.into_iter().map(|room| room.0).collect::<Vec<_>>()
        });
        if rooms.is_empty() {
            return self.refuse("Refused: choose a space with rooms in the navigator", cx);
        }
        let state = &mut self.navigator.ticks;
        state.ticks.step(&rooms, None, TickStep::All);
        state.rows = rooms;
        self.ticks_changed(cx);
    }

    /// Whether `room` of the browsed account is ticked.
    pub(super) fn entry_is_ticked(&self, room: RoomKey) -> bool {
        self.navigator.ticks.of == self.nav.account && self.navigator.ticks.ticks.is_ticked(room.0)
    }

    /// Whether anything of the browsed account is ticked, listed now or not.
    pub(super) fn entries_ticked(&self) -> bool {
        self.navigator.ticks.of == self.nav.account && self.navigator.ticks.ticks.any()
    }

    /// Whether an act of the navigator is about its ticks rather than the
    /// selected row: something is ticked, or everything that was has gone,
    /// which leaves nothing to act on until the user chooses again (TK-9).
    pub(super) fn acts_on_ticks(&self) -> bool {
        self.alone.is_none()
            && (self.entries_ticked()
                || self.navigator.ticks.of == self.nav.account
                    && self.navigator.ticks.ticks.is_lost())
    }

    /// The rooms and spaces an act of the navigator takes (TK-11, TK-12): the
    /// ticked ones in the order of the list, then those not listed now; the
    /// selected one while none is ticked. In a menu about one row, that one.
    pub(super) fn entries_acted_on(&self) -> Vec<RoomKey> {
        if let Some((_, room)) = self.alone {
            return vec![RoomKey(room)];
        }
        let rows = self.entry_keys();
        let at = Some(self.nav.selection).filter(|at| *at < rows.len());
        let all = self.browsed_keys();
        let taken = self.navigator.ticks.ticks.taken(&rows, at, &all);
        taken.into_iter().map(RoomKey).collect()
    }

    /// Whether a menu that `by` opened on the row `entry` is about it alone,
    /// whatever is ticked (TK-7): the row's room.
    pub(super) fn entry_menu_alone(
        &self,
        entry: u64,
        under: Option<u64>,
        by: MenuBy,
    ) -> Option<RoomKey> {
        let rows = self.entry_keys();
        let at = self.entry_place(entry, under)?;
        let alone = self.navigator.ticks.ticks.menu(&rows, at, by) == Takes::Selected;
        alone.then(|| rows.get(at).copied().map(RoomKey)).flatten()
    }

    /// How many are ticked and how many of them are neither in the list nor
    /// on the rail.
    fn entries_counted(&self) -> Counts {
        let rows = self.entry_keys();
        let ticks = &self.navigator.ticks.ticks;
        let rail = self.nav_tabs().into_iter().filter_map(|tab| match tab {
            Tab::Space(space) => Some(space.0),
            Tab::Outside | Tab::Direct => None,
        });
        let seen: Vec<u64> = rows.iter().copied().chain(rail).collect();
        Counts {
            all: ticks.counts(&rows).all,
            ..ticks.counts(&seen)
        }
    }

    /// The bar at the foot of the navigator while anything is ticked.
    pub(super) fn render_nav_ticks(&self, p: u64) -> Option<AnyElement> {
        if !self.entries_ticked() {
            return None;
        }
        let id = format!("kyubi.panel.navigator.{p}.ticked");
        let button = |part: &str, label: &str, act| {
            self.text_button(p, format!("{id}.{part}"), label.to_owned(), false, act)
        };
        let mut acts = vec![button(
            "leave",
            "Leave…",
            Box::new(membership::actions::Leave),
        )];
        // Spaces hold no messages: these are about the rooms alone.
        let (read, open) = self.room_act_labels();
        acts.extend(read.map(|read| button("read", &read, Box::new(actions::ReadMarked))));
        acts.extend(open.map(|open| button("open", &open, Box::new(actions::OpenMarked))));
        acts.push(button(
            "manage",
            "Manage",
            Box::new(super::manage::actions::Open),
        ));
        acts.push(button(
            "settings",
            "Settings",
            Box::new(super::room_settings::actions::OpenSettings { space: false }),
        ));
        self.tick_bar(TickBar {
            panel: p,
            id: id.clone(),
            counts: self.entries_counted(),
            all: "every room shown",
            acts,
            narrow: true,
            tick_all: &actions::MarkAll,
            clear: &actions::ClearMarks,
        })
    }

    /// The rooms an act on several takes, without the spaces, which have no
    /// messages.
    pub(super) fn rooms_acted_on(&self) -> Vec<RoomKey> {
        let mut rooms = self.entries_acted_on();
        rooms.retain(|room| self.nav_entry(*room).is_some_and(|entry| !entry.space));
        rooms
    }

    /// What the acts on the ticked rooms are called, "Mark read" and "Open in
    /// tabs"; none while spaces alone are ticked. They say how many rooms
    /// they are about where the count beside them has spaces in it too.
    pub(super) fn room_act_labels(&self) -> (Option<String>, Option<String>) {
        let rooms = self.rooms_acted_on().len();
        let named = |act: &str| match rooms {
            0 => None,
            n if n == self.entries_acted_on().len() => Some(act.to_owned()),
            1 => Some(format!("{act} (1 room)")),
            n => Some(format!("{act} ({n} rooms)")),
        };
        (named("Mark read"), named("Open in tabs"))
    }

    /// `navigator::OpenMarked`: opens every room it takes in a tab of its
    /// own, where the navigator's opens land, and goes to the last one.
    fn open_ticked(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.settle_nav_ticks();
        let rooms = self.rooms_acted_on();
        if rooms.is_empty() {
            return self.refuse("Refused: no room is selected", cx);
        }
        let account = self.nav.account;
        self.tick_entries(cx, |_, _| Some(TickStep::Clear));
        for room in rooms {
            self.open_room(account, room, OpenKind::Target, window, cx);
        }
    }

    /// `navigator::ReadMarked`: marks every room it takes read that is not,
    /// as a background task. Receipts cannot be taken back, so without a
    /// tick it has to be about the row the user chose.
    fn read_ticked(&mut self, cx: &mut Context<'_, Self>) {
        self.settle_nav_ticks();
        let selected = self.alone.is_none() && !self.acts_on_ticks();
        if selected && std::mem::take(&mut self.navigator.strayed) {
            return self.refuse(
                "Refused: the list has moved under the selection. Check which room is \
                 selected, and ask again",
                cx,
            );
        }
        let rooms = self.rooms_acted_on();
        if rooms.is_empty() {
            return self.refuse("Refused: no room is selected", cx);
        }
        let account = self.nav.account;
        let rooms: Vec<_> = rooms.into_iter().map(|room| (account, room)).collect();
        let unread = self.unread_among(&rooms);
        if unread.is_empty() {
            let why = if rooms.len() == 1 {
                "Refused: that room has nothing unread"
            } else {
                "Refused: none of those rooms has anything unread"
            };
            return self.refuse(why, cx);
        }
        self.ticks_changed(cx);
        let _task = self.read_rooms(unread, cx);
    }

    /// Takes every tick of `account` off: the question that lists the rooms
    /// has them now, and those it leaves are not lost by somebody else's
    /// doing.
    pub(super) fn ticks_handed_over(&mut self, account: usize) {
        if self.navigator.ticks.of == account {
            self.navigator.ticks.ticks.step(&[], None, TickStep::Clear);
        }
    }
}
