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
    // A stub (D71): the verus-prover writes the body. It sends nothing,
    // which the contract refuses for a pin of an event not listed and an
    // unpin of a listed one. It reads its arguments so that the build
    // without Verus has no unused one.
    let _ = (listed, event, edit);
    None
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
}

/// PN-2 and PN-3. An edit leaves the entries of every other event as they
/// were, in their order: the list sent, without the entries that are the
/// event, is the list read without them.
pub proof fn lemma_pn_the_others_keep_their_order(listed: Seq<u64>, event: u64, edit: PinEdit)
    ensures
        spec_pin_edit(listed, event, edit) matches Some(sent) ==> sent.filter(|e: u64| e != event)
            == listed.filter(|e: u64| e != event),
{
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
}

} // verus!
