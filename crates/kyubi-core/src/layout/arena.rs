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
#[cfg(verus_only)]
use super::desc::*;
use super::desc::{LayoutDesc, LinkDesc, NodeDesc, NodeRef, PanelRef, RegionDesc};
use super::model::LayoutModel;
#[cfg(verus_only)]
use super::model::{KindModel, NodeModel, PanelInfoModel};
#[cfg(verus_only)]
use super::rename::{lemma_rename_wf, rename, rename_link, rename_node, renames};
#[cfg(verus_only)]
use super::util::seq_set;
use super::util::{get, one, vec_copy, vec_remove};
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

/// LT-10: `id` will never resolve again: its slot has moved on to a later
/// generation, or it was retired at this one (a freed slot whose generation
/// cannot be bumped is never reused).
spec fn slot_dead(slots: Seq<Slot>, free: Seq<u32>, id: NodeId) -> bool {
    &&& (id.index as int) < slots.len()
    &&& (id.generation < slots[id.index as int].generation || (id.generation
        == slots[id.index as int].generation && slots[id.index as int].node is None
        && !free.contains(id.index)))
}

spec fn dead_of(slots: Seq<Slot>, free: Seq<u32>) -> ISet<NodeId> {
    ISet::new(|id: NodeId| slot_dead(slots, free, id))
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

    /// LT-10: the IDs that will never resolve again in this arena or in any
    /// arena an edit makes from it. An ID is dead once its slot was freed.
    pub(crate) closed spec fn dead(self) -> ISet<NodeId> {
        dead_of(self.slots@, self.free@)
    }

    /// LT-10: this arena comes after `old`: every ID that was dead still
    /// is, and every node that is gone is dead. So a stale ID never
    /// resolves again, and no later node is given an ID that was used.
    pub(crate) open spec fn aged(self, old: Arena) -> bool {
        &&& forall|n: NodeId| #[trigger] old.dead().contains(n) ==> self.dead().contains(n)
        &&& forall|n: NodeId| #[trigger]
            old@.nodes.contains_key(n) ==> self@.nodes.contains_key(n) || self.dead().contains(n)
    }

    /// LT-10: a dead ID names no live node.
    pub(crate) proof fn lemma_dead_not_live(self)
        ensures
            forall|n: NodeId| #[trigger] self.dead().contains(n) ==> !self@.nodes.contains_key(n),
    {
    }

    /// The docks' sizes and visibility are recorded for the three docks
    /// alone, never for the centre (LT-54 writes them as the description's).
    pub(crate) proof fn lemma_dock_domains(self)
        ensures
            forall|r: Region| #[trigger] self@.dock_size.contains_key(r) <==> r !is Centre,
            forall|r: Region| #[trigger] self@.dock_visibility.contains_key(r) <==> r !is Centre,
    {
    }

    /// Live nodes, none twice, are at most `u32::MAX`: each holds a slot
    /// of its own, and the slots are that many at most (LT-54).
    pub(crate) proof fn lemma_live_count(self, ids: Seq<NodeId>)
        requires
            self.repr_ok(),
            ids.no_duplicates(),
            forall|i: int| 0 <= i < ids.len() ==> self@.nodes.contains_key(#[trigger] ids[i]),
        ensures
            ids.len() <= u32::MAX,
    {
        let ints = ids.map_values(|n: NodeId| n.index as int);
        assert forall|i: int, j: int|
            0 <= i < ints.len() && 0 <= j < ints.len() && i != j implies ints[i] != ints[j] by {
            assert(self@.nodes.contains_key(ids[i]));
            assert(self@.nodes.contains_key(ids[j]));
            if ints[i] == ints[j] {
                assert(ids[i].generation == ids[j].generation);
                assert(ids[i] == ids[j]);
            }
        }
        ints.unique_seq_to_set();
        let n = self.slots@.len() as int;
        let range = vstd::set_lib::set_int_range(0, n);
        vstd::set_lib::lemma_int_range(0, n);
        assert forall|x: int| #[trigger] ints.to_set().contains(x) implies range.contains(x) by {
            let i = choose|i: int| 0 <= i < ints.len() && ints[i] == x;
            assert(self@.nodes.contains_key(ids[i]));
        }
        vstd::set_lib::lemma_len_subset(ints.to_set(), range);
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
            final(self).dead() == before.dead(),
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
            assert(dead_of(self.slots@, self.free@) =~= dead_of(before.slots@, before.free@));
        }
    }

    /// Sets a live node's parent.
    pub(crate) fn set_parent(&mut self, id: NodeId, p: Option<NodeId>)
        requires
            old(self).repr_ok(),
            old(self)@.nodes.contains_key(id),
        ensures
            final(self).dead() == old(self).dead(),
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
            final(self).dead() == old(self).dead(),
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
            final(self).dead() == old(self).dead(),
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
            final(self).dead() == old(self).dead(),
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
            final(self).dead() == old(self).dead(),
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
            final(self).dead() == old(self).dead(),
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
            final(self).dead() == old(self).dead(),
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
            final(self).dead() == old(self).dead(),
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
            final(self).dead() == old(self).dead(),
            match r {
                Ok(id) => {
                    &&& final(self).repr_ok()
                    &&& !old(self)@.nodes.contains_key(id)
                    &&& final(self)@ == (LayoutModel {
                        nodes: old(self)@.nodes.insert(id, node_view(n)),
                        ..old(self)@
                    })
                },
                Err(e) => e == EditError::Full && final(self)@ == old(self)@,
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
                assert(before.free@.contains(i));
                assert forall|j: u32| j != i implies (self.free@.contains(j)
                    <==> before.free@.contains(j)) by {
                    if before.free@.contains(j) {
                        let k = choose|k: int| 0 <= k < before.free@.len() && before.free@[k] == j;
                        assert(self.free@[k] == j);
                    }
                    if self.free@.contains(j) {
                        let k = choose|k: int| 0 <= k < self.free@.len() && self.free@[k] == j;
                        assert(before.free@[k] == j);
                    }
                }
                assert(dead_of(self.slots@, self.free@) =~= dead_of(before.slots@, before.free@));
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
                assert(dead_of(self.slots@, self.free@) =~= dead_of(before.slots@, before.free@));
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
            final(self).dead() == old(self).dead(),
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
                Err(e) => e == EditError::Full && final(self)@ == old(self)@,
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
            final(self).dead() == old(self).dead(),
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
                Err(e) => e == EditError::Full && final(self)@ == old(self)@,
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
            final(self).dead() == old(self).dead().insert(id),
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
                assert forall|j: u32|
                    self.free@.contains(j) <==> (before.free@.contains(j) || j == id.index) by {
                    if before.free@.contains(j) {
                        let k = choose|k: int| 0 <= k < before.free@.len() && before.free@[k] == j;
                        assert(self.free@[k] == j);
                    }
                    if j == id.index {
                        assert(self.free@[before.free@.len() as int] == j);
                    }
                    if self.free@.contains(j) {
                        let k = choose|k: int| 0 <= k < self.free@.len() && self.free@[k] == j;
                        if k < before.free@.len() {
                            assert(before.free@[k] == j);
                        }
                    }
                }
                assert(self.slots@ =~= before.slots@.update(
                    id.index as int,
                    Slot { generation: (id.generation + 1) as u32, node: None },
                ));
                assert forall|x: NodeId|
                    slot_dead(self.slots@, self.free@, x) <==> (slot_dead(
                        before.slots@,
                        before.free@,
                        x,
                    ) || x == id) by {
                    if x.index == id.index {
                        assert(self.free@[before.free@.len() as int] == id.index);
                        assert(self.free@.contains(id.index));
                        assert(before.slots@[x.index as int].node is Some);
                    } else if (x.index as int) < before.slots@.len() {
                        assert(self.slots@[x.index as int] == before.slots@[x.index as int]);
                        assert(self.free@.contains(x.index) <==> before.free@.contains(x.index));
                    }
                }
                assert(dead_of(self.slots@, self.free@) =~= dead_of(
                    before.slots@,
                    before.free@,
                ).insert(id));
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
                assert(!before.free@.contains(id.index)) by {
                    if before.free@.contains(id.index) {
                        let k = choose|k: int|
                            0 <= k < before.free@.len() && before.free@[k] == id.index;
                        assert(before.slots@[before.free@[k] as int].node is None);
                    }
                }
                assert(dead_of(self.slots@, self.free@) =~= dead_of(
                    before.slots@,
                    before.free@,
                ).insert(id));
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
            final(self).dead() == old(self).dead(),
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
            final(self).dead() == old(self).dead(),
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
            final(self).dead() == old(self).dead(),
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
            final(self).dead() == old(self).dead(),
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
            final(self).dead() == old(self).dead(),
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
            final(self).dead() == old(self).dead(),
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
            final(self).dead() == old(self).dead(),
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
            final(self).dead() == old(self).dead(),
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
            final(self).dead() == old(self).dead(),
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
            final(self).dead() == old(self).dead(),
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
            r.dead() == self.dead(),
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
            assert(dead_of(r.slots@, r.free@) =~= dead_of(self.slots@, self.free@));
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

/// LT-36: the ID a node takes when its arrangement is restored: the same
/// slot, at the slot's new generation.
spec fn regen(gens: Seq<u32>, n: NodeId) -> NodeId {
    if (n.index as int) < gens.len() {
        NodeId { index: n.index, generation: gens[n.index as int] }
    } else {
        n
    }
}

spec fn regen_fn(gens: Seq<u32>) -> spec_fn(NodeId) -> NodeId {
    |n: NodeId| regen(gens, n)
}

/// The way back from a restored node's ID to the node it was in the entry:
/// the same slot, at the generation the entry holds.
spec fn ungen(slots: Seq<Slot>, k: NodeId) -> NodeId {
    if (k.index as int) < slots.len() {
        NodeId { index: k.index, generation: slots[k.index as int].generation }
    } else {
        k
    }
}

spec fn ungen_fn(slots: Seq<Slot>) -> spec_fn(NodeId) -> NodeId {
    |k: NodeId| ungen(slots, k)
}

/// LT-36: generation `g` and free-list flag `fr` are right for slot `i` when
/// `entry` is restored over `now`. A slot that will hold a restored node
/// takes a generation greater than any it had in `now` or in `entry`. A
/// slot that held a node of `now` and holds none afterwards is bumped, or
/// retired when it cannot be. Any other slot is as it is in `now`.
spec fn gen_ok(now: Arena, entry: Arena, i: int, g: u32, fr: bool) -> bool {
    let e_in = i < entry.slots@.len();
    let n_in = i < now.slots@.len();
    if e_in && entry.slots@[i].node is Some {
        &&& !fr
        &&& g > entry.slots@[i].generation
        &&& (n_in ==> g > now.slots@[i].generation)
    } else if n_in {
        let s = now.slots@[i];
        if s.node is Some {
            if s.generation < u32::MAX {
                g == s.generation + 1 && fr
            } else {
                g == s.generation && !fr
            }
        } else {
            g == s.generation && (fr <==> now.free@.contains(i as u32))
        }
    } else {
        e_in && g == entry.slots@[i].generation && !fr
    }
}

fn regen_id(gens: &Vec<u32>, n: NodeId) -> (r: NodeId)
    ensures
        r == regen(gens@, n),
{
    let i = n.index as usize;
    if i < gens.len() {
        NodeId { index: n.index, generation: get(gens, i) }
    } else {
        n
    }
}

#[expect(
    clippy::manual_map,
    reason = "Verus has no specification for `Option::map` with a closure"
)]
fn regen_opt(gens: &Vec<u32>, n: Option<NodeId>) -> (r: Option<NodeId>)
    ensures
        r == (match n {
            Some(x) => Some(regen(gens@, x)),
            None => None,
        }),
{
    match n {
        Some(x) => Some(regen_id(gens, x)),
        None => None,
    }
}

fn regen_ids(gens: &Vec<u32>, v: &Vec<NodeId>) -> (r: Vec<NodeId>)
    ensures
        r@.len() == v@.len(),
        forall|i: int| 0 <= i < v@.len() ==> #[trigger] r@[i] == regen(gens@, v@[i]),
{
    let mut out: Vec<NodeId> = Vec::new();
    let mut i: usize = 0;
    while i < v.len()
        invariant
            i <= v@.len(),
            out@.len() == i,
            forall|j: int| 0 <= j < i ==> #[trigger] out@[j] == regen(gens@, v@[j]),
        decreases v@.len() - i,
    {
        out.push(regen_id(gens, get(v, i)));
        i += 1;
    }
    out
}

fn regen_node(gens: &Vec<u32>, n: &Node) -> (r: Node)
    ensures
        node_view(r) == rename_node(node_view(*n), regen_fn(gens@)),
{
    let kind = match &n.kind {
        Kind::Split { axis, children, weights } => Kind::Split {
            axis: *axis,
            children: regen_ids(gens, children),
            weights: vec_copy(weights),
        },
        Kind::TabGroup { panels, active, collapsed } => Kind::TabGroup {
            panels: vec_copy(panels),
            active: *active,
            collapsed: *collapsed,
        },
    };
    let r = Node { parent: regen_opt(gens, n.parent), region: n.region, depth: n.depth, kind };
    proof {
        let want = rename_node(node_view(*n), regen_fn(gens@));
        if n.kind is Split {
            assert(node_view(r).kind->children =~= want.kind->children);
        }
    }
    r
}

impl Arena {
    /// For each slot, whether it is on the free list.
    fn free_flags(&self) -> (r: Vec<bool>)
        requires
            self.repr_ok(),
        ensures
            r@.len() == self.slots@.len(),
            forall|i: int|
                0 <= i < r@.len() ==> (#[trigger] r@[i] <==> self.free@.contains(i as u32)),
    {
        let mut out: Vec<bool> = Vec::new();
        let mut i: usize = 0;
        while i < self.slots.len()
            invariant
                i <= self.slots@.len(),
                out@.len() == i,
                forall|j: int| 0 <= j < i ==> !(#[trigger] out@[j]),
            decreases self.slots@.len() - i,
        {
            out.push(false);
            i += 1;
        }
        let mut k: usize = 0;
        while k < self.free.len()
            invariant
                k <= self.free@.len(),
                self.repr_ok(),
                out@.len() == self.slots@.len(),
                forall|i: int|
                    0 <= i < out@.len() ==> (#[trigger] out@[i] <==> exists|j: int|
                        0 <= j < k && self.free@[j] == i as u32),
            decreases self.free@.len() - k,
        {
            let idx = self.free.as_slice()[k] as usize;
            let ghost prev = out@;
            super::util::vec_set(&mut out, idx, true);
            proof {
                assert forall|i: int| 0 <= i < out@.len() implies (#[trigger] out@[i] <==> exists|
                    j: int,
                |
                    0 <= j < k + 1 && self.free@[j] == i as u32) by {
                    if i == idx as int {
                        assert(self.free@[k as int] == i as u32);
                    } else {
                        assert(out@[i] == prev[i]);
                        if prev[i] {
                            let j = choose|j: int| 0 <= j < k && self.free@[j] == i as u32;
                            assert(0 <= j < k + 1);
                        }
                        if exists|j: int| 0 <= j < k + 1 && self.free@[j] == i as u32 {
                            let j = choose|j: int| 0 <= j < k + 1 && self.free@[j] == i as u32;
                            assert(j < k);
                        }
                    }
                }
            }
            k += 1;
        }
        proof {
            assert forall|i: int| 0 <= i < out@.len() implies (#[trigger] out@[i]
                <==> self.free@.contains(i as u32)) by {
                if out@[i] {
                    let j = choose|j: int| 0 <= j < self.free@.len() && self.free@[j] == i as u32;
                    assert(self.free@[j] == i as u32);
                }
                if self.free@.contains(i as u32) {
                    let j = choose|j: int| 0 <= j < self.free@.len() && self.free@[j] == i as u32;
                    assert(self.free@[j] == i as u32);
                }
            }
        }
        out
    }

    /// The generation and the free-list flag of every slot after `entry` is
    /// restored over this arena (LT-36). It fails with `Full` when a slot
    /// that must hold a restored node has no generation left.
    fn restore_gens(&self, entry: &Arena) -> (r: Result<(Vec<u32>, Vec<bool>), EditError>)
        requires
            self.repr_ok(),
            entry.repr_ok(),
        ensures
            match r {
                Ok((gens, frees)) => {
                    &&& gens@.len() == frees@.len()
                    &&& gens@.len() >= self.slots@.len()
                    &&& gens@.len() >= entry.slots@.len()
                    &&& gens@.len() <= u32::MAX
                    &&& forall|i: int|
                        0 <= i < gens@.len() ==> gen_ok(
                            *self,
                            *entry,
                            i,
                            #[trigger] gens@[i],
                            frees@[i],
                        )
                },
                Err(e) => e is Full,
            },
    {
        let nfree = self.free_flags();
        let nl = self.slots.len();
        let el = entry.slots.len();
        let len = if nl > el {
            nl
        } else {
            el
        };
        let mut gens: Vec<u32> = Vec::new();
        let mut frees: Vec<bool> = Vec::new();
        let mut i: usize = 0;
        while i < len
            invariant
                i <= len,
                len == (if nl > el {
                    nl
                } else {
                    el
                }),
                nl == self.slots@.len(),
                el == entry.slots@.len(),
                gens@.len() == i,
                frees@.len() == i,
                nfree@.len() == nl,
                forall|j: int|
                    0 <= j < nfree@.len() ==> (#[trigger] nfree@[j] <==> self.free@.contains(
                        j as u32,
                    )),
                forall|j: int|
                    0 <= j < i ==> gen_ok(*self, *entry, j, #[trigger] gens@[j], frees@[j]),
            decreases len - i,
        {
            let e_live = i < el && entry.slots.as_slice()[i].node.is_some();
            if e_live {
                let ge = entry.slots.as_slice()[i].generation;
                let base = if i < nl {
                    let gn = self.slots.as_slice()[i].generation;
                    if gn > ge {
                        gn
                    } else {
                        ge
                    }
                } else {
                    ge
                };
                if base == u32::MAX {
                    return Err(EditError::Full);
                }
                gens.push(base + 1);
                frees.push(false);
            } else if i < nl {
                let s = &self.slots.as_slice()[i];
                if s.node.is_some() {
                    if s.generation < u32::MAX {
                        gens.push(s.generation + 1);
                        frees.push(true);
                    } else {
                        gens.push(s.generation);
                        frees.push(false);
                    }
                } else {
                    gens.push(s.generation);
                    frees.push(get(&nfree, i));
                }
            } else {
                gens.push(entry.slots.as_slice()[i].generation);
                frees.push(false);
            }
            i += 1;
        }
        Ok((gens, frees))
    }

    /// The slots and the free list of the restored arena: each node of
    /// `entry` in its slot under its new ID, and every other slot empty.
    #[expect(
        clippy::collapsible_if,
        reason = "Verus does not support the let chain clippy asks for"
    )]
    fn restore_slots(entry: &Arena, gens: &Vec<u32>, frees: &Vec<bool>) -> (r: (
        Vec<Slot>,
        Vec<u32>,
    ))
        requires
            gens@.len() == frees@.len(),
            entry.slots@.len() <= gens@.len() <= u32::MAX,
        ensures
            r.0@.len() == gens@.len(),
            forall|i: int|
                0 <= i < gens@.len() ==> {
                    let s = #[trigger] r.0@[i];
                    let e_live = i < entry.slots@.len() && entry.slots@[i].node is Some;
                    &&& s.generation == gens@[i]
                    &&& (s.node is Some <==> e_live)
                    &&& (e_live ==> node_view(s.node.unwrap()) == rename_node(
                        node_view(entry.slots@[i].node.unwrap()),
                        regen_fn(gens@),
                    ))
                },
            r.1@.no_duplicates(),
            forall|j: u32| r.1@.contains(j) <==> (j as int) < gens@.len() && frees@[j as int],
    {
        let len = gens.len();
        let mut slots: Vec<Slot> = Vec::new();
        let mut free: Vec<u32> = Vec::new();
        let mut i: usize = 0;
        while i < len
            invariant
                i <= len,
                len == gens@.len(),
                gens@.len() == frees@.len(),
                entry.slots@.len() <= gens@.len() <= u32::MAX,
                slots@.len() == i,
                forall|j: int|
                    0 <= j < i ==> {
                        let s = #[trigger] slots@[j];
                        let e_live = j < entry.slots@.len() && entry.slots@[j].node is Some;
                        &&& s.generation == gens@[j]
                        &&& (s.node is Some <==> e_live)
                        &&& (e_live ==> node_view(s.node.unwrap()) == rename_node(
                            node_view(entry.slots@[j].node.unwrap()),
                            regen_fn(gens@),
                        ))
                    },
                forall|a: int, b: int|
                    0 <= a < b < free@.len() ==> (#[trigger] free@[a]) < (#[trigger] free@[b]),
                forall|j: u32| free@.contains(j) <==> (j as int) < i && frees@[j as int],
            decreases len - i,
        {
            let mut node: Option<Node> = None;
            if i < entry.slots.len() {
                if let Some(n) = &entry.slots.as_slice()[i].node {
                    node = Some(regen_node(gens, n));
                }
            }
            slots.push(Slot { generation: get(gens, i), node });
            let ghost prev = free@;
            match u32::try_from(i) {
                Ok(index) if get(frees, i) => {
                    free.push(index);
                    proof {
                        assert forall|j: u32|
                            free@.contains(j) <==> (j as int) < i + 1 && frees@[j as int] by {
                            if free@.contains(j) {
                                let k = choose|k: int| 0 <= k < free@.len() && free@[k] == j;
                                if k < prev.len() {
                                    assert(prev[k] == j);
                                    assert(prev.contains(j));
                                }
                            }
                            if (j as int) < i + 1 && frees@[j as int] {
                                if (j as int) < i {
                                    assert(prev.contains(j));
                                    let k = choose|k: int| 0 <= k < prev.len() && prev[k] == j;
                                    assert(free@[k] == j);
                                } else {
                                    assert(free@[prev.len() as int] == j);
                                }
                            }
                        }
                        assert forall|a: int, b: int| 0 <= a < b < free@.len() implies (
                        #[trigger] free@[a]) < (#[trigger] free@[b]) by {
                            if b == prev.len() {
                                assert(prev.contains(prev[a]));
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
                0 <= a < free@.len() && 0 <= b < free@.len() && a != b implies free@[a]
                != free@[b] by {
                if a < b {
                    assert(free@[a] < free@[b]);
                } else {
                    assert(free@[b] < free@[a]);
                }
            }
        }
        (slots, free)
    }

    /// LT-36: the arrangement of `entry`, restored over this arena under
    /// new IDs. Every restored node keeps its slot and takes a generation
    /// greater than any its slot had here or in `entry`, so no ID that was
    /// live or dead here names a restored node (LT-10), and every node of
    /// this arena is dead in the result. It fails with `Full` when a slot
    /// has no generation left.
    pub(crate) fn restore(&self, entry: &Arena) -> (r: Result<Arena, EditError>)
        requires
            self.repr_ok(),
            entry.repr_ok(),
            entry@.wf(),
        ensures
            match r {
                Ok(a) => {
                    &&& a.repr_ok()
                    &&& a@.wf()
                    &&& a.aged(*self)
                    &&& exists|f: spec_fn(NodeId) -> NodeId, inv: spec_fn(NodeId) -> NodeId|
                     #[trigger]
                        renames(entry@, f, inv) && a@ == rename(entry@, f, inv)
                    &&& forall|n: NodeId| #[trigger]
                        a@.nodes.contains_key(n) ==> !self@.nodes.contains_key(n)
                            && !self.dead().contains(n)
                    &&& forall|n: NodeId| #[trigger]
                        self@.nodes.contains_key(n) ==> a.dead().contains(n)
                },
                Err(e) => e is Full,
            },
    {
        let (gens, frees) = match self.restore_gens(entry) {
            Ok(x) => x,
            Err(e) => {
                return Err(e);
            },
        };
        let (slots, free) = Self::restore_slots(entry, &gens, &frees);
        let mut panels: Vec<PanelEntry> = Vec::new();
        let mut i: usize = 0;
        while i < entry.panels.len()
            invariant
                i <= entry.panels@.len(),
                panels@.len() == i,
                forall|j: int|
                    0 <= j < i ==> #[trigger] panels@[j] == (PanelEntry {
                        group: regen(gens@, entry.panels@[j].group),
                        ..entry.panels@[j]
                    }),
            decreases entry.panels@.len() - i,
        {
            let e = entry.panels.as_slice()[i];
            panels.push(
                PanelEntry {
                    id: e.id,
                    facts: e.facts,
                    opened_by: e.opened_by,
                    group: regen_id(&gens, e.group),
                },
            );
            i += 1;
        }
        let mut links: Vec<Link> = Vec::new();
        let mut k: usize = 0;
        while k < entry.links.len()
            invariant
                k <= entry.links@.len(),
                links@.len() == k,
                forall|j: int|
                    0 <= j < k ==> #[trigger] links@[j] == rename_link(
                        entry.links@[j],
                        regen_fn(gens@),
                    ),
            decreases entry.links@.len() - k,
        {
            let l = match entry.links.as_slice()[k] {
                Link::Target { from, to } => Link::Target { from, to: regen_id(&gens, to) },
                Link::Filter { from, to } => Link::Filter { from, to },
            };
            links.push(l);
            k += 1;
        }
        let a = Arena {
            slots,
            free,
            centre: regen_id(&gens, entry.centre),
            left: Dock {
                root: regen_opt(&gens, entry.left.root),
                size: entry.left.size,
                visibility: entry.left.visibility,
            },
            right: Dock {
                root: regen_opt(&gens, entry.right.root),
                size: entry.right.size,
                visibility: entry.right.visibility,
            },
            bottom: Dock {
                root: regen_opt(&gens, entry.bottom.root),
                size: entry.bottom.size,
                visibility: entry.bottom.visibility,
            },
            panels,
            links,
            focus: regen_id(&gens, entry.focus),
            zoomed: regen_opt(&gens, entry.zoomed),
            mru: regen_ids(&gens, &entry.mru),
        };
        proof {
            assert(restored_from(*entry, a, gens@));
            assert forall|k: int| 0 <= k < a.free@.len() implies (#[trigger] a.free@[k] as int)
                < a.slots@.len() && a.slots@[a.free@[k] as int].node is None by {
                let j = a.free@[k];
                assert(a.free@.contains(j));
                assert(gen_ok(*self, *entry, j as int, gens@[j as int], frees@[j as int]));
                let s = a.slots@[j as int];
            }
            lemma_restore_model(*entry, a, gens@);
            lemma_restore_aged(*self, *entry, a, gens@, frees@);
            let f = regen_fn(gens@);
            let inv = ungen_fn(entry.slots@);
            lemma_rename_wf(entry@, f, inv);
            assert(renames(entry@, f, inv) && a@ == rename(entry@, f, inv));
        }
        Ok(a)
    }
}

/// The restored arena's fields are the entry's under the new IDs.
spec fn restored_from(entry: Arena, a: Arena, gens: Seq<u32>) -> bool {
    &&& entry.slots@.len() <= gens.len()
    &&& a.slots@.len() == gens.len()
    &&& forall|i: int|
        0 <= i < gens.len() ==> {
            let s = #[trigger] a.slots@[i];
            let e_live = i < entry.slots@.len() && entry.slots@[i].node is Some;
            &&& s.generation == gens[i]
            &&& (s.node is Some <==> e_live)
            &&& (e_live ==> node_view(s.node.unwrap()) == rename_node(
                node_view(entry.slots@[i].node.unwrap()),
                regen_fn(gens),
            ))
        }
    &&& a.centre == regen(gens, entry.centre)
    &&& a.left == (Dock {
        root: match entry.left.root {
            Some(x) => Some(regen(gens, x)),
            None => None,
        },
        ..entry.left
    })
    &&& a.right == (Dock {
        root: match entry.right.root {
            Some(x) => Some(regen(gens, x)),
            None => None,
        },
        ..entry.right
    })
    &&& a.bottom == (Dock {
        root: match entry.bottom.root {
            Some(x) => Some(regen(gens, x)),
            None => None,
        },
        ..entry.bottom
    })
    &&& a.panels@.len() == entry.panels@.len()
    &&& forall|j: int|
        0 <= j < a.panels@.len() ==> #[trigger] a.panels@[j] == (PanelEntry {
            group: regen(gens, entry.panels@[j].group),
            ..entry.panels@[j]
        })
    &&& a.links@.len() == entry.links@.len()
    &&& forall|j: int|
        0 <= j < a.links@.len() ==> #[trigger] a.links@[j] == rename_link(
            entry.links@[j],
            regen_fn(gens),
        )
    &&& a.focus == regen(gens, entry.focus)
    &&& a.zoomed == (match entry.zoomed {
        Some(x) => Some(regen(gens, x)),
        None => None,
    })
    &&& a.mru@.len() == entry.mru@.len()
    &&& forall|j: int| 0 <= j < a.mru@.len() ==> #[trigger] a.mru@[j] == regen(gens, entry.mru@[j])
}

/// LT-36: the restored arena represents the entry's arrangement, renamed.
proof fn lemma_restore_model(entry: Arena, a: Arena, gens: Seq<u32>)
    requires
        entry.repr_ok(),
        entry@.wf(),
        restored_from(entry, a, gens),
    ensures
        ids_distinct(a.panels@),
        renames(entry@, regen_fn(gens), ungen_fn(entry.slots@)),
        a@ == rename(entry@, regen_fn(gens), ungen_fn(entry.slots@)),
{
    let e = entry@;
    let f = regen_fn(gens);
    let inv = ungen_fn(entry.slots@);
    let want = rename(e, f, inv);
    assert forall|n: NodeId| #[trigger] e.nodes.contains_key(n) implies inv(f(n)) == n by {}
    // The trees.
    assert forall|k: NodeId| a@.nodes.contains_key(k) <==> want.nodes.contains_key(k) by {
        if a@.nodes.contains_key(k) {
            let s = a.slots@[k.index as int];
        }
    }
    assert forall|k: NodeId| a@.nodes.contains_key(k) implies a@.nodes[k] == want.nodes[k] by {
        let s = a.slots@[k.index as int];
    }
    assert(a@.nodes =~= want.nodes);
    assert(a@.roots =~= want.roots);
    assert(a@.dock_size =~= want.dock_size);
    assert(a@.dock_visibility =~= want.dock_visibility);
    // The panel records.
    assert forall|x: int, y: int|
        0 <= x < a.panels@.len() && 0 <= y < a.panels@.len() && x != y implies (
    #[trigger] a.panels@[x]).id != (#[trigger] a.panels@[y]).id by {
        assert(entry.panels@[x].id != entry.panels@[y].id);
    }
    assert forall|p: PanelId| has_entry(a.panels@, p) <==> has_entry(entry.panels@, p) by {
        if has_entry(a.panels@, p) {
            let j = choose|j: int| 0 <= j < a.panels@.len() && (#[trigger] a.panels@[j]).id == p;
            assert(entry.panels@[j].id == p);
        }
        if has_entry(entry.panels@, p) {
            let j = choose|j: int|
                0 <= j < entry.panels@.len() && (#[trigger] entry.panels@[j]).id == p;
            assert(a.panels@[j].id == p);
        }
    }
    assert forall|p: PanelId| has_entry(a.panels@, p) implies info_view(a.panels@)[p]
        == want.info[p] by {
        let j = choose|j: int| 0 <= j < a.panels@.len() && (#[trigger] a.panels@[j]).id == p;
        lemma_entry_index(a.panels@, j);
        assert(entry.panels@[j].id == p);
        lemma_entry_index(entry.panels@, j);
    }
    assert(a@.info =~= want.info);
    // The links.
    super::repair::lemma_links_ok(e);
    assert forall|l: Link| a@.links.contains(l) <==> want.links.contains(l) by {
        if a.links@.contains(l) {
            let j = choose|j: int| 0 <= j < a.links@.len() && a.links@[j] == l;
            let l0 = entry.links@[j];
            assert(entry.links@.contains(l0));
            assert(e.links.contains(l0));
            assert(e.link_ok(l0));
            assert(a.links@[j] == rename_link(l0, f));
            match l0 {
                Link::Target { from, to } => {
                    assert(e.nodes.contains_key(to));
                    assert(inv(f(to)) == to);
                },
                Link::Filter { .. } => {},
            }
            assert(rename_link(l, inv) == l0);
        }
        if want.links.contains(l) {
            let l0 = rename_link(l, inv);
            assert(entry.links@.contains(l0));
            let j = choose|j: int| 0 <= j < entry.links@.len() && entry.links@[j] == l0;
            assert(a.links@[j] == rename_link(entry.links@[j], f));
            assert(a.links@[j] == l);
        }
    }
    assert(a@.links =~= want.links);
    assert(a@.mru =~= want.mru);
}

/// LT-10, LT-36: the restored arena comes after `now`: every ID that was
/// dead in `now` is dead in it, every node of `now` is dead in it, and no
/// restored node has an ID that was live or dead in `now`.
proof fn lemma_restore_aged(now: Arena, entry: Arena, a: Arena, gens: Seq<u32>, frees: Seq<bool>)
    requires
        now.repr_ok(),
        gens.len() == frees.len(),
        gens.len() >= now.slots@.len(),
        gens.len() >= entry.slots@.len(),
        forall|i: int| 0 <= i < gens.len() ==> gen_ok(now, entry, i, #[trigger] gens[i], frees[i]),
        restored_from(entry, a, gens),
        forall|j: u32| a.free@.contains(j) <==> (j as int) < gens.len() && frees[j as int],
    ensures
        a.aged(now),
        forall|n: NodeId| #[trigger]
            a@.nodes.contains_key(n) ==> !now@.nodes.contains_key(n) && !now.dead().contains(n),
        forall|n: NodeId| #[trigger] now@.nodes.contains_key(n) ==> a.dead().contains(n),
{
    assert forall|x: NodeId| #[trigger] now.dead().contains(x) implies a.dead().contains(x) by {
        let i = x.index as int;
        assert(gen_ok(now, entry, i, gens[i], frees[i]));
        let s = a.slots@[i];
        assert(a.free@.contains(x.index) <==> frees[i]);
    }
    assert forall|x: NodeId| #[trigger] now@.nodes.contains_key(x) implies a.dead().contains(x) by {
        let i = x.index as int;
        assert(gen_ok(now, entry, i, gens[i], frees[i]));
        let s = a.slots@[i];
        assert(a.free@.contains(x.index) <==> frees[i]);
        assert(!now.free@.contains(x.index)) by {
            if now.free@.contains(x.index) {
                let k = choose|k: int| 0 <= k < now.free@.len() && now.free@[k] == x.index;
                assert(now.slots@[now.free@[k] as int].node is None);
            }
        }
    }
    assert forall|k: NodeId| #[trigger] a@.nodes.contains_key(k) implies !now@.nodes.contains_key(k)
        && !now.dead().contains(k) by {
        let i = k.index as int;
        let s = a.slots@[i];
        assert(gen_ok(now, entry, i, gens[i], frees[i]));
    }
}

} // verus!
verus! {

/// LT-12: the slot at arena index `k` holds what description `d` says of
/// the node there.
spec fn slot_ok(s: Slot, d: LayoutSpec, k: int) -> bool {
    s.generation == 0 && s.node is Some && node_view(s.node.unwrap()) == desc_node(d, k)
}

/// LT-12: every slot so far holds what the description says.
spec fn slots_ok(slots: Seq<Slot>, d: LayoutSpec) -> bool {
    forall|k: int| 0 <= k < slots.len() ==> slot_ok(#[trigger] slots[k], d, k)
}

/// LT-12: the entry at index `k` of the panel table is what description `d`
/// says of the panel there.
spec fn entry_ok(e: PanelEntry, d: LayoutSpec, k: int) -> bool {
    e.id == panel_id(k) && entry_view(e) == desc_panel(d, k)
}

/// LT-12: every entry so far is what the description says.
spec fn entries_ok(panels: Seq<PanelEntry>, d: LayoutSpec) -> bool {
    forall|k: int| 0 <= k < panels.len() ==> entry_ok(#[trigger] panels[k], d, k)
}

/// The description of region `r`.
fn region_ref(d: &LayoutDesc, r: Region) -> (x: &RegionDesc)
    ensures
        x@ == region_desc(d@, r),
{
    match r {
        Region::Centre => &d.centre,
        Region::Left => &d.left,
        Region::Right => &d.right,
        Region::Bottom => &d.bottom,
    }
}

/// Whether the tables are small enough to number.
fn sizes_fit(d: &LayoutDesc) -> (r: bool)
    ensures
        r == sizes_ok(d@),
{
    let nodes = d.centre.nodes.len() as u128 + d.left.nodes.len() as u128
        + d.right.nodes.len() as u128 + d.bottom.nodes.len() as u128;
    let panels = d.centre.panels.len() as u128 + d.left.panels.len() as u128
        + d.right.panels.len() as u128 + d.bottom.panels.len() as u128;
    nodes <= 0xFFFF_FFFF && panels < 0xFFFF_FFFF_FFFF_FFFF
}

/// The arena index of the first node of region `r`.
fn node_base_of(d: &LayoutDesc, r: Region) -> (b: usize)
    requires
        sizes_ok(d@),
    ensures
        b == node_base(d@, r),
{
    match r {
        Region::Centre => 0,
        Region::Left => d.centre.nodes.len(),
        Region::Right => d.centre.nodes.len() + d.left.nodes.len(),
        Region::Bottom => d.centre.nodes.len() + d.left.nodes.len() + d.right.nodes.len(),
    }
}

/// The index, among all panels, of the first panel of region `r`.
fn panel_base_of(d: &LayoutDesc, r: Region) -> (b: u64)
    requires
        sizes_ok(d@),
    ensures
        b == panel_base(d@, r),
{
    match r {
        Region::Centre => 0,
        Region::Left => d.centre.panels.len() as u64,
        Region::Right => d.centre.panels.len() as u64 + d.left.panels.len() as u64,
        Region::Bottom => d.centre.panels.len() as u64 + d.left.panels.len() as u64
            + d.right.panels.len() as u64,
    }
}

/// The ID of the node at arena index `k` of a loaded workspace.
fn node_at(k: usize) -> (r: NodeId)
    requires
        k <= u32::MAX,
    ensures
        r == node_id(k as int),
{
    match u32::try_from(k) {
        Ok(index) => NodeId { index, generation: 0 },
        Err(_) => NodeId { index: 0, generation: 0 },
    }
}

/// The ID of the panel at index `k` of a loaded workspace.
fn panel_at(k: u64) -> (r: PanelId)
    ensures
        r == panel_id(k as int),
{
    PanelId { raw: k }
}

/// The ID a node reference means, when it is in range.
fn node_ref(d: &LayoutDesc, n: NodeRef) -> (r: Option<NodeId>)
    requires
        sizes_ok(d@),
    ensures
        r is Some <==> node_ref_ok(d@, n),
        r matches Some(id) ==> id == node_of(d@, n),
{
    if n.index < region_ref(d, n.region).nodes.len() {
        Some(node_at(node_base_of(d, n.region) + n.index))
    } else {
        None
    }
}

/// The ID a panel reference means, when it is in range.
pub(crate) fn panel_ref(d: &LayoutDesc, p: PanelRef) -> (r: Option<PanelId>)
    requires
        sizes_ok(d@),
    ensures
        r is Some <==> panel_ref_ok(d@, p),
        r matches Some(id) ==> id == panel_of(d@, p),
{
    if p.index < region_ref(d, p.region).panels.len() {
        Some(panel_at(panel_base_of(d, p.region) + p.index as u64))
    } else {
        None
    }
}

/// The parent a node's description names, when it is in range.
#[expect(
    clippy::option_option,
    reason = "the outer option says whether the index is in range, the inner whether one is given"
)]
fn parent_from(parent: Option<usize>, nb: usize, nodes: usize) -> (r: Option<Option<NodeId>>)
    requires
        nb + nodes <= u32::MAX,
    ensures
        r is Some <==> (parent is Some ==> parent.unwrap() < nodes),
        r matches Some(up) ==> up == parent_of(parent, nb as int),
{
    match parent {
        Some(p) => if p < nodes {
            Some(Some(node_at(nb + p)))
        } else {
            None
        },
        None => Some(None),
    }
}

/// The children a split's description names, when they are in range.
fn children_from(children: &Vec<usize>, nb: usize, nodes: usize) -> (r: Option<Vec<NodeId>>)
    requires
        nb + nodes <= u32::MAX,
    ensures
        r is Some <==> forall|j: int| 0 <= j < children@.len() ==> #[trigger] children@[j] < nodes,
        r matches Some(v) ==> v@ == Seq::new(children@.len(), |j: int| node_id(nb + children@[j])),
{
    let mut ids: Vec<NodeId> = Vec::new();
    let mut j: usize = 0;
    while j < children.len()
        invariant
            j <= children@.len(),
            nb + nodes <= u32::MAX,
            ids@.len() == j,
            forall|x: int| 0 <= x < j ==> #[trigger] children@[x] < nodes,
            forall|x: int| 0 <= x < j ==> #[trigger] ids@[x] == node_id(nb + children@[x]),
        decreases children@.len() - j,
    {
        let c = get(children, j);
        if c >= nodes {
            proof {
                assert(!(children@[j as int] < nodes));
            }
            return None;
        }
        ids.push(node_at(nb + c));
        j += 1;
    }
    proof {
        assert(ids@ =~= Seq::new(children@.len(), |j: int| node_id(nb + children@[j])));
    }
    Some(ids)
}

/// The tabs a group's description names, when they are in range.
fn tabs_from(tabs: &Vec<usize>, pb: u64, panels: usize) -> (r: Option<Vec<PanelId>>)
    requires
        pb + panels < u64::MAX,
    ensures
        r is Some <==> forall|j: int| 0 <= j < tabs@.len() ==> #[trigger] tabs@[j] < panels,
        r matches Some(v) ==> v@ == Seq::new(tabs@.len(), |j: int| panel_id(pb + tabs@[j])),
{
    let mut ids: Vec<PanelId> = Vec::new();
    let mut j: usize = 0;
    while j < tabs.len()
        invariant
            j <= tabs@.len(),
            pb + panels < u64::MAX,
            ids@.len() == j,
            forall|x: int| 0 <= x < j ==> #[trigger] tabs@[x] < panels,
            forall|x: int| 0 <= x < j ==> #[trigger] ids@[x] == panel_id(pb + tabs@[x]),
        decreases tabs@.len() - j,
    {
        let c = get(tabs, j);
        if c >= panels {
            proof {
                assert(!(tabs@[j as int] < panels));
            }
            return None;
        }
        ids.push(panel_at(pb + c as u64));
        j += 1;
    }
    proof {
        assert(ids@ =~= Seq::new(tabs@.len(), |j: int| panel_id(pb + tabs@[j])));
    }
    Some(ids)
}

/// The node a description's node means, when its indices are in range.
#[expect(clippy::question_mark, reason = "Verus's API-safety check rejects the `?` operator")]
fn node_from(n: &NodeDesc, r: Region, nb: usize, pb: u64, nodes: usize, panels: usize) -> (out:
    Option<Node>)
    requires
        nb + nodes <= u32::MAX,
        pb + panels < u64::MAX,
    ensures
        out is Some <==> node_refs_ok(n@, nodes as int, panels as int),
        out matches Some(x) ==> node_view(x) == node_model(n@, r, nb as int, pb as int),
{
    match n {
        NodeDesc::Split { parent, depth, axis, children, weights } => {
            let Some(up) = parent_from(*parent, nb, nodes) else {
                return None;
            };
            let Some(ids) = children_from(children, nb, nodes) else {
                return None;
            };
            Some(
                Node {
                    parent: up,
                    region: r,
                    depth: *depth,
                    kind: Kind::Split { axis: *axis, children: ids, weights: vec_copy(weights) },
                },
            )
        },
        NodeDesc::Tabs { parent, depth, panels: tabs, active, collapsed } => {
            let Some(up) = parent_from(*parent, nb, nodes) else {
                return None;
            };
            let Some(ids) = tabs_from(tabs, pb, panels) else {
                return None;
            };
            Some(
                Node {
                    parent: up,
                    region: r,
                    depth: *depth,
                    kind: Kind::TabGroup { panels: ids, active: *active, collapsed: *collapsed },
                },
            )
        },
    }
}

/// Appends the nodes of region `r` to the slots, when their indices are in
/// range.
fn push_nodes(slots: &mut Vec<Slot>, d: &LayoutDesc, r: Region) -> (ok: bool)
    requires
        sizes_ok(d@),
        old(slots)@.len() == node_base(d@, r),
        slots_ok(old(slots)@, d@),
    ensures
        ok == nodes_refs_ok(d@, r),
        ok ==> final(slots)@.len() == node_base(d@, r) + region_desc(d@, r).nodes.len() && slots_ok(
            final(slots)@,
            d@,
        ),
{
    let reg = region_ref(d, r);
    let nb = node_base_of(d, r);
    let pb = panel_base_of(d, r);
    let nodes = reg.nodes.len();
    let panels = reg.panels.len();
    let mut i: usize = 0;
    while i < nodes
        invariant
            i <= nodes,
            sizes_ok(d@),
            reg@ == region_desc(d@, r),
            nb == node_base(d@, r),
            pb == panel_base(d@, r),
            nodes == reg.nodes@.len(),
            panels == reg.panels@.len(),
            slots@.len() == nb + i,
            slots_ok(slots@, d@),
            forall|j: int|
                0 <= j < i ==> node_refs_ok(#[trigger] reg@.nodes[j], nodes as int, panels as int),
        decreases nodes - i,
    {
        let Some(node) = node_from(&reg.nodes.as_slice()[i], r, nb, pb, nodes, panels) else {
            proof {
                assert(!node_refs_ok(reg@.nodes[i as int], nodes as int, panels as int));
            }
            return false;
        };
        let ghost before = slots@;
        slots.push(Slot { generation: 0, node: Some(node) });
        proof {
            assert(node_region(d@, nb + i) == r);
            assert forall|k: int| 0 <= k < slots@.len() implies slot_ok(
                #[trigger] slots@[k],
                d@,
                k,
            ) by {
                if k < before.len() {
                    assert(slots@[k] == before[k]);
                }
            }
        }
        i += 1;
    }
    true
}

/// Appends the panels of region `r` to the panel table, when their indices
/// are in range.
fn push_panels(table: &mut Vec<PanelEntry>, d: &LayoutDesc, r: Region) -> (ok: bool)
    requires
        sizes_ok(d@),
        old(table)@.len() == panel_base(d@, r),
        entries_ok(old(table)@, d@),
    ensures
        ok == panels_refs_ok(d@, r),
        ok ==> final(table)@.len() == panel_base(d@, r) + region_desc(d@, r).panels.len()
            && entries_ok(final(table)@, d@),
{
    let reg = region_ref(d, r);
    let nb = node_base_of(d, r);
    let pb = panel_base_of(d, r);
    let nodes = reg.nodes.len();
    let panels = reg.panels.len();
    let mut i: usize = 0;
    while i < panels
        invariant
            i <= panels,
            sizes_ok(d@),
            reg@ == region_desc(d@, r),
            nb == node_base(d@, r),
            pb == panel_base(d@, r),
            nodes == reg.nodes@.len(),
            panels == reg.panels@.len(),
            table@.len() == pb + i,
            entries_ok(table@, d@),
            forall|j: int|
                0 <= j < i ==> panel_refs_ok(d@, #[trigger] reg@.panels[j], nodes as int),
        decreases panels - i,
    {
        let desc = &reg.panels.as_slice()[i];
        if desc.group >= nodes {
            proof {
                assert(!panel_refs_ok(d@, reg@.panels[i as int], nodes as int));
            }
            return false;
        }
        let opened_by = match desc.thread_of {
            Some(t) => {
                if desc.preview_of.is_some() {
                    proof {
                        assert(!panel_refs_ok(d@, reg@.panels[i as int], nodes as int));
                    }
                    return false;
                }
                let Some(of) = panel_ref(d, t) else {
                    proof {
                        assert(!panel_refs_ok(d@, reg@.panels[i as int], nodes as int));
                    }
                    return false;
                };
                Some((of, OpenedAs::Thread))
            },
            None => match desc.preview_of {
                Some(n) => {
                    let Some(of) = panel_ref(d, n) else {
                        proof {
                            assert(!panel_refs_ok(d@, reg@.panels[i as int], nodes as int));
                        }
                        return false;
                    };
                    Some((of, OpenedAs::Preview))
                },
                None => None,
            },
        };
        let entry = PanelEntry {
            id: panel_at(pb + i as u64),
            facts: desc.facts,
            opened_by,
            group: node_at(nb + desc.group),
        };
        let ghost before = table@;
        table.push(entry);
        proof {
            assert(panel_region_of(d@, pb + i) == r);
            assert forall|k: int| 0 <= k < table@.len() implies entry_ok(
                #[trigger] table@[k],
                d@,
                k,
            ) by {
                if k < before.len() {
                    assert(table@[k] == before[k]);
                }
            }
        }
        i += 1;
    }
    true
}

/// The links a description gives, when their indices are in range.
fn links_from(d: &LayoutDesc) -> (r: Option<Vec<Link>>)
    requires
        sizes_ok(d@),
    ensures
        r is Some <==> links_refs_ok(d@),
        r matches Some(v) ==> v@.len() == d@.links.len() && forall|i: int|
            0 <= i < v@.len() ==> #[trigger] v@[i] == link_of(d@, d@.links[i]),
{
    let mut out: Vec<Link> = Vec::new();
    let mut i: usize = 0;
    while i < d.links.len()
        invariant
            i <= d@.links.len(),
            sizes_ok(d@),
            out@.len() == i,
            forall|j: int| 0 <= j < i ==> link_refs_ok(d@, #[trigger] d@.links[j]),
            forall|j: int| 0 <= j < i ==> #[trigger] out@[j] == link_of(d@, d@.links[j]),
        decreases d@.links.len() - i,
    {
        let link = match get(&d.links, i) {
            LinkDesc::Target { from, to } => {
                let Some(f) = panel_ref(d, from) else {
                    proof {
                        assert(!link_refs_ok(d@, d@.links[i as int]));
                    }
                    return None;
                };
                let Some(t) = node_ref(d, to) else {
                    proof {
                        assert(!link_refs_ok(d@, d@.links[i as int]));
                    }
                    return None;
                };
                Link::Target { from: f, to: t }
            },
            LinkDesc::Filter { from, to } => {
                let Some(f) = panel_ref(d, from) else {
                    proof {
                        assert(!link_refs_ok(d@, d@.links[i as int]));
                    }
                    return None;
                };
                let Some(t) = panel_ref(d, to) else {
                    proof {
                        assert(!link_refs_ok(d@, d@.links[i as int]));
                    }
                    return None;
                };
                Link::Filter { from: f, to: t }
            },
        };
        out.push(link);
        i += 1;
    }
    Some(out)
}

/// The focus history a description gives, when its indices are in range:
/// its own, or the focused group alone.
fn mru_from(d: &LayoutDesc, focus: NodeId) -> (r: Option<Vec<NodeId>>)
    requires
        sizes_ok(d@),
        focus == node_of(d@, d.focus),
    ensures
        r is Some <==> mru_refs_ok(d@),
        r matches Some(v) ==> v@ == mru_of(d@),
{
    match &d.mru {
        None => {
            let v = one(focus);
            proof {
                assert(v@ =~= seq![focus]);
            }
            Some(v)
        },
        Some(given) => {
            let mut out: Vec<NodeId> = Vec::new();
            let mut i: usize = 0;
            while i < given.len()
                invariant
                    i <= given@.len(),
                    sizes_ok(d@),
                    d.mru == Some(*given),
                    out@.len() == i,
                    forall|j: int| 0 <= j < i ==> node_ref_ok(d@, #[trigger] given@[j]),
                    forall|j: int| 0 <= j < i ==> #[trigger] out@[j] == node_of(d@, given@[j]),
                decreases given@.len() - i,
            {
                let Some(n) = node_ref(d, get(given, i)) else {
                    proof {
                        assert(d@.mru.unwrap()[i as int] == given@[i as int]);
                        assert(!node_ref_ok(d@, d@.mru.unwrap()[i as int]));
                    }
                    return None;
                };
                out.push(n);
                i += 1;
            }
            proof {
                assert(out@ =~= Seq::new(given@.len(), |i: int| node_of(d@, given@[i])));
            }
            Some(out)
        },
    }
}

/// The root a description gives region `r`: nothing when it gives none,
/// and no answer when its index is out of range.
#[expect(
    clippy::option_option,
    reason = "the outer option says whether the index is in range, the inner whether one is given"
)]
fn root_from(d: &LayoutDesc, r: Region) -> (res: Option<Option<NodeId>>)
    requires
        sizes_ok(d@),
    ensures
        res is Some <==> root_ref_ok(d@, r),
        res matches Some(root) ==> root == match region_desc(d@, r).root {
            Some(_) => Some(desc_root(d@, r)),
            None => None,
        },
{
    let x = region_ref(d, r);
    match x.root {
        Some(i) => if i < x.nodes.len() {
            Some(Some(node_at(node_base_of(d, r) + i)))
        } else {
            None
        },
        None => Some(None),
    }
}

impl Arena {
    /// LT-12: the arena of the arrangement a description means, when every
    /// index of the description is in range. Whether that arrangement is
    /// well formed is `check_wf`'s to say.
    #[expect(clippy::question_mark, reason = "Verus's API-safety check rejects the `?` operator")]
    pub(crate) fn from_desc(d: &LayoutDesc) -> (r: Option<Arena>)
        ensures
            r is Some <==> refs_ok(d@),
            r matches Some(a) ==> a.repr_ok() && a@ == described(d@),
    {
        if !sizes_fit(d) {
            return None;
        }
        let mut slots: Vec<Slot> = Vec::new();
        if !push_nodes(&mut slots, d, Region::Centre) {
            return None;
        }
        if !push_nodes(&mut slots, d, Region::Left) {
            return None;
        }
        if !push_nodes(&mut slots, d, Region::Right) {
            return None;
        }
        if !push_nodes(&mut slots, d, Region::Bottom) {
            return None;
        }
        let mut panels: Vec<PanelEntry> = Vec::new();
        if !push_panels(&mut panels, d, Region::Centre) {
            return None;
        }
        if !push_panels(&mut panels, d, Region::Left) {
            return None;
        }
        if !push_panels(&mut panels, d, Region::Right) {
            return None;
        }
        if !push_panels(&mut panels, d, Region::Bottom) {
            return None;
        }
        let Some(Some(centre)) = root_from(d, Region::Centre) else {
            return None;
        };
        let Some(left) = root_from(d, Region::Left) else {
            return None;
        };
        let Some(right) = root_from(d, Region::Right) else {
            return None;
        };
        let Some(bottom) = root_from(d, Region::Bottom) else {
            return None;
        };
        let Some(links) = links_from(d) else {
            return None;
        };
        let Some(focus) = node_ref(d, d.focus) else {
            return None;
        };
        let Some(mru) = mru_from(d, focus) else {
            return None;
        };
        let a = Arena {
            slots,
            free: Vec::new(),
            centre,
            left: Dock { root: left, size: d.left.size, visibility: d.left.visibility },
            right: Dock { root: right, size: d.right.size, visibility: d.right.visibility },
            bottom: Dock { root: bottom, size: d.bottom.size, visibility: d.bottom.visibility },
            panels,
            links,
            focus,
            zoomed: None,
            mru,
        };
        proof {
            lemma_from_desc(a, d@);
        }
        Some(a)
    }
}

/// LT-12: an arena whose parts are what a description says is the arena of
/// the arrangement the description means.
proof fn lemma_from_desc(a: Arena, d: LayoutSpec)
    requires
        refs_ok(d),
        a.slots@.len() == node_count(d),
        slots_ok(a.slots@, d),
        a.free@.len() == 0,
        a.panels@.len() == panel_count(d),
        entries_ok(a.panels@, d),
        a.centre == desc_root(d, Region::Centre),
        a.left.root == (match d.left.root {
            Some(_) => Some(desc_root(d, Region::Left)),
            None => None,
        }),
        a.right.root == (match d.right.root {
            Some(_) => Some(desc_root(d, Region::Right)),
            None => None,
        }),
        a.bottom.root == (match d.bottom.root {
            Some(_) => Some(desc_root(d, Region::Bottom)),
            None => None,
        }),
        a.left.size == d.left.size,
        a.right.size == d.right.size,
        a.bottom.size == d.bottom.size,
        a.left.visibility == d.left.visibility,
        a.right.visibility == d.right.visibility,
        a.bottom.visibility == d.bottom.visibility,
        a.links@.len() == d.links.len(),
        forall|i: int| 0 <= i < a.links@.len() ==> #[trigger] a.links@[i] == link_of(d, d.links[i]),
        a.focus == node_of(d, d.focus),
        a.zoomed is None,
        a.mru@ == mru_of(d),
    ensures
        a.repr_ok(),
        a@ == described(d),
{
    let m = described(d);
    assert(ids_distinct(a.panels@)) by {
        assert forall|i: int, j: int|
            0 <= i < a.panels@.len() && 0 <= j < a.panels@.len() && i != j implies (
        #[trigger] a.panels@[i]).id != (#[trigger] a.panels@[j]).id by {
            assert(entry_ok(a.panels@[i], d, i));
            assert(entry_ok(a.panels@[j], d, j));
        }
    }
    assert(a@.nodes =~= m.nodes) by {
        assert forall|id: NodeId| a@.nodes.contains_key(id) <==> m.nodes.contains_key(id) by {
            if (id.index as int) < a.slots@.len() {
                assert(slot_ok(a.slots@[id.index as int], d, id.index as int));
            }
        }
        assert forall|id: NodeId| a@.nodes.contains_key(id) implies a@.nodes[id] == m.nodes[id] by {
            assert(slot_ok(a.slots@[id.index as int], d, id.index as int));
        }
    }
    assert(a@.roots =~= m.roots);
    assert(a@.dock_size =~= m.dock_size);
    assert(a@.dock_visibility =~= m.dock_visibility);
    assert(a@.info =~= m.info) by {
        assert forall|p: PanelId| a@.info.contains_key(p) <==> m.info.contains_key(p) by {
            if has_entry(a.panels@, p) {
                let i = choose|i: int|
                    0 <= i < a.panels@.len() && (#[trigger] a.panels@[i]).id == p;
                assert(entry_ok(a.panels@[i], d, i));
            }
            if (p.raw as int) < panel_count(d) {
                assert(entry_ok(a.panels@[p.raw as int], d, p.raw as int));
                assert(a.panels@[p.raw as int].id == p);
            }
        }
        assert forall|p: PanelId| a@.info.contains_key(p) implies a@.info[p] == m.info[p] by {
            let k = p.raw as int;
            assert(entry_ok(a.panels@[k], d, k));
            lemma_entry_index(a.panels@, k);
        }
    }
    assert(a@.links =~= m.links) by {
        assert forall|l: Link| a@.links.contains(l) <==> m.links.contains(l) by {
            if a.links@.contains(l) {
                let i = choose|i: int| 0 <= i < a.links@.len() && a.links@[i] == l;
                assert(link_of(d, d.links[i]) == l);
            }
            if desc_has_link(d, l) {
                let i = choose|i: int|
                    0 <= i < d.links.len() && link_of(d, #[trigger] d.links[i]) == l;
                assert(a.links@[i] == l);
            }
        }
    }
}

} // verus!
