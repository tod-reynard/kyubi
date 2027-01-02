// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What of the inbox is on which tab (verification.md, component 110, the
//! inbox; IB-45, [D1247](../../../docs/architecture.md#decision-records)).
//!
//! The inbox holds messages, and entries about what others did to the user:
//! that an account was put out of a room, and that somebody deleted its
//! messages. The Messages tab has the first and the Removals tab the second,
//! each its own list, number and "Mark all read". The bans from rooms an
//! account was never in are no entries ([`super::other_bans`]).
//!
//! - [`notes_on`]: what one of the two tabs is made of;
//! - [`rooms_on`]: the rooms it is made with.
use vstd::prelude::*;

use super::{InboxRoom, Note};
#[cfg(verus_only)]
use super::{lemma_filter_step, lemma_kept};

verus! {

/// IB-45. Whether an entry is about what somebody did to the user.
pub open spec fn spec_of_removals(note: Note) -> bool {
    note.out || note.stands
}

/// IB-45. Those of `notes` that the Removals tab has, or else the Messages tab,
/// in their order.
pub closed spec fn spec_notes_on(notes: Seq<Note>, removals: bool) -> Seq<Note> {
    notes.filter(|note: Note| spec_of_removals(note) == removals)
}

/// What the Removals tab is made of, or else the Messages tab: each entry that
/// is the tab's, in the order given.
///
/// - IB-45: an account put out of a room and deletions of its messages are on
///   the Removals tab and on no other, and so are messages on the Messages tab.
/// - IB-13: the function has no precondition and never panics.
pub fn notes_on(notes: &[Note], removals: bool) -> (list: Vec<Note>)
    ensures
        list@ == spec_notes_on(notes@, removals),
        // IB-45, in literal terms.
        forall|i: int|
            0 <= i < list@.len() ==> ((#[trigger] list@[i]).out || list@[i].stands) == removals,
        forall|i: int|
            0 <= i < notes@.len() && ((#[trigger] notes@[i]).out || notes@[i].stands) == removals
                ==> list@.contains(notes@[i]),
        list@.len() <= notes@.len(),
{
    let ghost wanted = |note: Note| spec_of_removals(note) == removals;
    let mut list: Vec<Note> = Vec::new();
    let mut at: usize = 0;
    while at < notes.len()
        invariant
            at <= notes@.len(),
            wanted == (|note: Note| spec_of_removals(note) == removals),
            list@ == notes@.take(at as int).filter(wanted),
            list@.len() <= at,
        decreases notes@.len() - at,
    {
        let note = notes[at];
        proof {
            lemma_filter_step(notes@, wanted, at as int);
        }
        if (note.out || note.stands) == removals {
            list.push(note);
        }
        at += 1;
    }
    proof {
        assert(notes@.take(at as int) =~= notes@);
        lemma_kept(notes@, wanted);
    }
    list
}

/// The rooms that the Removals tab is made with, or else the Messages tab: the
/// same at the same places. But no room of the Removals tab has messages to be
/// looked for, since those are on the other.
///
/// - IB-45, and IB-13: the function has no precondition and never panics.
pub fn rooms_on(rooms: &[InboxRoom], removals: bool) -> (list: Vec<InboxRoom>)
    ensures
        list@.len() == rooms@.len(),
        forall|i: int|
            0 <= i < rooms@.len() ==> #[trigger] list@[i] == if removals {
                InboxRoom { further: false, ..rooms@[i] }
            } else {
                rooms@[i]
            },
{
    let mut list: Vec<InboxRoom> = Vec::new();
    let mut at: usize = 0;
    while at < rooms.len()
        invariant
            at <= rooms@.len(),
            list@.len() == at,
            forall|i: int|
                0 <= i < at ==> #[trigger] list@[i] == if removals {
                    InboxRoom { further: false, ..rooms@[i] }
                } else {
                    rooms@[i]
                },
        decreases rooms@.len() - at,
    {
        let room = rooms[at];
        list.push(InboxRoom { further: room.further && !removals, ..room });
        at += 1;
    }
    list
}

/// IB-45. Each entry is on one of the two tabs and on no other, so that their
/// numbers add up to all there is.
pub proof fn lemma_ib45_each_is_on_one_tab(notes: Seq<Note>)
    ensures
        spec_notes_on(notes, true).len() + spec_notes_on(notes, false).len() == notes.len(),
        forall|note: Note|
            !(#[trigger] spec_notes_on(notes, true).contains(note) && spec_notes_on(
                notes,
                false,
            ).contains(note)),
    decreases notes.len(),
{
    let of = |removals: bool| |note: Note| spec_of_removals(note) == removals;
    lemma_kept(notes, of(true));
    lemma_kept(notes, of(false));
    if notes.len() > 0 {
        let last = notes.len() - 1;
        lemma_ib45_each_is_on_one_tab(notes.take(last));
        lemma_filter_step(notes, of(true), last);
        lemma_filter_step(notes, of(false), last);
        assert(notes.take(last + 1) =~= notes);
    }
}

/// IB-45 in values: a message, a ban and a deletion the user has seen. The first
/// is on the Messages tab, the others on the Removals tab, in their order.
pub proof fn lemma_ib45_in_values(message: Note)
    requires
        !message.out && !message.stands,
    ensures
        ({
            let ban = Note { out: true, mention: true, ..message };
            let deletion = Note { stands: true, done: true, ..message };
            &&& spec_notes_on(seq![ban, message, deletion], true) == seq![ban, deletion]
            &&& spec_notes_on(seq![ban, message, deletion], false) == seq![message]
        }),
{
    let ban = Note { out: true, mention: true, ..message };
    let deletion = Note { stands: true, done: true, ..message };
    let notes = seq![ban, message, deletion];
    assert forall|removals: bool| true implies #[trigger] spec_notes_on(notes, removals)
        =~= if removals {
        seq![ban, deletion]
    } else {
        seq![message]
    } by {
        let wanted = |note: Note| spec_of_removals(note) == removals;
        lemma_filter_step(notes, wanted, 0);
        lemma_filter_step(notes, wanted, 1);
        lemma_filter_step(notes, wanted, 2);
        assert(notes.take(0) =~= Seq::<Note>::empty());
        assert(notes.take(0).filter(wanted) =~= Seq::<Note>::empty()) by {
            reveal(Seq::filter);
        }
        assert(notes.take(3) =~= notes);
    }
}

} // verus!
