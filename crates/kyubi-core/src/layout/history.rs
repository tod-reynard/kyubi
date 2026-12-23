// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The histories of the workspace: layout undo and redo (LT-36), the
//! closed-panel list (LT-34) and the jump list (LT-35), and whether a jump
//! would go anywhere (LT-60).
//!
//! `undo` restores the arrangement on top of the undo stack under new node
//! IDs: every restored node takes a generation greater than any its slot
//! has had, so no `NodeId` that was live or stale before the call names a
//! node afterwards (LT-10). Panels keep their IDs, and the panel counter
//! does not move back, so no `PanelId` is ever reused (WF-9).
#[cfg(verus_only)]
use super::edit::*;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::open::*;
#[cfg(verus_only)]
use super::rename::*;
use super::util::{get, vec_remove};
#[cfg(verus_only)]
use super::*;
use super::{ClosedPanel, EditError, Layout, PanelId, UNDO_MAX, arena, drop_oldest};
use vstd::prelude::*;

verus! {

/// LT-36: `now` is the arrangement `entry` up to a renaming of its nodes,
/// and none of its node IDs was live or retired in workspace `w`. So every
/// `NodeId` held before the restore fails to resolve afterwards (LT-10).
pub open spec fn restored(w: WorkspaceModel, entry: LayoutModel, now: LayoutModel) -> bool {
    &&& exists|f: spec_fn(NodeId) -> NodeId, inv: spec_fn(NodeId) -> NodeId| #[trigger]
        renames(entry, f, inv) && now == rename(entry, f, inv)
    &&& forall|n: NodeId| #[trigger]
        now.nodes.contains_key(n) ==> !w.now.nodes.contains_key(n) && !w.retired.contains(n)
}

/// The workspace after `undo` installed the restored arrangement `now`
/// (LT-36): the top entry leaves the undo stack, the arrangement it
/// replaced goes onto the redo stack, and the panel counter stays.
pub open spec fn undone(w: WorkspaceModel, now: LayoutModel) -> WorkspaceModel {
    WorkspaceModel {
        now,
        undo: w.undo.drop_last(),
        redo: push_bounded(w.redo, w.now),
        resize_run: None,
        jumps: jumps_after(w.jumps, w.jump_at, now),
        jump_at: jump_at_after(w.jumps, w.jump_at, now),
        retired: retired_after(w, now),
        ..w
    }
}

/// The workspace after `redo` installed the restored arrangement `now`
/// (LT-36): the mirror image of [`undone`].
pub open spec fn redone(w: WorkspaceModel, now: LayoutModel) -> WorkspaceModel {
    WorkspaceModel {
        now,
        undo: push_bounded(w.undo, w.now),
        redo: w.redo.drop_last(),
        resize_run: None,
        jumps: jumps_after(w.jumps, w.jump_at, now),
        jump_at: jump_at_after(w.jumps, w.jump_at, now),
        retired: retired_after(w, now),
        ..w
    }
}

/// The workspace after `reopen_closed` installed the arrangement `now`
/// (LT-34): the front entry has left the closed list, and the rest is as
/// after an `open`: an undo entry when a panel was made, none when the
/// panel that already showed the context was focused.
pub open spec fn reopened(
    w: WorkspaceModel,
    now: LayoutModel,
    created: bool,
    entries: Seq<ClosedPanel>,
) -> WorkspaceModel {
    let w1 = WorkspaceModel { closed: w.closed.drop_first(), ..w };
    if created {
        pushed(w1, now, 1, entries)
    } else {
        replaced(w1, now)
    }
}

/// LT-35: the position `jump` moves to, if there is one. The current entry
/// is the one just before `jump_at`. Back stays at it while no tab group
/// has its context in front (D205), and otherwise goes to the entry before
/// it, if there is one. Forward goes to the entry after it, if there is
/// one, whatever is in front.
pub open spec fn jump_to(w: WorkspaceModel, back: bool) -> Option<nat> {
    if back {
        if w.jump_at >= 1 && !in_front(w.now, w.jumps[w.jump_at - 1].context) {
            Some(w.jump_at)
        } else if w.jump_at >= 2 {
            Some((w.jump_at - 1) as nat)
        } else {
            None
        }
    } else if w.jump_at < w.jumps.len() {
        Some(w.jump_at + 1)
    } else {
        None
    }
}

/// The workspace after `jump` moved the position to `at` and installed the
/// arrangement `now` (LT-35): as after an `open` from that position.
pub open spec fn jumped(
    w: WorkspaceModel,
    now: LayoutModel,
    at: nat,
    created: bool,
    entries: Seq<ClosedPanel>,
) -> WorkspaceModel {
    let w1 = WorkspaceModel { jump_at: at, ..w };
    if created {
        pushed(w1, now, 1, entries)
    } else {
        replaced(w1, now)
    }
}

/// LT-35: what `jump` does when it returns panel `p`: the entry at the
/// position [`jump_to`] names is focused or made ([`jump_post`]), the list
/// is as it was, and the position is at the entry. A panel that was made is
/// one undo step, and a panel it replaced goes to the closed list.
pub open spec fn jump_contract(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    back: bool,
    p: PanelId,
) -> bool {
    let at = jump_to(w, back).unwrap();
    let e = w.jumps[at - 1];
    let plan = jump_plan(w.now, e);
    &&& jump_to(w, back) is Some
    &&& jump_post(w.now, w2.now, e, p, w.next_panel)
    &&& w2 == jumped(w, w2.now, at, creates(plan), entry_seq(open_closes(w.now, plan)))
    &&& w2.jumps == w.jumps
    &&& w2.jump_at == at
}

/// Pushes `x` onto an undo or redo stack, dropping its oldest entry when it
/// is full (WF-17).
fn push_stack(v: &mut Vec<arena::Arena>, x: arena::Arena)
    requires
        old(v)@.len() <= UNDO_MAX,
    ensures
        final(v)@ == (if old(v)@.len() >= UNDO_MAX {
            old(v)@.remove(0).push(x)
        } else {
            old(v)@.push(x)
        }),
{
    if v.len() >= UNDO_MAX {
        drop_oldest(v);
    }
    v.push(x);
}

impl Layout {
    /// Restores the arrangement on top of the undo stack (LT-36). The
    /// current arrangement goes onto the redo stack. Every node of the
    /// restored arrangement has a new ID, and every node of the arrangement
    /// it replaces is retired, so no `NodeId` held before the call resolves
    /// afterwards (LT-10). Panels keep their IDs; the panel counter stays.
    ///
    /// # Errors
    ///
    /// `NothingToUndo` when the undo stack is empty, and `Full` when a slot
    /// of the arena has no generation left. The workspace is unchanged
    /// (LT-2).
    pub fn undo(&mut self) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    &&& old(self)@.undo.len() > 0
                    &&& restored(old(self)@, old(self)@.undo.last(), final(self)@.now)
                    &&& final(self)@ == undone(old(self)@, final(self)@.now)
                },
                Err(e) => final(self)@ == old(self)@ && (e is NothingToUndo <==> old(
                    self,
                )@.undo.len() == 0) && (e is NothingToUndo || e is Full),
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let ghost w0 = self@;
        let n = self.undo.len();
        if n == 0 {
            return Err(EditError::NothingToUndo);
        }
        let a = match self.arena.restore(&self.undo.as_slice()[n - 1]) {
            Ok(a) => a,
            Err(e) => {
                return Err(e);
            },
        };
        let old_now = self.arena.dup();
        proof {
            let entry = w0.undo[n as int - 1];
            assert(entry == w0.undo.last());
            let (f, inv) = choose|f: spec_fn(NodeId) -> NodeId, inv: spec_fn(NodeId) -> NodeId|
             #[trigger]
                renames(entry, f, inv) && a@ == rename(entry, f, inv);
            lemma_rename_panels_below(entry, f, inv, w0.next_panel);
            assert(restored(w0, entry, a@));
        }
        let mut undo: Vec<arena::Arena> = Vec::new();
        core::mem::swap(&mut self.undo, &mut undo);
        let ghost u0 = undo@;
        let _entry = undo.pop();
        proof {
            let v = Seq::new(undo@.len(), |i: int| undo@[i]@);
            assert(v =~= w0.undo.drop_last());
            assert forall|i: int| 0 <= i < undo@.len() implies (#[trigger] undo@[i]).repr_ok() by {
                assert(undo@[i] == u0[i]);
            }
            assert forall|i: int| 0 <= i < v.len() implies (#[trigger] v[i]).wf()
                && v[i].panels_below(w0.next_panel) by {
                assert(v[i] == w0.undo[i]);
            }
        }
        core::mem::swap(&mut self.undo, &mut undo);
        let mut redo: Vec<arena::Arena> = Vec::new();
        core::mem::swap(&mut self.redo, &mut redo);
        push_stack(&mut redo, old_now);
        proof {
            let v = Seq::new(redo@.len(), |i: int| redo@[i]@);
            assert(v =~= push_bounded(w0.redo, w0.now));
        }
        core::mem::swap(&mut self.redo, &mut redo);
        let ghost w1 = self@;
        proof {
            assert(w1.undo =~= w0.undo.drop_last());
            assert(w1.redo =~= push_bounded(w0.redo, w0.now));
        }
        let closed: Vec<ClosedPanel> = Vec::new();
        self.commit(a, self.next_panel, false, false, None, &closed);
        proof {
            assert(retired_after(w1, self@.now) =~= retired_after(w0, self@.now));
        }
        Ok(())
    }

    /// Restores the arrangement on top of the redo stack (LT-36): the
    /// mirror image of [`Layout::undo`]. The current arrangement goes back
    /// onto the undo stack.
    ///
    /// # Errors
    ///
    /// `NothingToUndo` when the redo stack is empty, and `Full` when a slot
    /// of the arena has no generation left. The workspace is unchanged
    /// (LT-2).
    pub fn redo(&mut self) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    &&& old(self)@.redo.len() > 0
                    &&& restored(old(self)@, old(self)@.redo.last(), final(self)@.now)
                    &&& final(self)@ == redone(old(self)@, final(self)@.now)
                },
                Err(e) => final(self)@ == old(self)@ && (e is NothingToUndo <==> old(
                    self,
                )@.redo.len() == 0) && (e is NothingToUndo || e is Full),
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let ghost w0 = self@;
        let n = self.redo.len();
        if n == 0 {
            return Err(EditError::NothingToUndo);
        }
        let a = match self.arena.restore(&self.redo.as_slice()[n - 1]) {
            Ok(a) => a,
            Err(e) => {
                return Err(e);
            },
        };
        let old_now = self.arena.dup();
        proof {
            let entry = w0.redo[n as int - 1];
            assert(entry == w0.redo.last());
            let (f, inv) = choose|f: spec_fn(NodeId) -> NodeId, inv: spec_fn(NodeId) -> NodeId|
             #[trigger]
                renames(entry, f, inv) && a@ == rename(entry, f, inv);
            lemma_rename_panels_below(entry, f, inv, w0.next_panel);
            assert(restored(w0, entry, a@));
        }
        let mut redo: Vec<arena::Arena> = Vec::new();
        core::mem::swap(&mut self.redo, &mut redo);
        let ghost r0 = redo@;
        let _entry = redo.pop();
        proof {
            let v = Seq::new(redo@.len(), |i: int| redo@[i]@);
            assert(v =~= w0.redo.drop_last());
            assert forall|i: int| 0 <= i < redo@.len() implies (#[trigger] redo@[i]).repr_ok() by {
                assert(redo@[i] == r0[i]);
            }
            assert forall|i: int| 0 <= i < v.len() implies (#[trigger] v[i]).wf()
                && v[i].panels_below(w0.next_panel) by {
                assert(v[i] == w0.redo[i]);
            }
        }
        core::mem::swap(&mut self.redo, &mut redo);
        let mut undo: Vec<arena::Arena> = Vec::new();
        core::mem::swap(&mut self.undo, &mut undo);
        push_stack(&mut undo, old_now);
        proof {
            let v = Seq::new(undo@.len(), |i: int| undo@[i]@);
            assert(v =~= push_bounded(w0.undo, w0.now));
        }
        core::mem::swap(&mut self.undo, &mut undo);
        let ghost w1 = self@;
        proof {
            assert(w1.redo =~= w0.redo.drop_last());
            assert(w1.undo =~= push_bounded(w0.undo, w0.now));
        }
        let closed: Vec<ClosedPanel> = Vec::new();
        self.commit(a, self.next_panel, false, false, None, &closed);
        proof {
            assert(retired_after(w1, self@.now) =~= retired_after(w0, self@.now));
        }
        Ok(())
    }

    /// Opens the most recently closed panel again (LT-34). The front entry
    /// leaves the closed list. If a panel already shows its context, that
    /// panel is focused (LT-19). Otherwise a panel with the entry's facts
    /// is made: at its old tab index in its old group when that group is
    /// still a live tab group, and else in the centre's most recent group.
    /// Returns the panel that was focused or made.
    ///
    /// # Errors
    ///
    /// `NothingClosed` when the closed list is empty, and `Exhausted` when
    /// a panel is needed and the panel counter is spent. The workspace is
    /// unchanged (LT-2).
    pub fn reopen_closed(&mut self) -> (r: Result<PanelId, EditError>)
        ensures
            match r {
                Ok(p) => {
                    let w = old(self)@;
                    let e = w.closed[0];
                    let place = Some((e.group, e.index));
                    let plan = summon_plan(w.now, e.facts, place);
                    &&& w.closed.len() > 0
                    &&& summon_post(w.now, final(self)@.now, e.facts, place, p, w.next_panel)
                    &&& final(self)@ == reopened(
                        w,
                        final(self)@.now,
                        creates(plan),
                        entry_seq(open_closes(w.now, plan)),
                    )
                },
                Err(err) => final(self)@ == old(self)@ && (if old(self)@.closed.len() == 0 {
                    err is NothingClosed
                } else {
                    err is Exhausted && old(self)@.next_panel == u64::MAX
                }),
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let ghost w0 = self@;
        if self.closed.is_empty() {
            return Err(EditError::NothingClosed);
        }
        let e = get(&self.closed, 0);
        let mut a = self.arena.dup();
        let np = self.next_panel;
        match a.summon_op(e.facts, Some((e.group, e.index)), np) {
            Err(err) => Err(err),
            Ok(out) => {
                let mut list: Vec<ClosedPanel> = Vec::new();
                core::mem::swap(&mut self.closed, &mut list);
                let _front = vec_remove(&mut list, 0);
                proof {
                    assert(list@ =~= w0.closed.drop_first());
                    assert forall|i: int| 0 <= i < list@.len() implies (
                    #[trigger] list@[i]).facts.role !is Start by {
                        assert(list@[i] == w0.closed[i + 1]);
                    }
                }
                core::mem::swap(&mut self.closed, &mut list);
                let mut closed: Vec<ClosedPanel> = Vec::new();
                if let Some(c) = out.entry {
                    closed.push(c);
                }
                proof {
                    let plan = summon_plan(w0.now, e.facts, Some((e.group, e.index)));
                    assert(closed@ =~= entry_seq(open_closes(w0.now, plan)));
                }
                if out.created {
                    self.commit(a, np + 1, true, true, None, &closed);
                } else {
                    self.commit(a, np, false, false, None, &closed);
                }
                Ok(out.panel)
            },
        }
    }

    /// Goes back or forward in the jump list (LT-35). Back leads to the
    /// current entry while no tab group has it in front, as after the
    /// settings took its place (D205), and otherwise to the entry before it;
    /// forward leads to the entry after it. When there is no such entry
    /// nothing changes and the answer is `None`.
    ///
    /// A panel that shows the entry's context is focused and keeps its mark.
    /// When none does, one is made: in the place of the first preview tab of
    /// the centre group that had focus last among those that hold one, as
    /// the preview of the same panel (D205), and with no such preview in the
    /// centre's most recent group. The step records nothing: the list is as
    /// it was, and the position is at the entry. Returns the panel that was
    /// focused or made.
    ///
    /// # Errors
    ///
    /// `Exhausted` when a panel is needed and the panel counter is spent.
    /// The workspace is unchanged (LT-2).
    pub fn jump(&mut self, back: bool) -> (r: Result<Option<PanelId>, EditError>)
        ensures
            match r {
                Ok(None) => final(self)@ == old(self)@ && jump_to(old(self)@, back) is None,
                Ok(Some(p)) => jump_contract(old(self)@, final(self)@, back, p),
                Err(err) => {
                    let w = old(self)@;
                    let at = jump_to(w, back).unwrap();
                    &&& final(self)@ == w
                    &&& jump_to(w, back) is Some
                    &&& found(w.now, w.jumps[at - 1].context) is None
                    &&& err is Exhausted
                    &&& w.next_panel == u64::MAX
                },
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let ghost w0 = self@;
        let at = if back {
            if self.jump_at == 0 {
                return Ok(None);
            }
            let current = get(&self.jumps, self.jump_at - 1);
            if !self.arena.in_front_op(current.context) {
                self.jump_at
            } else if self.jump_at >= 2 {
                self.jump_at - 1
            } else {
                return Ok(None);
            }
        } else {
            if self.jump_at >= self.jumps.len() {
                return Ok(None);
            }
            self.jump_at + 1
        };
        let e = get(&self.jumps, at - 1);
        let mut a = self.arena.dup();
        let np = self.next_panel;
        match a.jump_op(e, np) {
            Err(err) => Err(err),
            Ok(out) => {
                let mut closed: Vec<ClosedPanel> = Vec::new();
                if let Some(c) = out.entry {
                    closed.push(c);
                }
                proof {
                    let plan = jump_plan(w0.now, e);
                    assert(closed@ =~= entry_seq(open_closes(w0.now, plan)));
                    let now = a@;
                    assert(!jump_records(w0.jumps, at as nat, now.info[now.focused_panel()].facts));
                }
                if out.created {
                    self.commit_at(a, np + 1, true, true, None, &closed, at);
                } else {
                    self.commit_at(a, np, false, false, None, &closed, at);
                }
                proof {
                    let w1 = WorkspaceModel { jump_at: at as nat, ..w0 };
                    assert(retired_after(w1, self@.now) =~= retired_after(w0, self@.now));
                }
                Ok(Some(out.panel))
            },
        }
    }
}

impl Layout {
    /// Whether [`Layout::jump`] would go anywhere (LT-60): with `back` the
    /// way back, else the way forward. The title bar's buttons are grey
    /// where it would not (D494). A jump that would go somewhere can still
    /// be refused with `Exhausted`, once the panel counter is spent. Nothing
    /// changes here.
    pub fn can_jump(&self, back: bool) -> (r: bool)
        ensures
            r == (jump_to(self@, back) is Some),
            // LT-60 again, by how many entries lie on either side of the
            // position. Forward: exactly with one after it.
            !back ==> (r <==> self@.jumps.len() > self@.jump_at),
            // Back: always with two before it, never with none, and with one
            // exactly while no tab group's active tab shows its context.
            back && self@.jump_at >= 2 ==> r,
            back && self@.jump_at == 0 ==> !r,
            back && self@.jump_at == 1 ==> (r <==> forall|g: NodeId| #[trigger]
                self@.now.is_group(g) ==> self@.now.info[self@.now.tabs(
                    g,
                )[self@.now.nodes[g].kind->active as int]].facts.context != self@.jumps[0].context),
    {
        proof {
            use_type_invariant(self);
        }
        if !back {
            self.jump_at < self.jumps.len()
        } else if self.jump_at == 1 {
            !self.arena.in_front_op(get(&self.jumps, 0).context)
        } else {
            self.jump_at >= 2
        }
    }
}

/// LT-58. The contexts of the jump list, oldest first: every entry, those
/// after the position too.
pub closed spec fn spec_visited(w: WorkspaceModel) -> Seq<super::ContextKey> {
    w.jumps.map_values(|facts: super::PanelFacts| facts.context)
}

/// LT-58. A room, thread or space that focus moves to, and so is recorded
/// (LT-35), is the last one visited, whatever the position was.
pub proof fn lemma_lt58_what_is_recorded_was_visited_last(w: WorkspaceModel, now: LayoutModel)
    requires
        w.jump_at <= w.jumps.len(),
        jump_records(w.jumps, w.jump_at, now.info[now.focused_panel()].facts),
    ensures
        ({
            let after = WorkspaceModel { jumps: jumps_after(w.jumps, w.jump_at, now), ..w };
            &&& spec_visited(after).len() > 0
            &&& spec_visited(after).last() == now.info[now.focused_panel()].facts.context
        }),
{
}

impl Layout {
    /// The contexts of the rooms, threads and spaces focused in this
    /// workspace, oldest first, as the jump list has them (LT-35): every
    /// entry, also those after the position that `jump` moves, a context as
    /// often as the list has it. Nothing changes.
    pub fn visited(&self) -> (r: Vec<super::ContextKey>)
        ensures
            r@ == spec_visited(self@),
            // LT-58, entry by entry.
            r@.len() == self@.jumps.len(),
            forall|i: int| 0 <= i < r@.len() ==> #[trigger] r@[i] == self@.jumps[i].context,
            // The list is bounded (WF-17).
            r@.len() <= super::JUMPS_MAX,
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut contexts: Vec<super::ContextKey> = Vec::with_capacity(self.jumps.len());
        let mut at: usize = 0;
        while at < self.jumps.len()
            invariant
                at <= self.jumps@.len(),
                contexts@.len() == at,
                forall|i: int| 0 <= i < at ==> #[trigger] contexts@[i] == self.jumps@[i].context,
            decreases self.jumps@.len() - at,
        {
            contexts.push(get(&self.jumps, at).context);
            at += 1;
        }
        contexts
    }
}

} // verus!
