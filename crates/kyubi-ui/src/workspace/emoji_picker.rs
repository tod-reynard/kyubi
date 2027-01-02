// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The emoji picker of the composers and of reactions
//! ([D411, D512](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#the-emoji-picker)):
//! every emoji by category under a filter, over the panel that asked, with
//! the custom emoji of the room's image packs behind the recent ones. For a
//! composer it turns over to the packs' stickers.
//!
//! The filter has the focus while the picker is open, and the keys that move
//! in the grid are the field's there. Which cell a step selects is the
//! core's `grid_move` (CM-8, CM-9), and what the filter finds
//! `emoji_table.rs`'s over the core's `keys::rank_named`. An emoji goes to the
//! caret of the composer, or as a reaction to the message the picker was
//! opened for, never to one selected since. A sticker is sent
//! (`stickers.rs`).
//!
//! The names of a pack and of its pictures are somebody's text, and a
//! picture's address is in no label and no snapshot.

use std::ops::Range;
use std::sync::Arc;

use emojis::{Emoji, Group};
use gpui::{
    Anchor, AnyElement, App, ClickEvent, Context, Div, Entity, FocusHandle, Focusable as _,
    FontWeight, IntoElement, ListAlignment, ListOffset, ListState, MouseButton, ParentElement as _,
    Render, Role, ScrollStrategy, SharedString, Styled, Subscription, UniformListScrollHandle,
    WeakEntity, Window, anchored, deferred, div, list, prelude::*, uniform_list,
};
use gpui_base::input::{Input, InputAccessibility, InputEvent, InputState};
use kyubi_core::appearance::LastInput;
use kyubi_core::completion::{GridPlace, GridStep, MenuStep, grid_move, menu_move};
use kyubi_matrix::account::image_packs::{ImagePack, PackImage};
use kyubi_matrix::account::rows::{RoomKey, RowKey};

use super::Workspace;
use super::custom_emoji::{from_pack, pack_name, placed, written};
use super::emoji_large::Large;
use super::emoji_search::{Found, Search};
use super::key_tip::plain_tip;
use super::keys_mark::last_input;
use super::messages_at::MessagesAt;
use super::several_messages::MessageAct;
use super::who_reacted::{LARGE, key_drawn};
use crate::a11y::{Pressable as _, click_handler, shortcut};
use crate::assets::{Icon, icon};
use crate::emoji_table::{self, TONES};
use crate::live_region;
use crate::snapshot::EmojiPickerSnap;
use crate::theme::{
    FOCUS, OUTLINE, RADIUS_CONTROL, RADIUS_OVERLAY, Tokens, scaled, shape::Depth as _, spaced,
};

/// The picker's actions.
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; these argument structs hold plain values"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    gpui::actions!(
        emoji_picker,
        [
            /// Select the emoji to the left.
            SelectLeft,
            /// Select the emoji to the right.
            SelectRight,
            /// Select the emoji above.
            SelectUp,
            /// Select the emoji below.
            SelectDown,
            /// Go to the next category.
            NextCategory,
            /// Go to the previous category.
            PrevCategory,
            /// Use the next of the six skin tones, for the picked emoji from now
            /// on and those a short code completes.
            NextTone,
            /// Turn the picker of a composer from the emoji to the stickers,
            /// or back.
            ToggleStickers,
            /// Close the picker without an emoji.
            Close,
        ]
    );

    /// Take an emoji or a sticker from the open picker: the selected one,
    /// `emoji`, or the `nth` it lists. The picker closes, except for a
    /// composer with `keep_open`.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = emoji_picker)]
    pub struct Take {
        /// The emoji to take; none takes the selected one.
        #[serde(default)]
        pub emoji: Option<String>,
        /// The place of the one to take among those listed, from 1.
        #[serde(default)]
        pub nth: Option<usize>,
        /// Whether the picker stays open for more, over a composer.
        #[serde(default)]
        pub keep_open: bool,
    }

    /// Go to the `nth` category of the open picker, from 1: the recent and
    /// common emoji, then the room's image packs with emoji, and then
    /// Unicode's groups in their order. Of the stickers, each pack is one.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = emoji_picker)]
    pub struct ShowCategory {
        /// The category's place, from 1.
        pub nth: usize,
    }
}

/// How many emoji a row of the grid holds.
const COLUMNS: usize = 9;

/// The side of a custom emoji's picture in a cell, in design pixels.
const PICTURE: f32 = 26.;

/// How many stickers a row holds, and a sticker's cell and its picture, in
/// design pixels.
const STICKER_COLUMNS: usize = 4;
const STICKER_CELL: f32 = 81.;
const STICKER: f32 = 68.;

/// How many packs of stickers have a button.
const PACK_BUTTONS: usize = 11;

/// How many of the last picked emoji are kept: two rows.
const RECENT: usize = 2 * COLUMNS;

/// A cell's side, in design pixels.
const CELL: f32 = 36.;

/// The categories after the first, with the emoji that stands for each on
/// its button and its name.
const GROUPS: [(Group, &str, &str); 9] = [
    (Group::SmileysAndEmotion, "\u{1f600}", "Smileys and emotion"),
    (Group::PeopleAndBody, "\u{1f44b}", "People and body"),
    (Group::AnimalsAndNature, "\u{1f98a}", "Animals and nature"),
    (Group::FoodAndDrink, "\u{1f34e}", "Food and drink"),
    (Group::TravelAndPlaces, "\u{1f682}", "Travel and places"),
    (Group::Activities, "\u{26bd}", "Activities"),
    (Group::Objects, "\u{1f4a1}", "Objects"),
    (Group::Symbols, "\u{1f523}", "Symbols"),
    (Group::Flags, "\u{1f3c1}", "Flags"),
];

/// Where a picked emoji goes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum For {
    /// The panel's composer.
    Composer,
    /// A reaction to this row.
    Reaction(RowKey),
    /// A reaction to the ticked rows (D1011).
    Ticked,
}

/// What a cell of the grid holds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cell {
    Emoji(&'static Emoji),
    /// A picture of a pack: the pack's place among the packs, and the
    /// picture's in it.
    Picture(usize, usize),
}

/// A line of the list: a category's heading, or a row of the grid by its
/// place among the grid's rows.
#[derive(Clone)]
enum Line {
    Heading(SharedString),
    Cells(usize),
}

/// What the picker lists its lines from.
struct Offered {
    /// The first category's heading and emoji, as they were when the picker
    /// opened, so that nothing moves under the pointer.
    first: (&'static str, Vec<&'static Emoji>),
    /// What was used, which stands first among equals (D517).
    used: Vec<SharedString>,
    packs: Arc<[ImagePack]>,
    /// Whether it lists the stickers.
    stickers: bool,
}

impl Offered {
    fn takes(&self) -> fn(&PackImage) -> bool {
        if self.stickers {
            |image| image.sticker
        } else {
            |image| image.emoji
        }
    }

    /// The picture in `cell`, and its pack.
    fn picture(&self, cell: Cell) -> Option<(&ImagePack, &PackImage)> {
        let Cell::Picture(pack, image) = cell else {
            return None;
        };
        let pack = self.packs.get(pack)?;
        Some((pack, pack.images.get(image)?))
    }

    /// The cells of each pack that has some to show, with its name.
    fn by_pack(&self) -> Vec<(SharedString, Vec<Cell>)> {
        let takes = self.takes();
        let packs = self.packs.iter().enumerate().map(|(n, pack)| {
            let images = pack.images.iter().enumerate();
            let images = images.filter(|(_, image)| takes(image));
            let cells = images.map(|(at, _)| Cell::Picture(n, at)).collect();
            (pack_name(pack), cells)
        });
        packs
            .filter(|(_, cells): &(_, Vec<Cell>)| !cells.is_empty())
            .collect()
    }
}

/// What the picker lists: its lines, the grid's rows, and the row each
/// category starts at.
#[derive(Default)]
struct Listed {
    lines: Vec<Line>,
    rows: Vec<Vec<Cell>>,
    /// Empty while the filter holds something.
    starts: Vec<usize>,
    /// How many of the categories are packs.
    packs: usize,
}

impl Listed {
    fn section(&mut self, heading: SharedString, cells: &[Cell], columns: usize) {
        self.lines.push(Line::Heading(heading));
        for row in cells.chunks(columns) {
            self.lines.push(Line::Cells(self.rows.len()));
            self.rows.push(row.to_vec());
        }
    }

    /// Every category: the first one, the packs, and Unicode's; or the packs
    /// alone, of stickers.
    fn all(of: &Offered) -> Self {
        let mut all = Self::default();
        let packs = of.by_pack();
        all.packs = packs.len();
        if of.stickers {
            for (name, cells) in packs {
                all.starts.push(all.rows.len());
                all.section(name, &cells, STICKER_COLUMNS);
            }
            return all;
        }
        let known = |emoji: Vec<&'static Emoji>| -> Vec<Cell> {
            emoji.into_iter().map(Cell::Emoji).collect()
        };
        let first = std::iter::once((of.first.0.into(), known(of.first.1.clone())));
        let groups = GROUPS
            .iter()
            .map(|(group, _, name)| ((*name).into(), known(group.emojis().collect())));
        for (name, cells) in first.chain(packs).chain(groups) {
            all.starts.push(all.rows.len());
            all.section(name, &cells, COLUMNS);
        }
        all
    }

    /// What the filter finds for `query`, the best first (D517).
    fn found(query: &str, of: &Offered) -> Self {
        let search = Search {
            unicode: !of.stickers,
            packs: &of.packs,
            takes: of.takes(),
            words: true,
            used: &of.used,
        };
        let found: Vec<Cell> = search
            .found(query)
            .into_iter()
            .map(|(one, _)| match one {
                Found::Emoji(emoji) => Cell::Emoji(emoji),
                Found::Picture(n, at) => Cell::Picture(n, at),
            })
            .collect();
        let mut all = Self::default();
        if !found.is_empty() {
            let columns = if of.stickers {
                STICKER_COLUMNS
            } else {
                COLUMNS
            };
            all.section("Found".into(), &found, columns);
        }
        all
    }

    /// Where `cell` is, as `now` numbers the packs.
    fn place_of(&self, is: impl Fn(Cell) -> bool) -> Option<GridPlace> {
        self.rows.iter().enumerate().find_map(|(row, cells)| {
            let column = cells.iter().position(|cell| is(*cell))?;
            Some(GridPlace { row, column })
        })
    }

    fn at(&self, place: GridPlace) -> Option<Cell> {
        self.rows.get(place.row)?.get(place.column).copied()
    }

    /// How many emoji stand before `place`, and how many there are.
    fn count_to(&self, place: GridPlace) -> (usize, usize) {
        let before: usize = self.rows.iter().take(place.row).map(Vec::len).sum();
        let count = self.rows.iter().map(Vec::len).sum();
        (before.saturating_add(place.column), count)
    }

    /// The category of grid row `row`, from 0.
    fn category(&self, row: usize) -> Option<usize> {
        self.starts.iter().rposition(|start| *start <= row)
    }

    /// The line of grid row `row`.
    fn line(&self, row: usize) -> Option<usize> {
        self.lines
            .iter()
            .position(|line| matches!(line, Line::Cells(at) if *at == row))
    }
}

/// How the list is scrolled: the lines of the emoji are all one height, and
/// those of the stickers are not.
struct Scrolled {
    emoji: UniformListScrollHandle,
    stickers: ListState,
}

/// How far beyond the list stickers are drawn, in pixels.
const OVERDRAW: f32 = 100.;

/// The open picker, as the workspace holds it.
pub(super) struct OpenPicker {
    at: MessagesAt,
    of: For,
    /// Whether a key opened it.
    by_key: bool,
    view: Entity<EmojiPicker>,
}

impl OpenPicker {
    /// Whether it is open over `at` for `of`.
    pub(super) fn is_over(&self, at: MessagesAt, of: For) -> bool {
        self.at == at && self.of == of
    }

    /// Turns it to the stickers.
    pub(super) fn show_stickers(&self, window: &mut Window, cx: &mut Context<'_, Workspace>) {
        self.view
            .update(cx, |picker, cx| picker.turn(true, window, cx));
    }

    /// The image packs of `room` through account `account` came.
    pub(super) fn packs_loaded(
        &self,
        (account, room): (usize, RoomKey),
        packs: &Arc<[ImagePack]>,
        cx: &mut Context<'_, Workspace>,
    ) {
        if (self.at.account, self.at.room) == (account, room) {
            self.view
                .update(cx, |picker, cx| picker.packs_loaded(Arc::clone(packs), cx));
        }
    }

    /// Has the stickers' heights measured again: the text size changed.
    pub(super) fn remeasure(&self, cx: &Context<'_, Workspace>) {
        self.view.read(cx).scroll.stickers.remeasure();
    }
}

/// What the open picker shows and does.
pub(super) struct EmojiPicker {
    workspace: WeakEntity<Workspace>,
    at: MessagesAt,
    of: For,
    filter: Entity<InputState>,
    offered: Offered,
    listed: Listed,
    selected: GridPlace,
    /// The skin tone the emoji are shown and taken in, by its place in
    /// `TONES`.
    tone: usize,
    scroll: Scrolled,
    /// Whether the room's messages are encrypted, which its pictures are not.
    encrypted: bool,
    tokens: Tokens,
    _subscription: Subscription,
}

/// The first cell.
const FIRST: GridPlace = GridPlace { row: 0, column: 0 };

/// The filter's hint.
const PLACEHOLDER: &str = "Search emoji";
/// The same among the stickers.
const SEARCH_STICKERS: &str = "Search stickers";

/// The filter's words for assistive technology.
fn accessibility(hint: &'static str) -> InputAccessibility {
    InputAccessibility::new(Some(Role::SearchInput))
        .with_label(Some(hint.into()))
        .with_placeholder(Some(hint.into()))
        .with_accessibility_id(Some("kyubi.emoji_picker.query".into()))
}

impl EmojiPicker {
    fn new(
        workspace: WeakEntity<Workspace>,
        (at, of): (MessagesAt, For),
        (used, tone): (Vec<SharedString>, usize),
        (packs, encrypted): (Arc<[ImagePack]>, bool),
        tokens: Tokens,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let filter = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(PLACEHOLDER);
            state.set_accessibility(accessibility(PLACEHOLDER));
            state
        });
        let subscription =
            cx.subscribe_in(&filter, window, |this, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.list(cx);
                }
            });
        let recent: Vec<_> = used.iter().filter_map(|key| emojis::get(key)).collect();
        // The common ones stay in reach behind the recent ones.
        let common = emoji_table::common();
        let name = match recent.len() {
            0 => "Common",
            RECENT.. => "Recent",
            _ => "Recent and common",
        };
        let common = common.into_iter().filter(|e| !recent.contains(e));
        let mut listed: Vec<_> = recent.iter().copied().chain(common).collect();
        listed.truncate(RECENT);
        let offered = Offered {
            first: (name, listed),
            used,
            packs,
            stickers: false,
        };
        Self {
            workspace,
            at,
            of,
            filter,
            listed: Listed::all(&offered),
            offered,
            selected: FIRST,
            tone,
            scroll: Scrolled {
                emoji: UniformListScrollHandle::new(),
                stickers: ListState::new(0, ListAlignment::Top, gpui::px(OVERDRAW)),
            },
            encrypted,
            tokens,
            _subscription: subscription,
        }
    }

    /// Lists what the filter asks for, with the first cell selected.
    fn list(&mut self, cx: &mut Context<'_, Self>) {
        self.relist(cx);
        self.select(FIRST, ScrollStrategy::Top, cx);
    }

    fn relist(&mut self, cx: &App) {
        let query = self.filter.read(cx).value();
        self.listed = if query.trim().is_empty() {
            Listed::all(&self.offered)
        } else {
            Listed::found(&query, &self.offered)
        };
        if self.offered.stickers {
            self.scroll.stickers.reset(self.listed.lines.len());
        }
    }

    /// Lists the pictures of `packs`, which came while the picker is open,
    /// and keeps what is selected.
    fn packs_loaded(&mut self, packs: Arc<[ImagePack]>, cx: &mut Context<'_, Self>) {
        let selected = self.listed.at(self.selected);
        let picture = selected
            .and_then(|cell| self.offered.picture(cell))
            .map(|(_, image)| image.picture);
        self.offered.packs = packs;
        self.relist(cx);
        let offered = &self.offered;
        let place = self.listed.place_of(|cell| match picture {
            Some(picture) => offered
                .picture(cell)
                .is_some_and(|(_, image)| image.picture == picture),
            None => Some(cell) == selected,
        });
        self.select(place.unwrap_or(FIRST), ScrollStrategy::Nearest, cx);
    }

    /// Turns to the stickers, or back to the emoji.
    fn turn(&mut self, stickers: bool, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.offered.stickers == stickers {
            return;
        }
        if self.of != For::Composer {
            let _gone = self.workspace.update(cx, |ws, cx| {
                ws.refuse("Refused: a reaction is an emoji", cx);
            });
            return;
        }
        self.offered.stickers = stickers;
        let hint = if stickers {
            SEARCH_STICKERS
        } else {
            PLACEHOLDER
        };
        self.filter.update(cx, |state, cx| {
            state.set_placeholder(hint, window, cx);
            state.set_accessibility(accessibility(hint));
        });
        self.list(cx);
    }

    /// Selects `place` and shows it.
    fn select(&mut self, place: GridPlace, show: ScrollStrategy, cx: &mut Context<'_, Self>) {
        self.selected = place;
        if let Some(line) = self.listed.line(place.row) {
            // A category's first row is shown with its heading.
            let headed = self.listed.starts.contains(&place.row) || place.row == 0;
            let line = line - usize::from(headed);
            if self.offered.stickers {
                let shown = &self.scroll.stickers;
                match show {
                    ScrollStrategy::Top => shown.scroll_to(ListOffset {
                        item_ix: line,
                        offset_in_item: gpui::px(0.),
                    }),
                    _ => shown.scroll_to_reveal_item(line),
                }
            } else {
                self.scroll.emoji.scroll_to_item(line, show);
            }
        }
        self.changed(cx);
    }

    /// The selection is in the panel's snapshot too.
    fn changed(&self, cx: &mut Context<'_, Self>) {
        cx.notify();
        let workspace = self.workspace.clone();
        cx.defer(move |cx| {
            let _gone = workspace.update(cx, |ws, cx| {
                ws.data_revision += 1;
                cx.notify();
            });
        });
    }

    /// What is in `cell`, an emoji in the tone they are taken in.
    fn toned(&self, cell: Cell) -> Cell {
        match cell {
            Cell::Emoji(emoji) => Cell::Emoji(emoji_table::toned(emoji, self.tone)),
            picture @ Cell::Picture(..) => picture,
        }
    }

    /// What assistive technology calls what is in `cell`: a picture with the
    /// pack it is from.
    fn label(&self, cell: Cell) -> SharedString {
        match (cell, self.offered.picture(cell)) {
            (Cell::Emoji(emoji), _) => emoji.name().into(),
            (Cell::Picture(..), Some((pack, image))) => {
                format!("{}, {}", self.name(image), pack_name(pack)).into()
            }
            (Cell::Picture(..), None) => "Picture".into(),
        }
    }

    /// What a picture is called: an emoji `:name:`, and a sticker what it
    /// shows.
    fn name(&self, image: &PackImage) -> String {
        if self.offered.stickers {
            image.description.to_string()
        } else {
            written(image)
        }
    }

    /// Goes to the next skin tone, and after the last to none.
    fn next_tone(&mut self, cx: &mut Context<'_, Self>) {
        self.tone = menu_move(TONES.len(), self.tone, MenuStep::Next);
        let tone = self.tone;
        let _gone = self.workspace.update(cx, |ws, _| ws.emoji_tone = tone);
        self.changed(cx);
    }

    fn step(&mut self, step: GridStep, cx: &mut Context<'_, Self>) {
        let rows: Vec<usize> = self.listed.rows.iter().map(Vec::len).collect();
        let place = grid_move(&rows, self.selected, step);
        self.select(place, ScrollStrategy::Nearest, cx);
    }

    /// Shows category `nth`, from 0, with an empty filter.
    fn show(&mut self, nth: usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.listed.starts.is_empty() {
            self.filter
                .update(cx, |state, cx| state.set_value("", window, cx));
            self.list(cx);
        }
        if let Some(&row) = self.listed.starts.get(nth) {
            self.select(GridPlace { row, column: 0 }, ScrollStrategy::Top, cx);
        }
    }

    /// Steps to the category after or before the selected one's.
    fn step_category(&mut self, next: bool, window: &mut Window, cx: &mut Context<'_, Self>) {
        let now = self.listed.category(self.selected.row);
        let to = match (now, next) {
            (None, _) => 0,
            (Some(now), true) => (now + 1).min(self.listed.starts.len() - 1),
            (Some(now), false) => now.saturating_sub(1),
        };
        self.show(to, window, cx);
    }

    fn take(&mut self, asked: &actions::Take, window: &mut Window, cx: &mut Context<'_, Self>) {
        let cell = match (&asked.emoji, asked.nth) {
            (Some(text), _) => emojis::get(text).map(Cell::Emoji),
            (None, Some(nth)) => {
                let mut cells = self.listed.rows.iter().flatten();
                let cell = nth.checked_sub(1).and_then(|nth| cells.nth(nth));
                cell.map(|cell| self.toned(*cell))
            }
            (None, None) => self.listed.at(self.selected).map(|cell| self.toned(cell)),
        };
        let taken = cell.and_then(|cell| match cell {
            Cell::Emoji(emoji) => Some(Taken::Emoji(emoji)),
            Cell::Picture(..) => {
                let (_, image) = self.offered.picture(cell)?;
                Some(if self.offered.stickers {
                    Taken::Sticker(image.clone())
                } else {
                    Taken::Custom(image.clone())
                })
            }
        });
        let (at, of, keep_open) = (self.at, self.of, asked.keep_open);
        let none = if self.offered.stickers {
            "Refused: select a sticker first"
        } else {
            "Refused: select an emoji first"
        };
        let _gone = self.workspace.update(cx, |ws, cx| match taken {
            Some(taken) => ws.emoji_taken(at, of, taken, keep_open, window, cx),
            None => ws.refuse(none, cx),
        });
    }

    fn close(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let _gone = self
            .workspace
            .update(cx, |ws, cx| ws.close_emoji_picker(window, cx));
    }

    /// The picker for its panel's snapshot.
    fn snap(&self, cx: &App) -> EmojiPickerSnap {
        let selected = self.listed.at(self.selected).map(|cell| self.toned(cell));
        let picture = selected.and_then(|cell| self.offered.picture(cell));
        EmojiPickerSnap {
            of: match self.of {
                For::Composer => "composer",
                For::Reaction(_) => "reaction",
                For::Ticked => "reactions",
            },
            shows: if self.offered.stickers {
                "stickers"
            } else {
                "emoji"
            },
            query_chars: self.filter.read(cx).value().chars().count(),
            listed: self.listed.rows.iter().map(Vec::len).sum(),
            category: picture
                .map(|(pack, _)| pack_name(pack))
                .or_else(|| self.heading(self.listed.category(self.selected.row)?))
                .map(String::from),
            selected: match (selected, picture) {
                (_, Some((_, image))) => Some(written(image)),
                (Some(Cell::Emoji(emoji)), _) => Some(emoji.as_str().to_owned()),
                _ => None,
            },
            picture: picture.is_some(),
        }
    }

    /// The heading of category `nth`, from 0.
    fn heading(&self, nth: usize) -> Option<SharedString> {
        let mut headings = self.listed.lines.iter().filter_map(|line| match line {
            Line::Heading(heading) => Some(heading),
            Line::Cells(_) => None,
        });
        headings.nth(nth).cloned()
    }

    /// Line `n` of the list.
    fn line(&self, n: usize, cx: &mut Context<'_, Self>) -> Option<AnyElement> {
        let t = &self.tokens;
        Some(match self.listed.lines.get(n)? {
            Line::Heading(heading) => div()
                .id(SharedString::from(format!("emoji-heading-{n}")))
                .role(Role::Heading)
                .aria_label(heading.clone())
                .h(scaled(CELL))
                .px(scaled(6.))
                .pb(spaced(4.))
                .flex()
                .items_end()
                .text_size(scaled(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.text_muted)
                .child(crate::emoji::text(heading.clone()))
                .into_any_element(),
            Line::Cells(row) => {
                let row = *row;
                let cells = self.listed.rows.get(row).into_iter().flatten().enumerate();
                div()
                    .id(SharedString::from(format!("emoji-row-{row}")))
                    .role(Role::Row)
                    .aria_label(format!("Row {}", row + 1))
                    .flex()
                    .flex_row()
                    .children(
                        cells.map(|(column, cell)| self.cell(GridPlace { row, column }, *cell, cx)),
                    )
                    .into_any_element()
            }
        })
    }

    /// What is drawn for `cell`: an emoji by its character, which has the size
    /// around it, and a picture `side` design pixels high, or its name while
    /// it is held back or failed.
    fn face(&self, cell: Cell, side: f32, cx: &App) -> AnyElement {
        let Some((_, image)) = self.offered.picture(cell) else {
            let emoji = match self.toned(cell) {
                Cell::Emoji(emoji) => emoji.as_str(),
                Cell::Picture(..) => "",
            };
            return crate::emoji::reaction_key(emoji).into_any_element();
        };
        let shown = self.workspace.upgrade().and_then(|workspace| {
            let workspace = workspace.read(cx);
            let shown = workspace.pack_picture(self.at.account, self.at.room, image.picture);
            placed(shown, side)
        });
        shown.map_or_else(
            || {
                div()
                    .max_w_full()
                    .truncate()
                    .text_size(scaled(10.))
                    .text_color(self.tokens.text_muted)
                    .child(crate::emoji::text(image.shortcode.to_string()))
                    .into_any_element()
            },
            Div::into_any_element,
        )
    }

    fn cell(
        &self,
        place: GridPlace,
        cell: Cell,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let t = &self.tokens;
        let (side, picture) = if self.offered.stickers {
            (STICKER_CELL, STICKER)
        } else {
            (CELL, PICTURE)
        };
        let nth = self.listed.count_to(place).0 + 1;
        let GridPlace { row, column } = place;
        let selected = place == self.selected;
        div()
            .id(SharedString::from(format!("emoji-{row}-{column}")))
            .role(Role::GridCell)
            .aria_label(self.label(cell))
            .aria_selected(selected)
            .pressable(
                format!("kyubi.emoji_picker.{}.{}", row + 1, column + 1),
                move |click, window, cx| {
                    let take = actions::Take {
                        nth: Some(nth),
                        keep_open: click.modifiers().shift,
                        ..actions::Take::default()
                    };
                    window.dispatch_action(Box::new(take), cx);
                },
            )
            .debug_selector(|| format!("emoji-{row}-{column}"))
            // The pointer selects as it moves, not as the list scrolls
            // under it, so that the keys keep what they selected.
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if this.selected != place {
                    this.selected = place;
                    this.changed(cx);
                }
            }))
            .cursor_pointer()
            .flex_none()
            .size(scaled(side))
            .flex()
            .items_center()
            .justify_center()
            .rounded(RADIUS_CONTROL)
            .when(selected, |d| d.bg(t.selection))
            .text_size(scaled(20.))
            .child(self.face(cell, picture, cx))
    }

    /// The filter's field.
    fn query(&self, focus: FocusHandle) -> impl IntoElement + use<> {
        let t = &self.tokens;
        div()
            .flex_1()
            .min_w_0()
            .relative()
            .h(scaled(32.))
            .px(scaled(8.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .rounded(RADIUS_CONTROL)
            .border(FOCUS)
            .border_color(t.accent)
            .child(icon(Icon::Search, 14.).text_color(t.text_muted))
            .child(div().flex_1().child(Input::new(&self.filter)))
            .child(crate::a11y::field_target("kyubi.emoji_picker.query", focus))
    }

    /// The button that goes to the next skin tone: a hand in the one in use.
    fn tone_button(&self) -> impl IntoElement + use<> {
        let t = &self.tokens;
        let name = TONES.get(self.tone).map_or("none", |(_, name)| name);
        let hand = emojis::get("\u{270b}").map(|hand| emoji_table::toned(hand, self.tone));
        div()
            .id("emoji-tone")
            .role(Role::Button)
            .aria_label(format!("Skin tone: {name}"))
            .pressable(
                "kyubi.emoji_picker.tone",
                click_handler(None, Box::new(actions::NextTone)),
            )
            .debug_selector(|| "emoji-tone".to_owned())
            .cursor_pointer()
            .flex_none()
            .size(scaled(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(RADIUS_CONTROL)
            .text_size(scaled(17.))
            .hover(|d| d.bg(t.hover))
            .children(hand.map(|hand| crate::emoji::reaction_key(hand.as_str())))
    }

    /// The categories' buttons.
    fn categories(&self, cx: &App) -> impl IntoElement + use<> {
        let t = &self.tokens;
        let now = self.listed.category(self.selected.row);
        div()
            .id("emoji-categories")
            .role(Role::Group)
            .aria_label("Categories")
            .flex()
            .flex_row()
            .map(|d| {
                // The packs' buttons are few, and stand together.
                if self.offered.stickers {
                    d.gap(scaled(4.))
                } else {
                    d.justify_between()
                }
            })
            .children(self.buttons().into_iter().enumerate().map(|(n, button)| {
                let here = now.is_some_and(|now| button.of.contains(&now));
                let to = button.of.start + 1;
                div()
                    .id(SharedString::from(format!("emoji-category-{n}")))
                    .role(Role::Button)
                    .aria_label(button.name)
                    .aria_selected(here)
                    .pressable(
                        format!("kyubi.emoji_picker.category.{}", n + 1),
                        click_handler(None, Box::new(actions::ShowCategory { nth: to })),
                    )
                    .debug_selector(|| format!("emoji-category-{n}"))
                    .cursor_pointer()
                    .flex_none()
                    .size(scaled(29.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(RADIUS_CONTROL)
                    .text_size(scaled(15.))
                    .when(here, |d| d.bg(t.selection))
                    .when(!here, |d| d.hover(|d| d.bg(t.hover).opacity(1.)))
                    .when(!here, |d| d.opacity(t.fade(0.7)))
                    .child(self.face(button.face, 19., cx))
            }))
    }

    /// The buttons of the categories: one for all the packs of emoji, and one
    /// for each of the first packs of stickers.
    fn buttons(&self) -> Vec<Button> {
        // While the filter holds something, the packs' button is there too.
        let packs = self.offered.by_pack();
        let face = |cells: &[Cell]| cells.first().copied();
        if self.offered.stickers {
            let packs = packs.into_iter().enumerate().take(PACK_BUTTONS);
            let buttons = packs.filter_map(|(n, (name, cells))| {
                Some(Button {
                    face: face(&cells)?,
                    name,
                    of: n..n + 1,
                })
            });
            return buttons.collect();
        }
        let known = |emoji: &str, name: &'static str, n: usize| {
            Some(Button {
                face: Cell::Emoji(emojis::get(emoji)?),
                name: name.into(),
                of: n..n + 1,
            })
        };
        let count = packs.len();
        let first = known("\u{1f552}", self.offered.first.0, 0);
        let custom = packs.first().and_then(|(_, cells)| {
            Some(Button {
                face: face(cells)?,
                name: "Custom emoji".into(),
                of: 1..1 + count,
            })
        });
        let groups = GROUPS.iter().zip(1 + count..);
        let groups = groups.filter_map(|((_, emoji, name), n)| known(emoji, name, n));
        first.into_iter().chain(custom).chain(groups).collect()
    }

    /// The two sides of a composer's picker.
    fn sides(&self, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let t = self.tokens.clone();
        let sides = [
            (false, "Emoji", Icon::React),
            (true, "Stickers", Icon::Sticker),
        ];
        div()
            .id("emoji-sides")
            .role(Role::TabList)
            .aria_label("Emoji or stickers")
            .flex_none()
            .flex()
            .flex_row()
            .gap(scaled(4.))
            .children(sides.map(|(stickers, name, face)| {
                let here = self.offered.stickers == stickers;
                let press = cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.turn(stickers, window, cx);
                });
                let focus = self.filter.read(cx).focus_handle(cx);
                div()
                    .id(name)
                    .role(Role::Tab)
                    .aria_label(name)
                    .aria_selected(here)
                    .pressable(format!("kyubi.emoji_picker.{}", name.to_lowercase()), press)
                    .debug_selector(|| format!("emoji-side-{}", name.to_lowercase()))
                    .cursor_pointer()
                    .flex_1()
                    .h(scaled(28.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .gap(scaled(6.))
                    .rounded(RADIUS_CONTROL)
                    .text_size(scaled(12.5))
                    .when(here, |d| {
                        d.bg(t.selection).font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!here, |d| {
                        let tokens = t.clone();
                        d.text_color(t.text_muted).hover(|d| d.bg(t.hover)).tooltip(
                            move |window, cx| {
                                let turn = actions::ToggleStickers;
                                let keys = shortcut(&turn, &focus, window, cx);
                                plain_tip(tokens.clone(), name.into(), keys)(window, cx)
                            },
                        )
                    })
                    .child(icon(face, 14.).text_color(if here { t.text } else { t.text_muted }))
                    .child(name)
            }))
    }

    /// What the list says while it has nothing to show.
    fn nothing(&self, cx: &App) -> &'static str {
        if !self.filter.read(cx).value().trim().is_empty() {
            return if self.offered.stickers {
                "No sticker by that name"
            } else {
                "No emoji by that name"
            };
        }
        "No stickers here. They come from the image packs of this room, of its spaces and of \
         your account."
    }

    /// The selected emoji, larger, with its name and its short code.
    fn footer(&self, cx: &App) -> impl IntoElement + use<> {
        let t = &self.tokens;
        // Named without its tone, which the hand beside the filter names.
        let selected = self.listed.at(self.selected);
        div()
            .id("emoji-selected")
            .flex_none()
            .h(scaled(58.))
            .px(scaled(6.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(10.))
            .border_t(OUTLINE)
            .border_color(t.divider)
            .map(|d| match selected {
                // The rest is spoken as the choice moves.
                None => d
                    .role(Role::Status)
                    .aria_label(self.nothing(cx))
                    .text_size(scaled(12.5))
                    .text_color(t.text_muted)
                    .child(self.nothing(cx)),
                Some(cell @ Cell::Picture(..)) => {
                    d.child(self.face(cell, LARGE, cx))
                        .children(self.offered.picture(cell).map(|(pack, image)| {
                            // A picture is fetched as it is, whoever may read the
                            // messages around it (D512).
                            let from = from_pack(pack);
                            let from = if self.encrypted {
                                format!("{from}. The picture is not encrypted")
                            } else {
                                from
                            };
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(scaled(12.5))
                                        .child(crate::emoji::text(self.name(image))),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(scaled(11.))
                                        .text_color(t.text_muted)
                                        .child(crate::emoji::text(from)),
                                )
                        }))
                }
                Some(Cell::Emoji(emoji)) => {
                    let large = Large::called_as(emoji_table::toned(emoji, self.tone), emoji);
                    d.child(key_drawn(&large.key, LARGE))
                        .children(large.words(t))
                }
            })
    }
}

/// A button of the categories: what it shows, its name, and the categories
/// it stands for.
struct Button {
    face: Cell,
    name: SharedString,
    of: Range<usize>,
}

/// What is taken from the picker.
enum Taken {
    Emoji(&'static Emoji),
    Custom(PackImage),
    Sticker(PackImage),
}

/// The key of a reaction with what was `taken`.
fn reaction_key(taken: Taken) -> String {
    match taken {
        Taken::Emoji(emoji) => emoji.as_str().to_owned(),
        Taken::Custom(image) | Taken::Sticker(image) => image.uri.to_string(),
    }
}

impl Render for EmojiPicker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let label = match self.of {
            For::Composer if self.offered.stickers => "Stickers",
            For::Composer => "Emoji",
            For::Reaction(_) => "React with an emoji",
            For::Ticked => "React to the selected messages",
        };
        let lines = if self.offered.stickers {
            let line = cx.processor(|this, n: usize, _, cx| {
                this.line(n, cx)
                    .unwrap_or_else(|| gpui::Empty.into_any_element())
            });
            list(self.scroll.stickers.clone(), line)
                .flex_1()
                .min_h_0()
                .into_any_element()
        } else {
            uniform_list(
                "emoji-lines",
                self.listed.lines.len(),
                cx.processor(|this, range: Range<usize>, _, cx| {
                    range.filter_map(|n| this.line(n, cx)).collect()
                }),
            )
            .flex_1()
            .min_h_0()
            .track_scroll(&self.scroll.emoji)
            .into_any_element()
        };
        let focus = self.filter.read(cx).focus_handle(cx);
        // The keys stay in the filter, so what they chose is spoken here.
        let (at, count) = self.listed.count_to(self.selected);
        let chosen = self.listed.at(self.selected).map(|cell| self.label(cell));
        let chosen =
            live_region::selection("kyubi.emoji_picker.selection", chosen.as_deref(), at, count);
        let sides = (self.of == For::Composer).then(|| self.sides(cx));
        let t = &self.tokens;
        div()
            .id("emoji-picker")
            .role(Role::Dialog)
            .aria_label(label)
            .accessibility_id("kyubi.emoji_picker")
            .debug_selector(|| "emoji-picker".to_owned())
            .key_context("EmojiPicker")
            .relative()
            .child(crate::paint::overlay_mark())
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                // The filter keeps the focus.
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_mouse_down_out(cx.listener(|this, _, window, cx| this.close(window, cx)))
            .on_action(cx.listener(|this, _: &actions::SelectLeft, _, cx| {
                this.step(GridStep::Left, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::SelectRight, _, cx| {
                this.step(GridStep::Right, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::SelectUp, _, cx| {
                this.step(GridStep::Up, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::SelectDown, _, cx| {
                this.step(GridStep::Down, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::NextCategory, w, cx| {
                this.step_category(true, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::PrevCategory, w, cx| {
                this.step_category(false, w, cx);
            }))
            .on_action(cx.listener(|this, a: &actions::ShowCategory, w, cx| {
                this.show(a.nth.saturating_sub(1), w, cx);
            }))
            .on_action(cx.listener(|this, a: &actions::Take, w, cx| this.take(a, w, cx)))
            .on_action(cx.listener(|this, _: &actions::NextTone, _, cx| this.next_tone(cx)))
            .on_action(cx.listener(|this, _: &actions::ToggleStickers, w, cx| {
                this.turn(!this.offered.stickers, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::Close, w, cx| this.close(w, cx)))
            .w(scaled(CELL.mul_add(9., 18.)))
            .h(scaled(if self.of == For::Composer { 454. } else { 420. }))
            .p(scaled(8.))
            .flex()
            .flex_col()
            .gap(scaled(6.))
            .rounded(RADIUS_OVERLAY)
            .border(OUTLINE)
            .border_color(t.border)
            .bg(t.overlay)
            .text_color(t.text)
            .floats()
            .children(sides)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(6.))
                    .child(self.query(focus))
                    .when(!self.offered.stickers, |d| d.child(self.tone_button())),
            )
            .child(self.categories(cx))
            .child(
                div()
                    .id("emoji-grid")
                    .role(Role::Grid)
                    .aria_label(label)
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(lines),
            )
            .child(self.footer(cx))
            .children(chosen)
    }
}

impl Workspace {
    /// Opens the picker over the panel of `at`.
    pub(super) fn open_emoji_picker(
        &mut self,
        at: MessagesAt,
        of: For,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let workspace = cx.entity().downgrade();
        // Behind what was picked in this window, what the account sends most
        // (D515).
        let used = self.used_emoji(at.account);
        let tone = self.emoji_tone;
        let tokens = self.tokens.clone();
        // The packs known by now are listed at once, and the picker gets the
        // rest as they come.
        let encrypted = self
            .accounts
            .get(at.account)
            .and_then(|model| Self::timeline_entry(model, at.room))
            .is_some_and(|entry| entry.encrypted);
        let packs = (self.image_packs(at.account, at.room), encrypted);
        self.load_packs((at.account, at.room), false);
        let picker = cx.new(|cx| {
            EmojiPicker::new(workspace, (at, of), (used, tone), packs, tokens, window, cx)
        });
        let filter = picker.read(cx).filter.clone();
        window.focus(&filter.read(cx).focus_handle(cx), cx);
        self.emoji_picker = Some(OpenPicker {
            at,
            of,
            by_key: last_input(window) == LastInput::Key,
            view: picker,
        });
        self.data_revision += 1;
        cx.notify();
    }

    /// Whether the picker is open for a reaction to message `key` of panel
    /// `p`, and then whether a key opened it.
    pub(super) fn picking_reaction(&self, p: u64, key: RowKey) -> Option<bool> {
        let open = self.emoji_picker.as_ref()?;
        (open.at.panel.raw() == p && open.of == For::Reaction(key)).then_some(open.by_key)
    }

    /// Whether the picker is open for a reaction to a message of `panel`.
    pub(super) fn reacting_in(&self, panel: u64) -> bool {
        let open = self.emoji_picker.as_ref();
        open.is_some_and(|open| open.at.panel.raw() == panel && matches!(open.of, For::Reaction(_)))
    }

    /// `composer::PickEmoji`: opens the picker for the focused panel's
    /// composer.
    pub(super) fn pick_emoji(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        if self.refuse_read_only(panel, cx) {
            return;
        }
        let at = self.messages_at(panel);
        match at.filter(|at| self.composer_at(*at).is_some()) {
            Some(at) => self.open_emoji_picker(at, For::Composer, window, cx),
            None => self.refuse("Refused: go to a room first", cx),
        }
    }

    /// `timeline::PickReaction`: opens the picker for the selected message.
    /// The emoji picked goes to that message, wherever the selection moves
    /// meanwhile.
    pub(super) fn pick_reaction(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        if self.refuse_read_only(panel, cx) || self.act_on_ticked(MessageAct::React, window, cx) {
            return;
        }
        if let Some((at, row)) = self.chosen_in_focus(cx) {
            if let Some(why) = super::row_actions::no_message(&row) {
                self.status = Some(why.into());
                cx.notify();
                return;
            }
            self.open_emoji_picker(at, For::Reaction(row.key), window, cx);
        }
    }

    /// The same for the ticked messages of the focused timeline: the emoji
    /// picked goes to those that are ticked then.
    pub(super) fn pick_reaction_to_ticked(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(at) = self.messages_at(self.layout.focused_panel()) {
            self.open_emoji_picker(at, For::Ticked, window, cx);
        }
    }

    /// Gives the keys to what the closed picker lay over: the media viewer
    /// (D303) or the focused panel.
    fn keys_under_picker(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        match &self.viewer {
            Some(viewer) => window.focus(&viewer.focus_handle(cx), cx),
            None => self.sync_focus(window, cx),
        }
    }

    /// Closes the picker and gives the keys back to where they were.
    fn close_emoji_picker(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(OpenPicker { at, of, .. }) = self.emoji_picker.take() else {
            return;
        };
        self.keys_under_picker(window, cx);
        if of == For::Composer && at.panel == self.layout.focused_panel() {
            self.focus_composer_at(at, window, cx);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Puts what was `taken` where the picker was asked for it.
    fn emoji_taken(
        &mut self,
        at: MessagesAt,
        of: For,
        taken: Taken,
        keep_open: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Taken::Emoji(emoji) = taken {
            // Kept without its tone, and shown in the one in use.
            let plain = emoji_table::toned(emoji, 0);
            self.recent_emoji.retain(|e| *e != plain);
            self.recent_emoji.insert(0, plain);
            self.recent_emoji.truncate(RECENT);
        }
        if !(keep_open && of == For::Composer) {
            self.close_emoji_picker(window, cx);
        }
        match (of, taken) {
            (_, Taken::Sticker(image)) => self.sticker_taken(at, image, window, cx),
            (For::Composer, Taken::Emoji(emoji)) => {
                self.put_emoji(at, emoji.as_str(), window, cx);
            }
            (For::Composer, Taken::Custom(image)) => {
                self.put_custom_emoji(at, &image, window, cx);
            }
            (For::Ticked, taken) => {
                self.react_to_ticked(at.panel.raw(), reaction_key(taken), window, cx);
            }
            (For::Reaction(key), taken) => match self.row_of(at, key).cloned() {
                Some(row) => {
                    self.react_at(at, reaction_key(taken), &row, window, cx);
                }
                None => self.refuse("Refused: the message picked for is not here any more", cx),
            },
        }
    }

    /// Closes the picker of a panel that is gone, shows something else or
    /// has become read-only, in every frame.
    pub(super) fn keep_emoji_picker(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let at = self.emoji_picker.as_ref().map(|picker| picker.at);
        if at.is_some_and(|at| {
            at.panel != self.layout.focused_panel()
                || self.messages_at(at.panel) != Some(at)
                || self.reads_only(at.panel)
        }) {
            self.emoji_picker = None;
            self.keys_under_picker(window, cx);
        }
    }

    /// The picker over panel `p`, in a line of no height above its composer,
    /// or the picker of the media viewer over that panel, above its buttons.
    pub(super) fn render_emoji_picker(&self, p: u64, in_viewer: bool) -> Option<Div> {
        let picker = self.emoji_picker.as_ref()?;
        (picker.at.panel.raw() == p && self.viewer.is_some() == in_viewer).then(|| {
            let line = div().relative().flex_none();
            // At the top of the viewer's row of buttons, to leave them seen.
            line.when(in_viewer, Styled::self_start).child(
                div().absolute().top_0().right(scaled(14.)).child(
                    deferred(
                        anchored()
                            .anchor(Anchor::BottomRight)
                            .snap_to_window_with_margin(gpui::px(8.))
                            .child(picker.view.clone()),
                    )
                    .with_priority(1),
                ),
            )
        })
    }

    /// The open picker's filter field, for a view test.
    #[cfg(test)]
    pub(super) fn emoji_filter(&self, cx: &App) -> Option<Entity<InputState>> {
        Some(self.emoji_picker.as_ref()?.view.read(cx).filter.clone())
    }

    /// The picker open over panel `panel`, for its snapshot.
    pub(super) fn emoji_picker_snap(&self, panel: u64, cx: &App) -> Option<EmojiPickerSnap> {
        let picker = self.emoji_picker.as_ref()?;
        (picker.at.panel.raw() == panel).then(|| picker.view.read(cx).snap(cx))
    }
}
