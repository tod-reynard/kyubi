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

/// PN-1 to PN-3. The list an edit sends, or `None` when it sends nothing:
/// a pin of an event the list does not hold sends the list with the event
/// added at its end, an unpin of an event the list holds sends the list
/// without any of the event's entries (D380), and a pin of a listed event
/// and an unpin of an unlisted one send nothing.
pub closed spec fn spec_pin_edit(listed: Seq<u64>, event: u64, edit: PinEdit) -> Option<Seq<u64>> {
    match edit {
        PinEdit::Pin => if listed.contains(event) {
            None
        } else {
            Some(listed.push(event))
        },
        PinEdit::Unpin => if listed.contains(event) {
            Some(listed.filter(|e: u64| e != event))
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
/// was without every entry that is the event, so an event listed twice is
/// not listed any more (D380). Every other entry keeps its place among the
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
        // PN-3 again: an unpin leaves no entry that is the event and takes
        // out no other; each entry it leaves moves up by the number of the
        // event's entries that stood before it.
        edit is Unpin ==> (sent matches Some(list) ==> {
            &&& forall|k: int| 0 <= k < list@.len() ==> #[trigger] list@[k] != event
            &&& list@.len() + listed@.to_multiset().count(event) == listed@.len()
            &&& forall|i: int|
                0 <= i < listed@.len() && #[trigger] listed@[i] != event ==> {
                    let to = i - listed@.take(i).to_multiset().count(event);
                    0 <= to < list@.len() && list@[to] == listed@[i]
                }
        }),
{
    let listed_already = holds(listed, event);
    match edit {
        PinEdit::Pin => {
            if listed_already {
                None
            } else {
                let mut list = copy_of(listed);
                list.push(event);
                Some(list)
            }
        },
        PinEdit::Unpin => {
            if listed_already {
                let list = without(listed, event);
                proof {
                    lemma_unpin_sends(listed@, event);
                    lemma_without_places(listed@, event);
                }
                Some(list)
            } else {
                None
            }
        },
    }
}

/// PN-1. Whether an entry of `listed` is `event`.
fn holds(listed: &[u64], event: u64) -> (found: bool)
    ensures
        found == listed@.contains(event),
{
    let mut i: usize = 0;
    while i < listed.len()
        invariant
            i <= listed@.len(),
            forall|j: int| 0 <= j < i ==> listed@[j] != event,
        decreases listed@.len() - i,
    {
        if listed[i] == event {
            return true;
        }
        i += 1;
    }
    false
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
        i += 1;
    }
    list
}

/// PN-3. `listed` without its entries that are `event`, the others in
/// their order.
fn without(listed: &[u64], event: u64) -> (list: Vec<u64>)
    ensures
        list@ == listed@.filter(|e: u64| e != event),
{
    let mut list: Vec<u64> = Vec::new();
    let mut i: usize = 0;
    while i < listed.len()
        invariant
            i <= listed@.len(),
            list@ == listed@.take(i as int).filter(|e: u64| e != event),
        decreases listed@.len() - i,
    {
        let entry = listed[i];
        proof {
            reveal(Seq::filter);
            assert(listed@.take(i as int + 1).drop_last() =~= listed@.take(i as int));
        }
        if entry != event {
            list.push(entry);
        }
        i += 1;
    }
    proof {
        assert(listed@.take(i as int) =~= listed@);
    }
    list
}

/// Two tests that agree on every entry keep the same entries.
proof fn lemma_same_test_same_list(
    listed: Seq<u64>,
    f: spec_fn(u64) -> bool,
    g: spec_fn(u64) -> bool,
)
    requires
        forall|e: u64| #[trigger] f(e) == g(e),
    ensures
        listed.filter(f) == listed.filter(g),
    decreases listed.len(),
{
    reveal(Seq::filter);
    if listed.len() > 0 {
        lemma_same_test_same_list(listed.drop_last(), f, g);
    }
}

/// PN-3. The rule for an unpin of a listed event, over the test as the
/// proofs write it: the solver does not see by itself that the closure in
/// `spec_pin_edit` is the same one.
proof fn lemma_unpin_sends(listed: Seq<u64>, event: u64)
    requires
        listed.contains(event),
    ensures
        spec_pin_edit(listed, event, PinEdit::Unpin) == Some(listed.filter(|e: u64| e != event)),
{
    let kept = |e: u64| e != event;
    let sent = spec_pin_edit(listed, event, PinEdit::Unpin)->0;
    let f = choose|f: spec_fn(u64) -> bool|
        (forall|e: u64| #[trigger] f(e) == (e != event)) && sent == #[trigger] listed.filter(f);
    lemma_same_test_same_list(listed, f, kept);
}

/// PN-3. What the list without the event's entries holds and where: none
/// of the event, every other event as often as before, and each other
/// entry moved up by the number of the event's entries before it.
proof fn lemma_without_places(listed: Seq<u64>, event: u64)
    ensures
        ({
            let left = listed.filter(|e: u64| e != event);
            &&& forall|k: int| 0 <= k < left.len() ==> #[trigger] left[k] != event
            &&& left.len() + listed.to_multiset().count(event) == listed.len()
            &&& left.to_multiset().count(event) == 0
            &&& forall|e: u64|
                e != event ==> #[trigger] left.to_multiset().count(e) == listed.to_multiset().count(
                    e,
                )
            &&& forall|i: int|
                0 <= i < listed.len() && #[trigger] listed[i] != event ==> {
                    let to = i - listed.take(i).to_multiset().count(event);
                    0 <= to < left.len() && left[to] == listed[i]
                }
        }),
    decreases listed.len(),
{
    broadcast use vstd::seq_lib::group_to_multiset_ensures;

    reveal(Seq::filter);
    let pred = |e: u64| e != event;
    if listed.len() > 0 {
        let rest = listed.drop_last();
        let last = listed.last();
        lemma_without_places(rest, event);
        assert(rest.push(last) =~= listed);
        // An entry before the last stands where it stands in `rest`; the
        // last one has all of `rest` before it.
        assert forall|i: int| 0 <= i < listed.len() && #[trigger] listed[i] != event implies {
            let to = i - listed.take(i).to_multiset().count(event);
            0 <= to < listed.filter(pred).len() && listed.filter(pred)[to] == listed[i]
        } by {
            if i < rest.len() {
                assert(listed.take(i) =~= rest.take(i));
            }
        }
    }
}

/// PN-3. `listed` without the event's entries, entry by entry and with no
/// closure, so that the solver can work it out for a list in values.
spec fn spec_left(listed: Seq<u64>, event: u64) -> Seq<u64>
    decreases listed.len(),
{
    if listed.len() == 0 {
        listed
    } else {
        let left = spec_left(listed.drop_last(), event);
        if listed.last() == event {
            left
        } else {
            left.push(listed.last())
        }
    }
}

/// PN-3. `spec_left` is the list the rule's filter leaves.
proof fn lemma_left_is_the_filter(listed: Seq<u64>, event: u64)
    ensures
        listed.filter(|e: u64| e != event) == spec_left(listed, event),
    decreases listed.len(),
{
    reveal(Seq::filter);
    if listed.len() > 0 {
        lemma_left_is_the_filter(listed.drop_last(), event);
    }
}

/// PN-3, for a list in values: an unpin of the event, which stands at
/// `at`, sends `sent`.
proof fn lemma_unpin_in_values(listed: Seq<u64>, event: u64, at: int, sent: Seq<u64>)
    requires
        0 <= at < listed.len(),
        listed[at] == event,
        spec_left(listed, event) =~= sent,
    ensures
        spec_pin_edit(listed, event, PinEdit::Unpin) == Some(sent),
{
    lemma_unpin_sends(listed, event);
    lemma_left_is_the_filter(listed, event);
}

/// PN-1 to PN-3, in values. Events are 1 to 5.
pub proof fn lemma_pn_cases()
    ensures
// A pin of an event not listed appends it, into an empty list too.

        spec_pin_edit(seq![1u64, 2u64], 3, PinEdit::Pin) == Some(seq![1u64, 2u64, 3u64]),
        spec_pin_edit(Seq::<u64>::empty(), 5, PinEdit::Pin) == Some(seq![5u64]),
        // A pin of a listed event sends nothing, wherever it is listed and
        // however often.
        spec_pin_edit(seq![1u64, 2u64], 1, PinEdit::Pin) is None,
        spec_pin_edit(seq![1u64, 2u64], 2, PinEdit::Pin) is None,
        spec_pin_edit(seq![2u64, 1u64, 2u64], 2, PinEdit::Pin) is None,
        // An unpin removes the entry and keeps the others' order.
        spec_pin_edit(seq![1u64, 2u64, 3u64], 2, PinEdit::Unpin) == Some(seq![1u64, 3u64]),
        spec_pin_edit(seq![1u64, 2u64, 3u64], 1, PinEdit::Unpin) == Some(seq![2u64, 3u64]),
        spec_pin_edit(seq![1u64, 2u64, 3u64], 3, PinEdit::Unpin) == Some(seq![1u64, 2u64]),
        spec_pin_edit(seq![4u64], 4, PinEdit::Unpin) == Some(Seq::<u64>::empty()),
        // An unpin of an event not listed sends nothing.
        spec_pin_edit(seq![1u64, 2u64], 3, PinEdit::Unpin) is None,
        spec_pin_edit(Seq::<u64>::empty(), 5, PinEdit::Unpin) is None,
        // An event listed more than once loses every entry (D380): two
        // apart, two side by side, and three with another event between.
        spec_pin_edit(seq![2u64, 1u64, 2u64], 2, PinEdit::Unpin) == Some(seq![1u64]),
        spec_pin_edit(seq![3u64, 2u64, 2u64, 1u64], 2, PinEdit::Unpin) == Some(seq![3u64, 1u64]),
        spec_pin_edit(seq![2u64, 1u64, 2u64, 1u64, 2u64], 2, PinEdit::Unpin) == Some(
            seq![1u64, 1u64],
        ),
        spec_pin_edit(seq![4u64, 4u64], 4, PinEdit::Unpin) == Some(Seq::<u64>::empty()),
        // Entries of other events are never merged or dropped.
        spec_pin_edit(seq![1u64, 1u64, 2u64], 3, PinEdit::Pin) == Some(
            seq![1u64, 1u64, 2u64, 3u64],
        ),
        spec_pin_edit(seq![1u64, 2u64, 1u64], 2, PinEdit::Unpin) == Some(seq![1u64, 1u64]),
{
    // The solver works the pins out alone; the longest unpin has five
    // entries.
    reveal_with_fuel(spec_left, 6);
    lemma_unpin_in_values(seq![1u64, 2u64, 3u64], 2, 1, seq![1u64, 3u64]);
    lemma_unpin_in_values(seq![1u64, 2u64, 3u64], 1, 0, seq![2u64, 3u64]);
    lemma_unpin_in_values(seq![1u64, 2u64, 3u64], 3, 2, seq![1u64, 2u64]);
    lemma_unpin_in_values(seq![4u64], 4, 0, Seq::<u64>::empty());
    lemma_unpin_in_values(seq![2u64, 1u64, 2u64], 2, 0, seq![1u64]);
    lemma_unpin_in_values(seq![3u64, 2u64, 2u64, 1u64], 2, 1, seq![3u64, 1u64]);
    lemma_unpin_in_values(seq![2u64, 1u64, 2u64, 1u64, 2u64], 2, 0, seq![1u64, 1u64]);
    lemma_unpin_in_values(seq![4u64, 4u64], 4, 0, Seq::<u64>::empty());
    lemma_unpin_in_values(seq![1u64, 2u64, 1u64], 2, 1, seq![1u64, 1u64]);
}

/// PN-2 and PN-3. An edit leaves the entries of every other event as they
/// were, in their order: the list sent, without the entries that are the
/// event, is the list read without them.
pub proof fn lemma_pn_the_others_keep_their_order(listed: Seq<u64>, event: u64, edit: PinEdit)
    ensures
        spec_pin_edit(listed, event, edit) matches Some(sent) ==> sent.filter(|e: u64| e != event)
            == listed.filter(|e: u64| e != event),
{
    broadcast use Seq::lemma_filter_push;

    if edit is Unpin && listed.contains(event) {
        lemma_unpin_sends(listed, event);
        lemma_all_kept(listed.filter(|e: u64| e != event), event);
    }
}

/// PN-3. Taking the event's entries out of a list that holds none changes
/// nothing.
proof fn lemma_all_kept(listed: Seq<u64>, event: u64)
    requires
        forall|i: int| 0 <= i < listed.len() ==> #[trigger] listed[i] != event,
    ensures
        listed.filter(|e: u64| e != event) == listed,
    decreases listed.len(),
{
    reveal(Seq::filter);
    if listed.len() > 0 {
        lemma_all_kept(listed.drop_last(), event);
    }
}

/// PN-3. Taking the event's entries out of a list that holds nothing else
/// leaves nothing.
proof fn lemma_none_kept(listed: Seq<u64>, event: u64)
    requires
        forall|i: int| 0 <= i < listed.len() ==> #[trigger] listed[i] == event,
    ensures
        listed.filter(|e: u64| e != event) == Seq::<u64>::empty(),
    decreases listed.len(),
{
    reveal(Seq::filter);
    if listed.len() > 0 {
        lemma_none_kept(listed.drop_last(), event);
    }
}

/// PN-1 to PN-3. What an edit does to the number of each event's entries: a
/// pin that sends a list sends one that holds the event exactly once, and an
/// unpin that sends a list sends one that holds it not at all, whatever the
/// number it read; no other event's number changes. An edit that sends
/// nothing read a list that held the event (a pin) or did not (an unpin).
pub proof fn lemma_pn_one_entry_more_or_none_left(listed: Seq<u64>, event: u64, edit: PinEdit)
    ensures
        edit is Pin ==> (spec_pin_edit(listed, event, edit) matches Some(sent)
            ==> listed.to_multiset().count(event) == 0 && sent.to_multiset()
            == listed.to_multiset().insert(event)),
        edit is Unpin ==> (spec_pin_edit(listed, event, edit) matches Some(sent) ==> {
            &&& listed.to_multiset().count(event) > 0
            &&& sent.to_multiset().count(event) == 0
            &&& forall|e: u64|
                e != event ==> #[trigger] sent.to_multiset().count(e) == listed.to_multiset().count(
                    e,
                )
        }),
        edit is Pin ==> (spec_pin_edit(listed, event, edit) is None ==> listed.to_multiset().count(
            event,
        ) > 0),
        edit is Unpin ==> (spec_pin_edit(listed, event, edit) is None
            ==> listed.to_multiset().count(event) == 0),
{
    broadcast use vstd::seq_lib::group_to_multiset_ensures;

    lemma_without_places(listed, event);
    if listed.contains(event) {
        lemma_unpin_sends(listed, event);
    }
}

/// PN-1 and PN-3. One edit is enough: after a pin the event is listed, and
/// after an unpin it is not, however often the list read held it, so a
/// second edit of the same kind sends nothing.
pub proof fn lemma_pn_an_edit_made_twice_sends_once(listed: Seq<u64>, event: u64)
    ensures
        spec_pin_edit(listed, event, PinEdit::Pin) matches Some(sent) ==> sent.contains(event)
            && spec_pin_edit(sent, event, PinEdit::Pin) is None,
        spec_pin_edit(listed, event, PinEdit::Unpin) matches Some(sent) ==> !sent.contains(event)
            && spec_pin_edit(sent, event, PinEdit::Unpin) is None,
{
    if !listed.contains(event) {
        assert(listed.push(event)[listed.len() as int] == event);
    }
}

/// PN-3. An unpin from a list that holds the event `n` times and nothing
/// else sends the empty list, for every `n` but 0.
pub proof fn lemma_pn_every_entry_goes(event: u64, n: nat)
    ensures
        n > 0 ==> spec_pin_edit(Seq::new(n, |i: int| event), event, PinEdit::Unpin) == Some(
            Seq::<u64>::empty(),
        ),
{
    if n > 0 {
        let listed = Seq::new(n, |i: int| event);
        assert(listed[0] == event);
        lemma_unpin_sends(listed, event);
        lemma_none_kept(listed, event);
    }
}

} // verus!
