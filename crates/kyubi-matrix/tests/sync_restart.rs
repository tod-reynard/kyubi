// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi_core::sync_restart` (component 45 of verification.md,
//! SY-1 to SY-11: when an account's sync starts again after an error, D107,
//! bug B2), kept here because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! Their expected values come from D107's prose and numbers, apart from
//! the specification. A running account whose network is dropped and
//! restored is `kyubi-e2e`'s `outage` module.

use kyubi_core::account_state::{AccountState, SyncReport};
use kyubi_core::notify::ListState;
use kyubi_core::sync_restart::{
    NetworkReport, RESTART_BOUNDS, Reach, RestartBounds, RestartPlan, Restarts, after_network,
    after_report, after_response, after_wake, responded, restart_due,
};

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

const REPORTS: [SyncReport; 5] = [
    SyncReport::Idle,
    SyncReport::Running,
    SyncReport::Offline,
    SyncReport::Error,
    SyncReport::Terminated,
];

const LISTS: [ListState; 6] = [
    ListState::Init,
    ListState::SettingUp,
    ListState::Recovering,
    ListState::Running,
    ListState::Error,
    ListState::Terminated,
];

/// D107's windows, in milliseconds, for the first failures after a sync
/// response: 1–2 s, doubling, up to 30–60 s.
const WINDOWS: [(u32, u32); 6] = [
    (1_000, 2_000),
    (2_000, 4_000),
    (4_000, 8_000),
    (8_000, 16_000),
    (16_000, 32_000),
    (30_000, 60_000),
];

/// A few seeds, spread over the range.
const SEEDS: [u64; 6] = [0, 1, 999, 1_000_001, u64::MAX / 3, u64::MAX];

/// The count after `n` failures.
fn failed(n: u32) -> Restarts {
    let mut restarts = Restarts::new();
    for _ in 0..n {
        restarts = after_report(restarts, SyncReport::Error, Some(0), RESTART_BOUNDS).0;
    }
    restarts
}

/// The delay a plan arms; `None` when it arms nothing.
fn armed(plan: RestartPlan) -> Option<u32> {
    match plan {
        RestartPlan::After { ms } => Some(ms),
        RestartPlan::Keep => None,
    }
}

/// The delay a failure's plan arms, which it must.
fn delay(plan: RestartPlan) -> u32 {
    armed(plan).expect("a failure arms a restart")
}

/// SY-1, SY-2, SY-7: each failure arms a restart within D107's window for
/// the failures before it, and from the sixth on within 30–60 s; with no
/// seed the delay is the window's top.
#[test]
fn sy2_a_failure_waits_within_its_window() {
    for (n, (lo, hi)) in (0_u32..).zip(WINDOWS) {
        for report in [SyncReport::Error, SyncReport::Offline] {
            for seed in SEEDS {
                let (_, plan) = after_report(failed(n), report, Some(seed), RESTART_BOUNDS);
                let ms = delay(plan);
                assert!((lo..=hi).contains(&ms), "failure {n}, seed {seed}: {ms}");
            }
            let (_, plan) = after_report(failed(n), report, None, RESTART_BOUNDS);
            assert_eq!(delay(plan), hi, "failure {n} with no seed");
        }
    }
}

/// SY-2, Q364: an account never stops trying; long after the cap its
/// failures still wait 30–60 s, and never longer.
#[test]
fn sy2_an_account_never_gives_up() {
    let mut restarts = Restarts::new();
    for n in 0..200_u32 {
        let (next, plan) = after_report(
            restarts,
            SyncReport::Offline,
            Some(u64::from(n)),
            RESTART_BOUNDS,
        );
        let ms = delay(plan);
        assert!((1_000..=60_000).contains(&ms), "failure {n}: {ms}");
        if n >= 5 {
            assert!(ms >= 30_000, "failure {n}: {ms}");
        }
        restarts = next;
    }
    assert_eq!(restarts.failures(), 200);
}

/// SY-1, SY-3: a report that is no failure arms nothing and leaves the
/// count; a failure adds one.
#[test]
fn sy1_only_a_failure_arms_a_restart() {
    for report in REPORTS {
        for n in [0, 1, 7] {
            let (next, plan) = after_report(failed(n), report, Some(5), RESTART_BOUNDS);
            if matches!(report, SyncReport::Error | SyncReport::Offline) {
                assert!(matches!(plan, RestartPlan::After { .. }), "{report:?}");
                assert_eq!(next.failures(), n + 1, "{report:?}");
            } else {
                assert_eq!(plan, RestartPlan::Keep, "{report:?}");
                assert_eq!(next.failures(), n, "{report:?}");
            }
        }
    }
}

/// SY-3, D107 as amended for the audit's A2: the count starts at none and
/// is cleared once the room list runs again, not on the first response
/// after a start, so a sync that fails right after it still backs off.
#[test]
fn sy3_the_room_list_running_clears_the_count() {
    assert_eq!(Restarts::new().failures(), 0);
    for list in LISTS {
        let after = after_response(failed(4), list);
        if list == ListState::Running {
            assert_eq!(after.failures(), 0, "{list:?}");
        } else {
            assert_eq!(after.failures(), 4, "{list:?}");
        }
    }
}

/// SY-4, SY-7: a wake arms a restart within 0–5 s and leaves the count;
/// with no seed it waits the 5 s.
#[test]
fn sy4_a_wake_comes_soon() {
    for n in [0, 3, 40] {
        for seed in SEEDS {
            let (next, plan) = after_wake(failed(n), Some(seed), RESTART_BOUNDS);
            let ms = armed(plan).expect("a wake arms a restart");
            assert!(ms <= 5_000, "{ms}");
            assert_eq!(next.failures(), n);
        }
        let (_, plan) = after_wake(failed(n), None, RESTART_BOUNDS);
        assert_eq!(plan, RestartPlan::After { ms: 5_000 });
    }
}

/// SY-5, D6: the service starts again only for an account that is
/// syncing, offline or in error; never for one signed out, paused, locked,
/// stopped, unsupported, still starting or waiting for its Tor bridge.
#[test]
fn sy5_only_a_live_account_with_a_service_restarts() {
    for state in STATES {
        let want = matches!(
            state,
            AccountState::Syncing | AccountState::Offline | AccountState::Error
        );
        assert_eq!(restart_due(state), want, "{state:?}");
    }
}

/// SY-6: the room list's state says a response arrived once it is set up,
/// recovering or running; not before its first, nor after an error or a
/// stop.
#[test]
fn sy6_a_response_is_a_list_state_after_one() {
    for list in LISTS {
        let want = matches!(
            list,
            ListState::SettingUp | ListState::Recovering | ListState::Running
        );
        assert_eq!(responded(list), want, "{list:?}");
    }
}

/// SY-8, D11: the delay comes from the account's own seed and count alone:
/// the same seed and count give the same delay, and the seeds of one
/// window's width give every delay of the window once.
#[test]
fn sy8_each_account_draws_its_own_delay() {
    for (n, (lo, hi)) in (0_u32..).zip(WINDOWS) {
        let mut seen = vec![false; usize::try_from(hi - lo + 1).expect("a small window")];
        for seed in 0..u64::from(hi - lo + 1) {
            let a = delay(after_report(failed(n), SyncReport::Error, Some(seed), RESTART_BOUNDS).1);
            let b = delay(after_report(failed(n), SyncReport::Error, Some(seed), RESTART_BOUNDS).1);
            assert_eq!(a, b);
            let slot = usize::try_from(a - lo).expect("within the window");
            assert!(!seen[slot], "failure {n}: {a} twice");
            seen[slot] = true;
        }
        assert!(seen.iter().all(|s| *s), "failure {n}: a delay never drawn");
    }
}

/// SY-7, the audit's A5: whatever bounds a caller passes, a failure never
/// restarts at once.
#[test]
fn sy7_no_bounds_restart_at_once() {
    for (first_ms, cap_ms) in [(0, 0), (0, 10), (1, 1), (1, 0), (10, 0), (2, 2)] {
        let bounds = RestartBounds {
            first_ms,
            cap_ms,
            wake_ms: 0,
        };
        for n in [0, 1, 40] {
            for seed in [Some(0), Some(u64::MAX), None] {
                let (_, plan) = after_report(failed(n), SyncReport::Error, seed, bounds);
                assert!(delay(plan) >= 1, "{bounds:?} after {n}");
            }
        }
    }
}

/// SY-11, D795: "only when the network reaches further than before (a way
/// out, then the internet), or when one that reaches somewhere goes over
/// another connection", over every state `NetworkManager` could name.
#[test]
fn sy11_the_network_wakes_when_it_reaches_further_or_is_another_one() {
    // NMState's names, as its interface lists them; `None` says nothing.
    let rank = |state: u32| match state {
        0..=9 | 30..=49 => None,
        10..=29 | 50..=59 => Some(0),
        60..=69 => Some(1),
        _ => Some(2),
    };
    let reaches = [Reach::Nowhere, Reach::Part, Reach::Internet];
    for (at, before) in reaches.into_iter().enumerate() {
        for state in (0..=100).chain([u32::MAX]) {
            let now = rank(state).unwrap_or(at);
            assert_eq!(
                after_network(before, NetworkReport::State(state)),
                (reaches[now], now > at),
                "{state} after {before:?}"
            );
        }
        for another in [false, true] {
            assert_eq!(
                after_network(before, NetworkReport::Connection { another }),
                (before, another && at > 0)
            );
        }
    }
}
