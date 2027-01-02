// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The navigator ([D38, D91](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Navigator](../../../../docs/ui-and-keyboard.md#navigator)):
//! the accounts along its top, the browsed account's spaces down its left
//! side, and beside them the chosen space's rooms as a tree whose subspaces
//! fold. Accounts and spaces are their avatars. `navigator_view.rs` draws
//! it.
//!
//! Every entry is a room seen through the browsed account and is opened
//! through it (D11). Entries are named by interned keys, never by room ID.
//!
//! Which rows the tree has, and in which order (D175), is the core's
//! `ordered_rows` (RT-1 to RT-7, RO-1 to RO-6), over the tab's entries, the account's rooms, the spaces' direct children and
//! the folds kept here for each account. The text in the filter field
//! lists, in place of the tree, the rooms it matches in the order of
//! `matching::best` (D551). What shows the focused panel's
//! room is `reveal_tab`'s and `opened_for`'s answer (RT-8 to RT-10), and
//! whether an account has a panel on screen is `presence`'s (RT-11). The row
//! the selection stays on when the rows change is `kept_row`'s (D824, NV-9),
//! and whether the navigator goes to the open room by itself `follow`'s
//! (D453, NV-10 to NV-13).

use std::collections::{HashMap, HashSet};

use gpui::{
    App, AppContext as _, Context, Entity, Focusable as _, Role, ScrollStrategy, Subscription,
    Window,
};
use gpui_base::VirtualListScrollHandle;
use gpui_base::input::{InputAccessibility, InputEvent, InputState};
use kyubi_core::layout::{Drawn, NodeView, OpenKind, PanelId};
use kyubi_core::levels::total_marks;
use kyubi_core::levels::{SpaceItself, SpaceRow, space_row};
use kyubi_core::navigator::{self as nav_rules, Before, Entry, Follow, Step};
use kyubi_core::room_list::{self, RoomFacts, SpaceList};
use kyubi_core::room_order::{NamedRoom, RoomOrder, ordered_rows};
use kyubi_core::room_tree::{self, TreeRoom};
use kyubi_core::thread_rules::RoomBadge;
use kyubi_matrix::account::actor::{Command, Tab};
use kyubi_matrix::account::rows::{RoomEntry, RoomKey};
use kyubi_settings::groups::RoomRows;

use super::{PanelKind, SettingsOf, Workspace, labels, move_in, nav_style};
use crate::palette::fold;
use crate::views::ViewKind;

/// One row of the room tree.
#[derive(Clone)]
pub(super) struct NavRow {
    /// The room or space.
    pub(super) room: RoomKey,
    /// Its display name.
    pub(super) name: String,
    /// How many subspaces it stands under.
    pub(super) depth: usize,
    /// Whether it is a space.
    pub(super) space: bool,
    /// Whether it is an unfolded space.
    pub(super) open: bool,
    /// The subspace it stands under, if any: a room in several subspaces
    /// has a row under each (D38).
    pub(super) parent: Option<RoomKey>,
}

/// The rooms of an account that show a mark, for the totals of its spaces.
#[derive(Default)]
pub(super) struct MarkedRooms {
    /// Each of them by its key, with its marks.
    badges: HashMap<u64, RoomBadge>,
    /// They and the account's spaces, in the order of its list.
    rooms: Vec<TreeRoom>,
}

/// An entry of the tree, wherever it stands: its room, and the subspace it
/// is under.
pub(super) type Place = (RoomKey, Option<RoomKey>);

/// An entry of the tree and the number of its row, from 0.
pub(super) type Placed = (Place, usize);

/// The rows as the core reads them.
fn entries(rows: &[NavRow]) -> Vec<Entry> {
    rows.iter()
        .map(|row| entry_of((row.room, row.parent)))
        .collect()
}

fn entry_of((room, parent): Place) -> Entry {
    Entry {
        room: room.0,
        under: parent.map(|space| space.0),
    }
}

/// A room of an account, as the core reads it.
fn open_room((account, room): (usize, RoomKey)) -> nav_rules::OpenRoom {
    nav_rules::OpenRoom {
        account: account as u64,
        room: room.0,
    }
}

/// How a room of the navigator is opened (D99).
#[derive(Clone, Copy)]
pub(super) enum OpenRoom {
    /// As a preview, with focus left where it is (`navigator::Preview`).
    Peek,
    /// As a preview that takes focus (`navigator::Open`).
    Read,
    /// As a preview whose composer takes focus (`navigator::Write`, D200).
    Write,
    /// In a kept tab whose composer takes focus: a double click (D205).
    WriteTab,
    /// In a tab that is kept, where this open lands.
    Keep(OpenKind),
}

/// The tree's scroll position, at the top to begin with.
pub(super) struct TreeScroll(pub(super) VirtualListScrollHandle);

impl Default for TreeScroll {
    fn default() -> Self {
        Self(VirtualListScrollHandle::new())
    }
}

impl TreeScroll {
    /// Brings the row at `at` into sight.
    pub(super) fn show(&self, at: usize) {
        self.0.scroll_to_item(at, ScrollStrategy::Nearest);
    }
}

/// What the navigator keeps beside what it browses.
#[derive(Default)]
pub(super) struct NavUi {
    /// The spaces the user folded, by account. A save keeps them by room
    /// ID, and a restore folds them again once the account answers that it
    /// still has them (D118, `session.rs`).
    folded: HashMap<usize, Vec<u64>>,
    /// The filter field, once a navigator was drawn.
    pub(super) filter: Option<Filter>,
    /// The tree's scroll position.
    pub(super) scroll: TreeScroll,
    /// The room `navigator::RevealFocused` selects once the browsed tab's
    /// rooms are here.
    reveal: Option<RoomKey>,
    /// The dialog that creates or joins, while it is open.
    pub(super) create: Option<super::create_join::CreateJoin>,
    /// How many such dialogs the window has opened.
    pub(super) dialogs: u64,
    /// What a dialog created or joined, until the navigator shows it.
    pub(super) arriving: Option<super::create_join::Arriving>,
    /// The entry that was selected when the rows went away, as they do for
    /// a moment when the account's list starts again, and its row then.
    held: Option<Placed>,
    /// Whether the entry the user chose left the list, and the selection
    /// went to another room (D824).
    pub(super) strayed: bool,
    /// The room the navigator was last taken to because it was open (D453).
    shown: Option<nav_rules::OpenRoom>,
    /// The panel that had the focus when this was last asked (D1321).
    looked_from: Option<PanelId>,
    /// The rows the last frame drew.
    pub(super) drawn: std::ops::Range<usize>,
    /// The ticked rooms and spaces (`nav_ticks.rs`).
    pub(super) ticks: super::nav_ticks::NavTicks,
    /// The card of the selected room's latest message, while it is open.
    pub(super) latest_card: Option<super::latest_tip::LatestCard>,
    /// Whether the dialog closed under the keys, which go back to the
    /// navigator with the next frame.
    pub(super) refocus: bool,
}

impl NavUi {
    /// The spaces folded in account `account`'s tree.
    pub(super) fn folds(&self, account: usize) -> &[u64] {
        self.folded.get(&account).map_or(&[], Vec::as_slice)
    }

    /// Folds `spaces` of account `account` as well, as a restore found
    /// them (D118).
    pub(super) fn fold_too(&mut self, account: usize, spaces: &[RoomKey]) {
        if spaces.is_empty() {
            return;
        }
        let folds = self.folded.entry(account).or_default();
        for space in spaces {
            if !folds.contains(&space.0) {
                folds.push(space.0);
            }
        }
    }
}

/// The navigator's filter field.
pub(super) struct Filter {
    pub(super) input: Entity<InputState>,
    /// Its text, folded as names are (EX-3).
    pub(super) query: Vec<u32>,
    _changes: Subscription,
}

/// What a tab is called in an action, an ID and a snapshot: `outside`,
/// `direct`, or a space's interned key.
pub(super) fn tab_key(tab: Tab) -> String {
    match tab {
        Tab::Outside => "outside".to_owned(),
        Tab::Direct => "direct".to_owned(),
        Tab::Space(space) => space.0.to_string(),
    }
}

/// The title of a pinned tab, which no space's name is.
pub(super) fn pinned_title(tab: Tab) -> Option<&'static str> {
    match tab {
        Tab::Outside => Some("Rooms outside spaces"),
        Tab::Direct => Some("Direct messages"),
        Tab::Space(_) => None,
    }
}

/// A room of the account's list as the core's `tab_lists` reads it.
fn listed_facts(entry: &RoomEntry) -> RoomFacts {
    room_list::room_facts(entry.room.0, entry.membership, entry.space, entry.direct)
}

/// A room of the account's list with the name the order compares, which it
/// reads only when it sorts by name.
fn named_room(entry: &RoomEntry, by_name: bool) -> NamedRoom {
    NamedRoom {
        room: entry.room.0,
        space: entry.space,
        name: if by_name {
            fold(&entry.name)
        } else {
            Vec::new()
        },
    }
}

impl Workspace {
    /// The navigator's space tabs for the browsed account, as the core's
    /// `nav_tabs` lists them (RL-10): the pinned tabs of rooms outside any
    /// space and of direct chats (D176), then each space of the rail, in the
    /// user's order (D940). The strip holds while the spaces are being
    /// replaced (RL-20).
    pub(super) fn nav_tabs(&self) -> Vec<Tab> {
        let spaces: Vec<u64> = self
            .accounts
            .get(self.nav.account)
            .map_or_else(Vec::new, |m| m.strip.iter().map(|s| s.space.0).collect());
        room_list::nav_tabs(&spaces)
            .into_iter()
            .map(Tab::from)
            .collect()
    }

    /// The rows the navigator shows, top to bottom: the tree, or what the
    /// filter lists. None until the actor's list belongs to the chosen tab,
    /// so a room of the previous tab is never listed, or opened, under the
    /// new one.
    pub(super) fn nav_rows(&self) -> Vec<NavRow> {
        let account = self.nav.account;
        let Some(model) = self
            .accounts
            .get(account)
            .filter(|m| m.tab_rooms_for == Some(self.nav.tab))
        else {
            return Vec::new();
        };
        let query = self
            .navigator
            .filter
            .as_ref()
            .map_or(&[][..], |f| f.query.as_slice());
        // A filter looks inside folded subspaces too.
        let folded = match self.navigator.folded.get(&account) {
            Some(folded) if query.is_empty() => folded.as_slice(),
            _ => &[],
        };
        let root = match self.nav.tab {
            Tab::Outside | Tab::Direct => None,
            Tab::Space(space) => Some(space.0),
        };
        // The filter ranks the rows itself, over the recent order (D175).
        let order = if query.is_empty() {
            nav_style::room_order(self.nav_style().sort)
        } else {
            RoomOrder::Recent
        };
        let by_name = order == RoomOrder::Name;
        let named = |entries: &eyeball_im::Vector<RoomEntry>| -> Vec<NamedRoom> {
            entries.iter().map(|e| named_room(e, by_name)).collect()
        };
        let mut top = named(&model.tab_rooms);
        let rooms = named(&model.rooms);
        // A space the user took off the rail is an entry of the tab of rooms
        // outside spaces (D940), where the account's list has it.
        if self.nav.tab == Tab::Outside && !model.outside_spaces.is_empty() {
            let places: HashMap<u64, usize> = rooms.iter().map(|r| r.room).zip(0..).collect();
            let listed = model.rooms.iter();
            let outside = listed.filter(|e| model.outside_spaces.contains(&e.room));
            top.extend(outside.map(|e| named_room(e, by_name)));
            top.sort_by_key(|r| places.get(&r.room).copied().unwrap_or(usize::MAX));
        }
        // The tab's own entries last, so their names are the ones kept.
        let names: HashMap<u64, &str> = model
            .rooms
            .iter()
            .chain(model.tab_rooms.iter())
            .map(|e| (e.room.0, e.name.as_str()))
            .collect();
        let rows: Vec<NavRow> =
            ordered_rows(order, root, &top, &rooms, &model.space_children, folded)
                .into_iter()
                .map(|row| NavRow {
                    room: RoomKey(row.room),
                    name: names
                        .get(&row.room)
                        .map_or_else(String::new, |n| (*n).to_owned()),
                    depth: row.depth,
                    space: row.space,
                    open: row.open,
                    parent: row.parent.map(RoomKey),
                })
                .collect();
        if query.is_empty() {
            return rows;
        }
        // The filter lists a room once, wherever it stands.
        let mut listed = HashSet::new();
        let rooms: Vec<NavRow> = rows
            .into_iter()
            .filter(|r| !r.space && listed.insert(r.room))
            .collect();
        let names: Vec<Vec<u32>> = rooms.iter().map(|r| fold(&r.name)).collect();
        crate::matching::best(query, &names)
            .into_iter()
            .filter_map(|at| rooms.get(at).cloned())
            .map(|row| NavRow {
                depth: 0,
                parent: None,
                ..row
            })
            .collect()
    }

    /// The rooms of [`Self::nav_rows`], each with its name.
    pub(super) fn nav_rooms(&self) -> Vec<(RoomKey, String)> {
        self.nav_rows()
            .into_iter()
            .map(|row| (row.room, row.name))
            .collect()
    }

    /// The selected row.
    pub(super) fn nav_selected(&self) -> Option<NavRow> {
        self.nav_rows().into_iter().nth(self.nav.selection)
    }

    /// The selected entry and its row, or those from before the rows went
    /// away.
    pub(super) fn nav_place(&self) -> Option<Placed> {
        self.nav_selected()
            .map(|row| ((row.room, row.parent), self.nav.selection))
            .or(self.navigator.held)
    }

    /// Keeps the selection on the entry it was on, `was`, after the rows
    /// changed: where that is now is the core's answer (D824, NV-9). While
    /// there are no rows, the entry is remembered. Where its room has left
    /// the list, that is noted, so that an answer to an invitation is not
    /// sent to the room that took its place (`membership.rs`).
    pub(super) fn keep_selected(&mut self, was: Option<Placed>) {
        let Some((place, at)) = was else {
            return;
        };
        let rows = entries(&self.nav_rows());
        let Some(now) = nav_rules::kept_row(&rows, entry_of(place), at) else {
            self.navigator.held = was;
            return;
        };
        self.navigator.held = None;
        self.nav.selection = now;
        if rows.get(now).is_some_and(|row| row.room != place.0.0) {
            self.navigator.strayed = true;
        }
    }

    /// Selects the place at `at`, as the user or a change of tab does.
    pub(super) fn set_nav_selection(&mut self, at: usize) {
        self.moved_past_ticks(self.nav.selection, at);
        self.stand_on(at);
    }

    /// Selects the place at `at`, whatever that means for the ticks.
    fn stand_on(&mut self, at: usize) {
        self.nav.selection = at;
        self.navigator.reveal = None;
        self.navigator.held = None;
        self.navigator.strayed = false;
    }

    /// The browsed account's entry of a room the navigator lists.
    pub(super) fn nav_entry(&self, room: RoomKey) -> Option<&RoomEntry> {
        let model = self.accounts.get(self.nav.account)?;
        model
            .tab_rooms
            .iter()
            .chain(model.rooms.iter())
            .find(|e| e.room == room)
    }

    /// Makes the filter field when a navigator is first drawn.
    pub(super) fn reconcile_navigator(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if std::mem::take(&mut self.navigator.refocus)
            && self.panel_kind(self.layout.focused_panel()) == PanelKind::View(ViewKind::Navigator)
        {
            self.sync_focus(window, cx);
        }
        self.settle_nav_ticks();
        self.settle_latest_card();
        if self.navigator.filter.is_some() {
            return;
        }
        let navigator = self
            .layout
            .panels()
            .into_iter()
            .find(|p| self.panel_kind(*p) == PanelKind::View(ViewKind::Navigator));
        let Some(panel) = navigator else {
            return;
        };
        let id = format!("kyubi.panel.navigator.{}.filter", panel.raw());
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("Filter rooms");
            state.set_accessibility(
                InputAccessibility::new(Some(Role::SearchInput))
                    .with_label(Some("Filter the rooms of this space".into()))
                    .with_placeholder(Some("Filter rooms".into()))
                    .with_accessibility_id(Some(id.into())),
            );
            state
        });
        let changes = cx.subscribe_in(&input, window, |this, input, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                let query = fold(&input.read(cx).value());
                if let Some(filter) = this.navigator.filter.as_mut() {
                    filter.query = query;
                }
                this.select_nav_row(0, cx);
            }
        });
        self.navigator.filter = Some(Filter {
            input,
            query: Vec::new(),
            _changes: changes,
        });
    }

    /// The text in the filter field, for the snapshot.
    pub(super) fn nav_filter(&self, cx: &App) -> String {
        self.navigator
            .filter
            .as_ref()
            .map_or_else(String::new, |f| f.input.read(cx).value().to_string())
    }

    /// `navigator::FocusFilter`: puts focus in the filter field, when the
    /// navigator has focus. The action runs from anywhere (the palette,
    /// `kyubi-ctl do`), and the field is drawn only with its navigator, so
    /// from another panel it would take the keys into a field no frame
    /// draws (B72); `log::FocusFilter` waits for its log the same way. An
    /// open create-or-join form stands where the field is: it keeps what
    /// was typed in it, and gets the keys instead (B156).
    pub(super) fn focus_nav_filter(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let focused = self.layout.focused_panel();
        if self.panel_kind(focused) != PanelKind::View(ViewKind::Navigator) {
            return;
        }
        if self.creating() {
            self.sync_focus(window, cx);
        } else if let Some(filter) = &self.navigator.filter {
            let handle = filter.input.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        }
    }

    /// `navigator::ClearFilter` and `LeaveFilter`: goes back from the
    /// filter field to the tree, clearing the filter first or keeping it.
    pub(super) fn leave_nav_filter(
        &mut self,
        clear: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if clear {
            self.clear_nav_filter(window, cx);
        }
        self.sync_focus(window, cx);
        cx.notify();
    }

    pub(super) fn clear_nav_filter(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(filter) = self.navigator.filter.as_mut() else {
            return;
        };
        if filter.query.is_empty() {
            return;
        }
        filter.query.clear();
        let input = filter.input.clone();
        input.update(cx, |state, cx| state.set_value("", window, cx));
        self.select_nav_row(0, cx);
    }

    /// Selects the row at `at` and scrolls to it.
    pub(super) fn select_nav_row(&mut self, at: usize, cx: &mut Context<'_, Self>) {
        self.set_nav_selection(at);
        self.navigator.scroll.show(at);
        self.data_revision += 1;
        cx.notify();
    }

    /// Selects the row at `at` and scrolls to it, as a tick there does.
    pub(super) fn stand_on_row(&mut self, at: usize) {
        self.stand_on(at);
        self.navigator.scroll.show(at);
    }

    /// Asks the browsed account's actor for a tab's rooms, and shows them
    /// from the first. The tab browsed is saved with the window (D118).
    pub(super) fn browse_tab(&mut self, tab: Tab, cx: &mut Context<'_, Self>) {
        if let Some(model) = self.accounts.get(self.nav.account) {
            let _sent = model.handle.command(Command::BrowseTab { tab });
        }
        self.nav.tab = tab;
        self.drop_create_join();
        self.select_nav_row(0, cx);
        self.open_state_changed(cx);
    }

    /// Moves the room tree's selection by one entry, where the core says
    /// (NV-2). An empty tree keeps the first place, so the first room is
    /// selected once rooms arrive.
    pub(super) fn move_room_selection(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        let count = self.nav_rows().len();
        let to = move_in(Some(self.nav.selection), count, step).unwrap_or(0);
        self.select_nav_row(to, cx);
    }

    /// `navigator::Open` and its variants: opens the selected room's
    /// timeline through the browsed account, by the core's rules for where
    /// an open lands, and asks that account's actor, and no other, to
    /// stream it (D11, D38). A space folds or unfolds, unless the open names
    /// a place for its messages (D454). Every open but `navigator::Preview` goes to the room, and
    /// one from the filter field clears it.
    pub(super) fn open_selected_room(
        &mut self,
        how: OpenRoom,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(row) = self.nav_selected() else {
            self.status = Some("Refused: select a room first".into());
            cx.notify();
            return;
        };
        // An open that names its place is no fold (D454).
        if row.space && !matches!(how, OpenRoom::Keep(_)) {
            self.set_fold(row.room, row.open, cx);
            return;
        }
        self.open_listed(row.room, how, window, cx);
    }

    /// `navigator::OpenMessages`: opens the messages in the selected space
    /// itself, or, with `shown`, in the space whose tab is shown, as a click
    /// on a room opens the room (D454).
    pub(super) fn open_space_messages(
        &mut self,
        shown: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let space = match self.nav.tab {
            Tab::Space(space) if shown => Some(space),
            _ if shown => None,
            _ => self.nav_selected().filter(|r| r.space).map(|r| r.room),
        };
        let Some(space) = space else {
            let why = if shown {
                "Refused: choose a space in the navigator"
            } else {
                "Refused: the selected entry is no space"
            };
            self.status = Some(why.into());
            cx.notify();
            return;
        };
        self.open_listed(space, OpenRoom::Write, window, cx);
    }

    /// Opens `room` of the browsed account as `how` says.
    fn open_listed(
        &mut self,
        room: RoomKey,
        how: OpenRoom,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match how {
            OpenRoom::Peek => self.preview_room(self.nav.account, room, false, window, cx),
            OpenRoom::Read | OpenRoom::Write => {
                self.preview_room(self.nav.account, room, true, window, cx);
            }
            OpenRoom::WriteTab => {
                self.open_room(self.nav.account, room, OpenKind::Target, window, cx);
            }
            OpenRoom::Keep(kind) => self.open_room(self.nav.account, room, kind, window, cx),
        }
        if !matches!(how, OpenRoom::Peek) {
            self.clear_nav_filter(window, cx);
        }
        // An open the core refused left another panel focused.
        let there = Some((self.nav.account, room));
        if matches!(how, OpenRoom::Write | OpenRoom::WriteTab)
            && self.panel_room(self.layout.focused_panel()) == there
        {
            self.focus_composer(window, cx);
        }
    }

    /// A press on the entry that `entry` names: selects it and opens its
    /// room as `how` says, or folds or unfolds its space. An entry that the
    /// navigator no longer lists opens nothing: the selection would be
    /// another room, which the press did not choose, and what is typed next
    /// would go there.
    pub(super) fn press_entry(
        &mut self,
        entry: &crate::accounts::navigator::Select,
        how: OpenRoom,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.select_entry(entry.entry, entry.under, cx) {
            self.open_selected_room(how, window, cx);
        }
    }

    /// A press on a panel of *On screen*: focuses the panel numbered `raw`,
    /// and a room's composer, so that the room is ready to type in (D205).
    pub(super) fn press_shown(
        &mut self,
        raw: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.activate_panel(raw, window, cx);
        let focused = self.layout.focused_panel();
        if focused.raw() == raw && matches!(self.panel_kind(focused), PanelKind::Timeline(..)) {
            self.focus_composer(window, cx);
        }
    }

    /// `navigator::ToggleFold`: folds or unfolds the selected space.
    pub(super) fn toggle_fold(&mut self, cx: &mut Context<'_, Self>) {
        let Some(row) = self.nav_selected().filter(|r| r.space) else {
            self.status = Some("Refused: the selected entry is no space".into());
            cx.notify();
            return;
        };
        self.set_fold(row.room, row.open, cx);
    }

    /// Folds `space`, or unfolds it. The folds are saved with the window
    /// (D118).
    pub(super) fn set_fold(&mut self, space: RoomKey, folded: bool, cx: &mut Context<'_, Self>) {
        let selected = self.nav_place();
        let folds = self.navigator.folded.entry(self.nav.account).or_default();
        folds.retain(|s| *s != space.0);
        if folded {
            folds.push(space.0);
        }
        self.keep_selected(selected);
        self.status = None;
        self.data_revision += 1;
        self.open_state_changed(cx);
        cx.notify();
    }

    /// `navigator::Expand`: unfolds the selected space, or opens the
    /// selected room.
    pub(super) fn expand_entry(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        match self.nav_selected() {
            Some(row) if row.space => self.set_fold(row.room, false, cx),
            _ => self.open_selected_room(OpenRoom::Read, window, cx),
        }
    }

    /// `navigator::Collapse`: folds the selected space, or selects the
    /// space the selected entry is under: the nearest row above it that is
    /// less deep.
    pub(super) fn collapse_entry(&mut self, cx: &mut Context<'_, Self>) {
        let rows = self.nav_rows();
        let Some(row) = rows.get(self.nav.selection) else {
            return;
        };
        if row.open {
            self.set_fold(row.room, true, cx);
            return;
        }
        let above = rows
            .iter()
            .take(self.nav.selection)
            .rposition(|r| r.depth < row.depth);
        if let Some(above) = above {
            self.select_nav_row(above, cx);
        }
    }

    /// `navigator::RevealFocused`: shows the room in view
    /// ([`Self::room_in_view`]) in the navigator. The tab and the folds are
    /// the core's (RT-8 to RT-10). Focus stays where it is.
    pub(super) fn reveal_focused(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((account, room)) = self.room_in_view() else {
            self.status = Some("Refused: open a room first".into());
            cx.notify();
            return;
        };
        self.clear_nav_filter(window, cx);
        self.drop_create_join();
        self.show_in_navigator(account, room, cx);
    }

    /// Browses the tab that lists `account`'s `room`, unfolds what it
    /// stands under, and selects it once the tab's rooms are here.
    pub(super) fn show_in_navigator(
        &mut self,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) {
        if self.nav.account != account {
            self.browse_account(account, cx);
        }
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let tabs: Vec<u64> = model.strip.iter().map(|s| s.space.0).collect();
        let on_direct_tab = model
            .rooms
            .iter()
            .find(|e| e.room == room)
            .is_some_and(|e| room_list::tab_lists(room_list::Tab::Direct, listed_facts(e), &[]));
        let tab = Tab::from(room_tree::reveal_tab(
            self.nav.tab.into(),
            &tabs,
            room.0,
            &model.space_children,
            on_direct_tab,
        ));
        let folded = self.navigator.folded.entry(account).or_default();
        *folded = room_tree::opened_for(folded, room.0, &model.space_children);
        self.open_state_changed(cx);
        if self.nav.tab != tab {
            self.browse_tab(tab, cx);
        }
        self.navigator.reveal = Some(room);
        self.status = None;
        self.settle_reveal(cx);
        cx.notify();
    }

    /// Selects the room a reveal waits for, once the tab's rooms are here.
    pub(super) fn settle_reveal(&mut self, cx: &mut Context<'_, Self>) {
        let Some(room) = self.navigator.reveal else {
            return;
        };
        if let Some(at) = self.tree_row_of(room) {
            self.select_nav_row(at, cx);
        }
    }

    /// The row of `room` in the tree, the nearest to the selection where it
    /// has several (NV-8).
    fn tree_row_of(&self, room: RoomKey) -> Option<usize> {
        nav_rules::row_of(&entries(&self.nav_rows()), room.0, self.nav.selection)
    }

    /// Whether the navigator can go to `room` of `account` by itself: it is
    /// on screen, nothing is typed or asked in it, and the account lists the
    /// room and has told its spaces (D453).
    fn can_show(&self, account: usize, room: RoomKey) -> bool {
        let drawn = self.layout.panels().into_iter().any(|p| {
            self.panel_kind(p) == PanelKind::View(ViewKind::Navigator) && self.on_screen(p)
        });
        let typing = self
            .navigator
            .filter
            .as_ref()
            .is_some_and(|f| !f.query.is_empty());
        let asked = self.creating() || self.navigator.arriving.is_some();
        let listed = self.accounts.get(account).is_some_and(|m| {
            !m.removed
                && m.told.spaces
                && m.told.children
                && m.rooms.iter().any(|entry| entry.room == room)
        });
        drawn && !typing && !asked && listed
    }

    /// How the open room stands in the tree, for [`Self::follow_open_room`]
    /// after a batch of account `index` was applied. `None` where the batch
    /// cannot move it.
    pub(super) fn open_row_before(&self, index: usize) -> Option<Before> {
        let shown = self.navigator.shown?;
        if index != self.nav.account {
            return None;
        }
        let ((room, _), at) = self.nav_place()?;
        Some(Before {
            selected: open_room((index, room)) == shown,
            in_sight: self.navigator.drawn.contains(&at),
        })
    }

    /// Shows the open room in the navigator when the setting asks for it and
    /// another room was opened or the focus came back to it, or keeps it in
    /// sight after the list changed: what to do is the core's answer (D453,
    /// D1321, NV-10 to NV-14). Focus and what the status bar says stay as
    /// they are.
    pub(super) fn follow_open_room(&mut self, before: Option<Before>, cx: &mut Context<'_, Self>) {
        let on = self.nav_style().follow_open_room;
        let shown = self.navigator.shown;
        let focused = self.layout.focused_panel();
        let came_from = self.navigator.looked_from.replace(focused);
        if !on && shown.is_none() {
            return;
        }
        // From the navigator the open room is the one last looked at. Another
        // view without a room has none: the room beside it is not what the
        // user went to.
        let browsing = self.panel_kind(focused) == PanelKind::View(ViewKind::Navigator);
        let in_view = if browsing {
            self.room_in_view()
        } else {
            self.panel_room(focused)
        };
        let again = nav_rules::came_back(browsing, came_from.map(|p| p.raw()), focused.raw());
        let open = in_view.map(open_room);
        let held = shown.is_some()
            && self
                .layout
                .panels()
                .into_iter()
                .any(|p| self.panel_room(p).map(open_room) == shown);
        let free = in_view.is_some_and(|(account, room)| self.can_show(account, room));
        // The rows are read only where the answer can turn on them (NV-12).
        let row = in_view
            .filter(|(account, _)| {
                *account == self.nav.account && (open != shown || again || before.is_some())
            })
            .and_then(|(_, room)| self.tree_row_of(room));
        let (step, shown) = nav_rules::follow(on, free, shown, held, open, again, row, before);
        self.navigator.shown = shown;
        match (step, in_view) {
            (Follow::Select(at), _) => self.select_nav_row(at, cx),
            (Follow::Browse, Some((account, room))) => {
                // A browsing of the last run that still waits for its space
                // would leave the room again.
                self.forget_browsing();
                let said = self.status.clone();
                self.show_in_navigator(account, room, cx);
                self.status = said;
            }
            (Follow::Browse, None) | (Follow::Stay, _) => {}
        }
    }

    /// Whether the rooms of the browsed tab are here: until they are,
    /// [`Self::nav_rows`] has none.
    pub(super) fn nav_rows_here(&self) -> bool {
        self.accounts
            .get(self.nav.account)
            .is_some_and(|m| m.tab_rooms_for == Some(self.nav.tab))
    }

    /// `navigator::ShowNthTab`: shows the space tab at place `nth`, from 1,
    /// of the strip the core's `nav_tabs` lists (RL-10), in the account the
    /// navigator browses, whichever account the focused panel is of (Q344).
    pub(super) fn show_nth_tab(&mut self, nth: usize, cx: &mut Context<'_, Self>) {
        let tab = nth
            .checked_sub(1)
            .and_then(|at| self.nav_tabs().get(at).copied());
        let Some(tab) = tab else {
            self.status = Some("Refused: the navigator has no space tab at that place".into());
            cx.notify();
            return;
        };
        self.status = None;
        if tab != self.nav.tab {
            self.browse_tab(tab, cx);
        }
        cx.notify();
    }

    /// `navigator::OpenNthRoom`: opens the room at place `nth`, from 1, of
    /// the rooms the navigator draws, as its preview, and focuses it (D99),
    /// as `navigator::Open` opens the selected one. Which row that is,
    /// subspace rows not counted, is the core's `nth_room`, among the rows
    /// the navigator lists now, whichever account the focused panel is of
    /// (Q344). It is refused with no navigator open, and while the browsed
    /// tab's rooms are not here yet: it does not wait for them, so that
    /// nothing opens or takes focus after the user has moved on.
    pub(super) fn open_nth_room(
        &mut self,
        nth: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.nav_lists_rooms(cx) {
            return;
        }
        let spaces: Vec<bool> = self.nav_rows().iter().map(|row| row.space).collect();
        let Some(at) = kyubi_core::navigator::nth_room(&spaces, nth) else {
            self.status = Some("Refused: the navigator shows no room at that place".into());
            cx.notify();
            return;
        };
        self.select_nav_row(at, cx);
        self.open_selected_room(OpenRoom::Read, window, cx);
    }

    /// Whether an open navigator lists the browsed tab's rooms, which the
    /// chords that open one count. Says in the status line why not.
    fn nav_lists_rooms(&mut self, cx: &mut Context<'_, Self>) -> bool {
        let refused = if self.layout.find(ViewKind::Navigator.key()).is_none() {
            "Refused: open the navigator first"
        } else if !self.nav_rows_here() {
            "Refused: the navigator's rooms are not here yet"
        } else {
            return true;
        };
        self.status = Some(refused.into());
        cx.notify();
        false
    }

    /// `navigator::OpenNextRoom` and `OpenPrevRoom`: opens the room after or
    /// before the one in view, among the rooms the navigator draws, as
    /// [`Self::open_nth_room`] opens one, and is refused where that is
    /// (D860). Where the move ends is the core's (NV-2, NV-5): it stops at
    /// the ends, and starts from the end it comes from when the navigator
    /// does not list the room in view. A room drawn under several subspaces
    /// is left from the selected row.
    pub(super) fn open_room_beside(
        &mut self,
        step: Step,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.nav_lists_rooms(cx) {
            return;
        }
        let rooms: Vec<(usize, RoomKey)> = self
            .nav_rows()
            .iter()
            .enumerate()
            .filter(|(_, row)| !row.space)
            .map(|(at, row)| (at, row.room))
            .collect();
        let shown = self
            .room_in_view()
            .filter(|(account, _)| *account == self.nav.account)
            .map(|(_, room)| room);
        let from = shown.and_then(|room| {
            rooms
                .iter()
                .position(|r| *r == (self.nav.selection, room))
                .or_else(|| rooms.iter().position(|r| r.1 == room))
        });
        let to = move_in(from, rooms.len(), step).and_then(|to| rooms.get(to));
        let Some((at, _)) = to.copied() else {
            self.status = Some("Refused: the navigator shows no room".into());
            cx.notify();
            return;
        };
        self.select_nav_row(at, cx);
        self.open_selected_room(OpenRoom::Read, window, cx);
    }

    /// The room of the focused panel, or, when that shows none, of the
    /// group its opens land in (D17): from the navigator, the room last
    /// looked at.
    pub(super) fn room_in_view(&self) -> Option<(usize, RoomKey)> {
        let focused = self.layout.focused_panel();
        self.panel_room(focused)
            .or_else(|| self.panel_room(self.panel_beside(focused)?))
    }

    /// The account and room a panel shows, if it shows one room's.
    pub(super) fn panel_room(&self, panel: PanelId) -> Option<(usize, RoomKey)> {
        match self.panel_kind(panel) {
            // A preview is of a room that no account's list has.
            PanelKind::Event(_, _, focus) if self.focused.preview(focus).is_some() => None,
            PanelKind::Timeline(account, room)
            | PanelKind::Thread(account, room, _)
            | PanelKind::ThreadList(account, room)
            | PanelKind::Event(account, room, _)
            | PanelKind::Members(account, room)
            | PanelKind::Manage(account, room)
            | PanelKind::Settings(SettingsOf::Room(account, room))
            | PanelKind::Search(account, Some(room))
            | PanelKind::RoomInfo(account, room)
            | PanelKind::Source(account, room, _) => Some((account, room)),
            PanelKind::Person(account, person) => Some((account, person.room)),
            PanelKind::View(_)
            | PanelKind::Settings(SettingsOf::Window)
            | PanelKind::SpaceBrowser(_)
            | PanelKind::Verification(_)
            | PanelKind::Several(..)
            | PanelKind::Search(_, None)
            | PanelKind::Kept(_) => None,
        }
    }

    /// Whether a panel is the shown tab of a group drawn in full, at the
    /// window's size in the last frame.
    pub(super) fn on_screen(&self, panel: PanelId) -> bool {
        let Some(group) = self.layout.group_of(panel) else {
            return false;
        };
        let (em, lines) = self.window_units;
        self.layout.draw_state(group, em, lines) == Drawn::Full
            && matches!(
                self.layout.node(group),
                Some(NodeView::TabGroup { panels, active, .. }) if panels.get(active) == Some(&panel)
            )
    }

    /// The open panels that are one account's, each with the account and
    /// whether it is on screen, as the core's `presence` reads them.
    pub(super) fn account_panels(&self) -> Vec<(u64, bool)> {
        self.layout
            .panels()
            .into_iter()
            .filter(|p| !matches!(self.panel_kind(*p), PanelKind::View(_)))
            .filter_map(|p| Some((self.panel_account(p)? as u64, self.on_screen(p))))
            .collect()
    }

    /// The rooms of account `account` that show a mark that sums count, and
    /// its spaces. A room that a timed mute holds for is in no sum (D1240).
    pub(super) fn marked_rooms(&self, account: usize) -> MarkedRooms {
        let mut marked = MarkedRooms::default();
        let Some(model) = self.accounts.get(account) else {
            return marked;
        };
        for entry in &model.rooms {
            let badge = labels::entry_marks(model, entry, self.direct_counts);
            let counts = badge.unread && !self.is_hushed(account, entry.room);
            if counts {
                marked.badges.insert(entry.room.0, badge);
            }
            if counts || entry.space {
                marked.rooms.push(TreeRoom {
                    room: entry.room.0,
                    space: entry.space,
                });
            }
        }
        marked
    }

    /// The marks of a tab of the rail.
    pub(super) fn tab_mark(&self, account: usize, marked: &MarkedRooms, tab: Tab) -> RoomBadge {
        match tab {
            Tab::Outside | Tab::Direct => self.pinned_mark(account, marked, tab),
            Tab::Space(space) => self.space_row(account, marked, space, false).badge,
        }
    }

    /// The marks of a pinned tab: those of the rooms it lists together
    /// (D176, D501).
    pub(super) fn pinned_mark(&self, account: usize, marked: &MarkedRooms, tab: Tab) -> RoomBadge {
        let Some(model) = self.accounts.get(account) else {
            return total_marks(&[]);
        };
        let lists: Vec<SpaceList> = model
            .space_children
            .iter()
            .map(|held| SpaceList {
                space: held.space,
                top_level: true,
                rooms: held.children.clone(),
            })
            .collect();
        let tab = tab.into();
        let mut listed: HashMap<u64, RoomBadge> = model
            .rooms
            .iter()
            .filter_map(|e| Some((e, *marked.badges.get(&e.room.0)?)))
            .filter(|(e, _)| room_list::tab_lists(tab, listed_facts(e), &lists))
            .map(|(e, badge)| (e.room.0, badge))
            .collect();
        if tab == room_list::Tab::Outside {
            // And those of the spaces it lists, each as its folded row has
            // them: what is written in the space itself, and what is under it
            // (D940, D454).
            for space in &model.outside_spaces {
                let own = marked.badges.get(&space.0);
                listed.extend(own.map(|badge| (space.0, *badge)));
                listed.extend(self.marks_under(account, marked, *space));
            }
        }
        total_marks(&listed.into_iter().collect::<Vec<_>>())
    }

    /// What the row of `space` shows, `open` or folded, or its tab, which is
    /// as a folded row: the marks of what was written in the space itself,
    /// and with them those of the rooms under it, through all its subspaces,
    /// each once (D501, D454).
    pub(super) fn space_row(
        &self,
        account: usize,
        marked: &MarkedRooms,
        space: RoomKey,
        open: bool,
    ) -> SpaceRow {
        let model = self.accounts.get(account);
        let entry = model.and_then(|m| m.rooms.iter().find(|e| e.room == space));
        let itself = SpaceItself {
            space: space.0,
            badge: model.zip(entry).map_or_else(
                || total_marks(&[]),
                |(m, e)| labels::entry_badge(m, e, self.direct_counts),
            ),
            written: entry
                .and_then(|e| e.latest.as_ref())
                .is_some_and(|latest| latest.kind.written()),
        };
        let previews = self.nav_style().rows == RoomRows::Preview;
        let under = if open {
            Vec::new()
        } else {
            self.marks_under(account, marked, space)
        };
        space_row(itself, &under, open, previews)
    }

    /// The rooms and subspaces under `space` that show a mark, with it.
    fn marks_under(
        &self,
        account: usize,
        marked: &MarkedRooms,
        space: RoomKey,
    ) -> Vec<(u64, RoomBadge)> {
        let children = self
            .accounts
            .get(account)
            .map_or(&[][..], |model| model.space_children.as_slice());
        let Some(own) = children.iter().find(|s| s.space == space.0) else {
            return Vec::new();
        };
        if marked.badges.is_empty() {
            return Vec::new();
        }
        let top: Vec<TreeRoom> = marked
            .rooms
            .iter()
            .filter(|room| own.children.contains(&room.room))
            .copied()
            .collect();
        // Nothing is folded here: what a fold hides counts too.
        let rows = room_tree::tree_rows(Some(space.0), &top, &marked.rooms, children, &[]);
        rows.iter()
            .filter_map(|row| Some((row.room, *marked.badges.get(&row.room)?)))
            .collect()
    }
}
