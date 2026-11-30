// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Moving a panel or a whole tab group to another window's workspace
//! (LT-25). Both workspaces are inputs and outputs. Each moved panel
//! leaves the source by `close`'s rules and gets a fresh `PanelId` from the
//! destination's counter; filter links between panels that move together
//! are carried under the new IDs; both undo histories are emptied.
#[cfg(verus_only)]
use super::account::*;
use super::arena::Arena;
#[cfg(verus_only)]
use super::edit::*;
#[cfg(verus_only)]
use super::links::*;
#[cfg(verus_only)]
use super::local::*;
#[cfg(verus_only)]
use super::model::*;
use super::moves::is_start;
#[cfg(verus_only)]
use super::moves::*;
#[cfg(verus_only)]
use super::open::*;
#[cfg(verus_only)]
use super::ops::*;
use super::relocate::dir_axis_exec;
#[cfg(verus_only)]
use super::repair::*;
#[cfg(verus_only)]
use super::tree::*;
#[cfg(verus_only)]
use super::util::*;
use super::util::{get, index_of_panel, one};
#[cfg(verus_only)]
use super::*;
use super::{
    Axis, ClosedPanel, Dest, EditError, Layout, Link, NodeId, PanelFacts, PanelId, PanelRole,
    Region, Side,
};
use vstd::prelude::*;

verus! {

/// What `transfer` moves to another window.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TransferItem {
    /// One panel.
    Panel(PanelId),
    /// A tab group with all its panels, in order.
    Group(NodeId),
}

/// What `transfer` returns.
pub struct Transferred {
    /// Each moved panel's ID in the source workspace with its new ID in
    /// the destination, in tab order.
    pub panels: Vec<(PanelId, PanelId)>,
    /// The destination's tab group that holds the moved panels.
    pub group: NodeId,
    /// Whether the move cleared a timeline's thread place in the source,
    /// for the status line.
    pub lost_thread_place: bool,
}

/// The panels `item` names, in tab order.
pub open spec fn item_panels(m: LayoutModel, item: TransferItem) -> Seq<PanelId> {
    match item {
        TransferItem::Panel(p) => seq![p],
        TransferItem::Group(g) => m.tabs(g),
    }
}

/// The item can be moved: a live panel that is not a start panel, or a
/// live tab group that does not hold one (WF-10).
pub open spec fn item_ok(m: LayoutModel, item: TransferItem) -> bool {
    match item {
        TransferItem::Panel(p) => m.info.contains_key(p) && m.info[p].facts.role !is Start,
        TransferItem::Group(g) => m.is_group(g) && !replaces_start(m, g),
    }
}

/// The region the item is in.
pub open spec fn item_region(m: LayoutModel, item: TransferItem) -> Region {
    match item {
        TransferItem::Panel(p) => m.panel_region(p),
        TransferItem::Group(g) => m.nodes[g].region,
    }
}

/// What the arrival of panels with `facts` does to the destination
/// (LT-25): one fresh panel per moved panel, numbered from the
/// destination's counter in order, with the moved panel's facts, all in
/// tab group `h`, which is focused. Every panel that was there keeps its
/// facts and its group; the only panel that can leave is a start panel
/// whose place an arriving panel takes.
pub open spec fn arrived(
    m: LayoutModel,
    m2: LayoutModel,
    facts: Seq<PanelFacts>,
    news: Seq<PanelId>,
    h: NodeId,
    next: nat,
) -> bool {
    &&& news.len() == facts.len()
    &&& forall|i: int|
        0 <= i < news.len() ==> {
            let p = #[trigger] news[i];
            &&& p.spec_raw() == next + i
            &&& !m.info.contains_key(p)
            &&& m2.info.contains_key(p)
            &&& m2.info[p].facts == facts[i]
            &&& m2.info[p].group == h
        }
    &&& m2.is_group(h)
    &&& m2.focus == h
    &&& forall|q: PanelId| #[trigger]
        m2.info.contains_key(q) ==> m.info.contains_key(q) || news.contains(q)
    &&& forall|q: PanelId| #[trigger]
        m.info.contains_key(q) ==> m2.info.contains_key(q) || m.info[q].facts.role is Start
    &&& panels_stay(m, m2)
}

/// Link `l` is the filter link between the moved panels at tab indices `i`
/// and `j`, under their new IDs, and the source held that link.
pub open spec fn carries(
    src: ISet<Link>,
    olds: Seq<PanelId>,
    news: Seq<PanelId>,
    i: int,
    j: int,
    l: Link,
) -> bool {
    &&& 0 <= i < olds.len()
    &&& 0 <= j < olds.len()
    &&& src.contains(Link::Filter { from: olds[i], to: olds[j] })
    &&& l == (Link::Filter { from: news[i], to: news[j] })
}

/// LT-25: the links a transfer carries: every link of the source whose two
/// ends both moved, renamed to the fresh IDs.
pub open spec fn carried(src: ISet<Link>, olds: Seq<PanelId>, news: Seq<PanelId>) -> ISet<Link> {
    ISet::new(|l: Link| exists|i: int, j: int| #[trigger] carries(src, olds, news, i, j, l))
}

/// Timeline `t` has a thread place: a target link of its own.
pub open spec fn holds_place(m: LayoutModel, t: PanelId) -> bool {
    m.info.contains_key(t) && m.info[t].facts.role is Timeline && link_target(m, t) is Some
}

/// LT-25: the edit cleared a thread place: some timeline had one and no
/// longer has it.
pub open spec fn lost_place(m: LayoutModel, m2: LayoutModel) -> bool {
    exists|t: PanelId| #[trigger] holds_place(m, t) && !holds_place(m2, t)
}

/// The workspace after a transfer installed the arrangement `now`
/// (LT-25): the undo and redo stacks are empty, because an entry could
/// bring back a panel that now lives in the other window, and the panel
/// counter is at `next`.
pub open spec fn transferred(w: WorkspaceModel, now: LayoutModel, next: nat) -> WorkspaceModel {
    WorkspaceModel {
        now,
        undo: Seq::empty(),
        redo: Seq::empty(),
        next_panel: next,
        resize_run: None,
        jumps: jumps_after(w.jumps, w.jump_at, now),
        jump_at: jump_at_after(w.jumps, w.jump_at, now),
        retired: retired_after(w, now),
        ..w
    }
}

/// Where the first arriving panel goes.
enum Arrive {
    Tab(NodeId, usize),
    Beside(NodeId, Axis, Side),
    Dock(Region),
}

impl Arena {
    /// The first arriving panel: a tab of an existing group (for a single
    /// panel only), a new group beside one, or the single group of an empty
    /// dock.
    fn arrive_first(&mut self, facts: PanelFacts, dest: Dest, single: bool, next_panel: u64) -> (r:
        Result<(PanelId, NodeId), EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
            next_panel < u64::MAX,
            facts.role !is Start,
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok((p, h)) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& final(self)@.panels_below(next_panel as nat + 1)
                    &&& arrived(
                        old(self)@,
                        final(self)@,
                        seq![facts],
                        seq![p],
                        h,
                        next_panel as nat,
                    )
                    &&& final(self)@.tabs(h)[final(self)@.nodes[h].kind->active as int] == p
                    &&& forall|l: Link| #[trigger]
                        final(self)@.links.contains(l) ==> old(self)@.links.contains(l)
                    &&& (!single ==> !old(self)@.nodes.contains_key(h) && final(self)@.tabs(h)
                        == seq![p])
                },
                Err(e) => true,
            },
    {
        let ghost m = self@;
        let plan = match dest {
            Dest::Into(g, idx) => {
                if !single {
                    return Err(EditError::Incompatible);
                }
                Arrive::Tab(g, idx)
            },
            Dest::Beside(g, dir) => {
                let (axis, side) = dir_axis_exec(dir);
                Arrive::Beside(g, axis, side)
            },
            Dest::Region(r) => {
                proof {
                    m.lemma_roots();
                }
                match self.root(r) {
                    None => Arrive::Dock(r),
                    Some(root) => {
                        let target = self.region_group(r, root);
                        if single {
                            proof {
                                m.lemma_node(target);
                            }
                            let count = self.tab_count(target);
                            let act = self.active(target);
                            let at = if act < count {
                                act + 1
                            } else {
                                count
                            };
                            Arrive::Tab(target, at)
                        } else {
                            let axis = match r {
                                Region::Left | Region::Right => Axis::Vertical,
                                _ => Axis::Horizontal,
                            };
                            Arrive::Beside(target, axis, Side::After)
                        }
                    },
                }
            },
        };
        match plan {
            Arrive::Tab(g, idx) => {
                let p = match self.insert_op(facts, g, idx, next_panel) {
                    Ok(p) => p,
                    Err(e) => {
                        return Err(e);
                    },
                };
                let ghost m1 = self@;
                match self.focus_group_op(g) {
                    Ok(()) => {},
                    Err(e) => {
                        return Err(e);
                    },
                }
                proof {
                    let m2 = self@;
                    assert(m2.info.dom() =~= m1.info.dom());
                    assert forall|q: PanelId| #[trigger]
                        m2.info.contains_key(q) implies m.info.contains_key(q) || seq![p].contains(
                        q,
                    ) by {
                        assert(m1.info.dom().contains(q));
                        if q != p {
                            assert(m.info.dom().contains(q));
                        } else {
                            assert(seq![p][0] == q);
                        }
                    }
                    assert forall|q: PanelId| #[trigger]
                        m.info.contains_key(q) implies m2.info.contains_key(q)
                        || m.info[q].facts.role is Start by {
                        if !m1.info.dom().contains(q) {
                            m.lemma_node(g);
                        }
                    }
                    assert forall|l: Link| #[trigger] m2.links.contains(l) implies m.links.contains(
                        l,
                    ) by {
                        let l0 = choose|l0: Link|
                            m.links.contains(l0) && #[trigger] repaired_link(
                                m1,
                                l0,
                                None,
                                None,
                                false,
                            ) == Some(l);
                    }
                    assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies (
                    q.spec_raw() as nat) < next_panel as nat + 1 by {
                        assert(m1.info.dom().contains(q));
                    }
                    assert(seq![facts][0] == facts);
                    assert(seq![p][0] == p);
                    assert(m2.info.contains_key(p));
                    assert(m2.info[p].facts == facts && m2.info[p].group == g);
                    assert(m2.is_group(g) && m2.focus == g);
                    assert(panels_stay(m, m2)) by {
                        assert forall|q: PanelId| #[trigger]
                            m.info.contains_key(q) && m2.info.contains_key(
                                q,
                            ) implies m2.info[q].facts == m.info[q].facts && m2.info[q].group
                            == m.info[q].group by {
                            assert(m1.info.dom().contains(q));
                        }
                    }
                    assert(arrived(m, m2, seq![facts], seq![p], g, next_panel as nat));
                    assert(m2.panels_below(next_panel as nat + 1));
                }
                Ok((p, g))
            },
            Arrive::Beside(g, axis, side) => {
                let p = match self.split_op(g, axis, side, facts, next_panel) {
                    Ok(p) => p,
                    Err(e) => {
                        return Err(e);
                    },
                };
                let h = self.panel_group(p);
                proof {
                    let m2 = self@;
                    m2.lemma_node(h);
                    assert(seq![p][0] == p);
                    assert(seq![facts][0] == facts);
                    assert forall|q: PanelId| #[trigger]
                        m2.info.contains_key(q) implies m.info.contains_key(q) || seq![p].contains(
                        q,
                    ) by {
                        assert(m2.info.dom().contains(q));
                    }
                    assert forall|q: PanelId| #[trigger]
                        m.info.contains_key(q) implies m2.info.contains_key(q) by {
                        assert(m.info.dom().insert(p).contains(q));
                    }
                    assert(arrived(m, m2, seq![facts], seq![p], h, next_panel as nat));
                }
                Ok((p, h))
            },
            Arrive::Dock(r) => {
                if matches!(r, Region::Centre) {
                    return Err(EditError::NoDock);
                }
                let p = PanelId { raw: next_panel };
                let h = match self.new_dock_root(r, p, facts) {
                    Ok(h) => h,
                    Err(e) => {
                        return Err(e);
                    },
                };
                let ghost m1 = self@;
                self.finish(h, None, None, false);
                proof {
                    let m2 = self@;
                    assert(m2.info.dom() =~= m1.info.dom());
                    assert(m2.tabs(h) =~= seq![p]);
                    assert(seq![p][0] == p);
                    assert(seq![facts][0] == facts);
                    m2.lemma_node(h);
                    assert forall|q: PanelId| #[trigger]
                        m2.info.contains_key(q) implies m.info.contains_key(q) || seq![p].contains(
                        q,
                    ) by {
                        assert(m1.info.dom().contains(q));
                    }
                    assert forall|q: PanelId| #[trigger]
                        m.info.contains_key(q) implies m2.info.contains_key(q) by {
                        assert(m1.info.dom().contains(q));
                    }
                    assert forall|l: Link| #[trigger] m2.links.contains(l) implies m.links.contains(
                        l,
                    ) by {
                        let l0 = choose|l0: Link|
                            m1.links.contains(l0) && #[trigger] repaired_link(
                                m2,
                                l0,
                                None,
                                None,
                                false,
                            ) == Some(l);
                    }
                    assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies (
                    q.spec_raw() as nat) < next_panel as nat + 1 by {
                        assert(m1.info.dom().contains(q));
                    }
                    assert(panels_stay(m, m2));
                    assert(arrived(m, m2, seq![facts], seq![p], h, next_panel as nat));
                    assert(m2.panels_below(next_panel as nat + 1));
                }
                Ok((p, h))
            },
        }
    }

    /// The arrival of moved panels (LT-25): the first by
    /// [`Self::arrive_first`], the rest as further tabs of its group, in
    /// order, with tab `active` active.
    #[expect(
        clippy::many_single_char_names,
        reason = "the names are those of the property's statement in docs/verification.md"
    )]
    pub(crate) fn arrive_op(
        &mut self,
        facts: &Vec<PanelFacts>,
        active: usize,
        dest: Dest,
        single: bool,
        next_panel: u64,
    ) -> (r: Result<(Vec<PanelId>, NodeId), EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
            facts@.len() >= 1,
            single ==> facts@.len() == 1,
            active < facts@.len(),
            forall|i: int| 0 <= i < facts@.len() ==> (#[trigger] facts@[i]).role !is Start,
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok((news, h)) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& next_panel as nat + facts@.len() <= u64::MAX
                    &&& final(self)@.panels_below(next_panel as nat + facts@.len())
                    &&& arrived(old(self)@, final(self)@, facts@, news@, h, next_panel as nat)
                    &&& forall|l: Link| #[trigger]
                        final(self)@.links.contains(l) ==> old(self)@.links.contains(l)
                    &&& (!single ==> !old(self)@.nodes.contains_key(h) && final(self)@.tabs(h)
                        == news@ && final(self)@.nodes[h].kind->active == active)
                },
                Err(e) => true,
            },
    {
        let ghost m = self@;
        let n = facts.len();
        let room = u64::MAX - next_panel;
        match u64::try_from(n) {
            Ok(n64) if n64 <= room => {},
            _ => {
                return Err(EditError::Exhausted);
            },
        }
        let (p0, h) = match self.arrive_first(get(facts, 0), dest, single, next_panel) {
            Ok(x) => x,
            Err(e) => {
                return Err(e);
            },
        };
        let mut news = one(p0);
        proof {
            assert(facts@.take(1) =~= seq![facts@[0]]);
        }
        let mut i: usize = if single {
            n
        } else {
            1
        };
        while i < n
            invariant
                self.aged(*old(self)),
                1 <= i <= n,
                m.panels_below(next_panel as nat),
                single ==> i == n,
                n == facts@.len(),
                next_panel as nat + n <= u64::MAX,
                self.repr_ok(),
                self@.wf(),
                self@.panels_below(next_panel as nat + i as nat),
                !single ==> news@.len() == i,
                single ==> news@.len() == 1,
                arrived(m, self@, facts@.take(news@.len() as int), news@, h, next_panel as nat),
                forall|l: Link| #[trigger] self@.links.contains(l) ==> m.links.contains(l),
                !single ==> !m.nodes.contains_key(h),
                !single ==> self@.tabs(h) == news@,
                forall|j: int| 0 <= j < facts@.len() ==> (#[trigger] facts@[j]).role !is Start,
            decreases n - i,
        {
            let ghost c = self@;
            let ghost prev = news@;
            let f = get(facts, i);
            proof {
                assert(c.info[prev[0]].facts == facts@.take(i as int)[0]);
                assert(c.tabs(h)[0] == prev[0]);
            }
            let Ok(add) = u64::try_from(i) else {
                return Err(EditError::Exhausted);
            };
            let p = match self.insert_op(f, h, i, next_panel + add) {
                Ok(p) => p,
                Err(e) => {
                    return Err(e);
                },
            };
            news.push(p);
            proof {
                let c2 = self@;
                let fs = facts@.take(i as int + 1);
                assert(fs =~= facts@.take(i as int).push(f));
                assert(c2.tabs(h) =~= news@);
                lemma_push_contains(prev, p);
                assert forall|j: int| 0 <= j < news@.len() implies {
                    let x = #[trigger] news@[j];
                    &&& x.spec_raw() == next_panel as nat + j
                    &&& !m.info.contains_key(x)
                    &&& c2.info.contains_key(x)
                    &&& c2.info[x].facts == fs[j]
                    &&& c2.info[x].group == h
                } by {
                    if j < i {
                        assert(news@[j] == prev[j]);
                        assert(c.info.contains_key(prev[j]));
                        assert(c2.info.dom().contains(prev[j]));
                        assert(fs[j] == facts@.take(i as int)[j]);
                    } else {
                        assert(!c.info.contains_key(p));
                        if m.info.contains_key(p) {
                            assert(c.info.contains_key(p) || m.info[p].facts.role is Start);
                            assert((p.spec_raw() as nat) < next_panel as nat);
                        }
                    }
                }
                assert forall|q: PanelId| #[trigger]
                    c2.info.contains_key(q) implies m.info.contains_key(q) || news@.contains(q) by {
                    assert(c2.info.dom().contains(q));
                    if q != p {
                        assert(c.info.contains_key(q));
                    }
                }
                assert forall|q: PanelId| #[trigger]
                    m.info.contains_key(q) implies c2.info.contains_key(q)
                    || m.info[q].facts.role is Start by {
                    if c.info.contains_key(q) {
                        assert(c2.info.dom().contains(q));
                    }
                }
                assert forall|l: Link| #[trigger] c2.links.contains(l) implies m.links.contains(
                    l,
                ) by {
                    let l0 = choose|l0: Link|
                        c.links.contains(l0) && #[trigger] repaired_link(c2, l0, None, None, false)
                            == Some(l);
                }
                assert(!m.info.contains_key(p));
                assert forall|q: PanelId| #[trigger]
                    m.info.contains_key(q) && c2.info.contains_key(q) implies c2.info[q].facts
                    == m.info[q].facts && c2.info[q].group == m.info[q].group by {
                    assert(c2.info.dom().contains(q));
                    assert(q != p);
                    assert(c.info.contains_key(q));
                }
            }
            i += 1;
        }
        proof {
            assert(facts@.take(n as int) =~= facts@);
        }
        if !single {
            let ghost c = self@;
            match self.activate_op(h, active) {
                Ok(()) => {},
                Err(e) => {
                    return Err(e);
                },
            }
            proof {
                let c2 = self@;
                assert forall|q: PanelId| #[trigger] c2.info.contains_key(q) implies (
                q.spec_raw() as nat) < next_panel as nat + n by {
                    assert(c.info.dom().contains(q));
                }
                assert forall|j: int| 0 <= j < news@.len() implies c2.info.contains_key(
                    #[trigger] news@[j],
                ) && c2.info[news@[j]].facts == facts@[j] && c2.info[news@[j]].group == h by {
                    assert(c.info.contains_key(news@[j]));
                    assert(c2.info.dom().contains(news@[j]));
                }
                assert forall|q: PanelId| #[trigger]
                    c2.info.contains_key(q) implies m.info.contains_key(q) || news@.contains(q) by {
                    assert(c.info.dom().contains(q));
                }
                assert forall|q: PanelId| #[trigger]
                    m.info.contains_key(q) implies c2.info.contains_key(q)
                    || m.info[q].facts.role is Start by {
                    if c.info.contains_key(q) {
                        assert(c2.info.dom().contains(q));
                    }
                }
                assert forall|q: PanelId| #[trigger]
                    m.info.contains_key(q) && c2.info.contains_key(q) implies c2.info[q].facts
                    == m.info[q].facts && c2.info[q].group == m.info[q].group by {
                    assert(c.info.dom().contains(q));
                    assert(c.info.contains_key(q));
                }
            }
        }
        Ok((news, h))
    }

    /// The facts of each of `ps`, in order.
    fn facts_of(&self, ps: &Vec<PanelId>) -> (r: Vec<PanelFacts>)
        requires
            self.repr_ok(),
            forall|i: int| 0 <= i < ps@.len() ==> self@.info.contains_key(#[trigger] ps@[i]),
        ensures
            r@.len() == ps@.len(),
            forall|i: int| 0 <= i < ps@.len() ==> #[trigger] r@[i] == self@.info[ps@[i]].facts,
    {
        let mut out: Vec<PanelFacts> = Vec::new();
        let mut i: usize = 0;
        while i < ps.len()
            invariant
                i <= ps@.len(),
                self.repr_ok(),
                out@.len() == i,
                forall|j: int| 0 <= j < ps@.len() ==> self@.info.contains_key(#[trigger] ps@[j]),
                forall|j: int| 0 <= j < i ==> #[trigger] out@[j] == self@.info[ps@[j]].facts,
            decreases ps@.len() - i,
        {
            out.push(self.panel_facts(get(ps, i)));
            i += 1;
        }
        out
    }

    /// The tab indices of the filter links between the panels `olds`: one
    /// pair for each link of this arrangement whose two ends are among
    /// them.
    fn filter_pairs(&self, olds: &Vec<PanelId>) -> (r: Vec<(usize, usize)>)
        requires
            olds@.no_duplicates(),
        ensures
            forall|k: int|
                0 <= k < r@.len() ==> {
                    let pair = #[trigger] r@[k];
                    &&& pair.0 < olds@.len()
                    &&& pair.1 < olds@.len()
                    &&& self@.links.contains(
                        Link::Filter { from: olds@[pair.0 as int], to: olds@[pair.1 as int] },
                    )
                },
            forall|i: int, j: int|
                0 <= i < olds@.len() && 0 <= j < olds@.len() && #[trigger] self@.links.contains(
                    Link::Filter { from: olds@[i], to: olds@[j] },
                ) ==> r@.contains((i as usize, j as usize)),
    {
        let ghost m = self@;
        let ls = self.links();
        let mut out: Vec<(usize, usize)> = Vec::new();
        let mut k: usize = 0;
        while k < ls.len()
            invariant
                k <= ls@.len(),
                m.links == seq_set(ls@),
                olds@.no_duplicates(),
                forall|x: int|
                    0 <= x < out@.len() ==> {
                        let pair = #[trigger] out@[x];
                        &&& pair.0 < olds@.len()
                        &&& pair.1 < olds@.len()
                        &&& m.links.contains(
                            Link::Filter { from: olds@[pair.0 as int], to: olds@[pair.1 as int] },
                        )
                    },
                forall|y: int, i: int, j: int|
                    0 <= y < k && 0 <= i < olds@.len() && 0 <= j < olds@.len() && #[trigger] ls@[y]
                        == (Link::Filter { from: #[trigger] olds@[i], to: #[trigger] olds@[j] })
                        ==> out@.contains((i as usize, j as usize)),
            decreases ls@.len() - k,
        {
            let ghost prev = out@;
            if let Link::Filter { from, to } = get(&ls, k) {
                let a = index_of_panel(olds, from);
                let b = index_of_panel(olds, to);
                if let (Some(i), Some(j)) = (a, b) {
                    proof {
                        assert(ls@.contains(ls@[k as int]));
                    }
                    out.push((i, j));
                    proof {
                        lemma_push_contains(prev, (i, j));
                    }
                }
            }
            proof {
                assert forall|x: (usize, usize)| prev.contains(x) implies out@.contains(x) by {
                    if out@.len() > prev.len() {
                        lemma_push_contains(prev, out@.last());
                        assert(out@ =~= prev.push(out@.last()));
                    }
                }
                assert forall|y: int, i: int, j: int|
                    0 <= y < k + 1 && 0 <= i < olds@.len() && 0 <= j < olds@.len()
                        && #[trigger] ls@[y] == (Link::Filter {
                        from: #[trigger] olds@[i],
                        to: #[trigger] olds@[j],
                    }) implies out@.contains((i as usize, j as usize)) by {
                    if y < k {
                        assert(prev.contains((i as usize, j as usize)));
                    } else {
                        assert(out@.last() == (i as usize, j as usize));
                        assert(out@[out@.len() - 1] == (i as usize, j as usize));
                    }
                }
            }
            k += 1;
        }
        proof {
            assert forall|i: int, j: int|
                0 <= i < olds@.len() && 0 <= j < olds@.len() && #[trigger] m.links.contains(
                    Link::Filter { from: olds@[i], to: olds@[j] },
                ) implies out@.contains((i as usize, j as usize)) by {
                let l = Link::Filter { from: olds@[i], to: olds@[j] };
                assert(ls@.contains(l));
                let y = choose|y: int| 0 <= y < ls@.len() && ls@[y] == l;
                assert(ls@[y] == (Link::Filter { from: olds@[i], to: olds@[j] }));
            }
        }
        out
    }

    /// The timelines that have a thread place.
    fn place_holders(&self) -> (r: Vec<PanelId>)
        requires
            self.repr_ok(),
            self@.wf(),
        ensures
            forall|t: PanelId| r@.contains(t) <==> holds_place(self@, t),
    {
        let ghost m = self@;
        let ls = self.links();
        let mut out: Vec<PanelId> = Vec::new();
        let mut k: usize = 0;
        proof {
            lemma_links_ok(m);
        }
        while k < ls.len()
            invariant
                k <= ls@.len(),
                self.repr_ok(),
                self@ == m,
                m.links == seq_set(ls@),
                forall|l: Link| #[trigger] m.links.contains(l) ==> m.link_ok(l),
                forall|t: PanelId| out@.contains(t) ==> holds_place(m, t),
                forall|y: int|
                    0 <= y < k && targets_timeline(m, #[trigger] ls@[y]) ==> out@.contains(
                        ls@[y]->Target_from,
                    ),
            decreases ls@.len() - k,
        {
            let ghost prev = out@;
            if let Link::Target { from, .. } = get(&ls, k) {
                proof {
                    assert(ls@.contains(ls@[k as int]));
                    assert(m.links.contains(ls@[k as int]));
                    assert(m.link_ok(ls@[k as int]));
                }
                if matches!(self.panel_facts(from).role, PanelRole::Timeline) {
                    out.push(from);
                    proof {
                        lemma_push_contains(prev, from);
                    }
                }
            }
            proof {
                assert forall|x: PanelId| prev.contains(x) implies out@.contains(x) by {
                    if out@.len() > prev.len() {
                        lemma_push_contains(prev, out@.last());
                        assert(out@ =~= prev.push(out@.last()));
                    }
                }
            }
            k += 1;
        }
        proof {
            assert forall|t: PanelId| holds_place(m, t) implies out@.contains(t) by {
                let x = link_target(m, t).unwrap();
                let l = Link::Target { from: t, to: x };
                assert(m.links.contains(l));
                assert(ls@.contains(l));
                let y = choose|y: int| 0 <= y < ls@.len() && ls@[y] == l;
                assert(targets_timeline(m, ls@[y]));
            }
        }
        out
    }

    /// Whether any of `holders` has no thread place here.
    fn place_lost(&self, holders: &Vec<PanelId>) -> (r: bool)
        requires
            self.repr_ok(),
            self@.wf(),
        ensures
            r == exists|i: int|
                0 <= i < holders@.len() && !holds_place(self@, #[trigger] holders@[i]),
    {
        let mut k: usize = 0;
        while k < holders.len()
            invariant
                k <= holders@.len(),
                self.repr_ok(),
                self@.wf(),
                forall|i: int| 0 <= i < k ==> holds_place(self@, #[trigger] holders@[i]),
            decreases holders@.len() - k,
        {
            let t = get(holders, k);
            let keeps = self.has_panel(t) && matches!(self.panel_facts(t).role, PanelRole::Timeline)
                && self.link_target_op(t).is_some();
            if !keeps {
                return true;
            }
            k += 1;
        }
        false
    }

    /// Adds the links a transfer carries (LT-25): one filter link between
    /// the arrived panels for each pair of tab indices.
    fn carry_op(
        &mut self,
        news: &Vec<PanelId>,
        pairs: &Vec<(usize, usize)>,
        Ghost(want): Ghost<ISet<Link>>,
    )
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            forall|k: int|
                0 <= k < pairs@.len() ==> (#[trigger] pairs@[k]).0 < news@.len() && pairs@[k].1
                    < news@.len(),
            forall|l: Link|
                want.contains(l) <==> old(self)@.links.contains(l) || exists|k: int|
                    0 <= k < pairs@.len() && l == (Link::Filter {
                        from: news@[(#[trigger] pairs@[k]).0 as int],
                        to: news@[pairs@[k].1 as int],
                    }),
            links_fit(old(self)@, want),
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.wf(),
            final(self)@ == (LayoutModel { links: want, ..old(self)@ }),
    {
        let ghost m = self@;
        let ls = self.links();
        let mut out = ls;
        let mut k: usize = 0;
        while k < pairs.len()
            invariant
                k <= pairs@.len(),
                forall|x: int|
                    0 <= x < pairs@.len() ==> (#[trigger] pairs@[x]).0 < news@.len() && pairs@[x].1
                        < news@.len(),
                forall|l: Link|
                    out@.contains(l) <==> m.links.contains(l) || exists|x: int|
                        0 <= x < k && l == (Link::Filter {
                            from: news@[(#[trigger] pairs@[x]).0 as int],
                            to: news@[pairs@[x].1 as int],
                        }),
            decreases pairs@.len() - k,
        {
            let pair = get(pairs, k);
            let l = Link::Filter { from: get(news, pair.0), to: get(news, pair.1) };
            let ghost prev = out@;
            out.push(l);
            proof {
                lemma_push_contains(prev, l);
                assert forall|y: Link|
                    out@.contains(y) <==> m.links.contains(y) || exists|x: int|
                        0 <= x < k + 1 && y == (Link::Filter {
                            from: news@[(#[trigger] pairs@[x]).0 as int],
                            to: news@[pairs@[x].1 as int],
                        }) by {
                    if out@.contains(y) && !m.links.contains(y) {
                        if prev.contains(y) {
                            let x = choose|x: int|
                                0 <= x < k && y == (Link::Filter {
                                    from: news@[(#[trigger] pairs@[x]).0 as int],
                                    to: news@[pairs@[x].1 as int],
                                });
                            assert(0 <= x < k + 1);
                        } else {
                            assert(y == (Link::Filter {
                                from: news@[pairs@[k as int].0 as int],
                                to: news@[pairs@[k as int].1 as int],
                            }));
                        }
                    }
                    if exists|x: int|
                        0 <= x < k + 1 && y == (Link::Filter {
                            from: news@[(#[trigger] pairs@[x]).0 as int],
                            to: news@[pairs@[x].1 as int],
                        }) {
                        let x = choose|x: int|
                            0 <= x < k + 1 && y == (Link::Filter {
                                from: news@[(#[trigger] pairs@[x]).0 as int],
                                to: news@[pairs@[x].1 as int],
                            });
                        if x < k {
                            assert(prev.contains(y));
                        }
                    }
                }
            }
            k += 1;
        }
        proof {
            assert(seq_set(out@) =~= want);
            lemma_frame(m, LayoutModel { links: want, ..m });
            let m2 = LayoutModel { links: want, ..m };
            assert(m2.links_wf()) by {
                reveal(LayoutModel::links_wf);
            }
        }
        self.set_links(out);
    }
}

/// `l` is the thread place of a timeline.
pub open spec fn targets_timeline(m: LayoutModel, l: Link) -> bool {
    l is Target && m.info.contains_key(l->Target_from)
        && m.info[l->Target_from].facts.role is Timeline
}

/// The new IDs of the moved panels, in tab order.
pub open spec fn new_ids(panels: Seq<(PanelId, PanelId)>) -> Seq<PanelId> {
    Seq::new(panels.len(), |i: int| panels[i].1)
}

/// The facts of each of `ps`, in order.
pub open spec fn facts_seq(m: LayoutModel, ps: Seq<PanelId>) -> Seq<PanelFacts> {
    Seq::new(ps.len(), |i: int| m.info[ps[i]].facts)
}

/// A walk that starts at a panel that did not arrive uses the links the
/// destination had, and never reaches an arrived panel.
proof fn lemma_walk_old(
    dl: ISet<Link>,
    src: ISet<Link>,
    olds: Seq<PanelId>,
    news: Seq<PanelId>,
    path: Seq<PanelId>,
    n: int,
)
    requires
        filter_walk(dl.union(carried(src, olds, news)), path),
        path.len() >= 1,
        !news.contains(path[0]),
        olds.len() == news.len(),
        forall|l: Link, i: int|
            #![trigger dl.contains(l), news[i]]
            dl.contains(l) && 0 <= i < news.len() ==> !names(l, news[i]),
        0 <= n < path.len(),
    ensures
        !news.contains(path[n]),
        forall|k: int| 0 <= k < n ==> #[trigger] hop(dl, path, k),
    decreases n,
{
    if n > 0 {
        lemma_walk_old(dl, src, olds, news, path, n - 1);
        let all = dl.union(carried(src, olds, news));
        let l = Link::Filter { from: path[n - 1], to: path[n - 1 + 1] };
        assert(hop(all, path, n - 1));
        if !dl.contains(l) {
            let (i, j) = choose|i: int, j: int| #[trigger] carries(src, olds, news, i, j, l);
            assert(news[i] == path[n - 1]);
        }
        assert(hop(dl, path, n - 1));
        if news.contains(path[n]) {
            let i = choose|i: int| 0 <= i < news.len() && news[i] == path[n];
            assert(!names(l, news[i]));
        }
    }
}

/// A walk that starts at an arrived panel uses carried links only, and
/// stays among the arrived panels.
proof fn lemma_walk_new(
    dl: ISet<Link>,
    src: ISet<Link>,
    olds: Seq<PanelId>,
    news: Seq<PanelId>,
    path: Seq<PanelId>,
    n: int,
)
    requires
        filter_walk(dl.union(carried(src, olds, news)), path),
        path.len() >= 1,
        news.contains(path[0]),
        olds.len() == news.len(),
        forall|l: Link, i: int|
            #![trigger dl.contains(l), news[i]]
            dl.contains(l) && 0 <= i < news.len() ==> !names(l, news[i]),
        0 <= n < path.len(),
    ensures
        news.contains(path[n]),
        forall|k: int| 0 <= k < n ==> #[trigger] hop(carried(src, olds, news), path, k),
    decreases n,
{
    if n > 0 {
        lemma_walk_new(dl, src, olds, news, path, n - 1);
        let all = dl.union(carried(src, olds, news));
        let l = Link::Filter { from: path[n - 1], to: path[n - 1 + 1] };
        assert(hop(all, path, n - 1));
        if dl.contains(l) {
            let i = choose|i: int| 0 <= i < news.len() && news[i] == path[n - 1];
            assert(!names(l, news[i]));
        }
        assert(carried(src, olds, news).contains(l));
        let (i, j) = choose|i: int, j: int| #[trigger] carries(src, olds, news, i, j, l);
        assert(news[j] == path[n]);
    }
}

/// LT-25: the links a transfer carries fit the destination (WF-11): each
/// joins two arrived panels, its driver is a navigation panel as it was in
/// the source, and with them the filter links still form no cycle.
proof fn lemma_carried_fit(d: LayoutModel, src: ISet<Link>, olds: Seq<PanelId>, news: Seq<PanelId>)
    requires
        d.wf(),
        filter_acyclic(src),
        olds.len() == news.len(),
        news.no_duplicates(),
        olds.no_duplicates(),
        forall|i: int| 0 <= i < news.len() ==> d.info.contains_key(#[trigger] news[i]),
        forall|l: Link, i: int|
            #![trigger d.links.contains(l), news[i]]
            d.links.contains(l) && 0 <= i < news.len() ==> !names(l, news[i]),
        forall|i: int, j: int|
            0 <= i < olds.len() && 0 <= j < olds.len() && #[trigger] src.contains(
                Link::Filter { from: olds[i], to: olds[j] },
            ) ==> i != j && d.info[news[i]].facts.role is Navigation,
    ensures
        links_fit(d, d.links.union(carried(src, olds, news))),
{
    hide(filter_path);
    let c = carried(src, olds, news);
    let all = d.links.union(c);
    lemma_links_ok(d);
    assert forall|l: Link| #[trigger] all.contains(l) implies d.link_ok(l) by {
        if !d.links.contains(l) {
            let (i, j) = choose|i: int, j: int| #[trigger] carries(src, olds, news, i, j, l);
            assert(news[i] != news[j]);
        }
    }
    assert(target_unique(all)) by {
        reveal(target_unique);
        assert forall|f: PanelId, t1: NodeId, t2: NodeId|
            #![trigger all.contains(Link::Target { from: f, to: t1 }), all.contains(Link::Target { from: f, to: t2 })]
            all.contains(Link::Target { from: f, to: t1 }) && all.contains(
                Link::Target { from: f, to: t2 },
            ) implies t1 == t2 by {
            let a = Link::Target { from: f, to: t1 };
            let b = Link::Target { from: f, to: t2 };
            if c.contains(a) {
                let (i, j) = choose|i: int, j: int| #[trigger] carries(src, olds, news, i, j, a);
            }
            if c.contains(b) {
                let (i, j) = choose|i: int, j: int| #[trigger] carries(src, olds, news, i, j, b);
            }
            assert(d.links.contains(a) && d.links.contains(b));
        }
    }
    assert(filter_acyclic(all)) by {
        reveal(filter_acyclic);
        assert forall|path: Seq<PanelId>| #[trigger] filter_path(all, path) implies path.first()
            != path.last() by {
            lemma_path_walk(all, path);
            let last = path.len() - 1;
            if news.contains(path[0]) {
                lemma_walk_new(d.links, src, olds, news, path, last);
                // The same walk in the source, under the old IDs.
                let back = Seq::new(path.len(), |k: int| olds[news.index_of(path[k])]);
                assert forall|k: int| 0 <= k < path.len() implies news.contains(
                    #[trigger] path[k],
                ) by {
                    lemma_walk_new(d.links, src, olds, news, path, k);
                }
                assert forall|k: int| 0 <= k < back.len() - 1 implies #[trigger] hop(
                    src,
                    back,
                    k,
                ) by {
                    assert(hop(c, path, k));
                    let l = Link::Filter { from: path[k], to: path[k + 1] };
                    let (i, j) = choose|i: int, j: int| #[trigger]
                        carries(src, olds, news, i, j, l);
                    assert(news.contains(path[k]) && news.contains(path[k + 1]));
                    let a = news.index_of(path[k]);
                    let b = news.index_of(path[k + 1]);
                    assert(news[a] == news[i] && news[b] == news[j]);
                    assert(a == i && b == j);
                }
                lemma_path_walk(src, back);
                assert(filter_path(src, back));
                if path.first() == path.last() {
                    assert(back.first() == back.last());
                }
            } else {
                lemma_walk_old(d.links, src, olds, news, path, last);
                assert(filter_walk(d.links, path));
                lemma_path_walk(d.links, path);
                assert(filter_path(d.links, path));
            }
        }
    }
}

impl Layout {
    /// Moves a panel, or a whole tab group, into another window's
    /// workspace at `dest` (LT-25). The item leaves this workspace by
    /// `close`'s rules, with a fresh start panel when it was the centre's
    /// last panel, and is not recorded in the closed list. Each moved panel
    /// gets a fresh `PanelId` from the destination's counter, with its
    /// facts; a group arrives as one new group, in order, with the same
    /// active tab. The filter links between panels that moved together are
    /// carried under the new IDs; every other link a moved panel was an end
    /// of is gone. The undo and redo stacks of both workspaces are emptied.
    /// Returns the old and new IDs, the destination group, and whether a
    /// thread place was cleared in this workspace.
    ///
    /// A single panel may go into a tab group at a tab index, beside a tab
    /// group, or into a region; a group may go beside a tab group or into a
    /// region.
    ///
    /// # Errors
    ///
    /// `Stale` or `NotTabGroup` when the item or the destination group is
    /// not live (LT-10), `StartPanel` when the item is or holds a start
    /// panel, `Incompatible` when a group is sent into a tab group,
    /// `OutOfRange` when the tab index is past the end, `Exhausted` when a
    /// panel counter is spent, and `TooSmall`, `DepthLimit` or `Full` when
    /// the destination cannot take a new group. Both workspaces are
    /// unchanged (LT-2).
    pub fn transfer(&mut self, item: TransferItem, to: &mut Layout, dest: Dest) -> (r: Result<
        Transferred,
        EditError,
    >)
        ensures
            match r {
                Ok(t) => {
                    let s = old(self)@;
                    let d = old(to)@;
                    let s2 = final(self)@;
                    let d2 = final(to)@;
                    let olds = item_panels(s.now, item);
                    let news = new_ids(t.panels@);
                    let facts = facts_seq(s.now, olds);
                    &&& item_ok(s.now, item)
                    &&& t.panels@.len() == olds.len()
                    &&& forall|i: int|
                        0 <= i < olds.len() ==> (#[trigger] t.panels@[i]).0 == olds[i]
                    &&& closed_set_post(
                        s.now,
                        s2.now,
                        olds,
                        item_region(s.now, item),
                        s.next_panel,
                        s2.next_panel,
                        s.start,
                    )
                    &&& arrived(d.now, d2.now, facts, news, t.group, d.next_panel)
                    &&& (item matches TransferItem::Group(g) ==> !d.now.nodes.contains_key(t.group)
                        && d2.now.tabs(t.group) == news && d2.now.nodes[t.group].kind->active
                        == s.now.nodes[g].kind->active)
                    &&& forall|l: Link| #[trigger]
                        d2.now.links.contains(l) ==> d.now.links.contains(l) || carried(
                            s.now.links,
                            olds,
                            news,
                        ).contains(l)
                    &&& forall|l: Link| #[trigger]
                        carried(s.now.links, olds, news).contains(l) ==> d2.now.links.contains(l)
                    &&& t.lost_thread_place == lost_place(s.now, s2.now)
                    &&& s2 == transferred(s, s2.now, s2.next_panel)
                    &&& d2 == transferred(d, d2.now, d.next_panel + olds.len())
                },
                Err(e) => final(self)@ == old(self)@ && final(to)@ == old(to)@,
            },
    {
        proof {
            use_type_invariant(&*self);
            use_type_invariant(&*to);
        }
        let ghost s0 = self@;
        let ghost d0 = to@;
        let ghost sm = s0.now;
        let mut src = self.arena.dup();
        let mut dst = to.arena.dup();
        // The item, and what the destination needs to know of it.
        let (victims, active) = match item {
            TransferItem::Panel(p) => {
                if !src.has_panel(p) {
                    return Err(EditError::Stale);
                }
                if is_start(src.panel_facts(p).role) {
                    return Err(EditError::StartPanel);
                }
                (one(p), 0)
            },
            TransferItem::Group(g) => {
                match src.check_group(g) {
                    Ok(()) => {},
                    Err(e) => {
                        return Err(e);
                    },
                }
                proof {
                    sm.lemma_node(g);
                    sm.lemma_tab(g, 0);
                }
                let tabs = src.tabs(g);
                if is_start(src.panel_facts(get(&tabs, 0)).role) {
                    return Err(EditError::StartPanel);
                }
                let active = src.active(g);
                (tabs, active)
            },
        };
        let ghost olds = victims@;
        let ghost r = item_region(sm, item);
        proof {
            assert(olds == item_panels(sm, item));
            assert(olds.no_duplicates() && forall|i: int|
                0 <= i < olds.len() ==> sm.info.contains_key(#[trigger] olds[i]) && sm.panel_region(
                    olds[i],
                ) == r && sm.info[olds[i]].facts.role !is Start) by {
                match item {
                    TransferItem::Panel(p) => {
                        assert(seq![p].len() == 1);
                    },
                    TransferItem::Group(g) => {
                        sm.lemma_node(g);
                        assert forall|i: int| 0 <= i < olds.len() implies sm.info.contains_key(
                            #[trigger] olds[i],
                        ) && sm.panel_region(olds[i]) == r
                            && sm.info[olds[i]].facts.role !is Start by {
                            sm.lemma_tab(g, i);
                            sm.lemma_tab(g, 0);
                        }
                    },
                }
            }
        }
        let facts = src.facts_of(&victims);
        let pairs = src.filter_pairs(&victims);
        let holders = src.place_holders();
        let single = matches!(item, TransferItem::Panel(_));
        // The destination first: it is the step that can be refused.
        let dnp = to.next_panel;
        let (news, h) = match dst.arrive_op(&facts, active, dest, single, dnp) {
            Ok(x) => x,
            Err(e) => {
                return Err(e);
            },
        };
        let ghost d1 = dst@;
        let ghost want = d1.links.union(carried(sm.links, olds, news@));
        proof {
            assert(facts@ =~= facts_seq(sm, olds));
            lemma_links_ok(sm);
            lemma_links_ok(d0.now);
            assert forall|x: int, y: int|
                0 <= x < news@.len() && 0 <= y < news@.len() && x != y implies news@[x]
                != news@[y] by {
                assert(news@[x].spec_raw() != news@[y].spec_raw());
            }
            assert forall|l: Link, i: int|
                #![trigger d1.links.contains(l), news@[i]]
                d1.links.contains(l) && 0 <= i < news@.len() implies !names(l, news@[i]) by {
                assert(d0.now.links.contains(l));
                assert(d0.now.link_ok(l));
            }
            assert forall|i: int, j: int|
                0 <= i < olds.len() && 0 <= j < olds.len() && #[trigger] sm.links.contains(
                    Link::Filter { from: olds[i], to: olds[j] },
                ) implies i != j && d1.info[news@[i]].facts.role is Navigation by {
                assert(sm.link_ok(Link::Filter { from: olds[i], to: olds[j] }));
            }
            assert(filter_acyclic(sm.links));
            lemma_carried_fit(d1, sm.links, olds, news@);
            assert forall|l: Link|
                want.contains(l) <==> d1.links.contains(l) || exists|k: int|
                    0 <= k < pairs@.len() && l == (Link::Filter {
                        from: news@[(#[trigger] pairs@[k]).0 as int],
                        to: news@[pairs@[k].1 as int],
                    }) by {
                let c = carried(sm.links, olds, news@);
                if c.contains(l) {
                    let (i, j) = choose|i: int, j: int| #[trigger]
                        carries(sm.links, olds, news@, i, j, l);
                    assert(pairs@.contains((i as usize, j as usize)));
                    let k = choose|k: int|
                        0 <= k < pairs@.len() && pairs@[k] == (i as usize, j as usize);
                    assert(l == (Link::Filter {
                        from: news@[pairs@[k].0 as int],
                        to: news@[pairs@[k].1 as int],
                    }));
                }
                if exists|k: int|
                    0 <= k < pairs@.len() && l == (Link::Filter {
                        from: news@[(#[trigger] pairs@[k]).0 as int],
                        to: news@[pairs@[k].1 as int],
                    }) {
                    let k = choose|k: int|
                        0 <= k < pairs@.len() && l == (Link::Filter {
                            from: news@[(#[trigger] pairs@[k]).0 as int],
                            to: news@[pairs@[k].1 as int],
                        });
                    assert(carries(
                        sm.links,
                        olds,
                        news@,
                        pairs@[k].0 as int,
                        pairs@[k].1 as int,
                        l,
                    ));
                }
            }
        }
        dst.carry_op(&news, &pairs, Ghost(want));
        // The source: the item leaves by `close`'s rules.
        let snp = self.next_panel;
        let out = match src.close_all(&victims, Ghost(r), snp, self.start) {
            Ok(out) => out,
            Err(e) => {
                return Err(e);
            },
        };
        let lost = src.place_lost(&holders);
        let Ok(moved) = u64::try_from(victims.len()) else {
            return Err(EditError::Exhausted);
        };
        // Both workspaces lose their undo history, and take the result.
        let mut undo: Vec<Arena> = Vec::new();
        core::mem::swap(&mut self.undo, &mut undo);
        let mut redo: Vec<Arena> = Vec::new();
        core::mem::swap(&mut self.redo, &mut redo);
        let ghost s1 = self@;
        let closed: Vec<ClosedPanel> = Vec::new();
        self.commit(src, out.next_panel, false, false, None, &closed);
        let mut undo2: Vec<Arena> = Vec::new();
        core::mem::swap(&mut to.undo, &mut undo2);
        let mut redo2: Vec<Arena> = Vec::new();
        core::mem::swap(&mut to.redo, &mut redo2);
        let ghost d1w = to@;
        to.commit(dst, dnp + moved, false, false, None, &closed);
        // The old and new IDs, in tab order.
        let mut panels: Vec<(PanelId, PanelId)> = Vec::new();
        let mut i: usize = 0;
        while i < victims.len()
            invariant
                i <= victims@.len(),
                victims@.len() == news@.len(),
                panels@.len() == i,
                forall|j: int| 0 <= j < i ==> #[trigger] panels@[j] == (victims@[j], news@[j]),
            decreases victims@.len() - i,
        {
            panels.push((get(&victims, i), get(&news, i)));
            i += 1;
        }
        proof {
            assert(s1.undo =~= Seq::<LayoutModel>::empty());
            assert(s1.redo =~= Seq::<LayoutModel>::empty());
            assert(d1w.undo =~= Seq::<LayoutModel>::empty());
            assert(d1w.redo =~= Seq::<LayoutModel>::empty());
            assert(retired_after(s1, self@.now) =~= retired_after(s0, self@.now));
            assert(retired_after(d1w, to@.now) =~= retired_after(d0, to@.now));
            assert(new_ids(panels@) =~= news@);
            assert(lost == lost_place(sm, self@.now)) by {
                if lost {
                    let i = choose|i: int|
                        0 <= i < holders@.len() && !holds_place(self@.now, #[trigger] holders@[i]);
                    assert(holders@.contains(holders@[i]));
                    assert(holds_place(sm, holders@[i]));
                }
                if lost_place(sm, self@.now) {
                    let t = choose|t: PanelId| #[trigger]
                        holds_place(sm, t) && !holds_place(self@.now, t);
                    assert(holders@.contains(t));
                    let i = choose|i: int| 0 <= i < holders@.len() && holders@[i] == t;
                    assert(!holds_place(self@.now, holders@[i]));
                }
            }
        }
        Ok(Transferred { panels, group: h, lost_thread_place: lost })
    }
}

} // verus!
