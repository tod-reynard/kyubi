// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The edges of the account state machine that the user and the actor's own
//! events take: where a restored account starts, unlocking, the Tor bridge,
//! pausing and resuming, a server kyubi does not support, and signing in
//! again.
//!
//! Properties AS-9 to AS-15 of component 18 of
//! [verification.md](../../../../docs/verification.md). The states and the
//! four steps the SDK drives (a sync report, a sync response, a rejected
//! token, a stop; the response since 2026-12-18, AS-16) are the parent
//! module's, and nothing here changes them: [`EdgeModel`] is a second, wider
//! machine that holds those four steps as one of its edges.
//!
//! When the actor steps. Each function is asked once for each event, under
//! the lock of the one cell that holds the state, in the order the actor
//! learns of the events:
//!
//! - an account of the registry starts where [`at_restore`] says, and an
//!   account just added where [`super::at_start`] says (`Starting`, a
//!   start like any other here: the bridge question below follows it; since
//!   2026-12-19, after the audit of the frozen spec);
//! - [`after_unlock`] once the store key and the session were read after the
//!   user's unlock, and never for an unlock that failed;
//! - [`after_bridge`] for each report of the account's connect gate, with the
//!   account's own network policy;
//! - [`after_pause`] and [`after_resume`] for the user's two commands, the
//!   second with what reading the keys gave then;
//! - [`after_server_check`] once the homeserver answered the check of D13,
//!   and never for a check that failed on the network;
//! - [`after_sign_in`] once a login succeeded, with whether the server gave
//!   the device the account had.
//!
//! Whenever one of these answers `Starting`, the actor asks [`after_bridge`]
//! next, with the gate's state at that moment, before it builds or starts
//! anything. If the answer is still `Starting`, the actor starts its sync
//! service (`SyncService::start`, which does nothing while the service
//! runs; the service it has, or the one it builds when it has none or its
//! client was rebuilt), and only then asks `after_sync` with the service's
//! state as it is then: the service reports a state only when it changes.
//! Starting first matters after a Tor outage (the audit's V-1, 2026-12-19):
//! the service stopped on an error while the gate was closed, and asked
//! before the start, its stale `Error` would take `Starting` to `Error`
//! with no restart pending, since the one its report armed ended while the
//! account waited (SY-5). Every function leaves a state it is not for as it
//! is, so an event that arrives after a sign-out, a stop or a pause changes
//! nothing.
//!
//! A pause stops the account's actor, and the stop's `after_stop` keeps
//! `Paused` (AS-6, changed 2026-12-19 after the audit's V-3), so the two
//! may be asked in either order and a resume then starts the account.
//!
//! An actor's stop is the last step it takes, and a stop is asked only for
//! the end of the account's run. Two rules close the runs the audit of the
//! frozen spec found (2026-12-19):
//!
//! - Every start that needs a new actor is asked only once the stop of the
//!   account's previous actor, if one was asked for, has been stepped and
//!   answered; until then the start waits. That covers a resume, a login,
//!   an unlock (a resume without the keys gives `Locked` and needs no
//!   actor, so the unlock after it may come while the paused actor is
//!   still shutting down), and a restart of the actor with a rebuilt
//!   client, as a changed decryption setting asks, whose new run starts on
//!   the account's cell where `at_restore(true, true)` says. The rule alone
//!   enforces the wait: nothing in the store or the SDK is relied on to
//!   refuse a second actor. A stop stepped after such a start would take
//!   `Starting` to `Stopped` while the new actor syncs.
//! - Rebuilding a `tor` account's client because the helper's port changed
//!   is no stop: the actor keeps the account's cell, steps no
//!   [`super::after_stop`], and replaces its client and service. Before it
//!   starts the new service (by the rule above, once `Ready` gives
//!   `Starting`) it ends the old service's state stream and the task that
//!   steps it, so no report of the old service is stepped after the new
//!   start. A stop asked for the rebuild would give `Stopped`, which
//!   `Ready` leaves as it is, and a stale `Terminated` of the old service
//!   stepped after the start would give `Stopped` too.
use super::{AccountState, StepModel};
#[cfg(verus_only)]
use super::{SyncReport, spec_signed_out, spec_step, spec_syncs_or_sends};
use crate::egress::NetworkPolicy;
#[cfg(verus_only)]
use crate::send_queue::spec_switches_on;
use vstd::prelude::*;

verus! {

/// AS-9. Where the account of a registry entry starts: paused when the
/// entry is not enabled, locked when its store key or its session could not
/// be read, and starting otherwise.
pub closed spec fn spec_at_restore(enabled: bool, keys: bool) -> AccountState {
    if !enabled {
        AccountState::Paused
    } else if !keys {
        AccountState::Locked
    } else {
        AccountState::Starting
    }
}

/// AS-10. The state after the user unlocked the account's keys: a locked
/// account starts, and every other state is as it was.
pub closed spec fn spec_after_unlock(current: AccountState) -> AccountState {
    if current is Locked {
        AccountState::Starting
    } else {
        current
    }
}

/// AS-11. Whether an account under `policy` waits for kyubi's own Tor
/// bridge: the `tor` policy alone. A `tor-external` account goes through the
/// user's own Tor, which kyubi does not supervise.
pub closed spec fn spec_waits_for_bridge(policy: NetworkPolicy) -> bool {
    policy is Tor
}

/// AS-11. The state after the account's connect gate reported. An account
/// that does not wait for the bridge is as it was. One that does waits for
/// Tor once the bridge is down, if it syncs or sends, and starts once the
/// bridge is ready, if it waited.
pub closed spec fn spec_after_bridge(
    current: AccountState,
    policy: NetworkPolicy,
    report: BridgeReport,
) -> AccountState {
    if !spec_waits_for_bridge(policy) {
        current
    } else {
        match report {
            BridgeReport::Down => if spec_syncs_or_sends(current) {
                AccountState::WaitingForTor
            } else {
                current
            },
            BridgeReport::Ready => if current is WaitingForTor {
                AccountState::Starting
            } else {
                current
            },
        }
    }
}

/// AS-12. The state after the user paused the account: paused, unless the
/// account was signed out, which a pause does not hide.
pub closed spec fn spec_after_pause(current: AccountState) -> AccountState {
    if spec_signed_out(current) {
        current
    } else {
        AccountState::Paused
    }
}

/// AS-12. The state after the user resumed the account: a paused account
/// starts where an enabled registry entry starts (AS-9), and every other
/// state is as it was.
pub closed spec fn spec_after_resume(current: AccountState, keys: bool) -> AccountState {
    if current is Paused {
        spec_at_restore(true, keys)
    } else {
        current
    }
}

/// AS-13. The state after the homeserver answered the check of D13: an
/// account that syncs or sends is unsupported when the server lacks what
/// kyubi requires, and every other answer and state changes nothing.
pub closed spec fn spec_after_server_check(current: AccountState, supported: bool) -> AccountState {
    if !supported && spec_syncs_or_sends(current) {
        AccountState::Unsupported
    } else {
        current
    }
}

/// AS-14. What a login that succeeded does for an account: after a soft
/// sign-out it resumes the account when the server gave the same device;
/// after a hard sign-out, and for a locked account, it replaces the
/// account's store; in every other case it is refused.
pub closed spec fn spec_sign_in_again(current: AccountState, same_device: bool) -> SignInAgain {
    match current {
        AccountState::SoftLoggedOut => if same_device {
            SignInAgain::Resumes
        } else {
            SignInAgain::Refused
        },
        AccountState::SignedOut | AccountState::Locked => SignInAgain::Replaces,
        _ => SignInAgain::Refused,
    }
}

/// AS-14. The state after such a login: starting when it resumes the
/// account or replaces its store, and as it was when it is refused.
pub closed spec fn spec_after_sign_in(current: AccountState, same_device: bool) -> AccountState {
    if spec_sign_in_again(current, same_device) is Refused {
        current
    } else {
        AccountState::Starting
    }
}

/// AS-15. One edge of the wider machine.
pub open spec fn spec_edge(state: AccountState, edge: EdgeModel) -> AccountState {
    match edge {
        EdgeModel::Step(step) => spec_step(state, step),
        EdgeModel::Unlocked => spec_after_unlock(state),
        EdgeModel::Bridge { policy, report } => spec_after_bridge(state, policy, report),
        EdgeModel::Pause => spec_after_pause(state),
        EdgeModel::Resume { keys } => spec_after_resume(state, keys),
        EdgeModel::ServerCheck { supported } => spec_after_server_check(state, supported),
        EdgeModel::SignedIn { same_device } => spec_after_sign_in(state, same_device),
    }
}

/// AS-15. The state after a run of edges from `start`.
pub open spec fn spec_edges(start: AccountState, edges: Seq<EdgeModel>) -> AccountState
    decreases edges.len(),
{
    if edges.len() == 0 {
        start
    } else {
        spec_edge(spec_edges(start, edges.drop_last()), edges.last())
    }
}

/// AS-15. Whether an edge is one of the user's three that may start an
/// account: an unlock, a resume or a login.
pub closed spec fn spec_users_start(edge: EdgeModel) -> bool {
    edge is Unlocked || edge is Resume || edge is SignedIn
}

/// What the connect gate of a `tor` account reports
/// (privacy-and-security.md, Restart).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BridgeReport {
    /// The gate is closed: the helper has not reported `ready`, or it exited.
    Down,
    /// The gate opened: the helper reported `ready` and the account's own
    /// delay has passed (TM-10).
    Ready,
}

/// What a login that succeeded does for an account that asked to sign in
/// again.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SignInAgain {
    /// The account keeps its device and its store, and its actor starts its
    /// services again.
    Resumes,
    /// The account gets a new device: its old store is replaced, and an
    /// actor starts for the registry entry as for a new account.
    Replaces,
    /// The account is not one that signs in again, or the server gave
    /// another device than the one a soft sign-out kept. Nothing changes.
    Refused,
}

/// One event of the wider machine, as the specification reads it.
pub ghost enum EdgeModel {
    /// One of the four steps the SDK drives (the parent module's).
    Step(StepModel),
    /// The user unlocked the account's keys ([`after_unlock`]).
    Unlocked,
    /// The account's connect gate reported ([`after_bridge`]).
    Bridge {
        /// The account's network policy.
        policy: NetworkPolicy,
        /// What the gate reported.
        report: BridgeReport,
    },
    /// The user paused the account ([`after_pause`]).
    Pause,
    /// The user resumed the account ([`after_resume`]).
    Resume {
        /// Whether the store key and the session were read.
        keys: bool,
    },
    /// The homeserver answered the check of D13 ([`after_server_check`]).
    ServerCheck {
        /// Whether the server has what kyubi requires.
        supported: bool,
    },
    /// A login succeeded ([`after_sign_in`]).
    SignedIn {
        /// Whether the server gave the device the account had.
        same_device: bool,
    },
}

/// Decides where the account of a registry entry starts, from the entry's
/// `enabled` field and whether the account's store key and session were
/// read (`keys`; false when either is missing or the keyring is locked).
///
/// AS-9: the answer is `Paused` exactly when the entry is not enabled,
/// `Locked` exactly when it is enabled and the keys were not read, and
/// `Starting` otherwise. So an account syncs or sends from its start only
/// when it is enabled and its keys were read. The function has no
/// precondition and never panics.
pub fn at_restore(enabled: bool, keys: bool) -> (state: AccountState)
    ensures
        state == spec_at_restore(enabled, keys),
        state is Paused <==> !enabled,
        state is Locked <==> enabled && !keys,
        state is Starting <==> enabled && keys,
        spec_syncs_or_sends(state) <==> enabled && keys,
{
    if !enabled {
        AccountState::Paused
    } else if keys {
        AccountState::Starting
    } else {
        AccountState::Locked
    }
}

/// Decides the state of an account after the user unlocked its keys.
///
/// AS-10: a locked account is `Starting`, and every other state is as it
/// was, so an unlock that arrives late starts nothing. The function has no
/// precondition and never panics.
pub fn after_unlock(current: AccountState) -> (next: AccountState)
    ensures
        next == spec_after_unlock(current),
        current is Locked ==> next is Starting,
        !(current is Locked) ==> next == current,
{
    match current {
        AccountState::Locked => AccountState::Starting,
        AccountState::Starting
        | AccountState::WaitingForTor
        | AccountState::Syncing
        | AccountState::Offline
        | AccountState::Error
        | AccountState::Paused
        | AccountState::Unsupported
        | AccountState::SoftLoggedOut
        | AccountState::SignedOut
        | AccountState::Stopped => current,
    }
}

/// Decides the state of an account after its connect gate reported, from
/// the account's network policy.
///
/// AS-11: only an account under the `tor` policy is moved. When the bridge
/// is down, such an account waits for Tor if it syncs or sends, and is no
/// longer `Starting`, `Syncing`, `Offline` or `Error`. When the bridge is
/// ready, an account that waited is `Starting`, and every other state is as
/// it was: the actor's own start then brings it to `Syncing` (the module's
/// stepping rule, changed 2026-12-19 after the audit's V-1). No report
/// makes an account that does not sync or send do so, or the reverse, and
/// an account under another policy never comes to wait for Tor. The
/// function has no precondition and never panics.
pub fn after_bridge(current: AccountState, policy: NetworkPolicy, report: BridgeReport) -> (next:
    AccountState)
    ensures
        next == spec_after_bridge(current, policy, report),
        !(policy is Tor) ==> next == current,
        next is WaitingForTor && !(current is WaitingForTor) ==> policy is Tor && report is Down,
        spec_syncs_or_sends(next) == spec_syncs_or_sends(current),
        policy is Tor && report is Down ==> !(next is Starting) && !(next is Syncing) && !(
        next is Offline) && !(next is Error),
        policy is Tor && report is Ready ==> !(next is WaitingForTor),
        // AS-11, told by states (added 2026-12-19 after the audit's V-1):
        // `Down` makes each of the five states that sync or send wait and
        // leaves every other as it was; `Ready` starts a waiting account and
        // leaves every other state as it was.
        policy is Tor && report is Down && (current is Starting || current is WaitingForTor
            || current is Syncing || current is Offline || current is Error)
            ==> next is WaitingForTor,
        policy is Tor && report is Down && (current is Locked || current is Paused
            || current is Unsupported || current is SoftLoggedOut || current is SignedOut
            || current is Stopped) ==> next == current,
        policy is Tor && report is Ready && current is WaitingForTor ==> next is Starting,
        policy is Tor && report is Ready && !(current is WaitingForTor) ==> next == current,
{
    match policy {
        NetworkPolicy::Tor => match report {
            BridgeReport::Down => match current {
                AccountState::Starting
                | AccountState::WaitingForTor
                | AccountState::Syncing
                | AccountState::Offline
                | AccountState::Error => AccountState::WaitingForTor,
                AccountState::Locked
                | AccountState::Paused
                | AccountState::Unsupported
                | AccountState::SoftLoggedOut
                | AccountState::SignedOut
                | AccountState::Stopped => current,
            },
            BridgeReport::Ready => match current {
                AccountState::WaitingForTor => AccountState::Starting,
                AccountState::Locked
                | AccountState::Starting
                | AccountState::Syncing
                | AccountState::Offline
                | AccountState::Error
                | AccountState::Paused
                | AccountState::Unsupported
                | AccountState::SoftLoggedOut
                | AccountState::SignedOut
                | AccountState::Stopped => current,
            },
        },
        NetworkPolicy::TorExternal | NetworkPolicy::Proxy | NetworkPolicy::Direct => current,
    }
}

/// Decides the state of an account after the user paused it.
///
/// AS-12: the answer is `Paused`, except that a signed-out account stays
/// signed out. It is never a state that syncs or sends (AS-2). The function
/// has no precondition and never panics.
pub fn after_pause(current: AccountState) -> (next: AccountState)
    ensures
        next == spec_after_pause(current),
        spec_signed_out(current) ==> next == current,
        !spec_signed_out(current) ==> next is Paused,
        !spec_syncs_or_sends(next),
{
    match current {
        AccountState::SoftLoggedOut | AccountState::SignedOut => current,
        AccountState::Locked
        | AccountState::Starting
        | AccountState::WaitingForTor
        | AccountState::Syncing
        | AccountState::Offline
        | AccountState::Error
        | AccountState::Paused
        | AccountState::Unsupported
        | AccountState::Stopped => AccountState::Paused,
    }
}

/// Decides the state of an account after the user resumed it, from whether
/// the account's store key and session were read then.
///
/// AS-12: a paused account is `Starting` when the keys were read and
/// `Locked` when they were not, as an enabled registry entry starts (AS-9).
/// Every other state is as it was, so a resume starts nothing but a paused
/// account. The function has no precondition and never panics.
pub fn after_resume(current: AccountState, keys: bool) -> (next: AccountState)
    ensures
        next == spec_after_resume(current, keys),
        !(current is Paused) ==> next == current,
        current is Paused && keys ==> next is Starting,
        current is Paused && !keys ==> next is Locked,
{
    match current {
        AccountState::Paused => at_restore(true, keys),
        AccountState::Locked
        | AccountState::Starting
        | AccountState::WaitingForTor
        | AccountState::Syncing
        | AccountState::Offline
        | AccountState::Error
        | AccountState::Unsupported
        | AccountState::SoftLoggedOut
        | AccountState::SignedOut
        | AccountState::Stopped => current,
    }
}

/// Decides the state of an account after its homeserver answered whether it
/// has what kyubi requires (D13).
///
/// AS-13: a server that has it changes nothing. One that lacks it makes an
/// account that syncs or sends `Unsupported`, and leaves every other state
/// as it was, so the answer is never a state that syncs or sends. The
/// function has no precondition and never panics.
pub fn after_server_check(current: AccountState, supported: bool) -> (next: AccountState)
    ensures
        next == spec_after_server_check(current, supported),
        supported ==> next == current,
        !supported ==> !spec_syncs_or_sends(next),
        !supported && spec_syncs_or_sends(current) ==> next is Unsupported,
        !spec_syncs_or_sends(current) ==> next == current,
{
    if supported {
        current
    } else {
        match current {
            AccountState::Starting
            | AccountState::WaitingForTor
            | AccountState::Syncing
            | AccountState::Offline
            | AccountState::Error => AccountState::Unsupported,
            AccountState::Locked
            | AccountState::Paused
            | AccountState::Unsupported
            | AccountState::SoftLoggedOut
            | AccountState::SignedOut
            | AccountState::Stopped => current,
        }
    }
}

/// Decides what a login that succeeded does for an account, from the
/// account's state and whether the server gave the device the account had.
///
/// AS-14: the account resumes, with its device and its store, exactly when
/// it was soft-logged-out and the device is the same. Its store is replaced
/// exactly when it was signed out for good or locked. Every other case is
/// refused: an account that syncs or sends never signs in a second time,
/// and a soft sign-out answered with another device changes nothing. The
/// function has no precondition and never panics.
pub fn sign_in_again(current: AccountState, same_device: bool) -> (outcome: SignInAgain)
    ensures
        outcome == spec_sign_in_again(current, same_device),
        outcome is Resumes <==> current is SoftLoggedOut && same_device,
        outcome is Replaces <==> current is SignedOut || current is Locked,
        spec_syncs_or_sends(current) ==> outcome is Refused,
{
    match current {
        AccountState::SoftLoggedOut => {
            if same_device {
                SignInAgain::Resumes
            } else {
                SignInAgain::Refused
            }
        },
        AccountState::SignedOut | AccountState::Locked => SignInAgain::Replaces,
        AccountState::Starting
        | AccountState::WaitingForTor
        | AccountState::Syncing
        | AccountState::Offline
        | AccountState::Error
        | AccountState::Paused
        | AccountState::Unsupported
        | AccountState::Stopped => SignInAgain::Refused,
    }
}

/// Decides the state of an account after a login that succeeded.
///
/// AS-14: `Starting` when the login resumes the account or replaces its
/// store ([`sign_in_again`]), and the state as it was when it is refused.
/// The function has no precondition and never panics.
pub fn after_sign_in(current: AccountState, same_device: bool) -> (next: AccountState)
    ensures
        next == spec_after_sign_in(current, same_device),
        spec_sign_in_again(current, same_device) is Refused ==> next == current,
        !(spec_sign_in_again(current, same_device) is Refused) ==> next is Starting,
{
    match sign_in_again(current, same_device) {
        SignInAgain::Resumes | SignInAgain::Replaces => AccountState::Starting,
        SignInAgain::Refused => current,
    }
}

/// AS-9. Where an account starts: one of three states, and one that syncs
/// or sends only for an enabled entry whose keys were read.
pub proof fn lemma_as9_where_an_account_starts(enabled: bool, keys: bool)
    ensures
        spec_at_restore(enabled, keys) is Paused <==> !enabled,
        spec_at_restore(enabled, keys) is Locked <==> enabled && !keys,
        spec_at_restore(enabled, keys) is Starting <==> enabled && keys,
        spec_syncs_or_sends(spec_at_restore(enabled, keys)) <==> enabled && keys,
{
}

/// AS-10. Only a locked account is unlocked: the step starts a locked
/// account and changes no other state.
pub proof fn lemma_as10_only_a_locked_account_is_unlocked(current: AccountState)
    ensures
        current is Locked ==> spec_after_unlock(current) is Starting,
        !(current is Locked) ==> spec_after_unlock(current) == current,
{
}

/// AS-11. Bridge reports: only the `tor` policy waits; a report never makes
/// an account sync or send that did not, nor the reverse; after `Down` a
/// `tor` account is not in one of the four states that reach the network;
/// and an account comes to wait for Tor only under `tor`, on `Down`.
pub proof fn lemma_as11_bridge_reports(
    current: AccountState,
    policy: NetworkPolicy,
    report: BridgeReport,
)
    ensures
        spec_waits_for_bridge(policy) <==> policy is Tor,
        !(policy is Tor) ==> spec_after_bridge(current, policy, report) == current,
        spec_syncs_or_sends(spec_after_bridge(current, policy, report)) == spec_syncs_or_sends(
            current,
        ),
        policy is Tor && report is Down ==> {
            let next = spec_after_bridge(current, policy, report);
            !(next is Starting) && !(next is Syncing) && !(next is Offline) && !(next is Error)
        },
        policy is Tor && report is Down && spec_syncs_or_sends(current) ==> spec_after_bridge(
            current,
            policy,
            report,
        ) is WaitingForTor,
        policy is Tor && report is Ready && current is WaitingForTor ==> spec_after_bridge(
            current,
            policy,
            report,
        ) is Starting,
        spec_after_bridge(current, policy, report) is WaitingForTor && !(current is WaitingForTor)
            ==> policy is Tor && report is Down,
{
}

/// AS-12. Pause and resume: a pause never leaves a state that syncs or
/// sends and never hides a sign-out; a resume moves a paused account alone,
/// to where an enabled entry starts.
pub proof fn lemma_as12_pause_and_resume(current: AccountState, keys: bool)
    ensures
        !spec_syncs_or_sends(spec_after_pause(current)),
        spec_signed_out(current) ==> spec_after_pause(current) == current,
        !spec_signed_out(current) ==> spec_after_pause(current) is Paused,
        !(current is Paused) ==> spec_after_resume(current, keys) == current,
        current is Paused ==> spec_after_resume(current, keys) == spec_at_restore(true, keys),
{
}

/// AS-13. An unsupported server: the answer never syncs or sends, only an
/// account that did becomes `Unsupported`, and a server that has what kyubi
/// requires changes nothing.
pub proof fn lemma_as13_an_unsupported_server(current: AccountState, supported: bool)
    ensures
        supported ==> spec_after_server_check(current, supported) == current,
        !supported ==> !spec_syncs_or_sends(spec_after_server_check(current, supported)),
        !supported && spec_syncs_or_sends(current) ==> spec_after_server_check(
            current,
            supported,
        ) is Unsupported,
        !spec_syncs_or_sends(current) ==> spec_after_server_check(current, supported) == current,
{
}

/// AS-14. The store is kept only after a soft sign-out answered with the
/// same device; it is replaced only for an account signed out for good or
/// locked; an account that syncs or sends is refused; and the state after
/// a login is `Starting` exactly when it was not refused.
pub proof fn lemma_as14_the_store_is_kept_only_after_a_soft_sign_out(
    current: AccountState,
    same_device: bool,
)
    ensures
        spec_sign_in_again(current, same_device) is Resumes <==> current is SoftLoggedOut
            && same_device,
        spec_sign_in_again(current, same_device) is Replaces <==> current is SignedOut
            || current is Locked,
        spec_syncs_or_sends(current) ==> spec_sign_in_again(current, same_device) is Refused,
        spec_sign_in_again(current, same_device) is Refused ==> spec_after_sign_in(
            current,
            same_device,
        ) == current,
        !(spec_sign_in_again(current, same_device) is Refused) ==> spec_after_sign_in(
            current,
            same_device,
        ) is Starting,
{
}

/// AS-15. Only the user starts an account: an edge that leads from a state
/// that does not sync or send to one that does is an unlock of a locked
/// account, a resume of a paused one whose keys were read, or a login of an
/// account that was signed out or locked. No sync report, sync response,
/// rejected token, stop, bridge report, pause or server check starts one.
pub proof fn lemma_as15_only_the_user_starts_an_account(state: AccountState, edge: EdgeModel)
    requires
        !spec_syncs_or_sends(state),
        spec_syncs_or_sends(spec_edge(state, edge)),
    ensures
        spec_users_start(edge),
        edge is Unlocked ==> state is Locked,
        edge matches EdgeModel::Resume { keys } ==> state is Paused && keys,
        edge is SignedIn ==> state is SoftLoggedOut || state is SignedOut || state is Locked,
        spec_edge(state, edge) is Starting,
{
}

/// What an edge does that is neither a pause, a resume nor a login: it starts
/// no account but a locked one that is unlocked, and it brings none to be
/// paused, locked or stopped that was not, but that a stop or the end of its
/// sync stops one that ran. For `connect_when`, whose runs hold these edges.
pub proof fn lemma_an_edge_neither_rests_nor_starts(state: AccountState, edge: EdgeModel)
    requires
        !(edge is Pause),
        !(edge is Resume),
        !(edge is SignedIn),
    ensures
        ({
            let next = spec_edge(state, edge);
            &&& spec_syncs_or_sends(next) && !spec_syncs_or_sends(state) ==> edge is Unlocked
                && state is Locked
            &&& next is Paused ==> state is Paused
            &&& next is Locked ==> state is Locked
            &&& next is Stopped ==> state is Stopped || spec_syncs_or_sends(state)
            &&& edge is Unlocked ==> next == (if state is Locked {
                AccountState::Starting
            } else {
                state
            })
        }),
{
}

/// AS-15. Over a run: once an account does not sync or send, it does not at
/// any later point of a run that holds none of the user's three starts.
pub proof fn lemma_as15_a_run_without_the_user_never_starts(
    start: AccountState,
    edges: Seq<EdgeModel>,
    more: Seq<EdgeModel>,
)
    requires
        forall|i: int| 0 <= i < more.len() ==> !spec_users_start(#[trigger] more[i]),
    ensures
        !spec_syncs_or_sends(spec_edges(start, edges)) ==> !spec_syncs_or_sends(
            spec_edges(start, edges + more),
        ),
    decreases more.len(),
{
    if more.len() == 0 {
        assert(edges + more =~= edges);
    } else {
        let prev = more.drop_last();
        lemma_as15_a_run_without_the_user_never_starts(start, edges, prev);
        assert((edges + more).drop_last() =~= edges + prev);
        let before = spec_edges(start, edges + prev);
        if !spec_syncs_or_sends(before) && spec_syncs_or_sends(spec_edge(before, more.last())) {
            lemma_as15_only_the_user_starts_an_account(before, more.last());
        }
    }
}

/// AS-15. Signed out until a login: from a signed-out state every edge but
/// a login leads to a signed-out state.
pub proof fn lemma_as15_signed_out_until_a_sign_in(state: AccountState, edge: EdgeModel)
    requires
        spec_signed_out(state),
        !(edge is SignedIn),
    ensures
        spec_signed_out(spec_edge(state, edge)),
{
}

/// AS-15. Paused until resumed: from `Paused` only a resume and a rejected
/// token lead elsewhere. A stop does not (AS-6, changed 2026-12-19 after
/// the audit's V-3: until then a stop led to `Stopped`, which a resume
/// leaves as it is).
pub proof fn lemma_as15_paused_until_resumed(state: AccountState, edge: EdgeModel)
    requires
        state is Paused,
    ensures
        spec_edge(state, edge) is Paused || edge is Resume || (edge matches EdgeModel::Step(step)
            && step is UnknownToken),
        edge == EdgeModel::Step(StepModel::Stop) ==> spec_edge(state, edge) is Paused,
{
}

/// AS-15. No bridge, no waiting: over a run whose bridge reports all name a
/// policy other than `tor`, an account that did not wait for Tor never
/// does.
pub proof fn lemma_as15_only_a_tor_account_waits_for_tor(start: AccountState, edges: Seq<EdgeModel>)
    requires
        !(start is WaitingForTor),
        forall|i: int|
            0 <= i < edges.len() ==> (#[trigger] edges[i] matches EdgeModel::Bridge { policy, .. }
                ==> !(policy is Tor)),
    ensures
        !(spec_edges(start, edges) is WaitingForTor),
    decreases edges.len(),
{
    if edges.len() > 0 {
        let prev = edges.drop_last();
        lemma_as15_only_a_tor_account_waits_for_tor(start, prev);
    }
}

/// AS-15. The steps the SDK drives, four since 2026-12-18 (AS-16), are
/// edges of the wider machine, unchanged: AS-1 to AS-8 and AS-16 hold of
/// them as before.
pub proof fn lemma_as15_the_three_steps_are_as_they_were(state: AccountState, step: StepModel)
    ensures
        spec_edge(state, EdgeModel::Step(step)) == spec_step(state, step),
{
}

/// AS-16 in the wider machine. From `Offline` or `Error` only a sync
/// response leads to `Syncing`: no sync report, rejected token, stop,
/// unlock, bridge report, pause, resume, server check or login does. So the
/// facts refresh of GT-13 follows a response alone.
pub proof fn lemma_as16_only_a_response_brings_sync_back_among_all_edges(
    state: AccountState,
    edge: EdgeModel,
)
    requires
        state is Offline || state is Error,
        spec_edge(state, edge) is Syncing,
    ensures
        edge == EdgeModel::Step(StepModel::Response),
{
}

/// SQ-4 over the wider machine (component 99, D320). The steps that ask for
/// the account's send queue to be switched on: the sync service's `Running`
/// for an account that starts, and a sync response for one that starts, is
/// offline or stopped on an error. No other report, rejected token, stop,
/// unlock, bridge report, pause, resume, server check or login does, from
/// any state. So the shell need ask `switches_on` after those two steps
/// alone.
pub proof fn lemma_sq4_the_steps_that_switch_the_queue_on(state: AccountState, edge: EdgeModel)
    ensures
        spec_switches_on(state, spec_edge(state, edge)) <==> {
            ||| state is Starting && edge == EdgeModel::Step(StepModel::Sync(SyncReport::Running))
            ||| (state is Starting || state is Offline || state is Error) && edge
                == EdgeModel::Step(StepModel::Response)
        },
{
}

/// AS-5 and AS-11 (changed 2026-12-18 after the audit). A Tor account
/// waiting for its bridge reaches none of `Syncing`, `Offline` and `Error`
/// by any edge: no sync report or response moves it, and the one edge that
/// leaves it for a state that syncs or sends is its bridge's `Ready` under
/// the `tor` policy, which leads to `Starting`. So a restart of its sync
/// (`sync_restart::restart_due`, SY-5) is never due while it waits.
pub proof fn lemma_as5_a_waiting_account_reaches_the_network_only_through_its_bridge(
    edge: EdgeModel,
)
    ensures
        !(spec_edge(AccountState::WaitingForTor, edge) is Syncing),
        !(spec_edge(AccountState::WaitingForTor, edge) is Offline),
        !(spec_edge(AccountState::WaitingForTor, edge) is Error),
        edge is Step ==> spec_edge(AccountState::WaitingForTor, edge) is WaitingForTor
            || !spec_syncs_or_sends(spec_edge(AccountState::WaitingForTor, edge)),
        spec_syncs_or_sends(spec_edge(AccountState::WaitingForTor, edge)) && !(spec_edge(
            AccountState::WaitingForTor,
            edge,
        ) is WaitingForTor) ==> edge == (EdgeModel::Bridge {
            policy: NetworkPolicy::Tor,
            report: BridgeReport::Ready,
        }) && spec_edge(AccountState::WaitingForTor, edge) is Starting,
{
}

/// AS-11 over a run (added 2026-12-19 after the audit's V-1): while a `tor`
/// account's bridge is down, the account stays out of `Starting`,
/// `Syncing`, `Offline` and `Error`, the four states that reach the
/// network. Over a run that holds no `Ready` under `tor` and none of the
/// user's three starts, an account in none of the four is in none of them
/// at its end, whatever sync reports, responses, rejected tokens, stops,
/// `Down` reports, reports for other policies, pauses and server answers
/// the run holds. A user's start leads to `Starting`, which the stepping
/// rule follows at once with the bridge's state, `Down` while it is down
/// (AS-11's clause for one step).
pub proof fn lemma_as11_no_network_state_while_the_bridge_is_down(
    start: AccountState,
    edges: Seq<EdgeModel>,
)
    requires
        !(start is Starting || start is Syncing || start is Offline || start is Error),
        forall|i: int|
            0 <= i < edges.len() ==> !spec_users_start(#[trigger] edges[i]) && edges[i] != (
            EdgeModel::Bridge { policy: NetworkPolicy::Tor, report: BridgeReport::Ready }),
    ensures
        !(spec_edges(start, edges) is Starting || spec_edges(start, edges) is Syncing || spec_edges(
            start,
            edges,
        ) is Offline || spec_edges(start, edges) is Error),
    decreases edges.len(),
{
    if edges.len() > 0 {
        let prev = edges.drop_last();
        assert forall|i: int| 0 <= i < prev.len() implies !spec_users_start(#[trigger] prev[i])
            && prev[i] != (EdgeModel::Bridge {
            policy: NetworkPolicy::Tor,
            report: BridgeReport::Ready,
        }) by {
            assert(prev[i] == edges[i]);
        }
        lemma_as11_no_network_state_while_the_bridge_is_down(start, prev);
        let last = edges[edges.len() - 1];
        assert(last == edges.last());
        assert(!spec_users_start(last));
        assert(last != (EdgeModel::Bridge {
            policy: NetworkPolicy::Tor,
            report: BridgeReport::Ready,
        }));
    }
}

/// AS-5 and AS-11 in values (added 2026-12-19 after the audit's V-1): the
/// audit's run of a `tor` account whose helper dies. From any of the four
/// states that reach the network, the bridge's `Down` makes the account
/// wait; whatever the sync service then reports, the closed gate's `Error`
/// included, and any response in flight, it keeps waiting; the bridge's
/// `Ready` makes it `Starting`. By the stepping rule the actor then asks
/// the bridge again, starts its service and asks with the service's
/// `Running`: `Syncing`. A `Ready` that is stale, the gate closed again,
/// gives `WaitingForTor` at that second question. Asked before the start,
/// the service's stale `Error` would give `Error`, which is why the rule
/// starts first.
pub proof fn lemma_as11_a_tor_outage_waits_then_starts(from: AccountState, report: SyncReport)
    requires
        from is Starting || from is Syncing || from is Offline || from is Error,
    ensures
        spec_edge(
            from,
            EdgeModel::Bridge { policy: NetworkPolicy::Tor, report: BridgeReport::Down },
        ) == AccountState::WaitingForTor,
        spec_edge(
            spec_edge(
                from,
                EdgeModel::Bridge { policy: NetworkPolicy::Tor, report: BridgeReport::Down },
            ),
            EdgeModel::Step(StepModel::Sync(report)),
        ) == AccountState::WaitingForTor,
        spec_edge(
            spec_edge(
                spec_edge(
                    from,
                    EdgeModel::Bridge { policy: NetworkPolicy::Tor, report: BridgeReport::Down },
                ),
                EdgeModel::Step(StepModel::Sync(report)),
            ),
            EdgeModel::Step(StepModel::Response),
        ) == AccountState::WaitingForTor,
        spec_edge(
            spec_edge(
                spec_edge(
                    from,
                    EdgeModel::Bridge { policy: NetworkPolicy::Tor, report: BridgeReport::Down },
                ),
                EdgeModel::Step(StepModel::Sync(report)),
            ),
            EdgeModel::Bridge { policy: NetworkPolicy::Tor, report: BridgeReport::Ready },
        ) == AccountState::Starting,
        spec_edge(
            spec_edge(
                AccountState::Starting,
                EdgeModel::Bridge { policy: NetworkPolicy::Tor, report: BridgeReport::Ready },
            ),
            EdgeModel::Step(StepModel::Sync(SyncReport::Running)),
        ) == AccountState::Syncing,
        spec_edge(
            AccountState::Starting,
            EdgeModel::Bridge { policy: NetworkPolicy::Tor, report: BridgeReport::Down },
        ) == AccountState::WaitingForTor,
        spec_edge(AccountState::Starting, EdgeModel::Step(StepModel::Sync(SyncReport::Error)))
            == AccountState::Error,
        // Why a rebuild for a changed port steps no stop (added 2026-12-19
        // after the audit of the frozen spec): a stop of a waiting account
        // gives `Stopped`, which `Ready` leaves as it is.
        spec_edge(
            spec_edge(AccountState::WaitingForTor, EdgeModel::Step(StepModel::Stop)),
            EdgeModel::Bridge { policy: NetworkPolicy::Tor, report: BridgeReport::Ready },
        ) == AccountState::Stopped,
        // Why the rebuild ends the old service's stream before the new
        // start (added 2026-12-19 after the re-audit): a stale `Terminated`
        // of the old service stepped after `Ready` gives `Stopped`.
        spec_edge(
            spec_edge(
                AccountState::WaitingForTor,
                EdgeModel::Bridge { policy: NetworkPolicy::Tor, report: BridgeReport::Ready },
            ),
            EdgeModel::Step(StepModel::Sync(SyncReport::Terminated)),
        ) == AccountState::Stopped,
{
}

/// AS-6 and AS-12 (added 2026-12-19 after the audit's V-3): a pause
/// survives the stop it causes. The audit's run in values: a syncing
/// account paused, its actor stopped, then resumed, is `Starting` when its
/// keys were read and `Locked` when they were not. For every state, a pause
/// and a stop give the same state in either order, and after both a resume
/// starts the account as an enabled registry entry starts (AS-9), unless it
/// was signed out.
pub proof fn lemma_as6_a_stop_keeps_the_pause(current: AccountState, keys: bool)
    ensures
        spec_edge(
            spec_edge(
                spec_edge(AccountState::Syncing, EdgeModel::Pause),
                EdgeModel::Step(StepModel::Stop),
            ),
            EdgeModel::Resume { keys: true },
        ) == AccountState::Starting,
        spec_edge(
            spec_edge(
                spec_edge(AccountState::Syncing, EdgeModel::Pause),
                EdgeModel::Step(StepModel::Stop),
            ),
            EdgeModel::Resume { keys: false },
        ) == AccountState::Locked,
        spec_edge(spec_edge(current, EdgeModel::Pause), EdgeModel::Step(StepModel::Stop))
            == spec_edge(spec_edge(current, EdgeModel::Step(StepModel::Stop)), EdgeModel::Pause),
        !spec_signed_out(current) ==> spec_edge(
            spec_edge(spec_edge(current, EdgeModel::Pause), EdgeModel::Step(StepModel::Stop)),
            EdgeModel::Resume { keys },
        ) == spec_at_restore(true, keys),
        // Why a resume waits for the stop of the old actor (added
        // 2026-12-19 after the audit of the frozen spec): asked after the
        // resume, that stop gives `Stopped`, as it does after a login.
        spec_edge(
            spec_edge(
                spec_edge(AccountState::Syncing, EdgeModel::Pause),
                EdgeModel::Resume { keys: true },
            ),
            EdgeModel::Step(StepModel::Stop),
        ) == AccountState::Stopped,
        spec_edge(
            spec_edge(AccountState::SignedOut, EdgeModel::SignedIn { same_device: false }),
            EdgeModel::Step(StepModel::Stop),
        ) == AccountState::Stopped,
        // The same for an unlock and for a restart of the actor (added
        // 2026-12-19 after the re-audit). A resume without the keys gives
        // `Locked`; the unlock after it starts the account, and the paused
        // actor's late stop then gives `Stopped`. With the stop first, the
        // run ends `Starting`.
        spec_edge(
            spec_edge(
                spec_edge(
                    spec_edge(AccountState::Syncing, EdgeModel::Pause),
                    EdgeModel::Resume { keys: false },
                ),
                EdgeModel::Unlocked,
            ),
            EdgeModel::Step(StepModel::Stop),
        ) == AccountState::Stopped,
        spec_edge(
            spec_edge(
                spec_edge(
                    spec_edge(AccountState::Syncing, EdgeModel::Pause),
                    EdgeModel::Step(StepModel::Stop),
                ),
                EdgeModel::Resume { keys: false },
            ),
            EdgeModel::Unlocked,
        ) == AccountState::Starting,
        // A restart's new run starts where `at_restore(true, true)` says;
        // the old actor's late stop then gives `Stopped`.
        spec_edge(spec_at_restore(true, true), EdgeModel::Step(StepModel::Stop))
            == AccountState::Stopped,
{
}

/// AS-6 in values (added 2026-12-19 after the audit's V-3): a stop ends
/// what runs and keeps why nothing runs. Each of the five states that sync
/// or send is `Stopped` after a stop. A server kyubi does not support stays
/// `Unsupported` through the stop of its actor (D13), a locked account
/// stays `Locked`, and an unlock after the stop still starts it (AS-10).
pub proof fn lemma_as6_a_stop_ends_what_runs_and_keeps_why_nothing_runs()
    ensures
        spec_edge(AccountState::Starting, EdgeModel::Step(StepModel::Stop))
            == AccountState::Stopped,
        spec_edge(AccountState::WaitingForTor, EdgeModel::Step(StepModel::Stop))
            == AccountState::Stopped,
        spec_edge(AccountState::Syncing, EdgeModel::Step(StepModel::Stop)) == AccountState::Stopped,
        spec_edge(AccountState::Offline, EdgeModel::Step(StepModel::Stop)) == AccountState::Stopped,
        spec_edge(AccountState::Error, EdgeModel::Step(StepModel::Stop)) == AccountState::Stopped,
        spec_edge(
            spec_edge(AccountState::Syncing, EdgeModel::ServerCheck { supported: false }),
            EdgeModel::Step(StepModel::Stop),
        ) == AccountState::Unsupported,
        spec_edge(
            spec_edge(AccountState::Locked, EdgeModel::Step(StepModel::Stop)),
            EdgeModel::Unlocked,
        ) == AccountState::Starting,
        spec_edge(AccountState::Paused, EdgeModel::Step(StepModel::Stop)) == AccountState::Paused,
        spec_edge(AccountState::SoftLoggedOut, EdgeModel::Step(StepModel::Stop))
            == AccountState::SoftLoggedOut,
        spec_edge(AccountState::SignedOut, EdgeModel::Step(StepModel::Stop))
            == AccountState::SignedOut,
        spec_edge(AccountState::Stopped, EdgeModel::Step(StepModel::Stop)) == AccountState::Stopped,
{
}

} // verus!
