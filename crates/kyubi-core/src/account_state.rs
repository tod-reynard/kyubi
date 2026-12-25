// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Account state: the state one account's actor publishes, and every step
//! the actor takes from one state to the next.
//!
//! Component 18 of [verification.md](../../../docs/verification.md),
//! properties AS-1 to AS-8 and AS-16. The actor holds one [`AccountState`],
//! which starts as [`at_start`] says, and changes it only by asking one of
//! four functions here (D15, D18):
//!
//! - [`after_sync`], when matrix-sdk-ui's sync service reports its state;
//! - [`after_sync_response`], when the account's room list shows that a sync
//!   response arrived (D107, added 2026-12-18);
//! - [`after_unknown_token`], when matrix-sdk reports
//!   `SessionChange::UnknownToken` with the server's `soft_logout` flag
//!   ([accounts-and-crypto.md](../../../docs/accounts-and-crypto.md#token-refresh-and-server-side-sign-out));
//! - [`after_stop`], when the actor is shut down.
//!
//! The actor converts what the SDK hands it into a [`SyncReport`] or the
//! flag, asks with its current state, and publishes the answer. Which state
//! follows is decided here and nowhere in the shell.
//!
//! [`AccountState`] is the plain enum of that document's States diagram,
//! with the two states the actor had of its own, `Error` and `Stopped`.
//! `lemma_as8_the_states_the_actor_enters` says which states the four
//! steps reach.
//!
//! The diagram's other edges are the submodule `edges` (AS-9 to AS-15,
//! specified 2026-12-07): where a restored account starts ([`at_restore`]),
//! unlocking ([`after_unlock`]), the Tor bridge ([`after_bridge`]), pausing
//! and resuming ([`after_pause`], [`after_resume`]), a server kyubi does not
//! support ([`after_server_check`]) and signing in again
//! ([`sign_in_again`], [`after_sign_in`]). They are the user's and the
//! actor's own events, and no actor takes them yet. What AS-4, AS-6 and AS-8
//! say of "every step" is said of the four steps above.
use crate::gate::SyncPhase;
use vstd::prelude::*;

mod edges;

pub use edges::{
    BridgeReport, EdgeModel, SignInAgain, after_bridge, after_pause, after_resume,
    after_server_check, after_sign_in, after_unlock, at_restore, sign_in_again,
};
// What `connect_when` states its own properties with.
#[cfg(verus_only)]
pub use edges::{
    lemma_an_edge_neither_rests_nor_starts, lemma_as9_where_an_account_starts,
    lemma_as12_pause_and_resume, lemma_as14_the_store_is_kept_only_after_a_soft_sign_out,
    lemma_as15_only_the_user_starts_an_account, spec_after_pause, spec_after_resume,
    spec_after_sign_in, spec_at_restore, spec_edge,
};

verus! {

/// AS-1. The state after the homeserver rejected the access token: a soft
/// sign-out when the server said so and the account was not already signed
/// out, and a hard one otherwise.
pub closed spec fn spec_after_unknown_token(
    current: AccountState,
    soft_logout: bool,
) -> AccountState {
    if soft_logout && current != AccountState::SignedOut {
        AccountState::SoftLoggedOut
    } else {
        AccountState::SignedOut
    }
}

/// AS-2. Whether an account in a state syncs or sends, or is about to: it
/// is starting, waiting for Tor, syncing, offline and retrying, or stopped
/// on an error with its token still accepted.
pub closed spec fn spec_syncs_or_sends(state: AccountState) -> bool {
    state is Starting || state is WaitingForTor || state is Syncing || state is Offline
        || state is Error
}

/// AS-4. Whether the homeserver has rejected the account's access token.
pub closed spec fn spec_signed_out(state: AccountState) -> bool {
    state is SoftLoggedOut || state is SignedOut
}

/// AS-5. The state after the sync service reported its state. A report
/// moves only an account that syncs or sends: to `Syncing` when sync runs,
/// unless it is `Offline` or `Error`, to `Offline` or `Error` when it
/// stopped on a network error or on another one, and to `Stopped` when it
/// ended by itself. An idle service has not started, or the actor stopped
/// it, and that changes nothing. The service reports `Running` when it is
/// started, before any request, so `Running` does not show that sync works
/// again after it stopped: a response does (AS-16, D107). A Tor account
/// waiting for its bridge is not moved by a report either (changed
/// 2026-12-18 after the audit): only its bridge's `Ready` moves it, to
/// `Starting`, where the actor's own start runs (AS-11).
pub closed spec fn spec_after_sync(current: AccountState, report: SyncReport) -> AccountState {
    if !spec_syncs_or_sends(current) || current is WaitingForTor {
        current
    } else {
        match report {
            SyncReport::Idle => current,
            SyncReport::Running => if current is Offline || current is Error {
                current
            } else {
                AccountState::Syncing
            },
            SyncReport::Offline => AccountState::Offline,
            SyncReport::Error => AccountState::Error,
            SyncReport::Terminated => AccountState::Stopped,
        }
    }
}

/// AS-16. The state after a sync response arrived: an account that is
/// starting, syncing, offline or stopped on an error syncs, and every other
/// state is as it was. A Tor account waiting for its bridge keeps waiting:
/// its connect gate is closed, and the response was in flight before.
pub closed spec fn spec_after_sync_response(current: AccountState) -> AccountState {
    if current is Starting || current is Syncing || current is Offline || current is Error {
        AccountState::Syncing
    } else {
        current
    }
}

/// AS-6. The state after the actor was shut down: `Stopped` for an account
/// that syncs or sends, and every other state as it was (changed
/// 2026-12-19 after the audit's V-3). A stop ends what runs; it does not
/// undo why nothing runs: a sign-out (the server's), a pause (the user's,
/// whose actor is stopped because of it), a server kyubi does not support
/// (D13), a locked keyring, or a stop before.
pub closed spec fn spec_after_stop(current: AccountState) -> AccountState {
    if spec_syncs_or_sends(current) {
        AccountState::Stopped
    } else {
        current
    }
}

/// AS-7. The state as the gate's rule on reading the server facts again
/// names it (GT-13): `Syncing`, `Offline` and `Error` are themselves, and
/// no other state is one of the three.
pub closed spec fn spec_sync_phase(state: AccountState) -> SyncPhase {
    match state {
        AccountState::Starting | AccountState::WaitingForTor => SyncPhase::Starting,
        AccountState::Syncing => SyncPhase::Syncing,
        AccountState::Offline => SyncPhase::Offline,
        AccountState::Error => SyncPhase::Error,
        AccountState::SoftLoggedOut | AccountState::SignedOut => SyncPhase::TokenRejected,
        AccountState::Locked
        | AccountState::Paused
        | AccountState::Unsupported
        | AccountState::Stopped => SyncPhase::Stopped,
    }
}

/// AS-8. One step of the actor's state machine.
pub open spec fn spec_step(state: AccountState, event: StepModel) -> AccountState {
    match event {
        StepModel::Sync(report) => spec_after_sync(state, report),
        StepModel::Response => spec_after_sync_response(state),
        StepModel::UnknownToken { soft_logout } => spec_after_unknown_token(state, soft_logout),
        StepModel::Stop => spec_after_stop(state),
    }
}

/// AS-8. The state after a run of steps from `start`.
pub open spec fn spec_run(start: AccountState, events: Seq<StepModel>) -> AccountState
    decreases events.len(),
{
    if events.len() == 0 {
        start
    } else {
        spec_step(spec_run(start, events.drop_last()), events.last())
    }
}

/// AS-8. The states the actor enters today: the state it starts in and
/// those the four steps lead to.
pub closed spec fn spec_entered(state: AccountState) -> bool {
    state is Starting || state is Syncing || state is Offline || state is Error
        || state is SoftLoggedOut || state is SignedOut || state is Stopped
}

/// The state one account actor publishes: the names of the States diagram
/// of accounts-and-crypto.md, and `Error` and `Stopped`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AccountState {
    /// The keyring entry is missing or locked.
    Locked,
    /// The session is restored and the actor is building its services.
    Starting,
    /// A Tor account is waiting for its bridge.
    WaitingForTor,
    /// Sync is running.
    Syncing,
    /// Sync stopped on a network error and is retried.
    Offline,
    /// Sync stopped on an error that is no network error. The server still
    /// accepts the token, so the account can still send.
    Error,
    /// The user paused the account: it sends nothing at all.
    Paused,
    /// The server lacks what kyubi requires (D13).
    Unsupported,
    /// The server rejected the access token and keeps the device: signing
    /// in again with the same device keeps its keys.
    SoftLoggedOut,
    /// The server rejected the access token and the device is gone.
    SignedOut,
    /// Sync ended by itself, or the actor was shut down. Nothing syncs or
    /// sends.
    Stopped,
}

/// What matrix-sdk-ui's sync service reports of itself, by the names of its
/// `sync_service::State` (matrix-sdk-ui 0.20.0).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SyncReport {
    /// `Idle`: the service has not been started, or it was stopped.
    Idle,
    /// `Running`: sync runs.
    Running,
    /// `Offline`: sync stopped on a network error. The service's offline
    /// mode, which reports it, is unused (D73); the shell reports as `Offline`
    /// an `Error` whose cause is a failed transport, one with no HTTP
    /// response (matrix-sdk's `HttpError::Reqwest`, which its retry logic
    /// calls `RetryKind::NetworkFailure`, D107).
    Offline,
    /// `Error`: one of the service's syncs ended on an error.
    Error,
    /// `Terminated`: the service's syncs ended by themselves, without an
    /// error.
    Terminated,
}

/// One event of the actor's state machine, as the specification reads it.
pub ghost enum StepModel {
    /// The sync service reported its state ([`after_sync`]).
    Sync(SyncReport),
    /// A sync response arrived ([`after_sync_response`]).
    Response,
    /// The homeserver rejected the access token ([`after_unknown_token`]).
    UnknownToken {
        /// The server's `soft_logout` flag.
        soft_logout: bool,
    },
    /// The actor was shut down ([`after_stop`]).
    Stop,
}

/// The state an account's actor starts in: its session is restored and it
/// is building its services.
///
/// AS-8: `Starting`, one of the states the actor enters. The function has
/// no precondition and never panics.
pub fn at_start() -> (state: AccountState)
    ensures
        state == AccountState::Starting,
        spec_entered(state),
        spec_syncs_or_sends(state),
{
    AccountState::Starting
}

/// Decides the state of an account whose homeserver rejected its access
/// token (`SessionChange::UnknownToken`), from the account's state when the
/// error arrived and the server's `soft_logout` flag.
///
/// - AS-1: the answer is `SoftLoggedOut` exactly when `soft_logout` is true
///   and `current` is not `SignedOut`, and `SignedOut` in every other case.
///   So a hard sign-out is never turned back into a soft one.
/// - AS-2: the answer is never a state that syncs or sends, whatever
///   `current` is.
/// - AS-3: the function is defined for every state, not only `Syncing`,
///   has no precondition and never panics: the error can arrive from any
///   request that carried the token.
pub fn after_unknown_token(current: AccountState, soft_logout: bool) -> (next: AccountState)
    ensures
        next == spec_after_unknown_token(current, soft_logout),
        // AS-1. Soft exactly when the server said so and the account was not
        // signed out; hard in every other case.
        next == AccountState::SoftLoggedOut <==> soft_logout && current != AccountState::SignedOut,
        next != AccountState::SoftLoggedOut ==> next == AccountState::SignedOut,
        current == AccountState::SignedOut ==> next == AccountState::SignedOut,
        // AS-2. Nothing more is sent.
        !spec_syncs_or_sends(next),
        // AS-4. The account is signed out from here on.
        spec_signed_out(next),
{
    match current {
        AccountState::SignedOut => AccountState::SignedOut,
        AccountState::Locked
        | AccountState::Starting
        | AccountState::WaitingForTor
        | AccountState::Syncing
        | AccountState::Offline
        | AccountState::Error
        | AccountState::Paused
        | AccountState::Unsupported
        | AccountState::SoftLoggedOut
        | AccountState::Stopped => {
            if soft_logout {
                AccountState::SoftLoggedOut
            } else {
                AccountState::SignedOut
            }
        },
    }
}

/// Decides the state of an account after its sync service reported its
/// state, from the account's state when the report arrived.
///
/// - AS-5: a report moves only an account that syncs or sends (AS-2) and is
///   not waiting for its Tor bridge. Such an account is `Syncing` after
///   `Running`, unless it is `Offline` or `Error`, which `Running` leaves as
///   they are: the service reports `Running` when it is started, before any
///   request (D107, changed 2026-12-18). It is `Offline` after `Offline`,
///   `Error` after `Error` and `Stopped` after `Terminated`, and `Idle`
///   leaves it where it was. An account that is locked, paused,
///   unsupported, signed out or stopped stays as it is under every report:
///   a report never starts an account again. A Tor account waiting for its
///   bridge stays waiting under every report (changed 2026-12-18 after the
///   audit, D6): its connect gate is closed, and only the bridge's `Ready`
///   moves it.
/// - AS-4: so a signed-out account stays signed out, whatever the sync
///   service reports after the token was rejected.
/// - AS-3: the function has no precondition and never panics.
pub fn after_sync(current: AccountState, report: SyncReport) -> (next: AccountState)
    ensures
        next == spec_after_sync(current, report),
        // AS-5. Only an account that syncs or sends, and does not wait for
        // its Tor bridge, is moved.
        !spec_syncs_or_sends(current) ==> next == current,
        current == AccountState::WaitingForTor ==> next == current,
        spec_syncs_or_sends(current) && current != AccountState::WaitingForTor ==> match report {
            SyncReport::Idle => next == current,
            SyncReport::Running => next == (if current is Offline || current is Error {
                current
            } else {
                AccountState::Syncing
            }),
            SyncReport::Offline => next == AccountState::Offline,
            SyncReport::Error => next == AccountState::Error,
            SyncReport::Terminated => next == AccountState::Stopped,
        },
        // AS-5. No report brings sync back from `Offline` or `Error`: only a
        // response does (AS-16).
        current == AccountState::Offline || current == AccountState::Error ==> next
            != AccountState::Syncing,
        next == AccountState::Syncing ==> current == AccountState::Syncing || (report
            == SyncReport::Running && current == AccountState::Starting),
        // AS-5. A report never starts an account again.
        spec_syncs_or_sends(next) ==> spec_syncs_or_sends(current),
        // AS-4. Signed out stays.
        spec_signed_out(current) ==> next == current,
        spec_signed_out(next) ==> next == current,
{
    match current {
        AccountState::Starting | AccountState::Syncing => match report {
            SyncReport::Idle => current,
            SyncReport::Running => AccountState::Syncing,
            SyncReport::Offline => AccountState::Offline,
            SyncReport::Error => AccountState::Error,
            SyncReport::Terminated => AccountState::Stopped,
        },
        AccountState::Offline | AccountState::Error => match report {
            SyncReport::Idle | SyncReport::Running => current,
            SyncReport::Offline => AccountState::Offline,
            SyncReport::Error => AccountState::Error,
            SyncReport::Terminated => AccountState::Stopped,
        },
        AccountState::Locked
        | AccountState::WaitingForTor
        | AccountState::Paused
        | AccountState::Unsupported
        | AccountState::SoftLoggedOut
        | AccountState::SignedOut
        | AccountState::Stopped => current,
    }
}

/// Decides the state of an account after a sync response arrived: the
/// account's room list stored a state that only a successful response
/// leads to (`sync_restart::responded`).
///
/// - AS-16: `Starting`, `Syncing`, `Offline` and `Error` become `Syncing`,
///   and every other state is as it was, `WaitingForTor` included. So
///   `Syncing` after `Offline` or `Error`, the facts refresh of GT-13 and a
///   poll's return (`sync_returned`, PL-26) follow a sync that works, not a
///   restart attempt (D107).
/// - AS-4: a signed-out account stays signed out. AS-8: a response never
///   starts an account that does not sync or send, nor stops one that does.
/// - AS-3: the function has no precondition and never panics.
pub fn after_sync_response(current: AccountState) -> (next: AccountState)
    ensures
        next == spec_after_sync_response(current),
        // AS-16, told by states.
        current == AccountState::Starting || current == AccountState::Syncing || current
            == AccountState::Offline || current == AccountState::Error ==> next
            == AccountState::Syncing,
        current == AccountState::Locked || current == AccountState::WaitingForTor || current
            == AccountState::Paused || current == AccountState::Unsupported || current
            == AccountState::SoftLoggedOut || current == AccountState::SignedOut || current
            == AccountState::Stopped ==> next == current,
        // AS-8. A response never starts an account again.
        spec_syncs_or_sends(next) <==> spec_syncs_or_sends(current),
        // AS-4. Signed out stays.
        spec_signed_out(current) ==> next == current,
{
    match current {
        AccountState::Starting
        | AccountState::Syncing
        | AccountState::Offline
        | AccountState::Error => AccountState::Syncing,
        AccountState::Locked
        | AccountState::WaitingForTor
        | AccountState::Paused
        | AccountState::Unsupported
        | AccountState::SoftLoggedOut
        | AccountState::SignedOut
        | AccountState::Stopped => current,
    }
}

/// Decides the state of an account whose actor was shut down.
///
/// - AS-6: an account that syncs or sends (`Starting`, `WaitingForTor`,
///   `Syncing`, `Offline`, `Error`) is `Stopped`, and every other state is
///   as it was (changed 2026-12-19 after the audit's V-3; until then every
///   state but the signed-out two became `Stopped`). So a signed-out
///   account stays signed out, since stopping the actor does not make the
///   server accept the token again; a paused account stays paused, since
///   the pause is what stops its actor, and a resume then starts it (AS-12);
///   an unsupported one stays unsupported (D13), and a locked one stays
///   locked, so an unlock still starts it (AS-10).
/// - AS-2: the answer is never a state that syncs or sends.
/// - AS-3: the function has no precondition and never panics.
pub fn after_stop(current: AccountState) -> (next: AccountState)
    ensures
        next == spec_after_stop(current),
        // AS-6, told by states. What runs is stopped.
        current == AccountState::Starting || current == AccountState::WaitingForTor || current
            == AccountState::Syncing || current == AccountState::Offline || current
            == AccountState::Error ==> next == AccountState::Stopped,
        // AS-6, told by states. Why nothing runs is kept.
        current == AccountState::Locked || current == AccountState::Paused || current
            == AccountState::Unsupported || current == AccountState::SoftLoggedOut || current
            == AccountState::SignedOut || current == AccountState::Stopped ==> next == current,
        // AS-4. Signed out stays.
        spec_signed_out(current) ==> next == current,
        // AS-2. Nothing more is sent.
        !spec_syncs_or_sends(next),
{
    match current {
        AccountState::Starting
        | AccountState::WaitingForTor
        | AccountState::Syncing
        | AccountState::Offline
        | AccountState::Error => AccountState::Stopped,
        AccountState::Locked
        | AccountState::Paused
        | AccountState::Unsupported
        | AccountState::SoftLoggedOut
        | AccountState::SignedOut
        | AccountState::Stopped => current,
    }
}

/// Converts a state to the phase the gate's rule on reading the server
/// facts again takes (`gate::refresh_due`, GT-13).
///
/// AS-7: `Syncing`, `Offline` and `Error` are the phases of the same name,
/// and no other state is one of the three. So the facts are read again
/// exactly when a step leads to `Syncing` from `Offline` or `Error`, which
/// since 2026-12-18 only a sync response does (AS-5, AS-16). AS-3: the
/// function has no precondition and never panics.
pub fn sync_phase(state: AccountState) -> (phase: SyncPhase)
    ensures
        phase == spec_sync_phase(state),
        phase is Syncing <==> state is Syncing,
        phase is Offline <==> state is Offline,
        phase is Error <==> state is Error,
{
    match state {
        AccountState::Starting | AccountState::WaitingForTor => SyncPhase::Starting,
        AccountState::Syncing => SyncPhase::Syncing,
        AccountState::Offline => SyncPhase::Offline,
        AccountState::Error => SyncPhase::Error,
        AccountState::SoftLoggedOut | AccountState::SignedOut => SyncPhase::TokenRejected,
        AccountState::Locked
        | AccountState::Paused
        | AccountState::Unsupported
        | AccountState::Stopped => SyncPhase::Stopped,
    }
}

/// AS-1. The answer: a soft sign-out exactly when the server said so and
/// the account was not already signed out, a hard one in every other case,
/// and no third state.
pub proof fn lemma_as1_soft_only_when_the_server_said_so(current: AccountState, soft_logout: bool)
    ensures
        spec_after_unknown_token(current, soft_logout) == AccountState::SoftLoggedOut
            <==> soft_logout && current != AccountState::SignedOut,
        spec_after_unknown_token(current, soft_logout) == AccountState::SignedOut <==> !soft_logout
            || current == AccountState::SignedOut,
        spec_after_unknown_token(current, soft_logout) == AccountState::SoftLoggedOut
            || spec_after_unknown_token(current, soft_logout) == AccountState::SignedOut,
{
}

/// AS-1. A hard sign-out stays hard: once the answer was `SignedOut`, a
/// later rejection gives `SignedOut` again, whatever its flag. A soft one
/// may still become hard.
pub proof fn lemma_as1_hard_stays_hard(current: AccountState, first: bool, second: bool)
    ensures
        spec_after_unknown_token(current, first) == AccountState::SignedOut
            ==> spec_after_unknown_token(spec_after_unknown_token(current, first), second)
            == AccountState::SignedOut,
        spec_after_unknown_token(AccountState::SoftLoggedOut, false) == AccountState::SignedOut,
{
}

/// AS-2. Nothing more is sent: the answer to a rejected token and to a stop
/// is never a state that syncs or sends, from any state. The states that
/// sync or send are the five named.
pub proof fn lemma_as2_never_syncs_or_sends(current: AccountState, soft_logout: bool)
    ensures
        !spec_syncs_or_sends(spec_after_unknown_token(current, soft_logout)),
        !spec_syncs_or_sends(spec_after_stop(current)),
        spec_syncs_or_sends(current) <==> current is Starting || current is WaitingForTor
            || current is Syncing || current is Offline || current is Error,
{
}

/// Which states sync or send, which are signed out, and what a stop makes of
/// each, told by states: for `connect_when`, to which the specification
/// functions here are closed.
pub(crate) proof fn lemma_states_told_apart(state: AccountState)
    ensures
        spec_syncs_or_sends(state) <==> state is Starting || state is WaitingForTor
            || state is Syncing || state is Offline || state is Error,
        spec_signed_out(state) <==> state is SoftLoggedOut || state is SignedOut,
        spec_syncs_or_sends(state) ==> spec_after_stop(state) is Stopped,
        !spec_syncs_or_sends(state) ==> spec_after_stop(state) == state,
{
}

/// AS-4. Signed out stays: no step leaves the signed-out states. A sync
/// report and a stop leave a signed-out state exactly as it is, and another
/// rejected token keeps the account signed out, where it can only turn a
/// soft sign-out into a hard one.
pub proof fn lemma_as4_signed_out_stays(state: AccountState, event: StepModel)
    requires
        spec_signed_out(state),
    ensures
        spec_signed_out(spec_step(state, event)),
        !(event is UnknownToken) ==> spec_step(state, event) == state,
        state is SignedOut ==> spec_step(state, event) == state,
        spec_signed_out(state) <==> state is SoftLoggedOut || state is SignedOut,
{
}

/// AS-5. Sync reports: a report moves only a state that syncs or sends and
/// does not wait for its Tor bridge, and there it says where sync stands. No
/// report leads to a state that syncs or sends from one that does not.
pub proof fn lemma_as5_sync_reports(current: AccountState, report: SyncReport)
    ensures
        !spec_syncs_or_sends(current) ==> spec_after_sync(current, report) == current,
        current is WaitingForTor ==> spec_after_sync(current, report) == current,
        spec_syncs_or_sends(current) && !(current is WaitingForTor) ==> spec_after_sync(
            current,
            report,
        ) == (match report {
            SyncReport::Idle => current,
            SyncReport::Running => if current is Offline || current is Error {
                current
            } else {
                AccountState::Syncing
            },
            SyncReport::Offline => AccountState::Offline,
            SyncReport::Error => AccountState::Error,
            SyncReport::Terminated => AccountState::Stopped,
        }),
        spec_syncs_or_sends(spec_after_sync(current, report)) ==> spec_syncs_or_sends(current),
{
}

/// AS-16. A response shows that sync works: it makes `Starting`, `Syncing`,
/// `Offline` and `Error` `Syncing`, and leaves every other state as it was,
/// so it starts no account and ends no sign-out. From `Offline` and `Error`
/// it gives the gate's phase `Syncing` (GT-13).
pub proof fn lemma_as16_a_response_shows_sync_works(current: AccountState)
    ensures
        current is Starting || current is Syncing || current is Offline || current is Error
            ==> spec_after_sync_response(current) is Syncing,
        !(current is Starting || current is Syncing || current is Offline || current is Error)
            ==> spec_after_sync_response(current) == current,
        spec_syncs_or_sends(spec_after_sync_response(current)) <==> spec_syncs_or_sends(current),
        current is Offline || current is Error ==> spec_sync_phase(
            spec_after_sync_response(current),
        ) is Syncing,
{
}

/// AS-16. Only a response brings sync back: of the four steps, from
/// `Offline` or `Error` only a sync response leads to `Syncing`. A sync
/// report, `Running` included, a rejected token and a stop do not.
pub proof fn lemma_as16_only_a_response_brings_sync_back(state: AccountState, event: StepModel)
    requires
        state is Offline || state is Error,
        spec_step(state, event) is Syncing,
    ensures
        event is Response,
{
}

/// AS-6. Stop (changed 2026-12-19 after the audit's V-3): a stop changes a
/// state exactly when the state syncs or sends, and then to `Stopped`; a
/// second stop changes nothing; the stop's answer is one of the states a
/// stop keeps; and no step leaves `Stopped` but a rejected token, which
/// signs the account out.
pub proof fn lemma_as6_stop(current: AccountState, event: StepModel)
    ensures
        spec_after_stop(current) != current <==> spec_syncs_or_sends(current),
        spec_after_stop(current) != current ==> spec_after_stop(current) is Stopped,
        spec_after_stop(spec_after_stop(current)) == spec_after_stop(current),
        spec_after_stop(current) is Locked || spec_after_stop(current) is Paused || spec_after_stop(
            current,
        ) is Unsupported || spec_after_stop(current) is SoftLoggedOut || spec_after_stop(
            current,
        ) is SignedOut || spec_after_stop(current) is Stopped,
        !(event is UnknownToken) ==> spec_step(AccountState::Stopped, event)
            == AccountState::Stopped,
        event is UnknownToken ==> spec_signed_out(spec_step(AccountState::Stopped, event)),
{
}

/// AS-7. The phase: `Syncing`, `Offline` and `Error` are the phases of the
/// same name, and no other state is one of the three.
pub proof fn lemma_as7_phase(state: AccountState)
    ensures
        spec_sync_phase(state) is Syncing <==> state is Syncing,
        spec_sync_phase(state) is Offline <==> state is Offline,
        spec_sync_phase(state) is Error <==> state is Error,
{
}

/// AS-8. No step starts an account again: from a state that does not sync
/// or send, every step leads to a state that does not.
pub proof fn lemma_as8_no_step_restarts(state: AccountState, event: StepModel)
    requires
        !spec_syncs_or_sends(state),
    ensures
        !spec_syncs_or_sends(spec_step(state, event)),
{
}

/// AS-8. Over a run: once an account does not sync or send, it does not at
/// any later point of the run, and once it is signed out it stays signed
/// out.
pub proof fn lemma_as8_a_run_never_restarts(
    start: AccountState,
    events: Seq<StepModel>,
    more: Seq<StepModel>,
)
    ensures
        !spec_syncs_or_sends(spec_run(start, events)) ==> !spec_syncs_or_sends(
            spec_run(start, events + more),
        ),
        spec_signed_out(spec_run(start, events)) ==> spec_signed_out(
            spec_run(start, events + more),
        ),
    decreases more.len(),
{
    if more.len() == 0 {
        assert(events + more =~= events);
    } else {
        let all = events + more;
        let before = events + more.drop_last();
        assert(all.drop_last() =~= before);
        assert(all.last() == more.last());
        lemma_as8_a_run_never_restarts(start, events, more.drop_last());
        let state = spec_run(start, before);
        if !spec_syncs_or_sends(state) {
            lemma_as8_no_step_restarts(state, more.last());
        }
        if spec_signed_out(state) {
            lemma_as4_signed_out_stays(state, more.last());
        }
    }
}

/// AS-8. The states the actor enters: it starts in `Starting`, and every
/// step from a state it enters leads to one it enters. So today's actor is
/// never `Locked`, `WaitingForTor`, `Paused` or `Unsupported`, the states
/// whose edges are not built.
pub proof fn lemma_as8_the_states_the_actor_enters(events: Seq<StepModel>)
    ensures
        spec_entered(AccountState::Starting),
        spec_entered(spec_run(AccountState::Starting, events)),
        forall|state: AccountState|
            spec_entered(state) <==> !(state is Locked || state is WaitingForTor || state is Paused
                || state is Unsupported),
    decreases events.len(),
{
    if events.len() > 0 {
        lemma_as8_the_states_the_actor_enters(events.drop_last());
    }
}

} // verus!
