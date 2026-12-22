// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! When the announcer hears that an account lost its Tor connection.
//!
//! Component 34 of [verification.md](../../../../docs/verification.md),
//! property AN-11 (Q315). The shell keeps one [`TorWatch`] for each account
//! and steps it with every state the account's actor publishes, in order.
//! [`TorWatch::step`] answers whether that state is a loss to step the
//! announcer with as `Heard::TorLost` (D15): an account under the `tor`
//! policy that was syncing now waits for Tor. It is heard once for an
//! outage. An account that never synced loses nothing, and neither does one
//! that was paused, stopped, locked or signed out in between.
//!
//! An account under another policy never loses a Tor connection kyubi knows
//! of: it does not supervise a `tor-external` account's Tor (AS-11).
//!
//! Nothing here holds a Matrix identifier.
use crate::account_state::AccountState;
use crate::egress::NetworkPolicy;
use vstd::prelude::*;

verus! {

/// AN-11. Whether an account that was connected still counts as connected in
/// a state other than `Syncing`: its sync stopped on an error and is tried
/// again. Such an error is often the first sign of the outage itself.
pub closed spec fn spec_tor_outlives(state: AccountState) -> bool {
    state is Offline || state is Error
}

/// AN-11. Whether an account counts as connected through Tor once it
/// published `state`: it is under the `tor` policy, and it syncs, or was
/// connected before and only its sync stopped on an error.
pub closed spec fn spec_tor_connected(
    connected: bool,
    policy: NetworkPolicy,
    state: AccountState,
) -> bool {
    policy is Tor && (state is Syncing || connected && spec_tor_outlives(state))
}

/// AN-11. Whether an account that published `state` lost its Tor connection
/// with it: it is under the `tor` policy, was connected, and now waits for
/// Tor.
pub closed spec fn spec_tor_lost(
    connected: bool,
    policy: NetworkPolicy,
    state: AccountState,
) -> bool {
    policy is Tor && connected && state is WaitingForTor
}

/// AN-11. Whether an account counts as connected after the first `n` states
/// of a run that began with a new watch.
pub closed spec fn spec_tor_run(policy: NetworkPolicy, states: Seq<AccountState>, n: nat) -> bool
    recommends
        n <= states.len(),
    decreases n,
{
    if n == 0 {
        false
    } else {
        spec_tor_connected(spec_tor_run(policy, states, (n - 1) as nat), policy, states[n - 1])
    }
}

/// AN-11. Whether the state at place `i` of such a run is heard as a loss.
pub closed spec fn spec_tor_lost_at(
    policy: NetworkPolicy,
    states: Seq<AccountState>,
    i: int,
) -> bool
    recommends
        0 <= i < states.len(),
{
    spec_tor_lost(spec_tor_run(policy, states, i as nat), policy, states[i])
}

/// Whether one account counts as connected through kyubi's Tor. Its field is
/// private: a watch begins with [`TorWatch::unconnected`] and changes only by
/// [`TorWatch::step`], so no caller says that an account was connected.
#[derive(Clone, Copy)]
pub struct TorWatch {
    /// Whether the account counts as connected.
    connected: bool,
}

impl View for TorWatch {
    type V = bool;

    closed spec fn view(&self) -> bool {
        self.connected
    }
}

/// The answer of [`TorWatch::step`].
#[derive(Clone, Copy)]
pub struct TorStepped {
    /// The watch, for the account's next state.
    pub watch: TorWatch,
    /// Whether the account lost its Tor connection with this state: step the
    /// announcer with `Heard::TorLost` for the account.
    pub lost: bool,
}

impl TorWatch {
    /// The watch of an account of which no state was heard yet: it is not
    /// connected.
    ///
    /// AN-11: the function has no precondition and never panics.
    pub fn unconnected() -> (watch: TorWatch)
        ensures
            !watch@,
            forall|policy: NetworkPolicy, states: Seq<AccountState>|
                watch@ == #[trigger] spec_tor_run(policy, states, 0),
    {
        TorWatch { connected: false }
    }

    /// Takes the next state an account's actor published. `policy` is the
    /// network policy the account was started under.
    ///
    /// AN-11: the state is a loss exactly when the account is under the `tor`
    /// policy, counted as connected, and now waits for Tor. It counts as
    /// connected from `Syncing` on, through `Offline` and `Error`, and every
    /// other state ends that, `WaitingForTor` included, so an outage is heard
    /// once. The function has no precondition and never panics.
    pub fn step(self, policy: NetworkPolicy, state: AccountState) -> (r: TorStepped)
        ensures
            r.watch@ == spec_tor_connected(self@, policy, state),
            r.lost == spec_tor_lost(self@, policy, state),
            // AN-11 again, told by states. No other policy has a connection
            // to lose.
            policy is TorExternal || policy is Proxy || policy is Direct ==> !r.lost && !r.watch@,
            // The one state heard, and only of a connected account; the
            // outage is over with it for the watch.
            policy is Tor && state is WaitingForTor ==> r.lost == self@ && !r.watch@,
            policy is Tor && state is Syncing ==> !r.lost && r.watch@,
            // The sync stopped on an error: nothing is heard or forgotten.
            policy is Tor && (state is Offline || state is Error) ==> !r.lost && r.watch@ == self@,
            // A start, and every state in which nothing runs.
            policy is Tor && (state is Starting || state is Locked || state is Paused
                || state is Unsupported || state is SoftLoggedOut || state is SignedOut
                || state is Stopped) ==> !r.lost && !r.watch@,
    {
        let (connected, lost) = match (policy, state) {
            (NetworkPolicy::Tor, AccountState::Syncing) => (true, false),
            (NetworkPolicy::Tor, AccountState::Offline | AccountState::Error) => (
                self.connected,
                false,
            ),
            (NetworkPolicy::Tor, AccountState::WaitingForTor) => (false, self.connected),
            _ => (false, false),
        };
        TorStepped { watch: TorWatch { connected }, lost }
    }
}

/// An account that counts as connected after `n` states is under the `tor`
/// policy, synced at one of them, and published nothing but `Syncing`,
/// `Offline` and `Error` since. The other direction is a lemma of its own:
/// one lemma for both exceeds the resource limit, since the state on which
/// one quantifier fails is a trigger of the other.
proof fn lemma_connected_has_synced(policy: NetworkPolicy, states: Seq<AccountState>, n: nat)
    requires
        n <= states.len(),
    ensures
        spec_tor_run(policy, states, n) ==> policy is Tor && (exists|j: int|
            0 <= j < n && (#[trigger] states[j]) is Syncing && forall|k: int|
                j < k < n ==> (#[trigger] states[k]) is Syncing || states[k] is Offline
                    || states[k] is Error),
    decreases n,
{
    if n > 0 {
        lemma_connected_has_synced(policy, states, (n - 1) as nat);
    }
}

/// The other way round: a `tor` account that synced, and published nothing
/// but `Syncing`, `Offline` and `Error` since, counts as connected.
proof fn lemma_synced_is_connected(policy: NetworkPolicy, states: Seq<AccountState>, n: nat)
    requires
        n <= states.len(),
    ensures
        policy is Tor && (exists|j: int|
            0 <= j < n && (#[trigger] states[j]) is Syncing && forall|k: int|
                j < k < n ==> (#[trigger] states[k]) is Syncing || states[k] is Offline
                    || states[k] is Error) ==> spec_tor_run(policy, states, n),
    decreases n,
{
    if n > 0 {
        lemma_synced_is_connected(policy, states, (n - 1) as nat);
    }
}

/// AN-11, by what was heard and not by what the watch keeps: a state is a
/// loss exactly when the account is under the `tor` policy, waits for Tor
/// with this state, synced at some state before, and published nothing but
/// `Syncing`, `Offline` and `Error` from there to here.
pub proof fn lemma_an11_a_loss_by_its_history(
    policy: NetworkPolicy,
    states: Seq<AccountState>,
    i: int,
)
    requires
        0 <= i < states.len(),
    ensures
        spec_tor_lost_at(policy, states, i) <==> policy is Tor && states[i] is WaitingForTor && (
        exists|j: int|
            0 <= j < i && (#[trigger] states[j]) is Syncing && forall|k: int|
                j < k < i ==> (#[trigger] states[k]) is Syncing || states[k] is Offline
                    || states[k] is Error),
{
    lemma_connected_has_synced(policy, states, i as nat);
    lemma_synced_is_connected(policy, states, i as nat);
}

/// AN-11. Once for an outage: between two losses of one account it synced.
pub proof fn lemma_an11_once_an_outage(
    policy: NetworkPolicy,
    states: Seq<AccountState>,
    i: int,
    j: int,
)
    requires
        0 <= i < j < states.len(),
        spec_tor_lost_at(policy, states, i),
        spec_tor_lost_at(policy, states, j),
    ensures
        exists|k: int| i < k < j && (#[trigger] states[k]) is Syncing,
{
    // The `Syncing` before `j` cannot lie at or before `i`: `states[i]`, a
    // `WaitingForTor`, would stand between them.
    lemma_an11_a_loss_by_its_history(policy, states, j);
}

/// AN-11, in values: the runs a `tor` account's actor publishes, and what is
/// heard of each.
pub proof fn lemma_an11_cases()
    ensures
        ({
            let tor = NetworkPolicy::Tor;
            let starting = AccountState::Starting;
            let waiting = AccountState::WaitingForTor;
            let syncing = AccountState::Syncing;
            let offline = AccountState::Offline;
            let error = AccountState::Error;
            // The bridge goes down under a running sync, whether the sync
            // reports its own error first or not.
            &&& spec_tor_lost_at(tor, seq![starting, syncing, waiting], 2)
            &&& spec_tor_lost_at(tor, seq![starting, syncing, offline, waiting], 3)
            &&& spec_tor_lost_at(tor, seq![starting, syncing, error, waiting], 3)
            &&& spec_tor_lost_at(
                tor,
                seq![syncing, offline, error, offline, waiting],
                4,
            )
            // A restored or added account that waits before it synced.
            &&& !spec_tor_lost_at(tor, seq![waiting], 0)
            &&& !spec_tor_lost_at(tor, seq![starting, waiting], 1)
            &&& !spec_tor_lost_at(
                tor,
                seq![starting, offline, waiting],
                2,
            )
            // Once for an outage: told again, and a bridge that was ready
            // and went down before the account synced.
            &&& !spec_tor_lost_at(tor, seq![syncing, waiting, waiting], 2)
            &&& !spec_tor_lost_at(tor, seq![syncing, waiting, starting, waiting], 3)
            &&& !spec_tor_lost_at(
                tor,
                seq![syncing, waiting, offline, waiting],
                3,
            )
            // The connection returns: nothing is heard, and the next outage
            // is.
            &&& !spec_tor_lost_at(tor, seq![syncing, waiting, starting, syncing], 2)
            &&& !spec_tor_lost_at(tor, seq![syncing, waiting, starting, syncing], 3)
            &&& spec_tor_lost_at(
                tor,
                seq![syncing, waiting, starting, syncing, waiting],
                4,
            )
            // A network error alone is no loss.
            &&& !spec_tor_lost_at(
                tor,
                seq![syncing, offline],
                1,
            )
            // A start in between, of an actor whose predecessor said nothing.
            &&& !spec_tor_lost_at(
                tor,
                seq![syncing, starting, waiting],
                2,
            )
            // The same outage under the other policies.
            &&& !spec_tor_lost_at(NetworkPolicy::TorExternal, seq![syncing, waiting], 1)
            &&& !spec_tor_lost_at(NetworkPolicy::TorExternal, seq![syncing, offline], 1)
            &&& !spec_tor_lost_at(NetworkPolicy::Proxy, seq![syncing, waiting], 1)
            &&& !spec_tor_lost_at(NetworkPolicy::Direct, seq![syncing, waiting], 1)
        }),
{
    // The longest run is five states, the last of them told to a watch that
    // took four.
    reveal_with_fuel(spec_tor_run, 5);
}

/// AN-11, in values: an account that synced and was then paused, stopped,
/// locked, found unsupported or signed out loses nothing when it waits for
/// Tor again, at once or after its start.
pub proof fn lemma_an11_an_ended_run_loses_nothing(ended: AccountState)
    requires
        ended is Paused || ended is Stopped || ended is Locked || ended is Unsupported
            || ended is SoftLoggedOut || ended is SignedOut,
    ensures
        ({
            let tor = NetworkPolicy::Tor;
            let starting = AccountState::Starting;
            let waiting = AccountState::WaitingForTor;
            let syncing = AccountState::Syncing;
            let offline = AccountState::Offline;
            &&& !spec_tor_lost_at(tor, seq![syncing, ended], 1)
            &&& !spec_tor_lost_at(tor, seq![syncing, ended, waiting], 2)
            &&& !spec_tor_lost_at(tor, seq![syncing, ended, starting, waiting], 3)
            &&& !spec_tor_lost_at(tor, seq![syncing, offline, ended, starting, waiting], 4)
        }),
{
}

} // verus!
