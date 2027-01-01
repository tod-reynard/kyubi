// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Property tests of `kyubi_core::bot_command` (component 160 of
//! verification.md, BO-1 to BO-15; D77), kept in the shell that consumes it
//! because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! Written by neither Verus role, from D920, the plan in `docs/plans/bots.md`,
//! the prose of component 160 and of CL-1 to CL-10, the comments of the public
//! types and the signatures, without reading the specification functions, the
//! contracts or the bodies.
//!
//! The rules are written apart here. [`second_reader`] turns the draft into a
//! row of letters, one for each byte, in which a mention's bytes are all
//! ordinary, and leaves quotations to a regular expression. What `share`
//! answers is picked from every way to part the words. Sets of the standard
//! library say what is kept and offered, a command is looked up by the handle
//! that the menu would write, parted at its `@`, and numbers are read by
//! `str::parse`.
//!
//! Where the prose is silent the test takes the core's answer, and a comment
//! that starts with "Silent" says so.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};

use kyubi_core::bot_command::{
    Asked, BotCommand, BrokenWords, Described, Fill, Kind, LARGEST_WHOLE, Misfit, ParameterFacts,
    Reach, Resolved, Shape, Share, WordFacts, Written, fill, fit, kept, key_typable, name_typable,
    offered, parameter_at, resolve, share, takes, truth, value_words, whole_number, written,
};
use kyubi_core::command::{
    Arguments, Flag, Follows, Holds, MistakeKind, Reading, Span, Table, Takes, read, unquote,
};
use kyubi_core::composer::{Draft, Mention, split_draft};
use proptest::prelude::*;
use proptest::sample::select;
use proptest::test_runner::{RngSeed, TestRunner};
use syntect::parsing::{Regex, Region};

/// The seed of every random test, so that each run tries the same cases.
const SEED: u64 = 160;

/// Runs `check` on `cases` random values.
fn random<S: Strategy>(
    cases: u32,
    strategy: S,
    check: impl Fn(S::Value) -> Result<(), TestCaseError>,
) {
    let config = ProptestConfig {
        cases,
        rng_seed: RngSeed::Fixed(SEED),
        failure_persistence: None,
        ..ProptestConfig::default()
    };
    if let Err(error) = TestRunner::new(config).run(&strategy, check) {
        panic!("{error}");
    }
}

/// How often each kind of answer was seen, so that a test that never sees
/// one fails.
#[derive(Default)]
struct Tally(RefCell<BTreeMap<&'static str, usize>>);

impl Tally {
    fn count(&self, kind: &'static str) {
        *self.0.borrow_mut().entry(kind).or_default() += 1;
    }

    fn saw(&self, kinds: &[&'static str]) {
        let seen = self.0.borrow();
        for kind in kinds {
            assert!(seen.contains_key(kind), "never seen: {kind}, of {seen:?}");
        }
    }
}

/// Every list of up to `most` of the `items`, the shortest first.
fn lists<T: Copy>(items: &[T], most: usize) -> Vec<Vec<T>> {
    let mut all = vec![Vec::new()];
    let mut from = 0;
    for _ in 0..most {
        let to = all.len();
        for at in from..to {
            for &item in items {
                let mut longer = all[at].clone();
                longer.push(item);
                all.push(longer);
            }
        }
        from = to;
    }
    all
}

// BO-1 and BO-2: the words.

type Range = (usize, usize);

fn mention_list(ranges: &[Range]) -> Vec<Mention> {
    ranges
        .iter()
        .map(|&(start, end)| Mention { start, end })
        .collect()
}

/// SL-6: no mention is empty, none ends past the draft's end, and each ends
/// where the next starts or before it.
fn is_mention_list(ranges: &[Range], len: usize) -> bool {
    ranges.iter().all(|&(start, end)| start < end && end <= len)
        && ranges.windows(2).all(|pair| pair[0].1 <= pair[1].0)
}

fn part(text: &str, start: usize, end: usize) -> &str {
    text.get(start..end)
        .expect("two offsets between characters")
}

/// CL-5: a quotation from its first mark to its last. A backslash and what
/// stands behind it are read together, whether they mean one character or two.
fn quotation() -> Regex {
    Regex::new(r#"\A(?:"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*')"#.to_owned())
}

/// CL-10: a stretch of the draft, and what it holds of the mentions.
fn span(mentions: &[Range], start: usize, end: usize) -> Span {
    let holds = if let Some(which) = mentions.iter().position(|&m| m == (start, end)) {
        Holds::Mention(which)
    } else if mentions.iter().any(|&(s, e)| s < end && start < e) {
        Holds::Mixed
    } else {
        Holds::Text
    };
    Span { start, end, holds }
}

/// What `value_words` should answer.
fn second_reader(
    quotation: &Regex,
    text: &[u8],
    mentions: &[Range],
    from: usize,
) -> Result<Vec<Span>, BrokenWords> {
    if from > text.len() || !is_mention_list(mentions, text.len()) {
        return Err(BrokenWords::Malformed);
    }
    let letter = |(at, &byte): (usize, &u8)| match byte {
        _ if mentions.iter().any(|&(start, end)| start <= at && at < end) => 'x',
        b' ' | b'\t' | b'\n' | b'\r' => ' ',
        b'"' | b'\'' | b'\\' => char::from(byte),
        _ => 'x',
    };
    let row: String = text.iter().enumerate().map(letter).collect();
    let mut words = Vec::new();
    let mut place = from;
    loop {
        let rest = part(&row, place, row.len()).trim_start_matches(' ');
        if rest.is_empty() {
            return Ok(words);
        }
        let start = row.len() - rest.len();
        let before = words.len();
        let len = if rest.starts_with(['"', '\'']) {
            let mut region = Region::new();
            if !quotation.search(rest, 0, rest.len(), Some(&mut region)) {
                return Err(BrokenWords::Unclosed { before, start });
            }
            let (_, len) = region.pos(0).expect("the whole quotation");
            if !part(rest, len, rest.len()).is_empty() && !part(rest, len, len + 1).starts_with(' ')
            {
                let at = start + len;
                return Err(BrokenWords::Behind { before, start, at });
            }
            len
        } else {
            rest.find(' ').unwrap_or(rest.len())
        };
        place = start + len;
        words.push(span(mentions, start, place));
    }
}

/// A piece of a draft, and whether it is a mention.
type Piece<'a> = (&'a str, bool);

/// White space of both kinds, marks, backslashes, a dash, a letter of two bytes
/// and mentions, one of whose names holds white space, marks and a backslash.
const PIECES: [Piece<'static>; 12] = [
    ("a", false),
    (" ", false),
    ("\n", false),
    ("\"", false),
    ("'", false),
    ("\\", false),
    ("\u{a0}", false),
    ("é", false),
    ("--b", false),
    ("@c", true),
    ("@d \"e' \\", true),
    ("\"", true),
];

fn put_together(pieces: &[Piece<'_>]) -> (String, Vec<Range>) {
    let mut text = String::new();
    let mut mentions = Vec::new();
    for &(piece, mention) in pieces {
        let start = text.len();
        text.push_str(piece);
        if mention {
            mentions.push((start, text.len()));
        }
    }
    (text, mentions)
}

/// The core cuts the draft where the second reader does, and in no character.
fn cuts_alike(tally: &Tally, quotation: &Regex, text: &str, mentions: &[Range], from: usize) {
    let words = value_words(text.as_bytes(), &mention_list(mentions), from);
    assert_eq!(
        words,
        second_reader(quotation, text.as_bytes(), mentions, from),
        "{text:?} from {from}, mentions {mentions:?}"
    );
    let offsets = match words {
        Err(BrokenWords::Malformed) => panic!("refused: {text:?} from {from}, {mentions:?}"),
        Err(BrokenWords::Unclosed { start, .. }) => {
            tally.count("unclosed");
            vec![start]
        }
        Err(BrokenWords::Behind { start, at, .. }) => {
            tally.count("behind");
            vec![start, at]
        }
        Ok(words) => {
            for word in &words {
                tally.count(match word.holds {
                    Holds::Text => "text",
                    Holds::Mention(_) => "mention",
                    Holds::Mixed => "mixed",
                });
            }
            words.iter().flat_map(|w| [w.start, w.end]).collect()
        }
    };
    if text.is_char_boundary(from) {
        for offset in offsets {
            assert!(text.is_char_boundary(offset), "{offset} cuts {text:?}");
        }
    }
}

const CUTS: [&str; 5] = ["unclosed", "behind", "text", "mention", "mixed"];

/// Every line of up to three pieces from each of its bytes, and every line of
/// four from its start.
#[test]
fn every_short_line_is_cut_as_the_design_says() {
    let (tally, quotation) = (Tally::default(), quotation());
    for pieces in lists(&PIECES, 4) {
        let (text, mentions) = put_together(&pieces);
        let last = if pieces.len() < 4 { text.len() } else { 0 };
        for from in 0..=last {
            cuts_alike(&tally, &quotation, &text, &mentions, from);
        }
    }
    tally.saw(&CUTS);
}

/// Puts a text in quotation marks, as CL-5 has it.
fn quoted(mark: char, text: &str) -> String {
    let mut quoted = String::from(mark);
    for c in text.chars() {
        if c == mark || c == '\\' {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push(mark);
    quoted
}

fn a_mark() -> impl Strategy<Value = char> {
    select(vec!['"', '\''])
}

fn a_space() -> impl Strategy<Value = &'static str> {
    select(vec![" ", "  ", "\t", "\n", "\r\n", " \n\t "])
}

/// Texts in which what matters to a quotation is frequent.
fn odd_text() -> impl Strategy<Value = String> {
    let chars: Vec<char> = "ab \t\"'\\-@é\u{a0}".chars().collect();
    prop_oneof![
        3 => prop::collection::vec(select(chars), 0..7).prop_map(String::from_iter),
        1 => any::<String>(),
    ]
}

#[test]
fn random_drafts_are_cut_as_the_design_says() {
    let (tally, quotation) = (Tally::default(), quotation());
    let piece = prop_oneof![
        4 => select(&PIECES[..]).prop_map(|(text, mention)| (text.to_owned(), mention)),
        4 => a_space().prop_map(|space| (space.to_owned(), false)),
        3 => (a_mark(), odd_text()).prop_map(|(mark, text)| (quoted(mark, &text), false)),
        1 => odd_text().prop_map(|text| (text, false)),
        1 => "[@#a \"'\\\\]{1,6}".prop_map(|name| (name, true)),
    ];
    let drafts = (
        prop::collection::vec(piece, 0..16),
        any::<prop::sample::Index>(),
    );
    random(8_000, drafts, |(pieces, from)| {
        let pieces: Vec<Piece<'_>> = pieces.iter().map(|(t, m)| (t.as_str(), *m)).collect();
        let (text, mentions) = put_together(&pieces);
        cuts_alike(&tally, &quotation, &text, &mentions, 0);
        cuts_alike(
            &tally,
            &quotation,
            &text,
            &mentions,
            from.index(text.len() + 1),
        );
        Ok(())
    });
    tally.saw(&CUTS);
}

/// BO-1: any texts can be words, in quotation marks, and come back as they
/// were; and so do words without white space that start with no mark.
#[test]
fn any_text_can_be_a_word() {
    let bare = "[a-z\\\\@é-][a-z\"'\\\\@é-]{0,5}".prop_map(|word| (word.clone(), word));
    let in_marks = (a_mark(), odd_text()).prop_map(|(mark, text)| (quoted(mark, &text), text));
    let word = prop_oneof![1 => bare, 2 => in_marks];
    let words = prop::collection::vec((word, a_space()), 0..6);
    random(4_000, words, |words| {
        let mut draft = "/poll ".to_owned();
        let (mut spans, mut texts) = (Vec::new(), Vec::new());
        for ((typed, text), space) in &words {
            let start = draft.len();
            draft.push_str(typed);
            spans.push(span(&[], start, draft.len()));
            draft.push_str(space);
            texts.push(text.as_bytes().to_vec());
        }
        let cut = value_words(draft.as_bytes(), &[], 6);
        prop_assert_eq!(&cut, &Ok(spans), "{:?}", draft);
        let read: Vec<Vec<u8>> = (cut.into_iter().flatten())
            .map(|word| unquote(draft.as_bytes(), &[], word))
            .collect();
        prop_assert_eq!(read, texts, "{:?}", draft);
        Ok(())
    });
}

/// The readings chosen that name a draft.
#[test]
fn the_design_s_examples_are_cut_as_it_says() {
    let cut = |text: &str| value_words(text.as_bytes(), &[], 0);
    let (before, start) = (0, 0);
    assert_eq!(
        cut("'tis enough"),
        Err(BrokenWords::Unclosed { before, start })
    );
    assert_eq!(
        cut("\"yes\", he said"),
        Err(BrokenWords::Behind {
            before,
            start,
            at: 5
        })
    );
    let words = cut("she said \"no\" twice").expect("four words");
    let starts: Vec<usize> = words.iter().map(|word| word.start).collect();
    assert_eq!(starts, [0, 4, 9, 14]);
    assert_eq!(cut("--quiet or").map(|words| words.len()), Ok(2));
}

// BO-3 to BO-5: sharing.

/// Every way to give `words` words to so many parameters, each one or more.
fn ways(words: usize, parameters: usize) -> Vec<Vec<usize>> {
    if parameters == 0 {
        return if words == 0 { vec![vec![]] } else { vec![] };
    }
    (1..=words)
        .flat_map(|first| {
            ways(words - first, parameters - 1)
                .into_iter()
                .map(move |others| [vec![first], others].concat())
        })
        .collect()
}

/// BO-3: whether this parameter may get more than one word: "the first array,
/// or, where there is none, the last one if it is a free string".
fn may_take_more(parameters: &[Fill], at: usize) -> bool {
    match parameters[at] {
        Fill::One => false,
        Fill::Many => !parameters[..at].contains(&Fill::Many),
        Fill::Text => at + 1 == parameters.len() && !parameters.contains(&Fill::Many),
    }
}

/// What `share` should answer: of all the ways the one that gives several
/// words to no other parameter.
fn picked(words: usize, parameters: &[Fill]) -> Result<Vec<Share>, Misfit> {
    let mut fair = ways(words, parameters.len());
    fair.retain(|way| {
        way.iter()
            .enumerate()
            .all(|(at, &many)| many == 1 || may_take_more(parameters, at))
    });
    assert!(
        fair.len() < 2,
        "the prose leaves {fair:?} for {parameters:?}"
    );
    let Some(way) = fair.pop() else {
        // BO-4.
        return Err(if words < parameters.len() {
            Misfit::Missing { parameter: words }
        } else {
            Misfit::TooMany {
                word: parameters.len(),
            }
        });
    };
    let mut from = 0;
    let shares = way.into_iter().map(|many| {
        let share = Share {
            from,
            to: from + many,
        };
        from = share.to;
        share
    });
    Ok(shares.collect())
}

/// The parameter whose share holds the word.
fn holder(shares: &[Share], word: usize) -> Option<usize> {
    shares.iter().position(|s| (s.from..s.to).contains(&word))
}

const FILLS: [Fill; 3] = [Fill::One, Fill::Many, Fill::Text];

/// The most words given to `share` here, and how many more may be typed.
const WORDS: usize = 7;

#[test]
fn words_are_shared_out_and_hinted_at_as_the_design_says() {
    let tally = Tally::default();
    for parameters in lists(&FILLS, 4) {
        let picks: Vec<_> = (0..=2 * WORDS).map(|n| picked(n, &parameters)).collect();
        for (words, pick) in picks.iter().enumerate() {
            assert_eq!(
                &share(words, &parameters),
                pick,
                "{words} to {parameters:?}"
            );
            tally.count(match pick {
                Ok(_) => "shared",
                Err(Misfit::Missing { .. }) => "missing",
                Err(Misfit::TooMany { .. }) => "too many",
            });
        }
        for words in 0..=WORDS {
            for word in 0..words {
                // BO-5. "Where the words do not go round, each word is for the
                // parameter of its place, and a word too many is for none."
                let last = match &picks[words] {
                    Ok(shares) => holder(shares, word),
                    Err(_) => (word < parameters.len()).then_some(word),
                };
                // The parameters it comes to with these words and any more.
                let comes_to: Vec<usize> = picks[words..=words + WORDS]
                    .iter()
                    .flatten()
                    .filter_map(|shares| holder(shares, word))
                    .collect();
                let reach = last.map(|last| Reach {
                    first: comes_to.iter().copied().min().unwrap_or(last),
                    last,
                });
                let about = format!("word {word} of {words} for {parameters:?}");
                let answer = parameter_at(word, words, &parameters);
                assert_eq!(answer, reach, "{about}");
                tally.count(match answer {
                    None => "for none",
                    Some(Reach { first, last }) if first < last => "for several",
                    Some(_) => "for one",
                });
                // The same against `share` itself: what runs is what the hint
                // shows, however many words come.
                for all in words..=words + WORDS {
                    let Ok(shares) = share(all, &parameters) else {
                        continue;
                    };
                    let runs = holder(&shares, word).expect("no word is left");
                    let Reach { first, last } = answer.expect("a word with a parameter");
                    assert!(first <= runs && runs <= last, "{about}, then {all}");
                }
                if !comes_to.is_empty() {
                    assert_eq!(comes_to.iter().copied().max(), last, "{about}");
                }
            }
        }
    }
    tally.saw(&[
        "shared",
        "missing",
        "too many",
        "for none",
        "for several",
        "for one",
    ]);
}

/// The readings chosen, and as many words as a `usize` counts.
#[test]
fn the_design_s_words_and_very_many_are_shared_out() {
    use Fill::{Many, One, Text};
    let reach = |first, last| Some(Reach { first, last });
    // `/ban-many #room @a @b`, with users and then a number.
    assert_eq!(parameter_at(2, 3, &[One, Many, One]), reach(1, 2));
    // "a second array gets one word".
    let shares = [(0, 3), (3, 4)].map(|(from, to)| Share { from, to });
    assert_eq!(share(4, &[Many, Many]), Ok(shares.to_vec()));
    // `@a @b two words`: "two" is a user.
    assert_eq!(parameter_at(2, 4, &[Many, Text]), reach(0, 0));
    assert_eq!(share(0, &[]), Ok(vec![]));

    let all = usize::MAX;
    let shares = [(0, 1), (1, all - 1), (all - 1, all)].map(|(from, to)| Share { from, to });
    assert_eq!(share(all, &[One, Many, Text]), Ok(shares.to_vec()));
    assert_eq!(share(all, &[One]), Err(Misfit::TooMany { word: 1 }));
    let parameters = [One, Many, Text];
    assert_eq!(parameter_at(all - 1, all, &parameters), reach(1, 2));
    assert_eq!(parameter_at(all - 2, all, &parameters), reach(1, 1));
    assert_eq!(parameter_at(all - 1, all, &[One, Text]), reach(1, 1));
    assert_eq!(parameter_at(all - 1, all, &[One, One]), None);
}

// BO-6 and BO-15: numbers and booleans.

/// The standard library's reading, which alone takes a `+`.
fn parsed(bytes: &[u8]) -> Option<i64> {
    let text = std::str::from_utf8(bytes).ok()?;
    let number = text.parse::<i128>().ok().filter(|_| !text.contains('+'))?;
    let whole = i64::try_from(number).ok()?;
    (whole.unsigned_abs() < 1 << 53).then_some(whole)
}

#[test]
fn whole_numbers_are_those_the_standard_library_reads() {
    let agree = |text: &[u8]| {
        assert_eq!(
            whole_number(text),
            parsed(text),
            "{:?}",
            String::from_utf8_lossy(text)
        );
    };
    for text in lists(b"0179-+ .a", 5) {
        agree(&text);
    }
    for text in ["٣", "１", "−1", "1_0", "0x1", "1e3", "1\n", "\u{0}1"] {
        agree(text.as_bytes());
    }
    for first in 0..=u8::MAX {
        agree(&[first]);
        agree(&[b'1', first]);
    }
    assert_eq!(LARGEST_WHOLE, (1 << 53) - 1);
    let zeros = "0".repeat(300);
    // About both ends, about those of the types of the machine, and far out.
    for end in [1_i128 << 53, 1 << 31, 1 << 63, 1 << 64, 10 * (1 << 53)] {
        for off in -20..=20 {
            for number in [end + off, -end + off, off] {
                agree(number.to_string().as_bytes());
                let (sign, digits) = if number < 0 {
                    ("-", -number)
                } else {
                    ("", number)
                };
                agree(format!("{sign}{zeros}{digits}").as_bytes());
            }
        }
    }
    for text in ["9".repeat(200), format!("-{}", "9".repeat(200))] {
        assert_eq!(whole_number(text.as_bytes()), None);
    }
    random(4_000, "-?[0-9]{1,24}", |text| {
        prop_assert_eq!(whole_number(text.as_bytes()), parsed(text.as_bytes()));
        Ok(())
    });
    random(4_000, -LARGEST_WHOLE..=LARGEST_WHOLE, |number| {
        prop_assert_eq!(whole_number(number.to_string().as_bytes()), Some(number));
        Ok(())
    });
}

/// Every way to write a word, each letter in either case.
fn ways_to_write(word: &str) -> Vec<Vec<u8>> {
    word.bytes().fold(vec![Vec::new()], |begun, letter| {
        begun
            .iter()
            .flat_map(|text| {
                [letter, letter.to_ascii_uppercase()].map(|c| [text.as_slice(), &[c]].concat())
            })
            .collect()
    })
}

#[test]
fn booleans_are_four_words_in_any_case_and_nothing_else() {
    let mut booleans = HashMap::new();
    for (word, says) in [
        ("true", true),
        ("yes", true),
        ("false", false),
        ("no", false),
    ] {
        booleans.extend(ways_to_write(word).into_iter().map(|text| (text, says)));
    }
    assert_eq!(booleans.len(), 16 + 8 + 32 + 4);
    let agree = |text: &[u8]| {
        assert_eq!(
            truth(text),
            booleans.get(text).copied(),
            "{:?}",
            String::from_utf8_lossy(text)
        );
    };
    let letters: Vec<u8> = (b'a'..=b'z').chain(b'A'..=b'Z').collect();
    for text in lists(&letters, 3) {
        agree(&text);
    }
    // Any other byte in each place, before each and behind the last.
    for word in booleans.keys() {
        agree(word);
        for at in 0..=word.len() {
            for byte in 0..=u8::MAX {
                let mut longer = word.clone();
                longer.insert(at, byte);
                agree(&longer);
                if at < word.len() {
                    let mut other = word.clone();
                    other[at] = byte;
                    agree(&other);
                }
            }
        }
    }
    // Letters that other rules of case take for those of ASCII.
    for text in [
        "yeſ",
        "falſe",
        "ｙｅｓ",
        "1",
        "0",
        "on",
        "off",
        "y",
        "\"yes\"",
    ] {
        agree(text.as_bytes());
    }
}

// BO-7: variants.

const KINDS: [Kind; 12] = [
    literal(false, false),
    literal(false, true),
    literal(true, false),
    literal(true, true),
    Kind::Integer,
    Kind::Boolean,
    Kind::User,
    Kind::RoomAlias,
    Kind::Room,
    Kind::Event,
    Kind::ServerName,
    Kind::Text,
];

const fn literal(equal: bool, text: bool) -> Kind {
    Kind::Literal { equal, text }
}

/// The facts of a word, one for each of ten bits.
fn facts(bits: u16) -> WordFacts {
    let [
        quoted,
        mentioned,
        mixed,
        integer,
        boolean,
        user,
        room_alias,
        room,
        event,
        server_name,
    ] = std::array::from_fn(|at| bits >> at & 1 == 1);
    WordFacts {
        quoted,
        mentioned,
        mixed,
        integer,
        boolean,
        user,
        room_alias,
        room,
        event,
        server_name,
    }
}

/// Whether the word can be read as this variant at all, and how far behind the
/// best that is.
fn rank(kind: Kind, word: WordFacts) -> Option<u8> {
    // "What a mention says is no literal, number, boolean or server name."
    let typed = !word.mentioned && !word.mixed;
    // "a word with a part of a mention [...] is text or nothing".
    let whole = !word.mixed;
    let (can, rank) = match kind {
        Kind::Literal { equal, text } => (typed && equal && (text || !word.quoted), 0),
        Kind::Integer => (typed && word.integer, 2),
        Kind::Boolean => (typed && word.boolean, 3),
        Kind::User => (whole && word.user, 4),
        Kind::RoomAlias => (whole && word.room_alias, 5),
        Kind::Room => (whole && word.room, 6),
        Kind::Event => (whole && word.event, 7),
        Kind::ServerName => (typed && word.server_name, 8),
        // "In quotation marks [...] a text goes before all else."
        Kind::Text => (true, if word.quoted { 1 } else { 9 }),
    };
    can.then_some(rank)
}

#[test]
fn a_word_is_the_variant_the_design_says() {
    let words: Vec<WordFacts> = (0..1 << 10).map(facts).collect();
    let ranks: Vec<[Option<u8>; 12]> = (words.iter())
        .map(|&word| KINDS.map(|kind| rank(kind, word)))
        .collect();
    let places: [usize; 12] = std::array::from_fn(|at| at);
    for listed in lists(&places, 3) {
        let kinds: Vec<Kind> = listed.iter().map(|&at| KINDS[at]).collect();
        for (&word, ranks) in words.iter().zip(&ranks) {
            // Of two alike `min` gives the first listed.
            let best = (listed.iter().enumerate())
                .filter_map(|(at, &kind)| ranks[kind].map(|rank| (rank, at)))
                .min()
                .map(|(_, at)| at);
            assert_eq!(fit(&kinds, word), best, "{kinds:?} for {word:?}");
        }
    }
}

// BO-8: parameters.

/// What `kept` should answer.
fn kept_parameters(parameters: &[ParameterFacts]) -> Option<Vec<usize>> {
    let keys: HashSet<u64> = parameters.iter().map(|p| p.key).collect();
    let hides = |p: &ParameterFacts| {
        if p.readable {
            !p.default_fits
        } else {
            !p.optional
        }
    };
    if keys.len() < parameters.len() || parameters.iter().any(hides) {
        return None;
    }
    let mut places: Vec<usize> = (0..parameters.len()).collect();
    places.retain(|&at| parameters[at].readable);
    places.retain(|&at| parameters[at].typable || !parameters[at].optional);
    Some(places)
}

fn parameter(key: u64, bits: u8) -> ParameterFacts {
    let [optional, readable, default_fits, typable] = std::array::from_fn(|at| bits >> at & 1 == 1);
    ParameterFacts {
        key,
        optional,
        readable,
        default_fits,
        typable,
    }
}

#[test]
fn a_command_keeps_the_parameters_the_design_says() {
    let tally = Tally::default();
    let agree = |parameters: &[ParameterFacts]| {
        let wanted = kept_parameters(parameters);
        tally.count(match &wanted {
            None => "hidden",
            Some(places) if places.len() < parameters.len() => "some left out",
            Some(_) => "all kept",
        });
        assert_eq!(kept(parameters), wanted, "{parameters:?}");
    };
    let one: Vec<ParameterFacts> = (0..3)
        .flat_map(|key| (0..16).map(move |bits| parameter(key, bits)))
        .collect();
    for parameters in lists(&one, 3) {
        agree(&parameters);
    }
    // Longer lists, mostly of parameters that hide nothing, with few or many
    // keys and the largest ones.
    let key = prop_oneof![6 => 0_u64..200, 1 => u64::MAX - 2..=u64::MAX];
    let bits = prop_oneof![30 => select(vec![6_u8, 7, 14, 15, 1, 9, 13]), 1 => 0_u8..16];
    let long = (key, bits).prop_map(|(key, bits)| parameter(key, bits));
    random(4_000, prop::collection::vec(long, 0..14), |parameters| {
        agree(&parameters);
        Ok(())
    });
    tally.saw(&["hidden", "some left out", "all kept"]);
}

// BO-9, BO-10 and BO-12: what is offered, what a name means and how the menu
// writes it.

/// The bots of the room: their localparts and servers, and the numbers of the
/// two. The numbers of bots, localparts and names overlap, as each kind is
/// counted from 0.
const BOTS: [(&str, &str, u64); 3] = [
    ("poll", "a.example.org", 1),
    ("poll", "b.example.org", 1),
    ("gate", "a.example.org", 0),
];

const NAMES: [&str; 2] = ["ban", "ask"];

/// What `offered` should answer.
fn offered_places(described: &[Described]) -> Vec<usize> {
    let mut seen = HashSet::new();
    let places = described.iter().enumerate().filter(|(_, one)| {
        one.joined && one.usable && seen.insert((one.command.bot, one.command.name))
    });
    places.map(|(at, _)| at).collect()
}

/// What `resolve` should answer, where `places` are those that are offered.
fn meant(
    own: bool,
    asked: Asked,
    name: u64,
    described: &[Described],
    places: &[usize],
) -> Resolved {
    if own && asked == Asked::Plain {
        return Resolved::Own;
    }
    let mut found = places.to_vec();
    found.retain(|&at| described[at].command.name == name);
    found.retain(|&at| match asked {
        Asked::Plain => true,
        Asked::Local(local) => described[at].command.local == local,
        Asked::Bot(bot) => described[at].command.bot == bot,
        Asked::Nobody => false,
    });
    match found[..] {
        [] => Resolved::Unknown,
        [at] => Resolved::Bot(at),
        _ => Resolved::Ambiguous,
    }
}

fn number(at: usize) -> u64 {
    u64::try_from(at).expect("a small number")
}

/// What a typed handle asks for: the name, and what stands behind the first
/// `@`, as the shell is to tell them.
fn typed(handle: &str, described: &[Described]) -> (u64, Asked) {
    let (name, bot) = match handle.split_once('@') {
        Some((name, bot)) => (name, Some(bot)),
        None => (handle, None),
    };
    let name = NAMES.iter().position(|&n| n == name).map_or(99, number);
    let mut bots = described.iter().map(|one| {
        let at = usize::try_from(one.command.bot).expect("a small number");
        (one.command.bot, BOTS[at])
    });
    let asked = bot.map_or(Asked::Plain, |bot| {
        bots.find_map(|(which, (localpart, server, local))| {
            if bot == localpart {
                Some(Asked::Local(local))
            } else if bot.split_once(':') == Some((localpart, server)) {
                Some(Asked::Bot(which))
            } else {
                None
            }
        })
        .unwrap_or(Asked::Nobody)
    });
    (name, asked)
}

/// One of the three bots' two commands, in the room or not and usable or not.
fn description(bot: usize, name: usize, joined: bool, usable: bool) -> Described {
    Described {
        command: BotCommand {
            bot: number(bot),
            local: BOTS[bot].2,
            name: number(name),
        },
        joined,
        usable,
    }
}

/// BO-9, BO-10 and BO-12 for one list.
fn is_offered_and_meant(tally: &Tally, described: &[Described]) {
    let places = offered_places(described);
    assert_eq!(offered(described), places, "{described:?}");
    let asked = [
        Asked::Plain,
        Asked::Local(0),
        Asked::Local(1),
        Asked::Local(2),
        Asked::Bot(0),
        Asked::Bot(1),
        Asked::Bot(2),
        Asked::Bot(3),
        Asked::Nobody,
    ];
    for own in [false, true] {
        for asked in asked {
            for name in 0..=2 {
                let answer = resolve(own, asked, name, described);
                assert_eq!(
                    answer,
                    meant(own, asked, name, described, &places),
                    "own {own}, {asked:?}, name {name} of {described:?}"
                );
                tally.count(match answer {
                    Resolved::Own => "own",
                    Resolved::Bot(_) => "a bot's",
                    Resolved::Ambiguous => "ambiguous",
                    Resolved::Unknown => "unknown",
                });
            }
        }
        for at in 0..described.len() {
            // The menu's three forms, typed.
            let BotCommand { bot, name, .. } = described[at].command;
            let name = NAMES[usize::try_from(name).expect("a small number")];
            let (localpart, server, _) = BOTS[usize::try_from(bot).expect("a small number")];
            let forms = [
                (Written::Name, name.to_owned()),
                (Written::Local, format!("{name}@{localpart}")),
                (Written::Whole, format!("{name}@{localpart}:{server}")),
            ];
            let shortest = forms.iter().find(|(_, handle)| {
                let (name, asked) = typed(handle, described);
                meant(own, asked, name, described, &places) == Resolved::Bot(at)
            });
            let form = written(own, at, described);
            assert_eq!(
                form,
                shortest.map(|&(form, _)| form),
                "own {own}, at {at} of {described:?}"
            );
            assert_eq!(form.is_some(), places.contains(&at));
            // The core reads what the core says to write.
            for (which, handle) in &forms {
                let (name, asked) = typed(handle, described);
                let reads = resolve(own, asked, name, described) == Resolved::Bot(at);
                if form == Some(*which) {
                    assert!(reads, "{handle} of {described:?}");
                    break;
                }
                assert!(!reads, "{handle} is shorter, of {described:?}");
            }
            tally.count(match form {
                None => "no form",
                Some(Written::Name) => "/name",
                Some(Written::Local) => "/name@localpart",
                Some(Written::Whole) => "/name@localpart:server",
            });
        }
        // There is no such description.
        for at in [described.len(), described.len() + 1, usize::MAX] {
            assert_eq!(written(own, at, described), None);
        }
    }
}

/// Every list of up to three descriptions, each in the room or not and usable
/// or not, and every list of four, where the hidden ones take turns at why.
#[test]
fn every_short_list_of_commands_means_what_the_design_says() {
    let tally = Tally::default();
    let mut commands = Vec::new();
    for bot in 0..BOTS.len() {
        for name in 0..NAMES.len() {
            commands.push((bot, name));
        }
    }
    let states = [(true, true), (true, false), (false, true), (false, false)];
    let one: Vec<Described> = (commands.iter())
        .flat_map(|&(bot, name)| states.map(|(j, u)| description(bot, name, j, u)))
        .collect();
    for described in lists(&one, 3) {
        is_offered_and_meant(&tally, &described);
    }
    let one: Vec<(usize, usize, bool)> = (commands.iter())
        .flat_map(|&(bot, name)| [(bot, name, true), (bot, name, false)])
        .collect();
    let mut hidden = states[1..].iter().cycle();
    for list in lists(&one, 4).iter().filter(|list| list.len() == 4) {
        let described: Vec<Described> = (list.iter())
            .map(|&(bot, name, is_offered)| {
                let &(joined, usable) = if is_offered {
                    &states[0]
                } else {
                    hidden.next().expect("an endless row")
                };
                description(bot, name, joined, usable)
            })
            .collect();
        is_offered_and_meant(&tally, &described);
    }
    tally.saw(&[
        "own",
        "a bot's",
        "ambiguous",
        "unknown",
        "no form",
        "/name",
        "/name@localpart",
        "/name@localpart:server",
    ]);
}

/// Longer lists, in which one bot may come with several numbers for its
/// localpart: two descriptions are of one command if bot and name are the
/// same, and only what is offered can be meant.
#[test]
fn random_lists_of_commands_mean_what_the_design_says() {
    let small = || prop_oneof![8 => 0_u64..4, 1 => Just(u64::MAX)];
    let shown = || prop::bool::weighted(0.8);
    let one = (small(), small(), small(), shown(), shown()).prop_map(
        |(bot, local, name, joined, usable)| Described {
            command: BotCommand { bot, local, name },
            joined,
            usable,
        },
    );
    let asked = prop_oneof![
        1 => Just(Asked::Plain),
        3 => small().prop_map(Asked::Local),
        3 => small().prop_map(Asked::Bot),
        1 => Just(Asked::Nobody),
    ];
    let lists = (
        prop::collection::vec(one, 0..14),
        asked,
        small(),
        any::<bool>(),
    );
    random(8_000, lists, |(described, asked, name, own)| {
        let places = offered_places(&described);
        prop_assert_eq!(&offered(&described), &places);
        prop_assert_eq!(
            resolve(own, asked, name, &described),
            meant(own, asked, name, &described, &places),
            "{:?}",
            described
        );
        for at in 0..described.len() {
            let BotCommand { bot, local, name } = described[at].command;
            let forms = [
                (Written::Name, Asked::Plain),
                (Written::Local, Asked::Local(local)),
                (Written::Whole, Asked::Bot(bot)),
            ];
            let shortest = forms.into_iter().find(|&(_, asked)| {
                meant(own, asked, name, &described, &places) == Resolved::Bot(at)
            });
            prop_assert_eq!(
                written(own, at, &described),
                shortest.map(|(form, _)| form),
                "at {} of {:?}",
                at,
                described
            );
        }
        Ok(())
    });
}

// BO-13: what can be typed.

#[test]
fn a_key_is_letters_digits_and_hyphens_of_ascii() {
    let whole = Regex::new(r"\A[A-Za-z0-9][A-Za-z0-9-]*\z".to_owned());
    // A byte outside ASCII as a character that is not of ASCII either.
    let wanted = |key: &[u8]| {
        let key: String = key.iter().map(|&byte| char::from(byte)).collect();
        whole.is_match(&key)
    };
    assert!(!key_typable(b""));
    for first in 0..=u8::MAX {
        for key in [
            vec![first],
            vec![b'a', first, b'9'],
            vec![b'a', b'-', first],
        ] {
            assert_eq!(key_typable(&key), wanted(&key), "{key:?}");
        }
        for second in 0..=u8::MAX {
            let key = [first, second];
            assert_eq!(key_typable(&key), wanted(&key), "{key:?}");
        }
    }
    for key in ["--", "a--b-", "-a", "dry-run", "dry_run", "é", "a\n", "a "] {
        assert_eq!(
            key_typable(key.as_bytes()),
            wanted(key.as_bytes()),
            "{key:?}"
        );
    }
}

/// CL-1's white space and CL-8's.
const SPACES: [(char, char); 14] = [
    (' ', ' '),
    ('\t', '\t'),
    ('\n', '\n'),
    ('\r', '\r'),
    ('\u{b}', '\u{c}'),
    ('\u{a0}', '\u{a0}'),
    ('\u{1680}', '\u{1680}'),
    ('\u{2000}', '\u{200b}'),
    ('\u{2028}', '\u{2028}'),
    ('\u{2029}', '\u{2029}'),
    ('\u{202f}', '\u{202f}'),
    ('\u{205f}', '\u{205f}'),
    ('\u{3000}', '\u{3000}'),
    ('\u{feff}', '\u{feff}'),
];

/// BO-13's characters that are not seen or turn the direction of text.
const UNSEEN: [(char, char); 10] = [
    ('\u{80}', '\u{9f}'),
    ('\u{ad}', '\u{ad}'),
    ('\u{61c}', '\u{61c}'),
    ('\u{180e}', '\u{180e}'),
    ('\u{200b}', '\u{200f}'),
    ('\u{2028}', '\u{202e}'),
    ('\u{2060}', '\u{206f}'),
    ('\u{fe00}', '\u{fe0f}'),
    ('\u{feff}', '\u{feff}'),
    ('\u{e0000}', '\u{e0fff}'),
];

/// The characters that no name may hold.
fn never_in_a_name() -> HashSet<char> {
    let ranges = SPACES.iter().chain(&UNSEEN);
    let listed = ranges.flat_map(|&(first, last)| first..=last);
    let controls = ('\0'..=char::MAX).filter(|c| c.is_control());
    listed.chain(controls).chain(['@']).collect()
}

/// Every character there is, alone, at a name's start, within it and at its
/// end.
#[test]
fn every_character_is_typed_in_a_name_or_not_as_the_design_says() {
    let never = never_in_a_name();
    let mut name = String::new();
    for c in '\0'..=char::MAX {
        let may = !never.contains(&c);
        // What the standard library calls white space is on the lists.
        assert!(!(may && c.is_whitespace()), "{c:?}");
        for (before, behind, starts) in [("", "", true), ("", "b", true), ("a", "b", false)] {
            name.clear();
            name.push_str(before);
            name.push(c);
            name.push_str(behind);
            let wanted = may && !(starts && c == '/');
            assert_eq!(name_typable(name.as_bytes()), wanted, "{name:?}");
        }
    }
    assert!(!name_typable(b""));
}

#[test]
fn random_names_can_be_typed_or_not_as_the_design_says() {
    let never = never_in_a_name();
    let tally = Tally::default();
    // The neighbours of the lists' ends, and characters whose bytes in UTF-8
    // are nearly those of one that is hidden.
    let chars: Vec<char> = SPACES
        .iter()
        .chain(&UNSEEN)
        .flat_map(|&(first, last)| {
            let ends = [u32::from(first), u32::from(last)];
            ends.map(|end| [end.checked_sub(1), Some(end), Some(end + 1)])
        })
        .flatten()
        .filter_map(|c| c.and_then(char::from_u32))
        .collect();
    let c = prop_oneof![
        12 => select("ab-_./:!é中б😀".chars().collect::<Vec<_>>()),
        1 => select(chars),
        1 => any::<char>(),
    ];
    let names = prop::collection::vec(c, 0..9).prop_map(String::from_iter);
    random(12_000, names, |name| {
        let wanted =
            !name.is_empty() && !name.starts_with('/') && !name.chars().any(|c| never.contains(&c));
        prop_assert_eq!(name_typable(name.as_bytes()), wanted, "{:?}", name);
        tally.count(if wanted { "typable" } else { "not typable" });
        Ok(())
    });
    tally.saw(&["typable", "not typable"]);
}

// BO-14: shapes.

/// All sixteen, written down.
#[test]
fn every_shape_takes_what_the_design_says() {
    const NO: bool = false;
    const YES: bool = true;
    // Whether it is an array, a boolean and a free string, and whether its
    // default is `true`; what it takes as a flag and as a required parameter.
    let shapes = [
        ([NO, NO, NO, NO], Takes::One, Fill::One),
        ([NO, NO, NO, YES], Takes::One, Fill::One),
        ([NO, NO, YES, NO], Takes::One, Fill::Text),
        ([NO, NO, YES, YES], Takes::One, Fill::Text),
        ([NO, YES, NO, NO], Takes::Nothing, Fill::One),
        ([NO, YES, NO, YES], Takes::One, Fill::One),
        // No type is both, but each function reads its own fact.
        ([NO, YES, YES, NO], Takes::Nothing, Fill::Text),
        ([NO, YES, YES, YES], Takes::One, Fill::Text),
        ([YES, NO, NO, NO], Takes::Many, Fill::Many),
        ([YES, NO, NO, YES], Takes::Many, Fill::Many),
        ([YES, NO, YES, NO], Takes::Many, Fill::Many),
        ([YES, NO, YES, YES], Takes::Many, Fill::Many),
        ([YES, YES, NO, NO], Takes::Many, Fill::Many),
        ([YES, YES, NO, YES], Takes::Many, Fill::Many),
        ([YES, YES, YES, NO], Takes::Many, Fill::Many),
        ([YES, YES, YES, YES], Takes::Many, Fill::Many),
    ];
    let told: HashSet<[bool; 4]> = shapes.iter().map(|&(shape, ..)| shape).collect();
    assert_eq!(told.len(), 16);
    for ([array, boolean, text, default_true], flag, required) in shapes {
        let shape = Shape {
            array,
            boolean,
            text,
            default_true,
        };
        assert!(takes(shape) == flag, "as a flag: {shape:?}");
        assert!(fill(shape) == required, "as a required one: {shape:?}");
    }
}

// A whole draft: component 114's flags first, and then the words.

/// The shape of a parameter that is no array, whose default is not `true`.
fn plain(boolean: bool, text: bool) -> Shape {
    Shape {
        array: false,
        boolean,
        text,
        default_true: false,
    }
}

/// Reads a draft of a command with the optional parameters `quiet`, a boolean,
/// `at`, a number, and `tag`, an array, with the table that the design has the
/// shell make of them. Answers the reading and where the values start.
fn read_draft(draft: &str) -> Result<(Reading, usize), (MistakeKind, usize)> {
    let array = Shape {
        array: true,
        ..plain(false, false)
    };
    let flags = [
        ("quiet", plain(true, false)),
        ("at", plain(false, false)),
        ("tag", array),
    ]
    .map(|(key, shape)| {
        assert!(key_typable(key.as_bytes()));
        Flag {
            long: key.as_bytes(),
            short: None,
            takes: takes(shape),
        }
    });
    let table = Table {
        flags: &flags,
        arguments: Arguments::None,
        follows: Follows::Reason {
            needed: false,
            flag: None,
        },
    };
    let Draft::Command { rest, .. } = split_draft(draft.as_bytes()) else {
        panic!("no command: {draft:?}");
    };
    match read(&table, draft.as_bytes(), rest, &[]) {
        Ok(reading) => {
            let from = reading.rest.unwrap_or(draft.len());
            Ok((reading, from))
        }
        Err(mistake) => Err((mistake.kind, mistake.span.start)),
    }
}

/// The words of a draft from `from` on, none of them broken.
fn words_from(draft: &str, from: usize) -> Vec<Span> {
    value_words(draft.as_bytes(), &[], from).expect("whole words")
}

/// The texts of the required parameters of a draft whose values start at
/// `from` and go round: of a free string that got several words the draft as it
/// is written, and else what each word stands for.
fn values(draft: &str, from: usize, required: &[Fill]) -> Vec<Vec<String>> {
    let words = words_from(draft, from);
    let shares = share(words.len(), required).expect("they go round");
    let word = |span: &Span| {
        String::from_utf8(unquote(draft.as_bytes(), &[], *span)).expect("no character is cut")
    };
    (shares.iter().zip(required))
        .map(|(share, &fill)| match &words[share.from..share.to] {
            [first, .., last] if fill == Fill::Text => {
                vec![part(draft, first.start, last.end).to_owned()]
            }
            words => words.iter().map(word).collect(),
        })
        .collect()
}

#[test]
fn what_looks_like_a_flag_is_one_a_word_or_refused() {
    let array = Shape {
        array: true,
        ..plain(false, false)
    };
    let list = [fill(plain(false, false)), fill(array)];
    let free = [fill(plain(false, false)), fill(plain(false, true))];
    let words = ["tea", "-5", "'a b'", "c"];
    let texts = ["tea", "-5", "a b", "c"];
    for token in [
        "--quiet",
        "--at=5",
        "--tag=x",
        "--zzz",
        "-q",
        "\u{2014}quiet",
    ] {
        let flag = ["--quiet", "--at=5", "--tag=x"]
            .iter()
            .position(|&f| f == token);
        for at in 0..=words.len() {
            let line = |token: &str| {
                let mut line = words.to_vec();
                line.insert(at, token);
                line.join(" ")
            };
            let mut with_token = texts.to_vec();
            with_token.insert(at, token);

            // As it is.
            let draft = format!("/poll {}", line(token));
            let start = draft.find(token).expect("it stands there");
            match (read_draft(&draft), flag) {
                (Ok((reading, from)), Some(flag)) if at == 0 => {
                    let given: Vec<usize> = reading.flags.iter().map(|given| given.flag).collect();
                    assert_eq!(given, [flag], "{draft:?}");
                    let got = values(&draft, from, &list);
                    assert_eq!(got.concat(), texts, "{draft:?}");
                }
                (Err((kind, place)), _) if at > 0 || flag.is_none() => {
                    // In front of the values a dash made longer is no flag, but
                    // starts the values, so it is refused as one behind.
                    let unknown = at == 0 && token.starts_with('-');
                    if unknown {
                        assert!(matches!(kind, MistakeKind::UnknownFlag), "{draft:?}");
                    } else {
                        assert!(matches!(kind, MistakeKind::FlagInReason), "{draft:?}");
                        assert_eq!(place, start, "{draft:?}");
                    }
                }
                (answer, _) => panic!("{draft:?} is {}", answer.is_ok()),
            }

            // In quotation marks, and behind `--`: a word at each place.
            for draft in [
                format!("/poll {}", line(&quoted('"', token))),
                format!("/poll -- {}", line(token)),
                format!("/poll --quiet --tag a --tag b --\n{}", line(token)),
            ] {
                let read = read_draft(&draft).map_err(|(_, place)| place);
                let (reading, from) = read.expect("a word");
                let flags = if draft.contains("--tag a") { 3 } else { 0 };
                assert_eq!(reading.flags.len(), flags, "{draft:?}");
                let got = values(&draft, from, &list);
                assert_eq!(got.len(), 2);
                assert_eq!(got[0].len(), 1);
                assert_eq!(got.concat(), with_token, "{draft:?}");
                // A last free string goes out as written, marks included.
                let got = values(&draft, from, &free);
                assert_eq!(got[0], [with_token[0]], "{draft:?}");
                assert_eq!(got[1].len(), 1);
                assert!(draft.ends_with(&got[1][0]), "{draft:?}");
                assert_eq!(got[1][0].matches('\'').count(), 2, "{draft:?}");
            }
        }
    }
}

/// D920's plan, and what a draft without values is.
#[test]
fn the_design_s_drafts_are_read_as_it_says() {
    use Fill::{Many, One, Text};
    let draft = "/poll -- --quiet or not";
    let (_, from) = read_draft(draft).expect("a word");
    assert_eq!(from, 9);
    let got = values(draft, from, &[Many]);
    assert_eq!(got, [["--quiet", "or", "not"]]);
    // "`/remind tea --at 5` is not sent with the string `tea --at 5`".
    let refused = read_draft("/remind tea --at 5");
    assert!(matches!(refused, Err((MistakeKind::FlagInReason, 12))));
    // The one word of a free string goes out without its marks.
    let draft = "/say \"--at 5\"";
    let (_, from) = read_draft(draft).expect("a word");
    assert_eq!(values(draft, from, &[Text]), [["--at 5"]]);
    // "With `needed: false` the answer to a missing value is `share`'s, which
    // names the parameter."
    for draft in ["/poll", "/poll ", "/poll --quiet", "/poll --"] {
        let (reading, from) = read_draft(draft).expect("nothing is wrong yet");
        assert_eq!(reading.rest, None);
        let missing = Misfit::Missing { parameter: 0 };
        let words = words_from(draft, from).len();
        assert_eq!(share(words, &[One, Text]), Err(missing), "{draft:?}");
    }
}

/// BO-13 with component 114: a key that can be typed is found as the flag it
/// is, and a name and a localpart that can be typed are a handle that is one
/// word with one `@`.
#[test]
fn what_can_be_typed_is_read_back() {
    let keys = "[A-Za-z0-9-]{1,5}".prop_filter("typable", |key| key_typable(key.as_bytes()));
    random(2_000, keys, |key| {
        let flags = [Flag {
            long: key.as_bytes(),
            short: None,
            takes: Takes::Nothing,
        }];
        let table = Table {
            flags: &flags,
            arguments: Arguments::None,
            follows: Follows::Nothing,
        };
        let draft = format!("--{key}");
        let given = read(&table, draft.as_bytes(), 0, &[]).map(|reading| reading.flags.len());
        prop_assert!(matches!(given, Ok(1)), "{:?}", key);
        Ok(())
    });
    let part = || {
        prop_oneof![2 => "[a-z/:'\"é -]{1,5}", 1 => any::<String>()]
            .prop_filter("typable", |name| name_typable(name.as_bytes()))
    };
    random(2_000, (part(), part()), |(name, localpart)| {
        let draft = format!("/{name}@{localpart}:example.org");
        let Draft::Command { name_end, .. } = split_draft(draft.as_bytes()) else {
            return Err(TestCaseError::fail(format!("no command: {draft:?}")));
        };
        prop_assert_eq!(name_end, draft.len());
        prop_assert_eq!(draft.matches('@').count(), 1);
        Ok(())
    });
}

// Anything at all.

/// BO-11: nothing panics, whatever is given. The words are also those of the
/// second reader, which takes any bytes, and exactly an offset past the end and
/// mentions that are no mention list are `Malformed`.
#[test]
fn anything_at_all_has_an_answer() {
    let (tally, quotation) = (Tally::default(), quotation());
    let byte = prop_oneof![
        4 => select(b"\"'\\ \t\n-@/ayes01".to_vec()),
        1 => select(vec![0xe2_u8, 0x80, 0x8b, 0xc2, 0xa0, 0xf3, 0xef, 0xbb, 0xbf]),
        1 => any::<u8>(),
    ];
    let offset = || prop_oneof![12 => 0_usize..14, 1 => any::<usize>(), 1 => Just(usize::MAX)];
    let mentions = prop_oneof![
        1 => prop::collection::vec((offset(), offset()), 0..3),
        // Mostly a mention list.
        2 => prop::collection::btree_set(0_usize..12, 0..5).prop_map(|ends| {
            let ends: Vec<usize> = ends.into_iter().collect();
            ends.as_chunks().0.iter().map(|&[start, end]| (start, end)).collect()
        }),
    ];
    let cases = (
        prop::collection::vec(byte, 0..14),
        mentions,
        (offset(), offset(), offset()),
        prop::collection::vec(select(&FILLS[..]), 0..6),
    );
    random(
        12_000,
        cases,
        |(text, mentions, (from, word, words), parameters)| {
            let answer = value_words(&text, &mention_list(&mentions), from);
            prop_assert_eq!(
                &answer,
                &second_reader(&quotation, &text, &mentions, from),
                "{:?} from {}, mentions {:?}",
                text,
                from,
                mentions
            );
            tally.count(match answer {
                Err(BrokenWords::Malformed) => "malformed",
                Err(_) => "broken",
                Ok(_) => "whole",
            });
            let shared = share(words, &parameters);
            let reach = parameter_at(word, words, &parameters);
            if word >= words {
                // Silent: a word that is not there is for none.
                prop_assert_eq!(reach, None);
            } else if let Ok(shares) = &shared {
                prop_assert_eq!(reach.map(|reach| reach.last), holder(shares, word));
            }
            prop_assert_eq!(whole_number(&text), parsed(&text));
            prop_assert!(truth(&text).is_none() || text.is_ascii());
            prop_assert!(!key_typable(&text) || name_typable(&text));
            Ok(())
        },
    );
    tally.saw(&["malformed", "broken", "whole"]);
}
