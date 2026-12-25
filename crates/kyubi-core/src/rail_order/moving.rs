// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The new orders that a move gives out (component 162 of
//! [verification.md](../../../../docs/verification.md), RA-5, RA-7 and RA-8),
//! over the orders of a rail by place.
use super::orders::{between, digits, numbered};
#[cfg(verus_only)]
use super::orders::{
    lemma_behind_base, lemma_less_through, lemma_less_total, lemma_number, lemma_numbers_rise,
    spec_number, spec_numbers,
};
#[cfg(verus_only)]
use super::{
    spec_after, spec_ahead, spec_all_ordered, spec_between, spec_bytes, spec_digits, spec_gets,
    spec_given, spec_given_out, spec_has_room, spec_is_cramped, spec_is_last_ordered, spec_lands,
    spec_last_len, spec_less, spec_longest, spec_lower, spec_needs, spec_read, spec_readable,
    spec_settled, spec_upper, spec_writable,
};
use vstd::prelude::*;

verus! {

// Places before and after the move.
/// The place that the one at `p` has after the move.
pub(super) open spec fn spec_now(from: int, to: int, p: int) -> int {
    if p == from {
        to
    } else if from < p <= to {
        p - 1
    } else if to <= p < from {
        p + 1
    } else {
        p
    }
}

/// `spec_after` and `spec_now` undo each other.
pub(super) proof fn lemma_after(len: nat, from: int, to: int)
    requires
        0 <= from < len,
        0 <= to < len,
    ensures
        spec_after(len, from, to).len() == len,
        forall|k: int|
            0 <= k < len ==> 0 <= #[trigger] spec_after(len, from, to)[k] < len && spec_now(
                from,
                to,
                spec_after(len, from, to)[k],
            ) == k,
        forall|p: int|
            0 <= p < len ==> 0 <= #[trigger] spec_now(from, to, p) < len && spec_after(
                len,
                from,
                to,
            )[spec_now(from, to, p)] == p,
{
}

/// RA-5, by the places before the move.
proof fn lemma_lands(old: Seq<Option<Seq<u8>>>, new: Seq<Option<Seq<u8>>>, from: int, to: int)
    requires
        0 <= from < old.len(),
        0 <= to < old.len(),
        forall|p: int, q: int|
            0 <= p < old.len() && 0 <= q < old.len() && #[trigger] spec_now(from, to, p)
                < #[trigger] spec_now(from, to, q) ==> spec_settled(old, new, p, q),
    ensures
        spec_lands(old, new, from, to),
{
    lemma_after(old.len(), from, to);
    let after = spec_after(old.len(), from, to);
    assert forall|a: int, b: int|
        #![trigger after[a], after[b]]
        0 <= a < b < after.len() implies spec_settled(old, new, after[a], after[b]) by {
        assert(spec_now(from, to, after[a]) < spec_now(from, to, after[b]));
    }
}

/// Whether these are the orders of a rail as it is shown: each one that
/// counts, a place with one before one without, and a lesser one never behind.
pub(super) open spec fn spec_in_line(orders: Seq<Option<Seq<u8>>>) -> bool {
    &&& forall|p: int|
        0 <= p < orders.len() ==> (#[trigger] orders[p] matches Some(order) ==> spec_readable(
            order,
        ))
    &&& forall|p: int, q: int|
        #![trigger orders[p], orders[q]]
        0 <= p < q < orders.len() ==> match (orders[p], orders[q]) {
            (Some(a), Some(b)) => !spec_less(b, a),
            (None, Some(_)) => false,
            _ => true,
        }
}

/// Two places that both keep their orders stay as they stood.
proof fn lemma_kept_settled(
    old: Seq<Option<Seq<u8>>>,
    new: Seq<Option<Seq<u8>>>,
    from: int,
    to: int,
    p: int,
    q: int,
)
    requires
        spec_in_line(old),
        0 <= p < old.len(),
        0 <= q < old.len(),
        p != from,
        q != from,
        spec_now(from, to, p) < spec_now(from, to, q),
        new[p] == old[p],
        new[q] == old[q],
    ensures
        spec_settled(old, new, p, q),
{
    assert(p < q);
    if let (Some(a), Some(b)) = (old[p], old[q]) {
        lemma_less_total(a, b);
    }
}

// The last order.
/// The last place with an order is one, and its order is the greatest.
proof fn lemma_last(orders: Seq<Option<Seq<u8>>>, from: int, q: int)
    requires
        spec_in_line(orders),
        spec_is_last_ordered(orders, from, q),
    ensures
        spec_last_len(orders, from) == orders[q]->0.len(),
{
    let r = choose|q: int| spec_is_last_ordered(orders, from, q);
    assert(spec_is_last_ordered(orders, from, r));
    if r < q {
        assert(spec_read(orders[q]) is None);
    } else if q < r {
        assert(spec_read(orders[r]) is None);
    }
}

/// Whether `base` is the last order but the moved one's, or empty without one.
spec fn spec_is_base(orders: Seq<Option<Seq<u8>>>, from: int, base: Seq<u8>) -> bool {
    &&& base.len() == spec_last_len(orders, from)
    &&& spec_readable(base)
    &&& forall|p: int|
        0 <= p < orders.len() && p != from && #[trigger] orders[p] is Some ==> !spec_less(
            base,
            orders[p]->0,
        )
}

/// The orders lent, in a specification.
pub(super) open spec fn spec_lent(orders: Seq<Option<&[u8]>>) -> Seq<Option<Seq<u8>>> {
    orders.map_values(|order: Option<&[u8]>| spec_given(order))
}

/// The last order but the moved one's, or the empty text.
fn last_order<'a>(orders: &[Option<&'a [u8]>], from: usize, none: &'a [u8]) -> (base: &'a [u8])
    requires
        spec_in_line(spec_lent(orders@)),
        none@.len() == 0,
    ensures
        spec_is_base(spec_lent(orders@), from as int, base@),
{
    let ghost all = spec_lent(orders@);
    let mut at: usize = orders.len();
    while at > 0
        invariant
            all == spec_lent(orders@),
            spec_in_line(all),
            at <= orders@.len(),
            forall|p: int| at <= p < all.len() && p != from ==> #[trigger] all[p] is None,
        decreases at,
    {
        at -= 1;
        assert(all[at as int] == spec_given(orders@[at as int]));
        let here = if at == from {
            None
        } else {
            orders[at]
        };
        if let Some(order) = here {
            proof {
                assert(spec_is_last_ordered(all, from as int, at as int));
                lemma_last(all, from as int, at as int);
                assert forall|p: int|
                    0 <= p < all.len() && p != from && #[trigger] all[p] is Some implies !spec_less(
                    order@,
                    all[p]->0,
                ) by {
                    lemma_less_total(order@, order@);
                    if p < at {
                        assert(all[at as int] is Some);
                    }
                }
            }
            return order;
        }
    }
    assert(!exists|q: int| spec_is_last_ordered(all, from as int, q));
    none
}

// The new orders.
/// The orders after new ones are given out.
pub(super) open spec fn spec_dealt(old: Seq<Option<Seq<u8>>>, fresh: Seq<Option<Vec<u8>>>) -> Seq<
    Option<Seq<u8>>,
> {
    Seq::new(
        old.len(),
        |p: int|
            if fresh[p] is Some {
                spec_bytes(fresh[p])
            } else {
                old[p]
            },
    )
}

/// Decides whether the place `p` stands before the moved one after the move.
fn ahead(from: usize, to: usize, p: usize) -> (before: bool)
    ensures
        before == spec_ahead(from as int, to as int, p as int),
{
    p != from && if from < to {
        p <= to
    } else {
        p < to
    }
}

/// Decides whether every place before the moved one has an order.
fn all_ordered(orders: &[Option<&[u8]>], from: usize, to: usize) -> (all: bool)
    requires
        spec_in_line(spec_lent(orders@)),
    ensures
        all == spec_all_ordered(spec_lent(orders@), from as int, to as int),
{
    let ghost every = spec_lent(orders@);
    let mut p: usize = 0;
    while p < orders.len()
        invariant
            every == spec_lent(orders@),
            spec_in_line(every),
            p <= orders@.len(),
            forall|r: int|
                0 <= r < p && spec_ahead(from as int, to as int, r) ==> spec_read(
                    #[trigger] every[r],
                ) is Some,
        decreases orders@.len() - p,
    {
        assert(every[p as int] == spec_given(orders@[p as int]));
        if ahead(from, to, p) && orders[p].is_none() {
            return false;
        }
        p += 1;
    }
    true
}

/// Gives an order to the moved one alone.
fn give_one(len: usize, from: usize, order: Vec<u8>) -> (fresh: Vec<Option<Vec<u8>>>)
    requires
        from < len,
    ensures
        fresh@.len() == len,
        forall|p: int|
            0 <= p < len ==> (#[trigger] fresh@[p]) == (if p == from {
                Some(order)
            } else {
                None
            }),
{
    let mut fresh: Vec<Option<Vec<u8>>> = Vec::new();
    let mut p: usize = 0;
    while p < from
        invariant
            p <= from,
            fresh@.len() == p,
            forall|q: int| 0 <= q < p ==> (#[trigger] fresh@[q]) is None,
        decreases from - p,
    {
        fresh.push(None);
        p += 1;
    }
    fresh.push(Some(order));
    p += 1;
    while p < len
        invariant
            from < p <= len,
            fresh@.len() == p,
            forall|q: int|
                0 <= q < p ==> (#[trigger] fresh@[q]) == (if q == from {
                    Some(order)
                } else {
                    None
                }),
        decreases len - p,
    {
        fresh.push(None);
        p += 1;
    }
    fresh
}

/// Whether the place `p` is numbered: every one, or those that need an order.
spec fn spec_counted(
    orders: Seq<Option<Seq<u8>>>,
    from: int,
    to: int,
    every: bool,
    p: int,
) -> bool {
    every || spec_needs(orders, from, to, p)
}

/// Gives each such place `base` followed by the number of its place after the
/// move.
fn give_numbers(
    orders: &[Option<&[u8]>],
    from: usize,
    to: usize,
    every: bool,
    base: &[u8],
    width: usize,
) -> (fresh: Vec<Option<Vec<u8>>>)
    requires
        spec_in_line(spec_lent(orders@)),
        from < orders@.len(),
        to < orders@.len(),
    ensures
        fresh@.len() == orders@.len(),
        forall|p: int|
            0 <= p < orders@.len() ==> spec_bytes(#[trigger] fresh@[p]) == (if spec_counted(
                spec_lent(orders@),
                from as int,
                to as int,
                every,
                p,
            ) {
                Some(base@ + spec_number(spec_now(from as int, to as int, p) as nat, width as nat))
            } else {
                None
            }),
{
    let ghost all = spec_lent(orders@);
    let mut fresh: Vec<Option<Vec<u8>>> = Vec::new();
    let mut p: usize = 0;
    while p < orders.len()
        invariant
            all == spec_lent(orders@),
            spec_in_line(all),
            from < orders@.len(),
            to < orders@.len(),
            p <= orders@.len(),
            fresh@.len() == p,
            forall|q: int|
                0 <= q < p ==> spec_bytes(#[trigger] fresh@[q]) == (if spec_counted(
                    all,
                    from as int,
                    to as int,
                    every,
                    q,
                ) {
                    Some(
                        base@ + spec_number(
                            spec_now(from as int, to as int, q) as nat,
                            width as nat,
                        ),
                    )
                } else {
                    None
                }),
        decreases orders@.len() - p,
    {
        assert(all[p as int] == spec_given(orders@[p as int]));
        if every || p == from || (ahead(from, to, p) && orders[p].is_none()) {
            let now = if p == from {
                to
            } else if from < p && p <= to {
                p - 1
            } else if to <= p && p < from {
                p + 1
            } else {
                p
            };
            fresh.push(Some(numbered(base, now, width)));
        } else {
            fresh.push(None);
        }
        p += 1;
    }
    fresh
}

/// RA-5 to RA-8 for an order between the moved one's neighbours.
proof fn lemma_one_given(
    old: Seq<Option<Seq<u8>>>,
    new: Seq<Option<Seq<u8>>>,
    from: int,
    to: int,
    order: Seq<u8>,
)
    requires
        spec_in_line(old),
        0 <= from < old.len(),
        0 <= to < old.len(),
        from != to,
        spec_all_ordered(old, from, to),
        new == old.update(from, Some(order)),
        spec_writable(order),
        spec_between(spec_lower(old, from, to), order, spec_upper(old, from, to)),
        order.len() <= spec_longest(old, from, to),
        !spec_is_cramped(old, from, to) ==> order.last() != 0x20,
    ensures
        spec_lands(old, new, from, to),
        spec_given_out(old, new, from, to),
{
    lemma_after(old.len(), from, to);
    let after = spec_after(old.len(), from, to);
    assert(spec_has_room(old, from, to));
    assert forall|p: int, q: int|
        0 <= p < old.len() && 0 <= q < old.len() && #[trigger] spec_now(from, to, p)
            < #[trigger] spec_now(from, to, q) implies spec_settled(old, new, p, q) by {
        if p == from {
            let next = after[to + 1];
            assert(spec_now(from, to, next) == to + 1);
            assert(next <= q);
            if let (Some(u), Some(b)) = (old[next], old[q]) {
                lemma_less_total(u, b);
                if spec_less(u, b) {
                    lemma_less_through(order, u, b);
                }
            } else {
                assert(old[next] is None ==> next == q || old[q] is None);
            }
        } else if q == from {
            let last = after[to - 1];
            assert(spec_now(from, to, last) == to - 1);
            assert(p <= last);
            assert(spec_ahead(from, to, p) && spec_ahead(from, to, last));
            assert(spec_read(old[p]) is Some && spec_read(old[last]) is Some);
            let (a, l) = (old[p]->0, old[last]->0);
            lemma_less_total(a, l);
            if spec_less(a, l) {
                lemma_less_through(a, l, order);
            }
        } else {
            lemma_kept_settled(old, new, from, to, p, q);
        }
    }
    lemma_lands(old, new, from, to);
    assert forall|p: int| 0 <= p < old.len() implies (spec_gets(old, from, to, p) <==> p
        == from) by {
        if spec_ahead(from, to, p) {
            assert(spec_read(old[p]) is Some);
        }
    }
}

/// RA-5 to RA-8 for the numbers behind the last order, and for those of a
/// whole rail.
proof fn lemma_numbers_given(
    old: Seq<Option<Seq<u8>>>,
    new: Seq<Option<Seq<u8>>>,
    from: int,
    to: int,
    every: bool,
    base: Seq<u8>,
    width: nat,
)
    requires
        spec_in_line(old),
        0 <= from < old.len(),
        0 <= to < old.len(),
        every <==> !spec_has_room(old, from, to),
        every ==> base.len() == 0,
        !every ==> !spec_all_ordered(old, from, to) && spec_is_base(old, from, base),
        1 <= width <= 10,
        width == spec_digits(old.len()),
        old.len() <= spec_numbers(width),
        new.len() == old.len(),
        forall|p: int|
            0 <= p < old.len() ==> (#[trigger] new[p]) == (if spec_counted(
                old,
                from,
                to,
                every,
                p,
            ) {
                Some(base + spec_number(spec_now(from, to, p) as nat, width))
            } else {
                old[p]
            }),
    ensures
        spec_lands(old, new, from, to),
        spec_given_out(old, new, from, to),
{
    lemma_after(old.len(), from, to);
    assert forall|p: int|
        0 <= p < old.len() && #[trigger] spec_counted(old, from, to, every, p) implies ({
        let order = base + spec_number(spec_now(from, to, p) as nat, width);
        &&& spec_writable(order)
        &&& order.len() == base.len() + width
        &&& order.last() != 0x20
        &&& spec_read(new[p]) == Some(order)
        &&& new[p] == Some(order)
    }) by {
        let place = spec_now(from, to, p) as nat;
        lemma_number(place, width);
        let order = base + spec_number(place, width);
        assert forall|i: int| 0 <= i < order.len() implies 0x20 <= #[trigger] order[i] <= 0x7E by {
            if i >= base.len() {
                assert(order[i] == spec_number(place, width)[i - base.len()]);
            } else {
                assert(order[i] == base[i]);
            }
        }
        assert(order.last() == spec_number(place, width)[width - 1]);
        assert(spec_writable(order));
    }
    assert forall|p: int, q: int|
        0 <= p < old.len() && 0 <= q < old.len() && #[trigger] spec_now(from, to, p)
            < #[trigger] spec_now(from, to, q) implies spec_settled(old, new, p, q) by {
        let (a, b) = (spec_now(from, to, p) as nat, spec_now(from, to, q) as nat);
        let (c, d) = (spec_counted(old, from, to, every, p), spec_counted(old, from, to, every, q));
        if c && d {
            lemma_numbers_rise(base, a, b, width);
        } else if c {
            // An order behind the moved one, or behind one without an order,
            // that is itself behind one without: there is none.
            let r = choose|r: int|
                0 <= r < old.len() && spec_ahead(from, to, r) && spec_read(
                    #[trigger] old[r],
                ) is None;
            assert(spec_ahead(from, to, r) && old[r] is None);
            assert(old[q] is None);
        } else if d {
            assert(old[p] is Some);
            lemma_behind_base(base, b, width);
            lemma_less_total(base, old[p]->0);
            if spec_less(old[p]->0, base) {
                lemma_less_through(old[p]->0, base, base + spec_number(b, width));
            }
        } else {
            lemma_kept_settled(old, new, from, to, p, q);
        }
    }
    lemma_lands(old, new, from, to);
    assert forall|p: int| 0 <= p < old.len() implies spec_gets(old, from, to, p)
        == #[trigger] spec_counted(old, from, to, every, p) by {}
}

/// The new orders of a move: one for each place that gets one.
pub(super) fn deal(orders: &[Option<&[u8]>], from: usize, to: usize) -> (fresh: Vec<
    Option<Vec<u8>>,
>)
    requires
        spec_in_line(spec_lent(orders@)),
        from < orders@.len(),
        to < orders@.len(),
        from != to,
    ensures
        fresh@.len() == orders@.len(),
        spec_lands(
            spec_lent(orders@),
            spec_dealt(spec_lent(orders@), fresh@),
            from as int,
            to as int,
        ),
        spec_given_out(
            spec_lent(orders@),
            spec_dealt(spec_lent(orders@), fresh@),
            from as int,
            to as int,
        ),
{
    let ghost old = spec_lent(orders@);
    let ghost f = from as int;
    let ghost t = to as int;
    let none: [u8; 0] = [];
    let width = digits(orders.len());
    proof {
        lemma_after(old.len(), f, t);
        assert(forall|p: int| 0 <= p < old.len() ==> #[trigger] old[p] == spec_given(orders@[p]));
    }
    if all_ordered(orders, from, to) {
        // The two that stand beside the moved one afterwards.
        let lower = if to == 0 {
            None
        } else if to < from {
            orders[to - 1]
        } else {
            orders[to]
        };
        let upper = if to + 1 >= orders.len() {
            None
        } else if to < from {
            orders[to]
        } else {
            orders[to + 1]
        };
        assert(spec_given(lower) == spec_lower(old, f, t));
        assert(spec_given(upper) == spec_upper(old, f, t));
        if let Some(order) = between(lower, upper) {
            let ghost given = order@;
            let fresh = give_one(orders.len(), from, order);
            proof {
                let new = spec_dealt(old, fresh@);
                assert(spec_has_room(old, f, t));
                assert(new =~= old.update(f, Some(given)));
                lemma_one_given(old, new, f, t, given);
            }
            return fresh;
        }
        assert(!spec_has_room(old, f, t));
    } else {
        let base = last_order(orders, from, none.as_slice());
        if base.len() <= 40 {
            let fresh = give_numbers(orders, from, to, false, base, width);
            proof {
                lemma_numbers_given(old, spec_dealt(old, fresh@), f, t, false, base@, width as nat);
            }
            return fresh;
        }
    }
    let fresh = give_numbers(orders, from, to, true, none.as_slice(), width);
    proof {
        let new = spec_dealt(old, fresh@);
        lemma_numbers_given(old, new, f, t, true, none@, width as nat);
    }
    fresh
}

} // verus!
