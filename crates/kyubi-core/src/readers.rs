// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The readers beside a timeline's rows: which row a reader stands at, and
//! which readers a row shows, in which order and how many as avatars.
//!
//! Component 78 of [verification.md](../../../docs/verification.md),
//! properties RD-2 to RD-7 (D185;
//! [ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#read-receipts)). For
//! each row a panel draws, the shell
//!
//! - asks [`readers_end`] which rows' readers stand there: its own and those
//!   of the undrawn rows after it;
//! - gives the receipts of those rows to [`row_readers`] with the row's sender,
//!   and draws the answer.
//!
//! Which receipts count for a timeline is not decided here: matrix-sdk gives
//! a timeline only those.
//!
//! A user is the shell's interned key of a user ID, never the ID. When
//! someone read a message says something of them: no time is written to a log.
use vstd::prelude::*;

verus! {

/// RD-2. The first row from `from` on that the panel draws, or the length of
/// the list when it draws none of them.
pub closed spec fn spec_next_drawn(places: Seq<Option<usize>>, from: int) -> int
    decreases places.len() - from,
{
    if from < 0 || from >= places.len() {
        places.len() as int
    } else if places[from] is Some {
        from
    } else {
        spec_next_drawn(places, from + 1)
    }
}

/// RD-2. The end of the rows whose readers stand at row `at`: the next drawn
/// row after it, and `at` itself for a row that is not drawn or not in the
/// list, where nobody stands.
pub closed spec fn spec_readers_end(places: Seq<Option<usize>>, at: int) -> int {
    if 0 <= at < places.len() && places[at] is Some {
        spec_next_drawn(places, at + 1)
    } else {
        at
    }
}

/// RD-3. Whether the readers of row `row` stand at row `at`: the row lies in
/// the range that starts at `at`.
pub closed spec fn spec_stands_at(places: Seq<Option<usize>>, at: int, row: int) -> bool {
    at <= row < spec_readers_end(places, at)
}

/// RD-4. Whether a receipt makes its user a reader of a message by `sender`:
/// its user is somebody else. A sender who is not known is nobody.
pub closed spec fn spec_is_reader(receipt: Receipt, sender: Option<u64>) -> bool {
    sender != Some(receipt.user)
}

/// RD-5. How late a receipt is, as a number: its time, and one less than the
/// earliest time there is for a receipt that carries none.
pub closed spec fn spec_lateness(receipt: Receipt) -> int {
    match receipt.at {
        Some(at) => at as int,
        None => -1,
    }
}

/// RD-5. Whether receipt `p` is drawn before receipt `q`: it is later, or the
/// two are as late and `p` was given first.
pub closed spec fn spec_drawn_before(receipts: Seq<Receipt>, p: int, q: int) -> bool {
    let first = spec_lateness(receipts[p]);
    let second = spec_lateness(receipts[q]);
    first > second || (first == second && p < q)
}

/// RD-4. Whether the list `order` holds the place `i`.
pub closed spec fn spec_lists(order: Seq<usize>, i: int) -> bool {
    exists|k: int| 0 <= k < order.len() && (#[trigger] order[k]) == i
}

/// RD-4 and RD-5. Whether `order` lists a row's readers as they are drawn: it
/// holds places of receipts that make a reader and no other, it holds every
/// such place, and each place it holds is drawn before every place after it.
pub closed spec fn spec_drawing_order(
    receipts: Seq<Receipt>,
    sender: Option<u64>,
    order: Seq<usize>,
) -> bool {
    &&& forall|k: int|
        0 <= k < order.len() ==> (#[trigger] order[k]) < receipts.len() && spec_is_reader(
            receipts[order[k] as int],
            sender,
        )
    &&& forall|i: int|
        0 <= i < receipts.len() && spec_is_reader(#[trigger] receipts[i], sender) ==> spec_lists(
            order,
            i,
        )
    &&& forall|j: int, k: int|
        0 <= j < k < order.len() ==> spec_drawn_before(
            receipts,
            #[trigger] order[j] as int,
            #[trigger] order[k] as int,
        )
}

/// RD-6. How many of `readers` readers are avatars: all of up to three, and
/// two of more, which leaves the rest to the count.
pub closed spec fn spec_faces(readers: nat) -> nat {
    if readers <= 3 {
        readers
    } else {
        2
    }
}

/// A read receipt, as the SDK gives it for a row.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Receipt {
    /// The reader: the shell's interned key of their user ID.
    pub user: u64,
    /// The receipt's time in milliseconds since the epoch, if it carries one.
    pub at: Option<u64>,
}

/// The readers drawn at a row.
pub struct Readers {
    /// The readers, as places in the list of receipts, in the order they are
    /// drawn from the right edge.
    pub order: Vec<usize>,
    /// How many of `order`, from its front, are drawn as avatars. The rest
    /// are the count.
    pub faces: usize,
}

/// Says which rows' readers stand at row `at` of a timeline: those of rows
/// `at..end`, where `end` is the answer. `places[i]` is the place of row `i`
/// among the rows the panel draws, and `None` for a row it does not draw;
/// which place it is, is not read.
///
/// - RD-2: at a drawn row stand its own readers and those of the undrawn rows
///   after it, up to the next drawn row or the end of the list. At a row that
///   is not drawn, or not in the list, stands nobody: the answer is `at`. For
///   an `at` past the end of the list the empty range `at..at` lies past it
///   too, so it is not a range to index the rows with.
/// - RD-3: so the readers of a row stand at exactly one drawn row, the
///   nearest at or before it, and nowhere when no row up to it is drawn.
/// - RD-7: the function has no precondition and never panics.
pub fn readers_end(places: &[Option<usize>], at: usize) -> (end: usize)
    ensures
        end as int == spec_readers_end(places@, at as int),
        // RD-2. A row that is not drawn or not in the list.
        at >= places@.len() ==> end == at,
        at < places@.len() && places@[at as int] is None ==> end == at,
        // RD-2. A drawn row: the range holds it, no other drawn row, and
        // every row up to the next drawn one or the list's end.
        at < places@.len() && places@[at as int] is Some ==> {
            &&& at < end <= places@.len()
            &&& forall|i: int| at < i < end ==> (#[trigger] places@[i]) is None
            &&& end < places@.len() ==> places@[end as int] is Some
        },
{
    if at >= places.len() || places[at].is_none() {
        return at;
    }
    let mut end: usize = at + 1;
    while end < places.len() && places[end].is_none()
        invariant
            at < end <= places@.len(),
            forall|i: int| at < i < end ==> (#[trigger] places@[i]) is None,
            spec_next_drawn(places@, at + 1) == spec_next_drawn(places@, end as int),
        decreases places.len() - end,
    {
        end += 1;
    }
    end
}

/// RD-4 and RD-5. Whether `order` lists the readers among the first `n`
/// receipts as they are drawn.
spec fn spec_drawn_so_far(
    receipts: Seq<Receipt>,
    sender: Option<u64>,
    order: Seq<usize>,
    n: int,
) -> bool {
    &&& order.len() <= n
    &&& sender is None ==> order.len() == n
    &&& forall|k: int|
        0 <= k < order.len() ==> (#[trigger] order[k]) < n && spec_is_reader(
            receipts[order[k] as int],
            sender,
        )
    &&& forall|i: int|
        0 <= i < n && spec_is_reader(#[trigger] receipts[i], sender) ==> spec_lists(order, i)
    &&& forall|j: int, k: int|
        0 <= j < k < order.len() ==> spec_drawn_before(
            receipts,
            #[trigger] order[j] as int,
            #[trigger] order[k] as int,
        )
}

/// RD-4. Whether a receipt makes its user a reader of a message by `sender`.
fn is_reader(receipt: Receipt, sender: Option<u64>) -> (reader: bool)
    ensures
        reader == spec_is_reader(receipt, sender),
{
    match sender {
        Some(user) => user != receipt.user,
        None => true,
    }
}

/// RD-5. Whether the first receipt is later than the second; one without a
/// time never is.
fn is_later(first: Receipt, second: Receipt) -> (later: bool)
    ensures
        later == (spec_lateness(first) > spec_lateness(second)),
{
    match (first.at, second.at) {
        (Some(one), Some(other)) => one > other,
        (Some(_), None) => true,
        (None, _) => false,
    }
}

/// RD-5. Where in `order` the receipt `new`, given after all of them, is
/// drawn: before the first one it is later than. The search starts at the
/// front, so it is short when the receipts are given oldest first.
fn place_among(receipts: &[Receipt], order: &[usize], new: usize) -> (at: usize)
    requires
        new < receipts@.len(),
        forall|k: int| 0 <= k < order@.len() ==> (#[trigger] order@[k]) < receipts@.len(),
    ensures
        at <= order@.len(),
        forall|j: int|
            0 <= j < at ==> spec_lateness(receipts@[(#[trigger] order@[j]) as int])
                >= spec_lateness(receipts@[new as int]),
        at < order@.len() ==> spec_lateness(receipts@[new as int]) > spec_lateness(
            receipts@[order@[at as int] as int],
        ),
{
    let mut at: usize = 0;
    while at < order.len() && !is_later(receipts[new], receipts[order[at]])
        invariant
            new < receipts@.len(),
            forall|k: int| 0 <= k < order@.len() ==> (#[trigger] order@[k]) < receipts@.len(),
            at <= order@.len(),
            forall|j: int|
                0 <= j < at ==> spec_lateness(receipts@[(#[trigger] order@[j]) as int])
                    >= spec_lateness(receipts@[new as int]),
        decreases order.len() - at,
    {
        at += 1;
    }
    at
}

/// Says which readers are drawn at a row, in which order and how many of them
/// as avatars. `receipts` holds the receipts of the rows whose readers stand
/// at the row ([`readers_end`]), and `sender` the row's sender, if it is
/// known.
///
/// - RD-4: every receipt makes its user a reader, but the sender's own.
/// - RD-5: the newest receipt comes first, one without a time after every one
///   with a time, and two as new in the order given.
/// - RD-6: up to three readers are all avatars; of more, the first two are.
/// - RD-7: the function has no precondition and never panics.
///
/// A user given twice is listed twice. matrix-sdk-ui gives one receipt for a
/// user of each type, and a homeserver passes on nobody else's private ones.
pub fn row_readers(receipts: &[Receipt], sender: Option<u64>) -> (readers: Readers)
    ensures
        spec_drawing_order(receipts@, sender, readers.order@),
        readers.faces as nat == spec_faces(readers.order@.len()),
        // RD-4. Each reader once, and all of them.
        readers.order@.no_duplicates(),
        readers.order@.len() <= receipts@.len(),
        sender is None ==> readers.order@.len() == receipts@.len(),
        forall|i: int|
            0 <= i < receipts@.len() && Some((#[trigger] receipts@[i]).user) != sender
                ==> readers.order@.contains(i as usize),
        // RD-4. The sender is no reader.
        forall|k: int|
            0 <= k < readers.order@.len() ==> Some(
                receipts@[(#[trigger] readers.order@[k]) as int].user,
            ) != sender,
        // RD-5. No receipt with a time comes after one without.
        forall|j: int, k: int|
            #![trigger readers.order@[j], readers.order@[k]]
            0 <= j < k < readers.order@.len() && receipts@[readers.order@[j] as int].at is None
                ==> receipts@[readers.order@[k] as int].at is None,
        // RD-5. Of two with a time, the one drawn first is no older.
        forall|j: int, k: int|
            #![trigger readers.order@[j], readers.order@[k]]
            0 <= j < k < readers.order@.len() && receipts@[readers.order@[j] as int].at is Some
                && receipts@[readers.order@[k] as int].at is Some
                ==> receipts@[readers.order@[j] as int].at->0
                >= receipts@[readers.order@[k] as int].at->0,
        // RD-5. Two of one time, or both without, keep the order given.
        forall|j: int, k: int|
            #![trigger readers.order@[j], readers.order@[k]]
            0 <= j < k < readers.order@.len() && receipts@[readers.order@[j] as int].at
                == receipts@[readers.order@[k] as int].at ==> readers.order@[j] < readers.order@[k],
        // RD-6. The number of avatars, and never a count of one.
        readers.order@.len() == 0 ==> readers.faces == 0,
        readers.order@.len() == 1 ==> readers.faces == 1,
        readers.order@.len() == 2 ==> readers.faces == 2,
        readers.order@.len() == 3 ==> readers.faces == 3,
        readers.order@.len() >= 4 ==> readers.faces == 2,
        readers.order@.len() != readers.faces + 1,
{
    let mut order: Vec<usize> = Vec::new();
    let mut place: usize = 0;
    while place < receipts.len()
        invariant
            place <= receipts@.len(),
            spec_drawn_so_far(receipts@, sender, order@, place as int),
        decreases receipts.len() - place,
    {
        if is_reader(receipts[place], sender) {
            let at = place_among(receipts, order.as_slice(), place);
            proof {
                lemma_put_in(receipts@, sender, order@, place, at as int);
            }
            order.insert(at, place);
        }
        place += 1;
    }
    let faces = if order.len() <= 3 {
        order.len()
    } else {
        2
    };
    Readers { order, faces }
}

/// RD-2, in values: a drawn row, two undrawn ones, a drawn one and an undrawn
/// one after it. The first row's readers are its own and those of the two
/// undrawn ones; the last drawn row's reach the end of the list; an undrawn
/// row and one past the end have none. Two drawn rows side by side each have
/// their own alone, whatever places they were given.
pub proof fn lemma_rd2_ranges_in_values()
    ensures
        spec_readers_end(seq![Some(0), None, None, Some(1), None], 0) == 3,
        spec_readers_end(seq![Some(0), None, None, Some(1), None], 1) == 1,
        spec_readers_end(seq![Some(0), None, None, Some(1), None], 2) == 2,
        spec_readers_end(seq![Some(0), None, None, Some(1), None], 3) == 5,
        spec_readers_end(seq![Some(0), None, None, Some(1), None], 4) == 4,
        spec_readers_end(seq![Some(0), None, None, Some(1), None], 5) == 5,
        spec_readers_end(seq![Some(0), None, None, Some(1), None], 9) == 9,
        spec_readers_end(seq![Some(7), Some(7)], 0) == 1,
        spec_readers_end(seq![Some(7), Some(7)], 1) == 2,
        spec_readers_end(Seq::<Option<usize>>::empty(), 0) == 0,
{
    reveal_with_fuel(spec_next_drawn, 4);
}

/// RD-3. Each row's readers stand once, at the nearest drawn row at or before
/// it: somewhere exactly when a row up to it is drawn, at one row only, which
/// is drawn, with no drawn row between the two, and at the row itself when it
/// is drawn.
pub proof fn lemma_rd3_readers_stand_at_the_nearest_drawn_row_before(
    places: Seq<Option<usize>>,
    row: int,
)
    requires
        0 <= row < places.len(),
    ensures
        (exists|at: int| #[trigger] spec_stands_at(places, at, row)) <==> (exists|d: int|
            0 <= d <= row && (#[trigger] places[d]) is Some),
        forall|a: int, b: int|
            #![trigger spec_stands_at(places, a, row), spec_stands_at(places, b, row)]
            spec_stands_at(places, a, row) && spec_stands_at(places, b, row) ==> a == b,
        forall|at: int|
            #![trigger spec_stands_at(places, at, row)]
            spec_stands_at(places, at, row) ==> {
                &&& 0 <= at <= row
                &&& places[at] is Some
                &&& forall|i: int| at < i <= row ==> (#[trigger] places[i]) is None
            },
        places[row] is Some ==> spec_stands_at(places, row, row),
{
    assert forall|at: int|
        #![trigger spec_stands_at(places, at, row)]
        spec_stands_at(places, at, row) implies {
        &&& 0 <= at <= row
        &&& places[at] is Some
        &&& forall|i: int| at < i <= row ==> (#[trigger] places[i]) is None
    } by {
        lemma_stands_at_a_drawn_row(places, at, row);
    }
    if exists|d: int| 0 <= d <= row && (#[trigger] places[d]) is Some {
        let d = choose|d: int| 0 <= d <= row && (#[trigger] places[d]) is Some;
        lemma_stands_somewhere(places, d, row);
    }
}

/// RD-4 and RD-5, in values: five readers with the times 10, none, 20, 10 and
/// 0. The one with 20 is first, then the two with 10 as they were given, then
/// the one with 0, and the one without a time last. A sender among them is
/// left out and the others keep their order; a sender who is none of them, or
/// not known, leaves nobody out. A receipt of the sender alone gives no
/// reader.
pub proof fn lemma_rd5_an_order_in_values()
    ensures
        ({
            let receipts = seq![
                Receipt { user: 1, at: Some(10) },
                Receipt { user: 2, at: None },
                Receipt { user: 3, at: Some(20) },
                Receipt { user: 4, at: Some(10) },
                Receipt { user: 5, at: Some(0) },
            ];
            &&& spec_drawing_order(receipts, None, seq![2usize, 0, 3, 4, 1])
            &&& spec_drawing_order(receipts, Some(9), seq![2usize, 0, 3, 4, 1])
            &&& spec_drawing_order(receipts, Some(3), seq![0usize, 3, 4, 1])
            &&& spec_drawing_order(receipts, Some(2), seq![2usize, 0, 3, 4])
        }),
        spec_drawing_order(seq![Receipt { user: 1, at: Some(10) }], Some(1), Seq::<usize>::empty()),
{
}

/// RD-5. One order: two lists that are a row's readers as they are drawn are
/// the same list, so the orders of `lemma_rd5_an_order_in_values` are the
/// only ones there.
pub proof fn lemma_rd5_the_order_is_the_only_one(
    receipts: Seq<Receipt>,
    sender: Option<u64>,
    one: Seq<usize>,
    other: Seq<usize>,
)
    requires
        spec_drawing_order(receipts, sender, one),
        spec_drawing_order(receipts, sender, other),
    ensures
        one == other,
{
    lemma_one_list(receipts, one, other);
}

/// The first drawn row from `from` on: no row before it from `from` on is
/// drawn, and it is drawn unless it is the end of the list.
proof fn lemma_next_drawn(places: Seq<Option<usize>>, from: int)
    requires
        0 <= from <= places.len(),
    ensures
        from <= spec_next_drawn(places, from) <= places.len(),
        forall|i: int| from <= i < spec_next_drawn(places, from) ==> (#[trigger] places[i]) is None,
        spec_next_drawn(places, from) < places.len() ==> places[spec_next_drawn(
            places,
            from,
        )] is Some,
    decreases places.len() - from,
{
    if from < places.len() && places[from] is None {
        lemma_next_drawn(places, from + 1);
    }
}

/// Where the readers of a row stand is a drawn row at or before it, with no
/// drawn row between the two.
proof fn lemma_stands_at_a_drawn_row(places: Seq<Option<usize>>, at: int, row: int)
    requires
        spec_stands_at(places, at, row),
    ensures
        0 <= at <= row,
        at < places.len(),
        places[at] is Some,
        forall|i: int| at < i <= row ==> (#[trigger] places[i]) is None,
{
    lemma_next_drawn(places, at + 1);
}

/// The readers of a row stand somewhere when a row up to it is drawn: at `d`,
/// or where the search from the next drawn row leads.
proof fn lemma_stands_somewhere(places: Seq<Option<usize>>, d: int, row: int)
    requires
        0 <= d <= row < places.len(),
        places[d] is Some,
    ensures
        exists|at: int| #[trigger] spec_stands_at(places, at, row),
    decreases row - d,
{
    lemma_next_drawn(places, d + 1);
    let next = spec_next_drawn(places, d + 1);
    if next <= row {
        lemma_stands_somewhere(places, next, row);
    } else {
        assert(spec_stands_at(places, d, row));
    }
}

/// A list with the receipt `place`, given after all of its own, put in before
/// the first one it is later than lists one receipt more as they are drawn.
proof fn lemma_put_in(
    receipts: Seq<Receipt>,
    sender: Option<u64>,
    order: Seq<usize>,
    place: usize,
    at: int,
)
    requires
        spec_drawn_so_far(receipts, sender, order, place as int),
        place < receipts.len(),
        spec_is_reader(receipts[place as int], sender),
        0 <= at <= order.len(),
        forall|j: int|
            0 <= j < at ==> spec_lateness(receipts[(#[trigger] order[j]) as int]) >= spec_lateness(
                receipts[place as int],
            ),
        at < order.len() ==> spec_lateness(receipts[place as int]) > spec_lateness(
            receipts[order[at] as int],
        ),
    ensures
        spec_drawn_so_far(receipts, sender, order.insert(at, place), place + 1),
{
    let next = order.insert(at, place);
    assert forall|i: int|
        0 <= i < place + 1 && spec_is_reader(#[trigger] receipts[i], sender) implies spec_lists(
        next,
        i,
    ) by {
        if i == place {
            assert(next[at] == i);
        } else {
            let k = choose|k: int| 0 <= k < order.len() && (#[trigger] order[k]) == i;
            if k < at {
                assert(next[k] == i);
            } else {
                assert(next[k + 1] == i);
            }
        }
    }
}

/// Two lists of the same places, each in the order of `spec_drawn_before`,
/// are one list.
proof fn lemma_one_list(receipts: Seq<Receipt>, one: Seq<usize>, other: Seq<usize>)
    requires
        forall|j: int, k: int|
            0 <= j < k < one.len() ==> spec_drawn_before(
                receipts,
                #[trigger] one[j] as int,
                #[trigger] one[k] as int,
            ),
        forall|j: int, k: int|
            0 <= j < k < other.len() ==> spec_drawn_before(
                receipts,
                #[trigger] other[j] as int,
                #[trigger] other[k] as int,
            ),
        forall|place: usize|
            #![trigger one.contains(place)]
            #![trigger other.contains(place)]
            one.contains(place) <==> other.contains(place),
    ensures
        one == other,
    decreases one.len(),
{
    if one.len() == 0 {
        if other.len() > 0 {
            assert(other.contains(other[0]));
        }
    } else {
        assert(one.contains(one[0]));
        assert(other.contains(other[0]));
        let first = one[0];
        let rest = one.drop_first();
        let others = other.drop_first();
        assert forall|place: usize| #[trigger] rest.contains(place) <==> others.contains(place) by {
            if rest.contains(place) {
                assert(one.contains(place));
                let k = choose|k: int| 0 <= k < other.len() && other[k] == place;
                assert(others[k - 1] == place);
            }
            if others.contains(place) {
                assert(other.contains(place));
                let k = choose|k: int| 0 <= k < one.len() && one[k] == place;
                assert(rest[k - 1] == place);
            }
        }
        lemma_one_list(receipts, rest, others);
        assert(other =~= seq![first] + others);
    }
}

} // verus!
