// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the poll back-fill watch in `kyubi_core::poll` from the shell
//! ([verification.md](../../../docs/verification.md#property-tests-in-the-shell)):
//! every short run of its steps, and long runs drawn from a fixed
//! generator, against a record of the run kept here apart from the watch;
//! the waits against the table of the section; and the runs the stepping
//! rule was written for. PL-20 to PL-25.

use kyubi_core::poll::{
    BACKFILL_FIRST_WAIT_SECS, BACKFILL_RETRIES, Backfill, BackfillWatch, RetryWait,
};

/// One step of the actor, as the test drives it.
#[derive(Clone, Copy, Debug)]
enum Step {
    /// A back-fill ended, under this number.
    Ended { run: u64, ok: bool },
    /// A wait is over that was given for this failure.
    Due { failure: u32 },
    /// The user toggled an answer of the poll.
    Voted,
}

/// What the test keeps of a run, apart from the watch: the back-fill that
/// is running if one is, whether the poll is complete, the failures taken,
/// the back-fills started, and how each was asked for.
#[derive(Debug)]
struct Record {
    running: Option<u64>,
    complete: bool,
    failures: u32,
    started: u64,
    by_wait: u32,
    by_vote: u32,
}

impl Record {
    fn begun() -> Self {
        Self {
            running: Some(0),
            complete: false,
            failures: 0,
            started: 1,
            by_wait: 0,
            by_vote: 0,
        }
    }

    fn standing(&self) -> Backfill {
        if self.running.is_some() {
            Backfill::Loading
        } else if self.complete {
            Backfill::Complete
        } else {
            Backfill::Failed
        }
    }

    /// The rule, written from the section's sentences. Says whether the
    /// step asked for a back-fill, and whether it is to give a wait.
    fn step(&mut self, step: Step) -> (bool, bool) {
        match step {
            Step::Ended { run, ok } => {
                if self.running != Some(run) {
                    return (false, false);
                }
                self.running = None;
                if ok {
                    self.complete = true;
                    return (false, false);
                }
                if self.failures <= BACKFILL_RETRIES {
                    self.failures += 1;
                }
                (false, self.failures <= BACKFILL_RETRIES)
            }
            Step::Due { failure } => {
                let failed = self.running.is_none() && !self.complete;
                let ask = failed && failure == self.failures && failure <= BACKFILL_RETRIES;
                if ask {
                    self.running = Some(self.started);
                    self.started += 1;
                    self.by_wait += 1;
                }
                (ask, false)
            }
            Step::Voted => {
                let ask = self.running.is_none() && !self.complete;
                if ask {
                    self.running = Some(self.started);
                    self.started += 1;
                    self.by_vote += 1;
                }
                (ask, false)
            }
        }
    }
}

/// The least wait after failure number `failure`: 30 seconds doubled for
/// each failure before it.
fn least_wait(failure: u32) -> u32 {
    BACKFILL_FIRST_WAIT_SECS << (failure - 1)
}

/// Carries one step out on the watch and on the record, and checks that
/// they agree and that the step keeps the section's properties.
fn carry(watch: &mut BackfillWatch, record: &mut Record, step: Step, seed: u64) {
    let before = watch.standing();
    let run_before = watch.run();
    let (asked, waits) = record.step(step);
    let (ask, wait) = match step {
        Step::Ended { run, ok } => (false, watch.ended(run, ok, seed)),
        Step::Due { failure } => (watch.due(failure), None),
        Step::Voted => (watch.voted(), None),
    };
    assert_eq!(ask, asked, "{step:?} on {record:?}");
    assert_eq!(wait.is_some(), waits, "{step:?} on {record:?}");
    assert_eq!(watch.standing(), record.standing(), "{step:?}");
    assert_eq!(watch.run() + 1, record.started, "{step:?}");
    // PL-20: one back-fill at a time, and none for a complete poll.
    if ask {
        assert_eq!(before, Backfill::Failed, "{step:?} asked");
        assert_eq!(watch.standing(), Backfill::Loading);
        assert_eq!(watch.run(), run_before + 1);
    } else {
        assert_eq!(watch.run(), run_before);
    }
    if before == Backfill::Complete {
        assert_eq!(watch.standing(), Backfill::Complete, "complete is final");
    }
    // PL-21: a wait names the failure it follows and lies within its bounds.
    if let Some(RetryWait { secs, failure }) = wait {
        assert_eq!(failure, record.failures);
        assert!((1..=BACKFILL_RETRIES).contains(&failure));
        let least = least_wait(failure);
        assert!(
            least <= secs && secs <= 2 * least,
            "{secs} s after failure {failure}"
        );
        assert_eq!(u64::from(secs - least), seed % u64::from(least + 1));
    }
    // PL-24: at most five back-fills by a wait, whatever came before, and
    // every back-fill after the first by a wait or a vote.
    assert!(record.by_wait <= BACKFILL_RETRIES, "{record:?}");
    assert_eq!(
        record.started,
        1 + u64::from(record.by_wait) + u64::from(record.by_vote)
    );
    assert!(record.failures <= BACKFILL_RETRIES + 1);
}

/// The steps worth trying on a watch: an end under the running number,
/// the one before and the one after, as a success and as a failure; a
/// wait for the failure count, one below and one above; and a vote.
fn steps(watch: &BackfillWatch, failures: u32) -> Vec<Step> {
    let run = watch.run();
    let mut all = Vec::new();
    for run in [run.wrapping_sub(1), run, run + 1] {
        for ok in [false, true] {
            all.push(Step::Ended { run, ok });
        }
    }
    for failure in [failures.wrapping_sub(1), failures, failures + 1] {
        all.push(Step::Due { failure });
    }
    all.push(Step::Voted);
    all
}

/// PL-20 to PL-24: every run of up to six steps, each from the ten above.
#[test]
fn every_short_run_agrees_with_its_record() {
    fn go(prefix: &mut Vec<Step>, depth: usize) {
        let mut watch = BackfillWatch::begun();
        let mut record = Record::begun();
        for (at, step) in prefix.iter().enumerate() {
            let seed = 7 + 31 * u64::try_from(at).expect("a short run");
            carry(&mut watch, &mut record, *step, seed);
        }
        if depth == 0 {
            return;
        }
        for step in steps(&watch, record.failures) {
            prefix.push(step);
            go(prefix, depth - 1);
            prefix.pop();
        }
    }
    assert_eq!(BackfillWatch::begun().standing(), Backfill::Loading);
    assert_eq!(BackfillWatch::begun().run(), 0);
    go(&mut Vec::new(), 6);
}

/// PL-24: long runs. Sixty steps each, drawn by a fixed generator from the
/// same ten, with the steps that are taken drawn more often, so that runs
/// reach the last retry and go on past it.
#[test]
fn long_runs_ask_by_themselves_at_most_five_times() {
    let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut draw = move |below: u64| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) % below
    };
    let mut reached_the_last = 0_u32;
    for _ in 0..4000 {
        let mut watch = BackfillWatch::begun();
        let mut record = Record::begun();
        for _ in 0..60 {
            let all = steps(&watch, record.failures);
            let step = match draw(10) {
                // The running back-fill fails; the current wait is over.
                0..=3 => Step::Ended {
                    run: watch.run(),
                    ok: false,
                },
                4..=6 => Step::Due {
                    failure: record.failures,
                },
                _ => all[usize::try_from(draw(10)).expect("below ten")],
            };
            carry(&mut watch, &mut record, step, draw(u64::MAX));
        }
        if record.by_wait == BACKFILL_RETRIES {
            reached_the_last += 1;
        }
    }
    assert!(
        reached_the_last > 100,
        "{reached_the_last} runs used every retry"
    );
}

/// PL-21, PL-22: a poll whose back-fill keeps failing is asked for again
/// after each of five waits, each at least twice as long as the one before
/// at its least, and then no more by itself; a vote still asks.
#[test]
fn five_retries_and_then_only_a_vote() {
    let mut watch = BackfillWatch::begun();
    let mut leasts = Vec::new();
    for failure in 1..=BACKFILL_RETRIES {
        let wait = watch
            .ended(watch.run(), false, 0)
            .expect("a wait after a failure a retry follows");
        assert_eq!(wait.failure, failure);
        leasts.push(wait.secs);
        assert_eq!(watch.standing(), Backfill::Failed);
        assert!(watch.due(wait.failure), "the wait asks");
        assert!(!watch.due(wait.failure), "and not twice");
        assert_eq!(watch.standing(), Backfill::Loading);
    }
    assert_eq!(leasts, [30, 60, 120, 240, 480]);
    assert_eq!(
        watch.ended(watch.run(), false, 0),
        None,
        "the sixth failure waits for nothing"
    );
    for failure in 0..=BACKFILL_RETRIES + 2 {
        assert!(!watch.due(failure), "no wait asks any more");
    }
    assert!(watch.voted(), "a vote asks");
    assert_eq!(watch.ended(watch.run(), false, 0), None);
    assert!(watch.voted(), "and again after the next failure");
    assert_eq!(watch.ended(watch.run(), true, 0), None);
    assert_eq!(watch.standing(), Backfill::Complete);
    assert!(!watch.voted() && !watch.due(BACKFILL_RETRIES));
}

/// PL-21: the seed picks the second. Every second from the least wait to
/// twice it is some seed's, and a seed gives the same second each time.
#[test]
fn the_seed_picks_the_wait_within_its_bounds() {
    let mut seen = [false; 31];
    for seed in 0..200_u64 {
        let mut watch = BackfillWatch::begun();
        let wait = watch.ended(0, false, seed).expect("a wait");
        assert!((30..=60).contains(&wait.secs));
        seen[usize::try_from(wait.secs - 30).expect("small")] = true;
        let mut again = BackfillWatch::begun();
        assert_eq!(again.ended(0, false, seed), Some(wait));
    }
    assert!(
        seen.iter().all(|&second| second),
        "every second from 30 to 60"
    );
    let mut watch = BackfillWatch::begun();
    let wait = watch.ended(0, false, u64::MAX).expect("a wait");
    assert!((30..=60).contains(&wait.secs));
}

/// PL-22, PL-23: the runs the stepping rule was written for.
#[test]
fn an_overtaken_wait_asks_nothing() {
    // A failure, its wait armed; a vote starts the next back-fill, which
    // fails too; then the first wait is over.
    let mut watch = BackfillWatch::begun();
    let first = watch.ended(0, false, 3).expect("a wait");
    assert!(watch.voted());
    assert!(!watch.due(first.failure), "one back-fill at a time");
    let second = watch.ended(watch.run(), false, 4).expect("a wait");
    assert_eq!((first.failure, second.failure), (1, 2));
    assert!(!watch.due(first.failure), "the first wait was overtaken");
    assert!(watch.due(second.failure), "the second asks");

    // A failure; a vote starts the next back-fill, which completes; then
    // the wait is over.
    let mut watch = BackfillWatch::begun();
    let wait = watch.ended(0, false, 3).expect("a wait");
    assert!(watch.voted());
    assert_eq!(watch.ended(watch.run(), true, 0), None);
    assert!(!watch.due(wait.failure), "a complete poll asks for nothing");
    assert!(!watch.voted());

    // An end under another back-fill's number, and the same end twice.
    let mut watch = BackfillWatch::begun();
    assert_eq!(watch.ended(1, false, 0), None, "no such back-fill");
    assert_eq!(watch.standing(), Backfill::Loading);
    let wait = watch.ended(0, false, 0).expect("a wait");
    assert_eq!(watch.ended(0, false, 0), None, "the same end again");
    assert_eq!(watch.ended(0, true, 0), None);
    assert_eq!(watch.standing(), Backfill::Failed);
    assert!(watch.due(wait.failure));
    assert_eq!(watch.ended(0, true, 0), None, "the earlier back-fill's end");
    assert_eq!(watch.standing(), Backfill::Loading);
    assert_eq!(watch.ended(1, true, 0), None);
    assert_eq!(watch.standing(), Backfill::Complete);

    // A vote on a poll that is loading asks for nothing.
    let mut watch = BackfillWatch::begun();
    assert!(!watch.voted());
    assert_eq!(watch.run(), 0);
}
