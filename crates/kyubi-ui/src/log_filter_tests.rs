// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::log_filter` (component 45 of
//! verification.md, LV-1 to LV-16; D77), kept in the shell that calls it
//! because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! Written by the log view's implementer, by neither Verus role, from
//! [plans/log-viewer.md](../../../docs/plans/log-viewer.md), D106, the
//! prose of LV-1 to LV-16 and Q363's readings, without reading the
//! specification functions. A matcher and a rewriter written here with the
//! standard library alone stand beside the core's: the plan's example
//! query and each key's cases against records of chosen shapes, negated
//! and malformed terms and case variants, then random queries and records
//! against both. Tested here, verified in `kyubi-core`.

use kyubi_core::log_filter::{Level, Problem, Shape, keeps, parse, with_account, with_level};
use proptest::prelude::*;

/// The keys of keyed terms (LV-2).
const KEYS: [&str; 7] = ["level", "name", "target", "acct", "age", "since", "has"];

/// The level names, most severe first.
const LEVELS: [&str; 5] = ["error", "warn", "info", "debug", "trace"];

/// The time the tests pass as the shell's clock.
const NOW: u64 = 10_000_000_000;

/// Why a term was ignored, as this model says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Why {
    LoneMinus,
    EmptyValue,
    UnknownLevel,
    NotANumber,
    BadUnit,
    TooLarge,
}

fn why(problem: Problem) -> Why {
    match problem {
        Problem::LoneMinus => Why::LoneMinus,
        Problem::EmptyValue => Why::EmptyValue,
        Problem::UnknownLevel => Why::UnknownLevel,
        Problem::NotANumber => Why::NotANumber,
        Problem::BadUnit => Why::BadUnit,
        Problem::TooLarge => Why::TooLarge,
    }
}

/// What a well-formed term tests, as this model reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Test {
    /// A level's place in [`LEVELS`].
    Level(usize),
    Name(Vec<u8>),
    Target(Vec<u8>),
    Acct(Vec<u8>),
    NoAcct,
    Age(u64),
    Since(u64),
    Has(Vec<u8>),
    Word(Vec<u8>),
}

impl Test {
    /// The key a term is grouped under (LV-11): `acct:none` with `acct:`;
    /// `None` for a bare word, which is a group of its own (Q363 (a), as
    /// amended after the audit).
    fn group(&self) -> Option<usize> {
        match self {
            Self::Level(_) => Some(0),
            Self::Name(_) => Some(1),
            Self::Target(_) => Some(2),
            Self::Acct(_) | Self::NoAcct => Some(3),
            Self::Age(_) => Some(4),
            Self::Since(_) => Some(5),
            Self::Has(_) => Some(6),
            Self::Word(_) => None,
        }
    }
}

/// A record's shape as the tests choose it.
#[derive(Clone, Debug)]
struct Rec {
    seq: u64,
    time_ms: u64,
    /// A place in [`LEVELS`].
    level: usize,
    target: &'static str,
    name: &'static str,
    span_fields: Vec<&'static str>,
    fields: Vec<&'static str>,
    account: Option<&'static str>,
}

impl Rec {
    fn shape(&self) -> Shape {
        let bytes = |list: &[&str]| list.iter().map(|s| s.as_bytes().to_vec()).collect();
        Shape {
            seq: self.seq,
            time_ms: self.time_ms,
            level: [
                Level::Error,
                Level::Warn,
                Level::Info,
                Level::Debug,
                Level::Trace,
            ][self.level],
            target: self.target.as_bytes().to_vec(),
            name: self.name.as_bytes().to_vec(),
            span_fields: bytes(&self.span_fields),
            fields: bytes(&self.fields),
            account: self.account.map(|a| a.as_bytes().to_vec()),
        }
    }
}

/// LV-1: the maximal runs of bytes that are not ASCII whitespace.
fn terms(text: &[u8]) -> Vec<&[u8]> {
    text.split(u8::is_ascii_whitespace)
        .filter(|t| !t.is_empty())
        .collect()
}

/// Digits as a number, or `TooLarge`.
fn number(digits: &[u8]) -> Result<u64, Why> {
    digits.iter().try_fold(0_u64, |n, d| {
        n.checked_mul(10)
            .and_then(|n| n.checked_add(u64::from(d - b'0')))
            .ok_or(Why::TooLarge)
    })
}

/// LV-2: one term's reading, negated or not.
fn read(term: &[u8]) -> Result<(bool, Test), Why> {
    let (negated, proper) = match term.strip_prefix(b"-") {
        Some(rest) => (true, rest),
        None => (false, term),
    };
    if proper.is_empty() {
        return Err(Why::LoneMinus);
    }
    let word = Ok((negated, Test::Word(proper.to_vec())));
    let Some(colon) = proper.iter().position(|b| *b == b':') else {
        return word;
    };
    let (key, value) = (&proper[..colon], &proper[colon + 1..]);
    let Some(key) = KEYS.iter().find(|k| k.as_bytes().eq_ignore_ascii_case(key)) else {
        return word;
    };
    if value.is_empty() {
        return Err(Why::EmptyValue);
    }
    let test = match *key {
        "level" => Test::Level(
            LEVELS
                .iter()
                .position(|l| l.as_bytes().eq_ignore_ascii_case(value))
                .ok_or(Why::UnknownLevel)?,
        ),
        "name" => Test::Name(value.to_vec()),
        "target" => Test::Target(value.to_vec()),
        "acct" if value.eq_ignore_ascii_case(b"none") => Test::NoAcct,
        "acct" => Test::Acct(value.to_vec()),
        "age" => {
            let digits = value.iter().take_while(|b| b.is_ascii_digit()).count();
            if digits == 0 {
                return Err(Why::NotANumber);
            }
            let unit = match &value[digits..] {
                b"s" => Some(1_000),
                b"m" => Some(60_000),
                b"h" => Some(3_600_000),
                _ => None,
            };
            match (number(&value[..digits]), unit) {
                (Ok(n), Some(ms)) => Test::Age(n.checked_mul(ms).ok_or(Why::TooLarge)?),
                // Reading 8 of section 45: a wrong unit before a number too
                // large.
                (_, None) => return Err(Why::BadUnit),
                (Err(_), Some(_)) => return Err(Why::TooLarge),
            }
        }
        "since" if value.iter().all(u8::is_ascii_digit) => Test::Since(number(value)?),
        "since" => return Err(Why::NotANumber),
        _ => Test::Has(value.to_vec()),
    };
    Ok((negated, test))
}

/// A query as the model reads it: each well-formed term, negated or not.
type ModelQuery = Vec<(bool, Test)>;

/// LV-3: the well-formed terms in order, and each malformed one's place
/// and why.
fn model_parse(text: &[u8]) -> (ModelQuery, Vec<(usize, Why)>) {
    let mut query = Vec::new();
    let mut malformed = Vec::new();
    for (at, term) in terms(text).into_iter().enumerate() {
        match read(term) {
            Ok(t) => query.push(t),
            Err(w) => malformed.push((at, w)),
        }
    }
    (query, malformed)
}

fn starts_folded(s: &[u8], p: &[u8]) -> bool {
    s.len() >= p.len() && s[..p.len()].eq_ignore_ascii_case(p)
}

fn contains_folded(s: &[u8], w: &[u8]) -> bool {
    w.is_empty() || s.windows(w.len()).any(|at| at.eq_ignore_ascii_case(w))
}

/// LV-7: a record's `acct-id`, its account value when that starts with
/// `acct-` in either case; any other value is no account.
fn acct_id(r: &Rec) -> Option<&[u8]> {
    r.account
        .map(str::as_bytes)
        .filter(|a| starts_folded(a, b"acct-"))
}

/// LV-5 to LV-10: whether a term's test holds for a record.
fn holds(test: &Test, r: &Rec, now: u64) -> bool {
    match test {
        Test::Level(l) => r.level <= *l,
        Test::Name(p) => starts_folded(r.name.as_bytes(), p),
        Test::Target(p) => starts_folded(r.target.as_bytes(), p),
        Test::Acct(t) => acct_id(r).is_some_and(|a| {
            if starts_folded(t, b"acct-") {
                starts_folded(a, t)
            } else {
                starts_folded(a, &[&b"acct-"[..], t.as_slice()].concat())
            }
        }),
        Test::NoAcct => acct_id(r).is_none(),
        Test::Age(ms) => u128::from(r.time_ms) + u128::from(*ms) >= u128::from(now),
        Test::Since(n) => r.seq > *n,
        Test::Has(f) => r
            .span_fields
            .iter()
            .chain(&r.fields)
            .any(|name| name.as_bytes() == f.as_slice()),
        Test::Word(w) => {
            contains_folded(r.name.as_bytes(), w) || contains_folded(r.target.as_bytes(), w)
        }
    }
}

/// LV-4, LV-11, LV-12: kept when every key has a term that holds, every
/// bare word holds, and no negated term holds.
fn model_keeps(query: &[(bool, Test)], r: &Rec, now: u64) -> bool {
    let negated_holds = query.iter().any(|(neg, t)| *neg && holds(t, r, now));
    let keys_hold = (0..7).all(|g| {
        let mut positives = query
            .iter()
            .filter(|(neg, t)| !neg && t.group() == Some(g))
            .peekable();
        positives.peek().is_none() || positives.any(|(_, t)| holds(t, r, now))
    });
    let words_hold = query
        .iter()
        .filter(|(neg, t)| !neg && t.group().is_none())
        .all(|(_, t)| holds(t, r, now));
    !negated_holds && keys_hold && words_hold
}

/// Whether a term is not negated and has the key `key`, well formed or
/// not.
fn positive_of(term: &[u8], key: &str) -> bool {
    !term.starts_with(b"-")
        && term
            .iter()
            .position(|b| *b == b':')
            .is_some_and(|c| term[..c].eq_ignore_ascii_case(key.as_bytes()))
}

/// LV-14 and LV-15: the text without its positive `key` terms, then `new`,
/// one space between two terms.
fn rewrite(text: &[u8], key: &str, new: &[u8]) -> Vec<u8> {
    let kept: Vec<&[u8]> = terms(text)
        .into_iter()
        .filter(|t| !positive_of(t, key))
        .chain(std::iter::once(new))
        .collect();
    kept.join(&b' ')
}

fn model_with_account(text: &[u8], tag: &[u8]) -> Option<Vec<u8>> {
    if tag.is_empty() || tag.iter().any(u8::is_ascii_whitespace) {
        return None;
    }
    Some(rewrite(text, "acct", &[&b"acct:"[..], tag].concat()))
}

/// The core's malformed terms: place and why.
fn core_malformed(text: &str) -> Vec<(usize, Why)> {
    parse(text.as_bytes())
        .malformed
        .iter()
        .map(|m| (m.term, why(m.problem)))
        .collect()
}

/// Whether the core keeps `r` for `text`.
fn core_keeps(text: &str, r: &Rec) -> bool {
    keeps(&parse(text.as_bytes()).query, &r.shape(), NOW)
}

/// A record that the plan's example query keeps.
fn kept_by_the_example() -> Rec {
    Rec {
        seq: 7,
        time_ms: NOW - 60_000,
        level: 1,
        target: "matrix_sdk::http",
        name: "net.retry",
        span_fields: vec!["acct"],
        fields: vec!["error"],
        account: Some("acct-3f2a9c00-0000-4000-8000-000000000000"),
    }
}

/// The plan's example query keeps a record that meets every term, and
/// drops it when any one term fails (LV-5 to LV-9, LV-11, LV-12).
#[test]
fn the_plans_example_query() {
    let text = "level:warn name:net. acct:3f2a target:matrix_sdk -name:sync.tick age:5m has:error";
    assert_eq!(core_malformed(text), [] as [(usize, Why); 0]);
    let kept = kept_by_the_example();
    assert!(core_keeps(text, &kept));
    let fails: [(&str, Rec); 6] = [
        (
            "level",
            Rec {
                level: 2,
                ..kept.clone()
            },
        ),
        (
            "name",
            Rec {
                name: "ui.frame",
                ..kept.clone()
            },
        ),
        (
            "acct",
            Rec {
                account: Some("acct-ffff0000"),
                ..kept.clone()
            },
        ),
        (
            "target",
            Rec {
                target: "kyubi_net",
                ..kept.clone()
            },
        ),
        (
            "age",
            Rec {
                time_ms: NOW - 300_001,
                ..kept.clone()
            },
        ),
        (
            "has",
            Rec {
                fields: vec!["errors"],
                ..kept.clone()
            },
        ),
    ];
    for (term, r) in &fails {
        assert!(!core_keeps(text, r), "{term} fails, so {r:?} is dropped");
    }
    // `-name:sync.tick` drops what `name:net.` keeps only when it holds.
    let ticking = Rec {
        name: "sync.tick",
        ..kept.clone()
    };
    assert!(!core_keeps("-name:sync.tick", &ticking));
    assert!(core_keeps("-name:sync.tick", &kept));
}

/// LV-2, LV-3: each malformed term is named with its place and ignored,
/// and the terms around it still filter (LV-4).
#[test]
fn malformed_terms_are_named_and_ignored() {
    let text = "- level: level:loud age:m age:5x age:5ms age:5M since:1x since:18446744073709551616 age:307445734561826m name:net.";
    assert_eq!(
        core_malformed(text),
        [
            (0, Why::LoneMinus),
            (1, Why::EmptyValue),
            (2, Why::UnknownLevel),
            (3, Why::NotANumber),
            (4, Why::BadUnit),
            (5, Why::BadUnit),
            (6, Why::BadUnit),
            (7, Why::NotANumber),
            (8, Why::TooLarge),
            (9, Why::TooLarge),
        ]
    );
    let kept = kept_by_the_example();
    assert!(core_keeps(text, &kept), "name:net. still keeps");
    assert!(!core_keeps(
        text,
        &Rec {
            name: "ui.frame",
            ..kept
        }
    ));
    // Only malformed terms: everything is kept.
    assert!(core_keeps(
        "level: -",
        &Rec {
            name: "ui.frame",
            ..kept_by_the_example()
        }
    ));
    // The largest numbers that fit are well formed.
    assert_eq!(
        core_malformed("since:18446744073709551615 age:307445734561825m"),
        [] as [(usize, Why); 0]
    );
}

/// Q363 (b): keys, level names, prefixes, tags and words are compared
/// without ASCII case, `has:` exactly, and `age:`'s units are small
/// letters only.
#[test]
fn case_variants() {
    let r = kept_by_the_example();
    for text in [
        "LEVEL:WARN",
        "Name:NET.",
        "TARGET:Matrix_SDK",
        "ACCT:3F2A",
        "acct:ACCT-3f2a",
        "RETRY",
        "Has:error",
    ] {
        assert!(core_keeps(text, &r), "{text}");
    }
    assert!(!core_keeps("has:ERROR", &r), "has: is exact");
    // Q363 (c) as amended: a tag is read after `acct-` unless it holds it.
    assert!(!core_keeps("acct:a", &r) && !core_keeps("acct:acc", &r));
    assert!(core_keeps("acct:acct-", &r));
    let other = Rec {
        account: Some("xy-3f2a"),
        ..r.clone()
    };
    assert!(!core_keeps("acct:xy", &other) && core_keeps("acct:none", &other));
    assert!(core_keeps(
        "ACCT:None",
        &Rec {
            account: None,
            ..r.clone()
        }
    ));
    assert!(!core_keeps("acct:none", &r));
    assert!(
        !core_keeps(
            "acct:3f2a",
            &Rec {
                account: None,
                ..r.clone()
            }
        ),
        "no account, no tag"
    );
    assert_eq!(core_malformed("age:5H"), [(0, Why::BadUnit)]);
}

/// Q363 (d), LV-8: `age:` keeps a record exactly that old and one dated
/// after the clock; `since:` keeps the records after the number.
#[test]
fn age_and_since_at_their_edges() {
    let r = kept_by_the_example();
    assert!(core_keeps(
        "age:5m",
        &Rec {
            time_ms: NOW - 300_000,
            ..r.clone()
        }
    ));
    assert!(!core_keeps(
        "age:5m",
        &Rec {
            time_ms: NOW - 300_001,
            ..r.clone()
        }
    ));
    assert!(core_keeps(
        "age:0s",
        &Rec {
            time_ms: NOW + 1,
            ..r.clone()
        }
    ));
    assert!(core_keeps("since:6", &r));
    assert!(!core_keeps("since:7", &r));
}

/// LV-11: one term of each key must hold, and every bare word; LV-12: a
/// negated term of any key drops what it holds for.
#[test]
fn terms_combine_by_key() {
    let r = kept_by_the_example();
    assert!(core_keeps("name:ui. name:net.", &r), "one of a key holds");
    assert!(!core_keeps("name:net. target:kyubi", &r), "every key must");
    assert!(core_keeps("net retry", &r), "every word holds");
    assert!(
        !core_keeps("ui retry", &r),
        "each word must hold (Q363 (a))"
    );
    assert!(
        core_keeps("acct:none acct:3f2a", &r),
        "acct:none goes with acct:"
    );
    assert!(!core_keeps("name:net. -has:error", &r));
    assert!(!core_keeps("-acct:3f2a", &r));
    assert!(!core_keeps(
        "-level:error",
        &Rec {
            level: 0,
            ..r.clone()
        }
    ));
    assert!(core_keeps("-level:error", &r));
}

/// LV-14, LV-15 and Q363 (f): the quick keys' edits on worked texts.
#[test]
fn the_quick_keys_rewrite_the_text() {
    assert_eq!(with_level(b"", Level::Warn), b"level:warn");
    assert_eq!(
        with_level(
            b"  LEVEL:info name:net.\t-level:debug level:loud ",
            Level::Error
        ),
        b"name:net. -level:debug level:error"
    );
    assert_eq!(
        with_account(b"acct:1 x -acct:2 ACCT:", b"3f2a").as_deref(),
        Some(&b"x -acct:2 acct:3f2a"[..])
    );
    assert_eq!(with_account(b"x", b""), None);
    assert_eq!(with_account(b"x", b"3f 2a"), None);
}

/// A term the random queries are made of: keys of every case and some
/// that are not keys, values of every reading, a `-` or not, and a lone
/// `-`.
fn term() -> impl Strategy<Value = String> {
    let key = prop::sample::select(vec![
        "level", "LEVEL", "Name", "name", "target", "acct", "ACCT", "age", "since", "has", "bogus",
        "",
    ]);
    let value = prop::sample::select(vec![
        "",
        "warn",
        "ERROR",
        "trace",
        "loud",
        "net",
        "NET.",
        "kyubi",
        "matrix",
        "3f2a",
        "acct-3F",
        "none",
        "None",
        "5m",
        "5M",
        "0s",
        "1h",
        "5",
        "5x",
        "s",
        "6",
        "12",
        "x1",
        "18446744073709551615",
        "18446744073709551616",
        "18446744073709551616m",
        "307445734561825m",
        "307445734561826m",
        "error",
        "sync.tick",
        "acct",
        "a:b",
    ]);
    prop_oneof![
        1 => Just("-".to_owned()),
        12 => (any::<bool>(), key, any::<bool>(), value).prop_map(|(neg, key, colon, value)| {
            format!(
                "{}{key}{}{value}",
                if neg { "-" } else { "" },
                if colon { ":" } else { "" }
            )
        }),
    ]
}

/// A query text of up to six terms, with assorted whitespace between.
fn query() -> impl Strategy<Value = String> {
    (
        prop::collection::vec(term(), 0..6),
        prop::sample::select(vec![" ", "  ", "\t", "\n ", "\r\n"]),
    )
        .prop_map(|(terms, gap)| terms.join(gap))
}

fn record() -> impl Strategy<Value = Rec> {
    (
        1_u64..20,
        prop::sample::select(vec![0, 1_000, 300_000, 300_001, 3_600_000, 3_600_001]),
        any::<bool>(),
        0_usize..5,
        prop::sample::select(vec!["kyubi_net", "matrix_sdk::http", "kyubi", "Kyubi_UI"]),
        prop::sample::select(vec![
            "net.retry",
            "sync.tick",
            "NET.x",
            "kyubi.start",
            "error",
        ]),
        prop::sample::subsequence(vec!["acct", "room"], 0..=2),
        prop::sample::subsequence(vec!["error", "reason", "acct", "Error"], 0..=4),
        prop::sample::select(vec![
            None,
            Some("acct-3f2a9c00-0000-4000-8000-000000000000"),
            Some("acct-ffff0000-0000-4000-8000-000000000000"),
            Some("ACCT-3F2A"),
            Some("xy-3f2a"),
        ]),
    )
        .prop_map(
            |(seq, ago, ahead, level, target, name, span_fields, fields, account)| Rec {
                seq,
                time_ms: if ahead { NOW + ago } else { NOW - ago },
                level,
                target,
                name,
                span_fields,
                fields,
                account,
            },
        )
}

proptest! {
    /// LV-1 to LV-13 against the model: the same malformed terms, in the
    /// same places for the same reasons, and the same records kept.
    #[test]
    fn random_queries_filter_as_the_model_does(
        text in query(),
        records in prop::collection::vec(record(), 1..8),
    ) {
        let (model, malformed) = model_parse(text.as_bytes());
        let core = core_malformed(&text);
        prop_assert_eq!(core.len(), malformed.len(), "{:?}", text);
        for ((at, got), (want_at, want)) in core.iter().zip(&malformed) {
            prop_assert_eq!(at, want_at, "{:?}", text);
            prop_assert_eq!(got, want, "{:?}", text);
        }
        let parsed = parse(text.as_bytes());
        for r in &records {
            prop_assert_eq!(
                keeps(&parsed.query, &r.shape(), NOW),
                model_keeps(&model, r, NOW),
                "{:?} on {:?}", text, r
            );
        }
    }

    /// LV-14 and LV-15 against a rewriting written here.
    #[test]
    fn random_texts_rewrite_as_the_model_does(
        text in query(),
        level in 0_usize..5,
        tag in prop::sample::select(vec!["3f2a", "none", "ACCT-ff", "", "a b", "x\ty"]),
    ) {
        let core_level = [Level::Error, Level::Warn, Level::Info, Level::Debug, Level::Trace][level];
        prop_assert_eq!(
            with_level(text.as_bytes(), core_level),
            rewrite(text.as_bytes(), "level", format!("level:{}", LEVELS[level]).as_bytes())
        );
        prop_assert_eq!(
            with_account(text.as_bytes(), tag.as_bytes()),
            model_with_account(text.as_bytes(), tag.as_bytes())
        );
    }
}
