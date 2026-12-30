// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The board on which the accounts of a profile say what they want of the
//! rooms they share: who hears of what, who is waited for, and whose index is
//! asked. Which account fetches is the core's to say and is tested there;
//! `tests/fetching/shared.rs` has two accounts at work.

use matrix_sdk::ruma::{RoomId, UserId};

use super::*;

const DAY: Duration = Duration::from_hours(24);

fn room() -> OwnedRoomId {
    RoomId::parse("!tea:example.org").expect("a room ID")
}

fn accounts() -> [AcctId; 2] {
    let mut both = [AcctId::new_random(), AcctId::new_random()];
    both.sort_by_key(|acct| acct.as_u128());
    both
}

fn wants(oldest_ms: u64) -> Wants {
    Wants {
        back: Back::All,
        kept: None,
        oldest_ms,
        once: true,
        refused: false,
        ended: false,
        failures: 0,
    }
}

fn nobody() -> BTreeSet<OwnedUserId> {
    BTreeSet::new()
}

fn of(wants: Wants) -> HashMap<OwnedRoomId, Wants> {
    HashMap::from([(room(), wants)])
}

/// An account that is to run and has said nothing is waited for, ten minutes
/// at most; one that isn't to run, or is in another profile, is not.
#[test]
fn an_account_that_said_nothing_is_waited_for() {
    let [a, b] = accounts();
    let boards = Boards::default();
    let board = boards.profile("main");
    board.say(b, &MessageIndex::none(), &nobody(), of(wants(9)));
    let both = BTreeSet::from([a, b]);
    let minutes = |minutes: u64| Duration::from_mins(minutes);
    let ask = |to_run: &BTreeSet<_>, waited| board.keeper(b, &room(), to_run, waited);
    assert_eq!(ask(&both, minutes(0)), Keeper::Unknown);
    assert_eq!(ask(&both, minutes(10)), Keeper::Own);
    assert_eq!(ask(&BTreeSet::from([b]), minutes(0)), Keeper::Own);

    let other = boards.profile("other");
    other.say(a, &MessageIndex::none(), &nobody(), of(wants(9)));
    assert_eq!(ask(&both, minutes(0)), Keeper::Unknown);
    // All handles on the board of one profile are one.
    let same = boards.profile("main");
    same.say(a, &MessageIndex::none(), &nobody(), of(wants(9)));
    assert_eq!(ask(&both, minutes(0)), Keeper::Other(a.as_u128()));
    // What it said stands only for as long as it is to run.
    assert_eq!(ask(&BTreeSet::from([b]), minutes(0)), Keeper::Own);
    // It is in the room no longer.
    same.say(a, &MessageIndex::none(), &nobody(), HashMap::new());
    assert_eq!(ask(&both, minutes(0)), Keeper::Own);
}

/// Who is ignored counts by the person, in whatever order they are named.
#[test]
fn whom_two_accounts_ignore_is_compared_by_the_person() {
    let [a, b] = accounts();
    let board = Boards::default().profile("main");
    let person = |name: &str| UserId::parse(format!("@{name}:example.org")).expect("a user ID");
    let both = BTreeSet::from([a, b]);
    let ask = |acct| board.keeper(acct, &room(), &both, Duration::ZERO);
    let (index_a, index_b) = (MessageIndex::none(), MessageIndex::none());
    let (x, y) = (person("x"), person("y"));
    board.say(a, &index_a, &BTreeSet::from([y.clone()]), of(wants(9)));
    board.say(b, &index_b, &BTreeSet::from([x.clone()]), of(wants(9)));
    assert_eq!((ask(a), ask(b)), (Keeper::Own, Keeper::Own));
    let two = BTreeSet::from([x, y.clone()]);
    board.say(b, &index_b, &two, of(wants(9)));
    let first = Keeper::Other(a.as_u128());
    assert_eq!((ask(a), ask(b)), (Keeper::Own, first));
    board.say(b, &index_b, &nobody(), of(wants(9)));
    let second = Keeper::Other(b.as_u128());
    assert_eq!((ask(a), ask(b)), (second, Keeper::Own));
}

/// The others hear of what may change who fetches: not of each page that one
/// of them gets.
#[test]
fn a_page_that_came_is_not_told_of() {
    let [a, _] = accounts();
    let board = Boards::default().profile("main");
    let index = MessageIndex::none();
    let mut changes = board.changes();
    let mut hears = |ignored: &BTreeSet<OwnedUserId>, rooms| {
        board.say(a, &index, ignored, rooms);
        let news = changes.has_changed().expect("the board is there");
        changes.mark_unchanged();
        news
    };
    assert!(hears(&nobody(), of(wants(9))));
    assert!(!hears(&nobody(), of(wants(9))));
    assert!(!hears(&nobody(), of(wants(8))), "it came further");
    assert!(hears(&nobody(), of(wants(9))), "it went back");
    let refused = Wants {
        refused: true,
        ..wants(8)
    };
    assert!(hears(&nobody(), of(refused)));
    let person = UserId::parse("@x:example.org").expect("a user ID");
    assert!(hears(&BTreeSet::from([person.clone()]), of(refused)));
    assert!(hears(&BTreeSet::from([person.clone()]), HashMap::new()));
    assert!(!hears(&BTreeSet::from([person]), HashMap::new()));
}

/// The index of the one that fetches is there while its account runs; one
/// that only stopped is relied on still.
#[test]
fn the_index_is_there_while_its_account_runs() {
    let [a, b] = accounts();
    let board = Boards::default().profile("main");
    let both = BTreeSet::from([a, b]);
    let (index_a, index_b) = (MessageIndex::none(), MessageIndex::none());
    let mut own = wants(9);
    own.kept = Some(30);
    assert!(board.index(a).is_none(), "it said nothing");
    assert_eq!(board.cut_ms(b, &room(), 9), None);
    board.say(b, &index_b, &nobody(), of(own));
    board.say(a, &index_a, &nobody(), of(wants(9)));
    let days = 86_400_000;
    assert_eq!(board.cut_ms(b, &room(), 40 * days), Some(10 * days));
    assert!(board.index(a).is_some());
    drop(index_a);
    assert!(board.index(a).is_none(), "its account stopped");
    let first = Keeper::Other(a.as_u128());
    assert_eq!(board.keeper(b, &room(), &both, DAY), first);
}

/// One that cannot read its index any more, or is gone from the profile, is
/// relied on no longer, and the others hear of it. Whom only it ignored is
/// let go of with it.
#[test]
fn an_account_that_is_gone_leaves_nothing() {
    let [a, b] = accounts();
    let boards = Boards::default();
    let board = boards.profile("main");
    let both = BTreeSet::from([a, b]);
    let index = MessageIndex::none();
    let person = |name: &str| UserId::parse(format!("@{name}:example.org")).expect("a user ID");
    let (x, y) = (person("x"), person("y"));
    let says = |acct, ignored: &[&OwnedUserId]| {
        let ignored = ignored.iter().map(|person| (*person).clone()).collect();
        board.say(acct, &index, &ignored, of(wants(9)));
    };
    let first = Keeper::Other(a.as_u128());
    let keeper = || board.keeper(b, &room(), &both, DAY);
    let mut changes = board.changes();
    let mut heard = || {
        let news = changes.has_changed().expect("the board is there");
        changes.mark_unchanged();
        news
    };
    says(a, &[&x]);
    says(b, &[&x, &y]);
    assert_eq!((keeper(), heard()), (first, true));
    board.take_back(a);
    assert_eq!((keeper(), heard()), (Keeper::Own, true));
    board.take_back(a);
    assert!(!heard(), "nothing was left");
    says(a, &[&x]);
    assert_eq!((keeper(), heard()), (first, true));
    boards.forget(b);
    assert!(heard());
    assert_eq!(board.cut_ms(b, &room(), 9), None);
    let people = board.with(|said| said.people.keys().cloned().collect::<Vec<_>>());
    assert_eq!(people, std::slice::from_ref(&x));
    // A number is given to nobody else.
    says(b, &[&y]);
    assert_eq!(board.keeper(a, &room(), &both, DAY), Keeper::Own);
}
