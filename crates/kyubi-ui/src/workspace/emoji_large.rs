// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An emoji large, with its name and its short codes
//! ([D514](../../../../docs/architecture.md#decision-records)): the tooltip
//! of an emoji in a message, and the card that shows every emoji of the
//! selected message by key (`timeline::ShowEmoji`), of the same kind as that
//! of who reacted (`who_reacted.rs`).
//!
//! Nothing is asked for: a custom emoji's picture is the one its message
//! already shows, and one that is held back is its name.

use std::ops::Range;
use std::rc::Rc;

use emojis::Emoji;
use gpui::{
    AnyElement, AnyView, App, AppContext as _, AvailableSpace, Context, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TextLayout, Window, canvas, div, size,
};
use gpui_component::tooltip::Tooltip;
use kyubi_core::emoji::TextKind;
use kyubi_core::layout::PanelId;
use kyubi_matrix::account::reactions::unicode_emoji;
use kyubi_matrix::markdown::NO_NAME;
use unicode_segmentation::UnicodeSegmentation as _;

use super::Workspace;
use super::custom_emoji::ReactionKey;
use super::key_tip::key_cap;
use super::navigator_view::Tip;
use super::rich_rows::pill_pieces;
use super::who_reacted::{CardOf, LARGE, key_drawn};
use crate::theme::{Tokens, scaled};

/// What says that an emoji is none of Unicode's.
const CUSTOM: &str = "Custom emoji";

/// How many emoji of one paragraph have a tooltip, so that a message of
/// thousands stays quick to draw. The card has each of them.
const WITH_TIP: usize = 200;

/// The widest the words beside an emoji are drawn in a tooltip, in design
/// pixels.
const WORDS_WIDEST: f32 = 280.;

/// The text sizes of the name and of what stands below it.
const NAME: f32 = 13.;
const BELOW: f32 = 12.;

/// The emoji of `text` that are drawn as one, each with its place.
pub(super) fn emoji_in(text: &str) -> Vec<(Range<usize>, &'static Emoji)> {
    let runs = crate::emoji::overrides(text, TextKind::Prose);
    let clusters = runs.into_iter().flat_map(|(run, _)| {
        let part = text.get(run.clone()).unwrap_or_default();
        part.grapheme_indices(true)
            .map(move |(at, cluster)| (run.start + at, cluster))
    });
    clusters
        .filter_map(|(at, cluster)| Some((at..at + cluster.len(), unicode_emoji(cluster)?)))
        .collect()
}

/// The short codes of `emoji`, which are the same in every tone, as they are
/// typed; none where it has none.
fn codes(emoji: &'static Emoji) -> Option<SharedString> {
    let codes = crate::emoji_table::toned(emoji, 0).shortcodes();
    let codes: Vec<String> = codes.map(|code| format!(":{code}:")).collect();
    (!codes.is_empty()).then(|| codes.join(" ").into())
}

/// An emoji, or another thing somebody reacted with, and what it is called.
#[derive(Clone)]
pub(super) struct Large {
    /// What is drawn.
    pub(super) key: ReactionKey,
    /// Its name, unless what is drawn says that already.
    name: Option<SharedString>,
    /// Its short codes, or that it is a custom emoji.
    below: Option<SharedString>,
}

impl Large {
    /// `key` with its names, if it is an emoji.
    pub(super) fn of(key: ReactionKey) -> Self {
        let (name, below) = if key.is_custom() {
            match (key.is_picture(), &*key.name != NO_NAME) {
                (true, true) => (Some(key.name.clone()), Some(CUSTOM.into())),
                (true, false) => (Some(CUSTOM.into()), None),
                // Its name is drawn in its place.
                (false, true) => (None, Some(CUSTOM.into())),
                (false, false) => (None, None),
            }
        } else {
            match unicode_emoji(&key.name) {
                Some(emoji) => (Some(emoji.name().into()), codes(emoji)),
                None => (None, None),
            }
        };
        Self { key, name, below }
    }

    /// `emoji`, called by the name `plain` has: the same without its tone.
    pub(super) fn called_as(emoji: &'static Emoji, plain: &'static Emoji) -> Self {
        Self {
            key: ReactionKey::text(emoji.as_str()),
            name: Some(plain.name().into()),
            below: codes(plain),
        }
    }

    /// What it is called in one line, as the assistive tree has it.
    pub(super) fn label(&self) -> String {
        let drawn = self.name.is_none().then(|| self.key.name.clone());
        let words: Vec<SharedString> = drawn
            .into_iter()
            .chain(self.name.clone())
            .chain(self.below.clone())
            .collect();
        words.join(", ")
    }

    /// Its name over its codes; none where it has neither.
    pub(super) fn words(&self, t: &Tokens) -> Option<gpui::Div> {
        let words = self.said(t)?;
        Some(words.flex_col().gap(scaled(2.)))
    }

    /// Its name and its codes beside it, in one line.
    pub(super) fn line(&self, t: &Tokens) -> Option<gpui::Div> {
        let words = self.said(t)?;
        Some(words.flex_row().items_baseline().gap(scaled(8.)))
    }

    fn said(&self, t: &Tokens) -> Option<gpui::Div> {
        if self.name.is_none() && self.below.is_none() {
            return None;
        }
        // Each may be a stranger's text.
        let line = |words: SharedString| div().truncate().child(crate::emoji::text(words));
        let name = self.name.clone().map(|name| {
            line(name)
                .text_size(scaled(NAME))
                .font_weight(FontWeight::MEDIUM)
        });
        let below = self.below.clone().map(|below| {
            line(below)
                .text_size(scaled(BELOW))
                .text_color(t.text_muted)
        });
        let words = div().flex().min_w_0();
        Some(words.children(name).children(below))
    }

    /// The tooltip that shows it.
    fn tip(self, tokens: Rc<Tokens>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        self.tip_with(tokens, |_, _| None)
    }

    /// The tooltip that shows it with the key that sends it, which is read
    /// when the tooltip opens.
    pub(super) fn tip_with(
        self,
        tokens: Rc<Tokens>,
        key: impl Fn(&Window, &App) -> Option<SharedString> + 'static,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        move |window, cx| {
            let (large, tokens) = (self.clone(), Rc::clone(&tokens));
            let key = key(window, cx);
            let tooltip = Tooltip::element(move |_, _| {
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(12.))
                    .p(scaled(4.))
                    .debug_selector(|| "emoji-tip".to_owned())
                    .child(
                        key_drawn(&large.key, LARGE)
                            .debug_selector(|| "emoji-tip-large".to_owned()),
                    )
                    .children(
                        large
                            .words(&tokens)
                            .map(|words| words.max_w(scaled(WORDS_WIDEST))),
                    )
                    .children(key.as_ref().map(|key| {
                        key_cap(&tokens, key).debug_selector(|| format!("tip-key-{key}"))
                    }))
            })
            .build(window, cx);
            cx.new(|_| Tip(tooltip)).into()
        }
    }
}

/// An invisible element that puts the tooltip of each of `emoji`, in their
/// order, over its place in a drawn `text`. A tooltip of the text's own
/// would stay as the pointer moves on along the line. It comes after the
/// text, whose `layout` is placed by then. `name` tells it from those of
/// other texts.
pub(super) fn tips(
    name: String,
    layout: TextLayout,
    text: SharedString,
    emoji: Vec<(Range<usize>, Large)>,
    tokens: &Tokens,
) -> impl IntoElement + use<> {
    let tokens = Rc::new(tokens.clone());
    canvas(
        move |_, window, cx| {
            let mut spots: Vec<AnyElement> = Vec::new();
            for (n, (range, large)) in emoji.into_iter().take(WITH_TIP).enumerate() {
                let Some(place) = pill_pieces(&layout, &text, &range).into_iter().next() else {
                    continue;
                };
                let id = format!("{name}-{n}");
                let mut spot = div()
                    .id(SharedString::from(id.clone()))
                    .debug_selector(|| id)
                    .w(place.size.width)
                    .h(place.size.height)
                    .tooltip(large.tip(Rc::clone(&tokens)))
                    .into_any_element();
                let space = size(
                    AvailableSpace::Definite(place.size.width),
                    AvailableSpace::Definite(place.size.height),
                );
                spot.prepaint_as_root(place.origin, space, window, cx);
                spots.push(spot);
            }
            spots
        },
        |_, spots, window, cx| {
            for mut spot in spots {
                spot.paint(window, cx);
            }
        },
    )
    .absolute()
    .inset_0()
}

impl Workspace {
    /// `timeline::ShowEmoji`: shows the emoji of the selected message large,
    /// or closes that where it is open.
    pub(super) fn show_emoji(&mut self, cx: &mut Context<'_, Self>) {
        self.show_card(CardOf::Emoji, cx, |this, p, row| {
            let has = this
                .messages_of(p)
                .is_some_and(|at| !this.emoji_of(p, at, row).is_empty());
            has.then_some(()).ok_or("The selected message has no emoji")
        });
    }

    /// The card of the emoji of the selected message of `panel`.
    pub(super) fn render_emoji_card(&self, panel: PanelId) -> Option<AnyElement> {
        let p = panel.raw();
        let scroll = self.card(p, CardOf::Emoji)?;
        let at = self.messages_at(panel)?;
        let row = self.card_row(at);
        let emoji = row.map_or_else(Vec::new, |row| self.emoji_of(p, (at.account, at.room), row));
        let count = emoji.len();
        let base = format!("kyubi.panel.{}.{p}.emoji", at.view());
        let entries = emoji.iter().enumerate().map(|(i, large)| {
            div()
                .id(SharedString::from(format!("large-{p}-{i}")))
                .role(Role::ListItem)
                .aria_label(large.label())
                .aria_position_in_set(i + 1)
                .aria_size_of_set(count)
                .accessibility_id(format!("{base}.{}", i + 1))
                .debug_selector(|| format!("large-{p}-{i}"))
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(12.))
                .child(key_drawn(&large.key, LARGE).min_w(scaled(56.)))
                .children(large.words(&self.tokens).map(gpui::Styled::flex_1))
                .into_any_element()
        });
        let title = if count == 0 {
            "This message has no emoji"
        } else {
            "Emoji in this message"
        };
        Some(self.card_drawn(
            p,
            &base,
            title,
            "Emoji in this message",
            scroll,
            entries.collect(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{Large, emoji_in};
    use crate::workspace::custom_emoji::ReactionKey;

    /// Each emoji of a text that is drawn as one has its place and its name,
    /// a sequence as one, and a sign that is text has none.
    #[test]
    fn a_text_s_emoji_are_found_where_they_stand() {
        let text = "a \u{1f389}\u{1f44d}\u{1f3fd} 1 \u{a9} \u{1f1ef}\u{1f1f5}!";
        let found: Vec<(&str, &str)> = emoji_in(text)
            .into_iter()
            .map(|(range, emoji)| (text.get(range).unwrap_or_default(), emoji.name()))
            .collect();
        assert_eq!(
            found,
            [
                ("\u{1f389}", "party popper"),
                ("\u{1f44d}\u{1f3fd}", "thumbs up: medium skin tone"),
                ("\u{1f1ef}\u{1f1f5}", "flag: Japan"),
            ]
        );
        assert_eq!(emoji_in("no emoji :tada: 1 #").len(), 0);
    }

    /// An emoji says its name and every short code, a toned one those of the
    /// plain one, and a text that is no emoji says nothing more.
    #[test]
    fn an_emoji_says_its_name_and_its_codes() {
        for (key, label) in [
            ("\u{1f389}", "party popper, :tada:"),
            (
                "\u{1f44d}\u{1f3fd}",
                "thumbs up: medium skin tone, :+1: :thumbsup:",
            ),
            ("+1", "+1"),
        ] {
            assert_eq!(Large::of(ReactionKey::text(key)).label(), label);
        }
    }
}
