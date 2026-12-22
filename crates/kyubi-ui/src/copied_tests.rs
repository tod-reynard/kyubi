// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::copied` (component 86 of
//! verification.md, PC-1 to PC-7; D77), kept in the shell that calls it
//! because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! Written by the implementer of the text selection, by neither Verus role,
//! from D207 and without reading the specification functions. A text is
//! painted character by character, hidden or not, and what is copied of
//! every stretch of it is read off the paint. Tested here, verified in
//! `kyubi-core`.

use std::ops::Range;

use kyubi_core::copied::copied_pieces;
use proptest::prelude::*;

/// Characters of one to four bytes.
const LETTERS: [char; 5] = ['a', ' ', 'é', '€', '🦊'];

/// What the shell makes of the pieces: the text's own at a text piece, and
/// "(spoiler)" at a masked one. Panics where a piece cannot be sliced.
fn copy(text: &str, stretch: &Range<usize>, masks: &[Range<usize>]) -> String {
    copied_pieces(stretch.start, stretch.end, masks)
        .iter()
        .map(|piece| {
            let own = text
                .get(piece.from..piece.to)
                .expect("a piece can be sliced");
            assert!(!own.is_empty(), "a piece holds something");
            if piece.masked { "(spoiler)" } else { own }
        })
        .collect()
}

/// The same read off the paint: each unhidden character, and "(spoiler)"
/// for each run of hidden ones.
fn painted(text: &str, stretch: &Range<usize>, masks: &[Range<usize>]) -> String {
    let mut out = String::new();
    let mut in_spoiler = false;
    for (at, c) in text.char_indices().filter(|(at, _)| stretch.contains(at)) {
        let hidden = masks.iter().any(|m| m.contains(&at));
        if !hidden {
            out.push(c);
        } else if !in_spoiler {
            out.push_str("(spoiler)");
        }
        in_spoiler = hidden;
    }
    out
}

/// Every place a character starts, and the text's end.
fn boundaries(text: &str) -> Vec<usize> {
    let starts = text.char_indices().map(|(at, _)| at);
    starts.chain([text.len()]).collect()
}

/// Every stretch of `text` on character boundaries, the empty ones and
/// those that end before they start among them.
fn stretches(ends: &[usize]) -> impl Iterator<Item = Range<usize>> {
    ends.iter()
        .flat_map(move |from| ends.iter().map(move |to| *from..*to))
}

fn text() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(LETTERS.to_vec()), 0..12)
        .prop_map(|letters| letters.into_iter().collect())
}

/// A text and which of its characters are hidden; its spoilers are the runs
/// of those, rising and apart, as the shell has them.
fn painted_text() -> impl Strategy<Value = (String, Vec<Range<usize>>)> {
    (text(), prop::collection::vec(any::<bool>(), 12)).prop_map(|(text, hidden)| {
        let mut masks: Vec<Range<usize>> = Vec::new();
        for ((at, c), _) in text.char_indices().zip(hidden).filter(|(_, h)| *h) {
            let end = at + c.len_utf8();
            match masks.last_mut() {
                Some(last) if last.end == at => last.end = end,
                _ => masks.push(at..end),
            }
        }
        (text, masks)
    })
}

/// A text and any masks on its character boundaries: in any order,
/// overlapping, empty, or ending before they start.
fn any_masks() -> impl Strategy<Value = (String, Vec<Range<usize>>)> {
    let place = any::<prop::sample::Index>();
    (text(), prop::collection::vec((place.clone(), place), 0..5)).prop_map(|(text, masks)| {
        let ends = boundaries(&text);
        let masks = masks
            .iter()
            .map(|(a, b)| *a.get(&ends)..*b.get(&ends))
            .collect();
        (text, masks)
    })
}

#[test]
fn a_masked_spoiler_is_copied_as_the_word_for_one() {
    // The spoiler is "the butler".
    let text = "it was the butler!";
    let spoiler = 7..17;
    let masks = std::slice::from_ref(&spoiler);
    for (stretch, copied) in [
        (0..18, "it was (spoiler)!"),
        (0..7, "it was "),
        (0..8, "it was (spoiler)"),
        (10..12, "(spoiler)"),
        (16..18, "(spoiler)!"),
        (17..18, "!"),
        (9..9, ""),
    ] {
        assert_eq!(copy(text, &stretch, masks), copied, "{stretch:?}");
    }
    assert_eq!(copy(text, &(10..18), &[]), " butler!", "revealed");
}

proptest! {
    /// PC-1 to PC-7, over spoilers as a message has them.
    #[test]
    fn what_is_copied_is_what_is_shown((text, masks) in painted_text()) {
        for stretch in stretches(&boundaries(&text)) {
            prop_assert_eq!(
                copy(&text, &stretch, &masks),
                painted(&text, &stretch, &masks),
                "{:?}", stretch
            );
        }
    }

    /// PC-1 to PC-3 whatever the masks are. How many times "(spoiler)"
    /// stands for masks that overlap is not in D207, so a run of them is
    /// read as one.
    #[test]
    fn no_masks_let_a_hidden_character_out((text, masks) in any_masks()) {
        for stretch in stretches(&boundaries(&text)) {
            let mut copied = copy(&text, &stretch, &masks);
            while copied.contains("(spoiler)(spoiler)") {
                copied = copied.replace("(spoiler)(spoiler)", "(spoiler)");
            }
            prop_assert_eq!(copied, painted(&text, &stretch, &masks), "{:?}", stretch);
        }
    }
}
