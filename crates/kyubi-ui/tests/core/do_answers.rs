// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The test of `kyubi_core::action_answer` (what a `do` answers, AG-9 to
//! AG-12) that does not come from the specification
//! ([D77](../../../../docs/architecture.md#decision-records)), written by
//! neither Verus role.
//!
//! The expected values are worked out from the two `do` rows of
//! testing-and-automation.md and kyubi-ctl.md: the reply is "`Refused` or
//! `Failed` with the status line's text when this action itself was refused
//! or did not succeed", and "never an earlier action's text, a success or a
//! later answer".
//!
//! It is only partly independent. Neither row says what a refusal answers
//! when the action also moved the edit revision, so the last test's
//! expected values for a revision that moved come from the line of the
//! endpoint that decided it before the core did (`kyubi-automation`, "the
//! status line's answer, if the revision is the one read before"). That
//! test pins the reading Q331 leaves open rather than checking it.
//!
//! The file reads only `kyubi_core` and the standard library, so that it
//! also runs in a scratch crate on `kyubi-core` alone.

use std::iter::successors;

use kyubi_core::action_answer::{DoAnswer, StatusMark, TextKind, after_edits, do_answer};

/// The kind after `kind` in the test's list. A match with no wildcard, so
/// that a kind added to the core fails to build here until the list takes
/// it.
fn next_kind(kind: TextKind) -> Option<TextKind> {
    match kind {
        TextKind::Said => Some(TextKind::Refused),
        TextKind::Refused => Some(TextKind::Failed),
        TextKind::Failed => None,
    }
}

/// The answer after `answer`, the same way.
fn next_answer(answer: DoAnswer) -> Option<DoAnswer> {
    match answer {
        DoAnswer::Dispatched => Some(DoAnswer::Refused),
        DoAnswer::Refused => Some(DoAnswer::Failed),
        DoAnswer::Failed => None,
    }
}

fn kinds() -> Vec<TextKind> {
    successors(Some(TextKind::Said), |k| next_kind(*k)).collect()
}

fn answers() -> Vec<DoAnswer> {
    successors(Some(DoAnswer::Dispatched), |a| next_answer(*a)).collect()
}

/// What the rows say a `do` answers when its own action left a text of this
/// kind: an error for a refusal and for an action that did not succeed,
/// none for a text that only says something, a success among them.
fn answer_in_the_rows(kind: TextKind) -> DoAnswer {
    match kind {
        TextKind::Said => DoAnswer::Dispatched,
        TextKind::Refused => DoAnswer::Refused,
        TextKind::Failed => DoAnswer::Failed,
    }
}

#[test]
fn an_empty_line_answers_dispatched() {
    assert_eq!(do_answer(None), DoAnswer::Dispatched);
}

#[test]
fn the_actions_own_text_answers_as_the_rows_say() {
    for kind in kinds() {
        assert_eq!(
            do_answer(Some(StatusMark::new(kind))),
            answer_in_the_rows(kind),
            "a new text of kind {kind:?}"
        );
    }
}

/// "Never an earlier action's text": a text that was on the line before the
/// `do` answers nothing, however many `do`s have passed since it was left.
#[test]
fn an_earlier_actions_text_never_answers() {
    for kind in kinds() {
        let once = StatusMark::new(kind).before_do();
        let twice = once.before_do();
        for (mark, passed) in [(once, "one"), (twice, "two")] {
            assert_eq!(
                do_answer(Some(mark)),
                DoAnswer::Dispatched,
                "a text of kind {kind:?} after {passed} later `do`"
            );
        }
        assert_eq!(once, twice, "a mark passed twice, of kind {kind:?}");
    }
}

/// A text left after an earlier one had passed is this action's own again.
#[test]
fn a_text_left_after_a_passed_one_answers_for_itself() {
    for earlier in kinds() {
        for kind in kinds() {
            let mut line = Some(StatusMark::new(earlier));
            line = line.map(StatusMark::before_do);
            assert_eq!(do_answer(line), DoAnswer::Dispatched);
            line = Some(StatusMark::new(kind));
            assert_eq!(
                do_answer(line),
                answer_in_the_rows(kind),
                "{kind:?} after {earlier:?}"
            );
        }
    }
}

/// Every answer under an edit revision that stood, rose and fell, at the
/// ends of its range and between. An answer stands while the revision does;
/// one that moved either way leaves `Dispatched` (the module's documentation
/// says where that comes from).
#[test]
fn an_answer_stands_only_while_the_edit_revision_does() {
    let revisions = [0, 1, 2, 41, u64::MAX - 1, u64::MAX];
    for answer in answers() {
        for before in revisions {
            for now in revisions {
                let expected = if now == before {
                    answer
                } else {
                    DoAnswer::Dispatched
                };
                assert_eq!(
                    after_edits(answer, before, now),
                    expected,
                    "{answer:?} with the revision {before} before and {now} after"
                );
            }
        }
    }
}
