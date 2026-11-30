// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The integer geometry of a region's tree (D8, LT-9): each region's root
//! fills its own `EXTENT` square, and a split divides its rectangle along
//! its axis in proportion to its children's weights, with the remainder
//! going to the last child. Directional focus and reading order are
//! computed on these rectangles, never on pixels.
use super::arena::Arena;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::util::*;
use super::util::{get, index_of_node, vec_remove};
#[cfg(verus_only)]
use super::*;
use super::{Axis, EXTENT, NodeId, Region, WEIGHT_TOTAL};
use vstd::prelude::*;

verus! {

/// The square every region's root fills.
pub open spec fn root_rect() -> Rect {
    Rect { x0: 0, y0: 0, x1: EXTENT as int, y1: EXTENT as int }
}

/// Where the child at `i` begins along a split of length `len` that begins
/// at `s`: `s + floor(len * W_i / WEIGHT_TOTAL)`, with `W_i` the sum of the
/// weights before it (LT-9).
pub open spec fn cut(s: int, len: int, ws: Seq<u32>, i: int) -> int {
    s + (len * wsum(ws.take(i))) / (WEIGHT_TOTAL as int)
}

/// The rectangle of the child at `i` of a split with rectangle `r`: the
/// interval from its own cut to the next child's, and for the last child to
/// the split's end, so the remainder goes to the last child (LT-9).
pub open spec fn child_rect(r: Rect, axis: Axis, ws: Seq<u32>, i: int) -> Rect {
    if axis is Horizontal {
        let len = r.x1 - r.x0;
        Rect {
            x0: cut(r.x0, len, ws, i),
            x1: if i == ws.len() - 1 {
                r.x1
            } else {
                cut(r.x0, len, ws, i + 1)
            },
            y0: r.y0,
            y1: r.y1,
        }
    } else {
        let len = r.y1 - r.y0;
        Rect {
            x0: r.x0,
            x1: r.x1,
            y0: cut(r.y0, len, ws, i),
            y1: if i == ws.len() - 1 {
                r.y1
            } else {
                cut(r.y0, len, ws, i + 1)
            },
        }
    }
}

/// The rectangle of node `n` in its region's square (LT-9). Collapsing a
/// group does not change any rectangle: the flag is not read.
pub open spec fn rect_of(m: LayoutModel, n: NodeId) -> Rect
    decreases m.nodes[n].depth,
{
    match m.nodes[n].parent {
        Some(p) => if m.nodes[p].depth < m.nodes[n].depth {
            child_rect(
                rect_of(m, p),
                m.nodes[p].kind->axis,
                m.weights(p),
                m.children(p).index_of(n),
            )
        } else {
            root_rect()
        },
        None => root_rect(),
    }
}

/// `a` comes no later than `b` in reading order: by `y0`, then by `x0`.
pub open spec fn reads_before(a: Rect, b: Rect) -> bool {
    a.y0 < b.y0 || (a.y0 == b.y0 && a.x0 <= b.x0)
}

/// `s` lists the tab groups of region `r` in reading order: each exactly
/// once, by `y0` and then `x0` of their rectangles (LT-21).
pub open spec fn is_reading_order(m: LayoutModel, r: Region, s: Seq<NodeId>) -> bool {
    &&& s.no_duplicates()
    &&& forall|g: NodeId| #[trigger] s.contains(g) <==> m.is_group(g) && m.nodes[g].region == r
    &&& forall|i: int, j: int|
        0 <= i < j < s.len() ==> reads_before(
            rect_of(m, #[trigger] s[i]),
            rect_of(m, #[trigger] s[j]),
        )
}

/// A rectangle lies in the region's square and is not inside out.
pub open spec fn rect_ok(r: Rect) -> bool {
    0 <= r.x0 <= r.x1 <= EXTENT && 0 <= r.y0 <= r.y1 <= EXTENT
}

/// A rectangle as the exec code holds it: `[x0, x1)` by `[y0, y1)`.
#[derive(Clone, Copy)]
pub(crate) struct RectU {
    pub x0: u64,
    pub y0: u64,
    pub x1: u64,
    pub y1: u64,
}

impl RectU {
    /// The rectangle as a spec value.
    pub(crate) open spec fn view(self) -> Rect {
        Rect { x0: self.x0 as int, y0: self.y0 as int, x1: self.x1 as int, y1: self.y1 as int }
    }
}

impl Arena {
    /// The rectangle of node `n` in its region's square (LT-9).
    pub(crate) fn rect(&self, n: NodeId) -> (r: RectU)
        requires
            self@.core(),
            self@.nodes.contains_key(n),
        ensures
            r@ == rect_of(self@, n),
            rect_ok(r@),
        decreases self@.nodes[n].depth,
    {
        proof {
            self@.lemma_node(n);
        }
        match self.parent(n) {
            None => RectU { x0: 0, y0: 0, x1: EXTENT, y1: EXTENT },
            Some(p) => {
                proof {
                    self@.lemma_node(p);
                }
                let pr = self.rect(p);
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
                }
                let through: u64 = before + u64::from(get(&ws, i));
                let last = i + 1 == ws.len();
                match self.axis(p) {
                    Axis::Horizontal => {
                        let len = pr.x1 - pr.x0;
                        proof {
                            lemma_cut_bounds(
                                pr.x0 as int,
                                len as int,
                                before as int,
                                through as int,
                            );
                        }
                        let span_lo = pr.x0 + (len * before) / u64::from(WEIGHT_TOTAL);
                        let span_hi = if last {
                            pr.x1
                        } else {
                            pr.x0 + (len * through) / u64::from(WEIGHT_TOTAL)
                        };
                        RectU { x0: span_lo, x1: span_hi, y0: pr.y0, y1: pr.y1 }
                    },
                    Axis::Vertical => {
                        let len = pr.y1 - pr.y0;
                        proof {
                            lemma_cut_bounds(
                                pr.y0 as int,
                                len as int,
                                before as int,
                                through as int,
                            );
                        }
                        let span_lo = pr.y0 + (len * before) / u64::from(WEIGHT_TOTAL);
                        let span_hi = if last {
                            pr.y1
                        } else {
                            pr.y0 + (len * through) / u64::from(WEIGHT_TOTAL)
                        };
                        RectU { x0: pr.x0, x1: pr.x1, y0: span_lo, y1: span_hi }
                    },
                }
            },
        }
    }

    /// The tab groups of region `r` in reading order: by `y0`, then by `x0`
    /// (LT-21).
    pub(crate) fn reading_order(&self, r: Region) -> (out: Vec<NodeId>)
        requires
            self@.core(),
        ensures
            is_reading_order(self@, r, out@),
    {
        let ghost m = self@;
        // The tab groups of the region, in arena order.
        let all = self.node_ids();
        let mut rest: Vec<NodeId> = Vec::new();
        let mut k: usize = 0;
        let ghost pred = |n: NodeId| m.is_group(n) && m.nodes[n].region == r;
        while k < all.len()
            invariant
                k <= all@.len(),
                m == self@,
                pred == |n: NodeId| m.is_group(n) && m.nodes[n].region == r,
                rest@ == keep(all@.take(k as int), pred),
            decreases all@.len() - k,
        {
            let n = get(&all, k);
            proof {
                lemma_keep_step(all@, pred, k as int);
            }
            if self.is_group(n) && self.region(n).same(r) {
                rest.push(n);
            }
            k += 1;
        }
        proof {
            assert(all@.take(all@.len() as int) =~= all@);
            lemma_keep_no_duplicates(all@, pred);
            assert forall|g: NodeId| #[trigger]
                rest@.contains(g) <==> m.is_group(g) && m.nodes[g].region == r by {
                lemma_keep_contains(all@, pred, g);
            }
        }
        // Selection sort: move the earliest remaining group to the output.
        let ghost groups = rest@;
        let mut out: Vec<NodeId> = Vec::new();
        while !rest.is_empty()
            invariant
                m == self@,
                m.core(),
                groups.no_duplicates(),
                forall|g: NodeId| #[trigger]
                    groups.contains(g) <==> m.is_group(g) && m.nodes[g].region == r,
                out@.no_duplicates(),
                rest@.no_duplicates(),
                forall|g: NodeId|
                    #![trigger out@.contains(g)]
                    #![trigger rest@.contains(g)]
                    groups.contains(g) <==> out@.contains(g) || rest@.contains(g),
                forall|g: NodeId| out@.contains(g) ==> !rest@.contains(g),
                forall|i: int, j: int|
                    0 <= i < j < out@.len() ==> reads_before(
                        rect_of(m, #[trigger] out@[i]),
                        rect_of(m, #[trigger] out@[j]),
                    ),
                forall|i: int, j: int|
                    0 <= i < out@.len() && 0 <= j < rest@.len() ==> reads_before(
                        rect_of(m, #[trigger] out@[i]),
                        rect_of(m, #[trigger] rest@[j]),
                    ),
            decreases rest@.len(),
        {
            let mut best: usize = 0;
            proof {
                assert(rest@.contains(rest@[0]));
            }
            let mut best_rect = self.rect(get(&rest, 0));
            let mut j: usize = 1;
            while j < rest.len()
                invariant
                    1 <= j <= rest@.len(),
                    best < j,
                    m == self@,
                    m.core(),
                    forall|g: NodeId| #[trigger] rest@.contains(g) ==> m.is_group(g),
                    best_rect@ == rect_of(m, rest@[best as int]),
                    forall|x: int|
                        0 <= x < j ==> reads_before(
                            rect_of(m, rest@[best as int]),
                            rect_of(m, #[trigger] rest@[x]),
                        ),
                decreases rest@.len() - j,
            {
                proof {
                    assert(rest@.contains(rest@[j as int]));
                }
                let rj = self.rect(get(&rest, j));
                if rj.y0 < best_rect.y0 || (rj.y0 == best_rect.y0 && rj.x0 < best_rect.x0) {
                    best = j;
                    best_rect = rj;
                }
                j += 1;
            }
            let ghost prev_rest = rest@;
            let ghost prev_out = out@;
            proof {
                lemma_remove_props(prev_rest, best as int);
                lemma_push_contains(prev_out, prev_rest[best as int]);
                assert(prev_rest.contains(prev_rest[best as int]));
            }
            let g = vec_remove(&mut rest, best);
            out.push(g);
            proof {
                assert forall|x: NodeId|
                    #![trigger out@.contains(x)]
                    #![trigger rest@.contains(x)]
                    groups.contains(x) <==> out@.contains(x) || rest@.contains(x) by {
                    if prev_rest.contains(x) && x != g {
                        let i = choose|i: int| 0 <= i < prev_rest.len() && prev_rest[i] == x;
                        assert(rest@.contains(prev_rest[i]));
                    }
                }
                assert forall|i: int, j: int|
                    0 <= i < out@.len() && 0 <= j < rest@.len() implies reads_before(
                    rect_of(m, #[trigger] out@[i]),
                    rect_of(m, #[trigger] rest@[j]),
                ) by {
                    let jj = if j < best {
                        j
                    } else {
                        j + 1
                    };
                    assert(rest@[j] == prev_rest[jj]);
                    if i < prev_out.len() {
                        assert(out@[i] == prev_out[i]);
                    }
                }
                assert forall|i: int, j: int| 0 <= i < j < out@.len() implies reads_before(
                    rect_of(m, #[trigger] out@[i]),
                    rect_of(m, #[trigger] out@[j]),
                ) by {
                    if j < prev_out.len() {
                        assert(out@[i] == prev_out[i]);
                        assert(out@[j] == prev_out[j]);
                    } else {
                        assert(out@[i] == prev_out[i]);
                    }
                }
                assert(out@.no_duplicates()) by {
                    assert forall|i: int, j: int|
                        0 <= i < out@.len() && 0 <= j < out@.len() && i != j implies out@[i]
                        != out@[j] by {
                        if i < prev_out.len() && j < prev_out.len() {
                        } else if i < prev_out.len() {
                            assert(prev_out.contains(prev_out[i]));
                        } else {
                            assert(prev_out.contains(prev_out[j]));
                        }
                    }
                }
            }
        }
        proof {
            assert forall|g: NodeId| #[trigger]
                out@.contains(g) <==> m.is_group(g) && m.nodes[g].region == r by {
                if rest@.contains(g) {
                    let i = choose|i: int| 0 <= i < rest@.len() && rest@[i] == g;
                }
            }
        }
        out
    }
}

/// The two cuts of a child lie inside the split, in order, when the weight
/// sums before and through the child are in order and at most the total.
proof fn lemma_cut_bounds(s: int, len: int, before: int, through: int)
    requires
        0 <= s,
        0 <= len,
        s + len <= EXTENT,
        0 <= before <= through <= WEIGHT_TOTAL,
    ensures
        len * before <= 0x100_0000_0000 * 10_000,
        len * through <= 0x100_0000_0000 * 10_000,
        0 <= (len * before) / (WEIGHT_TOTAL as int) <= (len * through) / (WEIGHT_TOTAL as int)
            <= len,
{
    assert(0 <= len * before <= len * through <= len * 10_000) by (nonlinear_arith)
        requires
            0 <= len,
            0 <= before <= through <= 10_000,
    ;
    assert(len * 10_000 <= 0x100_0000_0000 * 10_000) by (nonlinear_arith)
        requires
            0 <= len <= 0x100_0000_0000,
    ;
    assert((len * before) / 10_000 <= (len * through) / 10_000) by (nonlinear_arith)
        requires
            0 <= len * before <= len * through,
    ;
    assert((len * through) / 10_000 <= len) by (nonlinear_arith)
        requires
            0 <= len * through <= len * 10_000,
            0 <= len,
    ;
    assert(0 <= (len * before) / 10_000) by (nonlinear_arith)
        requires
            0 <= len * before,
    ;
}

} // verus!
