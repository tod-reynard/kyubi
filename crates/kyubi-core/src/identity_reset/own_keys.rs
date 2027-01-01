// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Asking for the keys of the account's own user: once after each return of
//! the connection (D396), and once more, or twice, while the account's own
//! device reads as unverified although it could have signed itself (D393); and
//! after which wait.
//!
//! Properties IR-20 to IR-26 of component 106 of
//! [verification.md](../../../../docs/verification.md). matrix-sdk 0.20.1 may
//! handle an older answer to a key query last, which puts the device's
//! unsigned copy back, and nothing asks again until the user's keys change
//! (bug B336). An account that holds its private self-signing key could have
//! signed its device, so the reading is almost always stale. And where a sync
//! connection begins, the SDK asks for the keys beside the first request, whose
//! answer names no changes, so a device that is added between the two answers
//! is missed (bug B457).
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
//! account's own readings and returns, so nothing is sent for several accounts
//! at once (D11).
#[cfg(verus_only)]
use super::spec_running;
use super::{Stage, is_running};
use vstd::prelude::*;

verus! {

/// IR-21. The wait before the first request, and before the one that a return
/// of the connection is owed, in milliseconds (D393, D396).
pub const FIRST_WAIT_MS: u32 = 5_000;

/// IR-21. The wait before the second request, in milliseconds (D393).
pub const SECOND_WAIT_MS: u32 = 30_000;

/// IR-22. The most requests that the account may sign after, before the device
/// has read as verified again or the account has come back online (D393).
pub const MOST_ASKS: u8 = 2;

/// IR-25. Whether a return of the connection still has to be asked for: the
/// account comes back online now, or it did and no request was made since.
pub closed spec fn spec_owes(owed: bool, input: OwnKeysInput) -> bool {
    owed || input is Online
}

/// IR-22. How many requests count: none once the device reads as verified, and
/// none while a return of the connection still has to be asked for.
pub closed spec fn spec_counted_asks(
    state: OwnKeys,
    input: OwnKeysInput,
    facts: OwnKeysFacts,
) -> u8 {
    if facts.device is Verified || spec_owes(state.owed, input) {
        0
    } else {
        state.asked
    }
}

/// IR-26. Whether the account may sign its device after the answer: the device
/// is known to be unverified, and the account is known to hold its private
/// self-signing key.
pub closed spec fn spec_may_sign(facts: OwnKeysFacts) -> bool {
    &&& facts.device is Unverified
    &&& facts.holds_key == Some(true)
}

/// IR-20. Whether a request is wanted: no identity reset runs, and either a
/// return of the connection still has to be asked for, or the account may sign
/// its device and fewer than [`MOST_ASKS`] requests count.
pub closed spec fn spec_wants_ask(asked: u8, owed: bool, facts: OwnKeysFacts) -> bool {
    &&& !spec_running(facts.reset)
    &&& owed || spec_may_sign(facts) && asked < MOST_ASKS
}

/// IR-21. The wait before the request that follows `asked` others.
pub closed spec fn spec_wait_ms(asked: u8) -> u32 {
    if asked == 0 {
        FIRST_WAIT_MS
    } else {
        SECOND_WAIT_MS
    }
}

/// IR-20 to IR-26. The whole rule. A request that is out is waited for, or
/// dropped when a reset runs. Otherwise nothing is under way where no request
/// is wanted; a wait that is over gets the request, which counts only where the
/// account may sign after it; a wait that goes on is left alone, unless the
/// account comes back online; and else a new wait begins. What a return of the
/// connection is owed is kept until a request is made.
pub closed spec fn spec_own_keys(state: OwnKeys, input: OwnKeysInput, facts: OwnKeysFacts) -> (
    OwnKeys,
    Option<OwnKeysAction>,
) {
    let owed = spec_owes(state.owed, input);
    let asked = spec_counted_asks(state, input, facts);
    let may_sign = spec_may_sign(facts);
    if state.work is Asking && !(input is Answered) {
        if spec_running(facts.reset) {
            (OwnKeys { asked, owed, work: OwnKeysWork::Nothing }, Some(OwnKeysAction::DropRequest))
        } else {
            (OwnKeys { asked, owed, work: OwnKeysWork::Asking }, None)
        }
    } else if !spec_wants_ask(asked, owed, facts) {
        (OwnKeys { asked, owed, work: OwnKeysWork::Nothing }, None)
    } else if state.work is Waiting && input is WaitOver {
        (
            OwnKeys {
                asked: if may_sign {
                    (asked + 1) as u8
                } else {
                    asked
                },
                owed: false,
                work: OwnKeysWork::Asking,
            },
            Some(OwnKeysAction::Ask { may_sign }),
        )
    } else if state.work is Waiting && !(input is Online) {
        (OwnKeys { asked, owed, work: OwnKeysWork::Waiting }, None)
    } else {
        (
            OwnKeys { asked, owed, work: OwnKeysWork::Waiting },
            Some(OwnKeysAction::Wait { ms: spec_wait_ms(asked) }),
        )
    }
}

/// The state an account's actor starts with: nothing asked, nothing owed,
/// nothing under way.
pub closed spec fn spec_own_start() -> OwnKeys {
    OwnKeys { asked: 0, owed: false, work: OwnKeysWork::Nothing }
}

/// A state, for the cases in values.
pub closed spec fn spec_kept(asked: u8, owed: bool, work: OwnKeysWork) -> OwnKeys {
    OwnKeys { asked, owed, work }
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

/// IR-22, IR-25. How many requests a run makes from its `from`-th input on
/// after which the account may sign, or how many after which it may not,
/// counted from the actions alone.
pub closed spec fn spec_asks_from(
    inputs: Seq<(OwnKeysInput, OwnKeysFacts)>,
    from: int,
    may_sign: bool,
) -> nat
    decreases inputs.len(),
{
    if inputs.len() == 0 || inputs.len() <= from {
        0
    } else {
        let before = spec_asks_from(inputs.drop_last(), from, may_sign);
        if spec_own_action_at(inputs, inputs.len() - 1) == Some(OwnKeysAction::Ask { may_sign }) {
            before + 1
        } else {
            before
        }
    }
}

/// IR-25. Whether the account came back online at input `m` of a run and made
/// no request after it and before input `k`.
pub closed spec fn spec_unasked_since(
    inputs: Seq<(OwnKeysInput, OwnKeysFacts)>,
    m: int,
    k: int,
) -> bool {
    &&& 0 <= m < k <= inputs.len()
    &&& inputs[m].0 is Online
    &&& forall|n: int|
        m < n < k ==> !(#[trigger] spec_own_action_at(inputs, n) matches Some(
            OwnKeysAction::Ask { .. },
        ))
}

/// IR-21. Whether input `i` of a run began the wait that is over at input
/// `j`: it got a `Wait`, no timer ended and nothing was done in between, no
/// reading from the one to the other was of a reset, and the wait was for a
/// request that was wanted all the time. That is one of 5 s for a return of
/// the connection at `i` or before it, or one during which every reading was
/// of an unverified device with the private key held.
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
        i < n < j ==> !((#[trigger] inputs[n]).0 is WaitOver) && !(inputs[n].0 is Online)
            && spec_own_action_at(inputs, n) is None
    &&& forall|n: int| i <= n <= j ==> (#[trigger] inputs[n]).1.reset is Idle
    &&& (spec_own_action_at(inputs, i) == Some(OwnKeysAction::Wait { ms: 5_000 }) && exists|m: int|
        m <= i && #[trigger] spec_unasked_since(inputs, m, j)) || forall|n: int|
        i <= n <= j ==> (#[trigger] inputs[n]).1.device is Unverified && inputs[n].1.holds_key
            == Some(true)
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
    /// a reset. It is a `Read` too: none is needed beside it. A request is
    /// owed for it, whatever the facts say.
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
    /// How many requests that the account may sign after were made since the
    /// device last read as verified or the account last came back online,
    /// whichever was later.
    pub asked: u8,
    /// Whether the account has come back online and no request was made since.
    pub owed: bool,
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
    Ask {
        /// Whether the account signs its device after the answer, if that has
        /// it unsigned. Where this is `false` it signs nothing.
        may_sign: bool,
    },
    /// Give up the request that is out, so that its answer is not handled,
    /// before the reset goes on. It feeds no [`OwnKeysInput::Answered`].
    DropRequest,
}

impl OwnKeys {
    /// What an account's actor starts with.
    ///
    /// IR-22: nothing was asked. IR-25: nothing is owed. IR-12: no
    /// precondition, never panics.
    pub fn start() -> (r: OwnKeys)
        ensures
            r == spec_own_start(),
            r.asked == 0,
            !r.owed,
            r.work is Nothing,
    {
        OwnKeys { asked: 0, owed: false, work: OwnKeysWork::Nothing }
    }
}

/// Decides whether the account asks the server for its own user's keys: the
/// state to keep, and what to do, if anything.
///
/// - IR-20: `Ask` answers exactly the end of a wait at which no identity reset
///   runs and a request is wanted still: one is owed for a return of the
///   connection, whatever the device reads as; or the device reads as
///   unverified, the private self-signing key is held and fewer than two
///   requests count.
/// - IR-21: a `Wait` begins exactly where a request is wanted and neither a
///   wait nor a request is under way any more, and at `Online` in place of a
///   wait that is: 5 s for a return and before the first request that counts,
///   30 s before the second. No other reading begins a wait that is going
///   again; one that ended because its request was not wanted for a while
///   begins from the start.
/// - IR-22: the count is 0 at a reading as verified and as long as a return is
///   owed a request, one more at an `Ask` that the account may sign after, and
///   else as it was. So of these there are two, and no third until the device
///   has read as verified or the account has come back online.
/// - IR-23: while a reset runs there is no wait and no request, and one that is
///   out is dropped. What a return is owed is kept until after it.
/// - IR-24: a request is out from its `Ask` until it ended or was dropped,
///   and no other is made meanwhile.
/// - IR-25: a request is owed from `Online` until the next `Ask`, so one that
///   was out at `Online` does not serve for it.
/// - IR-26: the account may sign after a request exactly where the device reads
///   as unverified and the private self-signing key is held as it is made.
/// - IR-12: the function has no precondition and never panics, and its answer
///   depends only on its arguments.
pub fn own_keys_step(state: OwnKeys, input: OwnKeysInput, facts: OwnKeysFacts) -> (r: (
    OwnKeys,
    Option<OwnKeysAction>,
))
    ensures
        r == spec_own_keys(state, input, facts),
        // IR-20, IR-26. When it asks, and whether it may sign.
        r.1 == Some(OwnKeysAction::Ask { may_sign: true }) <==> state.work is Waiting
            && input is WaitOver && facts.reset is Idle && facts.device is Unverified
            && facts.holds_key == Some(true) && (state.owed || state.asked == 0 || state.asked
            == 1),
        r.1 == Some(OwnKeysAction::Ask { may_sign: false }) <==> state.work is Waiting
            && input is WaitOver && facts.reset is Idle && state.owed && !(
        facts.device is Unverified && facts.holds_key == Some(true)),
        // IR-21. The two waits, and no other.
        r.1 == Some(OwnKeysAction::Wait { ms: 5_000 }) <==> facts.reset is Idle && (input is Online
            && !(state.work is Asking) || (state.work is Nothing || state.work is Asking
            && input is Answered) && (state.owed || facts.device is Unverified && facts.holds_key
            == Some(true) && state.asked == 0)),
        r.1 == Some(OwnKeysAction::Wait { ms: 30_000 }) <==> facts.reset is Idle && !(
        input is Online) && !state.owed && (state.work is Nothing || state.work is Asking
            && input is Answered) && facts.device is Unverified && facts.holds_key == Some(true)
            && state.asked == 1,
        r.1 matches Some(OwnKeysAction::Wait { ms }) ==> ms == 5_000 || ms == 30_000,
        // IR-22. The count.
        r.1 == Some(OwnKeysAction::Ask { may_sign: true }) ==> r.0.asked == if state.owed {
            1
        } else {
            state.asked + 1
        },
        r.1 != Some(OwnKeysAction::Ask { may_sign: true }) && (facts.device is Verified
            || input is Online || state.owed) ==> r.0.asked == 0,
        r.1 != Some(OwnKeysAction::Ask { may_sign: true }) && !(facts.device is Verified) && !(
        input is Online) && !state.owed ==> r.0.asked == state.asked,
        // IR-23. Nothing beside a reset.
        r.1 == Some(OwnKeysAction::DropRequest) <==> state.work is Asking && !(input is Answered)
            && !(facts.reset is Idle),
        !(facts.reset is Idle) ==> r.0.work is Nothing,
        // IR-24. What is under way afterwards; else it is nothing.
        r.0.work is Asking <==> (r.1 matches Some(OwnKeysAction::Ask { .. }))
            || state.work is Asking && !(input is Answered) && facts.reset is Idle,
        r.0.work is Waiting <==> facts.reset is Idle && (input is Online || state.owed
            || facts.device is Unverified && facts.holds_key == Some(true) && (state.asked == 0
            || state.asked == 1)) && (state.work is Nothing || state.work is Waiting && !(
        input is WaitOver) || state.work is Asking && input is Answered),
        // IR-25. What is owed for a return.
        r.0.owed <==> input is Online || state.owed && !(state.work is Waiting && input is WaitOver
            && facts.reset is Idle),
{
    let resetting = is_running(facts.reset);
    let online = matches!(input, OwnKeysInput::Online);
    let owed = state.owed || online;
    let asked = if owed || matches!(facts.device, OwnDevice::Verified) {
        0
    } else {
        state.asked
    };
    if matches!(state.work, OwnKeysWork::Asking) && !matches!(input, OwnKeysInput::Answered) {
        return if resetting {
            (OwnKeys { asked, owed, work: OwnKeysWork::Nothing }, Some(OwnKeysAction::DropRequest))
        } else {
            (OwnKeys { asked, owed, work: OwnKeysWork::Asking }, None)
        };
    }
    let unverified = matches!(facts.device, OwnDevice::Unverified);
    let holds_key = matches!(facts.holds_key, Some(true));
    let may_sign = unverified && holds_key;
    let wanted = !resetting && (owed || may_sign && asked < MOST_ASKS);
    let waiting = matches!(state.work, OwnKeysWork::Waiting);
    if !wanted {
        (OwnKeys { asked, owed, work: OwnKeysWork::Nothing }, None)
    } else if waiting && matches!(input, OwnKeysInput::WaitOver) {
        let asked = if may_sign {
            asked + 1
        } else {
            asked
        };
        (
            OwnKeys { asked, owed: false, work: OwnKeysWork::Asking },
            Some(OwnKeysAction::Ask { may_sign }),
        )
    } else if waiting && !online {
        (OwnKeys { asked, owed, work: OwnKeysWork::Waiting }, None)
    } else {
        let ms = if asked == 0 {
            FIRST_WAIT_MS
        } else {
            SECOND_WAIT_MS
        };
        (OwnKeys { asked, owed, work: OwnKeysWork::Waiting }, Some(OwnKeysAction::Wait { ms }))
    }
}

/// IR-20, IR-21, IR-22, IR-26. D393 in values: a device that was recovered and
/// reads as unverified is asked for after 5 s, again after another 30 s, and
/// then left alone, until it has read as verified or the account has come back
/// online; and each way in which a reading speaks against a request that no
/// return of the connection is owed.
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
            &&& spec_own_keys(spec_kept(0, false, OwnKeysWork::Nothing), OwnKeysInput::Read, stale)
                == (
                spec_kept(0, false, OwnKeysWork::Waiting),
                Some(OwnKeysAction::Wait { ms: 5_000 }),
            )
            &&& spec_own_keys(spec_kept(0, false, OwnKeysWork::Waiting), OwnKeysInput::Read, stale)
                == (spec_kept(0, false, OwnKeysWork::Waiting), None::<OwnKeysAction>)
            &&& spec_own_keys(
                spec_kept(0, false, OwnKeysWork::Waiting),
                OwnKeysInput::WaitOver,
                stale,
            ) == (
                spec_kept(1, false, OwnKeysWork::Asking),
                Some(OwnKeysAction::Ask { may_sign: true }),
            )
            &&& spec_own_keys(
                spec_kept(1, false, OwnKeysWork::Asking),
                OwnKeysInput::Answered,
                stale,
            ) == (
                spec_kept(1, false, OwnKeysWork::Waiting),
                Some(OwnKeysAction::Wait { ms: 30_000 }),
            )
            &&& spec_own_keys(
                spec_kept(1, false, OwnKeysWork::Waiting),
                OwnKeysInput::WaitOver,
                stale,
            ) == (
                spec_kept(2, false, OwnKeysWork::Asking),
                Some(OwnKeysAction::Ask { may_sign: true }),
            )
            &&& spec_own_keys(
                spec_kept(2, false, OwnKeysWork::Asking),
                OwnKeysInput::Answered,
                stale,
            ) == (spec_kept(2, false, OwnKeysWork::Nothing), None::<OwnKeysAction>)
            &&& spec_own_keys(spec_kept(2, false, OwnKeysWork::Nothing), OwnKeysInput::Read, stale)
                == (
                spec_kept(2, false, OwnKeysWork::Nothing),
                None::<OwnKeysAction>,
            )
            // Verified in between: from the start again.
            &&& spec_own_keys(spec_kept(2, false, OwnKeysWork::Nothing), OwnKeysInput::Read, healed)
                == (spec_kept(0, false, OwnKeysWork::Nothing), None::<OwnKeysAction>)
            &&& spec_own_keys(
                spec_kept(1, false, OwnKeysWork::Asking),
                OwnKeysInput::Answered,
                healed,
            ) == (
                spec_kept(0, false, OwnKeysWork::Nothing),
                None::<OwnKeysAction>,
            )
            // Both spent while the server was out of reach, then online: from
            // the start again.
            &&& spec_own_keys(
                spec_kept(2, false, OwnKeysWork::Nothing),
                OwnKeysInput::Online,
                stale,
            ) == (spec_kept(0, true, OwnKeysWork::Waiting), Some(OwnKeysAction::Wait { ms: 5_000 }))
            &&& spec_own_keys(
                spec_kept(0, true, OwnKeysWork::Waiting),
                OwnKeysInput::WaitOver,
                stale,
            ) == (
                spec_kept(1, false, OwnKeysWork::Asking),
                Some(OwnKeysAction::Ask { may_sign: true }),
            )
            // Healed during a wait, or a reading that says nothing: no request.
            &&& spec_own_keys(
                spec_kept(1, false, OwnKeysWork::Waiting),
                OwnKeysInput::WaitOver,
                healed,
            ) == (spec_kept(0, false, OwnKeysWork::Nothing), None::<OwnKeysAction>)
            &&& spec_own_keys(
                spec_kept(0, false, OwnKeysWork::Waiting),
                OwnKeysInput::WaitOver,
                unknown,
            ) == (spec_kept(0, false, OwnKeysWork::Nothing), None::<OwnKeysAction>)
            &&& spec_own_keys(
                spec_kept(1, false, OwnKeysWork::Waiting),
                OwnKeysInput::WaitOver,
                unread,
            ) == (spec_kept(1, false, OwnKeysWork::Nothing), None::<OwnKeysAction>)
            &&& spec_own_keys(
                spec_kept(0, false, OwnKeysWork::Nothing),
                OwnKeysInput::Read,
                without,
            ) == (
                spec_kept(0, false, OwnKeysWork::Nothing),
                None::<OwnKeysAction>,
            )
            // Not known is not verified: the count stays.
            &&& spec_own_keys(
                spec_kept(2, false, OwnKeysWork::Nothing),
                OwnKeysInput::Read,
                unknown,
            ) == (spec_kept(2, false, OwnKeysWork::Nothing), None::<OwnKeysAction>)
        }),
{
}

/// IR-20 to IR-23, IR-25, IR-26. D396 in values: the request that follows each
/// return of the connection, for a device that needs nothing and for one that
/// D393 speaks of; a return within the wait, beside a request and beside a
/// reset; and a request that is not one of D393's two.
pub proof fn lemma_ir25_the_question_of_a_return_in_values()
    ensures
        ({
            let stale = OwnKeysFacts {
                device: OwnDevice::Unverified,
                holds_key: Some(true),
                reset: Stage::Idle,
            };
            let fine = OwnKeysFacts { device: OwnDevice::Verified, ..stale };
            let unknown = OwnKeysFacts { device: OwnDevice::Unknown, ..stale };
            let unread = OwnKeysFacts { holds_key: None, ..stale };
            let without = OwnKeysFacts { holds_key: Some(false), ..stale };
            let resetting = OwnKeysFacts { reset: Stage::Password, ..stale };
            let stopped = OwnKeysFacts {
                reset: Stage::Stopped { at: super::ResetStep::DeleteBackup },
                ..fine
            };
            // A device that needs nothing: one request, and nothing after it.
            &&& spec_own_keys(spec_kept(0, false, OwnKeysWork::Nothing), OwnKeysInput::Read, fine)
                == (spec_kept(0, false, OwnKeysWork::Nothing), None::<OwnKeysAction>)
            &&& spec_own_keys(spec_kept(0, false, OwnKeysWork::Nothing), OwnKeysInput::Online, fine)
                == (
                spec_kept(0, true, OwnKeysWork::Waiting),
                Some(OwnKeysAction::Wait { ms: 5_000 }),
            )
            &&& spec_own_keys(spec_kept(0, true, OwnKeysWork::Waiting), OwnKeysInput::Read, fine)
                == (spec_kept(0, true, OwnKeysWork::Waiting), None::<OwnKeysAction>)
            &&& spec_own_keys(
                spec_kept(0, true, OwnKeysWork::Waiting),
                OwnKeysInput::WaitOver,
                fine,
            ) == (
                spec_kept(0, false, OwnKeysWork::Asking),
                Some(OwnKeysAction::Ask { may_sign: false }),
            )
            &&& spec_own_keys(
                spec_kept(0, false, OwnKeysWork::Asking),
                OwnKeysInput::Answered,
                fine,
            ) == (
                spec_kept(0, false, OwnKeysWork::Nothing),
                None::<OwnKeysAction>,
            )
            // Without the key, or with a reading that says nothing: the same.
            &&& spec_own_keys(
                spec_kept(0, true, OwnKeysWork::Waiting),
                OwnKeysInput::WaitOver,
                without,
            ) == (
                spec_kept(0, false, OwnKeysWork::Asking),
                Some(OwnKeysAction::Ask { may_sign: false }),
            )
            &&& spec_own_keys(
                spec_kept(0, true, OwnKeysWork::Waiting),
                OwnKeysInput::WaitOver,
                unread,
            ) == (
                spec_kept(0, false, OwnKeysWork::Asking),
                Some(OwnKeysAction::Ask { may_sign: false }),
            )
            &&& spec_own_keys(
                spec_kept(0, true, OwnKeysWork::Waiting),
                OwnKeysInput::WaitOver,
                unknown,
            ) == (
                spec_kept(0, false, OwnKeysWork::Asking),
                Some(OwnKeysAction::Ask { may_sign: false }),
            )
            // One that could sign itself: the first of D393's two.
            &&& spec_own_keys(
                spec_kept(0, true, OwnKeysWork::Waiting),
                OwnKeysInput::WaitOver,
                stale,
            ) == (
                spec_kept(1, false, OwnKeysWork::Asking),
                Some(OwnKeysAction::Ask { may_sign: true }),
            )
            &&& spec_own_keys(
                spec_kept(1, false, OwnKeysWork::Asking),
                OwnKeysInput::Answered,
                stale,
            ) == (
                spec_kept(1, false, OwnKeysWork::Waiting),
                Some(OwnKeysAction::Wait { ms: 30_000 }),
            )
            // A return within either wait: it begins anew, with 5 s.
            &&& spec_own_keys(spec_kept(0, true, OwnKeysWork::Waiting), OwnKeysInput::Online, fine)
                == (
                spec_kept(0, true, OwnKeysWork::Waiting),
                Some(OwnKeysAction::Wait { ms: 5_000 }),
            )
            &&& spec_own_keys(
                spec_kept(1, false, OwnKeysWork::Waiting),
                OwnKeysInput::Online,
                stale,
            ) == (
                spec_kept(0, true, OwnKeysWork::Waiting),
                Some(OwnKeysAction::Wait { ms: 5_000 }),
            )
            // A return while a request is out: no other beside it, one after it.
            &&& spec_own_keys(spec_kept(0, false, OwnKeysWork::Asking), OwnKeysInput::Online, fine)
                == (spec_kept(0, true, OwnKeysWork::Asking), None::<OwnKeysAction>)
            &&& spec_own_keys(spec_kept(0, true, OwnKeysWork::Asking), OwnKeysInput::Answered, fine)
                == (
                spec_kept(0, true, OwnKeysWork::Waiting),
                Some(OwnKeysAction::Wait { ms: 5_000 }),
            )
            &&& spec_own_keys(spec_kept(2, false, OwnKeysWork::Asking), OwnKeysInput::Online, stale)
                == (
                spec_kept(0, true, OwnKeysWork::Asking),
                None::<OwnKeysAction>,
            )
            // The answer finds the device stale: that request was none of the two.
            &&& spec_own_keys(
                spec_kept(0, false, OwnKeysWork::Asking),
                OwnKeysInput::Answered,
                stale,
            ) == (
                spec_kept(0, false, OwnKeysWork::Waiting),
                Some(OwnKeysAction::Wait { ms: 5_000 }),
            )
            // A return beside a reset, stopped or not: owed until it is over.
            &&& spec_own_keys(
                spec_kept(0, false, OwnKeysWork::Nothing),
                OwnKeysInput::Online,
                resetting,
            ) == (spec_kept(0, true, OwnKeysWork::Nothing), None::<OwnKeysAction>)
            &&& spec_own_keys(
                spec_kept(0, true, OwnKeysWork::Waiting),
                OwnKeysInput::WaitOver,
                resetting,
            ) == (spec_kept(0, true, OwnKeysWork::Nothing), None::<OwnKeysAction>)
            &&& spec_own_keys(spec_kept(0, true, OwnKeysWork::Asking), OwnKeysInput::Read, stopped)
                == (spec_kept(0, true, OwnKeysWork::Nothing), Some(OwnKeysAction::DropRequest))
            &&& spec_own_keys(spec_kept(0, true, OwnKeysWork::Nothing), OwnKeysInput::Read, stopped)
                == (spec_kept(0, true, OwnKeysWork::Nothing), None::<OwnKeysAction>)
            &&& spec_own_keys(spec_kept(0, true, OwnKeysWork::Nothing), OwnKeysInput::Read, fine)
                == (
                spec_kept(0, true, OwnKeysWork::Waiting),
                Some(OwnKeysAction::Wait { ms: 5_000 }),
            )
            // A request that a reset dropped is not owed again.
            &&& spec_own_keys(spec_kept(0, false, OwnKeysWork::Asking), OwnKeysInput::Read, stopped)
                == (spec_kept(0, false, OwnKeysWork::Nothing), Some(OwnKeysAction::DropRequest))
            &&& spec_own_keys(spec_kept(0, false, OwnKeysWork::Nothing), OwnKeysInput::Read, fine)
                == (spec_kept(0, false, OwnKeysWork::Nothing), None::<OwnKeysAction>)
        }),
{
}

/// IR-21. Over any run of inputs from the start, each request follows a wait
/// of 5 or 30 s that began for it, was let run to its end, and during which
/// the request was wanted all the time.
pub proof fn lemma_ir21_each_request_follows_its_wait(
    inputs: Seq<(OwnKeysInput, OwnKeysFacts)>,
    j: int,
)
    requires
        0 <= j < inputs.len(),
        spec_own_action_at(inputs, j) matches Some(OwnKeysAction::Ask { .. }),
    ensures
        exists|i: int| #[trigger] spec_waited_since(inputs, i, j),
{
    hide(spec_own_run);
    let i = lemma_a_wait_began(inputs, j);
    assert(spec_waited_since(inputs, i, j));
}

/// IR-22. Over any run of inputs from the start, a stretch in which no reading
/// is of a verified device and the account does not come back online holds at
/// most two requests after which it may sign, wherever it begins and however
/// often anything is read, times out or fails. If every reading in it is of an
/// unverified device with the private key held, they are all its requests,
/// the one for a return before it included.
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
        spec_asks_from(inputs, from, true) <= 2,
        (forall|n: int|
            from <= n < inputs.len() ==> (#[trigger] inputs[n]).1.device is Unverified
                && inputs[n].1.holds_key == Some(true)) ==> spec_asks_from(inputs, from, false)
            == 0,
{
    lemma_asks_are_counted(inputs, from);
    if forall|n: int|
        from <= n < inputs.len() ==> (#[trigger] inputs[n]).1.device is Unverified
            && inputs[n].1.holds_key == Some(true) {
        lemma_a_stale_device_may_always_sign(inputs, from);
    }
}

/// IR-22, IR-25. Coming back online is a reading that forgets the requests
/// made so far and the wait under way, and owes a request: what follows
/// depends on neither the count nor what was owed. It makes no request itself.
/// A request that is under way stays the only one, and else, unless a reset
/// runs, a wait of 5 s begins, whatever the facts and however many requests
/// were spent before.
pub proof fn lemma_ir22_coming_online_heals_a_spent_count(
    state: OwnKeys,
    spent: u8,
    owed: bool,
    facts: OwnKeysFacts,
)
    ensures
        ({
            let online = spec_own_keys(state, OwnKeysInput::Online, facts);
            let left = if state.work is Asking {
                OwnKeysWork::Asking
            } else {
                OwnKeysWork::Nothing
            };
            &&& online == spec_own_keys(spec_kept(0, true, left), OwnKeysInput::Read, facts)
            &&& online == spec_own_keys(
                spec_kept(spent, owed, state.work),
                OwnKeysInput::Online,
                facts,
            )
            &&& !(online.1 matches Some(OwnKeysAction::Ask { .. }))
            &&& facts.reset is Idle ==> if state.work is Asking {
                online.0.work is Asking && online.1 is None
            } else {
                online.0.work is Waiting && online.1 == Some(OwnKeysAction::Wait { ms: 5_000 })
            }
        }),
{
}

/// IR-23, IR-25. One step that is given a running reset (one at which another
/// confirmation is refused as `Busy`, IR-10) leaves nothing under way: whatever
/// was, it leaves neither a wait nor a request, begins none, and drops a
/// request that is out unless it has just ended. What a return of the
/// connection is owed is kept, so the reading at the end of the reset begins
/// its wait, whatever the device reads as then. Else the count is kept, and
/// that reading brings back the wait it would have had, and no more requests.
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
        after.reset is Idle,
    ensures
        ({
            let during = spec_own_keys(state, input, facts);
            let ended = spec_own_keys(during.0, OwnKeysInput::Read, after);
            let stale = after.device is Unverified && after.holds_key == Some(true);
            &&& during.0.work is Nothing
            &&& during.1 is None || during.1 == Some(OwnKeysAction::DropRequest)
            &&& state.work is Asking && !(input is Answered) ==> during.1 == Some(
                OwnKeysAction::DropRequest,
            )
            &&& state.owed || input is Online ==> ended.1 == Some(OwnKeysAction::Wait { ms: 5_000 })
            &&& !state.owed && !(input is Online) && stale && state.asked == 0 ==> ended.1 == Some(
                OwnKeysAction::Wait { ms: 5_000 },
            )
            &&& !state.owed && !(input is Online) && stale && state.asked == 1 ==> ended.1 == Some(
                OwnKeysAction::Wait { ms: 30_000 },
            )
            &&& !state.owed && !(input is Online) && (!stale || state.asked >= 2)
                ==> ended.1 is None && ended.0.work is Nothing
        }),
{
}

/// IR-25. Over any run of inputs from the start, a request is owed exactly
/// where the account has come back online and has made none since, said in the
/// inputs and the actions alone.
pub proof fn lemma_ir25_owed_from_a_return_to_the_next_request(
    inputs: Seq<(OwnKeysInput, OwnKeysFacts)>,
)
    ensures
        spec_own_run(inputs).owed <==> exists|m: int| #[trigger]
            spec_unasked_since(inputs, m, inputs.len() as int),
{
    assert(inputs.take(inputs.len() as int) =~= inputs);
    lemma_owed_is_unasked(inputs, inputs.len() as int);
}

/// IR-25. Each return of the connection is asked for, whatever the device reads
/// as and whether or not the key is held. From any state, a return at which no
/// reset runs leaves a wait whose end gets a request, or a request whose end
/// gets such a wait, whatever the facts are by then but for a reset.
pub proof fn lemma_ir25_a_return_is_asked_for(
    state: OwnKeys,
    at: OwnKeysFacts,
    then: OwnKeysFacts,
    last: OwnKeysFacts,
)
    requires
        at.reset is Idle,
        then.reset is Idle,
        last.reset is Idle,
    ensures
        ({
            let back = spec_own_keys(state, OwnKeysInput::Online, at).0;
            let answered = spec_own_keys(back, OwnKeysInput::Answered, then);
            &&& back.work is Waiting || back.work is Asking
            &&& back.work is Waiting ==> (spec_own_keys(
                back,
                OwnKeysInput::WaitOver,
                last,
            ).1 matches Some(OwnKeysAction::Ask { .. }))
            &&& back.work is Asking ==> answered.1 == Some(OwnKeysAction::Wait { ms: 5_000 }) && (
            spec_own_keys(answered.0, OwnKeysInput::WaitOver, last).1 matches Some(
                OwnKeysAction::Ask { .. },
            ))
        }),
{
}

/// IR-25. Over any run of inputs from the start, a stretch in which the account
/// does not come back online holds at most one request after which it may not
/// sign, and none before the account first came online.
pub proof fn lemma_ir25_one_question_for_each_return(
    inputs: Seq<(OwnKeysInput, OwnKeysFacts)>,
    from: int,
)
    requires
        0 <= from <= inputs.len(),
        forall|n: int| from <= n < inputs.len() ==> !((#[trigger] inputs[n]).0 is Online),
    ensures
        spec_asks_from(inputs, from, false) <= 1,
        from == 0 ==> spec_asks_from(inputs, from, false) == 0,
{
    lemma_a_question_uses_up_the_return(inputs, from);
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
        spec_own_action_at(inputs, i) matches Some(OwnKeysAction::Ask { .. }),
        spec_own_action_at(inputs, j) matches Some(OwnKeysAction::Ask { .. }),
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

/// For IR-25: what is owed before input `k` of a run, said in the inputs and
/// the actions alone.
proof fn lemma_owed_is_unasked(inputs: Seq<(OwnKeysInput, OwnKeysFacts)>, k: int)
    requires
        0 <= k <= inputs.len(),
    ensures
        spec_own_run(inputs.take(k)).owed <==> exists|m: int| #[trigger]
            spec_unasked_since(inputs, m, k),
    decreases k,
{
    // As in `lemma_a_wait_began`.
    hide(spec_own_run);
    if k == 0 {
        lemma_own_run_start(inputs);
    } else {
        lemma_own_run_step(inputs, k - 1);
        lemma_owed_is_unasked(inputs, k - 1);
        if inputs[k - 1].0 is Online {
            assert(spec_unasked_since(inputs, k - 1, k));
        } else if spec_own_run(inputs.take(k)).owed {
            let m = choose|m: int| #[trigger] spec_unasked_since(inputs, m, k - 1);
            assert(spec_unasked_since(inputs, m, k));
        } else if exists|m: int| #[trigger] spec_unasked_since(inputs, m, k) {
            let m = choose|m: int| #[trigger] spec_unasked_since(inputs, m, k);
            assert(spec_unasked_since(inputs, m, k - 1));
            assert(!(spec_own_action_at(inputs, k - 1) matches Some(OwnKeysAction::Ask { .. })));
        }
    }
}

/// For IR-21: whether input `i` of a run began a wait that still goes on before
/// input `k`, and for what: with a request owed, it is one of 5 s for a return
/// at `i` or before it; else every reading since then spoke for the request.
spec fn spec_waits_since(inputs: Seq<(OwnKeysInput, OwnKeysFacts)>, i: int, k: int) -> bool {
    &&& 0 <= i < k <= inputs.len()
    &&& spec_own_action_at(inputs, i) == Some(OwnKeysAction::Wait { ms: 5_000 })
        || spec_own_action_at(inputs, i) == Some(OwnKeysAction::Wait { ms: 30_000 })
    &&& forall|n: int|
        i < n < k ==> !((#[trigger] inputs[n]).0 is WaitOver) && !(inputs[n].0 is Online)
            && spec_own_action_at(inputs, n) is None
    &&& forall|n: int| i <= n < k ==> (#[trigger] inputs[n]).1.reset is Idle
    &&& if spec_own_run(inputs.take(k)).owed {
        spec_own_action_at(inputs, i) == Some(OwnKeysAction::Wait { ms: 5_000 }) && exists|m: int|
            m <= i && #[trigger] spec_unasked_since(inputs, m, k)
    } else {
        forall|n: int|
            i <= n < k ==> (#[trigger] inputs[n]).1.device is Unverified && inputs[n].1.holds_key
                == Some(true)
    }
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
        lemma_owed_is_unasked(inputs, k);
        if spec_own_run(inputs.take(k - 1)).work is Waiting && !(inputs[k - 1].0 is Online) {
            lemma_a_wait_began(inputs, k - 1)
        } else {
            k - 1
        }
    }
}

/// For IR-22: the count of the state is at most two after any run, and at least
/// the requests of the stretch, since nothing in it sets the count to 0: it is
/// 0 already while a request is owed.
proof fn lemma_asks_are_counted(inputs: Seq<(OwnKeysInput, OwnKeysFacts)>, from: int)
    requires
        0 <= from,
        forall|n: int|
            from <= n < inputs.len() ==> !((#[trigger] inputs[n]).1.device is Verified) && !(
            inputs[n].0 is Online),
    ensures
        spec_asks_from(inputs, from, true) <= spec_own_run(inputs).asked <= 2,
        spec_own_run(inputs).owed ==> spec_own_run(inputs).asked == 0,
    decreases inputs.len(),
{
    if inputs.len() > 0 {
        lemma_asks_are_counted(inputs.drop_last(), from);
    }
}

/// For IR-22: no request of a stretch is one after which the account may not
/// sign, if every reading in it is of an unverified device with the key held.
proof fn lemma_a_stale_device_may_always_sign(inputs: Seq<(OwnKeysInput, OwnKeysFacts)>, from: int)
    requires
        0 <= from,
        forall|n: int|
            from <= n < inputs.len() ==> (#[trigger] inputs[n]).1.device is Unverified
                && inputs[n].1.holds_key == Some(true),
    ensures
        spec_asks_from(inputs, from, false) == 0,
    decreases inputs.len(),
{
    if inputs.len() > 0 {
        lemma_a_stale_device_may_always_sign(inputs.drop_last(), from);
    }
}

/// For IR-25: in a stretch with no return, a request after which the account
/// may not sign uses up what was owed before it, and nothing owes another.
proof fn lemma_a_question_uses_up_the_return(inputs: Seq<(OwnKeysInput, OwnKeysFacts)>, from: int)
    requires
        0 <= from,
        forall|n: int| from <= n < inputs.len() ==> !((#[trigger] inputs[n]).0 is Online),
    ensures
        spec_asks_from(inputs, from, false) <= 1,
        spec_own_run(inputs).owed ==> spec_asks_from(inputs, from, false) == 0,
        from == 0 ==> !spec_own_run(inputs).owed && spec_asks_from(inputs, from, false) == 0,
    decreases inputs.len(),
{
    if inputs.len() > 0 {
        lemma_a_question_uses_up_the_return(inputs.drop_last(), from);
    }
}

/// For IR-24: a request is out as long as no input ended it.
proof fn lemma_out_until_ended(inputs: Seq<(OwnKeysInput, OwnKeysFacts)>, i: int, k: int)
    requires
        0 <= i < k <= inputs.len(),
        spec_own_action_at(inputs, i) matches Some(OwnKeysAction::Ask { .. }),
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
