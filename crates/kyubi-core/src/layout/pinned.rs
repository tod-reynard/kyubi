// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Pinned tabs (docs/verification.md, component 169, TO-4 to TO-6; D963):
//! they stand before the others of their group, and an edit that closes
//! several panels, or the one that has focus, leaves them. [`Layout`] itself
//! knows no pins: the shell keeps the pinned panels and hands them in, as it
//! does the docks of [`Layout::close_plan`]. A layout never uses a panel's ID
//! again, so a pin outlives its panel without harm, and holds again when an
//! undo brings the panel back. Another layout, such as a loaded one, numbers
//! its panels anew: it has pins of its own.
use super::Closing;
#[cfg(verus_only)]
use super::edit::{pushed_many, replaced};
#[cfg(verus_only)]
use super::geometry::is_reading_order;
#[cfg(verus_only)]
use super::homes::spec_takes;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::ops::*;
#[cfg(verus_only)]
use super::repair::group_err;
#[cfg(verus_only)]
use super::trace::*;
#[cfg(verus_only)]
use super::util::*;
use super::util::{get, index_of_panel, vec_append};
use super::{ClosedPanel, EditError, Layout, NodeId, PanelId, PanelRole, Region};
use vstd::prelude::*;

verus! {

/// TO-4. Whether `p` is a pinned tab: a panel of the centre that the shell
/// keeps among `pins`. In a dock a pin says nothing, since a dock's panels
/// stay as they are, and the start panel is never pinned.
pub open spec fn spec_pinned(m: LayoutModel, pins: Seq<PanelId>, p: PanelId) -> bool {
    &&& pins.contains(p)
    &&& m.info.contains_key(p)
    &&& m.panel_region(p) is Centre
    &&& m.info[p].facts.role !is Start
}

/// [`spec_pinned`] as a predicate over panels.
pub open spec fn pinned_in(m: LayoutModel, pins: Seq<PanelId>) -> spec_fn(PanelId) -> bool {
    |p: PanelId| spec_pinned(m, pins, p)
}

/// The panels that [`pinned_in`] is not of.
pub open spec fn loose_in(m: LayoutModel, pins: Seq<PanelId>) -> spec_fn(PanelId) -> bool {
    |p: PanelId| !spec_pinned(m, pins, p)
}

/// TO-5. The tabs of group `g` with the pinned ones first, both kinds in the
/// order they had.
pub open spec fn spec_settled_tabs(m: LayoutModel, pins: Seq<PanelId>, g: NodeId) -> Seq<PanelId> {
    keep(m.tabs(g), pinned_in(m, pins)) + keep(m.tabs(g), loose_in(m, pins))
}

/// TO-5. Node `n` after [`Layout::settle_pins`]: of a tab group the order of
/// the tabs alone is another, and it shows the panel it showed.
pub open spec fn spec_settled_node(m: LayoutModel, pins: Seq<PanelId>, n: NodeId) -> NodeModel {
    if m.is_group(n) {
        let tabs = spec_settled_tabs(m, pins, n);
        NodeModel {
            kind: KindModel::TabGroup {
                panels: tabs,
                active: tabs.index_of(m.tabs(n)[m.nodes[n].kind->active as int]) as nat,
                collapsed: m.nodes[n].kind->collapsed,
            },
            ..m.nodes[n]
        }
    } else {
        m.nodes[n]
    }
}

/// TO-5. The record of panel `p` after [`Layout::settle_pins`]: a pinned tab
/// is nobody's preview and no timeline's thread, so that no open replaces it.
pub open spec fn spec_settled_panel(
    m: LayoutModel,
    pins: Seq<PanelId>,
    p: PanelId,
) -> PanelInfoModel {
    if spec_pinned(m, pins, p) {
        PanelInfoModel { opened_by: None, ..m.info[p] }
    } else {
        m.info[p]
    }
}

/// TO-5. The arrangement after [`Layout::settle_pins`].
pub open spec fn spec_settled(m: LayoutModel, pins: Seq<PanelId>) -> LayoutModel {
    LayoutModel {
        nodes: IMap::new(
            |n: NodeId| m.nodes.contains_key(n),
            |n: NodeId| spec_settled_node(m, pins, n),
        ),
        info: IMap::new(
            |p: PanelId| m.info.contains_key(p),
            |p: PanelId| spec_settled_panel(m, pins, p),
        ),
        ..m
    }
}

/// TO-6. Whether the edit `what` closes the live panel `p`: it would, and
/// `p` is not pinned.
pub open spec fn spec_closes(
    m: LayoutModel,
    what: Closing,
    pins: Seq<PanelId>,
    p: PanelId,
) -> bool {
    spec_takes(m, what, p) && !spec_pinned(m, pins, p)
}

/// [`spec_closes`] as a predicate over panels.
pub open spec fn closes_in(m: LayoutModel, what: Closing, pins: Seq<PanelId>) -> spec_fn(
    PanelId,
) -> bool {
    |p: PanelId| spec_closes(m, what, pins, p)
}

/// TO-6. The panels of the groups `s` that `what` closes, group by group and
/// tab by tab: the order they close in.
pub open spec fn spec_closing(
    m: LayoutModel,
    what: Closing,
    pins: Seq<PanelId>,
    s: Seq<NodeId>,
) -> Seq<PanelId>
    decreases s.len(),
{
    if s.len() == 0 {
        Seq::empty()
    } else {
        spec_closing(m, what, pins, s.drop_last()) + keep(
            m.tabs(s.last()),
            closes_in(m, what, pins),
        )
    }
}

/// The group whose region `what` closes panels of: the one it names, or the
/// one that holds the panel it names.
pub open spec fn spec_group_named(m: LayoutModel, what: Closing) -> NodeId {
    match what {
        Closing::Panel(p) => m.group_of(p),
        Closing::Group(g) | Closing::OtherTabs(g) | Closing::OtherGroups(g) => g,
    }
}

/// TO-6. Why `what` was refused (LT-10): it names no live panel, or no live
/// tab group; or else the panels to close are all that the centre has, and
/// closing them one by one is refused for its last.
pub open spec fn close_unpinned_err(
    m: LayoutModel,
    what: Closing,
    pins: Seq<PanelId>,
    next: nat,
    e: EditError,
) -> bool {
    match what {
        Closing::Panel(p) if !m.info.contains_key(p) => e is Stale,
        _ => {
            let g = spec_group_named(m, what);
            if m.is_group(g) {
                exists|s: Seq<NodeId>| #[trigger]
                    is_reading_order(m, m.region_of(g), s) && close_all_err(
                        m,
                        spec_closing(m, what, pins, s),
                        next,
                        e,
                    ) && centre_within(m, spec_closing(m, what, pins, s))
            } else {
                group_err(m, g, e)
            }
        },
    }
}

/// TO-6. The workspace after `what` closed the panels `victims`, in order,
/// in one step to undo; where there are none, as it was.
pub open spec fn closed_unpinned(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    victims: Seq<PanelId>,
) -> bool {
    if victims.len() == 0 {
        w2 == w
    } else {
        exists|t: CloseTrace| #[trigger]
            closes_in_order(t, w.now, w2.now, victims, w.next_panel, w2.next_panel, w.start) && w2
                == pushed_many(
                w,
                w2.now,
                w2.next_panel,
                trace_entries(t, victims, victims.len() as int),
            )
    }
}

impl Layout {
    /// Whether `p` is a pinned tab, where `pins` are the panels that the
    /// shell keeps as pinned (TO-4).
    pub fn is_pinned(&self, pins: &[PanelId], p: PanelId) -> (r: bool)
        ensures
            r == spec_pinned(self@.now, pins@, p),
    {
        proof {
            use_type_invariant(self);
        }
        if !self.arena.has_panel(p) {
            return false;
        }
        proof {
            self@.now.lemma_panel(p);
        }
        let mut i: usize = 0;
        while i < pins.len()
            invariant
                self.arena.repr_ok(),
                self@.now == self.arena@,
                self@.now.info.contains_key(p),
                self@.now.is_group(self@.now.info[p].group),
                i <= pins@.len(),
                forall|k: int| 0 <= k < i ==> pins@[k] != p,
            decreases pins@.len() - i,
        {
            if pins[i].same(p) {
                return matches!(self.arena.region(self.arena.panel_group(p)), Region::Centre)
                    && !matches!(self.arena.panel_facts(p).role, PanelRole::Start);
            }
            i += 1;
        }
        false
    }

    /// The tabs of group `g` with the pinned ones first, and the place the
    /// shown one has there (TO-5).
    fn settled_tabs(&self, pins: &[PanelId], g: NodeId) -> (r: (Vec<PanelId>, usize))
        requires
            self@.now.is_group(g),
        ensures
            spec_settled_node(self@.now, pins@, g).kind == (KindModel::TabGroup {
                panels: r.0@,
                active: r.1 as nat,
                collapsed: self@.now.nodes[g].kind->collapsed,
            }),
    {
        proof {
            use_type_invariant(self);
            self@.now.lemma_node(g);
            lemma_settled_tabs(self@.now, pins@, g);
        }
        let tabs = self.arena.tabs(g);
        let shown = get(&tabs, self.arena.active(g));
        let mut first: Vec<PanelId> = Vec::new();
        let mut rest: Vec<PanelId> = Vec::new();
        let mut i: usize = 0;
        proof {
            assert(tabs@.take(0) =~= Seq::<PanelId>::empty());
        }
        while i < tabs.len()
            invariant
                i <= tabs@.len(),
                first@ == keep(tabs@.take(i as int), pinned_in(self@.now, pins@)),
                rest@ == keep(tabs@.take(i as int), loose_in(self@.now, pins@)),
            decreases tabs@.len() - i,
        {
            let p = get(&tabs, i);
            proof {
                lemma_keep_step(tabs@, pinned_in(self@.now, pins@), i as int);
                lemma_keep_step(tabs@, loose_in(self@.now, pins@), i as int);
            }
            if self.is_pinned(pins, p) {
                first.push(p);
            } else {
                rest.push(p);
            }
            i += 1;
        }
        vec_append(&mut first, &rest);
        proof {
            assert(tabs@.take(i as int) =~= tabs@);
            assert(tabs@.contains(shown));
        }
        let at = if let Some(at) = index_of_panel(&first, shown) {
            at
        } else {
            0
        };
        (first, at)
    }

    /// Puts the pinned tabs of every group before its others, both in the
    /// order they had, and ends the preview's or thread's mark of each, which
    /// an undo may have brought back (TO-5). Every group shows the panel it
    /// showed, and nothing else changes. It is no step to undo: the shell calls it after
    /// each edit, an undo too, and it changes nothing where the tabs stand
    /// so already.
    pub fn settle_pins(&mut self, pins: &[PanelId])
        ensures
            final(self)@.now == spec_settled(old(self)@.now, pins@),
            final(self)@ == (if final(self)@.now == old(self)@.now {
                old(self)@
            } else {
                replaced(old(self)@, final(self)@.now)
            }),
            // The same, on the tabs: every group has the panels it had and
            // shows the one it showed; no pinned tab stands after another;
            // and of two that are both pinned, or both not, the first stays
            // first.
            forall|g: NodeId| #[trigger]
                old(self)@.now.is_group(g) ==> {
                    let (m, m2) = (old(self)@.now, final(self)@.now);
                    &&& m2.is_group(g)
                    &&& m2.tabs(g).to_multiset() == m.tabs(g).to_multiset()
                    &&& m2.tabs(g)[m2.nodes[g].kind->active as int] == m.tabs(
                        g,
                    )[m.nodes[g].kind->active as int]
                },
            forall|g: NodeId, i: int, j: int|
                #![trigger final(self)@.now.tabs(g)[i], final(self)@.now.tabs(g)[j]]
                final(self)@.now.is_group(g) && 0 <= i < j < final(self)@.now.tabs(g).len()
                    && spec_pinned(final(self)@.now, pins@, final(self)@.now.tabs(g)[j])
                    ==> spec_pinned(final(self)@.now, pins@, final(self)@.now.tabs(g)[i]),
            forall|p: PanelId| #[trigger]
                spec_pinned(final(self)@.now, pins@, p)
                    ==> final(self)@.now.info[p].opened_by is None,
            final(self)@.now.focused_panel() == old(self)@.now.focused_panel(),
    {
        proof {
            use_type_invariant(&*self);
        }
        let ghost m = self@.now;
        let mut arena = self.arena.dup();
        let ids = self.arena.node_ids();
        let mut changed = false;
        let mut k: usize = 0;
        proof {
            assert(ids@.take(0) =~= Seq::<NodeId>::empty());
            assert(arena@.nodes =~= settled_upto(m, pins@, ids@, 0).nodes);
        }
        while k < ids.len()
            invariant
                k <= ids@.len(),
                m == self@.now,
                self@ == old(self)@,
                m.core(),
                ids@.no_duplicates(),
                forall|n: NodeId| ids@.contains(n) <==> m.nodes.contains_key(n),
                arena.repr_ok(),
                arena.dead() == self.arena.dead(),
                arena@ == settled_upto(m, pins@, ids@, k as int),
                !changed ==> arena@ == m,
                changed ==> arena@.nodes != m.nodes,
            decreases ids@.len() - k,
        {
            let n = get(&ids, k);
            let ghost before = arena@;
            proof {
                assert(ids@.contains(n));
                assert forall|x: NodeId| #[trigger]
                    ids@.take(k as int + 1).contains(x) <==> ids@.take(k as int).contains(x) || x
                        == n by {
                    assert(ids@.take(k as int + 1) =~= ids@.take(k as int).push(n));
                    lemma_push_contains(ids@.take(k as int), n);
                }
                if ids@.take(k as int).contains(n) {
                    let x = choose|x: int| 0 <= x < k && ids@.take(k as int)[x] == n;
                    assert(ids@[x] == ids@[k as int]);
                }
                assert(before.nodes[n] == m.nodes[n]);
            }
            if self.arena.is_group(n) {
                let (tabs, active) = self.settled_tabs(pins, n);
                let was = self.arena.tabs(n);
                let same = same_panels(&tabs, &was);
                proof {
                    m.lemma_node(n);
                    lemma_settled_tabs(m, pins@, n);
                    if same {
                        lemma_settled_as_it_was(m, pins@, n);
                    }
                }
                if !same {
                    arena.set_tabs(n, tabs, active);
                    changed = true;
                    proof {
                        assert(arena@.tabs(n) == tabs@);
                        assert(m.tabs(n) == was@);
                    }
                }
            }
            proof {
                assert(arena@.nodes =~= settled_upto(m, pins@, ids@, k as int + 1).nodes);
            }
            k += 1;
        }
        proof {
            assert(ids@.take(k as int) =~= ids@);
            assert(arena@.nodes =~= spec_settled(m, pins@).nodes);
        }
        let moved = changed;
        let ghost nodes = arena@.nodes;
        let all = self.arena.panel_ids();
        let mut ended = false;
        // A pinned tab that still had a mark.
        let ghost mut had: PanelId = arbitrary();
        let mut k: usize = 0;
        proof {
            assert(all@.take(0) =~= Seq::<PanelId>::empty());
            assert(arena@.info =~= panels_upto(m, pins@, all@, 0));
        }
        while k < all.len()
            invariant
                k <= all@.len(),
                m == self@.now,
                self@ == old(self)@,
                self.arena.repr_ok(),
                self.arena@ == m,
                forall|p: PanelId| all@.contains(p) <==> m.info.contains_key(p),
                arena.repr_ok(),
                arena.dead() == self.arena.dead(),
                arena@ == (LayoutModel { nodes, info: panels_upto(m, pins@, all@, k as int), ..m }),
                !ended ==> arena@.info == m.info,
                ended ==> spec_pinned(m, pins@, had) && m.info[had].opened_by is Some,
            decreases all@.len() - k,
        {
            let p = get(&all, k);
            proof {
                assert(all@.contains(p));
                assert(all@.take(k as int + 1) =~= all@.take(k as int).push(p));
                lemma_push_contains(all@.take(k as int), p);
            }
            if self.arena.panel_mark(p).is_some() && self.is_pinned(pins, p) {
                arena.table_set_mark(p, None);
                ended = true;
                proof {
                    had = p;
                }
            }
            proof {
                assert(arena@.info =~= panels_upto(m, pins@, all@, k as int + 1));
            }
            k += 1;
        }
        proof {
            assert(all@.take(k as int) =~= all@);
            assert(arena@.info =~= spec_settled(m, pins@).info);
            assert(arena@ == spec_settled(m, pins@));
            lemma_settled(m, pins@);
            if ended {
                assert(arena@.info[had] != m.info[had]);
            }
        }
        if moved || ended {
            let closed: Vec<ClosedPanel> = Vec::new();
            self.commit(arena, self.next_panel, false, false, None, &closed);
        }
    }

    /// Closes what the edit `what` closes, but for the pinned tabs, by
    /// [`Layout::close`]'s rules and in one step to undo (TO-6): group by
    /// group in reading order, and tab by tab. Where every panel it would
    /// close is pinned, or there is none, nothing changes.
    ///
    /// # Errors
    ///
    /// `Stale` or `NotTabGroup` when `what` names no live panel or tab group
    /// (LT-10). `LastPanel` and `Exhausted` as [`Layout::close`] gives them,
    /// and never while a tab is pinned. The workspace is then unchanged
    /// (LT-2).
    pub fn close_unpinned(&mut self, what: Closing, pins: &[PanelId]) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    let m = old(self)@.now;
                    let m2 = final(self)@.now;
                    let reg = m.region_of(spec_group_named(m, what));
                    &&& m.is_group(spec_group_named(m, what))
                    &&& what matches Closing::Panel(p) ==> m.info.contains_key(p)
                    &&& exists|s: Seq<NodeId>| #[trigger]
                        is_reading_order(m, reg, s) && closed_unpinned(
                            old(self)@,
                            final(self)@,
                            spec_closing(m, what, pins@, s),
                        )
                    // The same, on the panels: exactly those that `what`
                    // would close and that are not pinned have gone, the
                    // others are where they were, and other regions are as
                    // they were.
                    &&& forall|q: PanelId| #[trigger]
                        m.info.contains_key(q) ==> (m2.info.contains_key(q) <==> !spec_closes(
                            m,
                            what,
                            pins@,
                            q,
                        ))
                    &&& survivors_stay(m, m2)
                    &&& same_outside(m, m2, reg)
                },
                Err(e) => final(self)@ == old(self)@ && close_unpinned_err(
                    old(self)@.now,
                    what,
                    pins@,
                    old(self)@.next_panel,
                    e,
                ),
            },
            // A pinned tab is still there, and still pinned.
            forall|q: PanelId| #[trigger]
                spec_pinned(old(self)@.now, pins@, q) ==> spec_pinned(final(self)@.now, pins@, q),
            // The close key on a pinned tab changes nothing.
            what matches Closing::Panel(p) && spec_pinned(old(self)@.now, pins@, p) ==> r is Ok
                && final(self)@ == old(self)@,
            // Closing all but a live group, or all but its shown tab, is
            // never refused, and nothing is while a tab is pinned.
            (what is OtherTabs || what is OtherGroups) && old(self)@.now.is_group(
                spec_group_named(old(self)@.now, what),
            ) ==> r is Ok,
            r matches Err(e) && (e is LastPanel || e is Exhausted) ==> forall|q: PanelId|
                !#[trigger] spec_pinned(old(self)@.now, pins@, q),
    {
        proof {
            use_type_invariant(&*self);
        }
        let ghost m = self@.now;
        let g = match what {
            Closing::Panel(p) => {
                if !self.arena.has_panel(p) {
                    return Err(EditError::Stale);
                }
                proof {
                    m.lemma_panel(p);
                }
                self.arena.panel_group(p)
            },
            Closing::Group(g) | Closing::OtherTabs(g) | Closing::OtherGroups(g) => {
                self.arena.check_group(g)?;
                g
            },
        };
        let region = self.arena.region(g);
        let order = self.arena.reading_order(region);
        proof {
            assert forall|i: int| 0 <= i < order@.len() implies m.is_group(
                #[trigger] order@[i],
            ) by {
                assert(order@.contains(order@[i]));
            }
        }
        let victims = self.closing(what, pins, &order);
        proof {
            lemma_closing(m, what, pins@, order@);
            assert forall|q: PanelId| #[trigger] m.info.contains_key(q) implies (victims@.contains(
                q,
            ) <==> spec_closes(m, what, pins@, q)) by {
                m.lemma_panel(q);
                if spec_closes(m, what, pins@, q) {
                    assert(order@.contains(m.info[q].group));
                }
            }
            assert forall|i: int| 0 <= i < victims@.len() implies m.info.contains_key(
                #[trigger] victims@[i],
            ) && m.panel_region(victims@[i]) == region by {
                assert(victims@.contains(victims@[i]));
            }
        }
        if victims.is_empty() {
            return Ok(());
        }
        let mut arena = self.arena.dup();
        match arena.close_all(&victims, Ghost(region), self.next_panel, self.start) {
            Err(e) => {
                proof {
                    assert forall|q: PanelId| !#[trigger] spec_pinned(m, pins@, q) by {
                        if spec_pinned(m, pins@, q) {
                            assert(victims@.contains(q));
                        }
                    }
                    if what is OtherTabs || what is OtherGroups {
                        lemma_something_stays(m, what, pins@, victims@);
                    }
                }
                Err(e)
            },
            Ok(out) => {
                let ghost t = choose|t: CloseTrace| #[trigger]
                    closes_in_order(
                        t,
                        m,
                        arena@,
                        victims@,
                        self.next_panel as nat,
                        out.next_panel as nat,
                        self.start,
                    ) && out.entries@ == trace_entries(t, victims@, victims@.len() as int);
                self.commit(arena, out.next_panel, true, true, None, &out.entries);
                proof {
                    assert(closes_in_order(
                        t,
                        m,
                        self@.now,
                        victims@,
                        old(self)@.next_panel,
                        self@.next_panel,
                        old(self)@.start,
                    ));
                    assert(closed_unpinned(old(self)@, self@, victims@));
                }
                Ok(())
            },
        }
    }

    /// The panels of the groups `order` that `what` closes, in the order
    /// they close in (TO-6).
    fn closing(&self, what: Closing, pins: &[PanelId], order: &Vec<NodeId>) -> (r: Vec<PanelId>)
        requires
            forall|i: int| 0 <= i < order@.len() ==> self@.now.is_group(#[trigger] order@[i]),
        ensures
            r@ == spec_closing(self@.now, what, pins@, order@),
    {
        proof {
            use_type_invariant(self);
        }
        let ghost m = self@.now;
        let ghost pred = closes_in(m, what, pins@);
        let mut out: Vec<PanelId> = Vec::new();
        let mut j: usize = 0;
        while j < order.len()
            invariant
                j <= order@.len(),
                m == self@.now,
                m == self.arena@,
                m.core(),
                self.arena.repr_ok(),
                pred == closes_in(m, what, pins@),
                forall|i: int| 0 <= i < order@.len() ==> m.is_group(#[trigger] order@[i]),
                out@ == spec_closing(m, what, pins@, order@.take(j as int)),
            decreases order@.len() - j,
        {
            let g = get(order, j);
            let tabs = self.arena.tabs(g);
            let ghost done = out@;
            let mut i: usize = 0;
            proof {
                assert(tabs@.take(0) =~= Seq::<PanelId>::empty());
                assert(done + keep(tabs@.take(0), pred) =~= done);
            }
            while i < tabs.len()
                invariant
                    i <= tabs@.len(),
                    m == self@.now,
                    m.core(),
                    m.is_group(g),
                    tabs@ == m.tabs(g),
                    pred == closes_in(m, what, pins@),
                    out@ == done + keep(tabs@.take(i as int), pred),
                decreases tabs@.len() - i,
            {
                let p = get(&tabs, i);
                proof {
                    m.lemma_tab(g, i as int);
                    lemma_keep_step(tabs@, pred, i as int);
                }
                if self.takes(what, p) && !self.is_pinned(pins, p) {
                    out.push(p);
                }
                proof {
                    assert(out@ =~= done + keep(tabs@.take(i as int + 1), pred));
                }
                i += 1;
            }
            proof {
                assert(tabs@.take(i as int) =~= tabs@);
                assert(order@.take(j as int + 1).drop_last() =~= order@.take(j as int));
            }
            j += 1;
        }
        proof {
            assert(order@.take(j as int) =~= order@);
        }
        out
    }
}

/// Whether `a` and `b` are the same panels in the same order.
fn same_panels(a: &Vec<PanelId>, b: &Vec<PanelId>) -> (r: bool)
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
            forall|k: int| 0 <= k < i ==> a@[k] == b@[k],
        decreases a@.len() - i,
    {
        if !get(a, i).same(get(b, i)) {
            return false;
        }
        i += 1;
    }
    proof {
        assert(a@ =~= b@);
    }
    true
}

/// `m` with the first `k` of the nodes `ids` settled.
spec fn settled_upto(m: LayoutModel, pins: Seq<PanelId>, ids: Seq<NodeId>, k: int) -> LayoutModel {
    LayoutModel {
        nodes: IMap::new(
            |n: NodeId| m.nodes.contains_key(n),
            |n: NodeId|
                if ids.take(k).contains(n) {
                    spec_settled_node(m, pins, n)
                } else {
                    m.nodes[n]
                },
        ),
        ..m
    }
}

/// The panel records of `m` with those of the first `k` of the panels `ids`
/// settled.
spec fn panels_upto(m: LayoutModel, pins: Seq<PanelId>, ids: Seq<PanelId>, k: int) -> IMap<
    PanelId,
    PanelInfoModel,
> {
    IMap::new(
        |p: PanelId| m.info.contains_key(p),
        |p: PanelId|
            if ids.take(k).contains(p) {
                spec_settled_panel(m, pins, p)
            } else {
                m.info[p]
            },
    )
}

/// `keep` by a predicate and by its opposite split a sequence in two.
proof fn lemma_split<T>(s: Seq<T>, yes: spec_fn(T) -> bool, no: spec_fn(T) -> bool)
    requires
        forall|x: T| #[trigger] yes(x) == !no(x),
    ensures
        keep(s, yes).len() + keep(s, no).len() == s.len(),
        (keep(s, yes) + keep(s, no)).to_multiset() == s.to_multiset(),
    decreases s.len(),
{
    broadcast use vstd::seq_lib::group_to_multiset_ensures;

    if s.len() == 0 {
        assert(keep(s, yes) + keep(s, no) =~= s);
    } else {
        let t = s.drop_last();
        let x = s.last();
        lemma_split(t, yes, no);
        assert(s =~= t.push(x));
        vstd::seq_lib::lemma_multiset_commutative(keep(t, yes), keep(t, no));
        vstd::seq_lib::lemma_multiset_commutative(keep(s, yes), keep(s, no));
        assert(yes(x) == !no(x));
    }
}

/// What settling the tabs of one group gives: the same panels, each once,
/// the pinned ones first.
proof fn lemma_settled_tabs(m: LayoutModel, pins: Seq<PanelId>, g: NodeId)
    requires
        m.core(),
        m.is_group(g),
    ensures
        ({
            let tabs = spec_settled_tabs(m, pins, g);
            let shown = m.tabs(g)[m.nodes[g].kind->active as int];
            &&& tabs.len() == m.tabs(g).len()
            &&& tabs.no_duplicates()
            &&& tabs.to_multiset() == m.tabs(g).to_multiset()
            &&& forall|p: PanelId| #[trigger] tabs.contains(p) <==> m.tabs(g).contains(p)
            &&& forall|i: int, j: int|
                0 <= i < j < tabs.len() && spec_pinned(m, pins, #[trigger] tabs[j]) ==> spec_pinned(
                    m,
                    pins,
                    #[trigger] tabs[i],
                )
            &&& 0 <= tabs.index_of(shown) < tabs.len()
            &&& tabs[tabs.index_of(shown)] == shown
        }),
{
    m.lemma_node(g);
    let s = m.tabs(g);
    let (yes, no) = (pinned_in(m, pins), loose_in(m, pins));
    let (first, rest) = (keep(s, yes), keep(s, no));
    let tabs = first + rest;
    lemma_split(s, yes, no);
    lemma_keep_no_duplicates(s, yes);
    lemma_keep_no_duplicates(s, no);
    assert forall|p: PanelId| #[trigger] tabs.contains(p) <==> s.contains(p) by {
        lemma_keep_contains(s, yes, p);
        lemma_keep_contains(s, no, p);
        if first.contains(p) {
            assert(tabs[first.index_of(p)] == p);
        }
        if rest.contains(p) {
            assert(tabs[first.len() + rest.index_of(p)] == p);
        }
        if tabs.contains(p) {
            let i = tabs.index_of(p);
            if i < first.len() {
                assert(first[i] == p);
            } else {
                assert(rest[i - first.len()] == p);
            }
        }
    }
    assert forall|i: int| 0 <= i < tabs.len() implies (spec_pinned(m, pins, #[trigger] tabs[i])
        <==> i < first.len()) by {
        if i < first.len() {
            assert(first.contains(first[i]));
            lemma_keep_contains(s, yes, first[i]);
        } else {
            assert(rest.contains(rest[i - first.len()]));
            lemma_keep_contains(s, no, rest[i - first.len()]);
        }
    }
    assert(tabs.no_duplicates());
    let shown = s[m.nodes[g].kind->active as int];
    assert(s.contains(shown));
    assert(tabs.contains(shown));
}

/// Where settling leaves the tabs of a group as they are, it leaves the
/// whole of it so.
proof fn lemma_settled_as_it_was(m: LayoutModel, pins: Seq<PanelId>, g: NodeId)
    requires
        m.core(),
        m.is_group(g),
        spec_settled_tabs(m, pins, g) == m.tabs(g),
    ensures
        spec_settled_node(m, pins, g) == m.nodes[g],
{
    m.lemma_node(g);
    let tabs = m.tabs(g);
    let a = m.nodes[g].kind->active as int;
    assert(tabs.contains(tabs[a]));
    assert(tabs.index_of(tabs[a]) == a);
}

/// TO-5. A settled arrangement is as sound as it was, and reads as
/// [`Layout::settle_pins`] says.
proof fn lemma_settled(m: LayoutModel, pins: Seq<PanelId>)
    requires
        m.wf(),
    ensures
        ({
            let m2 = spec_settled(m, pins);
            &&& m2.wf()
            &&& forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) <==> m.nodes.contains_key(n)
            &&& forall|g: NodeId| #[trigger]
                m.is_group(g) ==> {
                    &&& m2.is_group(g)
                    &&& m2.tabs(g) == spec_settled_tabs(m, pins, g)
                    &&& m2.tabs(g).to_multiset() == m.tabs(g).to_multiset()
                    &&& m2.tabs(g)[m2.nodes[g].kind->active as int] == m.tabs(
                        g,
                    )[m.nodes[g].kind->active as int]
                }
            &&& forall|p: PanelId| #[trigger] spec_pinned(m2, pins, p) == spec_pinned(m, pins, p)
            &&& forall|g: NodeId, i: int, j: int|
                #![trigger m2.tabs(g)[i], m2.tabs(g)[j]]
                m2.is_group(g) && 0 <= i < j < m2.tabs(g).len() && spec_pinned(
                    m2,
                    pins,
                    m2.tabs(g)[j],
                ) ==> spec_pinned(m2, pins, m2.tabs(g)[i])
            &&& forall|p: PanelId| #[trigger]
                spec_pinned(m2, pins, p) ==> m2.info[p].opened_by is None
            &&& m2.focused_panel() == m.focused_panel()
        }),
{
    let m2 = spec_settled(m, pins);
    m.lemma_roots();
    assert forall|g: NodeId| #[trigger] m.is_group(g) implies {
        &&& m2.is_group(g)
        &&& m2.tabs(g) == spec_settled_tabs(m, pins, g)
        &&& m2.tabs(g).to_multiset() == m.tabs(g).to_multiset()
        &&& m2.tabs(g)[m2.nodes[g].kind->active as int] == m.tabs(g)[m.nodes[g].kind->active as int]
    } by {
        lemma_settled_tabs(m, pins, g);
    }
    assert forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) implies m2.node_wf(n) by {
        m.lemma_node(n);
        if m.is_group(n) {
            lemma_settled_tabs(m, pins, n);
            assert forall|i: int| 0 <= i < m2.tabs(n).len() implies m2.info.contains_key(
                #[trigger] m2.tabs(n)[i],
            ) && m2.info[m2.tabs(n)[i]].group == n by {
                assert(m2.tabs(n).contains(m2.tabs(n)[i]));
                let j = m.tabs(n).index_of(m2.tabs(n)[i]);
                assert(m.tabs(n)[j] == m2.tabs(n)[i]);
            }
        } else {
            let ch = m.children(n);
            let i0 = choose|i: int| 0 <= i < ch.len() && !m.is_collapsed(#[trigger] ch[i]);
            assert(!m2.is_collapsed(ch[i0]));
        }
    }
    assert forall|p: PanelId| #[trigger] m2.info.contains_key(p) implies m2.panel_core(p) by {
        m.lemma_panel(p);
        lemma_settled_tabs(m, pins, m.info[p].group);
    }
    lemma_core_intro(m, m2);
    assert(m2.marks_wf()) by {
        reveal(LayoutModel::marks_wf);
        assert forall|p: PanelId| #[trigger] m2.info.contains_key(p) implies m2.mark_ok(p) by {
            assert(m.mark_ok(p));
        }
    }
    assert(m2.links_wf()) by {
        reveal(LayoutModel::links_wf);
        assert forall|l: super::Link| #[trigger] m2.links.contains(l) implies m2.link_ok(l) by {
            assert(m.link_ok(l));
        }
    }
    assert forall|p: PanelId| #[trigger] spec_pinned(m2, pins, p) == spec_pinned(m, pins, p) by {
        if m.info.contains_key(p) {
            m.lemma_panel(p);
        }
    }
    assert forall|g: NodeId, i: int, j: int|
        #![trigger m2.tabs(g)[i], m2.tabs(g)[j]]
        m2.is_group(g) && 0 <= i < j < m2.tabs(g).len() && spec_pinned(
            m2,
            pins,
            m2.tabs(g)[j],
        ) implies spec_pinned(m2, pins, m2.tabs(g)[i]) by {
        assert(m.is_group(g));
        lemma_settled_tabs(m, pins, g);
        assert(spec_pinned(m, pins, m2.tabs(g)[j]));
        assert(spec_pinned(m, pins, m2.tabs(g)[i]));
    }
}

/// What [`spec_closing`] holds: each panel of the groups `s` that is closed,
/// once.
proof fn lemma_closing(m: LayoutModel, what: Closing, pins: Seq<PanelId>, s: Seq<NodeId>)
    requires
        m.core(),
        s.no_duplicates(),
        forall|i: int| 0 <= i < s.len() ==> m.is_group(#[trigger] s[i]),
    ensures
        spec_closing(m, what, pins, s).no_duplicates(),
        forall|p: PanelId| #[trigger]
            spec_closing(m, what, pins, s).contains(p) <==> m.info.contains_key(p) && s.contains(
                m.info[p].group,
            ) && spec_closes(m, what, pins, p),
    decreases s.len(),
{
    let all = spec_closing(m, what, pins, s);
    if s.len() > 0 {
        let t = s.drop_last();
        let g = s.last();
        let pred = closes_in(m, what, pins);
        let before = spec_closing(m, what, pins, t);
        let last = keep(m.tabs(g), pred);
        lemma_closing(m, what, pins, t);
        m.lemma_node(g);
        lemma_keep_no_duplicates(m.tabs(g), pred);
        assert(s =~= t.push(g));
        lemma_push_contains(t, g);
        assert forall|p: PanelId| #[trigger]
            all.contains(p) <==> m.info.contains_key(p) && s.contains(m.info[p].group)
                && spec_closes(m, what, pins, p) by {
            lemma_keep_contains(m.tabs(g), pred, p);
            if m.info.contains_key(p) {
                m.lemma_panel(p);
            }
            if m.tabs(g).contains(p) {
                m.lemma_tab(g, m.tabs(g).index_of(p));
            }
            if before.contains(p) {
                assert(all[before.index_of(p)] == p);
            }
            if last.contains(p) {
                assert(all[before.len() + last.index_of(p)] == p);
            }
            if all.contains(p) {
                let i = all.index_of(p);
                if i < before.len() {
                    assert(before[i] == p);
                } else {
                    assert(last[i - before.len()] == p);
                }
            }
        }
        assert forall|i: int, j: int| 0 <= i < j < all.len() implies all[i] != all[j] by {
            if i < before.len() && j >= before.len() {
                let p = last[j - before.len()];
                assert(last.contains(p));
                lemma_keep_contains(m.tabs(g), pred, p);
                m.lemma_tab(g, m.tabs(g).index_of(p));
                if before[i] == p {
                    assert(before.contains(p));
                    assert(t.contains(g));
                    let x = t.index_of(g);
                    assert(s[x] == s[s.len() - 1]);
                }
            }
        }
    }
}

/// Closing all but one group, or all but one tab, leaves the centre a panel.
proof fn lemma_something_stays(
    m: LayoutModel,
    what: Closing,
    pins: Seq<PanelId>,
    victims: Seq<PanelId>,
)
    requires
        m.wf(),
        what is OtherTabs || what is OtherGroups,
        m.is_group(spec_group_named(m, what)),
        forall|p: PanelId| #[trigger]
            m.info.contains_key(p) ==> (victims.contains(p) <==> spec_closes(m, what, pins, p)),
    ensures
        !centre_within(m, victims),
{
    let g = spec_group_named(m, what);
    m.lemma_node(g);
    let a = m.nodes[g].kind->active as int;
    m.lemma_tab(g, a);
    if m.region_of(g) !is Centre {
        m.lemma_roots();
        let e = super::local::lemma_expanded_below(m, m.roots[Region::Centre]);
        m.lemma_node(e);
        m.lemma_tab(e, 0);
        assert(m.info.contains_key(m.tabs(e)[0]));
    } else {
        assert(m.info.contains_key(m.tabs(g)[a]));
    }
}

/// TO-5. Settling a settled arrangement changes nothing, so it may run after
/// every edit.
pub proof fn lemma_to5_settling_twice_is_settling_once(m: LayoutModel, pins: Seq<PanelId>)
    requires
        m.wf(),
    ensures
        spec_settled(spec_settled(m, pins), pins) == spec_settled(m, pins),
{
    let m2 = spec_settled(m, pins);
    lemma_settled(m, pins);
    assert forall|g: NodeId| #[trigger] m2.is_group(g) implies spec_settled_node(m2, pins, g)
        == m2.nodes[g] by {
        assert(m.is_group(g));
        lemma_settled_tabs(m, pins, g);
        let s = m.tabs(g);
        let (yes, no) = (pinned_in(m, pins), loose_in(m, pins));
        assert(pinned_in(m2, pins) =~= yes);
        assert(loose_in(m2, pins) =~= no);
        lemma_kept_again(s, yes, no);
        assert(spec_settled_tabs(m2, pins, g) == m2.tabs(g));
        lemma_settled_as_it_was(m2, pins, g);
    }
    assert(spec_settled(m2, pins).nodes =~= m2.nodes);
    assert(spec_settled(m2, pins).info =~= m2.info);
}

/// `keep` over what two opposite predicates kept, one after the other.
proof fn lemma_kept_again<T>(s: Seq<T>, yes: spec_fn(T) -> bool, no: spec_fn(T) -> bool)
    requires
        forall|x: T| #[trigger] yes(x) == !no(x),
    ensures
        keep(keep(s, yes) + keep(s, no), yes) == keep(s, yes),
        keep(keep(s, yes) + keep(s, no), no) == keep(s, no),
{
    let (a, b) = (keep(s, yes), keep(s, no));
    assert forall|i: int| 0 <= i < a.len() implies yes(#[trigger] a[i]) by {
        assert(a.contains(a[i]));
        lemma_keep_contains(s, yes, a[i]);
    }
    assert forall|i: int| 0 <= i < b.len() implies no(#[trigger] b[i]) by {
        assert(b.contains(b[i]));
        lemma_keep_contains(s, no, b[i]);
    }
    lemma_keep_of_two(a, b, yes);
    lemma_keep_of_two(a, b, no);
    lemma_keep_all_or_none(a, yes);
    lemma_keep_all_or_none(b, no);
    assert forall|i: int| 0 <= i < b.len() implies !yes(#[trigger] b[i]) by {}
    assert forall|i: int| 0 <= i < a.len() implies !no(#[trigger] a[i]) by {}
    lemma_keep_all_or_none(b, yes);
    lemma_keep_all_or_none(a, no);
    assert(a + Seq::<T>::empty() =~= a);
    assert(Seq::<T>::empty() + b =~= b);
}

/// `keep` of two sequences, one after the other.
proof fn lemma_keep_of_two<T>(a: Seq<T>, b: Seq<T>, pred: spec_fn(T) -> bool)
    ensures
        keep(a + b, pred) == keep(a, pred) + keep(b, pred),
    decreases b.len(),
{
    if b.len() == 0 {
        assert(a + b =~= a);
        assert(keep(a, pred) + keep(b, pred) =~= keep(a, pred));
    } else {
        assert((a + b).drop_last() =~= a + b.drop_last());
        lemma_keep_of_two(a, b.drop_last(), pred);
        assert(keep(a + b, pred) =~= keep(a, pred) + keep(b, pred));
    }
}

/// `keep` where every element, or none, satisfies the predicate.
proof fn lemma_keep_all_or_none<T>(s: Seq<T>, pred: spec_fn(T) -> bool)
    ensures
        (forall|i: int| 0 <= i < s.len() ==> pred(#[trigger] s[i])) ==> keep(s, pred) == s,
        (forall|i: int| 0 <= i < s.len() ==> !pred(#[trigger] s[i])) ==> keep(s, pred) == Seq::<
            T,
        >::empty(),
    decreases s.len(),
{
    if s.len() > 0 {
        let t = s.drop_last();
        lemma_keep_all_or_none(t, pred);
        assert(s =~= t.push(s.last()));
        assert(s.last() == s[s.len() - 1]);
        assert forall|i: int| 0 <= i < t.len() implies t[i] == s[i] by {}
    } else {
        assert(s =~= Seq::<T>::empty());
    }
}

/// TO-5, in values: a tab pinned at the third of four places comes to the
/// first, and the one shown stays shown.
pub proof fn lemma_to5_an_example(
    m: LayoutModel,
    g: NodeId,
    a: PanelId,
    b: PanelId,
    c: PanelId,
    d: PanelId,
)
    requires
        m.wf(),
        m.is_group(g),
        m.region_of(g) is Centre,
        m.tabs(g) == seq![a, b, c, d],
        m.nodes[g].kind->active == 1,
    ensures
        ({
            let m2 = spec_settled(m, seq![c]);
            &&& m2.tabs(g) == seq![c, a, b, d]
            &&& m2.nodes[g].kind->active == 2
        }),
{
    let pins = seq![c];
    let s = m.tabs(g);
    m.lemma_node(g);
    m.lemma_tab(g, 0);
    m.lemma_tab(g, 1);
    m.lemma_tab(g, 2);
    m.lemma_tab(g, 3);
    assert(s[0] == a && s[1] == b && s[2] == c && s[3] == d);
    assert(pins[0] == c);
    assert(pins.contains(c));
    assert(!pins.contains(a) && !pins.contains(b) && !pins.contains(d));
    reveal_with_fuel(keep, 5);
    let (yes, no) = (pinned_in(m, pins), loose_in(m, pins));
    assert(s.drop_last() =~= seq![a, b, c]);
    assert(seq![a, b, c].drop_last() =~= seq![a, b]);
    assert(seq![a, b].drop_last() =~= seq![a]);
    assert(seq![a].drop_last() =~= Seq::<PanelId>::empty());
    assert(keep(s, yes) =~= seq![c]);
    assert(keep(s, no) =~= seq![a, b, d]);
    let tabs = spec_settled_tabs(m, pins, g);
    assert(tabs =~= seq![c, a, b, d]);
    lemma_settled_tabs(m, pins, g);
    assert(tabs[2] == b);
}

/// TO-6, in values: of a group with a pinned tab, closing the other tabs
/// leaves the pinned one and the one shown, and closing the group leaves the
/// pinned one.
pub proof fn lemma_to6_an_example(m: LayoutModel, g: NodeId, a: PanelId, b: PanelId, c: PanelId)
    requires
        m.wf(),
        m.is_group(g),
        m.region_of(g) is Centre,
        m.tabs(g) == seq![a, b, c],
        m.nodes[g].kind->active == 2,
    ensures
        spec_closing(m, Closing::OtherTabs(g), seq![a], seq![g]) == seq![b],
        spec_closing(m, Closing::Group(g), seq![a], seq![g]) == seq![b, c],
        spec_closing(m, Closing::Panel(a), seq![a], seq![g]) == Seq::<PanelId>::empty(),
        spec_closing(m, Closing::Panel(c), seq![a], seq![g]) == seq![c],
{
    let pins = seq![a];
    let s = m.tabs(g);
    m.lemma_node(g);
    m.lemma_tab(g, 0);
    m.lemma_tab(g, 1);
    m.lemma_tab(g, 2);
    assert(s[0] == a && s[1] == b && s[2] == c);
    assert(pins[0] == a);
    assert(pins.contains(a));
    assert(!pins.contains(b) && !pins.contains(c));
    reveal_with_fuel(keep, 4);
    reveal_with_fuel(spec_closing, 2);
    assert(seq![g].drop_last() =~= Seq::<NodeId>::empty());
    assert(s.drop_last() =~= seq![a, b]);
    assert(seq![a, b].drop_last() =~= seq![a]);
    assert(seq![a].drop_last() =~= Seq::<PanelId>::empty());
    assert(spec_closing(m, Closing::OtherTabs(g), pins, seq![g]) =~= seq![b]);
    assert(spec_closing(m, Closing::Group(g), pins, seq![g]) =~= seq![b, c]);
    assert(spec_closing(m, Closing::Panel(a), pins, seq![g]) =~= Seq::<PanelId>::empty());
    assert(spec_closing(m, Closing::Panel(c), pins, seq![g]) =~= seq![c]);
}

} // verus!
