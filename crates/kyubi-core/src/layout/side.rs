// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! One view beside a room (LT-61 to LT-63, D961): what the shell opens from a
//! room, or from a view of one, when `tabs.keep_previews` is `when-asked`.
//!
//! Room info, a search, the members, a person, the thread list, a message's
//! source and a thread then share the room's one place. The panel there
//! carries the mark a thread panel has, `(room, Thread)`, so WF-12 allows one
//! for each timeline, `pin_preview` and a move keep it (LT-30), and a room
//! looked at in place of another takes it over (LT-20, D615).
//!
//! [`side_opener`] says whose view an open is, [`side_plan`] where it lands.
//! What carrying the plan out does is `open_create_post`'s, with the
//! timeline as the opener and the kind `Thread`, whatever role the view has.
#[cfg(verus_only)]
use super::edit::*;
#[cfg(verus_only)]
use super::keyboard::alone_in_region;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::moves::*;
#[cfg(verus_only)]
use super::open::*;
#[cfg(verus_only)]
use super::ops::*;
#[cfg(verus_only)]
use super::props::no_place;
#[cfg(verus_only)]
use super::tree::beside_err;
#[cfg(verus_only)]
use super::util::*;
#[cfg(verus_only)]
use super::*;
use super::{EditError, Layout, PanelFacts, PanelId};
use vstd::prelude::*;

verus! {

/// `t` is a live timeline.
pub open spec fn is_timeline(m: LayoutModel, t: PanelId) -> bool {
    m.info.contains_key(t) && m.info[t].facts.role is Timeline
}

/// LT-61: the timeline that panel `p` belongs to by itself: the one whose view
/// beside it `p` is, by its mark, and else `p`, when it is a timeline. One
/// step: whether that timeline is itself another's view is not asked.
pub open spec fn side_timeline(m: LayoutModel, p: PanelId) -> Option<PanelId> {
    match m.info[p].opened_by {
        Some((t, OpenedAs::Thread)) => Some(t),
        _ => if m.info[p].facts.role is Timeline {
            Some(p)
        } else {
            None
        },
    }
}

/// The panel in front in tab group `g`: its active tab.
pub open spec fn front(m: LayoutModel, g: NodeId) -> PanelId {
    m.tabs(g)[m.nodes[g].kind->active as int]
}

/// LT-61: the tab groups of the centre that have a timeline, or a timeline's
/// view, in front.
pub open spec fn fronts_a_timeline(m: LayoutModel) -> spec_fn(NodeId) -> bool {
    |g: NodeId|
        m.is_group(g) && m.nodes[g].region is Centre && side_timeline(m, front(m, g)) is Some
}

/// LT-61: the timeline an open from panel `from` is made for. A view beside a
/// timeline opens for that timeline, and a timeline for itself. Any other
/// panel, such as a search that was kept, opens for the timeline used last in
/// the centre: the one in front, or whose view is in front, in the most recent
/// centre group of the focus history that has one in front.
pub open spec fn side_opener(m: LayoutModel, from: PanelId) -> Option<PanelId> {
    if !m.info.contains_key(from) {
        None
    } else if side_timeline(m, from) is Some {
        side_timeline(m, from)
    } else {
        match first_such(m.mru, fronts_a_timeline(m)) {
            Some(g) => side_timeline(m, front(m, g)),
            None => None,
        }
    }
}

/// LT-62: the place beside timeline `t` where it has no view yet: the group its
/// target link names; for a timeline of the centre without one, the most recent
/// other centre group that holds a timeline's view; and else its default
/// target. It is where a thread would open (LT-30).
pub open spec fn side_target(m: LayoutModel, t: PanelId) -> OpenTarget {
    match link_target(m, t) {
        Some(g) => OpenTarget::Group(g),
        None => match first_such(m.mru, holds_thread(m, m.info[t].group)) {
            Some(g) if m.panel_region(t) is Centre => OpenTarget::Group(g),
            _ => default_target(m, t),
        },
    }
}

/// LT-62: where the view of a context that is not open lands, opened for
/// timeline `t`.
///
/// It replaces `t`'s view, wherever that stands in a region an open for `t` may
/// land in (LT-16), `t`'s own group included. Where `t` has none, it goes to
/// [`side_target`], and there replaces the first tab that is some timeline's
/// view. Without one there it lands as a thread does: in place of the start
/// panel, as the tab after the active one, or in a new group to the right.
pub open spec fn side_plan(m: LayoutModel, t: PanelId) -> OpenPlan {
    let old = marked_by(m, t, OpenedAs::Thread);
    if old is Some && old.unwrap() != t && allowed_region(m, t, m.panel_region(old.unwrap())) {
        OpenPlan::Replace(old.unwrap())
    } else {
        match side_target(m, t) {
            OpenTarget::Group(g) => match first_such(m.tabs(g), thread_marked(m)) {
                Some(v) => OpenPlan::Replace(v),
                None => land_in(m, g, OpenKind::Thread),
            },
            OpenTarget::RightOf(g) => land_at(m, OpenTarget::RightOf(g), OpenKind::Thread),
        }
    }
}

/// LT-62: what opening the context of `facts` for timeline `t` does and
/// returns.
///
/// A context that is open is focused and nothing else changes, its mark
/// included (LT-19): this open asks for no tab, so a preview it finds stays one
/// (D960). Otherwise one panel is made where [`side_plan`] says, marked as
/// `t`'s view and focused, and the open does what a thread open does
/// (`open_create_post`): the panel it replaces is the only one that leaves,
/// and a timeline of the centre without a target link gets one to the group
/// the view landed in, unless that is its own (`makes_thread_place`).
pub open spec fn open_side_post(
    m: LayoutModel,
    m2: LayoutModel,
    t: PanelId,
    facts: PanelFacts,
    p: PanelId,
    next: nat,
) -> bool {
    match found(m, facts.context) {
        Some(q) => p == q && m.info.contains_key(q) && m.info[q].facts.context == facts.context
            && jump_focus_post(m, m2, q),
        None => {
            let plan = side_plan(m, t);
            &&& forall|q: PanelId| #[trigger]
                m.info.contains_key(q) ==> m.info[q].facts.context != facts.context
            &&& plan_lands(m, t, plan)
            &&& room_for(m, plan)
            &&& open_create_post(m, m2, t, facts, OpenKind::Thread, plan, p, next)
            &&& allowed_region(m, t, m2.nodes[m2.info[p].group].region)
        },
    }
}

/// LT-62: what `open_side(from, facts)` leaves when it succeeds and returns
/// `p`. An open that makes a panel is one undo step and records the panel it
/// replaced as closed; one that focuses pushes nothing.
pub open spec fn open_side_contract(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    from: PanelId,
    facts: PanelFacts,
    p: PanelId,
) -> bool {
    let m = w.now;
    &&& m.info.contains_key(from)
    &&& facts.role !is Start
    &&& match side_opener(m, from) {
        Some(t) => {
            &&& is_timeline(m, t)
            &&& open_side_post(m, w2.now, t, facts, p, w.next_panel)
            &&& w2 == (if found(m, facts.context) is None {
                pushed(w, w2.now, 1, entry_seq(open_closes(m, side_plan(m, t))))
            } else {
                replaced(w, w2.now)
            })
        },
        None => false,
    }
}

/// LT-62: why `open_side(from, facts)` was refused. The reasons are asked in
/// this order. Want of room is one only where a group has to be made.
pub open spec fn open_side_err(
    m: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    next: nat,
    e: EditError,
) -> bool {
    if !m.info.contains_key(from) {
        e is Stale
    } else if facts.role is Start {
        e is StartPanel
    } else {
        match side_opener(m, from) {
            None => e is NotNavigation,
            Some(t) => {
                &&& found(m, facts.context) is None
                &&& if next == u64::MAX {
                    e is Exhausted
                } else {
                    match side_plan(m, t) {
                        OpenPlan::Beside(g, axis, _) => beside_err(m, g, axis, e),
                        _ => false,
                    }
                }
            },
        }
    }
}

/// LT-63: panel `p` can become the preview of navigation panel `nav` where it
/// stands. `nav` has none, `p` has no mark and is no start panel, and it is in
/// the centre, where the next preview may always take its place (LT-16,
/// LT-20).
pub open spec fn can_hold(m: LayoutModel, nav: PanelId, p: PanelId) -> bool {
    &&& m.info.contains_key(nav)
    &&& m.info.contains_key(p)
    &&& nav != p
    &&& m.info[nav].facts.role is Navigation
    &&& marked_by(m, nav, OpenedAs::Preview) is None
    &&& m.info[p].opened_by is None
    &&& m.info[p].facts.role !is Start
    &&& m.panel_region(p) is Centre
}

/// LT-63: the arrangement with `p` marked as `nav`'s preview, and nothing else
/// changed.
pub open spec fn held(m: LayoutModel, nav: PanelId, p: PanelId) -> LayoutModel {
    LayoutModel {
        info: m.info.insert(
            p,
            PanelInfoModel { opened_by: Some((nav, OpenedAs::Preview)), ..m.info[p] },
        ),
        ..m
    }
}

/// LT-63: why `hold_as_preview(nav, p)` was refused, the reasons asked in this
/// order.
pub open spec fn hold_err(m: LayoutModel, nav: PanelId, p: PanelId, e: EditError) -> bool {
    if !m.info.contains_key(nav) || !m.info.contains_key(p) {
        e is Stale
    } else if m.info[nav].facts.role !is Navigation {
        e is NotNavigation
    } else if m.info[p].facts.role is Start {
        e is StartPanel
    } else {
        e is Incompatible && !can_hold(m, nav, p)
    }
}

impl Layout {
    /// The timeline that a view opened from panel `from` is for (LT-61, D961):
    /// the one `from` is the view of, else `from` itself when it is a timeline,
    /// else the timeline used last in the centre. None when `from` is not a
    /// panel of the workspace (LT-10), and when no centre group of the focus
    /// history has a timeline, or a timeline's view, in front.
    ///
    /// The core does not know the navigator from another navigation panel. The
    /// shell asks nothing here for an open from the navigator, whose views are
    /// its previews (D961).
    pub fn side_opener(&self, from: PanelId) -> (r: Option<PanelId>)
        ensures
            r == side_opener(self@.now, from),
            // In literal terms: a live timeline, or none.
            r matches Some(t) ==> self@.now.info.contains_key(t)
                && self@.now.info[t].facts.role is Timeline,
            !self@.now.info.contains_key(from) ==> r is None,
            // A view is its timeline's, a thread's panel too, though that is a
            // timeline itself.
            self@.now.info.contains_key(from) ==> (self@.now.info[from].opened_by matches Some(
                (t, OpenedAs::Thread),
            ) ==> r == Some(t)),
            // A timeline that is no view, a kept thread too, opens for itself.
            self@.now.info.contains_key(from) && self@.now.info[from].facts.role is Timeline && !(
            self@.now.info[from].opened_by matches Some((_, OpenedAs::Thread))) ==> r == Some(from),
    {
        let _ = (&self.next_panel, from);
        None
    }

    /// The view beside timeline `t`, if it has one that was not kept (LT-63):
    /// the panel that carries the mark of `t`'s thread panel, wherever it
    /// stands. The shell asks it before an edit that may take `t` away, which
    /// ends the mark.
    pub fn side_of(&self, t: PanelId) -> (r: Option<PanelId>)
        ensures
            r == marked_by(self@.now, t, OpenedAs::Thread),
            // In literal terms.
            r matches Some(u) ==> self@.now.info.contains_key(u) && self@.now.info[u].opened_by
                == Some((t, OpenedAs::Thread)),
            r is None ==> forall|u: PanelId| #[trigger]
                self@.now.info.contains_key(u) ==> self@.now.info[u].opened_by != Some(
                    (t, OpenedAs::Thread),
                ),
            !self@.now.info.contains_key(t) ==> r is None,
    {
        let _ = (&self.next_panel, t);
        None
    }

    /// Opens the context of `facts` as the one view beside a room (LT-62,
    /// D961), and returns the panel that was focused or made. The room is the
    /// timeline [`Self::side_opener`] gives for `from`, the panel it is asked
    /// from. The shell asks it when `tabs.keep_previews` is `when-asked`.
    ///
    /// A context that is already open is focused and nothing is made (LT-19);
    /// that pushes nothing onto the undo stack, and a preview it finds stays
    /// one. Otherwise one panel is made, focused and marked as the timeline's
    /// view. It takes the place of the view the timeline has, whichever of
    /// these it was, and else of the first one, of any timeline, in the group
    /// it lands in. Without one there it is a tab of that group, or in a centre
    /// that is not split a new group to the right. The same edit makes that
    /// group the timeline's thread place (LT-30), so one undo takes both back.
    /// `facts` may have any role but a start panel's, and `from` may be the
    /// panel that is replaced.
    ///
    /// # Errors
    ///
    /// `Stale` when `from` is not a panel of the workspace (LT-10),
    /// `StartPanel` when `facts` are a start panel's, `NotNavigation` when
    /// there is no timeline to open for, `Exhausted` when the panel counter is
    /// spent, and `Full` when the arena cannot hold the group that has to be
    /// made. The workspace is unchanged (LT-2).
    pub fn open_side(&mut self, from: PanelId, facts: PanelFacts) -> (r: Result<PanelId, EditError>)
        ensures
            match r {
                Ok(p) => open_side_contract(old(self)@, final(self)@, from, facts, p),
                Err(e) => final(self)@ == old(self)@ && open_side_err(
                    old(self)@.now,
                    from,
                    facts,
                    old(self)@.next_panel,
                    e,
                ),
            },
            // In literal terms: the panel shows the context and has the focus.
            r matches Ok(p) ==> final(self)@.now.info.contains_key(p)
                && final(self)@.now.info[p].facts.context == facts.context
                && final(self)@.now.focused_panel() == p,
            // Each refusal, exactly when.
            r == Err::<PanelId, EditError>(EditError::Stale) <==> !old(self)@.now.info.contains_key(
                from,
            ),
            r == Err::<PanelId, EditError>(EditError::StartPanel) <==> old(
                self,
            )@.now.info.contains_key(from) && facts.role is Start,
            r == Err::<PanelId, EditError>(EditError::NotNavigation) <==> old(
                self,
            )@.now.info.contains_key(from) && facts.role !is Start && side_opener(
                old(self)@.now,
                from,
            ) is None,
            r == Err::<PanelId, EditError>(EditError::Exhausted) <==> facts.role !is Start
                && side_opener(old(self)@.now, from) is Some && (forall|q: PanelId| #[trigger]
                old(self)@.now.info.contains_key(q) ==> old(self)@.now.info[q].facts.context
                    != facts.context) && old(self)@.next_panel == u64::MAX,
            // No other but `Full`, and that only for a timeline that is in the
            // centre's only group, without a target link and without a view
            // there.
            r matches Err(e) ==> e is Stale || e is StartPanel || e is NotNavigation
                || e is Exhausted || e is Full,
            r == Err::<PanelId, EditError>(EditError::Full) ==> ({
                let m = old(self)@.now;
                let t = side_opener(m, from).unwrap();
                &&& m.panel_region(t) is Centre
                &&& alone_in_region(m, m.info[t].group)
                &&& no_place(m, t)
                &&& forall|u: PanelId|
                    is_marked(m, u, t, OpenedAs::Thread) && u != t ==> m.panel_region(u) !is Centre
            }),
    {
        let _ = (&self.next_panel, from, facts);
        Err(EditError::Stale)
    }

    /// Makes panel `p` the preview of navigation panel `nav` where it stands,
    /// and changes nothing else (LT-63, D961): no panel moves, the focus stays
    /// where it is, and nothing is pushed onto the undo stack. The next preview
    /// from `nav` then takes `p`'s place.
    ///
    /// The shell asks it for the view beside a room when the room has gone, and
    /// closes the view when it is refused.
    ///
    /// # Errors
    ///
    /// `Stale` when either is not a panel of the workspace (LT-10),
    /// `NotNavigation` when `nav` is no navigation panel, `StartPanel` when `p`
    /// is the start panel, and `Incompatible` when the two are one panel, when
    /// `nav` has a preview already, when `p` still carries a mark, and when `p`
    /// is in a dock. The workspace is unchanged (LT-2).
    pub fn hold_as_preview(&mut self, nav: PanelId, p: PanelId) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    &&& can_hold(old(self)@.now, nav, p)
                    &&& final(self)@.now == held(old(self)@.now, nav, p)
                    &&& final(self)@ == replaced(old(self)@, final(self)@.now)
                },
                Err(e) => final(self)@ == old(self)@ && hold_err(old(self)@.now, nav, p, e),
            },
            // In literal terms: when it succeeds.
            r is Ok <==> ({
                let m = old(self)@.now;
                &&& m.info.contains_key(nav) && m.info.contains_key(p)
                &&& nav != p
                &&& m.info[nav].facts.role is Navigation
                &&& m.info[p].facts.role !is Start
                &&& m.info[p].opened_by is None
                &&& m.nodes[m.info[p].group].region is Centre
                &&& forall|q: PanelId| #[trigger]
                    m.info.contains_key(q) ==> m.info[q].opened_by != Some((nav, OpenedAs::Preview))
            }),
            // And what it leaves alone.
            final(self)@.now.nodes == old(self)@.now.nodes,
            final(self)@.now.links == old(self)@.now.links,
            final(self)@.now.focus == old(self)@.now.focus,
            final(self)@.now.mru == old(self)@.now.mru,
            final(self)@.undo == old(self)@.undo,
            final(self)@.redo == old(self)@.redo,
            final(self)@.closed == old(self)@.closed,
            final(self)@.next_panel == old(self)@.next_panel,
    {
        let _ = (&self.next_panel, nav, p);
        Err(EditError::Stale)
    }
}

/// LT-61, by position in the focus history. `from` is neither a timeline nor a
/// timeline's view. `m.mru[k]` is the first of the centre's groups there whose
/// active tab is one or the other: the open is for that timeline, or for the
/// timeline whose view that is. A group whose timeline is behind another tab
/// does not count.
pub proof fn lemma_lt61_the_timeline_used_last(m: LayoutModel, from: PanelId, k: int)
    requires
        m.wf(),
        m.info.contains_key(from),
        m.info[from].facts.role !is Timeline,
        !(m.info[from].opened_by matches Some((_, OpenedAs::Thread))),
        0 <= k < m.mru.len(),
        m.nodes[m.mru[k]].region is Centre,
        ({
            let a = m.tabs(m.mru[k])[m.nodes[m.mru[k]].kind->active as int];
            m.info[a].facts.role is Timeline || (m.info[a].opened_by matches Some(
                (_, OpenedAs::Thread),
            ))
        }),
        forall|j: int|
            0 <= j < k && m.nodes[#[trigger] m.mru[j]].region is Centre ==> {
                let b = m.tabs(m.mru[j])[m.nodes[m.mru[j]].kind->active as int];
                m.info[b].facts.role !is Timeline && !(m.info[b].opened_by matches Some(
                    (_, OpenedAs::Thread),
                ))
            },
    ensures
        ({
            let a = m.tabs(m.mru[k])[m.nodes[m.mru[k]].kind->active as int];
            match m.info[a].opened_by {
                Some((t, OpenedAs::Thread)) => side_opener(m, from) == Some(t),
                _ => side_opener(m, from) == Some(a),
            }
        }),
{
}

/// LT-61: none, exactly when `from` is neither a timeline nor a timeline's view
/// and no centre group of the focus history has either in front. A room in a
/// dock, or behind another tab, is then not on screen in the centre, and the
/// shell opens in the navigator's preview place (D961).
pub proof fn lemma_lt61_none_without_a_room_in_front(m: LayoutModel, from: PanelId)
    requires
        m.wf(),
        m.info.contains_key(from),
    ensures
        side_opener(m, from) is None <==> {
            &&& m.info[from].facts.role !is Timeline
            &&& !(m.info[from].opened_by matches Some((_, OpenedAs::Thread)))
            &&& forall|j: int|
                0 <= j < m.mru.len() && m.nodes[#[trigger] m.mru[j]].region is Centre ==> {
                    let b = m.tabs(m.mru[j])[m.nodes[m.mru[j]].kind->active as int];
                    m.info[b].facts.role !is Timeline && !(m.info[b].opened_by matches Some(
                        (_, OpenedAs::Thread),
                    ))
                }
        },
{
}

/// New panel `p` has taken the place of `v`, a timeline's view that was not
/// kept, in tab group `g`: `v` was the first such tab there, `p` has its tab
/// index, `v` is the only panel that left, and no group came or went.
pub open spec fn view_replaced(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    v: PanelId,
    p: PanelId,
) -> bool {
    let i = m.tabs(g).index_of(v);
    &&& m.info.contains_key(v)
    &&& m.info[v].group == g
    &&& m.info[v].opened_by matches Some((_, OpenedAs::Thread))
    &&& forall|k: int|
        0 <= k < i ==> !(m.info[#[trigger] m.tabs(g)[k]].opened_by matches Some(
            (_, OpenedAs::Thread),
        ))
    &&& m2.info.dom() == m.info.dom().remove(v).insert(p)
    &&& m2.info[p].group == g
    &&& m2.tabs(g) == m.tabs(g).update(i, p)
    &&& m2.nodes.dom() == m.nodes.dom()
}

/// LT-62, D961: "each that is opened takes the place of the one before it,
/// whichever of these it was". `u` is `t`'s view, anywhere in the centre, `t`'s
/// own group included. The new panel stands at `u`'s tab index, `u` is the only
/// panel that leaves, no group comes or goes, and the new panel is focused and
/// `t`'s one view.
pub proof fn lemma_lt62_a_view_takes_the_place_of_the_one_before(
    m: LayoutModel,
    m2: LayoutModel,
    t: PanelId,
    facts: PanelFacts,
    u: PanelId,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        is_marked(m, u, t, OpenedAs::Thread),
        u != t,
        m.panel_region(u) is Centre,
        found(m, facts.context) is None,
        open_side_post(m, m2, t, facts, p, next),
    ensures
        ({
            let g = m.info[u].group;
            &&& m2.info.dom() == m.info.dom().remove(u).insert(p)
            &&& m2.info[p].group == g
            &&& m2.tabs(g) == m.tabs(g).update(m.tabs(g).index_of(u), p)
            &&& m2.nodes.dom() == m.nodes.dom()
            &&& m2.focused_panel() == p
            &&& forall|q: PanelId| #[trigger]
                m2.info.contains_key(q) ==> (m2.info[q].opened_by == Some((t, OpenedAs::Thread))
                    <==> q == p)
        }),
{
}

/// LT-62, D961: rooms side by side share a place. Timeline `t` of the centre
/// has no view and no target link. `x` is another timeline's view in another
/// centre group, the most recent in the focus history that holds one. The new
/// panel takes the place of the first such tab there, so no tab is added, and
/// that group is `t`'s thread place from then on.
pub proof fn lemma_lt62_rooms_side_by_side_share_a_place(
    m: LayoutModel,
    m2: LayoutModel,
    t: PanelId,
    facts: PanelFacts,
    x: PanelId,
    i: int,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        is_timeline(m, t),
        m.panel_region(t) is Centre,
        no_place(m, t),
        forall|u: PanelId| !is_marked(m, u, t, OpenedAs::Thread),
        found(m, facts.context) is None,
        open_side_post(m, m2, t, facts, p, next),
        0 <= i < m.mru.len(),
        m.info.contains_key(x),
        m.info[x].group == m.mru[i],
        m.info[x].opened_by matches Some((_, OpenedAs::Thread)),
        m.panel_region(x) is Centre,
        m.mru[i] != m.info[t].group,
        forall|j: int, y: PanelId|
            0 <= j < i && #[trigger] m.info.contains_key(y) && m.info[y].group
                == #[trigger] m.mru[j] && m.panel_region(y) is Centre && m.mru[j] != m.info[t].group
                ==> !(m.info[y].opened_by matches Some((_, OpenedAs::Thread))),
    ensures
        exists|v: PanelId| #[trigger] view_replaced(m, m2, m.mru[i], v, p),
        m2.links.contains(Link::Target { from: t, to: m.mru[i] }),
{
}

/// LT-62: the same where `t` has a thread place, `g`, in whatever region: a
/// view of another timeline that stands there gives way.
pub proof fn lemma_lt62_a_thread_place_holds_one_view(
    m: LayoutModel,
    m2: LayoutModel,
    t: PanelId,
    facts: PanelFacts,
    g: NodeId,
    x: PanelId,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        is_timeline(m, t),
        m.links.contains(Link::Target { from: t, to: g }),
        forall|u: PanelId| !is_marked(m, u, t, OpenedAs::Thread),
        found(m, facts.context) is None,
        open_side_post(m, m2, t, facts, p, next),
        m.info.contains_key(x),
        m.info[x].group == g,
        m.info[x].opened_by matches Some((_, OpenedAs::Thread)),
    ensures
        exists|v: PanelId| #[trigger] view_replaced(m, m2, g, v, p),
{
}

/// LT-62 against LT-30: where no panel is a timeline's view, the first view
/// lands exactly as a first thread does (D615), so all that LT-30 says of one
/// holds of it: a tab in front of what stands beside the room, or a new group
/// to the right.
pub proof fn lemma_lt62_the_first_view_opens_as_a_thread_does(
    m: LayoutModel,
    m2: LayoutModel,
    t: PanelId,
    facts: PanelFacts,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        is_timeline(m, t),
        forall|q: PanelId| #[trigger]
            m.info.contains_key(q) ==> !(m.info[q].opened_by matches Some((_, OpenedAs::Thread))),
        found(m, facts.context) is None,
    ensures
        open_side_post(m, m2, t, facts, p, next) <==> open_post(
            m,
            m2,
            t,
            facts,
            OpenKind::Thread,
            p,
            next,
        ),
{
}

/// LT-62: in a centre that is not split, the first view is alone in a new
/// group, the next to the right of the timeline's, which stays as it was, and
/// that group is the timeline's thread place.
pub proof fn lemma_lt62_the_first_view_opens_to_the_right(
    m: LayoutModel,
    m2: LayoutModel,
    t: PanelId,
    facts: PanelFacts,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        is_timeline(m, t),
        m.panel_region(t) is Centre,
        no_place(m, t),
        forall|u: PanelId| !is_marked(m, u, t, OpenedAs::Thread),
        forall|x: NodeId| #[trigger]
            m.is_group(x) && m.nodes[x].region is Centre ==> x == m.info[t].group,
        found(m, facts.context) is None,
        open_side_post(m, m2, t, facts, p, next),
    ensures
        ({
            let g = m.info[t].group;
            let h = m2.info[p].group;
            let s = m2.nodes[g].parent.unwrap();
            let i = m2.children(s).index_of(g);
            &&& !m.nodes.contains_key(h)
            &&& m2.tabs(h) == seq![p]
            &&& m2.tabs(g) == m.tabs(g)
            &&& m2.nodes[g].parent is Some
            &&& m2.nodes[s].kind->axis is Horizontal
            &&& m2.children(s)[i] == g
            &&& i + 1 < m2.children(s).len()
            &&& m2.children(s)[i + 1] == h
            &&& m2.info.dom() == m.info.dom().insert(p)
            &&& m2.links.contains(Link::Target { from: t, to: h })
        }),
{
}

/// LT-62, D961: one place beside a room. Two views are opened one after the
/// other, the second from the room or from the first view. The second stands
/// where the first stood and is the only one left of the two, so the two leave
/// at most one panel more than there were; no group is made for the second, and
/// the room's thread place stays.
pub proof fn lemma_lt62_two_views_leave_one(
    m: LayoutModel,
    m2: LayoutModel,
    m3: LayoutModel,
    t: PanelId,
    from: PanelId,
    facts: PanelFacts,
    facts2: PanelFacts,
    p: PanelId,
    p2: PanelId,
    next: nat,
    next2: nat,
)
    requires
        m.wf(),
        m2.wf(),
        m3.wf(),
        is_timeline(m, t),
        !(m.info[t].opened_by matches Some((_, OpenedAs::Thread))),
        found(m, facts.context) is None,
        open_side_post(m, m2, t, facts, p, next),
        from == t || from == p,
        found(m2, facts2.context) is None,
        side_opener(m2, from) is Some,
        open_side_post(m2, m3, side_opener(m2, from).unwrap(), facts2, p2, next2),
    ensures
        ({
            let h = m2.info[p].group;
            &&& side_opener(m2, from) == Some(t)
            &&& m3.info.dom() == m2.info.dom().remove(p).insert(p2)
            &&& m3.info[p2].group == h
            &&& m3.tabs(h) == m2.tabs(h).update(m2.tabs(h).index_of(p), p2)
            &&& m3.nodes.dom() == m2.nodes.dom()
            &&& forall|g: NodeId| #[trigger]
                m3.links.contains(Link::Target { from: t, to: g }) <==> m2.links.contains(
                    Link::Target { from: t, to: g },
                )
        }),
{
}

/// LT-61, LT-62, D961: "an open from such a view is the room's". `v` is the
/// view beside room `t`, which is no view itself. What is asked from `v` does
/// what the same asked from `t` does, `v` being replaced by it as `t`'s view.
pub proof fn lemma_lt62_from_the_view_as_from_its_room(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    t: PanelId,
    v: PanelId,
    facts: PanelFacts,
    p: PanelId,
)
    requires
        w.now.wf(),
        is_marked(w.now, v, t, OpenedAs::Thread),
        !(w.now.info[t].opened_by matches Some((_, OpenedAs::Thread))),
    ensures
        side_opener(w.now, v) == Some(t),
        side_opener(w.now, t) == Some(t),
        open_side_contract(w, w2, v, facts, p) <==> open_side_contract(w, w2, t, facts, p),
{
}

/// LT-62, D961: "until the user keeps that one". `v` is `t`'s view in `t`'s
/// thread place `g`, its active tab, and the only view there. `m1` is `m` after
/// [`Layout::pin_preview`] of `v`. The next view for `t` is the tab after `v`;
/// `v` stays, without a mark, and no panel leaves.
pub proof fn lemma_lt62_a_kept_view_gets_a_tab_next_to_it(
    m: LayoutModel,
    m1: LayoutModel,
    m2: LayoutModel,
    t: PanelId,
    v: PanelId,
    g: NodeId,
    facts: PanelFacts,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        m1.wf(),
        is_marked(m, v, t, OpenedAs::Thread),
        v != t,
        m.info[v].facts.role !is Start,
        m.info[v].group == g,
        m.links.contains(Link::Target { from: t, to: g }),
        m.tabs(g)[m.nodes[g].kind->active as int] == v,
        forall|q: PanelId| #[trigger]
            m.info.contains_key(q) && m.info[q].group == g && q != v ==> !(
            m.info[q].opened_by matches Some((_, OpenedAs::Thread))),
        m1 == (LayoutModel {
            info: m.info.insert(v, PanelInfoModel { opened_by: None, ..m.info[v] }),
            ..m
        }),
        found(m1, facts.context) is None,
        open_side_post(m1, m2, t, facts, p, next),
    ensures
        m2.info.dom() == m.info.dom().insert(p),
        m2.tabs(g) == m.tabs(g).insert(m.tabs(g).index_of(v) + 1, p),
        m2.info[v].opened_by is None,
        m2.info[p].opened_by == Some((t, OpenedAs::Thread)),
        m2.focused_panel() == p,
{
}

/// LT-20, LT-62, D961: reading one room after another with a view beside it.
/// Room `u` is `nav`'s preview and `v` is its view, both in the centre. After a
/// preview of another room, `p`, in `u`'s place, the first view opened from `p`
/// takes `v`'s place: two panels were replaced and none was added.
pub proof fn lemma_lt62_the_next_rooms_view_takes_the_earlier_ones_place(
    m: LayoutModel,
    m1: LayoutModel,
    m2: LayoutModel,
    nav: PanelId,
    u: PanelId,
    v: PanelId,
    room: PanelFacts,
    p: PanelId,
    view: PanelFacts,
    q: PanelId,
    next: nat,
    next1: nat,
)
    requires
        m.wf(),
        m1.wf(),
        is_marked(m, u, nav, OpenedAs::Preview),
        u != nav,
        m.panel_region(u) is Centre,
        m.info[u].facts.role is Timeline,
        is_marked(m, v, u, OpenedAs::Thread),
        v != u,
        m.panel_region(v) is Centre,
        room.role is Timeline,
        found(m, room.context) is None,
        open_post(m, m1, nav, room, OpenKind::Preview, p, next),
        found(m1, view.context) is None,
        open_side_post(m1, m2, p, view, q, next1),
    ensures
        side_opener(m1, p) == Some(p),
        m1.info.dom() == m.info.dom().remove(u).insert(p),
        m2.info.dom() == m1.info.dom().remove(v).insert(q),
        m2.info[q].group == m.info[v].group,
        m2.tabs(m.info[v].group) == m1.tabs(m.info[v].group).update(
            m.tabs(m.info[v].group).index_of(v),
            q,
        ),
        m2.nodes.dom() == m.nodes.dom(),
        is_marked(m2, q, p, OpenedAs::Thread),
{
}

/// LT-62: nothing the user kept goes. A panel that leaves was some timeline's
/// view that was not kept, or a start panel, and there is one at most; every
/// other stays in its group, the room itself always, also when it is another
/// timeline's view.
pub proof fn lemma_lt62_only_a_view_that_was_not_kept_leaves(
    m: LayoutModel,
    m2: LayoutModel,
    t: PanelId,
    facts: PanelFacts,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        is_timeline(m, t),
        found(m, facts.context) is None,
        open_side_post(m, m2, t, facts, p, next),
    ensures
        m2.info.contains_key(t),
        m2.info[t].group == m.info[t].group,
        forall|q: PanelId| #[trigger]
            m.info.contains_key(q) && !m2.info.contains_key(q) ==> m.info[q].facts.role is Start
                || (m.info[q].opened_by matches Some((_, OpenedAs::Thread))),
        forall|q: PanelId, r: PanelId|
            #![trigger m.info[q], m.info[r]]
            m.info.contains_key(q) && !m2.info.contains_key(q) && m.info.contains_key(r)
                && !m2.info.contains_key(r) ==> q == r,
        forall|q: PanelId| #[trigger]
            m.info.contains_key(q) && m2.info.contains_key(q) ==> m2.info[q].group
                == m.info[q].group && m2.info[q].facts == m.info[q].facts,
{
}

/// No tab group holds two views that were not kept.
pub open spec fn one_view_a_group(m: LayoutModel) -> bool {
    forall|a: PanelId, b: PanelId|
        #![trigger m.info[a], m.info[b]]
        m.info.contains_key(a) && m.info.contains_key(b) && m.info[a].group == m.info[b].group && (
        m.info[a].opened_by matches Some((_, OpenedAs::Thread))) && (
        m.info[b].opened_by matches Some((_, OpenedAs::Thread))) ==> a == b
}

/// LT-62, D961: "a tab appears only when it is asked for". Where every group
/// holds at most one view that was not kept, of whichever room, it does after
/// the next view too.
pub proof fn lemma_lt62_a_group_never_gathers_views(
    m: LayoutModel,
    m2: LayoutModel,
    t: PanelId,
    facts: PanelFacts,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        is_timeline(m, t),
        one_view_a_group(m),
        open_side_post(m, m2, t, facts, p, next),
    ensures
        one_view_a_group(m2),
{
}

/// LT-30, LT-62: which link the open makes. A timeline of the centre without a
/// target link has one afterwards exactly when its view stands in another group
/// than its own, to that group. A timeline in a dock gets none.
pub proof fn lemma_lt62_the_place_is_linked(
    m: LayoutModel,
    m2: LayoutModel,
    t: PanelId,
    facts: PanelFacts,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        is_timeline(m, t),
        no_place(m, t),
        found(m, facts.context) is None,
        open_side_post(m, m2, t, facts, p, next),
    ensures
        forall|g: NodeId| #[trigger]
            m2.links.contains(Link::Target { from: t, to: g }) <==> m.panel_region(t) is Centre && g
                == m2.info[p].group && g != m.info[t].group,
        m2.panel_region(p) is Centre,
{
}

/// LT-19, LT-62, D960: a context that is open is brought forward and nothing
/// else. No panel comes or goes and no mark changes, so a preview it finds is
/// still the navigator's, and another room's view still that room's; no link
/// changes.
pub proof fn lemma_lt62_an_open_view_is_only_focused(
    m: LayoutModel,
    m2: LayoutModel,
    t: PanelId,
    facts: PanelFacts,
    q: PanelId,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        found(m, facts.context) == Some(q),
        open_side_post(m, m2, t, facts, p, next),
    ensures
        p == q,
        m2.focused_panel() == q,
        m2.info == m.info,
        m2.links == m.links,
        m2.nodes.dom() == m.nodes.dom(),
{
}

/// LT-36, LT-62: one undo takes back a view and what it did. The arrangement on
/// top of the undo stack is the one before, with the panel that gave way and
/// with its links; and that panel is the front of the closed list.
pub proof fn lemma_lt62_one_undo_takes_back_the_view(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    from: PanelId,
    facts: PanelFacts,
    p: PanelId,
)
    requires
        w.now.wf(),
        open_side_contract(w, w2, from, facts, p),
        found(w.now, facts.context) is None,
    ensures
        w2.undo.last() == w.now,
        !w2.undo.last().info.contains_key(p),
        w2.now.info.contains_key(p),
        forall|v: PanelId| #[trigger]
            w.now.info.contains_key(v) && !w2.now.info.contains_key(v)
                && w.now.info[v].facts.role !is Start ==> w2.closed.len() > 0 && w2.closed[0].facts
                == w.now.info[v].facts,
{
}

/// LT-20, LT-63: the next room takes the place of a view that was held. `m1`
/// is `m` with `p` held as `nav`'s preview, and `m2` is `m1` after `nav`
/// previewed a context that is not open: the new panel stands where `p` stood
/// and `p` is the only panel that left.
pub proof fn lemma_lt63_the_next_room_takes_its_place(
    m: LayoutModel,
    m1: LayoutModel,
    m2: LayoutModel,
    nav: PanelId,
    p: PanelId,
    facts: PanelFacts,
    q: PanelId,
    next: nat,
)
    requires
        m.wf(),
        can_hold(m, nav, p),
        m1 == held(m, nav, p),
        found(m, facts.context) is None,
        open_post(m1, m2, nav, facts, OpenKind::Preview, q, next),
    ensures
        ({
            let g = m.info[p].group;
            &&& m2.info.dom() == m.info.dom().remove(p).insert(q)
            &&& m2.info[q].group == g
            &&& m2.tabs(g) == m.tabs(g).update(m.tabs(g).index_of(p), q)
            &&& m2.nodes.dom() == m.nodes.dom()
            &&& is_marked(m2, q, nav, OpenedAs::Preview)
            &&& m2.focus == m.focus
        }),
{
}

/// LT-63, WF-12: a navigation panel holds one. With `p` held, no other panel
/// can be, and neither can `p` again.
pub proof fn lemma_lt63_one_is_held_at_a_time(m: LayoutModel, nav: PanelId, p: PanelId, q: PanelId)
    requires
        m.wf(),
        can_hold(m, nav, p),
    ensures
        held(m, nav, p).wf(),
        !can_hold(held(m, nav, p), nav, q),
{
}

/// LT-63, D961: "a view whose room goes becomes the navigator's preview when
/// the room was that preview itself and closed". Room `t` is `nav`'s preview
/// and `v` its view, in the centre. Once `t` is closed, `v` can be held.
pub proof fn lemma_lt63_a_view_whose_room_closed_can_be_held(
    m: LayoutModel,
    m2: LayoutModel,
    nav: PanelId,
    t: PanelId,
    v: PanelId,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
)
    requires
        m.wf(),
        m2.wf(),
        is_marked(m, t, nav, OpenedAs::Preview),
        nav != t,
        is_marked(m, v, t, OpenedAs::Thread),
        v != t,
        v != nav,
        m.info[v].facts.role !is Start,
        m.panel_region(v) is Centre,
        close_post(m, m2, t, next, start_key, start),
        close_frame(m, m2, t),
    ensures
        can_hold(m2, nav, v),
{
}

/// LT-63, D961: "when something that is no timeline took the room's place, such
/// as the settings, the view closes with its room". Room `t` was `nav`'s
/// preview and `v` its view. After a preview of a context that is no timeline
/// took `t`'s place, `v` is still there, is nobody's view, and cannot be held,
/// so the shell closes it.
pub proof fn lemma_lt63_a_view_cannot_be_held_beside_another_preview(
    m: LayoutModel,
    m2: LayoutModel,
    nav: PanelId,
    t: PanelId,
    v: PanelId,
    facts: PanelFacts,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        is_marked(m, t, nav, OpenedAs::Preview),
        nav != t,
        m.panel_region(t) is Centre,
        is_marked(m, v, t, OpenedAs::Thread),
        v != t,
        facts.role !is Timeline,
        found(m, facts.context) is None,
        open_post(m, m2, nav, facts, OpenKind::Preview, p, next),
    ensures
        !m2.info.contains_key(t),
        m2.info.contains_key(v),
        m2.info[v].opened_by is None,
        !can_hold(m2, nav, v),
{
}

} // verus!
