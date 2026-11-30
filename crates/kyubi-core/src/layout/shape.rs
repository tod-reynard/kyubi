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
use super::load::fresh;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::moves::panels_stay;
#[cfg(verus_only)]
use super::ops::*;
#[cfg(verus_only)]
use super::repair::*;
use super::util::get;
#[cfg(verus_only)]
use super::util::*;
#[cfg(verus_only)]
use super::*;
use super::{ContextKey, EditError, Layout, PanelAccounts, PanelFacts, PanelId, PanelRole, Region};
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
    /// start panels (LT-37). With `blank`, the single panel of a centre
    /// group is replaced by a start panel; every other panel is closed by
    /// `close`'s rules. Returns the panel counter afterwards.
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
                },
                Err(e) => e is Exhausted,
            },
    {
        let ghost m = self@;
        proof {
            reveal(LayoutModel::links_wf);
            assert(links_survive(m, m)) by {
                assert forall|from: PanelId, to: NodeId| #[trigger]
                    m.links.contains(Link::Target { from, to }) implies m.is_group(to) by {
                    assert(m.link_ok(Link::Target { from, to }));
                }
            }
        }
        let mut np = next_panel;
        let mut k: usize = 0;
        while k < victims.len()
            invariant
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
                        if out.start.is_some() {
                            np += 1;
                        }
                    },
                    Err(e) => {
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
            }
            k += 1;
        }
        proof {
            assert(victims@.take(victims@.len() as int) =~= victims@);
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
    /// `Exhausted` when a start panel is needed and the panel counter is
    /// spent.
    pub fn shape_only(&self) -> (r: Result<Layout, EditError>)
        ensures
            match r {
                Ok(l) => {
                    &&& shape_post(self@.now, l@.now, self@.next_panel, l@.next_panel, self@.start)
                    &&& fresh(l@, self@.start)
                },
                Err(e) => e is Exhausted,
            },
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
                    _retired: Ghost(ISet::empty()),
                },
            ),
        }
    }
}

} // verus!
