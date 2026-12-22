// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The test of a poll's back-fill on the return of sync that does not
//! come from the specification (PL-26 to PL-28, [D77](../../../docs/architecture.md#decision-records)),
//! written by neither Verus role: `kyubi_core::poll::sync_returned` over
//! every pair of sync states, and a model that steps a back-fill watch
//! through random runs of ends, failure waits, votes, returns and return
//! waits and counts the back-fills each kind asked for, against the
//! owner's answer to Q179 written here as code: "the rule and its numbers
//! stand (five retries after at least 30, 60, 120, 240 and 480 seconds,
//! each lengthened by the seed, and a vote asks at once), and the actor
//! also asks again when the account's sync comes back after it was
//! offline, with the same per-account jitter (D11)".
//!
//! Since 2026-12-22 (D381) also against the readings of Q286: sync running
//! again after another error, a rejected token or a shutdown is no return
//! (1); a wait takes at most 30 seconds, with no least wait (2); every poll
//! that is not complete gets one, and it asks only if the back-fill stands
//! failed when it is over (3); a return does not reset the five retries
//! (4); and a wait that is over while sync is not running asks nothing (5).
//! What a wait does once a retry or a vote has asked since it was given,
//! and that back-fill failed too, is not among them: the model takes the
//! watch's answer there. The actor's part (a mock server's failed poll
//! asked for again after sync comes back) is in `polls.rs`.

use std::iter::successors;

use kyubi_core::gate::SyncPhase;
use kyubi_core::poll::{BACKFILL_RETRIES, Backfill, BackfillWatch, ReturnWait, sync_returned};

/// The sync state after `phase` in the test's list. A match with no
/// wildcard, so that a state added to the core fails to build here until
/// the list takes it.
fn next_phase(phase: SyncPhase) -> Option<SyncPhase> {
    match phase {
        SyncPhase::Starting => Some(SyncPhase::Syncing),
        SyncPhase::Syncing => Some(SyncPhase::Offline),
        SyncPhase::Offline => Some(SyncPhase::Error),
        SyncPhase::Error => Some(SyncPhase::TokenRejected),
        SyncPhase::TokenRejected => Some(SyncPhase::Stopped),
        SyncPhase::Stopped => None,
    }
}

fn phases() -> Vec<SyncPhase> {
    successors(Some(SyncPhase::Starting), |p| next_phase(*p)).collect()
}

/// The answer to Q179 as code: whether a change of the sync state from
/// `last` to `now` is sync coming back after it was offline.
fn owner_returned(last: SyncPhase, now: SyncPhase) -> bool {
    match now {
        SyncPhase::Syncing => match last {
            // "when the account's sync comes back after it was offline":
            // `Offline` is "Sync stopped on a network error".
            SyncPhase::Offline => true,
            // Sync had not stopped (a first start, or no change), or it
            // stopped for another reason, which is not "offline"
            // (Q286 (1)).
            SyncPhase::Starting
            | SyncPhase::Syncing
            | SyncPhase::Error
            | SyncPhase::TokenRejected
            | SyncPhase::Stopped => false,
        },
        // Sync has not come back while it is not running.
        SyncPhase::Starting
        | SyncPhase::Offline
        | SyncPhase::Error
        | SyncPhase::TokenRejected
        | SyncPhase::Stopped => false,
    }
}

/// PL-26: every pair of sync states, of which one is a return.
#[test]
fn pl26_a_return_is_sync_running_again_after_it_was_offline() {
    let phases = phases();
    assert_eq!(phases.len(), 6);
    let mut returns = 0_u32;
    for &last in &phases {
        for &now in &phases {
            let expected = owner_returned(last, now);
            assert_eq!(sync_returned(last, now), expected, "{last:?} to {now:?}");
            returns += u32::from(expected);
        }
    }
    assert_eq!(returns, 1);
}

/// PL-26, PL-27: the case the answer was given for. A back-fill fails and
/// sync comes back: the poll is asked for again once the return's wait is
/// over, once. Also after its five retries are spent, where nothing but a
/// vote asked before the answer.
#[test]
fn pl27_a_failed_poll_is_asked_for_again_once_when_sync_comes_back() {
    let mut watch = BackfillWatch::begun();
    let _retry = watch.ended(0, false, 0).expect("a retry's wait");
    assert_eq!(watch.standing(), Backfill::Failed);
    assert!(sync_returned(SyncPhase::Offline, SyncPhase::Syncing));
    let wait = watch.returned(5).expect("a wait for a failed poll");
    assert!(
        watch.back_due(wait.run, SyncPhase::Syncing),
        "the wait asks"
    );
    assert_eq!(watch.standing(), Backfill::Loading);
    assert!(!watch.back_due(wait.run, SyncPhase::Syncing), "and once");

    let mut watch = BackfillWatch::begun();
    for _ in 0..BACKFILL_RETRIES {
        let retry = watch.ended(watch.run(), false, 0).expect("a retry's wait");
        assert!(watch.due(retry.failure));
    }
    assert_eq!(
        watch.ended(watch.run(), false, 0),
        None,
        "five retries spent"
    );
    let wait = watch.returned(9).expect("a wait for a failed poll");
    assert!(
        watch.back_due(wait.run, SyncPhase::Syncing),
        "a return still asks"
    );
    assert!(!watch.back_due(wait.run, SyncPhase::Syncing));

    // A complete poll is never asked for again.
    let mut watch = BackfillWatch::begun();
    assert_eq!(watch.ended(0, true, 0), None);
    if let Some(wait) = watch.returned(3) {
        assert!(!watch.back_due(wait.run, SyncPhase::Syncing));
    }
    assert_eq!(watch.standing(), Backfill::Complete);
}

/// One step of the actor, as the model drives it.
#[derive(Clone, Copy, Debug)]
enum Step {
    /// A back-fill ended, under this number.
    Ended { run: u64, ok: bool },
    /// A retry's wait is over that was given for this failure.
    Due { failure: u32 },
    /// The user toggled an answer of the poll.
    Voted,
    /// Sync came back after it was offline: the actor steps `returned`
    /// and holds the wait it gives.
    Returned { seed: u64 },
    /// The wait of the return `at` in the run is over, with sync in `now`.
    Back { at: usize, now: SyncPhase },
}

/// A return's wait the model holds.
#[derive(Debug)]
struct Held {
    wait: ReturnWait,
    /// Whether the poll stood failed when the wait was given.
    on_failed: bool,
    /// Whether a back-fill was asked for since the wait was given.
    overtaken: bool,
    /// Whether the wait asked for a back-fill.
    asked: bool,
}

/// What the model keeps of a run, apart from the watch.
#[derive(Debug, Default)]
struct Record {
    running: Option<u64>,
    complete: bool,
    failures: u32,
    started: u64,
    by_wait: u32,
    by_vote: u32,
    by_return: u32,
    returns: u32,
    held: Vec<Held>,
}

impl Record {
    fn begun() -> Self {
        Self {
            running: Some(0),
            started: 1,
            ..Self::default()
        }
    }

    fn failed(&self) -> bool {
        self.running.is_none() && !self.complete
    }

    /// Notes that a back-fill was asked for: it runs under the next number.
    fn ask(&mut self) {
        self.running = Some(self.started);
        self.started += 1;
        for held in &mut self.held {
            held.overtaken = true;
        }
    }
}

/// Carries one step out on the watch and the record, and checks what the
/// answer to Q179 gives.
fn carry(watch: &mut BackfillWatch, record: &mut Record, step: Step, seed: u64) {
    let before = watch.standing();
    let run_before = watch.run();
    let ask = match step {
        Step::Ended { run, ok } => {
            let _retry = watch.ended(run, ok, seed);
            if record.running == Some(run) {
                record.running = None;
                if ok {
                    record.complete = true;
                } else {
                    record.failures += 1;
                }
            }
            false
        }
        Step::Due { failure } => {
            let ask = watch.due(failure);
            // The retries of PL-21, as the answer keeps them: a wait asks
            // for the failure it was given for, the first five. A
            // back-fill a return asked for counts as any other (Q286 (4)).
            let expected =
                record.failed() && failure == record.failures && failure <= BACKFILL_RETRIES;
            assert_eq!(ask, expected, "{step:?} on {record:?}");
            if ask {
                record.by_wait += 1;
                record.ask();
            }
            ask
        }
        Step::Voted => {
            let ask = watch.voted();
            // "a vote asks at once", for a poll whose back-fill failed.
            assert_eq!(ask, record.failed(), "{step:?} on {record:?}");
            if ask {
                record.by_vote += 1;
                record.ask();
            }
            ask
        }
        Step::Returned { seed } => {
            assert!(sync_returned(SyncPhase::Offline, SyncPhase::Syncing));
            let wait = watch.returned(seed);
            record.returns += 1;
            // "the actor also asks again when the account's sync comes
            // back": every poll that is not complete gets a wait (Q286
            // (3)), of at most 30 seconds (Q286 (2)).
            assert_eq!(wait.is_some(), !record.complete, "{record:?}");
            if let Some(wait) = wait {
                assert!(wait.secs <= 30, "{} seconds", wait.secs);
                record.held.push(Held {
                    wait,
                    on_failed: record.failed(),
                    overtaken: false,
                    asked: false,
                });
            }
            false
        }
        Step::Back { at, now } => {
            let Some(held) = record.held.get(at) else {
                return;
            };
            let (run, fresh) = (
                held.wait.run,
                held.on_failed && !held.overtaken && !held.asked,
            );
            let used = held.asked;
            let ask = watch.back_due(run, now);
            // The answer's own case: a wait given to a failed poll that is
            // over while sync runs, nothing having asked since, asks.
            if fresh && now == SyncPhase::Syncing {
                assert!(ask, "{step:?} on {record:?}");
            }
            // Only a failed back-fill is asked for again, and only while
            // sync runs (Q286 (3), (5)).
            if !record.failed() || now != SyncPhase::Syncing {
                assert!(!ask, "{step:?} on {record:?}");
            }
            // At most one back-fill a return.
            assert!(!(ask && used), "{step:?} asked twice on {record:?}");
            if ask {
                record.by_return += 1;
                record.ask();
                if let Some(held) = record.held.get_mut(at) {
                    held.asked = true;
                }
            }
            ask
        }
    };
    // PL-20, kept: one back-fill at a time, under the next number, and
    // none for a complete poll.
    if ask {
        assert_eq!(before, Backfill::Failed, "{step:?} asked");
        assert_eq!(watch.standing(), Backfill::Loading);
        assert_eq!(watch.run(), run_before + 1);
    } else {
        assert_eq!(watch.run(), run_before, "{step:?}");
    }
    if before == Backfill::Complete {
        assert_eq!(watch.standing(), Backfill::Complete, "complete is final");
    }
    assert_eq!(watch.run() + 1, record.started, "{step:?}");
    assert_eq!(
        record.started,
        1 + u64::from(record.by_wait + record.by_vote + record.by_return)
    );
    // "five retries", which a return does not reset (Q286 (4)).
    assert!(record.by_wait <= BACKFILL_RETRIES, "{record:?}");
    // One back-fill a return at most.
    assert!(record.by_return <= record.returns, "{record:?}");
}

/// PL-26: the seed places a return's wait anywhere from none to 30 seconds
/// (Q286 (2)).
#[test]
fn pl26_a_return_waits_from_none_to_thirty_seconds() {
    let mut watch = BackfillWatch::begun();
    let _retry = watch.ended(0, false, 0);
    let mut seen: Vec<u32> = (0..10_000)
        .filter_map(|seed| watch.returned(seed))
        .map(|wait| wait.secs)
        .collect();
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen, (0..=30).collect::<Vec<u32>>());
}

/// The model over 4,000 runs of sixty steps from a fixed generator. Ends
/// and failure waits are drawn often enough that runs spend their retries,
/// and returns and their waits often enough that most runs hold several.
#[test]
fn pl28_random_runs_ask_five_times_by_retries_and_once_a_return() {
    let mut state: u64 = 0x2545_f491_4f6c_dd1d;
    let mut draw = move |below: u64| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) % below
    };
    let phases = phases();
    let (mut spent, mut by_return) = (0_u32, 0_u32);
    for _ in 0..4000 {
        let mut watch = BackfillWatch::begun();
        let mut record = Record::begun();
        for _ in 0..60 {
            let step = match draw(16) {
                0..=3 => Step::Ended {
                    run: watch.run(),
                    ok: draw(12) == 0,
                },
                4..=6 => Step::Due {
                    failure: record.failures,
                },
                7 => Step::Due {
                    failure: record.failures + 1,
                },
                8 => Step::Ended {
                    run: watch.run().wrapping_sub(1),
                    ok: false,
                },
                9 => Step::Voted,
                10 | 11 => Step::Returned {
                    seed: draw(u64::MAX),
                },
                _ => {
                    let held = record.held.len().max(1);
                    let held = u64::try_from(held).expect("a short run");
                    let at = usize::try_from(draw(held)).expect("a small index");
                    // Mostly with sync running, sometimes in another state.
                    let now = if draw(4) == 0 {
                        phases[usize::try_from(draw(6)).expect("below six")]
                    } else {
                        SyncPhase::Syncing
                    };
                    Step::Back { at, now }
                }
            };
            carry(&mut watch, &mut record, step, draw(u64::MAX));
        }
        if record.by_wait == BACKFILL_RETRIES {
            spent += 1;
        }
        by_return += record.by_return;
    }
    assert!(spent > 100, "{spent} runs spent every retry");
    assert!(by_return > 1000, "{by_return} back-fills asked by returns");
}
