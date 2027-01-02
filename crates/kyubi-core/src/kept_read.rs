// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a room's or a thread's unread counts are once the account read it
//! without telling its homeserver (D522).
//!
//! Part of component 119 of [verification.md](../../../docs/verification.md).
//! Where `privacy.activity.read_receipts` sends no receipt, the shell keeps on this
//! computer the event the receipt would have named. [`kept_read`] says, over
//! the events the account's cache holds, whether that event is the latest the
//! account is known to have read (RR-14), and what is unread after it (RR-15).
use vstd::prelude::*;

verus! {

/// One event a cache holds of a room outside its threads, or of one thread.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct HeldEvent {
    /// Whether it is the event kept as read.
    pub kept: bool,
    /// Whether it is the event the account is known to have read up to by
    /// other means, such as a receipt from another client.
    pub known: bool,
    /// Whether the account sent it, where that reads everything before it.
    pub own: bool,
    /// Whether it counts as an unread message while it is not read.
    pub message: bool,
    /// Whether the push rules notify of it.
    pub notifies: bool,
    /// Whether the push rules highlight it.
    pub mentions: bool,
}

/// How much is unread.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct UnreadAfter {
    /// Messages.
    pub messages: u64,
    /// Events the push rules notify of.
    pub notifications: u64,
    /// Events the push rules highlight.
    pub mentions: u64,
}

/// What a kept read says of a room or thread.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KeptRead {
    /// It is the latest the account is known to have read, and this much is
    /// unread after it.
    Latest(UnreadAfter),
    /// The account is known to have read further. The events held are the
    /// newest ones, so a kept event that is not among them is before each.
    Passed,
    /// None of the events held is one the account is known to have read, and
    /// this much is among them all. Take it for what is unread among them only
    /// where the account is known to have read an event that is not held, one
    /// kept here or one a receipt names, and that one stands before all of
    /// them, as it does where those held are the newest: the function is told
    /// neither. Events between that one and those held are not counted.
    NotHeld(UnreadAfter),
}

/// Whether the account is known to have read up to this event.
pub closed spec fn spec_reads(event: HeldEvent) -> bool {
    event.kept || event.known || event.own
}

/// RR-14. The place of the event that decides: the last one the account is
/// known to have read up to, searched from the newest back.
pub closed spec fn spec_deciding(events: Seq<HeldEvent>) -> Option<int>
    decreases events.len(),
{
    if events.len() == 0 {
        None
    } else if spec_reads(events.last()) {
        Some(events.len() - 1)
    } else {
        spec_deciding(events.drop_last())
    }
}

/// RR-15. How many of the events after place `at` are messages, how many
/// notify and how many mention, each by itself. After place -1 are all.
pub closed spec fn spec_unread_after(events: Seq<HeldEvent>, at: int) -> UnreadAfter {
    let after = events.skip(at + 1);
    UnreadAfter {
        messages: after.filter(|event: HeldEvent| event.message).len() as u64,
        notifications: after.filter(|event: HeldEvent| event.notifies).len() as u64,
        mentions: after.filter(|event: HeldEvent| event.mentions).len() as u64,
    }
}

/// RR-14, RR-15. What a kept read says.
pub closed spec fn spec_kept_read(events: Seq<HeldEvent>) -> KeptRead {
    match spec_deciding(events) {
        None => KeptRead::NotHeld(spec_unread_after(events, -1)),
        Some(at) => if events[at].kept {
            KeptRead::Latest(spec_unread_after(events, at))
        } else {
            KeptRead::Passed
        },
    }
}

/// RR-14, literally. The event at `at` is the kept one, a known one or one
/// the account sent, and none after it is any of these.
pub closed spec fn spec_none_later(events: Seq<HeldEvent>, at: int) -> bool {
    &&& 0 <= at < events.len()
    &&& events[at].kept || events[at].known || events[at].own
    &&& forall|i: int|
        at < i < events.len() ==> !(#[trigger] events[i]).kept && !events[i].known && !events[i].own
}

/// RR-15, literally, for one of the three numbers: it is 0 exactly where no
/// event after `at` counts, and the number of them all exactly where each
/// does.
pub closed spec fn spec_counts(
    n: u64,
    events: Seq<HeldEvent>,
    at: int,
    counts: spec_fn(HeldEvent) -> bool,
) -> bool {
    &&& n <= events.len() - 1 - at
    &&& n == 0 <==> forall|i: int| at < i < events.len() ==> !counts(#[trigger] events[i])
    &&& n == events.len() - 1 - at <==> forall|i: int|
        at < i < events.len() ==> counts(#[trigger] events[i])
}

/// RR-15, literally, for the three numbers, each by its own flag.
pub closed spec fn spec_counts_each(unread: UnreadAfter, events: Seq<HeldEvent>, at: int) -> bool {
    &&& spec_counts(unread.messages, events, at, |event: HeldEvent| event.message)
    &&& spec_counts(unread.notifications, events, at, |event: HeldEvent| event.notifies)
    &&& spec_counts(unread.mentions, events, at, |event: HeldEvent| event.mentions)
}

/// Decides what a kept read says. `events` are the newest ones, oldest
/// first (RR-14, RR-15). It has no precondition and never panics (RR-16).
pub fn kept_read(events: &[HeldEvent]) -> (r: KeptRead)
    ensures
        r == spec_kept_read(events@),
        // RR-14, literally: the last event of the three kinds decides, and
        // a kept one does as such, known or sent by the account or not.
        r is NotHeld <==> forall|i: int|
            0 <= i < events@.len() ==> !(#[trigger] events@[i]).kept && !events@[i].known
                && !events@[i].own,
        forall|at: int| #[trigger]
            spec_none_later(events@, at) ==> {
                &&& r is Latest <==> events@[at].kept
                &&& r is Passed <==> !events@[at].kept
            },
        // RR-15, literally: what is after that event, and not itself; and
        // where there is none, all of them, the oldest too.
        forall|at: int|
            r is Latest && #[trigger] spec_none_later(events@, at) ==> spec_counts_each(
                r->Latest_0,
                events@,
                at,
            ),
        r is NotHeld ==> spec_counts_each(r->NotHeld_0, events@, -1),
{
    let none = UnreadAfter { messages: 0, notifications: 0, mentions: 0 };
    // What is after the last event that is read, and whether that is the
    // kept one.
    let mut unread = none;
    let mut kept: Option<bool> = None;
    let mut i: usize = 0;
    while i < events.len()
        invariant
            i <= events.len(),
            none == (UnreadAfter { messages: 0, notifications: 0, mentions: 0 }),
            unread.messages <= i,
            unread.notifications <= i,
            unread.mentions <= i,
            spec_kept_read(events@.take(i as int)) == match kept {
                Some(true) => KeptRead::Latest(unread),
                Some(false) => KeptRead::Passed,
                None => KeptRead::NotHeld(unread),
            },
        decreases events.len() - i,
    {
        let event = events[i];
        proof {
            lemma_rr15_an_arrival_counts_once(events@.take(i as int), event);
            assert(events@.take(i as int).push(event) =~= events@.take(i + 1));
        }
        if event.kept || event.known || event.own {
            kept = Some(event.kept);
            unread = none;
        } else {
            if event.message {
                unread.messages += 1;
            }
            if event.notifies {
                unread.notifications += 1;
            }
            if event.mentions {
                unread.mentions += 1;
            }
        }
        i += 1;
    }
    proof {
        assert(events@.take(i as int) =~= events@);
        lemma_deciding(events@);
        let at = match spec_deciding(events@) {
            Some(at) => at,
            None => -1,
        };
        lemma_counts(events@, at, |event: HeldEvent| event.message);
        lemma_counts(events@, at, |event: HeldEvent| event.notifies);
        lemma_counts(events@, at, |event: HeldEvent| event.mentions);
    }
    match kept {
        Some(true) => KeptRead::Latest(unread),
        Some(false) => KeptRead::Passed,
        None => KeptRead::NotHeld(unread),
    }
}

/// The search from the newest back finds the one place the literal RR-14
/// describes, and none exactly where no event held is read.
proof fn lemma_deciding(events: Seq<HeldEvent>)
    ensures
        spec_deciding(events) matches Some(at) ==> spec_none_later(events, at),
        forall|at: int| #[trigger]
            spec_none_later(events, at) ==> spec_deciding(events) == Some(at),
        spec_deciding(events) is None <==> forall|i: int|
            0 <= i < events.len() ==> !spec_reads(#[trigger] events[i]),
    decreases events.len(),
{
    if events.len() > 0 && !spec_reads(events.last()) {
        let older = events.drop_last();
        lemma_deciding(older);
        assert forall|i: int| 0 <= i < older.len() implies #[trigger] events[i] == older[i] by {}
    }
}

/// The length of the filtered list is the literal count of RR-15.
proof fn lemma_counts(events: Seq<HeldEvent>, at: int, counts: spec_fn(HeldEvent) -> bool)
    requires
        -1 <= at < events.len() <= u64::MAX,
    ensures
        spec_counts(events.skip(at + 1).filter(counts).len() as u64, events, at, counts),
    decreases events.len(),
{
    reveal(Seq::filter);
    if at + 1 < events.len() {
        let older = events.drop_last();
        lemma_counts(older, at, counts);
        assert(events.skip(at + 1).drop_last() =~= older.skip(at + 1));
        assert forall|i: int| 0 <= i < older.len() implies #[trigger] events[i] == older[i] by {}
    }
}

/// RR-14, the sentence of D522, "of the two, the later one counts": with one
/// kept event and one known one, the kept read is the latest exactly where
/// it stands at the known event or after it.
pub proof fn lemma_rr14_of_the_two_the_later_one_counts(
    events: Seq<HeldEvent>,
    kept: int,
    known: int,
)
    requires
        0 <= kept < events.len(),
        0 <= known < events.len(),
        forall|i: int|
            0 <= i < events.len() ==> {
                &&& (#[trigger] events[i]).kept <==> i == kept
                &&& events[i].known <==> i == known
                &&& !events[i].own
            },
    ensures
        spec_kept_read(events) is Latest <==> known <= kept,
        spec_kept_read(events) is Passed <==> kept < known,
{
    lemma_deciding(events);
    let later = if known <= kept {
        kept
    } else {
        known
    };
    assert(spec_none_later(events, later));
}

/// RR-14, RR-15. Once one of the events held is known to be read, what is
/// older changes nothing, whatever it is: a kept event among the older ones
/// neither.
pub proof fn lemma_rr14_what_is_older_changes_nothing(older: Seq<HeldEvent>, events: Seq<HeldEvent>)
    requires
        !(spec_kept_read(events) is NotHeld),
    ensures
        spec_kept_read(older + events) == spec_kept_read(events),
{
    let all = older + events;
    lemma_deciding(events);
    lemma_deciding(all);
    let at = spec_deciding(events)->0;
    assert(spec_none_later(all, older.len() + at));
    assert(all.skip(older.len() + at + 1) =~= events.skip(at + 1));
}

/// RR-15. An event that arrives and is not read is counted once, in each
/// number it belongs to, whether a kept event is held or none that is read;
/// the kept event starts them at 0, and a read by other means ends them.
pub proof fn lemma_rr15_an_arrival_counts_once(events: Seq<HeldEvent>, event: HeldEvent)
    requires
        events.len() < u64::MAX,
    ensures
        ({
            let before = spec_kept_read(events);
            let now = spec_kept_read(events.push(event));
            let one = |counts: bool|
                if counts {
                    1int
                } else {
                    0int
                };
            let one_more = |was: UnreadAfter, is: UnreadAfter|
                {
                    &&& is.messages == was.messages + one(event.message)
                    &&& is.notifications == was.notifications + one(event.notifies)
                    &&& is.mentions == was.mentions + one(event.mentions)
                };
            &&& event.kept ==> now == KeptRead::Latest(
                UnreadAfter { messages: 0, notifications: 0, mentions: 0 },
            )
            &&& !event.kept && (event.known || event.own) ==> now is Passed
            &&& !event.kept && !event.known && !event.own ==> {
                &&& before is Latest <==> now is Latest
                &&& before is NotHeld <==> now is NotHeld
                &&& before is Latest ==> one_more(before->Latest_0, now->Latest_0)
                &&& before is NotHeld ==> one_more(before->NotHeld_0, now->NotHeld_0)
            }
        }),
{
    broadcast use Seq::lemma_filter_len, Seq::lemma_filter_len_push;

    lemma_deciding(events);
    let all = events.push(event);
    assert(all.drop_last() =~= events);
    if !spec_reads(event) {
        let at = match spec_deciding(events) {
            Some(at) => at,
            None => -1,
        };
        assert(all.skip(at + 1) =~= events.skip(at + 1).push(event));
    }
}

/// RR-15, the case the numbers of [`KeptRead::NotHeld`] are for: the events
/// up to the kept one are not held any more. The numbers are those that stood
/// after it while it was held, whatever was before it.
pub proof fn lemma_rr15_a_kept_event_that_is_dropped_keeps_its_numbers(
    older: Seq<HeldEvent>,
    kept: HeldEvent,
    events: Seq<HeldEvent>,
)
    requires
        kept.kept,
        spec_kept_read(events) is NotHeld,
    ensures
        spec_kept_read(older.push(kept) + events) == KeptRead::Latest(
            spec_kept_read(events)->NotHeld_0,
        ),
{
    let all = older.push(kept) + events;
    lemma_deciding(events);
    lemma_deciding(all);
    assert(spec_none_later(all, older.len() as int));
    assert(all.skip(older.len() as int + 1) =~= events.skip(0));
}

/// RR-14, RR-15, in values: rooms of up to six events.
pub proof fn lemma_rr14_rr15_in_values()
    ensures
        ({
            // A change of topic; a message that notifies nobody, one that
            // notifies and one that mentions; and the last as the event kept,
            // as one known to be read, and as both.
            let topic = HeldEvent {
                kept: false,
                known: false,
                own: false,
                message: false,
                notifies: false,
                mentions: false,
            };
            let quiet = HeldEvent { message: true, ..topic };
            let loud = HeldEvent { notifies: true, ..quiet };
            let mention = HeldEvent { mentions: true, ..loud };
            let kept = HeldEvent { kept: true, ..mention };
            let known = HeldEvent { known: true, ..mention };
            let both = HeldEvent { known: true, ..kept };
            // A message of the account's own, and one that is kept too.
            let own = HeldEvent { own: true, ..quiet };
            let kept_own = HeldEvent { kept: true, ..own };
            let latest = |messages: u64, notifications: u64, mentions: u64|
                KeptRead::Latest(UnreadAfter { messages, notifications, mentions });
            let not_held = |messages: u64, notifications: u64, mentions: u64|
                KeptRead::NotHeld(UnreadAfter { messages, notifications, mentions });
            // The three numbers, of what is after the kept event alone.
            &&& spec_kept_read(seq![mention, kept, quiet, topic, loud, mention]) == latest(3, 2, 1)
            &&& spec_kept_read(seq![quiet, kept]) == latest(
                0,
                0,
                0,
            )
            // The later of the two counts, and of an own message too.
            &&& spec_kept_read(seq![known, quiet, kept, loud]) == latest(1, 1, 0)
            &&& spec_kept_read(seq![kept, quiet, known, loud]) == KeptRead::Passed
            &&& spec_kept_read(seq![own, kept, loud]) == latest(1, 1, 0)
            &&& spec_kept_read(seq![kept, own, loud])
                == KeptRead::Passed
            // One event that is both is the kept one.
            &&& spec_kept_read(seq![quiet, both, loud]) == latest(1, 1, 0)
            &&& spec_kept_read(seq![quiet, kept_own, loud]) == latest(
                1,
                1,
                0,
            )
            // The kept event twice: the last time counts.
            &&& spec_kept_read(seq![kept, quiet, loud, kept, quiet]) == latest(
                1,
                0,
                0,
            )
            // The kept event is not held.
            &&& spec_kept_read(seq![quiet, known, loud]) == KeptRead::Passed
            &&& spec_kept_read(seq![own])
                == KeptRead::Passed
            // None that is read is held: all are counted, as after a kept
            // event that stood before them.
            &&& spec_kept_read(seq![quiet, topic, mention]) == not_held(2, 1, 1)
            &&& spec_kept_read(seq![kept, quiet, topic, mention]) == latest(2, 1, 1)
            &&& spec_kept_read(seq![loud]) == not_held(1, 1, 0)
            &&& spec_kept_read(seq![]) == not_held(0, 0, 0)
        }),
{
    reveal_with_fuel(spec_deciding, 7);
    reveal_with_fuel(Seq::filter, 7);
}

} // verus!
