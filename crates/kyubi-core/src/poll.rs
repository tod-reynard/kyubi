// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The poll tally: which responses to a poll count, and for which answers.
//!
//! Component 26 of [verification.md](../../../docs/verification.md),
//! properties PL-1 to PL-12. The rules are MSC3381's (read 2026-12-03 from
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
use vstd::prelude::*;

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

/// The most answers a poll has (MSC3381).
pub const MAX_ANSWERS: usize = 20;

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

} // verus!
