// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The edits that add a panel or change a panel's tab group, as whole
//! steps on one arrangement: `split`, `insert`, `split_out` and `merge`
//! (LT-3, LT-26).
use super::arena::Arena;
#[cfg(verus_only)]
use super::frame::*;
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
use super::util::get;
#[cfg(verus_only)]
use super::util::*;
#[cfg(verus_only)]
use super::*;
use super::{Axis, EditError, NodeId, PanelFacts, PanelId, PanelRole, Side};
use vstd::prelude::*;

verus! {

/// The docks' visibility after focus lands in region `r`: a hidden dock is
/// shown (LT-14, WF-15).
pub open spec fn show_dock(vis: IMap<Region, Visibility>, r: Region) -> IMap<Region, Visibility> {
    if r !is Centre && vis[r] is Hidden {
        vis.insert(r, Visibility::Shown)
    } else {
        vis
    }
}

/// Every panel that is in both arrangements has the same facts and is in
/// the same tab group (LT-11, LT-13).
pub open spec fn panels_stay(m: LayoutModel, m2: LayoutModel) -> bool {
    forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && m2.info.contains_key(q) ==> m2.info[q].facts == m.info[q].facts
            && m2.info[q].group == m.info[q].group
}

/// Every panel that is in both arrangements has the same facts (LT-11).
pub open spec fn facts_stay(m: LayoutModel, m2: LayoutModel) -> bool {
    forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && m2.info.contains_key(q) ==> m2.info[q].facts == m.info[q].facts
}

/// What `split(group, axis, side, facts)` does (LT-3): the panel set grows
/// by the fresh panel `p`, which is the single panel of a new tab group
/// beside `group` in `group`'s region, and that group is focused. Every
/// other panel and tab group is as it was, and nothing outside the region
/// changes.
pub open spec fn split_post(
    m: LayoutModel,
    m2: LayoutModel,
    group: NodeId,
    p: PanelId,
    facts: PanelFacts,
    next: nat,
) -> bool {
    let h = m2.info[p].group;
    let r = m.nodes[group].region;
    &&& p.spec_raw() == next
    &&& !m.info.contains_key(p)
    &&& m2.info.dom() == m.info.dom().insert(p)
    &&& m2.info[p].facts == facts
    &&& !m.nodes.contains_key(h)
    &&& m2.is_group(h)
    &&& m2.tabs(h) == seq![p]
    &&& m2.nodes[h].region == r
    &&& m2.nodes[h].parent is Some
    &&& m2.nodes[h].parent == m2.nodes[group].parent
    &&& panels_stay(m, m2)
    &&& groups_kept(m, m2, None)
    &&& same_outside(m, m2, r)
    &&& m2.dock_size == m.dock_size
    &&& m2.links == m.links
    &&& m2.focus == h
    &&& m2.zoomed is None
    &&& m2.dock_visibility == show_dock(m.dock_visibility, r)
}

/// LT-3: where `split` puts the new group and what it leaves alone. The
/// new group `h`, holding `p` alone and unmarked, stands beside `group`
/// along `axis` on `side`, by `split`'s rules. Every tab group that was
/// there keeps its panels, its active tab and its collapsed flag, and no
/// other tab group joins. Every split but `group`'s parent is as it was
/// ([`beside_frame`]), and that parent, or the new split round the two, has
/// the children and weights [`grown_beside`] gives (L1-9). Every panel record is as it was, and `h` goes to
/// the front of the focus history.
pub open spec fn split_frame(
    m: LayoutModel,
    m2: LayoutModel,
    group: NodeId,
    p: PanelId,
    axis: Axis,
    side: Side,
) -> bool {
    let h = m2.info[p].group;
    &&& placed_beside(m2, group, h, axis, side)
    &&& split_fits(m, group, axis)
    &&& beside_frame(m, m2, group)
    &&& grown_beside(m, m2, group, h, axis, side, tabs_of_one(p))
    &&& m2.nodes[h].kind == tabs_of_one(p)
    &&& forall|g: NodeId| #[trigger] m.is_group(g) ==> m2.nodes[g].kind == m.nodes[g].kind
    &&& forall|n: NodeId| #[trigger] m2.is_group(n) ==> n == h || m.is_group(n)
    &&& forall|q: PanelId| #[trigger] m.info.contains_key(q) ==> m2.info[q] == m.info[q]
    &&& m2.info[p].opened_by is None
    &&& m2.mru == seq![h] + m.mru
}

/// Why `split` was refused.
pub open spec fn split_err(
    m: LayoutModel,
    group: NodeId,
    facts: PanelFacts,
    next: nat,
    e: EditError,
) -> bool {
    if !m.is_group(group) {
        group_err(m, group, e)
    } else if facts.role is Start {
        e is StartPanel
    } else if next == u64::MAX {
        e is Exhausted
    } else {
        e is TooSmall || e is DepthLimit || e is Full
    }
}

/// `insert` into `group` replaces a start panel: the group's single panel
/// is the centre's start panel, which goes when a panel joins it (WF-10).
pub open spec fn replaces_start(m: LayoutModel, group: NodeId) -> bool {
    m.info[m.tabs(group)[0]].facts.role is Start
}

/// What `insert(facts, group, index)` does (LT-3): the fresh panel `p`
/// joins `group` at tab `index` and is its active tab. When the group held
/// the start panel, `p` takes its place and the start panel goes (WF-10).
/// Every other panel is as it was, focus stays, and a zoom on another
/// group is cleared.
pub open spec fn insert_post(
    m: LayoutModel,
    m2: LayoutModel,
    group: NodeId,
    index: int,
    p: PanelId,
    facts: PanelFacts,
    next: nat,
) -> bool {
    let s = m.tabs(group)[0];
    let r = m.nodes[group].region;
    &&& p.spec_raw() == next
    &&& !m.info.contains_key(p)
    &&& m2.info.dom() == (if replaces_start(m, group) {
        m.info.dom().remove(s).insert(p)
    } else {
        m.info.dom().insert(p)
    })
    &&& m2.info[p].facts == facts
    &&& m2.info[p].group == group
    &&& m2.is_group(group)
    &&& m2.nodes[group].region == r
    &&& m2.tabs(group) == (if replaces_start(m, group) {
        seq![p]
    } else {
        m.tabs(group).insert(index, p)
    })
    &&& m2.nodes[group].kind->active == (if replaces_start(m, group) {
        0
    } else {
        index as nat
    })
    &&& panels_stay(m, m2)
    &&& groups_kept(m, m2, Some(group))
    &&& same_outside(m, m2, r)
    &&& m2.dock_size == m.dock_size
    &&& m2.dock_visibility == m.dock_visibility
    &&& m2.links == repaired_links(m2, m.links, None, None, false)
    &&& m2.focus == m.focus
    &&& m2.mru == m.mru
    &&& m2.zoomed == (if m.zoomed == Some(group) {
        m.zoomed
    } else {
        None
    })
}

/// LT-3: what `insert` into `group` leaves alone. In the trees only
/// `group` changes, and only in its panels and its active tab; the roots
/// are the same. The new panel `p` has no mark. Every panel that stays
/// keeps its record with its mark, the focused panel too (LT-20, D99).
pub open spec fn insert_frame(m: LayoutModel, m2: LayoutModel, group: NodeId, p: PanelId) -> bool {
    &&& m2.nodes == m.nodes.insert(group, m2.nodes[group])
    &&& m2.nodes[group].parent == m.nodes[group].parent
    &&& m2.nodes[group].depth == m.nodes[group].depth
    &&& m2.nodes[group].kind->collapsed == m.nodes[group].kind->collapsed
    &&& m2.roots == m.roots
    &&& m2.info[p].opened_by is None
    &&& forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && m2.info.contains_key(q) ==> m2.info[q] == m.info[q]
}

/// Why `insert` was refused.
pub open spec fn insert_err(
    m: LayoutModel,
    group: NodeId,
    index: int,
    facts: PanelFacts,
    next: nat,
    e: EditError,
) -> bool {
    if !m.is_group(group) {
        group_err(m, group, e)
    } else if facts.role is Start {
        e is StartPanel
    } else if index > m.tabs(group).len() {
        e is OutOfRange
    } else {
        e is Exhausted && next == u64::MAX
    }
}

/// What `split_out(p, axis, side)` does (LT-26): the panel set is
/// unchanged, `p` is the single panel of the new tab group `h` beside its
/// old group, which keeps its other panels, and `h` is focused. It is a
/// move of `p`, so `p` loses its mark, and no other mark changes (LT-20,
/// LT-30).
pub open spec fn split_out_post(m: LayoutModel, m2: LayoutModel, p: PanelId, h: NodeId) -> bool {
    let g = m.info[p].group;
    let r = m.nodes[g].region;
    let i = m.tabs(g).index_of(p);
    &&& m2.info.dom() == m.info.dom()
    &&& facts_stay(m, m2)
    &&& m2.info[p].group == h
    &&& forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && q != p ==> m2.info[q].group == m.info[q].group
            && m2.info[q].opened_by == m.info[q].opened_by
    &&& m2.info[p].opened_by is None
    &&& !m.nodes.contains_key(h)
    &&& m2.is_group(h)
    &&& m2.tabs(h) == seq![p]
    &&& m2.nodes[h].region == r
    &&& m2.nodes[h].parent is Some
    &&& m2.nodes[h].parent == m2.nodes[g].parent
    &&& m2.is_group(g)
    &&& m2.tabs(g) == m.tabs(g).remove(i)
    &&& m2.nodes[g].kind->active == active_after_remove(m.nodes[g].kind->active, i as nat)
    &&& groups_kept(m, m2, Some(g))
    &&& same_outside(m, m2, r)
    &&& m2.dock_size == m.dock_size
    &&& m2.links == repaired_links(m2, m.links, None, None, false)
    &&& m2.focus == h
    &&& m2.zoomed is None
    &&& m2.dock_visibility == show_dock(m.dock_visibility, r)
}

/// LT-26: where `split_out` puts the new group and what it leaves alone
/// (L1-9, L1-11). The trees are those of `m` without `p`'s tab
/// ([`nodes_without`]), with the new group `h` beside `p`'s old one by
/// `split`'s rules ([`grown_beside`]): so the group `p` left keeps its
/// collapsed flag, and no weight changes but its own, which it shares with
/// `h`. Focus history, zoom and docks are what [`rest_arrived`] says.
pub open spec fn split_out_frame(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    h: NodeId,
    axis: Axis,
    side: Side,
) -> bool {
    &&& grown_beside(
        over(m, nodes_without(m, p, None)),
        m2,
        m.info[p].group,
        h,
        axis,
        side,
        tabs_of_one(p),
    )
    &&& rest_arrived(m, m2)
}

/// Why `split_out(p, axis, _)` was refused: a stale panel, a start panel,
/// a panel alone in its group, and else what [`beside_err`] says of a new
/// group beside `p`'s group along `axis`, by `split`'s rules (LT-26, L1-7).
/// `p`'s group keeps its other panels, so its weight and depth are those
/// of the arrangement as it is.
pub open spec fn split_out_err(m: LayoutModel, p: PanelId, axis: Axis, e: EditError) -> bool {
    if !m.info.contains_key(p) {
        e is Stale
    } else if m.info[p].facts.role is Start {
        e is StartPanel
    } else if m.tabs(m.info[p].group).len() == 1 {
        e is Alone
    } else {
        beside_err(m, m.info[p].group, axis, e)
    }
}

/// The start panel of tab group `g`, if `g` holds one: then it is `g`'s
/// single panel (WF-10).
pub open spec fn start_of(m: LayoutModel, g: NodeId) -> Option<PanelId> {
    if m.info[m.tabs(g)[0]].facts.role is Start {
        Some(m.tabs(g)[0])
    } else {
        None
    }
}

/// The tabs of `into` after `merge(g, into)`: `g`'s panels, in order,
/// after `into`'s active tab. A start panel is not moved: when `g` holds
/// it nothing arrives, and when `into` holds it the arriving panels take
/// its place (WF-10).
pub open spec fn merged_tabs(m: LayoutModel, g: NodeId, into: NodeId) -> Seq<PanelId> {
    let a = m.nodes[into].kind->active as int;
    if start_of(m, g) is Some {
        m.tabs(into)
    } else if start_of(m, into) is Some {
        m.tabs(g)
    } else {
        m.tabs(into).take(a + 1) + m.tabs(g) + m.tabs(into).skip(a + 1)
    }
}

/// The index in [`merged_tabs`] of the tab in front after `merge(g, into)`:
/// the one that was active in `g`, as after a `join_group` (D331). When `g`
/// holds the start panel nothing arrives, and the tab in front of `into`
/// stays in front.
pub open spec fn merged_active(m: LayoutModel, g: NodeId, into: NodeId) -> nat {
    if start_of(m, g) is Some {
        m.nodes[into].kind->active
    } else if start_of(m, into) is Some {
        m.nodes[g].kind->active
    } else {
        m.nodes[into].kind->active + 1 + m.nodes[g].kind->active
    }
}

/// The start panel that `merge(g, into)` closes, if any.
pub open spec fn merge_closes(m: LayoutModel, g: NodeId, into: NodeId) -> Option<PanelId> {
    if start_of(m, g) is Some {
        start_of(m, g)
    } else {
        start_of(m, into)
    }
}

/// What `merge(g, into)` does (LT-26): `g`'s panels join `into` in order
/// after its active tab, `g` is removed as `close` removes a group, the
/// target links that named `g` name `into`, and `into` is focused. The
/// panel set is unchanged, except that a start panel in either group is
/// closed, not moved (WF-10). The panels that move lose their marks, and no
/// other mark changes (LT-20, LT-30).
///
/// The trees are those `close` leaves when it removes `g`
/// ([`nodes_after_removal`]), so `g`'s weight goes to its sibling, with the
/// tabs of `into` changed and nothing else (L1-12). The tab that was in
/// front in `g` is in front in `into` ([`merged_active`], D331), so a user
/// who merges the focused group faces the same panel (B275); when `g` held
/// the start panel, which is closed, `into`'s own front tab stays. Focus history, zoom and docks are what
/// [`rest_arrived`] says.
pub open spec fn merge_post(m: LayoutModel, m2: LayoutModel, g: NodeId, into: NodeId) -> bool {
    let r = m.nodes[g].region;
    &&& m2.info.dom() == (match merge_closes(m, g, into) {
        Some(s) => m.info.dom().remove(s),
        None => m.info.dom(),
    })
    &&& facts_stay(m, m2)
    &&& forall|q: PanelId| #[trigger]
        m2.info.contains_key(q) ==> m2.info[q].group == (if m.info[q].group == g {
            into
        } else {
            m.info[q].group
        }) && m2.info[q].opened_by == (if m.info[q].group == g {
            None
        } else {
            m.info[q].opened_by
        })
    &&& !m2.nodes.contains_key(g)
    &&& m2.is_group(into)
    &&& m2.tabs(into) == merged_tabs(m, g, into)
    &&& forall|x: NodeId| #[trigger]
        m.is_group(x) && x != g && x != into ==> m2.is_group(x) && m2.tabs(x) == m.tabs(x)
            && m2.nodes[x].region == m.nodes[x].region
    &&& same_outside(m, m2, r)
    &&& m2.dock_size == m.dock_size
    &&& m2.links == repaired_links(m2, m.links, Some(g), Some(into), false)
    &&& m2.focus == into
    &&& m2.nodes == nodes_after_removal(m, g).insert(
        into,
        group_with(
            over(m, nodes_after_removal(m, g)),
            into,
            merged_tabs(m, g, into),
            merged_active(m, g, into),
        ),
    )
    &&& m2.focused_panel() == (if start_of(m, g) is Some {
        m.tabs(into)[m.nodes[into].kind->active as int]
    } else {
        m.tabs(g)[m.nodes[g].kind->active as int]
    })
    &&& rest_arrived(m, m2)
}

/// Why `merge` was refused.
pub open spec fn merge_err(m: LayoutModel, g: NodeId, into: NodeId, e: EditError) -> bool {
    if !m.is_group(g) {
        group_err(m, g, e)
    } else if !m.is_group(into) {
        group_err(m, into, e)
    } else if g == into {
        e is Alone
    } else {
        e is OtherRegion && m.nodes[g].region != m.nodes[into].region
    }
}

/// Whether a role is the start panel's.
pub(crate) fn is_start(role: PanelRole) -> (r: bool)
    ensures
        r == (role is Start),
{
    matches!(role, PanelRole::Start)
}

impl Arena {
    /// `split`: puts a new tab group holding a new panel beside `group`
    /// (LT-3).
    pub(crate) fn split_op(
        &mut self,
        group: NodeId,
        axis: Axis,
        side: Side,
        facts: PanelFacts,
        next_panel: u64,
    ) -> (r: Result<PanelId, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(p) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& old(self)@.is_group(group)
                    &&& split_post(old(self)@, final(self)@, group, p, facts, next_panel as nat)
                    &&& split_frame(old(self)@, final(self)@, group, p, axis, side)
                    &&& next_panel < u64::MAX
                    &&& final(self)@.panels_below(next_panel as nat + 1)
                },
                Err(e) => split_err(old(self)@, group, facts, next_panel as nat, e) && (old(
                    self,
                )@.is_group(group) && facts.role !is Start && next_panel < u64::MAX ==> beside_err(
                    old(self)@,
                    group,
                    axis,
                    e,
                )),
            },
    {
        let ghost m = self@;
        match self.check_group(group) {
            Ok(()) => {},
            Err(e) => {
                return Err(e);
            },
        }
        if is_start(facts.role) {
            return Err(EditError::StartPanel);
        }
        if next_panel == u64::MAX {
            return Err(EditError::Exhausted);
        }
        let p = PanelId { raw: next_panel };
        let h = match self.add_group_beside(group, axis, side, p, facts) {
            Ok(h) => h,
            Err(e) => {
                return Err(e);
            },
        };
        let ghost m1 = self@;
        self.finish(h, None, None, false);
        proof {
            let m2 = self@;
            assert(m2.info.dom() =~= m.info.dom().insert(p));
            assert(m2.info.contains_key(p));
            assert(m1.tabs(h) =~= seq![p]);
            lemma_links_stay(m, m2, false);
            lemma_split_frame(m, m1, m2, group, h, p, facts, axis, side);
        }
        Ok(p)
    }

    /// `insert`: opens a new panel as a tab of `group` and makes it the
    /// active tab (LT-3).
    pub(crate) fn insert_op(
        &mut self,
        facts: PanelFacts,
        group: NodeId,
        index: usize,
        next_panel: u64,
    ) -> (r: Result<PanelId, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(p) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& old(self)@.is_group(group)
                    &&& index <= old(self)@.tabs(group).len()
                    &&& insert_post(
                        old(self)@,
                        final(self)@,
                        group,
                        index as int,
                        p,
                        facts,
                        next_panel as nat,
                    )
                    &&& insert_frame(old(self)@, final(self)@, group, p)
                    &&& next_panel < u64::MAX
                    &&& final(self)@.panels_below(next_panel as nat + 1)
                },
                Err(e) => insert_err(old(self)@, group, index as int, facts, next_panel as nat, e),
            },
    {
        let ghost m = self@;
        match self.check_group(group) {
            Ok(()) => {},
            Err(e) => {
                return Err(e);
            },
        }
        if is_start(facts.role) {
            return Err(EditError::StartPanel);
        }
        if index > self.tab_count(group) {
            return Err(EditError::OutOfRange);
        }
        if next_panel == u64::MAX {
            return Err(EditError::Exhausted);
        }
        let p = PanelId { raw: next_panel };
        let old_focus = self.focus();
        proof {
            m.lemma_node(group);
            m.lemma_tab(group, 0);
        }
        let first = get(&self.tabs(group), 0);
        if is_start(self.panel_facts(first).role) {
            let _r = self.replace_panel(first, p, facts);
            proof {
                assert(m.tabs(group) =~= seq![first]);
                assert(self@.tabs(group) =~= seq![p]);
            }
        } else {
            self.add_panel(group, index, p, facts, index);
        }
        let ghost m1 = self@;
        proof {
            assert forall|x: NodeId| #[trigger] m.is_group(x) implies m1.is_group(x)
                && m1.nodes[x].region == m.nodes[x].region by {}
            lemma_refocus_identity(m, m1);
        }
        self.finish(old_focus, None, None, false);
        let ghost m2 = self@;
        let other_zoom = match self.zoomed() {
            Some(z) => !z.same(group),
            None => false,
        };
        if other_zoom {
            self.unzoom();
        }
        proof {
            let m3 = self@;
            assert(m2.info.dom() =~= m1.info.dom());
            assert(m3.info.contains_key(p));
            assert(same_outside(m, m3, m.nodes[group].region)) by {
                m.lemma_roots();
            }
            lemma_repair_same(m2, m3, m.links, None, None, false);
            lemma_insert_frame(m, m1, m2, m3, group, p);
        }
        Ok(p)
    }

    /// `split_out`: moves panel `p` out of its group into a new group
    /// beside it (LT-26).
    pub(crate) fn split_out_op(&mut self, p: PanelId, axis: Axis, side: Side) -> (r: Result<
        NodeId,
        EditError,
    >)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(h) => final(self).repr_ok() && final(self)@.wf() && old(self)@.info.contains_key(
                    p,
                ) && split_out_post(old(self)@, final(self)@, p, h) && placed_beside(
                    final(self)@,
                    old(self)@.info[p].group,
                    h,
                    axis,
                    side,
                ) && split_fits(old(self)@, old(self)@.info[p].group, axis) && split_out_frame(
                    old(self)@,
                    final(self)@,
                    p,
                    h,
                    axis,
                    side,
                ),
                Err(e) => split_out_err(old(self)@, p, axis, e),
            },
    {
        let ghost m = self@;
        if !self.has_panel(p) {
            return Err(EditError::Stale);
        }
        let facts = self.panel_facts(p);
        if is_start(facts.role) {
            return Err(EditError::StartPanel);
        }
        let g = self.panel_group(p);
        proof {
            m.lemma_panel(p);
        }
        if self.tab_count(g) < 2 {
            return Err(EditError::Alone);
        }
        let (_g, _i) = self.remove_panel(p);
        let ghost m1 = self@;
        let h = match self.add_group_beside(g, axis, side, p, facts) {
            Ok(h) => h,
            Err(e) => {
                return Err(e);
            },
        };
        let ghost m2 = self@;
        self.finish(h, None, None, false);
        proof {
            let m3 = self@;
            lemma_marks_held(m, m2, m3);
            assert(m.tabs(g).index_of(p) == _i as int);
            assert(m1.is_group(g));
            assert(m2.is_group(g));
            assert(m1.tabs(g) == m.tabs(g).remove(_i as int));
            assert forall|x: NodeId| #[trigger]
                m.is_group(x) && Some(x) != Some(g) implies m3.is_group(x) && m3.tabs(x) == m.tabs(
                x,
            ) && m3.nodes[x].kind->active == m.nodes[x].kind->active && m3.nodes[x].region
                == m.nodes[x].region by {
                assert(m1.is_group(x));
            }
            assert(m3.info.dom() =~= m.info.dom());
            assert(m3.info.contains_key(p));
            assert(m2.tabs(h) =~= seq![p]);
            assert(same_outside(m, m1, m.nodes[g].region)) by {
                m.lemma_roots();
            }
            lemma_outside_trans(m, m1, m2, m.nodes[g].region);
            assert(m3.nodes == m2.nodes);
            let left = over(m, nodes_without(m, p, None));
            lemma_nodes_alone(m1, left, m3, g, h, axis, side, tabs_of_one(p));
            assert(m2.dock_visibility =~= docks_left(m, m2));
            lemma_finish_rest(m, m2, m3);
        }
        Ok(h)
    }

    /// `merge`: moves all of `g`'s panels into `into`, after its active
    /// tab, removes `g` and focuses `into` (LT-26).
    pub(crate) fn merge_op(&mut self, g: NodeId, into: NodeId) -> (r: Result<(), EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(()) => final(self).repr_ok() && final(self)@.wf() && old(self)@.is_group(g)
                    && old(self)@.is_group(into) && g != into && merge_post(
                    old(self)@,
                    final(self)@,
                    g,
                    into,
                ),
                Err(e) => merge_err(old(self)@, g, into, e),
            },
    {
        let ghost m = self@;
        match self.check_group(g) {
            Ok(()) => {},
            Err(e) => {
                return Err(e);
            },
        }
        match self.check_group(into) {
            Ok(()) => {},
            Err(e) => {
                return Err(e);
            },
        }
        if g.same(into) {
            return Err(EditError::Alone);
        }
        if !self.region(g).same(self.region(into)) {
            return Err(EditError::OtherRegion);
        }
        proof {
            m.lemma_node(g);
            m.lemma_node(into);
            m.lemma_tab(g, 0);
            m.lemma_tab(into, 0);
            if m.nodes[g].parent is None {
                m.lemma_root_group_alone(g, into);
            }
        }
        let tabs = self.tabs(g);
        // The facts of `g`'s panels, read before the group goes.
        let mut facts: Vec<PanelFacts> = Vec::new();
        let mut k: usize = 0;
        let ghost aged_from_585 = *self;
        while k < tabs.len()
            invariant
                self.aged(aged_from_585),
                k <= tabs@.len(),
                self@ == m,
                self.repr_ok(),
                m.core(),
                m.is_group(g),
                tabs@ == m.tabs(g),
                facts@.len() == k,
                forall|j: int| 0 <= j < k ==> facts@[j] == m.info[#[trigger] tabs@[j]].facts,
            decreases tabs@.len() - k,
        {
            proof {
                m.lemma_tab(g, k as int);
            }
            facts.push(self.panel_facts(get(&tabs, k)));
            k += 1;
        }
        let g_start = is_start(get(&facts, 0).role);
        let _into_len = self.tab_count(into);
        let into_first = get(&self.tabs(into), 0);
        let into_start = is_start(self.panel_facts(into_first).role);
        let a = self.active(into);
        let front = self.active(g);
        let _heir = self.remove_group(g);
        let ghost m1 = self@;
        proof {
            assert forall|q: PanelId| #[trigger]
                m1.info.contains_key(q) implies m.info.contains_key(q) && m1.info[q] == m.info[q]
                && m.info[q].group != g by {
                m.lemma_panel(q);
                if m.info[q].group == g {
                    assert(seq_set(m.tabs(g)).contains(q));
                }
            }
            assert(m1.is_group(into));
            assert(m1.tabs(into) == m.tabs(into));
            assert(m1.info.contains_key(into_first)) by {
                if m.tabs(g).contains(into_first) {
                    let y = choose|y: int| 0 <= y < m.tabs(g).len() && m.tabs(g)[y] == into_first;
                    m.lemma_tab(g, y);
                }
            }
        }
        if !g_start {
            proof {
                assert forall|j: int| 0 <= j < tabs@.len() implies facts@[j].role !is Start by {
                    m.lemma_tab(g, j);
                    if m.info[tabs@[j]].facts.role is Start {
                        assert(m.tabs(g).len() == 1);
                    }
                }
                assert(m.tabs(g).contains(tabs@[0]));
                assert(seq_set(m.tabs(g)).contains(tabs@[0]));
            }
            let mut j: usize = 0;
            if into_start {
                proof {
                    assert(m.tabs(into) =~= seq![into_first]);
                }
                let _r = self.replace_panel(into_first, get(&tabs, 0), get(&facts, 0));
                j = 1;
                proof {
                    assert(self@.tabs(into) =~= tabs@.take(1));
                    assert forall|x: PanelId|
                        seq_set(tabs@.take(1)).contains(x) <==> x == tabs@[0] by {
                        if tabs@.take(1).contains(x) {
                            let y = choose|y: int|
                                0 <= y < tabs@.take(1).len() && tabs@.take(1)[y] == x;
                            assert(y == 0);
                        }
                        assert(tabs@.take(1)[0] == tabs@[0]);
                    }
                    assert(self@.info.dom() =~= m1.info.dom().remove(into_first).union(
                        seq_set(tabs@.take(1)),
                    ));
                }
            } else {
                proof {
                    assert(self@.info.dom() =~= m1.info.dom().union(seq_set(tabs@.take(0))));
                    assert(m.tabs(into).take(a + 1) + tabs@.take(0) + m.tabs(into).skip(a + 1)
                        =~= m.tabs(into));
                }
            }
            let base: usize = if into_start {
                0
            } else {
                a + 1
            };
            let ghost aged_from_673 = *self;
            while j < tabs.len()
                invariant
                    self.aged(aged_from_673),
                    j <= tabs@.len(),
                    self.repr_ok(),
                    self@.core(),
                    m.core(),
                    m.is_group(g),
                    m.is_group(into),
                    g != into,
                    tabs@ == m.tabs(g),
                    tabs@.no_duplicates(),
                    facts@.len() == tabs@.len(),
                    forall|x: int|
                        0 <= x < tabs@.len() ==> m.info.contains_key(#[trigger] tabs@[x])
                            && facts@[x] == m.info[tabs@[x]].facts && facts@[x].role !is Start
                            && m.info[tabs@[x]].group == g && !m1.info.contains_key(tabs@[x]),
                    _into_len == m.tabs(into).len(),
                    into_start ==> base == 0 && j >= 1,
                    !into_start ==> base == a + 1 && a < _into_len && a as nat
                        == m.nodes[into].kind->active,
                    self@.is_group(into),
                    self@.nodes[into].region == m.nodes[into].region,
                    self@.nodes == m1.nodes.insert(
                        into,
                        group_with(m1, into, self@.tabs(into), self@.nodes[into].kind->active),
                    ),
                    self@.tabs(into) == (if into_start {
                        tabs@.take(j as int)
                    } else {
                        m.tabs(into).take(a + 1) + tabs@.take(j as int) + m.tabs(into).skip(a + 1)
                    }),
                    self@.info.contains_key(self@.tabs(into)[0]),
                    self@.info[self@.tabs(into)[0]].facts.role !is Start,
                    self@.info.dom() == (if into_start {
                        m1.info.dom().remove(into_first).union(seq_set(tabs@.take(j as int)))
                    } else {
                        m1.info.dom().union(seq_set(tabs@.take(j as int)))
                    }),
                    forall|q: PanelId| #[trigger]
                        self@.info.contains_key(q) ==> m.info.contains_key(q) && self@.info[q].facts
                            == m.info[q].facts && self@.info[q].group == (if m.info[q].group == g {
                            into
                        } else {
                            m.info[q].group
                        }) && self@.info[q].opened_by == (if m.info[q].group == g {
                            None
                        } else {
                            m.info[q].opened_by
                        }),
                    forall|x: NodeId| #[trigger]
                        m1.nodes.contains_key(x) && x != into ==> self@.nodes.contains_key(x)
                            && self@.nodes[x] == m1.nodes[x],
                    forall|x: NodeId| #[trigger]
                        self@.nodes.contains_key(x) ==> m1.nodes.contains_key(x),
                    self@.roots == m1.roots,
                    self@.dock_size == m1.dock_size,
                    self@.dock_visibility == m1.dock_visibility,
                    self@.links == m1.links,
                    self@.focus == m1.focus,
                    self@.zoomed == m1.zoomed,
                    self@.mru == m1.mru,
                decreases tabs@.len() - j,
            {
                let ghost before = self@;
                let _cur_len = self.tab_count(into);
                proof {
                    lemma_push_contains(tabs@.take(j as int), tabs@[j as int]);
                    assert(tabs@.take(j as int + 1) =~= tabs@.take(j as int).push(tabs@[j as int]));
                    before.lemma_node(into);
                    if tabs@.take(j as int).contains(tabs@[j as int]) {
                        let x = choose|x: int|
                            0 <= x < tabs@.take(j as int).len() && tabs@.take(j as int)[x]
                                == tabs@[j as int];
                        assert(tabs@[x] == tabs@[j as int]);
                    }
                    assert(!before.info.contains_key(tabs@[j as int])) by {
                        assert(!before.info.dom().contains(tabs@[j as int]));
                    }
                    assert(base + j <= _cur_len);
                }
                self.add_panel(into, base + j, get(&tabs, j), get(&facts, j), 0);
                proof {
                    let t = tabs@.take(j as int);
                    if into_start {
                        assert(t.insert(j as int, tabs@[j as int]) =~= tabs@.take(j as int + 1));
                    } else {
                        let left = m.tabs(into).take(a + 1);
                        let right = m.tabs(into).skip(a + 1);
                        assert((left + t + right).insert(a + 1 + j, tabs@[j as int]) =~= left
                            + tabs@.take(j as int + 1) + right);
                    }
                    assert(self@.info.dom() =~= (if into_start {
                        m1.info.dom().remove(into_first).union(seq_set(tabs@.take(j as int + 1)))
                    } else {
                        m1.info.dom().union(seq_set(tabs@.take(j as int + 1)))
                    }));
                    assert(self@.tabs(into)[0] == before.tabs(into)[0] || self@.tabs(into)[0]
                        == tabs@[j as int]);
                }
                j += 1;
            }
            proof {
                assert(tabs@.take(tabs@.len() as int) =~= tabs@);
                self@.lemma_node(into);
                m.lemma_node(g);
            }
            let _now_len = self.tab_count(into);
            proof {
                assert(front < tabs@.len());
                assert(base + front < _now_len);
            }
            // The tab in front of `g` is in front of `into` (D331).
            self.activate(into, base + front);
        }
        let ghost m2 = self@;
        proof {
            assert(m2.nodes[into].kind->active == merged_active(m, g, into));
            assert(m2.nodes =~= m1.nodes.insert(
                into,
                group_with(m1, into, merged_tabs(m, g, into), merged_active(m, g, into)),
            ));
        }
        self.finish(into, Some(g), Some(into), false);
        proof {
            let m3 = self@;
            assert(m3.info.dom() =~= m2.info.dom());
            let want = match merge_closes(m, g, into) {
                Some(s) => m.info.dom().remove(s),
                None => m.info.dom(),
            };
            m.lemma_tab(g, 0);
            m.lemma_tab(into, 0);
            assert forall|q: PanelId| m2.info.dom().contains(q) <==> want.contains(q) by {
                if tabs@.contains(q) {
                    let y = choose|y: int| 0 <= y < tabs@.len() && tabs@[y] == q;
                    m.lemma_tab(g, y);
                }
                if m.info.contains_key(q) {
                    m.lemma_panel(q);
                }
                if g_start {
                    assert(m.tabs(g).len() == 1);
                    if tabs@.contains(q) {
                        let y = choose|y: int| 0 <= y < tabs@.len() && tabs@[y] == q;
                        assert(y == 0);
                    }
                    assert(tabs@.contains(tabs@[0]));
                }
            }
            assert(m2.info.dom() =~= want);
            lemma_merge_post(m, m1, m2, m3, g, into);
        }
        Ok(())
    }
}

/// Repair with no group removed keeps the links as they are, when every
/// panel and tab group that was there still is, with the same facts and
/// groups.
/// [`split_frame`] from what `add_group_beside` and `finish` ensure.
proof fn lemma_split_frame(
    m: LayoutModel,
    m1: LayoutModel,
    m2: LayoutModel,
    group: NodeId,
    h: NodeId,
    p: PanelId,
    facts: PanelFacts,
    axis: Axis,
    side: Side,
)
    requires
        m.wf(),
        m.is_group(group),
        !m.info.contains_key(p),
        beside_post(m, m1, group, h, p, facts),
        placed_beside(m1, group, h, axis, side),
        split_fits(m, group, axis),
        beside_frame(m, m1, group),
        grown_beside(m, m1, group, h, axis, side, tabs_of_one(p)),
        m2.nodes == m1.nodes,
        m2.info.dom() == m1.info.dom(),
        marks_finished(m1, m2),
        m2.mru == mru_after(m1, h),
    ensures
        split_frame(m, m2, group, p, axis, side),
{
    reveal(marks_finished);
    reveal(LayoutModel::marks_wf);
    assert(m1.info.contains_key(p));
    assert(m1.tabs(h) =~= seq![p]);
    assert(m1.mark_ok(p));
    assert forall|q: PanelId| #[trigger] m.info.contains_key(q) implies m2.info[q] == m.info[q] by {
        assert(m.mark_ok(q));
        assert(m1.info.contains_key(q));
        assert(m1.mark_ok(q));
    }
    assert forall|n: NodeId| #[trigger] m2.is_group(n) implies n == h || m.is_group(n) by {
        assert(m1.is_group(n));
    }
    assert forall|x: NodeId| #[trigger] m2.is_split(x) implies m.is_split(x)
        || m2.nodes[group].parent == Some(x) by {
        assert(m1.is_split(x));
    }
    let pred = live_other(m1.nodes, h);
    assert forall|i: int| 0 <= i < m.mru.len() implies pred(#[trigger] m.mru[i]) by {
        assert(m.is_group(m.mru[i]));
    }
    lemma_keep_all(m.mru, pred);
}

/// [`insert_frame`] from what `add_panel` or `replace_panel`, and then
/// `finish` on the group that had focus, ensure. `m1` is the arrangement
/// with the panel in, `m2` the one `finish` leaves and `m3` the one
/// `insert` returns.
proof fn lemma_insert_frame(
    m: LayoutModel,
    m1: LayoutModel,
    m2: LayoutModel,
    m3: LayoutModel,
    group: NodeId,
    p: PanelId,
)
    requires
        m.wf(),
        m.is_group(group),
        !m.info.contains_key(p),
        m1.nodes == m.nodes.insert(group, m1.nodes[group]),
        m1.nodes[group].parent == m.nodes[group].parent,
        m1.nodes[group].depth == m.nodes[group].depth,
        m1.nodes[group].kind is TabGroup,
        m1.nodes[group].kind->collapsed == m.nodes[group].kind->collapsed,
        m1.tabs(group)[m1.nodes[group].kind->active as int] == p,
        m1.roots == m.roots,
        m1.info.contains_key(p),
        m1.info[p].opened_by is None,
        forall|q: PanelId| #[trigger]
            m.info.contains_key(q) ==> (m1.info.contains_key(q) && m1.info[q] == m.info[q]) || (
            !m1.info.contains_key(q) && m.info[q].facts.role is Start),
        m2.info.dom() == m1.info.dom(),
        marks_finished(m1, m2),
        m3.nodes == m1.nodes,
        m3.roots == m1.roots,
        m3.info == m2.info,
    ensures
        insert_frame(m, m3, group, p),
{
    reveal(marks_finished);
    reveal(LayoutModel::marks_wf);
    assert(m1.mark_ok(p));
    assert forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && m3.info.contains_key(q) implies m3.info[q] == m.info[q] by {
        assert(m1.info.contains_key(q));
        assert(m.mark_ok(q));
        assert(m1.mark_ok(q)) by {
            if let Some((o, _)) = m.info[q].opened_by {
                assert(m.info.contains_key(o));
                assert(m1.info.contains_key(o));
            }
        }
    }
}

pub(crate) proof fn lemma_links_stay(m: LayoutModel, m2: LayoutModel, drop_thread: bool)
    requires
        m.links_wf(),
        forall|q: PanelId| #[trigger]
            m.info.contains_key(q) ==> m2.info.contains_key(q) && m2.info[q].facts
                == m.info[q].facts && m2.info[q].group == m.info[q].group,
        forall|x: NodeId| #[trigger] m.is_group(x) ==> m2.is_group(x),
        m2.links == repaired_links(m2, m.links, None, None, drop_thread),
    ensures
        m2.links == m.links,
{
    reveal(LayoutModel::links_wf);
    assert forall|l: Link| #[trigger] m.links.contains(l) implies m2.link_ok(l) by {
        assert(m.link_ok(l));
        match l {
            Link::Target { from, to } => {
                assert(m.info.contains_key(from));
                assert(m.is_group(to));
            },
            Link::Filter { from, to } => {
                assert(m.info.contains_key(from));
                assert(m.info.contains_key(to));
            },
        }
    }
    lemma_repair_identity(m, m2, drop_thread);
}

/// Two edits that each leave everything outside region `r` alone do so
/// together.
pub(crate) proof fn lemma_outside_trans(a: LayoutModel, b: LayoutModel, c: LayoutModel, r: Region)
    requires
        same_outside(a, b, r),
        same_outside(b, c, r),
    ensures
        same_outside(a, c, r),
{
    assert forall|n: NodeId| #[trigger]
        a.nodes.contains_key(n) && a.nodes[n].region != r implies c.nodes.contains_key(n)
        && c.nodes[n] == a.nodes[n] by {
        assert(b.nodes.contains_key(n));
    }
    assert forall|n: NodeId| #[trigger]
        c.nodes.contains_key(n) && c.nodes[n].region != r implies a.nodes.contains_key(n) by {
        assert(b.nodes.contains_key(n));
    }
}

/// The account of `merge` from its steps: `m1` after `g` is removed, `m2`
/// after its panels joined `into`, `m3` after repair.
proof fn lemma_merge_post(
    m: LayoutModel,
    m1: LayoutModel,
    m2: LayoutModel,
    m3: LayoutModel,
    g: NodeId,
    into: NodeId,
)
    requires
        m.wf(),
        m.is_group(g),
        m.is_group(into),
        g != into,
        m.nodes[g].region == m.nodes[into].region,
        removed_post(m, m1, g, heir_of(m, g)),
        m2.is_group(into),
        m2.nodes[into].region == m.nodes[into].region,
        m2.tabs(into) == merged_tabs(m, g, into),
        m2.info.dom() == (match merge_closes(m, g, into) {
            Some(s) => m.info.dom().remove(s),
            None => m.info.dom(),
        }),
        forall|q: PanelId| #[trigger]
            m2.info.contains_key(q) ==> m2.info[q].facts == m.info[q].facts && m2.info[q].group == (
            if m.info[q].group == g {
                into
            } else {
                m.info[q].group
            }) && m2.info[q].opened_by == (if m.info[q].group == g {
                None
            } else {
                m.info[q].opened_by
            }),
        forall|x: NodeId| #[trigger]
            m1.nodes.contains_key(x) && x != into ==> m2.nodes.contains_key(x) && m2.nodes[x]
                == m1.nodes[x],
        forall|x: NodeId| #[trigger] m2.nodes.contains_key(x) ==> m1.nodes.contains_key(x),
        m1.nodes == nodes_after_removal(m, g),
        m2.nodes == m1.nodes.insert(
            into,
            group_with(m1, into, merged_tabs(m, g, into), merged_active(m, g, into)),
        ),
        m2.roots == m1.roots,
        m2.dock_size == m1.dock_size,
        m2.dock_visibility == m1.dock_visibility,
        m2.zoomed == m1.zoomed,
        m2.mru == m1.mru,
        m2.core(),
        m3.zoomed == zoom_after(m2, into),
        m3.mru == mru_after(m2, into),
        m3.dock_visibility == shown_for(m2, into),
        m3.nodes == m2.nodes,
        m3.roots == m2.roots,
        m3.dock_size == m2.dock_size,
        info_kept(m2, m3),
        marks_finished(m2, m3),
        m3.links == repaired_links(m3, m1.links, Some(g), Some(into), false),
        m3.focus == into,
    ensures
        merge_post(m, m3, g, into),
{
    let r = m.nodes[g].region;
    assert(m3.info.dom() =~= m2.info.dom());
    lemma_marks_held(m, m2, m3);
    m.lemma_node(g);
    m.lemma_node(into);
    if m.nodes[g].parent is None {
        m.lemma_root_group_alone(g, into);
    }
    assert(m2.dock_visibility =~= docks_left(m, m2));
    lemma_finish_rest(m, m2, m3);
    assert forall|q: PanelId| #[trigger] m3.info.contains_key(q) implies m3.info[q].group == (
    if m.info[q].group == g {
        into
    } else {
        m.info[q].group
    }) && m3.info[q].opened_by == (if m.info[q].group == g {
        None
    } else {
        m.info[q].opened_by
    }) by {
        assert(m2.info.dom().contains(q));
    }
    assert(facts_stay(m, m3)) by {
        assert forall|q: PanelId| #[trigger]
            m.info.contains_key(q) && m3.info.contains_key(q) implies m3.info[q].facts
            == m.info[q].facts by {
            assert(m2.info.dom().contains(q));
        }
    }
    assert forall|x: NodeId| #[trigger] m.is_group(x) && x != g && x != into implies m3.is_group(x)
        && m3.tabs(x) == m.tabs(x) && m3.nodes[x].region == m.nodes[x].region by {
        assert(m1.is_group(x));
    }
    assert(same_outside(m, m3, r)) by {
        assert forall|n: NodeId| #[trigger]
            m.nodes.contains_key(n) && m.nodes[n].region != r implies m3.nodes.contains_key(n)
            && m3.nodes[n] == m.nodes[n] by {
            assert(m1.nodes.contains_key(n));
        }
        assert forall|n: NodeId| #[trigger]
            m3.nodes.contains_key(n) && m3.nodes[n].region != r implies m.nodes.contains_key(n) by {
            assert(m1.nodes.contains_key(n));
            if n == into {
            } else {
                assert(m2.nodes[n] == m1.nodes[n]);
            }
        }
    }
}

} // verus!
