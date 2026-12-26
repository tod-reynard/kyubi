// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::sums`, which says which commas a sum may
//! hold, which `in` is the inch and where the amount of a conversion ends
//! (component 164 of verification.md, SU-1 to SU-7; D77).
//!
//! Written by the session that built `/calculate` and `/convert`, which wrote
//! neither the spec nor the proof, from D464, D465 and the prose of section
//! 164. A text is cut into tokens here and judged by the tokens beside each
//! other, where the core walks over bytes. That the library then reads what
//! is meant is tested in `workspace/sums.rs`. Tested here, verified in
//! `kyubi-core`.

use kyubi_core::sums::{Asked, Edit, Put, Spelled, asked, spelled};
use proptest::prelude::*;

/// A piece of a text, and where it stands.
#[derive(Clone, Copy, Debug)]
struct Token<'a> {
    text: &'a str,
    start: usize,
    /// Whether a digit stands right behind it.
    before_digit: bool,
}

impl<'a> Token<'a> {
    const fn end(&self) -> usize {
        self.start + self.text.len()
    }

    fn first(&self) -> char {
        self.text.chars().next().unwrap_or(' ')
    }

    /// The text of a word that may be one of those the design names.
    fn word(&self) -> Option<&'a str> {
        (is_letter(self.first()) && !self.before_digit).then_some(self.text)
    }

    fn is(&self, word: &str) -> bool {
        self.word() == Some(word)
    }
}

const fn is_letter(sign: char) -> bool {
    sign.is_ascii_alphabetic() || sign == '_' || !sign.is_ascii()
}

const fn is_space(sign: char) -> bool {
    matches!(sign, ' ' | '\t' | '\n' | '\u{c}' | '\r')
}

/// Words, runs of digits, runs of spaces, and every other sign alone.
fn tokens(text: &str) -> Vec<Token<'_>> {
    let mut all = Vec::new();
    let mut left = text;
    while let Some(first) = left.chars().next() {
        let same: fn(char) -> bool = match first {
            _ if is_letter(first) => is_letter,
            _ if is_space(first) => is_space,
            '0'..='9' => |sign| sign.is_ascii_digit(),
            _ => |_| false,
        };
        let more = left.trim_start_matches(same);
        let length = (left.len() - more.len()).max(first.len_utf8());
        let (token, rest) = left.split_at(length);
        all.push(Token {
            text: token,
            start: text.len() - left.len(),
            before_digit: rest.starts_with(|sign: char| sign.is_ascii_digit()),
        });
        left = rest;
    }
    all
}

fn is_operator(token: &Token<'_>) -> bool {
    matches!(token.first(), '+' | '-' | '*' | '/' | '^')
}

/// SU-2's target: what may stand behind a separator.
fn starts_target(rest: &[Token<'_>]) -> bool {
    let Some(first) = rest.first() else {
        return false;
    };
    match first.first() {
        '%' | '(' | '\'' | '"' | '0'..='9' => true,
        '.' => first.before_digit,
        sign if !is_letter(sign) => false,
        _ if first.is("to") || first.is("as") || first.is("per") => false,
        _ if first.is("in") => rest
            .get(1)
            .is_none_or(|next| is_operator(next) || next.first() == ')'),
        _ => true,
    }
}

/// The edits, and the separators as their starts and ends.
fn read(text: &str) -> (Vec<Edit>, Vec<(usize, usize)>) {
    let all = tokens(text);
    let solid: Vec<Token<'_>> = all
        .into_iter()
        .filter(|token| !is_space(token.first()))
        .collect();
    let (mut edits, mut cuts) = (Vec::new(), Vec::new());
    // Whether the token before was a separator.
    let mut cut = false;
    for (at, token) in solid.iter().enumerate() {
        let before = at.checked_sub(1).and_then(|at| solid.get(at));
        let mut cuts_here = token.is("to") || token.is("as");
        if token.is("in") {
            let inch = before.is_none_or(|before| {
                let nothing = cut || is_operator(before) || before.is("per");
                nothing
                    || match before.first() {
                        '(' => true,
                        '0'..='9' | '.' | ')' => !starts_target(&solid[at + 1..]),
                        _ => false,
                    }
            });
            if inch {
                edits.push(Edit {
                    start: token.start,
                    end: token.end(),
                    put: Put::Inch,
                });
            }
            cuts_here = !inch;
        }
        let ounce = solid
            .get(at + 1)
            .filter(|next| token.is("fl") && next.is("oz") && next.start > token.end());
        if let Some(ounce) = ounce {
            edits.push(Edit {
                start: token.start,
                end: ounce.end(),
                put: Put::FluidOunce,
            });
        }
        if cuts_here {
            cuts.push((token.start, token.end()));
        }
        cut = cuts_here;
    }
    (edits, cuts)
}

/// SU-1: the first comma between two digits that separates no thousands.
fn wrong_comma(text: &str) -> Option<usize> {
    let all = tokens(text);
    let digits = |at: Option<usize>| {
        let token = at.and_then(|at| all.get(at))?;
        token.first().is_ascii_digit().then_some(token.text)
    };
    let sign = |at: Option<usize>| at.and_then(|at| all.get(at)).map(Token::first);
    let wrong = |at: usize| {
        let back = |by| at.checked_sub(by);
        let (Some(left), Some(right)) = (digits(back(1)), digits(Some(at + 1))) else {
            return false;
        };
        let group = match sign(back(2)) {
            Some('.') => false,
            Some(',') => left.len() == 3,
            _ => left.len() <= 3 && !left.starts_with('0'),
        };
        !(group && right.len() == 3)
    };
    let mut commas = (0..all.len()).filter(|at| all[*at].text == ",");
    commas.find(|at| wrong(*at)).map(|at| all[at].start)
}

/// SU-5: the last separator with something before it splits the text.
fn split(text: &str, cuts: &[(usize, usize)]) -> Asked {
    let trimmed = |end: usize| text.split_at(end).0.trim_end_matches(is_space).len();
    let last = cuts.iter().rev().find(|(start, _)| trimmed(*start) > 0);
    last.map_or_else(
        || Asked {
            amount_end: trimmed(text.len()),
            target: None,
        },
        |(start, end)| Asked {
            amount_end: trimmed(*start),
            target: Some(text.len() - text.split_at(*end).1.trim_start_matches(is_space).len()),
        },
    )
}

/// Holds both functions to the tokens, and their offsets to whole characters.
fn agrees(text: &str) {
    let (edits, cuts) = read(text);
    let expected = wrong_comma(text).map_or(Spelled::Sum { edits }, |at| Spelled::Comma { at });
    let came = spelled(text.as_bytes());
    assert_eq!(came, expected, "{text:?}");
    if let Spelled::Sum { edits } = came {
        let offsets = edits.iter().flat_map(|edit| [edit.start, edit.end]);
        assert!({ offsets }.all(|at| text.is_char_boundary(at)), "{text:?}");
    }
    for (end, _) in text.char_indices().chain([(text.len(), ' ')]) {
        let (typed, _) = text.split_at(end);
        let cuts = if end == text.len() {
            cuts.clone()
        } else {
            read(typed).1
        };
        let came = asked(typed.as_bytes());
        assert_eq!(came, split(typed, &cuts), "{typed:?}");
        assert!(typed.is_char_boundary(came.amount_end));
        assert!(came.target.is_none_or(|at| typed.is_char_boundary(at)));
    }
}

/// The pieces of the texts below.
const PIECES: [&str; 41] = [
    "in", "in", "in", "in", "to", "as", "per", "fl", "fl", "oz", "oz", "fl oz", " ", " ", " ", " ",
    " ", "\t", "5", "3", "0", "125", ".", ",", "1,234", "+", "*", "/", "^", "-", "(", ")", "%",
    "'", "\"", "m", "cm", "\u{b0}", "\u{a0}", "In", "_",
];

/// Every text of three pieces with a space between, and without one.
#[test]
fn every_text_of_three_pieces() {
    for one in PIECES {
        for two in PIECES {
            for three in PIECES {
                agrees(&format!("{one}{two}{three}"));
                agrees(&format!("{one} {two} {three}"));
                agrees(&format!("5 {one} {two}{three}"));
            }
        }
    }
}

/// SU-1 for numbers alone, by their groups.
#[test]
fn a_number_is_grouped_by_threes() {
    let groups = ["1", "0", "12", "234", "012", "1234"];
    for first in groups {
        for second in groups {
            for third in groups {
                let text = format!("{first},{second},{third}");
                let head = !first.starts_with('0') && first.len() <= 3;
                let right = head && second.len() == 3 && third.len() == 3;
                let came = spelled(text.as_bytes());
                assert_eq!(matches!(came, Spelled::Sum { .. }), right, "{text}");
                let behind_a_stop = format!("7.{text}");
                assert!(matches!(
                    spelled(behind_a_stop.as_bytes()),
                    Spelled::Comma { .. }
                ));
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    /// SU-1 to SU-6 for longer texts.
    #[test]
    fn a_text_is_read_as_its_tokens_say(
        pieces in prop::collection::vec(prop::sample::select(&PIECES[..]), 0..14),
    ) {
        agrees(&pieces.concat());
    }

    /// SU-7: any bytes at all, also those of no text.
    #[test]
    fn no_bytes_stop_it(bytes in prop::collection::vec(any::<u8>(), 0..40)) {
        let _read = (spelled(&bytes), asked(&bytes));
    }
}
