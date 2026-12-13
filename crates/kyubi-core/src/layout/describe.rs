// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! A workspace as its description, for saving (LT-53 to LT-55).
//!
//! A session file and a named layout hold the workspace as the plain data
//! the loaders read, a [`LayoutDesc`]. [`Layout::describe`] is the way
//! there, so what a save keeps and leaves out is the core's decision
//! (D15), and the shell only writes the description down.
//!
//! The rule has two halves. [`saved`] is the arrangement a save keeps
//! (LT-53): the workspace's own, with every preview left out as `close`
//! closes a panel, lowest `PanelId` first, and without its zoom.
//! [`describes`] says that a description means that arrangement up to a
//! renumbering of its nodes and panels (LT-54): a description numbers them
//! by their place in its tables, so no ID of the workspace is in it, and
//! [`same_up_to_renumbering`] is the relation that takes the place of
//! equality. The shape-only form of a save is the description of
//! `shape_only`'s workspace (LT-55).
use super::desc::LayoutDesc;
#[cfg(verus_only)]
use super::desc::*;
#[cfg(verus_only)]
use super::load::loaded;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::repair::live_other;
#[cfg(verus_only)]
use super::shape::{shape_post, shaped_out};
#[cfg(verus_only)]
use super::trace::{CloseTrace, closes_in_order};
#[cfg(verus_only)]
use super::util::keep;
#[cfg(verus_only)]
use super::*;
use super::{EditError, Layout, NodeId, PanelId};
use vstd::prelude::*;

verus! {

/// A mark that says its panel is a navigation panel's preview.
pub open spec fn is_preview_mark(o: Option<(PanelId, OpenedAs)>) -> bool {
    match o {
        Some((_, OpenedAs::Preview)) => true,
        _ => false,
    }
}

/// LT-53: a save leaves panel `p` out: it is a preview. A start panel is
/// never left out; one that carries a preview mark is saved without it.
pub open spec fn left_out(m: LayoutModel, p: PanelId) -> bool {
    is_preview_mark(m.info[p].opened_by) && m.info[p].facts.role !is Start
}

/// No panel of `m` carries a preview mark.
pub open spec fn no_previews(m: LayoutModel) -> bool {
    forall|p: PanelId| #[trigger] m.info.contains_key(p) ==> !is_preview_mark(m.info[p].opened_by)
}

/// Every panel of the centre is left out, so a save puts a start panel in
/// their place (D29).
pub open spec fn centre_left_out(m: LayoutModel) -> bool {
    forall|p: PanelId| #[trigger]
        m.info.contains_key(p) && m.panel_region(p) is Centre ==> left_out(m, p)
}

/// Region `r` holds no panel that a save leaves out.
pub open spec fn region_kept(m: LayoutModel, r: Region) -> bool {
    forall|p: PanelId| #[trigger]
        m.info.contains_key(p) && m.panel_region(p) == r ==> !left_out(m, p)
}

/// LT-53: `victims` are the panels a save of `m` leaves out, each once,
/// lowest `PanelId` first.
pub open spec fn leaves_out(m: LayoutModel, victims: Seq<PanelId>) -> bool {
    &&& forall|p: PanelId|
        #![trigger victims.contains(p)]
        #![trigger m.info.contains_key(p)]
        victims.contains(p) <==> m.info.contains_key(p) && left_out(m, p)
    &&& forall|i: int, j: int|
        0 <= i < j < victims.len() ==> (#[trigger] victims[i]).spec_raw() < (
        #[trigger] victims[j]).spec_raw()
}

/// The focus history after a close took `c` to `c2` (LT-8): the group
/// that then has focus, followed by the earlier entries that are still
/// tab groups, in their order.
pub open spec fn history_after(c: LayoutModel, c2: LayoutModel) -> Seq<NodeId> {
    seq![c2.focus] + keep(c.mru, live_other(c2.nodes, c2.focus))
}

/// Step `i` of trace `t` leaves the focus history as [`history_after`]
/// says. `close`'s own statement (LT-4) is silent on the history when a
/// group goes, and where focus lands next is read from it.
pub open spec fn history_step(t: CloseTrace, i: int) -> bool {
    t.mids[i + 1].mru == history_after(t.mids[i], t.mids[i + 1])
}

/// LT-53: trace `t` leaves each of `victims` out, in order, from the
/// arrangement `m` to `m2`: each is closed by `close`'s rules (LT-4), so a
/// group left empty is removed and its weight goes to its sibling, a dock
/// left empty has no tree, the centre's last panel is replaced by a start
/// panel, the links are repaired (LT-18) and focus leaves a removed group
/// as LT-4 says. The focus history follows each step.
pub open spec fn saves_in_order(
    t: CloseTrace,
    m: LayoutModel,
    m2: LayoutModel,
    victims: Seq<PanelId>,
    next: nat,
    next2: nat,
    key: ContextKey,
) -> bool {
    &&& closes_in_order(t, m, m2, victims, next, next2, key)
    &&& forall|i: int| 0 <= i < victims.len() ==> #[trigger] history_step(t, i)
}

/// LT-53: the mark panel `q` is saved with. A thread mark is kept while
/// its timeline is saved too; a save holds no preview mark, and a start
/// panel a save makes has none.
pub open spec fn saved_mark(m: LayoutModel, m2: LayoutModel, q: PanelId) -> Option<
    (PanelId, OpenedAs),
> {
    if m.info.contains_key(q) {
        match m.info[q].opened_by {
            Some((o, OpenedAs::Thread)) => if m2.info.contains_key(o) {
                Some((o, OpenedAs::Thread))
            } else {
                None
            },
            _ => None,
        }
    } else {
        None
    }
}

/// LT-53: the visibility dock `r` is saved with: its own, except that a
/// dock the left-out panels emptied is hidden, and a hidden dock that
/// focus fell into is shown (WF-15).
pub open spec fn saved_visibility(m: LayoutModel, m2: LayoutModel, r: Region) -> Visibility {
    if m.roots.contains_key(r) && !m2.roots.contains_key(r) {
        Visibility::Hidden
    } else if m2.nodes[m2.focus].region == r && m.dock_visibility[r] is Hidden {
        Visibility::Shown
    } else {
        m.dock_visibility[r]
    }
}

/// LT-53: what a save keeps of `m`, when `m2` is `m` with its previews
/// left out: `m2`'s trees, panels, links, focus and focus history, `m`'s
/// dock sizes, each panel's mark as [`saved_mark`] gives it and each
/// dock's visibility as [`saved_visibility`] gives it, and no zoom.
pub open spec fn saved_from(m: LayoutModel, m2: LayoutModel) -> LayoutModel {
    LayoutModel {
        info: IMap::new(
            |q: PanelId| m2.info.contains_key(q),
            |q: PanelId| PanelInfoModel { opened_by: saved_mark(m, m2, q), ..m2.info[q] },
        ),
        dock_size: IMap::new(|r: Region| r !is Centre, |r: Region| m.dock_size[r]),
        dock_visibility: IMap::new(
            |r: Region| r !is Centre,
            |r: Region| saved_visibility(m, m2, r),
        ),
        zoomed: None,
        ..m2
    }
}

/// LT-53: `s` is the arrangement a save of workspace `w` keeps: the
/// current one with every preview left out, lowest `PanelId` first, and
/// without its zoom. The closed-panel list, the jump list and the undo
/// and redo stacks are not part of it.
pub open spec fn saved(w: WorkspaceModel, s: LayoutModel) -> bool {
    exists|t: CloseTrace, victims: Seq<PanelId>, m2: LayoutModel, next2: nat|
        #![trigger saves_in_order(t, w.now, m2, victims, w.next_panel, next2, w.start)]
        leaves_out(w.now, victims) && saves_in_order(
            t,
            w.now,
            m2,
            victims,
            w.next_panel,
            next2,
            w.start,
        ) && s == saved_from(w.now, m2)
}

/// An arrangement with no zoom, its docks' sizes and visibility as they
/// are: what a save keeps of a workspace that has no preview.
pub open spec fn unzoomed(m: LayoutModel) -> LayoutModel {
    LayoutModel {
        dock_size: IMap::new(|r: Region| r !is Centre, |r: Region| m.dock_size[r]),
        dock_visibility: IMap::new(|r: Region| r !is Centre, |r: Region| m.dock_visibility[r]),
        zoomed: None,
        ..m
    }
}

/// LT-54: a renumbering of an arrangement's nodes and panels: where each
/// ID goes, and the way back.
pub ghost struct Renumbering {
    /// The new ID of each node.
    pub node: spec_fn(NodeId) -> NodeId,
    /// The node each new ID names.
    pub node_back: spec_fn(NodeId) -> NodeId,
    /// The new ID of each panel.
    pub panel: spec_fn(PanelId) -> PanelId,
    /// The panel each new ID names.
    pub panel_back: spec_fn(PanelId) -> PanelId,
}

/// LT-54: `k` renumbers the nodes and the panels of `e` apart: the way
/// back takes each new ID to the one it came from, so no two nodes and no
/// two panels share a new ID.
pub open spec fn renumbers(e: LayoutModel, k: Renumbering) -> bool {
    &&& forall|n: NodeId| #[trigger] e.nodes.contains_key(n) ==> (k.node_back)((k.node)(n)) == n
    &&& forall|p: PanelId| #[trigger] e.info.contains_key(p) ==> (k.panel_back)((k.panel)(p)) == p
}

/// The renumbering that goes the other way.
pub open spec fn turned(k: Renumbering) -> Renumbering {
    Renumbering { node: k.node_back, node_back: k.node, panel: k.panel_back, panel_back: k.panel }
}

/// A node's data with every ID in it renumbered: its parent, a split's
/// children in their order, a tab group's panels in their order. Its
/// region, depth, axis, weights, active tab and collapsed flag stay.
pub open spec fn renumber_node(nd: NodeModel, k: Renumbering) -> NodeModel {
    NodeModel {
        parent: match nd.parent {
            Some(p) => Some((k.node)(p)),
            None => None,
        },
        kind: match nd.kind {
            KindModel::Split { axis, children, weights } => KindModel::Split {
                axis,
                children: Seq::new(children.len(), |i: int| (k.node)(children[i])),
                weights,
            },
            KindModel::TabGroup { panels, active, collapsed } => KindModel::TabGroup {
                panels: Seq::new(panels.len(), |i: int| (k.panel)(panels[i])),
                active,
                collapsed,
            },
        },
        ..nd
    }
}

/// A mark with the panel it names renumbered.
pub open spec fn renumber_mark(o: Option<(PanelId, OpenedAs)>, k: Renumbering) -> Option<
    (PanelId, OpenedAs),
> {
    match o {
        Some((q, kind)) => Some(((k.panel)(q), kind)),
        None => None,
    }
}

/// A link with both its ends renumbered.
pub open spec fn renumber_link(l: Link, k: Renumbering) -> Link {
    match l {
        Link::Target { from, to } => Link::Target { from: (k.panel)(from), to: (k.node)(to) },
        Link::Filter { from, to } => Link::Filter { from: (k.panel)(from), to: (k.panel)(to) },
    }
}

/// LT-54: arrangement `e` with every `NodeId` and every `PanelId`
/// renumbered by `k`. The trees, the weights, the tab order and the
/// active tabs, each panel's facts, group and mark, the links, the roots,
/// the docks' sizes and visibility, focus, zoom and the focus history in
/// its order are the same up to the new names. It holds nothing else: a
/// node, a panel or a link of it is one of `e`'s under its new name.
pub open spec fn renumber(e: LayoutModel, k: Renumbering) -> LayoutModel {
    LayoutModel {
        nodes: IMap::new(
            |x: NodeId| e.nodes.contains_key((k.node_back)(x)) && (k.node)((k.node_back)(x)) == x,
            |x: NodeId| renumber_node(e.nodes[(k.node_back)(x)], k),
        ),
        roots: IMap::new(|r: Region| e.roots.contains_key(r), |r: Region| (k.node)(e.roots[r])),
        dock_size: e.dock_size,
        dock_visibility: e.dock_visibility,
        info: IMap::new(
            |q: PanelId|
                e.info.contains_key((k.panel_back)(q)) && (k.panel)((k.panel_back)(q)) == q,
            |q: PanelId|
                PanelInfoModel {
                    facts: e.info[(k.panel_back)(q)].facts,
                    opened_by: renumber_mark(e.info[(k.panel_back)(q)].opened_by, k),
                    group: (k.node)(e.info[(k.panel_back)(q)].group),
                },
        ),
        links: ISet::new(
            |l: Link|
                e.links.contains(renumber_link(l, turned(k))) && renumber_link(
                    renumber_link(l, turned(k)),
                    k,
                ) == l,
        ),
        focus: (k.node)(e.focus),
        zoomed: match e.zoomed {
            Some(z) => Some((k.node)(z)),
            None => None,
        },
        mru: Seq::new(e.mru.len(), |i: int| (k.node)(e.mru[i])),
    }
}

/// LT-54: `b` is `a` up to a renumbering of its nodes and panels.
pub open spec fn same_up_to_renumbering(a: LayoutModel, b: LayoutModel) -> bool {
    exists|k: Renumbering| #[trigger] renumbers(a, k) && b == renumber(a, k)
}

/// LT-54: description `d` is workspace `w` as a save writes it. It is
/// well formed, so `from_nested` loads it (LT-12); it gives the focus
/// history, so the loader takes no default; it lists no link twice; and
/// the arrangement it means is the one a save keeps ([`saved`]) up to a
/// renumbering of nodes and panels.
pub open spec fn describes(w: WorkspaceModel, d: LayoutSpec) -> bool {
    &&& desc_wf(d)
    &&& d.mru is Some
    &&& d.links.no_duplicates()
    &&& exists|s: LayoutModel| #[trigger] saved(w, s) && same_up_to_renumbering(s, described(d))
}

/// LT-53, in terms of one panel entry of a description: its facts are
/// those of a panel of the workspace that is not left out, or those of
/// the start panel a save makes when every panel of the centre is.
pub open spec fn kept_facts(w: WorkspaceModel, f: PanelFacts) -> bool {
    ||| exists|p: PanelId| #[trigger]
        w.now.info.contains_key(p) && !left_out(w.now, p) && w.now.info[p].facts == f
    ||| (f == start_facts(w.start) && centre_left_out(w.now))
}

impl Layout {
    /// This workspace as a description, for a save (LT-53, LT-54): the
    /// plain data that [`Layout::from_nested`] loads back to the same
    /// arrangement, up to a renumbering of its nodes and panels. It holds
    /// the trees with their weights, tab order, active tabs and collapsed
    /// groups, the docks' sizes and visibility, each panel's facts, the
    /// links, the thread marks, focus and the focus history. Every preview
    /// is left out as `close` closes a panel, lowest `PanelId` first, and
    /// the zoom, the closed-panel list, the jump list and the undo history
    /// are not in it. This workspace is not changed.
    ///
    /// The shape-only form of a save is `self.shape_only()?.describe()`
    /// (LT-55).
    ///
    /// # Errors
    ///
    /// `Exhausted` exactly when the panel counter is spent.
    #[expect(
        clippy::unused_self,
        reason = "the stub of a frozen spec reads nothing; the body that is proved reads the workspace, and this goes with the stub"
    )]
    pub fn describe(&self) -> (r: Result<LayoutDesc, EditError>)
        ensures
            r is Ok <==> self@.next_panel < u64::MAX,
            r matches Err(e) ==> e is Exhausted,
            r matches Ok(d) ==> describes(self@, d@),
            r matches Ok(d) ==> (no_previews(self@.now) ==> same_up_to_renumbering(
                unzoomed(self@.now),
                described(d@),
            )),
            r matches Ok(d) ==> forall|x: Region, i: int|
                0 <= i < region_desc(d@, x).panels.len() ==> kept_facts(
                    self@,
                    (#[trigger] region_desc(d@, x).panels[i]).facts,
                ),
    {
        Err(EditError::Exhausted)
    }
}

/// LT-53, by what leaves and what stays. The saved arrangement is well
/// formed and has no zoom. Exactly the previews leave. Every panel that
/// stays keeps its facts and its group, and its thread mark while its
/// timeline stays; no panel is saved with a preview mark. A panel joins
/// only as the start panel that takes the place of a centre whose every
/// panel left. No dock's size changes, and a region that holds no preview
/// keeps every node as it was. A workspace without a preview mark is
/// saved as it is, less its zoom.
pub proof fn lemma_lt53_what_a_save_leaves_out(w: WorkspaceModel, s: LayoutModel)
    requires
        w.wf(),
        saved(w, s),
    ensures
        s.wf(),
        s.zoomed is None,
        forall|p: PanelId| #[trigger]
            w.now.info.contains_key(p) ==> (s.info.contains_key(p) <==> !left_out(w.now, p)),
        forall|q: PanelId| #[trigger]
            s.info.contains_key(q) && w.now.info.contains_key(q) ==> s.info[q].facts
                == w.now.info[q].facts && s.info[q].group == w.now.info[q].group
                && s.info[q].opened_by == saved_mark(w.now, s, q),
        forall|q: PanelId| #[trigger]
            s.info.contains_key(q) ==> !is_preview_mark(s.info[q].opened_by),
        forall|q: PanelId| #[trigger]
            s.info.contains_key(q) && !w.now.info.contains_key(q) ==> s.info[q].facts
                == start_facts(w.start) && s.info[q].opened_by is None && centre_left_out(w.now),
        forall|r: Region| r !is Centre ==> #[trigger] s.dock_size[r] == w.now.dock_size[r],
        forall|n: NodeId| #[trigger]
            w.now.nodes.contains_key(n) && region_kept(w.now, w.now.nodes[n].region)
                ==> s.nodes.contains_key(n) && s.nodes[n] == w.now.nodes[n],
        no_previews(w.now) ==> s == unzoomed(w.now),
{
}

/// LT-53: a workspace is saved as one arrangement. The rule leaves
/// nothing to choose: not the order the previews leave in, nor where
/// focus lands, nor a weight.
pub proof fn lemma_lt53_the_saved_arrangement_is_one(
    w: WorkspaceModel,
    s1: LayoutModel,
    s2: LayoutModel,
)
    requires
        w.wf(),
        saved(w, s1),
        saved(w, s2),
    ensures
        s1 == s2,
{
}

/// LT-54: a renumbering keeps an arrangement well formed, and goes back:
/// the renumbered arrangement, renumbered the other way, is the one it
/// came from. So `same_up_to_renumbering` loses and adds nothing.
pub proof fn lemma_lt54_a_renumbering_goes_back(e: LayoutModel, k: Renumbering)
    requires
        e.wf(),
        renumbers(e, k),
    ensures
        renumber(e, k).wf(),
        renumbers(renumber(e, k), turned(k)),
        renumber(renumber(e, k), turned(k)) == e,
        same_up_to_renumbering(renumber(e, k), e),
{
}

/// A region of the example of [`lemma_lt54_renumbering_in_values`] that
/// holds nothing: an empty dock, hidden, of size `size`.
pub open spec fn example_empty(size: u32) -> RegionSpec {
    RegionSpec {
        nodes: Seq::empty(),
        root: None,
        panels: Seq::empty(),
        size,
        visibility: Visibility::Hidden,
    }
}

/// The example's left dock: one tab group with the panel of facts `n`.
pub open spec fn example_left(n: PanelFacts) -> RegionSpec {
    RegionSpec {
        nodes: seq![
            NodeSpec::Tabs {
                parent: None,
                depth: 0,
                panels: seq![0usize],
                active: 0,
                collapsed: false,
            },
        ],
        root: Some(0usize),
        panels: seq![PanelDesc { facts: n, group: 0, thread_of: None }],
        size: 20,
        visibility: Visibility::Shown,
    }
}

/// The example of [`lemma_lt54_renumbering_in_values`]. The centre is a
/// horizontal split of weights `w0` and `w1`: first a group with the
/// panel of facts `x`, then a group with the panels of facts `y` and `z`,
/// in that order when `swap_tabs` is not set, the second tab active. The
/// left dock holds the panel of facts `n`, whose target link, when
/// `linked`, names the second group. Focus is on the second group, and
/// the focus history is that group, then the first group and the dock's
/// group, the last two exchanged when `swap_history` is set.
pub open spec fn example(
    x: PanelFacts,
    y: PanelFacts,
    z: PanelFacts,
    n: PanelFacts,
    w0: u32,
    w1: u32,
    swap_tabs: bool,
    linked: bool,
    swap_history: bool,
) -> LayoutSpec {
    let second = NodeRef { region: Region::Centre, index: 2 };
    let first = NodeRef { region: Region::Centre, index: 1 };
    let dock = NodeRef { region: Region::Left, index: 0 };
    LayoutSpec {
        centre: RegionSpec {
            nodes: seq![
                NodeSpec::Split {
                    parent: None,
                    depth: 0,
                    axis: Axis::Horizontal,
                    children: seq![1usize, 2usize],
                    weights: seq![w0, w1],
                },
                NodeSpec::Tabs {
                    parent: Some(0usize),
                    depth: 1,
                    panels: seq![0usize],
                    active: 0,
                    collapsed: false,
                },
                NodeSpec::Tabs {
                    parent: Some(0usize),
                    depth: 1,
                    panels: if swap_tabs {
                        seq![2usize, 1usize]
                    } else {
                        seq![1usize, 2usize]
                    },
                    active: 1,
                    collapsed: false,
                },
            ],
            root: Some(0usize),
            panels: seq![
                PanelDesc { facts: x, group: 1, thread_of: None },
                PanelDesc { facts: y, group: 2, thread_of: None },
                PanelDesc { facts: z, group: 2, thread_of: None },
            ],
            size: 0,
            visibility: Visibility::Shown,
        },
        left: example_left(n),
        right: example_empty(12),
        bottom: example_empty(4),
        links: if linked {
            seq![LinkDesc::Target { from: PanelRef { region: Region::Left, index: 0 }, to: second }]
        } else {
            Seq::empty()
        },
        focus: second,
        mru: Some(
            if swap_history {
                seq![second, dock, first]
            } else {
                seq![second, first, dock]
            },
        ),
    }
}

/// The workspace of [`example`] with the centre's tables in another
/// order: the second group first, then the first group, then the split;
/// and the panels of facts `z`, `x` and `y`.
pub open spec fn example_reordered(
    x: PanelFacts,
    y: PanelFacts,
    z: PanelFacts,
    n: PanelFacts,
) -> LayoutSpec {
    let second = NodeRef { region: Region::Centre, index: 0 };
    let first = NodeRef { region: Region::Centre, index: 1 };
    let dock = NodeRef { region: Region::Left, index: 0 };
    LayoutSpec {
        centre: RegionSpec {
            nodes: seq![
                NodeSpec::Tabs {
                    parent: Some(2usize),
                    depth: 1,
                    panels: seq![2usize, 0usize],
                    active: 1,
                    collapsed: false,
                },
                NodeSpec::Tabs {
                    parent: Some(2usize),
                    depth: 1,
                    panels: seq![1usize],
                    active: 0,
                    collapsed: false,
                },
                NodeSpec::Split {
                    parent: None,
                    depth: 0,
                    axis: Axis::Horizontal,
                    children: seq![1usize, 0usize],
                    weights: seq![3000u32, 7000u32],
                },
            ],
            root: Some(2usize),
            panels: seq![
                PanelDesc { facts: z, group: 0, thread_of: None },
                PanelDesc { facts: x, group: 1, thread_of: None },
                PanelDesc { facts: y, group: 0, thread_of: None },
            ],
            size: 0,
            visibility: Visibility::Shown,
        },
        left: example_left(n),
        right: example_empty(12),
        bottom: example_empty(4),
        links: seq![
            LinkDesc::Target { from: PanelRef { region: Region::Left, index: 0 }, to: second },
        ],
        focus: second,
        mru: Some(seq![second, first, dock]),
    }
}

/// LT-54, in values. Two descriptions of one workspace whose tables are
/// in different orders mean the same arrangement up to a renumbering.
/// A description that differs in what a save keeps does not: with the
/// two weights of a split exchanged, with two tabs of a group exchanged,
/// without a link, with the focus history in another order, or with the
/// facts of two panels exchanged.
pub proof fn lemma_lt54_renumbering_in_values(
    x: PanelFacts,
    y: PanelFacts,
    z: PanelFacts,
    n: PanelFacts,
)
    requires
        x != y,
        x != z,
        x != n,
        y != z,
        y != n,
        z != n,
    ensures
        same_up_to_renumbering(
            described(example(x, y, z, n, 3000, 7000, false, true, false)),
            described(example_reordered(x, y, z, n)),
        ),
        !same_up_to_renumbering(
            described(example(x, y, z, n, 3000, 7000, false, true, false)),
            described(example(x, y, z, n, 7000, 3000, false, true, false)),
        ),
        !same_up_to_renumbering(
            described(example(x, y, z, n, 3000, 7000, false, true, false)),
            described(example(x, y, z, n, 3000, 7000, true, true, false)),
        ),
        !same_up_to_renumbering(
            described(example(x, y, z, n, 3000, 7000, false, true, false)),
            described(example(x, y, z, n, 3000, 7000, false, false, false)),
        ),
        !same_up_to_renumbering(
            described(example(x, y, z, n, 3000, 7000, false, true, false)),
            described(example(x, y, z, n, 3000, 7000, false, true, true)),
        ),
        !same_up_to_renumbering(
            described(example(x, y, z, n, 3000, 7000, false, true, false)),
            described(example(y, x, z, n, 3000, 7000, false, true, false)),
        ),
{
}

/// LT-54, for the caller: what `from_nested` makes of a workspace's
/// description is the arrangement a save keeps, up to a renumbering of
/// its nodes and panels, with no zoom, no preview mark and the panel
/// counter one past its panels (LT-12).
pub proof fn lemma_lt54_a_description_loads_to_what_was_saved(
    w: WorkspaceModel,
    d: LayoutSpec,
    l: WorkspaceModel,
    start: ContextKey,
)
    requires
        w.wf(),
        describes(w, d),
        loaded(l, d, start),
    ensures
        exists|s: LayoutModel| #[trigger] saved(w, s) && same_up_to_renumbering(s, l.now),
        l.now.zoomed is None,
        forall|q: PanelId| #[trigger]
            l.now.info.contains_key(q) ==> !is_preview_mark(l.now.info[q].opened_by),
        l.next_panel == panel_count(d),
{
}

/// LT-55: the shape-only form of a save. The description of the
/// workspace `shape_only` makes of `w` (LT-37) holds no room, thread or
/// space: every panel entry's facts are those of a panel of `w` that
/// shows none, or a start panel's.
pub proof fn lemma_lt55_a_shape_only_description_names_no_room(
    w: WorkspaceModel,
    l: WorkspaceModel,
    d: LayoutSpec,
)
    requires
        w.wf(),
        l.wf(),
        shape_post(w.now, l.now, w.next_panel, l.next_panel, w.start),
        l.start == w.start,
        describes(l, d),
    ensures
        forall|x: Region, i: int|
            0 <= i < region_desc(d, x).panels.len() ==> !shaped_out(
                (#[trigger] region_desc(d, x).panels[i]).facts,
            ),
        forall|x: Region, i: int|
            0 <= i < region_desc(d, x).panels.len() ==> {
                let f = (#[trigger] region_desc(d, x).panels[i]).facts;
                ||| f == start_facts(w.start)
                ||| exists|p: PanelId| #[trigger]
                    w.now.info.contains_key(p) && !shaped_out(w.now.info[p].facts)
                        && w.now.info[p].facts == f
            },
{
}

} // verus!
