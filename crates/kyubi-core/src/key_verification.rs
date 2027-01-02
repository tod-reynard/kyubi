// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Verification actions: which of the user's actions an interactive
//! verification flow takes at the step it has reached.
//!
//! Component 25 of [verification.md](../../../docs/verification.md),
//! properties KV-1 to KV-8 here, and KV-9 to KV-12 in the submodule `cross`:
//! whether one of the user's own accounts may ask for another's identity
//! ([`cross_query_permit`]) and sign its master key
//! ([`cross_sign_permit`]), which takes no flow at all. KV-13 to KV-17 are
//! in the submodule `own`: no flow runs between two of the user's own
//! accounts ([`request_permit`], [`party`], [`permits_with`],
//! [`allowed_with`]), and an invite or a direct chat between them is asked
//! about (KV-23 to KV-25, [`reach`]). KV-18 to KV-22 are in the submodule `late`: from which
//! of a room's last messages on they are read again when a key came late
//! ([`read_from`]). KV-26 is in the submodule `same`: that the user's yes goes
//! to the emoji they saw ([`same_emoji`]).
//!
//! "Verification" in the rest of this file is Matrix's: two devices
//! compare a short authentication string, shown as emoji, and sign each
//! other. Every move of a flow is one of five named actions of the
//! verification panel (D25), and none is taken for the user.
//!
//! The account actor in `kyubi-matrix` holds, for each flow, the SDK's
//! verification request and, once the flow has moved to emoji verification
//! (SAS), the SDK's SAS object. For a command it reads the two states,
//! converts each one to one into a [`RequestPhase`] and a [`SasPhase`], asks
//! [`flow_step`] where the flow stands and [`permits`] whether that step
//! takes the action, and calls the SDK only if it does. The panel asks
//! [`allowed`] which actions to offer. Which of the two states counts is
//! decided here, not in the actor (D15).
//!
//! What each step takes:
//!
//! | Step | Actions |
//! |---|---|
//! | `Created`: this side asked, the other has not answered | `Cancel` |
//! | `Requested`: the other side asked | `Accept`, `Cancel` |
//! | `Ready`: both accepted the request | `StartSas`, `Cancel` |
//! | `OtherMethod`: the flow moved to a method other than SAS | `Cancel` |
//! | `SasCreated`: this side started SAS | `Cancel` |
//! | `SasStarted`: the other side started SAS | `AcceptSas`, `Cancel` |
//! | `SasAccepted`: the keys are being exchanged | `Cancel` |
//! | `Emoji`, shown: the emoji are there to compare | `Confirm`, `Cancel` |
//! | `Emoji`, not shown: no emoji came with the keys | `Cancel` |
//! | `Confirmed`: this side confirmed and waits | `Cancel` |
//! | `SasDone`, `Done`, `Cancelled`: the flow has ended | none |
//!
//! The steps are the public states of matrix-sdk 0.20.0's
//! `VerificationRequestState` and `SasState`, merged. The table allows an
//! action only where the SDK call behind it acts, and is narrower in three
//! places: `StartSas` only at `Ready`, though the SDK would also start SAS
//! over another method; `Confirm` only when emoji are shown, though the SDK
//! confirms a string kyubi did not show; and nothing once either the
//! request or the SAS has ended, though the SDK's call on the other of the
//! two would still act, as when it cancels a request whose SAS has finished.
use vstd::prelude::*;

mod cross;
mod late;
mod own;
mod same;

pub use cross::{
    CrossFacts, CrossPair, CrossQueryPermit, CrossRefusal, CrossSignPermit, MASTER_KEY_LEN,
    cross_query_permit, cross_sign_permit,
};
pub use late::{FlowSeen, LateKind, LateMessage, read_from};
pub use own::{
    Party, PartyKind, Reach, ReachModel, ReachPermit, ReachQuestion, ReachStep, RequestPermit,
    RequestStep, allowed_with, party, permits_with, reach, request_permit,
};
pub use same::same_emoji;
#[cfg(verus_only)]
pub use same::spec_same_emoji;

verus! {

/// KV-3. Whether a step ends the flow: the SAS finished, the request
/// finished, or either was cancelled.
pub closed spec fn spec_terminal(step: FlowStep) -> bool {
    step is SasDone || step is Done || step is Cancelled
}

/// KV-1. The table: whether a step takes an action.
pub closed spec fn spec_allows(step: FlowStep, action: FlowAction) -> bool {
    match action {
        FlowAction::Accept => step is Requested,
        FlowAction::StartSas => step is Ready,
        FlowAction::AcceptSas => step is SasStarted,
        FlowAction::Confirm => step == (FlowStep::Emoji { shown: true }),
        FlowAction::Cancel => !spec_terminal(step),
    }
}

/// KV-1. The actions a step takes, as a set.
pub closed spec fn spec_allowed(step: FlowStep) -> ActionSet {
    ActionSet {
        accept: spec_allows(step, FlowAction::Accept),
        start_sas: spec_allows(step, FlowAction::StartSas),
        accept_sas: spec_allows(step, FlowAction::AcceptSas),
        confirm: spec_allows(step, FlowAction::Confirm),
        cancel: spec_allows(step, FlowAction::Cancel),
    }
}

/// Whether a set holds an action.
pub closed spec fn spec_has(set: ActionSet, action: FlowAction) -> bool {
    match action {
        FlowAction::Accept => set.accept,
        FlowAction::StartSas => set.start_sas,
        FlowAction::AcceptSas => set.accept_sas,
        FlowAction::Confirm => set.confirm,
        FlowAction::Cancel => set.cancel,
    }
}

/// The set with these five flags, in the order of [`FlowAction`]'s variants.
pub open spec fn only(
    accept: bool,
    start_sas: bool,
    accept_sas: bool,
    confirm: bool,
    cancel: bool,
) -> ActionSet {
    ActionSet { accept, start_sas, accept_sas, confirm, cancel }
}

/// The step a SAS state is.
pub closed spec fn spec_sas_step(sas: SasPhase) -> FlowStep {
    match sas {
        SasPhase::Created => FlowStep::SasCreated,
        SasPhase::Started => FlowStep::SasStarted,
        SasPhase::Accepted => FlowStep::SasAccepted,
        SasPhase::KeysExchanged { emoji } => FlowStep::Emoji { shown: emoji },
        SasPhase::Confirmed => FlowStep::Confirmed,
        SasPhase::Done => FlowStep::SasDone,
        SasPhase::Cancelled => FlowStep::Cancelled,
    }
}

/// The step a request state is, for a flow that has no SAS. A request that
/// moved to a method without one is at `OtherMethod`.
pub closed spec fn spec_request_step(request: RequestPhase) -> FlowStep {
    match request {
        RequestPhase::Created => FlowStep::Created,
        RequestPhase::Requested => FlowStep::Requested,
        RequestPhase::Ready => FlowStep::Ready,
        RequestPhase::Transitioned => FlowStep::OtherMethod,
        RequestPhase::Done => FlowStep::Done,
        RequestPhase::Cancelled => FlowStep::Cancelled,
    }
}

/// KV-7. Whether either state says that the flow has ended.
pub closed spec fn spec_ended(request: RequestPhase, sas: Option<SasPhase>) -> bool {
    request is Done || request is Cancelled || sas == Some(SasPhase::Done) || sas == Some(
        SasPhase::Cancelled,
    )
}

/// KV-7. Where a flow stands, from the state of its request and, when it
/// has one, of its SAS. The first that fits: a cancellation on either side,
/// a finished SAS, a finished request, the SAS's state, the request's state.
pub closed spec fn spec_flow_step(request: RequestPhase, sas: Option<SasPhase>) -> FlowStep {
    if request is Cancelled || sas == Some(SasPhase::Cancelled) {
        FlowStep::Cancelled
    } else if sas == Some(SasPhase::Done) {
        FlowStep::SasDone
    } else if request is Done {
        FlowStep::Done
    } else {
        match sas {
            Some(sas) => spec_sas_step(sas),
            None => spec_request_step(request),
        }
    }
}

/// The state of a flow's verification request: matrix-sdk's
/// `VerificationRequestState`, one to one, without what its variants carry.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RequestPhase {
    /// This side created the request; the other has not answered.
    Created,
    /// The other side sent the request.
    Requested,
    /// Both sides accepted the request; either may start a method.
    Ready,
    /// The request moved to a method. For SAS the flow's SAS state follows.
    Transitioned,
    /// The flow the request started has finished.
    Done,
    /// The request was cancelled, by either side, or answered by another of
    /// this user's devices.
    Cancelled,
}

/// The state of a flow's emoji verification: matrix-sdk's `SasState`, one
/// to one, without what its variants carry.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SasPhase {
    /// This side started SAS and waits for the other to accept.
    Created,
    /// The other side started SAS; this side may accept.
    Started,
    /// SAS was accepted; the keys are being exchanged.
    Accepted,
    /// The keys are exchanged and the short authentication string exists.
    KeysExchanged {
        /// Whether the SDK gave the emoji of the string, which kyubi then
        /// shows. It gives none when the two devices agreed on decimals
        /// alone.
        emoji: bool,
    },
    /// This side confirmed the string and waits for the other.
    Confirmed,
    /// SAS finished.
    Done,
    /// SAS was cancelled, by either side.
    Cancelled,
}

/// Where a verification flow stands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FlowStep {
    /// This side asked to verify; the other has not answered.
    Created,
    /// The other side asked to verify.
    Requested,
    /// Both sides accepted the request.
    Ready,
    /// The flow moved to a method other than SAS, which kyubi does not
    /// drive.
    OtherMethod,
    /// This side started SAS and waits for the other to accept.
    SasCreated,
    /// The other side started SAS.
    SasStarted,
    /// SAS was accepted; the keys are being exchanged.
    SasAccepted,
    /// The keys are exchanged.
    Emoji {
        /// Whether the emoji are there for the user to compare.
        shown: bool,
    },
    /// This side confirmed the emoji and waits for the other.
    Confirmed,
    /// SAS finished.
    SasDone,
    /// The request finished.
    Done,
    /// The flow was cancelled.
    Cancelled,
}

/// One of the verification panel's named actions (D25).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FlowAction {
    /// Accept the other side's verification request.
    Accept,
    /// Start emoji verification.
    StartSas,
    /// Accept the emoji verification the other side started.
    AcceptSas,
    /// Confirm that the emoji match.
    Confirm,
    /// Cancel the flow, for example because the emoji differ.
    Cancel,
}

/// A set of the panel's actions: one flag an action.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ActionSet {
    /// Whether the set holds [`FlowAction::Accept`].
    pub accept: bool,
    /// Whether the set holds [`FlowAction::StartSas`].
    pub start_sas: bool,
    /// Whether the set holds [`FlowAction::AcceptSas`].
    pub accept_sas: bool,
    /// Whether the set holds [`FlowAction::Confirm`].
    pub confirm: bool,
    /// Whether the set holds [`FlowAction::Cancel`].
    pub cancel: bool,
}

impl ActionSet {
    /// Whether the set holds `action`.
    pub fn has(self, action: FlowAction) -> (held: bool)
        ensures
            held == spec_has(self, action),
            held == (match action {
                FlowAction::Accept => self.accept,
                FlowAction::StartSas => self.start_sas,
                FlowAction::AcceptSas => self.accept_sas,
                FlowAction::Confirm => self.confirm,
                FlowAction::Cancel => self.cancel,
            }),
    {
        match action {
            FlowAction::Accept => self.accept,
            FlowAction::StartSas => self.start_sas,
            FlowAction::AcceptSas => self.accept_sas,
            FlowAction::Confirm => self.confirm,
            FlowAction::Cancel => self.cancel,
        }
    }

    /// Whether the set holds no action.
    pub fn is_empty(self) -> (empty: bool)
        ensures
            empty <==> forall|action: FlowAction| !spec_has(self, action),
            empty <==> !self.accept && !self.start_sas && !self.accept_sas && !self.confirm
                && !self.cancel,
    {
        let empty = !self.accept && !self.start_sas && !self.accept_sas && !self.confirm
            && !self.cancel;
        proof {
            if !empty {
                let held = if self.accept {
                    FlowAction::Accept
                } else if self.start_sas {
                    FlowAction::StartSas
                } else if self.accept_sas {
                    FlowAction::AcceptSas
                } else if self.confirm {
                    FlowAction::Confirm
                } else {
                    FlowAction::Cancel
                };
                assert(spec_has(self, held));
            }
        }
        empty
    }
}

/// Decides where a verification flow stands, from the state of its request
/// and, when the flow has moved to emoji verification, of its SAS.
///
/// KV-7: the flow has ended as soon as either state says so. A cancelled
/// request or a cancelled SAS gives `Cancelled`, then a finished SAS gives
/// `SasDone`, then a finished request gives `Done`. Otherwise the SAS's
/// state is the step once there is a SAS, and the request's state while
/// there is none, where a request that moved to a method without a SAS is
/// at `OtherMethod`. KV-8: the step is `Emoji` with the emoji shown exactly
/// when the SAS has exchanged keys, the SDK gave emoji, and the request has
/// neither finished nor been cancelled. The function has no precondition
/// and never panics.
pub fn flow_step(request: RequestPhase, sas: Option<SasPhase>) -> (step: FlowStep)
    ensures
        step == spec_flow_step(request, sas),
        // KV-7. The flow has ended exactly when either state says so.
        step is Cancelled <==> request is Cancelled || sas == Some(SasPhase::Cancelled),
        step is SasDone || step is Done || step is Cancelled <==> request is Done
            || request is Cancelled || sas == Some(SasPhase::Done) || sas == Some(
            SasPhase::Cancelled,
        ),
        // KV-7. Without a SAS the request decides, and a step of the SAS
        // needs a SAS.
        sas is None ==> step == (match request {
            RequestPhase::Created => FlowStep::Created,
            RequestPhase::Requested => FlowStep::Requested,
            RequestPhase::Ready => FlowStep::Ready,
            RequestPhase::Transitioned => FlowStep::OtherMethod,
            RequestPhase::Done => FlowStep::Done,
            RequestPhase::Cancelled => FlowStep::Cancelled,
        }),
        step is Created || step is Requested || step is Ready || step is OtherMethod
            ==> sas is None,
        // KV-8. Emoji are there to confirm exactly when the SAS has
        // exchanged keys with emoji and the request has not ended.
        step == (FlowStep::Emoji { shown: true }) <==> sas == Some(
            SasPhase::KeysExchanged { emoji: true },
        ) && !(request is Done) && !(request is Cancelled),
{
    if matches!(request, RequestPhase::Cancelled) {
        return FlowStep::Cancelled;
    }
    match sas {
        Some(SasPhase::Cancelled) => FlowStep::Cancelled,
        Some(SasPhase::Done) => FlowStep::SasDone,
        Some(live) => {
            if matches!(request, RequestPhase::Done) {
                FlowStep::Done
            } else {
                match live {
                    SasPhase::Created => FlowStep::SasCreated,
                    SasPhase::Started => FlowStep::SasStarted,
                    SasPhase::Accepted => FlowStep::SasAccepted,
                    SasPhase::KeysExchanged { emoji } => FlowStep::Emoji { shown: emoji },
                    SasPhase::Confirmed => FlowStep::Confirmed,
                    SasPhase::Done => FlowStep::SasDone,
                    SasPhase::Cancelled => FlowStep::Cancelled,
                }
            }
        },
        None => match request {
            RequestPhase::Created => FlowStep::Created,
            RequestPhase::Requested => FlowStep::Requested,
            RequestPhase::Ready => FlowStep::Ready,
            RequestPhase::Transitioned => FlowStep::OtherMethod,
            RequestPhase::Done => FlowStep::Done,
            RequestPhase::Cancelled => FlowStep::Cancelled,
        },
    }
}

/// Decides which of the panel's actions a step takes.
///
/// - KV-1: the set is the table's row for the step.
/// - KV-2: `Confirm` exactly at `Emoji` with the emoji shown.
/// - KV-3: no action at `SasDone`, `Done` and `Cancelled`, and at least
///   `Cancel` at every other step.
/// - KV-4: `Cancel` exactly at the steps that do not end the flow.
/// - KV-5: `Accept` exactly at `Requested`, `StartSas` exactly at `Ready`,
///   `AcceptSas` exactly at `SasStarted`, so a step takes at most one action
///   besides `Cancel`.
/// - KV-6: the function has no precondition, never panics, and its answer
///   depends only on its argument.
pub fn allowed(step: FlowStep) -> (set: ActionSet)
    ensures
        set == spec_allowed(step),
        // KV-5. Each action that moves the flow on has one step.
        set.accept <==> step is Requested,
        set.start_sas <==> step is Ready,
        set.accept_sas <==> step is SasStarted,
        // KV-2. Confirm only over emoji that are shown.
        set.confirm <==> step == (FlowStep::Emoji { shown: true }),
        // KV-3, KV-4. Cancel until the flow has ended, and nothing after.
        set.cancel <==> !(step is SasDone || step is Done || step is Cancelled),
        step is SasDone || step is Done || step is Cancelled ==> !set.accept && !set.start_sas
            && !set.accept_sas && !set.confirm && !set.cancel,
        // KV-1. An action that moves the flow on comes with Cancel.
        set.accept || set.start_sas || set.accept_sas || set.confirm ==> set.cancel,
        // KV-5. At most one action besides Cancel.
        !(set.accept && set.start_sas) && !(set.accept && set.accept_sas) && !(set.accept
            && set.confirm) && !(set.start_sas && set.accept_sas) && !(set.start_sas && set.confirm)
            && !(set.accept_sas && set.confirm),
{
    ActionSet {
        accept: matches!(step, FlowStep::Requested),
        start_sas: matches!(step, FlowStep::Ready),
        accept_sas: matches!(step, FlowStep::SasStarted),
        confirm: matches!(step, FlowStep::Emoji { shown: true }),
        cancel: !matches!(step, FlowStep::SasDone | FlowStep::Done | FlowStep::Cancelled),
    }
}

/// Decides whether a step takes one action: what the actor asks before it
/// carries out a command.
///
/// KV-6: the answer is whether [`allowed`]'s set for the step holds the
/// action. KV-2: `Confirm` is permitted exactly at `Emoji` with the emoji
/// shown. KV-3: nothing is permitted at a step that ends the flow. KV-4:
/// `Cancel` is permitted at every other step. The function has no
/// precondition and never panics.
pub fn permits(step: FlowStep, action: FlowAction) -> (ok: bool)
    ensures
        ok == spec_allows(step, action),
        ok == spec_has(spec_allowed(step), action),
        // KV-2. Confirm only over emoji that are shown.
        action is Confirm ==> (ok <==> step == (FlowStep::Emoji { shown: true })),
        // KV-3. Nothing after the flow has ended.
        step is SasDone || step is Done || step is Cancelled ==> !ok,
        // KV-4. Cancel at every step that does not end the flow.
        action is Cancel ==> (ok <==> !(step is SasDone || step is Done || step is Cancelled)),
        // KV-5. The other three have one step each.
        action is Accept ==> (ok <==> step is Requested),
        action is StartSas ==> (ok <==> step is Ready),
        action is AcceptSas ==> (ok <==> step is SasStarted),
{
    allowed(step).has(action)
}

/// KV-1. The table, row by row: the set of actions each step takes.
pub proof fn lemma_kv1_the_table(shown: bool)
    ensures
        spec_allowed(FlowStep::Created) == only(false, false, false, false, true),
        spec_allowed(FlowStep::Requested) == only(true, false, false, false, true),
        spec_allowed(FlowStep::Ready) == only(false, true, false, false, true),
        spec_allowed(FlowStep::OtherMethod) == only(false, false, false, false, true),
        spec_allowed(FlowStep::SasCreated) == only(false, false, false, false, true),
        spec_allowed(FlowStep::SasStarted) == only(false, false, true, false, true),
        spec_allowed(FlowStep::SasAccepted) == only(false, false, false, false, true),
        spec_allowed(FlowStep::Emoji { shown }) == only(false, false, false, shown, true),
        spec_allowed(FlowStep::Confirmed) == only(false, false, false, false, true),
        spec_allowed(FlowStep::SasDone) == only(false, false, false, false, false),
        spec_allowed(FlowStep::Done) == only(false, false, false, false, false),
        spec_allowed(FlowStep::Cancelled) == only(false, false, false, false, false),
        forall|step: FlowStep, action: FlowAction| #[trigger]
            spec_has(spec_allowed(step), action) == spec_allows(step, action),
{
}

/// KV-2. Confirm only over shown emoji: `Confirm` is allowed at the `Emoji`
/// step with the emoji shown, and at no other step. Keys exchanged without
/// emoji leave nothing to compare, and `Confirm` is not allowed there.
pub proof fn lemma_kv2_confirm_only_over_shown_emoji(step: FlowStep)
    ensures
        spec_allows(step, FlowAction::Confirm) <==> step == (FlowStep::Emoji { shown: true }),
        !spec_allows(FlowStep::Emoji { shown: false }, FlowAction::Confirm),
        spec_allows(step, FlowAction::Confirm) ==> step is Emoji,
{
}

/// KV-3. Nothing after the end: a step that ends the flow takes no action,
/// and only such a step takes none. The steps that end it are `SasDone`,
/// `Done` and `Cancelled`.
pub proof fn lemma_kv3_nothing_after_the_end(step: FlowStep)
    ensures
        spec_terminal(step) <==> step is SasDone || step is Done || step is Cancelled,
        spec_terminal(step) <==> forall|action: FlowAction| !spec_allows(step, action),
{
    if !spec_terminal(step) {
        assert(spec_allows(step, FlowAction::Cancel));
    }
}

/// KV-4. Cancel until the end: `Cancel` is allowed exactly at the steps
/// that do not end the flow, so every step that takes any action takes
/// `Cancel`.
pub proof fn lemma_kv4_cancel_until_the_end(step: FlowStep, action: FlowAction)
    ensures
        spec_allows(step, FlowAction::Cancel) <==> !spec_terminal(step),
        spec_allows(step, action) ==> spec_allows(step, FlowAction::Cancel),
{
}

/// KV-5. One way forward: `Accept` is allowed exactly at `Requested`,
/// `StartSas` exactly at `Ready` and `AcceptSas` exactly at `SasStarted`.
/// With KV-2, each action besides `Cancel` has one step, and a step takes at
/// most one of them.
pub proof fn lemma_kv5_one_way_forward(step: FlowStep, a: FlowAction, b: FlowAction)
    ensures
        spec_allows(step, FlowAction::Accept) <==> step is Requested,
        spec_allows(step, FlowAction::StartSas) <==> step is Ready,
        spec_allows(step, FlowAction::AcceptSas) <==> step is SasStarted,
        spec_allows(step, a) && spec_allows(step, b) && !(a is Cancel) && !(b is Cancel) ==> a == b,
{
}

/// KV-7. Either end ends the flow: the merged step ends the flow exactly
/// when the request is done or cancelled, or the SAS is done or cancelled.
/// It then takes no action, `Cancel` included, whatever the other state
/// says.
pub proof fn lemma_kv7_either_end_ends_the_flow(
    request: RequestPhase,
    sas: Option<SasPhase>,
    action: FlowAction,
)
    ensures
        spec_terminal(spec_flow_step(request, sas)) <==> spec_ended(request, sas),
        spec_ended(request, sas) <==> request is Done || request is Cancelled || sas == Some(
            SasPhase::Done,
        ) || sas == Some(SasPhase::Cancelled),
        spec_ended(request, sas) ==> !spec_allows(spec_flow_step(request, sas), action),
        !spec_ended(request, sas) ==> spec_allows(spec_flow_step(request, sas), FlowAction::Cancel),
{
}

/// KV-7. Which state counts: while neither state has ended the flow, the
/// SAS's state is the step once there is a SAS, and the request's state is
/// the step while there is none. A request that moved to a method without a
/// SAS is at `OtherMethod`, which takes `Cancel` alone.
pub proof fn lemma_kv7_the_sas_counts_once_there_is_one(
    request: RequestPhase,
    sas: Option<SasPhase>,
)
    requires
        !spec_ended(request, sas),
    ensures
        sas matches Some(live) ==> spec_flow_step(request, sas) == spec_sas_step(live),
        sas is None ==> spec_flow_step(request, sas) == spec_request_step(request),
        spec_request_step(RequestPhase::Transitioned) == FlowStep::OtherMethod,
        spec_allowed(FlowStep::OtherMethod) == only(false, false, false, false, true),
        spec_sas_step(SasPhase::Created) == FlowStep::SasCreated,
        spec_sas_step(SasPhase::Started) == FlowStep::SasStarted,
        spec_sas_step(SasPhase::Accepted) == FlowStep::SasAccepted,
        forall|emoji: bool| #[trigger]
            spec_sas_step(SasPhase::KeysExchanged { emoji }) == (FlowStep::Emoji { shown: emoji }),
        spec_sas_step(SasPhase::Confirmed) == FlowStep::Confirmed,
        spec_request_step(RequestPhase::Created) == FlowStep::Created,
        spec_request_step(RequestPhase::Requested) == FlowStep::Requested,
        spec_request_step(RequestPhase::Ready) == FlowStep::Ready,
{
}

/// KV-8. Confirm from the two states: for a flow as the actor reads it,
/// `Confirm` is allowed exactly when the SAS has exchanged keys, the SDK
/// gave emoji, and the request is neither done nor cancelled. `Accept` and
/// `StartSas` are allowed only while the flow has no SAS, at a request that
/// is `Requested` and `Ready`, and `AcceptSas` only at a SAS that is
/// `Started`.
pub proof fn lemma_kv8_confirm_needs_exchanged_keys_and_emoji(
    request: RequestPhase,
    sas: Option<SasPhase>,
)
    ensures
        spec_allows(spec_flow_step(request, sas), FlowAction::Confirm) <==> sas == Some(
            SasPhase::KeysExchanged { emoji: true },
        ) && !(request is Done) && !(request is Cancelled),
        spec_allows(spec_flow_step(request, sas), FlowAction::Accept) <==> sas is None
            && request is Requested,
        spec_allows(spec_flow_step(request, sas), FlowAction::StartSas) <==> sas is None
            && request is Ready,
        spec_allows(spec_flow_step(request, sas), FlowAction::AcceptSas) <==> sas == Some(
            SasPhase::Started,
        ) && !(request is Done) && !(request is Cancelled),
{
}

} // verus!
