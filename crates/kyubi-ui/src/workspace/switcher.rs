// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The quick switcher ([D370](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#quick-switcher)):
//! the palette over the places there are to go to, in place of commands.
//! This module gathers the places, goes to the one chosen and draws an
//! entry; the list, its field and its keys are the palette's
//! (`palette.rs`). Which places a query lists and in which order is the
//! core's (`kyubi_core::switcher`, QS-1 to QS-8). The new-tab panel takes
//! its rooms and views from here too (D112).
//!
//! Nothing here asks a server anything: the places are what the accounts
//! already hold, and going to a room asks that room's account alone (D11).

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use gpui::{
    Action, AnyElement, App, ClickEvent, Context, Div, FontWeight, ParentElement as _, Styled as _,
    Window, div, prelude::*,
};
use kyubi_core::connect_when::Cause;
use kyubi_core::layout::{Axis, OpenKind, Side};
use kyubi_core::switcher::{Place, PlaceKind, switcher_order};
use kyubi_core::thread_rules::RoomBadge;
use kyubi_matrix::account::actor::Tab;
use kyubi_matrix::account::rows::{RoomEntry, RoomKey};

use super::labels::{entry_badge, entry_label, entry_marks, membership_mark};
use super::navigator_view::id_line;
use super::page_turns::AskedBy;
use super::{PanelKind, Workspace};
use crate::accounts::{Reader, Text};
use crate::actions;
use crate::assets::{Icon, icon};
use crate::matching::unmarked;
use crate::palette::fold;
use crate::theme::scaled;
use crate::views::ViewKind;

/// The side of an entry's avatar, at the interface's own size.
const AVATAR: f32 = 20.;
/// What an account keeps in a narrow panel: its swatch and the start of its
/// name.
const MARKER_LEAST: f32 = 56.;

/// A place to go to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Destination {
    /// The room of (account, room): the account's index in
    /// `Workspace::accounts` and the room's key.
    Room(usize, RoomKey),
    /// A top-level space of an account, to browse in the navigator.
    Space(usize, RoomKey),
    /// An open panel that is no room's timeline, by its number.
    Panel(u64),
    /// A view that no panel shows.
    View(ViewKind),
}

impl Destination {
    /// Its name in accessibility IDs, which holds no Matrix identifier.
    pub(crate) fn name(self) -> String {
        match self {
            Self::Room(account, room) => format!("room.{}.{}", account + 1, room.0),
            Self::Space(account, space) => format!("space.{}.{}", account + 1, space.0),
            Self::Panel(raw) => format!("panel.{raw}"),
            Self::View(kind) => format!("view.{}", kind.name()),
        }
    }
}

/// How the chosen place is gone to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum How {
    /// A room as the navigator's preview, as a click there shows it.
    Here,
    /// A room in a tab that is kept.
    Tab,
    /// A room in a new group to the right.
    Right,
    /// A room in a new group below.
    Below,
}

impl How {
    /// The action that does it in the open switcher.
    pub(crate) fn action(self) -> Box<dyn Action> {
        match self {
            Self::Here => Box::new(actions::palette::Confirm),
            Self::Tab => Box::new(actions::switcher::OpenTab),
            Self::Right => Box::new(actions::switcher::OpenRight),
            Self::Below => Box::new(actions::switcher::OpenBelow),
        }
    }

    /// What a click asks for: the modifiers `enter` takes.
    pub(crate) fn of_click(event: &ClickEvent, cx: &App) -> Self {
        let held = event.modifiers();
        match (held.secondary(cx), held.shift) {
            (true, false) => Self::Right,
            (true, true) => Self::Below,
            (false, true) => Self::Tab,
            (false, false) => Self::Here,
        }
    }

    /// The core's kind of open for a room, `preview` saying whether the
    /// window has a navigator whose preview it can be.
    fn kind(self, preview: bool) -> OpenKind {
        match self {
            Self::Here if preview => OpenKind::Preview,
            Self::Here | Self::Tab => OpenKind::Target,
            Self::Right => OpenKind::Beside(Axis::Horizontal, Side::After),
            Self::Below => OpenKind::Beside(Axis::Vertical, Side::After),
        }
    }
}

/// The places there are, with what the core orders them by.
#[derive(Default)]
pub(crate) struct Places {
    to: Vec<Destination>,
    titles: Vec<Text>,
    /// Beside `to`: what the core is told of each.
    facts: Vec<Place>,
    /// The places focused in this window, oldest first.
    been: Vec<usize>,
    /// The place the focus is in.
    here: Option<usize>,
    /// The rooms that share their name with another of the same account,
    /// which their address tells apart.
    namesakes: HashSet<(usize, RoomKey)>,
}

impl Places {
    /// Adds a place found by its title and by `words`, a room's alias and the
    /// account's label. The alias goes before the title in the text they
    /// make, so that typing it counts as the start of a text (D551).
    fn push(&mut self, to: Destination, kind: PlaceKind, title: Text, words: [&str; 2]) {
        let name = fold(&title.drawn);
        let [alias, label] = words;
        let mut found_by = fold(alias);
        for more in [name.clone(), fold(label)] {
            if !(found_by.is_empty() || more.is_empty()) {
                found_by.push(u32::from(' '));
            }
            found_by.extend(more);
        }
        self.to.push(to);
        self.titles.push(title);
        self.facts.push(Place {
            kind,
            name,
            words: found_by,
            mentions: false,
            unread: false,
        });
    }

    /// Puts the places in `order`, which names each once.
    fn arrange(&mut self, order: &[usize]) {
        let mut all: Vec<_> = std::mem::take(&mut self.to)
            .into_iter()
            .zip(std::mem::take(&mut self.titles))
            .zip(std::mem::take(&mut self.facts))
            .map(Some)
            .collect();
        for at in order {
            if let Some(((to, title), facts)) = all.get_mut(*at).and_then(Option::take) {
                self.to.push(to);
                self.titles.push(title);
                self.facts.push(facts);
            }
        }
    }

    /// The places for `query`, as places in [`Self::get`], the first to
    /// show first.
    pub(crate) fn order(&self, query: &str) -> Vec<usize> {
        let query = fold(query.trim());
        // What is matched follows the sign that narrows the list.
        let matched = match query.first() {
            Some(sign) if [u32::from('#'), u32::from('@')].contains(sign) => &query[1..],
            _ => &query[..],
        };
        let facts: Vec<Place> = self
            .facts
            .iter()
            .map(|place| Place {
                name: unmarked(matched, &place.name),
                words: unmarked(matched, &place.words),
                ..*place
            })
            .collect();
        switcher_order(&query, &facts, &self.been, self.here)
    }

    /// The same places without those `keep` does not name.
    fn only(self, keep: impl Fn(Destination) -> bool) -> Self {
        let mut kept = Self {
            namesakes: self.namesakes,
            ..Self::default()
        };
        // Where each place stands among the kept ones.
        let mut now = Vec::with_capacity(self.to.len());
        for ((to, title), facts) in self.to.into_iter().zip(self.titles).zip(self.facts) {
            now.push(keep(to).then_some(kept.to.len()));
            if keep(to) {
                kept.to.push(to);
                kept.titles.push(title);
                kept.facts.push(facts);
            }
        }
        let place = |at: usize| now.get(at).copied().flatten();
        kept.been = self.been.into_iter().filter_map(place).collect();
        kept.here = self.here.and_then(place);
        kept
    }

    /// The place at `index`.
    pub(crate) fn get(&self, index: usize) -> Option<Destination> {
        self.to.get(index).copied()
    }

    /// What the place at `index` is called.
    pub(crate) fn title(&self, index: usize) -> Option<&Text> {
        self.titles.get(index)
    }

    /// Whether the address of the room at `index` is drawn, to tell it from
    /// another of its name.
    fn namesake(&self, to: Destination) -> bool {
        matches!(to, Destination::Room(account, room) if self.namesakes.contains(&(account, room)))
    }
}

/// A room's name, which is no Matrix identifier.
pub(super) fn room_title(name: &str) -> String {
    if name.is_empty() {
        "Unnamed room".to_owned()
    } else {
        name.to_owned()
    }
}

/// A room's main alias without its `#`, which a query takes as "rooms
/// only"; empty for a room without one, whose address is its ID.
fn alias(entry: &RoomEntry) -> &str {
    entry.address.strip_prefix('#').unwrap_or_default()
}

impl Workspace {
    /// The places the window can go to: every room of every live account,
    /// the spaces of each, the open panels and the views no panel shows
    /// (D112, D370).
    pub(super) fn places(&self) -> Places {
        let mut places = Places::default();
        let live = self.live_accounts();
        for account in &live {
            let account = *account;
            let Some(model) = self.accounts.get(account) else {
                continue;
            };
            let mut named: HashMap<&str, RoomKey> = HashMap::new();
            // A joined space stands among the spaces; one the account is
            // invited to is a room's entry, as in the navigator (RL-24).
            let rooms_of = model.rooms.iter();
            for entry in rooms_of.filter(|r| !r.space || membership_mark(r).is_some()) {
                if let Some(other) = named.insert(&entry.name, entry.room) {
                    places.namesakes.insert((account, other));
                    places.namesakes.insert((account, entry.room));
                }
                let kind = if entry.direct {
                    PlaceKind::Direct
                } else {
                    PlaceKind::Room
                };
                places.push(
                    Destination::Room(account, entry.room),
                    kind,
                    room_title(&entry.name).into(),
                    [alias(entry), &model.label],
                );
                if let Some(facts) = places.facts.last_mut() {
                    let marks = entry_marks(model, entry, self.direct_counts);
                    (facts.unread, facts.mentions) = (marks.unread, marks.mentions > 0);
                }
            }
        }
        // The rooms of all accounts together, the last written in first, so
        // that this decides between two that fit equally well (D551).
        let mut latest: Vec<usize> = (0..places.to.len()).collect();
        latest.sort_by_key(|at| match places.to.get(*at) {
            Some(Destination::Room(account, room)) => {
                Reverse(self.inbox.last_active(*account, *room))
            }
            _ => Reverse(0),
        });
        places.arrange(&latest);
        let rooms = places.to.iter().zip(0..);
        let rooms: HashMap<(usize, RoomKey), usize> = rooms
            .filter_map(|(to, at)| match to {
                Destination::Room(account, room) => Some(((*account, *room), at)),
                _ => None,
            })
            .collect();
        let mut panels: HashMap<u64, usize> = HashMap::new();
        for account in live {
            let Some(model) = self.accounts.get(account) else {
                continue;
            };
            for space in &model.strip {
                places.push(
                    Destination::Space(account, space.space),
                    PlaceKind::Space,
                    room_title(&space.name).into(),
                    ["", &model.label],
                );
            }
        }
        for panel in self.layout.panels() {
            if matches!(
                self.panel_kind(panel),
                PanelKind::Timeline(..) | PanelKind::View(ViewKind::Start | ViewKind::NewTab)
            ) {
                continue;
            }
            if let Some(facts) = self.layout.facts(panel) {
                panels.insert(facts.context.raw(), places.to.len());
            }
            let title = Text::new(|reader| self.title_for(reader, panel));
            let label = title.label.clone();
            places.push(
                Destination::Panel(panel.raw()),
                PlaceKind::Panel,
                title,
                ["", &label],
            );
        }
        for kind in ViewKind::OFFERED {
            if self.layout.find(kind.key()).is_none() {
                let title = kind.title().to_owned().into();
                places.push(Destination::View(kind), PlaceKind::View, title, [""; 2]);
            }
        }
        let at = |context: u64| {
            self.timeline_contexts
                .get(&context)
                .and_then(|room| rooms.get(room))
                .or_else(|| panels.get(&context))
                .copied()
        };
        places.been = self
            .layout
            .visited()
            .iter()
            .filter_map(|context| at(context.raw()))
            .collect();
        // From the navigator, the room it shows is the one looked at.
        let focused = self.layout.focused_panel();
        places.here = if self.panel_kind(focused) == PanelKind::View(ViewKind::Navigator) {
            self.room_in_view()
                .and_then(|room| rooms.get(&room))
                .copied()
        } else {
            self.layout
                .facts(focused)
                .and_then(|facts| at(facts.context.raw()))
        };
        places
    }

    /// The rooms a message can be forwarded to: those of every live account
    /// that the account is in (D252).
    pub(super) fn rooms_to_forward_to(&self) -> Places {
        self.places().only(|to| {
            let entry = self.place_entry(to);
            entry.is_some_and(|room| !room.space && membership_mark(room).is_none())
        })
    }

    /// Goes to `to` as `how` says. A place that is gone since it was listed
    /// is refused in the status line.
    pub(crate) fn go_to(
        &mut self,
        to: Destination,
        how: How,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // The list was gathered when the switcher opened. A key of another
        // account's means something else, so nothing is asked by it.
        let listed = |account: usize| self.accounts.get(account).filter(|a| !a.removed);
        let there = match to {
            Destination::Room(account, room) => {
                listed(account).is_some_and(|a| a.rooms.iter().any(|r| r.room == room))
            }
            Destination::Space(account, space) => {
                listed(account).is_some_and(|a| a.strip.iter().any(|s| s.space == space))
            }
            Destination::Panel(_) | Destination::View(_) => true,
        };
        if !there {
            self.status = Some("Refused: that place is gone".into());
            cx.notify();
            return;
        }
        match to {
            Destination::Room(account, room) => self.go_to_room(account, room, how, window, cx),
            Destination::Space(account, space) => {
                self.open_view(ViewKind::Navigator, window, cx);
                if self.nav.account != account {
                    self.browse_account(account, cx);
                }
                self.turned_to(account, Cause::Chosen, cx);
                self.browse_tab(Tab::Space(space), cx);
            }
            Destination::Panel(raw) => {
                self.changing_tab(window, cx, |this, window, cx| {
                    this.activate_panel(raw, window, cx);
                });
            }
            Destination::View(kind) => {
                // Settings, accounts and features open where a click on their
                // buttons opens them (D205).
                match kind {
                    ViewKind::Settings
                    | ViewKind::AccountManager
                    | ViewKind::Features
                    | ViewKind::PrivacyDashboard => {
                        self.open_in_preview(kind.facts(), window, cx);
                    }
                    ViewKind::ThemeEditor => self.open_theme_editor(window, cx),
                    ViewKind::NetworkMap => self.open_network_map(window, cx),
                    _ => self.open_view(kind, window, cx),
                }
                self.reconcile_composers(window, cx);
                self.sync_focus(window, cx);
            }
        }
        cx.notify();
    }

    /// Opens (`account`, `room`) from the navigator, wherever the focus is,
    /// so that it lands where a room clicked there does; from the focused
    /// panel in a window without one. The room's composer then has the
    /// keys, and that account's actor alone is asked for the room (D11).
    fn go_to_room(
        &mut self,
        account: usize,
        room: RoomKey,
        how: How,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(facts) = self.room_facts(account, room) else {
            return;
        };
        let navigator = self.layout.find(ViewKind::Navigator.key());
        let from = navigator.unwrap_or_else(|| self.layout.focused_panel());
        let kind = how.kind(navigator.is_some());
        let opened = self.edited(window, cx, |l| {
            let panel = l.open(from, facts, kind)?;
            // A preview leaves the focus where it was (LT-20).
            l.group_of(panel).map_or(Ok(()), |g| l.focus_group(g))
        });
        if opened.is_some() {
            self.ask_timeline_by(account, room, AskedBy::Press, cx);
            if self.panel_kind(self.layout.focused_panel()) == PanelKind::Timeline(account, room) {
                self.focus_composer(window, cx);
            }
        }
    }

    /// The entry of the room at `to`; none for another place, and for a room
    /// that is gone.
    fn place_entry(&self, to: Destination) -> Option<&RoomEntry> {
        let Destination::Room(account, room) = to else {
            return None;
        };
        let model = self.accounts.get(account)?;
        model.rooms.iter().find(|r| r.room == room)
    }

    /// The marks of a place that is a room, an invitation's dot too.
    fn place_marks(&self, to: Destination) -> Option<RoomBadge> {
        let Destination::Room(account, _) = to else {
            return None;
        };
        let model = self.accounts.get(account)?;
        Some(entry_marks(
            model,
            self.place_entry(to)?,
            self.direct_counts,
        ))
    }

    /// What a place says it is, beside its name; nothing for a room.
    fn place_kind(to: Destination, entry: Option<&RoomEntry>) -> &'static str {
        match to {
            Destination::Room(..) if entry.is_some_and(|e| e.space) => "Space",
            Destination::Room(..) if entry.is_some_and(|e| e.direct) => "Direct message",
            Destination::Room(..) => "",
            Destination::Space(..) => "Space",
            Destination::Panel(_) => "Open panel",
            Destination::View(_) => "View",
        }
    }

    /// The accessible label of the place `to`, called `title`: a room's name
    /// is no Matrix identifier, and its account goes by its own label.
    pub(crate) fn place_label(&self, to: Destination, title: &Text) -> String {
        let name = &title.label;
        match to {
            Destination::Room(account, _) | Destination::Space(account, _) => {
                let label = self
                    .accounts
                    .get(account)
                    .map_or("", |a| a.name(Reader::Tree));
                match self.accounts.get(account).zip(self.place_entry(to)) {
                    Some((model, e)) => entry_label(
                        name,
                        entry_badge(model, e, self.direct_counts),
                        membership_mark(e),
                        label,
                    ),
                    None if matches!(to, Destination::Space(..)) => {
                        format!("{name}, space, as {label}")
                    }
                    None => format!("{name}, as {label}"),
                }
            }
            Destination::Panel(_) => format!("{name}, open panel"),
            Destination::View(_) => format!("{name}, view"),
        }
    }

    /// What the entry of `to`, a place of `places`, draws: its avatar or
    /// icon, its name, the address of a room that shares its name, what it
    /// is, what is unread and, in a window of several accounts, whose it
    /// is.
    pub(crate) fn render_place(&self, places: &Places, to: Destination, title: &Text) -> Div {
        let t = &self.tokens;
        let entry = self.place_entry(to);
        let marks = self.place_marks(to);
        let invited = entry.and_then(membership_mark);
        let (picture, account): (AnyElement, _) = match to {
            Destination::Room(account, room) => {
                let face = entry.map_or_default(|e| e.face);
                let avatar = self.room_face(account, room, face, &title.drawn, AVATAR);
                (avatar.flex_none().into_any_element(), Some(account))
            }
            Destination::Space(account, space) => {
                let face = self
                    .accounts
                    .get(account)
                    .and_then(|m| m.strip.iter().find(|s| s.space == space))
                    .map_or_default(|s| s.face);
                let avatar = self.room_face(account, space, face, &title.drawn, AVATAR);
                (avatar.flex_none().into_any_element(), Some(account))
            }
            Destination::Panel(_) | Destination::View(_) => {
                let shown = match to {
                    Destination::View(kind) => Some(PanelKind::View(kind)),
                    Destination::Panel(raw) => {
                        let panel = self.layout.panels().into_iter().find(|p| p.raw() == raw);
                        panel.map(|p| self.panel_kind(p))
                    }
                    _ => None,
                };
                let which = match shown {
                    Some(PanelKind::Settings(_) | PanelKind::View(ViewKind::Settings)) => {
                        Icon::Settings
                    }
                    Some(PanelKind::View(ViewKind::AccountManager)) => Icon::Members,
                    Some(PanelKind::View(ViewKind::Navigator)) => Icon::Sidebar,
                    _ => Icon::Expand,
                };
                let holder = div()
                    .flex_none()
                    .w(scaled(AVATAR))
                    .flex()
                    .justify_center()
                    .child(icon(which, 14.).text_color(t.text_muted));
                (holder.into_any_element(), None)
            }
        };
        // An invitation has its word in place of the dot.
        let unread = marks.filter(|b| b.unread && invited.is_none());
        let address = places
            .namesake(to)
            .then(|| entry.map_or_else(String::new, |e| e.address.clone()));
        let calls = marks.is_some_and(|b| b.unread);
        let several = self.live_accounts().len() > 1;
        let marker = account
            .filter(|_| several)
            .and_then(|a| Some((a, self.accounts.get(a)?)))
            .map(|(a, model)| {
                let text = Self::marker_text(Reader::Eye, model);
                // In a narrow panel it gives way before the name does: which
                // place it is comes first, and the swatch still says whose.
                self.marker(a, &text, false, model.drawn_id().as_slice())
                    .flex_shrink(1000.)
                    .min_w(scaled(MARKER_LEAST))
                    .text_size(scaled(11.))
                    .debug_selector(|| format!("place-{}-account", to.name()))
            });
        div()
            .flex()
            .flex_row()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(scaled(9.))
            .child(picture)
            .child(
                div()
                    .flex_grow(1.)
                    .flex_shrink(1.)
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .items_baseline()
                    .gap(scaled(8.))
                    .child(
                        div()
                            .debug_selector(|| format!("place-{}-name", to.name()))
                            .min_w_0()
                            .truncate()
                            .text_color(t.text)
                            .when(calls, |d| d.font_weight(FontWeight::SEMIBOLD))
                            .child(crate::emoji::text(title.drawn.clone())),
                    )
                    .children(address.map(|address| {
                        id_line(address.clone(), &[&address], true)
                            .flex_1()
                            .text_size(scaled(11.))
                            .text_color(t.text_muted)
                    })),
            )
            .children(invited.map(|mark| self.word_pill(mark)))
            .children(unread.map(|b| {
                if b.count > 0 {
                    self.unread_pill(b.count, b.called, None)
                } else {
                    self.unread_dot()
                }
            }))
            .child(
                div()
                    .flex_none()
                    .text_size(scaled(11.))
                    .text_color(t.text_muted)
                    .child(Self::place_kind(to, entry)),
            )
            .children(marker)
    }
}
