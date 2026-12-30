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
    /// When it reached this device, by its own clock, if it continued a
    /// timeline the device already held, while the account was connected and
    /// caught up.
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
    // The body is the prover's: this one says that nothing is late and draws
    // no rule, whatever the clock shows.
    let _ = now;
    let mut times: Vec<RowTime> = Vec::new();
    while times.len() < rows.len()
        decreases rows.len() - times.len(),
    {
        times.push(RowTime { late: false, dated: false, rule: false });
    }
    times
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
}

} // verus!
