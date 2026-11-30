// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! LT-9 for any area: `rects(r, area)` gives the rectangle of each tab
//! group of region `r` when the region's root fills `area`.
//!
//! The geometry is that of `geometry`, with the root's `EXTENT` square
//! replaced by `area`: a split divides its rectangle along its axis at
//! `floor(len * W_i / WEIGHT_TOTAL)`, and its last child ends where the split
//! ends. Directional focus and reading order stay on the fixed square
//! (LT-8, LT-21); `lemma_lt9_square_is_the_fixed_geometry` says the two
//! agree there.
//!
//! For every area that is not inside out, the rectangles lie within the
//! area, do not overlap, and tile each split along its axis. An area is *at
//! least the minimum size* for a region when it is `20^d` wide and high, `d`
//! being the depth of the region's deepest tab group (`area_fits`); then
//! no tab group's rectangle is empty. A child is at least a twentieth of its
//! split, so `20^d` is the least size that keeps a group at depth `d` from
//! vanishing whatever the weights are.
use super::arena::Arena;
#[cfg(verus_only)]
use super::geometry::*;
#[cfg(verus_only)]
use super::local::{with_collapsed, with_kind};
#[cfg(verus_only)]
use super::model::*;
use super::model::{LayoutModel, Rect};
#[cfg(verus_only)]
use super::tiling::*;
#[cfg(verus_only)]
use super::util::*;
use super::util::{get, index_of_node};
#[cfg(verus_only)]
use super::*;
use super::{Axis, Layout, NodeId, Region, WEIGHT_TOTAL};
use vstd::prelude::*;

verus! {

/// A rectangle is not inside out: neither side has a negative length.
pub open spec fn ordered(a: Rect) -> bool {
    a.x0 <= a.x1 && a.y0 <= a.y1
}

/// The length of rectangle `r` along `axis`.
pub open spec fn extent(r: Rect, axis: Axis) -> int {
    if axis is Horizontal {
        r.x1 - r.x0
    } else {
        r.y1 - r.y0
    }
}

/// The rectangle of node `n` when its region's root fills `area` (LT-9).
/// It is [`rect_of`] with `area` in place of the root's square. Collapsing
/// a group does not change any rectangle: the flag is not read.
pub open spec fn rect_in(m: LayoutModel, n: NodeId, area: Rect) -> Rect
    decreases m.nodes[n].depth,
{
    match m.nodes[n].parent {
        Some(p) => if m.nodes[p].depth < m.nodes[n].depth {
            child_rect(
                rect_in(m, p, area),
                m.nodes[p].kind->axis,
                m.weights(p),
                m.children(p).index_of(n),
            )
        } else {
            area
        },
        None => area,
    }
}

impl LayoutModel {
    /// LT-9: `rects(r, area)`, the rectangle of each tab group of region
    /// `r` when the region's root fills `area`.
    pub open spec fn rects(self, r: Region, area: Rect) -> IMap<NodeId, Rect> {
        IMap::new(
            |g: NodeId| self.is_group(g) && self.nodes[g].region == r,
            |g: NodeId| rect_in(self, g, area),
        )
    }
}

/// The least side of an area in which a node `depth` splits below the root
/// cannot vanish: `20^depth`, since a child is at least a twentieth of its
/// split (`MIN_WEIGHT` in `WEIGHT_TOTAL`).
pub open spec fn min_side(depth: nat) -> int
    decreases depth,
{
    if depth == 0 {
        1
    } else {
        20 * min_side((depth - 1) as nat)
    }
}

/// The least length of a node `depth` splits below a root that is `len`
/// long: `len` divided by twenty once per level, rounded down.
pub open spec fn shrunk(len: int, depth: nat) -> int
    decreases depth,
{
    if depth == 0 {
        len
    } else {
        shrunk(len, (depth - 1) as nat) / 20
    }
}

/// LT-9: `area` is at least the minimum size for region `r`: it is not
/// inside out, and it is at least [`min_side`] wide and high for the depth
/// of every tab group of `r`. Then no tab group's rectangle is empty
/// ([`lemma_lt9_rects_are_not_empty`]).
pub open spec fn area_fits(m: LayoutModel, r: Region, area: Rect) -> bool {
    &&& ordered(area)
    &&& forall|g: NodeId| #[trigger]
        m.is_group(g) && m.nodes[g].region == r ==> area.x1 - area.x0 >= min_side(m.nodes[g].depth)
            && area.y1 - area.y0 >= min_side(m.nodes[g].depth)
}

/// The sum, along split `s`'s axis, of the extents of its first `k`
/// children (LT-9).
pub open spec fn child_extents(m: LayoutModel, s: NodeId, area: Rect, k: nat) -> int
    decreases k,
{
    if k == 0 {
        0
    } else {
        child_extents(m, s, area, (k - 1) as nat) + extent(
            rect_in(m, m.children(s)[k - 1], area),
            m.nodes[s].kind->axis,
        )
    }
}

/// A rectangle of integer geometry as plain data: `[x0, x1)` by `[y0, y1)`,
/// in whatever unit the caller lays a region out in. It is the area given
/// to [`Layout::rects`] and each rectangle that comes back.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Area {
    /// The left edge, inclusive.
    pub x0: u64,
    /// The top edge, inclusive.
    pub y0: u64,
    /// The right edge, exclusive.
    pub x1: u64,
    /// The bottom edge, exclusive.
    pub y1: u64,
}

impl View for Area {
    type V = Rect;

    open spec fn view(&self) -> Rect {
        Rect { x0: self.x0 as int, y0: self.y0 as int, x1: self.x1 as int, y1: self.y1 as int }
    }
}

/// A tab group with its rectangle, as [`Layout::rects`] returns it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct GroupRect {
    /// The tab group.
    pub group: NodeId,
    /// Its rectangle in the area that was given.
    pub rect: Area,
}

/// The tab groups a list of rectangles names, in order.
pub open spec fn listed_groups(v: Seq<GroupRect>) -> Seq<NodeId> {
    Seq::new(v.len(), |i: int| v[i].group)
}

/// What `rects(r, area)` returns (LT-9). `v` lists each tab group of region
/// `r` exactly once, in the region's reading order, with its rectangle in
/// `area`. The rectangles lie within `area` and no two of them overlap.
/// When `area` is at least the minimum size, none of them is empty.
pub open spec fn rects_listed(m: LayoutModel, r: Region, area: Rect, v: Seq<GroupRect>) -> bool {
    &&& is_reading_order(m, r, listed_groups(v))
    &&& forall|i: int|
        0 <= i < v.len() ==> m.rects(r, area).dom().contains((#[trigger] v[i]).group) && v[i].rect@
            == m.rects(r, area)[v[i].group]
    &&& forall|i: int| 0 <= i < v.len() ==> inside((#[trigger] v[i]).rect@, area)
    &&& forall|i: int, j: int|
        0 <= i < v.len() && 0 <= j < v.len() && i != j ==> disjoint(
            (#[trigger] v[i]).rect@,
            (#[trigger] v[j]).rect@,
        )
    &&& (area_fits(m, r, area) ==> forall|i: int|
        0 <= i < v.len() ==> (#[trigger] v[i]).rect.x0 < v[i].rect.x1 && v[i].rect.y0
            < v[i].rect.y1)
}

/// `floor(len * w / WEIGHT_TOTAL)` for a weight sum `w`, on integers and
/// without overflow for any `len`: the quotient and the remainder of `len`
/// by `WEIGHT_TOTAL` are scaled apart.
fn scale(len: u64, w: u64) -> (r: u64)
    requires
        w <= WEIGHT_TOTAL,
    ensures
        r as int == (len as int * w as int) / (WEIGHT_TOTAL as int),
        r <= len,
{
    let total = u64::from(WEIGHT_TOTAL);
    let q = len / total;
    let rem = len % total;
    proof {
        let l = len as int;
        let wi = w as int;
        let qi = q as int;
        let ri = rem as int;
        assert(l == 10_000 * qi + ri);
        assert(0 <= qi * wi <= qi * 10_000) by (nonlinear_arith)
            requires
                0 <= qi,
                0 <= wi <= 10_000,
        ;
        assert(0 <= ri * wi <= ri * 10_000) by (nonlinear_arith)
            requires
                0 <= ri,
                0 <= wi <= 10_000,
        ;
        assert(l * wi == ri * wi + (qi * wi) * 10_000) by (nonlinear_arith)
            requires
                l == 10_000 * qi + ri,
        ;
        vstd::arithmetic::div_mod::lemma_hoist_over_denominator(ri * wi, qi * wi, 10_000);
        assert((ri * wi) / 10_000 <= ri);
    }
    q * w + (rem * w) / total
}

impl Arena {
    /// The rectangle of node `n` when its region's root fills `area`
    /// (LT-9).
    pub(crate) fn rect_in(&self, n: NodeId, area: Area) -> (r: Area)
        requires
            self@.core(),
            self@.nodes.contains_key(n),
            ordered(area@),
        ensures
            r@ == rect_in(self@, n, area@),
            ordered(r@),
        decreases self@.nodes[n].depth,
    {
        proof {
            self@.lemma_node(n);
        }
        match self.parent(n) {
            None => area,
            Some(p) => {
                proof {
                    self@.lemma_node(p);
                }
                let pr = self.rect_in(p, area);
                let ws = self.weights(p);
                let ch = self.children(p);
                let i = index_of_node(&ch, n).unwrap_or(0);
                proof {
                    assert(ch@.index_of(n) == i as int);
                }
                // The sums of the weights before child `i` and through it.
                let mut before: u64 = 0;
                let mut k: usize = 0;
                while k < i
                    invariant
                        k <= i < ws@.len(),
                        before as int == wsum(ws@.take(k as int)),
                        wsum(ws@) == WEIGHT_TOTAL,
                    decreases i - k,
                {
                    proof {
                        lemma_wsum_take_step(ws@, k as int);
                        lemma_wsum_take(ws@, k as int + 1);
                    }
                    before += u64::from(get(&ws, k));
                    k += 1;
                }
                proof {
                    lemma_wsum_take_step(ws@, i as int);
                    lemma_wsum_take(ws@, i as int);
                    lemma_wsum_take(ws@, i as int + 1);
                    lemma_lt9_rect_in_bounds(self@, n, area@);
                }
                let through: u64 = before + u64::from(get(&ws, i));
                let last = i + 1 == ws.len();
                match self.axis(p) {
                    Axis::Horizontal => {
                        let len = pr.x1 - pr.x0;
                        let span_lo = pr.x0 + scale(len, before);
                        let span_hi = if last {
                            pr.x1
                        } else {
                            pr.x0 + scale(len, through)
                        };
                        Area { x0: span_lo, x1: span_hi, y0: pr.y0, y1: pr.y1 }
                    },
                    Axis::Vertical => {
                        let len = pr.y1 - pr.y0;
                        let span_lo = pr.y0 + scale(len, before);
                        let span_hi = if last {
                            pr.y1
                        } else {
                            pr.y0 + scale(len, through)
                        };
                        Area { x0: pr.x0, x1: pr.x1, y0: span_lo, y1: span_hi }
                    },
                }
            },
        }
    }
}

impl Layout {
    /// The rectangles of region `r`'s tab groups when the region's root
    /// fills `area` (LT-9): each tab group of `r` once, with its rectangle,
    /// in the region's reading order. The reading order is that of the
    /// fixed square (LT-21); in an area below the minimum size, where
    /// rectangles can be empty, their corners need not be in that order.
    ///
    /// The rectangles lie within `area` and no two overlap, whatever the
    /// size of `area`. When `area` is at least the minimum size for the
    /// region, `20^d` wide and high for its deepest tab group's depth `d`,
    /// no rectangle is empty. Collapsing a group changes no rectangle. All
    /// arithmetic is on integers.
    ///
    /// Returns `None` exactly when `r` has no tree or `area` is inside
    /// out.
    #[expect(clippy::question_mark, reason = "Verus's API-safety check rejects the `?` operator")]
    pub fn rects(&self, r: Region, area: Area) -> (res: Option<Vec<GroupRect>>)
        ensures
            res is Some <==> self@.now.roots.contains_key(r) && ordered(area@),
            res matches Some(v) ==> rects_listed(self@.now, r, area@, v@),
    {
        proof {
            use_type_invariant(self);
        }
        let ghost m = self@.now;
        if area.x1 < area.x0 || area.y1 < area.y0 {
            return None;
        }
        if self.arena.root(r).is_none() {
            return None;
        }
        let order = self.arena.reading_order(r);
        let mut out: Vec<GroupRect> = Vec::new();
        let mut k: usize = 0;
        while k < order.len()
            invariant
                k <= order@.len(),
                self.arena@ == m,
                m.core(),
                ordered(area@),
                is_reading_order(m, r, order@),
                out@.len() == k,
                forall|i: int|
                    0 <= i < k ==> (#[trigger] out@[i]).group == order@[i] && out@[i].rect@
                        == rect_in(m, order@[i], area@),
            decreases order@.len() - k,
        {
            let g = get(&order, k);
            proof {
                assert(order@.contains(order@[k as int]));
            }
            let rect = self.arena.rect_in(g, area);
            out.push(GroupRect { group: g, rect });
            k += 1;
        }
        proof {
            lemma_rects_listed(m, r, area@, order@, out@);
        }
        Some(out)
    }
}

/// The list `Layout::rects` builds from the reading order meets
/// [`rects_listed`].
proof fn lemma_rects_listed(
    m: LayoutModel,
    r: Region,
    area: Rect,
    order: Seq<NodeId>,
    v: Seq<GroupRect>,
)
    requires
        m.core(),
        ordered(area),
        is_reading_order(m, r, order),
        v.len() == order.len(),
        forall|i: int|
            0 <= i < v.len() ==> (#[trigger] v[i]).group == order[i] && v[i].rect@ == rect_in(
                m,
                order[i],
                area,
            ),
    ensures
        rects_listed(m, r, area, v),
{
    assert(listed_groups(v) =~= order);
    assert forall|i: int| 0 <= i < v.len() implies m.rects(r, area).dom().contains(
        (#[trigger] v[i]).group,
    ) && v[i].rect@ == m.rects(r, area)[v[i].group] && inside(v[i].rect@, area) by {
        assert(order.contains(order[i]));
        lemma_lt9_rect_in_bounds(m, order[i], area);
    }
    assert forall|i: int, j: int| 0 <= i < v.len() && 0 <= j < v.len() && i != j implies disjoint(
        (#[trigger] v[i]).rect@,
        (#[trigger] v[j]).rect@,
    ) by {
        assert(order.contains(order[i]));
        assert(order.contains(order[j]));
        lemma_lt9_rects_are_disjoint(m, order[i], order[j], area);
    }
    if area_fits(m, r, area) {
        assert forall|i: int| 0 <= i < v.len() implies (#[trigger] v[i]).rect.x0 < v[i].rect.x1
            && v[i].rect.y0 < v[i].rect.y1 by {
            assert(order.contains(order[i]));
            lemma_lt9_rects_are_not_empty(m, r, area, order[i]);
        }
    }
}

/// LT-9: in the root's square the general geometry is the fixed one that
/// directional focus and reading order use.
pub proof fn lemma_lt9_square_is_the_fixed_geometry(m: LayoutModel, n: NodeId)
    ensures
        rect_in(m, n, root_rect()) == rect_of(m, n),
    decreases m.nodes[n].depth,
{
    if let Some(p) = m.nodes[n].parent {
        if m.nodes[p].depth < m.nodes[n].depth {
            lemma_lt9_square_is_the_fixed_geometry(m, p);
        }
    }
}

/// LT-9: the rectangle of a node lies within the area and inside its
/// parent's rectangle, is not inside out, and is at least [`shrunk`] of
/// its depth wide and high.
pub proof fn lemma_lt9_rect_in_bounds(m: LayoutModel, n: NodeId, area: Rect)
    requires
        m.core(),
        m.nodes.contains_key(n),
        ordered(area),
    ensures
        inside(rect_in(m, n, area), area),
        ordered(rect_in(m, n, area)),
        rect_in(m, n, area).x1 - rect_in(m, n, area).x0 >= shrunk(
            area.x1 - area.x0,
            m.nodes[n].depth,
        ),
        rect_in(m, n, area).y1 - rect_in(m, n, area).y0 >= shrunk(
            area.y1 - area.y0,
            m.nodes[n].depth,
        ),
        m.nodes[n].parent matches Some(p) ==> inside(rect_in(m, n, area), rect_in(m, p, area)),
    decreases m.nodes[n].depth,
{
    m.lemma_node(n);
    match m.nodes[n].parent {
        None => {},
        Some(p) => {
            m.lemma_node(p);
            lemma_lt9_rect_in_bounds(m, p, area);
            let i = m.children(p).index_of(n);
            lemma_child_inside(rect_in(m, p, area), m.nodes[p].kind->axis, m.weights(p), i);
        },
    }
}

/// The ancestor of `n` at depth `k` is a live node of `n`'s region at that
/// depth, its rectangle holds `n`'s, and it is a split unless it is `n`.
proof fn lemma_up_in(m: LayoutModel, n: NodeId, k: nat, area: Rect)
    requires
        m.core(),
        m.nodes.contains_key(n),
        k <= m.nodes[n].depth,
        ordered(area),
    ensures
        ({
            let u = up(m, n, k);
            &&& m.nodes.contains_key(u)
            &&& m.nodes[u].depth == k
            &&& m.nodes[u].region == m.nodes[n].region
            &&& inside(rect_in(m, n, area), rect_in(m, u, area))
            &&& (k < m.nodes[n].depth ==> m.is_split(u))
        }),
    decreases m.nodes[n].depth,
{
    m.lemma_node(n);
    if m.nodes[n].depth > k {
        let p = m.nodes[n].parent.unwrap();
        m.lemma_node(p);
        lemma_up_in(m, p, k, area);
        lemma_lt9_rect_in_bounds(m, n, area);
    }
}

/// LT-9: two different nodes of one region at the same depth do not
/// overlap.
proof fn lemma_level_apart_in(m: LayoutModel, a: NodeId, b: NodeId, area: Rect)
    requires
        m.core(),
        m.nodes.contains_key(a),
        m.nodes.contains_key(b),
        a != b,
        m.nodes[a].region == m.nodes[b].region,
        m.nodes[a].depth == m.nodes[b].depth,
        ordered(area),
    ensures
        disjoint(rect_in(m, a, area), rect_in(m, b, area)),
    decreases m.nodes[a].depth,
{
    m.lemma_node(a);
    m.lemma_node(b);
    match (m.nodes[a].parent, m.nodes[b].parent) {
        (Some(pa), Some(pb)) => {
            m.lemma_node(pa);
            m.lemma_node(pb);
            lemma_lt9_rect_in_bounds(m, a, area);
            lemma_lt9_rect_in_bounds(m, b, area);
            if pa == pb {
                let ia = m.children(pa).index_of(a);
                let ib = m.children(pa).index_of(b);
                lemma_lt9_rect_in_bounds(m, pa, area);
                if ia < ib {
                    lemma_children_apart(
                        rect_in(m, pa, area),
                        m.nodes[pa].kind->axis,
                        m.weights(pa),
                        ia,
                        ib,
                    );
                } else {
                    lemma_children_apart(
                        rect_in(m, pa, area),
                        m.nodes[pa].kind->axis,
                        m.weights(pa),
                        ib,
                        ia,
                    );
                }
            } else {
                lemma_level_apart_in(m, pa, pb, area);
            }
        },
        _ => {},
    }
}

/// LT-9: the rectangles of two different tab groups of one region do not
/// overlap, in any area that is not inside out.
pub proof fn lemma_lt9_rects_are_disjoint(m: LayoutModel, g: NodeId, h: NodeId, area: Rect)
    requires
        m.core(),
        m.is_group(g),
        m.is_group(h),
        g != h,
        m.nodes[g].region == m.nodes[h].region,
        ordered(area),
    ensures
        disjoint(rect_in(m, g, area), rect_in(m, h, area)),
{
    let k = if m.nodes[g].depth <= m.nodes[h].depth {
        m.nodes[g].depth
    } else {
        m.nodes[h].depth
    };
    lemma_up_in(m, g, k, area);
    lemma_up_in(m, h, k, area);
    let a = up(m, g, k);
    let b = up(m, h, k);
    if a != b {
        lemma_level_apart_in(m, a, b, area);
    }
}

/// LT-9: the rectangle of the child at `i` of split `s` is cut from the
/// split's rectangle by [`child_rect`].
pub proof fn lemma_lt9_child_is_cut_from_its_split(m: LayoutModel, s: NodeId, i: int, area: Rect)
    requires
        m.core(),
        m.is_split(s),
        0 <= i < m.children(s).len(),
    ensures
        rect_in(m, m.children(s)[i], area) == child_rect(
            rect_in(m, s, area),
            m.nodes[s].kind->axis,
            m.weights(s),
            i,
        ),
{
    m.lemma_child(s, i);
    let c = m.children(s)[i];
    assert(m.children(s).contains(c));
    assert(m.children(s).index_of(c) == i);
}

/// Where the first `k` children of split `s` end along its axis, less
/// where the split begins: the sum of their extents.
proof fn lemma_child_extents(m: LayoutModel, s: NodeId, area: Rect, k: nat)
    requires
        m.core(),
        m.is_split(s),
        k <= m.children(s).len(),
    ensures
        ({
            let r = rect_in(m, s, area);
            let axis = m.nodes[s].kind->axis;
            let ws = m.weights(s);
            let start = if axis is Horizontal {
                r.x0
            } else {
                r.y0
            };
            child_extents(m, s, area, k) == (if k == ws.len() {
                start + extent(r, axis)
            } else {
                cut(start, extent(r, axis), ws, k as int)
            }) - start
        }),
    decreases k,
{
    m.lemma_node(s);
    let r = rect_in(m, s, area);
    let axis = m.nodes[s].kind->axis;
    let ws = m.weights(s);
    let len = extent(r, axis);
    if k == 0 {
        assert(ws.take(0) =~= Seq::<u32>::empty());
        assert(wsum(ws.take(0)) == 0);
        assert((len * 0) / (WEIGHT_TOTAL as int) == 0) by (nonlinear_arith);
    } else {
        lemma_child_extents(m, s, area, (k - 1) as nat);
        lemma_lt9_child_is_cut_from_its_split(m, s, k - 1, area);
    }
}

/// LT-9: along a split's axis the children's extents sum to the split's
/// extent, in any area. Each child begins where the one before it ends,
/// the first where the split begins and the last ends where the split
/// ends; across the axis every child has the split's own extent.
pub proof fn lemma_lt9_child_extents_sum_to_the_split(m: LayoutModel, s: NodeId, area: Rect)
    requires
        m.core(),
        m.is_split(s),
    ensures
        child_extents(m, s, area, m.children(s).len()) == extent(
            rect_in(m, s, area),
            m.nodes[s].kind->axis,
        ),
        forall|i: int|
            0 <= i < m.children(s).len() ==> {
                let r = rect_in(m, s, area);
                let c = rect_in(m, #[trigger] m.children(s)[i], area);
                let last = m.children(s).len() - 1;
                if m.nodes[s].kind->axis is Horizontal {
                    &&& c.y0 == r.y0 && c.y1 == r.y1
                    &&& (i == 0 ==> c.x0 == r.x0)
                    &&& (i == last ==> c.x1 == r.x1)
                    &&& (i < last ==> c.x1 == rect_in(m, m.children(s)[i + 1], area).x0)
                } else {
                    &&& c.x0 == r.x0 && c.x1 == r.x1
                    &&& (i == 0 ==> c.y0 == r.y0)
                    &&& (i == last ==> c.y1 == r.y1)
                    &&& (i < last ==> c.y1 == rect_in(m, m.children(s)[i + 1], area).y0)
                }
            },
{
    m.lemma_node(s);
    lemma_child_extents(m, s, area, m.children(s).len());
    let r = rect_in(m, s, area);
    let axis = m.nodes[s].kind->axis;
    let ws = m.weights(s);
    assert forall|i: int| 0 <= i < m.children(s).len() implies {
        let c = rect_in(m, #[trigger] m.children(s)[i], area);
        let last = m.children(s).len() - 1;
        if axis is Horizontal {
            &&& c.y0 == r.y0 && c.y1 == r.y1
            &&& (i == 0 ==> c.x0 == r.x0)
            &&& (i == last ==> c.x1 == r.x1)
            &&& (i < last ==> c.x1 == rect_in(m, m.children(s)[i + 1], area).x0)
        } else {
            &&& c.x0 == r.x0 && c.x1 == r.x1
            &&& (i == 0 ==> c.y0 == r.y0)
            &&& (i == last ==> c.y1 == r.y1)
            &&& (i < last ==> c.y1 == rect_in(m, m.children(s)[i + 1], area).y0)
        }
    } by {
        lemma_lt9_child_is_cut_from_its_split(m, s, i, area);
        super::lemmas::lemma_lt9_children_tile(r, axis, ws, i);
        if i + 1 < m.children(s).len() {
            lemma_lt9_child_is_cut_from_its_split(m, s, i + 1, area);
        }
    }
}

/// LT-9: the arithmetic is integer division rounded down, and the
/// remainder goes to the last child. Every child begins at its exact
/// position rounded down and gets its exact share, `len * w / WEIGHT_TOTAL`,
/// to within one unit. The last child ends where the split ends, so what
/// the rounding left over is its: it never gets less than its exact share.
pub proof fn lemma_lt9_remainder_goes_to_the_last_child(r: Rect, axis: Axis, ws: Seq<u32>, i: int)
    requires
        ordered(r),
        0 <= i < ws.len(),
        wsum(ws) == WEIGHT_TOTAL,
    ensures
        ({
            let len = extent(r, axis);
            let c = child_rect(r, axis, ws, i);
            let begins = if axis is Horizontal {
                c.x0 - r.x0
            } else {
                c.y0 - r.y0
            };
            let total = WEIGHT_TOTAL as int;
            &&& total * begins <= len * wsum(ws.take(i)) < total * begins + total
            &&& len * ws[i] - total < total * extent(c, axis) < len * ws[i] + total
            &&& (i == ws.len() - 1 ==> total * extent(c, axis) >= len * ws[i])
        }),
{
    let len = extent(r, axis);
    let a = wsum(ws.take(i));
    let w = ws[i] as int;
    let b = wsum(ws.take(i + 1));
    lemma_wsum_take_step(ws, i);
    lemma_wsum_take(ws, i);
    lemma_wsum_take(ws, i + 1);
    let la = len * a;
    let lw = len * w;
    let lb = len * b;
    assert(la >= 0) by (nonlinear_arith)
        requires
            len >= 0,
            a >= 0,
            la == len * a,
    ;
    assert(lb == la + lw) by (nonlinear_arith)
        requires
            la == len * a,
            lw == len * w,
            lb == len * (a + w),
    ;
    assert(lw >= 0) by (nonlinear_arith)
        requires
            len >= 0,
            w >= 0,
            lw == len * w,
    ;
    if i == ws.len() - 1 {
        assert(ws.take(i + 1) =~= ws);
        assert(lb == len * 10_000) by (nonlinear_arith)
            requires
                b == 10_000,
                lb == len * b,
        ;
    }
    assert(10_000 * (la / 10_000) <= la < 10_000 * (la / 10_000) + 10_000);
    assert(10_000 * (lb / 10_000) <= lb < 10_000 * (lb / 10_000) + 10_000);
}

/// A root that is `k` times [`min_side`] of `depth` long leaves at least
/// `k` units at that depth.
proof fn lemma_shrunk_at_least(len: int, depth: nat, k: int)
    requires
        k >= 0,
        len >= k * min_side(depth),
    ensures
        shrunk(len, depth) >= k,
    decreases depth,
{
    if depth == 0 {
        assert(k * 1 == k) by (nonlinear_arith);
    } else {
        let below = min_side((depth - 1) as nat);
        assert(k * (20 * below) == (20 * k) * below) by (nonlinear_arith);
        lemma_shrunk_at_least(len, (depth - 1) as nat, 20 * k);
    }
}

/// LT-9: when the area is at least the minimum size for region `r`, no
/// tab group of `r` has an empty rectangle.
pub proof fn lemma_lt9_rects_are_not_empty(m: LayoutModel, r: Region, area: Rect, g: NodeId)
    requires
        m.core(),
        m.is_group(g),
        m.nodes[g].region == r,
        area_fits(m, r, area),
    ensures
        rect_in(m, g, area).x0 < rect_in(m, g, area).x1,
        rect_in(m, g, area).y0 < rect_in(m, g, area).y1,
{
    let d = m.nodes[g].depth;
    lemma_lt9_rect_in_bounds(m, g, area);
    assert(1 * min_side(d) == min_side(d)) by (nonlinear_arith);
    lemma_shrunk_at_least(area.x1 - area.x0, d, 1);
    lemma_shrunk_at_least(area.y1 - area.y0, d, 1);
}

/// LT-9: the minimum size is at most `20^8` for any tree, since no tab
/// group lies below `MAX_DEPTH` splits.
pub proof fn lemma_lt9_min_side_is_bounded(depth: nat)
    requires
        depth <= MAX_DEPTH,
    ensures
        1 <= min_side(depth) <= 25_600_000_000,
{
    reveal_with_fuel(min_side, 10);
    assert(min_side(0) == 1);
    assert(min_side(1) == 20);
    assert(min_side(2) == 400);
    assert(min_side(3) == 8_000);
    assert(min_side(4) == 160_000);
    assert(min_side(5) == 3_200_000);
    assert(min_side(6) == 64_000_000);
    assert(min_side(7) == 1_280_000_000);
    assert(min_side(8) == 25_600_000_000);
}

/// LT-9: an area `20^8` wide and high is at least the minimum size for
/// every region of a well-formed arrangement, whatever its trees.
pub proof fn lemma_lt9_large_area_fits(m: LayoutModel, r: Region, area: Rect)
    requires
        m.core(),
        ordered(area),
        area.x1 - area.x0 >= 25_600_000_000,
        area.y1 - area.y0 >= 25_600_000_000,
    ensures
        area_fits(m, r, area),
{
    assert forall|g: NodeId| #[trigger] m.is_group(g) && m.nodes[g].region == r implies min_side(
        m.nodes[g].depth,
    ) <= 25_600_000_000 by {
        m.lemma_node(g);
        lemma_lt9_min_side_is_bounded(m.nodes[g].depth);
    }
}

/// LT-9: the root's square is at least the minimum size for every region,
/// so the fixed geometry has no empty rectangle.
pub proof fn lemma_lt9_square_fits(m: LayoutModel, r: Region)
    requires
        m.core(),
    ensures
        area_fits(m, r, root_rect()),
{
    lemma_lt9_large_area_fits(m, r, root_rect());
}

/// A rectangle is read from the trees alone.
proof fn lemma_rect_in_reads_nodes(m: LayoutModel, m2: LayoutModel, n: NodeId, area: Rect)
    requires
        m2.nodes == m.nodes,
    ensures
        rect_in(m2, n, area) == rect_in(m, n, area),
    decreases m.nodes[n].depth,
{
    if let Some(p) = m.nodes[n].parent {
        if m.nodes[p].depth < m.nodes[n].depth {
            lemma_rect_in_reads_nodes(m, m2, p, area);
        }
    }
}

/// Setting a tab group's collapsed flag leaves the rectangle of every node
/// as it was.
proof fn lemma_collapse_keeps_rect_in(
    m: LayoutModel,
    g: NodeId,
    collapsed: bool,
    n: NodeId,
    area: Rect,
)
    requires
        m.core(),
        m.is_group(g),
        m.nodes.contains_key(n),
    ensures
        rect_in(
            LayoutModel { nodes: with_kind(m, g, with_collapsed(m, g, collapsed)), ..m },
            n,
            area,
        ) == rect_in(m, n, area),
    decreases m.nodes[n].depth,
{
    let m2 = LayoutModel { nodes: with_kind(m, g, with_collapsed(m, g, collapsed)), ..m };
    m.lemma_node(n);
    if let Some(p) = m.nodes[n].parent {
        assert(p != g);
        assert(m2.nodes[p] == m.nodes[p]);
        lemma_collapse_keeps_rect_in(m, g, collapsed, p, area);
    }
}

/// LT-9: collapsing a group does not change any rectangle; only the
/// drawing differs. `m2` is any arrangement whose trees are `m`'s with tab
/// group `g`'s collapsed flag set or cleared, as `collapse(g)` and
/// `restore(g)` leave them (LT-22).
pub proof fn lemma_lt9_collapse_changes_no_rectangle(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    collapsed: bool,
    r: Region,
    area: Rect,
)
    requires
        m.core(),
        m.is_group(g),
        m2.nodes == with_kind(m, g, with_collapsed(m, g, collapsed)),
    ensures
        m2.rects(r, area) == m.rects(r, area),
{
    let m1 = LayoutModel { nodes: with_kind(m, g, with_collapsed(m, g, collapsed)), ..m };
    assert forall|n: NodeId| m2.is_group(n) && m2.nodes[n].region == r implies m.is_group(n)
        && m.nodes[n].region == r && rect_in(m2, n, area) == rect_in(m, n, area) by {
        lemma_rect_in_reads_nodes(m1, m2, n, area);
        lemma_collapse_keeps_rect_in(m, g, collapsed, n, area);
    }
    assert forall|n: NodeId| m.is_group(n) && m.nodes[n].region == r implies m2.is_group(n)
        && m2.nodes[n].region == r by {}
    assert(m2.rects(r, area) =~= m.rects(r, area));
}

} // verus!
