// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What each character of a draft is to the rule of which stretches are
//! words (component 233, *What the shell supplies*).

use kyubi_core::spelling::Kind;

/// What each character of `text` is, one for one.
#[must_use]
pub fn kinds(text: &str) -> Vec<Kind> {
    let chars: Vec<char> = text.chars().collect();
    let mut kinds: Vec<Kind> = chars.iter().copied().map(kind).collect();
    // The colons around an emoji's name, as in `:tada:`, tie it.
    let mut opening = None;
    for (at, c) in chars.iter().enumerate() {
        match c {
            ':' => {
                let named = opening.filter(|from| at - from > 1);
                for place in named.into_iter().chain(named.map(|_| at)) {
                    if let Some(kind) = kinds.get_mut(place) {
                        *kind = Kind::Tie;
                    }
                }
                opening = Some(at);
            }
            'a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-' | '+' => {}
            _ => opening = None,
        }
    }
    kinds
}

fn kind(c: char) -> Kind {
    match c {
        '\'' | '’' | 'ʼ' => Kind::Joint,
        '-' | '\u{2010}' | '\u{2011}' => Kind::Dash,
        '.' | ':' => Kind::Stop,
        '_' | '/' | '\\' | '@' | '#' | '$' | '%' | '&' | '=' | '+' | '~' | '^' | '|' | '<'
        | '>' => Kind::Tie,
        c if is_mark(c) => Kind::Small,
        c if c.is_uppercase() => Kind::Large,
        c if c.is_alphabetic() => Kind::Small,
        c if c.is_numeric() => Kind::Tie,
        _ => Kind::Gap,
    }
}

/// Whether `c` belongs to the letter before it: an accent written by itself,
/// or a soft hyphen or joiner inside a word.
fn is_mark(c: char) -> bool {
    matches!(
        c,
        '\u{300}'..='\u{36f}' | '\u{ad}' | '\u{200c}' | '\u{200d}' | '\u{483}'..='\u{487}'
    )
}

#[cfg(test)]
mod tests {
    use kyubi_core::spelling::{Span, words};

    use super::*;

    /// The words that are checked in `text`, with nothing closed.
    fn checked(text: &str) -> Vec<String> {
        let chars: Vec<char> = text.chars().collect();
        words(&kinds(text), &[], None)
            .into_iter()
            .map(|Span { from, to }| chars.get(from..to).unwrap_or_default().iter().collect())
            .collect()
    }

    /// Texts from D1384 and the readings of component 233, each with the
    /// words that are to be checked in it.
    #[test]
    fn words_are_found_as_the_design_says() {
        for (text, expected) in [
            (
                "Hello, world! How are they?",
                &["Hello", "world", "How", "are", "they"][..],
            ),
            (
                "don't don’t 'quoted' dogs'",
                &["don't", "don’t", "quoted", "dogs"],
            ),
            (
                "well-known, covid-19 and #rust-users",
                &["well", "known", "and"],
            ),
            (
                "NASA sent a GitHub iPhone to O'Neil",
                &["sent", "to", "O'Neil"],
            ),
            ("see /usr/share or C:\\Temp now", &["see", "or", "now"]),
            ("mail someone@example.org today", &["mail", "today"]),
            ("end. Start: go", &["end", "Start", "go"]),
            ("3rd x2 v1.2 50% ok", &["ok"]),
            (
                "Żółw idzie. Ёлка! Straße",
                &["Żółw", "idzie", "Ёлка", "Straße"],
            ),
            ("Cafe\u{301} now", &["Cafe\u{301}", "now"]),
            ("(brackets) “quotes” …dots", &["brackets", "quotes", "dots"]),
            ("👍🏽 nice 1️⃣", &["nice"]),
            (
                ":tada: nice :a+1_b-c: note: this",
                &["nice", "note", "this"],
            ),
            ("", &[]),
        ] {
            assert_eq!(checked(text), expected, "{text}");
        }
    }
}
