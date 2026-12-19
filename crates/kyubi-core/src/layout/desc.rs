// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The plain-data description of a workspace that the loaders take (LT-12,
//! LT-37), and what arrangement a description means.
//!
//! The shell parses a session file, a saved layout or a preset into a
//! [`LayoutDesc`] and hands it to the core; every decision about it is the
//! core's. The description is the nested file form, flattened one region at
//! a time: each region has a table of its nodes and a table of its panels,
//! and everything refers to a node or a panel by its index in its region's
//! table. A node records its parent and its depth, and a panel its tab
//! group, as the shell met them while flattening; the core trusts none of
//! it and checks all of it.
//!
//! The specifications read a description through its view, [`LayoutSpec`].
//! [`described`] is the arrangement a description means, and [`refs_ok`]
//! says that its indices are in range. `from_nested` accepts a description
//! exactly when both hold and the arrangement is well formed.
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::*;
use super::{Axis, PanelFacts, Region, Visibility};
use vstd::prelude::*;

verus! {

/// A panel of a described workspace: its region, and its index in that
/// region's panel table.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PanelRef {
    /// The region whose table holds the panel.
    pub region: Region,
    /// The panel's index in [`RegionDesc::panels`].
    pub index: usize,
}

/// A node of a described workspace: its region, and its index in that
/// region's node table.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct NodeRef {
    /// The region whose table holds the node.
    pub region: Region,
    /// The node's index in [`RegionDesc::nodes`].
    pub index: usize,
}

/// A node of a described region's layout tree.
pub enum NodeDesc {
    /// A split.
    Split {
        /// The split that lists this node as a child, by index in the same
        /// table; none for the region's root.
        parent: Option<usize>,
        /// The number of steps from this node to the region's root.
        depth: u8,
        /// The axis the children lie along.
        axis: Axis,
        /// The children, by index in the same table, in order.
        children: Vec<usize>,
        /// One weight per child; they must sum to `WEIGHT_TOTAL`
        /// ([`super::normalize_weights`] scales a file's weights).
        weights: Vec<u32>,
    },
    /// A tab group.
    Tabs {
        /// The split that lists this node as a child; none for the root.
        parent: Option<usize>,
        /// The number of steps from this node to the region's root.
        depth: u8,
        /// The panels, by index in the region's panel table, in tab order.
        panels: Vec<usize>,
        /// The index of the active tab.
        active: usize,
        /// Whether the group is collapsed to a strip.
        collapsed: bool,
    },
}

/// A panel of a described region.
#[derive(Clone, Copy)]
pub struct PanelDesc {
    /// The panel's facts, with its context key as the shell interned it.
    pub facts: PanelFacts,
    /// The tab group that lists the panel, by index in the region's node
    /// table.
    pub group: usize,
    /// The timeline whose replaceable thread panel this is, if it is one.
    pub thread_of: Option<PanelRef>,
    /// The navigation panel whose preview this is, if it is one (D110): a
    /// save keeps a preview as a preview. A panel gives at most one of
    /// `thread_of` and `preview_of`.
    pub preview_of: Option<PanelRef>,
}

/// One region of a described workspace: the centre or a dock.
pub struct RegionDesc {
    /// The nodes of the region's layout tree.
    pub nodes: Vec<NodeDesc>,
    /// The root of the tree, by index in `nodes`; none for an empty dock.
    /// The centre must have one.
    pub root: Option<usize>,
    /// The region's panels.
    pub panels: Vec<PanelDesc>,
    /// A dock's size, in em or lines. Not read for the centre.
    pub size: u32,
    /// A dock's visibility. Not read for the centre.
    pub visibility: Visibility,
}

/// A link of a described workspace.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LinkDesc {
    /// `from` opens into tab group `to`.
    Target {
        /// The navigation panel or timeline.
        from: PanelRef,
        /// The tab group its opens land in.
        to: NodeRef,
    },
    /// `from`'s selection filters `to`'s contents.
    Filter {
        /// The driving navigation panel.
        from: PanelRef,
        /// The filtered panel.
        to: PanelRef,
    },
}

/// A workspace as plain data: what a session file, a saved layout or a
/// preset says.
pub struct LayoutDesc {
    /// The centre.
    pub centre: RegionDesc,
    /// The left dock.
    pub left: RegionDesc,
    /// The right dock.
    pub right: RegionDesc,
    /// The bottom dock.
    pub bottom: RegionDesc,
    /// The target and filter links.
    pub links: Vec<LinkDesc>,
    /// The focused tab group.
    pub focus: NodeRef,
    /// The focus history, most recent first, beginning with the focused
    /// group. When absent, the loader takes the focused group followed by
    /// each region's other groups in reading order, centre first.
    pub mru: Option<Vec<NodeRef>>,
}

/// A [`NodeDesc`] as a spec value.
pub ghost enum NodeSpec {
    /// A split.
    Split {
        /// The parent's index, if any.
        parent: Option<usize>,
        /// The depth.
        depth: u8,
        /// The axis.
        axis: Axis,
        /// The children's indices.
        children: Seq<usize>,
        /// The weights.
        weights: Seq<u32>,
    },
    /// A tab group.
    Tabs {
        /// The parent's index, if any.
        parent: Option<usize>,
        /// The depth.
        depth: u8,
        /// The panels' indices.
        panels: Seq<usize>,
        /// The active tab.
        active: usize,
        /// Whether the group is collapsed.
        collapsed: bool,
    },
}

/// A [`RegionDesc`] as a spec value.
pub ghost struct RegionSpec {
    /// The nodes.
    pub nodes: Seq<NodeSpec>,
    /// The root's index, if the region has a tree.
    pub root: Option<usize>,
    /// The panels.
    pub panels: Seq<PanelDesc>,
    /// The dock size.
    pub size: u32,
    /// The dock visibility.
    pub visibility: Visibility,
}

/// A [`LayoutDesc`] as a spec value.
pub ghost struct LayoutSpec {
    /// The centre.
    pub centre: RegionSpec,
    /// The left dock.
    pub left: RegionSpec,
    /// The right dock.
    pub right: RegionSpec,
    /// The bottom dock.
    pub bottom: RegionSpec,
    /// The links.
    pub links: Seq<LinkDesc>,
    /// The focused tab group.
    pub focus: NodeRef,
    /// The focus history, if one is given.
    pub mru: Option<Seq<NodeRef>>,
}

impl View for NodeDesc {
    type V = NodeSpec;

    open spec fn view(&self) -> NodeSpec {
        match *self {
            NodeDesc::Split { parent, depth, axis, children, weights } => NodeSpec::Split {
                parent,
                depth,
                axis,
                children: children@,
                weights: weights@,
            },
            NodeDesc::Tabs { parent, depth, panels, active, collapsed } => NodeSpec::Tabs {
                parent,
                depth,
                panels: panels@,
                active,
                collapsed,
            },
        }
    }
}

impl View for RegionDesc {
    type V = RegionSpec;

    open spec fn view(&self) -> RegionSpec {
        RegionSpec {
            nodes: Seq::new(self.nodes@.len(), |i: int| self.nodes@[i]@),
            root: self.root,
            panels: self.panels@,
            size: self.size,
            visibility: self.visibility,
        }
    }
}

impl View for LayoutDesc {
    type V = LayoutSpec;

    open spec fn view(&self) -> LayoutSpec {
        LayoutSpec {
            centre: self.centre@,
            left: self.left@,
            right: self.right@,
            bottom: self.bottom@,
            links: self.links@,
            focus: self.focus,
            mru: match self.mru {
                Some(v) => Some(v@),
                None => None,
            },
        }
    }
}

/// The description of region `r`.
pub open spec fn region_desc(d: LayoutSpec, r: Region) -> RegionSpec {
    match r {
        Region::Centre => d.centre,
        Region::Left => d.left,
        Region::Right => d.right,
        Region::Bottom => d.bottom,
    }
}

/// The number of nodes in the tables of the regions before `r`: the arena
/// index of `r`'s first node. The regions come in the order centre, left,
/// right, bottom.
pub open spec fn node_base(d: LayoutSpec, r: Region) -> int {
    match r {
        Region::Centre => 0,
        Region::Left => d.centre.nodes.len() as int,
        Region::Right => (d.centre.nodes.len() + d.left.nodes.len()) as int,
        Region::Bottom => (d.centre.nodes.len() + d.left.nodes.len() + d.right.nodes.len()) as int,
    }
}

/// The number of panels in the tables of the regions before `r`.
pub open spec fn panel_base(d: LayoutSpec, r: Region) -> int {
    match r {
        Region::Centre => 0,
        Region::Left => d.centre.panels.len() as int,
        Region::Right => (d.centre.panels.len() + d.left.panels.len()) as int,
        Region::Bottom => (d.centre.panels.len() + d.left.panels.len()
            + d.right.panels.len()) as int,
    }
}

/// The number of nodes the description has.
pub open spec fn node_count(d: LayoutSpec) -> int {
    (d.centre.nodes.len() + d.left.nodes.len() + d.right.nodes.len() + d.bottom.nodes.len()) as int
}

/// The number of panels the description has.
pub open spec fn panel_count(d: LayoutSpec) -> int {
    (d.centre.panels.len() + d.left.panels.len() + d.right.panels.len()
        + d.bottom.panels.len()) as int
}

/// The `NodeId` of the node at arena index `k`: a loaded workspace's nodes
/// are numbered in table order, at generation zero.
pub open spec fn node_id(k: int) -> NodeId {
    NodeId::spec_loaded(k)
}

/// The `PanelId` of the panel at index `k` of all panels in table order.
pub open spec fn panel_id(k: int) -> PanelId {
    PanelId::spec_loaded(k)
}

/// The region whose table holds the node at arena index `k`.
pub open spec fn node_region(d: LayoutSpec, k: int) -> Region {
    if k < node_base(d, Region::Left) {
        Region::Centre
    } else if k < node_base(d, Region::Right) {
        Region::Left
    } else if k < node_base(d, Region::Bottom) {
        Region::Right
    } else {
        Region::Bottom
    }
}

/// The region whose table holds the panel at index `k` of all panels.
pub open spec fn panel_region_of(d: LayoutSpec, k: int) -> Region {
    if k < panel_base(d, Region::Left) {
        Region::Centre
    } else if k < panel_base(d, Region::Right) {
        Region::Left
    } else if k < panel_base(d, Region::Bottom) {
        Region::Right
    } else {
        Region::Bottom
    }
}

/// The parent a description's node names, in a table that begins at arena
/// index `nb`.
pub open spec fn parent_of(parent: Option<usize>, nb: int) -> Option<NodeId> {
    match parent {
        Some(p) => Some(node_id(nb + p)),
        None => None,
    }
}

/// The node a description's node means, in region `r`, whose tables begin
/// at arena index `nb` and panel index `pb`.
pub open spec fn node_model(n: NodeSpec, r: Region, nb: int, pb: int) -> NodeModel {
    match n {
        NodeSpec::Split { parent, depth, axis, children, weights } => NodeModel {
            parent: parent_of(parent, nb),
            region: r,
            depth: depth as nat,
            kind: KindModel::Split {
                axis,
                children: Seq::new(children.len(), |j: int| node_id(nb + children[j])),
                weights,
            },
        },
        NodeSpec::Tabs { parent, depth, panels, active, collapsed } => NodeModel {
            parent: parent_of(parent, nb),
            region: r,
            depth: depth as nat,
            kind: KindModel::TabGroup {
                panels: Seq::new(panels.len(), |j: int| panel_id(pb + panels[j])),
                active: active as nat,
                collapsed,
            },
        },
    }
}

/// The `PanelId` a description's panel reference means.
pub open spec fn panel_of(d: LayoutSpec, p: PanelRef) -> PanelId {
    panel_id(panel_base(d, p.region) + p.index)
}

/// The facts of the entry a panel reference names.
pub open spec fn entry_facts(d: LayoutSpec, r: PanelRef) -> PanelFacts {
    region_desc(d, r.region).panels[r.index as int].facts
}

/// The `NodeId` a description's node reference means.
pub open spec fn node_of(d: LayoutSpec, n: NodeRef) -> NodeId {
    node_id(node_base(d, n.region) + n.index)
}

/// The mark a description's panel gives: its thread mark, else its
/// preview mark, else none. A description that gives both is refused
/// ([`panel_refs_ok`]), so the order only matters for one that is.
pub open spec fn mark_of(d: LayoutSpec, p: PanelDesc) -> Option<(PanelId, OpenedAs)> {
    match p.thread_of {
        Some(t) => Some((panel_of(d, t), OpenedAs::Thread)),
        None => match p.preview_of {
            Some(n) => Some((panel_of(d, n), OpenedAs::Preview)),
            None => None,
        },
    }
}

/// The record a description's panel means, in region `r`.
pub open spec fn panel_model(d: LayoutSpec, r: Region, p: PanelDesc) -> PanelInfoModel {
    PanelInfoModel {
        facts: p.facts,
        opened_by: mark_of(d, p),
        group: node_id(node_base(d, r) + p.group),
    }
}

/// The link a description's link means.
pub open spec fn link_of(d: LayoutSpec, l: LinkDesc) -> Link {
    match l {
        LinkDesc::Target { from, to } => Link::Target {
            from: panel_of(d, from),
            to: node_of(d, to),
        },
        LinkDesc::Filter { from, to } => Link::Filter {
            from: panel_of(d, from),
            to: panel_of(d, to),
        },
    }
}

/// The node at arena index `k` of the arrangement `d` means.
pub open spec fn desc_node(d: LayoutSpec, k: int) -> NodeModel {
    let r = node_region(d, k);
    node_model(region_desc(d, r).nodes[k - node_base(d, r)], r, node_base(d, r), panel_base(d, r))
}

/// The record of the panel at index `k` of all panels of `d`.
pub open spec fn desc_panel(d: LayoutSpec, k: int) -> PanelInfoModel {
    let r = panel_region_of(d, k);
    panel_model(d, r, region_desc(d, r).panels[k - panel_base(d, r)])
}

/// The root a description gives region `r`, when it gives one.
pub open spec fn desc_root(d: LayoutSpec, r: Region) -> NodeId {
    node_id(node_base(d, r) + region_desc(d, r).root.unwrap())
}

/// The focus history a description gives: its own, or the focused group
/// alone when it gives none (`from_nested` then completes it).
pub open spec fn mru_of(d: LayoutSpec) -> Seq<NodeId> {
    match d.mru {
        Some(v) => Seq::new(v.len(), |i: int| node_of(d, v[i])),
        None => seq![node_of(d, d.focus)],
    }
}

/// The description gives link `l`.
pub open spec fn desc_has_link(d: LayoutSpec, l: Link) -> bool {
    exists|i: int| 0 <= i < d.links.len() && link_of(d, #[trigger] d.links[i]) == l
}

/// LT-12: the arrangement a description means. Its nodes are the nodes of
/// the four tables, numbered in table order at generation zero; its panels
/// likewise. It has no zoom; thread marks and preview marks are as given
/// (D110).
pub open spec fn described(d: LayoutSpec) -> LayoutModel {
    LayoutModel {
        nodes: IMap::new(
            |id: NodeId| id.spec_generation() == 0 && (id.spec_index() as int) < node_count(d),
            |id: NodeId| desc_node(d, id.spec_index() as int),
        ),
        roots: IMap::new(
            |r: Region| r is Centre || region_desc(d, r).root is Some,
            |r: Region| desc_root(d, r),
        ),
        dock_size: IMap::new(|r: Region| r !is Centre, |r: Region| region_desc(d, r).size as nat),
        dock_visibility: IMap::new(
            |r: Region| r !is Centre,
            |r: Region| region_desc(d, r).visibility,
        ),
        info: IMap::new(
            |p: PanelId| (p.spec_raw() as int) < panel_count(d),
            |p: PanelId| desc_panel(d, p.spec_raw() as int),
        ),
        links: ISet::new(|l: Link| desc_has_link(d, l)),
        focus: node_of(d, d.focus),
        zoomed: None,
        mru: mru_of(d),
    }
}

/// The indices of a node are in range: its parent and its children name
/// nodes of its region, and its tabs name panels of its region.
pub open spec fn node_refs_ok(n: NodeSpec, nodes: int, panels: int) -> bool {
    match n {
        NodeSpec::Split { parent, children, .. } => (parent is Some ==> parent.unwrap() < nodes)
            && forall|j: int| 0 <= j < children.len() ==> #[trigger] children[j] < nodes,
        NodeSpec::Tabs { parent, panels: tabs, .. } => (parent is Some ==> parent.unwrap() < nodes)
            && forall|j: int| 0 <= j < tabs.len() ==> #[trigger] tabs[j] < panels,
    }
}

/// A panel reference names a panel of its region's table.
pub open spec fn panel_ref_ok(d: LayoutSpec, p: PanelRef) -> bool {
    p.index < region_desc(d, p.region).panels.len()
}

/// A node reference names a node of its region's table.
pub open spec fn node_ref_ok(d: LayoutSpec, n: NodeRef) -> bool {
    n.index < region_desc(d, n.region).nodes.len()
}

/// The indices of a panel are in range, and it gives at most one mark: a
/// panel is a thread panel or a preview, never both (D110).
pub open spec fn panel_refs_ok(d: LayoutSpec, p: PanelDesc, nodes: int) -> bool {
    &&& p.group < nodes
    &&& (p.thread_of is Some ==> panel_ref_ok(d, p.thread_of.unwrap()))
    &&& (p.preview_of is Some ==> panel_ref_ok(d, p.preview_of.unwrap()))
    &&& !(p.thread_of is Some && p.preview_of is Some)
}

/// The root of region `r`, if it has one, names a node of its table.
pub open spec fn root_ref_ok(d: LayoutSpec, r: Region) -> bool {
    let x = region_desc(d, r);
    x.root is Some ==> x.root.unwrap() < x.nodes.len()
}

/// Every index in the node table of region `r` is in range.
pub open spec fn nodes_refs_ok(d: LayoutSpec, r: Region) -> bool {
    let x = region_desc(d, r);
    forall|i: int|
        0 <= i < x.nodes.len() ==> node_refs_ok(
            #[trigger] x.nodes[i],
            x.nodes.len() as int,
            x.panels.len() as int,
        )
}

/// Every index in the panel table of region `r` is in range.
pub open spec fn panels_refs_ok(d: LayoutSpec, r: Region) -> bool {
    let x = region_desc(d, r);
    forall|i: int|
        0 <= i < x.panels.len() ==> panel_refs_ok(d, #[trigger] x.panels[i], x.nodes.len() as int)
}

/// Every index in the description of region `r` is in range.
pub open spec fn region_refs_ok(d: LayoutSpec, r: Region) -> bool {
    root_ref_ok(d, r) && nodes_refs_ok(d, r) && panels_refs_ok(d, r)
}

/// The tables are small enough to number: at most `u32::MAX` nodes, and
/// fewer than `u64::MAX` panels.
pub open spec fn sizes_ok(d: LayoutSpec) -> bool {
    node_count(d) <= u32::MAX && panel_count(d) < u64::MAX
}

/// The indices of a link are in range.
pub open spec fn link_refs_ok(d: LayoutSpec, l: LinkDesc) -> bool {
    match l {
        LinkDesc::Target { from, to } => panel_ref_ok(d, from) && node_ref_ok(d, to),
        LinkDesc::Filter { from, to } => panel_ref_ok(d, from) && panel_ref_ok(d, to),
    }
}

/// Every link's indices are in range.
pub open spec fn links_refs_ok(d: LayoutSpec) -> bool {
    forall|i: int| 0 <= i < d.links.len() ==> link_refs_ok(d, #[trigger] d.links[i])
}

/// Every entry of the focus history, if one is given, names a node.
pub open spec fn mru_refs_ok(d: LayoutSpec) -> bool {
    d.mru is Some ==> forall|i: int|
        0 <= i < d.mru.unwrap().len() ==> node_ref_ok(d, #[trigger] d.mru.unwrap()[i])
}

/// LT-12: every index in the description is in range, no panel gives two
/// marks, the centre has a root, and the tables are small enough to
/// number.
pub open spec fn refs_ok(d: LayoutSpec) -> bool {
    &&& sizes_ok(d)
    &&& d.centre.root is Some
    &&& region_refs_ok(d, Region::Centre)
    &&& region_refs_ok(d, Region::Left)
    &&& region_refs_ok(d, Region::Right)
    &&& region_refs_ok(d, Region::Bottom)
    &&& links_refs_ok(d)
    &&& node_ref_ok(d, d.focus)
    &&& mru_refs_ok(d)
}

/// LT-12: the description satisfies WF-1 to WF-8 and WF-10 to WF-16: its
/// indices are in range and the arrangement it means is well formed.
pub open spec fn desc_wf(d: LayoutSpec) -> bool {
    refs_ok(d) && described(d).wf()
}

} // verus!
