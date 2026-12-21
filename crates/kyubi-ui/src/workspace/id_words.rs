// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where a text whose identifiers never break may wrap (D130): its lines,
//! the words in each line, and the parts of a word, as byte ranges of the
//! text. `id_draw::wrapped` lays each word out as one box, so the text
//! wraps between words only.
//!
//! EX-2 (text shaping: line breaking): this decides only where drawn text
//! may break, over byte ranges and no other crate. Kani did not finish
//! on its strings, so a unit test checks every short text exhaustively
//! instead (D109; testing-and-automation.md §9).

use std::ops::Range;

/// An identifier's localpart with its sigil, and its server part from the
/// colon on: the first gives way in a narrow line, and the second, which a
/// look-alike on another server changes, stays whole (D123, D125). An
/// identifier with no colon after its sigil is all localpart.
pub(crate) fn id_halves(id: &str) -> (&str, &str) {
    match id.get(1..).and_then(|rest| rest.find(':')) {
        // The colon is ASCII, so the place before it is a boundary.
        Some(at) => id.split_at(at + 1),
        None => (id, ""),
    }
}

/// A part of a word of a wrapped text: plain text, or an identifier,
/// parted where its server part starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    /// Text outside identifiers.
    Plain(Range<usize>),
    /// An identifier: its localpart, which gives way when the identifier
    /// is wider than a line, and its server part, which never does (D125).
    Id {
        /// The localpart, with the sigil.
        local: Range<usize>,
        /// The server part, from the colon.
        server: Range<usize>,
    },
}

/// The lines of `text`, each the words it may wrap between. `ids` are the
/// identifiers' byte ranges in `text`, in order, without overlaps. A word
/// runs up to the next place where whitespace is followed by anything
/// else, outside every identifier, and holds the whitespace it ends in. A
/// line ends at a line feed outside every identifier, which no word
/// holds. So the text wraps only between words, and an identifier, with
/// any punctuation that clings to it, never breaks.
pub(crate) fn words(text: &str, ids: &[Range<usize>]) -> Vec<Vec<Range<usize>>> {
    let within = |at: usize| ids.iter().any(|id| id.start < at && at < id.end);
    let on = |at: usize| ids.iter().any(|id| id.start <= at && at < id.end);
    let mut lines = Vec::new();
    let mut words = Vec::new();
    let mut start = 0;
    let mut after_space = false;
    for (at, c) in text.char_indices() {
        if c == '\n' && !on(at) {
            if start < at {
                words.push(start..at);
            }
            lines.push(std::mem::take(&mut words));
            start = at + 1;
            after_space = false;
            continue;
        }
        let space = c.is_whitespace() && !on(at);
        if !space && after_space && !within(at) && start < at {
            words.push(start..at);
            start = at;
        }
        after_space = space;
    }
    if start < text.len() {
        words.push(start..text.len());
    }
    lines.push(words);
    lines
}

/// The parts of the word at `word` in `text`: each identifier of `ids`
/// that lies in it, parted at [`id_halves`], and the plain text around.
pub(crate) fn parts(text: &str, ids: &[Range<usize>], word: &Range<usize>) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut from = word.start;
    for id in ids
        .iter()
        .filter(|id| word.start <= id.start && id.end <= word.end)
    {
        if from < id.start {
            parts.push(Part::Plain(from..id.start));
        }
        let local = text
            .get(id.clone())
            .map_or(0, |drawn| id_halves(drawn).0.len());
        parts.push(Part::Id {
            local: id.start..id.start + local,
            server: id.start + local..id.end,
        });
        from = id.end;
    }
    if from < word.end {
        parts.push(Part::Plain(from..word.end));
    }
    parts
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use super::{Part, parts, words};

    /// The alphabet the exhaustive test builds texts from: a letter, a
    /// two-byte letter, a space, a tab, an ideographic space, a line feed,
    /// a colon and an at sign.
    const ALPHABET: [char; 8] = ['a', '\u{e9}', ' ', '\t', '\u{3000}', '\n', ':', '@'];

    /// The words of `text` with one identifier at `id`, checked: the
    /// words of the lines cover the text in order, with one line feed
    /// between two lines and nothing else left out; a word after the first
    /// of its line starts after whitespace; no word starts or ends
    /// strictly inside the identifier; and the parts of each word cover it
    /// in order, an identifier's halves meeting.
    fn check(text: &str, id: &Range<usize>) {
        let ids = std::slice::from_ref(id);
        let case = format!("{text:?} with {id:?}");
        let mut at = 0;
        for (n, line) in words(text, ids).iter().enumerate() {
            if n > 0 {
                assert_eq!(text.as_bytes().get(at), Some(&b'\n'), "{case}");
                at += 1;
            }
            for (w, word) in line.iter().enumerate() {
                assert!(word.start == at && word.start < word.end, "{case}");
                if w > 0 {
                    let before = text.get(..word.start).and_then(|t| t.chars().next_back());
                    assert!(before.is_some_and(char::is_whitespace), "{case}");
                }
                for edge in [word.start, word.end] {
                    assert!(!(id.start < edge && edge < id.end), "{case}");
                }
                let mut from = word.start;
                for part in parts(text, ids, word) {
                    let range = match part {
                        Part::Plain(range) => range,
                        Part::Id { local, server } => {
                            assert_eq!(local.end, server.start, "{case}");
                            local.start..server.end
                        }
                    };
                    assert!(range.start == from && range.start <= range.end, "{case}");
                    from = range.end;
                }
                assert_eq!(from, word.end, "{case}");
                at = word.end;
            }
        }
        assert_eq!(at, text.len(), "{case}");
    }

    /// D130, exhaustively in place of a Kani harness, which lost its runner
    /// on these strings (testing-and-automation.md §9): every text of up
    /// to five characters of [`ALPHABET`], with one identifier at every
    /// pair of character boundaries, splits into words as [`check`] says.
    #[test]
    fn words_cover_the_text_and_never_cut_an_identifier() {
        let mut cases = 0_u32;
        for len in 0..=5_u32 {
            for mut n in 0..8_usize.pow(len) {
                let mut text = String::new();
                for _ in 0..len {
                    text.extend(ALPHABET.get(n % 8));
                    n /= 8;
                }
                let bounds: Vec<usize> = text
                    .char_indices()
                    .map(|(at, _)| at)
                    .chain(std::iter::once(text.len()))
                    .collect();
                for (a, start) in bounds.iter().enumerate() {
                    for end in bounds.iter().skip(a) {
                        check(&text, &(*start..*end));
                        cases += 1;
                    }
                }
            }
        }
        assert!(cases > 500_000, "{cases}");
    }
}
