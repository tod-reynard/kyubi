// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The public edits of the workspace (LT-1 to LT-8, LT-14, LT-15, LT-21 to
//! LT-23, LT-26, LT-33, LT-56). Each runs on a copy of the current arrangement
//! and installs the result, so an edit that fails leaves the workspace as
//! it was (LT-2), and an edit that changes a tree, the panel set, a dock's
//! visibility or the links pushes the arrangement it replaced onto the
//! undo stack (LT-36).
use super::arena::Arena;
#[cfg(verus_only)]
use super::focus::*;
#[cfg(verus_only)]
use super::frame::*;
#[cfg(verus_only)]
use super::geometry::*;
#[cfg(verus_only)]
use super::load::not_node;
use super::local::same_weights;
#[cfg(verus_only)]
use super::local::*;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::moves::*;
#[cfg(verus_only)]
use super::ops::*;
#[cfg(verus_only)]
use super::relocate::*;
#[cfg(verus_only)]
use super::repair::*;
#[cfg(verus_only)]
use super::reshape::*;
#[cfg(verus_only)]
use super::trace::*;
#[cfg(verus_only)]
use super::tree::{beside_err, placed_beside, split_fits};
#[cfg(verus_only)]
use super::util::keep;
#[cfg(verus_only)]
use super::*;
use super::{
    Axis, ClosedPanel, Dest, Direction, EditError, Layout, NodeId, PanelFacts, PanelId, Region,
    Side, Visibility,
};
use vstd::prelude::*;

verus! {

/// The workspace after an edit that changed a tree, the panel set, a dock's
/// visibility or the links installed the arrangement `now` (LT-36): the
/// arrangement it replaced is pushed onto the undo stack, the redo stack is
/// emptied, the panel counter moves past the `new_panels` it allocated
/// (WF-9), and the panels it closed are recorded (LT-4).
pub open spec fn pushed(
    w: WorkspaceModel,
    now: LayoutModel,
    new_panels: nat,
    closed: Seq<ClosedPanel>,
) -> WorkspaceModel {
    WorkspaceModel {
        now,
        undo: push_bounded(w.undo, w.now),
        redo: Seq::empty(),
        next_panel: w.next_panel + new_panels,
        closed: closed_all(w.closed, closed),
        resize_run: None,
        jumps: jumps_after(w.jumps, w.jump_at, now),
        jump_at: jump_at_after(w.jumps, w.jump_at, now),
        retired: retired_after(w, now),
        ..w
    }
}

/// The workspace after an edit that pushes nothing (a focus move,
/// `activate`, `toggle_zoom`, a dock resize) installed the arrangement
/// `now` (LT-36).
pub open spec fn replaced(w: WorkspaceModel, now: LayoutModel) -> WorkspaceModel {
    WorkspaceModel {
        now,
        resize_run: None,
        jumps: jumps_after(w.jumps, w.jump_at, now),
        jump_at: jump_at_after(w.jumps, w.jump_at, now),
        retired: retired_after(w, now),
        ..w
    }
}

/// The workspace after `resize` of `split` installed the arrangement `now`
/// (LT-36): consecutive resizes of one split share one undo entry, the
/// arrangement before the first of them.
pub open spec fn resized(w: WorkspaceModel, now: LayoutModel, split: NodeId) -> WorkspaceModel {
    WorkspaceModel {
        now,
        undo: if w.resize_run == Some(split) {
            w.undo
        } else {
            push_bounded(w.undo, w.now)
        },
        redo: Seq::empty(),
        resize_run: Some(split),
        jumps: jumps_after(w.jumps, w.jump_at, now),
        jump_at: jump_at_after(w.jumps, w.jump_at, now),
        retired: retired_after(w, now),
        ..w
    }
}

/// The histories after an edit that closed several panels (LT-36): as
/// [`pushed`], with the panel counter at `next` and the closed panels
/// `closed` recorded.
pub open spec fn pushed_many(
    w: WorkspaceModel,
    now: LayoutModel,
    next: nat,
    closed: Seq<ClosedPanel>,
) -> WorkspaceModel {
    WorkspaceModel {
        now,
        undo: push_bounded(w.undo, w.now),
        redo: Seq::empty(),
        next_panel: next,
        closed: closed_all(w.closed, closed),
        resize_run: None,
        jumps: jumps_after(w.jumps, w.jump_at, now),
        jump_at: jump_at_after(w.jumps, w.jump_at, now),
        retired: retired_after(w, now),
        ..w
    }
}

/// An optional closed-list entry as a sequence.
pub open spec fn entry_seq(e: Option<ClosedPanel>) -> Seq<ClosedPanel> {
    match e {
        Some(x) => seq![x],
        None => Seq::empty(),
    }
}

/// One new panel when a start panel was made, none otherwise.
pub open spec fn one_if(start: Option<PanelId>) -> nat {
    if start is Some {
        1
    } else {
        0
    }
}

/// The workspace after an edit of a kind that pushes (LT-36) when the call
/// may have nothing to do (L1-17). A call that leaves the arrangement as it
/// was changes no tree, no panel, no dock's visibility and no link, so it
/// pushes nothing, keeps the redo stack and leaves the whole workspace as
/// it was; any other is [`pushed`].
pub open spec fn pushed_unless_same(w: WorkspaceModel, now: LayoutModel) -> WorkspaceModel {
    if now == w.now {
        w
    } else {
        pushed(w, now, 0, Seq::empty())
    }
}

/// Why `swap(a, b)` was refused (LT-6, LT-10): first what `a` is, then
/// what `b` is, then `Alone` for one group named twice, and `OtherRegion`
/// for two groups of different regions. Nothing else refuses a swap.
pub open spec fn swap_err(m: LayoutModel, a: NodeId, b: NodeId, e: EditError) -> bool {
    if !m.is_group(a) {
        group_err(m, a, e)
    } else if !m.is_group(b) {
        group_err(m, b, e)
    } else if a == b {
        e is Alone
    } else {
        e is OtherRegion && m.nodes[a].region != m.nodes[b].region
    }
}

/// LT-22: `collapse(g)` is refused with `LastExpanded`: `g` is its
/// region's only group, or every other child of its parent split is a
/// collapsed tab group, so that the split would keep no child that is not
/// a collapsed group (WF-14). A split among the other children is drawn,
/// and so is an expanded tab group.
pub open spec fn collapse_refused(m: LayoutModel, g: NodeId) -> bool {
    let s = m.nodes[g].parent.unwrap();
    m.nodes[g].parent is None || forall|i: int|
        0 <= i < m.children(s).len() && (#[trigger] m.children(s)[i]) != g ==> m.is_group(
            m.children(s)[i],
        ) && m.nodes[m.children(s)[i]].kind->collapsed
}

/// `close_group(g)` is refused for a live tab group `g` (LT-4, LT-33): `g`
/// is the centre's only group, so that closing its panels empties the
/// centre, and either it holds the start panel, which `close` refuses to
/// close, or the panel counter cannot give the start panel that would take
/// their place.
pub open spec fn close_group_refused(m: LayoutModel, g: NodeId, next: nat) -> bool {
    m.roots[Region::Centre] == g && (start_of(m, g) is Some || next == u64::MAX)
}

/// Why `close_group(g)` was refused (LT-4, LT-10, LT-33): `Stale` or
/// `NotTabGroup` when `g` is not a live tab group, `LastPanel` when it is
/// the centre's only group and holds the start panel, and `Exhausted` when
/// it is the centre's only group, holds no start panel and the panel
/// counter is spent. Nothing else refuses it.
pub open spec fn close_group_err(m: LayoutModel, g: NodeId, next: nat, e: EditError) -> bool {
    if !m.is_group(g) {
        group_err(m, g, e)
    } else if m.roots[Region::Centre] == g && start_of(m, g) is Some {
        e is LastPanel
    } else {
        e is Exhausted && m.roots[Region::Centre] == g && next == u64::MAX
    }
}

impl Layout {
    /// Puts a new tab group holding a new panel with `facts` before or
    /// after `group` along `axis`, in `group`'s region, and focuses it
    /// (LT-3). Returns the new panel. The new group stands beside `group`
    /// on the side asked for, every tab group that was there keeps its
    /// panels, and every split but `group`'s parent is as it was
    /// (`split_frame`).
    ///
    /// # Errors
    ///
    /// `Stale` or `NotTabGroup` when `group` is not a live tab group
    /// (LT-10), `StartPanel` when `facts` are a start panel's, `Exhausted`
    /// when the panel counter is spent, `TooSmall` when half of `group`'s
    /// weight is below the minimum, `DepthLimit` when the new split would
    /// be too deep, and `Full` when the arena cannot hold another node.
    /// The workspace is unchanged (LT-2).
    pub fn split(&mut self, group: NodeId, axis: Axis, side: Side, facts: PanelFacts) -> (r: Result<
        PanelId,
        EditError,
    >)
        ensures
            match r {
                Ok(p) => old(self)@.now.is_group(group) && split_post(
                    old(self)@.now,
                    final(self)@.now,
                    group,
                    p,
                    facts,
                    old(self)@.next_panel,
                ) && split_frame(old(self)@.now, final(self)@.now, group, p, axis, side)
                    && final(self)@ == pushed(old(self)@, final(self)@.now, 1, Seq::empty()),
                Err(e) => final(self)@ == old(self)@ && split_err(
                    old(self)@.now,
                    group,
                    facts,
                    old(self)@.next_panel,
                    e,
                ) && (old(self)@.now.is_group(group) && facts.role !is Start && old(
                    self,
                )@.next_panel < u64::MAX ==> beside_err(old(self)@.now, group, axis, e)),
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut a = self.arena.dup();
        let np = self.next_panel;
        match a.split_op(group, axis, side, facts, np) {
            Err(e) => Err(e),
            Ok(p) => {
                let closed: Vec<ClosedPanel> = Vec::new();
                self.commit(a, np + 1, true, true, None, &closed);
                Ok(p)
            },
        }
    }

    /// Moves panel `p` out of its group into a new group beside it, and
    /// focuses that group (LT-26). Returns the new group, which stands
    /// beside `p`'s old group along `axis` on the side asked for
    /// (`placed_beside`).
    ///
    /// # Errors
    ///
    /// `Stale` when `p` is not a panel of the workspace (LT-10),
    /// `StartPanel` when `p` is a start panel, `Alone` when `p` is its
    /// group's only panel, and `TooSmall`, `DepthLimit` or `Full` as for
    /// [`Layout::split`] beside `p`'s group: `TooSmall` and `DepthLimit`
    /// exactly when `split`'s rules refuse that group, `Full` only when they
    /// allow it. The workspace is unchanged (LT-2).
    pub fn split_out(&mut self, p: PanelId, axis: Axis, side: Side) -> (r: Result<
        NodeId,
        EditError,
    >)
        ensures
            match r {
                Ok(h) => old(self)@.now.info.contains_key(p) && split_out_post(
                    old(self)@.now,
                    final(self)@.now,
                    p,
                    h,
                ) && placed_beside(final(self)@.now, old(self)@.now.info[p].group, h, axis, side)
                    && split_fits(old(self)@.now, old(self)@.now.info[p].group, axis)
                    && split_out_frame(old(self)@.now, final(self)@.now, p, h, axis, side)
                    && final(self)@ == pushed(old(self)@, final(self)@.now, 0, Seq::empty()),
                Err(e) => final(self)@ == old(self)@ && split_out_err(old(self)@.now, p, axis, e),
            },
            // L1-7, in literal terms: beside a region's root group only a
            // full arena refuses the new group, and beside a group whose
            // parent split lies along `axis` with room for a child, a
            // weight below twice the minimum refuses it as too small.
            ({
                let m = old(self)@.now;
                let g = m.info[p].group;
                (m.info.contains_key(p) && m.info[p].facts.role !is Start && m.tabs(g).len() > 1)
                    ==> ((m.nodes[g].parent is None ==> (r is Ok || r == Err::<NodeId, EditError>(
                    EditError::Full,
                ))) && (m.nodes[g].parent matches Some(s) ==> ((m.nodes[s].kind->axis == axis
                    && m.children(s).len() < MAX_CHILDREN && (m.weights(s)[m.children(s).index_of(
                    g,
                )] as int) < 2 * (MIN_WEIGHT as int)) ==> r == Err::<NodeId, EditError>(
                    EditError::TooSmall,
                ))))
            }),
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut a = self.arena.dup();
        proof {
            let m = self@.now;
            if m.info.contains_key(p) {
                m.lemma_panel(p);
            }
        }
        match a.split_out_op(p, axis, side) {
            Err(e) => Err(e),
            Ok(h) => {
                let closed: Vec<ClosedPanel> = Vec::new();
                self.commit(a, self.next_panel, true, true, None, &closed);
                Ok(h)
            },
        }
    }

    /// Opens a new panel with `facts` as tab `index` of `group` and makes
    /// it the active tab (LT-3). When `group` holds the start panel, the
    /// new panel takes its place (WF-10). Returns the new panel. Only
    /// `group` changes among the nodes, and every other panel keeps its
    /// record (`insert_frame`).
    ///
    /// # Errors
    ///
    /// `Stale` or `NotTabGroup` when `group` is not a live tab group
    /// (LT-10), `StartPanel` when `facts` are a start panel's, `OutOfRange`
    /// when `index` is past the end of the group, and `Exhausted` when the
    /// panel counter is spent. The workspace is unchanged (LT-2).
    pub fn insert(&mut self, facts: PanelFacts, group: NodeId, index: usize) -> (r: Result<
        PanelId,
        EditError,
    >)
        ensures
            match r {
                Ok(p) => old(self)@.now.is_group(group) && insert_post(
                    old(self)@.now,
                    final(self)@.now,
                    group,
                    index as int,
                    p,
                    facts,
                    old(self)@.next_panel,
                ) && insert_frame(old(self)@.now, final(self)@.now, group, p) && final(self)@
                    == pushed(old(self)@, final(self)@.now, 1, Seq::empty()),
                Err(e) => final(self)@ == old(self)@ && insert_err(
                    old(self)@.now,
                    group,
                    index as int,
                    facts,
                    old(self)@.next_panel,
                    e,
                ),
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut a = self.arena.dup();
        let np = self.next_panel;
        match a.insert_op(facts, group, index, np) {
            Err(e) => Err(e),
            Ok(p) => {
                let closed: Vec<ClosedPanel> = Vec::new();
                self.commit(a, np + 1, true, true, None, &closed);
                Ok(p)
            },
        }
    }

    /// Closes panel `p` (LT-4).
    ///
    /// Exactly `p` leaves the panel set; when `p` was the centre's last
    /// panel, a fresh start panel takes its place and is returned. A group
    /// left empty is removed, a dock left empty is hidden, links are
    /// repaired (LT-18), and focus moves as LT-4 says. `p`'s facts go to
    /// the front of the closed list, and the arrangement before the edit
    /// goes onto the undo stack (LT-36).
    ///
    /// # Errors
    ///
    /// `Stale` when `p` is not a panel of the workspace (LT-10), `LastPanel`
    /// when `p` is the start panel and the centre's only panel, and
    /// `Exhausted` when a start panel is needed and the panel counter is
    /// spent. The workspace is unchanged (LT-2).
    pub fn close(&mut self, p: PanelId) -> (r: Result<Option<PanelId>, EditError>)
        ensures
            match r {
                Ok(start) => {
                    &&& old(self)@.now.info.contains_key(p)
                    &&& close_post(
                        old(self)@.now,
                        final(self)@.now,
                        p,
                        old(self)@.next_panel,
                        old(self)@.start,
                        start,
                    )
                    &&& close_frame(old(self)@.now, final(self)@.now, p)
                    &&& final(self)@ == pushed(
                        old(self)@,
                        final(self)@.now,
                        one_if(start),
                        entry_seq(close_entry(old(self)@.now, p)),
                    )
                },
                Err(e) => final(self)@ == old(self)@ && close_err(
                    old(self)@.now,
                    p,
                    old(self)@.next_panel,
                    e,
                ),
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut a = self.arena.dup();
        let np = self.next_panel;
        match a.close_op(p, np, self.start) {
            Err(e) => Err(e),
            Ok(out) => {
                let mut closed: Vec<ClosedPanel> = Vec::new();
                if let Some(e) = out.entry {
                    closed.push(e);
                }
                proof {
                    assert(closed@ =~= entry_seq(close_entry(old(self)@.now, p)));
                }
                let np2 = match out.start {
                    Some(_) => np + 1,
                    None => np,
                };
                self.commit(a, np2, true, true, None, &closed);
                Ok(out.start)
            },
        }
    }

    /// Moves panel `p` to `dest`: into a tab group at a tab index, into a
    /// new group beside a tab group, or into a region (LT-5, LT-14). The
    /// panel keeps its ID and facts and loses its mark, and its new group
    /// is focused. Returns the fresh start panel when the move emptied the
    /// centre. When `p` is already where `dest` says, nothing changes.
    ///
    /// `Dest::Region` puts `p` after the active tab of the region's most
    /// recent tab group, or makes it the single group of a dock that has no
    /// tree, which is then shown. A navigation panel that comes from a dock
    /// into the centre goes instead into a new group beside the centre's
    /// most recent group, on that group's edge nearest the dock, and
    /// becomes a tab only when that split would not fit. The links are
    /// repaired (LT-18): a target link that named a group the move removed
    /// names the group that took its place, and a link that is no longer
    /// sound is cleared.
    ///
    /// # Errors
    ///
    /// `Stale` when `p` or the destination group is not live (LT-10),
    /// `NotTabGroup` when the destination node is a split, `StartPanel`
    /// when `p` is a start panel, `OutOfRange` when the tab index is past
    /// the end, `Exhausted` when a start panel is needed and the panel
    /// counter is spent, and, when `p` gets a new group, `TooSmall`,
    /// `DepthLimit` or `Full` as for [`Layout::split`], judged after `p` has
    /// left its old one. The workspace is unchanged (LT-2).
    pub fn move_panel(&mut self, p: PanelId, dest: Dest) -> (r: Result<Option<PanelId>, EditError>)
        ensures
            match r {
                Ok(start) => {
                    &&& old(self)@.now.info.contains_key(p)
                    &&& final(self)@ == old(self)@ && start is None && plan_meets(
                        old(self)@.now,
                        p,
                        dest,
                        Plan::Noop,
                    ) || (final(self)@ == pushed(
                        old(self)@,
                        final(self)@.now,
                        one_if(start),
                        Seq::empty(),
                    ) && exists|plan: Plan|
                        #![trigger plan_meets(old(self)@.now, p, dest, plan)]
                        plan_meets(old(self)@.now, p, dest, plan) && !(plan is Noop) && beside_fits(
                            old(self)@.now,
                            p,
                            plan,
                        ) && move_post(
                            old(self)@.now,
                            final(self)@.now,
                            p,
                            plan,
                            old(self)@.next_panel,
                            old(self)@.start,
                            start,
                        ))
                },
                Err(e) => final(self)@ == old(self)@ && move_err(
                    old(self)@.now,
                    p,
                    dest,
                    old(self)@.next_panel,
                    e,
                ),
            },
            // L1-17, in literal terms: a panel moved to the tab index it
            // has leaves the workspace as it was.
            ({
                let m = old(self)@.now;
                dest matches Dest::Into(g, idx) ==> ((m.info.contains_key(p)
                    && m.info[p].facts.role !is Start && g == m.info[p].group && idx < m.tabs(
                    g,
                ).len() && m.tabs(g)[idx as int] == p) ==> (r is Ok && final(self)@ == old(self)@))
            }),
            // L1-2, in literal terms: a panel that shares its group, moved
            // beside a group whose parent split lies along the direction's
            // axis with room for a child, is refused as too small when that
            // group's weight is below twice the minimum; it does not move.
            ({
                let m = old(self)@.now;
                (m.info.contains_key(p) && m.info[p].facts.role !is Start && m.tabs(
                    m.info[p].group,
                ).len() >= 2) ==> (dest matches Dest::Beside(g, dir) ==> (m.is_group(g) ==> (
                m.nodes[g].parent matches Some(s) ==> ((m.nodes[s].kind->axis == dir_axis(dir).0
                    && m.children(s).len() < MAX_CHILDREN && (m.weights(s)[m.children(s).index_of(
                    g,
                )] as int) < 2 * (MIN_WEIGHT as int)) ==> r == Err::<Option<PanelId>, EditError>(
                    EditError::TooSmall,
                )))))
            }),
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut a = self.arena.dup();
        let np = self.next_panel;
        proof {
            if self@.now.info.contains_key(p) {
                self@.now.lemma_panel(p);
            }
        }
        match a.move_panel_op(p, dest, np, self.start) {
            Err(e) => Err(e),
            Ok(out) => {
                if out.changed {
                    let closed: Vec<ClosedPanel> = Vec::new();
                    let np2 = match out.start {
                        Some(_) => np + 1,
                        None => np,
                    };
                    self.commit(a, np2, true, true, None, &closed);
                }
                Ok(out.start)
            },
        }
    }

    /// Exchanges the positions of tab groups `a` and `b` of one region
    /// (LT-6). The panel set is unchanged; the weights and the collapsed
    /// flags stay with the positions.
    ///
    /// # Errors
    ///
    /// `Stale` or `NotTabGroup` when either is not a live tab group
    /// (LT-10), `a` judged first, `Alone` when they are the same group, and
    /// `OtherRegion` when they are in different regions. Nothing else
    /// refuses a swap. The workspace is unchanged (LT-2).
    pub fn swap(&mut self, a: NodeId, b: NodeId) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    let m = old(self)@.now;
                    &&& m.is_group(a) && m.is_group(b) && a != b
                    &&& m.nodes[a].region == m.nodes[b].region
                    &&& final(self)@.now == (LayoutModel { nodes: swap_nodes(m, a, b), ..m })
                    &&& final(self)@ == pushed(old(self)@, final(self)@.now, 0, Seq::empty())
                },
                Err(e) => final(self)@ == old(self)@ && swap_err(old(self)@.now, a, b, e),
            },
            // L1-6, in literal terms: two tab groups that are children of
            // one split are always swapped.
            old(self)@.now.is_group(a) && old(self)@.now.is_group(b) && a != b && old(
                self,
            )@.now.nodes[a].parent is Some && old(self)@.now.nodes[a].parent == old(
                self,
            )@.now.nodes[b].parent ==> r is Ok,
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        proof {
            let m = self@.now;
            if m.is_group(a) && m.is_group(b) {
                m.lemma_node(a);
                m.lemma_node(b);
            }
        }
        if let Err(e) = arena.swap_op(a, b) {
            Err(e)
        } else {
            let closed: Vec<ClosedPanel> = Vec::new();
            self.commit(arena, self.next_panel, true, true, None, &closed);
            Ok(())
        }
    }

    /// Exchanges tab group `g` with the group after it in its region's
    /// reading order, or the one before it when `g` is last (LT-6).
    ///
    /// # Errors
    ///
    /// `Stale` or `NotTabGroup` when `g` is not a live tab group (LT-10),
    /// and `Alone` exactly when `g` is its region's only group, which is
    /// then the region's root. The workspace is unchanged (LT-2).
    pub fn swap_next(&mut self, g: NodeId) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    let m = old(self)@.now;
                    &&& m.is_group(g)
                    &&& exists|s: Seq<NodeId>| #[trigger]
                        is_reading_order(m, m.nodes[g].region, s) && s.len() >= 2
                            && final(self)@.now == (LayoutModel {
                            nodes: swap_nodes(m, g, swap_partner(s, g)),
                            ..m
                        })
                    &&& final(self)@ == pushed(old(self)@, final(self)@.now, 0, Seq::empty())
                },
                Err(e) => final(self)@ == old(self)@ && if old(self)@.now.is_group(g) {
                    e is Alone && old(self)@.now.nodes[g].parent is None
                } else {
                    group_err(old(self)@.now, g, e)
                },
            },
            // L1-6, in literal terms: a group refused as alone is the root
            // of its region's tree.
            r is Err && old(self)@.now.is_group(g) ==> old(self)@.now.roots[old(
                self,
            )@.now.nodes[g].region] == g,
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        proof {
            if self@.now.is_group(g) {
                self@.now.lemma_node(g);
            }
        }
        if let Err(e) = arena.swap_next_op(g) {
            Err(e)
        } else {
            let closed: Vec<ClosedPanel> = Vec::new();
            self.commit(arena, self.next_panel, true, true, None, &closed);
            Ok(())
        }
    }

    /// Moves `delta` weight from child `child + 1` of `split` to child
    /// `child` (a negative `delta` moves it the other way), clamped so that
    /// both keep the minimum weight (LT-7). Only that split's weights
    /// change, and their sum does not. Consecutive resizes of one split
    /// share one undo entry (LT-36). A resize that the clamp leaves with
    /// nothing to move changes nothing: no undo entry, the redo stack kept
    /// (L1-17).
    ///
    /// # Errors
    ///
    /// `Stale` when `split` is not a live node (LT-10), `NotSplit` when it
    /// is a tab group, and `OutOfRange` exactly when `child + 1` is not a
    /// child of it. A clamped `delta` is never refused. The workspace is
    /// unchanged (LT-2).
    pub fn resize(&mut self, split: NodeId, child: usize, delta: i64) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    let m = old(self)@.now;
                    let ws = m.weights(split);
                    let d = clamp_delta(
                        delta as int,
                        ws[child as int] as int,
                        ws[child + 1] as int,
                    );
                    &&& m.is_split(split)
                    &&& child + 1 < ws.len()
                    &&& final(self)@.now == (LayoutModel {
                        nodes: with_kind(
                            m,
                            split,
                            with_weights(
                                m,
                                split,
                                ws.update(child as int, (ws[child as int] + d) as u32).update(
                                    child + 1,
                                    (ws[child + 1] - d) as u32,
                                ),
                            ),
                        ),
                        ..m
                    })
                    &&& final(self)@ == (if final(self)@.now == m {
                        old(self)@
                    } else {
                        resized(old(self)@, final(self)@.now, split)
                    })
                },
                Err(e) => final(self)@ == old(self)@ && if !old(self)@.now.nodes.contains_key(
                    split,
                ) {
                    e is Stale
                } else if !old(self)@.now.is_split(split) {
                    e is NotSplit
                } else {
                    e is OutOfRange && child + 1 >= old(self)@.now.weights(split).len()
                },
            },
            // L1-6, in literal terms: every split has two children or more,
            // so its first boundary is always there to move.
            old(self)@.now.is_split(split) && child == 0 ==> r is Ok,
            // L1-17, in literal terms: a resize by nothing pushes nothing
            // and keeps the redo stack.
            r is Ok && delta == 0 ==> final(self)@ == old(self)@,
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        proof {
            if self@.now.is_split(split) {
                self@.now.lemma_node(split);
            }
        }
        if let Err(e) = arena.resize_op(split, child, delta) {
            Err(e)
        } else {
            proof {
                let ws = self@.now.weights(split);
                assert(ws[child as int] >= MIN_WEIGHT && ws[child + 1] >= MIN_WEIGHT);
                if delta == 0 {
                    assert(arena@.weights(split) =~= ws);
                }
            }
            self.commit_resized(arena, split);
            Ok(())
        }
    }

    /// Installs `arena`, in which only the weights of `split` may differ,
    /// as `resize` does (LT-36): consecutive resizes of one split share one
    /// undo entry, and when the weights are as they were nothing changes
    /// (L1-17).
    pub(super) fn commit_resized(&mut self, arena: Arena, split: NodeId)
        requires
            arena.repr_ok(),
            arena@.wf(),
            arena.aged(old(self).arena),
            old(self)@.now.is_split(split),
            arena@ == (LayoutModel {
                nodes: with_kind(
                    old(self)@.now,
                    split,
                    with_weights(old(self)@.now, split, arena@.weights(split)),
                ),
                ..old(self)@.now
            }),
        ensures
            final(self)@.now == arena@,
            final(self)@ == (if arena@ == old(self)@.now {
                old(self)@
            } else {
                resized(old(self)@, arena@, split)
            }),
            arena@.weights(split) == old(self)@.now.weights(split) ==> final(self)@ == old(self)@,
    {
        proof {
            use_type_invariant(&*self);
        }
        if same_weights(&self.arena.weights(split), &arena.weights(split)) {
            proof {
                lemma_with_kind_same(self@.now, split);
            }
            return;
        }
        let closed: Vec<ClosedPanel> = Vec::new();
        let again = match self.resize_run {
            Some(s) => s.same(split),
            None => false,
        };
        self.commit(arena, self.next_panel, !again, true, Some(split), &closed);
    }

    /// Moves focus to the neighbouring tab group in direction `dir` and
    /// returns it, or returns nothing and changes nothing when no group
    /// qualifies (LT-8). With `enters_docks`, a move off its region's edge
    /// steps into the adjacent region.
    pub fn focus_move(&mut self, dir: Direction, enters_docks: bool) -> (r: Option<NodeId>)
        ensures
            focus_move_answer(old(self)@.now, dir, enters_docks, r),
            match r {
                None => final(self)@ == old(self)@,
                Some(q) => focused_post(old(self)@.now, final(self)@.now, q) && final(self)@
                    == replaced(old(self)@, final(self)@.now),
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        match arena.focus_move_op(dir, enters_docks) {
            None => None,
            Some(q) => {
                let closed: Vec<ClosedPanel> = Vec::new();
                self.commit(arena, self.next_panel, false, false, None, &closed);
                Some(q)
            },
        }
    }

    /// Makes tab `index` of `group` the active tab. When another group is
    /// zoomed, the zoom is cleared. No panel's record changes: a preview
    /// stays one, also when `group` is focused (LT-20, D99).
    ///
    /// # Errors
    ///
    /// `Stale` or `NotTabGroup` when `group` is not a live tab group
    /// (LT-10), and `OutOfRange` when `index` is not a tab of it. The
    /// workspace is unchanged (LT-2).
    pub fn activate(&mut self, group: NodeId, index: usize) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    let m = old(self)@.now;
                    let m2 = final(self)@.now;
                    &&& m.is_group(group)
                    &&& index < m.tabs(group).len()
                    &&& m2.nodes == with_kind(m, group, with_active(m, group, index as nat))
                    &&& m2.info == m.info
                    &&& m2.zoomed == (if m.zoomed == Some(group) {
                        m.zoomed
                    } else {
                        None
                    })
                    &&& m2 == (LayoutModel { nodes: m2.nodes, zoomed: m2.zoomed, ..m })
                    &&& final(self)@ == replaced(old(self)@, m2)
                },
                Err(e) => final(self)@ == old(self)@ && if old(self)@.now.is_group(group) {
                    e is OutOfRange && index >= old(self)@.now.tabs(group).len()
                } else {
                    group_err(old(self)@.now, group, e)
                },
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        if let Err(e) = arena.activate_op(group, index) {
            Err(e)
        } else {
            let closed: Vec<ClosedPanel> = Vec::new();
            self.commit(arena, self.next_panel, false, false, None, &closed);
            Ok(())
        }
    }

    /// Focuses tab group `group`, in any region (LT-21). A hidden dock that
    /// holds it is shown, and a zoom on another group is cleared.
    ///
    /// # Errors
    ///
    /// `Stale` or `NotTabGroup` when `group` is not a live tab group
    /// (LT-10). The workspace is unchanged (LT-2).
    pub fn focus_group(&mut self, group: NodeId) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => old(self)@.now.is_group(group) && focused_post(
                    old(self)@.now,
                    final(self)@.now,
                    group,
                ) && final(self)@ == replaced(old(self)@, final(self)@.now),
                Err(e) => final(self)@ == old(self)@ && group_err(old(self)@.now, group, e),
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        if let Err(e) = arena.focus_group_op(group) {
            Err(e)
        } else {
            let closed: Vec<ClosedPanel> = Vec::new();
            self.commit(arena, self.next_panel, false, false, None, &closed);
            Ok(())
        }
    }

    /// Clears the zoom when `group` is zoomed, and otherwise focuses and
    /// zooms `group` (LT-15). Nothing but the zoom and focus changes, so
    /// the docks reappear unchanged on unzoom.
    ///
    /// # Errors
    ///
    /// `Stale` or `NotTabGroup` when `group` is not a live tab group
    /// (LT-10). The workspace is unchanged (LT-2).
    pub fn toggle_zoom(&mut self, group: NodeId) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    let m = old(self)@.now;
                    let m2 = final(self)@.now;
                    &&& m.is_group(group)
                    &&& if m.zoomed == Some(group) {
                        m2 == (LayoutModel { zoomed: None, ..m })
                    } else {
                        &&& m2.zoomed == Some(group)
                        &&& focused_post(
                            m,
                            LayoutModel { zoomed: zoom_after(m, group), ..m2 },
                            group,
                        )
                    }
                    &&& final(self)@ == replaced(old(self)@, m2)
                },
                Err(e) => final(self)@ == old(self)@ && group_err(old(self)@.now, group, e),
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        if let Err(e) = arena.toggle_zoom_op(group) {
            Err(e)
        } else {
            let closed: Vec<ClosedPanel> = Vec::new();
            self.commit(arena, self.next_panel, false, false, None, &closed);
            Ok(())
        }
    }

    /// Moves all of `group`'s panels, in order, after `into`'s active tab,
    /// removes `group` and focuses `into` (LT-26). The tab that was in front
    /// in `group` is in front in `into` (D331). The target links that named
    /// `group` name `into`. A start panel is closed, not moved, and when
    /// `group` held it, `into`'s front tab stays in front.
    ///
    /// # Errors
    ///
    /// `Stale` or `NotTabGroup` when either is not a live tab group
    /// (LT-10), `Alone` when they are the same group, and `OtherRegion`
    /// when they are in different regions. The workspace is unchanged
    /// (LT-2).
    pub fn merge(&mut self, group: NodeId, into: NodeId) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => old(self)@.now.is_group(group) && old(self)@.now.is_group(into) && group
                    != into && merge_post(old(self)@.now, final(self)@.now, group, into)
                    && final(self)@ == pushed(old(self)@, final(self)@.now, 0, Seq::empty()),
                Err(e) => final(self)@ == old(self)@ && merge_err(old(self)@.now, group, into, e),
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        if let Err(e) = arena.merge_op(group, into) {
            Err(e)
        } else {
            let closed: Vec<ClosedPanel> = Vec::new();
            self.commit(arena, self.next_panel, true, true, None, &closed);
            Ok(())
        }
    }

    /// Collapses tab group `group` to a strip (LT-22). Only its collapsed
    /// flag changes in the trees; when it was focused, focus moves to
    /// another expanded group of its region.
    ///
    /// A group that is collapsed already changes no tree, so nothing is
    /// pushed onto the undo stack and the redo stack is kept (L1-17): when
    /// it is not focused nothing changes, and when it is, only focus moves,
    /// as a focus move does.
    ///
    /// # Errors
    ///
    /// `Stale` or `NotTabGroup` when `group` is not a live tab group
    /// (LT-10), and `LastExpanded` exactly when it is its region's only
    /// group or every other child of its parent split is a collapsed tab
    /// group (`collapse_refused`). The workspace is unchanged (LT-2).
    pub fn collapse(&mut self, group: NodeId) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    let m = old(self)@.now;
                    &&& m.is_group(group)
                    &&& !collapse_refused(m, group)
                    &&& collapse_post(m, final(self)@.now, group)
                    &&& final(self)@ == (if final(self)@.now == m {
                        old(self)@
                    } else if m.nodes[group].kind->collapsed {
                        replaced(old(self)@, final(self)@.now)
                    } else {
                        pushed(old(self)@, final(self)@.now, 0, Seq::empty())
                    })
                },
                Err(e) => final(self)@ == old(self)@ && if old(self)@.now.is_group(group) {
                    e is LastExpanded && collapse_refused(old(self)@.now, group)
                } else {
                    group_err(old(self)@.now, group, e)
                },
            },
            // L1-6, in literal terms: the root of a region's tree is
            // refused, and a group beside a split is never refused, since
            // the split is drawn.
            old(self)@.now.is_group(group) && old(self)@.now.roots[old(
                self,
            )@.now.nodes[group].region] == group ==> r == Err::<(), EditError>(
                EditError::LastExpanded,
            ),
            forall|c: NodeId|
                old(self)@.now.is_group(group) && old(self)@.now.nodes[group].parent is Some
                    && #[trigger] old(self)@.now.children(
                    old(self)@.now.nodes[group].parent.unwrap(),
                ).contains(c) && c != group && old(self)@.now.is_split(c) ==> r is Ok,
            // L1-17, in literal terms: collapsing a collapsed group pushes
            // nothing and keeps the redo stack.
            r is Ok && old(self)@.now.nodes[group].kind->collapsed ==> final(self)@.undo == old(
                self,
            )@.undo && final(self)@.redo == old(self)@.redo,
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        proof {
            if self@.now.is_group(group) {
                self@.now.lemma_region_root(group);
                self@.now.lemma_roots();
            }
        }
        if let Err(e) = arena.collapse_op(group) {
            Err(e)
        } else {
            // A group that is collapsed already changes no tree: only focus
            // can move, and that pushes nothing (L1-17).
            let collapses = !self.arena.is_collapsed(group);
            if collapses || self.arena.focus().same(group) {
                let closed: Vec<ClosedPanel> = Vec::new();
                self.commit(arena, self.next_panel, collapses, collapses, None, &closed);
            } else {
                proof {
                    lemma_with_kind_same(self@.now, group);
                }
            }
            Ok(())
        }
    }

    /// Expands tab group `group` (LT-22). Only its collapsed flag changes.
    /// A group that is expanded already changes nothing: no undo entry,
    /// the redo stack kept (L1-17).
    ///
    /// # Errors
    ///
    /// `Stale` or `NotTabGroup` when `group` is not a live tab group
    /// (LT-10). The workspace is unchanged (LT-2).
    pub fn restore(&mut self, group: NodeId) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => old(self)@.now.is_group(group) && final(self)@.now == (LayoutModel {
                    nodes: with_kind(
                        old(self)@.now,
                        group,
                        with_collapsed(old(self)@.now, group, false),
                    ),
                    ..old(self)@.now
                }) && final(self)@ == pushed_unless_same(old(self)@, final(self)@.now),
                Err(e) => final(self)@ == old(self)@ && group_err(old(self)@.now, group, e),
            },
            // L1-17, in literal terms: restoring an expanded group leaves
            // the workspace as it was.
            r is Ok && !old(self)@.now.nodes[group].kind->collapsed ==> final(self)@ == old(self)@,
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        if let Err(e) = arena.restore_op(group) {
            Err(e)
        } else {
            if self.arena.is_collapsed(group) {
                let closed: Vec<ClosedPanel> = Vec::new();
                self.commit(arena, self.next_panel, true, true, None, &closed);
            } else {
                proof {
                    lemma_with_kind_same(self@.now, group);
                }
            }
            Ok(())
        }
    }

    /// Gives every split of region `r` equal weights (LT-15). Nothing
    /// outside the region changes. A region whose weights are equal
    /// already changes nothing: no undo entry, the redo stack kept (L1-17).
    ///
    /// # Errors
    ///
    /// `EmptyDock` when the region has no tree. The workspace is unchanged
    /// (LT-2).
    pub fn equalize(&mut self, r: Region) -> (res: Result<(), EditError>)
        ensures
            match res {
                Ok(()) => old(self)@.now.roots.contains_key(r) && equalize_post(
                    old(self)@.now,
                    final(self)@.now,
                    r,
                ) && final(self)@ == pushed_unless_same(old(self)@, final(self)@.now),
                Err(e) => final(self)@ == old(self)@ && e is EmptyDock && !old(
                    self,
                )@.now.roots.contains_key(r),
            },
            // L1-17, in literal terms: a region whose tree is one tab group
            // has no split to equalize, and the workspace stays as it was.
            res is Ok && old(self)@.now.is_group(old(self)@.now.roots[r]) ==> final(self)@ == old(
                self,
            )@,
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        proof {
            self@.now.lemma_roots();
        }
        match arena.equalize_op(r) {
            Err(e) => Err(e),
            Ok(changed) => {
                proof {
                    let m = self@.now;
                    let root = m.roots[r];
                    if m.is_group(root) {
                        assert forall|n: NodeId| #[trigger]
                            m.nodes.contains_key(n) implies arena@.nodes[n] == m.nodes[n] by {
                            if m.nodes[n].region == r {
                                m.lemma_root_group_alone(root, n);
                            }
                        }
                        assert(arena@.nodes =~= m.nodes);
                    }
                }
                if changed {
                    let closed: Vec<ClosedPanel> = Vec::new();
                    self.commit(arena, self.next_panel, true, true, None, &closed);
                }
                Ok(())
            },
        }
    }

    /// Rotates the children of `group`'s parent split by one position; the
    /// weights stay with the positions (LT-15).
    ///
    /// # Errors
    ///
    /// `Stale` or `NotTabGroup` when `group` is not a live tab group
    /// (LT-10), and `NoSplit` exactly when it is its region's root. The workspace
    /// is unchanged (LT-2).
    pub fn rotate(&mut self, group: NodeId, forward: bool) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    let m = old(self)@.now;
                    let s = m.nodes[group].parent.unwrap();
                    &&& m.is_group(group)
                    &&& m.nodes[group].parent is Some
                    &&& final(self)@.now == (LayoutModel {
                        nodes: with_kind(
                            m,
                            s,
                            KindModel::Split {
                                axis: m.nodes[s].kind->axis,
                                children: rotated(m.children(s), forward),
                                weights: m.weights(s),
                            },
                        ),
                        ..m
                    })
                    &&& final(self)@ == pushed(old(self)@, final(self)@.now, 0, Seq::empty())
                },
                Err(e) => final(self)@ == old(self)@ && if old(self)@.now.is_group(group) {
                    e is NoSplit && old(self)@.now.nodes[group].parent is None
                } else {
                    group_err(old(self)@.now, group, e)
                },
            },
            // L1-6, in literal terms: a group that is not its region's root
            // has a parent split, and the edit is not refused.
            old(self)@.now.is_group(group) && old(self)@.now.roots[old(
                self,
            )@.now.nodes[group].region] != group ==> r is Ok,
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        proof {
            if self@.now.is_group(group) {
                self@.now.lemma_node(group);
            }
        }
        if let Err(e) = arena.rotate_op(group, forward) {
            Err(e)
        } else {
            let closed: Vec<ClosedPanel> = Vec::new();
            self.commit(arena, self.next_panel, true, true, None, &closed);
            Ok(())
        }
    }

    /// Changes the axis of `group`'s parent split, keeping its children
    /// and weights (LT-33).
    ///
    /// # Errors
    ///
    /// `Stale` or `NotTabGroup` when `group` is not a live tab group
    /// (LT-10), and `NoSplit` exactly when it is its region's root. The workspace
    /// is unchanged (LT-2).
    pub fn flip_axis(&mut self, group: NodeId) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    let m = old(self)@.now;
                    let s = m.nodes[group].parent.unwrap();
                    &&& m.is_group(group)
                    &&& m.nodes[group].parent is Some
                    &&& final(self)@.now == (LayoutModel {
                        nodes: with_kind(
                            m,
                            s,
                            KindModel::Split {
                                axis: match m.nodes[s].kind->axis {
                                    Axis::Horizontal => Axis::Vertical,
                                    Axis::Vertical => Axis::Horizontal,
                                },
                                children: m.children(s),
                                weights: m.weights(s),
                            },
                        ),
                        ..m
                    })
                    &&& final(self)@ == pushed(old(self)@, final(self)@.now, 0, Seq::empty())
                },
                Err(e) => final(self)@ == old(self)@ && if old(self)@.now.is_group(group) {
                    e is NoSplit && old(self)@.now.nodes[group].parent is None
                } else {
                    group_err(old(self)@.now, group, e)
                },
            },
            // L1-6, in literal terms: a group that is not its region's root
            // has a parent split, and the edit is not refused.
            old(self)@.now.is_group(group) && old(self)@.now.roots[old(
                self,
            )@.now.nodes[group].region] != group ==> r is Ok,
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        proof {
            if self@.now.is_group(group) {
                self@.now.lemma_node(group);
            }
        }
        if let Err(e) = arena.flip_op(group) {
            Err(e)
        } else {
            let closed: Vec<ClosedPanel> = Vec::new();
            self.commit(arena, self.next_panel, true, true, None, &closed);
            Ok(())
        }
    }

    /// Closes every panel of `group`, by [`Layout::close`]'s rules (LT-4,
    /// LT-33), in tab order. Returns the fresh start panel when the centre
    /// was emptied.
    ///
    /// The closed list gains the group's panels in tab order, so the last
    /// tab is at its front; each is recorded with the group and tab index
    /// 0, the index it has when its turn comes. Focus moves as it does when
    /// `close` removes the group; the centre's only group stays, with one
    /// start panel, and focus stays with it.
    ///
    /// # Errors
    ///
    /// `Stale` or `NotTabGroup` when `group` is not a live tab group
    /// (LT-10), `LastPanel` when `group` holds the start panel and is the
    /// centre's only group, and `Exhausted` when it is the centre's only
    /// group, so that a start panel is needed, and the panel counter is
    /// spent (`close_group_err`). Nothing else refuses it: a group of a
    /// dock, or one beside another group, always closes. The workspace is
    /// unchanged (LT-2).
    pub fn close_group(&mut self, group: NodeId) -> (r: Result<Option<PanelId>, EditError>)
        ensures
            match r {
                Ok(start) => {
                    let m = old(self)@.now;
                    &&& m.is_group(group)
                    &&& !close_group_refused(m, group, old(self)@.next_panel)
                    &&& final(self)@ == pushed_many(
                        old(self)@,
                        final(self)@.now,
                        final(self)@.next_panel,
                        entries_at(m, group, m.tabs(group), 0),
                    )
                    &&& close_all_post(
                        m,
                        final(self)@.now,
                        m.tabs(group),
                        m.nodes[group].region,
                        old(self)@.next_panel,
                        final(self)@.next_panel,
                        old(self)@.start,
                        start,
                    )
                    &&& group_closed(
                        m,
                        final(self)@.now,
                        group,
                        old(self)@.next_panel,
                        final(self)@.next_panel,
                    )
                    &&& exists|t: CloseTrace| #[trigger]
                        closes_in_order(
                            t,
                            m,
                            final(self)@.now,
                            m.tabs(group),
                            old(self)@.next_panel,
                            final(self)@.next_panel,
                            old(self)@.start,
                        )
                },
                Err(e) => final(self)@ == old(self)@ && close_group_err(
                    old(self)@.now,
                    group,
                    old(self)@.next_panel,
                    e,
                ),
            },
            // L1-5, in literal terms: a group of a dock always closes, and
            // so does a group that has a parent split.
            old(self)@.now.is_group(group) && old(self)@.now.nodes[group].region !is Centre
                ==> r is Ok,
            old(self)@.now.is_group(group) && old(self)@.now.nodes[group].parent is Some
                ==> r is Ok,
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        proof {
            self@.now.lemma_roots();
        }
        match arena.close_group_op(group, self.next_panel, self.start) {
            Err(e) => Err(e),
            Ok(out) => {
                self.commit(arena, out.next_panel, true, true, None, &out.entries);
                Ok(out.start)
            },
        }
    }

    /// Closes every panel of `group` but its active one, by
    /// [`Layout::close`]'s rules (LT-4, LT-33), in tab order.
    ///
    /// The closed list gains the tabs before the active one, each recorded
    /// with tab index 0, then the tabs after it, each with tab index 1:
    /// the index each has when its turn comes. Focus does not move. A group
    /// with one tab has nothing to close, and nothing changes: no undo
    /// entry, the redo stack kept (L1-17).
    ///
    /// # Errors
    ///
    /// `Stale` or `NotTabGroup` exactly when `group` is not a live tab group
    /// (LT-10); a live group is never refused, since it stays and keeps its
    /// active tab. The workspace is unchanged (LT-2).
    pub fn close_other_tabs(&mut self, group: NodeId) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    let m = old(self)@.now;
                    &&& m.is_group(group)
                    &&& final(self)@ == (if final(self)@.now == m {
                        old(self)@
                    } else {
                        pushed_many(
                            old(self)@,
                            final(self)@.now,
                            final(self)@.next_panel,
                            other_tabs_entries(m, group),
                        )
                    })
                    &&& closed_set_post(
                        m,
                        final(self)@.now,
                        m.tabs(group).remove(m.nodes[group].kind->active as int),
                        m.nodes[group].region,
                        old(self)@.next_panel,
                        final(self)@.next_panel,
                        old(self)@.start,
                    )
                    &&& other_tabs_closed(
                        m,
                        final(self)@.now,
                        group,
                        old(self)@.next_panel,
                        final(self)@.next_panel,
                    )
                    &&& exists|t: CloseTrace| #[trigger]
                        closes_in_order(
                            t,
                            m,
                            final(self)@.now,
                            m.tabs(group).remove(m.nodes[group].kind->active as int),
                            old(self)@.next_panel,
                            final(self)@.next_panel,
                            old(self)@.start,
                        )
                },
                Err(e) => final(self)@ == old(self)@ && group_err(old(self)@.now, group, e),
            },
            // L1-5, in literal terms: a live tab group is never refused.
            old(self)@.now.is_group(group) ==> r is Ok,
            // L1-17, in literal terms: a group with one tab is left as it
            // was, and so is the rest of the workspace.
            r is Ok && old(self)@.now.tabs(group).len() == 1 ==> final(self)@ == old(self)@,
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        match arena.close_other_tabs_op(group, self.next_panel, self.start) {
            Err(e) => Err(e),
            Ok(out) => {
                let ghost np2 = out.next_panel as nat;
                proof {
                    self@.now.lemma_node(group);
                }
                // A group with one tab had nothing to close (L1-17).
                if self.arena.tab_count(group) > 1 {
                    self.commit(arena, out.next_panel, true, true, None, &out.entries);
                }
                proof {
                    let m = old(self)@.now;
                    assert(closed_set_post(
                        m,
                        self@.now,
                        m.tabs(group).remove(m.nodes[group].kind->active as int),
                        m.nodes[group].region,
                        old(self)@.next_panel,
                        np2,
                        old(self)@.start,
                    ));
                }
                Ok(())
            },
        }
    }

    /// Closes every panel of `group`'s region that is not in `group`, by
    /// [`Layout::close`]'s rules (LT-4, LT-15). Other regions are
    /// unchanged.
    ///
    /// The region's other tab groups close one after another in reading
    /// order, each as [`Layout::close_group`] closes it, so the closed list
    /// gains their panels group by group and tab by tab, each recorded with
    /// its group and tab index 0. Focus that was in the region lands on
    /// `group`; focus elsewhere does not move. No start panel is made. A
    /// region with no other group has nothing to close, and nothing
    /// changes: no undo entry, the redo stack kept (L1-17).
    ///
    /// # Errors
    ///
    /// `Stale` or `NotTabGroup` exactly when `group` is not a live tab group
    /// (LT-10); a live group is never refused, since it stays and holds a
    /// panel of the region. The workspace is unchanged (LT-2).
    pub fn close_others(&mut self, group: NodeId) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    let m = old(self)@.now;
                    let m2 = final(self)@.now;
                    let reg = m.nodes[group].region;
                    &&& m.is_group(group)
                    &&& exists|s: Seq<NodeId>| #[trigger]
                        is_reading_order(m, reg, s) && final(self)@ == (if m2 == m {
                            old(self)@
                        } else {
                            pushed_many(
                                old(self)@,
                                m2,
                                old(self)@.next_panel,
                                groups_entries(m, keep(s, not_node(group))),
                            )
                        }) && groups_closed_in_order(
                            m,
                            m2,
                            keep(s, not_node(group)),
                            old(self)@.next_panel,
                            old(self)@.start,
                        )
                    &&& m2.focus == focus_after_others(m, group)
                    &&& forall|q: PanelId| #[trigger]
                        m2.info.contains_key(q) ==> m.info.contains_key(q)
                    &&& forall|q: PanelId| #[trigger]
                        m.info.contains_key(q) ==> (m2.info.contains_key(q) <==> (m.panel_region(q)
                            != reg || m.info[q].group == group))
                    &&& forall|q: PanelId| #[trigger]
                        m2.info.contains_key(q) && !m.info.contains_key(q) ==> old(self)@.next_panel
                            <= q.spec_raw() < final(self)@.next_panel
                    &&& survivors_stay(m, m2)
                    &&& same_outside(m, m2, reg)
                    &&& m2.dock_size == m.dock_size
                },
                Err(e) => final(self)@ == old(self)@ && group_err(old(self)@.now, group, e),
            },
            // L1-5, in literal terms: a live tab group is never refused.
            old(self)@.now.is_group(group) ==> r is Ok,
            // L1-17, in literal terms: the root of its region has no other
            // group to close, and the workspace stays as it was.
            r is Ok && old(self)@.now.roots[old(self)@.now.nodes[group].region] == group
                ==> final(self)@ == old(self)@,
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        match arena.close_others_op(group, self.next_panel, self.start) {
            Err(e) => Err(e),
            Ok(out) => {
                proof {
                    let m = self@.now;
                    m.lemma_region_root(group);
                    m.lemma_roots();
                    if m.nodes[group].parent is Some {
                        let h = lemma_other_group(m, group);
                        m.lemma_node(h);
                        m.lemma_tab(h, 0);
                        assert(m.info.contains_key(m.tabs(h)[0]));
                        assert(!arena@.info.contains_key(m.tabs(h)[0]));
                    }
                }
                // A region's root had no other group to close (L1-17).
                if self.arena.parent(group).is_some() {
                    self.commit(arena, out.next_panel, true, true, None, &out.entries);
                }
                Ok(())
            },
        }
    }

    /// Moves every panel of `group`, in order and keeping its active tab,
    /// as one new group beside a tab group or into a region (LT-33). The
    /// panel set is unchanged, and the links that named the group follow
    /// it. Returns the fresh start panel when the move emptied the centre.
    ///
    /// `Dest::Beside` puts the group on that side of the group it names.
    /// `Dest::Region` makes it the single group of a dock that has no tree,
    /// and otherwise puts it after the region's most recent group: below it
    /// in a side dock, to its right elsewhere. A group asked to go beside
    /// itself, or into the region it is in, stays, and nothing changes.
    ///
    /// The place `group` left closes as [`Layout::close`] closes it, and a
    /// dock it left empty is hidden. Every other group keeps its tabs and
    /// its active tab, and a region the move neither starts nor ends in is
    /// as it was. Nothing is zoomed afterwards.
    ///
    /// # Errors
    ///
    /// `Stale` or `NotTabGroup` when `group` or the destination group is
    /// not a live tab group (LT-10), `StartPanel` when `group` holds the
    /// start panel, `Incompatible` for a destination inside a tab group
    /// ([`Layout::join_group`] goes there), `Exhausted` when a start panel
    /// is needed and the panel counter is spent, and `TooSmall`,
    /// `DepthLimit` or `Full` as for [`Layout::split`], judged after
    /// `group` has left its place. The workspace is unchanged (LT-2).
    pub fn move_group(&mut self, group: NodeId, dest: Dest) -> (r: Result<
        Option<PanelId>,
        EditError,
    >)
        ensures
            match r {
                Ok(start) => {
                    &&& old(self)@.now.is_group(group)
                    &&& start_of(old(self)@.now, group) is None
                    &&& final(self)@ == old(self)@ && start is None && group_plan_meets(
                        old(self)@.now,
                        group,
                        dest,
                        Plan::Noop,
                    ) || (final(self)@ == pushed(
                        old(self)@,
                        final(self)@.now,
                        one_if(start),
                        Seq::empty(),
                    ) && exists|plan: Plan|
                        #![trigger group_plan_meets(old(self)@.now, group, dest, plan)]
                        group_plan_meets(old(self)@.now, group, dest, plan) && group_plan_ok(
                            old(self)@.now,
                            group,
                            plan,
                        ) && !(plan is Noop) && move_group_post(
                            old(self)@.now,
                            final(self)@.now,
                            group,
                            plan,
                            old(self)@.next_panel,
                            old(self)@.start,
                            start,
                        ))
                },
                Err(e) => final(self)@ == old(self)@ && move_group_err(
                    old(self)@.now,
                    group,
                    dest,
                    old(self)@.next_panel,
                    e,
                ),
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        let np = self.next_panel;
        match arena.move_group_op(group, dest, np, self.start) {
            Err(e) => Err(e),
            Ok(out) => {
                if out.changed {
                    let closed: Vec<ClosedPanel> = Vec::new();
                    let np2 = match out.start {
                        Some(_) => np + 1,
                        None => np,
                    };
                    self.commit(arena, np2, true, true, None, &closed);
                }
                Ok(out.start)
            },
        }
    }

    /// Moves every panel of `group`, in order, into `into` before the tab
    /// at `index`, the number of tabs being after the last, as one edit and
    /// in any region (LT-56). The tab that was active in `group` is active
    /// in `into`, which is focused. `group` is removed as [`Layout::close`]
    /// removes a group, and the target links that named it name `into`. A
    /// start panel in `into` gives its place up, at either index it has.
    /// The panels that move are no previews and no thread panels any more.
    /// Returns the fresh start panel when the join emptied the centre.
    /// Nothing is recorded as closed.
    ///
    /// # Errors
    ///
    /// `Stale` or `NotTabGroup` when either is not a live tab group
    /// (LT-10), `Alone` when they are the same group, `StartPanel` when
    /// `group` holds the start panel, `OutOfRange` when `index` is past the
    /// end, and `Exhausted` when a start panel is needed and the panel
    /// counter is spent. Nothing else refuses a join: it makes no group.
    /// The workspace is unchanged (LT-2).
    pub fn join_group(&mut self, group: NodeId, into: NodeId, index: usize) -> (r: Result<
        Option<PanelId>,
        EditError,
    >)
        ensures
            match r {
                Ok(start) => {
                    let m = old(self)@.now;
                    &&& m.is_group(group)
                    &&& m.is_group(into)
                    &&& group != into
                    &&& start_of(m, group) is None
                    &&& index <= m.tabs(into).len()
                    &&& (start is Some ==> old(self)@.next_panel < u64::MAX)
                    &&& final(self)@ == pushed(
                        old(self)@,
                        final(self)@.now,
                        one_if(start),
                        Seq::empty(),
                    )
                    &&& join_group_post(
                        m,
                        final(self)@.now,
                        group,
                        into,
                        index as int,
                        old(self)@.next_panel,
                        old(self)@.start,
                        start,
                    )
                },
                Err(e) => final(self)@ == old(self)@ && join_group_err(
                    old(self)@.now,
                    group,
                    into,
                    index as int,
                    old(self)@.next_panel,
                    e,
                ),
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        let np = self.next_panel;
        match arena.join_group_op(group, into, index, np, self.start) {
            Err(e) => Err(e),
            Ok(start) => {
                let closed: Vec<ClosedPanel> = Vec::new();
                let np2 = match start {
                    Some(_) => np + 1,
                    None => np,
                };
                self.commit(arena, np2, true, true, None, &closed);
                Ok(start)
            },
        }
    }

    /// Focuses region `d`'s most recent tab group in the focus history,
    /// else its first group in reading order, showing the dock if it is
    /// hidden and clearing a zoom on another group (LT-21).
    ///
    /// # Errors
    ///
    /// `EmptyDock` when the region has no tree. The workspace is unchanged
    /// (LT-2).
    pub fn focus_dock(&mut self, d: Region) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => old(self)@.now.roots.contains_key(d) && region_target(
                    old(self)@.now,
                    d,
                    final(self)@.now.focus,
                ) && focused_post(old(self)@.now, final(self)@.now, final(self)@.now.focus)
                    && final(self)@ == replaced(old(self)@, final(self)@.now),
                Err(e) => final(self)@ == old(self)@ && e is EmptyDock && !old(
                    self,
                )@.now.roots.contains_key(d),
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        if let Err(e) = arena.focus_dock_op(d) {
            Err(e)
        } else {
            let closed: Vec<ClosedPanel> = Vec::new();
            self.commit(arena, self.next_panel, false, false, None, &closed);
            Ok(())
        }
    }

    /// Moves focus between the centre and the docks (LT-21): from the
    /// centre to the dock whose group comes first in the focus history,
    /// else the first dock with a tree in the order left, right, bottom;
    /// from a dock to the centre's most recent group, else its first in
    /// reading order.
    ///
    /// # Errors
    ///
    /// `NoDock` exactly when focus is in the centre and no dock has a tree.
    /// The workspace is unchanged (LT-2).
    pub fn toggle_dock_focus(&mut self) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => toggle_target(old(self)@.now, final(self)@.now.focus) && focused_post(
                    old(self)@.now,
                    final(self)@.now,
                    final(self)@.now.focus,
                ) && final(self)@ == replaced(old(self)@, final(self)@.now),
                Err(e) => final(self)@ == old(self)@ && e is NoDock && old(self)@.now.nodes[old(
                    self,
                )@.now.focus].region is Centre && first_dock(old(self)@.now) is None,
            },
            // L1-6, in literal terms: from a dock, focus always goes back to
            // the centre, and with a tree in the left dock there is always a
            // dock to go to.
            old(self)@.now.nodes[old(self)@.now.focus].region !is Centre ==> r is Ok,
            old(self)@.now.roots.contains_key(Region::Left) ==> r is Ok,
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        if let Err(e) = arena.toggle_dock_focus_op() {
            Err(e)
        } else {
            let closed: Vec<ClosedPanel> = Vec::new();
            self.commit(arena, self.next_panel, false, false, None, &closed);
            Ok(())
        }
    }

    /// Sets dock `d`'s visibility (LT-23). Nothing else changes, except
    /// that hiding the dock that holds focus moves focus to the centre's
    /// most recent group in the focus history, else its first in reading
    /// order. Setting the visibility a dock has already changes nothing: no
    /// undo entry, the redo stack kept (L1-17).
    ///
    /// # Errors
    ///
    /// `NoDock` when `d` is the centre. The workspace is unchanged (LT-2).
    pub fn set_dock_visibility(&mut self, d: Region, v: Visibility) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    let m = old(self)@.now;
                    let m1 = LayoutModel { dock_visibility: m.dock_visibility.insert(d, v), ..m };
                    &&& d !is Centre
                    &&& if v is Hidden && m.nodes[m.focus].region == d {
                        region_target(m, Region::Centre, final(self)@.now.focus) && focused_post(
                            m1,
                            final(self)@.now,
                            final(self)@.now.focus,
                        )
                    } else {
                        final(self)@.now == m1
                    }
                    &&& final(self)@ == pushed_unless_same(old(self)@, final(self)@.now)
                },
                Err(e) => final(self)@ == old(self)@ && e is NoDock && d is Centre,
            },
            // L1-17, in literal terms: a dock set to the visibility it has
            // leaves the workspace as it was.
            r is Ok && old(self)@.now.dock_visibility[d] == v ==> final(self)@ == old(self)@,
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        if let Err(e) = arena.dock_visibility_op(d, v) {
            Err(e)
        } else {
            if self.arena.dock_visibility(d).same(v) {
                proof {
                    // WF-15: a dock hidden already does not hold focus.
                    let m = self@.now;
                    assert(m.dock_visibility.insert(d, v) =~= m.dock_visibility);
                }
            } else {
                let closed: Vec<ClosedPanel> = Vec::new();
                self.commit(arena, self.next_panel, true, true, None, &closed);
            }
            Ok(())
        }
    }

    /// Changes dock `d`'s size by `delta`, clamped between the dock's
    /// minimum and its maximum (LT-23). Nothing else changes.
    ///
    /// # Errors
    ///
    /// `NoDock` when `d` is the centre. The workspace is unchanged (LT-2).
    pub fn resize_dock(&mut self, d: Region, delta: i64) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    let m = old(self)@.now;
                    &&& d !is Centre
                    &&& final(self)@.now == (LayoutModel {
                        dock_size: m.dock_size.insert(
                            d,
                            clamp_dock(d, m.dock_size[d] as int, delta as int),
                        ),
                        ..m
                    })
                    &&& final(self)@ == replaced(old(self)@, final(self)@.now)
                },
                Err(e) => final(self)@ == old(self)@ && e is NoDock && d is Centre,
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut arena = self.arena.dup();
        if let Err(e) = arena.resize_dock_op(d, delta) {
            Err(e)
        } else {
            let closed: Vec<ClosedPanel> = Vec::new();
            self.commit(arena, self.next_panel, false, false, None, &closed);
            Ok(())
        }
    }
}

} // verus!
