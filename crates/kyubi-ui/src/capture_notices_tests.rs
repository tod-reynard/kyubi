// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::capture` (section 23 of
//! verification.md, SC-1 to SC-8; D77), kept in the shell that calls it
//! because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! Written by neither Verus role and without reading the specification
//! functions, from the design: "Screen capture" in privacy-and-security.md,
//! D42, bug B60 and the rules in words. The inputs are few, so every one is
//! tried. The model is a list of the sentences a window may show, each with
//! the facts it needs and the facts that forbid it. Tested here, verified in
//! `kyubi-core`.

use std::iter::successors;

use kyubi_core::capture::{
    CaptureCall, CaptureNotices, CaptureRead, WindowNotice, capture_exclusion, capture_notices,
};

/// The read listed after `read`. A new variant does not compile until it has
/// a place in the list.
fn read_after(read: CaptureRead) -> Option<CaptureRead> {
    match read {
        CaptureRead::Value(false) => Some(CaptureRead::Value(true)),
        CaptureRead::Value(true) => Some(CaptureRead::Failed),
        CaptureRead::Failed => Some(CaptureRead::Absent { default: false }),
        CaptureRead::Absent { default: false } => Some(CaptureRead::Absent { default: true }),
        CaptureRead::Absent { default: true } => None,
    }
}

/// The call listed after `call`, as [`read_after`].
fn call_after(call: CaptureCall) -> Option<CaptureCall> {
    match call {
        CaptureCall::Excluded => Some(CaptureCall::Shown),
        CaptureCall::Shown => Some(CaptureCall::Unsupported),
        CaptureCall::Unsupported => Some(CaptureCall::Failed { hide: false }),
        CaptureCall::Failed { hide: false } => Some(CaptureCall::Failed { hide: true }),
        CaptureCall::Failed { hide: true } => None,
    }
}

fn reads() -> Vec<CaptureRead> {
    successors(Some(CaptureRead::Value(false)), |read| read_after(*read)).collect()
}

fn calls() -> Vec<CaptureCall> {
    successors(Some(CaptureCall::Excluded), |call| call_after(*call)).collect()
}

/// Every read with every call, also those the shell never pairs.
fn pairs() -> Vec<(CaptureRead, CaptureCall)> {
    let calls = calls();
    reads()
        .into_iter()
        .flat_map(|read| calls.iter().map(move |call| (read, *call)))
        .collect()
}

const NOT_READ: &str = "The setting could not be read.";
const STAYS_HIDDEN: &str = "The window stays hidden.";
const FIRST_HIDDEN: &str = "The window is hidden; to show it, change the setting.";
const NOT_HIDDEN: &str = "The window could not be hidden.";
const NOT_SHOWN: &str = "The window could not be shown.";

/// What may be true when a window's capture setting has been applied.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fact {
    ReadFailed,
    Hidden,
    HidingFailed,
    ShowingFailed,
    ToldBefore,
}

/// A sentence, the facts it needs, and the facts that forbid it.
type Rule = (&'static str, &'static [Fact], &'static [Fact]);

/// The rules in words, one sentence each.
const RULES: [Rule; 5] = [
    (NOT_READ, &[Fact::ReadFailed], &[]),
    (STAYS_HIDDEN, &[Fact::ReadFailed, Fact::Hidden], &[]),
    (
        FIRST_HIDDEN,
        &[Fact::Hidden],
        &[Fact::ReadFailed, Fact::ToldBefore],
    ),
    (NOT_HIDDEN, &[Fact::HidingFailed], &[]),
    (NOT_SHOWN, &[Fact::ShowingFailed], &[]),
];

/// The sentences the design has the window show, and whether the user has
/// been told of the first hidden window afterwards.
fn model(read: CaptureRead, call: CaptureCall, told: bool) -> (Vec<&'static str>, bool) {
    let facts: Vec<Fact> = [
        (Fact::ReadFailed, read == CaptureRead::Failed),
        (Fact::Hidden, call == CaptureCall::Excluded),
        (
            Fact::HidingFailed,
            call == CaptureCall::Failed { hide: true },
        ),
        (
            Fact::ShowingFailed,
            call == CaptureCall::Failed { hide: false },
        ),
        (Fact::ToldBefore, told),
    ]
    .into_iter()
    .filter_map(|(fact, holds)| holds.then_some(fact))
    .collect();
    let sentences: Vec<&'static str> = RULES
        .into_iter()
        .filter(|(_, needs, forbidden)| {
            needs.iter().all(|fact| facts.contains(fact))
                && !forbidden.iter().any(|fact| facts.contains(fact))
        })
        .map(|(sentence, _, _)| sentence)
        .collect();
    let told = told || sentences.contains(&FIRST_HIDDEN);
    (sentences, told)
}

/// The core's answer in the model's sentences. A new field or notice does
/// not compile until it has a sentence.
fn said(notices: CaptureNotices) -> (Vec<&'static str>, bool) {
    let CaptureNotices {
        read_failed,
        window,
        first_hidden_shown,
    } = notices;
    let window = window.map(|notice| match notice {
        WindowNotice::StaysHidden => STAYS_HIDDEN,
        WindowNotice::FirstHidden => FIRST_HIDDEN,
        WindowNotice::HideFailed => NOT_HIDDEN,
        WindowNotice::ShowFailed => NOT_SHOWN,
    });
    let sentences = read_failed.then_some(NOT_READ).into_iter().chain(window);
    (sentences.collect(), first_hidden_shown)
}

/// Hidden after a failed read, else as the value or the default says.
#[test]
fn every_read_hides_as_the_table_says() {
    let table = [
        (CaptureRead::Value(false), false),
        (CaptureRead::Value(true), true),
        (CaptureRead::Failed, true),
        (CaptureRead::Absent { default: false }, false),
        (CaptureRead::Absent { default: true }, true),
    ];
    assert_eq!(table.map(|(read, _)| read).to_vec(), reads());
    for (read, hidden) in table {
        assert_eq!(capture_exclusion(read), hidden, "{read:?}");
    }
}

/// The core and the model say the same for all fifty inputs.
#[test]
fn every_input_says_what_the_model_says() {
    let mut all = Vec::new();
    for (read, call) in pairs() {
        for told in [false, true] {
            let answer = said(capture_notices(read, call, told));
            assert_eq!(
                answer,
                model(read, call, told),
                "{read:?}, {call:?}, told before: {told}"
            );
            all.push(answer.0);
        }
    }
    assert_eq!(all.len(), 50);
    // Counted by hand from the rules, so that a slip in the model shows.
    let count = |sentence| all.iter().filter(|said| said.contains(&sentence)).count();
    assert_eq!(count(NOT_READ), 10);
    assert_eq!(count(STAYS_HIDDEN), 2);
    assert_eq!(count(FIRST_HIDDEN), 4);
    assert_eq!(count(NOT_HIDDEN), 10);
    assert_eq!(count(NOT_SHOWN), 10);
    // Never tell the user to change a setting that could not be read.
    assert!(
        !all.iter()
            .any(|said| said.contains(&NOT_READ) && said.contains(&FIRST_HIDDEN))
    );
}

/// The three faults of B60, and the notice a failed read held back.
#[test]
fn the_faults_of_b60_by_hand() {
    let failed = CaptureRead::Failed;
    let hide = CaptureRead::Value(true);
    let show = CaptureRead::Value(false);
    let answer = |read, call, told| said(capture_notices(read, call, told));
    // The first window opens and the setting cannot be read; the next reads
    // are good.
    assert_eq!(
        answer(failed, CaptureCall::Excluded, false),
        (vec![NOT_READ, STAYS_HIDDEN], false)
    );
    assert_eq!(
        answer(hide, CaptureCall::Excluded, false),
        (vec![FIRST_HIDDEN], true)
    );
    assert_eq!(answer(hide, CaptureCall::Excluded, true), (vec![], true));
    // Where nothing hides a window, none is said to stay hidden.
    assert_eq!(
        answer(failed, CaptureCall::Unsupported, false),
        (vec![NOT_READ], false)
    );
    // The call that failed was to show the window.
    assert_eq!(
        answer(show, CaptureCall::Failed { hide: false }, false),
        (vec![NOT_SHOWN], false)
    );
}

/// In every run of three calls that hands the flag on, the first-hidden
/// notice shows once, at the first window hidden after a good read, whatever
/// came before; and never when it was shown before the run.
#[test]
fn a_run_tells_of_the_first_hidden_window_once() {
    let pairs = pairs();
    assert_eq!(pairs.len(), 25);
    for first in &pairs {
        for second in &pairs {
            for third in &pairs {
                let run = [*first, *second, *third];
                let due = run.iter().position(|(read, call)| {
                    *read != CaptureRead::Failed && *call == CaptureCall::Excluded
                });
                for told_before in [false, true] {
                    let mut told = told_before;
                    let mut shown_at = Vec::new();
                    for (at, (read, call)) in run.into_iter().enumerate() {
                        let notices = capture_notices(read, call, told);
                        if notices.window == Some(WindowNotice::FirstHidden) {
                            shown_at.push(at);
                        }
                        told = notices.first_hidden_shown;
                    }
                    let expected: Vec<usize> = due.into_iter().filter(|_| !told_before).collect();
                    assert_eq!(shown_at, expected, "{run:?}, told before: {told_before}");
                    assert_eq!(
                        told,
                        told_before || due.is_some(),
                        "{run:?}, told before: {told_before}"
                    );
                }
            }
        }
    }
}
