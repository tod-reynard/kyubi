// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! LR-4, no residue: nothing `apply` writes is a match again.
//!
//! The proof gives each byte of the output an origin: the position of the
//! input byte it copies, or none for a byte of a placeholder or a marker. The
//! origins satisfy a few facts about neighbouring bytes (`lay`). A residue
//! would have to lie inside one stretch of copied bytes, where the scan would
//! have taken it, or reach into a placeholder, whose bytes no grammar admits
//! in that place.
#[cfg(verus_only)]
use super::pattern::*;
#[cfg(verus_only)]
use super::render::*;
#[cfg(verus_only)]
use super::scan::*;
#[cfg(verus_only)]
use crate::ids::*;
use vstd::prelude::*;

verus! {

/// A byte a placeholder or a marker is made of: `<`, `>`, `:`, a digit, or a
/// lower-case letter other than `z`.
spec fn is_inert_byte(b: u8) -> bool {
    b == b'<' || b == b'>' || b == b':' || is_digit(b) || (b'a' <= b <= b'y')
}

/// The output byte at `x` copies an input byte.
spec fn gap_at(g: Seq<int>, x: int) -> bool {
    0 <= x < g.len() && g[x] >= 0
}

/// The output byte at `x` is a byte of a placeholder or a marker.
spec fn inert_at(g: Seq<int>, x: int) -> bool {
    0 <= x < g.len() && g[x] < 0
}

/// A byte a server name can start with.
spec fn is_server_start(b: u8) -> bool {
    is_dns_char(b) || b == b'['
}

/// No `:` lies strictly between `x` and `c`.
spec fn no_colon(o: Seq<u8>, x: int, c: int) -> bool {
    forall|j: int| x < j < c ==> #[trigger] o[j] != b':'
}

/// The first `:` after `x`, if one comes, is not followed by a byte a server
/// name can start with.
spec fn guard(o: Seq<u8>, x: int) -> bool {
    forall|c: int|
        #![trigger no_colon(o, x, c)]
        x < c < o.len() - 1 && o[c] == b':' && no_colon(o, x, c) ==> !is_server_start(o[c + 1])
}

/// The first `:` after `x` is followed by another.
spec fn strong_guard(o: Seq<u8>, x: int) -> bool {
    exists|c: int|
        #![trigger no_colon(o, x, c)]
        x < c < o.len() - 1 && o[c] == b':' && o[c + 1] == b':' && no_colon(o, x, c)
}

/// The layout of an output `o` with origins `g`: a copied byte copies a byte
/// outside every span; copied neighbours copy neighbours; a placeholder
/// starts with `<` where a span starts (or after a byte a cut may end with)
/// and ends with `>` where a span ends; and the first `:` after a
/// placeholder's `<` is guarded.
spec fn lay(s: Seq<u8>, spans: Seq<SpanModel>, o: Seq<u8>, g: Seq<int>, strong: bool) -> bool {
    &&& o.len() == g.len()
    &&& forall|x: int| #[trigger]
        gap_at(g, x) ==> g[x] < s.len() && o[x] == s[g[x]] && !covered(spans, g[x])
    &&& forall|x: int| #[trigger] inert_at(g, x) ==> is_inert_byte(o[x])
    &&& forall|x: int, y: int|
        #![trigger gap_at(g, x), gap_at(g, y)]
        gap_at(g, x) && gap_at(g, y) && y == x + 1 ==> g[y] == g[x] + 1
    &&& forall|x: int, y: int|
        #![trigger gap_at(g, x), inert_at(g, y)]
        gap_at(g, x) && inert_at(g, y) && y == x + 1 ==> o[y] == b'<' && (starts_at(spans, g[x] + 1)
            || !is_unsafe_tail(o[x]))
    &&& forall|x: int, y: int|
        #![trigger inert_at(g, x), gap_at(g, y)]
        inert_at(g, x) && gap_at(g, y) && y == x + 1 ==> o[x] == b'>' && ends_at(spans, g[y])
    &&& gap_at(g, 0) ==> g[0] == 0
    &&& forall|x: int| #[trigger]
        inert_at(g, x) && o[x] == b'<' ==> if strong {
            strong_guard(o, x)
        } else {
            guard(o, x)
        }
}

/// The layout of an output under construction, with every input byte before
/// `p` dealt with.
spec fn built(s: Seq<u8>, spans: Seq<SpanModel>, o: Seq<u8>, g: Seq<int>, p: int) -> bool {
    &&& lay(s, spans, o, g, true)
    &&& 0 <= p <= s.len()
    &&& o.len() == 0 ==> p == 0
    &&& gap_at(g, g.len() - 1) ==> g[g.len() - 1] == p - 1
    &&& inert_at(g, g.len() - 1) ==> o[o.len() - 1] == b'>' && ends_at(spans, p)
}

/// The origins of the input bytes from `from` up to `to`, copied.
spec fn gap_origin(from: int, to: int) -> Seq<int> {
    Seq::new((to - from) as nat, |t: int| from + t)
}

/// The origins of `n` bytes of a placeholder or a marker.
spec fn inert_origin(n: nat) -> Seq<int> {
    Seq::new(n, |t: int| -1)
}

/// The origins of the bytes of [`render`].
spec fn origin(s: Seq<u8>, spans: Seq<SpanModel>, tags: Seq<Seq<u8>>, k: int) -> Seq<int>
    decreases k,
{
    if k <= 0 {
        Seq::empty()
    } else {
        origin(s, spans, tags, k - 1) + gap_origin(prev_end(spans, k - 1), spans[k - 1].start)
            + inert_origin(placeholder(spans[k - 1].kind, tags[k - 1]).len())
    }
}

/// The origins of the bytes of [`spec_apply`].
spec fn apply_origin(s: Seq<u8>, spans: Seq<SpanModel>, tags: Seq<Seq<u8>>) -> Seq<int> {
    origin(s, spans, tags, spans.len() as int) + gap_origin(
        prev_end(spans, spans.len() as int),
        s.len() as int,
    )
}

/// The copies among the origins `g` are exactly the positions before `p`
/// outside the spans, in order.
spec fn exact(spans: Seq<SpanModel>, g: Seq<int>, p: int) -> bool {
    &&& forall|x: int| #[trigger] gap_at(g, x) ==> g[x] < p && !covered(spans, g[x])
    &&& forall|x: int, y: int|
        #![trigger gap_at(g, x), gap_at(g, y)]
        gap_at(g, x) && gap_at(g, y) && x < y ==> g[x] < g[y]
    &&& forall|q: int|
        0 <= q < p && !#[trigger] covered(spans, q) ==> exists|x: int| #[trigger]
            gap_at(g, x) && g[x] == q
}

/// What the proof of no residue starts from: the spans are the scan's, the
/// names are admissible, the output is laid out, and a copied last byte
/// copies the input's last byte.
spec fn ctx(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    spans: Seq<SpanModel>,
    o: Seq<u8>,
    g: Seq<int>,
) -> bool {
    &&& spans_ok(s, known, spans)
    &&& all_admissible(known)
    &&& lay(s, spans, o, g, false)
    &&& gap_at(g, g.len() - 1) ==> g[g.len() - 1] == s.len() - 1
}

/// The bytes of the truncation marker: a `<`, then bytes of a placeholder
/// that are neither `<` nor `:`.
proof fn lemma_truncation_marker_bytes()
    ensures
        truncation_marker().len() == 11,
        truncation_marker()[0] == b'<',
        forall|t: int|
            0 <= t < 11 ==> is_inert_byte(#[trigger] truncation_marker()[t])
                && truncation_marker()[t] != b':' && (t > 0 ==> truncation_marker()[t] != b'<'),
{
    let m = truncation_marker();
    assert(m[0] == b'<' && m[1] == b't' && m[2] == b'r' && m[3] == b'u' && m[4] == b'n' && m[5]
        == b'c' && m[6] == b'a' && m[7] == b't' && m[8] == b'e' && m[9] == b'd' && m[10] == b'>');
}

/// The bytes of the mismatch marker: a `<`, then bytes of a placeholder that
/// are neither `<` nor `:`.
proof fn lemma_mismatch_marker_bytes()
    ensures
        mismatch_marker().len() == 10,
        forall|t: int|
            0 <= t < 10 ==> is_inert_byte(#[trigger] mismatch_marker()[t]) && mismatch_marker()[t]
                != b':' && (t > 0 ==> mismatch_marker()[t] != b'<'),
{
    let m = mismatch_marker();
    assert(m[0] == b'<' && m[1] == b'm' && m[2] == b'i' && m[3] == b's' && m[4] == b'm' && m[5]
        == b'a' && m[6] == b't' && m[7] == b'c' && m[8] == b'h' && m[9] == b'>');
}

/// The shape of a placeholder.
proof fn lemma_placeholder_shape(kind: Kind, tag: Seq<u8>)
    requires
        tag_ok(tag),
    ensures
        ({
            let ph = placeholder(kind, tag);
            let w = kind_word(kind).len() as int;
            &&& 3 <= w <= 6
            &&& ph.len() == w + tag.len() + 4
            &&& ph[0] == b'<'
            &&& ph[ph.len() - 1] == b'>'
            &&& ph[w + 1] == b':'
            &&& ph[w + 2] == b':'
            &&& forall|t: int| 0 <= t < ph.len() ==> is_inert_byte(#[trigger] ph[t])
            &&& forall|t: int| 0 < t < ph.len() ==> #[trigger] ph[t] != b'<'
            &&& forall|t: int| 0 < t < w + 1 ==> #[trigger] ph[t] != b':'
        }),
{
    let word = kind_word(kind);
    let w = word.len() as int;
    let ph = placeholder(kind, tag);
    assert(3 <= w <= 6);
    assert forall|t: int| 0 <= t < w implies b'a' <= #[trigger] word[t] <= b'y' by {
        match kind {
            Kind::User => {},
            Kind::Room => {},
            Kind::Alias => {},
            Kind::Event => {},
            Kind::Mxc => {},
            Kind::Secret => {},
            Kind::Server => {},
        }
    }
    assert forall|t: int| 0 <= t < ph.len() implies is_inert_byte(#[trigger] ph[t]) && (t > 0
        ==> ph[t] != b'<') && (0 < t < w + 1 ==> ph[t] != b':') by {
        if t == 0 {
        } else if t < w + 1 {
            assert(ph[t] == word[t - 1]);
        } else if t < w + 3 {
        } else if t < w + 3 + tag.len() {
            assert(ph[t] == tag[t - w - 3]);
        } else {
        }
    }
}

/// A strong guard at `x` holds on in any output that extends `o`.
proof fn lemma_strong_guard_extends(o: Seq<u8>, o2: Seq<u8>, x: int)
    requires
        0 <= x,
        strong_guard(o, x),
        o.len() <= o2.len(),
        forall|t: int| 0 <= t < o.len() ==> #[trigger] o2[t] == o[t],
    ensures
        strong_guard(o2, x),
{
    let c = choose|c: int|
        #![trigger no_colon(o, x, c)]
        x < c < o.len() - 1 && o[c] == b':' && o[c + 1] == b':' && no_colon(o, x, c);
    assert(no_colon(o2, x, c)) by {
        assert forall|j: int| x < j < c implies #[trigger] o2[j] != b':' by {
            assert(o[j] != b':');
        }
    }
}

/// A strong guard is a guard.
proof fn lemma_strong_guard_is_guard(o: Seq<u8>, x: int)
    requires
        strong_guard(o, x),
    ensures
        guard(o, x),
{
    let c0 = choose|c: int|
        #![trigger no_colon(o, x, c)]
        x < c < o.len() - 1 && o[c] == b':' && o[c + 1] == b':' && no_colon(o, x, c);
    assert forall|c: int|
        #![trigger no_colon(o, x, c)]
        x < c < o.len() - 1 && o[c] == b':' && no_colon(o, x, c) implies !is_server_start(
        o[c + 1],
    ) by {
        if c < c0 {
            assert(o[c] != b':');
        } else if c > c0 {
            assert(o[c0] != b':');
        }
    }
}

/// Copying one more input byte keeps the layout.
proof fn lemma_push_gap(s: Seq<u8>, spans: Seq<SpanModel>, o: Seq<u8>, g: Seq<int>, p: int)
    requires
        built(s, spans, o, g, p),
        p < s.len(),
        !covered(spans, p),
    ensures
        built(s, spans, o.push(s[p]), g.push(p), p + 1),
{
    let o2 = o.push(s[p]);
    let g2 = g.push(p);
    let n = o.len() as int;
    assert forall|x: int| #[trigger] gap_at(g2, x) implies g2[x] < s.len() && o2[x] == s[g2[x]]
        && !covered(spans, g2[x]) by {
        if x < n {
            assert(gap_at(g, x));
        }
    }
    assert forall|x: int| #[trigger] inert_at(g2, x) implies is_inert_byte(o2[x]) by {
        assert(inert_at(g, x));
    }
    assert forall|x: int, y: int|
        #![trigger gap_at(g2, x), gap_at(g2, y)]
        gap_at(g2, x) && gap_at(g2, y) && y == x + 1 implies g2[y] == g2[x] + 1 by {
        assert(gap_at(g, x));
        if y < n {
            assert(gap_at(g, y));
        }
    }
    assert forall|x: int, y: int|
        #![trigger gap_at(g2, x), inert_at(g2, y)]
        gap_at(g2, x) && inert_at(g2, y) && y == x + 1 implies o2[y] == b'<' && (starts_at(
        spans,
        g2[x] + 1,
    ) || !is_unsafe_tail(o2[x])) by {
        assert(gap_at(g, x));
        assert(inert_at(g, y));
    }
    assert forall|x: int, y: int|
        #![trigger inert_at(g2, x), gap_at(g2, y)]
        inert_at(g2, x) && gap_at(g2, y) && y == x + 1 implies o2[x] == b'>' && ends_at(
        spans,
        g2[y],
    ) by {
        assert(inert_at(g, x));
        if y < n {
            assert(gap_at(g, y));
        }
    }
    if n > 0 && gap_at(g2, 0) {
        assert(gap_at(g, 0));
    }
    assert forall|x: int| #[trigger] inert_at(g2, x) && o2[x] == b'<' implies strong_guard(
        o2,
        x,
    ) by {
        assert(inert_at(g, x));
        lemma_strong_guard_extends(o, o2, x);
    }
}

/// Copying the input bytes from `p` up to `q`, all outside the spans, keeps
/// the layout.
proof fn lemma_append_gap(
    s: Seq<u8>,
    spans: Seq<SpanModel>,
    o: Seq<u8>,
    g: Seq<int>,
    p: int,
    q: int,
)
    requires
        built(s, spans, o, g, p),
        p <= q <= s.len(),
        forall|t: int| p <= t < q ==> !#[trigger] covered(spans, t),
    ensures
        built(s, spans, o + s.subrange(p, q), g + gap_origin(p, q), q),
    decreases q - p,
{
    if p == q {
        assert(o + s.subrange(p, q) =~= o);
        assert(g + gap_origin(p, q) =~= g);
    } else {
        lemma_push_gap(s, spans, o, g, p);
        lemma_append_gap(s, spans, o.push(s[p]), g.push(p), p + 1, q);
        assert(o.push(s[p]) + s.subrange(p + 1, q) =~= o + s.subrange(p, q));
        assert(g.push(p) + gap_origin(p + 1, q) =~= g + gap_origin(p, q));
    }
}

/// Writing the placeholder of the span that starts at `p` keeps the layout.
proof fn lemma_append_placeholder(
    s: Seq<u8>,
    spans: Seq<SpanModel>,
    o: Seq<u8>,
    g: Seq<int>,
    p: int,
    k: int,
    tag: Seq<u8>,
)
    requires
        built(s, spans, o, g, p),
        0 <= k < spans.len(),
        spans[k].start == p,
        p < spans[k].end <= s.len(),
        tag_ok(tag),
    ensures
        built(
            s,
            spans,
            o + placeholder(spans[k].kind, tag),
            g + inert_origin(placeholder(spans[k].kind, tag).len()),
            spans[k].end,
        ),
{
    let ph = placeholder(spans[k].kind, tag);
    lemma_placeholder_shape(spans[k].kind, tag);
    let o2 = o + ph;
    let g2 = g + inert_origin(ph.len());
    let n = o.len() as int;
    let w = kind_word(spans[k].kind).len() as int;
    assert(starts_at(spans, p) && ends_at(spans, spans[k].end)) by {
        reveal(starts_at);
        reveal(ends_at);
    }
    assert forall|x: int| #[trigger] gap_at(g2, x) implies g2[x] < s.len() && o2[x] == s[g2[x]]
        && !covered(spans, g2[x]) by {
        assert(gap_at(g, x));
    }
    assert forall|x: int| #[trigger] inert_at(g2, x) implies is_inert_byte(o2[x]) by {
        if x < n {
            assert(inert_at(g, x));
        } else {
            assert(o2[x] == ph[x - n]);
        }
    }
    assert forall|x: int, y: int|
        #![trigger gap_at(g2, x), gap_at(g2, y)]
        gap_at(g2, x) && gap_at(g2, y) && y == x + 1 implies g2[y] == g2[x] + 1 by {
        assert(gap_at(g, x));
        assert(gap_at(g, y));
    }
    assert forall|x: int, y: int|
        #![trigger gap_at(g2, x), inert_at(g2, y)]
        gap_at(g2, x) && inert_at(g2, y) && y == x + 1 implies o2[y] == b'<' && (starts_at(
        spans,
        g2[x] + 1,
    ) || !is_unsafe_tail(o2[x])) by {
        assert(gap_at(g, x));
        if y < n {
            assert(inert_at(g, y));
        } else {
            assert(o2[y] == ph[0]);
        }
    }
    assert forall|x: int, y: int|
        #![trigger inert_at(g2, x), gap_at(g2, y)]
        inert_at(g2, x) && gap_at(g2, y) && y == x + 1 implies o2[x] == b'>' && ends_at(
        spans,
        g2[y],
    ) by {
        assert(gap_at(g, y));
        assert(inert_at(g, x));
    }
    if gap_at(g2, 0) {
        assert(gap_at(g, 0));
    }
    assert forall|x: int| #[trigger] inert_at(g2, x) && o2[x] == b'<' implies strong_guard(
        o2,
        x,
    ) by {
        if x < n {
            assert(inert_at(g, x));
            lemma_strong_guard_extends(o, o2, x);
        } else {
            assert(o2[x] == ph[x - n]);
            assert(x == n);
            let c = n + w + 1;
            assert(o2[c] == ph[w + 1]);
            assert(o2[c + 1] == ph[w + 2]);
            assert(no_colon(o2, n, c)) by {
                assert forall|j: int| n < j < c implies #[trigger] o2[j] != b':' by {
                    assert(o2[j] == ph[j - n]);
                }
            }
        }
    }
    assert(o2[o2.len() - 1] == ph[ph.len() - 1]);
    assert(inert_at(g2, g2.len() - 1));
}

/// A position between two neighbouring spans, before the first or after the
/// last, is outside every span.
proof fn lemma_between_uncovered(s: Seq<u8>, spans: Seq<SpanModel>, k: int, t: int)
    requires
        spans_in_order(s, spans),
        0 <= k <= spans.len(),
        prev_end(spans, k) <= t,
        k < spans.len() ==> t < spans[k].start,
    ensures
        !covered(spans, t),
{
    reveal(covered);
    assert forall|j: int| #![trigger spans[j]] 0 <= j < spans.len() implies !(spans[j].start <= t
        < spans[j].end) by {
        if j < k {
            if j < k - 1 {
                assert(spans[j].end <= spans[k - 1].start);
            }
            assert(spans[k - 1].start < spans[k - 1].end);
        } else if j > k {
            assert(spans[k].end <= spans[j].start);
            assert(spans[k].start < spans[k].end);
        }
    }
}

/// The substituted text up to the `k`-th span is laid out.
proof fn lemma_layout(s: Seq<u8>, spans: Seq<SpanModel>, tags: Seq<Seq<u8>>, k: int)
    requires
        spans_in_order(s, spans),
        tags.len() == spans.len(),
        forall|j: int| 0 <= j < tags.len() ==> tag_ok(#[trigger] tags[j]),
        0 <= k <= spans.len(),
    ensures
        built(s, spans, render(s, spans, tags, k), origin(s, spans, tags, k), prev_end(spans, k)),
    decreases k,
{
    if k > 0 {
        lemma_layout(s, spans, tags, k - 1);
        let o = render(s, spans, tags, k - 1);
        let g = origin(s, spans, tags, k - 1);
        let p = prev_end(spans, k - 1);
        let a = spans[k - 1].start;
        if k > 1 {
            assert(spans[k - 2].end <= spans[k - 1].start);
        }
        assert forall|t: int| p <= t < a implies !#[trigger] covered(spans, t) by {
            lemma_between_uncovered(s, spans, k - 1, t);
        }
        lemma_append_gap(s, spans, o, g, p, a);
        lemma_append_placeholder(
            s,
            spans,
            o + s.subrange(p, a),
            g + gap_origin(p, a),
            a,
            k - 1,
            tags[k - 1],
        );
    }
}

/// The whole substituted text is laid out, and if its last byte is a copy, it
/// copies the input's last byte.
proof fn lemma_apply_layout(s: Seq<u8>, spans: Seq<SpanModel>, tags: Seq<Seq<u8>>)
    requires
        spans_in_order(s, spans),
        tags.len() == spans.len(),
        forall|j: int| 0 <= j < tags.len() ==> tag_ok(#[trigger] tags[j]),
    ensures
        built(s, spans, spec_apply(s, spans, tags), apply_origin(s, spans, tags), s.len() as int),
{
    let n = spans.len() as int;
    lemma_layout(s, spans, tags, n);
    let p = prev_end(spans, n);
    assert forall|t: int| p <= t < s.len() implies !#[trigger] covered(spans, t) by {
        lemma_between_uncovered(s, spans, n, t);
    }
    lemma_append_gap(
        s,
        spans,
        render(s, spans, tags, n),
        origin(s, spans, tags, n),
        p,
        s.len() as int,
    );
}

/// A layout with strong guards is a layout.
proof fn lemma_strong_layout_is_layout(s: Seq<u8>, spans: Seq<SpanModel>, o: Seq<u8>, g: Seq<int>)
    requires
        lay(s, spans, o, g, true),
    ensures
        lay(s, spans, o, g, false),
{
    assert forall|x: int| #[trigger] inert_at(g, x) && o[x] == b'<' implies guard(o, x) by {
        lemma_strong_guard_is_guard(o, x);
    }
}

/// Cutting a laid-out text after a byte a cut may end with, and adding the
/// marker, gives a laid-out text.
proof fn lemma_cut_layout(s: Seq<u8>, spans: Seq<SpanModel>, o: Seq<u8>, g: Seq<int>, k: int)
    requires
        lay(s, spans, o, g, true),
        0 <= k <= o.len(),
        k == 0 || !is_unsafe_tail(o[k - 1]),
    ensures
        lay(
            s,
            spans,
            o.subrange(0, k) + truncation_marker(),
            g.subrange(0, k) + inert_origin(11),
            false,
        ),
        inert_at(g.subrange(0, k) + inert_origin(11), k + 10),
{
    let m = truncation_marker();
    let o2 = o.subrange(0, k) + m;
    let g2 = g.subrange(0, k) + inert_origin(11);
    lemma_truncation_marker_bytes();
    assert forall|x: int| #[trigger] gap_at(g2, x) implies g2[x] < s.len() && o2[x] == s[g2[x]]
        && !covered(spans, g2[x]) by {
        assert(gap_at(g, x));
    }
    assert forall|x: int| #[trigger] inert_at(g2, x) implies is_inert_byte(o2[x]) by {
        if x < k {
            assert(inert_at(g, x));
        } else {
            assert(o2[x] == m[x - k]);
        }
    }
    assert forall|x: int, y: int|
        #![trigger gap_at(g2, x), gap_at(g2, y)]
        gap_at(g2, x) && gap_at(g2, y) && y == x + 1 implies g2[y] == g2[x] + 1 by {
        assert(gap_at(g, x));
        assert(gap_at(g, y));
    }
    assert forall|x: int, y: int|
        #![trigger gap_at(g2, x), inert_at(g2, y)]
        gap_at(g2, x) && inert_at(g2, y) && y == x + 1 implies o2[y] == b'<' && (starts_at(
        spans,
        g2[x] + 1,
    ) || !is_unsafe_tail(o2[x])) by {
        assert(gap_at(g, x));
        if y < k {
            assert(inert_at(g, y));
        } else {
            assert(o2[y] == m[0]);
        }
    }
    assert forall|x: int, y: int|
        #![trigger inert_at(g2, x), gap_at(g2, y)]
        inert_at(g2, x) && gap_at(g2, y) && y == x + 1 implies o2[x] == b'>' && ends_at(
        spans,
        g2[y],
    ) by {
        assert(gap_at(g, y));
        assert(inert_at(g, x));
    }
    if gap_at(g2, 0) {
        assert(gap_at(g, 0));
    }
    assert forall|x: int| #[trigger] inert_at(g2, x) && o2[x] == b'<' implies guard(o2, x) by {
        assert forall|c: int|
            #![trigger no_colon(o2, x, c)]
            x < c < o2.len() - 1 && o2[c] == b':' && no_colon(o2, x, c) implies !is_server_start(
            o2[c + 1],
        ) by {
            if c >= k {
                assert(o2[c] == m[c - k]);
            } else {
                assert(x < k);
                assert(inert_at(g, x));
                let c0 = choose|c0: int|
                    #![trigger no_colon(o, x, c0)]
                    x < c0 < o.len() - 1 && o[c0] == b':' && o[c0 + 1] == b':' && no_colon(
                        o,
                        x,
                        c0,
                    );
                if c < c0 {
                    assert(o[c] != b':');
                } else if c > c0 {
                    assert(o2[c0] != b':');
                }
                if c + 1 >= k {
                    assert(o2[c + 1] == m[0]);
                }
            }
        }
    }
}

/// From a copied byte at `w`, every byte up to `y` is a copy of the next
/// input byte, as long as no placeholder starts on the way.
proof fn lemma_copies_forward(
    s: Seq<u8>,
    spans: Seq<SpanModel>,
    o: Seq<u8>,
    g: Seq<int>,
    w: int,
    y: int,
)
    requires
        lay(s, spans, o, g, false),
        gap_at(g, w),
        w <= y < o.len(),
        forall|t: int| w < t <= y ==> !(#[trigger] inert_at(g, t) && o[t] == b'<'),
    ensures
        gap_at(g, y),
        g[y] == g[w] + (y - w),
    decreases y - w,
{
    if y > w {
        lemma_copies_forward(s, spans, o, g, w, y - 1);
        assert(gap_at(g, y - 1));
        if inert_at(g, y) {
            assert(o[y] == b'<');
        }
        assert(gap_at(g, y));
    }
}

/// From a copied byte at `w`, every byte back to `y` is a copy of the input
/// byte before, as long as no placeholder ends on the way.
proof fn lemma_copies_backward(
    s: Seq<u8>,
    spans: Seq<SpanModel>,
    o: Seq<u8>,
    g: Seq<int>,
    w: int,
    y: int,
)
    requires
        lay(s, spans, o, g, false),
        gap_at(g, w),
        0 <= y <= w,
        forall|t: int| y <= t < w ==> !(#[trigger] inert_at(g, t) && o[t] == b'>'),
    ensures
        gap_at(g, y),
        g[y] == g[w] - (w - y),
    decreases w - y,
{
    if y < w {
        lemma_copies_backward(s, spans, o, g, w, y + 1);
        assert(gap_at(g, y + 1));
        if inert_at(g, y) {
            assert(o[y] == b'>');
        }
        assert(gap_at(g, y));
    }
}

/// A stretch of the output from `a` up to `b` that copies bytes throughout
/// is a stretch of the input.
proof fn lemma_copied_stretch(
    s: Seq<u8>,
    spans: Seq<SpanModel>,
    o: Seq<u8>,
    g: Seq<int>,
    a: int,
    b: int,
)
    requires
        lay(s, spans, o, g, false),
        0 <= a < b <= o.len(),
        forall|t: int| a <= t < b ==> #[trigger] gap_at(g, t) && g[t] == g[a] + (t - a),
    ensures
        0 <= g[a],
        g[a] + (b - a) <= s.len(),
        o.subrange(a, b) == s.subrange(g[a], g[a] + (b - a)),
        !covered(spans, g[a]),
{
    assert(gap_at(g, a));
    assert(gap_at(g, b - 1));
    assert forall|t: int| 0 <= t < b - a implies o.subrange(a, b)[t] == s.subrange(
        g[a],
        g[a] + (b - a),
    )[t] by {
        assert(gap_at(g, a + t));
    }
    assert(o.subrange(a, b) =~= s.subrange(g[a], g[a] + (b - a)));
}

/// A stretch of the output without `<` and `>` that holds a byte no
/// placeholder holds is a stretch of the input.
proof fn lemma_plain_stretch(
    s: Seq<u8>,
    spans: Seq<SpanModel>,
    o: Seq<u8>,
    g: Seq<int>,
    a: int,
    b: int,
    w: int,
)
    requires
        lay(s, spans, o, g, false),
        0 <= a <= w < b <= o.len(),
        !is_inert_byte(o[w]),
        forall|t: int| a <= t < b ==> #[trigger] o[t] != b'<' && o[t] != b'>',
    ensures
        forall|t: int| a <= t < b ==> #[trigger] gap_at(g, t) && g[t] == g[a] + (t - a),
        0 <= g[a],
        g[a] + (b - a) <= s.len(),
        o.subrange(a, b) == s.subrange(g[a], g[a] + (b - a)),
        !covered(spans, g[a]),
{
    if inert_at(g, w) {
        assert(is_inert_byte(o[w]));
    }
    assert(gap_at(g, w));
    lemma_copies_backward(s, spans, o, g, w, a);
    assert forall|t: int| a <= t < b implies #[trigger] gap_at(g, t) && g[t] == g[a] + (t - a) by {
        if t >= w {
            lemma_copies_forward(s, spans, o, g, w, t);
        } else {
            lemma_copies_backward(s, spans, o, g, w, t);
        }
    }
    lemma_copied_stretch(s, spans, o, g, a, b);
}

/// A match starts with a byte that is neither a space nor a control byte,
/// and a match of another kind or a known name starts where it starts.
proof fn lemma_match_start(s: Seq<u8>, known: Seq<Seq<u8>>, i: int, e: int, kind: Kind, fresh: bool)
    requires
        match_at(s, known, i, e, kind, fresh),
        all_admissible(known),
    ensures
        0 <= i < s.len(),
        s[i] != 0,
        !is_span_end(s[i]),
        starts_free(s, i) || starts_name(s, known, i),
{
    let x = s.subrange(i, e);
    assert(x[0] == s[i]);
    match kind {
        Kind::User => {
            assert(free_at(s, i, e, kind));
        },
        Kind::Room => {
            assert(free_at(s, i, e, kind));
        },
        Kind::Alias => {
            assert(free_at(s, i, e, kind));
        },
        Kind::Event => {
            assert(free_at(s, i, e, kind));
        },
        Kind::Mxc => {
            assert(free_at(s, i, e, kind));
            let q = choose|q: int| mxc_split(x, q);
            assert(x[0] == b'm');
        },
        Kind::Secret => {
            assert(free_at(s, i, e, kind));
        },
        Kind::Server => {
            let n = choose|n: int|
                0 <= n < known.len() && same_folded(s.subrange(i, e), #[trigger] known[n]);
            assert(admissible(known[n]));
            assert(ascii_lower(x[0]) == known[n][0]);
            assert(name_at(s, known, i, e));
        },
    }
}

/// The `k`-th span starts within the input with a byte that is neither a
/// space nor a control byte, and a match of another kind or a known name
/// starts where it starts.
proof fn lemma_span_start(s: Seq<u8>, known: Seq<Seq<u8>>, spans: Seq<SpanModel>, k: int)
    requires
        spans_ok(s, known, spans),
        all_admissible(known),
        0 <= k < spans.len(),
    ensures
        0 <= spans[k].start < s.len(),
        s[spans[k].start] != 0,
        !is_span_end(s[spans[k].start]),
        starts_free(s, spans[k].start) || starts_name(s, known, spans[k].start),
{
    let span = spans[k];
    let fresh = fresh_at(spans, 0, false, span.start);
    assert(grown(s, known, span, fresh));
    lemma_next_match_some(s, known, span.start, fresh);
    let m = next_match(s, known, span.start, fresh)->0;
    lemma_match_start(s, known, span.start, m.end, m.kind, fresh);
}

/// No match starts at an input position outside every span.
proof fn lemma_no_match_outside(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    spans: Seq<SpanModel>,
    p: int,
    e: int,
    kind: Kind,
)
    requires
        spans_ok(s, known, spans),
        0 <= p < s.len(),
        !covered(spans, p),
    ensures
        !match_at(s, known, p, e, kind, fresh_at(spans, 0, false, p)),
        !(kind is Server) ==> !free_at(s, p, e, kind),
{
    assert(!match_at(s, known, p, e, kind, fresh_at(spans, 0, false, p)));
}

/// LR-9. No span of an opaque ID is in the output: `$` or `!` and a byte that
/// is neither a space nor a control byte.
proof fn lemma_no_opaque(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    spans: Seq<SpanModel>,
    o: Seq<u8>,
    g: Seq<int>,
    a: int,
    b: int,
    sigil: u8,
)
    requires
        ctx(s, known, spans, o, g),
        0 <= a < b <= o.len(),
        opaque_span_ok(o.subrange(a, b), sigil),
        sigil == b'$' || sigil == b'!',
    ensures
        false,
{
    let w = o.subrange(a, b);
    assert(w[0] == o[a]);
    assert(w[1] == o[a + 1]);
    if inert_at(g, a) {
        assert(is_inert_byte(o[a]));
    }
    assert(gap_at(g, a));
    let p = g[a];
    if gap_at(g, a + 1) {
        assert(g[a + 1] == p + 1);
    } else {
        assert(inert_at(g, a + 1));
        assert(starts_at(spans, p + 1));
        reveal(starts_at);
        let k = choose|k: int| #![trigger spans[k]] 0 <= k < spans.len() && spans[k].start == p + 1;
        lemma_span_start(s, known, spans, k);
    }
    assert(p + 1 < s.len() && !is_span_end(s[p + 1]));
    let x = s.subrange(p, p + 2);
    assert(x[0] == s[p]);
    assert(x[1] == s[p + 1]);
    assert(opaque_span_ok(x, sigil));
    let kind = if sigil == b'$' {
        Kind::Event
    } else {
        Kind::Room
    };
    assert(free_at(s, p, p + 2, kind));
    lemma_no_match_outside(s, known, spans, p, p + 2, kind);
}

/// No user ID and no room alias is in the output: `@` or `#`, a localpart,
/// `:` and a server name.
proof fn lemma_no_delimited(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    spans: Seq<SpanModel>,
    o: Seq<u8>,
    g: Seq<int>,
    a: int,
    b: int,
    sigil: u8,
)
    requires
        ctx(s, known, spans, o, g),
        0 <= a < b <= o.len(),
        delimited_ok(o.subrange(a, b), sigil),
        sigil == b'@' || sigil == b'#' || sigil == b'!',
    ensures
        false,
{
    let w = o.subrange(a, b);
    let c0 = choose|c: int| #[trigger]
        localpart_ends(w, c) && server_name_ok(w.subrange(c + 1, w.len() as int));
    let name = w.subrange(c0 + 1, w.len() as int);
    lemma_server_name_bytes(name);
    let c = a + c0;
    assert(w[0] == o[a]);
    assert(w[c0] == o[c]);
    assert(name[0] == o[c + 1]);
    if inert_at(g, a) {
        assert(is_inert_byte(o[a]));
    }
    assert(gap_at(g, a));
    // No placeholder starts inside the identifier.
    assert forall|t: int| a < t < b implies !(#[trigger] inert_at(g, t) && o[t] == b'<') by {
        if inert_at(g, t) && o[t] == b'<' {
            if t < c {
                assert(no_colon(o, t, c)) by {
                    assert forall|j: int| t < j < c implies #[trigger] o[j] != b':' by {
                        assert(w[j - a] == o[j]);
                    }
                }
                assert(guard(o, t));
            } else if t > c {
                assert(name[t - c - 1] == o[t]);
            }
        }
    }
    assert forall|t: int| a <= t < b implies #[trigger] gap_at(g, t) && g[t] == g[a] + (t - a) by {
        lemma_copies_forward(s, spans, o, g, a, t);
    }
    lemma_copied_stretch(s, spans, o, g, a, b);
    let p = g[a];
    let kind = if sigil == b'@' {
        Kind::User
    } else if sigil == b'#' {
        Kind::Alias
    } else {
        Kind::Room
    };
    assert(free_at(s, p, p + (b - a), kind));
    lemma_no_match_outside(s, known, spans, p, p + (b - a), kind);
}

/// No text of a kind whose every byte is neither `<` nor `>`, and which holds
/// a byte no placeholder holds, is in the output.
proof fn lemma_no_plain(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    spans: Seq<SpanModel>,
    o: Seq<u8>,
    g: Seq<int>,
    a: int,
    b: int,
    w: int,
    kind: Kind,
)
    requires
        ctx(s, known, spans, o, g),
        0 <= a <= w < b <= o.len(),
        !is_inert_byte(o[w]),
        forall|t: int| a <= t < b ==> #[trigger] o[t] != b'<' && o[t] != b'>',
        free_ok(kind, o.subrange(a, b)),
        !(kind is Server),
    ensures
        false,
{
    lemma_plain_stretch(s, spans, o, g, a, b, w);
    let p = g[a];
    assert(free_at(s, p, p + (b - a), kind));
    lemma_no_match_outside(s, known, spans, p, p + (b - a), kind);
}

/// No `mxc` URI is in the output.
proof fn lemma_no_mxc(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    spans: Seq<SpanModel>,
    o: Seq<u8>,
    g: Seq<int>,
    a: int,
    b: int,
)
    requires
        ctx(s, known, spans, o, g),
        0 <= a < b <= o.len(),
        mxc_uri_ok(o.subrange(a, b)),
    ensures
        false,
{
    let w = o.subrange(a, b);
    let q = choose|q: int| mxc_split(w, q);
    let name = w.subrange(6, q);
    lemma_server_name_bytes(name);
    assert(w[4] == o[a + 4]);
    assert forall|t: int| a <= t < b implies #[trigger] o[t] != b'<' && o[t] != b'>' by {
        let u = t - a;
        assert(w[u] == o[t]);
        if 6 <= u < q {
            assert(name[u - 6] == w[u]);
        } else if u > q {
            assert(is_media_char(w[u]));
        }
    }
    lemma_no_plain(s, known, spans, o, g, a, b, a + 4, Kind::Mxc);
}

/// No text a secret pattern matches is in the output.
proof fn lemma_no_secret(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    spans: Seq<SpanModel>,
    o: Seq<u8>,
    g: Seq<int>,
    a: int,
    b: int,
)
    requires
        ctx(s, known, spans, o, g),
        0 <= a < b <= o.len(),
        secret_ok(o.subrange(a, b)),
    ensures
        false,
{
    let w = o.subrange(a, b);
    if token_ok(w) {
        assert(w[6] == o[a + 6]);
        assert forall|t: int| a <= t < b implies #[trigger] o[t] != b'<' && o[t] != b'>' by {
            let u = t - a;
            assert(w[u] == o[t]);
            if u >= 13 {
                assert(is_token_byte(w[u]));
            }
        }
        lemma_no_plain(s, known, spans, o, g, a, b, a + 6, Kind::Secret);
    } else {
        let v = choose|v: int| auth_value_at(w, v);
        let c = choose|c: int| #[trigger] auth_colon_at(w, c, v);
        assert(w[7] == o[a + 7]);
        assert forall|t: int| a <= t < b implies #[trigger] o[t] != b'<' && o[t] != b'>' by {
            let u = t - a;
            assert(w[u] == o[t]);
            if 13 <= u < c {
                assert(is_name_close(w[u]));
            } else if c < u < v {
                assert(is_ows(w[u]));
            } else if u >= v {
                assert(is_auth_byte(w[u]));
            }
        }
        lemma_no_plain(s, known, spans, o, g, a, b, a + 7, Kind::Secret);
    }
}

/// No kept server name stands between two hostname boundaries in the output.
proof fn lemma_no_known_name(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    spans: Seq<SpanModel>,
    o: Seq<u8>,
    g: Seq<int>,
    a: int,
    b: int,
)
    requires
        ctx(s, known, spans, o, g),
        0 <= a < b <= o.len(),
        known_name_at(o, known, a, b),
    ensures
        false,
{
    let w = o.subrange(a, b);
    let n = choose|n: int| 0 <= n < known.len() && same_folded(w, #[trigger] known[n]);
    let name = known[n];
    assert(admissible(name));
    let len = name.len() as int;
    // A byte no placeholder holds: the name's `[` or one of its dots.
    let d = if ipv6_literal_ok(name) {
        0
    } else {
        choose|k: int| 0 <= k < name.len() && #[trigger] name[k] == b'.'
    };
    assert(ascii_lower(w[d]) == name[d]);
    assert(w[d] == o[a + d]);
    assert(!is_inert_byte(o[a + d]));
    assert forall|t: int| a <= t < b implies #[trigger] o[t] != b'<' && o[t] != b'>' by {
        let u = t - a;
        assert(w[u] == o[t]);
        assert(ascii_lower(w[u]) == name[u]);
        if ipv6_literal_ok(name) {
            if 0 < u < len - 1 {
                assert(is_ipv6_char(name[u]));
            }
        } else {
            assert(is_dns_char(name[u]));
        }
    }
    lemma_plain_stretch(s, spans, o, g, a, b, a + d);
    let p = g[a];
    let q = p + (b - a);
    assert(s.subrange(p, q) == w);
    assert(name_at(s, known, p, q));
    assert(gap_at(g, a));
    assert(gap_at(g, b - 1));
    assert(g[b - 1] == q - 1);
    let fresh = fresh_at(spans, 0, false, p);
    assert(left_ok(s, p, fresh)) by {
        if a > 0 {
            if gap_at(g, a - 1) {
                assert(g[a] == g[a - 1] + 1);
                assert(o[a - 1] == s[p - 1]);
            } else {
                assert(inert_at(g, a - 1));
                assert(ends_at(spans, p));
            }
        }
    }
    assert(right_ok(s, known, q)) by {
        if b < o.len() {
            if gap_at(g, b) {
                assert(g[b] == q);
                assert(o[b] == s[q]);
            } else {
                assert(inert_at(g, b));
                // The name ends with a hostname byte or `]`, so a span starts here.
                assert(ascii_lower(w[len - 1]) == name[len - 1]);
                assert(w[len - 1] == o[b - 1]);
                if !ipv6_literal_ok(name) {
                    assert(is_dns_char(name[len - 1]));
                }
                assert(is_unsafe_tail(o[b - 1]));
                assert(starts_at(spans, q));
                reveal(starts_at);
                let k = choose|k: int|
                    #![trigger spans[k]]
                    0 <= k < spans.len() && spans[k].start == q;
                lemma_span_start(s, known, spans, k);
            }
        }
    }
    assert(server_at(s, known, p, q, fresh));
    lemma_no_match_outside(s, known, spans, p, q, Kind::Server);
}

/// A laid-out output has no residue.
proof fn lemma_laid_out_no_residue(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    spans: Seq<SpanModel>,
    o: Seq<u8>,
    g: Seq<int>,
)
    requires
        ctx(s, known, spans, o, g),
    ensures
        residue_free(o, known),
{
    assert forall|a: int, b: int| 0 <= a < b <= o.len() implies !#[trigger] is_residue(
        o,
        known,
        a,
        b,
    ) by {
        let w = o.subrange(a, b);
        if user_id_acceptable(w) {
            lemma_no_delimited(s, known, spans, o, g, a, b, b'@');
        }
        if room_alias_ok(w) {
            lemma_no_delimited(s, known, spans, o, g, a, b, b'#');
        }
        if room_id_has_domain(w) {
            lemma_no_delimited(s, known, spans, o, g, a, b, b'!');
        }
        if opaque_span_ok(w, b'!') {
            lemma_no_opaque(s, known, spans, o, g, a, b, b'!');
        }
        if opaque_span_ok(w, b'$') {
            lemma_no_opaque(s, known, spans, o, g, a, b, b'$');
        }
        if mxc_uri_ok(w) {
            lemma_no_mxc(s, known, spans, o, g, a, b);
        }
        if secret_ok(w) {
            lemma_no_secret(s, known, spans, o, g, a, b);
        }
        if known_name_at(o, known, a, b) {
            lemma_no_known_name(s, known, spans, o, g, a, b);
        }
    }
}

/// Copying the input bytes from `p` up to `q`, all outside the spans, keeps
/// the copies exact.
proof fn lemma_exact_gap(spans: Seq<SpanModel>, g: Seq<int>, p: int, q: int)
    requires
        exact(spans, g, p),
        0 <= p <= q,
        forall|t: int| p <= t < q ==> !#[trigger] covered(spans, t),
    ensures
        exact(spans, g + gap_origin(p, q), q),
{
    let g2 = g + gap_origin(p, q);
    let n = g.len() as int;
    assert forall|x: int| #[trigger] gap_at(g2, x) implies g2[x] < q && !covered(spans, g2[x]) by {
        if x < n {
            assert(gap_at(g, x));
        }
    }
    assert forall|x: int, y: int|
        #![trigger gap_at(g2, x), gap_at(g2, y)]
        gap_at(g2, x) && gap_at(g2, y) && x < y implies g2[x] < g2[y] by {
        if x < n {
            assert(gap_at(g, x));
        }
        if y < n {
            assert(gap_at(g, y));
        }
    }
    assert forall|t: int| 0 <= t < q && !#[trigger] covered(spans, t) implies exists|x: int|
     #[trigger]
        gap_at(g2, x) && g2[x] == t by {
        if t < p {
            let x = choose|x: int| #[trigger] gap_at(g, x) && g[x] == t;
            assert(gap_at(g2, x) && g2[x] == t);
        } else {
            assert(gap_at(g2, n + (t - p)) && g2[n + (t - p)] == t);
        }
    }
}

/// Writing a placeholder for the span from `p` up to `e` keeps the copies
/// exact.
proof fn lemma_exact_placeholder(spans: Seq<SpanModel>, g: Seq<int>, p: int, k: int, m: nat)
    requires
        exact(spans, g, p),
        0 <= k < spans.len(),
        spans[k].start == p,
        p < spans[k].end,
    ensures
        exact(spans, g + inert_origin(m), spans[k].end),
{
    let g2 = g + inert_origin(m);
    let n = g.len() as int;
    assert forall|x: int| #[trigger] gap_at(g2, x) implies g2[x] < spans[k].end && !covered(
        spans,
        g2[x],
    ) by {
        assert(gap_at(g, x));
    }
    assert forall|x: int, y: int|
        #![trigger gap_at(g2, x), gap_at(g2, y)]
        gap_at(g2, x) && gap_at(g2, y) && x < y implies g2[x] < g2[y] by {
        assert(gap_at(g, x));
        assert(gap_at(g, y));
    }
    assert forall|t: int| 0 <= t < spans[k].end && !#[trigger] covered(spans, t) implies exists|
        x: int,
    | #[trigger]
        gap_at(g2, x) && g2[x] == t by {
        if t < p {
            let x = choose|x: int| #[trigger] gap_at(g, x) && g[x] == t;
            assert(gap_at(g2, x) && g2[x] == t);
        } else {
            reveal(covered);
            assert(spans[k].start <= t < spans[k].end);
        }
    }
}

/// The copies among the origins of the substituted text up to the `k`-th
/// span are exact.
proof fn lemma_exact_origin(s: Seq<u8>, spans: Seq<SpanModel>, tags: Seq<Seq<u8>>, k: int)
    requires
        spans_in_order(s, spans),
        0 <= k <= spans.len(),
    ensures
        exact(spans, origin(s, spans, tags, k), prev_end(spans, k)),
    decreases k,
{
    if k > 0 {
        lemma_exact_origin(s, spans, tags, k - 1);
        let g = origin(s, spans, tags, k - 1);
        let p = prev_end(spans, k - 1);
        let a = spans[k - 1].start;
        if k > 1 {
            assert(spans[k - 2].end <= spans[k - 1].start);
        }
        assert forall|t: int| p <= t < a implies !#[trigger] covered(spans, t) by {
            lemma_between_uncovered(s, spans, k - 1, t);
        }
        lemma_exact_gap(spans, g, p, a);
        lemma_exact_placeholder(
            spans,
            g + gap_origin(p, a),
            a,
            k - 1,
            placeholder(spans[k - 1].kind, tags[k - 1]).len(),
        );
    }
}

/// The copies among the origins of the whole substituted text are exact.
proof fn lemma_exact_apply_origin(s: Seq<u8>, spans: Seq<SpanModel>, tags: Seq<Seq<u8>>)
    requires
        spans_in_order(s, spans),
    ensures
        exact(spans, apply_origin(s, spans, tags), s.len() as int),
{
    let n = spans.len() as int;
    lemma_exact_origin(s, spans, tags, n);
    let p = prev_end(spans, n);
    if n > 0 {
        assert(spans[n - 1].end <= s.len());
    }
    assert forall|t: int| p <= t < s.len() implies !#[trigger] covered(spans, t) by {
        lemma_between_uncovered(s, spans, n, t);
    }
    lemma_exact_gap(spans, origin(s, spans, tags, n), p, s.len() as int);
}

/// A laid-out text whose copies are exact copies exactly the bytes outside
/// the spans.
proof fn lemma_exact_copies(s: Seq<u8>, spans: Seq<SpanModel>, o: Seq<u8>, g: Seq<int>)
    requires
        lay(s, spans, o, g, true),
        exact(spans, g, s.len() as int),
    ensures
        copies_outside_spans(s, spans, o, g),
{
    assert forall|x: int| 0 <= x < o.len() && #[trigger] g[x] >= 0 implies g[x] < s.len() && o[x]
        == s[g[x]] && !covered(spans, g[x]) by {
        assert(gap_at(g, x));
    }
    assert forall|x: int, y: int|
        #![trigger g[x], g[y]]
        0 <= x < y < o.len() && g[x] >= 0 && g[y] >= 0 implies g[x] < g[y] by {
        assert(gap_at(g, x));
        assert(gap_at(g, y));
    }
    assert forall|q: int| 0 <= q < s.len() && !#[trigger] covered(spans, q) implies exists|x: int|
        0 <= x < o.len() && #[trigger] g[x] == q by {
        let x = choose|x: int| #[trigger] gap_at(g, x) && g[x] == q;
        assert(0 <= x < o.len() && g[x] == q);
    }
}

/// LR-2, LR-3. Coverage and preservation: each byte of the substituted text
/// is a byte of a placeholder or the faithful copy of an input byte outside
/// every span, so no byte of a span is copied; the copies keep the input's
/// order; and every input byte outside the spans is copied.
pub proof fn lemma_lr2_lr3_exactly_the_bytes_outside_spans_are_copied(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    tags: Seq<Seq<u8>>,
)
    requires
        tags.len() == spec_find(s, known).len(),
        forall|j: int| 0 <= j < tags.len() ==> tag_ok(#[trigger] tags[j]),
    ensures
        exists|g: Seq<int>|
            copies_outside_spans(
                s,
                spec_find(s, known),
                spec_apply(s, spec_find(s, known), tags),
                g,
            ),
{
    let spans = spec_find(s, known);
    lemma_find_in_order(s, known);
    lemma_apply_layout(s, spans, tags);
    lemma_exact_apply_origin(s, spans, tags);
    lemma_exact_copies(s, spans, spec_apply(s, spans, tags), apply_origin(s, spans, tags));
}

/// LR-4. No residue: no substring of what `apply` returns for one tag per
/// span is accepted by the identifier parsers, matched by a secret pattern,
/// or a kept server name between hostname boundaries.
pub proof fn lemma_lr4_no_residue(s: Seq<u8>, known: Seq<Seq<u8>>, tags: Seq<Seq<u8>>)
    requires
        all_admissible(known),
        tags.len() == spec_find(s, known).len(),
        forall|j: int| 0 <= j < tags.len() ==> tag_ok(#[trigger] tags[j]),
    ensures
        residue_free(spec_truncate(spec_apply(s, spec_find(s, known), tags)), known),
{
    let spans = spec_find(s, known);
    lemma_scan_spans(s, known, 0, false);
    lemma_apply_layout(s, spans, tags);
    let o = spec_apply(s, spans, tags);
    let g = apply_origin(s, spans, tags);
    if o.len() <= MAX_VALUE_BYTES {
        lemma_strong_layout_is_layout(s, spans, o, g);
        lemma_laid_out_no_residue(s, known, spans, o, g);
    } else {
        let k = cut_point(o, MAX_VALUE_BYTES - 11);
        lemma_cut_point(o, MAX_VALUE_BYTES - 11);
        lemma_cut_layout(s, spans, o, g, k);
        lemma_laid_out_no_residue(
            s,
            known,
            spans,
            o.subrange(0, k) + truncation_marker(),
            g.subrange(0, k) + inert_origin(11),
        );
    }
}

/// LR-4. No residue, for the marker `apply` returns when it is given the
/// wrong number of tags.
pub proof fn lemma_lr4_marker_no_residue(known: Seq<Seq<u8>>)
    requires
        all_admissible(known),
    ensures
        residue_free(mismatch_marker(), known),
{
    let s = Seq::<u8>::empty();
    let spans = spec_find(s, known);
    lemma_scan_spans(s, known, 0, false);
    assert(spans.len() == 0);
    let o = mismatch_marker();
    let g = inert_origin(10);
    lemma_mismatch_marker_bytes();
    assert forall|x: int| #[trigger] inert_at(g, x) && o[x] == b'<' implies guard(o, x) by {
        assert forall|c: int|
            #![trigger no_colon(o, x, c)]
            x < c < o.len() - 1 && o[c] == b':' && no_colon(o, x, c) implies !is_server_start(
            o[c + 1],
        ) by {
            assert(inert_at(g, c));
        }
    }
    assert(inert_at(g, 9));
    lemma_laid_out_no_residue(s, known, spans, o, g);
}

} // verus!
