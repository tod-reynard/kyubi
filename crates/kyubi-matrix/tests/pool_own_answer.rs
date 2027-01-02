// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the key pool does with the reading account's own answer for a row
//! (KS-30, KS-32, KS-33, KS-37, KS-43 to KS-45), apart from the proof
//! ([D77](../../../docs/architecture.md#decision-records)): written by
//! neither Verus role from accounts-and-crypto.md ("Which accounts are
//! asked", "What a pooled row shows"), D114, the audit's findings K-2 and
//! K-3 and the sentences of verification.md §3, not from the specification
//! functions. The sentences the tests lean on:
//!
//! - "Only a row that R could not decrypt for want of a key is eligible",
//!   and "a row R refused itself, above all `SenderIdentityNotTrusted`, is
//!   never pooled";
//! - "R's own key wins": the row drops the pooled result;
//! - a row is taken up at most once, at its first sight with a known answer
//!   (K-2);
//! - an answer read before a key came is never kept (K-3).

use std::iter::successors;

use kyubi_core::ids::RoomId;
use kyubi_core::key_pool::{
    AcctId, ActorState, AskEnd, AskStep, OwnDecryption, OwnRecord, PendingRow, PoolFacts,
    PoolMember, PoolResult, Provenance, ReceivedKey, RowAsk, RowStanding, SeenRows, TakenRow,
    UtdReason, keeps_result, own_read, reread_targets, row_pending, row_provenance, row_standing,
};

/// The answer after `own` in the test's list. A match with no wildcard, so
/// that a case added to the core fails to build here until the list takes it.
fn next_own(own: OwnDecryption) -> Option<OwnDecryption> {
    match own {
        OwnDecryption::Decrypted => Some(OwnDecryption::Unknown),
        OwnDecryption::Unknown => Some(OwnDecryption::Failed(UtdReason::MissingSession)),
        OwnDecryption::Failed(UtdReason::MissingSession) => {
            Some(OwnDecryption::Failed(UtdReason::UnknownIndex))
        }
        OwnDecryption::Failed(UtdReason::UnknownIndex) => {
            Some(OwnDecryption::Failed(UtdReason::SenderNotTrusted))
        }
        OwnDecryption::Failed(UtdReason::SenderNotTrusted) => {
            Some(OwnDecryption::Failed(UtdReason::Other))
        }
        OwnDecryption::Failed(UtdReason::Other) => None,
    }
}

fn next_result(result: PoolResult) -> Option<PoolResult> {
    match result {
        PoolResult::Nothing => Some(PoolResult::Shown),
        PoolResult::Shown => Some(PoolResult::Hidden),
        PoolResult::Hidden => None,
    }
}

fn next_state(state: ActorState) -> Option<ActorState> {
    match state {
        ActorState::Running => Some(ActorState::TokenRejected),
        ActorState::TokenRejected => Some(ActorState::Stopped),
        ActorState::Stopped => None,
    }
}

fn owns() -> Vec<OwnDecryption> {
    successors(Some(OwnDecryption::Decrypted), |own| next_own(*own)).collect()
}

fn results() -> Vec<PoolResult> {
    successors(Some(PoolResult::Nothing), |result| next_result(*result)).collect()
}

fn states() -> Vec<ActorState> {
    successors(Some(ActorState::Running), |state| next_state(*state)).collect()
}

/// "For want of a key": `MissingMegolmSession` or
/// `UnknownMegolmMessageIndex`, and no other answer.
fn wants_a_key(own: OwnDecryption) -> bool {
    own == OwnDecryption::Failed(UtdReason::MissingSession)
        || own == OwnDecryption::Failed(UtdReason::UnknownIndex)
}

fn room(text: &str) -> RoomId {
    RoomId::parse(text).expect("a room ID")
}

/// How a row stands: the own client's word first, and the pool's only for a
/// row that wants a key.
#[test]
fn a_row_shows_the_pools_result_only_while_its_account_wants_the_key() {
    for own in owns() {
        for result in results() {
            let standing = row_standing(own, result);
            let expected = match (wants_a_key(own), result) {
                (false, _) => RowStanding::Own,
                (true, PoolResult::Shown) => RowStanding::Pooled,
                (true, PoolResult::Hidden) => RowStanding::Hidden,
                (true, PoolResult::Nothing) => RowStanding::Waiting,
            };
            assert_eq!(standing, expected);
            // "Otherwise the row stays undecryptable": a hidden result still
            // waits, for an account whose view is stricter.
            assert_eq!(
                row_pending(own, result),
                wants_a_key(own) && result != PoolResult::Shown
            );
            assert_eq!(
                row_provenance(own, result) == Provenance::Pooled,
                wants_a_key(own) && result == PoolResult::Shown
            );
        }
    }
}

const READER: u128 = 1;
const OTHER: u128 = 2;

/// The reader, another account in `profile`, and a third of the reader's
/// profile that runs.
fn facts(profile: &str, state: ActorState, enabled: bool) -> PoolFacts {
    let members = vec![
        PoolMember::new(AcctId::new(3), "home".to_owned(), 5, ActorState::Running),
        PoolMember::new(
            AcctId::new(READER),
            "home".to_owned(),
            0,
            ActorState::Running,
        ),
        PoolMember::new(AcctId::new(OTHER), profile.to_owned(), 1, state),
    ];
    PoolFacts::new(AcctId::new(READER), members, enabled).expect("no account is listed twice")
}

/// A result stays while its decrypter could still be asked and the reader
/// wants the key: "the row drops the pooled result" when R's own key comes,
/// and "another account's laxer view cannot override R's refusal".
#[test]
fn a_result_goes_with_its_candidate_or_its_need() {
    for own in owns() {
        for profile in ["home", "work"] {
            for state in states() {
                for enabled in [false, true] {
                    let facts = facts(profile, state, enabled);
                    let candidate = enabled && profile == "home" && state == ActorState::Running;
                    let kept = |by: u128| keeps_result(&facts, AcctId::new(by), own);
                    assert_eq!(kept(OTHER), candidate && wants_a_key(own));
                    assert_eq!(kept(3), enabled && wants_a_key(own));
                    // The reader is never its own candidate, nor is an
                    // account nobody registered.
                    assert!(!kept(READER));
                    assert!(!kept(9));
                }
            }
        }
    }
}

/// Every run of up to four sights of two rows, each with every answer.
#[test]
fn a_row_is_taken_up_once_at_its_first_known_sight() {
    let events = ["$one", "$two"];
    let sights: Vec<(usize, OwnDecryption)> = (0..2)
        .flat_map(|row| owns().into_iter().map(move |own| (row, own)))
        .collect();
    let mut runs: Vec<Vec<(usize, OwnDecryption)>> = vec![Vec::new()];
    for _ in 0..4 {
        runs = runs
            .into_iter()
            .flat_map(|run| {
                sights.iter().map(move |sight| {
                    let mut run = run.clone();
                    run.push(*sight);
                    run
                })
            })
            .collect();
    }
    assert_eq!(runs.len(), 12_usize.pow(4));
    for run in runs {
        let mut seen = SeenRows::empty();
        for (at, (row, own)) in run.iter().enumerate() {
            let known =
                |(of, own): &&(usize, OwnDecryption)| of == row && *own != OwnDecryption::Unknown;
            let decided_before = run.iter().take(at).any(|sight| known(&sight));
            let taken = seen.sight(events[*row], *own);
            assert_eq!(taken, !decided_before && wants_a_key(*own));
            assert_eq!(
                seen.holds(events[*row]),
                decided_before || *own != OwnDecryption::Unknown
            );
        }
        let rows = (0..2)
            .filter(|row| {
                run.iter()
                    .any(|(of, own)| of == row && *own != OwnDecryption::Unknown)
            })
            .count();
        assert_eq!(seen.count(), rows);
    }
}

/// What can happen to one taken row. A read has a beginning and an end, and
/// keys may come between them.
#[derive(Clone, Copy)]
enum Step {
    Key,
    Shown,
    /// A read of the own client begins.
    Begin,
    /// The read begun first, or last, gives this answer.
    Ends(bool, OwnDecryption),
}

/// The row as the sentences tell it, by the order of what happened and
/// without a count of keys.
#[derive(Clone)]
struct Told {
    own: OwnDecryption,
    /// Each read begun, with whether a key came since.
    reads: Vec<bool>,
}

impl Told {
    /// Whether the row is to be asked for from the start.
    fn step(&mut self, step: Step) -> bool {
        let shown = self.own == OwnDecryption::Decrypted;
        match step {
            Step::Key => {
                self.reads.iter_mut().for_each(|stale| *stale = true);
                if !shown {
                    self.own = OwnDecryption::Unknown;
                }
                false
            }
            Step::Shown => {
                self.own = OwnDecryption::Decrypted;
                false
            }
            Step::Begin => {
                self.reads.push(false);
                false
            }
            Step::Ends(first, own) => {
                let read = if first {
                    self.reads.first()
                } else {
                    self.reads.last()
                };
                if shown || *read.expect("a read begins with the take") {
                    return false;
                }
                let asks = wants_a_key(own) && !wants_a_key(self.own);
                self.own = own;
                asks
            }
        }
    }
}

/// Every run of up to five steps after the take: an answer whose read began
/// before a key is never kept, a shown row stays so, and an ask begins
/// exactly when the answer turns to one that wants a key.
#[test]
fn an_answer_older_than_a_key_is_never_kept() {
    let mut steps = vec![Step::Key, Step::Shown, Step::Begin];
    for own in owns() {
        steps.extend([Step::Ends(true, own), Step::Ends(false, own)]);
    }
    // The first read begins with the take.
    let told = Told {
        own: OwnDecryption::Unknown,
        reads: vec![false],
    };
    let taken = OwnRecord::taken();
    assert_eq!(taken.own(), OwnDecryption::Unknown);
    let started = vec![taken.epoch()];
    // Each record is made once and never copied, so a run is played anew.
    let mut runs: Vec<Vec<Step>> = vec![Vec::new()];
    let mut played = 0_usize;
    for length in 1..=5 {
        runs = runs
            .into_iter()
            .flat_map(|run| {
                steps.iter().map(move |step| {
                    let mut run = run.clone();
                    run.push(*step);
                    run
                })
            })
            .collect();
        if length < 5 {
            continue;
        }
        for run in &runs {
            let (mut told, mut started) = (told.clone(), started.clone());
            let mut record = OwnRecord::taken();
            for step in run {
                let expected = told.step(*step);
                let asks;
                (record, asks) = match *step {
                    Step::Key => (record.key_came(), false),
                    Step::Shown => (record.shown(), false),
                    Step::Begin => {
                        started.push(record.epoch());
                        (record, false)
                    }
                    Step::Ends(first, own) => {
                        let epoch = if first {
                            started.first()
                        } else {
                            started.last()
                        };
                        record.answered(own, *epoch.expect("a read begins with the take"))
                    }
                };
                assert_eq!(asks, expected);
                assert_eq!(record.own(), told.own);
            }
            played += 1;
        }
    }
    assert_eq!(played, 15_usize.pow(5));
}

/// An ask goes through the candidates in order, each once, for as long as
/// the row wants a key and nothing is shown.
#[test]
fn an_ask_ends_with_the_need_or_with_the_accounts() {
    let facts = |profile: &str| facts(profile, ActorState::Running, true);
    let held: Vec<(OwnDecryption, PoolResult)> = owns()
        .into_iter()
        .flat_map(|own| results().into_iter().map(move |result| (own, result)))
        .collect();
    let acct = AcctId::new;
    // The other account's order is 1 and the third's is 5.
    let asks: [(&str, Option<u128>, &[u128]); 6] = [
        ("home", None, &[OTHER, 3]),
        ("work", None, &[3]),
        ("home", Some(3), &[3]),
        ("home", Some(OTHER), &[OTHER]),
        ("work", Some(OTHER), &[]),
        ("home", Some(READER), &[]),
    ];
    for (profile, only, list) in asks {
        for first in &held {
            for second in &held {
                for third in &held {
                    let mut ask = Some(RowAsk::begin(&facts(profile), only.map(acct)));
                    for (at, (own, result)) in [first, second, third].into_iter().enumerate() {
                        let Some(left) = ask.take() else { break };
                        let waits = wants_a_key(*own) && *result != PoolResult::Shown;
                        match left.next(*own, *result) {
                            AskStep::Ask { candidate, rest } => {
                                assert!(waits);
                                assert_eq!(Some(&candidate.raw()), list.get(at));
                                ask = Some(rest);
                            }
                            AskStep::Ended(AskEnd::NotWaiting) => assert!(!waits),
                            AskStep::Ended(AskEnd::Exhausted) => {
                                assert!(waits);
                                assert_eq!(at, list.len());
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Which rows the account's own client is asked about again when keys come:
/// its own rows only, those of a key's room and session, and those whose
/// answer is not known; every one of its own that it does not show when it
/// is not known which keys came.
#[test]
fn a_key_reads_its_own_accounts_rows_again() {
    let rooms = ["!a:example.org", "!b:example.org"];
    let sessions = ["s", "t"];
    let mut rows = Vec::new();
    for own in owns() {
        for account in [READER, OTHER] {
            for in_room in rooms {
                for session in sessions {
                    rows.push(TakenRow {
                        row: PendingRow {
                            requester: AcctId::new(account),
                            room: room(in_room),
                            session: session.to_owned(),
                        },
                        own,
                    });
                }
            }
        }
    }
    let places = [(0, 0), (0, 1), (1, 0), (1, 1)];
    for chosen in 0_u32..16 {
        // Every set of keys, so also the room of one with the session of
        // another.
        let came: Vec<(&str, &str)> = places
            .iter()
            .enumerate()
            .filter(|(bit, _)| chosen & (1 << bit) != 0)
            .map(|(_, (in_room, session))| (rooms[*in_room], sessions[*session]))
            .collect();
        let keys: Vec<ReceivedKey> = came
            .iter()
            .map(|(in_room, session)| ReceivedKey {
                room: room(in_room),
                session: (*session).to_owned(),
            })
            .collect();
        for lagged in [false, true] {
            for account in [READER, OTHER, 3] {
                let named = reread_targets(AcctId::new(account), &keys, lagged, &rows);
                let mut expected = Vec::new();
                let mut place = 0_usize;
                for own in owns() {
                    for of in [READER, OTHER] {
                        for in_room in rooms {
                            for session in sessions {
                                if of == account
                                    && own != OwnDecryption::Decrypted
                                    && (lagged
                                        || own == OwnDecryption::Unknown
                                        || came.contains(&(in_room, session)))
                                {
                                    expected.push(place);
                                }
                                place += 1;
                            }
                        }
                    }
                }
                assert_eq!(named, expected);
            }
        }
    }
}

/// D114: a permit "only while `security.key_pool.enabled` is on for the account's
/// profile, another account of that profile is registered, and the account's
/// room-key stream is live". Registered, "signed in or not".
#[test]
fn the_own_client_is_read_only_while_the_answer_can_be_used() {
    let member = |acct: u128, profile: &str, state| {
        PoolMember::new(AcctId::new(acct), profile.to_owned(), 0, state)
    };
    for enabled in [false, true] {
        for live in [false, true] {
            for reader in states() {
                for state in states() {
                    // Alone, beside an account of its profile, beside one of
                    // another profile only, and beside both.
                    for (mate, stranger) in
                        [(false, false), (true, false), (false, true), (true, true)]
                    {
                        let mut members = vec![member(READER, "home", reader)];
                        if mate {
                            members.push(member(OTHER, "home", state));
                        }
                        if stranger {
                            members.push(member(3, "work", state));
                        }
                        let facts = PoolFacts::new(AcctId::new(READER), members, enabled)
                            .expect("no account is listed twice");
                        let permit = own_read(&facts, room("!a:example.org"), live);
                        assert_eq!(permit.is_some(), enabled && live && mate);
                        if let Some(permit) = permit {
                            assert_eq!(permit.requester().raw(), READER);
                            assert_eq!(permit.room().as_str(), "!a:example.org");
                        }
                    }
                }
            }
        }
    }
}
