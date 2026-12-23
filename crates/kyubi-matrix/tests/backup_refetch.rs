// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! When a row's key is fetched again from the account's backup (KS-42),
//! apart from the proof ([D77](../../../docs/architecture.md#decision-records)):
//! written by neither Verus role from the sentences of verification.md §3,
//! not from the specification functions. The reference holds no record of a
//! session: it looks back over everything that happened to it. "A row
//! fetches at most once in a run, at most one fetch of a session is out at a
//! time", none goes out once the backup returned a key, and after one that
//! found nothing, sent nothing or failed "the session is fetched again
//! exactly at the first sight of another of its rows".

use kyubi_core::key_pool::{
    BackupDownload, DownloadPlan, FetchCause, FetchOutcome, OwnDecryption, SeenRows, SessionFetch,
    UtdReason, download_plan,
};

const CAUSES: [FetchCause; 2] = [FetchCause::OwnRow, FetchCause::PooledAttempt];

/// Every reason, by a match with no wildcard, so that one added to the core
/// fails to build here until it is taken in.
fn next_reason(reason: UtdReason) -> Option<UtdReason> {
    match reason {
        UtdReason::MissingSession => Some(UtdReason::UnknownIndex),
        UtdReason::UnknownIndex => Some(UtdReason::SenderNotTrusted),
        UtdReason::SenderNotTrusted => Some(UtdReason::Other),
        UtdReason::Other => None,
    }
}

fn reasons() -> Vec<UtdReason> {
    std::iter::successors(Some(UtdReason::MissingSession), |reason| {
        next_reason(*reason)
    })
    .collect()
}

fn next_outcome(outcome: FetchOutcome) -> Option<FetchOutcome> {
    match outcome {
        FetchOutcome::KeyReturned => Some(FetchOutcome::NotInBackup),
        FetchOutcome::NotInBackup => Some(FetchOutcome::NoBackup),
        FetchOutcome::NoBackup => Some(FetchOutcome::Failed),
        FetchOutcome::Failed => None,
    }
}

fn outcomes() -> Vec<FetchOutcome> {
    std::iter::successors(Some(FetchOutcome::KeyReturned), |outcome| {
        next_outcome(*outcome)
    })
    .collect()
}

/// What happens to one session of an account.
#[derive(Clone, Copy)]
enum Step {
    /// One of the session's rows is reported, undecryptable for a reason.
    Sight(usize, UtdReason),
    /// A fetch ends. One may be told that none stands for.
    Ends(FetchOutcome),
}

/// What happened, with whether a sight sent a fetch out.
type Past = Vec<(Step, bool)>;

/// Whether the last fetch sent out has not ended.
fn is_out(past: &Past) -> bool {
    past.iter()
        .rev()
        .find_map(|(step, sent)| match step {
            Step::Ends(_) => Some(false),
            Step::Sight(..) => sent.then_some(true),
        })
        .unwrap_or(false)
}

/// Whether a fetch that was out ended with the backup's key.
fn key_came(past: &Past) -> bool {
    (0..past.len()).any(|at| {
        let (step, _) = past[at];
        matches!(step, Step::Ends(FetchOutcome::KeyReturned)) && is_out(&past[..at].to_vec())
    })
}

fn sends(past: &Past, row: usize, reason: UtdReason, plan: DownloadPlan) -> bool {
    let sighted = past
        .iter()
        .any(|(step, _)| matches!(step, Step::Sight(of, _) if *of == row));
    let wants_a_key = reason == UtdReason::MissingSession || reason == UtdReason::UnknownIndex;
    plan == download_plan(BackupDownload::OnceAndPerMessage)
        && wants_a_key
        && !sighted
        && !is_out(past)
        && !key_came(past)
}

/// Every run of up to four steps over a session with three rows, through the
/// core's own first sights, under both values of the setting.
#[test]
fn a_session_is_fetched_again_only_for_another_of_its_rows() {
    let rows = ["$one", "$two", "$three"];
    let mut steps: Vec<Step> = (0..rows.len())
        .flat_map(|row| {
            reasons()
                .into_iter()
                .map(move |reason| Step::Sight(row, reason))
        })
        .collect();
    steps.extend(outcomes().into_iter().map(Step::Ends));
    let count = steps.len();
    assert_eq!(count, 16);
    for setting in [BackupDownload::Once, BackupDownload::OnceAndPerMessage] {
        let plan = download_plan(setting);
        for run in 0..count.pow(4) {
            let mut seen = SeenRows::empty();
            let mut record = SessionFetch::unasked();
            let mut past = Past::new();
            for place in 0..4 {
                let step = steps[run / count.pow(place) % count];
                let sent = match step {
                    Step::Sight(row, reason) => {
                        let first = seen.sight(rows[row], OwnDecryption::Failed(reason));
                        let answer = record.row_seen(plan, FetchCause::OwnRow, reason, first);
                        assert_eq!(answer.fetch, sends(&past, row, reason, plan));
                        record = answer.record;
                        answer.fetch
                    }
                    Step::Ends(outcome) => {
                        record = record.answered(outcome);
                        false
                    }
                };
                past.push((step, sent));
                assert_eq!(record == SessionFetch::InFlight, is_out(&past));
                assert_eq!(record == SessionFetch::KeyReturned, key_came(&past));
            }
        }
    }
}

/// "No pooled attempt fetches or changes a record", and a sight that is not
/// a row's first, or of a row that lacks no key, sends nothing, whatever the
/// session's record and the plan.
#[test]
fn only_a_first_sight_of_an_own_row_fetches() {
    let mut records = vec![SessionFetch::unasked()];
    let first = SessionFetch::unasked().row_seen(
        download_plan(BackupDownload::OnceAndPerMessage),
        FetchCause::OwnRow,
        UtdReason::MissingSession,
        true,
    );
    assert!(first.fetch);
    records.push(first.record);
    records.extend(outcomes().into_iter().map(|end| first.record.answered(end)));
    for record in records {
        for one_shot in [false, true] {
            for own_row_fetch in [false, true] {
                let plan = DownloadPlan {
                    one_shot,
                    own_row_fetch,
                };
                for cause in CAUSES {
                    for reason in reasons() {
                        for sight in [false, true] {
                            let answer = record.row_seen(plan, cause, reason, sight);
                            let wants_a_key = [UtdReason::MissingSession, UtdReason::UnknownIndex]
                                .contains(&reason);
                            if cause == FetchCause::PooledAttempt
                                || !sight
                                || !own_row_fetch
                                || !wants_a_key
                            {
                                assert!(!answer.fetch);
                            }
                            if !answer.fetch {
                                assert_eq!(answer.record, record);
                            }
                        }
                    }
                }
            }
        }
    }
}
