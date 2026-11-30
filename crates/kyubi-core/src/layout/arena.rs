// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The exec representation of one arrangement: a flat arena of slots with
//! generational IDs, one root per region, the panel table, the links, focus,
//! zoom and the focus history (D8).
//!
//! Only this module reads the representation. It gives the rest of the
//! layout accessors and single-step mutators whose contracts are stated on
//! the model, [`LayoutModel`], through `View`. A mutator changes one part of
//! the model and says which; well-formedness is the business of the modules
//! that combine them.
use super::model::LayoutModel;
#[cfg(verus_only)]
use super::model::{KindModel, NodeModel, PanelInfoModel};
#[cfg(verus_only)]
use super::util::seq_set;
use super::util::{one, vec_copy, vec_remove};
#[cfg(verus_only)]
use super::*;
use super::{
    Axis, EditError, Link, NodeId, OpenedAs, PanelFacts, PanelId, PanelRole, Region, Visibility,
};
use vstd::prelude::*;

verus! {

spec fn kind_view(k: Kind) -> KindModel {
    match k {
        Kind::Split { axis, children, weights } => KindModel::Split {
            axis,
            children: children@,
            weights: weights@,
        },
        Kind::TabGroup { panels, active, collapsed } => KindModel::TabGroup {
            panels: panels@,
            active: active as nat,
            collapsed,
        },
    }
}

spec fn node_view(n: Node) -> NodeModel {
    NodeModel { parent: n.parent, region: n.region, depth: n.depth as nat, kind: kind_view(n.kind) }
}

/// `id` resolves: its slot exists, holds a node, and has `id`'s generation
/// (WF-8, LT-10).
spec fn slot_live(slots: Seq<Slot>, id: NodeId) -> bool {
    &&& (id.index as int) < slots.len()
    &&& slots[id.index as int].generation == id.generation
    &&& slots[id.index as int].node is Some
}

spec fn nodes_view(slots: Seq<Slot>) -> IMap<NodeId, NodeModel> {
    IMap::new(
        |id: NodeId| slot_live(slots, id),
        |id: NodeId| node_view(slots[id.index as int].node.unwrap()),
    )
}

spec fn roots_view(
    centre: NodeId,
    left: Option<NodeId>,
    right: Option<NodeId>,
    bottom: Option<NodeId>,
) -> IMap<Region, NodeId> {
    IMap::new(
        |r: Region|
            match r {
                Region::Centre => true,
                Region::Left => left is Some,
                Region::Right => right is Some,
                Region::Bottom => bottom is Some,
            },
        |r: Region|
            match r {
                Region::Centre => centre,
                Region::Left => left.unwrap(),
                Region::Right => right.unwrap(),
                Region::Bottom => bottom.unwrap(),
            },
    )
}

spec fn sizes_view(left: u32, right: u32, bottom: u32) -> IMap<Region, nat> {
    IMap::new(
        |r: Region| r !is Centre,
        |r: Region|
            match r {
                Region::Left => left as nat,
                Region::Right => right as nat,
                _ => bottom as nat,
            },
    )
}

spec fn vis_view(left: Visibility, right: Visibility, bottom: Visibility) -> IMap<
    Region,
    Visibility,
> {
    IMap::new(
        |r: Region| r !is Centre,
        |r: Region|
            match r {
                Region::Left => left,
                Region::Right => right,
                _ => bottom,
            },
    )
}

spec fn entry_view(e: PanelEntry) -> PanelInfoModel {
    PanelInfoModel { facts: e.facts, opened_by: e.opened_by, group: e.group }
}

spec fn has_entry(panels: Seq<PanelEntry>, p: PanelId) -> bool {
    exists|i: int| 0 <= i < panels.len() && (#[trigger] panels[i]).id == p
}

spec fn entry_index(panels: Seq<PanelEntry>, p: PanelId) -> int {
    choose|i: int| 0 <= i < panels.len() && (#[trigger] panels[i]).id == p
}

spec fn info_view(panels: Seq<PanelEntry>) -> IMap<PanelId, PanelInfoModel> {
    IMap::new(
        |p: PanelId| has_entry(panels, p),
        |p: PanelId| entry_view(panels[entry_index(panels, p)]),
    )
}

spec fn ids_distinct(panels: Seq<PanelEntry>) -> bool {
    forall|i: int, j: int|
        0 <= i < panels.len() && 0 <= j < panels.len() && i != j ==> (#[trigger] panels[i]).id != (
        #[trigger] panels[j]).id
}

/// What a node is.
enum Kind {
    Split { axis: Axis, children: Vec<NodeId>, weights: Vec<u32> },
    TabGroup { panels: Vec<PanelId>, active: usize, collapsed: bool },
}

/// A node of a region's tree.
struct Node {
    parent: Option<NodeId>,
    region: Region,
    depth: u8,
    kind: Kind,
}

/// A slot of the arena. A free slot holds no node.
struct Slot {
    generation: u32,
    node: Option<Node>,
}

/// A dock: its tree, if it has panels, its size and its visibility.
#[derive(Clone, Copy)]
struct Dock {
    root: Option<NodeId>,
    size: u32,
    visibility: Visibility,
}

/// A panel's record.
#[derive(Clone, Copy)]
struct PanelEntry {
    id: PanelId,
    facts: PanelFacts,
    opened_by: Option<(PanelId, OpenedAs)>,
    group: NodeId,
}

/// One arrangement of the workspace: everything layout undo restores.
pub(crate) struct Arena {
    slots: Vec<Slot>,
    free: Vec<u32>,
    centre: NodeId,
    left: Dock,
    right: Dock,
    bottom: Dock,
    panels: Vec<PanelEntry>,
    links: Vec<Link>,
    focus: NodeId,
    zoomed: Option<NodeId>,
    mru: Vec<NodeId>,
}

impl View for Arena {
    type V = LayoutModel;

    closed spec fn view(&self) -> LayoutModel {
        LayoutModel {
            nodes: nodes_view(self.slots@),
            roots: roots_view(self.centre, self.left.root, self.right.root, self.bottom.root),
            dock_size: sizes_view(self.left.size, self.right.size, self.bottom.size),
            dock_visibility: vis_view(
                self.left.visibility,
                self.right.visibility,
                self.bottom.visibility,
            ),
            info: info_view(self.panels@),
            links: seq_set(self.links@),
            focus: self.focus,
            zoomed: self.zoomed,
            mru: self.mru@,
        }
    }
}

impl Arena {
    /// The representation is sound: slot indices fit a `NodeId`, the free
    /// list names distinct slots that hold no node (WF-8), and the panel
    /// table has one entry per panel.
    pub(crate) closed spec fn repr_ok(self) -> bool {
        &&& self.slots@.len() <= u32::MAX
        &&& self.free@.no_duplicates()
        &&& forall|k: int|
            0 <= k < self.free@.len() ==> (#[trigger] self.free@[k] as int) < self.slots@.len()
                && self.slots@[self.free@[k] as int].node is None
        &&& ids_distinct(self.panels@)
    }

    /// Every field but the slots and the free list is the same.
    spec fn rest_eq(self, o: Arena) -> bool {
        &&& self.centre == o.centre
        &&& self.left == o.left
        &&& self.right == o.right
        &&& self.bottom == o.bottom
        &&& self.panels == o.panels
        &&& self.links == o.links
        &&& self.focus == o.focus
        &&& self.zoomed == o.zoomed
        &&& self.mru == o.mru
    }

    /// An arena whose centre is one tab group holding the start panel `p`,
    /// with empty hidden docks at their minimum sizes (LT-0).
    pub(crate) fn single(p: PanelId, facts: PanelFacts) -> (r: (Arena, NodeId))
        ensures
            r.0.repr_ok(),
            r.0@.nodes == IMap::<NodeId, NodeModel>::empty().insert(
                r.1,
                NodeModel {
                    parent: None,
                    region: Region::Centre,
                    depth: 0,
                    kind: KindModel::TabGroup { panels: seq![p], active: 0, collapsed: false },
                },
            ),
            r.0@.roots == IMap::<Region, NodeId>::empty().insert(Region::Centre, r.1),
            r.0@.dock_size == IMap::<Region, nat>::empty().insert(
                Region::Left,
                super::DOCK_MIN_EM as nat,
            ).insert(Region::Right, super::DOCK_MIN_EM as nat).insert(
                Region::Bottom,
                super::DOCK_MIN_LINES as nat,
            ),
            r.0@.dock_visibility == IMap::<Region, Visibility>::empty().insert(
                Region::Left,
                Visibility::Hidden,
            ).insert(Region::Right, Visibility::Hidden).insert(Region::Bottom, Visibility::Hidden),
            r.0@.info == IMap::<PanelId, PanelInfoModel>::empty().insert(
                p,
                PanelInfoModel { facts, opened_by: None, group: r.1 },
            ),
            r.0@.links == ISet::<Link>::empty(),
            r.0@.focus == r.1,
            r.0@.zoomed is None,
            r.0@.mru == seq![r.1],
    {
        let root = NodeId { index: 0, generation: 0 };
        let tabs = one(p);
        let node = Node {
            parent: None,
            region: Region::Centre,
            depth: 0,
            kind: Kind::TabGroup { panels: tabs, active: 0, collapsed: false },
        };
        let slots = one(Slot { generation: 0, node: Some(node) });
        let entry = PanelEntry { id: p, facts, opened_by: None, group: root };
        let panels = one(entry);
        let mru = one(root);
        let a = Arena {
            slots,
            free: Vec::new(),
            centre: root,
            left: Dock { root: None, size: super::DOCK_MIN_EM, visibility: Visibility::Hidden },
            right: Dock { root: None, size: super::DOCK_MIN_EM, visibility: Visibility::Hidden },
            bottom: Dock {
                root: None,
                size: super::DOCK_MIN_LINES,
                visibility: Visibility::Hidden,
            },
            panels,
            links: Vec::new(),
            focus: root,
            zoomed: None,
            mru,
        };
        proof {
            assert(a.slots@ =~= seq![Slot { generation: 0, node: Some(node) }]);
            assert(a@.nodes =~= IMap::<NodeId, NodeModel>::empty().insert(root, node_view(node)));
            assert(tabs@ =~= seq![p]);
            assert(a@.roots =~= IMap::<Region, NodeId>::empty().insert(Region::Centre, root));
            assert(a@.dock_size =~= IMap::<Region, nat>::empty().insert(
                Region::Left,
                super::DOCK_MIN_EM as nat,
            ).insert(Region::Right, super::DOCK_MIN_EM as nat).insert(
                Region::Bottom,
                super::DOCK_MIN_LINES as nat,
            ));
            assert(a@.dock_visibility =~= IMap::<Region, Visibility>::empty().insert(
                Region::Left,
                Visibility::Hidden,
            ).insert(Region::Right, Visibility::Hidden).insert(Region::Bottom, Visibility::Hidden));
            assert(a.panels@ =~= Seq::<PanelEntry>::empty().push(entry));
            assert(!has_entry(Seq::<PanelEntry>::empty(), p));
            lemma_info_push(Seq::<PanelEntry>::empty(), entry);
            assert(info_view(Seq::<PanelEntry>::empty()) =~= IMap::<
                PanelId,
                PanelInfoModel,
            >::empty());
            assert(a@.links =~= ISet::<Link>::empty());
            assert(a.mru@ =~= seq![root]);
        }
        (a, root)
    }

    /// Whether `id` names a live node (LT-10).
    pub(crate) fn is_live(&self, id: NodeId) -> (r: bool)
        ensures
            r == self@.nodes.contains_key(id),
    {
        let i = id.index as usize;
        if i < self.slots.len() {
            let s = &self.slots.as_slice()[i];
            s.generation == id.generation && s.node.is_some()
        } else {
            false
        }
    }

    /// Whether `id` names a live tab group.
    pub(crate) fn is_group(&self, id: NodeId) -> (r: bool)
        ensures
            r == self@.is_group(id),
    {
        if self.is_live(id) {
            match &self.slots.as_slice()[id.index as usize].node {
                Some(n) => match &n.kind {
                    Kind::TabGroup { .. } => true,
                    Kind::Split { .. } => false,
                },
                None => false,
            }
        } else {
            false
        }
    }

    /// Whether `id` names a live split.
    pub(crate) fn is_split(&self, id: NodeId) -> (r: bool)
        ensures
            r == self@.is_split(id),
    {
        if self.is_live(id) {
            match &self.slots.as_slice()[id.index as usize].node {
                Some(n) => match &n.kind {
                    Kind::TabGroup { .. } => false,
                    Kind::Split { .. } => true,
                },
                None => false,
            }
        } else {
            false
        }
    }

    /// The parent of a live node.
    pub(crate) fn parent(&self, id: NodeId) -> (r: Option<NodeId>)
        requires
            self@.nodes.contains_key(id),
        ensures
            r == self@.nodes[id].parent,
    {
        match &self.slots.as_slice()[id.index as usize].node {
            Some(n) => n.parent,
            None => None,
        }
    }

    /// The region of a live node.
    pub(crate) fn region(&self, id: NodeId) -> (r: Region)
        requires
            self@.nodes.contains_key(id),
        ensures
            r == self@.nodes[id].region,
    {
        match &self.slots.as_slice()[id.index as usize].node {
            Some(n) => n.region,
            None => Region::Centre,
        }
    }

    /// The depth of a live node.
    pub(crate) fn depth(&self, id: NodeId) -> (r: u8)
        requires
            self@.nodes.contains_key(id),
        ensures
            r as nat == self@.nodes[id].depth,
    {
        match &self.slots.as_slice()[id.index as usize].node {
            Some(n) => n.depth,
            None => 0,
        }
    }

    /// The axis of a split.
    pub(crate) fn axis(&self, id: NodeId) -> (r: Axis)
        requires
            self@.is_split(id),
        ensures
            r == self@.nodes[id].kind->axis,
    {
        match &self.slots.as_slice()[id.index as usize].node {
            Some(n) => match &n.kind {
                Kind::Split { axis, .. } => *axis,
                Kind::TabGroup { .. } => Axis::Horizontal,
            },
            None => Axis::Horizontal,
        }
    }

    /// A copy of the children of a split.
    pub(crate) fn children(&self, id: NodeId) -> (r: Vec<NodeId>)
        requires
            self@.is_split(id),
        ensures
            r@ == self@.children(id),
    {
        match &self.slots.as_slice()[id.index as usize].node {
            Some(n) => match &n.kind {
                Kind::Split { children, .. } => vec_copy(children),
                Kind::TabGroup { .. } => Vec::new(),
            },
            None => Vec::new(),
        }
    }

    /// The number of children of a split.
    pub(crate) fn child_count(&self, id: NodeId) -> (r: usize)
        requires
            self@.is_split(id),
        ensures
            r == self@.children(id).len(),
    {
        match &self.slots.as_slice()[id.index as usize].node {
            Some(n) => match &n.kind {
                Kind::Split { children, .. } => children.len(),
                Kind::TabGroup { .. } => 0,
            },
            None => 0,
        }
    }

    /// A copy of the weights of a split.
    pub(crate) fn weights(&self, id: NodeId) -> (r: Vec<u32>)
        requires
            self@.is_split(id),
        ensures
            r@ == self@.weights(id),
    {
        match &self.slots.as_slice()[id.index as usize].node {
            Some(n) => match &n.kind {
                Kind::Split { weights, .. } => vec_copy(weights),
                Kind::TabGroup { .. } => Vec::new(),
            },
            None => Vec::new(),
        }
    }

    /// A copy of the panels of a tab group.
    pub(crate) fn tabs(&self, id: NodeId) -> (r: Vec<PanelId>)
        requires
            self@.is_group(id),
        ensures
            r@ == self@.tabs(id),
    {
        match &self.slots.as_slice()[id.index as usize].node {
            Some(n) => match &n.kind {
                Kind::TabGroup { panels, .. } => vec_copy(panels),
                Kind::Split { .. } => Vec::new(),
            },
            None => Vec::new(),
        }
    }

    /// The number of panels of a tab group.
    pub(crate) fn tab_count(&self, id: NodeId) -> (r: usize)
        requires
            self@.is_group(id),
        ensures
            r == self@.tabs(id).len(),
    {
        match &self.slots.as_slice()[id.index as usize].node {
            Some(n) => match &n.kind {
                Kind::TabGroup { panels, .. } => panels.len(),
                Kind::Split { .. } => 0,
            },
            None => 0,
        }
    }

    /// The active tab index of a tab group.
    pub(crate) fn active(&self, id: NodeId) -> (r: usize)
        requires
            self@.is_group(id),
        ensures
            r as nat == self@.nodes[id].kind->active,
    {
        match &self.slots.as_slice()[id.index as usize].node {
            Some(n) => match &n.kind {
                Kind::TabGroup { active, .. } => *active,
                Kind::Split { .. } => 0,
            },
            None => 0,
        }
    }

    /// Whether `id` is a collapsed tab group.
    pub(crate) fn is_collapsed(&self, id: NodeId) -> (r: bool)
        ensures
            r == self@.is_collapsed(id),
    {
        if self.is_live(id) {
            match &self.slots.as_slice()[id.index as usize].node {
                Some(n) => match &n.kind {
                    Kind::TabGroup { collapsed, .. } => *collapsed,
                    Kind::Split { .. } => false,
                },
                None => false,
            }
        } else {
            false
        }
    }

    fn take_node(&mut self, id: NodeId) -> (n: Node)
        requires
            slot_live(old(self).slots@, id),
        ensures
            n == old(self).slots@[id.index as int].node.unwrap(),
            final(self).slots@ == old(self).slots@.update(
                id.index as int,
                Slot { generation: id.generation, node: None },
            ),
            final(self).free == old(self).free,
            final(self).rest_eq(*old(self)),
    {
        let mut tmp: Option<Node> = None;
        core::mem::swap(&mut self.slots.as_mut_slice()[id.index as usize].node, &mut tmp);
        match tmp {
            Some(n) => n,
            None => Node {
                parent: None,
                region: Region::Centre,
                depth: 0,
                kind: Kind::TabGroup { panels: Vec::new(), active: 0, collapsed: false },
            },
        }
    }

    /// Puts back the node [`Self::take_node`] took, changed.
    fn put_node(&mut self, id: NodeId, n: Node, Ghost(before): Ghost<Arena>)
        requires
            before.repr_ok(),
            slot_live(before.slots@, id),
            old(self).slots@ == before.slots@.update(
                id.index as int,
                Slot { generation: id.generation, node: None },
            ),
            old(self).free == before.free,
            old(self).rest_eq(before),
        ensures
            final(self).repr_ok(),
            final(self)@ == (LayoutModel {
                nodes: before@.nodes.insert(id, node_view(n)),
                ..before@
            }),
    {
        self.slots.as_mut_slice()[id.index as usize].node = Some(n);
        proof {
            assert(self.slots@ =~= before.slots@.update(
                id.index as int,
                Slot { generation: id.generation, node: Some(n) },
            ));
            lemma_slots_set(before.slots@, id, n);
        }
    }

    /// Sets a live node's parent.
    pub(crate) fn set_parent(&mut self, id: NodeId, p: Option<NodeId>)
        requires
            old(self).repr_ok(),
            old(self)@.nodes.contains_key(id),
        ensures
            final(self).repr_ok(),
            final(self)@ == (LayoutModel {
                nodes: old(self)@.nodes.insert(id, NodeModel { parent: p, ..old(self)@.nodes[id] }),
                ..old(self)@
            }),
    {
        let ghost before = *self;
        let mut n = self.take_node(id);
        n.parent = p;
        self.put_node(id, n, Ghost(before));
    }

    /// Sets a live node's depth.
    pub(crate) fn set_depth(&mut self, id: NodeId, d: u8)
        requires
            old(self).repr_ok(),
            old(self)@.nodes.contains_key(id),
        ensures
            final(self).repr_ok(),
            final(self)@ == (LayoutModel {
                nodes: old(self)@.nodes.insert(
                    id,
                    NodeModel { depth: d as nat, ..old(self)@.nodes[id] },
                ),
                ..old(self)@
            }),
    {
        let ghost before = *self;
        let mut n = self.take_node(id);
        n.depth = d;
        self.put_node(id, n, Ghost(before));
    }

    /// Sets a live node's parent and depth.
    pub(crate) fn set_place(&mut self, id: NodeId, p: Option<NodeId>, d: u8)
        requires
            old(self).repr_ok(),
            old(self)@.nodes.contains_key(id),
        ensures
            final(self).repr_ok(),
            final(self)@ == (LayoutModel {
                nodes: old(self)@.nodes.insert(
                    id,
                    NodeModel { parent: p, depth: d as nat, ..old(self)@.nodes[id] },
                ),
                ..old(self)@
            }),
    {
        let ghost before = *self;
        let mut n = self.take_node(id);
        n.parent = p;
        n.depth = d;
        self.put_node(id, n, Ghost(before));
    }

    /// Replaces a split's children and weights.
    pub(crate) fn set_children(&mut self, id: NodeId, children: Vec<NodeId>, weights: Vec<u32>)
        requires
            old(self).repr_ok(),
            old(self)@.is_split(id),
        ensures
            final(self).repr_ok(),
            final(self)@ == (LayoutModel {
                nodes: old(self)@.nodes.insert(
                    id,
                    NodeModel {
                        kind: KindModel::Split {
                            axis: old(self)@.nodes[id].kind->axis,
                            children: children@,
                            weights: weights@,
                        },
                        ..old(self)@.nodes[id]
                    },
                ),
                ..old(self)@
            }),
    {
        let ghost before = *self;
        let mut n = self.take_node(id);
        let axis = match &n.kind {
            Kind::Split { axis, .. } => *axis,
            Kind::TabGroup { .. } => Axis::Horizontal,
        };
        n.kind = Kind::Split { axis, children, weights };
        self.put_node(id, n, Ghost(before));
    }

    /// Sets a split's axis.
    pub(crate) fn set_axis(&mut self, id: NodeId, axis: Axis)
        requires
            old(self).repr_ok(),
            old(self)@.is_split(id),
        ensures
            final(self).repr_ok(),
            final(self)@ == (LayoutModel {
                nodes: old(self)@.nodes.insert(
                    id,
                    NodeModel {
                        kind: KindModel::Split {
                            axis,
                            children: old(self)@.children(id),
                            weights: old(self)@.weights(id),
                        },
                        ..old(self)@.nodes[id]
                    },
                ),
                ..old(self)@
            }),
    {
        let ghost before = *self;
        let mut n = self.take_node(id);
        match &mut n.kind {
            Kind::Split { axis: a, .. } => {
                *a = axis;
            },
            Kind::TabGroup { .. } => {},
        }
        self.put_node(id, n, Ghost(before));
    }

    /// Replaces a tab group's panels and its active index.
    pub(crate) fn set_tabs(&mut self, id: NodeId, panels: Vec<PanelId>, active: usize)
        requires
            old(self).repr_ok(),
            old(self)@.is_group(id),
        ensures
            final(self).repr_ok(),
            final(self)@ == (LayoutModel {
                nodes: old(self)@.nodes.insert(
                    id,
                    NodeModel {
                        kind: KindModel::TabGroup {
                            panels: panels@,
                            active: active as nat,
                            collapsed: old(self)@.nodes[id].kind->collapsed,
                        },
                        ..old(self)@.nodes[id]
                    },
                ),
                ..old(self)@
            }),
    {
        let ghost before = *self;
        let mut n = self.take_node(id);
        let collapsed = match &n.kind {
            Kind::TabGroup { collapsed, .. } => *collapsed,
            Kind::Split { .. } => false,
        };
        n.kind = Kind::TabGroup { panels, active, collapsed };
        self.put_node(id, n, Ghost(before));
    }

    /// Sets a tab group's active index.
    pub(crate) fn set_active(&mut self, id: NodeId, active: usize)
        requires
            old(self).repr_ok(),
            old(self)@.is_group(id),
        ensures
            final(self).repr_ok(),
            final(self)@ == (LayoutModel {
                nodes: old(self)@.nodes.insert(
                    id,
                    NodeModel {
                        kind: KindModel::TabGroup {
                            panels: old(self)@.tabs(id),
                            active: active as nat,
                            collapsed: old(self)@.nodes[id].kind->collapsed,
                        },
                        ..old(self)@.nodes[id]
                    },
                ),
                ..old(self)@
            }),
    {
        let ghost before = *self;
        let mut n = self.take_node(id);
        match &mut n.kind {
            Kind::TabGroup { active: a, .. } => {
                *a = active;
            },
            Kind::Split { .. } => {},
        }
        self.put_node(id, n, Ghost(before));
    }

    /// Sets a tab group's collapsed flag.
    pub(crate) fn set_collapsed(&mut self, id: NodeId, collapsed: bool)
        requires
            old(self).repr_ok(),
            old(self)@.is_group(id),
        ensures
            final(self).repr_ok(),
            final(self)@ == (LayoutModel {
                nodes: old(self)@.nodes.insert(
                    id,
                    NodeModel {
                        kind: KindModel::TabGroup {
                            panels: old(self)@.tabs(id),
                            active: old(self)@.nodes[id].kind->active,
                            collapsed,
                        },
                        ..old(self)@.nodes[id]
                    },
                ),
                ..old(self)@
            }),
    {
        let ghost before = *self;
        let mut n = self.take_node(id);
        match &mut n.kind {
            Kind::TabGroup { collapsed: c, .. } => {
                *c = collapsed;
            },
            Kind::Split { .. } => {},
        }
        self.put_node(id, n, Ghost(before));
    }

    fn alloc(&mut self, n: Node) -> (r: Result<NodeId, EditError>)
        requires
            old(self).repr_ok(),
        ensures
            match r {
                Ok(id) => {
                    &&& final(self).repr_ok()
                    &&& !old(self)@.nodes.contains_key(id)
                    &&& final(self)@ == (LayoutModel {
                        nodes: old(self)@.nodes.insert(id, node_view(n)),
                        ..old(self)@
                    })
                },
                Err(e) => e == EditError::Full,
            },
    {
        if !self.free.is_empty() {
            let ghost before = *self;
            let i = self.free.pop().unwrap_or(0);
            let g = self.slots.as_slice()[i as usize].generation;
            let id = NodeId { index: i, generation: g };
            self.slots.as_mut_slice()[i as usize].node = Some(n);
            proof {
                let last = before.free@.len() - 1;
                assert(before.free@[last] == i);
                assert(self.slots@ =~= before.slots@.update(
                    i as int,
                    Slot { generation: g, node: Some(n) },
                ));
                lemma_slots_fill(before.slots@, id, n);
                assert forall|k: int| 0 <= k < self.free@.len() implies (
                #[trigger] self.free@[k] as int) < self.slots@.len()
                    && self.slots@[self.free@[k] as int].node is None by {
                    assert(self.free@[k] == before.free@[k]);
                    assert(before.free@[k] != before.free@[last]);
                }
            }
            Ok(id)
        } else if self.slots.len() >= u32::MAX as usize {
            Err(EditError::Full)
        } else if let Ok(i) = u32::try_from(self.slots.len()) {
            let ghost before = *self;
            let id = NodeId { index: i, generation: 0 };
            self.slots.push(Slot { generation: 0, node: Some(n) });
            proof {
                lemma_slots_push(before.slots@, id, n);
            }
            Ok(id)
        } else {
            Err(EditError::Full)
        }
    }

    /// Makes a tab group.
    pub(crate) fn alloc_group(
        &mut self,
        parent: Option<NodeId>,
        region: Region,
        depth: u8,
        panels: Vec<PanelId>,
        active: usize,
    ) -> (r: Result<NodeId, EditError>)
        requires
            old(self).repr_ok(),
        ensures
            match r {
                Ok(id) => {
                    &&& final(self).repr_ok()
                    &&& !old(self)@.nodes.contains_key(id)
                    &&& final(self)@ == (LayoutModel {
                        nodes: old(self)@.nodes.insert(
                            id,
                            NodeModel {
                                parent,
                                region,
                                depth: depth as nat,
                                kind: KindModel::TabGroup {
                                    panels: panels@,
                                    active: active as nat,
                                    collapsed: false,
                                },
                            },
                        ),
                        ..old(self)@
                    })
                },
                Err(e) => e == EditError::Full,
            },
    {
        self.alloc(
            Node {
                parent,
                region,
                depth,
                kind: Kind::TabGroup { panels, active, collapsed: false },
            },
        )
    }

    /// Makes a split.
    pub(crate) fn alloc_split(
        &mut self,
        parent: Option<NodeId>,
        region: Region,
        depth: u8,
        axis: Axis,
        children: Vec<NodeId>,
        weights: Vec<u32>,
    ) -> (r: Result<NodeId, EditError>)
        requires
            old(self).repr_ok(),
        ensures
            match r {
                Ok(id) => {
                    &&& final(self).repr_ok()
                    &&& !old(self)@.nodes.contains_key(id)
                    &&& final(self)@ == (LayoutModel {
                        nodes: old(self)@.nodes.insert(
                            id,
                            NodeModel {
                                parent,
                                region,
                                depth: depth as nat,
                                kind: KindModel::Split {
                                    axis,
                                    children: children@,
                                    weights: weights@,
                                },
                            },
                        ),
                        ..old(self)@
                    })
                },
                Err(e) => e == EditError::Full,
            },
    {
        self.alloc(Node { parent, region, depth, kind: Kind::Split { axis, children, weights } })
    }

    /// Frees a live node's slot and bumps its generation, so the ID no
    /// longer resolves (LT-10). A slot whose generation cannot be bumped is
    /// retired: it is never reused.
    pub(crate) fn free_node(&mut self, id: NodeId)
        requires
            old(self).repr_ok(),
            old(self)@.nodes.contains_key(id),
        ensures
            final(self).repr_ok(),
            final(self)@ == (LayoutModel { nodes: old(self)@.nodes.remove(id), ..old(self)@ }),
    {
        let ghost before = *self;
        let i = id.index as usize;
        if id.generation < u32::MAX {
            self.slots.as_mut_slice()[i] = Slot { generation: id.generation + 1, node: None };
            self.free.push(id.index);
            proof {
                lemma_slots_clear(before.slots@, id, (id.generation + 1) as u32);
                assert forall|a: int, b: int|
                    0 <= a < self.free@.len() && 0 <= b < self.free@.len() && a
                        != b implies self.free@[a] != self.free@[b] by {
                    if a < before.free@.len() && b < before.free@.len() {
                    } else if a < before.free@.len() {
                        assert(before.slots@[before.free@[a] as int].node is None);
                    } else {
                        assert(before.slots@[before.free@[b] as int].node is None);
                    }
                }
                assert forall|k: int| 0 <= k < self.free@.len() implies (
                #[trigger] self.free@[k] as int) < self.slots@.len()
                    && self.slots@[self.free@[k] as int].node is None by {
                    if k < before.free@.len() {
                        assert(self.free@[k] == before.free@[k]);
                    }
                }
            }
        } else {
            self.slots.as_mut_slice()[i] = Slot { generation: id.generation, node: None };
            proof {
                lemma_slots_clear(before.slots@, id, id.generation);
                assert forall|k: int| 0 <= k < self.free@.len() implies (
                #[trigger] self.free@[k] as int) < self.slots@.len()
                    && self.slots@[self.free@[k] as int].node is None by {
                    assert(self.free@[k] == before.free@[k]);
                }
            }
        }
    }

    /// The root of region `r`, if it has a tree.
    pub(crate) fn root(&self, r: Region) -> (res: Option<NodeId>)
        ensures
            res is Some <==> self@.roots.contains_key(r),
            res is Some ==> res.unwrap() == self@.roots[r],
    {
        match r {
            Region::Centre => Some(self.centre),
            Region::Left => self.left.root,
            Region::Right => self.right.root,
            Region::Bottom => self.bottom.root,
        }
    }

    /// Sets or clears the root of region `r`. The centre always has one.
    pub(crate) fn set_root(&mut self, r: Region, root: Option<NodeId>)
        requires
            old(self).repr_ok(),
            r is Centre ==> root is Some,
        ensures
            final(self).repr_ok(),
            final(self)@ == (LayoutModel {
                roots: match root {
                    Some(n) => old(self)@.roots.insert(r, n),
                    None => old(self)@.roots.remove(r),
                },
                ..old(self)@
            }),
    {
        let ghost before = *self;
        match r {
            Region::Centre => {
                if let Some(n) = root {
                    self.centre = n;
                }
            },
            Region::Left => {
                self.left.root = root;
            },
            Region::Right => {
                self.right.root = root;
            },
            Region::Bottom => {
                self.bottom.root = root;
            },
        }
        proof {
            assert(self@.roots =~= match root {
                Some(n) => before@.roots.insert(r, n),
                None => before@.roots.remove(r),
            });
        }
    }

    /// The stored size of dock `d`.
    pub(crate) fn dock_size(&self, d: Region) -> (r: u32)
        requires
            d !is Centre,
        ensures
            r as nat == self@.dock_size[d],
            self@.dock_size.contains_key(d),
    {
        match d {
            Region::Left => self.left.size,
            Region::Right => self.right.size,
            _ => self.bottom.size,
        }
    }

    /// Sets the stored size of dock `d`.
    pub(crate) fn set_dock_size(&mut self, d: Region, size: u32)
        requires
            old(self).repr_ok(),
            d !is Centre,
        ensures
            final(self).repr_ok(),
            final(self)@ == (LayoutModel {
                dock_size: old(self)@.dock_size.insert(d, size as nat),
                ..old(self)@
            }),
    {
        let ghost before = *self;
        match d {
            Region::Left => {
                self.left.size = size;
            },
            Region::Right => {
                self.right.size = size;
            },
            _ => {
                self.bottom.size = size;
            },
        }
        proof {
            assert(self@.dock_size =~= before@.dock_size.insert(d, size as nat));
        }
    }

    /// The visibility of dock `d`.
    pub(crate) fn dock_visibility(&self, d: Region) -> (r: Visibility)
        requires
            d !is Centre,
        ensures
            r == self@.dock_visibility[d],
            self@.dock_visibility.contains_key(d),
    {
        match d {
            Region::Left => self.left.visibility,
            Region::Right => self.right.visibility,
            _ => self.bottom.visibility,
        }
    }

    /// Sets the visibility of dock `d`.
    pub(crate) fn set_dock_visibility(&mut self, d: Region, v: Visibility)
        requires
            old(self).repr_ok(),
            d !is Centre,
        ensures
            final(self).repr_ok(),
            final(self)@ == (LayoutModel {
                dock_visibility: old(self)@.dock_visibility.insert(d, v),
                ..old(self)@
            }),
    {
        let ghost before = *self;
        match d {
            Region::Left => {
                self.left.visibility = v;
            },
            Region::Right => {
                self.right.visibility = v;
            },
            _ => {
                self.bottom.visibility = v;
            },
        }
        proof {
            assert(self@.dock_visibility =~= before@.dock_visibility.insert(d, v));
        }
    }

    fn find_panel(&self, p: PanelId) -> (r: Option<usize>)
        ensures
            match r {
                Some(i) => i < self.panels@.len() && self.panels@[i as int].id == p,
                None => !has_entry(self.panels@, p),
            },
    {
        let mut i: usize = 0;
        while i < self.panels.len()
            invariant
                i <= self.panels@.len(),
                forall|k: int| 0 <= k < i ==> (#[trigger] self.panels@[k]).id != p,
            decreases self.panels@.len() - i,
        {
            if self.panels.as_slice()[i].id.same(p) {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    /// Whether `p` is a panel of this arrangement.
    pub(crate) fn has_panel(&self, p: PanelId) -> (r: bool)
        ensures
            r == self@.info.contains_key(p),
    {
        self.find_panel(p).is_some()
    }

    /// The facts of panel `p`.
    pub(crate) fn panel_facts(&self, p: PanelId) -> (r: PanelFacts)
        requires
            self.repr_ok(),
            self@.info.contains_key(p),
        ensures
            r == self@.info[p].facts,
    {
        if let Some(i) = self.find_panel(p) {
            proof {
                lemma_entry_index(self.panels@, i as int);
            }
            self.panels.as_slice()[i].facts
        } else {
            proof {
                assert(false);
            }
            PanelFacts {
                context: super::ContextKey::new(0),
                role: PanelRole::Other,
                accounts: super::PanelAccounts::NoAccount,
                per_room: false,
            }
        }
    }

    /// The tab group that holds panel `p`.
    pub(crate) fn panel_group(&self, p: PanelId) -> (r: NodeId)
        requires
            self.repr_ok(),
            self@.info.contains_key(p),
        ensures
            r == self@.info[p].group,
    {
        if let Some(i) = self.find_panel(p) {
            proof {
                lemma_entry_index(self.panels@, i as int);
            }
            self.panels.as_slice()[i].group
        } else {
            proof {
                assert(false);
            }
            self.focus
        }
    }

    /// The mark of panel `p`.
    pub(crate) fn panel_mark(&self, p: PanelId) -> (r: Option<(PanelId, OpenedAs)>)
        requires
            self.repr_ok(),
            self@.info.contains_key(p),
        ensures
            r == self@.info[p].opened_by,
    {
        if let Some(i) = self.find_panel(p) {
            proof {
                lemma_entry_index(self.panels@, i as int);
            }
            self.panels.as_slice()[i].opened_by
        } else {
            proof {
                assert(false);
            }
            None
        }
    }

    /// Records a new panel.
    pub(crate) fn table_add(
        &mut self,
        p: PanelId,
        facts: PanelFacts,
        opened_by: Option<(PanelId, OpenedAs)>,
        group: NodeId,
    )
        requires
            old(self).repr_ok(),
            !old(self)@.info.contains_key(p),
        ensures
            final(self).repr_ok(),
            final(self)@ == (LayoutModel {
                info: old(self)@.info.insert(p, PanelInfoModel { facts, opened_by, group }),
                ..old(self)@
            }),
    {
        let e = PanelEntry { id: p, facts, opened_by, group };
        proof {
            lemma_info_push(self.panels@, e);
        }
        self.panels.push(e);
    }

    /// Drops a panel's record.
    pub(crate) fn table_remove(&mut self, p: PanelId)
        requires
            old(self).repr_ok(),
            old(self)@.info.contains_key(p),
        ensures
            final(self).repr_ok(),
            final(self)@ == (LayoutModel { info: old(self)@.info.remove(p), ..old(self)@ }),
    {
        if let Some(i) = self.find_panel(p) {
            proof {
                lemma_info_remove(self.panels@, i as int);
            }
            let _e = vec_remove(&mut self.panels, i);
        }
    }

    /// Sets or clears the mark of panel `p`.
    pub(crate) fn table_set_mark(&mut self, p: PanelId, opened_by: Option<(PanelId, OpenedAs)>)
        requires
            old(self).repr_ok(),
            old(self)@.info.contains_key(p),
        ensures
            final(self).repr_ok(),
            final(self)@ == (LayoutModel {
                info: old(self)@.info.insert(p, PanelInfoModel { opened_by, ..old(self)@.info[p] }),
                ..old(self)@
            }),
    {
        if let Some(i) = self.find_panel(p) {
            let old_e = self.panels.as_slice()[i];
            let e = PanelEntry { opened_by, ..old_e };
            proof {
                lemma_entry_index(self.panels@, i as int);
                lemma_info_update(self.panels@, i as int, e);
            }
            self.panels.as_mut_slice()[i] = e;
        }
    }

    /// Every panel, in the order the panels were recorded.
    pub(crate) fn panel_ids(&self) -> (r: Vec<PanelId>)
        requires
            self.repr_ok(),
        ensures
            r@.no_duplicates(),
            forall|p: PanelId| r@.contains(p) <==> self@.info.contains_key(p),
    {
        let mut out: Vec<PanelId> = Vec::new();
        let mut i: usize = 0;
        while i < self.panels.len()
            invariant
                i <= self.panels@.len(),
                out@.len() == i,
                forall|k: int| 0 <= k < i ==> out@[k] == (#[trigger] self.panels@[k]).id,
            decreases self.panels@.len() - i,
        {
            out.push(self.panels.as_slice()[i].id);
            i += 1;
        }
        proof {
            assert forall|a: int, b: int|
                0 <= a < out@.len() && 0 <= b < out@.len() && a != b implies out@[a] != out@[b] by {
                assert(out@[a] == self.panels@[a].id);
                assert(out@[b] == self.panels@[b].id);
            }
            assert forall|p: PanelId| out@.contains(p) <==> self@.info.contains_key(p) by {
                if out@.contains(p) {
                    let k = choose|k: int| 0 <= k < out@.len() && out@[k] == p;
                    assert(self.panels@[k].id == p);
                }
                if has_entry(self.panels@, p) {
                    let k = choose|k: int|
                        0 <= k < self.panels@.len() && (#[trigger] self.panels@[k]).id == p;
                    assert(out@[k] == p);
                }
            }
        }
        out
    }

    /// Every live node.
    pub(crate) fn node_ids(&self) -> (r: Vec<NodeId>)
        ensures
            r@.no_duplicates(),
            forall|n: NodeId| r@.contains(n) <==> self@.nodes.contains_key(n),
    {
        let mut out: Vec<NodeId> = Vec::new();
        let mut i: usize = 0;
        while i < self.slots.len()
            invariant
                i <= self.slots@.len(),
                forall|k: int| 0 <= k < out@.len() ==> (#[trigger] out@[k].index as int) < i,
                forall|a: int, b: int|
                    0 <= a < b < out@.len() ==> (#[trigger] out@[a].index) < (
                    #[trigger] out@[b].index),
                forall|n: NodeId|
                    out@.contains(n) <==> (slot_live(self.slots@, n) && (n.index as int) < i),
            decreases self.slots@.len() - i,
        {
            let live = self.slots.as_slice()[i].node.is_some();
            match u32::try_from(i) {
                Ok(index) if live => {
                    let id = NodeId { index, generation: self.slots.as_slice()[i].generation };
                    let ghost prev = out@;
                    out.push(id);
                    proof {
                        assert forall|n: NodeId|
                            out@.contains(n) <==> (slot_live(self.slots@, n) && (n.index as int) < i
                                + 1) by {
                            if out@.contains(n) {
                                let k = choose|k: int| 0 <= k < out@.len() && out@[k] == n;
                                if k < prev.len() {
                                    assert(prev[k] == n);
                                    assert(prev.contains(n));
                                }
                            }
                            if slot_live(self.slots@, n) && (n.index as int) < i + 1 {
                                if (n.index as int) < i {
                                    assert(prev.contains(n));
                                    let k = choose|k: int| 0 <= k < prev.len() && prev[k] == n;
                                    assert(out@[k] == n);
                                } else {
                                    assert(n == id);
                                    assert(out@[prev.len() as int] == n);
                                }
                            }
                        }
                    }
                },
                _ => {},
            }
            i += 1;
        }
        proof {
            assert forall|a: int, b: int|
                0 <= a < out@.len() && 0 <= b < out@.len() && a != b implies out@[a] != out@[b] by {
                if a < b {
                    assert(out@[a].index < out@[b].index);
                } else {
                    assert(out@[b].index < out@[a].index);
                }
            }
        }
        out
    }

    /// A copy of the links.
    pub(crate) fn links(&self) -> (r: Vec<Link>)
        ensures
            self@.links == seq_set(r@),
    {
        vec_copy(&self.links)
    }

    /// Replaces the links.
    pub(crate) fn set_links(&mut self, links: Vec<Link>)
        requires
            old(self).repr_ok(),
        ensures
            final(self).repr_ok(),
            final(self)@ == (LayoutModel { links: seq_set(links@), ..old(self)@ }),
    {
        self.links = links;
    }

    /// The focused tab group.
    pub(crate) fn focus(&self) -> (r: NodeId)
        ensures
            r == self@.focus,
    {
        self.focus
    }

    /// Sets the focused tab group.
    pub(crate) fn set_focus(&mut self, n: NodeId)
        requires
            old(self).repr_ok(),
        ensures
            final(self).repr_ok(),
            final(self)@ == (LayoutModel { focus: n, ..old(self)@ }),
    {
        self.focus = n;
    }

    /// The zoomed tab group, if any.
    pub(crate) fn zoomed(&self) -> (r: Option<NodeId>)
        ensures
            r == self@.zoomed,
    {
        self.zoomed
    }

    /// Sets or clears the zoomed tab group.
    pub(crate) fn set_zoomed(&mut self, z: Option<NodeId>)
        requires
            old(self).repr_ok(),
        ensures
            final(self).repr_ok(),
            final(self)@ == (LayoutModel { zoomed: z, ..old(self)@ }),
    {
        self.zoomed = z;
    }

    /// A copy of the focus history.
    pub(crate) fn mru(&self) -> (r: Vec<NodeId>)
        ensures
            r@ == self@.mru,
    {
        vec_copy(&self.mru)
    }

    /// Replaces the focus history.
    pub(crate) fn set_mru(&mut self, mru: Vec<NodeId>)
        requires
            old(self).repr_ok(),
        ensures
            final(self).repr_ok(),
            final(self)@ == (LayoutModel { mru: mru@, ..old(self)@ }),
    {
        self.mru = mru;
    }

    fn dup_node(n: &Node) -> (r: Node)
        ensures
            node_view(r) == node_view(*n),
    {
        let kind = match &n.kind {
            Kind::Split { axis, children, weights } => Kind::Split {
                axis: *axis,
                children: vec_copy(children),
                weights: vec_copy(weights),
            },
            Kind::TabGroup { panels, active, collapsed } => Kind::TabGroup {
                panels: vec_copy(panels),
                active: *active,
                collapsed: *collapsed,
            },
        };
        Node { parent: n.parent, region: n.region, depth: n.depth, kind }
    }

    /// A deep copy: the same arrangement in a separate value. Edits work on
    /// a copy, so an edit that fails leaves the original as it was (LT-2),
    /// and the original becomes the undo entry (LT-36).
    pub(crate) fn dup(&self) -> (r: Arena)
        requires
            self.repr_ok(),
        ensures
            r.repr_ok(),
            r@ == self@,
    {
        let mut slots: Vec<Slot> = Vec::new();
        let mut i: usize = 0;
        while i < self.slots.len()
            invariant
                i <= self.slots@.len(),
                slots@.len() == i,
                forall|k: int|
                    0 <= k < i ==> (#[trigger] slots@[k]).generation == self.slots@[k].generation
                        && (slots@[k].node is Some <==> self.slots@[k].node is Some) && (
                    slots@[k].node is Some ==> node_view(slots@[k].node.unwrap()) == node_view(
                        self.slots@[k].node.unwrap(),
                    )),
            decreases self.slots@.len() - i,
        {
            let s = &self.slots.as_slice()[i];
            let mut node: Option<Node> = None;
            if let Some(n) = &s.node {
                node = Some(Self::dup_node(n));
            }
            slots.push(Slot { generation: s.generation, node });
            i += 1;
        }
        let r = Arena {
            slots,
            free: vec_copy(&self.free),
            centre: self.centre,
            left: self.left,
            right: self.right,
            bottom: self.bottom,
            panels: vec_copy(&self.panels),
            links: vec_copy(&self.links),
            focus: self.focus,
            zoomed: self.zoomed,
            mru: vec_copy(&self.mru),
        };
        proof {
            assert(nodes_view(r.slots@) =~= nodes_view(self.slots@));
            assert forall|k: int| 0 <= k < r.free@.len() implies (#[trigger] r.free@[k] as int)
                < r.slots@.len() && r.slots@[r.free@[k] as int].node is None by {
                assert(r.free@[k] == self.free@[k]);
            }
        }
        r
    }
}

proof fn lemma_slots_set(slots: Seq<Slot>, id: NodeId, n: Node)
    requires
        slot_live(slots, id),
    ensures
        nodes_view(slots.update(id.index as int, Slot { generation: id.generation, node: Some(n) }))
            == nodes_view(slots).insert(id, node_view(n)),
{
    let s2 = slots.update(id.index as int, Slot { generation: id.generation, node: Some(n) });
    assert(nodes_view(s2) =~= nodes_view(slots).insert(id, node_view(n)));
}

proof fn lemma_slots_fill(slots: Seq<Slot>, id: NodeId, n: Node)
    requires
        (id.index as int) < slots.len(),
        slots[id.index as int].node is None,
    ensures
        nodes_view(slots.update(id.index as int, Slot { generation: id.generation, node: Some(n) }))
            == nodes_view(slots).insert(id, node_view(n)),
        !nodes_view(slots).contains_key(id),
{
    let s2 = slots.update(id.index as int, Slot { generation: id.generation, node: Some(n) });
    assert(nodes_view(s2) =~= nodes_view(slots).insert(id, node_view(n)));
}

proof fn lemma_slots_push(slots: Seq<Slot>, id: NodeId, n: Node)
    requires
        id.index as int == slots.len(),
    ensures
        nodes_view(slots.push(Slot { generation: id.generation, node: Some(n) })) == nodes_view(
            slots,
        ).insert(id, node_view(n)),
        !nodes_view(slots).contains_key(id),
{
    let s2 = slots.push(Slot { generation: id.generation, node: Some(n) });
    assert(nodes_view(s2) =~= nodes_view(slots).insert(id, node_view(n)));
}

proof fn lemma_slots_clear(slots: Seq<Slot>, id: NodeId, g: u32)
    requires
        slot_live(slots, id),
    ensures
        nodes_view(slots.update(id.index as int, Slot { generation: g, node: None })) == nodes_view(
            slots,
        ).remove(id),
{
    let s2 = slots.update(id.index as int, Slot { generation: g, node: None });
    assert(nodes_view(s2) =~= nodes_view(slots).remove(id));
}

proof fn lemma_entry_index(panels: Seq<PanelEntry>, i: int)
    requires
        ids_distinct(panels),
        0 <= i < panels.len(),
    ensures
        has_entry(panels, panels[i].id),
        entry_index(panels, panels[i].id) == i,
{
    assert(panels[i].id == panels[i].id);
}

proof fn lemma_info_push(panels: Seq<PanelEntry>, e: PanelEntry)
    requires
        ids_distinct(panels),
        !has_entry(panels, e.id),
    ensures
        ids_distinct(panels.push(e)),
        info_view(panels.push(e)) == info_view(panels).insert(e.id, entry_view(e)),
{
    let q = panels.push(e);
    assert forall|i: int, j: int| 0 <= i < q.len() && 0 <= j < q.len() && i != j implies (
    #[trigger] q[i]).id != (#[trigger] q[j]).id by {
        if i < panels.len() && j < panels.len() {
        } else if i < panels.len() {
            assert(panels[i].id == q[i].id);
        } else {
            assert(panels[j].id == q[j].id);
        }
    }
    assert forall|p: PanelId| has_entry(q, p) <==> (has_entry(panels, p) || p == e.id) by {
        if has_entry(q, p) {
            let i = choose|i: int| 0 <= i < q.len() && (#[trigger] q[i]).id == p;
            if i < panels.len() {
                assert(panels[i].id == p);
            }
        }
        if has_entry(panels, p) {
            let i = choose|i: int| 0 <= i < panels.len() && (#[trigger] panels[i]).id == p;
            assert(q[i].id == p);
        }
        if p == e.id {
            assert(q[panels.len() as int].id == p);
        }
    }
    assert forall|p: PanelId| has_entry(q, p) implies entry_view(q[entry_index(q, p)]) == info_view(
        panels,
    ).insert(e.id, entry_view(e))[p] by {
        let j = entry_index(q, p);
        if p == e.id {
            lemma_entry_index(q, panels.len() as int);
        } else {
            let k = entry_index(panels, p);
            assert(q[k].id == p);
            lemma_entry_index(q, k);
        }
    }
    assert(info_view(q) =~= info_view(panels).insert(e.id, entry_view(e)));
}

proof fn lemma_info_remove(panels: Seq<PanelEntry>, i: int)
    requires
        ids_distinct(panels),
        0 <= i < panels.len(),
    ensures
        ids_distinct(panels.remove(i)),
        info_view(panels.remove(i)) == info_view(panels).remove(panels[i].id),
{
    let q = panels.remove(i);
    let gone = panels[i].id;
    assert forall|a: int, b: int| 0 <= a < q.len() && 0 <= b < q.len() && a != b implies (
    #[trigger] q[a]).id != (#[trigger] q[b]).id by {
        let a2 = if a < i {
            a
        } else {
            a + 1
        };
        let b2 = if b < i {
            b
        } else {
            b + 1
        };
        assert(q[a] == panels[a2]);
        assert(q[b] == panels[b2]);
    }
    assert forall|p: PanelId| has_entry(q, p) <==> (has_entry(panels, p) && p != gone) by {
        if has_entry(q, p) {
            let a = choose|a: int| 0 <= a < q.len() && (#[trigger] q[a]).id == p;
            let a2 = if a < i {
                a
            } else {
                a + 1
            };
            assert(panels[a2].id == p);
        }
        if has_entry(panels, p) && p != gone {
            let k = choose|k: int| 0 <= k < panels.len() && (#[trigger] panels[k]).id == p;
            let k2 = if k < i {
                k
            } else {
                k - 1
            };
            assert(q[k2].id == p);
        }
    }
    assert forall|p: PanelId| has_entry(q, p) implies entry_view(q[entry_index(q, p)]) == info_view(
        panels,
    )[p] by {
        let a = entry_index(q, p);
        let a2 = if a < i {
            a
        } else {
            a + 1
        };
        assert(q[a] == panels[a2]);
        lemma_entry_index(panels, a2);
    }
    assert(info_view(q) =~= info_view(panels).remove(gone));
}

proof fn lemma_info_update(panels: Seq<PanelEntry>, i: int, e: PanelEntry)
    requires
        ids_distinct(panels),
        0 <= i < panels.len(),
        e.id == panels[i].id,
    ensures
        ids_distinct(panels.update(i, e)),
        info_view(panels.update(i, e)) == info_view(panels).insert(e.id, entry_view(e)),
{
    let q = panels.update(i, e);
    assert forall|a: int, b: int| 0 <= a < q.len() && 0 <= b < q.len() && a != b implies (
    #[trigger] q[a]).id != (#[trigger] q[b]).id by {
        assert(q[a].id == panels[a].id);
        assert(q[b].id == panels[b].id);
    }
    assert forall|p: PanelId| has_entry(q, p) <==> has_entry(panels, p) by {
        if has_entry(q, p) {
            let a = choose|a: int| 0 <= a < q.len() && (#[trigger] q[a]).id == p;
            assert(panels[a].id == p);
        }
        if has_entry(panels, p) {
            let a = choose|a: int| 0 <= a < panels.len() && (#[trigger] panels[a]).id == p;
            assert(q[a].id == p);
        }
    }
    assert(has_entry(panels, e.id)) by {
        assert(panels[i].id == e.id);
    }
    assert forall|p: PanelId| has_entry(q, p) implies entry_view(q[entry_index(q, p)]) == info_view(
        panels,
    ).insert(e.id, entry_view(e))[p] by {
        let a = entry_index(q, p);
        assert(panels[a].id == p);
        lemma_entry_index(panels, a);
        if p == e.id {
            lemma_entry_index(q, i);
        }
    }
    assert(info_view(q) =~= info_view(panels).insert(e.id, entry_view(e)));
}

} // verus!
