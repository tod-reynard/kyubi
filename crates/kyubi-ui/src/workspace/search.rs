// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The search view
//! ([D360, D361](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Search](../../../../docs/ui-and-keyboard.md#search)):
//! a navigation panel that searches the messages this device already has, in
//! one room, in every room of an account or in every account of the profile
//! (D892), and opens a message found.
//!
//! `search::InRoom` (`/` in a timeline, `secondary-f` anywhere) opens it for
//! the room in focus and `search::InAccount` (`secondary-shift-f`) for every
//! room of the account in focus, where the layout core places a view beside
//! a room (`one_place.rs`, D8, D961), with the keys in its field;
//! `search::InAllAccounts` opens it for all accounts. `search::ToggleScope`
//! and the buttons over the field widen and narrow it.
//!
//! The view sends each text typed to the panel's account as
//! `SearchCommand::Query`, or in a search of all accounts to each of them,
//! and to no other (D11, D892). Each answers alone from its own index and
//! learns nothing of the others. The workspace holds the accounts of one
//! profile and no other's (D240), so none of another profile is asked. The
//! view draws the results the actors send back (`account/search.rs`): which
//! messages, in which order, which part of each, what is highlighted and how
//! the lists of several accounts become one are all answers of the core's
//! `message_search`. The selection is held by the result's number, so it
//! stays on its message while more are found.
//!
//! `search::Open` asks the account that found the message where it is and
//! goes there: to its row where the room's timeline has loaded it, or to an
//! event panel with its surroundings where it has not (D68). A message that
//! several found opens as the search's own account, unless another is chosen
//! by its badge or `search::NextAccount`.
//!
//! What is typed is content: it is in no log and no saved layout, and a
//! snapshot redacts it as it does a message's text.

use std::collections::HashMap;

use crate::a11y::Pressable as _;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, Context, Div, Entity, Focusable as _, FontWeight, HighlightStyle,
    InteractiveElement as _, IntoElement as _, ListAlignment, ListOffset, ListState,
    ParentElement as _, Pixels, Role, SharedString, StatefulInteractiveElement, Styled as _,
    Subscription, Window, div, list, px,
};
use gpui_base::input::{Input, InputAccessibility, InputEvent, InputState};
use kyubi_core::layout::{
    AcctRef, ContextKey, PanelAccounts, PanelFacts, PanelId, PanelRole, SidePlace,
};
use kyubi_core::message_search::{Hit, Tally, Total, found_by, found_together, joined};
use kyubi_core::navigator::Step;
use kyubi_core::person::{next_account, opens_as};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::focused::FocusTarget;
use kyubi_matrix::account::history::HistoryStands;
use kyubi_matrix::account::links::LinkedEvent;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::search::{
    Bounds, Found, Has, MessageRef, Older, RESULTS, SearchCommand, SearchEvent, SearchResults,
    SearchScope, locate_reply, narrowed,
};

use super::badges::Badged as _;
use super::key_tip::Words;
use super::search_history;
use super::staged::InPlace as _;
use super::whole_time::{self, SENT};
use super::{PanelKind, ViewKind, Workspace, labels, move_in};
use crate::accounts::Reader;
use crate::assets::{Icon, icon};
use crate::scroll::list_scroll_bar;
use crate::snapshot::{FoundSnap, ModelSnap};
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled, spaced};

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
            /// Search the messages of all your accounts.
            InAllAccounts,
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
            /// Search the next of: this room, this account, all accounts.
            ToggleScope,
            /// Have the selected message open as the next of the accounts
            /// that found it.
            NextAccount,
            /// Load older messages of the room and search them too.
            LoadOlder,
            /// Pick the next answer to how far back old messages are fetched.
            NextDepth,
            /// Fetch old messages as far back as picked, for every account of
            /// the profile.
            StartFetching,
        ]
    );

    /// How far back old messages are fetched. The names are the values of
    /// the setting `messages.search.history` (D893).
    #[derive(
        Clone,
        Copy,
        Debug,
        Default,
        PartialEq,
        Eq,
        serde::Deserialize,
        serde::Serialize,
        schemars::JsonSchema,
    )]
    pub enum Depth {
        /// Everything there is.
        #[default]
        #[serde(rename = "everything")]
        Everything,
        /// The last five years.
        #[serde(rename = "5-years")]
        Years5,
        /// The last year.
        #[serde(rename = "1-year")]
        Year1,
        /// The last 90 days.
        #[serde(rename = "90-days")]
        Days90,
        /// Only what arrives from now on.
        #[serde(rename = "arriving")]
        Arriving,
    }

    /// Pick how far back old messages are to be fetched.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = search)]
    pub struct PickDepth {
        /// How far back.
        pub depth: Depth,
    }

    /// Go to a message found: the one named, or the selected one.
    #[derive(
        Clone, PartialEq, Eq, Debug, Default, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = search)]
    pub struct Open {
        /// The result's number, as in its `.result.<k>` ID.
        #[serde(default)]
        pub result: Option<u64>,
        /// The position of the account to open it as, from 1; the one its
        /// outlined badge names when absent.
        #[serde(default)]
        pub account: Option<usize>,
    }

    /// How far a search looks.
    #[derive(
        Clone,
        Copy,
        Debug,
        PartialEq,
        Eq,
        serde::Deserialize,
        serde::Serialize,
        schemars::JsonSchema,
    )]
    #[serde(rename_all = "snake_case")]
    pub enum Reach {
        /// The room it was opened for.
        Room,
        /// Every room of its account.
        Account,
        /// Every room of every account of the profile.
        All,
    }

    /// Search only this room, this account, or all accounts.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = search)]
    pub struct SetScope {
        /// Where to look.
        pub scope: Reach,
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

use actions::Reach;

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
                    has:poll and has:sticker what a message has. in:name looks in one room, \
                    and before:2025-03 and after:2025 at a stretch of time.";

/// What it adds where there are several accounts.
const HINT_ACCOUNTS: &str = "account:name looks in one account.";

/// What a search says whose `before:` or `after:` names no date.
const HINT_DATE: &str = "before: and after: take a date such as 2025, 2025-03 or 2025-03-09.";

/// What a search of every room says where it found nothing: how to reach the
/// messages it cannot.
const HINT_FURTHER: &str = "For messages that are not on this device yet, open their room and \
search there: that search can load older ones.";

/// What one account does for a search panel.
pub(super) struct Part {
    /// The account.
    pub(super) account: usize,
    /// The actor's number for its search ([`SearchUi::last`]); 0 while none
    /// runs, because the account is paused or stopped.
    search: u64,
    /// What the actor sent last.
    results: Option<Box<SearchResults>>,
}

impl Part {
    fn hits(&self) -> &[Found] {
        self.results.as_ref().map_or(&[], |r| r.hits.as_slice())
    }
}

/// One message in a search panel's list.
struct Line {
    /// Its number: the account's in a search of one account, and the
    /// panel's own in a search of all, whose accounts number apart.
    number: u64,
    /// The accounts that found it, rising, each with the message's place in
    /// what that one found.
    ways: Vec<(usize, usize)>,
}

impl Line {
    fn accounts(&self) -> Vec<usize> {
        self.ways.iter().map(|(account, _)| *account).collect()
    }
}

/// How far a search reaches: what it looked through, and what it could not
/// read.
#[derive(Default)]
struct Through {
    looked: usize,
    oldest: Option<u64>,
    unreadable: usize,
    /// How many accounts could not read messages of theirs.
    failed: usize,
}

/// One search panel's own state.
pub(super) struct PanelState {
    /// The panel's account.
    pub(super) account: usize,
    /// How far it looks.
    pub(super) reach: Reach,
    /// The accounts asked, rising.
    pub(super) parts: Vec<Part>,
    input: Entity<InputState>,
    _changes: Subscription,
    /// The number of the last query sent, the same to every account.
    asked: u64,
    /// Whether that query looks for anything.
    typed: bool,
    /// Whether it says where or when to look.
    narrows: bool,
    /// Whether it has a `before:` or an `after:` without a date.
    no_date: bool,
    /// The number of the query the list shows the results of.
    shown: Option<u64>,
    /// The messages listed.
    lines: Vec<Line>,
    /// How many were found.
    total: Total,
    /// The panel's numbers of the messages a search of all accounts found.
    numbers: HashMap<MessageRef, u64>,
    /// The last of those numbers given.
    last_number: u64,
    /// The accounts chosen to open messages as, by the message's number.
    chosen: HashMap<u64, usize>,
    /// The selected result.
    selected: Option<u64>,
    /// What is picked where the panel asks how far back to fetch.
    pub(super) depth: actions::Depth,
    list: ListState,
}

impl PanelState {
    /// The accounts' answers to the newest query that any answered. What
    /// another found for one before it is not mixed in.
    pub(super) fn answers(&self) -> impl Iterator<Item = (&Part, &SearchResults)> {
        let newest = self
            .parts
            .iter()
            .filter_map(|p| p.results.as_ref().map(|r| r.asked))
            .max();
        self.parts.iter().filter_map(move |part| {
            let results = part.results.as_deref()?;
            (Some(results.asked) == newest).then_some((part, results))
        })
    }

    /// Makes the list from the accounts' answers: each message once, the
    /// newest first (MS-19 to MS-21).
    fn join(&mut self) {
        let mut numbers = std::mem::take(&mut self.numbers);
        let mut last = self.last_number;
        let all = self.reach == Reach::All;
        let mut lists: Vec<Vec<Hit>> = Vec::new();
        let mut tallies: Vec<Tally> = Vec::new();
        let mut accounts: Vec<usize> = Vec::new();
        for (part, results) in self.answers() {
            lists.push(
                results
                    .hits
                    .iter()
                    .map(|found| {
                        let message = if all {
                            *numbers.entry(found.message.clone()).or_insert_with(|| {
                                last += 1;
                                last
                            })
                        } else {
                            found.hit
                        };
                        Hit {
                            time: found.time,
                            message,
                        }
                    })
                    .collect(),
            );
            tallies.push(Tally {
                found: results.found,
                listed: results.hits.len(),
            });
            accounts.push(part.account);
        }
        let shown = self.answers().next().map(|(_, results)| results.asked);
        let list = joined(&lists, RESULTS);
        self.total = found_together(&tallies, list.different);
        self.lines = list
            .hits
            .iter()
            .map(|hit| Line {
                number: hit.message,
                ways: found_by(&lists, hit.message)
                    .into_iter()
                    .filter_map(|at| {
                        let place = lists
                            .get(at)?
                            .iter()
                            .position(|h| h.message == hit.message)?;
                        Some((*accounts.get(at)?, place))
                    })
                    .collect(),
            })
            .collect();
        self.shown = shown;
        self.last_number = last;
        if !self.searching() {
            // What only earlier queries found is forgotten.
            let listed = |number: u64| lists.iter().flatten().any(|hit| hit.message == number);
            numbers.retain(|_, number| listed(*number));
            self.chosen.retain(|number, _| listed(*number));
        }
        self.numbers = numbers;
    }

    /// Takes in what an account answered or that one is gone, by `change`,
    /// and lists what is found then, each row taken to be `about` tall until
    /// it is drawn. The list stays on the message at its top while the words
    /// asked for are the same, and starts at the newest for other words.
    fn take(&mut self, about: Pixels, change: impl FnOnce(&mut Vec<Part>)) {
        let top = self.list.logical_scroll_top();
        let before = self.shown;
        let first = self
            .lines
            .get(top.item_ix)
            .filter(|_| (top.item_ix, top.offset_in_item) != (0, px(0.)))
            .map(|line| line.number);
        change(&mut self.parts);
        self.join();
        self.list.reset_with_uniform_height(self.lines.len(), about);
        let at = first
            .filter(|_| before == self.shown)
            .and_then(|first| self.lines.iter().position(|l| l.number == first));
        if let Some(item_ix) = at {
            self.list.scroll_to(ListOffset { item_ix, ..top });
        }
        // An account that is still looking may have found it.
        if !self.searching() && self.selected_at().is_none() {
            self.selected = None;
        }
    }

    /// The place of the selected message in the list.
    fn selected_at(&self) -> Option<usize> {
        let selected = self.selected?;
        self.lines.iter().position(|line| line.number == selected)
    }

    fn selected_line(&self) -> Option<&Line> {
        self.lines.get(self.selected_at()?)
    }

    /// The account the message `line` opens as (PV-29): the one chosen, else
    /// the panel's own if it found it, else the first that did.
    fn opens_as(&self, line: &Line) -> usize {
        let accounts = line.accounts();
        let own = opens_as(
            &accounts,
            accounts.first().copied().unwrap_or(self.account),
            Some(self.account),
        );
        opens_as(&accounts, own, self.chosen.get(&line.number).copied())
    }

    /// The message `line` as `account` found it.
    fn found(&self, line: &Line, account: usize) -> Option<&Found> {
        let (_, place) = line.ways.iter().find(|(of, _)| *of == account)?;
        let part = self.parts.iter().find(|part| part.account == account)?;
        part.hits().get(*place)
    }

    /// How many accounts are not asked, because they do not run.
    fn left_out(&self) -> usize {
        self.parts.iter().filter(|part| part.search == 0).count()
    }

    /// Whether the results shown are not yet those of what is typed.
    pub(super) fn searching(&self) -> bool {
        self.parts
            .iter()
            .filter(|part| part.search != 0)
            .any(|part| {
                part.results
                    .as_ref()
                    .is_none_or(|r| r.running || r.asked != self.asked)
            })
    }

    fn through(&self) -> Through {
        self.answers()
            .fold(Through::default(), |sum, (_, r)| Through {
                looked: sum.looked.saturating_add(r.looked),
                oldest: match (sum.oldest, r.oldest) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                },
                unreadable: sum.unreadable.saturating_add(r.unreadable),
                failed: sum.failed + usize::from(r.failed),
            })
    }

    /// Whether every account asked failed to read messages.
    fn failed_all(&self) -> bool {
        self.through().failed == self.parts.len() - self.left_out()
    }

    /// Whether older messages can be loaded, which a search of one room
    /// alone does; none before its first results.
    fn older(&self) -> Option<Older> {
        match self.parts.as_slice() {
            [one] => one.results.as_ref().map(|r| r.older),
            _ => Some(Older::Never),
        }
    }
}

/// The workspace's search views.
#[derive(Default)]
pub(super) struct SearchUi {
    /// The interned contexts: context key to (account, room), without a
    /// room for a search of the whole account.
    contexts: HashMap<u64, (usize, Option<RoomKey>)>,
    /// Each search panel's state, by `PanelId`.
    pub(super) panels: HashMap<u64, PanelState>,
    /// The number of the last search started. A search never has the number
    /// of another, of any account: a loaded layout gives its panels numbers
    /// that closed ones had, and results of an ended search can still be on
    /// their way.
    last: u64,
    /// How far a search that is being opened looks, where that is not what
    /// one of its context does by itself.
    opening: Option<Reach>,
    /// The accounts whose settings say to ask how far back old messages are
    /// fetched, rising.
    pub(super) asks: Vec<usize>,
    /// Where the fetching of each account stands, as its actor said last.
    pub(super) fetching: HashMap<usize, HistoryStands>,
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

    /// The number `account`'s actor has for panel `p`'s search; 0 without
    /// one.
    #[cfg(test)]
    pub(super) fn number_of(&self, p: u64, account: usize) -> u64 {
        self.panels
            .get(&p)
            .and_then(|s| s.parts.iter().find(|part| part.account == account))
            .map_or(0, |part| part.search)
    }

    /// What panel `p`'s search says of itself.
    #[cfg(test)]
    pub(super) fn status_of(&self, p: u64) -> String {
        self.panels.get(&p).map_or_else(String::new, status_text)
    }

    /// The number of the last query of panel `p`.
    #[cfg(test)]
    pub(super) fn asked_of(&self, p: u64) -> u64 {
        self.panels.get(&p).map_or(0, |s| s.asked)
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
pub(super) fn counted(count: usize, one: &str, many: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {many}")
    }
}

/// How far the search of `accounts` accounts reaches, in words. Those of
/// several are counted by none: a message that two of them have would count
/// twice.
fn reach_words(through: &Through, accounts: usize) -> String {
    let several = accounts > 1;
    let looked = if several {
        format!("messages of {accounts} accounts")
    } else {
        counted(through.looked, "message", "messages")
    };
    let back = through
        .oldest
        .and_then(labels::moment)
        .and_then(|at| at.split_once(' ').map(|(day, _)| day.to_owned()))
        .map_or_else(String::new, |day| format!(", back to {day}"));
    let unread = if through.unreadable == 0 {
        String::new()
    } else if several {
        "; some could not be decrypted".to_owned()
    } else {
        format!("; {} could not be decrypted", through.unreadable)
    };
    format!("the {looked} on this device{back}{unread}")
}

/// What a search says of itself.
fn status_text(state: &PanelState) -> String {
    let left = state.left_out();
    let said = if left == state.parts.len() {
        return if state.reach == Reach::All {
            "Every account is paused or stopped, so none is searched".to_owned()
        } else {
            "The account is paused or stopped, so it is not searched".to_owned()
        };
    } else {
        searched_text(state)
    };
    // Where every account failed, or the one there is, `said` says it.
    let failed = match state.through().failed {
        n if n == state.parts.len() - left => 0,
        n => n,
    };
    let left = match left {
        0 => String::new(),
        1 => ". 1 account is paused or stopped, so it is not searched".to_owned(),
        n => format!(". {n} accounts are paused or stopped, so they are not searched"),
    };
    let failed = match failed {
        0 => String::new(),
        1 => ". The messages of 1 account could not all be read".to_owned(),
        n => format!(". The messages of {n} accounts could not all be read"),
    };
    format!("{said}{failed}{left}")
}

/// What a search says of the accounts it asked.
fn searched_text(state: &PanelState) -> String {
    let everywhere = match state.reach {
        Reach::Room => None,
        Reach::Account => Some("Searches the messages on this device in every room"),
        Reach::All => Some("Searches the messages on this device in every room of every account"),
    };
    let through = state.through();
    let answered = state.parts.len() - state.left_out() - through.failed;
    match everywhere {
        Some(everywhere) if !state.typed => return everywhere.to_owned(),
        _ if state.shown.is_none() => return "Searching".to_owned(),
        _ => {}
    }
    if through.failed > 0 && through.looked == 0 && state.failed_all() {
        return "The messages on this device could not be read".to_owned();
    }
    if !state.typed {
        return format!("Searches {}", reach_words(&through, answered));
    }
    let up_to = if state.total.exact { "" } else { "Up to " };
    let found = match state.total.most {
        0 => "Nothing found".to_owned(),
        n if n > state.lines.len() => {
            format!("{up_to}{n} found, the newest {} shown", state.lines.len())
        }
        n => format!("{up_to}{n} found"),
    };
    if state.searching() {
        format!("Searching: {found}")
    } else if through.looked == 0 && state.narrows {
        "Nothing found: there is no message where and when the search looks".to_owned()
    } else {
        format!("{found} in {}", reach_words(&through, answered))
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

    /// `search::InRoom`, `InAccount` and `InAllAccounts`: opens the search of
    /// the room in focus, of every room of the account in focus, or of all
    /// accounts, and puts the keys in its field. In a search view it only
    /// widens or narrows that one.
    pub(super) fn open_search(
        &mut self,
        reach: Reach,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // An open list would keep the workspace from moving the keys on from
        // the search's field (B1351). So would an open menu, and what it gives
        // the keys back to may be gone by then (B1835).
        self.leave_overlay(window, cx);
        if self.palette.is_some() {
            self.close_palette(window, cx);
        }
        self.close_layout_list(window, cx);
        self.freeze_reports = None;
        let from = self.layout.focused_panel();
        if let PanelKind::Search(..) = self.panel_kind(from) {
            self.set_search_scope(reach, cx);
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
            .filter(|_| reach == Reach::Room);
        // With no room in focus every room is searched.
        let reach = match (reach, room) {
            (Reach::Room, None) => Reach::Account,
            _ => reach,
        };
        let Some(facts) = self.search_facts(account, room) else {
            return;
        };
        self.search.opening = Some(reach);
        self.open_beside(from, facts, SidePlace::Beside, window, cx);
        self.reconcile_search(window, cx);
        self.search.opening = None;
        // One that was open already may look elsewhere.
        if self.search_reach(self.layout.focused_panel()) != Some(reach) {
            self.set_search_scope(reach, cx);
        }
        self.focus_search_field(window, cx);
    }

    /// How far search panel `panel` looks.
    fn search_reach(&self, panel: PanelId) -> Option<Reach> {
        self.search.panels.get(&panel.raw()).map(|s| s.reach)
    }

    /// How far search panel `panel` can look, from the nearest.
    fn search_reaches(&self, panel: PanelId) -> Vec<Reach> {
        let PanelKind::Search(_, room) = self.panel_kind(panel) else {
            return Vec::new();
        };
        let all = self.several_accounts() || self.search_reach(panel) == Some(Reach::All);
        room.map(|_| Reach::Room)
            .into_iter()
            .chain([Reach::Account])
            .chain(all.then_some(Reach::All))
            .collect()
    }

    /// Where each account of search panel `panel` looks: the room it was
    /// opened for, or every room.
    fn search_scope(&self, panel: PanelId) -> Option<SearchScope> {
        let PanelKind::Search(_, room) = self.panel_kind(panel) else {
            return None;
        };
        let reach = self.search_reach(panel)?;
        Some(
            room.filter(|_| reach == Reach::Room)
                .map_or(SearchScope::Account, SearchScope::Room),
        )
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
                        this.send_query(p, None, cx);
                    }
                });
            self.search.panels.insert(
                p,
                PanelState {
                    account,
                    reach: self.search.opening.unwrap_or(if room.is_some() {
                        Reach::Room
                    } else {
                        Reach::Account
                    }),
                    parts: Vec::new(),
                    input,
                    _changes: changes,
                    asked: 0,
                    typed: false,
                    narrows: false,
                    no_date: false,
                    shown: None,
                    lines: Vec::new(),
                    total: found_together(&[], 0),
                    numbers: HashMap::new(),
                    last_number: 0,
                    chosen: HashMap::new(),
                    selected: None,
                    depth: actions::Depth::default(),
                    list: ListState::new(0, ListAlignment::Top, px(OVERDRAW)),
                },
            );
            self.start_search(panel, cx);
        }
    }

    /// Forgets the searches of account `index`, which left the window, with
    /// the messages it found.
    pub(super) fn forget_search_account(&mut self, index: usize) {
        let about = self.tallest_result();
        let own: Vec<u64> = self
            .search
            .panels
            .iter()
            .filter(|(_, s)| s.account == index)
            .map(|(p, _)| *p)
            .collect();
        // The other accounts it asked go on, and need not search for it.
        self.end_searches(|p| !own.contains(&p));
        for state in self.search.panels.values_mut() {
            if state.parts.iter().any(|part| part.account == index) {
                state.take(about, |parts| parts.retain(|part| part.account != index));
            }
        }
    }

    /// Starts account `index`'s searches over with its actor, which is
    /// another than before, or the first of an account that was added. What
    /// was found stays until it answers.
    pub(super) fn searches_again(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        for panel in self.layout.panels() {
            let p = panel.raw();
            let Some(state) = self.search.panels.get_mut(&p) else {
                continue;
            };
            match state.parts.iter_mut().find(|part| part.account == index) {
                // The new actor knows nothing of the search before.
                Some(part) => part.search = 0,
                None if state.reach == Reach::All => {
                    let at = state.parts.partition_point(|part| part.account < index);
                    state.parts.insert(
                        at,
                        Part {
                            account: index,
                            search: 0,
                            results: None,
                        },
                    );
                }
                None => continue,
            }
            let typed = !state.input.read(cx).value().is_empty();
            self.start_part(panel, index, cx);
            if typed {
                self.send_query(p, Some(index), cx);
            }
        }
    }

    /// Notes that account `index` rests or stopped, so that no search waits
    /// for it, nor lists what it alone could open.
    pub(super) fn searches_stopped(&mut self, index: usize) {
        // Its next actor says anew where its fetching stands.
        self.search.fetching.remove(&index);
        let panels: Vec<u64> = self.search.panels.keys().copied().collect();
        for p in panels {
            self.search_part_gone(p, index);
        }
    }

    /// Forgets the state of every search panel `keep` does not hold, and
    /// ends its search.
    pub(super) fn end_searches(&mut self, keep: impl Fn(u64) -> bool) {
        let mut over = Vec::new();
        self.search.panels.retain(|raw, state| {
            let kept = keep(*raw);
            if !kept {
                over.append(&mut state.parts);
            }
            kept
        });
        self.close_parts(&over);
    }

    /// Ends the searches of `parts`.
    fn close_parts(&self, parts: &[Part]) {
        for part in parts.iter().filter(|part| part.search != 0) {
            // A stopped actor searches nothing any more.
            let _stopped = self.tell_search(
                part.account,
                SearchCommand::Close {
                    search: part.search,
                },
            );
        }
    }

    /// Tells `account` a command of a search; `false` where it is not
    /// connected.
    fn tell_search(&self, account: usize, command: SearchCommand) -> bool {
        self.accounts
            .get(account)
            .is_some_and(|m| m.handle.command(Command::Search(command)).is_ok())
    }

    /// Starts search panel `panel`'s search over where it looks now, in
    /// place of the one it had.
    fn start_search(&mut self, panel: PanelId, cx: &mut Context<'_, Self>) {
        let live = self.live_accounts();
        let Some(state) = self.search.panels.get_mut(&panel.raw()) else {
            return;
        };
        let accounts = if state.reach == Reach::All {
            live
        } else {
            vec![state.account]
        };
        let parts = accounts.iter().map(|account| Part {
            account: *account,
            search: 0,
            results: None,
        });
        let before = std::mem::replace(&mut state.parts, parts.collect());
        self.close_parts(&before);
        for account in accounts {
            self.start_part(panel, account, cx);
        }
    }

    /// Starts the search of `account` for search panel `panel`. One that is
    /// paused or stopped is asked again with the next query.
    fn start_part(&mut self, panel: PanelId, account: usize, cx: &mut Context<'_, Self>) {
        let Some(scope) = self.search_scope(panel) else {
            return;
        };
        self.search.last += 1;
        let search = self.search.last;
        let started = self.tell_search(account, SearchCommand::Open { search, scope });
        let part = self.search.panels.get_mut(&panel.raw()).and_then(|state| {
            let mut parts = state.parts.iter_mut();
            parts.find(|part| part.account == account)
        });
        if !started {
            self.search_part_gone(panel.raw(), account);
        } else if let Some(part) = part {
            part.search = search;
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Sends what stands in search panel `p`'s field to `only`, or to every
    /// account it asks, which is then a query of its own.
    fn send_query(&mut self, p: u64, only: Option<usize>, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.panel_numbered(p) else {
            return;
        };
        let Some(state) = self.search.panels.get_mut(&p) else {
            return;
        };
        let text = state.input.read(cx).value().to_string();
        let narrowing = narrowed(&text);
        if only.is_none() {
            state.asked += 1;
        }
        state.narrows = narrowing.narrows;
        state.no_date = narrowing.unread;
        state.typed =
            narrowing.narrows || narrowing.rest.iter().any(|code| *code != u32::from(' '));
        let asked = state.asked;
        let stretch = Some(labels::stretch(&narrowing));
        let asks: Vec<usize> = state
            .parts
            .iter()
            .map(|part| part.account)
            .filter(|account| only.is_none_or(|only| only == *account))
            .collect();
        for account in asks {
            let search = |this: &Self| {
                let state = this.search.panels.get(&p)?;
                let part = state.parts.iter().find(|part| part.account == account)?;
                Some(part.search).filter(|search| *search != 0)
            };
            if search(self).is_none() {
                self.start_part(panel, account, cx);
            }
            let Some(number) = search(self) else {
                continue;
            };
            let names = self.accounts.get(account).map_or_else(Vec::new, |model| {
                [model.shown_name(), model.drawn_name(), &model.label]
                    .into_iter()
                    .chain(model.marker.tag.as_deref())
                    .map(ToOwned::to_owned)
                    .collect()
            });
            let sent = self.tell_search(
                account,
                SearchCommand::Query {
                    search: number,
                    asked,
                    text: text.clone(),
                    bounds: Bounds { names, stretch },
                },
            );
            if !sent {
                self.search_part_gone(p, account);
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Notes that `account` stopped: search panel `p` asks it nothing until
    /// it runs again, and what it found is not listed any more.
    fn search_part_gone(&mut self, p: u64, account: usize) {
        let about = self.tallest_result();
        let asks = |state: &&mut PanelState| state.parts.iter().any(|part| part.account == account);
        if let Some(state) = self.search.panels.get_mut(&p).filter(asks) {
            state.take(about, |parts| {
                for part in parts.iter_mut().filter(|part| part.account == account) {
                    part.search = 0;
                    part.results = None;
                }
            });
        }
    }

    /// Takes the results `account`'s actor sent of a search, unless no panel
    /// that asks the account shows it any more. The selection stays on its
    /// message, and is dropped when the message is no longer found.
    pub(super) fn search_event(
        &mut self,
        account: usize,
        event: SearchEvent,
        cx: &mut Context<'_, Self>,
    ) {
        let SearchEvent::Results(results) = event;
        let about = self.tallest_result();
        let ours = |part: &Part| part.search == results.search && part.account == account;
        let Some(state) = self
            .search
            .panels
            .values_mut()
            .find(|s| s.parts.iter().any(ours))
        else {
            return;
        };
        let search = results.search;
        state.take(about, |parts| {
            if let Some(part) = parts.iter_mut().find(|part| part.search == search) {
                part.results = Some(results);
            }
        });
        self.data_revision += 1;
        cx.notify();
    }

    /// The focused search panel's state, or none, which the status line
    /// says.
    pub(super) fn focused_search(&mut self, cx: &mut Context<'_, Self>) -> Option<&mut PanelState> {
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
        let to = move_in(state.selected_at(), state.lines.len(), step);
        state.selected = to.and_then(|i| state.lines.get(i)).map(|l| l.number);
        if let Some(i) = to {
            super::timeline_list::reveal_row(&state.list, i);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `search::Select`: selects the result numbered `result`.
    /// `false` where the search no longer lists it.
    pub(super) fn select_found(&mut self, result: u64, cx: &mut Context<'_, Self>) -> bool {
        let Some(state) = self.focused_search(cx) else {
            return false;
        };
        let at = state.lines.iter().position(|l| l.number == result);
        if let Some(at) = at {
            state.selected = Some(result);
            super::timeline_list::reveal_row(&state.list, at);
            self.status = None;
        } else {
            self.status = Some("Refused: the search shows no such message".into());
        }
        self.data_revision += 1;
        cx.notify();
        at.is_some()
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
                self.send_query(panel, None, cx);
            }
        } else if state.selected.is_none() {
            self.step_search(Step::First, cx);
        }
        self.sync_focus(window, cx);
        cx.notify();
    }

    /// `search::ToggleScope`: the focused search looks further, or as near
    /// as it can again after the furthest.
    pub(super) fn toggle_search_scope(&mut self, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let Some(reach) = self.focused_search(cx).map(|s| s.reach) else {
            return;
        };
        let reaches = self.search_reaches(panel);
        let at = reaches.iter().position(|r| *r == reach);
        let next = at.and_then(|at| reaches.get(at + 1)).or(reaches.first());
        match next {
            Some(next) if *next != reach => self.set_search_scope(*next, cx),
            _ => {
                self.status = Some("This search looks in every room there is".into());
                cx.notify();
            }
        }
    }

    /// `search::SetScope`: has the focused search look in its room, its
    /// account or all accounts.
    pub(super) fn set_search_scope(&mut self, reach: Reach, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        if self.focused_search(cx).is_none() {
            return;
        }
        if !self.search_reaches(panel).contains(&reach) {
            self.status = Some(match reach {
                Reach::Room => "This search was opened for every room".into(),
                Reach::Account | Reach::All => "There is one account to search".into(),
            });
            cx.notify();
            return;
        }
        let p = panel.raw();
        let Some(state) = self.search.panels.get_mut(&p) else {
            return;
        };
        if state.reach == reach {
            return;
        }
        state.reach = reach;
        // The rows of the two have numbers of another kind.
        state.selected = None;
        state.chosen.clear();
        state.numbers.clear();
        self.status = None;
        self.start_search(panel, cx);
        let about = self.tallest_result();
        if let Some(state) = self.search.panels.get_mut(&p) {
            state.take(about, |_| {});
        }
        self.send_query(p, None, cx);
    }

    /// `search::LoadOlder`: has the account load older messages of the
    /// focused search's room, and search them too.
    pub(super) fn load_older_found(&mut self, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        if self.focused_search(cx).is_none() {
            return;
        }
        let Some(state) = self.search.panels.get(&panel.raw()) else {
            return;
        };
        match state.older() {
            Some(Older::Can | Older::Failed) => {
                let search = state.parts.first().map_or(0, |part| part.search);
                let account = state.account;
                let asked = self.tell_search(account, SearchCommand::Older { search });
                self.status = (!asked).then(|| "Refused: the account is paused or stopped".into());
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

    /// `search::NextAccount`: has the selected message open as the next of
    /// the accounts that found it.
    pub(super) fn next_search_account(&mut self, cx: &mut Context<'_, Self>) {
        let Some(state) = self.focused_search(cx) else {
            return;
        };
        let next = state.selected_line().map(|line| {
            let now = state.opens_as(line);
            let next = next_account(&line.accounts(), now).filter(|next| *next != now);
            (line.number, next)
        });
        let refused = match next {
            Some((number, Some(next))) => {
                state.chosen.insert(number, next);
                None
            }
            Some((_, None)) => Some("Refused: no other account of yours found it"),
            None => Some("Refused: no message selected"),
        };
        self.status = refused.map(Into::into);
        self.data_revision += 1;
        cx.notify();
    }

    /// `search::Open`: asks an account where the result named, or the
    /// selected one, is, and goes there. The account is the one at position
    /// `account`, or the one the result's outlined badge names.
    pub(super) fn open_found(
        &mut self,
        (result, account): (Option<u64>, Option<usize>),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel();
        if self.focused_search(cx).is_none() {
            return;
        }
        if let Some(result) = result
            && !self.select_found(result, cx)
        {
            // The status line says so; the message selected is another one.
            return;
        }
        let Some((state, line)) = self
            .search
            .panels
            .get(&panel.raw())
            .and_then(|s| Some((s, s.selected_line()?)))
        else {
            self.status = Some("Refused: select a message first".into());
            cx.notify();
            return;
        };
        let own = state.account;
        let account = match account {
            Some(place) => place.checked_sub(1),
            None => Some(state.opens_as(line)),
        };
        let found = account.and_then(|a| Some((a, state.found(line, a)?.hit)));
        let Some((account, hit)) = found else {
            self.status = Some("Refused: that account did not find the message".into());
            cx.notify();
            return;
        };
        let (done, answer) = locate_reply();
        if !self.tell_search(account, SearchCommand::Locate { hit, done }) {
            self.status = Some("Refused: the account is paused or stopped".into());
            cx.notify();
            return;
        }
        let at = self.panel_at(panel);
        cx.spawn_in(window, async move |this, cx| {
            let place = answer.await;
            let _updated = this.in_place(cx, |this, window, cx| {
                // The user went elsewhere while the answer was under way.
                if !this.shows(at)
                    || this.layout.focused_panel() != panel
                    || !matches!(this.panel_kind(panel), PanelKind::Search(of, _) if of == own)
                {
                    return;
                }
                match place {
                    Ok(Some((room, LinkedEvent::Row(row)))) => {
                        this.status = None;
                        this.show_room_later(account, room, window, cx);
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
                        this.status = Some("Refused: the account is paused or stopped".into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A search view's tab title.
    pub(super) fn search_title(&self, reader: Reader, panel: PanelId) -> String {
        let PanelKind::Search(account, room) = self.panel_kind(panel) else {
            return "Search".to_owned();
        };
        let reach = self.search_reach(panel);
        if reach == Some(Reach::All) {
            return "Search all accounts".to_owned();
        }
        self.accounts.get(account).map_or_else(
            || "Search".to_owned(),
            |a| match room.filter(|_| reach != Some(Reach::Account)) {
                Some(room) => format!("Search {} - {}", a.room_name(room), a.name(reader)),
                None => format!("Search every room - {}", a.name(reader)),
            },
        )
    }

    /// What a search view's tab says, whose avatar says the rest.
    pub(super) fn search_tab_text(&self, panel: PanelId) -> String {
        let PanelKind::Search(account, room) = self.panel_kind(panel) else {
            return "Search".to_owned();
        };
        let reach = self.search_reach(panel);
        let room = room
            .filter(|_| !matches!(reach, Some(Reach::Account | Reach::All)))
            .and_then(|room| Some(self.accounts.get(account)?.room_name(room)));
        match room {
            Some(room) => format!("Search \u{b7} {room}"),
            None if reach == Some(Reach::All) => "Search all accounts".to_owned(),
            None => "Search every room".to_owned(),
        }
    }

    /// Whether search panel `panel` looks through all accounts.
    pub(super) fn searches_all(&self, panel: PanelId) -> bool {
        self.search_reach(panel) == Some(Reach::All)
    }

    /// Whether search panel `p` has a message selected.
    pub(super) fn search_selected(&self, p: u64) -> bool {
        let state = self.search.panels.get(&p);
        state.is_some_and(|s| s.selected_at().is_some())
    }

    /// Whether another account found the selected message too.
    pub(super) fn search_has_others(&self, p: u64) -> bool {
        let state = self.search.panels.get(&p);
        state
            .and_then(PanelState::selected_line)
            .is_some_and(|line| line.ways.len() > 1)
    }

    /// Whether search panel `p` can be asked for older messages.
    pub(super) fn search_can_load(&self, p: u64) -> bool {
        let older = self.search.panels.get(&p).and_then(PanelState::older);
        matches!(older, Some(Older::Can | Older::Failed))
    }

    /// Whether search panel `panel` can look nearer or further than it does.
    pub(super) fn search_has_scopes(&self, panel: PanelId) -> bool {
        self.search_reaches(panel).len() > 1
    }

    /// [`TALLEST`] at the zoom in use.
    fn tallest_result(&self) -> Pixels {
        scaled(TALLEST).to_pixels(crate::theme::text_size(self.drawn_size))
    }

    /// Row `at` of the results of search panel `p`.
    fn found_row_at(&self, p: u64, at: usize) -> AnyElement {
        let row = self.search.panels.get(&p).and_then(|state| {
            let line = state.lines.get(at)?;
            let account = state.opens_as(line);
            Some((state, line, account, state.found(line, account)?))
        });
        let Some((state, line, account, found)) = row else {
            return div().into_any_element();
        };
        self.found_row((p, state), line, (account, found), at)
    }

    /// One message found, as the account it opens as found it: its sender,
    /// when it was sent, the accounts that found it in a search of all of
    /// them, its room where the search looks in every one, and the part of it
    /// the core picked.
    fn found_row(
        &self,
        (p, state): (u64, &PanelState),
        line: &Line,
        (account, found): (usize, &Found),
        at: usize,
    ) -> AnyElement {
        let t = &self.tokens;
        let number = line.number;
        let selected = state.selected == Some(number);
        let badges = state.reach == Reach::All && self.several_accounts();
        let name = |account: usize| {
            let model = self.accounts.get(account);
            model.map_or("", |model| model.name(Reader::Tree))
        };
        let through = badges.then(|| {
            let accounts: Vec<&str> = line.accounts().into_iter().map(name).collect();
            let opens = name(account);
            format!("with {}, opens as {opens}", accounts.join(" and "))
        });
        let room = (state.reach != Reach::Room)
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
            .chain(through)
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
            .id(SharedString::from(format!("search-{p}-{number}")))
            .role(Role::ListItem)
            .aria_label(label)
            .when(selected, StatefulInteractiveElement::aria_active_descendant)
            .aria_selected(selected)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(state.lines.len())
            .on_a11y_action(
                gpui::AccessibleAction::Click,
                crate::a11y::select_handler(Some(p), Box::new(actions::Select { result: number })),
            )
            .pressable(
                format!("kyubi.panel.{SEARCH_VIEW}.{p}.result.{number}"),
                crate::a11y::click_handler(
                    Some(p),
                    Box::new(actions::Open {
                        result: Some(number),
                        account: None,
                    }),
                ),
            )
            .cursor_pointer()
            .w_full()
            .px(scaled(6.))
            .py(spaced(5.))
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
                                let id = format!("search-{p}-{number}-time");
                                let when = muted(when).debug_selector(|| id.clone());
                                whole_time::timed(when, id.clone(), SENT, Some(found.time))
                            }))
                            .children(has.map(|has| muted(has.to_owned())))
                            .children(badges.then(|| {
                                // Beside the line of text, not on its
                                // baseline, and no taller than it.
                                div()
                                    .flex_none()
                                    .self_start()
                                    .h(scaled(18.))
                                    .flex()
                                    .items_center()
                                    .child(self.account_badges(
                                        (p, format!("search-{p}-{number}")),
                                        &format!("kyubi.panel.{SEARCH_VIEW}.{p}.result.{number}"),
                                        &line.accounts(),
                                        account,
                                        |account| {
                                            Box::new(actions::Open {
                                                result: Some(number),
                                                account: Some(account),
                                            })
                                        },
                                    ))
                            }))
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
    pub(super) fn render_search(&self, panel: PanelId, cx: &mut Context<'_, Self>) -> AnyElement {
        let t = &self.tokens;
        let p = panel.raw();
        let id = format!("kyubi.panel.{SEARCH_VIEW}.{p}");
        let Some(state) = self.search.panels.get(&p) else {
            return div().into_any_element();
        };
        let status = status_text(state);
        let in_vain = !state.searching() && state.shown.is_some() && state.total.most == 0;
        let hint: Option<String> = if state.no_date {
            Some(HINT_DATE.to_owned())
        } else if self.search_asks_depth(p) {
            // The question says enough at once.
            None
        } else if !state.typed {
            let accounts = state.reach == Reach::All && self.several_accounts();
            Some(if accounts {
                format!("{HINT} {HINT_ACCOUNTS}")
            } else {
                HINT.to_owned()
            })
        } else {
            (state.reach != Reach::Room && in_vain).then(|| HINT_FURTHER.to_owned())
        };
        let field = div()
            .key_context(if self.search_asks_depth(p) {
                "SearchField depth_asking"
            } else {
                "SearchField"
            })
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
            .border(OUTLINE)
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
        let scopes = self.render_search_scopes(panel, state.reach);
        let rows = list(
            state.list.clone(),
            cx.processor(move |this: &mut Self, at: usize, _window, _cx| this.found_row_at(p, at)),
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
                    .pb(spaced(4.))
                    .flex()
                    .flex_col()
                    .gap(scaled(6.))
                    .children(scopes)
                    .child(field),
            )
            .child(
                div()
                    .id(SharedString::from(format!("search-{p}-state")))
                    .role(Role::Status)
                    .aria_label(status.clone())
                    .accessibility_id(format!("{id}.state"))
                    .flex_none()
                    .px(scaled(12.))
                    .pb(spaced(6.))
                    .text_size(scaled(11.5))
                    .text_color(t.text_muted)
                    .child(status),
            )
            .children(self.render_search_here(p, state))
            .children(self.render_depth_question(p, state))
            .children(hint.map(|hint| {
                div()
                    .id(SharedString::from(format!("search-{p}-hint")))
                    .role(Role::Paragraph)
                    .aria_label(hint.clone())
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
                    .map(|d| {
                        // The question over it gives way to what is found.
                        if state.lines.is_empty() {
                            d.min_h_0()
                        } else {
                            d.min_h(scaled(2. * TALLEST))
                        }
                    })
                    .relative()
                    .overflow_hidden()
                    .child(rows)
                    .child(list_scroll_bar(&state.list, self.tallest_result())),
            )
            .children(self.render_older(p, state))
            .into_any_element()
    }

    /// The buttons that say how far search panel `panel` looks, `now` being
    /// the one that holds; none where there is but one.
    fn render_search_scopes(&self, panel: PanelId, now: Reach) -> Option<gpui::Stateful<Div>> {
        let t = &self.tokens;
        let p = panel.raw();
        let id = format!("kyubi.panel.{SEARCH_VIEW}.{p}.scope");
        let reaches = self.search_reaches(panel);
        let at = reaches.iter().position(|r| *r == now);
        let next = at
            .and_then(|at| reaches.get(at + 1))
            .or(reaches.first())
            .copied();
        let choice = |reach: Reach| {
            let (name, words, says) = match reach {
                Reach::Room => ("room", "This room", "Search only this room"),
                Reach::Account => (
                    "account",
                    "This account",
                    "Search every room of this account",
                ),
                Reach::All => ("all", "All accounts", "Search all your accounts"),
            };
            let chosen = reach == now;
            // The key goes on to the next, so that one's tooltip names it.
            let action: Box<dyn gpui::Action> = if Some(reach) == next {
                Box::new(actions::ToggleScope)
            } else {
                Box::new(actions::SetScope { scope: reach })
            };
            div()
                .id(SharedString::from(format!("search-{p}-scope-{name}")))
                .role(Role::RadioButton)
                .aria_label(words)
                .aria_toggled(chosen.into())
                .pressable(
                    format!("{id}.{name}"),
                    crate::a11y::click_handler(
                        Some(p),
                        Box::new(actions::SetScope { scope: reach }),
                    ),
                )
                .key_tipped(self.badge_tip(Words::say(says), Some(p), action))
                .cursor_pointer()
                .flex_none()
                .h(scaled(24.))
                .px(scaled(9.))
                .flex()
                .items_center()
                .rounded(RADIUS_CONTROL)
                .text_size(scaled(12.))
                .map(|d| {
                    if chosen {
                        d.bg(t.selection)
                    } else {
                        d.text_color(t.text_muted).hover(|d| d.bg(t.hover))
                    }
                })
                .child(words)
        };
        (reaches.len() > 1).then(|| {
            div()
                .id(SharedString::from(format!("search-{p}-scopes")))
                .role(Role::RadioGroup)
                .aria_label("Where to search")
                .accessibility_id(id.clone())
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(scaled(3.))
                .children(reaches.into_iter().map(choice))
        })
    }

    /// The foot of a search of one room: the button that loads older
    /// messages, or why there is none.
    fn render_older(&self, p: u64, state: &PanelState) -> Option<AnyElement> {
        let t = &self.tokens;
        let (text, press) = match state.older()? {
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
            .border_t(OUTLINE)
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
        let scope = self.search_scope(panel)?;
        let state = self.search.panels.get(&panel.raw())?;
        let account = state.account;
        let model = self.accounts.get(account)?;
        let room = match scope {
            SearchScope::Room(room) => Some(room),
            SearchScope::Account => None,
        };
        let through = state.through();
        Some(ModelSnap::Search {
            account: account + 1,
            account_label: model.label.clone(),
            scope: match state.reach {
                Reach::Room => "room",
                Reach::Account => "account",
                Reach::All => "all",
            },
            left_out: state.left_out(),
            room: room.map(|r| r.0),
            room_name: room.map(|r| model.room_name(r)),
            query: state.input.read(cx).value().to_string(),
            state: if through.failed > 0 {
                "failed"
            } else if state.searching() {
                "searching"
            } else {
                "shown"
            },
            found: state.total.most,
            exact: state.total.exact,
            looked: through.looked,
            unreadable: through.unreadable,
            here: search_history::here_text(&self.accounts, state),
            asks_depth: self
                .search_asks_depth(panel.raw())
                .then(|| search_history::value(state.depth)),
            older: match state.older() {
                None | Some(Older::Never) => "never",
                Some(Older::Can) => "can",
                Some(Older::Loading) => "loading",
                Some(Older::Failed) => "failed",
                Some(Older::Start) => "start",
            },
            results: state
                .lines
                .iter()
                .filter_map(|line| {
                    let opens = state.opens_as(line);
                    Some((line, opens, state.found(line, opens)?))
                })
                .map(|(line, opens, f)| FoundSnap {
                    result: line.number,
                    accounts: line.accounts().iter().map(|a| a + 1).collect(),
                    opens_as: opens + 1,
                    room: f.room.0,
                    sender: f.sender.display_name().map(ToOwned::to_owned),
                    time: f.time,
                    has: f.has.map(Has::name),
                    text: f.text.clone(),
                })
                .collect(),
            selected: state.selected_line().map(|line| line.number),
        })
    }
}

/// What a result's label says of a sender without a display name: no label
/// carries a user ID (D25).
const UNNAMED: &str = "Somebody without a display name";
