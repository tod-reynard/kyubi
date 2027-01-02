// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Spelling dictionaries: which there are, and what one says of a word
//! ([D1382, D1383](../../../docs/architecture.md#decision-records)).
//!
//! A word is asked about here, in kyubi's own process. Nothing is sent,
//! nothing downloaded, and the system's own checker, which may do both and
//! keeps the words it learns in plain text, is not used. What is asked is
//! part of a message that somebody writes: no word is in any log, error or
//! `Debug` output here.
//!
//! Loading a dictionary takes a tenth of a second and up to 20 MB, and
//! [`Dictionary::suggest`] up to a second: call both off the interface's
//! thread. Which dictionaries are used, and what is done with the answers,
//! `kyubi_core::spelling` decides.

#![forbid(unsafe_code)]

mod kinds;
mod shelf;

use std::collections::{HashMap, HashSet};

use kyubi_core::spelling::Heard;

pub use kinds::kinds;
pub use shelf::{NotLoaded, Shelf, system_language};

/// The longest word, in characters, for which others are suggested. The
/// time it takes grows with the length, and nobody mistypes a word of this
/// length in a way that a list of five could mend.
const LONGEST_SUGGESTED: usize = 32;

/// The characters that are typed for an apostrophe. A dictionary has one of
/// the first two in its words.
const APOSTROPHES: [char; 3] = ['\'', '’', 'ʼ'];

/// A letter belongs to a language's alphabet if more than one in this many
/// of its words has it. Some lists have the names of Greek letters' signs.
const RARE_LETTER: usize = 10_000;

/// A language writes apostrophes inside words if more than one in this many
/// of its words has one.
const RARE_APOSTROPHE: usize = 1_000;

/// One language's words.
pub struct Dictionary {
    words: spellbook::Dictionary,
    /// The letters of its alphabet, in small.
    letters: HashSet<char>,
    /// Whether its words have apostrophes, as `don't` has. German has none:
    /// `geht's` is two words to its dictionaries.
    apostrophes: bool,
}

impl std::fmt::Debug for Dictionary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Dictionary").finish_non_exhaustive()
    }
}

impl Dictionary {
    /// Reads a Hunspell dictionary from the text of its two files.
    fn parse(affixes: &str, words: &str) -> Option<Self> {
        let mut stems = 0;
        let mut with_letter: HashMap<char, usize> = HashMap::new();
        let mut with_apostrophe = 0;
        // The first line says how many there are.
        for line in words.lines().skip(1) {
            let stem = line.split(['/', '\t']).next().unwrap_or_default();
            let small = stem.chars().flat_map(char::to_lowercase);
            let letters: HashSet<char> = small.filter(|c| c.is_alphabetic()).collect();
            for letter in letters {
                *with_letter.entry(letter).or_default() += 1;
            }
            stems += 1;
            with_apostrophe += usize::from(stem.contains(APOSTROPHES));
        }
        let letters = with_letter
            .into_iter()
            .filter(|(_, with)| *with > stems / RARE_LETTER)
            .map(|(letter, _)| letter)
            .collect();
        Some(Self {
            words: spellbook::Dictionary::new(affixes, words).ok()?,
            letters,
            apostrophes: with_apostrophe > stems / RARE_APOSTROPHE || affixes.contains(APOSTROPHES),
        })
    }

    /// What the dictionary says of `word`. It reads one if it has it, and
    /// else if more than half of its letters are in its alphabet: `tiếng`
    /// is a mistake in English, and `привет` is another language.
    #[must_use]
    pub fn hear(&self, word: &str) -> Heard {
        let knows = self.has(word);
        let letters = word.chars().filter(|c| !APOSTROPHES.contains(c));
        let small = letters.flat_map(char::to_lowercase);
        let (own, others): (Vec<char>, Vec<char>) =
            small.partition(|letter| self.letters.contains(letter));
        Heard {
            reads: knows || own.len() > others.len(),
            knows,
        }
    }

    fn has(&self, word: &str) -> bool {
        if spellings(word).iter().any(|word| self.words.check(word)) {
            return true;
        }
        // The parts of `geht's`, of which one letter alone is an ending.
        !self.apostrophes
            && word.contains(APOSTROPHES)
            && word
                .split(APOSTROPHES)
                .all(|part| part.chars().count() < 2 || self.words.check(part))
    }

    /// The words that `word` may have been meant to be, the likeliest first,
    /// with the apostrophe that it was typed with.
    #[must_use]
    pub fn suggest(&self, word: &str) -> Vec<String> {
        if word.chars().count() > LONGEST_SUGGESTED {
            return Vec::new();
        }
        let mut found = Vec::new();
        self.words
            .suggest(&word.replace(APOSTROPHES, "'"), &mut found);
        if let Some(typed) = word.chars().find(|c| APOSTROPHES.contains(c)) {
            let mut as_typed = [0; 4];
            let as_typed = typed.encode_utf8(&mut as_typed);
            for suggestion in &mut found {
                *suggestion = suggestion.replace(APOSTROPHES, as_typed);
            }
        }
        found
    }
}

/// `word` as it is typed, and with each apostrophe that a dictionary may
/// have in its place.
fn spellings(word: &str) -> Vec<String> {
    let mut all = vec![word.to_owned()];
    if word.contains(APOSTROPHES) {
        all.extend(["'", "’"].map(|mark| word.replace(APOSTROPHES, mark)));
    }
    all
}
