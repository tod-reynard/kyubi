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
use super::edit::{close_group_err, close_group_refused, entry_seq};
#[cfg(verus_only)]
use super::frame::*;
#[cfg(verus_only)]
use super::geometry::is_reading_order;
#[cfg(verus_only)]
use super::load::not_node;
#[cfg(verus_only)]
use super::local::{lemma_expanded_below, lemma_other_group};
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
use super::trace::*;
#[cfg(verus_only)]
use super::tree::*;
#[cfg(verus_only)]
use super::util::*;
use super::util::{get, vec_append};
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
/// the most recent live group that is not in a hidden dock, else to the
/// centre's first tab group. So it never shows a dock the user has hidden
/// (WF-15, B274): `g`'s own region is not hidden, since focus was in it.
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
            None => match first_such(m.mru, shown_group(m2.nodes, m.dock_visibility)) {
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
            && m2.info[s].group == g && m2.info[s].opened_by is None,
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

/// LT-4: the trees after `close(p)`, and what it leaves of focus history,
/// zoom, docks and marks.
///
/// When `p` was its group's only panel and not the centre's last, the
/// group is removed and the nodes are those of [`nodes_after_removal`]: a
/// split left with one child is replaced in its parent by that child, and
/// in a split that keeps more the removed group's weight goes to its
/// sibling. Otherwise only `p`'s group changes, and only in its panels and
/// its active tab: every other node, the roots, the focus history and the
/// zoom are as they were. Focus that was on a removed group with a sibling
/// stays in the group's region. Every other panel keeps its mark, unless
/// `p` opened it: a preview that focus falls on is a preview still (LT-20,
/// D99). Either way the rest is what [`rest_after`] says (L1-11): so the
/// close of a zoomed group ends the zoom and the close of any other does
/// not, the focus history loses the removed group and keeps its order, and
/// no dock changes but one left empty, which is hidden. No dock is shown
/// (B274).
pub open spec fn close_frame(m: LayoutModel, m2: LayoutModel, p: PanelId) -> bool {
    let g = m.info[p].group;
    &&& marks_stay(m, m2)
    &&& rest_after(m, m2)
    &&& if empties_group(m, p) {
        &&& m2.nodes == nodes_after_removal(m, g)
        &&& (m.focus == g && m.nodes[g].parent is Some ==> m2.nodes[m2.focus].region
            == m.nodes[g].region)
    } else {
        &&& m2.nodes == m.nodes.insert(g, m2.nodes[g])
        &&& m2.nodes[g].parent == m.nodes[g].parent
        &&& m2.nodes[g].depth == m.nodes[g].depth
        &&& m2.nodes[g].kind->collapsed == m.nodes[g].kind->collapsed
        &&& m2.roots == m.roots
        &&& m2.mru == m.mru
        &&& m2.zoomed == m.zoomed
    }
}

/// Why `close(p)` was refused: `Stale` exactly when `p` is not a panel of
/// the workspace (LT-10), `LastPanel` only for the start panel that is the
/// centre's last panel, and `Exhausted` only for another panel that is the
/// centre's last, when the counter cannot give the start panel that would
/// take its place.
pub open spec fn close_err(m: LayoutModel, p: PanelId, next: nat, e: EditError) -> bool {
    &&& (e is Stale <==> !m.info.contains_key(p))
    &&& (e is LastPanel ==> m.info[p].facts.role is Start && last_centre_panel(m, p))
    &&& (e is Exhausted ==> next == u64::MAX && m.info[p].facts.role !is Start && last_centre_panel(
        m,
        p,
    ))
    &&& (e is Stale || e is LastPanel || e is Exhausted)
}

/// Every panel of the centre is one of `ps`.
pub open spec fn centre_within(m: LayoutModel, ps: Seq<PanelId>) -> bool {
    forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && m.panel_region(q) is Centre ==> ps.contains(q)
}

/// Why closing each of `victims` was refused: `LastPanel` only when one of
/// them is a start panel, and `Exhausted` only when they are every panel of
/// the centre and the counter cannot give the start panel that would take
/// their place. No other error is returned.
pub open spec fn close_all_err(
    m: LayoutModel,
    victims: Seq<PanelId>,
    next: nat,
    e: EditError,
) -> bool {
    &&& (e is LastPanel || e is Exhausted)
    &&& (e is LastPanel ==> exists|i: int|
        0 <= i < victims.len() && m.info[#[trigger] victims[i]].facts.role is Start)
    &&& (e is Exhausted ==> next == u64::MAX && centre_within(m, victims))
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
                    &&& close_frame(old(self)@, final(self)@, p)
                    &&& out.entry == close_entry(old(self)@, p)
                    &&& !(old(self)@.info[p].facts.role is Start && last_centre_panel(
                        old(self)@,
                        p,
                    ))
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
            proof {
                assert forall|x: NodeId| #[trigger] m.is_group(x) implies m1.is_group(x)
                    && m1.nodes[x].region == m.nodes[x].region by {}
                lemma_refocus_identity(m, m1);
            }
            self.finish(old_focus, None, None, true);
            proof {
                lemma_marks_left(m, m1, self@);
                assert(m1.dock_visibility =~= docks_left(m, m1));
                lemma_finish_rest(m, m1, self@);
                assert(m.tabs(g).index_of(p) == i as int);
                assert(self@.info.dom() =~= m.info.dom().remove(p));
                assert(same_outside(m, self@, m.nodes[g].region)) by {
                    m.lemma_roots();
                }
                assert(self@.nodes =~= m.nodes.insert(g, self@.nodes[g]));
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
                proof {
                    assert forall|x: NodeId| #[trigger] m.is_group(x) implies m1.is_group(x)
                        && m1.nodes[x].region == m.nodes[x].region by {}
                    lemma_refocus_identity(m, m1);
                }
                self.finish(old_focus, None, None, true);
                proof {
                    lemma_marks_left(m, m1, self@);
                    assert(_r.1 == 0);
                    assert(m1.dock_visibility =~= docks_left(m, m1));
                    lemma_finish_rest(m, m1, self@);
                    assert(self@.info.dom() =~= m.info.dom().remove(p).insert(s));
                    assert(self@.info.contains_key(s));
                    assert(same_outside(m, self@, m.nodes[g].region)) by {
                        m.lemma_roots();
                    }
                    assert(self@.nodes =~= m.nodes.insert(g, self@.nodes[g]));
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
                        None => if let Some(x) = self.mru_pick_shown() {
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
                        // The dock `g` left is the only one whose
                        // visibility changed, and no group is left in it.

                        let was = shown_group(m1.nodes, m.dock_visibility);
                        let now = shown_group(m1.nodes, m1.dock_visibility);
                        assert forall|i: int| 0 <= i < m.mru.len() implies was(#[trigger] m.mru[i])
                            == now(m.mru[i]) by {
                            let x = m.mru[i];
                            if m1.nodes.contains_key(x) && m.nodes[x].region == m.nodes[g].region {
                                m.lemma_root_group_alone(g, x);
                            }
                        }
                        lemma_first_such_agree(m.mru, was, now);
                    }
                    assert(not_hidden(m1.dock_visibility, m1.nodes[q].region));
                }
                self.finish(q, Some(g), replacement, true);
                proof {
                    lemma_marks_left(m, m1, self@);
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
                    assert(m1.dock_visibility =~= docks_left(m, m1));
                    lemma_finish_rest(m, m1, self@);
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
                    &&& exists|t: CloseTrace| #[trigger]
                        closes_in_order(
                            t,
                            old(self)@,
                            final(self)@,
                            victims@,
                            next_panel as nat,
                            out.next_panel as nat,
                            start_key,
                        ) && out.entries@ == trace_entries(t, victims@, victims@.len() as int)
                    &&& (victims@.len() == 0 ==> final(self)@ == old(self)@)
                    &&& (victims@.len() > 0 ==> !(old(self)@.info[victims@[0]].facts.role is Start
                        && last_centre_panel(old(self)@, victims@[0])))
                },
                Err(e) => {
                    &&& close_all_err(old(self)@, victims@, next_panel as nat, e)
                    &&& centre_within(old(self)@, victims@)
                    &&& (e is Exhausted ==> exists|i: int|
                        0 <= i < victims@.len() && old(
                            self,
                        )@.info[#[trigger] victims@[i]].facts.role !is Start)
                },
            },
    {
        let ghost m = self@;
        let mut np = next_panel;
        let mut start: Option<PanelId> = None;
        let mut entries: Vec<ClosedPanel> = Vec::new();
        let mut k: usize = 0;
        let ghost aged_from_448 = *self;
        let ghost mut t = CloseTrace {
            mids: seq![m],
            starts: Seq::empty(),
            nexts: seq![next_panel as nat],
        };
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
                k == 0 ==> self@ == m,
                k > 0 ==> !(m.info[victims@[0]].facts.role is Start && last_centre_panel(
                    m,
                    victims@[0],
                )),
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
                trace_upto(
                    t,
                    m,
                    self@,
                    victims@,
                    k as int,
                    next_panel as nat,
                    np as nat,
                    start_key,
                ),
                entries@ == trace_entries(t, victims@, k as int),
            decreases victims@.len() - k,
        {
            let p = get(victims, k);
            let ghost c = self@;
            let ghost before = *self;
            let ghost entries0 = entries@;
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
                    proof {
                        lemma_close_all_err(
                            m,
                            c,
                            victims@,
                            k as int,
                            next_panel as nat,
                            np as nat,
                            start_key,
                            start,
                            e,
                        );
                    }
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
                t =
                lemma_trace_push(
                    t,
                    m,
                    c,
                    c2,
                    victims@,
                    k as int,
                    next_panel as nat,
                    np as nat,
                    start_key,
                    out.start,
                );
            }
            if let Some(e) = out.entry {
                entries.push(e);
            }
            proof {
                assert(entries@ =~= entries0 + entry_seq(out.entry));
            }
            if let Some(s) = out.start {
                start = Some(s);
                np += 1;
            }
            k += 1;
        }
        proof {
            assert(victims@.take(victims@.len() as int) =~= victims@);
            assert(closes_in_order(t, m, self@, victims@, next_panel as nat, np as nat, start_key));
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
                    &&& !close_group_refused(old(self)@, g, next_panel as nat)
                    &&& out.entries@ == entries_at(old(self)@, g, old(self)@.tabs(g), 0)
                    &&& group_closed(
                        old(self)@,
                        final(self)@,
                        g,
                        next_panel as nat,
                        out.next_panel as nat,
                    )
                    &&& exists|t: CloseTrace| #[trigger]
                        closes_in_order(
                            t,
                            old(self)@,
                            final(self)@,
                            old(self)@.tabs(g),
                            next_panel as nat,
                            out.next_panel as nat,
                            start_key,
                        )
                },
                Err(e) => close_group_err(old(self)@, g, next_panel as nat, e),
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
        match self.close_all(&victims, Ghost(m.nodes[g].region), next_panel, start_key) {
            Err(e) => {
                proof {
                    lemma_close_group_err(m, g, next_panel as nat, e);
                }
                Err(e)
            },
            Ok(out) => {
                proof {
                    m.lemma_roots();
                    m.lemma_tab(g, 0);
                    let t = choose|t: CloseTrace| #[trigger]
                        closes_in_order(
                            t,
                            m,
                            self@,
                            victims@,
                            next_panel as nat,
                            out.next_panel as nat,
                            start_key,
                        ) && out.entries@ == trace_entries(t, victims@, victims@.len() as int);
                    lemma_lt4_close_group_steps(
                        t,
                        m,
                        self@,
                        g,
                        next_panel as nat,
                        out.next_panel as nat,
                        start_key,
                    );
                }
                Ok(out)
            },
        }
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
                    &&& out.entries@ == other_tabs_entries(m, g)
                    &&& other_tabs_closed(
                        m,
                        final(self)@,
                        g,
                        next_panel as nat,
                        out.next_panel as nat,
                    )
                    &&& exists|t: CloseTrace| #[trigger]
                        closes_in_order(
                            t,
                            m,
                            final(self)@,
                            m.tabs(g).remove(a),
                            next_panel as nat,
                            out.next_panel as nat,
                            start_key,
                        )
                    &&& (m.tabs(g).len() == 1 ==> final(self)@ == m)
                },
                Err(e) => !old(self)@.is_group(g) && group_err(old(self)@, g, e),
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
        match self.close_all(&victims, Ghost(m.nodes[g].region), next_panel, start_key) {
            Err(e) => {
                proof {
                    // The active tab stays, so the centre keeps a panel.
                    lemma_centre_within_group(m, g, victims@);
                    assert(victims@.contains(m.tabs(g)[a as int]));
                    let i = choose|i: int|
                        0 <= i < victims@.len() && victims@[i] == m.tabs(g)[a as int];
                    let j = if i < a {
                        i
                    } else {
                        i + 1
                    };
                    assert(m.tabs(g)[j] == m.tabs(g)[a as int]);
                    assert(false);
                }
                Err(e)
            },
            Ok(out) => {
                proof {
                    let t = choose|t: CloseTrace| #[trigger]
                        closes_in_order(
                            t,
                            m,
                            self@,
                            victims@,
                            next_panel as nat,
                            out.next_panel as nat,
                            start_key,
                        ) && out.entries@ == trace_entries(t, victims@, victims@.len() as int);
                    lemma_lt4_close_other_tabs_steps(
                        t,
                        m,
                        self@,
                        g,
                        next_panel as nat,
                        out.next_panel as nat,
                        start_key,
                    );
                }
                Ok(out)
            },
        }
    }

    /// `close_others`: closes every panel of `g`'s region that is not in
    /// `g` (LT-4, LT-15), one tab group after another in the region's
    /// reading order, and each group's panels in tab order, by
    /// `close_group`'s rules. Other regions are unchanged.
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
                    &&& out.next_panel == next_panel
                    &&& out.start is None
                    &&& final(self)@.focus == focus_after_others(m, g)
                    &&& forall|q: PanelId| #[trigger]
                        final(self)@.info.contains_key(q) ==> m.info.contains_key(q)
                    &&& exists|s: Seq<NodeId>| #[trigger]
                        is_reading_order(m, r, s) && out.entries@ == groups_entries(
                            m,
                            keep(s, not_node(g)),
                        ) && groups_closed_in_order(
                            m,
                            final(self)@,
                            keep(s, not_node(g)),
                            next_panel as nat,
                            start_key,
                        )
                    &&& (m.nodes[g].parent is None ==> final(self)@ == m)
                },
                Err(e) => !old(self)@.is_group(g) && group_err(old(self)@, g, e),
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
        let order = self.reading_order(region);
        let mut entries: Vec<ClosedPanel> = Vec::new();
        let mut j: usize = 0;
        proof {
            lemma_others_start(m, order@, g);
            lemma_groups_closed_none(m, next_panel as nat, start_key);
            assert(order@.take(0) =~= Seq::<NodeId>::empty());
        }
        while j < order.len()
            invariant
                j <= order@.len(),
                self.aged(*old(self)),
                m == old(self)@,
                m.wf(),
                m.is_group(g),
                m.nodes[g].parent is None ==> self@ == m,
                region == m.nodes[g].region,
                is_reading_order(m, region, order@),
                self.repr_ok(),
                self@.wf(),
                m.panels_below(next_panel as nat),
                others_closed_upto(m, self@, order@, g, j as int),
                groups_closed_in_order(
                    m,
                    self@,
                    keep(order@.take(j as int), not_node(g)),
                    next_panel as nat,
                    start_key,
                ),
                entries@ == groups_entries(m, keep(order@.take(j as int), not_node(g))),
                forall|i: int|
                    0 <= i < entries@.len() ==> (#[trigger] entries@[i]).facts.role !is Start,
            decreases order@.len() - j,
        {
            let h = get(&order, j);
            let ghost c = self@;
            let ghost before = *self;
            let ghost entries0 = entries@;
            proof {
                lemma_keep_step(order@, not_node(g), j as int);
            }
            if h.same(g) {
                proof {
                    lemma_others_skip(m, c, order@, g, j as int);
                }
            } else {
                proof {
                    assert(pending(m, c, order@[j as int], region));
                    assert(order@.contains(h));
                    if m.nodes[g].parent is None {
                        m.lemma_root_group_alone(g, h);
                    }
                    assert forall|q: PanelId| #[trigger] c.info.contains_key(q) implies (
                    q.spec_raw() as nat) < next_panel as nat by {
                        assert(m.info.contains_key(q));
                    }
                }
                let out = match self.close_group_op(h, next_panel, start_key) {
                    Ok(out) => out,
                    Err(e) => {
                        proof {
                            // `g` is still in the region, so `h` is not the
                            // centre's only group.
                            c.lemma_roots();
                            c.lemma_root_group_alone(h, g);
                            assert(false);
                        }
                        return Err(e);
                    },
                };
                proof {
                    lemma_others_step(
                        m,
                        c,
                        self@,
                        order@,
                        g,
                        j as int,
                        next_panel as nat,
                        out.next_panel as nat,
                        start_key,
                        out.start,
                    );
                    lemma_groups_entries_push(m, keep(order@.take(j as int), not_node(g)), h);
                    let t = choose|t: CloseTrace| #[trigger]
                        closes_in_order(
                            t,
                            c,
                            self@,
                            c.tabs(h),
                            next_panel as nat,
                            out.next_panel as nat,
                            start_key,
                        );
                    lemma_groups_closed_push(
                        m,
                        c,
                        self@,
                        keep(order@.take(j as int), not_node(g)),
                        h,
                        next_panel as nat,
                        start_key,
                        t,
                    );
                }
                vec_append(&mut entries, &out.entries);
                proof {
                    assert forall|i: int| 0 <= i < entries@.len() implies (
                    #[trigger] entries@[i]).facts.role !is Start by {
                        if i >= entries0.len() {
                            assert(entries@[i] == out.entries@[i - entries0.len()]);
                        }
                    }
                }
            }
            j += 1;
        }
        proof {
            assert(order@.take(order@.len() as int) =~= order@);
            lemma_others_done(m, self@, order@, g);
            assert forall|q: PanelId| #[trigger] self@.info.contains_key(q) implies (
            q.spec_raw() as nat) < next_panel as nat by {
                assert(m.info.contains_key(q));
            }
            assert(is_reading_order(m, region, order@) && entries@ == groups_entries(
                m,
                keep(order@, not_node(g)),
            ) && groups_closed_in_order(
                m,
                self@,
                keep(order@, not_node(g)),
                next_panel as nat,
                start_key,
            ));
        }
        Ok(ClosedMany { start: None, entries, next_panel })
    }
}

/// Why the close of `victims[k]` in `c`, after the first `k` of `victims`
/// closed from `m`, was refused ([`close_all_err`]). It is not `Stale`,
/// since the panel is still there. A second start panel is never needed:
/// once one is made the centre holds it alone, so no panel of `m` is the
/// centre's last. And when the panel is the centre's last, every other
/// panel the centre had in `m` has closed.
proof fn lemma_close_all_err(
    m: LayoutModel,
    c: LayoutModel,
    victims: Seq<PanelId>,
    k: int,
    next: nat,
    np: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
    e: EditError,
)
    requires
        c.wf(),
        0 <= k < victims.len(),
        m.info.contains_key(victims[k]),
        c.info.contains_key(victims[k]),
        forall|q: PanelId| #[trigger]
            m.info.contains_key(q) ==> (c.info.contains_key(q) <==> !victims.take(k).contains(q)),
        forall|q: PanelId| #[trigger]
            c.info.contains_key(q) && !m.info.contains_key(q) ==> c.info[q].facts == start_facts(
                start_key,
            ),
        survivors_stay(m, c),
        start is None ==> np == next,
        start matches Some(s) ==> c.info.contains_key(s) && !m.info.contains_key(s),
        close_err(c, victims[k], np, e),
    ensures
        close_all_err(m, victims, next, e),
        centre_within(m, victims),
        e is Exhausted ==> exists|i: int|
            0 <= i < victims.len() && m.info[#[trigger] victims[i]].facts.role !is Start,
{
    let p = victims[k];
    let g = c.info[p].group;
    c.lemma_panel(p);
    assert(last_centre_panel(c, p));
    if e is LastPanel {
        assert(m.info[victims[k]].facts.role is Start);
    }
    if e is Exhausted {
        if let Some(s) = start {
            c.lemma_panel(s);
            c.lemma_root_group_alone(g, c.info[s].group);
            assert(c.tabs(g).contains(s));
            assert(c.tabs(g)[0] == p);
        }
        assert(m.info[victims[k]].facts.role !is Start);
    }
    assert forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && m.panel_region(q) is Centre implies victims.contains(q) by {
        if c.info.contains_key(q) {
            c.lemma_panel(q);
            c.lemma_root_group_alone(g, c.info[q].group);
            assert(c.tabs(g).contains(q));
            assert(c.tabs(g)[0] == p);
            assert(victims[k] == q);
        } else {
            let x = choose|x: int| 0 <= x < victims.take(k).len() && victims.take(k)[x] == q;
            assert(victims[x] == q);
        }
    }
}

/// When panels of tab group `g` are every panel of the centre, `g` is the
/// centre's root, and they are every panel of `g`.
proof fn lemma_centre_within_group(m: LayoutModel, g: NodeId, victims: Seq<PanelId>)
    requires
        m.wf(),
        m.is_group(g),
        centre_within(m, victims),
        forall|i: int|
            0 <= i < victims.len() ==> m.info.contains_key(#[trigger] victims[i])
                && m.info[victims[i]].group == g,
    ensures
        m.roots[Region::Centre] == g,
        forall|i: int| 0 <= i < m.tabs(g).len() ==> victims.contains(#[trigger] m.tabs(g)[i]),
{
    m.lemma_roots();
    let root = m.roots[Region::Centre];
    m.lemma_node(root);
    // Any tab group of the centre holds a panel, which is one of `g`'s.
    let e = lemma_expanded_below(m, root);
    m.lemma_node(e);
    m.lemma_tab(e, 0);
    assert(m.info.contains_key(m.tabs(e)[0]));
    assert(victims.contains(m.tabs(e)[0]));
    assert(e == g);
    m.lemma_node(g);
    if m.nodes[g].parent is Some {
        let h = lemma_other_group(m, g);
        m.lemma_node(h);
        m.lemma_tab(h, 0);
        assert(m.info.contains_key(m.tabs(h)[0]));
        assert(victims.contains(m.tabs(h)[0]));
    }
    assert forall|i: int| 0 <= i < m.tabs(g).len() implies victims.contains(
        #[trigger] m.tabs(g)[i],
    ) by {
        m.lemma_tab(g, i);
        assert(m.info.contains_key(m.tabs(g)[i]));
    }
}

/// Why closing every panel of `g` was refused, in terms of `g`
/// ([`close_group_err`]).
proof fn lemma_close_group_err(m: LayoutModel, g: NodeId, next: nat, e: EditError)
    requires
        m.wf(),
        m.is_group(g),
        close_all_err(m, m.tabs(g), next, e),
        centre_within(m, m.tabs(g)),
        e is Exhausted ==> exists|i: int|
            0 <= i < m.tabs(g).len() && m.info[#[trigger] m.tabs(g)[i]].facts.role !is Start,
    ensures
        close_group_err(m, g, next, e),
{
    let tabs = m.tabs(g);
    assert forall|i: int| 0 <= i < tabs.len() implies m.info.contains_key(#[trigger] tabs[i])
        && m.info[tabs[i]].group == g by {
        m.lemma_tab(g, i);
    }
    lemma_centre_within_group(m, g, tabs);
    m.lemma_node(g);
    m.lemma_tab(g, 0);
    if e is LastPanel {
        let i = choose|i: int|
            0 <= i < tabs.len() && m.info[#[trigger] tabs[i]].facts.role is Start;
        m.lemma_tab(g, i);
        assert(i == 0);
    }
}

} // verus!
