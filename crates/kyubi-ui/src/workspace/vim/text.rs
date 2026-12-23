// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A draft as `kyubi_core::vim` takes it: cells for what is drawn as one
//! character, a mention among them, and back. What an edit of the core's
//! says in cells is made here of the draft's own text and tokens, so that a
//! mention moved, deleted and put again is still one.

use std::ops::Range;

use gpui_base::input::{InlineToken, InputContent};
use kyubi_core::vim::{Cell, Edit, Piece, Span};
use unicode_segmentation::UnicodeSegmentation as _;

/// The kinds of cells of the word motions (VI-5 names the first two).
const BLANK: u8 = 0;
const PUNCTUATION: u8 = 1;
const WORD: u8 = 2;
const HAN: u8 = 3;
const HIRAGANA: u8 = 4;
const KATAKANA: u8 = 5;
const HANGUL: u8 = 6;
const EMOJI: u8 = 7;
const MENTION: u8 = 8;

/// The kind of `cluster`, one character as it is drawn.
fn class(cluster: &str) -> u8 {
    let Some(c) = cluster.chars().next() else {
        return BLANK;
    };
    match c {
        _ if c.is_whitespace() => BLANK,
        // A digit in a frame, and a sign asked for as a picture.
        _ if cluster.contains(['\u{20e3}', '\u{fe0f}']) => EMOJI,
        '\u{2600}'..='\u{27bf}' | '\u{1f000}'..='\u{1faff}' => EMOJI,
        '\u{3041}'..='\u{309f}' => HIRAGANA,
        '\u{30a1}'..='\u{30fa}'
        | '\u{30fc}'..='\u{30ff}'
        | '\u{31f0}'..='\u{31ff}'
        | '\u{ff66}'..='\u{ff9f}' => KATAKANA,
        '\u{1100}'..='\u{11ff}'
        | '\u{3131}'..='\u{318e}'
        | '\u{a960}'..='\u{a97f}'
        | '\u{ac00}'..='\u{d7ff}' => HANGUL,
        '\u{2e80}'..='\u{2fdf}'
        | '\u{3005}'..='\u{3007}'
        | '\u{3400}'..='\u{4dbf}'
        | '\u{4e00}'..='\u{9fff}'
        | '\u{f900}'..='\u{faff}'
        | '\u{20000}'..='\u{3ffff}' => HAN,
        '_' => WORD,
        _ if c.is_alphanumeric() => WORD,
        _ => PUNCTUATION,
    }
}

/// A draft with its cells.
#[derive(Clone, Debug)]
pub(super) struct Text {
    content: InputContent,
    cells: Vec<Cell>,
    /// Where each cell begins, in bytes, and last where the text ends.
    starts: Vec<usize>,
}

impl PartialEq for Text {
    fn eq(&self, other: &Self) -> bool {
        self.content == other.content
    }
}

impl Default for Text {
    fn default() -> Self {
        Self::new(InputContent::new(""))
    }
}

impl Text {
    pub(super) fn new(content: InputContent) -> Self {
        let text = content.text().clone();
        let mut cells = Vec::new();
        let mut starts = Vec::new();
        let mut plain = |range: Range<usize>| {
            let part = text.get(range.clone()).unwrap_or_default();
            for (at, cluster) in part.grapheme_indices(true) {
                starts.push(range.start + at);
                cells.push(Cell {
                    ch: if cluster.contains('\n') {
                        '\n'
                    } else {
                        cluster.chars().next().unwrap_or(' ')
                    },
                    class: class(cluster),
                });
            }
        };
        let mut done = 0;
        let mut mentions = Vec::new();
        for span in content.tokens() {
            let range = span.range();
            plain(done..range.start);
            // Its first character is no blank and no break for the core,
            // whatever name it holds.
            mentions.push(range.start);
            plain(range.start..range.start);
            done = range.end;
        }
        plain(done..text.len());
        for start in mentions {
            let at = starts.partition_point(|s| *s < start);
            starts.insert(at, start);
            cells.insert(
                at,
                Cell {
                    ch: '@',
                    class: MENTION,
                },
            );
        }
        starts.push(text.len());
        Self {
            content,
            cells,
            starts,
        }
    }

    pub(super) fn content(&self) -> &InputContent {
        &self.content
    }

    pub(super) fn cells(&self) -> &[Cell] {
        &self.cells
    }

    /// Where cell `at` begins, in bytes; the text's end past the last.
    pub(super) fn byte(&self, at: usize) -> usize {
        self.starts
            .get(at)
            .copied()
            .unwrap_or_else(|| self.content.text().len())
    }

    /// The cell byte `byte` is in.
    pub(super) fn cell(&self, byte: usize) -> usize {
        self.starts
            .partition_point(|start| *start <= byte)
            .saturating_sub(1)
    }

    /// The bytes of cells `from` up to `to`.
    pub(super) fn bytes(&self, from: usize, to: usize) -> Range<usize> {
        self.byte(from)..self.byte(to)
    }

    /// The text of cell `at`, and the mention it is.
    fn at(&self, at: usize) -> (&str, Option<&InlineToken>) {
        let range = self.bytes(at, at + 1);
        let tokens = self.content.tokens();
        let token = tokens
            .iter()
            .find(|span| span.range() == range)
            .map(gpui_base::input::InlineTokenSpan::token);
        (self.content.text().get(range).unwrap_or_default(), token)
    }

    /// What `span` holds, with its mentions.
    pub(super) fn part(&self, span: Span) -> InputContent {
        let mut part = Builder::default();
        for at in span.from..span.to {
            part.push(self.at(at));
        }
        part.done()
    }

    /// The text after `edit`, whose register is `put`.
    pub(super) fn edited(&self, edit: &Edit, put: &Self) -> Self {
        let mut made = Builder::default();
        for at in 0..edit.from.min(self.cells.len()) {
            made.push(self.at(at));
        }
        for piece in &edit.with {
            match *piece {
                Piece::Old(at) => made.push(self.at(at)),
                Piece::Lower(at) => made.push_cased(self.at(at), Case::Lower),
                Piece::Upper(at) => made.push_cased(self.at(at), Case::Upper),
                Piece::Swap(at) => made.push_cased(self.at(at), Case::Other),
                Piece::New(ch) => made.push((ch.encode_utf8(&mut [0; 4]), None)),
                Piece::Put(at) => made.push(put.at(at)),
            }
        }
        for at in edit.to..self.cells.len() {
            made.push(self.at(at));
        }
        Self::new(made.done())
    }

    /// The text with `typed` put before cell `at`.
    pub(super) fn with(&self, at: usize, typed: &Self) -> Self {
        let edit = Edit {
            from: at,
            to: at,
            with: (0..typed.cells.len()).map(Piece::Put).collect(),
        };
        self.edited(&edit, typed)
    }
}

/// Which case a character is brought to.
#[derive(Clone, Copy)]
enum Case {
    Lower,
    Upper,
    /// The one it does not have.
    Other,
}

/// A text put together from cells.
#[derive(Default)]
struct Builder {
    text: String,
    mentions: Vec<(Range<usize>, InlineToken)>,
}

impl Builder {
    fn push(&mut self, (text, mention): (&str, Option<&InlineToken>)) {
        let from = self.text.len();
        self.text.push_str(text);
        if let Some(token) = mention {
            self.mentions.push((from..self.text.len(), token.clone()));
        }
    }

    /// As [`Self::push`], in the other case. A mention keeps its name, and so
    /// does a letter whose other case is more than one character (`ß`), since
    /// the core counts one cell for it.
    fn push_cased(&mut self, (text, mention): (&str, Option<&InlineToken>), case: Case) {
        if mention.is_some() {
            return self.push((text, mention));
        }
        let lower = match case {
            Case::Lower => true,
            Case::Upper => false,
            Case::Other => text.chars().any(char::is_uppercase),
        };
        let cased = if lower {
            text.to_lowercase()
        } else {
            text.to_uppercase()
        };
        if cased.graphemes(true).count() == 1 {
            self.push((&cased, None));
        } else {
            self.push((text, None));
        }
    }

    fn done(self) -> InputContent {
        let mut content = InputContent::new(self.text);
        for (range, token) in self.mentions {
            // One the field does not take stays as text.
            if let Ok(with) = content.clone().with_token(range, token) {
                content = with;
            }
        }
        content
    }
}
