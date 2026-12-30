// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! When a message came in: which events of an answer of the server have a time
//! of arrival, which of those came while this device was connected all the
//! time since they were sent, and when a tooltip says "Received".
//!
//! Component 140 of [verification.md](../../../docs/verification.md),
//! properties TI-14 to TI-24 (D709 in
//! [architecture.md](../../../docs/architecture.md#decision-records)). Matrix
//! says only when a message was sent, so Kyubi notes when each one came. The
//! shell tells [`answered`] of every answer of the server, gives [`arrived`]
//! what a room's answer holds together with the room's record, keeps the record
//! that comes back, and hands [`reached`] of it to
//! [`row_times`](crate::message_times::row_times).
//!
//! "Received" is read as a fact about this computer. So nothing is made up: an
//! event of a first batch, of an answer that left something out, or of history
//! has no time (TI-18), and what the record says of an event stays as it is
//! (TI-19). An event that was sent before the connection began may have waited
//! for this device, so its arrival never decides whether it is late (TI-20).
//!
//! An event is the shell's hash of its ID, never the ID.
use std::collections::BTreeSet;

use vstd::prelude::*;
#[cfg(verus_only)]
use vstd::std_specs::btree::btree_set_wf;

verus! {

/// TI-14. How long the server's answers may pause while the connection still
/// counts as unbroken: 90 seconds, in milliseconds. The server answers a long
/// poll after 30 seconds.
pub const PAUSE_MS: u64 = 90_000;

/// TI-17. How many events the record of a room holds at most.
pub const KEPT: usize = 1_000;

/// TI-22. From how much on the time of arrival is said beside the time a
/// message was sent: a minute, in milliseconds.
pub const RECEIVED_MS: u64 = 60_000;

/// TI-14. The connection after an answer that came at `now`, where `link` was
/// the connection before it.
pub closed spec fn spec_answered(link: Option<Link>, now: u64) -> Link {
    match link {
        Some(Link { since, last }) if last <= now <= last + PAUSE_MS => Link { since, last: now },
        _ => Link { since: now, last: now },
    }
}

/// TI-14. The connection after answers that came at `times`, in this order.
pub closed spec fn spec_connection(times: Seq<u64>) -> Option<Link>
    decreases times.len(),
{
    if times.len() == 0 {
        None
    } else {
        Some(spec_answered(spec_connection(times.drop_last()), times.last()))
    }
}

/// TI-14, TI-20. Whether the answers came without a pause from the one at place
/// `from` until the last: each at most 90 seconds after the one before it, and
/// none before it.
///
/// It reads the times alone and nothing of the rule.
pub closed spec fn spec_unbroken(times: Seq<u64>, from: int) -> bool {
    &&& 0 <= from < times.len()
    &&& forall|i: int, j: int|
        #![trigger times[i], times[j]]
        from <= i && j == i + 1 && j < times.len() ==> 0 <= times[j] - times[i] <= 90_000
}

/// TI-15. Whether `event` stands in `record`.
pub closed spec fn spec_known(record: Seq<Known>, event: u64) -> bool {
    exists|k: int| 0 <= k < record.len() && (#[trigger] record[k]).event == event
}

/// TI-15. Whether the event at place `at` of an answer came as something new:
/// events of the room were known, the server left none out before those of the
/// answer, and neither it nor any after it in the answer was known.
pub closed spec fn spec_is_new(
    record: Seq<Known>,
    limited: bool,
    events: Seq<Event>,
    at: int,
) -> bool {
    &&& 0 < record.len()
    &&& !limited
    &&& forall|j: int| at <= j < events.len() ==> !spec_known(record, (#[trigger] events[j]).event)
}

/// TI-16. Whether this device was connected, by `link`, from when an event says
/// that it was sent.
pub closed spec fn spec_live(link: Link, sent: Option<u64>) -> bool {
    match sent {
        Some(sent) => link.since <= sent,
        None => false,
    }
}

/// TI-15, TI-16. What is noted of the event at place `at` of an answer, where
/// the record does not know it.
pub closed spec fn spec_noted(
    record: Seq<Known>,
    link: Link,
    limited: bool,
    events: Seq<Event>,
    at: int,
) -> Known {
    Known {
        event: events[at].event,
        came: if spec_is_new(record, limited, events, at) {
            Some(Came { at: link.last, live: spec_live(link, events[at].sent) })
        } else {
            None
        },
    }
}

/// TI-17. The record followed by what is noted of each event of the answer,
/// before an event that stands twice loses its later places.
pub closed spec fn spec_listed(
    record: Seq<Known>,
    link: Link,
    limited: bool,
    events: Seq<Event>,
) -> Seq<Known> {
    record + Seq::new(events.len(), |at: int| spec_noted(record, link, limited, events, at))
}

/// TI-17. `list` with the first place of each event only.
pub closed spec fn spec_once(list: Seq<Known>) -> Seq<Known>
    decreases list.len(),
{
    if list.len() == 0 {
        list
    } else {
        let before = spec_once(list.drop_last());
        if spec_known(list.drop_last(), list.last().event) {
            before
        } else {
            before.push(list.last())
        }
    }
}

/// TI-17. The last [`KEPT`] of `list`, and all of a shorter one.
pub closed spec fn spec_newest(list: Seq<Known>) -> Seq<Known> {
    if list.len() <= KEPT {
        list
    } else {
        list.skip(list.len() - KEPT)
    }
}

/// TI-15 to TI-19. The record of a room after an answer.
pub closed spec fn spec_arrived(
    record: Seq<Known>,
    link: Link,
    limited: bool,
    events: Seq<Event>,
) -> Seq<Known> {
    spec_newest(spec_once(spec_listed(record, link, limited, events)))
}

/// TI-19. The record of a room after several answers.
pub closed spec fn spec_after(record: Seq<Known>, answers: Seq<Answer>) -> Seq<Known>
    decreases answers.len(),
{
    if answers.len() == 0 {
        record
    } else {
        let Answer { link, limited, events } = answers.last();
        spec_arrived(spec_after(record, answers.drop_last()), link, limited, events)
    }
}

/// TI-17, TI-19. Whether the entry at place `at` of `list` is the first of its
/// event.
pub closed spec fn spec_first(list: Seq<Known>, at: int) -> bool {
    &&& 0 <= at < list.len()
    &&& forall|j: int| 0 <= j < at ==> (#[trigger] list[j]).event != list[at].event
}

/// TI-15. Whether the event at place `at` of an answer is one the record does
/// not know, at its first place in the answer.
///
/// It reads what came in and nothing of the rule.
pub closed spec fn spec_unknown(record: Seq<Known>, events: Seq<Event>, at: int) -> bool {
    &&& 0 <= at < events.len()
    &&& forall|j: int| 0 <= j < at ==> (#[trigger] events[j]).event != events[at].event
    &&& forall|k: int| 0 <= k < record.len() ==> (#[trigger] record[k]).event != events[at].event
}

/// TI-22. Whether the time of arrival `at` is said beside the time a message
/// was sent.
pub closed spec fn spec_says_received(sent: Option<u64>, at: u64) -> bool {
    match sent {
        Some(sent) => sent + RECEIVED_MS <= at || at + RECEIVED_MS <= sent,
        None => false,
    }
}

/// TI-23. The time of arrival that decides whether a message is late.
pub closed spec fn spec_reached(came: Option<Came>) -> Option<u64> {
    match came {
        Some(Came { at, live: true }) => Some(at),
        _ => None,
    }
}

/// Since when the server's answers have come without a pause, by this device's
/// wall clock, in milliseconds since the epoch.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Link {
    /// When the first of them came.
    pub since: u64,
    /// When the last of them came.
    pub last: u64,
}

/// When an event came in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Came {
    /// By this device's clock, in milliseconds since the epoch.
    pub at: u64,
    /// Whether this device was connected from when the event says that it was
    /// sent. Otherwise it may have waited for this device.
    pub live: bool,
}

/// An event the record of a room holds.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Known {
    /// The shell's hash of its ID.
    pub event: u64,
    /// When it came in, where it came as something new.
    pub came: Option<Came>,
}

/// An event of an answer of the server.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Event {
    /// The shell's hash of its ID.
    pub event: u64,
    /// When it was sent, if that is known, in milliseconds since the epoch. The
    /// sender's server says so.
    pub sent: Option<u64>,
}

/// An answer of the server for one room, in a specification.
pub ghost struct Answer {
    /// The connection, this answer included.
    pub link: Link,
    /// Whether the server left events out before those it sent.
    pub limited: bool,
    /// The events of the room's timeline, in order.
    pub events: Seq<Event>,
}

/// The connection after an answer of the server that came at `now`, from that
/// before it, or `None` for the first. The shell calls it for every answer, also
/// for one that holds nothing.
///
/// - TI-14: it began when it did before, where the last answer came at most 90
///   seconds earlier and not later than `now`; otherwise it begins now.
/// - TI-24: the function has no precondition and never panics.
pub fn answered(link: Option<Link>, now: u64) -> (after: Link)
    ensures
        after == spec_answered(link, now),
        after.last == now,
        // TI-14. In literal terms.
        link is None ==> after.since == now,
        link is Some && 0 <= now - link->0.last <= 90_000 ==> after.since == link->0.since,
        link is Some && !(0 <= now - link->0.last <= 90_000) ==> after.since == now,
{
    let since = match link {
        Some(before) if before.last <= now && now - before.last <= PAUSE_MS => before.since,
        _ => now,
    };
    Link { since, last: now }
}

/// The record of a room after an answer of the server for it, from the record
/// before it, which is empty where there is none. `link` is the connection with
/// this answer, `limited` says whether the server left events out before
/// `events`, which stand in the order of the timeline.
///
/// The shell asks once for each room of an answer, with up to a thousand known
/// events and usually fewer than twenty new ones. The time it takes may grow
/// with the one times the other, and must not grow with the square of the
/// record. Verus does not check that; a change to the body keeps it.
///
/// - TI-15: an event the record does not know has a time of arrival exactly
///   when the record knows some event, the server left nothing out, and no known
///   event stands after it in the answer. The time is that of the answer.
/// - TI-16: it came live exactly when its time of sending is known and does not
///   lie before the connection began.
/// - TI-17: the new record is the old one with the new events after it, each
///   event once, at its first place. Of more than a thousand only the last
///   thousand stay, so none is lost while one before it stays.
/// - TI-18: an event of a first batch, of an answer with a gap before it, or of
///   history has no time.
/// - TI-19: an event the record knows keeps what is noted of it.
/// - TI-20: an event that was sent before the connection began never came live.
/// - TI-21: an event that the record has lost and that comes again has no time
///   where a known one stands after it in the answer.
/// - TI-24: the function has no precondition and never panics, whatever the
///   record holds.
pub fn arrived(record: &[Known], link: Link, limited: bool, events: &[Event]) -> (after: Vec<Known>)
    ensures
        after@ == spec_arrived(record@, link, limited, events@),
        // TI-17. Each event once, and at most a thousand.
        after@.len() <= 1_000,
        forall|a: int, b: int|
            #![trigger after@[a], after@[b]]
            0 <= a < b < after@.len() ==> after@[a].event != after@[b].event,
        // TI-17. None is missing that was known or came, unless the record is
        // full.
        after@.len() < 1_000 ==> forall|i: int|
            0 <= i < record@.len() ==> spec_known(after@, (#[trigger] record@[i]).event),
        after@.len() < 1_000 ==> forall|i: int|
            0 <= i < events@.len() ==> spec_known(after@, (#[trigger] events@[i]).event),
        // TI-19. A known event keeps what is noted of it.
        forall|k: int, i: int|
            #![trigger after@[k], record@[i]]
            0 <= k < after@.len() && spec_first(record@, i) && after@[k].event == record@[i].event
                ==> after@[k].came == record@[i].came,
        // TI-17. And nothing else stands there but what came now.
        forall|k: int|
            0 <= k < after@.len() ==> spec_known(record@, (#[trigger] after@[k]).event) || exists|
                i: int,
            |
                #![trigger events@[i]]
                spec_unknown(record@, events@, i) && events@[i].event == after@[k].event,
        // TI-18. A first batch, or a gap: no time for anything that came.
        record@.len() == 0 || limited ==> forall|k: int, i: int|
            #![trigger after@[k], events@[i]]
            0 <= k < after@.len() && spec_unknown(record@, events@, i) && events@[i].event
                == after@[k].event ==> after@[k].came is None,
        // TI-18, TI-21. Something known stands after it, so it is history: no
        // time.
        forall|k: int, i: int, j: int, h: int|
            #![trigger after@[k], events@[i], events@[j], record@[h]]
            0 <= k < after@.len() && spec_unknown(record@, events@, i) && events@[i].event
                == after@[k].event && i < j < events@.len() && 0 <= h < record@.len()
                && events@[j].event == record@[h].event ==> after@[k].came is None,
        // TI-15, TI-16, TI-20. Every other has the time of the answer, and came
        // live unless it was sent before the connection began or nobody knows.
        record@.len() > 0 && !limited ==> forall|k: int, i: int|
            #![trigger after@[k], events@[i]]
            0 <= k < after@.len() && spec_unknown(record@, events@, i) && events@[i].event
                == after@[k].event && (forall|j: int, h: int|
                #![trigger events@[j], record@[h]]
                i < j < events@.len() && 0 <= h < record@.len() ==> events@[j].event
                    != record@[h].event) ==> {
                &&& after@[k].came is Some
                &&& after@[k].came->0.at == link.last
                &&& events@[i].sent is None ==> !after@[k].came->0.live
                &&& events@[i].sent is Some && events@[i].sent->0 < link.since
                    ==> !after@[k].came->0.live
                &&& events@[i].sent is Some && events@[i].sent->0 >= link.since
                    ==> after@[k].came->0.live
            },
{
    let ghost listed = spec_listed(record@, link, limited, events@);
    let mut known: BTreeSet<u64> = BTreeSet::new();
    let mut after: Vec<Known> = Vec::new();
    proof {
        assert(listed.take(0) =~= Seq::empty());
    }
    let mut n = 0;
    while n < record.len()
        invariant
            n <= record.len(),
            listed == spec_listed(record@, link, limited, events@),
            spec_so_far(listed, n as int, after@, known),
        decreases record.len() - n,
    {
        proof {
            lemma_one_more(listed, n as int);
        }
        if known.insert(record[n].event) {
            after.push(record[n]);
        }
        n += 1;
    }
    proof {
        assert(listed.take(record.len() as int) =~= record@);
    }
    // From here on, no event of the answer is known.
    let mut new = events.len();
    while new > 0 && !known.contains(&events[new - 1].event)
        invariant
            new <= events.len(),
            spec_so_far(listed, record.len() as int, after@, known),
            listed.take(record.len() as int) == record@,
            forall|j: int|
                new <= j < events.len() ==> !spec_known(record@, (#[trigger] events@[j]).event),
        ensures
            new <= events.len(),
            forall|j: int|
                new <= j < events.len() ==> !spec_known(record@, (#[trigger] events@[j]).event),
            new > 0 ==> spec_known(record@, events@[new - 1].event),
        decreases new,
    {
        new -= 1;
    }
    let told = !record.is_empty() && !limited;
    let mut at = 0;
    while at < events.len()
        invariant
            at <= events.len(),
            record.len() + events.len() == listed.len(),
            listed == spec_listed(record@, link, limited, events@),
            spec_so_far(listed, record.len() + at, after@, known),
            told == (record.len() > 0 && !limited),
            new <= events.len(),
            forall|j: int|
                new <= j < events.len() ==> !spec_known(record@, (#[trigger] events@[j]).event),
            new > 0 ==> spec_known(record@, events@[new - 1].event),
        decreases events.len() - at,
    {
        let event = events[at];
        proof {
            lemma_one_more(listed, record.len() + at);
            assert(listed[record.len() + at] == spec_noted(
                record@,
                link,
                limited,
                events@,
                at as int,
            ));
            assert(spec_is_new(record@, limited, events@, at as int) == (told && at >= new));
        }
        if known.insert(event.event) {
            let came = if told && at >= new {
                let live = match event.sent {
                    Some(sent) => link.since <= sent,
                    None => false,
                };
                Some(Came { at: link.last, live })
            } else {
                None
            };
            after.push(Known { event: event.event, came });
        }
        at += 1;
    }
    proof {
        assert(listed.take(listed.len() as int) =~= listed);
    }
    if after.len() > KEPT {
        let gone = after.len() - KEPT;
        after = after.split_off(gone);
    }
    proof {
        assert(after@ =~= spec_arrived(record@, link, limited, events@));
        lemma_what_arrived(record@, link, limited, events@);
    }
    after
}

/// Whether the tooltip of a message's time says when it came in too, `at`,
/// beside when it was sent.
///
/// - TI-22: it does exactly when the time of sending is known and the two are a
///   minute or more apart, whichever is the earlier.
/// - TI-24: the function has no precondition and never panics.
pub fn says_received(sent: Option<u64>, at: u64) -> (yes: bool)
    ensures
        yes == spec_says_received(sent, at),
        // TI-22. In literal terms.
        sent is None ==> !yes,
        sent is Some && -60_000 < at - sent->0 < 60_000 ==> !yes,
        sent is Some && (at - sent->0 >= 60_000 || at - sent->0 <= -60_000) ==> yes,
{
    match sent {
        Some(sent) if sent <= at => at - sent >= RECEIVED_MS,
        Some(sent) => sent - at >= RECEIVED_MS,
        None => false,
    }
}

/// The time of arrival to give to
/// [`row_times`](crate::message_times::row_times) for an event, from what the
/// record says of it. Where there is one, it alone decides whether the message
/// is late.
///
/// - TI-23: it is the noted time where the event came live, and none otherwise.
/// - TI-24: the function has no precondition and never panics.
pub fn reached(came: Option<Came>) -> (at: Option<u64>)
    ensures
        at == spec_reached(came),
        // TI-23. In literal terms.
        at is Some <==> came is Some && came->0.live,
        at is Some ==> at->0 == came->0.at,
{
    match came {
        Some(Came { at, live: true }) => Some(at),
        _ => None,
    }
}

/// What [`arrived`] holds after the first `n` entries of `listed`: each event
/// once, and which there were.
spec fn spec_so_far(listed: Seq<Known>, n: int, once: Seq<Known>, known: BTreeSet<u64>) -> bool {
    &&& btree_set_wf(&known)
    &&& once == spec_once(listed.take(n))
    &&& forall|event: u64| #[trigger] known@.contains(event) <==> spec_known(listed.take(n), event)
}

/// One entry more: what [`spec_once`] and [`spec_known`] say of it.
proof fn lemma_one_more(list: Seq<Known>, n: int)
    requires
        0 <= n < list.len(),
    ensures
        spec_once(list.take(n + 1)) == if spec_known(list.take(n), list[n].event) {
            spec_once(list.take(n))
        } else {
            spec_once(list.take(n)).push(list[n])
        },
        forall|event: u64| #[trigger]
            spec_known(list.take(n + 1), event) <==> spec_known(list.take(n), event)
                || list[n].event == event,
{
    let less = list.take(n);
    let more = list.take(n + 1);
    assert(more.drop_last() =~= less);
    assert forall|event: u64| #[trigger]
        spec_known(more, event) == (spec_known(less, event) || list[n].event == event) by {
        if spec_known(less, event) {
            let k = choose|k: int| 0 <= k < less.len() && (#[trigger] less[k]).event == event;
            assert(more[k].event == event);
        }
        if list[n].event == event {
            assert(more[n].event == event);
        }
        if spec_known(more, event) {
            let k = choose|k: int| 0 <= k < more.len() && (#[trigger] more[k]).event == event;
            if k < n {
                assert(less[k].event == event);
            }
        }
    }
}

/// The literal clauses of [`arrived`], from [`spec_arrived`].
proof fn lemma_what_arrived(record: Seq<Known>, link: Link, limited: bool, events: Seq<Event>)
    ensures
        ({
            let after = spec_arrived(record, link, limited, events);
            &&& after.len() <= 1_000
            &&& forall|a: int, b: int|
                #![trigger after[a], after[b]]
                0 <= a < b < after.len() ==> after[a].event != after[b].event
            &&& after.len() < 1_000 ==> forall|i: int|
                0 <= i < record.len() ==> spec_known(after, (#[trigger] record[i]).event)
            &&& after.len() < 1_000 ==> forall|i: int|
                0 <= i < events.len() ==> spec_known(after, (#[trigger] events[i]).event)
            &&& forall|k: int, i: int|
                #![trigger after[k], record[i]]
                0 <= k < after.len() && spec_first(record, i) && after[k].event == record[i].event
                    ==> after[k].came == record[i].came
            &&& forall|k: int|
                0 <= k < after.len() ==> spec_known(record, (#[trigger] after[k]).event) || exists|
                    i: int,
                |
                    #![trigger events[i]]
                    spec_unknown(record, events, i) && events[i].event == after[k].event
            &&& forall|k: int, i: int|
                #![trigger after[k], events[i]]
                0 <= k < after.len() && spec_unknown(record, events, i) && events[i].event
                    == after[k].event ==> after[k] == spec_noted(record, link, limited, events, i)
        }),
{
    let listed = spec_listed(record, link, limited, events);
    let after = spec_arrived(record, link, limited, events);
    lemma_arrived(record, link, limited, events);
    lemma_each_once(record, link, limited, events);
    if after.len() < 1_000 {
        assert forall|p: int| 0 <= p < listed.len() implies spec_known(
            after,
            (#[trigger] listed[p]).event,
        ) by {
            let first = lemma_first(listed, p);
            let places = spec_places(listed);
            let k = choose|k: int| 0 <= k < places.len() && places[k] == first;
            assert(after[k] == listed[first]);
        }
        assert forall|i: int| 0 <= i < record.len() implies spec_known(
            after,
            (#[trigger] record[i]).event,
        ) by {
            assert(listed[i] == record[i]);
        }
        assert forall|i: int| 0 <= i < events.len() implies spec_known(
            after,
            (#[trigger] events[i]).event,
        ) by {
            assert(listed[record.len() + i].event == events[i].event);
        }
    }
    assert forall|k: int, i: int|
        #![trigger after[k], record[i]]
        0 <= k < after.len() && spec_first(record, i) && after[k].event
            == record[i].event implies after[k].came == record[i].came by {
        lemma_kept(record, link, limited, events, i, k);
    }
    assert forall|k: int| 0 <= k < after.len() implies spec_known(
        record,
        (#[trigger] after[k]).event,
    ) || exists|i: int|
        #![trigger events[i]]
        spec_unknown(record, events, i) && events[i].event == after[k].event by {
        let place = lemma_entry(record, link, limited, events, k);
        if place < record.len() {
            assert(record[place].event == after[k].event);
        } else if !spec_known(record, after[k].event) {
            let i = place - record.len();
            assert forall|j: int| 0 <= j < i implies (#[trigger] events[j]).event
                != events[i].event by {
                assert(listed[record.len() + j].event == events[j].event);
            }
            assert(spec_unknown(record, events, i));
        }
    }
    assert forall|k: int, i: int|
        #![trigger after[k], events[i]]
        0 <= k < after.len() && spec_unknown(record, events, i) && events[i].event
            == after[k].event implies after[k] == spec_noted(record, link, limited, events, i) by {
        let place = lemma_entry(record, link, limited, events, k);
        if place < record.len() {
            assert(record[place].event == events[i].event);
        }
        let other = place - record.len();
        assert(listed[record.len() + i].event == events[i].event);
        if other < i {
            assert(events[other].event == events[i].event);
        }
        if i < other {
            assert(listed[record.len() + i].event != listed[place].event);
        }
    }
}

/// The places in `list` of the entries of [`spec_once`].
spec fn spec_places(list: Seq<Known>) -> Seq<int>
    decreases list.len(),
{
    if list.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_places(list.drop_last());
        if spec_known(list.drop_last(), list.last().event) {
            before
        } else {
            before.push(list.len() - 1)
        }
    }
}

/// [`spec_once`] holds the first place of each event, in the order of the list.
proof fn lemma_once(list: Seq<Known>)
    ensures
        spec_once(list).len() == spec_places(list).len() <= list.len(),
        forall|k: int|
            #![trigger spec_places(list)[k]]
            #![trigger spec_once(list)[k]]
            0 <= k < spec_places(list).len() ==> spec_first(list, spec_places(list)[k])
                && spec_once(list)[k] == list[spec_places(list)[k]],
        forall|a: int, b: int|
            #![trigger spec_places(list)[a], spec_places(list)[b]]
            0 <= a < b < spec_places(list).len() ==> spec_places(list)[a] < spec_places(list)[b],
        forall|p: int| #[trigger] spec_first(list, p) ==> spec_places(list).contains(p),
    decreases list.len(),
{
    if list.len() > 0 {
        let prev = list.drop_last();
        lemma_once(prev);
        assert forall|p: int| 0 <= p < prev.len() implies #[trigger] spec_first(list, p)
            == spec_first(prev, p) by {
            assert forall|j: int|
                #![trigger prev[j]]
                #![trigger list[j]]
                0 <= j < prev.len() implies prev[j] == list[j] by {}
        }
        assert(spec_first(list, prev.len() as int) == !spec_known(prev, list.last().event)) by {
            assert forall|j: int|
                #![trigger prev[j]]
                #![trigger list[j]]
                0 <= j < prev.len() implies prev[j] == list[j] by {}
        }
        assert forall|p: int| #[trigger] spec_first(list, p) implies spec_places(list).contains(
            p,
        ) by {
            if p < prev.len() {
                assert(spec_first(prev, p));
                let k = spec_places(prev).index_of(p);
                assert(spec_places(list)[k] == p);
            } else {
                assert(spec_places(list)[spec_places(list).len() - 1] == p);
            }
        }
    }
}

/// A list that holds each event once stays as it is.
proof fn lemma_once_of_different(list: Seq<Known>)
    requires
        forall|a: int, b: int|
            #![trigger list[a], list[b]]
            0 <= a < b < list.len() ==> list[a].event != list[b].event,
    ensures
        spec_once(list) == list,
    decreases list.len(),
{
    if list.len() > 0 {
        let prev = list.drop_last();
        lemma_once_of_different(prev);
        assert(spec_once(list) =~= list);
    } else {
        assert(spec_once(list) =~= list);
    }
}

/// Every event of a list stands first at some place.
proof fn lemma_first(list: Seq<Known>, at: int) -> (first: int)
    requires
        0 <= at < list.len(),
    ensures
        0 <= first <= at,
        spec_first(list, first),
        list[first].event == list[at].event,
    decreases at,
{
    if spec_first(list, at) {
        at
    } else {
        let j = choose|j: int| 0 <= j < at && (#[trigger] list[j]).event == list[at].event;
        lemma_first(list, j)
    }
}

/// What the record after an answer holds: the last thousand first places of what
/// [`spec_listed`] lists.
proof fn lemma_arrived(record: Seq<Known>, link: Link, limited: bool, events: Seq<Event>)
    ensures
        ({
            let listed = spec_listed(record, link, limited, events);
            let after = spec_arrived(record, link, limited, events);
            let places = spec_places(listed);
            let gone = places.len() - after.len();
            &&& listed.len() == record.len() + events.len()
            &&& forall|i: int| 0 <= i < record.len() ==> #[trigger] listed[i] == record[i]
            &&& forall|i: int|
                #![trigger events[i]]
                0 <= i < events.len() ==> listed[record.len() + i] == spec_noted(
                    record,
                    link,
                    limited,
                    events,
                    i,
                )
            &&& 0 <= gone
            &&& after.len() <= KEPT
            &&& gone > 0 ==> after.len() == KEPT
            &&& forall|k: int|
                0 <= k < after.len() ==> #[trigger] after[k] == listed[places[k + gone]]
                    && spec_first(listed, places[k + gone])
            &&& forall|p: int| #[trigger]
                spec_first(listed, p) ==> exists|k: int| 0 <= k < places.len() && places[k] == p
        }),
{
    lemma_once(spec_listed(record, link, limited, events));
}

/// The record after an answer holds each event once.
proof fn lemma_each_once(record: Seq<Known>, link: Link, limited: bool, events: Seq<Event>)
    ensures
        ({
            let after = spec_arrived(record, link, limited, events);
            forall|a: int, b: int|
                #![trigger after[a], after[b]]
                0 <= a < b < after.len() ==> after[a].event != after[b].event
        }),
{
    lemma_arrived(record, link, limited, events);
    lemma_once(spec_listed(record, link, limited, events));
}

/// Of the first places of two events, the later one stays where the earlier
/// does, behind it.
proof fn lemma_later_stays(list: Seq<Known>, early: int, late: int, at: int)
    requires
        spec_first(list, early),
        spec_first(list, late),
        early < late,
        0 <= at < spec_newest(spec_once(list)).len(),
        spec_newest(spec_once(list))[at].event == list[early].event,
    ensures
        exists|k: int|
            #![trigger spec_newest(spec_once(list))[k]]
            at < k < spec_newest(spec_once(list)).len() && spec_newest(spec_once(list))[k]
                == list[late],
{
    lemma_once(list);
    let places = spec_places(list);
    let gone = places.len() - spec_newest(spec_once(list)).len();
    let place = places[at + gone];
    if place < early {
        assert(list[place].event != list[early].event);
    }
    if early < place {
        assert(list[early].event != list[place].event);
    }
    let k = places.index_of(late);
    assert(places[k] == late);
    if k < at + gone {
        assert(places[k] < places[at + gone]);
    }
    assert(spec_newest(spec_once(list))[k - gone] == list[late]);
}

/// Where an entry of the record after an answer comes from.
proof fn lemma_entry(
    record: Seq<Known>,
    link: Link,
    limited: bool,
    events: Seq<Event>,
    at: int,
) -> (place: int)
    requires
        0 <= at < spec_arrived(record, link, limited, events).len(),
    ensures
        ({
            let listed = spec_listed(record, link, limited, events);
            let entry = spec_arrived(record, link, limited, events)[at];
            &&& spec_first(listed, place)
            &&& listed[place] == entry
            &&& place < record.len() ==> entry == record[place]
            &&& place >= record.len() ==> entry == spec_noted(
                record,
                link,
                limited,
                events,
                place - record.len(),
            )
        }),
{
    let listed = spec_listed(record, link, limited, events);
    lemma_once(listed);
    let places = spec_places(listed);
    places[at + places.len() - spec_arrived(record, link, limited, events).len()]
}

/// An event the record knows keeps what is noted of it, over one answer.
proof fn lemma_kept(
    record: Seq<Known>,
    link: Link,
    limited: bool,
    events: Seq<Event>,
    first: int,
    at: int,
)
    requires
        spec_first(record, first),
        0 <= at < spec_arrived(record, link, limited, events).len(),
        spec_arrived(record, link, limited, events)[at].event == record[first].event,
    ensures
        spec_arrived(record, link, limited, events)[at] == record[first],
{
    hide(spec_arrived);
    hide(spec_noted);
    let place = lemma_entry(record, link, limited, events, at);
    let listed = spec_listed(record, link, limited, events);
    assert(listed[first] == record[first]);
    if place < first {
        assert(record[place].event != record[first].event);
    }
}

/// An event the record does not know has no time where the server left something
/// out or a known one stands after it.
proof fn lemma_no_time(
    record: Seq<Known>,
    link: Link,
    limited: bool,
    events: Seq<Event>,
    place: int,
    at: int,
)
    requires
        0 <= place < events.len(),
        !spec_known(record, events[place].event),
        limited || exists|j: int|
            place < j < events.len() && spec_known(record, (#[trigger] events[j]).event),
        0 <= at < spec_arrived(record, link, limited, events).len(),
        spec_arrived(record, link, limited, events)[at].event == events[place].event,
    ensures
        spec_arrived(record, link, limited, events)[at].came is None,
{
    hide(spec_arrived);
    let from = lemma_entry(record, link, limited, events, at);
    let listed = spec_listed(record, link, limited, events);
    assert(listed[record.len() + place].event == events[place].event);
    if from < record.len() {
        assert(record[from].event == events[place].event);
    } else {
        assert(!spec_is_new(record, limited, events, from - record.len()));
    }
}

/// Once an event is lost, the record is full, and it stays full.
proof fn lemma_full(record: Seq<Known>, answers: Seq<Answer>, event: u64)
    requires
        spec_known(record, event),
        !spec_known(spec_after(record, answers), event),
    ensures
        spec_after(record, answers).len() == KEPT,
    decreases answers.len(),
{
    if answers.len() > 0 {
        let prev = answers.drop_last();
        let before = spec_after(record, prev);
        let Answer { link, limited, events } = answers.last();
        let listed = spec_listed(before, link, limited, events);
        let places = spec_places(listed);
        lemma_arrived(before, link, limited, events);
        if spec_known(before, event) {
            let k = choose|k: int| 0 <= k < before.len() && (#[trigger] before[k]).event == event;
            assert(listed[k] == before[k]);
            let p = lemma_first(listed, k);
            let n = choose|n: int| 0 <= n < places.len() && places[n] == p;
            let gone = places.len() - spec_after(record, answers).len();
            if gone <= 0 {
                assert(spec_after(record, answers)[n].event == event);
            }
        } else {
            lemma_full(record, prev, event);
            let Answer { link: l, limited: g, events: e } = prev.last();
            assert(prev.len() > 0);
            lemma_each_once(spec_after(record, prev.drop_last()), l, g, e);
            assert forall|i: int| 0 <= i < KEPT implies #[trigger] spec_places(listed).contains(
                i,
            ) by {
                assert forall|j: int| 0 <= j < i implies (#[trigger] listed[j]).event
                    != listed[i].event by {
                    assert(listed[j] == before[j] && listed[i] == before[i]);
                }
                assert(spec_first(listed, i));
            }
            lemma_at_least(places, KEPT as int);
        }
    }
}

/// Without a pause, no answer came before an earlier one.
proof fn lemma_rising(times: Seq<u64>, from: int, to: int)
    requires
        spec_unbroken(times, from),
        from <= to < times.len(),
    ensures
        times[from] <= times[to],
    decreases to - from,
{
    if from < to {
        lemma_rising(times, from, to - 1);
        assert(0 <= times[to] - times[to - 1] <= 90_000);
    }
}

/// A list of numbers that holds 0 to `n - 1` has at least `n` of them.
proof fn lemma_at_least(places: Seq<int>, n: int)
    requires
        0 <= n,
        forall|i: int| 0 <= i < n ==> #[trigger] places.contains(i),
    ensures
        n <= places.len(),
{
    let all = vstd::set_lib::set_int_range(0, n);
    vstd::set_lib::lemma_int_range(0, n);
    places.lemma_cardinality_of_set();
    assert(all.subset_of(places.to_set()));
    vstd::set_lib::lemma_len_subset(all, places.to_set());
}

/// TI-14, in values: the ends of the 90 seconds, a clock set back, and the ends
/// of the clock.
pub proof fn lemma_ti14_the_connection_in_values()
    ensures
        spec_answered(None, 500_000) == (Link { since: 500_000, last: 500_000 }),
        // Kept: at once, and to the last millisecond.
        spec_answered(Some(Link { since: 100_000, last: 500_000 }), 500_000) == (Link {
            since: 100_000,
            last: 500_000,
        }),
        spec_answered(Some(Link { since: 100_000, last: 500_000 }), 530_000) == (Link {
            since: 100_000,
            last: 530_000,
        }),
        spec_answered(Some(Link { since: 100_000, last: 500_000 }), 590_000) == (Link {
            since: 100_000,
            last: 590_000,
        }),
        // Broken: a pause of more, as after a sleep, and a clock set back.
        spec_answered(Some(Link { since: 100_000, last: 500_000 }), 590_001) == (Link {
            since: 590_001,
            last: 590_001,
        }),
        spec_answered(Some(Link { since: 100_000, last: 500_000 }), 499_999) == (Link {
            since: 499_999,
            last: 499_999,
        }),
        // The ends of the clock.
        spec_answered(Some(Link { since: 0, last: u64::MAX }), u64::MAX) == (Link {
            since: 0,
            last: u64::MAX,
        }),
        spec_answered(Some(Link { since: 7, last: u64::MAX }), 0) == (Link { since: 0, last: 0 }),
{
}

/// TI-14, over any number of answers: the connection began with an answer from
/// which on none came late, and that one is the first or came after a pause or
/// a clock set back. The last is the last.
pub proof fn lemma_ti14_since_when_without_a_pause(times: Seq<u64>)
    requires
        times.len() > 0,
    ensures
        spec_connection(times) is Some,
        spec_connection(times)->0.last == times.last(),
        spec_connection(times)->0.since <= times.last(),
        exists|from: int| #[trigger]
            spec_unbroken(times, from) && spec_connection(times)->0.since == times[from] && (from
                == 0 || !(0 <= times[from] - times[from - 1] <= 90_000)),
    decreases times.len(),
{
    let before = times.drop_last();
    if before.len() == 0 {
        assert(spec_unbroken(times, 0));
    } else {
        lemma_ti14_since_when_without_a_pause(before);
        let end = times.len() - 1;
        if 0 <= times[end] - times[end - 1] <= 90_000 {
            let from = choose|from: int| #[trigger]
                spec_unbroken(before, from) && spec_connection(before)->0.since == before[from] && (
                from == 0 || !(0 <= before[from] - before[from - 1] <= 90_000));
            assert forall|i: int, j: int|
                #![trigger times[i], times[j]]
                from <= i && j == i + 1 && j < times.len() implies 0 <= times[j] - times[i]
                <= 90_000 by {
                if j < end {
                    assert(before[i] == times[i] && before[j] == times[j]);
                }
            }
            assert(spec_unbroken(times, from));
        } else {
            assert(spec_unbroken(times, end));
        }
    }
}

/// TI-16, in values: from the millisecond the connection began, also where the
/// sender's clock is ahead of this device's, and never where the time of
/// sending is not known.
pub proof fn lemma_ti16_live_in_values(last: u64)
    ensures
        !spec_live(Link { since: 700_000, last }, Some(699_999)),
        spec_live(Link { since: 700_000, last }, Some(700_000)),
        spec_live(Link { since: 700_000, last }, Some(u64::MAX)),
        !spec_live(Link { since: 700_000, last }, Some(0)),
        !spec_live(Link { since: 700_000, last }, None),
        !spec_live(Link { since: 0, last }, None),
{
}

/// TI-15 to TI-19, in values: six answers for a room. A first batch; two new
/// messages, one sent before the connection began; a gap; history before a
/// known message and a new one after it; one new message named twice; and a new
/// one before a known one.
pub proof fn lemma_ti15_a_room_in_values()
    ensures
        ({
            let none = |event: u64| Known { event, came: None };
            let at = |event: u64, at: u64, live: bool|
                Known { event, came: Some(Came { at, live }) };
            let said = |event: u64, sent: u64| Event { event, sent: Some(sent) };
            let link = |last: u64| Link { since: 5_000, last };
            // A room without a record.
            &&& spec_arrived(seq![], link(6_000), false, seq![said(11, 5_500), said(12, 5_600)])
                == seq![none(11), none(12)]
            // Something new.
            &&& spec_arrived(
                seq![none(11), none(12)],
                link(9_000),
                false,
                seq![said(13, 4_999), said(14, 8_000)],
            ) == seq![
                none(11),
                none(12),
                at(13, 9_000, false),
                at(14, 9_000, true),
            ]
            // The server left something out.
            &&& spec_arrived(seq![at(14, 9_000, true)], link(9_100), true, seq![said(18, 9_050)])
                == seq![
                at(14, 9_000, true),
                none(18),
            ]
            // History, a known message, and a new one.
            &&& spec_arrived(
                seq![at(14, 9_000, true), none(18)],
                link(9_500),
                false,
                seq![said(17, 9_040), said(18, 9_050), said(19, 9_400)],
            ) == seq![
                at(14, 9_000, true),
                none(18),
                none(17),
                at(19, 9_500, true),
            ]
            // The same event twice, once with another time, and a known one last.
            &&& spec_arrived(
                seq![none(18)],
                link(9_900),
                false,
                seq![said(20, 4_000), said(20, 9_800)],
            ) == seq![none(18), at(20, 9_900, false)]
            &&& spec_arrived(
                seq![none(18)],
                link(9_900),
                false,
                seq![said(20, 9_800), said(18, 9_050)],
            ) == seq![none(18), none(20)]
        }),
{
    reveal_with_fuel(spec_once, 7);
}

/// TI-17, over any record and answer: of two events, where the earlier one
/// stays the later one does too, and stands after it. An event's place is its
/// first in the old record followed by the answer.
pub proof fn lemma_ti17_the_newest_stay(
    record: Seq<Known>,
    link: Link,
    limited: bool,
    events: Seq<Event>,
    early: int,
    late: int,
    at: int,
)
    requires
        ({
            let listed = record.map_values(|known: Known| known.event) + events.map_values(
                |event: Event| event.event,
            );
            &&& 0 <= early < late < listed.len()
            &&& !listed.take(late).contains(listed[late])
            &&& !listed.take(early).contains(listed[early])
            &&& 0 <= at < spec_arrived(record, link, limited, events).len()
            &&& spec_arrived(record, link, limited, events)[at].event == listed[early]
        }),
    ensures
        ({
            let listed = record.map_values(|known: Known| known.event) + events.map_values(
                |event: Event| event.event,
            );
            exists|k: int|
                #![trigger spec_arrived(record, link, limited, events)[k]]
                at < k < spec_arrived(record, link, limited, events).len() && spec_arrived(
                    record,
                    link,
                    limited,
                    events,
                )[k].event == listed[late]
        }),
{
    hide(spec_noted);
    let names = record.map_values(|known: Known| known.event) + events.map_values(
        |event: Event| event.event,
    );
    let listed = spec_listed(record, link, limited, events);
    assert forall|i: int| 0 <= i < names.len() implies (#[trigger] listed[i]).event == names[i] by {
        reveal(spec_noted);
        if i < record.len() {
            assert(listed[i] == record[i]);
        }
    }
    assert forall|p: int|
        0 <= p < names.len() && !names.take(p).contains(names[p]) implies #[trigger] spec_first(
        listed,
        p,
    ) by {
        assert forall|j: int| 0 <= j < p implies (#[trigger] listed[j]).event
            != listed[p].event by {
            assert(names.take(p)[j] == names[j]);
        }
    }
    assert(spec_first(listed, early) && spec_first(listed, late));
    lemma_later_stays(listed, early, late, at);
}

/// TI-17, in values: a full record loses its oldest event to a new one, and a
/// first batch of 1,200 keeps its last 1,000.
pub proof fn lemma_ti17_a_full_record_in_values(record: Seq<Known>, link: Link)
    requires
        record.len() == 1_000,
        forall|i: int| 0 <= i < 1_000 ==> (#[trigger] record[i]).event == i,
    ensures
        ({
            let after = spec_arrived(record, link, true, seq![Event { event: 1_000, sent: None }]);
            &&& after.len() == 1_000
            &&& forall|i: int| 0 <= i < 1_000 ==> (#[trigger] after[i]).event == i + 1
            &&& forall|i: int| 0 <= i < 999 ==> #[trigger] after[i] == record[i + 1]
        }),
        ({
            let events = Seq::new(1_200, |i: int| Event { event: i as u64, sent: None });
            let after = spec_arrived(seq![], link, false, events);
            &&& after.len() == 1_000
            &&& forall|i: int|
                0 <= i < 1_000 ==> #[trigger] after[i] == (Known {
                    event: (i + 200) as u64,
                    came: None,
                })
        }),
{
    let one = seq![Event { event: 1_000, sent: None }];
    let listed = spec_listed(record, link, true, one);
    assert(listed[1_000] == spec_noted(record, link, true, one, 0));
    assert forall|i: int| 0 <= i < 1_001 implies (#[trigger] listed[i]).event == i by {
        if i < 1_000 {
            assert(listed[i] == record[i]);
        }
    }
    lemma_once_of_different(listed);
    let after = spec_arrived(record, link, true, one);
    assert(after == listed.skip(1));
    assert forall|i: int| 0 <= i < 999 implies #[trigger] after[i] == record[i + 1] by {
        assert(after[i] == listed[i + 1]);
    }
    assert forall|i: int| 0 <= i < 1_000 implies (#[trigger] after[i]).event == i + 1 by {
        assert(after[i] == listed[i + 1]);
    }
    let events = Seq::new(1_200, |i: int| Event { event: i as u64, sent: None });
    let listed = spec_listed(seq![], link, false, events);
    assert forall|i: int| 0 <= i < 1_200 implies #[trigger] listed[i] == (Known {
        event: i as u64,
        came: None,
    }) by {
        assert(listed[i] == spec_noted(seq![], link, false, events, i));
    }
    lemma_once_of_different(listed);
    let after = spec_arrived(seq![], link, false, events);
    assert(after == listed.skip(200));
}

/// TI-19, over any number of answers: while an event stays in the record, what
/// is noted of it never changes. So a time stays as it is, and one that is known
/// without a time gets none later.
pub proof fn lemma_ti19_what_is_noted_stays(
    record: Seq<Known>,
    answers: Seq<Answer>,
    first: int,
    at: int,
)
    requires
        0 <= first < record.len(),
        forall|j: int| 0 <= j < first ==> (#[trigger] record[j]).event != record[first].event,
        // It never leaves the record.
        forall|n: int|
            0 <= n <= answers.len() ==> spec_known(
                #[trigger] spec_after(record, answers.take(n)),
                record[first].event,
            ),
        0 <= at < spec_after(record, answers).len(),
        spec_after(record, answers)[at].event == record[first].event,
        // A record that this module gave holds each event once. Any other does
        // from its first answer on.
        answers.len() == 0 ==> at == first,
    ensures
        spec_after(record, answers)[at].came == record[first].came,
    decreases answers.len(),
{
    if answers.len() > 0 {
        let prev = answers.drop_last();
        let before = spec_after(record, prev);
        let Answer { link, limited, events } = answers.last();
        assert forall|n: int| 0 <= n <= prev.len() implies spec_known(
            #[trigger] spec_after(record, prev.take(n)),
            record[first].event,
        ) by {
            assert(prev.take(n) =~= answers.take(n));
        }
        assert(answers.take(prev.len() as int) =~= prev);
        assert(spec_known(before, record[first].event));
        let k = choose|k: int|
            0 <= k < before.len() && (#[trigger] before[k]).event == record[first].event;
        let k = lemma_first(before, k);
        if prev.len() == 0 && k != first {
            assert(record[k].event == record[first].event);
            assert(spec_first(record, first));
        }
        lemma_ti19_what_is_noted_stays(record, prev, first, k);
        lemma_kept(before, link, limited, events, k, at);
    }
}

/// TI-20, over any number of answers: an event counts as sent while this device
/// was connected exactly when, from an answer that came no later than it says it
/// was sent, the answers came without a pause until the one that brought it.
pub proof fn lemma_ti20_live_since_it_was_sent(times: Seq<u64>, sent: u64)
    requires
        times.len() > 0,
    ensures
        spec_live(spec_connection(times)->0, Some(sent)) <==> exists|from: int| #[trigger]
            spec_unbroken(times, from) && times[from] <= sent,
{
    lemma_ti14_since_when_without_a_pause(times);
    let since = spec_connection(times)->0.since;
    let start = choose|from: int| #[trigger]
        spec_unbroken(times, from) && since == times[from] && (from == 0 || !(0 <= times[from]
            - times[from - 1] <= 90_000));
    assert forall|from: int| #[trigger]
        spec_unbroken(times, from) && times[from] <= sent implies since <= sent by {
        assert(start <= from) by {
            if from < start {
                assert(0 <= times[start] - times[start - 1] <= 90_000);
            }
        }
        lemma_rising(times, start, from);
    }
}

/// TI-21. An event that the record lost because a thousand others came after it:
/// where it comes again in an answer with any event after it that the record
/// still knows, or with a gap before it, it gets no time.
pub proof fn lemma_ti21_a_lost_event_that_comes_again(
    record: Seq<Known>,
    answers: Seq<Answer>,
    then: Answer,
    place: int,
    at: int,
)
    requires
// It comes in an answer.

        0 <= place < then.events.len(),
        // It was known, and is no longer.
        spec_known(record, then.events[place].event),
        !spec_known(spec_after(record, answers), then.events[place].event),
        then.limited || exists|j: int|
            place < j < then.events.len() && spec_known(
                spec_after(record, answers),
                (#[trigger] then.events[j]).event,
            ),
        0 <= at < spec_after(record, answers.push(then)).len(),
        spec_after(record, answers.push(then))[at].event == then.events[place].event,
    ensures
        spec_after(record, answers).len() == 1_000,
        spec_after(record, answers.push(then))[at].came is None,
{
    let before = spec_after(record, answers);
    let Answer { link, limited, events } = then;
    lemma_full(record, answers, events[place].event);
    assert(answers.push(then).drop_last() =~= answers);
    lemma_no_time(before, link, limited, events, place, at);
}

/// TI-21, what does not hold: a lost event that comes again with nothing known
/// after it, in an answer without a gap, is taken for a new one. It has the time
/// of that answer, and came live only where it was sent since the connection
/// began.
pub proof fn lemma_ti21_a_lost_event_that_comes_alone(record: Seq<Known>, link: Link, event: Event)
    requires
        record.len() == 1_000,
        forall|i: int| 0 <= i < 1_000 ==> (#[trigger] record[i]).event == i + 1,
        event.event == 0,
    ensures
        ({
            let after = spec_arrived(record, link, false, seq![event]);
            &&& after.len() == 1_000
            &&& after[999].event == 0
            &&& after[999].came is Some
            &&& after[999].came->0.at == link.last
            &&& after[999].came->0.live <==> event.sent is Some && link.since <= event.sent->0
        }),
{
    let events = seq![event];
    let listed = spec_listed(record, link, false, events);
    assert(!spec_known(record, events[0].event));
    assert(spec_is_new(record, false, events, 0));
    assert(listed[1_000] == spec_noted(record, link, false, events, 0));
    assert forall|a: int, b: int|
        #![trigger listed[a], listed[b]]
        0 <= a < b < listed.len() implies listed[a].event != listed[b].event by {
        assert(listed[a] == record[a]);
        if b < 1_000 {
            assert(listed[b] == record[b]);
        }
    }
    lemma_once_of_different(listed);
    assert(spec_arrived(record, link, false, events)[999] == listed[1_000]);
}

/// TI-22, in values: a minute to the millisecond, either way, and the ends of
/// the clock.
pub proof fn lemma_ti22_received_in_values()
    ensures
        !spec_says_received(Some(1_000_000), 1_000_000),
        !spec_says_received(Some(1_000_000), 1_059_999),
        spec_says_received(Some(1_000_000), 1_060_000),
        !spec_says_received(Some(1_000_000), 940_001),
        spec_says_received(Some(1_000_000), 940_000),
        spec_says_received(Some(0), u64::MAX),
        spec_says_received(Some(u64::MAX), 0),
        !spec_says_received(Some(u64::MAX), u64::MAX),
        !spec_says_received(None, 0),
        !spec_says_received(None, u64::MAX),
{
}

/// TI-23, in values.
pub proof fn lemma_ti23_reached_in_values()
    ensures
        spec_reached(Some(Came { at: 9_000, live: true })) == Some(9_000u64),
        spec_reached(Some(Came { at: 0, live: true })) == Some(0u64),
        spec_reached(Some(Came { at: 9_000, live: false })) is None,
        spec_reached(None) is None,
{
}

} // verus!
