// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The colouring of Markdown in the composers (D180,
//! [ui-and-keyboard.md, The composer](../../../../docs/ui-and-keyboard.md#the-composer)).
//!
//! `kyubi_matrix::markdown::marks` says which stretches of a draft are what,
//! from the same parse the message is sent from, so a draft never looks
//! formatted where it would go out as typed. A slash command is no message
//! and takes no colours, and neither does a draft in a room whose
//! `composer.markdown` is not known to be on.

use std::collections::HashMap;
use std::ops::Range;

use gpui::{
    Context, Entity, EntityId, FontStyle, FontWeight, HighlightStyle, SharedString,
    StrikethroughStyle, UnderlineStyle, Window, px,
};
use gpui_base::input::{TextDecoration, TextareaState};
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::markdown::{self, Mark};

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
    text: SharedString,
    /// The theme's styles of [`MARKS`], or `None` when nothing is coloured.
    styles: Option<[HighlightStyle; MARKS.len()]>,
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
/// is not sent.
fn draft_marks(draft: &str) -> Vec<(Range<usize>, Mark)> {
    if draft.len() > MAX_COLOURED {
        return Vec::new();
    }
    let Ok(message) = slash::split(draft) else {
        return Vec::new();
    };
    let skipped = draft.len().saturating_sub(message.len());
    markdown::marks(&message)
        .into_iter()
        .map(|(range, mark)| (range.start + skipped..range.end + skipped, mark))
        .collect()
}

impl Workspace {
    /// Colours every timeline and thread composer whose draft, setting or
    /// theme changed since the last frame, and forgets those that closed.
    pub(super) fn colour_composers(&mut self, cx: &mut Context<'_, Self>) {
        let composers: Vec<(Entity<TextareaState>, usize, RoomKey, LookupFor)> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|panel| match self.panel_kind(panel) {
                PanelKind::Timeline(account, room) => Some((
                    self.composers.get(&panel.raw())?.clone(),
                    account,
                    room,
                    LookupFor::Room,
                )),
                PanelKind::Thread(account, room, _) => Some((
                    self.thread_composer(panel)?,
                    account,
                    room,
                    LookupFor::Thread,
                )),
                _ => None,
            })
            .collect();
        self.composer_marks
            .0
            .retain(|id, _| composers.iter().any(|(c, ..)| c.entity_id() == *id));
        for (composer, account, room, target) in composers {
            let now = Drawn {
                text: composer.read(cx).value(),
                styles: self
                    .features
                    .composer_markdown(account, room, target)
                    .then(|| MARKS.map(|mark| mark_style(mark, &self.tokens))),
            };
            if self.composer_marks.0.get(&composer.entity_id()) == Some(&now) {
                continue;
            }
            let decorations = if now.styles.is_some() {
                draft_marks(&now.text)
                    .into_iter()
                    .map(|(range, mark)| TextDecoration::new(range, mark_style(mark, &self.tokens)))
                    .collect()
            } else {
                Vec::new()
            };
            composer.update(cx, |state, cx| state.set_decorations(decorations, cx));
            self.composer_marks.0.insert(composer.entity_id(), now);
        }
    }
}
