// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::sweep`, which says how far back a
//! deletion of many messages reaches, which events it takes and in which
//! order, and whether one of them is deleted (component 176 of
//! verification.md, DL-1 to DL-10; D77), kept here because the verified core
//! holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! Written by the session that built `/delete`, which wrote neither the spec
//! nor the proof, from D467, D468 and the prose of section 176. A room is
//! read here in one piece, by filters over the whole list of its events, where
//! the core goes from event to event. Tested here, verified in `kyubi-core`.

use kyubi_core::sweep::{
    DeleteRefusal, DeleteStep, Fact, Found, Look, OLD_IN_A_ROW, Range, RangeProblem, Sort, Sweep,
    delete_step, listed, range, span_ms,
};
use proptest::prelude::*;

/// The units, the longest first, and their milliseconds.
const UNITS: [(char, u128); 5] = [
    ('w', 604_800_000),
    ('d', 86_400_000),
    ('h', 3_600_000),
    ('m', 60_000),
    ('s', 1_000),
];

/// A span as D467 writes it: numbers, each with a smaller unit than the one
/// before.
fn read_span(text: &str) -> Option<u64> {
    let mut units = UNITS.iter();
    let mut number: Option<u128> = None;
    let mut sum = 0_u128;
    for letter in text.chars() {
        if let Some(digit) = letter.to_digit(10) {
            let more = number.unwrap_or(0).saturating_mul(10);
            number = Some(more.saturating_add(digit.into()));
        } else {
            let (_, length) = units.find(|(unit, _)| *unit == letter)?;
            sum = sum.saturating_add(number.take()?.saturating_mul(*length));
        }
    }
    let whole = number.is_none() && sum > 0;
    whole.then(|| u64::try_from(sum).ok()).flatten()
}

/// A number of messages: nothing but digits, and not 0.
fn read_number(text: &str) -> Option<u64> {
    let digits = !text.is_empty() && text.chars().all(|letter| letter.is_ascii_digit());
    let number = digits.then(|| text.parse().ok()).flatten();
    number.filter(|number| *number > 0)
}

/// DL-1: every text of up to five characters out of these.
#[test]
fn every_short_text_is_a_span_or_none() {
    let letters = ['w', 'd', 'h', 'm', 's', '0', '1', '9', ' ', '-', 'M'];
    let mut texts = vec![String::new()];
    let mut spans = 0;
    for length in 0..=5 {
        for text in &texts {
            let span = span_ms(text);
            assert_eq!(span, read_span(text), "{text:?}");
            spans += usize::from(span.is_some());
        }
        if length < 5 {
            let longer = |text: &String| letters.map(|letter| format!("{text}{letter}"));
            texts = texts.iter().flat_map(longer).collect();
        }
    }
    assert!(spans > 1000, "{spans}");
}

/// DL-2 and DL-3: every combination of the flags with good and bad values,
/// at a clock that has run for a day.
#[test]
fn a_range_is_what_its_flags_say() {
    let now: u64 = 86_400_000;
    let pasts = [
        None,
        Some("1h"),
        Some("1d"),
        Some("1d1s"),
        Some("1x"),
        Some(""),
    ];
    let lasts = [
        None,
        Some("1"),
        Some("007"),
        Some("18446744073709551615"),
        Some("18446744073709551616"),
        Some("0"),
        Some("1x"),
        Some("-1"),
        Some("+1"),
        Some("\u{0661}"),
        Some(""),
    ];
    for past in pasts {
        for last in lasts {
            for all in [false, true] {
                let limits = past.is_some() || last.is_some();
                let since = past.map(|past| read_span(past).and_then(|span| now.checked_sub(span)));
                let number = last.map(read_number);
                let expected = match (all, limits) {
                    (false, false) => Err(RangeProblem::Missing),
                    (true, true) => Err(RangeProblem::Both),
                    _ if since == Some(None) => Err(RangeProblem::BadPast),
                    _ if number == Some(None) => Err(RangeProblem::BadLast),
                    _ => Ok((since.flatten(), number.flatten())),
                };
                let came = range(past, last, all, now).map(|range| (range.since(), range.last()));
                assert_eq!(came, expected, "{past:?}, {last:?}, {all}");
            }
        }
    }
}

/// The clock of the rooms below, and the start of their span.
const NOW: u64 = 10_000_000_000;
const SINCE: u64 = NOW - 3_600_000;

/// The range of `--past 1h` and `--last`, or of `--all` for neither.
fn reach(past: bool, last: Option<u64>) -> Range {
    let last = last.map(|last| last.to_string());
    let all = !past && last.is_none();
    range(past.then_some("1h"), last.as_deref(), all, NOW).expect("a range")
}

/// What a room's events are to a deletion, by the whole list: what each is
/// answered, and after how many of them the reading is over.
fn read_whole(events: &[Fact], past: bool, last: Option<u64>) -> (Vec<Look>, Option<usize>) {
    let old = |event: &Fact| past && event.at_ms < SINCE;
    let counts = |event: &Fact| {
        let asked = event.typed.unwrap_or(event.sort != Sort::Other);
        event.named && !event.state && !event.deleted && asked
    };
    let taken = |event: &Fact| counts(event) && event.sort != Sort::Edit && !old(event);
    let many = usize::try_from(OLD_IN_A_ROW).expect("small");
    let aged = events
        .windows(many)
        .position(|row| row.iter().all(old))
        .map(|at| at + many);
    let full = last.and_then(|last| {
        let mut places = (1..).zip(events).filter(|(_, event)| taken(event));
        let nth = usize::try_from(last).expect("small") - 1;
        places.nth(nth).map(|(end, _)| end)
    });
    let end = match (aged, full) {
        (Some(aged), Some(full)) => Some(aged.min(full)),
        (aged, full) => aged.or(full),
    };
    let look = |(at, event): (usize, &Fact)| {
        if end.is_some_and(|end| at >= end) || !counts(event) {
            Look::Skip
        } else if event.sort == Sort::Edit {
            if last.is_some() || old(event) {
                Look::WithItsMessage
            } else {
                Look::Alone
            }
        } else if old(event) {
            Look::Skip
        } else {
            Look::Take
        }
    };
    (events.iter().enumerate().map(look).collect(), end)
}

/// Reads a room as the shell does, and after the end as well.
fn agrees(events: &[Fact], past: bool, last: Option<u64>) {
    let (expected, end) = read_whole(events, past, last);
    let mut sweep = Sweep::begin(reach(past, last));
    for (at, (event, look)) in events.iter().zip(expected).enumerate() {
        assert_eq!(
            sweep.over(),
            end.is_some_and(|end| at >= end),
            "before {at}"
        );
        assert_eq!(sweep.look(*event), look, "at {at}: {event:?}");
    }
    assert_eq!(sweep.over(), end.is_some(), "at the end");
}

fn facts() -> impl Strategy<Value = Fact> {
    let sort = prop_oneof![
        3 => Just(Sort::Message),
        2 => Just(Sort::Edit),
        1 => Just(Sort::Other),
    ];
    let typed = prop_oneof![4 => Just(None), 2 => Just(Some(true)), 1 => Just(Some(false))];
    let at_ms = prop_oneof![
        4 => SINCE..NOW + 5,
        2 => 0..SINCE,
        1 => Just(SINCE),
        1 => Just(SINCE - 1),
        1 => Just(u64::MAX),
    ];
    let rare = || prop::bool::weighted(0.1);
    (
        prop::bool::weighted(0.8),
        rare(),
        rare(),
        sort,
        typed,
        at_ms,
    )
        .prop_map(|(named, state, deleted, sort, typed, at_ms)| Fact {
            named,
            state,
            deleted,
            sort,
            typed,
            at_ms,
        })
}

/// An event before the span, of which only its age matters, or one in it.
fn plain(old: bool) -> Fact {
    Fact {
        named: true,
        state: false,
        deleted: false,
        sort: Sort::Message,
        typed: None,
        at_ms: if old { SINCE - 1 } else { SINCE },
    }
}

/// DL-6 at its edge: 199, 200 and 201 old events in a row, and a row that
/// one event in the span breaks.
#[test]
fn two_hundred_old_events_end_it() {
    for old in [199, 200, 201] {
        for broken_at in [None, Some(0), Some(100), Some(198), Some(199)] {
            let mut events = vec![plain(true); old];
            if let Some(at) = broken_at {
                events.insert(at, plain(false));
            }
            events.extend(vec![plain(true); 150]);
            for last in [None, Some(1), Some(2)] {
                agrees(&events, true, last);
                agrees(&events, false, last);
            }
        }
    }
}

/// DL-10 by a filter and a stable sort.
fn list_whole(found: &[Found]) -> Vec<usize> {
    let taken = |key: u64| {
        found
            .iter()
            .any(|one| one.look == Look::Take && one.key == key)
    };
    let on = |at: &usize| match found[*at].look {
        Look::Take | Look::Alone => true,
        Look::WithItsMessage => found[*at].of.is_some_and(taken),
        Look::Skip => false,
    };
    let mut list: Vec<usize> = (0..found.len()).filter(on).collect();
    list.sort_by_key(|at| found[*at].look != Look::Take);
    list
}

proptest! {
    /// DL-1 for longer texts, most of them spans.
    #[test]
    fn a_long_text_is_a_span_or_none(
        text in "([0-9]{1,12}w)?([0-9]{1,21}d)?([0-9]{1,3}h)?([0-9]{1,3}m)?([0-9]{1,21}s)?[wdhms0-9]{0,2}",
    ) {
        prop_assert_eq!(span_ms(&text), read_span(&text));
    }

    /// DL-4 to DL-6: rooms of anything, with and without a span and a number.
    #[test]
    fn a_room_is_read_as_a_filter_reads_it(
        events in prop::collection::vec(facts(), 0..60),
        past in any::<bool>(),
        last in prop::option::of(1_u64..12),
    ) {
        agrees(&events, past, last);
    }

    /// DL-10: edits before and behind their messages, of nothing, of each
    /// other and of what was left.
    #[test]
    fn a_list_is_a_filter_and_a_stable_sort(
        found in prop::collection::vec(
            (0_u64..12, prop::option::of(0_u64..14), prop_oneof![
                Just(Look::Take),
                Just(Look::Alone),
                Just(Look::WithItsMessage),
                Just(Look::Skip),
            ]),
            0..24,
        ),
    ) {
        let found: Vec<Found> = found
            .into_iter()
            .map(|(key, of, look)| Found { key, of, look })
            .collect();
        prop_assert_eq!(listed(&found), list_whole(&found));
    }
}

/// DL-7 and DL-8: every message, right and answer, at a place before, at and
/// behind the end of the list that was agreed to.
#[test]
fn a_message_goes_only_where_the_user_and_the_room_allow() {
    let at = 3;
    let flags = [false, true];
    for case in 0..32_usize {
        let flag = |bit: usize| flags[(case >> bit) & 1];
        let (own, deletable) = (flag(0), flag(1));
        let (may_own, may_others, yes) = (flag(2), flag(3), flag(4));
        for agreed in [None, Some(0), Some(at - 1), Some(at), Some(at + 1)] {
            let allowed = if own { may_own } else { may_others };
            let agreed_to = agreed == Some(at + 1);
            let step = delete_step(at, own, deletable, may_own, may_others, agreed, yes);
            let right = match step {
                DeleteStep::Refuse(DeleteRefusal::Gone) => !deletable,
                DeleteStep::Refuse(DeleteRefusal::NotAllowed) => deletable && !allowed,
                DeleteStep::Ask => deletable && allowed && !yes && !agreed_to,
                DeleteStep::Do(permit) => {
                    assert_eq!(permit.at(), at);
                    deletable && allowed && (yes || agreed_to)
                }
            };
            assert!(right, "case {case}, agreed to {agreed:?}");
        }
    }
}
