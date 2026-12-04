// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Account state: where an account goes when its homeserver stops accepting
//! its access token.
//!
//! Component 18 of [verification.md](../../../docs/verification.md),
//! properties AS-1 to AS-3. matrix-sdk reports
//! `SessionChange::UnknownToken` with the server's `soft_logout` flag, and
//! the account moves to `SoftLoggedOut` or `SignedOut`
//! ([accounts-and-crypto.md](../../../docs/accounts-and-crypto.md#token-refresh-and-server-side-sign-out)).
//! Which of the two is decided here (D15). The account actor converts the
//! SDK's value into the flag, calls [`after_unknown_token`] with its current
//! state, then stops its sync and send paths and publishes the answer.
//!
//! [`AccountState`] is the plain enum of that document's States diagram.
//! The other transitions of the diagram are not placed in the core yet.
use vstd::prelude::*;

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
/// is starting, waiting for Tor, syncing, or offline and retrying.
pub closed spec fn spec_syncs_or_sends(state: AccountState) -> bool {
    state is Starting || state is WaitingForTor || state is Syncing || state is Offline
}

/// The state one account actor publishes, as the States diagram of
/// accounts-and-crypto.md names them.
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
    /// The user paused the account: it sends nothing at all.
    Paused,
    /// The server lacks what kyubi requires (D13).
    Unsupported,
    /// The server rejected the access token and keeps the device: signing
    /// in again with the same device keeps its keys.
    SoftLoggedOut,
    /// The server rejected the access token and the device is gone.
    SignedOut,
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
{
    match current {
        AccountState::SignedOut => AccountState::SignedOut,
        AccountState::Locked
        | AccountState::Starting
        | AccountState::WaitingForTor
        | AccountState::Syncing
        | AccountState::Offline
        | AccountState::Paused
        | AccountState::Unsupported
        | AccountState::SoftLoggedOut => {
            if soft_logout {
                AccountState::SoftLoggedOut
            } else {
                AccountState::SignedOut
            }
        },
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

/// AS-2. Nothing more is sent: the answer is never a state that syncs or
/// sends, from any state and with either flag.
pub proof fn lemma_as2_never_syncs_or_sends(current: AccountState, soft_logout: bool)
    ensures
        !spec_syncs_or_sends(spec_after_unknown_token(current, soft_logout)),
        spec_syncs_or_sends(AccountState::Starting),
        spec_syncs_or_sends(AccountState::WaitingForTor),
        spec_syncs_or_sends(AccountState::Syncing),
        spec_syncs_or_sends(AccountState::Offline),
{
}

} // verus!
