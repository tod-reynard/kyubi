// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The search view
//! ([D360, D361](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Search](../../../../docs/ui-and-keyboard.md#search)):
//! a navigation panel that searches the messages one account's device
//! already has, in one room or in every room of the account, and opens a
//! message found.
//!
//! `search::InRoom` (`/` in a timeline, `secondary-f` anywhere) opens it for
//! the room in focus and `search::InAccount` (`secondary-shift-f`) for every
//! room of the account in focus, where the layout core's
//! `open(from, facts, OpenKind::Target)` places it (D8, D17), with the keys
//! in its field. A search opened for a room widens to every room and back
//! with `search::ToggleScope`.
//!
//! The view sends each text typed to the panel's account, and no other
//! (D11), as `SearchCommand::Query`, and draws the results the actor sends
//! back (`account/search.rs`): which messages, in which order, which part
//! of each and what is highlighted are all answers of the core's
//! `message_search`. The selection is held by the result's number, so it
//! stays on its message while more are found.
//!
//! `search::Open` asks the account where the message is and goes there: to
//! its row where the room's timeline has loaded it, or to an event panel
//! with its surroundings where it has not (D68).
//!
//! What is typed is content: it is in no log and no saved layout, and a
//! snapshot redacts it as it does a message's text.

use std::collections::HashMap;

use crate::a11y::Pressable as _;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, Context, Entity, Focusable as _, FontWeight, HighlightStyle,
    InteractiveElement as _, IntoElement as _, ListAlignment, ListOffset, ListState,
    ParentElement as _, Pixels, Role, SharedString, StatefulInteractiveElement, Styled as _,
    Subscription, Window, div, list, px,
};
use gpui_base::input::{Input, InputAccessibility, InputEvent, InputState};
use kyubi_core::layout::{
    AcctRef, ContextKey, OpenKind, PanelAccounts, PanelFacts, PanelId, PanelRole,
};
use kyubi_core::navigator::Step;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::focused::FocusTarget;
use kyubi_matrix::account::links::LinkedEvent;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::search::{
    Found, Has, Older, SearchCommand, SearchEvent, SearchResults, SearchScope, locate_reply,
};

use super::badges::Badged as _;
use super::key_tip::Words;
use super::staged::InPlace as _;
use super::whole_time::{self, SENT};
use super::{PanelKind, ViewKind, Workspace, labels, move_in};
use crate::accounts::Reader;
use crate::assets::{Icon, icon};
use crate::scroll::list_scroll_bar;
use crate::snapshot::{FoundSnap, ModelSnap};
use crate::theme::{RADIUS_CONTROL, scaled};

/// The view name in accessibility IDs and saved layouts.
pub(super) const SEARCH_VIEW: &str = "search";

/// The search view's actions (D25).
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument structs hold integers"
    )]

    gpui::actions!(
        search,
        [
            /// Search the messages of the room in focus.
            InRoom,
            /// Search the messages of every room of the account in focus.
            InAccount,
            /// Select the next message found.
            SelectNext,
            /// Select the previous message found.
            SelectPrev,
            /// Select the newest message found.
            SelectFirst,
            /// Select the oldest message shown.
            SelectLast,
            /// Put focus in the search field.
            FocusField,
            /// Clear the search and go to the list.
            ClearField,
            /// Keep the search and go to the messages found.
            LeaveField,
            /// Search every room of the account, or the one room again.
            ToggleScope,
            /// Load older messages of the room and search them too.
            LoadOlder,
        ]
    );

    /// Go to a message found: the one named, or the selected one.
    #[derive(
        Clone, PartialEq, Eq, Debug, Default, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = search)]
    pub struct Open {
        /// The result's number, as in its `.result.<k>` ID.
        #[serde(default)]
        pub result: Option<u64>,
    }

    /// Select a message found by its number. What selecting it through the
    /// accessibility tree does.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = search)]
    pub struct Select {
        /// The result's number.
        pub result: u64,
    }
}

/// How high a result is at most, in design pixels: a line that says who and
/// when, and two lines of the message. A row not drawn yet is taken to be
/// this tall: with a smaller guess, a step to a far row could end above it.
const TALLEST: f32 = 62.;

/// How far past its edges a list of results draws, in pixels.
const OVERDRAW: f32 = 400.;

/// What the field says while it is empty.
const PLACEHOLDER: &str = "Search messages";

/// What an empty search says of the filters.
const HINT: &str = "Every word has to be in the message. from:name finds one person's \
                    messages, and has:image, has:video, has:audio, has:file, has:link, \
                    has:poll and has:sticker what a message has.";

/// What a search of every room says where it found nothing: how to reach the
/// messages it cannot.
const HINT_FURTHER: &str = "For messages that are not on this device yet, open their room and \
search there: that search can load older ones.";

/// One search panel's own state.
struct PanelState {
    /// The account asked.
    account: usize,
    /// The actor's number for the search ([`SearchUi::last`]); 0 before the
    /// first starts.
    search: u64,
    /// Whether it searches every room, though it was opened for one.
    wide: bool,
    input: Entity<InputState>,
    _changes: Subscription,
    /// The number of the last query sent.
    asked: u64,
    /// What the actor sent last.
    results: Option<Box<SearchResults>>,
    /// The selected result.
    selected: Option<u64>,
    list: ListState,
}

impl PanelState {
    fn hits(&self) -> &[Found] {
        self.results.as_ref().map_or(&[], |r| r.hits.as_slice())
    }

    /// Shows `results`, each row taken to be `about` tall until it is drawn.
    /// The list stays on the message at its top while the words asked for are
    /// the same, and starts at the newest for other words.
    fn take(&mut self, results: Box<SearchResults>, about: Pixels) {
        let top = self.list.logical_scroll_top();
        let same = self
            .results
            .as_ref()
            .is_some_and(|r| r.asked == results.asked);
        let at = self
            .hits()
            .get(top.item_ix)
            .filter(|_| same && (top.item_ix, top.offset_in_item) != (0, px(0.)))
            .and_then(|first| results.hits.iter().position(|f| f.hit == first.hit));
        self.list
            .reset_with_uniform_height(results.hits.len(), about);
        if let Some(item_ix) = at {
            self.list.scroll_to(ListOffset { item_ix, ..top });
        }
        self.results = Some(results);
    }

    /// Whether the results shown are not yet those of what is typed.
    fn searching(&self) -> bool {
        self.results
            .as_ref()
            .is_none_or(|r| r.running || r.asked != self.asked)
    }
}

/// The workspace's search views.
#[derive(Default)]
pub(super) struct SearchUi {
    /// The interned contexts: context key to (account, room), without a
    /// room for a search of the whole account.
    contexts: HashMap<u64, (usize, Option<RoomKey>)>,
    /// Each search panel's state, by `PanelId`.
    panels: HashMap<u64, PanelState>,
    /// The number of the last search started. A search never has the number
    /// of another, of any account: a loaded layout gives its panels numbers
    /// that closed ones had, and results of an ended search can still be on
    /// their way.
    last: u64,
}

impl SearchUi {
    /// Has every list measure its rows again, as
    /// `TimelineLists::remeasure` does (D170).
    pub(super) fn remeasure(&self) {
        for state in self.panels.values() {
            state.list.remeasure();
        }
    }

    /// What a context key names, if it is a search view's.
    pub(super) fn kind(&self, context: u64) -> Option<PanelKind> {
        self.contexts
            .get(&context)
            .map(|(account, room)| PanelKind::Search(*account, *room))
    }

    /// The actor's number for panel `p`'s search; 0 without one.
    #[cfg(test)]
    pub(super) fn number_of(&self, p: u64) -> u64 {
        self.panels.get(&p).map_or(0, |s| s.search)
    }

    /// The list of panel `p`'s results.
    #[cfg(test)]
    pub(super) fn list_of(&self, p: u64) -> Option<ListState> {
        self.panels.get(&p).map(|s| s.list.clone())
    }

    #[cfg(test)]
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![("SearchUi.panels", self.panels.keys().copied().collect())]
    }
}

/// `count` of something, in words.
fn counted(count: usize, one: &str, many: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {many}")
    }
}

/// How far a search reaches: what it looked through, and what it could not
/// read.
fn reach(results: &SearchResults) -> String {
    let looked = counted(results.looked, "message", "messages");
    let back = results
        .oldest
        .and_then(labels::moment)
        .and_then(|at| at.split_once(' ').map(|(day, _)| day.to_owned()))
        .map_or_else(String::new, |day| format!(", back to {day}"));
    let unread = if results.unreadable == 0 {
        String::new()
    } else {
        format!("; {} could not be decrypted", results.unreadable)
    };
    format!("the {looked} on this device{back}{unread}")
}

/// What a search says of itself. `typed` is whether anything is.
fn status_text(state: &PanelState, typed: bool, whole_account: bool) -> String {
    let Some(results) = &state.results else {
        return if whole_account && !typed {
            "Searches the messages on this device in every room".to_owned()
        } else {
            "Searching".to_owned()
        };
    };
    if results.failed && results.looked == 0 {
        return "The messages on this device could not be read".to_owned();
    }
    if !typed {
        return if whole_account {
            "Searches the messages on this device in every room".to_owned()
        } else {
            format!("Searches {}", reach(results))
        };
    }
    let found = match results.found {
        0 => "Nothing found".to_owned(),
        n if n > results.hits.len() => {
            format!("{n} found, the newest {} shown", results.hits.len())
        }
        n => format!("{n} found"),
    };
    if state.searching() {
        format!("Searching: {found}")
    } else {
        format!("{found} in {}", reach(results))
    }
}

impl Workspace {
    /// Makes context `key`, a restored panel's, the search of (account,
    /// room), as `adopt_members_context` does for a members view.
    pub(super) fn adopt_search_context(&mut self, key: u64, account: usize, room: RoomKey) {
        self.search.contexts.insert(key, (account, Some(room)));
    }

    /// The context key of a search, interned on first use.
    fn search_context(&mut self, account: usize, room: Option<RoomKey>) -> ContextKey {
        let interned = self.pick_key(
            self.search
                .contexts
                .iter()
                .filter(|(_, v)| **v == (account, room))
                .map(|(key, _)| *key),
        );
        if let Some(key) = interned {
            return ContextKey::new(key);
        }
        let key = self.next_context;
        self.next_context += 1;
        self.search.contexts.insert(key, (account, room));
        ContextKey::new(key)
    }

    /// What the core knows a search panel by.
    pub(super) fn search_facts(
        &mut self,
        account: usize,
        room: Option<RoomKey>,
    ) -> Option<PanelFacts> {
        let raw = u32::try_from(account + 1).ok()?;
        Some(PanelFacts {
            context: self.search_context(account, room),
            role: PanelRole::Navigation,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: room.is_some(),
        })
    }

    /// The room the focused panel is about: the one it shows, or the
    /// navigator's selected one.
    pub(super) fn room_in_focus(&self) -> Option<(usize, RoomKey)> {
        let panel = self.layout.focused_panel();
        if self.panel_kind(panel) == PanelKind::View(ViewKind::Navigator) {
            return self
                .nav_selected()
                .filter(|row| !row.space)
                .map(|row| (self.nav.account, row.room));
        }
        self.panel_room(panel)
    }

    /// The account the focused panel is about, or the navigator's.
    fn account_in_focus(&self) -> Option<usize> {
        let panel = self.layout.focused_panel();
        self.room_in_focus()
            .map(|(account, _)| account)
            .or_else(|| self.panel_account(panel))
            .or(Some(self.nav.account))
            .filter(|account| self.accounts.get(*account).is_some_and(|a| !a.removed))
    }

    /// `search::InRoom` and `InAccount`: opens the search of the room in
    /// focus, or of every room of the account in focus, and puts the keys
    /// in its field. In a search view it only widens or narrows that one.
    pub(super) fn open_search(
        &mut self,
        everywhere: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let from = self.layout.focused_panel();
        if let PanelKind::Search(..) = self.panel_kind(from) {
            self.set_search_scope(from.raw(), everywhere, cx);
            self.focus_search_field(window, cx);
            return;
        }
        let Some(account) = self.account_in_focus() else {
            self.status = Some("Refused: there is no account to search".into());
            cx.notify();
            return;
        };
        let room = self
            .room_in_focus()
            .map(|(_, room)| room)
            .filter(|_| !everywhere);
        let Some(facts) = self.search_facts(account, room) else {
            return;
        };
        self.edit(window, cx, |l| l.open(from, facts, OpenKind::Target));
        self.reconcile_search(window, cx);
        self.focus_search_field(window, cx);
    }

    /// Where a search panel looks: the room it was opened for, unless it
    /// was widened, or every room of the account.
    fn search_scope(&self, panel: PanelId) -> Option<(usize, SearchScope)> {
        let PanelKind::Search(account, room) = self.panel_kind(panel) else {
            return None;
        };
        let wide = self.search.panels.get(&panel.raw()).is_some_and(|s| s.wide);
        let scope = room
            .filter(|_| !wide)
            .map_or(SearchScope::Account, SearchScope::Room);
        Some((account, scope))
    }

    /// Makes the field of every search panel that has none and starts its
    /// search, and ends the searches of closed panels.
    pub(super) fn reconcile_search(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let shown: Vec<(PanelId, usize, Option<RoomKey>)> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|p| match self.panel_kind(p) {
                PanelKind::Search(account, room) => Some((p, account, room)),
                _ => None,
            })
            .collect();
        self.end_searches(|raw| shown.iter().any(|(p, ..)| p.raw() == raw));
        for (panel, account, room) in shown {
            let p = panel.raw();
            if self.search.panels.contains_key(&p) {
                continue;
            }
            let label = room
                .and_then(|room| Some(self.accounts.get(account)?.room_name(room)))
                .map_or_else(
                    || "Search the messages of every room".to_owned(),
                    |name| format!("Search the messages of {name}"),
                );
            let input = cx.new(|cx| {
                let mut state = InputState::new(window, cx).placeholder(PLACEHOLDER);
                state.set_accessibility(
                    InputAccessibility::new(Some(Role::SearchInput))
                        .with_label(Some(label.into()))
                        .with_placeholder(Some(PLACEHOLDER.into()))
                        .with_accessibility_id(Some(
                            format!("kyubi.panel.{SEARCH_VIEW}.{p}.field").into(),
                        )),
                );
                state
            });
            let changes =
                cx.subscribe_in(&input, window, move |this, _, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.send_query(p, cx);
                    }
                });
            self.search.panels.insert(
                p,
                PanelState {
                    account,
                    search: 0,
                    wide: false,
                    input,
                    _changes: changes,
                    asked: 0,
                    results: None,
                    selected: None,
                    list: ListState::new(0, ListAlignment::Top, px(OVERDRAW)),
                },
            );
            self.start_search(panel, cx);
        }
    }

    /// Forgets the searches of account `index`, which left the window, with
    /// the messages they found.
    pub(super) fn forget_search_account(&mut self, index: usize) {
        self.search.panels.retain(|_, s| s.account != index);
    }

    /// Starts account `index`'s searches over with its actor, which is
    /// another than before. What was found stays until it answers.
    pub(super) fn searches_again(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        for panel in self.layout.panels() {
            let p = panel.raw();
            let Some(state) = self.search.panels.get_mut(&p) else {
                continue;
            };
            if state.account != index {
                continue;
            }
            // The new actor knows nothing of the search before.
            state.search = 0;
            let typed = !state.input.read(cx).value().is_empty();
            self.start_search(panel, cx);
            if typed {
                self.send_query(p, cx);
            }
        }
    }

    /// Forgets the state of every search panel `keep` does not hold, and
    /// ends its search.
    pub(super) fn end_searches(&mut self, keep: impl Fn(u64) -> bool) {
        let accounts = &self.accounts;
        self.search.panels.retain(|raw, state| {
            let kept = keep(*raw);
            if !kept && let Some(model) = accounts.get(state.account) {
                // A stopped actor searches nothing any more.
                let _stopped = model.handle.command(Command::Search(SearchCommand::Close {
                    search: state.search,
                }));
            }
            kept
        });
    }

    /// Tells the panel's account a command of search panel `panel`.
    fn tell_search(
        &mut self,
        account: usize,
        command: SearchCommand,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let sent = self
            .accounts
            .get(account)
            .is_some_and(|m| m.handle.command(Command::Search(command)).is_ok());
        if !sent {
            self.status = Some("Refused: the account is not connected".into());
        }
        cx.notify();
        sent
    }

    /// Starts search panel `panel`'s search over where it looks now, in
    /// place of the one it had.
    fn start_search(&mut self, panel: PanelId, cx: &mut Context<'_, Self>) {
        let Some((account, scope)) = self.search_scope(panel) else {
            return;
        };
        let search = self.search.last + 1;
        let Some(state) = self.search.panels.get_mut(&panel.raw()) else {
            return;
        };
        self.search.last = search;
        let before = std::mem::replace(&mut state.search, search);
        if before != 0 {
            self.tell_search(account, SearchCommand::Close { search: before }, cx);
        }
        self.tell_search(account, SearchCommand::Open { search, scope }, cx);
    }

    /// Sends what stands in search panel `p`'s field to its account.
    fn send_query(&mut self, p: u64, cx: &mut Context<'_, Self>) {
        let Some((account, _)) = self
            .panel_numbered(p)
            .and_then(|panel| self.search_scope(panel))
        else {
            return;
        };
        let Some(state) = self.search.panels.get_mut(&p) else {
            return;
        };
        state.asked += 1;
        let command = SearchCommand::Query {
            search: state.search,
            asked: state.asked,
            text: state.input.read(cx).value().to_string(),
        };
        self.data_revision += 1;
        self.tell_search(account, command, cx);
    }

    /// Takes the results `account`'s actor sent of a search, unless no panel
    /// of that account shows it any more. The selection stays on its message,
    /// and is dropped when the message is no longer found.
    pub(super) fn search_event(
        &mut self,
        account: usize,
        event: SearchEvent,
        cx: &mut Context<'_, Self>,
    ) {
        let SearchEvent::Results(results) = event;
        let about = self.tallest_result();
        let Some(state) = self
            .search
            .panels
            .values_mut()
            .find(|s| s.search == results.search && s.account == account)
        else {
            return;
        };
        state.selected = state
            .selected
            .filter(|s| results.hits.iter().any(|f| f.hit == *s));
        state.take(results, about);
        self.data_revision += 1;
        cx.notify();
    }

    /// The focused search panel's state, or none, which the status line
    /// says.
    fn focused_search(&mut self, cx: &mut Context<'_, Self>) -> Option<&mut PanelState> {
        let panel = self.layout.focused_panel().raw();
        if !self.search.panels.contains_key(&panel) {
            self.status = Some("Refused: go to a message search first".into());
            cx.notify();
        }
        self.search.panels.get_mut(&panel)
    }

    /// `search::SelectNext`, `SelectPrev`, `SelectFirst` and `SelectLast`:
    /// moves the selection where the core says (NV-1 to NV-5).
    pub(super) fn step_search(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        let Some(state) = self.focused_search(cx) else {
            return;
        };
        let at = state
            .selected
            .and_then(|s| state.hits().iter().position(|f| f.hit == s));
        let to = move_in(at, state.hits().len(), step);
        state.selected = to.and_then(|i| state.hits().get(i)).map(|f| f.hit);
        if let Some(i) = to {
            super::timeline_list::reveal_row(&state.list, i);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `search::Select`: selects the result numbered `result`.
    pub(super) fn select_found(&mut self, result: u64, cx: &mut Context<'_, Self>) {
        let Some(state) = self.focused_search(cx) else {
            return;
        };
        let at = state.hits().iter().position(|f| f.hit == result);
        if let Some(at) = at {
            state.selected = Some(result);
            super::timeline_list::reveal_row(&state.list, at);
            self.status = None;
        } else {
            self.status = Some("Refused: the search shows no such message".into());
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `search::FocusField`: puts the keys in the focused search's field.
    pub(super) fn focus_search_field(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(state) = self.focused_search(cx) {
            let handle = state.input.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        }
    }

    /// `search::ClearField` and `LeaveField`: the keys go from the field to
    /// the list, with the search cleared first, or kept and the newest
    /// message found selected unless another is.
    pub(super) fn leave_search_field(
        &mut self,
        clear: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel().raw();
        let Some(state) = self.focused_search(cx) else {
            return;
        };
        if clear {
            let input = state.input.clone();
            let typed = !input.read(cx).value().is_empty();
            input.update(cx, |state, cx| state.set_value("", window, cx));
            if typed {
                self.send_query(panel, cx);
            }
        } else if state.selected.is_none() {
            self.step_search(Step::First, cx);
        }
        self.sync_focus(window, cx);
        cx.notify();
    }

    /// `search::ToggleScope`: the focused search looks in every room of its
    /// account, or in its one room again.
    pub(super) fn toggle_search_scope(&mut self, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let Some(wide) = self.focused_search(cx).map(|s| s.wide) else {
            return;
        };
        self.set_search_scope(panel.raw(), !wide, cx);
    }

    fn set_search_scope(&mut self, p: u64, wide: bool, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.panel_numbered(p) else {
            return;
        };
        let PanelKind::Search(_, room) = self.panel_kind(panel) else {
            return;
        };
        if room.is_none() {
            // Opened for the whole account, it has no one room.
            if !wide {
                self.status = Some("This search was opened for every room".into());
            }
            cx.notify();
            return;
        }
        let Some(state) = self.search.panels.get_mut(&p) else {
            return;
        };
        if state.wide == wide {
            return;
        }
        state.wide = wide;
        state.results = None;
        state.selected = None;
        self.status = None;
        self.start_search(panel, cx);
        self.send_query(p, cx);
    }

    /// `search::LoadOlder`: has the account load older messages of the
    /// focused search's room, and search them too.
    pub(super) fn load_older_found(&mut self, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let Some((search, older)) = self
            .focused_search(cx)
            .map(|s| (s.search, s.results.as_ref().map(|r| r.older)))
        else {
            return;
        };
        match older {
            Some(Older::Can | Older::Failed) => {
                if let Some((account, _)) = self.search_scope(panel) {
                    self.status = None;
                    self.tell_search(account, SearchCommand::Older { search }, cx);
                }
            }
            Some(Older::Never) => {
                self.status = Some("Refused: older messages load for one room at a time".into());
            }
            Some(Older::Start) => {
                self.status = Some("The whole room is loaded".into());
            }
            Some(Older::Loading) | None => {}
        }
        cx.notify();
    }

    /// `search::Open`: asks the panel's account where the result named, or
    /// the selected one, is, and goes there.
    pub(super) fn open_found(
        &mut self,
        result: Option<u64>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel();
        let Some((account, _)) = self.search_scope(panel) else {
            self.status = Some("Refused: go to a message search first".into());
            cx.notify();
            return;
        };
        if let Some(result) = result {
            self.select_found(result, cx);
        }
        let Some(hit) = self
            .search
            .panels
            .get(&panel.raw())
            .and_then(|s| s.selected)
        else {
            self.status = Some("Refused: select a message first".into());
            cx.notify();
            return;
        };
        let (done, answer) = locate_reply();
        if !self.tell_search(account, SearchCommand::Locate { hit, done }, cx) {
            return;
        }
        let at = self.panel_at(panel);
        cx.spawn_in(window, async move |this, cx| {
            let place = answer.await;
            let _updated = this.in_place(cx, |this, window, cx| {
                // The user went elsewhere while the answer was under way.
                if !this.shows(at)
                    || this.layout.focused_panel() != panel
                    || !matches!(this.panel_kind(panel), PanelKind::Search(of, _) if of == account)
                {
                    return;
                }
                match place {
                    Ok(Some((room, LinkedEvent::Row(row)))) => {
                        this.status = None;
                        this.open_room(account, room, OpenKind::Target, window, cx);
                        this.go_to_linked(account, room, Some(LinkedEvent::Row(row)), window, cx);
                    }
                    Ok(Some((room, LinkedEvent::NotLoaded(key)))) => {
                        this.status = None;
                        this.open_focused(panel, account, room, FocusTarget::Link(key), window, cx);
                    }
                    Ok(None) => {
                        this.status = Some("Refused: the message is no longer known".into());
                    }
                    Err(_gone) => {
                        this.status = Some("Refused: the account is not connected".into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A search view's tab title.
    pub(super) fn search_title(
        &self,
        reader: Reader,
        account: usize,
        room: Option<RoomKey>,
    ) -> String {
        self.accounts.get(account).map_or_else(
            || "Search".to_owned(),
            |a| match room {
                Some(room) => format!("Search {} - {}", a.room_name(room), a.name(reader)),
                None => format!("Search every room - {}", a.name(reader)),
            },
        )
    }

    /// Whether search panel `p` has a message selected.
    pub(super) fn search_selected(&self, p: u64) -> bool {
        self.search
            .panels
            .get(&p)
            .is_some_and(|s| s.selected.is_some())
    }

    /// Whether search panel `p` can be asked for older messages.
    pub(super) fn search_can_load(&self, p: u64) -> bool {
        self.search
            .panels
            .get(&p)
            .and_then(|s| s.results.as_ref())
            .is_some_and(|r| matches!(r.older, Older::Can | Older::Failed))
    }

    /// Whether search panel `p` was opened for a room, so that its scope
    /// can be toggled.
    pub(super) fn search_has_room(&self, panel: PanelId) -> bool {
        matches!(self.panel_kind(panel), PanelKind::Search(_, Some(_)))
    }

    /// [`TALLEST`] at the zoom in use.
    fn tallest_result(&self) -> Pixels {
        scaled(TALLEST).to_pixels(crate::theme::text_size(self.zoom))
    }

    /// Row `at` of the results of search panel `p`.
    fn found_row_at(&self, p: u64, account: usize, at: usize) -> AnyElement {
        let hits = self.search.panels.get(&p).map_or(&[][..], PanelState::hits);
        let Some(found) = hits.get(at) else {
            return div().into_any_element();
        };
        let everywhere = self
            .panel_numbered(p)
            .and_then(|panel| self.search_scope(panel))
            .is_some_and(|(_, scope)| scope == SearchScope::Account);
        self.found_row(p, account, found, (at, hits.len()), everywhere)
    }

    /// One message found: its sender, when it was sent, its room where the
    /// search looks in every one, and the part of it the core picked.
    fn found_row(
        &self,
        p: u64,
        account: usize,
        found: &Found,
        (at, of): (usize, usize),
        everywhere: bool,
    ) -> AnyElement {
        let t = &self.tokens;
        let selected = self
            .search
            .panels
            .get(&p)
            .is_some_and(|s| s.selected == Some(found.hit));
        let room = everywhere
            .then(|| self.accounts.get(account).map(|a| a.room_name(found.room)))
            .flatten();
        let when = labels::moment(found.time);
        let who = found.sender.display_name().unwrap_or(UNNAMED);
        let has = found.has.map(Has::name);
        let label = std::iter::once(who.to_owned())
            .chain(when.clone())
            .chain(room.clone())
            .chain(has.map(ToOwned::to_owned))
            .chain([found.text.clone()])
            .collect::<Vec<_>>()
            .join(", ");
        let muted = |text: String| {
            div()
                .flex_none()
                .whitespace_nowrap()
                .text_size(scaled(11.))
                .text_color(t.text_muted)
                .child(text)
        };
        let row = div()
            .id(SharedString::from(format!("search-{p}-{}", found.hit)))
            .role(Role::ListItem)
            .aria_label(label)
            .when(selected, StatefulInteractiveElement::aria_active_descendant)
            .aria_selected(selected)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(of)
            .on_a11y_action(
                gpui::AccessibleAction::Click,
                crate::a11y::select_handler(
                    Some(p),
                    Box::new(actions::Select { result: found.hit }),
                ),
            )
            .pressable(
                format!("kyubi.panel.{SEARCH_VIEW}.{p}.result.{}", found.hit),
                crate::a11y::click_handler(
                    Some(p),
                    Box::new(actions::Open {
                        result: Some(found.hit),
                    }),
                ),
            )
            .cursor_pointer()
            .w_full()
            .px(scaled(6.))
            .py(scaled(5.))
            .flex()
            .flex_row()
            .gap(scaled(8.))
            .overflow_hidden()
            .rounded(RADIUS_CONTROL)
            .map(|d| {
                if selected {
                    d.bg(t.selection)
                } else {
                    d.hover(|d| d.bg(t.hover))
                }
            })
            // Only an image already here: to fetch one would tell the server
            // whose messages the words typed found (D360).
            .child(self.person_avatar_held(account, found.sender.face, &found.sender.name, 24.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_baseline()
                            .gap(scaled(6.))
                            .line_height(scaled(18.))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(scaled(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(t.hashed(found.sender.face.seed))
                                    .child(crate::emoji::text(found.sender.name.clone())),
                            )
                            .children(when.map(|when| {
                                let id = format!("found-{p}-{}-time", found.hit);
                                whole_time::timed(muted(when), id, SENT, Some(found.time))
                            }))
                            .children(has.map(|has| muted(has.to_owned())))
                            .children(room.map(|room| {
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(scaled(11.))
                                    .text_color(t.text_muted)
                                    .child(crate::emoji::text(room))
                            })),
                    )
                    .child(
                        div()
                            .text_size(scaled(12.5))
                            .line_height(scaled(17.))
                            .line_clamp(2)
                            .child(self.found_text(found)),
                    ),
            );
        // The list lays each row out on its own, as wide as its content
        // unless told otherwise.
        div().w_full().px(scaled(6.)).child(row).into_any_element()
    }

    /// The part of a message found, with the query's words marked and an
    /// ellipsis where the message goes on.
    fn found_text(&self, found: &Found) -> gpui::StyledText {
        const MORE: &str = "\u{2026}";
        let (before, after) = found.cut;
        let lead = if before { MORE } else { "" };
        let tail = if after { MORE } else { "" };
        let mark = HighlightStyle {
            color: Some(self.tokens.accent),
            font_weight: Some(FontWeight::SEMIBOLD),
            ..HighlightStyle::default()
        };
        let marks = found
            .marks
            .iter()
            .map(|r| (r.start + lead.len()..r.end + lead.len(), mark))
            .collect();
        crate::emoji::styled(
            format!("{lead}{}{tail}", found.text).into(),
            marks,
            Vec::new(),
        )
    }

    /// Draws a search view: the field, what the search says of itself, the
    /// messages found, and the button that loads older ones.
    pub(super) fn render_search(
        &self,
        panel: PanelId,
        account: usize,
        room: Option<RoomKey>,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let p = panel.raw();
        let id = format!("kyubi.panel.{SEARCH_VIEW}.{p}");
        let Some(state) = self.search.panels.get(&p) else {
            return div().into_any_element();
        };
        let everywhere = room.is_none() || state.wide;
        let typed = !state.input.read(cx).value().trim().is_empty();
        let status = status_text(state, typed, everywhere);
        let in_vain = !state.searching() && state.results.as_ref().is_some_and(|r| r.found == 0);
        let hint = if typed {
            (everywhere && in_vain).then_some(HINT_FURTHER)
        } else {
            Some(HINT)
        };
        let field = div()
            .key_context("SearchField")
            .relative()
            .child(crate::a11y::field_target(
                format!("{id}.field"),
                state.input.read(cx).focus_handle(cx),
            ))
            .flex_1()
            .min_w_0()
            .h(scaled(28.))
            .px(scaled(8.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(6.))
            .rounded(RADIUS_CONTROL)
            .border_1()
            .border_color(t.divider)
            .bg(t.background)
            .text_size(scaled(12.5))
            .child(icon(Icon::Search, 14.).text_color(t.text_muted))
            .child(div().flex_1().min_w_0().child(Input::new(&state.input)))
            .children(self.clear_button(
                p,
                format!("{id}.field.clear"),
                "Clear the search",
                &state.input,
                Box::new(actions::ClearField),
                cx,
            ));
        let scope = room.is_some().then(|| {
            div()
                .id(SharedString::from(format!("search-{p}-scope")))
                .role(Role::Button)
                .aria_label("Search every room")
                .aria_toggled(everywhere.into())
                .pressable(
                    format!("{id}.scope"),
                    crate::a11y::click_handler(Some(p), Box::new(actions::ToggleScope)),
                )
                .key_tipped(self.badge_tip(
                    Words::say(if everywhere {
                        "Search only this room"
                    } else {
                        "Search every room"
                    }),
                    Some(p),
                    Box::new(actions::ToggleScope),
                ))
                .cursor_pointer()
                .flex_none()
                .h(scaled(28.))
                .px(scaled(10.))
                .flex()
                .items_center()
                .rounded(RADIUS_CONTROL)
                .border_1()
                .border_color(t.divider)
                .text_size(scaled(12.))
                .map(|d| {
                    if everywhere {
                        d.bg(t.selection)
                    } else {
                        d.text_color(t.text_muted).hover(|d| d.bg(t.hover))
                    }
                })
                .child("All rooms")
        });
        let rows = list(
            state.list.clone(),
            cx.processor(move |this: &mut Self, at: usize, _window, _cx| {
                this.found_row_at(p, account, at)
            }),
        )
        .flex_1()
        .w_full();
        div()
            .flex()
            .flex_col()
            .flex_grow(1.)
            .min_h_0()
            .child(
                div()
                    .flex_none()
                    .p(scaled(8.))
                    .pb(scaled(4.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(6.))
                    .child(field)
                    .children(scope),
            )
            .child(
                div()
                    .id(SharedString::from(format!("search-{p}-state")))
                    .role(Role::Status)
                    .aria_label(status.clone())
                    .accessibility_id(format!("{id}.state"))
                    .flex_none()
                    .px(scaled(12.))
                    .pb(scaled(6.))
                    .text_size(scaled(11.5))
                    .text_color(t.text_muted)
                    .child(status),
            )
            .children(hint.map(|hint| {
                div()
                    .id(SharedString::from(format!("search-{p}-hint")))
                    .role(Role::Paragraph)
                    .aria_label(hint)
                    .flex_none()
                    .px(scaled(12.))
                    .text_size(scaled(11.5))
                    .text_color(t.text_muted)
                    .child(hint)
            }))
            .child(
                div()
                    .id(SharedString::from(format!("search-{p}-list")))
                    .role(Role::List)
                    .aria_label("Messages found")
                    .accessibility_id(format!("{id}.list"))
                    .flex()
                    .flex_col()
                    .flex_grow(1.)
                    .min_h_0()
                    .relative()
                    .overflow_hidden()
                    .child(rows)
                    .child(list_scroll_bar(&state.list, self.tallest_result())),
            )
            .children(self.render_older(p, state))
            .into_any_element()
    }

    /// The foot of a search of one room: the button that loads older
    /// messages, or why there is none.
    fn render_older(&self, p: u64, state: &PanelState) -> Option<AnyElement> {
        let t = &self.tokens;
        let (text, press) = match state.results.as_ref()?.older {
            Older::Never => return None,
            Older::Can => ("Load older messages", true),
            Older::Loading => ("Loading older messages", false),
            Older::Failed => ("Older messages could not be loaded: try again", true),
            Older::Start => ("The whole room is loaded", false),
        };
        let line = div()
            .id(SharedString::from(format!("search-{p}-older")))
            .aria_label(text)
            .flex_none()
            .h(scaled(32.))
            .flex()
            .items_center()
            .justify_center()
            .border_t_1()
            .border_color(t.divider)
            .text_size(scaled(12.))
            .text_color(if press { t.text } else { t.text_muted })
            .child(text);
        let id = format!("kyubi.panel.{SEARCH_VIEW}.{p}.older");
        Some(if press {
            line.role(Role::Button)
                .pressable(
                    id,
                    crate::a11y::click_handler(Some(p), Box::new(actions::LoadOlder)),
                )
                .key_tipped(self.badge_tip(
                    Words::OnButton(text.into()),
                    Some(p),
                    Box::new(actions::LoadOlder),
                ))
                .cursor_pointer()
                .hover(|d| d.bg(t.hover))
                .into_any_element()
        } else {
            line.role(Role::Status)
                .accessibility_id(id)
                .into_any_element()
        })
    }

    /// A search view's view model.
    pub(super) fn search_model(&self, panel: PanelId, cx: &gpui::App) -> Option<ModelSnap> {
        let (account, scope) = self.search_scope(panel)?;
        let model = self.accounts.get(account)?;
        let state = self.search.panels.get(&panel.raw())?;
        let room = match scope {
            SearchScope::Room(room) => Some(room),
            SearchScope::Account => None,
        };
        let results = state.results.as_ref();
        Some(ModelSnap::Search {
            account: account + 1,
            account_label: model.label.clone(),
            room: room.map(|r| r.0),
            room_name: room.map(|r| model.room_name(r)),
            query: state.input.read(cx).value().to_string(),
            state: match results {
                Some(r) if r.failed => "failed",
                _ if state.searching() => "searching",
                _ => "shown",
            },
            found: results.map_or(0, |r| r.found),
            looked: results.map_or(0, |r| r.looked),
            unreadable: results.map_or(0, |r| r.unreadable),
            older: match results.map(|r| r.older) {
                None | Some(Older::Never) => "never",
                Some(Older::Can) => "can",
                Some(Older::Loading) => "loading",
                Some(Older::Failed) => "failed",
                Some(Older::Start) => "start",
            },
            results: state
                .hits()
                .iter()
                .map(|f| FoundSnap {
                    result: f.hit,
                    room: f.room.0,
                    sender: f.sender.display_name().map(ToOwned::to_owned),
                    time: f.time,
                    has: f.has.map(Has::name),
                    text: f.text.clone(),
                })
                .collect(),
            selected: state.selected,
        })
    }
}

/// What a result's label says of a sender without a display name: no label
/// carries a user ID (D25).
const UNNAMED: &str = "Somebody without a display name";
