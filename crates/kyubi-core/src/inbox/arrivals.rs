// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What an arrival does to the inbox's list (component 110 of
//! [verification.md](../../../../docs/verification.md), IB-2): where the event
//! is held, where a message goes by its time, and what a list that is too long
//! loses.
use super::{MAX_NOTES, Note};
#[cfg(verus_only)]
use super::{
    lemma_held_from, spec_added, spec_by_time, spec_cut, spec_held_from, spec_last_done,
    spec_placed, spec_slot,
};
use vstd::prelude::*;

verus! {

/// The first place that holds a message of the event.
pub(super) fn held_at(notes: &[Note], event: u64) -> (place: Option<usize>)
    ensures
        match place {
            Some(p) => p < notes@.len() && spec_held_from(notes@, event, 0) == Some(p as int),
            None => spec_held_from(notes@, event, 0) is None,
        },
{
    let mut at: usize = 0;
    while at < notes.len()
        invariant
            at <= notes@.len(),
            spec_held_from(notes@, event, 0) == spec_held_from(notes@, event, at as int),
        decreases notes@.len() - at,
    {
        if notes[at].event == event {
            return Some(at);
        }
        at += 1;
    }
    None
}

/// The place a message of the time `at` takes in the list.
fn slot(notes: &[Note], at: u64) -> (place: usize)
    ensures
        place == spec_slot(notes@, at, 0),
        place <= notes@.len(),
{
    let mut place: usize = 0;
    while place < notes.len() && notes[place].at > at
        invariant
            place <= notes@.len(),
            spec_slot(notes@, at, 0) == spec_slot(notes@, at, place as int),
        decreases notes@.len() - place,
    {
        place += 1;
    }
    place
}

/// The list with `new` put in by its time.
pub(super) fn placed(notes: Vec<Note>, new: Note) -> (list: Vec<Note>)
    ensures
        list@ == spec_placed(notes@, new),
{
    let place = slot(notes.as_slice(), new.at);
    let mut list = notes;
    list.insert(place, new);
    list
}

/// The last place whose message is done.
fn last_done(notes: &[Note]) -> (place: Option<usize>)
    ensures
        match place {
            Some(p) => spec_last_done(notes@, notes@.len() as int) == Some(p as int) && p
                < notes@.len(),
            None => spec_last_done(notes@, notes@.len() as int) is None,
        },
{
    let mut upto: usize = notes.len();
    while upto > 0
        invariant
            upto <= notes@.len(),
            spec_last_done(notes@, notes@.len() as int) == spec_last_done(notes@, upto as int),
        decreases upto,
    {
        upto -= 1;
        if notes[upto].done {
            return Some(upto);
        }
    }
    None
}

/// The list cut to [`MAX_NOTES`]: the oldest that are done go first.
pub(super) fn cut(notes: Vec<Note>) -> (list: Vec<Note>)
    ensures
        list@ == spec_cut(notes@),
{
    let mut list = notes;
    while list.len() > MAX_NOTES
        invariant
            spec_cut(notes@) == spec_cut(list@),
        decreases list@.len(),
    {
        match last_done(list.as_slice()) {
            Some(place) => {
                list.remove(place);
            },
            None => {
                list.pop();
            },
        }
    }
    list
}

/// What stands before the place of a time, from a place on, and at it.
pub(super) proof fn lemma_slot(notes: Seq<Note>, at: u64, from: int)
    requires
        0 <= from <= notes.len(),
    ensures
        ({
            let p = spec_slot(notes, at, from);
            &&& from <= p <= notes.len()
            &&& forall|i: int| from <= i < p ==> (#[trigger] notes[i]).at > at
            &&& p < notes.len() ==> notes[p].at <= at
        }),
    decreases notes.len() - from,
{
    if from < notes.len() && notes[from].at > at {
        lemma_slot(notes, at, from + 1);
    }
}

/// What the last message that is done says of those behind it.
proof fn lemma_last_done(notes: Seq<Note>, upto: int)
    requires
        0 <= upto <= notes.len(),
    ensures
        match spec_last_done(notes, upto) {
            Some(d) => {
                &&& 0 <= d < upto
                &&& notes[d].done
                &&& forall|i: int| d < i < upto ==> !(#[trigger] notes[i]).done
            },
            None => forall|i: int| 0 <= i < upto ==> !(#[trigger] notes[i]).done,
        },
    decreases upto,
{
    if upto > 0 && !notes[upto - 1].done {
        lemma_last_done(notes, upto - 1);
    }
}

/// The place of the message that a list too long loses first.
pub(super) open spec fn spec_goes(notes: Seq<Note>) -> int {
    match spec_last_done(notes, notes.len() as int) {
        Some(d) => d,
        None => notes.len() - 1,
    }
}

/// Whether the message at place `d` is the one that goes: the last that is
/// done, or the last of all where none is.
pub(super) open spec fn spec_is_last(notes: Seq<Note>, d: int) -> bool {
    &&& 0 <= d < notes.len()
    &&& forall|i: int| d < i < notes.len() ==> !(#[trigger] notes[i]).done
    &&& notes[d].done || d == notes.len() - 1 && forall|i: int|
        0 <= i < notes.len() ==> !(#[trigger] notes[i]).done
}

/// The message that goes is the only one of which that is so.
pub(super) proof fn lemma_goes(notes: Seq<Note>)
    requires
        notes.len() > 0,
    ensures
        spec_is_last(notes, spec_goes(notes)),
        forall|d: int| #[trigger] spec_is_last(notes, d) ==> d == spec_goes(notes),
{
    lemma_last_done(notes, notes.len() as int);
}

/// One step of the cut.
pub(super) proof fn lemma_cut_step(notes: Seq<Note>)
    ensures
        notes.len() <= 500 ==> spec_cut(notes) == notes,
        notes.len() > 500 ==> spec_cut(notes) == spec_cut(notes.remove(spec_goes(notes))),
{
    if notes.len() > 500 {
        lemma_goes(notes);
        assert(notes.drop_last() =~= notes.remove(notes.len() - 1));
    }
}

/// A list that is cut has as many messages as fit, and stands by time where it
/// did.
pub(super) proof fn lemma_cut(notes: Seq<Note>)
    ensures
        spec_cut(notes).len() == if notes.len() <= 500 {
            notes.len()
        } else {
            500
        },
        spec_by_time(notes) ==> spec_by_time(spec_cut(notes)),
    decreases notes.len(),
{
    lemma_cut_step(notes);
    if notes.len() > 500 {
        lemma_goes(notes);
        lemma_cut(notes.remove(spec_goes(notes)));
    }
}

/// A list that stands by time does so with one message more.
pub(super) proof fn lemma_placed(notes: Seq<Note>, new: Note)
    ensures
        spec_placed(notes, new) == notes.insert(spec_slot(notes, new.at, 0), new),
        spec_placed(notes, new).len() == notes.len() + 1,
        spec_by_time(notes) ==> spec_by_time(spec_placed(notes, new)),
{
    lemma_slot(notes, new.at, 0);
}

/// What an arrival in a list that does not hold its event makes.
pub(super) proof fn lemma_added_new(notes: Seq<Note>, new: Note)
    requires
        forall|i: int| 0 <= i < notes.len() ==> (#[trigger] notes[i]).event != new.event,
    ensures
        spec_added(notes, new) == spec_cut(spec_placed(notes, new)),
        notes.len() < 500 ==> spec_added(notes, new) == spec_placed(notes, new),
        notes.len() == 500 ==> {
            let put = spec_placed(notes, new);
            spec_added(notes, new) == put.remove(spec_goes(put)) && spec_is_last(
                put,
                spec_goes(put),
            )
        },
{
    let put = spec_placed(notes, new);
    lemma_held_from(notes, new.event, 0);
    lemma_placed(notes, new);
    lemma_cut_step(put);
    lemma_goes(put);
    if notes.len() == 500 {
        lemma_cut_step(put.remove(spec_goes(put)));
    }
}

/// What an arrival of an event that is held makes, by its first place.
pub(super) proof fn lemma_added_held(notes: Seq<Note>, new: Note, p: int)
    requires
        0 <= p < notes.len(),
        notes[p].event == new.event,
        forall|i: int| 0 <= i < p ==> (#[trigger] notes[i]).event != new.event,
    ensures
        spec_added(notes, new) == if !new.mention || notes[p].mention {
            notes
        } else if notes[p].account == new.account {
            spec_placed(notes.remove(p), Note { done: notes[p].done, ..new })
        } else {
            spec_placed(notes.remove(p), new)
        },
{
    lemma_held_from(notes, new.event, 0);
}

/// A list that stands by time does so after an arrival.
pub(super) proof fn lemma_added_by_time(notes: Seq<Note>, new: Note)
    requires
        spec_by_time(notes),
    ensures
        spec_by_time(spec_added(notes, new)),
{
    lemma_held_from(notes, new.event, 0);
    match spec_held_from(notes, new.event, 0) {
        Some(at) => {
            lemma_placed(notes.remove(at), new);
            lemma_placed(notes.remove(at), Note { done: notes[at].done, ..new });
        },
        None => {
            lemma_placed(notes, new);
            lemma_cut(spec_placed(notes, new));
        },
    }
}

/// No unread message goes while one that is done is held.
pub(super) proof fn lemma_unread_stays(notes: Seq<Note>, new: Note, i: int, j: int)
    requires
        notes.len() <= 500,
        0 <= i < notes.len(),
        0 <= j < notes.len(),
        !notes[i].done,
        notes[j].done,
        forall|k: int| 0 <= k < notes.len() ==> (#[trigger] notes[k]).event != new.event,
    ensures
        spec_added(notes, new).contains(notes[i]),
{
    let s = spec_slot(notes, new.at, 0);
    let put = spec_placed(notes, new);
    let list = spec_added(notes, new);
    lemma_slot(notes, new.at, 0);
    lemma_added_new(notes, new);
    let at = if i < s {
        i
    } else {
        i + 1
    };
    let other = if j < s {
        j
    } else {
        j + 1
    };
    assert(put[at] == notes[i] && put[other] == notes[j]);
    if notes.len() == 500 {
        let d = spec_goes(put);
        assert(d != at);
        assert(list[if at < d {
            at
        } else {
            at - 1
        }] == notes[i]);
    } else {
        assert(list[at] == notes[i]);
    }
}

/// Whether an arrival is in the list afterwards: the list has room, holds the
/// event, or is full and has a message that is done or no later.
pub(super) open spec fn spec_stays(notes: Seq<Note>, new: Note) -> bool {
    notes.len() < 500 || exists|i: int|
        0 <= i < notes.len() && ((#[trigger] notes[i]).event == new.event || notes.len() == 500
            && !new.done && (notes[i].done || notes[i].at <= new.at))
}

/// After a mention the list holds one, unless it is full of later messages
/// that are not done.
pub(super) proof fn lemma_mention_is_held(notes: Seq<Note>, new: Note)
    requires
        new.mention,
        spec_stays(notes, new),
    ensures
        exists|i: int|
            0 <= i < spec_added(notes, new).len() && (#[trigger] spec_added(notes, new)[i]).event
                == new.event && spec_added(notes, new)[i].mention,
{
    let list = spec_added(notes, new);
    lemma_held_from(notes, new.event, 0);
    match spec_held_from(notes, new.event, 0) {
        Some(p) => {
            lemma_added_held(notes, new, p);
            let rest = notes.remove(p);
            lemma_slot(rest, new.at, 0);
            if notes[p].mention {
                assert(list[p].event == new.event);
            } else {
                assert(list[spec_slot(rest, new.at, 0)].event == new.event);
            }
        },
        None => {
            let s = spec_slot(notes, new.at, 0);
            let put = spec_placed(notes, new);
            lemma_slot(notes, new.at, 0);
            lemma_added_new(notes, new);
            assert(put[s] == new);
            if notes.len() == 500 {
                let i = choose|i: int|
                    0 <= i < notes.len() && ((#[trigger] notes[i]).event == new.event
                        || notes[i].done || notes[i].at <= new.at);
                assert(put[if i < s {
                    i
                } else {
                    i + 1
                }] == notes[i]);
                let d = spec_goes(put);
                assert(d != s);
                assert(list[if s < d {
                    s
                } else {
                    s - 1
                }] == new);
            } else {
                assert(list[s] == new);
            }
        },
    }
}

/// Two messages put into a list by time, the later one first or last: the
/// earlier stands behind both.
proof fn lemma_placed_later(notes: Seq<Note>, later: Note, earlier: Note)
    requires
        spec_by_time(notes),
        later.at > earlier.at,
    ensures
        ({
            let p = spec_slot(notes, later.at, 0);
            let q = spec_slot(notes, earlier.at, 0);
            &&& 0 <= p <= q <= notes.len()
            &&& spec_placed(spec_placed(notes, later), earlier) == notes.insert(p, later).insert(
                q + 1,
                earlier,
            )
            &&& spec_placed(spec_placed(notes, earlier), later) == notes.insert(q, earlier).insert(
                p,
                later,
            )
        }),
{
    let p = spec_slot(notes, later.at, 0);
    let q = spec_slot(notes, earlier.at, 0);
    lemma_slot(notes, later.at, 0);
    lemma_slot(notes, earlier.at, 0);
    if q < p {
        assert(notes[q].at > later.at);
    }
    let a = notes.insert(p, later);
    let b = notes.insert(q, earlier);
    assert forall|i: int| 0 <= i < q + 1 implies (#[trigger] a[i]).at > earlier.at by {
        assert(a[i] == if i < p {
            notes[i]
        } else if i == p {
            later
        } else {
            notes[i - 1]
        });
    }
    lemma_slot_is(a, earlier.at, q + 1);
    assert forall|i: int| 0 <= i < p implies (#[trigger] b[i]).at > later.at by {
        assert(b[i] == notes[i]);
    }
    lemma_slot_is(b, later.at, p);
}

/// Two messages at two places, the one behind put in last or first.
proof fn lemma_inserts_commute(notes: Seq<Note>, one: Note, other: Note, p: int, q: int)
    requires
        0 <= p <= q <= notes.len(),
    ensures
        notes.insert(p, one).insert(q + 1, other) == notes.insert(q, other).insert(p, one),
{
    let a = notes.insert(p, one).insert(q + 1, other);
    let b = notes.insert(q, other).insert(p, one);
    assert forall|i: int| 0 <= i < notes.len() + 2 implies #[trigger] a[i] == b[i] by {
        if i <= p {
        } else if i <= q {
            assert(b[i] == notes[i - 1]);
        } else if i > q + 1 {
            assert(a[i] == notes[i - 2] && b[i] == notes[i - 2]);
        }
    }
    assert(a =~= b);
}

/// Of two messages of different times, the order in which they are put into a
/// list by time has no say.
pub(super) proof fn lemma_placed_twice(notes: Seq<Note>, one: Note, other: Note)
    requires
        spec_by_time(notes),
        one.at != other.at,
    ensures
        spec_placed(spec_placed(notes, one), other) == spec_placed(spec_placed(notes, other), one),
{
    let p = spec_slot(notes, one.at, 0);
    let q = spec_slot(notes, other.at, 0);
    if one.at > other.at {
        lemma_placed_later(notes, one, other);
        lemma_inserts_commute(notes, one, other, p, q);
    } else {
        lemma_placed_later(notes, other, one);
        lemma_inserts_commute(notes, other, one, q, p);
    }
}

/// The place of a time is the only one with later messages before it and none
/// at it.
pub(super) proof fn lemma_slot_is(notes: Seq<Note>, at: u64, p: int)
    requires
        0 <= p <= notes.len(),
        forall|i: int| 0 <= i < p ==> (#[trigger] notes[i]).at > at,
        p < notes.len() ==> notes[p].at <= at,
    ensures
        spec_slot(notes, at, 0) == p,
{
    lemma_slot(notes, at, 0);
}

/// A message that is put in goes at once where it is done and none behind it
/// is, or where it is last and none is done.
proof fn lemma_new_goes(notes: Seq<Note>, new: Note, s: int)
    requires
        0 <= s <= notes.len(),
        forall|i: int| s <= i < notes.len() ==> !(#[trigger] notes[i]).done,
        new.done || s == notes.len() && forall|i: int|
            0 <= i < notes.len() ==> !(#[trigger] notes[i]).done,
    ensures
        spec_goes(notes.insert(s, new)) == s,
        notes.insert(s, new).remove(s) == notes,
{
    let put = notes.insert(s, new);
    lemma_goes(put);
    assert(spec_is_last(put, s));
    assert(put.remove(s) =~= notes);
}

/// The message that would go still does once another is put in that is not
/// behind it, or not done where one is.
proof fn lemma_old_goes(notes: Seq<Note>, new: Note, s: int, d: int, e: int)
    requires
        0 <= s <= notes.len(),
        spec_is_last(notes, d),
        e == if d < s {
            d
        } else {
            d + 1
        },
        new.done ==> s <= d && notes[d].done,
        s == notes.len() ==> notes[d].done,
    ensures
        spec_goes(notes.insert(s, new)) == e,
{
    let put = notes.insert(s, new);
    lemma_goes(put);
    assert(put[e] == notes[d]);
    assert forall|i: int| 0 <= i < put.len() && i != s implies (#[trigger] put[i]) == notes[if i
        < s {
        i
    } else {
        i - 1
    }] by {}
    assert(spec_is_last(put, e));
}

/// One message put in and another taken out, in either order.
proof fn lemma_insert_and_remove(notes: Seq<Note>, new: Note, s: int, d: int)
    requires
        0 <= s <= notes.len(),
        0 <= d < notes.len(),
    ensures
        ({
            let e = if d < s {
                d
            } else {
                d + 1
            };
            let t = if d < s {
                s - 1
            } else {
                s
            };
            notes.insert(s, new).remove(e) == notes.remove(d).insert(t, new)
        }),
{
    let e = if d < s {
        d
    } else {
        d + 1
    };
    let t = if d < s {
        s - 1
    } else {
        s
    };
    let one = notes.insert(s, new).remove(e);
    let other = notes.remove(d).insert(t, new);
    assert forall|i: int| 0 <= i < notes.len() implies #[trigger] one[i] == other[i] by {
        if i == t {
            assert(other[i] == new);
        }
    }
    assert(one =~= other);
}

/// The place of a time once another message is out of the list.
proof fn lemma_slot_in_less(notes: Seq<Note>, at: u64, s: int, d: int, t: int)
    requires
        spec_by_time(notes),
        s == spec_slot(notes, at, 0),
        0 <= d < notes.len(),
        t == if d < s {
            s - 1
        } else {
            s
        },
    ensures
        spec_slot(notes.remove(d), at, 0) == t,
{
    let less = notes.remove(d);
    lemma_slot(notes, at, 0);
    assert forall|i: int| 0 <= i < t implies (#[trigger] less[i]).at > at by {
        assert(less[i] == notes[if i < d {
            i
        } else {
            i + 1
        }]);
    }
    if t < less.len() {
        let k = if t < d {
            t
        } else {
            t + 1
        };
        assert(less[t] == notes[k]);
        assert(notes[s].at >= notes[k].at);
    }
    lemma_slot_is(less, at, t);
}

/// A list one too long that is cut before the next message goes in ends as one
/// that is cut after it.
pub(super) proof fn lemma_cut_before(notes: Seq<Note>, new: Note)
    requires
        spec_by_time(notes),
        notes.len() == 501,
    ensures
        spec_cut(spec_placed(spec_cut(notes), new)) == spec_cut(spec_placed(notes, new)),
{
    let d = spec_goes(notes);
    let less = notes.remove(d);
    let s = spec_slot(notes, new.at, 0);
    lemma_goes(notes);
    lemma_cut_step(notes);
    lemma_cut_step(less);
    lemma_slot(notes, new.at, 0);
    let t = if d < s {
        s - 1
    } else {
        s
    };
    lemma_slot_in_less(notes, new.at, s, d, t);
    lemma_cut_step(notes.insert(s, new));
    lemma_cut_step(less.insert(t, new));
    if new.done && s > d || !new.done && s == 501 && !notes[d].done || new.done && !notes[d].done {
        // The new one goes, before the cut and after it.
        lemma_new_goes(notes, new, s);
        lemma_new_goes(less, new, t);
    } else {
        let e = if d < s {
            d
        } else {
            d + 1
        };
        lemma_old_goes(notes, new, s, d, e);
        lemma_insert_and_remove(notes, new, s, d);
    }
}

/// The same place goes of two lists whose messages are done at the same places.
proof fn lemma_goes_alike(one: Seq<Note>, other: Seq<Note>)
    requires
        one.len() == other.len() > 0,
        forall|i: int| 0 <= i < one.len() ==> (#[trigger] one[i]).done == other[i].done,
    ensures
        spec_goes(one) == spec_goes(other),
{
    lemma_goes(one);
    lemma_goes(other);
    let d = spec_goes(other);
    assert(one[d].done == other[d].done);
    assert forall|i: int| 0 <= i < one.len() && !other[i].done implies !(
    #[trigger] one[i]).done by {}
    assert(spec_is_last(one, d));
}

/// A second arrival of an event that a full list kept, where the message at
/// place `d` went.
proof fn lemma_arrives_again_kept(notes: Seq<Note>, new: Note, again: Note, s: int, d: int)
    requires
        notes.len() == 500,
        spec_by_time(notes),
        spec_no_such(notes, new.event),
        again.event == new.event,
        again.at == new.at,
        again.done == new.done,
        s == spec_slot(notes, new.at, 0),
        0 <= d <= 500,
        d != s,
        spec_added(notes, new) == notes.insert(s, new).remove(d),
        spec_added(notes, again) == notes.insert(s, again).remove(d),
    ensures
        new.mention || !again.mention ==> spec_added(spec_added(notes, new), again) == spec_added(
            notes,
            new,
        ),
        again.mention && !new.mention ==> spec_added(spec_added(notes, new), again) == spec_added(
            notes,
            again,
        ),
{
    let list = spec_added(notes, new);
    let gone = if d < s {
        d
    } else {
        d - 1
    };
    let t = if gone < s {
        s - 1
    } else {
        s
    };
    let rest = notes.remove(gone);
    lemma_slot(notes, new.at, 0);
    lemma_insert_and_remove(notes, new, s, gone);
    lemma_insert_and_remove(notes, again, s, gone);
    lemma_slot_in_less(notes, new.at, s, gone, t);
    assert(list[t] == new);
    assert forall|i: int| 0 <= i < t implies (#[trigger] list[i]).event != again.event by {
        assert(list[i] == rest[i]);
    }
    lemma_added_held(list, again, t);
    assert(rest.insert(t, new).remove(t) =~= rest);
}

/// A second arrival of an event at a full list, for
/// [`lemma_ib2_an_event_is_held_once`](super::lemma_ib2_an_event_is_held_once).
pub(super) proof fn lemma_arrives_again(notes: Seq<Note>, new: Note, again: Note)
    requires
        notes.len() == 500,
        spec_by_time(notes),
        forall|i: int| 0 <= i < notes.len() ==> (#[trigger] notes[i]).event != new.event,
        again.event == new.event,
        again.at == new.at,
    ensures
        (new.mention || !again.mention) && again.done == new.done ==> spec_added(
            spec_added(notes, new),
            again,
        ) == spec_added(notes, new),
        again.mention && !new.mention && again.done == new.done ==> spec_added(
            spec_added(notes, new),
            again,
        ) == spec_added(notes, again),
{
    let list = spec_added(notes, new);
    let s = spec_slot(notes, new.at, 0);
    let put = spec_placed(notes, new);
    let other = spec_placed(notes, again);
    let d = spec_goes(put);
    lemma_added_new(notes, new);
    lemma_added_new(notes, again);
    lemma_slot(notes, new.at, 0);
    if again.done == new.done {
        assert forall|i: int| 0 <= i < 501 implies (#[trigger] other[i]).done == put[i].done by {}
        lemma_goes_alike(other, put);
        if d == s {
            assert(list =~= notes);
            assert(spec_added(notes, again) =~= notes);
        } else {
            lemma_arrives_again_kept(notes, new, again, s, d);
        }
    }
}

/// Two arrivals of events that are not held are both put in and then cut.
pub(super) proof fn lemma_arrives_first(notes: Seq<Note>, one: Note, other: Note)
    requires
        notes.len() <= 500,
        spec_by_time(notes),
        forall|i: int|
            0 <= i < notes.len() ==> (#[trigger] notes[i]).event != one.event && notes[i].event
                != other.event,
        one.event != other.event,
    ensures
        spec_added(spec_added(notes, one), other) == spec_cut(
            spec_placed(spec_placed(notes, one), other),
        ),
{
    let put = spec_placed(notes, one);
    lemma_slot(notes, one.at, 0);
    lemma_placed(notes, one);
    lemma_added_new(notes, one);
    assert forall|i: int| 0 <= i < put.len() implies (#[trigger] put[i]).event != other.event by {}
    lemma_added_new(spec_added(notes, one), other);
    if notes.len() == 500 {
        lemma_cut_before(put, other);
    }
}

/// What is left of a list by time stands by time.
pub(super) proof fn lemma_filter_by_time(notes: Seq<Note>, which: spec_fn(Note) -> bool)
    requires
        spec_by_time(notes),
    ensures
        spec_by_time(notes.filter(which)),
        forall|i: int|
            0 <= i < notes.filter(which).len() ==> notes.contains(
                #[trigger] notes.filter(which)[i],
            ),
    decreases notes.len(),
{
    reveal(Seq::filter);
    if notes.len() > 0 {
        let front = notes.drop_last();
        lemma_filter_by_time(front, which);
        let list = notes.filter(which);
        let before = front.filter(which);
        assert forall|i: int| 0 <= i < list.len() implies notes.contains(#[trigger] list[i])
            && list[i].at >= notes.last().at by {
            if i < before.len() {
                assert(list[i] == before[i]);
                let k = choose|k: int| 0 <= k < front.len() && front[k] == before[i];
                assert(notes[k] == list[i]);
            } else {
                assert(notes[notes.len() - 1] == list[i]);
            }
        }
    }
}

/// Whether `p` is the place of the time `at`.
pub(super) open spec fn spec_is_slot(notes: Seq<Note>, at: u64, p: int) -> bool {
    &&& 0 <= p <= notes.len()
    &&& forall|i: int| 0 <= i < p ==> (#[trigger] notes[i]).at > at
    &&& p < notes.len() ==> notes[p].at <= at
}

/// Whether no message of the list is of the event.
pub(super) open spec fn spec_no_such(notes: Seq<Note>, event: u64) -> bool {
    forall|i: int| 0 <= i < notes.len() ==> (#[trigger] notes[i]).event != event
}

/// Whether `p` is the first place that holds the event.
pub(super) open spec fn spec_first_held(notes: Seq<Note>, event: u64, p: int) -> bool {
    &&& 0 <= p < notes.len()
    &&& notes[p].event == event
    &&& forall|i: int| 0 <= i < p ==> (#[trigger] notes[i]).event != event
}

/// Whether the list holds no event twice.
pub(super) open spec fn spec_once(notes: Seq<Note>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < notes.len() ==> (#[trigger] notes[i]).event != (#[trigger] notes[j]).event
}

/// How many messages an arrival of a new event leaves, and the list where it
/// has room.
pub(super) proof fn lemma_new_with_room(notes: Seq<Note>, new: Note)
    requires
        spec_no_such(notes, new.event),
    ensures
        spec_added(notes, new).len() == if notes.len() < 500 {
            notes.len() + 1
        } else {
            500
        },
        forall|p: int|
            notes.len() < 500 && #[trigger] spec_is_slot(notes, new.at, p) ==> spec_added(
                notes,
                new,
            ) == notes.insert(p, new),
{
    lemma_added_new(notes, new);
    lemma_placed(notes, new);
    lemma_slot(notes, new.at, 0);
    lemma_cut(spec_placed(notes, new));
}

/// What an arrival of a new event leaves of a full list.
pub(super) proof fn lemma_new_in_full(notes: Seq<Note>, new: Note, p: int, d: int)
    requires
        spec_no_such(notes, new.event),
        notes.len() == 500,
        spec_is_slot(notes, new.at, p),
        spec_is_last(notes.insert(p, new), d),
    ensures
        spec_added(notes, new) == notes.insert(p, new).remove(d),
{
    lemma_added_new(notes, new);
    lemma_slot(notes, new.at, 0);
    lemma_goes(notes.insert(p, new));
}

/// What a mention makes of a message that is held and is none.
pub(super) proof fn lemma_takes_over(notes: Seq<Note>, new: Note, p: int, q: int)
    requires
        spec_first_held(notes, new.event, p),
        new.mention,
        !notes[p].mention,
        spec_is_slot(notes.remove(p), new.at, q),
    ensures
        ({
            let list = spec_added(notes, new);
            &&& list.len() == notes.len()
            &&& notes[p].account == new.account ==> list[q] == Note { done: notes[p].done, ..new }
            &&& notes[p].account != new.account ==> list[q] == new
            &&& list.remove(q) == notes.remove(p)
        }),
{
    let rest = notes.remove(p);
    let done = Note { done: notes[p].done, ..new };
    lemma_added_held(notes, new, p);
    lemma_slot_is(rest, new.at, q);
    assert(rest.insert(q, new).remove(q) =~= rest);
    assert(rest.insert(q, done).remove(q) =~= rest);
}

/// An arrival makes no event stand twice.
pub(super) proof fn lemma_added_once(notes: Seq<Note>, new: Note)
    requires
        notes.len() <= 500,
        spec_once(notes),
    ensures
        spec_once(spec_added(notes, new)),
        spec_added(notes, new).len() <= 500,
{
    lemma_held_from(notes, new.event, 0);
    match spec_held_from(notes, new.event, 0) {
        Some(p) => {
            lemma_added_held(notes, new, p);
            lemma_slot(notes.remove(p), new.at, 0);
        },
        None => {
            lemma_added_new(notes, new);
            lemma_new_with_room(notes, new);
            lemma_slot(notes, new.at, 0);
            assert(spec_once(spec_placed(notes, new)));
        },
    }
}

/// A second arrival of an event that is held, for
/// [`lemma_ib2_an_event_is_held_once`](super::lemma_ib2_an_event_is_held_once).
pub(super) proof fn lemma_arrives_again_held(notes: Seq<Note>, new: Note, again: Note, p: int)
    requires
        spec_first_held(notes, new.event, p),
        again.event == new.event,
        spec_once(notes),
    ensures
        new.mention || !again.mention ==> spec_added(spec_added(notes, new), again) == spec_added(
            notes,
            new,
        ),
        again.mention && !new.mention ==> spec_added(spec_added(notes, new), again) == spec_added(
            notes,
            again,
        ),
{
    let list = spec_added(notes, new);
    lemma_added_held(notes, new, p);
    lemma_added_held(notes, again, p);
    if new.mention && !notes[p].mention {
        let rest = notes.remove(p);
        let q = spec_slot(rest, new.at, 0);
        lemma_slot(rest, new.at, 0);
        lemma_takes_over(notes, new, p, q);
        assert(list[q].event == new.event && list[q].mention);
        assert forall|i: int| 0 <= i < q implies (#[trigger] list[i]).event != again.event by {
            assert(list[i] == rest[i]);
        }
        lemma_added_held(list, again, q);
    }
}

/// A second arrival of an event at a list with room, for
/// [`lemma_ib2_an_event_is_held_once`](super::lemma_ib2_an_event_is_held_once).
pub(super) proof fn lemma_arrives_again_new(notes: Seq<Note>, new: Note, again: Note)
    requires
        notes.len() < 500,
        spec_no_such(notes, new.event),
        again.event == new.event,
    ensures
        new.mention || !again.mention ==> spec_added(spec_added(notes, new), again) == spec_added(
            notes,
            new,
        ),
        again.mention && !new.mention && (again.done == new.done || again.account != new.account)
            ==> spec_added(spec_added(notes, new), again) == spec_added(notes, again),
{
    let list = spec_added(notes, new);
    let s = spec_slot(notes, new.at, 0);
    lemma_added_new(notes, new);
    lemma_added_new(notes, again);
    lemma_slot(notes, new.at, 0);
    assert(list[s] == new);
    lemma_added_held(list, again, s);
    assert(list.remove(s) =~= notes);
}

} // verus!
