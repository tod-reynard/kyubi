// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The words of a query that say where and when to look (D892).
//!
//! Part of component 103 of
//! [verification.md](../../../../docs/verification.md), properties MS-15 to
//! MS-18. A word that begins with `account:`, `in:`, `before:` or `after:` is
//! about whole accounts, rooms and days, so it is taken out of the query
//! before the messages are looked through: [`narrowing`] answers what is left
//! and which days are wanted, [`place_wanted`] whether an account or a room is
//! searched at all, and [`message_wanted`] whether a message is a result.
#![expect(
    clippy::manual_range_contains,
    reason = "the comparisons are the grammar's ranges, written as its spec functions write them"
)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "a number of two digits fits a `u8` and one of four a `u16`, which the proof shows"
)]
#![expect(
    clippy::manual_is_multiple_of,
    reason = "the rule of leap years is written as its spec function writes it"
)]

use super::{between_words, every_word_finds, stands_at, word_end};
#[cfg(verus_only)]
use super::{
    lemma_stands, spec_begins_with, spec_between_words, spec_codes, spec_found, spec_marks,
    spec_no_word, spec_word_at,
};
use vstd::prelude::*;
use vstd::slice::slice_subrange;

verus! {

/// A day of the calendar. The core makes only days there are.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Day {
    /// The year, 0 to 10,000: the day after the last of the year 9999 is one
    /// too.
    pub year: u16,
    /// The month, 1 to 12.
    pub month: u8,
    /// The day of the month, 1 to 31.
    pub day: u8,
}

/// The days a date names: a year, a month or one day.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Period {
    /// Its first day.
    pub first: Day,
    /// The day after its last.
    pub next: Day,
}

/// What a query says of where and when to look, and what is left of it.
#[derive(Clone, PartialEq, Eq)]
pub struct Narrowing {
    /// The query with every such word written over with spaces.
    pub rest: Vec<u32>,
    /// Whether the query narrows the search: it has a word that goes on after
    /// `account:` or `in:`, or a date that was read.
    pub narrows: bool,
    /// The first day whose messages are wanted, if the query says one.
    pub first: Option<Day>,
    /// The first day after those whose messages are wanted, if the query says
    /// one.
    pub end: Option<Day>,
    /// Whether a word begins with `before:` or `after:` and goes on with
    /// anything but a date. Such a word narrows nothing.
    pub unread: bool,
}

/// What an account or a room is searched by.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// The words that begin with `account:`.
    Account,
    /// The words that begin with `in:`.
    Room,
}

/// The moments whose messages are wanted, as the shell reads the days of a
/// [`Narrowing`] in the computer's time zone.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Stretch {
    /// The first moment, or none for no beginning.
    pub from: Option<u64>,
    /// The first moment after the last, or none for no end.
    pub until: Option<u64>,
}

/// MS-15. `account:`.
pub open spec fn spec_account_word() -> Seq<u32> {
    seq![0x61u32, 0x63u32, 0x63u32, 0x6fu32, 0x75u32, 0x6eu32, 0x74u32, 0x3au32]
}

/// MS-15. `in:`.
pub open spec fn spec_room_word() -> Seq<u32> {
    seq![0x69u32, 0x6eu32, 0x3au32]
}

/// MS-15. `before:`.
pub open spec fn spec_before_word() -> Seq<u32> {
    seq![0x62u32, 0x65u32, 0x66u32, 0x6fu32, 0x72u32, 0x65u32, 0x3au32]
}

/// MS-15. `after:`.
pub open spec fn spec_after_word() -> Seq<u32> {
    seq![0x61u32, 0x66u32, 0x74u32, 0x65u32, 0x72u32, 0x3au32]
}

/// MS-15. What the words about a place begin with.
pub open spec fn spec_place_word(place: Place) -> Seq<u32> {
    match place {
        Place::Account => spec_account_word(),
        Place::Room => spec_room_word(),
    }
}

/// MS-15. Whether a word is about where or when to look.
pub closed spec fn spec_narrows(word: Seq<u32>) -> bool {
    ||| spec_begins_with(word, spec_account_word())
    ||| spec_begins_with(word, spec_room_word())
    ||| spec_begins_with(word, spec_before_word())
    ||| spec_begins_with(word, spec_after_word())
}

/// MS-15. Whether a word narrows the search by what follows its beginning: a
/// name's beginning after `account:` or `in:`, or a date after `before:` or
/// `after:`.
pub closed spec fn spec_asks(word: Seq<u32>) -> bool {
    ||| spec_begins_with(word, spec_account_word()) && word.len() > 8
    ||| spec_begins_with(word, spec_room_word()) && word.len() > 3
    ||| spec_before(word) is Some
    ||| spec_after(word) is Some
}

/// MS-15. Whether the query's place `at` is in a word about where or when to
/// look.
pub closed spec fn spec_taken(query: Seq<u32>, at: int) -> bool {
    exists|start: int, end: int| #[trigger]
        spec_word_at(query, start, end) && start <= at < end && spec_narrows(
            query.subrange(start, end),
        )
}

/// MS-15. The query with every such word written over with spaces.
pub closed spec fn spec_rest(query: Seq<u32>) -> Seq<u32> {
    Seq::new(
        query.len(),
        |k: int|
            if spec_taken(query, k) {
                0x20u32
            } else {
                query[k]
            },
    )
}

/// MS-16. Whether a word names such a place: `account:` or `in:` with something
/// after it.
pub closed spec fn spec_names_place(word: Seq<u32>, place: Place) -> bool {
    spec_begins_with(word, spec_place_word(place)) && word.len() > spec_place_word(place).len()
}

/// MS-16. Whether an account or a room with these marks is searched: every
/// word of the query that names such a place begins one of them.
pub closed spec fn spec_place_wanted(query: Seq<u32>, place: Place, marks: Seq<Seq<u32>>) -> bool {
    forall|start: int, end: int| #[trigger]
        spec_word_at(query, start, end) && spec_names_place(query.subrange(start, end), place)
            ==> exists|m: int|
            0 <= m < marks.len() && spec_begins_with(
                #[trigger] marks[m],
                query.subrange(start, end),
            )
}

/// MS-17. Whether a code point is a digit, `0` to `9`.
pub open spec fn spec_digit(code: u32) -> bool {
    0x30 <= code <= 0x39
}

/// MS-17. The number that one or two digits from `low` up to and without
/// `high` write, or none where anything else stands there.
pub open spec fn spec_two_digits(text: Seq<u32>, low: int, high: int) -> Option<int> {
    if high == low + 1 && spec_digit(text[low]) {
        Some(text[low] - 0x30)
    } else if high == low + 2 && spec_digit(text[low]) && spec_digit(text[low + 1]) {
        Some((text[low] - 0x30) * 10 + (text[low + 1] - 0x30))
    } else {
        None
    }
}

/// MS-17. Whether a year has a 29 February.
pub open spec fn spec_leap(year: int) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

/// MS-17. How many days a month has, 1 for January to 12 for December.
pub open spec fn spec_days_in(year: int, month: int) -> int {
    if month == 2 {
        if spec_leap(year) {
            29
        } else {
            28
        }
    } else if month == 4 || month == 6 || month == 9 || month == 11 {
        30
    } else {
        31
    }
}

/// MS-17. Whether the calendar has a day.
pub open spec fn spec_real(day: Day) -> bool {
    &&& 1 <= day.month <= 12
    &&& 1 <= day.day <= spec_days_in(day.year as int, day.month as int)
}

/// A day by its numbers.
pub open spec fn spec_day(year: int, month: int, day: int) -> Day {
    Day { year: year as u16, month: month as u8, day: day as u8 }
}

/// MS-17. The first day of the month after this one.
pub open spec fn spec_next_month(year: int, month: int) -> Day {
    if month == 12 {
        spec_day(year + 1, 1, 1)
    } else {
        spec_day(year, month + 1, 1)
    }
}

/// MS-17. Where the month of a date ends: at the hyphen after its one or two
/// digits, or at the date's end.
pub open spec fn spec_month_end(date: Seq<u32>) -> int {
    if 6 < date.len() && date[6] == 0x2d {
        6
    } else if 7 < date.len() && date[7] == 0x2d {
        7
    } else {
        date.len() as int
    }
}

/// MS-17. The number that four digits write.
pub open spec fn spec_year(date: Seq<u32>) -> int {
    (date[0] - 0x30) * 1000 + (date[1] - 0x30) * 100 + (date[2] - 0x30) * 10 + (date[3] - 0x30)
}

/// MS-17. The days that a date names: `2025`, `2025-03` or `2025-03-09`,
/// where the month and the day may be written with one digit. None for
/// anything else, and for a month or a day there is not.
pub open spec fn spec_period(date: Seq<u32>) -> Option<Period> {
    if date.len() < 4 || !spec_digit(date[0]) || !spec_digit(date[1]) || !spec_digit(date[2])
        || !spec_digit(date[3]) {
        None
    } else {
        let year = spec_year(date);
        if date.len() == 4 {
            Some(Period { first: spec_day(year, 1, 1), next: spec_day(year + 1, 1, 1) })
        } else if date[4] != 0x2d {
            None
        } else {
            let month_end = spec_month_end(date);
            match spec_two_digits(date, 5, month_end) {
                Some(month) => if !(1 <= month <= 12) {
                    None
                } else if month_end == date.len() {
                    Some(
                        Period {
                            first: spec_day(year, month, 1),
                            next: spec_next_month(year, month),
                        },
                    )
                } else {
                    match spec_two_digits(date, month_end + 1, date.len() as int) {
                        Some(day) => if !(1 <= day <= spec_days_in(year, month)) {
                            None
                        } else {
                            Some(
                                Period {
                                    first: spec_day(year, month, day),
                                    next: if day == spec_days_in(year, month) {
                                        spec_next_month(year, month)
                                    } else {
                                        spec_day(year, month, day + 1)
                                    },
                                },
                            )
                        },
                        None => None,
                    }
                },
                None => None,
            }
        }
    }
}

/// MS-17. Whether one day comes before another.
pub open spec fn spec_earlier(one: Day, other: Day) -> bool {
    ||| one.year < other.year
    ||| one.year == other.year && one.month < other.month
    ||| one.year == other.year && one.month == other.month && one.day < other.day
}

/// MS-17. The days a `before:` word names, or none for another word and for
/// one without a date.
pub closed spec fn spec_before(word: Seq<u32>) -> Option<Period> {
    if spec_begins_with(word, spec_before_word()) {
        spec_period(word.subrange(7, word.len() as int))
    } else {
        None
    }
}

/// MS-17. The days an `after:` word names, or none for another word and for
/// one without a date.
pub closed spec fn spec_after(word: Seq<u32>) -> Option<Period> {
    if spec_begins_with(word, spec_after_word()) {
        spec_period(word.subrange(6, word.len() as int))
    } else {
        None
    }
}

/// MS-17. Whether a word leaves the messages of a day in: a `before:` word
/// those of the days before its date begins, an `after:` word those of the
/// days after its date ends, and any other word all.
pub closed spec fn spec_leaves_day(word: Seq<u32>, day: Day) -> bool {
    &&& spec_before(word) matches Some(period) ==> spec_earlier(day, period.first)
    &&& spec_after(word) matches Some(period) ==> !spec_earlier(day, period.next)
}

/// MS-17. Whether every word of the query leaves the messages of a day in.
pub closed spec fn spec_day_wanted(query: Seq<u32>, day: Day) -> bool {
    forall|start: int, end: int| #[trigger]
        spec_word_at(query, start, end) ==> spec_leaves_day(query.subrange(start, end), day)
}

/// MS-17. Whether a word is a `before:` or an `after:` without a date.
pub closed spec fn spec_unread(word: Seq<u32>) -> bool {
    ||| spec_begins_with(word, spec_before_word()) && spec_before(word) is None
    ||| spec_begins_with(word, spec_after_word()) && spec_after(word) is None
}

/// MS-17. Whether the first day wanted is the one the `after:` words say: the
/// latest of the days right after their dates, or none without one.
pub closed spec fn spec_first_day(query: Seq<u32>, first: Option<Day>) -> bool {
    match first {
        None => forall|start: int, end: int| #[trigger]
            spec_word_at(query, start, end) ==> spec_after(query.subrange(start, end)) is None,
        Some(day) => {
            &&& exists|start: int, end: int| #[trigger]
                spec_word_at(query, start, end) && (spec_after(
                    query.subrange(start, end),
                ) matches Some(period) && period.next == day)
            &&& forall|start: int, end: int| #[trigger]
                spec_word_at(query, start, end) ==> (spec_after(
                    query.subrange(start, end),
                ) matches Some(period) ==> !spec_earlier(day, period.next))
        },
    }
}

/// MS-17. Whether the day the search ends before is the one the `before:`
/// words say: the earliest of the first days of their dates, or none without
/// one.
pub closed spec fn spec_end_day(query: Seq<u32>, last: Option<Day>) -> bool {
    match last {
        None => forall|start: int, end: int| #[trigger]
            spec_word_at(query, start, end) ==> spec_before(query.subrange(start, end)) is None,
        Some(day) => {
            &&& exists|start: int, end: int| #[trigger]
                spec_word_at(query, start, end) && (spec_before(
                    query.subrange(start, end),
                ) matches Some(period) && period.first == day)
            &&& forall|start: int, end: int| #[trigger]
                spec_word_at(query, start, end) ==> (spec_before(
                    query.subrange(start, end),
                ) matches Some(period) ==> !spec_earlier(period.first, day))
        },
    }
}

/// MS-18. Whether a moment is in a stretch.
pub open spec fn spec_within(time: u64, stretch: Stretch) -> bool {
    &&& stretch.from matches Some(from) ==> from <= time
    &&& stretch.until matches Some(until) ==> time < until
}

/// Reads the words of a query that say where and when to look, and answers
/// the query without them. The query's case is folded.
///
/// - MS-15: such a word begins with `account:`, `in:`, `before:` or `after:`,
///   whatever follows. `rest` is the query with each code point of such a
///   word replaced by a space, so every other word stands where it stood, and
///   a query without such a word is answered as it is. `narrows` says whether
///   one of them asks for anything: an `account:` or an `in:` that something
///   follows does, and a `before:` or an `after:` with a date.
/// - MS-17: a date is a year of four digits, a year and a month, or a year,
///   a month and a day, with hyphens between and with one or two digits for
///   the month and the day, that the calendar has. `before:` leaves the days
///   before the first day of its date, `after:` those after the last day of
///   its date, and several of them the days that each leaves. `first` and
///   `end` bound exactly these days. `unread` says that such a word has no
///   date: it leaves every day.
/// - MS-11: the function has no precondition and never panics.
pub fn narrowing(query: &[u32]) -> (narrowing: Narrowing)
    ensures
        narrowing.rest@ == spec_rest(query@),
        narrowing.narrows <==> exists|start: int, end: int| #[trigger]
            spec_word_at(query@, start, end) && spec_asks(query@.subrange(start, end)),
        spec_first_day(query@, narrowing.first),
        spec_end_day(query@, narrowing.end),
        narrowing.unread <==> exists|start: int, end: int| #[trigger]
            spec_word_at(query@, start, end) && spec_unread(query@.subrange(start, end)),
        // MS-15. As long as the query, and as the query but for spaces.
        narrowing.rest@.len() == query@.len(),
        forall|k: int|
            0 <= k < query@.len() ==> (#[trigger] narrowing.rest@[k]) == query@[k]
                || narrowing.rest@[k] == 0x20,
        // MS-15. Nothing changes for a query with no such word, so also for
        // every query without a colon.
        (forall|k: int| 0 <= k < query@.len() ==> (#[trigger] query@[k]) != 0x3a) ==> {
            &&& narrowing.rest@ == query@
            &&& !narrowing.narrows
            &&& narrowing.first is None
            &&& narrowing.end is None
            &&& !narrowing.unread
        },
        // MS-17. The days between the two are the days wanted.
        forall|day: Day| #[trigger]
            spec_day_wanted(query@, day) <==> {
                &&& narrowing.first matches Some(first) ==> !spec_earlier(day, first)
                &&& narrowing.end matches Some(end) ==> spec_earlier(day, end)
            },
        // MS-17. Both are days of the calendar.
        narrowing.first matches Some(day) ==> spec_real(day) && day.year <= 10_000,
        narrowing.end matches Some(day) ==> spec_real(day) && day.year <= 9_999,
{
    let mut rest: Vec<u32> = Vec::with_capacity(query.len());
    let mut narrows = false;
    let mut first: Option<Day> = None;
    let mut end: Option<Day> = None;
    let mut unread = false;
    let mut at: usize = 0;
    while at < query.len()
        invariant
            at <= query@.len(),
            at == 0 || at == query@.len() || spec_between_words(query@[at - 1])
                || spec_between_words(query@[at as int]),
            rest@ == spec_rest(query@).subrange(0, at as int),
            narrows <==> spec_narrows_to(query@, at as int),
            spec_first_to(query@, first, at as int),
            spec_end_to(query@, end, at as int),
            unread <==> spec_unread_to(query@, at as int),
        decreases query@.len() - at,
    {
        if between_words(query[at]) {
            proof {
                lemma_no_word_at(query@, at as int);
                assert(spec_rest(query@).subrange(0, at + 1) =~= spec_rest(query@).subrange(
                    0,
                    at as int,
                ).push(query@[at as int]));
            }
            rest.push(query[at]);
            at += 1;
        } else {
            let stop = word_end(query, at);
            let word = slice_subrange(query, at, stop);
            let read = read_word(word);
            proof {
                lemma_a_word_at(query@, at as int, stop as int);
            }
            take_word(query, at, stop, read.narrows, &mut rest);
            narrows = narrows || read.asks;
            unread = unread || read.unread;
            if let Some(period) = read.after {
                first =
                match first {
                    Some(day) if !earlier(day, period.next) => Some(day),
                    _ => Some(period.next),
                };
            }
            if let Some(period) = read.before {
                end =
                match end {
                    Some(day) if !earlier(period.first, day) => Some(day),
                    _ => Some(period.first),
                };
            }
            at = stop;
        }
    }
    proof {
        assert(rest@ =~= spec_rest(query@));
        lemma_days(query@, first, end);
        if forall|k: int| 0 <= k < query@.len() ==> (#[trigger] query@[k]) != 0x3a {
            lemma_no_colon(query@);
            assert(spec_rest(query@) =~= query@);
        }
    }
    Narrowing { rest, narrows, first, end, unread }
}

/// What a word says of where and when to look.
struct WordRead {
    narrows: bool,
    asks: bool,
    before: Option<Period>,
    after: Option<Period>,
    unread: bool,
}

/// Reads one word.
fn read_word(word: &[u32]) -> (read: WordRead)
    ensures
        read.narrows == spec_narrows(word@),
        read.asks == spec_asks(word@),
        read.before == spec_before(word@),
        read.after == spec_after(word@),
        read.unread == spec_unread(word@),
{
    let is_before = begins(word, Beginning::Before);
    let is_after = begins(word, Beginning::After);
    let before = if is_before {
        period(slice_subrange(word, 7, word.len()))
    } else {
        None
    };
    let after = if is_after {
        period(slice_subrange(word, 6, word.len()))
    } else {
        None
    };
    let is_account = begins(word, Beginning::Account);
    let is_room = begins(word, Beginning::Room);
    WordRead {
        narrows: is_before || is_after || is_account || is_room,
        asks: is_account && word.len() > 8 || is_room && word.len() > 3 || before.is_some()
            || after.is_some(),
        unread: is_before && before.is_none() || is_after && after.is_none(),
        before,
        after,
    }
}

/// What a word about where or when to look begins with.
#[derive(Clone, Copy)]
enum Beginning {
    Account,
    Room,
    Before,
    After,
}

spec fn spec_beginning(beginning: Beginning) -> Seq<u32> {
    match beginning {
        Beginning::Account => spec_account_word(),
        Beginning::Room => spec_room_word(),
        Beginning::Before => spec_before_word(),
        Beginning::After => spec_after_word(),
    }
}

/// Whether a word begins so.
fn begins(word: &[u32], beginning: Beginning) -> (begins: bool)
    ensures
        begins == spec_begins_with(word@, spec_beginning(beginning)),
{
    proof {
        lemma_beginnings(word@);
    }
    match beginning {
        Beginning::Account => word.len() >= 8 && word[0] == 0x61 && word[1] == 0x63 && word[2]
            == 0x63 && word[3] == 0x6f && word[4] == 0x75 && word[5] == 0x6e && word[6] == 0x74
            && word[7] == 0x3a,
        Beginning::Room => word.len() >= 3 && word[0] == 0x69 && word[1] == 0x6e && word[2] == 0x3a,
        Beginning::Before => word.len() >= 7 && word[0] == 0x62 && word[1] == 0x65 && word[2]
            == 0x66 && word[3] == 0x6f && word[4] == 0x72 && word[5] == 0x65 && word[6] == 0x3a,
        Beginning::After => word.len() >= 6 && word[0] == 0x61 && word[1] == 0x66 && word[2] == 0x74
            && word[3] == 0x65 && word[4] == 0x72 && word[5] == 0x3a,
    }
}

/// Writes one word of the query, or as many spaces.
fn take_word(query: &[u32], start: usize, end: usize, narrows: bool, rest: &mut Vec<u32>)
    requires
        spec_word_at(query@, start as int, end as int),
        narrows == spec_narrows(query@.subrange(start as int, end as int)),
        old(rest)@ == spec_rest(query@).subrange(0, start as int),
    ensures
        final(rest)@ == spec_rest(query@).subrange(0, end as int),
{
    proof {
        lemma_a_word_at(query@, start as int, end as int);
    }
    let mut at = start;
    while at < end
        invariant
            start <= at <= end <= query@.len(),
            rest@ == spec_rest(query@).subrange(0, at as int),
            forall|k: int| start <= k < end ==> #[trigger] spec_taken(query@, k) == narrows,
        decreases end - at,
    {
        assert(spec_taken(query@, at as int) == narrows);
        rest.push(
            if narrows {
                0x20
            } else {
                query[at]
            },
        );
        proof {
            assert(rest@ =~= spec_rest(query@).subrange(0, at + 1));
        }
        at += 1;
    }
}

/// The number that one or two digits write.
fn two_digits(text: &[u32], low: usize, high: usize) -> (number: Option<u8>)
    requires
        low <= high <= text@.len(),
        high <= 10,
    ensures
        match number {
            Some(number) => spec_two_digits(text@, low as int, high as int) == Some(number as int)
                && number <= 99,
            None => spec_two_digits(text@, low as int, high as int) is None,
        },
{
    if high == low + 1 && digit(text[low]) {
        Some((text[low] - 0x30) as u8)
    } else if high == low + 2 && digit(text[low]) && digit(text[low + 1]) {
        Some(((text[low] - 0x30) * 10 + (text[low + 1] - 0x30)) as u8)
    } else {
        None
    }
}

/// Whether a code point is a digit.
fn digit(code: u32) -> (is: bool)
    ensures
        is == spec_digit(code),
{
    0x30 <= code && code <= 0x39
}

/// How many days a month has.
fn days_in(year: u16, month: u8) -> (days: u8)
    ensures
        days == spec_days_in(year as int, month as int),
{
    if month == 2 {
        if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) {
            29
        } else {
            28
        }
    } else if month == 4 || month == 6 || month == 9 || month == 11 {
        30
    } else {
        31
    }
}

/// The first day of the month after this one.
fn next_month(year: u16, month: u8) -> (day: Day)
    requires
        year <= 9_999,
        1 <= month <= 12,
    ensures
        day == spec_next_month(year as int, month as int),
{
    if month == 12 {
        Day { year: year + 1, month: 1, day: 1 }
    } else {
        Day { year, month: month + 1, day: 1 }
    }
}

/// The days a date names.
fn period(date: &[u32]) -> (named: Option<Period>)
    ensures
        named == spec_period(date@),
{
    if date.len() < 4 || date.len() > 10 || !digit(date[0]) || !digit(date[1]) || !digit(date[2])
        || !digit(date[3]) {
        return None;
    }
    let year = ((date[0] - 0x30) * 1000 + (date[1] - 0x30) * 100 + (date[2] - 0x30) * 10 + (date[3]
        - 0x30)) as u16;
    if date.len() == 4 {
        return Some(
            Period {
                first: Day { year, month: 1, day: 1 },
                next: Day { year: year + 1, month: 1, day: 1 },
            },
        );
    }
    if date[4] != 0x2d {
        return None;
    }
    let month_end = if 6 < date.len() && date[6] == 0x2d {
        6
    } else if 7 < date.len() && date[7] == 0x2d {
        7
    } else {
        date.len()
    };
    let month = two_digits(date, 5, month_end)?;
    if month < 1 || month > 12 {
        return None;
    }
    if month_end == date.len() {
        return Some(Period { first: Day { year, month, day: 1 }, next: next_month(year, month) });
    }
    let day = two_digits(date, month_end + 1, date.len())?;
    let days = days_in(year, month);
    if day < 1 || day > days {
        return None;
    }
    let next = if day == days {
        next_month(year, month)
    } else {
        Day { year, month, day: day + 1 }
    };
    Some(Period { first: Day { year, month, day }, next })
}

/// Whether one day comes before another.
fn earlier(one: Day, other: Day) -> (earlier: bool)
    ensures
        earlier == spec_earlier(one, other),
{
    one.year < other.year || one.year == other.year && (one.month < other.month || one.month
        == other.month && one.day < other.day)
}

/// Decides whether an account or a room is searched at all. `marks` are what
/// it goes by: its names, each with `account:` or `in:` before it and its case
/// folded.
///
/// - MS-16: every word of the query that begins with `account:`, or with
///   `in:` for a room, and goes on after the colon, begins one of the marks. So
///   a query without such a word leaves every one in.
/// - MS-11: the function has no precondition and never panics.
pub fn place_wanted(query: &[u32], place: Place, marks: &[Vec<u32>]) -> (wanted: bool)
    ensures
        wanted == spec_place_wanted(query@, place, spec_marks(marks@)),
        // MS-16. A query without a colon leaves every place in.
        (forall|k: int| 0 <= k < query@.len() ==> (#[trigger] query@[k]) != 0x3a) ==> wanted,
        // MS-16. `account:` or `in:` alone, as on the way to a name, too.
        query@ == spec_place_word(place) ==> wanted,
        // MS-16. A query that is one word that names such a place leaves in
        // what has a mark made of the word and what follows it.
        spec_begins_with(query@, spec_place_word(place)) && query@.len() > spec_place_word(
            place,
        ).len() && (forall|k: int|
            0 <= k < query@.len() ==> (#[trigger] query@[k]) != 0x20 && query@[k] != 0x09) ==> (
        wanted <==> exists|m: int, rest: Seq<u32>|
            0 <= m < marks@.len() && (#[trigger] marks@[m])@ == #[trigger] (query@ + rest)),
{
    let beginning = match place {
        Place::Account => Beginning::Account,
        Place::Room => Beginning::Room,
    };
    let mut wanted = true;
    let mut at: usize = 0;
    while at < query.len() && wanted
        invariant
            at <= query@.len(),
            at == 0 || at == query@.len() || spec_between_words(query@[at - 1])
                || spec_between_words(query@[at as int]),
            spec_beginning(beginning) == spec_place_word(place),
            wanted ==> forall|start: int, end: int| #[trigger]
                spec_word_at(query@, start, end) && start < at ==> spec_word_wants(
                    query@.subrange(start, end),
                    place,
                    spec_marks(marks@),
                ),
            !wanted ==> !spec_place_wanted(query@, place, spec_marks(marks@)),
        decreases query@.len() - at, wanted as int,
    {
        if between_words(query[at]) {
            proof {
                lemma_no_word_at(query@, at as int);
            }
            at += 1;
        } else {
            let stop = word_end(query, at);
            let word = slice_subrange(query, at, stop);
            proof {
                lemma_a_word_at(query@, at as int, stop as int);
            }
            let bare: usize = match place {
                Place::Account => 8,
                Place::Room => 3,
            };
            if begins(word, beginning) && word.len() > bare {
                wanted = begins_one(word, marks);
            }
            proof {
                assert(wanted == spec_word_wants(word@, place, spec_marks(marks@)));
            }
            at = stop;
        }
    }
    proof {
        if wanted {
            assert forall|start: int, end: int| #[trigger]
                spec_word_at(query@, start, end) && spec_names_place(
                    query@.subrange(start, end),
                    place,
                ) implies exists|m: int|
                0 <= m < spec_marks(marks@).len() && spec_begins_with(
                    #[trigger] spec_marks(marks@)[m],
                    query@.subrange(start, end),
                ) by {
                assert(spec_word_wants(query@.subrange(start, end), place, spec_marks(marks@)));
            }
        }
        lemma_place_by_code_points(query@, place, marks@);
    }
    wanted
}

/// Whether a word begins one of the marks.
fn begins_one(word: &[u32], marks: &[Vec<u32>]) -> (begins: bool)
    ensures
        begins <==> exists|m: int|
            0 <= m < marks@.len() && spec_begins_with(#[trigger] spec_marks(marks@)[m], word@),
{
    let mut m: usize = 0;
    while m < marks.len()
        invariant
            m <= marks@.len(),
            forall|i: int|
                0 <= i < m ==> !spec_begins_with(#[trigger] spec_marks(marks@)[i], word@),
        decreases marks@.len() - m,
    {
        let mark = marks[m].as_slice();
        if word.len() <= mark.len() && stands_at(mark, word, 0) {
            assert(spec_begins_with(spec_marks(marks@)[m as int], word@));
            return true;
        }
        m += 1;
    }
    false
}

/// Decides whether a message of a room that is searched is a result. `rest`
/// and `narrows` are [`narrowing`]'s of the query, `text` and `marks` as in
/// [`message_found`](super::message_found), `time` when the message was sent
/// and `stretch` the moments of the days wanted.
///
/// - MS-18: it was sent in the stretch, and what is left of the query finds
///   it, or nothing is left of a query that narrows the search: such a query
///   finds every message of the stretch.
/// - MS-11: the function has no precondition and never panics.
pub fn message_wanted(
    rest: &[u32],
    narrows: bool,
    text: &[u32],
    marks: &[Vec<u32>],
    time: u64,
    stretch: Stretch,
) -> (wanted: bool)
    ensures
        wanted <==> spec_within(time, stretch) && (spec_found(rest@, text@, spec_marks(marks@))
            || narrows && spec_no_word(rest@)),
{
    let sent_in = (match stretch.from {
        Some(from) => from <= time,
        None => true,
    }) && (match stretch.until {
        Some(until) => time < until,
        None => true,
    });
    sent_in && (narrows && no_word(rest) || every_word_finds(rest, text, marks))
}

/// Whether a query has no word.
fn no_word(query: &[u32]) -> (none: bool)
    ensures
        none == spec_no_word(query@),
{
    let mut at: usize = 0;
    while at < query.len()
        invariant
            at <= query@.len(),
            forall|k: int| 0 <= k < at ==> (#[trigger] query@[k]) == 0x20 || query@[k] == 0x09,
        decreases query@.len() - at,
    {
        if !between_words(query[at]) {
            return false;
        }
        at += 1;
    }
    true
}

/// Whether one of the words that begin before `to` asks for anything.
spec fn spec_narrows_to(query: Seq<u32>, to: int) -> bool {
    exists|start: int, end: int| #[trigger]
        spec_word_at(query, start, end) && start < to && spec_asks(query.subrange(start, end))
}

/// Whether one of them is a `before:` or an `after:` without a date.
spec fn spec_unread_to(query: Seq<u32>, to: int) -> bool {
    exists|start: int, end: int| #[trigger]
        spec_word_at(query, start, end) && start < to && spec_unread(query.subrange(start, end))
}

/// The first day wanted by them, as [`spec_first_day`] has it for all.
spec fn spec_first_to(query: Seq<u32>, first: Option<Day>, to: int) -> bool {
    match first {
        None => forall|start: int, end: int| #[trigger]
            spec_word_at(query, start, end) && start < to ==> spec_after(
                query.subrange(start, end),
            ) is None,
        Some(day) => {
            &&& exists|start: int, end: int| #[trigger]
                spec_word_at(query, start, end) && start < to && (spec_after(
                    query.subrange(start, end),
                ) matches Some(period) && period.next == day)
            &&& forall|start: int, end: int| #[trigger]
                spec_word_at(query, start, end) && start < to ==> (spec_after(
                    query.subrange(start, end),
                ) matches Some(period) ==> !spec_earlier(day, period.next))
        },
    }
}

/// The day the search ends before by them, as [`spec_end_day`] has it for all.
spec fn spec_end_to(query: Seq<u32>, last: Option<Day>, to: int) -> bool {
    match last {
        None => forall|start: int, end: int| #[trigger]
            spec_word_at(query, start, end) && start < to ==> spec_before(
                query.subrange(start, end),
            ) is None,
        Some(day) => {
            &&& exists|start: int, end: int| #[trigger]
                spec_word_at(query, start, end) && start < to && (spec_before(
                    query.subrange(start, end),
                ) matches Some(period) && period.first == day)
            &&& forall|start: int, end: int| #[trigger]
                spec_word_at(query, start, end) && start < to ==> (spec_before(
                    query.subrange(start, end),
                ) matches Some(period) ==> !spec_earlier(period.first, day))
        },
    }
}

/// Whether a word that names a place begins one of its marks; so does any
/// other.
spec fn spec_word_wants(word: Seq<u32>, place: Place, marks: Seq<Seq<u32>>) -> bool {
    spec_names_place(word, place) ==> exists|m: int|
        0 <= m < marks.len() && spec_begins_with(#[trigger] marks[m], word)
}

/// No word begins or goes on at a place between words.
proof fn lemma_no_word_at(query: Seq<u32>, at: int)
    requires
        0 <= at < query.len(),
        spec_between_words(query[at]),
    ensures
        !spec_taken(query, at),
        forall|start: int, end: int| #[trigger]
            spec_word_at(query, start, end) && start < at + 1 ==> start < at,
{
}

/// The word at a place is the only one there.
proof fn lemma_a_word_at(query: Seq<u32>, start: int, end: int)
    requires
        spec_word_at(query, start, end),
    ensures
        forall|k: int|
            start <= k < end ==> #[trigger] spec_taken(query, k) == spec_narrows(
                query.subrange(start, end),
            ),
        forall|s: int, e: int| #[trigger]
            spec_word_at(query, s, e) && start <= s < end ==> s == start && e == end,
{
    assert forall|k: int| start <= k < end implies #[trigger] spec_taken(query, k) == spec_narrows(
        query.subrange(start, end),
    ) by {
        if spec_taken(query, k) {
            let (s, e) = choose|s: int, e: int| #[trigger]
                spec_word_at(query, s, e) && s <= k < e && spec_narrows(query.subrange(s, e));
            lemma_same_word(query, (start, end), (s, e), k);
        }
    }
    assert forall|s: int, e: int| #[trigger] spec_word_at(query, s, e) && start <= s < end implies s
        == start && e == end by {
        lemma_same_word(query, (start, end), (s, e), s);
    }
}

/// Two words that share a place are one.
proof fn lemma_same_word(query: Seq<u32>, one: (int, int), other: (int, int), k: int)
    requires
        spec_word_at(query, one.0, one.1),
        spec_word_at(query, other.0, other.1),
        one.0 <= k < one.1,
        other.0 <= k < other.1,
    ensures
        one == other,
{
    if one.0 < other.0 {
        assert(!spec_between_words(query[other.0 - 1]));
    }
    if other.0 < one.0 {
        assert(!spec_between_words(query[one.0 - 1]));
    }
    if one.1 < other.1 {
        assert(!spec_between_words(query[one.1]));
    }
    if other.1 < one.1 {
        assert(!spec_between_words(query[other.1]));
    }
}

/// Whether the days a date names are days of the calendar, for the years that
/// four digits write.
spec fn spec_real_period(named: Option<Period>) -> bool {
    named matches Some(period) ==> spec_real(period.first) && period.first.year <= 9_999
        && spec_real(period.next) && period.next.year <= 10_000
}

/// A date's days are days of the calendar.
proof fn lemma_period_is_real(date: Seq<u32>)
    ensures
        spec_real_period(spec_period(date)),
{
}

/// The days between the two are the days wanted.
proof fn lemma_days(query: Seq<u32>, first: Option<Day>, last: Option<Day>)
    requires
        spec_first_to(query, first, query.len() as int),
        spec_end_to(query, last, query.len() as int),
    ensures
        spec_first_day(query, first),
        spec_end_day(query, last),
        forall|day: Day| #[trigger]
            spec_day_wanted(query, day) <==> {
                &&& first matches Some(first) ==> !spec_earlier(day, first)
                &&& last matches Some(last) ==> spec_earlier(day, last)
            },
        first matches Some(day) ==> spec_real(day) && day.year <= 10_000,
        last matches Some(day) ==> spec_real(day) && day.year <= 9_999,
{
    assert forall|date: Seq<u32>| spec_real_period(#[trigger] spec_period(date)) by {
        lemma_period_is_real(date);
    }
    assert forall|day: Day| #[trigger]
        spec_day_wanted(query, day) <==> {
            &&& first matches Some(first) ==> !spec_earlier(day, first)
            &&& last matches Some(last) ==> spec_earlier(day, last)
        } by {
        if spec_day_wanted(query, day) {
            if let Some(first) = first {
                let (s, e) = choose|start: int, end: int| #[trigger]
                    spec_word_at(query, start, end) && start < query.len() && (spec_after(
                        query.subrange(start, end),
                    ) matches Some(period) && period.next == first);
                assert(spec_leaves_day(query.subrange(s, e), day));
            }
            if let Some(last) = last {
                let (s, e) = choose|start: int, end: int| #[trigger]
                    spec_word_at(query, start, end) && start < query.len() && (spec_before(
                        query.subrange(start, end),
                    ) matches Some(period) && period.first == last);
                assert(spec_leaves_day(query.subrange(s, e), day));
            }
        }
    }
}

/// A query without a colon has no word about where or when to look.
proof fn lemma_no_colon(query: Seq<u32>)
    requires
        forall|k: int| 0 <= k < query.len() ==> (#[trigger] query[k]) != 0x3a,
    ensures
        forall|start: int, end: int| #[trigger]
            spec_word_at(query, start, end) ==> !spec_narrows(query.subrange(start, end))
                && !spec_asks(query.subrange(start, end)) && !spec_unread(
                query.subrange(start, end),
            ) && spec_before(query.subrange(start, end)) is None && spec_after(
                query.subrange(start, end),
            ) is None,
        forall|k: int| !#[trigger] spec_taken(query, k),
{
    assert forall|start: int, end: int| #[trigger]
        spec_word_at(query, start, end) implies !spec_begins_with(
        query.subrange(start, end),
        spec_account_word(),
    ) && !spec_begins_with(query.subrange(start, end), spec_room_word()) && !spec_begins_with(
        query.subrange(start, end),
        spec_before_word(),
    ) && !spec_begins_with(query.subrange(start, end), spec_after_word()) by {
        let word = query.subrange(start, end);
        assert forall|k: int| 0 <= k < word.len() implies (#[trigger] word[k]) != 0x3a by {
            assert(word[k] == query[start + k]);
        }
        lemma_stands(word, spec_account_word(), 0);
        lemma_stands(word, spec_room_word(), 0);
        lemma_stands(word, spec_before_word(), 0);
        lemma_stands(word, spec_after_word(), 0);
        assert(spec_account_word()[7] == 0x3a);
        assert(spec_room_word()[2] == 0x3a);
        assert(spec_before_word()[6] == 0x3a);
        assert(spec_after_word()[5] == 0x3a);
    }
}

/// Which places a query without a colon, and one of a single word, leave in.
proof fn lemma_place_by_code_points(query: Seq<u32>, place: Place, marks: Seq<Vec<u32>>)
    ensures
        (forall|k: int| 0 <= k < query.len() ==> (#[trigger] query[k]) != 0x3a)
            ==> spec_place_wanted(query, place, spec_marks(marks)),
        query == spec_place_word(place) ==> spec_place_wanted(query, place, spec_marks(marks)),
        spec_begins_with(query, spec_place_word(place)) && query.len() > spec_place_word(
            place,
        ).len() && (forall|k: int|
            0 <= k < query.len() ==> (#[trigger] query[k]) != 0x20 && query[k] != 0x09) ==> (
        spec_place_wanted(query, place, spec_marks(marks)) <==> exists|m: int, rest: Seq<u32>|
            0 <= m < marks.len() && (#[trigger] marks[m])@ == #[trigger] (query + rest)),
{
    let views = spec_marks(marks);
    if forall|k: int| 0 <= k < query.len() ==> (#[trigger] query[k]) != 0x3a {
        lemma_no_colon(query);
    }
    if query == spec_place_word(place) {
        assert forall|start: int, end: int| #[trigger] spec_word_at(query, start, end) implies {
            query.subrange(start, end).len() <= query.len()
        } by {}
    }
    if spec_begins_with(query, spec_place_word(place)) && query.len() > spec_place_word(place).len()
        && forall|k: int|
        0 <= k < query.len() ==> (#[trigger] query[k]) != 0x20 && query[k] != 0x09 {
        super::lemma_one_word(query);
        if spec_place_wanted(query, place, views) {
            assert(spec_word_at(query, 0, query.len() as int));
            let m = choose|m: int|
                0 <= m < views.len() && spec_begins_with(
                    #[trigger] views[m],
                    query.subrange(0, query.len() as int),
                );
            let mark = marks[m]@;
            assert(mark == query + mark.subrange(query.len() as int, mark.len() as int));
        }
        if exists|m: int, rest: Seq<u32>|
            0 <= m < marks.len() && (#[trigger] marks[m])@ == #[trigger] (query + rest) {
            let (m, rest) = choose|m: int, rest: Seq<u32>|
                0 <= m < marks.len() && (#[trigger] marks[m])@ == #[trigger] (query + rest);
            assert(views[m].subrange(0, query.len() as int) == query);
        }
    }
}

/// Whether a date as typed names the days from one up to and without another.
pub closed spec fn spec_names(date: Seq<char>, first: Day, next: Day) -> bool {
    spec_period(spec_codes(date)) == Some(Period { first, next })
}

/// Whether what is typed is no date.
pub closed spec fn spec_no_date(date: Seq<char>) -> bool {
    spec_period(spec_codes(date)) is None
}

/// MS-17. Dates as they are typed.
pub proof fn lemma_ms17_dates_in_values()
    ensures
        spec_names("2025"@, spec_day(2025, 1, 1), spec_day(2026, 1, 1)),
        spec_names("2025-3"@, spec_day(2025, 3, 1), spec_day(2025, 4, 1)),
        spec_names("2025-03"@, spec_day(2025, 3, 1), spec_day(2025, 4, 1)),
        spec_names("2025-12"@, spec_day(2025, 12, 1), spec_day(2026, 1, 1)),
        spec_names("2024-02-28"@, spec_day(2024, 2, 28), spec_day(2024, 2, 29)),
        spec_names("2025-2-28"@, spec_day(2025, 2, 28), spec_day(2025, 3, 1)),
        spec_names("2025-12-31"@, spec_day(2025, 12, 31), spec_day(2026, 1, 1)),
        spec_names("2000-02-29"@, spec_day(2000, 2, 29), spec_day(2000, 3, 1)),
        // A day or a month there is not, one half typed, another way to write it.
        spec_no_date("2025-02-29"@),
        spec_no_date("2100-02-29"@),
        spec_no_date("2025-04-31"@),
        spec_no_date("2025-13"@),
        spec_no_date("2025-0"@),
        spec_no_date("2025-"@),
        spec_no_date("2025-03-"@),
        spec_no_date("2025-03-0"@),
        spec_no_date("202"@),
        spec_no_date("20250309"@),
        spec_no_date("2025-03-091"@),
        spec_no_date("2025/03"@),
        spec_no_date(""@),
{
    reveal_strlit("2025");
    reveal_strlit("2025-3");
    reveal_strlit("2025-03");
    reveal_strlit("2025-12");
    reveal_strlit("2024-02-28");
    reveal_strlit("2025-2-28");
    reveal_strlit("2025-12-31");
    reveal_strlit("2000-02-29");
    reveal_strlit("2025-02-29");
    reveal_strlit("2100-02-29");
    reveal_strlit("2025-04-31");
    reveal_strlit("2025-13");
    reveal_strlit("2025-0");
    reveal_strlit("2025-");
    reveal_strlit("2025-03-");
    reveal_strlit("2025-03-0");
    reveal_strlit("202");
    reveal_strlit("20250309");
    reveal_strlit("2025-03-091");
    reveal_strlit("2025/03");
    reveal_strlit("");
}

/// MS-15 and MS-17. Words as they are typed: `before:` a day leaves the day
/// before it and not the day itself, `after:` a day the day after it and not
/// the day itself. A word that has no date, or that is about something else,
/// leaves every day.
pub proof fn lemma_ms17_words_in_values()
    ensures
        spec_leaves_day(spec_codes("before:2025-03-09"@), spec_day(2025, 3, 8)),
        !spec_leaves_day(spec_codes("before:2025-03-09"@), spec_day(2025, 3, 9)),
        !spec_leaves_day(spec_codes("before:2025-03-09"@), spec_day(2026, 1, 1)),
        spec_leaves_day(spec_codes("after:2025-03-09"@), spec_day(2025, 3, 10)),
        !spec_leaves_day(spec_codes("after:2025-03-09"@), spec_day(2025, 3, 9)),
        !spec_leaves_day(spec_codes("after:2025-03-09"@), spec_day(2024, 12, 31)),
        spec_leaves_day(spec_codes("after:2025"@), spec_day(2026, 1, 1)),
        !spec_leaves_day(spec_codes("after:2025"@), spec_day(2025, 12, 31)),
        forall|day: Day| #[trigger] spec_leaves_day(spec_codes("before:"@), day),
        forall|day: Day| #[trigger] spec_leaves_day(spec_codes("in:garden"@), day),
        spec_unread(spec_codes("before:"@)),
        spec_unread(spec_codes("after:9.3.2025"@)),
        !spec_unread(spec_codes("after:2025"@)),
        !spec_unread(spec_codes("in:garden"@)),
        spec_narrows(spec_codes("in:garden"@)),
        spec_narrows(spec_codes("account:"@)),
        spec_narrows(spec_codes("before:"@)),
        spec_narrows(spec_codes("after:2025"@)),
        spec_asks(spec_codes("in:garden"@)),
        spec_asks(spec_codes("after:2025"@)),
        !spec_asks(spec_codes("account:"@)),
        !spec_asks(spec_codes("before:"@)),
        !spec_asks(spec_codes("after:9.3.2025"@)),
        !spec_asks(spec_codes("from:hana"@)),
        !spec_narrows(spec_codes("inn:garden"@)),
        !spec_narrows(spec_codes("from:hana"@)),
        !spec_narrows(spec_codes("before"@)),
{
    reveal_strlit("before:2025-03-09");
    reveal_strlit("after:2025-03-09");
    reveal_strlit("after:2025");
    reveal_strlit("before:");
    reveal_strlit("after:9.3.2025");
    reveal_strlit("in:garden");
    reveal_strlit("account:");
    reveal_strlit("inn:garden");
    reveal_strlit("from:hana");
    reveal_strlit("before");
    reveal_strlit("2025-03-09");
    reveal_strlit("2025");
    reveal_strlit("9.3.2025");
    lemma_beginnings(spec_codes("before:2025-03-09"@));
    lemma_beginnings(spec_codes("after:2025-03-09"@));
    lemma_beginnings(spec_codes("after:2025"@));
    lemma_beginnings(spec_codes("before:"@));
    lemma_beginnings(spec_codes("after:9.3.2025"@));
    lemma_beginnings(spec_codes("in:garden"@));
    lemma_beginnings(spec_codes("account:"@));
    lemma_beginnings(spec_codes("inn:garden"@));
    lemma_beginnings(spec_codes("from:hana"@));
    lemma_beginnings(spec_codes("before"@));
    assert(spec_codes("before:2025-03-09"@).subrange(7, 17) =~= spec_codes("2025-03-09"@));
    assert(spec_codes("after:2025-03-09"@).subrange(6, 16) =~= spec_codes("2025-03-09"@));
    assert(spec_codes("after:2025"@).subrange(6, 10) =~= spec_codes("2025"@));
    assert(spec_codes("after:9.3.2025"@).subrange(6, 14) =~= spec_codes("9.3.2025"@));
}

/// What a word begins with, by its first code points.
proof fn lemma_beginnings(word: Seq<u32>)
    ensures
        spec_begins_with(word, spec_account_word()) <==> word.len() >= 8 && word[0] == 0x61
            && word[1] == 0x63 && word[2] == 0x63 && word[3] == 0x6f && word[4] == 0x75 && word[5]
            == 0x6e && word[6] == 0x74 && word[7] == 0x3a,
        spec_begins_with(word, spec_room_word()) <==> word.len() >= 3 && word[0] == 0x69 && word[1]
            == 0x6e && word[2] == 0x3a,
        spec_begins_with(word, spec_before_word()) <==> word.len() >= 7 && word[0] == 0x62
            && word[1] == 0x65 && word[2] == 0x66 && word[3] == 0x6f && word[4] == 0x72 && word[5]
            == 0x65 && word[6] == 0x3a,
        spec_begins_with(word, spec_after_word()) <==> word.len() >= 6 && word[0] == 0x61 && word[1]
            == 0x66 && word[2] == 0x74 && word[3] == 0x65 && word[4] == 0x72 && word[5] == 0x3a,
{
    lemma_stands(word, spec_account_word(), 0);
    lemma_stands(word, spec_room_word(), 0);
    lemma_stands(word, spec_before_word(), 0);
    lemma_stands(word, spec_after_word(), 0);
}

} // verus!
