// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Under which account a message is once the one it was under has read it
//! (verification.md, component 110, the inbox; IB-46,
//! [D1249](../../../docs/architecture.md#decision-records)).
//!
//! The inbox holds a message once, under one account (IB-2), and each account
//! reads by itself where the user says so. So what one account has read can
//! still wait in another, which counts it in its numbers: the message is then
//! listed under that one.
//!
//! - [`handed_on`]: the list, with each such message under an account that it
//!   waits in.
use vstd::prelude::*;

use super::scan::place_of;
use super::{InboxRoom, Note, note_read};
#[cfg(verus_only)]
use super::{spec_notifies, spec_place_of, spec_unread};

verus! {

/// IB-46. Whether the inbox shows the message at place `i` as unread: it is so,
/// and the account isn't muted, which has no group in the inbox (IB-7).
pub closed spec fn spec_shown(rooms: Seq<InboxRoom>, notes: Seq<Note>, i: int) -> bool {
    &&& spec_unread(rooms, notes, i)
    &&& exists|r: int| #[trigger]
        spec_place_of(rooms, notes[i].account, notes[i].room, r) && !rooms[r].muted
}

/// IB-46. Whether the message at place `j` of what the other accounts heard is
/// the event, shown as unread there, and a mention if one is asked for.
pub closed spec fn spec_waits(
    rooms: Seq<InboxRoom>,
    heard: Seq<Note>,
    event: u64,
    mention: bool,
    j: int,
) -> bool {
    &&& spec_shown(rooms, heard, j)
    &&& heard[j].event == event
    &&& mention ==> heard[j].mention
}

/// IB-46. Whether `j` is the first such place.
pub closed spec fn spec_first_waits(
    rooms: Seq<InboxRoom>,
    heard: Seq<Note>,
    event: u64,
    mention: bool,
    j: int,
) -> bool {
    &&& 0 <= j < heard.len()
    &&& spec_waits(rooms, heard, event, mention, j)
    &&& forall|k: int| 0 <= k < j ==> !#[trigger] spec_waits(rooms, heard, event, mention, k)
}

/// IB-46. Whether the entry at place `i` stays as it is, whatever the others
/// heard: it is no message, or it is shown as unread where it is.
pub closed spec fn spec_stays(rooms: Seq<InboxRoom>, notes: Seq<Note>, i: int) -> bool {
    notes[i].stands || notes[i].out || spec_shown(rooms, notes, i)
}

/// IB-46. The entry at place `i` once it is handed on.
pub closed spec fn spec_handed(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    heard: Seq<Note>,
    i: int,
) -> Note {
    let event = notes[i].event;
    if spec_stays(rooms, notes, i) {
        notes[i]
    } else if exists|j: int| spec_first_waits(rooms, heard, event, true, j) {
        Note {
            at: notes[i].at,
            ..heard[choose|j: int| spec_first_waits(rooms, heard, event, true, j)]
        }
    } else if exists|j: int| spec_first_waits(rooms, heard, event, false, j) {
        Note {
            at: notes[i].at,
            ..heard[choose|j: int| spec_first_waits(rooms, heard, event, false, j)]
        }
    } else {
        notes[i]
    }
}

/// IB-46. The first place is one alone.
proof fn lemma_first_is_one(
    rooms: Seq<InboxRoom>,
    heard: Seq<Note>,
    event: u64,
    mention: bool,
    j: int,
    k: int,
)
    requires
        spec_first_waits(rooms, heard, event, mention, j),
        spec_first_waits(rooms, heard, event, mention, k),
    ensures
        j == k,
{
    if j < k {
        assert(!spec_waits(rooms, heard, event, mention, j));
    } else if k < j {
        assert(!spec_waits(rooms, heard, event, mention, k));
    }
}

/// IB-46. Each answer of [`spec_handed`] by itself.
proof fn lemma_handed(rooms: Seq<InboxRoom>, notes: Seq<Note>, heard: Seq<Note>, i: int)
    ensures
        ({
            let event = notes[i].event;
            let now = spec_handed(rooms, notes, heard, i);
            let none = |mention: bool|
                forall|k: int|
                    0 <= k < heard.len() ==> !#[trigger] spec_waits(
                        rooms,
                        heard,
                        event,
                        mention,
                        k,
                    );
            let goes = !spec_stays(rooms, notes, i);
            &&& !goes ==> now == notes[i]
            &&& forall|j: int|
                goes && #[trigger] spec_first_waits(rooms, heard, event, true, j) ==> now == (Note {
                    at: notes[i].at,
                    ..heard[j]
                })
            &&& forall|j: int|
                goes && none(true) && #[trigger] spec_first_waits(rooms, heard, event, false, j)
                    ==> now == (Note { at: notes[i].at, ..heard[j] })
            &&& none(false) ==> now == notes[i]
            &&& now.event == event && now.at == notes[i].at
        }),
{
    let event = notes[i].event;
    assert forall|j: int| #[trigger] spec_first_waits(rooms, heard, event, true, j) implies j
        == choose|j: int| spec_first_waits(rooms, heard, event, true, j) by {
        let k = choose|j: int| spec_first_waits(rooms, heard, event, true, j);
        lemma_first_is_one(rooms, heard, event, true, j, k);
    }
    assert forall|j: int| #[trigger] spec_first_waits(rooms, heard, event, false, j) implies j
        == choose|j: int| spec_first_waits(rooms, heard, event, false, j) by {
        let k = choose|j: int| spec_first_waits(rooms, heard, event, false, j);
        lemma_first_is_one(rooms, heard, event, false, j, k);
    }
    assert forall|k: int| #[trigger] spec_waits(rooms, heard, event, true, k) implies spec_waits(
        rooms,
        heard,
        event,
        false,
        k,
    ) by {}
}

/// IB-46, for the reader: no message is missing from the list, or read there,
/// while an account that isn't muted, and that `heard` has it for, counts it as
/// unread, whoever it was listed under.
pub proof fn lemma_ib46_what_waits_is_unread(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    heard: Seq<Note>,
    list: Seq<Note>,
    i: int,
    j: int,
)
    requires
        0 <= i < notes.len() == list.len(),
        list[i] == spec_handed(rooms, notes, heard, i),
        !notes[i].stands && !notes[i].out,
        0 <= j < heard.len() && heard[j].event == notes[i].event,
        spec_shown(rooms, heard, j),
    ensures
        spec_shown(rooms, list, i),
{
    let event = notes[i].event;
    if spec_shown(rooms, notes, i) {
        lemma_unread_alike(rooms, notes, i, list, i);
    } else {
        lemma_handed(rooms, notes, heard, i);
        assert(spec_waits(rooms, heard, event, false, j));
        lemma_some_first(rooms, heard, event, false, j);
        let called = exists|k: int| spec_first_waits(rooms, heard, event, true, k);
        let k = choose|k: int| spec_first_waits(rooms, heard, event, called, k);
        assert(spec_first_waits(rooms, heard, event, called, k));
        lemma_unread_alike(rooms, heard, k, list, i);
    }
}

/// Of places that wait there is a first.
proof fn lemma_some_first(
    rooms: Seq<InboxRoom>,
    heard: Seq<Note>,
    event: u64,
    mention: bool,
    j: int,
)
    requires
        0 <= j < heard.len(),
        spec_waits(rooms, heard, event, mention, j),
    ensures
        exists|k: int| spec_first_waits(rooms, heard, event, mention, k),
    decreases j,
{
    if exists|k: int| 0 <= k < j && #[trigger] spec_waits(rooms, heard, event, mention, k) {
        let k = choose|k: int| 0 <= k < j && #[trigger] spec_waits(rooms, heard, event, mention, k);
        lemma_some_first(rooms, heard, event, mention, k);
    } else {
        assert(spec_first_waits(rooms, heard, event, mention, j));
    }
}

/// A message's time has no say in whether it is read.
proof fn lemma_unread_alike(rooms: Seq<InboxRoom>, one: Seq<Note>, i: int, other: Seq<Note>, j: int)
    requires
        spec_shown(rooms, one, i),
        0 <= j < other.len(),
        other[j] == (Note { at: other[j].at, ..one[i] }),
    ensures
        spec_shown(rooms, other, j),
{
    let r = choose|r: int| #[trigger]
        spec_place_of(rooms, one[i].account, one[i].room, r) && spec_notifies(rooms[r], one[i]);
    assert(spec_place_of(rooms, other[j].account, other[j].room, r));
    assert(spec_notifies(rooms[r], other[j]));
    let m = choose|m: int| #[trigger]
        spec_place_of(rooms, one[i].account, one[i].room, m) && !rooms[m].muted;
    assert(spec_place_of(rooms, other[j].account, other[j].room, m));
}

/// Whether the message at place `at` is shown as unread.
fn is_shown(rooms: &[InboxRoom], notes: &[Note], at: usize) -> (shown: bool)
    ensures
        shown == spec_shown(rooms@, notes@, at as int),
{
    if note_read(rooms, notes, at) {
        return false;
    }
    let home = place_of(rooms, notes[at].account, notes[at].room);
    proof {
        let note = notes@[at as int];
        if home < rooms@.len() {
            assert forall|r: int| #[trigger]
                spec_place_of(rooms@, note.account, note.room, r) implies r == home by {
                lemma_place_is_one(rooms@, note, r, home as int);
            }
        }
    }
    home < rooms.len() && !rooms[home].muted
}

/// A room of an account has one place that counts.
proof fn lemma_place_is_one(rooms: Seq<InboxRoom>, note: Note, p: int, q: int)
    requires
        spec_place_of(rooms, note.account, note.room, p),
        spec_place_of(rooms, note.account, note.room, q),
    ensures
        p == q,
{
    if p < q {
        assert(!(rooms[p].account == note.account && rooms[p].room == note.room));
    } else if q < p {
        assert(!(rooms[q].account == note.account && rooms[q].room == note.room));
    }
}

/// The first place of `heard` that [`spec_first_waits`] names.
fn first_waits(rooms: &[InboxRoom], heard: &[Note], event: u64, mention: bool) -> (place: Option<
    usize,
>)
    ensures
        place matches Some(j) ==> spec_first_waits(rooms@, heard@, event, mention, j as int),
        place is None ==> forall|k: int|
            0 <= k < heard@.len() ==> !#[trigger] spec_waits(rooms@, heard@, event, mention, k),
{
    let mut at: usize = 0;
    while at < heard.len()
        invariant
            at <= heard@.len(),
            forall|k: int|
                0 <= k < at ==> !#[trigger] spec_waits(rooms@, heard@, event, mention, k),
        decreases heard@.len() - at,
    {
        let note = heard[at];
        if note.event == event && (!mention || note.mention) && is_shown(rooms, heard, at) {
            return Some(at);
        }
        at += 1;
    }
    None
}

/// The list with each message that is read where it is, and waits in another
/// account, under that account. `heard` is what the profile's other accounts
/// heard, in the accounts' order; what the list has itself may be among it.
///
/// - IB-46: a message that is shown as unread where it is stays there, and so
///   does an entry about what others did to the user. Any other, read there or
///   of a muted account, goes to the first account that it mentions of those
///   it is shown as unread in, or else to the first of these, and stays where
///   there is none. Each keeps its place and its time.
/// - IB-13: the function has no precondition and never panics, and the
///   contract allows one answer.
pub fn handed_on(rooms: &[InboxRoom], notes: &[Note], heard: &[Note]) -> (list: Vec<Note>)
    ensures
        list@.len() == notes@.len(),
        forall|i: int|
            0 <= i < notes@.len() ==> #[trigger] list@[i] == spec_handed(rooms@, notes@, heard@, i),
        // IB-46, case by case.
        forall|i: int|
            0 <= i < notes@.len() ==> (#[trigger] list@[i]).event == notes@[i].event && list@[i].at
                == notes@[i].at,
        forall|i: int|
            0 <= i < notes@.len() && spec_stays(rooms@, notes@, i) ==> #[trigger] list@[i]
                == notes@[i],
        forall|i: int, j: int|
            0 <= i < notes@.len() && !spec_stays(rooms@, notes@, i) && #[trigger] spec_first_waits(
                rooms@,
                heard@,
                notes@[i].event,
                true,
                j,
            ) ==> #[trigger] list@[i] == (Note { at: notes@[i].at, ..heard@[j] }),
        forall|i: int, j: int|
            0 <= i < notes@.len() && !spec_stays(rooms@, notes@, i) && (forall|k: int|
                0 <= k < heard@.len() ==> !#[trigger] spec_waits(
                    rooms@,
                    heard@,
                    notes@[i].event,
                    true,
                    k,
                )) && #[trigger] spec_first_waits(rooms@, heard@, notes@[i].event, false, j)
                ==> #[trigger] list@[i] == (Note { at: notes@[i].at, ..heard@[j] }),
        forall|i: int|
            0 <= i < notes@.len() && (forall|k: int|
                0 <= k < heard@.len() ==> !#[trigger] spec_waits(
                    rooms@,
                    heard@,
                    notes@[i].event,
                    false,
                    k,
                )) ==> #[trigger] list@[i] == notes@[i],
{
    let mut list: Vec<Note> = Vec::new();
    let mut at: usize = 0;
    while at < notes.len()
        invariant
            at <= notes@.len(),
            list@.len() == at,
            forall|i: int|
                0 <= i < at ==> #[trigger] list@[i] == spec_handed(rooms@, notes@, heard@, i),
        decreases notes@.len() - at,
    {
        let note = notes[at];
        let mut now = note;
        if !note.stands && !note.out && !is_shown(rooms, notes, at) {
            let called = first_waits(rooms, heard, note.event, true);
            let to = if called.is_some() {
                called
            } else {
                first_waits(rooms, heard, note.event, false)
            };
            if let Some(j) = to {
                now = Note { at: note.at, ..heard[j] };
            }
        }
        proof {
            lemma_handed(rooms@, notes@, heard@, at as int);
        }
        list.push(now);
        at += 1;
    }
    proof {
        assert forall|i: int| 0 <= i < notes@.len() implies #[trigger] list@[i] == spec_handed(
            rooms@,
            notes@,
            heard@,
            i,
        ) && list@[i].event == notes@[i].event && list@[i].at == notes@[i].at by {
            lemma_handed(rooms@, notes@, heard@, i);
        }
        assert forall|i: int|
            0 <= i < notes@.len() && spec_stays(rooms@, notes@, i) implies #[trigger] list@[i]
            == notes@[i] by {
            lemma_handed(rooms@, notes@, heard@, i);
        }
        assert forall|i: int, j: int|
            0 <= i < notes@.len() && !spec_stays(rooms@, notes@, i) && #[trigger] spec_first_waits(
                rooms@,
                heard@,
                notes@[i].event,
                true,
                j,
            ) implies #[trigger] list@[i] == (Note { at: notes@[i].at, ..heard@[j] }) by {
            lemma_handed(rooms@, notes@, heard@, i);
        }
        assert forall|i: int, j: int|
            0 <= i < notes@.len() && !spec_stays(rooms@, notes@, i) && (forall|k: int|
                0 <= k < heard@.len() ==> !#[trigger] spec_waits(
                    rooms@,
                    heard@,
                    notes@[i].event,
                    true,
                    k,
                )) && #[trigger] spec_first_waits(
                rooms@,
                heard@,
                notes@[i].event,
                false,
                j,
            ) implies #[trigger] list@[i] == (Note { at: notes@[i].at, ..heard@[j] }) by {
            lemma_handed(rooms@, notes@, heard@, i);
        }
        assert forall|i: int|
            0 <= i < notes@.len() && (forall|k: int|
                0 <= k < heard@.len() ==> !#[trigger] spec_waits(
                    rooms@,
                    heard@,
                    notes@[i].event,
                    false,
                    k,
                )) implies #[trigger] list@[i] == notes@[i] by {
            lemma_handed(rooms@, notes@, heard@, i);
        }
    }
    list
}

} // verus!
