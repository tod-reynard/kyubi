// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! When a session's key is asked for from the account's backup (KS-42),
//! apart from the proof ([D77](../../../docs/architecture.md#decision-records)):
//! written by neither Verus role from the sentences of D773 and of
//! verification.md §3, not from the specification functions. The reference
//! carries no record of a session from step to step: before each step it
//! looks back over everything that happened. "Once the backup has answered
//! that it holds no key for a session, no row of the session asks again for
//! an hour, counted from that answer"; a request that failed or sent nothing
//! leaves "what it had answered before"; a session the backup never answered
//! for asks "at the first sight of another message"; once a key came, no row
//! asks; and the user may ask at any time while no request is out.

use kyubi_core::key_pool::{
    BackupDownload, DownloadPlan, FetchCause, FetchOutcome, KeptAnswer, OwnDecryption, SeenRows,
    SessionFetch, UtdReason, download_plan,
};

/// The rest after a "no key", in milliseconds, written out here so that the
/// core's own constant is tested too.
const HOUR: u64 = 60 * 60 * 1000;

/// The first reading of the clock. Not zero, so that an hour counted from
/// the start of the run is not mistaken for one counted from an answer.
const START: u64 = 7;

/// What the clock may read at a step, in any order: from the first reading
/// to the others it is a millisecond less than an hour, and exactly an hour.
/// A later step may read an earlier time.
const READINGS: [u64; 3] = [START, START + HOUR - 1, START + HOUR];

const ROWS: [&str; 2] = ["$one", "$two"];

// Every value of the core's enums, by matches with no wildcard, so that one
// added to the core fails to build here until it is taken in.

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

fn next_cause(cause: FetchCause) -> Option<FetchCause> {
    match cause {
        FetchCause::OwnRow => Some(FetchCause::ByHand),
        FetchCause::ByHand => Some(FetchCause::PooledAttempt),
        FetchCause::PooledAttempt => None,
    }
}

fn causes() -> Vec<FetchCause> {
    std::iter::successors(Some(FetchCause::OwnRow), |cause| next_cause(*cause)).collect()
}

fn next_kept(kept: KeptAnswer) -> Option<KeptAnswer> {
    match kept {
        KeptAnswer::Nothing => Some(KeptAnswer::KeyReturned),
        KeptAnswer::KeyReturned => Some(KeptAnswer::NotInBackup { at_ms: START }),
        KeptAnswer::NotInBackup { .. } => None,
    }
}

fn next_record(record: SessionFetch) -> Option<SessionFetch> {
    match record {
        SessionFetch::Unasked => Some(SessionFetch::InFlight {
            kept: KeptAnswer::Nothing,
        }),
        SessionFetch::InFlight { kept } => Some(match next_kept(kept) {
            Some(kept) => SessionFetch::InFlight { kept },
            None => SessionFetch::KeyReturned,
        }),
        SessionFetch::KeyReturned => Some(SessionFetch::NotInBackup { at_ms: START }),
        SessionFetch::NotInBackup { .. } => Some(SessionFetch::NoBackup),
        SessionFetch::NoBackup => Some(SessionFetch::Failed),
        SessionFetch::Failed => None,
    }
}

/// Every record there can be, with a "no key" of the first reading.
fn records() -> Vec<SessionFetch> {
    std::iter::successors(Some(SessionFetch::Unasked), |record| next_record(*record)).collect()
}

/// "The row does not lack a key" when the client gave "another reason than
/// a missing session or an unknown message index".
fn lacks_a_key(reason: UtdReason) -> bool {
    match reason {
        UtdReason::MissingSession | UtdReason::UnknownIndex => true,
        UtdReason::SenderNotTrusted | UtdReason::Other => false,
    }
}

/// Whether the setting lets a row ask without the user.
fn rows_may_ask(setting: BackupDownload) -> bool {
    match setting {
        BackupDownload::Once => false,
        BackupDownload::OnceAndPerMessage => true,
    }
}

/// What happens to one session of an account.
#[derive(Clone, Copy)]
enum Step {
    /// One of the session's rows is reported, undecryptable for a reason.
    Sight(usize, UtdReason),
    /// The user asks for the key of a row that is so.
    ByHand(UtdReason),
    /// A request ends. One may be told that none stands for.
    Ends(FetchOutcome),
}

/// A step that was made, what the clock read, and whether a request went out.
#[derive(Clone, Copy)]
struct Happened {
    step: Step,
    at_ms: u64,
    sent: bool,
}

/// Whether the last request sent out has not ended.
fn is_out(past: &[Happened]) -> bool {
    past.iter()
        .rev()
        .find_map(|event| match event.step {
            Step::Ends(_) => Some(false),
            Step::Sight(..) | Step::ByHand(_) => event.sent.then_some(true),
        })
        .unwrap_or(false)
}

/// How each request that was out ended, and when, the last one first.
fn ends(past: &[Happened]) -> impl Iterator<Item = (FetchOutcome, u64)> {
    past.iter()
        .enumerate()
        .rev()
        .filter_map(move |(place, event)| match event.step {
            Step::Ends(outcome) => is_out(&past[..place]).then_some((outcome, event.at_ms)),
            Step::Sight(..) | Step::ByHand(_) => None,
        })
}

fn was_sighted(past: &[Happened], row: usize) -> bool {
    past.iter()
        .any(|event| matches!(event.step, Step::Sight(of, _) if of == row))
}

/// What the whole past says of the session, read off it anew each time.
struct LookBack {
    out: bool,
    key_came: bool,
    /// When the backup last answered that it holds no key.
    no_key_at: Option<u64>,
    last_end: Option<(FetchOutcome, u64)>,
}

fn look_back(past: &[Happened]) -> LookBack {
    LookBack {
        out: is_out(past),
        key_came: ends(past).any(|(outcome, _)| outcome == FetchOutcome::KeyReturned),
        no_key_at: ends(past)
            .find_map(|(outcome, at_ms)| (outcome == FetchOutcome::NotInBackup).then_some(at_ms)),
        last_end: ends(past).next(),
    }
}

impl LookBack {
    /// Whether the next step sends a request.
    fn sends(&self, past: &[Happened], setting: BackupDownload, step: Step, now_ms: u64) -> bool {
        match step {
            Step::Sight(row, reason) => {
                let its_turn = match self.no_key_at {
                    // A clock that reads earlier keeps the session at rest.
                    Some(at_ms) => now_ms >= at_ms && now_ms - at_ms >= HOUR,
                    None => !was_sighted(past, row),
                };
                rows_may_ask(setting)
                    && lacks_a_key(reason)
                    && !self.out
                    && !self.key_came
                    && its_turn
            }
            Step::ByHand(reason) => lacks_a_key(reason) && !self.out,
            Step::Ends(_) => false,
        }
    }

    /// The record that says so.
    fn record(&self) -> SessionFetch {
        let kept = match (self.key_came, self.no_key_at) {
            (true, _) => KeptAnswer::KeyReturned,
            (false, Some(at_ms)) => KeptAnswer::NotInBackup { at_ms },
            (false, None) => KeptAnswer::Nothing,
        };
        if self.out {
            return SessionFetch::InFlight { kept };
        }
        match kept {
            KeptAnswer::KeyReturned => SessionFetch::KeyReturned,
            KeptAnswer::NotInBackup { at_ms } => SessionFetch::NotInBackup { at_ms },
            KeptAnswer::Nothing => match self.last_end {
                None => SessionFetch::Unasked,
                Some((FetchOutcome::KeyReturned, _)) => SessionFetch::KeyReturned,
                Some((FetchOutcome::NotInBackup, at_ms)) => SessionFetch::NotInBackup { at_ms },
                Some((FetchOutcome::NoBackup, _)) => SessionFetch::NoBackup,
                Some((FetchOutcome::Failed, _)) => SessionFetch::Failed,
            },
        }
    }
}

/// The past in words, for a check that fails.
fn story(past: &[Happened]) -> String {
    let why = |reason| match reason {
        UtdReason::MissingSession => "missing session",
        UtdReason::UnknownIndex => "unknown index",
        UtdReason::SenderNotTrusted => "sender not trusted",
        UtdReason::Other => "other",
    };
    past.iter()
        .map(|event| {
            let what = match event.step {
                Step::Sight(row, reason) => format!("row {row} reported ({})", why(reason)),
                Step::ByHand(reason) => format!("asked by hand ({})", why(reason)),
                Step::Ends(FetchOutcome::KeyReturned) => "end: a key".to_owned(),
                Step::Ends(FetchOutcome::NotInBackup) => "end: no key".to_owned(),
                Step::Ends(FetchOutcome::NoBackup) => "end: no backup".to_owned(),
                Step::Ends(FetchOutcome::Failed) => "end: failed".to_owned(),
            };
            let sent = if event.sent { ", sent" } else { "" };
            format!("{what} at {}{sent}", event.at_ms)
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// The core's seen rows after the past and one more sight, and whether that
/// one was a first sight. As in the shell, a row held is not sighted again.
fn sight_after(past: &[Happened], row: usize, reason: UtdReason) -> (SeenRows, bool) {
    let earlier = past.iter().filter_map(|event| match event.step {
        Step::Sight(row, reason) => Some((row, reason)),
        Step::ByHand(_) | Step::Ends(_) => None,
    });
    let mut seen = SeenRows::empty();
    let mut first = false;
    for (row, reason) in earlier.chain([(row, reason)]) {
        first = !seen.holds(ROWS[row]) && seen.sight(ROWS[row], OwnDecryption::Failed(reason));
    }
    (seen, first)
}

/// Every run of up to `length` of the steps, under one setting.
struct Runs {
    setting: BackupDownload,
    plan: DownloadPlan,
    steps: Vec<(Step, u64)>,
    length: usize,
}

impl Runs {
    /// The sights and requests given, and every end, each at every reading.
    fn new(
        setting: BackupDownload,
        sights: &[(usize, UtdReason)],
        by_hand: &[UtdReason],
        length: usize,
    ) -> Runs {
        let mut kinds: Vec<Step> = sights
            .iter()
            .map(|&(row, reason)| Step::Sight(row, reason))
            .collect();
        kinds.extend(by_hand.iter().copied().map(Step::ByHand));
        kinds.extend(outcomes().into_iter().map(Step::Ends));
        Runs {
            setting,
            plan: download_plan(setting),
            steps: kinds
                .into_iter()
                .flat_map(|step| READINGS.map(|at_ms| (step, at_ms)))
                .collect(),
            length,
        }
    }

    fn check(&self) {
        self.go_on(&mut Vec::new(), SessionFetch::unasked(), &SeenRows::empty());
    }

    /// Compares the core with the past, then takes every next step from here,
    /// so that runs that begin alike share their beginning.
    fn go_on(&self, past: &mut Vec<Happened>, record: SessionFetch, seen: &SeenRows) {
        let known = look_back(past);
        assert_eq!(record, known.record(), "{}", story(past));
        if past.len() == self.length {
            return;
        }
        for &(step, at_ms) in &self.steps {
            let expected = known.sends(past, self.setting, step, at_ms);
            let grown: SeenRows;
            let mut seen_after = seen;
            let (after, sent) = match step {
                Step::Sight(row, reason) => {
                    let first = if seen.holds(ROWS[row]) {
                        false
                    } else {
                        let (rows, first) = sight_after(past, row, reason);
                        grown = rows;
                        seen_after = &grown;
                        first
                    };
                    let answer =
                        record.row_seen(self.plan, FetchCause::OwnRow, reason, first, at_ms);
                    (answer.record, answer.fetch)
                }
                Step::ByHand(reason) => {
                    let answer =
                        record.row_seen(self.plan, FetchCause::ByHand, reason, false, at_ms);
                    (answer.record, answer.fetch)
                }
                Step::Ends(outcome) => (record.answered(outcome, at_ms), false),
            };
            past.push(Happened { step, at_ms, sent });
            assert_eq!(sent, expected, "{}", story(past));
            self.go_on(past, after, seen_after);
            past.pop();
        }
    }
}

/// Both rows lack a key, each for one of the two reasons.
const LACKING: [(usize, UtdReason); 2] =
    [(0, UtdReason::MissingSession), (1, UtdReason::UnknownIndex)];

/// Every run of up to five steps while the rows may ask. Five, since "no
/// key", a request by hand that fails and then another row take that many.
#[test]
fn a_session_asks_again_only_after_an_hour_or_by_hand() {
    let runs = Runs::new(
        BackupDownload::OnceAndPerMessage,
        &LACKING,
        &[UtdReason::MissingSession],
        5,
    );
    assert_eq!(runs.steps.len(), 21);
    runs.check();
}

/// Under `once` only the user asks, whatever the record. Four steps are
/// enough: by hand, "no key", by hand again, a failure.
#[test]
fn under_once_only_the_user_asks() {
    let runs = Runs::new(
        BackupDownload::Once,
        &LACKING,
        &[UtdReason::MissingSession],
        4,
    );
    assert_eq!(runs.steps.len(), 21);
    runs.check();
}

/// Every run of up to three steps in which a row's reason may be any, and
/// may change: a sight that lacks no key still spends the row's first.
#[test]
fn only_a_row_that_lacks_a_key_asks() {
    let sights: Vec<(usize, UtdReason)> = (0..ROWS.len())
        .flat_map(|row| reasons().into_iter().map(move |reason| (row, reason)))
        .collect();
    for setting in [BackupDownload::Once, BackupDownload::OnceAndPerMessage] {
        let runs = Runs::new(setting, &sights, &reasons(), 3);
        assert_eq!(runs.steps.len(), 48);
        runs.check();
    }
}

/// One call on every record, under every plan: "no pooled attempt fetches or
/// changes a record", no row that lacks no key asks, no row asks under a plan
/// without its fetch, and the user's request goes out exactly when a key
/// could help and none is out, "whatever sight the row has had and whatever
/// the time". Where nothing goes out the record is as it was, and an end
/// changes no record but one in flight.
#[test]
fn single_calls_on_every_record() {
    let records = records();
    assert_eq!(records.len(), 8);
    let mut plans = Vec::new();
    for one_shot in [false, true] {
        for own_row_fetch in [false, true] {
            plans.push(DownloadPlan {
                one_shot,
                own_row_fetch,
            });
        }
    }
    for record in records {
        let out = matches!(record, SessionFetch::InFlight { .. });
        for now_ms in READINGS {
            for outcome in outcomes() {
                let after = record.answered(outcome, now_ms);
                assert!(!matches!(after, SessionFetch::InFlight { .. }));
                assert!(out || after == record);
            }
            for &plan in &plans {
                for reason in reasons() {
                    let could_help = lacks_a_key(reason) && !out;
                    for first_sight in [false, true] {
                        for cause in causes() {
                            let answer = record.row_seen(plan, cause, reason, first_sight, now_ms);
                            match cause {
                                FetchCause::PooledAttempt => assert!(!answer.fetch),
                                FetchCause::ByHand => assert_eq!(answer.fetch, could_help),
                                FetchCause::OwnRow => {
                                    assert!(!answer.fetch || (could_help && plan.own_row_fetch));
                                }
                            }
                            if answer.fetch {
                                assert!(matches!(answer.record, SessionFetch::InFlight { .. }));
                            } else {
                                assert_eq!(answer.record, record);
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The hour at both ends of the clock's range, where a sum would overflow
/// and a difference would wrap.
#[test]
fn the_hour_holds_at_the_ends_of_the_clock() {
    let plan = download_plan(BackupDownload::OnceAndPerMessage);
    let asked = SessionFetch::unasked().row_seen(
        plan,
        FetchCause::OwnRow,
        UtdReason::MissingSession,
        true,
        0,
    );
    assert!(asked.fetch);
    for (answered_at, now_ms, asks) in [
        (0, 0, false),
        (0, HOUR - 1, false),
        (0, HOUR, true),
        (0, u64::MAX, true),
        (u64::MAX - HOUR, u64::MAX - 1, false),
        (u64::MAX - HOUR, u64::MAX, true),
        (u64::MAX - HOUR + 1, u64::MAX, false),
        (u64::MAX, u64::MAX, false),
        (u64::MAX, 0, false),
    ] {
        let rested = asked
            .record
            .answered(FetchOutcome::NotInBackup, answered_at);
        for first_sight in [false, true] {
            let answer = rested.row_seen(
                plan,
                FetchCause::OwnRow,
                UtdReason::MissingSession,
                first_sight,
                now_ms,
            );
            assert_eq!(answer.fetch, asks, "from {answered_at} to {now_ms}");
        }
    }
}

/// "A hundred messages of one session" (verification.md §3): one request at
/// noon and, the backup still without the key, one after each hour's rest.
#[test]
fn a_hundred_messages_make_one_request_an_hour() {
    const NOON: u64 = 12 * HOUR;
    const SECOND: u64 = 1000;
    let plan = download_plan(BackupDownload::OnceAndPerMessage);
    let rows: Vec<String> = (0..100).map(|row| format!("$row{row}")).collect();
    let mut seen = SeenRows::empty();
    let mut record = SessionFetch::unasked();
    // When all the rows are reported, one after the other, and whether the
    // first of them asks. A request is answered a second later, after the
    // other rows were reported.
    for (now_ms, asks) in [
        (NOON, true),
        (NOON + SECOND, false),
        (NOON + HOUR + SECOND - 1, false),
        (NOON + HOUR + 20 * 60 * SECOND, true),
        // Two hours after the first answer, 40 minutes after the second.
        (NOON + 2 * HOUR + SECOND, false),
        (NOON + 2 * HOUR + 20 * 60 * SECOND + SECOND, true),
    ] {
        let mut asked = Vec::new();
        for (place, row) in rows.iter().enumerate() {
            let reason = UtdReason::MissingSession;
            let first = !seen.holds(row) && seen.sight(row, OwnDecryption::Failed(reason));
            let answer = record.row_seen(plan, FetchCause::OwnRow, reason, first, now_ms);
            record = answer.record;
            if answer.fetch {
                asked.push(place);
            }
        }
        let expected: &[usize] = if asks { &[0] } else { &[] };
        assert_eq!(asked, expected, "at {now_ms}");
        record = record.answered(FetchOutcome::NotInBackup, now_ms + SECOND);
    }
}
