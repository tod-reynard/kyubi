// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Sequence helpers the layout shares: the weight sum, order-keeping filters
//! of a sequence, and verified copies of vectors.
use vstd::prelude::*;

verus! {

/// The sum of a split's weights (WF-5).
pub open spec fn wsum(s: Seq<u32>) -> int
    decreases s.len(),
{
    if s.len() == 0 {
        0
    } else {
        wsum(s.drop_last()) + s.last() as int
    }
}

/// The set of a sequence's elements.
pub open spec fn seq_set<T>(s: Seq<T>) -> ISet<T> {
    ISet::new(|x: T| s.contains(x))
}

/// `s` without the elements that fail `pred`, in the same order.
pub open spec fn keep<T>(s: Seq<T>, pred: spec_fn(T) -> bool) -> Seq<T>
    decreases s.len(),
{
    if s.len() == 0 {
        Seq::empty()
    } else if pred(s.last()) {
        keep(s.drop_last(), pred).push(s.last())
    } else {
        keep(s.drop_last(), pred)
    }
}

/// The first element of `s` that satisfies `pred`.
pub open spec fn first_such<T>(s: Seq<T>, pred: spec_fn(T) -> bool) -> Option<T>
    decreases s.len(),
{
    if s.len() == 0 {
        None
    } else if pred(s[0]) {
        Some(s[0])
    } else {
        first_such(s.drop_first(), pred)
    }
}

/// A vector that holds `x` alone.
#[expect(
    clippy::vec_init_then_push,
    reason = "`vec!` expands to a call that Verus's API-safety check rejects"
)]
pub(crate) fn one<T>(x: T) -> (r: Vec<T>)
    ensures
        r@ == seq![x],
{
    let mut r = Vec::new();
    r.push(x);
    proof {
        assert(r@ =~= seq![x]);
    }
    r
}

/// A copy of a vector of plain values.
pub(crate) fn vec_copy<T: Copy>(v: &Vec<T>) -> (r: Vec<T>)
    ensures
        r@ == v@,
{
    let mut r: Vec<T> = Vec::new();
    let mut i: usize = 0;
    while i < v.len()
        invariant
            i <= v.len(),
            r@ == v@.take(i as int),
        decreases v.len() - i,
    {
        r.push(v.as_slice()[i]);
        proof {
            assert(v@.take(i as int + 1) =~= v@.take(i as int).push(v@[i as int]));
        }
        i += 1;
    }
    proof {
        assert(v@.take(v.len() as int) =~= v@);
    }
    r
}

/// Appends a copy of `w` to `v`.
pub(crate) fn vec_append<T: Copy>(v: &mut Vec<T>, w: &Vec<T>)
    ensures
        final(v)@ == old(v)@ + w@,
{
    let mut k: usize = 0;
    proof {
        assert(v@ =~= old(v)@ + w@.take(0));
    }
    while k < w.len()
        invariant
            k <= w@.len(),
            v@ == old(v)@ + w@.take(k as int),
        decreases w@.len() - k,
    {
        v.push(w.as_slice()[k]);
        proof {
            assert(w@.take(k as int + 1) =~= w@.take(k as int).push(w@[k as int]));
            assert(v@ =~= old(v)@ + w@.take(k as int + 1));
        }
        k += 1;
    }
    proof {
        assert(w@.take(w@.len() as int) =~= w@);
    }
}

/// The position of `x` in `v`, if it is there.
pub(crate) fn index_of_node(v: &Vec<super::NodeId>, x: super::NodeId) -> (r: Option<usize>)
    ensures
        match r {
            Some(i) => i < v@.len() && v@[i as int] == x && forall|k: int|
                0 <= k < i ==> v@[k] != x,
            None => !v@.contains(x),
        },
{
    let mut i: usize = 0;
    while i < v.len()
        invariant
            i <= v@.len(),
            forall|k: int| 0 <= k < i ==> v@[k] != x,
        decreases v@.len() - i,
    {
        if v.as_slice()[i].same(x) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// The position of `x` in `v`, if it is there.
pub(crate) fn index_of_panel(v: &Vec<super::PanelId>, x: super::PanelId) -> (r: Option<usize>)
    ensures
        match r {
            Some(i) => i < v@.len() && v@[i as int] == x && forall|k: int|
                0 <= k < i ==> v@[k] != x,
            None => !v@.contains(x),
        },
{
    let mut i: usize = 0;
    while i < v.len()
        invariant
            i <= v@.len(),
            forall|k: int| 0 <= k < i ==> v@[k] != x,
        decreases v@.len() - i,
    {
        if v.as_slice()[i].same(x) {
            return Some(i);
        }
        i += 1;
    }
    None
}

// The helpers below stand in for `v[i]`, `v[i] = x`, `Vec::insert` and
// `Vec::remove`. At the pinned Verus, the API-safety check rejects a crate
// that calls a `vstd` or `std` function whose specification has a
// `requires`, which those have; indexing through a slice does not.
/// The element of `v` at `i`.
pub(crate) fn get<T: Copy>(v: &Vec<T>, i: usize) -> (r: T)
    requires
        i < v@.len(),
    ensures
        r == v@[i as int],
{
    v.as_slice()[i]
}

/// Replaces the element of `v` at `i`.
pub(crate) fn vec_set<T: Copy>(v: &mut Vec<T>, i: usize, x: T)
    requires
        i < old(v)@.len(),
    ensures
        final(v)@ == old(v)@.update(i as int, x),
{
    v.as_mut_slice()[i] = x;
}

/// Inserts `x` into `v` at `i`.
pub(crate) fn vec_insert<T: Copy>(v: &mut Vec<T>, i: usize, x: T)
    requires
        i <= old(v)@.len(),
    ensures
        final(v)@ == old(v)@.insert(i as int, x),
{
    let ghost s0 = v@;
    let mut out: Vec<T> = Vec::new();
    let mut k: usize = 0;
    while k < i
        invariant
            k <= i <= s0.len(),
            v@ == s0,
            out@ == s0.take(k as int),
        decreases i - k,
    {
        out.push(v.as_slice()[k]);
        proof {
            assert(s0.take(k as int + 1) =~= s0.take(k as int).push(s0[k as int]));
        }
        k += 1;
    }
    out.push(x);
    while k < v.len()
        invariant
            i <= k <= s0.len(),
            v@ == s0,
            out@ == s0.take(i as int).push(x) + s0.subrange(i as int, k as int),
        decreases s0.len() - k,
    {
        out.push(v.as_slice()[k]);
        proof {
            assert(s0.subrange(i as int, k as int + 1) =~= s0.subrange(i as int, k as int).push(
                s0[k as int],
            ));
            assert(out@ =~= s0.take(i as int).push(x) + s0.subrange(i as int, k as int + 1));
        }
        k += 1;
    }
    proof {
        assert(out@ =~= s0.insert(i as int, x));
    }
    *v = out;
}

/// Removes and returns the element of `v` at `i`.
pub(crate) fn vec_remove<T: Copy>(v: &mut Vec<T>, i: usize) -> (r: T)
    requires
        i < old(v)@.len(),
    ensures
        r == old(v)@[i as int],
        final(v)@ == old(v)@.remove(i as int),
{
    let ghost s0 = v@;
    let r = v.as_slice()[i];
    let mut out: Vec<T> = Vec::new();
    let mut k: usize = 0;
    while k < i
        invariant
            k <= i < s0.len(),
            v@ == s0,
            out@ == s0.take(k as int),
        decreases i - k,
    {
        out.push(v.as_slice()[k]);
        proof {
            assert(s0.take(k as int + 1) =~= s0.take(k as int).push(s0[k as int]));
        }
        k += 1;
    }
    k = i + 1;
    while k < v.len()
        invariant
            i < k <= s0.len(),
            v@ == s0,
            out@ == s0.take(i as int) + s0.subrange(i as int + 1, k as int),
        decreases s0.len() - k,
    {
        out.push(v.as_slice()[k]);
        proof {
            assert(s0.subrange(i as int + 1, k as int + 1) =~= s0.subrange(
                i as int + 1,
                k as int,
            ).push(s0[k as int]));
            assert(out@ =~= s0.take(i as int) + s0.subrange(i as int + 1, k as int + 1));
        }
        k += 1;
    }
    proof {
        assert(out@ =~= s0.remove(i as int));
    }
    *v = out;
    r
}

pub(crate) proof fn lemma_wsum_add(a: Seq<u32>, b: Seq<u32>)
    ensures
        wsum(a + b) == wsum(a) + wsum(b),
    decreases b.len(),
{
    if b.len() == 0 {
        assert(a + b =~= a);
    } else {
        assert((a + b).drop_last() =~= a + b.drop_last());
        lemma_wsum_add(a, b.drop_last());
    }
}

pub(crate) proof fn lemma_wsum_one(x: u32)
    ensures
        wsum(seq![x]) == x,
{
    assert(seq![x].drop_last() =~= Seq::<u32>::empty());
    assert(wsum(Seq::<u32>::empty()) == 0);
}

pub(crate) proof fn lemma_wsum_two(x: u32, y: u32)
    ensures
        wsum(seq![x, y]) == x + y,
{
    assert(seq![x, y].drop_last() =~= seq![x]);
    lemma_wsum_one(x);
}

pub(crate) proof fn lemma_wsum_split(s: Seq<u32>, i: int)
    requires
        0 <= i <= s.len(),
    ensures
        wsum(s) == wsum(s.take(i)) + wsum(s.skip(i)),
{
    assert(s =~= s.take(i) + s.skip(i));
    lemma_wsum_add(s.take(i), s.skip(i));
}

pub(crate) proof fn lemma_wsum_nonneg(s: Seq<u32>)
    ensures
        wsum(s) >= 0,
    decreases s.len(),
{
    if s.len() > 0 {
        lemma_wsum_nonneg(s.drop_last());
    }
}

/// A prefix of the weights sums to no more than all of them.
pub(crate) proof fn lemma_wsum_take(s: Seq<u32>, i: int)
    requires
        0 <= i <= s.len(),
    ensures
        0 <= wsum(s.take(i)) <= wsum(s),
{
    lemma_wsum_split(s, i);
    lemma_wsum_nonneg(s.take(i));
    lemma_wsum_nonneg(s.skip(i));
}

/// One more element in the prefix adds its weight.
pub(crate) proof fn lemma_wsum_take_step(s: Seq<u32>, i: int)
    requires
        0 <= i < s.len(),
    ensures
        wsum(s.take(i + 1)) == wsum(s.take(i)) + s[i],
{
    assert(s.take(i + 1).drop_last() =~= s.take(i));
}

pub(crate) proof fn lemma_wsum_update(s: Seq<u32>, i: int, x: u32)
    requires
        0 <= i < s.len(),
    ensures
        wsum(s.update(i, x)) == wsum(s) - s[i] + x,
{
    let a = s.take(i);
    let b = s.skip(i + 1);
    assert(s =~= a + seq![s[i]] + b);
    assert(s.update(i, x) =~= a + seq![x] + b);
    lemma_wsum_add(a + seq![s[i]], b);
    lemma_wsum_add(a, seq![s[i]]);
    lemma_wsum_add(a + seq![x], b);
    lemma_wsum_add(a, seq![x]);
    lemma_wsum_one(s[i]);
    lemma_wsum_one(x);
}

pub(crate) proof fn lemma_wsum_insert(s: Seq<u32>, i: int, x: u32)
    requires
        0 <= i <= s.len(),
    ensures
        wsum(s.insert(i, x)) == wsum(s) + x,
{
    let a = s.take(i);
    let b = s.skip(i);
    assert(s =~= a + b);
    assert(s.insert(i, x) =~= a + seq![x] + b);
    lemma_wsum_add(a, b);
    lemma_wsum_add(a + seq![x], b);
    lemma_wsum_add(a, seq![x]);
    lemma_wsum_one(x);
}

pub(crate) proof fn lemma_wsum_remove(s: Seq<u32>, i: int)
    requires
        0 <= i < s.len(),
    ensures
        wsum(s.remove(i)) == wsum(s) - s[i],
{
    let a = s.take(i);
    let b = s.skip(i + 1);
    assert(s =~= a + seq![s[i]] + b);
    assert(s.remove(i) =~= a + b);
    lemma_wsum_add(a + seq![s[i]], b);
    lemma_wsum_add(a, seq![s[i]]);
    lemma_wsum_add(a, b);
    lemma_wsum_one(s[i]);
}

/// Every weight is at most the sum.
pub(crate) proof fn lemma_wsum_bound(s: Seq<u32>, i: int)
    requires
        0 <= i < s.len(),
    ensures
        s[i] <= wsum(s),
{
    lemma_wsum_split(s, i);
    lemma_wsum_nonneg(s.take(i));
    lemma_wsum_split(s.skip(i), 1);
    assert(s.skip(i).take(1) =~= seq![s[i]]);
    lemma_wsum_one(s[i]);
    lemma_wsum_nonneg(s.skip(i).skip(1));
}

pub(crate) proof fn lemma_keep_contains<T>(s: Seq<T>, pred: spec_fn(T) -> bool, x: T)
    ensures
        keep(s, pred).contains(x) <==> s.contains(x) && pred(x),
    decreases s.len(),
{
    if s.len() == 0 {
    } else {
        let t = s.drop_last();
        lemma_keep_contains(t, pred, x);
        assert(s =~= t.push(s.last()));
        if keep(s, pred).contains(x) {
            let j = choose|j: int| 0 <= j < keep(s, pred).len() && keep(s, pred)[j] == x;
            if pred(s.last()) {
                if j < keep(t, pred).len() {
                    assert(keep(t, pred)[j] == x);
                    assert(keep(t, pred).contains(x));
                    let k = choose|k: int| 0 <= k < t.len() && t[k] == x;
                    assert(s[k] == x);
                } else {
                    assert(s[s.len() - 1] == x);
                }
            } else {
                let k = choose|k: int| 0 <= k < t.len() && t[k] == x;
                assert(s[k] == x);
            }
        }
        if s.contains(x) && pred(x) {
            let k = choose|k: int| 0 <= k < s.len() && s[k] == x;
            if k < t.len() {
                assert(t[k] == x);
                assert(t.contains(x));
                let j = choose|j: int| 0 <= j < keep(t, pred).len() && keep(t, pred)[j] == x;
                assert(keep(s, pred)[j] == x);
            } else {
                assert(keep(s, pred)[keep(s, pred).len() - 1] == x);
            }
        }
    }
}

pub(crate) proof fn lemma_keep_no_duplicates<T>(s: Seq<T>, pred: spec_fn(T) -> bool)
    requires
        s.no_duplicates(),
    ensures
        keep(s, pred).no_duplicates(),
        keep(s, pred).len() <= s.len(),
    decreases s.len(),
{
    if s.len() > 0 {
        let t = s.drop_last();
        lemma_keep_no_duplicates(t, pred);
        if pred(s.last()) {
            lemma_keep_contains(t, pred, s.last());
            if t.contains(s.last()) {
                let k = choose|k: int| 0 <= k < t.len() && t[k] == s.last();
                assert(s[k] == s[s.len() - 1]);
            }
            let r = keep(t, pred);
            assert forall|i: int, j: int|
                0 <= i < r.len() + 1 && 0 <= j < r.len() + 1 && i != j implies r.push(s.last())[i]
                != r.push(s.last())[j] by {
                if i < r.len() && j < r.len() {
                } else if i < r.len() {
                    assert(r.contains(r[i]));
                } else {
                    assert(r.contains(r[j]));
                }
            }
        }
    }
}

/// `keep` over one more element.
pub(crate) proof fn lemma_keep_step<T>(s: Seq<T>, pred: spec_fn(T) -> bool, i: int)
    requires
        0 <= i < s.len(),
    ensures
        keep(s.take(i + 1), pred) == if pred(s[i]) {
            keep(s.take(i), pred).push(s[i])
        } else {
            keep(s.take(i), pred)
        },
{
    assert(s.take(i + 1).drop_last() =~= s.take(i));
}

/// Skipping an element that fails `pred` does not change the first match.
pub(crate) proof fn lemma_first_such_step<T>(s: Seq<T>, pred: spec_fn(T) -> bool, i: int)
    requires
        0 <= i < s.len(),
        !pred(s[i]),
    ensures
        first_such(s.skip(i), pred) == first_such(s.skip(i + 1), pred),
{
    assert(s.skip(i).drop_first() =~= s.skip(i + 1));
}

/// What `first_such` returns: a match with no match before it, or nothing
/// when no element matches.
pub(crate) proof fn lemma_first_such<T>(s: Seq<T>, pred: spec_fn(T) -> bool)
    ensures
        match first_such(s, pred) {
            Some(x) => exists|i: int|
                0 <= i < s.len() && s[i] == x && pred(x) && forall|j: int|
                    0 <= j < i ==> !pred(#[trigger] s[j]),
            None => forall|j: int| 0 <= j < s.len() ==> !pred(#[trigger] s[j]),
        },
    decreases s.len(),
{
    if s.len() == 0 {
    } else if pred(s[0]) {
        assert(s[0] == s[0] && forall|j: int| 0 <= j < 0 ==> !pred(#[trigger] s[j]));
    } else {
        let t = s.drop_first();
        lemma_first_such(t, pred);
        match first_such(t, pred) {
            Some(x) => {
                let i = choose|i: int|
                    0 <= i < t.len() && t[i] == x && pred(x) && forall|j: int|
                        0 <= j < i ==> !pred(#[trigger] t[j]);
                assert(s[i + 1] == x);
                assert forall|j: int| 0 <= j < i + 1 implies !pred(#[trigger] s[j]) by {
                    if j > 0 {
                        assert(t[j - 1] == s[j]);
                    }
                }
            },
            None => {
                assert forall|j: int| 0 <= j < s.len() implies !pred(#[trigger] s[j]) by {
                    if j > 0 {
                        assert(t[j - 1] == s[j]);
                    }
                }
            },
        }
    }
}

/// What inserting an element does to a sequence.
pub(crate) proof fn lemma_insert_props<T>(s: Seq<T>, i: int, a: T)
    requires
        0 <= i <= s.len(),
    ensures
        s.insert(i, a).len() == s.len() + 1,
        s.insert(i, a)[i] == a,
        forall|k: int| 0 <= k < i ==> #[trigger] s.insert(i, a)[k] == s[k],
        forall|k: int| i < k <= s.len() ==> #[trigger] s.insert(i, a)[k] == s[k - 1],
        forall|x: T| #[trigger] s.insert(i, a).contains(x) <==> x == a || s.contains(x),
        s.no_duplicates() && !s.contains(a) ==> s.insert(i, a).no_duplicates(),
{
    let t = s.insert(i, a);
    assert forall|x: T| #[trigger] t.contains(x) <==> x == a || s.contains(x) by {
        if t.contains(x) {
            let k = choose|k: int| 0 <= k < t.len() && t[k] == x;
            if k < i {
                assert(s[k] == x);
            } else if k > i {
                assert(s[k - 1] == x);
            }
        }
        if s.contains(x) {
            let k = choose|k: int| 0 <= k < s.len() && s[k] == x;
            if k < i {
                assert(t[k] == x);
            } else {
                assert(t[k + 1] == x);
            }
        }
        if x == a {
            assert(t[i] == x);
        }
    }
    if s.no_duplicates() && !s.contains(a) {
        assert forall|j: int, k: int| 0 <= j < t.len() && 0 <= k < t.len() && j != k implies t[j]
            != t[k] by {
            let j2 = if j < i {
                j
            } else {
                j - 1
            };
            let k2 = if k < i {
                k
            } else {
                k - 1
            };
            if j == i {
                assert(s[k2] == t[k]);
                assert(s.contains(s[k2]));
            } else if k == i {
                assert(s[j2] == t[j]);
                assert(s.contains(s[j2]));
            } else {
                assert(s[j2] == t[j]);
                assert(s[k2] == t[k]);
            }
        }
    }
}

/// What removing an element does to a sequence.
pub(crate) proof fn lemma_remove_props<T>(s: Seq<T>, i: int)
    requires
        0 <= i < s.len(),
    ensures
        s.remove(i).len() == s.len() - 1,
        forall|k: int| 0 <= k < i ==> #[trigger] s.remove(i)[k] == s[k],
        forall|k: int| i <= k < s.len() - 1 ==> #[trigger] s.remove(i)[k] == s[k + 1],
        forall|x: T| #[trigger] s.remove(i).contains(x) ==> s.contains(x),
        forall|k: int| 0 <= k < s.len() && k != i ==> s.remove(i).contains(#[trigger] s[k]),
        s.no_duplicates() ==> s.remove(i).no_duplicates() && !s.remove(i).contains(s[i]),
{
    let t = s.remove(i);
    assert forall|x: T| #[trigger] t.contains(x) implies s.contains(x) by {
        let k = choose|k: int| 0 <= k < t.len() && t[k] == x;
        if k < i {
            assert(s[k] == x);
        } else {
            assert(s[k + 1] == x);
        }
    }
    assert forall|k: int| 0 <= k < s.len() && k != i implies t.contains(#[trigger] s[k]) by {
        if k < i {
            assert(t[k] == s[k]);
        } else {
            assert(t[k - 1] == s[k]);
        }
    }
    if s.no_duplicates() {
        assert forall|j: int, k: int| 0 <= j < t.len() && 0 <= k < t.len() && j != k implies t[j]
            != t[k] by {
            let j2 = if j < i {
                j
            } else {
                j + 1
            };
            let k2 = if k < i {
                k
            } else {
                k + 1
            };
            assert(s[j2] == t[j]);
            assert(s[k2] == t[k]);
        }
        if t.contains(s[i]) {
            let k = choose|k: int| 0 <= k < t.len() && t[k] == s[i];
            let k2 = if k < i {
                k
            } else {
                k + 1
            };
            assert(s[k2] == t[k]);
        }
    }
}

/// What replacing an element does to a sequence.
pub(crate) proof fn lemma_update_props<T>(s: Seq<T>, i: int, a: T)
    requires
        0 <= i < s.len(),
    ensures
        s.update(i, a).contains(a),
        forall|x: T| #[trigger] s.update(i, a).contains(x) ==> x == a || s.contains(x),
        forall|k: int| 0 <= k < s.len() && k != i ==> s.update(i, a).contains(#[trigger] s[k]),
        s.no_duplicates() && !s.contains(a) ==> s.update(i, a).no_duplicates() && !s.update(
            i,
            a,
        ).contains(s[i]),
{
    let t = s.update(i, a);
    assert(t[i] == a);
    assert forall|x: T| #[trigger] t.contains(x) implies x == a || s.contains(x) by {
        let k = choose|k: int| 0 <= k < t.len() && t[k] == x;
        if k != i {
            assert(s[k] == x);
        }
    }
    assert forall|k: int| 0 <= k < s.len() && k != i implies t.contains(#[trigger] s[k]) by {
        assert(t[k] == s[k]);
    }
    if s.no_duplicates() && !s.contains(a) {
        assert forall|j: int, k: int| 0 <= j < t.len() && 0 <= k < t.len() && j != k implies t[j]
            != t[k] by {
            if j == i {
                assert(s.contains(s[k]));
            } else if k == i {
                assert(s.contains(s[j]));
            }
        }
        if t.contains(s[i]) {
            let k = choose|k: int| 0 <= k < t.len() && t[k] == s[i];
            if k != i {
                assert(s[k] == s[i]);
            } else {
                assert(s.contains(s[i]));
            }
        }
    }
}

/// What pushing an element does to membership.
pub(crate) proof fn lemma_push_contains<T>(s: Seq<T>, a: T)
    ensures
        forall|x: T| #[trigger] s.push(a).contains(x) <==> s.contains(x) || x == a,
{
    let t = s.push(a);
    assert forall|x: T| #[trigger] t.contains(x) <==> s.contains(x) || x == a by {
        if t.contains(x) {
            let k = choose|k: int| 0 <= k < t.len() && t[k] == x;
            if k < s.len() {
                assert(s[k] == x);
            }
        }
        if s.contains(x) {
            let k = choose|k: int| 0 <= k < s.len() && s[k] == x;
            assert(t[k] == x);
        }
        if x == a {
            assert(t[s.len() as int] == x);
        }
    }
}

/// `keep` drops exactly the first element when it alone fails `pred`.
pub(crate) proof fn lemma_keep_drop_first<T>(s: Seq<T>, pred: spec_fn(T) -> bool)
    requires
        s.len() >= 1,
        !pred(s[0]),
        forall|i: int| 1 <= i < s.len() ==> pred(#[trigger] s[i]),
    ensures
        keep(s, pred) == s.drop_first(),
    decreases s.len(),
{
    if s.len() == 1 {
        assert(s.drop_last() =~= Seq::<T>::empty());
        assert(keep(s.drop_last(), pred) =~= Seq::<T>::empty());
        assert(s.drop_first() =~= Seq::<T>::empty());
    } else {
        let t = s.drop_last();
        assert forall|i: int| 1 <= i < t.len() implies pred(#[trigger] t[i]) by {
            assert(t[i] == s[i]);
        }
        lemma_keep_drop_first(t, pred);
        assert(pred(s.last()));
        assert(t.drop_first().push(s.last()) =~= s.drop_first());
    }
}

/// Two predicates that agree on every element keep the same elements.
pub(crate) proof fn lemma_keep_agree<T>(s: Seq<T>, p1: spec_fn(T) -> bool, p2: spec_fn(T) -> bool)
    requires
        forall|i: int| 0 <= i < s.len() ==> p1(#[trigger] s[i]) == p2(s[i]),
    ensures
        keep(s, p1) == keep(s, p2),
    decreases s.len(),
{
    if s.len() > 0 {
        let t = s.drop_last();
        assert forall|i: int| 0 <= i < t.len() implies p1(#[trigger] t[i]) == p2(t[i]) by {
            assert(t[i] == s[i]);
        }
        lemma_keep_agree(t, p1, p2);
        assert(s.last() == s[s.len() - 1]);
    }
}

/// Keeping all that `p1` keeps but for one element takes that element out.
pub(crate) proof fn lemma_keep_all_but<T>(
    s: Seq<T>,
    p1: spec_fn(T) -> bool,
    p2: spec_fn(T) -> bool,
    j: int,
)
    requires
        s.no_duplicates(),
        0 <= j < keep(s, p1).len(),
        forall|i: int|
            0 <= i < s.len() ==> (p2(#[trigger] s[i]) <==> p1(s[i]) && s[i] != keep(s, p1)[j]),
    ensures
        keep(s, p2) == keep(s, p1).remove(j),
    decreases s.len(),
{
    let t = s.drop_last();
    let x = keep(s, p1)[j];
    let z = s.last();
    if p1(z) && j == keep(t, p1).len() {
        lemma_keep_agree(t, p1, p2);
        assert(keep(s, p1).remove(j) =~= keep(t, p1));
    } else {
        lemma_keep_all_but(t, p1, p2, j);
        if p1(z) {
            lemma_keep_contains(t, p1, x);
            assert(keep(s, p1).remove(j) =~= keep(t, p1).remove(j).push(z));
        }
    }
}

/// `keep` changes nothing when every element satisfies `pred`.
pub(crate) proof fn lemma_keep_all<T>(s: Seq<T>, pred: spec_fn(T) -> bool)
    requires
        forall|i: int| 0 <= i < s.len() ==> pred(#[trigger] s[i]),
    ensures
        keep(s, pred) == s,
    decreases s.len(),
{
    if s.len() > 0 {
        let t = s.drop_last();
        assert forall|i: int| 0 <= i < t.len() implies pred(#[trigger] t[i]) by {
            assert(t[i] == s[i]);
        }
        lemma_keep_all(t, pred);
        assert(t.push(s.last()) =~= s);
    } else {
        assert(s =~= Seq::<T>::empty());
    }
}

} // verus!
