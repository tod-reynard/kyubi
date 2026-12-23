// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An independent test of the notifications' deduplication (D77; what bug
//! B63 asks for), written on 2026-12-23 by neither Verus role and without
//! the specification, from this sentence of accounts-and-crypto.md,
//! "Notifications and unread counts": "When two local accounts receive the
//! same event (same event ID in a shared room), kyubi shows one notification
//! with both markers", with "Each account has its own mute" beside it. (A
//! search for signatures showed its writer the `ensures` of the core's
//! `SharedEvent::same`; the reference below takes nothing from it.)
//!
//! It runs at the lowest layer that interns real room and event IDs: the
//! profile's `ProfileIds` and each account's own `Keys`, whose numbers go to
//! the core's `decide_notification` as the account's actor and the window's
//! notifier pass them. No client and no window is in it. The reference
//! keeps the IDs as text and never sees a number. A few event IDs repeat
//! across a few rooms, as a server can make them in room versions 1 and 2.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use kyubi_core::layout::AcctRef;
use kyubi_core::notify::{
    ContentLevel, EventFacts, Named, Notification, NotifyAnswer, NotifySettings, Shown,
    decide_notification,
};
use kyubi_matrix::account::notify::{ProfileIds, ProfileInterners};
use kyubi_matrix::account::rows::{Keys, RoomKey};
use matrix_sdk::ruma::{EventId, RoomId, UserId};
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::test_runner::{RngAlgorithm, TestRng, TestRunner};

const ACCOUNTS: usize = 4;
const ROOMS: [&str; 3] = ["!tea:hs.test", "!coffee:hs.test", "!water:other.test"];
/// Room version 1 and 2 IDs, and one of the later form.
const EVENTS: [&str; 3] = [
    "$1:hs.test",
    "$1:other.test",
    "$acR1l0raoZnm60CBwAVgqbZqoO/mYU81xysh1u7XcJk",
];

/// One event that reaches one account: indexes of the account, the room and
/// the event ID.
type Delivery = (usize, usize, usize);

/// A local account, as its actor holds it.
struct Account {
    keys: Keys,
    ids: ProfileIds,
    off: bool,
}

/// What a room's event says: another text for each room and ID, so that a
/// notification that shows another room's event is seen.
fn body(room: &str, event: &str) -> String {
    format!("{event} said in {room}")
}

/// Everything shown, so that only the mute and the deduplication decide.
fn settings(off: bool) -> NotifySettings {
    NotifySettings {
        enabled: !off,
        content: ContentLevel::Full,
        images: false,
        show_account: true,
        from_own_accounts: false,
        encrypted_text: true,
        show_room: false,
        do_not_disturb: false,
    }
}

/// The accounts a notification names, each with the room it names for it as
/// the ID that account's own keys give.
fn named(accounts: &[Account], named: &[Named]) -> Vec<(usize, String)> {
    let one = |named: &Named| {
        let index = usize::try_from(named.account.raw()).expect("an index") - 1;
        let room = accounts[index].keys.room_id(RoomKey(named.room));
        assert!(named.label, "the account's marker is shown");
        (index, room.expect("a room of the account").to_string())
    };
    named.iter().map(one).collect()
}

/// Checks that a posted notification is the one of `event` in `room`, names
/// exactly the accounts in `expected`, once each, and opens that room.
fn check(
    accounts: &[Account],
    posted: &Notification<'_>,
    (room, event): (&str, &str),
    expected: &BTreeSet<usize>,
) {
    let mut names = named(accounts, &posted.accounts);
    names.sort();
    let wanted: Vec<_> = expected.iter().map(|a| (*a, room.to_owned())).collect();
    assert_eq!(names, wanted, "the accounts named for {event} in {room}");
    assert_eq!(posted.text, body(room, event));
    let opens = named(accounts, &[posted.opens]);
    assert!(
        wanted.contains(&opens[0]),
        "{event} in {room} opens {opens:?}"
    );
}

/// Delivers the events in order and judges each answer by the sentence.
/// Returns how many notifications came to stand for more than one account
/// while another room had the same event ID.
fn run(off: &[bool], deliveries: &[Delivery]) -> usize {
    let profiles = ProfileInterners::default();
    let accounts: Vec<Account> = off
        .iter()
        .map(|off| Account {
            keys: Keys::default(),
            ids: profiles.profile("p"),
            off: *off,
        })
        .collect();
    for (index, account) in accounts.iter().enumerate() {
        let user = UserId::parse(format!("@own{index}:hs.test")).expect("a user ID");
        account.ids.add_own(&user);
    }
    let sender = <&UserId>::try_from("@carol:hs.test").expect("a user ID");

    // What the window keeps: the core's records, and what stands on the
    // desktop, by the event's name.
    let mut records: Vec<Shown> = Vec::new();
    let mut desktop: HashMap<(u64, u64), Vec<Named>> = HashMap::new();
    // The reference: which accounts have been told of each event of each
    // room, by the IDs themselves.
    let mut told: BTreeMap<(&str, &str), BTreeSet<usize>> = BTreeMap::new();

    for &(index, room, event) in deliveries {
        let (room, event) = (ROOMS[room], EVENTS[event]);
        let account = &accounts[index];
        let room_id = <&RoomId>::try_from(room).expect("a room ID");
        let event_id = <&EventId>::try_from(event).expect("an event ID");
        let text = body(room, event);
        let facts = EventFacts {
            account: AcctRef::new(u32::try_from(index + 1).expect("a few")),
            room: account.keys.room(room_id).0,
            event: account.ids.event(room_id, event_id),
            sender: account.ids.user(sender),
            encrypted: false,
            push_notify: true,
            push_highlight: false,
            thread: None,
            sender_name: "Carol",
            body: &text,
            room_name: "",
        };
        let own = account.ids.own();
        let answer = decide_notification(&facts, settings(account.off), &own, &records);

        let place = (facts.event.room, facts.event.id);
        if account.off {
            assert!(
                matches!(answer, NotifyAnswer::Silent(_)),
                "an account with them off"
            );
            continue;
        }
        let accounts_told = told.entry((room, event)).or_default();
        let first = accounts_told.is_empty();
        let fresh = accounts_told.insert(index);
        match answer {
            NotifyAnswer::Show(posted) => {
                assert!(first, "a second notification of {event} in {room}");
                check(&accounts, &posted, (room, event), accounts_told);
                let before = desktop.insert(place, posted.accounts);
                assert!(before.is_none(), "{event} in {room} replaced another event");
                records.push(posted.record);
            }
            NotifyAnswer::Merge(posted) => {
                assert!(!first, "{event} in {room} was merged into another event");
                assert!(fresh, "{event} in {room} was told twice to one account");
                check(&accounts, &posted, (room, event), accounts_told);
                let before = desktop.insert(place, posted.accounts);
                assert!(before.is_some(), "nothing stood for {event} in {room}");
                records.push(posted.record);
            }
            NotifyAnswer::Silent(reason) => {
                assert!(!fresh, "{event} in {room} was not shown: {reason:?}");
            }
        }
    }

    // One notification an event, with every account's marker.
    let mut standing: Vec<_> = desktop.values().map(|n| named(&accounts, n)).collect();
    let mut wanted: Vec<Vec<_>> = told
        .iter()
        .map(|((room, _), who)| who.iter().map(|a| (*a, (*room).to_owned())).collect())
        .collect();
    for names in &mut standing {
        names.sort();
    }
    standing.sort();
    wanted.sort();
    assert_eq!(standing, wanted);

    let elsewhere = |(room, event): &(&str, &str)| {
        told.keys()
            .any(|(other, same)| same == event && other != room)
    };
    told.iter()
        .filter(|(place, who)| who.len() > 1 && elsewhere(place))
        .count()
}

#[test]
fn one_notification_stands_for_one_event_id_in_one_room() {
    let config = ProptestConfig {
        cases: 3_000,
        failure_persistence: None,
        ..ProptestConfig::default()
    };
    let seed = TestRng::deterministic_rng(RngAlgorithm::ChaCha);
    let mut runner = TestRunner::new_with_rng(config, seed);
    let off = vec(prop::bool::weighted(0.15), ACCOUNTS);
    let delivery = (0..ACCOUNTS, 0..ROOMS.len(), 0..EVENTS.len());
    let shared = Cell::new(0_usize);
    runner
        .run(&(off, vec(delivery, 1..30)), |(off, deliveries)| {
            shared.set(shared.get() + run(&off, &deliveries));
            Ok(())
        })
        .expect("the design's sentence holds");
    assert!(shared.get() > 1_000, "few shared events: {}", shared.get());
}
