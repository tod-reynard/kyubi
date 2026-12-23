// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The emoji picker of the composers and of reactions
//! ([D411](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#the-emoji-picker)):
//! every emoji by category under a filter, over the panel that asked.
//!
//! The filter has the focus while the picker is open, and the keys that move
//! in the grid are the field's there. Which cell a step selects is the
//! core's `grid_move` (CM-8, CM-9), and what the filter finds
//! `emoji_table.rs`'s over the core's `keys::rank`. An emoji goes to the
//! caret of the composer, or as a reaction to the message the picker was
//! opened for, never to one selected since.

use std::ops::Range;

use emojis::{Emoji, Group};
use gpui::{
    Anchor, AnyElement, App, Context, Div, Entity, FocusHandle, Focusable as _, FontWeight,
    IntoElement, MouseButton, ParentElement as _, Render, Role, ScrollStrategy, SharedString,
    Styled, Subscription, UniformListScrollHandle, WeakEntity, Window, anchored, deferred, div,
    prelude::*, uniform_list,
};
use gpui_base::input::{Input, InputAccessibility, InputEvent, InputState};
use kyubi_core::completion::{GridPlace, GridStep, MenuStep, grid_move, menu_move};
use kyubi_matrix::account::rows::RowKey;

use super::Workspace;
use super::messages_at::MessagesAt;
use super::row_actions::Act;
use crate::a11y::{Pressable as _, click_handler};
use crate::assets::{Icon, icon};
use crate::emoji_table::{self, TONES};
use crate::live_region;
use crate::snapshot::EmojiPickerSnap;
use crate::theme::{RADIUS_CONTROL, RADIUS_OVERLAY, Tokens, scaled};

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
            /// Close the picker without an emoji.
            Close,
        ]
    );

    /// Take an emoji from the open picker: the selected one, or `emoji`.
    /// The picker closes, except for a composer with `keep_open`.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = emoji_picker)]
    pub struct Take {
        /// The emoji to take; none takes the selected one.
        #[serde(default)]
        pub emoji: Option<String>,
        /// Whether the picker stays open for more, over a composer.
        #[serde(default)]
        pub keep_open: bool,
    }

    /// Go to the `nth` category of the open picker, from 1: the recent and
    /// common emoji, and then Unicode's groups in their order.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = emoji_picker)]
    pub struct ShowCategory {
        /// The category's place, from 1.
        pub nth: usize,
    }
}

/// How many emoji a row of the grid holds.
const COLUMNS: usize = 9;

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
}

/// A line of the list: a category's heading, or a row of the grid by its
/// place among the grid's rows.
#[derive(Clone, Copy)]
enum Line {
    Heading(&'static str),
    Cells(usize),
}

/// What the picker lists: its lines, the grid's rows, and the row each
/// category starts at.
#[derive(Default)]
struct Listed {
    lines: Vec<Line>,
    rows: Vec<Vec<&'static Emoji>>,
    /// Empty while the filter holds something.
    starts: Vec<usize>,
}

impl Listed {
    fn section(&mut self, heading: &'static str, emoji: &[&'static Emoji]) {
        self.lines.push(Line::Heading(heading));
        for row in emoji.chunks(COLUMNS) {
            self.lines.push(Line::Cells(self.rows.len()));
            self.rows.push(row.to_vec());
        }
    }

    /// Every category, `first` before Unicode's.
    fn all(first: (&'static str, &[&'static Emoji])) -> Self {
        let mut all = Self {
            starts: vec![0],
            ..Self::default()
        };
        all.section(first.0, first.1);
        for (group, _, name) in GROUPS {
            all.starts.push(all.rows.len());
            all.section(name, &group.emojis().collect::<Vec<_>>());
        }
        all
    }

    /// What the filter finds for `query`.
    fn found(query: &str) -> Self {
        let found = emoji_table::by_any_name(query);
        let mut all = Self::default();
        if !found.is_empty() {
            all.section("Found", &found);
        }
        all
    }

    fn at(&self, place: GridPlace) -> Option<&'static Emoji> {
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

/// The open picker, as the workspace holds it.
pub(super) struct OpenPicker {
    at: MessagesAt,
    of: For,
    view: Entity<EmojiPicker>,
}

/// What the open picker shows and does.
pub(super) struct EmojiPicker {
    workspace: WeakEntity<Workspace>,
    at: MessagesAt,
    of: For,
    filter: Entity<InputState>,
    /// The first category's heading and emoji, as they were when the picker
    /// opened, so that nothing moves under the pointer.
    first: (&'static str, Vec<&'static Emoji>),
    listed: Listed,
    selected: GridPlace,
    /// The skin tone the emoji are shown and taken in, by its place in
    /// `TONES`.
    tone: usize,
    scroll: UniformListScrollHandle,
    tokens: Tokens,
    _subscription: Subscription,
}

/// The first cell.
const FIRST: GridPlace = GridPlace { row: 0, column: 0 };

/// The filter's hint.
const PLACEHOLDER: &str = "Search emoji";

impl EmojiPicker {
    fn new(
        workspace: WeakEntity<Workspace>,
        at: MessagesAt,
        of: For,
        (recent, tone): (&[&'static Emoji], usize),
        tokens: Tokens,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let filter = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(PLACEHOLDER);
            state.set_accessibility(
                InputAccessibility::new(Some(Role::SearchInput))
                    .with_label(Some(PLACEHOLDER.into()))
                    .with_placeholder(Some(PLACEHOLDER.into()))
                    .with_accessibility_id(Some("kyubi.emoji_picker.query".into())),
            );
            state
        });
        let subscription =
            cx.subscribe_in(&filter, window, |this, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.list(cx);
                }
            });
        // The common ones stay in reach behind the recent ones.
        let common = emoji_table::common();
        let name = match recent.len() {
            0 => "Common",
            RECENT.. => "Recent",
            _ => "Recent and common",
        };
        let mut listed = recent.to_vec();
        listed.extend(common.into_iter().filter(|e| !recent.contains(e)));
        listed.truncate(RECENT);
        let first = (name, listed);
        Self {
            workspace,
            at,
            of,
            filter,
            listed: Listed::all((first.0, &first.1)),
            first,
            selected: FIRST,
            tone,
            scroll: UniformListScrollHandle::new(),
            tokens,
            _subscription: subscription,
        }
    }

    /// Lists what the filter asks for, with the first cell selected.
    fn list(&mut self, cx: &mut Context<'_, Self>) {
        let query = self.filter.read(cx).value();
        self.listed = if query.trim().is_empty() {
            Listed::all((self.first.0, &self.first.1))
        } else {
            Listed::found(&query)
        };
        self.select(FIRST, ScrollStrategy::Top, cx);
    }

    /// Selects `place` and shows it.
    fn select(&mut self, place: GridPlace, show: ScrollStrategy, cx: &mut Context<'_, Self>) {
        self.selected = place;
        if let Some(line) = self.listed.line(place.row) {
            // A category's first row is shown with its heading.
            let headed = self.listed.starts.contains(&place.row) || place.row == 0;
            self.scroll.scroll_to_item(line - usize::from(headed), show);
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

    /// The selected emoji, in the tone they are taken in.
    fn shown(&self) -> Option<&'static Emoji> {
        let emoji = self.listed.at(self.selected)?;
        Some(emoji_table::toned(emoji, self.tone))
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
            (Some(now), true) => (now + 1).min(GROUPS.len()),
            (Some(now), false) => now.saturating_sub(1),
        };
        self.show(to, window, cx);
    }

    fn take(&mut self, asked: &actions::Take, window: &mut Window, cx: &mut Context<'_, Self>) {
        let emoji = match &asked.emoji {
            Some(text) => emojis::get(text),
            None => self.shown(),
        };
        let (at, of, keep_open) = (self.at, self.of, asked.keep_open);
        let _gone = self.workspace.update(cx, |ws, cx| match emoji {
            Some(emoji) => ws.emoji_taken(at, of, emoji, keep_open, window, cx),
            None => ws.refuse("Refused: no emoji is selected", cx),
        });
    }

    fn close(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let _gone = self
            .workspace
            .update(cx, |ws, cx| ws.close_emoji_picker(window, cx));
    }

    /// The picker for its panel's snapshot.
    fn snap(&self, cx: &App) -> EmojiPickerSnap {
        EmojiPickerSnap {
            of: match self.of {
                For::Composer => "composer",
                For::Reaction(_) => "reaction",
            },
            query_chars: self.filter.read(cx).value().chars().count(),
            listed: self.listed.rows.iter().map(Vec::len).sum(),
            category: self
                .listed
                .category(self.selected.row)
                .map(|nth| nth.checked_sub(1).map_or(self.first.0, |n| GROUPS[n].2)),
            selected: self.shown().map(Emoji::as_str),
        }
    }

    /// The lines `range` of the list, one element each.
    fn lines(&self, range: Range<usize>, cx: &mut Context<'_, Self>) -> Vec<AnyElement> {
        let t = &self.tokens;
        self.listed
            .lines
            .get(range)
            .unwrap_or_default()
            .iter()
            .map(|line| match *line {
                Line::Heading(heading) => div()
                    .id(heading)
                    .role(Role::Heading)
                    .aria_label(heading)
                    .h(scaled(CELL))
                    .px(scaled(6.))
                    .pb(scaled(4.))
                    .flex()
                    .items_end()
                    .text_size(scaled(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text_muted)
                    .child(heading)
                    .into_any_element(),
                Line::Cells(row) => {
                    let cells = self.listed.rows.get(row).into_iter().flatten().enumerate();
                    div()
                        .id(SharedString::from(format!("emoji-row-{row}")))
                        .role(Role::Row)
                        .aria_label(format!("Row {}", row + 1))
                        .flex()
                        .flex_row()
                        .children(
                            cells.map(|(column, emoji)| {
                                self.cell(GridPlace { row, column }, emoji, cx)
                            }),
                        )
                        .into_any_element()
                }
            })
            .collect()
    }

    fn cell(
        &self,
        place: GridPlace,
        emoji: &'static Emoji,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let t = &self.tokens;
        let emoji = emoji_table::toned(emoji, self.tone);
        let GridPlace { row, column } = place;
        let selected = place == self.selected;
        div()
            .id(SharedString::from(format!("emoji-{row}-{column}")))
            .role(Role::GridCell)
            .aria_label(emoji.name())
            .aria_selected(selected)
            .pressable(
                format!("kyubi.emoji_picker.{}.{}", row + 1, column + 1),
                move |click, window, cx| {
                    let take = actions::Take {
                        emoji: Some(emoji.as_str().to_owned()),
                        keep_open: click.modifiers().shift,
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
            .size(scaled(CELL))
            .flex()
            .items_center()
            .justify_center()
            .rounded(RADIUS_CONTROL)
            .when(selected, |d| d.bg(t.selection))
            .text_size(scaled(20.))
            .child(crate::emoji::reaction_key(emoji.as_str()))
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
            .border_1()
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
    fn categories(&self) -> impl IntoElement {
        let t = &self.tokens;
        let now = self.listed.category(self.selected.row);
        let first = std::iter::once(("\u{1f552}", self.first.0));
        let groups = GROUPS.iter().map(|(_, emoji, name)| (*emoji, *name));
        div()
            .id("emoji-categories")
            .role(Role::Group)
            .aria_label("Categories")
            .flex()
            .flex_row()
            .justify_between()
            .children(first.chain(groups).enumerate().map(|(n, (emoji, name))| {
                let here = now == Some(n);
                div()
                    .id(SharedString::from(format!("emoji-category-{n}")))
                    .role(Role::Button)
                    .aria_label(name)
                    .aria_selected(here)
                    .pressable(
                        format!("kyubi.emoji_picker.category.{}", n + 1),
                        click_handler(None, Box::new(actions::ShowCategory { nth: n + 1 })),
                    )
                    .debug_selector(|| format!("emoji-category-{n}"))
                    .cursor_pointer()
                    .flex_none()
                    .size(scaled(30.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(RADIUS_CONTROL)
                    .text_size(scaled(15.))
                    .when(here, |d| d.bg(t.selection))
                    .when(!here, |d| d.hover(|d| d.bg(t.hover).opacity(1.)))
                    .when(!here, |d| d.opacity(t.fade(0.7)))
                    .child(crate::emoji::reaction_key(emoji))
            }))
    }

    /// The selected emoji, larger, with its name and its short code.
    fn footer(&self) -> impl IntoElement {
        let t = &self.tokens;
        // Named without its tone, which the hand beside the filter names.
        let selected = self.listed.at(self.selected);
        div()
            .id("emoji-selected")
            .flex_none()
            .h(scaled(38.))
            .px(scaled(6.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(10.))
            .border_t_1()
            .border_color(t.divider)
            .map(|d| match selected {
                // The rest is spoken as the choice moves.
                None => d
                    .role(Role::Status)
                    .aria_label("No emoji by that name")
                    .text_size(scaled(12.5))
                    .text_color(t.text_muted)
                    .child("No emoji by that name"),
                Some(emoji) => d
                    .child(div().flex_none().text_size(scaled(22.)).child(
                        crate::emoji::reaction_key(emoji_table::toned(emoji, self.tone).as_str()),
                    ))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(scaled(12.5))
                            .child(emoji.name()),
                    )
                    .children(emoji.shortcode().map(|code| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(scaled(11.5))
                            .text_color(t.text_muted)
                            .child(format!(":{code}:"))
                    })),
            })
    }
}

impl Render for EmojiPicker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let label = match self.of {
            For::Composer => "Emoji",
            For::Reaction(_) => "React with an emoji",
        };
        let lines = uniform_list(
            "emoji-lines",
            self.listed.lines.len(),
            cx.processor(|this, range: Range<usize>, _, cx| this.lines(range, cx)),
        )
        .flex_1()
        .min_h_0()
        .track_scroll(&self.scroll);
        let focus = self.filter.read(cx).focus_handle(cx);
        // The keys stay in the filter, so what they chose is spoken here.
        let (at, count) = self.listed.count_to(self.selected);
        let chosen = live_region::selection(
            "kyubi.emoji_picker.selection",
            self.listed.at(self.selected).map(Emoji::name),
            at,
            count,
        );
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
            .on_action(cx.listener(|this, _: &actions::Close, w, cx| this.close(w, cx)))
            .w(scaled(CELL.mul_add(9., 18.)))
            .h(scaled(400.))
            .p(scaled(8.))
            .flex()
            .flex_col()
            .gap(scaled(6.))
            .rounded(RADIUS_OVERLAY)
            .border_1()
            .border_color(t.border)
            .bg(t.overlay)
            .text_color(t.text)
            .shadow_lg()
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(6.))
                    .child(self.query(focus))
                    .child(self.tone_button()),
            )
            .child(self.categories())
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
            .child(self.footer())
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
        let (recent, tone) = (self.recent_emoji.clone(), self.emoji_tone);
        let tokens = self.tokens.clone();
        let picker =
            cx.new(|cx| EmojiPicker::new(workspace, at, of, (&recent, tone), tokens, window, cx));
        let filter = picker.read(cx).filter.clone();
        window.focus(&filter.read(cx).focus_handle(cx), cx);
        self.emoji_picker = Some(OpenPicker {
            at,
            of,
            view: picker,
        });
        self.data_revision += 1;
        cx.notify();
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
            None => self.refuse("Refused: the focused panel has no composer", cx),
        }
    }

    /// `timeline::PickReaction`: opens the picker for the selected message.
    /// The emoji picked goes to that message, wherever the selection moves
    /// meanwhile.
    pub(super) fn pick_reaction(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        if self.refuse_read_only(panel, cx) {
            return;
        }
        let Some(row) = self.chosen_row(cx) else {
            return;
        };
        if let Some(at) = self.messages_at(panel) {
            self.open_emoji_picker(at, For::Reaction(row.key), window, cx);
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

    /// Puts `emoji` where the picker was asked for it.
    fn emoji_taken(
        &mut self,
        at: MessagesAt,
        of: For,
        emoji: &'static Emoji,
        keep_open: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Kept without its tone, and shown in the one in use.
        let plain = emoji_table::toned(emoji, 0);
        self.recent_emoji.retain(|e| *e != plain);
        self.recent_emoji.insert(0, plain);
        self.recent_emoji.truncate(RECENT);
        if !(keep_open && of == For::Composer) {
            self.close_emoji_picker(window, cx);
        }
        match of {
            For::Composer => self.put_emoji(at, emoji.as_str(), window, cx),
            For::Reaction(key) => match self.row_of(at, key).cloned() {
                Some(row) => {
                    let here = (at.panel.raw(), at.account, at.room);
                    let act = Act::React(emoji.as_str().to_owned());
                    self.act_on(here, act, &row, window, cx);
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

    /// The picker open over panel `panel`, for its snapshot.
    pub(super) fn emoji_picker_snap(&self, panel: u64, cx: &App) -> Option<EmojiPickerSnap> {
        let picker = self.emoji_picker.as_ref()?;
        (picker.at.panel.raw() == panel).then(|| picker.view.read(cx).snap(cx))
    }
}
