// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which rooms the browser of a space lists while the homeserver's answer is
//! on its way, and after it (D1440).
//!
//! Component 248 of [verification.md](../../../docs/verification.md),
//! properties CH-1 to CH-7.
//!
//! A homeserver can take ten seconds and more to say what is in a space. So
//! the browser draws at once what the account holds, and each page of the
//! answer fills in the rest. [`space_rows`] says which rooms have a row, in
//! which order, where the facts of each come from, and how many rooms are
//! still waited for. [`kept_next`] says what of the answer is kept on disk
//! for the next time. Which account may ask for a page is
//! [`space`](crate::space)'s.
//!
//! Rooms are the account's interned keys, never room IDs.
use crate::room_list::Membership;
use vstd::prelude::*;

verus! {

/// What is known of a space and its rooms at one time: the arguments of
/// [`space_rows`], with the space's state only where it counts.
pub ghost struct Known {
    /// The rooms that the space's state names, or `None` where it does not
    /// count.
    pub state: Option<Seq<u64>>,
    /// What the account holds of rooms.
    pub held: Seq<HeldRoom>,
    /// The rooms that the pages listed so far.
    pub paged: Seq<u64>,
    /// The rooms of the answer that was kept.
    pub kept: Seq<u64>,
    /// Whether the last page was loaded.
    pub whole: bool,
}

/// CH-2. The rooms that the space's own state names, where that state counts:
/// the account's store has it, and the account is in the space.
pub open spec fn spec_state(named: Option<&[u64]>, space: Option<Membership>) -> Option<Seq<u64>> {
    match (named, space) {
        (Some(rooms), Some(Membership::Joined)) => Some(rooms@),
        _ => None,
    }
}

/// CH-4. The rooms of the space's state as a list, which is empty where the
/// state does not count.
pub open spec fn spec_named(state: Option<Seq<u64>>) -> Seq<u64> {
    match state {
        Some(rooms) => rooms,
        None => Seq::empty(),
    }
}

/// CH-2 and CH-3. Whether the account has joined a room: what the first entry
/// of `held` that names the room says.
pub closed spec fn spec_joined(held: Seq<HeldRoom>, room: u64) -> bool
    decreases held.len(),
{
    if held.len() == 0 {
        false
    } else if held[0].room == room {
        held[0].membership is Joined
    } else {
        spec_joined(held.skip(1), room)
    }
}

/// CH-2. Whether a room has a row: a page listed it; or the state names it and
/// the account is in it; or the answer is not whole, the kept one has it, and
/// the state, where it counts, names it.
pub closed spec fn spec_shown(known: Known, room: u64) -> bool {
    ||| known.paged.contains(room)
    ||| known.state is Some && known.state->0.contains(room) && spec_joined(known.held, room)
    ||| !known.whole && known.kept.contains(room) && (known.state is Some
        ==> known.state->0.contains(room))
}

/// CH-3. Where the facts of a room's row come from: the newest there are.
pub closed spec fn spec_source(known: Known, room: u64) -> Source {
    if spec_joined(known.held, room) {
        Source::Own
    } else if known.paged.contains(room) {
        Source::Page
    } else {
        Source::Kept
    }
}

/// CH-1 and CH-4. The rows of those of `rooms` that have one, each where
/// `rooms` names it first.
pub closed spec fn spec_rows(known: Known, rooms: Seq<u64>) -> Seq<ListRow>
    decreases rooms.len(),
{
    if rooms.len() == 0 {
        Seq::empty()
    } else {
        let before = rooms.drop_last();
        let room = rooms.last();
        let rows = spec_rows(known, before);
        if spec_shown(known, room) && !before.contains(room) {
            rows.push(ListRow { room, from: spec_source(known, room) })
        } else {
            rows
        }
    }
}

/// CH-1 to CH-4. The rows of a space's list: the rooms of its state, then
/// those of the pages, then those that were kept.
pub closed spec fn spec_space_rows(known: Known) -> Seq<ListRow> {
    spec_rows(known, spec_named(known.state) + known.paged + known.kept)
}

/// CH-5. How many different ones of `rooms` have no row.
pub closed spec fn spec_without_row(known: Known, rooms: Seq<u64>) -> nat
    decreases rooms.len(),
{
    if rooms.len() == 0 {
        0
    } else {
        let before = rooms.drop_last();
        let room = rooms.last();
        let count = spec_without_row(known, before);
        if !spec_shown(known, room) && !before.contains(room) {
            count + 1
        } else {
            count
        }
    }
}

/// CH-5. How many rooms are still waited for: those that the state names and
/// that have no row, until the answer is whole.
pub closed spec fn spec_waiting(known: Known) -> nat {
    if known.whole {
        0
    } else {
        spec_without_row(known, spec_named(known.state))
    }
}

/// CH-6. What is kept after a page: what the browser of a space would list
/// that the account holds nothing of, cut to the first `most` rows.
pub closed spec fn spec_kept_next(paged: Seq<u64>, kept: Seq<u64>, whole: bool, most: nat) -> Seq<
    ListRow,
> {
    let rows = spec_space_rows(Known { state: None, held: Seq::empty(), paged, kept, whole });
    if rows.len() <= most {
        rows
    } else {
        rows.take(most as int)
    }
}

/// CH-3. Whether entry `h` of what the account holds is the first that names a
/// room.
pub open spec fn spec_first_entry(held: Seq<HeldRoom>, room: u64, h: int) -> bool {
    0 <= h < held.len() && held[h].room == room && forall|g: int|
        0 <= g < h ==> (#[trigger] held[g]).room != room
}

/// The rooms of some rows, in their order.
pub open spec fn spec_rooms(rows: Seq<ListRow>) -> Seq<u64> {
    Seq::new(rows.len(), |i: int| rows[i].room)
}

/// CH-4. Whether a list names room `a` before it first names `b`, if it names
/// `b` at all.
pub open spec fn spec_before(list: Seq<u64>, a: u64, b: u64) -> bool {
    exists|p: int|
        0 <= p < list.len() && #[trigger] list[p] == a && forall|q: int|
            0 <= q <= p ==> #[trigger] list[q] != b
}

/// CH-4. Whether the row of room `a` belongs above that of `b`: where the
/// state names either, as it has them, and so above every room it does not
/// name; else the same with the pages; else as the kept answer has them.
pub open spec fn spec_above(
    named: Seq<u64>,
    paged: Seq<u64>,
    kept: Seq<u64>,
    a: u64,
    b: u64,
) -> bool {
    if named.contains(a) || named.contains(b) {
        spec_before(named, a, b)
    } else if paged.contains(a) || paged.contains(b) {
        spec_before(paged, a, b)
    } else {
        spec_before(kept, a, b)
    }
}

/// Where the facts that a row shows of its room come from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The account's own store, which follows a room it is in.
    Own,
    /// A page of the homeserver's answer that this browser loaded.
    Page,
    /// The homeserver's last answer, as it was kept on disk.
    Kept,
}

/// One room that the account's client knows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct HeldRoom {
    /// The room, as the account's interned key.
    pub room: u64,
    /// The account's membership of it.
    pub membership: Membership,
}

/// One row of a space's list.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ListRow {
    /// The room, as the account's interned key.
    pub room: u64,
    /// Where what the row says of it comes from.
    pub from: Source,
}

/// What the browser of a space lists.
#[derive(Clone, PartialEq, Eq)]
pub struct SpaceRows {
    /// The rows, from the top.
    pub rows: Vec<ListRow>,
    /// How many more rooms the space names, of which nothing is known yet.
    pub waiting: usize,
}

/// Decides the rows of a space's list, and how many rooms are still waited
/// for.
///
/// `named` is what the space's own state names, in the space's order, or
/// `None` where the account's store has no such state. It counts only where
/// the account is in the space, which `space`, its membership of it, says.
/// `held` is what the account's client knows of rooms, of which the first
/// entry for a room counts. `paged` are the rooms of the pages that were
/// loaded, in the order they came, `whole` says that the last of them was, and
/// `kept` are the rooms of the last answer that was kept. Any list may name a
/// room twice.
///
/// - CH-1: no room has two rows.
/// - CH-2: a room has one exactly where a page listed it; or the state names
///   it and the account is in it; or the answer is not whole, the kept one has
///   it, and the state, where it counts, names it.
/// - CH-3: the facts of a room that the account is in are its own. Those of
///   another come from a page where one listed it, and else from what was
///   kept.
/// - CH-4: the rooms that the state names come first, in the space's order,
///   then the others that pages listed, in theirs, then those that only the
///   kept answer has, in its.
/// - CH-5: until the answer is whole, a room that the state names and that has
///   no row is waited for, and counted once.
/// - CH-7: the function has no precondition and never panics.
pub fn space_rows(
    named: Option<&[u64]>,
    space: Option<Membership>,
    held: &[HeldRoom],
    paged: &[u64],
    kept: &[u64],
    whole: bool,
) -> (list: SpaceRows)
    ensures
        ({
            let known = Known {
                state: spec_state(named, space),
                held: held@,
                paged: paged@,
                kept: kept@,
                whole,
            };
            &&& list.rows@ == spec_space_rows(known)
            &&& list.waiting == spec_waiting(known)
        }),
        // CH-1.
        forall|i: int, j: int|
            0 <= i < j < list.rows@.len() ==> (#[trigger] list.rows@[i]).room != (
            #[trigger] list.rows@[j]).room,
        // CH-2, by what the homeserver has said of the room so far. A page
        // listed it.
        forall|room: u64| #[trigger]
            paged@.contains(room) ==> spec_rooms(list.rows@).contains(room),
        // It answered, and left the room out.
        whole ==> forall|room: u64|
            !paged@.contains(room) ==> (#[trigger] spec_rooms(list.rows@).contains(room) <==> space
                == Some(Membership::Joined) && (named matches Some(rooms) && rooms@.contains(room))
                && spec_joined(held@, room)),
        // It has not come to the room, and the space's state counts.
        !whole && space == Some(Membership::Joined) ==> (named matches Some(rooms) ==> forall|
            room: u64,
        |
            !paged@.contains(room) ==> (#[trigger] spec_rooms(list.rows@).contains(room)
                <==> rooms@.contains(room) && (spec_joined(held@, room) || kept@.contains(room)))),
        // It has not, and the state does not count.
        !whole && (named is None || space != Some(Membership::Joined)) ==> forall|room: u64|
            !paged@.contains(room) ==> (#[trigger] spec_rooms(list.rows@).contains(room)
                <==> kept@.contains(room)),
        // CH-3.
        forall|i: int|
            #![trigger list.rows@[i]]
            0 <= i < list.rows@.len() ==> {
                let row = list.rows@[i];
                &&& row.from is Own <==> exists|h: int| #[trigger]
                    spec_first_entry(held@, row.room, h) && held@[h].membership is Joined
                &&& row.from is Page ==> paged@.contains(row.room)
                &&& row.from is Kept ==> !paged@.contains(row.room) && kept@.contains(row.room)
                    && !whole
            },
        // CH-4.
        forall|i: int, j: int|
            0 <= i < j < list.rows@.len() ==> spec_above(
                spec_named(spec_state(named, space)),
                paged@,
                kept@,
                (#[trigger] list.rows@[i]).room,
                (#[trigger] list.rows@[j]).room,
            ),
        // CH-5.
        whole || named is None || space != Some(Membership::Joined) ==> list.waiting == 0,
        !whole && space == Some(Membership::Joined) ==> (named matches Some(rooms) ==> list.waiting
            == rooms@.to_set().difference(spec_rooms(list.rows@).to_set()).len()),
{
    let (names, counts) = match (named, space) {
        (Some(rooms), Some(Membership::Joined)) => (rooms, true),
        _ => ([].as_slice(), false),
    };
    let ghost known = Known {
        state: spec_state(named, space),
        held: held@,
        paged: paged@,
        kept: kept@,
        whole,
    };
    let mut rows: Vec<ListRow> = Vec::new();
    let mut waiting: usize = 0;
    let mut n: usize = 0;
    while n < names.len()
        invariant
            n <= names.len(),
            names@ == spec_named(known.state),
            known == (Known { state: known.state, held: held@, paged: paged@, kept: kept@, whole }),
            rows@ == spec_rows(known, names@.take(n as int)),
            waiting <= n,
            waiting == if whole {
                0
            } else {
                spec_without_row(known, names@.take(n as int))
            },
        decreases names.len() - n,
    {
        let room = names[n];
        proof {
            let seen = names@.take(n as int);
            assert(names@.take(n + 1) =~= seen.push(room));
            lemma_one_more_row(known, seen, room);
            lemma_one_more_without_row(known, seen, room);
        }
        if !lists(&names[..n], room) {
            let own = is_joined(held, room);
            let listed = lists(paged, room);
            if own || listed || !whole && lists(kept, room) {
                let from = if own {
                    Source::Own
                } else if listed {
                    Source::Page
                } else {
                    Source::Kept
                };
                rows.push(ListRow { room, from });
            } else if !whole {
                waiting += 1;
            }
        }
        n += 1;
    }
    assert(names@.take(n as int) =~= names@);
    add_rows(&mut rows, paged, Source::Page, held, Ghost(known), Ghost(names@));
    if !whole && !counts {
        add_rows(&mut rows, kept, Source::Kept, held, Ghost(known), Ghost(names@ + paged@));
    }
    proof {
        if whole || counts {
            // The state or a page has named every kept room that has a row.
            broadcast use vstd::seq_lib::lemma_seq_concat_contains_all_elements;

            lemma_no_more_rows(known, names@ + paged@, kept@);
        }
        lemma_space_rows(known);
        lemma_without_row(known, names@, spec_rooms(rows@).to_set());
        assert forall|i: int| 0 <= i < rows@.len() implies (#[trigger] rows@[i]).from is Own <==> (
        exists|h: int| #[trigger]
            spec_first_entry(held@, rows@[i].room, h) && held@[h].membership is Joined) by {
            lemma_first_entry_counts(held@, rows@[i].room);
        }
    }
    SpaceRows { rows, waiting }
}

/// Whether a list of rooms names a room.
fn lists(rooms: &[u64], room: u64) -> (named: bool)
    ensures
        named == rooms@.contains(room),
{
    rooms.contains(&room)
}

/// CH-2 and CH-3. Whether the account has joined a room, by the first entry of
/// `held` that names it.
fn is_joined(held: &[HeldRoom], room: u64) -> (joined: bool)
    ensures
        joined == spec_joined(held@, room),
{
    let mut h: usize = 0;
    assert(held@.skip(0) =~= held@);
    while h < held.len()
        invariant
            h <= held.len(),
            spec_joined(held@, room) == spec_joined(held@.skip(h as int), room),
        decreases held.len() - h,
    {
        if held[h].room == room {
            return matches!(held[h].membership, Membership::Joined);
        }
        assert(held@.skip(h as int).skip(1) =~= held@.skip(h + 1));
        h += 1;
    }
    false
}

/// CH-1 to CH-4. Adds a row for each of `rooms` that has none yet, where all of
/// them have one in the end: its facts are the account's own where it is in the
/// room, and `from`'s where not. `known` is what is known of the space, and
/// `before` the rooms whose rows are there.
fn add_rows(
    rows: &mut Vec<ListRow>,
    rooms: &[u64],
    from: Source,
    held: &[HeldRoom],
    Ghost(known): Ghost<Known>,
    Ghost(before): Ghost<Seq<u64>>,
)
    requires
        old(rows)@ == spec_rows(known, before),
        known.held == held@,
        forall|room: u64| #[trigger]
            rooms@.contains(room) ==> spec_shown(known, room) && (before.contains(room)
                || spec_joined(held@, room) || spec_source(known, room) == from),
    ensures
        final(rows)@ == spec_rows(known, before + rooms@),
{
    let mut n: usize = 0;
    while n < rooms.len()
        invariant
            n <= rooms.len(),
            rows@ == spec_rows(known, before + rooms@.take(n as int)),
            known.held == held@,
            forall|room: u64| #[trigger]
                rooms@.contains(room) ==> spec_shown(known, room) && (before.contains(room)
                    || spec_joined(held@, room) || spec_source(known, room) == from),
        decreases rooms.len() - n,
    {
        let room = rooms[n];
        proof {
            let seen = before + rooms@.take(n as int);
            assert(before + rooms@.take(n + 1) =~= seen.push(room));
            lemma_one_more_row(known, seen, room);
            lemma_rows(known, seen);
            assert(rooms@.contains(room));
            if before.contains(room) {
                let p = choose|p: int| 0 <= p < before.len() && before[p] == room;
                assert(seen[p] == room);
            }
        }
        if !has_row(rows, room) {
            let from = if is_joined(held, room) {
                Source::Own
            } else {
                from
            };
            rows.push(ListRow { room, from });
        }
        n += 1;
    }
    assert(rooms@.take(n as int) =~= rooms@);
}

/// CH-1. Whether a room has a row among `rows`.
fn has_row(rows: &[ListRow], room: u64) -> (found: bool)
    ensures
        found == spec_rooms(rows@).contains(room),
{
    let mut i: usize = 0;
    while i < rows.len()
        invariant
            i <= rows.len(),
            forall|j: int| 0 <= j < i ==> (#[trigger] rows@[j]).room != room,
        decreases rows.len() - i,
    {
        if rows[i].room == room {
            assert(spec_rooms(rows@)[i as int] == room);
            return true;
        }
        i += 1;
    }
    false
}

/// Decides which rooms of the homeserver's answer are kept on disk once a page
/// was loaded, in which order, and whether what is kept of a room is the
/// page's or is left as it was. What is kept and not in the answer goes.
///
/// `paged`, `kept` and `whole` are as [`space_rows`] takes them, and `most` is
/// how many rooms are kept at most.
///
/// - CH-6: first the rooms that pages listed, in their order, then, until the
///   answer is whole, those that were kept and that no page listed yet, in
///   theirs; each once, and of all these the first `most`. So a whole answer
///   is kept as it is, and after an empty one nothing is.
/// - CH-7: the function has no precondition and never panics.
pub fn kept_next(paged: &[u64], kept: &[u64], whole: bool, most: usize) -> (next: Vec<ListRow>)
    ensures
        next@ == spec_kept_next(paged@, kept@, whole, most as nat),
        // CH-6. Each once.
        forall|i: int, j: int|
            0 <= i < j < next@.len() ==> (#[trigger] next@[i]).room != (#[trigger] next@[j]).room,
        // What of it is new.
        forall|i: int|
            0 <= i < next@.len() ==> match (#[trigger] next@[i]).from {
                Source::Own => false,
                Source::Page => paged@.contains(next@[i].room),
                Source::Kept => !whole && kept@.contains(next@[i].room) && !paged@.contains(
                    next@[i].room,
                ),
            },
        // The order.
        forall|i: int, j: int|
            0 <= i < j < next@.len() ==> spec_above(
                Seq::empty(),
                paged@,
                kept@,
                (#[trigger] next@[i]).room,
                (#[trigger] next@[j]).room,
            ),
        // The cut. A room is left out only where there are `most` above it.
        next@.len() <= most,
        forall|room: u64| #[trigger]
            spec_rooms(next@).contains(room) || !(paged@.contains(room) || !whole && kept@.contains(
                room,
            )) || next@.len() == most && forall|i: int|
                0 <= i < next@.len() ==> spec_above(
                    Seq::empty(),
                    paged@,
                    kept@,
                    (#[trigger] next@[i]).room,
                    room,
                ),
        // An empty answer.
        whole && paged@.len() == 0 ==> next@.len() == 0,
{
    let none: [HeldRoom; 0] = [];
    assert(none@ =~= Seq::empty());
    let mut next = space_rows(None, None, &none, paged, kept, whole).rows;
    let ghost all = next@;
    next.truncate(most);
    proof {
        let known = Known { state: None, held: Seq::empty(), paged: paged@, kept: kept@, whole };
        lemma_space_rows(known);
        assert(all.len() > 0 ==> spec_shown(known, all[0].room));
        assert(next@ =~= if all.len() <= most {
            all
        } else {
            all.take(most as int)
        });
        assert forall|room: u64|
            spec_shown(known, room) && !#[trigger] spec_rooms(next@).contains(
                room,
            ) implies next@.len() == most && forall|i: int|
            0 <= i < next@.len() ==> spec_above(
                Seq::empty(),
                paged@,
                kept@,
                (#[trigger] next@[i]).room,
                room,
            ) by {
            assert(spec_rooms(all).contains(room));
            let j = choose|j: int| 0 <= j < all.len() && spec_rooms(all)[j] == room;
            assert(all[j].room == room);
            if j < next@.len() {
                assert(spec_rooms(next@)[j] == room);
            }
        }
    }
    next
}

/// CH-2 and CH-3. The first entry for a room decides whether the account is in
/// it.
proof fn lemma_first_entry_counts(held: Seq<HeldRoom>, room: u64)
    ensures
        spec_joined(held, room) <==> exists|h: int| #[trigger]
            spec_first_entry(held, room, h) && held[h].membership is Joined,
    decreases held.len(),
{
    if held.len() > 0 {
        if held[0].room == room {
            assert(spec_first_entry(held, room, 0));
        } else {
            let rest = held.skip(1);
            lemma_first_entry_counts(rest, room);
            assert forall|h: int| #[trigger] spec_first_entry(rest, room, h) implies (
            spec_first_entry(held, room, h + 1)) by {
                assert forall|g: int| 0 <= g < h + 1 implies (#[trigger] held[g]).room != room by {
                    if g > 0 {
                        assert(held[g] == rest[g - 1]);
                    }
                }
            }
            assert forall|h: int| #[trigger] spec_first_entry(held, room, h) implies (
            spec_first_entry(rest, room, h - 1)) by {
                assert forall|g: int| 0 <= g < h - 1 implies (#[trigger] rest[g]).room != room by {
                    assert(rest[g] == held[g + 1]);
                }
            }
        }
    }
}

/// CH-1 to CH-4. What the rows of `rooms` are: one for each that has one, with
/// its source, in the order in which `rooms` names them first.
proof fn lemma_rows(known: Known, rooms: Seq<u64>)
    ensures
        ({
            let rows = spec_rows(known, rooms);
            &&& forall|i: int, j: int|
                0 <= i < j < rows.len() ==> (#[trigger] rows[i]).room != (#[trigger] rows[j]).room
            &&& forall|room: u64| #[trigger]
                spec_rooms(rows).contains(room) <==> rooms.contains(room) && spec_shown(known, room)
            &&& forall|i: int|
                0 <= i < rows.len() ==> (#[trigger] rows[i]).from == spec_source(
                    known,
                    rows[i].room,
                )
            &&& forall|i: int, j: int|
                0 <= i < j < rows.len() ==> spec_before(
                    rooms,
                    (#[trigger] rows[i]).room,
                    (#[trigger] rows[j]).room,
                )
        }),
    decreases rooms.len(),
{
    let rows = spec_rows(known, rooms);
    if rooms.len() > 0 {
        let before = rooms.drop_last();
        let last = rooms.last();
        let above = spec_rows(known, before);
        lemma_rows(known, before);
        assert forall|i: int| 0 <= i < above.len() implies before.contains(
            (#[trigger] above[i]).room,
        ) by {
            assert(spec_rooms(above)[i] == above[i].room);
            assert(spec_rooms(above).contains(above[i].room));
        }
        assert forall|room: u64| #[trigger]
            spec_rooms(rows).contains(room) <==> rooms.contains(room) && spec_shown(
                known,
                room,
            ) by {
            if before.contains(room) {
                let p = choose|p: int| 0 <= p < before.len() && before[p] == room;
                assert(rooms[p] == room);
            }
            if spec_rooms(above).contains(room) {
                let i = choose|i: int| 0 <= i < above.len() && spec_rooms(above)[i] == room;
                assert(spec_rooms(rows)[i] == room);
            }
            if spec_rooms(rows).contains(room) {
                let i = choose|i: int| 0 <= i < rows.len() && spec_rooms(rows)[i] == room;
                if i < above.len() {
                    assert(spec_rooms(above)[i] == room);
                }
            }
            if rows.len() > above.len() && room == last {
                assert(spec_rooms(rows)[above.len() as int] == room);
            }
            if rooms.contains(room) && !before.contains(room) {
                let p = choose|p: int| 0 <= p < rooms.len() && rooms[p] == room;
                assert(p < before.len() ==> before[p] == room);
            }
        }
        assert forall|i: int, j: int| 0 <= i < j < rows.len() implies spec_before(
            rooms,
            (#[trigger] rows[i]).room,
            (#[trigger] rows[j]).room,
        ) by {
            let a = rows[i].room;
            let b = rows[j].room;
            assert(before.contains(a));
            if j < above.len() {
                assert(spec_before(before, above[i].room, above[j].room));
                let p = choose|p: int|
                    0 <= p < before.len() && #[trigger] before[p] == a && forall|q: int|
                        0 <= q <= p ==> #[trigger] before[q] != b;
                assert(rooms[p] == a);
                assert forall|q: int| 0 <= q <= p implies #[trigger] rooms[q] != b by {
                    assert(before[q] == rooms[q]);
                }
            } else {
                let p = choose|p: int| 0 <= p < before.len() && before[p] == a;
                assert(rooms[p] == a);
                assert forall|q: int| 0 <= q <= p implies #[trigger] rooms[q] != b by {
                    assert(before[q] == rooms[q]);
                }
            }
        }
    }
}

/// CH-4. A list that is two lists, one after the other, names its rooms as the
/// first does where that names either, and else as the second does.
proof fn lemma_before_in_two(one: Seq<u64>, two: Seq<u64>, a: u64, b: u64)
    requires
        spec_before(one + two, a, b),
    ensures
        if one.contains(a) || one.contains(b) {
            spec_before(one, a, b)
        } else {
            spec_before(two, a, b)
        },
{
    let all = one + two;
    let p = choose|p: int|
        0 <= p < all.len() && #[trigger] all[p] == a && forall|q: int|
            0 <= q <= p ==> #[trigger] all[q] != b;
    if p < one.len() {
        assert(one[p] == a);
        assert forall|q: int| 0 <= q <= p implies #[trigger] one[q] != b by {
            assert(all[q] == one[q]);
        }
    } else {
        assert forall|q: int| 0 <= q < one.len() implies #[trigger] one[q] != b by {
            assert(all[q] == one[q]);
        }
        assert(two[p - one.len()] == a);
        if one.contains(a) {
            let r = choose|r: int| 0 <= r < one.len() && one[r] == a;
            assert(one[r] == a);
        } else {
            assert forall|q: int| 0 <= q <= p - one.len() implies #[trigger] two[q] != b by {
                assert(all[q + one.len()] == two[q]);
            }
        }
    }
}

/// CH-1 to CH-4. The clauses of [`space_rows`] hold of the rows that its
/// specification function gives.
proof fn lemma_space_rows(known: Known)
    ensures
        ({
            let rows = spec_space_rows(known);
            &&& forall|i: int, j: int|
                0 <= i < j < rows.len() ==> (#[trigger] rows[i]).room != (#[trigger] rows[j]).room
            &&& forall|room: u64| #[trigger]
                spec_rooms(rows).contains(room) <==> spec_shown(known, room)
            &&& forall|i: int|
                0 <= i < rows.len() ==> spec_shown(known, (#[trigger] rows[i]).room) && rows[i].from
                    == spec_source(known, rows[i].room)
            &&& forall|i: int, j: int|
                0 <= i < j < rows.len() ==> spec_above(
                    spec_named(known.state),
                    known.paged,
                    known.kept,
                    (#[trigger] rows[i]).room,
                    (#[trigger] rows[j]).room,
                )
        }),
{
    let named = spec_named(known.state);
    let all = named + known.paged + known.kept;
    let rows = spec_space_rows(known);
    lemma_rows(known, all);
    assert forall|room: u64| spec_shown(known, room) implies #[trigger] all.contains(room) by {
        if named.contains(room) {
            let p = choose|p: int| 0 <= p < named.len() && named[p] == room;
            assert(all[p] == room);
        } else if known.paged.contains(room) {
            let p = choose|p: int| 0 <= p < known.paged.len() && known.paged[p] == room;
            assert(all[named.len() + p] == room);
        } else {
            let p = choose|p: int| 0 <= p < known.kept.len() && known.kept[p] == room;
            assert(all[named.len() + known.paged.len() + p] == room);
        }
    }
    assert forall|i: int| 0 <= i < rows.len() implies spec_shown(
        known,
        (#[trigger] rows[i]).room,
    ) by {
        assert(spec_rooms(rows)[i] == rows[i].room);
        assert(spec_rooms(rows).contains(rows[i].room));
    }
    assert forall|i: int, j: int| 0 <= i < j < rows.len() implies spec_above(
        named,
        known.paged,
        known.kept,
        (#[trigger] rows[i]).room,
        (#[trigger] rows[j]).room,
    ) by {
        let a = rows[i].room;
        let b = rows[j].room;
        assert(all =~= named + (known.paged + known.kept));
        lemma_before_in_two(named, known.paged + known.kept, a, b);
        if !named.contains(a) && !named.contains(b) {
            lemma_before_in_two(known.paged, known.kept, a, b);
        }
    }
}

/// CH-5. The count is that of the rooms without a row, as a set.
proof fn lemma_without_row(known: Known, rooms: Seq<u64>, listed: Set<u64>)
    requires
        forall|room: u64| #[trigger] listed.contains(room) <==> spec_shown(known, room),
    ensures
        spec_without_row(known, rooms) == rooms.to_set().difference(listed).len(),
        spec_without_row(known, rooms) <= rooms.len(),
    decreases rooms.len(),
{
    broadcast use Seq::to_set_ensures;

    if rooms.len() == 0 {
        assert(rooms.to_set().difference(listed) =~= Set::empty());
    } else {
        let before = rooms.drop_last();
        let last = rooms.last();
        lemma_without_row(known, before, listed);
        assert(rooms =~= before.push(last));
        assert forall|room: u64|
            rooms.contains(room) <==> before.contains(room) || room == last by {
            if before.contains(room) {
                let p = choose|p: int| 0 <= p < before.len() && before[p] == room;
                assert(rooms[p] == room);
            }
            if rooms.contains(room) && room != last {
                let p = choose|p: int| 0 <= p < rooms.len() && rooms[p] == room;
                assert(before[p] == room);
            }
            assert(rooms[rooms.len() - 1] == last);
        }
        let less = before.to_set().difference(listed);
        let more = rooms.to_set().difference(listed);
        if listed.contains(last) || before.contains(last) {
            assert(more =~= less);
        } else {
            assert(more =~= less.insert(last));
        }
    }
}

/// CH-2 to CH-4. What another page does to a list while the space's state
/// counts and has not changed, whatever became of the rooms the account is in
/// and of what was kept: no two rows that stay change places. New ones come
/// between them. And until the answer is whole, a page takes no row away, and
/// no row goes back to older facts.
pub proof fn lemma_ch4_a_page_moves_no_row(before: Known, after: Known)
    requires
        before.state is Some,
        before.state == after.state,
        before.paged.is_prefix_of(after.paged),
    ensures
        ({
            let old = spec_space_rows(before);
            let new = spec_space_rows(after);
            &&& forall|i: int, j: int, k: int, l: int|
                0 <= i < j < old.len() && 0 <= k < new.len() && 0 <= l < new.len() && (
                #[trigger] old[i]).room == (#[trigger] new[k]).room && (#[trigger] old[j]).room == (
                #[trigger] new[l]).room ==> k < l
            &&& before.held == after.held && before.kept == after.kept && !after.whole ==> forall|
                i: int,
            |
                0 <= i < old.len() ==> spec_rooms(new).contains((#[trigger] old[i]).room)
            &&& before.held == after.held ==> forall|i: int, k: int|
                0 <= i < old.len() && 0 <= k < new.len() && (#[trigger] old[i]).room == (
                #[trigger] new[k]).room ==> match old[i].from {
                    Source::Own => new[k].from is Own,
                    Source::Page => new[k].from is Page,
                    Source::Kept => !(new[k].from is Own),
                }
        }),
{
    let named = before.state->0;
    let old = spec_space_rows(before);
    let new = spec_space_rows(after);
    lemma_space_rows(before);
    lemma_space_rows(after);
    assert forall|room: u64| before.paged.contains(room) implies #[trigger] after.paged.contains(
        room,
    ) by {
        let p = choose|p: int| 0 <= p < before.paged.len() && before.paged[p] == room;
        assert(after.paged[p] == room);
    }
    assert forall|i: int, j: int, k: int, l: int|
        0 <= i < j < old.len() && 0 <= k < new.len() && 0 <= l < new.len() && (
        #[trigger] old[i]).room == (#[trigger] new[k]).room && (#[trigger] old[j]).room == (
        #[trigger] new[l]).room implies k < l by {
        let a = old[i].room;
        let b = old[j].room;
        assert(spec_above(named, before.paged, before.kept, a, b));
        assert(spec_shown(before, a) && spec_shown(before, b));
        if l < k {
            assert(spec_above(named, after.paged, after.kept, new[l].room, new[k].room));
            if named.contains(a) || named.contains(b) {
                lemma_not_both(named, a, b);
            } else {
                let p = choose|p: int|
                    0 <= p < before.paged.len() && #[trigger] before.paged[p] == a && forall|q: int|

                        0 <= q <= p ==> #[trigger] before.paged[q] != b;
                assert(after.paged[p] == a);
                assert forall|q: int| 0 <= q <= p implies #[trigger] after.paged[q] != b by {
                    assert(before.paged[q] == after.paged[q]);
                }
                assert(spec_before(after.paged, a, b));
                lemma_not_both(after.paged, a, b);
            }
        }
    }
}

/// CH-4. No list names each of two rooms before the other.
proof fn lemma_not_both(list: Seq<u64>, a: u64, b: u64)
    ensures
        !(spec_before(list, a, b) && spec_before(list, b, a)),
{
    if spec_before(list, a, b) && spec_before(list, b, a) {
        let p = choose|p: int|
            0 <= p < list.len() && #[trigger] list[p] == a && forall|q: int|
                0 <= q <= p ==> #[trigger] list[q] != b;
        let r = choose|r: int|
            0 <= r < list.len() && #[trigger] list[r] == b && forall|q: int|
                0 <= q <= r ==> #[trigger] list[q] != a;
        assert(p < r || r <= p);
    }
}

/// CH-1 to CH-5 in a space that names rooms 1 to 5. The account is in 2 and 5,
/// and is invited to 3, which its client has twice. Rooms 3, 6 and 4 were kept,
/// and the space names 6 no longer. The homeserver lists 4 and 9 on the first
/// page and 1 and 2 on the last, and leaves 3 and 5 out.
pub proof fn lemma_ch2_a_space_in_values()
    ensures
        ({
            let row = |room: u64, from: Source| ListRow { room, from };
            let opened = Known {
                state: Some(seq![1u64, 2, 3, 4, 5]),
                held: seq![
                    HeldRoom { room: 2, membership: Membership::Joined },
                    HeldRoom { room: 3, membership: Membership::Invited },
                    HeldRoom { room: 3, membership: Membership::Joined },
                    HeldRoom { room: 5, membership: Membership::Joined },
                ],
                paged: Seq::empty(),
                kept: seq![3u64, 6, 4],
                whole: false,
            };
            let first = Known { paged: seq![4u64, 9], ..opened };
            let last = Known { paged: seq![4u64, 9, 1, 2], whole: true, ..opened };
            let left = Known { state: None, ..first };
            &&& spec_space_rows(opened) =~= seq![
                row(2, Source::Own),
                row(3, Source::Kept),
                row(4, Source::Kept),
                row(5, Source::Own),
            ]
            &&& spec_waiting(opened) == 1
            &&& spec_space_rows(first) =~= seq![
                row(2, Source::Own),
                row(3, Source::Kept),
                row(4, Source::Page),
                row(5, Source::Own),
                row(9, Source::Page),
            ]
            &&& spec_waiting(first) == 1
            &&& spec_space_rows(last) =~= seq![
                row(1, Source::Page),
                row(2, Source::Own),
                row(4, Source::Page),
                row(5, Source::Own),
                row(9, Source::Page),
            ]
            &&& spec_waiting(last) == 0
            // The account left the space.
            &&& spec_space_rows(left) =~= seq![
                row(4, Source::Page),
                row(9, Source::Page),
                row(3, Source::Kept),
                row(6, Source::Kept),
            ]
            &&& spec_waiting(left) == 0
        }),
{
    reveal_with_fuel(spec_joined, 5);
    let named = seq![1u64, 2, 3, 4, 5];
    let held = seq![
        HeldRoom { room: 2, membership: Membership::Joined },
        HeldRoom { room: 3, membership: Membership::Invited },
        HeldRoom { room: 3, membership: Membership::Joined },
        HeldRoom { room: 5, membership: Membership::Joined },
    ];
    let opened = Known {
        state: Some(named),
        held,
        paged: Seq::empty(),
        kept: seq![3u64, 6, 4],
        whole: false,
    };
    let first = Known { paged: seq![4u64, 9], ..opened };
    let last = Known { paged: seq![4u64, 9, 1, 2], whole: true, ..opened };
    let left = Known { state: None, ..first };
    assert(spec_joined(held, 2) && spec_joined(held, 5));
    assert forall|room: u64| room != 2 && room != 5 implies !#[trigger] spec_joined(held, room) by {
        lemma_first_entry_counts(held, room);
    }
    // Each list written room by room, as the two lemmas below take it, and each
    // moment by itself, since all four at once are near the solver's limit.
    let row = |room: u64, from: Source| ListRow { room, from };
    let none = Seq::<u64>::empty();
    assert(named =~= none.push(1).push(2).push(3).push(4).push(5));
    assert(opened.kept =~= none.push(3).push(6).push(4));
    assert(first.paged =~= none.push(4).push(9));
    assert(last.paged =~= none.push(4).push(9).push(1).push(2));
    assert(spec_space_rows(opened) =~= seq![
        row(2, Source::Own),
        row(3, Source::Kept),
        row(4, Source::Kept),
        row(5, Source::Own),
    ] && spec_waiting(opened) == 1) by {
        broadcast use {
            vstd::seq_lib::lemma_seq_contains_after_push,
            vstd::seq_lib::lemma_seq_empty_contains_nothing,
            lemma_one_more_row,
            lemma_one_more_without_row,
        };

        assert(named + opened.paged + opened.kept =~= none.push(1).push(2).push(3).push(4).push(
            5,
        ).push(3).push(6).push(4));
    }
    assert(spec_space_rows(first) =~= seq![
        row(2, Source::Own),
        row(3, Source::Kept),
        row(4, Source::Page),
        row(5, Source::Own),
        row(9, Source::Page),
    ] && spec_waiting(first) == 1) by {
        broadcast use {
            vstd::seq_lib::lemma_seq_contains_after_push,
            vstd::seq_lib::lemma_seq_empty_contains_nothing,
            lemma_one_more_row,
            lemma_one_more_without_row,
        };

        assert(named + first.paged + first.kept =~= none.push(1).push(2).push(3).push(4).push(
            5,
        ).push(4).push(9).push(3).push(6).push(4));
    }
    assert(spec_space_rows(last) =~= seq![
        row(1, Source::Page),
        row(2, Source::Own),
        row(4, Source::Page),
        row(5, Source::Own),
        row(9, Source::Page),
    ] && spec_waiting(last) == 0) by {
        broadcast use {
            vstd::seq_lib::lemma_seq_contains_after_push,
            vstd::seq_lib::lemma_seq_empty_contains_nothing,
            lemma_one_more_row,
            lemma_one_more_without_row,
        };

        assert(named + last.paged + last.kept =~= none.push(1).push(2).push(3).push(4).push(5).push(
            4,
        ).push(9).push(1).push(2).push(3).push(6).push(4));
    }
    assert(spec_space_rows(left) =~= seq![
        row(4, Source::Page),
        row(9, Source::Page),
        row(3, Source::Kept),
        row(6, Source::Kept),
    ] && spec_waiting(left) == 0) by {
        broadcast use {
            vstd::seq_lib::lemma_seq_contains_after_push,
            vstd::seq_lib::lemma_seq_empty_contains_nothing,
            lemma_one_more_row,
            lemma_one_more_without_row,
        };

        assert(none + left.paged + left.kept =~= none.push(4).push(9).push(3).push(6).push(4));
    }
}

/// CH-6 on the same pages. A first page leaves what is kept of later ones, and
/// the last one takes away what the homeserver listed no more.
pub proof fn lemma_ch6_pages_in_values()
    ensures
        ({
            let row = |room: u64, from: Source| ListRow { room, from };
            let kept = seq![3u64, 6, 4];
            let first = seq![
                row(4, Source::Page),
                row(9, Source::Page),
                row(3, Source::Kept),
                row(6, Source::Kept),
            ];
            &&& spec_kept_next(Seq::empty(), kept, false, 10) =~= seq![
                row(3, Source::Kept),
                row(6, Source::Kept),
                row(4, Source::Kept),
            ]
            &&& spec_kept_next(seq![4u64, 9], kept, false, 10) =~= first
            &&& spec_kept_next(seq![4u64, 9], kept, false, 3) =~= first.take(3)
            &&& spec_kept_next(seq![4u64, 9], kept, false, 0) =~= Seq::<ListRow>::empty()
            &&& spec_kept_next(seq![4u64, 9, 1, 2], spec_rooms(first), true, 10) =~= seq![
                row(4, Source::Page),
                row(9, Source::Page),
                row(1, Source::Page),
                row(2, Source::Page),
            ]
            &&& spec_kept_next(Seq::empty(), kept, true, 10) =~= Seq::<ListRow>::empty()
        }),
{
    broadcast use {
        vstd::seq_lib::lemma_seq_contains_after_push,
        vstd::seq_lib::lemma_seq_empty_contains_nothing,
        lemma_one_more_row,
        lemma_one_more_without_row,
    };

    let none = Seq::<u64>::empty();
    let kept = seq![3u64, 6, 4];
    let pages = seq![4u64, 9];
    let all = seq![4u64, 9, 1, 2];
    let first = seq![
        ListRow { room: 4, from: Source::Page },
        ListRow { room: 9, from: Source::Page },
        ListRow { room: 3, from: Source::Kept },
        ListRow { room: 6, from: Source::Kept },
    ];
    assert(kept =~= none.push(3).push(6).push(4));
    assert(pages =~= none.push(4).push(9));
    assert(all =~= none.push(4).push(9).push(1).push(2));
    assert(none + none + kept =~= none.push(3).push(6).push(4));
    assert(none + pages + kept =~= none.push(4).push(9).push(3).push(6).push(4));
    assert(none + none + none =~= none);
    assert(spec_rooms(first) =~= none.push(4).push(9).push(3).push(6));
    assert(none + all + spec_rooms(first) =~= none.push(4).push(9).push(1).push(2).push(4).push(
        9,
    ).push(3).push(6));
}

/// CH-1 and CH-4. What one more room at the end of a list adds to its rows.
broadcast proof fn lemma_one_more_row(known: Known, rooms: Seq<u64>, room: u64)
    ensures
        #[trigger] spec_rows(known, rooms.push(room)) == if spec_shown(known, room)
            && !rooms.contains(room) {
            spec_rows(known, rooms).push(ListRow { room, from: spec_source(known, room) })
        } else {
            spec_rows(known, rooms)
        },
{
    assert(rooms.push(room).drop_last() =~= rooms);
}

/// CH-1 and CH-4. Rooms at the end of a list add no rows where each that has
/// one is in the list before.
proof fn lemma_no_more_rows(known: Known, rooms: Seq<u64>, more: Seq<u64>)
    requires
        forall|room: u64| #[trigger]
            more.contains(room) && spec_shown(known, room) ==> rooms.contains(room),
    ensures
        spec_rows(known, rooms + more) == spec_rows(known, rooms),
    decreases more.len(),
{
    if more.len() == 0 {
        assert(rooms + more =~= rooms);
    } else {
        let less = more.drop_last();
        let last = more.last();
        assert(more.contains(last));
        assert forall|room: u64| #[trigger]
            less.contains(room) && spec_shown(known, room) implies rooms.contains(room) by {
            let p = choose|p: int| 0 <= p < less.len() && less[p] == room;
            assert(more[p] == room);
            assert(more.contains(room));
        }
        lemma_no_more_rows(known, rooms, less);
        assert(rooms + more =~= (rooms + less).push(last));
        lemma_one_more_row(known, rooms + less, last);
        if rooms.contains(last) {
            let p = choose|p: int| 0 <= p < rooms.len() && rooms[p] == last;
            assert((rooms + less)[p] == last);
        }
    }
}

/// CH-5. What one more room at the end of a list adds to those without a row.
broadcast proof fn lemma_one_more_without_row(known: Known, rooms: Seq<u64>, room: u64)
    ensures
        #[trigger] spec_without_row(known, rooms.push(room)) == if spec_shown(known, room)
            || rooms.contains(room) {
            spec_without_row(known, rooms)
        } else {
            spec_without_row(known, rooms) + 1
        },
{
    assert(rooms.push(room).drop_last() =~= rooms);
}

} // verus!
