// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi_core::send_queue` (component 99 of verification.md, SQ-1
//! to SQ-9: when an account's send queue is switched on again, D320, bug
//! B39), kept here because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! Their expected values come from D320's prose and D107's numbers, apart
//! from the specification. A running account whose sends fail is
//! `kyubi-e2e`'s `outage` module.

use kyubi_core::account_state::AccountState;
use kyubi_core::send_queue::{
    ResendPlan, Resends, SendReport, after_send_report, switch_due, switches_on,
};
use kyubi_core::sync_restart::RESTART_BOUNDS;
use proptest::prelude::*;

const FAILED: SendReport = SendReport::Failed { recoverable: true };

const REPORTS: [SendReport; 5] = [
    SendReport::Sent,
    FAILED,
    SendReport::Failed { recoverable: false },
    SendReport::Missed,
    SendReport::Other,
];

const STATES: [AccountState; 11] = [
    AccountState::Locked,
    AccountState::Starting,
    AccountState::WaitingForTor,
    AccountState::Syncing,
    AccountState::Offline,
    AccountState::Error,
    AccountState::Paused,
    AccountState::Unsupported,
    AccountState::SoftLoggedOut,
    AccountState::SignedOut,
    AccountState::Stopped,
];

/// D107's windows, in milliseconds, for the first timers: 1–2 s, doubling,
/// up to 30–60 s.
const WINDOWS: [(u32, u32); 6] = [
    (1_000, 2_000),
    (2_000, 4_000),
    (4_000, 8_000),
    (8_000, 16_000),
    (16_000, 32_000),
    (30_000, 60_000),
];

/// The count and the delay after `report`, which none may be pending for.
fn hear(resends: Resends, report: SendReport, seed: Option<u64>) -> (Resends, Option<u32>) {
    let (next, plan) = after_send_report(resends, report, false, seed, RESTART_BOUNDS);
    let ms = match plan {
        ResendPlan::After { ms } => Some(ms),
        ResendPlan::Keep => None,
    };
    (next, ms)
}

/// SQ-2: each timer waits within D107's window for the ones before it, and
/// from the sixth on within 30–60 s, however often sends fail; with no seed
/// the delay is the window's top.
#[test]
fn sq2_each_try_waits_within_its_window() {
    let mut resends = Resends::new();
    for n in 0..40_usize {
        let (lo, hi) = WINDOWS[n.min(WINDOWS.len() - 1)];
        for seed in [0, 1, 999, u64::MAX / 3, u64::MAX] {
            let (_, ms) = hear(resends, FAILED, Some(seed));
            let ms = ms.expect("a failure arms the timer");
            assert!((lo..=hi).contains(&ms), "timer {n}, seed {seed}: {ms}");
        }
        let (next, ms) = hear(resends, FAILED, None);
        assert_eq!(ms, Some(hi), "timer {n} with no seed");
        resends = next;
    }
    assert_eq!(resends.failures(), 40);
}

/// SQ-4: a step asks for a switch when it leads into `Syncing`, and none
/// other does.
#[test]
fn sq4_a_step_into_syncing_asks() {
    for before in STATES {
        for after in STATES {
            let want = after == AccountState::Syncing && before != AccountState::Syncing;
            assert_eq!(switches_on(before, after), want, "{before:?} to {after:?}");
        }
    }
}

/// SQ-5, D6: the queue is switched on for an account that syncs or whose
/// sync stopped on an error, and never for one that is offline, signed out,
/// paused, locked, stopped, unsupported, starting or waiting for Tor.
#[test]
fn sq5_only_an_account_that_may_send_is_switched_on() {
    for state in STATES {
        let want = matches!(state, AccountState::Syncing | AccountState::Error);
        assert_eq!(switch_due(state), want, "{state:?}");
    }
}

proptest! {
    /// SQ-1, SQ-3: over any reports, with timers that end or stay, the
    /// timer is armed by a recoverable failure or missed reports with none
    /// pending, and by nothing else; the count follows the timers armed and
    /// starts over with a request that was sent.
    #[test]
    fn sq1_sq3_a_run_of_reports(
        steps in proptest::collection::vec(
            (proptest::sample::select(&REPORTS[..]), any::<bool>(), any::<Option<u64>>()),
            0..60,
        ),
    ) {
        let mut resends = Resends::new();
        let mut pending = false;
        let mut armed = 0_u32;
        for (report, ends, seed) in steps {
            if ends {
                pending = false;
            }
            let (next, plan) =
                after_send_report(resends, report, pending, seed, RESTART_BOUNDS);
            let failure = report == FAILED || report == SendReport::Missed;
            if failure && !pending {
                let waits = matches!(plan, ResendPlan::After { ms } if ms >= 1_000);
                prop_assert!(waits, "{:?}", plan);
                pending = true;
                armed += 1;
            } else {
                prop_assert!(plan == ResendPlan::Keep);
                if report == SendReport::Sent {
                    armed = 0;
                }
            }
            prop_assert_eq!(next.failures(), armed);
            resends = next;
        }
    }
}
