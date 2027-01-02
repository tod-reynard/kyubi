// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A message's rich text in a timeline row
//! ([ui-and-keyboard.md, Rich text](../../../../docs/ui-and-keyboard.md#rich-text-formatted_body-to-kyubis-span-model)).
//!
//! A row whose event carries an HTML `formatted_body` is drawn from it:
//! [`crate::html::tokens`] parses it, `kyubi_core::rich_text::sanitize`
//! decides what is kept (HS-1 to HS-9), and this module draws the answer as
//! blocks of styled text, slicing each text run where the core proved a
//! character boundary. When the sanitizer keeps nothing, or there is no
//! `formatted_body`, the row shows `body` as plain text.
//!
//! The parse runs on GPUI's background executor, never on the UI thread:
//! html5ever's tree builder takes seconds over a hostile message nested
//! thousands deep, which is still within an event's size. The first time a
//! row is drawn its body is asked for and the row shows `body` meanwhile;
//! once the answer is in the cache the row's list item is measured again
//! and drawn from it. An action that needs a body whose answer is not in
//! yet (`timeline::OpenLink` on a row never drawn, or drawn a moment ago)
//! parses it on the spot, on the user's request.
//!
//! A spoiler is drawn masked until `timeline::ToggleSpoilers` (or a click
//! on it) reveals the row's spoilers, which the panel keeps for the row
//! (the action also reveals those of a generic fallback row's formatted
//! `m.text`, drawn as text);
//! the masking is applied as the row is drawn, never in the cache. A body
//! the sanitizer cut short ends with a "Message shortened" control that
//! selects the row and shows its source, as `g s` does.
//!
//! A `details` block is drawn collapsed until `timeline::ToggleDetails`
//! (or a click on its summary) opens it, which the panel keeps by row and
//! the block's place among the row's `details` (D139); panels that take no
//! click draw it open.
//!
//! A `MatrixLink` node is drawn as a pill, one that names a user as
//! `@Display Name`, and a `Link` node as a link. A tooltip says whom or
//! what either names, since its text is the sender's own. A click on either runs [`actions::OpenLink`], which asks the core's
//! `link_action_for` with the panel's network policy (LA-1 to LA-11). On
//! `OpenInApp` the panel's account finds what the Matrix link names
//! (`kyubi_matrix::account::links`); every other answer is the link
//! opener's (`link_opener.rs`). An `<img>` in the HTML shows its `alt` text
//! only: nothing is fetched, unless it is a custom emoji (D510), which loads
//! as an image preview does (`custom_emoji.rs`). The image of an image message is drawn above
//! its text (`previews.rs`).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui::{
    AnyElement, App, Bounds, Context, DispatchPhase, FontStyle, FontWeight, HighlightStyle, Hsla,
    IntoElement, MouseButton, MouseDownEvent, MouseUpEvent, ParentElement, Pixels, Rems, Rgba,
    Role, SharedString, StrikethroughStyle, StyledText, TextLayout, UnderlineStyle, WeakEntity,
    Window, canvas, div, fill, point, prelude::*, px,
};
use kyubi_core::app_link::{self, AppLink};
use kyubi_core::copied::copied_pieces;
use kyubi_core::egress::{LinkShows, link_shows};
use kyubi_core::ids::{MatrixUri, UriKind};
use kyubi_core::media_limits::MediaLimits;
use kyubi_core::message_text::{looked_through, only_emoji};
use kyubi_core::renderer::FallbackRow;
use kyubi_core::rich_text::{HtmlAttr, HtmlToken, Kind, Limits, Rgb, RichToken, Theme, sanitize};
use kyubi_feature_api::dispatch::{Choice, Fallback};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::focused::FocusTarget;
use kyubi_matrix::account::knocking::Place;
use kyubi_matrix::account::links::{
    LinkCame, LinkCommand, LinkError, LinkTarget, LinkedEvent, link_reply,
};
use kyubi_matrix::account::one_line::Run;
use kyubi_matrix::account::previews::PreviewKey;
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::account::rows::{
    RoomKey, RowContent, RowKey, SPOILER_TEXT, SentAs, TimelineRow, body_as_line, may_hold_spoiler,
    quote_name,
};
use kyubi_matrix::markdown::emoji_text;
use kyubi_matrix::typed_links::typed_links;
use tokio::sync::oneshot;

use super::custom_emoji::{ReactionKey, over_text, when_seen};
use super::drawings::{CodeDrawing, Drawn, Where};
use super::emoji_large::{self, Large};
use super::focused_row::{PanelRow, Shows};
use super::identity::Element;
use super::key_tip::Words;
use super::knocking::{From, Wish};
use super::link_opener::{Agreed, LINK_DONE, LinkAsk};
use super::link_panel::Followed;
use super::navigator_view::tip;
use super::page_turns::AskedBy;
use super::previews::Shown;
use super::staged::InPlace as _;
use super::text_select::{self, Picked, Said, Selectable};
use super::{PanelKind, Workspace, link_tips};
use crate::a11y::Pressable as _;
use crate::assets::{Icon, icon};
use crate::emoji::PLACE;
use crate::picture::Picture;
use crate::settings::SettingsGlobal;
use crate::settings_editor;
use crate::snapshot::RichSnap;
use crate::syntax::{self, Syntax};
use crate::theme::{MARK, OUTLINE, TEXT, Tokens, fonts, scaled, spaced};

pub(super) mod document;
pub(super) mod formatted;
mod topic_text;

/// The rich-text actions: core timeline actions.
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument struct holds integers"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Open a link of a message: a Matrix link in the app, through the
    /// panel's account; a web link in the browser that the settings name, or
    /// in the one chosen in a panel at the link. With no arguments, the
    /// first link of the selected message.
    #[derive(Clone, PartialEq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = timeline)]
    pub struct OpenLink {
        /// The panel's ID, as the snapshot gives it; the focused
        /// panel when absent. A click names the panel it was in.
        #[serde(default)]
        pub panel: Option<u64>,
        /// The row's key, as the snapshot gives it; the selected row when
        /// absent.
        #[serde(default)]
        pub row: Option<u64>,
        /// The link's place among the row's links, from 0.
        #[serde(default)]
        pub link: usize,
        /// Whether to ask which browser, whatever the settings say.
        #[serde(default)]
        pub ask: bool,
    }

    /// Reveal a message's spoilers, or mask them again. With no arguments,
    /// the selected message of the focused panel.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = timeline)]
    pub struct ToggleSpoilers {
        /// The panel's ID, as the snapshot gives it; the focused
        /// panel when absent. A click names the panel it was in.
        #[serde(default)]
        pub panel: Option<u64>,
        /// The row's key, as the snapshot gives it; the selected row when
        /// absent.
        #[serde(default)]
        pub row: Option<u64>,
    }

    /// Open a message's collapsed `details` blocks, or close them again
    /// (D139). With no arguments, the selected message of the focused
    /// timeline panel: every block opens when any is closed, and every
    /// block closes when all are open.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = timeline)]
    pub struct ToggleDetails {
        /// The panel's ID, as the snapshot gives it; the focused
        /// panel when absent. A click names the panel it was in.
        #[serde(default)]
        pub panel: Option<u64>,
        /// The row's key, as the snapshot gives it; the selected row when
        /// absent.
        #[serde(default)]
        pub row: Option<u64>,
        /// The block's place among the message's `details`, from 0, in
        /// document order; all of them when absent.
        #[serde(default)]
        pub details: Option<usize>,
    }
}

/// How a block is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockKind {
    Text,
    /// A heading and its level, from 1.
    Heading(u8),
    Quote,
    Code,
    Rule,
    /// Small text: a block all of whose text is a superscript or a
    /// subscript, as a `-# ` line is sent (D136).
    Small,
}

/// The corner radius of a pill.
const PILL: Rems = scaled(5.);

/// How strongly a pill's wash shows its colour, the accent's or the
/// mentioned person's.
pub(super) const PILL_WASH: f32 = 0.16;

/// The size of the text of a message that is only emoji, twice a text's
/// (D266), and the height of its line.
const LARGE_EMOJI: f32 = 2.0 * TEXT;
const LARGE_EMOJI_LINE: f32 = 1.3 * LARGE_EMOJI;

/// The space inside a pill, at each end of its text: a no-break space of
/// the text itself, so that what is beside the pill keeps its distance.
const PILL_PAD: &str = "\u{a0}";

/// The inline styles in force over a stretch of text.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Inline {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    code: bool,
    link: bool,
    mention: bool,
    spoiler: bool,
    /// The label that stands for a masked spoiler ([`SPOILER_LABEL`]).
    labelled: bool,
    /// Inside a superscript or a subscript.
    small: bool,
    colour: Option<Rgb>,
}

/// A custom emoji in a block's text.
#[derive(Clone)]
struct InlinePicture {
    /// The [`PLACE`] that keeps its place.
    range: Range<usize>,
    /// The picture's address, which nothing shows.
    uri: Arc<str>,
    /// What it is called, as the message says it: `:name:`.
    name: Arc<str>,
}

/// One block of drawn text.
#[derive(Clone)]
struct Block {
    kind: BlockKind,
    indent: usize,
    text: String,
    styles: Vec<(Range<usize>, Inline)>,
    /// The links in the text, with their place in [`Prepared::links`].
    links: Vec<(Range<usize>, usize)>,
    /// The stretches of the text that are Matrix links, drawn as pills.
    pills: Vec<Range<usize>>,
    /// The custom emoji in the text, each over its [`PLACE`] (D510).
    pictures: Vec<InlinePicture>,
    /// The stretches of the text inside a spoiler.
    spoilers: Vec<Range<usize>>,
    /// A code block's language, from the class of the `code` inside it.
    language: Option<String>,
    /// A code block's highlighting, when its language is one the
    /// highlighter knows (D136).
    syntax: Vec<(Range<usize>, Syntax)>,
    /// Where the block stands among the message's `details` (D139).
    fold: Fold,
    /// The stretch that names the sender of an action, drawn in their
    /// colour (D266).
    actor: Option<Range<usize>>,
    /// The table cell the block is in, if it is in one.
    cell: Option<TableCell>,
    /// Whether it begins with the marker of a list's item.
    item: bool,
    /// The quotes, lists and tables it stands in, for a copy of it (D1330).
    within: Vec<formatted::Holder>,
    /// What a code block is drawn as, where it is (D932).
    drawing: Option<CodeDrawing>,
}

/// A cell of a table: a block inside one has the cell's place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TableCell {
    /// The table's place among the message's.
    table: usize,
    /// The cell's row, from 1, and its column, from 0.
    row: u16,
    column: u16,
    header: bool,
    /// How far in the table stands, and how many quotes it is in.
    indent: usize,
    quote: usize,
}

/// The most columns and rows a table is drawn with, so that a hostile one
/// costs little more to lay out than its text. What a row holds past the last
/// column goes on in that column, and rows past the last are lines of text.
const MOST_COLUMNS: u16 = 16;
const MOST_ROWS: u16 = 500;

/// What stands between two cells of a row where a table is text.
pub(super) const CELL_BREAK: &str = " \u{2502} ";

/// What stands before `next` where the blocks of a message are text: a line
/// break, or [`CELL_BREAK`] between two cells of one row.
fn break_before(before: Option<&Block>, next: &Block) -> &'static str {
    let Some(before) = before else {
        return "";
    };
    match (before.cell, next.cell) {
        (Some(a), Some(b)) if (a.table, a.row) == (b.table, b.row) && a.column != b.column => {
            CELL_BREAK
        }
        _ => "\n",
    }
}

/// Where a block stands among a message's `details` elements, each named by
/// its place among them in document order (D139).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Fold {
    /// The `details` the block is inside, outermost first, but for the one
    /// it summarises: it shows only while each of these is open.
    inside: Vec<usize>,
    /// The `details` whose `summary` the block is: the line that stays in
    /// sight and opens and closes it.
    summary: Option<usize>,
}

impl Fold {
    /// Where a block finished now stands: inside each `details` open on the
    /// walk but for those whose own `summary`, among `summaries`, holds it,
    /// and the summary of the innermost, if that is one of those.
    fn at(details: &[(usize, usize)], summaries: &[usize]) -> Self {
        Self {
            inside: details
                .iter()
                .map(|(d, _)| *d)
                .filter(|d| !summaries.contains(d))
                .collect(),
            summary: details
                .last()
                .map(|(d, _)| *d)
                .filter(|d| summaries.contains(d)),
        }
    }
}

/// What a `details` with no `summary` shows in its place, as browsers do.
const DETAILS_LABEL: &str = "Details";

/// Cuts each of `stretches` as `cut` says, and drops what is left empty.
fn cut_all<T>(stretches: &mut Vec<(Range<usize>, T)>, cut: impl Fn(&Range<usize>) -> Range<usize>) {
    stretches.retain_mut(|(r, _)| {
        *r = cut(r);
        r.start < r.end
    });
}

impl Block {
    fn new(kind: BlockKind, indent: usize) -> Self {
        Self {
            kind,
            indent,
            text: String::new(),
            styles: Vec::new(),
            links: Vec::new(),
            pills: Vec::new(),
            pictures: Vec::new(),
            spoilers: Vec::new(),
            language: None,
            syntax: Vec::new(),
            fold: Fold::default(),
            actor: None,
            cell: None,
            item: false,
            within: Vec::new(),
            drawing: None,
        }
    }

    /// The block with `lead`, an action's asterisk and its sender's name,
    /// before its text (D266).
    fn led(&self, lead: &str) -> Self {
        let by = lead.len();
        let on = |r: &Range<usize>| r.start + by..r.end + by;
        Self {
            kind: self.kind,
            indent: self.indent,
            text: format!("{lead}{}", self.text),
            styles: self.styles.iter().map(|(r, s)| (on(r), *s)).collect(),
            links: self.links.iter().map(|(r, l)| (on(r), *l)).collect(),
            pills: self.pills.iter().map(on).collect(),
            pictures: self
                .pictures
                .iter()
                .map(|picture| InlinePicture {
                    range: on(&picture.range),
                    ..picture.clone()
                })
                .collect(),
            spoilers: self.spoilers.iter().map(on).collect(),
            language: self.language.clone(),
            syntax: self.syntax.iter().map(|(r, s)| (on(r), *s)).collect(),
            fold: self.fold.clone(),
            actor: Some(ACTION_MARK.len()..by.saturating_sub(1)),
            cell: self.cell,
            item: self.item,
            within: self.within.clone(),
            drawing: self.drawing.clone(),
        }
    }

    /// Drops the white space at the end of the block, as HTML lays it out
    /// (D136): the spaces and line breaks that end a block of text, and
    /// the line breaks that end a code block, whose spaces are its own.
    /// Every stretch is cut to what is left.
    fn trim_end(&mut self) {
        let kept = if self.kind == BlockKind::Code {
            self.text.trim_end_matches('\n').len()
        } else {
            self.text.trim_end_matches([' ', '\n']).len()
        };
        if kept == self.text.len() {
            return;
        }
        // A space or a line break is one byte, so this is a boundary.
        *self = std::mem::replace(self, Self::new(self.kind, self.indent)).part(0..kept);
    }

    /// The stretch `part` of the block's text, between two boundaries, as a
    /// block, with every stretch cut to what is left.
    fn part(mut self, part: Range<usize>) -> Self {
        self.text.truncate(part.end);
        self.text.drain(..part.start);
        let cut = |r: &Range<usize>| {
            let end = r.end.clamp(part.start, part.end);
            r.start.clamp(part.start, end) - part.start..end - part.start
        };
        cut_all(&mut self.styles, cut);
        cut_all(&mut self.links, cut);
        cut_all(&mut self.syntax, cut);
        // A picture's place holds no space and no line's end, so none is cut
        // in part.
        self.pictures.retain_mut(|picture| {
            picture.range = cut(&picture.range);
            picture.range.start < picture.range.end
        });
        for stretches in [&mut self.pills, &mut self.spoilers] {
            stretches.retain_mut(|r| {
                *r = cut(r);
                r.start < r.end
            });
        }
        self
    }

    /// The block in parts of at most `most` bytes of text, or a little more,
    /// each cut behind a space, or a line's end in code. A link stays whole,
    /// since its element is named by its place among them.
    fn parts(self, most: usize) -> Vec<Self> {
        let code = self.kind == BlockKind::Code;
        let mut parts = Vec::new();
        let mut from = 0;
        while self.text.len() - from > most {
            let far = self.text.floor_char_boundary(from + most).max(from + 1);
            let far = self.text.ceil_char_boundary(far);
            let within = self.text.get(from..far).unwrap_or_default();
            let last = within.rfind(if code { '\n' } else { ' ' });
            let mut to = last.map_or(far, |at| from + at + 1);
            if let Some((link, _)) = self.links.iter().find(|(r, _)| r.start < to && to < r.end) {
                to = if link.start > from {
                    link.start
                } else {
                    link.end
                };
            }
            // The line's end that is cut at is not drawn.
            let end = to - usize::from(code && self.text.as_bytes().get(to - 1) == Some(&b'\n'));
            let mut part = self.clone().part(from..end.max(from));
            part.item &= from == 0;
            parts.push(part);
            from = to;
        }
        let len = self.text.len();
        if from == 0 {
            parts.push(self);
        } else if from < len {
            let mut part = self.part(from..len);
            part.item = false;
            parts.push(part);
        }
        parts
    }

    /// Whether any of the stretch `range` is inside a spoiler.
    fn meets_spoiler(&self, range: &Range<usize>) -> bool {
        let over = |s: &Range<usize>| s.start < range.end && range.start < s.end;
        self.spoilers.iter().any(over)
    }

    /// The text as it is drawn, and which of it takes the blank face: the
    /// places of its pictures and, unless its spoilers are `revealed`, those
    /// of the emoji in them. An emoji is drawn in colours of its own, so one
    /// under a mask would show through it (B1069). Every byte offset into
    /// the text holds in this one.
    fn masked_text(&self, revealed: bool) -> (String, Vec<(Range<usize>, SharedString)>) {
        let covered: &[Range<usize>] = if revealed { &[] } else { &self.spoilers };
        let (text, blanks) = crate::emoji::without_colour(&self.text, covered);
        let mut blanks: Vec<Range<usize>> = blanks
            .into_iter()
            .chain(self.pictures.iter().map(|place| place.range.clone()))
            .collect();
        blanks.sort_unstable_by_key(|range| range.start);
        let blank = |range| (range, SharedString::from(crate::assets::BLANK));
        (text, blanks.into_iter().map(blank).collect())
    }

    /// Whether every stretch of the block's text that is not white space
    /// is a superscript or a subscript: a line of small text.
    fn all_small(&self) -> bool {
        let mut seen = false;
        for (range, inline) in &self.styles {
            let blank = self
                .text
                .get(range.clone())
                .is_none_or(|t| t.trim().is_empty());
            if blank {
                continue;
            }
            if !inline.small {
                return false;
            }
            seen = true;
        }
        seen
    }

    /// The block with [`SPOILER_LABEL`] in place of each spoiler's text, so
    /// that a masked spoiler says what it is and not how long it is (D400).
    /// A style, a link or a pill keeps what of it lies outside the spoilers.
    fn labelled(&self) -> Self {
        let mut out = Self::new(self.kind, self.indent);
        out.language.clone_from(&self.language);
        out.fold.clone_from(&self.fold);
        out.cell = self.cell;
        out.item = self.item;
        out.within.clone_from(&self.within);
        out.drawing.clone_from(&self.drawing);
        for piece in copied_pieces(0, self.text.len(), &self.spoilers) {
            let start = out.text.len();
            if piece.masked {
                out.text.push_str(SPOILER_LABEL);
                let label = start..out.text.len();
                let masked = Inline {
                    spoiler: true,
                    labelled: true,
                    ..Inline::default()
                };
                out.styles.push((label.clone(), masked));
                out.spoilers.push(label);
                continue;
            }
            let from = piece.from..piece.to;
            out.text
                .push_str(self.text.get(from.clone()).unwrap_or_default());
            // Where a stretch of the old text stands in the new one, if any
            // of it is in this piece.
            let moved = |r: &Range<usize>| {
                let (first, last) = (r.start.max(from.start), r.end.min(from.end));
                (first < last).then(|| start + first - from.start..start + last - from.start)
            };
            let styles = self.styles.iter();
            out.styles
                .extend(styles.filter_map(|(r, s)| Some((moved(r)?, *s))));
            let links = self.links.iter();
            out.links
                .extend(links.filter_map(|(r, place)| Some((moved(r)?, *place))));
            out.pills.extend(self.pills.iter().filter_map(&moved));
            let pictures = self.pictures.iter();
            out.pictures.extend(pictures.filter_map(|picture| {
                let range = moved(&picture.range)?;
                Some(InlinePicture {
                    range,
                    ..picture.clone()
                })
            }));
            let syntax = self.syntax.iter();
            out.syntax
                .extend(syntax.filter_map(|(r, class)| Some((moved(r)?, *class))));
        }
        out
    }

    /// The block with the name in place of each custom emoji whose start is
    /// in `gone`: those with no picture to draw.
    fn with_names(&self, gone: &[usize]) -> Self {
        let mut out = Self::new(self.kind, self.indent);
        out.language.clone_from(&self.language);
        out.fold.clone_from(&self.fold);
        out.actor.clone_from(&self.actor);
        out.cell = self.cell;
        out.item = self.item;
        out.within.clone_from(&self.within);
        let is_gone = |picture: &&InlinePicture| gone.contains(&picture.range.start);
        let mut from = 0;
        for picture in self.pictures.iter().filter(is_gone) {
            let before = self.text.get(from..picture.range.start);
            out.text.push_str(before.unwrap_or_default());
            out.text.push_str(&picture.name);
            from = picture.range.end;
        }
        out.text.push_str(self.text.get(from..).unwrap_or_default());
        // A stretch starts and ends beside a place, never inside one.
        let at = |place: usize| {
            let before = self.pictures.iter().filter(is_gone);
            let before = before.filter(|picture| picture.range.end <= place);
            before.fold(place, |place, picture| {
                (place + picture.name.len()).saturating_sub(picture.range.len())
            })
        };
        let moved = |r: &Range<usize>| at(r.start)..at(r.end);
        let styles = self.styles.iter();
        out.styles = styles.map(|(r, style)| (moved(r), *style)).collect();
        let links = self.links.iter();
        out.links = links.map(|(r, place)| (moved(r), *place)).collect();
        out.pills = self.pills.iter().map(moved).collect();
        out.spoilers = self.spoilers.iter().map(moved).collect();
        let syntax = self.syntax.iter();
        out.syntax = syntax.map(|(r, class)| (moved(r), *class)).collect();
        let left = self.pictures.iter().filter(|picture| !is_gone(picture));
        out.pictures = left
            .map(|picture| InlinePicture {
                range: moved(&picture.range),
                ..picture.clone()
            })
            .collect();
        out
    }

    /// The emoji of the text that are not `masked`, in order: the place of
    /// each, what tells it from others, and how it is shown large, a custom
    /// one with the picture `shown` has for it.
    fn emoji(
        &self,
        masked: &dyn Fn(&Range<usize>) -> bool,
        shown: impl Fn(&InlinePicture) -> Shown,
    ) -> Vec<(Range<usize>, Arc<str>, Large)> {
        let mut all: Vec<_> = emoji_large::emoji_in(&self.text)
            .into_iter()
            .filter(|(range, _)| !masked(range))
            .map(|(range, emoji)| (range, Arc::from(emoji.as_str()), large_of(emoji)))
            .collect();
        // `shown` asks for a picture, so a masked one never gets there.
        let pictures = self.pictures.iter().filter(|p| !masked(&p.range));
        all.extend(pictures.map(|picture| {
            let name = SharedString::from(&*picture.name);
            let large = Large::of(ReactionKey::custom(name, shown(picture)));
            (picture.range.clone(), Arc::clone(&picture.uri), large)
        }));
        all.sort_by_key(|(range, ..)| range.start);
        all
    }

    /// Appends what is shown of the text at `range` to `out`: each masked
    /// spoiler it takes in, whole or in part, as [`SPOILER_MASK_TEXT`], and
    /// the rest as [`Block::push_said`] has it. Which part is which the core
    /// decides (component 86, PC-1).
    fn push_shown(&self, out: &mut String, range: &Range<usize>, revealed: bool) {
        // The masks are of the text that is sliced: both are this block's.
        let masks: &[Range<usize>] = if revealed { &[] } else { &self.spoilers };
        for piece in copied_pieces(range.start, range.end, masks) {
            if piece.masked {
                out.push_str(SPOILER_MASK_TEXT);
            } else {
                self.push_said(out, &(piece.from..piece.to));
            }
        }
    }

    /// Appends the text at `range` to `out`, without the pills' padding and
    /// with the name of each custom emoji.
    fn push_said(&self, out: &mut String, range: &Range<usize>) {
        let Some(text) = self.text.get(range.clone()) else {
            return;
        };
        let pad = |at: usize| {
            self.pills
                .iter()
                .any(|r| at == r.start || at + PILL_PAD.len() == r.end)
        };
        for (at, c) in text.char_indices() {
            let at = range.start + at;
            if PILL_PAD.contains(c) && pad(at) {
                continue;
            }
            match self.pictures.iter().find(|p| p.range.start == at) {
                Some(picture) => out.push_str(&picture.name),
                None => out.push(c),
            }
        }
    }
}

/// The line over a reply as a block (D696): what the account made of the
/// message, with a place for each custom emoji that has a picture.
fn line_block(runs: &[Run]) -> Block {
    let mut block = Block::new(BlockKind::Text, 0);
    for run in runs {
        let start = block.text.len();
        block.text.push_str(match &run.picture {
            Some(_) => PLACE,
            None => &run.text,
        });
        let range = start..block.text.len();
        if let Some(emoji) = &run.picture {
            block.pictures.push(InlinePicture {
                range: range.clone(),
                uri: Arc::clone(&emoji.uri),
                name: Arc::clone(&run.text),
            });
        }
        let style = run.style;
        if style.spoiler {
            match block.spoilers.last_mut() {
                Some(last) if last.end == start => last.end = range.end,
                _ => block.spoilers.push(range.clone()),
            }
        }
        let inline = Inline {
            bold: style.bold,
            italic: style.italic,
            strike: style.strike,
            code: style.code,
            mention: style.mention,
            spoiler: style.spoiler,
            ..Inline::default()
        };
        block.styles.push((range, inline));
    }
    block
}

/// What the line over a reply says, with its spoilers masked and its custom
/// emoji by name.
pub(super) fn line_words(runs: &[Run]) -> String {
    let block = line_block(runs);
    let mut out = String::new();
    block.push_shown(&mut out, &(0..block.text.len()), false);
    out
}

/// An emoji of Unicode's as it is shown large.
fn large_of(emoji: &emojis::Emoji) -> Large {
    Large::of(ReactionKey::text(emoji.as_str().to_owned()))
}

/// A message's rich text, ready to draw.
pub(super) struct Prepared {
    blocks: Vec<Block>,
    /// The targets of the links, Matrix links and others, in document
    /// order.
    links: Vec<String>,
    shortened: bool,
    /// How many `details` the message holds (D139).
    details: usize,
    /// The blocks with [`SPOILER_LABEL`] in place of each spoiler, where the
    /// theme is a high-contrast one and the message holds a spoiler (D400).
    labelled: Option<Vec<Block>>,
}

impl Prepared {
    /// The blocks a row draws while its spoilers are `revealed` or masked.
    fn drawn(&self, revealed: bool) -> &[Block] {
        match &self.labelled {
            Some(labelled) if !revealed => labelled,
            _ => &self.blocks,
        }
    }

    /// What the stretch `range` of block `at`, as it is drawn, is copied as,
    /// with its masked spoilers as text only where the row's are `revealed`.
    /// `changed` is what is drawn in the block's place, if anything is
    /// ([`Block::with_names`]).
    fn said(
        &self,
        at: usize,
        changed: Option<&Block>,
        range: &Range<usize>,
        revealed: bool,
    ) -> String {
        let mut out = String::new();
        let blocks = self.drawn(revealed);
        if let Some(block) = changed.or_else(|| blocks.get(at)) {
            block.push_shown(&mut out, range, revealed);
            // The rest of the row follows on the same line.
            let next = blocks.get(at + 1);
            if next.is_some_and(|next| break_before(Some(block), next) == CELL_BREAK) {
                out.push(text_select::CELL_END);
            }
        }
        out
    }

    /// The text of an action: `lead` before the first line of text, or on a
    /// line of its own where the message opens with something else (D266).
    fn led(&self, lead: &str) -> Self {
        let led = |all: &[Block]| {
            let mut blocks = all.iter();
            let mut led = Vec::with_capacity(all.len() + 1);
            match all.first() {
                Some(first)
                    if first.kind == BlockKind::Text
                        && first.indent == 0
                        && first.cell.is_none() =>
                {
                    blocks.next();
                    led.push(first.led(lead));
                }
                _ => led.push(Block::new(BlockKind::Text, 0).led(lead)),
            }
            led.extend(blocks.cloned());
            led
        };
        Self {
            blocks: led(&self.blocks),
            links: self.links.clone(),
            shortened: self.shortened,
            details: self.details,
            labelled: self.labelled.as_deref().map(led),
        }
    }

    /// What the message shows for link `place`.
    fn link_text(&self, place: usize) -> String {
        let shown = self.blocks.iter().flat_map(|block| {
            let links = block.links.iter().filter(move |(_, at)| *at == place);
            links.filter_map(|(range, _)| block.text.get(range.clone()))
        });
        shown.collect::<Vec<_>>().join(" ")
    }

    /// Whether any of link `place`'s text is inside a spoiler, which hides
    /// the link while it is masked.
    fn in_spoiler(&self, place: usize) -> bool {
        self.blocks.iter().any(|block| {
            let mut links = block.links.iter().filter(|(_, at)| *at == place);
            links.any(|(range, _)| block.meets_spoiler(range))
        })
    }

    /// Whether any of the text is inside a spoiler.
    fn has_spoilers(&self) -> bool {
        self.blocks.iter().any(|b| !b.spoilers.is_empty())
    }

    /// The blocks that are drawn (D932), in document order.
    fn drawings(&self) -> impl Iterator<Item = (&CodeDrawing, &Block)> {
        let blocks = self.blocks.iter();
        blocks.filter_map(|block| Some((block.drawing.as_ref()?, block)))
    }
}

/// What a message that may hold a spoiler shows, as its text and in its
/// label, while nothing has read its body: before its parse is in, when
/// the sanitizer kept nothing of it, and in a view that draws no rich text.
pub(super) const SPOILER_PENDING_TEXT: &str = SPOILER_TEXT;

/// What a link of a message read with another account's key answers.
pub(super) const POOLED_LINK: &str =
    "Refused: another account's key opened this message, so open its links from that account";

/// Said of a link that a masked spoiler hides.
pub(super) const HIDDEN_LINK: &str = "Refused: a spoiler hides the link until it is revealed";

/// What a masked spoiler shows in a high-contrast theme (D400), padded as a
/// pill's text is.
const SPOILER_LABEL: &str = "\u{a0}Spoiler\u{a0}";

/// What stands for a masked spoiler in a row's label and snapshot text.
const SPOILER_MASK_TEXT: &str = "(spoiler)";

/// What stands for a drawing in a row's label and snapshot text, as the core
/// writes it for one in a `body` (DS-12).
const DRAWING_TEXT: &str = "Drawing";

/// A parsed body's text with each spoiler replaced by
/// [`SPOILER_MASK_TEXT`], block by block.
fn masked_text(rich: &Prepared) -> String {
    laid_out(rich, |block, out| {
        block.push_shown(out, &(0..block.text.len()), false);
    })
}

/// [`masked_text`] with [`DRAWING_TEXT`] for a block that is drawn, but for one
/// in a spoiler.
fn masked_line(rich: &Prepared) -> String {
    laid_out(rich, |block, out| {
        if block.drawing.is_some() && block.spoilers.is_empty() {
            out.push_str(DRAWING_TEXT);
        } else {
            block.push_shown(out, &(0..block.text.len()), false);
        }
    })
}

/// The text of `rich`, block by block, each as `said` puts it.
fn laid_out(rich: &Prepared, said: impl Fn(&Block, &mut String)) -> String {
    let mut out = String::new();
    let mut before = None;
    for block in rich.blocks.iter().filter(|b| b.kind != BlockKind::Rule) {
        out.push_str(break_before(before.replace(block), block));
        said(block, &mut out);
    }
    out
}

/// A parsed body's text with its spoilers in the clear, block by block, as
/// [`masked_text`] lays it out.
fn clear_text(rich: &Prepared) -> String {
    laid_out(rich, |block, out| {
        block.push_said(out, &(0..block.text.len()));
    })
}

/// A message's `body` for a place that cannot mask a spoiler (a desktop
/// notification): [`SPOILER_PENDING_TEXT`] when `html`, its formatted
/// body, may hold a spoiler, and `body` otherwise, with a word for each
/// drawing in it ([`body_as_line`]).
pub(super) fn spoiler_free(html: Option<&str>, body: &str) -> String {
    if html.is_some_and(may_hold_spoiler) {
        SPOILER_PENDING_TEXT.to_owned()
    } else {
        body_as_line(body)
    }
}

/// What a row's rich text is made from.
#[derive(Clone)]
struct RichSource {
    text: Arc<str>,
    /// Whether it is plain text with links typed in it, and not HTML (D266,
    /// D269).
    plain: bool,
}

impl RichSource {
    /// A row's: its HTML, or its plain text where the core finds a link in
    /// it.
    fn of(row: &TimelineRow) -> Option<Self> {
        row.rich_html().map(Self::html).or_else(|| {
            let text = row.source.as_deref()?.addressed.as_ref()?;
            Some(Self {
                text: Arc::clone(text),
                plain: true,
            })
        })
    }

    fn html(html: &Arc<str>) -> Self {
        Self {
            text: Arc::clone(html),
            plain: false,
        }
    }

    fn prepare(&self, theme: Theme) -> Option<Prepared> {
        if self.plain {
            prepare_plain(&self.text, theme)
        } else {
            prepare(&self.text, theme)
        }
    }
}

/// What stands before the sender's name in an action (D266).
const ACTION_MARK: &str = "* ";

/// What stands before the text of the action of somebody called `name`.
fn action_lead(name: &str) -> String {
    format!("{ACTION_MARK}{name} ")
}

/// `text`, which row `row` shows, as its label, its snapshot and a list of
/// messages say it: an action with its sender before it (D266). The name is
/// the label's, never a Matrix identifier.
pub(super) fn as_said(row: &TimelineRow, text: String) -> String {
    if is_action(row) {
        action_lead(crate::accounts::sender_label(row)) + text.as_str()
    } else {
        text
    }
}

/// Whether a row is an `m.emote`.
fn is_action(row: &TimelineRow) -> bool {
    matches!(
        row.content,
        RowContent::Message {
            sent_as: SentAs::Emote,
            ..
        }
    )
}

/// Whether a row is an `m.notice`.
fn is_notice(row: &TimelineRow) -> bool {
    matches!(&row.content, RowContent::Message { sent_as, .. } if *sent_as == SentAs::Notice)
}

/// Whether a row's message has no formatting and `text`, its text, is only
/// emoji (MT-7), which is drawn large (D266).
fn is_large(row: &TimelineRow, text: &str) -> bool {
    matches!(&row.content, RowContent::Message { sent_as, .. } if *sent_as != SentAs::Emote)
        && row.rich_html().is_none()
        && only_emoji(&crate::emoji::chars(text))
}

/// A message's text where a view cannot reveal a spoiler (the pinned
/// list): [`spoiler_free`] over the HTML its rich
/// text is drawn from, its formatted body or its formatted caption.
pub(super) fn plain_body(row: &TimelineRow, body: &str) -> String {
    spoiler_free(row.rich_html().map(|h| &**h), body)
}

/// A row's text with its spoilers masked: [`masked`] over the HTML its
/// rich text is drawn from, its formatted body or its formatted caption.
fn masked_row(
    row: &TimelineRow,
    body: &str,
    parsed: impl FnOnce(&Arc<str>) -> Option<Slot>,
) -> String {
    masked(row.rich_html(), body, parsed)
}

/// A message's text with its spoilers masked: `body` when `html`, its
/// formatted body, may hold no spoiler; otherwise the parsed text with
/// each spoiler masked, `parsed` giving the parse cache's slot for `html`,
/// or [`SPOILER_PENDING_TEXT`] while it is not parsed or when the
/// sanitizer kept nothing. Never `body` for a message that may hold a
/// spoiler, since `body` holds the spoiler's text in the clear.
fn masked(
    html: Option<&Arc<str>>,
    body: &str,
    parsed: impl FnOnce(&Arc<str>) -> Option<Slot>,
) -> String {
    let Some(html) = html.filter(|h| may_hold_spoiler(h)) else {
        return body.to_owned();
    };
    match parsed(html) {
        Some(Slot::Done(Some(rich))) => masked_text(&rich),
        Some(Slot::Done(None) | Slot::Pending) | None => SPOILER_PENDING_TEXT.to_owned(),
    }
}

impl Workspace {
    /// What timeline panel `p` shows of message `row` as text: what its
    /// label and the snapshot carry, and what it draws until its rich text
    /// is in. A message whose formatted body may hold a spoiler, and whose
    /// spoilers the panel has not revealed, never shows `body`, which
    /// holds the spoiler's text in the clear: once parsed it shows the
    /// parsed text with each spoiler masked, and before that, or when the
    /// sanitizer kept nothing, [`SPOILER_PENDING_TEXT`]. A media message's
    /// formatted caption is read the same way (D136). Every other message
    /// shows `body`. A drawing in a formatted body is the word for it (D932).
    pub(super) fn shown_body(&self, p: u64, row: &TimelineRow, body: &str) -> String {
        let parsed = |html: &Arc<str>| cached(html, reading(&self.tokens));
        let slot = row.rich_html().and_then(parsed);
        // Of a message without formatting, or none that is kept, `body` is all
        // that is drawn.
        let all = row.rich_html().is_none() || matches!(slot, Some(Slot::Done(None)));
        if !self.spoilers_revealed(p, row.key)
            && row.rich_html().is_some_and(|h| may_hold_spoiler(h))
        {
            return match slot {
                Some(Slot::Done(Some(rich))) => masked_line(&rich),
                _ => SPOILER_PENDING_TEXT.to_owned(),
            };
        }
        if all {
            body.to_owned()
        } else {
            body_as_line(body)
        }
    }

    /// Message `row`'s text with its spoilers masked whatever any panel
    /// has revealed, as [`masked`] reads it from this window's parse
    /// cache: what the `>` quote puts in the composer, since a quote
    /// sends what it holds.
    pub(super) fn masked_body(&self, row: &TimelineRow, body: &str) -> String {
        masked_row(row, body, |h| cached(h, reading(&self.tokens)))
    }

    /// What the generic fallback shows of `html`, a representation of an
    /// unknown event's `m.text` that is not `text/plain`, as this
    /// window's parse cache holds it: the text the sanitizer keeps with
    /// each spoiler masked, [`FORMATTED_EMPTY_TEXT`] when it keeps
    /// nothing, and [`FORMATTED_PENDING_TEXT`] until it is parsed. Never
    /// the markup, nor text read from it any other way. With `revealed`
    /// (`timeline::ToggleSpoilers` on the row, in a timeline panel) the
    /// spoilers are the sanitizer's text in the clear. Its links are not
    /// followed, since the fallback never follows a URL from an unknown
    /// event.
    pub(super) fn fallback_formatted(&self, html: &Arc<str>, revealed: bool) -> String {
        formatted_text(cached(html, reading(&self.tokens)), revealed)
    }

    /// Whether panel `p` reveals row `key`'s spoilers.
    pub(super) fn spoilers_revealed(&self, p: u64, key: RowKey) -> bool {
        self.timeline_ui
            .get(&p)
            .is_some_and(|ui| ui.spoilers.contains(&key))
    }

    /// The representation of fallback row `row` of (`account`, `room`)'s
    /// `m.text` that the fallback shows, when the core's choice for the
    /// room is the fallback's `m.text` row and that representation is not
    /// `text/plain`: the one whose spoilers `timeline::ToggleSpoilers`
    /// reveals. A row a module's renderer draws has none, even when its
    /// renderer reports that it could not parse the row and the fallback
    /// stands in, which only drawing the row finds out.
    fn fallback_html(
        &self,
        (account, room): (usize, RoomKey),
        row: &TimelineRow,
        cx: &App,
    ) -> Option<Arc<str>> {
        if !row.content.is_dispatched() {
            return None;
        }
        let model = self.accounts.get(account)?;
        let modules = super::row_actions::modules_or_none(cx);
        let setting = self.features.unsupported_events(
            account,
            room,
            LookupFor::Room,
            &model.acct.to_string(),
            cx,
        );
        let resolutions = self.features.resolutions(account, Some(room));
        let Some(Choice::Fallback(Fallback {
            row: FallbackRow::Text(at),
            ..
        })) = modules.choose(row, resolutions, setting)
        else {
            return None;
        };
        let (plain, html) = row.fallback.as_deref()?.text.get(at)?;
        (!plain).then(|| Arc::clone(html))
    }

    /// Asks for the parse of each representation of fallback row `row`'s
    /// `m.text` that is not `text/plain` and that the cache holds no
    /// answer for, on the background executor, as a message's body is;
    /// row `row` of (`account`, `room`) is measured again once it is in.
    pub(super) fn parse_fallback(
        &self,
        (account, room): (usize, RoomKey),
        row: &TimelineRow,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(fallback) = row.fallback.as_deref() else {
            return;
        };
        let theme = reading(&self.tokens);
        for (_, html) in fallback.text.iter().filter(|(plain, _)| !plain) {
            if cached(html, theme).is_none() {
                let source = RichSource::html(html);
                parse_in_background(source, theme, (account, room, row.key), cx);
            }
        }
    }
}

/// What the generic fallback shows of a formatted representation whose
/// parse cache slot is `slot` ([`Workspace::fallback_formatted`]), its
/// spoilers in the clear when `revealed`.
fn formatted_text(slot: Option<Slot>, revealed: bool) -> String {
    match slot {
        Some(Slot::Done(Some(rich))) if revealed => clear_text(&rich),
        Some(Slot::Done(Some(rich))) => masked_text(&rich),
        Some(Slot::Done(None)) => FORMATTED_EMPTY_TEXT.to_owned(),
        Some(Slot::Pending) | None => FORMATTED_PENDING_TEXT.to_owned(),
    }
}

/// What the generic fallback shows of a formatted representation until its
/// parse is in.
pub(super) const FORMATTED_PENDING_TEXT: &str = "Formatted text";

/// What the generic fallback shows of a formatted representation the
/// sanitizer keeps nothing of.
pub(super) const FORMATTED_EMPTY_TEXT: &str = "Formatted text with nothing to show";

/// What a node open on the walk's stack is.
enum Open {
    /// A block, whether it is a quote or a code block, and whether it is a
    /// `details` or a `summary`.
    Block {
        quote: bool,
        code: bool,
        fold: Option<Folding>,
        /// Whether it is a table whose cells are laid out.
        table: bool,
    },
    /// A cell of such a table, with the styles in force before it.
    Cell(Inline),
    /// An ordered or bullet list, with its next number.
    List(Option<u64>),
    /// An inline with the styles in force before it.
    Inline(Inline),
    /// A link: the styles before it, the link's start in the current
    /// block's text, and its place in [`Prepared::links`].
    Link(Inline, usize, usize),
}

/// What a block open on the walk does to the blocks inside it (D139).
#[derive(Clone, Copy)]
enum Folding {
    /// A `details`, which the walk's stack of them holds too.
    Details,
    /// A `summary`.
    Summary,
}

/// Turns the sanitizer's tokens into blocks. Branches only on what the core
/// decided: every kind it kept is drawn.
///
/// With `plain`, the tokens are of plain text, whose white space is all
/// drawn as it came (D266). Its code is highlighted until `until`, if that is
/// given.
fn prepare_tokens(
    input: &[HtmlToken],
    rich: &[RichToken],
    shortened: bool,
    plain: bool,
    until: Option<Instant>,
) -> Prepared {
    let mut blocks = Vec::new();
    let mut links = Vec::new();
    let mut stack: Vec<Open> = Vec::new();
    let mut inline = Inline::default();
    let mut quote = 0_usize;
    let mut code = false;
    let mut current = Block::new(BlockKind::Text, 0);
    // Whether the next text is the first of a link to a user, and the link.
    let mut names_user: Option<&str> = None;
    // Whether the next text is the first of a Matrix link.
    let mut opens_pill = false;
    // The marker of a list item, put before the item's first text.
    let mut marker: Option<String> = None;
    // The `details` open on the walk, with the number of blocks drawn
    // before each, those whose `summary` is open, and how many there
    // have been (D139).
    let mut details: Vec<(usize, usize)> = Vec::new();
    let mut summaries: Vec<usize> = Vec::new();
    let mut folds = 0_usize;
    // The table open on the walk, as its last cell, and how many there have
    // been. A table inside a cell is text of that cell.
    let mut table: Option<TableCell> = None;
    let mut tables = 0_usize;

    let indent = |stack: &[Open], quote: usize| {
        quote + stack.iter().filter(|o| matches!(o, Open::List(_))).count()
    };
    let finish = |current: &mut Block,
                  blocks: &mut Vec<Block>,
                  kind: BlockKind,
                  indent: usize,
                  fold: Fold| {
        let mut done = std::mem::replace(current, Block::new(kind, indent));
        // The cell a block is in lasts until the walk leaves it.
        current.cell = done.cell;
        current.within.clone_from(&done.within);
        done.fold = fold;
        if !plain {
            done.trim_end();
        }
        if done.kind == BlockKind::Rule {
            blocks.push(done);
        } else if !done.text.trim().is_empty() {
            if done.kind == BlockKind::Text && done.all_small() {
                done.kind = BlockKind::Small;
            }
            if done.kind == BlockKind::Code
                && let Some(language) = &done.language
            {
                let before = blocks.iter().filter(|b| b.drawing.is_some()).count();
                let counted = u32::try_from(before).unwrap_or(u32::MAX);
                if kyubi_core::decoding::code_block::draws_block(
                    language,
                    done.text.as_bytes(),
                    counted,
                    // An event has 64 KiB at most, which is less than any
                    // limit there can be.
                    &MediaLimits::defaults(),
                ) {
                    done.drawing = Some(CodeDrawing::new(before, &done.text));
                }
                done.syntax = syntax::highlight(language, &done.text, until);
            }
            blocks.push(done);
        }
    };
    // Text is pushed as HTML lays it out (D136): outside code, a space that
    // would open a line, or follow a space, is not drawn.
    let push_text =
        |current: &mut Block, marker: &mut Option<String>, text: &str, inline: Inline| {
            let keep = plain || inline.code || current.kind == BlockKind::Code;
            let opens_line =
                marker.is_some() || current.text.is_empty() || current.text.ends_with([' ', '\n']);
            let text = if !keep && opens_line {
                text.trim_start_matches(' ')
            } else {
                text
            };
            if text.is_empty() {
                return;
            }
            if let Some(m) = marker.take() {
                current.item = current.text.is_empty();
                current.text.push_str(&m);
            }
            let start = current.text.len();
            current.text.push_str(text);
            current.styles.push((start..current.text.len(), inline));
            if inline.spoiler && current.text.len() > start {
                // A stretch that runs on from the last one joins it.
                match current.spoilers.last_mut() {
                    Some(last) if last.end == start => last.end = current.text.len(),
                    _ => current.spoilers.push(start..current.text.len()),
                }
            }
        };

    // The containers a copy of a block names.
    let mut within = formatted::Within::default();

    for token in rich {
        if let Some(path) = within.step(Some(token)) {
            current.within = path.to_vec();
        }
        match token {
            RichToken::Open { kind, .. } => {
                let block_kind = match kind {
                    Kind::Heading(level) => Some(BlockKind::Heading(*level)),
                    Kind::CodeBlock => Some(BlockKind::Code),
                    Kind::Quote => Some(BlockKind::Quote),
                    Kind::Paragraph
                    | Kind::Item
                    | Kind::Table
                    | Kind::Row
                    | Kind::Caption
                    | Kind::Details
                    | Kind::Summary
                    | Kind::BulletList
                    | Kind::OrderedList { .. } => Some(BlockKind::Text),
                    _ => None,
                };
                if let Some(block_kind) = block_kind {
                    match kind {
                        Kind::Quote => quote += 1,
                        Kind::CodeBlock => code = true,
                        _ => {}
                    }
                    let outside = current.cell.map_or(0, |cell| cell.quote);
                    let block_kind = if quote > outside && block_kind == BlockKind::Text {
                        BlockKind::Quote
                    } else if code {
                        BlockKind::Code
                    } else {
                        block_kind
                    };
                    let list = match kind {
                        Kind::BulletList => Some(Open::List(None)),
                        Kind::OrderedList { start } => Some(Open::List(Some(start.unwrap_or(1)))),
                        _ => None,
                    };
                    if matches!(kind, Kind::Item) {
                        marker = Some(
                            match stack.iter_mut().rev().find_map(|o| match o {
                                Open::List(next) => Some(next),
                                _ => None,
                            }) {
                                Some(Some(n)) => {
                                    let m = format!("{n}. ");
                                    *n = n.saturating_add(1);
                                    m
                                }
                                _ => "\u{2022} ".to_owned(),
                            },
                        );
                    }
                    let level = indent(&stack, quote);
                    let fold = Fold::at(&details, &summaries);
                    finish(&mut current, &mut blocks, block_kind, level, fold);
                    let folding = match kind {
                        Kind::Details => {
                            details.push((folds, blocks.len()));
                            folds += 1;
                            Some(Folding::Details)
                        }
                        // A summary is its innermost details' own.
                        Kind::Summary => {
                            summaries.extend(details.last().map(|(d, _)| *d));
                            Some(Folding::Summary)
                        }
                        _ => None,
                    };
                    let opens_table = matches!(kind, Kind::Table) && table.is_none();
                    if opens_table {
                        tables += 1;
                        table = Some(TableCell {
                            table: tables,
                            row: 0,
                            column: 0,
                            header: false,
                            indent: level,
                            quote,
                        });
                    }
                    if let (Kind::Row, None, Some(table)) = (kind, current.cell, &mut table) {
                        table.row = table.row.saturating_add(1);
                        table.column = 0;
                    }
                    stack.push(list.unwrap_or(Open::Block {
                        quote: matches!(kind, Kind::Quote),
                        code: matches!(kind, Kind::CodeBlock),
                        fold: folding,
                        table: opens_table,
                    }));
                    continue;
                }
                if let Kind::Cell { header } = kind {
                    if let (None, Some(table)) = (current.cell, &mut table)
                        && (1..=MOST_ROWS).contains(&table.row)
                    {
                        let level = indent(&stack, quote);
                        let fold = Fold::at(&details, &summaries);
                        finish(&mut current, &mut blocks, BlockKind::Text, level, fold);
                        current.cell = Some(TableCell {
                            header: *header,
                            ..*table
                        });
                        table.column = (table.column + 1).min(MOST_COLUMNS - 1);
                        stack.push(Open::Cell(inline));
                        continue;
                    }
                    if !current.text.is_empty() {
                        current.text.push_str(CELL_BREAK);
                    }
                    stack.push(Open::Inline(inline));
                    continue;
                }
                let before = inline;
                match kind {
                    Kind::Bold => inline.bold = true,
                    Kind::Italic => inline.italic = true,
                    Kind::Underline => inline.underline = true,
                    Kind::Strike => inline.strike = true,
                    Kind::Code { language } => {
                        inline.code = true;
                        if code && current.language.is_none() {
                            current.language.clone_from(language);
                        }
                    }
                    Kind::Superscript | Kind::Subscript => inline.small = true,
                    Kind::Link { .. } | Kind::AppLink { .. } => inline.link = true,
                    Kind::Colour { colour } => inline.colour = Some(*colour),
                    Kind::Spoiler { .. } => inline.spoiler = true,
                    _ => {}
                }
                let href = match kind {
                    Kind::MatrixLink { href } => {
                        inline.mention = true;
                        opens_pill = true;
                        names_user = user_of(href).is_some().then_some(href.as_str());
                        Some(href)
                    }
                    Kind::Link { href } | Kind::AppLink { href } => Some(href),
                    _ => None,
                };
                if let Some(href) = href {
                    links.push(href.clone());
                    let start = current.text.len() + marker.as_ref().map_or(0, String::len);
                    stack.push(Open::Link(before, start, links.len() - 1));
                } else {
                    stack.push(Open::Inline(before));
                }
            }
            RichToken::Close => match stack.pop() {
                Some(Open::Inline(before)) => inline = before,
                Some(Open::Cell(before)) => {
                    inline = before;
                    let level = indent(&stack, quote);
                    let fold = Fold::at(&details, &summaries);
                    let kind = if quote > 0 {
                        BlockKind::Quote
                    } else {
                        BlockKind::Text
                    };
                    finish(&mut current, &mut blocks, kind, level, fold);
                    current.cell = None;
                }
                Some(Open::Link(before, start, place)) => {
                    let pill = inline.mention && !opens_pill;
                    if pill {
                        push_text(&mut current, &mut marker, PILL_PAD, inline);
                    }
                    inline = before;
                    names_user = None;
                    opens_pill = false;
                    let end = current.text.len();
                    if end > start {
                        if pill {
                            current.pills.push(start..end);
                        }
                        current.links.push((start..end, place));
                    }
                }
                Some(closed @ (Open::Block { .. } | Open::List(_))) => {
                    let mut folding = None;
                    if let Open::Block {
                        quote: q,
                        code: c,
                        fold,
                        table: closes_table,
                    } = closed
                    {
                        if closes_table {
                            table = None;
                        }
                        quote -= usize::from(q);
                        code &= !c;
                        folding = fold;
                    }
                    let level = indent(&stack, quote);
                    let outside = current.cell.map_or(0, |cell| cell.quote);
                    let kind = if quote > outside {
                        BlockKind::Quote
                    } else if code {
                        BlockKind::Code
                    } else {
                        BlockKind::Text
                    };
                    let fold = Fold::at(&details, &summaries);
                    finish(&mut current, &mut blocks, kind, level, fold);
                    match folding {
                        Some(Folding::Summary) => {
                            summaries.pop();
                        }
                        Some(Folding::Details) => {
                            close_details(&mut blocks, &mut details, &summaries, level);
                        }
                        None => {}
                    }
                }
                None => {}
            },
            RichToken::Text { source, len } => {
                let text = match input.get(*source) {
                    Some(HtmlToken::Text(text)) => text.get(..*len).unwrap_or(""),
                    _ => "",
                };
                if opens_pill && !text.is_empty() {
                    opens_pill = false;
                    push_text(&mut current, &mut marker, PILL_PAD, inline);
                }
                // Clients write a mention as the display name, with or
                // without the sign. An address found in the text reads as
                // it was typed (D266).
                if let Some(href) = names_user
                    && !text.trim().is_empty()
                {
                    names_user = None;
                    if !text.trim_start().starts_with('@') && text != href {
                        push_text(&mut current, &mut marker, "@", inline);
                    }
                }
                push_text(&mut current, &mut marker, text, inline);
            }
            RichToken::Break { .. } => current.text.push('\n'),
            RichToken::Rule { .. } => {
                let level = indent(&stack, quote);
                let fold = Fold::at(&details, &summaries);
                finish(
                    &mut current,
                    &mut blocks,
                    BlockKind::Rule,
                    level,
                    fold.clone(),
                );
                finish(&mut current, &mut blocks, BlockKind::Text, level, fold);
            }
            RichToken::Image { source, src, alt } => {
                let emoji = match input.get(*source) {
                    Some(HtmlToken::Open { attrs, .. }) => emoji_text(attrs),
                    _ => None,
                };
                let shown = match (&emoji, alt) {
                    (Some(_), _) => PLACE.to_owned(),
                    (None, Some(alt)) => format!("[image: {alt}]"),
                    (None, None) => "[image]".to_owned(),
                };
                if opens_pill {
                    opens_pill = false;
                    push_text(&mut current, &mut marker, PILL_PAD, inline);
                }
                push_text(&mut current, &mut marker, &shown, inline);
                if let Some(name) = emoji {
                    let end = current.text.len();
                    current.pictures.push(InlinePicture {
                        range: end - PLACE.len()..end,
                        uri: Arc::from(src.as_str()),
                        name: Arc::from(name),
                    });
                }
            }
        }
    }
    if let Some(path) = within.step(None) {
        current.within = path.to_vec();
    }
    let level = indent(&stack, quote);
    finish(
        &mut current,
        &mut blocks,
        BlockKind::Text,
        level,
        Fold::at(&details, &summaries),
    );
    // A body cut short may leave `details` open.
    while !details.is_empty() {
        close_details(&mut blocks, &mut details, &summaries, level);
    }
    Prepared {
        blocks,
        links,
        shortened,
        details: folds,
        labelled: None,
    }
}

/// Ends the innermost `details` of the walk: one that drew no summary gets
/// [`DETAILS_LABEL`] where it began, as a browser shows it (D139).
fn close_details(
    blocks: &mut Vec<Block>,
    details: &mut Vec<(usize, usize)>,
    summaries: &[usize],
    indent: usize,
) {
    let Some((d, start)) = details.pop() else {
        return;
    };
    let start = start.min(blocks.len());
    let summarised = blocks
        .get(start..)
        .unwrap_or_default()
        .iter()
        .any(|b| b.fold.summary == Some(d));
    if !summarised {
        let mut label = Block::new(BlockKind::Text, indent);
        label.text.push_str(DETAILS_LABEL);
        label.fold = Fold {
            summary: Some(d),
            ..Fold::at(details, summaries)
        };
        blocks.insert(start, label);
    }
}

/// The left margin of a block `indent` steps in.
fn steps(indent: usize) -> Rems {
    scaled(16.0 * f32::from(u16::try_from(indent).unwrap_or(u16::MAX)))
}

/// The blocks of `rich` under one another, its tables as grids, but for
/// those in a `details` that is not `open`. `line` draws the block at a place
/// that is no rule, its left margin given.
fn draw_blocks(
    rich: &Prepared,
    revealed: bool,
    t: &Tokens,
    open: &dyn Fn(usize) -> bool,
    mut line: impl FnMut(usize, &Block, Rems) -> AnyElement,
) -> gpui::Div {
    let mut column = div().flex().flex_col().gap(scaled(4.)).min_w_0();
    // The cells of the table being drawn, which goes into the column once a
    // block outside it follows.
    let mut cells: Vec<(TableCell, AnyElement)> = Vec::new();
    for (at, block) in rich.drawn(revealed).iter().enumerate() {
        if !block.fold.inside.iter().all(|d| open(*d)) {
            continue;
        }
        if let Some((last, _)) = cells.last()
            && block.cell.map(|cell| cell.table) != Some(last.table)
        {
            column = column.child(draw_table(std::mem::take(&mut cells), t));
        }
        // A cell's text is indented within its cell.
        let left = steps(block.indent - block.cell.map_or(0, |c| c.indent.min(block.indent)));
        let drawn = if block.kind == BlockKind::Rule {
            let rule = div().my_1().ml(left).h(px(1.)).bg(t.divider);
            rule.into_any_element()
        } else {
            line(at, block, left)
        };
        match block.cell {
            Some(cell) => cells.push((cell, drawn)),
            None => column = column.child(drawn),
        }
    }
    if !cells.is_empty() {
        column = column.child(draw_table(cells, t));
    }
    column
}

/// A table of `cells`, given in reading order, each with a block of its
/// text: a grid whose columns are as wide as their longest text, and share
/// what width there is where that is not enough.
fn draw_table(cells: Vec<(TableCell, AnyElement)>, t: &Tokens) -> AnyElement {
    let (indent, quote) = cells
        .first()
        .map_or((0, 0), |(cell, _)| (cell.indent, cell.quote));
    let columns = cells.iter().map(|(cell, _)| cell.column + 1).max();
    // Lines that a selected message's colour still shows.
    let lines = t.border.opacity(0.5);
    let mut grid = div()
        .grid()
        .grid_cols_max_content(columns.unwrap_or(1))
        .min_w_0()
        .rounded(crate::theme::RADIUS_CONTROL)
        .border(OUTLINE)
        .border_color(lines)
        .overflow_hidden();
    // The grid's lines: each row's, with a rule's between two rows.
    let mut line = 0_i16;
    let mut row = 0;
    let mut cells = cells.into_iter().peekable();
    while let Some((cell, text)) = cells.next() {
        if cell.row != row {
            if line > 0 {
                line += 1;
                grid = grid.child(div().col_span_full().row_start(line).h(px(1.)).bg(lines));
            }
            row = cell.row;
            line += 1;
        }
        let mut drawn = div()
            .col_start(i16::try_from(cell.column + 1).unwrap_or(1))
            .row_start(line)
            .min_w_0()
            .px(scaled(8.))
            .py(spaced(3.))
            .flex()
            .flex_col()
            .gap(scaled(4.))
            .when(cell.header, |d| d.font_weight(FontWeight::BOLD))
            .child(text);
        while let Some((_, more)) = cells.next_if(|(next, _)| *next == cell) {
            drawn = drawn.child(more);
        }
        grid = grid.child(drawn);
    }
    div()
        .ml(steps(indent))
        .flex()
        .min_w_0()
        .when(quote > 0, |d| {
            d.pl(scaled(9.))
                .border_l_2()
                .border_color(t.border)
                .text_color(t.text_muted)
        })
        .child(grid)
        .into_any_element()
}

/// The user ID a Matrix link names, if it names a user.
fn user_of(href: &str) -> Option<String> {
    let uri = MatrixUri::parse_link(href)?;
    match uri.kind() {
        UriKind::User => std::str::from_utf8(uri.id()).ok().map(ToOwned::to_owned),
        UriKind::RoomAlias | UriKind::RoomId => None,
    }
}

/// What a link to something in Kyubi opens, as its tooltip says it (D710):
/// the setting by its section and title here, never by the sender's words.
pub(super) fn in_kyubi(href: &str, cx: &App) -> Option<String> {
    let named = match app_link::parse(href)? {
        AppLink::Setting { key } => cx
            .try_global::<SettingsGlobal>()
            .and_then(|settings| settings_editor::called(&settings.0, key.as_str())),
        AppLink::Unknown => None,
    };
    Some(named.map_or_else(
        || "This version of Kyubi does not know what this link opens".to_owned(),
        |(section, title)| format!("Open the setting \u{201c}{title}\u{201d} ({section})"),
    ))
}

/// What the tooltip of a link to `href` says without asking its account:
/// whom or what it names, or its address.
pub(super) fn said_of(href: &str, cx: &App) -> String {
    user_of(href)
        .or_else(|| in_kyubi(href, cx))
        .unwrap_or_else(|| href.to_owned())
}

/// The tooltip of a stretch of text.
pub(super) type TipOf = Box<dyn Fn(&mut Window, &mut App) -> gpui::AnyView>;

/// What is done as soon as the pointer comes over such a stretch.
type Under = Box<dyn Fn(&mut App)>;

/// A stretch of a text that has a tooltip.
pub(super) struct Tipped {
    range: Range<usize>,
    tip: TipOf,
    under: Option<Under>,
    /// The line drawn under it while the pointer is on it.
    line: Option<Hsla>,
}

impl Tipped {
    pub(super) const fn new(range: Range<usize>, tip: TipOf) -> Self {
        Self {
            range,
            tip,
            under: None,
            line: None,
        }
    }

    /// Does `under` as soon as the pointer comes over it, before the tooltip
    /// does.
    pub(super) fn at_once(self, under: impl Fn(&mut App) + 'static) -> Self {
        Self {
            under: Some(Box::new(under)),
            ..self
        }
    }

    /// Draws a line in `colour` under it while the pointer is on it.
    pub(super) const fn underlined(mut self, colour: Hsla) -> Self {
        self.line = Some(colour);
        self
    }
}

/// An invisible element that puts each of `tips` over its stretch of a drawn
/// `text`, on every line the stretch is on. A tooltip of the text's own
/// (`InteractiveText::tooltip`) stays as the pointer moves on along the
/// line, and then names something else than what is under it (B711). It
/// comes after the text, whose `layout` is placed by then. `name` tells it
/// from those of other texts.
pub(super) fn tips_over(
    name: String,
    layout: TextLayout,
    text: SharedString,
    tips: Vec<Tipped>,
) -> impl IntoElement + use<> {
    canvas(
        move |_, window, cx| {
            let mut spots: Vec<AnyElement> = Vec::new();
            for (n, tipped) in tips.into_iter().enumerate() {
                let Tipped {
                    range,
                    tip,
                    under,
                    line: underline,
                } = tipped;
                let (tip, under) = (Rc::new(tip), under.map(Rc::new));
                for (line, place) in pill_pieces(&layout, &text, &range).into_iter().enumerate() {
                    let id = format!("{name}-{n}-{line}");
                    let tip = Rc::clone(&tip);
                    let under = under.clone();
                    let mut spot = div()
                        .id(SharedString::from(id.clone()))
                        .debug_selector(|| id)
                        .w(place.size.width)
                        .h(place.size.height)
                        .when_some(underline, |d, colour| {
                            d.hover(|d| d.border_b(MARK).border_color(colour))
                        })
                        .when_some(under, |d, under| {
                            d.on_hover(move |inside, _, cx| {
                                if *inside {
                                    under(cx);
                                }
                            })
                        })
                        .tooltip(move |window, cx| tip(window, cx))
                        .into_any_element();
                    let space = gpui::size(
                        gpui::AvailableSpace::Definite(place.size.width),
                        gpui::AvailableSpace::Definite(place.size.height),
                    );
                    spot.prepaint_as_root(place.origin, space, window, cx);
                    spots.push(spot);
                }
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

/// Where the pill of the stretch `range` of `text` is drawn, once its
/// `layout` is placed: one piece for each line it is on.
pub(super) fn pill_pieces(
    layout: &TextLayout,
    text: &str,
    range: &Range<usize>,
) -> Vec<Bounds<Pixels>> {
    let (Some(mut from), Some(stretch)) = (
        layout.position_for_index(range.start),
        text.get(range.clone()),
    ) else {
        return Vec::new();
    };
    let mut to = from;
    let mut pieces = Vec::new();
    for (at, c) in stretch.char_indices() {
        let Some(end) = layout.position_for_index(range.start + at + c.len_utf8()) else {
            break;
        };
        // The index a line wraps at has its place at the end of that line,
        // and the one after it on the next.
        if end.y > to.y {
            pieces.push((from, to));
            from = point(layout.bounds().left(), end.y);
        }
        to = end;
    }
    pieces.push((from, to));
    let height = layout.line_height();
    pieces
        .into_iter()
        .filter(|(from, to)| to.x > from.x)
        .map(|(from, to)| {
            Bounds::from_corners(
                point(from.x, from.y + px(1.)),
                point(to.x, to.y + height - px(1.)),
            )
        })
        .collect()
}

/// One part of a message's text that a click acts on, as hint mode presses
/// it (D122): its `accessibility_id`, its range in the block's text and
/// what a click on it dispatches.
pub(super) type RichPress = (String, Range<usize>, Box<dyn gpui::Action>);

/// What a press on the link at a place dispatches; see [`Presses`].
pub(super) type OpensLink = Rc<dyn Fn(usize, bool) -> Box<dyn gpui::Action>>;

/// What a press on a part of a drawn block does.
#[derive(Clone)]
struct Presses {
    /// What opens the link at a place among the text's, asking for a browser
    /// in any case with `true`.
    link: OpensLink,
    /// What reveals its spoilers.
    spoiler: Rc<dyn Fn() -> Box<dyn gpui::Action>>,
}

/// Where a block is drawn.
struct Spot<'a> {
    /// The panel and the row, and the block's place among the row's.
    place: (u64, RowKey, usize),
    /// Its place in reading order among all that can be selected with it.
    order: u64,
    /// What names it in the window's element IDs, beside its place.
    name: &'a str,
    /// What the IDs of the parts that take a press begin with.
    id: &'a str,
    revealed: bool,
    picked: &'a Picked,
    presses: &'a Presses,
    /// The account it is seen through, where that is known.
    account: Option<usize>,
    /// How an action's sender is drawn (D266).
    actor: HighlightStyle,
    /// What is shown for the custom emoji of an address (D510).
    emoji: &'a dyn Fn(&str) -> Option<Shown>,
    /// The window, which asks what a link names (D713).
    workspace: &'a WeakEntity<Workspace>,
    /// The account, the room its links stand in, and how the message came
    /// (D713).
    links_in: Option<(usize, RoomKey, LinkCame)>,
}

/// The parts of `block` at `spot` that a click acts on, in the order its
/// click handler takes them: each masked spoiler, which a click reveals,
/// then each link and mention a spoiler does not still hide, which a click
/// opens. None names a Matrix identifier.
fn rich_pressables(
    spot: &Spot<'_>,
    block: &Block,
    masked: &dyn Fn(&Range<usize>) -> bool,
) -> Vec<RichPress> {
    let (id, at) = (spot.id, spot.place.2);
    let mut parts: Vec<RichPress> = Vec::new();
    if !spot.revealed {
        for (n, range) in block.spoilers.iter().enumerate() {
            parts.push((
                format!("{id}.spoiler.{at}.{n}"),
                range.clone(),
                (spot.presses.spoiler)(),
            ));
        }
    }
    for (range, place) in block.links.iter().filter(|(r, _)| !masked(r)) {
        parts.push((
            format!("{id}.link.{place}"),
            range.clone(),
            (spot.presses.link)(*place, false),
        ));
    }
    parts
}

/// An invisible element that records, during prepaint, each link, mention
/// and masked spoiler of a block's text as a pressable element at the
/// first piece of its text the layout places, which a click on it acts on
/// as the text's own click handler does. It comes after the text, whose
/// layout is placed by then.
pub(super) fn rich_targets(
    layout: TextLayout,
    text: String,
    parts: Vec<RichPress>,
) -> impl IntoElement {
    canvas(
        move |_, window, cx| {
            for (id, range, action) in parts {
                let Some(first) = pill_pieces(&layout, &text, &range).into_iter().next() else {
                    continue;
                };
                let press: crate::a11y::Press = Rc::new(move |_, window, cx| {
                    // The click is the part's, and not the row's too.
                    cx.stop_propagation();
                    window.dispatch_action(action.boxed_clone(), cx);
                });
                crate::a11y::Pressables::record(
                    window,
                    cx,
                    crate::a11y::Pressed {
                        id: id.into(),
                        bounds: first,
                        press,
                        split: None,
                    },
                );
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
}

/// An invisible element over a placed text, its `layout`, that calls
/// `press` with the place in `ranges` of the stretch that is clicked: the
/// left button goes down and up on it, in any part of it. GPUI's own
/// `InteractiveText::on_click` listens for the release from the frame after
/// the press on, so it loses a click whose two events come together, as a
/// touchpad's tap may send them (B215). It comes after the text, whose
/// layout is placed by then.
pub(super) fn text_clicks(
    id: SharedString,
    layout: TextLayout,
    ranges: Vec<Range<usize>>,
    press: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let placed = layout.clone();
    canvas(
        move |_, window, cx| {
            // The stretch the button went down on, from frame to frame.
            let down = window.use_keyed_state(id, cx, |_, _| Rc::new(Cell::new(None)));
            let down: Rc<Cell<Option<usize>>> = Rc::clone(down.read(cx));
            let hitbox = window.insert_hitbox(placed.bounds(), gpui::HitboxBehavior::Normal);
            (down, hitbox)
        },
        move |_, (down, hitbox), window, _| {
            let at = move |position| {
                let ix = layout.index_for_position(position).ok()?;
                ranges.iter().position(|r| r.contains(&ix))
            };
            if at(window.mouse_position()).is_some() {
                window.set_cursor_style(gpui::CursorStyle::PointingHand, &hitbox);
            }
            let at = Rc::new(at);
            window.on_mouse_event({
                let (down, hitbox, at) = (Rc::clone(&down), hitbox.clone(), Rc::clone(&at));
                move |event: &MouseDownEvent, phase, window, _| {
                    if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                        down.set(
                            hitbox
                                .is_hovered(window)
                                .then(|| at(event.position))
                                .flatten(),
                        );
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble
                    && event.button == MouseButton::Left
                    && let Some(pressed) = down.take()
                    && hitbox.is_hovered(window)
                    && at(event.position) == Some(pressed)
                {
                    press(pressed, window, cx);
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

/// The parsed and sanitized rich text of one HTML body for one
/// theme, or `None` when the sanitizer keeps nothing.
pub(super) fn prepare(html: &str, theme: Theme) -> Option<Prepared> {
    prepare_input(crate::html::tokens(html), false, theme)
}

/// [`prepare`] for a message that is plain text and no HTML (D266).
fn prepare_plain(text: &str, theme: Theme) -> Option<Prepared> {
    prepare_input(vec![HtmlToken::Text(text.to_owned())], true, theme)
}

/// `input` with each link in it that somebody typed as text (D266, D269)
/// made one, as if its sender had marked it up: the sanitizer then decides
/// about it as about any other link.
fn with_typed_links(input: Vec<HtmlToken>) -> Vec<HtmlToken> {
    let looked = looked_through(&input);
    let mut out = Vec::with_capacity(input.len());
    for (token, looked) in input.into_iter().zip(looked) {
        match token {
            HtmlToken::Text(text) if looked => push_with_links(&mut out, text),
            token => out.push(token),
        }
    }
    out
}

/// Appends `text` to `out`, each link typed in it as one.
fn push_with_links(out: &mut Vec<HtmlToken>, text: String) {
    let found = typed_links(&text);
    if found.is_empty() {
        out.push(HtmlToken::Text(text));
        return;
    }
    let push = |out: &mut Vec<HtmlToken>, part: Range<usize>| {
        if let Some(part) = text.get(part).filter(|part| !part.is_empty()) {
            out.push(HtmlToken::Text(part.to_owned()));
        }
    };
    let mut at = 0;
    for link in found {
        push(out, at..link.range.start);
        at = link.range.end;
        out.push(HtmlToken::Open {
            tag: "a".to_owned(),
            attrs: vec![HtmlAttr {
                name: "href".to_owned(),
                value: link.href,
            }],
        });
        push(out, link.range);
        out.push(HtmlToken::Close);
    }
    push(out, at..text.len());
}

/// The sanitized rich text of `input`, which is of plain text where `plain`
/// says so.
fn prepare_input(input: Vec<HtmlToken>, plain: bool, theme: Theme) -> Option<Prepared> {
    prepare_within(input, plain, theme, Limits::standard(), None)
}

/// [`prepare_input`] within `limits`, its code highlighted until `until`.
fn prepare_within(
    input: Vec<HtmlToken>,
    plain: bool,
    theme: Theme,
    limits: Limits,
    until: Option<Instant>,
) -> Option<Prepared> {
    let input = with_typed_links(input);
    let rich = sanitize(&input, limits, theme);
    if rich.is_empty() {
        return None;
    }
    let mut prepared = prepare_tokens(&input, rich.tokens(), rich.shortened(), plain, until);
    if theme.high_contrast && prepared.has_spoilers() {
        prepared.labelled = Some(prepared.blocks.iter().map(Block::labelled).collect());
    }
    Some(prepared)
}

/// Whether the message body `html` may hold a block that is drawn: it has the
/// tag of one, so that no other message is read for its drawings.
fn may_be_drawn(html: &str) -> bool {
    let mut tags = html.as_bytes().windows(4);
    tags.any(|tag| tag.eq_ignore_ascii_case(b"<pre"))
}

/// Where a body stands in the cache.
#[derive(Clone)]
enum Slot {
    /// Being parsed on the background executor.
    Pending,
    /// Parsed: the rich text, or none when the sanitizer kept nothing.
    Done(Option<Arc<Prepared>>),
}

/// A cache entry: the HTML it was made from, which keeps the key's address
/// in use, and where its body stands.
type Cached = (Arc<str>, Slot);

/// A cache key: the address of a row's HTML, the theme's background and
/// whether it is a high-contrast theme.
type CacheKey = (usize, [u8; 3], bool);

thread_local! {
    /// Prepared bodies, by the address of the row's HTML, so a frame does
    /// not parse every drawn row again. GPUI draws on one thread, and the
    /// background parses report to it.
    static PREPARED: RefCell<HashMap<CacheKey, Cached>> =
        RefCell::new(HashMap::new());
}

fn cache_key(html: &Arc<str>, theme: Theme) -> CacheKey {
    let Rgb { red, green, blue } = theme.background;
    (
        Arc::as_ptr(html).cast::<u8>() as usize,
        [red, green, blue],
        theme.high_contrast,
    )
}

/// Where `html`'s body stands, if it was asked for.
fn cached(html: &Arc<str>, theme: Theme) -> Option<Slot> {
    let key = cache_key(html, theme);
    PREPARED.with_borrow(|cache| cache.get(&key).map(|(_, slot)| slot.clone()))
}

/// Empties this thread's parse cache, for a view test that reads whether a
/// body is parsed yet: GPUI's test dispatcher runs a test body again on the
/// same thread (`ITERATIONS`), and the cache outlives each run.
#[cfg(test)]
pub(super) fn forget_prepared() {
    PREPARED.with_borrow_mut(HashMap::clear);
}

/// Puts `slot` in the cache for `html`. Bodies whose rows are gone leave it
/// at the next frame ([`forget_gone`]); a body being parsed is held by its
/// task too.
fn store(html: &Arc<str>, theme: Theme, slot: Slot) {
    let key = cache_key(html, theme);
    PREPARED.with_borrow_mut(|cache| {
        cache.insert(key, (Arc::clone(html), slot));
    });
}

/// Drops from the cache every body whose row is gone: nothing but the
/// cache holds its HTML. Run once a frame, so what the key pool opened
/// stays in no cache once the pool is turned off or the account that
/// opened it is locked or removed (D46).
pub(super) fn forget_gone() {
    PREPARED.with_borrow_mut(|cache| cache.retain(|_, (held, _)| Arc::strong_count(held) > 1));
}

/// The prepared body of `source` for an action on its row, parsed on the
/// spot when the cache has no answer yet: a row never drawn, or one whose
/// background parse has not reported. That parse's answer, when it comes,
/// is the same.
fn prepared_now(source: &RichSource, theme: Theme) -> Option<Arc<Prepared>> {
    if let Some(Slot::Done(done)) = cached(&source.text, theme) {
        return done;
    }
    let done = source.prepare(theme).map(Arc::new);
    store(&source.text, theme, Slot::Done(done.clone()));
    done
}

/// Parses `source` for `theme` on the theme executor and
/// puts the answer in the cache, then has the workspace measure the row
/// (`account`, `room`, `key`) again. The body is marked as being parsed
/// first, so a frame drawn meanwhile asks for it no second time.
fn parse_in_background(
    source: RichSource,
    theme: Theme,
    (account, room, key): (usize, RoomKey, RowKey),
    cx: &mut Context<'_, Workspace>,
) {
    parse_then(source, theme, cx, move |ws| {
        ws.rich_text_ready(account, room, key);
    });
}

/// [`parse_in_background`] for any text, with what the workspace does once
/// the answer is in.
fn parse_then(
    source: RichSource,
    theme: Theme,
    cx: &mut Context<'_, Workspace>,
    then: impl FnOnce(&mut Workspace) + 'static,
) {
    store(&source.text, theme, Slot::Pending);
    let task = cx.background_spawn({
        let source = source.clone();
        async move { source.prepare(theme).map(Arc::new) }
    });
    cx.spawn(async move |this, cx| {
        let done = task.await;
        store(&source.text, theme, Slot::Done(done));
        let _drawn = this.update(cx, |ws, cx| {
            then(ws);
            cx.notify();
        });
    })
    .detach();
}

/// The theme as the sanitizer reads it.
fn reading(t: &Tokens) -> Theme {
    Theme {
        background: crate::theme::to_rgb(t.surface),
        high_contrast: t.high_contrast,
    }
}

/// The colour a kept `Rgb` is drawn in.
fn hsla(colour: Rgb) -> Hsla {
    Rgba {
        r: f32::from(colour.red) / 255.0,
        g: f32::from(colour.green) / 255.0,
        b: f32::from(colour.blue) / 255.0,
        a: 1.0,
    }
    .into()
}

/// The style of a stretch of highlighted code or JSON (D136), from the
/// theme's tokens.
pub(super) fn syntax_style(class: Syntax, t: &Tokens) -> HighlightStyle {
    let color = match class {
        Syntax::Keyword => t.accent,
        Syntax::String => t.success,
        Syntax::Constant => t.warning,
        Syntax::Comment | Syntax::Punctuation => t.text_muted,
        Syntax::Name => t.link,
    };
    HighlightStyle {
        color: Some(color),
        font_style: (class == Syntax::Comment).then_some(FontStyle::Italic),
        ..HighlightStyle::default()
    }
}

/// `styles`, the message's own styles of a block's stretches in order, each
/// cut where the block's highlighting changes and laid over it: what the
/// message says of a stretch (a link's colour, a spoiler's mask) wins over
/// what the highlighter says. GPUI's own `combine_highlights` blends its
/// styles in no fixed order, which could let a code colour show through a
/// spoiler's mask.
fn under_syntax(
    styles: impl Iterator<Item = (Range<usize>, HighlightStyle)>,
    syntax: &[(Range<usize>, Syntax)],
    t: &Tokens,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let over = |base: HighlightStyle, top: HighlightStyle| HighlightStyle {
        color: top.color.or(base.color),
        font_weight: top.font_weight.or(base.font_weight),
        font_style: top.font_style.or(base.font_style),
        background_color: top.background_color.or(base.background_color),
        underline: top.underline.or(base.underline),
        strikethrough: top.strikethrough.or(base.strikethrough),
        fade_out: top.fade_out.or(base.fade_out),
    };
    if syntax.is_empty() {
        return styles.collect();
    }
    let mut out = Vec::new();
    let mut first = 0;
    for (range, style) in styles {
        // The highlighting is in order, so a stretch's search starts where
        // the last one's left off.
        while syntax.get(first).is_some_and(|(r, _)| r.end <= range.start) {
            first += 1;
        }
        let mut at = range.start;
        for (r, class) in syntax.get(first..).unwrap_or_default() {
            if r.start >= range.end {
                break;
            }
            let start = r.start.max(range.start);
            let end = r.end.min(range.end);
            if start > at {
                out.push((at..start, style));
            }
            out.push((start..end, over(syntax_style(*class, t), style)));
            at = end;
        }
        if at < range.end {
            out.push((at..range.end, style));
        }
    }
    out
}

/// The style of a stretch of text; a spoiler's is masked unless the row's
/// spoilers are `revealed`.
fn highlight(inline: Inline, revealed: bool, t: &Tokens) -> HighlightStyle {
    let mut style = HighlightStyle::default();
    if inline.bold {
        style.font_weight = Some(FontWeight::BOLD);
    }
    if inline.italic {
        style.font_style = Some(FontStyle::Italic);
    }
    if inline.underline || inline.link {
        style.underline = Some(UnderlineStyle {
            thickness: px(1.),
            ..UnderlineStyle::default()
        });
    }
    if inline.strike {
        style.strikethrough = Some(StrikethroughStyle {
            thickness: px(1.),
            ..StrikethroughStyle::default()
        });
    }
    if inline.code {
        style.background_color = Some(t.code_background);
    }
    if inline.small {
        // A superscript or subscript inside a line: GPUI draws one size a
        // text, so it is set apart by being fainter (D136), or by the muted
        // colour where nothing is faint (D400).
        if t.high_contrast {
            style.color = Some(t.text_muted);
        } else {
            style.fade_out = Some(0.35);
        }
    }
    if let Some(colour) = inline.colour {
        style.color = Some(hsla(colour));
    }
    if inline.link {
        style.color = Some(t.link);
    }
    if inline.mention {
        style.color = Some(t.accent);
        style.font_weight = Some(FontWeight::SEMIBOLD);
    }
    if inline.labelled {
        style.color = Some(t.text);
        style.background_color = Some(t.spoiler);
    } else if inline.spoiler {
        if revealed {
            // Shown, on a background that still says it was a spoiler.
            style.background_color = Some(t.selection);
        } else {
            // Hidden: the text in the colour of its own background.
            style.color = Some(t.spoiler);
            style.background_color = Some(t.spoiler);
        }
    }
    style
}

impl Workspace {
    /// What a timeline row of panel `p`, of (`account`, `room`) and at
    /// place `ix` of its list, shows of its message: its rich text when it
    /// has some the sanitizer keeps, or else `text`. A body not parsed yet is asked for on the background
    /// executor, and `text` shows until it is in.
    pub(super) fn render_body(
        &self,
        (p, ix): (u64, usize),
        place: (usize, RoomKey),
        row: &TimelineRow,
        text: String,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let text = self.render_rich("timeline", (p, ix), place, row, text, cx);
        let text = self.toned(row, text);
        let body = self.with_media(p, place, row, true, text);
        self.with_file_facts(p, place, row, body)
    }

    /// What a row of thread or event panel `p`, whose view is named `view`,
    /// shows of its message, of (`account`, `room`): as
    /// [`Self::render_body`] draws it, with links, spoilers and `details`
    /// that act there (D382), but for the notice of a shortened message and
    /// the tile of an image held back, whose actions are a timeline
    /// panel's.
    pub(super) fn render_panel_body(
        &self,
        view: &'static str,
        (p, ix): (u64, usize),
        place: (usize, RoomKey),
        row: &TimelineRow,
        text: String,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let text = self.render_rich(view, (p, ix), place, row, text, cx);
        let text = self.toned(row, text);
        let body = self.with_media(p, place, row, false, text);
        self.with_file_facts(p, place, row, body)
    }

    /// The drawn text of `row` in the font of messages (D1212) and in the
    /// colour of its kind: a notice, which programs send, is fainter than what
    /// people say (D492). Links, mentions and colours the sender chose keep
    /// theirs.
    fn toned(&self, row: &TimelineRow, text: AnyElement) -> AnyElement {
        div()
            .min_w_0()
            .font_family(fonts::messages())
            .when(is_notice(row), |d| d.text_color(self.tokens.text_muted))
            .child(text)
            .into_any_element()
    }

    /// [`Self::render_body`] and [`Self::render_panel_body`], in a panel
    /// whose view is named `view`: its links, spoilers and `details` take
    /// clicks.
    fn render_rich(
        &self,
        view: &'static str,
        (p, ix): (u64, usize),
        (account, room): (usize, RoomKey),
        row: &TimelineRow,
        text: String,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        // A body without rich text, or before its parse is ready, takes the
        // emoji face too (D133, B94).
        // It is selectable as it is drawn (D207).
        let selectable = |at: usize, text: SharedString, styled: &StyledText, said: Said| {
            text_select::overlay(
                Selectable {
                    place: (p, row.key, at),
                    order: text_select::order(ix, at),
                    text,
                    layout: styled.layout().clone(),
                    said,
                    colour: t.link,
                },
                &self.picked,
            )
        };
        // An action has its sender's name before its text, in their colour
        // (D266).
        let lead = is_action(row).then(|| action_lead(&row.sender_name));
        let actor = HighlightStyle {
            color: self.identity(Element::TimelineNames, row.face.seed),
            ..HighlightStyle::default()
        };
        let plain = |text: String| {
            let large = is_large(row, &text);
            let named = lead
                .as_ref()
                .map(|lead| (ACTION_MARK.len()..lead.len() - 1, actor));
            let text = SharedString::from(match &lead {
                Some(lead) => format!("{lead}{text}"),
                None => text,
            });
            let emoji = emoji_large::emoji_in(&text).into_iter();
            let emoji = emoji.map(|(range, one)| (range, large_of(one)));
            let name = format!("emoji-{p}-{}-0", row.key.0);
            let tips = self.emoji_tips(name, &text, emoji.collect());
            let styled =
                crate::emoji::styled(text.clone(), named.into_iter().collect(), Vec::new());
            let tips = tips.map(|tips| tips(styled.layout().clone()));
            let whole = text.clone();
            let said: Said =
                Rc::new(move |r| whole.get(r.clone()).unwrap_or_default().to_owned().into());
            let over = selectable(0, text, &styled, said);
            self.body_ends((p, row.key), Some(styled.layout().clone()));
            div()
                .debug_selector(|| format!("text-{p}-{}-0", row.key.0))
                .relative()
                .cursor_text()
                .when(large, |d| {
                    d.text_size(scaled(LARGE_EMOJI))
                        .line_height(scaled(LARGE_EMOJI_LINE))
                })
                .child(styled)
                .child(over)
                .children(tips)
                .into_any_element()
        };
        let Some(source) = RichSource::of(row) else {
            return plain(text);
        };
        let theme = reading(t);
        let rich = match cached(&source.text, theme) {
            Some(Slot::Done(Some(rich))) => rich,
            Some(Slot::Done(None) | Slot::Pending) => return plain(text),
            None => {
                parse_in_background(source, theme, (account, room, row.key), cx);
                return plain(text);
            }
        };
        let rich = match &lead {
            Some(lead) => Arc::new(rich.led(lead)),
            None => rich,
        };
        let key = row.key;
        let revealed = self.spoilers_revealed(p, key);
        let name = format!("{p}-{}", key.0);
        let id = format!("kyubi.panel.{view}.{p}.row.{}", key.0);
        let presses = Presses {
            link: Rc::new(move |link, ask| {
                Box::new(actions::OpenLink {
                    panel: Some(p),
                    row: Some(key.0),
                    link,
                    ask,
                })
            }),
            spoiler: Rc::new(move || {
                Box::new(actions::ToggleSpoilers {
                    panel: Some(p),
                    row: Some(key.0),
                })
            }),
        };
        // A `details` is closed until the panel opens it (D139).
        let open = |d: usize| self.details_open(p, key, d);
        let workspace = cx.weak_entity();
        // The text of the block drawn last.
        let mut end: Option<TextLayout> = None;
        let mut column = draw_blocks(&rich, revealed, t, &open, |at, block, left| {
            let drawn = |code| {
                let place = (account, room);
                let at = Where {
                    view,
                    p,
                    key,
                    place,
                };
                self.drawing_or(code, (block, left), at, row, revealed)
            };
            // Nothing for an emoji whose address is none of the row's.
            let emoji = |uri: &str| self.emoji_picture((account, room), row, uri);
            let spot = Spot {
                place: (p, key, at),
                order: text_select::order(ix, at),
                name: &name,
                id: &id,
                revealed,
                picked: &self.picked,
                presses: &presses,
                account: Some(account),
                actor,
                emoji: &emoji,
                workspace: &workspace,
                links_in: Some((account, room, link_tips::came(row))),
            };
            let (line, layout) = self.draw_block(&rich, block, &spot, cx);
            end = Some(layout);
            let line = line.ml(left);
            match block.fold.summary {
                Some(d) => self.summary_line(drawn(line), view, (p, key, d), open(d)),
                None => drawn(line).into_any_element(),
            }
        });
        // Whether the body ends in words, which a mark can follow.
        let words = rich
            .drawn(revealed)
            .iter()
            .rfind(|block| block.fold.inside.iter().all(|d| open(*d)))
            .is_some_and(|block| {
                !matches!(block.kind, BlockKind::Rule | BlockKind::Code) && block.cell.is_none()
            });
        self.body_ends((p, key), end.filter(|_| words && !rich.shortened));
        if rich.shortened && view != "timeline" {
            // The source panel opens from a timeline panel's row only.
            column = column.child(
                div()
                    .text_sm()
                    .text_color(t.text_muted)
                    .child("Message shortened"),
            );
        } else if rich.shortened {
            // The keyboard's way is `g s` on the selected row; the control
            // selects this row and shows its source the same way.
            let show = move |window: &mut Window, cx: &mut App| {
                let mut select = crate::a11y::select_handler(
                    Some(p),
                    Box::new(crate::accounts::SelectRow { row: key.0 }),
                );
                select(None, window, cx);
                window.dispatch_action(Box::new(crate::accounts::ViewSource), cx);
            };
            column = column.child(
                div()
                    .id(SharedString::from(format!("shortened-{p}-{}", key.0)))
                    .role(Role::Button)
                    .aria_label("Message shortened: show its source")
                    .on_a11y_action(gpui::AccessibleAction::Click, move |_, window, cx| {
                        show(window, cx);
                    })
                    .pressable(
                        format!("kyubi.panel.timeline.{p}.row.{}.shortened", key.0),
                        move |_, window, cx| show(window, cx),
                    )
                    .tooltip(self.key_tip(
                        Words::OnButton("Show its source".into()),
                        Some(p),
                        Box::new(crate::accounts::ViewSource),
                    ))
                    .cursor_pointer()
                    .text_sm()
                    .text_color(t.text_muted)
                    .child("Message shortened \u{b7} show its source"),
            );
        }
        column.into_any_element()
    }

    /// The seed of the colour of whom or what a Matrix link names, as
    /// `account` knows them: a person's, or a room's, also for a link to one
    /// of its messages (D707). An address says which room it is only where
    /// exactly one room of the account has it as its main one; the address
    /// itself gives the colour otherwise.
    pub(super) fn link_seed(&self, account: Option<usize>, href: &str) -> Option<u64> {
        let uri = MatrixUri::parse_link(href)?;
        let id = std::str::from_utf8(uri.id()).ok()?;
        let known = match uri.kind() {
            UriKind::User | UriKind::RoomId => None,
            UriKind::RoomAlias => account.and_then(|account| {
                let model = self.accounts.get(account)?;
                let mut seeds = model
                    .rooms
                    .iter()
                    .chain(model.tab_rooms.iter())
                    .filter(|entry| entry.address == id)
                    .map(|entry| entry.face.seed);
                let first = seeds.next()?;
                seeds.all(|seed| seed == first).then_some(first)
            }),
        };
        Some(known.unwrap_or_else(|| kyubi_matrix::account::avatars::seed(id)))
    }

    /// The line over a reply in `room` of `account`, in the colour of the
    /// text around it (D696). Nothing in it is pressed or opened by itself: a
    /// spoiler stays covered, and a custom emoji under one is not asked for.
    pub(super) fn draw_quote_line(&self, account: usize, room: RoomKey, runs: &[Run]) -> gpui::Div {
        let t = &self.tokens;
        let block = line_block(runs);
        let block = if t.high_contrast {
            block.labelled()
        } else {
            block
        };
        let pictures: HashMap<&str, PreviewKey> = runs
            .iter()
            .filter_map(|run| run.picture.as_ref())
            .map(|emoji| (&*emoji.uri, emoji.preview))
            .collect();
        let mut loaded = Vec::new();
        let mut coming = Vec::new();
        let mut gone = Vec::new();
        for place in &block.pictures {
            if block.meets_spoiler(&place.range) {
                continue;
            }
            let preview = pictures.get(&*place.uri).map(|key| (account, room, *key));
            let shown = preview.map(|preview| (preview, self.previews.known(preview, self.frames)));
            match shown {
                Some((_, Shown::Picture(pixels))) => loaded.push((Arc::clone(&place.uri), pixels)),
                Some((preview, Shown::Loading)) => coming.push((Arc::clone(&place.uri), preview)),
                _ => gone.push(place.range.start),
            }
        }
        let block = if gone.is_empty() {
            block
        } else {
            block.with_names(&gone)
        };
        let highlights = block.styles.iter().map(|(range, inline)| {
            let mut style = highlight(*inline, false, t);
            // A mention looks like a name and not like something to press.
            if inline.mention && !inline.spoiler {
                style.color = None;
            }
            (range.clone(), style)
        });
        let code = block.styles.iter().filter(|(_, inline)| inline.code);
        let code: Vec<(Range<usize>, SharedString)> = code
            .map(|(range, _)| (range.clone(), SharedString::from(crate::assets::MONO)))
            .collect();
        let (text, blanks) = block.masked_text(false);
        let faces = crate::emoji::merge(&code, &blanks);
        let styled = crate::emoji::styled(text.clone().into(), highlights.collect(), faces);
        let clear = |place: &&InlinePicture| !block.meets_spoiler(&place.range);
        let of = |uri: &Arc<str>| {
            let places = block.pictures.iter().filter(clear);
            let places = places.filter(move |place| place.uri == *uri);
            places.map(|place| place.range.clone()).collect::<Vec<_>>()
        };
        let mut over: Vec<(Range<usize>, Rc<Picture>)> = Vec::new();
        for (uri, pixels) in &loaded {
            over.extend(of(uri).into_iter().map(|range| (range, Rc::clone(pixels))));
        }
        // The window cuts the line where its room ends: only a picture that
        // has a place on it is asked for.
        let mut wanted = Vec::new();
        for (uri, preview) in &coming {
            wanted.extend(of(uri).into_iter().map(|range| (range, *preview)));
        }
        let asks = (!wanted.is_empty()).then(|| {
            let asker = self.previews.asker();
            when_seen(
                styled.layout().clone(),
                text.clone(),
                wanted,
                move |preview| asker.ask(*preview),
            )
        });
        // They stand still: to play one its whole file would be fetched, for a
        // message that may be far off.
        let over =
            (!over.is_empty()).then(|| over_text(styled.layout().clone(), text, over, |_| None));
        div()
            .relative()
            .truncate()
            .child(styled)
            .children(over)
            .children(asks)
    }

    /// A block of `rich` that is no rule, drawn at `spot`, with its links and
    /// spoilers as `spot` says and its text selectable (D207).
    fn draw_block(
        &self,
        rich: &Arc<Prepared>,
        block: &Block,
        spot: &Spot<'_>,
        cx: &App,
    ) -> (gpui::Div, TextLayout) {
        let t = &self.tokens;
        let (at, name) = (spot.place.2, spot.name);
        let (revealed, actor) = (spot.revealed, spot.actor);
        let presses = spot.presses.clone();
        // Custom emoji (D510): each picture, its place while it loads, or its
        // name. One in a masked spoiler is not asked for.
        let hidden = |r: &Range<usize>| !revealed && block.meets_spoiler(r);
        let mut loaded: HashMap<Arc<str>, Rc<Picture>> = HashMap::new();
        let mut gone = Vec::new();
        for picture in block.pictures.iter().filter(|p| !hidden(&p.range)) {
            match (spot.emoji)(&picture.uri) {
                Some(Shown::Picture(pixels)) => {
                    loaded.insert(Arc::clone(&picture.uri), pixels);
                }
                Some(Shown::Loading) => {}
                _ => gone.push(picture.range.start),
            }
        }
        let changed = (!gone.is_empty()).then(|| Rc::new(block.with_names(&gone)));
        let block = changed.as_deref().unwrap_or(block);
        let masked = |r: &Range<usize>| !revealed && block.meets_spoiler(r);
        // A pill and its text take the colour of the person or the room its
        // link names where the switch is on (D116, D707).
        let mentioned = |r: &Range<usize>| -> Option<Hsla> {
            let over = |l: &Range<usize>| l.start < r.end && r.start < l.end;
            let (_, place) = block.links.iter().find(|(l, _)| over(l))?;
            let seed = self.link_seed(spot.account, rich.links.get(*place)?)?;
            self.identity(Element::TimelineMentions, seed)
        };
        let named = block.actor.iter().map(|r| (r.clone(), actor));
        let message_styles = named.chain(block.styles.iter().map(|(r, s)| {
            let mut style = highlight(*s, revealed, t);
            // A masked spoiler keeps its mask's colour.
            if s.mention
                && (revealed || !s.spoiler)
                && let Some(colour) = mentioned(r)
            {
                style.color = Some(colour);
            }
            (r.clone(), style)
        }));
        let highlights = under_syntax(message_styles, &block.syntax, t);
        let code: Vec<(Range<usize>, SharedString)> = block
            .styles
            .iter()
            .filter(|(_, s)| s.code)
            .map(|(r, _)| (r.clone(), fonts::code()))
            .collect();
        let (drawn, blanks) = block.masked_text(revealed);
        let faces = crate::emoji::merge(&code, &blanks);
        // Emoji take the emoji face, inside a code span too (D133).
        let styled = crate::emoji::styled(drawn.into(), highlights, faces);
        let over_places = block.pictures.iter().filter(|p| !masked(&p.range));
        let pictures: Vec<(Range<usize>, Rc<Picture>)> = over_places
            .filter_map(|p| Some((p.range.clone(), Rc::clone(loaded.get(&p.uri)?))))
            .collect();
        let pictures = (!pictures.is_empty()).then(|| {
            let (p, key, at) = spot.place;
            over_text(
                styled.layout().clone(),
                block.text.clone(),
                pictures,
                move |n| Some(super::motions::Spot::Text(p, key, at, n)),
            )
        });
        // The pills are painted under the text, at the places its
        // layout gives once it is placed. One in a masked spoiler would
        // show through the mask that something is there.
        let pills: Vec<(Range<usize>, Hsla)> = block
            .pills
            .iter()
            .filter(|r| !masked(r))
            .map(|r| {
                let wash = mentioned(r).unwrap_or(t.accent).opacity(PILL_WASH);
                (r.clone(), wash)
            })
            .collect();
        let layout = styled.layout().clone();
        let text = block.text.clone();
        let pressables = rich_pressables(spot, block, &masked);
        let pressed = rich_targets(styled.layout().clone(), block.text.clone(), pressables);
        let under = (!pills.is_empty()).then(|| {
            canvas(
                |_, _, _| (),
                move |_, (), window, _| {
                    let round = PILL.to_pixels(window.rem_size());
                    for (range, wash) in &pills {
                        for piece in pill_pieces(&layout, &text, range) {
                            window.paint_quad(fill(piece, *wash).corner_radii(round));
                        }
                    }
                },
            )
            .absolute()
            .inset_0()
        });
        // What each link names, but for those a spoiler still hides.
        let look_at = |href: &str| {
            let (account, room, came) = spot.links_in?;
            link_tips::has_look(href).then(|| link_tips::LinkAt {
                account,
                room,
                came,
                href: href.to_owned().into(),
            })
        };
        let named: Vec<Tipped> = block
            .links
            .iter()
            .filter(|(r, _)| !masked(r))
            .filter_map(|(r, place)| {
                let href = rich.links.get(*place)?;
                let said = said_of(href, cx);
                let Some(link) = look_at(href) else {
                    let tip: TipOf = match user_of(href) {
                        Some(user) => Box::new(self.id_tip(said, &[user.as_str()])),
                        None => Box::new(tip(said)),
                    };
                    return Some(Tipped::new(r.clone(), tip));
                };
                let workspace = spot.workspace.clone();
                Some(link_tips::tipped(workspace, link, said.into(), r.clone()))
            })
            .collect();
        // The emoji outside those, which show themselves large (D514).
        let linked = |r: &Range<usize>| named.iter().any(|l| l.range.contains(&r.start));
        let emoji = block.emoji(&masked, |picture| {
            let pixels = loaded.get(&picture.uri).cloned();
            pixels.map_or(Shown::Loading, Shown::Picture)
        });
        let emoji = emoji.into_iter().filter(|(range, ..)| !linked(range));
        let emoji = emoji.map(|(range, _, large)| (range, large)).collect();
        let text = SharedString::from(block.text.clone());
        let tips = self.emoji_tips(format!("emoji-{name}-{at}"), &text, emoji);
        let tips = tips.map(|tips| tips(styled.layout().clone()));
        // A click runs the listener for every range that holds it, so a
        // link that a spoiler still hides gives none: the first click
        // reveals and never opens what is hidden (B38).
        let mut ranges: Vec<Range<usize>> = Vec::new();
        let mut targets: Vec<Option<usize>> = Vec::new();
        if !revealed {
            ranges.extend(block.spoilers.iter().cloned());
            targets.extend(block.spoilers.iter().map(|_| None));
        }
        for (range, place) in block.links.iter().filter(|(r, _)| !masked(r)) {
            ranges.push(range.clone());
            targets.push(Some(*place));
        }
        let said: Said = {
            let rich = Arc::clone(rich);
            let changed = changed.clone();
            Rc::new(move |r| text_select::Words {
                text: rich.said(at, changed.as_deref(), r, revealed),
                part: Some(formatted::make_part(
                    &rich,
                    at,
                    changed.as_ref(),
                    r,
                    revealed,
                )),
            })
        };
        let over = text_select::overlay(
            Selectable {
                place: spot.place,
                order: spot.order,
                text: SharedString::from(block.text.clone()),
                layout: styled.layout().clone(),
                said,
                colour: t.link,
            },
            spot.picked,
        );
        let layout_of_clicks = styled.layout().clone();
        let laid_out = styled.layout().clone();
        let names = (!named.is_empty()).then(|| {
            let name = format!("link-{name}-{at}");
            tips_over(name, styled.layout().clone(), text.clone(), named)
        });
        let id = SharedString::from(format!("press-{name}-{at}"));
        let clicks = text_clicks(id, layout_of_clicks, ranges, move |ix, window, cx| {
            // The end of a drag that selected text presses nothing.
            if text_select::selecting(window, cx) {
                return;
            }
            // The click is the link's, and not the row's too.
            cx.stop_propagation();
            let action: Box<dyn gpui::Action> = match targets.get(ix) {
                // With the key that makes a click another: which browser?
                Some(Some(link)) => (presses.link)(*link, window.modifiers().secondary(cx)),
                Some(None) => (presses.spoiler)(),
                None => return,
            };
            window.dispatch_action(action, cx);
        });
        let line = div()
            .debug_selector(|| format!("text-{name}-{at}"))
            .relative()
            // A summary is pressed as well as selected.
            .when(block.fold.summary.is_none(), Styled::cursor_text)
            .children(under)
            .child(styled)
            .children(pictures)
            .child(over)
            .child(clicks)
            .child(pressed)
            .children(names)
            .children(tips);
        let line = match block.kind {
            BlockKind::Heading(_) => line.font_weight(FontWeight::BOLD),
            BlockKind::Quote => line
                .pl(scaled(9.))
                .border_l_2()
                .border_color(t.border)
                .text_color(t.text_muted),
            BlockKind::Code => line
                .px(scaled(10.))
                .py(spaced(8.))
                .rounded(crate::theme::RADIUS_CONTROL)
                .border(OUTLINE)
                .border_color(t.divider)
                .bg(t.code_background)
                .font_family(fonts::code())
                .text_size(scaled(11.5)),
            BlockKind::Small => line.text_xs().text_color(t.text_muted),
            BlockKind::Text | BlockKind::Rule => line,
        };
        (line, laid_out)
    }

    /// The tooltips of the `emoji` of the drawn `text`, to be put over its
    /// layout, with `name` to tell them from another text's; none without
    /// emoji.
    fn emoji_tips(
        &self,
        name: String,
        text: &SharedString,
        emoji: Vec<(Range<usize>, Large)>,
    ) -> Option<impl FnOnce(TextLayout) -> AnyElement + use<>> {
        let (text, tokens) = (text.clone(), self.tokens.clone());
        (!emoji.is_empty()).then_some({
            move |layout| emoji_large::tips(name, layout, text, emoji, &tokens).into_any_element()
        })
    }

    /// What is shown for the custom emoji at `uri` in `row`, or for a button's
    /// picture there; none where the row has no such picture. It is asked for
    /// if it was not yet.
    pub(super) fn emoji_picture(
        &self,
        (account, room): (usize, RoomKey),
        row: &TimelineRow,
        uri: &str,
    ) -> Option<Shown> {
        let mut emoji = row.source.as_deref()?.emoji.iter();
        let emoji = emoji.find(|emoji| &*emoji.uri == uri)?;
        Some(
            self.previews
                .draw((account, room, emoji.preview), self.frames),
        )
    }

    /// The emoji that `row` of `place` shows in panel `p`, each once, in the
    /// order they stand in (D514): none of a masked spoiler or a closed
    /// `details`.
    pub(super) fn emoji_of(
        &self,
        p: u64,
        place: (usize, RoomKey),
        row: &TimelineRow,
    ) -> Vec<Large> {
        let RowContent::Message { body, .. } = &row.content else {
            return Vec::new();
        };
        let parsed = RichSource::of(row)
            .and_then(|source| cached(&source.text, reading(&self.tokens)))
            .and_then(|slot| match slot {
                Slot::Done(rich) => rich,
                Slot::Pending => None,
            });
        let mut seen = HashSet::new();
        let Some(rich) = parsed else {
            let text = self.shown_body(p, row, body);
            let emoji = emoji_large::emoji_in(&text).into_iter();
            return emoji
                .filter(|(_, emoji)| seen.insert(Arc::from(emoji.as_str())))
                .map(|(_, emoji)| large_of(emoji))
                .collect();
        };
        let revealed = self.spoilers_revealed(p, row.key);
        let mut all = Vec::new();
        for block in rich.drawn(revealed) {
            let open = |d: &usize| self.details_open(p, row.key, *d);
            if block.fold.inside.iter().all(open) {
                let masked = |r: &Range<usize>| !revealed && block.meets_spoiler(r);
                all.extend(block.emoji(&masked, |picture| {
                    let shown = self.emoji_picture(place, row, &picture.uri);
                    shown.unwrap_or(Shown::Failed)
                }));
            }
        }
        all.retain(|(_, which, _)| seen.insert(Arc::clone(which)));
        all.into_iter().map(|(.., large)| large).collect()
    }

    /// The links that `row` shows in panel `p`, each address once, with its
    /// place for [`actions::OpenLink`]: none of a masked spoiler or a closed
    /// `details`.
    pub(super) fn links_of(&self, p: u64, row: &TimelineRow) -> Vec<(usize, String)> {
        let parsed = RichSource::of(row)
            .and_then(|source| cached(&source.text, reading(&self.tokens)))
            .and_then(|slot| match slot {
                Slot::Done(rich) => rich,
                Slot::Pending => None,
            });
        let Some(rich) = parsed else {
            return Vec::new();
        };
        let revealed = self.spoilers_revealed(p, row.key);
        let mut seen = HashSet::new();
        let mut all = Vec::new();
        for block in rich.drawn(revealed) {
            if !block
                .fold
                .inside
                .iter()
                .all(|d| self.details_open(p, row.key, *d))
            {
                continue;
            }
            for (range, place) in &block.links {
                if !revealed && block.meets_spoiler(range) {
                    continue;
                }
                if let Some(href) = rich.links.get(*place)
                    && seen.insert(href.as_str())
                {
                    all.push((*place, href.clone()));
                }
            }
        }
        all
    }

    /// A `details`' summary line, `(p, key, d)` naming the panel, the row
    /// and the block's place among the row's `details`: a chevron that
    /// says whether it is `open` before the text, in a control that opens
    /// and closes it (D139), in the panel view named `view`.
    fn summary_line(
        &self,
        text: gpui::Div,
        view: &'static str,
        (p, key, d): (u64, RowKey, usize),
        open: bool,
    ) -> AnyElement {
        let t = &self.tokens;
        let which = if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        let line = div()
            .flex()
            .items_center()
            .gap(scaled(4.))
            .min_w_0()
            .child(icon(which, 12.).flex_none().text_color(t.text_muted))
            .child(text.min_w_0());
        let toggle = move |window: &mut Window, cx: &mut App| {
            window.dispatch_action(
                Box::new(actions::ToggleDetails {
                    panel: Some(p),
                    row: Some(key.0),
                    details: Some(d),
                }),
                cx,
            );
        };
        line.id(SharedString::from(format!("details-{p}-{}-{d}", key.0)))
            .role(Role::Button)
            .aria_label(if open {
                "Close details"
            } else {
                "Open details"
            })
            .aria_expanded(open)
            .on_a11y_action(gpui::AccessibleAction::Click, move |_, window, cx| {
                toggle(window, cx);
            })
            .pressable(
                format!("kyubi.panel.{view}.{p}.row.{}.details.{d}", key.0),
                move |_, window, cx| {
                    if text_select::selecting(window, cx) {
                        return;
                    }
                    // The click is the summary's, and not the row's too.
                    cx.stop_propagation();
                    toggle(window, cx);
                },
            )
            .cursor_pointer()
            .into_any_element()
    }

    /// Whether panel `p` shows the `details` at place `d` of row
    /// `key` open (D139).
    pub(super) fn details_open(&self, p: u64, key: RowKey, d: usize) -> bool {
        self.timeline_ui
            .get(&p)
            .is_some_and(|ui| ui.details.contains(&(key, d)))
    }

    /// What a timeline row's snapshot says of its rich text, from the
    /// cache: whether its body was cut short and whether its spoilers are
    /// revealed in panel `p`. Both are false for a body not parsed yet. A
    /// fallback row's spoilers are those of the representation of its
    /// `m.text` the fallback shows; it has no "Message shortened" control.
    pub(super) fn rich_snap(
        &self,
        p: u64,
        (account, room): (usize, RoomKey),
        row: &TimelineRow,
        cx: &App,
    ) -> RichSnap {
        let parsed = |html: &Arc<str>| match cached(html, reading(&self.tokens)) {
            Some(Slot::Done(done)) => done,
            Some(Slot::Pending) | None => None,
        };
        let source = RichSource::of(row);
        let rich = source.as_ref().and_then(|s| parsed(&s.text));
        let fallback = if source.is_some() {
            None
        } else {
            self.fallback_html((account, room), row, cx)
                .as_ref()
                .and_then(parsed)
        };
        let revealed = self.spoilers_revealed(p, row.key);
        RichSnap {
            details: rich.as_ref().map_or_else(Vec::new, |r| {
                (0..r.details)
                    .map(|d| {
                        if self.details_open(p, row.key, d) {
                            "open"
                        } else {
                            "closed"
                        }
                    })
                    .collect()
            }),
            shortened: rich.as_ref().is_some_and(|r| r.shortened),
            drawings: self.drawing_names(p, (account, room), row),
            image: self.preview_state((account, room), row),
            motion: self.motion_state(p, (account, room), row),
            file: self.file_state((account, room), row),
            text: self.text_state(p, (account, room), row),
            metadata: self.metadata_snap(p, (account, room), row),
            quote: row.reply.as_deref().map(|reply| quote_name(reply.shown)),
            spoilers: rich
                .as_ref()
                .or(fallback.as_ref())
                .filter(|r| r.has_spoilers())
                .map(|_| if revealed { "revealed" } else { "masked" }),
        }
    }

    /// The drawings in the text of `row` of `place` that panel `p` shows
    /// (D932), each as it has them now, in document order: none in a closed
    /// `details`. With `now`, a body not parsed yet is parsed on the spot;
    /// else it has none.
    pub(super) fn row_drawings(
        &self,
        p: u64,
        place: (usize, RoomKey),
        row: &TimelineRow,
        now: bool,
    ) -> Vec<Drawn> {
        let theme = reading(&self.tokens);
        let Some(source) = RichSource::of(row).filter(|source| may_be_drawn(&source.text)) else {
            return Vec::new();
        };
        let rich = match cached(&source.text, theme) {
            Some(Slot::Done(done)) => done,
            _ if now => prepared_now(&source, theme),
            _ => None,
        };
        let revealed = self.spoilers_revealed(p, row.key);
        let at = Where {
            view: "",
            p,
            key: row.key,
            place,
        };
        rich.iter()
            .flat_map(|rich| rich.drawings())
            .filter(|(_, block)| {
                let mut around = block.fold.inside.iter();
                around.all(|d| self.details_open(p, row.key, *d))
            })
            .map(|(drawing, block)| Drawn {
                facts: self.drawing_facts(at, drawing, !revealed && !block.spoilers.is_empty()),
                drawing: drawing.clone(),
            })
            .collect()
    }

    /// `code`, the text of `block` with the margin `left`, or where the block
    /// is drawn in the row `at` (D932), its drawing in the same place.
    fn drawing_or(
        &self,
        code: gpui::Div,
        (block, left): (&Block, Rems),
        at: Where,
        row: &TimelineRow,
        revealed: bool,
    ) -> gpui::Div {
        let Some(drawing) = &block.drawing else {
            return code;
        };
        let masked = !revealed && !block.spoilers.is_empty();
        let code = || code.ml_0().into_any_element();
        self.render_code_drawing(at, row, (drawing, masked), code)
            .ml(left)
    }

    /// Has the bodies of `panel`'s messages that may hold a drawing parsed in
    /// the background, for the media viewer, which steps to messages that no
    /// frame has drawn.
    pub(super) fn prepare_drawings(
        &self,
        panel: kyubi_core::layout::PanelId,
        cx: &mut Context<'_, Self>,
    ) {
        let theme = reading(&self.tokens);
        let Some((account, room, rows)) = self.message_rows(panel) else {
            return;
        };
        for row in rows {
            let source = RichSource::of(row).filter(|source| may_be_drawn(&source.text));
            if let Some(source) = source
                && cached(&source.text, theme).is_none()
            {
                parse_in_background(source, theme, (account, room, row.key), cx);
            }
        }
    }

    /// Whether a code block of `row` is drawn under `preview`, whatever panel
    /// shows it.
    pub(super) fn draws(&self, row: &TimelineRow, preview: PreviewKey) -> bool {
        let source = RichSource::of(row).filter(|source| may_be_drawn(&source.text));
        let slot = source.and_then(|source| cached(&source.text, reading(&self.tokens)));
        let Some(Slot::Done(Some(rich))) = slot else {
            return false;
        };
        rich.drawings().any(|(drawing, _)| drawing.key == preview)
    }

    /// A body parsed in the background is in the cache, and its rich text
    /// changes the height of row `key`. A parse is asked for once whichever
    /// panel asks first, so every panel that may draw the row is told.
    fn rich_text_ready(&mut self, account: usize, room: RoomKey, key: RowKey) {
        self.remeasure_rows(account, room, &|row| row.key == key);
        self.data_revision += 1;
    }

    /// Measures the rows `which` picks again in each timeline panel that
    /// shows (`account`, `room`), and in each thread panel and event panel
    /// of the room.
    pub(super) fn remeasure_rows(
        &self,
        account: usize,
        room: RoomKey,
        which: &dyn Fn(&TimelineRow) -> bool,
    ) {
        let rows = self
            .accounts
            .get(account)
            .and_then(|m| m.timelines.get(&room));
        let places: Vec<usize> = rows
            .into_iter()
            .flatten()
            .enumerate()
            .filter(|(_, row)| which(row))
            .map(|(place, _)| place)
            .collect();
        for panel in self.layout.panels() {
            if self.panel_kind(panel) == PanelKind::Timeline(account, room)
                && let Some(list) = self.lists.list(panel.raw())
            {
                for place in &places {
                    list.remeasure_items(*place..*place + 1);
                }
            }
        }
        self.threads.remeasure_rows(account, room, which);
        self.focused.remeasure_rows(account, room, which);
    }

    /// `timeline::ToggleSpoilers`: reveals the spoilers of a message in the
    /// panel that shows it, or masks them again.
    pub(super) fn toggle_spoilers(
        &mut self,
        action: &actions::ToggleSpoilers,
        cx: &mut Context<'_, Self>,
    ) {
        match self.find_spoilers(action, cx) {
            Ok(found) => {
                let ui = self.timeline_ui.entry(found.at.panel).or_default();
                if !ui.spoilers.remove(&found.row) {
                    ui.spoilers.insert(found.row);
                }
                // A fallback row's spoilers are text, whose length the
                // reveal changes, so its height may change too.
                self.remeasure_row(found);
                self.status = None;
            }
            Err(why) => self.status = Some(why.into()),
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `timeline::ToggleDetails`: opens a message's `details` blocks in the
    /// panel that shows it, or closes them again (D139). One block named by its
    /// place turns over; with none named, every block opens when any is
    /// closed, and every block closes when all are open.
    pub(super) fn toggle_details(
        &mut self,
        action: &actions::ToggleDetails,
        cx: &mut Context<'_, Self>,
    ) {
        // The details of a run of changes that is closed are the changes.
        if let Some(fold) = self.run_to_open(action, cx) {
            self.toggle_run(&fold, cx);
            return;
        }
        match self.find_details(action) {
            Ok((found, count)) => {
                let row = found.row;
                let open = &mut self.timeline_ui.entry(found.at.panel).or_default().details;
                match action.details {
                    Some(d) => {
                        if !open.remove(&(row, d)) {
                            open.insert((row, d));
                        }
                    }
                    None if (0..count).all(|d| open.contains(&(row, d))) => {
                        open.retain(|(r, _)| *r != row);
                    }
                    None => open.extend((0..count).map(|d| (row, d))),
                }
                self.remeasure_row(found);
                self.status = None;
            }
            Err(why) => self.status = Some(why.into()),
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The row `action` names, and how many `details` its message holds,
    /// where it holds one, and the one `action` names if it names one
    /// (D139).
    pub(super) fn find_details(
        &self,
        action: &actions::ToggleDetails,
    ) -> Result<(PanelRow, usize), &'static str> {
        const NONE: &str = "Refused: the message has no details to open";
        let found = self.message_row(action.panel, action.row)?;
        if let Some(row) = self
            .row_at(found)
            .filter(|row| matches!(row.content, RowContent::Change(_)))
        {
            // Nothing is left of a deleted message to look at.
            if super::changes::is_deletion(row) {
                return Err(NONE);
            }
            // What changed, which `None` opens and closes, and beside it all
            // of its lines.
            return match action.details {
                Some(d) if d > super::changes::ALL_LINES => Err(NONE),
                _ => Ok((found, 1)),
            };
        }
        let source = self.row_rich(found).ok_or(NONE)?;
        let count = prepared_now(&source, reading(&self.tokens)).map_or(0, |rich| rich.details);
        match action.details {
            _ if count == 0 => Err(NONE),
            Some(d) if d >= count => Err("Refused: the message has no such details"),
            _ => Ok((found, count)),
        }
    }

    /// The row `action` names, where its message holds a spoiler, or the
    /// representation of its `m.text` the fallback shows does
    /// ([`Self::fallback_html`]). An event panel draws a row of a module or
    /// the fallback as one line of its own, which holds none.
    pub(super) fn find_spoilers(
        &self,
        action: &actions::ToggleSpoilers,
        cx: &App,
    ) -> Result<PanelRow, &'static str> {
        const NONE: &str = "Refused: the message has no spoilers";
        let found = self.message_row(action.panel, action.row)?;
        let place = (found.at.account, found.at.room);
        let fallback = || match found.at.shows {
            Shows::Room | Shows::Thread(_) => self.fallback_html(place, self.row_at(found)?, cx),
            Shows::Event(_) => None,
        };
        let source = self
            .row_rich(found)
            .or_else(|| fallback().map(|html| RichSource::html(&html)))
            .ok_or(NONE)?;
        match prepared_now(&source, reading(&self.tokens)) {
            Some(rich) if rich.has_spoilers() => Ok(found),
            _ => Err(NONE),
        }
    }

    /// The timeline panel `raw` names, or the focused panel, with its
    /// account and room.
    pub(super) fn find_panel(
        &self,
        raw: Option<u64>,
    ) -> Result<(u64, usize, RoomKey), &'static str> {
        let panel = match raw {
            Some(raw) => self
                .layout
                .panels()
                .into_iter()
                .find(|p| p.raw() == raw)
                .ok_or("Refused: no such panel")?,
            None => self.layout.focused_panel(),
        };
        let PanelKind::Timeline(account, room) = self.panel_kind(panel) else {
            return Err("Refused: go to a room first");
        };
        Ok((panel.raw(), account, room))
    }

    /// The row `row` names in timeline panel `panel`, or its selected row.
    pub(super) fn find_row(&self, panel: u64, row: Option<u64>) -> Result<RowKey, &'static str> {
        match row {
            Some(row) => Some(RowKey(row)),
            None => self.timeline_ui.get(&panel).and_then(|ui| ui.selected),
        }
        .ok_or("Refused: select a message first")
    }

    /// What the rich text of the message `found` names is made from, if it
    /// has any.
    fn row_rich(&self, found: PanelRow) -> Option<RichSource> {
        RichSource::of(self.row_at(found)?)
    }

    /// `timeline::OpenLink`: does with a link of a message, in the panel
    /// that shows it, what the core says, or shows what a link to something
    /// in Kyubi names (D710; [`Self::open_followed`]).
    pub(super) fn open_link(
        &mut self,
        action: &actions::OpenLink,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match self.find_named(action, cx) {
            Some(Ok((found, named))) => return self.open_named(found, &named, window, cx),
            Some(Err(why)) => return self.say(why, cx),
            None => {}
        }
        match self.find_link(action) {
            Ok(link) => self.open_followed(link, action.ask, window, cx),
            Err(why) => self.say(why, cx),
        }
    }

    /// The link of message `row` in `panel` whose drawn text is under the
    /// pointer, by its place; the first where none is.
    pub(super) fn link_under(panel: u64, row: RowKey, window: &Window, cx: &App) -> usize {
        let within = format!(".{panel}.row.{}.link.", row.0);
        let pointer = window.mouse_position();
        crate::a11y::Pressables::drawn(window, cx)
            .into_iter()
            .filter(|pressed| pressed.bounds.contains(&pointer))
            .find_map(|pressed| pressed.id.split_once(&within)?.1.parse().ok())
            .unwrap_or_default()
    }

    /// The link `action` names, with the panel and the account it is
    /// followed from. No masked spoiler hides it (B38).
    pub(super) fn find_link(&self, action: &actions::OpenLink) -> Result<Followed, &'static str> {
        let found = self.message_row(action.panel, action.row)?;
        let row = self.row_at(found);
        // Following it would act for this account on what only another
        // could read: a join tells the sender so, and a page may open from
        // an address the other account hides (D46).
        if row.is_some_and(|row| row.pool.is_some()) {
            return Err(POOLED_LINK);
        }
        let source = self
            .row_rich(found)
            .ok_or("Refused: the message has no links")?;
        let rich = prepared_now(&source, reading(&self.tokens))
            .ok_or("Refused: the message has no links")?;
        let href = rich
            .links
            .get(action.link)
            .ok_or("Refused: the message has no such link")?;
        if rich.in_spoiler(action.link) && !self.spoilers_revealed(found.at.panel, found.row) {
            return Err(HIDDEN_LINK);
        }
        Ok(Followed {
            panel: found.at.panel,
            account: found.at.account,
            room: found.at.room,
            thread: matches!(found.at.shows, Shows::Thread(_)),
            row: Some(found.row),
            href: href.clone(),
            text: Some(rich.link_text(action.link)),
            drawn: format!(
                ".{}.row.{}.link.{}",
                found.at.panel, found.row.0, action.link
            ),
            pooled: false,
        })
    }

    /// [`Self::send_link_from`] for a link that is in no message of `panel`.
    pub(super) fn send_link(
        &mut self,
        panel: u64,
        account: usize,
        href: String,
        agreed: Agreed,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.send_link_from((panel, None), account, href, agreed, window, cx);
    }

    /// Asks `account`'s actor what the Matrix link `href` names, from
    /// panel `panel` and the message `row` that holds it, if one does, and
    /// carries out the core's answer: opens the room and goes to the event
    /// the link names, or asks the user before a join or a chat. `agreed`
    /// says whether the user agreed to the join or the chat this link asked
    /// about (LA-9, D821).
    pub(super) fn send_link_from(
        &mut self,
        (panel, row): (u64, Option<RowKey>),
        account: usize,
        href: String,
        agreed: Agreed,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let (done, answer) = link_reply();
        let command = LinkCommand::Open {
            href: href.clone(),
            confirmed: agreed != Agreed::No,
            reason: None,
            own: match agreed {
                Agreed::No => None,
                Agreed::To(own) => own,
            },
            done,
        };
        if model.handle.command(Command::Links(command)).is_err() {
            self.status = Some("Refused: the account is not connected".into());
            cx.notify();
            return;
        }
        let stand = self
            .panel_numbered(panel)
            .map(|p| self.stand(p, window, cx));
        let asked = stand.as_ref().map(|stand| stand.asked);
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.in_place(cx, |this, window, cx| {
                // Taken first: it is no question that has the keys any more.
                let chat = this.take_chat((panel, account, &href));
                let there = asked.is_some_and(|asked| this.still_asking(asked));
                match outcome {
                    // The user went elsewhere while the answer was under way.
                    // What they agreed to is done all the same.
                    Ok(Ok(LinkTarget::Room { .. })) if !there => {
                        if agreed != Agreed::No {
                            this.status = Some(LINK_DONE.into());
                        }
                    }
                    // Within the room the link is in, there is a way back to it
                    // (D521).
                    Ok(Ok(LinkTarget::Room {
                        room,
                        event: Some(LinkedEvent::Row(to)),
                    })) if this.panel_numbered(panel).is_some_and(|at| {
                        this.panel_kind(at) == PanelKind::Timeline(account, room)
                    }) =>
                    {
                        let from = row.map(|r| r.0);
                        let there = this
                            .panel_numbered(panel)
                            .is_some_and(|at| this.jump_to_row(at, to, from, AskedBy::Later, cx));
                        this.status =
                            (!there).then(|| "Refused: that message is not here any more".into());
                    }
                    Ok(Ok(LinkTarget::Room { room, event })) => {
                        let message = chat.map(|chat| this.chat_opens(chat, window, cx));
                        this.status = None;
                        this.show_room_later(account, room, window, cx);
                        this.go_to_linked(account, room, event, window, cx);
                        if let Some(message) = message {
                            this.carry(account, room, message, cx);
                        }
                    }
                    // The panel's question is answered for the panel's
                    // account, which has to be the one asked here.
                    Ok(Ok(LinkTarget::AskJoin | LinkTarget::AskChat { .. }))
                        if asked.is_some_and(|asked| !this.still_shows(asked.at, cx)) => {}
                    Ok(Ok(LinkTarget::AskJoin)) => this.ask_link(panel, LinkAsk::Join { href }, cx),
                    Ok(Ok(LinkTarget::AskChat { own })) => {
                        this.ask_link(panel, LinkAsk::Chat { href, own }, cx);
                    }
                    // It may be a room that takes requests to join.
                    Ok(Err(LinkError::JoinForbidden)) => {
                        let Some(stand) = stand else {
                            return;
                        };
                        let wish = Wish {
                            panel,
                            account,
                            place: Place::Link(href),
                            join_refused: true,
                            reason: String::new(),
                            from: From::Panel(Box::new(stand)),
                        };
                        this.ask_to_knock(wish, window, cx);
                    }
                    Ok(Err(e)) => this.status = Some(format!("Refused: {e}").into()),
                    Err(_gone) => {
                        this.status = Some("Refused: the account is not connected".into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows the person `href` names, which panel `panel` holds a link to, in
    /// the view `person::Open` shows a sender in (D714).
    pub(super) fn show_linked_person(
        &mut self,
        panel: u64,
        account: usize,
        href: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let (done, answer) = oneshot::channel();
        let command = Command::Links(LinkCommand::Person { href, done });
        if model.handle.command(command).is_err() {
            self.say("Refused: the account is not connected", cx);
            return;
        }
        let asked = self.panel_numbered(panel).map(|p| self.asked_at(p));
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.in_place(cx, |this, window, cx| match outcome {
                // The user went elsewhere while the answer was under way.
                Ok(Ok(_)) if !asked.is_some_and(|asked| this.still_asking(asked)) => {}
                Ok(Ok(user)) => {
                    this.status = None;
                    this.open_person((Some(panel), Some(user.0)), false, window, cx);
                    cx.notify();
                }
                Ok(Err(e)) => this.say(format!("Refused: {e}"), cx),
                Err(_gone) => this.say("Refused: the account is not connected", cx),
            });
        })
        .detach();
    }

    /// After the answer that a link, a search result or the unread place led
    /// to (`account`, `room`), open in the focused panel: selects
    /// the event it names where the room's timeline has loaded it, and
    /// opens it in an event panel beside the timeline where it has not
    /// (D68), as `timeline::GoToPinned` does.
    pub(super) fn go_to_linked(
        &mut self,
        account: usize,
        room: RoomKey,
        event: Option<LinkedEvent>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let at = self.layout.focused_panel();
        match event {
            None => {}
            Some(LinkedEvent::Row(row)) => {
                if self.select_key(at, row, AskedBy::Later, cx) {
                    self.readers.point_out(at.raw(), true);
                } else {
                    self.status = Some("Refused: that message is not here any more".into());
                }
            }
            Some(LinkedEvent::NotLoaded(key)) => {
                self.open_focused(at, account, room, FocusTarget::Link(key), window, cx);
            }
        }
    }
}

/// Whether following `href` shows a person (LA-12).
pub(super) fn names_a_person(href: &str) -> bool {
    MatrixUri::parse_link(href).is_some_and(|uri| link_shows(&uri) == LinkShows::Person)
}

#[cfg(test)]
mod tests {
    use kyubi_core::rich_text::{Rgb, Theme};

    use super::{BlockKind, DETAILS_LABEL, Fold, clear_text, prepare};

    const WHITE: Theme = Theme {
        background: Rgb {
            red: 255,
            green: 255,
            blue: 255,
        },
        high_contrast: false,
    };

    fn texts(html: &str) -> Vec<(String, usize)> {
        prepare(html, WHITE)
            .map_or_default(|p| p.blocks.into_iter().map(|b| (b.text, b.indent)).collect())
    }

    #[test]
    fn paragraphs_and_lists_become_blocks() {
        assert_eq!(
            texts("<p>one</p><ol start=\"3\"><li>a</li><li>b</li></ol><ul><li>c</li></ul>"),
            vec![
                ("one".to_owned(), 0),
                ("3. a".to_owned(), 1),
                ("4. b".to_owned(), 1),
                ("\u{2022} c".to_owned(), 1),
            ]
        );
    }

    /// Each cell of a table is a block with its place, a table inside a cell
    /// and what follows the last column stay in their cell, and as text a
    /// row is one line.
    #[test]
    fn a_table_keeps_the_place_of_each_cell() {
        type Place = Option<(u16, u16, bool)>;
        let places = |html: &str| -> Vec<(String, Place)> {
            let blocks = prepare(html, WHITE).map_or_default(|p| p.blocks);
            blocks
                .into_iter()
                .map(|b| (b.text, b.cell.map(|c| (c.row, c.column, c.header))))
                .collect()
        };
        let table = "<p>Beds</p><table><thead><tr><th>Bed</th><th>Who</th></tr></thead>\
                     <tbody><tr><td></td><td><b>Hana</b> waters</td></tr></tbody></table>after";
        assert_eq!(
            places(table),
            vec![
                ("Beds".to_owned(), None),
                ("Bed".to_owned(), Some((1, 0, true))),
                ("Who".to_owned(), Some((1, 1, true))),
                ("Hana waters".to_owned(), Some((2, 1, false))),
                ("after".to_owned(), None),
            ]
        );
        let rich = prepare(table, WHITE).expect("a table has text");
        assert_eq!(
            clear_text(&rich),
            "Beds\nBed \u{2502} Who\nHana waters\nafter"
        );
        assert_eq!(
            places(
                "<table><tr><td>a<table><tr><td>b</td><td>c</td></tr></table></td>\
                 <td><p>d</p><p>e</p></td></tr></table>"
            ),
            vec![
                ("a".to_owned(), Some((1, 0, false))),
                ("b \u{2502} c".to_owned(), Some((1, 0, false))),
                ("d".to_owned(), Some((1, 1, false))),
                ("e".to_owned(), Some((1, 1, false))),
            ]
        );
        let wide = format!("<table><tr>{}</tr></table>", "<td>x</td>".repeat(40));
        assert!(
            places(&wide)
                .iter()
                .all(|(_, cell)| cell.is_some_and(|(_, column, _)| column < super::MOST_COLUMNS))
        );
        let long = format!("<table>{}</table>", "<tr><td>x</td></tr>".repeat(600));
        let rows = places(&long);
        assert!(rows.iter().any(|(_, cell)| cell.is_none()));
        assert!(
            rows.iter()
                .flat_map(|(_, c)| c)
                .all(|c| c.0 <= super::MOST_ROWS)
        );
    }

    #[test]
    fn inline_text_stays_in_its_block() {
        assert_eq!(
            texts("a <b>bold</b> and <i>it</i><br>next"),
            vec![("a bold and it\nnext".to_owned(), 0)]
        );
    }

    #[test]
    fn a_matrix_link_is_found_with_its_range() {
        use super::clear_text;

        let rich = prepare(
            "see <a href=\"https://matrix.to/#/%23room:example.org\">the room</a>!",
            WHITE,
        )
        .expect("kept");
        assert_eq!(
            rich.links,
            vec!["https://matrix.to/#/%23room:example.org".to_owned()]
        );
        let block = rich.blocks.first().expect("one block");
        assert_eq!(block.links, vec![(4..16, 0)]);
        assert_eq!(block.pills, vec![4..16]);
        assert_eq!(block.text.get(4..16), Some("\u{a0}the room\u{a0}"));
        assert_eq!(clear_text(&rich), "see the room!");
    }

    /// A web address in plain text is a link, and every other character of
    /// the text is drawn as it came.
    #[test]
    fn an_address_in_plain_text_is_a_link() {
        use super::{clear_text, prepare_plain};

        let text = "\u{1f98a}  see (https://example.org/a_(b)),\n\n  or HTTP://example.org. \n";
        let rich = prepare_plain(text, WHITE).expect("kept");
        assert_eq!(clear_text(&rich), text);
        assert_eq!(
            rich.links,
            ["https://example.org/a_(b)", "HTTP://example.org"].map(ToOwned::to_owned)
        );
        let block = rich.blocks.first().expect("one block");
        let linked: Vec<&str> = block
            .links
            .iter()
            .filter_map(|(r, _)| block.text.get(r.clone()))
            .collect();
        assert_eq!(linked, rich.links);
        assert_eq!(block.pills.len(), 0);
    }

    /// In a formatted body the text outside links and code is looked
    /// through, and markup inside plain text is text.
    #[test]
    fn an_address_in_a_formatted_body_is_a_link() {
        use super::{clear_text, prepare_plain};

        let rich = prepare(
            "<p>https://a.example &amp; <a href=\"https://b.example\">https://c.example</a> \
             <code>https://d.example</code></p><blockquote>https://e.example</blockquote>",
            WHITE,
        )
        .expect("kept");
        assert_eq!(
            rich.links,
            [
                "https://a.example",
                "https://b.example",
                "https://e.example"
            ]
            .map(ToOwned::to_owned)
        );
        let text = "<b>x</b> &amp; https://a.example";
        let rich = prepare_plain(text, WHITE).expect("kept");
        assert_eq!(clear_text(&rich), text);
    }

    /// An address that names a user is a mention and reads as it was typed.
    #[test]
    fn a_typed_matrix_address_reads_as_typed() {
        use super::{clear_text, prepare_plain};

        let text = "ask https://matrix.to/#/@alice:example.org!";
        let rich = prepare_plain(text, WHITE).expect("kept");
        assert_eq!(clear_text(&rich), text);
        let block = rich.blocks.first().expect("one block");
        assert_eq!(block.pills.len(), 1);
    }

    /// A room or a user somebody typed is a pill that reads as it was typed
    /// and leads to the name's `matrix.to` link, and so does a `matrix:` URI
    /// to itself; in code they stay text (D269).
    #[test]
    fn a_typed_matrix_name_is_a_link() {
        use super::{clear_text, prepare_plain};

        let text = "@mika:example.org is in #garden:example.org, matrix:r/shed:example.org";
        let rich = prepare_plain(text, WHITE).expect("kept");
        assert_eq!(clear_text(&rich), text);
        assert_eq!(
            rich.links,
            [
                "https://matrix.to/#/@mika:example.org",
                "https://matrix.to/#/%23garden:example.org",
                "matrix:r/shed:example.org",
            ]
            .map(ToOwned::to_owned)
        );
        let block = rich.blocks.first().expect("one block");
        assert_eq!(block.pills.len(), 3);
        let rich = prepare(
            "<code>#garden:example.org</code> <b>#shed:example.org</b>",
            WHITE,
        )
        .expect("kept");
        assert_eq!(rich.links, ["https://matrix.to/#/%23shed:example.org"]);
    }

    /// An action's sender stands before its first line, whose stretches move
    /// with the text, and on a line of its own before anything else.
    #[test]
    fn an_action_leads_with_its_sender() {
        use super::{action_lead, clear_text};

        let lead = action_lead("Mika");
        let rich = prepare(
            "reads <a href=\"https://a.example\">this</a> <span data-mx-spoiler>now</span>",
            WHITE,
        )
        .expect("kept")
        .led(&lead);
        assert_eq!(clear_text(&rich), "* Mika reads this now");
        let block = rich.blocks.first().expect("one block");
        let at = |r: &std::ops::Range<usize>| block.text.get(r.clone());
        assert_eq!(block.actor.as_ref().and_then(at), Some("Mika"));
        assert_eq!(block.links.first().and_then(|(r, _)| at(r)), Some("this"));
        assert_eq!(block.spoilers.first().and_then(at), Some("now"));

        let quote = prepare("<blockquote>so</blockquote><p>nods</p>", WHITE)
            .expect("kept")
            .led(&lead);
        assert_eq!(clear_text(&quote), "* Mika \nso\nnods");
    }

    /// A link to a user reads `@Display Name`, whether or not its text has
    /// the sign, and the pill covers all of it.
    #[test]
    fn a_link_to_a_user_reads_as_a_mention() {
        use super::{clear_text, masked_text};

        for text in ["Alice Liddell", "@Alice Liddell", "<b>Alice</b> Liddell"] {
            let html = format!(
                "<ul><li><a href=\"https://matrix.to/#/@alice:example.org\">{text}</a>: hi</li></ul>"
            );
            let rich = prepare(&html, WHITE).expect("kept");
            let block = rich.blocks.first().expect("one block");
            assert_eq!(block.text, "\u{2022} \u{a0}@Alice Liddell\u{a0}: hi");
            assert_eq!(clear_text(&rich), "\u{2022} @Alice Liddell: hi");
            assert_eq!(masked_text(&rich), "\u{2022} @Alice Liddell: hi");
            let pill = block.pills.first().expect("one pill").clone();
            assert_eq!(
                block.text.get(pill.clone()),
                Some("\u{a0}@Alice Liddell\u{a0}")
            );
            assert_eq!(block.links, vec![(pill, 0)]);
        }
    }

    #[test]
    fn an_ordinary_link_is_found_after_a_matrix_link() {
        let rich = prepare(
            "<a href=\"https://matrix.to/#/@alice:example.org\">Alice</a> and <a href=\"https://example.org\">x</a>",
            WHITE,
        )
        .expect("kept");
        assert_eq!(
            rich.links,
            vec![
                "https://matrix.to/#/@alice:example.org".to_owned(),
                "https://example.org".to_owned()
            ]
        );
        let block = rich.blocks.first().expect("one block");
        assert_eq!(block.links, vec![(0..10, 0), (15..16, 1)]);
        assert_eq!(block.pills, vec![0..10]);
    }

    /// A custom emoji keeps one place in the text, which the picture is
    /// painted over, and is read out by its name. Where it has no picture its
    /// name stands there, and every stretch behind it moves along (D510).
    #[test]
    fn a_custom_emoji_has_a_place_or_its_name() {
        use super::{PLACE, clear_text};

        let emoji = |name: &str| {
            format!("<img data-mx-emoticon src=\"mxc://example.org/{name}\" alt=\":{name}:\">")
        };
        let (one, two) = (emoji("wave"), emoji("fox"));
        let link = "<a href=\"https://example.org\">x</a>";
        let html = format!("a {one}<b>b</b>{two}{link} <img src=\"mxc://a.example/b\" alt=\"c\">");
        let rich = prepare(&html, WHITE).expect("kept");
        assert_eq!(clear_text(&rich), "a :wave:b:fox:x [image: c]");
        let block = rich.blocks.first().expect("one block");
        assert_eq!(block.text, format!("a {PLACE}b{PLACE}x [image: c]"));
        let uris: Vec<&str> = block.pictures.iter().map(|p| &*p.uri).collect();
        assert_eq!(uris, ["mxc://example.org/wave", "mxc://example.org/fox"]);

        let start = |n: usize| block.pictures.get(n).expect("a picture").range.start;
        for (gone, text, bold, link, left) in [
            (
                vec![start(0)],
                format!("a :wave:b{PLACE}x [image: c]"),
                8..9,
                13..14,
                1,
            ),
            (
                vec![start(1)],
                format!("a {PLACE}b:fox:x [image: c]"),
                6..7,
                12..13,
                1,
            ),
            (
                vec![start(0), start(1)],
                "a :wave:b:fox:x [image: c]".to_owned(),
                8..9,
                14..15,
                0,
            ),
        ] {
            let block = block.with_names(&gone);
            assert_eq!(block.text, text);
            let bolds = block.styles.iter().map(|(range, _)| range.clone());
            assert!(
                bolds.clone().any(|range| range == bold),
                "{:?}",
                bolds.collect::<Vec<_>>()
            );
            assert_eq!(block.links, [(link, 0)]);
            assert_eq!(block.pictures.len(), left);
            for picture in &block.pictures {
                assert_eq!(block.text.get(picture.range.clone()), Some(PLACE));
            }
        }
    }

    /// A custom emoji in an action moves with its text, and its name leaves
    /// the sender where they stand (D266, D510).
    #[test]
    fn a_custom_emoji_in_an_action_keeps_its_place() {
        use super::{PLACE, clear_text};

        let html = "waves <img data-mx-emoticon src=\"mxc://example.org/a\" alt=\":fox:\"> off";
        let rich = prepare(html, WHITE).expect("kept").led("* Mika ");
        assert_eq!(clear_text(&rich), "* Mika waves :fox: off");
        let block = rich.blocks.first().expect("one block");
        let picture = block.pictures.first().expect("a picture").range.clone();
        assert_eq!(block.text.get(picture.clone()), Some(PLACE));
        let named = block.with_names(&[picture.start]);
        assert_eq!(named.text, "* Mika waves :fox: off");
        assert_eq!(named.actor.and_then(|r| named.text.get(r)), Some("Mika"));
    }

    #[test]
    fn a_rule_and_a_code_block_keep_their_kinds() {
        let rich = prepare("<pre><code>let x;</code></pre><hr>after", WHITE).expect("kept");
        let kinds: Vec<_> = rich.blocks.iter().map(|b| b.kind).collect();
        assert!(kinds == vec![BlockKind::Code, BlockKind::Rule, BlockKind::Text]);
    }

    /// The line breaks a client writes between tags draw nothing: a
    /// message laid out as paragraphs and lists gets no empty lines and no
    /// line that starts with a space (D136).
    #[test]
    fn line_breaks_between_tags_draw_nothing() {
        let html = "<p><strong>Title</strong></p>\n<p>Your accounts:</p>\n<ul>\n\
                    <li><code>one</code>: the first</li>\n<li>two,\n  wrapped</li>\n</ul>\n\
                    <p>a<br>\n  b </p>\n";
        assert_eq!(
            texts(html),
            vec![
                ("Title".to_owned(), 0),
                ("Your accounts:".to_owned(), 0),
                ("\u{2022} one: the first".to_owned(), 1),
                ("\u{2022} two, wrapped".to_owned(), 1),
                ("a\nb".to_owned(), 0),
            ]
        );
    }

    /// Every stretch, link and spoiler stays inside its block's text once
    /// the white space at the end is dropped.
    #[test]
    fn trimming_keeps_every_stretch_inside_the_text() {
        let html = "<p><a href=\"https://example.org\">x </a><span data-mx-spoiler> \n</span></p>";
        let rich = prepare(html, WHITE).expect("kept");
        for block in &rich.blocks {
            let len = block.text.len();
            assert!(
                block
                    .styles
                    .iter()
                    .all(|(r, _)| r.end <= len && !r.is_empty())
            );
            assert!(
                block
                    .links
                    .iter()
                    .all(|(r, _)| r.end <= len && !r.is_empty())
            );
            assert!(block.spoilers.iter().all(|r| r.end <= len && !r.is_empty()));
        }
        assert_eq!(texts(html), vec![("x".to_owned(), 0)]);
    }

    #[test]
    fn a_code_block_keeps_its_white_space_but_not_its_last_line_break() {
        let rich = prepare(
            "<pre><code class=\"language-rust\">fn x() {\n    1\n}\n</code></pre>",
            WHITE,
        )
        .expect("kept");
        let block = rich.blocks.first().expect("one block");
        assert!(block.kind == BlockKind::Code);
        assert_eq!(block.text, "fn x() {\n    1\n}");
        assert_eq!(block.language.as_deref(), Some("rust"));
        assert_ne!(block.syntax.len(), 0);
        assert!(block.syntax.iter().all(|(r, _)| r.end <= block.text.len()));
    }

    #[test]
    fn a_code_block_without_a_known_language_is_plain() {
        let rich = prepare("<pre><code>fn x() {}</code></pre>", WHITE).expect("kept");
        assert!(rich.blocks.iter().all(|b| b.syntax.is_empty()));
    }

    /// A `-# ` line is sent as a subscript that holds the whole line; it is
    /// drawn small. A subscript inside a line stays in its line.
    #[test]
    fn a_line_of_subscript_is_small_text() {
        let rich = prepare(
            "<p>big</p><sub data-md=\"-#\">small <b>bold</b></sub><p>H<sub>2</sub>O</p>",
            WHITE,
        )
        .expect("kept");
        let kinds: Vec<_> = rich
            .blocks
            .iter()
            .map(|b| (b.kind, b.text.as_str()))
            .collect();
        assert!(
            kinds
                == vec![
                    (BlockKind::Text, "big"),
                    (BlockKind::Small, "small bold"),
                    (BlockKind::Text, "H2O"),
                ]
        );
    }

    /// The text of each block of `html` with where it stands among the
    /// message's `details`.
    fn folds(html: &str) -> (Vec<(String, Fold)>, usize) {
        let rich = prepare(html, WHITE).expect("kept");
        let blocks = rich
            .blocks
            .iter()
            .map(|b| (b.text.clone(), b.fold.clone()))
            .collect();
        (blocks, rich.details)
    }

    fn fold(inside: &[usize], summary: Option<usize>) -> Fold {
        Fold {
            inside: inside.to_vec(),
            summary,
        }
    }

    /// A `details`' summary is its own line, outside what it folds, and
    /// what follows it is inside; what is after the `details` is not
    /// (D139).
    #[test]
    fn a_summary_folds_what_its_details_holds() {
        let (blocks, count) = folds(
            "<p>before</p><details><summary>More</summary><p>one</p>two</details><p>after</p>",
        );
        assert_eq!(count, 1);
        assert_eq!(
            blocks,
            vec![
                ("before".to_owned(), fold(&[], None)),
                ("More".to_owned(), fold(&[], Some(0))),
                ("one".to_owned(), fold(&[0], None)),
                ("two".to_owned(), fold(&[0], None)),
                ("after".to_owned(), fold(&[], None)),
            ]
        );
    }

    /// A `details` with no `summary` shows "Details" where it begins, as a
    /// browser does; a nested one is inside its parent, and its summary
    /// too.
    #[test]
    fn a_details_without_a_summary_is_labelled_and_nesting_is_kept() {
        let (blocks, count) =
            folds("<details><summary>Outer</summary><details><p>inner</p></details></details>");
        assert_eq!(count, 2);
        assert_eq!(
            blocks,
            vec![
                ("Outer".to_owned(), fold(&[], Some(0))),
                (DETAILS_LABEL.to_owned(), fold(&[0], Some(1))),
                ("inner".to_owned(), fold(&[0, 1], None)),
            ]
        );
    }

    /// What a summary holds stays in sight around a `details` inside it,
    /// which folds its own content alone (B1068).
    #[test]
    fn a_details_in_a_summary_folds_its_own() {
        let inner = "<details><summary>Inner</summary>one</details>";
        let (blocks, _) = folds(&format!(
            "<details><summary>Outer{inner}more</summary>two</details>"
        ));
        assert_eq!(
            blocks,
            vec![
                ("Outer".to_owned(), fold(&[], Some(0))),
                ("Inner".to_owned(), fold(&[], Some(1))),
                ("one".to_owned(), fold(&[1], None)),
                ("more".to_owned(), fold(&[], Some(0))),
                ("two".to_owned(), fold(&[0], None)),
            ]
        );
    }

    /// Line breaks between the tags of a `details` draw nothing (D136), and
    /// a summary with inline styles keeps them.
    #[test]
    fn a_details_lays_out_as_html_does() {
        let (blocks, _) = folds(
            "<details>\n  <summary><b>Log</b></summary>\n  <pre><code>a\nb\n</code></pre>\n</details>",
        );
        assert_eq!(
            blocks,
            vec![
                ("Log".to_owned(), fold(&[], Some(0))),
                ("a\nb".to_owned(), fold(&[0], None)),
            ]
        );
    }

    #[test]
    fn nothing_kept_falls_back_to_the_body() {
        assert!(prepare("<mx-reply>quoted</mx-reply>", WHITE).is_none());
    }

    /// "A spoiler nested that deep stays one and its text is never flattened
    /// out of it" (2026-12-19): in elements far past the limit of 32, in a
    /// spoiler inside spoilers, and round blocks of every kind, the label,
    /// the snapshot and a quote read "(spoiler)", and the text shows once
    /// it is revealed.
    #[test]
    fn a_spoiler_hides_its_text_however_it_is_nested() {
        use super::{clear_text, masked_text, may_hold_spoiler};

        let spoiler = |inner: &str| format!("<span data-mx-spoiler>{inner}</span>");
        let within = |tag: &str, depth: usize, inner: &str| {
            let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
            format!("{}{inner}{}", open.repeat(depth), close.repeat(depth))
        };
        let mut bodies = Vec::new();
        for tag in ["b", "div", "blockquote", "sup", "x-unknown"] {
            for depth in [1, 30, 31, 32, 33, 40, 200] {
                bodies.push(within(tag, depth, &spoiler("the butler")));
                bodies.push(spoiler(&within(tag, depth, "the butler")));
                let twice = within(tag, depth, &spoiler("the butler"));
                bodies.push(spoiler(&twice));
            }
        }
        bodies.extend(
            [
                "<p>the butler</p>",
                "<h1>the</h1><p>butler</p>",
                "<ul><li>the<ol><li>butler</li></ol></li></ul>",
                "<pre><code class=\"language-rust\">the butler</code></pre>",
                "<table><tr><th>the</th><td>butler</td></tr></table>",
                "<details><summary>the</summary>butler</details>",
                "<a href=\"https://example.org/\">the butler</a>",
                "<svg><text>the butler</text></svg>",
            ]
            .map(spoiler),
        );
        for html in bodies {
            let rich = prepare(&html, WHITE).expect("a spoiler with text is kept");
            let masked = masked_text(&rich);
            assert!(masked.contains("(spoiler)"), "{html}: {masked}");
            assert!(!masked.contains("the"), "{html}: {masked}");
            assert!(!masked.contains("butler"), "{html}: {masked}");
            assert!(clear_text(&rich).contains("butler"), "{html}");
            assert!(may_hold_spoiler(&html));
        }
    }

    /// A body that leaves nothing to read or see counts as none, so the row
    /// shows `body`; a rule or an image of the homeserver is something.
    #[test]
    fn a_body_with_nothing_to_show_is_none() {
        for html in [
            "",
            " \n ",
            "<p></p>",
            "<p> </p>",
            "<br>",
            "<p><br></p>",
            "<ul><li></li></ul>",
            "<blockquote><p>\n</p></blockquote>",
            "<p><img src=\"https://example.org/a.png\"></p>",
            "<b><i></i></b>",
            "<a href=\"https://example.org/\"></a>",
            "<style>p{}</style>",
            "<!-- a -->",
            "<span data-mx-spoiler></span>",
        ] {
            assert!(prepare(html, WHITE).is_none(), "{html}");
        }
        for html in ["<hr>", "<img src=\"mxc://example.org/a\">", "<p>.</p>"] {
            assert!(prepare(html, WHITE).is_some(), "{html}");
        }
    }

    /// The sanitizer's corpus through the step that draws it: every link
    /// and spoiler stretch lies within its block's text, on character
    /// boundaries, and names a link the body holds.
    #[test]
    fn the_corpus_prepares_within_its_text() {
        for case in crate::html::corpus::cases() {
            let Some(rich) = prepare(&case.html, WHITE) else {
                continue;
            };
            for block in &rich.blocks {
                let inside = |r: &std::ops::Range<usize>| {
                    r.start < r.end
                        && block.text.is_char_boundary(r.start)
                        && block.text.is_char_boundary(r.end)
                };
                for (range, place) in &block.links {
                    assert!(inside(range), "{}: a link outside its text", case.name);
                    assert!(*place < rich.links.len(), "{}: no such link", case.name);
                }
                for range in &block.spoilers {
                    assert!(inside(range), "{}: a spoiler outside its text", case.name);
                }
            }
        }
    }

    /// What the generic fallback shows of a formatted `m.text`: the text
    /// the sanitizer keeps, with each spoiler masked, or in the clear once
    /// revealed, and what it drops left out; a placeholder until the parse
    /// is in and when it keeps nothing, revealed or not; never the markup.
    #[test]
    fn the_fallback_shows_what_the_sanitizer_keeps() {
        use std::sync::Arc;

        use super::{FORMATTED_EMPTY_TEXT, FORMATTED_PENDING_TEXT, Slot, formatted_text};

        let parsed = |html: &str| Some(Slot::Done(prepare(html, WHITE).map(Arc::new)));
        assert_eq!(
            formatted_text(parsed("<b>a &amp; b</b> &lt;c&gt;"), false),
            "a & b <c>"
        );
        let html = "<p>it was <span data-mx-spoiler>the butler</span></p><script>x()</script>";
        assert_eq!(formatted_text(parsed(html), false), "it was (spoiler)");
        assert_eq!(formatted_text(parsed(html), true), "it was the butler");
        for revealed in [false, true] {
            assert_eq!(
                formatted_text(parsed("<script>x()</script>"), revealed),
                FORMATTED_EMPTY_TEXT
            );
            assert_eq!(
                formatted_text(Some(Slot::Pending), revealed),
                FORMATTED_PENDING_TEXT
            );
            assert_eq!(formatted_text(None, revealed), FORMATTED_PENDING_TEXT);
        }
    }

    /// A spoiler's text is one stretch, beside the text around it, and a
    /// body without one has none.
    /// A masked body reads each spoiler as the mask, and a view without
    /// rich text shows the placeholder for any body that names a spoiler,
    /// in any case, and `body` for every other.
    #[test]
    fn a_spoiler_s_text_is_masked_or_left_out() {
        use std::sync::Arc;

        use kyubi_matrix::account::rows::{
            RowContent, RowKey, RowSource, SendState, SentAs, Shield, TimelineRow,
        };

        use super::{SPOILER_PENDING_TEXT, masked_text, plain_body, spoiler_free};

        let rich = prepare(
            "<p>the end: <span data-mx-spoiler=\"\">he was dead</span>!</p><p>more</p>",
            WHITE,
        )
        .expect("kept");
        assert_eq!(masked_text(&rich), "the end: (spoiler)!\nmore");
        let row = |html: Option<&str>| TimelineRow {
            key: RowKey(1),
            sender: None,
            sender_name: "Carol".to_owned(),
            sender_id: None,
            own: false,
            send_state: SendState::Remote,
            content: RowContent::Message {
                body: "the end: he was dead".to_owned(),
                sent_as: SentAs::Text,
            },
            pool: None,
            source: Some(Arc::new(RowSource {
                original: None,
                latest_edit: None,
                encrypted: false,
                shield: Shield::None,
                shared: None,
                html: html.map(Arc::from),
                caption_html: None,
                addressed: None,
                image: None,
                file: None,
                utd: None,
                replaces: kyubi_matrix::account::edits::Replaces::Nothing,
                unsent: None,
                emoji: Arc::default(),
            })),
            pooled_html: None,
            fallback: None,
            poll: None,
            thread: None,
            pinned: false,
            time: None,
            face: kyubi_matrix::account::avatars::Face::default(),
            mention: false,
            everyone: false,
            edited: false,
            reply: None,
            reactions: Vec::new(),
            readers: Vec::new(),
        };
        let body = "the end: he was dead";
        for html in [
            "<span data-mx-spoiler>he was dead</span>",
            "<SPAN DATA-MX-SPOILER=\"why\">he was dead</SPAN>",
        ] {
            assert_eq!(plain_body(&row(Some(html)), body), SPOILER_PENDING_TEXT);
        }
        assert_eq!(plain_body(&row(Some("<b>he was dead</b>")), body), body);
        assert_eq!(plain_body(&row(None), body), body);
        assert_eq!(
            spoiler_free(Some("<span data-mx-spoiler>he was dead</span>"), body),
            SPOILER_PENDING_TEXT
        );
        assert_eq!(spoiler_free(Some("<b>he was dead</b>"), body), body);
        assert_eq!(spoiler_free(None, body), body);
    }

    /// What the `>` quote takes of a message: the parsed text with each
    /// spoiler masked, the placeholder while the body is not parsed or
    /// when the sanitizer kept nothing, and `body` only for a message
    /// whose formatted body holds no spoiler.
    #[test]
    fn a_quote_masks_a_spoiler_or_leaves_it_out() {
        use std::sync::Arc;

        use super::{SPOILER_PENDING_TEXT, Slot, masked};

        let body = "the end: he was dead";
        let html: Arc<str> = Arc::from("<p>the end: <span data-mx-spoiler>he was dead</span></p>");
        let rich = Arc::new(prepare(&html, WHITE).expect("kept"));
        let parsed = masked(Some(&html), body, |_| {
            Some(Slot::Done(Some(Arc::clone(&rich))))
        });
        assert_eq!(parsed, "the end: (spoiler)");
        for slot in [None, Some(Slot::Pending), Some(Slot::Done(None))] {
            assert_eq!(masked(Some(&html), body, |_| slot), SPOILER_PENDING_TEXT);
        }
        let plain: Arc<str> = Arc::from("<b>he was dead</b>");
        assert_eq!(masked(Some(&plain), body, |_| None), body);
        assert_eq!(masked(None, body, |_| None), body);
    }

    /// A media message's formatted caption is read as a text message's
    /// formatted body is (D136): once parsed, a timeline panel's text and a
    /// quote mask its spoilers, and until then, and in a view that cannot
    /// reveal them, the placeholder stands in; a caption with no spoiler
    /// shows as it is.
    #[test]
    fn a_caption_is_masked_as_a_formatted_body_is() {
        use std::sync::Arc;

        use kyubi_matrix::account::rows::{
            RowContent, RowKey, RowSource, SendState, SentAs, Shield, TimelineRow,
        };

        use super::{SPOILER_PENDING_TEXT, Slot, masked_row, plain_body};

        let caption = "the end: he was dead";
        let source = |caption_html: &str| RowSource {
            original: None,
            latest_edit: None,
            encrypted: false,
            shield: Shield::None,
            shared: None,
            html: None,
            caption_html: Some(Arc::from(caption_html)),
            addressed: None,
            image: None,
            file: None,
            utd: None,
            replaces: kyubi_matrix::account::edits::Replaces::Nothing,
            unsent: None,
            emoji: Arc::default(),
        };
        let row = |source: RowSource| TimelineRow {
            key: RowKey(1),
            sender: None,
            sender_name: "Carol".to_owned(),
            sender_id: None,
            own: false,
            send_state: SendState::Remote,
            content: RowContent::Message {
                body: caption.to_owned(),
                sent_as: SentAs::Text,
            },
            pool: None,
            source: Some(Arc::new(source)),
            pooled_html: None,
            fallback: None,
            poll: None,
            thread: None,
            pinned: false,
            time: None,
            face: kyubi_matrix::account::avatars::Face::default(),
            mention: false,
            everyone: false,
            edited: false,
            reply: None,
            reactions: Vec::new(),
            readers: Vec::new(),
        };
        let spoiler = row(source("the end: <span data-mx-spoiler>he was dead</span>"));
        let rich = Arc::new(
            prepare("the end: <span data-mx-spoiler>he was dead</span>", WHITE).expect("kept"),
        );
        assert_eq!(
            masked_row(&spoiler, caption, |_| Some(Slot::Done(Some(rich)))),
            "the end: (spoiler)"
        );
        assert_eq!(
            masked_row(&spoiler, caption, |_| None),
            SPOILER_PENDING_TEXT
        );
        assert_eq!(plain_body(&spoiler, caption), SPOILER_PENDING_TEXT);
        let plain = row(source("the end: <b>he was dead</b>"));
        assert_eq!(masked_row(&plain, caption, |_| None), caption);
        assert_eq!(plain_body(&plain, caption), caption);
    }

    /// Under a high-contrast theme a masked spoiler shows its label, and not
    /// how long its text is; what is around it keeps its styles and links,
    /// and a link inside it is gone until the spoiler is revealed (D400).
    #[test]
    fn a_high_contrast_theme_labels_its_spoilers() {
        let html = "a <b>bold</b> <span data-mx-spoiler>he <a href=\"https://in.example\">was\
                    </a> dead</span> and <a href=\"https://out.example\">out</a>\
                    <p>no secret</p>";
        let high = Theme {
            high_contrast: true,
            ..WHITE
        };
        let plain = prepare(html, WHITE).expect("kept");
        assert!(plain.labelled.is_none());
        let rich = prepare(html, high).expect("kept");
        let texts = |blocks: &[super::Block]| -> Vec<String> {
            blocks.iter().map(|b| b.text.clone()).collect()
        };
        assert_eq!(texts(rich.drawn(true)), texts(&plain.blocks));
        let masked = rich.drawn(false);
        let label = super::SPOILER_LABEL;
        assert_eq!(
            texts(masked),
            [format!("a bold {label} and out"), "no secret".to_owned()]
        );
        let block = &masked[0];
        let over = |r: &std::ops::Range<usize>| block.text.get(r.clone()).unwrap_or_default();
        assert_eq!(block.spoilers.iter().map(over).collect::<Vec<_>>(), [label]);
        assert_eq!(
            block
                .links
                .iter()
                .map(|(r, place)| (over(r), *place))
                .collect::<Vec<_>>(),
            [("out", 1)]
        );
        let bold: Vec<&str> = block
            .styles
            .iter()
            .filter(|(_, s)| s.bold)
            .map(|(r, _)| over(r))
            .collect();
        assert_eq!(bold, ["bold"]);
        // The styles are in the text's order and none lies over another.
        assert!(block.styles.windows(2).all(|w| w[0].0.end <= w[1].0.start));
        let whole = 0..block.text.len();
        assert_eq!(
            rich.said(0, None, &whole, false),
            "a bold (spoiler) and out"
        );
        assert_eq!(
            rich.said(0, None, &(0..plain.blocks[0].text.len()), true),
            "a bold he was dead and out"
        );
    }

    /// A high-contrast theme drops the colours a sender chose.
    #[test]
    fn a_high_contrast_theme_drops_a_messages_colours() {
        let html = "<span data-mx-color=\"#8a1c1c\">red</span>";
        let coloured = |high_contrast| {
            let theme = Theme {
                high_contrast,
                ..WHITE
            };
            let rich = prepare(html, theme).expect("kept");
            rich.blocks[0]
                .styles
                .iter()
                .any(|(_, s)| s.colour.is_some())
        };
        assert!(coloured(false));
        assert!(!coloured(true));
    }

    #[test]
    fn a_spoiler_is_a_stretch_of_its_block() {
        let rich = prepare(
            "the end: <span data-mx-spoiler=\"\">he <b>was</b> dead</span>!",
            WHITE,
        )
        .expect("kept");
        assert!(rich.has_spoilers());
        let block = rich.blocks.first().expect("one block");
        assert_eq!(block.spoilers.len(), 1);
        let stretch = block.spoilers.first().expect("one stretch").clone();
        assert_eq!(block.text.get(stretch), Some("he was dead"));
        assert!(!prepare("<b>plain</b>", WHITE).expect("kept").has_spoilers());
    }
}
