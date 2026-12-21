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
//! Which rows the tree has is the core's `tree_rows` (RT-1 to RT-7), over
//! the tab's entries, the account's rooms, the spaces' direct children and
//! the folds kept here for each account. The text in the filter field
//! lists, in place of the tree, the rooms it matches in the order of
//! `kyubi_core::keys::rank` (KT-9 to KT-11). What shows the focused panel's
//! room is `reveal_tab`'s and `opened_for`'s answer (RT-8 to RT-10), and
//! whether an account has a panel on screen is `presence`'s (RT-11).

use std::collections::{HashMap, HashSet};

use gpui::{
    App, AppContext as _, Context, Entity, Focusable as _, Role, ScrollStrategy, Subscription,
    UniformListScrollHandle, Window,
};
use gpui_base::input::{InputAccessibility, InputEvent, InputState};
use kyubi_core::layout::{Drawn, NodeView, OpenKind, OpenTarget, PanelId};
use kyubi_core::navigator::Step;
use kyubi_core::room_list;
use kyubi_core::room_tree::{self, TreeRoom};
use kyubi_matrix::account::actor::{Command, Tab};
use kyubi_matrix::account::rows::{RoomEntry, RoomKey};

use super::{PanelKind, Workspace, labels, move_in};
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

/// How a room of the navigator is opened (D99).
#[derive(Clone, Copy)]
pub(super) enum OpenRoom {
    /// As a preview, with focus left where it is (`navigator::Preview`).
    Peek,
    /// As a preview that takes focus (`navigator::Open`).
    Read,
    /// In a tab that is kept, where this open lands.
    Keep(OpenKind),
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
    pub(super) scroll: UniformListScrollHandle,
    /// The room `navigator::RevealFocused` selects once the browsed tab's
    /// rooms are here.
    reveal: Option<RoomKey>,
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

/// The core's name for a tab.
fn core_tab(tab: Tab) -> room_list::Tab {
    match tab {
        Tab::Outside => room_list::Tab::Outside,
        Tab::Space(space) => room_list::Tab::Space(space.0),
    }
}

/// The tab the core names.
fn shell_tab(tab: room_list::Tab) -> Tab {
    match tab {
        room_list::Tab::Outside => Tab::Outside,
        room_list::Tab::Space(space) => Tab::Space(RoomKey(space)),
    }
}

fn tree_room(entry: &RoomEntry) -> TreeRoom {
    TreeRoom {
        room: entry.room.0,
        space: entry.space,
    }
}

impl Workspace {
    /// The navigator's space tabs for the browsed account, as the core's
    /// `nav_tabs` lists them (RL-10): the pinned tab of rooms outside any
    /// space, then each top-level joined space the strip shows, in the
    /// SDK's order (D38). The strip holds while the spaces are being
    /// replaced (RL-20).
    pub(super) fn nav_tabs(&self) -> Vec<Tab> {
        let spaces: Vec<u64> = self
            .accounts
            .get(self.nav.account)
            .map_or_else(Vec::new, |m| m.strip.iter().map(|s| s.space.0).collect());
        room_list::nav_tabs(&spaces)
            .into_iter()
            .map(shell_tab)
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
            Tab::Outside => None,
            Tab::Space(space) => Some(space.0),
        };
        let top: Vec<TreeRoom> = model.tab_rooms.iter().map(tree_room).collect();
        let rooms: Vec<TreeRoom> = model.rooms.iter().map(tree_room).collect();
        // The tab's own entries last, so their names are the ones kept.
        let names: HashMap<u64, &str> = model
            .rooms
            .iter()
            .chain(model.tab_rooms.iter())
            .map(|e| (e.room.0, e.name.as_str()))
            .collect();
        let rows: Vec<NavRow> =
            room_tree::tree_rows(root, &top, &rooms, &model.space_children, folded)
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
        kyubi_core::keys::rank(query, &names)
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
    /// draws (B72); `log::FocusFilter` waits for its log the same way.
    pub(super) fn focus_nav_filter(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let focused = self.layout.focused_panel();
        if self.panel_kind(focused) != PanelKind::View(ViewKind::Navigator) {
            return;
        }
        if let Some(filter) = &self.navigator.filter {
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

    fn clear_nav_filter(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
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
        self.nav.selection = at;
        self.navigator
            .scroll
            .scroll_to_item(at, ScrollStrategy::Nearest);
        self.data_revision += 1;
        cx.notify();
    }

    /// Asks the browsed account's actor for a tab's rooms, and shows them
    /// from the first. The tab browsed is saved with the window (D118).
    pub(super) fn browse_tab(&mut self, tab: Tab, cx: &mut Context<'_, Self>) {
        if let Some(model) = self.accounts.get(self.nav.account) {
            let _sent = model.handle.command(Command::BrowseTab { tab });
        }
        self.nav.tab = tab;
        self.navigator.reveal = None;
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
    /// stream it (D11, D38). A space has no timeline here: it folds or
    /// unfolds. Every open but `navigator::Preview` goes to the room, and
    /// one from the filter field clears it.
    pub(super) fn open_selected_room(
        &mut self,
        how: OpenRoom,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(row) = self.nav_selected() else {
            self.status = Some("Refused: no room selected".into());
            cx.notify();
            return;
        };
        if row.space {
            self.set_fold(row.room, row.open, cx);
            return;
        }
        match how {
            OpenRoom::Peek => self.preview_room(self.nav.account, row.room, false, window, cx),
            OpenRoom::Read => self.preview_room(self.nav.account, row.room, true, window, cx),
            OpenRoom::Keep(kind) => self.open_room(self.nav.account, row.room, kind, window, cx),
        }
        if !matches!(how, OpenRoom::Peek) {
            self.clear_nav_filter(window, cx);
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
        let folds = self.navigator.folded.entry(self.nav.account).or_default();
        folds.retain(|s| *s != space.0);
        if folded {
            folds.push(space.0);
        }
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
            self.status = Some("Refused: no room is open".into());
            cx.notify();
            return;
        };
        self.clear_nav_filter(window, cx);
        if self.nav.account != account {
            self.browse_account(account, cx);
        }
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let tabs: Vec<u64> = model.strip.iter().map(|s| s.space.0).collect();
        let tab = shell_tab(room_tree::reveal_tab(
            core_tab(self.nav.tab),
            &tabs,
            room.0,
            &model.space_children,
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
        if let Some(at) = self.nav_rows().iter().position(|r| r.room == room) {
            self.navigator.reveal = None;
            self.select_nav_row(at, cx);
        }
    }

    /// Whether the rooms of the browsed tab are here: until they are,
    /// [`Self::nav_rows`] has none.
    fn nav_rows_here(&self) -> bool {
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
        if self.layout.find(ViewKind::Navigator.key()).is_none() {
            self.status = Some("Refused: no navigator is open".into());
            cx.notify();
            return;
        }
        if !self.nav_rows_here() {
            self.status = Some("Refused: the navigator's rooms are not here yet".into());
            cx.notify();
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

    /// The room of the focused panel, or, when that shows none, of the
    /// group its opens land in (D17): from the navigator, the room last
    /// looked at.
    pub(super) fn room_in_view(&self) -> Option<(usize, RoomKey)> {
        let focused = self.layout.focused_panel();
        self.panel_room(focused).or_else(|| {
            let (OpenTarget::Group(group) | OpenTarget::RightOf(group)) =
                self.layout.default_target(focused)?;
            match self.layout.node(group)? {
                NodeView::TabGroup { panels, active, .. } => {
                    panels.get(active).and_then(|p| self.panel_room(*p))
                }
                NodeView::Split { .. } => None,
            }
        })
    }

    /// The account and room a panel shows, if it shows one room's.
    pub(super) fn panel_room(&self, panel: PanelId) -> Option<(usize, RoomKey)> {
        match self.panel_kind(panel) {
            PanelKind::Timeline(account, room)
            | PanelKind::Thread(account, room, _)
            | PanelKind::ThreadList(account, room)
            | PanelKind::Event(account, room, _)
            | PanelKind::Members(account, room)
            | PanelKind::Source(account, room, _) => Some((account, room)),
            PanelKind::View(_)
            | PanelKind::Settings(_)
            | PanelKind::SpaceBrowser(_)
            | PanelKind::Verification(_)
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

    /// Whether a room directly in `space` is unread, and whether one of
    /// them mentions the account, by each room's badge.
    pub(super) fn space_mark(&self, account: usize, space: RoomKey) -> (bool, bool) {
        let Some(model) = self.accounts.get(account) else {
            return (false, false);
        };
        let Some(children) = model.space_children.iter().find(|s| s.space == space.0) else {
            return (false, false);
        };
        model
            .rooms
            .iter()
            .filter(|e| children.children.contains(&e.room.0))
            .map(labels::entry_badge)
            .fold((false, false), |(unread, mentions), badge| {
                (unread || badge.unread, mentions || badge.mentions > 0)
            })
    }
}
