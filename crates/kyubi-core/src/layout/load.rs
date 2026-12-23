// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The strict loader, the layout switch and pruning (LT-12, LT-37):
//! `from_nested` turns a description into a workspace exactly when the
//! description is well formed, `apply_layout` does the same while keeping
//! the room being read, and `prune` loads a preset without the panels
//! whose view is unavailable.
//!
//! A loaded workspace is a new workspace. Its nodes and panels are numbered
//! from the description's tables, so no `NodeId` or `PanelId` of the
//! workspace it replaces means anything in it.
use super::arena::{Arena, panel_ref};
#[cfg(verus_only)]
use super::desc::*;
use super::desc::{LayoutDesc, PanelRef};
#[cfg(verus_only)]
use super::frame::*;
#[cfg(verus_only)]
use super::geometry::*;
#[cfg(verus_only)]
use super::local::first_in_reading;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::open::*;
#[cfg(verus_only)]
use super::ops::survivors_stay;
#[cfg(verus_only)]
use super::repair::lemma_frame;
#[cfg(verus_only)]
use super::shape::{links_survive, listed_post};
#[cfg(verus_only)]
use super::trace::{CloseTrace, prunes_in_order};
use super::util::{get, index_of_panel, one};
#[cfg(verus_only)]
use super::util::{
    keep, lemma_keep_contains, lemma_keep_no_duplicates, lemma_keep_step, lemma_push_contains,
};
#[cfg(verus_only)]
use super::*;
use super::{ContextKey, Layout, NodeId, PanelId, PanelRole, ProfileRef, Region};
use vstd::prelude::*;

verus! {

/// Why a description was refused (LT-12).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LoadError {
    /// An index names no entry of its table, a panel gives both a thread
    /// mark and a preview mark, the centre has no root, or the tables are
    /// too large to number.
    BadIndex,
    /// The arrangement the description means is not well formed.
    NotWellFormed,
    /// The panel counter is spent when a start panel is needed. Only
    /// `apply_layout_within` returns it.
    Exhausted,
}

/// Every node but `x`, as a predicate.
pub open spec fn not_node(x: NodeId) -> spec_fn(NodeId) -> bool {
    |n: NodeId| n != x
}

/// LT-12: the focus history taken when a description gives none: the
/// focused group, followed by the other groups of the centre, the left
/// dock, the right dock and the bottom dock, each in reading order.
pub open spec fn default_mru(
    focus: NodeId,
    c: Seq<NodeId>,
    l: Seq<NodeId>,
    r: Seq<NodeId>,
    b: Seq<NodeId>,
) -> Seq<NodeId> {
    seq![focus] + keep(c + l + r + b, not_node(focus))
}

/// LT-12: `m` is the arrangement loaded from description `d`: the
/// arrangement the description means, with the default focus history when
/// the description gives none.
pub open spec fn loaded_now(m: LayoutModel, d: LayoutSpec) -> bool {
    let e = described(d);
    if d.mru is Some {
        m == e
    } else {
        exists|c: Seq<NodeId>, l: Seq<NodeId>, r: Seq<NodeId>, b: Seq<NodeId>|
            #![trigger default_mru(e.focus, c, l, r, b)]
            {
                &&& is_reading_order(e, Region::Centre, c)
                &&& is_reading_order(e, Region::Left, l)
                &&& is_reading_order(e, Region::Right, r)
                &&& is_reading_order(e, Region::Bottom, b)
                &&& m == (LayoutModel { mru: default_mru(e.focus, c, l, r, b), ..e })
            }
    }
}

/// A workspace that was just made (LT-12): its histories are empty, and no
/// node of it has been retired.
pub open spec fn fresh(w: WorkspaceModel, start: ContextKey) -> bool {
    &&& w.closed.len() == 0
    &&& w.jumps.len() == 0
    &&& w.jump_at == 0
    &&& w.undo.len() == 0
    &&& w.redo.len() == 0
    &&& w.resize_run is None
    &&& w.start == start
    &&& w.retired == ISet::<NodeId>::empty()
}

/// LT-12: what `from_nested` returns for description `d`: the arrangement
/// loaded from it, with no zoom and empty histories, and the
/// panel counter one past the largest `PanelId` present.
pub open spec fn loaded(w: WorkspaceModel, d: LayoutSpec, start: ContextKey) -> bool {
    &&& loaded_now(w.now, d)
    &&& fresh(w, start)
    &&& w.next_panel == panel_count(d)
}

/// LT-37: the focused panel of workspace `w` is carried into the
/// arrangement `base` that replaces it: it shows a room, thread or space
/// that no panel of `base` shows.
pub open spec fn carries_focus(w: WorkspaceModel, base: LayoutModel) -> bool {
    let f = w.now.info[w.now.focused_panel()].facts;
    f.per_room && f.role !is Start && found(base, f.context) is None
}

/// LT-37: what `apply_layout` returns: the workspace loaded from `d`, and
/// when the focused panel of `w` is carried, a panel with its facts made
/// and focused in the first centre group in reading order, where it
/// replaces a start panel or else becomes the last tab.
pub open spec fn applied(w: WorkspaceModel, l: WorkspaceModel, d: LayoutSpec) -> bool {
    let f = w.now.info[w.now.focused_panel()].facts;
    &&& fresh(l, w.start)
    &&& exists|base: LayoutModel| #[trigger]
        loaded_now(base, d) && if carries_focus(w, base) {
            &&& l.next_panel == panel_count(d) + 1
            &&& exists|first: NodeId| #[trigger]
                first_in_reading(base, Region::Centre, first) && summon_post(
                    base,
                    l.now,
                    f,
                    Some((first, usize::MAX)),
                    l.now.focused_panel(),
                    panel_count(d) as nat,
                )
        } else {
            l.now == base && l.next_panel == panel_count(d)
        }
}

/// LT-37: `q` is a panel that one of the first `n` entries of `unavailable`
/// names, and not a start panel. An entry that names no panel of the
/// description names nothing.
pub open spec fn pruned_upto(
    d: LayoutSpec,
    base: LayoutModel,
    unavailable: Seq<PanelRef>,
    n: int,
    q: PanelId,
) -> bool {
    exists|i: int|
        0 <= i < n && panel_ref_ok(d, #[trigger] unavailable[i]) && panel_of(d, unavailable[i]) == q
            && base.info[q].facts.role !is Start
}

/// LT-37: what pruning does to the loaded arrangement `base`: exactly the
/// named panels leave, by `close`'s rules. Every panel that stays keeps
/// its facts, its group and its region; any panel that joins is a fresh
/// start panel, made when the centre lost its last panel; no dock's size
/// changes; the links are those of the panels and groups that stay; and
/// focus, zoom, the focus history, the marks and the docks are as the
/// closes leave them ([`closes_leave`]).
pub open spec fn prune_post(
    base: LayoutModel,
    m2: LayoutModel,
    d: LayoutSpec,
    unavailable: Seq<PanelRef>,
    next: nat,
    next2: nat,
    start_key: ContextKey,
) -> bool {
    &&& forall|q: PanelId| #[trigger]
        base.info.contains_key(q) ==> (m2.info.contains_key(q) <==> !pruned_upto(
            d,
            base,
            unavailable,
            unavailable.len() as int,
            q,
        ))
    &&& forall|q: PanelId| #[trigger]
        m2.info.contains_key(q) && !base.info.contains_key(q) ==> next <= q.spec_raw() < next2
            && m2.info[q].facts == start_facts(start_key)
    &&& survivors_stay(base, m2)
    &&& next <= next2
    &&& m2.dock_size == base.dock_size
    &&& links_survive(base, m2)
    &&& closes_leave(base, m2)
}

/// LT-37: `prune` takes the loaded arrangement `base` to `m2` one named
/// panel after another. Each panel is closed by `close`'s rules, so the
/// group and the dock it leaves empty are removed and its links go with
/// it, and each split that loses a child and keeps two or more has its
/// weights re-normalized by largest remainder ([`prunes_in_order`]). The
/// panels pruned are the named ones, each once.
pub open spec fn pruned_in_steps(
    base: LayoutModel,
    m2: LayoutModel,
    d: LayoutSpec,
    unavailable: Seq<PanelRef>,
    next: nat,
    next2: nat,
    start_key: ContextKey,
) -> bool {
    exists|t: CloseTrace, victims: Seq<PanelId>| #[trigger]
        prunes_in_order(t, base, m2, victims, next, next2, start_key) && victims.no_duplicates()
            && forall|q: PanelId|
            victims.contains(q) <==> pruned_upto(d, base, unavailable, unavailable.len() as int, q)
}

/// LT-37: what `prune` returns: the workspace loaded from `d` without the
/// panels `unavailable` names, with empty histories.
pub open spec fn pruned(
    l: WorkspaceModel,
    d: LayoutSpec,
    unavailable: Seq<PanelRef>,
    start: ContextKey,
) -> bool {
    &&& fresh(l, start)
    &&& exists|base: LayoutModel| #[trigger]
        loaded_now(base, d) && prune_post(
            base,
            l.now,
            d,
            unavailable,
            panel_count(d) as nat,
            l.next_panel,
            start,
        ) && pruned_in_steps(
            base,
            l.now,
            d,
            unavailable,
            panel_count(d) as nat,
            l.next_panel,
            start,
        )
}

/// Two sequences without duplicates that share no element join into one
/// without duplicates.
proof fn lemma_join_distinct(a: Seq<NodeId>, b: Seq<NodeId>)
    requires
        a.no_duplicates(),
        b.no_duplicates(),
        forall|x: NodeId| #[trigger] a.contains(x) ==> !b.contains(x),
    ensures
        (a + b).no_duplicates(),
        forall|x: NodeId| #[trigger] (a + b).contains(x) <==> a.contains(x) || b.contains(x),
{
    let s = a + b;
    assert forall|i: int, j: int| 0 <= i < s.len() && 0 <= j < s.len() && i != j implies s[i]
        != s[j] by {
        if i < a.len() && j >= a.len() {
            assert(a.contains(a[i]));
            assert(b.contains(b[j - a.len()]));
        } else if j < a.len() && i >= a.len() {
            assert(a.contains(a[j]));
            assert(b.contains(b[i - a.len()]));
        }
    }
    assert forall|x: NodeId| s.contains(x) <==> a.contains(x) || b.contains(x) by {
        if s.contains(x) {
            let k = choose|k: int| 0 <= k < s.len() && s[k] == x;
            if k < a.len() {
                assert(a[k] == x);
            } else {
                assert(b[k - a.len()] == x);
            }
        }
        if a.contains(x) {
            let k = choose|k: int| 0 <= k < a.len() && a[k] == x;
            assert(s[k] == x);
        }
        if b.contains(x) {
            let k = choose|k: int| 0 <= k < b.len() && b[k] == x;
            assert(s[a.len() + k] == x);
        }
    }
}

/// LT-12: the default focus history is one: it begins with the focused
/// group, repeats no group, and names tab groups only.
proof fn lemma_default_mru(
    m: LayoutModel,
    c: Seq<NodeId>,
    l: Seq<NodeId>,
    r: Seq<NodeId>,
    b: Seq<NodeId>,
)
    requires
        m.is_group(m.focus),
        is_reading_order(m, Region::Centre, c),
        is_reading_order(m, Region::Left, l),
        is_reading_order(m, Region::Right, r),
        is_reading_order(m, Region::Bottom, b),
    ensures
        ({
            let mru = default_mru(m.focus, c, l, r, b);
            &&& mru.len() >= 1
            &&& mru[0] == m.focus
            &&& mru.no_duplicates()
            &&& forall|i: int| 0 <= i < mru.len() ==> m.is_group(#[trigger] mru[i])
        }),
{
    lemma_join_distinct(c, l);
    assert forall|x: NodeId| #[trigger] (c + l).contains(x) implies !r.contains(x) by {
        assert(c.contains(x) || l.contains(x));
    }
    lemma_join_distinct(c + l, r);
    assert forall|x: NodeId| #[trigger] (c + l + r).contains(x) implies !b.contains(x) by {
        assert((c + l).contains(x) || r.contains(x));
        assert(c.contains(x) || l.contains(x) || r.contains(x));
    }
    lemma_join_distinct(c + l + r, b);
    let all = c + l + r + b;
    let pred = not_node(m.focus);
    let rest = keep(all, pred);
    lemma_keep_no_duplicates(all, pred);
    lemma_keep_contains(all, pred, m.focus);
    let mru = default_mru(m.focus, c, l, r, b);
    assert forall|i: int| 0 <= i < mru.len() implies m.is_group(#[trigger] mru[i]) by {
        if i > 0 {
            assert(mru[i] == rest[i - 1]);
            assert(rest.contains(rest[i - 1]));
            lemma_keep_contains(all, pred, rest[i - 1]);
        }
    }
    assert forall|i: int, j: int| 0 <= i < mru.len() && 0 <= j < mru.len() && i != j implies mru[i]
        != mru[j] by {
        if i > 0 {
            assert(rest.contains(rest[i - 1]));
        }
        if j > 0 {
            assert(rest.contains(rest[j - 1]));
        }
    }
}

/// Appends `w` to `v`.
fn append(v: &mut Vec<NodeId>, w: &Vec<NodeId>)
    ensures
        final(v)@ == old(v)@ + w@,
{
    let mut k: usize = 0;
    while k < w.len()
        invariant
            k <= w@.len(),
            v@ == old(v)@ + w@.take(k as int),
        decreases w@.len() - k,
    {
        v.push(get(w, k));
        proof {
            assert(w@.take(k as int + 1) =~= w@.take(k as int).push(w@[k as int]));
            assert(v@ =~= old(v)@ + w@.take(k as int + 1));
        }
        k += 1;
    }
    proof {
        assert(w@.take(w@.len() as int) =~= w@);
    }
}

impl Arena {
    /// LT-12: the arena of description `d` and its panel count, exactly
    /// when the description is well formed. A description without a focus
    /// history gets the default one.
    pub(crate) fn load(d: &LayoutDesc) -> (r: Result<(Arena, u64), LoadError>)
        ensures
            r is Ok <==> desc_wf(d@),
            r matches Ok((a, next)) ==> a.repr_ok() && a@.wf() && loaded_now(a@, d@) && next
                == panel_count(d@) && next < u64::MAX && a@.panels_below(next as nat),
            r matches Err(e) ==> (e is BadIndex <==> !refs_ok(d@)) && e !is Exhausted,
    {
        let Some(mut a) = Arena::from_desc(d) else {
            return Err(LoadError::BadIndex);
        };
        if !a.check_wf() {
            return Err(LoadError::NotWellFormed);
        }
        let ghost e = a@;
        if d.mru.is_none() {
            let focus = a.focus();
            let mut all = a.reading_order(Region::Centre);
            let ghost c = all@;
            let left = a.reading_order(Region::Left);
            let right = a.reading_order(Region::Right);
            let bottom = a.reading_order(Region::Bottom);
            append(&mut all, &left);
            append(&mut all, &right);
            append(&mut all, &bottom);
            let mut mru = one(focus);
            let mut k: usize = 0;
            proof {
                assert(all@.take(0) =~= Seq::<NodeId>::empty());
                assert(mru@ =~= seq![focus] + keep(all@.take(0), not_node(focus)));
            }
            while k < all.len()
                invariant
                    k <= all@.len(),
                    mru@ == seq![focus] + keep(all@.take(k as int), not_node(focus)),
                decreases all@.len() - k,
            {
                let n = get(&all, k);
                let ghost before = mru@;
                proof {
                    lemma_keep_step(all@, not_node(focus), k as int);
                }
                if !n.same(focus) {
                    mru.push(n);
                    proof {
                        assert(mru@ =~= seq![focus] + keep(
                            all@.take(k as int),
                            not_node(focus),
                        ).push(n));
                    }
                }
                k += 1;
            }
            proof {
                assert(all@.take(all@.len() as int) =~= all@);
                assert(all@ == c + left@ + right@ + bottom@);
                assert(mru@ == default_mru(e.focus, c, left@, right@, bottom@));
                lemma_default_mru(e, c, left@, right@, bottom@);
            }
            a.set_mru(mru);
            proof {
                lemma_frame(e, a@);
                assert(a@.is_group(a@.focus));
            }
        }
        let next = d.centre.panels.len() as u64 + d.left.panels.len() as u64
            + d.right.panels.len() as u64 + d.bottom.panels.len() as u64;
        Ok((a, next))
    }
}

impl Layout {
    /// The workspace a description means (LT-12): the restoring
    /// constructor, for session files, saved layouts and presets alike. It
    /// is strict. The result has no zoom and empty histories; thread marks
    /// and preview marks are kept as given (D110), so a saved preview is a
    /// preview again. Its nodes and panels are numbered
    /// in table order: region by region (centre, left, right, bottom),
    /// each table from its first entry. The workspace is of profile
    /// `profile` (LT-48). No panel of the description is asked about:
    /// [`Layout::from_nested_within`] is this loader behind the profile
    /// check (LT-50).
    ///
    /// # Errors
    ///
    /// `BadIndex` when an index of the description is out of range, the
    /// centre has no root, or the tables are too large to number, and
    /// `NotWellFormed` when the arrangement described breaks a rule of the
    /// workspace (WF-1 to WF-8 and WF-10 to WF-16).
    pub fn from_nested(d: &LayoutDesc, start: ContextKey, profile: ProfileRef) -> (r: Result<
        Layout,
        LoadError,
    >)
        ensures
            r is Ok <==> desc_wf(d@),
            r matches Ok(l) ==> loaded(l@, d@, start) && l@.profile == profile,
            r matches Err(e) ==> (e is BadIndex <==> !refs_ok(d@)) && e !is Exhausted,
    {
        match Arena::load(d) {
            Err(e) => Err(e),
            Ok((arena, next_panel)) => Ok(
                Layout {
                    arena,
                    closed: Vec::new(),
                    jumps: Vec::new(),
                    jump_at: 0,
                    undo: Vec::new(),
                    redo: Vec::new(),
                    next_panel,
                    resize_run: None,
                    start,
                    profile,
                    _retired: Ghost(ISet::empty()),
                },
            ),
        }
    }

    /// The workspace a preset means without the panels whose view is
    /// unavailable (LT-37): the workspace `from_nested` makes of `d`, with
    /// each panel that `unavailable` names closed by `close`'s rules, in the
    /// order they are first named. So a group or a dock they leave empty is
    /// removed, their links go with them, and a centre left empty gets a
    /// start panel. A split that loses a child and keeps two or more has
    /// the weights of the children that stay re-normalized by largest
    /// remainder, each time it loses one; a split left with one child is
    /// replaced by that child, which takes its weight. A start panel is
    /// never pruned, and an entry that names no panel is skipped. The
    /// workspace is of profile `profile` (LT-48); [`Layout::prune_within`]
    /// is this loader behind the profile check (LT-50).
    ///
    /// # Errors
    ///
    /// As [`Layout::from_nested`]. It is never `Exhausted`: a description
    /// that loads leaves the panel counter below its end, and the centre
    /// needs at most one start panel (stated 2026-12-18 with LT-50's drops,
    /// which rely on it).
    pub fn prune(
        d: &LayoutDesc,
        unavailable: &Vec<PanelRef>,
        start: ContextKey,
        profile: ProfileRef,
    ) -> (r: Result<Layout, LoadError>)
        ensures
            r is Ok <==> desc_wf(d@),
            r matches Ok(l) ==> desc_wf(d@) && pruned(l@, d@, unavailable@, start) && l@.profile
                == profile,
            r matches Err(e) ==> (e is BadIndex <==> !refs_ok(d@)) && (e is NotWellFormed
                ==> !desc_wf(d@)) && (e is Exhausted ==> desc_wf(d@)),
    {
        match Layout::prune_parts(d, unavailable, start) {
            Err(e) => Err(e),
            Ok((arena, next_panel)) => Ok(
                Layout {
                    arena,
                    closed: Vec::new(),
                    jumps: Vec::new(),
                    jump_at: 0,
                    undo: Vec::new(),
                    redo: Vec::new(),
                    next_panel,
                    resize_run: None,
                    start,
                    profile,
                    _retired: Ghost(ISet::empty()),
                },
            ),
        }
    }

    /// The arrangement and the panel counter of the workspace `prune`
    /// gives (LT-37). It has no zoom, and a counter at its end means a
    /// start panel was made in the centre: what `prune_within`'s drops
    /// rely on (LT-50).
    #[expect(clippy::collapsible_if, reason = "Verus does not support `if let` chains")]
    pub(super) fn prune_parts(d: &LayoutDesc, unavailable: &Vec<PanelRef>, start: ContextKey) -> (r:
        Result<(Arena, u64), LoadError>)
        ensures
            r is Ok <==> desc_wf(d@),
            r matches Err(e) ==> (e is BadIndex <==> !refs_ok(d@)) && (e is NotWellFormed
                ==> !desc_wf(d@)) && (e is Exhausted ==> desc_wf(d@)),
            r matches Ok((a, next)) ==> {
                &&& desc_wf(d@)
                &&& a.repr_ok()
                &&& a@.wf()
                &&& a@.panels_below(next as nat)
                &&& a@.zoomed is None
                &&& exists|base: LayoutModel| #[trigger]
                    loaded_now(base, d@) && prune_post(
                        base,
                        a@,
                        d@,
                        unavailable@,
                        panel_count(d@) as nat,
                        next as nat,
                        start,
                    ) && pruned_in_steps(
                        base,
                        a@,
                        d@,
                        unavailable@,
                        panel_count(d@) as nat,
                        next as nat,
                        start,
                    )
                &&& next >= u64::MAX ==> exists|s: PanelId| #[trigger]
                    a@.info.contains_key(s) && a@.info[s].facts.role is Start && a@.panel_region(
                        s,
                    ) is Centre
            },
    {
        let (mut arena, next) = match Arena::load(d) {
            Err(e) => {
                return Err(e);
            },
            Ok(x) => x,
        };
        let ghost base = arena@;
        let mut victims: Vec<PanelId> = Vec::new();
        let mut k: usize = 0;
        while k < unavailable.len()
            invariant
                k <= unavailable@.len(),
                arena@ == base,
                arena.repr_ok(),
                next < u64::MAX,
                refs_ok(d@),
                base.info == described(d@).info,
                victims@.no_duplicates(),
                forall|q: PanelId|
                    victims@.contains(q) <==> pruned_upto(d@, base, unavailable@, k as int, q),
                forall|i: int|
                    0 <= i < victims@.len() ==> base.info.contains_key(#[trigger] victims@[i])
                        && base.info[victims@[i]].facts.role !is Start,
            decreases unavailable@.len() - k,
        {
            let u = get(unavailable, k);
            let ghost prev = victims@;
            let ghost mut pushed: Option<PanelId> = None;
            if let Some(q) = panel_ref(d, u) {
                if !matches!(arena.panel_facts(q).role, PanelRole::Start) && index_of_panel(
                    &victims,
                    q,
                ).is_none() {
                    victims.push(q);
                    proof {
                        pushed = Some(q);
                        lemma_push_contains(prev, q);
                        assert forall|x: int, y: int|
                            0 <= x < victims@.len() && 0 <= y < victims@.len() && x
                                != y implies victims@[x] != victims@[y] by {
                            if x < prev.len() && y < prev.len() {
                            } else if x < prev.len() {
                                assert(prev.contains(prev[x]));
                            } else {
                                assert(prev.contains(prev[y]));
                            }
                        }
                    }
                }
            }
            proof {
                assert forall|x: PanelId|
                    victims@.contains(x) <==> pruned_upto(
                        d@,
                        base,
                        unavailable@,
                        k as int + 1,
                        x,
                    ) by {
                    let hit = panel_ref_ok(d@, u) && panel_of(d@, u) == x
                        && base.info[x].facts.role !is Start;
                    if pruned_upto(d@, base, unavailable@, k as int + 1, x) {
                        let i = choose|i: int|
                            0 <= i < k + 1 && panel_ref_ok(d@, #[trigger] unavailable@[i])
                                && panel_of(d@, unavailable@[i]) == x
                                && base.info[x].facts.role !is Start;
                        if i < k {
                            assert(pruned_upto(d@, base, unavailable@, k as int, x));
                        } else {
                            assert(hit);
                        }
                    }
                    if pruned_upto(d@, base, unavailable@, k as int, x) {
                        let i = choose|i: int|
                            0 <= i < k && panel_ref_ok(d@, #[trigger] unavailable@[i]) && panel_of(
                                d@,
                                unavailable@[i],
                            ) == x && base.info[x].facts.role !is Start;
                        assert(pruned_upto(d@, base, unavailable@, k as int + 1, x));
                    }
                    if hit {
                        assert(unavailable@[k as int] == u);
                        assert(pruned_upto(d@, base, unavailable@, k as int + 1, x));
                        assert(victims@.contains(x)) by {
                            if pushed is None {
                                assert(prev.contains(x));
                            }
                        }
                    }
                }
                assert forall|i: int| 0 <= i < victims@.len() implies base.info.contains_key(
                    #[trigger] victims@[i],
                ) && base.info[victims@[i]].facts.role !is Start by {
                    if i < prev.len() {
                        assert(victims@[i] == prev[i]);
                    }
                }
            }
            k += 1;
        }
        match arena.close_listed(&victims, false, next, start) {
            Err(_) => Err(LoadError::Exhausted),
            Ok(next_panel) => {
                proof {
                    assert(pruned_in_steps(
                        base,
                        arena@,
                        d@,
                        unavailable@,
                        next as nat,
                        next_panel as nat,
                        start,
                    )) by {
                        let t = choose|t: CloseTrace| #[trigger]
                            prunes_in_order(
                                t,
                                base,
                                arena@,
                                victims@,
                                next as nat,
                                next_panel as nat,
                                start,
                            );
                        assert(prunes_in_order(
                            t,
                            base,
                            arena@,
                            victims@,
                            next as nat,
                            next_panel as nat,
                            start,
                        ) && victims@.no_duplicates());
                    }
                    assert(loaded_now(base, d@));
                    assert(base.zoomed is None);
                    if next_panel >= u64::MAX {
                        let s = choose|s: PanelId| #[trigger]
                            arena@.info.contains_key(s) && !base.info.contains_key(s)
                                && arena@.info[s].facts == start_facts(start)
                                && arena@.panel_region(s) is Centre;
                        assert(arena@.info[s].facts.role is Start);
                    }
                }
                Ok((arena, next_panel))
            },
        }
    }

    /// The workspace that replaces this one when layout `d` is applied
    /// (LT-37): the workspace `from_nested` makes of `d`, except that when
    /// the focused panel here shows a room, thread or space that the new
    /// layout does not hold, a panel for it is made and focused in the new
    /// layout's first centre group in reading order. It replaces a start
    /// panel there, and is otherwise the group's last tab. This workspace
    /// is not changed. The new workspace has this one's profile (LT-48);
    /// [`Layout::apply_layout_within`] is this loader behind the profile
    /// check (LT-50).
    ///
    /// # Errors
    ///
    /// As [`Layout::from_nested`].
    pub fn apply_layout(&self, d: &LayoutDesc) -> (r: Result<Layout, LoadError>)
        ensures
            r is Ok <==> desc_wf(d@),
            r matches Ok(l) ==> applied(self@, l@, d@) && l@.profile == self@.profile,
            r matches Err(e) ==> (e is BadIndex <==> !refs_ok(d@)) && e !is Exhausted,
    {
        proof {
            use_type_invariant(self);
            self@.now.lemma_node(self@.now.focus);
            self@.now.lemma_tab(
                self@.now.focus,
                self@.now.nodes[self@.now.focus].kind->active as int,
            );
        }
        let (mut arena, next) = match Arena::load(d) {
            Err(e) => {
                return Err(e);
            },
            Ok(x) => x,
        };
        let ghost base = arena@;
        let focus = self.arena.focus();
        let active = self.arena.active(focus);
        let facts = self.arena.panel_facts(get(&self.arena.tabs(focus), active));
        let mut next_panel = next;
        if facts.per_room && !matches!(facts.role, PanelRole::Start) && arena.find_op(
            facts.context,
        ).is_none() {
            let order = arena.reading_order(Region::Centre);
            let _witness = arena.default_group_op();
            proof {
                assert(order@.contains(_witness));
            }
            let first = get(&order, 0);
            proof {
                assert(order@.contains(order@[0]));
                assert(first_in_reading(base, Region::Centre, first));
            }
            if arena.summon_op(facts, Some((first, usize::MAX)), next).is_ok() {
                next_panel = next + 1;
            }
        }
        Ok(
            Layout {
                arena,
                closed: Vec::new(),
                jumps: Vec::new(),
                jump_at: 0,
                undo: Vec::new(),
                redo: Vec::new(),
                next_panel,
                resize_run: None,
                start: self.start,
                profile: self.profile,
                _retired: Ghost(ISet::empty()),
            },
        )
    }
}

} // verus!
