// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The command palette ([ui-and-keyboard.md](../../docs/ui-and-keyboard.md#command-palette)):
//! one list of what can be done from here, each entry in plain words with
//! its keys. Which of kyubi's own actions it offers, where and under which
//! title is `catalogue`'s (D165); a feature module's action brings its own
//! entry. What a query lists, and in which order, is
//! `kyubi_core::command_search`'s to say (D550, PA-1 to PA-7); the shell only
//! cuts the texts into words, folds their case (EX-3) and dispatches the
//! chosen action.
//!
//! The same list, field and keys are the quick switcher's (D370), over the
//! places `workspace/switcher.rs` gathers and in the order
//! `kyubi_core::switcher` gives. Opened to forward a message, it also ticks
//! rooms (D235); which are ticked, and what is sent, is
//! `workspace/forward.rs`'s.

pub(crate) mod catalogue;
mod recent;

pub(crate) use recent::Recent;

use std::ops::Range;

use gpui::{
    Action, AnyElement, App, ClickEvent, Context, Div, Entity, FocusHandle, Focusable, IntoElement,
    KeyBindingContextPredicate, KeyContext, ParentElement, Render, Role, ScrollStrategy,
    SharedString, Stateful, Styled, Subscription, UniformListScrollHandle, WeakEntity, Window, div,
    prelude::*, px, uniform_list,
};
use gpui_base::input::{Input, InputAccessibility, InputEvent, InputState};
use kyubi_core::command_search::{Command, command_order};
use kyubi_settings::groups::KeymapPreset;

use crate::a11y::Pressable as _;
use crate::accounts::Text;
use crate::actions::{self, RegionArg, Side};
use crate::assets::{Icon, icon};
use crate::features::{self, PaletteOffer};
use crate::live_region;
use crate::theme::{
    OUTLINE, RADIUS_CONTROL, RADIUS_OVERLAY, Tokens, row_height, scaled,
    shape::{Chosen as _, Depth as _},
    spaced,
};
use crate::workspace::Workspace;
use crate::workspace::buttons_actions::PressButton;
use crate::workspace::forward::{Tick, actions as forward};
use crate::workspace::key_tip::key_cap;
use crate::workspace::switcher::{Destination, How, Places};
use catalogue::Row;

/// The height of an entry, at the interface's own size.
fn entry_height() -> f32 {
    row_height(28., 18.)
}

/// How many entries are in view at once; the list scrolls to the others.
const IN_VIEW: f32 = 12.;

/// What the palette says when nothing it lists has the query in it.
const NOTHING: &str = "Nothing here matches";

/// What [`How::Here`] does where a message is forwarded.
const FORWARD_HERE: &str = "put it in that room";

/// What the switcher does with the chosen place, by its key, in the words
/// under its list.
const WAYS: [(How, &str); 3] = [
    (How::Here, "go there"),
    (How::Tab, "keep in a tab"),
    (How::Right, "open beside"),
];

/// What the keys do in the list a message is forwarded from once rooms are
/// ticked.
const TICKED_WAYS: [&str; 2] = ["tick or untick", "send"];

/// One action the palette offers.
struct Entry {
    /// The action, with its arguments.
    action: Box<dyn Action>,
    /// For an action offered with arguments, the entry's number among that
    /// action's entries (counted from 0, the `.<j>` of its accessibility
    /// ID); none for an action that takes none.
    nth: Option<usize>,
    /// What the entry does, which it reads as.
    title: Text,
    /// What it belongs to, shown beside the title.
    group: &'static str,
    /// More words that find it, which are not shown.
    words: &'static str,
    /// Whether it can be listed first once it was run (D334).
    repeats: bool,
}

impl Entry {
    fn new(
        action: Box<dyn Action>,
        nth: Option<usize>,
        title: Text,
        words: &'static str,
        group: &'static str,
    ) -> Self {
        Self {
            action,
            nth,
            title,
            group,
            words,
            repeats: true,
        }
    }

    /// What finds the entry (D550): the words of its title, those that are
    /// not in it (its label where that says something else, its own, its
    /// group's and its action's name without the module), and all of it as
    /// one text, with the action's whole name.
    fn searched(&self) -> Command {
        let name = self.action.name();
        let label = if self.title.label == self.title.drawn {
            ""
        } else {
            self.title.label.as_str()
        };
        let own_name = name.rsplit("::").next().unwrap_or(name);
        let mut text = self.title.drawn.clone();
        for more in [label, self.words, self.group, name] {
            if !more.is_empty() {
                text.push(' ');
                text.push_str(more);
            }
        }
        Command {
            title: words_of(&self.title.drawn),
            hidden: [label, self.words, self.group, own_name]
                .into_iter()
                .flat_map(words_of)
                .collect(),
            text: fold(&text),
        }
    }

    /// The entry's accessibility ID (ui-and-keyboard.md, Accessibility).
    fn accessibility_id(&self) -> String {
        let name = self.action.name();
        match self.nth {
            Some(j) => format!("kyubi.palette.item.{name}.{j}"),
            None => format!("kyubi.palette.item.{name}"),
        }
    }
}

/// What the palette lists.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Listing {
    /// The actions.
    Actions,
    /// The places to go to (`switcher::Open`).
    Places,
    /// The rooms to forward a message to (`timeline::Forward`, D252).
    Forward,
}

impl Listing {
    /// Whether it lists places, not actions.
    pub(crate) fn lists_places(self) -> bool {
        matches!(self, Self::Places | Self::Forward)
    }

    /// What the query field says while it is empty.
    fn placeholder(self) -> &'static str {
        match self {
            Self::Actions => "What do you want to do?",
            Self::Places => "Go to a room, a space or a view",
            Self::Forward => "Forward to which room?",
        }
    }

    /// The query field's accessible label.
    fn label(self) -> &'static str {
        match self {
            Self::Actions => "Filter actions",
            Self::Places => "Filter places",
            Self::Forward => "Filter rooms",
        }
    }

    /// The dialog's accessible label.
    fn title(self) -> &'static str {
        match self {
            Self::Actions => "Command palette",
            Self::Places => "Quick switcher",
            Self::Forward => "Forward a message",
        }
    }

    /// Its list's accessible label.
    fn list(self) -> &'static str {
        match self {
            Self::Actions => "Actions",
            Self::Places => "Places",
            Self::Forward => "Rooms",
        }
    }

    /// The key context, by which the switcher has keys of its own, and the
    /// list a message is forwarded from while it ticks rooms: `ticks` is how
    /// many are.
    fn key_context(self, ticks: Option<usize>) -> &'static str {
        match (self, ticks) {
            (Self::Actions, _) => "Palette mode=commands",
            (Self::Places | Self::Forward, None) => "Palette mode=switcher",
            (Self::Places | Self::Forward, Some(0)) => "Palette mode=switcher ticks",
            (Self::Places | Self::Forward, Some(_)) => "Palette mode=switcher ticks ticked",
        }
    }
}

/// What the workspace hands the palette when it opens it: how to draw, what
/// to list, and what there is to name in an entry now. Places count from 1,
/// as the actions' arguments do.
pub struct Offer {
    /// The colours to draw in.
    pub tokens: Tokens,
    /// A query to open with, already typed.
    pub query: Option<String>,
    /// What it lists.
    pub listing: Listing,
    /// The commands run from it lately.
    pub(crate) recent: Recent,
    /// The profiles the window does not show, by name and by what they are
    /// called.
    pub profiles: Vec<(String, String)>,
    /// The layouts the profile saved, by name (D480).
    pub layouts: Vec<String>,
    /// The themes that are not chosen, by id and by what they are called.
    pub themes: Vec<(String, String)>,
    /// Whether a layout was replaced, which can come back.
    pub replaced: bool,
    /// The places it lists; empty for the actions and the reactions.
    pub(crate) places: Places,
    /// The accounts of the navigator's rail.
    pub accounts: Vec<(usize, Text)>,
    /// Those of them that can have a new Tor circuit.
    pub over_tor: Vec<usize>,
    /// Those of them that have a VPN exit of their own.
    pub with_exit: Vec<usize>,
    /// Those of them that can be paused.
    pub pausable: Vec<usize>,
    /// Those of them that rest, and can be connected.
    pub resting: Vec<usize>,
    /// The one of them the navigator browses.
    pub browsed: usize,
    /// Whether the focused panel, or the selection in it, names an account.
    pub account_known: bool,
    /// The spaces of the navigator's strip that it does not show, by name.
    pub spaces: Vec<(usize, String)>,
    /// Whether the navigator shows something else than the rooms outside
    /// any space, so that they can be gone to.
    pub outside: bool,
    /// The same of the direct messages.
    pub direct: bool,
    /// How the navigator lists its rooms, while it browses an account.
    pub listed: Option<kyubi_settings::groups::Navigator>,
    /// The docks that hold something.
    pub docks: Vec<Side>,
    /// The parts of the status bar that are on.
    pub status_bar: kyubi_settings::groups::StatusBar,
    /// How many groups the centre has.
    pub groups: usize,
    /// The focused group's tabs that are not in front.
    pub tabs: Vec<(usize, Text)>,
    /// Whether the focused tab can move left, down, up and right.
    pub moves: [bool; 4],
    /// Whether the focused group can.
    pub group_moves: [bool; 4],
    /// The regions the focused tab can move to.
    pub regions: Vec<RegionArg>,
    /// The regions the focused group can move to.
    pub group_regions: Vec<RegionArg>,
    /// The actions that would be refused or do nothing now.
    pub idle: Vec<&'static str>,
    /// Whether a room is in view, in the focused panel or beside the
    /// navigator.
    pub room: bool,
    /// Whether a message is selected in the focused timeline.
    pub message: bool,
    /// Whether the focused panel or the navigator's selection is of a room,
    /// which can be muted (D340).
    pub mutable: bool,
    /// Whether `@room` counts as a mention in that room.
    pub everyone_counts: bool,
    /// Whether the navigator shows a space's tab.
    pub on_space: bool,
    /// Whether a space that is not on the space rail is selected in the
    /// navigator's list.
    pub pinnable: bool,
    /// Whether the shown space can move up, and down, on the space rail.
    pub space_steps: [bool; 2],
    /// Whether the browsed account can move left, and right, on the account
    /// rail.
    pub account_steps: [bool; 2],
    /// Whether the focused navigator has a space selected.
    pub space_selected: bool,
    /// Whether that room is muted for a while.
    pub muted: bool,
    /// The accounts that are muted for a while, by their position from 1.
    pub muted_accounts: Vec<usize>,
    /// The reactions the focused timeline's selected message has.
    pub reactions: Vec<String>,
    /// The buttons a bot put under the selected message, by what they are
    /// called.
    pub buttons: Vec<(PressButton, Text)>,
    /// The user's own quick reactions there: each one's place and name.
    pub quick_reactions: Vec<(usize, String)>,
    /// Whether an invite of the focused timeline's room failed and waits
    /// for a choice.
    pub failed_invite: bool,
    /// Whether there is a room in the focused panel or selected in the
    /// navigator, and a space whose tab the navigator shows, whose own
    /// settings can be opened.
    pub own_settings: [bool; 2],
}

impl Offer {
    /// What could be offered in some state, for the words of an action
    /// whatever the state. It names no account, space, tab or room.
    fn everything() -> Self {
        use RegionArg::{Bottom, Centre, Left, Right};
        let regions = vec![Left, Right, Bottom, Centre];
        Self {
            profiles: Vec::new(),
            tokens: Tokens::for_look(kyubi_core::appearance::ThemeMode::Light),
            listing: Listing::Actions,
            recent: Recent::default(),
            query: None,
            layouts: Vec::new(),
            themes: vec![("kyubi".to_owned(), "Kyubi".to_owned())],
            replaced: true,
            places: Places::default(),
            accounts: Vec::new(),
            over_tor: Vec::new(),
            with_exit: Vec::new(),
            pausable: Vec::new(),
            resting: Vec::new(),
            browsed: 0,
            account_known: true,
            spaces: Vec::new(),
            outside: true,
            direct: true,
            listed: None,
            docks: vec![Side::Left, Side::Right, Side::Bottom],
            groups: 0,
            tabs: Vec::new(),
            moves: [true; 4],
            group_moves: [true; 4],
            regions: regions.clone(),
            group_regions: regions,
            idle: Vec::new(),
            room: true,
            message: true,
            mutable: true,
            everyone_counts: true,
            on_space: true,
            pinnable: true,
            space_steps: [true; 2],
            account_steps: [true; 2],
            space_selected: true,
            muted: true,
            muted_accounts: Vec::new(),
            reactions: Vec::new(),
            buttons: Vec::new(),
            quick_reactions: Vec::new(),
            failed_invite: true,
            status_bar: kyubi_settings::groups::StatusBar::default(),
            own_settings: [true; 2],
        }
    }
}

/// Whether `row`'s action does something with focus where `stack` says.
fn applies(row: &Row, stack: &[KeyContext]) -> bool {
    row.when.is_empty()
        || KeyBindingContextPredicate::parse(row.when)
            .is_ok_and(|when| when.depth_of(stack).is_some())
}

/// What can be done from where focus is, in the catalogue's order, the
/// feature modules' entries before the layout's. Called while the palette
/// opens, before focus moves into it.
fn commands(offer: &Offer, window: &Window, cx: &App) -> Vec<Entry> {
    let stack = window.context_stack();
    let mut modules: Vec<Entry> = cx
        .all_action_names()
        .iter()
        .copied()
        .filter_map(|name| match features::palette_offer(name, window, cx) {
            // A module's action is offered only where its handler is on the
            // focused panel's path, with its own words
            // (features-and-mscs.md, Actions and palette entries).
            PaletteOffer::Module {
                title, category, ..
            } => {
                let action = cx.build_action(name, None).ok()?;
                let title = Text::from(title.to_owned());
                Some(Entry::new(action, None, title, "", category))
            }
            PaletteOffer::Core | PaletteOffer::Unavailable => None,
        })
        .collect();
    // Stable, so that a category's entries keep the registry's order.
    modules.sort_by_key(|entry| entry.group);
    let mut entries = Vec::new();
    for row in catalogue::ROWS {
        if row.group == catalogue::LAYOUT {
            entries.append(&mut modules);
        }
        if !applies(row, &stack) || offer.idle.contains(&row.name) {
            continue;
        }
        match row.entry {
            catalogue::Entry::OnMessage(_) if !offer.message => {}
            catalogue::Entry::One(title, words) | catalogue::Entry::OnMessage((title, words)) => {
                if let Ok(action) = cx.build_action(row.name, None) {
                    let title = Text::from(title.to_owned());
                    entries.push(Entry::new(action, None, title, words, row.group));
                }
            }
            catalogue::Entry::Each(fill) => {
                entries.extend(
                    fill(offer)
                        .into_iter()
                        .enumerate()
                        .map(|(j, filled)| Entry {
                            repeats: !filled.by_place,
                            ..Entry::new(filled.action, Some(j), filled.title, "", row.group)
                        }),
                );
            }
        }
    }
    entries.append(&mut modules);
    entries
}

/// The open palette.
pub struct Palette {
    workspace: WeakEntity<Workspace>,
    listing: Listing,
    input: Entity<InputState>,
    entries: Vec<Entry>,
    /// What finds each of `entries`.
    searched: Vec<Command>,
    places: Places,
    /// Indices into `entries`, or into `places` where it lists places, in the
    /// core's order.
    order: Vec<usize>,
    /// The place in `order` of the entry `enter` runs.
    selected: usize,
    scroll: UniformListScrollHandle,
    tokens: Tokens,
    /// The element focused when the palette opened, where the chosen
    /// action is dispatched once focus returns: its bindings are the ones
    /// in force for the entries.
    back: Option<FocusHandle>,
    _subscription: Subscription,
}

/// Case-folds text into code points (EX-3: Unicode tables are the shell's).
pub(crate) fn fold(text: &str) -> Vec<u32> {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(u32::from)
        .collect()
}

/// The words of a text, case-folded: what stands between white space and
/// punctuation. Letters of any script with their marks, digits and symbols
/// such as an emoji make a word; an apostrophe is left out of its word, so
/// that "room's" is found by `rooms` and has no word `s`.
pub(crate) fn words_of(text: &str) -> Vec<Vec<u32>> {
    let apart = |c: char| match c {
        '\'' | '\u{2019}' => false,
        c if c.is_ascii() => !c.is_ascii_alphanumeric(),
        // The punctuation of the Latin-1, General Punctuation, CJK and
        // full-width blocks. The joiners before U+2010 stay in their word.
        '\u{a1}'
        | '\u{ab}'
        | '\u{b7}'
        | '\u{bb}'
        | '\u{bf}'
        | '\u{2010}'..='\u{2027}'
        | '\u{2030}'..='\u{205e}'
        | '\u{3001}'..='\u{3003}'
        | '\u{3008}'..='\u{3011}'
        | '\u{3014}'..='\u{301f}'
        | '\u{30fb}'
        | '\u{ff01}'..='\u{ff0f}'
        | '\u{ff1a}'..='\u{ff20}' => true,
        _ => c.is_whitespace(),
    };
    text.split(apart)
        .map(|word| fold(&word.replace(['\'', '\u{2019}'], "")))
        .filter(|word| !word.is_empty())
        .collect()
}

/// The accessibility ID of a place's entry (ui-and-keyboard.md,
/// Accessibility).
fn place_id(to: Destination) -> String {
    format!("kyubi.switcher.item.{}", to.name())
}

impl Palette {
    /// Opens the palette over `workspace`, with what the workspace offers
    /// (`offer`). The offer is passed in because the workspace opens the
    /// palette from its own action handler, while GPUI holds it for update.
    pub fn new(
        workspace: WeakEntity<Workspace>,
        mut offer: Offer,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let listing = offer.listing;
        let places = std::mem::take(&mut offer.places);
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(listing.placeholder());
            state.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput))
                    .with_label(Some(listing.label().into()))
                    .with_placeholder(Some(listing.placeholder().into()))
                    .with_accessibility_id(Some("kyubi.palette.query".into())),
            );
            if let Some(query) = offer.query.clone() {
                state.set_value(query, window, cx);
            }
            state
        });
        let entries = match listing {
            // Before anything is made of the entries, and once: nothing
            // moves while somebody types.
            Listing::Actions => offer.recent.first(commands(&offer, window, cx), |entry| {
                entry.repeats.then_some(&*entry.action)
            }),
            Listing::Places | Listing::Forward => Vec::new(),
        };
        let subscription = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.refilter(cx);
            }
        });
        let tokens = offer.tokens.clone();
        let back = window.focused(cx);
        let mut this = Self {
            workspace,
            listing,
            input,
            searched: entries.iter().map(Entry::searched).collect(),
            entries,
            places,
            order: Vec::new(),
            selected: 0,
            scroll: UniformListScrollHandle::new(),
            tokens,
            back,
            _subscription: subscription,
        };
        this.refilter(cx);
        this
    }

    /// What it lists.
    pub(crate) fn listing(&self) -> Listing {
        self.listing
    }

    /// The names of the actions the palette lists, once for each entry.
    #[cfg(test)]
    pub(crate) fn names(&self) -> Vec<&'static str> {
        self.entries.iter().map(|e| e.action.name()).collect()
    }

    /// The names of the entries' actions that have a number among their
    /// arguments, those that count a place and those that say they do not.
    #[cfg(test)]
    pub(crate) fn counted(&self, cx: &App) -> (Vec<&'static str>, Vec<&'static str>) {
        let mut generator = schemars::SchemaGenerator::default();
        let numbered = self.entries.iter().filter(|entry| {
            let name = entry.action.name();
            let schema = cx.action_schema_by_name(name, &mut generator);
            let plain = cx.build_action(name, None);
            schema
                .flatten()
                .is_some_and(|schema| format!("{schema:?}").contains("integer"))
                && !plain.is_ok_and(|plain| plain.partial_eq(&*entry.action))
        });
        let (unmarked, counted): (Vec<_>, Vec<_>) = numbered.partition(|entry| entry.repeats);
        let names = |entries: Vec<&Entry>| entries.iter().map(|e| e.action.name()).collect();
        (names(counted), names(unmarked))
    }

    /// Selects the listed entry whose accessibility ID is `id` and runs it,
    /// as a click on it does. False when no listed entry has that ID.
    #[cfg(test)]
    pub(crate) fn run_id(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some(at) = self.order.iter().position(|i| {
            self.entries
                .get(*i)
                .is_some_and(|e| e.accessibility_id() == id)
        }) else {
            return false;
        };
        self.selected = at;
        self.confirm(window, cx);
        true
    }

    /// The entries' accessibility IDs, in the palette's order for the
    /// query.
    #[cfg(test)]
    pub(crate) fn shown_ids(&self) -> Vec<String> {
        self.order
            .iter()
            .filter_map(|i| match self.listing {
                Listing::Places | Listing::Forward => self.places.get(*i).map(place_id),
                Listing::Actions => self.entries.get(*i).map(Entry::accessibility_id),
            })
            .collect()
    }

    /// The entries' accessible labels, in the palette's order for the query.
    #[cfg(test)]
    pub(crate) fn shown_titles(&self) -> Vec<String> {
        self.order
            .iter()
            .filter_map(|i| match self.listing {
                Listing::Places | Listing::Forward => self.places.title(*i),
                Listing::Actions => self.entries.get(*i).map(|e| &e.title),
            })
            .map(|title| title.label.clone())
            .collect()
    }

    /// The places listed, with their names.
    #[cfg(test)]
    pub(crate) fn shown_places(&self) -> Vec<(Destination, String)> {
        self.order
            .iter()
            .filter_map(|i| Some((self.places.get(*i)?, self.places.title(*i)?.label.clone())))
            .collect()
    }

    /// What a screen reader says of each place listed.
    #[cfg(test)]
    pub(crate) fn place_labels(&self, workspace: &Workspace) -> Vec<String> {
        self.order
            .iter()
            .filter_map(|i| {
                let (to, title) = (self.places.get(*i)?, self.places.title(*i)?);
                Some(workspace.place_label(to, title))
            })
            .collect()
    }

    /// The selected entry's place, and whether the list is scrolled down.
    #[cfg(test)]
    pub(crate) fn position(&self) -> (usize, bool) {
        let offset = self.scroll.0.borrow().base_handle.offset();
        (self.selected, offset.y < px(0.))
    }

    /// What the query field holds.
    #[cfg(test)]
    pub(crate) fn query(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// Puts focus in the query field.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        let handle = self.input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    }

    /// The element whose bindings the entries name.
    pub(crate) fn runs_at(&self) -> Option<&FocusHandle> {
        self.back.as_ref()
    }

    /// Names the bindings in force at `handle` from the next frame on: the
    /// chosen action will run there.
    pub(crate) fn run_at(&mut self, handle: FocusHandle) {
        self.back = Some(handle);
    }

    fn refilter(&mut self, cx: &mut Context<'_, Self>) {
        let query = self.input.read(cx).value();
        self.order = if self.listing.lists_places() {
            self.places.order(&query)
        } else {
            let typed = query.trim();
            // An action's whole name is looked for as it stands.
            let terms = if typed.contains("::") {
                Vec::new()
            } else {
                words_of(typed)
            };
            let folded = fold(typed);
            match self.vim_named(typed, cx) {
                // Vim's name for an entry is as good as its title, and an
                // equal title stands behind it: the core orders the entry as
                // the first, with the name before its own words.
                Some(entry) => {
                    let mut searched: Vec<Command> =
                        self.entries.iter().map(Entry::searched).collect();
                    let mut first = searched.remove(entry);
                    first.title.splice(0..0, words_of(typed));
                    searched.insert(0, first);
                    let order = command_order(&terms, &folded, &searched);
                    let place = |at: usize| match at {
                        0 => entry,
                        _ if at <= entry => at - 1,
                        _ => at,
                    };
                    order.into_iter().map(place).collect()
                }
                None => command_order(&terms, &folded, &self.searched),
            }
        };
        self.select(0, cx);
    }

    /// In the `vim` preset, the listed entry that Vim calls `typed`.
    fn vim_named(&self, typed: &str, cx: &App) -> Option<usize> {
        if crate::keymap::preset(cx) != KeymapPreset::Vim {
            return None;
        }
        let (action, _) = catalogue::VIM_NAMES
            .iter()
            .find(|(_, names)| names.contains(&typed))?;
        self.entries.iter().position(|e| e.action.name() == *action)
    }

    /// Selects the entry at place `at` of the listed ones and brings it into
    /// view.
    fn select(&mut self, at: usize, cx: &mut Context<'_, Self>) {
        self.selected = at;
        self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(workspace) = self.workspace.upgrade() {
            workspace.update(cx, |w, cx| w.close_palette(window, cx));
        }
    }

    /// How many rooms are ticked, where the list ticks rooms.
    fn ticks(&self, cx: &App) -> Option<usize> {
        let workspace = self.workspace.upgrade()?;
        (self.listing == Listing::Forward)
            .then(|| workspace.read(cx).forward_ticks())
            .flatten()
    }

    /// Ticks or unticks the room at place `row` of the listed ones.
    fn tick(&mut self, row: usize, cx: &mut Context<'_, Self>) {
        let chosen = self.order.get(row).and_then(|i| self.places.get(*i));
        if let (Some(to), Some(workspace)) = (chosen, self.workspace.upgrade()) {
            workspace.update(cx, |w, cx| w.tick_forward(to, cx));
            self.select(row, cx);
        }
    }

    /// Goes to the selected place as `how` says, once the switcher is
    /// closed. With nothing listed it stays open, so that a query that
    /// finds nothing can be mended. Once rooms are ticked it ticks this one
    /// too, or unticks it: a press meant for one more room must not send the
    /// message, nor drop the ticks.
    fn go(&mut self, how: How, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.ticks(cx).is_some_and(|ticks| ticks > 0) {
            return self.tick(self.selected, cx);
        }
        let chosen = self
            .order
            .get(self.selected)
            .and_then(|i| self.places.get(*i));
        if let (Some(to), Some(workspace)) = (chosen, self.workspace.upgrade()) {
            let forward = self.listing == Listing::Forward;
            workspace.update(cx, |w, cx| {
                if forward {
                    return w.forward_to(to, how, window, cx);
                }
                w.close_palette(window, cx);
                w.go_to(to, how, window, cx);
            });
        }
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.listing.lists_places() {
            return self.go(How::Here, window, cx);
        }
        let chosen = self
            .order
            .get(self.selected)
            .and_then(|i| self.entries.get(*i))
            .map(|e| (e.action.boxed_clone(), e.repeats));
        let Some((action, repeats)) = chosen else {
            return self.close(window, cx);
        };
        if let Some(workspace) = self.workspace.upgrade() {
            workspace.update(cx, |w, cx| {
                if repeats {
                    w.ran_from_palette(&*action);
                }
                w.close_palette(window, cx);
            });
        }
        window.dispatch_action(action, cx);
    }

    fn step(&mut self, forward: bool, cx: &mut Context<'_, Self>) {
        let n = self.order.len();
        if n == 0 {
            return;
        }
        let at = if forward {
            (self.selected + 1) % n
        } else {
            (self.selected + n - 1) % n
        };
        self.select(at, cx);
    }

    /// A row of the list at place `row`: `id`, `label` and `description` for
    /// the accessibility tree, and what a press on it does.
    fn row(
        &self,
        row: usize,
        id: String,
        label: String,
        description: Option<SharedString>,
        cx: &Context<'_, Self>,
    ) -> Stateful<Div> {
        let t = &self.tokens;
        let selected = row == self.selected;
        let palette = cx.entity().downgrade();
        div()
            .id(SharedString::from(format!("palette-entry-{row}")))
            .role(Role::ListBoxOption)
            .aria_label(label)
            .when_some(description, StatefulInteractiveElement::aria_description)
            .aria_selected(selected)
            .aria_position_in_set(row + 1)
            .aria_size_of_set(self.order.len())
            // A click runs the entry as enter does: the palette closes and
            // the action is dispatched, or the place is gone to with the
            // modifiers `enter` takes.
            .pressable(
                id,
                cx.listener(move |this, event: &ClickEvent, window, cx| {
                    this.selected = row;
                    if this.listing.lists_places() {
                        this.go(How::of_click(event, cx), window, cx);
                    } else {
                        this.confirm(window, cx);
                    }
                }),
            )
            // So does the accessibility Click (UIA SelectionItem Select on
            // an unselected entry, AT-SPI `click`). Without a handler of its
            // own GPUI turns it into a mouse click at the node's centre,
            // which depends on hit-testing the last frame drawn; this does
            // not.
            .on_a11y_action(gpui::AccessibleAction::Click, move |_, window, cx| {
                let _gone = palette.update(cx, |this, cx| {
                    this.selected = row;
                    this.confirm(window, cx);
                });
            })
            .w_full()
            .h(scaled(entry_height()))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(12.))
            .px(scaled(9.))
            .rounded(RADIUS_CONTROL)
            .cursor_pointer()
            .when(selected, |d| d.chosen(t))
            .when(!selected, |d| d.hover(|d| d.bg(t.hover)))
    }

    /// The place at place `row` of the listed ones, as it is drawn.
    fn render_place(&self, row: usize, cx: &Context<'_, Self>) -> Option<AnyElement> {
        let index = *self.order.get(row)?;
        let (to, title) = (self.places.get(index)?, self.places.title(index)?);
        let workspace = self.workspace.upgrade()?;
        let ws = workspace.read(cx);
        let id = place_id(to);
        let label = ws.place_label(to, title);
        let tick = ws
            .forward_tick(to)
            .filter(|_| self.listing == Listing::Forward);
        let said = tick.as_ref().and_then(Tick::text);
        let barred = tick.as_ref().and_then(|tick| tick.barred);
        let tick = tick.map(|tick| {
            let palette = cx.entity().downgrade();
            let press = move |window: &mut Window, cx: &mut App| {
                let _gone = palette.update(cx, |this, cx| {
                    this.tick(row, cx);
                    this.focus(window, cx);
                });
            };
            ws.forward_box(format!("{id}.tick"), &label, &tick, press)
        });
        let drawn = self
            .row(row, id, label.clone(), said, cx)
            // The box brings its own space.
            .when(tick.is_some(), |d| d.pl_0().gap_0())
            .children(tick)
            .child(ws.render_place(&self.places, to, title))
            .children(barred.map(|why| {
                div()
                    .flex_none()
                    .pl(scaled(9.))
                    .text_size(scaled(11.))
                    .text_color(self.tokens.text_muted)
                    .child(why)
            }));
        Some(drawn.into_any_element())
    }

    /// What the entry the keys chose is called, for a screen reader.
    fn chosen_name(&self, cx: &App) -> Option<String> {
        let index = *self.order.get(self.selected)?;
        if !self.listing.lists_places() {
            return Some(self.entries.get(index)?.title.label.clone());
        }
        let (to, title) = (self.places.get(index)?, self.places.title(index)?);
        let workspace = self.workspace.upgrade()?;
        Some(workspace.read(cx).place_label(to, title))
    }

    /// Whether the room the keys chose is ticked, in words, where the list
    /// ticks rooms.
    fn chosen_tick(&self, cx: &App) -> Option<SharedString> {
        let to = self.places.get(*self.order.get(self.selected)?)?;
        let workspace = self.workspace.upgrade()?;
        let tick = (self.listing == Listing::Forward)
            .then(|| workspace.read(cx).forward_tick(to))
            .flatten()?;
        Some(tick.text().unwrap_or("not ticked".into()))
    }

    /// The keys of the ways to open a place, as the keymap in force has them
    /// where the field was drawn last.
    fn ways(&self, window: &Window, cx: &App) -> Vec<(SharedString, &'static str)> {
        let field = self.input.read(cx).focus_handle(cx);
        let ticks = self.ticks(cx);
        let key = |action: &dyn Action, what: &'static str| {
            crate::a11y::shortcut(action, &field, window, cx).map(|keys| (keys, what))
        };
        if ticks.is_some_and(|ticks| ticks > 0) {
            let [tick, send] = TICKED_WAYS;
            let ways = [key(&forward::Tick, tick), key(&forward::Send, send)];
            return ways.into_iter().flatten().collect();
        }
        let several = ticks.and_then(|_| key(&forward::Tick, "tick for several"));
        WAYS.iter()
            .filter_map(|(how, what)| {
                let keys = crate::a11y::shortcut(how.action().as_ref(), &field, window, cx)?;
                let here = self.listing == Listing::Forward && *how == How::Here;
                Some((keys, if here { FORWARD_HERE } else { *what }))
            })
            .chain(several)
            .collect()
    }

    /// The keys under the switcher's list. The first frame that shows it was
    /// drawn after one that had no field to find them from, so they are read
    /// once more when it is drawn, and the next frame shows them (B313).
    fn render_ways(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> Div {
        let ways = self.ways(window, cx);
        let drawn = ways.clone();
        cx.defer_in(window, move |this, window, cx| {
            if this.ways(window, cx) != drawn {
                cx.notify();
            }
        });
        let t = &self.tokens;
        let narrow = [("#", "rooms"), ("@", "direct messages")];
        div()
            .flex()
            .flex_row()
            .flex_none()
            .flex_wrap()
            .gap_x(scaled(14.))
            .gap_y(scaled(4.))
            .px(scaled(9.))
            .pt(spaced(6.))
            .pb(spaced(2.))
            .border_t(OUTLINE)
            .border_color(t.divider)
            .text_size(scaled(11.))
            .text_color(t.text_muted)
            .children(
                ways.into_iter()
                    .chain(narrow.map(|(key, what)| (key.into(), what)))
                    .map(|(keys, what)| {
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(scaled(6.))
                            .child(key_cap(t, &keys))
                            .child(what)
                    }),
            )
    }

    /// The binding in force where the action listed at `row` will run, so a
    /// screen reader can say it; none for an unbound action.
    fn entry_keys(&self, row: usize, window: &Window, cx: &App) -> Option<SharedString> {
        let entry = self.order.get(row).and_then(|i| self.entries.get(*i))?;
        crate::a11y::shortcut(entry.action.as_ref(), self.back.as_ref()?, window, cx)
    }

    /// Draws the entries at `rows`, and reads their keys again once the frame
    /// is drawn: what had the focus before the palette may have closed behind
    /// it, and the frame these keys are found in then still had it (B315).
    fn render_entries(
        &self,
        rows: Range<usize>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let keys = |this: &Self, rows: Range<usize>, window: &Window, cx: &App| {
            rows.map(|row| this.entry_keys(row, window, cx))
                .collect::<Vec<_>>()
        };
        if self.listing == Listing::Actions {
            let (drawn, again) = (keys(self, rows.clone(), window, cx), rows.clone());
            cx.defer_in(window, move |this, window, cx| {
                if keys(this, again, window, cx) != drawn {
                    cx.notify();
                }
            });
        }
        rows.filter_map(|row| self.render_entry(row, window, cx))
            .collect()
    }

    /// The entry at place `row` of the listed ones, as it is drawn.
    fn render_entry(
        &self,
        row: usize,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> Option<AnyElement> {
        if self.listing.lists_places() {
            return self.render_place(row, cx);
        }
        let t = &self.tokens;
        let entry = self.order.get(row).and_then(|i| self.entries.get(*i))?;
        let keys = self.entry_keys(row, window, cx);
        let label = entry.title.label.clone();
        let name = entry.action.name();
        let drawn = self
            .row(row, entry.accessibility_id(), label, Some(name.into()), cx)
            .when_some(keys.clone(), StatefulInteractiveElement::aria_keyshortcuts)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(t.text)
                    .child(crate::emoji::text(entry.title.drawn.clone())),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(scaled(11.))
                    .text_color(t.text_muted)
                    .child(entry.group),
            )
            .children(keys.map(|keys| key_cap(t, &keys)));
        Some(drawn.into_any_element())
    }
}

impl Focusable for Palette {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let t = &self.tokens;
        let listed = self.order.len();
        let in_view = u16::try_from(listed).map_or(IN_VIEW, |n| f32::from(n).min(IN_VIEW));
        let rows = uniform_list(
            "palette-rows",
            listed,
            cx.processor(|this: &mut Self, range: Range<usize>, window, cx| {
                this.render_entries(range, window, cx)
            }),
        )
        .track_scroll(&self.scroll)
        // Its own height rather than `ListSizingBehavior::Infer` under a
        // maximum: a box around an inferred list is as tall as every entry
        // (B116). It gives way in a window too short for it.
        .h(scaled(entry_height() * in_view))
        .min_h_0();
        // Said rather than leaving the list empty.
        let nothing = (listed == 0).then(|| {
            div()
                .id("palette-nothing")
                .role(Role::Status)
                .aria_label(NOTHING)
                .px(scaled(9.))
                .py(spaced(5.))
                .text_color(t.text_muted)
                .child(NOTHING)
        });
        // The keys stay in the field, so what they chose is spoken here.
        let chosen = self.chosen_name(cx);
        let chosen = live_region::selection(
            "kyubi.palette.selection",
            chosen.as_deref(),
            self.selected,
            listed,
        );
        let chosen = match (chosen, self.chosen_tick(cx)) {
            (Some(chosen), Some(state)) => Some(chosen.stating(&state)),
            (chosen, _) => chosen,
        };
        let ticked = (self.listing == Listing::Forward)
            .then(|| self.workspace.upgrade())
            .flatten()
            .and_then(|workspace| {
                let field = self.input.read(cx).focus_handle(cx);
                workspace.read(cx).render_ticked(&field)
            });
        // The space around it grows with the zoom (D170), and yet leaves the
        // palette most of a window that is small beside the zoom.
        let (rem, view) = (window.rem_size(), window.viewport_size());
        let aside = scaled(120.).to_pixels(rem).min(view.width * 0.1);
        let above = scaled(44.).to_pixels(rem).min(view.height * 0.1);
        div()
            .id("palette")
            .role(Role::Dialog)
            .aria_label(self.listing.title())
            .accessibility_id("kyubi.palette")
            .key_context(self.listing.key_context(self.ticks(cx)))
            .absolute()
            .child(crate::paint::overlay_mark())
            .debug_selector(|| "palette".to_owned())
            .top(above)
            .max_h(view.height - above - px(12.))
            .left(aside)
            .right(aside)
            .mx_auto()
            .max_w(scaled(720.))
            .flex()
            .flex_col()
            .gap(scaled(6.))
            .p(scaled(7.))
            .bg(t.overlay)
            .border(OUTLINE)
            .border_color(t.border)
            .rounded(RADIUS_OVERLAY)
            .floats()
            .occlude()
            // A press outside closes the palette, as `escape` does, and then
            // acts where it fell. Left open, the palette would hold the keys
            // of a panel the press focused, and the workspace gives focus to
            // no panel while it is open (B70).
            .on_mouse_down_out(cx.listener(|this, _, w, cx| this.close(w, cx)))
            .on_action(
                cx.listener(|this, _: &actions::palette::SelectNext, _, cx| this.step(true, cx)),
            )
            .on_action(
                cx.listener(|this, _: &actions::palette::SelectPrev, _, cx| this.step(false, cx)),
            )
            .on_action(
                cx.listener(|this, _: &actions::palette::Confirm, w, cx| this.confirm(w, cx)),
            )
            .on_action(cx.listener(|this, _: &actions::palette::Close, w, cx| this.close(w, cx)))
            .when(self.listing.lists_places(), |d| {
                d.on_action(cx.listener(|this, _: &actions::switcher::OpenTab, w, cx| {
                    this.go(How::Tab, w, cx);
                }))
                .on_action(
                    cx.listener(|this, _: &actions::switcher::OpenRight, w, cx| {
                        this.go(How::Right, w, cx);
                    }),
                )
                .on_action(cx.listener(
                    |this, _: &actions::switcher::OpenBelow, w, cx| {
                        this.go(How::Below, w, cx);
                    },
                ))
            })
            .when(self.listing == Listing::Forward, |d| {
                d.on_action(cx.listener(|this, _: &forward::Tick, _, cx| {
                    this.tick(this.selected, cx);
                    this.step(true, cx);
                }))
                .on_action(cx.listener(|this, _: &forward::TickBack, _, cx| {
                    this.tick(this.selected, cx);
                    this.step(false, cx);
                }))
                .on_action(cx.listener(|this, _: &forward::Clear, _, cx| {
                    if let Some(workspace) = this.workspace.upgrade() {
                        workspace.update(cx, Workspace::clear_list);
                    }
                }))
                .on_action(cx.listener(|this, _: &forward::Send, w, cx| {
                    if let Some(workspace) = this.workspace.upgrade() {
                        workspace.update(cx, |ws, cx| ws.forward_to_ticked(w, cx));
                    }
                }))
            })
            .child(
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
                    .child(icon(Icon::Search, 14.).text_color(t.text_muted))
                    .child(div().flex_1().child(Input::new(&self.input))),
            )
            .child(
                div()
                    .id("palette-entries")
                    .min_h_0()
                    .role(Role::ListBox)
                    .aria_label(self.listing.list())
                    .flex()
                    .flex_col()
                    .child(rows),
            )
            .children(nothing)
            .children(chosen)
            .children(ticked)
            .when(self.listing.lists_places(), |d| {
                d.child(self.render_ways(window, cx))
            })
    }
}
