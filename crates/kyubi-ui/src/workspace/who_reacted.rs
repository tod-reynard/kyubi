// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Who reacted to a message
//! ([D267](../../../../docs/architecture.md#decision-records)).
//!
//! The pointer over a reaction shows its emoji large and beside it the
//! people who sent it, the account itself first as "You". The keys show the
//! same of the selected message in a card under the panel's rows
//! (`timeline::ShowReactions`): every reaction at once, with the digit that
//! adds or takes back each of the first nine. The card takes no keys from
//! the rows, so it follows the selection, and `escape` closes it. The card
//! of the message's emoji (`emoji_large.rs`, D514), that of its links
//! (`link_tips.rs`, D713) and that of who has read up to the message
//! (`timeline::ShowReaders`, D704) are of the same kind, and only one of
//! them is open in a panel.
//!
//! A person is drawn by their display name and their user ID (D123); a
//! label holds display names alone (D92).

use std::rc::Rc;

use gpui::{
    AnyElement, AnyView, App, AppContext as _, Context, FontWeight, HighlightStyle, Hsla,
    InteractiveElement as _, IntoElement as _, ParentElement as _, Pixels, Role, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, point,
    prelude::FluentBuilder as _, px, relative,
};
use gpui_component::tooltip::Tooltip;
use kyubi_core::layout::PanelId;
use kyubi_matrix::account::rows::{Reaction, RowKey, RowReader, TimelineRow};
use unicode_segmentation::UnicodeSegmentation as _;

use super::custom_emoji::ReactionKey;
use super::emoji_large::Large;
use super::id_draw::{self, Drawn};
use super::key_tip::key_cap;
use super::messages_at::MessagesAt;
use super::navigator_view::Tip;
use super::people::{Naming, label_of, listed};
use super::people_lines::{self, DRAWN, PersonLine};
use super::{Workspace, labels};
use crate::a11y::shortcut;
use crate::accounts;
use crate::assets::Icon;
use crate::scroll::scroll_bar;
use crate::theme::{OUTLINE, RADIUS_CONTROL, fonts, scaled};

/// The card's own actions, bound while it is open.
pub mod actions {
    gpui::actions!(
        reactions,
        [
            /// Close the card of who reacted, of the message's emoji or
            /// links, or of who has read it.
            Close,
            /// Scroll that card down.
            ScrollDown,
            /// Scroll that card up.
            ScrollUp,
        ]
    );
}

/// How many people a reaction names before it counts the rest.
const NAMED: usize = 20;

/// The size of the emoji in the tooltip, and in the card, in design pixels.
pub(super) const LARGE: f32 = 44.;
const IN_CARD: f32 = 26.;

/// The text size of a reaction that is words and not one character, which
/// may be long and so wraps.
const WORDS: f32 = 15.;

/// The text size of the names.
const NAMES: f32 = 13.;

/// The widest such a reaction is drawn in the tooltip, in design pixels.
const KEY_WIDEST: f32 = 200.;

/// The tallest the card's list is drawn, in design pixels.
const CARD_TALLEST: f32 = 220.;

/// The least height the card shrinks to, with one of its lines in sight.
const CARD_LEAST: f32 = 76.;

/// What a card under the rows shows of the selected message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CardOf {
    /// Who reacted to it (D267).
    Reactions,
    /// Its emoji, large (D514).
    Emoji,
    /// What its links name (D713).
    Links,
    /// Who has read up to it (D185, D704).
    Readers,
}

/// The open card of a panel, and how far it is scrolled.
pub(super) struct Card {
    of: CardOf,
    scroll: ScrollHandle,
}

/// How many of those who sent `reaction` are not among the ones named: past
/// [`NAMED`], or not read from the store yet.
fn unnamed(reaction: &Reaction) -> usize {
    let named = usize::from(reaction.own) + reaction.others.len().min(NAMED);
    reaction.count.saturating_sub(named)
}

/// "👍 3: you, Mika and 1 more", by display names alone.
/// `key` is what the reaction is called.
pub(super) fn label(key: &str, reaction: &Reaction) -> String {
    let count = reaction.count;
    let mut names: Vec<String> = reaction
        .own
        .then(|| "you".to_owned())
        .into_iter()
        .chain(reaction.others.iter().take(NAMED).map(label_of))
        .collect();
    if names.is_empty() {
        return format!("{key} {count}");
    }
    let rest = unnamed(reaction);
    if rest > 0 {
        names.push(format!("{rest} more"));
    }
    format!("{key} {count}: {}", listed(&names))
}

/// Everybody who sent `reaction` with their user IDs, `apart` between them.
fn named(reaction: &Reaction, apart: &str) -> Naming {
    let mut text = Naming::default();
    let mut before = "";
    if reaction.own {
        text.say("You");
        before = apart;
    }
    for person in reaction.others.iter().take(NAMED) {
        text.say(before);
        text.name_and_id(person);
        before = apart;
    }
    match unnamed(reaction) {
        0 => {}
        // Nobody is named yet.
        1 if before.is_empty() => text.say("1 person"),
        rest if before.is_empty() => text.say(&format!("{rest} people")),
        rest => {
            text.say(before);
            text.say(&format!("and {rest} more"));
        }
    }
    text
}

/// `drawn` with its user IDs in `muted` and lighter than the rest, so that
/// the names stand out.
fn names(drawn: Drawn, muted: Hsla) -> gpui::Div {
    let style = HighlightStyle {
        color: Some(muted),
        font_weight: Some(FontWeight::NORMAL),
        ..HighlightStyle::default()
    };
    let ids: Vec<_> = drawn.ids.iter().map(|id| (id.clone(), style)).collect();
    div()
        .text_size(scaled(NAMES))
        .font_weight(FontWeight::MEDIUM)
        .child(id_draw::styled(drawn, &ids))
}

/// A reaction's key drawn `size` large where it is one character, as an
/// emoji is, and as a text that wraps where it is more.
pub(super) fn key_drawn(key: &ReactionKey, size: f32) -> gpui::Div {
    let one = key.is_picture() || key.name.graphemes(true).nth(1).is_none();
    div()
        .flex_none()
        .map(|d| {
            if one {
                // Room for the whole of a glyph that is wider than its size.
                d.text_size(scaled(size)).line_height(relative(1.3))
            } else {
                d.max_w(scaled(KEY_WIDEST)).text_size(scaled(WORDS))
            }
        })
        .child(key.drawn(size))
}

/// What the accessibility IDs of panel `p`'s card of readers begin with.
fn readers_base(p: u64) -> String {
    format!("kyubi.panel.timeline.{p}.readers")
}

/// The action that adds the reaction at place `i`, from 0, or takes it back:
/// one of the first nine, which have a key.
fn toggle(i: usize) -> Option<accounts::ToggleNthReaction> {
    (i < 9).then_some(accounts::ToggleNthReaction { nth: i + 1 })
}

impl Workspace {
    /// The tooltip of the reaction at place `i` of `row` in panel `p`. It
    /// ends with the key that adds or takes back the reaction, which acts on
    /// the selected message and so is shown on that one alone.
    pub(super) fn reaction_tip(
        &self,
        p: u64,
        row: &TimelineRow,
        i: usize,
        reaction: &Reaction,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        let at = self.panel_numbered(p).and_then(|p| self.messages_at(p));
        let selected = at.and_then(|at| self.chosen_message(at)) == Some(row.key)
            && self.selection_shown(p)
            // In the media viewer the digits are for the zoom.
            && self.viewer.is_none();
        let own = self.focus_handles.get(&p).cloned().filter(|_| selected);
        let tokens = self.tokens.clone();
        let reaction = reaction.clone();
        let large = Large::of(self.reaction_of(p, &reaction));
        let who = self.reacted_lines(p, &reaction);
        let more = reaction.count.saturating_sub(who.len());
        move |window, cx| {
            let keys = own
                .as_ref()
                .zip(toggle(i))
                .and_then(|(at, action)| shortcut(&action, at, window, cx));
            let does = if reaction.own {
                "takes yours back"
            } else {
                "adds yours"
            };
            let (tokens, large, who) = (tokens.clone(), large.clone(), Rc::clone(&who));
            let tooltip = Tooltip::element(move |_, _| {
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(12.))
                    .p(scaled(4.))
                    .debug_selector(|| "reaction-tip".to_owned())
                    .child(
                        key_drawn(&large.key, LARGE)
                            .debug_selector(|| "reaction-tip-key".to_owned()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .max_w(scaled(people_lines::WIDEST))
                            .gap(scaled(6.))
                            // What it is called (D514).
                            .children(large.words(&tokens))
                            .child(people_lines::list(&who, more, &tokens))
                            .children(keys.as_ref().map(|keys| {
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(scaled(6.))
                                    .text_color(tokens.text_muted)
                                    .child(
                                        key_cap(&tokens, keys)
                                            .debug_selector(|| format!("tip-key-{keys}")),
                                    )
                                    .child(does)
                            })),
                    )
            })
            .build(window, cx);
            cx.new(|_| Tip(tooltip)).into()
        }
    }

    /// The lines of the first of those who sent `reaction` of a message in
    /// panel `p`, the account itself before the others.
    fn reacted_lines(&self, p: u64, reaction: &Reaction) -> Rc<[PersonLine]> {
        let Some((account, room)) = self.messages_of(p) else {
            return Rc::from([]);
        };
        let own = reaction.own.then(|| self.own_line(account));
        let others = reaction.others.iter();
        let others = others.map(|person| self.person_line((account, room), person, None));
        own.into_iter().chain(others).take(DRAWN).collect()
    }

    /// How `reaction` of a message in panel `p` is shown.
    pub(super) fn reaction_of(&self, p: u64, reaction: &Reaction) -> ReactionKey {
        match self.messages_of(p) {
            Some((account, room)) => self.reaction_key(account, room, reaction),
            None => ReactionKey::named(reaction),
        }
    }

    /// Whether panel `panel` shows a card about its selected message.
    pub(super) fn card_open(&self, panel: u64) -> bool {
        self.open_card(panel).is_some()
    }

    /// The card panel `panel` shows, a timeline or a thread panel.
    fn open_card(&self, panel: u64) -> Option<&Card> {
        let ui = self.timeline_ui.get(&panel);
        ui.and_then(|ui| ui.card.as_ref())
            .or_else(|| self.threads.card(panel))
    }

    /// The card of the panel of `at`, to open or close it.
    fn card_slot(&mut self, at: MessagesAt) -> &mut Option<Card> {
        let panel = at.panel.raw();
        match at.thread {
            None => &mut self.timeline_ui.entry(panel).or_default().card,
            Some(_) => self.threads.card_slot(panel),
        }
    }

    /// How far the card `of` panel `panel` is scrolled, where it is open.
    pub(super) fn card(&self, panel: u64, of: CardOf) -> Option<&ScrollHandle> {
        let card = self.open_card(panel)?;
        (card.of == of).then_some(&card.scroll)
    }

    /// The message the card of the panel of `at` is about: the selected one.
    pub(super) fn card_row(&self, at: MessagesAt) -> Option<&TimelineRow> {
        self.row_of(at, self.chosen_message(at)?)
    }

    /// Opens the card `of` the selected message, in place of the other one,
    /// or closes it where it is open. `has` says why the message has nothing
    /// to show there.
    pub(super) fn show_card(
        &mut self,
        of: CardOf,
        cx: &mut Context<'_, Self>,
        has: impl FnOnce(&Self, PanelId, &TimelineRow, &App) -> Result<(), &'static str>,
    ) {
        let focused = self.layout.focused_panel();
        let panel = focused.raw();
        if self.card(panel, of).is_some() {
            self.close_reactions(cx);
            return;
        }
        let Some((at, row)) = self.chosen_in_focus(cx) else {
            return;
        };
        if let Err(why) = has(self, focused, &row, cx) {
            self.status = Some(why.into());
        } else {
            let scroll = ScrollHandle::new();
            *self.card_slot(at) = Some(Card { of, scroll });
            self.data_revision += 1;
        }
        cx.notify();
    }

    /// `timeline::ShowReactions`: shows who reacted to the selected message,
    /// or closes that where it is open.
    pub(super) fn show_reactions(&mut self, cx: &mut Context<'_, Self>) {
        self.show_card(CardOf::Reactions, cx, |_, _, row, _| {
            let none = row.reactions.is_empty();
            (!none)
                .then_some(())
                .ok_or("Nobody has reacted to the selected message")
        });
    }

    /// `timeline::ShowReaders`: shows who has read up to the selected
    /// message, or closes that where it is open.
    pub(super) fn show_readers(&mut self, cx: &mut Context<'_, Self>) {
        self.show_card(CardOf::Readers, cx, |this, panel, row, cx| {
            let read = this.readers_said(panel, row.key, cx).is_some();
            read.then_some(())
                .ok_or("No read receipt stands at the selected message")
        });
    }

    /// `reactions::Close`.
    pub(super) fn close_reactions(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(at) = self.messages_at(self.layout.focused_panel())
            && self.card_slot(at).take().is_some()
        {
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// `reactions::ScrollDown` and `reactions::ScrollUp`: by most of what is
    /// seen of the card's list.
    pub(super) fn scroll_reactions(&mut self, down: bool, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel().raw();
        let Some(scroll) = self.open_card(panel).map(|card| &card.scroll) else {
            return;
        };
        let step: Pixels = scroll.bounds().size.height * 0.8;
        let now = scroll.offset();
        let y = if down { now.y - step } else { now.y + step };
        scroll.set_offset(point(now.x, y.clamp(-scroll.max_offset().y, px(0.))));
        cx.notify();
    }

    /// The card of who reacted to the selected message of `panel`.
    pub(super) fn render_who_reacted(&self, panel: PanelId) -> Option<AnyElement> {
        let p = panel.raw();
        let scroll = self.card(p, CardOf::Reactions)?;
        let at = self.messages_at(panel)?;
        let (account, room) = (at.account, at.room);
        let t = &self.tokens;
        let reactions: &[Reaction] = self
            .card_row(at)
            .map_or(&[], |row| row.reactions.as_slice());
        let base = format!("kyubi.panel.{}.{p}.reacted", at.view());
        let keys = reactions
            .iter()
            .map(|r| Large::of(self.reaction_key(account, room, r)));
        let keys: Vec<Large> = keys.collect();
        let count = reactions.len();
        let entry = |(i, (reaction, large)): (usize, (&Reaction, Large))| {
            div()
                .id(SharedString::from(format!("reacted-{p}-{i}")))
                .role(Role::ListItem)
                .aria_label(label(&large.key.name, reaction))
                .aria_position_in_set(i + 1)
                .aria_size_of_set(count)
                .accessibility_id(format!("{base}.{}", i + 1))
                .debug_selector(|| format!("reacted-{p}-{i}"))
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(10.))
                // As wide on every line, so that the emoji stand in one
                // column.
                .child(
                    div()
                        .flex_none()
                        .w(scaled(18.))
                        .children(toggle(i).map(|a| key_cap(t, &a.nth.to_string()))),
                )
                .child(key_drawn(&large.key, IN_CARD).min_w(scaled(36.)))
                .child(
                    div()
                        .flex_none()
                        .font_family(fonts::code())
                        .text_color(t.text_muted)
                        .child(reaction.count.to_string()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(scaled(2.))
                        .children(large.line(t))
                        .child(names(named(reaction, ", ").drawn(), t.text_muted)),
                )
                .into_any_element()
        };
        let title = if count == 0 {
            "Nobody has reacted to this message"
        } else {
            "Who reacted"
        };
        let entries = reactions.iter().zip(keys).enumerate().map(entry);
        Some(self.card_drawn(p, &base, title, "Who reacted", scroll, entries.collect()))
    }

    /// The card of who has read up to the selected message of `panel`, while
    /// it is open.
    pub(super) fn render_readers(&self, panel: PanelId, cx: &App) -> Option<AnyElement> {
        let p = panel.raw();
        let scroll = self.card(p, CardOf::Readers)?;
        let at = self.messages_at(panel)?;
        let row = self.card_row(at);
        let entries = row.map_or_else(Vec::new, |row| self.reader_entries(at, row.key, cx));
        let title = if entries.is_empty() {
            "No read receipt stands at this message"
        } else {
            "Read by"
        };
        Some(self.card_drawn(p, &readers_base(p), title, "Read by", scroll, entries))
    }

    /// The card's line for each of those who have read up to message `key`,
    /// the newest first.
    fn reader_entries(&self, at: MessagesAt, key: RowKey, cx: &App) -> Vec<AnyElement> {
        let p = at.panel.raw();
        let base = readers_base(p);
        let readers = self.readers_at(at.panel, key, cx);
        let count = readers.len();
        let line = |(i, reader): (usize, &RowReader)| {
            let name = label_of(&reader.person);
            let when = reader.at.and_then(labels::today_or_moment);
            let said = match &when {
                Some(when) => format!("{name}, {when}"),
                None => name,
            };
            self.person_line((at.account, at.room), &reader.person, when)
                .timed(format!("read-{p}-{i}-time"), reader.at)
                .drawn(&self.tokens)
                .id(SharedString::from(format!("read-{p}-{i}")))
                .role(Role::ListItem)
                .aria_label(said)
                .aria_position_in_set(i + 1)
                .aria_size_of_set(count)
                .accessibility_id(format!("{base}.{}", i + 1))
                .debug_selector(|| format!("read-{p}-{i}"))
                .into_any_element()
        };
        readers.iter().enumerate().map(line).collect()
    }

    /// The card `base` of panel `p`, named `label`, with `title` over its
    /// `entries`.
    pub(super) fn card_drawn(
        &self,
        p: u64,
        base: &str,
        title: &'static str,
        label: &'static str,
        scroll: &ScrollHandle,
        entries: Vec<AnyElement>,
    ) -> AnyElement {
        let t = &self.tokens;
        let any = !entries.is_empty();
        let list = div()
            .id(SharedString::from(format!("{base}.list")))
            .role(Role::List)
            .aria_label(label)
            .accessibility_id(format!("{base}.list"))
            .track_scroll(scroll)
            .overflow_y_scroll()
            .min_h_0()
            .max_h(scaled(CARD_TALLEST))
            .flex()
            .flex_col()
            .gap(scaled(4.))
            .pr(scaled(12.))
            .children(entries);
        div()
            .id(SharedString::from(base.to_owned()))
            .role(Role::Group)
            .aria_label(label)
            .accessibility_id(base.to_owned())
            .debug_selector(|| base.to_owned())
            .mx(scaled(14.))
            .my(scaled(6.))
            .p(scaled(8.))
            .flex()
            .flex_col()
            // In a low panel the list gives way, not the card's edge.
            .min_h(scaled(CARD_LEAST))
            .gap(scaled(6.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(t.border)
            .bg(t.surface_raised)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .text_size(scaled(12.))
                    .text_color(t.text_muted)
                    .child(title)
                    .child(self.icon_button(
                        format!("{base}.close"),
                        Icon::Close,
                        "Close",
                        false,
                        Some(p),
                        Box::new(actions::Close),
                    )),
            )
            .when(any, |d| {
                d.child(
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .min_h_0()
                        .child(list)
                        .child(scroll_bar(scroll)),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use kyubi_matrix::account::rows::Reaction;

    use super::super::people::UNNAMED_PERSON;
    use super::super::people::tests::person;
    use super::{NAMED, label, named};

    fn reaction(count: usize, own: bool, others: &[Option<&str>]) -> Reaction {
        Reaction {
            key: "+1".to_owned(),
            count,
            own,
            image: None,
            others: (1..)
                .zip(others)
                .map(|(n, name)| person(n, *name, &format!("@p{n}:example.org")))
                .collect(),
        }
    }

    /// D267: the account comes first, then the others in their order, and
    /// whoever has no place or no profile yet is counted, so that the names
    /// and the count always add up.
    #[test]
    fn everybody_who_reacted_is_named_or_counted() {
        let (mika, ren) = (Some("Mika"), Some("Ren"));
        for (reaction, said, drawn) in [
            (reaction(1, true, &[]), "+1 1: you", "You"),
            (
                reaction(3, true, &[mika, ren]),
                "+1 3: you, Mika and Ren",
                "You, Mika @p1:example.org, Ren @p2:example.org",
            ),
            (
                reaction(4, false, &[mika]),
                "+1 4: Mika and 3 more",
                "Mika @p1:example.org, and 3 more",
            ),
            (reaction(2, false, &[]), "+1 2", "2 people"),
        ] {
            assert_eq!(label("+1", &reaction), said);
            assert_eq!(named(&reaction, ", ").drawn().text, drawn);
        }
        let many = reaction(NAMED + 6, true, &[mika; NAMED + 5]);
        assert!(label("+1", &many).ends_with(", Mika and 5 more"));
    }

    /// D92: a label never holds a user ID, though the drawn text does.
    #[test]
    fn a_label_names_nobody_by_their_user_id() {
        let reaction = reaction(1, false, &[None]);
        assert_eq!(label("+1", &reaction), format!("+1 1: {UNNAMED_PERSON}"));
        assert_eq!(named(&reaction, "\n").drawn().text, "@p1:example.org");
    }
}
