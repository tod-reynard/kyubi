// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The spec model of the workspace and its well-formedness, WF-1 to WF-17 of
//! docs/verification.md, component 1.
//!
//! The model follows the document's sketch with these differences, each
//! chosen so that well-formedness is a set of local conditions with no
//! recursion over the tree:
//!
//! - a node records its `region` and its `depth` (steps to its region's
//!   root), and a panel record the `group` that holds it; the conditions tie
//!   them to the parent, child and tab lists, so `region_of`, `depth` and
//!   `group_of` are field reads;
//! - maps and sets are `IMap` and `ISet`, because the pinned `vstd`'s `Map`
//!   and `Set` hold finite values only and cannot be built from a predicate;
//! - weights are `u32` values, as stored, and `mru` begins with the focused
//!   group.
#[cfg(verus_only)]
use super::util::wsum;
#[cfg(verus_only)]
use super::*;
use super::{Axis, ClosedPanel, Link, NodeId, OpenedAs, PanelFacts, PanelId, Region, Visibility};
#[cfg(verus_only)]
use super::{
    CLOSED_MAX, DOCK_MAX_EM, DOCK_MAX_LINES, DOCK_MIN_EM, DOCK_MIN_LINES, JUMPS_MAX, MAX_CHILDREN,
    MAX_DEPTH, MIN_WEIGHT, UNDO_MAX, WEIGHT_TOTAL,
};
use vstd::prelude::*;

verus! {

/// What a node is: a split or a tab group.
pub ghost enum KindModel {
    /// A split with an axis, two or more children and one weight per child.
    Split {
        /// The axis the children are laid out along.
        axis: Axis,
        /// The children, in order along the axis.
        children: Seq<NodeId>,
        /// One weight per child (WF-5).
        weights: Seq<u32>,
    },
    /// A tab group with its panels in tab order and one of them active.
    TabGroup {
        /// The panels, in tab order.
        panels: Seq<PanelId>,
        /// The index of the active tab.
        active: nat,
        /// Whether the group is drawn as its tab strip alone (LT-22).
        collapsed: bool,
    },
}

/// A node of a region's layout tree.
pub ghost struct NodeModel {
    /// The split that lists this node as a child; none for a region's root.
    pub parent: Option<NodeId>,
    /// The region whose root this node reaches (WF-4).
    pub region: Region,
    /// The number of steps from this node to its region's root (WF-4, WF-5).
    pub depth: nat,
    /// Whether it is a split or a tab group, and that kind's data.
    pub kind: KindModel,
}

/// What the workspace records about a panel.
pub ghost struct PanelInfoModel {
    /// The facts the shell gave when the panel was made. Edits never change
    /// them (LT-11).
    pub facts: PanelFacts,
    /// The panel that opened this one as its preview or its thread panel.
    pub opened_by: Option<(PanelId, OpenedAs)>,
    /// The tab group that holds the panel (LT-13).
    pub group: NodeId,
}

/// A rectangle of a region's integer geometry: `[x0, x1)` by `[y0, y1)`.
pub ghost struct Rect {
    /// The left edge, inclusive.
    pub x0: int,
    /// The top edge, inclusive.
    pub y0: int,
    /// The right edge, exclusive.
    pub x1: int,
    /// The bottom edge, exclusive.
    pub y1: int,
}

/// One arrangement of the workspace: everything layout undo restores.
pub ghost struct LayoutModel {
    /// Every live node of every region.
    pub nodes: IMap<NodeId, NodeModel>,
    /// The root of each region that has a tree: the centre always, a dock
    /// only when it holds panels.
    pub roots: IMap<Region, NodeId>,
    /// Each dock's size, in em or lines.
    pub dock_size: IMap<Region, nat>,
    /// Each dock's visibility.
    pub dock_visibility: IMap<Region, Visibility>,
    /// The record of every panel.
    pub info: IMap<PanelId, PanelInfoModel>,
    /// The target and filter links.
    pub links: ISet<Link>,
    /// The focused tab group.
    pub focus: NodeId,
    /// The zoomed tab group, if any.
    pub zoomed: Option<NodeId>,
    /// The focus history, most recent first; it begins with `focus`.
    pub mru: Seq<NodeId>,
}

/// The whole workspace: the current arrangement and the histories.
pub ghost struct WorkspaceModel {
    /// The current arrangement.
    pub now: LayoutModel,
    /// Recently closed panels, most recent first.
    pub closed: Seq<ClosedPanel>,
    /// The jump list, oldest first: the facts of each room, thread or space
    /// panel that received focus (LT-35).
    pub jumps: Seq<PanelFacts>,
    /// The position in the jump list: the entry before it, if any, is the
    /// one focus last arrived at or `jump` last went to.
    pub jump_at: nat,
    /// Earlier arrangements, most recent last.
    pub undo: Seq<LayoutModel>,
    /// Undone arrangements, most recent last.
    pub redo: Seq<LayoutModel>,
    /// The next panel ID to allocate.
    pub next_panel: nat,
    /// The split whose resize made the top undo entry, while the next resize
    /// of that split shares the entry (LT-36).
    pub resize_run: Option<NodeId>,
    /// The context key of the start panel, which takes the place of the
    /// centre's last panel when it goes (D29).
    pub start: super::ContextKey,
    /// LT-48: the profile of the window the workspace belongs to. It is
    /// set when the workspace is made, and no edit changes it.
    pub profile: super::ProfileRef,
    /// LT-10: every node ID that an edit of this workspace removed. None
    /// of them names a node again.
    pub retired: ISet<NodeId>,
}

/// The least stored size of dock `d` (WF-13).
pub open spec fn dock_min(d: Region) -> nat {
    if d is Bottom {
        DOCK_MIN_LINES as nat
    } else {
        DOCK_MIN_EM as nat
    }
}

/// The greatest stored size of dock `d` (WF-13).
pub open spec fn dock_max(d: Region) -> nat {
    if d is Bottom {
        DOCK_MAX_LINES as nat
    } else {
        DOCK_MAX_EM as nat
    }
}

/// WF-11: each panel has at most one target link.
#[verifier::opaque]
pub open spec fn target_unique(links: ISet<Link>) -> bool {
    forall|f: PanelId, t1: NodeId, t2: NodeId|
        #![trigger links.contains(Link::Target { from: f, to: t1 }), links.contains(Link::Target { from: f, to: t2 })]
        links.contains(Link::Target { from: f, to: t1 }) && links.contains(
            Link::Target { from: f, to: t2 },
        ) ==> t1 == t2
}

/// A walk along filter links: each panel filters the next.
pub open spec fn filter_path(links: ISet<Link>, path: Seq<PanelId>) -> bool {
    &&& path.len() >= 2
    &&& forall|i: int|
        #![trigger path[i]]
        0 <= i < path.len() - 1 ==> links.contains(Link::Filter { from: path[i], to: path[i + 1] })
}

/// WF-11, LT-17: the filter links, read as edges, form no cycle: no walk
/// along them returns to where it began.
#[verifier::opaque]
pub open spec fn filter_acyclic(links: ISet<Link>) -> bool {
    forall|path: Seq<PanelId>| #[trigger] filter_path(links, path) ==> path.first() != path.last()
}

impl LayoutModel {
    /// `n` is a live tab group.
    pub open spec fn is_group(self, n: NodeId) -> bool {
        self.nodes.contains_key(n) && self.nodes[n].kind is TabGroup
    }

    /// `n` is a live split.
    pub open spec fn is_split(self, n: NodeId) -> bool {
        self.nodes.contains_key(n) && self.nodes[n].kind is Split
    }

    /// The children of split `n`.
    pub open spec fn children(self, n: NodeId) -> Seq<NodeId> {
        self.nodes[n].kind->children
    }

    /// The weights of split `n`.
    pub open spec fn weights(self, n: NodeId) -> Seq<u32> {
        self.nodes[n].kind->weights
    }

    /// The panels of tab group `n`, in tab order.
    pub open spec fn tabs(self, n: NodeId) -> Seq<PanelId> {
        self.nodes[n].kind->panels
    }

    /// `n` is a tab group that is collapsed to a strip.
    pub open spec fn is_collapsed(self, n: NodeId) -> bool {
        self.is_group(n) && self.nodes[n].kind->collapsed
    }

    /// Every panel of the workspace.
    pub open spec fn panels(self) -> ISet<PanelId> {
        self.info.dom()
    }

    /// The tab group holding `p` (LT-13).
    pub open spec fn group_of(self, p: PanelId) -> NodeId {
        self.info[p].group
    }

    /// The region whose root `n` reaches (LT-13).
    pub open spec fn region_of(self, n: NodeId) -> Region {
        self.nodes[n].region
    }

    /// The number of steps from `n` to its region's root.
    pub open spec fn depth(self, n: NodeId) -> nat {
        self.nodes[n].depth
    }

    /// The region that holds panel `p`.
    pub open spec fn panel_region(self, p: PanelId) -> Region {
        self.nodes[self.info[p].group].region
    }

    /// The focused panel: the active panel of the focused group.
    pub open spec fn focused_panel(self) -> PanelId {
        self.tabs(self.focus)[self.nodes[self.focus].kind->active as int]
    }

    /// The local conditions on one node. WF-1 (a parentless node is its
    /// region's root), WF-2 and WF-3 (parent and child lists agree), WF-4
    /// (the depth grows by one per step, so the parent relation has no cycle
    /// and every chain of parents ends at the region's root), WF-5 (child
    /// count, weights, depth bound), WF-6 (a tab group has panels and an
    /// active one), WF-7 (each of its panels is recorded as held by it) and
    /// WF-14 (a split keeps a child that is not a collapsed group, and a
    /// root group is not collapsed).
    pub open spec fn node_wf(self, n: NodeId) -> bool {
        let nd = self.nodes[n];
        &&& nd.depth <= MAX_DEPTH
        &&& match nd.parent {
            None => self.roots.contains_key(nd.region) && self.roots[nd.region] == n && nd.depth
                == 0,
            Some(p) => {
                &&& self.is_split(p)
                &&& self.children(p).contains(n)
                &&& self.nodes[p].region == nd.region
                &&& nd.depth == self.nodes[p].depth + 1
            },
        }
        &&& match nd.kind {
            KindModel::Split { axis, children, weights } => {
                &&& 2 <= children.len() <= MAX_CHILDREN
                &&& weights.len() == children.len()
                &&& children.no_duplicates()
                &&& forall|i: int|
                    0 <= i < children.len() ==> self.nodes.contains_key(#[trigger] children[i])
                        && self.nodes[children[i]].parent == Some(n)
                &&& forall|i: int| 0 <= i < weights.len() ==> #[trigger] weights[i] >= MIN_WEIGHT
                &&& wsum(weights) == WEIGHT_TOTAL
                &&& exists|i: int|
                    0 <= i < children.len() && !self.is_collapsed(#[trigger] children[i])
            },
            KindModel::TabGroup { panels, active, collapsed } => {
                &&& 1 <= panels.len()
                &&& active < panels.len()
                &&& panels.no_duplicates()
                &&& forall|i: int|
                    0 <= i < panels.len() ==> self.info.contains_key(#[trigger] panels[i])
                        && self.info[panels[i]].group == n
                &&& (nd.parent is None ==> !collapsed)
            },
        }
    }

    /// WF-1 to WF-7 and WF-14 for the trees: the centre has a root, every
    /// root is a live parentless node of its region, and every node meets
    /// [`Self::node_wf`].
    #[verifier::opaque]
    pub open spec fn tree_wf(self) -> bool {
        &&& self.roots.contains_key(Region::Centre)
        &&& forall|r: Region| #[trigger]
            self.roots.contains_key(r) ==> self.nodes.contains_key(self.roots[r])
                && self.nodes[self.roots[r]].parent is None && self.nodes[self.roots[r]].region == r
        &&& forall|n: NodeId| #[trigger] self.nodes.contains_key(n) ==> self.node_wf(n)
    }

    /// WF-7 and WF-10 for one panel record: its group is a live tab group
    /// that lists it, and a start panel is the single panel of a centre
    /// group and names no account (LT-32).
    pub open spec fn panel_core(self, p: PanelId) -> bool {
        let i = self.info[p];
        &&& self.is_group(i.group)
        &&& self.tabs(i.group).contains(p)
        &&& (i.facts.role is Start ==> self.nodes[i.group].region is Centre && self.tabs(
            i.group,
        ).len() == 1 && i.facts.accounts is NoAccount)
    }

    /// WF-7 and WF-10 for every panel record.
    #[verifier::opaque]
    pub open spec fn panels_core(self) -> bool {
        forall|p: PanelId| #[trigger] self.info.contains_key(p) ==> self.panel_core(p)
    }

    /// WF-12, first half: a `Preview` mark names a live navigation panel and
    /// a `Thread` mark a live timeline.
    pub open spec fn mark_ok(self, p: PanelId) -> bool {
        match self.info[p].opened_by {
            None => true,
            Some((q, OpenedAs::Preview)) => self.info.contains_key(q)
                && self.info[q].facts.role is Navigation,
            Some((q, OpenedAs::Thread)) => self.info.contains_key(q)
                && self.info[q].facts.role is Timeline,
        }
    }

    /// WF-12, first half, for every panel.
    #[verifier::opaque]
    pub open spec fn marks_wf(self) -> bool {
        forall|p: PanelId| #[trigger] self.info.contains_key(p) ==> self.mark_ok(p)
    }

    /// WF-12, second half: each panel is named, for each kind, by at most one
    /// panel's mark.
    #[verifier::opaque]
    pub open spec fn marks_unique(self) -> bool {
        forall|p1: PanelId, p2: PanelId|
            #![trigger self.info[p1], self.info[p2]]
            self.info.contains_key(p1) && self.info.contains_key(p2)
                && self.info[p1].opened_by is Some && self.info[p1].opened_by
                == self.info[p2].opened_by ==> p1 == p2
    }

    /// WF-11 and WF-16 for one link: its ends are live and of the right
    /// role, a target link does not name the group that holds its source,
    /// and a filter link joins two different panels.
    pub open spec fn link_ok(self, l: Link) -> bool {
        match l {
            Link::Target { from, to } => {
                &&& self.info.contains_key(from)
                &&& (self.info[from].facts.role is Navigation
                    || self.info[from].facts.role is Timeline)
                &&& self.is_group(to)
                &&& self.info[from].group != to
            },
            Link::Filter { from, to } => {
                &&& self.info.contains_key(from)
                &&& self.info[from].facts.role is Navigation
                &&& self.info.contains_key(to)
                &&& from != to
            },
        }
    }

    /// WF-11 and WF-16 for every link: no link dangles (LT-18) and none
    /// targets its own source's group (LT-28).
    #[verifier::opaque]
    pub open spec fn links_wf(self) -> bool {
        forall|l: Link| #[trigger] self.links.contains(l) ==> self.link_ok(l)
    }

    /// WF-13 for one dock.
    pub open spec fn dock_ok(self, d: Region) -> bool {
        &&& self.dock_size.contains_key(d)
        &&& self.dock_visibility.contains_key(d)
        &&& dock_min(d) <= self.dock_size[d] <= dock_max(d)
    }

    /// WF-13: every dock's size lies between its minimum and its maximum.
    pub open spec fn docks_wf(self) -> bool {
        self.dock_ok(Region::Left) && self.dock_ok(Region::Right) && self.dock_ok(Region::Bottom)
    }

    /// WF-8 and WF-15: focus is a live tab group, not in a hidden dock; the
    /// zoomed group, when set, is the focused one; `mru` holds live tab
    /// groups without duplicates and begins with the focused group.
    pub open spec fn focus_wf(self) -> bool {
        &&& self.is_group(self.focus)
        &&& (self.zoomed is None || self.zoomed == Some(self.focus))
        &&& self.mru.len() >= 1
        &&& self.mru[0] == self.focus
        &&& self.mru.no_duplicates()
        &&& forall|i: int| 0 <= i < self.mru.len() ==> self.is_group(#[trigger] self.mru[i])
        &&& (self.nodes[self.focus].region !is Centre
            ==> self.dock_visibility[self.nodes[self.focus].region] !is Hidden)
    }

    /// The part of well-formedness that the private edits of the arena keep
    /// at every step: the trees, the panel records, the uniqueness of marks
    /// and target links, the absence of filter cycles, and the dock sizes.
    pub open spec fn core(self) -> bool {
        &&& self.tree_wf()
        &&& self.panels_core()
        &&& self.marks_unique()
        &&& target_unique(self.links)
        &&& filter_acyclic(self.links)
        &&& self.docks_wf()
    }

    /// WF-1 to WF-8 and WF-10 to WF-16: [`Self::core`], and every mark and
    /// link names live ends, and focus, zoom and `mru` are sound.
    pub open spec fn wf(self) -> bool {
        &&& self.core()
        &&& self.marks_wf()
        &&& self.links_wf()
        &&& self.focus_wf()
    }

    /// WF-9 for one arrangement: every panel ID in it is below `bound`.
    pub open spec fn panels_below(self, bound: nat) -> bool {
        forall|p: PanelId| #[trigger] self.info.contains_key(p) ==> (p.spec_raw() as nat) < bound
    }
}

impl WorkspaceModel {
    /// WF-1 to WF-17. The current arrangement and every arrangement in the
    /// undo and redo stacks is well formed, every panel ID in them is below
    /// `next_panel` (WF-9), the histories keep their bounds, and neither the
    /// closed list nor the jump list records a start panel (WF-10, WF-17).
    pub open spec fn wf(self) -> bool {
        &&& self.now.wf()
        &&& self.now.panels_below(self.next_panel)
        &&& self.undo.len() <= UNDO_MAX
        &&& self.redo.len() <= UNDO_MAX
        &&& forall|i: int|
            0 <= i < self.undo.len() ==> (#[trigger] self.undo[i]).wf()
                && self.undo[i].panels_below(self.next_panel)
        &&& forall|i: int|
            0 <= i < self.redo.len() ==> (#[trigger] self.redo[i]).wf()
                && self.redo[i].panels_below(self.next_panel)
        &&& self.closed.len() <= CLOSED_MAX
        &&& forall|i: int|
            0 <= i < self.closed.len() ==> (#[trigger] self.closed[i]).facts.role !is Start
        &&& self.jumps.len() <= JUMPS_MAX
        &&& self.jump_at <= self.jumps.len()
        &&& forall|i: int| 0 <= i < self.jumps.len() ==> (#[trigger] self.jumps[i]).role !is Start
        &&& forall|n: NodeId| #[trigger]
            self.retired.contains(n) ==> !self.now.nodes.contains_key(n)
    }
}

/// Region `q` has the same root, or none, in both arrangements.
pub open spec fn same_root(a: LayoutModel, b: LayoutModel, q: Region) -> bool {
    &&& a.roots.contains_key(q) <==> b.roots.contains_key(q)
    &&& a.roots.contains_key(q) ==> a.roots[q] == b.roots[q]
}

/// Outside region `r` the two arrangements have the same nodes, with the same
/// parents, children, weights, panels and flags, and the same roots (LT-15).
pub open spec fn same_outside(a: LayoutModel, b: LayoutModel, r: Region) -> bool {
    &&& forall|n: NodeId| #[trigger]
        a.nodes.contains_key(n) && a.nodes[n].region != r ==> b.nodes.contains_key(n) && b.nodes[n]
            == a.nodes[n]
    &&& forall|n: NodeId| #[trigger]
        b.nodes.contains_key(n) && b.nodes[n].region != r ==> a.nodes.contains_key(n) && a.nodes[n]
            == b.nodes[n]
    &&& (r is Centre || same_root(a, b, Region::Centre))
    &&& (r is Left || same_root(a, b, Region::Left))
    &&& (r is Right || same_root(a, b, Region::Right))
    &&& (r is Bottom || same_root(a, b, Region::Bottom))
}

/// Every tab group of `a`, other than `gone`, is a tab group of `b` in the
/// same region, with the same panels in the same order and the same active
/// tab.
pub open spec fn groups_kept(a: LayoutModel, b: LayoutModel, gone: Option<NodeId>) -> bool {
    forall|g: NodeId| #[trigger]
        a.is_group(g) && Some(g) != gone ==> b.is_group(g) && b.tabs(g) == a.tabs(g)
            && b.nodes[g].kind->active == a.nodes[g].kind->active && b.nodes[g].region
            == a.nodes[g].region
}

/// The docks' sizes and visibility, the links, focus, zoom and the focus
/// history are the same in both arrangements.
pub open spec fn same_rest(a: LayoutModel, b: LayoutModel) -> bool {
    &&& a.dock_size == b.dock_size
    &&& a.dock_visibility == b.dock_visibility
    &&& a.links == b.links
    &&& a.focus == b.focus
    &&& a.zoomed == b.zoomed
    &&& a.mru == b.mru
}

/// The undo stack after `x` is pushed: the oldest entry goes when the stack
/// is full (LT-36, WF-17).
pub open spec fn push_bounded(undo: Seq<LayoutModel>, x: LayoutModel) -> Seq<LayoutModel> {
    if undo.len() >= UNDO_MAX {
        undo.remove(0).push(x)
    } else {
        undo.push(x)
    }
}

/// The closed list after `e` is recorded at its front: the oldest entry
/// goes when the list is full (LT-4, WF-17).
pub open spec fn closed_push(closed: Seq<ClosedPanel>, e: ClosedPanel) -> Seq<ClosedPanel> {
    if closed.len() >= CLOSED_MAX {
        closed.drop_last().insert(0, e)
    } else {
        closed.insert(0, e)
    }
}

/// The closed list after each of `entries` is recorded, in order.
pub open spec fn closed_all(closed: Seq<ClosedPanel>, entries: Seq<ClosedPanel>) -> Seq<ClosedPanel>
    decreases entries.len(),
{
    if entries.len() == 0 {
        closed
    } else {
        closed_push(closed_all(closed, entries.drop_last()), entries.last())
    }
}

/// LT-10: the retired node IDs after an edit that left the arrangement
/// `now`: those that were retired, and every node the edit removed. So an
/// ID that stops naming a node is retired from then on, and by the
/// workspace's invariant a retired ID never names a node again.
pub open spec fn retired_after(w: WorkspaceModel, now: LayoutModel) -> ISet<NodeId> {
    ISet::new(
        |n: NodeId|
            w.retired.contains(n) || (w.now.nodes.contains_key(n) && !now.nodes.contains_key(n)),
    )
}

/// LT-35: focus arriving at a panel with `facts` is recorded in the jump
/// list: the panel shows a room, thread or space, and its key differs from
/// the entry before the position.
pub open spec fn jump_records(jumps: Seq<PanelFacts>, at: nat, facts: PanelFacts) -> bool {
    facts.per_room && facts.role !is Start && (at == 0 || jumps[at - 1].context != facts.context)
}

/// LT-35: the jump list after `facts` is written at position `at`: the
/// entries after the position are dropped, and the oldest entry goes when
/// the list is full (WF-17).
pub open spec fn jumps_push(jumps: Seq<PanelFacts>, at: nat, facts: PanelFacts) -> Seq<PanelFacts> {
    let kept = jumps.take(at as int);
    if kept.len() >= JUMPS_MAX {
        kept.remove(0).push(facts)
    } else {
        kept.push(facts)
    }
}

/// LT-35: the jump list after an edit that left the arrangement `now`,
/// when the position before it was `at`. Whenever the focused panel then
/// shows a room, thread or space whose key differs from the entry before
/// the position, its facts are written at the position.
pub open spec fn jumps_after(jumps: Seq<PanelFacts>, at: nat, now: LayoutModel) -> Seq<PanelFacts> {
    let facts = now.info[now.focused_panel()].facts;
    if jump_records(jumps, at, facts) {
        jumps_push(jumps, at, facts)
    } else {
        jumps
    }
}

/// LT-35: the position in the jump list after such an edit: past the entry
/// it wrote, or where it was.
pub open spec fn jump_at_after(jumps: Seq<PanelFacts>, at: nat, now: LayoutModel) -> nat {
    let facts = now.info[now.focused_panel()].facts;
    if jump_records(jumps, at, facts) {
        jumps_push(jumps, at, facts).len()
    } else {
        at
    }
}

/// The facts of a start panel (D29).
pub open spec fn start_facts(context: super::ContextKey) -> PanelFacts {
    PanelFacts {
        context,
        role: super::PanelRole::Start,
        accounts: super::PanelAccounts::NoAccount,
        per_room: false,
    }
}

/// LT-0: what `Layout::single` returns. The centre is one tab group holding
/// one start panel, the docks are empty, hidden and at their minimum sizes,
/// there are no links, and the histories are empty.
pub open spec fn is_single(w: WorkspaceModel, start: super::ContextKey) -> bool {
    let m = w.now;
    let g = m.focus;
    let p = m.focused_panel();
    &&& m.nodes == IMap::<NodeId, NodeModel>::empty().insert(
        g,
        NodeModel {
            parent: None,
            region: Region::Centre,
            depth: 0,
            kind: KindModel::TabGroup { panels: seq![p], active: 0, collapsed: false },
        },
    )
    &&& m.roots == IMap::<Region, NodeId>::empty().insert(Region::Centre, g)
    &&& m.dock_size == IMap::<Region, nat>::empty().insert(Region::Left, DOCK_MIN_EM as nat).insert(
        Region::Right,
        DOCK_MIN_EM as nat,
    ).insert(Region::Bottom, DOCK_MIN_LINES as nat)
    &&& m.dock_visibility == IMap::<Region, Visibility>::empty().insert(
        Region::Left,
        Visibility::Hidden,
    ).insert(Region::Right, Visibility::Hidden).insert(Region::Bottom, Visibility::Hidden)
    &&& m.info == IMap::<PanelId, PanelInfoModel>::empty().insert(
        p,
        PanelInfoModel { facts: start_facts(start), opened_by: None, group: g },
    )
    &&& m.links == ISet::<Link>::empty()
    &&& m.zoomed is None
    &&& m.mru == seq![g]
    &&& w.closed.len() == 0
    &&& w.jumps.len() == 0
    &&& w.jump_at == 0
    &&& w.undo.len() == 0
    &&& w.redo.len() == 0
    &&& w.resize_run is None
    &&& w.start == start
    &&& w.next_panel == p.spec_raw() + 1
    &&& w.retired == ISet::<NodeId>::empty()
}

impl LayoutModel {
    /// What the core says about one live node.
    pub(crate) proof fn lemma_node(self, n: NodeId)
        requires
            self.core(),
            self.nodes.contains_key(n),
        ensures
            self.node_wf(n),
    {
        reveal(LayoutModel::tree_wf);
    }

    /// What the core says about one panel.
    pub(crate) proof fn lemma_panel(self, p: PanelId)
        requires
            self.core(),
            self.info.contains_key(p),
        ensures
            self.panel_core(p),
            self.node_wf(self.info[p].group),
    {
        reveal(LayoutModel::tree_wf);
        reveal(LayoutModel::panels_core);
    }

    /// What the core says about the roots (WF-1).
    pub(crate) proof fn lemma_roots(self)
        requires
            self.core(),
        ensures
            self.roots.contains_key(Region::Centre),
            forall|r: Region| #[trigger]
                self.roots.contains_key(r) ==> self.nodes.contains_key(self.roots[r])
                    && self.nodes[self.roots[r]].parent is None && self.nodes[self.roots[r]].region
                    == r && self.node_wf(self.roots[r]),
    {
        reveal(LayoutModel::tree_wf);
    }

    /// What the core says about a child of a split (WF-3).
    pub(crate) proof fn lemma_child(self, s: NodeId, i: int)
        requires
            self.core(),
            self.is_split(s),
            0 <= i < self.children(s).len(),
        ensures
            self.nodes.contains_key(self.children(s)[i]),
            self.nodes[self.children(s)[i]].parent == Some(s),
            self.node_wf(self.children(s)[i]),
            self.node_wf(s),
    {
        reveal(LayoutModel::tree_wf);
        assert(self.node_wf(s));
    }

    /// What the core says about a tab of a group (WF-7).
    pub(crate) proof fn lemma_tab(self, g: NodeId, i: int)
        requires
            self.core(),
            self.is_group(g),
            0 <= i < self.tabs(g).len(),
        ensures
            self.info.contains_key(self.tabs(g)[i]),
            self.info[self.tabs(g)[i]].group == g,
            self.panel_core(self.tabs(g)[i]),
            self.node_wf(g),
    {
        reveal(LayoutModel::tree_wf);
        reveal(LayoutModel::panels_core);
        assert(self.node_wf(g));
    }
}

impl LayoutModel {
    /// WF-4: the region a node records has a root. With
    /// [`Self::lemma_root_of`], this is why `region_of` is "the region whose
    /// root the node reaches".
    pub(crate) proof fn lemma_region_root(self, n: NodeId)
        requires
            self.core(),
            self.nodes.contains_key(n),
        ensures
            self.roots.contains_key(self.nodes[n].region),
        decreases self.nodes[n].depth,
    {
        self.lemma_node(n);
        if self.nodes[n].parent is Some {
            let p = self.nodes[n].parent.unwrap();
            self.lemma_region_root(p);
        }
    }
}

/// The core of `m2` from its parts, shown one node, one panel and one root at
/// a time, when `m2` comes from the well-formed `m` by an edit that leaves
/// the links alone and sets no mark.
pub(crate) proof fn lemma_core_intro(m: LayoutModel, m2: LayoutModel)
    requires
        m.core(),
        m2.links == m.links,
        m2.docks_wf(),
        m2.roots.contains_key(Region::Centre),
        forall|r: Region| #[trigger]
            m2.roots.contains_key(r) ==> m2.nodes.contains_key(m2.roots[r])
                && m2.nodes[m2.roots[r]].parent is None && m2.nodes[m2.roots[r]].region == r,
        forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) ==> m2.node_wf(n),
        forall|p: PanelId| #[trigger] m2.info.contains_key(p) ==> m2.panel_core(p),
        forall|p: PanelId| #[trigger]
            m2.info.contains_key(p) && m2.info[p].opened_by is Some ==> m.info.contains_key(p)
                && m.info[p].opened_by == m2.info[p].opened_by,
    ensures
        m2.core(),
{
    reveal(LayoutModel::tree_wf);
    reveal(LayoutModel::panels_core);
    reveal(LayoutModel::marks_unique);
}

/// A node that an edit left as it was is still well formed, when its
/// parent still lists it at the same depth and region, its children still
/// name it and none of them became collapsed, and its panels are still
/// recorded as its own.
pub(crate) proof fn lemma_node_kept(m: LayoutModel, m2: LayoutModel, n: NodeId)
    requires
        m.node_wf(n),
        m2.nodes[n] == m.nodes[n],
        match m.nodes[n].parent {
            None => m2.roots.contains_key(m.nodes[n].region) && m2.roots[m.nodes[n].region] == n,
            Some(p) => m2.is_split(p) && m2.children(p).contains(n) && m2.nodes[p].region
                == m.nodes[p].region && m2.nodes[p].depth == m.nodes[p].depth,
        },
        m.nodes[n].kind is Split ==> forall|i: int|
            0 <= i < m.children(n).len() ==> m2.nodes.contains_key(#[trigger] m.children(n)[i])
                && m2.nodes[m.children(n)[i]].parent == Some(n) && (m2.is_collapsed(
                m.children(n)[i],
            ) ==> m.is_collapsed(m.children(n)[i])),
        m.nodes[n].kind is TabGroup ==> forall|i: int|
            0 <= i < m.tabs(n).len() ==> m2.info.contains_key(#[trigger] m.tabs(n)[i])
                && m2.info[m.tabs(n)[i]].group == n,
    ensures
        m2.node_wf(n),
{
    if m.nodes[n].kind is Split {
        let c = m.children(n);
        let i0 = choose|i: int| 0 <= i < c.len() && !m.is_collapsed(#[trigger] c[i]);
        assert(!m2.is_collapsed(c[i0]));
    } else {
        let t = m.tabs(n);
        assert forall|i: int| 0 <= i < t.len() implies m2.info.contains_key(#[trigger] t[i])
            && m2.info[t[i]].group == n by {}
    }
}

/// LT-0: the arrangement `Layout::single` builds is well formed.
pub(crate) proof fn lemma_lt0_single_wf(m: LayoutModel, g: NodeId, p: PanelId, facts: PanelFacts)
    requires
        facts.role is Start ==> facts.accounts is NoAccount,
        m.nodes == IMap::<NodeId, NodeModel>::empty().insert(
            g,
            NodeModel {
                parent: None,
                region: Region::Centre,
                depth: 0,
                kind: KindModel::TabGroup { panels: seq![p], active: 0, collapsed: false },
            },
        ),
        m.roots == IMap::<Region, NodeId>::empty().insert(Region::Centre, g),
        m.dock_size == IMap::<Region, nat>::empty().insert(Region::Left, DOCK_MIN_EM as nat).insert(
            Region::Right,
            DOCK_MIN_EM as nat,
        ).insert(Region::Bottom, DOCK_MIN_LINES as nat),
        m.dock_visibility == IMap::<Region, Visibility>::empty().insert(
            Region::Left,
            Visibility::Hidden,
        ).insert(Region::Right, Visibility::Hidden).insert(Region::Bottom, Visibility::Hidden),
        m.info == IMap::<PanelId, PanelInfoModel>::empty().insert(
            p,
            PanelInfoModel { facts, opened_by: None, group: g },
        ),
        m.links == ISet::<Link>::empty(),
        m.focus == g,
        m.zoomed is None,
        m.mru == seq![g],
    ensures
        m.wf(),
        m.focused_panel() == p,
{
    reveal(LayoutModel::tree_wf);
    reveal(LayoutModel::panels_core);
    reveal(LayoutModel::marks_unique);
    reveal(LayoutModel::marks_wf);
    reveal(LayoutModel::links_wf);
    reveal(target_unique);
    reveal(filter_acyclic);
    assert(seq![p].len() == 1);
    assert(seq![p][0] == p);
    assert(m.node_wf(g));
    assert(m.panel_core(p));
    assert forall|path: Seq<PanelId>| #[trigger] filter_path(m.links, path) implies path.first()
        != path.last() by {
        assert(m.links.contains(Link::Filter { from: path[0int], to: path[0int + 1] }));
    }
}

impl LayoutModel {
    /// A tab group that is its region's root is the region's only node
    /// (WF-1 to WF-4).
    pub(crate) proof fn lemma_root_group_alone(self, g: NodeId, n: NodeId)
        requires
            self.core(),
            self.is_group(g),
            self.nodes[g].parent is None,
            self.nodes.contains_key(n),
            self.nodes[n].region == self.nodes[g].region,
        ensures
            n == g,
        decreases self.nodes[n].depth,
    {
        self.lemma_node(n);
        self.lemma_node(g);
        if self.nodes[n].parent is Some {
            let p = self.nodes[n].parent.unwrap();
            self.lemma_root_group_alone(g, p);
        }
    }
}

} // verus!
