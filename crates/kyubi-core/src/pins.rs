// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The list a pin or an unpin sends as a room's pinned events.
//!
//! Component 40 of [verification.md](../../../docs/verification.md),
//! properties PN-1 to PN-4. A room's pinned events are one state event,
//! `m.room.pinned_events`, that holds an ordered list of event IDs, and a
//! client pins or unpins by sending the whole list again
//! ([features-and-mscs.md](../../../docs/features-and-mscs.md#pinned-events)).
//! The account actor reads the list from the homeserver, numbers its
//! entries and the event so that two are the same number exactly when they
//! are the same event ID, and asks [`pin_edit`] (D15): the answer is the
//! list to send, or nothing when the list already says what was asked.
//!
//! Nothing here holds a Matrix identifier: the entries are the actor's
//! numbers for one call.
use vstd::prelude::*;

verus! {

/// PN-3. The place of the first entry of `listed` that is `event`, or the
/// list's length when no entry is.
pub closed spec fn spec_first_at(listed: Seq<u64>, event: u64) -> int
    decreases listed.len(),
{
    if listed.len() == 0 {
        0
    } else if listed[0] == event {
        0
    } else {
        1 + spec_first_at(listed.subrange(1, listed.len() as int), event)
    }
}

/// PN-1 to PN-3. The list an edit sends, or `None` when it sends nothing:
/// a pin of an event the list does not hold sends the list with the event
/// added at its end, an unpin of an event the list holds sends the list
/// without the event's first entry, and a pin of a listed event and an
/// unpin of an unlisted one send nothing.
pub closed spec fn spec_pin_edit(listed: Seq<u64>, event: u64, edit: PinEdit) -> Option<Seq<u64>> {
    match edit {
        PinEdit::Pin => if listed.contains(event) {
            None
        } else {
            Some(listed.push(event))
        },
        PinEdit::Unpin => if listed.contains(event) {
            Some(listed.remove(spec_first_at(listed, event)))
        } else {
            None
        },
    }
}

/// What the user asked of an event and a room's pinned events.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PinEdit {
    /// Pin the event.
    Pin,
    /// Unpin the event.
    Unpin,
}

/// Decides the list of pinned events a pin or an unpin of `event` sends.
/// `listed` is the room's list as the homeserver gave it, in its order,
/// with every entry as a number; `event` is the event's number. The answer
/// is the whole list to send, or `None` when nothing is sent.
///
/// PN-1: nothing is sent exactly for a pin of an event the list holds and
/// an unpin of one it does not hold. PN-2: a pin sends the list as it was
/// with the event after its last entry. PN-3: an unpin sends the list as it
/// was without the first entry that is the event, so an event listed twice
/// is still listed once. Every other entry keeps its place among the
/// others, and none is added, dropped or merged. PN-4: the function has no
/// precondition and never panics.
pub fn pin_edit(listed: &[u64], event: u64, edit: PinEdit) -> (sent: Option<Vec<u64>>)
    ensures
// The rule, by its specification function.

        match sent {
            Some(list) => spec_pin_edit(listed@, event, edit) == Some(list@),
            None => spec_pin_edit(listed@, event, edit) is None,
        },
        // PN-1 again, in literal terms: nothing is sent exactly when the
        // list already says what was asked.
        edit is Pin ==> (sent is None <==> exists|i: int|
            0 <= i < listed@.len() && #[trigger] listed@[i] == event),
        edit is Unpin ==> (sent is None <==> forall|i: int|
            0 <= i < listed@.len() ==> #[trigger] listed@[i] != event),
        // PN-2 again: a pin sends every entry where it was, and the event
        // after them.
        edit is Pin ==> (sent matches Some(list) ==> {
            &&& list@.len() == listed@.len() + 1
            &&& list@[listed@.len() as int] == event
            &&& forall|i: int| 0 <= i < listed@.len() ==> #[trigger] list@[i] == listed@[i]
        }),
        // PN-3 again: an unpin takes out one entry, the first that is the
        // event; the entries before it stay where they were and the
        // entries after it move up by one.
        edit is Unpin ==> (sent matches Some(list) ==> {
            &&& list@.len() + 1 == listed@.len()
            &&& exists|at: int|
                {
                    &&& 0 <= at < listed@.len()
                    &&& #[trigger] listed@[at] == event
                    &&& forall|j: int| 0 <= j < at ==> #[trigger] listed@[j] != event
                    &&& forall|i: int| 0 <= i < at ==> #[trigger] list@[i] == listed@[i]
                    &&& forall|i: int|
                        at <= i < list@.len() ==> #[trigger] list@[i] == listed@[i + 1]
                }
        }),
{
    let at = first_at(listed, event);
    proof {
        if at < listed@.len() {
            assert(listed@.contains(event)) by {
                assert(listed@[at as int] == event);
            }
            lemma_first_at_is(listed@, event, at as int);
        } else {
            assert(!listed@.contains(event));
        }
    }
    match edit {
        PinEdit::Pin => {
            if at < listed.len() {
                None
            } else {
                let mut list = copy_of(listed);
                list.push(event);
                proof {
                    assert(list@ =~= listed@.push(event));
                }
                Some(list)
            }
        },
        PinEdit::Unpin => {
            if at < listed.len() {
                let list = without(listed, at);
                proof {
                    assert(list@ =~= listed@.remove(at as int));
                    assert forall|i: int| 0 <= i < at implies #[trigger] list@[i]
                        == listed@[i] by {}
                    assert forall|i: int| at <= i < list@.len() implies #[trigger] list@[i]
                        == listed@[i + 1] by {}
                    assert(listed@[at as int] == event);
                }
                Some(list)
            } else {
                None
            }
        },
    }
}

/// PN-3. The place of the first entry of `listed` that is `event`, or the
/// list's length when no entry is.
fn first_at(listed: &[u64], event: u64) -> (at: usize)
    ensures
        at <= listed@.len(),
        forall|j: int| 0 <= j < at ==> listed@[j] != event,
        at < listed@.len() ==> listed@[at as int] == event,
{
    let mut i: usize = 0;
    while i < listed.len()
        invariant
            i <= listed@.len(),
            forall|j: int| 0 <= j < i ==> listed@[j] != event,
        decreases listed@.len() - i,
    {
        if listed[i] == event {
            return i;
        }
        i += 1;
    }
    i
}

/// A copy of `listed`.
fn copy_of(listed: &[u64]) -> (list: Vec<u64>)
    ensures
        list@ == listed@,
{
    let mut list: Vec<u64> = Vec::new();
    let mut i: usize = 0;
    while i < listed.len()
        invariant
            i <= listed@.len(),
            list@ == listed@.take(i as int),
        decreases listed@.len() - i,
    {
        list.push(listed[i]);
        proof {
            assert(listed@.take(i as int + 1) =~= listed@.take(i as int).push(listed@[i as int]));
        }
        i += 1;
    }
    proof {
        assert(listed@.take(listed@.len() as int) =~= listed@);
    }
    list
}

/// `listed` without its entry at place `at`.
fn without(listed: &[u64], at: usize) -> (list: Vec<u64>)
    requires
        at < listed@.len(),
    ensures
        list@ == listed@.remove(at as int),
{
    let mut list: Vec<u64> = Vec::new();
    let mut i: usize = 0;
    while i < listed.len()
        invariant
            i <= listed@.len(),
            at < listed@.len(),
            i <= at ==> list@ == listed@.take(i as int),
            i > at ==> list@ == listed@.take(at as int) + listed@.subrange(at as int + 1, i as int),
        decreases listed@.len() - i,
    {
        if i != at {
            list.push(listed[i]);
        }
        proof {
            if i < at {
                assert(listed@.take(i as int + 1) =~= listed@.take(i as int).push(
                    listed@[i as int],
                ));
            } else if i == at {
                assert(listed@.subrange(at as int + 1, i as int + 1) =~= Seq::<u64>::empty());
                assert(list@ =~= listed@.take(at as int) + listed@.subrange(
                    at as int + 1,
                    i as int + 1,
                ));
            } else {
                assert(listed@.subrange(at as int + 1, i as int + 1) =~= listed@.subrange(
                    at as int + 1,
                    i as int,
                ).push(listed@[i as int]));
                assert(listed@.take(at as int) + listed@.subrange(at as int + 1, i as int + 1) =~= (
                listed@.take(at as int) + listed@.subrange(at as int + 1, i as int)).push(
                    listed@[i as int],
                ));
            }
        }
        i += 1;
    }
    proof {
        assert(list@ =~= listed@.remove(at as int));
    }
    list
}

/// PN-3. Where the list holds the event, its first entry of the event is
/// at [`spec_first_at`], and no earlier entry is the event.
proof fn lemma_first_at_found(listed: Seq<u64>, event: u64)
    requires
        listed.contains(event),
    ensures
        0 <= spec_first_at(listed, event) < listed.len(),
        listed[spec_first_at(listed, event)] == event,
        forall|j: int| 0 <= j < spec_first_at(listed, event) ==> listed[j] != event,
    decreases listed.len(),
{
    if listed[0] != event {
        let rest = listed.subrange(1, listed.len() as int);
        let w = choose|w: int| 0 <= w < listed.len() && listed[w] == event;
        assert(rest[w - 1] == event);
        lemma_first_at_found(rest, event);
        let f = spec_first_at(rest, event);
        assert(spec_first_at(listed, event) == 1 + f);
        assert forall|j: int| 0 <= j < 1 + f implies listed[j] != event by {
            if j > 0 {
                assert(listed[j] == rest[j - 1]);
            }
        }
    }
}

/// PN-3. The first entry of the event is the one at `at` when that one is
/// the event and no earlier entry is.
proof fn lemma_first_at_is(listed: Seq<u64>, event: u64, at: int)
    requires
        0 <= at < listed.len(),
        listed[at] == event,
        forall|j: int| 0 <= j < at ==> listed[j] != event,
    ensures
        spec_first_at(listed, event) == at,
{
    assert(listed.contains(event));
    lemma_first_at_found(listed, event);
    let f = spec_first_at(listed, event);
    if f < at {
        assert(listed[f] != event);
    }
    if at < f {
        assert(listed[at] != event);
    }
}

/// PN-2 and PN-3. The list sent, as the list read with pieces put
/// together: what a pin adds and what an unpin takes out is one entry of
/// the event.
proof fn lemma_pn_sent_in_pieces(listed: Seq<u64>, event: u64, edit: PinEdit)
    ensures
        edit is Pin && !listed.contains(event) ==> spec_pin_edit(listed, event, edit) == Some(
            listed + seq![event],
        ),
        edit is Unpin && listed.contains(event) ==> {
            let f = spec_first_at(listed, event);
            &&& 0 <= f < listed.len()
            &&& listed =~= listed.take(f) + seq![event] + listed.skip(f + 1)
            &&& spec_pin_edit(listed, event, edit) == Some(listed.take(f) + listed.skip(f + 1))
        },
{
    if edit is Pin && !listed.contains(event) {
        assert(listed.push(event) =~= listed + seq![event]);
    }
    if edit is Unpin && listed.contains(event) {
        lemma_first_at_found(listed, event);
        let f = spec_first_at(listed, event);
        assert(listed =~= listed.take(f) + seq![event] + listed.skip(f + 1));
        assert(listed.remove(f) =~= listed.take(f) + listed.skip(f + 1));
    }
}

/// PN-1 to PN-3, in values. Events are 1 to 5.
pub proof fn lemma_pn_cases()
    ensures
// A pin of an event not listed appends it, into an empty list too.

        spec_pin_edit(seq![1u64, 2u64], 3, PinEdit::Pin) == Some(seq![1u64, 2u64, 3u64]),
        spec_pin_edit(Seq::<u64>::empty(), 5, PinEdit::Pin) == Some(seq![5u64]),
        // A pin of a listed event sends nothing, wherever it is listed.
        spec_pin_edit(seq![1u64, 2u64], 1, PinEdit::Pin) is None,
        spec_pin_edit(seq![1u64, 2u64], 2, PinEdit::Pin) is None,
        // An unpin removes the entry and keeps the others' order.
        spec_pin_edit(seq![1u64, 2u64, 3u64], 2, PinEdit::Unpin) == Some(seq![1u64, 3u64]),
        spec_pin_edit(seq![1u64, 2u64, 3u64], 1, PinEdit::Unpin) == Some(seq![2u64, 3u64]),
        spec_pin_edit(seq![1u64, 2u64, 3u64], 3, PinEdit::Unpin) == Some(seq![1u64, 2u64]),
        spec_pin_edit(seq![4u64], 4, PinEdit::Unpin) == Some(Seq::<u64>::empty()),
        // An unpin of an event not listed sends nothing.
        spec_pin_edit(seq![1u64, 2u64], 3, PinEdit::Unpin) is None,
        spec_pin_edit(Seq::<u64>::empty(), 5, PinEdit::Unpin) is None,
        // An event listed twice loses its first entry alone.
        spec_pin_edit(seq![2u64, 1u64, 2u64], 2, PinEdit::Unpin) == Some(seq![1u64, 2u64]),
        // Entries of other events are never merged or dropped.
        spec_pin_edit(seq![1u64, 1u64, 2u64], 3, PinEdit::Pin) == Some(
            seq![1u64, 1u64, 2u64, 3u64],
        ),
        spec_pin_edit(seq![1u64, 2u64, 1u64], 2, PinEdit::Unpin) == Some(seq![1u64, 1u64]),
{
    let s12 = seq![1u64, 2u64];
    let s123 = seq![1u64, 2u64, 3u64];
    let none = Seq::<u64>::empty();
    assert(s12[0] == 1 && s12[1] == 2);
    assert(s123[0] == 1 && s123[1] == 2 && s123[2] == 3);
    // Pins.
    assert(!s12.contains(3));
    assert(s12.push(3) =~= s123);
    assert(!none.contains(5));
    assert(none.push(5) =~= seq![5u64]);
    assert(s12.contains(1));
    assert(s12.contains(2));
    let s112 = seq![1u64, 1u64, 2u64];
    assert(s112[0] == 1 && s112[1] == 1 && s112[2] == 2);
    assert(!s112.contains(3));
    assert(s112.push(3) =~= seq![1u64, 1u64, 2u64, 3u64]);
    // Unpins.
    lemma_first_at_is(s123, 2, 1);
    assert(s123.remove(1) =~= seq![1u64, 3u64]);
    lemma_first_at_is(s123, 1, 0);
    assert(s123.remove(0) =~= seq![2u64, 3u64]);
    lemma_first_at_is(s123, 3, 2);
    assert(s123.remove(2) =~= seq![1u64, 2u64]);
    let s4 = seq![4u64];
    assert(s4[0] == 4);
    lemma_first_at_is(s4, 4, 0);
    assert(s4.remove(0) =~= Seq::<u64>::empty());
    assert(s123.contains(1) && s123.contains(2) && s123.contains(3) && s4.contains(4));
    assert(!none.contains(5));
    let s212 = seq![2u64, 1u64, 2u64];
    assert(s212[0] == 2 && s212[1] == 1 && s212[2] == 2);
    assert(s212.contains(2));
    lemma_first_at_is(s212, 2, 0);
    assert(s212.remove(0) =~= seq![1u64, 2u64]);
    let s121 = seq![1u64, 2u64, 1u64];
    assert(s121[0] == 1 && s121[1] == 2 && s121[2] == 1);
    assert(s121.contains(2));
    lemma_first_at_is(s121, 2, 1);
    assert(s121.remove(1) =~= seq![1u64, 1u64]);
}

/// PN-2 and PN-3. An edit leaves the entries of every other event as they
/// were, in their order: the list sent, without the entries that are the
/// event, is the list read without them.
pub proof fn lemma_pn_the_others_keep_their_order(listed: Seq<u64>, event: u64, edit: PinEdit)
    ensures
        spec_pin_edit(listed, event, edit) matches Some(sent) ==> sent.filter(|e: u64| e != event)
            == listed.filter(|e: u64| e != event),
{
    let pred = |e: u64| e != event;
    lemma_pn_sent_in_pieces(listed, event, edit);
    let one = seq![event];
    reveal_with_fuel(Seq::filter, 2);
    assert(one.drop_last() =~= Seq::<u64>::empty());
    assert(one.filter(pred) =~= Seq::<u64>::empty());
    if edit is Pin && !listed.contains(event) {
        Seq::filter_distributes_over_add(listed, one, pred);
        assert((listed + one).filter(pred) =~= listed.filter(pred));
    }
    if edit is Unpin && listed.contains(event) {
        let f = spec_first_at(listed, event);
        let before = listed.take(f);
        let after = listed.skip(f + 1);
        Seq::filter_distributes_over_add(before, one, pred);
        Seq::filter_distributes_over_add(before + one, after, pred);
        Seq::filter_distributes_over_add(before, after, pred);
        assert((before + one).filter(pred) =~= before.filter(pred));
        assert(listed.filter(pred) == (before + one + after).filter(pred));
    }
}

/// PN-1 to PN-3. An edit changes the number of the event's entries by one,
/// and of no other event's: a pin that sends a list sends one that holds
/// the event exactly once, and an unpin that sends a list sends one with
/// one entry of the event fewer than it read. An edit that sends nothing
/// read a list that held the event (a pin) or did not (an unpin).
pub proof fn lemma_pn_one_entry_more_or_fewer(listed: Seq<u64>, event: u64, edit: PinEdit)
    ensures
        edit is Pin ==> (spec_pin_edit(listed, event, edit) matches Some(sent)
            ==> listed.to_multiset().count(event) == 0 && sent.to_multiset()
            == listed.to_multiset().insert(event)),
        edit is Unpin ==> (spec_pin_edit(listed, event, edit) matches Some(sent)
            ==> listed.to_multiset().count(event) > 0 && sent.to_multiset()
            == listed.to_multiset().remove(event)),
        edit is Pin ==> (spec_pin_edit(listed, event, edit) is None ==> listed.to_multiset().count(
            event,
        ) > 0),
        edit is Unpin ==> (spec_pin_edit(listed, event, edit) is None
            ==> listed.to_multiset().count(event) == 0),
{
    listed.to_multiset_ensures();
    if listed.contains(event) {
        lemma_first_at_found(listed, event);
        let f = spec_first_at(listed, event);
        assert(listed.remove(f).to_multiset() =~= listed.to_multiset().remove(event));
    } else {
        assert(listed.push(event).to_multiset() =~= listed.to_multiset().insert(event));
    }
}

/// PN-1. A second edit of the same kind sends nothing: after a pin the
/// event is listed, and after an unpin of an event listed once it is not.
pub proof fn lemma_pn_an_edit_made_twice_sends_once(listed: Seq<u64>, event: u64)
    ensures
        spec_pin_edit(listed, event, PinEdit::Pin) matches Some(sent) ==> spec_pin_edit(
            sent,
            event,
            PinEdit::Pin,
        ) is None,
        listed.to_multiset().count(event) == 1 ==> (spec_pin_edit(
            listed,
            event,
            PinEdit::Unpin,
        ) matches Some(sent) && spec_pin_edit(sent, event, PinEdit::Unpin) is None),
{
    if !listed.contains(event) {
        let sent = listed.push(event);
        assert(sent[listed.len() as int] == event);
        assert(sent.contains(event));
    }
    if listed.to_multiset().count(event) == 1 {
        listed.to_multiset_ensures();
        assert(listed.contains(event));
        lemma_first_at_found(listed, event);
        let f = spec_first_at(listed, event);
        let sent = listed.remove(f);
        sent.to_multiset_ensures();
        assert(sent.to_multiset() =~= listed.to_multiset().remove(event));
        assert(sent.to_multiset().count(event) == 0);
        assert(!sent.contains(event));
    }
}

} // verus!
