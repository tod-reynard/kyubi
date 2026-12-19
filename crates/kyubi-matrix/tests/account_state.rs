// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi_core::account_state` (component 18 of verification.md,
//! AS-1 to AS-8 and AS-16), kept here because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)),
//! and of the actor's [`StateCell`], which carries the core's answers out.
//! The tables are written from accounts-and-crypto.md's prose and from
//! section 18's properties, apart from the specification.

use kyubi_core::account_state::{
    AccountState, SyncReport, after_pause, after_resume, after_server_check, after_stop,
    after_sync, after_sync_response, after_unknown_token, after_unlock, at_start, sync_phase,
};
use kyubi_core::gate::{SyncPhase, refresh_due};
use kyubi_matrix::account::actor::{AccountEvent, StateCell, state_name};
use tokio::sync::mpsc;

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

/// The states in which an account syncs or sends, or is about to (AS-2),
/// listed here apart from the specification.
fn live(state: AccountState) -> bool {
    matches!(
        state,
        AccountState::Starting
            | AccountState::WaitingForTor
            | AccountState::Syncing
            | AccountState::Offline
            | AccountState::Error
    )
}

fn signed_out(state: AccountState) -> bool {
    matches!(state, AccountState::SoftLoggedOut | AccountState::SignedOut)
}

/// One event of the machine, for the runs below.
#[derive(Clone, Copy, Debug)]
enum Event {
    Sync(SyncReport),
    Response,
    Token(bool),
    Stop,
}

fn step(state: AccountState, event: Event) -> AccountState {
    match event {
        Event::Sync(report) => after_sync(state, report),
        Event::Response => after_sync_response(state),
        Event::Token(soft_logout) => after_unknown_token(state, soft_logout),
        Event::Stop => after_stop(state),
    }
}

fn events() -> Vec<Event> {
    let mut all: Vec<Event> = REPORTS.into_iter().map(Event::Sync).collect();
    all.extend([
        Event::Response,
        Event::Token(true),
        Event::Token(false),
        Event::Stop,
    ]);
    all
}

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

/// AS-2: no answer to a rejected token or to a stop is a state that syncs
/// or sends.
#[test]
fn the_answer_never_syncs_or_sends() {
    for current in STATES {
        for soft_logout in [false, true] {
            assert!(signed_out(after_unknown_token(current, soft_logout)));
        }
        assert!(!live(after_stop(current)));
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

/// AS-5 (as D107 changed it on 2026-12-18): a sync report moves an account
/// that syncs or sends to the state the report names, an idle service
/// changes nothing, the service's `Running` does not bring an account back
/// from `Offline` or `Error` (`start()` sets it before any request), a Tor
/// account waiting for its bridge hears no report, and every other state
/// stays under every report.
#[test]
fn a_sync_report_moves_only_a_live_account() {
    for current in STATES {
        for report in REPORTS {
            let next = after_sync(current, report);
            if live(current) && current != AccountState::WaitingForTor {
                let want = match report {
                    SyncReport::Idle => current,
                    SyncReport::Running
                        if matches!(current, AccountState::Offline | AccountState::Error) =>
                    {
                        current
                    }
                    SyncReport::Running => AccountState::Syncing,
                    SyncReport::Offline => AccountState::Offline,
                    SyncReport::Error => AccountState::Error,
                    SyncReport::Terminated => AccountState::Stopped,
                };
                assert_eq!(next, want, "{current:?} after {report:?}");
            } else {
                assert_eq!(next, current, "{current:?} after {report:?}");
            }
        }
    }
}

/// AS-4, AS-6: a stop ends what runs and keeps why nothing runs. An
/// account that syncs or sends (`Starting`, `WaitingForTor`, `Syncing`,
/// `Offline`, `Error`) is `Stopped` after its actor's shutdown; a
/// signed-out account stays signed out through a stop (accounts-and-crypto.md,
/// States); and, by AS-6 since 2026-12-19 (the audit's V-3), a paused,
/// locked or unsupported account keeps its state, so a resume, an unlock
/// or nothing still decides what comes next. Nothing but a rejected token
/// leaves `Stopped`.
#[test]
fn a_stop_ends_what_runs_and_keeps_why_nothing_runs() {
    for current in STATES {
        let want = match current {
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
        };
        assert_eq!(after_stop(current), want, "{current:?}");
        if signed_out(current) {
            assert_eq!(after_stop(current), current, "{current:?}");
        }
    }
    for report in REPORTS {
        assert_eq!(
            after_sync(AccountState::Stopped, report),
            AccountState::Stopped
        );
    }
    assert_eq!(after_stop(AccountState::Stopped), AccountState::Stopped);
}

/// AS-6, AS-10, AS-12: the runs the stop's rule is for. A pause stops the
/// actor, and that stop keeps the pause, so a resume starts the account
/// (or finds it locked when its keys cannot be read); a stop before or
/// after a pause ends paused; an unsupported server stays unsupported
/// through the stop; and a locked account stopped and then unlocked
/// starts.
#[test]
fn a_stop_keeps_the_pause_it_caused() {
    let paused = after_pause(AccountState::Syncing);
    assert_eq!(paused, AccountState::Paused);
    let stopped = after_stop(paused);
    assert_eq!(after_resume(stopped, true), AccountState::Starting);
    assert_eq!(after_resume(stopped, false), AccountState::Locked);

    assert_eq!(
        after_pause(after_stop(AccountState::Syncing)),
        AccountState::Paused
    );
    assert_eq!(
        after_stop(after_pause(AccountState::Syncing)),
        AccountState::Paused
    );

    let unsupported = after_server_check(AccountState::Starting, false);
    assert_eq!(unsupported, AccountState::Unsupported);
    assert_eq!(after_stop(unsupported), AccountState::Unsupported);

    assert_eq!(
        after_unlock(after_stop(AccountState::Locked)),
        AccountState::Starting
    );
}

/// AS-4, AS-8: over every run of four events from every state, an account
/// that stopped syncing and sending never does again, a signed-out account
/// stays signed out, and a hard sign-out stays hard.
#[test]
fn no_run_restarts_an_account() {
    let events = events();
    let mut runs = 0_u32;
    for start in STATES {
        let mut frontier = vec![(start, !live(start), signed_out(start))];
        for _ in 0..4 {
            let mut next = Vec::new();
            for (state, was_dead, was_out) in &frontier {
                for event in &events {
                    let after = step(*state, *event);
                    assert!(!(*was_dead && live(after)), "{state:?} {event:?}");
                    assert!(!*was_out || signed_out(after), "{state:?} {event:?}");
                    if *state == AccountState::SignedOut {
                        assert_eq!(after, AccountState::SignedOut);
                    }
                    next.push((after, *was_dead || !live(after), signed_out(after)));
                    runs += 1;
                }
            }
            frontier = next;
        }
    }
    assert_eq!(runs, 11 * (9 + 81 + 729 + 6561));
}

/// AS-16 (D107): a sync response brings an account that is starting,
/// syncing, offline or in error to `Syncing`, and leaves every other state,
/// a Tor account waiting for its bridge among them, as it is.
#[test]
fn as16_a_response_brings_sync_back() {
    for current in STATES {
        let want = match current {
            AccountState::Starting
            | AccountState::Syncing
            | AccountState::Offline
            | AccountState::Error => AccountState::Syncing,
            _ => current,
        };
        assert_eq!(after_sync_response(current), want, "{current:?}");
    }
}

/// D107: after an error, only a response brings the account back: a run of
/// sync reports from `Offline` or `Error` never reaches `Syncing`, so the
/// facts refresh (GT-13) and a poll's return wait for a sync that works.
#[test]
fn only_a_response_ends_an_outage() {
    for start in [AccountState::Offline, AccountState::Error] {
        let mut frontier = vec![start];
        for _ in 0..3 {
            let mut next = Vec::new();
            for state in frontier {
                for report in REPORTS {
                    let after = after_sync(state, report);
                    assert_ne!(after, AccountState::Syncing, "{state:?} {report:?}");
                    next.push(after);
                }
            }
            frontier = next;
        }
        assert_eq!(after_sync_response(start), AccountState::Syncing);
        assert!(refresh_due(
            sync_phase(start),
            sync_phase(after_sync_response(start))
        ));
    }
}

/// AS-8: the actor starts in `Starting`, and no run of events from there
/// reaches a state whose edges are not built.
#[test]
fn the_actor_enters_seven_states() {
    assert_eq!(at_start(), AccountState::Starting);
    let events = events();
    let mut seen = vec![at_start()];
    let mut frontier = vec![at_start()];
    while let Some(state) = frontier.pop() {
        for event in &events {
            let after = step(state, *event);
            if !seen.contains(&after) {
                seen.push(after);
                frontier.push(after);
            }
        }
    }
    for state in STATES {
        let unbuilt = matches!(
            state,
            AccountState::Locked
                | AccountState::WaitingForTor
                | AccountState::Paused
                | AccountState::Unsupported
        );
        assert_eq!(seen.contains(&state), !unbuilt, "{state:?}");
    }
}

/// AS-7, GT-13: the server facts are read again exactly when a step leads
/// to `Syncing` from `Offline` or `Error`.
#[test]
fn the_facts_are_read_again_on_a_recovery_only() {
    for last in STATES {
        for now in STATES {
            let due = refresh_due(sync_phase(last), sync_phase(now));
            let want = now == AccountState::Syncing
                && matches!(last, AccountState::Offline | AccountState::Error);
            assert_eq!(due, want, "{last:?} to {now:?}");
        }
    }
    assert_eq!(
        sync_phase(AccountState::SignedOut),
        SyncPhase::TokenRejected
    );
}

/// Every state has its own name, in the words the automation protocol
/// documents.
#[test]
fn every_state_has_its_own_name() {
    let names: Vec<&str> = STATES.into_iter().map(state_name).collect();
    assert_eq!(
        names,
        [
            "locked",
            "starting",
            "waiting_for_tor",
            "syncing",
            "offline",
            "error",
            "paused",
            "unsupported",
            "soft_logged_out",
            "signed_out",
            "stopped",
        ]
    );
}

fn drain(events: &mut mpsc::UnboundedReceiver<AccountEvent>) -> Vec<AccountState> {
    let mut states = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let AccountEvent::State(state) = event {
            states.push(state);
        }
    }
    states
}

/// The actor's cell publishes the core's answer for every step: a soft
/// rejection while syncing gives `soft_logged_out`, the sync service's
/// error that follows it changes nothing, a hard rejection gives
/// `signed_out`, and the shutdown leaves it there.
#[test]
fn the_cell_publishes_a_soft_and_then_a_hard_sign_out() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let cell = StateCell::starting(tx);
    assert_eq!(
        cell.sync_reported(SyncReport::Running).next,
        AccountState::Syncing
    );
    assert_eq!(cell.token_rejected(true).next, AccountState::SoftLoggedOut);
    assert_eq!(
        cell.sync_reported(SyncReport::Error).next,
        AccountState::SoftLoggedOut
    );
    assert_eq!(
        cell.sync_reported(SyncReport::Running).next,
        AccountState::SoftLoggedOut
    );
    assert_eq!(cell.token_rejected(false).next, AccountState::SignedOut);
    assert_eq!(cell.token_rejected(true).next, AccountState::SignedOut);
    assert_eq!(cell.stopped().next, AccountState::SignedOut);
    assert_eq!(cell.get(), AccountState::SignedOut);
    assert_eq!(
        drain(&mut rx),
        [
            AccountState::Starting,
            AccountState::Syncing,
            AccountState::SoftLoggedOut,
            AccountState::SoftLoggedOut,
            AccountState::SoftLoggedOut,
            AccountState::SignedOut,
            AccountState::SignedOut,
            AccountState::SignedOut,
        ]
    );
}

/// From every state the actor can be in when a token is rejected, the cell
/// publishes the core's answer, soft and hard.
#[test]
fn the_cell_signs_out_from_every_state_the_actor_enters() {
    let reach: [(&[SyncReport], AccountState); 4] = [
        (&[], AccountState::Starting),
        (&[SyncReport::Running], AccountState::Syncing),
        (
            &[SyncReport::Running, SyncReport::Offline],
            AccountState::Offline,
        ),
        (
            &[SyncReport::Running, SyncReport::Error],
            AccountState::Error,
        ),
    ];
    for (reports, from) in reach {
        for soft_logout in [true, false] {
            let (tx, mut rx) = mpsc::unbounded_channel();
            let cell = StateCell::starting(tx);
            for report in reports {
                let _stepped = cell.sync_reported(*report);
            }
            assert_eq!(cell.get(), from);
            let want = if soft_logout {
                AccountState::SoftLoggedOut
            } else {
                AccountState::SignedOut
            };
            assert_eq!(cell.token_rejected(soft_logout).next, want);
            assert_eq!(drain(&mut rx).last(), Some(&want));
        }
    }
    // After the actor's own stop a rejection still signs the account out.
    let (tx, _rx) = mpsc::unbounded_channel();
    let cell = StateCell::starting(tx);
    assert_eq!(cell.stopped().next, AccountState::Stopped);
    assert_eq!(cell.token_rejected(true).next, AccountState::SoftLoggedOut);
}

/// A step says whether the facts are due and whether anyone still listens:
/// a recovery asks for the facts, and a cell whose receiver is gone says
/// so, which ends the sync task's loop.
#[test]
fn a_step_reports_a_recovery_and_a_gone_receiver() {
    let (tx, rx) = mpsc::unbounded_channel();
    let cell = StateCell::starting(tx);
    assert!(!cell.sync_reported(SyncReport::Running).refresh_facts);
    assert!(!cell.sync_reported(SyncReport::Offline).refresh_facts);
    // The service's `Running` after a restart is no recovery (D107).
    let restarted = cell.sync_reported(SyncReport::Running);
    assert!(!restarted.refresh_facts && restarted.heard);
    assert_eq!(restarted.next, AccountState::Offline);
    let recovered = cell.responded();
    assert!(recovered.refresh_facts && recovered.heard);
    assert!(!cell.sync_reported(SyncReport::Error).refresh_facts);
    assert!(cell.responded().refresh_facts);
    drop(rx);
    assert!(!cell.sync_reported(SyncReport::Offline).heard);
    assert_eq!(cell.get(), AccountState::Offline);
}

/// The cell tells a response that changes nothing to no one: the room list
/// reports every response, and `Syncing` is published once.
#[test]
fn a_response_is_published_only_when_it_changes_the_state() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let cell = StateCell::starting(tx);
    assert_eq!(cell.responded().next, AccountState::Syncing);
    assert_eq!(cell.responded().next, AccountState::Syncing);
    assert_eq!(
        cell.sync_reported(SyncReport::Error).next,
        AccountState::Error
    );
    assert_eq!(cell.responded().next, AccountState::Syncing);
    let quiet = cell.responded();
    assert!(quiet.heard && !quiet.refresh_facts);
    assert_eq!(
        drain(&mut rx),
        [
            AccountState::Starting,
            AccountState::Syncing,
            AccountState::Error,
            AccountState::Syncing,
        ]
    );
}
