// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The profile switcher (D240;
//! [ui-and-keyboard.md, Profiles in the window](../../../../docs/ui-and-keyboard.md#profiles-in-the-window)):
//! every profile with what it is doing, filtered as typed, to show, connect,
//! rename or disconnect one, or to make a new one. It shares the palette's
//! keys, and the core's `kyubi_core::keys::rank` orders what fits the query
//! (KT-23 to KT-27). While no profile is connected it fills the window and
//! does not close.
//!
//! A row says how many accounts choosing it connects, because nothing else
//! tells the user that choosing it reaches a server. Its accessibility ID
//! has the profile's number and never its name.

use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable as _, FontWeight, IntoElement,
    ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, WeakEntity, Window, div, prelude::*, px,
};
use gpui_base::input::{Input, InputAccessibility, InputEvent, InputState};
use kyubi_core::settings::DEFAULT_PROFILE;

use kyubi_matrix::storage::AcctId;

use super::work::{Fate, Keys, Leaving, LeavingRow};
use super::{ProfileRow, ProfileState, Stage};
use crate::a11y::Pressable as _;
use crate::actions::{self, profile};
use crate::assets::{Icon, icon};
use crate::emoji::faces::EmojiFaces as _;
use crate::live_region;
use crate::palette::fold;
use crate::theme::{
    OUTLINE, PILL, RADIUS_CONTROL, RADIUS_OVERLAY, Tokens, row_height, scaled, spaced,
};

/// The height of a row.
fn entry_height() -> f32 {
    row_height(44., 34.)
}

/// What the switcher is asking for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Asking {
    /// Which profile.
    Which,
    /// What to call a new one.
    NewLabel,
    /// What to call this one, by its name.
    LabelOf(String),
    /// Which profile an account moves to.
    MoveTo(Moving),
    /// What to call the new one an account moves to.
    NewFor(Moving),
    /// What becomes of the accounts of a profile that is to be deleted.
    Delete(Leaves),
    /// What becomes of one of them.
    Fate(Leaves, AcctId, Moving),
    /// Whether to disconnect others for one that never runs with them (D596).
    Part(Part),
    /// Whether to leave out the rest of a wait.
    Now(Part),
}

/// The profile a deletion is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Leaves {
    /// Its name.
    pub name: String,
    /// What it is called.
    pub title: String,
}

/// A profile that is to be connected, and those it never runs together with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Part {
    /// The profile's name.
    pub name: String,
    /// What it is called.
    pub title: String,
    /// The names of the others that run.
    pub others: Vec<String>,
    /// What they are called, in one phrase.
    pub titles: String,
    /// Whether one of them is still to be disconnected, and is not
    /// disconnecting already.
    pub disconnects: bool,
    /// Between how many and how many minutes it waits.
    pub minutes: (u32, u32),
}

impl Part {
    /// What the button does that goes on.
    fn yes(&self, now: bool) -> String {
        match (now, self.disconnects) {
            (true, _) => format!("Connect {} now", self.title),
            (false, true) => format!("Disconnect {} and wait", self.titles),
            (false, false) => "Wait and connect".to_owned(),
        }
    }

    /// What the question says.
    fn says(&self, now: bool) -> String {
        let (title, titles) = (&self.title, &self.titles);
        if now {
            return format!(
                "The wait keeps {title} from connecting right after the profile it never runs \
                 together with. Without it, whoever sees both can tell more easily that they \
                 belong together."
            );
        }
        let how = if self.disconnects {
            format!("Kyubi disconnects {titles}")
        } else {
            format!("{titles} is still disconnecting. Kyubi")
        };
        let (from, to) = self.minutes;
        let (from, to) = (from.min(to), from.max(to));
        let wait = match (from, to) {
            (1, 1) => "a minute".to_owned(),
            _ if from == to => format!("{from} minutes"),
            _ => format!("a random time between {from} and {to} minutes"),
        };
        let waits = if self.disconnects {
            ", waits"
        } else {
            " waits"
        };
        format!(
            "Your settings say that {title} never runs together with {titles}. {how}{waits} \
             {wait} and then connects {title}. Whoever sees both still sees that one goes when \
             the other comes."
        )
    }
}

/// The account a move is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Moving {
    /// Its number from 1: in the profile shown, or in the list of a profile
    /// that is to be deleted.
    pub account: usize,
    /// What the user calls it.
    pub drawn: String,
    /// What accessible labels call it.
    pub label: String,
}

impl Asking {
    /// Whether something is listed, rather than a name asked for.
    const fn lists(&self) -> bool {
        self.lists_profiles() || matches!(self, Self::Delete(_))
    }

    /// Whether the profiles are listed.
    const fn lists_profiles(&self) -> bool {
        matches!(self, Self::Which | Self::MoveTo(_) | Self::Fate(..))
    }

    /// Whether the profiles are listed for an account to move to.
    const fn moves(&self) -> bool {
        matches!(self, Self::MoveTo(_) | Self::Fate(..))
    }

    /// The question it asks, which is answered with yes or no, and whether
    /// that is to connect at once.
    const fn question(&self) -> Option<(&Part, bool)> {
        match self {
            Self::Part(part) => Some((part, false)),
            Self::Now(part) => Some((part, true)),
            _ => None,
        }
    }

    /// The heading, drawn and as the accessibility tree has it.
    fn title(&self) -> (String, String) {
        match self {
            Self::Which => ("Profiles".to_owned(), "Profiles".to_owned()),
            Self::NewLabel => ("New profile".to_owned(), "New profile".to_owned()),
            Self::LabelOf(_) => ("Rename profile".to_owned(), "Rename profile".to_owned()),
            Self::MoveTo(who) => (
                format!("Move {} to", who.drawn),
                format!("Move {} to", who.label),
            ),
            Self::NewFor(who) => (
                format!("Move {} to a new profile", who.drawn),
                format!("Move {} to a new profile", who.label),
            ),
            Self::Delete(of) => (
                format!("Delete {}", of.title),
                format!("Delete {}", of.title),
            ),
            Self::Fate(_, _, who) => (
                format!("What happens to {}", who.drawn),
                format!("What happens to {}", who.label),
            ),
            Self::Part(part) | Self::Now(part) => {
                let title = format!("Connect {}", part.title);
                (title.clone(), title)
            }
        }
    }
}

/// The open switcher.
pub(crate) struct Switcher {
    stage: WeakEntity<Stage>,
    asking: Asking,
    /// Whether the form was opened from the list, which it goes back to.
    from_list: bool,
    /// Whether no profile is connected: the switcher is all there is.
    resting: bool,
    input: Entity<InputState>,
    /// The focus of a question, which has no field.
    question: FocusHandle,
    rows: Vec<ProfileRow>,
    /// The profile to be deleted, with its accounts, while it is asked about.
    leaving: Option<Leaving>,
    /// Places in `rows`, or among the accounts that are listed, in the core's
    /// order for the query.
    order: Vec<usize>,
    /// The place in `order` of the row `enter` chooses; one past its end is
    /// the last row, such as "New profile".
    selected: usize,
    /// What the last choice led to, and whether it was refused or failed.
    answer: Option<(SharedString, bool)>,
    tokens: Tokens,
    _subscription: Subscription,
}

/// The profile's label in the colour of its name, which a new label does not
/// change: tinted and framed as the mark of an encrypted room is (D494).
pub(crate) fn tag(t: &Tokens, name: &str, title: &str) -> gpui::Div {
    let colour = t.hashed(kyubi_matrix::account::avatars::seed(name));
    div()
        .h(scaled(21.))
        .min_w_0()
        .max_w_full()
        .px(scaled(8.))
        .flex()
        .flex_row()
        .items_center()
        .rounded(RADIUS_CONTROL)
        .border(OUTLINE)
        .border_color(t.faint(colour, 0.45))
        .bg(colour.opacity(0.1))
        .text_color(colour)
        .text_size(scaled(12.))
        .font_weight(FontWeight::MEDIUM)
        .child(
            div()
                .min_w_0()
                .truncate()
                .child(crate::emoji::text(title.to_owned())),
        )
}

/// `n` accounts, in words.
fn accounts(n: usize) -> String {
    match n {
        0 => "no accounts".to_owned(),
        1 => "1 account".to_owned(),
        n => format!("{n} accounts"),
    }
}

/// What a row says beside the profile's label.
/// While an account is to move there, nothing about what showing it would do.
fn says(row: &ProfileRow, moving: bool) -> String {
    if let Some(work) = row.work {
        return work.to_owned();
    }
    let what = match row.state {
        ProfileState::Shown => format!("Shown, {}", accounts(row.accounts)),
        ProfileState::Background => format!("Connected, {}", accounts(row.accounts)),
        ProfileState::Stopping => "Disconnecting".to_owned(),
        ProfileState::Inactive if row.accounts == 0 => "No accounts yet".to_owned(),
        ProfileState::Inactive if moving => {
            format!("Not connected, {}", accounts(row.accounts))
        }
        ProfileState::Inactive => format!("Connects {}", accounts(row.accounts)),
        ProfileState::Waiting(wait) => wait.says(),
    };
    match row.shares_address_with.as_deref().filter(|_| !moving) {
        Some(other) => format!("{what}. Same internet address as {other}"),
        None => what,
    }
}

/// What a row says to a screen reader: its name, then what the row shows.
fn spoken(row: &ProfileRow, moving: bool) -> String {
    let unread = row.mentions.filter(|n| *n > 0);
    let unread = unread.map_or_else(String::new, |n| format!(". {n} unread mentions"));
    format!("{}. {}{unread}", row.title, says(row, moving))
}

/// What an account's row says will become of it.
fn becomes(row: &LeavingRow, rows: &[ProfileRow]) -> String {
    match &row.fate {
        _ if row.going => "Being signed out and removed".to_owned(),
        Some(Fate::Remove) if row.gone => "Signed out and removed".to_owned(),
        None => "Choose what happens to it".to_owned(),
        Some(Fate::Move(to)) => {
            let to = rows.iter().find(|row| row.name == *to);
            format!(
                "Moves to {}",
                to.map_or("a profile that is gone", |row| &row.title)
            )
        }
        Some(Fate::Remove) => match row.keys {
            Keys::Reading => "Signed out and removed. Checking its keys".to_owned(),
            Keys::Safe => "Signed out and removed from this computer".to_owned(),
            Keys::AtStake => "Signed out and removed. Its encrypted history may be lost".to_owned(),
        },
    }
}

/// The row after the others.
struct Last {
    /// Its accessibility ID after `kyubi.switcher.`, and its element's after
    /// `switcher-`.
    id: &'static str,
    label: SharedString,
    icon: Icon,
    /// Whether it takes something away for good.
    danger: bool,
}

impl Last {
    /// The answer to the warning that keys may be lost.
    fn lose() -> Self {
        Self {
            id: "lose_history",
            label: "Delete profile and lose that history".into(),
            icon: Icon::Trash,
            danger: true,
        }
    }
}

impl Switcher {
    pub(super) fn new(
        stage: WeakEntity<Stage>,
        asking: Asking,
        resting: bool,
        (rows, leaving): (Vec<ProfileRow>, Option<Leaving>),
        tokens: Tokens,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        let subscription = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.answer = None;
                this.refilter(cx);
            }
        });
        let mut this = Self {
            stage,
            asking: Asking::Which,
            from_list: false,
            resting,
            input,
            question: cx.focus_handle(),
            rows,
            leaving,
            order: Vec::new(),
            selected: 0,
            answer: None,
            tokens,
            _subscription: subscription,
        };
        this.ask(asking, "", window, cx);
        this
    }

    /// What it is asking for.
    pub(crate) fn asking(&self) -> &Asking {
        &self.asking
    }

    /// Whether it is all the window shows.
    pub(crate) const fn resting(&self) -> bool {
        self.resting
    }

    /// The selected row's profile, by number, or the selected account of one
    /// that is to be deleted, from 1; none for the last row.
    pub(crate) fn selected(&self) -> Option<u32> {
        if matches!(self.asking, Asking::Delete(_)) {
            let at = self.order.get(self.selected)?.checked_add(1)?;
            return u32::try_from(at).ok();
        }
        self.selected_row().map(|row| row.number)
    }

    /// The row after the others.
    fn last(&self) -> Last {
        match &self.asking {
            Asking::Delete(_) => Last {
                id: "delete",
                label: "Delete profile".into(),
                icon: Icon::Trash,
                danger: true,
            },
            Asking::Fate(of, ..) if self.connected(&of.name) => Last {
                id: "remove",
                label: "Sign out and remove".into(),
                icon: Icon::Trash,
                danger: true,
            },
            Asking::Fate(of, ..) => Last {
                id: "remove",
                label: format!("Connect {} to sign it out", of.title).into(),
                icon: Icon::Plus,
                danger: false,
            },
            _ => Last {
                id: "new",
                label: "New profile".into(),
                icon: Icon::Plus,
                danger: false,
            },
        }
    }

    /// Whether the switcher asks whether accounts may lose their keys.
    fn warns(&self) -> bool {
        matches!(self.asking, Asking::Delete(_))
            && self
                .leaving
                .as_ref()
                .is_some_and(|l| l.warned && !l.running)
    }

    /// How many rows stand after the profiles or accounts.
    fn rows_after(&self) -> usize {
        1 + usize::from(self.warns())
    }

    /// Has the profile deleted, with `confirmed` although accounts may lose
    /// their keys.
    fn go(&self, confirmed: bool, window: &Window, cx: &mut Context<'_, Self>) {
        self.to_stage(window, cx, move |stage, window, cx| {
            stage.go(confirmed, window, cx);
        });
    }

    fn connected(&self, name: &str) -> bool {
        let row = self.rows.iter().find(|row| row.name == name);
        row.is_some_and(|row| matches!(row.state, ProfileState::Shown | ProfileState::Background))
    }

    /// The accounts of the profile to be deleted.
    fn accounts(&self) -> &[LeavingRow] {
        let rows = self.leaving.as_ref().and_then(|l| l.rows.as_deref());
        rows.unwrap_or_default()
    }

    /// Asks for something else, with `typed` in the field.
    fn ask(
        &mut self,
        asking: Asking,
        typed: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (label, hint, typed) = match &asking {
            Asking::Which | Asking::MoveTo(_) | Asking::Fate(..) => {
                ("Filter profiles", "Find a profile", String::new())
            }
            Asking::Delete(_) => ("Filter accounts", "Find an account", String::new()),
            Asking::NewLabel | Asking::NewFor(_) => {
                ("New profile's name", "Name", typed.to_owned())
            }
            Asking::Part(_) | Asking::Now(_) => ("", "", String::new()),
            Asking::LabelOf(name) => {
                let now = self.rows.iter().find(|row| row.name == *name);
                (
                    "Profile's name",
                    "Name",
                    now.map_or_else(String::new, |row| row.title.clone()),
                )
            }
        };
        self.input.update(cx, |state, cx| {
            state.set_placeholder(hint, window, cx);
            state.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput))
                    .with_label(Some(label.into()))
                    .with_placeholder(Some(hint.into()))
                    .with_accessibility_id(Some("kyubi.switcher.query".into())),
            );
            state.set_value(typed, window, cx);
        });
        self.asking = asking;
        self.answer = None;
        self.refilter(cx);
    }

    /// Whether it asks about a deletion.
    pub(super) const fn asks_to_delete(&self) -> bool {
        matches!(self.asking, Asking::Delete(_) | Asking::Fate(..))
    }

    /// Puts focus in the field, or on the question.
    pub(super) fn focus(&self, window: &mut Window, cx: &mut App) {
        let handle = self.focus_handle(cx);
        window.focus(&handle, cx);
    }

    /// Says what the last choice led to: `bad` where it was refused or
    /// failed.
    pub(super) fn answer(&mut self, says: SharedString, bad: bool, cx: &mut Context<'_, Self>) {
        self.answer = Some((says, bad));
        cx.notify();
    }

    fn refilter(&mut self, cx: &mut Context<'_, Self>) {
        let query = if self.asking.lists() {
            fold(&self.input.read(cx).value())
        } else {
            Vec::new()
        };
        let folded: Vec<Vec<u32>> = if matches!(self.asking, Asking::Delete(_)) {
            self.accounts().iter().map(|row| fold(&row.drawn)).collect()
        } else {
            self.rows.iter().map(|row| fold(&row.title)).collect()
        };
        self.order = crate::matching::best(&query, &folded);
        // An account does not move to where it is.
        if matches!(self.asking, Asking::MoveTo(_)) {
            let rows = &self.rows;
            self.order.retain(|i| {
                rows.get(*i)
                    .is_some_and(|row| row.state != ProfileState::Shown)
            });
        }
        if let Asking::Fate(of, ..) = &self.asking {
            let rows = &self.rows;
            self.order.retain(|i| {
                rows.get(*i)
                    .is_some_and(|row| row.name != of.name && row.state != ProfileState::Stopping)
            });
        }
        // The profile shown is the first row or among them, and not what
        // the user opened the list to choose. Of the accounts of one to be
        // deleted it is the first with nothing chosen, or else the last row.
        self.selected = if !query.is_empty() || matches!(self.asking, Asking::Fate(..)) {
            0
        } else if matches!(self.asking, Asking::Delete(_)) {
            let open = |i: &usize| self.accounts().get(*i).is_some_and(|a| a.fate.is_none());
            self.order.iter().position(open).unwrap_or(self.order.len())
        } else {
            self.order
                .iter()
                .position(|i| {
                    self.rows
                        .get(*i)
                        .is_some_and(|row| row.state != ProfileState::Shown)
                })
                .unwrap_or(0)
        };
        cx.notify();
    }

    /// Takes the profiles as they are now, keeping the row chosen.
    fn refresh(&mut self, cx: &mut Context<'_, Self>) {
        let Some(stage) = self.stage.upgrade() else {
            return;
        };
        let rows = stage.read(cx).rows(cx);
        self.tokens = stage.read(cx).workspace().read(cx).tokens();
        let leaving = stage.read(cx).leaving().cloned();
        if self.asks_to_delete() && leaving != self.leaving {
            // What was chosen moves the selection on to what is left.
            let open = |this: &Self| {
                let rows = this.accounts();
                (rows.len(), rows.iter().filter(|r| r.fate.is_none()).count())
            };
            let before = open(self);
            self.leaving = leaving;
            if matches!(self.asking, Asking::Delete(_)) && open(self) != before {
                self.refilter(cx);
            }
            let last = (self.order.len() + self.rows_after()).saturating_sub(1);
            self.selected = self.selected.min(last);
        }
        if rows == self.rows {
            return;
        }
        if matches!(self.asking, Asking::Delete(_)) {
            // They name where the accounts listed go.
            self.rows = rows;
            return;
        }
        let chosen = self.selected();
        self.rows = rows;
        self.refilter(cx);
        if let Some(at) = self.order.iter().position(|i| {
            self.rows
                .get(*i)
                .is_some_and(|row| Some(row.number) == chosen)
        }) {
            self.selected = at;
        }
    }

    fn row_at(&self, at: usize) -> Option<&ProfileRow> {
        self.order.get(at).and_then(|i| self.rows.get(*i))
    }

    fn selected_row(&self) -> Option<&ProfileRow> {
        self.asking
            .lists_profiles()
            .then(|| self.row_at(self.selected))
            .flatten()
    }

    fn step(&mut self, forward: bool, cx: &mut Context<'_, Self>) {
        let n = self.order.len() + self.rows_after();
        self.selected = (self.selected + if forward { 1 } else { n - 1 }) % n;
        cx.notify();
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let typed = self.input.read(cx).value().to_string();
        let action: Box<dyn gpui::Action> = match &self.asking {
            Asking::Which => {
                let Some(row) = self.selected_row() else {
                    self.from_list = true;
                    return self.ask(Asking::NewLabel, &typed, window, cx);
                };
                Box::new(profile::Switch {
                    name: row.name.clone(),
                    ..Default::default()
                })
            }
            Asking::NewLabel => Box::new(profile::Create { label: Some(typed) }),
            Asking::MoveTo(who) => {
                let Some(row) = self.selected_row() else {
                    let who = who.clone();
                    self.from_list = true;
                    return self.ask(Asking::NewFor(who), &typed, window, cx);
                };
                Box::new(profile::MoveAccount {
                    account: Some(who.account),
                    to: Some(row.name.clone()),
                    new: None,
                })
            }
            Asking::NewFor(who) => Box::new(profile::MoveAccount {
                account: Some(who.account),
                to: None,
                new: Some(typed),
            }),
            Asking::LabelOf(name) => Box::new(profile::Rename {
                name: Some(name.clone()),
                label: Some(typed),
            }),
            Asking::Delete(of) => {
                let account = self.order.get(self.selected).copied();
                let running = self.leaving.as_ref().is_some_and(|l| l.running);
                let Some(at) = account else {
                    return self.go(self.selected > self.order.len(), window, cx);
                };
                if let Some(row) = self.accounts().get(at).filter(|_| !running) {
                    let who = Moving {
                        account: at + 1,
                        drawn: row.drawn.clone(),
                        label: row.label.clone(),
                    };
                    let (of, acct) = (of.clone(), row.acct);
                    self.ask(Asking::Fate(of, acct, who), "", window, cx);
                }
                return;
            }
            Asking::Fate(of, acct, _) => {
                let (of, acct) = (of.clone(), *acct);
                let fate = match self.selected_row() {
                    Some(row) => Fate::Move(row.name.clone()),
                    None if self.connected(&of.name) => Fate::Remove,
                    None => return self.to_stage(window, cx, Stage::connect_to_delete),
                };
                self.ask(Asking::Delete(of), "", window, cx);
                return self.to_stage(window, cx, move |stage, _, cx| stage.choose(acct, fate, cx));
            }
            Asking::Part(part) => Box::new(profile::Switch {
                name: part.name.clone(),
                disconnect: part.others.clone(),
            }),
            Asking::Now(part) => Box::new(profile::ConnectNow {
                name: Some(part.name.clone()),
                agreed: true,
            }),
        };
        window.dispatch_action(action, cx);
    }

    /// Has the stage do `what` once this update is over: it may put another
    /// switcher in the place of this one.
    fn to_stage(
        &self,
        window: &Window,
        cx: &mut Context<'_, Self>,
        what: impl FnOnce(&mut Stage, &mut Window, &mut Context<'_, Stage>) + 'static,
    ) {
        let stage = self.stage.clone();
        window.defer(cx, move |window, cx| {
            let _gone = stage.update(cx, |stage, cx| what(stage, window, cx));
        });
    }

    /// `escape`: a form goes back to the list it was opened from.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Asking::NewFor(who) = &self.asking
            && self.from_list
        {
            let who = who.clone();
            self.from_list = false;
            return self.ask(Asking::MoveTo(who), "", window, cx);
        }
        if let Asking::Fate(of, ..) = &self.asking {
            let of = of.clone();
            return self.ask(Asking::Delete(of), "", window, cx);
        }
        let asked = matches!(self.asking, Asking::Delete(_));
        if asked {
            let _gone = self.stage.update(cx, |stage, _| stage.drop_question());
        }
        if (asked || !self.asking.lists()) && (self.from_list || self.resting) {
            self.ask(Asking::Which, "", window, cx);
            return self.focus(window, cx);
        }
        self.close(window, cx);
    }

    /// Goes back to the list after a form was carried out.
    pub(super) fn done(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.ask(Asking::Which, "", window, cx);
    }

    /// Whether a form was opened from the list.
    pub(super) const fn returns(&self) -> bool {
        self.from_list || self.resting
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.resting {
            return;
        }
        let _gone = self
            .stage
            .update(cx, |stage, cx| stage.close_switcher(window, cx));
    }

    fn unload_selected(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.asking == Asking::Which
            && let Some(row) = self.selected_row()
        {
            let name = Some(row.name.clone());
            window.dispatch_action(Box::new(profile::Unload { name }), cx);
        }
    }

    /// Asks a question in the place of what it asked, and comes back to the
    /// list from it.
    pub(super) fn ask_about(
        &mut self,
        asking: Asking,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.from_list = true;
        self.ask(asking, "", window, cx);
        self.focus(window, cx);
    }

    fn connect_selected_now(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.asking == Asking::Which
            && let Some(row) = self.selected_row()
        {
            let name = Some(row.name.clone());
            let agreed = false;
            window.dispatch_action(Box::new(profile::ConnectNow { name, agreed }), cx);
        }
    }

    fn rename(&mut self, name: String, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.from_list = true;
        self.ask(Asking::LabelOf(name), "", window, cx);
        self.focus(window, cx);
    }

    fn rename_selected(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.asking == Asking::Which
            && let Some(name) = self.selected_row().map(|row| row.name.clone())
        {
            self.rename(name, window, cx);
        }
    }

    /// Asks what becomes of the accounts of profile `name`, to delete it,
    /// once this update is over: the stage reads them and has this drawn.
    fn delete(&self, name: &str, window: &Window, cx: &mut Context<'_, Self>) {
        let (name, this) = (name.to_owned(), cx.entity());
        self.to_stage(window, cx, move |stage, window, cx| {
            let asked = stage.question(&name, cx);
            let leaving = stage.leaving().cloned();
            this.update(cx, |this, cx| match asked {
                Ok(leaves) => {
                    this.from_list = true;
                    this.leaving = leaving;
                    this.ask(Asking::Delete(leaves), "", window, cx);
                    this.focus(window, cx);
                }
                Err(why) => {
                    let why = why.trim_start_matches("Refused: ");
                    this.answer(super::sentence(why).into(), true, cx);
                }
            });
        });
    }

    fn delete_selected(&self, window: &Window, cx: &mut Context<'_, Self>) {
        if self.asking == Asking::Which
            && let Some(name) = self.selected_row().map(|row| row.name.clone())
        {
            self.delete(&name, window, cx);
        }
    }

    /// A small button of a row.
    fn row_button(
        &self,
        id: String,
        label: String,
        which: Icon,
        keys: Option<SharedString>,
        press: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> AnyElement {
        let t = &self.tokens;
        let tip = crate::workspace::plain_tip(t.clone(), label.clone().into(), keys);
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Button)
            .aria_label(label)
            .debug_selector(|| id.clone())
            .pressable(id, move |event, window, cx| {
                // The press is the button's, not the row's.
                cx.stop_propagation();
                press(event, window, cx);
            })
            .tooltip(tip)
            .cursor_pointer()
            .flex_none()
            .size(scaled(26.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(RADIUS_CONTROL)
            .hover(|d| d.bg(t.hover))
            .child(icon(which, 14.).text_color(t.text_muted))
            .into_any_element()
    }

    fn render_row(
        &self,
        at: usize,
        row: &ProfileRow,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let selected = at == self.selected;
        let number = row.number;
        let moving = self.asking.moves();
        let said = says(row, moving);
        let connected = matches!(row.state, ProfileState::Shown | ProfileState::Background);
        let waits = matches!(row.state, ProfileState::Waiting(_));
        let mentions = row.mentions.filter(|n| *n > 0);
        let field = self.input.read(cx).focus_handle(cx);
        let key = |action: &dyn gpui::Action| crate::a11y::shortcut(action, &field, window, cx);
        let (rename, unload) = (row.name.clone(), row.name.clone());
        let (now, delete) = (row.name.clone(), row.name.clone());
        let switcher = cx.entity().downgrade();
        div()
            .id(SharedString::from(format!("switcher-{number}")))
            .role(Role::ListBoxOption)
            .aria_label(spoken(row, moving))
            .aria_selected(selected)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(self.order.len() + self.rows_after())
            .debug_selector(|| format!("switcher-{number}"))
            .pressable(
                format!("kyubi.switcher.profile.{number}"),
                cx.listener(move |this, _, window, cx| {
                    this.selected = at;
                    this.confirm(window, cx);
                }),
            )
            // The accessibility Click chooses it as enter does, without
            // hit-testing the last frame (as the palette's entries do).
            .on_a11y_action(gpui::AccessibleAction::Click, move |_, window, cx| {
                let _gone = switcher.update(cx, |this, cx| {
                    this.selected = at;
                    this.confirm(window, cx);
                });
            })
            .w_full()
            .h(scaled(entry_height()))
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(10.))
            .px(scaled(9.))
            .rounded(RADIUS_CONTROL)
            .cursor_pointer()
            .when(selected, |d| d.bg(t.selection))
            .when(!selected, |d| d.hover(|d| d.bg(t.hover)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(scaled(2.))
                    .child(
                        div().flex().min_w_0().child(
                            tag(t, &row.name, &row.title)
                                // One that is not connected is drawn paler;
                                // the words under it say so.
                                .when(!connected, |d| d.opacity(t.fade(0.6))),
                        ),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(scaled(11.5))
                            .text_color(t.text_muted)
                            .child(crate::emoji::text(said)),
                    ),
            )
            .children(mentions.map(|n| {
                div()
                    .flex_none()
                    .px(scaled(5.))
                    .rounded(PILL)
                    .bg(t.highlight_badge)
                    .text_color(t.on_accent)
                    .text_size(scaled(10.5))
                    .font_weight(FontWeight::BOLD)
                    .child(if n > 99 {
                        "99+".to_owned()
                    } else {
                        n.to_string()
                    })
            }))
            .children((!moving).then(|| {
                self.row_button(
                    format!("kyubi.switcher.rename.{number}"),
                    format!("Rename {}", row.title),
                    Icon::Pencil,
                    key(&profile::RenameSelected),
                    cx.listener(move |this, _, window, cx| {
                        this.rename(rename.clone(), window, cx);
                    }),
                )
            }))
            // The profile every Kyubi has is not deleted.
            .children((!moving && number != 0).then(|| {
                self.row_button(
                    format!("kyubi.switcher.delete.{number}"),
                    format!("Delete {}", row.title),
                    Icon::Trash,
                    key(&profile::DeleteSelected),
                    cx.listener(move |this, _, window, cx| this.delete(&delete, window, cx)),
                )
            }))
            .children((waits && !moving).then(|| {
                self.row_button(
                    format!("kyubi.switcher.now.{number}"),
                    format!("Connect {} now", row.title),
                    Icon::Check,
                    key(&profile::ConnectSelectedNow),
                    move |_, window, cx| {
                        let name = Some(now.clone());
                        let agreed = false;
                        window.dispatch_action(Box::new(profile::ConnectNow { name, agreed }), cx);
                    },
                )
            }))
            .children(((connected || waits) && !moving).then(|| {
                let does = if waits { "Don't connect" } else { "Disconnect" };
                self.row_button(
                    format!("kyubi.switcher.unload.{number}"),
                    format!("{does} {}", row.title),
                    Icon::Close,
                    key(&profile::UnloadSelected),
                    move |_, window, cx| {
                        let name = Some(unload.clone());
                        window.dispatch_action(Box::new(profile::Unload { name }), cx);
                    },
                )
            }))
            .into_any_element()
    }

    /// The row of an account of a profile to be deleted: what it is called
    /// and what becomes of it.
    fn render_account(
        &self,
        at: usize,
        place: usize,
        row: &LeavingRow,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let selected = at == self.selected;
        let number = place + 1;
        let becomes = becomes(row, &self.rows);
        let colour = if row.keys == Keys::AtStake {
            t.warning
        } else {
            t.text_muted
        };
        div()
            .id(SharedString::from(format!("switcher-account-{number}")))
            .role(Role::ListBoxOption)
            .aria_label(format!("{}. {becomes}", row.label))
            .aria_selected(selected)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(self.order.len() + self.rows_after())
            .debug_selector(|| format!("switcher-account-{number}"))
            .pressable(
                format!("kyubi.switcher.account.{number}"),
                cx.listener(move |this, _, window, cx| {
                    this.selected = at;
                    this.confirm(window, cx);
                    this.focus(window, cx);
                }),
            )
            .w_full()
            .h(scaled(entry_height()))
            .flex_none()
            .flex()
            .flex_col()
            .justify_center()
            .gap(scaled(2.))
            .px(scaled(9.))
            .rounded(RADIUS_CONTROL)
            .cursor_pointer()
            .when(selected, |d| d.bg(t.selection))
            .when(!selected, |d| d.hover(|d| d.bg(t.hover)))
            .child(
                div()
                    .truncate()
                    .when(row.gone, |d| d.opacity(t.fade(0.6)))
                    .child(crate::emoji::text(row.drawn.clone())),
            )
            .child(
                div()
                    .truncate()
                    .text_size(scaled(11.5))
                    .text_color(colour)
                    .child(crate::emoji::text(becomes)),
            )
            .into_any_element()
    }

    /// The row after the others.
    fn render_last(
        &self,
        at: usize,
        last: Last,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let selected = self.selected == at;
        let size = self.order.len() + self.rows_after();
        let Last {
            id,
            label,
            icon: which,
            danger,
        } = last;
        let field = self.input.read(cx).focus_handle(cx);
        let keys = (id == "lose_history")
            .then(|| crate::a11y::shortcut(&profile::ConfirmKeyLoss, &field, window, cx))
            .flatten();
        let colour = if danger { t.danger } else { t.text_muted };
        let id = format!("switcher-{id}");
        let access = id.replacen('-', ".", 1);
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::ListBoxOption)
            .aria_label(label.clone())
            .aria_selected(selected)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(size)
            .debug_selector(|| id.clone())
            .pressable(
                format!("kyubi.{access}"),
                cx.listener(move |this, _, window, cx| {
                    this.selected = at;
                    this.confirm(window, cx);
                    this.focus(window, cx);
                }),
            )
            .w_full()
            .h(scaled(row_height(34., 20.)))
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(10.))
            .px(scaled(9.))
            .rounded(RADIUS_CONTROL)
            .cursor_pointer()
            .text_color(colour)
            .when(selected, |d| d.bg(t.selection))
            .when(!selected, |d| d.hover(|d| d.bg(t.hover)))
            .child(icon(which, 14.).text_color(colour))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(crate::emoji::text(label.to_string())),
            )
            .children(keys.map(|keys| {
                div()
                    .flex_none()
                    .font_family(crate::assets::MONO)
                    .text_size(scaled(11.5))
                    .text_color(t.text_muted)
                    .child(keys)
            }))
            .into_any_element()
    }

    /// What the question about a deletion says above the accounts.
    fn deletion_note(&self) -> (SharedString, gpui::Hsla) {
        let t = &self.tokens;
        let Some(leaving) = &self.leaving else {
            return ("Reading its accounts.".into(), t.text_muted);
        };
        let text = match &leaving.rows {
            _ if leaving.running => "Deleting the profile.",
            None => "Reading its accounts.",
            Some(_) if leaving.warned => {
                return (
                    "This may be the last device of the accounts marked below, with no recovery \
                     set up, or with message keys that are not in the key backup. Signed out, \
                     their encrypted history can become unreadable everywhere. To keep it, set \
                     up their recovery or export their keys first, or move them."
                        .into(),
                    t.warning,
                );
            }
            Some(rows) if rows.is_empty() => "Its settings and saved layouts are deleted for good.",
            Some(_) => {
                "Choose what happens to each account. The profile's settings and saved layouts \
                 are deleted for good."
            }
        };
        (text.into(), t.text_muted)
    }

    /// The line under the field of a form, or what the last choice led to.
    fn render_note(&self) -> Option<AnyElement> {
        let t = &self.tokens;
        let (text, colour) = match (&self.answer, &self.asking) {
            (Some((why, true)), _) => (why.clone(), t.danger),
            (Some((says, false)), _) => (says.clone(), t.text),
            (None, Asking::Part(part)) => (part.says(false).into(), t.text),
            (None, Asking::Now(part)) => (part.says(true).into(), t.text),
            (None, Asking::Which) if self.resting => (
                "No profile is connected. Choose one to connect its accounts.".into(),
                t.text_muted,
            ),
            (None, Asking::Which) => return None,
            (None, Asking::MoveTo(_)) => (
                "It leaves this profile and its open rooms close. Servers and people who already \
                 saw it beside this profile's accounts can still link them."
                    .into(),
                t.text_muted,
            ),
            (None, Asking::NewLabel | Asking::NewFor(_)) => (
                "Accounts in different profiles never appear together, and each profile connects \
                 on its own. The name can be read in kyubi's settings folder."
                    .into(),
                t.text_muted,
            ),
            // The one every Kyubi has keeps its folder.
            (None, Asking::LabelOf(name)) if self.connected(name) && name != DEFAULT_PROFILE => (
                "The name can be read in Kyubi's settings folder. If the folder's name changes, \
                 the profile's accounts disconnect for a moment."
                    .into(),
                t.text_muted,
            ),
            (None, Asking::LabelOf(_)) => (
                "The name can be read in Kyubi's settings folder.".into(),
                t.text_muted,
            ),
            (None, Asking::Fate(..)) => (
                "An account that moves keeps everything. Servers and people who already saw it \
                 beside this profile's accounts can still link them."
                    .into(),
                t.text_muted,
            ),
            (None, Asking::Delete(_)) => self.deletion_note(),
        };
        Some(
            div()
                .id("switcher-note")
                .role(Role::Status)
                .aria_label(text.clone())
                .debug_selector(|| "switcher-note".to_owned())
                .px(scaled(9.))
                .py(spaced(3.))
                .text_size(scaled(12.))
                .text_color(colour)
                .child(text)
                .into_any_element(),
        )
    }
}

impl Switcher {
    /// The two answers of a question.
    fn render_answers(&self, window: &Window, cx: &Context<'_, Self>) -> Option<AnyElement> {
        let (part, now) = self.asking.question()?;
        let t = &self.tokens;
        let answer = |id: &'static str, text: String, strong: bool, keys: Option<SharedString>| {
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(text.clone())
                .debug_selector(|| id.to_owned())
                .px(scaled(11.))
                .py(spaced(5.))
                .rounded(RADIUS_CONTROL)
                .cursor_pointer()
                .border(OUTLINE)
                .when(strong, |d| d.border_color(t.border).bg(t.selection))
                .when(!strong, |d| d.border_color(t.divider))
                .hover(|d| d.bg(t.hover))
                .flex()
                .gap(scaled(6.))
                .child(crate::emoji::text(text))
                .children(keys.map(|keys| div().text_color(t.text_muted).child(keys)))
        };
        let key =
            |action: &dyn gpui::Action| crate::a11y::shortcut(action, &self.question, window, cx);
        Some(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .justify_end()
                .gap(scaled(8.))
                .px(scaled(9.))
                .py(spaced(5.))
                .child(
                    answer(
                        "switcher-no",
                        "Cancel".to_owned(),
                        false,
                        key(&actions::palette::Close),
                    )
                    .pressable(
                        "kyubi.switcher.no",
                        cx.listener(|this, _, window, cx| this.leave(window, cx)),
                    ),
                )
                .child(
                    answer(
                        "switcher-yes",
                        part.yes(now),
                        true,
                        key(&actions::palette::Confirm),
                    )
                    .pressable(
                        "kyubi.switcher.yes",
                        cx.listener(|this, _, window, cx| this.confirm(window, cx)),
                    ),
                )
                .into_any_element(),
        )
    }
}

impl gpui::Focusable for Switcher {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.asking.question().is_some() {
            self.question.clone()
        } else {
            self.input.read(cx).focus_handle(cx)
        }
    }
}

impl Render for Switcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        self.refresh(cx);
        let t = self.tokens.clone();
        let list = self.asking.lists().then(|| {
            let accounts = matches!(self.asking, Asking::Delete(_));
            let rows: Vec<AnyElement> = self
                .order
                .iter()
                .enumerate()
                .filter_map(|(at, place)| {
                    Some(if accounts {
                        self.render_account(at, *place, self.accounts().get(*place)?, cx)
                    } else {
                        self.render_row(at, self.rows.get(*place)?, window, cx)
                    })
                })
                .collect();
            div()
                .id("switcher-profiles")
                .role(Role::ListBox)
                .aria_label(if accounts { "Accounts" } else { "Profiles" })
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .children(rows)
                .child(self.render_last(self.order.len(), self.last(), window, cx))
                .children(
                    self.warns()
                        .then(|| self.render_last(self.order.len() + 1, Last::lose(), window, cx)),
                )
        });
        // The keys stay in the field, so what they chose is spoken here.
        let chosen = self.asking.lists().then(|| {
            let moving = self.asking.moves();
            let account = matches!(self.asking, Asking::Delete(_))
                .then(|| self.accounts().get(*self.order.get(self.selected)?))
                .flatten()
                .map(|row| format!("{}. {}", row.label, becomes(row, &self.rows)));
            let profile = || self.selected_row().map(|row| spoken(row, moving));
            account.or_else(profile).unwrap_or_else(|| {
                let last = if self.selected > self.order.len() {
                    Last::lose()
                } else {
                    self.last()
                };
                last.label.to_string()
            })
        });
        let chosen = live_region::selection(
            "kyubi.switcher.selection",
            chosen.as_deref(),
            self.selected,
            self.order.len() + self.rows_after(),
        );
        let view = window.viewport_size();
        let (title, label) = self.asking.title();
        let resting = self.resting;
        div()
            .id("switcher")
            .role(Role::Dialog)
            .aria_label(label)
            .accessibility_id("kyubi.switcher")
            .debug_selector(|| "switcher".to_owned())
            .key_context(if self.asking.question().is_some() {
                "Palette mode=profiles ProfileSwitcher asking"
            } else if self.warns() {
                "Palette mode=profiles ProfileSwitcher warns"
            } else {
                "Palette mode=profiles ProfileSwitcher"
            })
            .child(crate::paint::overlay_mark())
            .w(scaled(400.))
            .max_w_full()
            .max_h(view.height - px(80.))
            .flex()
            .flex_col()
            .gap(scaled(6.))
            .p(scaled(7.))
            .bg(t.overlay)
            .text_color(t.text)
            .font_family(crate::theme::fonts::interface())
            .emoji_faces()
            .text_size(scaled(crate::theme::TEXT))
            .border(OUTLINE)
            .border_color(if resting { t.divider } else { t.border })
            .rounded(RADIUS_OVERLAY)
            .when(!resting, Styled::shadow_lg)
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _, w, cx| {
                if !this.resting {
                    let _gone = this.stage.update(cx, |stage, cx| stage.press_away(w, cx));
                }
            }))
            .on_action(
                cx.listener(|this, _: &actions::palette::SelectNext, _, cx| this.step(true, cx)),
            )
            .on_action(
                cx.listener(|this, _: &actions::palette::SelectPrev, _, cx| this.step(false, cx)),
            )
            .on_action(
                cx.listener(|this, _: &actions::palette::Confirm, w, cx| this.confirm(w, cx)),
            )
            .on_action(cx.listener(|this, _: &actions::palette::Close, w, cx| this.leave(w, cx)))
            .on_action(cx.listener(|this, _: &profile::UnloadSelected, w, cx| {
                this.unload_selected(w, cx);
            }))
            .on_action(cx.listener(|this, _: &profile::RenameSelected, w, cx| {
                this.rename_selected(w, cx);
            }))
            .on_action(cx.listener(|this, _: &profile::DeleteSelected, w, cx| {
                this.delete_selected(w, cx);
            }))
            .on_action(cx.listener(|this, _: &profile::ConfirmKeyLoss, w, cx| {
                if this.warns() {
                    this.go(true, w, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &profile::ConnectSelectedNow, w, cx| {
                this.connect_selected_now(w, cx);
            }))
            .when(self.asking.question().is_some(), |d| {
                d.track_focus(&self.question)
            })
            .children((self.asking != Asking::Which).then(|| {
                div()
                    .px(scaled(9.))
                    .pt(spaced(4.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(crate::emoji::text(title))
            }))
            .children(self.asking.question().is_none().then(|| {
                div()
                    .h(scaled(34.))
                    .flex_none()
                    .px(scaled(9.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(9.))
                    .border_b(OUTLINE)
                    .border_color(t.divider)
                    .children(
                        list.is_some()
                            .then(|| icon(Icon::Search, 14.).text_color(t.text_muted)),
                    )
                    .child(div().flex_1().child(Input::new(&self.input)))
            }))
            .children(self.render_note())
            .children(self.render_answers(window, cx))
            .children(list)
            .children(chosen)
    }
}
