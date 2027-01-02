// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi_core::storage`'s account removal (component 20 of
//! verification.md, ST-13 to ST-17), kept here because the verified core
//! holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell))
//! and this crate is to carry the steps out. The expected orders are
//! written from the numbered list of accounts-and-crypto.md's "Removing an
//! account", apart from the specification. The effects of the steps are
//! tested in `removal_effects.rs`.

use kyubi_core::key_backup::stays_here;
use kyubi_core::key_pool::AcctId;
use kyubi_core::storage::{
    RemovalFacts, RemovalKind, RemovalNext, RemovalRefusal, RemovalStep, Removals,
};
use kyubi_matrix::account::removal::recovery_keeps_messages;
use matrix_sdk::encryption::recovery::RecoveryState;

const A: u128 = 0x1111_2222_3333_4444_5555_6666_7777_8888;
const B: u128 = 0x9999_aaaa_bbbb_cccc_dddd_eeee_ffff_0000;

/// A removal whose key-loss check found nothing at stake.
fn facts(kind: RemovalKind, keep_settings: bool) -> RemovalFacts {
    RemovalFacts {
        kind,
        last_device: Some(false),
        recovery_set_up: Some(false),
        only_here: false,
        key_loss_confirmed: false,
        keep_settings,
    }
}

/// The design's list, by its numbers: 2 the sign-out, 3 the panels, 4 the
/// actor, 5 the secrets, the data and the cache, 6 the settings unless
/// kept, 8 the registry entry. "Forget locally" is the same without 2.
fn expected(kind: RemovalKind, keep_settings: bool) -> Vec<RemovalStep> {
    let mut steps = Vec::new();
    if kind == RemovalKind::Remove {
        steps.push(RemovalStep::SignOut);
    }
    steps.extend([
        RemovalStep::ClosePanels,
        RemovalStep::StopActor,
        RemovalStep::DeleteSecrets,
        RemovalStep::DeleteData,
        RemovalStep::DeleteCache,
    ]);
    if !keep_settings {
        steps.push(RemovalStep::DeleteSettings);
    }
    steps.push(RemovalStep::DeleteEntry);
    steps
}

/// Runs a removal of `acct` to its end with every step succeeding, and
/// returns the steps in the order they were handed out.
fn run(removals: &mut Removals, acct: AcctId, facts: RemovalFacts) -> Vec<RemovalStep> {
    let mut ticket = removals
        .begin(acct, facts)
        .expect("a removal with nothing at stake begins");
    let mut steps = Vec::new();
    loop {
        assert_eq!(ticket.acct(), acct, "every step is for the run's account");
        assert_eq!(removals.running(), Some(acct));
        steps.push(ticket.step());
        match removals.done(ticket, true) {
            RemovalNext::Do(next) => ticket = next,
            end => {
                assert!(
                    matches!(end, RemovalNext::Finished),
                    "a step that succeeded was answered {end:?}"
                );
                break;
            }
        }
        assert!(steps.len() <= 8, "no plan is longer than eight steps");
    }
    assert_eq!(
        removals.running(),
        None,
        "a finished run leaves none running"
    );
    steps
}

/// ST-14, ST-17: each of the four removals hands out the design's steps in
/// the design's order, each once, with the registry entry last and the
/// settings exactly when they are not kept.
#[test]
fn st14_the_steps_come_in_the_designs_order() {
    for kind in [RemovalKind::Remove, RemovalKind::ForgetLocally] {
        for keep_settings in [false, true] {
            let mut removals = Removals::idle();
            let steps = run(&mut removals, AcctId::new(A), facts(kind, keep_settings));
            assert_eq!(
                steps,
                expected(kind, keep_settings),
                "{kind:?} keep={keep_settings}"
            );
            assert_eq!(steps.last(), Some(&RemovalStep::DeleteEntry));
            assert_eq!(
                steps.contains(&RemovalStep::SignOut),
                kind == RemovalKind::Remove
            );
            assert_eq!(steps.contains(&RemovalStep::DeleteSettings), !keep_settings);
            let stop = steps
                .iter()
                .position(|step| *step == RemovalStep::StopActor)
                .expect("the actor is stopped");
            for (at, step) in steps.iter().enumerate() {
                let deletes = matches!(
                    step,
                    RemovalStep::DeleteSecrets
                        | RemovalStep::DeleteData
                        | RemovalStep::DeleteCache
                        | RemovalStep::DeleteSettings
                        | RemovalStep::DeleteEntry
                );
                assert!(
                    !deletes || at > stop,
                    "{step:?} comes after the actor stopped"
                );
            }
            let secrets = steps
                .iter()
                .position(|step| *step == RemovalStep::DeleteSecrets);
            let data = steps
                .iter()
                .position(|step| *step == RemovalStep::DeleteData);
            assert!(secrets < data, "the secrets go before the stores they open");
        }
    }
}

/// ST-13: while a removal runs, another does not begin, for the same
/// account or for another, and the run is as it was; once it ended, the
/// next one begins.
#[test]
fn st13_one_removal_runs_at_a_time() {
    let mut removals = Removals::idle();
    assert_eq!(removals.running(), None);
    let ticket = removals
        .begin(AcctId::new(A), facts(RemovalKind::ForgetLocally, false))
        .expect("the first removal begins");
    for other in [A, B] {
        for kind in [RemovalKind::Remove, RemovalKind::ForgetLocally] {
            let refused = removals.begin(AcctId::new(other), facts(kind, true));
            assert!(
                matches!(refused, Err(RemovalRefusal::Busy)),
                "a second removal is refused while one runs"
            );
            assert_eq!(removals.running(), Some(AcctId::new(A)));
        }
    }
    // The refusals did not disturb the run: its ticket is still current.
    let mut next = removals.done(ticket, true);
    let mut steps = 1;
    while let RemovalNext::Do(ticket) = next {
        assert_eq!(ticket.acct(), AcctId::new(A));
        next = removals.done(ticket, true);
        steps += 1;
    }
    assert!(matches!(next, RemovalNext::Finished));
    assert_eq!(steps, expected(RemovalKind::ForgetLocally, false).len());
    let again = run(
        &mut removals,
        AcctId::new(B),
        facts(RemovalKind::Remove, true),
    );
    assert_eq!(again, expected(RemovalKind::Remove, true));
}

/// ST-13: a ticket of another `Removals`, for another account or for
/// another step than the run's current one, changes nothing.
#[test]
fn st13_a_ticket_that_is_not_the_runs_changes_nothing() {
    let mut removals = Removals::idle();
    let mut elsewhere = Removals::idle();
    let ticket = removals
        .begin(AcctId::new(A), facts(RemovalKind::Remove, false))
        .expect("the removal begins");
    // Another account's ticket for the same step.
    let foreign = elsewhere
        .begin(AcctId::new(B), facts(RemovalKind::Remove, false))
        .expect("the other removal begins");
    assert!(matches!(
        removals.done(foreign, true),
        RemovalNext::NotRunning
    ));
    assert_eq!(removals.running(), Some(AcctId::new(A)));
    // The same account's ticket for a later step.
    let mut later = Removals::idle();
    let first = later
        .begin(AcctId::new(A), facts(RemovalKind::Remove, false))
        .expect("the third removal begins");
    let RemovalNext::Do(second) = later.done(first, true) else {
        panic!("the plan has a second step");
    };
    assert_eq!(second.step(), RemovalStep::ClosePanels);
    assert!(matches!(
        removals.done(second, true),
        RemovalNext::NotRunning
    ));
    // The run's own ticket still moves it.
    let RemovalNext::Do(next) = removals.done(ticket, true) else {
        panic!("the run goes on");
    };
    assert_eq!(next.step(), RemovalStep::ClosePanels);
    // With none running, every ticket is answered the same way.
    let mut idle = Removals::idle();
    assert!(matches!(idle.done(next, true), RemovalNext::NotRunning));
    assert_eq!(idle.running(), None);
}

/// ST-15: a step that fails ends the run at that step, and no further step
/// is handed out; in particular a sign-out that fails deletes nothing.
#[test]
fn st15_a_failed_step_ends_the_run() {
    for kind in [RemovalKind::Remove, RemovalKind::ForgetLocally] {
        for keep_settings in [false, true] {
            let plan = expected(kind, keep_settings);
            for fail_at in 0..plan.len() {
                let mut removals = Removals::idle();
                let mut ticket = removals
                    .begin(AcctId::new(A), facts(kind, keep_settings))
                    .expect("the removal begins");
                let mut done = Vec::new();
                let end = loop {
                    let ok = done.len() != fail_at;
                    done.push(ticket.step());
                    match removals.done(ticket, ok) {
                        RemovalNext::Do(next) => ticket = next,
                        other => break other,
                    }
                };
                assert_eq!(done, plan[..=fail_at], "{kind:?} failing at {fail_at}");
                match end {
                    RemovalNext::Failed(step) => assert_eq!(step, plan[fail_at]),
                    other => panic!("a failed step was answered {other:?}"),
                }
                assert_eq!(removals.running(), None, "the run ended");
            }
        }
    }
    let mut removals = Removals::idle();
    let ticket = removals
        .begin(AcctId::new(A), facts(RemovalKind::Remove, false))
        .expect("the removal begins");
    assert_eq!(ticket.step(), RemovalStep::SignOut);
    assert!(matches!(
        removals.done(ticket, false),
        RemovalNext::Failed(RemovalStep::SignOut)
    ));
}

/// ST-16: "Remove account" begins unasked only when it was read that this
/// is not the last device or that recovery is set up, and never where keys
/// are known to be on this device alone (D1421), whatever other devices there
/// are; what was not read counts as the worse case; the user's word lets it begin; and "Forget
/// locally" is never held back.
#[test]
fn st16_keys_are_not_lost_unasked() {
    let reads = [None, Some(false), Some(true)];
    for kind in [RemovalKind::Remove, RemovalKind::ForgetLocally] {
        for last_device in reads {
            for recovery_set_up in reads {
                for (only_here, key_loss_confirmed) in
                    [(false, false), (false, true), (true, false), (true, true)]
                {
                    let facts = RemovalFacts {
                        kind,
                        last_device,
                        recovery_set_up,
                        only_here,
                        key_loss_confirmed,
                        keep_settings: false,
                    };
                    let safe = last_device == Some(false) || recovery_set_up == Some(true);
                    let begins = kind == RemovalKind::ForgetLocally
                        || key_loss_confirmed
                        || (safe && !only_here);
                    let mut removals = Removals::idle();
                    match removals.begin(AcctId::new(A), facts) {
                        Ok(ticket) => {
                            assert!(begins, "{facts:?} began");
                            assert_eq!(ticket.acct(), AcctId::new(A));
                            assert_eq!(removals.running(), Some(AcctId::new(A)));
                        }
                        Err(refusal) => {
                            assert!(!begins, "{facts:?} was refused");
                            assert_eq!(refusal, RemovalRefusal::KeyLossUnconfirmed);
                            assert_eq!(removals.running(), None);
                        }
                    }
                }
            }
        }
    }
}

/// Bug B264: recovery that is set up while key backup is switched off
/// brings back no messages, so it does not count, and what was not read
/// stays not read.
#[test]
fn recovery_counts_only_with_a_running_key_backup() {
    for backing_up in [false, true] {
        for (state, wanted) in [
            (RecoveryState::Enabled, Some(backing_up)),
            (RecoveryState::Incomplete, Some(false)),
            (RecoveryState::Disabled, Some(false)),
            (RecoveryState::Unknown, (!backing_up).then_some(false)),
        ] {
            let keeps = recovery_keeps_messages(state, backing_up);
            assert_eq!(keeps, wanted);
        }
    }
}

/// A key that may be missing from the backup is brought back by nothing
/// (D1421). Only a device that makes no backup, or has every key in it, has
/// none.
#[test]
fn what_was_not_read_of_the_keys_counts_as_keys_on_this_device_only() {
    let reads = [None, Some(false), Some(true)];
    for backing_up in reads {
        for some_here in reads {
            let none = backing_up == Some(false) || some_here == Some(false);
            assert_eq!(stays_here(backing_up, some_here), !none);
        }
    }
}
