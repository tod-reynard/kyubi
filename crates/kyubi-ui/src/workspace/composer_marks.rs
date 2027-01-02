// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The colouring of Markdown in the composers (D180,
//! [ui-and-keyboard.md, The composer](../../../../docs/ui-and-keyboard.md#the-composer)).
//!
//! `kyubi_matrix::markdown::marks` says which stretches of a draft are what,
//! from the same parse the message is sent from, so a draft never looks
//! formatted where it would go out as typed. A slash command is no message
//! and takes no colours. A draft in a room whose `writing.composer.markdown` is not
//! known to be on has only the links typed in it coloured (D269), which the
//! message shows as links whether or not it is formatted.

use std::collections::HashMap;
use std::ops::Range;

use gpui::{
    Context, Entity, EntityId, FontStyle, FontWeight, HighlightStyle, StrikethroughStyle,
    UnderlineStyle, Window, px,
};
use gpui_base::input::{TextDecoration, TextareaState};
use kyubi_matrix::account::mentions::DraftText;
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::markdown::{self, Mark, Named};
use kyubi_matrix::typed_links::typed_links;

use super::{PanelKind, Workspace, slash};
use crate::theme::Tokens;

/// The longest draft that is coloured, in bytes: about as much text as one
/// event can hold, so a longer one could not be sent formatted.
const MAX_COLOURED: usize = 64 * 1024;

/// The most lines of a draft a composer shows at once; past them it
/// scrolls.
const MAX_LINES: usize = 10;

/// A composer's text field: one line tall, and taller with its draft, since
/// a list, a quotation or a code block is read over several lines.
pub(super) fn new_composer(
    window: &mut Window,
    cx: &mut Context<'_, TextareaState>,
) -> TextareaState {
    TextareaState::new(window, cx).auto_grow(1, MAX_LINES)
}

/// The marks, each with a style of its own.
const MARKS: [Mark; 11] = [
    Mark::Markup,
    Mark::Bold,
    Mark::Italic,
    Mark::Underline,
    Mark::Strike,
    Mark::Code,
    Mark::Heading,
    Mark::Quote,
    Mark::Link,
    Mark::Spoiler,
    Mark::Small,
];

/// What a composer's colours were last made from.
#[derive(PartialEq)]
struct Drawn {
    /// The draft.
    text: DraftText,
    /// Whether it is an edit of a message.
    editing: bool,
    /// Whether it is sent as Markdown.
    markdown: bool,
    /// The theme's styles of [`MARKS`].
    styles: [HighlightStyle; MARKS.len()],
}

/// What each composer's colours were last made from, so that a frame that
/// changed neither the draft nor the theme parses nothing.
#[derive(Default)]
pub(super) struct ComposerMarks(HashMap<EntityId, Drawn>);

/// How a stretch of `mark` is drawn. What is typed stays readable: a
/// spoiler has the background a revealed one has in a timeline.
fn mark_style(mark: Mark, t: &Tokens) -> HighlightStyle {
    let mut style = HighlightStyle::default();
    match mark {
        Mark::Markup | Mark::Quote | Mark::Small => style.color = Some(t.text_muted),
        Mark::Bold | Mark::Heading => style.font_weight = Some(FontWeight::BOLD),
        Mark::Italic => style.font_style = Some(FontStyle::Italic),
        Mark::Underline => {
            style.underline = Some(UnderlineStyle {
                thickness: px(1.),
                ..UnderlineStyle::default()
            });
        }
        Mark::Strike => {
            style.strikethrough = Some(StrikethroughStyle {
                thickness: px(1.),
                ..StrikethroughStyle::default()
            });
        }
        Mark::Code => style.background_color = Some(t.code_background),
        Mark::Link => style.color = Some(t.link),
        Mark::Spoiler => style.background_color = Some(t.selection),
    }
    style
}

/// The marks of `draft` as it stands in the composer: none for a slash
/// command, and an escaped message's one byte further on, past the `/` that
/// is not sent. An edit has no slash command. Without `markdown` only the
/// links typed in it have one.
fn draft_marks(draft: &DraftText, editing: bool, markdown: bool) -> Vec<(Range<usize>, Mark)> {
    if draft.text.len() > MAX_COLOURED {
        return Vec::new();
    }
    // An edit is sent as it stands, a `/` at its start too.
    let split = if editing {
        Ok(draft.clone())
    } else {
        slash::split(draft)
    };
    let Ok(message) = split else {
        return Vec::new();
    };
    let skipped = draft.text.len().saturating_sub(message.text.len());
    let mentions = message.mentions.iter().map(|m| m.range.clone());
    let mut marks = if markdown {
        // A mention is read as one word, whatever its name holds.
        let named: Vec<Named> = mentions
            .clone()
            .map(|range| Named { range, href: None })
            .collect();
        markdown::marks_with(&message.text, &named)
    } else {
        Vec::new()
    };
    let links = link_marks(&message.text, &marks, mentions);
    marks.extend(links);
    marks
        .into_iter()
        .map(|(range, mark)| (range.start + skipped..range.end + skipped, mark))
        .collect()
}

/// The links typed as text in `text`, whose formatting is `marks`. The
/// timeline looks for them in each stretch of a message's text between two
/// tags, outside code and the links that are marked up, so they are looked
/// for here between the edges of the marks. A mention is a link of its own.
fn link_marks(
    text: &str,
    marks: &[(Range<usize>, Mark)],
    mentions: impl Iterator<Item = Range<usize>>,
) -> Vec<(Range<usize>, Mark)> {
    // What holds no typed link.
    let mut closed: Vec<Range<usize>> = mentions.collect();
    closed.extend(
        marks
            .iter()
            .filter(|(_, mark)| matches!(mark, Mark::Markup | Mark::Code | Mark::Link))
            .map(|(range, _)| range.clone()),
    );
    let mut edges = vec![0, text.len()];
    for range in closed.iter().chain(marks.iter().map(|(range, _)| range)) {
        edges.extend([range.start, range.end]);
    }
    edges.sort_unstable();
    edges.dedup();
    let between = edges.iter().zip(edges.iter().skip(1));
    between
        .map(|(start, end)| *start..*end)
        .filter(|part| {
            !closed
                .iter()
                .any(|range| range.start <= part.start && part.end <= range.end)
        })
        .flat_map(|part| {
            typed_links(text.get(part.clone()).unwrap_or_default())
                .into_iter()
                .map(move |link| part.start + link.range.start..part.start + link.range.end)
        })
        .map(|range| (range, Mark::Link))
        .collect()
}

impl Workspace {
    /// Colours every timeline and thread composer whose draft, setting or
    /// theme changed since the last frame, and forgets those that closed.
    pub(super) fn colour_composers(&mut self, cx: &mut Context<'_, Self>) {
        let composers: Vec<(Entity<TextareaState>, usize, RoomKey, LookupFor, bool)> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|panel| match self.panel_kind(panel) {
                PanelKind::Timeline(account, room) => Some((
                    self.composers.get(&panel.raw())?.clone(),
                    account,
                    room,
                    LookupFor::Room,
                    self.is_editing(panel.raw()),
                )),
                PanelKind::Thread(account, room, _) => Some((
                    self.thread_composer(panel)?,
                    account,
                    room,
                    LookupFor::Thread,
                    self.is_editing(panel.raw()),
                )),
                _ => None,
            })
            .collect();
        self.composer_marks
            .0
            .retain(|id, _| composers.iter().any(|(c, ..)| c.entity_id() == *id));
        for (composer, account, room, target, editing) in composers {
            let now = Drawn {
                text: self.draft_in(&composer, account, cx),
                editing,
                markdown: self.features.composer_markdown(account, room, target),
                styles: MARKS.map(|mark| mark_style(mark, &self.tokens)),
            };
            if self.composer_marks.0.get(&composer.entity_id()) == Some(&now) {
                continue;
            }
            let decorations = draft_marks(&now.text, now.editing, now.markdown)
                .into_iter()
                .map(|(range, mark)| TextDecoration::new(range, mark_style(mark, &self.tokens)))
                .collect();
            composer.update(cx, |state, cx| state.set_decorations(decorations, cx));
            self.composer_marks.0.insert(composer.entity_id(), now);
        }
    }
}

#[cfg(test)]
mod tests {
    use kyubi_matrix::account::mentions::DraftText;
    use kyubi_matrix::markdown::Mark;

    use super::draft_marks;

    /// The stretches of `text` drawn as links, with Markdown on and off.
    fn links(text: &str) -> [Vec<&str>; 2] {
        [true, false].map(|markdown| {
            draft_marks(&DraftText::from(text.to_owned()), false, markdown)
                .into_iter()
                .filter(|(_, mark)| *mark == Mark::Link)
                .map(|(range, _)| text.get(range).expect("whole characters"))
                .collect()
        })
    }

    /// Every form of a link takes a link's colour as it is typed, with
    /// Markdown and without (D269).
    #[test]
    fn typed_links_are_marked() {
        let text = "see https://example.org/a, #garden:example.org and @mika:example.org";
        let all = vec![
            "https://example.org/a",
            "#garden:example.org",
            "@mika:example.org",
        ];
        assert_eq!(links(text), [all.clone(), all]);
        assert_eq!(links("no link: here"), [vec![], vec![]] as [Vec<&str>; 2]);
    }

    /// The markup around a link is no part of it, and neither code nor the
    /// address of a marked-up link holds one of its own.
    #[test]
    fn markup_and_code_hold_no_typed_link() {
        assert_eq!(
            links("**#garden:example.org**").first(),
            Some(&vec!["#garden:example.org"])
        );
        assert_eq!(links("`#garden:example.org` ok").first(), Some(&Vec::new()));
        assert_eq!(
            links("[#garden:example.org](https://example.org)").first(),
            Some(&vec!["[#garden:example.org](https://example.org)"])
        );
        assert_eq!(
            links("- matrix:r/garden:example.org").first(),
            Some(&vec!["matrix:r/garden:example.org"])
        );
    }

    /// A command is no message and has no link; an escaped one's stand where
    /// they are typed.
    #[test]
    fn a_command_has_no_links() {
        assert_eq!(
            links("/me #garden:example.org").concat(),
            Vec::<&str>::new()
        );
        let escaped = vec!["#garden:example.org"];
        assert_eq!(
            links("//me #garden:example.org"),
            [escaped.clone(), escaped]
        );
    }
}
