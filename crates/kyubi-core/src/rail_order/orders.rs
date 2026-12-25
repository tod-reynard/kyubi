// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! One order at a time (component 162 of
//! [verification.md](../../../../docs/verification.md), RA-2, RA-4 and
//! RA-8): which of two sorts first, which count, an order between two others,
//! and the numbers that several places are given at once.
#[cfg(verus_only)]
use super::{
    spec_between, spec_bytes, spec_effective, spec_given, spec_less, spec_longest_between,
    spec_nudged, spec_own, spec_parts_at, spec_read, spec_readable, spec_writable,
};
use crate::settings::{bytes_copy, bytes_eq};
use vstd::prelude::*;

verus! {

/// Two texts that part at `k` stand as their bytes there do.
pub(super) proof fn lemma_less_at(a: Seq<u8>, b: Seq<u8>, k: int)
    requires
        spec_parts_at(a, b, k),
    ensures
        spec_less(a, b),
    decreases a.len(),
{
    if k > 0 {
        assert(a[0] == b[0]);
        lemma_less_at(a.drop_first(), b.drop_first(), k - 1);
    }
}

/// Where a text and one that sorts behind it part.
pub(super) proof fn lemma_less_parts(a: Seq<u8>, b: Seq<u8>) -> (k: int)
    requires
        spec_less(a, b),
    ensures
        spec_parts_at(a, b, k),
    decreases a.len(),
{
    if a.len() == 0 || a[0] < b[0] {
        0
    } else {
        let k = lemma_less_parts(a.drop_first(), b.drop_first());
        assert forall|i: int| 0 <= i < k + 1 implies #[trigger] a[i] == b[i] by {
            if i > 0 {
                assert(a.drop_first()[i - 1] == b.drop_first()[i - 1]);
            }
        }
        k + 1
    }
}

/// Of two texts one sorts first, unless they are the same.
pub(super) proof fn lemma_less_total(a: Seq<u8>, b: Seq<u8>)
    ensures
        !(spec_less(a, b) && spec_less(b, a)),
        !spec_less(a, b) && !spec_less(b, a) <==> a == b,
    decreases a.len(),
{
    if a.len() > 0 && b.len() > 0 {
        lemma_less_total(a.drop_first(), b.drop_first());
        if a[0] == b[0] && a.drop_first() == b.drop_first() {
            assert(a =~= seq![a[0]] + a.drop_first());
            assert(b =~= seq![b[0]] + b.drop_first());
        }
    } else if a.len() == 0 && b.len() == 0 {
        assert(a =~= b);
    }
}

/// What sorts before a text sorts before all behind it.
pub(super) proof fn lemma_less_through(a: Seq<u8>, b: Seq<u8>, c: Seq<u8>)
    requires
        spec_less(a, b),
        spec_less(b, c),
    ensures
        spec_less(a, c),
    decreases a.len(),
{
    if a.len() > 0 && a[0] == b[0] && b[0] == c[0] {
        lemma_less_through(a.drop_first(), b.drop_first(), c.drop_first());
    }
}

/// Decides whether an order sorts before another (RA-2).
pub(super) fn less(a: &[u8], b: &[u8]) -> (before: bool)
    ensures
        before == spec_less(a@, b@),
{
    let mut at: usize = 0;
    assert(a@.skip(0) =~= a@ && b@.skip(0) =~= b@);
    while at < a.len() && at < b.len()
        invariant
            at <= a@.len(),
            at <= b@.len(),
            spec_less(a@, b@) == spec_less(a@.skip(at as int), b@.skip(at as int)),
        decreases a@.len() - at,
    {
        proof {
            assert(a@.skip(at as int).drop_first() =~= a@.skip(at + 1));
            assert(b@.skip(at as int).drop_first() =~= b@.skip(at + 1));
        }
        if a[at] != b[at] {
            return a[at] < b[at];
        }
        at += 1;
    }
    at < b.len()
}

/// Decides whether an order that is read counts (RA-4).
pub(super) fn readable(order: &[u8]) -> (counts: bool)
    ensures
        counts == spec_readable(order@),
{
    if order.len() > 50 {
        return false;
    }
    let mut at: usize = 0;
    while at < order.len()
        invariant
            at <= order@.len(),
            forall|i: int| 0 <= i < at ==> 0x20 <= #[trigger] order@[i] <= 0x7E,
        decreases order@.len() - at,
    {
        if order[at] < 0x20 || order[at] > 0x7E {
            return false;
        }
        at += 1;
    }
    true
}

/// The order, where it counts (RA-4).
pub(super) fn read(order: Option<&[u8]>) -> (counts: Option<&[u8]>)
    ensures
        spec_given(counts) == spec_read(spec_given(order)),
{
    match order {
        Some(bytes) if readable(bytes) => Some(bytes),
        _ => None,
    }
}

/// The order kept here, where it is one that Kyubi writes (RA-4).
pub(super) fn own(kept: Option<&[u8]>) -> (order: Option<&[u8]>)
    ensures
        spec_given(order) == spec_own(spec_given(kept)),
{
    match kept {
        Some(bytes) if !bytes.is_empty() && readable(bytes) => Some(bytes),
        _ => None,
    }
}

/// The order a space has (RA-4).
pub(super) fn effective<'a>(kept: Option<&'a [u8]>, shared: Option<&'a [u8]>) -> (order: Option<
    &'a [u8],
>)
    ensures
        spec_given(order) == spec_effective(spec_given(kept), spec_given(shared)),
{
    match own(kept) {
        Some(bytes) => Some(bytes),
        None => read(shared),
    }
}

/// An order that is held, lent.
#[expect(clippy::ref_option, reason = "it lends the fields of the shell's own types")]
pub(super) fn lent(order: &Option<Vec<u8>>) -> (bytes: Option<&[u8]>)
    ensures
        spec_given(bytes) == spec_bytes(*order),
{
    match order {
        Some(bytes) => Some(bytes.as_slice()),
        None => None,
    }
}

/// An order that is lent, copied.
#[expect(
    clippy::manual_map,
    reason = "Verus follows a `match` directly; `Option::map` needs the closure's contract"
)]
pub(super) fn held(order: Option<&[u8]>) -> (bytes: Option<Vec<u8>>)
    ensures
        spec_bytes(bytes) == spec_given(order),
{
    match order {
        Some(bytes) => Some(bytes_copy(bytes)),
        None => None,
    }
}

/// Whether two orders are the same, or both none.
pub(super) fn same(one: Option<&[u8]>, other: Option<&[u8]>) -> (equal: bool)
    ensures
        equal == (spec_given(one) == spec_given(other)),
{
    match (one, other) {
        (Some(a), Some(b)) => bytes_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

// An order between two others.
/// Whether `order` sorts between the two, where the lower one is the empty
/// text for none.
spec fn spec_fits(lower: Seq<u8>, order: Seq<u8>, upper: Option<Seq<u8>>) -> bool {
    spec_less(lower, order) && (upper matches Some(u) ==> spec_less(order, u))
}

/// Decides whether `order` sorts between the two.
fn fits(lower: &[u8], order: &[u8], upper: Option<&[u8]>) -> (it: bool)
    ensures
        it == spec_fits(lower@, order@, spec_given(upper)),
{
    less(lower, order) && match upper {
        Some(u) => less(order, u),
        None => true,
    }
}

/// `u` with a space and `O` in the place of its last character.
spec fn spec_before_last(u: Seq<u8>) -> Seq<u8> {
    u.drop_last().push(0x20).push(0x4F)
}

/// Between two orders with fewer than 50 characters, of which the upper one
/// does not end in a space, one of three fits.
proof fn lemma_one_fits(l: Seq<u8>, u: Seq<u8>)
    requires
        spec_readable(u),
        spec_less(l, u),
        u.last() != 0x20,
    ensures
        ({
            ||| u.last() > 0x21 && spec_fits(l, spec_nudged(u, -1), Some(u))
            ||| u.last() == 0x21 && spec_fits(l, spec_before_last(u), Some(u))
            ||| spec_fits(l, l.push(0x4F), Some(u))
        }),
{
    let k = lemma_less_parts(l, u);
    let n = u.len() - 1;
    assert(0x20 <= u[n] <= 0x7E);
    if k < l.len() {
        lemma_less_at(l, l.push(0x4F), l.len() as int);
        lemma_less_at(l.push(0x4F), u, k);
    } else if u.last() > 0x21 {
        lemma_less_at(l, spec_nudged(u, -1), k);
        lemma_less_at(spec_nudged(u, -1), u, n);
    } else {
        lemma_less_at(l, spec_before_last(u), k);
        lemma_less_at(spec_before_last(u), u, n);
    }
}

/// Behind any order fits the same one with an `O`.
proof fn lemma_behind_fits(l: Seq<u8>)
    ensures
        spec_fits(l, l.push(0x4F), None),
{
    lemma_less_at(l, l.push(0x4F), l.len() as int);
}

/// An order with its last character one up or one down.
fn nudged(order: &[u8], up: bool) -> (it: Vec<u8>)
    requires
        spec_writable(order@),
    ensures
        it@ == spec_nudged(
            order@,
            if up {
                1
            } else {
                -1
            },
        ),
{
    let mut it = bytes_copy(order);
    let last = it.len() - 1;
    assert(0x20 <= order@[last as int] <= 0x7E);
    let byte = if up {
        it[last] + 1
    } else {
        it[last] - 1
    };
    it.set(last, byte);
    it
}

/// The least order that Kyubi writes and that sorts behind `lower`, if there
/// is one.
fn next(lower: &[u8]) -> (order: Option<Vec<u8>>)
    requires
        spec_readable(lower@),
    ensures
        order matches Some(it) ==> {
            &&& spec_writable(it@)
            &&& it@.len() <= lower@.len() + 1
            &&& spec_less(lower@, it@)
            &&& forall|o: Seq<u8>| #[trigger]
                spec_writable(o) && spec_less(lower@, o) ==> !spec_less(o, it@)
        },
        order is None ==> forall|o: Seq<u8>| #[trigger] spec_writable(o) ==> !spec_less(lower@, o),
{
    let mut it = bytes_copy(lower);
    if it.len() < 50 {
        it.push(0x20);
        proof {
            lemma_less_at(lower@, it@, lower@.len() as int);
            assert forall|o: Seq<u8>| #[trigger]
                spec_writable(o) && spec_less(lower@, o) implies !spec_less(o, it@) by {
                let k = lemma_less_parts(lower@, o);
                lemma_less_total(o, it@);
                if k < lower@.len() {
                    lemma_less_at(it@, o, k);
                } else if spec_less(o, it@) {
                    let m = lemma_less_parts(o, it@);
                    assert(o[k] >= 0x20);
                }
            }
        }
        return Some(it);
    }
    while !it.is_empty()
        invariant
            spec_readable(lower@),
            lower@.len() == 50,
            it@.len() <= 50,
            it@ == lower@.take(it@.len() as int),
            forall|i: int| it@.len() <= i < 50 ==> #[trigger] lower@[i] == 0x7E,
        decreases it@.len(),
    {
        let last = it[it.len() - 1];
        let _ = it.pop();
        let ghost m = it@.len() as int;
        assert(last == lower@[m]);
        assert(it@ =~= lower@.take(m));
        if last < 0x7E {
            it.push(last + 1);
            proof {
                lemma_less_at(lower@, it@, m);
                assert forall|o: Seq<u8>| #[trigger]
                    spec_writable(o) && spec_less(lower@, o) implies !spec_less(o, it@) by {
                    let k = lemma_less_parts(lower@, o);
                    assert(k <= m);
                    if spec_less(o, it@) {
                        let j = lemma_less_parts(o, it@);
                        assert(o[k] > lower@[k]);
                    }
                }
            }
            return Some(it);
        }
    }
    proof {
        assert forall|o: Seq<u8>| #[trigger] spec_writable(o) implies !spec_less(lower@, o) by {
            if spec_less(lower@, o) {
                let k = lemma_less_parts(lower@, o);
                assert(lower@[k] == 0x7E);
            }
        }
    }
    None
}

/// Whether the two neighbours leave no good place: one has 50 characters, or
/// the upper one ends in a space.
pub(super) open spec fn spec_tight(lower: Option<Seq<u8>>, upper: Option<Seq<u8>>) -> bool {
    ||| lower matches Some(l) && l.len() == 50
    ||| upper matches Some(u) && (u.len() == 50 || u.last() == 0x20)
}

/// An order between two others, if there is one (RA-7 and RA-8).
pub(super) fn between(lower: Option<&[u8]>, upper: Option<&[u8]>) -> (order: Option<Vec<u8>>)
    requires
        spec_given(lower) matches Some(l) ==> spec_readable(l),
        spec_given(upper) matches Some(u) ==> spec_readable(u),
    ensures
        order matches Some(it) ==> {
            &&& spec_writable(it@)
            &&& spec_between(spec_given(lower), it@, spec_given(upper))
            &&& it@.len() <= spec_longest_between(spec_given(lower), spec_given(upper))
            &&& !spec_tight(spec_given(lower), spec_given(upper)) ==> it@.last() != 0x20
        },
        order is None ==> forall|o: Seq<u8>| #[trigger]
            spec_writable(o) ==> !spec_between(spec_given(lower), o, spec_given(upper)),
{
    let none: [u8; 0] = [];
    let l: &[u8] = match lower {
        Some(bytes) => bytes,
        None => none.as_slice(),
    };
    assert(l@ =~= spec_given(lower).unwrap_or(Seq::empty()));
    if !l.is_empty() && l[l.len() - 1] < 0x7E {
        let it = nudged(l, true);
        if fits(l, &it, upper) {
            return Some(it);
        }
    }
    if let Some(u) = upper {
        if !u.is_empty() && u[u.len() - 1] > 0x21 {
            let it = nudged(u, false);
            if fits(l, &it, upper) {
                return Some(it);
            }
        }
        if !u.is_empty() && u.len() < 50 && u[u.len() - 1] == 0x21 {
            let mut it = bytes_copy(u);
            let _ = it.pop();
            it.push(0x20);
            it.push(0x4F);
            assert(it@ == spec_before_last(u@));
            if fits(l, &it, upper) {
                return Some(it);
            }
        }
    }
    if l.len() < 50 {
        let mut it = bytes_copy(l);
        it.push(0x4F);
        if fits(l, &it, upper) {
            return Some(it);
        }
    }
    proof {
        if l@.len() < 50 {
            if let Some(u) = spec_given(upper) {
                if spec_less(l@, u) && u.len() < 50 && u.last() != 0x20 {
                    lemma_one_fits(l@, u);
                }
            } else {
                lemma_behind_fits(l@);
            }
        }
    }
    let least = next(l);
    proof {
        assert forall|o: Seq<u8>| #[trigger]
            spec_writable(o) && spec_between(
                spec_given(lower),
                o,
                spec_given(upper),
            ) implies least is Some && spec_fits(l@, least->0@, spec_given(upper)) by {
            assert(spec_less(l@, o));
            if let Some(u) = spec_given(upper) {
                lemma_less_total(o, least->0@);
                if spec_less(least->0@, o) {
                    lemma_less_through(least->0@, o, u);
                }
            }
        }
        if let Some(u) = spec_given(upper) {
            if least is Some && spec_less(least->0@, u) {
                lemma_less_through(l@, least->0@, u);
            }
        }
    }
    match least {
        Some(it) if fits(l, &it, upper) => Some(it),
        _ => None,
    }
}

// The numbers of several places.
/// A number in `width` digits, in base 94 from U+0021 to U+007E.
pub(super) open spec fn spec_number(place: nat, width: nat) -> Seq<u8>
    decreases width,
{
    if width == 0 {
        Seq::empty()
    } else {
        spec_number(place / 94, (width - 1) as nat).push((place % 94 + 0x21) as u8)
    }
}

/// How many numbers `width` digits tell apart.
pub(super) open spec fn spec_numbers(width: nat) -> nat
    decreases width,
{
    if width == 0 {
        1
    } else {
        94 * spec_numbers((width - 1) as nat)
    }
}

/// A number's digits are characters that count, and none is a space.
pub(super) proof fn lemma_number(place: nat, width: nat)
    ensures
        spec_number(place, width).len() == width,
        forall|i: int| 0 <= i < width ==> 0x21 <= #[trigger] spec_number(place, width)[i] <= 0x7E,
    decreases width,
{
    if width > 0 {
        lemma_number(place / 94, (width - 1) as nat);
    }
}

/// A smaller number sorts first.
proof fn lemma_number_parts(p: nat, q: nat, width: nat) -> (k: int)
    requires
        p < q < spec_numbers(width),
    ensures
        0 <= k < width,
        spec_parts_at(spec_number(p, width), spec_number(q, width), k),
    decreases width,
{
    let less = (width - 1) as nat;
    lemma_number(p, width);
    lemma_number(q, width);
    lemma_number(p / 94, less);
    lemma_number(q / 94, less);
    if p / 94 < q / 94 {
        lemma_number_parts(p / 94, q / 94, less)
    } else {
        width - 1
    }
}

/// Behind the same beginning a smaller number sorts first, and all sort behind
/// the beginning and what sorts before it.
pub(super) proof fn lemma_numbers_rise(base: Seq<u8>, p: nat, q: nat, width: nat)
    requires
        p < q < spec_numbers(width),
    ensures
        spec_less(base + spec_number(p, width), base + spec_number(q, width)),
{
    let k = lemma_number_parts(p, q, width);
    lemma_number(p, width);
    lemma_number(q, width);
    let (a, b) = (base + spec_number(p, width), base + spec_number(q, width));
    lemma_less_at(a, b, base.len() + k);
}

/// A number behind a beginning sorts behind that beginning.
pub(super) proof fn lemma_behind_base(base: Seq<u8>, place: nat, width: nat)
    requires
        width > 0,
    ensures
        spec_less(base, base + spec_number(place, width)),
{
    lemma_number(place, width);
    lemma_less_at(base, base + spec_number(place, width), base.len() as int);
}

/// `base` followed by the number of a place.
pub(super) fn numbered(base: &[u8], place: usize, width: usize) -> (order: Vec<u8>)
    ensures
        order@ == base@ + spec_number(place as nat, width as nat),
    decreases width,
{
    if width == 0 {
        let order = bytes_copy(base);
        assert(order@ =~= base@ + spec_number(place as nat, 0));
        return order;
    }
    let mut order = numbered(base, place / 94, width - 1);
    #[expect(clippy::cast_possible_truncation, reason = "a digit is below 94")]
    order.push((place % 94) as u8 + 0x21);
    assert(order@ =~= base@ + spec_number(place as nat, width as nat));
    order
}

/// The digits that tell the places of a rail apart (RA-8).
pub(super) fn digits(len: usize) -> (width: usize)
    ensures
        width == super::spec_digits(len as nat),
        len <= spec_numbers(width as nat),
        1 <= width <= 10,
{
    proof {
        reveal_with_fuel(spec_numbers, 11);
    }
    if len <= 94 {
        1
    } else if len <= 94 * 94 {
        2
    } else {
        10
    }
}

} // verus!
