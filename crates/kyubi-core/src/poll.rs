// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The poll tally: which responses to a poll count, and for which answers.
//!
//! Component 26 of [verification.md](../../../docs/verification.md),
//! properties PL-1 to PL-25. The rules are MSC3381's (read 2026-12-03 from
//! the proposal's text on the `main` branch of matrix-spec-proposals), in the
//! reading of ruma-events 0.36.0's `compile_poll_results`, which matrix-sdk
//! 0.20 uses for the polls it aggregates itself:
//!
//! - a poll is closed by the earliest end event, by timestamp, whose sender
//!   is the poll's creator or may redact other users' events;
//! - once closed, only responses sent on or before that timestamp count;
//! - of one user's responses that count, the latest by timestamp decides,
//!   even when it is spoiled, and of two with one timestamp the one given
//!   first;
//! - a response that names an answer the poll does not have is spoiled, and
//!   its sender has no vote;
//! - otherwise the first `max_selections` selections are the vote, and an
//!   answer named twice counts once;
//! - a poll has at most 20 answers, the first 20 it lists.
//!
//! The polls module keeps the related events of a poll, converts each to a
//! [`PollEnd`] or a [`PollResponse`], and asks [`tally`] (D15). Users and
//! answers are the shell's interned keys, never a Matrix identifier or an
//! answer's text.
//!
//! Two decisions about what an account sends are here too: [`next_ballot`],
//! the ballot to send when the user toggles one answer (PL-13 to PL-16),
//! and [`check_poll_draft`], whether a drafted poll can be sent (PL-17).
//! The second reads the question and the answers as text, to tell a blank
//! one, and keeps none of it.
//!
//! [`vote_ballot`] is the whole of a vote (D67, PL-18 and PL-19): whether
//! the account can vote at all, which waits for the poll's related events
//! to be back-filled and is refused when that failed, and the ballot the
//! toggle starts from, which is the account's own response that is still
//! on its way where there is one, and what the tally counts otherwise.
//!
//! [`BackfillWatch`], in the `retry` module, says when the actor asks for
//! a failed back-fill again and how often (PL-20 to PL-28).
//!
//! [`PollForm`], in the `form` module, is the form in which a poll is
//! written (component 181, PO-1 to PO-10).
use vstd::prelude::*;

mod form;
mod retry;

pub use form::{PollField, PollForm, PollFormModel};
pub use retry::{
    BACKFILL_FIRST_WAIT_SECS, BACKFILL_RETRIES, BackfillEvent, BackfillModel, BackfillStep,
    BackfillWatch, RetryWait, ReturnWait, sync_returned,
};

verus! {

/// PL-10. The answers a poll has: the first 20 it lists.
pub closed spec fn spec_answers(listed: Seq<u64>) -> Seq<u64> {
    if listed.len() <= 20 {
        listed
    } else {
        listed.take(20)
    }
}

/// PL-1. Whether a user may end a poll: its creator, and anyone who may
/// redact other users' events in the room.
pub closed spec fn spec_may_end(creator: u64, sender: u64, can_redact: bool) -> bool {
    sender == creator || can_redact
}

/// PL-2. The earliest timestamp among the valid ends of the first `n` end
/// events, if one of them is valid.
pub closed spec fn spec_close_upto(creator: u64, ends: Seq<PollEnd>, n: nat) -> Option<u64>
    recommends
        n <= ends.len(),
    decreases n,
{
    if n == 0 {
        None
    } else {
        let before = spec_close_upto(creator, ends, (n - 1) as nat);
        let end = ends[n - 1];
        if !spec_may_end(creator, end.sender, end.can_redact) {
            before
        } else if before matches Some(earliest) && earliest <= end.ts {
            before
        } else {
            Some(end.ts)
        }
    }
}

/// PL-2. When a poll closed: the timestamp of the earliest valid end event,
/// or `None` while no valid end event is known.
pub closed spec fn spec_closed_at(creator: u64, ends: Seq<PollEnd>) -> Option<u64> {
    spec_close_upto(creator, ends, ends.len())
}

/// PL-3. Whether a response sent at `ts` is in time: the poll is open, or it
/// closed at `ts` or later.
pub closed spec fn spec_in_time(closed_at: Option<u64>, ts: u64) -> bool {
    closed_at matches Some(end) ==> ts <= end
}

/// PL-4. Whether response `other` takes the vote from response `this`: it is
/// another response of the same user, in time, and either later by timestamp
/// or of the same timestamp and given first.
pub closed spec fn spec_supersedes(
    responses: Seq<PollResponse>,
    closed_at: Option<u64>,
    other: int,
    this: int,
) -> bool {
    &&& other != this
    &&& responses[other].sender == responses[this].sender
    &&& spec_in_time(closed_at, responses[other].ts)
    &&& (responses[other].ts > responses[this].ts || (responses[other].ts == responses[this].ts
        && other < this))
}

/// PL-4. Whether response `i` decides its sender's vote: it is in time and no
/// other response takes the vote from it.
pub closed spec fn spec_decides(
    responses: Seq<PollResponse>,
    closed_at: Option<u64>,
    i: int,
) -> bool {
    &&& 0 <= i < responses.len()
    &&& spec_in_time(closed_at, responses[i].ts)
    &&& forall|j: int|
        0 <= j < responses.len() ==> !#[trigger] spec_supersedes(responses, closed_at, j, i)
}

/// PL-5. Whether a response's selections are spoiled: one of them, anywhere
/// in the list, names no answer of the poll.
pub closed spec fn spec_spoiled(answers: Seq<u64>, selections: Seq<u64>) -> bool {
    exists|k: int| 0 <= k < selections.len() && !answers.contains(#[trigger] selections[k])
}

/// PL-5, PL-6. The ballot a response's selections make: nothing when they
/// are spoiled, and otherwise the first `max_selections` of them.
pub closed spec fn spec_ballot(answers: Seq<u64>, max_selections: u64, selections: Seq<u64>) -> Seq<
    u64,
> {
    if spec_spoiled(answers, selections) {
        Seq::empty()
    } else if selections.len() <= max_selections {
        selections
    } else {
        selections.take(max_selections as int)
    }
}

/// PL-7. Whether response `i` counts for the answer `key`: it decides its
/// sender's vote and its ballot names the answer.
pub closed spec fn spec_counts_for(
    answers: Seq<u64>,
    max_selections: u64,
    responses: Seq<PollResponse>,
    closed_at: Option<u64>,
    i: int,
    key: u64,
) -> bool {
    spec_decides(responses, closed_at, i) && spec_ballot(
        answers,
        max_selections,
        responses[i].selections@,
    ).contains(key)
}

/// PL-7. The users whose vote counts for the answer `key`, among the first
/// `n` responses, in the order of the responses.
pub closed spec fn spec_votes_upto(
    answers: Seq<u64>,
    max_selections: u64,
    responses: Seq<PollResponse>,
    closed_at: Option<u64>,
    key: u64,
    n: nat,
) -> Seq<u64>
    recommends
        n <= responses.len(),
    decreases n,
{
    if n == 0 {
        Seq::empty()
    } else {
        let before = spec_votes_upto(
            answers,
            max_selections,
            responses,
            closed_at,
            key,
            (n - 1) as nat,
        );
        if spec_counts_for(answers, max_selections, responses, closed_at, n - 1, key) {
            before.push(responses[n - 1].sender)
        } else {
            before
        }
    }
}

/// PL-7. The users whose vote counts for the answer `key`.
pub closed spec fn spec_votes(
    answers: Seq<u64>,
    max_selections: u64,
    responses: Seq<PollResponse>,
    closed_at: Option<u64>,
    key: u64,
) -> Seq<u64> {
    spec_votes_upto(answers, max_selections, responses, closed_at, key, responses.len())
}

/// PL-8. Whether response `i` makes its sender a voter: it decides the
/// sender's vote and its ballot is not empty.
pub closed spec fn spec_votes_at_all(
    answers: Seq<u64>,
    max_selections: u64,
    responses: Seq<PollResponse>,
    closed_at: Option<u64>,
    i: int,
) -> bool {
    spec_decides(responses, closed_at, i) && spec_ballot(
        answers,
        max_selections,
        responses[i].selections@,
    ).len() > 0
}

/// PL-8. The voters among the senders of the first `n` responses, in the
/// order of the responses.
pub closed spec fn spec_voters_upto(
    answers: Seq<u64>,
    max_selections: u64,
    responses: Seq<PollResponse>,
    closed_at: Option<u64>,
    n: nat,
) -> Seq<u64>
    recommends
        n <= responses.len(),
    decreases n,
{
    if n == 0 {
        Seq::empty()
    } else {
        let before = spec_voters_upto(
            answers,
            max_selections,
            responses,
            closed_at,
            (n - 1) as nat,
        );
        if spec_votes_at_all(answers, max_selections, responses, closed_at, n - 1) {
            before.push(responses[n - 1].sender)
        } else {
            before
        }
    }
}

/// PL-8. The voters: the users whose vote counts for at least one answer.
pub closed spec fn spec_voters(
    answers: Seq<u64>,
    max_selections: u64,
    responses: Seq<PollResponse>,
    closed_at: Option<u64>,
) -> Seq<u64> {
    spec_voters_upto(answers, max_selections, responses, closed_at, responses.len())
}

/// PL-11. Whether a poll's results are shown: always once it is closed, and
/// before that only for a disclosed poll. A kind kyubi does not know is
/// undisclosed.
pub closed spec fn spec_results_visible(kind: PollKind, closed: bool) -> bool {
    closed || kind is Disclosed
}

/// PL-13. The ballot an account holds, read from the first `n` of the
/// selections the tally counts for it: those that name an answer of the
/// poll, each once, in their order, up to `max_selections`.
pub closed spec fn spec_held_upto(
    answers: Seq<u64>,
    max_selections: u64,
    counted: Seq<u64>,
    n: nat,
) -> Seq<u64>
    recommends
        n <= counted.len(),
    decreases n,
{
    if n == 0 {
        Seq::empty()
    } else {
        let before = spec_held_upto(answers, max_selections, counted, (n - 1) as nat);
        let key = counted[n - 1];
        if answers.contains(key) && !before.contains(key) && before.len() < max_selections {
            before.push(key)
        } else {
            before
        }
    }
}

/// PL-13. The ballot an account holds: its counted selections that name an
/// answer of the poll, each once, in their order, up to `max_selections`.
pub closed spec fn spec_held(answers: Seq<u64>, max_selections: u64, counted: Seq<u64>) -> Seq<
    u64,
> {
    spec_held_upto(answers, max_selections, counted, counted.len())
}

/// PL-14. The first `n` entries of a ballot without the answer `answer`, in
/// their order.
pub closed spec fn spec_without_upto(ballot: Seq<u64>, answer: u64, n: nat) -> Seq<u64>
    recommends
        n <= ballot.len(),
    decreases n,
{
    if n == 0 {
        Seq::empty()
    } else {
        let before = spec_without_upto(ballot, answer, (n - 1) as nat);
        if ballot[n - 1] == answer {
            before
        } else {
            before.push(ballot[n - 1])
        }
    }
}

/// PL-14. A ballot without the answer `answer`.
pub closed spec fn spec_without(ballot: Seq<u64>, answer: u64) -> Seq<u64> {
    spec_without_upto(ballot, answer, ballot.len())
}

/// PL-13 to PL-15. The ballot an account sends when it toggles `answer`, or
/// why it sends none. A closed poll takes no vote, and neither does an
/// answer the poll does not have. An answer the account holds is taken out
/// of its ballot. Otherwise the answer is put in: in a poll of one selection
/// it replaces the ballot, and in any other it is added at the end unless
/// the ballot is full.
pub closed spec fn spec_next_ballot(
    answers: Seq<u64>,
    max_selections: u64,
    closed: bool,
    counted: Seq<u64>,
    answer: u64,
) -> Result<Seq<u64>, BallotRefusal> {
    let held = spec_held(answers, max_selections, counted);
    if closed {
        Err(BallotRefusal::Closed)
    } else if !answers.contains(answer) {
        Err(BallotRefusal::UnknownAnswer)
    } else if held.contains(answer) {
        Ok(spec_without(held, answer))
    } else if max_selections == 1 {
        Ok(seq![answer])
    } else if held.len() >= max_selections {
        Err(BallotRefusal::Full)
    } else {
        Ok(held.push(answer))
    }
}

/// PL-19. The answers the tally counts a user for, among the poll's first
/// `n` answers, in the poll's order.
pub closed spec fn spec_counted_upto(
    answers: Seq<u64>,
    max_selections: u64,
    responses: Seq<PollResponse>,
    closed_at: Option<u64>,
    user: u64,
    n: nat,
) -> Seq<u64>
    recommends
        n <= answers.len(),
    decreases n,
{
    if n == 0 {
        Seq::empty()
    } else {
        let before = spec_counted_upto(
            answers,
            max_selections,
            responses,
            closed_at,
            user,
            (n - 1) as nat,
        );
        if spec_votes(answers, max_selections, responses, closed_at, answers[n - 1]).contains(
            user,
        ) {
            before.push(answers[n - 1])
        } else {
            before
        }
    }
}

/// PL-19. The answers the tally counts a user for, in the poll's order.
pub closed spec fn spec_counted(
    answers: Seq<u64>,
    max_selections: u64,
    responses: Seq<PollResponse>,
    closed_at: Option<u64>,
    user: u64,
) -> Seq<u64> {
    spec_counted_upto(answers, max_selections, responses, closed_at, user, answers.len())
}

/// PL-19. The ballot a vote starts from: the selections of the account's
/// own response queued last, where one is still on its way, and otherwise
/// the answers the tally counts the account for.
pub closed spec fn spec_vote_start(counted: Seq<u64>, queued: Seq<Vec<u64>>) -> Seq<u64> {
    if queued.len() > 0 {
        queued.last()@
    } else {
        counted
    }
}

/// PL-18, PL-19. The ballot an account sends when it toggles `answer`, or
/// why it sends none. While the poll's related events are still being
/// back-filled, and after the back-fill failed, nothing is sent and nothing
/// else is read. Otherwise the toggle is `spec_next_ballot`'s over the
/// ballot the vote starts from, for the poll as the events held close it.
pub closed spec fn spec_vote_ballot(
    answers: Seq<u64>,
    max_selections: u64,
    creator: u64,
    ends: Seq<PollEnd>,
    responses: Seq<PollResponse>,
    own: u64,
    backfill: Backfill,
    queued: Seq<Vec<u64>>,
    answer: u64,
) -> Result<Seq<u64>, VoteRefusal> {
    match backfill {
        Backfill::Loading => Err(VoteRefusal::Loading),
        Backfill::Failed => Err(VoteRefusal::Incomplete),
        Backfill::Complete => {
            let closed_at = spec_closed_at(creator, ends);
            let start = spec_vote_start(
                spec_counted(answers, max_selections, responses, closed_at, own),
                queued,
            );
            match spec_next_ballot(answers, max_selections, closed_at is Some, start, answer) {
                Ok(ballot) => Ok(ballot),
                Err(refusal) => Err(VoteRefusal::Ballot(refusal)),
            }
        },
    }
}

/// PL-17. Whether a byte is blank: a space, a tab, a line feed or a carriage
/// return.
pub closed spec fn spec_blank_byte(byte: u8) -> bool {
    byte == 0x20 || byte == 0x09 || byte == 0x0A || byte == 0x0D
}

/// PL-17. Whether a text, given as its UTF-8 bytes, is blank: empty, or
/// nothing but blank bytes.
pub closed spec fn spec_blank(text: Seq<u8>) -> bool {
    forall|i: int| 0 <= i < text.len() ==> spec_blank_byte(#[trigger] text[i])
}

/// The UTF-8 bytes of each text of a list.
pub closed spec fn spec_texts(list: Seq<String>) -> Seq<Seq<u8>> {
    list.map_values(|text: String| vstd::utf8::encode_utf8(text@))
}

/// PL-17. What keeps a drafted poll from being sent: the first of the
/// conditions that fails, in the order of [`DraftFault`]'s variants, or
/// `None` when the draft can be sent. A poll needs a question, 1 to 20
/// answers none of which is blank, and a number of selections from 1 to the
/// number of its answers.
pub closed spec fn spec_draft_fault(
    question: Seq<u8>,
    answers: Seq<Seq<u8>>,
    max_selections: u64,
) -> Option<DraftFault> {
    if spec_blank(question) {
        Some(DraftFault::NoQuestion)
    } else if answers.len() == 0 {
        Some(DraftFault::NoAnswers)
    } else if answers.len() > MAX_ANSWERS {
        Some(DraftFault::TooManyAnswers)
    } else if exists|i: int| 0 <= i < answers.len() && spec_blank(#[trigger] answers[i]) {
        Some(DraftFault::BlankAnswer)
    } else if max_selections == 0 {
        Some(DraftFault::NoSelections)
    } else if max_selections > answers.len() {
        Some(DraftFault::TooManySelections)
    } else {
        None
    }
}

/// The most answers a poll has (MSC3381).
pub const MAX_ANSWERS: usize = 20;

/// Why toggling an answer sends no ballot.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BallotRefusal {
    /// The poll is closed.
    Closed,
    /// The poll does not have the answer.
    UnknownAnswer,
    /// The account's ballot already holds as many answers as one user may
    /// select.
    Full,
}

/// Where the back-fill of a poll's related events stands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Backfill {
    /// It has not ended: older related events may be missing.
    Loading,
    /// It ended and brought every page.
    Complete,
    /// It ended on an error: older related events may be missing for good.
    Failed,
}

/// Why a vote sends no ballot. The variants are in the order the conditions
/// are checked.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum VoteRefusal {
    /// The poll's related events are still being back-filled.
    Loading,
    /// The back-fill failed, so an earlier answer of the account may be
    /// missing.
    Incomplete,
    /// The toggle itself sends none.
    Ballot(BallotRefusal),
}

/// What keeps a drafted poll from being sent. The variants are in the order
/// the conditions are checked.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DraftFault {
    /// The question is blank.
    NoQuestion,
    /// The draft lists no answer.
    NoAnswers,
    /// The draft lists more than 20 answers.
    TooManyAnswers,
    /// An answer is blank.
    BlankAnswer,
    /// No answer may be selected.
    NoSelections,
    /// More answers may be selected than the poll has.
    TooManySelections,
}

/// A poll, as its start event describes it.
pub struct Poll {
    /// The answers the start event lists, in its order, as interned keys.
    pub answers: Vec<u64>,
    /// How many answers one user may select.
    pub max_selections: u64,
    /// The sender of the start event.
    pub creator: u64,
}

/// An event that asks to end a poll.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PollEnd {
    /// The event's sender.
    pub sender: u64,
    /// The event's `origin_server_ts`.
    pub ts: u64,
    /// Whether the sender may redact other users' events in the room.
    pub can_redact: bool,
}

/// A response to a poll.
pub struct PollResponse {
    /// The event's sender.
    pub sender: u64,
    /// The event's `origin_server_ts`.
    pub ts: u64,
    /// The answers the response selects, in its order, as interned keys. A
    /// selection that names no answer of the poll has a key no answer has.
    pub selections: Vec<u64>,
}

/// A poll's kind.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PollKind {
    /// Results are shown while the poll is open.
    Disclosed,
    /// Results are shown only once the poll is closed.
    Undisclosed,
    /// A kind kyubi does not know, treated as undisclosed.
    Unknown,
}

/// The result of a poll.
pub struct PollTally {
    /// When the poll closed, or `None` while it is open.
    pub closed_at: Option<u64>,
    /// For each answer the poll has, in its order, the users whose vote
    /// counts for it. An answer's count is the length of its list.
    pub votes: Vec<Vec<u64>>,
    /// The users whose vote counts for at least one answer.
    pub voters: Vec<u64>,
}

/// Decides whether a user may end a poll.
///
/// PL-1: exactly the poll's creator and the users who may redact other
/// users' events in the room. The polls module offers its `End` action by
/// this answer, and [`tally`] ignores every other end event. The function
/// has no precondition and never panics.
pub fn may_end(creator: u64, user: u64, can_redact: bool) -> (may: bool)
    ensures
        may == spec_may_end(creator, user, can_redact),
        may <==> user == creator || can_redact,
{
    user == creator || can_redact
}

/// Decides whether a poll's results are shown.
///
/// PL-11: always once the poll is closed; while it is open, only for a
/// disclosed poll. A kind kyubi does not know counts as undisclosed. The
/// function has no precondition and never panics.
pub fn results_visible(kind: PollKind, closed: bool) -> (visible: bool)
    ensures
        visible == spec_results_visible(kind, closed),
        closed ==> visible,
        !closed ==> (visible <==> kind is Disclosed),
{
    closed || matches!(kind, PollKind::Disclosed)
}

/// When the poll closed (PL-2).
fn closed_at(creator: u64, ends: &[PollEnd]) -> (closed: Option<u64>)
    ensures
        closed == spec_closed_at(creator, ends@),
{
    let mut closed: Option<u64> = None;
    let mut at: usize = 0;
    while at < ends.len()
        invariant
            at <= ends@.len(),
            closed == spec_close_upto(creator, ends@, at as nat),
        decreases ends@.len() - at,
    {
        let end = ends[at];
        if end.sender == creator || end.can_redact {
            let earlier = match closed {
                Some(earliest) => earliest <= end.ts,
                None => false,
            };
            if !earlier {
                closed = Some(end.ts);
            }
        }
        at += 1;
    }
    closed
}

/// Whether a response sent at `ts` is in time (PL-3).
fn in_time(closed_at: Option<u64>, ts: u64) -> (ok: bool)
    ensures
        ok == spec_in_time(closed_at, ts),
{
    match closed_at {
        Some(end) => ts <= end,
        None => true,
    }
}

/// Whether response `i` decides its sender's vote (PL-4).
fn decides(responses: &[PollResponse], closed_at: Option<u64>, i: usize) -> (ok: bool)
    requires
        i < responses@.len(),
    ensures
        ok == spec_decides(responses@, closed_at, i as int),
{
    if !in_time(closed_at, responses[i].ts) {
        return false;
    }
    let mut j: usize = 0;
    while j < responses.len()
        invariant
            i < responses@.len(),
            j <= responses@.len(),
            spec_in_time(closed_at, responses@[i as int].ts),
            forall|k: int|
                0 <= k < j ==> !#[trigger] spec_supersedes(responses@, closed_at, k, i as int),
        decreases responses@.len() - j,
    {
        if j != i && responses[j].sender == responses[i].sender && in_time(
            closed_at,
            responses[j].ts,
        ) && (responses[j].ts > responses[i].ts || (responses[j].ts == responses[i].ts && j < i)) {
            // Response `j` takes the vote.
            assert(spec_supersedes(responses@, closed_at, j as int, i as int));
            return false;
        }
        j += 1;
    }
    true
}

/// For each response, whether it decides its sender's vote (PL-4).
fn deciding(responses: &[PollResponse], closed_at: Option<u64>) -> (flags: Vec<bool>)
    ensures
        flags@.len() == responses@.len(),
        forall|i: int|
            0 <= i < flags@.len() ==> #[trigger] flags@[i] == spec_decides(
                responses@,
                closed_at,
                i,
            ),
{
    let mut flags: Vec<bool> = Vec::new();
    let mut i: usize = 0;
    while i < responses.len()
        invariant
            i <= responses@.len(),
            flags@.len() == i,
            forall|k: int|
                0 <= k < i ==> #[trigger] flags@[k] == spec_decides(responses@, closed_at, k),
        decreases responses@.len() - i,
    {
        flags.push(decides(responses, closed_at, i));
        i += 1;
    }
    flags
}

/// The answers the poll has: the first 20 it lists (PL-10).
fn kept_answers(listed: &[u64]) -> (kept: Vec<u64>)
    ensures
        kept@ == spec_answers(listed@),
{
    let mut kept: Vec<u64> = Vec::new();
    let mut at: usize = 0;
    while at < listed.len() && at < MAX_ANSWERS
        invariant
            at <= listed@.len(),
            at <= MAX_ANSWERS,
            kept@ == listed@.take(at as int),
        decreases listed@.len() - at,
    {
        kept.push(listed[at]);
        proof {
            assert(listed@.take(at as int).push(listed@[at as int]) =~= listed@.take(at + 1));
        }
        at += 1;
    }
    proof {
        if listed@.len() <= 20 {
            assert(listed@.take(at as int) =~= listed@);
        }
    }
    kept
}

/// Whether `key` is one of the poll's answers.
fn is_answer(answers: &[u64], key: u64) -> (found: bool)
    ensures
        found == answers@.contains(key),
{
    let mut at: usize = 0;
    while at < answers.len()
        invariant
            at <= answers@.len(),
            forall|k: int| 0 <= k < at ==> answers@[k] != key,
        decreases answers@.len() - at,
    {
        if answers[at] == key {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether a response's selections are spoiled (PL-5).
fn spoiled(answers: &[u64], selections: &[u64]) -> (bad: bool)
    ensures
        bad == spec_spoiled(answers@, selections@),
{
    let mut at: usize = 0;
    while at < selections.len()
        invariant
            at <= selections@.len(),
            forall|k: int| 0 <= k < at ==> answers@.contains(#[trigger] selections@[k]),
        decreases selections@.len() - at,
    {
        if !is_answer(answers, selections[at]) {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether the ballot of a response's selections names the answer `key`
/// (PL-5, PL-6).
fn ballot_names(answers: &[u64], max_selections: u64, selections: &[u64], key: u64) -> (named: bool)
    ensures
        named == spec_ballot(answers@, max_selections, selections@).contains(key),
{
    let ghost ballot = spec_ballot(answers@, max_selections, selections@);
    if spoiled(answers, selections) {
        assert(ballot.len() == 0);
        return false;
    }
    let mut at: usize = 0;
    while at < selections.len() && (at as u64) < max_selections
        invariant
            ballot == spec_ballot(answers@, max_selections, selections@),
            !spec_spoiled(answers@, selections@),
            at <= selections@.len(),
            at <= max_selections,
            forall|k: int| 0 <= k < at ==> selections@[k] != key,
        decreases selections@.len() - at,
    {
        if selections[at] == key {
            assert(ballot[at as int] == key);
            return true;
        }
        at += 1;
    }
    proof {
        // Every entry of the ballot was looked at.
        assert forall|k: int| 0 <= k < ballot.len() implies ballot[k] != key by {
            assert(ballot[k] == selections@[k]);
        }
    }
    false
}

/// The users whose vote counts for the answer `key` (PL-7).
fn votes_for(
    answers: &[u64],
    max_selections: u64,
    responses: &[PollResponse],
    Ghost(closed_at): Ghost<Option<u64>>,
    flags: &[bool],
    key: u64,
) -> (list: Vec<u64>)
    requires
        flags@.len() == responses@.len(),
        forall|i: int|
            0 <= i < flags@.len() ==> #[trigger] flags@[i] == spec_decides(
                responses@,
                closed_at,
                i,
            ),
    ensures
        list@ == spec_votes(answers@, max_selections, responses@, closed_at, key),
{
    let mut list: Vec<u64> = Vec::new();
    let mut i: usize = 0;
    while i < responses.len()
        invariant
            i <= responses@.len(),
            flags@.len() == responses@.len(),
            forall|k: int|
                0 <= k < flags@.len() ==> #[trigger] flags@[k] == spec_decides(
                    responses@,
                    closed_at,
                    k,
                ),
            list@ == spec_votes_upto(
                answers@,
                max_selections,
                responses@,
                closed_at,
                key,
                i as nat,
            ),
        decreases responses@.len() - i,
    {
        if flags[i] && ballot_names(
            answers,
            max_selections,
            responses[i].selections.as_slice(),
            key,
        ) {
            list.push(responses[i].sender);
        }
        i += 1;
    }
    list
}

/// The users whose vote counts for at least one answer (PL-8).
fn voters_of(
    answers: &[u64],
    max_selections: u64,
    responses: &[PollResponse],
    Ghost(closed_at): Ghost<Option<u64>>,
    flags: &[bool],
) -> (list: Vec<u64>)
    requires
        flags@.len() == responses@.len(),
        forall|i: int|
            0 <= i < flags@.len() ==> #[trigger] flags@[i] == spec_decides(
                responses@,
                closed_at,
                i,
            ),
    ensures
        list@ == spec_voters(answers@, max_selections, responses@, closed_at),
{
    let mut list: Vec<u64> = Vec::new();
    let mut i: usize = 0;
    while i < responses.len()
        invariant
            i <= responses@.len(),
            flags@.len() == responses@.len(),
            forall|k: int|
                0 <= k < flags@.len() ==> #[trigger] flags@[k] == spec_decides(
                    responses@,
                    closed_at,
                    k,
                ),
            list@ == spec_voters_upto(answers@, max_selections, responses@, closed_at, i as nat),
        decreases responses@.len() - i,
    {
        let selections = responses[i].selections.as_slice();
        let selected = selections.len();
        if flags[i] && max_selections > 0 && selected > 0 && !spoiled(answers, selections) {
            list.push(responses[i].sender);
        }
        i += 1;
    }
    list
}

/// Tallies a poll from its end events and its responses.
///
/// - PL-2: the poll closed at the timestamp of the earliest end event whose
///   sender may end it, and is open while there is none.
/// - PL-3, PL-9: a response sent after that timestamp counts for nothing.
/// - PL-4: for each user the latest response in time decides, also when it
///   is spoiled or empty, and of two with one timestamp the first given.
/// - PL-5: a response that names an answer the poll does not have is
///   spoiled.
/// - PL-6: otherwise its first `max_selections` selections are the vote.
/// - PL-7: `votes` has one list for each of the poll's answers, in their
///   order, holding each user whose vote counts for the answer once.
/// - PL-8: `voters` holds each user whose vote counts for an answer once,
///   and no answer has more votes than there are voters.
/// - PL-10: the poll's answers are the first 20 it lists.
/// - PL-12: the function has no precondition, never panics, and its answer
///   depends only on its arguments.
pub fn tally(poll: &Poll, ends: &[PollEnd], responses: &[PollResponse]) -> (t: PollTally)
    ensures
// PL-2. The earliest valid end closes the poll.

        t.closed_at == spec_closed_at(poll.creator, ends@),
        // PL-10. One list for each answer the poll has, at most 20.
        t.votes@.len() == spec_answers(poll.answers@).len(),
        t.votes@.len() <= MAX_ANSWERS,
        // PL-7. Each list holds the users whose vote counts for its answer.
        forall|a: int|
            0 <= a < t.votes@.len() ==> (#[trigger] t.votes@[a])@ == spec_votes(
                spec_answers(poll.answers@),
                poll.max_selections,
                responses@,
                t.closed_at,
                spec_answers(poll.answers@)[a],
            ),
        // PL-7. No user is counted twice for an answer.
        forall|a: int| 0 <= a < t.votes@.len() ==> (#[trigger] t.votes@[a])@.no_duplicates(),
        // PL-8. The voters, each once.
        t.voters@ == spec_voters(
            spec_answers(poll.answers@),
            poll.max_selections,
            responses@,
            t.closed_at,
        ),
        t.voters@.no_duplicates(),
        // PL-8. No answer has more votes than there are voters.
        forall|a: int|
            0 <= a < t.votes@.len() ==> (#[trigger] t.votes@[a])@.len() <= t.voters@.len(),
{
    let closed = closed_at(poll.creator, ends);
    let answers = kept_answers(poll.answers.as_slice());
    let flags = deciding(responses, closed);
    let mut votes: Vec<Vec<u64>> = Vec::new();
    let mut a: usize = 0;
    while a < answers.len()
        invariant
            a <= answers@.len(),
            answers@ == spec_answers(poll.answers@),
            flags@.len() == responses@.len(),
            forall|k: int|
                0 <= k < flags@.len() ==> #[trigger] flags@[k] == spec_decides(
                    responses@,
                    closed,
                    k,
                ),
            votes@.len() == a,
            forall|b: int|
                0 <= b < a ==> (#[trigger] votes@[b])@ == spec_votes(
                    answers@,
                    poll.max_selections,
                    responses@,
                    closed,
                    answers@[b],
                ),
        decreases answers@.len() - a,
    {
        let list = votes_for(
            answers.as_slice(),
            poll.max_selections,
            responses,
            Ghost(closed),
            flags.as_slice(),
            answers.as_slice()[a],
        );
        votes.push(list);
        a += 1;
    }
    let voters = voters_of(
        answers.as_slice(),
        poll.max_selections,
        responses,
        Ghost(closed),
        flags.as_slice(),
    );
    proof {
        lemma_pl10_first_twenty_answers(poll.answers@);
        assert forall|a: int| 0 <= a < votes@.len() implies (#[trigger] votes@[a])@.no_duplicates()
            && votes@[a]@.len() <= voters@.len() by {
            lemma_pl7_one_vote_per_user(
                answers@,
                poll.max_selections,
                responses@,
                closed,
                answers@[a],
                0,
            );
            lemma_pl8_counts_never_exceed_voters(
                answers@,
                poll.max_selections,
                responses@,
                closed,
                answers@[a],
                0,
            );
        }
        lemma_pl8_counts_never_exceed_voters(
            answers@,
            poll.max_selections,
            responses@,
            closed,
            0,
            0,
        );
    }
    PollTally { closed_at: closed, votes, voters }
}

/// The ballot an account holds, from the selections the tally counts for it
/// (PL-13).
fn held_ballot(answers: &[u64], max_selections: u64, counted: &[u64]) -> (held: Vec<u64>)
    ensures
        held@ == spec_held(answers@, max_selections, counted@),
{
    let mut held: Vec<u64> = Vec::new();
    let mut at: usize = 0;
    while at < counted.len()
        invariant
            at <= counted@.len(),
            held@ == spec_held_upto(answers@, max_selections, counted@, at as nat),
            held@.len() <= at,
        decreases counted@.len() - at,
    {
        let key = counted[at];
        if is_answer(answers, key) && !is_answer(held.as_slice(), key) && (held.len() as u64)
            < max_selections {
            held.push(key);
        }
        at += 1;
    }
    held
}

/// A ballot without the answer `answer` (PL-14).
fn without(ballot: &[u64], answer: u64) -> (rest: Vec<u64>)
    ensures
        rest@ == spec_without(ballot@, answer),
{
    let mut rest: Vec<u64> = Vec::new();
    let mut at: usize = 0;
    while at < ballot.len()
        invariant
            at <= ballot@.len(),
            rest@ == spec_without_upto(ballot@, answer, at as nat),
        decreases ballot@.len() - at,
    {
        if ballot[at] != answer {
            rest.push(ballot[at]);
        }
        at += 1;
    }
    rest
}

/// Decides the ballot an account sends when the user toggles the answer
/// `answer` of a poll, or why it sends none. `closed` says whether the poll
/// has closed, and `counted` holds the answers the tally counts the account
/// for, in the poll's order.
///
/// - PL-13: the ballot the account holds is read from `counted`: the
///   selections that name an answer of the poll, each once, in their order,
///   up to `max_selections`. A list the tally gave is that ballot as it is.
/// - PL-14: an answer the account holds is taken out, and the other answers
///   stay; an answer it does not hold is put in, added to the others, or in
///   a poll of one selection in their place.
/// - PL-15: nothing is sent for a closed poll, for an answer the poll does
///   not have, or for one more answer than `max_selections` allows.
/// - PL-16: the ballot names answers of the poll alone, each once, and at
///   most `max_selections` of them, so the tally counts it exactly as it is
///   sent. It may be empty, which takes the account's vote back.
/// - PL-12: the function has no precondition and never panics.
///
/// # Errors
///
/// PL-15: why no ballot is sent.
#[expect(clippy::vec_init_then_push, reason = "Verus's API-safety check rejects `vec!`")]
pub fn next_ballot(poll: &Poll, closed: bool, counted: &[u64], answer: u64) -> (r: Result<
    Vec<u64>,
    BallotRefusal,
>)
    ensures
        r matches Ok(ballot) ==> spec_next_ballot(
            spec_answers(poll.answers@),
            poll.max_selections,
            closed,
            counted@,
            answer,
        ) == Ok::<Seq<u64>, BallotRefusal>(ballot@),
        r matches Err(refusal) ==> spec_next_ballot(
            spec_answers(poll.answers@),
            poll.max_selections,
            closed,
            counted@,
            answer,
        ) == Err::<Seq<u64>, BallotRefusal>(refusal),
        // PL-15. Never for a closed poll or an answer the poll lacks.
        r is Ok ==> !closed && spec_answers(poll.answers@).contains(answer),
        // PL-16. The tally counts the ballot exactly as it is sent.
        r matches Ok(ballot) ==> {
            &&& ballot@.len() <= poll.max_selections
            &&& ballot@.no_duplicates()
            &&& !spec_spoiled(spec_answers(poll.answers@), ballot@)
            &&& spec_ballot(spec_answers(poll.answers@), poll.max_selections, ballot@) == ballot@
        },
{
    let answers = kept_answers(poll.answers.as_slice());
    proof {
        lemma_pl16_a_ballot_is_counted_as_sent(
            answers@,
            poll.max_selections,
            closed,
            counted@,
            answer,
        );
    }
    if closed {
        return Err(BallotRefusal::Closed);
    }
    if !is_answer(answers.as_slice(), answer) {
        return Err(BallotRefusal::UnknownAnswer);
    }
    let mut held = held_ballot(answers.as_slice(), poll.max_selections, counted);
    if is_answer(held.as_slice(), answer) {
        Ok(without(held.as_slice(), answer))
    } else if poll.max_selections == 1 {
        let mut ballot: Vec<u64> = Vec::new();
        ballot.push(answer);
        assert(ballot@ =~= seq![answer]);
        Ok(ballot)
    } else if (held.len() as u64) >= poll.max_selections {
        Err(BallotRefusal::Full)
    } else {
        held.push(answer);
        Ok(held)
    }
}

/// The answers the tally counts a user for, from the tally's lists
/// (PL-19).
fn counted_for(
    answers: &[u64],
    votes: &[Vec<u64>],
    user: u64,
    Ghost(max_selections): Ghost<u64>,
    Ghost(responses): Ghost<Seq<PollResponse>>,
    Ghost(closed_at): Ghost<Option<u64>>,
) -> (counted: Vec<u64>)
    requires
        votes@.len() == answers@.len(),
        forall|b: int|
            0 <= b < votes@.len() ==> (#[trigger] votes@[b])@ == spec_votes(
                answers@,
                max_selections,
                responses,
                closed_at,
                answers@[b],
            ),
    ensures
        counted@ == spec_counted(answers@, max_selections, responses, closed_at, user),
{
    let mut counted: Vec<u64> = Vec::new();
    let mut a: usize = 0;
    while a < answers.len()
        invariant
            a <= answers@.len(),
            votes@.len() == answers@.len(),
            forall|b: int|
                0 <= b < votes@.len() ==> (#[trigger] votes@[b])@ == spec_votes(
                    answers@,
                    max_selections,
                    responses,
                    closed_at,
                    answers@[b],
                ),
            counted@ == spec_counted_upto(
                answers@,
                max_selections,
                responses,
                closed_at,
                user,
                a as nat,
            ),
        decreases answers@.len() - a,
    {
        if is_answer(votes[a].as_slice(), user) {
            counted.push(answers[a]);
        }
        a += 1;
    }
    counted
}

/// Decides the ballot an account sends when the user toggles the answer
/// `answer` of a poll, or why it sends none, from everything the account
/// knows of the poll. `ends` and `responses` are the poll's related events
/// the account holds, as [`tally`] takes them, and `own` is the account's
/// user. `backfill` says where the back-fill of those events stands.
/// `queued` holds the selections of each response of the account's own to
/// this poll that is not among `responses` yet, queued or sent and not yet
/// echoed, in the order they were queued.
///
/// - PL-18 (D67): while the back-fill has not ended, and after it failed,
///   no ballot is sent and nothing else is read: an earlier answer of the
///   account may be missing from the events held.
/// - PL-19 (D67): the vote starts from the account's own response queued
///   last, where one is still on its way, and otherwise from the answers
///   the tally counts the account for. So a second toggle before the first
///   one's echo keeps the first one's answer.
/// - PL-13 to PL-16: from there the ballot is [`next_ballot`]'s, for the
///   poll as the events held close it.
/// - PL-12: the function has no precondition and never panics.
///
/// # Errors
///
/// PL-18 and PL-15: why no ballot is sent, the first condition that fails
/// in the order of [`VoteRefusal`]'s variants.
pub fn vote_ballot(
    poll: &Poll,
    ends: &[PollEnd],
    responses: &[PollResponse],
    own: u64,
    backfill: Backfill,
    queued: &[Vec<u64>],
    answer: u64,
) -> (r: Result<Vec<u64>, VoteRefusal>)
    ensures
        r matches Ok(ballot) ==> spec_vote_ballot(
            spec_answers(poll.answers@),
            poll.max_selections,
            poll.creator,
            ends@,
            responses@,
            own,
            backfill,
            queued@,
            answer,
        ) == Ok::<Seq<u64>, VoteRefusal>(ballot@),
        r matches Err(refusal) ==> spec_vote_ballot(
            spec_answers(poll.answers@),
            poll.max_selections,
            poll.creator,
            ends@,
            responses@,
            own,
            backfill,
            queued@,
            answer,
        ) == Err::<Seq<u64>, VoteRefusal>(refusal),
        // PL-18. No vote before the back-fill ended, or after it failed.
        backfill is Loading ==> r == Err::<Vec<u64>, VoteRefusal>(VoteRefusal::Loading),
        backfill is Failed ==> r == Err::<Vec<u64>, VoteRefusal>(VoteRefusal::Incomplete),
        r is Ok ==> backfill is Complete,
        // PL-15. Never for a closed poll or an answer the poll lacks.
        r is Ok ==> spec_closed_at(poll.creator, ends@) is None && spec_answers(
            poll.answers@,
        ).contains(answer),
        // PL-16. The tally counts the ballot exactly as it is sent.
        r matches Ok(ballot) ==> {
            &&& ballot@.len() <= poll.max_selections
            &&& ballot@.no_duplicates()
            &&& !spec_spoiled(spec_answers(poll.answers@), ballot@)
            &&& spec_ballot(spec_answers(poll.answers@), poll.max_selections, ballot@) == ballot@
        },
{
    match backfill {
        Backfill::Loading => Err(VoteRefusal::Loading),
        Backfill::Failed => Err(VoteRefusal::Incomplete),
        Backfill::Complete => {
            let tallied = tally(poll, ends, responses);
            let answers = kept_answers(poll.answers.as_slice());
            let counted = counted_for(
                answers.as_slice(),
                tallied.votes.as_slice(),
                own,
                Ghost(poll.max_selections),
                Ghost(responses@),
                Ghost(tallied.closed_at),
            );
            let waiting = queued.len();
            let start = if waiting > 0 {
                queued[waiting - 1].as_slice()
            } else {
                counted.as_slice()
            };
            match next_ballot(poll, tallied.closed_at.is_some(), start, answer) {
                Ok(ballot) => Ok(ballot),
                Err(refusal) => Err(VoteRefusal::Ballot(refusal)),
            }
        },
    }
}

/// Whether a text, given as its UTF-8 bytes, is blank (PL-17).
fn blank(text: &[u8]) -> (is_blank: bool)
    ensures
        is_blank == spec_blank(text@),
{
    let mut at: usize = 0;
    while at < text.len()
        invariant
            at <= text@.len(),
            forall|i: int| 0 <= i < at ==> spec_blank_byte(#[trigger] text@[i]),
        decreases text@.len() - at,
    {
        let byte = text[at];
        if !(byte == 0x20 || byte == 0x09 || byte == 0x0A || byte == 0x0D) {
            return false;
        }
        at += 1;
    }
    true
}

/// Whether one of the answers of a draft is blank (PL-17).
fn any_blank(answers: &[String]) -> (found: bool)
    ensures
        found == exists|i: int|
            0 <= i < spec_texts(answers@).len() && spec_blank(#[trigger] spec_texts(answers@)[i]),
{
    let mut at: usize = 0;
    while at < answers.len()
        invariant
            at <= answers@.len(),
            spec_texts(answers@).len() == answers@.len(),
            forall|i: int| 0 <= i < at ==> !spec_blank(#[trigger] spec_texts(answers@)[i]),
        decreases answers@.len() - at,
    {
        // `String::as_bytes` has no specification in `vstd`; `str`'s has.
        let text: &str = answers[at].as_str();
        if blank(text.as_bytes()) {
            assert(spec_blank(spec_texts(answers@)[at as int]));
            return true;
        }
        at += 1;
    }
    false
}

/// Decides whether a drafted poll can be sent: `question` is its question,
/// `answers` the texts of its answers in order, and `max_selections` how
/// many answers one user may select.
///
/// PL-17: a poll is sent only with a question that is not blank, 1 to 20
/// answers none of which is blank, and a number of selections from 1 to the
/// number of its answers. Such a poll has every answer it lists (PL-10), and
/// a ballot for it can name an answer (PL-6). Blank means empty or nothing
/// but spaces, tabs and line breaks. PL-12: the function has no precondition
/// and never panics.
///
/// # Errors
///
/// PL-17: the first failing condition, in the order of [`DraftFault`]'s
/// variants.
pub fn check_poll_draft(question: &str, answers: &[String], max_selections: u64) -> (r: Result<
    (),
    DraftFault,
>)
    ensures
        r is Ok <==> spec_draft_fault(
            vstd::utf8::encode_utf8(question@),
            spec_texts(answers@),
            max_selections,
        ) is None,
        r matches Err(fault) ==> spec_draft_fault(
            vstd::utf8::encode_utf8(question@),
            spec_texts(answers@),
            max_selections,
        ) == Some(fault),
        // PL-17. What a draft that is sent has.
        r is Ok ==> 1 <= answers@.len() <= MAX_ANSWERS && 1 <= max_selections <= answers@.len(),
{
    let count = answers.len();
    assert(spec_texts(answers@).len() == answers@.len());
    if blank(question.as_bytes()) {
        Err(DraftFault::NoQuestion)
    } else if count == 0 {
        Err(DraftFault::NoAnswers)
    } else if count > MAX_ANSWERS {
        Err(DraftFault::TooManyAnswers)
    } else if any_blank(answers) {
        Err(DraftFault::BlankAnswer)
    } else if max_selections == 0 {
        Err(DraftFault::NoSelections)
    } else if max_selections > count as u64 {
        Err(DraftFault::TooManySelections)
    } else {
        Ok(())
    }
}

/// What the earliest valid end among the first `n` end events is (PL-2).
proof fn lemma_close_upto(creator: u64, ends: Seq<PollEnd>, n: nat)
    requires
        n <= ends.len(),
    ensures
        spec_close_upto(creator, ends, n) is None <==> forall|i: int|
            0 <= i < n ==> !spec_may_end(creator, (#[trigger] ends[i]).sender, ends[i].can_redact),
        spec_close_upto(creator, ends, n) matches Some(at) ==> {
            &&& exists|i: int|
                0 <= i < n && spec_may_end(creator, (#[trigger] ends[i]).sender, ends[i].can_redact)
                    && ends[i].ts == at
            &&& forall|i: int|
                0 <= i < n && spec_may_end(creator, (#[trigger] ends[i]).sender, ends[i].can_redact)
                    ==> at <= ends[i].ts
        },
    decreases n,
{
    if n > 0 {
        lemma_close_upto(creator, ends, (n - 1) as nat);
        let before = spec_close_upto(creator, ends, (n - 1) as nat);
        let last = ends[n - 1];
        match before {
            Some(earliest) => {
                let i = choose|i: int|
                    0 <= i < n - 1 && spec_may_end(
                        creator,
                        (#[trigger] ends[i]).sender,
                        ends[i].can_redact,
                    ) && ends[i].ts == earliest;
                assert(spec_may_end(creator, ends[i].sender, ends[i].can_redact) && ends[i].ts
                    == earliest);
                assert(spec_may_end(creator, last.sender, last.can_redact) ==> ends[n - 1].ts
                    == last.ts);
            },
            None => {
                assert(spec_may_end(creator, last.sender, last.can_redact) ==> ends[n - 1].ts
                    == last.ts);
            },
        }
    }
}

/// A response in time is the one that decides, or another response of its
/// sender takes the vote from it and is nearer to deciding (PL-4).
proof fn lemma_deciding_exists(responses: Seq<PollResponse>, closed_at: Option<u64>, j: int)
    requires
        0 <= j < responses.len(),
        spec_in_time(closed_at, responses[j].ts),
    ensures
        exists|i: int| #[trigger]
            spec_decides(responses, closed_at, i) && responses[i].sender == responses[j].sender,
    decreases u64::MAX - responses[j].ts, j,
{
    if spec_decides(responses, closed_at, j) {
        assert(spec_decides(responses, closed_at, j) && responses[j].sender == responses[j].sender);
    } else {
        let k = choose|k: int|
            0 <= k < responses.len() && spec_supersedes(responses, closed_at, k, j);
        lemma_deciding_exists(responses, closed_at, k);
        let i = choose|i: int| #[trigger]
            spec_decides(responses, closed_at, i) && responses[i].sender == responses[k].sender;
        assert(spec_decides(responses, closed_at, i) && responses[i].sender == responses[j].sender);
    }
}

/// The senders of the picked responses among the first `n`, in the order of
/// the responses: the shape of an answer's list and of the voters.
spec fn collect(responses: Seq<PollResponse>, pick: spec_fn(int) -> bool, n: nat) -> Seq<u64>
    decreases n,
{
    if n == 0 {
        Seq::empty()
    } else {
        let before = collect(responses, pick, (n - 1) as nat);
        if pick(n - 1) {
            before.push(responses[n - 1].sender)
        } else {
            before
        }
    }
}

/// The responses that count for the answer `key`.
spec fn votes_pick(
    answers: Seq<u64>,
    max_selections: u64,
    responses: Seq<PollResponse>,
    closed_at: Option<u64>,
    key: u64,
) -> spec_fn(int) -> bool {
    |i: int| spec_counts_for(answers, max_selections, responses, closed_at, i, key)
}

/// The responses that make their sender a voter.
spec fn voters_pick(
    answers: Seq<u64>,
    max_selections: u64,
    responses: Seq<PollResponse>,
    closed_at: Option<u64>,
) -> spec_fn(int) -> bool {
    |i: int| spec_votes_at_all(answers, max_selections, responses, closed_at, i)
}

/// An answer's list is the senders of the responses that count for it.
proof fn lemma_votes_are_collected(
    answers: Seq<u64>,
    max_selections: u64,
    responses: Seq<PollResponse>,
    closed_at: Option<u64>,
    key: u64,
    n: nat,
)
    ensures
        spec_votes_upto(answers, max_selections, responses, closed_at, key, n) == collect(
            responses,
            votes_pick(answers, max_selections, responses, closed_at, key),
            n,
        ),
    decreases n,
{
    if n > 0 {
        lemma_votes_are_collected(
            answers,
            max_selections,
            responses,
            closed_at,
            key,
            (n - 1) as nat,
        );
    }
}

/// The voters are the senders of the responses that make a voter.
proof fn lemma_voters_are_collected(
    answers: Seq<u64>,
    max_selections: u64,
    responses: Seq<PollResponse>,
    closed_at: Option<u64>,
    n: nat,
)
    ensures
        spec_voters_upto(answers, max_selections, responses, closed_at, n) == collect(
            responses,
            voters_pick(answers, max_selections, responses, closed_at),
            n,
        ),
    decreases n,
{
    if n > 0 {
        lemma_voters_are_collected(answers, max_selections, responses, closed_at, (n - 1) as nat);
    }
}

/// Picks that only take deciding responses take at most one a user (PL-4).
proof fn lemma_one_pick_per_user(
    responses: Seq<PollResponse>,
    closed_at: Option<u64>,
    pick: spec_fn(int) -> bool,
)
    requires
        forall|i: int| #[trigger] pick(i) ==> spec_decides(responses, closed_at, i),
    ensures
        forall|i: int, j: int| #[trigger]
            pick(i) && #[trigger] pick(j) && responses[i].sender == responses[j].sender ==> i == j,
{
    assert forall|i: int, j: int| #[trigger]
        pick(i) && #[trigger] pick(j) && responses[i].sender == responses[j].sender implies i
        == j by {
        lemma_pl4_latest_response_decides(responses, closed_at, i, j);
    }
}

/// A collected list holds each sender of a picked response once, when no
/// two picked responses have one sender.
proof fn lemma_collect(responses: Seq<PollResponse>, pick: spec_fn(int) -> bool, n: nat)
    requires
        n <= responses.len(),
        forall|i: int, j: int| #[trigger]
            pick(i) && #[trigger] pick(j) && responses[i].sender == responses[j].sender ==> i == j,
    ensures
        collect(responses, pick, n).no_duplicates(),
        collect(responses, pick, n).len() <= n,
        forall|sender: u64| #[trigger]
            collect(responses, pick, n).contains(sender) <==> exists|i: int|
                0 <= i < n && #[trigger] pick(i) && responses[i].sender == sender,
    decreases n,
{
    if n > 0 {
        let m = (n - 1) as nat;
        lemma_collect(responses, pick, m);
        let before = collect(responses, pick, m);
        let now = collect(responses, pick, n);
        let last = responses[n - 1].sender;
        if pick(n - 1) {
            assert(now == before.push(last));
            if before.contains(last) {
                let i = choose|i: int|
                    0 <= i < m && #[trigger] pick(i) && responses[i].sender == last;
                assert(pick(i) && pick(n - 1));
                assert(false);
            }
            assert forall|x: int, y: int|
                0 <= x < now.len() && 0 <= y < now.len() && x != y implies now[x] != now[y] by {
                if x < before.len() && y < before.len() {
                    assert(before[x] != before[y]);
                } else if x < before.len() {
                    assert(before.contains(before[x]));
                } else {
                    assert(before.contains(before[y]));
                }
            }
            assert forall|sender: u64| #[trigger]
                now.contains(sender) <==> exists|i: int|
                    0 <= i < n && #[trigger] pick(i) && responses[i].sender == sender by {
                if now.contains(sender) {
                    let x = choose|x: int| 0 <= x < now.len() && now[x] == sender;
                    if x < before.len() {
                        assert(before.contains(before[x]));
                        let i = choose|i: int|
                            0 <= i < m && #[trigger] pick(i) && responses[i].sender == sender;
                        assert(0 <= i < n && pick(i) && responses[i].sender == sender);
                    } else {
                        assert(pick(n - 1) && responses[n - 1].sender == sender);
                    }
                }
                if exists|i: int|
                    0 <= i < n && #[trigger] pick(i) && responses[i].sender == sender {
                    let i = choose|i: int|
                        0 <= i < n && #[trigger] pick(i) && responses[i].sender == sender;
                    if i < m {
                        assert(before.contains(sender));
                        let x = choose|x: int| 0 <= x < before.len() && before[x] == sender;
                        assert(now[x] == sender);
                    } else {
                        assert(now[before.len() as int] == sender);
                    }
                }
            }
        } else {
            assert(now == before);
            assert forall|sender: u64| #[trigger]
                now.contains(sender) <==> exists|i: int|
                    0 <= i < n && #[trigger] pick(i) && responses[i].sender == sender by {
                if now.contains(sender) {
                    let i = choose|i: int|
                        0 <= i < m && #[trigger] pick(i) && responses[i].sender == sender;
                    assert(0 <= i < n && pick(i) && responses[i].sender == sender);
                }
                if exists|i: int|
                    0 <= i < n && #[trigger] pick(i) && responses[i].sender == sender {
                    let i = choose|i: int|
                        0 <= i < n && #[trigger] pick(i) && responses[i].sender == sender;
                    assert(0 <= i < m && pick(i) && responses[i].sender == sender);
                }
            }
        }
    }
}

/// Two collected lists are one when the first `n` responses have the same
/// senders and the same picks.
proof fn lemma_collect_agrees(
    a: Seq<PollResponse>,
    pick_a: spec_fn(int) -> bool,
    b: Seq<PollResponse>,
    pick_b: spec_fn(int) -> bool,
    n: nat,
)
    requires
        n <= a.len(),
        n <= b.len(),
        forall|i: int|
            0 <= i < n ==> (#[trigger] a[i]).sender == b[i].sender && pick_a(i) == pick_b(i),
    ensures
        collect(a, pick_a, n) == collect(b, pick_b, n),
    decreases n,
{
    if n > 0 {
        lemma_collect_agrees(a, pick_a, b, pick_b, (n - 1) as nat);
        assert(a[n - 1].sender == b[n - 1].sender && pick_a(n - 1) == pick_b(n - 1));
    }
}

/// A response sent after the poll closed changes no other response's
/// standing and does not decide itself (PL-9).
proof fn lemma_late_response_decides_nothing(
    responses: Seq<PollResponse>,
    closed_at: Option<u64>,
    late: PollResponse,
)
    requires
        closed_at matches Some(end) && late.ts > end,
    ensures
        !spec_decides(responses.push(late), closed_at, responses.len() as int),
        forall|i: int|
            0 <= i < responses.len() ==> #[trigger] spec_decides(responses.push(late), closed_at, i)
                == spec_decides(responses, closed_at, i),
{
    let grown = responses.push(late);
    let n = responses.len() as int;
    assert(grown[n] == late);
    assert forall|i: int| 0 <= i < n implies #[trigger] spec_decides(grown, closed_at, i)
        == spec_decides(responses, closed_at, i) by {
        assert(grown[i] == responses[i]);
        if spec_decides(grown, closed_at, i) {
            assert forall|j: int| 0 <= j < n implies !#[trigger] spec_supersedes(
                responses,
                closed_at,
                j,
                i,
            ) by {
                assert(grown[j] == responses[j]);
                assert(!spec_supersedes(grown, closed_at, j, i));
            }
        }
        if spec_decides(responses, closed_at, i) {
            assert forall|j: int| 0 <= j < grown.len() implies !#[trigger] spec_supersedes(
                grown,
                closed_at,
                j,
                i,
            ) by {
                if j < n {
                    assert(grown[j] == responses[j]);
                    assert(!spec_supersedes(responses, closed_at, j, i));
                }
            }
        }
    }
}

/// PL-1, PL-2. The first valid end closes the poll: an end event is valid
/// exactly when its sender is the poll's creator or may redact other users'
/// events. The poll is open exactly while no end event is valid, and
/// otherwise closed at the earliest timestamp among the valid ones.
pub proof fn lemma_pl2_first_valid_end_closes(creator: u64, ends: Seq<PollEnd>)
    ensures
        forall|sender: u64, can_redact: bool| #[trigger]
            spec_may_end(creator, sender, can_redact) <==> sender == creator || can_redact,
        spec_closed_at(creator, ends) is None <==> forall|i: int|
            0 <= i < ends.len() ==> !((#[trigger] ends[i]).sender == creator || ends[i].can_redact),
        spec_closed_at(creator, ends) matches Some(at) ==> {
            &&& exists|i: int|
                0 <= i < ends.len() && ((#[trigger] ends[i]).sender == creator
                    || ends[i].can_redact) && ends[i].ts == at
            &&& forall|i: int|
                0 <= i < ends.len() && ((#[trigger] ends[i]).sender == creator
                    || ends[i].can_redact) ==> at <= ends[i].ts
        },
{
    lemma_close_upto(creator, ends, ends.len());
}

/// PL-3. In time: while the poll is open every response is in time, and
/// once it closed exactly those sent on or before the closing timestamp. A
/// response that decides a vote is in time.
pub proof fn lemma_pl3_only_responses_in_time(
    responses: Seq<PollResponse>,
    closed_at: Option<u64>,
    i: int,
    ts: u64,
)
    ensures
        closed_at is None ==> spec_in_time(closed_at, ts),
        closed_at matches Some(end) ==> (spec_in_time(closed_at, ts) <==> ts <= end),
        spec_decides(responses, closed_at, i) ==> 0 <= i < responses.len() && spec_in_time(
            closed_at,
            responses[i].ts,
        ),
{
}

/// PL-4. The latest response decides: a response decides its sender's vote
/// exactly when it is in time and every other response of that sender in
/// time is earlier by timestamp, or has the same timestamp and is given
/// later. So at most one response of a user decides.
pub proof fn lemma_pl4_latest_response_decides(
    responses: Seq<PollResponse>,
    closed_at: Option<u64>,
    i: int,
    j: int,
)
    ensures
        spec_decides(responses, closed_at, i) <==> 0 <= i < responses.len() && spec_in_time(
            closed_at,
            responses[i].ts,
        ) && forall|k: int|
            0 <= k < responses.len() && k != i && (#[trigger] responses[k]).sender
                == responses[i].sender && spec_in_time(closed_at, responses[k].ts)
                ==> responses[k].ts < responses[i].ts || (responses[k].ts == responses[i].ts && i
                < k),
        spec_decides(responses, closed_at, i) && spec_decides(responses, closed_at, j)
            && responses[i].sender == responses[j].sender ==> i == j,
{
    let n = responses.len();
    if spec_decides(responses, closed_at, i) {
        assert forall|k: int|
            0 <= k < n && k != i && (#[trigger] responses[k]).sender == responses[i].sender
                && spec_in_time(closed_at, responses[k].ts) implies responses[k].ts
            < responses[i].ts || (responses[k].ts == responses[i].ts && i < k) by {
            assert(!spec_supersedes(responses, closed_at, k, i));
        }
        if spec_decides(responses, closed_at, j) && responses[i].sender == responses[j].sender && i
            != j {
            assert(!spec_supersedes(responses, closed_at, j, i));
            assert(!spec_supersedes(responses, closed_at, i, j));
        }
    }
    if 0 <= i < n && spec_in_time(closed_at, responses[i].ts) && forall|k: int|
        0 <= k < n && k != i && (#[trigger] responses[k]).sender == responses[i].sender
            && spec_in_time(closed_at, responses[k].ts) ==> responses[k].ts < responses[i].ts || (
        responses[k].ts == responses[i].ts && i < k) {
        assert forall|k: int| 0 <= k < n implies !#[trigger] spec_supersedes(
            responses,
            closed_at,
            k,
            i,
        ) by {
            if spec_supersedes(responses, closed_at, k, i) {
                assert(responses[k].sender == responses[i].sender);
            }
        }
    }
}

/// PL-4. No vote is lost: every user with a response in time has a response
/// that decides.
pub proof fn lemma_pl4_every_user_in_time_has_a_deciding_response(
    responses: Seq<PollResponse>,
    closed_at: Option<u64>,
    j: int,
)
    requires
        0 <= j < responses.len(),
        spec_in_time(closed_at, responses[j].ts),
    ensures
        exists|i: int| #[trigger]
            spec_decides(responses, closed_at, i) && responses[i].sender == responses[j].sender,
{
    lemma_deciding_exists(responses, closed_at, j);
}

/// PL-5. An unknown answer spoils the vote: selections are spoiled exactly
/// when one of them names no answer of the poll, wherever it stands in the
/// list. A spoiled response has an empty ballot, and no ballot names an
/// answer the poll does not have.
pub proof fn lemma_pl5_unknown_answer_spoils(
    answers: Seq<u64>,
    max_selections: u64,
    selections: Seq<u64>,
    key: u64,
)
    ensures
        spec_spoiled(answers, selections) <==> exists|k: int|
            0 <= k < selections.len() && !answers.contains(#[trigger] selections[k]),
        spec_spoiled(answers, selections) ==> spec_ballot(answers, max_selections, selections).len()
            == 0,
        spec_ballot(answers, max_selections, selections).contains(key) ==> answers.contains(key),
{
}

/// PL-6. At most `max_selections`: a ballot is the first `max_selections`
/// selections of a response that is not spoiled, so it never has more
/// entries than that. With `max_selections` at zero every ballot is empty.
pub proof fn lemma_pl6_at_most_max_selections(
    answers: Seq<u64>,
    max_selections: u64,
    selections: Seq<u64>,
)
    ensures
        spec_ballot(answers, max_selections, selections).len() <= max_selections,
        spec_ballot(answers, max_selections, selections).len() <= selections.len(),
        forall|k: int|
            0 <= k < spec_ballot(answers, max_selections, selections).len()
                ==> #[trigger] spec_ballot(answers, max_selections, selections)[k] == selections[k],
        !spec_spoiled(answers, selections) ==> spec_ballot(
            answers,
            max_selections,
            selections,
        ).len() == (if selections.len() <= max_selections {
            selections.len() as int
        } else {
            max_selections as int
        }),
{
}

/// PL-7. One vote a user and answer: a user is in an answer's list exactly
/// when the response that decides the user's vote names the answer on its
/// ballot, and no user is in a list twice. An answer the poll does not have
/// gets no vote.
pub proof fn lemma_pl7_one_vote_per_user(
    answers: Seq<u64>,
    max_selections: u64,
    responses: Seq<PollResponse>,
    closed_at: Option<u64>,
    key: u64,
    sender: u64,
)
    ensures
        spec_votes(answers, max_selections, responses, closed_at, key).no_duplicates(),
        spec_votes(answers, max_selections, responses, closed_at, key).contains(sender) <==> exists|
            i: int,
        | #[trigger]
            spec_decides(responses, closed_at, i) && responses[i].sender == sender && spec_ballot(
                answers,
                max_selections,
                responses[i].selections@,
            ).contains(key),
        !answers.contains(key) ==> spec_votes(
            answers,
            max_selections,
            responses,
            closed_at,
            key,
        ).len() == 0,
{
    let n = responses.len();
    let pick = votes_pick(answers, max_selections, responses, closed_at, key);
    let votes = spec_votes(answers, max_selections, responses, closed_at, key);
    lemma_votes_are_collected(answers, max_selections, responses, closed_at, key, n);
    lemma_one_pick_per_user(responses, closed_at, pick);
    lemma_collect(responses, pick, n);
    assert(votes == collect(responses, pick, n));
    // Membership, in the words of the property.
    if votes.contains(sender) {
        let i = choose|i: int| 0 <= i < n && #[trigger] pick(i) && responses[i].sender == sender;
        assert(spec_decides(responses, closed_at, i) && responses[i].sender == sender
            && spec_ballot(answers, max_selections, responses[i].selections@).contains(key));
    }
    if exists|i: int| #[trigger]
        spec_decides(responses, closed_at, i) && responses[i].sender == sender && spec_ballot(
            answers,
            max_selections,
            responses[i].selections@,
        ).contains(key) {
        let i = choose|i: int| #[trigger]
            spec_decides(responses, closed_at, i) && responses[i].sender == sender && spec_ballot(
                answers,
                max_selections,
                responses[i].selections@,
            ).contains(key);
        assert(0 <= i < n && pick(i) && responses[i].sender == sender);
    }
    // An answer the poll does not have is on no ballot.

    if !answers.contains(key) && votes.len() > 0 {
        assert(votes.contains(votes[0]));
        let i = choose|i: int| 0 <= i < n && #[trigger] pick(i) && responses[i].sender == votes[0];
        lemma_pl5_unknown_answer_spoils(answers, max_selections, responses[i].selections@, key);
        assert(false);
    }
}

/// PL-8. Counts never exceed the voters: a user is a voter exactly when the
/// response that decides the user's vote has a ballot that is not empty, no
/// user is a voter twice, every user in an answer's list is a voter, and so
/// no answer has more votes than there are voters.
pub proof fn lemma_pl8_counts_never_exceed_voters(
    answers: Seq<u64>,
    max_selections: u64,
    responses: Seq<PollResponse>,
    closed_at: Option<u64>,
    key: u64,
    sender: u64,
)
    ensures
        spec_voters(answers, max_selections, responses, closed_at).no_duplicates(),
        spec_voters(answers, max_selections, responses, closed_at).contains(sender) <==> exists|
            i: int,
        | #[trigger]
            spec_decides(responses, closed_at, i) && responses[i].sender == sender && spec_ballot(
                answers,
                max_selections,
                responses[i].selections@,
            ).len() > 0,
        spec_votes(answers, max_selections, responses, closed_at, key).contains(sender)
            ==> spec_voters(answers, max_selections, responses, closed_at).contains(sender),
        spec_votes(answers, max_selections, responses, closed_at, key).len() <= spec_voters(
            answers,
            max_selections,
            responses,
            closed_at,
        ).len(),
        spec_voters(answers, max_selections, responses, closed_at).len() <= responses.len(),
{
    let n = responses.len();
    let voters_by = voters_pick(answers, max_selections, responses, closed_at);
    let voters = spec_voters(answers, max_selections, responses, closed_at);
    lemma_voters_are_collected(answers, max_selections, responses, closed_at, n);
    lemma_one_pick_per_user(responses, closed_at, voters_by);
    lemma_collect(responses, voters_by, n);
    assert(voters == collect(responses, voters_by, n));
    // Membership, in the words of the property.
    if voters.contains(sender) {
        let i = choose|i: int|
            0 <= i < n && #[trigger] voters_by(i) && responses[i].sender == sender;
        assert(spec_decides(responses, closed_at, i) && responses[i].sender == sender
            && spec_ballot(answers, max_selections, responses[i].selections@).len() > 0);
    }
    if exists|i: int| #[trigger]
        spec_decides(responses, closed_at, i) && responses[i].sender == sender && spec_ballot(
            answers,
            max_selections,
            responses[i].selections@,
        ).len() > 0 {
        let i = choose|i: int| #[trigger]
            spec_decides(responses, closed_at, i) && responses[i].sender == sender && spec_ballot(
                answers,
                max_selections,
                responses[i].selections@,
            ).len() > 0;
        assert(0 <= i < n && voters_by(i) && responses[i].sender == sender);
    }
    // Everyone in an answer's list is a voter, so the list is no longer.

    let votes_by = votes_pick(answers, max_selections, responses, closed_at, key);
    let votes = spec_votes(answers, max_selections, responses, closed_at, key);
    lemma_votes_are_collected(answers, max_selections, responses, closed_at, key, n);
    lemma_one_pick_per_user(responses, closed_at, votes_by);
    lemma_collect(responses, votes_by, n);
    assert(votes == collect(responses, votes_by, n));
    assert forall|user: u64| votes.contains(user) implies voters.contains(user) by {
        let i = choose|i: int| 0 <= i < n && #[trigger] votes_by(i) && responses[i].sender == user;
        let ballot = spec_ballot(answers, max_selections, responses[i].selections@);
        let at = choose|at: int| 0 <= at < ballot.len() && ballot[at] == key;
        assert(0 <= i < n && voters_by(i) && responses[i].sender == user);
    }
    votes.to_set_ensures();
    voters.to_set_ensures();
    assert(votes.to_set().subset_of(voters.to_set()));
    vstd::set_lib::lemma_len_subset(votes.to_set(), voters.to_set());
    votes.unique_seq_to_set();
    voters.unique_seq_to_set();
}

/// PL-9. A late response changes nothing: a response sent after the poll
/// closed leaves every answer's list and the voters as they were without it.
pub proof fn lemma_pl9_late_response_changes_nothing(
    answers: Seq<u64>,
    max_selections: u64,
    responses: Seq<PollResponse>,
    closed_at: Option<u64>,
    late: PollResponse,
    key: u64,
)
    requires
        closed_at matches Some(end) && late.ts > end,
    ensures
        spec_votes(answers, max_selections, responses.push(late), closed_at, key) == spec_votes(
            answers,
            max_selections,
            responses,
            closed_at,
            key,
        ),
        spec_voters(answers, max_selections, responses.push(late), closed_at) == spec_voters(
            answers,
            max_selections,
            responses,
            closed_at,
        ),
{
    let grown = responses.push(late);
    let n = responses.len();
    lemma_late_response_decides_nothing(responses, closed_at, late);
    assert forall|i: int| 0 <= i < n implies grown[i] == responses[i] by {}
    // The answer's list.
    let was = votes_pick(answers, max_selections, responses, closed_at, key);
    let now = votes_pick(answers, max_selections, grown, closed_at, key);
    assert forall|i: int| 0 <= i < n implies (#[trigger] grown[i]).sender == responses[i].sender
        && now(i) == was(i) by {
        assert(grown[i] == responses[i]);
    }
    lemma_votes_are_collected(answers, max_selections, responses, closed_at, key, n);
    lemma_votes_are_collected(answers, max_selections, grown, closed_at, key, n + 1);
    lemma_collect_agrees(grown, now, responses, was, n);
    assert(!now(n as int));
    assert(collect(grown, now, n + 1) == collect(grown, now, n));
    // The voters.
    let voted = voters_pick(answers, max_selections, responses, closed_at);
    let votes_now = voters_pick(answers, max_selections, grown, closed_at);
    assert forall|i: int| 0 <= i < n implies (#[trigger] grown[i]).sender == responses[i].sender
        && votes_now(i) == voted(i) by {
        assert(grown[i] == responses[i]);
    }
    lemma_voters_are_collected(answers, max_selections, responses, closed_at, n);
    lemma_voters_are_collected(answers, max_selections, grown, closed_at, n + 1);
    lemma_collect_agrees(grown, votes_now, responses, voted, n);
    assert(!votes_now(n as int));
    assert(collect(grown, votes_now, n + 1) == collect(grown, votes_now, n));
}

/// PL-10. The first 20 answers: a poll has the answers it lists, in their
/// order, up to the twentieth.
pub proof fn lemma_pl10_first_twenty_answers(listed: Seq<u64>)
    ensures
        spec_answers(listed).len() <= 20,
        spec_answers(listed).len() <= listed.len(),
        listed.len() <= 20 ==> spec_answers(listed) == listed,
        forall|k: int|
            0 <= k < spec_answers(listed).len() ==> #[trigger] spec_answers(listed)[k] == listed[k],
{
}

/// PL-11. Undisclosed results wait for the end: a closed poll shows its
/// results whatever its kind, and an open one only when it is disclosed.
pub proof fn lemma_pl11_undisclosed_results_wait(kind: PollKind, closed: bool)
    ensures
        spec_results_visible(kind, true),
        spec_results_visible(kind, false) <==> kind is Disclosed,
        !spec_results_visible(PollKind::Undisclosed, false),
        !spec_results_visible(PollKind::Unknown, false),
{
}

/// The first `n` entries of a list hold what its first `n - 1` hold, and
/// the entry after them.
proof fn lemma_take_contains_step(list: Seq<u64>, n: nat, key: u64)
    requires
        0 < n <= list.len(),
    ensures
        list.take(n as int).contains(key) <==> list.take(n - 1).contains(key) || list[n - 1] == key,
{
    let more = list.take(n as int);
    let less = list.take(n - 1);
    // Each side's witness: the place where the other side holds the key.
    if less.contains(key) {
        let i = choose|i: int| 0 <= i < less.len() && less[i] == key;
    }
    if list[n - 1] == key {
        assert(more[n - 1] == key);
    }
    if more.contains(key) {
        let i = choose|i: int| 0 <= i < more.len() && more[i] == key;
    }
}

/// A list without duplicates stays without them when an entry it does not
/// hold is added, and then holds what it held and the new entry.
proof fn lemma_push_new(list: Seq<u64>, key: u64)
    requires
        list.no_duplicates(),
        !list.contains(key),
    ensures
        list.push(key).no_duplicates(),
        forall|k: u64| #[trigger] list.push(key).contains(k) <==> list.contains(k) || k == key,
{
    let grown = list.push(key);
    assert forall|k: u64| #[trigger] grown.contains(k) <==> list.contains(k) || k == key by {
        if list.contains(k) {
            let i = choose|i: int| 0 <= i < list.len() && list[i] == k;
            assert(grown[i] == k);
        }
        if k == key {
            assert(grown[list.len() as int] == k);
        }
        if grown.contains(k) {
            let i = choose|i: int| 0 <= i < grown.len() && grown[i] == k;
        }
    }
}

/// What the ballot read from the first `n` counted selections is (PL-13):
/// answers of the poll, each once, at most `max_selections` of them, all of
/// them among the selections read; and while it is not full it holds every
/// selection read that names an answer.
proof fn lemma_held_upto(answers: Seq<u64>, max_selections: u64, counted: Seq<u64>, n: nat)
    requires
        n <= counted.len(),
    ensures
        ({
            let held = spec_held_upto(answers, max_selections, counted, n);
            &&& held.no_duplicates()
            &&& held.len() <= max_selections
            &&& held.len() <= n
            &&& forall|k: u64| #[trigger]
                held.contains(k) ==> answers.contains(k) && counted.take(n as int).contains(k)
            &&& held.len() < max_selections ==> forall|k: u64|
                answers.contains(k) && #[trigger] counted.take(n as int).contains(k)
                    ==> held.contains(k)
        }),
    decreases n,
{
    if n > 0 {
        let before = spec_held_upto(answers, max_selections, counted, (n - 1) as nat);
        let key = counted[n - 1];
        lemma_held_upto(answers, max_selections, counted, (n - 1) as nat);
        assert forall|k: u64|
            counted.take(n as int).contains(k) <==> counted.take(n - 1).contains(k) || key == k by {
            lemma_take_contains_step(counted, n, k);
        }
        if answers.contains(key) && !before.contains(key) && before.len() < max_selections {
            lemma_push_new(before, key);
        }
    }
}

/// PL-13. A list that is a ballot already (answers of the poll, each once,
/// at most `max_selections` of them) is read as it is.
proof fn lemma_held_of_a_ballot(answers: Seq<u64>, max_selections: u64, counted: Seq<u64>, n: nat)
    requires
        n <= counted.len(),
        counted.no_duplicates(),
        counted.len() <= max_selections,
        forall|i: int| 0 <= i < counted.len() ==> answers.contains(#[trigger] counted[i]),
    ensures
        spec_held_upto(answers, max_selections, counted, n) == counted.take(n as int),
    decreases n,
{
    if n > 0 {
        let before = counted.take(n - 1);
        lemma_held_of_a_ballot(answers, max_selections, counted, (n - 1) as nat);
        // No earlier entry is this one, so it is taken up.
        if before.contains(counted[n - 1]) {
            let i = choose|i: int| 0 <= i < before.len() && before[i] == counted[n - 1];
        }
    }
}

/// What the first `n` entries of a ballot without an answer are (PL-14):
/// the entries other than the answer, each once, one fewer than `n` when the
/// answer was among them.
proof fn lemma_without_upto(ballot: Seq<u64>, answer: u64, n: nat)
    requires
        n <= ballot.len(),
        ballot.no_duplicates(),
    ensures
        ({
            let rest = spec_without_upto(ballot, answer, n);
            &&& rest.no_duplicates()
            &&& forall|k: u64| #[trigger]
                rest.contains(k) <==> k != answer && ballot.take(n as int).contains(k)
            &&& rest.len() == if ballot.take(n as int).contains(answer) {
                n - 1
            } else {
                n as int
            }
        }),
    decreases n,
{
    if n > 0 {
        let before = spec_without_upto(ballot, answer, (n - 1) as nat);
        let last = ballot[n - 1];
        lemma_without_upto(ballot, answer, (n - 1) as nat);
        assert forall|k: u64|
            ballot.take(n as int).contains(k) <==> ballot.take(n - 1).contains(k) || last == k by {
            lemma_take_contains_step(ballot, n, k);
        }
        // No earlier entry is the last one.
        let earlier = ballot.take(n - 1);
        if earlier.contains(last) {
            let i = choose|i: int| 0 <= i < earlier.len() && earlier[i] == last;
        }
        if last != answer {
            lemma_push_new(before, last);
        }
    }
}

/// PL-13. The ballot an account holds: answers of the poll, each once, at
/// most `max_selections` of them, all among its counted selections. While
/// it is not full it holds every counted selection that names an answer,
/// and a list that is a ballot already is held as it is.
pub proof fn lemma_pl13_the_held_ballot(answers: Seq<u64>, max_selections: u64, counted: Seq<u64>)
    ensures
        spec_held(answers, max_selections, counted).no_duplicates(),
        spec_held(answers, max_selections, counted).len() <= max_selections,
        forall|k: u64| #[trigger]
            spec_held(answers, max_selections, counted).contains(k) ==> answers.contains(k)
                && counted.contains(k),
        spec_held(answers, max_selections, counted).len() < max_selections ==> forall|k: u64|
            answers.contains(k) && #[trigger] counted.contains(k) ==> spec_held(
                answers,
                max_selections,
                counted,
            ).contains(k),
        counted.no_duplicates() && counted.len() <= max_selections && (forall|i: int|
            0 <= i < counted.len() ==> answers.contains(#[trigger] counted[i])) ==> spec_held(
            answers,
            max_selections,
            counted,
        ) == counted,
{
    lemma_held_upto(answers, max_selections, counted, counted.len());
    assert(counted.take(counted.len() as int) =~= counted);
    if counted.no_duplicates() && counted.len() <= max_selections && (forall|i: int|
        0 <= i < counted.len() ==> answers.contains(#[trigger] counted[i])) {
        lemma_held_of_a_ballot(answers, max_selections, counted, counted.len());
    }
}

/// PL-14. Toggling takes an answer out or puts it in. For an open poll and
/// an answer it has: an answer the account holds is taken out and every
/// other answer stays; an answer it does not hold replaces the ballot in a
/// poll of one selection, and is otherwise added to the ballot, which keeps
/// what it held, unless the ballot is full.
pub proof fn lemma_pl14_toggling_takes_out_or_puts_in(
    answers: Seq<u64>,
    max_selections: u64,
    counted: Seq<u64>,
    answer: u64,
    key: u64,
)
    requires
        answers.contains(answer),
    ensures
        ({
            let held = spec_held(answers, max_selections, counted);
            let next = spec_next_ballot(answers, max_selections, false, counted, answer);
            &&& held.contains(answer) ==> (next matches Ok(ballot) && (ballot.contains(key)
                <==> held.contains(key) && key != answer) && ballot.len() == held.len() - 1)
            &&& !held.contains(answer) && max_selections == 1 ==> next == Ok::<
                Seq<u64>,
                BallotRefusal,
            >(seq![answer])
            &&& !held.contains(answer) && max_selections != 1 && held.len() < max_selections ==> (
            next matches Ok(ballot) && (ballot.contains(key) <==> held.contains(key) || key
                == answer) && ballot.len() == held.len() + 1)
        }),
{
    let held = spec_held(answers, max_selections, counted);
    lemma_pl13_the_held_ballot(answers, max_selections, counted);
    assert(held.take(held.len() as int) =~= held);
    if held.contains(answer) {
        lemma_without_upto(held, answer, held.len());
    } else if max_selections != 1 && held.len() < max_selections {
        lemma_push_new(held, answer);
    }
}

/// PL-15. When no ballot is sent: for a closed poll; for an answer the poll
/// does not have; and for an answer the account does not hold when its
/// ballot already holds `max_selections` answers and the poll allows more
/// than one. A poll that allows none takes no answer.
pub proof fn lemma_pl15_when_no_ballot_is_sent(
    answers: Seq<u64>,
    max_selections: u64,
    closed: bool,
    counted: Seq<u64>,
    answer: u64,
)
    ensures
        ({
            let held = spec_held(answers, max_selections, counted);
            let next = spec_next_ballot(answers, max_selections, closed, counted, answer);
            &&& next == Err::<Seq<u64>, BallotRefusal>(BallotRefusal::Closed) <==> closed
            &&& next == Err::<Seq<u64>, BallotRefusal>(BallotRefusal::UnknownAnswer) <==> !closed
                && !answers.contains(answer)
            &&& next == Err::<Seq<u64>, BallotRefusal>(BallotRefusal::Full) <==> !closed
                && answers.contains(answer) && !held.contains(answer) && max_selections != 1
                && held.len() == max_selections
            &&& max_selections == 0 && !closed && answers.contains(answer) ==> next == Err::<
                Seq<u64>,
                BallotRefusal,
            >(BallotRefusal::Full)
        }),
{
    lemma_pl13_the_held_ballot(answers, max_selections, counted);
    let held = spec_held(answers, max_selections, counted);
    if max_selections == 0 && held.contains(answer) {
        let i = choose|i: int| 0 <= i < held.len() && held[i] == answer;
    }
}

/// PL-16. The tally counts a ballot exactly as it is sent: the ballot
/// `next_ballot` gives is for an open poll and an answer it has, names
/// answers of the poll alone, each once, and at most `max_selections` of
/// them, so it is not spoiled (PL-5) and nothing is cut from it (PL-6).
pub proof fn lemma_pl16_a_ballot_is_counted_as_sent(
    answers: Seq<u64>,
    max_selections: u64,
    closed: bool,
    counted: Seq<u64>,
    answer: u64,
)
    ensures
        spec_next_ballot(answers, max_selections, closed, counted, answer) matches Ok(ballot) ==> {
            &&& !closed
            &&& answers.contains(answer)
            &&& ballot.len() <= max_selections
            &&& ballot.no_duplicates()
            &&& forall|i: int| 0 <= i < ballot.len() ==> answers.contains(#[trigger] ballot[i])
            &&& !spec_spoiled(answers, ballot)
            &&& spec_ballot(answers, max_selections, ballot) == ballot
        },
{
    let held = spec_held(answers, max_selections, counted);
    lemma_pl13_the_held_ballot(answers, max_selections, counted);
    if let Ok(ballot) = spec_next_ballot(answers, max_selections, closed, counted, answer) {
        assert(held.take(held.len() as int) =~= held);
        if held.contains(answer) {
            lemma_without_upto(held, answer, held.len());
        } else if max_selections != 1 {
            lemma_push_new(held, answer);
        }
        assert forall|i: int| 0 <= i < ballot.len() implies answers.contains(
            #[trigger] ballot[i],
        ) by {
            assert(ballot.contains(ballot[i]));
        }
    }
}

/// A list with one more entry holds what it held and the new entry.
proof fn lemma_push_holds(list: Seq<u64>, key: u64)
    ensures
        forall|k: u64| #[trigger] list.push(key).contains(k) <==> list.contains(k) || k == key,
{
    let grown = list.push(key);
    assert forall|k: u64| #[trigger] grown.contains(k) <==> list.contains(k) || k == key by {
        if list.contains(k) {
            let i = choose|i: int| 0 <= i < list.len() && list[i] == k;
            assert(grown[i] == k);
        }
        if k == key {
            assert(grown[list.len() as int] == k);
        }
        if grown.contains(k) {
            let i = choose|i: int| 0 <= i < grown.len() && grown[i] == k;
        }
    }
}

/// The answers counted for a user among the poll's first `n` are exactly
/// those of them whose list of votes holds the user (PL-19).
proof fn lemma_counted_upto(
    answers: Seq<u64>,
    max_selections: u64,
    responses: Seq<PollResponse>,
    closed_at: Option<u64>,
    user: u64,
    n: nat,
)
    requires
        n <= answers.len(),
    ensures
        forall|k: u64| #[trigger]
            spec_counted_upto(answers, max_selections, responses, closed_at, user, n).contains(k)
                <==> answers.take(n as int).contains(k) && spec_votes(
                answers,
                max_selections,
                responses,
                closed_at,
                k,
            ).contains(user),
        spec_counted_upto(answers, max_selections, responses, closed_at, user, n).len() <= n,
    decreases n,
{
    if n > 0 {
        let before = spec_counted_upto(
            answers,
            max_selections,
            responses,
            closed_at,
            user,
            (n - 1) as nat,
        );
        let last = answers[n - 1];
        lemma_counted_upto(answers, max_selections, responses, closed_at, user, (n - 1) as nat);
        lemma_push_holds(before, last);
        assert forall|k: u64|
            answers.take(n as int).contains(k) <==> answers.take(n - 1).contains(k) || last
                == k by {
            lemma_take_contains_step(answers, n, k);
        }
    } else {
        assert(answers.take(0) =~= Seq::<u64>::empty());
    }
}

/// PL-18. No vote before the back-fill ended, or after it failed: while
/// the poll's related events are being back-filled the vote is refused as
/// `Loading`, and after a failed back-fill as `Incomplete`, whatever the
/// events held, the responses queued and the answer are. A ballot is sent
/// only after a complete back-fill, and then it is `spec_next_ballot`'s
/// over the ballot the vote starts from, with its refusals passed on.
pub proof fn lemma_pl18_no_vote_before_the_backfill_ended(
    answers: Seq<u64>,
    max_selections: u64,
    creator: u64,
    ends: Seq<PollEnd>,
    responses: Seq<PollResponse>,
    own: u64,
    backfill: Backfill,
    queued: Seq<Vec<u64>>,
    answer: u64,
)
    ensures
        ({
            let vote = spec_vote_ballot(
                answers,
                max_selections,
                creator,
                ends,
                responses,
                own,
                backfill,
                queued,
                answer,
            );
            let closed_at = spec_closed_at(creator, ends);
            let toggle = spec_next_ballot(
                answers,
                max_selections,
                closed_at is Some,
                spec_vote_start(
                    spec_counted(answers, max_selections, responses, closed_at, own),
                    queued,
                ),
                answer,
            );
            &&& backfill is Loading ==> vote == Err::<Seq<u64>, VoteRefusal>(VoteRefusal::Loading)
            &&& backfill is Failed ==> vote == Err::<Seq<u64>, VoteRefusal>(VoteRefusal::Incomplete)
            &&& vote is Ok ==> backfill is Complete
            &&& backfill is Complete ==> (toggle matches Ok(ballot) ==> vote == Ok::<
                Seq<u64>,
                VoteRefusal,
            >(ballot))
            &&& backfill is Complete ==> (toggle matches Err(refusal) ==> vote == Err::<
                Seq<u64>,
                VoteRefusal,
            >(VoteRefusal::Ballot(refusal)))
        }),
{
}

/// PL-19. The ballot a vote starts from: with no response of the account's
/// own on its way, the answers the tally counts the account for, which are
/// exactly the poll's answers whose list of votes holds the account; and
/// otherwise the selections of the response queued last, whatever the
/// tally counts.
pub proof fn lemma_pl19_the_ballot_a_vote_starts_from(
    answers: Seq<u64>,
    max_selections: u64,
    responses: Seq<PollResponse>,
    closed_at: Option<u64>,
    own: u64,
    queued: Seq<Vec<u64>>,
    last: Vec<u64>,
    key: u64,
)
    ensures
        ({
            let counted = spec_counted(answers, max_selections, responses, closed_at, own);
            &&& spec_vote_start(counted, Seq::empty()) == counted
            &&& spec_vote_start(counted, queued.push(last)) == last@
            &&& counted.contains(key) <==> answers.contains(key) && spec_votes(
                answers,
                max_selections,
                responses,
                closed_at,
                key,
            ).contains(own)
            &&& counted.len() <= answers.len()
        }),
{
    lemma_counted_upto(answers, max_selections, responses, closed_at, own, answers.len());
    assert(answers.take(answers.len() as int) =~= answers);
}

/// PL-19. A second toggle keeps the first one's answer. The ballot a first
/// toggle queued is held as it is when the next vote starts from it. So a
/// second toggle that takes an answer out leaves every other answer of the
/// queued ballot, and one that puts an answer in, in a poll of more than
/// one selection with room left, keeps every answer of the queued ballot
/// beside the new one.
pub proof fn lemma_pl19_a_second_toggle_keeps_the_first(
    answers: Seq<u64>,
    max_selections: u64,
    counted: Seq<u64>,
    first: u64,
    second: u64,
    key: u64,
)
    requires
        spec_next_ballot(answers, max_selections, false, counted, first) is Ok,
        answers.contains(second),
    ensures
        ({
            let queued = spec_next_ballot(answers, max_selections, false, counted, first)->Ok_0;
            let next = spec_next_ballot(answers, max_selections, false, queued, second);
            &&& spec_held(answers, max_selections, queued) == queued
            &&& queued.contains(second) ==> (next matches Ok(ballot) && (ballot.contains(key)
                <==> queued.contains(key) && key != second))
            &&& !queued.contains(second) && max_selections != 1 && queued.len() < max_selections
                ==> (next matches Ok(ballot) && (ballot.contains(key) <==> queued.contains(key)
                || key == second))
        }),
{
    let queued = spec_next_ballot(answers, max_selections, false, counted, first)->Ok_0;
    lemma_pl16_a_ballot_is_counted_as_sent(answers, max_selections, false, counted, first);
    lemma_pl13_the_held_ballot(answers, max_selections, queued);
    lemma_pl14_toggling_takes_out_or_puts_in(answers, max_selections, queued, second, key);
}

/// PL-17. A drafted poll that can be sent: its question is not blank, it
/// has 1 to 20 answers and none is blank, and one user may select from 1 to
/// as many answers as it has. So the poll has every answer the draft lists
/// (PL-10). An empty text is blank.
pub proof fn lemma_pl17_a_draft_that_is_sent(
    question: Seq<u8>,
    answers: Seq<Seq<u8>>,
    max_selections: u64,
    listed: Seq<u64>,
)
    requires
        listed.len() == answers.len(),
    ensures
        spec_blank(Seq::<u8>::empty()),
        spec_draft_fault(question, answers, max_selections) is None <==> {
            &&& !spec_blank(question)
            &&& 1 <= answers.len() <= 20
            &&& forall|i: int| 0 <= i < answers.len() ==> !spec_blank(#[trigger] answers[i])
            &&& 1 <= max_selections <= answers.len()
        },
        spec_draft_fault(question, answers, max_selections) is None ==> spec_answers(listed)
            == listed,
{
}

/// PL-17. Reasons: a draft that cannot be sent is refused with the first
/// failing condition, in the order of `DraftFault`'s variants.
pub proof fn lemma_pl17_the_first_fault_is_reported(
    question: Seq<u8>,
    answers: Seq<Seq<u8>>,
    max_selections: u64,
)
    ensures
        ({
            let fault = spec_draft_fault(question, answers, max_selections);
            let counted = !spec_blank(question) && 1 <= answers.len() <= 20;
            let none_blank = forall|i: int|
                0 <= i < answers.len() ==> !spec_blank(#[trigger] answers[i]);
            &&& fault == Some(DraftFault::NoQuestion) <==> spec_blank(question)
            &&& fault == Some(DraftFault::NoAnswers) <==> !spec_blank(question) && answers.len()
                == 0
            &&& fault == Some(DraftFault::TooManyAnswers) <==> !spec_blank(question)
                && answers.len() > 20
            &&& fault == Some(DraftFault::BlankAnswer) <==> counted && !none_blank
            &&& fault == Some(DraftFault::NoSelections) <==> counted && none_blank && max_selections
                == 0
            &&& fault == Some(DraftFault::TooManySelections) <==> counted && none_blank
                && max_selections > answers.len()
        }),
{
}

} // verus!
