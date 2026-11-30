// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The edits that close panels, as whole steps on one arrangement: the
//! private tree edits, then repair (LT-4, LT-18, LT-23, LT-33).
//!
//! Each takes a well-formed arrangement to a well-formed one and says what
//! changed. The public methods in `edit` run them on a copy of the current
//! arrangement and install the result, so a step that fails changes
//! nothing (LT-2).
use super::arena::Arena;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::moves::*;
#[cfg(verus_only)]
use super::pick::*;
#[cfg(verus_only)]
use super::repair::*;
#[cfg(verus_only)]
use super::reshape::*;
#[cfg(verus_only)]
use super::shape::{lemma_links_survive_step, links_survive};
#[cfg(verus_only)]
use super::tree::*;
use super::util::get;
#[cfg(verus_only)]
use super::util::*;
#[cfg(verus_only)]
use super::*;
use super::{
    ClosedPanel, ContextKey, EditError, NodeId, PanelAccounts, PanelFacts, PanelId, PanelRole,
    Region,
};
use vstd::prelude::*;

verus! {

/// The entry `close(p)` records at the front of the closed list: the
/// panel's facts, its group and its tab index. A start panel is not
/// recorded (WF-10, LT-4).
pub open spec fn close_entry(m: LayoutModel, p: PanelId) -> Option<ClosedPanel> {
    if m.info[p].facts.role is Start {
        None
    } else {
        Some(
            ClosedPanel {
                facts: m.info[p].facts,
                group: m.info[p].group,
                index: m.tabs(m.info[p].group).index_of(p) as usize,
            },
        )
    }
}

/// `p` is the centre's last panel: the single panel of the centre's only
/// tab group (D29).
pub open spec fn last_centre_panel(m: LayoutModel, p: PanelId) -> bool {
    let g = m.info[p].group;
    m.nodes[g].parent is None && m.nodes[g].region is Centre && m.tabs(g).len() == 1
}

/// Closing `p` removes its tab group: `p` is the group's only panel, and
/// not the centre's last.
pub open spec fn empties_group(m: LayoutModel, p: PanelId) -> bool {
    m.tabs(m.info[p].group).len() == 1 && !last_centre_panel(m, p)
}

/// Where a target link that named the removed group `g` points afterwards
/// (LT-18): the sibling that took `g`'s weight if that is a tab group, and
/// otherwise the tab group of that sibling's subtree at the edge nearest
/// `g` (its last when the sibling came before `g`, its first when after).
/// None when `g` was the last group of its region.
pub open spec fn repair_target(m: LayoutModel, m2: LayoutModel, g: NodeId) -> Option<NodeId> {
    match heir_of(m, g) {
        None => None,
        Some(h) => Some(
            edge_leaf(m2.nodes, h, m.children(m.nodes[g].parent.unwrap()).index_of(g) > 0),
        ),
    }
}

/// Where focus is after the tab group `g` is removed (LT-4). Focus stays
/// when it was elsewhere. Otherwise it goes to the most recent live group
/// of `g`'s region in the focus history, else to the first tab group of the
/// sibling that took `g`'s space; and from a dock that `g` left empty, to
/// the most recent live group of any region, else the centre's first tab
/// group.
pub open spec fn focus_after_removal(m: LayoutModel, m2: LayoutModel, g: NodeId) -> NodeId {
    if m.focus != g {
        m.focus
    } else {
        match heir_of(m, g) {
            Some(h) => match first_such(
                m.mru,
                pick_pred(m2.nodes, Some(m.nodes[g].region), None, false),
            ) {
                Some(x) => x,
                None => edge_leaf(m2.nodes, h, false),
            },
            None => match first_such(m.mru, pick_pred(m2.nodes, None, None, false)) {
                Some(x) => x,
                None => edge_leaf(m2.nodes, m2.roots[Region::Centre], false),
            },
        }
    }
}

/// What `close(p)` does to the arrangement (LT-4, LT-11, LT-18, LT-23).
///
/// Exactly `p` leaves the panel set, and one fresh start panel joins it
/// when `p` was the centre's last panel. Every other panel keeps its facts
/// and its group. Nothing outside `p`'s region changes. When `p` was its
/// group's only panel the group is removed: a dock left empty has no tree
/// and is hidden, the target links that named the group are repaired, and
/// focus moves as [`focus_after_removal`] says. Otherwise the group keeps
/// its other panels in order, with the tab before `p` active if `p` was.
pub open spec fn close_post(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
) -> bool {
    let g = m.info[p].group;
    let r = m.nodes[g].region;
    let i = m.tabs(g).index_of(p);
    &&& (start is Some <==> last_centre_panel(m, p))
    &&& match start {
        None => m2.info.dom() == m.info.dom().remove(p),
        Some(s) => s.spec_raw() == next && !m.info.contains_key(s) && m2.info.dom()
            == m.info.dom().remove(p).insert(s) && m2.info[s].facts == start_facts(start_key)
            && m2.info[s].group == g,
    }
    &&& forall|q: PanelId| #[trigger]
        m2.info.contains_key(q) && m.info.contains_key(q) ==> m2.info[q].facts == m.info[q].facts
            && m2.info[q].group == m.info[q].group
    &&& same_outside(m, m2, r)
    &&& m2.dock_size == m.dock_size
    &&& groups_kept(m, m2, Some(g))
    &&& if empties_group(m, p) {
        &&& !m2.nodes.contains_key(g)
        &&& (m.nodes[g].parent is None ==> !m2.roots.contains_key(r)
            && m2.dock_visibility[r] is Hidden)
        &&& m2.links == repaired_links(m2, m.links, Some(g), repair_target(m, m2, g), true)
        &&& m2.focus == focus_after_removal(m, m2, g)
    } else {
        &&& m2.is_group(g)
        &&& m2.nodes[g].region == r
        &&& m2.tabs(g) == (match start {
            Some(s) => m.tabs(g).update(i, s),
            None => m.tabs(g).remove(i),
        })
        &&& m2.nodes[g].kind->active == (match start {
            Some(s) => m.nodes[g].kind->active,
            None => active_after_remove(m.nodes[g].kind->active, i as nat),
        })
        &&& m2.links == repaired_links(m2, m.links, None, None, true)
        &&& m2.focus == m.focus
        &&& m2.dock_visibility == m.dock_visibility
    }
}

/// Why `close(p)` was refused.
pub open spec fn close_err(m: LayoutModel, p: PanelId, next: nat, e: EditError) -> bool {
    &&& (e is Stale <==> !m.info.contains_key(p))
    &&& (e is LastPanel ==> m.info[p].facts.role is Start && last_centre_panel(m, p))
    &&& (e is Exhausted ==> next == u64::MAX)
    &&& (e is Stale || e is LastPanel || e is Exhausted)
}

/// What closing each of `victims`, in order, does (LT-4, LT-33): exactly
/// those panels leave the panel set, every panel that stays keeps its facts
/// and its group, any panel that joins is a fresh start panel, and nothing
/// outside region `r` changes (LT-15).
pub open spec fn close_all_post(
    m: LayoutModel,
    m2: LayoutModel,
    victims: Seq<PanelId>,
    r: Region,
    next: nat,
    next2: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
) -> bool {
    &&& closed_set_post(m, m2, victims, r, next, next2, start_key)
    &&& (start is None ==> next2 == next)
    &&& (start matches Some(s) ==> m2.info.contains_key(s) && !m.info.contains_key(s))
}

/// What closing each of `victims` does to the panel set, the trees and
/// the links: [`close_all_post`] without the account of a start panel.
/// The links are those of the panels and groups that stay (LT-18).
pub open spec fn closed_set_post(
    m: LayoutModel,
    m2: LayoutModel,
    victims: Seq<PanelId>,
    r: Region,
    next: nat,
    next2: nat,
    start_key: ContextKey,
) -> bool {
    &&& forall|q: PanelId| #[trigger]
        m.info.contains_key(q) ==> (m2.info.contains_key(q) <==> !victims.contains(q))
    &&& forall|q: PanelId| #[trigger]
        m2.info.contains_key(q) && !m.info.contains_key(q) ==> next <= q.spec_raw() < next2
            && m2.info[q].facts == start_facts(start_key)
    &&& survivors_stay(m, m2)
    &&& next <= next2
    &&& same_outside(m, m2, r)
    &&& m2.dock_size == m.dock_size
    &&& links_survive(m, m2)
}

/// Every panel that is in both arrangements has the same facts and is in
/// the same tab group, in the same region (LT-11, LT-13).
pub open spec fn survivors_stay(m: LayoutModel, m2: LayoutModel) -> bool {
    forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && m2.info.contains_key(q) ==> m2.info[q].facts == m.info[q].facts
            && m2.info[q].group == m.info[q].group && m2.nodes[m2.info[q].group].region
            == m.nodes[m.info[q].group].region
}

/// What closing a panel returns to the public edit: the start panel it
/// made, if any, and the entry for the closed list, if any.
pub(crate) struct CloseOut {
    pub start: Option<PanelId>,
    pub entry: Option<ClosedPanel>,
}

/// What closing several panels returns to the public edit: the start panel
/// made, if any, the entries for the closed list in the order the panels
/// closed, and the panel counter afterwards.
pub(crate) struct ClosedMany {
    pub start: Option<PanelId>,
    pub entries: Vec<ClosedPanel>,
    pub next_panel: u64,
}

impl Arena {
    /// Closes panel `p` (LT-4). A start panel that is the centre's only
    /// panel is refused with `LastPanel`; the centre's last other panel is
    /// replaced by a fresh start panel with the ID `next_panel`.
    pub(crate) fn close_op(&mut self, p: PanelId, next_panel: u64, start: ContextKey) -> (r: Result<
        CloseOut,
        EditError,
    >)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(out) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& old(self)@.info.contains_key(p)
                    &&& close_post(old(self)@, final(self)@, p, next_panel as nat, start, out.start)
                    &&& out.entry == close_entry(old(self)@, p)
                    &&& (out.start is Some ==> next_panel < u64::MAX)
                    &&& final(self)@.panels_below(
                        next_panel as nat + if out.start is Some {
                            1nat
                        } else {
                            0nat
                        },
                    )
                },
                Err(e) => close_err(old(self)@, p, next_panel as nat, e),
            },
    {
        let ghost m = self@;
        if !self.has_panel(p) {
            return Err(EditError::Stale);
        }
        proof {
            m.lemma_panel(p);
        }
        let facts = self.panel_facts(p);
        let g = self.panel_group(p);
        let old_focus = self.focus();
        let region = self.region(g);
        let par = self.parent(g);
        let len = self.tab_count(g);
        let is_start = matches!(facts.role, PanelRole::Start);
        proof {
            let tabs = m.tabs(g);
            let x = choose|x: int| 0 <= x < tabs.len() && tabs[x] == p;
            assert(tabs.index_of(p) == x);
        }
        if len >= 2 {
            let (_g, i) = self.remove_panel(p);
            let ghost m1 = self@;
            self.finish(old_focus, None, None, true);
            proof {
                assert(m.tabs(g).index_of(p) == i as int);
                assert(self@.info.dom() =~= m.info.dom().remove(p));
                assert(same_outside(m, self@, m.nodes[g].region)) by {
                    m.lemma_roots();
                }
            }
            Ok(CloseOut { start: None, entry: Some(ClosedPanel { facts, group: g, index: i }) })
        } else {
            let last_centre = par.is_none() && matches!(region, Region::Centre);
            if last_centre {
                if is_start {
                    return Err(EditError::LastPanel);
                }
                if next_panel == u64::MAX {
                    return Err(EditError::Exhausted);
                }
                let s = PanelId { raw: next_panel };
                let sf = PanelFacts {
                    context: start,
                    role: PanelRole::Start,
                    accounts: PanelAccounts::NoAccount,
                    per_room: false,
                };
                let _r = self.replace_panel(p, s, sf);
                let ghost m1 = self@;
                self.finish(old_focus, None, None, true);
                proof {
                    assert(_r.1 == 0);
                    assert(self@.info.dom() =~= m.info.dom().remove(p).insert(s));
                    assert(self@.info.contains_key(s));
                    assert(same_outside(m, self@, m.nodes[g].region)) by {
                        m.lemma_roots();
                    }
                }
                Ok(
                    CloseOut {
                        start: Some(s),
                        entry: Some(ClosedPanel { facts, group: g, index: 0 }),
                    },
                )
            } else {
                let heir = self.remove_group(g);
                let ghost m1 = self@;
                let q = if old_focus.same(g) {
                    match heir {
                        Some((h, _before)) => match self.mru_pick(Some(region), None, false) {
                            Some(x) => x,
                            None => self.edge_leaf(h, false),
                        },
                        None => if let Some(x) = self.mru_pick(None, None, false) {
                            x
                        } else {
                            proof {
                                m1.lemma_roots();
                            }
                            match self.root(Region::Centre) {
                                Some(c) => self.edge_leaf(c, false),
                                None => old_focus,
                            }
                        },
                    }
                } else {
                    old_focus
                };
                let mut replacement: Option<NodeId> = None;
                if let Some((h, before)) = heir {
                    replacement = Some(self.edge_leaf(h, before));
                }
                proof {
                    if m.nodes[g].parent is None {
                        assert(m.nodes.contains_key(q));
                        if m.nodes[q].region == m.nodes[g].region {
                            m.lemma_root_group_alone(g, q);
                        }
                    }
                }
                self.finish(q, Some(g), replacement, true);
                proof {
                    assert(m.tabs(g) =~= seq![p]);
                    assert(self@.info.dom() =~= m.info.dom().remove(p)) by {
                        assert forall|x: PanelId|
                            super::util::seq_set(m.tabs(g)).contains(x) <==> x == p by {
                            if m.tabs(g).contains(x) {
                                let k = choose|k: int|
                                    0 <= k < m.tabs(g).len() && m.tabs(g)[k] == x;
                                assert(k == 0);
                            }
                            assert(m.tabs(g)[0] == p);
                        }
                    }
                    assert(same_outside(m, self@, m.nodes[g].region));
                    assert(groups_kept(m, self@, Some(g)));
                }
                Ok(
                    CloseOut {
                        start: None,
                        entry: if is_start {
                            None
                        } else {
                            Some(ClosedPanel { facts, group: g, index: 0 })
                        },
                    },
                )
            }
        }
    }
}

impl Arena {
    /// Closes each of `victims` in order, by `close`'s rules. They are
    /// distinct panels of region `r`.
    pub(crate) fn close_all(
        &mut self,
        victims: &Vec<PanelId>,
        Ghost(r): Ghost<Region>,
        next_panel: u64,
        start_key: ContextKey,
    ) -> (res: Result<ClosedMany, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
            victims@.no_duplicates(),
            forall|i: int|
                0 <= i < victims@.len() ==> old(self)@.info.contains_key(#[trigger] victims@[i])
                    && old(self)@.panel_region(victims@[i]) == r,
        ensures
            final(self).aged(*old(self)),
            match res {
                Ok(out) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& close_all_post(
                        old(self)@,
                        final(self)@,
                        victims@,
                        r,
                        next_panel as nat,
                        out.next_panel as nat,
                        start_key,
                        out.start,
                    )
                    &&& final(self)@.panels_below(out.next_panel as nat)
                    &&& forall|i: int|
                        0 <= i < out.entries@.len() ==> (
                        #[trigger] out.entries@[i]).facts.role !is Start
                },
                Err(e) => e is Stale || e is LastPanel || e is Exhausted,
            },
    {
        let ghost m = self@;
        let mut np = next_panel;
        let mut start: Option<PanelId> = None;
        let mut entries: Vec<ClosedPanel> = Vec::new();
        let mut k: usize = 0;
        let ghost aged_from_448 = *self;
        proof {
            reveal(LayoutModel::links_wf);
            assert(links_survive(m, m)) by {
                assert forall|from: PanelId, to: NodeId| #[trigger]
                    m.links.contains(Link::Target { from, to }) implies m.is_group(to) by {
                    assert(m.link_ok(Link::Target { from, to }));
                }
            }
        }
        while k < victims.len()
            invariant
                self.aged(aged_from_448),
                self.aged(*old(self)),
                m == old(self)@,
                links_survive(m, self@),
                k <= victims@.len(),
                self.repr_ok(),
                self@.wf(),
                m.wf(),
                m.panels_below(next_panel as nat),
                self@.panels_below(np as nat),
                next_panel <= np,
                victims@.no_duplicates(),
                forall|i: int|
                    0 <= i < victims@.len() ==> m.info.contains_key(#[trigger] victims@[i])
                        && m.panel_region(victims@[i]) == r,
                forall|q: PanelId| #[trigger]
                    m.info.contains_key(q) ==> (self@.info.contains_key(q) <==> !victims@.take(
                        k as int,
                    ).contains(q)),
                forall|q: PanelId| #[trigger]
                    self@.info.contains_key(q) && !m.info.contains_key(q) ==> next_panel
                        <= q.spec_raw() < np && self@.info[q].facts == start_facts(start_key),
                survivors_stay(m, self@),
                start is None ==> np == next_panel,
                start matches Some(s) ==> self@.info.contains_key(s) && !m.info.contains_key(s),
                same_outside(m, self@, r),
                self@.dock_size == m.dock_size,
                forall|i: int|
                    0 <= i < entries@.len() ==> (#[trigger] entries@[i]).facts.role !is Start,
            decreases victims@.len() - k,
        {
            let p = get(victims, k);
            let ghost c = self@;
            let ghost before = *self;
            proof {
                lemma_push_contains(victims@.take(k as int), p);
                assert(victims@.take(k as int + 1) =~= victims@.take(k as int).push(p));
                if victims@.take(k as int).contains(p) {
                    let x = choose|x: int|
                        0 <= x < victims@.take(k as int).len() && victims@.take(k as int)[x] == p;
                    assert(victims@[x] == victims@[k as int]);
                }
                assert(c.info.contains_key(p));
                c.lemma_panel(p);
            }
            let out = match self.close_op(p, np, start_key) {
                Ok(out) => out,
                Err(e) => {
                    return Err(e);
                },
            };
            proof {
                let c2 = self@;
                let g = c.info[p].group;
                assert(c.nodes[g].region == r);
                lemma_outside_trans(m, c, c2, r);
                assert forall|q: PanelId| #[trigger]
                    m.info.contains_key(q) && c2.info.contains_key(q) implies c2.info[q].facts
                    == m.info[q].facts && c2.info[q].group == m.info[q].group
                    && c2.nodes[c2.info[q].group].region == m.nodes[m.info[q].group].region by {
                    assert(c.info.contains_key(q));
                    c.lemma_panel(q);
                    c2.lemma_panel(q);
                    let gq = c.info[q].group;
                    if gq == g {
                    } else {
                        assert(c.is_group(gq));
                    }
                }
                before.lemma_dead_not_live();
                self.lemma_dead_not_live();
                assert forall|n: NodeId| #[trigger]
                    c2.nodes.contains_key(n) && m.nodes.contains_key(
                        n,
                    ) implies c.nodes.contains_key(n) by {
                    if !c.nodes.contains_key(n) {
                        assert(before.dead().contains(n));
                        assert(self.dead().contains(n));
                    }
                }
                assert forall|x: NodeId| #[trigger]
                    c.is_group(x) && c2.nodes.contains_key(x) implies c2.is_group(x) by {}
                if empties_group(c, p) {
                    lemma_links_survive_step(m, c, c2, Some(g), repair_target(c, c2, g));
                } else {
                    lemma_links_survive_step(m, c, c2, None, None);
                }
            }
            if let Some(e) = out.entry {
                entries.push(e);
            }
            if let Some(s) = out.start {
                start = Some(s);
                np += 1;
            }
            k += 1;
        }
        proof {
            assert(victims@.take(victims@.len() as int) =~= victims@);
        }
        Ok(ClosedMany { start, entries, next_panel: np })
    }

    /// `close_group`: closes every panel of `g` (LT-33).
    pub(crate) fn close_group_op(
        &mut self,
        g: NodeId,
        next_panel: u64,
        start_key: ContextKey,
    ) -> (res: Result<ClosedMany, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
        ensures
            final(self).aged(*old(self)),
            match res {
                Ok(out) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& old(self)@.is_group(g)
                    &&& close_all_post(
                        old(self)@,
                        final(self)@,
                        old(self)@.tabs(g),
                        old(self)@.nodes[g].region,
                        next_panel as nat,
                        out.next_panel as nat,
                        start_key,
                        out.start,
                    )
                    &&& final(self)@.panels_below(out.next_panel as nat)
                    &&& forall|i: int|
                        0 <= i < out.entries@.len() ==> (
                        #[trigger] out.entries@[i]).facts.role !is Start
                },
                Err(e) => if old(self)@.is_group(g) {
                    e is Stale || e is LastPanel || e is Exhausted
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
        let victims = self.tabs(g);
        proof {
            m.lemma_node(g);
            assert forall|i: int| 0 <= i < victims@.len() implies m.info.contains_key(
                #[trigger] victims@[i],
            ) && m.panel_region(victims@[i]) == m.nodes[g].region by {
                m.lemma_tab(g, i);
            }
        }
        self.close_all(&victims, Ghost(m.nodes[g].region), next_panel, start_key)
    }

    /// `close_other_tabs`: closes every panel of `g` but its active one
    /// (LT-33).
    pub(crate) fn close_other_tabs_op(
        &mut self,
        g: NodeId,
        next_panel: u64,
        start_key: ContextKey,
    ) -> (res: Result<ClosedMany, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
        ensures
            final(self).aged(*old(self)),
            match res {
                Ok(out) => {
                    let m = old(self)@;
                    let a = m.nodes[g].kind->active as int;
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& m.is_group(g)
                    &&& close_all_post(
                        m,
                        final(self)@,
                        m.tabs(g).remove(a),
                        m.nodes[g].region,
                        next_panel as nat,
                        out.next_panel as nat,
                        start_key,
                        out.start,
                    )
                    &&& final(self)@.panels_below(out.next_panel as nat)
                    &&& forall|i: int|
                        0 <= i < out.entries@.len() ==> (
                        #[trigger] out.entries@[i]).facts.role !is Start
                },
                Err(e) => if old(self)@.is_group(g) {
                    e is Stale || e is LastPanel || e is Exhausted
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
        let mut victims = self.tabs(g);
        let a = self.active(g);
        proof {
            m.lemma_node(g);
            lemma_remove_props(m.tabs(g), a as int);
        }
        let _kept = super::util::vec_remove(&mut victims, a);
        proof {
            assert forall|i: int| 0 <= i < victims@.len() implies m.info.contains_key(
                #[trigger] victims@[i],
            ) && m.panel_region(victims@[i]) == m.nodes[g].region by {
                let j = if i < a {
                    i
                } else {
                    i + 1
                };
                assert(victims@[i] == m.tabs(g)[j]);
                m.lemma_tab(g, j);
            }
        }
        self.close_all(&victims, Ghost(m.nodes[g].region), next_panel, start_key)
    }

    /// `close_others`: closes every panel of `g`'s region that is not in
    /// `g` (LT-15). Other regions are unchanged.
    pub(crate) fn close_others_op(
        &mut self,
        g: NodeId,
        next_panel: u64,
        start_key: ContextKey,
    ) -> (res: Result<ClosedMany, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
        ensures
            final(self).aged(*old(self)),
            match res {
                Ok(out) => {
                    let m = old(self)@;
                    let r = m.nodes[g].region;
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& m.is_group(g)
                    &&& forall|q: PanelId| #[trigger]
                        m.info.contains_key(q) ==> (final(self)@.info.contains_key(q) <==> (
                        m.panel_region(q) != r || m.info[q].group == g))
                    &&& forall|q: PanelId| #[trigger]
                        final(self)@.info.contains_key(q) && !m.info.contains_key(q)
                            ==> next_panel as nat <= q.spec_raw() < out.next_panel as nat
                    &&& survivors_stay(m, final(self)@)
                    &&& same_outside(m, final(self)@, r)
                    &&& final(self)@.dock_size == m.dock_size
                    &&& next_panel <= out.next_panel
                    &&& final(self)@.panels_below(out.next_panel as nat)
                    &&& forall|i: int|
                        0 <= i < out.entries@.len() ==> (
                        #[trigger] out.entries@[i]).facts.role !is Start
                },
                Err(e) => if old(self)@.is_group(g) {
                    e is Stale || e is LastPanel || e is Exhausted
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
        let all = self.panel_ids();
        let ghost pred = |q: PanelId| m.panel_region(q) == region && m.info[q].group != g;
        let mut victims: Vec<PanelId> = Vec::new();
        let mut k: usize = 0;
        while k < all.len()
            invariant
                k <= all@.len(),
                self@ == m,
                self.repr_ok(),
                m.core(),
                forall|q: PanelId| all@.contains(q) <==> m.info.contains_key(q),
                pred == |q: PanelId| m.panel_region(q) == region && m.info[q].group != g,
                victims@ == keep(all@.take(k as int), pred),
            decreases all@.len() - k,
        {
            let q = get(&all, k);
            proof {
                assert(all@.contains(all@[k as int]));
                lemma_keep_step(all@, pred, k as int);
                m.lemma_panel(q);
            }
            let gq = self.panel_group(q);
            if self.region(gq).same(region) && !gq.same(g) {
                victims.push(q);
            }
            k += 1;
        }
        proof {
            assert(all@.take(all@.len() as int) =~= all@);
            lemma_keep_no_duplicates(all@, pred);
            assert forall|i: int| 0 <= i < victims@.len() implies m.info.contains_key(
                #[trigger] victims@[i],
            ) && m.panel_region(victims@[i]) == region by {
                lemma_keep_contains(all@, pred, victims@[i]);
                assert(victims@.contains(victims@[i]));
            }
            assert forall|q: PanelId| #[trigger] m.info.contains_key(q) implies (victims@.contains(
                q,
            ) <==> pred(q)) by {
                lemma_keep_contains(all@, pred, q);
            }
        }
        self.close_all(&victims, Ghost(region), next_panel, start_key)
    }
}

} // verus!
