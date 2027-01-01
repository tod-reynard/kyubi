// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The page that sets several rooms and spaces together
//! ([D1020, D1021](../../../../docs/architecture.md#decision-records);
//! [the plan](../../../../docs/plans/several-rooms-at-once.md)).
//!
//! `manage::Open` and `room::OpenSettings` open it while more than one room
//! is ticked in the navigator. It has two sides that are never on one screen
//! (D471): what everyone in the rooms sees, and what Kyubi does with them
//! for the user alone (`several/own.rs`). Which rooms it is about is settled
//! when it opens; each can be taken out, and none is added.
//!
//! What a line says of rooms that differ, what the list of changes holds,
//! and whether a change may still be made just before it is, is the core's
//! (`kyubi_core::several_rooms`, component 175). This module gives it the
//! values as numbers, keeps what the user chose, and shows its answers. The
//! list on screen is the [`Plan`] the button makes: it is replaced only by
//! what the user does to it, never by what the rooms become meanwhile.
//!
//! Lines and lists are made again when something changes, not in every
//! frame: with hundreds of rooms that takes milliseconds.

mod everyone;
#[cfg(test)]
mod everyone_tests;
mod own;

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AppContext as _, Context, Entity, FocusHandle, Focusable as _, InteractiveElement,
    ListAlignment, ListState, ScrollHandle, Window, px,
};
use gpui_base::input::{InputAccessibility, InputState};
use kyubi_core::layout::{AcctRef, ContextKey, PanelAccounts, PanelFacts, PanelId, PanelRole};
use kyubi_core::navigator::Step;
use kyubi_core::several_rooms::{
    Agreement, Edited, Fate, Line as Change, Pair, Plan, RoomChanges, RoomFacts, Row, Setting,
    SettingState, Stop, Subject, Value, Why, plan,
};
use kyubi_matrix::account::rows::{Membership, RoomKey};

use super::acting::counted;
use super::people;
use super::{PanelKind, Workspace, move_in};
use crate::accounts::Reader;
use crate::snapshot::{ModelSnap, SeveralLineSnap, SeveralRowSnap};
use crate::views::ViewKind;

/// The view name in accessibility IDs and saved windows.
pub(super) const SEVERAL_VIEW: &str = "several_rooms";

/// The page's actions (D25).
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument structs hold integers"
    )]

    gpui::actions!(
        several,
        [
            /// Show what everyone in the rooms sees, or go back to what is
            /// for you alone.
            OtherSide,
            /// Select the next line, or the next change in the list.
            SelectNext,
            /// Select the previous line, or the previous change in the list.
            SelectPrev,
            /// Select the first line of the next section, or in the list of
            /// changes the first change under the next heading.
            NextSection,
            /// Select the first line of the previous section, or the first
            /// change under the heading before.
            PrevSection,
            /// Choose the next value of the selected line for all the rooms.
            NextValue,
            /// Choose the previous value of the selected line for all the
            /// rooms.
            PrevValue,
            /// Write one value for all the rooms in the selected line.
            Write,
            /// Take what was written for the selected line.
            Apply,
            /// Go back from the field to the lines.
            LeaveField,
            /// Show which rooms have which value in the selected line, or
            /// hide it again.
            ShowRooms,
            /// Leave the rooms as they are in the selected line after all.
            Undo,
            /// Leave the rooms as they are in every line.
            Discard,
            /// Show every change that would be made: which room, from what,
            /// to what.
            Review,
            /// Leave the selected change out, or put it back.
            Mark,
            /// List the changes by room, or by setting again.
            GroupByRoom,
            /// Make the changes listed.
            Make,
            /// Go back from the list of changes; while they are made, stop
            /// after the one under way.
            Back,
        ]
    );

    /// Select a line of the focused page for several rooms, by its place
    /// from 0.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = several)]
    pub struct Select {
        /// The line's place.
        pub line: usize,
    }

    /// Choose a value of a line: what a click on it does.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = several)]
    pub struct Choose {
        /// The line's place, from 0.
        pub line: usize,
        /// The value's place among the line's, from 0.
        pub value: usize,
    }

    /// Leave a change of the list out, or put it back: what a click on its
    /// box does.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = several)]
    pub struct MarkChange {
        /// The change's place among those of the list, from 0.
        pub change: usize,
    }

    /// Show one side of the focused page.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = several)]
    pub struct ShowSide {
        /// What everyone in the rooms sees, and not what is for you alone.
        pub everyone: bool,
    }

    /// List the changes one way.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = several)]
    pub struct Group {
        /// By room, and not by setting.
        pub by_room: bool,
    }

    /// Take a room or a space out of the focused page. Nothing happens to
    /// the room.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = several)]
    pub struct TakeOut {
        /// The room's place on the page, from 0.
        pub room: usize,
    }
}

/// Listens to the actions above on the workspace's root.
pub(super) fn on_actions<E: InteractiveElement>(root: E, cx: &mut Context<'_, Workspace>) -> E {
    root.on_action(cx.listener(|this, _: &actions::OtherSide, w, cx| {
        this.show_side(None, w, cx);
    }))
    .on_action(cx.listener(|this, a: &actions::ShowSide, w, cx| {
        let side = if a.everyone {
            Side::Everyone
        } else {
            Side::Mine
        };
        this.show_side(Some(side), w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::SelectNext, _, cx| {
        this.step_several(Step::Next, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::SelectPrev, _, cx| {
        this.step_several(Step::Prev, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::NextSection, _, cx| {
        this.step_several_section(true, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::PrevSection, _, cx| {
        this.step_several_section(false, cx);
    }))
    .on_action(cx.listener(|this, a: &actions::Select, _, cx| {
        this.select_several(a.line, cx);
    }))
    .on_action(cx.listener(|this, a: &actions::Choose, w, cx| {
        if this.select_several(a.line, cx) {
            this.choose_for_all(a.value, w, cx);
        }
    }))
    .on_action(cx.listener(|this, _: &actions::NextValue, w, cx| {
        this.step_for_all(Step::Next, w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::PrevValue, w, cx| {
        this.step_for_all(Step::Prev, w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Write, w, cx| {
        this.write_for_all(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Apply, w, cx| {
        this.apply_for_all(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::LeaveField, w, cx| {
        this.leave_several_field(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::ShowRooms, _, cx| {
        this.show_which_rooms(cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Undo, _, cx| {
        this.undo_for_all(cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Discard, w, cx| {
        this.discard_several(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Review, w, cx| {
        this.review_several(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Mark, _, cx| {
        this.mark_change(None, cx);
    }))
    .on_action(cx.listener(|this, a: &actions::MarkChange, _, cx| {
        this.mark_change(Some(a.change), cx);
    }))
    .on_action(cx.listener(|this, _: &actions::GroupByRoom, _, cx| {
        this.group_several(None, cx);
    }))
    .on_action(cx.listener(|this, a: &actions::Group, _, cx| {
        this.group_several(Some(a.by_room), cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Make, _, cx| {
        this.make_several(cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Back, w, cx| {
        this.back_from_review(w, cx);
    }))
    .on_action(cx.listener(|this, a: &actions::TakeOut, w, cx| {
        this.take_out(a.room, w, cx);
    }))
}

/// One of the page's two sides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    /// The rooms' Matrix state.
    Everyone,
    /// Kyubi's own settings.
    Mine,
}

/// A value a line offers.
pub(super) struct Offer {
    /// `None` leaves the rooms as they are.
    pub(super) value: Option<Value>,
    pub(super) label: String,
    /// How many rooms and spaces have it now.
    pub(super) rooms: usize,
    pub(super) chosen: bool,
}

/// One setting as the page shows it.
pub(super) struct Line {
    pub(super) subject: Subject,
    /// Its name in accessibility IDs and snapshots.
    pub(super) id: String,
    pub(super) title: String,
    /// What it does, for the opened line.
    pub(super) about: String,
    pub(super) section: &'static str,
    pub(super) state: SettingState,
    pub(super) offers: Vec<Offer>,
    /// Whether they are too long to stand side by side.
    pub(super) stacked: bool,
    /// Whether a value of its own can be written for all the rooms.
    pub(super) writes: bool,
    /// Why nobody can change it here, if so.
    pub(super) locked: Option<String>,
    /// Which value which rooms have, in words: the value, or why there is
    /// none, and the rooms.
    pub(super) which: Vec<(String, Vec<RoomKey>)>,
    /// What the user's choice does, once there is one.
    pub(super) effect: Option<String>,
    /// What the user is to know about that before the list says it.
    pub(super) warnings: Vec<String>,
}

impl Line {
    /// Whether the user chose a value for it.
    pub(super) const fn edited(&self) -> bool {
        self.effect.is_some()
    }

    /// What it says of the rooms as they are.
    pub(super) fn agreement(&self) -> String {
        let all: usize = self.state.groups.iter().map(|g| g.rooms.len()).sum();
        match self.state.agreement {
            Agreement::Same(_) if self.state.without.is_empty() => {
                format!("The same in all {all}")
            }
            Agreement::Same(_) if all == 1 => "Only 1 has it".to_owned(),
            Agreement::Same(_) => format!("The same in the {all} that have it"),
            Agreement::Different => "Not the same in all".to_owned(),
            Agreement::Unclear => {
                let unread = self.state.unread.len();
                format!("{unread} of {} could not be read", all + unread)
            }
            Agreement::Nowhere => String::new(),
        }
    }
}

/// What the user chose for a setting.
struct Edit {
    subject: Subject,
    new: Value,
    /// The rooms left out of it in the list of changes.
    left_out: Vec<u64>,
}

/// What became of a change that was to be made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Told {
    Done,
    /// It was not made, for the reason given.
    Not(String),
}

/// One row of the list of changes.
pub(super) enum Entry {
    /// A setting's or a room's heading, with how many changes stand under
    /// it.
    Heading { text: String, count: String },
    /// A change, or one that was left out.
    Change {
        /// Its place among the changes.
        place: usize,
        room: RoomKey,
        setting: Setting,
        /// The room's name, or the setting's where the list goes by room.
        text: String,
        old: String,
        new: String,
        on: bool,
        told: Option<Told>,
    },
    /// Something to know about what stands above it.
    Note { warning: bool, text: String },
}

/// How far the list of changes is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    /// It is shown, and nothing was changed.
    Asking,
    /// The changes are made.
    Making,
    /// All that could be made is, and the list says what was not.
    Made,
}

impl Stage {
    const fn name(self) -> &'static str {
        match self {
            Self::Asking => "asking",
            Self::Making => "making",
            Self::Made => "made",
        }
    }
}

/// The list of changes.
pub(super) struct Review {
    pub(super) stage: Stage,
    pub(super) entries: Vec<Entry>,
    /// The selected change, by its place among the changes.
    pub(super) selected: usize,
    pub(super) list: ListState,
    /// How many changes are to be made, and how many rooms and spaces get
    /// some, as the button counts them.
    pub(super) changes: usize,
    pub(super) places: String,
    /// How many different warnings the changes come with, which can stand
    /// below what is on screen.
    pub(super) warnings: usize,
    /// Set to end the run of Kyubi's own settings after the change under
    /// way.
    stop: Rc<Cell<bool>>,
    /// The background task the changes are made as, where they are sent.
    pub(super) task: Option<u64>,
}

impl Review {
    /// How many changes the list holds, left out or not.
    fn count(&self) -> usize {
        let change = |entry: &&Entry| matches!(entry, Entry::Change { .. });
        self.entries.iter().filter(change).count()
    }

    /// The changes that stand first under a heading, by their places.
    fn starts(&self) -> Vec<usize> {
        let mut first = false;
        let of = |entry: &Entry| match entry {
            Entry::Heading { .. } => {
                first = true;
                None
            }
            Entry::Change { place, .. } => std::mem::take(&mut first).then_some(*place),
            Entry::Note { .. } => None,
        };
        self.entries.iter().filter_map(of).collect()
    }

    /// How many of the changes have been told of.
    pub(super) fn told(&self) -> usize {
        let told = |entry: &&Entry| matches!(entry, Entry::Change { told: Some(_), .. });
        self.entries.iter().filter(told).count()
    }

    /// How many were not made.
    pub(super) fn missed(&self) -> usize {
        let missed = |entry: &&Entry| {
            matches!(
                entry,
                Entry::Change {
                    told: Some(Told::Not(_)),
                    ..
                }
            )
        };
        self.entries.iter().filter(missed).count()
    }
}

/// How far the rooms' values are read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Reading {
    #[default]
    Not,
    /// They were asked for.
    Asked,
    /// They changed since they were asked for, and will be asked for again.
    Again,
}

/// What the page keeps of one side.
#[derive(Default)]
pub(super) struct Half {
    reading: Reading,
    /// Whether they were read once.
    pub(super) read: bool,
    /// Whether they may have changed since, unnoticed.
    stale: bool,
    facts: Vec<RoomFacts>,
    edits: Vec<Edit>,
    pub(super) lines: Vec<Line>,
    /// What the edits would change; the list on screen while there is one.
    plan: Option<Plan>,
    pub(super) selected: usize,
    /// Whether the selection went there as the start of its section.
    pub(super) led: bool,
    /// The line that shows which rooms have which value.
    pub(super) opened: Option<Setting>,
    pub(super) review: Option<Review>,
}

/// A page for several rooms.
pub(super) struct Page {
    pub(super) account: usize,
    pub(super) rooms: Vec<RoomKey>,
    pub(super) side: Side,
    everyone: Half,
    mine: Half,
    own: own::Names,
    shared: everyone::State,
    /// The setting a value is written for.
    pub(super) writing: Option<Setting>,
    /// Whether the list of changes goes by room.
    pub(super) by_room: bool,
    pub(super) field: Entity<InputState>,
    pub(super) scroll: ScrollHandle,
}

impl Page {
    /// The side that is shown.
    pub(super) const fn half(&self) -> &Half {
        self.of(self.side)
    }

    const fn of(&self, side: Side) -> &Half {
        match side {
            Side::Everyone => &self.everyone,
            Side::Mine => &self.mine,
        }
    }

    const fn half_mut(&mut self) -> &mut Half {
        self.of_mut(self.side)
    }

    const fn of_mut(&mut self, side: Side) -> &mut Half {
        match side {
            Side::Everyone => &mut self.everyone,
            Side::Mine => &mut self.mine,
        }
    }

    /// Whether changes of either side are being made.
    fn making(&self) -> bool {
        [&self.everyone, &self.mine].iter().any(|half| {
            let review = half.review.as_ref();
            review.is_some_and(|review| review.stage == Stage::Making)
        })
    }

    /// How many settings the user changed on the side shown, and the rooms
    /// and spaces that changes, in words; none while nothing would change.
    pub(super) fn changes(&self) -> Option<(usize, String)> {
        let half = self.half();
        let plan = half.plan.as_ref().filter(|plan| plan.changes() > 0)?;
        let changed = half.edits.iter().filter(|edit| {
            plan.pairs()
                .iter()
                .any(|pair| pair.setting == edit.subject.setting && pair.fate == Fate::Change)
        });
        Some((changed.count(), places(plan.rooms(), plan.spaces())))
    }

    /// Whether the user chose anything on the side shown.
    pub(super) const fn edited(&self) -> bool {
        !self.half().edits.is_empty()
    }
}

/// `rooms` rooms and `spaces` spaces, in words.
pub(super) fn places(rooms: usize, spaces: usize) -> String {
    let spaces_text = || counted(spaces, "space", "spaces");
    match (rooms, spaces) {
        (_, 0) => counted(rooms, "room", "rooms"),
        (0, _) => spaces_text(),
        _ => format!("{} and {}", counted(rooms, "room", "rooms"), spaces_text()),
    }
}

/// Which of the page's acts there is something for.
#[derive(Clone, Copy, Debug, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each answers for an entry of the palette"
)]
pub(super) struct Offers {
    /// A line is selected.
    pub(super) lines: bool,
    /// Its choice can be undone.
    pub(super) undo: bool,
    /// Something is chosen.
    pub(super) edited: bool,
    /// Something would change.
    pub(super) review: bool,
    /// The list of changes waits.
    pub(super) asking: bool,
    /// The list is there.
    pub(super) back: bool,
}

/// The workspace's pages for several rooms, by their context key. One that
/// is closed keeps what was chosen in it, for when its tab is opened again.
#[derive(Default)]
pub(super) struct SeveralUi {
    pages: HashMap<u64, Page>,
    /// The pages a panel showed last.
    shown: Vec<u64>,
    /// How many answers are awaited, for the idle signal.
    pending: usize,
}

impl SeveralUi {
    /// What a context key names, if it is a page's.
    pub(super) fn kind(&self, context: u64) -> Option<PanelKind> {
        self.pages
            .get(&context)
            .map(|page| PanelKind::Several(page.account, context))
    }

    pub(super) fn page(&self, context: u64) -> Option<&Page> {
        self.pages.get(&context)
    }

    /// How many answers are awaited.
    pub(super) const fn pending(&self) -> usize {
        self.pending
    }

    /// Whether a page that is open, or still makes its changes, is about
    /// (account, room), so that what is known of the room is kept.
    pub(super) fn holds(&self, account: usize, room: RoomKey) -> bool {
        self.pages.iter().any(|(context, page)| {
            page.account == account
                && page.rooms.contains(&room)
                && (self.shown.contains(context) || page.making())
        })
    }

    /// Forgets the pages of a removed account.
    pub(super) fn forget_account(&mut self, account: usize) {
        for page in self.pages.values_mut().filter(|p| p.account == account) {
            page.rooms.clear();
            page.everyone = Half::default();
            page.mine = Half::default();
            page.own = own::Names::default();
            page.shared = everyone::State::default();
            page.writing = None;
        }
    }
}

impl Workspace {
    /// The rooms `manage::Open` and `room::OpenSettings` are about while
    /// some are ticked in the navigator that has the focus: the account, and
    /// those of them that it is in.
    pub(super) fn ticked_to_set(&self) -> Option<(usize, Vec<RoomKey>)> {
        let panel = self.layout.focused_panel();
        let ticks =
            self.panel_kind(panel) == PanelKind::View(ViewKind::Navigator) && self.acts_on_ticks();
        ticks.then(|| {
            let mut rooms = self.entries_acted_on();
            rooms.retain(|room| {
                self.is_space(self.nav.account, *room)
                    || self
                        .nav_entry(*room)
                        .is_some_and(|entry| entry.membership == Membership::Joined)
            });
            (self.nav.account, rooms)
        })
    }

    /// The name of a room of the page, on the rail or in the list.
    pub(super) fn several_name(&self, account: usize, room: RoomKey) -> String {
        let model = self.accounts.get(account);
        let name = model.map_or_else(String::new, |model| {
            let tab = model.strip.iter().find(|tab| tab.space == room);
            tab.map_or_else(|| model.room_name(room), |tab| tab.name.clone())
        });
        if name.is_empty() {
            // It left the list while the page is open.
            return "a room you left".to_owned();
        }
        name
    }

    /// Opens the page of `rooms` on `side`, or goes to the one that is open
    /// for these very rooms.
    pub(super) fn open_several(
        &mut self,
        account: usize,
        rooms: Vec<RoomKey>,
        side: Side,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let open = self.several.shown.iter().copied().find(|context| {
            let page = self.several.pages.get(context);
            page.is_some_and(|page| page.account == account && page.rooms == rooms)
        });
        let context = open.unwrap_or_else(|| {
            let key = self.next_context;
            self.next_context += 1;
            let field = value_field(key, window, cx);
            let page = Page {
                account,
                rooms,
                side,
                everyone: Half::default(),
                mine: Half::default(),
                own: own::Names::default(),
                shared: everyone::State::default(),
                writing: None,
                by_room: false,
                field,
                scroll: ScrollHandle::new(),
            };
            self.several.pages.insert(key, page);
            key
        });
        if let Some(page) = self.several.pages.get_mut(&context) {
            page.side = side;
            page.writing = None;
        }
        self.open_several_panel(context, window, cx);
    }

    /// Goes to the panel of page `context`, or opens one.
    fn open_several_panel(
        &mut self,
        context: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let page = self.several.pages.get(&context);
        let Some(raw) = page.and_then(|page| u32::try_from(page.account + 1).ok()) else {
            return;
        };
        let facts = PanelFacts {
            context: ContextKey::new(context),
            role: PanelRole::Navigation,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: false,
        };
        self.open_in_preview(facts, window, cx);
        self.reconcile_several(cx);
    }

    /// Reads the rooms of the pages that a panel shows and that were not
    /// read yet, and lets go of what was read for pages that closed.
    pub(super) fn reconcile_several(&mut self, cx: &mut Context<'_, Self>) {
        let shown: Vec<u64> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|p| match self.panel_kind(p) {
                PanelKind::Several(_, context) => Some(context),
                _ => None,
            })
            .collect();
        let closed = self.several.shown.iter().any(|was| !shown.contains(was));
        let opened: Vec<u64> = shown
            .iter()
            .copied()
            .filter(|now| !self.several.shown.contains(now))
            .collect();
        self.several.shown = shown;
        if closed {
            for (context, page) in &mut self.several.pages {
                if !self.several.shown.contains(context) {
                    // Nobody looks at it, so it is told of no change.
                    page.let_go();
                    page.mine.stale = page.mine.read;
                }
            }
            self.drop_reports(cx);
        }
        for context in opened {
            self.read_several(context, cx);
        }
        for context in self.several.shown.clone() {
            let read = |page: &Page| {
                let current = match page.side {
                    Side::Mine => page.mine.read && !page.mine.stale,
                    // For as long as it is told of what changes.
                    Side::Everyone => page.shared.follows(),
                };
                current || page.half().reading != Reading::Not || page.rooms.is_empty()
            };
            if !self.several.pages.get(&context).is_none_or(read) {
                self.read_several(context, cx);
            }
        }
    }

    /// Has what the shown side of page `context` is about read again.
    fn read_several(&mut self, context: u64, cx: &mut Context<'_, Self>) {
        if let Some(side) = self.several.pages.get(&context).map(|page| page.side) {
            self.read_side(context, side, cx);
        }
    }

    fn read_side(&mut self, context: u64, side: Side, cx: &mut Context<'_, Self>) {
        match side {
            Side::Mine => self.read_own(context, cx),
            Side::Everyone => self.read_everyone(context, cx),
        }
    }

    /// The settings changed: what the open pages show of Kyubi's own is read
    /// again.
    pub(super) fn own_settings_changed(&mut self, cx: &mut Context<'_, Self>) {
        for context in self.several.shown.clone() {
            self.read_own(context, cx);
        }
    }

    /// The background task that the page in panel `panel` sends its changes
    /// as.
    pub(super) fn several_task(&self, panel: u64) -> Option<u64> {
        let mut panels = self.layout.panels().into_iter();
        let panel = panels.find(|id| id.raw() == panel)?;
        let PanelKind::Several(_, context) = self.panel_kind(panel) else {
            return None;
        };
        let review = self.several.pages.get(&context)?.everyone.review.as_ref()?;
        review.task.filter(|_| review.stage == Stage::Making)
    }

    /// The focused page's context.
    pub(super) fn several_focused(&self) -> Option<u64> {
        match self.panel_kind(self.layout.focused_panel()) {
            PanelKind::Several(_, context) => Some(context),
            _ => None,
        }
    }

    /// The focused page, where its lines can be changed: no list of changes
    /// is open. The status line says otherwise.
    fn several_open(&mut self, cx: &mut Context<'_, Self>) -> Option<u64> {
        let Some(context) = self.several_focused() else {
            self.refuse("Refused: the focused panel sets no several rooms", cx);
            return None;
        };
        let page = self.several.pages.get(&context)?;
        if page.half().review.is_some() {
            self.refuse("Refused: go back from the list of changes first", cx);
            return None;
        }
        Some(context)
    }

    fn several_changed(&mut self, cx: &mut Context<'_, Self>) {
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// Makes the lines of `side` of page `context` again from what was read
    /// and chosen, with what the choices would change. While a list of
    /// changes is open, nothing is made anew: the list stays as it is shown.
    fn relist_several(&mut self, context: u64, side: Side, cx: &mut Context<'_, Self>) {
        let Some(page) = self.several.pages.get_mut(&context) else {
            return;
        };
        if page.of(side).review.is_some() {
            return;
        }
        page.replan(side);
        let mut lines = match side {
            Side::Mine => page.own_lines(),
            Side::Everyone => page.everyone_lines(),
        };
        let Some(page) = self.several.pages.get(&context) else {
            return;
        };
        let (account, half) = (page.account, page.of(side));
        let effects: Vec<Option<(String, Vec<String>)>> = lines
            .iter()
            .map(|line| {
                let setting = line.subject.setting;
                let edit = half.edits.iter().find(|e| e.subject.setting == setting)?;
                let pairs: Vec<Pair> = half
                    .plan
                    .iter()
                    .flat_map(Plan::pairs)
                    .filter(|pair| pair.setting == edit.subject.setting)
                    .copied()
                    .collect();
                let name = |room: u64| self.several_name(account, RoomKey(room));
                let warnings = page.warnings_of(&pairs, name);
                Some((page.effect(&pairs, name), warnings))
            })
            .collect();
        for (line, effect) in lines.iter_mut().zip(effects) {
            if let Some((effect, warnings)) = effect {
                line.effect = Some(effect);
                line.warnings = warnings;
            }
        }
        let Some(half) = self.several.pages.get_mut(&context).map(|p| p.of_mut(side)) else {
            return;
        };
        let on = half
            .lines
            .get(half.selected)
            .map(|line| line.subject.setting);
        half.selected = on
            .and_then(|on| lines.iter().position(|line| line.subject.setting == on))
            .unwrap_or(half.selected)
            .min(lines.len().saturating_sub(1));
        half.lines = lines;
        self.data_revision += 1;
        cx.notify();
    }

    /// `several::ShowSide`, or `OtherSide` without one.
    fn show_side(&mut self, side: Option<Side>, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(context) = self.several_focused() else {
            return self.refuse("Refused: the focused panel sets no several rooms", cx);
        };
        if let Some(page) = self.several.pages.get_mut(&context) {
            let to = side.unwrap_or(match page.side {
                Side::Everyone => Side::Mine,
                Side::Mine => Side::Everyone,
            });
            if to != page.side {
                page.side = to;
                page.writing = None;
            }
        }
        self.reconcile_several(cx);
        self.sync_focus(window, cx);
        self.several_changed(cx);
    }

    fn step_several(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        let Some(page) = self
            .several_focused()
            .and_then(|context| self.several.pages.get(&context))
        else {
            return;
        };
        let half = page.half();
        let to = match &half.review {
            Some(review) => move_in(Some(review.selected), review.count(), step),
            None => move_in(Some(half.selected), half.lines.len(), step),
        };
        if let Some(to) = to {
            self.select_several(to, cx);
        }
    }

    /// Selects the first line of the next section, or of the one before; in
    /// the list of changes, the first change under a heading.
    fn step_several_section(&mut self, forward: bool, cx: &mut Context<'_, Self>) {
        let focused = self.several_focused();
        let Some(page) = focused.and_then(|context| self.several.pages.get(&context)) else {
            return self.refuse("Refused: the focused panel sets no several rooms", cx);
        };
        let half = page.half();
        let (selected, starts) = if let Some(review) = &half.review {
            (review.selected, review.starts())
        } else {
            let section = |at: usize| half.lines.get(at).map(|line| line.section);
            let first = |at: &usize| at.checked_sub(1).and_then(section) != section(*at);
            (half.selected, (0..half.lines.len()).filter(first).collect())
        };
        let to = if forward {
            starts.iter().find(|start| **start > selected)
        } else {
            starts.iter().rfind(|start| **start < selected)
        };
        let Some(to) = to.copied() else {
            return;
        };
        if self.select_several(to, cx)
            && let Some(page) = focused.and_then(|context| self.several.pages.get_mut(&context))
        {
            page.half_mut().led = true;
        }
    }

    /// Selects a line, or a change while the list of them is open. Whether
    /// there is one.
    fn select_several(&mut self, at: usize, cx: &mut Context<'_, Self>) -> bool {
        let Some(page) = self
            .several_focused()
            .and_then(|context| self.several.pages.get_mut(&context))
        else {
            self.refuse("Refused: the focused panel sets no several rooms", cx);
            return false;
        };
        let half = page.of_mut(page.side);
        if let Some(review) = &mut half.review {
            if at >= review.count() {
                self.refuse("Refused: the list has no such change", cx);
                return false;
            }
            review.selected = at;
            review.reveal();
        } else {
            let Some(line) = half.lines.get(at) else {
                self.refuse("Refused: the page has no such line", cx);
                return false;
            };
            let setting = line.subject.setting;
            half.selected = at;
            half.led = false;
            if page.writing.is_some_and(|on| on != setting) {
                page.writing = None;
            }
        }
        self.several_changed(cx);
        true
    }

    /// The selected line of the focused page, if it can be changed; the
    /// status line says otherwise.
    fn line_to_set(&mut self, cx: &mut Context<'_, Self>) -> Option<u64> {
        let context = self.several_open(cx)?;
        let half = self.several.pages.get(&context)?.half();
        let locked = half.lines.get(half.selected)?.locked.clone();
        if let Some(why) = locked {
            self.refuse(format!("Refused: {why}"), cx);
            return None;
        }
        Some(context)
    }

    /// `several::Choose` on the selected line.
    fn choose_for_all(&mut self, value: usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(context) = self.line_to_set(cx) else {
            return;
        };
        let Some(page) = self.several.pages.get_mut(&context) else {
            return;
        };
        page.writing = None;
        let half = page.half();
        let Some(line) = half.lines.get(half.selected) else {
            return;
        };
        let Some(offer) = line.offers.get(value) else {
            return self.refuse("Refused: the line has no such value", cx);
        };
        let (subject, value) = (line.subject, offer.value);
        self.set_for_all(context, subject, value, cx);
        self.sync_focus(window, cx);
    }

    /// Notes that the user wants `subject` at `value` in all the rooms, or
    /// leaves them as they are.
    fn set_for_all(
        &mut self,
        context: u64,
        subject: Subject,
        value: Option<Value>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(page) = self.several.pages.get_mut(&context) else {
            return;
        };
        let side = page.side;
        let half = page.of_mut(side);
        // What they all have already changes nothing.
        let now = half
            .lines
            .iter()
            .find(|line| line.subject.setting == subject.setting)
            .map(|line| line.state.agreement);
        let new = value.filter(|value| now != Some(Agreement::Same(*value)));
        let place = half
            .edits
            .iter()
            .position(|edit| edit.subject.setting == subject.setting);
        match (new, place.and_then(|place| half.edits.get_mut(place))) {
            (Some(new), Some(edit)) if edit.new == new => {}
            (Some(new), Some(edit)) => {
                *edit = Edit {
                    subject,
                    new,
                    left_out: Vec::new(),
                };
            }
            (Some(new), None) => half.edits.push(Edit {
                subject,
                new,
                left_out: Vec::new(),
            }),
            (None, Some(_)) => half
                .edits
                .retain(|edit| edit.subject.setting != subject.setting),
            (None, None) => {}
        }
        self.relist_several(context, side, cx);
        self.keep_several(context, cx);
        self.several_changed(cx);
    }

    /// Makes the page an ordinary tab once something is chosen in it: the
    /// next room looked at would take a preview's place.
    fn keep_several(&mut self, context: u64, cx: &mut Context<'_, Self>) {
        let edited = |page: &Page| !page.mine.edits.is_empty() || !page.everyone.edits.is_empty();
        if !self.several.pages.get(&context).is_some_and(edited) {
            return;
        }
        for panel in self.layout.panels() {
            if matches!(self.panel_kind(panel), PanelKind::Several(_, of) if of == context) {
                self.keep_preview(panel.raw(), cx);
            }
        }
    }

    /// `several::NextValue` and `PrevValue`.
    fn step_for_all(&mut self, step: Step, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(context) = self.line_to_set(cx) else {
            return;
        };
        let Some(half) = self.several.pages.get(&context).map(Page::half) else {
            return;
        };
        let Some(line) = half.lines.get(half.selected) else {
            return;
        };
        let at = line.offers.iter().position(|offer| offer.chosen);
        if let Some(to) = move_in(at, line.offers.len(), step) {
            self.choose_for_all(to, window, cx);
        }
    }

    /// `several::Write`: opens the field for one value for all the rooms,
    /// or, in a line that has none, goes to its next value.
    fn write_for_all(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(context) = self.line_to_set(cx) else {
            return;
        };
        let Some(page) = self.several.pages.get_mut(&context) else {
            return;
        };
        let half = page.half();
        let Some(line) = half.lines.get(half.selected) else {
            return;
        };
        if !line.writes {
            return self.step_for_all(Step::Next, window, cx);
        }
        let setting = line.subject.setting;
        let chosen = line.offers.iter().find(|offer| offer.chosen);
        let text = page.written(chosen.and_then(|offer| offer.value));
        page.writing = Some(setting);
        let field = page.field.clone();
        field.update(cx, |field, cx| {
            field.set_value(text, window, cx);
            field.select_all(window, cx);
            field.focus(window, cx);
        });
        self.several_changed(cx);
    }

    /// `several::Apply`.
    fn apply_for_all(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(context) = self.line_to_set(cx) else {
            return;
        };
        let Some(page) = self.several.pages.get_mut(&context) else {
            return;
        };
        let Some(setting) = page.writing else {
            return self.refuse("Refused: nothing is written here", cx);
        };
        let text = page.field.read(cx).value().to_string();
        let half = page.of(page.side);
        let subject = half
            .lines
            .iter()
            .map(|line| line.subject)
            .find(|subject| subject.setting == setting);
        let read = page.read_value(setting, &text, cx);
        match (subject, read) {
            (Some(subject), Ok(value)) => {
                page.writing = None;
                self.set_for_all(context, subject, Some(value), cx);
                self.sync_focus(window, cx);
            }
            // The field stays open, to be corrected.
            (_, Err(why)) => self.refuse(format!("Refused: {why}"), cx),
            (None, _) => {}
        }
    }

    fn leave_several_field(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(page) = self
            .several_focused()
            .and_then(|context| self.several.pages.get_mut(&context))
        {
            page.writing = None;
        }
        self.sync_focus(window, cx);
        self.several_changed(cx);
    }

    /// `several::ShowRooms`.
    fn show_which_rooms(&mut self, cx: &mut Context<'_, Self>) {
        let Some(context) = self.several_open(cx) else {
            return;
        };
        if let Some(half) = self.several.pages.get_mut(&context).map(Page::half_mut) {
            let on = half.lines.get(half.selected).map(|l| l.subject.setting);
            half.opened = on.filter(|on| half.opened != Some(*on));
        }
        self.several_changed(cx);
    }

    /// `several::Undo`.
    fn undo_for_all(&mut self, cx: &mut Context<'_, Self>) {
        let Some(context) = self.several_open(cx) else {
            return;
        };
        let half = self.several.pages.get(&context).map(Page::half);
        let line = half.and_then(|half| half.lines.get(half.selected));
        match line.filter(|line| line.edited()).map(|line| line.subject) {
            Some(subject) => self.set_for_all(context, subject, None, cx),
            None => self.refuse("Refused: nothing was chosen in this line", cx),
        }
    }

    /// `several::Discard`.
    fn discard_several(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(context) = self.several_open(cx) else {
            return;
        };
        let Some(page) = self.several.pages.get_mut(&context) else {
            return;
        };
        page.writing = None;
        let side = page.side;
        page.of_mut(side).edits.clear();
        self.relist_several(context, side, cx);
        self.sync_focus(window, cx);
        self.several_changed(cx);
    }

    /// `several::TakeOut`: takes a room out of the page, and with it out of
    /// everything that was chosen.
    fn take_out(&mut self, room: usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(context) = self.several_open(cx) else {
            return;
        };
        let Some(page) = self.several.pages.get_mut(&context) else {
            return;
        };
        if page.making() || page.mine.review.is_some() || page.everyone.review.is_some() {
            return self.refuse("Refused: a list of changes is open on the other side", cx);
        }
        if page.rooms.len() < 2 {
            return self.refuse("Refused: the page is about this room alone", cx);
        }
        if room >= page.rooms.len() {
            return self.refuse("Refused: the page has no such room", cx);
        }
        let gone = page.rooms.remove(room);
        for side in [Side::Everyone, Side::Mine] {
            page.of_mut(side).facts.retain(|facts| facts.room != gone.0);
        }
        page.shared.take_out(gone);
        self.drop_reports(cx);
        for side in [Side::Everyone, Side::Mine] {
            self.relist_several(context, side, cx);
        }
        self.sync_focus(window, cx);
        self.several_changed(cx);
    }

    /// `several::Review`.
    fn review_several(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(context) = self.several_open(cx) else {
            return;
        };
        let Some(page) = self.several.pages.get_mut(&context) else {
            return;
        };
        if page.changes().is_none() {
            return self.refuse("Refused: nothing would change", cx);
        }
        page.writing = None;
        let half = page.half_mut();
        half.review = Some(Review {
            stage: Stage::Asking,
            entries: Vec::new(),
            selected: 0,
            list: ListState::new(0, ListAlignment::Top, px(400.)),
            changes: 0,
            places: String::new(),
            warnings: 0,
            stop: Rc::default(),
            task: None,
        });
        self.list_changes(context);
        self.keep_several(context, cx);
        self.sync_focus(window, cx);
        self.several_changed(cx);
    }

    /// Fills the list of changes of page `context` from its plan.
    fn list_changes(&mut self, context: u64) {
        let Some(page) = self.several.pages.get(&context) else {
            return;
        };
        let half = page.half();
        let (Some(plan), Some(_)) = (&half.plan, &half.review) else {
            return;
        };
        let entries = self.change_entries(page, plan);
        let (changes, places) = (plan.changes(), places(plan.rooms(), plan.spaces()));
        let warnings = page.warned_of(plan.pairs(), |_| String::new()).len();
        let review = self.several.pages.get_mut(&context).and_then(|page| {
            let half = page.half_mut();
            half.review.as_mut()
        });
        if let Some(review) = review {
            // As many rows as before keep their heights and the place.
            if review.list.item_count() == entries.len() {
                review.list.remeasure();
            } else {
                review.list.reset(entries.len());
            }
            review.entries = entries;
            review.changes = changes;
            review.places = places;
            review.warnings = warnings;
            review.selected = review.selected.min(review.count().saturating_sub(1));
        }
    }

    /// The rows of the list of changes: under each setting its rooms, or
    /// under each room its settings.
    fn change_entries(&self, page: &Page, plan: &Plan) -> Vec<Entry> {
        let name = |room: u64| self.several_name(page.account, RoomKey(room));
        let title = |setting: Setting| {
            let line = page
                .half()
                .lines
                .iter()
                .find(|l| l.subject.setting == setting);
            line.map_or_else(String::new, |line| line.title.clone())
        };
        let value = |setting, value: Option<Value>, let_in| {
            value.map_or_else(
                || "?".to_owned(),
                |value| self.several_value(page, setting, value, let_in),
            )
        };
        let mut groups: Vec<(String, Vec<Pair>)> = Vec::new();
        if page.by_room {
            // In the page's order, not in that of the user's choices.
            let lines = &page.half().lines;
            let place = |of: Setting| lines.iter().position(|line| line.subject.setting == of);
            for room in &page.rooms {
                let pairs = plan.pairs().iter().filter(|pair| pair.room == room.0);
                let mut pairs: Vec<Pair> = pairs.copied().collect();
                pairs.sort_by_cached_key(|pair| place(pair.setting));
                groups.push((name(room.0), pairs));
            }
        } else {
            for line in &page.half().lines {
                let of = line.subject.setting;
                let pairs = plan.pairs().iter().filter(|pair| pair.setting == of);
                groups.push((line.title.clone(), pairs.copied().collect()));
            }
        }
        let mut entries = Vec::new();
        let mut place = 0;
        for (text, pairs) in groups {
            let listed = |pair: &&Pair| matches!(pair.fate, Fate::Change | Fate::LeftOut);
            let changes = pairs.iter().filter(|pair| pair.fate == Fate::Change);
            // What is only so already, or has no such setting, needs no
            // heading of its own.
            let says =
                |pair: &Pair| matches!(pair.fate, Fate::Change | Fate::LeftOut | Fate::Cannot(_));
            if !pairs.iter().any(says) {
                continue;
            }
            let count = if page.by_room {
                counted(changes.count(), "setting", "settings")
            } else {
                let spaces = changes.clone().filter(|pair| pair.space).count();
                places(changes.count() - spaces, spaces)
            };
            entries.push(Entry::Heading { text, count });
            for pair in pairs.iter().filter(listed) {
                entries.push(Entry::Change {
                    place,
                    room: RoomKey(pair.room),
                    setting: pair.setting,
                    text: if page.by_room {
                        title(pair.setting)
                    } else {
                        name(pair.room)
                    },
                    old: value(pair.setting, pair.old, page.lets_in_now(pair.room)),
                    new: value(pair.setting, Some(pair.new), pair.let_in),
                    on: pair.fate == Fate::Change,
                    told: None,
                });
                place += 1;
            }
            let called = |pair: &Pair| {
                if page.by_room {
                    format!("\u{201c}{}\u{201d}", title(pair.setting))
                } else {
                    name(pair.room)
                }
            };
            let mut note = |warning, text| entries.push(Entry::Note { warning, text });
            if pairs
                .iter()
                .filter(listed)
                .any(|pair| pair.space && matches!(pair.setting, Setting::Own(_)))
            {
                note(
                    false,
                    "What is set for a space also counts for the rooms in it that have nothing \
                     of their own."
                        .to_owned(),
                );
            }
            // At the change it is about, or once for all it is about.
            for (text, about) in page.warned_of(&pairs, |pair| called(pair)) {
                let all = about.len() == pairs.iter().filter(|p| p.fate == Fate::Change).count();
                note(
                    true,
                    // Under a room's heading the sentence says enough.
                    if all || page.by_room {
                        text
                    } else {
                        format!("{}: {text}", about.join(", "))
                    },
                );
            }
            for (why, names) in page.cannot(&pairs, |pair| called(pair)) {
                note(
                    true,
                    format!("{} cannot be changed: {why}.", people::listed(&names)),
                );
            }
            let of = |fate| {
                let such = pairs.iter().filter(move |pair| pair.fate == fate);
                such.map(&called).collect::<Vec<_>>()
            };
            let same = of(Fate::Same);
            if !same.is_empty() {
                note(false, format!("Already so: {}", same.join(", ")));
            }
            let without = of(Fate::Without);
            if !without.is_empty() {
                note(
                    false,
                    format!("Without this setting: {}", without.join(", ")),
                );
            }
        }
        entries
    }

    /// `several::Mark` and `MarkChange`: leaves a change out, or puts it
    /// back.
    fn mark_change(&mut self, change: Option<usize>, cx: &mut Context<'_, Self>) {
        let Some(context) = self.several_focused() else {
            return self.refuse("Refused: the focused panel sets no several rooms", cx);
        };
        let Some(page) = self.several.pages.get_mut(&context) else {
            return;
        };
        let side = page.side;
        let half = page.of_mut(side);
        let Some(review) = half.review.as_mut().filter(|r| r.stage == Stage::Asking) else {
            return self.refuse("Refused: no list of changes waits for you", cx);
        };
        let at = change.unwrap_or(review.selected);
        let found = review.entries.iter().find_map(|entry| match entry {
            Entry::Change {
                place,
                room,
                setting,
                ..
            } if *place == at => Some((*room, *setting)),
            _ => None,
        });
        let Some((room, setting)) = found else {
            return self.refuse("Refused: the list has no such change", cx);
        };
        review.selected = at;
        if let Some(edit) = half
            .edits
            .iter_mut()
            .find(|edit| edit.subject.setting == setting)
        {
            if edit.left_out.contains(&room.0) {
                edit.left_out.retain(|left| *left != room.0);
            } else {
                edit.left_out.push(room.0);
            }
        }
        // From the same reading as before: the list says what it said.
        page.replan(side);
        self.list_changes(context);
        self.several_changed(cx);
    }

    /// `several::Group`, or `GroupByRoom`, which goes to the other way.
    fn group_several(&mut self, by_room: Option<bool>, cx: &mut Context<'_, Self>) {
        let Some(context) = self.several_focused() else {
            return self.refuse("Refused: the focused panel sets no several rooms", cx);
        };
        let Some(page) = self.several.pages.get_mut(&context) else {
            return;
        };
        let review = page.half().review.as_ref();
        if review.is_none_or(|review| review.stage != Stage::Asking) {
            return self.refuse("Refused: no list of changes waits for you", cx);
        }
        page.by_room = by_room.unwrap_or(!page.by_room);
        if let Some(review) = &mut page.half_mut().review {
            review.selected = 0;
        }
        self.list_changes(context);
        self.several_changed(cx);
    }

    /// `several::Back`.
    fn back_from_review(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(context) = self.several_focused() else {
            return;
        };
        let Some(page) = self.several.pages.get_mut(&context) else {
            return;
        };
        let side = page.side;
        let half = page.of_mut(side);
        match &half.review {
            Some(review) if review.stage == Stage::Making => match review.task {
                Some(task) => self.end_task(task, cx),
                None => review.stop.set(true),
            },
            Some(_) => {
                half.review = None;
                // What the rooms became meanwhile.
                self.read_several(context, cx);
                self.relist_several(context, side, cx);
                self.sync_focus(window, cx);
            }
            None => {}
        }
        self.several_changed(cx);
    }

    /// `several::Make`: makes the changes of the list on screen.
    fn make_several(&mut self, cx: &mut Context<'_, Self>) {
        let Some(context) = self.several_focused() else {
            return self.refuse("Refused: the focused panel sets no several rooms", cx);
        };
        let Some(page) = self.several.pages.get_mut(&context) else {
            return;
        };
        let (side, account) = (page.side, page.account);
        let half = page.of_mut(side);
        let Some(review) = half.review.as_mut().filter(|r| r.stage == Stage::Asking) else {
            return self.refuse("Refused: no list of changes waits for you", cx);
        };
        if review.changes == 0 {
            return self.refuse("Refused: every change is left out", cx);
        }
        let Some(plan) = half.plan.take() else {
            return;
        };
        review.stage = Stage::Making;
        // What was left out is no part of what is told of.
        let stop = Rc::clone(&review.stop);
        let agreed = plan.agreed();
        match side {
            Side::Mine => self.make_own(context, account, agreed, stop, cx),
            Side::Everyone => {
                if !self.make_everyone(context, account, agreed, cx) {
                    if let Some(page) = self.several.pages.get_mut(&context) {
                        page.everyone.review = None;
                    }
                    self.relist_several(context, side, cx);
                    return self.refuse("Refused: the account is not connected", cx);
                }
            }
        }
        self.several_changed(cx);
    }

    /// Notes what became of `lines` in the list of page `context`.
    fn tell_several(
        &mut self,
        context: u64,
        side: Side,
        lines: &[Change],
        told: &Told,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(review) = self
            .several
            .pages
            .get_mut(&context)
            .and_then(|page| page.of_mut(side).review.as_mut())
        else {
            return;
        };
        for (at, entry) in review.entries.iter_mut().enumerate() {
            if let Entry::Change {
                room,
                setting,
                on: true,
                told: slot,
                ..
            } = entry
                && lines
                    .iter()
                    .any(|line| line.room == room.0 && line.setting == *setting)
            {
                *slot = Some(told.clone());
                review.list.remeasure_items(at..at + 1);
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Every change of `side` was told of: the page is as before where all
    /// were made, and otherwise the list stays and says what was not.
    fn made_several(&mut self, context: u64, side: Side, cx: &mut Context<'_, Self>) {
        let Some(page) = self.several.pages.get_mut(&context) else {
            return;
        };
        let half = page.of_mut(side);
        let Some(review) = &mut half.review else {
            return;
        };
        let missed = review.missed();
        let done = review.told() - missed;
        let made = format!(
            "{} in {}",
            counted(done, "setting changed", "settings changed"),
            review.places
        );
        if missed == 0 {
            half.review = None;
            half.edits.clear();
            self.notice = Some(made.into());
        } else {
            review.stage = Stage::Made;
        }
        // Not only the side that is shown: the user may look at the other.
        self.read_side(context, side, cx);
        self.relist_several(context, side, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// The tab title of page `context`.
    pub(super) fn several_title(&self, reader: Reader, context: u64) -> String {
        let Some(page) = self.several.pages.get(&context) else {
            return "Several rooms".to_owned();
        };
        let name = self.accounts.get(page.account).map(|a| a.name(reader));
        let heading = self.several_heading(page);
        name.map_or_else(|| heading.clone(), |name| format!("{heading} - {name}"))
    }

    /// What the page is about, in words.
    pub(super) fn several_heading(&self, page: &Page) -> String {
        let spaces = page
            .rooms
            .iter()
            .filter(|room| self.is_space(page.account, **room))
            .count();
        let about = places(page.rooms.len() - spaces, spaces);
        match page.side {
            Side::Everyone => format!("Manage {about}"),
            Side::Mine => format!("Settings of {about}"),
        }
    }

    /// What the palette offers on the focused page.
    pub(super) fn several_offers(&self) -> Offers {
        let page = self
            .several_focused()
            .and_then(|context| self.several.pages.get(&context));
        page.map_or_else(Offers::default, |page| {
            let half = page.half();
            let stage = half.review.as_ref().map(|review| review.stage);
            let line = half.lines.get(half.selected);
            Offers {
                lines: stage.is_none() && line.is_some(),
                undo: stage.is_none() && line.is_some_and(Line::edited),
                edited: stage.is_none() && page.edited(),
                review: stage.is_none() && page.changes().is_some(),
                asking: stage == Some(Stage::Asking),
                back: stage.is_some(),
            }
        })
    }

    /// Whether the focused page's list of changes waits or is made, so that
    /// a side button of the mouse leaves it alone.
    pub(super) fn several_asks(&self, panel: PanelId) -> bool {
        let PanelKind::Several(_, context) = self.panel_kind(panel) else {
            return false;
        };
        let page = self.several.pages.get(&context);
        page.is_some_and(|page| {
            let review = page.half().review.as_ref();
            review.is_some_and(|review| review.stage != Stage::Made)
        })
    }

    /// The field of a page in which a value is written: the keys are its.
    pub(super) fn several_field(&self, panel: PanelId, cx: &gpui::App) -> Option<FocusHandle> {
        let PanelKind::Several(_, context) = self.panel_kind(panel) else {
            return None;
        };
        let page = self.several.pages.get(&context)?;
        page.writing?;
        Some(page.field.focus_handle(cx))
    }

    /// The part of the panel's key context that says what the page is
    /// doing.
    pub(super) fn several_context(&self, context: u64) -> &'static str {
        let review = self
            .several
            .pages
            .get(&context)
            .and_then(|page| page.half().review.as_ref());
        match review.map(|review| review.stage) {
            None => "SeveralRooms",
            Some(Stage::Asking) => "SeveralRooms several_asking",
            Some(Stage::Making) => "SeveralRooms several_making",
            Some(Stage::Made) => "SeveralRooms several_made",
        }
    }

    /// The page's view model. Rooms go by their interned keys, and a value
    /// somebody wrote is not in it.
    pub(super) fn several_model(&self, context: u64) -> Option<ModelSnap> {
        let page = self.several.pages.get(&context)?;
        let model = self.accounts.get(page.account)?;
        let half = page.half();
        let line = |line: &Line| SeveralLineSnap {
            line: line.id.clone(),
            state: match line.state.agreement {
                Agreement::Same(_) => "same",
                Agreement::Different => "different",
                Agreement::Unclear => "unread",
                Agreement::Nowhere => "nowhere",
            },
            chosen: line.offers.iter().position(|offer| offer.chosen),
            offers: line.offers.len(),
            edited: line.edited(),
            locked: line.locked.is_some(),
            warnings: line.warnings.len(),
        };
        let review = half.review.as_ref();
        let rows = review.map_or_default(|review| {
            let changes = review.entries.iter().filter_map(|entry| match entry {
                Entry::Change {
                    room,
                    setting,
                    on,
                    told,
                    ..
                } => Some(SeveralRowSnap {
                    room: room.0,
                    line: half
                        .lines
                        .iter()
                        .find(|line| line.subject.setting == *setting)
                        .map_or_else(String::new, |line| line.id.clone()),
                    on: *on,
                    told: told.as_ref().map(|told| match told {
                        Told::Done => "done",
                        Told::Not(_) => "not",
                    }),
                }),
                _ => None,
            });
            changes.collect()
        });
        Some(ModelSnap::SeveralRooms {
            account: page.account + 1,
            account_label: model.label.clone(),
            side: match page.side {
                Side::Everyone => "everyone",
                Side::Mine => "mine",
            },
            rooms: page.rooms.iter().map(|room| room.0).collect(),
            read: half.read,
            lines: half.lines.iter().map(line).collect(),
            selected: review.map_or(half.selected, |review| review.selected),
            settings: page.changes().map_or(0, |(settings, _)| settings),
            review: review.map(|review| review.stage.name()),
            changes: rows,
            to_make: review.map_or(0, |review| review.changes),
        })
    }
}

impl Page {
    /// What the edits of `side` would change, by the facts at hand.
    fn replan(&mut self, side: Side) {
        if side == Side::Everyone {
            // Kyubi's own settings need no leave of anybody.
            return self.plan_everyone();
        }
        let half = self.of_mut(side);
        let rows: Vec<Row> = half
            .edits
            .iter()
            .map(|edit| Row {
                subject: edit.subject,
                edited: Some(Edited {
                    new: edit.new,
                    allowed: Vec::new(),
                    left_out: edit.left_out.clone(),
                }),
            })
            .collect();
        half.plan = (!rows.is_empty()).then(|| plan(&half.facts, &rows));
    }

    /// A value as the page says it.
    fn value_text(&self, setting: Setting, value: Value) -> String {
        match (setting, value) {
            (Setting::Own(own), Value::Other(value)) => self.own.value_text(own, value),
            (Setting::Own(_), _) => String::new(),
            _ => self.everyone_text(setting, value),
        }
    }

    /// Those of `pairs` that cannot be changed, by the reason, as the end of
    /// a sentence, each by what `called` says.
    fn cannot(
        &self,
        pairs: &[Pair],
        called: impl Fn(&Pair) -> String,
    ) -> Vec<(String, Vec<String>)> {
        grouped(pairs.iter().filter_map(|pair| {
            let Fate::Cannot(why) = pair.fate else {
                return None;
            };
            let better = match why {
                Why::Forbidden | Why::Unread => self.shared.cannot(pair.room, pair.setting),
                Why::Unsettable | Why::NoSpace | Why::NamesNone => None,
            };
            Some((
                better.unwrap_or_else(|| why_text(why).to_owned()),
                called(pair),
            ))
        }))
    }

    /// What the changes among `pairs` are warned of, and which of them.
    fn warned_of(
        &self,
        pairs: &[Pair],
        called: impl Fn(&Pair) -> String,
    ) -> Vec<(String, Vec<String>)> {
        let changes = pairs.iter().filter(|pair| pair.fate == Fate::Change);
        grouped(changes.flat_map(|pair| {
            let warned = self.shared.warned(pair.room, pair.setting);
            let called = called(pair);
            warned.map(move |text| (text.to_owned(), called.clone()))
        }))
    }

    /// The same as sentences for the line of one setting.
    fn warnings_of(&self, pairs: &[Pair], name: impl Fn(u64) -> String) -> Vec<String> {
        let changes = pairs.iter().filter(|pair| pair.fate == Fate::Change);
        let count = changes.count();
        self.warned_of(pairs, |pair| name(pair.room))
            .into_iter()
            .map(|(text, rooms)| {
                if rooms.len() == count {
                    text
                } else {
                    format!("{}: {text}", some_of(&rooms))
                }
            })
            .collect()
    }

    /// What a choice does: how many rooms it changes, and which it cannot.
    fn effect(&self, pairs: &[Pair], name: impl Fn(u64) -> String) -> String {
        let count = |space| {
            let such = |pair: &&Pair| pair.fate == Fate::Change && pair.space == space;
            pairs.iter().filter(such).count()
        };
        let (rooms, spaces) = (count(false), count(true));
        let mut text = if rooms + spaces == 0 {
            "Changes nothing".to_owned()
        } else {
            format!("Changes {}", places(rooms, spaces))
        };
        for (why, names) in self.cannot(pairs, |pair| name(pair.room)) {
            text = format!("{text}, and not {}: {why}", some_of(&names));
        }
        let left = pairs.iter().filter(|p| p.fate == Fate::LeftOut).count();
        if left > 0 {
            text = format!("{text}, with {left} left out");
        }
        format!("{text}.")
    }

    /// What the field for a value starts with.
    fn written(&self, value: Option<Value>) -> String {
        let half = self.half();
        let setting = half.lines.get(half.selected).map(|l| l.subject.setting);
        match (setting, value) {
            (Some(Setting::Own(own)), Some(Value::Other(value))) => self.own.edit_text(own, value),
            (Some(Setting::Own(_)) | None, _) | (_, None) => String::new(),
            (Some(_), Some(value)) => self.everyone_written(value),
        }
    }

    /// The value that `text` writes for `setting`, or why it writes none.
    fn read_value(
        &mut self,
        setting: Setting,
        text: &str,
        cx: &gpui::App,
    ) -> Result<Value, String> {
        match setting {
            Setting::Own(own) => self.own.read_value(own, text, cx),
            _ => self.read_everyone_value(setting, text),
        }
    }
}

impl Review {
    /// Brings the selected change into view.
    fn reveal(&self) {
        let at = self.entries.iter().position(
            |entry| matches!(entry, Entry::Change { place, .. } if *place == self.selected),
        );
        if let Some(at) = at {
            self.list.scroll_to_reveal_item(at);
        }
    }
}

/// The field a value is written in.
fn value_field(
    context: u64,
    window: &mut Window,
    cx: &mut Context<'_, Workspace>,
) -> Entity<InputState> {
    cx.new(|cx| {
        let mut state = InputState::new(window, cx).placeholder("One for all of them");
        state.set_accessibility(
            InputAccessibility::new(Some(gpui::Role::TextInput))
                .with_label(Some("One value for all of them".into()))
                .with_accessibility_id(Some(
                    format!("kyubi.panel.{SEVERAL_VIEW}.{context}.value.field").into(),
                ))
                .with_value_exposed(false),
        );
        state
    })
}

/// The values a line offers: leaving the rooms as they are where they
/// differ, those of `all`, and those that rooms have beside them.
fn offers(all: Vec<(Value, String)>, state: &SettingState, chosen: Option<Value>) -> Vec<Offer> {
    let same = match state.agreement {
        Agreement::Same(value) => Some(value),
        _ => None,
    };
    let now = chosen.or(same);
    let as_they_are = Offer {
        value: None,
        label: "As they are".to_owned(),
        rooms: 0,
        chosen: now.is_none(),
    };
    let values = all.into_iter().map(|(value, label)| Offer {
        value: Some(value),
        label,
        // Where all have one, the line says so already.
        rooms: state
            .groups
            .iter()
            .find(|group| same.is_none() && group.value == value)
            .map_or(0, |group| group.rooms.len()),
        chosen: now == Some(value),
    });
    same.is_none()
        .then_some(as_they_are)
        .into_iter()
        .chain(values)
        .collect()
}

/// How many names a sentence lists before it counts the rest.
const NAMED: usize = 3;

/// The first few of `names`, and how many more there are.
fn some_of(names: &[String]) -> String {
    let more = names.len().saturating_sub(NAMED);
    let listed = names.iter().take(NAMED).cloned().collect::<Vec<_>>();
    match more {
        0 => people::listed(&listed),
        more => format!("{} and {more} more", listed.join(", ")),
    }
}

/// `pairs` of a text and a name with the names of each text together, in the
/// order the texts came.
fn grouped(pairs: impl Iterator<Item = (String, String)>) -> Vec<(String, Vec<String>)> {
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for (text, name) in pairs {
        match groups.iter_mut().find(|(other, _)| *other == text) {
            Some((_, names)) => names.push(name),
            None => groups.push((text, vec![name])),
        }
    }
    groups
}

/// Why a setting cannot be changed in a room, as the end of a sentence.
const fn why_text(why: Why) -> &'static str {
    match why {
        Why::Unread => "what it has now could not be read",
        Why::Unsettable => "no room can be given this value",
        Why::NoSpace => "it is in no space whose members could be let in",
        Why::NamesNone => "its own rule names no space, so nobody can say whom this would let in",
        Why::Forbidden => "you may not",
    }
}

/// Why a room was left alone just before a change, as a sentence.
const fn stop_text(why: Stop) -> &'static str {
    match why {
        Stop::Another => "Left as it is: it was changed since this list was made",
        Stop::Unread => "Left as it is: what it has now could not be read",
        Stop::Spaces => "Left as it is: other spaces would be let in than the list said",
    }
}

/// What is left of `changes` to be told of once nothing more is made.
fn rest_of(changes: &RoomChanges) -> Vec<Change> {
    changes.lines().to_vec()
}
