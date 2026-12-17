// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Directional focus (LT-8): which tab group focus moves to in a
//! direction, decided on the trees' integer geometry (D8). This is the only
//! place the focus target for a direction is computed.
use super::arena::Arena;
use super::geometry::RectU;
#[cfg(verus_only)]
use super::geometry::*;
#[cfg(verus_only)]
use super::local::*;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::pick::*;
#[cfg(verus_only)]
use super::repair::*;
#[cfg(verus_only)]
use super::util::*;
use super::util::{get, index_of_node};
#[cfg(verus_only)]
use super::*;
use super::{Direction, EXTENT, NodeId, Region, Visibility};
use vstd::prelude::*;

verus! {

/// Rectangles `a` and `b` overlap on the axis across direction `dir`.
pub open spec fn cross_overlap(a: Rect, b: Rect, dir: Direction) -> bool {
    if dir is Left || dir is Right {
        b.y0 < a.y1 && a.y0 < b.y1
    } else {
        b.x0 < a.x1 && a.x0 < b.x1
    }
}

/// How much rectangles `a` and `b` overlap on the axis across `dir`.
pub open spec fn overlap_len(a: Rect, b: Rect, dir: Direction) -> int {
    if dir is Left || dir is Right {
        (if a.y1 < b.y1 {
            a.y1
        } else {
            b.y1
        }) - (if a.y0 > b.y0 {
            a.y0
        } else {
            b.y0
        })
    } else {
        (if a.x1 < b.x1 {
            a.x1
        } else {
            b.x1
        }) - (if a.x0 > b.x0 {
            a.x0
        } else {
            b.x0
        })
    }
}

/// Where rectangle `b` begins on the axis across `dir`.
pub open spec fn cross_start(b: Rect, dir: Direction) -> int {
    if dir is Left || dir is Right {
        b.y0
    } else {
        b.x0
    }
}

/// Tab group `c` is a candidate for `focus_move(dir)` from `f` inside
/// `f`'s region (LT-8, step 1): another tab group of the region whose
/// rectangle shares `f`'s edge in direction `dir` and overlaps `f` on the
/// cross axis.
pub open spec fn is_cand(m: LayoutModel, f: NodeId, dir: Direction, c: NodeId) -> bool {
    let a = rect_of(m, f);
    let b = rect_of(m, c);
    &&& m.is_group(c)
    &&& c != f
    &&& m.nodes[c].region == m.nodes[f].region
    &&& cross_overlap(a, b, dir)
    &&& match dir {
        Direction::Right => b.x0 == a.x1,
        Direction::Left => b.x1 == a.x0,
        Direction::Down => b.y0 == a.y1,
        Direction::Up => b.y1 == a.y0,
    }
}

/// The region a move in direction `dir` off the edge of `from` steps into
/// (LT-8, step 3): from the centre to the dock on that side, and from a
/// dock's inner edge back to the centre. There is no wrap.
pub open spec fn edge_region(from: Region, dir: Direction) -> Option<Region> {
    match (from, dir) {
        (Region::Centre, Direction::Left) => Some(Region::Left),
        (Region::Centre, Direction::Right) => Some(Region::Right),
        (Region::Centre, Direction::Down) => Some(Region::Bottom),
        (Region::Left, Direction::Right) => Some(Region::Centre),
        (Region::Right, Direction::Left) => Some(Region::Centre),
        (Region::Bottom, Direction::Up) => Some(Region::Centre),
        _ => None,
    }
}

/// Tab group `c` is a candidate for the edge step of `focus_move(dir)`
/// from `f` (LT-8, step 3): a tab group on the facing edge of the adjacent
/// region, which is never a hidden dock.
pub open spec fn is_edge_cand(m: LayoutModel, f: NodeId, dir: Direction, c: NodeId) -> bool {
    match edge_region(m.nodes[f].region, dir) {
        None => false,
        Some(t) => {
            let b = rect_of(m, c);
            &&& m.is_group(c)
            &&& m.nodes[c].region == t
            &&& (t is Centre || m.dock_visibility[t] !is Hidden)
            &&& match dir {
                Direction::Left => b.x1 == EXTENT,
                Direction::Right => b.x0 == 0,
                Direction::Down => b.y0 == 0,
                Direction::Up => b.y1 == EXTENT,
            }
        },
    }
}

/// The candidates of one step of `focus_move`, as a predicate.
pub open spec fn cand_pred(m: LayoutModel, f: NodeId, dir: Direction, edge: bool) -> spec_fn(
    NodeId,
) -> bool {
    |c: NodeId|
        if edge {
            is_edge_cand(m, f, dir, c)
        } else {
            is_cand(m, f, dir, c)
        }
}

/// Candidate `q` is at least as good as candidate `c` (LT-8, step 2):
/// inside the region, a larger overlap wins and a smaller cross-axis start
/// breaks a tie; across the edge, the smaller cross-axis start wins.
pub open spec fn at_least(
    m: LayoutModel,
    f: NodeId,
    dir: Direction,
    edge: bool,
    q: NodeId,
    c: NodeId,
) -> bool {
    let a = rect_of(m, f);
    let rq = rect_of(m, q);
    let rc = rect_of(m, c);
    if edge {
        cross_start(rq, dir) <= cross_start(rc, dir)
    } else {
        overlap_len(a, rq, dir) > overlap_len(a, rc, dir) || (overlap_len(a, rq, dir)
            == overlap_len(a, rc, dir) && cross_start(rq, dir) <= cross_start(rc, dir))
    }
}

/// `q` is the candidate `focus_move` picks (LT-8, step 2): the first
/// candidate in the focus history, and when none is there, one that is at
/// least as good as every other.
pub open spec fn best_of(m: LayoutModel, f: NodeId, dir: Direction, edge: bool, q: NodeId) -> bool {
    &&& cand_pred(m, f, dir, edge)(q)
    &&& match first_such(m.mru, cand_pred(m, f, dir, edge)) {
        Some(x) => q == x,
        None => forall|c: NodeId| #[trigger]
            cand_pred(m, f, dir, edge)(c) ==> at_least(m, f, dir, edge, q, c),
    }
}

/// No tab group is a candidate of this step.
pub open spec fn no_cand(m: LayoutModel, f: NodeId, dir: Direction, edge: bool) -> bool {
    forall|c: NodeId| !(#[trigger] cand_pred(m, f, dir, edge)(c))
}

/// What `focus_move(dir, enters_docks)` answers (LT-8). `None`: no tab
/// group qualifies inside the focused region, nor, when focus may enter
/// docks, across its edge. `Some(q)`: `q` is the pick among the candidates
/// inside the region, or, only when there is none and focus may enter
/// docks, the pick among the candidates across the edge. So a move whose
/// candidates inside the centre exist never leaves the centre (LT-15).
pub open spec fn focus_move_answer(
    m: LayoutModel,
    dir: Direction,
    enters_docks: bool,
    r: Option<NodeId>,
) -> bool {
    let f = m.focus;
    match r {
        None => no_cand(m, f, dir, false) && (enters_docks ==> no_cand(m, f, dir, true)),
        Some(q) => q != f && m.is_group(q) && (best_of(m, f, dir, false, q) || (no_cand(
            m,
            f,
            dir,
            false,
        ) && enters_docks && best_of(m, f, dir, true, q))),
    }
}

impl Arena {
    /// Whether `c` is a candidate of this step, with its overlap with `f`
    /// on the cross axis and its cross-axis start.
    fn cand_exec(&self, f: NodeId, fr: RectU, dir: Direction, edge: bool, c: NodeId) -> (r: (
        bool,
        u64,
        u64,
    ))
        requires
            self@.core(),
            self@.is_group(f),
            fr@ == rect_of(self@, f),
            rect_ok(fr@),
            self@.nodes.contains_key(c),
            self@.docks_wf(),
        ensures
            r.0 == cand_pred(self@, f, dir, edge)(c),
            r.0 ==> r.2 as int == cross_start(rect_of(self@, c), dir),
            r.0 && !edge ==> r.1 as int == overlap_len(fr@, rect_of(self@, c), dir),
    {
        if !self.is_group(c) {
            return (false, 0, 0);
        }
        let horizontal = matches!(dir, Direction::Left | Direction::Right);
        let b = self.rect(c);
        let start = if horizontal {
            b.y0
        } else {
            b.x0
        };
        if edge {
            let target = match (self.region(f), dir) {
                (Region::Centre, Direction::Left) => Region::Left,
                (Region::Centre, Direction::Right) => Region::Right,
                (Region::Centre, Direction::Down) => Region::Bottom,
                (Region::Left, Direction::Right)
                | (Region::Right, Direction::Left)
                | (Region::Bottom, Direction::Up) => Region::Centre,
                _ => {
                    return (false, 0, 0);
                },
            };
            if !self.region(c).same(target) {
                return (false, 0, 0);
            }
            let open = match target {
                Region::Centre => true,
                _ => !matches!(self.dock_visibility(target), Visibility::Hidden),
            };
            let on_edge = match dir {
                Direction::Left => b.x1 == EXTENT,
                Direction::Right => b.x0 == 0,
                Direction::Down => b.y0 == 0,
                Direction::Up => b.y1 == EXTENT,
            };
            (open && on_edge, 0, start)
        } else {
            if c.same(f) || !self.region(c).same(self.region(f)) {
                return (false, 0, 0);
            }
            let shares = match dir {
                Direction::Right => b.x0 == fr.x1,
                Direction::Left => b.x1 == fr.x0,
                Direction::Down => b.y0 == fr.y1,
                Direction::Up => b.y1 == fr.y0,
            };
            let overlaps = if horizontal {
                b.y0 < fr.y1 && fr.y0 < b.y1
            } else {
                b.x0 < fr.x1 && fr.x0 < b.x1
            };
            if !(shares && overlaps) {
                return (false, 0, 0);
            }
            let (lo, hi) = if horizontal {
                (
                    if fr.y0 > b.y0 {
                        fr.y0
                    } else {
                        b.y0
                    },
                    if fr.y1 < b.y1 {
                        fr.y1
                    } else {
                        b.y1
                    },
                )
            } else {
                (
                    if fr.x0 > b.x0 {
                        fr.x0
                    } else {
                        b.x0
                    },
                    if fr.x1 < b.x1 {
                        fr.x1
                    } else {
                        b.x1
                    },
                )
            };
            (true, hi - lo, start)
        }
    }

    /// The pick among the candidates of one step of `focus_move` (LT-8,
    /// step 2), or nothing when there is no candidate.
    fn pick_cand(&self, f: NodeId, fr: RectU, dir: Direction, edge: bool) -> (r: Option<NodeId>)
        requires
            self@.core(),
            self@.docks_wf(),
            self@.is_group(f),
            fr@ == rect_of(self@, f),
            rect_ok(fr@),
        ensures
            match r {
                Some(q) => best_of(self@, f, dir, edge, q) && self@.is_group(q),
                None => no_cand(self@, f, dir, edge),
            },
    {
        let ghost m = self@;
        let ghost pred = cand_pred(m, f, dir, edge);
        let all = self.node_ids();
        let mut cands: Vec<NodeId> = Vec::new();
        let mut overlaps: Vec<u64> = Vec::new();
        let mut starts: Vec<u64> = Vec::new();
        let mut k: usize = 0;
        while k < all.len()
            invariant
                k <= all@.len(),
                self@ == m,
                m.core(),
                m.docks_wf(),
                m.is_group(f),
                fr@ == rect_of(m, f),
                rect_ok(fr@),
                pred == cand_pred(m, f, dir, edge),
                forall|n: NodeId| all@.contains(n) <==> m.nodes.contains_key(n),
                cands@ == keep(all@.take(k as int), pred),
                overlaps@.len() == cands@.len(),
                starts@.len() == cands@.len(),
                forall|i: int|
                    0 <= i < cands@.len() ==> starts@[i] as int == cross_start(
                        rect_of(m, #[trigger] cands@[i]),
                        dir,
                    ) && (!edge ==> overlaps@[i] as int == overlap_len(
                        fr@,
                        rect_of(m, cands@[i]),
                        dir,
                    )),
            decreases all@.len() - k,
        {
            let n = get(&all, k);
            proof {
                assert(all@.contains(all@[k as int]));
                lemma_keep_step(all@, pred, k as int);
            }
            let (ok, overlap, start) = self.cand_exec(f, fr, dir, edge, n);
            if ok {
                cands.push(n);
                overlaps.push(overlap);
                starts.push(start);
            }
            k += 1;
        }
        proof {
            assert(all@.take(all@.len() as int) =~= all@);
            assert forall|c: NodeId| cands@.contains(c) <==> pred(c) by {
                lemma_keep_contains(all@, pred, c);
            }
        }
        if cands.is_empty() {
            proof {
                assert forall|c: NodeId| !(#[trigger] cand_pred(m, f, dir, edge)(c)) by {
                    if pred(c) {
                        assert(cands@.contains(c));
                    }
                }
            }
            return None;
        }
        // The first candidate in the focus history wins.

        let mru = self.mru();
        let mut k: usize = 0;
        proof {
            assert(mru@.skip(0) =~= mru@);
        }
        while k < mru.len()
            invariant
                k <= mru@.len(),
                mru@ == m.mru,
                self@ == m,
                pred == cand_pred(m, f, dir, edge),
                forall|c: NodeId| cands@.contains(c) <==> pred(c),
                first_such(mru@, pred) == first_such(mru@.skip(k as int), pred),
            decreases mru@.len() - k,
        {
            let x = get(&mru, k);
            if index_of_node(&cands, x).is_some() {
                proof {
                    assert(mru@.skip(k as int)[0] == x);
                    assert(cands@.contains(x));
                    assert(pred(x));
                }
                return Some(x);
            }
            proof {
                lemma_first_such_step(mru@, pred, k as int);
            }
            k += 1;
        }
        proof {
            assert(mru@.skip(mru@.len() as int).len() == 0);
        }
        // Otherwise the largest overlap, then the smallest cross-axis start.
        let mut best: usize = 0;
        let mut j: usize = 1;
        while j < cands.len()
            invariant
                1 <= j <= cands@.len(),
                best < j,
                overlaps@.len() == cands@.len(),
                starts@.len() == cands@.len(),
                forall|i: int|
                    0 <= i < cands@.len() ==> starts@[i] as int == cross_start(
                        rect_of(m, #[trigger] cands@[i]),
                        dir,
                    ) && (!edge ==> overlaps@[i] as int == overlap_len(
                        fr@,
                        rect_of(m, cands@[i]),
                        dir,
                    )),
                fr@ == rect_of(m, f),
                forall|i: int|
                    0 <= i < j ==> at_least(
                        m,
                        f,
                        dir,
                        edge,
                        cands@[best as int],
                        #[trigger] cands@[i],
                    ),
            decreases cands@.len() - j,
        {
            let better = if edge {
                get(&starts, j) < get(&starts, best)
            } else {
                get(&overlaps, j) > get(&overlaps, best) || (get(&overlaps, j) == get(
                    &overlaps,
                    best,
                ) && get(&starts, j) < get(&starts, best))
            };
            if better {
                best = j;
            }
            j += 1;
        }
        let q = get(&cands, best);
        proof {
            assert(cands@.contains(cands@[best as int]));
            assert forall|c: NodeId| #[trigger] cand_pred(m, f, dir, edge)(c) implies at_least(
                m,
                f,
                dir,
                edge,
                q,
                c,
            ) by {
                assert(cands@.contains(c));
                let i = choose|i: int| 0 <= i < cands@.len() && cands@[i] == c;
                assert(at_least(m, f, dir, edge, cands@[best as int], cands@[i]));
            }
        }
        Some(q)
    }

    /// The tab group `focus_move` would focus in direction `dir` (LT-8).
    /// `tab_group::MovePanel` asks for it too (DP-10).
    pub(crate) fn neighbour(&self, dir: Direction, enters_docks: bool) -> (r: Option<NodeId>)
        requires
            self.repr_ok(),
            self@.wf(),
        ensures
            focus_move_answer(self@, dir, enters_docks, r),
    {
        let f = self.focus();
        let fr = self.rect(f);
        let inside = self.pick_cand(f, fr, dir, false);
        match inside {
            Some(q) => Some(q),
            None => if enters_docks {
                self.pick_cand(f, fr, dir, true)
            } else {
                None
            },
        }
    }

    /// `focus_move`: the tab group focus moves to in direction `dir`, and
    /// the move (LT-8). It answers `None` and changes nothing when no
    /// group qualifies.
    pub(crate) fn focus_move_op(&mut self, dir: Direction, enters_docks: bool) -> (r: Option<
        NodeId,
    >)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.wf(),
            focus_move_answer(old(self)@, dir, enters_docks, r),
            match r {
                None => final(self)@ == old(self)@,
                Some(q) => focused_post(old(self)@, final(self)@, q),
            },
    {
        let ghost m = self@;
        match self.neighbour(dir, enters_docks) {
            Some(q) => {
                self.finish(q, None, None, false);
                proof {
                    lemma_marks_kept(m, self@);
                    lemma_links_kept(m, self@, false);
                }
                Some(q)
            },
            None => None,
        }
    }
}

} // verus!
