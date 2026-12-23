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
//! (LT-53): since D110 (2026-12-18) the workspace's own as it is, previews
//! as previews of the same navigation panels, without its zoom.
//! [`describes`] says that a description means that arrangement up to a
//! renumbering of its nodes and panels (LT-54): a description numbers them
//! by their place in its tables, so no ID of the workspace is in it, and
//! [`same_up_to_renumbering`] is the relation that takes the place of
//! equality. The shape-only form of a save is the description of
//! `shape_only`'s workspace (LT-55).
use super::arena::Arena;
#[cfg(verus_only)]
use super::desc::*;
use super::desc::{LayoutDesc, LinkDesc, NodeDesc, NodeRef, PanelDesc, PanelRef, RegionDesc};
#[cfg(verus_only)]
use super::load::loaded;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::repair::lemma_links_ok;
#[cfg(verus_only)]
use super::shape::{shape_post, shaped_out};
#[cfg(verus_only)]
use super::util::*;
#[cfg(verus_only)]
use super::*;
use super::{EditError, Layout, Link, NodeId, OpenedAs, PanelId, Region, Visibility};
use vstd::prelude::*;

verus! {

/// A mark that says its panel is a navigation panel's preview.
pub open spec fn is_preview_mark(o: Option<(PanelId, OpenedAs)>) -> bool {
    match o {
        Some((_, OpenedAs::Preview)) => true,
        _ => false,
    }
}

/// LT-53: `s` is the arrangement a save of workspace `w` keeps: the
/// current one as it is, without its zoom. Every preview is saved as the
/// preview of the same navigation panel and every thread panel as the
/// thread panel of the same timeline, so a restored window shows what was
/// on screen (D110). The closed-panel list, the jump list and the undo
/// and redo stacks are not part of it. Until 2026-12-18 a save left every
/// preview out as `close` closes a panel; the owner's answers to Q307 and
/// Q343 withdrew that rule.
pub open spec fn saved(w: WorkspaceModel, s: LayoutModel) -> bool {
    s == unzoomed(w.now)
}

/// An arrangement with no zoom, its docks' sizes and visibility as they
/// are: what a save keeps (LT-53).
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
/// those of a panel of the workspace. A save makes no panel: no entry
/// holds a start panel that the workspace does not have.
pub open spec fn kept_facts(w: WorkspaceModel, f: PanelFacts) -> bool {
    exists|p: PanelId| #[trigger] w.now.info.contains_key(p) && w.now.info[p].facts == f
}

impl Layout {
    /// This workspace as a description, for a save (LT-53, LT-54): the
    /// plain data that [`Layout::from_nested`] loads back to the same
    /// arrangement, up to a renumbering of its nodes and panels. It holds
    /// the trees with their weights, tab order, active tabs and collapsed
    /// groups, the docks' sizes and visibility, each panel's facts, the
    /// links, every thread mark and preview mark, focus and the focus
    /// history. A preview is saved as the preview of the same navigation
    /// panel, so after a restore the next preview from that panel still
    /// replaces it (D110). The zoom, the closed-panel list, the jump list
    /// and the undo history are not in it. This workspace is not changed.
    ///
    /// The shape-only form of a save is `self.shape_only()?.describe()`
    /// (LT-55).
    ///
    /// # Errors
    ///
    /// `Exhausted` exactly when the panel counter is spent.
    pub fn describe(&self) -> (r: Result<LayoutDesc, EditError>)
        ensures
            r is Ok <==> self@.next_panel < u64::MAX,
            r matches Err(e) ==> e is Exhausted,
            r matches Ok(d) ==> describes(self@, d@),
            // LT-53 in the description's own entries: every entry is a
            // panel of the workspace.
            r matches Ok(d) ==> forall|x: Region, i: int|
                0 <= i < region_desc(d@, x).panels.len() ==> kept_facts(
                    self@,
                    (#[trigger] region_desc(d@, x).panels[i]).facts,
                ),
    {
        proof {
            use_type_invariant(self);
        }
        if self.next_panel == u64::MAX {
            return Err(EditError::Exhausted);
        }
        let ghost w = self@;
        let mut a = self.arena.dup();
        a.unzoom();
        let ghost s = a@;
        proof {
            self.arena.lemma_dock_domains();
            assert(s.dock_size =~= unzoomed(w.now).dock_size);
            assert(s.dock_visibility =~= unzoomed(w.now).dock_visibility);
            assert(s == unzoomed(w.now));
            assert(saved(w, s));
        }
        let t = build_tables(&a);
        let centre = write_region(&a, &t, Region::Centre);
        let left = write_region(&a, &t, Region::Left);
        let right = write_region(&a, &t, Region::Right);
        let bottom = write_region(&a, &t, Region::Bottom);
        let links = write_links(&a, &t);
        let focus = node_ref_at(&a, &t, a.focus());
        let mru = write_mru(&a, &t);
        let d = LayoutDesc { centre, left, right, bottom, links, focus, mru: Some(mru) };
        proof {
            lemma_save_counts(w, s, a, t);
            assert(d@ == desc_spec(t, s, d@.links));
            lemma_written(t, s, d@.links);
            let k = renum(t, s);
            lemma_renumber_wf(s, k);
            assert(renumbers(s, k) && described(d@) == renumber(s, k));
            assert(same_up_to_renumbering(s, described(d@)));
            assert(saved(w, s) && same_up_to_renumbering(s, described(d@)));
            assert(describes(w, d@));
            assert forall|x: Region, i: int|
                0 <= i < region_desc(d@, x).panels.len() implies kept_facts(
                w,
                (#[trigger] region_desc(d@, x).panels[i]).facts,
            ) by {
                lemma_entry_is_a_panel(s, d@, k, x, i);
                let p = (k.panel_back)(panel_id(panel_base(d@, x) + i));
                assert(w.now.info.contains_key(p) && w.now.info[p].facts == region_desc(
                    d@,
                    x,
                ).panels[i].facts);
            }
        }
        Ok(d)
    }
}

/// What the writers need of a save's arrangement holds: its tables number
/// at most `u32::MAX` nodes and fewer than `u64::MAX` panels, and each
/// node, dock and mark fits the description.
proof fn lemma_save_counts(w: WorkspaceModel, s: LayoutModel, a: Arena, t: Tables)
    requires
        w.wf(),
        w.next_panel < u64::MAX,
        a.repr_ok(),
        a@ == s,
        s.wf(),
        s.zoomed is None,
        s.info == w.now.info,
        tables_ok(t, s),
        forall|i: int|
            0 <= i < t.nodes_of(Region::Centre).len() ==> node_fits(
                s,
                #[trigger] t.nodes_of(Region::Centre)[i],
            ),
        forall|i: int|
            0 <= i < t.nodes_of(Region::Left).len() ==> node_fits(
                s,
                #[trigger] t.nodes_of(Region::Left)[i],
            ),
        forall|i: int|
            0 <= i < t.nodes_of(Region::Right).len() ==> node_fits(
                s,
                #[trigger] t.nodes_of(Region::Right)[i],
            ),
        forall|i: int|
            0 <= i < t.nodes_of(Region::Bottom).len() ==> node_fits(
                s,
                #[trigger] t.nodes_of(Region::Bottom)[i],
            ),
        s.dock_size[Region::Left] <= u32::MAX,
        s.dock_size[Region::Right] <= u32::MAX,
        s.dock_size[Region::Bottom] <= u32::MAX,
    ensures
        write_ok(t, s),
{
    a.lemma_dock_domains();
    lemma_all_nodes_ok(t, s);
    a.lemma_live_count(all_nodes(t));
    lemma_all_panels_ok(t, s);
    let ps = all_panels(t);
    assert forall|i: int| 0 <= i < ps.len() implies ((#[trigger] ps[i]).spec_raw() as int)
        < w.next_panel by {
        assert(w.now.info.contains_key(ps[i]));
    }
    lemma_raws_fit(ps, w.next_panel as int, None);
    assert forall|n: NodeId| #[trigger] s.nodes.contains_key(n) implies node_fits(s, n) by {
        lemma_nidx(t, s, n);
        let r = s.nodes[n].region;
        let i = nidx(t, s, n);
        match r {
            Region::Centre => assert(node_fits(s, t.nodes_of(Region::Centre)[i])),
            Region::Left => assert(node_fits(s, t.nodes_of(Region::Left)[i])),
            Region::Right => assert(node_fits(s, t.nodes_of(Region::Right)[i])),
            Region::Bottom => assert(node_fits(s, t.nodes_of(Region::Bottom)[i])),
        }
    }
    assert forall|r: Region| r !is Centre implies #[trigger] s.dock_size[r] <= u32::MAX by {}
}

/// The entry at index `i` of region `x`'s panel table of a description
/// that means `s` renumbered by `k` is a panel of `s`, with the entry's
/// facts.
proof fn lemma_entry_is_a_panel(s: LayoutModel, d: LayoutSpec, k: Renumbering, x: Region, i: int)
    requires
        refs_ok(d),
        described(d) == renumber(s, k),
        0 <= i < region_desc(d, x).panels.len(),
    ensures
        s.info.contains_key((k.panel_back)(panel_id(panel_base(d, x) + i))),
        s.info[(k.panel_back)(panel_id(panel_base(d, x) + i))].facts == region_desc(
            d,
            x,
        ).panels[i].facts,
{
    let j = panel_base(d, x) + i;
    assert(panel_region_of(d, j) == x);
    let q = panel_id(j);
    assert(q.spec_raw() == j);
    let e = described(d);
    assert(e.info.contains_key(q));
    assert(e.info[q].facts == region_desc(d, x).panels[i].facts);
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
    lemma_renumber_wf(e, k);
    lemma_renumber_back(e, k);
    assert(renumbers(renumber(e, k), turned(k)) && e == renumber(renumber(e, k), turned(k)));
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
        panels: seq![PanelDesc { facts: n, group: 0, thread_of: None, preview_of: None }],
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
                PanelDesc { facts: x, group: 1, thread_of: None, preview_of: None },
                PanelDesc { facts: y, group: 2, thread_of: None, preview_of: None },
                PanelDesc { facts: z, group: 2, thread_of: None, preview_of: None },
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
                PanelDesc { facts: z, group: 0, thread_of: None, preview_of: None },
                PanelDesc { facts: x, group: 1, thread_of: None, preview_of: None },
                PanelDesc { facts: y, group: 0, thread_of: None, preview_of: None },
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
    lemma_ex_reordered(x, y, z, n);
    lemma_ex_variants(x, y, z, n);
}

/// The workspace of [`example`] (weights 3000 and 7000, the dock's target
/// link set) with the panel of facts `x` marked as opened by the left
/// dock's panel, as `kind` says: its preview, or its thread panel.
pub open spec fn example_marked(
    x: PanelFacts,
    y: PanelFacts,
    z: PanelFacts,
    n: PanelFacts,
    kind: OpenedAs,
) -> LayoutSpec {
    let e = example(x, y, z, n, 3000, 7000, false, true, false);
    let by = PanelRef { region: Region::Left, index: 0 };
    let p = PanelDesc {
        facts: x,
        group: 1,
        thread_of: if kind is Thread {
            Some(by)
        } else {
            None
        },
        preview_of: if kind is Preview {
            Some(by)
        } else {
            None
        },
    };
    LayoutSpec { centre: RegionSpec { panels: e.centre.panels.update(0, p), ..e.centre }, ..e }
}

/// LT-53, LT-54, in values (D110): a mark is part of what a save keeps.
/// The example whose first centre panel is the preview of the dock's panel
/// means that mark. It is not the same arrangement, up to a renumbering,
/// as the example without the mark, nor as the example with a thread mark
/// in its place: a save that drops a preview's mark, or turns it into
/// another, does not describe the workspace.
pub proof fn lemma_lt54_marks_in_values(x: PanelFacts, y: PanelFacts, z: PanelFacts, n: PanelFacts)
    requires
        x != y,
        x != z,
        x != n,
        y != z,
        y != n,
        z != n,
    ensures
        described(example_marked(x, y, z, n, OpenedAs::Preview)).info[panel_id(0)].opened_by
            == Some((panel_id(3), OpenedAs::Preview)),
        !same_up_to_renumbering(
            described(example(x, y, z, n, 3000, 7000, false, true, false)),
            described(example_marked(x, y, z, n, OpenedAs::Preview)),
        ),
        !same_up_to_renumbering(
            described(example_marked(x, y, z, n, OpenedAs::Preview)),
            described(example_marked(x, y, z, n, OpenedAs::Thread)),
        ),
{
    lemma_ex_marked_first(x, y, z, n, OpenedAs::Preview);
    lemma_ex_marked_first(x, y, z, n, OpenedAs::Thread);
    lemma_ex_mark_is_kept(x, y, z, n);
    lemma_ex_mark_kind_is_kept(x, y, z, n);
}

/// The first centre panel of the marked example is marked as `kind` says,
/// by the left dock's panel.
proof fn lemma_ex_marked_first(
    x: PanelFacts,
    y: PanelFacts,
    z: PanelFacts,
    n: PanelFacts,
    kind: OpenedAs,
)
    ensures
        described(example_marked(x, y, z, n, kind)).info.contains_key(panel_id(0)),
        described(example_marked(x, y, z, n, kind)).info[panel_id(0)].opened_by == Some(
            (panel_id(3), kind),
        ),
{
    let mk = example_marked(x, y, z, n, kind);
    let q0 = panel_id(0);
    let q3 = panel_id(3);
    assert(q0.spec_raw() == 0);
    assert(q3.spec_raw() == 3);
    let by = PanelRef { region: Region::Left, index: 0 };
    assert(panel_region_of(mk, 0) is Centre);
    match kind {
        OpenedAs::Preview => {
            assert(mk.centre.panels[0].preview_of == Some(by)
                && mk.centre.panels[0].thread_of is None);
        },
        OpenedAs::Thread => {
            assert(mk.centre.panels[0].thread_of == Some(by));
        },
    }
    assert(panel_of(mk, by) == q3);
    assert(described(mk).info.contains_key(q0));
}

/// An arrangement that is another one renumbered has a mark of a kind only
/// where that one has a mark of the kind.
proof fn lemma_renumbered_mark(a: LayoutModel, b: LayoutModel, q: PanelId) -> (p: PanelId)
    requires
        same_up_to_renumbering(a, b),
        b.info.contains_key(q),
        b.info[q].opened_by is Some,
    ensures
        a.info.contains_key(p),
        a.info[p].opened_by is Some,
        a.info[p].opened_by.unwrap().1 == b.info[q].opened_by.unwrap().1,
{
    let k = choose|k: Renumbering| #[trigger] renumbers(a, k) && b == renumber(a, k);
    let p = (k.panel_back)(q);
    assert(a.info.contains_key(p));
    assert(b.info[q].opened_by == renumber_mark(a.info[p].opened_by, k));
    p
}

/// The example is not the example marked as a preview, up to a
/// renumbering.
proof fn lemma_ex_mark_is_kept(x: PanelFacts, y: PanelFacts, z: PanelFacts, n: PanelFacts)
    ensures
        !same_up_to_renumbering(
            described(example(x, y, z, n, 3000, 7000, false, true, false)),
            described(example_marked(x, y, z, n, OpenedAs::Preview)),
        ),
{
    let a = example(x, y, z, n, 3000, 7000, false, true, false);
    let mp = example_marked(x, y, z, n, OpenedAs::Preview);
    let q0 = panel_id(0);
    lemma_ex_entries(x, y, z, n);
    lemma_ex_marked_first(x, y, z, n, OpenedAs::Preview);
    if same_up_to_renumbering(described(a), described(mp)) {
        let p = lemma_renumbered_mark(described(a), described(mp), q0);
        lemma_ex_marks(a, p, false);
    }
}

/// The example marked as a preview is not the example marked as a thread,
/// up to a renumbering.
proof fn lemma_ex_mark_kind_is_kept(x: PanelFacts, y: PanelFacts, z: PanelFacts, n: PanelFacts)
    ensures
        !same_up_to_renumbering(
            described(example_marked(x, y, z, n, OpenedAs::Preview)),
            described(example_marked(x, y, z, n, OpenedAs::Thread)),
        ),
{
    let mp = example_marked(x, y, z, n, OpenedAs::Preview);
    let mt = example_marked(x, y, z, n, OpenedAs::Thread);
    let q0 = panel_id(0);
    lemma_ex_entries(x, y, z, n);
    lemma_ex_marked_first(x, y, z, n, OpenedAs::Preview);
    lemma_ex_marked_first(x, y, z, n, OpenedAs::Thread);
    if same_up_to_renumbering(described(mp), described(mt)) {
        let p = lemma_renumbered_mark(described(mp), described(mt), q0);
        lemma_ex_marks(mp, p, true);
    }
}

/// No entry of the example gives a mark, and the only mark of the example
/// marked as a preview is a preview mark.
proof fn lemma_ex_entries(x: PanelFacts, y: PanelFacts, z: PanelFacts, n: PanelFacts)
    ensures
        ({
            let a = example(x, y, z, n, 3000, 7000, false, true, false);
            forall|r: Region, i: int|
                0 <= i < region_desc(a, r).panels.len() ==> (#[trigger] region_desc(
                    a,
                    r,
                ).panels[i]).thread_of is None && region_desc(a, r).panels[i].preview_of is None
        }),
        ({
            let mp = example_marked(x, y, z, n, OpenedAs::Preview);
            forall|r: Region, i: int|
                0 <= i < region_desc(mp, r).panels.len() ==> (#[trigger] region_desc(
                    mp,
                    r,
                ).panels[i]).thread_of is None
        }),
{
    let a = example(x, y, z, n, 3000, 7000, false, true, false);
    let mp = example_marked(x, y, z, n, OpenedAs::Preview);
    assert forall|r: Region, i: int| 0 <= i < region_desc(a, r).panels.len() implies (
    #[trigger] region_desc(a, r).panels[i]).thread_of is None && region_desc(
        a,
        r,
    ).panels[i].preview_of is None by {
        match r {
            Region::Centre => {
                assert(i == 0 || i == 1 || i == 2);
            },
            Region::Left => {
                assert(i == 0);
            },
            _ => {},
        }
    }
    assert forall|r: Region, i: int| 0 <= i < region_desc(mp, r).panels.len() implies (
    #[trigger] region_desc(mp, r).panels[i]).thread_of is None by {
        match r {
            Region::Centre => {
                assert(i == 0 || i == 1 || i == 2);
                if i > 0 {
                    assert(mp.centre.panels[i] == a.centre.panels[i]);
                }
            },
            Region::Left => {
                assert(i == 0);
            },
            _ => {},
        }
    }
}

/// The panels of a description none of whose entries gives a thread mark
/// carry no thread mark; with `previews` unset, no mark at all.
proof fn lemma_ex_marks(d: LayoutSpec, q: PanelId, previews: bool)
    requires
        described(d).info.contains_key(q),
        forall|r: Region, i: int|
            0 <= i < region_desc(d, r).panels.len() ==> (#[trigger] region_desc(
                d,
                r,
            ).panels[i]).thread_of is None && (!previews ==> region_desc(
                d,
                r,
            ).panels[i].preview_of is None),
    ensures
        match described(d).info[q].opened_by {
            None => true,
            Some((_, kind)) => previews && kind is Preview,
        },
{
    let j = q.spec_raw() as int;
    let x = panel_region_of(d, j);
    let i = j - panel_base(d, x);
    assert(0 <= i < region_desc(d, x).panels.len());
    assert(region_desc(d, x).panels[i].thread_of is None);
}

/// LT-54, for the caller: what `from_nested` makes of a workspace's
/// description is the workspace's arrangement without its zoom, up to a
/// renumbering of its nodes and panels: each preview is the preview of the
/// same navigation panel, each thread panel the thread panel of the same
/// timeline (D110), and the panel counter is one past its panels (LT-12).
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
        same_up_to_renumbering(unzoomed(w.now), l.now),
        l.now.zoomed is None,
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
    let s = choose|s: LayoutModel| #[trigger]
        saved(l, s) && same_up_to_renumbering(s, described(d));
    let k = choose|k: Renumbering| #[trigger] renumbers(s, k) && described(d) == renumber(s, k);
    assert forall|x: Region, i: int| 0 <= i < region_desc(d, x).panels.len() implies !shaped_out(
        (#[trigger] region_desc(d, x).panels[i]).facts,
    ) && {
        let f = region_desc(d, x).panels[i].facts;
        ||| f == start_facts(w.start)
        ||| exists|p: PanelId| #[trigger]
            w.now.info.contains_key(p) && !shaped_out(w.now.info[p].facts) && w.now.info[p].facts
                == f
    } by {
        let f = region_desc(d, x).panels[i].facts;
        lemma_entry_is_a_panel(s, d, k, x, i);
        let q = (k.panel_back)(panel_id(panel_base(d, x) + i));
        assert(l.now.info.contains_key(q) && l.now.info[q].facts == f);
        if w.now.info.contains_key(q) {
            assert(!shaped_out(w.now.info[q].facts));
            assert(w.now.info[q].facts == f);
        } else {
            assert(f == start_facts(w.start));
        }
    }
}

/// What the renumbered arrangement holds for a node of the old one.
proof fn lemma_renumber_node(e: LayoutModel, k: Renumbering, n: NodeId)
    requires
        renumbers(e, k),
        e.nodes.contains_key(n),
    ensures
        renumber(e, k).nodes.contains_key((k.node)(n)),
        renumber(e, k).nodes[(k.node)(n)] == renumber_node(e.nodes[n], k),
        renumber(e, k).is_group((k.node)(n)) == e.is_group(n),
        renumber(e, k).is_split((k.node)(n)) == e.is_split(n),
        renumber(e, k).is_collapsed((k.node)(n)) == e.is_collapsed(n),
{
}

/// What the renumbered arrangement holds for a panel of the old one.
proof fn lemma_renumber_panel(e: LayoutModel, k: Renumbering, p: PanelId)
    requires
        renumbers(e, k),
        e.info.contains_key(p),
    ensures
        renumber(e, k).info.contains_key((k.panel)(p)),
        renumber(e, k).info[(k.panel)(p)] == (PanelInfoModel {
            facts: e.info[p].facts,
            opened_by: renumber_mark(e.info[p].opened_by, k),
            group: (k.node)(e.info[p].group),
        }),
{
}

/// A renumbering keeps WF-1 to WF-7 and WF-14 for the trees.
proof fn lemma_renumber_tree(e: LayoutModel, k: Renumbering)
    requires
        e.core(),
        renumbers(e, k),
    ensures
        renumber(e, k).tree_wf(),
{
    let m2 = renumber(e, k);
    let f = k.node;
    let inv = k.node_back;
    e.lemma_roots();
    assert forall|r: Region| #[trigger] m2.roots.contains_key(r) implies m2.nodes.contains_key(
        m2.roots[r],
    ) && m2.nodes[m2.roots[r]].parent is None && m2.nodes[m2.roots[r]].region == r by {
        lemma_renumber_node(e, k, e.roots[r]);
    }
    assert forall|x: NodeId| #[trigger] m2.nodes.contains_key(x) implies m2.node_wf(x) by {
        let n = inv(x);
        e.lemma_node(n);
        lemma_renumber_node(e, k, n);
        let nd = e.nodes[n];
        match nd.parent {
            None => {},
            Some(p) => {
                lemma_renumber_node(e, k, p);
                let i = choose|i: int| 0 <= i < e.children(p).len() && e.children(p)[i] == n;
                assert(m2.children(f(p))[i] == f(n));
            },
        }
        match nd.kind {
            KindModel::Split { axis, children, weights } => {
                let c2 = m2.children(x);
                assert(c2.len() == children.len());
                assert forall|i: int| 0 <= i < c2.len() implies m2.nodes.contains_key(
                    #[trigger] c2[i],
                ) && m2.nodes[c2[i]].parent == Some(x) by {
                    e.lemma_child(n, i);
                    lemma_renumber_node(e, k, children[i]);
                    assert(c2[i] == f(children[i]));
                }
                assert forall|i: int, j: int|
                    0 <= i < c2.len() && 0 <= j < c2.len() && i != j implies c2[i] != c2[j] by {
                    e.lemma_child(n, i);
                    e.lemma_child(n, j);
                    assert(c2[i] == f(children[i]));
                    assert(c2[j] == f(children[j]));
                    assert(inv(f(children[i])) == children[i]);
                    assert(inv(f(children[j])) == children[j]);
                }
                let i0 = choose|i: int|
                    0 <= i < children.len() && !e.is_collapsed(#[trigger] children[i]);
                e.lemma_child(n, i0);
                lemma_renumber_node(e, k, children[i0]);
                assert(c2[i0] == f(children[i0]));
                assert(!m2.is_collapsed(c2[i0]));
            },
            KindModel::TabGroup { panels, active, collapsed } => {
                let t2 = m2.tabs(x);
                assert(t2.len() == panels.len());
                assert forall|i: int| 0 <= i < t2.len() implies m2.info.contains_key(
                    #[trigger] t2[i],
                ) && m2.info[t2[i]].group == x by {
                    e.lemma_tab(n, i);
                    lemma_renumber_panel(e, k, panels[i]);
                    assert(t2[i] == (k.panel)(panels[i]));
                }
                assert forall|i: int, j: int|
                    0 <= i < t2.len() && 0 <= j < t2.len() && i != j implies t2[i] != t2[j] by {
                    e.lemma_tab(n, i);
                    e.lemma_tab(n, j);
                    assert(t2[i] == (k.panel)(panels[i]));
                    assert(t2[j] == (k.panel)(panels[j]));
                    assert((k.panel_back)((k.panel)(panels[i])) == panels[i]);
                    assert((k.panel_back)((k.panel)(panels[j])) == panels[j]);
                }
            },
        }
    }
    reveal(LayoutModel::tree_wf);
}

/// A renumbering keeps WF-7, WF-10 and WF-12 for the panel records.
proof fn lemma_renumber_panels(e: LayoutModel, k: Renumbering)
    requires
        e.core(),
        e.marks_wf(),
        renumbers(e, k),
    ensures
        renumber(e, k).panels_core(),
        renumber(e, k).marks_unique(),
        renumber(e, k).marks_wf(),
{
    let m2 = renumber(e, k);
    reveal(LayoutModel::marks_wf);
    assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies m2.panel_core(q) by {
        let p = (k.panel_back)(q);
        e.lemma_panel(p);
        let g = e.info[p].group;
        lemma_renumber_node(e, k, g);
        let i = choose|i: int| 0 <= i < e.tabs(g).len() && e.tabs(g)[i] == p;
        assert(m2.tabs((k.node)(g))[i] == q);
    }
    reveal(LayoutModel::panels_core);
    assert(m2.marks_unique()) by {
        reveal(LayoutModel::marks_unique);
        assert forall|q1: PanelId, q2: PanelId|
            #![trigger m2.info[q1], m2.info[q2]]
            m2.info.contains_key(q1) && m2.info.contains_key(q2) && m2.info[q1].opened_by is Some
                && m2.info[q1].opened_by == m2.info[q2].opened_by implies q1 == q2 by {
            let p1 = (k.panel_back)(q1);
            let p2 = (k.panel_back)(q2);
            assert(e.mark_ok(p1));
            assert(e.mark_ok(p2));
            let o1 = e.info[p1].opened_by.unwrap().0;
            let o2 = e.info[p2].opened_by.unwrap().0;
            assert((k.panel_back)((k.panel)(o1)) == o1);
            assert((k.panel_back)((k.panel)(o2)) == o2);
            assert(e.info[p1].opened_by == e.info[p2].opened_by);
            assert(e.info[p1] == e.info[p1] && e.info[p2] == e.info[p2]);
        }
    }
    assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies m2.mark_ok(q) by {
        let p = (k.panel_back)(q);
        assert(e.mark_ok(p));
        if e.info[p].opened_by is Some {
            lemma_renumber_panel(e, k, e.info[p].opened_by.unwrap().0);
        }
    }
}

/// A renumbering keeps WF-11 and WF-16 for the links.
proof fn lemma_renumber_links(e: LayoutModel, k: Renumbering)
    requires
        e.core(),
        e.links_wf(),
        renumbers(e, k),
    ensures
        renumber(e, k).links_wf(),
        target_unique(renumber(e, k).links),
        filter_acyclic(renumber(e, k).links),
{
    lemma_renumber_link_ok(e, k);
    lemma_renumber_target(e, k);
    lemma_renumber_acyclic(e, k);
}

/// A renumbering keeps WF-11 and WF-16 for each link.
proof fn lemma_renumber_link_ok(e: LayoutModel, k: Renumbering)
    requires
        e.core(),
        e.links_wf(),
        renumbers(e, k),
    ensures
        renumber(e, k).links_wf(),
{
    let m2 = renumber(e, k);
    let tk = turned(k);
    lemma_links_ok(e);
    assert forall|l: Link| #[trigger] m2.links.contains(l) implies m2.link_ok(l) by {
        let l0 = renumber_link(l, tk);
        assert(e.link_ok(l0));
        match l0 {
            Link::Target { from, to } => {
                e.lemma_panel(from);
                lemma_renumber_panel(e, k, from);
                lemma_renumber_node(e, k, to);
                lemma_renumber_node(e, k, e.info[from].group);
                assert((k.node_back)((k.node)(to)) == to);
                assert((k.node_back)((k.node)(e.info[from].group)) == e.info[from].group);
            },
            Link::Filter { from, to } => {
                lemma_renumber_panel(e, k, from);
                lemma_renumber_panel(e, k, to);
                assert((k.panel_back)((k.panel)(to)) == to);
                assert((k.panel_back)((k.panel)(from)) == from);
            },
        }
    }
    assert(m2.links_wf()) by {
        reveal(LayoutModel::links_wf);
    }
}

/// A renumbering keeps WF-11's target links unique.
proof fn lemma_renumber_target(e: LayoutModel, k: Renumbering)
    requires
        e.core(),
        renumbers(e, k),
    ensures
        target_unique(renumber(e, k).links),
{
    let m2 = renumber(e, k);
    let tk = turned(k);
    assert(target_unique(m2.links)) by {
        reveal(target_unique);
        assert forall|p: PanelId, t1: NodeId, t2: NodeId|
            #![trigger m2.links.contains(Link::Target { from: p, to: t1 }), m2.links.contains(Link::Target { from: p, to: t2 })]
            m2.links.contains(Link::Target { from: p, to: t1 }) && m2.links.contains(
                Link::Target { from: p, to: t2 },
            ) implies t1 == t2 by {
            let a = renumber_link(Link::Target { from: p, to: t1 }, tk);
            let b = renumber_link(Link::Target { from: p, to: t2 }, tk);
            assert(e.links.contains(a));
            assert(e.links.contains(b));
            assert((k.node_back)(t1) == (k.node_back)(t2));
            assert(renumber_link(a, k) == Link::Target { from: p, to: t1 });
            assert(renumber_link(b, k) == Link::Target { from: p, to: t2 });
        }
    }
}

/// A renumbering keeps WF-11's filter links free of cycles.
proof fn lemma_renumber_acyclic(e: LayoutModel, k: Renumbering)
    requires
        e.core(),
        renumbers(e, k),
    ensures
        filter_acyclic(renumber(e, k).links),
{
    // `renumber` is read through `lemma_renumbered_filter` alone, which
    // keeps this proof's context small (the second mutation pass found it
    // over the resource limit in runs that changed this file).
    hide(renumber);
    let m2 = renumber(e, k);
    assert(filter_acyclic(m2.links)) by {
        reveal(filter_acyclic);
        assert forall|path: Seq<PanelId>| #[trigger]
            filter_path(m2.links, path) implies path.first() != path.last() by {
            let back = Seq::new(path.len(), |i: int| (k.panel_back)(path[i]));
            assert forall|i: int|
                #![trigger back[i]]
                0 <= i < back.len() - 1 implies e.links.contains(
                Link::Filter { from: back[i], to: back[i + 1] },
            ) by {
                assert(m2.links.contains(Link::Filter { from: path[i], to: path[i + 1] }));
                lemma_renumbered_filter(e, k, path[i], path[i + 1]);
            }
            assert(filter_path(e.links, back));
            assert(back.first() != back.last());
        }
    }
}

/// A filter link of a renumbered arrangement is a filter link of the
/// arrangement, its ends named the way back.
proof fn lemma_renumbered_filter(e: LayoutModel, k: Renumbering, a: PanelId, b: PanelId)
    requires
        renumber(e, k).links.contains(Link::Filter { from: a, to: b }),
    ensures
        e.links.contains(Link::Filter { from: (k.panel_back)(a), to: (k.panel_back)(b) }),
{
    assert(renumber_link(Link::Filter { from: a, to: b }, turned(k)) == Link::Filter {
        from: (k.panel_back)(a),
        to: (k.panel_back)(b),
    });
}

/// A renumbering keeps WF-8, WF-13 and WF-15: focus, zoom, the focus
/// history and the docks.
proof fn lemma_renumber_focus(e: LayoutModel, k: Renumbering)
    requires
        e.core(),
        e.focus_wf(),
        renumbers(e, k),
    ensures
        renumber(e, k).focus_wf(),
        renumber(e, k).docks_wf(),
{
    let m2 = renumber(e, k);
    lemma_renumber_node(e, k, e.focus);
    assert forall|i: int| 0 <= i < m2.mru.len() implies m2.is_group(#[trigger] m2.mru[i]) by {
        assert(e.is_group(e.mru[i]));
        lemma_renumber_node(e, k, e.mru[i]);
    }
    assert forall|i: int, j: int|
        0 <= i < m2.mru.len() && 0 <= j < m2.mru.len() && i != j implies m2.mru[i] != m2.mru[j] by {
        assert(e.is_group(e.mru[i]));
        assert(e.is_group(e.mru[j]));
        assert((k.node_back)((k.node)(e.mru[i])) == e.mru[i]);
        assert((k.node_back)((k.node)(e.mru[j])) == e.mru[j]);
    }
}

/// LT-54: a well-formed arrangement stays well formed when its nodes and
/// its panels are renumbered apart.
proof fn lemma_renumber_wf(e: LayoutModel, k: Renumbering)
    requires
        e.wf(),
        renumbers(e, k),
    ensures
        renumber(e, k).wf(),
{
    lemma_renumber_tree(e, k);
    lemma_renumber_panels(e, k);
    lemma_renumber_links(e, k);
    lemma_renumber_focus(e, k);
}

/// LT-54: a renumbering, turned, takes the renumbered arrangement back.
proof fn lemma_renumber_back(e: LayoutModel, k: Renumbering)
    requires
        e.wf(),
        renumbers(e, k),
    ensures
        renumbers(renumber(e, k), turned(k)),
        renumber(renumber(e, k), turned(k)) == e,
{
    let m2 = renumber(e, k);
    let tk = turned(k);
    let e2 = renumber(m2, tk);
    assert(turned(tk) == k);
    e.lemma_roots();
    reveal(LayoutModel::marks_wf);
    lemma_links_ok(e);
    // Nodes.
    assert forall|y: NodeId| #[trigger] e2.nodes.contains_key(y) <==> e.nodes.contains_key(y) by {
        if e.nodes.contains_key(y) {
            lemma_renumber_node(e, k, y);
        }
    }
    assert forall|y: NodeId| #[trigger] e.nodes.contains_key(y) implies e2.nodes[y]
        == e.nodes[y] by {
        e.lemma_node(y);
        lemma_renumber_node(e, k, y);
        let nd = e.nodes[y];
        let back = renumber_node(renumber_node(nd, k), tk);
        match nd.parent {
            Some(p) => {
                assert((k.node_back)((k.node)(p)) == p);
            },
            None => {},
        }
        match nd.kind {
            KindModel::Split { axis, children, weights } => {
                assert forall|i: int| 0 <= i < children.len() implies (k.node_back)(
                    (k.node)(#[trigger] children[i]),
                ) == children[i] by {
                    e.lemma_child(y, i);
                }
                assert(back.kind->children =~= children);
            },
            KindModel::TabGroup { panels, active, collapsed } => {
                assert forall|i: int| 0 <= i < panels.len() implies (k.panel_back)(
                    (k.panel)(#[trigger] panels[i]),
                ) == panels[i] by {
                    e.lemma_tab(y, i);
                }
                assert(back.kind->panels =~= panels);
            },
        }
        assert(back == nd);
    }
    assert(e2.nodes =~= e.nodes);
    // Roots.
    assert forall|r: Region| #[trigger] e.roots.contains_key(r) implies (k.node_back)(
        (k.node)(e.roots[r]),
    ) == e.roots[r] by {}
    assert(e2.roots =~= e.roots);
    // Panels.
    assert forall|q: PanelId| #[trigger] e2.info.contains_key(q) <==> e.info.contains_key(q) by {
        if e.info.contains_key(q) {
            lemma_renumber_panel(e, k, q);
        }
    }
    assert forall|q: PanelId| #[trigger] e.info.contains_key(q) implies e2.info[q] == e.info[q] by {
        lemma_renumber_panel(e, k, q);
        e.lemma_panel(q);
        assert((k.node_back)((k.node)(e.info[q].group)) == e.info[q].group);
        assert(e.mark_ok(q));
        if e.info[q].opened_by is Some {
            let o = e.info[q].opened_by.unwrap().0;
            assert((k.panel_back)((k.panel)(o)) == o);
        }
    }
    assert(e2.info =~= e.info);
    // Links.
    assert forall|l: Link| #[trigger] e2.links.contains(l) <==> e.links.contains(l) by {
        if e.links.contains(l) {
            assert(e.link_ok(l));
            match l {
                Link::Target { from, to } => {
                    assert((k.panel_back)((k.panel)(from)) == from);
                    assert((k.node_back)((k.node)(to)) == to);
                },
                Link::Filter { from, to } => {
                    assert((k.panel_back)((k.panel)(from)) == from);
                    assert((k.panel_back)((k.panel)(to)) == to);
                },
            }
            assert(renumber_link(renumber_link(l, k), tk) == l);
            assert(m2.links.contains(renumber_link(l, k)));
        }
        if e2.links.contains(l) {
            let x = renumber_link(l, k);
            assert(m2.links.contains(x));
            assert(renumber_link(x, tk) == l);
        }
    }
    assert(e2.links =~= e.links);
    // Focus, zoom and the focus history.
    assert(e.is_group(e.focus));
    assert forall|i: int| 0 <= i < e.mru.len() implies (k.node_back)((k.node)(#[trigger] e.mru[i]))
        == e.mru[i] by {
        assert(e.is_group(e.mru[i]));
    }
    assert(e2.mru =~= e.mru);
    assert(e2 == e);
}

/// A sequence without duplicates keeps none with a new element at its end.
proof fn lemma_push_no_dup<T>(s: Seq<T>, x: T)
    requires
        s.no_duplicates(),
        !s.contains(x),
    ensures
        s.push(x).no_duplicates(),
{
    let w = s.push(x);
    assert forall|i: int, j: int| 0 <= i < w.len() && 0 <= j < w.len() && i != j implies w[i]
        != w[j] by {
        if i == s.len() {
            assert(s[j] == w[j]);
        } else if j == s.len() {
            assert(s[i] == w[i]);
        } else {
            assert(s[i] == w[i] && s[j] == w[j]);
        }
    }
}

/// The element at index `i` of a sequence without duplicates is not among
/// the ones before it.
proof fn lemma_not_before<T>(s: Seq<T>, i: int)
    requires
        s.no_duplicates(),
        0 <= i < s.len(),
    ensures
        !s.take(i).contains(s[i]),
        s.contains(s[i]),
        s.take(i + 1) == s.take(i).push(s[i]),
        forall|x: T| #[trigger] s.take(i + 1).contains(x) <==> s.take(i).contains(x) || x == s[i],
{
    assert(s.take(i + 1) =~= s.take(i).push(s[i]));
    lemma_push_contains(s.take(i), s[i]);
    if s.take(i).contains(s[i]) {
        let j = choose|j: int| 0 <= j < i && s.take(i)[j] == s[i];
        assert(s[j] == s[i]);
    }
}

// ---------------------------------------------------------------------
// The body of `describe`: the tables a description numbers by.
// ---------------------------------------------------------------------
/// Each region's nodes and panels, in the order a description numbers
/// them.
struct Tables {
    nc: Vec<NodeId>,
    nl: Vec<NodeId>,
    nr: Vec<NodeId>,
    nb: Vec<NodeId>,
    pc: Vec<PanelId>,
    pl: Vec<PanelId>,
    pr: Vec<PanelId>,
    pb: Vec<PanelId>,
}

impl Tables {
    /// The nodes of region `r`.
    spec fn nodes_of(&self, r: Region) -> Seq<NodeId> {
        match r {
            Region::Centre => self.nc@,
            Region::Left => self.nl@,
            Region::Right => self.nr@,
            Region::Bottom => self.nb@,
        }
    }

    /// The panels of region `r`.
    spec fn panels_of(&self, r: Region) -> Seq<PanelId> {
        match r {
            Region::Centre => self.pc@,
            Region::Left => self.pl@,
            Region::Right => self.pr@,
            Region::Bottom => self.pb@,
        }
    }

    fn node_table(&self, r: Region) -> (v: &Vec<NodeId>)
        ensures
            v@ == self.nodes_of(r),
    {
        match r {
            Region::Centre => &self.nc,
            Region::Left => &self.nl,
            Region::Right => &self.nr,
            Region::Bottom => &self.nb,
        }
    }

    fn panel_table(&self, r: Region) -> (v: &Vec<PanelId>)
        ensures
            v@ == self.panels_of(r),
    {
        match r {
            Region::Centre => &self.pc,
            Region::Left => &self.pl,
            Region::Right => &self.pr,
            Region::Bottom => &self.pb,
        }
    }
}

/// The tables of region `r` list its nodes and its panels, each once.
spec fn region_tables_ok(t: Tables, s: LayoutModel, r: Region) -> bool {
    &&& t.nodes_of(r).no_duplicates()
    &&& t.panels_of(r).no_duplicates()
    &&& t.nodes_of(r).len() <= usize::MAX
    &&& t.panels_of(r).len() <= usize::MAX
    &&& forall|n: NodeId| #[trigger]
        t.nodes_of(r).contains(n) <==> s.nodes.contains_key(n) && s.nodes[n].region == r
    &&& forall|p: PanelId| #[trigger]
        t.panels_of(r).contains(p) <==> s.info.contains_key(p) && s.panel_region(p) == r
}

/// The tables of every region are right.
spec fn tables_ok(t: Tables, s: LayoutModel) -> bool {
    &&& region_tables_ok(t, s, Region::Centre)
    &&& region_tables_ok(t, s, Region::Left)
    &&& region_tables_ok(t, s, Region::Right)
    &&& region_tables_ok(t, s, Region::Bottom)
}

proof fn lemma_tables_at(t: Tables, s: LayoutModel, r: Region)
    requires
        tables_ok(t, s),
    ensures
        region_tables_ok(t, s, r),
{
}

/// The nodes of region `r`, in the order `all` lists them.
fn region_nodes(a: &Arena, all: &[NodeId], r: Region) -> (out: Vec<NodeId>)
    requires
        all@.no_duplicates(),
        forall|n: NodeId| all@.contains(n) <==> a@.nodes.contains_key(n),
    ensures
        out@.no_duplicates(),
        out@.len() <= usize::MAX,
        forall|n: NodeId| #[trigger]
            out@.contains(n) <==> a@.nodes.contains_key(n) && a@.nodes[n].region == r,
{
    let mut out: Vec<NodeId> = Vec::new();
    let mut i: usize = 0;
    while i < all.len()
        invariant
            i <= all@.len(),
            all@.no_duplicates(),
            forall|n: NodeId| all@.contains(n) <==> a@.nodes.contains_key(n),
            out@.no_duplicates(),
            forall|n: NodeId|
                out@.contains(n) <==> all@.take(i as int).contains(n) && a@.nodes[n].region == r,
        decreases all@.len() - i,
    {
        let x = all[i];
        proof {
            lemma_not_before(all@, i as int);
        }
        if a.region(x).same(r) {
            proof {
                lemma_push_no_dup(out@, x);
                lemma_push_contains(out@, x);
            }
            out.push(x);
        }
        i += 1;
    }
    proof {
        assert(all@.take(all@.len() as int) =~= all@);
    }
    let _len = out.len();
    out
}

/// The panels of region `r`, in the order `ids` lists them.
fn region_panels(a: &Arena, ids: &[PanelId], r: Region) -> (out: Vec<PanelId>)
    requires
        a.repr_ok(),
        a@.wf(),
        ids@.no_duplicates(),
        forall|p: PanelId| ids@.contains(p) <==> a@.info.contains_key(p),
    ensures
        out@.no_duplicates(),
        out@.len() <= usize::MAX,
        forall|p: PanelId| #[trigger]
            out@.contains(p) <==> a@.info.contains_key(p) && a@.panel_region(p) == r,
{
    let mut out: Vec<PanelId> = Vec::new();
    let mut i: usize = 0;
    while i < ids.len()
        invariant
            i <= ids@.len(),
            a.repr_ok(),
            a@.wf(),
            ids@.no_duplicates(),
            forall|p: PanelId| ids@.contains(p) <==> a@.info.contains_key(p),
            out@.no_duplicates(),
            forall|p: PanelId|
                out@.contains(p) <==> ids@.take(i as int).contains(p) && a@.panel_region(p) == r,
        decreases ids@.len() - i,
    {
        let x = ids[i];
        proof {
            lemma_not_before(ids@, i as int);
            a@.lemma_panel(x);
        }
        let group = a.panel_group(x);
        if a.region(group).same(r) {
            proof {
                lemma_push_no_dup(out@, x);
                lemma_push_contains(out@, x);
            }
            out.push(x);
        }
        i += 1;
    }
    proof {
        assert(ids@.take(ids@.len() as int) =~= ids@);
    }
    let _len = out.len();
    out
}

/// The tables of `a`.
fn build_tables(a: &Arena) -> (t: Tables)
    requires
        a.repr_ok(),
        a@.wf(),
    ensures
        tables_ok(t, a@),
{
    let all = a.node_ids();
    let ids = a.panel_ids();
    Tables {
        nc: region_nodes(a, all.as_slice(), Region::Centre),
        nl: region_nodes(a, all.as_slice(), Region::Left),
        nr: region_nodes(a, all.as_slice(), Region::Right),
        nb: region_nodes(a, all.as_slice(), Region::Bottom),
        pc: region_panels(a, ids.as_slice(), Region::Centre),
        pl: region_panels(a, ids.as_slice(), Region::Left),
        pr: region_panels(a, ids.as_slice(), Region::Right),
        pb: region_panels(a, ids.as_slice(), Region::Bottom),
    }
}

/// The index of `n` in `v`.
fn find_node(v: &[NodeId], n: NodeId) -> (i: usize)
    requires
        v@.contains(n),
        v@.no_duplicates(),
    ensures
        i < v@.len(),
        v@[i as int] == n,
        i as int == v@.index_of(n),
{
    let mut i: usize = 0;
    while i < v.len()
        invariant
            i <= v@.len(),
            v@.contains(n),
            v@.no_duplicates(),
            forall|k: int| 0 <= k < i ==> v@[k] != n,
        decreases v@.len() - i,
    {
        if v[i].same(n) {
            proof {
                let j = v@.index_of(n);
                assert(0 <= j < v@.len() && v@[j] == n);
            }
            return i;
        }
        i += 1;
    }
    proof {
        let j = choose|j: int| 0 <= j < v@.len() && v@[j] == n;
        assert(v@[j] != n);
    }
    0
}

/// The index of `p` in `v`.
fn find_panel(v: &[PanelId], p: PanelId) -> (i: usize)
    requires
        v@.contains(p),
        v@.no_duplicates(),
    ensures
        i < v@.len(),
        v@[i as int] == p,
        i as int == v@.index_of(p),
{
    let mut i: usize = 0;
    while i < v.len()
        invariant
            i <= v@.len(),
            v@.contains(p),
            v@.no_duplicates(),
            forall|k: int| 0 <= k < i ==> v@[k] != p,
        decreases v@.len() - i,
    {
        if v[i].same(p) {
            proof {
                let j = v@.index_of(p);
                assert(0 <= j < v@.len() && v@[j] == p);
            }
            return i;
        }
        i += 1;
    }
    proof {
        let j = choose|j: int| 0 <= j < v@.len() && v@[j] == p;
        assert(v@[j] != p);
    }
    0
}

/// The index of node `n` in its region's table.
spec fn nidx(t: Tables, s: LayoutModel, n: NodeId) -> int {
    t.nodes_of(s.nodes[n].region).index_of(n)
}

/// The index of panel `p` in its region's table.
spec fn pidx(t: Tables, s: LayoutModel, p: PanelId) -> int {
    t.panels_of(s.panel_region(p)).index_of(p)
}

/// The reference a description gives node `n`.
spec fn nref(t: Tables, s: LayoutModel, n: NodeId) -> NodeRef {
    NodeRef { region: s.nodes[n].region, index: nidx(t, s, n) as usize }
}

/// The reference a description gives panel `p`.
spec fn pref(t: Tables, s: LayoutModel, p: PanelId) -> PanelRef {
    PanelRef { region: s.panel_region(p), index: pidx(t, s, p) as usize }
}

/// Where node `n` is in its region's table.
proof fn lemma_nidx(t: Tables, s: LayoutModel, n: NodeId)
    requires
        tables_ok(t, s),
        s.nodes.contains_key(n),
    ensures
        0 <= nidx(t, s, n) < t.nodes_of(s.nodes[n].region).len(),
        t.nodes_of(s.nodes[n].region)[nidx(t, s, n)] == n,
        nidx(t, s, n) as usize as int == nidx(t, s, n),
        forall|i: int|
            0 <= i < t.nodes_of(s.nodes[n].region).len() && t.nodes_of(s.nodes[n].region)[i] == n
                ==> i == nidx(t, s, n),
{
    let r = s.nodes[n].region;
    lemma_tables_at(t, s, r);
    assert(t.nodes_of(r).contains(n));
}

/// Where panel `p` is in its region's table.
proof fn lemma_pidx(t: Tables, s: LayoutModel, p: PanelId)
    requires
        tables_ok(t, s),
        s.info.contains_key(p),
    ensures
        0 <= pidx(t, s, p) < t.panels_of(s.panel_region(p)).len(),
        t.panels_of(s.panel_region(p))[pidx(t, s, p)] == p,
        pidx(t, s, p) as usize as int == pidx(t, s, p),
        forall|i: int|
            0 <= i < t.panels_of(s.panel_region(p)).len() && t.panels_of(s.panel_region(p))[i] == p
                ==> i == pidx(t, s, p),
{
    let r = s.panel_region(p);
    lemma_tables_at(t, s, r);
    assert(t.panels_of(r).contains(p));
}

fn node_ref_at(a: &Arena, t: &Tables, n: NodeId) -> (r: NodeRef)
    requires
        tables_ok(*t, a@),
        a@.nodes.contains_key(n),
    ensures
        r == nref(*t, a@, n),
{
    let reg = a.region(n);
    proof {
        lemma_tables_at(*t, a@, reg);
        assert(t.nodes_of(reg).contains(n));
    }
    let i = find_node(t.node_table(reg).as_slice(), n);
    NodeRef { region: reg, index: i }
}

fn panel_ref_at(a: &Arena, t: &Tables, p: PanelId) -> (r: PanelRef)
    requires
        a.repr_ok(),
        a@.wf(),
        tables_ok(*t, a@),
        a@.info.contains_key(p),
    ensures
        r == pref(*t, a@, p),
{
    proof {
        a@.lemma_panel(p);
    }
    let group = a.panel_group(p);
    let reg = a.region(group);
    proof {
        lemma_tables_at(*t, a@, reg);
        assert(t.panels_of(reg).contains(p));
    }
    let index = find_panel(t.panel_table(reg).as_slice(), p);
    PanelRef { region: reg, index }
}

// ---------------------------------------------------------------------
// The body of `describe`: writing the description.
// ---------------------------------------------------------------------
/// The description of node `n`.
spec fn node_spec(t: Tables, s: LayoutModel, n: NodeId) -> NodeSpec {
    let nd = s.nodes[n];
    let parent = match nd.parent {
        Some(p) => Some(nidx(t, s, p) as usize),
        None => None,
    };
    match nd.kind {
        KindModel::Split { axis, children, weights } => NodeSpec::Split {
            parent,
            depth: nd.depth as u8,
            axis,
            children: Seq::new(children.len(), |j: int| nidx(t, s, children[j]) as usize),
            weights,
        },
        KindModel::TabGroup { panels, active, collapsed } => NodeSpec::Tabs {
            parent,
            depth: nd.depth as u8,
            panels: Seq::new(panels.len(), |j: int| pidx(t, s, panels[j]) as usize),
            active: active as usize,
            collapsed,
        },
    }
}

/// A node's depth fits a `u8`, and a tab group's active index a `usize`.
spec fn node_fits(s: LayoutModel, n: NodeId) -> bool {
    &&& s.nodes[n].depth <= u8::MAX
    &&& s.is_group(n) ==> s.nodes[n].kind->active <= usize::MAX
}

/// The description of panel `p`.
spec fn panel_spec(t: Tables, s: LayoutModel, p: PanelId) -> PanelDesc {
    PanelDesc {
        facts: s.info[p].facts,
        group: nidx(t, s, s.info[p].group) as usize,
        thread_of: match s.info[p].opened_by {
            Some((o, OpenedAs::Thread)) => Some(pref(t, s, o)),
            _ => None,
        },
        preview_of: match s.info[p].opened_by {
            Some((o, OpenedAs::Preview)) => Some(pref(t, s, o)),
            _ => None,
        },
    }
}

/// The description of link `l`.
spec fn link_spec(t: Tables, s: LayoutModel, l: Link) -> LinkDesc {
    match l {
        Link::Target { from, to } => LinkDesc::Target {
            from: pref(t, s, from),
            to: nref(t, s, to),
        },
        Link::Filter { from, to } => LinkDesc::Filter {
            from: pref(t, s, from),
            to: pref(t, s, to),
        },
    }
}

/// The description of region `r`.
spec fn region_spec(t: Tables, s: LayoutModel, r: Region) -> RegionSpec {
    RegionSpec {
        nodes: Seq::new(t.nodes_of(r).len(), |i: int| node_spec(t, s, t.nodes_of(r)[i])),
        root: if s.roots.contains_key(r) {
            Some(nidx(t, s, s.roots[r]) as usize)
        } else {
            None
        },
        panels: Seq::new(t.panels_of(r).len(), |i: int| panel_spec(t, s, t.panels_of(r)[i])),
        size: if r is Centre {
            0u32
        } else {
            s.dock_size[r] as u32
        },
        visibility: if r is Centre {
            Visibility::Shown
        } else {
            s.dock_visibility[r]
        },
    }
}

/// The description of the whole arrangement, its links as given.
spec fn desc_spec(t: Tables, s: LayoutModel, links: Seq<LinkDesc>) -> LayoutSpec {
    LayoutSpec {
        centre: region_spec(t, s, Region::Centre),
        left: region_spec(t, s, Region::Left),
        right: region_spec(t, s, Region::Right),
        bottom: region_spec(t, s, Region::Bottom),
        links,
        focus: nref(t, s, s.focus),
        mru: Some(Seq::new(s.mru.len(), |i: int| nref(t, s, s.mru[i]))),
    }
}

fn write_node(a: &Arena, t: &Tables, n: NodeId) -> (out: NodeDesc)
    requires
        a.repr_ok(),
        a@.wf(),
        tables_ok(*t, a@),
        a@.nodes.contains_key(n),
    ensures
        out@ == node_spec(*t, a@, n),
        node_fits(a@, n),
{
    proof {
        a@.lemma_node(n);
    }
    let mut parent = None;
    if let Some(up) = a.parent(n) {
        parent = Some(node_ref_at(a, t, up).index);
    }
    let depth = a.depth(n);
    if a.is_group(n) {
        let tabs = a.tabs(n);
        let mut idx: Vec<usize> = Vec::new();
        let mut j: usize = 0;
        while j < tabs.len()
            invariant
                j <= tabs@.len(),
                a.repr_ok(),
                a@.wf(),
                tables_ok(*t, a@),
                a@.is_group(n),
                tabs@ == a@.tabs(n),
                idx@.len() == j,
                forall|k: int| 0 <= k < j ==> #[trigger] idx@[k] == pidx(*t, a@, tabs@[k]) as usize,
            decreases tabs@.len() - j,
        {
            proof {
                a@.lemma_tab(n, j as int);
            }
            let pr = panel_ref_at(a, t, tabs[j]);
            idx.push(pr.index);
            j += 1;
        }
        let active = a.active(n);
        let collapsed = a.is_collapsed(n);
        proof {
            assert(idx@ =~= Seq::new(tabs@.len(), |k: int| pidx(*t, a@, tabs@[k]) as usize));
        }
        NodeDesc::Tabs { parent, depth, panels: idx, active, collapsed }
    } else {
        let ch = a.children(n);
        let mut idx: Vec<usize> = Vec::new();
        let mut j: usize = 0;
        while j < ch.len()
            invariant
                j <= ch@.len(),
                a.repr_ok(),
                a@.wf(),
                tables_ok(*t, a@),
                a@.is_split(n),
                a@.node_wf(n),
                ch@ == a@.children(n),
                idx@.len() == j,
                forall|k: int| 0 <= k < j ==> #[trigger] idx@[k] == nidx(*t, a@, ch@[k]) as usize,
            decreases ch@.len() - j,
        {
            let nr = node_ref_at(a, t, ch[j]);
            idx.push(nr.index);
            j += 1;
        }
        let axis = a.axis(n);
        let weights = a.weights(n);
        proof {
            assert(idx@ =~= Seq::new(ch@.len(), |k: int| nidx(*t, a@, ch@[k]) as usize));
        }
        NodeDesc::Split { parent, depth, axis, children: idx, weights }
    }
}

fn write_panel(a: &Arena, t: &Tables, p: PanelId) -> (out: PanelDesc)
    requires
        a.repr_ok(),
        a@.wf(),
        tables_ok(*t, a@),
        a@.info.contains_key(p),
    ensures
        out == panel_spec(*t, a@, p),
{
    proof {
        a@.lemma_panel(p);
        reveal(LayoutModel::marks_wf);
        assert(a@.mark_ok(p));
    }
    let facts = a.panel_facts(p);
    let home = a.panel_group(p);
    let group = node_ref_at(a, t, home).index;
    let mark = a.panel_mark(p);
    let thread_of = match mark {
        Some((timeline, OpenedAs::Thread)) => Some(panel_ref_at(a, t, timeline)),
        _ => None,
    };
    let preview_of = match mark {
        Some((opener, OpenedAs::Preview)) => Some(panel_ref_at(a, t, opener)),
        _ => None,
    };
    PanelDesc { facts, group, thread_of, preview_of }
}

fn write_region(a: &Arena, t: &Tables, r: Region) -> (out: RegionDesc)
    requires
        a.repr_ok(),
        a@.wf(),
        tables_ok(*t, a@),
    ensures
        out@ == region_spec(*t, a@, r),
        forall|i: int| 0 <= i < t.nodes_of(r).len() ==> node_fits(a@, #[trigger] t.nodes_of(r)[i]),
        r !is Centre ==> a@.dock_size[r] <= u32::MAX,
{
    proof {
        lemma_tables_at(*t, a@, r);
    }
    let nv = t.node_table(r);
    let mut nodes: Vec<NodeDesc> = Vec::new();
    let mut i: usize = 0;
    while i < nv.len()
        invariant
            i <= nv@.len(),
            a.repr_ok(),
            a@.wf(),
            tables_ok(*t, a@),
            region_tables_ok(*t, a@, r),
            nv@ == t.nodes_of(r),
            nodes@.len() == i,
            forall|k: int| 0 <= k < i ==> (#[trigger] nodes@[k])@ == node_spec(*t, a@, nv@[k]),
            forall|k: int| 0 <= k < i ==> node_fits(a@, #[trigger] nv@[k]),
        decreases nv@.len() - i,
    {
        proof {
            assert(nv@.contains(nv@[i as int]));
        }
        let nd = write_node(a, t, nv[i]);
        nodes.push(nd);
        i += 1;
    }
    let pv = t.panel_table(r);
    let mut panels: Vec<PanelDesc> = Vec::new();
    let mut i: usize = 0;
    while i < pv.len()
        invariant
            i <= pv@.len(),
            a.repr_ok(),
            a@.wf(),
            tables_ok(*t, a@),
            region_tables_ok(*t, a@, r),
            pv@ == t.panels_of(r),
            panels@.len() == i,
            forall|k: int| 0 <= k < i ==> #[trigger] panels@[k] == panel_spec(*t, a@, pv@[k]),
        decreases pv@.len() - i,
    {
        proof {
            assert(pv@.contains(pv@[i as int]));
        }
        let pd = write_panel(a, t, pv[i]);
        panels.push(pd);
        i += 1;
    }
    let root = match a.root(r) {
        Some(top) => {
            proof {
                a@.lemma_roots();
            }
            Some(node_ref_at(a, t, top).index)
        },
        None => None,
    };
    let (size, visibility) = match r {
        Region::Centre => (0u32, Visibility::Shown),
        _ => (a.dock_size(r), a.dock_visibility(r)),
    };
    let out = RegionDesc { nodes, root, panels, size, visibility };
    proof {
        assert(out@.nodes =~= region_spec(*t, a@, r).nodes);
        assert(out@.panels =~= region_spec(*t, a@, r).panels);
    }
    out
}

fn write_link(a: &Arena, t: &Tables, l: Link) -> (out: LinkDesc)
    requires
        a.repr_ok(),
        a@.wf(),
        tables_ok(*t, a@),
        a@.link_ok(l),
    ensures
        out == link_spec(*t, a@, l),
{
    match l {
        Link::Target { from, to } => LinkDesc::Target {
            from: panel_ref_at(a, t, from),
            to: node_ref_at(a, t, to),
        },
        Link::Filter { from, to } => LinkDesc::Filter {
            from: panel_ref_at(a, t, from),
            to: panel_ref_at(a, t, to),
        },
    }
}

fn panel_ref_same(x: PanelRef, y: PanelRef) -> (r: bool)
    ensures
        r == (x == y),
{
    x.region.same(y.region) && x.index == y.index
}

fn link_desc_same(x: LinkDesc, y: LinkDesc) -> (r: bool)
    ensures
        r == (x == y),
{
    match (x, y) {
        (LinkDesc::Target { from: f1, to: t1 }, LinkDesc::Target { from: f2, to: t2 }) => {
            panel_ref_same(f1, f2) && t1.region.same(t2.region) && t1.index == t2.index
        },
        (LinkDesc::Filter { from: f1, to: t1 }, LinkDesc::Filter { from: f2, to: t2 }) => {
            panel_ref_same(f1, f2) && panel_ref_same(t1, t2)
        },
        _ => false,
    }
}

fn has_link(v: &[LinkDesc], x: LinkDesc) -> (r: bool)
    ensures
        r == v@.contains(x),
{
    let mut i: usize = 0;
    while i < v.len()
        invariant
            i <= v@.len(),
            forall|k: int| 0 <= k < i ==> v@[k] != x,
        decreases v@.len() - i,
    {
        if link_desc_same(v[i], x) {
            proof {
                assert(v@[i as int] == x);
            }
            return true;
        }
        i += 1;
    }
    false
}

fn write_links(a: &Arena, t: &Tables) -> (out: Vec<LinkDesc>)
    requires
        a.repr_ok(),
        a@.wf(),
        tables_ok(*t, a@),
    ensures
        out@.no_duplicates(),
        forall|desc: LinkDesc|
            out@.contains(desc) <==> exists|l: Link| #[trigger]
                a@.links.contains(l) && link_spec(*t, a@, l) == desc,
{
    let ls = a.links();
    proof {
        lemma_links_ok(a@);
    }
    let mut out: Vec<LinkDesc> = Vec::new();
    let mut i: usize = 0;
    while i < ls.len()
        invariant
            i <= ls@.len(),
            a.repr_ok(),
            a@.wf(),
            tables_ok(*t, a@),
            a@.links == seq_set(ls@),
            forall|l: Link| #[trigger] a@.links.contains(l) ==> a@.link_ok(l),
            out@.no_duplicates(),
            forall|desc: LinkDesc|
                out@.contains(desc) <==> exists|k: int|
                    0 <= k < i && link_spec(*t, a@, #[trigger] ls@[k]) == desc,
        decreases ls@.len() - i,
    {
        let l = ls[i];
        proof {
            assert(ls@.contains(l));
            assert(a@.links.contains(l));
        }
        let desc = write_link(a, t, l);
        let ghost before = out@;
        if !has_link(out.as_slice(), desc) {
            proof {
                lemma_push_no_dup(out@, desc);
            }
            out.push(desc);
        }
        proof {
            lemma_push_contains(before, desc);
            assert forall|y: LinkDesc|
                out@.contains(y) <==> exists|k: int|
                    0 <= k < i + 1 && link_spec(*t, a@, #[trigger] ls@[k]) == y by {
                if out@.contains(y) && !before.contains(y) {
                    assert(link_spec(*t, a@, ls@[i as int]) == y);
                }
                if exists|k: int| 0 <= k < i + 1 && link_spec(*t, a@, #[trigger] ls@[k]) == y {
                    let k = choose|k: int|
                        0 <= k < i + 1 && link_spec(*t, a@, #[trigger] ls@[k]) == y;
                    if k < i {
                        assert(before.contains(y));
                    }
                }
            }
        }
        i += 1;
    }
    proof {
        assert forall|desc: LinkDesc|
            out@.contains(desc) <==> exists|l: Link| #[trigger]
                a@.links.contains(l) && link_spec(*t, a@, l) == desc by {
            if out@.contains(desc) {
                let k = choose|k: int|
                    0 <= k < ls@.len() && link_spec(*t, a@, #[trigger] ls@[k]) == desc;
                assert(ls@.contains(ls@[k]));
                assert(a@.links.contains(ls@[k]));
            }
            if exists|l: Link| #[trigger] a@.links.contains(l) && link_spec(*t, a@, l) == desc {
                let l = choose|l: Link| #[trigger]
                    a@.links.contains(l) && link_spec(*t, a@, l) == desc;
                assert(ls@.contains(l));
                let k = choose|k: int| 0 <= k < ls@.len() && ls@[k] == l;
                assert(link_spec(*t, a@, ls@[k]) == desc);
            }
        }
    }
    out
}

fn write_mru(a: &Arena, t: &Tables) -> (out: Vec<NodeRef>)
    requires
        a.repr_ok(),
        a@.wf(),
        tables_ok(*t, a@),
    ensures
        out@ == Seq::new(a@.mru.len(), |i: int| nref(*t, a@, a@.mru[i])),
{
    let mru = a.mru();
    let mut out: Vec<NodeRef> = Vec::new();
    let mut i: usize = 0;
    while i < mru.len()
        invariant
            i <= mru@.len(),
            a.repr_ok(),
            a@.wf(),
            tables_ok(*t, a@),
            mru@ == a@.mru,
            out@.len() == i,
            forall|k: int| 0 <= k < i ==> #[trigger] out@[k] == nref(*t, a@, mru@[k]),
        decreases mru@.len() - i,
    {
        proof {
            assert(a@.is_group(a@.mru[i as int]));
        }
        let x = node_ref_at(a, t, mru[i]);
        out.push(x);
        i += 1;
    }
    proof {
        assert(out@ =~= Seq::new(a@.mru.len(), |i: int| nref(*t, a@, a@.mru[i])));
    }
    out
}

// ---------------------------------------------------------------------
// The body of `describe`: the description means the saved arrangement,
// renumbered by place in the tables (LT-54).
// ---------------------------------------------------------------------
/// Every node of the tables, in table order.
spec fn all_nodes(t: Tables) -> Seq<NodeId> {
    t.nc@ + t.nl@ + t.nr@ + t.nb@
}

/// Every panel of the tables, in table order.
spec fn all_panels(t: Tables) -> Seq<PanelId> {
    t.pc@ + t.pl@ + t.pr@ + t.pb@
}

/// The place in [`all_nodes`] of region `r`'s first node.
spec fn nbase(t: Tables, r: Region) -> int {
    match r {
        Region::Centre => 0,
        Region::Left => t.nc@.len() as int,
        Region::Right => (t.nc@.len() + t.nl@.len()) as int,
        Region::Bottom => (t.nc@.len() + t.nl@.len() + t.nr@.len()) as int,
    }
}

/// The place in [`all_panels`] of region `r`'s first panel.
spec fn pbase(t: Tables, r: Region) -> int {
    match r {
        Region::Centre => 0,
        Region::Left => t.pc@.len() as int,
        Region::Right => (t.pc@.len() + t.pl@.len()) as int,
        Region::Bottom => (t.pc@.len() + t.pl@.len() + t.pr@.len()) as int,
    }
}

/// The region whose table holds place `k` of [`all_nodes`].
spec fn nrgn(t: Tables, k: int) -> Region {
    if k < nbase(t, Region::Left) {
        Region::Centre
    } else if k < nbase(t, Region::Right) {
        Region::Left
    } else if k < nbase(t, Region::Bottom) {
        Region::Right
    } else {
        Region::Bottom
    }
}

/// The region whose table holds place `k` of [`all_panels`].
spec fn prgn(t: Tables, k: int) -> Region {
    if k < pbase(t, Region::Left) {
        Region::Centre
    } else if k < pbase(t, Region::Right) {
        Region::Left
    } else if k < pbase(t, Region::Bottom) {
        Region::Right
    } else {
        Region::Bottom
    }
}

/// The renumbering a description makes: each node and panel by its place
/// in the tables.
spec fn renum(t: Tables, s: LayoutModel) -> Renumbering {
    Renumbering {
        node: |n: NodeId| node_id(nbase(t, s.nodes[n].region) + nidx(t, s, n)),
        node_back: |x: NodeId| all_nodes(t)[x.spec_index() as int],
        panel: |p: PanelId| panel_id(pbase(t, s.panel_region(p)) + pidx(t, s, p)),
        panel_back: |q: PanelId| all_panels(t)[q.spec_raw() as int],
    }
}

/// Place `i` of region `r`'s node table in [`all_nodes`].
proof fn lemma_all_nodes_at(t: Tables, r: Region, i: int)
    requires
        0 <= i < t.nodes_of(r).len(),
    ensures
        0 <= nbase(t, r) + i < all_nodes(t).len(),
        all_nodes(t)[nbase(t, r) + i] == t.nodes_of(r)[i],
        nrgn(t, nbase(t, r) + i) == r,
{
    let ab = t.nc@ + t.nl@;
    let abc = ab + t.nr@;
    assert(all_nodes(t) == abc + t.nb@);
    match r {
        Region::Centre => {
            assert(ab[i] == t.nc@[i]);
            assert(abc[i] == ab[i]);
        },
        Region::Left => {
            let k = nbase(t, r) + i;
            assert(ab[k] == t.nl@[i]);
            assert(abc[k] == ab[k]);
        },
        Region::Right => {
            let k = nbase(t, r) + i;
            assert(abc[k] == t.nr@[i]);
        },
        Region::Bottom => {},
    }
}

/// Place `k` of [`all_nodes`] in its region's node table.
proof fn lemma_all_nodes_where(t: Tables, k: int)
    requires
        0 <= k < all_nodes(t).len(),
    ensures
        nbase(t, nrgn(t, k)) <= k < nbase(t, nrgn(t, k)) + t.nodes_of(nrgn(t, k)).len(),
        all_nodes(t)[k] == t.nodes_of(nrgn(t, k))[k - nbase(t, nrgn(t, k))],
{
    let r = nrgn(t, k);
    lemma_all_nodes_at(t, r, k - nbase(t, r));
}

/// Place `i` of region `r`'s panel table in [`all_panels`].
proof fn lemma_all_panels_at(t: Tables, r: Region, i: int)
    requires
        0 <= i < t.panels_of(r).len(),
    ensures
        0 <= pbase(t, r) + i < all_panels(t).len(),
        all_panels(t)[pbase(t, r) + i] == t.panels_of(r)[i],
        prgn(t, pbase(t, r) + i) == r,
{
    let ab = t.pc@ + t.pl@;
    let abc = ab + t.pr@;
    assert(all_panels(t) == abc + t.pb@);
    match r {
        Region::Centre => {
            assert(ab[i] == t.pc@[i]);
            assert(abc[i] == ab[i]);
        },
        Region::Left => {
            let k = pbase(t, r) + i;
            assert(ab[k] == t.pl@[i]);
            assert(abc[k] == ab[k]);
        },
        Region::Right => {
            let k = pbase(t, r) + i;
            assert(abc[k] == t.pr@[i]);
        },
        Region::Bottom => {},
    }
}

/// Place `k` of [`all_panels`] in its region's panel table.
proof fn lemma_all_panels_where(t: Tables, k: int)
    requires
        0 <= k < all_panels(t).len(),
    ensures
        pbase(t, prgn(t, k)) <= k < pbase(t, prgn(t, k)) + t.panels_of(prgn(t, k)).len(),
        all_panels(t)[k] == t.panels_of(prgn(t, k))[k - pbase(t, prgn(t, k))],
{
    let r = prgn(t, k);
    lemma_all_panels_at(t, r, k - pbase(t, r));
}

/// Where node `n` goes, and that the way back brings it home.
proof fn lemma_node_num(t: Tables, s: LayoutModel, n: NodeId)
    requires
        tables_ok(t, s),
        all_nodes(t).len() <= u32::MAX,
        s.nodes.contains_key(n),
    ensures
        0 <= nbase(t, s.nodes[n].region) + nidx(t, s, n) < all_nodes(t).len(),
        all_nodes(t)[nbase(t, s.nodes[n].region) + nidx(t, s, n)] == n,
        (renum(t, s).node)(n) == node_id(nbase(t, s.nodes[n].region) + nidx(t, s, n)),
        (renum(t, s).node)(n).spec_index() as int == nbase(t, s.nodes[n].region) + nidx(t, s, n),
        (renum(t, s).node)(n).spec_generation() == 0,
        (renum(t, s).node_back)((renum(t, s).node)(n)) == n,
{
    lemma_nidx(t, s, n);
    lemma_all_nodes_at(t, s.nodes[n].region, nidx(t, s, n));
}

/// The node at place `k` of the tables, and where it goes.
proof fn lemma_node_back(t: Tables, s: LayoutModel, k: int)
    requires
        tables_ok(t, s),
        all_nodes(t).len() <= u32::MAX,
        0 <= k < all_nodes(t).len(),
    ensures
        s.nodes.contains_key(all_nodes(t)[k]),
        s.nodes[all_nodes(t)[k]].region == nrgn(t, k),
        nbase(t, nrgn(t, k)) + nidx(t, s, all_nodes(t)[k]) == k,
        (renum(t, s).node)(all_nodes(t)[k]) == node_id(k),
{
    lemma_all_nodes_where(t, k);
    let r = nrgn(t, k);
    let x = all_nodes(t)[k];
    lemma_tables_at(t, s, r);
    assert(t.nodes_of(r).contains(x));
    lemma_nidx(t, s, x);
}

/// Where panel `p` goes, and that the way back brings it home.
proof fn lemma_panel_num(t: Tables, s: LayoutModel, p: PanelId)
    requires
        tables_ok(t, s),
        all_panels(t).len() < u64::MAX,
        s.info.contains_key(p),
    ensures
        0 <= pbase(t, s.panel_region(p)) + pidx(t, s, p) < all_panels(t).len(),
        all_panels(t)[pbase(t, s.panel_region(p)) + pidx(t, s, p)] == p,
        (renum(t, s).panel)(p) == panel_id(pbase(t, s.panel_region(p)) + pidx(t, s, p)),
        (renum(t, s).panel)(p).spec_raw() as int == pbase(t, s.panel_region(p)) + pidx(t, s, p),
        (renum(t, s).panel_back)((renum(t, s).panel)(p)) == p,
{
    lemma_pidx(t, s, p);
    lemma_all_panels_at(t, s.panel_region(p), pidx(t, s, p));
}

/// The panel at place `k` of the tables, and where it goes.
proof fn lemma_panel_back(t: Tables, s: LayoutModel, k: int)
    requires
        tables_ok(t, s),
        all_panels(t).len() < u64::MAX,
        0 <= k < all_panels(t).len(),
    ensures
        s.info.contains_key(all_panels(t)[k]),
        s.panel_region(all_panels(t)[k]) == prgn(t, k),
        pbase(t, prgn(t, k)) + pidx(t, s, all_panels(t)[k]) == k,
        (renum(t, s).panel)(all_panels(t)[k]) == panel_id(k),
{
    lemma_all_panels_where(t, k);
    let r = prgn(t, k);
    let x = all_panels(t)[k];
    lemma_tables_at(t, s, r);
    assert(t.panels_of(r).contains(x));
    lemma_pidx(t, s, x);
}

/// The tables list each node of `s` once.
proof fn lemma_all_nodes_ok(t: Tables, s: LayoutModel)
    requires
        tables_ok(t, s),
    ensures
        all_nodes(t).no_duplicates(),
        forall|i: int|
            0 <= i < all_nodes(t).len() ==> s.nodes.contains_key(#[trigger] all_nodes(t)[i]),
{
    let v = all_nodes(t);
    assert forall|i: int| 0 <= i < v.len() implies s.nodes.contains_key(#[trigger] v[i])
        && s.nodes[v[i]].region == nrgn(t, i) by {
        lemma_all_nodes_where(t, i);
        lemma_tables_at(t, s, nrgn(t, i));
        assert(t.nodes_of(nrgn(t, i)).contains(v[i]));
    }
    assert forall|i: int, j: int| 0 <= i < v.len() && 0 <= j < v.len() && i != j implies v[i]
        != v[j] by {
        lemma_all_nodes_where(t, i);
        lemma_all_nodes_where(t, j);
        if v[i] == v[j] {
            let r = nrgn(t, i);
            assert(nrgn(t, j) == r);
            lemma_tables_at(t, s, r);
            assert(t.nodes_of(r)[i - nbase(t, r)] == t.nodes_of(r)[j - nbase(t, r)]);
        }
    }
}

/// The tables list each panel of `s` once.
proof fn lemma_all_panels_ok(t: Tables, s: LayoutModel)
    requires
        tables_ok(t, s),
    ensures
        all_panels(t).no_duplicates(),
        forall|i: int|
            0 <= i < all_panels(t).len() ==> s.info.contains_key(#[trigger] all_panels(t)[i]),
{
    let v = all_panels(t);
    assert forall|i: int| 0 <= i < v.len() implies s.info.contains_key(#[trigger] v[i])
        && s.panel_region(v[i]) == prgn(t, i) by {
        lemma_all_panels_where(t, i);
        lemma_tables_at(t, s, prgn(t, i));
        assert(t.panels_of(prgn(t, i)).contains(v[i]));
    }
    assert forall|i: int, j: int| 0 <= i < v.len() && 0 <= j < v.len() && i != j implies v[i]
        != v[j] by {
        lemma_all_panels_where(t, i);
        lemma_all_panels_where(t, j);
        if v[i] == v[j] {
            let r = prgn(t, i);
            assert(prgn(t, j) == r);
            lemma_tables_at(t, s, r);
            assert(t.panels_of(r)[i - pbase(t, r)] == t.panels_of(r)[j - pbase(t, r)]);
        }
    }
}

/// Panels, none twice, whose counter values are below `bound` are at most
/// `bound`; fewer when one such value is missing.
proof fn lemma_raws_fit(ps: Seq<PanelId>, bound: int, hole: Option<PanelId>)
    requires
        0 <= bound,
        ps.no_duplicates(),
        forall|i: int| 0 <= i < ps.len() ==> ((#[trigger] ps[i]).spec_raw() as int) < bound,
        hole is Some ==> !ps.contains(hole.unwrap()) && (hole.unwrap().spec_raw() as int) < bound,
    ensures
        ps.len() <= bound,
        hole is Some ==> ps.len() < bound,
{
    let ints = ps.map_values(|p: PanelId| p.spec_raw() as int);
    assert forall|i: int, j: int|
        0 <= i < ints.len() && 0 <= j < ints.len() && i != j implies ints[i] != ints[j] by {
        if ints[i] == ints[j] {
            assert(ps[i].spec_raw() == ps[j].spec_raw());
            assert(ps[i] == ps[j]);
        }
    }
    ints.unique_seq_to_set();
    vstd::set_lib::lemma_int_range(0, bound);
    let range = vstd::set_lib::set_int_range(0, bound);
    if hole is Some {
        let h = hole.unwrap();
        let r2 = range.remove(h.spec_raw() as int);
        assert forall|x: int| #[trigger] ints.to_set().contains(x) implies r2.contains(x) by {
            let i = choose|i: int| 0 <= i < ints.len() && ints[i] == x;
            if x == h.spec_raw() as int {
                assert(ps[i].spec_raw() == h.spec_raw());
                assert(ps[i] == h);
                assert(ps.contains(h));
            }
        }
        vstd::set_lib::lemma_len_subset(ints.to_set(), r2);
        assert(range.contains(h.spec_raw() as int));
        assert(r2.len() == range.len() - 1);
    } else {
        assert forall|x: int| #[trigger] ints.to_set().contains(x) implies range.contains(x) by {
            let i = choose|i: int| 0 <= i < ints.len() && ints[i] == x;
        }
        vstd::set_lib::lemma_len_subset(ints.to_set(), range);
    }
}

/// What the writers need of the saved arrangement and its tables.
spec fn write_ok(t: Tables, s: LayoutModel) -> bool {
    &&& s.wf()
    &&& tables_ok(t, s)
    &&& all_nodes(t).len() <= u32::MAX
    &&& all_panels(t).len() < u64::MAX
    &&& forall|n: NodeId| #[trigger] s.nodes.contains_key(n) ==> node_fits(s, n)
    &&& forall|r: Region| #[trigger] s.dock_size.contains_key(r) <==> r !is Centre
    &&& forall|r: Region| #[trigger] s.dock_visibility.contains_key(r) <==> r !is Centre
    &&& forall|r: Region| r !is Centre ==> #[trigger] s.dock_size[r] <= u32::MAX
    &&& s.zoomed is None
}

/// The description's tables are the writers' tables, so it numbers as they
/// do.
proof fn lemma_desc_shape(t: Tables, s: LayoutModel, links: Seq<LinkDesc>)
    ensures
        forall|r: Region| #[trigger] region_desc(desc_spec(t, s, links), r) == region_spec(t, s, r),
        forall|r: Region| #[trigger] node_base(desc_spec(t, s, links), r) == nbase(t, r),
        forall|r: Region| #[trigger] panel_base(desc_spec(t, s, links), r) == pbase(t, r),
        node_count(desc_spec(t, s, links)) == all_nodes(t).len(),
        panel_count(desc_spec(t, s, links)) == all_panels(t).len(),
        forall|k: int| #[trigger] node_region(desc_spec(t, s, links), k) == nrgn(t, k),
        forall|k: int| #[trigger] panel_region_of(desc_spec(t, s, links), k) == prgn(t, k),
{
    let d = desc_spec(t, s, links);
    assert forall|r: Region| #[trigger] region_desc(d, r) == region_spec(t, s, r) by {}
    assert(d.centre.nodes.len() == t.nc@.len());
    assert(d.left.nodes.len() == t.nl@.len());
    assert(d.right.nodes.len() == t.nr@.len());
    assert(d.bottom.nodes.len() == t.nb@.len());
    assert(d.centre.panels.len() == t.pc@.len());
    assert(d.left.panels.len() == t.pl@.len());
    assert(d.right.panels.len() == t.pr@.len());
    assert(d.bottom.panels.len() == t.pb@.len());
}

/// A node's description, read back, is the node renumbered.
proof fn lemma_node_model(t: Tables, s: LayoutModel, n: NodeId)
    requires
        write_ok(t, s),
        s.nodes.contains_key(n),
    ensures
        node_model(
            node_spec(t, s, n),
            s.nodes[n].region,
            nbase(t, s.nodes[n].region),
            pbase(t, s.nodes[n].region),
        ) == renumber_node(s.nodes[n], renum(t, s)),
        node_refs_ok(
            node_spec(t, s, n),
            t.nodes_of(s.nodes[n].region).len() as int,
            t.panels_of(s.nodes[n].region).len() as int,
        ),
{
    let k = renum(t, s);
    let nd = s.nodes[n];
    let r = nd.region;
    let nb = nbase(t, r);
    let pb = pbase(t, r);
    s.lemma_node(n);
    assert(node_fits(s, n));
    if let Some(p) = nd.parent {
        lemma_nidx(t, s, p);
        lemma_node_num(t, s, p);
    }
    match nd.kind {
        KindModel::Split { axis, children, weights } => {
            let ix = Seq::new(children.len(), |j: int| nidx(t, s, children[j]) as usize);
            assert forall|j: int| 0 <= j < children.len() implies node_id(nb + ix[j]) == (k.node)(
                children[j],
            ) && ix[j] < t.nodes_of(r).len() by {
                s.lemma_child(n, j);
                lemma_nidx(t, s, children[j]);
            }
            assert(Seq::new(children.len(), |j: int| node_id(nb + ix[j])) =~= Seq::new(
                children.len(),
                |i: int| (k.node)(children[i]),
            ));
        },
        KindModel::TabGroup { panels, active, collapsed } => {
            let ix = Seq::new(panels.len(), |j: int| pidx(t, s, panels[j]) as usize);
            assert forall|j: int| 0 <= j < panels.len() implies panel_id(pb + ix[j]) == (k.panel)(
                panels[j],
            ) && ix[j] < t.panels_of(r).len() by {
                s.lemma_tab(n, j);
                lemma_pidx(t, s, panels[j]);
            }
            assert(Seq::new(panels.len(), |j: int| panel_id(pb + ix[j])) =~= Seq::new(
                panels.len(),
                |i: int| (k.panel)(panels[i]),
            ));
        },
    }
}

/// A panel's description, read back, is the panel's record renumbered.
proof fn lemma_panel_model(t: Tables, s: LayoutModel, links: Seq<LinkDesc>, p: PanelId)
    requires
        write_ok(t, s),
        s.info.contains_key(p),
    ensures
        panel_model(desc_spec(t, s, links), s.panel_region(p), panel_spec(t, s, p)) == (
        PanelInfoModel {
            facts: s.info[p].facts,
            opened_by: renumber_mark(s.info[p].opened_by, renum(t, s)),
            group: (renum(t, s).node)(s.info[p].group),
        }),
        panel_refs_ok(
            desc_spec(t, s, links),
            panel_spec(t, s, p),
            t.nodes_of(s.panel_region(p)).len() as int,
        ),
{
    let d = desc_spec(t, s, links);
    lemma_desc_shape(t, s, links);
    s.lemma_panel(p);
    lemma_nidx(t, s, s.info[p].group);
    reveal(LayoutModel::marks_wf);
    assert(s.mark_ok(p));
    if let Some((o, kind)) = s.info[p].opened_by {
        lemma_pidx(t, s, o);
        assert(region_desc(d, s.panel_region(o)) == region_spec(t, s, s.panel_region(o)));
    }
}

/// A link's description, read back, is the link renumbered, and the way
/// back brings it home.
proof fn lemma_link_of(t: Tables, s: LayoutModel, links: Seq<LinkDesc>, l: Link)
    requires
        write_ok(t, s),
        s.link_ok(l),
    ensures
        link_of(desc_spec(t, s, links), link_spec(t, s, l)) == renumber_link(l, renum(t, s)),
        renumber_link(renumber_link(l, renum(t, s)), turned(renum(t, s))) == l,
        link_refs_ok(desc_spec(t, s, links), link_spec(t, s, l)),
{
    let d = desc_spec(t, s, links);
    lemma_desc_shape(t, s, links);
    match l {
        Link::Target { from, to } => {
            lemma_panel_num(t, s, from);
            lemma_node_num(t, s, to);
            lemma_pidx(t, s, from);
            lemma_nidx(t, s, to);
            assert(region_desc(d, s.panel_region(from)) == region_spec(t, s, s.panel_region(from)));
            assert(region_desc(d, s.nodes[to].region) == region_spec(t, s, s.nodes[to].region));
        },
        Link::Filter { from, to } => {
            lemma_panel_num(t, s, from);
            lemma_panel_num(t, s, to);
            lemma_pidx(t, s, from);
            lemma_pidx(t, s, to);
            assert(region_desc(d, s.panel_region(from)) == region_spec(t, s, s.panel_region(from)));
            assert(region_desc(d, s.panel_region(to)) == region_spec(t, s, s.panel_region(to)));
        },
    }
}

/// The description's nodes are the saved nodes renumbered.
proof fn lemma_written_nodes(t: Tables, s: LayoutModel, links: Seq<LinkDesc>)
    requires
        write_ok(t, s),
    ensures
        described(desc_spec(t, s, links)).nodes == renumber(s, renum(t, s)).nodes,
{
    let d = desc_spec(t, s, links);
    let k = renum(t, s);
    let a = described(d);
    let e = renumber(s, k);
    lemma_desc_shape(t, s, links);
    assert forall|x: NodeId| #[trigger] a.nodes.contains_key(x) <==> e.nodes.contains_key(x) by {
        if a.nodes.contains_key(x) {
            let i = x.spec_index() as int;
            lemma_node_back(t, s, i);
            assert(x == node_id(i));
        }
        if e.nodes.contains_key(x) {
            lemma_node_num(t, s, (k.node_back)(x));
        }
    }
    assert forall|x: NodeId| #[trigger] e.nodes.contains_key(x) implies a.nodes[x]
        == e.nodes[x] by {
        let n = (k.node_back)(x);
        lemma_node_num(t, s, n);
        let r = s.nodes[n].region;
        let i = x.spec_index() as int;
        assert(i == nbase(t, r) + nidx(t, s, n));
        lemma_nidx(t, s, n);
        lemma_all_nodes_at(t, r, nidx(t, s, n));
        assert(node_region(d, i) == r);
        assert(region_desc(d, r).nodes[nidx(t, s, n)] == node_spec(t, s, n));
        lemma_node_model(t, s, n);
    }
    assert(a.nodes =~= e.nodes);
}

/// The description's panels are the saved panels renumbered.
proof fn lemma_written_info(t: Tables, s: LayoutModel, links: Seq<LinkDesc>)
    requires
        write_ok(t, s),
    ensures
        described(desc_spec(t, s, links)).info == renumber(s, renum(t, s)).info,
{
    let d = desc_spec(t, s, links);
    let k = renum(t, s);
    let a = described(d);
    let e = renumber(s, k);
    lemma_desc_shape(t, s, links);
    assert forall|q: PanelId| #[trigger] a.info.contains_key(q) <==> e.info.contains_key(q) by {
        if a.info.contains_key(q) {
            let i = q.spec_raw() as int;
            lemma_panel_back(t, s, i);
            assert(q == panel_id(i));
        }
        if e.info.contains_key(q) {
            lemma_panel_num(t, s, (k.panel_back)(q));
        }
    }
    assert forall|q: PanelId| #[trigger] e.info.contains_key(q) implies a.info[q] == e.info[q] by {
        let p = (k.panel_back)(q);
        lemma_panel_num(t, s, p);
        let r = s.panel_region(p);
        let i = q.spec_raw() as int;
        assert(i == pbase(t, r) + pidx(t, s, p));
        lemma_pidx(t, s, p);
        lemma_all_panels_at(t, r, pidx(t, s, p));
        assert(panel_region_of(d, i) == r);
        assert(region_desc(d, r).panels[pidx(t, s, p)] == panel_spec(t, s, p));
        lemma_panel_model(t, s, links, p);
    }
    assert(a.info =~= e.info);
}

/// The description's links are the saved links renumbered.
proof fn lemma_written_links(t: Tables, s: LayoutModel, links: Seq<LinkDesc>)
    requires
        write_ok(t, s),
        forall|x: LinkDesc|
            links.contains(x) <==> exists|l: Link| #[trigger]
                s.links.contains(l) && link_spec(t, s, l) == x,
    ensures
        described(desc_spec(t, s, links)).links == renumber(s, renum(t, s)).links,
        links_refs_ok(desc_spec(t, s, links)),
{
    let d = desc_spec(t, s, links);
    let k = renum(t, s);
    let a = described(d);
    let e = renumber(s, k);
    lemma_links_ok(s);
    assert forall|l: Link| #[trigger] a.links.contains(l) <==> e.links.contains(l) by {
        if a.links.contains(l) {
            let i = choose|i: int| 0 <= i < d.links.len() && link_of(d, #[trigger] d.links[i]) == l;
            assert(links.contains(links[i]));
            let l0 = choose|l0: Link| #[trigger]
                s.links.contains(l0) && link_spec(t, s, l0) == links[i];
            lemma_link_of(t, s, links, l0);
        }
        if e.links.contains(l) {
            let l0 = renumber_link(l, turned(k));
            lemma_link_of(t, s, links, l0);
            assert(links.contains(link_spec(t, s, l0)));
            let i = choose|i: int| 0 <= i < links.len() && links[i] == link_spec(t, s, l0);
            assert(link_of(d, d.links[i]) == l);
        }
    }
    assert(a.links =~= e.links);
    assert forall|i: int| 0 <= i < d.links.len() implies link_refs_ok(d, #[trigger] d.links[i]) by {
        assert(links.contains(links[i]));
        let l0 = choose|l0: Link| #[trigger]
            s.links.contains(l0) && link_spec(t, s, l0) == links[i];
        lemma_link_of(t, s, links, l0);
    }
}

/// The description's roots, docks, focus, zoom and history are the saved
/// ones renumbered.
proof fn lemma_written_rest(t: Tables, s: LayoutModel, links: Seq<LinkDesc>)
    requires
        write_ok(t, s),
    ensures
        described(desc_spec(t, s, links)).roots == renumber(s, renum(t, s)).roots,
        described(desc_spec(t, s, links)).dock_size == renumber(s, renum(t, s)).dock_size,
        described(desc_spec(t, s, links)).dock_visibility == renumber(
            s,
            renum(t, s),
        ).dock_visibility,
        described(desc_spec(t, s, links)).focus == renumber(s, renum(t, s)).focus,
        described(desc_spec(t, s, links)).zoomed == renumber(s, renum(t, s)).zoomed,
        described(desc_spec(t, s, links)).mru == renumber(s, renum(t, s)).mru,
        node_ref_ok(desc_spec(t, s, links), desc_spec(t, s, links).focus),
        mru_refs_ok(desc_spec(t, s, links)),
        forall|r: Region| #[trigger] root_ref_ok(desc_spec(t, s, links), r),
        desc_spec(t, s, links).centre.root is Some,
{
    let d = desc_spec(t, s, links);
    let k = renum(t, s);
    let a = described(d);
    let e = renumber(s, k);
    lemma_desc_shape(t, s, links);
    s.lemma_roots();
    assert forall|r: Region| s.roots.contains_key(r) implies #[trigger] desc_root(d, r) == (k.node)(
        s.roots[r],
    ) && root_ref_ok(d, r) by {
        lemma_nidx(t, s, s.roots[r]);
    }
    assert forall|r: Region| #[trigger] root_ref_ok(d, r) by {
        if s.roots.contains_key(r) {
            lemma_nidx(t, s, s.roots[r]);
        }
    }
    assert(a.roots =~= e.roots);
    assert(a.dock_size =~= e.dock_size);
    assert(a.dock_visibility =~= e.dock_visibility);
    lemma_nidx(t, s, s.focus);
    assert(region_desc(d, s.nodes[s.focus].region) == region_spec(t, s, s.nodes[s.focus].region));
    assert forall|i: int| 0 <= i < s.mru.len() implies node_of(d, nref(t, s, #[trigger] s.mru[i]))
        == (k.node)(s.mru[i]) && node_ref_ok(d, nref(t, s, s.mru[i])) by {
        assert(s.is_group(s.mru[i]));
        lemma_nidx(t, s, s.mru[i]);
        assert(region_desc(d, s.nodes[s.mru[i]].region) == region_spec(
            t,
            s,
            s.nodes[s.mru[i]].region,
        ));
    }
    assert(a.mru =~= e.mru);
}

/// Every index the description of region `r` holds is in range.
proof fn lemma_written_region_refs(t: Tables, s: LayoutModel, links: Seq<LinkDesc>, r: Region)
    requires
        write_ok(t, s),
    ensures
        nodes_refs_ok(desc_spec(t, s, links), r),
        panels_refs_ok(desc_spec(t, s, links), r),
{
    let d = desc_spec(t, s, links);
    lemma_desc_shape(t, s, links);
    lemma_tables_at(t, s, r);
    let x = region_desc(d, r);
    assert forall|i: int| 0 <= i < x.nodes.len() implies node_refs_ok(
        #[trigger] x.nodes[i],
        x.nodes.len() as int,
        x.panels.len() as int,
    ) by {
        let n = t.nodes_of(r)[i];
        assert(t.nodes_of(r).contains(n));
        lemma_node_model(t, s, n);
    }
    assert forall|i: int| 0 <= i < x.panels.len() implies panel_refs_ok(
        d,
        #[trigger] x.panels[i],
        x.nodes.len() as int,
    ) by {
        let p = t.panels_of(r)[i];
        assert(t.panels_of(r).contains(p));
        lemma_panel_model(t, s, links, p);
    }
}

/// LT-54 for what the writers write: the description is well indexed and
/// means the saved arrangement, renumbered by place in the tables.
proof fn lemma_written(t: Tables, s: LayoutModel, links: Seq<LinkDesc>)
    requires
        write_ok(t, s),
        forall|x: LinkDesc|
            links.contains(x) <==> exists|l: Link| #[trigger]
                s.links.contains(l) && link_spec(t, s, l) == x,
    ensures
        refs_ok(desc_spec(t, s, links)),
        renumbers(s, renum(t, s)),
        described(desc_spec(t, s, links)) == renumber(s, renum(t, s)),
{
    let d = desc_spec(t, s, links);
    let k = renum(t, s);
    lemma_desc_shape(t, s, links);
    lemma_written_nodes(t, s, links);
    lemma_written_info(t, s, links);
    lemma_written_links(t, s, links);
    lemma_written_rest(t, s, links);
    lemma_written_region_refs(t, s, links, Region::Centre);
    lemma_written_region_refs(t, s, links, Region::Left);
    lemma_written_region_refs(t, s, links, Region::Right);
    lemma_written_region_refs(t, s, links, Region::Bottom);
    assert(region_refs_ok(d, Region::Centre));
    assert(region_refs_ok(d, Region::Left));
    assert(region_refs_ok(d, Region::Right));
    assert(region_refs_ok(d, Region::Bottom));
    assert forall|n: NodeId| #[trigger] s.nodes.contains_key(n) implies (k.node_back)((k.node)(n))
        == n by {
        lemma_node_num(t, s, n);
    }
    assert forall|p: PanelId| #[trigger] s.info.contains_key(p) implies (k.panel_back)((k.panel)(p))
        == p by {
        lemma_panel_num(t, s, p);
    }
}

// ---------------------------------------------------------------------
// LT-54 in values: the example's renumbering, and why the variants have
// none.
// ---------------------------------------------------------------------
/// The example's renumbering of nodes: the split and the second group
/// change places.
spec fn ex_node(x: NodeId) -> NodeId {
    if x == node_id(0) {
        node_id(2)
    } else if x == node_id(2) {
        node_id(0)
    } else {
        x
    }
}

/// The example's renumbering of panels: `x`, `y` and `z` move on by one.
spec fn ex_panel(q: PanelId) -> PanelId {
    if q == panel_id(0) {
        panel_id(1)
    } else if q == panel_id(1) {
        panel_id(2)
    } else if q == panel_id(2) {
        panel_id(0)
    } else {
        q
    }
}

/// The way back from [`ex_panel`].
spec fn ex_panel_back(q: PanelId) -> PanelId {
    if q == panel_id(1) {
        panel_id(0)
    } else if q == panel_id(2) {
        panel_id(1)
    } else if q == panel_id(0) {
        panel_id(2)
    } else {
        q
    }
}

/// The renumbering that takes the example to its reordered description.
spec fn ex_renum() -> Renumbering {
    Renumbering {
        node: |x: NodeId| ex_node(x),
        node_back: |x: NodeId| ex_node(x),
        panel: |q: PanelId| ex_panel(q),
        panel_back: |q: PanelId| ex_panel_back(q),
    }
}

/// The first four loaded IDs are four, and a loaded ID below four is one
/// of them.
proof fn lemma_ex_ids()
    ensures
        node_id(0) != node_id(1),
        node_id(0) != node_id(2),
        node_id(0) != node_id(3),
        node_id(1) != node_id(2),
        node_id(1) != node_id(3),
        node_id(2) != node_id(3),
        panel_id(0) != panel_id(1),
        panel_id(0) != panel_id(2),
        panel_id(0) != panel_id(3),
        panel_id(1) != panel_id(2),
        panel_id(1) != panel_id(3),
        panel_id(2) != panel_id(3),
        forall|k: int| 0 <= k < 4 ==> (#[trigger] node_id(k)).spec_index() == k,
        forall|k: int| 0 <= k < 4 ==> (#[trigger] node_id(k)).spec_generation() == 0,
        forall|k: int| 0 <= k < 4 ==> (#[trigger] panel_id(k)).spec_raw() == k,
        forall|x: NodeId|
            x.spec_generation() == 0 && (x.spec_index() as int) < 4 ==> x == node_id(
                x.spec_index() as int,
            ),
        forall|q: PanelId| (q.spec_raw() as int) < 4 ==> q == panel_id(q.spec_raw() as int),
{
}

/// LT-54, the positive half: the example and its reordered description
/// are one arrangement up to [`ex_renum`].
proof fn lemma_ex_reordered(x: PanelFacts, y: PanelFacts, z: PanelFacts, n: PanelFacts)
    ensures
        same_up_to_renumbering(
            described(example(x, y, z, n, 3000, 7000, false, true, false)),
            described(example_reordered(x, y, z, n)),
        ),
{
    let d1 = example(x, y, z, n, 3000, 7000, false, true, false);
    let d2 = example_reordered(x, y, z, n);
    let e1 = described(d1);
    let e2 = described(d2);
    let k = ex_renum();
    let e = renumber(e1, k);
    lemma_ex_ids();
    let n0 = node_id(0);
    let n1 = node_id(1);
    let n2 = node_id(2);
    let n3 = node_id(3);
    let p0 = panel_id(0);
    let p1 = panel_id(1);
    let p2 = panel_id(2);
    let p3 = panel_id(3);
    assert(node_count(d1) == 4 && node_count(d2) == 4);
    assert(panel_count(d1) == 4 && panel_count(d2) == 4);
    assert(renumbers(e1, k));
    // The nodes.
    assert forall|a: NodeId| #[trigger] e2.nodes.contains_key(a) <==> e.nodes.contains_key(a) by {
        if e2.nodes.contains_key(a) || e1.nodes.contains_key(ex_node(a)) {
            assert(a == n0 || a == n1 || a == n2 || a == n3 || ex_node(a) == n0 || ex_node(a) == n1
                || ex_node(a) == n2 || ex_node(a) == n3);
        }
    }
    assert(e2.nodes[n0] == e.nodes[n0]) by {
        assert(e2.nodes[n0].kind->panels =~= seq![p2, p0]);
        assert(e.nodes[n0].kind->panels =~= seq![p2, p0]);
    }
    assert(e2.nodes[n1] == e.nodes[n1]) by {
        assert(e2.nodes[n1].kind->panels =~= seq![p1]);
        assert(e.nodes[n1].kind->panels =~= seq![p1]);
    }
    assert(e2.nodes[n2] == e.nodes[n2]) by {
        assert(e2.nodes[n2].kind->children =~= seq![n1, n0]);
        assert(e.nodes[n2].kind->children =~= seq![n1, n0]);
    }
    assert(e2.nodes[n3] == e.nodes[n3]) by {
        assert(e2.nodes[n3].kind->panels =~= seq![p3]);
        assert(e.nodes[n3].kind->panels =~= seq![p3]);
    }
    assert(e2.nodes =~= e.nodes);
    // The panels.
    assert forall|q: PanelId| #[trigger] e2.info.contains_key(q) <==> e.info.contains_key(q) by {
        if e2.info.contains_key(q) || e1.info.contains_key(ex_panel_back(q)) {
            assert(q == p0 || q == p1 || q == p2 || q == p3 || ex_panel_back(q) == p0
                || ex_panel_back(q) == p1 || ex_panel_back(q) == p2 || ex_panel_back(q) == p3);
        }
    }
    assert(e2.info[p0] == e.info[p0]);
    assert(e2.info[p1] == e.info[p1]);
    assert(e2.info[p2] == e.info[p2]);
    assert(e2.info[p3] == e.info[p3]);
    assert(e2.info =~= e.info);
    // The roots, the docks, focus and the history.
    assert(e2.roots =~= e.roots);
    assert(e2.dock_size =~= e.dock_size);
    assert(e2.dock_visibility =~= e.dock_visibility);
    assert(e2.mru =~= e.mru);
    // The link.
    let l1 = Link::Target { from: p3, to: n2 };
    let l2 = Link::Target { from: p3, to: n0 };
    assert(link_of(d1, d1.links[0]) == l1);
    assert(link_of(d2, d2.links[0]) == l2);
    assert forall|l: Link| #[trigger] e2.links.contains(l) <==> e.links.contains(l) by {
        if e2.links.contains(l) {
            let i = choose|i: int|
                0 <= i < d2.links.len() && link_of(d2, #[trigger] d2.links[i]) == l;
            assert(i == 0);
            assert(renumber_link(l, turned(k)) == l1);
            assert(e1.links.contains(l1));
        }
        if e.links.contains(l) {
            let l0 = renumber_link(l, turned(k));
            assert(e1.links.contains(l0));
            let i = choose|i: int|
                0 <= i < d1.links.len() && link_of(d1, #[trigger] d1.links[i]) == l0;
            assert(i == 0);
            assert(l0 == l1);
            assert(l == l2);
            assert(desc_has_link(d2, l));
        }
    }
    assert(e2.links =~= e.links);
    assert(e2 == e);
    assert(renumbers(e1, k) && e2 == renumber(e1, k));
}

/// The arrangement the example or one of its variants means, kept opaque
/// so the variants' proofs reason from [`lemma_ex_facts`] alone.
#[verifier::opaque]
spec fn ex_model(
    x: PanelFacts,
    y: PanelFacts,
    z: PanelFacts,
    n: PanelFacts,
    w0: u32,
    w1: u32,
    swap_tabs: bool,
    linked: bool,
    swap_history: bool,
) -> LayoutModel {
    described(example(x, y, z, n, w0, w1, swap_tabs, linked, swap_history))
}

/// The facts the four loaded panels of the example and its variants hold,
/// and the nodes of its centre.
proof fn lemma_ex_facts(
    x: PanelFacts,
    y: PanelFacts,
    z: PanelFacts,
    n: PanelFacts,
    w0: u32,
    w1: u32,
    swap_tabs: bool,
    linked: bool,
    swap_history: bool,
)
    ensures
        ({
            let e = ex_model(x, y, z, n, w0, w1, swap_tabs, linked, swap_history);
            &&& e.nodes.contains_key(node_id(0))
            &&& e.nodes.contains_key(node_id(1))
            &&& e.nodes.contains_key(node_id(2))
            &&& e.nodes.contains_key(node_id(3))
            &&& e.info.contains_key(panel_id(0))
            &&& e.info.contains_key(panel_id(1))
            &&& e.info.contains_key(panel_id(2))
            &&& e.info.contains_key(panel_id(3))
            &&& e.info[panel_id(0)].facts == x
            &&& e.info[panel_id(1)].facts == y
            &&& e.info[panel_id(2)].facts == z
            &&& e.info[panel_id(3)].facts == n
            &&& e.roots.contains_key(Region::Centre)
            &&& e.roots[Region::Centre] == node_id(0)
            &&& e.nodes[node_id(0)].kind is Split
            &&& e.nodes[node_id(1)].kind is TabGroup
            &&& e.nodes[node_id(2)].kind is TabGroup
            &&& e.nodes[node_id(0)].kind->weights == seq![w0, w1]
            &&& e.nodes[node_id(1)].kind->panels =~= seq![panel_id(0)]
            &&& e.nodes[node_id(2)].kind->panels =~= (if swap_tabs {
                seq![panel_id(2), panel_id(1)]
            } else {
                seq![panel_id(1), panel_id(2)]
            })
            &&& e.nodes[node_id(1)].region == Region::Centre
            &&& e.nodes[node_id(3)].region == Region::Left
            &&& e.focus == node_id(2)
            &&& e.mru =~= (if swap_history {
                seq![node_id(2), node_id(3), node_id(1)]
            } else {
                seq![node_id(2), node_id(1), node_id(3)]
            })
            &&& (linked ==> e.links.contains(Link::Target { from: panel_id(3), to: node_id(2) }))
            &&& (!linked ==> forall|l: Link| !(#[trigger] e.links.contains(l)))
        }),
{
    reveal(ex_model);
    lemma_ex_ids();
    let d = example(x, y, z, n, w0, w1, swap_tabs, linked, swap_history);
    if linked {
        assert(link_of(d, d.links[0]) == Link::Target { from: panel_id(3), to: node_id(2) });
    }
}

/// A renumbering of the example that keeps it whole sends each of its
/// nodes and panels to one whose way back is where it came from, and its
/// roots, focus and focus history to the new names of theirs. The
/// variants' proofs hide `renumber` and read it through this lemma alone,
/// which keeps their contexts small (the second mutation pass found them
/// over the resource limit in 23 of 29 runs that changed this file).
proof fn lemma_ex_back(e1: LayoutModel, k: Renumbering)
    requires
        renumbers(e1, k),
    ensures
        forall|a: NodeId| #[trigger]
            e1.nodes.contains_key(a) ==> (k.node_back)((k.node)(a)) == a && renumber(e1, k).nodes[(
            k.node)(a)] == renumber_node(e1.nodes[a], k),
        forall|q: PanelId| #[trigger]
            e1.info.contains_key(q) ==> (k.panel_back)((k.panel)(q)) == q && renumber(e1, k).info[(
            k.panel)(q)].facts == e1.info[q].facts,
        e1.roots.contains_key(Region::Centre) ==> renumber(e1, k).roots[Region::Centre] == (k.node)(
            e1.roots[Region::Centre],
        ),
        renumber(e1, k).focus == (k.node)(e1.focus),
        forall|i: int|
            0 <= i < e1.mru.len() ==> #[trigger] renumber(e1, k).mru[i] == (k.node)(e1.mru[i]),
{
}

/// LT-54, in values: with the weights exchanged, the root keeps its place
/// and its weights differ.
proof fn lemma_ex_weights(x: PanelFacts, y: PanelFacts, z: PanelFacts, n: PanelFacts)
    ensures
        !same_up_to_renumbering(
            ex_model(x, y, z, n, 3000, 7000, false, true, false),
            ex_model(x, y, z, n, 7000, 3000, false, true, false),
        ),
{
    hide(renumber);
    let e1 = ex_model(x, y, z, n, 3000, 7000, false, true, false);
    let ew = ex_model(x, y, z, n, 7000, 3000, false, true, false);
    if same_up_to_renumbering(e1, ew) {
        lemma_ex_ids();
        lemma_ex_facts(x, y, z, n, 3000, 7000, false, true, false);
        lemma_ex_facts(x, y, z, n, 7000, 3000, false, true, false);
        let n0 = node_id(0);
        let k = choose|k: Renumbering| #[trigger] renumbers(e1, k) && ew == renumber(e1, k);
        lemma_ex_back(e1, k);
        assert(ew.roots[Region::Centre] == (k.node)(e1.roots[Region::Centre]));
        assert((k.node)(n0) == n0);
        assert(ew.nodes[n0] == renumber_node(e1.nodes[n0], k));
        assert(ew.nodes[n0].kind->weights[0] != e1.nodes[n0].kind->weights[0]);
    }
}

/// LT-54, in values: with the tabs exchanged, the focused group keeps its
/// place, so its tabs name the panels of facts `y` and `z` the other way
/// round.
proof fn lemma_ex_tabs(x: PanelFacts, y: PanelFacts, z: PanelFacts, n: PanelFacts)
    requires
        y != z,
    ensures
        !same_up_to_renumbering(
            ex_model(x, y, z, n, 3000, 7000, false, true, false),
            ex_model(x, y, z, n, 3000, 7000, true, true, false),
        ),
{
    hide(renumber);
    let e1 = ex_model(x, y, z, n, 3000, 7000, false, true, false);
    let es = ex_model(x, y, z, n, 3000, 7000, true, true, false);
    if same_up_to_renumbering(e1, es) {
        lemma_ex_ids();
        lemma_ex_facts(x, y, z, n, 3000, 7000, false, true, false);
        lemma_ex_facts(x, y, z, n, 3000, 7000, true, true, false);
        let n2 = node_id(2);
        let p1 = panel_id(1);
        let p2 = panel_id(2);
        let k = choose|k: Renumbering| #[trigger] renumbers(e1, k) && es == renumber(e1, k);
        lemma_ex_back(e1, k);
        assert(es.focus == (k.node)(e1.focus));
        assert((k.node)(n2) == n2);
        assert(es.nodes[n2] == renumber_node(e1.nodes[n2], k));
        assert(es.nodes[n2].kind->panels[0] == (k.panel)(p1));
        assert((k.panel)(p1) == p2);
        assert(es.info[p2].facts == e1.info[p1].facts);
    }
}

/// LT-54, in values: without the link, the example's link has no image.
proof fn lemma_ex_link(x: PanelFacts, y: PanelFacts, z: PanelFacts, n: PanelFacts)
    ensures
        !same_up_to_renumbering(
            ex_model(x, y, z, n, 3000, 7000, false, true, false),
            ex_model(x, y, z, n, 3000, 7000, false, false, false),
        ),
{
    let e1 = ex_model(x, y, z, n, 3000, 7000, false, true, false);
    let el = ex_model(x, y, z, n, 3000, 7000, false, false, false);
    if same_up_to_renumbering(e1, el) {
        lemma_ex_ids();
        lemma_ex_facts(x, y, z, n, 3000, 7000, false, true, false);
        lemma_ex_facts(x, y, z, n, 3000, 7000, false, false, false);
        let k = choose|k: Renumbering| #[trigger] renumbers(e1, k) && el == renumber(e1, k);
        lemma_ex_back(e1, k);
        let l1 = Link::Target { from: panel_id(3), to: node_id(2) };
        let l = renumber_link(l1, k);
        assert(renumber_link(l, turned(k)) == l1);
        assert(renumber(e1, k).links.contains(l));
        assert(!el.links.contains(l));
    }
}

/// LT-54, in values: with the history reordered, the group second in it is
/// in the left dock, but the example's second is in the centre.
proof fn lemma_ex_history(x: PanelFacts, y: PanelFacts, z: PanelFacts, n: PanelFacts)
    ensures
        !same_up_to_renumbering(
            ex_model(x, y, z, n, 3000, 7000, false, true, false),
            ex_model(x, y, z, n, 3000, 7000, false, true, true),
        ),
{
    hide(renumber);
    let e1 = ex_model(x, y, z, n, 3000, 7000, false, true, false);
    let eh = ex_model(x, y, z, n, 3000, 7000, false, true, true);
    if same_up_to_renumbering(e1, eh) {
        lemma_ex_ids();
        lemma_ex_facts(x, y, z, n, 3000, 7000, false, true, false);
        lemma_ex_facts(x, y, z, n, 3000, 7000, false, true, true);
        let n1 = node_id(1);
        let n3 = node_id(3);
        let k = choose|k: Renumbering| #[trigger] renumbers(e1, k) && eh == renumber(e1, k);
        lemma_ex_back(e1, k);
        assert(eh.mru[1] == (k.node)(e1.mru[1]));
        assert((k.node)(n1) == n3);
        assert(eh.nodes[n3] == renumber_node(e1.nodes[n1], k));
        assert(eh.nodes[n3].region != e1.nodes[n1].region);
    }
}

/// LT-54, in values: with the facts exchanged, the first group keeps its
/// place, and its panel's facts differ.
proof fn lemma_ex_swapped_facts(x: PanelFacts, y: PanelFacts, z: PanelFacts, n: PanelFacts)
    requires
        x != y,
    ensures
        !same_up_to_renumbering(
            ex_model(x, y, z, n, 3000, 7000, false, true, false),
            ex_model(y, x, z, n, 3000, 7000, false, true, false),
        ),
{
    hide(renumber);
    let e1 = ex_model(x, y, z, n, 3000, 7000, false, true, false);
    let ef = ex_model(y, x, z, n, 3000, 7000, false, true, false);
    if same_up_to_renumbering(e1, ef) {
        lemma_ex_ids();
        lemma_ex_facts(x, y, z, n, 3000, 7000, false, true, false);
        lemma_ex_facts(y, x, z, n, 3000, 7000, false, true, false);
        let n1 = node_id(1);
        let p0 = panel_id(0);
        let k = choose|k: Renumbering| #[trigger] renumbers(e1, k) && ef == renumber(e1, k);
        lemma_ex_back(e1, k);
        assert(ef.mru[1] == (k.node)(e1.mru[1]));
        assert((k.node)(n1) == n1);
        assert(ef.nodes[n1] == renumber_node(e1.nodes[n1], k));
        assert(ef.nodes[n1].kind->panels[0] == (k.panel)(p0));
        assert((k.panel)(p0) == p0);
        assert(ef.info[p0].facts == e1.info[p0].facts);
    }
}

/// LT-54, in values: each variant of the example is outside its
/// renumbering class.
proof fn lemma_ex_variants(x: PanelFacts, y: PanelFacts, z: PanelFacts, n: PanelFacts)
    requires
        x != y,
        y != z,
    ensures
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
    lemma_ex_weights(x, y, z, n);
    lemma_ex_tabs(x, y, z, n);
    lemma_ex_link(x, y, z, n);
    lemma_ex_history(x, y, z, n);
    lemma_ex_swapped_facts(x, y, z, n);
    reveal(ex_model);
}

} // verus!
