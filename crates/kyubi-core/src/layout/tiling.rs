// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! LT-9 for whole trees: no node's rectangle is empty, and the rectangles
//! of a region's tab groups do not overlap. So no two tab groups share a
//! corner, a region has exactly one reading order (LT-21), and directional
//! focus picks one group (LT-8).
//!
//! The weights of a split are each at least `MIN_WEIGHT`, a twentieth of
//! `WEIGHT_TOTAL`, so a child is at least a twentieth of its split along
//! the axis, rounded down. The square is `EXTENT` wide and a tree is at
//! most `MAX_DEPTH` deep, which leaves at least 42 units at the bottom.
#[cfg(verus_only)]
use super::focus::*;
#[cfg(verus_only)]
use super::geometry::*;
#[cfg(verus_only)]
use super::keyboard::{cycle_partner, reading_neighbour};
#[cfg(verus_only)]
use super::local::first_in_reading;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::util::*;
#[cfg(verus_only)]
use super::*;
use vstd::prelude::*;

verus! {

/// The least width and height of a node at `depth`: the square's side,
/// divided by twenty once per level and rounded down.
pub open spec fn min_extent(depth: nat) -> int
    decreases depth,
{
    if depth == 0 {
        EXTENT as int
    } else {
        min_extent((depth - 1) as nat) / 20
    }
}

/// Two rectangles do not overlap.
pub open spec fn disjoint(a: Rect, b: Rect) -> bool {
    a.x1 <= b.x0 || b.x1 <= a.x0 || a.y1 <= b.y0 || b.y1 <= a.y0
}

/// Rectangle `a` lies inside rectangle `b`.
pub open spec fn inside(a: Rect, b: Rect) -> bool {
    b.x0 <= a.x0 && a.x1 <= b.x1 && b.y0 <= a.y0 && a.y1 <= b.y1
}

/// The ancestor of `n` at depth `k`, or `n` itself when it is no deeper.
pub open spec fn up(m: LayoutModel, n: NodeId, k: nat) -> NodeId
    decreases m.nodes[n].depth,
{
    if m.nodes[n].depth <= k {
        n
    } else {
        match m.nodes[n].parent {
            Some(p) => if m.nodes[p].depth < m.nodes[n].depth {
                up(m, p, k)
            } else {
                n
            },
            None => n,
        }
    }
}

/// `s` is sorted in reading order.
pub open spec fn in_order(m: LayoutModel, s: Seq<NodeId>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < s.len() ==> reads_before(
            rect_of(m, #[trigger] s[i]),
            rect_of(m, #[trigger] s[j]),
        )
}

/// LT-9: down to the depth limit a node is at least 42 units wide and high.
pub proof fn lemma_lt9_min_extent_is_positive(depth: nat)
    requires
        depth <= MAX_DEPTH,
    ensures
        min_extent(depth) >= 42,
{
    reveal_with_fuel(min_extent, 10);
    assert(min_extent(0) == 1_099_511_627_776);
    assert(min_extent(1) == 54_975_581_388);
    assert(min_extent(2) == 2_748_779_069);
    assert(min_extent(3) == 137_438_953);
    assert(min_extent(4) == 6_871_947);
    assert(min_extent(5) == 343_597);
    assert(min_extent(6) == 17_179);
    assert(min_extent(7) == 858);
    assert(min_extent(8) == 42);
}

/// The sums of the weights before each child grow with the child's index.
pub(crate) proof fn lemma_prefix_le(ws: Seq<u32>, i: int, j: int)
    requires
        0 <= i <= j <= ws.len(),
    ensures
        0 <= wsum(ws.take(i)) <= wsum(ws.take(j)) <= wsum(ws),
    decreases j - i,
{
    lemma_wsum_take(ws, i);
    lemma_wsum_take(ws, j);
    if i < j {
        lemma_wsum_take_step(ws, j - 1);
        lemma_prefix_le(ws, i, j - 1);
    }
}

/// Where child `i` of a split that begins at `s` and is `len` long ends
/// along the axis.
pub open spec fn span_end(s: int, len: int, ws: Seq<u32>, i: int) -> int {
    if i == ws.len() - 1 {
        s + len
    } else {
        cut(s, len, ws, i + 1)
    }
}

/// LT-9: child `i` begins and ends inside its split, and is at least a
/// twentieth of the split's length, rounded down.
pub(crate) proof fn lemma_span(s: int, len: int, ws: Seq<u32>, i: int)
    requires
        0 <= len,
        0 <= i < ws.len(),
        wsum(ws) == WEIGHT_TOTAL,
        forall|k: int| 0 <= k < ws.len() ==> #[trigger] ws[k] >= MIN_WEIGHT,
    ensures
        s <= cut(s, len, ws, i),
        span_end(s, len, ws, i) <= s + len,
        span_end(s, len, ws, i) - cut(s, len, ws, i) >= len / 20,
{
    let a = wsum(ws.take(i));
    let w = ws[i] as int;
    lemma_prefix_le(ws, i, i + 1);
    lemma_wsum_take_step(ws, i);
    let la = len * a;
    let lw = len * w;
    let lb = len * wsum(ws.take(i + 1));
    assert(la >= 0) by (nonlinear_arith)
        requires
            len >= 0,
            a >= 0,
            la == len * a,
    ;
    assert(lw >= len * 500) by (nonlinear_arith)
        requires
            len >= 0,
            w >= 500,
            lw == len * w,
    ;
    assert(lb == la + lw) by (nonlinear_arith)
        requires
            la == len * a,
            lw == len * w,
            lb == len * (a + w),
    ;
    assert(lb <= len * 10_000) by (nonlinear_arith)
        requires
            len >= 0,
            a + w <= 10_000,
            lb == len * (a + w),
    ;
    if i == ws.len() - 1 {
        assert(ws.take(i + 1) =~= ws);
        assert(lb == len * 10_000) by (nonlinear_arith)
            requires
                a + w == 10_000,
                lb == len * (a + w),
        ;
    }
    assert(la / 10_000 >= 0);
    assert(lb / 10_000 <= len);
    assert(lb / 10_000 - la / 10_000 >= len / 20);
}

/// LT-9: a child of a split lies inside the split's rectangle and is at
/// least a twentieth of it, rounded down, both ways.
pub(crate) proof fn lemma_child_inside(r: Rect, axis: Axis, ws: Seq<u32>, i: int)
    requires
        r.x0 <= r.x1,
        r.y0 <= r.y1,
        0 <= i < ws.len(),
        wsum(ws) == WEIGHT_TOTAL,
        forall|k: int| 0 <= k < ws.len() ==> #[trigger] ws[k] >= MIN_WEIGHT,
    ensures
        ({
            let c = child_rect(r, axis, ws, i);
            &&& inside(c, r)
            &&& c.x1 - c.x0 >= (r.x1 - r.x0) / 20
            &&& c.y1 - c.y0 >= (r.y1 - r.y0) / 20
        }),
{
    if axis is Horizontal {
        lemma_span(r.x0, r.x1 - r.x0, ws, i);
    } else {
        lemma_span(r.y0, r.y1 - r.y0, ws, i);
    }
}

/// LT-9: two children of one split do not overlap: the earlier one ends
/// where, or before, the later one begins.
pub(crate) proof fn lemma_children_apart(r: Rect, axis: Axis, ws: Seq<u32>, i: int, j: int)
    requires
        r.x0 <= r.x1,
        r.y0 <= r.y1,
        0 <= i < j < ws.len(),
    ensures
        disjoint(child_rect(r, axis, ws, i), child_rect(r, axis, ws, j)),
{
    lemma_prefix_le(ws, i + 1, j);
    let len = if axis is Horizontal {
        r.x1 - r.x0
    } else {
        r.y1 - r.y0
    };
    let a = wsum(ws.take(i + 1));
    let b = wsum(ws.take(j));
    let la = len * a;
    let lb = len * b;
    assert(la <= lb) by (nonlinear_arith)
        requires
            len >= 0,
            a <= b,
            la == len * a,
            lb == len * b,
    ;
    assert(la / 10_000 <= lb / 10_000);
}

/// LT-9: the rectangle of a node lies in its region's square and inside
/// its parent's rectangle, and is at least `min_extent` of its depth wide
/// and high.
pub proof fn lemma_lt9_rect_bounds(m: LayoutModel, n: NodeId)
    requires
        m.core(),
        m.nodes.contains_key(n),
    ensures
        rect_ok(rect_of(m, n)),
        rect_of(m, n).x1 - rect_of(m, n).x0 >= min_extent(m.nodes[n].depth),
        rect_of(m, n).y1 - rect_of(m, n).y0 >= min_extent(m.nodes[n].depth),
        m.nodes[n].parent matches Some(p) ==> inside(rect_of(m, n), rect_of(m, p)),
    decreases m.nodes[n].depth,
{
    m.lemma_node(n);
    match m.nodes[n].parent {
        None => {},
        Some(p) => {
            m.lemma_node(p);
            lemma_lt9_rect_bounds(m, p);
            let i = m.children(p).index_of(n);
            lemma_child_inside(rect_of(m, p), m.nodes[p].kind->axis, m.weights(p), i);
        },
    }
}

/// LT-9: no tab group's rectangle is empty.
pub proof fn lemma_lt9_group_rects_are_not_empty(m: LayoutModel, g: NodeId)
    requires
        m.core(),
        m.nodes.contains_key(g),
    ensures
        rect_of(m, g).x0 < rect_of(m, g).x1,
        rect_of(m, g).y0 < rect_of(m, g).y1,
{
    m.lemma_node(g);
    lemma_lt9_rect_bounds(m, g);
    lemma_lt9_min_extent_is_positive(m.nodes[g].depth);
}

/// The ancestor of `n` at depth `k` is a live node of `n`'s region at that
/// depth, its rectangle holds `n`'s, and it is a split unless it is `n`.
proof fn lemma_up(m: LayoutModel, n: NodeId, k: nat)
    requires
        m.core(),
        m.nodes.contains_key(n),
        k <= m.nodes[n].depth,
    ensures
        ({
            let u = up(m, n, k);
            &&& m.nodes.contains_key(u)
            &&& m.nodes[u].depth == k
            &&& m.nodes[u].region == m.nodes[n].region
            &&& inside(rect_of(m, n), rect_of(m, u))
            &&& (k < m.nodes[n].depth ==> m.is_split(u))
        }),
    decreases m.nodes[n].depth,
{
    m.lemma_node(n);
    if m.nodes[n].depth > k {
        let p = m.nodes[n].parent.unwrap();
        m.lemma_node(p);
        lemma_up(m, p, k);
        lemma_lt9_rect_bounds(m, n);
    }
}

/// LT-9: two different nodes of one region at the same depth do not
/// overlap.
proof fn lemma_level_apart(m: LayoutModel, a: NodeId, b: NodeId)
    requires
        m.core(),
        m.nodes.contains_key(a),
        m.nodes.contains_key(b),
        a != b,
        m.nodes[a].region == m.nodes[b].region,
        m.nodes[a].depth == m.nodes[b].depth,
    ensures
        disjoint(rect_of(m, a), rect_of(m, b)),
    decreases m.nodes[a].depth,
{
    m.lemma_node(a);
    m.lemma_node(b);
    match (m.nodes[a].parent, m.nodes[b].parent) {
        (Some(pa), Some(pb)) => {
            m.lemma_node(pa);
            m.lemma_node(pb);
            lemma_lt9_rect_bounds(m, a);
            lemma_lt9_rect_bounds(m, b);
            if pa == pb {
                let ia = m.children(pa).index_of(a);
                let ib = m.children(pa).index_of(b);
                lemma_lt9_rect_bounds(m, pa);
                if ia < ib {
                    lemma_children_apart(
                        rect_of(m, pa),
                        m.nodes[pa].kind->axis,
                        m.weights(pa),
                        ia,
                        ib,
                    );
                } else {
                    lemma_children_apart(
                        rect_of(m, pa),
                        m.nodes[pa].kind->axis,
                        m.weights(pa),
                        ib,
                        ia,
                    );
                }
            } else {
                lemma_level_apart(m, pa, pb);
            }
        },
        _ => {},
    }
}

/// LT-9: the rectangles of two different tab groups of one region do not
/// overlap.
pub proof fn lemma_lt9_groups_are_disjoint(m: LayoutModel, g: NodeId, h: NodeId)
    requires
        m.core(),
        m.is_group(g),
        m.is_group(h),
        g != h,
        m.nodes[g].region == m.nodes[h].region,
    ensures
        disjoint(rect_of(m, g), rect_of(m, h)),
{
    let k = if m.nodes[g].depth <= m.nodes[h].depth {
        m.nodes[g].depth
    } else {
        m.nodes[h].depth
    };
    lemma_up(m, g, k);
    lemma_up(m, h, k);
    let a = up(m, g, k);
    let b = up(m, h, k);
    if a != b {
        lemma_level_apart(m, a, b);
    }
}

/// LT-21: two different tab groups of one region never tie in reading
/// order: their rectangles do not begin at the same corner.
pub proof fn lemma_lt21_reading_order_has_no_tie(m: LayoutModel, g: NodeId, h: NodeId)
    requires
        m.core(),
        m.is_group(g),
        m.is_group(h),
        g != h,
        m.nodes[g].region == m.nodes[h].region,
    ensures
        !(reads_before(rect_of(m, g), rect_of(m, h)) && reads_before(rect_of(m, h), rect_of(m, g))),
{
    lemma_lt9_groups_are_disjoint(m, g, h);
    lemma_lt9_group_rects_are_not_empty(m, g);
    lemma_lt9_group_rects_are_not_empty(m, h);
}

/// The rest of a sequence without duplicates holds every element but the
/// first, and has no duplicates.
proof fn lemma_drop_first(s: Seq<NodeId>, g: NodeId)
    requires
        s.len() > 0,
        s.no_duplicates(),
    ensures
        s.drop_first().contains(g) <==> s.contains(g) && g != s[0],
        s.drop_first().no_duplicates(),
{
    let t = s.drop_first();
    if t.contains(g) {
        let i = choose|i: int| 0 <= i < t.len() && t[i] == g;
        assert(s[i + 1] == g);
    }
    if s.contains(g) && g != s[0] {
        let i = choose|i: int| 0 <= i < s.len() && s[i] == g;
        assert(t[i - 1] == g);
    }
    assert forall|i: int, j: int| 0 <= i < t.len() && 0 <= j < t.len() && i != j implies t[i]
        != t[j] by {
        assert(t[i] == s[i + 1]);
        assert(t[j] == s[j + 1]);
    }
}

/// Two sorted lists of the same tab groups of one region are equal.
proof fn lemma_orders_agree(m: LayoutModel, r: Region, s1: Seq<NodeId>, s2: Seq<NodeId>)
    requires
        m.core(),
        s1.no_duplicates(),
        s2.no_duplicates(),
        forall|g: NodeId|
            #![trigger s1.contains(g)]
            #![trigger s2.contains(g)]
            s1.contains(g) <==> s2.contains(g),
        forall|g: NodeId| #[trigger] s1.contains(g) ==> m.is_group(g) && m.nodes[g].region == r,
        in_order(m, s1),
        in_order(m, s2),
    ensures
        s1 == s2,
    decreases s1.len(),
{
    if s1.len() == 0 {
        if s2.len() > 0 {
            assert(s2.contains(s2[0]));
        }
        assert(s1 =~= s2);
    } else {
        assert(s1.contains(s1[0]));
        let k2 = choose|k: int| 0 <= k < s2.len() && s2[k] == s1[0];
        assert(s2.contains(s2[0]));
        assert(s1.contains(s2[0]));
        let k1 = choose|k: int| 0 <= k < s1.len() && s1[k] == s2[0];
        if s1[0] != s2[0] {
            assert(reads_before(rect_of(m, s2[0]), rect_of(m, s2[k2])));
            assert(reads_before(rect_of(m, s1[0]), rect_of(m, s1[k1])));
            lemma_lt21_reading_order_has_no_tie(m, s1[0], s2[0]);
        }
        let t1 = s1.drop_first();
        let t2 = s2.drop_first();
        lemma_drop_first(s1, s1[0]);
        lemma_drop_first(s2, s2[0]);
        assert forall|g: NodeId|
            #![trigger t1.contains(g)]
            #![trigger t2.contains(g)]
            t1.contains(g) <==> t2.contains(g) by {
            lemma_drop_first(s1, g);
            lemma_drop_first(s2, g);
        }
        assert forall|g: NodeId| #[trigger] t1.contains(g) implies m.is_group(g)
            && m.nodes[g].region == r by {
            lemma_drop_first(s1, g);
        }
        assert forall|i: int, j: int| 0 <= i < j < t1.len() implies reads_before(
            rect_of(m, #[trigger] t1[i]),
            rect_of(m, #[trigger] t1[j]),
        ) by {
            assert(t1[i] == s1[i + 1]);
            assert(t1[j] == s1[j + 1]);
        }
        assert forall|i: int, j: int| 0 <= i < j < t2.len() implies reads_before(
            rect_of(m, #[trigger] t2[i]),
            rect_of(m, #[trigger] t2[j]),
        ) by {
            assert(t2[i] == s2[i + 1]);
            assert(t2[j] == s2[j + 1]);
        }
        lemma_orders_agree(m, r, t1, t2);
        assert(s1 =~= seq![s1[0]] + t1);
        assert(s2 =~= seq![s2[0]] + t2);
    }
}

/// LT-21: a region has exactly one reading order.
pub proof fn lemma_lt21_reading_order_is_unique(
    m: LayoutModel,
    r: Region,
    s1: Seq<NodeId>,
    s2: Seq<NodeId>,
)
    requires
        m.core(),
        is_reading_order(m, r, s1),
        is_reading_order(m, r, s2),
    ensures
        s1 == s2,
{
    lemma_orders_agree(m, r, s1, s2);
}

/// LT-21: a region has one first tab group in reading order.
pub proof fn lemma_lt21_first_in_reading_is_unique(
    m: LayoutModel,
    r: Region,
    q1: NodeId,
    q2: NodeId,
)
    requires
        m.core(),
        first_in_reading(m, r, q1),
        first_in_reading(m, r, q2),
    ensures
        q1 == q2,
{
    let s1 = choose|s: Seq<NodeId>| #[trigger]
        is_reading_order(m, r, s) && s.len() > 0 && s[0] == q1;
    let s2 = choose|s: Seq<NodeId>| #[trigger]
        is_reading_order(m, r, s) && s.len() > 0 && s[0] == q2;
    lemma_lt21_reading_order_is_unique(m, r, s1, s2);
}

/// LT-38: the group before or after `g` in reading order is one group,
/// whichever reading order is read.
pub proof fn lemma_lt38_reading_neighbour_is_determined(
    m: LayoutModel,
    r: Region,
    s1: Seq<NodeId>,
    s2: Seq<NodeId>,
    g: NodeId,
)
    requires
        m.core(),
        is_reading_order(m, r, s1),
        is_reading_order(m, r, s2),
    ensures
        reading_neighbour(s1, g) == reading_neighbour(s2, g),
{
    lemma_lt21_reading_order_is_unique(m, r, s1, s2);
}

/// LT-39: the next or previous group in reading order is one group,
/// whichever reading order is read. The same holds for `swap_next`
/// (LT-6).
pub proof fn lemma_lt39_cycle_partner_is_determined(
    m: LayoutModel,
    r: Region,
    s1: Seq<NodeId>,
    s2: Seq<NodeId>,
    g: NodeId,
    forward: bool,
)
    requires
        m.core(),
        is_reading_order(m, r, s1),
        is_reading_order(m, r, s2),
    ensures
        cycle_partner(s1, g, forward) == cycle_partner(s2, g, forward),
{
    lemma_lt21_reading_order_is_unique(m, r, s1, s2);
}

/// LT-8: directional focus picks one group: no two candidates tie on
/// overlap and cross-axis start, since they would share a corner.
pub proof fn lemma_lt8_pick_is_unique(
    m: LayoutModel,
    f: NodeId,
    dir: Direction,
    edge: bool,
    q1: NodeId,
    q2: NodeId,
)
    requires
        m.core(),
        m.is_group(f),
        best_of(m, f, dir, edge, q1),
        best_of(m, f, dir, edge, q2),
    ensures
        q1 == q2,
{
    if q1 != q2 {
        assert(cand_pred(m, f, dir, edge)(q1));
        assert(cand_pred(m, f, dir, edge)(q2));
        assert(at_least(m, f, dir, edge, q1, q2));
        assert(at_least(m, f, dir, edge, q2, q1));
        lemma_lt9_groups_are_disjoint(m, q1, q2);
        lemma_lt9_group_rects_are_not_empty(m, q1);
        lemma_lt9_group_rects_are_not_empty(m, q2);
    }
}

} // verus!
