// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which settings the editor lists, and where it writes one (component 55,
//! SE-1 to SE-7), from the sentences of
//! [D150](../../../../docs/architecture.md#decision-records) and not from the
//! specification functions: "a setting is listed exactly when every word
//! finds it", "a word that starts with `@` finds a setting that has a tag
//! beginning with the word", and "the nearest scope that may hold it, broader
//! ones first and then narrower".

use kyubi_core::settings_search::{SettingEntry, nearest_scope, settings_listed};
use proptest::prelude::*;

/// A setting's text and its tags.
type Setting = (String, Vec<String>);

const NONE: [usize; 0] = [];

fn code_points(text: &str) -> Vec<u32> {
    text.chars().map(u32::from).collect()
}

fn listed(query: &str, settings: &[Setting]) -> Vec<usize> {
    let entries: Vec<SettingEntry> = settings
        .iter()
        .map(|(text, tags)| SettingEntry {
            text: code_points(text),
            tags: tags.iter().map(|t| code_points(t)).collect(),
        })
        .collect();
    settings_listed(&code_points(query), &entries)
}

fn wanted(query: &str, settings: &[Setting]) -> Vec<usize> {
    let words: Vec<&str> = query.split([' ', '\t']).filter(|w| !w.is_empty()).collect();
    (0..settings.len())
        .filter(|i| {
            let (text, tags) = &settings[*i];
            words.iter().all(|word| {
                if word.starts_with('@') {
                    tags.iter().any(|tag| tag.starts_with(word))
                } else {
                    text.contains(word)
                }
            })
        })
        .collect()
}

fn setting(text: &str, tags: &[&str]) -> Setting {
    (
        text.to_owned(),
        tags.iter().map(|t| (*t).to_owned()).collect(),
    )
}

/// "Matching the beginning of a tag lets a filter work while it is typed":
/// with each character more, the list holds the wanted setting and never
/// grows.
#[test]
fn a_filter_works_while_it_is_typed() {
    let tags = [
        "@modified",
        "@tag:privacy",
        "@id:privacy.activity.read_receipts",
        "@scope:account",
        "@feature:polls",
    ];
    let mut settings: Vec<Setting> = tags.iter().map(|t| setting("receipts", &[t])).collect();
    settings.push(setting("modified @modified @tag:privacy", &[]));
    settings.push(setting("all", &tags));
    for (place, tag) in tags.iter().enumerate() {
        let mut before = settings.len();
        let mut typed = String::new();
        for c in tag.chars() {
            typed.push(c);
            let found = listed(&typed, &settings);
            assert!(found.contains(&place), "{typed}");
            assert!(found.contains(&6));
            assert!(!found.contains(&5), "a filter reads no text");
            assert!(found.len() <= before);
            before = found.len();
        }
        assert_eq!(before, 2, "{tag}");
        assert_eq!(listed(&format!("{tag}x"), &settings), NONE);
    }
}

#[test]
fn every_word_must_find_the_setting() {
    let settings = [
        setting("privacy send read receipts", &["@modified"]),
        setting("privacy typing", &["@modified"]),
        setting("read receipts", &[]),
    ];
    assert_eq!(listed("", &settings), [0, 1, 2]);
    assert_eq!(listed(" \t ", &settings), [0, 1, 2]);
    assert_eq!(listed("receipts read", &settings), [0, 2]);
    assert_eq!(listed("\treceipts  @mod ", &settings), [0]);
    assert_eq!(listed("ivac", &settings), [0, 1]);
    assert_eq!(listed("send@modified", &settings), NONE);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 4_000, .. ProptestConfig::default() })]

    #[test]
    fn random_queries_over_random_settings(
        query in "[ab@é \t]{0,9}",
        settings in proptest::collection::vec(
            ("[ab@é ]{0,8}", proptest::collection::vec("@[abé]{0,4}", 0..4)),
            0..7,
        ),
    ) {
        prop_assert_eq!(listed(&query, &settings), wanted(&query, &settings));
    }
}

/// Every list of up to five scopes, broadest first, with every edited place
/// and two past the end.
#[test]
fn a_setting_goes_to_the_nearest_scope_that_may_hold_it() {
    for scopes in 0..=5_usize {
        for pattern in 0..1_u32 << scopes {
            let may: Vec<bool> = (0..scopes).map(|s| pattern >> s & 1 == 1).collect();
            for edited in 0..scopes + 2 {
                let itself = std::iter::once(edited);
                let broader = (0..edited).rev();
                let wanted = itself
                    .chain(broader)
                    .chain(edited + 1..scopes)
                    .find(|s| may.get(*s) == Some(&true));
                assert_eq!(nearest_scope(&may, edited), wanted, "{edited} of {may:?}");
            }
        }
    }
}
