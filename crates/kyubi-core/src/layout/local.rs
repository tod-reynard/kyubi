// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The edits that keep every panel in its tab group, as whole steps on one
//! arrangement: tabs, focus and zoom, collapse, weights, the order and axis
//! of a split's children, and the docks' size and visibility (LT-6, LT-7,
//! LT-15, LT-21, LT-22, LT-23, LT-33).
use super::arena::Arena;
#[cfg(verus_only)]
use super::edit::collapse_refused;
#[cfg(verus_only)]
use super::geometry::*;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::pick::*;
#[cfg(verus_only)]
use super::repair::*;
#[cfg(verus_only)]
use super::reshape::*;
#[cfg(verus_only)]
use super::tree::*;
#[cfg(verus_only)]
use super::util::*;
use super::util::{get, vec_set};
#[cfg(verus_only)]
use super::*;
use super::{
    DOCK_MAX_EM, DOCK_MAX_LINES, DOCK_MIN_EM, DOCK_MIN_LINES, EditError, MIN_WEIGHT, NodeId,
    OpenedAs, PanelId, Region, Visibility, WEIGHT_TOTAL,
};
use vstd::prelude::*;

verus! {

/// The nodes with node `n`'s kind replaced.
pub open spec fn with_kind(m: LayoutModel, n: NodeId, kind: KindModel) -> IMap<NodeId, NodeModel> {
    m.nodes.insert(n, NodeModel { kind, ..m.nodes[n] })
}

/// Tab group `g` with another active tab.
pub open spec fn with_active(m: LayoutModel, g: NodeId, active: nat) -> KindModel {
    KindModel::TabGroup { panels: m.tabs(g), active, collapsed: m.nodes[g].kind->collapsed }
}

/// Tab group `g` with another collapsed flag.
pub open spec fn with_collapsed(m: LayoutModel, g: NodeId, collapsed: bool) -> KindModel {
    KindModel::TabGroup { panels: m.tabs(g), active: m.nodes[g].kind->active, collapsed }
}

/// Split `s` with other weights.
pub open spec fn with_weights(m: LayoutModel, s: NodeId, weights: Seq<u32>) -> KindModel {
    KindModel::Split { axis: m.nodes[s].kind->axis, children: m.children(s), weights }
}

/// The weight `resize` moves: `delta`, clamped so that both children keep
/// at least `MIN_WEIGHT` (LT-7).
pub open spec fn clamp_delta(delta: int, wi: int, wj: int) -> int {
    if delta < MIN_WEIGHT - wi {
        MIN_WEIGHT - wi
    } else if delta > wj - MIN_WEIGHT {
        wj - MIN_WEIGHT
    } else {
        delta
    }
}

/// The weights `equalize` gives a split of `n` children: `WEIGHT_TOTAL / n`
/// each, with the remainder going to the first children one unit each.
pub open spec fn equal_weights(n: nat) -> Seq<u32> {
    Seq::new(
        n,
        |i: int|
            (WEIGHT_TOTAL as int / n as int + if i < WEIGHT_TOTAL as int % n as int {
                1int
            } else {
                0int
            }) as u32,
    )
}

/// A dock's size after `resize_dock`: moved by `delta` and clamped between
/// the dock's minimum and its maximum (LT-23).
pub open spec fn clamp_dock(d: Region, size: int, delta: int) -> nat {
    if size + delta < dock_min(d) {
        dock_min(d)
    } else if size + delta > dock_max(d) {
        dock_max(d)
    } else {
        (size + delta) as nat
    }
}

/// The tab groups of a dock, as a predicate.
pub open spec fn dock_pred(nodes: IMap<NodeId, NodeModel>) -> spec_fn(NodeId) -> bool {
    |x: NodeId| nodes.contains_key(x) && nodes[x].kind is TabGroup && nodes[x].region !is Centre
}

/// `q` is the first tab group of region `r` in reading order.
pub open spec fn first_in_reading(m: LayoutModel, r: Region, q: NodeId) -> bool {
    exists|s: Seq<NodeId>| #[trigger] is_reading_order(m, r, s) && s.len() > 0 && s[0] == q
}

/// The group focus goes to in region `r` (LT-21): the most recent group of
/// `r` in the focus history, else `r`'s first group in reading order.
pub open spec fn region_target(m: LayoutModel, r: Region, q: NodeId) -> bool {
    match first_such(m.mru, pick_pred(m.nodes, Some(r), None, false)) {
        Some(x) => q == x,
        None => first_in_reading(m, r, q),
    }
}

/// The first dock that has a tree, in the order left, right, bottom.
pub open spec fn first_dock(m: LayoutModel) -> Option<Region> {
    if m.roots.contains_key(Region::Left) {
        Some(Region::Left)
    } else if m.roots.contains_key(Region::Right) {
        Some(Region::Right)
    } else if m.roots.contains_key(Region::Bottom) {
        Some(Region::Bottom)
    } else {
        None
    }
}

/// The group `toggle_dock_focus` focuses (LT-21). From the centre: the
/// most recent dock group in the focus history, else the first group in
/// reading order of the first dock with a tree. From a dock: the centre's
/// most recent group, else its first in reading order.
pub open spec fn toggle_target(m: LayoutModel, q: NodeId) -> bool {
    if m.nodes[m.focus].region is Centre {
        match first_such(m.mru, dock_pred(m.nodes)) {
            Some(x) => q == x,
            None => first_dock(m) is Some && first_in_reading(m, first_dock(m).unwrap(), q),
        }
    } else {
        region_target(m, Region::Centre, q)
    }
}

/// What moving focus to `q` does and leaves alone (LT-8, LT-15, LT-21):
/// the trees, the roots, the dock sizes and the links are as they were, and
/// so is every panel's record with its mark: a preview that focus enters is
/// a preview still (LT-20, D99). `q` is focused and at the front of the
/// focus history, a zoom on another group is cleared, and a hidden dock
/// that holds `q` is shown.
pub open spec fn focused_post(m: LayoutModel, m2: LayoutModel, q: NodeId) -> bool {
    &&& m2.nodes == m.nodes
    &&& m2.roots == m.roots
    &&& m2.dock_size == m.dock_size
    &&& m2.info == m.info
    &&& m2.links == m.links
    &&& m2.focus == q
    &&& m2.zoomed == zoom_after(m, q)
    &&& m2.mru == mru_after(m, q)
    &&& m2.dock_visibility == shown_for(m, q)
}

/// What `collapse(g)` does (LT-22): only `g`'s collapsed flag changes in
/// the trees, and when `g` was focused, focus moves to the most recent
/// other expanded group of `g`'s region in the focus history, else to the
/// first other expanded group of that region in reading order, with `g`
/// staying behind it in the history. Focus always moves: the region has
/// such a group (WF-14). No panel's record changes, nor its mark (LT-20).
pub open spec fn collapse_post(m: LayoutModel, m2: LayoutModel, g: NodeId) -> bool {
    let m1 = LayoutModel { nodes: with_kind(m, g, with_collapsed(m, g, true)), ..m };
    let pred = pick_pred(m1.nodes, Some(m.nodes[g].region), Some(g), true);
    &&& m2.nodes == m1.nodes
    &&& m2.roots == m.roots
    &&& m2.dock_size == m.dock_size
    &&& m2.info == m.info
    &&& m2.links == m.links
    &&& if m.focus != g {
        m2 == m1
    } else {
        &&& pred(m2.focus)
        &&& match first_such(m.mru, pred) {
            Some(x) => m2.focus == x,
            None => exists|s: Seq<NodeId>| #[trigger]
                is_reading_order(m1, m.nodes[g].region, s) && first_such(s, pred) == Some(m2.focus),
        }
        &&& m2.zoomed == zoom_after(m1, m2.focus)
        &&& m2.mru == mru_after(m1, m2.focus)
        &&& m2.dock_visibility == m.dock_visibility
    }
}

/// What `equalize(r)` does (LT-15): every split of region `r` gets equal
/// weights, and nothing else changes.
pub open spec fn equalize_post(m: LayoutModel, m2: LayoutModel, r: Region) -> bool {
    &&& m2 == (LayoutModel { nodes: m2.nodes, ..m })
    &&& forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) <==> m.nodes.contains_key(n)
    &&& forall|n: NodeId| #[trigger]
        m.nodes.contains_key(n) ==> m2.nodes[n] == (if m.nodes[n].kind is Split && m.nodes[n].region
            == r {
            NodeModel { kind: with_weights(m, n, equal_weights(m.children(n).len())), ..m.nodes[n] }
        } else {
            m.nodes[n]
        })
}

/// The partner `swap_next` exchanges `g` with: the group after `g` in the
/// reading order `s`, or the one before it when `g` is last (LT-6).
pub open spec fn swap_partner(s: Seq<NodeId>, g: NodeId) -> NodeId {
    let i = s.index_of(g);
    if i + 1 < s.len() {
        s[i + 1]
    } else {
        s[i - 1]
    }
}

impl Arena {
    /// Clears a `Preview` mark on panel `p`, for an `open` that keeps the
    /// tab it finds (LT-19, LT-20).
    pub(crate) fn end_preview(&mut self, p: PanelId)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.info.contains_key(p),
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.wf(),
            final(self)@ == (LayoutModel {
                info: old(self)@.info.insert(p, unpreviewed(old(self)@.info[p])),
                ..old(self)@
            }),
            info_kept(old(self)@, final(self)@),
    {
        let ghost m = self@;
        let preview = matches!(self.panel_mark(p), Some((_, OpenedAs::Preview)));
        if preview {
            self.table_set_mark(p, None);
        }
        proof {
            assert(self@.info =~= m.info.insert(p, unpreviewed(m.info[p])));
            assert(self@.info.dom() =~= m.info.dom());
            lemma_wf_marks(m, self@);
        }
    }

    /// `activate`: makes tab `index` of `group` the active one. When
    /// another group is zoomed, the zoom is cleared. No mark changes, also
    /// when `group` is focused and the tab is a preview (LT-20, D99).
    pub(crate) fn activate_op(&mut self, group: NodeId, index: usize) -> (r: Result<(), EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(()) => {
                    let m = old(self)@;
                    let m2 = final(self)@;
                    &&& final(self).repr_ok()
                    &&& m2.wf()
                    &&& m.is_group(group)
                    &&& index < m.tabs(group).len()
                    &&& m2.nodes == with_kind(m, group, with_active(m, group, index as nat))
                    &&& m2.info == m.info
                    &&& m2.zoomed == (if m.zoomed == Some(group) {
                        m.zoomed
                    } else {
                        None
                    })
                    &&& m2 == (LayoutModel { nodes: m2.nodes, zoomed: m2.zoomed, ..m })
                },
                Err(e) => if old(self)@.is_group(group) {
                    e is OutOfRange && index >= old(self)@.tabs(group).len()
                } else {
                    group_err(old(self)@, group, e)
                },
            },
    {
        let ghost m = self@;
        match self.check_group(group) {
            Ok(()) => {},
            Err(e) => {
                return Err(e);
            },
        }
        if index >= self.tab_count(group) {
            return Err(EditError::OutOfRange);
        }
        self.activate(group, index);
        proof {
            lemma_wf_local(m, self@);
        }
        let other_zoom = match self.zoomed() {
            Some(z) => !z.same(group),
            None => false,
        };
        if other_zoom {
            self.unzoom();
        }
        Ok(())
    }

    /// `focus`: focuses `group` (LT-21).
    pub(crate) fn focus_group_op(&mut self, group: NodeId) -> (r: Result<(), EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(()) => final(self).repr_ok() && final(self)@.wf() && old(self)@.is_group(group)
                    && focused_post(old(self)@, final(self)@, group),
                Err(e) => group_err(old(self)@, group, e),
            },
    {
        let ghost m = self@;
        match self.check_group(group) {
            Ok(()) => {},
            Err(e) => {
                return Err(e);
            },
        }
        self.finish(group, None, None, false);
        proof {
            lemma_marks_kept(m, self@);
            lemma_links_kept(m, self@, false);
        }
        Ok(())
    }

    /// `toggle_zoom`: clears the zoom when `group` is zoomed, and otherwise
    /// focuses and zooms `group` (LT-15).
    pub(crate) fn toggle_zoom_op(&mut self, group: NodeId) -> (r: Result<(), EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(()) => {
                    let m = old(self)@;
                    let m2 = final(self)@;
                    &&& final(self).repr_ok()
                    &&& m2.wf()
                    &&& m.is_group(group)
                    &&& if m.zoomed == Some(group) {
                        m2 == (LayoutModel { zoomed: None, ..m })
                    } else {
                        &&& m2.zoomed == Some(group)
                        &&& focused_post(
                            m,
                            LayoutModel { zoomed: zoom_after(m, group), ..m2 },
                            group,
                        )
                    }
                },
                Err(e) => group_err(old(self)@, group, e),
            },
    {
        let ghost m = self@;
        match self.check_group(group) {
            Ok(()) => {},
            Err(e) => {
                return Err(e);
            },
        }
        let zoomed_here = match self.zoomed() {
            Some(z) => z.same(group),
            None => false,
        };
        if zoomed_here {
            self.unzoom();
        } else {
            self.finish(group, None, None, false);
            proof {
                lemma_marks_kept(m, self@);
                lemma_links_kept(m, self@, false);
            }
            self.zoom_focus();
        }
        Ok(())
    }

    /// `collapse`: collapses `g` to a strip (LT-22). It fails with
    /// `LastExpanded` when `g` is its region's only group or its parent
    /// split would keep no child that is not a collapsed group (WF-14).
    pub(crate) fn collapse_op(&mut self, g: NodeId) -> (r: Result<(), EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(()) => final(self).repr_ok() && final(self)@.wf() && old(self)@.is_group(g)
                    && !collapse_refused(old(self)@, g) && collapse_post(
                    old(self)@,
                    final(self)@,
                    g,
                ),
                Err(e) => if old(self)@.is_group(g) {
                    e is LastExpanded && collapse_refused(old(self)@, g)
                } else {
                    group_err(old(self)@, g, e)
                },
            },
    {
        let ghost m = self@;
        match self.check_group(g) {
            Ok(()) => {},
            Err(e) => {
                return Err(e);
            },
        }
        let region = self.region(g);
        proof {
            m.lemma_node(g);
        }
        if !self.is_collapsed(g) {
            let Some(s) = self.parent(g) else {
                return Err(EditError::LastExpanded);
            };
            let ch = self.children(s);
            let mut found = false;
            let mut k: usize = 0;
            while k < ch.len()
                invariant
                    k <= ch@.len(),
                    self@ == m,
                    ch@ == m.children(s),
                    found ==> exists|i: int|
                        0 <= i < ch@.len() && #[trigger] ch@[i] != g && !m.is_collapsed(ch@[i]),
                    !found ==> forall|i: int|
                        0 <= i < k && #[trigger] ch@[i] != g ==> m.is_collapsed(ch@[i]),
                decreases ch@.len() - k,
            {
                let c = get(&ch, k);
                if !c.same(g) && !self.is_collapsed(c) {
                    found = true;
                }
                k += 1;
            }
            if !found {
                return Err(EditError::LastExpanded);
            }
        }
        self.collapse_flag(g, true);
        let ghost m1 = self@;
        let ghost pred = pick_pred(m1.nodes, Some(region), Some(g), true);
        let ghost other: NodeId;
        proof {
            lemma_wf_local(m, m1);
            assert(info_kept(m, m1));
            // WF-14: the region holds another expanded group.
            let s = m.nodes[g].parent.unwrap();
            m.lemma_node(s);
            assert(exists|i: int|
                0 <= i < m.children(s).len() && #[trigger] m.children(s)[i] != g && !m.is_collapsed(
                    m.children(s)[i],
                )) by {
                if m.is_collapsed(g) {
                    let i = choose|i: int|
                        0 <= i < m.children(s).len() && !m.is_collapsed(
                            #[trigger] m.children(s)[i],
                        );
                    assert(m.children(s)[i] != g);
                }
            }
            let i = choose|i: int|
                0 <= i < m.children(s).len() && #[trigger] m.children(s)[i] != g && !m.is_collapsed(
                    m.children(s)[i],
                );
            let c = m.children(s)[i];
            m.lemma_child(s, i);
            other = lemma_expanded_below(m, c);
            assert(pred(other));
        }
        if self.focus().same(g) {
            let q = if let Some(x) = self.mru_pick(Some(region), Some(g), true) {
                x
            } else {
                let order = self.reading_order(region);
                let mut pick = g;
                let mut k: usize = 0;
                let ghost mut at: int = 0;
                while k < order.len()
                    invariant
                        k <= order@.len(),
                        self@ == m1,
                        is_reading_order(m1, region, order@),
                        pred == pick_pred(m1.nodes, Some(region), Some(g), true),
                        pick == g ==> forall|j: int| 0 <= j < k ==> !pred(#[trigger] order@[j]),
                        pick != g ==> 0 <= at < k && order@[at] == pick && pred(pick) && forall|
                            j: int,
                        |
                            0 <= j < at ==> !pred(#[trigger] order@[j]),
                    decreases order@.len() - k,
                {
                    let x = get(&order, k);
                    proof {
                        assert(order@.contains(order@[k as int]));
                    }
                    if pick.same(g) && !x.same(g) && !self.is_collapsed(x) {
                        pick = x;
                        proof {
                            at = k as int;
                        }
                    }
                    k += 1;
                }
                proof {
                    assert(order@.contains(other));
                    let ke = choose|i: int| 0 <= i < order@.len() && order@[i] == other;
                    assert(pred(order@[ke]));
                    assert(pick != g);
                    lemma_first_such(order@, pred);
                    assert(first_such(order@, pred) == Some(pick)) by {
                        match first_such(order@, pred) {
                            Some(x) => {
                                let i2 = choose|i: int|
                                    0 <= i < order@.len() && order@[i] == x && pred(x) && forall|
                                        j: int,
                                    |
                                        0 <= j < i ==> !pred(#[trigger] order@[j]);
                                if i2 < at {
                                    assert(!pred(order@[i2]));
                                }
                                if at < i2 {
                                    assert(!pred(order@[at]));
                                }
                            },
                            None => {
                                assert(!pred(order@[at]));
                            },
                        }
                    }
                }
                pick
            };
            if !q.same(g) {
                self.finish(q, None, None, false);
                proof {
                    lemma_marks_kept(m1, self@);
                    lemma_links_kept(m1, self@, false);
                    assert(info_kept(m, self@));
                    assert(shown_for(m1, q) == m1.dock_visibility);
                }
            }
        }
        Ok(())
    }

    /// `restore`: expands `g` (LT-22). Only its collapsed flag changes.
    pub(crate) fn restore_op(&mut self, g: NodeId) -> (r: Result<(), EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(()) => final(self).repr_ok() && final(self)@.wf() && old(self)@.is_group(g)
                    && final(self)@ == (LayoutModel {
                    nodes: with_kind(old(self)@, g, with_collapsed(old(self)@, g, false)),
                    ..old(self)@
                }),
                Err(e) => group_err(old(self)@, g, e),
            },
    {
        let ghost m = self@;
        match self.check_group(g) {
            Ok(()) => {},
            Err(e) => {
                return Err(e);
            },
        }
        self.collapse_flag(g, false);
        proof {
            lemma_wf_local(m, self@);
        }
        Ok(())
    }

    /// `resize`: moves `delta` weight from child `child + 1` of `split` to
    /// child `child`, clamped so that both keep `MIN_WEIGHT` (LT-7).
    pub(crate) fn resize_op(&mut self, split: NodeId, child: usize, delta: i64) -> (r: Result<
        (),
        EditError,
    >)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(()) => {
                    let m = old(self)@;
                    let ws = m.weights(split);
                    let d = clamp_delta(
                        delta as int,
                        ws[child as int] as int,
                        ws[child + 1] as int,
                    );
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& m.is_split(split)
                    &&& child + 1 < ws.len()
                    &&& final(self)@ == (LayoutModel {
                        nodes: with_kind(
                            m,
                            split,
                            with_weights(
                                m,
                                split,
                                ws.update(child as int, (ws[child as int] + d) as u32).update(
                                    child + 1,
                                    (ws[child + 1] - d) as u32,
                                ),
                            ),
                        ),
                        ..m
                    })
                },
                Err(e) => if !old(self)@.nodes.contains_key(split) {
                    e is Stale
                } else if !old(self)@.is_split(split) {
                    e is NotSplit
                } else {
                    e is OutOfRange && child + 1 >= old(self)@.weights(split).len()
                },
            },
    {
        let ghost m = self@;
        if !self.is_split(split) {
            if self.is_live(split) {
                return Err(EditError::NotSplit);
            }
            return Err(EditError::Stale);
        }
        proof {
            m.lemma_node(split);
        }
        let mut ws = self.weights(split);
        if child >= ws.len() || child + 1 >= ws.len() {
            return Err(EditError::OutOfRange);
        }
        let wi = i64::from(get(&ws, child));
        let wj = i64::from(get(&ws, child + 1));
        proof {
            lemma_wsum_bound(ws@, child as int);
            lemma_wsum_bound(ws@, child + 1);
        }
        let lo = i64::from(MIN_WEIGHT) - wi;
        let hi = wj - i64::from(MIN_WEIGHT);
        let d = if delta < lo {
            lo
        } else if delta > hi {
            hi
        } else {
            delta
        };
        let ghost ws0 = ws@;
        // Both sums lie in `MIN_WEIGHT..=WEIGHT_TOTAL`, so neither conversion
        // falls back.
        let new_i = u32::try_from(wi + d).unwrap_or(MIN_WEIGHT);
        let new_j = u32::try_from(wj - d).unwrap_or(MIN_WEIGHT);
        vec_set(&mut ws, child, new_i);
        vec_set(&mut ws, child + 1, new_j);
        proof {
            lemma_wsum_update(ws0, child as int, (wi + d) as u32);
            lemma_wsum_update(
                ws0.update(child as int, (wi + d) as u32),
                child + 1,
                (wj - d) as u32,
            );
        }
        self.set_weights(split, ws);
        proof {
            lemma_wf_local(m, self@);
        }
        Ok(())
    }

    /// `equalize`: gives every split of region `r` equal weights (LT-15).
    /// It fails with `EmptyDock` when the region has no tree. It answers
    /// whether some split of the region had other weights.
    pub(crate) fn equalize_op(&mut self, r: Region) -> (res: Result<bool, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match res {
                Ok(changed) => final(self).repr_ok() && final(self)@.wf() && old(
                    self,
                )@.roots.contains_key(r) && equalize_post(old(self)@, final(self)@, r) && changed
                    == (final(self)@ != old(self)@),
                Err(e) => e is EmptyDock && !old(self)@.roots.contains_key(r),
            },
    {
        let ghost m = self@;
        if self.root(r).is_none() {
            return Err(EditError::EmptyDock);
        }
        let all = self.node_ids();
        let mut k: usize = 0;
        let mut changed = false;
        let ghost aged_from_641 = *self;
        let ghost mut uneven = m.focus;
        while k < all.len()
            invariant
                changed ==> m.nodes.contains_key(uneven) && self@.nodes[uneven] != m.nodes[uneven],
                changed ==> all@.take(k as int).contains(uneven),
                !changed ==> forall|n: NodeId| #[trigger]
                    m.nodes.contains_key(n) ==> self@.nodes[n] == m.nodes[n],
                self.aged(aged_from_641),
                k <= all@.len(),
                self.repr_ok(),
                self@.core(),
                m.wf(),
                all@.no_duplicates(),
                forall|n: NodeId| all@.contains(n) <==> m.nodes.contains_key(n),
                self@ == (LayoutModel { nodes: self@.nodes, ..m }),
                forall|n: NodeId| #[trigger]
                    self@.nodes.contains_key(n) <==> m.nodes.contains_key(n),
                forall|n: NodeId| #[trigger]
                    m.nodes.contains_key(n) ==> self@.nodes[n] == (if all@.take(k as int).contains(
                        n,
                    ) && m.nodes[n].kind is Split && m.nodes[n].region == r {
                        NodeModel {
                            kind: with_weights(m, n, equal_weights(m.children(n).len())),
                            ..m.nodes[n]
                        }
                    } else {
                        m.nodes[n]
                    }),
            decreases all@.len() - k,
        {
            let n = get(&all, k);
            proof {
                assert(all@.contains(all@[k as int]));
                lemma_push_contains(all@.take(k as int), n);
                assert(all@.take(k as int + 1) =~= all@.take(k as int).push(n));
                if all@.take(k as int).contains(n) {
                    let x = choose|x: int|
                        0 <= x < all@.take(k as int).len() && all@.take(k as int)[x] == n;
                    assert(all@[x] == all@[k as int]);
                }
                m.lemma_node(n);
            }
            if self.is_split(n) && self.region(n).same(r) {
                let count = self.child_count(n);
                // A split has 2 to `MAX_CHILDREN` children (WF-4), so the
                // conversion does not fall back.
                let parts = u32::try_from(count).unwrap_or(1);
                let base = WEIGHT_TOTAL / parts;
                let extra = (WEIGHT_TOTAL % parts) as usize;
                let mut ws: Vec<u32> = Vec::new();
                let mut i: usize = 0;
                while i < count
                    invariant
                        i <= count,
                        2 <= count <= 20,
                        base == WEIGHT_TOTAL / (count as u32),
                        extra == (WEIGHT_TOTAL % (count as u32)) as usize,
                        ws@ == equal_weights(count as nat).take(i as int),
                    decreases count - i,
                {
                    let share = if i < extra {
                        base + 1
                    } else {
                        base
                    };
                    ws.push(share);
                    proof {
                        let e = equal_weights(count as nat);
                        assert(e.take(i as int + 1) =~= e.take(i as int).push(e[i as int]));
                    }
                    i += 1;
                }
                proof {
                    let e = equal_weights(count as nat);
                    assert(e.take(count as int) =~= e);
                    lemma_equal_weights(count as nat);
                }
                if !same_weights(&self.weights(n), &ws) {
                    changed = true;
                    proof {
                        uneven = n;
                    }
                }
                self.set_weights(n, ws);
            }
            k += 1;
        }
        proof {
            assert(all@.take(all@.len() as int) =~= all@);
            lemma_wf_local(m, self@);
            if !changed {
                assert(self@.nodes =~= m.nodes);
            }
        }
        Ok(changed)
    }

    /// `rotate`: rotates the children of `group`'s parent split by one
    /// position; the weights stay with the positions. It fails with
    /// `NoSplit` when `group` is its region's root.
    pub(crate) fn rotate_op(&mut self, group: NodeId, forward: bool) -> (r: Result<(), EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(()) => {
                    let m = old(self)@;
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& m.is_group(group)
                    &&& m.nodes[group].parent is Some
                    &&& final(self)@ == (LayoutModel {
                        nodes: with_kind(
                            m,
                            m.nodes[group].parent.unwrap(),
                            KindModel::Split {
                                axis: m.nodes[m.nodes[group].parent.unwrap()].kind->axis,
                                children: rotated(
                                    m.children(m.nodes[group].parent.unwrap()),
                                    forward,
                                ),
                                weights: m.weights(m.nodes[group].parent.unwrap()),
                            },
                        ),
                        ..m
                    })
                },
                Err(e) => if old(self)@.is_group(group) {
                    e is NoSplit && old(self)@.nodes[group].parent is None
                } else {
                    group_err(old(self)@, group, e)
                },
            },
    {
        let ghost m = self@;
        match self.check_group(group) {
            Ok(()) => {},
            Err(e) => {
                return Err(e);
            },
        }
        proof {
            m.lemma_node(group);
        }
        let Some(s) = self.parent(group) else {
            return Err(EditError::NoSplit);
        };
        self.rotate_split(s, forward);
        proof {
            lemma_wf_local(m, self@);
        }
        Ok(())
    }

    /// `flip_axis`: changes the axis of `group`'s parent split, keeping its
    /// children and weights (LT-33). It fails with `NoSplit` when `group`
    /// is its region's root.
    pub(crate) fn flip_op(&mut self, group: NodeId) -> (r: Result<(), EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(()) => {
                    let m = old(self)@;
                    let s = m.nodes[group].parent.unwrap();
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& m.is_group(group)
                    &&& m.nodes[group].parent is Some
                    &&& final(self)@ == (LayoutModel {
                        nodes: with_kind(
                            m,
                            s,
                            KindModel::Split {
                                axis: match m.nodes[s].kind->axis {
                                    Axis::Horizontal => Axis::Vertical,
                                    Axis::Vertical => Axis::Horizontal,
                                },
                                children: m.children(s),
                                weights: m.weights(s),
                            },
                        ),
                        ..m
                    })
                },
                Err(e) => if old(self)@.is_group(group) {
                    e is NoSplit && old(self)@.nodes[group].parent is None
                } else {
                    group_err(old(self)@, group, e)
                },
            },
    {
        let ghost m = self@;
        match self.check_group(group) {
            Ok(()) => {},
            Err(e) => {
                return Err(e);
            },
        }
        proof {
            m.lemma_node(group);
        }
        let Some(s) = self.parent(group) else {
            return Err(EditError::NoSplit);
        };
        self.flip(s);
        proof {
            lemma_wf_local(m, self@);
        }
        Ok(())
    }

    /// `swap`: exchanges the positions of tab groups `a` and `b` of one
    /// region (LT-6). The weights and the collapsed flags stay with the
    /// positions.
    pub(crate) fn swap_op(&mut self, a: NodeId, b: NodeId) -> (r: Result<(), EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(()) => {
                    let m = old(self)@;
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& m.is_group(a) && m.is_group(b) && a != b
                    &&& m.nodes[a].region == m.nodes[b].region
                    &&& final(self)@ == (LayoutModel { nodes: swap_nodes(m, a, b), ..m })
                },
                Err(e) => if !old(self)@.is_group(a) {
                    group_err(old(self)@, a, e)
                } else if !old(self)@.is_group(b) {
                    group_err(old(self)@, b, e)
                } else if a == b {
                    e is Alone
                } else {
                    e is OtherRegion && old(self)@.nodes[a].region != old(self)@.nodes[b].region
                },
            },
    {
        let ghost m = self@;
        match self.check_group(a) {
            Ok(()) => {},
            Err(e) => {
                return Err(e);
            },
        }
        match self.check_group(b) {
            Ok(()) => {},
            Err(e) => {
                return Err(e);
            },
        }
        if a.same(b) {
            return Err(EditError::Alone);
        }
        if !self.region(a).same(self.region(b)) {
            return Err(EditError::OtherRegion);
        }
        proof {
            if m.nodes[a].parent is None {
                m.lemma_root_group_alone(a, b);
            }
            if m.nodes[b].parent is None {
                m.lemma_root_group_alone(b, a);
            }
        }
        self.swap_groups(a, b);
        proof {
            m.lemma_node(a);
            m.lemma_node(b);
            let pa = m.nodes[a].parent.unwrap();
            let pb = m.nodes[b].parent.unwrap();
            assert forall|x: NodeId| #[trigger] m.is_group(x) implies self@.is_group(x)
                && self@.nodes[x].region == m.nodes[x].region by {
                assert(x != pa && x != pb);
            }
            lemma_wf_local(m, self@);
        }
        Ok(())
    }

    /// `swap_next`: exchanges `g` with the group after it in its region's
    /// reading order, or the one before it when `g` is last (LT-6). It
    /// fails with `Alone` when `g` is its region's only group.
    pub(crate) fn swap_next_op(&mut self, g: NodeId) -> (r: Result<(), EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(()) => {
                    let m = old(self)@;
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& m.is_group(g)
                    &&& exists|s: Seq<NodeId>| #[trigger]
                        is_reading_order(m, m.nodes[g].region, s) && s.len() >= 2 && final(self)@
                            == (LayoutModel { nodes: swap_nodes(m, g, swap_partner(s, g)), ..m })
                },
                Err(e) => if old(self)@.is_group(g) {
                    e is Alone && old(self)@.nodes[g].parent is None
                } else {
                    group_err(old(self)@, g, e)
                },
            },
    {
        let ghost m = self@;
        match self.check_group(g) {
            Ok(()) => {},
            Err(e) => {
                return Err(e);
            },
        }
        let order = self.reading_order(self.region(g));
        proof {
            assert(order@.contains(g));
            if m.nodes[g].parent is Some {
                let other = lemma_other_group(m, g);
                assert(order@.contains(other));
            }
        }
        let Some(i) = super::util::index_of_node(&order, g) else {
            return Err(EditError::Alone);
        };
        if order.len() < 2 {
            return Err(EditError::Alone);
        }
        let h = if i + 1 < order.len() {
            get(&order, i + 1)
        } else {
            get(&order, i - 1)
        };
        proof {
            assert(order@.index_of(g) == i as int);
            assert(order@.contains(h));
            assert(h == swap_partner(order@, g));
        }
        match self.swap_op(g, h) {
            Ok(()) => Ok(()),
            Err(_) => Err(EditError::Alone),
        }
    }

    /// The first tab group of region `r` in reading order, when the region
    /// has a tree.
    pub(crate) fn first_group(&self, r: Region) -> (res: Option<NodeId>)
        requires
            self@.core(),
        ensures
            res is Some <==> self@.roots.contains_key(r),
            res matches Some(q) ==> first_in_reading(self@, r, q) && self@.is_group(q)
                && self@.nodes[q].region == r,
    {
        match self.root(r) {
            None => None,
            Some(root) => {
                proof {
                    self@.lemma_roots();
                }
                let order = self.reading_order(r);
                let e = self.edge_leaf(root, false);
                proof {
                    assert(order@.contains(e));
                }
                if order.is_empty() {
                    Some(e)
                } else {
                    proof {
                        assert(order@.contains(order@[0]));
                    }
                    Some(get(&order, 0))
                }
            },
        }
    }

    /// `focus_dock`: focuses region `d`'s most recent group in the focus
    /// history, else its first group in reading order, showing the dock if
    /// it is hidden (LT-21). It fails with `EmptyDock` when the region has
    /// no tree.
    pub(crate) fn focus_dock_op(&mut self, d: Region) -> (r: Result<(), EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(()) => final(self).repr_ok() && final(self)@.wf() && old(
                    self,
                )@.roots.contains_key(d) && region_target(old(self)@, d, final(self)@.focus)
                    && focused_post(old(self)@, final(self)@, final(self)@.focus),
                Err(e) => e is EmptyDock && !old(self)@.roots.contains_key(d),
            },
    {
        let ghost m = self@;
        let q = match self.mru_pick(Some(d), None, false) {
            Some(x) => {
                proof {
                    m.lemma_region_root(x);
                }
                x
            },
            None => if let Some(x) = self.first_group(d) {
                x
            } else {
                proof {
                    lemma_first_such(m.mru, pick_pred(m.nodes, Some(d), None, false));
                }
                return Err(EditError::EmptyDock);
            },
        };
        if self.root(d).is_none() {
            return Err(EditError::EmptyDock);
        }
        self.finish(q, None, None, false);
        proof {
            lemma_marks_kept(m, self@);
            lemma_links_kept(m, self@, false);
        }
        Ok(())
    }

    /// `toggle_dock_focus`: moves focus between the centre and the docks
    /// (LT-21). It fails with `NoDock` when focus is in the centre and no
    /// dock has a tree.
    pub(crate) fn toggle_dock_focus_op(&mut self) -> (r: Result<(), EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(()) => final(self).repr_ok() && final(self)@.wf() && toggle_target(
                    old(self)@,
                    final(self)@.focus,
                ) && focused_post(old(self)@, final(self)@, final(self)@.focus),
                Err(e) => e is NoDock && old(self)@.nodes[old(self)@.focus].region is Centre
                    && first_dock(old(self)@) is None,
            },
    {
        let ghost m = self@;
        let in_centre = matches!(self.region(self.focus()), Region::Centre);
        let q = if in_centre {
            if let Some(x) = self.mru_pick_dock() {
                x
            } else {
                let d = if self.root(Region::Left).is_some() {
                    Region::Left
                } else if self.root(Region::Right).is_some() {
                    Region::Right
                } else if self.root(Region::Bottom).is_some() {
                    Region::Bottom
                } else {
                    return Err(EditError::NoDock);
                };
                match self.first_group(d) {
                    Some(x) => x,
                    None => {
                        return Err(EditError::NoDock);
                    },
                }
            }
        } else {
            if let Some(x) = self.mru_pick(Some(Region::Centre), None, false) {
                x
            } else {
                proof {
                    m.lemma_roots();
                }
                match self.first_group(Region::Centre) {
                    Some(x) => x,
                    None => {
                        return Err(EditError::NoDock);
                    },
                }
            }
        };
        self.finish(q, None, None, false);
        proof {
            lemma_marks_kept(m, self@);
            lemma_links_kept(m, self@, false);
        }
        Ok(())
    }

    /// The most recent entry of the focus history that is a tab group of a
    /// dock.
    pub(crate) fn mru_pick_dock(&self) -> (r: Option<NodeId>)
        ensures
            r == first_such(self@.mru, dock_pred(self@.nodes)),
            r is Some ==> dock_pred(self@.nodes)(r.unwrap()),
    {
        let ghost pred = dock_pred(self@.nodes);
        let mru = self.mru();
        let mut k: usize = 0;
        proof {
            assert(mru@.skip(0) =~= mru@);
        }
        while k < mru.len()
            invariant
                k <= mru@.len(),
                mru@ == self@.mru,
                pred == dock_pred(self@.nodes),
                first_such(mru@, pred) == first_such(mru@.skip(k as int), pred),
            decreases mru@.len() - k,
        {
            let x = get(&mru, k);
            let ok = self.is_group(x) && !matches!(self.region(x), Region::Centre);
            if ok {
                proof {
                    assert(mru@.skip(k as int)[0] == x);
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
        None
    }

    /// `set_dock_visibility`: sets dock `d`'s visibility (LT-23). Hiding
    /// the dock that holds focus moves focus to the centre's most recent
    /// group in the focus history, else its first in reading order. It
    /// fails with `NoDock` for the centre.
    pub(crate) fn dock_visibility_op(&mut self, d: Region, v: Visibility) -> (r: Result<
        (),
        EditError,
    >)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(()) => {
                    let m = old(self)@;
                    let m1 = LayoutModel { dock_visibility: m.dock_visibility.insert(d, v), ..m };
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& d !is Centre
                    &&& final(self)@.dock_visibility[d] == v
                    &&& if v is Hidden && m.nodes[m.focus].region == d {
                        region_target(m, Region::Centre, final(self)@.focus) && focused_post(
                            m1,
                            final(self)@,
                            final(self)@.focus,
                        )
                    } else {
                        final(self)@ == m1
                    }
                },
                Err(e) => e is NoDock && d is Centre,
            },
    {
        let ghost m = self@;
        if matches!(d, Region::Centre) {
            return Err(EditError::NoDock);
        }
        let hides_focus = self.region(self.focus()).same(d) && matches!(v, Visibility::Hidden);
        let q = if hides_focus {
            if let Some(x) = self.mru_pick(Some(Region::Centre), None, false) {
                Some(x)
            } else {
                proof {
                    m.lemma_roots();
                }
                self.first_group(Region::Centre)
            }
        } else {
            None
        };
        self.set_dock_visibility(d, v);
        let ghost m1 = self@;
        proof {
            lemma_frame(m, m1);
        }
        if let Some(q) = q {
            self.finish(q, None, None, false);
            proof {
                lemma_marks_kept(m1, self@);
                lemma_links_kept(m1, self@, false);
            }
        } else {
            proof {
                lemma_wf_local(m, m1);
            }
        }
        Ok(())
    }

    /// `resize_dock`: changes dock `d`'s size by `delta`, clamped between
    /// the dock's minimum and its maximum (LT-23). It fails with `NoDock`
    /// for the centre.
    pub(crate) fn resize_dock_op(&mut self, d: Region, delta: i64) -> (r: Result<(), EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(()) => {
                    let m = old(self)@;
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& d !is Centre
                    &&& final(self)@ == (LayoutModel {
                        dock_size: m.dock_size.insert(
                            d,
                            clamp_dock(d, m.dock_size[d] as int, delta as int),
                        ),
                        ..m
                    })
                },
                Err(e) => e is NoDock && d is Centre,
            },
    {
        let ghost m = self@;
        let (lo, hi) = match d {
            Region::Centre => {
                return Err(EditError::NoDock);
            },
            Region::Bottom => (i64::from(DOCK_MIN_LINES), i64::from(DOCK_MAX_LINES)),
            _ => (i64::from(DOCK_MIN_EM), i64::from(DOCK_MAX_EM)),
        };
        let size = i64::from(self.dock_size(d));
        let new = if delta < lo - size {
            lo
        } else if delta > hi - size {
            hi
        } else {
            size + delta
        };
        // `new` lies between the dock's limits, so the conversion does not fall back.
        self.set_dock_size(d, u32::try_from(new).unwrap_or(DOCK_MIN_LINES));
        proof {
            lemma_frame(m, self@);
            lemma_wf_local(m, self@);
        }
        Ok(())
    }
}

/// Clearing marks in a well-formed arrangement leaves it well formed.
pub(crate) proof fn lemma_wf_marks(m: LayoutModel, m2: LayoutModel)
    requires
        m.wf(),
        m2 == (LayoutModel { info: m2.info, ..m }),
        info_kept(m, m2),
    ensures
        m2.wf(),
{
    reveal(LayoutModel::marks_wf);
    reveal(LayoutModel::links_wf);
    lemma_core_info(m, m2);
    assert forall|p: PanelId| #[trigger] m2.info.contains_key(p) implies m2.mark_ok(p) by {
        assert(m.info.dom().contains(p));
        assert(m.mark_ok(p));
        match m2.info[p].opened_by {
            None => {},
            Some((q, _)) => {
                assert(m2.info.dom().contains(q));
            },
        }
    }
    assert forall|l: Link| #[trigger] m2.links.contains(l) implies m2.link_ok(l) by {
        assert(m.link_ok(l));
        match l {
            Link::Target { from, to } => {
                assert(m2.info.dom().contains(from));
            },
            Link::Filter { from, to } => {
                assert(m2.info.dom().contains(from));
                assert(m2.info.dom().contains(to));
            },
        }
    }
    assert forall|i: int| 0 <= i < m2.mru.len() implies m2.is_group(#[trigger] m2.mru[i]) by {
        assert(m.is_group(m.mru[i]));
    }
}

/// After an edit that kept the trees and each panel's facts and group, and
/// then repaired the links with no group removed, the links are as they
/// were.
pub(crate) proof fn lemma_links_kept(m: LayoutModel, m2: LayoutModel, drop_thread: bool)
    requires
        m.links_wf(),
        m2.nodes == m.nodes,
        info_kept(m, m2),
        m2.links == repaired_links(m2, m.links, None, None, drop_thread),
    ensures
        m2.links == m.links,
{
    reveal(LayoutModel::links_wf);
    assert forall|l: Link| #[trigger] m.links.contains(l) implies m2.link_ok(l) by {
        assert(m.link_ok(l));
        match l {
            Link::Target { from, to } => {
                assert(m2.info.dom().contains(from));
            },
            Link::Filter { from, to } => {
                assert(m2.info.dom().contains(from));
                assert(m2.info.dom().contains(to));
            },
        }
    }
    lemma_repair_identity(m, m2, drop_thread);
}

/// Whether two lists of weights are the same.
pub(crate) fn same_weights(a: &Vec<u32>, b: &Vec<u32>) -> (r: bool)
    ensures
        r == (a@ == b@),
{
    if a.len() != b.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < a.len()
        invariant
            i <= a@.len(),
            a@.len() == b@.len(),
            forall|j: int| 0 <= j < i ==> a@[j] == b@[j],
        decreases a@.len() - i,
    {
        if get(a, i) != get(b, i) {
            return false;
        }
        i += 1;
    }
    proof {
        assert(a@ =~= b@);
    }
    true
}

/// A node given the kind it has leaves every node as it was.
pub(crate) proof fn lemma_with_kind_same(m: LayoutModel, n: NodeId)
    requires
        m.nodes.contains_key(n),
    ensures
        with_kind(m, n, m.nodes[n].kind) == m.nodes,
{
    assert(with_kind(m, n, m.nodes[n].kind) =~= m.nodes);
}

/// WF-3, WF-14: a tab group with a parent split is not its region's only
/// group.
pub(crate) proof fn lemma_other_group(m: LayoutModel, g: NodeId) -> (h: NodeId)
    requires
        m.core(),
        m.is_group(g),
        m.nodes[g].parent is Some,
    ensures
        m.is_group(h),
        h != g,
        m.nodes[h].region == m.nodes[g].region,
{
    let s = m.nodes[g].parent.unwrap();
    m.lemma_node(g);
    m.lemma_node(s);
    let i = if m.children(s)[0] == g {
        1int
    } else {
        0int
    };
    let c = m.children(s)[i];
    m.lemma_child(s, i);
    if m.is_collapsed(c) {
        c
    } else {
        lemma_expanded_below(m, c)
    }
}

/// WF-14: under a node that is not a collapsed group there is an expanded
/// tab group, in the node's region. It is the node itself or deeper.
pub(crate) proof fn lemma_expanded_below(m: LayoutModel, n: NodeId) -> (e: NodeId)
    requires
        m.core(),
        m.nodes.contains_key(n),
        !m.is_collapsed(n),
    ensures
        m.is_group(e),
        !m.is_collapsed(e),
        m.nodes[e].region == m.nodes[n].region,
        m.nodes[e].depth >= m.nodes[n].depth,
        m.nodes[e].depth == m.nodes[n].depth ==> e == n,
    decreases MAX_DEPTH - m.nodes[n].depth,
{
    m.lemma_node(n);
    if m.nodes[n].kind is TabGroup {
        n
    } else {
        let i = choose|i: int|
            0 <= i < m.children(n).len() && !m.is_collapsed(#[trigger] m.children(n)[i]);
        let c = m.children(n)[i];
        m.lemma_child(n, i);
        lemma_expanded_below(m, c)
    }
}

/// The weights `equalize` gives are at least `MIN_WEIGHT` each and sum to
/// `WEIGHT_TOTAL` (WF-5).
pub(crate) proof fn lemma_equal_weights(n: nat)
    requires
        2 <= n <= 20,
    ensures
        equal_weights(n).len() == n,
        forall|i: int| 0 <= i < n ==> #[trigger] equal_weights(n)[i] >= MIN_WEIGHT,
        wsum(equal_weights(n)) == WEIGHT_TOTAL,
{
    let e = equal_weights(n);
    let q = WEIGHT_TOTAL as int / n as int;
    let r = WEIGHT_TOTAL as int % n as int;
    assert(q >= 500 && q <= 5000 && 0 <= r < n) by (nonlinear_arith)
        requires
            2 <= n <= 20,
            q == 10_000int / n as int,
            r == 10_000int % n as int,
    ;
    assert(q * n + r == 10_000) by (nonlinear_arith)
        requires
            2 <= n <= 20,
            q == 10_000int / n as int,
            r == 10_000int % n as int,
    ;
    lemma_equal_prefix(n, n as int);
    assert(e.take(n as int) =~= e);
}

/// The sum of the first `k` equal weights.
proof fn lemma_equal_prefix(n: nat, k: int)
    requires
        2 <= n <= 20,
        0 <= k <= n,
    ensures
        wsum(equal_weights(n).take(k)) == k * (WEIGHT_TOTAL as int / n as int) + (if k
            < WEIGHT_TOTAL as int % n as int {
            k
        } else {
            WEIGHT_TOTAL as int % n as int
        }),
    decreases k,
{
    let e = equal_weights(n);
    let q = WEIGHT_TOTAL as int / n as int;
    let r = WEIGHT_TOTAL as int % n as int;
    assert(q >= 500 && q <= 5000 && 0 <= r < n) by (nonlinear_arith)
        requires
            2 <= n <= 20,
            q == 10_000int / n as int,
            r == 10_000int % n as int,
    ;
    if k == 0 {
        assert(e.take(0) =~= Seq::<u32>::empty());
    } else {
        lemma_equal_prefix(n, k - 1);
        lemma_wsum_take_step(e, k - 1);
        assert(k * q == (k - 1) * q + q) by (nonlinear_arith);
    }
}

} // verus!
