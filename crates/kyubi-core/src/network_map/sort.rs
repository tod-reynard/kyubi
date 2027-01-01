// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Verified merge-sort, deduplication, binary-search, and slice helpers shared
//! across `kyubi-core::network_map` (component 183, NM-1 to NM-13).
use super::{NodeKind, NodeRef};
#[cfg(verus_only)]
use super::{
    spec_kind_rank, spec_node_ref_lt, spec_strictly_ascending_node_refs,
    spec_strictly_ascending_u64,
};
use vstd::prelude::*;

verus! {

/// Ordered pair of `u64` keys sorted lexicographically by `(first, second)`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Pair {
    pub first: u64,
    pub second: u64,
}

/// Strict lexicographic order on [`Pair`].
pub(super) open spec fn spec_pair_lt(a: Pair, b: Pair) -> bool {
    a.first < b.first || (a.first == b.first && a.second < b.second)
}

/// Strictly ascending sequence of [`Pair`] values (implies no duplicates).
pub(super) open spec fn spec_pairs_sorted(s: Seq<Pair>) -> bool {
    forall|i: int, j: int| #![trigger s[i], s[j]] 0 <= i < j < s.len() ==> spec_pair_lt(s[i], s[j])
}

/// Membership equivalence for `Seq::push`.
pub(super) proof fn lemma_push_contains<T>(s: Seq<T>, x: T)
    ensures
        forall|v: T|
            #![trigger s.push(x).contains(v)]
            #![trigger s.contains(v)]
            s.push(x).contains(v) <==> (s.contains(v) || v == x),
{
    let pushed = s.push(x);
    assert forall|v: T|
        #![trigger pushed.contains(v)]
        #![trigger s.contains(v)]
        pushed.contains(v) <==> (s.contains(v) || v == x) by {
        if pushed.contains(v) {
            let idx = choose|idx: int| 0 <= idx < pushed.len() && pushed[idx] == v;
            if idx < s.len() {
                assert(s[idx] == v);
            } else {
                assert(pushed[s.len() as int] == x);
            }
        }
        if v == x {
            assert(pushed[s.len() as int] == v);
        } else if s.contains(v) {
            let idx = choose|idx: int| 0 <= idx < s.len() && s[idx] == v;
            assert(pushed[idx] == v);
        }
    }
}

/// Membership equivalence for sequence concatenation.
pub(super) proof fn lemma_concat_contains<T>(a: Seq<T>, b: Seq<T>)
    ensures
        forall|v: T|
            #![trigger (a + b).contains(v)]
            #![trigger a.contains(v)]
            #![trigger b.contains(v)]
            (a + b).contains(v) <==> (a.contains(v) || b.contains(v)),
{
    let ab = a + b;
    assert forall|v: T|
        #![trigger ab.contains(v)]
        #![trigger a.contains(v)]
        #![trigger b.contains(v)]
        ab.contains(v) <==> (a.contains(v) || b.contains(v)) by {
        if ab.contains(v) {
            let idx = choose|idx: int| 0 <= idx < ab.len() && ab[idx] == v;
            if idx < a.len() {
                assert(a[idx] == v);
            } else {
                assert(b[idx - a.len()] == v);
            }
        }
        if a.contains(v) {
            let idx = choose|idx: int| 0 <= idx < a.len() && a[idx] == v;
            assert(ab[idx] == v);
        } else if b.contains(v) {
            let idx = choose|idx: int| 0 <= idx < b.len() && b[idx] == v;
            assert(ab[a.len() + idx] == v);
        }
    }
}

/// Trichotomy and transitivity of `spec_node_ref_lt`.
pub(super) proof fn lemma_node_ref_lt_props(a: NodeRef, b: NodeRef, c: NodeRef)
    ensures
        !spec_node_ref_lt(a, a),
        a == b || spec_node_ref_lt(a, b) || spec_node_ref_lt(b, a),
        spec_node_ref_lt(a, b) && spec_node_ref_lt(b, c) ==> spec_node_ref_lt(a, c),
{
}

/// Two strictly ascending [`NodeRef`] sequences with identical elements are equal.
pub(super) proof fn lemma_strictly_ascending_node_refs_eq(a: Seq<NodeRef>, b: Seq<NodeRef>)
    requires
        spec_strictly_ascending_node_refs(a),
        spec_strictly_ascending_node_refs(b),
        forall|v: NodeRef| a.contains(v) <==> b.contains(v),
    ensures
        a =~= b,
    decreases a.len(),
{
    if a.len() == 0 {
        if b.len() > 0 {
            assert(b.contains(b[0]));
            assert(a.contains(b[0]));
        }
    } else {
        assert(a.contains(a[0]));
        assert(b.contains(a[0]));
        let jb = choose|j: int| 0 <= j < b.len() && b[j] == a[0];
        if jb > 0 {
            assert(spec_node_ref_lt(b[0], b[jb]));
            assert(b.contains(b[0]));
            assert(a.contains(b[0]));
            let ia = choose|i: int| 0 <= i < a.len() && a[i] == b[0];
            if ia > 0 {
                assert(spec_node_ref_lt(a[0], a[ia]));
            }
        }
        assert(a[0] == b[0]);
        let a1 = a.skip(1);
        let b1 = b.skip(1);
        assert forall|i: int, j: int|
            #![trigger a1[i], a1[j]]
            0 <= i < j < a1.len() implies spec_node_ref_lt(a1[i], a1[j]) by {
            assert(a1[i] == a[i + 1]);
            assert(a1[j] == a[j + 1]);
        }
        assert forall|i: int, j: int|
            #![trigger b1[i], b1[j]]
            0 <= i < j < b1.len() implies spec_node_ref_lt(b1[i], b1[j]) by {
            assert(b1[i] == b[i + 1]);
            assert(b1[j] == b[j + 1]);
        }
        assert forall|v: NodeRef| a1.contains(v) <==> b1.contains(v) by {
            if a1.contains(v) {
                let i = choose|i: int| 0 <= i < a1.len() && a1[i] == v;
                assert(a[i + 1] == v);
                assert(spec_node_ref_lt(a[0], a[i + 1]));
                assert(b.contains(v));
                let j = choose|j: int| 0 <= j < b.len() && b[j] == v;
                assert(j > 0);
                assert(b1[j - 1] == v);
            }
            if b1.contains(v) {
                let j = choose|j: int| 0 <= j < b1.len() && b1[j] == v;
                assert(b[j + 1] == v);
                assert(spec_node_ref_lt(b[0], b[j + 1]));
                assert(a.contains(v));
                let i = choose|i: int| 0 <= i < a.len() && a[i] == v;
                assert(i > 0);
                assert(a1[i - 1] == v);
            }
        }
        lemma_strictly_ascending_node_refs_eq(a1, b1);
        assert(a =~= seq![a[0]] + a1);
        assert(b =~= seq![b[0]] + b1);
    }
}

/// Copies a slice of `u64` values into a new `Vec<u64>`.
pub(super) fn clone_u64_slice(xs: &[u64]) -> (out: Vec<u64>)
    ensures
        out@ == xs@,
{
    let mut out: Vec<u64> = Vec::new();
    let mut i: usize = 0;
    while i < xs.len()
        invariant
            i <= xs@.len(),
            out@ == xs@.take(i as int),
        decreases xs@.len() - i,
    {
        out.push(xs[i]);
        proof {
            assert(xs@.take(i + 1) =~= xs@.take(i as int).push(xs@[i as int]));
        }
        i += 1;
    }
    proof {
        assert(xs@.take(xs@.len() as int) =~= xs@);
    }
    out
}

/// Linear scan for `key` in `xs`.
pub(super) fn contains_u64_linear(xs: &[u64], key: u64) -> (found: bool)
    ensures
        found == xs@.contains(key),
{
    let mut i: usize = 0;
    while i < xs.len()
        invariant
            i <= xs@.len(),
            forall|k: int| 0 <= k < i ==> xs@[k] != key,
        decreases xs@.len() - i,
    {
        if xs[i] == key {
            return true;
        }
        i += 1;
    }
    false
}

/// Binary search for `key` in a strictly ascending `u64` slice.
pub(super) fn binary_search_u64(sorted: &[u64], key: u64) -> (found: Option<usize>)
    requires
        spec_strictly_ascending_u64(sorted@),
    ensures
        found matches Some(i) ==> i < sorted@.len() && sorted@[i as int] == key,
        found is Some <==> sorted@.contains(key),
{
    let mut lo: usize = 0;
    let mut hi: usize = sorted.len();
    while lo < hi
        invariant
            lo <= hi <= sorted@.len(),
            spec_strictly_ascending_u64(sorted@),
            forall|k: int| 0 <= k < lo ==> sorted@[k] < key,
            forall|k: int| hi <= k < sorted@.len() ==> key < sorted@[k],
        decreases hi - lo,
    {
        let mid = lo + (hi - lo) / 2;
        if sorted[mid] == key {
            return Some(mid);
        }
        if sorted[mid] < key {
            proof {
                assert forall|k: int| 0 <= k < mid + 1 implies sorted@[k] < key by {
                    if k < mid as int {
                        assert(sorted@[k] < sorted@[mid as int]);
                    }
                }
            }
            lo = mid + 1;
        } else {
            proof {
                assert forall|k: int| mid <= k < sorted@.len() implies key < sorted@[k] by {
                    if k > mid as int {
                        assert(sorted@[mid as int] < sorted@[k]);
                    }
                }
            }
            hi = mid;
        }
    }
    None
}

/// Merges two strictly ascending `u64` slices into one deduplicated strictly
/// ascending `Vec<u64>`.
fn merge_dedup_u64(a: &[u64], b: &[u64]) -> (out: Vec<u64>)
    requires
        spec_strictly_ascending_u64(a@),
        spec_strictly_ascending_u64(b@),
    ensures
        spec_strictly_ascending_u64(out@),
        forall|v: u64|
            #![trigger out@.contains(v)]
            #![trigger a@.contains(v)]
            #![trigger b@.contains(v)]
            out@.contains(v) <==> (a@.contains(v) || b@.contains(v)),
{
    let mut out: Vec<u64> = Vec::new();
    let mut i: usize = 0;
    let mut j: usize = 0;
    while i < a.len() || j < b.len()
        invariant
            i <= a@.len(),
            j <= b@.len(),
            spec_strictly_ascending_u64(a@),
            spec_strictly_ascending_u64(b@),
            spec_strictly_ascending_u64(out@),
            out@.len() > 0 ==> (i < a@.len() ==> out@.last() < a@[i as int]),
            out@.len() > 0 ==> (j < b@.len() ==> out@.last() < b@[j as int]),
            forall|v: u64|
                #![trigger out@.contains(v)]
                #![trigger a@.take(i as int).contains(v)]
                #![trigger b@.take(j as int).contains(v)]
                out@.contains(v) <==> (a@.take(i as int).contains(v) || b@.take(j as int).contains(
                    v,
                )),
        decreases (a@.len() - i) + (b@.len() - j),
    {
        if i < a.len() && (j == b.len() || a[i] < b[j]) {
            let item = a[i];
            let ghost prev_out = out@;
            out.push(item);
            proof {
                lemma_push_contains(prev_out, item);
                lemma_push_contains(a@.take(i as int), item);
                assert(a@.take(i + 1) =~= a@.take(i as int).push(item));
                if i + 1 < a@.len() {
                    assert(a@[i as int] < a@[i + 1]);
                }
                assert forall|p: int, q: int|
                    #![trigger out@[p], out@[q]]
                    0 <= p < q < out@.len() implies out@[p] < out@[q] by {
                    if q == prev_out.len() as int {
                        if p < prev_out.len() - 1 {
                            assert(prev_out[p] < prev_out[prev_out.len() - 1]);
                        }
                    }
                }
            }
            i += 1;
        } else if j < b.len() && (i == a.len() || b[j] < a[i]) {
            let item = b[j];
            let ghost prev_out = out@;
            out.push(item);
            proof {
                lemma_push_contains(prev_out, item);
                lemma_push_contains(b@.take(j as int), item);
                assert(b@.take(j + 1) =~= b@.take(j as int).push(item));
                if j + 1 < b@.len() {
                    assert(b@[j as int] < b@[j + 1]);
                }
                assert forall|p: int, q: int|
                    #![trigger out@[p], out@[q]]
                    0 <= p < q < out@.len() implies out@[p] < out@[q] by {
                    if q == prev_out.len() as int {
                        if p < prev_out.len() - 1 {
                            assert(prev_out[p] < prev_out[prev_out.len() - 1]);
                        }
                    }
                }
            }
            j += 1;
        } else {
            let item = a[i];
            let ghost prev_out = out@;
            out.push(item);
            proof {
                lemma_push_contains(prev_out, item);
                lemma_push_contains(a@.take(i as int), item);
                lemma_push_contains(b@.take(j as int), item);
                assert(a@.take(i + 1) =~= a@.take(i as int).push(item));
                assert(b@.take(j + 1) =~= b@.take(j as int).push(item));
                if i + 1 < a@.len() {
                    assert(a@[i as int] < a@[i + 1]);
                }
                if j + 1 < b@.len() {
                    assert(b@[j as int] < b@[j + 1]);
                }
                assert forall|p: int, q: int|
                    #![trigger out@[p], out@[q]]
                    0 <= p < q < out@.len() implies out@[p] < out@[q] by {
                    if q == prev_out.len() as int {
                        if p < prev_out.len() - 1 {
                            assert(prev_out[p] < prev_out[prev_out.len() - 1]);
                        }
                    }
                }
            }
            i += 1;
            j += 1;
        }
    }
    proof {
        assert(a@.take(a@.len() as int) =~= a@);
        assert(b@.take(b@.len() as int) =~= b@);
    }
    out
}

/// Merge-sorts and deduplicates `xs[from..to]`.
fn sort_dedup_u64_range(xs: &[u64], from: usize, to: usize) -> (out: Vec<u64>)
    requires
        from <= to <= xs@.len(),
    ensures
        spec_strictly_ascending_u64(out@),
        forall|v: u64|
            #![trigger out@.contains(v)]
            #![trigger xs@.subrange(from as int, to as int).contains(v)]
            out@.contains(v) <==> xs@.subrange(from as int, to as int).contains(v),
    decreases to - from,
{
    let len = to - from;
    if len == 0 {
        return Vec::new();
    }
    if len == 1 {
        let out: Vec<u64> = vec![xs[from]];
        proof {
            assert(out@ =~= xs@.subrange(from as int, to as int));
        }
        return out;
    }
    let mid = from + len / 2;
    let left = sort_dedup_u64_range(xs, from, mid);
    let right = sort_dedup_u64_range(xs, mid, to);
    let merged = merge_dedup_u64(&left, &right);
    proof {
        let s1 = xs@.subrange(from as int, mid as int);
        let s2 = xs@.subrange(mid as int, to as int);
        assert(xs@.subrange(from as int, to as int) =~= s1 + s2);
        lemma_concat_contains(s1, s2);
    }
    merged
}

/// Merge-sorts and deduplicates `xs` into a strictly ascending `Vec<u64>`.
pub(super) fn sort_dedup_u64(xs: &[u64]) -> (out: Vec<u64>)
    ensures
        spec_strictly_ascending_u64(out@),
        forall|v: u64|
            #![trigger out@.contains(v)]
            #![trigger xs@.contains(v)]
            out@.contains(v) <==> xs@.contains(v),
{
    let out = sort_dedup_u64_range(xs, 0, xs.len());
    proof {
        assert(xs@.subrange(0, xs@.len() as int) =~= xs@);
    }
    out
}

/// Exec comparison matching `spec_pair_lt`.
fn pair_lt_exec(a: Pair, b: Pair) -> (lt: bool)
    ensures
        lt == spec_pair_lt(a, b),
{
    a.first < b.first || (a.first == b.first && a.second < b.second)
}

/// Binary search for `(first, second)` in a strictly sorted `Pair` slice.
pub(super) fn binary_search_pair(sorted: &[Pair], first: u64, second: u64) -> (found: Option<usize>)
    requires
        spec_pairs_sorted(sorted@),
    ensures
        found matches Some(i) ==> i < sorted@.len() && sorted@[i as int] == (Pair {
            first,
            second,
        }),
        found is Some <==> sorted@.contains(Pair { first, second }),
{
    let key = Pair { first, second };
    let mut lo: usize = 0;
    let mut hi: usize = sorted.len();
    while lo < hi
        invariant
            lo <= hi <= sorted@.len(),
            key == (Pair { first, second }),
            spec_pairs_sorted(sorted@),
            forall|k: int| 0 <= k < lo ==> spec_pair_lt(#[trigger] sorted@[k], key),
            forall|k: int| hi <= k < sorted@.len() ==> spec_pair_lt(key, #[trigger] sorted@[k]),
        decreases hi - lo,
    {
        let mid = lo + (hi - lo) / 2;
        if pair_lt_exec(sorted[mid], key) {
            proof {
                assert forall|k: int| 0 <= k < mid + 1 implies spec_pair_lt(
                    #[trigger] sorted@[k],
                    key,
                ) by {
                    if k < mid as int {
                        assert(spec_pair_lt(sorted@[k], sorted@[mid as int]));
                    }
                }
            }
            lo = mid + 1;
        } else if pair_lt_exec(key, sorted[mid]) {
            proof {
                assert forall|k: int| mid <= k < sorted@.len() implies spec_pair_lt(
                    key,
                    #[trigger] sorted@[k],
                ) by {
                    if k > mid as int {
                        assert(spec_pair_lt(sorted@[mid as int], sorted@[k]));
                    }
                }
            }
            hi = mid;
        } else {
            return Some(mid);
        }
    }
    None
}

/// First index `idx` in `sorted` where `sorted[idx].first >= first` (or `sorted.len()`).
pub(super) fn lower_bound_pair_first(sorted: &[Pair], first: u64) -> (idx: usize)
    requires
        spec_pairs_sorted(sorted@),
    ensures
        idx <= sorted@.len(),
        forall|k: int| 0 <= k < idx ==> (#[trigger] sorted@[k]).first < first,
        forall|k: int| idx <= k < sorted@.len() ==> (#[trigger] sorted@[k]).first >= first,
{
    let mut lo: usize = 0;
    let mut hi: usize = sorted.len();
    while lo < hi
        invariant
            lo <= hi <= sorted@.len(),
            spec_pairs_sorted(sorted@),
            forall|k: int| 0 <= k < lo ==> (#[trigger] sorted@[k]).first < first,
            forall|k: int| hi <= k < sorted@.len() ==> (#[trigger] sorted@[k]).first >= first,
        decreases hi - lo,
    {
        let mid = lo + (hi - lo) / 2;
        if sorted[mid].first < first {
            proof {
                assert forall|k: int| 0 <= k < mid + 1 implies (#[trigger] sorted@[k]).first
                    < first by {
                    if k < mid as int {
                        assert(spec_pair_lt(sorted@[k], sorted@[mid as int]));
                    }
                }
            }
            lo = mid + 1;
        } else {
            proof {
                assert forall|k: int| mid <= k < sorted@.len() implies (#[trigger] sorted@[k]).first
                    >= first by {
                    if k > mid as int {
                        assert(spec_pair_lt(sorted@[mid as int], sorted@[k]));
                    }
                }
            }
            hi = mid;
        }
    }
    lo
}

/// Extracts the strictly ascending `second` values for all entries in `sorted`
/// whose `first == first`.
pub(super) fn extract_seconds_for_first(sorted: &[Pair], first: u64) -> (out: Vec<u64>)
    requires
        spec_pairs_sorted(sorted@),
    ensures
        spec_strictly_ascending_u64(out@),
        forall|s: u64|
            #![trigger out@.contains(s)]
            #![trigger sorted@.contains(Pair { first, second: s })]
            out@.contains(s) <==> sorted@.contains(Pair { first, second: s }),
{
    let lo = lower_bound_pair_first(sorted, first);
    let mut out: Vec<u64> = Vec::new();
    let mut j: usize = lo;
    while j < sorted.len() && sorted[j].first == first
        invariant
            lo <= j <= sorted@.len(),
            spec_pairs_sorted(sorted@),
            forall|k: int| 0 <= k < lo ==> (#[trigger] sorted@[k]).first < first,
            forall|k: int| lo <= k < sorted@.len() ==> (#[trigger] sorted@[k]).first >= first,
            forall|k: int| lo <= k < j ==> (#[trigger] sorted@[k]).first == first,
            out@.len() == j - lo,
            forall|t: int| 0 <= t < out@.len() ==> out@[t] == sorted@[lo + t].second,
            spec_strictly_ascending_u64(out@),
        decreases sorted@.len() - j,
    {
        let s = sorted[j].second;
        out.push(s);
        proof {
            assert forall|p: int, q: int|
                #![trigger out@[p], out@[q]]
                0 <= p < q < out@.len() implies out@[p] < out@[q] by {
                assert(spec_pair_lt(sorted@[lo + p], sorted@[lo + q]));
                assert(sorted@[lo + p].first == first);
                assert(sorted@[lo + q].first == first);
            }
        }
        j += 1;
    }
    proof {
        assert forall|s: u64|
            #![trigger out@.contains(s)]
            #![trigger sorted@.contains(Pair { first, second: s })]
            out@.contains(s) <==> sorted@.contains(Pair { first, second: s }) by {
            if out@.contains(s) {
                let t = choose|t: int| 0 <= t < out@.len() && out@[t] == s;
                assert(sorted@[lo + t] == (Pair { first, second: s }));
            }
            if sorted@.contains(Pair { first, second: s }) {
                let k = choose|k: int|
                    0 <= k < sorted@.len() && sorted@[k] == (Pair { first, second: s });
                assert(lo <= k);
                if k >= j as int {
                    assert(j < sorted@.len());
                    assert(sorted@[j as int].first > first);
                    if k > j as int {
                        assert(spec_pair_lt(sorted@[j as int], sorted@[k]));
                    }
                    assert(false);
                }
                assert(out@[k - lo] == s);
            }
        }
    }
    out
}

/// Merges two strictly sorted `Pair` slices into one deduplicated strictly
/// sorted `Vec<Pair>`.
fn merge_dedup_pairs(a: &[Pair], b: &[Pair]) -> (out: Vec<Pair>)
    requires
        spec_pairs_sorted(a@),
        spec_pairs_sorted(b@),
    ensures
        spec_pairs_sorted(out@),
        forall|v: Pair|
            #![trigger out@.contains(v)]
            #![trigger a@.contains(v)]
            #![trigger b@.contains(v)]
            out@.contains(v) <==> (a@.contains(v) || b@.contains(v)),
{
    let mut out: Vec<Pair> = Vec::new();
    let mut i: usize = 0;
    let mut j: usize = 0;
    while i < a.len() || j < b.len()
        invariant
            i <= a@.len(),
            j <= b@.len(),
            spec_pairs_sorted(a@),
            spec_pairs_sorted(b@),
            spec_pairs_sorted(out@),
            out@.len() > 0 ==> (i < a@.len() ==> spec_pair_lt(out@.last(), a@[i as int])),
            out@.len() > 0 ==> (j < b@.len() ==> spec_pair_lt(out@.last(), b@[j as int])),
            forall|v: Pair|
                #![trigger out@.contains(v)]
                #![trigger a@.take(i as int).contains(v)]
                #![trigger b@.take(j as int).contains(v)]
                out@.contains(v) <==> (a@.take(i as int).contains(v) || b@.take(j as int).contains(
                    v,
                )),
        decreases (a@.len() - i) + (b@.len() - j),
    {
        if i < a.len() && (j == b.len() || pair_lt_exec(a[i], b[j])) {
            let item = a[i];
            let ghost prev_out = out@;
            out.push(item);
            proof {
                lemma_push_contains(prev_out, item);
                lemma_push_contains(a@.take(i as int), item);
                assert(a@.take(i + 1) =~= a@.take(i as int).push(item));
                if i + 1 < a@.len() {
                    assert(spec_pair_lt(a@[i as int], a@[i + 1]));
                }
                assert forall|p: int, q: int|
                    #![trigger out@[p], out@[q]]
                    0 <= p < q < out@.len() implies spec_pair_lt(out@[p], out@[q]) by {
                    if q == prev_out.len() as int {
                        if p < prev_out.len() - 1 {
                            assert(spec_pair_lt(prev_out[p], prev_out[prev_out.len() - 1]));
                        }
                    }
                }
            }
            i += 1;
        } else if j < b.len() && (i == a.len() || pair_lt_exec(b[j], a[i])) {
            let item = b[j];
            let ghost prev_out = out@;
            out.push(item);
            proof {
                lemma_push_contains(prev_out, item);
                lemma_push_contains(b@.take(j as int), item);
                assert(b@.take(j + 1) =~= b@.take(j as int).push(item));
                if j + 1 < b@.len() {
                    assert(spec_pair_lt(b@[j as int], b@[j + 1]));
                }
                assert forall|p: int, q: int|
                    #![trigger out@[p], out@[q]]
                    0 <= p < q < out@.len() implies spec_pair_lt(out@[p], out@[q]) by {
                    if q == prev_out.len() as int {
                        if p < prev_out.len() - 1 {
                            assert(spec_pair_lt(prev_out[p], prev_out[prev_out.len() - 1]));
                        }
                    }
                }
            }
            j += 1;
        } else {
            let item = a[i];
            let ghost prev_out = out@;
            out.push(item);
            proof {
                assert(a@[i as int] == b@[j as int]);
                lemma_push_contains(prev_out, item);
                lemma_push_contains(a@.take(i as int), item);
                lemma_push_contains(b@.take(j as int), item);
                assert(a@.take(i + 1) =~= a@.take(i as int).push(item));
                assert(b@.take(j + 1) =~= b@.take(j as int).push(item));
                if i + 1 < a@.len() {
                    assert(spec_pair_lt(a@[i as int], a@[i + 1]));
                }
                if j + 1 < b@.len() {
                    assert(spec_pair_lt(b@[j as int], b@[j + 1]));
                }
                assert forall|p: int, q: int|
                    #![trigger out@[p], out@[q]]
                    0 <= p < q < out@.len() implies spec_pair_lt(out@[p], out@[q]) by {
                    if q == prev_out.len() as int {
                        if p < prev_out.len() - 1 {
                            assert(spec_pair_lt(prev_out[p], prev_out[prev_out.len() - 1]));
                        }
                    }
                }
            }
            i += 1;
            j += 1;
        }
    }
    proof {
        assert(a@.take(a@.len() as int) =~= a@);
        assert(b@.take(b@.len() as int) =~= b@);
    }
    out
}

/// Merge-sorts and deduplicates `xs[from..to]`.
fn sort_dedup_pairs_range(xs: &[Pair], from: usize, to: usize) -> (out: Vec<Pair>)
    requires
        from <= to <= xs@.len(),
    ensures
        spec_pairs_sorted(out@),
        forall|v: Pair|
            #![trigger out@.contains(v)]
            #![trigger xs@.subrange(from as int, to as int).contains(v)]
            out@.contains(v) <==> xs@.subrange(from as int, to as int).contains(v),
    decreases to - from,
{
    let len = to - from;
    if len == 0 {
        return Vec::new();
    }
    if len == 1 {
        let out: Vec<Pair> = vec![xs[from]];
        proof {
            assert(out@ =~= xs@.subrange(from as int, to as int));
        }
        return out;
    }
    let mid = from + len / 2;
    let left = sort_dedup_pairs_range(xs, from, mid);
    let right = sort_dedup_pairs_range(xs, mid, to);
    let merged = merge_dedup_pairs(&left, &right);
    proof {
        let s1 = xs@.subrange(from as int, mid as int);
        let s2 = xs@.subrange(mid as int, to as int);
        assert(xs@.subrange(from as int, to as int) =~= s1 + s2);
        lemma_concat_contains(s1, s2);
    }
    merged
}

/// Merge-sorts and deduplicates `xs` into a strictly ascending `Vec<Pair>`.
pub(super) fn sort_dedup_pairs(xs: &[Pair]) -> (out: Vec<Pair>)
    ensures
        spec_pairs_sorted(out@),
        forall|v: Pair|
            #![trigger out@.contains(v)]
            #![trigger xs@.contains(v)]
            out@.contains(v) <==> xs@.contains(v),
{
    let out = sort_dedup_pairs_range(xs, 0, xs.len());
    proof {
        assert(xs@.subrange(0, xs@.len() as int) =~= xs@);
    }
    out
}

/// Exec rank matching `spec_kind_rank`.
fn kind_rank_exec(kind: NodeKind) -> (rank: u8)
    ensures
        rank as int == spec_kind_rank(kind),
{
    match kind {
        NodeKind::Account => 0,
        NodeKind::Space => 1,
        NodeKind::Room => 2,
        NodeKind::Person => 3,
    }
}

/// Exec comparison matching `spec_node_ref_lt`.
pub(super) fn node_ref_lt_exec(a: NodeRef, b: NodeRef) -> (lt: bool)
    ensures
        lt == spec_node_ref_lt(a, b),
{
    let ra = kind_rank_exec(a.kind);
    let rb = kind_rank_exec(b.kind);
    ra < rb || (ra == rb && a.id < b.id)
}

/// Merges two strictly ascending `NodeRef` slices into one deduplicated
/// strictly ascending `Vec<NodeRef>`.
fn merge_dedup_node_refs(a: &[NodeRef], b: &[NodeRef]) -> (out: Vec<NodeRef>)
    requires
        spec_strictly_ascending_node_refs(a@),
        spec_strictly_ascending_node_refs(b@),
    ensures
        spec_strictly_ascending_node_refs(out@),
        forall|v: NodeRef|
            #![trigger out@.contains(v)]
            #![trigger a@.contains(v)]
            #![trigger b@.contains(v)]
            out@.contains(v) <==> (a@.contains(v) || b@.contains(v)),
{
    let mut out: Vec<NodeRef> = Vec::new();
    let mut i: usize = 0;
    let mut j: usize = 0;
    while i < a.len() || j < b.len()
        invariant
            i <= a@.len(),
            j <= b@.len(),
            spec_strictly_ascending_node_refs(a@),
            spec_strictly_ascending_node_refs(b@),
            spec_strictly_ascending_node_refs(out@),
            out@.len() > 0 ==> (i < a@.len() ==> spec_node_ref_lt(out@.last(), a@[i as int])),
            out@.len() > 0 ==> (j < b@.len() ==> spec_node_ref_lt(out@.last(), b@[j as int])),
            forall|v: NodeRef|
                #![trigger out@.contains(v)]
                #![trigger a@.take(i as int).contains(v)]
                #![trigger b@.take(j as int).contains(v)]
                out@.contains(v) <==> (a@.take(i as int).contains(v) || b@.take(j as int).contains(
                    v,
                )),
        decreases (a@.len() - i) + (b@.len() - j),
    {
        if i < a.len() && (j == b.len() || node_ref_lt_exec(a[i], b[j])) {
            let item = a[i];
            let ghost prev_out = out@;
            out.push(item);
            proof {
                lemma_push_contains(prev_out, item);
                lemma_push_contains(a@.take(i as int), item);
                assert(a@.take(i + 1) =~= a@.take(i as int).push(item));
                if i + 1 < a@.len() {
                    assert(spec_node_ref_lt(a@[i as int], a@[i + 1]));
                }
                assert forall|p: int, q: int|
                    #![trigger out@[p], out@[q]]
                    0 <= p < q < out@.len() implies spec_node_ref_lt(out@[p], out@[q]) by {
                    if q == prev_out.len() as int {
                        if p < prev_out.len() - 1 {
                            assert(spec_node_ref_lt(prev_out[p], prev_out[prev_out.len() - 1]));
                            lemma_node_ref_lt_props(
                                prev_out[p],
                                prev_out[prev_out.len() - 1],
                                item,
                            );
                        }
                    }
                }
            }
            i += 1;
        } else if j < b.len() && (i == a.len() || node_ref_lt_exec(b[j], a[i])) {
            let item = b[j];
            let ghost prev_out = out@;
            out.push(item);
            proof {
                lemma_push_contains(prev_out, item);
                lemma_push_contains(b@.take(j as int), item);
                assert(b@.take(j + 1) =~= b@.take(j as int).push(item));
                if j + 1 < b@.len() {
                    assert(spec_node_ref_lt(b@[j as int], b@[j + 1]));
                }
                assert forall|p: int, q: int|
                    #![trigger out@[p], out@[q]]
                    0 <= p < q < out@.len() implies spec_node_ref_lt(out@[p], out@[q]) by {
                    if q == prev_out.len() as int {
                        if p < prev_out.len() - 1 {
                            assert(spec_node_ref_lt(prev_out[p], prev_out[prev_out.len() - 1]));
                            lemma_node_ref_lt_props(
                                prev_out[p],
                                prev_out[prev_out.len() - 1],
                                item,
                            );
                        }
                    }
                }
            }
            j += 1;
        } else {
            let item = a[i];
            let ghost prev_out = out@;
            out.push(item);
            proof {
                lemma_node_ref_lt_props(a@[i as int], b@[j as int], item);
                assert(a@[i as int] == b@[j as int]);
                lemma_push_contains(prev_out, item);
                lemma_push_contains(a@.take(i as int), item);
                lemma_push_contains(b@.take(j as int), item);
                assert(a@.take(i + 1) =~= a@.take(i as int).push(item));
                assert(b@.take(j + 1) =~= b@.take(j as int).push(item));
                if i + 1 < a@.len() {
                    assert(spec_node_ref_lt(a@[i as int], a@[i + 1]));
                }
                if j + 1 < b@.len() {
                    assert(spec_node_ref_lt(b@[j as int], b@[j + 1]));
                }
                assert forall|p: int, q: int|
                    #![trigger out@[p], out@[q]]
                    0 <= p < q < out@.len() implies spec_node_ref_lt(out@[p], out@[q]) by {
                    if q == prev_out.len() as int {
                        if p < prev_out.len() - 1 {
                            assert(spec_node_ref_lt(prev_out[p], prev_out[prev_out.len() - 1]));
                            lemma_node_ref_lt_props(
                                prev_out[p],
                                prev_out[prev_out.len() - 1],
                                item,
                            );
                        }
                    }
                }
            }
            i += 1;
            j += 1;
        }
    }
    proof {
        assert(a@.take(a@.len() as int) =~= a@);
        assert(b@.take(b@.len() as int) =~= b@);
    }
    out
}

/// Merge-sorts and deduplicates `xs[from..to]`.
fn sort_dedup_node_refs_range(xs: &[NodeRef], from: usize, to: usize) -> (out: Vec<NodeRef>)
    requires
        from <= to <= xs@.len(),
    ensures
        spec_strictly_ascending_node_refs(out@),
        forall|v: NodeRef|
            #![trigger out@.contains(v)]
            #![trigger xs@.subrange(from as int, to as int).contains(v)]
            out@.contains(v) <==> xs@.subrange(from as int, to as int).contains(v),
    decreases to - from,
{
    let len = to - from;
    if len == 0 {
        return Vec::new();
    }
    if len == 1 {
        let out: Vec<NodeRef> = vec![xs[from]];
        proof {
            assert(out@ =~= xs@.subrange(from as int, to as int));
        }
        return out;
    }
    let mid = from + len / 2;
    let left = sort_dedup_node_refs_range(xs, from, mid);
    let right = sort_dedup_node_refs_range(xs, mid, to);
    let merged = merge_dedup_node_refs(&left, &right);
    proof {
        let s1 = xs@.subrange(from as int, mid as int);
        let s2 = xs@.subrange(mid as int, to as int);
        assert(xs@.subrange(from as int, to as int) =~= s1 + s2);
        lemma_concat_contains(s1, s2);
    }
    merged
}

/// Merge-sorts and deduplicates `xs` into a strictly ascending `Vec<NodeRef>`.
pub(super) fn sort_dedup_node_refs(xs: &[NodeRef]) -> (out: Vec<NodeRef>)
    ensures
        spec_strictly_ascending_node_refs(out@),
        forall|v: NodeRef|
            #![trigger out@.contains(v)]
            #![trigger xs@.contains(v)]
            out@.contains(v) <==> xs@.contains(v),
{
    let out = sort_dedup_node_refs_range(xs, 0, xs.len());
    proof {
        assert(xs@.subrange(0, xs@.len() as int) =~= xs@);
    }
    out
}

} // verus!
