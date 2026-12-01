// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Sequence helpers the settings resolver shares: an order-keeping filter and
//! comparison of byte strings and of text.
use vstd::prelude::*;

verus! {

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

/// Whether a sequence of numbers is strictly increasing.
pub open spec fn increasing(s: Seq<int>) -> bool {
    forall|a: int, b: int| #![trigger s[a], s[b]] 0 <= a < b < s.len() ==> s[a] < s[b]
}

/// Whether byte string `a` comes at or before `b` in lexicographic order.
/// For UTF-8 text this is the order of the Unicode code points.
pub open spec fn lex_le(a: Seq<u8>, b: Seq<u8>) -> bool
    decreases a.len(),
{
    if a.len() == 0 {
        true
    } else if b.len() == 0 {
        false
    } else if a[0] != b[0] {
        a[0] < b[0]
    } else {
        lex_le(a.drop_first(), b.drop_first())
    }
}

/// Whether two byte strings are equal.
pub(crate) fn bytes_eq(a: &[u8], b: &[u8]) -> (same: bool)
    ensures
        same == (a@ == b@),
{
    if a.len() != b.len() {
        return false;
    }
    let mut at: usize = 0;
    while at < a.len()
        invariant
            a@.len() == b@.len(),
            at <= a@.len(),
            forall|t: int| 0 <= t < at ==> a@[t] == b@[t],
        decreases a@.len() - at,
    {
        if a[at] != b[at] {
            return false;
        }
        at += 1;
    }
    proof {
        assert(a@ =~= b@);
    }
    true
}

/// Whether two strings are equal. It compares their UTF-8 bytes: under
/// `-V check-api-safety` the pinned Verus panics on a call to `String`'s `==`
/// (docs/implementation/verus.md, Kyubi gotchas).
pub(crate) fn str_eq(a: &str, b: &str) -> (same: bool)
    ensures
        same == (a@ == b@),
{
    let same = bytes_eq(a.as_bytes(), b.as_bytes());
    proof {
        // Equal encodings decode to equal strings.
        vstd::utf8::encode_utf8_decode_utf8(a@);
        vstd::utf8::encode_utf8_decode_utf8(b@);
    }
    same
}

/// Whether byte string `a` comes at or before `b` in lexicographic order.
pub(crate) fn bytes_le(a: &[u8], b: &[u8]) -> (le: bool)
    ensures
        le == lex_le(a@, b@),
{
    let mut at: usize = 0;
    proof {
        assert(a@.skip(0) =~= a@);
        assert(b@.skip(0) =~= b@);
    }
    loop
        invariant
            at <= a@.len(),
            at <= b@.len(),
            lex_le(a@, b@) == lex_le(a@.skip(at as int), b@.skip(at as int)),
        decreases a@.len() - at,
    {
        if at >= a.len() {
            return true;
        }
        if at >= b.len() {
            return false;
        }
        proof {
            assert(a@.skip(at as int)[0] == a@[at as int]);
            assert(b@.skip(at as int)[0] == b@[at as int]);
            assert(a@.skip(at as int).drop_first() =~= a@.skip(at as int + 1));
            assert(b@.skip(at as int).drop_first() =~= b@.skip(at as int + 1));
        }
        if a[at] != b[at] {
            return a[at] < b[at];
        }
        at += 1;
    }
}

/// A copy of a byte string.
pub(crate) fn bytes_copy(v: &[u8]) -> (r: Vec<u8>)
    ensures
        r@ == v@,
{
    let mut r: Vec<u8> = Vec::new();
    let mut i: usize = 0;
    while i < v.len()
        invariant
            i <= v@.len(),
            r@ == v@.take(i as int),
        decreases v@.len() - i,
    {
        r.push(v[i]);
        proof {
            assert(v@.take(i as int + 1) =~= v@.take(i as int).push(v@[i as int]));
        }
        i += 1;
    }
    proof {
        assert(v@.take(v@.len() as int) =~= v@);
    }
    r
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

/// `keep` of a sequence with one more element at its end.
pub(crate) proof fn lemma_keep_push<T>(s: Seq<T>, pred: spec_fn(T) -> bool, x: T)
    ensures
        keep(s.push(x), pred) == if pred(x) {
            keep(s, pred).push(x)
        } else {
            keep(s, pred)
        },
{
    assert(s.push(x).drop_last() =~= s);
}

/// What `keep` holds: the elements of `s` that satisfy `pred`.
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

/// `keep` of two sequences joined is the two results joined.
pub(crate) proof fn lemma_keep_concat<T>(a: Seq<T>, b: Seq<T>, pred: spec_fn(T) -> bool)
    ensures
        keep(a + b, pred) == keep(a, pred) + keep(b, pred),
    decreases b.len(),
{
    if b.len() == 0 {
        assert(a + b =~= a);
        assert(keep(a, pred) + keep(b, pred) =~= keep(a, pred));
    } else {
        lemma_keep_concat(a, b.drop_last(), pred);
        assert((a + b).drop_last() =~= a + b.drop_last());
        assert((a + b).last() == b.last());
        if pred(b.last()) {
            assert(keep(a + b, pred) =~= keep(a, pred) + keep(b, pred));
        }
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

/// `lex_le` is reflexive.
pub(crate) proof fn lemma_lex_le_reflexive(a: Seq<u8>)
    ensures
        lex_le(a, a),
    decreases a.len(),
{
    if a.len() > 0 {
        lemma_lex_le_reflexive(a.drop_first());
    }
}

/// `lex_le` is total: of two byte strings one comes at or before the other.
pub(crate) proof fn lemma_lex_le_total(a: Seq<u8>, b: Seq<u8>)
    ensures
        lex_le(a, b) || lex_le(b, a),
    decreases a.len(),
{
    if a.len() > 0 && b.len() > 0 && a[0] == b[0] {
        lemma_lex_le_total(a.drop_first(), b.drop_first());
    }
}

/// `lex_le` is antisymmetric: two byte strings that each come at or before
/// the other are equal.
pub(crate) proof fn lemma_lex_le_antisymmetric(a: Seq<u8>, b: Seq<u8>)
    requires
        lex_le(a, b),
        lex_le(b, a),
    ensures
        a == b,
    decreases a.len(),
{
    if a.len() == 0 || b.len() == 0 {
        assert(a =~= b);
    } else {
        lemma_lex_le_antisymmetric(a.drop_first(), b.drop_first());
        assert(a =~= seq![a[0]] + a.drop_first());
        assert(b =~= seq![b[0]] + b.drop_first());
    }
}

/// `lex_le` is transitive.
pub(crate) proof fn lemma_lex_le_transitive(a: Seq<u8>, b: Seq<u8>, c: Seq<u8>)
    requires
        lex_le(a, b),
        lex_le(b, c),
    ensures
        lex_le(a, c),
    decreases a.len(),
{
    if a.len() > 0 && b.len() > 0 && c.len() > 0 && a[0] == b[0] && b[0] == c[0] {
        lemma_lex_le_transitive(a.drop_first(), b.drop_first(), c.drop_first());
    }
}

/// A copy of `v` with `x` inserted at `at`. `Vec::insert` has a precondition,
/// which the API-safety check refuses in code a public function reaches.
pub(crate) fn insert_at(v: &Vec<usize>, at: usize, x: usize) -> (r: Vec<usize>)
    requires
        at <= v@.len(),
    ensures
        r@ == v@.insert(at as int, x),
{
    let mut r: Vec<usize> = Vec::new();
    let mut k: usize = 0;
    while k < at
        invariant
            k <= at <= v@.len(),
            r@ == v@.take(k as int),
        decreases at - k,
    {
        r.push(v.as_slice()[k]);
        proof {
            assert(v@.take(k as int + 1) =~= v@.take(k as int).push(v@[k as int]));
        }
        k += 1;
    }
    r.push(x);
    while k < v.len()
        invariant
            at <= k <= v@.len(),
            r@ == v@.take(at as int).push(x) + v@.subrange(at as int, k as int),
        decreases v@.len() - k,
    {
        r.push(v.as_slice()[k]);
        proof {
            assert(v@.subrange(at as int, k as int + 1) =~= v@.subrange(at as int, k as int).push(
                v@[k as int],
            ));
            assert(r@ =~= v@.take(at as int).push(x) + v@.subrange(at as int, k as int + 1));
        }
        k += 1;
    }
    proof {
        assert(r@ =~= v@.insert(at as int, x));
    }
    r
}

/// A copy of a list of positions.
pub(crate) fn indices_copy(v: &Vec<usize>) -> (r: Vec<usize>)
    ensures
        r@ == v@,
{
    insert_tail(v, 0)
}

/// The elements of `v` from `from` on.
fn insert_tail(v: &Vec<usize>, from: usize) -> (r: Vec<usize>)
    requires
        from <= v@.len(),
    ensures
        r@ == v@.skip(from as int),
{
    let mut r: Vec<usize> = Vec::new();
    let mut k: usize = from;
    while k < v.len()
        invariant
            from <= k <= v@.len(),
            r@ == v@.subrange(from as int, k as int),
        decreases v@.len() - k,
    {
        r.push(v.as_slice()[k]);
        proof {
            assert(v@.subrange(from as int, k as int + 1) =~= v@.subrange(
                from as int,
                k as int,
            ).push(v@[k as int]));
        }
        k += 1;
    }
    proof {
        assert(v@.subrange(from as int, v@.len() as int) =~= v@.skip(from as int));
    }
    r
}

/// A copy of a list of flags.
pub(crate) fn flags_copy(v: &Vec<bool>) -> (r: Vec<bool>)
    ensures
        r@ == v@,
{
    let mut r: Vec<bool> = Vec::new();
    let mut k: usize = 0;
    while k < v.len()
        invariant
            k <= v@.len(),
            r@ == v@.take(k as int),
        decreases v@.len() - k,
    {
        r.push(v.as_slice()[k]);
        proof {
            assert(v@.take(k as int + 1) =~= v@.take(k as int).push(v@[k as int]));
        }
        k += 1;
    }
    proof {
        assert(v@.take(v@.len() as int) =~= v@);
    }
    r
}

/// Inserting a number where it belongs keeps a sequence increasing.
pub(crate) proof fn lemma_insert_keeps_increasing(s: Seq<int>, p: int, x: int)
    requires
        0 <= p <= s.len(),
        increasing(s),
        forall|q: int| 0 <= q < p ==> #[trigger] s[q] < x,
        p < s.len() ==> x < s[p],
    ensures
        increasing(s.insert(p, x)),
{
    let t = s.insert(p, x);
    lemma_insert_props(s, p, x);
    assert forall|a: int, b: int| #![trigger t[a], t[b]] 0 <= a < b < t.len() implies t[a]
        < t[b] by {
        if b < p {
            assert(t[a] == s[a] && t[b] == s[b]);
        } else if b == p {
            assert(t[a] == s[a]);
        } else if a < p {
            assert(t[a] == s[a] && t[b] == s[b - 1]);
            if b - 1 > p {
                assert(s[p] < s[b - 1]);
            }
        } else if a == p {
            assert(t[b] == s[b - 1]);
            if b - 1 > p {
                assert(s[p] < s[b - 1]);
            }
        } else {
            assert(t[a] == s[a - 1] && t[b] == s[b - 1]);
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
}

} // verus!
