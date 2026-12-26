// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Deleting many messages: how far back `/delete` reads a room, which of the
//! events it reads are deleted, when it has read enough, and whether one
//! message is deleted, asked about first or left (D467, D468).
//!
//! Component 176 of [verification.md](../../../docs/verification.md),
//! properties DL-1 to DL-10. The shell
//!
//! - hands what was typed behind `--past`, `--last` and `--all` to [`range`],
//!   which reads a span of time as [`span_ms`] does;
//! - begins a [`Sweep`] with that [`Range`] for each room, reads the room from
//!   its newest event back, shows each event to [`Sweep::look`] as a [`Fact`],
//!   and stops when [`Sweep::over`] says so or nothing older is there;
//! - hands every event that was not skipped to [`listed`] as a [`Found`],
//!   which says what is on the list and in which order;
//! - asks [`delete_step`] about each message on the list right before its
//!   request, and sends only what the [`DeletePermit`] names.
//!
//! Which events the people named sent is [`command`](crate::command)'s
//! (CL-17), and what stands at a place of the list is the shell's: nothing here
//! names a person, a room or an event but by the shell's own numbers.
use vstd::prelude::*;
#[cfg(verus_only)]
use vstd::utf8::encode_utf8;

#[cfg(verus_only)]
use crate::message_edit::spec_deletion;
use crate::message_edit::{self, Deletion, Standing};

verus! {

/// DL-6. How many events in a row that are older than the span end a sweep.
pub const OLD_IN_A_ROW: u32 = 200;

/// DL-1. Whether a byte is a decimal digit of ASCII.
pub closed spec fn spec_digit(byte: u8) -> bool {
    b'0' <= byte <= b'9'
}

/// DL-1 and DL-2. Whether a text is digits and nothing else.
pub closed spec fn spec_all_digits(text: Seq<u8>) -> bool {
    forall|i: int| 0 <= i < text.len() ==> spec_digit(#[trigger] text[i])
}

/// DL-1 and DL-2. The number that digits write.
pub closed spec fn spec_number(digits: Seq<u8>) -> nat
    decreases digits.len(),
{
    if digits.len() == 0 {
        0
    } else {
        10 * spec_number(digits.drop_last()) + (digits.last() - b'0') as nat
    }
}

/// DL-1. How many digits start a text.
pub closed spec fn spec_digits(text: Seq<u8>) -> nat
    decreases text.len(),
{
    if text.len() > 0 && spec_digit(text[0]) {
        1 + spec_digits(text.drop_first())
    } else {
        0
    }
}

/// DL-1. A unit's place among the five, the longest first, and its
/// milliseconds.
pub closed spec fn spec_unit(byte: u8) -> Option<(int, nat)> {
    if byte == b'w' {
        Some((0, 604_800_000))
    } else if byte == b'd' {
        Some((1, 86_400_000))
    } else if byte == b'h' {
        Some((2, 3_600_000))
    } else if byte == b'm' {
        Some((3, 60_000))
    } else if byte == b's' {
        Some((4, 1_000))
    } else {
        None
    }
}

/// DL-1. The milliseconds of the pairs of a number and a unit that a text is
/// made of, where the units come from the `from`th on and fall.
pub closed spec fn spec_pairs(text: Seq<u8>, from: int) -> Option<nat>
    decreases text.len(),
{
    let digits = spec_digits(text);
    if text.len() == 0 {
        Some(0)
    } else if digits == 0 || digits >= text.len() {
        None
    } else {
        match spec_unit(text[digits as int]) {
            Some((unit, ms)) => if unit < from {
                None
            } else {
                match spec_pairs(text.skip(digits as int + 1), unit + 1) {
                    Some(rest) => Some(spec_number(text.take(digits as int)) * ms + rest),
                    None => None,
                }
            },
            None => None,
        }
    }
}

/// DL-1. The milliseconds of a span of time; none where the text is no span, or
/// one of no length, or one that a 64-bit number does not hold.
pub closed spec fn spec_span(text: Seq<u8>) -> Option<u64> {
    match spec_pairs(text, 0) {
        Some(ms) => if 0 < ms <= u64::MAX {
            Some(ms as u64)
        } else {
            None
        },
        None => None,
    }
}

/// DL-2. The number behind `--last`; none where the text is no number, or 0, or
/// one that a 64-bit number does not hold.
pub closed spec fn spec_last(text: Seq<u8>) -> Option<u64> {
    if text.len() > 0 && spec_all_digits(text) && 0 < spec_number(text) <= u64::MAX {
        Some(spec_number(text) as u64)
    } else {
        None
    }
}

/// The bytes of a flag's value, where it was given.
pub open spec fn spec_bytes(text: Option<&str>) -> Option<Seq<u8>> {
    match text {
        Some(text) => Some(encode_utf8(text@)),
        None => None,
    }
}

/// DL-3. How far back a sweep goes.
pub closed spec fn spec_range(
    past: Option<Seq<u8>>,
    last: Option<Seq<u8>>,
    all: bool,
    now_ms: u64,
) -> Result<RangeModel, RangeProblem> {
    if past is None && last is None {
        if all {
            Ok(RangeModel { since: None, last: None })
        } else {
            Err(RangeProblem::Missing)
        }
    } else if all {
        Err(RangeProblem::Both)
    } else if past is Some && (spec_span(past->0) is None || spec_span(past->0)->0 > now_ms) {
        Err(RangeProblem::BadPast)
    } else if last is Some && spec_last(last->0) is None {
        Err(RangeProblem::BadLast)
    } else {
        Ok(
            RangeModel {
                since: match past {
                    Some(text) => Some((now_ms - spec_span(text)->0) as u64),
                    None => None,
                },
                last: match last {
                    Some(text) => spec_last(text),
                    None => None,
                },
            },
        )
    }
}

/// DL-4 and DL-6. Whether an event is older than the span, by its own time.
pub closed spec fn spec_older(range: RangeModel, fact: Fact) -> bool {
    match range.since {
        Some(since) => fact.at_ms < since,
        None => false,
    }
}

/// DL-4. Whether an event is one that the command is about, whenever it was
/// sent: a message or an edit of the kind it asks for, of somebody it names.
pub closed spec fn spec_counts(fact: Fact) -> bool {
    &&& fact.named
    &&& !fact.state
    &&& !fact.deleted
    &&& match fact.typed {
        Some(wanted) => wanted,
        None => !(fact.sort is Other),
    }
}

/// DL-6. Whether a sweep has read enough.
pub closed spec fn spec_over(sweep: SweepModel) -> bool {
    sweep.left == Some(0u64) || sweep.old >= OLD_IN_A_ROW
}

/// DL-4. What becomes of the next event.
pub closed spec fn spec_answer(sweep: SweepModel, fact: Fact) -> Look {
    if spec_over(sweep) || !spec_counts(fact) {
        Look::Skip
    } else if !(fact.sort is Edit) {
        if spec_older(sweep.range, fact) {
            Look::Skip
        } else {
            Look::Take
        }
    } else if sweep.range.last is None && !spec_older(sweep.range, fact) {
        Look::Alone
    } else {
        Look::WithItsMessage
    }
}

/// DL-5 and DL-6. A sweep after its next event. One that is over does not
/// change any more.
pub closed spec fn spec_moved(sweep: SweepModel, fact: Fact) -> SweepModel {
    if spec_over(sweep) {
        sweep
    } else {
        SweepModel {
            left: match sweep.left {
                Some(left) => if spec_answer(sweep, fact) is Take {
                    Some((left - 1) as u64)
                } else {
                    Some(left)
                },
                None => None,
            },
            old: if spec_older(sweep.range, fact) {
                (sweep.old + 1) as u32
            } else {
                0
            },
            ..sweep
        }
    }
}

/// DL-5. A sweep that has met no event yet.
pub closed spec fn spec_begun(range: RangeModel) -> SweepModel {
    SweepModel { range, left: range.last, old: 0 }
}

/// DL-5. A sweep after the first `n` events of a room, the newest first.
pub closed spec fn spec_after(range: RangeModel, events: Seq<Fact>, n: int) -> SweepModel
    decreases n,
{
    if n <= 0 || n > events.len() {
        spec_begun(range)
    } else {
        spec_moved(spec_after(range, events, n - 1), events[n - 1])
    }
}

/// DL-5. What a sweep makes of the event at a place of a room's history.
pub closed spec fn spec_look_at(range: RangeModel, events: Seq<Fact>, at: int) -> Look {
    spec_answer(spec_after(range, events, at), events[at])
}

/// DL-7. What the deletion of one message leads to.
pub closed spec fn spec_delete_step(at: usize, facts: DeleteFacts) -> DeleteStepModel {
    let right = if facts.own {
        facts.may_redact_own
    } else {
        facts.may_redact_others
    };
    if !facts.deletable {
        DeleteStepModel::Refuse(DeleteRefusal::Gone)
    } else if !right {
        DeleteStepModel::Refuse(DeleteRefusal::NotAllowed)
    } else if facts.yes || (facts.agreed matches Some(places) && at < places) {
        DeleteStepModel::Do(at)
    } else {
        DeleteStepModel::Ask
    }
}

/// DL-10. Whether what was found at a place is deleted.
pub closed spec fn spec_goes(found: Seq<Found>, place: int) -> bool {
    match found[place].look {
        Look::Take | Look::Alone => true,
        Look::WithItsMessage => match found[place].of {
            Some(key) => spec_takes_key(found, key),
            None => false,
        },
        Look::Skip => false,
    }
}

/// DL-10. Whether the message with this key is taken.
pub closed spec fn spec_takes_key(found: Seq<Found>, key: u64) -> bool {
    exists|i: int| 0 <= i < found.len() && (#[trigger] found[i]).look is Take && found[i].key == key
}

/// DL-10. The places among the first `n` whose events are deleted, in the order
/// they were found: those of the messages, or those of the edits.
pub closed spec fn spec_places(found: Seq<Found>, n: int, messages: bool) -> Seq<usize>
    decreases n,
{
    if n <= 0 {
        Seq::empty()
    } else {
        let before = spec_places(found, n - 1, messages);
        if spec_goes(found, n - 1) && (found[n - 1].look is Take) == messages {
            before.push((n - 1) as usize)
        } else {
            before
        }
    }
}

/// DL-10. The list: the messages, and then the edits.
pub closed spec fn spec_listed(found: Seq<Found>) -> Seq<usize> {
    let len = found.len() as int;
    spec_places(found, len, true) + spec_places(found, len, false)
}

/// Why what was typed says no [`Range`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RangeProblem {
    /// None of `--past`, `--last` and `--all` was given.
    Missing,
    /// `--all` was given with another of the three.
    Both,
    /// The value of `--past` is no span of time, or one of no length, or one
    /// longer than the clock has run.
    BadPast,
    /// The value of `--last` is no number, or 0.
    BadLast,
}

/// How far back a sweep goes. Its fields are private: the only way to one is
/// [`range`], so that nothing stands for the whole history that was not asked
/// for as that.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Range {
    /// The first millisecond of the span, by the senders' clocks.
    since: Option<u64>,
    /// How many messages are taken at most.
    last: Option<u64>,
}

/// What a [`Range`] holds. With neither it is the whole history.
pub ghost struct RangeModel {
    /// [`Range::since`].
    pub since: Option<u64>,
    /// [`Range::last`].
    pub last: Option<u64>,
}

/// What an event is, as far as a sweep asks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    /// A message: one that stands in the timeline by itself, also where it could
    /// not be decrypted.
    Message,
    /// An edit of a message, which is an event of its own.
    Edit,
    /// Anything else, such as a reaction, a vote or a call.
    Other,
}

/// What the shell reads off one event of the room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Fact {
    /// Whether one of the people named sent it.
    pub named: bool,
    /// Whether it is a state event: a setting of the room.
    pub state: bool,
    /// Whether it is deleted already.
    pub deleted: bool,
    /// What it is.
    pub sort: Sort,
    /// `None` where the command names no types, else whether the event's type
    /// is among those named.
    pub typed: Option<bool>,
    /// When it was sent, by its own word (`origin_server_ts`).
    pub at_ms: u64,
}

/// What a sweep does with one event.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// It is deleted, and is one of those that `--last` counts.
    Take,
    /// An edit that is deleted whatever becomes of its message.
    Alone,
    /// An edit that is deleted if its message is taken, whichever of the two
    /// the sweep meets first, and else left. [`listed`] says which.
    WithItsMessage,
    /// It is left as it is.
    Skip,
}

/// One event that a sweep found, with its answer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Found {
    /// The shell's own number of the event, another for each.
    pub key: u64,
    /// The number of the message that an edit is an edit of; `None` for
    /// anything else, and where the message was not met.
    pub of: Option<u64>,
    /// What [`Sweep::look`] said of it.
    pub look: Look,
}

/// The reading of one room, from its newest event back. Its fields are
/// private, so that it only moves on by [`Sweep::look`].
pub struct Sweep {
    /// How far back it goes.
    range: Range,
    /// How many messages it may still take; `None` for any number.
    left: Option<u64>,
    /// How many events older than the span it met in a row.
    old: u32,
}

/// A sweep, as the specification reads it.
pub ghost struct SweepModel {
    /// How far back it goes.
    pub range: RangeModel,
    /// How many messages it may still take; `None` for any number.
    pub left: Option<u64>,
    /// How many events older than the span it met in a row.
    pub old: u32,
}

/// Why a message is not deleted.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeleteRefusal {
    /// It is deleted already, or is nothing that can be deleted.
    Gone,
    /// The room does not let the account delete it.
    NotAllowed,
}

/// What [`delete_step`] was given besides the message's place.
pub ghost struct DeleteFacts {
    /// Whether the account sent the message.
    pub own: bool,
    /// Whether it can still be deleted.
    pub deletable: bool,
    /// Whether the room lets the account delete its own messages.
    pub may_redact_own: bool,
    /// Whether the room lets the account delete other people's.
    pub may_redact_others: bool,
    /// How many places the list had when the user agreed to it; `None` before
    /// they did.
    pub agreed: Option<usize>,
    /// Whether the command came with `--yes`.
    pub yes: bool,
}

/// What a deletion leads to, as the specification reads it: a [`DeleteStep`]
/// with the place its permit names in the permit's place.
pub ghost enum DeleteStepModel {
    /// [`DeleteStep::Refuse`].
    Refuse(DeleteRefusal),
    /// [`DeleteStep::Ask`].
    Ask,
    /// [`DeleteStep::Do`].
    Do(usize),
}

/// The permission to delete the message at one place of the list. Its field is
/// private and it cannot be copied: the only way to one is [`delete_step`], and
/// the call that sends the request takes it by value.
pub struct DeletePermit {
    /// The message's place in the list.
    at: usize,
    /// The facts the permit was issued under. It is ghost state, erased from
    /// the built code; the underscore tells rustc the field is unread there
    /// on purpose.
    _issued: Ghost<DeleteFacts>,
}

/// What the deletion of one message leads to. It is not `Copy` and not `Clone`,
/// since it may carry a permit.
pub enum DeleteStep {
    /// Nothing is sent, and this is why.
    Refuse(DeleteRefusal),
    /// Nothing is sent yet: the user has not agreed to the list.
    Ask,
    /// Send what the permit names.
    Do(DeletePermit),
}

impl View for DeleteStep {
    type V = DeleteStepModel;

    closed spec fn view(&self) -> DeleteStepModel {
        match *self {
            DeleteStep::Refuse(refusal) => DeleteStepModel::Refuse(refusal),
            DeleteStep::Ask => DeleteStepModel::Ask,
            DeleteStep::Do(permit) => DeleteStepModel::Do(permit@),
        }
    }
}

impl View for Range {
    type V = RangeModel;

    closed spec fn view(&self) -> RangeModel {
        RangeModel { since: self.since, last: self.last }
    }
}

impl Range {
    /// DL-2 and DL-3. A number of messages is never 0.
    #[verifier::type_invariant]
    spec fn takes_something(self) -> bool {
        self.last != Some(0u64)
    }

    /// The first millisecond of the span, by the senders' clocks; `None` where
    /// it reaches back to the room's beginning.
    pub fn since(&self) -> (since: Option<u64>)
        ensures
            since == self@.since,
    {
        self.since
    }

    /// How many messages are taken at most; `None` for any number.
    pub fn last(&self) -> (last: Option<u64>)
        ensures
            last == self@.last,
            last != Some(0u64),
    {
        proof {
            use_type_invariant(self);
        }
        self.last
    }
}

/// The milliseconds of a span of time such as `30s`, `5m`, `2h`, `1d`, `1w` or
/// `1d12h`; `None` where the text is none.
///
/// - DL-1: a span is one pair of a number and a unit or more, with nothing
///   between them or around them. A number is digits of ASCII, and the units
///   are `w`, `d`, `h`, `m` and `s`, each once at most and the longer ones
///   first. Its length is the sum of the pairs. One of no length, or of more
///   milliseconds than a `u64` holds, is none.
/// - DL-9: the function has no precondition and never panics.
pub fn span_ms(text: &str) -> (span: Option<u64>)
    ensures
        span == spec_span(encode_utf8(text@)),
        // DL-1. What every span is: whole seconds, one at least; a digit first,
        // a unit last, and nothing else in it.
        span matches Some(ms) ==> ms >= 1_000 && ms % 1_000 == 0,
        span is Some ==> {
            let bytes = encode_utf8(text@);
            &&& bytes.len() >= 2
            &&& b'0' <= bytes[0] <= b'9'
            &&& !(b'0' <= bytes.last() <= b'9')
            &&& forall|i: int|
                0 <= i < bytes.len() ==> (b'0' <= #[trigger] bytes[i] <= b'9' || bytes[i] == b'w'
                    || bytes[i] == b'd' || bytes[i] == b'h' || bytes[i] == b'm' || bytes[i] == b's')
        },
{
    let bytes = text.as_bytes();
    let mut at: usize = 0;
    let mut next: u8 = 0;
    let mut total: u64 = 0;
    proof {
        assert(bytes@.skip(0) =~= bytes@);
    }
    while at < bytes.len()
        invariant
            bytes@ == encode_utf8(text@),
            at <= bytes@.len(),
            spec_pairs(bytes@, 0) == match spec_pairs(bytes@.skip(at as int), next as int) {
                Some(rest) => Some((total + rest) as nat),
                None => None,
            },
            total % 1_000 == 0,
            at == 0 ==> total == 0,
            at > 0 ==> at >= 2 && spec_digit(bytes@[0]) && !spec_digit(bytes@[at - 1]),
            forall|i: int| 0 <= i < at ==> spec_in_span(#[trigger] bytes@[i]),
        decreases bytes@.len() - at,
    {
        let ghost rest = bytes@.skip(at as int);
        proof {
            if spec_number(rest.take(spec_digits(rest) as int)) > u64::MAX {
                lemma_too_long(rest, next as int);
            }
        }
        let (number, end) = number_at(bytes, at)?;
        if end == at || end == bytes.len() {
            return None;
        }
        let (unit, ms) = unit_at(bytes[end])?;
        if unit < next {
            return None;
        }
        proof {
            let count = end - at;
            assert(rest.skip(count + 1) =~= bytes@.skip(end + 1));
            lemma_counted_digits(rest);
            assert forall|i: int| at <= i < end implies spec_digit(#[trigger] bytes@[i]) by {
                assert(rest.take(count)[i - at] == bytes@[i]);
            }
        }
        total = number.checked_mul(ms)?.checked_add(total)?;
        at = end + 1;
        next = unit + 1;
    }
    if total == 0 {
        None
    } else {
        Some(total)
    }
}

/// Whether a byte may stand in a span: a digit or a unit (DL-1).
spec fn spec_in_span(byte: u8) -> bool {
    spec_digit(byte) || spec_unit(byte) is Some
}

/// The place of a unit among the five and its milliseconds (DL-1).
fn unit_at(byte: u8) -> (unit: Option<(u8, u64)>)
    ensures
        unit is Some <==> spec_unit(byte) is Some,
        unit matches Some((unit, ms)) ==> {
            &&& spec_unit(byte) == Some((unit as int, ms as nat))
            &&& ms % 1_000 == 0
            &&& !spec_digit(byte)
        },
{
    match byte {
        b'w' => Some((0, 604_800_000)),
        b'd' => Some((1, 86_400_000)),
        b'h' => Some((2, 3_600_000)),
        b'm' => Some((3, 60_000)),
        b's' => Some((4, 1_000)),
        _ => None,
    }
}

/// Whether a byte is a decimal digit of ASCII (DL-1).
#[expect(
    clippy::manual_range_contains,
    reason = "the comparisons are the spec function's range, written as it writes it"
)]
fn digit(byte: u8) -> (digit: bool)
    ensures
        digit == spec_digit(byte),
{
    b'0' <= byte && byte <= b'9'
}

/// Reads the digits from a place of a text on (DL-1, DL-2): the number they
/// write and the place behind them, or `None` where a `u64` does not hold it.
fn number_at(text: &[u8], from: usize) -> (read: Option<(u64, usize)>)
    requires
        from <= text@.len(),
    ensures
        read matches Some((number, end)) ==> {
            let rest = text@.skip(from as int);
            &&& from <= end <= text@.len()
            &&& end - from == spec_digits(rest)
            &&& number == spec_number(rest.take(end - from))
        },
        read is None ==> {
            let rest = text@.skip(from as int);
            spec_number(rest.take(spec_digits(rest) as int)) > u64::MAX
        },
{
    let ghost rest = text@.skip(from as int);
    let ghost digits = rest.take(spec_digits(rest) as int);
    let mut number: u64 = 0;
    let mut at = from;
    proof {
        lemma_counted_digits(rest);
        assert(rest.skip(0) =~= rest);
    }
    while at < text.len() && digit(text[at])
        invariant
            from <= at <= text@.len(),
            rest == text@.skip(from as int),
            digits == rest.take(spec_digits(rest) as int),
            spec_digits(rest) <= rest.len(),
            spec_digits(rest) == at - from + spec_digits(rest.skip(at - from)),
            number == spec_number(rest.take(at - from)),
        ensures
            at - from == spec_digits(rest),
        decreases text@.len() - at,
    {
        let ghost read = at - from;
        proof {
            assert(rest.skip(read).drop_first() =~= rest.skip(read + 1));
            assert(rest.take(read + 1).drop_last() =~= rest.take(read));
            assert(digits.take(read + 1) =~= rest.take(read + 1));
            lemma_number_grows(digits, read + 1);
        }
        number = number.checked_mul(10)?.checked_add(u64::from(text[at] - b'0'))?;
        at += 1;
    }
    Some((number, at))
}

/// Reads the number behind `--last` (DL-2); `None` where the text is none, or
/// 0, or more than a `u64` holds.
fn last_count(text: &str) -> (count: Option<u64>)
    ensures
        count == spec_last(encode_utf8(text@)),
{
    let bytes = text.as_bytes();
    proof {
        let nothing = Seq::<u8>::empty();
        assert(bytes@.skip(0) =~= bytes@);
        lemma_counted_digits(bytes@);
        if spec_all_digits(bytes@) {
            lemma_digits_lead(bytes@, nothing);
        }
    }
    let (number, end) = number_at(bytes, 0)?;
    if end == bytes.len() && number > 0 {
        Some(number)
    } else {
        None
    }
}

/// Reads how far back a sweep goes from the values of `--past` and `--last`,
/// whether `--all` was given, and the time now.
///
/// - DL-2: the value of `--last` is digits of ASCII and nothing else. 0, and a
///   number that a `u64` does not hold, is none.
/// - DL-3: one of the three is needed, and `--all` stands alone. The span
///   starts as long before now as `--past` says, and one that is longer than
///   the clock has run is `BadPast`, as one that cannot be read. With `--past` alone any number of messages is
///   taken, with `--last` alone the span has no start, and with `--all` neither
///   is limited.
/// - DL-9: the function has no precondition and never panics.
///
/// # Errors
///
/// DL-3: [`RangeProblem`] says which, the first of `Missing`, `Both`, `BadPast`
/// and `BadLast` that holds.
pub fn range(past: Option<&str>, last: Option<&str>, all: bool, now_ms: u64) -> (range: Result<
    Range,
    RangeProblem,
>)
    ensures
        range matches Ok(range) ==> spec_range(spec_bytes(past), spec_bytes(last), all, now_ms)
            == Ok::<RangeModel, RangeProblem>(range@),
        range matches Err(problem) ==> spec_range(spec_bytes(past), spec_bytes(last), all, now_ms)
            == Err::<RangeModel, RangeProblem>(problem),
        // DL-3. Each problem exactly when.
        range matches Err(RangeProblem::Missing) <==> past is None && last is None && !all,
        range matches Err(RangeProblem::Both) <==> all && (past is Some || last is Some),
        range matches Err(RangeProblem::BadPast) <==> !all && past is Some && (spec_span(
            encode_utf8(past->0@),
        ) is None || spec_span(encode_utf8(past->0@))->0 > now_ms),
        range matches Err(RangeProblem::BadLast) <==> !all && last is Some && spec_last(
            encode_utf8(last->0@),
        ) is None && (past is None || spec_span(encode_utf8(past->0@)) is Some && spec_span(
            encode_utf8(past->0@),
        )->0 <= now_ms),
        // DL-3. The whole history is read only where `--all` asked for it.
        range matches Ok(range) ==> (range@.since is None && range@.last is None <==> all),
        range matches Ok(range) ==> (range@.since is Some <==> past is Some),
        range matches Ok(range) ==> (range@.last is Some <==> last is Some),
        range matches Ok(range) ==> range@.last != Some(0u64),
        // DL-3. The span is as long as it was typed.
        range matches Ok(range) ==> (range@.since matches Some(since) ==> since + spec_span(
            encode_utf8(past->0@),
        )->0 == now_ms),
{
    if past.is_none() && last.is_none() {
        return if all {
            Ok(Range { since: None, last: None })
        } else {
            Err(RangeProblem::Missing)
        };
    }
    if all {
        return Err(RangeProblem::Both);
    }
    let since = match past {
        Some(text) => match span_ms(text) {
            Some(ms) if ms <= now_ms => Some(now_ms - ms),
            _ => return Err(RangeProblem::BadPast),
        },
        None => None,
    };
    let last = match last {
        Some(text) => match last_count(text) {
            Some(count) => Some(count),
            None => return Err(RangeProblem::BadLast),
        },
        None => None,
    };
    Ok(Range { since, last })
}

impl View for Sweep {
    type V = SweepModel;

    closed spec fn view(&self) -> SweepModel {
        SweepModel { range: self.range@, left: self.left, old: self.old }
    }
}

impl Sweep {
    /// DL-5 and DL-6. What is left of `--last` is never more than was asked for,
    /// and the older events in a row are never more than end a sweep.
    #[verifier::type_invariant]
    spec fn within_its_range(self) -> bool {
        &&& self.left is Some <==> self.range@.last is Some
        &&& self.left is Some ==> self.left->0 <= self.range@.last->0
        &&& self.old <= OLD_IN_A_ROW
        &&& self.range@.since is None ==> self.old == 0
    }

    /// A sweep that has met no event yet.
    ///
    /// - DL-5: it goes back as far as the range says, and is not over.
    /// - DL-9: the function has no precondition and never panics.
    pub fn begin(range: Range) -> (sweep: Sweep)
        ensures
            sweep@ == spec_begun(range@),
            sweep@ == (SweepModel { range: range@, left: range@.last, old: 0 }),
            !spec_over(sweep@),
    {
        proof {
            use_type_invariant(range);
        }
        Sweep { range, left: range.last, old: 0 }
    }

    /// Says what becomes of the next event. The events come from the newest to
    /// the oldest, each once.
    ///
    /// - DL-4: an event counts where one of the people named sent it, it is no
    ///   setting of the room, not deleted yet and of the kind asked for: a
    ///   message or an edit where no types were named, and else an event of one
    ///   of those types, whatever it is. An edit goes by itself where it is in
    ///   the span and `--last` counts no messages, and else with its message,
    ///   whatever time it bears. Any other is taken where it is in the span, and
    ///   left where it is older.
    /// - DL-5 and DL-6: `--last` counts what is taken and nothing else. Behind
    ///   the end everything is left as it is.
    /// - DL-9: the function has no precondition and never panics, however many
    ///   events there are.
    pub fn look(&mut self, fact: Fact) -> (look: Look)
        ensures
            look == spec_answer(old(self)@, fact),
            final(self)@ == spec_moved(old(self)@, fact),
            // DL-4. Each answer exactly when, by the event itself.
            look is Take <==> {
                &&& !spec_over(old(self)@)
                &&& fact.named && !fact.state && !fact.deleted
                &&& old(self)@.range.since is None || old(self)@.range.since->0 <= fact.at_ms
                &&& fact.sort is Message && fact.typed is None || !(fact.sort is Edit) && fact.typed
                    == Some(true)
            },
            look is Alone <==> {
                &&& !spec_over(old(self)@)
                &&& fact.named && !fact.state && !fact.deleted
                &&& fact.sort is Edit && fact.typed != Some(false)
                &&& old(self)@.range.last is None
                &&& old(self)@.range.since is None || old(self)@.range.since->0 <= fact.at_ms
            },
            look is WithItsMessage <==> {
                &&& !spec_over(old(self)@)
                &&& fact.named && !fact.state && !fact.deleted
                &&& fact.sort is Edit && fact.typed != Some(false)
                &&& old(self)@.range.last is Some || old(self)@.range.since is Some && fact.at_ms
                    < old(self)@.range.since->0
            },
            // DL-5 and DL-6. What changes.
            final(self)@.range == old(self)@.range,
            spec_over(old(self)@) ==> final(self)@ == old(self)@,
            old(self)@.left matches Some(left) ==> final(self)@.left == Some(
                if look is Take {
                    (left - 1) as u64
                } else {
                    left
                },
            ),
            old(self)@.left is None ==> final(self)@.left is None,
    {
        proof {
            use_type_invariant(&*self);
        }
        if self.over() {
            return Look::Skip;
        }
        let older = match self.range.since {
            Some(since) => fact.at_ms < since,
            None => false,
        };
        let wanted = match fact.typed {
            Some(wanted) => wanted,
            None => !matches!(fact.sort, Sort::Other),
        };
        let look = if !fact.named || fact.state || fact.deleted || !wanted {
            Look::Skip
        } else if !matches!(fact.sort, Sort::Edit) {
            if older {
                Look::Skip
            } else {
                Look::Take
            }
        } else if self.range.last.is_none() && !older {
            Look::Alone
        } else {
            Look::WithItsMessage
        };
        let left = match (self.left, look) {
            (Some(left), Look::Take) => Some(left - 1),
            (left, _) => left,
        };
        let old = if older {
            self.old + 1
        } else {
            0
        };
        *self = Sweep { range: self.range, left, old };
        look
    }

    /// Whether the sweep has read enough.
    ///
    /// - DL-6: it has once `--last` is reached, or after 200 events in a row that
    ///   are older than the span, whoever sent them and whatever they are. The
    ///   end of the room's history is the shell's to see.
    /// - DL-9: the function has no precondition and never panics.
    pub fn over(&self) -> (over: bool)
        ensures
            over == spec_over(self@),
            over <==> self@.left == Some(0u64) || self@.old == 200,
            // DL-6. The whole history has no end but its own.
            self@.range.since is None && self@.range.last is None ==> !over,
    {
        proof {
            use_type_invariant(self);
        }
        matches!(self.left, Some(0)) || self.old >= OLD_IN_A_ROW
    }
}

/// Says which of the events that were found are on the list, by their places
/// in `found`, and in which order. The shell calls it once the reading is over,
/// with what the sweeps of every room found.
///
/// - DL-10: a message that is taken is on the list, and so is an edit that goes
///   by itself. An edit that goes with its message is exactly where that
///   message is taken, wherever it stands in `found`; one of no message known
///   is not. Each is there once. Every message stands before every edit, so
///   that no earlier wording comes back on the way, and else each stands in
///   the order it was found.
/// - DL-9: the function has no precondition and never panics. Where two events
///   have one key, an edit goes if either is taken.
///
/// The body may take time in the product of the edits that go with their
/// message and the messages taken, and not in that of all that was found.
pub fn listed(found: &[Found]) -> (list: Vec<usize>)
    ensures
        list@ == spec_listed(found@),
        // DL-10. What is on the list.
        forall|i: int| 0 <= i < list@.len() ==> (#[trigger] list@[i]) < found@.len(),
        forall|at: usize| #[trigger]
            list@.contains(at) <==> at < found@.len() && {
                ||| found@[at as int].look is Take
                ||| found@[at as int].look is Alone
                ||| found@[at as int].look is WithItsMessage && found@[at as int].of is Some
                    && exists|i: int|
                    0 <= i < found@.len() && (#[trigger] found@[i]).look is Take && found@[i].key
                        == found@[at as int].of->0
            },
        // DL-10. In which order, and so each once.
        forall|i: int, j: int|
            0 <= i < j < list@.len() ==> {
                let one = found@[(#[trigger] list@[i]) as int].look is Take;
                let other = found@[(#[trigger] list@[j]) as int].look is Take;
                one && !other || one == other && list@[i] < list@[j]
            },
{
    let mut list = Vec::new();
    let mut i: usize = 0;
    while i < found.len()
        invariant
            i <= found@.len(),
            list@ == spec_places(found@, i as int, true),
        decreases found@.len() - i,
    {
        if matches!(found[i].look, Look::Take) {
            list.push(i);
        }
        i += 1;
    }
    let messages = list.len();
    let ghost taken = list@;
    i = 0;
    while i < found.len()
        invariant
            i <= found@.len(),
            messages == taken.len(),
            taken == spec_places(found@, found@.len() as int, true),
            list@ == taken + spec_places(found@, i as int, false),
        decreases found@.len() - i,
    {
        let goes = match (found[i].look, found[i].of) {
            (Look::Alone, _) => true,
            (Look::WithItsMessage, Some(key)) => {
                proof {
                    assert(list@.take(messages as int) =~= taken);
                }
                takes_key(found, list.as_slice(), messages, key)
            },
            _ => false,
        };
        if goes {
            list.push(i);
        }
        i += 1;
    }
    proof {
        lemma_listed(found@);
    }
    list
}

/// Whether the message with this key is among those taken, whose places are the
/// first `messages` of the list (DL-10).
fn takes_key(found: &[Found], list: &[usize], messages: usize, key: u64) -> (r: bool)
    requires
        messages <= list@.len(),
        list@.take(messages as int) == spec_places(found@, found@.len() as int, true),
    ensures
        r == spec_takes_key(found@, key),
{
    let ghost taken = list@.take(messages as int);
    proof {
        assert(found@.len() == found.len());
        lemma_places(found@, found@.len() as int, true);
        assert forall|j: int| 0 <= j < taken.len() implies found@[(
        #[trigger] taken[j]) as int].look is Take by {
            assert(taken.contains(taken[j]));
        }
    }
    let mut i: usize = 0;
    while i < messages
        invariant
            i <= messages <= list@.len(),
            taken == list@.take(messages as int),
            forall|j: int|
                0 <= j < taken.len() ==> (#[trigger] taken[j]) < found@.len()
                    && found@[taken[j] as int].look is Take,
            forall|j: int| 0 <= j < i ==> found@[(#[trigger] taken[j]) as int].key != key,
        decreases messages - i,
    {
        proof {
            assert(taken[i as int] == list@[i as int]);
        }
        if found[list[i]].key == key {
            return true;
        }
        i += 1;
    }
    proof {
        if spec_takes_key(found@, key) {
            let at = choose|i: int|
                0 <= i < found@.len() && (#[trigger] found@[i]).look is Take && found@[i].key
                    == key;
            assert(taken.contains(at as usize));
        }
    }
    false
}

impl View for DeletePermit {
    type V = usize;

    closed spec fn view(&self) -> usize {
        self.at
    }
}

impl DeletePermit {
    /// The facts this permit was issued under.
    pub closed spec fn issued_under(self) -> DeleteFacts {
        self._issued@
    }

    /// DL-8. The facts the permit was issued under lead to this deletion.
    #[verifier::type_invariant]
    spec fn issued_for_this_message(self) -> bool {
        spec_delete_step(self@, self._issued@) == DeleteStepModel::Do(self@)
    }

    /// The place in the list of the message to delete. The call that takes the
    /// permit deletes the message there and no other.
    ///
    /// DL-8: the permit satisfies its invariant.
    pub fn at(&self) -> (at: usize)
        ensures
            at == self@,
            spec_delete_step(self@, self.issued_under()) == DeleteStepModel::Do(self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.at
    }
}

/// Decides whether the message at the place `at` of the list is deleted, right
/// before its request.
///
/// `own` says that the account sent it; `deletable` that it is no setting of
/// the room and not deleted already; `may_redact_own` and `may_redact_others`
/// that the room lets the account delete its own messages, and other people's;
/// `agreed` how many places the list had when the user agreed to it, `None`
/// before they did; and `yes` that the command came with `--yes`.
///
/// - DL-7: a message that is gone is refused as `Gone`, and else one that the
///   account may not delete as `NotAllowed`: its own by the one right, any
///   other by the other. What is left is deleted where the list that the user
///   agreed to had this place, or where `--yes` stands for that, and else asked
///   about: an agreement never reaches what was added later. So a message is deleted
///   here only where [`deletion`](crate::message_edit::deletion) redacts it
///   (ME-8), as in its own menu.
/// - DL-8: the permit names this place and was issued under these facts.
/// - DL-9: the function has no precondition and never panics.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "each flag is one fact of the message, one right in the room or one answer"
)]
pub fn delete_step(
    at: usize,
    own: bool,
    deletable: bool,
    may_redact_own: bool,
    may_redact_others: bool,
    agreed: Option<usize>,
    yes: bool,
) -> (step: DeleteStep)
    ensures
        step@ == spec_delete_step(
            at,
            DeleteFacts { own, deletable, may_redact_own, may_redact_others, agreed, yes },
        ),
        // DL-7. Each answer exactly when.
        step == DeleteStep::Refuse(DeleteRefusal::Gone) <==> !deletable,
        step == DeleteStep::Refuse(DeleteRefusal::NotAllowed) <==> deletable && (own
            && !may_redact_own || !own && !may_redact_others),
        step is Ask <==> {
            &&& deletable && !yes && (agreed is None || agreed->0 <= at)
            &&& own && may_redact_own || !own && may_redact_others
        },
        step is Do <==> {
            &&& deletable && (yes || agreed is Some && at < agreed->0)
            &&& own && may_redact_own || !own && may_redact_others
        },
        // DL-7. ME-8 judges a message that the homeserver has the same.
        step is Do <==> (yes || agreed is Some && at < agreed->0) && spec_deletion(
            own,
            deletable,
            Standing::Held,
            may_redact_own,
            may_redact_others,
        ) == Deletion::Redact,
        step is Refuse <==> spec_deletion(
            own,
            deletable,
            Standing::Held,
            may_redact_own,
            may_redact_others,
        ) == Deletion::No,
        // DL-8.
        step matches DeleteStep::Do(permit) ==> permit@ == at && permit.issued_under() == (
        DeleteFacts { own, deletable, may_redact_own, may_redact_others, agreed, yes }),
{
    match message_edit::deletion(
        own,
        deletable,
        Standing::Held,
        may_redact_own,
        may_redact_others,
    ) {
        Deletion::Redact => if yes || match agreed {
            Some(places) => at < places,
            None => false,
        } {
            let ghost facts = DeleteFacts {
                own,
                deletable,
                may_redact_own,
                may_redact_others,
                agreed,
                yes,
            };
            DeleteStep::Do(DeletePermit { at, _issued: Ghost(facts) })
        } else {
            DeleteStep::Ask
        },
        Deletion::Discard | Deletion::No => DeleteStep::Refuse(
            if deletable {
                DeleteRefusal::NotAllowed
            } else {
                DeleteRefusal::Gone
            },
        ),
    }
}

/// A number and its unit as they are typed; nothing where the unit is left out.
pub open spec fn spec_pair(digits: Seq<u8>, unit: u8) -> Seq<u8> {
    if digits.len() == 0 {
        Seq::empty()
    } else {
        digits.push(unit)
    }
}

/// The numbers of the five units of a span as they are typed, an empty one
/// where the unit is left out.
pub ghost struct Written {
    /// Weeks.
    pub weeks: Seq<u8>,
    /// Days.
    pub days: Seq<u8>,
    /// Hours.
    pub hours: Seq<u8>,
    /// Minutes.
    pub minutes: Seq<u8>,
    /// Seconds.
    pub seconds: Seq<u8>,
}

/// The text that five numbers are typed as.
pub open spec fn spec_written(span: Written) -> Seq<u8> {
    spec_pair(span.weeks, b'w') + spec_pair(span.days, b'd') + spec_pair(span.hours, b'h')
        + spec_pair(span.minutes, b'm') + spec_pair(span.seconds, b's')
}

/// Whether the five numbers are digits.
pub open spec fn spec_in_digits(span: Written) -> bool {
    &&& spec_all_digits(span.weeks)
    &&& spec_all_digits(span.days)
    &&& spec_all_digits(span.hours)
    &&& spec_all_digits(span.minutes)
    &&& spec_all_digits(span.seconds)
}

/// The milliseconds of five numbers: 7 days are a week, 24 hours a day, and so
/// on.
pub open spec fn spec_length(span: Written) -> nat {
    1_000 * (spec_number(span.seconds) + 60 * (spec_number(span.minutes) + 60 * (spec_number(
        span.hours,
    ) + 24 * (spec_number(span.days) + 7 * spec_number(span.weeks)))))
}

/// DL-1. The digits in front of a text that goes on otherwise are found.
proof fn lemma_digits_lead(digits: Seq<u8>, rest: Seq<u8>)
    requires
        spec_all_digits(digits),
        rest.len() == 0 || !spec_digit(rest[0]),
    ensures
        spec_digits(digits + rest) == digits.len(),
    decreases digits.len(),
{
    if digits.len() == 0 {
        assert(digits + rest =~= rest);
    } else {
        let fewer = digits.drop_first();
        assert((digits + rest).drop_first() =~= fewer + rest);
        assert(spec_digit(digits[0]));
        assert forall|i: int| 0 <= i < fewer.len() implies spec_digit(#[trigger] fewer[i]) by {
            assert(spec_digit(digits[i + 1]));
        }
        lemma_digits_lead(fewer, rest);
    }
}

/// DL-1. A number and its unit, or nothing, in front of a text whose units are
/// all shorter.
proof fn lemma_one_pair(digits: Seq<u8>, unit: u8, rest: Seq<u8>, from: int, ms: nat)
    requires
        spec_all_digits(digits),
        spec_unit(unit) is Some,
        from <= (spec_unit(unit)->0).0,
        forall|next: int|
            next <= (spec_unit(unit)->0).0 + 1 ==> #[trigger] spec_pairs(rest, next) == Some(ms),
    ensures
        spec_pairs(spec_pair(digits, unit) + rest, from) == Some(
            spec_number(digits) * (spec_unit(unit)->0).1 + ms,
        ),
{
    hide(spec_unit);
    hide(spec_number);
    let text = spec_pair(digits, unit) + rest;
    if digits.len() == 0 {
        assert(text =~= rest);
        assert(spec_number(digits) == 0) by {
            reveal(spec_number);
        }
        assert(0 * (spec_unit(unit)->0).1 == 0) by (nonlinear_arith);
    } else {
        let behind = seq![unit] + rest;
        assert(text =~= digits + behind);
        assert(!spec_digit(unit)) by {
            reveal(spec_unit);
        }
        lemma_digits_lead(digits, behind);
        assert(text.take(digits.len() as int) =~= digits);
        assert(text.skip(digits.len() as int + 1) =~= rest);
        assert(text[digits.len() as int] == unit);
        assert(spec_pairs(rest, (spec_unit(unit)->0).0 + 1) == Some(ms));
    }
}

/// Five texts are joined the same from the front and from the back.
proof fn lemma_joined(a: Seq<u8>, b: Seq<u8>, c: Seq<u8>, d: Seq<u8>, e: Seq<u8>)
    ensures
        a + b + c + d + e == a + (b + (c + (d + e))),
{
    assert(a + b + c + d + e =~= a + (b + (c + (d + e))));
}

/// DL-1. Whatever is written as weeks, days, hours, minutes and seconds, each of
/// them left out or not, is a span of that length, unless that is 0 or too
/// long.
pub proof fn lemma_dl1_what_is_written_so_is_a_span(span: Written)
    requires
        spec_in_digits(span),
    ensures
        spec_span(spec_written(span)) == if 0 < spec_length(span) <= u64::MAX {
            Some(spec_length(span) as u64)
        } else {
            None
        },
{
    let nothing = Seq::<u8>::empty();
    let seconds = spec_pair(span.seconds, b's');
    let minutes = spec_pair(span.minutes, b'm') + seconds;
    let hours = spec_pair(span.hours, b'h') + minutes;
    let days = spec_pair(span.days, b'd') + hours;
    let in_seconds = spec_number(span.seconds) * 1_000;
    let in_minutes = spec_number(span.minutes) * 60_000 + in_seconds;
    let in_hours = spec_number(span.hours) * 3_600_000 + in_minutes;
    let in_days = spec_number(span.days) * 86_400_000 + in_hours;
    assert forall|from: int| from <= 4 implies #[trigger] spec_pairs(seconds, from) == Some(
        in_seconds,
    ) by {
        lemma_one_pair(span.seconds, b's', nothing, from, 0);
        assert(seconds + nothing =~= seconds);
    }
    assert forall|from: int| from <= 3 implies #[trigger] spec_pairs(minutes, from) == Some(
        in_minutes,
    ) by {
        lemma_one_pair(span.minutes, b'm', seconds, from, in_seconds);
    }
    assert forall|from: int| from <= 2 implies #[trigger] spec_pairs(hours, from) == Some(
        in_hours,
    ) by {
        lemma_one_pair(span.hours, b'h', minutes, from, in_minutes);
    }
    assert forall|from: int| from <= 1 implies #[trigger] spec_pairs(days, from) == Some(
        in_days,
    ) by {
        lemma_one_pair(span.days, b'd', hours, from, in_hours);
    }
    lemma_one_pair(span.weeks, b'w', days, 0, in_days);
    lemma_joined(
        spec_pair(span.weeks, b'w'),
        spec_pair(span.days, b'd'),
        spec_pair(span.hours, b'h'),
        spec_pair(span.minutes, b'm'),
        seconds,
    );
    assert(spec_pairs(spec_written(span), 0) == Some(
        spec_number(span.weeks) * 604_800_000 + in_days,
    ));
}

/// DL-1. What is counted as digits is digits.
proof fn lemma_counted_digits(text: Seq<u8>)
    ensures
        spec_digits(text) <= text.len(),
        spec_all_digits(text.take(spec_digits(text) as int)),
    decreases text.len(),
{
    if text.len() > 0 && spec_digit(text[0]) {
        lemma_counted_digits(text.drop_first());
        let count = spec_digits(text) as int;
        assert forall|i: int| 0 <= i < count implies spec_digit(#[trigger] text.take(count)[i]) by {
            if i > 0 {
                assert(text.drop_first().take(count - 1)[i - 1] == text[i]);
            }
        }
    }
}

/// DL-1 and DL-2. What the first digits write is no more than all of them do.
proof fn lemma_number_grows(digits: Seq<u8>, n: int)
    requires
        0 <= n <= digits.len(),
    ensures
        spec_number(digits.take(n)) <= spec_number(digits),
    decreases digits.len(),
{
    if n == digits.len() {
        assert(digits.take(n) =~= digits);
    } else {
        lemma_number_grows(digits.drop_last(), n);
        assert(digits.drop_last().take(n) =~= digits.take(n));
    }
}

/// DL-1. A text whose first number is too large for 64 bits is no span, or a
/// longer one than they hold.
proof fn lemma_too_long(text: Seq<u8>, from: int)
    requires
        spec_number(text.take(spec_digits(text) as int)) > u64::MAX,
    ensures
        spec_pairs(text, from) matches Some(ms) ==> ms > u64::MAX,
{
    if spec_pairs(text, from) is Some && text.len() > 0 {
        let number = spec_number(text.take(spec_digits(text) as int));
        let ms = (spec_unit(text[spec_digits(text) as int])->0).1;
        assert(number * ms >= number) by (nonlinear_arith)
            requires
                ms >= 1,
        ;
    }
}

/// The numbers of a span with another one put in the place of a unit.
spec fn spec_put(digits: Seq<u8>, unit: int, rest: Written) -> Written {
    if unit == 0 {
        Written { weeks: digits, ..rest }
    } else if unit == 1 {
        Written { days: digits, ..rest }
    } else if unit == 2 {
        Written { hours: digits, ..rest }
    } else if unit == 3 {
        Written { minutes: digits, ..rest }
    } else {
        Written { seconds: digits, ..rest }
    }
}

/// The letters of the five units.
spec fn spec_letter(unit: int) -> u8 {
    if unit == 0 {
        b'w'
    } else if unit == 1 {
        b'd'
    } else if unit == 2 {
        b'h'
    } else if unit == 3 {
        b'm'
    } else {
        b's'
    }
}

/// DL-1. A number that is put before shorter units is written in front of them.
proof fn lemma_put_before(digits: Seq<u8>, unit: int, rest: Written)
    requires
        0 <= unit <= 4,
        digits.len() > 0,
        rest.weeks.len() == 0,
        unit > 0 ==> rest.days.len() == 0,
        unit > 1 ==> rest.hours.len() == 0,
        unit > 2 ==> rest.minutes.len() == 0,
        unit > 3 ==> rest.seconds.len() == 0,
    ensures
        spec_written(spec_put(digits, unit, rest)) == digits.push(spec_letter(unit)) + spec_written(
            rest,
        ),
{
    let days = spec_pair(rest.days, b'd');
    let hours = spec_pair(rest.hours, b'h');
    let minutes = spec_pair(rest.minutes, b'm');
    let seconds = spec_pair(rest.seconds, b's');
    let written = spec_written(spec_put(digits, unit, rest));
    let first = digits.push(spec_letter(unit));
    let behind = spec_written(rest);
    if unit == 0 {
        assert(behind =~= days + hours + minutes + seconds);
        assert(written =~= first + (days + hours + minutes + seconds));
    } else if unit == 1 {
        assert(behind =~= hours + minutes + seconds);
        assert(written =~= first + (hours + minutes + seconds));
    } else if unit == 2 {
        assert(behind =~= minutes + seconds);
        assert(written =~= first + (minutes + seconds));
    } else if unit == 3 {
        assert(behind =~= seconds);
        assert(written =~= first + seconds);
    } else {
        assert(behind =~= Seq::<u8>::empty());
        assert(written =~= first);
        assert(first + behind =~= first);
    }
}

/// DL-1. The numbers that a text of pairs was written from; those of the units
/// before the `from`th are left out.
proof fn lemma_read_back(text: Seq<u8>, from: int) -> (span: Written)
    requires
        spec_pairs(text, from) is Some,
    ensures
        spec_in_digits(span),
        text == spec_written(span),
        from > 0 ==> span.weeks.len() == 0,
        from > 1 ==> span.days.len() == 0,
        from > 2 ==> span.hours.len() == 0,
        from > 3 ==> span.minutes.len() == 0,
        from > 4 ==> span.seconds.len() == 0,
    decreases text.len(),
{
    if text.len() == 0 {
        let nothing = Seq::<u8>::empty();
        let span = Written {
            weeks: nothing,
            days: nothing,
            hours: nothing,
            minutes: nothing,
            seconds: nothing,
        };
        assert(text =~= spec_written(span));
        span
    } else {
        lemma_counted_digits(text);
        let count = spec_digits(text) as int;
        let digits = text.take(count);
        let unit = (spec_unit(text[count])->0).0;
        let rest = lemma_read_back(text.skip(count + 1), unit + 1);
        assert(text =~= digits.push(text[count]) + text.skip(count + 1));
        lemma_put_before(digits, unit, rest);
        spec_put(digits, unit, rest)
    }
}

/// DL-1. And nothing else is a span.
pub proof fn lemma_dl1_nothing_else_is_a_span(text: Seq<u8>)
    requires
        spec_span(text) is Some,
    ensures
        exists|span: Written| spec_in_digits(span) && text == #[trigger] spec_written(span),
{
    let span = lemma_read_back(text, 0);
    assert(text == spec_written(span));
}

/// DL-1, in values: D467's examples, and what is no span.
pub proof fn lemma_dl1_spans_in_values()
    ensures
// `30s`, `5m`, `2h`, `1d`, `1w`.

        spec_span(seq![b'3', b'0', b's']) == Some(30_000u64),
        spec_span(seq![b'5', b'm']) == Some(300_000u64),
        spec_span(seq![b'2', b'h']) == Some(7_200_000u64),
        spec_span(seq![b'1', b'd']) == Some(86_400_000u64),
        spec_span(seq![b'1', b'w']) == Some(604_800_000u64),
        // `1d12h`, and `90m`, which is more than the next unit.
        spec_span(seq![b'1', b'd', b'1', b'2', b'h']) == Some(129_600_000u64),
        spec_span(seq![b'9', b'0', b'm']) == Some(5_400_000u64),
        // Nothing, `5`, `d`, `0s`.
        spec_span(Seq::empty()) is None,
        spec_span(seq![b'5']) is None,
        spec_span(seq![b'd']) is None,
        spec_span(seq![b'0', b's']) is None,
        // `2h1d`, `1h1h`, `1d12`, `1 d`, `-1d`, `1D`.
        spec_span(seq![b'2', b'h', b'1', b'd']) is None,
        spec_span(seq![b'1', b'h', b'1', b'h']) is None,
        spec_span(seq![b'1', b'd', b'1', b'2']) is None,
        spec_span(seq![b'1', b' ', b'd']) is None,
        spec_span(seq![b'-', b'1', b'd']) is None,
        spec_span(seq![b'1', b'D']) is None,
{
    assert(spec_span(seq![b'3', b'0', b's']) == Some(30_000u64)) by (compute_only);
    assert(spec_span(seq![b'5', b'm']) == Some(300_000u64)) by (compute_only);
    assert(spec_span(seq![b'2', b'h']) == Some(7_200_000u64)) by (compute_only);
    assert(spec_span(seq![b'1', b'd']) == Some(86_400_000u64)) by (compute_only);
    assert(spec_span(seq![b'1', b'w']) == Some(604_800_000u64)) by (compute_only);
    assert(spec_span(seq![b'1', b'd', b'1', b'2', b'h']) == Some(129_600_000u64)) by (compute_only);
    assert(spec_span(seq![b'9', b'0', b'm']) == Some(5_400_000u64)) by (compute_only);
    assert(spec_span(Seq::empty()) is None) by (compute_only);
    assert(spec_span(seq![b'5']) is None) by (compute_only);
    assert(spec_span(seq![b'd']) is None) by (compute_only);
    assert(spec_span(seq![b'0', b's']) is None) by (compute_only);
    assert(spec_span(seq![b'2', b'h', b'1', b'd']) is None) by (compute_only);
    assert(spec_span(seq![b'1', b'h', b'1', b'h']) is None) by (compute_only);
    assert(spec_span(seq![b'1', b'd', b'1', b'2']) is None) by (compute_only);
    assert(spec_span(seq![b'1', b' ', b'd']) is None) by (compute_only);
    assert(spec_span(seq![b'-', b'1', b'd']) is None) by (compute_only);
    assert(spec_span(seq![b'1', b'D']) is None) by (compute_only);
}

/// DL-2, in values: `20`, `007`, and `0`, nothing, `-1`, `+1`, `1h`, and the
/// first number that is too large, 18446744073709551616.
pub proof fn lemma_dl2_numbers_in_values()
    ensures
        spec_last(seq![b'2', b'0']) == Some(20u64),
        spec_last(seq![b'0', b'0', b'7']) == Some(7u64),
        spec_last(seq![b'0']) is None,
        spec_last(Seq::empty()) is None,
        spec_last(seq![b'-', b'1']) is None,
        spec_last(seq![b'+', b'1']) is None,
        spec_last(seq![b'1', b'h']) is None,
        spec_last(
            seq![
                b'1',
                b'8',
                b'4',
                b'4',
                b'6',
                b'7',
                b'4',
                b'4',
                b'0',
                b'7',
                b'3',
                b'7',
                b'0',
                b'9',
                b'5',
                b'5',
                b'1',
                b'6',
                b'1',
                b'6',
            ],
        ) is None,
        spec_last(
            seq![
                b'1',
                b'8',
                b'4',
                b'4',
                b'6',
                b'7',
                b'4',
                b'4',
                b'0',
                b'7',
                b'3',
                b'7',
                b'0',
                b'9',
                b'5',
                b'5',
                b'1',
                b'6',
                b'1',
                b'5',
            ],
        ) == Some(u64::MAX),
{
    assert(spec_last(seq![b'2', b'0']) == Some(20u64)) by (compute);
    assert(spec_last(seq![b'0', b'0', b'7']) == Some(7u64)) by (compute);
    assert(spec_last(seq![b'0']) is None) by (compute);
    assert(spec_last(Seq::empty()) is None) by (compute);
    assert(spec_last(seq![b'-', b'1']) is None) by (compute);
    assert(spec_last(seq![b'+', b'1']) is None) by (compute);
    assert(spec_last(seq![b'1', b'h']) is None) by (compute);
    assert(spec_last(
        seq![
            b'1',
            b'8',
            b'4',
            b'4',
            b'6',
            b'7',
            b'4',
            b'4',
            b'0',
            b'7',
            b'3',
            b'7',
            b'0',
            b'9',
            b'5',
            b'5',
            b'1',
            b'6',
            b'1',
            b'6',
        ],
    ) is None) by (compute);
    assert(spec_last(
        seq![
            b'1',
            b'8',
            b'4',
            b'4',
            b'6',
            b'7',
            b'4',
            b'4',
            b'0',
            b'7',
            b'3',
            b'7',
            b'0',
            b'9',
            b'5',
            b'5',
            b'1',
            b'6',
            b'1',
            b'5',
        ],
    ) == Some(u64::MAX)) by (compute);
}

/// DL-3, in values: at 100,000, the flags `--past 30s`, `--last 20`, both, a
/// span as long as the clock has run and one of a second more, `--all`, `--all` with either, nothing,
/// and values that cannot be read.
pub proof fn lemma_dl3_ranges_in_values()
    ensures
        ({
            let half = Some(seq![b'3', b'0', b's']);
            let clock = Some(seq![b'1', b'0', b'0', b's']);
            let longer = Some(seq![b'1', b'0', b'1', b's']);
            let twenty = Some(seq![b'2', b'0']);
            let bad = Some(seq![b'x']);
            let none = None::<Seq<u8>>;
            let range = |past: Option<Seq<u8>>, last: Option<Seq<u8>>, all: bool|
                spec_range(past, last, all, 100_000);
            let ok = |since: Option<u64>, last: Option<u64>|
                Ok::<RangeModel, RangeProblem>(RangeModel { since, last });
            let no = |problem: RangeProblem| Err::<RangeModel, RangeProblem>(problem);
            &&& range(half, none, false) == ok(Some(70_000), None)
            &&& range(none, twenty, false) == ok(None, Some(20))
            &&& range(half, twenty, false) == ok(Some(70_000), Some(20))
            &&& range(clock, none, false) == ok(Some(0), None)
            &&& range(longer, none, false) == no(RangeProblem::BadPast)
            &&& range(longer, bad, false) == no(RangeProblem::BadPast)
            &&& range(none, none, true) == ok(None, None)
            &&& range(none, none, false) == no(RangeProblem::Missing)
            &&& range(half, none, true) == no(RangeProblem::Both)
            &&& range(none, twenty, true) == no(RangeProblem::Both)
            &&& range(bad, bad, true) == no(RangeProblem::Both)
            &&& range(bad, none, false) == no(RangeProblem::BadPast)
            &&& range(bad, bad, false) == no(RangeProblem::BadPast)
            &&& range(half, bad, false) == no(RangeProblem::BadLast)
            &&& range(none, bad, false) == no(RangeProblem::BadLast)
        }),
{
    lemma_dl1_spans_in_values();
    lemma_dl2_numbers_in_values();
    assert(spec_span(seq![b'1', b'0', b'0', b's']) == Some(100_000u64)) by (compute_only);
    assert(spec_span(seq![b'1', b'0', b'1', b's']) == Some(101_000u64)) by (compute_only);
    assert(spec_span(seq![b'x']) is None) by (compute_only);
    assert(spec_last(seq![b'x']) is None) by (compute);
}

/// DL-5. A message that the command is about, in literal terms: whose it is,
/// that it is there, when it was sent and what it is.
pub open spec fn spec_message(range: RangeModel, fact: Fact) -> bool {
    &&& fact.named && !fact.state && !fact.deleted
    &&& range.since matches Some(since) ==> fact.at_ms >= since
    &&& fact.sort is Message && fact.typed is None || fact.sort is Message && fact.typed == Some(
        true,
    ) || fact.sort is Other && fact.typed == Some(true)
}

/// DL-5. An edit that the command is about, in literal terms, whenever it was
/// sent.
pub open spec fn spec_edit(fact: Fact) -> bool {
    &&& fact.named && !fact.state && !fact.deleted
    &&& fact.sort is Edit && (fact.typed is None || fact.typed == Some(true))
}

/// DL-5. How many of the first `n` events are messages that the command is
/// about, whatever became of them.
pub open spec fn spec_messages(range: RangeModel, events: Seq<Fact>, n: int) -> nat
    decreases n,
{
    if n <= 0 || n > events.len() {
        0
    } else {
        spec_messages(range, events, n - 1) + if spec_message(range, events[n - 1]) {
            1nat
        } else {
            0nat
        }
    }
}

/// DL-5. How many of the first `n` events a sweep takes.
pub open spec fn spec_taken(range: RangeModel, events: Seq<Fact>, n: int) -> nat
    decreases n,
{
    if n <= 0 || n > events.len() {
        0
    } else {
        spec_taken(range, events, n - 1) + if spec_look_at(range, events, n - 1) is Take {
            1nat
        } else {
            0nat
        }
    }
}

/// DL-6. Whether the 200 events from a place on were all sent before the span.
pub open spec fn spec_old_stretch(range: RangeModel, events: Seq<Fact>, from: int) -> bool {
    range.since matches Some(since) && forall|i: int|
        from <= i < from + 200 ==> (#[trigger] events[i]).at_ms < since
}

/// DL-6. Whether 200 events in a row among the first `n` were all sent before
/// the span.
pub open spec fn spec_aged(range: RangeModel, events: Seq<Fact>, n: int) -> bool {
    exists|from: int| 0 <= from <= n - 200 && #[trigger] spec_old_stretch(range, events, from)
}

/// DL-6. How many of the first `n` events, back from the last of them, were sent
/// before the span.
spec fn spec_old_before(range: RangeModel, events: Seq<Fact>, n: int) -> nat
    decreases n,
{
    if n <= 0 || n > events.len() || !spec_older(range, events[n - 1]) {
        0
    } else {
        1 + spec_old_before(range, events, n - 1)
    }
}

/// DL-6. They are what they are called, and the event before them is in the
/// span.
proof fn lemma_old_before(range: RangeModel, events: Seq<Fact>, n: int)
    requires
        0 <= n <= events.len(),
    ensures
        spec_old_before(range, events, n) <= n,
        forall|i: int|
            n - spec_old_before(range, events, n) <= i < n ==> spec_older(
                range,
                #[trigger] events[i],
            ),
        spec_old_before(range, events, n) < n ==> !spec_older(
            range,
            events[n - spec_old_before(range, events, n) - 1],
        ),
    decreases n,
{
    if n > 0 {
        lemma_old_before(range, events, n - 1);
    }
}

/// DL-6. Two hundred old events in a row stay so when more are read.
proof fn lemma_aged_stays(range: RangeModel, events: Seq<Fact>, n: int, later: int)
    requires
        n <= later,
        spec_aged(range, events, n),
    ensures
        spec_aged(range, events, later),
{
    let from = choose|from: int|
        0 <= from <= n - 200 && #[trigger] spec_old_stretch(range, events, from);
    assert(spec_old_stretch(range, events, from));
}

/// DL-5. No message that counts goes away when more events are read.
proof fn lemma_messages_grow(range: RangeModel, events: Seq<Fact>, n: int, later: int)
    requires
        0 <= n <= later <= events.len(),
    ensures
        spec_messages(range, events, n) <= spec_messages(range, events, later),
    decreases later - n,
{
    if n < later {
        lemma_messages_grow(range, events, n, later - 1);
    }
}

/// DL-5 and DL-6. The state of a sweep after `n` events, by the events alone.
proof fn lemma_state_of_a_run(range: RangeModel, events: Seq<Fact>, n: int)
    requires
        0 <= n <= events.len(),
    ensures
        ({
            let sweep = spec_after(range, events, n);
            let there = spec_messages(range, events, n);
            &&& sweep.range == range
            &&& spec_over(sweep) <==> spec_aged(range, events, n) || (range.last matches Some(last)
                && there >= last)
            &&& !spec_over(sweep) ==> {
                &&& sweep.old == spec_old_before(range, events, n)
                &&& sweep.left == match range.last {
                    Some(last) => Some((last - there) as u64),
                    None => None,
                }
            }
        }),
    decreases n,
{
    if n > 0 {
        lemma_state_of_a_run(range, events, n - 1);
        lemma_messages_grow(range, events, n - 1, n);
        if spec_aged(range, events, n - 1) {
            lemma_aged_stays(range, events, n - 1, n);
        } else {
            lemma_old_before(range, events, n);
            let old = spec_old_before(range, events, n);
            if old >= 200 {
                assert(spec_old_stretch(range, events, n - 200));
            }
            if spec_aged(range, events, n) {
                let from = choose|from: int|
                    0 <= from <= n - 200 && #[trigger] spec_old_stretch(range, events, from);
                assert(from == n - 200);
                if old < 200 {
                    assert(events[n - old - 1].at_ms < range.since->0);
                }
            }
        }
    }
}

/// DL-5. What `--last` asks for changes neither which messages count nor how old
/// an event is.
proof fn lemma_last_changes_no_event(one: RangeModel, other: RangeModel, events: Seq<Fact>, n: int)
    requires
        one.since == other.since,
        0 <= n <= events.len(),
    ensures
        spec_messages(one, events, n) == spec_messages(other, events, n),
        spec_aged(one, events, n) ==> spec_aged(other, events, n),
    decreases n,
{
    if n > 0 {
        lemma_last_changes_no_event(one, other, events, n - 1);
    }
    if spec_aged(one, events, n) {
        let from = choose|from: int|
            0 <= from <= n - 200 && #[trigger] spec_old_stretch(one, events, from);
        assert(spec_old_stretch(other, events, from));
    }
}

/// DL-6. When a run is over, by the events alone: 200 in a row were older than
/// the span, or as many messages as `--last` asked for were there.
pub proof fn lemma_dl6_when_a_run_is_over(range: RangeModel, events: Seq<Fact>, n: int)
    requires
        0 <= n <= events.len(),
    ensures
        spec_over(spec_after(range, events, n)) <==> {
            ||| spec_aged(range, events, n)
            ||| range.last matches Some(last) && spec_messages(range, events, n) >= last
        },
{
    lemma_state_of_a_run(range, events, n);
}

/// DL-6. `--all` never ends by itself, and `--last` alone not by the age of what
/// it meets.
pub proof fn lemma_dl6_all_never_ends(events: Seq<Fact>, n: int, last: u64)
    requires
        0 <= n <= events.len(),
    ensures
        ({
            let all = RangeModel { since: None, last: None };
            let some = RangeModel { since: None, last: Some(last) };
            &&& !spec_over(spec_after(all, events, n))
            &&& spec_over(spec_after(some, events, n)) <==> spec_messages(some, events, n) >= last
        }),
{
    lemma_state_of_a_run(RangeModel { since: None, last: None }, events, n);
    lemma_state_of_a_run(RangeModel { since: None, last: Some(last) }, events, n);
}

/// DL-5. What becomes of each event of a run, by the events alone. A message
/// that the command is about is taken exactly when the run was not over and
/// fewer than `--last` such messages stand before it, so what is taken are the
/// first of them. An edit is never lost while the run was not over: it goes
/// alone exactly when it is in the span and there is no `--last`, and else with
/// its message.
pub proof fn lemma_dl5_what_a_run_takes(range: RangeModel, events: Seq<Fact>, at: int)
    requires
        0 <= at < events.len(),
    ensures
        ({
            let look = spec_look_at(range, events, at);
            let old = range.since matches Some(since) && events[at].at_ms < since;
            let goes_on = !spec_aged(range, events, at) && (range.last matches Some(last)
                ==> spec_messages(range, events, at) < last);
            &&& look is Take <==> spec_message(range, events[at]) && goes_on
            &&& look is Alone <==> spec_edit(events[at]) && range.last is None && !old && goes_on
            &&& look is WithItsMessage <==> spec_edit(events[at]) && (range.last is Some || old)
                && goes_on
        }),
{
    lemma_state_of_a_run(range, events, at);
}

/// DL-5. How many a run takes: every message that the command is about, or as
/// many as `--last` asked for where there are more, unless the age of the events
/// ended it before. Never more than `--last`.
pub proof fn lemma_dl5_as_many_as_asked_for(range: RangeModel, events: Seq<Fact>, n: int)
    requires
        0 <= n <= events.len(),
    ensures
        ({
            let there = spec_messages(range, events, n);
            let taken = spec_taken(range, events, n);
            &&& taken <= there
            &&& range.last matches Some(last) ==> taken <= last
            &&& !spec_aged(range, events, n) ==> taken == match range.last {
                Some(last) => if there < last {
                    there
                } else {
                    last as nat
                },
                None => there,
            }
        }),
    decreases n,
{
    if n > 0 {
        lemma_dl5_as_many_as_asked_for(range, events, n - 1);
        lemma_dl5_what_a_run_takes(range, events, n - 1);
        if spec_aged(range, events, n - 1) {
            lemma_aged_stays(range, events, n - 1, n);
        }
    }
}

/// DL-5. What a larger `--last`, or none, takes begins with what a smaller one
/// takes: everything the smaller one takes is among it, and nothing comes
/// between.
pub proof fn lemma_dl5_a_larger_number_begins_with_the_smaller(
    since: Option<u64>,
    fewer: u64,
    more: Option<u64>,
    events: Seq<Fact>,
    at: int,
    later: int,
)
    requires
        0 <= at < later < events.len(),
        more matches Some(more) ==> fewer <= more,
    ensures
        ({
            let small = |i: int|
                spec_look_at(RangeModel { since, last: Some(fewer) }, events, i) is Take;
            let large = |i: int| spec_look_at(RangeModel { since, last: more }, events, i) is Take;
            &&& small(at) ==> large(at)
            &&& small(later) ==> large(later)
            &&& large(at) && small(later) ==> small(at)
        }),
{
    let small = RangeModel { since, last: Some(fewer) };
    let large = RangeModel { since, last: more };
    lemma_dl5_what_a_run_takes(small, events, at);
    lemma_dl5_what_a_run_takes(large, events, at);
    lemma_dl5_what_a_run_takes(small, events, later);
    lemma_dl5_what_a_run_takes(large, events, later);
    lemma_last_changes_no_event(large, small, events, at);
    lemma_last_changes_no_event(large, small, events, later);
    lemma_messages_grow(small, events, at, later);
    if spec_aged(small, events, at) {
        lemma_aged_stays(small, events, at, later);
    }
}

/// DL-4. What no run ever touches, whatever it was begun with and whatever it met
/// before: an event of somebody who is not named, a setting of the room, what is
/// deleted already, what was sent before the span and is no edit, and what is of
/// another type than those named.
pub proof fn lemma_dl4_what_is_never_touched(range: RangeModel, events: Seq<Fact>, at: int)
    requires
        0 <= at < events.len(),
        ({
            let fact = events[at];
            ||| !fact.named
            ||| fact.state
            ||| fact.deleted
            ||| !(fact.sort is Edit) && (range.since matches Some(since) && fact.at_ms < since)
            ||| fact.typed == Some(false)
            ||| fact.typed is None && fact.sort is Other
        }),
    ensures
        spec_look_at(range, events, at) is Skip,
{
    lemma_state_of_a_run(range, events, at);
}

/// An event of somebody named, for the values below.
pub open spec fn spec_sent(sort: Sort, at_ms: u64) -> Fact {
    Fact { named: true, state: false, deleted: false, sort, typed: None, at_ms }
}

/// DL-5, in values: `--last 2` over an edit, a message, somebody else's, a
/// reaction, a deleted message, and two more messages. The edit waits for its
/// message, the first two messages are taken, and the run ends with the second.
pub proof fn lemma_dl5_the_last_two_in_values()
    ensures
        ({
            let range = RangeModel { since: None, last: Some(2) };
            let events = seq![
                spec_sent(Sort::Edit, 90),
                spec_sent(Sort::Message, 80),
                Fact { named: false, ..spec_sent(Sort::Message, 70) },
                spec_sent(Sort::Other, 60),
                Fact { deleted: true, ..spec_sent(Sort::Message, 50) },
                spec_sent(Sort::Message, 40),
                spec_sent(Sort::Message, 30),
            ];
            &&& spec_look_at(range, events, 0) is WithItsMessage
            &&& spec_look_at(range, events, 1) is Take
            &&& spec_look_at(range, events, 2) is Skip
            &&& spec_look_at(range, events, 3) is Skip
            &&& spec_look_at(range, events, 4) is Skip
            &&& !spec_over(spec_after(range, events, 5))
            &&& spec_look_at(range, events, 5) is Take
            &&& spec_over(spec_after(range, events, 6))
            &&& spec_look_at(range, events, 6) is Skip
        }),
{
    reveal_with_fuel(spec_after, 8);
}

/// DL-4, in values: a span from 1,000 on, without `--last`. An edit goes alone,
/// the first millisecond is in the span and the one before is not, an edit from
/// before the span goes with its message, what is dated back does not end the run, and a setting of the room is never touched.
pub proof fn lemma_dl4_a_span_in_values()
    ensures
        ({
            let range = RangeModel { since: Some(1_000), last: None };
            let events = seq![
                spec_sent(Sort::Edit, 5_000),
                spec_sent(Sort::Message, 0),
                spec_sent(Sort::Message, 1_000),
                spec_sent(Sort::Message, 999),
                spec_sent(Sort::Edit, 999),
                Fact { state: true, ..spec_sent(Sort::Message, 4_000) },
                spec_sent(Sort::Message, 2_000),
            ];
            &&& spec_look_at(range, events, 0) is Alone
            &&& spec_look_at(range, events, 1) is Skip
            &&& spec_look_at(range, events, 2) is Take
            &&& spec_look_at(range, events, 3) is Skip
            &&& spec_look_at(range, events, 4) is WithItsMessage
            &&& spec_look_at(range, events, 5) is Skip
            &&& spec_look_at(range, events, 6) is Take
            &&& !spec_over(spec_after(range, events, 7))
        }),
{
    reveal_with_fuel(spec_after, 8);
}

/// DL-4, in values: `--type`. A reaction of a type that is named is taken and
/// counted as a message is, a message of another type is left, and so is its
/// edit; an edit of a type that is named is still an edit; and a setting of the
/// room is left though its type is named.
pub proof fn lemma_dl4_types_in_values()
    ensures
        ({
            let of = |sort: Sort, wanted: bool| Fact { typed: Some(wanted), ..spec_sent(sort, 50) };
            let look = |last: Option<u64>, fact: Fact|
                spec_look_at(RangeModel { since: None, last }, seq![fact], 0);
            let one = RangeModel { since: None, last: Some(1) };
            &&& look(None, of(Sort::Other, true)) is Take
            &&& look(Some(1), of(Sort::Other, true)) is Take
            &&& spec_over(spec_after(one, seq![of(Sort::Other, true)], 1))
            &&& !spec_over(spec_after(one, seq![of(Sort::Edit, true)], 1))
            &&& look(None, of(Sort::Message, true)) is Take
            &&& look(None, of(Sort::Message, false)) is Skip
            &&& look(None, of(Sort::Edit, false)) is Skip
            &&& look(None, of(Sort::Edit, true)) is Alone
            &&& look(Some(1), of(Sort::Edit, true)) is WithItsMessage
            &&& look(None, Fact { state: true, ..of(Sort::Other, true) }) is Skip
        }),
{
    reveal_with_fuel(spec_after, 3);
}

/// DL-6, in values: 199 events before the span, one in it that somebody else
/// sent, and 200 before it, the last an edit. The one starts the count anew, so
/// the run ends with the last of them and not before; the edit counts as the
/// others do, and still goes with its message.
pub proof fn lemma_dl6_two_hundred_in_values()
    ensures
        ({
            let range = RangeModel { since: Some(1_000), last: None };
            let events = Seq::new(
                401,
                |i: int|
                    if i == 199 {
                        Fact { named: false, ..spec_sent(Sort::Other, 1_000) }
                    } else if i == 399 {
                        spec_sent(Sort::Edit, 999)
                    } else if i == 400 {
                        spec_sent(Sort::Message, 1_000)
                    } else {
                        spec_sent(Sort::Message, 999)
                    },
            );
            &&& !spec_over(spec_after(range, events, 199))
            &&& !spec_over(spec_after(range, events, 200))
            &&& !spec_over(spec_after(range, events, 399))
            &&& spec_look_at(range, events, 399) is WithItsMessage
            &&& spec_over(spec_after(range, events, 400))
            &&& spec_look_at(range, events, 400) is Skip
        }),
{
    let range = RangeModel { since: Some(1_000), last: None };
    let events = Seq::new(
        401,
        |i: int|
            if i == 199 {
                Fact { named: false, ..spec_sent(Sort::Other, 1_000) }
            } else if i == 399 {
                spec_sent(Sort::Edit, 999)
            } else if i == 400 {
                spec_sent(Sort::Message, 1_000)
            } else {
                spec_sent(Sort::Message, 999)
            },
    );

    lemma_state_of_a_run(range, events, 199);
    lemma_state_of_a_run(range, events, 200);
    lemma_state_of_a_run(range, events, 399);
    lemma_state_of_a_run(range, events, 400);
    assert forall|from: int| 0 <= from <= 199 implies !#[trigger] spec_old_stretch(
        range,
        events,
        from,
    ) by {
        if spec_old_stretch(range, events, from) {
            assert(events[199].at_ms < 1_000);
        }
    }
    assert(spec_old_stretch(range, events, 200));
}

/// DL-10. The places are those of what goes, each once and in order.
proof fn lemma_places(found: Seq<Found>, n: int, messages: bool)
    requires
        0 <= n <= found.len() <= usize::MAX,
    ensures
        ({
            let places = spec_places(found, n, messages);
            &&& forall|i: int| 0 <= i < places.len() ==> (#[trigger] places[i]) < n
            &&& forall|at: usize| #[trigger]
                places.contains(at) <==> at < n && spec_goes(found, at as int) && (
                found[at as int].look is Take) == messages
            &&& forall|i: int, j: int|
                0 <= i < j < places.len() ==> (#[trigger] places[i]) < (#[trigger] places[j])
        }),
    decreases n,
{
    if n > 0 {
        lemma_places(found, n - 1, messages);
        let before = spec_places(found, n - 1, messages);
        let places = spec_places(found, n, messages);
        let last = (n - 1) as usize;
        if places != before {
            assert(places[before.len() as int] == last);
            assert forall|at: usize| #[trigger]
                places.contains(at) <==> before.contains(at) || at == last by {
                if before.contains(at) {
                    let i = choose|i: int| 0 <= i < before.len() && before[i] == at;
                    assert(places[i] == at);
                }
            }
        }
    }
}

/// DL-10. The list in plain terms.
proof fn lemma_listed(found: Seq<Found>)
    requires
        found.len() <= usize::MAX,
    ensures
        ({
            let list = spec_listed(found);
            &&& forall|i: int| 0 <= i < list.len() ==> (#[trigger] list[i]) < found.len()
            &&& forall|at: usize| #[trigger]
                list.contains(at) <==> at < found.len() && spec_goes(found, at as int)
            &&& forall|i: int, j: int|
                0 <= i < j < list.len() ==> {
                    let one = found[(#[trigger] list[i]) as int].look is Take;
                    let other = found[(#[trigger] list[j]) as int].look is Take;
                    one && !other || one == other && list[i] < list[j]
                }
        }),
{
    let len = found.len() as int;
    let list = spec_listed(found);
    let messages = spec_places(found, len, true);
    let edits = spec_places(found, len, false);
    lemma_places(found, len, true);
    lemma_places(found, len, false);
    assert forall|i: int| 0 <= i < list.len() implies if i < messages.len() {
        #[trigger] list[i] == messages[i] && messages.contains(list[i])
    } else {
        list[i] == edits[i - messages.len()] && edits.contains(list[i])
    } by {}
    assert forall|at: usize| #[trigger]
        list.contains(at) <==> messages.contains(at) || edits.contains(at) by {
        if messages.contains(at) {
            assert(list[messages.index_of(at)] == at);
        }
        if edits.contains(at) {
            assert(list[messages.len() + edits.index_of(at)] == at);
        }
    }
}

/// What a sweep found, for the values below.
pub open spec fn spec_found(key: u64, of: Option<u64>, look: Look) -> Found {
    Found { key, of, look }
}

/// DL-10, in values: an edit found before its message, one that goes alone, a
/// message, an edit of it found behind it, an edit of a message that was left,
/// one of an edit, one of nothing known, and what was skipped though its message
/// is taken. The messages stand first, and what is behind them is in the order
/// it was found.
pub proof fn lemma_dl10_a_list_in_values()
    ensures
        ({
            let found = seq![
                spec_found(10, Some(12), Look::WithItsMessage),
                spec_found(11, Some(99), Look::Alone),
                spec_found(12, None, Look::Take),
                spec_found(13, Some(12), Look::WithItsMessage),
                spec_found(14, Some(15), Look::WithItsMessage),
                spec_found(15, None, Look::Skip),
                spec_found(16, Some(11), Look::WithItsMessage),
                spec_found(17, None, Look::WithItsMessage),
                spec_found(18, Some(12), Look::Skip),
                spec_found(19, None, Look::Take),
            ];
            &&& spec_listed(found) == seq![2usize, 9usize, 0usize, 1usize, 3usize]
            &&& spec_listed(Seq::empty()) == Seq::<usize>::empty()
        }),
{
    let found = seq![
        spec_found(10, Some(12), Look::WithItsMessage),
        spec_found(11, Some(99), Look::Alone),
        spec_found(12, None, Look::Take),
        spec_found(13, Some(12), Look::WithItsMessage),
        spec_found(14, Some(15), Look::WithItsMessage),
        spec_found(15, None, Look::Skip),
        spec_found(16, Some(11), Look::WithItsMessage),
        spec_found(17, None, Look::WithItsMessage),
        spec_found(18, Some(12), Look::Skip),
        spec_found(19, None, Look::Take),
    ];
    assert(found[2].look is Take && found[2].key == 12);
    reveal_with_fuel(spec_places, 11);
    assert(spec_listed(found) =~= seq![2usize, 9usize, 0usize, 1usize, 3usize]);
    assert(spec_listed(Seq::empty()) =~= Seq::<usize>::empty());
}

/// DL-7, in values, for the message at the third place: another's message is
/// deleted by the right over other people's alone, one's own by the right over
/// one's own alone; `--yes` and an agreement to a list of three each do, and
/// neither undoes a refusal; an agreement to a list of two, or of none, does not
/// reach it, but `--yes` does; and what is gone is said to be gone though the
/// account may not delete it either.
pub proof fn lemma_dl7_deletions_in_values()
    ensures
        ({
            let step = |
                own: bool,
                may_own: bool,
                may_others: bool,
                agreed: Option<usize>,
                yes: bool,
            |
                spec_delete_step(
                    2,
                    DeleteFacts {
                        own,
                        deletable: true,
                        may_redact_own: may_own,
                        may_redact_others: may_others,
                        agreed,
                        yes,
                    },
                );
            let gone = DeleteFacts {
                own: true,
                deletable: false,
                may_redact_own: false,
                may_redact_others: false,
                agreed: Some(3),
                yes: true,
            };
            let refused = DeleteStepModel::Refuse(DeleteRefusal::NotAllowed);
            &&& step(false, false, true, Some(3), false) == DeleteStepModel::Do(2)
            &&& step(false, false, true, None, true) == DeleteStepModel::Do(2)
            &&& step(false, false, true, None, false) is Ask
            &&& step(false, false, true, Some(2), false) is Ask
            &&& step(false, false, true, Some(0), false) is Ask
            &&& step(false, false, true, Some(2), true) == DeleteStepModel::Do(2)
            &&& step(false, true, false, Some(3), true) == refused
            &&& step(true, true, false, Some(3), false) == DeleteStepModel::Do(2)
            &&& step(true, false, true, Some(3), true) == refused
            &&& step(true, false, true, None, false) == refused
            &&& spec_delete_step(2, gone) == DeleteStepModel::Refuse(DeleteRefusal::Gone)
        }),
{
}

/// DL-8. What a permit stands for, in literal terms: the message was there, the
/// right that fits its sender was, and the user agreed to a list that had this
/// place or gave `--yes`.
pub proof fn lemma_dl8_what_a_permit_stands_for(at: usize, facts: DeleteFacts, place: usize)
    requires
        spec_delete_step(at, facts) == DeleteStepModel::Do(place),
    ensures
        place == at,
        facts.deletable,
        facts.own ==> facts.may_redact_own,
        !facts.own ==> facts.may_redact_others,
        facts.yes || facts.agreed is Some && place < facts.agreed->0,
{
}

} // verus!
