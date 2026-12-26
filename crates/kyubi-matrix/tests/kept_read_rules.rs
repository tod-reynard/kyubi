// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a kept read says (RR-14 to RR-16), for `kyubi_core::kept_read::kept_read`.
//!
//! The function is compared with a reference that finds the later read by its
//! place and then counts. Short lists are all tried, longer ones are random.
//! Beside that stand relations that the prose states: what comes before the
//! later read says nothing, what comes after it is added one by one, and each
//! number is counted by itself. All of it was written from the prose of RR-14
//! to RR-16 and its readings 20 to 24 in `docs/verification.md`, and of D522 in
//! `docs/architecture.md`. The author read that prose and the public
//! signatures, and had not read the specification functions or the code (D77).

use proptest::collection::vec;
use proptest::prelude::*;

use kyubi_core::kept_read::{HeldEvent, KeptRead, UnreadAfter, kept_read};

/// The most events in a list that is tried with every kind of event.
const LONGEST_OF_ALL_KINDS: usize = 3;
/// The length of the lists that are tried with fewer kinds.
const LONGEST_OF_FEWER_KINDS: usize = 4;
/// The most events in one part of a random list.
const LONGEST_PART: usize = 30;

/// Whether an event is kept, known and the account's own, in this order.
type Reads = [bool; 3];
/// Whether an event is a message, notifies and mentions, in this order.
type Counts = [bool; 3];

/// An event that reads nothing.
const READS_NOTHING: Reads = [false; 3];

/// Every choice of three flags.
const FLAGS: [[bool; 3]; 8] = [
    [false, false, false],
    [false, false, true],
    [false, true, false],
    [false, true, true],
    [true, false, false],
    [true, false, true],
    [true, true, false],
    [true, true, true],
];

/// The choices of what is counted that tell the three numbers apart.
const FEWER_COUNTS: [Counts; 5] = [
    [false, false, false],
    [true, false, false],
    [false, true, false],
    [false, false, true],
    [true, true, true],
];

/// An event with these flags.
fn event(reads: Reads, counts: Counts) -> HeldEvent {
    let [kept, known, own] = reads;
    let [message, notifies, mentions] = counts;
    HeldEvent {
        kept,
        known,
        own,
        message,
        notifies,
        mentions,
    }
}

/// One event of each kind, for these choices of what is counted.
fn kinds(counts: &[Counts]) -> Vec<HeldEvent> {
    FLAGS
        .iter()
        .flat_map(|&reads| counts.iter().map(move |&count| event(reads, count)))
        .collect()
}

/// Whether the account read up to this event, by any of the three ways.
fn is_read(event: HeldEvent) -> bool {
    event.kept || event.known || event.own
}

/// How many of the events have the flag.
fn number(events: &[HeldEvent], flag: fn(&HeldEvent) -> bool) -> u64 {
    let found = events.iter().filter(|event| flag(event)).count();
    u64::try_from(found).expect("a short list's length fits")
}

/// What is unread when all of these events are.
fn count(events: &[HeldEvent]) -> UnreadAfter {
    UnreadAfter {
        messages: number(events, |event| event.message),
        notifications: number(events, |event| event.notifies),
        mentions: number(events, |event| event.mentions),
    }
}

/// The reference: the place of the later read first, then what is after it.
fn reference(events: &[HeldEvent]) -> KeptRead {
    let Some(place) = (0..events.len())
        .filter(|&place| is_read(events[place]))
        .max()
    else {
        return KeptRead::NotHeld(count(events));
    };
    if events[place].kept {
        KeptRead::Latest(count(&events[place + 1..]))
    } else {
        KeptRead::Passed
    }
}

/// The numbers with one more event unread.
fn one_more(unread: UnreadAfter, event: HeldEvent) -> UnreadAfter {
    UnreadAfter {
        messages: unread.messages + u64::from(event.message),
        notifications: unread.notifications + u64::from(event.notifies),
        mentions: unread.mentions + u64::from(event.mentions),
    }
}

/// The answer when one more event arrives at the end of the list.
fn after_arrival(before: KeptRead, event: HeldEvent) -> KeptRead {
    if event.kept {
        return KeptRead::Latest(UnreadAfter {
            messages: 0,
            notifications: 0,
            mentions: 0,
        });
    }
    if is_read(event) {
        return KeptRead::Passed;
    }
    match before {
        KeptRead::Latest(unread) => KeptRead::Latest(one_more(unread, event)),
        KeptRead::Passed => KeptRead::Passed,
        KeptRead::NotHeld(unread) => KeptRead::NotHeld(one_more(unread, event)),
    }
}

/// Counts up to the next list of the same length, and says if there is one.
fn next_list(places: &mut [usize], list: &mut [HeldEvent], kinds: &[HeldEvent]) -> bool {
    for (place, held) in places.iter_mut().zip(list) {
        *place = (*place + 1) % kinds.len();
        *held = kinds[*place];
        if *place != 0 {
            return true;
        }
    }
    false
}

/// Calls the check on every list of this many events of these kinds.
fn for_every_list(kinds: &[HeldEvent], length: usize, check: fn(&[HeldEvent])) {
    let mut places = vec![0; length];
    let mut list = vec![kinds[0]; length];
    loop {
        check(&list);
        if !next_list(&mut places, &mut list, kinds) {
            return;
        }
    }
}

/// Fails where the function and the reference differ.
fn agrees_with_reference(events: &[HeldEvent]) {
    assert_eq!(kept_read(events), reference(events), "{events:?}");
}

/// Fails where the last event changes the answer in another way than it should.
fn arrival_is_added(events: &[HeldEvent]) {
    let (&last, before) = events.split_last().expect("the list has an event");
    assert_eq!(
        kept_read(events),
        after_arrival(kept_read(before), last),
        "{events:?}"
    );
}

/// RR-14 to RR-16: every list of up to three events of all 64 kinds.
#[test]
fn every_short_list_agrees_with_the_reference() {
    for length in 0..=LONGEST_OF_ALL_KINDS {
        for_every_list(&kinds(&FLAGS), length, agrees_with_reference);
    }
}

/// RR-14 to RR-16: every list of four events of the kinds that differ.
#[test]
fn every_list_of_four_agrees_with_the_reference() {
    for_every_list(
        &kinds(&FEWER_COUNTS),
        LONGEST_OF_FEWER_KINDS,
        agrees_with_reference,
    );
}

/// RR-14 and RR-15: an event that arrives is added to the answer before it.
#[test]
fn an_event_that_arrives_is_added_to_the_answer() {
    for length in 1..=LONGEST_OF_ALL_KINDS {
        for_every_list(&kinds(&FLAGS), length, arrival_is_added);
    }
}

/// Reading 24: with no event held, none is held and the numbers are 0.
#[test]
fn an_empty_list_holds_nothing_and_counts_nothing() {
    let nothing = UnreadAfter {
        messages: 0,
        notifications: 0,
        mentions: 0,
    };
    assert_eq!(kept_read(&[]), KeptRead::NotHeld(nothing));
}

/// Reading 20: a message of the account's own passes the kept read before it.
#[test]
fn an_own_message_passes_the_kept_read() {
    let kept = event([true, false, false], [true, false, false]);
    let own = event([false, false, true], [true, false, false]);
    assert_eq!(kept_read(&[kept, own]), KeptRead::Passed);
}

/// Any choice of what is counted.
fn any_counts() -> impl Strategy<Value = Counts> {
    any::<Counts>()
}

/// Any event at all.
fn any_event() -> impl Strategy<Value = HeldEvent> {
    (any::<Reads>(), any_counts()).prop_map(|(reads, counts)| event(reads, counts))
}

/// An event that the account did not read by any way.
fn unread_event() -> impl Strategy<Value = HeldEvent> {
    any_counts().prop_map(|counts| event(READS_NOTHING, counts))
}

/// An event that is the kept one, and may be known or the account's own too.
fn kept_event() -> impl Strategy<Value = HeldEvent> {
    any_event().prop_map(|event| HeldEvent {
        kept: true,
        ..event
    })
}

/// An event that is known, the account's own or both, and is not the kept one.
fn other_read_event() -> impl Strategy<Value = HeldEvent> {
    let reads = prop_oneof![
        Just([false, true, false]),
        Just([false, false, true]),
        Just([false, true, true]),
    ];
    (reads, any_counts()).prop_map(|(reads, counts)| event(reads, counts))
}

/// Events of which about one in ten is read, so that many may follow it.
fn events() -> impl Strategy<Value = Vec<HeldEvent>> {
    vec(
        prop_oneof![9 => unread_event(), 1 => any_event()],
        0..=2 * LONGEST_PART,
    )
}

/// Unread events only.
fn unread_events() -> impl Strategy<Value = Vec<HeldEvent>> {
    vec(unread_event(), 0..=LONGEST_PART)
}

/// The three lists one after the other.
fn joined(before: &[HeldEvent], middle: &[HeldEvent], after: &[HeldEvent]) -> Vec<HeldEvent> {
    [before, middle, after].concat()
}

/// The event with what it counts as moved on by one: a message now notifies.
fn turned(event: HeldEvent) -> HeldEvent {
    HeldEvent {
        message: event.mentions,
        notifies: event.message,
        mentions: event.notifies,
        ..event
    }
}

/// The numbers moved on in the same way.
fn turned_numbers(unread: UnreadAfter) -> UnreadAfter {
    UnreadAfter {
        messages: unread.mentions,
        notifications: unread.messages,
        mentions: unread.notifications,
    }
}

/// The answer with its numbers changed by the function.
fn with_numbers(read: KeptRead, change: fn(UnreadAfter) -> UnreadAfter) -> KeptRead {
    match read {
        KeptRead::Latest(unread) => KeptRead::Latest(change(unread)),
        KeptRead::Passed => KeptRead::Passed,
        KeptRead::NotHeld(unread) => KeptRead::NotHeld(change(unread)),
    }
}

proptest! {
    /// RR-14 to RR-16: longer lists agree with the reference.
    #[test]
    fn longer_lists_agree_with_the_reference(events in events()) {
        prop_assert_eq!(kept_read(&events), reference(&events));
    }

    /// RR-14 and RR-15: the kept read is the latest whatever is before it, and
    /// only what is after it is unread.
    #[test]
    fn a_kept_event_with_no_read_after_it_is_the_latest(
        before in vec(any_event(), 0..=LONGEST_PART),
        kept in kept_event(),
        after in unread_events(),
    ) {
        let events = joined(&before, &[kept], &after);
        prop_assert_eq!(kept_read(&events), KeptRead::Latest(count(&after)));
    }

    /// RR-14: another read that is later passes the kept one, held or not.
    #[test]
    fn another_read_that_is_later_passes_the_kept_one(
        before in vec(any_event(), 0..=LONGEST_PART),
        other in other_read_event(),
        after in unread_events(),
    ) {
        prop_assert_eq!(kept_read(&joined(&before, &[other], &after)), KeptRead::Passed);
    }

    /// RR-15: the numbers of a list without a read are those that the same list
    /// has after a kept event, since the event read is before them all.
    #[test]
    fn a_read_that_is_not_held_is_before_all(events in unread_events(), kept in kept_event()) {
        let KeptRead::NotHeld(unread) = kept_read(&events) else {
            return Err(TestCaseError::fail("no event is read, but one is held"));
        };
        prop_assert_eq!(kept_read(&joined(&[], &[kept], &events)), KeptRead::Latest(unread));
    }

    /// Reading 22: an event that is held twice counts at its last place, so a
    /// place before it may as well not be marked.
    #[test]
    fn an_event_held_twice_counts_at_its_last_place(
        before in vec(any_event(), 0..=LONGEST_PART),
        between in unread_events(),
        twice in prop_oneof![kept_event(), other_read_event()],
        after in unread_events(),
    ) {
        let both = joined(&joined(&before, &[twice], &between), &[twice], &after);
        let last = joined(&between, &[twice], &after);
        prop_assert_eq!(kept_read(&both), kept_read(&last));
    }

    /// Reading 22: an unread event that is held twice counts twice.
    #[test]
    fn an_unread_event_held_twice_counts_twice(
        kept in kept_event(),
        after in unread_events(),
    ) {
        let twice = joined(&[kept], &after, &after);
        let doubled = |unread: UnreadAfter| UnreadAfter {
            messages: 2 * unread.messages,
            notifications: 2 * unread.notifications,
            mentions: 2 * unread.mentions,
        };
        let once = kept_read(&joined(&[], &[kept], &after));
        prop_assert_eq!(kept_read(&twice), with_numbers(once, doubled));
    }

    /// RR-15: each number is counted by itself. Where the flags change places,
    /// the numbers change places too, and what is read stays.
    #[test]
    fn each_number_follows_its_own_flag(events in events()) {
        let moved: Vec<HeldEvent> = events.iter().copied().map(turned).collect();
        prop_assert_eq!(kept_read(&moved), with_numbers(kept_read(&events), turned_numbers));
    }

    /// RR-14 and reading 21: on a kept event the other two marks say nothing,
    /// and on another event it does not matter which of them it has.
    #[test]
    fn known_and_own_say_the_same(events in events()) {
        let same: Vec<HeldEvent> = events
            .iter()
            .map(|&event| {
                let other = !event.kept && is_read(event);
                HeldEvent { known: other, own: false, ..event }
            })
            .collect();
        prop_assert_eq!(kept_read(&same), kept_read(&events));
    }
}
