// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the lists that search names hand the core (D551): how well a name
//! fits what is typed, and the order that gives, is
//! `kyubi_core::keys::rank`'s and `rank_named`'s (KT-23 to KT-27), and for
//! the emoji `kyubi_core::emoji_search`'s (D517, ES-1 to ES-8). Here the
//! spaces at the ends of what is typed go, and the signs a name begins with
//! where what is typed begins with a letter or a digit, so that `gen` finds
//! "#general" and an emoji before a name by their start (EX-3: which
//! characters are letters is Unicode's).

use kyubi_core::emoji_search::{Match, emoji_found};
use kyubi_core::keys::{Named, rank, rank_named};

/// Whether a code point is a letter or a digit of any script.
fn is_letter(point: u32) -> bool {
    char::from_u32(point).is_some_and(char::is_alphanumeric)
}

/// Case-folded text that was typed, without the spaces at its ends.
fn trimmed(query: &[u32]) -> &[u32] {
    let filled = |point: &u32| !char::from_u32(*point).is_some_and(char::is_whitespace);
    let from = query.iter().position(filled).unwrap_or(query.len());
    let to = query.iter().rposition(filled).map_or(from, |last| last + 1);
    query.get(from..to).unwrap_or_default()
}

/// A case-folded name from its first letter or digit on, for a query that
/// begins with one; the whole name for any other query, and one without
/// either.
pub(crate) fn unmarked(query: &[u32], name: &[u32]) -> Vec<u32> {
    let starts = query.first().is_some_and(|first| is_letter(*first));
    let from = name.iter().position(|point| is_letter(*point));
    let from = from.filter(|_| starts).unwrap_or(0);
    name.get(from..).unwrap_or_default().to_vec()
}

/// The places in `names` of those that fit `query`, the best first and
/// equals as they stand; all of them case-folded.
pub(crate) fn best(query: &[u32], names: &[Vec<u32>]) -> Vec<usize> {
    let query = trimmed(query);
    let names: Vec<Vec<u32>> = names.iter().map(|name| unmarked(query, name)).collect();
    rank(query, &names)
}

/// As [`best`], for entries with a name and another text that finds them.
pub(crate) fn best_named(
    query: &[u32],
    entries: impl IntoIterator<Item = (Vec<u32>, Vec<u32>)>,
) -> Vec<usize> {
    let query = trimmed(query);
    rank_named(query, &named(query, entries))
}

/// The emoji among `entries` that fit `query`, which may miss letters or have
/// a slip, the best first and equals as they stand; all of them case-folded.
pub(crate) fn best_emoji(
    query: &[u32],
    entries: impl IntoIterator<Item = (Vec<u32>, Vec<u32>)>,
) -> Vec<Match> {
    let query = trimmed(query);
    emoji_found(query, &named(query, entries))
}

/// Entries of a name and another text, as the core takes them for `query`.
fn named(query: &[u32], entries: impl IntoIterator<Item = (Vec<u32>, Vec<u32>)>) -> Vec<Named> {
    entries
        .into_iter()
        .map(|(name, other)| Named {
            name: unmarked(query, &name),
            other,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::fold;

    fn order(query: &str, names: &[&str]) -> Vec<usize> {
        let names: Vec<Vec<u32>> = names.iter().map(|name| fold(name)).collect();
        best(&fold(query), &names)
    }

    #[test]
    fn the_signs_before_a_name_do_not_count() {
        let names = ["later gen", "#general", "🦊 gen", "!!!"];
        assert_eq!(order("gen", &names), [2, 1, 0]);
        assert_eq!(order(" Gen ", &names), [2, 1, 0]);
        // Typed with its sign, the sign counts.
        assert_eq!(order("#gen", &names), [1]);
        assert_eq!(order("!", &names), [3]);
        assert_eq!(order("  ", &names), [0, 1, 2, 3]);
    }

    #[test]
    fn another_text_finds_an_entry_too() {
        let entry = |name: &str, other: &str| (fold(name), fold(other));
        let entries = [entry("a long night", "x"), entry("Zoe", "ann")];
        assert_eq!(best_named(&fold("ann"), entries), [1]);
    }
}
