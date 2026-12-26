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
#[cfg(verus_only)]
use super::{spec_begins_with, spec_codes, spec_found, spec_marks, spec_no_word, spec_word_at};
use vstd::prelude::*;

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
    Narrowing { rest: Vec::new(), narrows: false, first: None, end: None, unread: false }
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
    false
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
}

} // verus!
