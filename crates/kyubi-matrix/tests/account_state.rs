// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi_core::account_state` (component 18 of verification.md,
//! AS-1 to AS-3), kept here because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! The table is written from accounts-and-crypto.md's prose, apart from the
//! specification. The actor does not call the function yet (TODO.md), so
//! the actor test the design asks for is not here.

use kyubi_core::account_state::{AccountState, after_unknown_token};

const STATES: [AccountState; 9] = [
    AccountState::Locked,
    AccountState::Starting,
    AccountState::WaitingForTor,
    AccountState::Syncing,
    AccountState::Offline,
    AccountState::Paused,
    AccountState::Unsupported,
    AccountState::SoftLoggedOut,
    AccountState::SignedOut,
];

/// AS-1, AS-3: from every state, a rejection the server calls soft gives
/// `SoftLoggedOut`, unless the account was already signed out, and any
/// other rejection gives `SignedOut`.
#[test]
fn soft_only_when_the_server_said_so() {
    for current in STATES {
        let soft = after_unknown_token(current, true);
        let hard = after_unknown_token(current, false);
        if current == AccountState::SignedOut {
            assert_eq!(soft, AccountState::SignedOut);
        } else {
            assert_eq!(soft, AccountState::SoftLoggedOut);
        }
        assert_eq!(hard, AccountState::SignedOut);
    }
}

/// AS-2: no answer is a state that syncs or sends.
#[test]
fn the_answer_never_syncs_or_sends() {
    for current in STATES {
        for soft_logout in [false, true] {
            let next = after_unknown_token(current, soft_logout);
            assert!(matches!(
                next,
                AccountState::SoftLoggedOut | AccountState::SignedOut
            ));
        }
    }
}

/// AS-1: a hard sign-out is never turned back into a soft one, whatever
/// arrives afterwards.
#[test]
fn a_hard_sign_out_stays_hard() {
    for current in STATES {
        let hard = after_unknown_token(current, false);
        assert_eq!(after_unknown_token(hard, true), AccountState::SignedOut);
        assert_eq!(after_unknown_token(hard, false), AccountState::SignedOut);
    }
}
