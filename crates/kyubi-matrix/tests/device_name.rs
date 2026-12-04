// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi_core::device_name` (component 5 of verification.md,
//! DN-1 to DN-8), kept here because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! They check that the specification says what was meant: every generated
//! name is made of the words in `golden/device-name-words.txt`, the copy of
//! the two lists that is reviewed by hand, and a typed name that holds a
//! listed string in any ASCII case is flagged.

use std::collections::HashSet;

use kyubi_core::device_name::{Verdict, check_typed, generate};

/// The two reviewed lists: the first, a blank line, the second.
fn lists() -> (Vec<&'static str>, Vec<&'static str>) {
    let mut lines = include_str!("golden/device-name-words.txt").lines();
    let first: Vec<&str> = lines.by_ref().take_while(|line| !line.is_empty()).collect();
    let second: Vec<&str> = lines.collect();
    (first, second)
}

fn owned(list: &[&str]) -> Vec<String> {
    list.iter().map(|entry| (*entry).to_owned()).collect()
}

/// The reviewed lists hold 256 words each, every one 3 to 9 letters `a` to
/// `z`, none twice in either list or in both, and none that names kyubi.
#[test]
fn the_reviewed_lists_are_plain() {
    let (first, second) = lists();
    assert_eq!(first.len(), 256);
    assert_eq!(second.len(), 256);
    let mut seen = HashSet::new();
    for word in first.iter().chain(&second) {
        assert!((3..=9).contains(&word.len()), "length");
        assert!(word.bytes().all(|b| b.is_ascii_lowercase()), "a to z");
        assert!(seen.insert(*word), "listed once");
        assert!(!word.contains("kyubi") && !word.contains("kyuubi"));
    }
    for banned in ["fox", "tail", "tails", "nine", "kitsune", "matrix"] {
        assert!(!seen.contains(banned));
    }
}

/// DN-1 to DN-4: each of the 65,536 pairs of indices gives the word of the
/// first list at the first index, a hyphen and the word of the second list
/// at the second; no two pairs give the same name; every name is `a` to
/// `z` and `-` and at most 64 bytes.
#[test]
fn every_pair_gives_a_name_of_the_lists() {
    let (first, second) = lists();
    let mut names = HashSet::new();
    for i in 0..256_u16 {
        for j in 0..256_u16 {
            let name = generate(i, j);
            let expected = format!("{}-{}", first[usize::from(i)], second[usize::from(j)]);
            assert_eq!(name, expected);
            assert!(name.len() <= 64);
            assert!(name.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'));
            names.insert(name);
        }
    }
    assert_eq!(names.len(), 65_536);
}

/// DN-1, DN-5: an index past the end of a list is reduced modulo 256.
#[test]
fn an_index_past_the_end_wraps() {
    assert_eq!(generate(256, 256), generate(0, 0));
    assert_eq!(generate(259, 65_535), generate(3, 255));
    assert_eq!(generate(u16::MAX, 1_000), generate(255, 232));
}

/// DN-6: a typed name that holds a listed string is flagged with the
/// string's position, in any ASCII case, wherever it stands.
#[test]
fn a_listed_string_is_flagged_in_any_case() {
    // A seeded localpart, server name, host name and user name.
    let avoid = owned(&["quentin", "hs.example", "DESKTOP-7QK", "Quentin Example"]);
    assert_eq!(check_typed("Quentin's laptop", &avoid), Verdict::Flagged(0));
    assert_eq!(check_typed("work QUENTIN", &avoid), Verdict::Flagged(0));
    assert_eq!(check_typed("at HS.Example", &avoid), Verdict::Flagged(1));
    assert_eq!(check_typed("desktop-7qk", &avoid), Verdict::Flagged(2));
    assert_eq!(check_typed("xDeskTop-7qKx", &avoid), Verdict::Flagged(2));
    assert_eq!(check_typed("quiet-otter", &avoid), Verdict::Clear);
    assert_eq!(check_typed("quenti", &avoid), Verdict::Clear);
    assert_eq!(check_typed("", &avoid), Verdict::Clear);
}

/// DN-6: the first entry that occurs is the one named, and an empty entry
/// flags nothing.
#[test]
fn the_first_entry_wins_and_empty_ones_are_skipped() {
    let avoid = owned(&["", "example", "quentin example", "quentin"]);
    assert_eq!(check_typed("Quentin Example", &avoid), Verdict::Flagged(1));
    assert_eq!(check_typed("quentin", &avoid), Verdict::Flagged(3));
    assert_eq!(check_typed("anything", &avoid), Verdict::Clear);
    assert_eq!(check_typed("anything", &[]), Verdict::Clear);
    assert_eq!(check_typed("", &owned(&[""])), Verdict::Clear);
}

/// DN-6, DN-8: only ASCII letters are compared without their case; other
/// text is compared byte for byte, and any UTF-8 is taken.
#[test]
fn only_ascii_case_is_ignored() {
    let avoid = owned(&["Émile", "straße"]);
    assert_eq!(check_typed("Émile's", &avoid), Verdict::Flagged(0));
    assert_eq!(check_typed("ÉMILE", &avoid), Verdict::Flagged(0));
    assert_eq!(check_typed("émile", &avoid), Verdict::Clear);
    assert_eq!(check_typed("STRAßE 9", &avoid), Verdict::Flagged(1));
    assert_eq!(check_typed("STRASSE", &avoid), Verdict::Clear);
    assert_eq!(check_typed("🍵", &avoid), Verdict::Clear);
}
