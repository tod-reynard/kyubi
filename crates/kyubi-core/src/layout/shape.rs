// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The shape-only form of a workspace (LT-37): the workspace without its
//! rooms, threads and spaces, for a save that keeps the shape alone.
//!
//! Every panel that shows a room, thread or space leaves. A centre group
//! left empty keeps its place and gets a start panel, so the centre's
//! shape is the same; a dock group left empty is removed, as `close`
//! removes it.
use super::arena::Arena;
#[cfg(verus_only)]
use super::drops::lemma_close_unzoomed;
#[cfg(verus_only)]
use super::load::fresh;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::moves::panels_stay;
#[cfg(verus_only)]
use super::ops::*;
#[cfg(verus_only)]
use super::repair::*;
#[cfg(verus_only)]
use super::reshape::{lemma_removal_split, nodes_after_removal};
#[cfg(verus_only)]
use super::trace::*;
#[cfg(verus_only)]
use super::util::*;
use super::util::{get, index_of_node, vec_remove};
use super::weights::normalize_weights;
#[cfg(verus_only)]
use super::weights::{lemma_lt37_renormalized_weights_keep_the_minimum, normalized};
#[cfg(verus_only)]
use super::*;
use super::{
    ContextKey, EditError, Layout, NodeId, PanelAccounts, PanelFacts, PanelId, PanelRole, Region,
};
#[cfg(verus_only)]
use super::{MIN_WEIGHT, WEIGHT_TOTAL};
use vstd::prelude::*;

verus! {

/// A panel that a shape-only save drops: it shows a room, thread or space.
/// A start panel is never dropped.
pub open spec fn shaped_out(f: PanelFacts) -> bool {
    f.per_room && f.role !is Start
}

/// What blanking panel `p` does (LT-37): the fresh start panel `s` takes
/// its place as the single panel of its centre group. Every other panel
/// keeps its facts and its group, every node but that group is as it was,
/// and the roots, the docks and focus do not change. The links are
/// repaired, so `p`'s links are gone.
pub open spec fn blank_post(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    next: nat,
    start_key: ContextKey,
    s: PanelId,
) -> bool {
    let g = m.info[p].group;
    &&& s.spec_raw() == next
    &&& !m.info.contains_key(s)
    &&& m2.info.dom() == m.info.dom().remove(p).insert(s)
    &&& m2.info[s].facts == start_facts(start_key)
    &&& m2.info[s].group == g
    &&& panels_stay(m, m2)
    &&& m2.nodes.dom() == m.nodes.dom()
    &&& forall|n: NodeId| #[trigger] m.nodes.contains_key(n) && n != g ==> m2.nodes[n] == m.nodes[n]
    &&& m2.is_group(g)
    &&& m2.nodes[g].region == m.nodes[g].region
    &&& m2.tabs(g) == seq![s]
    &&& m2.roots == m.roots
    &&& m2.dock_size == m.dock_size
    &&& m2.dock_visibility == m.dock_visibility
    &&& m2.focus == m.focus
    &&& m2.links == repaired_links(m2, m.links, None, None, true)
}

/// LT-37: the links of `m2` are the links of `m` without those of the
/// panels and groups that left. A filter link between two panels that
/// stay is kept, and so is a target link from a panel that stays to a
/// group that stays. No link joins: a filter link of `m2` is one of `m`,
/// and a target link of `m2` belongs to a panel that had one in `m` (its
/// group may be the one LT-18's repair chose when its own was removed).
pub open spec fn links_survive(m: LayoutModel, m2: LayoutModel) -> bool {
    &&& forall|from: PanelId, to: PanelId| #[trigger]
        m.links.contains(Link::Filter { from, to }) && m2.info.contains_key(from)
            && m2.info.contains_key(to) ==> m2.links.contains(Link::Filter { from, to })
    &&& forall|from: PanelId, to: NodeId| #[trigger]
        m.links.contains(Link::Target { from, to }) && m2.info.contains_key(from)
            && m2.nodes.contains_key(to) ==> m2.links.contains(Link::Target { from, to })
            && m2.is_group(to)
    &&& forall|from: PanelId, to: PanelId| #[trigger]
        m2.links.contains(Link::Filter { from, to }) ==> m.links.contains(Link::Filter { from, to })
    &&& forall|from: PanelId, to: NodeId| #[trigger]
        m2.links.contains(Link::Target { from, to }) ==> exists|t0: NodeId|
            m.links.contains(Link::Target { from, to: t0 })
}

/// Every tab group of the centre is still a tab group of the centre.
pub open spec fn centre_kept(m: LayoutModel, m2: LayoutModel) -> bool {
    forall|g: NodeId| #[trigger]
        m.is_group(g) && m.nodes[g].region is Centre ==> m2.is_group(g)
            && m2.nodes[g].region is Centre
}

/// Every tab group that is still a node is still a tab group of the same
/// region.
pub open spec fn groups_stable(m: LayoutModel, m2: LayoutModel) -> bool {
    forall|x: NodeId| #[trigger]
        m.is_group(x) && m2.nodes.contains_key(x) ==> m2.is_group(x) && m2.nodes[x].region
            == m.nodes[x].region
}

/// What closing each of `victims` does (LT-37): exactly those panels
/// leave. Every panel that stays keeps its facts, its group and its
/// region; any panel that joins is a fresh start panel; no dock's size
/// changes; and the links are those of the panels and groups that stay
/// ([`links_survive`]). With `blank`, a centre group never leaves: its
/// last panel is replaced by a start panel.
pub open spec fn listed_post(
    m: LayoutModel,
    m2: LayoutModel,
    victims: Seq<PanelId>,
    blank: bool,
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
    &&& m2.dock_size == m.dock_size
    &&& (blank ==> centre_kept(m, m2))
    &&& groups_stable(m, m2)
    &&& links_survive(m, m2)
}

/// What `shape_only` does to the arrangement (LT-37): exactly the panels
/// that show a room, thread or space leave. Every panel that stays keeps
/// its facts, its group and its region; any panel that joins is a fresh
/// start panel; every centre group is still there; no dock's size changes;
/// and the links are those of the panels and groups that stay
/// ([`links_survive`]).
pub open spec fn shape_post(
    m: LayoutModel,
    m2: LayoutModel,
    next: nat,
    next2: nat,
    start_key: ContextKey,
) -> bool {
    &&& forall|q: PanelId| #[trigger]
        m.info.contains_key(q) ==> (m2.info.contains_key(q) <==> !shaped_out(m.info[q].facts))
    &&& forall|q: PanelId| #[trigger]
        m2.info.contains_key(q) && !m.info.contains_key(q) ==> next <= q.spec_raw() < next2
            && m2.info[q].facts == start_facts(start_key)
    &&& survivors_stay(m, m2)
    &&& next <= next2
    &&& m2.dock_size == m.dock_size
    &&& centre_kept(m, m2)
    &&& groups_stable(m, m2)
    &&& links_survive(m, m2)
}

/// `s` lists the tab groups of the centre, each once.
pub open spec fn lists_centre(m: LayoutModel, s: Seq<NodeId>) -> bool {
    &&& s.no_duplicates()
    &&& forall|g: NodeId| #[trigger] s.contains(g) <==> m.is_group(g) && m.nodes[g].region is Centre
}

/// LT-37 (L2-3): the tab groups whose every panel a shape-only save drops.
/// A centre group among them is left empty and gets one start panel.
pub open spec fn emptied_by_shape(m: LayoutModel) -> spec_fn(NodeId) -> bool {
    |g: NodeId|
        forall|i: int|
            0 <= i < m.tabs(g).len() ==> shaped_out(m.info[#[trigger] m.tabs(g)[i]].facts)
}

/// LT-37 (L2-3): `shape_only` cannot be carried out: the centre groups it
/// leaves empty need more start panels than the panel counter can give.
/// Each takes the next number, so with `k` of them the counter at `next`
/// must reach `next + k`, which no panel counter passes `u64::MAX` to do.
pub open spec fn shape_spent(m: LayoutModel, next: nat) -> bool {
    exists|s: Seq<NodeId>| #[trigger]
        lists_centre(m, s) && next + keep(s, emptied_by_shape(m)).len() > u64::MAX
}

/// One step of `shape_only` keeps [`links_survive`]: an edit that removes
/// panels and at most one group, and repairs the links.
pub(crate) proof fn lemma_links_survive_step(
    m: LayoutModel,
    c: LayoutModel,
    c2: LayoutModel,
    removed: Option<NodeId>,
    replacement: Option<NodeId>,
)
    requires
        m.wf(),
        c.wf(),
        links_survive(m, c),
        c2.links == repaired_links(c2, c.links, removed, replacement, true),
        forall|q: PanelId| #[trigger]
            c2.info.contains_key(q) && m.info.contains_key(q) ==> c.info.contains_key(q),
        panels_stay(c, c2),
        forall|n: NodeId| #[trigger]
            c2.nodes.contains_key(n) && m.nodes.contains_key(n) ==> c.nodes.contains_key(n),
        forall|x: NodeId| #[trigger] c.is_group(x) && c2.nodes.contains_key(x) ==> c2.is_group(x),
        removed matches Some(g) ==> !c2.nodes.contains_key(g),
    ensures
        links_survive(m, c2),
{
    reveal(LayoutModel::links_wf);
    assert forall|from: PanelId, to: PanelId| #[trigger]
        m.links.contains(Link::Filter { from, to }) && c2.info.contains_key(from)
            && c2.info.contains_key(to) implies c2.links.contains(Link::Filter { from, to }) by {
        let l = Link::Filter { from, to };
        assert(m.link_ok(l));
        assert(c.info.contains_key(from) && c.info.contains_key(to));
        assert(c.links.contains(l));
        assert(c.link_ok(l));
        assert(c2.link_ok(l));
        assert(repaired_link(c2, l, removed, replacement, true) == Some(l));
    }
    assert forall|from: PanelId, to: NodeId| #[trigger]
        m.links.contains(Link::Target { from, to }) && c2.info.contains_key(from)
            && c2.nodes.contains_key(to) implies c2.links.contains(Link::Target { from, to })
        && c2.is_group(to) by {
        let l = Link::Target { from, to };
        assert(m.link_ok(l));
        assert(m.nodes.contains_key(to));
        assert(c.info.contains_key(from) && c.nodes.contains_key(to));
        assert(c.links.contains(l) && c.is_group(to));
        assert(c.link_ok(l));
        assert(c2.is_group(to));
        assert(c2.link_ok(l));
        assert(repaired_link(c2, l, removed, replacement, true) == Some(l));
    }
    assert forall|from: PanelId, to: PanelId| #[trigger]
        c2.links.contains(Link::Filter { from, to }) implies m.links.contains(
        Link::Filter { from, to },
    ) by {
        let l = Link::Filter { from, to };
        let o = choose|o: Link|
            c.links.contains(o) && #[trigger] repaired_link(c2, o, removed, replacement, true)
                == Some(l);
        assert(o == l);
    }
    assert forall|from: PanelId, to: NodeId| #[trigger]
        c2.links.contains(Link::Target { from, to }) implies exists|t0: NodeId|
        m.links.contains(Link::Target { from, to: t0 }) by {
        let l = Link::Target { from, to };
        let o = choose|o: Link|
            c.links.contains(o) && #[trigger] repaired_link(c2, o, removed, replacement, true)
                == Some(l);
        assert(o matches Link::Target { from: f, to: _ } && f == from);
        assert(c.links.contains(Link::Target { from, to: o->Target_to }));
    }
}

impl Arena {
    /// LT-37: when closing `p` would take its tab group out of a split
    /// that keeps two or more children, that split and the weights of the
    /// children that stay, in order.
    #[expect(clippy::question_mark, reason = "Verus's API-safety check rejects the `?` operator")]
    pub(crate) fn sibling_weights(&self, p: PanelId) -> (r: Option<(NodeId, Vec<u32>)>)
        requires
            self.repr_ok(),
            self@.core(),
            self@.info.contains_key(p),
        ensures
            r is Some <==> loses_child(self@, p),
            r matches Some((s, ws)) ==> {
                let g = self@.info[p].group;
                &&& self@.nodes[g].parent == Some(s)
                &&& ws@ == self@.weights(s).remove(self@.children(s).index_of(g))
            },
    {
        proof {
            self@.lemma_panel(p);
        }
        let g = self.panel_group(p);
        if self.tab_count(g) != 1 {
            return None;
        }
        let Some(s) = self.parent(g) else {
            return None;
        };
        proof {
            self@.lemma_node(g);
            self@.lemma_node(s);
        }
        if self.child_count(s) < 3 {
            return None;
        }
        let ch = self.children(s);
        let mut ws = self.weights(s);
        let Some(i) = index_of_node(&ch, g) else {
            return None;
        };
        proof {
            assert(ch@.index_of(g) == i as int);
        }
        let _gone = vec_remove(&mut ws, i);
        Some((s, ws))
    }

    /// LT-37: sets the weights of split `s` to the largest-remainder
    /// normalization of `rest`, the weights its children had before a
    /// sibling of theirs left.
    pub(crate) fn renormalize(&mut self, s: NodeId, rest: &Vec<u32>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.is_split(s),
            rest@.len() == old(self)@.children(s).len(),
            0 < wsum(rest@) <= WEIGHT_TOTAL,
            forall|i: int| 0 <= i < rest@.len() ==> #[trigger] rest@[i] >= MIN_WEIGHT,
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.wf(),
            normalized(rest@, final(self)@.weights(s)),
            final(self)@ == (LayoutModel {
                nodes: old(self)@.nodes.insert(
                    s,
                    NodeModel {
                        kind: KindModel::Split {
                            axis: old(self)@.nodes[s].kind->axis,
                            children: old(self)@.children(s),
                            weights: final(self)@.weights(s),
                        },
                        ..old(self)@.nodes[s]
                    },
                ),
                ..old(self)@
            }),
    {
        let ghost m = self@;
        if let Some(nw) = normalize_weights(rest) {
            proof {
                lemma_lt37_renormalized_weights_keep_the_minimum(rest@, nw@);
            }
            self.set_weights(s, nw);
            proof {
                assert forall|x: NodeId| #[trigger] m.is_group(x) implies self@.is_group(x)
                    && self@.nodes[x].region == m.nodes[x].region by {}
                lemma_wf_local(m, self@);
            }
        }
    }

    /// Replaces panel `p`, the single panel of a centre group, by a fresh
    /// start panel with the ID `next_panel` (LT-37).
    pub(crate) fn blank_op(&mut self, p: PanelId, next_panel: u64, start: ContextKey) -> (r: Result<
        PanelId,
        EditError,
    >)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
            old(self)@.info.contains_key(p),
            old(self)@.nodes[old(self)@.info[p].group].region is Centre,
            old(self)@.tabs(old(self)@.info[p].group).len() == 1,
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(s) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& blank_post(old(self)@, final(self)@, p, next_panel as nat, start, s)
                    &&& marks_stay(old(self)@, final(self)@)
                    &&& next_panel < u64::MAX
                    &&& final(self)@.panels_below(next_panel as nat + 1)
                },
                Err(e) => e is Exhausted && final(self)@ == old(self)@,
            },
    {
        let ghost m = self@;
        if next_panel == u64::MAX {
            return Err(EditError::Exhausted);
        }
        proof {
            m.lemma_panel(p);
        }
        let old_focus = self.focus();
        let s = PanelId { raw: next_panel };
        let facts = PanelFacts {
            context: start,
            role: PanelRole::Start,
            accounts: PanelAccounts::NoAccount,
            per_room: false,
        };
        let _r = self.replace_panel(p, s, facts);
        let ghost m1 = self@;
        let ghost g = m.info[p].group;
        proof {
            assert(m.is_group(m.focus));
            assert(m1.is_group(old_focus));
            assert forall|x: NodeId| #[trigger] m.is_group(x) implies m1.is_group(x)
                && m1.nodes[x].region == m.nodes[x].region by {}
            lemma_refocus_identity(m, m1);
        }
        self.finish(old_focus, None, None, true);
        proof {
            m.lemma_panel(p);
            lemma_marks_left(m, m1, self@);
            assert(marks_stay(m, self@)) by {
                assert forall|q: PanelId| #[trigger]
                    m.info.contains_key(q) && self@.info.contains_key(
                        q,
                    ) implies self@.info[q].opened_by == mark_left(m.info[q].opened_by, self@) by {
                    assert(q != p && q != s);
                    assert(m1.info[q] == m.info[q]);
                }
            }
            assert(_r.1 == 0);
            assert(m.tabs(g).update(0, s) =~= seq![s]);
            assert(self@.info.dom() =~= m.info.dom().remove(p).insert(s));
            assert(self@.info.contains_key(s));
            assert(self@.nodes.dom() =~= m.nodes.dom());
        }
        Ok(s)
    }

    /// `shape_only`: closes every panel that shows a room, thread or space
    /// (LT-37). The single panel of a centre group is replaced by a start
    /// panel; any other is closed by `close`'s rules. Returns the panel
    /// counter afterwards.
    pub(crate) fn shape_only_op(&mut self, next_panel: u64, start_key: ContextKey) -> (r: Result<
        u64,
        EditError,
    >)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(next2) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& shape_post(
                        old(self)@,
                        final(self)@,
                        next_panel as nat,
                        next2 as nat,
                        start_key,
                    )
                    &&& marks_stay(old(self)@, final(self)@)
                    &&& final(self)@.panels_below(next2 as nat)
                },
                Err(e) => e is Exhausted,
            },
    {
        let ghost m = self@;
        let ids = self.panel_ids();
        let mut victims: Vec<PanelId> = Vec::new();
        let mut i: usize = 0;
        while i < ids.len()
            invariant
                i <= ids@.len(),
                self.repr_ok(),
                self@ == m,
                ids@.no_duplicates(),
                forall|q: PanelId| ids@.contains(q) <==> m.info.contains_key(q),
                victims@.no_duplicates(),
                forall|q: PanelId|
                    victims@.contains(q) <==> ids@.take(i as int).contains(q) && shaped_out(
                        m.info[q].facts,
                    ),
            decreases ids@.len() - i,
        {
            let q0 = get(&ids, i);
            let ghost prev = victims@;
            proof {
                assert(ids@.contains(ids@[i as int]));
                lemma_push_contains(ids@.take(i as int), q0);
                assert(ids@.take(i as int + 1) =~= ids@.take(i as int).push(q0));
                if ids@.take(i as int).contains(q0) {
                    let x = choose|x: int|
                        0 <= x < ids@.take(i as int).len() && ids@.take(i as int)[x] == q0;
                    assert(ids@[x] == ids@[i as int]);
                }
            }
            let facts = self.panel_facts(q0);
            if facts.per_room && !matches!(facts.role, PanelRole::Start) {
                victims.push(q0);
                proof {
                    lemma_push_contains(prev, q0);
                    assert forall|x: int, y: int|
                        0 <= x < victims@.len() && 0 <= y < victims@.len() && x
                            != y implies victims@[x] != victims@[y] by {
                        if x < prev.len() && y < prev.len() {
                        } else if x < prev.len() {
                            assert(prev.contains(prev[x]));
                        } else {
                            assert(prev.contains(prev[y]));
                        }
                    }
                }
            }
            i += 1;
        }
        proof {
            assert(ids@.take(ids@.len() as int) =~= ids@);
            assert forall|i: int| 0 <= i < victims@.len() implies m.info.contains_key(
                #[trigger] victims@[i],
            ) && m.info[victims@[i]].facts.role !is Start by {
                assert(victims@.contains(victims@[i]));
            }
        }
        self.close_listed(&victims, true, next_panel, start_key)
    }

    /// Closes each of `victims`, which are distinct panels other than
    /// start panels (LT-37). With `blank`, as `shape_only` asks, the single
    /// panel of a centre group is replaced by a start panel, and every
    /// other panel is closed by `close`'s rules. Without it, as `prune`
    /// asks, every panel is closed by `close`'s rules and a split that
    /// loses a child and keeps two or more has its weights re-normalized by
    /// largest remainder. Returns the panel counter afterwards.
    pub(crate) fn close_listed(
        &mut self,
        victims: &Vec<PanelId>,
        blank: bool,
        next_panel: u64,
        start_key: ContextKey,
    ) -> (r: Result<u64, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
            victims@.no_duplicates(),
            forall|i: int|
                0 <= i < victims@.len() ==> old(self)@.info.contains_key(#[trigger] victims@[i])
                    && old(self)@.info[victims@[i]].facts.role !is Start,
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(next2) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& listed_post(
                        old(self)@,
                        final(self)@,
                        victims@,
                        blank,
                        next_panel as nat,
                        next2 as nat,
                        start_key,
                    )
                    &&& final(self)@.panels_below(next2 as nat)
                    &&& (blank ==> marks_stay(old(self)@, final(self)@))
                    &&& (!blank ==> exists|t: CloseTrace| #[trigger]
                        prunes_in_order(
                            t,
                            old(self)@,
                            final(self)@,
                            victims@,
                            next_panel as nat,
                            next2 as nat,
                            start_key,
                        ))
                    // Without `blank`, a workspace without zoom keeps none,
                    // and the start panel made is in the centre.
                    &&& (!blank && old(self)@.zoomed is None ==> final(self)@.zoomed is None)
                    &&& (!blank ==> next2 as nat <= next_panel as nat + 1)
                    &&& (!blank && next2 as nat == next_panel as nat + 1 ==> exists|s: PanelId|
                     #[trigger]
                        final(self)@.info.contains_key(s) && !old(self)@.info.contains_key(s)
                            && final(self)@.info[s].facts == start_facts(start_key)
                            && final(self)@.panel_region(s) is Centre)
                },
                Err(e) => e is Exhausted,
            },
            // Without `blank`, at most one start panel is made, when the
            // counter is first asked, so a counter below its end suffices.
            !blank && next_panel < u64::MAX ==> r is Ok,
    {
        let ghost m = self@;
        let ghost mut first: Option<PanelId> = None;
        // A prune of a workspace without zoom clears the zoom a close may
        // leave, so that what it gives has none (LT-50).
        let unzoomed = !blank && self.zoomed().is_none();
        proof {
            reveal(LayoutModel::links_wf);
            assert(marks_stay(m, m)) by {
                reveal(LayoutModel::marks_wf);
                assert forall|q: PanelId| #[trigger]
                    m.info.contains_key(q) && m.info.contains_key(q) implies m.info[q].opened_by
                    == mark_left(m.info[q].opened_by, m) by {
                    assert(m.mark_ok(q));
                }
            }
            assert(links_survive(m, m)) by {
                assert forall|from: PanelId, to: NodeId| #[trigger]
                    m.links.contains(Link::Target { from, to }) implies m.is_group(to) by {
                    assert(m.link_ok(Link::Target { from, to }));
                }
            }
        }
        let mut np = next_panel;
        let mut k: usize = 0;
        let ghost mut t = CloseTrace {
            mids: seq![m],
            starts: Seq::empty(),
            nexts: seq![next_panel as nat],
        };
        while k < victims.len()
            invariant
                !blank ==> prunes_upto(
                    t,
                    m,
                    self@,
                    victims@,
                    k as int,
                    next_panel as nat,
                    np as nat,
                    start_key,
                ),
                self.aged(*old(self)),
                m == old(self)@,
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
                        && m.info[victims@[i]].facts.role !is Start,
                forall|q: PanelId| #[trigger]
                    m.info.contains_key(q) ==> (self@.info.contains_key(q) <==> !victims@.take(
                        k as int,
                    ).contains(q)),
                forall|q: PanelId| #[trigger]
                    self@.info.contains_key(q) && !m.info.contains_key(q) ==> next_panel
                        <= q.spec_raw() < np && self@.info[q].facts == start_facts(start_key),
                survivors_stay(m, self@),
                self@.dock_size == m.dock_size,
                blank ==> centre_kept(m, self@),
                blank ==> marks_stay(m, self@),
                !blank ==> np <= next_panel + 1,
                !blank ==> (np == next_panel + 1 <==> first is Some),
                !blank && first is Some ==> self@.info.contains_key(first.unwrap())
                    && !m.info.contains_key(first.unwrap()) && self@.panel_region(
                    first.unwrap(),
                ) is Centre,
                unzoomed == (!blank && m.zoomed is None),
                unzoomed ==> self@.zoomed is None,
                groups_stable(m, self@),
                links_survive(m, self@),
            decreases victims@.len() - k,
        {
            let p = get(victims, k);
            let ghost c = self@;
            let ghost before = *self;
            proof {
                assert(victims@.contains(victims@[k as int]));
                lemma_push_contains(victims@.take(k as int), p);
                assert(victims@.take(k as int + 1) =~= victims@.take(k as int).push(p));
                if victims@.take(k as int).contains(p) {
                    let x = choose|x: int|
                        0 <= x < victims@.take(k as int).len() && victims@.take(k as int)[x] == p;
                    assert(victims@[x] == victims@[k as int]);
                }
                assert(c.info.contains_key(p));
                c.lemma_panel(p);
                m.lemma_panel(p);
            }
            let g = self.panel_group(p);
            let in_place = blank && self.tab_count(g) == 1
                && matches!(
                self.region(g),
                Region::Centre
            );
            // The weights to re-normalize, read before the group goes.
            let rest = if blank {
                None
            } else {
                self.sibling_weights(p)
            };
            let ghost np0 = np as nat;
            let ghost mut step_start: Option<PanelId> = None;
            let ghost removed: Option<NodeId>;
            let ghost replacement: Option<NodeId>;
            if in_place {
                match self.blank_op(p, np, start_key) {
                    Ok(_s) => {
                        np += 1;
                    },
                    Err(e) => {
                        return Err(e);
                    },
                }
                proof {
                    removed = None;
                    replacement = None;
                }
            } else {
                match self.close_op(p, np, start_key) {
                    Ok(out) => {
                        proof {
                            step_start = out.start;
                            if !blank {
                                match first {
                                    Some(s) => {
                                        lemma_start_stays(
                                            m,
                                            c,
                                            self@,
                                            p,
                                            s,
                                            np as nat,
                                            start_key,
                                            out.start,
                                        );
                                    },
                                    None => {
                                        if out.start is Some {
                                            lemma_made_start(
                                                c,
                                                self@,
                                                p,
                                                np as nat,
                                                start_key,
                                                out.start,
                                            );
                                            assert(!m.info.contains_key(out.start.unwrap()));
                                            first = out.start;
                                        }
                                    },
                                }
                            }
                        }
                        if unzoomed {
                            let ghost c1z = self@;
                            self.unzoom();
                            proof {
                                lemma_close_unzoomed(
                                    c,
                                    c1z,
                                    self@,
                                    p,
                                    np as nat,
                                    start_key,
                                    out.start,
                                );
                            }
                        }
                        if out.start.is_some() {
                            np += 1;
                        }
                    },
                    Err(e) => {
                        proof {
                            if !blank && next_panel < u64::MAX {
                                assert(c.info[p].facts == m.info[p].facts);
                                if e is Exhausted {
                                    lemma_no_second_start(c, m, p, first.unwrap());
                                }
                            }
                        }
                        return Err(e);
                    },
                }
                proof {
                    if empties_group(c, p) {
                        removed = Some(g);
                        replacement = repair_target(c, self@, g);
                    } else {
                        removed = None;
                        replacement = None;
                    }
                }
            }
            proof {
                let c2 = self@;
                before.lemma_dead_not_live();
                self.lemma_dead_not_live();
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
                if blank {
                    assert forall|x: NodeId| #[trigger]
                        m.is_group(x) && m.nodes[x].region is Centre implies c2.is_group(x)
                        && c2.nodes[x].region is Centre by {
                        assert(c.is_group(x) && c.nodes[x].region is Centre);
                    }
                }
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
                assert forall|x: NodeId| #[trigger]
                    m.is_group(x) && c2.nodes.contains_key(x) implies c2.is_group(x)
                    && c2.nodes[x].region == m.nodes[x].region by {
                    assert(m.nodes.contains_key(x));
                    assert(c.nodes.contains_key(x));
                    assert(c.is_group(x) && c.nodes[x].region == m.nodes[x].region);
                }
                lemma_links_survive_step(m, c, c2, removed, replacement);
                assert(survivors_stay(m, c2));
                assert(groups_stable(m, c2));
                assert(blank ==> centre_kept(m, c2));
                if blank {
                    assert forall|q: PanelId|
                        m.info.contains_key(q) && c2.info.contains_key(
                            q,
                        ) implies #[trigger] c.info.contains_key(q) by {
                        assert((q.spec_raw() as nat) < next_panel as nat);
                    }
                    lemma_marks_stay_trans(m, c, c2);
                }
            }
            let ghost c1 = self@;
            if let Some((s, ws)) = rest {
                proof {
                    lemma_removal_split(c, g);
                    c.lemma_node(s);
                    let i = c.children(s).index_of(g);
                    lemma_wsum_remove(c.weights(s), i);
                    lemma_remove_props(c.weights(s), i);
                    lemma_wsum_bound(c.weights(s), i);
                    lemma_wsum_bound(ws@, 0);
                    assert forall|x: int| 0 <= x < ws@.len() implies #[trigger] ws@[x]
                        >= MIN_WEIGHT by {
                        if x < i {
                            assert(ws@[x] == c.weights(s)[x]);
                        } else {
                            assert(ws@[x] == c.weights(s)[x + 1]);
                        }
                    }
                }
                proof {
                    if first is Some {
                        c1.lemma_panel(first.unwrap());
                    }
                }
                self.renormalize(s, &ws);
                proof {
                    lemma_reweighed_keeps(m, c1, self@, s);
                    if first is Some {
                        let gf = c1.info[first.unwrap()].group;
                        assert(gf != s);
                        assert(self@.nodes[gf] == c1.nodes[gf]);
                    }
                }
            }
            proof {
                if !blank {
                    t =
                    lemma_prune_push(
                        t,
                        m,
                        c,
                        c1,
                        self@,
                        victims@,
                        k as int,
                        next_panel as nat,
                        np0,
                        start_key,
                        step_start,
                    );
                }
            }
            k += 1;
        }
        proof {
            assert(victims@.take(victims@.len() as int) =~= victims@);
            if !blank && np as nat == next_panel as nat + 1 {
                let s = first.unwrap();
                assert(self@.info.contains_key(s) && !m.info.contains_key(s) && self@.info[s].facts
                    == start_facts(start_key) && self@.panel_region(s) is Centre);
            }
            if !blank {
                assert(prunes_in_order(
                    t,
                    m,
                    self@,
                    victims@,
                    next_panel as nat,
                    np as nat,
                    start_key,
                ));
            }
        }
        Ok(np)
    }
}

impl Layout {
    /// The shape-only form of this workspace (LT-37): a new workspace with
    /// the same trees, docks and links, without the panels that show a
    /// room, thread or space. A centre group they leave empty gets one
    /// start panel; a dock group they leave empty is removed, by `close`'s
    /// rules, and the links of the panels and groups that left go with
    /// them. Its histories are empty. This workspace is not changed.
    ///
    /// # Errors
    ///
    /// `Exhausted` exactly when the centre groups left empty need more
    /// start panels than the panel counter can give (`shape_spent`).
    /// Nothing else refuses it.
    pub fn shape_only(&self) -> (r: Result<Layout, EditError>)
        ensures
            match r {
                Ok(l) => {
                    &&& shape_post(
                        self@.now,
                        l@.now,
                        self@.next_panel,
                        l@.next_panel,
                        self@.start,
                    )
                    // LT-55 (D110): a panel that stays keeps its mark while
                    // the panel that opened it stays, so the shape-only
                    // form saves no mark that was not on screen.
                    &&& marks_stay(self@.now, l@.now)
                    &&& fresh(l@, self@.start)
                    &&& l@.profile == self@.profile
                },
                Err(e) => e is Exhausted && shape_spent(self@.now, self@.next_panel),
            },
            // L2-3, in literal terms: a centre that shows no room, thread
            // or space needs no start panel, and the shape-only form is
            // always made.
            (forall|q: PanelId| #[trigger]
                self@.now.info.contains_key(q) && self@.now.panel_region(q) is Centre
                    ==> !self@.now.info[q].facts.per_room) ==> r is Ok,
    {
        proof {
            use_type_invariant(self);
        }
        let mut arena = self.arena.dup();
        match arena.shape_only_op(self.next_panel, self.start) {
            Err(e) => Err(e),
            Ok(next_panel) => Ok(
                Layout {
                    arena,
                    closed: Vec::new(),
                    jumps: Vec::new(),
                    jump_at: 0,
                    undo: Vec::new(),
                    redo: Vec::new(),
                    next_panel,
                    resize_run: None,
                    start: self.start,
                    profile: self.profile,
                    _retired: Ghost(ISet::empty()),
                },
            ),
        }
    }
}

/// A panel of a centre whose root is the tab group `g` is one of `g`'s.
pub(crate) proof fn lemma_centre_root_holds(c: LayoutModel, g: NodeId, x: PanelId)
    requires
        c.wf(),
        c.is_group(g),
        c.nodes[g].parent is None,
        c.nodes[g].region is Centre,
        c.info.contains_key(x),
        c.panel_region(x) is Centre,
    ensures
        c.info[x].group == g,
        c.tabs(g).contains(x),
{
    c.lemma_panel(x);
    c.lemma_root_group_alone(g, c.info[x].group);
}

/// A panel `p` of `m` is not the centre's last while a panel `s` that
/// joined since `m` is in the centre too.
pub(crate) proof fn lemma_no_second_start(c: LayoutModel, m: LayoutModel, p: PanelId, s: PanelId)
    requires
        c.wf(),
        c.info.contains_key(p),
        m.info.contains_key(p),
        c.info.contains_key(s),
        !m.info.contains_key(s),
        c.panel_region(s) is Centre,
        last_centre_panel(c, p),
    ensures
        false,
{
    let g = c.info[p].group;
    c.lemma_panel(p);
    lemma_centre_root_holds(c, g, s);
    let t = c.tabs(g);
    let i = choose|i: int| 0 <= i < t.len() && t[i] == s;
    let j = choose|j: int| 0 <= j < t.len() && t[j] == p;
    assert(i == 0 && j == 0);
}

/// A close by `close`'s rules of a panel `p` of `m`, while a panel `s`
/// that joined since `m` is in the centre, makes no start panel and keeps
/// `s` in the centre.
pub(crate) proof fn lemma_start_stays(
    m: LayoutModel,
    c: LayoutModel,
    c2: LayoutModel,
    p: PanelId,
    s: PanelId,
    next: nat,
    key: ContextKey,
    start: Option<PanelId>,
)
    requires
        c.wf(),
        c.info.contains_key(p),
        m.info.contains_key(p),
        c.info.contains_key(s),
        !m.info.contains_key(s),
        c.panel_region(s) is Centre,
        close_post(c, c2, p, next, key, start),
    ensures
        start is None,
        c2.info.contains_key(s),
        c2.panel_region(s) is Centre,
{
    if last_centre_panel(c, p) {
        lemma_no_second_start(c, m, p, s);
    }
    assert(s != p);
    let g = c.info[p].group;
    let gs = c.info[s].group;
    c.lemma_panel(s);
    c.lemma_panel(p);
    assert(c2.info.contains_key(s));
    assert(c2.info[s].group == gs);
    if gs == g {
        if empties_group(c, p) {
            let t = c.tabs(g);
            let i = choose|i: int| 0 <= i < t.len() && t[i] == s;
            let j = choose|j: int| 0 <= j < t.len() && t[j] == p;
            assert(i == 0 && j == 0);
        }
    } else {
        assert(c.is_group(gs));
    }
}

/// A close by `close`'s rules that makes a start panel puts it in the
/// centre.
pub(crate) proof fn lemma_made_start(
    c: LayoutModel,
    c2: LayoutModel,
    p: PanelId,
    next: nat,
    key: ContextKey,
    start: Option<PanelId>,
)
    requires
        c.wf(),
        c.info.contains_key(p),
        close_post(c, c2, p, next, key, start),
        start is Some,
    ensures
        c2.info.contains_key(start.unwrap()),
        c2.panel_region(start.unwrap()) is Centre,
        start.unwrap().spec_raw() == next,
{
    assert(last_centre_panel(c, p));
    assert(!empties_group(c, p));
}

/// Changing the weights of a split keeps what `close_listed` has
/// established about the panels, the tab groups and the links.
proof fn lemma_reweighed_keeps(m: LayoutModel, c1: LayoutModel, c2: LayoutModel, s: NodeId)
    requires
        c1.is_split(s),
        c2 == (LayoutModel { nodes: c1.nodes.insert(s, c2.nodes[s]), ..c1 }),
        c2.nodes[s].kind is Split,
        c2.nodes[s].region == c1.nodes[s].region,
    ensures
        survivors_stay(m, c1) ==> survivors_stay(m, c2),
        groups_stable(m, c1) ==> groups_stable(m, c2),
        centre_kept(m, c1) ==> centre_kept(m, c2),
        links_survive(m, c1) ==> links_survive(m, c2),
{
    assert forall|x: NodeId| c1.is_group(x) == c2.is_group(x) by {}
    if links_survive(m, c1) {
        assert forall|from: PanelId, to: NodeId| #[trigger]
            m.links.contains(Link::Target { from, to }) && c2.info.contains_key(from)
                && c2.nodes.contains_key(to) implies c2.links.contains(Link::Target { from, to })
            && c2.is_group(to) by {
            assert(c1.nodes.contains_key(to));
        }
    }
}

} // verus!
