// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The keyboard edits (LT-38 to LT-42): the edits the default keymap's
//! `TabGroup` table names by a place relative to a tab group, such as its
//! region's previous group, the next group in reading order, the next tab,
//! or the nearest split along a direction.
//!
//! Each decides its target on the current arrangement and then runs one
//! edit of `local` or `moves` on it, so it keeps the well-formedness
//! conditions, leaves the workspace unchanged when it fails (LT-2) and
//! follows the undo rule (LT-36) as that edit does.
use super::arena::Arena;
#[cfg(verus_only)]
use super::edit::*;
#[cfg(verus_only)]
use super::geometry::*;
#[cfg(verus_only)]
use super::local::*;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::moves::*;
#[cfg(verus_only)]
use super::pick::*;
use super::relocate::dir_axis_exec;
#[cfg(verus_only)]
use super::relocate::*;
#[cfg(verus_only)]
use super::repair::*;
#[cfg(verus_only)]
use super::util::*;
use super::util::{get, index_of_node};
#[cfg(verus_only)]
use super::*;
use super::{Axis, ClosedPanel, Direction, EditError, Layout, NodeId, Region, Side, Visibility};
use vstd::prelude::*;

verus! {

/// `g` is the only tab group of its region.
pub open spec fn alone_in_region(m: LayoutModel, g: NodeId) -> bool {
    forall|x: NodeId| #[trigger] m.is_group(x) && m.nodes[x].region == m.nodes[g].region ==> x == g
}

/// The neighbour of `g` in the reading order `s` that `previous_group`
/// falls back to (LT-38): the group before `g`, or the one after it when
/// `g` is first.
pub open spec fn reading_neighbour(s: Seq<NodeId>, g: NodeId) -> NodeId {
    let i = s.index_of(g);
    if i > 0 {
        s[i - 1]
    } else {
        s[i + 1]
    }
}

/// `q` is the previous group of tab group `g` (LT-38): another tab group
/// of `g`'s region, the most recent one in the focus history, and when
/// none is there, the group before `g` in reading order, or the one after
/// it when `g` is first.
pub open spec fn previous_answer(m: LayoutModel, g: NodeId, q: NodeId) -> bool {
    let r = m.nodes[g].region;
    &&& m.is_group(q)
    &&& q != g
    &&& m.nodes[q].region == r
    &&& match first_such(m.mru, pick_pred(m.nodes, Some(r), Some(g), false)) {
        Some(x) => q == x,
        None => exists|s: Seq<NodeId>| #[trigger]
            is_reading_order(m, r, s) && s.len() >= 2 && q == reading_neighbour(s, g),
    }
}

/// Why `previous_group(g)` named no group (LT-38): `Alone` when `g` is its
/// region's only tab group, and otherwise `g` is not a live tab group
/// (LT-10).
pub open spec fn previous_err(m: LayoutModel, g: NodeId, e: EditError) -> bool {
    if m.is_group(g) {
        e is Alone && alone_in_region(m, g)
    } else {
        group_err(m, g, e)
    }
}

/// The group after `g` in the reading order `s`, or the one before it,
/// wrapping at the ends (LT-39).
pub open spec fn cycle_partner(s: Seq<NodeId>, g: NodeId, forward: bool) -> NodeId {
    let i = s.index_of(g);
    if forward {
        if i + 1 < s.len() {
            s[i + 1]
        } else {
            s[0]
        }
    } else if i > 0 {
        s[i - 1]
    } else {
        s[s.len() - 1]
    }
}

/// `q` is the group `focus_cycle(forward)` focuses (LT-39): another tab
/// group of the focused group's region, the one after the focused group in
/// reading order, or before it, wrapping at the ends. It is never a group
/// of another region (LT-15).
pub open spec fn cycle_answer(m: LayoutModel, forward: bool, q: NodeId) -> bool {
    let r = m.nodes[m.focus].region;
    &&& m.is_group(q)
    &&& q != m.focus
    &&& m.nodes[q].region == r
    &&& exists|s: Seq<NodeId>| #[trigger]
        is_reading_order(m, r, s) && s.len() >= 2 && q == cycle_partner(s, m.focus, forward)
}

/// The tab `activate_relative` makes active (LT-40): the one after the
/// active tab, or the one before it, wrapping at the ends.
pub open spec fn relative_tab(m: LayoutModel, g: NodeId, forward: bool) -> nat {
    let n = m.tabs(g).len();
    let a = m.nodes[g].kind->active;
    if forward {
        if a + 1 < n {
            a + 1
        } else {
            0
        }
    } else if a > 0 {
        (a - 1) as nat
    } else {
        (n - 1) as nat
    }
}

/// What making tab `index` of tab group `g` active does (LT-40), as
/// `activate` does it: only `g`'s active tab changes, and a zoom on another
/// group is cleared. No panel's record changes, nor its mark (LT-20, D99).
pub open spec fn activated(m: LayoutModel, m2: LayoutModel, g: NodeId, index: nat) -> bool {
    &&& m2.nodes == with_kind(m, g, with_active(m, g, index))
    &&& m2.info == m.info
    &&& m2.zoomed == (if m.zoomed == Some(g) {
        m.zoomed
    } else {
        None
    })
    &&& m2 == (LayoutModel { nodes: m2.nodes, zoomed: m2.zoomed, ..m })
}

/// The nodes above `n`, nearest first: its parent, its parent's parent and
/// so on to its region's root.
pub open spec fn ancestors(m: LayoutModel, n: NodeId) -> Seq<NodeId>
    decreases m.nodes[n].depth,
{
    match m.nodes[n].parent {
        Some(p) => if m.nodes[p].depth < m.nodes[n].depth {
            seq![p] + ancestors(m, p)
        } else {
            Seq::empty()
        },
        None => Seq::empty(),
    }
}

/// The splits that lay their children along `axis`, as a predicate.
pub open spec fn on_axis(m: LayoutModel, axis: Axis) -> spec_fn(NodeId) -> bool {
    |s: NodeId| m.nodes[s].kind->axis == axis
}

/// The child, on the way from `n` up to its region's root, of the nearest
/// ancestor split of `n` that lays its children along `axis` (LT-41); none
/// when no ancestor split does. The split is that child's parent. Other
/// modules read it through `lemma_axis_child` and
/// `lemma_axis_child_nearest`.
pub closed spec fn axis_child(m: LayoutModel, n: NodeId, axis: Axis) -> Option<NodeId>
    decreases m.nodes[n].depth,
{
    match m.nodes[n].parent {
        Some(p) => if m.nodes[p].depth < m.nodes[n].depth {
            if m.nodes[p].kind->axis == axis {
                Some(n)
            } else {
                axis_child(m, p, axis)
            }
        } else {
            None
        },
        None => None,
    }
}

/// Whether a step toward `dir` makes the group larger (LT-41): a step
/// right makes it wider and a step down taller; a step left makes it
/// narrower and a step up shorter.
pub open spec fn grows(dir: Direction) -> bool {
    dir is Right || dir is Down
}

/// The boundary `resize_toward` moves in the parent split of `c`, as the
/// child index `resize` takes (LT-41): the boundary after `c`, or the one
/// before it when `c` is the split's last child.
pub open spec fn toward_child(m: LayoutModel, c: NodeId) -> int {
    let s = m.nodes[c].parent.unwrap();
    let i = m.children(s).index_of(c);
    if i + 1 < m.children(s).len() {
        i
    } else {
        i - 1
    }
}

/// The weight `resize_toward` asks `resize` to move across that boundary
/// (LT-41), from the child after it to the child before it: `step` when
/// that makes `c` larger and the edit grows, or makes `c` smaller and the
/// edit shrinks, and `-step` otherwise.
pub open spec fn toward_delta(m: LayoutModel, c: NodeId, dir: Direction, step: u32) -> int {
    let s = m.nodes[c].parent.unwrap();
    let i = m.children(s).index_of(c);
    let last = !(i + 1 < m.children(s).len());
    if grows(dir) == last {
        -(step as int)
    } else {
        step as int
    }
}

/// The change `resize_toward` makes to the size of the dock that is region
/// `r` when no ancestor split lies along the direction (LT-41): 2 em for a
/// horizontal step in a side dock and one line for a vertical step in the
/// bottom dock, added when the step grows and taken away when it shrinks;
/// none in any other case.
pub open spec fn toward_dock(r: Region, dir: Direction) -> Option<int> {
    let horizontal = dir is Left || dir is Right;
    if (r is Left || r is Right) && horizontal {
        Some(
            if grows(dir) {
                2int
            } else {
                -2int
            },
        )
    } else if r is Bottom && !horizontal {
        Some(
            if grows(dir) {
                1int
            } else {
                -1int
            },
        )
    } else {
        None
    }
}

/// The arrangement after `resize(split, child, delta)` (LT-7): `delta`
/// weight, clamped so that both keep the minimum, moves from child
/// `child + 1` of `split` to child `child`, and nothing else changes.
pub open spec fn resize_result(
    m: LayoutModel,
    split: NodeId,
    child: int,
    delta: int,
) -> LayoutModel {
    let ws = m.weights(split);
    let d = clamp_delta(delta, ws[child] as int, ws[child + 1] as int);
    LayoutModel {
        nodes: with_kind(
            m,
            split,
            with_weights(
                m,
                split,
                ws.update(child, (ws[child] + d) as u32).update(
                    child + 1,
                    (ws[child + 1] - d) as u32,
                ),
            ),
        ),
        ..m
    }
}

/// The arrangement after `resize_dock(d, delta)` (LT-23): dock `d`'s size
/// moves by `delta`, clamped between the dock's minimum and its maximum,
/// and nothing else changes.
pub open spec fn dock_result(m: LayoutModel, d: Region, delta: int) -> LayoutModel {
    LayoutModel {
        dock_size: m.dock_size.insert(d, clamp_dock(d, m.dock_size[d] as int, delta)),
        ..m
    }
}

/// What `resize_toward(g, dir, step)` does (LT-41). When an ancestor split
/// of `g` lies along `dir`'s axis, the nearest one is resized as `resize`
/// does (LT-7), by `step` across the boundary [`toward_child`] names, and
/// consecutive resizes of one split share an undo entry (LT-36); a step
/// that the clamp leaves with nothing to move changes nothing, as for
/// `resize` (L1-17). Otherwise the dock that holds `g` is resized as
/// `resize_dock` does (LT-23), which pushes nothing.
pub open spec fn toward_post(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    g: NodeId,
    dir: Direction,
    step: u32,
) -> bool {
    let m = w.now;
    match axis_child(m, g, dir_axis(dir).0) {
        Some(c) => {
            let s = m.nodes[c].parent.unwrap();
            &&& w2.now == resize_result(m, s, toward_child(m, c), toward_delta(m, c, dir, step))
            &&& w2 == (if w2.now == m {
                w
            } else {
                resized(w, w2.now, s)
            })
        },
        None => match toward_dock(m.nodes[g].region, dir) {
            Some(delta) => w2.now == dock_result(m, m.nodes[g].region, delta) && w2 == replaced(
                w,
                w2.now,
            ),
            None => false,
        },
    }
}

/// Why `resize_toward(g, dir, step)` was refused (LT-41): `NoSplit` when
/// no ancestor split of `g` lies along `dir`'s axis and `g` is not in a
/// dock that the step resizes, and otherwise `g` is not a live tab group
/// (LT-10).
pub open spec fn toward_err(m: LayoutModel, g: NodeId, dir: Direction, e: EditError) -> bool {
    if m.is_group(g) {
        e is NoSplit && axis_child(m, g, dir_axis(dir).0) is None && toward_dock(
            m.nodes[g].region,
            dir,
        ) is None
    } else {
        group_err(m, g, e)
    }
}

/// The visibility `toggle_dock` gives a dock (LT-42): shown when it was
/// hidden, and hidden otherwise.
pub open spec fn toggled(v: Visibility) -> Visibility {
    if v is Hidden {
        Visibility::Shown
    } else {
        Visibility::Hidden
    }
}

/// The visibility `toggle_dock_auto_hide` gives a dock (LT-42): shown when
/// it was auto-hide, and auto-hide otherwise.
pub open spec fn auto_hide_toggled(v: Visibility) -> Visibility {
    if v is AutoHide {
        Visibility::Shown
    } else {
        Visibility::AutoHide
    }
}

/// What `set_dock_visibility(d, v)` does (LT-23): only `d`'s visibility
/// changes, except that hiding the dock that holds focus moves focus to
/// the centre's most recent group in the focus history, else its first in
/// reading order.
pub open spec fn visibility_set(m: LayoutModel, m2: LayoutModel, d: Region, v: Visibility) -> bool {
    let m1 = LayoutModel { dock_visibility: m.dock_visibility.insert(d, v), ..m };
    if v is Hidden && m.nodes[m.focus].region == d {
        region_target(m, Region::Centre, m2.focus) && focused_post(m1, m2, m2.focus)
    } else {
        m2 == m1
    }
}

impl Arena {
    /// `previous_group`: the previous group of tab group `g` (LT-38).
    pub(crate) fn previous_group_op(&self, g: NodeId) -> (r: Result<NodeId, EditError>)
        requires
            self@.core(),
        ensures
            match r {
                Ok(q) => self@.is_group(g) && previous_answer(self@, g, q),
                Err(e) => previous_err(self@, g, e),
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
        if let Some(x) = self.mru_pick(Some(region), Some(g), false) {
            return Ok(x);
        }
        let order = self.reading_order(region);
        let Some(i) = index_of_node(&order, g) else {
            // The order lists every tab group of the region, `g` among them.
            return Err(EditError::Alone);
        };
        if order.len() < 2 {
            proof {
                assert forall|x: NodeId| #[trigger]
                    m.is_group(x) && m.nodes[x].region == m.nodes[g].region implies x == g by {
                    assert(order@.contains(x));
                }
            }
            return Err(EditError::Alone);
        }
        let h = if i > 0 {
            get(&order, i - 1)
        } else {
            get(&order, i + 1)
        };
        proof {
            assert(order@.contains(h));
        }
        Ok(h)
    }

    /// `merge_previous`: merges `g` into its previous group (LT-38), as
    /// `merge` does (LT-26).
    pub(crate) fn merge_previous_op(&mut self, g: NodeId) -> (r: Result<(), EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(()) => {
                    let m = old(self)@;
                    let into = final(self)@.focus;
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& m.is_group(g)
                    &&& previous_answer(m, g, into)
                    &&& merge_post(m, final(self)@, g, into)
                },
                Err(e) => previous_err(old(self)@, g, e),
            },
    {
        let into = match self.previous_group_op(g) {
            Ok(q) => q,
            Err(e) => {
                return Err(e);
            },
        };
        // The previous group is another tab group of `g`'s region, so the
        // merge is not refused.
        self.merge_op(g, into)
    }

    /// `focus_previous`: focuses the previous group of the focused group
    /// (LT-38).
    pub(crate) fn focus_previous_op(&mut self) -> (r: Result<(), EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(()) => {
                    let m = old(self)@;
                    let q = final(self)@.focus;
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& previous_answer(m, m.focus, q)
                    &&& focused_post(m, final(self)@, q)
                },
                Err(e) => e is Alone && alone_in_region(old(self)@, old(self)@.focus),
            },
    {
        let f = self.focus();
        let q = match self.previous_group_op(f) {
            Ok(q) => q,
            Err(e) => {
                return Err(e);
            },
        };
        // The previous group is a live tab group, so the focus is not
        // refused.
        self.focus_group_op(q)
    }

    /// `focus_cycle`: focuses the group after the focused one in its
    /// region's reading order, or the one before it, wrapping at the ends
    /// (LT-39). It answers whether focus moved: it does not when the
    /// region has one group, and then nothing changes.
    pub(crate) fn focus_cycle_op(&mut self, forward: bool) -> (moved: bool)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.wf(),
            if moved {
                cycle_answer(old(self)@, forward, final(self)@.focus) && focused_post(
                    old(self)@,
                    final(self)@,
                    final(self)@.focus,
                )
            } else {
                final(self)@ == old(self)@ && alone_in_region(old(self)@, old(self)@.focus)
            },
    {
        let ghost m = self@;
        let f = self.focus();
        let region = self.region(f);
        let order = self.reading_order(region);
        let Some(i) = index_of_node(&order, f) else {
            // The order lists every tab group of the region, the focused
            // one among them.
            return false;
        };
        if order.len() < 2 {
            proof {
                assert forall|x: NodeId| #[trigger]
                    m.is_group(x) && m.nodes[x].region == m.nodes[f].region implies x == f by {
                    assert(order@.contains(x));
                }
            }
            return false;
        }
        let q = if forward {
            if i + 1 < order.len() {
                get(&order, i + 1)
            } else {
                get(&order, 0)
            }
        } else if i > 0 {
            get(&order, i - 1)
        } else {
            get(&order, order.len() - 1)
        };
        proof {
            assert(order@.contains(q));
        }
        self.finish(q, None, None, false);
        proof {
            lemma_marks_kept(m, self@);
            lemma_links_kept(m, self@, false);
        }
        true
    }

    /// `activate_relative`: makes the tab after the active tab of `g`
    /// active, or the one before it, wrapping at the ends (LT-40), as
    /// `activate` does.
    pub(crate) fn activate_relative_op(&mut self, g: NodeId, forward: bool) -> (r: Result<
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
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& m.is_group(g)
                    &&& activated(m, final(self)@, g, relative_tab(m, g, forward))
                    &&& final(self)@.info.dom() == m.info.dom()
                },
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
        proof {
            m.lemma_node(g);
        }
        let count = self.tab_count(g);
        let active = self.active(g);
        let index = if forward {
            if active + 1 < count {
                active + 1
            } else {
                0
            }
        } else if active > 0 {
            active - 1
        } else {
            count - 1
        };
        // The index is a tab of `g`, so the activation is not refused.
        self.activate_op(g, index)
    }

    /// The child, on the way from `n` up to its region's root, of the
    /// nearest ancestor split of `n` along `axis` (LT-41).
    fn axis_child(&self, n: NodeId, axis: Axis) -> (r: Option<NodeId>)
        requires
            self@.core(),
            self@.nodes.contains_key(n),
        ensures
            r == axis_child(self@, n, axis),
        decreases self@.nodes[n].depth,
    {
        proof {
            self@.lemma_node(n);
        }
        match self.parent(n) {
            None => None,
            Some(p) => if self.axis(p).same(axis) {
                Some(n)
            } else {
                self.axis_child(p, axis)
            },
        }
    }

    /// `resize_toward`: resizes the nearest ancestor split of `g` along
    /// `dir`'s axis by `step`, or the dock that holds `g` when there is
    /// none (LT-41). It answers the split it resized, or nothing when it
    /// resized the dock.
    pub(crate) fn resize_toward_op(&mut self, g: NodeId, dir: Direction, step: u32) -> (r: Result<
        Option<NodeId>,
        EditError,
    >)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(out) => {
                    let m = old(self)@;
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& m.is_group(g)
                    &&& match axis_child(m, g, dir_axis(dir).0) {
                        Some(c) => out == m.nodes[c].parent && out is Some && final(self)@
                            == resize_result(
                            m,
                            m.nodes[c].parent.unwrap(),
                            toward_child(m, c),
                            toward_delta(m, c, dir, step),
                        ),
                        None => out is None && toward_dock(m.nodes[g].region, dir) is Some
                            && final(self)@ == dock_result(
                            m,
                            m.nodes[g].region,
                            toward_dock(m.nodes[g].region, dir).unwrap(),
                        ),
                    }
                },
                Err(e) => toward_err(old(self)@, g, dir, e),
            },
    {
        let ghost m = self@;
        match self.check_group(g) {
            Ok(()) => {},
            Err(e) => {
                return Err(e);
            },
        }
        let (axis, side) = dir_axis_exec(dir);
        let grows = matches!(side, Side::After);
        proof {
            lemma_axis_child(m, g, axis);
        }
        if let Some(c) = self.axis_child(g, axis) {
            let Some(s) = self.parent(c) else {
                // The child of an ancestor split has that split as its parent.
                return Err(EditError::NoSplit);
            };
            proof {
                m.lemma_node(s);
            }
            let ch = self.children(s);
            // The split lists `c`, so the search does not fall back.
            let i = index_of_node(&ch, c).unwrap_or(0);
            let last = i + 1 >= ch.len();
            let child = if last {
                i - 1
            } else {
                i
            };
            let amount = i64::from(step);
            let delta = if grows == last {
                -amount
            } else {
                amount
            };
            // Both children exist, so the resize is not refused.
            if let Err(e) = self.resize_op(s, child, delta) {
                Err(e)
            } else {
                Ok(Some(s))
            }
        } else {
            let region = self.region(g);
            let horizontal = matches!(axis, Axis::Horizontal);
            let side_dock = matches!(region, Region::Left | Region::Right);
            let amount: i64 = if side_dock && horizontal {
                2
            } else if matches!(region, Region::Bottom) && !horizontal {
                1
            } else {
                return Err(EditError::NoSplit);
            };
            let delta = if grows {
                amount
            } else {
                -amount
            };
            // The region is a dock, so the resize is not refused.
            if let Err(e) = self.resize_dock_op(region, delta) {
                Err(e)
            } else {
                Ok(None)
            }
        }
    }

    /// `toggle_dock` and `toggle_dock_auto_hide`: sets dock `d`'s
    /// visibility to the other state of the toggle (LT-42), as
    /// `set_dock_visibility` does (LT-23).
    pub(crate) fn toggle_dock_op(&mut self, d: Region, auto_hide: bool) -> (r: Result<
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
                    let v = if auto_hide {
                        auto_hide_toggled(m.dock_visibility[d])
                    } else {
                        toggled(m.dock_visibility[d])
                    };
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& d !is Centre
                    &&& visibility_set(m, final(self)@, d, v)
                },
                Err(e) => e is NoDock && d is Centre,
            },
    {
        if matches!(d, Region::Centre) {
            return Err(EditError::NoDock);
        }
        let v = match (self.dock_visibility(d), auto_hide) {
            (Visibility::AutoHide, true) | (Visibility::Hidden, false) => Visibility::Shown,
            (Visibility::Shown | Visibility::Hidden, true) => Visibility::AutoHide,
            (Visibility::Shown | Visibility::AutoHide, false) => Visibility::Hidden,
        };
        self.dock_visibility_op(d, v)
    }
}

impl Layout {
    /// The previous group of tab group `g` (LT-38): the most recent other
    /// tab group of `g`'s region in the focus history, else the group
    /// before `g` in reading order, else the one after it. Nothing changes.
    ///
    /// # Errors
    ///
    /// `Stale` or `NotTabGroup` when `g` is not a live tab group (LT-10),
    /// and `Alone` when `g` is its region's only group.
    pub fn previous_group(&self, g: NodeId) -> (r: Result<NodeId, EditError>)
        ensures
            match r {
                Ok(q) => self@.now.is_group(g) && previous_answer(self@.now, g, q),
                Err(e) => previous_err(self@.now, g, e),
            },
    {
        proof {
            use_type_invariant(self);
        }
        self.arena.previous_group_op(g)
    }

    /// Merges tab group `g` into its previous group (LT-38): what
    /// [`Layout::merge`] does with [`Layout::previous_group`]'s answer, so
    /// `g`'s panels join that group after its active tab, `g` is removed
    /// and that group is focused (LT-26).
    ///
    /// # Errors
    ///
    /// `Stale` or `NotTabGroup` when `g` is not a live tab group (LT-10),
    /// and `Alone` when `g` is its region's only group. The workspace is
    /// unchanged (LT-2).
    pub fn merge_previous(&mut self, g: NodeId) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    let m = old(self)@.now;
                    let into = final(self)@.now.focus;
                    &&& m.is_group(g)
                    &&& previous_answer(m, g, into)
                    &&& merge_post(m, final(self)@.now, g, into)
                    &&& final(self)@ == pushed(old(self)@, final(self)@.now, 0, Seq::empty())
                },
                Err(e) => final(self)@ == old(self)@ && previous_err(old(self)@.now, g, e),
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        if let Err(e) = arena.merge_previous_op(g) {
            Err(e)
        } else {
            let closed: Vec<ClosedPanel> = Vec::new();
            self.commit(arena, self.next_panel, true, true, None, &closed);
            Ok(())
        }
    }

    /// Focuses the previous group of the focused group (LT-38): what
    /// [`Layout::focus_group`] does with [`Layout::previous_group`]'s
    /// answer for the focused group. It pushes nothing onto the undo stack
    /// (LT-36).
    ///
    /// # Errors
    ///
    /// `Alone` when the focused group is its region's only group. The
    /// workspace is unchanged (LT-2).
    pub fn focus_previous(&mut self) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    let m = old(self)@.now;
                    let q = final(self)@.now.focus;
                    &&& previous_answer(m, m.focus, q)
                    &&& focused_post(m, final(self)@.now, q)
                    &&& final(self)@ == replaced(old(self)@, final(self)@.now)
                },
                Err(e) => final(self)@ == old(self)@ && e is Alone && alone_in_region(
                    old(self)@.now,
                    old(self)@.now.focus,
                ),
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        if let Err(e) = arena.focus_previous_op() {
            Err(e)
        } else {
            let closed: Vec<ClosedPanel> = Vec::new();
            self.commit(arena, self.next_panel, false, false, None, &closed);
            Ok(())
        }
    }

    /// Focuses the group after the focused one in its region's reading
    /// order, or with `forward` unset the one before it, wrapping at the
    /// ends (LT-39). It never focuses a group of another region (LT-15),
    /// and when the region has one group the workspace is unchanged. It
    /// pushes nothing onto the undo stack (LT-36).
    ///
    /// # Errors
    ///
    /// None: the edit is never refused.
    #[expect(
        clippy::unnecessary_wraps,
        reason = "the layout API contract fixes this return type"
    )]
    pub fn focus_cycle(&mut self, forward: bool) -> (r: Result<(), EditError>)
        ensures
            r is Ok,
            if alone_in_region(old(self)@.now, old(self)@.now.focus) {
                final(self)@ == old(self)@
            } else {
                let m = old(self)@.now;
                let q = final(self)@.now.focus;
                &&& cycle_answer(m, forward, q)
                &&& focused_post(m, final(self)@.now, q)
                &&& final(self)@ == replaced(old(self)@, final(self)@.now)
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        if arena.focus_cycle_op(forward) {
            let closed: Vec<ClosedPanel> = Vec::new();
            self.commit(arena, self.next_panel, false, false, None, &closed);
        }
        Ok(())
    }

    /// Makes the tab after the active tab of `g` active, or with `forward`
    /// unset the one before it, wrapping at the ends (LT-40): what
    /// [`Layout::activate`] does with that tab's index. It pushes nothing
    /// onto the undo stack (LT-36).
    ///
    /// # Errors
    ///
    /// `Stale` or `NotTabGroup` when `g` is not a live tab group (LT-10).
    /// The workspace is unchanged (LT-2).
    pub fn activate_relative(&mut self, g: NodeId, forward: bool) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    let m = old(self)@.now;
                    &&& m.is_group(g)
                    &&& activated(m, final(self)@.now, g, relative_tab(m, g, forward))
                    &&& final(self)@ == replaced(old(self)@, final(self)@.now)
                },
                Err(e) => final(self)@ == old(self)@ && group_err(old(self)@.now, g, e),
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        if let Err(e) = arena.activate_relative_op(g, forward) {
            Err(e)
        } else {
            let closed: Vec<ClosedPanel> = Vec::new();
            self.commit(arena, self.next_panel, false, false, None, &closed);
            Ok(())
        }
    }

    /// Resizes the nearest ancestor split of tab group `g` that lies along
    /// `dir`'s axis, by `step` weight, as [`Layout::resize`] does (LT-41,
    /// LT-7). A step right or down makes the split's child that holds `g`
    /// larger and a step left or up makes it smaller: the weight moves
    /// across the boundary after that child, or before it when it is the
    /// split's last child. When no ancestor split lies along the axis, a
    /// horizontal step in a side dock changes the dock's size by 2 em and
    /// a vertical step in the bottom dock by one line, as
    /// [`Layout::resize_dock`] does (LT-23).
    ///
    /// # Errors
    ///
    /// `Stale` or `NotTabGroup` when `g` is not a live tab group (LT-10),
    /// and `NoSplit` when there is neither such a split nor such a dock.
    /// The workspace is unchanged (LT-2).
    pub fn resize_toward(&mut self, g: NodeId, dir: Direction, step: u32) -> (r: Result<
        (),
        EditError,
    >)
        ensures
            match r {
                Ok(()) => old(self)@.now.is_group(g) && toward_post(
                    old(self)@,
                    final(self)@,
                    g,
                    dir,
                    step,
                ),
                Err(e) => final(self)@ == old(self)@ && toward_err(old(self)@.now, g, dir, e),
            },
            // L1-17, in literal terms: a step of nothing across a split
            // leaves the workspace as it was.
            r is Ok && step == 0 && axis_child(old(self)@.now, g, dir_axis(dir).0) is Some
                ==> final(self)@ == old(self)@,
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        match arena.resize_toward_op(g, dir, step) {
            Err(e) => Err(e),
            Ok(Some(split)) => {
                proof {
                    let m = self@.now;
                    lemma_axis_child(m, g, dir_axis(dir).0);
                    m.lemma_node(split);
                    if step == 0 {
                        let ws = m.weights(split);
                        let i = toward_child(m, axis_child(m, g, dir_axis(dir).0).unwrap());
                        assert(ws[i] >= MIN_WEIGHT && ws[i + 1] >= MIN_WEIGHT);
                        assert(arena@.weights(split) =~= ws);
                    }
                }
                self.commit_resized(arena, split);
                Ok(())
            },
            Ok(None) => {
                let closed: Vec<ClosedPanel> = Vec::new();
                self.commit(arena, self.next_panel, false, false, None, &closed);
                Ok(())
            },
        }
    }

    /// Shows dock `d` when it is hidden and hides it otherwise (LT-42),
    /// as [`Layout::set_dock_visibility`] does (LT-23): hiding the dock
    /// that holds focus moves focus to the centre.
    ///
    /// # Errors
    ///
    /// `NoDock` when `d` is the centre. The workspace is unchanged (LT-2).
    pub fn toggle_dock(&mut self, d: Region) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    let m = old(self)@.now;
                    &&& d !is Centre
                    &&& visibility_set(m, final(self)@.now, d, toggled(m.dock_visibility[d]))
                    &&& final(self)@ == pushed(old(self)@, final(self)@.now, 0, Seq::empty())
                },
                Err(e) => final(self)@ == old(self)@ && e is NoDock && d is Centre,
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        if let Err(e) = arena.toggle_dock_op(d, false) {
            Err(e)
        } else {
            let closed: Vec<ClosedPanel> = Vec::new();
            self.commit(arena, self.next_panel, true, true, None, &closed);
            Ok(())
        }
    }

    /// Sets dock `d` to auto-hide when it is not, and to shown when it is
    /// (LT-42), as [`Layout::set_dock_visibility`] does (LT-23).
    ///
    /// # Errors
    ///
    /// `NoDock` when `d` is the centre. The workspace is unchanged (LT-2).
    pub fn toggle_dock_auto_hide(&mut self, d: Region) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    let m = old(self)@.now;
                    &&& d !is Centre
                    &&& visibility_set(
                        m,
                        final(self)@.now,
                        d,
                        auto_hide_toggled(m.dock_visibility[d]),
                    )
                    &&& final(self)@ == pushed(old(self)@, final(self)@.now, 0, Seq::empty())
                },
                Err(e) => final(self)@ == old(self)@ && e is NoDock && d is Centre,
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        if let Err(e) = arena.toggle_dock_op(d, true) {
            Err(e)
        } else {
            let closed: Vec<ClosedPanel> = Vec::new();
            self.commit(arena, self.next_panel, true, true, None, &closed);
            Ok(())
        }
    }
}

/// What the nearest ancestor split of `n` along `axis` is, when there is
/// one: a live split of `n`'s region that lists the child on the way from
/// `n`.
pub(crate) proof fn lemma_axis_child(m: LayoutModel, n: NodeId, axis: Axis)
    requires
        m.core(),
        m.nodes.contains_key(n),
    ensures
        axis_child(m, n, axis) matches Some(c) ==> {
            let s = m.nodes[c].parent;
            &&& m.nodes.contains_key(c)
            &&& s is Some
            &&& m.is_split(s.unwrap())
            &&& m.nodes[s.unwrap()].kind->axis == axis
            &&& m.nodes[s.unwrap()].region == m.nodes[n].region
            &&& m.children(s.unwrap()).contains(c)
        },
    decreases m.nodes[n].depth,
{
    m.lemma_node(n);
    if let Some(p) = m.nodes[n].parent {
        if m.nodes[p].kind->axis != axis {
            lemma_axis_child(m, p, axis);
        }
    }
}

/// The split [`axis_child`] finds is the first of `n`'s ancestors, nearest
/// first, that lies along `axis`.
pub(crate) proof fn lemma_axis_child_nearest(m: LayoutModel, n: NodeId, axis: Axis)
    requires
        m.core(),
        m.nodes.contains_key(n),
    ensures
        first_such(ancestors(m, n), on_axis(m, axis)) == (match axis_child(m, n, axis) {
            Some(c) => m.nodes[c].parent,
            None => None,
        }),
    decreases m.nodes[n].depth,
{
    m.lemma_node(n);
    if let Some(p) = m.nodes[n].parent {
        let a = ancestors(m, n);
        assert(a.drop_first() =~= ancestors(m, p));
        if m.nodes[p].kind->axis != axis {
            lemma_axis_child_nearest(m, p, axis);
        }
    }
}

} // verus!
