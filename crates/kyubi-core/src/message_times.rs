// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which messages of a timeline are marked as late, which of those have the
//! date beside their time, and which rules between days are drawn.
//!
//! Component 140 of [verification.md](../../../docs/verification.md),
//! properties TI-1 to TI-13 (D701 in
//! [architecture.md](../../../docs/architecture.md#decision-records)). A
//! timeline stands in the homeserver's order, never in the order of the times,
//! so a message that was held up between servers stands under newer ones with
//! an older time. The shell gives [`row_times`] a record of every row of a
//! panel's list, in order, and draws each row by the answer.
//!
//! What must never happen is that a message reads as sent on another day than
//! the one its row gives. So a message without a date always stands under a
//! rule that names the day of the rule the list put above it (TI-6). One wrong
//! clock must not mark everybody else's messages (TI-8, TI-9), and no clock
//! marks a message that is known to have come on time (TI-12).
//!
//! A time is the claim of the sender's server, so any value may come, and
//! everybody on one server shares its clock. So the rule counts servers and
//! not people. A server is the shell's interned key of its name, never the
//! name.
use vstd::prelude::*;

verus! {

/// TI-2, TI-3. From how much on a message counts as sent well before another,
/// and as arrived long after it was sent: five minutes, in milliseconds.
pub const LATE_MS: u64 = 300_000;

/// TI-2. Whether `row` is a drawn message whose time is known.
pub closed spec fn spec_timed(row: Row) -> bool {
    &&& row.drawn
    &&& row.what is Message
    &&& row.what->Message_0.sent is Some
}

/// When the message `row` was sent, where that is known.
pub closed spec fn spec_sent(row: Row) -> int {
    row.what->Message_0.sent->0.at as int
}

/// The day the message `row` was sent on, where that is known.
pub closed spec fn spec_day(row: Row) -> int {
    row.what->Message_0.sent->0.day as int
}

/// The server of whoever sent the message `row`.
pub closed spec fn spec_server(row: Row) -> u64 {
    row.what->Message_0.server
}

/// When the message `row` reached this device, where that is known.
pub closed spec fn spec_reached(row: Row) -> Option<Moment> {
    row.what->Message_0.reached
}

/// TI-3, TI-8. Whether the time of `row` says anything about other messages:
/// it is a drawn message whose time is known, does not lie in the future of
/// this device's clock, `now`, and does not lie [`LATE_MS`] or more after the
/// message had reached this device. Nobody can have sent it then.
pub closed spec fn spec_counts(row: Row, now: u64) -> bool {
    &&& spec_timed(row)
    &&& spec_sent(row) <= now
    &&& match spec_reached(row) {
        Some(reached) => spec_sent(row) < reached.at + LATE_MS,
        None => true,
    }
}

/// TI-2, TI-3. Whether the message `early` was sent [`LATE_MS`] or more
/// before the message `later`, where both times are known.
pub closed spec fn spec_well_before(early: Row, later: Row) -> bool {
    spec_sent(early) + LATE_MS <= spec_sent(later)
}

/// TI-3. Whether the times that count in the list are of three servers or
/// more.
pub closed spec fn spec_three_servers(rows: Seq<Row>, now: u64) -> bool {
    exists|i: int, j: int, k: int|
        #![trigger rows[i], rows[j], rows[k]]
        {
            &&& 0 <= i < rows.len() && spec_counts(rows[i], now)
            &&& 0 <= j < rows.len() && spec_counts(rows[j], now)
            &&& 0 <= k < rows.len() && spec_counts(rows[k], now)
            &&& spec_server(rows[i]) != spec_server(rows[j])
            &&& spec_server(rows[i]) != spec_server(rows[k])
            &&& spec_server(rows[j]) != spec_server(rows[k])
        }
}

/// TI-3. Whether row `k` is the first message of one of the first two other
/// servers to write below row `at`: nothing of its server stands between the
/// two, and nothing of more than one further server. Only messages whose time
/// says something about others are looked at.
pub closed spec fn spec_of_first_two(rows: Seq<Row>, now: u64, at: int, k: int) -> bool {
    &&& 0 <= at < k < rows.len()
    &&& spec_counts(rows[k], now)
    &&& spec_server(rows[k]) != spec_server(rows[at])
    &&& forall|i: int|
        at < i < k && spec_counts(#[trigger] rows[i], now) ==> spec_server(rows[i]) != spec_server(
            rows[k],
        )
    &&& forall|i: int, j: int|
        #![trigger rows[i], rows[j]]
        at < i < k && at < j < k && spec_counts(rows[i], now) && spec_counts(rows[j], now)
            && spec_server(rows[i]) != spec_server(rows[at]) && spec_server(rows[j]) != spec_server(
            rows[at],
        ) ==> spec_server(rows[i]) == spec_server(rows[j])
}

/// TI-3. Whether the time of row `at` is believed, so that it can make
/// messages below it late. In a list of at most two servers every time that
/// counts is. In a list of more, another server has to agree, by not having
/// written well before it: one above it, with a message that is itself
/// believed, or one of the first two to write below it.
pub closed spec fn spec_believed(rows: Seq<Row>, now: u64, at: int) -> bool
    decreases at,
{
    &&& 0 <= at < rows.len()
    &&& spec_counts(rows[at], now)
    &&& {
        ||| !spec_three_servers(rows, now)
        ||| exists|k: int|
            #![trigger spec_believed(rows, now, k)]
            #![trigger spec_well_before(rows[k], rows[at])]
            0 <= k < at && spec_believed(rows, now, k) && spec_server(rows[k]) != spec_server(
                rows[at],
            ) && !spec_well_before(rows[k], rows[at])
        ||| exists|k: int| #[trigger]
            spec_of_first_two(rows, now, at, k) && !spec_well_before(rows[k], rows[at])
    }
}

/// TI-2, TI-12. Whether row `at` is a late message. Where it is known when it
/// reached this device, that alone decides: [`LATE_MS`] or more after it was
/// sent. Elsewhere a message above it that is believed was sent well after it.
pub closed spec fn spec_late(rows: Seq<Row>, now: u64, at: int) -> bool {
    &&& 0 <= at < rows.len()
    &&& spec_timed(rows[at])
    &&& match spec_reached(rows[at]) {
        Some(reached) => spec_sent(rows[at]) + LATE_MS <= reached.at,
        None => exists|w: int|
            0 <= w < at && #[trigger] spec_believed(rows, now, w) && spec_well_before(
                rows[at],
                rows[w],
            ),
    }
}

/// TI-4. Whether row `at` has the date beside its time: it is a late message,
/// and it reached this device on a later day than it was sent on, or a
/// believed message above it was sent on a later day.
pub closed spec fn spec_dated(rows: Seq<Row>, now: u64, at: int) -> bool {
    &&& spec_late(rows, now, at)
    &&& {
        ||| spec_reached(rows[at]) is Some && spec_day(rows[at]) < spec_reached(rows[at])->0.day
        ||| exists|w: int|
            0 <= w < at && #[trigger] spec_believed(rows, now, w) && spec_day(rows[at]) < spec_day(
                rows[w],
            )
    }
}

/// Whether `row` is a rule between days that the panel would draw.
pub closed spec fn spec_day_rule(row: Row) -> bool {
    row.drawn && row.what is Day
}

/// TI-5. Whether row `k` is a drawn message in the section of the rule at row
/// `at`: below it, with no other rule between the two.
pub closed spec fn spec_in_section(rows: Seq<Row>, at: int, k: int) -> bool {
    &&& 0 <= at < k < rows.len()
    &&& rows[k].drawn
    &&& rows[k].what is Message
    &&& forall|j: int| at < j < k ==> !spec_day_rule(#[trigger] rows[j])
}

/// TI-5. Whether row `at` is a rule that somebody needs: a message in its
/// section has no date.
pub closed spec fn spec_needed(rows: Seq<Row>, now: u64, at: int) -> bool {
    &&& 0 <= at < rows.len()
    &&& spec_day_rule(rows[at])
    &&& exists|k: int| #[trigger] spec_in_section(rows, at, k) && !spec_dated(rows, now, k)
}

/// TI-5. The day named above row `at`: that of the nearest needed rule above
/// it, and `None` where there is none. A needed rule that is not drawn is
/// left out because the rule drawn above it names its day, so this is the day
/// of the last rule drawn above row `at` too.
pub closed spec fn spec_day_named_above(rows: Seq<Row>, now: u64, at: int) -> Option<i64>
    decreases at,
{
    if at <= 0 || at > rows.len() {
        None
    } else if spec_needed(rows, now, at - 1) {
        Some(rows[at - 1].what->Day_0)
    } else {
        spec_day_named_above(rows, now, at - 1)
    }
}

/// TI-5. Whether row `at` is a rule between days that is drawn: somebody
/// needs it, and the day named above it is another.
pub closed spec fn spec_rule(rows: Seq<Row>, now: u64, at: int) -> bool {
    &&& spec_needed(rows, now, at)
    &&& spec_day_named_above(rows, now, at) != Some(rows[at].what->Day_0)
}

/// Whether `row` says something about others, as [`spec_counts`] has it,
/// written a second time in literal terms for the second statements. The rule
/// does not use it.
pub closed spec fn spec_claims(row: Row, now: u64) -> bool {
    match row {
        Row { drawn: true, what: What::Message(Message { sent: Some(sent), reached, .. }) } => {
            sent.at <= now && (reached is Some ==> sent.at - reached->0.at < 300_000)
        },
        _ => false,
    }
}

/// TI-3, TI-4. Whether the answer `times` heeds the message at row `by` as one
/// that is believed: every message below it that has no time of arrival and
/// was sent five minutes or more before it is late, and every late one of an
/// earlier day has its date.
///
/// It reads the answer itself and nothing of the rule that gave it.
pub closed spec fn spec_heeded(rows: Seq<Row>, times: Seq<RowTime>, by: int) -> bool {
    forall|at: int|
        #![trigger times[at]]
        by < at < rows.len() && rows[at].drawn && rows[at].what is Message
            && rows[at].what->Message_0.sent is Some ==> {
            &&& rows[at].what->Message_0.reached is None && rows[by].what->Message_0.sent->0.at
                - rows[at].what->Message_0.sent->0.at >= 300_000 ==> times[at].late
            &&& times[at].late && rows[at].what->Message_0.sent->0.day
                < rows[by].what->Message_0.sent->0.day ==> times[at].dated
        }
}

/// TI-6. Whether, in the answer `times`, row `at` is read under the rule at
/// row `rule`: it is drawn above `at`, and no other rule is drawn between.
///
/// It reads the answer itself and nothing of the rule that gave it.
pub closed spec fn spec_read_under(
    rows: Seq<Row>,
    times: Seq<RowTime>,
    rule: int,
    at: int,
) -> bool {
    &&& 0 <= rule < at < times.len()
    &&& times.len() == rows.len()
    &&& times[rule].rule
    &&& rows[rule].what is Day
    &&& forall|k: int| rule < k < at ==> !(#[trigger] times[k]).rule
}

/// A moment, as the clock that gives it has it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    /// In milliseconds since the epoch.
    pub at: u64,
    /// The day of `at` in this machine's zone, as a number that grows by one a
    /// day.
    pub day: i64,
}

/// An event's row, as far as its time is concerned.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Message {
    /// The sender's server: the shell's interned key of its name.
    pub server: u64,
    /// When it was sent, if that is known. The sender's server says so.
    pub sent: Option<Moment>,
    /// When it reached this device, by its own clock, if it came as something
    /// new while the device had been connected since it was sent
    /// ([`reached`](crate::message_arrivals::reached), D709).
    pub reached: Option<Moment>,
}

/// What a row of a timeline's list is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// A rule between days, with the number of the day it names, counted as
    /// [`Moment::day`] is.
    Day(i64),
    /// An event, whatever its row shows: every row that has a time.
    Message(Message),
    /// Anything else, such as the start of the room.
    Other,
}

/// A row of a timeline's list, as far as its time is concerned.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Row {
    /// Whether the panel draws anything for the row; for a rule between days,
    /// whether it would by itself.
    pub drawn: bool,
    /// What the row is.
    pub what: What,
}

/// How a row is drawn. All three are `false` for a row that is not drawn, and
/// for one that is neither a message nor a rule between days.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RowTime {
    /// Whether the row is a message that is marked as late.
    pub late: bool,
    /// Whether the row is a message with the date beside its time.
    pub dated: bool,
    /// Whether the row is a rule between days that is drawn.
    pub rule: bool,
}

/// Says which messages of a timeline are marked as late, which have the date
/// beside their time, and which rules between days are drawn. `now` is this
/// device's clock, in milliseconds since the epoch.
///
/// The shell asks once a frame, over several thousand rows, so the time it
/// takes must be linear in the number of rows. Verus does not check that; a
/// change to the body keeps it.
///
/// - TI-1: the answer has one entry for each row, in the order of the rows.
///   Only a drawn message with a known time is late or has a date, and only a
///   rule between days is drawn as one.
/// - TI-2: a message is late exactly when it reached this device five minutes
///   or more after it was sent or, where it is not known when it did, a
///   believed message above it was sent five minutes or more after it.
/// - TI-3: a time counts unless it is not known, later than `now`, or five
///   minutes or more after the message reached this device. In a list of at
///   most two servers each time that counts is believed. In a list of more, it
///   is when another server did not write five minutes or more before it: with
///   a believed message above it, or with its first message below it, as one of
///   the first two servers to write there.
/// - TI-4: a late message has the date exactly when it reached this device on
///   a later day than it was sent on, or a believed message above it was sent
///   on a later day.
/// - TI-5: a rule between days is drawn exactly when a message between it and
///   the next rule has no date, and the last rule drawn above it names another
///   day.
/// - TI-6: a message without a date is read under a rule that names the day
///   of the nearest rule above it in the list.
/// - TI-7: where the times never fall by five minutes, nothing is late, and
///   every rule with a message is drawn that names another day than the one
///   before it.
/// - TI-8: a message whose time does not count changes no other message.
/// - TI-9: in a list of three servers or more, one whose clock is ahead of all
///   the others makes no message late, however many it sends.
/// - TI-10: a row that is not drawn changes nothing for the others.
/// - TI-11: the function has no precondition and never panics.
/// - TI-12: a message known to have reached this device less than five minutes
///   after it was sent is never late.
/// - TI-13: in a list of three servers or more, neither rows that join it at
///   its ends nor the passing of time take a mark or a date away.
pub fn row_times(rows: &[Row], now: u64) -> (times: Vec<RowTime>)
    ensures
        times@.len() == rows@.len(),
        forall|at: int|
            0 <= at < rows@.len() ==> (#[trigger] times@[at]) == (RowTime {
                late: spec_late(rows@, now, at),
                dated: spec_dated(rows@, now, at),
                rule: spec_rule(rows@, now, at),
            }),
        // TI-1. What a row is that has a mark, a date or a rule.
        forall|at: int|
            0 <= at < rows@.len() && ((#[trigger] times@[at]).late || times@[at].dated) ==> {
                &&& times@[at].late
                &&& rows@[at].drawn
                &&& rows@[at].what is Message
                &&& rows@[at].what->Message_0.sent is Some
            },
        forall|at: int|
            0 <= at < rows@.len() && (#[trigger] times@[at]).rule ==> rows@[at].drawn
                && rows@[at].what is Day,
        // TI-2. The time of arrival alone is enough. TI-4. And so is its day.
        forall|at: int|
            #![trigger times@[at]]
            0 <= at < rows@.len() && rows@[at].drawn && rows@[at].what is Message && (
            rows@[at].what->Message_0.sent is Some) && (rows@[at].what->Message_0.reached is Some)
                && rows@[at].what->Message_0.reached->0.at - rows@[at].what->Message_0.sent->0.at
                >= 300_000 ==> {
                &&& times@[at].late
                &&& rows@[at].what->Message_0.sent->0.day < rows@[at].what->Message_0.reached->0.day
                    ==> times@[at].dated
            },
        // TI-12. Known to have come on time: never late, whatever else the
        // list holds.
        forall|at: int|
            #![trigger times@[at]]
            0 <= at < rows@.len() && rows@[at].what is Message && (
            rows@[at].what->Message_0.sent is Some) && (rows@[at].what->Message_0.reached is Some)
                && rows@[at].what->Message_0.reached->0.at - rows@[at].what->Message_0.sent->0.at
                < 300_000 ==> !times@[at].late && !times@[at].dated,
        // TI-2. Without a time of arrival, a late message has a message above
        // it that was sent five minutes or more later, by a time that counts.
        forall|at: int|
            0 <= at < rows@.len() && (#[trigger] times@[at]).late && (
            rows@[at].what->Message_0.reached is None) ==> exists|w: int|
                #![trigger rows@[w]]
                {
                    &&& 0 <= w < at
                    &&& spec_claims(rows@[w], now)
                    &&& rows@[w].what->Message_0.sent->0.at - rows@[at].what->Message_0.sent->0.at
                        >= 300_000
                },
        // TI-3. And in a list with three servers in it, at rows `i`, `j` and
        // `l`, another server did not write five minutes or more before that
        // message: one server alone makes nothing late.
        forall|at: int, i: int, j: int, l: int|
            #![trigger times@[at], rows@[i], rows@[j], rows@[l]]
            {
                &&& 0 <= at < rows@.len() && times@[at].late
                &&& rows@[at].what->Message_0.reached is None
                &&& 0 <= i < rows@.len() && spec_claims(rows@[i], now)
                &&& 0 <= j < rows@.len() && spec_claims(rows@[j], now)
                &&& 0 <= l < rows@.len() && spec_claims(rows@[l], now)
                &&& rows@[i].what->Message_0.server != rows@[j].what->Message_0.server
                &&& rows@[j].what->Message_0.server != rows@[l].what->Message_0.server
                &&& rows@[l].what->Message_0.server != rows@[i].what->Message_0.server
            } ==> exists|w: int, k: int|
                #![trigger rows@[w], rows@[k]]
                {
                    &&& 0 <= w < at
                    &&& 0 <= k < rows@.len()
                    &&& spec_claims(rows@[w], now)
                    &&& spec_claims(rows@[k], now)
                    &&& rows@[w].what->Message_0.server != rows@[k].what->Message_0.server
                    &&& rows@[w].what->Message_0.sent->0.at - rows@[at].what->Message_0.sent->0.at
                        >= 300_000
                    &&& rows@[w].what->Message_0.sent->0.at - rows@[k].what->Message_0.sent->0.at
                        < 300_000
                },
        // TI-3, TI-4. Where all the others who count are of one server, as in
        // a room of two, a message is believed.
        forall|by: int|
            #![trigger spec_heeded(rows@, times@, by)]
            0 <= by < rows@.len() && spec_claims(rows@[by], now) && (forall|i: int, j: int|
                #![trigger rows@[i], rows@[j]]
                0 <= i < rows@.len() && 0 <= j < rows@.len() && spec_claims(rows@[i], now)
                    && spec_claims(rows@[j], now) && rows@[i].what->Message_0.server
                    != rows@[by].what->Message_0.server && rows@[j].what->Message_0.server
                    != rows@[by].what->Message_0.server ==> rows@[i].what->Message_0.server
                    == rows@[j].what->Message_0.server) ==> spec_heeded(rows@, times@, by),
        // TI-3, TI-4. Two servers who wrote at about one time, one after the
        // other, are both believed.
        forall|k: int, w: int|
            #![trigger spec_heeded(rows@, times@, k), spec_heeded(rows@, times@, w)]
            0 <= k < w < rows@.len() && spec_claims(rows@[k], now) && spec_claims(rows@[w], now)
                && rows@[k].what->Message_0.server != rows@[w].what->Message_0.server && -300_000
                < rows@[k].what->Message_0.sent->0.at - rows@[w].what->Message_0.sent->0.at
                < 300_000 && (forall|j: int|
                k < j < w && spec_claims(#[trigger] rows@[j], now)
                    ==> rows@[j].what->Message_0.server == rows@[k].what->Message_0.server) ==> {
                &&& spec_heeded(rows@, times@, k)
                &&& spec_heeded(rows@, times@, w)
            },
        // TI-4. A message with the date arrived on a later day, or has a
        // message of a later day above it.
        forall|at: int|
            0 <= at < rows@.len() && (#[trigger] times@[at]).dated && !(
            rows@[at].what->Message_0.reached is Some && rows@[at].what->Message_0.sent->0.day
                < rows@[at].what->Message_0.reached->0.day) ==> exists|w: int|
                #![trigger rows@[w]]
                {
                    &&& 0 <= w < at
                    &&& spec_claims(rows@[w], now)
                    &&& rows@[at].what->Message_0.sent->0.day < rows@[w].what->Message_0.sent->0.day
                },
        // TI-5. A rule that is not drawn is one the panel would not draw, or
        // the last one drawn above it names its day, or each message below it,
        // before the next rule, has its date. There may be none.
        forall|at: int|
            0 <= at < rows@.len() && rows@[at].drawn && rows@[at].what is Day && !(
            #[trigger] times@[at]).rule ==> {
                ||| exists|above: int| #[trigger]
                    spec_read_under(rows@, times@, above, at) && rows@[above].what == rows@[at].what
                ||| forall|k: int| #[trigger] spec_in_section(rows@, at, k) ==> times@[k].dated
            },
        // TI-5. And neither holds of one that is drawn.
        forall|at: int|
            0 <= at < rows@.len() && (#[trigger] times@[at]).rule ==> {
                &&& forall|above: int| #[trigger]
                    spec_read_under(rows@, times@, above, at) ==> rows@[above].what
                        != rows@[at].what
                &&& exists|k: int| #[trigger] spec_in_section(rows@, at, k) && !times@[k].dated
            },
        // TI-6. No message under another day's rule: where the nearest rule
        // above a message without a date names a day, that is the day of the
        // rule it is read under.
        forall|named: int, at: int|
            #![trigger rows@[named], times@[at]]
            0 <= named < at < rows@.len() && rows@[at].drawn && rows@[at].what is Message
                && !times@[at].dated && rows@[named].drawn && rows@[named].what is Day && (forall|
                k: int,
            |
                named < k < at && (#[trigger] rows@[k]).drawn ==> !(rows@[k].what is Day))
                ==> exists|rule: int| #[trigger]
                spec_read_under(rows@, times@, rule, at) && rows@[rule].what == rows@[named].what,
{
    hide(spec_late);
    hide(spec_dated);
    hide(spec_rule);
    hide(spec_claims);
    hide(spec_heeded);
    hide(spec_read_under);
    hide(spec_in_section);
    let times = answers(rows, now);
    proof {
        lemma_answer_of_a_row(rows@, now, times@);
        lemma_answer_of_late(rows@, now, times@);
        lemma_answer_of_believed(rows@, now, times@);
        lemma_answer_of_rules(rows@, now, times@);
    }
    times
}

/// The answer of [`row_times`], in four passes over the rows.
fn answers(rows: &[Row], now: u64) -> (times: Vec<RowTime>)
    ensures
        spec_answered(rows@, now, times@),
{
    let length = rows.len();
    // Upward: whether one of the first two other servers below agrees.
    let mut agreed: Vec<bool> = vec![false; length];
    let mut below = Below { first: length, second: length, third: length };
    let mut at = length;
    while at > 0
        invariant
            at <= length == rows@.len(),
            agreed@.len() == length,
            spec_nearest(rows@, now, at as int, below),
            forall|i: int|
                at <= i < length && spec_counts(rows@[i], now) ==> #[trigger] agreed@[i]
                    == spec_agreed_below(rows@, now, i),
        decreases at,
    {
        at -= 1;
        if counts(&rows[at], now) {
            agreed[at] = agreed_below(rows, Ghost(now), at, &below);
            below = with_above(rows, Ghost(now), at, &below);
        }
    }
    let few = below.third == length;
    proof {
        lemma_three_servers(
            rows@,
            now,
            below.first as int,
            below.second as int,
            below.third as int,
        );
    }
    // Downward: what is late and what is dated, by the believed ones above.
    let mut times: Vec<RowTime> = Vec::with_capacity(length);
    let mut above = Above { latest: None, other: None, day: None };
    while at < length
        invariant
            at <= length == rows@.len(),
            agreed@.len() == length,
            times@.len() == at,
            few == !spec_three_servers(rows@, now),
            forall|i: int|
                0 <= i < length && spec_counts(rows@[i], now) ==> #[trigger] agreed@[i]
                    == spec_agreed_below(rows@, now, i),
            spec_latest(rows@, now, at as int, above),
            forall|i: int|
                0 <= i < at ==> #[trigger] times@[i] == (RowTime {
                    late: spec_late(rows@, now, i),
                    dated: spec_dated(rows@, now, i),
                    rule: false,
                }),
        decreases length - at,
    {
        proof {
            lemma_believed(rows@, now, at as int);
        }
        let late = late(rows, Ghost(now), at, &above);
        let dated = late && of_a_later_day(rows, Ghost(now), at, &above);
        times.push(RowTime { late, dated, rule: false });
        if counts(&rows[at], now) && (few || agreed[at] || agreed_above(
            rows,
            Ghost(now),
            at,
            &above,
        )) {
            above = with_below(rows, Ghost(now), at, &above);
        }
        at += 1;
    }
    // Upward: which rules somebody needs.
    let mut wanted = false;
    while at > 0
        invariant
            at <= length == rows@.len(),
            times@.len() == length,
            wanted == spec_wanted(rows@, now, at as int),
            forall|i: int|
                0 <= i < length ==> #[trigger] times@[i] == (RowTime {
                    late: spec_late(rows@, now, i),
                    dated: spec_dated(rows@, now, i),
                    rule: at <= i && spec_needed(rows@, now, i),
                }),
        decreases at,
    {
        at -= 1;
        proof {
            lemma_wanted(rows@, now, at as int);
        }
        if rows[at].drawn {
            match rows[at].what {
                What::Day(_) => {
                    let time = times[at];
                    times[at] = RowTime { rule: wanted, ..time };
                    wanted = false;
                },
                What::Message(_) => {
                    wanted = wanted || !times[at].dated;
                },
                What::Other => {},
            }
        }
    }
    // Downward: of those, the ones that name another day than the last.
    let mut named: Option<i64> = None;
    while at < length
        invariant
            at <= length == rows@.len(),
            times@.len() == length,
            named == spec_day_named_above(rows@, now, at as int),
            forall|i: int|
                0 <= i < length ==> #[trigger] times@[i] == (RowTime {
                    late: spec_late(rows@, now, i),
                    dated: spec_dated(rows@, now, i),
                    rule: if i < at {
                        spec_rule(rows@, now, i)
                    } else {
                        spec_needed(rows@, now, i)
                    },
                }),
        decreases length - at,
    {
        let time = times[at];
        if let (true, What::Day(day)) = (time.rule, rows[at].what) {
            times[at] = RowTime { rule: named != Some(day), ..time };
            named = Some(day);
        }
        at += 1;
    }
    times
}

/// The first messages below a place of the three servers nearest to it, by
/// their places. The number of rows stands for none.
struct Below {
    /// The first message whose time counts.
    first: usize,
    /// The first of another server than that of `first`.
    second: usize,
    /// The first of another server than those of `first` and `second`.
    third: usize,
}

/// What [`row_times`] keeps of the believed messages above a place, by their
/// places.
struct Above {
    /// One that was sent last.
    latest: Option<usize>,
    /// One that was sent last of those of another server than that of
    /// `latest`.
    other: Option<usize>,
    /// One that was sent on the last day.
    day: Option<usize>,
}

/// Whether row `k` is the first from row `from` on whose time counts and
/// whose server is neither `one` nor `two`. The number of rows stands for
/// none.
spec fn spec_first_but(
    rows: Seq<Row>,
    now: u64,
    from: int,
    one: Option<u64>,
    two: Option<u64>,
    k: int,
) -> bool {
    &&& from <= k <= rows.len()
    &&& k < rows.len() ==> spec_other(rows[k], now, one, two)
    &&& forall|i: int| from <= i < k ==> !spec_other(#[trigger] rows[i], now, one, two)
}

/// Whether the time of `row` counts and its server is neither `one` nor
/// `two`.
spec fn spec_other(row: Row, now: u64, one: Option<u64>, two: Option<u64>) -> bool {
    spec_counts(row, now) && one != Some(spec_server(row)) && two != Some(spec_server(row))
}

/// The server of row `at`, and `None` past the end.
spec fn spec_server_at(rows: Seq<Row>, at: int) -> Option<u64> {
    if 0 <= at < rows.len() {
        Some(spec_server(rows[at]))
    } else {
        None
    }
}

/// Whether `below` holds the first messages of the nearest servers from row
/// `from` on.
spec fn spec_nearest(rows: Seq<Row>, now: u64, from: int, below: Below) -> bool {
    let first = spec_server_at(rows, below.first as int);
    let second = spec_server_at(rows, below.second as int);
    &&& spec_first_but(rows, now, from, None, None, below.first as int)
    &&& spec_first_but(rows, now, from, first, None, below.second as int)
    &&& spec_first_but(rows, now, from, first, second, below.third as int)
}

/// Whether one of the first two other servers to write below row `at` did not
/// write well before it.
spec fn spec_agreed_below(rows: Seq<Row>, now: u64, at: int) -> bool {
    exists|k: int| #[trigger]
        spec_of_first_two(rows, now, at, k) && !spec_well_before(rows[k], rows[at])
}

/// Whether a believed message of another server above row `at` was not sent
/// well before it.
spec fn spec_agreed_above(rows: Seq<Row>, now: u64, at: int) -> bool {
    exists|k: int|
        0 <= k < at && #[trigger] spec_believed(rows, now, k) && spec_server(rows[k])
            != spec_server(rows[at]) && !spec_well_before(rows[k], rows[at])
}

/// Whether `above` holds the latest of the believed messages above row `at`.
spec fn spec_latest(rows: Seq<Row>, now: u64, at: int, above: Above) -> bool {
    &&& match above.latest {
        Some(w) => {
            &&& w < at && spec_believed(rows, now, w as int)
            &&& forall|k: int|
                0 <= k < at && #[trigger] spec_believed(rows, now, k) ==> spec_sent(rows[k])
                    <= spec_sent(rows[w as int])
        },
        None => above.other is None && forall|k: int|
            0 <= k < at ==> !#[trigger] spec_believed(rows, now, k),
    }
    &&& above.latest matches Some(latest) ==> match above.other {
        Some(w) => {
            &&& w < at && spec_believed(rows, now, w as int)
            &&& spec_server(rows[w as int]) != spec_server(rows[latest as int])
            &&& forall|k: int|
                0 <= k < at && #[trigger] spec_believed(rows, now, k) && spec_server(rows[k])
                    != spec_server(rows[latest as int]) ==> spec_sent(rows[k]) <= spec_sent(
                    rows[w as int],
                )
        },
        None => forall|k: int|
            0 <= k < at && #[trigger] spec_believed(rows, now, k) ==> spec_server(rows[k])
                == spec_server(rows[latest as int]),
    }
    &&& match above.day {
        Some(w) => {
            &&& w < at && spec_believed(rows, now, w as int)
            &&& forall|k: int|
                0 <= k < at && #[trigger] spec_believed(rows, now, k) ==> spec_day(rows[k])
                    <= spec_day(rows[w as int])
        },
        None => forall|k: int| 0 <= k < at ==> !#[trigger] spec_believed(rows, now, k),
    }
}

/// Whether a drawn message without a date stands from row `from` on, before
/// the next rule.
spec fn spec_wanted(rows: Seq<Row>, now: u64, from: int) -> bool {
    exists|k: int| #[trigger] spec_unruled(rows, from, k) && !spec_dated(rows, now, k)
}

/// Whether row `k` is a drawn message from row `from` on, before the next
/// rule.
spec fn spec_unruled(rows: Seq<Row>, from: int, k: int) -> bool {
    &&& from <= k < rows.len()
    &&& rows[k].drawn
    &&& rows[k].what is Message
    &&& forall|j: int| from <= j < k ==> !spec_day_rule(#[trigger] rows[j])
}

/// Whether what was sent at `early` was sent well before what was sent at
/// `later`.
fn well_before(early: u64, later: u64) -> (yes: bool)
    ensures
        yes == (early + LATE_MS <= later),
{
    later >= LATE_MS && early <= later - LATE_MS
}

/// The server of a message.
fn server(row: &Row) -> (server: u64)
    ensures
        row.what is Message ==> server == spec_server(*row),
{
    if let What::Message(message) = row.what {
        message.server
    } else {
        0
    }
}

/// When a message was sent whose time is known.
fn sent(row: &Row) -> (sent: Moment)
    ensures
        spec_timed(*row) ==> sent.at == spec_sent(*row) && sent.day == spec_day(*row),
{
    if let What::Message(Message { sent: Some(sent), .. }) = row.what {
        sent
    } else {
        Moment { at: 0, day: 0 }
    }
}

/// Whether the time of `row` says anything about other messages.
fn counts(row: &Row, now: u64) -> (yes: bool)
    ensures
        yes == spec_counts(*row, now),
{
    if let What::Message(Message { sent: Some(sent), reached, .. }) = row.what {
        row.drawn && sent.at <= now && match reached {
            Some(reached) => !well_before(reached.at, sent.at),
            None => true,
        }
    } else {
        false
    }
}

/// Whether one of the first two other servers below row `at` agrees with it,
/// from the nearest servers below it.
fn agreed_below(rows: &[Row], Ghost(now): Ghost<u64>, at: usize, below: &Below) -> (yes: bool)
    requires
        at < rows@.len(),
        spec_counts(rows@[at as int], now),
        spec_nearest(rows@, now, at + 1, *below),
    ensures
        yes == spec_agreed_below(rows@, now, at as int),
{
    let own = server(&rows[at]);
    let (one, two) = if below.first < rows.len() && server(&rows[below.first]) == own {
        (below.second, below.third)
    } else if below.second < rows.len() && server(&rows[below.second]) == own {
        (below.first, below.third)
    } else {
        (below.first, below.second)
    };
    proof {
        lemma_first_two(rows@, now, at as int, one as int, two as int);
        assert(one < rows.len() ==> spec_of_first_two(rows@, now, at as int, one as int));
        assert(two < rows.len() ==> spec_of_first_two(rows@, now, at as int, two as int));
    }
    let later = sent(&rows[at]).at;
    (one < rows.len() && !well_before(sent(&rows[one]).at, later)) || (two < rows.len()
        && !well_before(sent(&rows[two]).at, later))
}

/// The nearest servers from row `at` on, from those below it.
fn with_above(rows: &[Row], Ghost(now): Ghost<u64>, at: usize, below: &Below) -> (with: Below)
    requires
        at < rows@.len(),
        spec_counts(rows@[at as int], now),
        spec_nearest(rows@, now, at + 1, *below),
    ensures
        spec_nearest(rows@, now, at as int, with),
{
    let own = server(&rows[at]);
    if below.first < rows.len() && server(&rows[below.first]) == own {
        Below { first: at, second: below.second, third: below.third }
    } else if below.second < rows.len() && server(&rows[below.second]) == own {
        Below { first: at, second: below.first, third: below.third }
    } else {
        Below { first: at, second: below.first, third: below.second }
    }
}

/// Whether row `at` is late, from the latest believed messages above it.
fn late(rows: &[Row], Ghost(now): Ghost<u64>, at: usize, above: &Above) -> (yes: bool)
    requires
        at < rows@.len(),
        spec_latest(rows@, now, at as int, *above),
    ensures
        yes == spec_late(rows@, now, at as int),
{
    if let What::Message(Message { sent: Some(own), reached, .. }) = rows[at].what {
        rows[at].drawn && match (reached, above.latest) {
            (Some(reached), _) => well_before(own.at, reached.at),
            (None, Some(latest)) => well_before(own.at, sent(&rows[latest]).at),
            (None, None) => false,
        }
    } else {
        false
    }
}

/// Whether the late row `at` arrived on a later day than it was sent on, or a
/// believed message above it is of a later day.
fn of_a_later_day(rows: &[Row], Ghost(now): Ghost<u64>, at: usize, above: &Above) -> (yes: bool)
    requires
        at < rows@.len(),
        spec_latest(rows@, now, at as int, *above),
        spec_late(rows@, now, at as int),
    ensures
        yes == spec_dated(rows@, now, at as int),
{
    if let What::Message(Message { sent: Some(own), reached, .. }) = rows[at].what {
        let arrived_later = match reached {
            Some(reached) => own.day < reached.day,
            None => false,
        };
        arrived_later || match above.day {
            Some(latest) => own.day < sent(&rows[latest]).day,
            None => false,
        }
    } else {
        false
    }
}

/// Whether a believed message of another server above row `at` was not sent
/// well before it.
fn agreed_above(rows: &[Row], Ghost(now): Ghost<u64>, at: usize, above: &Above) -> (yes: bool)
    requires
        at < rows@.len(),
        spec_counts(rows@[at as int], now),
        spec_latest(rows@, now, at as int, *above),
    ensures
        yes == spec_agreed_above(rows@, now, at as int),
{
    let own = server(&rows[at]);
    let other = match above.latest {
        Some(latest) if server(&rows[latest]) == own => above.other,
        latest => latest,
    };
    match other {
        Some(other) => !well_before(sent(&rows[other]).at, sent(&rows[at]).at),
        None => false,
    }
}

/// The latest believed messages above the row below `at`, from those above
/// `at`, which is believed.
fn with_below(rows: &[Row], Ghost(now): Ghost<u64>, at: usize, above: &Above) -> (with: Above)
    requires
        at < rows@.len(),
        spec_believed(rows@, now, at as int),
        spec_latest(rows@, now, at as int, *above),
    ensures
        spec_latest(rows@, now, at + 1, with),
{
    let own = sent(&rows[at]);
    let day = match above.day {
        Some(day) if own.day <= sent(&rows[day]).day => day,
        _ => at,
    };
    let (latest, other) = match above.latest {
        None => (at, None),
        Some(latest) => {
            let later = sent(&rows[latest]).at < own.at;
            if server(&rows[latest]) == server(&rows[at]) {
                (
                    if later {
                        at
                    } else {
                        latest
                    },
                    above.other,
                )
            } else if later {
                (at, Some(latest))
            } else {
                match above.other {
                    Some(other) if own.at <= sent(&rows[other]).at => (latest, Some(other)),
                    _ => (latest, Some(at)),
                }
            }
        },
    };
    Above { latest: Some(latest), other, day: Some(day) }
}

/// A message is believed where one above it is that agrees with it.
proof fn lemma_believed_by_one_above(rows: Seq<Row>, now: u64, at: int, k: int)
    requires
        0 <= k < at < rows.len(),
        spec_counts(rows[at], now),
        spec_believed(rows, now, k),
        spec_server(rows[k]) != spec_server(rows[at]),
        !spec_well_before(rows[k], rows[at]),
    ensures
        spec_believed(rows, now, at),
{
}

/// What [`spec_believed`] says, by the names the body uses.
proof fn lemma_believed(rows: Seq<Row>, now: u64, at: int)
    requires
        0 <= at < rows.len(),
    ensures
        spec_believed(rows, now, at) == (spec_counts(rows[at], now) && (!spec_three_servers(
            rows,
            now,
        ) || spec_agreed_below(rows, now, at) || spec_agreed_above(rows, now, at))),
{
    if spec_counts(rows[at], now) && spec_agreed_above(rows, now, at) {
        let k = choose|k: int|
            0 <= k < at && #[trigger] spec_believed(rows, now, k) && spec_server(rows[k])
                != spec_server(rows[at]) && !spec_well_before(rows[k], rows[at]);
        lemma_believed_by_one_above(rows, now, at, k);
    }
    if spec_believed(rows, now, at) {
        assert forall|k: int|
            #![trigger spec_well_before(rows[k], rows[at])]
            0 <= k < at && spec_believed(rows, now, k) && spec_server(rows[k]) != spec_server(
                rows[at],
            ) && !spec_well_before(rows[k], rows[at]) implies spec_agreed_above(rows, now, at) by {}
    }
}

/// Of the first two other servers to write below row `at`, `one` and `two` are
/// the first messages.
proof fn lemma_first_two(rows: Seq<Row>, now: u64, at: int, one: int, two: int)
    requires
        0 <= at < rows.len(),
        spec_first_but(rows, now, at + 1, spec_server_at(rows, at), None, one),
        spec_first_but(rows, now, at + 1, spec_server_at(rows, at), spec_server_at(rows, one), two),
    ensures
        forall|k: int| #[trigger]
            spec_of_first_two(rows, now, at, k) <==> k < rows.len() && (k == one || k == two),
{
}

/// There are three servers where the third is found.
proof fn lemma_three_servers(rows: Seq<Row>, now: u64, first: int, second: int, third: int)
    requires
        spec_first_but(rows, now, 0, None, None, first),
        spec_first_but(rows, now, 0, spec_server_at(rows, first), None, second),
        spec_first_but(
            rows,
            now,
            0,
            spec_server_at(rows, first),
            spec_server_at(rows, second),
            third,
        ),
    ensures
        spec_three_servers(rows, now) <==> third < rows.len(),
{
}

/// What is wanted from row `at` on, from what is wanted below it.
proof fn lemma_wanted(rows: Seq<Row>, now: u64, at: int)
    requires
        0 <= at < rows.len(),
    ensures
        !spec_wanted(rows, now, rows.len() as int),
        spec_needed(rows, now, at) <==> spec_day_rule(rows[at]) && spec_wanted(rows, now, at + 1),
        spec_wanted(rows, now, at) <==> !spec_day_rule(rows[at]) && (spec_wanted(rows, now, at + 1)
            || (rows[at].drawn && rows[at].what is Message && !spec_dated(rows, now, at))),
{
    assert forall|k: int|
        #![trigger spec_in_section(rows, at, k)]
        #![trigger spec_unruled(rows, at, k)]
        #![trigger spec_unruled(rows, at + 1, k)]
        at < k implies spec_in_section(rows, at, k) == spec_unruled(rows, at + 1, k)
        && spec_unruled(rows, at, k) == (!spec_day_rule(rows[at]) && spec_unruled(
        rows,
        at + 1,
        k,
    )) by {}
    assert(spec_unruled(rows, at, at) == (rows[at].drawn && rows[at].what is Message));
}

/// A drawn event of server `server`, sent `sent` milliseconds after the epoch
/// on day `day`, for the values below.
pub closed spec fn spec_event(server: u64, sent: u64, day: i64, reached: Option<Moment>) -> Row {
    Row {
        drawn: true,
        what: What::Message(Message { server, sent: Some(Moment { at: sent, day }), reached }),
    }
}

/// A drawn event sent `minute` minutes after the epoch, with no time of
/// arrival, for the values below.
pub closed spec fn spec_said(server: u64, minute: u64, day: i64) -> Row {
    spec_event(server, (minute * 60_000) as u64, day, None)
}

/// The same, known to have reached this device `reached` minutes after the
/// epoch, on day `reached_day`.
pub closed spec fn spec_came(
    server: u64,
    minute: u64,
    day: i64,
    reached: u64,
    reached_day: i64,
) -> Row {
    spec_event(
        server,
        (minute * 60_000) as u64,
        day,
        Some(Moment { at: (reached * 60_000) as u64, day: reached_day }),
    )
}

/// A drawn event whose time is not known, for the values below.
pub closed spec fn spec_untimed(server: u64) -> Row {
    Row { drawn: true, what: What::Message(Message { server, sent: None, reached: None }) }
}

/// A rule between days that the panel would draw, for the values below.
pub closed spec fn spec_ruled(day: i64) -> Row {
    Row { drawn: true, what: What::Day(day) }
}

/// The same row, not drawn, for the values below.
pub closed spec fn spec_hidden(row: Row) -> Row {
    Row { drawn: false, what: row.what }
}

/// TI-2, in values: five minutes to the millisecond, by the order and by the
/// time of arrival, and at both ends of the clock.
pub proof fn lemma_ti2_late_in_values()
    ensures
        LATE_MS == 5 * 60 * 1000,
        // By the order: exactly five minutes, and a millisecond less.
        spec_late(seq![spec_event(1, 300_000, 0, None), spec_event(2, 0, 0, None)], u64::MAX, 1),
        !spec_late(seq![spec_event(1, 299_999, 0, None), spec_event(2, 0, 0, None)], u64::MAX, 1),
        // The later message is not the late one, and the order counts.
        !spec_late(seq![spec_event(1, 300_000, 0, None), spec_event(2, 0, 0, None)], u64::MAX, 0),
        !spec_late(seq![spec_event(2, 0, 0, None), spec_event(1, 300_000, 0, None)], u64::MAX, 0),
        // One server can be behind itself.
        spec_late(seq![spec_event(1, 300_000, 0, None), spec_event(1, 0, 0, None)], u64::MAX, 1),
        // By the time of arrival.
        spec_late(seq![spec_event(1, 0, 0, Some(Moment { at: 300_000, day: 0 }))], u64::MAX, 0),
        !spec_late(seq![spec_event(1, 0, 0, Some(Moment { at: 299_999, day: 0 }))], u64::MAX, 0),
        !spec_late(seq![spec_event(1, 300_000, 0, Some(Moment { at: 0, day: 0 }))], u64::MAX, 0),
        !spec_late(
            seq![spec_event(1, u64::MAX, 0, Some(Moment { at: u64::MAX, day: 0 }))],
            u64::MAX,
            0,
        ),
        !spec_late(seq![spec_event(1, u64::MAX, 0, Some(Moment { at: 0, day: 0 }))], 0, 0),
        spec_late(seq![spec_event(1, 0, 0, Some(Moment { at: u64::MAX, day: 0 }))], 0, 0),
        // The largest time there is, above the smallest.
        spec_late(seq![spec_event(1, u64::MAX, 0, None), spec_event(2, 0, 0, None)], u64::MAX, 1),
        // A time that is not known, on either side, and a row not drawn.
        !spec_late(seq![spec_said(1, 60, 0), spec_untimed(2)], u64::MAX, 1),
        !spec_late(seq![spec_untimed(1), spec_said(2, 0, 0)], u64::MAX, 1),
        !spec_late(seq![spec_hidden(spec_came(1, 0, 0, 5, 0))], u64::MAX, 0),
{
    hide(spec_late);
    hide(spec_dated);
    hide(spec_rule);
    hide(spec_work_late);
    hide(spec_work_dated);
    hide(spec_work_rule);
    lemma_worked();
    assert(spec_work_late(
        seq![spec_event(1, 300_000, 0, None), spec_event(2, 0, 0, None)],
        u64::MAX,
        1,
    )) by (compute_only);
    assert(!spec_work_late(
        seq![spec_event(1, 299_999, 0, None), spec_event(2, 0, 0, None)],
        u64::MAX,
        1,
    )) by (compute_only);
    assert(!spec_work_late(
        seq![spec_event(1, 300_000, 0, None), spec_event(2, 0, 0, None)],
        u64::MAX,
        0,
    )) by (compute_only);
    assert(!spec_work_late(
        seq![spec_event(2, 0, 0, None), spec_event(1, 300_000, 0, None)],
        u64::MAX,
        0,
    )) by (compute_only);
    assert(spec_work_late(
        seq![spec_event(1, 300_000, 0, None), spec_event(1, 0, 0, None)],
        u64::MAX,
        1,
    )) by (compute_only);
    assert(spec_work_late(
        seq![spec_event(1, 0, 0, Some(Moment { at: 300_000, day: 0 }))],
        u64::MAX,
        0,
    )) by (compute_only);
    assert(!spec_work_late(
        seq![spec_event(1, 0, 0, Some(Moment { at: 299_999, day: 0 }))],
        u64::MAX,
        0,
    )) by (compute_only);
    assert(!spec_work_late(
        seq![spec_event(1, 300_000, 0, Some(Moment { at: 0, day: 0 }))],
        u64::MAX,
        0,
    )) by (compute_only);
    assert(!spec_work_late(
        seq![spec_event(1, u64::MAX, 0, Some(Moment { at: u64::MAX, day: 0 }))],
        u64::MAX,
        0,
    )) by (compute_only);
    assert(!spec_work_late(seq![spec_event(1, u64::MAX, 0, Some(Moment { at: 0, day: 0 }))], 0, 0))
        by (compute_only);
    assert(spec_work_late(seq![spec_event(1, 0, 0, Some(Moment { at: u64::MAX, day: 0 }))], 0, 0))
        by (compute_only);
    assert(spec_work_late(
        seq![spec_event(1, u64::MAX, 0, None), spec_event(2, 0, 0, None)],
        u64::MAX,
        1,
    )) by (compute_only);
    assert(!spec_work_late(seq![spec_said(1, 60, 0), spec_untimed(2)], u64::MAX, 1))
        by (compute_only);
    assert(!spec_work_late(seq![spec_untimed(1), spec_said(2, 0, 0)], u64::MAX, 1))
        by (compute_only);
    assert(!spec_work_late(seq![spec_hidden(spec_came(1, 0, 0, 5, 0))], u64::MAX, 0))
        by (compute_only);
}

/// TI-3, in values: server 2 writes at minute 60, among messages of the first
/// minutes. Whether these are late says whether server 2 is believed.
pub proof fn lemma_ti3_who_is_believed_in_values()
    ensures
// A list of two servers: believed, however often they write.

        ({
            let rows = seq![
                spec_said(2, 60, 0),
                spec_said(3, 1, 0),
                spec_said(3, 2, 0),
                spec_said(2, 61, 0),
                spec_said(3, 3, 0),
            ];
            &&& spec_late(rows, u64::MAX, 1)
            &&& spec_late(rows, u64::MAX, 2)
            &&& !spec_late(rows, u64::MAX, 3)
            &&& spec_late(rows, u64::MAX, 4)
        }),
        // A third server's first message, well before them: not any more.
        ({
            let rows = seq![spec_said(2, 60, 0), spec_said(3, 1, 0), spec_said(1, 2, 0)];
            &&& !spec_late(rows, u64::MAX, 1)
            &&& !spec_late(rows, u64::MAX, 2)
        }),
        // A third server's first message near them: still believed.
        ({
            let rows = seq![spec_said(2, 60, 0), spec_said(3, 1, 0), spec_said(1, 58, 0)];
            &&& spec_late(rows, u64::MAX, 1)
            &&& !spec_late(rows, u64::MAX, 2)
        }),
        // Three servers, and one below: not believed yet.
        !spec_late(seq![spec_said(1, 0, 0), spec_said(2, 60, 0), spec_said(3, 1, 0)], u64::MAX, 2),
        // Two below, both well before: not believed.
        ({
            let rows = seq![
                spec_said(1, 0, 0),
                spec_said(2, 60, 0),
                spec_said(3, 1, 0),
                spec_said(1, 2, 0),
            ];
            &&& !spec_late(rows, u64::MAX, 2)
            &&& !spec_late(rows, u64::MAX, 3)
        }),
        // Three people of one server below are one server: not believed.
        ({
            let rows = seq![
                spec_said(1, 0, 0),
                spec_said(2, 60, 0),
                spec_said(3, 1, 0),
                spec_said(3, 2, 0),
                spec_said(3, 3, 0),
            ];
            &&& !spec_late(rows, u64::MAX, 2)
            &&& !spec_late(rows, u64::MAX, 3)
            &&& !spec_late(rows, u64::MAX, 4)
        }),
        // Several people of server 2, all ahead: none is believed.
        ({
            let rows = seq![
                spec_said(2, 60, 0),
                spec_said(2, 61, 0),
                spec_said(3, 1, 0),
                spec_said(2, 62, 0),
                spec_said(1, 2, 0),
                spec_said(2, 63, 0),
                spec_said(3, 3, 0),
            ];
            &&& !spec_late(rows, u64::MAX, 2)
            &&& !spec_late(rows, u64::MAX, 4)
            &&& !spec_late(rows, u64::MAX, 6)
        }),
        // The first other wrote near them, and nobody else has yet: believed.
        spec_late(
            seq![spec_said(1, 0, 0), spec_said(2, 60, 0), spec_said(3, 58, 0), spec_said(2, 1, 0)],
            u64::MAX,
            3,
        ),
        // The first other near them, the second well before: believed.
        spec_late(
            seq![spec_said(1, 0, 0), spec_said(2, 60, 0), spec_said(3, 58, 0), spec_said(1, 2, 0)],
            u64::MAX,
            3,
        ),
        // The first well before, the second four minutes before: believed.
        ({
            let rows = seq![
                spec_said(1, 0, 0),
                spec_said(2, 60, 0),
                spec_said(3, 1, 0),
                spec_said(1, 56, 0),
            ];
            &&& spec_late(rows, u64::MAX, 2)
            &&& !spec_late(rows, u64::MAX, 3)
        }),
        // Exactly five minutes before them: not believed.
        !spec_late(
            seq![spec_said(1, 0, 0), spec_said(2, 60, 0), spec_said(3, 1, 0), spec_said(1, 55, 0)],
            u64::MAX,
            2,
        ),
        // Of each of the two only the first message is looked at: server 3
        // wrote near only later, or only at first.
        !spec_late(
            seq![spec_said(2, 60, 0), spec_said(3, 1, 0), spec_said(3, 58, 0), spec_said(1, 2, 0)],
            u64::MAX,
            1,
        ),
        spec_late(
            seq![spec_said(2, 60, 0), spec_said(3, 58, 0), spec_said(3, 1, 0), spec_said(1, 2, 0)],
            u64::MAX,
            2,
        ),
        // A third other who wrote near changes nothing: not believed.
        ({
            let rows = seq![
                spec_said(1, 0, 0),
                spec_said(2, 60, 0),
                spec_said(3, 1, 0),
                spec_said(1, 2, 0),
                spec_said(4, 58, 0),
            ];
            &&& !spec_late(rows, u64::MAX, 2)
            &&& !spec_late(rows, u64::MAX, 3)
        }),
        // Somebody above wrote four minutes before them: server 2 is
        // believed, and makes a message of minute 53 late.
        spec_late(
            seq![spec_said(1, 56, 0), spec_said(2, 60, 0), spec_said(3, 1, 0), spec_said(4, 53, 0)],
            u64::MAX,
            3,
        ),
        // Exactly five minutes before them: not believed.
        !spec_late(
            seq![spec_said(1, 55, 0), spec_said(2, 60, 0), spec_said(3, 1, 0), spec_said(4, 53, 0)],
            u64::MAX,
            3,
        ),
        // The same server above them, near, says nothing for them.
        !spec_late(
            seq![spec_said(2, 58, 0), spec_said(2, 60, 0), spec_said(3, 1, 0), spec_said(4, 2, 0)],
            u64::MAX,
            3,
        ),
        // Nor does another server that is itself not believed: 1 and 4 are an
        // hour ahead, with two servers below each before the other.
        ({
            let rows = seq![
                spec_said(1, 60, 0),
                spec_said(2, 1, 0),
                spec_said(3, 2, 0),
                spec_said(4, 61, 0),
                spec_said(2, 3, 0),
                spec_said(3, 4, 0),
            ];
            forall|at: int| 0 <= at < 6 ==> !#[trigger] spec_late(rows, u64::MAX, at)
        }),
        // Two servers an hour ahead, one after the other, are both believed.
        ({
            let rows = seq![
                spec_said(1, 60, 0),
                spec_said(2, 61, 0),
                spec_said(3, 1, 0),
                spec_said(4, 2, 0),
            ];
            &&& spec_late(rows, u64::MAX, 2)
            &&& spec_late(rows, u64::MAX, 3)
        }),
{
    hide(spec_late);
    hide(spec_dated);
    hide(spec_rule);
    hide(spec_work_late);
    hide(spec_work_dated);
    hide(spec_work_rule);
    lemma_worked();
    assert(({
        let rows = seq![
            spec_said(2, 60, 0),
            spec_said(3, 1, 0),
            spec_said(3, 2, 0),
            spec_said(2, 61, 0),
            spec_said(3, 3, 0),
        ];
        &&& spec_work_late(rows, u64::MAX, 1)
        &&& spec_work_late(rows, u64::MAX, 2)
        &&& !spec_work_late(rows, u64::MAX, 3)
        &&& spec_work_late(rows, u64::MAX, 4)
    })) by (compute_only);
    assert(({
        let rows = seq![spec_said(2, 60, 0), spec_said(3, 1, 0), spec_said(1, 2, 0)];
        &&& !spec_work_late(rows, u64::MAX, 1)
        &&& !spec_work_late(rows, u64::MAX, 2)
    })) by (compute_only);
    assert(({
        let rows = seq![spec_said(2, 60, 0), spec_said(3, 1, 0), spec_said(1, 58, 0)];
        &&& spec_work_late(rows, u64::MAX, 1)
        &&& !spec_work_late(rows, u64::MAX, 2)
    })) by (compute_only);
    assert(!spec_work_late(
        seq![spec_said(1, 0, 0), spec_said(2, 60, 0), spec_said(3, 1, 0)],
        u64::MAX,
        2,
    )) by (compute_only);
    assert(({
        let rows = seq![
            spec_said(1, 0, 0),
            spec_said(2, 60, 0),
            spec_said(3, 1, 0),
            spec_said(1, 2, 0),
        ];
        &&& !spec_work_late(rows, u64::MAX, 2)
        &&& !spec_work_late(rows, u64::MAX, 3)
    })) by (compute_only);
    assert(({
        let rows = seq![
            spec_said(1, 0, 0),
            spec_said(2, 60, 0),
            spec_said(3, 1, 0),
            spec_said(3, 2, 0),
            spec_said(3, 3, 0),
        ];
        &&& !spec_work_late(rows, u64::MAX, 2)
        &&& !spec_work_late(rows, u64::MAX, 3)
        &&& !spec_work_late(rows, u64::MAX, 4)
    })) by (compute_only);
    assert(({
        let rows = seq![
            spec_said(2, 60, 0),
            spec_said(2, 61, 0),
            spec_said(3, 1, 0),
            spec_said(2, 62, 0),
            spec_said(1, 2, 0),
            spec_said(2, 63, 0),
            spec_said(3, 3, 0),
        ];
        &&& !spec_work_late(rows, u64::MAX, 2)
        &&& !spec_work_late(rows, u64::MAX, 4)
        &&& !spec_work_late(rows, u64::MAX, 6)
    })) by (compute_only);
    assert(spec_work_late(
        seq![spec_said(1, 0, 0), spec_said(2, 60, 0), spec_said(3, 58, 0), spec_said(2, 1, 0)],
        u64::MAX,
        3,
    )) by (compute_only);
    assert(spec_work_late(
        seq![spec_said(1, 0, 0), spec_said(2, 60, 0), spec_said(3, 58, 0), spec_said(1, 2, 0)],
        u64::MAX,
        3,
    )) by (compute_only);
    assert(({
        let rows = seq![
            spec_said(1, 0, 0),
            spec_said(2, 60, 0),
            spec_said(3, 1, 0),
            spec_said(1, 56, 0),
        ];
        &&& spec_work_late(rows, u64::MAX, 2)
        &&& !spec_work_late(rows, u64::MAX, 3)
    })) by (compute_only);
    assert(!spec_work_late(
        seq![spec_said(1, 0, 0), spec_said(2, 60, 0), spec_said(3, 1, 0), spec_said(1, 55, 0)],
        u64::MAX,
        2,
    )) by (compute_only);
    assert(!spec_work_late(
        seq![spec_said(2, 60, 0), spec_said(3, 1, 0), spec_said(3, 58, 0), spec_said(1, 2, 0)],
        u64::MAX,
        1,
    )) by (compute_only);
    assert(spec_work_late(
        seq![spec_said(2, 60, 0), spec_said(3, 58, 0), spec_said(3, 1, 0), spec_said(1, 2, 0)],
        u64::MAX,
        2,
    )) by (compute_only);
    assert(({
        let rows = seq![
            spec_said(1, 0, 0),
            spec_said(2, 60, 0),
            spec_said(3, 1, 0),
            spec_said(1, 2, 0),
            spec_said(4, 58, 0),
        ];
        &&& !spec_work_late(rows, u64::MAX, 2)
        &&& !spec_work_late(rows, u64::MAX, 3)
    })) by (compute_only);
    assert(spec_work_late(
        seq![spec_said(1, 56, 0), spec_said(2, 60, 0), spec_said(3, 1, 0), spec_said(4, 53, 0)],
        u64::MAX,
        3,
    )) by (compute_only);
    assert(!spec_work_late(
        seq![spec_said(1, 55, 0), spec_said(2, 60, 0), spec_said(3, 1, 0), spec_said(4, 53, 0)],
        u64::MAX,
        3,
    )) by (compute_only);
    assert(!spec_work_late(
        seq![spec_said(2, 58, 0), spec_said(2, 60, 0), spec_said(3, 1, 0), spec_said(4, 2, 0)],
        u64::MAX,
        3,
    )) by (compute_only);
    assert(({
        let rows = seq![
            spec_said(1, 60, 0),
            spec_said(2, 1, 0),
            spec_said(3, 2, 0),
            spec_said(4, 61, 0),
            spec_said(2, 3, 0),
            spec_said(3, 4, 0),
        ];
        &&& !spec_work_late(rows, u64::MAX, 0)
        &&& !spec_work_late(rows, u64::MAX, 1)
        &&& !spec_work_late(rows, u64::MAX, 2)
        &&& !spec_work_late(rows, u64::MAX, 3)
        &&& !spec_work_late(rows, u64::MAX, 4)
        &&& !spec_work_late(rows, u64::MAX, 5)
    })) by (compute_only);
    assert(({
        let rows = seq![
            spec_said(1, 60, 0),
            spec_said(2, 61, 0),
            spec_said(3, 1, 0),
            spec_said(4, 2, 0),
        ];
        &&& spec_work_late(rows, u64::MAX, 2)
        &&& spec_work_late(rows, u64::MAX, 3)
    })) by (compute_only);
}

/// TI-3 and TI-8, in values: what a time in the future says, one the message
/// had arrived before, one that is not known, and a row that is not drawn.
pub proof fn lemma_ti8_what_says_nothing_in_values()
    ensures
// Until this device's clock has come to it, a time makes no other late.

        !spec_late(seq![spec_said(2, 60, 0), spec_said(3, 1, 0)], 3_599_999, 1),
        spec_late(seq![spec_said(2, 60, 0), spec_said(3, 1, 0)], 3_600_000, 1),
        // One the message had arrived five minutes before never does.
        !spec_late(seq![spec_came(2, 60, 0, 55, 0), spec_said(3, 1, 0)], u64::MAX, 1),
        !spec_late(seq![spec_came(2, 60, 0, 0, 0), spec_said(3, 1, 0)], u64::MAX, 1),
        // Less than five minutes, or arrived later: it does.
        spec_late(seq![spec_came(2, 60, 0, 56, 0), spec_said(3, 1, 0)], u64::MAX, 1),
        spec_late(seq![spec_came(2, 60, 0, 90, 0), spec_said(3, 1, 0)], u64::MAX, 1),
        // Server 4 near server 2, above it and below, at minute 58 of a clock
        // that shows minute 60: server 2 is not believed, whatever the row of
        // server 4 is.
        forall|silent: Row|
            #![trigger spec_counts(silent, 3_600_000)]
            silent == spec_event(4, 3_600_001, 0, None) || silent == spec_came(4, 58, 0, 53, 0)
                || silent == spec_untimed(4) || silent == spec_hidden(spec_said(4, 58, 0)) || silent
                == spec_ruled(0) ==> {
                let rows = seq![
                    silent,
                    spec_said(2, 60, 0),
                    silent,
                    spec_said(3, 1, 0),
                    silent,
                    spec_said(1, 2, 0),
                ];
                &&& !spec_counts(silent, 3_600_000)
                &&& !spec_late(rows, 3_600_000, 3)
                &&& !spec_late(rows, 3_600_000, 5)
            },
        // Nor is it a third server: server 2 is believed.
        spec_late(
            seq![
                spec_said(2, 60, 0),
                spec_event(4, 3_600_001, 0, None),
                spec_came(4, 58, 0, 53, 0),
                spec_untimed(4),
                spec_hidden(spec_said(4, 0, 0)),
                spec_said(3, 1, 0),
            ],
            3_600_000,
            5,
        ),
{
    hide(spec_late);
    hide(spec_dated);
    hide(spec_rule);
    hide(spec_work_late);
    hide(spec_work_dated);
    hide(spec_work_rule);
    lemma_worked();
    assert(!spec_work_late(seq![spec_said(2, 60, 0), spec_said(3, 1, 0)], 3_599_999, 1))
        by (compute_only);
    assert(spec_work_late(seq![spec_said(2, 60, 0), spec_said(3, 1, 0)], 3_600_000, 1))
        by (compute_only);
    assert(!spec_work_late(seq![spec_came(2, 60, 0, 55, 0), spec_said(3, 1, 0)], u64::MAX, 1))
        by (compute_only);
    assert(!spec_work_late(seq![spec_came(2, 60, 0, 0, 0), spec_said(3, 1, 0)], u64::MAX, 1))
        by (compute_only);
    assert(spec_work_late(seq![spec_came(2, 60, 0, 56, 0), spec_said(3, 1, 0)], u64::MAX, 1))
        by (compute_only);
    assert(spec_work_late(seq![spec_came(2, 60, 0, 90, 0), spec_said(3, 1, 0)], u64::MAX, 1))
        by (compute_only);
    // The answer is that of the same list with rows whose time is not known.
    let silence = seq![
        spec_untimed(4),
        spec_said(2, 60, 0),
        spec_untimed(4),
        spec_said(3, 1, 0),
        spec_untimed(4),
        spec_said(1, 2, 0),
    ];
    assert(!spec_work_late(
        seq![
            spec_untimed(4),
            spec_said(2, 60, 0),
            spec_untimed(4),
            spec_said(3, 1, 0),
            spec_untimed(4),
            spec_said(1, 2, 0),
        ],
        3_600_000,
        3,
    )) by (compute_only);
    assert(!spec_work_late(
        seq![
            spec_untimed(4),
            spec_said(2, 60, 0),
            spec_untimed(4),
            spec_said(3, 1, 0),
            spec_untimed(4),
            spec_said(1, 2, 0),
        ],
        3_600_000,
        5,
    )) by (compute_only);
    assert forall|silent: Row|
        #![trigger spec_counts(silent, 3_600_000)]
        silent == spec_event(4, 3_600_001, 0, None) || silent == spec_came(4, 58, 0, 53, 0)
            || silent == spec_untimed(4) || silent == spec_hidden(spec_said(4, 58, 0)) || silent
            == spec_ruled(0) implies {
        let rows = seq![
            silent,
            spec_said(2, 60, 0),
            silent,
            spec_said(3, 1, 0),
            silent,
            spec_said(1, 2, 0),
        ];
        &&& !spec_counts(silent, 3_600_000)
        &&& !spec_late(rows, 3_600_000, 3)
        &&& !spec_late(rows, 3_600_000, 5)
    } by {
        let rows = seq![
            silent,
            spec_said(2, 60, 0),
            silent,
            spec_said(3, 1, 0),
            silent,
            spec_said(1, 2, 0),
        ];
        lemma_changed_rows(rows, silence, 3_600_000);
        assert(spec_late(rows, 3_600_000, 3) == spec_late(silence, 3_600_000, 3));
        assert(spec_late(rows, 3_600_000, 5) == spec_late(silence, 3_600_000, 5));
    }
    assert(spec_work_late(
        seq![
            spec_said(2, 60, 0),
            spec_event(4, 3_600_001, 0, None),
            spec_came(4, 58, 0, 53, 0),
            spec_untimed(4),
            spec_hidden(spec_said(4, 0, 0)),
            spec_said(3, 1, 0),
        ],
        3_600_000,
        5,
    )) by (compute_only);
}

/// TI-12, in values: what is known to have come on time, minutes after noon.
pub proof fn lemma_ti12_known_on_time_in_values()
    ensures
// 11:55, 12:10 and 12:01, which arrived a second after it was sent.

        !spec_late(
            seq![
                spec_said(3, 715, 0),
                spec_said(2, 730, 0),
                spec_event(1, 43_260_000, 0, Some(Moment { at: 43_261_000, day: 0 })),
            ],
            u64::MAX,
            2,
        ),
        // The same under a message that is believed; without the time of
        // arrival it is late.
        !spec_late(seq![spec_said(2, 730, 0), spec_came(1, 721, 0, 721, 0)], u64::MAX, 1),
        spec_late(seq![spec_said(2, 730, 0), spec_said(1, 721, 0)], u64::MAX, 1),
        // On time over midnight, under a message of the next day: no date.
        ({
            let rows = seq![spec_said(2, 1_450, 1), spec_came(1, 1_438, 0, 1_441, 1)];
            &&& !spec_late(rows, u64::MAX, 1)
            &&& !spec_dated(rows, u64::MAX, 1)
        }),
{
    hide(spec_late);
    hide(spec_dated);
    hide(spec_rule);
    hide(spec_work_late);
    hide(spec_work_dated);
    hide(spec_work_rule);
    lemma_worked();
    assert(!spec_work_late(
        seq![
            spec_said(3, 715, 0),
            spec_said(2, 730, 0),
            spec_event(1, 43_260_000, 0, Some(Moment { at: 43_261_000, day: 0 })),
        ],
        u64::MAX,
        2,
    )) by (compute_only);
    assert(!spec_work_late(seq![spec_said(2, 730, 0), spec_came(1, 721, 0, 721, 0)], u64::MAX, 1))
        by (compute_only);
    assert(spec_work_late(seq![spec_said(2, 730, 0), spec_said(1, 721, 0)], u64::MAX, 1))
        by (compute_only);
    assert(({
        let rows = seq![spec_said(2, 1_450, 1), spec_came(1, 1_438, 0, 1_441, 1)];
        &&& !spec_work_late(rows, u64::MAX, 1)
        &&& !spec_work_dated(rows, u64::MAX, 1)
    })) by (compute_only);
}

/// TI-4, in values: server 1 writes at minute 1,441, a minute into day 1, and
/// server 2's message below has a time of day 0.
pub proof fn lemma_ti4_dates_in_values()
    ensures
// A day late, and six minutes late over midnight.

        spec_dated(seq![spec_said(1, 1_441, 1), spec_said(2, 5, 0)], u64::MAX, 1),
        spec_dated(seq![spec_said(1, 1_441, 1), spec_said(2, 1_435, 0)], u64::MAX, 1),
        // Two minutes before is not late, and has no date.
        ({
            let rows = seq![spec_said(1, 1_441, 1), spec_said(2, 1_439, 0)];
            &&& !spec_late(rows, u64::MAX, 1)
            &&& !spec_dated(rows, u64::MAX, 1)
        }),
        // The same, but it arrived late: with the date.
        ({
            let rows = seq![spec_said(1, 1_441, 1), spec_came(2, 1_439, 0, 1_444, 1)];
            &&& spec_late(rows, u64::MAX, 1)
            &&& spec_dated(rows, u64::MAX, 1)
        }),
        // Late on the same day: no date.
        ({
            let rows = seq![
                spec_said(1, 1_441, 1),
                spec_said(2, 1_440, 1),
                spec_said(1, 1_600, 1),
                spec_said(2, 1_442, 1),
            ];
            &&& spec_late(rows, u64::MAX, 3)
            &&& !spec_dated(rows, u64::MAX, 3)
        }),
        // A day late with nothing above it, and nothing of a later day.
        spec_dated(seq![spec_came(2, 0, 0, 2_880, 2)], u64::MAX, 0),
        spec_dated(seq![spec_said(1, 0, 0), spec_came(2, 0, 0, 2_880, 2)], u64::MAX, 1),
        // Late, and arrived on the day it was sent: no date.
        ({
            let rows = seq![spec_said(1, 0, 0), spec_came(2, 0, 0, 1_439, 0)];
            &&& spec_late(rows, u64::MAX, 1)
            &&& !spec_dated(rows, u64::MAX, 1)
        }),
        // The later day is that of a message that is not believed, and the
        // late one arrived on the day it was sent.
        ({
            let rows = seq![spec_said(1, 2_880, 2), spec_came(2, 0, 0, 10, 0), spec_said(3, 11, 0)];
            &&& spec_late(rows, u64::MAX, 1)
            &&& !spec_dated(rows, u64::MAX, 1)
            &&& !spec_late(rows, u64::MAX, 2)
        }),
        // 10:00, 09:00 of the next day, and 23:00 and 23:10 of the first by
        // two people of one server: nothing yet, and both once another server
        // wrote at 09:10 of the next day.
        ({
            let rows = seq![
                spec_said(1, 600, 0),
                spec_said(2, 1_980, 1),
                spec_said(3, 1_380, 0),
                spec_said(3, 1_390, 0),
            ];
            &&& !spec_late(rows, u64::MAX, 2)
            &&& !spec_late(rows, u64::MAX, 3)
            &&& spec_dated(rows.push(spec_said(1, 1_990, 1)), u64::MAX, 2)
            &&& spec_dated(rows.push(spec_said(1, 1_990, 1)), u64::MAX, 3)
            &&& !spec_late(rows.push(spec_said(1, 1_990, 1)), u64::MAX, 4)
        }),
{
    hide(spec_late);
    hide(spec_dated);
    hide(spec_rule);
    hide(spec_work_late);
    hide(spec_work_dated);
    hide(spec_work_rule);
    lemma_worked();
    assert(spec_work_dated(seq![spec_said(1, 1_441, 1), spec_said(2, 5, 0)], u64::MAX, 1))
        by (compute_only);
    assert(spec_work_dated(seq![spec_said(1, 1_441, 1), spec_said(2, 1_435, 0)], u64::MAX, 1))
        by (compute_only);
    assert(({
        let rows = seq![spec_said(1, 1_441, 1), spec_said(2, 1_439, 0)];
        &&& !spec_work_late(rows, u64::MAX, 1)
        &&& !spec_work_dated(rows, u64::MAX, 1)
    })) by (compute_only);
    assert(({
        let rows = seq![spec_said(1, 1_441, 1), spec_came(2, 1_439, 0, 1_444, 1)];
        &&& spec_work_late(rows, u64::MAX, 1)
        &&& spec_work_dated(rows, u64::MAX, 1)
    })) by (compute_only);
    assert(({
        let rows = seq![
            spec_said(1, 1_441, 1),
            spec_said(2, 1_440, 1),
            spec_said(1, 1_600, 1),
            spec_said(2, 1_442, 1),
        ];
        &&& spec_work_late(rows, u64::MAX, 3)
        &&& !spec_work_dated(rows, u64::MAX, 3)
    })) by (compute_only);
    assert(spec_work_dated(seq![spec_came(2, 0, 0, 2_880, 2)], u64::MAX, 0)) by (compute_only);
    assert(spec_work_dated(seq![spec_said(1, 0, 0), spec_came(2, 0, 0, 2_880, 2)], u64::MAX, 1))
        by (compute_only);
    assert(({
        let rows = seq![spec_said(1, 0, 0), spec_came(2, 0, 0, 1_439, 0)];
        &&& spec_work_late(rows, u64::MAX, 1)
        &&& !spec_work_dated(rows, u64::MAX, 1)
    })) by (compute_only);
    assert(({
        let rows = seq![spec_said(1, 2_880, 2), spec_came(2, 0, 0, 10, 0), spec_said(3, 11, 0)];
        &&& spec_work_late(rows, u64::MAX, 1)
        &&& !spec_work_dated(rows, u64::MAX, 1)
        &&& !spec_work_late(rows, u64::MAX, 2)
    })) by (compute_only);
    assert(({
        let rows = seq![
            spec_said(1, 600, 0),
            spec_said(2, 1_980, 1),
            spec_said(3, 1_380, 0),
            spec_said(3, 1_390, 0),
        ];
        &&& !spec_work_late(rows, u64::MAX, 2)
        &&& !spec_work_late(rows, u64::MAX, 3)
        &&& spec_work_dated(rows.push(spec_said(1, 1_990, 1)), u64::MAX, 2)
        &&& spec_work_dated(rows.push(spec_said(1, 1_990, 1)), u64::MAX, 3)
        &&& !spec_work_late(rows.push(spec_said(1, 1_990, 1)), u64::MAX, 4)
    })) by (compute_only);
}

/// TI-5, in values: a room of two servers on day 1 in which messages of day 0
/// arrive.
///
/// - 0: the rule of day 0, and 1 a message under it; 2: the rule of day 1,
///   and 3 a message under it.
/// - 4: the rule the list puts before a message of day 0 that came a day
///   late, 5; 6: the rule after it, and 7 a message of day 1.
/// - 8: a rule of day 0 once more, before a late message, 9, and one sent
///   three minutes before row 7 and over midnight, 10, which has no date;
///   11: the rule after them, and 12 a message of day 1.
/// - 13: a rule of day 2 that is not drawn, and 14 a late message of day 0;
///   15: a rule of day 2 with nothing but the start of the room under it, 16.
/// - 17 and 18: rules of days 2 and 3 with nothing under them but a message
///   that is not drawn, 19.
/// - 20: a rule of day 2, and 21 a message whose time is not known.
pub proof fn lemma_ti5_rules_in_values()
    ensures
        ({
            let rows = seq![
                spec_ruled(0),
                spec_said(1, 60, 0),
                spec_ruled(1),
                spec_said(2, 1_440, 1),
                spec_ruled(0),
                spec_said(1, 61, 0),
                spec_ruled(1),
                spec_said(2, 1_441, 1),
                spec_ruled(0),
                spec_said(1, 62, 0),
                spec_said(1, 1_438, 0),
                spec_ruled(1),
                spec_said(2, 1_441, 1),
                spec_hidden(spec_ruled(2)),
                spec_said(1, 63, 0),
                spec_ruled(2),
                Row { drawn: true, what: What::Other },
                spec_ruled(2),
                spec_ruled(3),
                spec_hidden(spec_said(2, 1_442, 1)),
                spec_ruled(2),
                spec_untimed(1),
            ];
            &&& spec_rule(rows, u64::MAX, 0)
            &&& !spec_dated(rows, u64::MAX, 1)
            &&& spec_rule(rows, u64::MAX, 2)
            &&& !spec_dated(rows, u64::MAX, 3)
            &&& !spec_rule(rows, u64::MAX, 4)
            &&& spec_dated(rows, u64::MAX, 5)
            &&& !spec_rule(rows, u64::MAX, 6)
            &&& !spec_dated(rows, u64::MAX, 7)
            &&& spec_rule(rows, u64::MAX, 8)
            &&& spec_dated(rows, u64::MAX, 9)
            &&& !spec_dated(rows, u64::MAX, 10)
            &&& spec_rule(rows, u64::MAX, 11)
            &&& !spec_dated(rows, u64::MAX, 12)
            &&& !spec_rule(rows, u64::MAX, 13)
            &&& spec_dated(rows, u64::MAX, 14)
            &&& !spec_rule(rows, u64::MAX, 15)
            &&& !spec_rule(rows, u64::MAX, 16)
            &&& !spec_rule(rows, u64::MAX, 17)
            &&& !spec_rule(rows, u64::MAX, 18)
            &&& !spec_rule(rows, u64::MAX, 19)
            &&& spec_rule(rows, u64::MAX, 20)
            &&& !spec_dated(rows, u64::MAX, 21)
        }),
        // A quiet room: a message of day 0 that came a day late, under a
        // message of day 0 and with nothing below it. The rule stays for the
        // other message.
        ({
            let rows = seq![spec_ruled(0), spec_said(1, 600, 0), spec_came(2, 660, 0, 2_100, 1)];
            &&& spec_rule(rows, u64::MAX, 0)
            &&& !spec_late(rows, u64::MAX, 1)
            &&& spec_dated(rows, u64::MAX, 2)
        }),
{
    hide(spec_late);
    hide(spec_dated);
    hide(spec_rule);
    hide(spec_work_late);
    hide(spec_work_dated);
    hide(spec_work_rule);
    lemma_worked();
    assert(({
        let rows = seq![
            spec_ruled(0),
            spec_said(1, 60, 0),
            spec_ruled(1),
            spec_said(2, 1_440, 1),
            spec_ruled(0),
            spec_said(1, 61, 0),
            spec_ruled(1),
            spec_said(2, 1_441, 1),
            spec_ruled(0),
            spec_said(1, 62, 0),
            spec_said(1, 1_438, 0),
            spec_ruled(1),
            spec_said(2, 1_441, 1),
            spec_hidden(spec_ruled(2)),
            spec_said(1, 63, 0),
            spec_ruled(2),
            Row { drawn: true, what: What::Other },
            spec_ruled(2),
            spec_ruled(3),
            spec_hidden(spec_said(2, 1_442, 1)),
            spec_ruled(2),
            spec_untimed(1),
        ];
        &&& spec_work_rule(rows, u64::MAX, 0)
        &&& !spec_work_dated(rows, u64::MAX, 1)
        &&& spec_work_rule(rows, u64::MAX, 2)
        &&& !spec_work_dated(rows, u64::MAX, 3)
        &&& !spec_work_rule(rows, u64::MAX, 4)
        &&& spec_work_dated(rows, u64::MAX, 5)
        &&& !spec_work_rule(rows, u64::MAX, 6)
        &&& !spec_work_dated(rows, u64::MAX, 7)
        &&& spec_work_rule(rows, u64::MAX, 8)
        &&& spec_work_dated(rows, u64::MAX, 9)
        &&& !spec_work_dated(rows, u64::MAX, 10)
        &&& spec_work_rule(rows, u64::MAX, 11)
        &&& !spec_work_dated(rows, u64::MAX, 12)
        &&& !spec_work_rule(rows, u64::MAX, 13)
        &&& spec_work_dated(rows, u64::MAX, 14)
        &&& !spec_work_rule(rows, u64::MAX, 15)
        &&& !spec_work_rule(rows, u64::MAX, 16)
        &&& !spec_work_rule(rows, u64::MAX, 17)
        &&& !spec_work_rule(rows, u64::MAX, 18)
        &&& !spec_work_rule(rows, u64::MAX, 19)
        &&& spec_work_rule(rows, u64::MAX, 20)
        &&& !spec_work_dated(rows, u64::MAX, 21)
    })) by (compute_only);
    assert(({
        let rows = seq![spec_ruled(0), spec_said(1, 600, 0), spec_came(2, 660, 0, 2_100, 1)];
        &&& spec_work_rule(rows, u64::MAX, 0)
        &&& !spec_work_late(rows, u64::MAX, 1)
        &&& spec_work_dated(rows, u64::MAX, 2)
    })) by (compute_only);
}

/// TI-7. A list in order. No message arrived five minutes or more after it was
/// sent, and none without a time of arrival was sent five minutes or more
/// before one above it whose time counts. Then nothing is late, nothing has a
/// date, and of the rules with a message under them the first is drawn, and
/// every other exactly when it names another day than the one before it.
pub proof fn lemma_ti7_a_list_in_order(rows: Seq<Row>, now: u64)
    requires
        forall|at: int|
            #![trigger rows[at]]
            0 <= at < rows.len() && rows[at].what is Message
                && rows[at].what->Message_0.sent is Some && rows[at].what->Message_0.reached is Some
                ==> rows[at].what->Message_0.reached->0.at < rows[at].what->Message_0.sent->0.at
                + 300_000,
        forall|above: int, at: int|
            #![trigger rows[above], rows[at]]
            0 <= above < at < rows.len() && spec_claims(rows[above], now) && rows[at].drawn
                && rows[at].what is Message && rows[at].what->Message_0.sent is Some
                && rows[at].what->Message_0.reached is None
                ==> rows[above].what->Message_0.sent->0.at < rows[at].what->Message_0.sent->0.at
                + 300_000,
    ensures
        forall|at: int| !#[trigger] spec_late(rows, now, at),
        forall|at: int| !#[trigger] spec_dated(rows, now, at),
        forall|at: int| #[trigger]
            spec_rule(rows, now, at) ==> exists|k: int| #[trigger] spec_in_section(rows, at, k),
        forall|at: int|
            0 <= at < rows.len() && rows[at].drawn && rows[at].what is Day && (exists|k: int|
             #[trigger]
                spec_in_section(rows, at, k)) && (forall|r: int, k: int|
                0 <= r < at && rows[r].drawn && rows[r].what is Day ==> !#[trigger] spec_in_section(
                    rows,
                    r,
                    k,
                )) ==> #[trigger] spec_rule(rows, now, at),
        forall|before: int, at: int|
            #![trigger rows[before], spec_rule(rows, now, at)]
            0 <= before < at < rows.len() && rows[before].drawn && rows[at].drawn
                && rows[before].what is Day && rows[at].what is Day && (exists|k: int| #[trigger]
                spec_in_section(rows, before, k)) && (exists|k: int| #[trigger]
                spec_in_section(rows, at, k)) && (forall|r: int, k: int|
                before < r < at && rows[r].drawn && rows[r].what is Day
                    ==> !#[trigger] spec_in_section(rows, r, k)) ==> (spec_rule(rows, now, at)
                <==> rows[before].what != rows[at].what),
{
    assert forall|at: int| !#[trigger] spec_late(rows, now, at) by {}
    assert forall|at: int|
        0 <= at < rows.len() && rows[at].drawn && rows[at].what is Day && (exists|k: int|
         #[trigger]
            spec_in_section(rows, at, k)) && (forall|r: int, k: int|
            0 <= r < at && rows[r].drawn && rows[r].what is Day ==> !#[trigger] spec_in_section(
                rows,
                r,
                k,
            )) implies #[trigger] spec_rule(rows, now, at) by {
        assert(spec_needed(rows, now, at));
        lemma_named_stays(rows, now, 0, at);
    }
    assert forall|before: int, at: int|
        #![trigger rows[before], spec_rule(rows, now, at)]
        0 <= before < at < rows.len() && rows[before].drawn && rows[at].drawn
            && rows[before].what is Day && rows[at].what is Day && (exists|k: int| #[trigger]
            spec_in_section(rows, before, k)) && (exists|k: int| #[trigger]
            spec_in_section(rows, at, k)) && (forall|r: int, k: int|
            before < r < at && rows[r].drawn && rows[r].what is Day ==> !#[trigger] spec_in_section(
                rows,
                r,
                k,
            )) implies (spec_rule(rows, now, at) <==> rows[before].what != rows[at].what) by {
        assert(spec_needed(rows, now, before));
        assert(spec_needed(rows, now, at));
        lemma_named_stays(rows, now, before + 1, at);
    }
}

/// TI-8. A message whose time does not count changes no other message: two
/// lists that differ only in rows that are, in each of the two, such a
/// message, no message or not drawn have the same late messages and the same
/// dates at every other row. So it might hold any such time, or not be there.
/// Which rules are drawn may differ, since one can stand for that message
/// alone.
pub proof fn lemma_ti8_a_time_that_does_not_count(rows: Seq<Row>, other: Seq<Row>, now: u64)
    requires
        rows.len() == other.len(),
        forall|k: int|
            #![trigger rows[k]]
            #![trigger other[k]]
            0 <= k < rows.len() ==> rows[k] == other[k] || (!spec_claims(rows[k], now)
                && !spec_claims(other[k], now)),
    ensures
        forall|at: int|
            #![trigger spec_late(rows, now, at)]
            #![trigger spec_late(other, now, at)]
            0 <= at < rows.len() && rows[at] == other[at] ==> spec_late(rows, now, at) == spec_late(
                other,
                now,
                at,
            ),
        forall|at: int|
            #![trigger spec_dated(rows, now, at)]
            #![trigger spec_dated(other, now, at)]
            0 <= at < rows.len() && rows[at] == other[at] ==> spec_dated(rows, now, at)
                == spec_dated(other, now, at),
{
    lemma_changed_rows(rows, other, now);
}

/// TI-9. One server's clock is ahead: every message of server `fast` that
/// counts was sent five minutes or more after every one of the others, two
/// other servers wrote, at rows `one` and `other`, and the list without `fast`
/// is in order as in TI-7. Then nothing is late and nothing has a date,
/// however many messages it sent and wherever they stand.
pub proof fn lemma_ti9_one_server_ahead(rows: Seq<Row>, now: u64, fast: u64, one: int, other: int)
    requires
        0 <= one < rows.len(),
        0 <= other < rows.len(),
        spec_claims(rows[one], now),
        spec_claims(rows[other], now),
        rows[one].what->Message_0.server != fast,
        rows[other].what->Message_0.server != fast,
        rows[one].what->Message_0.server != rows[other].what->Message_0.server,
        forall|i: int, j: int|
            #![trigger rows[i], rows[j]]
            0 <= i < rows.len() && 0 <= j < rows.len() && spec_claims(rows[i], now) && spec_claims(
                rows[j],
                now,
            ) && rows[i].what->Message_0.server == fast && rows[j].what->Message_0.server != fast
                ==> rows[j].what->Message_0.sent->0.at + 300_000
                <= rows[i].what->Message_0.sent->0.at,
        forall|at: int|
            #![trigger rows[at]]
            0 <= at < rows.len() && rows[at].what is Message
                && rows[at].what->Message_0.sent is Some && rows[at].what->Message_0.reached is Some
                ==> rows[at].what->Message_0.reached->0.at < rows[at].what->Message_0.sent->0.at
                + 300_000,
        forall|above: int, at: int|
            #![trigger rows[above], rows[at]]
            0 <= above < at < rows.len() && spec_claims(rows[above], now) && rows[at].drawn
                && rows[at].what is Message && rows[at].what->Message_0.sent is Some
                && rows[at].what->Message_0.reached is None && rows[above].what->Message_0.server
                != fast && rows[at].what->Message_0.server != fast
                ==> rows[above].what->Message_0.sent->0.at < rows[at].what->Message_0.sent->0.at
                + 300_000,
    ensures
        forall|at: int| !#[trigger] spec_late(rows, now, at),
        forall|at: int| !#[trigger] spec_dated(rows, now, at),
{
    assert forall|at: int| !#[trigger] spec_late(rows, now, at) by {
        if spec_late(rows, now, at) {
            let w = lemma_reason(rows, now, at);
            if spec_server(rows[w]) == fast {
                assert(spec_claims(rows[w], now));
                assert(rows[one] == rows[one] && rows[other] == rows[other] && rows[w] == rows[w]);
                let k = lemma_agreeing(rows, now, w);
                assert(spec_claims(rows[k], now));
            } else if spec_server(rows[at]) == fast {
                assert(spec_claims(rows[at], now));
            }
        }
    }
}

/// TI-10. What a row holds that is not drawn changes nothing: two lists that
/// differ only in rows neither draws have the same answer, at every row.
pub proof fn lemma_ti10_an_undrawn_row_may_hold_anything(rows: Seq<Row>, other: Seq<Row>, now: u64)
    requires
        rows.len() == other.len(),
        forall|k: int|
            #![trigger rows[k]]
            #![trigger other[k]]
            0 <= k < rows.len() ==> rows[k] == other[k] || (!rows[k].drawn && !other[k].drawn),
    ensures
        forall|at: int|
            #![trigger spec_late(rows, now, at)]
            #![trigger spec_late(other, now, at)]
            spec_late(rows, now, at) == spec_late(other, now, at),
        forall|at: int|
            #![trigger spec_dated(rows, now, at)]
            #![trigger spec_dated(other, now, at)]
            spec_dated(rows, now, at) == spec_dated(other, now, at),
        forall|at: int|
            #![trigger spec_rule(rows, now, at)]
            #![trigger spec_rule(other, now, at)]
            spec_rule(rows, now, at) == spec_rule(other, now, at),
{
    lemma_changed_rows(rows, other, now);
    assert forall|at: int|
        #![trigger spec_late(rows, now, at)]
        #![trigger spec_late(other, now, at)]
        spec_late(rows, now, at) == spec_late(other, now, at) by {
        assert(0 <= at < rows.len() ==> rows[at] == rows[at]);
    }
    assert forall|at: int|
        #![trigger spec_dated(rows, now, at)]
        #![trigger spec_dated(other, now, at)]
        spec_dated(rows, now, at) == spec_dated(other, now, at) by {
        assert(spec_late(rows, now, at) == spec_late(other, now, at));
    }
    assert forall|at: int, k: int|
        #![trigger spec_in_section(rows, at, k)]
        #![trigger spec_in_section(other, at, k)]
        spec_in_section(rows, at, k) == spec_in_section(other, at, k) by {}
    assert forall|at: int|
        #![trigger spec_needed(rows, now, at)]
        #![trigger spec_needed(other, now, at)]
        spec_needed(rows, now, at) == spec_needed(other, now, at) by {}
    assert forall|at: int|
        #![trigger spec_rule(rows, now, at)]
        #![trigger spec_rule(other, now, at)]
        spec_rule(rows, now, at) == spec_rule(other, now, at) by {
        if 0 <= at < rows.len() {
            lemma_named_alike(rows, other, now, at);
        }
    }
}

/// TI-10. Without a row that is not drawn, every other row has the answer it
/// had: those above it at their places, those below it one place higher. Read
/// from the shorter list to the longer, it says the same of a row that is put
/// in.
pub proof fn lemma_ti10_an_undrawn_row_may_go(rows: Seq<Row>, now: u64, gone: int)
    requires
        0 <= gone < rows.len(),
        !rows[gone].drawn,
    ensures
        forall|at: int|
            0 <= at < gone ==> #[trigger] spec_late(rows.remove(gone), now, at) == spec_late(
                rows,
                now,
                at,
            ),
        forall|at: int|
            0 <= at < gone ==> #[trigger] spec_dated(rows.remove(gone), now, at) == spec_dated(
                rows,
                now,
                at,
            ),
        forall|at: int|
            0 <= at < gone ==> #[trigger] spec_rule(rows.remove(gone), now, at) == spec_rule(
                rows,
                now,
                at,
            ),
        forall|at: int|
            gone <= at < rows.len() - 1 ==> #[trigger] spec_late(rows.remove(gone), now, at)
                == spec_late(rows, now, at + 1),
        forall|at: int|
            gone <= at < rows.len() - 1 ==> #[trigger] spec_dated(rows.remove(gone), now, at)
                == spec_dated(rows, now, at + 1),
        forall|at: int|
            gone <= at < rows.len() - 1 ==> #[trigger] spec_rule(rows.remove(gone), now, at)
                == spec_rule(rows, now, at + 1),
{
    let short = rows.remove(gone);
    lemma_dated_without(rows, now, gone);
    assert forall|at: int| 0 <= at < short.len() implies #[trigger] spec_needed(short, now, at)
        == spec_needed(rows, now, spec_with(gone, at)) by {
        lemma_needed_without(rows, now, gone, at);
    }
    assert forall|at: int| 0 <= at < short.len() implies #[trigger] spec_rule(short, now, at)
        == spec_rule(rows, now, spec_with(gone, at)) by {
        lemma_named_without(rows, now, gone, at);
    }
}

/// TI-13. In a list with three servers in it, at rows `i`, `j` and `k`, a mark
/// and a date stay when rows join the list above it and below it, whatever
/// they are.
pub proof fn lemma_ti13_a_mark_stays_when_rows_join(
    above: Seq<Row>,
    rows: Seq<Row>,
    below: Seq<Row>,
    now: u64,
    i: int,
    j: int,
    k: int,
)
    requires
        0 <= i < rows.len() && spec_claims(rows[i], now),
        0 <= j < rows.len() && spec_claims(rows[j], now),
        0 <= k < rows.len() && spec_claims(rows[k], now),
        rows[i].what->Message_0.server != rows[j].what->Message_0.server,
        rows[j].what->Message_0.server != rows[k].what->Message_0.server,
        rows[k].what->Message_0.server != rows[i].what->Message_0.server,
    ensures
        forall|at: int| #[trigger]
            spec_late(rows, now, at) ==> spec_late(above + rows + below, now, above.len() + at),
        forall|at: int| #[trigger]
            spec_dated(rows, now, at) ==> spec_dated(above + rows + below, now, above.len() + at),
{
    let all = above + rows + below;
    let to = |i: int| above.len() + i;
    let from = |i: int| i - above.len();
    lemma_three_carried(rows, all, now, to);
    assert forall|at: int| spec_late(rows, now, at) implies #[trigger] spec_late(
        all,
        now,
        above.len() + at,
    ) && (spec_dated(rows, now, at) ==> spec_dated(all, now, above.len() + at)) by {
        lemma_late_carried(rows, all, now, to, from, at, to(at));
    }
}

/// TI-13. In such a list a mark and a date stay as this device's clock goes on
/// from `now` to `later`, though times may begin to count.
pub proof fn lemma_ti13_a_mark_stays_as_time_passes(
    rows: Seq<Row>,
    now: u64,
    later: u64,
    i: int,
    j: int,
    k: int,
)
    requires
        now <= later,
        0 <= i < rows.len() && spec_claims(rows[i], now),
        0 <= j < rows.len() && spec_claims(rows[j], now),
        0 <= k < rows.len() && spec_claims(rows[k], now),
        rows[i].what->Message_0.server != rows[j].what->Message_0.server,
        rows[j].what->Message_0.server != rows[k].what->Message_0.server,
        rows[k].what->Message_0.server != rows[i].what->Message_0.server,
    ensures
        forall|at: int| #[trigger] spec_late(rows, now, at) ==> spec_late(rows, later, at),
        forall|at: int| #[trigger] spec_dated(rows, now, at) ==> spec_dated(rows, later, at),
{
    assert forall|w: int| #[trigger] spec_believed(rows, now, w) implies spec_believed(
        rows,
        later,
        w,
    ) by {
        lemma_believed_later(rows, now, later, w);
    }
}

/// Whether `times` holds the answer of the rule for every row.
spec fn spec_answered(rows: Seq<Row>, now: u64, times: Seq<RowTime>) -> bool {
    &&& times.len() == rows.len()
    &&& forall|at: int|
        0 <= at < rows.len() ==> (#[trigger] times[at]) == (RowTime {
            late: spec_late(rows, now, at),
            dated: spec_dated(rows, now, at),
            rule: spec_rule(rows, now, at),
        })
}

/// TI-3, TI-4. An answer of the rule heeds a message that is believed.
proof fn lemma_believed_is_heeded(rows: Seq<Row>, now: u64, times: Seq<RowTime>, by: int)
    requires
        spec_answered(rows, now, times),
        spec_believed(rows, now, by),
    ensures
        spec_heeded(rows, times, by),
{
}

/// TI-1, TI-2, TI-4, TI-12. What [`row_times`] says of one row of the answer by
/// itself, of any answer of the rule.
proof fn lemma_answer_of_a_row(rows: Seq<Row>, now: u64, times: Seq<RowTime>)
    requires
        spec_answered(rows, now, times),
    ensures
        forall|at: int|
            0 <= at < rows.len() && ((#[trigger] times[at]).late || times[at].dated) ==> {
                &&& times[at].late
                &&& rows[at].drawn
                &&& rows[at].what is Message
                &&& rows[at].what->Message_0.sent is Some
            },
        forall|at: int|
            0 <= at < rows.len() && (#[trigger] times[at]).rule ==> rows[at].drawn
                && rows[at].what is Day,
        forall|at: int|
            #![trigger times[at]]
            0 <= at < rows.len() && rows[at].drawn && rows[at].what is Message && (
            rows[at].what->Message_0.sent is Some) && (rows[at].what->Message_0.reached is Some)
                && rows[at].what->Message_0.reached->0.at - rows[at].what->Message_0.sent->0.at
                >= 300_000 ==> {
                &&& times[at].late
                &&& rows[at].what->Message_0.sent->0.day < rows[at].what->Message_0.reached->0.day
                    ==> times[at].dated
            },
        forall|at: int|
            #![trigger times[at]]
            0 <= at < rows.len() && rows[at].what is Message && (
            rows[at].what->Message_0.sent is Some) && (rows[at].what->Message_0.reached is Some)
                && rows[at].what->Message_0.reached->0.at - rows[at].what->Message_0.sent->0.at
                < 300_000 ==> !times[at].late && !times[at].dated,
{
}

/// TI-2 to TI-4. What [`row_times`] says of the answer about why a message is
/// late or has a date, of any answer of the rule.
proof fn lemma_answer_of_late(rows: Seq<Row>, now: u64, times: Seq<RowTime>)
    requires
        spec_answered(rows, now, times),
    ensures
        forall|at: int|
            0 <= at < rows.len() && (#[trigger] times[at]).late && (
            rows[at].what->Message_0.reached is None) ==> exists|w: int|
                #![trigger rows[w]]
                {
                    &&& 0 <= w < at
                    &&& spec_claims(rows[w], now)
                    &&& rows[w].what->Message_0.sent->0.at - rows[at].what->Message_0.sent->0.at
                        >= 300_000
                },
        forall|at: int, i: int, j: int, l: int|
            #![trigger times[at], spec_claims(rows[i], now), spec_claims(rows[j], now), spec_claims(rows[l], now)]
            {
                &&& 0 <= at < rows.len() && times[at].late
                &&& rows[at].what->Message_0.reached is None
                &&& 0 <= i < rows.len() && spec_claims(rows[i], now)
                &&& 0 <= j < rows.len() && spec_claims(rows[j], now)
                &&& 0 <= l < rows.len() && spec_claims(rows[l], now)
                &&& rows[i].what->Message_0.server != rows[j].what->Message_0.server
                &&& rows[j].what->Message_0.server != rows[l].what->Message_0.server
                &&& rows[l].what->Message_0.server != rows[i].what->Message_0.server
            } ==> exists|w: int, k: int|
                #![trigger rows[w], rows[k]]
                {
                    &&& 0 <= w < at
                    &&& 0 <= k < rows.len()
                    &&& spec_claims(rows[w], now)
                    &&& spec_claims(rows[k], now)
                    &&& rows[w].what->Message_0.server != rows[k].what->Message_0.server
                    &&& rows[w].what->Message_0.sent->0.at - rows[at].what->Message_0.sent->0.at
                        >= 300_000
                    &&& rows[w].what->Message_0.sent->0.at - rows[k].what->Message_0.sent->0.at
                        < 300_000
                },
        forall|at: int|
            0 <= at < rows.len() && (#[trigger] times[at]).dated && !(
            rows[at].what->Message_0.reached is Some && rows[at].what->Message_0.sent->0.day
                < rows[at].what->Message_0.reached->0.day) ==> exists|w: int|
                #![trigger rows[w]]
                {
                    &&& 0 <= w < at
                    &&& spec_claims(rows[w], now)
                    &&& rows[at].what->Message_0.sent->0.day < rows[w].what->Message_0.sent->0.day
                },
{
    assert forall|at: int, i: int, j: int, l: int|
        #![trigger times[at], spec_claims(rows[i], now), spec_claims(rows[j], now), spec_claims(rows[l], now)]
        {
            &&& 0 <= at < rows.len() && times[at].late
            &&& rows[at].what->Message_0.reached is None
            &&& 0 <= i < rows.len() && spec_claims(rows[i], now)
            &&& 0 <= j < rows.len() && spec_claims(rows[j], now)
            &&& 0 <= l < rows.len() && spec_claims(rows[l], now)
            &&& rows[i].what->Message_0.server != rows[j].what->Message_0.server
            &&& rows[j].what->Message_0.server != rows[l].what->Message_0.server
            &&& rows[l].what->Message_0.server != rows[i].what->Message_0.server
        } implies exists|w: int, k: int|
        #![trigger rows[w], rows[k]]
        {
            &&& 0 <= w < at
            &&& 0 <= k < rows.len()
            &&& spec_claims(rows[w], now)
            &&& spec_claims(rows[k], now)
            &&& rows[w].what->Message_0.server != rows[k].what->Message_0.server
            &&& rows[w].what->Message_0.sent->0.at - rows[at].what->Message_0.sent->0.at >= 300_000
            &&& rows[w].what->Message_0.sent->0.at - rows[k].what->Message_0.sent->0.at < 300_000
        } by {
        assert(spec_late(rows, now, at));
        let w = choose|w: int|
            0 <= w < at && #[trigger] spec_believed(rows, now, w) && spec_well_before(
                rows[at],
                rows[w],
            );
        let k = lemma_agreeing(rows, now, w);
    }
}

/// TI-3, TI-4. What [`row_times`] says of the answer about who is believed, of
/// any answer of the rule.
proof fn lemma_answer_of_believed(rows: Seq<Row>, now: u64, times: Seq<RowTime>)
    requires
        spec_answered(rows, now, times),
    ensures
        forall|by: int|
            #![trigger spec_heeded(rows, times, by)]
            0 <= by < rows.len() && spec_claims(rows[by], now) && (forall|i: int, j: int|
                #![trigger rows[i], rows[j]]
                0 <= i < rows.len() && 0 <= j < rows.len() && spec_claims(rows[i], now)
                    && spec_claims(rows[j], now) && rows[i].what->Message_0.server
                    != rows[by].what->Message_0.server && rows[j].what->Message_0.server
                    != rows[by].what->Message_0.server ==> rows[i].what->Message_0.server
                    == rows[j].what->Message_0.server) ==> spec_heeded(rows, times, by),
        forall|k: int, w: int|
            #![trigger spec_claims(rows[k], now), spec_claims(rows[w], now)]
            0 <= k < w < rows.len() && spec_claims(rows[k], now) && spec_claims(rows[w], now)
                && rows[k].what->Message_0.server != rows[w].what->Message_0.server && -300_000
                < rows[k].what->Message_0.sent->0.at - rows[w].what->Message_0.sent->0.at < 300_000
                && (forall|j: int|
                k < j < w && spec_claims(#[trigger] rows[j], now) ==> rows[j].what->Message_0.server
                    == rows[k].what->Message_0.server) ==> {
                &&& spec_heeded(rows, times, k)
                &&& spec_heeded(rows, times, w)
            },
{
    assert forall|by: int|
        #![trigger spec_heeded(rows, times, by)]
        0 <= by < rows.len() && spec_claims(rows[by], now) && (forall|i: int, j: int|
            #![trigger rows[i], rows[j]]
            0 <= i < rows.len() && 0 <= j < rows.len() && spec_claims(rows[i], now) && spec_claims(
                rows[j],
                now,
            ) && rows[i].what->Message_0.server != rows[by].what->Message_0.server
                && rows[j].what->Message_0.server != rows[by].what->Message_0.server
                ==> rows[i].what->Message_0.server
                == rows[j].what->Message_0.server) implies spec_heeded(rows, times, by) by {
        assert(spec_believed(rows, now, by));
    }
    assert forall|k: int, w: int|
        #![trigger spec_claims(rows[k], now), spec_claims(rows[w], now)]
        0 <= k < w < rows.len() && spec_claims(rows[k], now) && spec_claims(rows[w], now)
            && rows[k].what->Message_0.server != rows[w].what->Message_0.server && -300_000
            < rows[k].what->Message_0.sent->0.at - rows[w].what->Message_0.sent->0.at < 300_000 && (
        forall|j: int|
            k < j < w && spec_claims(#[trigger] rows[j], now) ==> rows[j].what->Message_0.server
                == rows[k].what->Message_0.server) implies spec_heeded(rows, times, k)
        && spec_heeded(rows, times, w) by {
        assert(spec_of_first_two(rows, now, k, w));
        lemma_believed_by_one_above(rows, now, w, k);
        lemma_believed_is_heeded(rows, now, times, k);
    }
}

/// TI-3. Who agrees with a message that is believed, in a list of three
/// servers.
proof fn lemma_agreeing(rows: Seq<Row>, now: u64, at: int) -> (k: int)
    requires
        spec_three_servers(rows, now),
        spec_believed(rows, now, at),
    ensures
        0 <= k < rows.len(),
        spec_counts(rows[k], now),
        spec_server(rows[k]) != spec_server(rows[at]),
        !spec_well_before(rows[k], rows[at]),
{
    lemma_believed(rows, now, at);
    if spec_agreed_below(rows, now, at) {
        choose|k: int| #[trigger]
            spec_of_first_two(rows, now, at, k) && !spec_well_before(rows[k], rows[at])
    } else {
        choose|k: int|
            0 <= k < at && #[trigger] spec_believed(rows, now, k) && spec_server(rows[k])
                != spec_server(rows[at]) && !spec_well_before(rows[k], rows[at])
    }
}

/// TI-5. In an answer of the rule, the day named above a row is that of the
/// rule it is read under.
proof fn lemma_named_is_read(rows: Seq<Row>, now: u64, times: Seq<RowTime>, at: int)
    requires
        spec_answered(rows, now, times),
        0 <= at < rows.len(),
    ensures
        match spec_day_named_above(rows, now, at) {
            Some(day) => exists|rule: int| #[trigger]
                spec_read_under(rows, times, rule, at) && rows[rule].what == What::Day(day),
            None => forall|k: int| 0 <= k < at ==> !(#[trigger] times[k]).rule,
        },
        forall|rule: int| #[trigger]
            spec_read_under(rows, times, rule, at) ==> spec_day_named_above(rows, now, at) == Some(
                rows[rule].what->Day_0,
            ),
    decreases at,
{
    if at > 0 {
        lemma_named_is_read(rows, now, times, at - 1);
        if times[at - 1].rule {
            assert(spec_read_under(rows, times, at - 1, at));
        } else if let Some(day) = spec_day_named_above(rows, now, at - 1) {
            let rule = choose|rule: int| #[trigger]
                spec_read_under(rows, times, rule, at - 1) && rows[rule].what == What::Day(day);
            assert(spec_read_under(rows, times, rule, at));
        }
    }
}

/// TI-5. Between two rows without a needed rule from the one to the other, the
/// day named above stays.
proof fn lemma_named_stays(rows: Seq<Row>, now: u64, from: int, at: int)
    requires
        0 <= from <= at <= rows.len(),
        forall|k: int| from <= k < at ==> !#[trigger] spec_needed(rows, now, k),
    ensures
        spec_day_named_above(rows, now, at) == spec_day_named_above(rows, now, from),
    decreases at - from,
{
    if from < at {
        lemma_named_stays(rows, now, from, at - 1);
    }
}

/// TI-5, TI-6. What [`row_times`] says of the answer about the rules between
/// days, of any answer of the rule.
proof fn lemma_answer_of_rules(rows: Seq<Row>, now: u64, times: Seq<RowTime>)
    requires
        spec_answered(rows, now, times),
    ensures
        forall|at: int|
            0 <= at < rows.len() && rows[at].drawn && rows[at].what is Day && !(
            #[trigger] times[at]).rule ==> {
                ||| exists|above: int| #[trigger]
                    spec_read_under(rows, times, above, at) && rows[above].what == rows[at].what
                ||| forall|k: int| #[trigger] spec_in_section(rows, at, k) ==> times[k].dated
            },
        forall|at: int|
            0 <= at < rows.len() && (#[trigger] times[at]).rule ==> {
                &&& forall|above: int| #[trigger]
                    spec_read_under(rows, times, above, at) ==> rows[above].what != rows[at].what
                &&& exists|k: int| #[trigger] spec_in_section(rows, at, k) && !times[k].dated
            },
        forall|named: int, at: int|
            #![trigger rows[named], times[at]]
            0 <= named < at < rows.len() && rows[at].drawn && rows[at].what is Message
                && !times[at].dated && rows[named].drawn && rows[named].what is Day && (forall|
                k: int,
            |
                named < k < at && (#[trigger] rows[k]).drawn ==> !(rows[k].what is Day)) ==> exists|
                rule: int,
            | #[trigger]
                spec_read_under(rows, times, rule, at) && rows[rule].what == rows[named].what,
{
    assert forall|at: int|
        0 <= at < rows.len() && rows[at].drawn && rows[at].what is Day && !(
        #[trigger] times[at]).rule implies {
        ||| exists|above: int| #[trigger]
            spec_read_under(rows, times, above, at) && rows[above].what == rows[at].what
        ||| forall|k: int| #[trigger] spec_in_section(rows, at, k) ==> times[k].dated
    } by {
        lemma_named_is_read(rows, now, times, at);
    }
    assert forall|at: int| 0 <= at < rows.len() && (#[trigger] times[at]).rule implies {
        &&& forall|above: int| #[trigger]
            spec_read_under(rows, times, above, at) ==> rows[above].what != rows[at].what
        &&& exists|k: int| #[trigger] spec_in_section(rows, at, k) && !times[k].dated
    } by {
        lemma_named_is_read(rows, now, times, at);
    }
    assert forall|named: int, at: int|
        #![trigger rows[named], times[at]]
        0 <= named < at < rows.len() && rows[at].drawn && rows[at].what is Message
            && !times[at].dated && rows[named].drawn && rows[named].what is Day && (forall|k: int|
            named < k < at && (#[trigger] rows[k]).drawn ==> !(rows[k].what is Day)) implies exists|
        rule: int,
    | #[trigger]
        spec_read_under(rows, times, rule, at) && rows[rule].what == rows[named].what by {
        assert(spec_in_section(rows, named, at));
        lemma_named_stays(rows, now, named + 1, at);
        lemma_named_is_read(rows, now, times, at);
    }
}

/// TI-2. Why a message is late that did not arrive late: the believed message
/// above it.
proof fn lemma_reason(rows: Seq<Row>, now: u64, at: int) -> (w: int)
    ensures
        spec_late(rows, now, at) && !(spec_reached(rows[at]) is Some) ==> {
            &&& 0 <= w < at
            &&& spec_believed(rows, now, w)
            &&& spec_claims(rows[w], now)
            &&& spec_well_before(rows[at], rows[w])
        },
{
    choose|w: int|
        0 <= w < at && #[trigger] spec_believed(rows, now, w) && spec_well_before(rows[at], rows[w])
}

/// TI-8, TI-10, TI-13. Whether every message of `rows` whose time counts
/// stands in `other` too, row `i` at `to(i)`, in the same order, and no other
/// whose time counts stands between them: one there, at `m`, is row `from(m)`.
spec fn spec_carried(
    rows: Seq<Row>,
    other: Seq<Row>,
    now: u64,
    to: spec_fn(int) -> int,
    from: spec_fn(int) -> int,
) -> bool {
    &&& forall|i: int|
        #![trigger to(i)]
        0 <= i < rows.len() && spec_counts(rows[i], now) ==> 0 <= to(i) < other.len() && other[to(
            i,
        )] == rows[i]
    &&& forall|i: int, j: int|
        #![trigger to(i), to(j)]
        0 <= i < j < rows.len() && spec_counts(rows[i], now) && spec_counts(rows[j], now) ==> to(i)
            < to(j)
    &&& forall|i: int, j: int, m: int|
        #![trigger to(i), to(j), other[m]]
        0 <= i < j < rows.len() && spec_counts(rows[i], now) && spec_counts(rows[j], now) && to(i)
            < m < to(j) && spec_counts(other[m], now) ==> i < from(m) < j && rows[from(m)]
            == other[m]
}

/// TI-3. Three servers in a list are three in one that holds its messages.
proof fn lemma_three_carried(rows: Seq<Row>, other: Seq<Row>, now: u64, to: spec_fn(int) -> int)
    requires
        forall|i: int|
            #![trigger to(i)]
            0 <= i < rows.len() && spec_counts(rows[i], now) ==> 0 <= to(i) < other.len()
                && other[to(i)] == rows[i],
    ensures
        spec_three_servers(rows, now) ==> spec_three_servers(other, now),
{
    if spec_three_servers(rows, now) {
        let (i, j, k) = choose|i: int, j: int, k: int|
            #![trigger rows[i], rows[j], rows[k]]
            {
                &&& 0 <= i < rows.len() && spec_counts(rows[i], now)
                &&& 0 <= j < rows.len() && spec_counts(rows[j], now)
                &&& 0 <= k < rows.len() && spec_counts(rows[k], now)
                &&& spec_server(rows[i]) != spec_server(rows[j])
                &&& spec_server(rows[i]) != spec_server(rows[k])
                &&& spec_server(rows[j]) != spec_server(rows[k])
            };
        assert(other[to(i)] == rows[i] && other[to(j)] == rows[j] && other[to(k)] == rows[k]);
    }
}

/// TI-3. A believed message is believed where the messages are carried to.
proof fn lemma_believed_carried(
    rows: Seq<Row>,
    other: Seq<Row>,
    now: u64,
    to: spec_fn(int) -> int,
    from: spec_fn(int) -> int,
    at: int,
)
    requires
        spec_carried(rows, other, now, to, from),
        spec_three_servers(rows, now) == spec_three_servers(other, now),
        spec_believed(rows, now, at),
    ensures
        spec_believed(other, now, to(at)),
    decreases at,
{
    lemma_believed(rows, now, at);
    lemma_believed(other, now, to(at));
    if spec_three_servers(rows, now) {
        if spec_agreed_below(rows, now, at) {
            let k = choose|k: int| #[trigger]
                spec_of_first_two(rows, now, at, k) && !spec_well_before(rows[k], rows[at]);
            assert(spec_of_first_two(other, now, to(at), to(k)));
        } else {
            let k = choose|k: int|
                0 <= k < at && #[trigger] spec_believed(rows, now, k) && spec_server(rows[k])
                    != spec_server(rows[at]) && !spec_well_before(rows[k], rows[at]);
            lemma_believed_carried(rows, other, now, to, from, k);
            assert(to(k) < to(at));
        }
    }
}

/// TI-2, TI-4. A late message is late where the messages are carried to, and
/// has its date there if it had it.
proof fn lemma_late_carried(
    rows: Seq<Row>,
    other: Seq<Row>,
    now: u64,
    to: spec_fn(int) -> int,
    from: spec_fn(int) -> int,
    at: int,
    place: int,
)
    requires
        spec_carried(rows, other, now, to, from),
        spec_three_servers(rows, now) == spec_three_servers(other, now),
        0 <= at < rows.len(),
        0 <= place < other.len(),
        rows[at] == other[place],
        forall|i: int| 0 <= i < at && spec_counts(rows[i], now) ==> #[trigger] to(i) < place,
    ensures
        spec_late(rows, now, at) ==> spec_late(other, now, place),
        spec_dated(rows, now, at) ==> spec_dated(other, now, place),
{
    assert forall|w: int| 0 <= w < at && #[trigger] spec_believed(rows, now, w) implies {
        &&& 0 <= to(w) < place
        &&& other[to(w)] == rows[w]
        &&& spec_believed(other, now, to(w))
    } by {
        lemma_believed_carried(rows, other, now, to, from, w);
    }
}

/// TI-8, TI-10. Where two lists differ only in rows whose time does not count,
/// every other row is late and dated in both or in neither.
proof fn lemma_changed_rows(rows: Seq<Row>, other: Seq<Row>, now: u64)
    requires
        rows.len() == other.len(),
        forall|k: int|
            #![trigger rows[k]]
            #![trigger other[k]]
            0 <= k < rows.len() ==> rows[k] == other[k] || (!spec_counts(rows[k], now)
                && !spec_counts(other[k], now)),
    ensures
        forall|at: int|
            #![trigger spec_late(rows, now, at)]
            #![trigger spec_late(other, now, at)]
            0 <= at < rows.len() && rows[at] == other[at] ==> spec_late(rows, now, at) == spec_late(
                other,
                now,
                at,
            ),
        forall|at: int|
            #![trigger spec_dated(rows, now, at)]
            #![trigger spec_dated(other, now, at)]
            0 <= at < rows.len() && rows[at] == other[at] ==> spec_dated(rows, now, at)
                == spec_dated(other, now, at),
{
    let same = |i: int| i;
    assert forall|at: int|
        0 <= at < rows.len() && rows[at] == other[at] implies #[trigger] spec_late(rows, now, at)
        == spec_late(other, now, at) && spec_dated(rows, now, at) == spec_dated(other, now, at) by {
        lemma_late_carried(rows, other, now, same, same, at, at);
        lemma_late_carried(other, rows, now, same, same, at, at);
    }
}

/// TI-10. Where the same rules are needed, the same day is named above a row.
proof fn lemma_named_alike(rows: Seq<Row>, other: Seq<Row>, now: u64, at: int)
    requires
        0 <= at <= rows.len() == other.len(),
        forall|k: int|
            0 <= k < at ==> #[trigger] spec_needed(rows, now, k) == spec_needed(other, now, k) && (
            spec_needed(rows, now, k) ==> rows[k] == other[k]),
    ensures
        spec_day_named_above(rows, now, at) == spec_day_named_above(other, now, at),
    decreases at,
{
    if at > 0 {
        lemma_named_alike(rows, other, now, at - 1);
    }
}

/// TI-10. The place in a list of what stands at `at` without row `gone`.
spec fn spec_with(gone: int, at: int) -> int {
    if at < gone {
        at
    } else {
        at + 1
    }
}

/// TI-10. Without a row that is not drawn, the others are late and dated as
/// they were.
proof fn lemma_dated_without(rows: Seq<Row>, now: u64, gone: int)
    requires
        0 <= gone < rows.len(),
        !rows[gone].drawn,
    ensures
        forall|at: int|
            0 <= at < rows.len() - 1 ==> #[trigger] spec_late(rows.remove(gone), now, at)
                == spec_late(rows, now, spec_with(gone, at)),
        forall|at: int|
            0 <= at < rows.len() - 1 ==> #[trigger] spec_dated(rows.remove(gone), now, at)
                == spec_dated(rows, now, spec_with(gone, at)),
{
    let short = rows.remove(gone);
    let there = |i: int| spec_with(gone, i);
    let back = |i: int|
        if i < gone {
            i
        } else {
            i - 1
        };
    lemma_three_carried(short, rows, now, there);
    lemma_three_carried(rows, short, now, back);
    assert forall|at: int| 0 <= at < rows.len() - 1 implies #[trigger] spec_late(short, now, at)
        == spec_late(rows, now, spec_with(gone, at)) && spec_dated(short, now, at) == spec_dated(
        rows,
        now,
        spec_with(gone, at),
    ) by {
        lemma_late_carried(short, rows, now, there, back, at, spec_with(gone, at));
        lemma_late_carried(rows, short, now, back, there, spec_with(gone, at), at);
    }
}

/// TI-10. Without a row that is not drawn, somebody needs the rules they
/// needed.
proof fn lemma_needed_without(rows: Seq<Row>, now: u64, gone: int, at: int)
    requires
        0 <= gone < rows.len(),
        !rows[gone].drawn,
        0 <= at < rows.len() - 1,
        forall|k: int|
            0 <= k < rows.len() - 1 ==> #[trigger] spec_dated(rows.remove(gone), now, k)
                == spec_dated(rows, now, spec_with(gone, k)),
    ensures
        spec_needed(rows.remove(gone), now, at) == spec_needed(rows, now, spec_with(gone, at)),
{
    let short = rows.remove(gone);
    let place = spec_with(gone, at);
    if spec_needed(short, now, at) {
        let k = choose|k: int| #[trigger]
            spec_in_section(short, at, k) && !spec_dated(short, now, k);
        assert forall|j: int| place < j < spec_with(gone, k) implies !spec_day_rule(
            #[trigger] rows[j],
        ) by {
            assert(j != gone ==> rows[j] == short[if j < gone {
                j
            } else {
                j - 1
            }]);
        }
        assert(spec_in_section(rows, place, spec_with(gone, k)));
    }
    if spec_needed(rows, now, place) {
        let k = choose|k: int| #[trigger]
            spec_in_section(rows, place, k) && !spec_dated(rows, now, k);
        let l = if k < gone {
            k
        } else {
            k - 1
        };
        assert(k == spec_with(gone, l));
        assert forall|j: int| at < j < l implies !spec_day_rule(#[trigger] short[j]) by {}
        assert(spec_in_section(short, at, l));
    }
}

/// TI-10. The day named above a row is named above it without a row that is
/// not drawn.
proof fn lemma_named_without(rows: Seq<Row>, now: u64, gone: int, at: int)
    requires
        0 <= gone < rows.len(),
        !rows[gone].drawn,
        0 <= at < rows.len(),
        forall|k: int|
            0 <= k < rows.len() - 1 ==> #[trigger] spec_needed(rows.remove(gone), now, k)
                == spec_needed(rows, now, spec_with(gone, k)),
    ensures
        spec_day_named_above(rows.remove(gone), now, at) == spec_day_named_above(
            rows,
            now,
            spec_with(gone, at),
        ),
    decreases at,
{
    if at == gone {
        assert(!spec_needed(rows, now, gone));
        assert(spec_day_named_above(rows, now, gone + 1) == spec_day_named_above(rows, now, gone));
    }
    if at > 0 {
        lemma_named_without(rows, now, gone, at - 1);
    }
}

/// The first row from row `from` on whose time counts and whose server is
/// neither `one` nor `two`, and the number of rows where there is none.
spec fn spec_seek(rows: Seq<Row>, now: u64, from: int, one: Option<u64>, two: Option<u64>) -> int
    decreases rows.len() - from,
{
    if from >= rows.len() {
        rows.len() as int
    } else if spec_other(rows[from], now, one, two) {
        from
    } else {
        spec_seek(rows, now, from + 1, one, two)
    }
}

/// [`spec_seek`] finds the first of them.
proof fn lemma_seek(rows: Seq<Row>, now: u64, from: int, one: Option<u64>, two: Option<u64>)
    requires
        0 <= from <= rows.len(),
    ensures
        spec_first_but(rows, now, from, one, two, spec_seek(rows, now, from, one, two)),
    decreases rows.len() - from,
{
    if from < rows.len() && !spec_other(rows[from], now, one, two) {
        lemma_seek(rows, now, from + 1, one, two);
    }
}

/// TI-13. In a list of three servers, a believed message is believed as the
/// clock goes on: where another time begins to count, it is later than the
/// message, so its server agrees with it.
proof fn lemma_believed_later(rows: Seq<Row>, now: u64, later: u64, at: int)
    requires
        now <= later,
        spec_three_servers(rows, now),
        spec_believed(rows, now, at),
    ensures
        spec_believed(rows, later, at),
    decreases at,
{
    lemma_believed(rows, now, at);
    lemma_believed(rows, later, at);
    if spec_agreed_below(rows, now, at) {
        let k = choose|k: int| #[trigger]
            spec_of_first_two(rows, now, at, k) && !spec_well_before(rows[k], rows[at]);
        let own = spec_server_at(rows, at);
        let one = spec_seek(rows, later, at + 1, own, None);
        lemma_seek(rows, later, at + 1, own, None);
        let two = spec_seek(rows, later, at + 1, own, spec_server_at(rows, one));
        lemma_seek(rows, later, at + 1, own, spec_server_at(rows, one));
        lemma_first_two(rows, later, at, one, two);
        assert(spec_of_first_two(rows, later, at, one));
        if spec_well_before(rows[one], rows[at]) {
            assert(spec_of_first_two(rows, later, at, two));
        }
    } else {
        let k = choose|k: int|
            0 <= k < at && #[trigger] spec_believed(rows, now, k) && spec_server(rows[k])
                != spec_server(rows[at]) && !spec_well_before(rows[k], rows[at]);
        lemma_believed_later(rows, now, later, k);
    }
}

/// Whether one of the first two other servers to write below row `at` agrees,
/// worked out for the values above.
spec fn spec_work_below(rows: Seq<Row>, now: u64, at: int) -> bool {
    let own = spec_server_at(rows, at);
    let one = spec_seek(rows, now, at + 1, own, None);
    let two = spec_seek(rows, now, at + 1, own, spec_server_at(rows, one));
    ||| one < rows.len() && !spec_well_before(rows[one], rows[at])
    ||| two < rows.len() && !spec_well_before(rows[two], rows[at])
}

/// Whether one of the first `count` rows agrees with row `at`, where
/// `believed` says which of them are believed.
spec fn spec_work_above(rows: Seq<Row>, believed: Seq<bool>, at: int, count: int) -> bool
    decreases count,
{
    count > 0 && ((believed[count - 1] && spec_server(rows[count - 1]) != spec_server(rows[at])
        && !spec_well_before(rows[count - 1], rows[at])) || spec_work_above(
        rows,
        believed,
        at,
        count - 1,
    ))
}

/// Whether there are at most two servers.
spec fn spec_work_few(rows: Seq<Row>, now: u64) -> bool {
    let first = spec_server_at(rows, spec_seek(rows, now, 0, None, None));
    let second = spec_server_at(rows, spec_seek(rows, now, 0, first, None));
    spec_seek(rows, now, 0, first, second) == rows.len()
}

/// Which of the first `count` rows are believed.
spec fn spec_work_believed(rows: Seq<Row>, now: u64, count: int) -> Seq<bool>
    decreases count,
{
    if count <= 0 {
        Seq::empty()
    } else {
        let above = spec_work_believed(rows, now, count - 1);
        above.push(
            spec_counts(rows[count - 1], now) && (spec_work_few(rows, now) || spec_work_below(
                rows,
                now,
                count - 1,
            ) || spec_work_above(rows, above, count - 1, count - 1)),
        )
    }
}

/// Whether one of the first `count` rows is believed and was sent well after
/// row `at`, or on a later day where `days` says so.
spec fn spec_work_after(
    rows: Seq<Row>,
    believed: Seq<bool>,
    at: int,
    days: bool,
    count: int,
) -> bool
    decreases count,
{
    count > 0 && ((believed[count - 1] && if days {
        spec_day(rows[at]) < spec_day(rows[count - 1])
    } else {
        spec_well_before(rows[at], rows[count - 1])
    }) || spec_work_after(rows, believed, at, days, count - 1))
}

/// Whether row `at` is late, worked out.
spec fn spec_work_late(rows: Seq<Row>, now: u64, at: int) -> bool {
    spec_timed(rows[at]) && match spec_reached(rows[at]) {
        Some(reached) => spec_sent(rows[at]) + LATE_MS <= reached.at,
        None => spec_work_after(rows, spec_work_believed(rows, now, at), at, false, at),
    }
}

/// Whether row `at` has the date, worked out.
spec fn spec_work_dated(rows: Seq<Row>, now: u64, at: int) -> bool {
    spec_work_late(rows, now, at) && ((spec_reached(rows[at]) is Some && spec_day(rows[at])
        < spec_reached(rows[at])->0.day) || spec_work_after(
        rows,
        spec_work_believed(rows, now, at),
        at,
        true,
        at,
    ))
}

/// Whether a drawn message without a date stands from row `from` on, before
/// the next rule, worked out.
spec fn spec_work_wanted(rows: Seq<Row>, now: u64, from: int) -> bool
    decreases rows.len() - from,
{
    from < rows.len() && !spec_day_rule(rows[from]) && ((rows[from].drawn
        && rows[from].what is Message && !spec_work_dated(rows, now, from)) || spec_work_wanted(
        rows,
        now,
        from + 1,
    ))
}

/// The day named above row `at`, worked out.
spec fn spec_work_named(rows: Seq<Row>, now: u64, at: int) -> Option<i64>
    decreases at,
{
    if at <= 0 {
        None
    } else if spec_day_rule(rows[at - 1]) && spec_work_wanted(rows, now, at) {
        Some(rows[at - 1].what->Day_0)
    } else {
        spec_work_named(rows, now, at - 1)
    }
}

/// Whether row `at` is a rule that is drawn, worked out.
spec fn spec_work_rule(rows: Seq<Row>, now: u64, at: int) -> bool {
    spec_day_rule(rows[at]) && spec_work_wanted(rows, now, at + 1) && spec_work_named(rows, now, at)
        != Some(rows[at].what->Day_0)
}

/// Which rows are believed is worked out right.
proof fn lemma_work_believed(rows: Seq<Row>, now: u64, count: int)
    requires
        0 <= count <= rows.len(),
    ensures
        spec_work_believed(rows, now, count).len() == count,
        forall|k: int|
            0 <= k < count ==> #[trigger] spec_work_believed(rows, now, count)[k] == spec_believed(
                rows,
                now,
                k,
            ),
    decreases count,
{
    if count > 0 {
        let at = count - 1;
        let above = spec_work_believed(rows, now, at);
        lemma_work_believed(rows, now, at);
        lemma_believed(rows, now, at);
        lemma_work_above(rows, now, above, at, at);
        let own = spec_server_at(rows, at);
        let one = spec_seek(rows, now, at + 1, own, None);
        lemma_seek(rows, now, at + 1, own, None);
        let two = spec_seek(rows, now, at + 1, own, spec_server_at(rows, one));
        lemma_seek(rows, now, at + 1, own, spec_server_at(rows, one));
        lemma_first_two(rows, now, at, one, two);
        assert(one < rows.len() ==> spec_of_first_two(rows, now, at, one));
        assert(two < rows.len() ==> spec_of_first_two(rows, now, at, two));
        let first = spec_seek(rows, now, 0, None, None);
        lemma_seek(rows, now, 0, None, None);
        let second = spec_seek(rows, now, 0, spec_server_at(rows, first), None);
        lemma_seek(rows, now, 0, spec_server_at(rows, first), None);
        let third = spec_seek(
            rows,
            now,
            0,
            spec_server_at(rows, first),
            spec_server_at(rows, second),
        );
        lemma_seek(rows, now, 0, spec_server_at(rows, first), spec_server_at(rows, second));
        lemma_three_servers(rows, now, first, second, third);
    }
}

/// Whether somebody above agrees is worked out right.
proof fn lemma_work_above(rows: Seq<Row>, now: u64, believed: Seq<bool>, at: int, count: int)
    requires
        0 <= count <= at < rows.len(),
        believed.len() == at,
        forall|k: int| 0 <= k < at ==> #[trigger] believed[k] == spec_believed(rows, now, k),
    ensures
        spec_work_above(rows, believed, at, count) <==> exists|k: int|
            0 <= k < count && #[trigger] spec_believed(rows, now, k) && spec_server(rows[k])
                != spec_server(rows[at]) && !spec_well_before(rows[k], rows[at]),
    decreases count,
{
    if count > 0 {
        lemma_work_above(rows, now, believed, at, count - 1);
    }
}

/// Whether a believed message above is well after row `at`, or of a later day,
/// is worked out right.
proof fn lemma_work_after(
    rows: Seq<Row>,
    now: u64,
    believed: Seq<bool>,
    at: int,
    days: bool,
    count: int,
)
    requires
        0 <= count <= at < rows.len(),
        believed.len() == at,
        forall|k: int| 0 <= k < at ==> #[trigger] believed[k] == spec_believed(rows, now, k),
    ensures
        spec_work_after(rows, believed, at, days, count) <==> exists|k: int|
            0 <= k < count && #[trigger] spec_believed(rows, now, k) && if days {
                spec_day(rows[at]) < spec_day(rows[k])
            } else {
                spec_well_before(rows[at], rows[k])
            },
    decreases count,
{
    if count > 0 {
        lemma_work_after(rows, now, believed, at, days, count - 1);
    }
}

/// What is late and dated is worked out right.
proof fn lemma_work_dated(rows: Seq<Row>, now: u64, at: int)
    requires
        0 <= at < rows.len(),
    ensures
        spec_work_late(rows, now, at) == spec_late(rows, now, at),
        spec_work_dated(rows, now, at) == spec_dated(rows, now, at),
{
    let believed = spec_work_believed(rows, now, at);
    lemma_work_believed(rows, now, at);
    lemma_work_after(rows, now, believed, at, false, at);
    lemma_work_after(rows, now, believed, at, true, at);
}

/// What is wanted is worked out right.
proof fn lemma_work_wanted(rows: Seq<Row>, now: u64, from: int)
    requires
        0 <= from <= rows.len(),
    ensures
        spec_work_wanted(rows, now, from) == spec_wanted(rows, now, from),
    decreases rows.len() - from,
{
    if from < rows.len() {
        lemma_work_wanted(rows, now, from + 1);
        lemma_work_dated(rows, now, from);
        lemma_wanted(rows, now, from);
    }
}

/// The day named above is worked out right.
proof fn lemma_work_named(rows: Seq<Row>, now: u64, at: int)
    requires
        0 <= at <= rows.len(),
    ensures
        spec_work_named(rows, now, at) == spec_day_named_above(rows, now, at),
    decreases at,
{
    if at > 0 {
        lemma_work_named(rows, now, at - 1);
        lemma_work_wanted(rows, now, at);
        lemma_wanted(rows, now, at - 1);
    }
}

/// The answer is worked out right, for every row of every list.
proof fn lemma_worked()
    ensures
        forall|rows: Seq<Row>, now: u64, at: int|
            0 <= at < rows.len() ==> #[trigger] spec_late(rows, now, at) == spec_work_late(
                rows,
                now,
                at,
            ),
        forall|rows: Seq<Row>, now: u64, at: int|
            0 <= at < rows.len() ==> #[trigger] spec_dated(rows, now, at) == spec_work_dated(
                rows,
                now,
                at,
            ),
        forall|rows: Seq<Row>, now: u64, at: int|
            0 <= at < rows.len() ==> #[trigger] spec_rule(rows, now, at) == spec_work_rule(
                rows,
                now,
                at,
            ),
{
    assert forall|rows: Seq<Row>, now: u64, at: int|
        0 <= at < rows.len() implies #[trigger] spec_late(rows, now, at) == spec_work_late(
        rows,
        now,
        at,
    ) by {
        lemma_work_dated(rows, now, at);
    }
    assert forall|rows: Seq<Row>, now: u64, at: int|
        0 <= at < rows.len() implies #[trigger] spec_dated(rows, now, at) == spec_work_dated(
        rows,
        now,
        at,
    ) by {
        lemma_work_dated(rows, now, at);
    }
    assert forall|rows: Seq<Row>, now: u64, at: int|
        0 <= at < rows.len() implies #[trigger] spec_rule(rows, now, at) == spec_work_rule(
        rows,
        now,
        at,
    ) by {
        lemma_work_wanted(rows, now, at + 1);
        lemma_wanted(rows, now, at);
        lemma_work_named(rows, now, at);
    }
}

} // verus!
