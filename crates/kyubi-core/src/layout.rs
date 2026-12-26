// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The workspace layout: regions, their layout trees, panels and links
//! (docs/verification.md, component 1; D8, D17, D29).
//!
//! [`Layout`] is the whole workspace's value. Its trees live in one flat arena
//! with generational [`NodeId`]s and one root per region. Every edit is a
//! method on [`Layout`]; an edit that returns an error leaves the layout as it
//! was (LT-2), and every edit keeps the well-formedness conditions WF-1 to
//! WF-17, which are the type invariant (LT-0, LT-1).
//!
//! The submodules follow the order of D31: `model` holds the spec model and
//! its well-formedness, `arena` the exec representation and its `View`, `tree`
//! and `repair` the private edits of the arena, `geometry` the integer
//! geometry, and `read`, `edit`, `focus` and `keyboard` the public methods.
//! `lemmas` holds the property lemmas that follow from the invariant alone.
#![expect(
    clippy::semicolon_if_nothing_returned,
    reason = "a `proof` block that ends a unit function is an expression to clippy, and verusfmt puts the semicolon clippy asks for on a line of its own"
)]

use vstd::prelude::*;

mod account;
mod arena;
mod background;
mod check;
mod desc;
mod describe;
mod describe_props;
mod docks;
mod drop;
mod drops;
mod edit;
mod extents;
mod focus;
mod frame;
mod geometry;
mod history;
mod homes;
mod in_place;
mod keyboard;
mod lemmas;
mod links;
mod load;
mod local;
mod model;
mod moves;
mod open;
mod ops;
mod pick;
mod pinned;
mod profile;
mod props;
mod read;
mod rects;
mod relocate;
mod rename;
mod repair;
mod reshape;
mod restore;
mod shape;
mod side;
mod sidebar;
mod tiling;
mod trace;
mod tree;
mod util;
mod weights;

pub use background::{BackgroundError, BackgroundPlan};
pub use desc::{
    LayoutDesc, LayoutSpec, LinkDesc, NodeDesc, NodeRef, NodeSpec, PanelDesc, PanelRef, RegionDesc,
    RegionSpec,
};
pub use describe::Renumbering;
pub use docks::CentreAnswer;
pub use drop::{Dragged, DropAt, DropPlan, DropZone, drop_zone};
pub use extents::{DockExtent, DockExtents, DockPress};
pub use homes::{ClosePlan, Closing, GoesBack, ViewHome};
pub use links::FilterPair;
pub use load::LoadError;
pub use model::{KindModel, LayoutModel, NodeModel, PanelInfoModel, Rect, WorkspaceModel};
pub use open::{OpenKind, OpenPlan, OpenTarget};
pub use profile::{AccountHome, ProfileError, ProfileRef, admits};
pub use rects::{Area, GroupRect};
pub use relocate::Plan;
pub use restore::{Dropped, SessionCase, SessionReport};
pub use side::{Settled, SidePlace};
pub use sidebar::{SidebarAnswer, SidebarEdit};
pub use trace::CloseTrace;
pub use weights::normalize_weights;

verus! {

/// The sum every split's weights add up to: weights are basis points.
pub const WEIGHT_TOTAL: u32 = 10_000;

/// The least weight of a split's child, 5 % of the split.
pub const MIN_WEIGHT: u32 = 500;

/// The most children a split holds.
pub const MAX_CHILDREN: usize = 20;

/// The most splits on a path from a region's root to a tab group.
pub const MAX_DEPTH: u8 = 8;

/// The side of each region's root square, in geometry units (2^40).
pub const EXTENT: u64 = 0x100_0000_0000;

/// The least stored size of a side dock, in em.
pub const DOCK_MIN_EM: u32 = 12;

/// The least stored size of the bottom dock, in lines.
pub const DOCK_MIN_LINES: u32 = 4;

/// The greatest stored size of a side dock, in em.
pub const DOCK_MAX_EM: u32 = 120;

/// The greatest stored size of the bottom dock, in lines.
pub const DOCK_MAX_LINES: u32 = 40;

/// The least width the centre is given before docks yield, in em.
pub const CENTRE_MIN_EM: u32 = 30;

/// The least height the centre is given before docks yield, in lines.
pub const CENTRE_MIN_LINES: u32 = 8;

/// The most entries of the closed-panel list.
pub const CLOSED_MAX: usize = 20;

/// The most entries of the jump list.
pub const JUMPS_MAX: usize = 100;

/// The most entries of each of the undo and redo stacks.
pub const UNDO_MAX: usize = 50;

/// A node of the arena: a slot index and the slot's generation when the node
/// was made. A freed slot bumps its generation, so a stale ID does not resolve.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct NodeId {
    index: u32,
    generation: u32,
}

impl NodeId {
    /// The slot index, as a spec value.
    pub closed spec fn spec_index(&self) -> u32 {
        self.index
    }

    /// The ID a loaded workspace gives the node at index `k` of its node
    /// tables: slot `k`, at generation zero (LT-12).
    pub closed spec fn spec_loaded(k: int) -> NodeId {
        NodeId { index: k as u32, generation: 0 }
    }

    /// The generation, as a spec value.
    pub closed spec fn spec_generation(&self) -> u32 {
        self.generation
    }

    /// The slot index.
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "the layout API contract fixes this receiver"
    )]
    pub fn index(&self) -> (r: u32)
        ensures
            r == self.spec_index(),
    {
        self.index
    }

    /// The slot's generation when this node was made.
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "the layout API contract fixes this receiver"
    )]
    pub fn generation(&self) -> (r: u32)
        ensures
            r == self.spec_generation(),
    {
        self.generation
    }

    /// Whether two IDs are the same.
    pub(crate) fn same(self, other: NodeId) -> (r: bool)
        ensures
            r == (self == other),
    {
        self.index == other.index && self.generation == other.generation
    }
}

/// A panel, unique in its workspace: allocated from a counter and never reused.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PanelId {
    raw: u64,
}

impl PanelId {
    /// The counter value, as a spec value.
    pub closed spec fn spec_raw(&self) -> u64 {
        self.raw
    }

    /// The ID a loaded workspace gives the panel at index `k` of its panel
    /// tables (LT-12).
    pub closed spec fn spec_loaded(k: int) -> PanelId {
        PanelId { raw: k as u64 }
    }

    /// The counter value this panel was allocated with.
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "the layout API contract fixes this receiver"
    )]
    pub fn raw(&self) -> (r: u64)
        ensures
            r == self.spec_raw(),
    {
        self.raw
    }

    /// Whether two IDs are the same.
    pub(crate) fn same(self, other: PanelId) -> (r: bool)
        ensures
            r == (self == other),
    {
        self.raw == other.raw
    }
}

/// A panel's context as the shell interns it: view kind plus context. Two
/// panels show the same thing exactly when their keys are equal.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ContextKey {
    raw: u64,
}

impl ContextKey {
    /// The interned value, as a spec value.
    pub closed spec fn spec_raw(&self) -> u64 {
        self.raw
    }

    /// Wraps an interned value.
    pub fn new(raw: u64) -> (r: ContextKey)
        ensures
            r.spec_raw() == raw,
    {
        ContextKey { raw }
    }

    /// Whether two keys are the same: the panels show the same thing
    /// (LT-19).
    pub(crate) fn same(self, other: ContextKey) -> (r: bool)
        ensures
            r == (self == other),
    {
        self.raw == other.raw
    }

    /// The interned value.
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "the layout API contract fixes this receiver"
    )]
    pub fn raw(&self) -> (r: u64)
        ensures
            r == self.spec_raw(),
    {
        self.raw
    }
}

/// An account as the shell interns it from an `acct-id`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct AcctRef {
    raw: u32,
}

impl AcctRef {
    /// The interned value, as a spec value.
    pub closed spec fn spec_raw(&self) -> u32 {
        self.raw
    }

    /// Wraps an interned value.
    pub fn new(raw: u32) -> (r: AcctRef)
        ensures
            r.spec_raw() == raw,
    {
        AcctRef { raw }
    }

    /// Whether two accounts are the same.
    pub(crate) fn same(self, other: AcctRef) -> (r: bool)
        ensures
            r == (self == other),
    {
        self.raw == other.raw
    }

    /// The interned value.
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "the layout API contract fixes this receiver"
    )]
    pub fn raw(&self) -> (r: u32)
        ensures
            r == self.spec_raw(),
    {
        self.raw
    }
}

/// The axis a split lays its children along.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// Children left to right.
    Horizontal,
    /// Children top to bottom.
    Vertical,
}

impl Axis {
    /// Whether two axes are the same.
    pub(crate) fn same(self, other: Axis) -> (r: bool)
        ensures
            r == (self == other),
    {
        matches!((self, other), (Axis::Horizontal, Axis::Horizontal) | (Axis::Vertical, Axis::Vertical))
    }
}

/// A region of the workspace: the centre or one of the three docks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Region {
    /// The free tiling centre.
    Centre,
    /// The left dock.
    Left,
    /// The right dock.
    Right,
    /// The bottom dock.
    Bottom,
}

impl Region {
    /// Whether two regions are the same.
    pub(crate) fn same(self, other: Region) -> (r: bool)
        ensures
            r == (self == other),
    {
        matches!(
            (self, other),
            (Region::Centre, Region::Centre)
                | (Region::Left, Region::Left)
                | (Region::Right, Region::Right)
                | (Region::Bottom, Region::Bottom)
        )
    }
}

/// Whether a dock is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    /// Drawn, unless the window is too small for it.
    Shown,
    /// Not drawn; its panels stay alive.
    Hidden,
    /// Drawn only while one of its groups has focus.
    AutoHide,
}

impl Visibility {
    /// Whether two visibilities are the same.
    pub(crate) fn same(self, other: Visibility) -> (r: bool)
        ensures
            r == (self == other),
    {
        matches!(
            (self, other),
            (Visibility::Shown, Visibility::Shown)
                | (Visibility::Hidden, Visibility::Hidden)
                | (Visibility::AutoHide, Visibility::AutoHide)
        )
    }
}

/// What kind of view a panel holds, as far as the layout needs to know.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PanelRole {
    /// The centre's start panel, shown when nothing else is open (D29).
    Start,
    /// A panel whose view lists things to open.
    Navigation,
    /// A room or thread timeline.
    Timeline,
    /// Any other view.
    Other,
}

/// The accounts a panel's context names.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PanelAccounts {
    /// The context names no account.
    NoAccount,
    /// The context names one account.
    One(AcctRef),
    /// The context spans all accounts.
    All,
}

/// How a panel was opened, when the opener may replace it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OpenedAs {
    /// A navigation panel's preview.
    Preview,
    /// A timeline's replaceable thread panel.
    Thread,
}

/// Where a new group goes relative to an existing one along an axis.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Left of it, or above it.
    Before,
    /// Right of it, or below it.
    After,
}

/// A direction on the screen.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Towards the left edge.
    Left,
    /// Towards the right edge.
    Right,
    /// Towards the top edge.
    Up,
    /// Towards the bottom edge.
    Down,
}

/// Where a moved panel or group goes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dest {
    /// Into this tab group, at this tab index.
    Into(NodeId, usize),
    /// Into a new group beside this one, on this side.
    Beside(NodeId, Direction),
    /// Into this region.
    Region(Region),
}

/// How a tab group is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Drawn {
    /// Not drawn.
    Hidden,
    /// Drawn as a collapsed strip.
    Strip,
    /// Drawn in full.
    Full,
}

/// A link between panels.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Link {
    /// `from` opens into tab group `to`; a timeline's is its thread place.
    Target {
        /// The navigation panel or timeline.
        from: PanelId,
        /// The tab group its opens land in.
        to: NodeId,
    },
    /// `from`'s selection filters `to`'s contents.
    Filter {
        /// The driving navigation panel.
        from: PanelId,
        /// The filtered panel.
        to: PanelId,
    },
}

/// The plain facts the layout keeps about a panel in place of identifiers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PanelFacts {
    /// The interned view kind and context.
    pub context: ContextKey,
    /// The kind of view.
    pub role: PanelRole,
    /// The accounts the context names.
    pub accounts: PanelAccounts,
    /// Whether the context names a room, thread or space.
    pub per_room: bool,
}

/// A node as the shell reads it.
#[derive(Clone, PartialEq, Eq)]
pub enum NodeView {
    /// A split.
    Split {
        /// The axis its children lie along.
        axis: Axis,
        /// Its children, in order.
        children: Vec<NodeId>,
        /// One weight per child; they sum to [`WEIGHT_TOTAL`].
        weights: Vec<u32>,
    },
    /// A tab group.
    TabGroup {
        /// Its panels, in tab order.
        panels: Vec<PanelId>,
        /// The index of the active tab.
        active: usize,
        /// Whether it is collapsed to a strip.
        collapsed: bool,
    },
}

/// Why an edit was refused. The layout is unchanged when one is returned.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditError {
    /// A node or panel ID does not name a live node or panel.
    Stale,
    /// The node is not a tab group.
    NotTabGroup,
    /// The node is not a split.
    NotSplit,
    /// The edit would move, copy or make a start panel.
    StartPanel,
    /// The panel is the start panel and the centre's only panel.
    LastPanel,
    /// Half the group's weight is below [`MIN_WEIGHT`].
    TooSmall,
    /// The new split would exceed [`MAX_DEPTH`].
    DepthLimit,
    /// The panel is its group's only panel, or the group its region's only group.
    Alone,
    /// The group is its region's root and has no parent split.
    NoSplit,
    /// The split would be left with no expanded child, or the region with no
    /// expanded group.
    LastExpanded,
    /// The dock has no tree.
    EmptyDock,
    /// No dock has a tree, or the region is not a dock.
    NoDock,
    /// The panel is neither a navigation panel nor a timeline.
    NotNavigation,
    /// The target group holds the link's own source.
    SelfTarget,
    /// The filter link would close a cycle.
    Cycle,
    /// The views do not support this filter link, or the destination kind.
    Incompatible,
    /// The closed-panel list is empty.
    NothingClosed,
    /// The undo or redo stack is empty.
    NothingToUndo,
    /// The panel counter is exhausted.
    Exhausted,
    /// The arena cannot hold another node.
    Full,
    /// A tab or child index is out of range.
    OutOfRange,
    /// The two nodes are in different regions.
    OtherRegion,
    /// The panel is not one that a view opens in place of: it is a
    /// navigation panel or a timeline (LT-57).
    NotInPlace,
}

/// A recently closed panel: its facts, the group it was in (which may be
/// stale) and its tab index there.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ClosedPanel {
    /// The panel's facts.
    pub facts: PanelFacts,
    /// The tab group it was closed from.
    pub group: NodeId,
    /// Its tab index in that group.
    pub index: usize,
}

/// The whole workspace's value: every region's layout tree, the panels, the
/// links, focus and zoom, and the histories. Its type invariant is WF-1 to
/// WF-17 of docs/verification.md.
pub struct Layout {
    arena: arena::Arena,
    closed: Vec<ClosedPanel>,
    jumps: Vec<PanelFacts>,
    jump_at: usize,
    undo: Vec<arena::Arena>,
    redo: Vec<arena::Arena>,
    next_panel: u64,
    resize_run: Option<NodeId>,
    start: ContextKey,
    profile: ProfileRef,
    _retired: Ghost<ISet<NodeId>>,
}

impl View for Layout {
    type V = WorkspaceModel;

    closed spec fn view(&self) -> WorkspaceModel {
        WorkspaceModel {
            now: self.arena@,
            closed: self.closed@,
            jumps: self.jumps@,
            jump_at: self.jump_at as nat,
            undo: Seq::new(self.undo@.len(), |i: int| self.undo@[i]@),
            redo: Seq::new(self.redo@.len(), |i: int| self.redo@[i]@),
            next_panel: self.next_panel as nat,
            resize_run: self.resize_run,
            start: self.start,
            profile: self.profile,
            retired: self._retired@,
        }
    }
}

impl Layout {
    /// The representation invariant of every arena the layout holds.
    spec fn repr_ok(self) -> bool {
        &&& self.arena.repr_ok()
        &&& forall|i: int| 0 <= i < self.undo@.len() ==> (#[trigger] self.undo@[i]).repr_ok()
        &&& forall|i: int| 0 <= i < self.redo@.len() ==> (#[trigger] self.redo@[i]).repr_ok()
        &&& forall|n: NodeId| #[trigger]
            self._retired@.contains(n) ==> self.arena.dead().contains(n)
    }

    /// WF-1 to WF-17: the model is well formed and every arena represents its
    /// model soundly.
    #[verifier::type_invariant]
    spec fn inv(self) -> bool {
        self.repr_ok() && self@.wf()
    }
}

} // verus!
verus! {

impl Layout {
    /// A workspace with one start panel in the centre, empty hidden docks
    /// at their minimum sizes, no links and empty histories (LT-0), for a
    /// window of profile `profile` (LT-48).
    pub fn single(start: ContextKey, profile: ProfileRef) -> (r: Layout)
        ensures
            model::is_single(r@, start),
            r@.profile == profile,
    {
        let p = PanelId { raw: 0 };
        let facts = PanelFacts {
            context: start,
            role: PanelRole::Start,
            accounts: PanelAccounts::NoAccount,
            per_room: false,
        };
        let (arena, _root) = arena::Arena::single(p, facts);
        proof {
            model::lemma_lt0_single_wf(arena@, _root, p, facts);
        }
        Layout {
            arena,
            closed: Vec::new(),
            jumps: Vec::new(),
            jump_at: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            next_panel: 1,
            resize_run: None,
            start,
            profile,
            _retired: Ghost(ISet::empty()),
        }
    }

    /// Installs `arena` as the current arrangement (LT-36): with `push`,
    /// the arrangement it replaces goes onto the undo stack; with
    /// `clear_redo`, the redo stack is emptied. `closed` are the panels the
    /// edit closed, in the order it closed them (LT-4). The panel that then
    /// has focus is recorded in the jump list (LT-35).
    fn commit(
        &mut self,
        arena: arena::Arena,
        next_panel: u64,
        push: bool,
        clear_redo: bool,
        resize_run: Option<NodeId>,
        closed: &Vec<ClosedPanel>,
    )
        requires
            arena.repr_ok(),
            arena@.wf(),
            arena@.panels_below(next_panel as nat),
            old(self)@.next_panel <= next_panel,
            forall|i: int| 0 <= i < closed@.len() ==> (#[trigger] closed@[i]).facts.role !is Start,
            arena.aged(old(self).arena),
        ensures
            final(self)@ == (WorkspaceModel {
                now: arena@,
                next_panel: next_panel as nat,
                undo: if push {
                    model::push_bounded(old(self)@.undo, old(self)@.now)
                } else {
                    old(self)@.undo
                },
                redo: if clear_redo {
                    Seq::empty()
                } else {
                    old(self)@.redo
                },
                closed: model::closed_all(old(self)@.closed, closed@),
                resize_run,
                jumps: model::jumps_after(old(self)@.jumps, old(self)@.jump_at, arena@),
                jump_at: model::jump_at_after(old(self)@.jumps, old(self)@.jump_at, arena@),
                retired: model::retired_after(old(self)@, arena@),
                ..old(self)@
            }),
    {
        proof {
            use_type_invariant(&*self);
        }
        let at = self.jump_at;
        self.commit_at(arena, next_panel, push, clear_redo, resize_run, closed, at);
    }

    /// [`Self::commit`] with the position in the jump list set to `at`
    /// first: `jump` moves the position and then installs the arrangement
    /// in which the entry's panel has focus, which records nothing (LT-35).
    /// Every node the new arrangement lacks is retired (LT-10).
    #[expect(
        clippy::used_underscore_binding,
        reason = "the retired set is ghost: exec code never reads it, so rustc wants the underscore"
    )]
    #[expect(
        clippy::too_many_arguments,
        reason = "`commit` with the jump position, which only `jump` sets"
    )]
    fn commit_at(
        &mut self,
        arena: arena::Arena,
        next_panel: u64,
        push: bool,
        clear_redo: bool,
        resize_run: Option<NodeId>,
        closed: &Vec<ClosedPanel>,
        at: usize,
    )
        requires
            arena.repr_ok(),
            arena@.wf(),
            arena@.panels_below(next_panel as nat),
            old(self)@.next_panel <= next_panel,
            forall|i: int| 0 <= i < closed@.len() ==> (#[trigger] closed@[i]).facts.role !is Start,
            at <= old(self)@.jumps.len(),
            arena.aged(old(self).arena),
        ensures
            final(self)@ == (WorkspaceModel {
                now: arena@,
                next_panel: next_panel as nat,
                undo: if push {
                    model::push_bounded(old(self)@.undo, old(self)@.now)
                } else {
                    old(self)@.undo
                },
                redo: if clear_redo {
                    Seq::empty()
                } else {
                    old(self)@.redo
                },
                closed: model::closed_all(old(self)@.closed, closed@),
                resize_run,
                jumps: model::jumps_after(old(self)@.jumps, at as nat, arena@),
                jump_at: model::jump_at_after(old(self)@.jumps, at as nat, arena@),
                retired: model::retired_after(old(self)@, arena@),
                ..old(self)@
            }),
    {
        proof {
            use_type_invariant(&*self);
        }
        let ghost w0 = self@;
        let ghost now = arena@;
        let ghost a_new = arena;
        proof {
            a_new.lemma_dead_not_live();
        }
        // The panel that has focus in the new arrangement (LT-35).
        let fg = arena.focus();
        proof {
            now.lemma_node(fg);
        }
        let fa = arena.active(fg);
        let fp = util::get(&arena.tabs(fg), fa);
        proof {
            now.lemma_tab(fg, fa as int);
        }
        let facts = arena.panel_facts(fp);
        let js = util::vec_copy(&self.jumps);
        let record = facts.per_room && !moves::is_start(facts.role) && (at == 0 || !util::get(
            &js,
            at - 1,
        ).context.same(facts.context));
        proof {
            assert(record == model::jump_records(w0.jumps, at as nat, facts));
        }
        self.next_panel = next_panel;
        let mut a = arena;
        core::mem::swap(&mut self.arena, &mut a);
        self._retired = Ghost(model::retired_after(w0, now));
        if push {
            let mut undo: Vec<arena::Arena> = Vec::new();
            core::mem::swap(&mut self.undo, &mut undo);
            if undo.len() >= UNDO_MAX {
                drop_oldest(&mut undo);
            }
            undo.push(a);
            proof {
                let v = Seq::new(undo@.len(), |i: int| undo@[i]@);
                assert(v =~= model::push_bounded(w0.undo, w0.now));
            }
            core::mem::swap(&mut self.undo, &mut undo);
        }
        if clear_redo {
            let mut redo: Vec<arena::Arena> = Vec::new();
            core::mem::swap(&mut self.redo, &mut redo);
        }
        self.resize_run = resize_run;
        let mut list: Vec<ClosedPanel> = Vec::new();
        core::mem::swap(&mut self.closed, &mut list);
        let mut k: usize = 0;
        while k < closed.len()
            invariant
                k <= closed@.len(),
                list@.len() <= CLOSED_MAX,
                list@ == model::closed_all(w0.closed, closed@.take(k as int)),
                forall|i: int| 0 <= i < list@.len() ==> (#[trigger] list@[i]).facts.role !is Start,
                forall|i: int|
                    0 <= i < closed@.len() ==> (#[trigger] closed@[i]).facts.role !is Start,
            decreases closed@.len() - k,
        {
            proof {
                assert(closed@.take(k as int + 1).drop_last() =~= closed@.take(k as int));
            }
            if list.len() >= CLOSED_MAX {
                let _oldest = list.pop();
            }
            util::vec_insert(&mut list, 0, util::get(closed, k));
            k += 1;
        }
        proof {
            assert(closed@.take(closed@.len() as int) =~= closed@);
        }
        core::mem::swap(&mut self.closed, &mut list);
        if record {
            let mut nj: Vec<PanelFacts> = Vec::new();
            let mut k: usize = 0;
            while k < at
                invariant
                    k <= at <= js@.len(),
                    nj@ == js@.take(k as int),
                decreases at - k,
            {
                nj.push(util::get(&js, k));
                k += 1;
                proof {
                    assert(js@.take(k as int) =~= js@.take(k as int - 1).push(js@[k as int - 1]));
                }
            }
            if nj.len() >= JUMPS_MAX {
                let _oldest = util::vec_remove(&mut nj, 0);
            }
            nj.push(facts);
            proof {
                assert(nj@ =~= model::jumps_push(w0.jumps, at as nat, facts));
            }
            self.jump_at = 0;
            core::mem::swap(&mut self.jumps, &mut nj);
            self.jump_at = self.jumps.len();
        } else {
            self.jump_at = at;
        }
        proof {
            assert(self@.undo =~= if push {
                model::push_bounded(w0.undo, w0.now)
            } else {
                w0.undo
            });
            assert(self@.redo =~= if clear_redo {
                Seq::empty()
            } else {
                w0.redo
            });
        }
    }
}

} // verus!
verus! {

/// Removes the oldest entry of an undo stack: its first element.
fn drop_oldest(v: &mut Vec<arena::Arena>)
    requires
        old(v)@.len() >= 1,
    ensures
        final(v)@ == old(v)@.remove(0),
{
    let ghost s0 = v@;
    let mut tmp: Vec<arena::Arena> = Vec::new();
    proof {
        assert(v@ =~= s0.take(v@.len() as int));
    }
    while v.len() > 1
        invariant
            1 <= v@.len() <= s0.len(),
            v@ == s0.take(v@.len() as int),
            tmp@.len() == s0.len() - v@.len(),
            forall|j: int| 0 <= j < tmp@.len() ==> tmp@[j] == s0[s0.len() - 1 - j],
        decreases v@.len(),
    {
        let ghost before = v@;
        if let Some(a) = v.pop() {
            tmp.push(a);
        }
        proof {
            assert(v@ =~= s0.take(v@.len() as int));
        }
    }
    let _first = v.pop();
    while !tmp.is_empty()
        invariant
            v@.len() + tmp@.len() == s0.len() - 1,
            forall|j: int| 0 <= j < v@.len() ==> v@[j] == s0[j + 1],
            forall|j: int| 0 <= j < tmp@.len() ==> tmp@[j] == s0[s0.len() - 1 - j],
        decreases tmp@.len(),
    {
        if let Some(a) = tmp.pop() {
            v.push(a);
        }
    }
    proof {
        assert(v@ =~= s0.remove(0));
    }
}

} // verus!
