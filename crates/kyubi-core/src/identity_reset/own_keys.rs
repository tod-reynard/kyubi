// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Asking for the account's own keys again: whether an account whose own
//! device reads as unverified asks the server for its own user's keys once
//! more, and after which wait (D393).
//!
//! Properties IR-20 to IR-24 of component 106 of
//! [verification.md](../../../../docs/verification.md). matrix-sdk 0.20.1 may
//! handle an older answer to a key query last, which puts the device's
//! unsigned copy back, and nothing asks again until the user's keys change
//! (bug B336). An account that holds its private self-signing key could have
//! signed its device, so the reading is almost always stale.
//!
//! The account's actor keeps one [`OwnKeys`], which starts as
//! [`OwnKeys::start`] says, and at most one timer and one request. It reads
//! the [`OwnKeysFacts`] afresh, calls [`own_keys_step`], keeps the state it
//! gets back and carries out the action, if there is one:
//!
//! - with [`OwnKeysInput::Read`] at its start and whenever one of the facts
//!   may have changed: the device's state, the private keys, the stage of an
//!   identity reset;
//! - with [`OwnKeysInput::Online`] when the account reaches its homeserver
//!   again after it had not: at the first answer to a sync of a run, and at
//!   the first one after sync had stopped or failed, or had rested for a
//!   reset;
//! - with [`OwnKeysInput::WaitOver`] when the timer ends;
//! - with [`OwnKeysInput::Answered`] when the request ended, however it did,
//!   and what it changed can be read.
//!
//! [`OwnKeysAction::Wait`] sets the timer, in place of one still going. A
//! timer that ends when nothing waits for it counts as a `Read`, so none has
//! to be stopped. The waits are the same for every account and start from the
//! account's own readings, so nothing is sent for several accounts at once
//! (D11).
#[cfg(verus_only)]
use super::spec_running;
use super::{Stage, is_running};
use vstd::prelude::*;

verus! {

/// IR-21. The wait before the first request, in milliseconds (D393).
pub const FIRST_WAIT_MS: u32 = 5_000;

/// IR-21. The wait before the second request, in milliseconds (D393).
pub const SECOND_WAIT_MS: u32 = 30_000;

/// IR-22. The most requests before the device has read as verified again or the
/// account has come back online (D393).
pub const MOST_ASKS: u8 = 2;

/// IR-22. How many requests count: none once the device reads as verified, and
/// none once the account has come back online.
pub closed spec fn spec_counted_asks(asked: u8, input: OwnKeysInput, facts: OwnKeysFacts) -> u8 {
    if facts.device is Verified || input is Online {
        0
    } else {
        asked
    }
}

/// IR-20. Whether another request is wanted: the device is known to be
/// unverified, the account is known to hold its private self-signing key, no
/// identity reset runs, and fewer than [`MOST_ASKS`] requests count.
pub closed spec fn spec_wants_ask(asked: u8, facts: OwnKeysFacts) -> bool {
    &&& facts.device is Unverified
    &&& facts.holds_key == Some(true)
    &&& !spec_running(facts.reset)
    &&& asked < MOST_ASKS
}

/// IR-21. The wait before the request that follows `asked` others.
pub closed spec fn spec_wait_ms(asked: u8) -> u32 {
    if asked == 0 {
        FIRST_WAIT_MS
    } else {
        SECOND_WAIT_MS
    }
}

/// IR-20 to IR-24. The whole rule. A request that is out is waited for, or
/// dropped when a reset runs. Otherwise nothing is under way where no request
/// is wanted; a wait that is over gets the request; a wait that goes on is
/// left alone; and else a new wait begins. Coming back online is a reading
/// before which the count is set to 0.
pub closed spec fn spec_own_keys(state: OwnKeys, input: OwnKeysInput, facts: OwnKeysFacts) -> (
    OwnKeys,
    Option<OwnKeysAction>,
) {
    let asked = spec_counted_asks(state.asked, input, facts);
    if state.work is Asking && !(input is Answered) {
        if spec_running(facts.reset) {
            (OwnKeys { asked, work: OwnKeysWork::Nothing }, Some(OwnKeysAction::DropRequest))
        } else {
            (OwnKeys { asked, work: OwnKeysWork::Asking }, None)
        }
    } else if !spec_wants_ask(asked, facts) {
        (OwnKeys { asked, work: OwnKeysWork::Nothing }, None)
    } else if state.work is Waiting && input is WaitOver {
        (OwnKeys { asked: (asked + 1) as u8, work: OwnKeysWork::Asking }, Some(OwnKeysAction::Ask))
    } else if state.work is Waiting {
        (OwnKeys { asked, work: OwnKeysWork::Waiting }, None)
    } else {
        (
            OwnKeys { asked, work: OwnKeysWork::Waiting },
            Some(OwnKeysAction::Wait { ms: spec_wait_ms(asked) }),
        )
    }
}

/// The state an account's actor starts with: nothing asked, nothing under way.
pub closed spec fn spec_own_start() -> OwnKeys {
    OwnKeys { asked: 0, work: OwnKeysWork::Nothing }
}

/// A state, for the cases in values.
pub closed spec fn spec_kept(asked: u8, work: OwnKeysWork) -> OwnKeys {
    OwnKeys { asked, work }
}

/// The state after a run of inputs from [`spec_own_start`], each with the
/// facts read for it.
pub closed spec fn spec_own_run(inputs: Seq<(OwnKeysInput, OwnKeysFacts)>) -> OwnKeys
    decreases inputs.len(),
{
    if inputs.len() == 0 {
        spec_own_start()
    } else {
        spec_own_keys(spec_own_run(inputs.drop_last()), inputs.last().0, inputs.last().1).0
    }
}

/// The action the `i`-th input of a run gets.
pub closed spec fn spec_own_action_at(inputs: Seq<(OwnKeysInput, OwnKeysFacts)>, i: int) -> Option<
    OwnKeysAction,
> {
    spec_own_keys(spec_own_run(inputs.take(i)), inputs[i].0, inputs[i].1).1
}

/// IR-22. How many requests a run makes from its `from`-th input on, counted
/// from the actions alone.
pub closed spec fn spec_asks_from(inputs: Seq<(OwnKeysInput, OwnKeysFacts)>, from: int) -> nat
    decreases inputs.len(),
{
    if inputs.len() == 0 || inputs.len() <= from {
        0
    } else {
        let before = spec_asks_from(inputs.drop_last(), from);
        if spec_own_action_at(inputs, inputs.len() - 1) == Some(OwnKeysAction::Ask) {
            before + 1
        } else {
            before
        }
    }
}

/// IR-21. Whether input `i` of a run began the wait that is over at input
/// `j`: it got a `Wait`, no timer ended and nothing was done in between, and
/// from the one to the other every reading was of an unverified device, the
/// private key held and no reset.
pub closed spec fn spec_waited_since(
    inputs: Seq<(OwnKeysInput, OwnKeysFacts)>,
    i: int,
    j: int,
) -> bool {
    &&& 0 <= i < j < inputs.len()
    &&& spec_own_action_at(inputs, i) == Some(OwnKeysAction::Wait { ms: 5_000 })
        || spec_own_action_at(inputs, i) == Some(OwnKeysAction::Wait { ms: 30_000 })
    &&& inputs[j].0 is WaitOver
    &&& forall|n: int|
        i < n < j ==> !((#[trigger] inputs[n]).0 is WaitOver) && spec_own_action_at(
            inputs,
            n,
        ) is None
    &&& forall|n: int|
        i <= n <= j ==> (#[trigger] inputs[n]).1.device is Unverified && inputs[n].1.holds_key
            == Some(true) && inputs[n].1.reset is Idle
}

/// IR-24. Whether input `m` of a run ends the request that input `i` made: it
/// says that the request ended, or drops it.
pub closed spec fn spec_request_ended_at(
    inputs: Seq<(OwnKeysInput, OwnKeysFacts)>,
    i: int,
    m: int,
) -> bool {
    &&& i < m < inputs.len()
    &&& inputs[m].0 is Answered || spec_own_action_at(inputs, m) == Some(OwnKeysAction::DropRequest)
}

/// What the account's own device reads as.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OwnDevice {
    /// Not known: the SDK holds no own device or no identity of the account
    /// yet, or its read of the device failed.
    Unknown,
    /// Not signed by the account's own identity, or the SDK's read of that
    /// identity failed, which it does not tell apart.
    Unverified,
    /// Signed by the account's own identity.
    Verified,
}

/// What the account says about itself at the moment of an input.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct OwnKeysFacts {
    /// What the own device reads as.
    pub device: OwnDevice,
    /// Whether the account holds its private self-signing key, `None` when
    /// that could not be read.
    pub holds_key: Option<bool>,
    /// Where the account's identity reset stands.
    pub reset: Stage,
}

/// What happened.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OwnKeysInput {
    /// The account starts, or one of the facts may have changed.
    Read,
    /// The account reaches its homeserver again after it had not. The first
    /// time in a run counts, and so does the first time after sync rested for
    /// a reset. It is a `Read` too: none is needed beside it.
    Online,
    /// The timer that [`OwnKeysAction::Wait`] set has ended.
    WaitOver,
    /// The request that [`OwnKeysAction::Ask`] made has ended: answered,
    /// failed, or never sent.
    Answered,
}

/// What is under way.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OwnKeysWork {
    /// Neither a wait nor a request.
    Nothing,
    /// The timer runs, and a request may follow it.
    Waiting,
    /// A request is out.
    Asking,
}

/// What the account's actor keeps. It keeps no value but the one
/// [`own_keys_step`] gave it last, from [`OwnKeys::start`] on, and stores none.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct OwnKeys {
    /// How many requests were made since the device last read as verified or
    /// the account last came back online, whichever was later.
    pub asked: u8,
    /// What is under way.
    pub work: OwnKeysWork,
}

/// What the account's actor does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OwnKeysAction {
    /// Set the timer to `ms` milliseconds from now, in place of any other.
    Wait {
        /// How long.
        ms: u32,
    },
    /// Ask the server for the keys of the account's own user, once.
    Ask,
    /// Give up the request that is out, so that its answer is not handled,
    /// before the reset goes on. It feeds no [`OwnKeysInput::Answered`].
    DropRequest,
}

impl OwnKeys {
    /// What an account's actor starts with.
    ///
    /// IR-22: nothing was asked. IR-12: no precondition, never panics.
    pub fn start() -> (r: OwnKeys)
        ensures
            r == spec_own_start(),
            r.asked == 0,
            r.work is Nothing,
    {
        OwnKeys { asked: 0, work: OwnKeysWork::Nothing }
    }
}

/// Decides whether the account asks the server for its own user's keys again:
/// the state to keep, and what to do, if anything.
///
/// - IR-20: `Ask` answers exactly the end of a wait, where the device still
///   reads as unverified, the private self-signing key is held, no identity
///   reset runs and fewer than two requests count. A device that healed
///   meanwhile, a key that could not be read and a device that is not known
///   send nothing.
/// - IR-21: a `Wait` begins exactly where a request is wanted and neither a
///   wait nor a request is under way any more: 5 s before the first request,
///   30 s before the second. One that goes on is not begun again.
/// - IR-22: the count is 0 at a reading as verified and at `Online`, one more
///   at an `Ask`, and else as it was, so after two requests there is no third
///   until the device has read as verified or the account has come back online.
///   `Online` is otherwise a `Read`: a wait under way goes on, to the end it
///   had, and the request after it is the first of two again; a request that
///   is out stays the only one, and no longer counts.
/// - IR-23: while a reset runs there is no wait and no request, and one that is
///   out is dropped.
/// - IR-24: a request is out from its `Ask` until it ended or was dropped,
///   and no other is made meanwhile.
/// - IR-12: the function has no precondition and never panics, and its answer
///   depends only on its arguments.
pub fn own_keys_step(state: OwnKeys, input: OwnKeysInput, facts: OwnKeysFacts) -> (r: (
    OwnKeys,
    Option<OwnKeysAction>,
))
    ensures
        r == spec_own_keys(state, input, facts),
        // IR-20. When it asks.
        r.1 == Some(OwnKeysAction::Ask) <==> state.work is Waiting && input is WaitOver
            && facts.device is Unverified && facts.holds_key == Some(true) && facts.reset is Idle
            && (state.asked == 0 || state.asked == 1),
        // IR-21. The two waits, and no other.
        r.1 == Some(OwnKeysAction::Wait { ms: 5_000 }) <==> (state.work is Nothing
            || state.work is Asking && input is Answered) && facts.device is Unverified
            && facts.holds_key == Some(true) && facts.reset is Idle && (state.asked == 0
            || input is Online),
        r.1 == Some(OwnKeysAction::Wait { ms: 30_000 }) <==> (state.work is Nothing
            || state.work is Asking && input is Answered) && facts.device is Unverified
            && facts.holds_key == Some(true) && facts.reset is Idle && state.asked == 1 && !(
        input is Online),
        r.1 matches Some(OwnKeysAction::Wait { ms }) ==> ms == 5_000 || ms == 30_000,
        // IR-22. The count.
        facts.device is Verified ==> r.0.asked == 0,
        input is Online ==> r.0.asked == 0,
        r.1 == Some(OwnKeysAction::Ask) ==> r.0.asked == state.asked + 1,
        !(facts.device is Verified) && !(input is Online) && r.1 != Some(OwnKeysAction::Ask)
            ==> r.0.asked == state.asked,
        // IR-23. Nothing beside a reset.
        r.1 == Some(OwnKeysAction::DropRequest) <==> state.work is Asking && !(input is Answered)
            && !(facts.reset is Idle),
        !(facts.reset is Idle) ==> r.0.work is Nothing,
        // IR-24. What is under way afterwards; else it is nothing.
        r.0.work is Asking <==> r.1 == Some(OwnKeysAction::Ask) || state.work is Asking && !(
        input is Answered) && facts.reset is Idle,
        r.0.work is Waiting <==> facts.device is Unverified && facts.holds_key == Some(true)
            && facts.reset is Idle && (state.asked == 0 || state.asked == 1 || input is Online) && (
        state.work is Nothing || state.work is Waiting && !(input is WaitOver)
            || state.work is Asking && input is Answered),
{
    let resetting = is_running(facts.reset);
    let verified = matches!(facts.device, OwnDevice::Verified);
    let online = matches!(input, OwnKeysInput::Online);
    let asked = if verified || online {
        0
    } else {
        state.asked
    };
    if matches!(state.work, OwnKeysWork::Asking) && !matches!(input, OwnKeysInput::Answered) {
        return if resetting {
            (OwnKeys { asked, work: OwnKeysWork::Nothing }, Some(OwnKeysAction::DropRequest))
        } else {
            (OwnKeys { asked, work: OwnKeysWork::Asking }, None)
        };
    }
    let unverified = matches!(facts.device, OwnDevice::Unverified);
    let holds_key = matches!(facts.holds_key, Some(true));
    let wanted = unverified && holds_key && !resetting && asked < MOST_ASKS;
    if !wanted {
        (OwnKeys { asked, work: OwnKeysWork::Nothing }, None)
    } else if !matches!(state.work, OwnKeysWork::Waiting) {
        let ms = if asked == 0 {
            FIRST_WAIT_MS
        } else {
            SECOND_WAIT_MS
        };
        (OwnKeys { asked, work: OwnKeysWork::Waiting }, Some(OwnKeysAction::Wait { ms }))
    } else if matches!(input, OwnKeysInput::WaitOver) {
        (OwnKeys { asked: asked + 1, work: OwnKeysWork::Asking }, Some(OwnKeysAction::Ask))
    } else {
        (OwnKeys { asked, work: OwnKeysWork::Waiting }, None)
    }
}

/// IR-20, IR-21, IR-22. D393 in values: a device that was recovered and reads
/// as unverified is asked for after 5 s, again after another 30 s, and then
/// left alone, until it has read as verified or the account has come back
/// online; and each way in which a reading speaks against a request.
pub proof fn lemma_ir20_the_run_of_a_stale_device_in_values()
    ensures
        ({
            let stale = OwnKeysFacts {
                device: OwnDevice::Unverified,
                holds_key: Some(true),
                reset: Stage::Idle,
            };
            let healed = OwnKeysFacts { device: OwnDevice::Verified, ..stale };
            let unknown = OwnKeysFacts { device: OwnDevice::Unknown, ..stale };
            let unread = OwnKeysFacts { holds_key: None, ..stale };
            let without = OwnKeysFacts { holds_key: Some(false), ..stale };
            // The two requests, and no third.
            &&& spec_own_keys(spec_kept(0, OwnKeysWork::Nothing), OwnKeysInput::Read, stale) == (
                spec_kept(0, OwnKeysWork::Waiting),
                Some(OwnKeysAction::Wait { ms: 5_000 }),
            )
            &&& spec_own_keys(spec_kept(0, OwnKeysWork::Waiting), OwnKeysInput::Read, stale) == (
                spec_kept(0, OwnKeysWork::Waiting),
                None::<OwnKeysAction>,
            )
            &&& spec_own_keys(spec_kept(0, OwnKeysWork::Waiting), OwnKeysInput::WaitOver, stale)
                == (spec_kept(1, OwnKeysWork::Asking), Some(OwnKeysAction::Ask))
            &&& spec_own_keys(spec_kept(1, OwnKeysWork::Asking), OwnKeysInput::Answered, stale) == (
                spec_kept(1, OwnKeysWork::Waiting),
                Some(OwnKeysAction::Wait { ms: 30_000 }),
            )
            &&& spec_own_keys(spec_kept(1, OwnKeysWork::Waiting), OwnKeysInput::WaitOver, stale)
                == (spec_kept(2, OwnKeysWork::Asking), Some(OwnKeysAction::Ask))
            &&& spec_own_keys(spec_kept(2, OwnKeysWork::Asking), OwnKeysInput::Answered, stale) == (
                spec_kept(2, OwnKeysWork::Nothing),
                None::<OwnKeysAction>,
            )
            &&& spec_own_keys(spec_kept(2, OwnKeysWork::Nothing), OwnKeysInput::Read, stale) == (
                spec_kept(2, OwnKeysWork::Nothing),
                None::<OwnKeysAction>,
            )
            // Verified in between: from the start again.
            &&& spec_own_keys(spec_kept(2, OwnKeysWork::Nothing), OwnKeysInput::Read, healed) == (
                spec_kept(0, OwnKeysWork::Nothing),
                None::<OwnKeysAction>,
            )
            &&& spec_own_keys(spec_kept(1, OwnKeysWork::Asking), OwnKeysInput::Answered, healed)
                == (
                spec_kept(0, OwnKeysWork::Nothing),
                None::<OwnKeysAction>,
            )
            // Both spent while the server was out of reach, then online: from
            // the start again.
            &&& spec_own_keys(spec_kept(2, OwnKeysWork::Nothing), OwnKeysInput::Online, stale) == (
                spec_kept(0, OwnKeysWork::Waiting),
                Some(OwnKeysAction::Wait { ms: 5_000 }),
            )
            // Online during a wait: the same wait, and its request is the first.
            &&& spec_own_keys(spec_kept(1, OwnKeysWork::Waiting), OwnKeysInput::Online, stale) == (
                spec_kept(0, OwnKeysWork::Waiting),
                None::<OwnKeysAction>,
            )
            // Online while a request is out: no other beside it, and two after.
            &&& spec_own_keys(spec_kept(2, OwnKeysWork::Asking), OwnKeysInput::Online, stale) == (
                spec_kept(0, OwnKeysWork::Asking),
                None::<OwnKeysAction>,
            )
            &&& spec_own_keys(spec_kept(0, OwnKeysWork::Asking), OwnKeysInput::Answered, stale) == (
                spec_kept(0, OwnKeysWork::Waiting),
                Some(OwnKeysAction::Wait { ms: 5_000 }),
            )
            // Online with a device that needs nothing: nothing.
            &&& spec_own_keys(spec_kept(2, OwnKeysWork::Nothing), OwnKeysInput::Online, healed) == (
                spec_kept(0, OwnKeysWork::Nothing),
                None::<OwnKeysAction>,
            )
            // Healed during a wait, or a reading that says nothing: no request.
            &&& spec_own_keys(spec_kept(1, OwnKeysWork::Waiting), OwnKeysInput::WaitOver, healed)
                == (spec_kept(0, OwnKeysWork::Nothing), None::<OwnKeysAction>)
            &&& spec_own_keys(spec_kept(0, OwnKeysWork::Waiting), OwnKeysInput::WaitOver, unknown)
                == (spec_kept(0, OwnKeysWork::Nothing), None::<OwnKeysAction>)
            &&& spec_own_keys(spec_kept(1, OwnKeysWork::Waiting), OwnKeysInput::WaitOver, unread)
                == (spec_kept(1, OwnKeysWork::Nothing), None::<OwnKeysAction>)
            &&& spec_own_keys(spec_kept(0, OwnKeysWork::Nothing), OwnKeysInput::Read, without) == (
                spec_kept(0, OwnKeysWork::Nothing),
                None::<OwnKeysAction>,
            )
            // Not known is not verified: the count stays.
            &&& spec_own_keys(spec_kept(2, OwnKeysWork::Nothing), OwnKeysInput::Read, unknown) == (
                spec_kept(2, OwnKeysWork::Nothing),
                None::<OwnKeysAction>,
            )
        }),
{
}

/// IR-21. Over any run of inputs from the start, each request follows a wait
/// of 5 or 30 s that began for it, was let run to its end, and during which
/// every reading spoke for the request.
pub proof fn lemma_ir21_each_request_follows_its_wait(
    inputs: Seq<(OwnKeysInput, OwnKeysFacts)>,
    j: int,
)
    requires
        0 <= j < inputs.len(),
        spec_own_action_at(inputs, j) == Some(OwnKeysAction::Ask),
    ensures
        exists|i: int| #[trigger] spec_waited_since(inputs, i, j),
{
    hide(spec_own_run);
    let i = lemma_a_wait_began(inputs, j);
    assert(spec_waited_since(inputs, i, j));
}

/// IR-22. Over any run of inputs from the start, a stretch in which no reading
/// is of a verified device and the account does not come back online holds at
/// most two requests, wherever it begins and however often anything is read,
/// times out or fails. So a run makes at most two for its start, two for each
/// reading as verified and two for each return of the connection.
pub proof fn lemma_ir22_two_requests_until_verified_or_online(
    inputs: Seq<(OwnKeysInput, OwnKeysFacts)>,
    from: int,
)
    requires
        0 <= from <= inputs.len(),
        forall|n: int|
            from <= n < inputs.len() ==> !((#[trigger] inputs[n]).1.device is Verified) && !(
            inputs[n].0 is Online),
    ensures
        spec_asks_from(inputs, from) <= 2,
{
    lemma_asks_are_counted(inputs, from);
}

/// IR-22, IR-24. Coming back online is a reading that forgets the requests
/// made so far, and nothing more: what follows does not depend on the count,
/// and is what a `Read` gets after no request. It makes no request itself. A
/// wait or a request that is under way is still the only one, and an account
/// whose device is stale always has one of the two afterwards, however many
/// requests were spent before.
pub proof fn lemma_ir22_coming_online_heals_a_spent_count(
    state: OwnKeys,
    spent: u8,
    facts: OwnKeysFacts,
)
    ensures
        ({
            let online = spec_own_keys(state, OwnKeysInput::Online, facts);
            &&& online == spec_own_keys(spec_kept(0, state.work), OwnKeysInput::Read, facts)
            &&& online == spec_own_keys(spec_kept(spent, state.work), OwnKeysInput::Online, facts)
            &&& online.1 != Some(OwnKeysAction::Ask)
            &&& facts.device is Unverified && facts.holds_key == Some(true) && facts.reset is Idle
                ==> {
                &&& online.0.work is Waiting || online.0.work is Asking
                &&& state.work is Nothing || online.0.work == state.work && online.1 is None
            }
        }),
{
}

/// IR-23. One step that is given a running reset (one at which another
/// confirmation is refused as `Busy`, IR-10) leaves nothing under way: whatever
/// was, it leaves neither a wait nor a request, begins none, and drops a
/// request that is out unless it has just ended. The count is kept, but for
/// `Online`, so the reading at the end of the reset brings back the wait it
/// would have had, and no more requests.
///
/// It says nothing of the time before that step: that the reading comes before
/// the reset's first call, and that the dropped request has ended by then, is
/// the actor's.
pub proof fn lemma_ir23_a_step_beside_a_reset_leaves_nothing_under_way(
    state: OwnKeys,
    input: OwnKeysInput,
    facts: OwnKeysFacts,
    after: OwnKeysFacts,
)
    requires
        super::spec_step(
            facts.reset,
            super::ResetInput::Confirm { verifying: false, recovering: false },
        ).1 == Some(super::ResetAction::Refuse(super::Why::Busy)),
        facts.device is Unverified,
        after.device is Unverified,
        after.holds_key == Some(true),
        after.reset is Idle,
    ensures
        ({
            let during = spec_own_keys(state, input, facts);
            let ended = spec_own_keys(during.0, OwnKeysInput::Read, after);
            &&& during.0.work is Nothing
            &&& during.1 is None || during.1 == Some(OwnKeysAction::DropRequest)
            &&& state.work is Asking && !(input is Answered) ==> during.1 == Some(
                OwnKeysAction::DropRequest,
            )
            &&& state.asked == 0 || input is Online ==> ended.1 == Some(
                OwnKeysAction::Wait { ms: 5_000 },
            )
            &&& state.asked == 1 && !(input is Online) ==> ended.1 == Some(
                OwnKeysAction::Wait { ms: 30_000 },
            )
            &&& state.asked == 2 && !(input is Online) ==> ended.1 is None
                && ended.0.work is Nothing
        }),
{
}

/// IR-24. One request at a time: over any run of inputs from the start,
/// between two requests there is an input that ended the first one.
pub proof fn lemma_ir24_one_request_at_a_time(
    inputs: Seq<(OwnKeysInput, OwnKeysFacts)>,
    i: int,
    j: int,
)
    requires
        0 <= i < j < inputs.len(),
        spec_own_action_at(inputs, i) == Some(OwnKeysAction::Ask),
        spec_own_action_at(inputs, j) == Some(OwnKeysAction::Ask),
    ensures
        exists|m: int| m < j && #[trigger] spec_request_ended_at(inputs, i, m),
{
    if forall|m: int| m < j ==> !#[trigger] spec_request_ended_at(inputs, i, m) {
        lemma_out_until_ended(inputs, i, j);
    }
}

/// The state before a run's first input.
proof fn lemma_own_run_start(inputs: Seq<(OwnKeysInput, OwnKeysFacts)>)
    ensures
        spec_own_run(inputs.take(0)) == spec_own_start(),
{
}

/// The state after one input more of a run.
proof fn lemma_own_run_step(inputs: Seq<(OwnKeysInput, OwnKeysFacts)>, k: int)
    requires
        0 <= k < inputs.len(),
    ensures
        spec_own_run(inputs.take(k + 1)) == spec_own_keys(
            spec_own_run(inputs.take(k)),
            inputs[k].0,
            inputs[k].1,
        ).0,
{
    assert(inputs.take(k + 1).drop_last() =~= inputs.take(k));
}

/// For IR-21: whether input `i` of a run began a wait that still goes on before
/// input `k`, with every reading since then speaking for the request.
spec fn spec_waits_since(inputs: Seq<(OwnKeysInput, OwnKeysFacts)>, i: int, k: int) -> bool {
    &&& 0 <= i < k <= inputs.len()
    &&& spec_own_action_at(inputs, i) == Some(OwnKeysAction::Wait { ms: 5_000 })
        || spec_own_action_at(inputs, i) == Some(OwnKeysAction::Wait { ms: 30_000 })
    &&& forall|n: int|
        i < n < k ==> !((#[trigger] inputs[n]).0 is WaitOver) && spec_own_action_at(
            inputs,
            n,
        ) is None
    &&& forall|n: int|
        i <= n < k ==> (#[trigger] inputs[n]).1.device is Unverified && inputs[n].1.holds_key
            == Some(true) && inputs[n].1.reset is Idle
}

/// For IR-21: a state that waits has an input that began the wait.
proof fn lemma_a_wait_began(inputs: Seq<(OwnKeysInput, OwnKeysFacts)>, k: int) -> (i: int)
    requires
        0 <= k <= inputs.len(),
        spec_own_run(inputs.take(k)).work is Waiting,
    ensures
        spec_waits_since(inputs, i, k),
    decreases k,
{
    // An unfolded run names the input before it, which triggers the
    // quantifiers of `spec_waits_since`, which name the run before that.
    hide(spec_own_run);
    if k == 0 {
        lemma_own_run_start(inputs);
        0
    } else {
        lemma_own_run_step(inputs, k - 1);
        if spec_own_run(inputs.take(k - 1)).work is Waiting {
            lemma_a_wait_began(inputs, k - 1)
        } else {
            k - 1
        }
    }
}

/// For IR-22: the count of the state is at most two after any run, and at least
/// the requests of the stretch, since nothing in it sets the count to 0.
proof fn lemma_asks_are_counted(inputs: Seq<(OwnKeysInput, OwnKeysFacts)>, from: int)
    requires
        0 <= from,
        forall|n: int|
            from <= n < inputs.len() ==> !((#[trigger] inputs[n]).1.device is Verified) && !(
            inputs[n].0 is Online),
    ensures
        spec_asks_from(inputs, from) <= spec_own_run(inputs).asked <= 2,
    decreases inputs.len(),
{
    if inputs.len() > 0 {
        lemma_asks_are_counted(inputs.drop_last(), from);
    }
}

/// For IR-24: a request is out as long as no input ended it.
proof fn lemma_out_until_ended(inputs: Seq<(OwnKeysInput, OwnKeysFacts)>, i: int, k: int)
    requires
        0 <= i < k <= inputs.len(),
        spec_own_action_at(inputs, i) == Some(OwnKeysAction::Ask),
        forall|m: int| m < k ==> !#[trigger] spec_request_ended_at(inputs, i, m),
    ensures
        spec_own_run(inputs.take(k)).work is Asking,
    decreases k,
{
    lemma_own_run_step(inputs, k - 1);
    if i < k - 1 {
        lemma_out_until_ended(inputs, i, k - 1);
        assert(!spec_request_ended_at(inputs, i, k - 1));
    }
}

} // verus!
