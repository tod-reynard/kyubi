// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The private edits of the arena. Each takes an arrangement whose core is
//! well formed ([`LayoutModel::core`]) to another, and says how the model
//! changed. The public edits combine them and then repair links, marks,
//! focus and the focus history (`repair`).
//!
//! This is where WF-1 to WF-7, WF-10 and WF-14 are shown to survive every
//! change to a tree (LT-1): each edit has a lemma that takes the old model
//! and the new one, written out, and proves the new one's core.
use super::arena::Arena;
#[cfg(verus_only)]
use super::frame::*;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::util::*;
use super::util::{get, index_of_node, index_of_panel, one, vec_insert, vec_remove, vec_set};
#[cfg(verus_only)]
use super::*;
use super::{
    Axis, EditError, MAX_CHILDREN, MAX_DEPTH, MIN_WEIGHT, NodeId, PanelFacts, PanelId, Region,
    Side, WEIGHT_TOTAL,
};
use vstd::prelude::*;

verus! {

/// The active index of a tab group after the tab at `i` is removed: the tab
/// before it when it was active, or the one after it when it was first, and
/// otherwise the tab that was active (LT-4).
pub open spec fn active_after_remove(active: nat, i: nat) -> nat {
    if i <= active && active > 0 {
        (active - 1) as nat
    } else {
        active
    }
}

/// A tab group that holds the single panel `p`, active and expanded.
pub open spec fn tabs_of_one(p: PanelId) -> KindModel {
    KindModel::TabGroup { panels: seq![p], active: 0, collapsed: false }
}

/// The nodes after `g` is wrapped in the new split `s2` with the new group
/// `h`, before `g`'s old parent is told.
pub open spec fn wrap_nodes(
    m: LayoutModel,
    g: NodeId,
    s2: NodeId,
    h: NodeId,
    axis: Axis,
    first: bool,
    p: PanelId,
) -> IMap<NodeId, NodeModel> {
    m.nodes.insert(
        h,
        NodeModel {
            parent: Some(s2),
            region: m.nodes[g].region,
            depth: m.nodes[g].depth + 1,
            kind: tabs_of_one(p),
        },
    ).insert(
        s2,
        NodeModel {
            parent: m.nodes[g].parent,
            region: m.nodes[g].region,
            depth: m.nodes[g].depth,
            kind: KindModel::Split {
                axis,
                children: if first {
                    seq![h, g]
                } else {
                    seq![g, h]
                },
                weights: seq![5000u32, 5000u32],
            },
        },
    ).insert(g, NodeModel { parent: Some(s2), depth: m.nodes[g].depth + 1, ..m.nodes[g] })
}

/// What making the new group `h`, holding the fresh panel `p`, beside tab
/// group `target` does: `h` is `target`'s sibling in `target`'s region, the
/// panel set grows by `p`, every other tab group is as it was, and nothing
/// outside that region changes (LT-3, LT-15).
pub open spec fn beside_post(
    m: LayoutModel,
    m2: LayoutModel,
    target: NodeId,
    h: NodeId,
    p: PanelId,
    facts: PanelFacts,
) -> bool {
    &&& !m.nodes.contains_key(h)
    &&& m2.is_group(h)
    &&& m2.nodes[h].kind == tabs_of_one(p)
    &&& m2.nodes[h].region == m.nodes[target].region
    &&& m2.nodes[h].parent is Some
    &&& m2.nodes[h].parent == m2.nodes[target].parent
    &&& m2.info == m.info.insert(p, PanelInfoModel { facts, opened_by: None, group: h })
    &&& forall|g: NodeId| #[trigger]
        m.is_group(g) ==> m2.is_group(g) && m2.nodes[g].kind == m.nodes[g].kind
            && m2.nodes[g].region == m.nodes[g].region
    &&& forall|n: NodeId| #[trigger] m2.is_group(n) ==> n == h || m.is_group(n)
    &&& same_outside(m, m2, m.nodes[target].region)
    &&& m2.roots.contains_key(m.nodes[target].region)
    &&& same_rest(m, m2)
}

/// LT-3, LT-5: `split`'s rules allow a new tab group beside tab group
/// `target` along `axis`. When `target`'s parent is a split on `axis` with
/// room for another child, half of `target`'s weight must reach
/// `MIN_WEIGHT`; otherwise `target` is wrapped in a new split, which must
/// not put a tab group below `MAX_DEPTH` splits.
pub open spec fn split_fits(m: LayoutModel, target: NodeId, axis: Axis) -> bool {
    let s = m.nodes[target].parent.unwrap();
    if m.nodes[target].parent is Some && m.nodes[s].kind->axis == axis && m.children(s).len()
        < MAX_CHILDREN {
        m.weights(s)[m.children(s).index_of(target)] as int / 2 >= MIN_WEIGHT as int
    } else {
        m.nodes[target].depth < MAX_DEPTH
    }
}

/// The parent of tab group `target` is a split on `axis` with room for
/// another child, so a new group beside `target` joins that split.
pub open spec fn joins_parent(m: LayoutModel, target: NodeId, axis: Axis) -> bool {
    let s = m.nodes[target].parent.unwrap();
    m.nodes[target].parent is Some && m.nodes[s].kind->axis == axis && m.children(s).len()
        < MAX_CHILDREN
}

/// LT-3: why a new tab group beside `target` along `axis` was refused.
/// `TooSmall` when it would join `target`'s parent and half of `target`'s
/// weight is below `MIN_WEIGHT`, `DepthLimit` when it would wrap `target`
/// in a new split below `MAX_DEPTH`, and `Full`, the arena's capacity,
/// only when `split`'s rules allow the group ([`split_fits`]).
pub open spec fn beside_err(m: LayoutModel, target: NodeId, axis: Axis, e: EditError) -> bool {
    if split_fits(m, target, axis) {
        e is Full
    } else if joins_parent(m, target, axis) {
        e is TooSmall
    } else {
        e is DepthLimit
    }
}

/// LT-3: what a new tab group beside `target` leaves of the splits. Every
/// split but `target`'s parent is as it was, and the only split that can
/// join is the one that then holds `target` and the new group.
pub open spec fn beside_frame(m: LayoutModel, m2: LayoutModel, target: NodeId) -> bool {
    &&& forall|x: NodeId| #[trigger]
        m.is_split(x) && m.nodes[target].parent != Some(x) ==> m2.nodes.contains_key(x)
            && m2.nodes[x] == m.nodes[x]
    &&& forall|x: NodeId| #[trigger]
        m2.is_split(x) ==> m.is_split(x) || m2.nodes[target].parent == Some(x)
}

/// LT-3, LT-5: the tab group `h` stands beside tab group `target`: they are
/// neighbours among the children of a split that lies along `axis`, with
/// `h` before `target` for `Side::Before` and after it for `Side::After`.
pub open spec fn placed_beside(
    m2: LayoutModel,
    target: NodeId,
    h: NodeId,
    axis: Axis,
    side: Side,
) -> bool {
    let s = m2.nodes[target].parent.unwrap();
    let ch = m2.children(s);
    let t = ch.index_of(target);
    let k = if side is Before {
        t - 1
    } else {
        t + 1
    };
    &&& m2.nodes[target].parent is Some
    &&& m2.nodes[h].parent == Some(s)
    &&& m2.is_split(s)
    &&& m2.nodes[s].kind->axis == axis
    &&& 0 <= t < ch.len()
    &&& ch[t] == target
    &&& 0 <= k < ch.len()
    &&& ch[k] == h
}

impl Arena {
    /// Replaces the weights of split `s` (LT-7).
    pub(crate) fn set_weights(&mut self, s: NodeId, weights: Vec<u32>)
        requires
            old(self).repr_ok(),
            old(self)@.core(),
            old(self)@.is_split(s),
            weights@.len() == old(self)@.children(s).len(),
            forall|i: int| 0 <= i < weights@.len() ==> #[trigger] weights@[i] >= MIN_WEIGHT,
            wsum(weights@) == WEIGHT_TOTAL,
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.core(),
            final(self)@ == (LayoutModel {
                nodes: old(self)@.nodes.insert(
                    s,
                    NodeModel {
                        kind: KindModel::Split {
                            axis: old(self)@.nodes[s].kind->axis,
                            children: old(self)@.children(s),
                            weights: weights@,
                        },
                        ..old(self)@.nodes[s]
                    },
                ),
                ..old(self)@
            }),
    {
        let children = self.children(s);
        self.set_children(s, children, weights);
        proof {
            lemma_split_data(old(self)@, self@, s, old(self)@.nodes[s].kind->axis, weights@);
        }
    }

    /// Changes the axis of split `s`, keeping its children and weights
    /// (LT-33).
    pub(crate) fn flip(&mut self, s: NodeId)
        requires
            old(self).repr_ok(),
            old(self)@.core(),
            old(self)@.is_split(s),
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.core(),
            final(self)@ == (LayoutModel {
                nodes: old(self)@.nodes.insert(
                    s,
                    NodeModel {
                        kind: KindModel::Split {
                            axis: match old(self)@.nodes[s].kind->axis {
                                Axis::Horizontal => Axis::Vertical,
                                Axis::Vertical => Axis::Horizontal,
                            },
                            children: old(self)@.children(s),
                            weights: old(self)@.weights(s),
                        },
                        ..old(self)@.nodes[s]
                    },
                ),
                ..old(self)@
            }),
    {
        let axis = match self.axis(s) {
            Axis::Horizontal => Axis::Vertical,
            Axis::Vertical => Axis::Horizontal,
        };
        proof {
            old(self)@.lemma_node(s);
        }
        self.set_axis(s, axis);
        proof {
            lemma_split_data(old(self)@, self@, s, axis, old(self)@.weights(s));
        }
    }

    /// Makes tab `active` of group `g` the active one.
    pub(crate) fn activate(&mut self, g: NodeId, active: usize)
        requires
            old(self).repr_ok(),
            old(self)@.core(),
            old(self)@.is_group(g),
            active < old(self)@.tabs(g).len(),
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.core(),
            final(self)@ == (LayoutModel {
                nodes: old(self)@.nodes.insert(
                    g,
                    NodeModel {
                        kind: KindModel::TabGroup {
                            panels: old(self)@.tabs(g),
                            active: active as nat,
                            collapsed: old(self)@.nodes[g].kind->collapsed,
                        },
                        ..old(self)@.nodes[g]
                    },
                ),
                ..old(self)@
            }),
    {
        self.set_active(g, active);
        proof {
            lemma_group_data(
                old(self)@,
                self@,
                g,
                active as nat,
                old(self)@.nodes[g].kind->collapsed,
            );
        }
    }

    /// Sets the collapsed flag of group `g` (LT-22). Collapsing needs a
    /// parent split with another child that is not a collapsed group.
    pub(crate) fn collapse_flag(&mut self, g: NodeId, collapsed: bool)
        requires
            old(self).repr_ok(),
            old(self)@.core(),
            old(self)@.is_group(g),
            collapsed && !old(self)@.is_collapsed(g) ==> old(self)@.nodes[g].parent is Some
                && exists|i: int|
                0 <= i < old(self)@.children(old(self)@.nodes[g].parent.unwrap()).len()
                    && #[trigger] old(self)@.children(old(self)@.nodes[g].parent.unwrap())[i] != g
                    && !old(self)@.is_collapsed(
                    old(self)@.children(old(self)@.nodes[g].parent.unwrap())[i],
                ),
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.core(),
            final(self)@ == (LayoutModel {
                nodes: old(self)@.nodes.insert(
                    g,
                    NodeModel {
                        kind: KindModel::TabGroup {
                            panels: old(self)@.tabs(g),
                            active: old(self)@.nodes[g].kind->active,
                            collapsed,
                        },
                        ..old(self)@.nodes[g]
                    },
                ),
                ..old(self)@
            }),
    {
        proof {
            old(self)@.lemma_node(g);
        }
        self.set_collapsed(g, collapsed);
        proof {
            lemma_group_data(old(self)@, self@, g, old(self)@.nodes[g].kind->active, collapsed);
        }
    }

    /// Adds the fresh panel `p` to tab group `g` at tab index `idx` and sets
    /// the group's active index (LT-3). The group must hold no start panel.
    pub(crate) fn add_panel(
        &mut self,
        g: NodeId,
        idx: usize,
        p: PanelId,
        facts: PanelFacts,
        active: usize,
    )
        requires
            old(self).repr_ok(),
            old(self)@.core(),
            old(self)@.is_group(g),
            idx <= old(self)@.tabs(g).len(),
            active <= old(self)@.tabs(g).len(),
            !old(self)@.info.contains_key(p),
            facts.role !is Start,
            old(self)@.info[old(self)@.tabs(g)[0]].facts.role !is Start,
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.core(),
            final(self)@ == (LayoutModel {
                nodes: old(self)@.nodes.insert(
                    g,
                    NodeModel {
                        kind: KindModel::TabGroup {
                            panels: old(self)@.tabs(g).insert(idx as int, p),
                            active: active as nat,
                            collapsed: old(self)@.nodes[g].kind->collapsed,
                        },
                        ..old(self)@.nodes[g]
                    },
                ),
                info: old(self)@.info.insert(
                    p,
                    PanelInfoModel { facts, opened_by: None, group: g },
                ),
                ..old(self)@
            }),
    {
        let mut tabs = self.tabs(g);
        vec_insert(&mut tabs, idx, p);
        self.set_tabs(g, tabs, active);
        self.table_add(p, facts, None, g);
        proof {
            lemma_add_panel(old(self)@, self@, g, idx as int, p, facts, active as nat);
        }
    }

    /// Removes panel `p` from its tab group, which holds another panel, and
    /// returns the group and the tab index `p` had (LT-4).
    pub(crate) fn remove_panel(&mut self, p: PanelId) -> (r: (NodeId, usize))
        requires
            old(self).repr_ok(),
            old(self)@.core(),
            old(self)@.info.contains_key(p),
            old(self)@.tabs(old(self)@.info[p].group).len() >= 2,
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.core(),
            r.0 == old(self)@.info[p].group,
            r.1 < old(self)@.tabs(r.0).len(),
            old(self)@.tabs(r.0)[r.1 as int] == p,
            final(self)@ == (LayoutModel {
                nodes: old(self)@.nodes.insert(
                    r.0,
                    NodeModel {
                        kind: KindModel::TabGroup {
                            panels: old(self)@.tabs(r.0).remove(r.1 as int),
                            active: active_after_remove(
                                old(self)@.nodes[r.0].kind->active,
                                r.1 as nat,
                            ),
                            collapsed: old(self)@.nodes[r.0].kind->collapsed,
                        },
                        ..old(self)@.nodes[r.0]
                    },
                ),
                info: old(self)@.info.remove(p),
                ..old(self)@
            }),
    {
        let g = self.panel_group(p);
        proof {
            old(self)@.lemma_panel(p);
            old(self)@.lemma_node(g);
        }
        let mut tabs = self.tabs(g);
        let i = if let Some(i) = index_of_panel(&tabs, p) {
            i
        } else {
            proof {
                assert(false);
            }
            0
        };
        let a = self.active(g);
        let active = if i <= a && a > 0 {
            a - 1
        } else {
            a
        };
        let _removed = vec_remove(&mut tabs, i);
        self.set_tabs(g, tabs, active);
        self.table_remove(p);
        proof {
            lemma_remove_panel(old(self)@, self@, p, i as int);
        }
        (g, i)
    }

    /// Replaces panel `p` by the fresh panel `p2`, in its group and at its
    /// tab index (LT-4's start panel, WF-10).
    pub(crate) fn replace_panel(&mut self, p: PanelId, p2: PanelId, facts: PanelFacts) -> (r: (
        NodeId,
        usize,
    ))
        requires
            old(self).repr_ok(),
            old(self)@.core(),
            old(self)@.info.contains_key(p),
            !old(self)@.info.contains_key(p2),
            facts.role is Start ==> old(self)@.nodes[old(self)@.info[p].group].region is Centre
                && old(self)@.tabs(old(self)@.info[p].group).len() == 1
                && facts.accounts is NoAccount,
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.core(),
            r.0 == old(self)@.info[p].group,
            r.1 < old(self)@.tabs(r.0).len(),
            old(self)@.tabs(r.0)[r.1 as int] == p,
            final(self)@ == (LayoutModel {
                nodes: old(self)@.nodes.insert(
                    r.0,
                    NodeModel {
                        kind: KindModel::TabGroup {
                            panels: old(self)@.tabs(r.0).update(r.1 as int, p2),
                            active: old(self)@.nodes[r.0].kind->active,
                            collapsed: old(self)@.nodes[r.0].kind->collapsed,
                        },
                        ..old(self)@.nodes[r.0]
                    },
                ),
                info: old(self)@.info.remove(p).insert(
                    p2,
                    PanelInfoModel { facts, opened_by: None, group: r.0 },
                ),
                ..old(self)@
            }),
    {
        let g = self.panel_group(p);
        proof {
            old(self)@.lemma_panel(p);
            old(self)@.lemma_node(g);
        }
        let mut tabs = self.tabs(g);
        let i = if let Some(i) = index_of_panel(&tabs, p) {
            i
        } else {
            proof {
                assert(false);
            }
            0
        };
        let a = self.active(g);
        vec_set(&mut tabs, i, p2);
        self.set_tabs(g, tabs, a);
        self.table_remove(p);
        self.table_add(p2, facts, None, g);
        proof {
            lemma_replace_panel(old(self)@, self@, p, i as int, p2, facts);
        }
        (g, i)
    }
}

impl Arena {
    /// Makes a new tab group holding the fresh panel `p` beside tab group
    /// `target`, before or after it along `axis`, in `target`'s region
    /// (LT-3, LT-5).
    ///
    /// When `target`'s parent is a split on `axis` with room for another
    /// child, the new group becomes `target`'s sibling and takes half its
    /// weight; it fails with `TooSmall` when that half is below
    /// `MIN_WEIGHT`. Otherwise `target` is replaced by a new split of the
    /// two, with equal weights; it fails with `DepthLimit` when that would
    /// put a tab group below `MAX_DEPTH` splits.
    pub(crate) fn add_group_beside(
        &mut self,
        target: NodeId,
        axis: Axis,
        side: Side,
        p: PanelId,
        facts: PanelFacts,
    ) -> (r: Result<NodeId, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.core(),
            old(self)@.is_group(target),
            !old(self)@.info.contains_key(p),
            facts.role !is Start,
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(h) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.core()
                    &&& beside_post(old(self)@, final(self)@, target, h, p, facts)
                    &&& placed_beside(final(self)@, target, h, axis, side)
                    &&& split_fits(old(self)@, target, axis)
                    &&& beside_frame(old(self)@, final(self)@, target)
                    &&& grown_beside(
                        old(self)@,
                        final(self)@,
                        target,
                        h,
                        axis,
                        side,
                        tabs_of_one(p),
                    )
                },
                Err(e) => (e is TooSmall || e is DepthLimit || e is Full) && (e is Full
                    <==> split_fits(old(self)@, target, axis)) && beside_err(
                    old(self)@,
                    target,
                    axis,
                    e,
                ),
            },
    {
        proof {
            self@.lemma_node(target);
            if self@.nodes[target].parent is Some {
                self@.lemma_node(self@.nodes[target].parent.unwrap());
            }
        }
        match self.parent(target) {
            Some(s) if self.axis(s).same(axis) && self.child_count(s) < MAX_CHILDREN => {
                self.add_sibling(target, s, Ghost(axis), side, p, facts)
            },
            _ => self.add_wrapped(target, axis, side, p, facts),
        }
    }

    /// [`Self::add_group_beside`] when `target`'s parent `s` is a split on
    /// `axis` with room: the new group becomes `target`'s sibling and takes
    /// half its weight.
    fn add_sibling(
        &mut self,
        target: NodeId,
        s: NodeId,
        Ghost(axis): Ghost<Axis>,
        side: Side,
        p: PanelId,
        facts: PanelFacts,
    ) -> (r: Result<NodeId, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.core(),
            old(self)@.is_group(target),
            !old(self)@.info.contains_key(p),
            facts.role !is Start,
            old(self)@.nodes[target].parent == Some(s),
            joins_parent(old(self)@, target, axis),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(h) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.core()
                    &&& beside_post(old(self)@, final(self)@, target, h, p, facts)
                    &&& placed_beside(final(self)@, target, h, axis, side)
                    &&& split_fits(old(self)@, target, axis)
                    &&& beside_frame(old(self)@, final(self)@, target)
                    &&& grown_beside(
                        old(self)@,
                        final(self)@,
                        target,
                        h,
                        axis,
                        side,
                        tabs_of_one(p),
                    )
                },
                Err(e) => (e is TooSmall || e is Full) && (e is Full <==> split_fits(
                    old(self)@,
                    target,
                    axis,
                )),
            },
    {
        let ghost m = self@;
        let region = self.region(target);
        let depth = self.depth(target);
        proof {
            m.lemma_node(target);
            m.lemma_region_root(target);
            m.lemma_node(s);
        }
        let tabs = one(p);
        proof {
            assert(tabs@ =~= seq![p]);
        }
        let mut ch = self.children(s);
        let mut ws = self.weights(s);
        let i = if let Some(i) = index_of_node(&ch, target) {
            i
        } else {
            proof {
                assert(false);
            }
            0
        };
        let share = get(&ws, i);
        let ghost ch0 = ch@;
        proof {
            assert(m.children(s).index_of(target) == i as int);
        }
        if share / 2 < MIN_WEIGHT {
            return Err(EditError::TooSmall);
        }
        let slot_at = match side {
            Side::Before => i,
            Side::After => i + 1,
        };
        let h = match self.alloc_group(Some(s), region, depth, tabs, 0) {
            Ok(h) => h,
            Err(e) => {
                return Err(e);
            },
        };
        vec_insert(&mut ch, slot_at, h);
        vec_set(&mut ws, i, share - share / 2);
        vec_insert(&mut ws, slot_at, share / 2);
        self.set_children(s, ch, ws);
        self.table_add(p, facts, None, h);
        proof {
            lemma_add_sibling(m, self@, s, i as int, slot_at as int, h, p, facts);
            lemma_add_frame(m, self@, target, h, p, facts);
            self@.lemma_node(s);
            lemma_placed_sibling(self@, s, ch0, i as int, target, h, axis, side);
            lemma_beside_frame(m, self@, target, h, None);
        }
        Ok(h)
    }

    /// [`Self::add_group_beside`] when the new group cannot join
    /// `target`'s parent: `target` is replaced by a new split of the two,
    /// with equal weights.
    fn add_wrapped(
        &mut self,
        target: NodeId,
        axis: Axis,
        side: Side,
        p: PanelId,
        facts: PanelFacts,
    ) -> (r: Result<NodeId, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.core(),
            old(self)@.is_group(target),
            !old(self)@.info.contains_key(p),
            facts.role !is Start,
            !joins_parent(old(self)@, target, axis),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(h) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.core()
                    &&& beside_post(old(self)@, final(self)@, target, h, p, facts)
                    &&& placed_beside(final(self)@, target, h, axis, side)
                    &&& split_fits(old(self)@, target, axis)
                    &&& beside_frame(old(self)@, final(self)@, target)
                    &&& grown_beside(
                        old(self)@,
                        final(self)@,
                        target,
                        h,
                        axis,
                        side,
                        tabs_of_one(p),
                    )
                },
                Err(e) => (e is DepthLimit || e is Full) && (e is Full <==> split_fits(
                    old(self)@,
                    target,
                    axis,
                )),
            },
    {
        let ghost m = self@;
        let region = self.region(target);
        let depth = self.depth(target);
        let par = self.parent(target);
        proof {
            m.lemma_node(target);
            m.lemma_region_root(target);
        }
        let tabs = one(p);
        proof {
            assert(tabs@ =~= seq![p]);
        }
        if depth >= MAX_DEPTH {
            return Err(EditError::DepthLimit);
        }
        let h = match self.alloc_group(None, region, depth + 1, tabs, 0) {
            Ok(h) => h,
            Err(e) => {
                return Err(e);
            },
        };
        let mut ch: Vec<NodeId> = Vec::new();
        match side {
            Side::Before => {
                ch.push(h);
                ch.push(target);
            },
            Side::After => {
                ch.push(target);
                ch.push(h);
            },
        }
        let mut ws = one(WEIGHT_TOTAL / 2);
        ws.push(WEIGHT_TOTAL / 2);
        proof {
            assert(ws@ =~= seq![5000u32, 5000u32]);
            assert(ch@ =~= if side is Before {
                seq![h, target]
            } else {
                seq![target, h]
            });
        }
        let s2 = match self.alloc_split(par, region, depth, axis, ch, ws) {
            Ok(s2) => s2,
            Err(e) => {
                return Err(e);
            },
        };
        self.set_parent(h, Some(s2));
        self.set_place(target, Some(s2), depth + 1);
        proof {
            assert(self@.nodes =~= wrap_nodes(m, target, s2, h, axis, side is Before, p));
        }
        if let Some(q) = par {
            proof {
                m.lemma_node(q);
            }
            let mut qch = self.children(q);
            let qws = self.weights(q);
            let k = if let Some(k) = index_of_node(&qch, target) {
                k
            } else {
                proof {
                    assert(false);
                }
                0
            };
            vec_set(&mut qch, k, s2);
            self.set_children(q, qch, qws);
            self.table_add(p, facts, None, h);
            proof {
                lemma_wrap(m, self@, target, s2, h, axis, side is Before, p, facts, k as int);
                lemma_add_frame(m, self@, target, h, p, facts);
                lemma_placed_wrap(self@, s2, target, h, axis, side);
                lemma_beside_frame(m, self@, target, h, Some(s2));
            }
        } else {
            self.set_root(region, Some(s2));
            self.table_add(p, facts, None, h);
            proof {
                lemma_wrap(m, self@, target, s2, h, axis, side is Before, p, facts, 0);
                lemma_add_frame(m, self@, target, h, p, facts);
                lemma_placed_wrap(self@, s2, target, h, axis, side);
                lemma_beside_frame(m, self@, target, h, Some(s2));
            }
        }
        Ok(h)
    }

    /// Makes the fresh panel `p` the single tab group of the empty dock `d`
    /// (LT-14).
    pub(crate) fn new_dock_root(&mut self, d: Region, p: PanelId, facts: PanelFacts) -> (r: Result<
        NodeId,
        EditError,
    >)
        requires
            old(self).repr_ok(),
            old(self)@.core(),
            d !is Centre,
            !old(self)@.roots.contains_key(d),
            !old(self)@.info.contains_key(p),
            facts.role !is Start,
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(h) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.core()
                    &&& !old(self)@.nodes.contains_key(h)
                    &&& final(self)@ == (LayoutModel {
                        nodes: old(self)@.nodes.insert(
                            h,
                            NodeModel { parent: None, region: d, depth: 0, kind: tabs_of_one(p) },
                        ),
                        roots: old(self)@.roots.insert(d, h),
                        info: old(self)@.info.insert(
                            p,
                            PanelInfoModel { facts, opened_by: None, group: h },
                        ),
                        ..old(self)@
                    })
                },
                Err(e) => e is Full,
            },
    {
        let ghost m = self@;
        let tabs = one(p);
        proof {
            assert(tabs@ =~= seq![p]);
        }
        let h = match self.alloc_group(None, d, 0, tabs, 0) {
            Ok(h) => h,
            Err(e) => {
                return Err(e);
            },
        };
        self.set_root(d, Some(h));
        self.table_add(p, facts, None, h);
        proof {
            lemma_new_root(m, self@, d, h, p, facts);
        }
        Ok(h)
    }
}

/// Replacing a split's axis and weights keeps the core.
proof fn lemma_split_data(m: LayoutModel, m2: LayoutModel, s: NodeId, axis: Axis, weights: Seq<u32>)
    requires
        m.core(),
        m.is_split(s),
        weights.len() == m.children(s).len(),
        forall|i: int| 0 <= i < weights.len() ==> #[trigger] weights[i] >= MIN_WEIGHT,
        wsum(weights) == WEIGHT_TOTAL,
        m2 == (LayoutModel {
            nodes: m.nodes.insert(
                s,
                NodeModel {
                    kind: KindModel::Split { axis, children: m.children(s), weights },
                    ..m.nodes[s]
                },
            ),
            ..m
        }),
    ensures
        m2.core(),
{
    m.lemma_roots();
    assert forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) implies m2.node_wf(n) by {
        m.lemma_node(n);
        if m.nodes[n].kind is Split {
            let ch = m.children(n);
            let i0 = choose|i: int| 0 <= i < ch.len() && !m.is_collapsed(#[trigger] ch[i]);
            assert(!m2.is_collapsed(ch[i0]));
        }
    }
    assert forall|p: PanelId| #[trigger] m2.info.contains_key(p) implies m2.panel_core(p) by {
        m.lemma_panel(p);
    }
    lemma_core_intro(m, m2);
}

/// Changing a tab group's active tab or its collapsed flag keeps the core,
/// when a group that becomes collapsed has a parent split with another child
/// that is not a collapsed group (WF-14).
proof fn lemma_group_data(m: LayoutModel, m2: LayoutModel, g: NodeId, active: nat, collapsed: bool)
    requires
        m.core(),
        m.is_group(g),
        active < m.tabs(g).len(),
        collapsed && !m.is_collapsed(g) ==> m.nodes[g].parent is Some && exists|i: int|
            0 <= i < m.children(m.nodes[g].parent.unwrap()).len() && #[trigger] m.children(
                m.nodes[g].parent.unwrap(),
            )[i] != g && !m.is_collapsed(m.children(m.nodes[g].parent.unwrap())[i]),
        m2 == (LayoutModel {
            nodes: m.nodes.insert(
                g,
                NodeModel {
                    kind: KindModel::TabGroup { panels: m.tabs(g), active, collapsed },
                    ..m.nodes[g]
                },
            ),
            ..m
        }),
    ensures
        m2.core(),
{
    m.lemma_roots();
    assert forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) implies m2.node_wf(n) by {
        m.lemma_node(n);
        m.lemma_node(g);
        if m.nodes[n].kind is Split {
            let ch = m.children(n);
            if m.nodes[g].parent == Some(n) && collapsed && !m.is_collapsed(g) {
                let i1 = choose|i: int|
                    0 <= i < ch.len() && #[trigger] ch[i] != g && !m.is_collapsed(ch[i]);
                assert(!m2.is_collapsed(ch[i1]));
            } else {
                let i0 = choose|i: int| 0 <= i < ch.len() && !m.is_collapsed(#[trigger] ch[i]);
                if ch[i0] == g {
                    assert(m.nodes[g].parent == Some(n));
                }
                assert(!m2.is_collapsed(ch[i0]));
            }
        }
    }
    assert forall|p: PanelId| #[trigger] m2.info.contains_key(p) implies m2.panel_core(p) by {
        m.lemma_panel(p);
    }
    lemma_core_intro(m, m2);
}

/// Adding a fresh panel to a tab group that holds no start panel keeps the
/// core (WF-6, WF-7, WF-10).
proof fn lemma_add_panel(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    idx: int,
    p: PanelId,
    facts: PanelFacts,
    active: nat,
)
    requires
        m.core(),
        m.is_group(g),
        0 <= idx <= m.tabs(g).len(),
        active <= m.tabs(g).len(),
        !m.info.contains_key(p),
        facts.role !is Start,
        m.info[m.tabs(g)[0]].facts.role !is Start,
        m2 == (LayoutModel {
            nodes: m.nodes.insert(
                g,
                NodeModel {
                    kind: KindModel::TabGroup {
                        panels: m.tabs(g).insert(idx, p),
                        active,
                        collapsed: m.nodes[g].kind->collapsed,
                    },
                    ..m.nodes[g]
                },
            ),
            info: m.info.insert(p, PanelInfoModel { facts, opened_by: None, group: g }),
            ..m
        }),
    ensures
        m2.core(),
{
    m.lemma_roots();
    let tabs = m.tabs(g);
    let tabs2 = tabs.insert(idx, p);
    lemma_insert_props(tabs, idx, p);
    m.lemma_node(g);
    assert(!tabs.contains(p)) by {
        if tabs.contains(p) {
            let k = choose|k: int| 0 <= k < tabs.len() && tabs[k] == p;
            assert(m.info.contains_key(tabs[k]));
        }
    }
    assert forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) implies m2.node_wf(n) by {
        m.lemma_node(n);
        if n == g {
            assert forall|i: int| 0 <= i < tabs2.len() implies m2.info.contains_key(
                #[trigger] tabs2[i],
            ) && m2.info[tabs2[i]].group == g by {
                if i < idx {
                    assert(tabs2[i] == tabs[i]);
                } else if i > idx {
                    assert(tabs2[i] == tabs[i - 1]);
                }
            }
        } else if m.nodes[n].kind is Split {
            let ch = m.children(n);
            let i0 = choose|i: int| 0 <= i < ch.len() && !m.is_collapsed(#[trigger] ch[i]);
            assert(!m2.is_collapsed(ch[i0]));
        }
    }
    assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies m2.panel_core(q) by {
        if q != p {
            m.lemma_panel(q);
            if m.info[q].group == g {
                assert(tabs2.contains(q));
                if m.info[q].facts.role is Start {
                    assert(tabs.len() == 1);
                    assert(tabs[0] == q);
                }
            }
        } else {
            assert(tabs2[idx] == p);
        }
    }
    lemma_core_intro(m, m2);
}

/// Removing a panel from a tab group that holds another keeps the core.
proof fn lemma_remove_panel(m: LayoutModel, m2: LayoutModel, p: PanelId, i: int)
    requires
        m.core(),
        m.info.contains_key(p),
        m.tabs(m.info[p].group).len() >= 2,
        0 <= i < m.tabs(m.info[p].group).len(),
        m.tabs(m.info[p].group)[i] == p,
        m2 == (LayoutModel {
            nodes: m.nodes.insert(
                m.info[p].group,
                NodeModel {
                    kind: KindModel::TabGroup {
                        panels: m.tabs(m.info[p].group).remove(i),
                        active: active_after_remove(
                            m.nodes[m.info[p].group].kind->active,
                            i as nat,
                        ),
                        collapsed: m.nodes[m.info[p].group].kind->collapsed,
                    },
                    ..m.nodes[m.info[p].group]
                },
            ),
            info: m.info.remove(p),
            ..m
        }),
    ensures
        m2.core(),
{
    m.lemma_roots();
    let g = m.info[p].group;
    let tabs = m.tabs(g);
    let tabs2 = tabs.remove(i);
    lemma_remove_props(tabs, i);
    m.lemma_panel(p);
    m.lemma_node(g);
    assert forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) implies m2.node_wf(n) by {
        m.lemma_node(n);
        if n == g {
            assert forall|k: int| 0 <= k < tabs2.len() implies m2.info.contains_key(
                #[trigger] tabs2[k],
            ) && m2.info[tabs2[k]].group == g by {
                if k < i {
                    assert(tabs2[k] == tabs[k]);
                } else {
                    assert(tabs2[k] == tabs[k + 1]);
                }
                assert(tabs2.contains(tabs2[k]));
            }
        } else if m.nodes[n].kind is Split {
            let ch = m.children(n);
            let i0 = choose|j: int| 0 <= j < ch.len() && !m.is_collapsed(#[trigger] ch[j]);
            assert(!m2.is_collapsed(ch[i0]));
        } else {
            let t = m.tabs(n);
            assert forall|k: int| 0 <= k < t.len() implies m2.info.contains_key(#[trigger] t[k])
                && m2.info[t[k]].group == n by {
                assert(m.info[t[k]].group == n);
            }
        }
    }
    assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies m2.panel_core(q) by {
        m.lemma_panel(q);
        if m.info[q].group == g {
            let k = choose|k: int| 0 <= k < tabs.len() && tabs[k] == q;
            assert(tabs2.contains(tabs[k]));
        }
    }
    lemma_core_intro(m, m2);
}

/// Replacing a panel by a fresh one, in its group and at its tab index,
/// keeps the core. The new panel may be a start panel only as the single
/// panel of a centre group (WF-10).
proof fn lemma_replace_panel(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    i: int,
    p2: PanelId,
    facts: PanelFacts,
)
    requires
        m.core(),
        m.info.contains_key(p),
        !m.info.contains_key(p2),
        0 <= i < m.tabs(m.info[p].group).len(),
        m.tabs(m.info[p].group)[i] == p,
        facts.role is Start ==> m.nodes[m.info[p].group].region is Centre && m.tabs(
            m.info[p].group,
        ).len() == 1 && facts.accounts is NoAccount,
        m2 == (LayoutModel {
            nodes: m.nodes.insert(
                m.info[p].group,
                NodeModel {
                    kind: KindModel::TabGroup {
                        panels: m.tabs(m.info[p].group).update(i, p2),
                        active: m.nodes[m.info[p].group].kind->active,
                        collapsed: m.nodes[m.info[p].group].kind->collapsed,
                    },
                    ..m.nodes[m.info[p].group]
                },
            ),
            info: m.info.remove(p).insert(
                p2,
                PanelInfoModel { facts, opened_by: None, group: m.info[p].group },
            ),
            ..m
        }),
    ensures
        m2.core(),
{
    m.lemma_roots();
    let g = m.info[p].group;
    let tabs = m.tabs(g);
    let tabs2 = tabs.update(i, p2);
    lemma_update_props(tabs, i, p2);
    m.lemma_panel(p);
    m.lemma_node(g);
    assert(!tabs.contains(p2)) by {
        if tabs.contains(p2) {
            let k = choose|k: int| 0 <= k < tabs.len() && tabs[k] == p2;
            assert(m.info.contains_key(tabs[k]));
        }
    }
    assert forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) implies m2.node_wf(n) by {
        m.lemma_node(n);
        if n == g {
            assert forall|k: int| 0 <= k < tabs2.len() implies m2.info.contains_key(
                #[trigger] tabs2[k],
            ) && m2.info[tabs2[k]].group == g by {
                if k != i {
                    assert(tabs2[k] == tabs[k]);
                }
            }
        } else if m.nodes[n].kind is Split {
            let ch = m.children(n);
            let i0 = choose|j: int| 0 <= j < ch.len() && !m.is_collapsed(#[trigger] ch[j]);
            assert(!m2.is_collapsed(ch[i0]));
        } else {
            let t = m.tabs(n);
            assert forall|k: int| 0 <= k < t.len() implies m2.info.contains_key(#[trigger] t[k])
                && m2.info[t[k]].group == n by {
                assert(m.info[t[k]].group == n);
            }
        }
    }
    assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies m2.panel_core(q) by {
        if q != p2 {
            m.lemma_panel(q);
            if m.info[q].group == g {
                let k = choose|k: int| 0 <= k < tabs.len() && tabs[k] == q;
                assert(tabs2.contains(tabs[k]));
            }
        } else {
            assert(tabs2[i] == p2);
        }
    }
    lemma_core_intro(m, m2);
}

/// The frame of adding a group beside `target`: from what the new model
/// says node by node to [`beside_post`].
proof fn lemma_add_frame(
    m: LayoutModel,
    m2: LayoutModel,
    target: NodeId,
    h: NodeId,
    p: PanelId,
    facts: PanelFacts,
)
    requires
        m.is_group(target),
        !m.nodes.contains_key(h),
        m2.nodes.contains_key(h),
        m2.nodes[h].kind == tabs_of_one(p),
        m2.nodes[h].region == m.nodes[target].region,
        m2.nodes[h].parent is Some,
        m2.nodes[h].parent == m2.nodes[target].parent,
        m2.info == m.info.insert(p, PanelInfoModel { facts, opened_by: None, group: h }),
        same_rest(m, m2),
        m2.roots.contains_key(m.nodes[target].region),
        forall|n: NodeId| #[trigger]
            m.nodes.contains_key(n) ==> m2.nodes.contains_key(n) && m2.nodes[n].region
                == m.nodes[n].region && (m.nodes[n].kind is TabGroup ==> m2.nodes[n].kind
                == m.nodes[n].kind) && (m.nodes[n].kind is Split ==> m2.nodes[n].kind is Split) && (
            m.nodes[n].region != m.nodes[target].region ==> m2.nodes[n] == m.nodes[n]),
        forall|n: NodeId| #[trigger]
            m2.nodes.contains_key(n) && !m.nodes.contains_key(n) ==> m2.nodes[n].region
                == m.nodes[target].region && (m2.nodes[n].kind is TabGroup ==> n == h),
        m.nodes[target].region is Centre || same_root(m, m2, Region::Centre),
        m.nodes[target].region is Left || same_root(m, m2, Region::Left),
        m.nodes[target].region is Right || same_root(m, m2, Region::Right),
        m.nodes[target].region is Bottom || same_root(m, m2, Region::Bottom),
    ensures
        beside_post(m, m2, target, h, p, facts),
{
    assert forall|n: NodeId| #[trigger] m2.is_group(n) implies n == h || m.is_group(n) by {
        if !m.nodes.contains_key(n) {
        }
    }
    assert forall|n: NodeId| #[trigger]
        m2.nodes.contains_key(n) && m2.nodes[n].region
            != m.nodes[target].region implies m.nodes.contains_key(n) by {
        if !m.nodes.contains_key(n) {
        }
    }
}

/// Adding a new tab group as a sibling, with half its neighbour's weight,
/// keeps the core.
proof fn lemma_add_sibling(
    m: LayoutModel,
    m2: LayoutModel,
    s: NodeId,
    i: int,
    j: int,
    h: NodeId,
    p: PanelId,
    facts: PanelFacts,
)
    requires
        m.core(),
        m.is_split(s),
        0 <= i < m.children(s).len(),
        m.children(s).len() < MAX_CHILDREN,
        j == i || j == i + 1,
        !m.nodes.contains_key(h),
        !m.info.contains_key(p),
        facts.role !is Start,
        m.weights(s)[i] / 2 >= MIN_WEIGHT,
        m2 == (LayoutModel {
            nodes: m.nodes.insert(
                h,
                NodeModel {
                    parent: Some(s),
                    region: m.nodes[m.children(s)[i]].region,
                    depth: m.nodes[m.children(s)[i]].depth,
                    kind: tabs_of_one(p),
                },
            ).insert(
                s,
                NodeModel {
                    kind: KindModel::Split {
                        axis: m.nodes[s].kind->axis,
                        children: m.children(s).insert(j, h),
                        weights: m.weights(s).update(
                            i,
                            (m.weights(s)[i] - m.weights(s)[i] / 2) as u32,
                        ).insert(j, (m.weights(s)[i] / 2) as u32),
                    },
                    ..m.nodes[s]
                },
            ),
            info: m.info.insert(p, PanelInfoModel { facts, opened_by: None, group: h }),
            ..m
        }),
    ensures
        m2.core(),
{
    m.lemma_roots();
    let ch = m.children(s);
    let ws = m.weights(s);
    let w = ws[i];
    let ws1 = ws.update(i, (w - w / 2) as u32);
    let ch2 = ch.insert(j, h);
    let ws2 = ws1.insert(j, (w / 2) as u32);
    m.lemma_node(s);
    m.lemma_node(ch[i]);
    lemma_insert_props(ch, j, h);
    lemma_insert_props(ws1, j, (w / 2) as u32);
    lemma_wsum_update(ws, i, (w - w / 2) as u32);
    lemma_wsum_insert(ws1, j, (w / 2) as u32);
    assert(!ch.contains(h)) by {
        if ch.contains(h) {
            let k = choose|k: int| 0 <= k < ch.len() && ch[k] == h;
            assert(m.nodes.contains_key(ch[k]));
        }
    }
    assert forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) implies m2.node_wf(n) by {
        if n == h {
            assert(ch2[j] == h);
            assert(seq![p].len() == 1);
            assert(seq![p][0] == p);
        } else if n == s {
            assert forall|k: int| 0 <= k < ch2.len() implies m2.nodes.contains_key(
                #[trigger] ch2[k],
            ) && m2.nodes[ch2[k]].parent == Some(s) by {
                if k < j {
                    assert(ch2[k] == ch[k]);
                } else if k > j {
                    assert(ch2[k] == ch[k - 1]);
                }
            }
            assert forall|k: int| 0 <= k < ws2.len() implies #[trigger] ws2[k] >= MIN_WEIGHT by {
                if k < j {
                    assert(ws2[k] == ws1[k]);
                } else if k > j {
                    assert(ws2[k] == ws1[k - 1]);
                }
            }
            assert(!m2.is_collapsed(ch2[j]));
        } else {
            m.lemma_node(n);
            if m.nodes[n].parent == Some(s) {
                let k = choose|k: int| 0 <= k < ch.len() && ch[k] == n;
                assert(ch2.contains(ch[k]));
            }
            if m.nodes[n].kind is Split {
                let c = m.children(n);
                let i0 = choose|k: int| 0 <= k < c.len() && !m.is_collapsed(#[trigger] c[k]);
                assert(!m2.is_collapsed(c[i0]));
            }
        }
    }
    assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies m2.panel_core(q) by {
        if q != p {
            m.lemma_panel(q);
        } else {
            assert(seq![p][0] == p);
        }
    }
    lemma_core_intro(m, m2);
}

/// Replacing a tab group by a split of it and a new tab group keeps the
/// core.
proof fn lemma_wrap(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    s2: NodeId,
    h: NodeId,
    axis: Axis,
    first: bool,
    p: PanelId,
    facts: PanelFacts,
    k: int,
)
    requires
        m.core(),
        m.is_group(g),
        m.nodes[g].depth < MAX_DEPTH,
        !m.nodes.contains_key(h),
        !m.nodes.contains_key(s2),
        s2 != h,
        !m.info.contains_key(p),
        facts.role !is Start,
        m.nodes[g].parent is Some ==> 0 <= k < m.children(m.nodes[g].parent.unwrap()).len()
            && m.children(m.nodes[g].parent.unwrap())[k] == g,
        m2.nodes == (match m.nodes[g].parent {
            Some(q) => wrap_nodes(m, g, s2, h, axis, first, p).insert(
                q,
                NodeModel {
                    kind: KindModel::Split {
                        axis: m.nodes[q].kind->axis,
                        children: m.children(q).update(k, s2),
                        weights: m.weights(q),
                    },
                    ..m.nodes[q]
                },
            ),
            None => wrap_nodes(m, g, s2, h, axis, first, p),
        }),
        m2.roots == (match m.nodes[g].parent {
            Some(q) => m.roots,
            None => m.roots.insert(m.nodes[g].region, s2),
        }),
        m2.info == m.info.insert(p, PanelInfoModel { facts, opened_by: None, group: h }),
        m2.dock_size == m.dock_size,
        m2.dock_visibility == m.dock_visibility,
        m2.links == m.links,
    ensures
        m2.core(),
{
    m.lemma_roots();
    let par = m.nodes[g].parent;
    let chs = if first {
        seq![h, g]
    } else {
        seq![g, h]
    };
    m.lemma_node(g);
    lemma_wsum_two(5000u32, 5000u32);
    assert forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) implies m2.node_wf(n) by {
        if n == h {
            assert(chs.contains(h)) by {
                if first {
                    assert(chs[0] == h);
                } else {
                    assert(chs[1] == h);
                }
            }
            assert(seq![p].len() == 1);
            assert(seq![p][0] == p);
        } else if n == g {
            assert(chs.contains(g)) by {
                if first {
                    assert(chs[1] == g);
                } else {
                    assert(chs[0] == g);
                }
            }
        } else if n == s2 {
            assert(chs.len() == 2);
            assert(chs.no_duplicates());
            assert(!m2.is_collapsed(h));
            assert(chs[if first {
                0int
            } else {
                1int
            }] == h);
            if par is Some {
                let q = par.unwrap();
                m.lemma_node(q);
                lemma_update_props(m.children(q), k, s2);
            }
        } else if par == Some(n) {
            m.lemma_node(n);
            let c = m.children(n);
            let c2 = c.update(k, s2);
            lemma_update_props(c, k, s2);
            assert(!c.contains(s2)) by {
                if c.contains(s2) {
                    let x = choose|x: int| 0 <= x < c.len() && c[x] == s2;
                    assert(m.nodes.contains_key(c[x]));
                }
            }
            assert forall|x: int| 0 <= x < c2.len() implies m2.nodes.contains_key(#[trigger] c2[x])
                && m2.nodes[c2[x]].parent == Some(n) by {
                if x != k {
                    assert(c2[x] == c[x]);
                    assert(c[x] != g);
                }
            }
            let i0 = choose|x: int| 0 <= x < c.len() && !m.is_collapsed(#[trigger] c[x]);
            if i0 == k {
                assert(!m2.is_collapsed(c2[k]));
            } else {
                assert(c2[i0] == c[i0]);
                assert(!m2.is_collapsed(c2[i0]));
            }
            if m.nodes[n].parent is Some {
                let pp = m.nodes[n].parent.unwrap();
                m.lemma_node(pp);
            }
        } else {
            m.lemma_node(n);
            if m.nodes[n].parent is Some {
                let pn = m.nodes[n].parent.unwrap();
                if par == Some(pn) {
                    let c = m.children(pn);
                    lemma_update_props(c, k, s2);
                    let x = choose|x: int| 0 <= x < c.len() && c[x] == n;
                    assert(c.update(k, s2).contains(c[x]));
                }
            }
            if m.nodes[n].kind is Split {
                let c = m.children(n);
                let i0 = choose|x: int| 0 <= x < c.len() && !m.is_collapsed(#[trigger] c[x]);
                assert(c[i0] != g);
                assert(!m2.is_collapsed(c[i0]));
                assert forall|x: int| 0 <= x < c.len() implies m2.nodes.contains_key(
                    #[trigger] c[x],
                ) && m2.nodes[c[x]].parent == Some(n) by {
                    assert(c[x] != g);
                }
            }
        }
    }
    assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies m2.panel_core(q) by {
        if q != p {
            m.lemma_panel(q);
        } else {
            assert(seq![p][0] == p);
        }
    }
    assert forall|r: Region| #[trigger] m2.roots.contains_key(r) implies m2.nodes.contains_key(
        m2.roots[r],
    ) && m2.nodes[m2.roots[r]].parent is None && m2.nodes[m2.roots[r]].region == r by {
        if m.roots.contains_key(r) {
        }
    }
    lemma_core_intro(m, m2);
}

/// Giving an empty dock a single tab group keeps the core.
proof fn lemma_new_root(
    m: LayoutModel,
    m2: LayoutModel,
    d: Region,
    h: NodeId,
    p: PanelId,
    facts: PanelFacts,
)
    requires
        m.core(),
        d !is Centre,
        !m.roots.contains_key(d),
        !m.nodes.contains_key(h),
        !m.info.contains_key(p),
        facts.role !is Start,
        m2 == (LayoutModel {
            nodes: m.nodes.insert(
                h,
                NodeModel { parent: None, region: d, depth: 0, kind: tabs_of_one(p) },
            ),
            roots: m.roots.insert(d, h),
            info: m.info.insert(p, PanelInfoModel { facts, opened_by: None, group: h }),
            ..m
        }),
    ensures
        m2.core(),
{
    m.lemma_roots();
    assert forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) implies m2.node_wf(n) by {
        if n == h {
            assert(seq![p].len() == 1);
            assert(seq![p][0] == p);
        } else {
            m.lemma_node(n);
            if m.nodes[n].kind is Split {
                let c = m.children(n);
                let i0 = choose|x: int| 0 <= x < c.len() && !m.is_collapsed(#[trigger] c[x]);
                assert(!m2.is_collapsed(c[i0]));
            }
        }
    }
    assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies m2.panel_core(q) by {
        if q != p {
            m.lemma_panel(q);
        } else {
            assert(seq![p][0] == p);
        }
    }
    assert forall|r: Region| #[trigger] m2.roots.contains_key(r) implies m2.nodes.contains_key(
        m2.roots[r],
    ) && m2.nodes[m2.roots[r]].parent is None && m2.nodes[m2.roots[r]].region == r by {
        if r != d {
        }
    }
    lemma_core_intro(m, m2);
}

/// A group inserted among a split's children beside `target` is placed
/// beside it.
proof fn lemma_placed_sibling(
    m2: LayoutModel,
    s: NodeId,
    ch: Seq<NodeId>,
    i: int,
    target: NodeId,
    h: NodeId,
    axis: Axis,
    side: Side,
)
    requires
        m2.is_split(s),
        0 <= i < ch.len(),
        ch[i] == target,
        m2.children(s) == ch.insert(
            if side is Before {
                i
            } else {
                i + 1
            },
            h,
        ),
        m2.children(s).no_duplicates(),
        m2.nodes[target].parent == Some(s),
        m2.nodes[h].parent == Some(s),
        m2.nodes[s].kind->axis == axis,
    ensures
        placed_beside(m2, target, h, axis, side),
{
    let c2 = m2.children(s);
    let t = if side is Before {
        i + 1
    } else {
        i
    };
    assert(c2[t] == target);
    assert(c2.index_of(target) == t);
}

/// The two children of a new split of `target` and `h` are placed beside
/// each other.
proof fn lemma_placed_wrap(
    m2: LayoutModel,
    s2: NodeId,
    target: NodeId,
    h: NodeId,
    axis: Axis,
    side: Side,
)
    requires
        m2.is_split(s2),
        h != target,
        m2.children(s2) == (if side is Before {
            seq![h, target]
        } else {
            seq![target, h]
        }),
        m2.nodes[target].parent == Some(s2),
        m2.nodes[h].parent == Some(s2),
        m2.nodes[s2].kind->axis == axis,
    ensures
        placed_beside(m2, target, h, axis, side),
{
    let c2 = m2.children(s2);
    let t = if side is Before {
        1int
    } else {
        0int
    };
    assert(c2[t] == target);
    assert(c2[1 - t] == h);
    assert(c2.index_of(target) == t);
}

/// [`beside_frame`] for an edit that changes, among the nodes that were
/// there, only `target` and its parent, and adds the group `h` and at most
/// the split `s2`, which then holds `target`.
proof fn lemma_beside_frame(
    m: LayoutModel,
    m2: LayoutModel,
    target: NodeId,
    h: NodeId,
    s2: Option<NodeId>,
)
    requires
        m.core(),
        m.is_group(target),
        m2.is_group(target),
        !m.nodes.contains_key(h),
        m2.is_group(h),
        forall|x: NodeId| #[trigger]
            m.nodes.contains_key(x) && x != target && m.nodes[target].parent != Some(x)
                ==> m2.nodes.contains_key(x) && m2.nodes[x] == m.nodes[x],
        forall|x: NodeId| #[trigger]
            m2.nodes.contains_key(x) ==> m.nodes.contains_key(x) || x == h || s2 == Some(x),
        s2 matches Some(n) ==> m2.nodes[target].parent == Some(n),
    ensures
        beside_frame(m, m2, target),
{
    m.lemma_node(target);
    assert forall|x: NodeId| #[trigger] m2.is_split(x) implies m.is_split(x)
        || m2.nodes[target].parent == Some(x) by {
        assert(m2.nodes.contains_key(x));
    }
}

} // verus!
