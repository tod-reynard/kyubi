// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the dictionaries that ship with kyubi say (D1383): every one loads,
//! has common words of its language and not common mistakes, and answers
//! anything that is typed.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use kyubi_core::spelling::{Heard, dictionary};
use kyubi_spelling::{Dictionary, Shelf};
use proptest::prelude::*;

/// A tag, words of the language, and misspelled ones with what each was
/// meant to be.
type Sample = (
    &'static str,
    &'static [&'static str],
    &'static [(&'static str, &'static str)],
);

const SAMPLES: [Sample; 16] = [
    (
        "en-US",
        &[
            "hello", "Hello", "HELLO", "color", "don't", "don’t", "I'm", "email",
        ],
        &[
            ("recieve", "receive"),
            ("helo", "hello"),
            ("colour", "color"),
            ("dont’t", "don’t"),
        ],
    ),
    (
        "en-GB",
        &["colour", "organise", "don’t"],
        &[("recieve", "receive"), ("color", "colour")],
    ),
    ("en-AU", &["colour", "organise"], &[("recieve", "receive")]),
    ("en-CA", &["colour", "organize"], &[("recieve", "receive")]),
    (
        "de-DE",
        &[
            "Straße",
            "Häuser",
            "Haustürschlüssel",
            "schön",
            "geht’s",
            "geht's",
        ],
        &[("shcön", "schön"), ("Strase", "Straße")],
    ),
    ("de-AT", &["Jänner", "Straße"], &[("shcön", "schön")]),
    ("de-CH", &["Strasse"], &[("Straße", "Strasse")]),
    (
        "fr-FR",
        &["l'eau", "qu’il", "aujourd'hui", "été", "français"],
        &[("francais", "français")],
    ),
    (
        "es-ES",
        &["niño", "corazón", "dímelo"],
        &[("corazon", "corazón")],
    ),
    ("pt-BR", &["ação", "você"], &[("voce", "você")]),
    ("pt-PT", &["ação", "você"], &[("voce", "você")]),
    (
        "it-IT",
        &["perché", "l’acqua", "città"],
        &[("citta", "città")],
    ),
    ("nl-NL", &["fiets", "zo’n", "huis"], &[("fietz", "fiets")]),
    ("pl-PL", &["źródło", "cześć"], &[("zrodlo", "źródło")]),
    (
        "ru-RU",
        &["привет", "ёлка", "сегодня"],
        &[("превет", "привет")],
    ),
    ("sv-SE", &["människa", "hej"], &[("manniska", "människa")]),
];

static ALL: LazyLock<BTreeMap<String, Dictionary>> = LazyLock::new(|| {
    let shelf = Shelf::new(None);
    let load = |(at, tag): (usize, &Vec<u8>)| {
        let loaded = shelf.load(at).expect("a dictionary that ships loads");
        (String::from_utf8(tag.clone()).expect("a tag"), loaded)
    };
    shelf
        .tags()
        .iter()
        .enumerate()
        .take(SAMPLES.len())
        .map(load)
        .collect()
});

fn known(heard: Heard) -> bool {
    heard.reads && heard.knows
}

#[test]
fn every_dictionary_has_its_languages_words_and_mends_mistakes() {
    for (tag, right, wrong) in SAMPLES {
        let dictionary = &ALL[tag];
        for word in right {
            assert!(known(dictionary.hear(word).unwrap()), "{tag}: {word}");
        }
        for (word, meant) in wrong {
            let heard = dictionary.hear(word).unwrap();
            assert!(heard.reads && !heard.knows, "{tag}: {word}");
            let suggested = dictionary.suggest(word).unwrap();
            assert!(
                suggested.iter().any(|s| s == meant),
                "{tag}: {word}: {suggested:?}"
            );
        }
    }
}

/// With English alone, Russian is no mistake (D1384).
#[test]
fn a_word_in_another_alphabet_is_not_read() {
    for (tag, word) in [
        ("en-US", "привет"),
        ("ru-RU", "hello"),
        ("en-GB", "γεια"),
        ("fr-FR", "γεια"),
        ("sv-SE", "漢字"),
    ] {
        let heard = ALL[tag].hear(word).unwrap();
        assert!(!heard.reads && !heard.knows, "{tag}: {word}");
    }
}

/// A word without an end is not looked up (B1757). At the longest that is,
/// the languages that join words answer at once; a whole minute is for a busy
/// machine, and trying every way to divide 350 letters would take days.
#[test]
fn a_long_word_is_answered_at_once() {
    let started = std::time::Instant::now();
    for (tag, part) in [
        ("de-DE", "freizeit"),
        ("de-DE", "einbau"),
        ("nl-NL", "ski"),
        ("sv-SE", "fil"),
    ] {
        for length in [78, 340] {
            let mut word: String = part.chars().cycle().take(length).collect();
            word.push_str("qx");
            let heard = ALL[tag].hear(&word).unwrap();
            assert_eq!((heard.reads, heard.knows), (length < 80, false), "{tag}");
        }
    }
    assert!(started.elapsed().as_secs() < 60);
}

/// D1383: `en` is American English and `de-LI` is Germany's.
#[test]
fn a_language_without_its_own_dictionary_gets_the_first_of_its_language() {
    let shelf = Shelf::new(None);
    for (want, expected) in [("en", "en-US"), ("de-LI", "de-DE"), ("pt_PT", "pt-PT")] {
        let at = dictionary(want.as_bytes(), shelf.tags()).unwrap();
        assert_eq!(shelf.tags()[at], expected.as_bytes(), "{want}");
    }
    assert_eq!(dictionary(b"tlh", shelf.tags()), None);
}

/// The licences of what ships are the ones REUSE.toml and dependencies.md
/// name, which are written from this list.
#[test]
fn the_sources_name_every_dictionary_in_order() {
    let sources: toml_edit::DocumentMut =
        include_str!("../../assets/sources.toml").parse().unwrap();
    let named: Vec<&str> = sources["dictionary"]
        .as_array_of_tables()
        .unwrap()
        .iter()
        .map(|entry| entry["tag"].as_str().unwrap())
        .collect();
    assert_eq!(named, SAMPLES.map(|(tag, _, _)| tag));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(8))]

    /// Whatever is typed gets an answer, and no panic, from each.
    #[test]
    fn anything_typed_is_answered(word in "[\\p{L}\\p{M}'’ʼ]{1,40}|[a-zäöüßéñçа-я]{1,24}|\\PC{1,12}|(ein|bau|frei|zeit|ski|fil|s){1,120}") {
        // Suggesting for a long word takes a while, so several at a time.
        let all: Vec<&Dictionary> = ALL.values().collect();
        let answered = |some: &[&Dictionary]| {
            some.iter().all(|dictionary| {
                let (Ok(heard), Ok(suggested)) = (dictionary.hear(&word), dictionary.suggest(&word))
                else {
                    return false;
                };
                (heard.reads || !heard.knows) && suggested.iter().all(|s| !s.is_empty())
            })
        };
        let well = std::thread::scope(|scope| {
            let parts: Vec<_> =
                all.chunks(4).map(|some| scope.spawn(move || answered(some))).collect();
            parts.into_iter().all(|part| part.join().is_ok_and(|well| well))
        });
        prop_assert!(well);
    }
}
