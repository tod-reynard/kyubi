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
//!
//! Misspelled words have a wave under them (D1386, `spelling.rs`): none in a
//! mention, a link, code or a command.

use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

use gpui::{
    Context, Entity, EntityId, Focusable as _, FontStyle, FontWeight, HighlightStyle,
    StrikethroughStyle, UnderlineStyle, Window, px,
};
use gpui_base::input::{TextDecoration, TextareaState};
use kyubi_core::layout::PanelId;
use kyubi_matrix::account::mentions::DraftText;
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::markdown::{self, Mark, Named};
use kyubi_matrix::typed_links::typed_links;

use super::spelling::{Checks, all_words};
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
    /// The theme's style of a misspelled word.
    misspelled: HighlightStyle,
}

/// What the marks of a composer's misspelled words were last made from,
/// beside the draft.
#[derive(PartialEq)]
struct Checked {
    checks: Checks,
    /// Where the caret stands while somebody writes.
    caret: Option<usize>,
    /// What was known of the words.
    revision: u64,
    /// The word that the open menu is of.
    menu: Option<Range<usize>>,
}

/// What is known of a composer's draft.
struct Marked {
    drawn: Drawn,
    /// Its marks; none for what is no message.
    marks: Option<Vec<(Range<usize>, Mark)>>,
    /// The stretches that hold no word to check.
    closed: Option<Vec<Range<usize>>>,
    /// The words outside of them.
    words: BTreeSet<String>,
    checked: Option<Checked>,
}

impl Marked {
    fn new(drawn: Drawn) -> Self {
        let marks = message_marks(&drawn.text, drawn.editing, drawn.markdown);
        let closed = marks
            .as_ref()
            .map(|marks| closed_by(&drawn.text, drawn.editing, marks));
        let words = closed
            .as_ref()
            .map_or_else(BTreeSet::new, |closed| all_words(&drawn.text.text, closed));
        Self {
            drawn,
            marks,
            closed,
            words,
            checked: None,
        }
    }
}

/// What each composer's colours were last made from, so that a frame that
/// changed neither the draft nor the theme parses nothing.
#[derive(Default)]
pub(super) struct ComposerMarks(HashMap<EntityId, Marked>);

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

/// The marks of `draft` as it stands in the composer; none for a slash
/// command, and an escaped message's one byte further on, past the `/` that
/// is not sent. An edit has no slash command. Without `markdown` only the
/// links typed in it have one.
fn message_marks(
    draft: &DraftText,
    editing: bool,
    markdown: bool,
) -> Option<Vec<(Range<usize>, Mark)>> {
    if draft.text.len() > MAX_COLOURED {
        return None;
    }
    // An edit is sent as it stands, a `/` at its start too.
    let split = if editing {
        Ok(draft.clone())
    } else {
        slash::split(draft)
    };
    let message = split.ok()?;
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
    let marks = marks.into_iter();
    Some(
        marks
            .map(|(range, mark)| (range.start + skipped..range.end + skipped, mark))
            .collect(),
    )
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

/// The stretches of `draft` as it stands in the composer that hold no word to
/// check: mentions and custom emoji, links, code and markup, and the `/` that
/// an escaped message starts with. None for what is no message, a slash
/// command, and for a draft too long to be one.
pub(super) fn closed_to_words(
    draft: &DraftText,
    editing: bool,
    markdown: bool,
) -> Option<Vec<Range<usize>>> {
    let marks = message_marks(draft, editing, markdown)?;
    Some(closed_by(draft, editing, &marks))
}

/// As [`closed_to_words`], of a message whose marks are known.
fn closed_by(
    draft: &DraftText,
    editing: bool,
    marks: &[(Range<usize>, Mark)],
) -> Vec<Range<usize>> {
    let escape = (!editing && draft.text.starts_with('/')).then_some(0..1);
    let mentions = draft.mentions.iter().map(|m| m.range.clone());
    let marks = marks
        .iter()
        .filter(|(_, mark)| matches!(mark, Mark::Markup | Mark::Code | Mark::Link))
        .map(|(range, _)| range.clone());
    escape.into_iter().chain(mentions).chain(marks).collect()
}

/// How a misspelled word is drawn: with a wave under it, a shape that no
/// formatting has.
fn misspelled_style(t: &Tokens) -> HighlightStyle {
    HighlightStyle {
        underline: Some(UnderlineStyle {
            thickness: px(1.),
            color: Some(t.danger),
            wavy: true,
        }),
        ..HighlightStyle::default()
    }
}

/// One composer of an open panel.
pub(super) struct Composer {
    pub(super) panel: PanelId,
    pub(super) field: Entity<TextareaState>,
    pub(super) account: usize,
    room: RoomKey,
    target: LookupFor,
    /// Whether it holds an edit of a message.
    pub(super) editing: bool,
}

impl Composer {
    /// Where its settings are looked up.
    pub(super) fn place(&self) -> (usize, RoomKey, LookupFor) {
        (self.account, self.room, self.target)
    }
}

impl Workspace {
    /// The composer of `panel`, if it is a timeline or a thread with one.
    pub(super) fn composer_shown(&self, panel: PanelId) -> Option<Composer> {
        let (account, room, target, field) = match self.panel_kind(panel) {
            PanelKind::Timeline(account, room) => (
                account,
                room,
                LookupFor::Room,
                self.composers.get(&panel.raw())?.clone(),
            ),
            PanelKind::Thread(account, room, _) => (
                account,
                room,
                LookupFor::Thread,
                self.thread_composer(panel)?,
            ),
            _ => return None,
        };
        Some(Composer {
            panel,
            field,
            account,
            room,
            target,
            editing: self.is_editing(panel.raw()),
        })
    }

    /// Whether what `composer` holds is sent as Markdown.
    pub(super) fn takes_markdown(&self, composer: &Composer) -> bool {
        let (account, room, target) = composer.place();
        self.features.composer_markdown(account, room, target)
    }

    /// Colours every timeline and thread composer whose draft, setting or
    /// theme changed since the last frame, or of whose words more is known,
    /// and forgets those that closed.
    pub(super) fn colour_composers(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panels = self.layout.panels().into_iter();
        let composers: Vec<Composer> = panels.filter_map(|p| self.composer_shown(p)).collect();
        self.forget_closed_spelling_menu();
        let mut last = std::mem::take(&mut self.composer_marks.0);
        let mut drafts = Vec::new();
        for composer in composers {
            let id = composer.field.entity_id();
            let drawn = Drawn {
                text: self.draft_in(&composer.field, composer.account, cx),
                editing: composer.editing,
                markdown: self.takes_markdown(&composer),
                styles: MARKS.map(|mark| mark_style(mark, &self.tokens)),
                misspelled: misspelled_style(&self.tokens),
            };
            let checks = self.spelling_checks(&composer, cx);
            let mut state = last
                .remove(&id)
                .filter(|state| state.drawn == drawn)
                .unwrap_or_else(|| Marked::new(drawn));
            let checked = Checked {
                caret: caret_in(&composer.field, window, cx),
                revision: self.spelling.revision(),
                menu: self.spelling.menu_range(composer.panel),
                checks,
            };
            if state.checked.as_ref() != Some(&checked) {
                let decorations = self.decorations(&state, &checked);
                composer
                    .field
                    .update(cx, |field, cx| field.set_decorations(decorations, cx));
                state.checked = Some(checked);
            }
            if let Some(checked) = &state.checked {
                drafts.push((checked.checks.clone(), state.words.clone()));
            }
            self.composer_marks.0.insert(id, state);
        }
        self.look_up_words(&drafts, window, cx);
    }

    /// The marks of a draft, and its misspelled words.
    fn decorations(&self, state: &Marked, checked: &Checked) -> Vec<TextDecoration> {
        let t = &self.tokens;
        let marks = state.marks.iter().flatten();
        let marks =
            marks.map(|(range, mark)| TextDecoration::new(range.clone(), mark_style(*mark, t)));
        let text = &state.drawn.text.text;
        let read = state.closed.as_ref().map(|closed| {
            self.spelling
                .read(text, closed, checked.caret, &checked.checks)
        });
        let misspelled = read.into_iter().flat_map(|read| read.marked);
        let misspelled = misspelled.map(|range| TextDecoration::new(range, misspelled_style(t)));
        // The word that the open menu is of.
        let of_menu = checked.menu.iter().map(|range| {
            let style = HighlightStyle {
                background_color: Some(t.selection),
                ..HighlightStyle::default()
            };
            TextDecoration::new(range.clone(), style)
        });
        marks.chain(misspelled).chain(of_menu).collect()
    }
}

/// Where the caret of `field` stands while somebody writes there. A word it
/// stands in is being typed.
fn caret_in(
    field: &Entity<TextareaState>,
    window: &Window,
    cx: &Context<'_, Workspace>,
) -> Option<usize> {
    let state = field.read(cx);
    let writes = state.focus_handle(cx).is_focused(window) && state.selected_range().is_empty();
    writes.then(|| state.cursor())
}

#[cfg(test)]
mod tests {
    use kyubi_matrix::account::mentions::DraftText;
    use kyubi_matrix::markdown::Mark;

    use super::message_marks;

    /// The stretches of `text` drawn as links, with Markdown on and off.
    fn links(text: &str) -> [Vec<&str>; 2] {
        [true, false].map(|markdown| {
            message_marks(&DraftText::from(text.to_owned()), false, markdown)
                .into_iter()
                .flatten()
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
