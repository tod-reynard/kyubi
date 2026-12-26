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
    /// Whether to disconnect others for one that never runs with them (D596).
    Part(Part),
    /// Whether to leave out the rest of a wait.
    Now(Part),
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
    /// Its number in the profile shown, from 1.
    pub account: usize,
    /// What the user calls it.
    pub drawn: String,
    /// What accessible labels call it.
    pub label: String,
}

impl Asking {
    /// Whether the profiles are listed, rather than a name asked for.
    const fn lists(&self) -> bool {
        matches!(self, Self::Which | Self::MoveTo(_))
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
    /// Places in `rows`, in the core's order for the query.
    order: Vec<usize>,
    /// The place in `order` of the row `enter` chooses; one past its end is
    /// "New profile".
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

/// The label of the row after the profiles.
const NEW: &str = "New profile";

impl Switcher {
    pub(super) fn new(
        stage: WeakEntity<Stage>,
        asking: Asking,
        resting: bool,
        rows: Vec<ProfileRow>,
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

    /// The selected row's profile, by number; none for "New profile".
    pub(crate) fn selected(&self) -> Option<u32> {
        self.selected_row().map(|row| row.number)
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
            Asking::Which | Asking::MoveTo(_) => {
                ("Filter profiles", "Find a profile", String::new())
            }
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
        let folded: Vec<Vec<u32>> = self.rows.iter().map(|row| fold(&row.title)).collect();
        self.order = crate::matching::best(&query, &folded);
        // An account does not move to where it is.
        if matches!(self.asking, Asking::MoveTo(_)) {
            let rows = &self.rows;
            self.order.retain(|i| {
                rows.get(*i)
                    .is_some_and(|row| row.state != ProfileState::Shown)
            });
        }
        // The profile shown is the first row or among them, and not what
        // the user opened the list to choose.
        self.selected = if query.is_empty() {
            self.order
                .iter()
                .position(|i| {
                    self.rows
                        .get(*i)
                        .is_some_and(|row| row.state != ProfileState::Shown)
                })
                .unwrap_or(0)
        } else {
            0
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
        if rows == self.rows {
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
            .lists()
            .then(|| self.row_at(self.selected))
            .flatten()
    }

    fn step(&mut self, forward: bool, cx: &mut Context<'_, Self>) {
        // "New profile" stands after the profiles.
        let n = self.order.len() + 1;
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

    /// `escape`: a form goes back to the list it was opened from.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Asking::NewFor(who) = &self.asking
            && self.from_list
        {
            let who = who.clone();
            self.from_list = false;
            return self.ask(Asking::MoveTo(who), "", window, cx);
        }
        if !self.asking.lists() && (self.from_list || self.resting) {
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
        let moving = matches!(self.asking, Asking::MoveTo(_));
        let said = says(row, moving);
        let connected = matches!(row.state, ProfileState::Shown | ProfileState::Background);
        let waits = matches!(row.state, ProfileState::Waiting(_));
        let mentions = row.mentions.filter(|n| *n > 0);
        let field = self.input.read(cx).focus_handle(cx);
        let key = |action: &dyn gpui::Action| crate::a11y::shortcut(action, &field, window, cx);
        let (rename, unload, now) = (row.name.clone(), row.name.clone(), row.name.clone());
        let switcher = cx.entity().downgrade();
        div()
            .id(SharedString::from(format!("switcher-{number}")))
            .role(Role::ListBoxOption)
            .aria_label(spoken(row, moving))
            .aria_selected(selected)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(self.order.len() + 1)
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

    /// The row after the profiles.
    fn render_new(&self, cx: &Context<'_, Self>) -> AnyElement {
        let t = &self.tokens;
        let at = self.order.len();
        let selected = self.selected == at;
        div()
            .id("switcher-new")
            .role(Role::ListBoxOption)
            .aria_label(NEW)
            .aria_selected(selected)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(at + 1)
            .debug_selector(|| "switcher-new".to_owned())
            .pressable(
                "kyubi.switcher.new",
                cx.listener(move |this, _, window, cx| {
                    this.selected = at;
                    this.confirm(window, cx);
                    this.focus(window, cx);
                }),
            )
            .w_full()
            .h(scaled(34.))
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(10.))
            .px(scaled(9.))
            .rounded(RADIUS_CONTROL)
            .cursor_pointer()
            .text_color(t.text_muted)
            .when(selected, |d| d.bg(t.selection))
            .when(!selected, |d| d.hover(|d| d.bg(t.hover)))
            .child(icon(Icon::Plus, 14.).text_color(t.text_muted))
            .child("New profile")
            .into_any_element()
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
            (None, Asking::LabelOf(_)) => (
                "The name can be read in Kyubi's settings folder.".into(),
                t.text_muted,
            ),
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
            let rows: Vec<AnyElement> = (0..self.order.len())
                .filter_map(|at| Some(self.render_row(at, self.row_at(at)?, window, cx)))
                .collect();
            div()
                .id("switcher-profiles")
                .role(Role::ListBox)
                .aria_label("Profiles")
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .children(rows)
                .child(self.render_new(cx))
        });
        // The keys stay in the field, so what they chose is spoken here.
        let chosen = self.asking.lists().then(|| {
            let moving = matches!(self.asking, Asking::MoveTo(_));
            self.selected_row()
                .map_or_else(|| NEW.to_owned(), |row| spoken(row, moving))
        });
        let chosen = live_region::selection(
            "kyubi.switcher.selection",
            chosen.as_deref(),
            self.selected,
            self.order.len() + 1,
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
