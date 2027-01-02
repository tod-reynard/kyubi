// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the search view says of messages that are not on this computer
//! ([D893](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Search](../../../../docs/ui-and-keyboard.md#search)).
//!
//! An account's actor fetches old messages in the background, as far back as
//! `messages.search.history` says (`account/history.rs`). While that is `ask`, nothing
//! is fetched, and the search view asks, once for the whole profile: the
//! answer goes to the profile's settings (`search::StartFetching`). It asks
//! beside the search and holds none up.
//!
//! Under what was found, the view says since when nothing is missing in the
//! rooms looked through, which the accounts' indexes know (HF-9), and which
//! rooms that is not said of. While old messages are being fetched, a button
//! there leads to that among the tasks.

use gpui::{
    AnyElement, BorrowAppContext as _, Context, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, div,
};
use kyubi_core::account_state::AccountState;
use kyubi_core::history::{Cover, covers_all};
use kyubi_matrix::account::history::HistoryStands;
use kyubi_matrix::account::search::Reaches;
use kyubi_settings::edit::EditOp;
use kyubi_settings::groups;
use kyubi_settings::store::{Context as SettingsContext, Place, Settings};
use kyubi_settings::write::{Edit, Target};

use super::questions::Answer;
use super::search::actions::{Depth, NextDepth, PickDepth, Reach, StartFetching};
use super::search::{PanelState, SEARCH_VIEW, counted};
use super::status::StatusLine;
use super::{Workspace, labels, tasks, zoom};
use crate::accounts::AccountModel;
use crate::settings::SettingsGlobal;
use crate::theme::{scaled, spaced};

/// The setting the question's answer goes to.
const HISTORY: &str = "messages.search.history";

/// The answers, from the most to the least.
const DEPTHS: [Depth; 5] = [
    Depth::Everything,
    Depth::Years5,
    Depth::Year1,
    Depth::Days90,
    Depth::Arriving,
];

const TITLE: &str = "How far back should Kyubi fetch messages?";

const WHY: &str = "Kyubi can only search messages that are on this computer. It can fetch older \
                   ones from the servers of this profile's accounts in the background and keep \
                   them encrypted here. The servers see that their history is fetched, but never \
                   what you search for.";

const LATER: &str = "You can change this for each account and room in the settings.";

/// The setting's value for `depth`.
pub(super) const fn value(depth: Depth) -> &'static str {
    match depth {
        Depth::Everything => "everything",
        Depth::Years5 => "5-years",
        Depth::Year1 => "1-year",
        Depth::Days90 => "90-days",
        Depth::Arriving => "arriving",
    }
}

/// An answer, and what is to be known of it.
const fn words(depth: Depth) -> (&'static str, &'static str) {
    match depth {
        Depth::Everything => (
            "Everything",
            "Suggested. Takes hours for a large account, and carries on by itself.",
        ),
        Depth::Years5 => ("5 years", ""),
        Depth::Year1 => ("1 year", ""),
        Depth::Days90 => ("90 days", ""),
        Depth::Arriving => (
            "Only what arrives",
            "Fetches nothing older, only what came while Kyubi was not connected.",
        ),
    }
}

/// The accounts for which nobody chose how far back to fetch. One whose
/// settings cannot be read is not among them: nothing is asked for its sake.
pub(super) fn undecided(accounts: &[AccountModel], settings: &Settings) -> Vec<usize> {
    let asks = |model: &AccountModel| {
        let account = model.acct.to_string();
        let context = SettingsContext::Account {
            account: &account,
            place: Place::Account,
        };
        let stack = settings.stack(&context).ok()?;
        let search = stack.group::<groups::Search>().ok()?;
        Some(search.history == groups::SearchHistory::Ask)
    };
    let known = accounts.iter().enumerate().filter(|(_, m)| !m.removed);
    known
        .filter(|(_, model)| asks(model).unwrap_or(false))
        .map(|(index, _)| index)
        .collect()
}

/// What the accounts hold of the rooms they looked through, together.
#[derive(Default)]
struct Held {
    /// Whether one of them is not connected: more may have been sent since.
    behind: bool,
    covers: Vec<Cover>,
    unknown: bool,
    rooms: usize,
    off: usize,
    given_up: usize,
}

impl Held {
    fn add(mut self, reaches: &Reaches) -> Self {
        match reaches.cover {
            Some(cover) => self.covers.push(cover),
            None => self.unknown = true,
        }
        self.rooms = self.rooms.saturating_add(reaches.rooms);
        self.off = self.off.saturating_add(reaches.off);
        self.given_up = self.given_up.saturating_add(reaches.given_up);
        self
    }

    /// Since when nothing is missing, in words; none where that is not known
    /// or there is no room to say it of.
    fn whole(&self) -> Option<String> {
        if self.unknown || self.rooms == 0 {
            return None;
        }
        let until = if self.behind {
            " up to the last connection"
        } else {
            ""
        };
        match covers_all(&self.covers) {
            Cover::Whole => Some(format!("Nothing is missing{until}")),
            Cover::Since(ms) => {
                labels::moment(ms).map(|since| format!("Nothing is missing since {since}{until}"))
            }
        }
    }

    /// The rooms that is not said of.
    fn apart(&self) -> Option<String> {
        let rooms = |count: usize, what: &str| {
            (count > 0).then(|| format!("{} {what}", counted(count, "room", "rooms")))
        };
        let off = rooms(self.off, "that the settings leave out");
        let given_up = rooms(self.given_up, "whose server gives no older messages");
        let all: Vec<String> = off.into_iter().chain(given_up).collect();
        (!all.is_empty()).then(|| all.join(" and "))
    }
}

/// What the search says of messages that are not here; nothing before all
/// that is here was looked through.
pub(super) fn here_text(accounts: &[AccountModel], state: &PanelState) -> Option<String> {
    if state.searching() || state.answers().any(|(_, results)| results.failed) {
        return None;
    }
    let held = state
        .answers()
        .filter_map(|(_, results)| results.reaches.as_ref())
        .fold(Held::default(), Held::add);
    let connected = |account: usize| {
        let model = accounts.get(account);
        model.is_some_and(|model| model.state == AccountState::Syncing)
    };
    let held = Held {
        behind: !state.parts.iter().all(|part| connected(part.account)),
        ..held
    };
    if state.reach == Reach::Room {
        return if held.off > 0 {
            Some("Nothing of this room is kept for the search, as its settings say".to_owned())
        } else if held.given_up > 0 {
            Some("The server gives no older messages of this room".to_owned())
        } else {
            held.whole()
        };
    }
    match (held.whole(), held.apart()) {
        (Some(whole), Some(apart)) => Some(format!("{whole}, except in {apart}")),
        (Some(whole), None) => Some(whole),
        (None, Some(apart)) => Some(format!("Not all is here of {apart}")),
        (None, None) => None,
    }
}

impl Workspace {
    /// Takes in where the fetching of `account`'s old messages stands.
    pub(super) fn search_history_event(
        &mut self,
        account: usize,
        stands: HistoryStands,
        cx: &mut Context<'_, Self>,
    ) {
        self.search.fetching.insert(account, stands);
        self.data_revision += 1;
        cx.notify();
    }

    /// Whether search panel `p` asks how far back to fetch: one of the
    /// accounts it searches has nothing chosen.
    pub(super) fn search_asks_depth(&self, p: u64) -> bool {
        self.search.panels.get(&p).is_some_and(|state| {
            let mut parts = state.parts.iter();
            parts.any(|part| self.search.asks.contains(&part.account))
        })
    }

    /// `search::PickDepth` and `NextDepth`: picks the answer named, or the
    /// one after the one picked.
    pub(super) fn pick_search_depth(&mut self, depth: Option<Depth>, cx: &mut Context<'_, Self>) {
        if !self.search_asks_here(cx) {
            return;
        }
        if let Some(state) = self.focused_search(cx) {
            let after = |now: Depth| {
                let at = DEPTHS.iter().position(|depth| *depth == now)?;
                DEPTHS.get(at + 1).copied()
            };
            state.depth = depth.unwrap_or_else(|| after(state.depth).unwrap_or_default());
        }
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// Whether the focused panel asks, or else the status line says that it
    /// does not.
    fn search_asks_here(&mut self, cx: &mut Context<'_, Self>) -> bool {
        let asks = self.search_asks_depth(self.layout.focused_panel().raw());
        if !asks {
            self.refuse(
                "Refused: no search here asks how far back to fetch messages",
                cx,
            );
        }
        asks
    }

    /// `search::StartFetching`: writes the answer picked to the profile's
    /// settings, which each of its accounts then reads (D893).
    pub(super) fn start_fetching(&mut self, cx: &mut Context<'_, Self>) {
        if !self.search_asks_here(cx) || !cx.has_global::<SettingsGlobal>() {
            return;
        }
        let Some((depth, account)) = self.focused_search(cx).map(|s| (s.depth, s.account)) else {
            return;
        };
        let Some(profile) = self.accounts.get(account).map(|m| m.profile.clone()) else {
            return;
        };
        let holder = zoom::held_by(&cx.global::<SettingsGlobal>().0, &profile, HISTORY);
        if let Some(holder) = holder {
            self.refuse(format!("Refused: {holder} holds {HISTORY}"), cx);
            return;
        }
        let edit = Edit {
            target: Target::Profile(profile),
            condition: None,
            key: HISTORY.to_owned(),
            op: EditOp::Set(serde_json::Value::from(value(depth))),
        };
        let written = cx.update_global::<SettingsGlobal, _>(|settings, _| settings.0.write(&edit));
        self.status = if let Err(error) = written {
            Some(StatusLine::failed(format!(
                "{HISTORY} was not saved: {error}"
            )))
        } else {
            // The accounts begin when they have read it.
            self.settings_written_elsewhere(cx);
            let asks = self.search_asks_depth(self.layout.focused_panel().raw());
            asks.then(|| {
                format!("{HISTORY} is saved, but a narrower setting still says to ask").into()
            })
        };
        self.data_revision += 1;
        cx.notify();
    }

    /// What the view says of messages that are not here, and the button that
    /// leads to the task of an account whose old ones are fetched.
    pub(super) fn render_search_here(&self, p: u64, state: &PanelState) -> Option<AnyElement> {
        let t = &self.tokens;
        let id = format!("kyubi.panel.{SEARCH_VIEW}.{p}.here");
        let here = here_text(&self.accounts, state);
        let fetching = self.fetching_words(state);
        if here.is_none() && fetching.is_none() {
            return None;
        }
        let said = here.map(|here| {
            div()
                .id(SharedString::from(id.clone()))
                .role(Role::Status)
                .aria_label(here.clone())
                .accessibility_id(id.clone())
                .min_w_0()
                .text_size(scaled(11.5))
                .text_color(t.text_muted)
                .child(here)
        });
        let button = fetching.map(|(words, account)| {
            // Its task is not listed in its first seconds.
            let task = self.fetching_task(account);
            let select = task.map(|task| tasks::actions::Select { task, step: None });
            let select = select.map(|select| Box::new(select) as Box<dyn gpui::Action>);
            let open: Box<dyn gpui::Action> = Box::new(tasks::actions::Open);
            let actions = select.into_iter().chain([open]).collect();
            self.text_button_for(p, format!("{id}.tasks"), words, false, actions)
        });
        let row = div()
            .flex_none()
            .px(scaled(12.))
            .pb(spaced(6.))
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(scaled(8.))
            .children(said)
            .children(button);
        Some(row.into_any_element())
    }

    /// What is said of the fetching for the accounts the panel searches, and
    /// the first of them it is true of.
    fn fetching_words(&self, state: &PanelState) -> Option<(&'static str, usize)> {
        let said = [
            (HistoryStands::Fetches, "Fetching older messages"),
            (HistoryStands::Full, "No space left for older messages"),
            (HistoryStands::Trimmed, "No space left for older messages"),
            (HistoryStands::Paused, "Fetching older messages is paused"),
        ];
        said.into_iter().find_map(|(stands, words)| {
            let mut accounts = state.parts.iter().map(|part| part.account);
            let first = accounts.find(|at| self.search.fetching.get(at) == Some(&stands));
            first.map(|account| (words, account))
        })
    }

    /// The question how far back to fetch old messages.
    pub(super) fn render_depth_question(&self, p: u64, state: &PanelState) -> Option<AnyElement> {
        if !self.search_asks_depth(p) {
            return None;
        }
        let id = format!("kyubi.panel.{SEARCH_VIEW}.{p}.depth");
        let at = DEPTHS.iter().position(|depth| *depth == state.depth);
        let next = at.map_or(0, |at| (at + 1) % DEPTHS.len());
        let choices = DEPTHS.iter().enumerate().map(|(place, depth)| {
            self.choice(
                p,
                format!("{id}.{}", value(*depth)),
                words(*depth),
                *depth == state.depth,
                PickDepth { depth: *depth },
                (place == next).then_some(&NextDepth as &dyn gpui::Action),
            )
        });
        let choices = div()
            .id(SharedString::from(format!("{id}.choices")))
            .role(Role::RadioGroup)
            .aria_label(TITLE)
            .accessibility_id(format!("{id}.choices"))
            .flex()
            .flex_col()
            .children(choices);
        let start = if state.depth == Depth::Arriving {
            "Search what is here"
        } else {
            "Start fetching"
        };
        let start = Answer::strong("start", start.to_owned(), StartFetching);
        let card = self
            .question(Role::Group, &id, TITLE.to_owned())
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_size(scaled(13.))
                    .child(TITLE),
            )
            .child(self.question_note(WHY))
            .child(choices)
            .child(self.answers(p, &id, vec![start], &[]))
            .child(self.question_note(LATER));
        // Taller than a small panel leaves room for, it scrolls.
        let scrolls = div()
            .id(SharedString::from(format!("{id}.scroll")))
            .flex_shrink(1.)
            .min_h_0()
            .px(scaled(8.))
            .overflow_y_scroll()
            .child(card);
        Some(scrolls.into_any_element())
    }
}
