// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The entries of the inbox that stand until the user has seen to them
//! (component 110 of [verification.md](../../../../docs/verification.md),
//! IB-39; D1081): what an account's list of deletions makes of them
//! ([`notes_of`]), and how they stand among the messages ([`merged`]).
//!
//! The shell holds two things apart: the messages, which
//! [`note_added`](super::note_added), [`receipt_seen`](super::receipt_seen) and
//! [`note_removed`](super::note_removed) change and cut to
//! [`MAX_NOTES`](super::MAX_NOTES), and each account's list of deletions, which
//! [`deletions`](super::deletions) alone changes. It puts the two together each
//! time the inbox is made, and keeps nothing of that. So nothing that happens to
//! the messages takes an entry away, and no entry takes a message's place.
use super::Note;
use super::arrivals::placed;
#[cfg(verus_only)]
use super::arrivals::{lemma_cut, lemma_slot};
use super::deletions::{Deletion, runs};
#[cfg(verus_only)]
use super::deletions::{
    Run, lemma_ib36_in_values, lemma_ib36_one_answer, lemma_runs_apart, spec_by_time, spec_example,
    spec_named, spec_right, spec_runs,
};
#[cfg(verus_only)]
use super::{
    InboxRoom, Receipt, lemma_held_from, spec_added, spec_covered, spec_cut, spec_held_from,
    spec_last_done, spec_marked, spec_notifies, spec_place_of, spec_placed, spec_same_messages,
    spec_slot, spec_unread,
};
use crate::layout::AcctRef;
use vstd::prelude::*;

verus! {

/// IB-39. The entry of a run: one that stands, no mention, not loud and in no
/// thread; known by the run's key, in its room and by its time, and done where
/// the user has seen all of it.
pub closed spec fn spec_note(account: AcctRef, run: Run) -> Note {
    Note {
        event: run.key,
        account,
        room: run.room,
        mention: false,
        loud: false,
        thread: None,
        at: run.at,
        done: run.seen,
        stands: true,
        out: false,
    }
}

/// IB-39. Whether `notes` are the entries of an account's list: one for each run,
/// in the runs' order.
pub closed spec fn spec_notes_of(account: AcctRef, list: Seq<Deletion>, notes: Seq<Note>) -> bool {
    exists|runs: Seq<Run>| #[trigger]
        spec_runs(list, runs) && notes == Seq::new(runs.len(), |k: int| spec_note(account, runs[k]))
}

/// IB-39. The messages with the entries of `standing` among them: each is put in
/// by its time as a message is (IB-2), the last first, so that of one time the
/// entries stand in their order and before the messages. Nothing is cut.
pub closed spec fn spec_merged(notes: Seq<Note>, standing: Seq<Note>) -> Seq<Note>
    decreases standing.len(),
{
    if standing.len() == 0 {
        notes
    } else {
        spec_placed(spec_merged(notes, standing.drop_first()), standing[0])
    }
}

/// IB-39, in literal terms: whether a list stands by its times, none before a
/// later one.
pub open(super) spec fn spec_in_order(notes: Seq<Note>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < notes.len() ==> (#[trigger] notes[i]).at >= (#[trigger] notes[j]).at
}

/// IB-39, in literal terms: whether a list has messages alone.
pub open(super) spec fn spec_messages(notes: Seq<Note>) -> bool {
    forall|i: int| 0 <= i < notes.len() ==> !(#[trigger] notes[i]).stands
}

/// IB-39, in literal terms: whether a list has entries that stand alone.
pub open(super) spec fn spec_entries(notes: Seq<Note>) -> bool {
    forall|i: int| 0 <= i < notes.len() ==> (#[trigger] notes[i]).stands
}

/// The entries of the inbox that an account's list of deletions makes, in the
/// order of [`runs`], one for each: the entry at place `k` covers the deletions of
/// the run at place `k`, which has its count.
///
/// - IB-39: each stands, is no mention, not loud and in no thread. It is known by
///   its run's key, the event that deleted the first of them, and has the room
///   and the time of the newest. It is done where the user has seen all of them.
/// - IB-13: the function has no precondition and never panics.
pub fn notes_of(account: AcctRef, list: &[Deletion]) -> (notes: Vec<Note>)
    ensures
        spec_notes_of(account, list@, notes@),
        // IB-39, in the deletions' own terms. Each entry is made of all of its
        // key, and of no other: the newest gives room and time, and the user
        // has seen each where it is done.
        forall|k: int|
            0 <= k < notes@.len() ==> {
                let note = #[trigger] notes@[k];
                &&& note.stands && !note.mention && !note.loud && note.thread is None
                &&& note.account == account
                &&& note.done <==> forall|i: int|
                    0 <= i < list@.len() && (#[trigger] list@[i]).run == note.event
                        ==> list@[i].seen
                &&& exists|i: int|
                    0 <= i < list@.len() && (#[trigger] list@[i]).run == note.event && note.room
                        == list@[i].room && note.at == list@[i].at && forall|j: int|
                        0 <= j < i ==> (#[trigger] list@[j]).run != note.event
            },
        // Every deletion is in one, and no two have one key.
        forall|i: int|
            0 <= i < list@.len() ==> exists|k: int|
                0 <= k < notes@.len() && (#[trigger] notes@[k]).event == (#[trigger] list@[i]).run,
        forall|j: int, k: int|
            0 <= j < k < notes@.len() ==> (#[trigger] notes@[j]).event != (
            #[trigger] notes@[k]).event,
        // The latest stands first, in a list as the core makes it.
        spec_by_time(list@) ==> spec_in_order(notes@),
{
    let notes = made_of(account, list);
    proof {
        let runs = choose|runs: Seq<Run>| #[trigger]
            spec_runs(list@, runs) && notes@ == Seq::new(
                runs.len(),
                |k: int| spec_note(account, runs[k]),
            );
        lemma_notes_in_words(account, list@, runs, notes@);
    }
    notes
}

/// The entries that an account's list makes.
fn made_of(account: AcctRef, list: &[Deletion]) -> (notes: Vec<Note>)
    ensures
        list@.len() <= usize::MAX,
        spec_notes_of(account, list@, notes@),
{
    let _count = list.len();
    let runs = runs(list);
    let mut notes: Vec<Note> = Vec::with_capacity(runs.len());
    while notes.len() < runs.len()
        invariant
            notes@.len() <= runs@.len(),
            forall|k: int|
                0 <= k < notes@.len() ==> #[trigger] notes@[k] == spec_note(account, runs@[k]),
        decreases runs@.len() - notes@.len(),
    {
        let run = &runs[notes.len()];
        notes.push(
            Note {
                event: run.key,
                account,
                room: run.room,
                mention: false,
                loud: false,
                thread: None,
                at: run.at,
                done: run.seen,
                stands: true,
                out: false,
            },
        );
    }
    proof {
        assert(notes@ =~= Seq::new(runs@.len(), |k: int| spec_note(account, runs@[k])));
    }
    notes
}

/// The messages with the entries of an account's deletions among them, for the
/// groups, the numbers and whatever else is drawn. `notes` are the messages, or
/// what an earlier call for another account answered; `standing` is what
/// [`notes_of`] answered.
///
/// It is made anew each time and never kept as the list of messages: an entry in
/// that list would count for one of its [`MAX_NOTES`](super::MAX_NOTES).
///
/// - IB-39: every message and every entry is there, and nothing else, however many
///   there are. The messages keep their order, and so do the entries where they
///   stand by time. A list by time stays one, whatever the entries' order; of one
///   time an entry stands before a message.
/// - IB-13: the function has no precondition and never panics.
pub fn merged(notes: Vec<Note>, standing: &[Note]) -> (all: Vec<Note>)
    ensures
        all@ == spec_merged(notes@, standing@),
        // IB-39, in literal terms.
        all@.len() == notes@.len() + standing@.len(),
        forall|i: int| 0 <= i < notes@.len() ==> all@.contains(#[trigger] notes@[i]),
        forall|i: int| 0 <= i < standing@.len() ==> all@.contains(#[trigger] standing@[i]),
        forall|k: int|
            0 <= k < all@.len() ==> notes@.contains(#[trigger] all@[k]) || standing@.contains(
                all@[k],
            ),
        spec_in_order(notes@) ==> spec_in_order(all@),
        spec_entries(standing@) ==> all@.filter(|note: Note| !note.stands) == notes@.filter(
            |note: Note| !note.stands,
        ),
        spec_messages(notes@) && spec_entries(standing@) && spec_in_order(standing@)
            ==> all@.filter(|note: Note| note.stands) == standing@,
{
    let ghost messages = notes@;
    let mut all = notes;
    let mut left: usize = standing.len();
    proof {
        assert(standing@.skip(left as int) =~= Seq::empty());
    }
    while left > 0
        invariant
            left <= standing@.len(),
            all@ == spec_merged(messages, standing@.skip(left as int)),
        decreases left,
    {
        left -= 1;
        proof {
            assert(standing@.skip(left as int).drop_first() =~= standing@.skip(left + 1));
        }
        all = placed(all, standing[left]);
    }
    proof {
        assert(standing@.skip(0) =~= standing@);
        lemma_merged_in_words(messages, standing@);
        if spec_in_order(messages) {
            lemma_merged_in_order(messages, standing@);
        }
        if spec_entries(standing@) {
            lemma_the_messages_stay(messages, standing@);
            if spec_messages(messages) && spec_in_order(standing@) {
                lemma_the_entries_stay(messages, standing@);
            }
        }
    }
    all
}

/// Whether an entry is made of all deletions of its key, and of no other: the
/// newest gives room and time, and the user has seen each where it is done.
spec fn spec_made_of(list: Seq<Deletion>, note: Note) -> bool {
    &&& note.done <==> forall|i: int|
        0 <= i < list.len() && (#[trigger] list[i]).run == note.event ==> list[i].seen
    &&& exists|i: int|
        0 <= i < list.len() && (#[trigger] list[i]).run == note.event && note.room == list[i].room
            && note.at == list[i].at && forall|j: int|
            0 <= j < i ==> (#[trigger] list[j]).run != note.event
}

/// What the entries of an account's list are, in the deletions' own terms.
proof fn lemma_notes_in_words(
    account: AcctRef,
    list: Seq<Deletion>,
    runs: Seq<Run>,
    notes: Seq<Note>,
)
    requires
        list.len() <= usize::MAX,
        spec_runs(list, runs),
        notes == Seq::new(runs.len(), |k: int| spec_note(account, runs[k])),
    ensures
        forall|k: int| 0 <= k < notes.len() ==> spec_made_of(list, #[trigger] notes[k]),
        forall|i: int|
            0 <= i < list.len() ==> exists|k: int|
                0 <= k < notes.len() && (#[trigger] notes[k]).event == (#[trigger] list[i]).run,
        forall|j: int, k: int|
            0 <= j < k < notes.len() ==> (#[trigger] notes[j]).event != (#[trigger] notes[k]).event,
        spec_by_time(list) ==> spec_in_order(notes),
{
    hide(spec_by_time);
    hide(spec_right);
    lemma_runs_apart(list, runs);
    assert forall|k: int| 0 <= k < notes.len() implies spec_made_of(list, #[trigger] notes[k]) by {
        assert(spec_right(list, runs[k]));
        lemma_a_note_of_a_run(account, list, runs[k]);
    }
    assert forall|i: int| 0 <= i < list.len() implies exists|k: int|
        0 <= k < notes.len() && (#[trigger] notes[k]).event == (#[trigger] list[i]).run by {
        assert(spec_named(runs, list[i].run));
        let k = choose|k: int| 0 <= k < runs.len() && (#[trigger] runs[k]).key == list[i].run;
        assert(notes[k].event == list[i].run);
    }
}

/// The entry of a run is made of its deletions.
proof fn lemma_a_note_of_a_run(account: AcctRef, list: Seq<Deletion>, run: Run)
    requires
        list.len() <= usize::MAX,
        spec_right(list, run),
    ensures
        spec_made_of(list, spec_note(account, run)),
{
    lemma_the_first_of_a_run(list, run);
    assert(list[run.places@[0] as int].run == run.key);
}

/// The first place of a run has an entry of it, and none before has.
proof fn lemma_the_first_of_a_run(list: Seq<Deletion>, run: Run)
    requires
        list.len() <= usize::MAX,
        spec_right(list, run),
    ensures
        run.places@[0] < list.len(),
        list[run.places@[0] as int].run == run.key,
        forall|j: int| 0 <= j < run.places@[0] ==> (#[trigger] list[j]).run != run.key,
{
    let places = run.places@;
    assert(places.contains(places[0]));
    assert forall|j: int| 0 <= j < places[0] implies (#[trigger] list[j]).run != run.key by {
        if list[j].run == run.key {
            assert(places.contains(j as usize));
            let a = choose|a: int| 0 <= a < places.len() && places[a] == j as usize;
            assert(places[0] <= places[a]);
        }
    }
}

/// What the merged list holds, in literal terms.
proof fn lemma_merged_in_words(notes: Seq<Note>, standing: Seq<Note>)
    ensures
        ({
            let all = spec_merged(notes, standing);
            &&& all.len() == notes.len() + standing.len()
            &&& forall|i: int| 0 <= i < notes.len() ==> all.contains(#[trigger] notes[i])
            &&& forall|i: int| 0 <= i < standing.len() ==> all.contains(#[trigger] standing[i])
            &&& forall|k: int|
                0 <= k < all.len() ==> notes.contains(#[trigger] all[k]) || standing.contains(
                    all[k],
                )
        }),
    decreases standing.len(),
{
    if standing.len() > 0 {
        let rest = standing.drop_first();
        let had = spec_merged(notes, rest);
        let new = standing[0];
        let p = spec_slot(had, new.at, 0);
        lemma_merged_in_words(notes, rest);
        lemma_slot(had, new.at, 0);
        let all = had.insert(p, new);
        assert(all[p] == new);
        assert forall|note: Note| #[trigger] had.contains(note) implies all.contains(note) by {
            let i = choose|i: int| 0 <= i < had.len() && had[i] == note;
            assert(all[if i < p {
                i
            } else {
                i + 1
            }] == note);
        }
        assert forall|i: int| 0 <= i < standing.len() implies all.contains(
            #[trigger] standing[i],
        ) by {
            if i > 0 {
                assert(rest[i - 1] == standing[i]);
            }
        }
        assert forall|k: int| 0 <= k < all.len() implies notes.contains(#[trigger] all[k])
            || standing.contains(all[k]) by {
            if k == p {
                assert(standing.contains(standing[0]));
            } else {
                let i = if k < p {
                    k
                } else {
                    k - 1
                };
                assert(all[k] == had[i]);
                if rest.contains(had[i]) {
                    let j = choose|j: int| 0 <= j < rest.len() && rest[j] == had[i];
                    assert(standing[j + 1] == had[i]);
                }
            }
        }
    }
}

/// The merged list stands by time where the messages do.
proof fn lemma_merged_in_order(notes: Seq<Note>, standing: Seq<Note>)
    requires
        spec_in_order(notes),
    ensures
        spec_in_order(spec_merged(notes, standing)),
    decreases standing.len(),
{
    if standing.len() > 0 {
        let had = spec_merged(notes, standing.drop_first());
        let new = standing[0];
        let p = spec_slot(had, new.at, 0);
        lemma_merged_in_order(notes, standing.drop_first());
        lemma_slot(had, new.at, 0);
        let all = had.insert(p, new);
        assert forall|i: int, j: int| 0 <= i < j < all.len() implies (#[trigger] all[i]).at >= (
        #[trigger] all[j]).at by {
            if i == p {
                assert(had[p].at >= had[j - 1].at);
            }
        }
    }
}

/// What is kept of a list with one put in.
proof fn lemma_filter_insert(notes: Seq<Note>, p: int, new: Note, keeps: spec_fn(Note) -> bool)
    requires
        0 <= p <= notes.len(),
    ensures
        notes.filter(keeps) == notes.take(p).filter(keeps) + notes.skip(p).filter(keeps),
        notes.insert(p, new).filter(keeps) == notes.take(p).filter(keeps) + (if keeps(new) {
            seq![new]
        } else {
            Seq::empty()
        }) + notes.skip(p).filter(keeps),
{
    let (before, after) = (notes.take(p), notes.skip(p));
    let one = seq![new];
    assert(notes =~= before + after);
    assert(notes.insert(p, new) =~= before + one + after);
    Seq::filter_distributes_over_add(before, after, keeps);
    Seq::filter_distributes_over_add(before + one, after, keeps);
    Seq::filter_distributes_over_add(before, one, keeps);
    reveal_with_fuel(Seq::filter, 2);
    assert(one.drop_last() =~= Seq::empty());
    assert(one.filter(keeps) =~= if keeps(new) {
        one
    } else {
        Seq::empty()
    });
    assert(before.filter(keeps) + Seq::empty() =~= before.filter(keeps));
}

/// The messages of the merged list are those there were.
proof fn lemma_the_messages_stay(notes: Seq<Note>, standing: Seq<Note>)
    requires
        spec_entries(standing),
    ensures
        spec_merged(notes, standing).filter(|note: Note| !note.stands) == notes.filter(
            |note: Note| !note.stands,
        ),
    decreases standing.len(),
{
    if standing.len() > 0 {
        let rest = standing.drop_first();
        let had = spec_merged(notes, rest);
        let new = standing[0];
        let p = spec_slot(had, new.at, 0);
        let keeps = |note: Note| !note.stands;
        lemma_the_messages_stay(notes, rest);
        lemma_slot(had, new.at, 0);
        lemma_filter_insert(had, p, new, keeps);
        assert(had.take(p).filter(keeps) + Seq::empty() =~= had.take(p).filter(keeps));
    }
}

/// The entries of the merged list are those given, in their order.
proof fn lemma_the_entries_stay(notes: Seq<Note>, standing: Seq<Note>)
    requires
        spec_messages(notes),
        spec_entries(standing),
        spec_in_order(standing),
    ensures
        spec_merged(notes, standing).filter(|note: Note| note.stands) == standing,
    decreases standing.len(),
{
    let keeps = |note: Note| note.stands;
    if standing.len() == 0 {
        lemma_none_kept(notes, keeps);
        assert(standing =~= Seq::empty());
    } else {
        let rest = standing.drop_first();
        let had = spec_merged(notes, rest);
        let new = standing[0];
        let p = spec_slot(had, new.at, 0);
        lemma_the_entries_stay(notes, rest);
        lemma_merged_in_words(notes, rest);
        lemma_slot(had, new.at, 0);
        lemma_filter_insert(had, p, new, keeps);
        assert forall|i: int| 0 <= i < p implies !keeps(#[trigger] had.take(p)[i]) by {
            let note = had[i];
            assert(note.at > new.at);
            if rest.contains(note) {
                let j = choose|j: int| 0 <= j < rest.len() && rest[j] == note;
                assert(standing[0].at >= standing[j + 1].at);
            }
        }
        lemma_none_kept(had.take(p), keeps);
        assert(Seq::empty() + seq![new] + rest =~= standing);
        assert(Seq::<Note>::empty() + had.skip(p).filter(keeps) =~= had.skip(p).filter(keeps));
    }
}

/// Of a list in which none is to be kept nothing is left.
proof fn lemma_none_kept(notes: Seq<Note>, keeps: spec_fn(Note) -> bool)
    requires
        forall|i: int| 0 <= i < notes.len() ==> !keeps(#[trigger] notes[i]),
    ensures
        notes.filter(keeps) == Seq::<Note>::empty(),
    decreases notes.len(),
{
    reveal(Seq::filter);
    if notes.len() > 0 {
        assert(!keeps(notes[notes.len() - 1]));
        lemma_none_kept(notes.drop_last(), keeps);
    }
}

/// IB-39. No other entries than one list of them are a list's: the contract of
/// [`notes_of`] allows one answer.
pub proof fn lemma_ib39_one_answer(
    account: AcctRef,
    list: Seq<Deletion>,
    one: Seq<Note>,
    other: Seq<Note>,
)
    requires
        list.len() <= usize::MAX,
        spec_notes_of(account, list, one),
        spec_notes_of(account, list, other),
    ensures
        one == other,
{
    let a = choose|runs: Seq<Run>| #[trigger]
        spec_runs(list, runs) && one == Seq::new(runs.len(), |k: int| spec_note(account, runs[k]));
    let b = choose|runs: Seq<Run>| #[trigger]
        spec_runs(list, runs) && other == Seq::new(
            runs.len(),
            |k: int| spec_note(account, runs[k]),
        );
    lemma_ib36_one_answer(list, a, b);
    assert(one =~= other) by {
        assert forall|k: int| 0 <= k < one.len() implies one[k] == other[k] by {
            assert(a[k].key == b[k].key);
        }
    }
}

/// IB-39, beside IB-2, IB-3 and IB-14: a list of messages holds messages alone
/// after whatever is done to it: a message that arrives, also where the list is
/// full; a receipt; and an event that is taken out, or an account.
pub proof fn lemma_ib39_messages_stay_messages(
    notes: Seq<Note>,
    new: Note,
    account: AcctRef,
    room: u64,
    receipt: Receipt,
    at: u64,
    keeps: spec_fn(Note) -> bool,
)
    requires
        spec_messages(notes),
        !new.stands,
    ensures
        spec_messages(spec_added(notes, new)),
        spec_messages(
            notes.map_values(
                |note: Note| spec_marked(note, spec_covered(note, account, room, receipt, at)),
            ),
        ),
        spec_messages(notes.filter(keeps)),
{
    lemma_held_from(notes, new.event, 0);
    match spec_held_from(notes, new.event, 0) {
        Some(p) => {
            let less = notes.remove(p);
            lemma_placed_messages(less, Note { done: notes[p].done, ..new });
            lemma_placed_messages(less, new);
        },
        None => {
            lemma_placed_messages(notes, new);
            lemma_cut_messages(spec_placed(notes, new));
        },
    }
    lemma_filter_messages(notes, keeps);
}

/// A message put in among messages.
proof fn lemma_placed_messages(notes: Seq<Note>, new: Note)
    requires
        spec_messages(notes),
        !new.stands,
    ensures
        spec_messages(spec_placed(notes, new)),
{
    lemma_slot(notes, new.at, 0);
}

/// Messages of which the last go.
proof fn lemma_cut_messages(notes: Seq<Note>)
    requires
        spec_messages(notes),
    ensures
        spec_messages(spec_cut(notes)),
    decreases notes.len(),
{
    if notes.len() > 500 {
        match spec_last_done(notes, notes.len() as int) {
            Some(p) => if 0 <= p < notes.len() {
                lemma_cut_messages(notes.remove(p));
            },
            None => lemma_cut_messages(notes.drop_last()),
        }
    }
}

/// Messages of which some are kept.
proof fn lemma_filter_messages(notes: Seq<Note>, keeps: spec_fn(Note) -> bool)
    requires
        spec_messages(notes),
    ensures
        spec_messages(notes.filter(keeps)),
    decreases notes.len(),
{
    reveal(Seq::filter);
    if notes.len() > 0 {
        lemma_filter_messages(notes.drop_last(), keeps);
        assert(!notes[notes.len() - 1].stands);
    }
}

/// IB-39, over time: whatever the list of messages was and has become, the
/// entries that stand among them are the same, all of them, in their order. So no
/// arrival, no receipt, no deletion, also of the event that an entry is known by,
/// and no full list takes one away, changes one or moves one past another.
pub proof fn lemma_ib39_nothing_that_messages_do_touches_an_entry(
    before: Seq<Note>,
    after: Seq<Note>,
    standing: Seq<Note>,
)
    requires
        spec_messages(before) && spec_messages(after),
        spec_entries(standing) && spec_in_order(standing),
    ensures
        spec_merged(before, standing).filter(|note: Note| note.stands) == standing,
        spec_merged(after, standing).filter(|note: Note| note.stands) == standing,
{
    lemma_the_entries_stay(before, standing);
    lemma_the_entries_stay(after, standing);
}

/// IB-39, beside IB-37: in the merged list an entry of a room that is there is
/// unread exactly until it is done, however the room is set; and the messages are
/// those that were given, so that the entries have no say in what is next and in
/// what takes a receipt.
pub proof fn lemma_ib39_an_entry_waits_among_the_messages(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    standing: Seq<Note>,
    i: int,
    r: int,
)
    requires
        spec_entries(standing),
        0 <= i < standing.len(),
        spec_place_of(rooms, standing[i].account, standing[i].room, r),
    ensures
        exists|k: int|
            0 <= k < spec_merged(notes, standing).len() && spec_merged(notes, standing)[k]
                == standing[i] && #[trigger] spec_unread(rooms, spec_merged(notes, standing), k)
                == !standing[i].done,
        spec_same_messages(notes, spec_merged(notes, standing)),
{
    let all = spec_merged(notes, standing);
    lemma_merged_in_words(notes, standing);
    assert(all.contains(standing[i]));
    let k = choose|k: int| 0 <= k < all.len() && all[k] == standing[i];
    assert(spec_notifies(rooms[r], all[k]));
    assert(spec_unread(rooms, all, k) == !standing[i].done);
    assert forall|j: int| 0 <= j < all.len() && !(#[trigger] all[j]).stands implies notes.contains(
        all[j],
    ) by {
        if standing.contains(all[j]) {
            let q = choose|q: int| 0 <= q < standing.len() && standing[q] == all[j];
        }
    }
}

/// An entry that stands, for the examples: the one known by `event` in a room, of
/// a time, and seen or not.
pub closed spec fn spec_standing(
    account: AcctRef,
    event: u64,
    room: u64,
    at: u64,
    done: bool,
) -> Note {
    Note {
        event,
        account,
        room,
        mention: false,
        loud: false,
        thread: None,
        at,
        done,
        stands: true,
        out: false,
    }
}

/// IB-39 in values: the entries of the example of IB-36. The two of room 1 are
/// known by the events 105 and 101, and stand by the times of their newest; the
/// older of the two is done.
pub proof fn lemma_ib39_in_values(account: AcctRef, standing: Seq<Note>)
    requires
        spec_notes_of(account, spec_example(), standing),
    ensures
        standing == seq![
            spec_standing(account, 105, 1, 50, false),
            spec_standing(account, 101, 1, 40, true),
            spec_standing(account, 103, 2, 30, false),
        ],
{
    hide(spec_runs);
    let runs = choose|runs: Seq<Run>| #[trigger]
        spec_runs(spec_example(), runs) && standing == Seq::new(
            runs.len(),
            |k: int| spec_note(account, runs[k]),
        );
    lemma_ib36_in_values(runs);
    assert(standing =~= seq![
        spec_standing(account, 105, 1, 50, false),
        spec_standing(account, 101, 1, 40, true),
        spec_standing(account, 103, 2, 30, false),
    ]);
}

/// IB-39 in values: three entries among three messages of the times 60, 40 and 20.
/// Each goes to its time, and before the message of the same time.
pub proof fn lemma_ib39_among_messages_in_values(account: AcctRef)
    ensures
        ({
            let said = |event: u64, at: u64|
                Note { stands: false, ..spec_standing(account, event, 1, at, false) };
            let messages = seq![said(9, 60), said(8, 40), said(7, 20)];
            let a = spec_standing(account, 105, 1, 50, false);
            let b = spec_standing(account, 101, 1, 40, true);
            let c = spec_standing(account, 103, 2, 30, false);
            let d = spec_standing(account, 102, 2, 30, false);
            &&& spec_merged(messages, seq![a, b, c]) == seq![
                said(9, 60),
                a,
                b,
                said(8, 40),
                c,
                said(7, 20),
            ]
            &&& spec_merged(Seq::empty(), seq![c, d]) == seq![c, d]
            &&& spec_merged(messages, Seq::empty()) == messages
        }),
{
    let said = |event: u64, at: u64|
        Note { stands: false, ..spec_standing(account, event, 1, at, false) };
    let (x, y, z) = (said(9, 60), said(8, 40), said(7, 20));
    let messages = seq![x, y, z];
    let a = spec_standing(account, 105, 1, 50, false);
    let b = spec_standing(account, 101, 1, 40, true);
    let c = spec_standing(account, 103, 2, 30, false);
    let d = spec_standing(account, 102, 2, 30, false);
    let none = Seq::<Note>::empty();
    lemma_one_more(messages, none, c, 2);
    assert(messages.insert(2, c) =~= seq![x, y, c, z]);
    lemma_one_more(messages, seq![c], b, 1);
    assert(seq![x, y, c, z].insert(1, b) =~= seq![x, b, y, c, z]);
    assert(seq![b] + seq![c] =~= seq![b, c]);
    lemma_one_more(messages, seq![b, c], a, 1);
    assert(seq![x, b, y, c, z].insert(1, a) =~= seq![x, a, b, y, c, z]);
    assert(seq![a] + seq![b, c] =~= seq![a, b, c]);
    lemma_one_more(none, none, d, 0);
    assert(none.insert(0, d) =~= seq![d]);
    lemma_one_more(none, seq![d], c, 0);
    assert(seq![d].insert(0, c) =~= seq![c, d]);
    assert(seq![c] + seq![d] =~= seq![c, d]);
    assert(seq![c] + none =~= seq![c] && seq![d] + none =~= seq![d]);
}

/// Where one entry more goes, whose place is known.
proof fn lemma_one_more(notes: Seq<Note>, rest: Seq<Note>, new: Note, p: int)
    requires
        0 <= p <= spec_merged(notes, rest).len(),
        forall|i: int| 0 <= i < p ==> (#[trigger] spec_merged(notes, rest)[i]).at > new.at,
        p < spec_merged(notes, rest).len() ==> spec_merged(notes, rest)[p].at <= new.at,
    ensures
        spec_merged(notes, seq![new] + rest) == spec_merged(notes, rest).insert(p, new),
{
    let had = spec_merged(notes, rest);
    let all = seq![new] + rest;
    lemma_slot(had, new.at, 0);
    assert(all.drop_first() =~= rest);
    assert(all[0] == new);
    let q = spec_slot(had, new.at, 0);
    assert(q == p) by {
        if q < p {
            assert(had[q].at > new.at);
        }
        if p < q {
            assert(had[p].at > new.at);
        }
    }
}

/// IB-39 in values: a full list of messages that are all unread keeps all its 500
/// and has an entry more, wherever that stands; and a message that arrives then
/// takes the place of the oldest message, never of the entry.
pub proof fn lemma_ib39_beside_a_full_list(notes: Seq<Note>, new: Note, entry: Note)
    requires
        notes.len() == 500,
        spec_messages(notes),
        !new.stands && entry.stands,
        spec_held_from(notes, new.event, 0) is None,
    ensures
        spec_merged(notes, seq![entry]).len() == 501,
        spec_merged(spec_added(notes, new), seq![entry]).len() == 501,
        spec_merged(notes, seq![entry]).contains(entry),
        spec_merged(spec_added(notes, new), seq![entry]).contains(entry),
{
    let standing = seq![entry];
    lemma_merged_in_words(notes, standing);
    lemma_merged_in_words(spec_added(notes, new), standing);
    assert(standing[0] == entry);
    lemma_held_from(notes, new.event, 0);
    lemma_slot(notes, new.at, 0);
    lemma_cut(spec_placed(notes, new));
}

} // verus!
