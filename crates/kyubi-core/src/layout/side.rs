// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! One view beside a room (LT-61 to LT-64, D961): what the shell opens from a
//! room, or from a view of one, when `interface.tabs.keep_previews` is `when-asked`.
//!
//! Room info, a search, the members, a person, the thread list, a message's
//! source and a thread then share the room's one place. The panel there
//! carries the mark a thread panel has, `(room, Thread)`, so WF-12 allows one
//! for each timeline, `pin_preview` and a move end it (LT-30), and a room
//! looked at in place of another takes it over (LT-20, D615).
//!
//! [`side_opener`] says whose view an open is and [`side_plan`] where it
//! lands. What carrying the plan out does is `open_create_post`'s, with the
//! timeline as the opener and the kind `Thread`, whatever role the view has.
//! [`Layout::open_side`] and [`Layout::jump_beside`] share both
//! ([`open_side_post`]). [`Layout::settle_side`] says what becomes of a view
//! whose room has gone.
#[cfg(verus_only)]
use super::background::{lemma_edge_leaf_is_a_group, lemma_found_none};
#[cfg(verus_only)]
use super::edit::*;
#[cfg(verus_only)]
use super::history::*;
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
use super::pick::pick_pred;
#[cfg(verus_only)]
use super::props::{lemma_lt20_next_preview_replaces_preview, no_place};
#[cfg(verus_only)]
use super::rename::{rename, renames};
#[cfg(verus_only)]
use super::repair::*;
#[cfg(verus_only)]
use super::tree::beside_err;
#[cfg(verus_only)]
use super::util::*;
#[cfg(verus_only)]
use super::*;
use super::{
    Axis, ClosedPanel, EditError, Layout, NodeId, OpenKind, OpenPlan, OpenTarget, OpenedAs,
    PanelFacts, PanelId, PanelRole, Region, Side, arena::Arena, moves::is_start, open::OpenOut,
    util::get,
};
use vstd::prelude::*;

verus! {

/// Where the first view beside a room goes (LT-62, D961). A room that has a
/// view already has the next one in its place, whichever of these is asked.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SidePlace {
    /// Beside the room, in its thread place (LT-30).
    Beside,
    /// In the room's own tab group, as `messages.threads.open_in = "tab"` has a thread
    /// (LT-43).
    OwnGroup,
}

/// What became of the view beside a room when the room had gone (LT-63).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Settled {
    /// Nothing changed.
    Left,
    /// It is the navigator's preview.
    Held,
    /// It closed too.
    Closed,
}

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

/// LT-61: the timeline an open from panel `from` is made for, where `nav` is
/// the navigator's panel, if the workspace has one. What is opened from the
/// navigator is its preview, so there is none (D961). A view beside a timeline
/// opens for that timeline, and a timeline for itself. Any other panel, such as
/// a search that was kept, opens for the timeline used last in the centre: the
/// one in front, or whose view is in front, in the most recent centre group of
/// the focus history that has one in front.
pub open spec fn side_opener(m: LayoutModel, from: PanelId, nav: Option<PanelId>) -> Option<
    PanelId,
> {
    if !m.info.contains_key(from) || nav == Some(from) {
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

/// LT-62: the place of the first view for timeline `t`.
///
/// With `OwnGroup` it is `t`'s own group, when `t` is in the centre. Otherwise
/// it is where a thread would open (LT-30): the group `t`'s target link names;
/// for a timeline of the centre without one, the most recent other centre group
/// that holds a timeline's view; and else its default target.
pub open spec fn side_target(m: LayoutModel, t: PanelId, place: SidePlace) -> OpenTarget {
    if place is OwnGroup && m.panel_region(t) is Centre {
        OpenTarget::Group(m.info[t].group)
    } else {
        match link_target(m, t) {
            Some(g) => OpenTarget::Group(g),
            None => match first_such(m.mru, holds_thread(m, m.info[t].group)) {
                Some(g) if m.panel_region(t) is Centre => OpenTarget::Group(g),
                _ => default_target(m, t),
            },
        }
    }
}

/// LT-62: the panels that are some timeline's view and were not kept, but for
/// `t` itself, which may be another timeline's.
pub open spec fn view_but(m: LayoutModel, t: PanelId) -> spec_fn(PanelId) -> bool {
    |p: PanelId| thread_marked(m)(p) && p != t
}

/// LT-62: where the view of a context that is not open lands, opened for
/// timeline `t`.
///
/// It replaces `t`'s view, wherever that stands in a region an open for `t` may
/// land in (LT-16), `t`'s own group included, and whatever `place` says. Where
/// `t` has none, it goes to [`side_target`], and there replaces the first tab
/// that is some timeline's view and not `t`. Without one there it lands as a
/// thread does: in place of the start panel, as the tab after the active one,
/// or in a new group to the right.
pub open spec fn side_plan(m: LayoutModel, t: PanelId, place: SidePlace) -> OpenPlan {
    let old = marked_by(m, t, OpenedAs::Thread);
    if old is Some && old.unwrap() != t && allowed_region(m, t, m.panel_region(old.unwrap())) {
        OpenPlan::Replace(old.unwrap())
    } else {
        match side_target(m, t, place) {
            OpenTarget::Group(g) => match first_such(m.tabs(g), view_but(m, t)) {
                Some(v) => OpenPlan::Replace(v),
                None => land_in(m, g, OpenKind::Thread),
            },
            OpenTarget::RightOf(g) => land_at(m, OpenTarget::RightOf(g), OpenKind::Thread),
        }
    }
}

/// LT-62, LT-64: what bringing the context of `facts` beside timeline `t` does
/// and returns.
///
/// A context that is open is focused and nothing else changes, its mark
/// included (LT-19): this asks for no tab, so a preview it finds stays one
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
    place: SidePlace,
    p: PanelId,
    next: nat,
) -> bool {
    match found(m, facts.context) {
        Some(q) => p == q && m.info.contains_key(q) && m.info[q].facts.context == facts.context
            && jump_focus_post(m, m2, q),
        None => {
            let plan = side_plan(m, t, place);
            &&& forall|q: PanelId| #[trigger]
                m.info.contains_key(q) ==> m.info[q].facts.context != facts.context
            &&& plan_lands(m, t, plan)
            &&& room_for(m, plan)
            &&& open_create_post(m, m2, t, facts, OpenKind::Thread, plan, p, next)
            &&& allowed_region(m, t, m2.nodes[m2.info[p].group].region)
        },
    }
}

/// LT-62, LT-64: the closed-list entries of [`open_side_post`]: the panel it
/// replaces, if it makes one.
pub open spec fn side_closes(
    m: LayoutModel,
    t: PanelId,
    facts: PanelFacts,
    place: SidePlace,
) -> Seq<ClosedPanel> {
    if found(m, facts.context) is None {
        entry_seq(open_closes(m, side_plan(m, t, place)))
    } else {
        Seq::empty()
    }
}

/// LT-62: what `open_side(from, nav, facts, place)` leaves when it succeeds and
/// returns `p`. An open that makes a panel is one undo step and records the
/// panel it replaced as closed; one that focuses pushes nothing.
pub open spec fn open_side_contract(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    from: PanelId,
    nav: Option<PanelId>,
    facts: PanelFacts,
    place: SidePlace,
    p: PanelId,
) -> bool {
    let m = w.now;
    &&& m.info.contains_key(from)
    &&& facts.role !is Start
    &&& match side_opener(m, from, nav) {
        Some(t) => {
            &&& is_timeline(m, t)
            &&& open_side_post(m, w2.now, t, facts, place, p, w.next_panel)
            &&& w2 == (if found(m, facts.context) is None {
                pushed(w, w2.now, 1, side_closes(m, t, facts, place))
            } else {
                replaced(w, w2.now)
            })
        },
        None => false,
    }
}

/// LT-62, LT-64: why a view for timeline `t` that has to be made was refused:
/// the panel counter is spent, or there is no room for the group it needs.
pub open spec fn side_err(
    m: LayoutModel,
    t: PanelId,
    facts: PanelFacts,
    place: SidePlace,
    next: nat,
    e: EditError,
) -> bool {
    &&& found(m, facts.context) is None
    &&& if next == u64::MAX {
        e is Exhausted
    } else {
        match side_plan(m, t, place) {
            OpenPlan::Beside(g, axis, _) => beside_err(m, g, axis, e),
            _ => false,
        }
    }
}

/// LT-62: why `open_side(from, nav, facts, place)` was refused. The reasons are
/// asked in this order. Want of room is one only where a group has to be made.
pub open spec fn open_side_err(
    m: LayoutModel,
    from: PanelId,
    nav: Option<PanelId>,
    facts: PanelFacts,
    place: SidePlace,
    next: nat,
    e: EditError,
) -> bool {
    if !m.info.contains_key(from) {
        e is Stale
    } else if facts.role is Start {
        e is StartPanel
    } else {
        match side_opener(m, from, nav) {
            None => e is NotNavigation,
            Some(t) => side_err(m, t, facts, place, next, e),
        }
    }
}

/// LT-62, LT-64: a view for timeline `t` that lands beside it needs a new
/// group: `t` is in the centre's only group, has no target link, and has no
/// view in the centre.
pub open spec fn needs_a_group(m: LayoutModel, t: PanelId) -> bool {
    &&& m.panel_region(t) is Centre
    &&& alone_in_region(m, m.info[t].group)
    &&& no_place(m, t)
    &&& forall|u: PanelId|
        is_marked(m, u, t, OpenedAs::Thread) && u != t ==> m.panel_region(u) !is Centre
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

/// LT-63: what becomes of `view`, which was the view beside `room`, in the
/// arrangement `m` that an edit left, with the navigator `nav`, if there is one.
///
/// It is left alone while the room is there, when it went with the room, when
/// it carries a mark, as one the next room took over does (D615), and when it is
/// a start panel, which is nobody's view. Otherwise the navigator holds it if it
/// can ([`can_hold`]), and else it closes.
pub open spec fn settles(
    m: LayoutModel,
    room: PanelId,
    view: PanelId,
    nav: Option<PanelId>,
) -> Settled {
    if m.info.contains_key(room) || !m.info.contains_key(view) || m.info[view].opened_by is Some
        || m.info[view].facts.role is Start {
        Settled::Left
    } else {
        match nav {
            Some(n) if can_hold(m, n, view) => Settled::Held,
            _ => Settled::Closed,
        }
    }
}

/// LT-63: the workspace after a view closed with its room and left the
/// arrangement `now`: as after `close` ([`pushed`]), but for the undo and the
/// redo stack, which stay as the edit that took the room away left them. So
/// that edit and this are one step.
pub open spec fn closed_along(
    w: WorkspaceModel,
    now: LayoutModel,
    new_panels: nat,
    closed: Seq<ClosedPanel>,
) -> WorkspaceModel {
    WorkspaceModel { undo: w.undo, redo: w.redo, ..pushed(w, now, new_panels, closed) }
}

/// LT-63: what `settle_side(room, view, nav)` leaves when it answers `s`.
pub open spec fn settle_side_contract(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    room: PanelId,
    view: PanelId,
    nav: Option<PanelId>,
    s: Settled,
) -> bool {
    let m = w.now;
    &&& s == settles(m, room, view, nav)
    &&& match s {
        Settled::Left => w2 == w,
        Settled::Held => w2 == replaced(w, held(m, nav.unwrap(), view)),
        Settled::Closed => {
            // A fresh start panel, where the view was the centre's last panel.
            let start = if last_centre_panel(m, view) {
                start_of(w2.now, m.info[view].group)
            } else {
                None
            };
            &&& close_post(m, w2.now, view, w.next_panel, w.start, start)
            &&& close_frame(m, w2.now, view)
            &&& w2 == closed_along(w, w2.now, one_if(start), entry_seq(close_entry(m, view)))
        },
    }
}

/// LT-64: the jump-list entry that [`Layout::jump`] and [`Layout::jump_beside`]
/// would go to.
pub open spec fn jump_entry(w: WorkspaceModel, back: bool) -> Option<PanelFacts> {
    match jump_to(w, back) {
        Some(at) => Some(w.jumps[at - 1]),
        None => None,
    }
}

/// LT-64: the timeline beside which [`Layout::jump_beside`] brings a view: the
/// one an open from the focused panel is for (LT-61). Back is no open, so with
/// the navigator focused it is the timeline used last too, and the room stays.
pub open spec fn jump_opener(m: LayoutModel) -> Option<PanelId> {
    side_opener(m, m.focused_panel(), None)
}

/// LT-64: what `jump_beside(back, place)` leaves when it returns panel `p`. With
/// no timeline to bring the entry beside it is what `jump` leaves. Otherwise the
/// arrangement is what `open_side` leaves for the entry's facts and `place`, and
/// the histories are as `jump` leaves them: the list is as it was, the position
/// is at the entry, a panel that was made is one undo step, and one it replaced
/// goes to the closed list.
pub open spec fn jump_beside_contract(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    back: bool,
    place: SidePlace,
    p: PanelId,
) -> bool {
    let m = w.now;
    match jump_opener(m) {
        None => jump_contract(w, w2, back, p),
        Some(t) => {
            let at = jump_to(w, back).unwrap();
            let e = w.jumps[at - 1];
            &&& jump_to(w, back) is Some
            &&& is_timeline(m, t)
            &&& open_side_post(m, w2.now, t, e, place, p, w.next_panel)
            &&& w2 == jumped(
                w,
                w2.now,
                at,
                found(m, e.context) is None,
                side_closes(m, t, e, place),
            )
            &&& w2.jumps == w.jumps
            &&& w2.jump_at == at
        },
    }
}

/// LT-64: why `jump_beside(back, place)` was refused: the entry is not open, and
/// the panel counter is spent, as for `jump`, or a view beside a timeline needs
/// a group there is no room for, as for `open_side`.
pub open spec fn jump_beside_err(
    w: WorkspaceModel,
    back: bool,
    place: SidePlace,
    e: EditError,
) -> bool {
    match jump_entry(w, back) {
        None => false,
        Some(facts) => match jump_opener(w.now) {
            None => found(w.now, facts.context) is None && e is Exhausted && w.next_panel
                == u64::MAX,
            Some(t) => side_err(w.now, t, facts, place, w.next_panel, e),
        },
    }
}

impl Arena {
    /// The timeline that panel `p` belongs to by itself (LT-61).
    fn side_timeline_op(&self, p: PanelId) -> (r: Option<PanelId>)
        requires
            self.repr_ok(),
            self@.info.contains_key(p),
        ensures
            r == side_timeline(self@, p),
    {
        match self.panel_mark(p) {
            Some((t, OpenedAs::Thread)) => Some(t),
            _ => if matches!(self.panel_facts(p).role, PanelRole::Timeline) {
                Some(p)
            } else {
                None
            },
        }
    }

    /// The timeline used last in the centre (LT-61): the one in front, or whose
    /// view is in front, in the most recent centre group that has one.
    fn last_timeline_op(&self) -> (r: Option<PanelId>)
        requires
            self.repr_ok(),
            self@.wf(),
        ensures
            r == (match first_such(self@.mru, fronts_a_timeline(self@)) {
                Some(g) => side_timeline(self@, front(self@, g)),
                None => None,
            }),
    {
        let ghost m = self@;
        let ghost pred = fronts_a_timeline(m);
        let mru = self.mru();
        let mut k: usize = 0;
        proof {
            assert(mru@.skip(0) =~= mru@);
        }
        while k < mru.len()
            invariant
                k <= mru@.len(),
                mru@ == m.mru,
                self@ == m,
                self.repr_ok(),
                m.wf(),
                pred == fronts_a_timeline(m),
                first_such(mru@, pred) == first_such(mru@.skip(k as int), pred),
            decreases mru@.len() - k,
        {
            let g = get(&mru, k);
            proof {
                assert(m.is_group(m.mru[k as int]));
                m.lemma_node(g);
                m.lemma_tab(g, m.nodes[g].kind->active as int);
            }
            if matches!(self.region(g), Region::Centre) {
                let t = self.side_timeline_op(get(&self.tabs(g), self.active(g)));
                if t.is_some() {
                    proof {
                        assert(mru@.skip(k as int)[0] == g);
                        assert(pred(g));
                    }
                    return t;
                }
            }
            proof {
                assert(!pred(g));
                lemma_first_such_step(mru@, pred, k as int);
            }
            k += 1;
        }
        proof {
            assert(mru@.skip(mru@.len() as int).len() == 0);
        }
        None
    }

    /// The timeline an open from panel `from` is made for (LT-61).
    fn side_opener_op(&self, from: PanelId, nav: Option<PanelId>) -> (r: Option<PanelId>)
        requires
            self.repr_ok(),
            self@.wf(),
        ensures
            r == side_opener(self@, from, nav),
            r matches Some(t) ==> is_timeline(self@, t),
    {
        proof {
            lemma_opener_lives(self@, from, nav);
        }
        let from_nav = match nav {
            Some(n) => n.same(from),
            None => false,
        };
        if from_nav || !self.has_panel(from) {
            return None;
        }
        match self.side_timeline_op(from) {
            Some(t) => Some(t),
            None => self.last_timeline_op(),
        }
    }

    /// The first tab of group `g` that is some timeline's view and not `t`
    /// (LT-62).
    fn view_in_op(&self, g: NodeId, t: PanelId) -> (r: Option<PanelId>)
        requires
            self.repr_ok(),
            self@.core(),
            self@.is_group(g),
        ensures
            r == first_such(self@.tabs(g), view_but(self@, t)),
    {
        let ghost pred = view_but(self@, t);
        let tabs = self.tabs(g);
        let mut k: usize = 0;
        proof {
            assert(tabs@.skip(0) =~= tabs@);
        }
        while k < tabs.len()
            invariant
                k <= tabs@.len(),
                self.repr_ok(),
                self@.core(),
                self@.is_group(g),
                tabs@ == self@.tabs(g),
                pred == view_but(self@, t),
                first_such(tabs@, pred) == first_such(tabs@.skip(k as int), pred),
            decreases tabs@.len() - k,
        {
            let p = get(&tabs, k);
            proof {
                self@.lemma_tab(g, k as int);
            }
            if !p.same(t) && matches!(self.panel_mark(p), Some((_, OpenedAs::Thread))) {
                proof {
                    assert(tabs@.skip(k as int)[0] == p);
                    assert(pred(p));
                }
                return Some(p);
            }
            proof {
                assert(!pred(p));
                lemma_first_such_step(tabs@, pred, k as int);
            }
            k += 1;
        }
        proof {
            assert(tabs@.skip(tabs@.len() as int).len() == 0);
        }
        None
    }

    /// The place of the first view for timeline `t` (LT-62).
    fn side_target_op(&self, t: PanelId, place: SidePlace) -> (r: OpenTarget)
        requires
            self.repr_ok(),
            self@.wf(),
            is_timeline(self@, t),
        ensures
            r == side_target(self@, t, place),
    {
        let own = self.panel_group(t);
        proof {
            self@.lemma_panel(t);
        }
        let centre = matches!(self.region(own), Region::Centre);
        if centre && matches!(place, SidePlace::OwnGroup) {
            return OpenTarget::Group(own);
        }
        if let Some(g) = self.link_target_op(t) {
            return OpenTarget::Group(g);
        }
        let shared = if centre {
            self.thread_group_op(own)
        } else {
            None
        };
        if let Some(g) = shared {
            return OpenTarget::Group(g);
        }
        self.default_target_op(t)
    }

    /// Where the view of a context that is not open lands, opened for timeline
    /// `t` (LT-62).
    fn side_plan_op(&self, t: PanelId, place: SidePlace) -> (r: OpenPlan)
        requires
            self.repr_ok(),
            self@.wf(),
            is_timeline(self@, t),
        ensures
            r == side_plan(self@, t, place),
            plan_lands(self@, t, r),
    {
        let ghost m = self@;
        proof {
            lemma_side_lands(m, t, place);
            lemma_side_target(m, t, place);
            lemma_links_ok(m);
        }
        if let Some(u) = self.marked_by_op(t, OpenedAs::Thread) {
            proof {
                m.lemma_panel(u);
            }
            if !u.same(t) {
                let r = self.region(self.panel_group(u));
                let allowed = matches!(r, Region::Centre) || match self.link_target_op(t) {
                    Some(g) => self.region(g).same(r),
                    None => false,
                };
                if allowed {
                    return OpenPlan::Replace(u);
                }
            }
        }
        match self.side_target_op(t, place) {
            OpenTarget::Group(g) => match self.view_in_op(g, t) {
                Some(v) => OpenPlan::Replace(v),
                None => self.land_in_op(g, OpenKind::Thread),
            },
            OpenTarget::RightOf(g) => OpenPlan::Beside(g, Axis::Horizontal, Side::After),
        }
    }

    /// Whether panel `p` can become the preview of navigation panel `nav`
    /// (LT-63).
    fn can_hold_op(&self, nav: PanelId, p: PanelId) -> (r: bool)
        requires
            self.repr_ok(),
            self@.wf(),
        ensures
            r == can_hold(self@, nav, p),
    {
        if !self.has_panel(nav) || !self.has_panel(p) {
            return false;
        }
        proof {
            self@.lemma_panel(p);
        }
        !nav.same(p) && matches!(self.panel_facts(nav).role, PanelRole::Navigation)
            && self.marked_by_op(nav, OpenedAs::Preview).is_none() && self.panel_mark(p).is_none()
            && !is_start(self.panel_facts(p).role)
            && matches!(
            self.region(self.panel_group(p)),
            Region::Centre
        )
    }

    /// Brings the context of `facts` beside timeline `t` (LT-62, LT-64): focuses
    /// the panel that shows it, or makes one where [`side_plan`] says.
    fn bring_beside_op(
        &mut self,
        t: PanelId,
        facts: PanelFacts,
        place: SidePlace,
        next_panel: u64,
    ) -> (r: Result<OpenOut, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
            is_timeline(old(self)@, t),
            facts.role !is Start,
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(out) => {
                    let m = old(self)@;
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& open_side_post(
                        m,
                        final(self)@,
                        t,
                        facts,
                        place,
                        out.panel,
                        next_panel as nat,
                    )
                    &&& out.created == (found(m, facts.context) is None)
                    &&& entry_seq(out.entry) == side_closes(m, t, facts, place)
                    &&& (out.created ==> next_panel < u64::MAX)
                    &&& final(self)@.panels_below(
                        next_panel as nat + if out.created {
                            1nat
                        } else {
                            0nat
                        },
                    )
                },
                Err(e) => side_err(old(self)@, t, facts, place, next_panel as nat, e),
            },
    {
        let ghost m = self@;
        if let Some(q) = self.find_op(facts.context) {
            self.jump_existing(q);
            proof {
                lemma_jumped_to_is(m, self@, q);
            }
            return Ok(OpenOut { panel: q, created: false, entry: None });
        }
        if next_panel == u64::MAX {
            return Err(EditError::Exhausted);
        }
        let plan = self.side_plan_op(t, place);
        match self.open_create(t, facts, OpenKind::Thread, plan, next_panel) {
            Ok((p, entry)) => {
                proof {
                    let m2 = self@;
                    assert(allowed_region(m, t, m2.nodes[m2.info[p].group].region)) by {
                        if let OpenPlan::Replace(u) = plan {
                            m.lemma_panel(u);
                        }
                    }
                }
                Ok(OpenOut { panel: p, created: true, entry })
            },
            Err(e) => Err(e),
        }
    }
}

impl Layout {
    /// The position a jump back or forward moves to, if there is one (LT-35).
    fn jump_place(&self, back: bool) -> (r: Option<usize>)
        ensures
            match r {
                Some(at) => jump_to(self@, back) == Some(at as nat) && 1 <= at <= self@.jumps.len(),
                None => jump_to(self@, back) is None,
            },
    {
        proof {
            use_type_invariant(self);
        }
        if !back {
            if self.jump_at < self.jumps.len() {
                Some(self.jump_at + 1)
            } else {
                None
            }
        } else if self.jump_at == 0 {
            None
        } else if !self.arena.in_front_op(get(&self.jumps, self.jump_at - 1).context) {
            Some(self.jump_at)
        } else if self.jump_at >= 2 {
            Some(self.jump_at - 1)
        } else {
            None
        }
    }
}

impl Layout {
    /// The timeline that a view opened from panel `from` is for (LT-61, D961):
    /// the one `from` is the view of, else `from` itself when it is a timeline,
    /// else the timeline used last in the centre. None when `from` is the
    /// navigator's panel `nav`, whose views are its previews, when `from` is not
    /// a panel of the workspace (LT-10), and when no centre group of the focus
    /// history has a timeline, or a timeline's view, in front.
    ///
    /// The core does not know the navigator from another navigation panel, so
    /// the shell names it.
    pub fn side_opener(&self, from: PanelId, nav: Option<PanelId>) -> (r: Option<PanelId>)
        ensures
            r == side_opener(self@.now, from, nav),
            // In literal terms: a live timeline, or none.
            r matches Some(t) ==> self@.now.info.contains_key(t)
                && self@.now.info[t].facts.role is Timeline,
            !self@.now.info.contains_key(from) ==> r is None,
            // None from the navigator.
            nav == Some(from) ==> r is None,
            // A view is its timeline's, a thread's panel too, though that is a
            // timeline itself.
            self@.now.info.contains_key(from) && nav != Some(from) ==> (
            self@.now.info[from].opened_by matches Some((t, OpenedAs::Thread)) ==> r == Some(t)),
            // A timeline that is no view, a kept thread too, opens for itself.
            self@.now.info.contains_key(from) && nav != Some(from)
                && self@.now.info[from].facts.role is Timeline && !(
            self@.now.info[from].opened_by matches Some((_, OpenedAs::Thread))) ==> r == Some(from),
    {
        proof {
            use_type_invariant(self);
        }
        self.arena.side_opener_op(from, nav)
    }

    /// The view beside timeline `t`, if it has one that was not kept (LT-63):
    /// the panel that carries the mark of `t`'s thread panel, wherever it
    /// stands. The shell asks it before an edit that may take `t` away, which
    /// ends the mark, and hands the answer to [`Self::settle_side`].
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
        proof {
            use_type_invariant(self);
            reveal(LayoutModel::marks_wf);
        }
        let r = self.arena.marked_by_op(t, OpenedAs::Thread);
        proof {
            let m = self@.now;
            if let Some(u) = r {
                assert(m.mark_ok(u));
            }
            assert forall|u: PanelId|
                r is None && #[trigger] m.info.contains_key(u) implies m.info[u].opened_by != Some(
                (t, OpenedAs::Thread),
            ) by {
                assert(!is_marked(m, u, t, OpenedAs::Thread));
            }
        }
        r
    }

    /// Opens the context of `facts` as the one view beside a room (LT-62,
    /// D961), and returns the panel that was focused or made. The room is the
    /// timeline [`Self::side_opener`] gives for `from`, the panel it is asked
    /// from, and the navigator's panel `nav`. The shell asks it when
    /// `interface.tabs.keep_previews` is `when-asked`.
    ///
    /// A context that is already open is focused and nothing is made (LT-19);
    /// that pushes nothing onto the undo stack, and a preview it finds stays
    /// one. Otherwise one panel is made, focused and marked as the timeline's
    /// view. It takes the place of the view the timeline has, whichever of
    /// these it was and whatever `place` says.
    ///
    /// The first view goes where `place` says: beside the room, or to the tab
    /// group of a room in the centre. It takes the place of the first view
    /// there of any other timeline. Without one there it is a tab of that group,
    /// or in a centre that is not split a new group to the right. The same edit
    /// makes another group than the timeline's own its thread place (LT-30), so
    /// one undo takes both back. `facts` may have any role but a start panel's,
    /// and `from` may be the panel that is replaced.
    ///
    /// # Errors
    ///
    /// `Stale` when `from` is not a panel of the workspace (LT-10),
    /// `StartPanel` when `facts` are a start panel's, `NotNavigation` when
    /// there is no timeline to open for, as from the navigator, `Exhausted` when
    /// a panel is needed and the panel counter is spent, and `Full` when the
    /// arena cannot hold the group that has to be made. The workspace is
    /// unchanged (LT-2).
    pub fn open_side(
        &mut self,
        from: PanelId,
        nav: Option<PanelId>,
        facts: PanelFacts,
        place: SidePlace,
    ) -> (r: Result<PanelId, EditError>)
        ensures
            match r {
                Ok(p) => open_side_contract(old(self)@, final(self)@, from, nav, facts, place, p),
                Err(e) => final(self)@ == old(self)@ && open_side_err(
                    old(self)@.now,
                    from,
                    nav,
                    facts,
                    place,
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
                nav,
            ) is None,
            r == Err::<PanelId, EditError>(EditError::Exhausted) <==> facts.role !is Start
                && side_opener(old(self)@.now, from, nav) is Some && (forall|q: PanelId| #[trigger]
                old(self)@.now.info.contains_key(q) ==> old(self)@.now.info[q].facts.context
                    != facts.context) && old(self)@.next_panel == u64::MAX,
            // From the navigator it is always refused.
            nav == Some(from) ==> r is Err,
            // No other but `Full`, and that only for a first view beside a
            // timeline in the centre's only group.
            r matches Err(e) ==> e is Stale || e is StartPanel || e is NotNavigation
                || e is Exhausted || e is Full,
            r == Err::<PanelId, EditError>(EditError::Full) ==> place is Beside && needs_a_group(
                old(self)@.now,
                side_opener(old(self)@.now, from, nav).unwrap(),
            ),
    {
        proof {
            use_type_invariant(&*self);
        }
        let ghost w0 = self@;
        if !self.arena.has_panel(from) {
            return Err(EditError::Stale);
        }
        if is_start(facts.role) {
            return Err(EditError::StartPanel);
        }
        let Some(t) = self.arena.side_opener_op(from, nav) else {
            return Err(EditError::NotNavigation);
        };
        proof {
            lemma_found_is_open(w0.now, facts.context);
        }
        let mut a = self.arena.dup();
        let np = self.next_panel;
        match a.bring_beside_op(t, facts, place, np) {
            Err(e) => {
                proof {
                    lemma_open_side_refused(w0.now, from, nav, facts, place, np as nat, e);
                    lemma_side_err(w0.now, t, facts, place, np as nat, e);
                }
                Err(e)
            },
            Ok(out) => {
                let mut closed: Vec<ClosedPanel> = Vec::new();
                if let Some(e) = out.entry {
                    closed.push(e);
                }
                proof {
                    assert(closed@ =~= side_closes(w0.now, t, facts, place));
                }
                if out.created {
                    self.commit(a, np + 1, true, true, None, &closed);
                } else {
                    self.commit(a, np, false, false, None, &closed);
                }
                proof {
                    lemma_open_side_shows(w0, self@, from, nav, facts, place, out.panel);
                }
                Ok(out.panel)
            },
        }
    }

    /// Settles what becomes of panel `view`, the view beside `room`, once `room`
    /// may have gone (LT-63, D961). The shell asks [`Self::side_of`] for the
    /// view before each edit that may take the room away, and this right after
    /// it, with the navigator's panel `nav`.
    ///
    /// `Left`: nothing changes. The room is still there, or the view went with
    /// it, or the view carries a mark, as when the next room took it over
    /// (D615).
    ///
    /// `Held`: the view is the navigator's preview where it stands, so the next
    /// preview takes its place. The navigator had none, and the view is in the
    /// centre. No panel moves and the focus stays.
    ///
    /// `Closed`: the view closed as [`Self::close`] closes it.
    ///
    /// It pushes nothing onto the undo stack in any case and leaves the redo
    /// stack as it is. The top entry is then the arrangement before the room
    /// went, and one undo brings back the room and its view.
    ///
    /// # Errors
    ///
    /// `Exhausted` when the view has to close, is the centre's last panel, and
    /// the panel counter is spent, so that there is no start panel to take its
    /// place. The workspace is unchanged (LT-2).
    pub fn settle_side(&mut self, room: PanelId, view: PanelId, nav: Option<PanelId>) -> (r: Result<
        Settled,
        EditError,
    >)
        ensures
            match r {
                Ok(s) => settle_side_contract(old(self)@, final(self)@, room, view, nav, s),
                Err(e) => final(self)@ == old(self)@ && e is Exhausted,
            },
            // Refused exactly when a start panel is needed and cannot be made.
            r is Err <==> settles(old(self)@.now, room, view, nav) is Closed && last_centre_panel(
                old(self)@.now,
                view,
            ) && old(self)@.next_panel == u64::MAX,
            // In literal terms: when it is left, and when it is held.
            r == Ok::<Settled, EditError>(Settled::Left) <==> ({
                let m = old(self)@.now;
                m.info.contains_key(room) || !m.info.contains_key(view)
                    || m.info[view].opened_by is Some || m.info[view].facts.role is Start
            }),
            r == Ok::<Settled, EditError>(Settled::Held) <==> ({
                let m = old(self)@.now;
                &&& !m.info.contains_key(room)
                &&& m.info.contains_key(view)
                &&& m.info[view].opened_by is None
                &&& m.info[view].facts.role !is Start
                &&& m.nodes[m.info[view].group].region is Centre
                &&& nav matches Some(n) && n != view && m.info.contains_key(n)
                    && m.info[n].facts.role is Navigation && forall|q: PanelId| #[trigger]
                    m.info.contains_key(q) ==> m.info[q].opened_by != Some((n, OpenedAs::Preview))
            }),
            // What each leaves of the view.
            r == Ok::<Settled, EditError>(Settled::Held) ==> (nav matches Some(n)
                && final(self)@.now.info.contains_key(view) && final(self)@.now.info[view].opened_by
                == Some((n, OpenedAs::Preview))),
            r == Ok::<Settled, EditError>(Settled::Closed) ==> !final(self)@.now.info.contains_key(
                view,
            ),
            // One step with the edit before it.
            final(self)@.undo == old(self)@.undo,
            final(self)@.redo == old(self)@.redo,
    {
        proof {
            use_type_invariant(&*self);
        }
        let ghost m = self@.now;
        if self.arena.has_panel(room) || !self.arena.has_panel(view) || self.arena.panel_mark(
            view,
        ).is_some() || is_start(self.arena.panel_facts(view).role) {
            return Ok(Settled::Left);
        }
        proof {
            m.lemma_panel(view);
        }
        let holder = match nav {
            Some(n) if self.arena.can_hold_op(n, view) => Some(n),
            _ => None,
        };
        if let Some(n) = holder {
            proof {
                lemma_held_wf(m, n, view);
            }
            let mut a = self.arena.dup();
            a.set_mark(view, Some((n, OpenedAs::Preview)));
            let closed: Vec<ClosedPanel> = Vec::new();
            let np = self.next_panel;
            self.commit(a, np, false, false, None, &closed);
            return Ok(Settled::Held);
        }
        let mut a = self.arena.dup();
        let np = self.next_panel;
        match a.close_op(view, np, self.start) {
            Err(e) => Err(e),
            Ok(out) => {
                let mut closed: Vec<ClosedPanel> = Vec::new();
                if let Some(e) = out.entry {
                    closed.push(e);
                }
                proof {
                    assert(closed@ =~= entry_seq(close_entry(m, view)));
                }
                let np2 = match out.start {
                    Some(_) => np + 1,
                    None => np,
                };
                self.commit(a, np2, false, false, None, &closed);
                Ok(Settled::Closed)
            },
        }
    }

    /// The jump-list entry that a jump back, or forward, would go to (LT-64),
    /// without going there: none when it would go nowhere (LT-60). The shell
    /// reads from it whether that is a room, which [`Self::jump`] brings back in
    /// the preview's place, or a view, which [`Self::jump_beside`] brings back
    /// beside its room.
    pub fn jump_target(&self, back: bool) -> (r: Option<PanelFacts>)
        ensures
            r == jump_entry(self@, back),
            // In literal terms. Forward: the entry at the position, which is
            // after the current one.
            !back ==> r == (if self@.jump_at < self@.jumps.len() {
                Some(self@.jumps[self@.jump_at as int])
            } else {
                None
            }),
            // Back: the current entry while no tab group's active tab shows its
            // context, and else the one before it.
            back && self@.jump_at == 0 ==> r is None,
            back && self@.jump_at >= 1 ==> r == (if forall|g: NodeId| #[trigger]
                self@.now.is_group(g) ==> self@.now.info[self@.now.tabs(
                    g,
                )[self@.now.nodes[g].kind->active as int]].facts.context
                    != self@.jumps[self@.jump_at - 1].context {
                Some(self@.jumps[self@.jump_at - 1])
            } else if self@.jump_at >= 2 {
                Some(self@.jumps[self@.jump_at - 2])
            } else {
                None
            }),
    {
        proof {
            use_type_invariant(self);
        }
        match self.jump_place(back) {
            Some(at) => Some(get(&self.jumps, at - 1)),
            None => None,
        }
    }

    /// Goes back or forward in the jump list as [`Self::jump`] does, to a view
    /// that belongs beside a room (LT-64, D961). It goes to the same entry
    /// ([`Self::jump_target`]), and an entry that is open is focused in the same
    /// way. One that is not open is made where [`Self::open_side`] from the
    /// focused panel would put it, with `place` for the first view of a room: in
    /// the place of the room's view, as the room's view. From the navigator's
    /// panel it is brought beside the timeline used last. Where there is none to
    /// bring it beside, it does what `jump` does.
    ///
    /// The shell asks it with `when-asked`, when the entry is no room's
    /// timeline; the core has one role for rooms and threads. The answer is
    /// `None`, and nothing changes, when there is no such entry. The step
    /// records nothing, and a panel that is made is one undo step.
    ///
    /// # Errors
    ///
    /// `Exhausted` when a panel is needed and the panel counter is spent, and
    /// `Full` when the arena cannot hold the group that has to be made. The
    /// workspace is unchanged (LT-2).
    pub fn jump_beside(&mut self, back: bool, place: SidePlace) -> (r: Result<
        Option<PanelId>,
        EditError,
    >)
        ensures
            match r {
                Ok(None) => final(self)@ == old(self)@ && jump_entry(old(self)@, back) is None,
                Ok(Some(p)) => jump_beside_contract(old(self)@, final(self)@, back, place, p),
                Err(e) => final(self)@ == old(self)@ && jump_beside_err(old(self)@, back, place, e),
            },
            // It goes nowhere exactly when `jump` does (LT-35, LT-60).
            r == Ok::<Option<PanelId>, EditError>(None) <==> jump_to(old(self)@, back) is None,
            // In literal terms: the panel shows the entry and has the focus.
            r matches Ok(Some(p)) ==> jump_entry(old(self)@, back) matches Some(e)
                && final(self)@.now.info.contains_key(p) && final(self)@.now.info[p].facts.context
                == e.context && final(self)@.now.focused_panel() == p,
            // Each refusal.
            r matches Err(e) ==> e is Exhausted || e is Full,
            r == Err::<Option<PanelId>, EditError>(EditError::Exhausted) <==> old(self)@.next_panel
                == u64::MAX && (jump_entry(old(self)@, back) matches Some(e) && forall|q: PanelId|
             #[trigger]
                old(self)@.now.info.contains_key(q) ==> old(self)@.now.info[q].facts.context
                    != e.context),
            r == Err::<Option<PanelId>, EditError>(EditError::Full) ==> (jump_opener(
                old(self)@.now,
            ) matches Some(t) && needs_a_group(old(self)@.now, t)),
    {
        proof {
            use_type_invariant(&*self);
        }
        let ghost w0 = self@;
        let Some(at) = self.jump_place(back) else {
            return Ok(None);
        };
        let e = get(&self.jumps, at - 1);
        proof {
            assert(jump_entry(w0, back) == Some(e));
            assert(e.role !is Start);
            lemma_found_is_open(w0.now, e.context);
            w0.now.lemma_node(w0.now.focus);
        }
        let from = get(&self.arena.tabs(self.arena.focus()), self.arena.active(self.arena.focus()));
        let Some(t) = self.arena.side_opener_op(from, None) else {
            let r = self.jump(back);
            proof {
                match r {
                    Ok(Some(p)) => lemma_jump_beside_shows(w0, self@, back, place, p),
                    Ok(None) => {},
                    Err(err) => lemma_jump_beside_refused(w0, back, place, err),
                }
            }
            return r;
        };
        let mut a = self.arena.dup();
        let np = self.next_panel;
        match a.bring_beside_op(t, e, place, np) {
            Err(err) => {
                proof {
                    lemma_jump_beside_refused(w0, back, place, err);
                }
                Err(err)
            },
            Ok(out) => {
                let mut closed: Vec<ClosedPanel> = Vec::new();
                if let Some(c) = out.entry {
                    closed.push(c);
                }
                proof {
                    assert(closed@ =~= side_closes(w0.now, t, e, place));
                    lemma_jump_beside_keeps_the_list(w0, a@, back, t, place, out.panel);
                }
                if out.created {
                    self.commit_at(a, np + 1, true, true, None, &closed, at);
                } else {
                    self.commit_at(a, np, false, false, None, &closed, at);
                }
                proof {
                    let w1 = WorkspaceModel { jump_at: at as nat, ..w0 };
                    assert(retired_after(w1, self@.now) =~= retired_after(w0, self@.now));
                    lemma_jump_beside_shows(w0, self@, back, place, out.panel);
                }
                Ok(Some(out.panel))
            },
        }
    }
}

/// LT-61, by position in the focus history. `from` is neither a timeline nor a
/// timeline's view. `m.mru[k]` is the first of the centre's groups there whose
/// active tab is one or the other: the open is for that timeline, or for the
/// timeline whose view that is. A group whose timeline is behind another tab
/// does not count.
pub proof fn lemma_lt61_the_timeline_used_last(
    m: LayoutModel,
    from: PanelId,
    nav: Option<PanelId>,
    k: int,
)
    requires
        m.wf(),
        m.info.contains_key(from),
        nav != Some(from),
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
                Some((t, OpenedAs::Thread)) => side_opener(m, from, nav) == Some(t),
                _ => side_opener(m, from, nav) == Some(a),
            }
        }),
{
    let pred = fronts_a_timeline(m);
    let g = m.mru[k];
    m.lemma_node(g);
    assert(m.is_group(m.mru[k]));
    m.lemma_tab(g, m.nodes[g].kind->active as int);
    assert(pred(g));
    assert forall|j: int| 0 <= j < k implies !pred(#[trigger] m.mru[j]) by {}
    lemma_first_such(m.mru, pred);
    let x = first_such(m.mru, pred).unwrap();
    let i = choose|i: int|
        0 <= i < m.mru.len() && m.mru[i] == x && pred(x) && forall|j: int|
            0 <= j < i ==> !pred(#[trigger] m.mru[j]);
    if i < k {
        assert(!pred(m.mru[i]));
    } else if i > k {
        assert(!pred(m.mru[k]));
    }
}

/// LT-61: none, exactly when `from` is the navigator, or is neither a timeline
/// nor a timeline's view and no centre group of the focus history has either in
/// front. A room in a dock, or behind another tab, is then not on screen in the
/// centre, and the shell opens in the navigator's preview place (D961).
pub proof fn lemma_lt61_none_without_a_room_in_front(
    m: LayoutModel,
    from: PanelId,
    nav: Option<PanelId>,
)
    requires
        m.wf(),
        m.info.contains_key(from),
    ensures
        side_opener(m, from, nav) is None <==> nav == Some(from) || {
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
    let pred = fronts_a_timeline(m);
    lemma_first_such(m.mru, pred);
    assert forall|j: int| 0 <= j < m.mru.len() implies m.is_group(#[trigger] m.mru[j]) by {}
    if side_opener(m, from, nav) is None && nav != Some(from) && side_timeline(m, from) is None {
        assert(first_such(m.mru, pred) is None);
        assert forall|j: int|
            0 <= j < m.mru.len() && m.nodes[#[trigger] m.mru[j]].region is Centre implies {
            let b = m.tabs(m.mru[j])[m.nodes[m.mru[j]].kind->active as int];
            m.info[b].facts.role !is Timeline && !(m.info[b].opened_by matches Some(
                (_, OpenedAs::Thread),
            ))
        } by {
            assert(!pred(m.mru[j]));
        }
    }
}

/// LT-61, LT-62, D961: from the navigator, "the view takes the navigator's
/// preview place". Whatever it has in front of it, and whatever is on screen,
/// `open_side` from it opens nothing and answers `NotNavigation`, so the shell
/// opens there.
pub proof fn lemma_lt61_from_the_navigator_there_is_no_room(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    nav: PanelId,
    facts: PanelFacts,
    place: SidePlace,
    p: PanelId,
    e: EditError,
)
    requires
        w.now.info.contains_key(nav),
        facts.role !is Start,
    ensures
        side_opener(w.now, nav, Some(nav)) is None,
        !open_side_contract(w, w2, nav, Some(nav), facts, place, p),
        open_side_err(w.now, nav, Some(nav), facts, place, w.next_panel, e) <==> e is NotNavigation,
{
}

/// New panel `p` has taken the place of `v`, a timeline's view that was not
/// kept, in tab group `g`: `v` was the first such tab there but for `t`, `p` has
/// its tab index, `v` is the only panel that left, and no group came or went.
pub open spec fn view_replaced(
    m: LayoutModel,
    m2: LayoutModel,
    t: PanelId,
    g: NodeId,
    v: PanelId,
    p: PanelId,
) -> bool {
    let i = m.tabs(g).index_of(v);
    &&& m.info.contains_key(v)
    &&& v != t
    &&& m.info[v].group == g
    &&& m.info[v].opened_by matches Some((_, OpenedAs::Thread))
    &&& forall|k: int|
        0 <= k < i ==> #[trigger] m.tabs(g)[k] == t || !(m.info[m.tabs(
            g,
        )[k]].opened_by matches Some((_, OpenedAs::Thread)))
    &&& m2.info.dom() == m.info.dom().remove(v).insert(p)
    &&& m2.info[p].group == g
    &&& m2.tabs(g) == m.tabs(g).update(i, p)
    &&& m2.nodes.dom() == m.nodes.dom()
}

/// LT-62, D961: "each that is opened takes the place of the one before it,
/// whichever of these it was". `u` is `t`'s view, anywhere in the centre, `t`'s
/// own group included, and whatever place the first one was to have. The new
/// panel stands at `u`'s tab index, `u` is the only panel that leaves, no group
/// comes or goes, and the new panel is focused and `t`'s one view.
pub proof fn lemma_lt62_a_view_takes_the_place_of_the_one_before(
    m: LayoutModel,
    m2: LayoutModel,
    t: PanelId,
    facts: PanelFacts,
    place: SidePlace,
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
        open_side_post(m, m2, t, facts, place, p, next),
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
    lemma_own_view(m, t, u, place);
    m.lemma_panel(u);
    assert(m.nodes.dom().contains(m.info[u].group));
    assert(m2.nodes.dom() =~= m.nodes.dom());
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
        open_side_post(m, m2, t, facts, SidePlace::Beside, p, next),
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
        exists|v: PanelId| #[trigger] view_replaced(m, m2, t, m.mru[i], v, p),
        m2.links.contains(Link::Target { from: t, to: m.mru[i] }),
{
    let own = m.info[t].group;
    let pred = holds_thread(m, own);
    let marked = thread_marked(m);
    let gi = m.mru[i];
    m.lemma_panel(t);
    m.lemma_panel(x);
    lemma_first_such(m.tabs(gi), marked);
    assert(marked(x));
    assert(m.tabs(gi).contains(x));
    assert(pred(gi));
    lemma_first_such(m.mru, pred);
    let g = first_such(m.mru, pred).unwrap();
    let k = choose|k: int|
        0 <= k < m.mru.len() && m.mru[k] == g && pred(g) && forall|j: int|
            0 <= j < k ==> !pred(#[trigger] m.mru[j]);
    lemma_first_such(m.tabs(g), marked);
    let y = first_such(m.tabs(g), marked).unwrap();
    m.lemma_tab(g, m.tabs(g).index_of(y));
    if k < i {
        assert(m.info.contains_key(y) && m.info[y].group == m.mru[k]);
    } else if k > i {
        assert(!pred(m.mru[i]));
    }
    assert(g == gi);
    lemma_first_such(m.tabs(gi), view_but(m, t));
    assert(view_but(m, t)(x));
    lemma_view_replaced(m, m2, t, facts, SidePlace::Beside, gi, p, next);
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
        open_side_post(m, m2, t, facts, SidePlace::Beside, p, next),
        m.info.contains_key(x),
        m.info[x].group == g,
        m.info[x].opened_by matches Some((_, OpenedAs::Thread)),
    ensures
        exists|v: PanelId| #[trigger] view_replaced(m, m2, t, g, v, p),
{
    lemma_place(m, t, g);
    lemma_first_such(m.tabs(g), view_but(m, t));
    m.lemma_panel(x);
    assert(view_but(m, t)(x));
    lemma_view_replaced(m, m2, t, facts, SidePlace::Beside, g, p, next);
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
        open_side_post(m, m2, t, facts, SidePlace::Beside, p, next) <==> open_post(
            m,
            m2,
            t,
            facts,
            OpenKind::Thread,
            p,
            next,
        ),
{
    let marked = thread_marked(m);
    let pred = holds_thread(m, m.info[t].group);
    assert forall|g: NodeId| #[trigger] m.is_group(g) implies first_such(
        m.tabs(g),
        marked,
    ) is None by {
        lemma_first_such(m.tabs(g), marked);
        assert forall|k: int| 0 <= k < m.tabs(g).len() implies !marked(#[trigger] m.tabs(g)[k]) by {
            m.lemma_tab(g, k);
        }
    }
    assert forall|g: NodeId| #[trigger] m.is_group(g) implies first_such(
        m.tabs(g),
        view_but(m, t),
    ) is None by {
        lemma_first_such(m.tabs(g), view_but(m, t));
        assert forall|k: int| 0 <= k < m.tabs(g).len() implies !view_but(m, t)(
            #[trigger] m.tabs(g)[k],
        ) by {
            m.lemma_tab(g, k);
        }
    }
    lemma_first_such(m.mru, pred);
    lemma_links_ok(m);
    lemma_side_default(m, t);
    m.lemma_panel(t);
}

/// LT-62, D961: with `messages.threads.open_in = "tab"`, "a thread that is first is a tab
/// of the room's own group". Timeline `t` of the centre has no view, and its
/// group holds no other timeline's. The new panel is the tab after the active
/// one there and has the focus; no panel leaves, no group is made, and no link.
pub proof fn lemma_lt62_in_a_tab_the_first_view_is_next_to_the_active_one(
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
        forall|u: PanelId| !is_marked(m, u, t, OpenedAs::Thread),
        forall|q: PanelId| #[trigger]
            m.info.contains_key(q) && m.info[q].group == m.info[t].group && q != t ==> !(
            m.info[q].opened_by matches Some((_, OpenedAs::Thread))),
        found(m, facts.context) is None,
        open_side_post(m, m2, t, facts, SidePlace::OwnGroup, p, next),
    ensures
        ({
            let g = m.info[t].group;
            &&& m2.info[p].group == g
            &&& m2.tabs(g) == m.tabs(g).insert(m.nodes[g].kind->active as int + 1, p)
            &&& m2.info.dom() == m.info.dom().insert(p)
            &&& m2.nodes.dom() == m.nodes.dom()
            &&& m2.focused_panel() == p
            &&& is_marked(m2, p, t, OpenedAs::Thread)
            &&& forall|l: Link| #[trigger] m2.links.contains(l) ==> m.links.contains(l)
        }),
{
    lemma_own_tabs(m, t);
    assert(m.nodes.dom().contains(m.info[t].group));
    assert(m2.nodes.dom() =~= m.nodes.dom());
    lemma_no_link_in_own_group(m, m2, t, facts, p, next);
}

/// LT-62: and where another timeline's view stands in the room's own group, that
/// gives way, so no tab is added. `t` itself never does, also when it is a view,
/// such as a thread's. No link is made either.
pub proof fn lemma_lt62_in_a_tab_another_rooms_view_gives_way(
    m: LayoutModel,
    m2: LayoutModel,
    t: PanelId,
    facts: PanelFacts,
    x: PanelId,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        is_timeline(m, t),
        m.panel_region(t) is Centre,
        forall|u: PanelId| !is_marked(m, u, t, OpenedAs::Thread),
        m.info.contains_key(x),
        x != t,
        m.info[x].group == m.info[t].group,
        m.info[x].opened_by matches Some((_, OpenedAs::Thread)),
        found(m, facts.context) is None,
        open_side_post(m, m2, t, facts, SidePlace::OwnGroup, p, next),
    ensures
        exists|v: PanelId| #[trigger] view_replaced(m, m2, t, m.info[t].group, v, p),
        m2.info.contains_key(t),
        forall|l: Link| #[trigger] m2.links.contains(l) ==> m.links.contains(l),
{
    let g = m.info[t].group;
    m.lemma_panel(t);
    m.lemma_panel(x);
    lemma_first_such(m.tabs(g), view_but(m, t));
    assert(view_but(m, t)(x));
    lemma_view_replaced(m, m2, t, facts, SidePlace::OwnGroup, g, p, next);
    lemma_side_lands(m, t, SidePlace::OwnGroup);
    assert(m2.info.dom().contains(t));
    lemma_no_link_in_own_group(m, m2, t, facts, p, next);
}

/// LT-62 against LT-43: where no panel is a timeline's view, the first view that
/// is asked for as a tab lands exactly as a first thread tab does (D60), so all
/// that LT-43 says of one holds of it.
pub proof fn lemma_lt62_the_first_tab_opens_as_a_thread_tab_does(
    m: LayoutModel,
    m2: LayoutModel,
    t: PanelId,
    facts: PanelFacts,
    replaces: bool,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        is_timeline(m, t),
        m.panel_region(t) is Centre,
        forall|q: PanelId| #[trigger]
            m.info.contains_key(q) ==> !(m.info[q].opened_by matches Some((_, OpenedAs::Thread))),
        found(m, facts.context) is None,
    ensures
        open_side_post(m, m2, t, facts, SidePlace::OwnGroup, p, next) <==> thread_tab_post(
            m,
            m2,
            t,
            facts,
            replaces,
            p,
            next,
        ),
{
    lemma_own_tabs(m, t);
    if open_side_post(m, m2, t, facts, SidePlace::OwnGroup, p, next) {
        lemma_no_link_in_own_group(m, m2, t, facts, p, next);
    }
}

/// LT-62, D961: "the first decides where it stands". The place that is asked for
/// matters only to a room of the centre that has no view: with a view `u` in the
/// centre the next one goes to the same place whichever is asked, and so it does
/// for a timeline in a dock.
pub proof fn lemma_lt62_the_place_is_the_first_views(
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
        is_timeline(m, t),
        m.panel_region(t) !is Centre || (is_marked(m, u, t, OpenedAs::Thread) && u != t
            && m.panel_region(u) is Centre),
    ensures
        open_side_post(m, m2, t, facts, SidePlace::OwnGroup, p, next) <==> open_side_post(
            m,
            m2,
            t,
            facts,
            SidePlace::Beside,
            p,
            next,
        ),
{
    if m.panel_region(t) is Centre {
        lemma_own_view(m, t, u, SidePlace::OwnGroup);
        lemma_own_view(m, t, u, SidePlace::Beside);
    }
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
        open_side_post(m, m2, t, facts, SidePlace::Beside, p, next),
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
    lemma_first_such(m.mru, holds_thread(m, m.info[t].group));
    lemma_default_target_of_a_timeline(m, t);
    m.lemma_panel(t);
    lemma_the_place(m, m2, t, facts, SidePlace::Beside, p, next);
}

/// LT-62, D961: one place beside a room. Two views are opened one after the
/// other, the second from the room or from the first view. The second stands
/// where the first stood and is the only one left of the two, so the two leave
/// at most one panel more than there were; no group is made for the second, and
/// the room's thread place stays. The place each was asked for makes no
/// difference to that.
pub proof fn lemma_lt62_two_views_leave_one(
    m: LayoutModel,
    m2: LayoutModel,
    m3: LayoutModel,
    t: PanelId,
    from: PanelId,
    facts: PanelFacts,
    place: SidePlace,
    facts2: PanelFacts,
    nav: Option<PanelId>,
    place2: SidePlace,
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
        open_side_post(m, m2, t, facts, place, p, next),
        from == t || from == p,
        nav != Some(from),
        found(m2, facts2.context) is None,
        side_opener(m2, from, nav) is Some,
        open_side_post(m2, m3, side_opener(m2, from, nav).unwrap(), facts2, place2, p2, next2),
    ensures
        ({
            let h = m2.info[p].group;
            &&& side_opener(m2, from, nav) == Some(t)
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
    lemma_side_lands(m, t, place);
    assert(m2.info.contains_key(t)) by {
        assert(m2.info.dom().contains(t));
    }
    assert(is_marked(m2, p, t, OpenedAs::Thread));
    let r = m2.nodes[m2.info[p].group].region;
    if link_target(m, t) is Some {
        let g = link_target(m, t).unwrap();
        assert(m.links.contains(Link::Target { from: t, to: g }));
        lemma_kept_links(m, m2, t, facts, place, p, next);
        lemma_place(m2, t, g);
    } else {
        assert(r is Centre);
        lemma_the_place(m, m2, t, facts, place, p, next);
    }
    lemma_own_view(m2, t, p, place2);
    m2.lemma_panel(p);
    assert(m2.nodes.dom().contains(m2.info[p].group));
    assert(m3.nodes.dom() =~= m2.nodes.dom());
    if link_target(m2, t) is Some {
        lemma_kept_links(m2, m3, t, facts2, place2, p2, next2);
        lemma_only_place(m2, t);
        lemma_only_place(m3, t);
    } else {
        lemma_the_place(m2, m3, t, facts2, place2, p2, next2);
    }
}

/// LT-61, LT-62, D961: "an open from such a view is the room's". `v` is the
/// view beside room `t`, which is no view itself. What is asked from `v` does
/// what the same asked from `t` does, `v` being replaced by it as `t`'s view.
pub proof fn lemma_lt62_from_the_view_as_from_its_room(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    t: PanelId,
    v: PanelId,
    nav: Option<PanelId>,
    facts: PanelFacts,
    place: SidePlace,
    p: PanelId,
)
    requires
        nav != Some(v),
        nav != Some(t),
        w.now.wf(),
        is_marked(w.now, v, t, OpenedAs::Thread),
        !(w.now.info[t].opened_by matches Some((_, OpenedAs::Thread))),
    ensures
        side_opener(w.now, v, nav) == Some(t),
        side_opener(w.now, t, nav) == Some(t),
        open_side_contract(w, w2, v, nav, facts, place, p) <==> open_side_contract(
            w,
            w2,
            t,
            nav,
            facts,
            place,
            p,
        ),
{
    lemma_a_view_has_a_timeline(w.now, v, t);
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
        open_side_post(m1, m2, t, facts, SidePlace::Beside, p, next),
    ensures
        m2.info.dom() == m.info.dom().insert(p),
        m2.tabs(g) == m.tabs(g).insert(m.tabs(g).index_of(v) + 1, p),
        m2.info[v].opened_by is None,
        m2.info[p].opened_by == Some((t, OpenedAs::Thread)),
        m2.focused_panel() == p,
{
    reveal(LayoutModel::marks_unique);
    assert forall|q: PanelId| !is_marked(m1, q, t, OpenedAs::Thread) by {
        if is_marked(m1, q, t, OpenedAs::Thread) {
            assert(m.info[q].opened_by == m.info[v].opened_by);
        }
    }
    lemma_place(m1, t, g);
    m.lemma_panel(v);
    let marked = view_but(m1, t);
    lemma_first_such(m1.tabs(g), marked);
    assert forall|k: int| 0 <= k < m1.tabs(g).len() implies !marked(#[trigger] m1.tabs(g)[k]) by {
        m1.lemma_tab(g, k);
    }
    m1.lemma_tab(g, 0);
    m1.lemma_node(g);
    assert(m1.tabs(g).index_of(v) == m.nodes[g].kind->active);
    assert(side_plan(m1, t, SidePlace::Beside) == OpenPlan::Tab(g));
    assert(m2.info.dom().contains(v));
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
    place: SidePlace,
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
        open_side_post(m1, m2, p, view, place, q, next1),
    ensures
        side_opener(m1, p, Some(nav)) == Some(p),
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
    lemma_lt20_next_preview_replaces_preview(m, nav, room, u);
    m.lemma_panel(u);
    m.lemma_panel(v);
    assert(m1.info.dom().contains(v));
    assert(m1.info[v].opened_by == Some((p, OpenedAs::Thread)));
    assert(is_marked(m1, v, p, OpenedAs::Thread));
    m1.lemma_panel(v);
    assert(m1.panel_region(v) is Centre);
    assert(m.mark_ok(u)) by {
        reveal(LayoutModel::marks_wf);
    }
    assert(p != nav);
    lemma_lt62_a_view_takes_the_place_of_the_one_before(m1, m2, p, view, place, v, q, next1);
    let g = m.info[v].group;
    if g == m.info[u].group {
        let iu = m.tabs(g).index_of(u);
        let iv = m.tabs(g).index_of(v);
        m.lemma_node(g);
        m1.lemma_node(g);
        assert(m.tabs(g).contains(u) && m.tabs(g).contains(v));
        assert(iu != iv);
        assert(m1.tabs(g)[iv] == v);
        assert(m1.tabs(g).no_duplicates());
        assert(m1.tabs(g).index_of(v) == iv);
    } else {
        assert(m.is_group(g));
    }
    assert(m.nodes.dom().contains(m.info[u].group));
    assert(m1.nodes.dom() =~= m.nodes.dom());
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
    place: SidePlace,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        is_timeline(m, t),
        found(m, facts.context) is None,
        open_side_post(m, m2, t, facts, place, p, next),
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
    lemma_side_lands(m, t, place);
    lemma_side_replaces(m, t, place);
    assert(m2.info.dom().contains(t));
    assert forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && !m2.info.contains_key(q) implies side_plan(m, t, place)
        == OpenPlan::Replace(q) by {
        assert(!m2.info.dom().contains(q));
    }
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
/// the next view too. The one exception is a tab asked for in the group of a
/// timeline that is a view itself, which stays beside it.
pub proof fn lemma_lt62_a_group_never_gathers_views(
    m: LayoutModel,
    m2: LayoutModel,
    t: PanelId,
    facts: PanelFacts,
    place: SidePlace,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        is_timeline(m, t),
        place is Beside || !(m.info[t].opened_by matches Some((_, OpenedAs::Thread))),
        one_view_a_group(m),
        open_side_post(m, m2, t, facts, place, p, next),
    ensures
        one_view_a_group(m2),
{
    if found(m, facts.context) is None {
        lemma_side_lands(m, t, place);
        let g = m2.info[p].group;
        assert forall|a: PanelId| #[trigger]
            m2.info.contains_key(a) && a != p && m2.info[a].group == g && (
            m2.info[a].opened_by matches Some((_, OpenedAs::Thread))) implies false by {
            assert(m2.info.dom().contains(a));
            assert(m.info.contains_key(a));
            assert(m.info[a].group == g);
            assert(m.info[a].opened_by matches Some((_, OpenedAs::Thread)));
            m.lemma_panel(a);
            if is_marked(m, a, t, OpenedAs::Thread) {
                assert(m2.info[a].opened_by is None);
            }
            lemma_side_target(m, t, place);
            assert(a != t) by {
                if a == t {
                    assert(place is Beside);
                    let old = marked_by(m, t, OpenedAs::Thread);
                    match side_plan(m, t, place) {
                        OpenPlan::Replace(u) => {
                            m.lemma_panel(u);
                            assert(m.info[u].group == g);
                            if old == Some(u) {
                                assert(is_marked(m, u, t, OpenedAs::Thread));
                                assert(u == t);
                            } else {
                                let gg = side_target(m, t, place)->Group_0;
                                lemma_first_such(m.tabs(gg), view_but(m, t));
                                m.lemma_node(gg);
                                m.lemma_tab(gg, 0);
                                assert(m.info[u].group == gg);
                            }
                        },
                        OpenPlan::Tab(x) => {
                            assert(x == g);
                        },
                        OpenPlan::Beside(x, _, _) => {
                            assert(!m.nodes.contains_key(g));
                        },
                        _ => {},
                    }
                }
            }
            lemma_first_such(m.tabs(g), view_but(m, t));
            assert(view_but(m, t)(a));
            let k = choose|k: int| 0 <= k < m.tabs(g).len() && m.tabs(g)[k] == a;
            assert(view_but(m, t)(m.tabs(g)[k]));
            match side_plan(m, t, place) {
                OpenPlan::Replace(u) => {
                    m.lemma_panel(u);
                    let old = marked_by(m, t, OpenedAs::Thread);
                    if old == Some(u) {
                        assert(is_marked(m, u, t, OpenedAs::Thread));
                    }
                    assert(!m2.info.dom().contains(u));
                    assert(m.info[u].group == g);
                    if m.info[u].facts.role is Start {
                        assert(m.tabs(g).len() == 1 && m.tabs(g).contains(u) && m.tabs(g).contains(
                            a,
                        ));
                        assert(a == u);
                    } else {
                        let gg = side_target(m, t, place)->Group_0;
                        m.lemma_node(g);
                        if old != Some(u) {
                            lemma_first_such(m.tabs(gg), view_but(m, t));
                            m.lemma_node(gg);
                            m.lemma_tab(gg, 0);
                            assert(gg == g);
                        }
                        assert(m.info[u].opened_by matches Some((_, OpenedAs::Thread)));
                        assert(a == u);
                    }
                    assert(false);
                },
                OpenPlan::Tab(x) => {
                    assert(x == g);
                    assert(false);
                },
                OpenPlan::Beside(x, _, _) => {
                    assert(!m.nodes.contains_key(g));
                    assert(false);
                },
                _ => {
                    assert(false);
                },
            }
        }
        assert forall|a: PanelId, b: PanelId|
            #![trigger m2.info[a], m2.info[b]]
            m2.info.contains_key(a) && m2.info.contains_key(b) && m2.info[a].group
                == m2.info[b].group && (m2.info[a].opened_by matches Some((_, OpenedAs::Thread)))
                && (m2.info[b].opened_by matches Some((_, OpenedAs::Thread))) implies a == b by {
            if a != p && b != p {
                assert(m2.info.dom().contains(a) && m2.info.dom().contains(b));
                assert(m.info.contains_key(a) && m.info.contains_key(b));
                assert(m.info[a].group == m.info[b].group);
            }
        }
    } else {
        assert(m2.info == m.info);
    }
}

/// LT-30, LT-62: which link the open makes. A timeline of the centre without a
/// target link has one afterwards exactly when its view stands in another group
/// than its own, to that group. A timeline in a dock gets none.
pub proof fn lemma_lt62_the_place_is_linked(
    m: LayoutModel,
    m2: LayoutModel,
    t: PanelId,
    facts: PanelFacts,
    place: SidePlace,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        is_timeline(m, t),
        no_place(m, t),
        found(m, facts.context) is None,
        open_side_post(m, m2, t, facts, place, p, next),
    ensures
        forall|g: NodeId| #[trigger]
            m2.links.contains(Link::Target { from: t, to: g }) <==> m.panel_region(t) is Centre && g
                == m2.info[p].group && g != m.info[t].group,
        m2.panel_region(p) is Centre,
{
    lemma_side_lands(m, t, place);
    lemma_the_place(m, m2, t, facts, place, p, next);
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
    place: SidePlace,
    q: PanelId,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        found(m, facts.context) == Some(q),
        open_side_post(m, m2, t, facts, place, p, next),
    ensures
        p == q,
        m2.focused_panel() == q,
        m2.info == m.info,
        m2.links == m.links,
        m2.nodes.dom() == m.nodes.dom(),
{
    lemma_jumped_to_is(m, m2, q);
    m.lemma_panel(q);
    assert(m.nodes.dom().contains(m.info[q].group));
    assert(m2.nodes.dom() =~= m.nodes.dom());
}

/// LT-36, LT-62: one undo takes back a view and what it did. The arrangement on
/// top of the undo stack is the one before, with the panel that gave way and
/// with its links; and that panel is the front of the closed list.
pub proof fn lemma_lt62_one_undo_takes_back_the_view(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    from: PanelId,
    nav: Option<PanelId>,
    facts: PanelFacts,
    place: SidePlace,
    p: PanelId,
)
    requires
        w.now.wf(),
        open_side_contract(w, w2, from, nav, facts, place, p),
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
    let m = w.now;
    let t = side_opener(m, from, nav).unwrap();
    lemma_side_lands(m, t, place);
    assert forall|v: PanelId| #[trigger]
        w.now.info.contains_key(v) && !w2.now.info.contains_key(v)
            && w.now.info[v].facts.role !is Start implies w2.closed.len() > 0 && w2.closed[0].facts
        == w.now.info[v].facts by {
        assert(!w2.now.info.dom().contains(v));
        assert(side_plan(m, t, place) == OpenPlan::Replace(v));
        let e = close_entry(m, v).unwrap();
        assert(entry_seq(open_closes(m, side_plan(m, t, place))) == seq![e]);
        assert(seq![e].drop_last().len() == 0);
        assert(closed_all(w.closed, seq![e]) == closed_push(
            closed_all(w.closed, seq![e].drop_last()),
            e,
        ));
    }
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
    assert(is_marked(m1, p, nav, OpenedAs::Preview));
    lemma_held_wf(m, nav, p);
    lemma_found_held(m, nav, p, facts);
    lemma_lt20_next_preview_replaces_preview(m1, nav, facts, p);
    m.lemma_panel(p);
    assert(m.nodes.dom().contains(m.info[p].group));
    assert(m2.nodes.dom() =~= m.nodes.dom());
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
    lemma_held_wf(m, nav, p);
    assert(is_marked(held(m, nav, p), p, nav, OpenedAs::Preview));
}

/// LT-63, D961: "a view whose room goes becomes the navigator's preview when the
/// navigator has none then". Room `t` closes, whether it was that preview itself
/// or a tab that was kept, and `v` is its view, in the centre. `v` is held when
/// no other panel is `nav`'s preview, and else it closes with its room.
pub proof fn lemma_lt63_a_view_whose_room_closed(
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
        m.info.contains_key(nav),
        m.info[nav].facts.role is Navigation,
        is_marked(m, v, t, OpenedAs::Thread),
        v != t,
        v != nav,
        m.info[v].facts.role !is Start,
        m.panel_region(v) is Centre,
        close_post(m, m2, t, next, start_key, start),
        close_frame(m, m2, t),
    ensures
        settles(m2, t, v, Some(nav)) == (if exists|q: PanelId|
            q != t && #[trigger] is_marked(m, q, nav, OpenedAs::Preview) {
            Settled::Closed
        } else {
            Settled::Held
        }),
{
    lemma_a_view_has_a_timeline(m, v, t);
    assert(m2.info.dom().contains(v) && m2.info.dom().contains(nav) && !m2.info.dom().contains(t));
    m.lemma_panel(v);
    m2.lemma_panel(v);
    m.lemma_panel(t);
    assert(m.is_group(m.info[v].group));
    if exists|q: PanelId| q != t && #[trigger] is_marked(m, q, nav, OpenedAs::Preview) {
        let q = choose|q: PanelId| q != t && #[trigger] is_marked(m, q, nav, OpenedAs::Preview);
        assert(m2.info.dom().contains(q));
        assert(is_marked(m2, q, nav, OpenedAs::Preview));
    } else {
        assert forall|q: PanelId| !is_marked(m2, q, nav, OpenedAs::Preview) by {
            if is_marked(m2, q, nav, OpenedAs::Preview) {
                assert(m2.info.dom().contains(q));
                if m.info.contains_key(q) {
                    assert(is_marked(m, q, nav, OpenedAs::Preview));
                }
            }
        }
    }
}

/// LT-63, D961: "when it has one, such as the settings that took the room's
/// place, the view closes with its room: left there, it would be a tab nobody
/// asked for". Room `t` was `nav`'s preview and `v` its view. `w1` is `w` after
/// a preview of a context that is no timeline took `t`'s place, and `w2` is `w1`
/// settled. The view is gone, the new preview is there, and no panel is that
/// was not there before.
pub proof fn lemma_lt63_the_settings_leave_no_view_behind(
    w: WorkspaceModel,
    w1: WorkspaceModel,
    w2: WorkspaceModel,
    nav: PanelId,
    t: PanelId,
    v: PanelId,
    facts: PanelFacts,
    p: PanelId,
    s: Settled,
)
    requires
        w.wf(),
        w1.wf(),
        is_marked(w.now, t, nav, OpenedAs::Preview),
        nav != t,
        w.now.panel_region(t) is Centre,
        is_marked(w.now, v, t, OpenedAs::Thread),
        v != t,
        w.now.info[v].facts.role !is Start,
        facts.role !is Timeline,
        found(w.now, facts.context) is None,
        open_post(w.now, w1.now, nav, facts, OpenKind::Preview, p, w.next_panel),
        settle_side_contract(w1, w2, t, v, Some(nav), s),
    ensures
        w1.now.info.contains_key(v) && w1.now.info[v].opened_by is None,
        s is Closed,
        w2.now.info.dom() == w.now.info.dom().remove(t).remove(v).insert(p),
        w2.closed.len() > 0 && w2.closed[0].facts == w.now.info[v].facts,
{
    let m = w.now;
    let m1 = w1.now;
    lemma_lt20_next_preview_replaces_preview(m, nav, facts, t);
    assert(m1.info.dom().contains(v) && !m1.info.dom().contains(t) && m1.info.dom().contains(p));
    assert(is_marked(m1, p, nav, OpenedAs::Preview));
    assert(s is Closed);
    // `p` stands in the centre, so the view is not its last panel.
    m1.lemma_panel(p);
    m1.lemma_panel(v);
    m.lemma_panel(t);
    let g = m1.info[v].group;
    if last_centre_panel(m1, v) {
        m1.lemma_root_group_alone(g, m1.info[p].group);
        let tabs = m1.tabs(g);
        assert(tabs.contains(p) && tabs.contains(v) && tabs.len() == 1);
        assert(false);
    }
    assert(w2.now.info.dom() =~= m.info.dom().remove(t).remove(v).insert(p));
    lemma_one_closed(w1.closed, close_entry(m1, v).unwrap());
}

/// LT-20, LT-63, D615: a next room in the room's place leaves the view as that
/// room's. `w1` is `w` after a preview of another timeline took `t`'s place; to
/// settle `t`'s view `v` then changes nothing, and `v` is the new room's.
pub proof fn lemma_lt63_the_next_room_keeps_the_view(
    w: WorkspaceModel,
    w1: WorkspaceModel,
    w2: WorkspaceModel,
    nav: PanelId,
    t: PanelId,
    v: PanelId,
    facts: PanelFacts,
    p: PanelId,
    s: Settled,
)
    requires
        w.wf(),
        w1.wf(),
        is_marked(w.now, t, nav, OpenedAs::Preview),
        nav != t,
        w.now.panel_region(t) is Centre,
        w.now.info[t].facts.role is Timeline,
        is_marked(w.now, v, t, OpenedAs::Thread),
        v != t,
        facts.role is Timeline,
        found(w.now, facts.context) is None,
        open_post(w.now, w1.now, nav, facts, OpenKind::Preview, p, w.next_panel),
        settle_side_contract(w1, w2, t, v, Some(nav), s),
    ensures
        s is Left,
        w2 == w1,
        is_marked(w2.now, v, p, OpenedAs::Thread),
{
    lemma_lt20_next_preview_replaces_preview(w.now, nav, facts, t);
    assert(w1.now.info.dom().contains(v));
}

/// LT-63: whatever took the room away, to settle its view leaves no view without
/// its room. Afterwards the view is gone or carries a mark: the next room's, or
/// the navigator's preview.
pub proof fn lemma_lt63_no_view_is_left_without_its_room(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    room: PanelId,
    view: PanelId,
    nav: Option<PanelId>,
    s: Settled,
)
    requires
        w.wf(),
        settle_side_contract(w, w2, room, view, nav, s),
        !w.now.info.contains_key(room),
        w.now.info.contains_key(view) ==> w.now.info[view].facts.role !is Start,
    ensures
        w2.now.info.contains_key(view) ==> w2.now.info[view].opened_by is Some,
{
    if s is Closed {
        assert(!w2.now.info.dom().contains(view)) by {
            w.now.lemma_panel(view);
        }
    }
}

/// LT-4, LT-63: a view that closes with its room is the only panel that leaves.
/// Every other keeps its group and facts, and its mark unless the view opened
/// it; a start panel joins exactly where the view was the centre's last panel;
/// and the view can be opened again ([`Layout::reopen_closed`]), before its room.
pub proof fn lemma_lt63_only_the_view_closes(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    room: PanelId,
    view: PanelId,
    nav: Option<PanelId>,
)
    requires
        w.wf(),
        settle_side_contract(w, w2, room, view, nav, Settled::Closed),
    ensures
        !w2.now.info.contains_key(view),
        forall|q: PanelId| #[trigger]
            w.now.info.contains_key(q) && q != view ==> w2.now.info.contains_key(q)
                && w2.now.info[q].group == w.now.info[q].group && w2.now.info[q].facts
                == w.now.info[q].facts && (w2.now.info[q].opened_by == w.now.info[q].opened_by || (
            w.now.info[q].opened_by matches Some((o, _)) && o == view)),
        forall|q: PanelId| #[trigger]
            w2.now.info.contains_key(q) && !w.now.info.contains_key(q) ==> last_centre_panel(
                w.now,
                view,
            ) && w2.now.info[q].facts.role is Start,
        w2.closed.len() > 0 && w2.closed[0].facts == w.now.info[view].facts,
{
    let m = w.now;
    let m2 = w2.now;
    assert forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && q != view implies m2.info.contains_key(q) && m2.info[q].group
        == m.info[q].group && m2.info[q].facts == m.info[q].facts && (m2.info[q].opened_by
        == m.info[q].opened_by || (m.info[q].opened_by matches Some((o, _)) && o == view)) by {
        assert(m2.info.dom().contains(q));
        assert(m.mark_ok(q)) by {
            reveal(LayoutModel::marks_wf);
        }
        if let Some((o, _)) = m.info[q].opened_by {
            if o != view {
                assert(m2.info.dom().contains(o));
            }
        }
    }
    assert forall|q: PanelId| #[trigger]
        m2.info.contains_key(q) && !m.info.contains_key(q) implies last_centre_panel(m, view)
        && m2.info[q].facts.role is Start by {
        assert(m2.info.dom().contains(q));
    }
    m.lemma_panel(view);
    assert(!m2.info.dom().contains(view));
    lemma_one_closed(w.closed, close_entry(m, view).unwrap());
}

/// LT-36, LT-63, D961: "the room and its view go in one step: one undo brings
/// both back". `w1` is `w` after an edit that pushed one step, such as a close
/// of room `t` or a preview in its place; `w2` is `w1` settled; and `w3` is `w2`
/// after `undo`. The arrangement is `w`'s, up to the names of its groups: the
/// same panels, with `v` as `t`'s view, and every mark, dock and fact. The
/// undo stack is `w`'s too, and one redo gives what was there before the undo.
pub proof fn lemma_lt63_one_undo_brings_back_the_room_and_its_view(
    w: WorkspaceModel,
    w1: WorkspaceModel,
    w2: WorkspaceModel,
    w3: WorkspaceModel,
    t: PanelId,
    v: PanelId,
    nav: Option<PanelId>,
    s: Settled,
    n: nat,
    entries: Seq<ClosedPanel>,
)
    requires
        w.wf(),
        is_marked(w.now, v, t, OpenedAs::Thread),
        w1 == pushed(w, w1.now, n, entries),
        settle_side_contract(w1, w2, t, v, nav, s),
        restored(w2, w2.undo.last(), w3.now),
        w3 == undone(w2, w3.now),
    ensures
        w2.undo.last() == w.now,
        restored(w2, w.now, w3.now),
        w3.now.info.dom() == w.now.info.dom(),
        forall|q: PanelId| #[trigger]
            w.now.info.contains_key(q) ==> w3.now.info[q].facts == w.now.info[q].facts
                && w3.now.info[q].opened_by == w.now.info[q].opened_by,
        w3.now.info.contains_key(t) && is_marked(w3.now, v, t, OpenedAs::Thread),
        w.undo.len() < super::UNDO_MAX ==> w3.undo == w.undo,
        w3.redo == seq![w2.now],
{
    lemma_a_view_has_a_timeline(w.now, v, t);
    assert(w2.undo == w1.undo && w2.redo == w1.redo);
    let e = w.now;
    let (f, inv) = choose|f: spec_fn(NodeId) -> NodeId, inv: spec_fn(NodeId) -> NodeId| #[trigger]
        renames(e, f, inv) && w3.now == rename(e, f, inv);
    assert(w3.now.info.dom() =~= w.now.info.dom());
    assert(push_bounded(w.undo, w.now).drop_last() =~= if w.undo.len() >= super::UNDO_MAX {
        w.undo.remove(0)
    } else {
        w.undo
    });
    assert(w3.redo =~= seq![w2.now]);
}

/// LT-64, D961: "from a person, back brings the members again in the person's
/// place, and the room stays where it is". In `w` panel `v`, the members, is room
/// `t`'s view, in the centre, and the place visited last. `w1` is `w` after a
/// person was opened from it, `w2` is `w1` after back, and `w3` is `w2` after
/// forward. The members, and then the person, stand at `v`'s tab index as the
/// room's view, with the focus; there are as many panels as at first; and the
/// room keeps its panel, its group and its mark.
pub proof fn lemma_lt64_back_from_a_person_brings_the_members(
    w: WorkspaceModel,
    w1: WorkspaceModel,
    w2: WorkspaceModel,
    w3: WorkspaceModel,
    t: PanelId,
    v: PanelId,
    nav: Option<PanelId>,
    person: PanelFacts,
    place: SidePlace,
    place2: SidePlace,
    place3: SidePlace,
    b: PanelId,
    c: PanelId,
    d: PanelId,
)
    requires
        w.wf(),
        w1.wf(),
        w2.wf(),
        w3.wf(),
        is_marked(w.now, v, t, OpenedAs::Thread),
        v != t,
        w.now.panel_region(v) is Centre,
        w.now.info[t].opened_by matches Some((o, k)) ==> k is Preview && o != v,
        nav matches Some(n) ==> n != v && w.now.info.contains_key(n),
        w.jump_at >= 1,
        w.jumps[w.jump_at - 1] == w.now.info[v].facts,
        forall|q: PanelId| #[trigger]
            w.now.info.contains_key(q) && w.now.info[q].facts.context == w.now.info[v].facts.context
                ==> q == v,
        person.per_room,
        found(w.now, person.context) is None,
        open_side_contract(w, w1, v, nav, person, place, b),
        jump_beside_contract(w1, w2, true, place2, c),
        jump_beside_contract(w2, w3, false, place3, d),
    ensures
        ({
            let m = w.now;
            let g = m.info[v].group;
            let i = m.tabs(g).index_of(v);
            &&& w2.now.info[c].facts == m.info[v].facts
            &&& is_marked(w2.now, c, t, OpenedAs::Thread)
            &&& w2.now.focused_panel() == c
            &&& w2.now.info.dom() == m.info.dom().remove(v).insert(c)
            &&& w2.now.tabs(g) == m.tabs(g).update(i, c)
            &&& w2.now.info[t] == m.info[t]
            &&& w3.now.info[d].facts == person
            &&& is_marked(w3.now, d, t, OpenedAs::Thread)
            &&& w3.now.focused_panel() == d
            &&& w3.now.info.dom() == m.info.dom().remove(v).insert(d)
            &&& w3.now.tabs(g) == m.tabs(g).update(i, d)
            &&& w3.now.info[t] == m.info[t]
        }),
{
    let m = w.now;
    let m1 = w1.now;
    let m2 = w2.now;
    let m3 = w3.now;
    let members = m.info[v].facts;
    let g = m.info[v].group;
    let i = m.tabs(g).index_of(v);
    lemma_a_view_has_a_timeline(m, v, t);
    m.lemma_panel(v);
    m.lemma_panel(t);
    assert(m.mark_ok(t)) by {
        reveal(LayoutModel::marks_wf);
    }
    lemma_view_after_view(m, m1, t, person, place, v, b, w.next_panel);
    assert(members.context != person.context);
    assert(w1.jumps[w1.jump_at - 2] == members);
    assert(w1.jumps[w1.jump_at - 1] == person);
    assert(w1.jump_at == w1.jumps.len());
    lemma_focused_in_front(m1);
    assert(jump_to(w1, true) == Some((w1.jump_at - 1) as nat));
    assert forall|q: PanelId| #[trigger] m1.info.contains_key(q) implies m1.info[q].facts.context
        != members.context by {
        assert(m1.info.dom().contains(q));
        if q != b {
            assert(m.info.contains_key(q));
        }
    }
    lemma_none_found(m1, members.context);
    assert(side_opener(m1, b, None) == Some(t));
    lemma_view_after_view(m1, m2, t, members, place2, b, c, w1.next_panel);
    assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies m2.info[q].facts.context
        != person.context by {
        assert(m2.info.dom().contains(q));
        if q != c {
            assert(m1.info.dom().contains(q));
            assert(m1.info.contains_key(q));
            assert(q != b);
            assert(m.info.contains_key(q));
            lemma_found_none(m, person.context);
        }
    }
    lemma_none_found(m2, person.context);
    assert(jump_to(w2, false) == Some(w1.jump_at));
    assert(side_opener(m2, c, None) == Some(t));
    lemma_view_after_view(m2, m3, t, person, place3, c, d, w2.next_panel);
    assert(m2.info.dom() =~= m.info.dom().remove(v).insert(c));
    assert(m3.info.dom() =~= m.info.dom().remove(v).insert(d));
    assert(m2.tabs(g) =~= m.tabs(g).update(i, c));
    assert(m3.tabs(g) =~= m.tabs(g).update(i, d));
}

/// LT-64, D961: back with the focus in a panel that is no timeline and no
/// timeline's view, the navigator's among them, belongs to the timeline in front
/// in the group used last that has one in front, so that room stays where it is.
pub proof fn lemma_lt64_back_from_the_navigator_belongs_to_the_room(
    m: LayoutModel,
    t: PanelId,
    k: int,
)
    requires
        m.wf(),
        side_timeline(m, m.focused_panel()) is None,
        0 <= k < m.mru.len(),
        m.nodes[m.mru[k]].region is Centre,
        front(m, m.mru[k]) == t,
        m.info[t].facts.role is Timeline,
        !(m.info[t].opened_by matches Some((_, OpenedAs::Thread))),
        forall|i: int|
            0 <= i < k && m.nodes[#[trigger] m.mru[i]].region is Centre ==> side_timeline(
                m,
                front(m, m.mru[i]),
            ) is None,
    ensures
        jump_opener(m) == Some(t),
{
    m.lemma_node(m.focus);
    lemma_focused_in_front(m);
    assert(m.is_group(m.mru[k]));
    lemma_lt61_the_timeline_used_last(m, m.focused_panel(), None, k);
}

/// LT-35, LT-64: an entry that is open is focused as `jump` focuses it. A
/// preview stays one, another room's view stays that room's, and nothing else
/// changes; whether there is a room to bring it beside makes no difference.
pub proof fn lemma_lt64_an_open_entry_is_focused_as_by_a_jump(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    back: bool,
    place: SidePlace,
    p: PanelId,
)
    requires
        w.wf(),
        jump_entry(w, back) matches Some(e) && found(w.now, e.context) is Some,
    ensures
        jump_beside_contract(w, w2, back, place, p) <==> jump_contract(w, w2, back, p),
{
    let e = jump_entry(w, back).unwrap();
    let q = found(w.now, e.context).unwrap();
    lemma_opener_lives(w.now, w.now.focused_panel(), None);
    if jump_focus_post(w.now, w2.now, q) && w.now.info.contains_key(q) {
        lemma_jumped_to_is(w.now, w2.now, q);
    }
}

/// LT-64, D961: "only a room that back leads to takes the preview's place". The
/// entry is not open and there is a room, `t`, to bring it beside. The room
/// stays in its group, every preview stays, and the panel that leaves, if one
/// does, was some room's view that was not kept, or a start panel.
pub proof fn lemma_lt64_no_preview_gives_way(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    back: bool,
    place: SidePlace,
    t: PanelId,
    p: PanelId,
)
    requires
        w.wf(),
        jump_opener(w.now) == Some(t),
        jump_entry(w, back) matches Some(e) && found(w.now, e.context) is None,
        jump_beside_contract(w, w2, back, place, p),
    ensures
        w2.now.info.contains_key(t) && w2.now.info[t].group == w.now.info[t].group,
        is_marked(w2.now, p, t, OpenedAs::Thread),
        forall|q: PanelId| #[trigger]
            w.now.info.contains_key(q) && !w2.now.info.contains_key(q)
                ==> w.now.info[q].facts.role is Start || (w.now.info[q].opened_by matches Some(
                (_, OpenedAs::Thread),
            )),
        forall|q: PanelId, n: PanelId| #[trigger]
            is_marked(w.now, q, n, OpenedAs::Preview) && w.now.info[q].facts.role !is Start
                ==> w2.now.info.contains_key(q) && w2.now.info[q].group == w.now.info[q].group,
{
    let e = jump_entry(w, back).unwrap();
    lemma_lt62_only_a_view_that_was_not_kept_leaves(w.now, w2.now, t, e, place, p, w.next_panel);
}

/// LT-60, LT-64: the entry named is the one gone to, whichever of the two jumps
/// is asked, so the shell can choose between them by it.
pub proof fn lemma_lt64_the_target_is_where_a_jump_leads(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    back: bool,
    place: SidePlace,
    p: PanelId,
)
    requires
        w.wf(),
        jump_contract(w, w2, back, p) || jump_beside_contract(w, w2, back, place, p),
    ensures
        jump_entry(w, back) matches Some(e) && w2.now.focused_panel() == p
            && w2.now.info[p].facts.context == e.context && w2.jumps[w2.jump_at - 1] == e,
{
    let e = jump_entry(w, back).unwrap();
    if let Some(t) = jump_opener(w.now) {
        if jump_beside_contract(w, w2, back, place, p) {
            if let Some(q) = found(w.now, e.context) {
                lemma_jumped_to_is(w.now, w2.now, q);
            }
        }
    }
}

/// The view of timeline `t`, where LT-16 lets an open for `t` land, is what the
/// next view replaces, whatever `place` says.
proof fn lemma_own_view(m: LayoutModel, t: PanelId, u: PanelId, place: SidePlace)
    requires
        m.core(),
        is_marked(m, u, t, OpenedAs::Thread),
        u != t,
        allowed_region(m, t, m.panel_region(u)),
    ensures
        side_plan(m, t, place) == OpenPlan::Replace(u),
{
    let c = choose|x: PanelId| is_marked(m, x, t, OpenedAs::Thread);
    assert(is_marked(m, c, t, OpenedAs::Thread));
    assert(c == u) by {
        reveal(LayoutModel::marks_unique);
        assert(m.info[c].opened_by == m.info[u].opened_by);
    }
}

/// The mark of a view names a live timeline (WF-12).
proof fn lemma_a_view_has_a_timeline(m: LayoutModel, v: PanelId, t: PanelId)
    requires
        m.wf(),
        is_marked(m, v, t, OpenedAs::Thread),
    ensures
        is_timeline(m, t),
{
    assert(m.mark_ok(v)) by {
        reveal(LayoutModel::marks_wf);
    }
}

/// A target link of `t` in the arrangement is the one [`link_target`] gives, and
/// it names another group than `t`'s own.
proof fn lemma_place(m: LayoutModel, t: PanelId, g: NodeId)
    requires
        m.wf(),
        m.links.contains(Link::Target { from: t, to: g }),
    ensures
        link_target(m, t) == Some(g),
        m.is_group(g),
        m.info[t].group != g,
        m.info.contains_key(t),
{
    lemma_links_ok(m);
    assert(m.link_ok(Link::Target { from: t, to: g }));
    let c = choose|x: NodeId| m.links.contains(Link::Target { from: t, to: x });
    assert(m.links.contains(Link::Target { from: t, to: c }));
    assert(c == g) by {
        reveal(target_unique);
    }
}

/// A panel has one target link (WF-11).
proof fn lemma_only_place(m: LayoutModel, t: PanelId)
    requires
        m.core(),
        link_target(m, t) is Some,
    ensures
        forall|g: NodeId| #[trigger]
            m.links.contains(Link::Target { from: t, to: g }) <==> link_target(m, t) == Some(g),
{
    reveal(target_unique);
    let c = link_target(m, t).unwrap();
    assert(m.links.contains(Link::Target { from: t, to: c }));
}

/// The default target of a timeline is another group of the centre, or a new one
/// beside the centre's only group.
proof fn lemma_side_default(m: LayoutModel, t: PanelId)
    requires
        m.wf(),
        is_timeline(m, t),
    ensures
        match default_target(m, t) {
            OpenTarget::Group(g) => m.is_group(g) && m.nodes[g].region is Centre && g
                != m.info[t].group,
            OpenTarget::RightOf(g) => g == m.info[t].group && m.panel_region(t) is Centre
                && alone_in_region(m, g) && m.nodes[g].parent is None,
        },
{
    m.lemma_panel(t);
    if m.panel_region(t) is Centre {
        lemma_default_target_of_a_timeline(m, t);
    } else {
        m.lemma_roots();
        lemma_edge_leaf_is_a_group(m, m.roots[Region::Centre], false);
        lemma_first_such(
            m.mru,
            pick_pred(m.nodes, Some(Region::Centre), Some(m.info[t].group), false),
        );
    }
}

/// [`side_target`] names a live group where LT-16 lets the view land. A new group
/// is asked for only from the centre's only group.
proof fn lemma_side_target(m: LayoutModel, t: PanelId, place: SidePlace)
    requires
        m.wf(),
        is_timeline(m, t),
    ensures
        match side_target(m, t, place) {
            OpenTarget::Group(g) => m.is_group(g) && allowed_region(m, t, m.nodes[g].region) && (
            if place is OwnGroup && m.panel_region(t) is Centre {
                g == m.info[t].group
            } else {
                g != m.info[t].group
            }),
            OpenTarget::RightOf(g) => g == m.info[t].group && m.panel_region(t) is Centre
                && alone_in_region(m, g) && m.nodes[g].parent is None && link_target(m, t) is None
                && place is Beside,
        },
{
    lemma_side_default(m, t);
    m.lemma_panel(t);
    if place is OwnGroup && m.panel_region(t) is Centre {
    } else if link_target(m, t) is Some {
        let g = link_target(m, t).unwrap();
        assert(m.links.contains(Link::Target { from: t, to: g }));
        lemma_place(m, t, g);
    } else {
        lemma_first_such(m.mru, holds_thread(m, m.info[t].group));
    }
}

/// [`side_plan`] can be carried out, and never replaces the timeline itself.
proof fn lemma_side_lands(m: LayoutModel, t: PanelId, place: SidePlace)
    requires
        m.wf(),
        is_timeline(m, t),
    ensures
        plan_lands(m, t, side_plan(m, t, place)),
        side_plan(m, t, place) != OpenPlan::Replace(t),
        side_plan(m, t, place) matches OpenPlan::Beside(g, _, _) ==> g == m.info[t].group
            && m.panel_region(t) is Centre && alone_in_region(m, g) && m.nodes[g].parent is None
            && link_target(m, t) is None && place is Beside,
        creates(side_plan(m, t, place)),
{
    lemma_side_target(m, t, place);
    if let OpenTarget::Group(g) = side_target(m, t, place) {
        lemma_first_such(m.tabs(g), view_but(m, t));
        m.lemma_node(g);
        m.lemma_tab(g, 0);
        lemma_no_start_beside(m, t);
        if let Some(v) = first_such(m.tabs(g), view_but(m, t)) {
            let i = choose|i: int| 0 <= i < m.tabs(g).len() && m.tabs(g)[i] == v;
            m.lemma_tab(g, i);
            assert(m.info[v].group == g);
        }
    } else {
        m.lemma_panel(t);
    }
    let old = marked_by(m, t, OpenedAs::Thread);
    if old is Some {
        assert(is_marked(m, old.unwrap(), t, OpenedAs::Thread));
    }
}

/// The group of a timeline holds no start panel (WF-10).
proof fn lemma_no_start_beside(m: LayoutModel, t: PanelId)
    requires
        m.wf(),
        is_timeline(m, t),
    ensures
        !replaces_start(m, m.info[t].group),
        m.is_group(m.info[t].group),
        m.tabs(m.info[t].group).contains(t),
{
    let g = m.info[t].group;
    m.lemma_panel(t);
    m.lemma_node(g);
    m.lemma_tab(g, 0);
    m.lemma_panel(m.tabs(g)[0]);
}

/// What [`side_plan`] replaces is a start panel or a timeline's view.
proof fn lemma_side_replaces(m: LayoutModel, t: PanelId, place: SidePlace)
    requires
        m.wf(),
        is_timeline(m, t),
    ensures
        side_plan(m, t, place) matches OpenPlan::Replace(u) ==> m.info.contains_key(u) && (
        m.info[u].facts.role is Start || (m.info[u].opened_by matches Some((_, OpenedAs::Thread)))),
{
    lemma_side_target(m, t, place);
    if let OpenTarget::Group(g) = side_target(m, t, place) {
        lemma_first_such(m.tabs(g), view_but(m, t));
        m.lemma_node(g);
        m.lemma_tab(g, 0);
    }
}

/// Where the target group holds a view, the open puts `p` in its place.
proof fn lemma_view_replaced(
    m: LayoutModel,
    m2: LayoutModel,
    t: PanelId,
    facts: PanelFacts,
    place: SidePlace,
    g: NodeId,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        is_timeline(m, t),
        side_target(m, t, place) == OpenTarget::Group(g),
        forall|u: PanelId| !is_marked(m, u, t, OpenedAs::Thread),
        found(m, facts.context) is None,
        open_side_post(m, m2, t, facts, place, p, next),
        m.is_group(g),
        first_such(m.tabs(g), view_but(m, t)) is Some,
    ensures
        view_replaced(m, m2, t, g, first_such(m.tabs(g), view_but(m, t)).unwrap(), p),
{
    let marked = view_but(m, t);
    lemma_first_such(m.tabs(g), marked);
    let v = first_such(m.tabs(g), marked).unwrap();
    let i = choose|i: int|
        0 <= i < m.tabs(g).len() && m.tabs(g)[i] == v && marked(v) && forall|j: int|
            0 <= j < i ==> !marked(#[trigger] m.tabs(g)[j]);
    m.lemma_node(g);
    m.lemma_tab(g, i);
    assert(m.tabs(g).index_of(v) == i);
    assert forall|k: int| 0 <= k < i implies #[trigger] m.tabs(g)[k] == t || !(m.info[m.tabs(
        g,
    )[k]].opened_by matches Some((_, OpenedAs::Thread))) by {
        m.lemma_tab(g, k);
        assert(!marked(m.tabs(g)[k]));
    }
    assert(m.nodes.dom().contains(g));
    assert(m2.nodes.dom() =~= m.nodes.dom());
}

/// With no view in `t`'s own group but `t`, the plan is a tab there.
proof fn lemma_own_tabs(m: LayoutModel, t: PanelId)
    requires
        m.wf(),
        is_timeline(m, t),
        m.panel_region(t) is Centre,
        forall|u: PanelId| !is_marked(m, u, t, OpenedAs::Thread),
        forall|q: PanelId| #[trigger]
            m.info.contains_key(q) && m.info[q].group == m.info[t].group && q != t ==> !(
            m.info[q].opened_by matches Some((_, OpenedAs::Thread))),
    ensures
        side_plan(m, t, SidePlace::OwnGroup) == OpenPlan::Tab(m.info[t].group),
        own_tab_plan(m, t, true) == OpenPlan::Tab(m.info[t].group),
{
    let g = m.info[t].group;
    lemma_no_start_beside(m, t);
    lemma_first_such(m.tabs(g), view_but(m, t));
    assert forall|k: int| 0 <= k < m.tabs(g).len() implies !view_but(m, t)(
        #[trigger] m.tabs(g)[k],
    ) by {
        m.lemma_tab(g, k);
    }
}

/// A view that lands in the timeline's own group makes no link (LT-30).
proof fn lemma_no_link_in_own_group(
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
        found(m, facts.context) is None,
        forall|u: PanelId| !is_marked(m, u, t, OpenedAs::Thread),
        open_side_post(m, m2, t, facts, SidePlace::OwnGroup, p, next),
    ensures
        forall|l: Link| #[trigger] m2.links.contains(l) ==> m.links.contains(l),
        m2.info[p].group == m.info[t].group,
{
    lemma_side_lands(m, t, SidePlace::OwnGroup);
    let g = m.info[t].group;
    lemma_no_start_beside(m, t);
    lemma_first_such(m.tabs(g), view_but(m, t));
    if let Some(v) = first_such(m.tabs(g), view_but(m, t)) {
        let i = choose|i: int| 0 <= i < m.tabs(g).len() && m.tabs(g)[i] == v;
        m.lemma_tab(g, i);
        assert(m.info[v].group == g);
    }
    assert forall|l: Link| #[trigger] m2.links.contains(l) implies m.links.contains(l) by {
        let l1 = choose|l1: Link|
            m.links.contains(l1) && #[trigger] repaired_link(m2, l1, None, None, false) == Some(l);
        assert(l1 == l);
    }
}

/// The thread place `t` has stays its thread place.
proof fn lemma_kept_links(
    m: LayoutModel,
    m2: LayoutModel,
    t: PanelId,
    facts: PanelFacts,
    place: SidePlace,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        is_timeline(m, t),
        link_target(m, t) is Some,
        found(m, facts.context) is None,
        open_side_post(m, m2, t, facts, place, p, next),
    ensures
        m2.links.contains(Link::Target { from: t, to: link_target(m, t).unwrap() }),
        m2.is_group(link_target(m, t).unwrap()),
        m2.nodes[link_target(m, t).unwrap()].region == m.nodes[link_target(m, t).unwrap()].region,
        target_unique(m2.links) ==> link_target(m2, t) == link_target(m, t),
{
    let g = link_target(m, t).unwrap();
    let l = Link::Target { from: t, to: g };
    assert(m.links.contains(l));
    lemma_place(m, t, g);
    lemma_side_lands(m, t, place);
    m.lemma_panel(t);
    assert(m2.info.dom().contains(t));
    assert(repaired_link(m2, l, None, None, false) == Some(l));
    assert(repaired_links(m2, m.links, None, None, false).contains(l));
    let c = choose|x: NodeId| m2.links.contains(Link::Target { from: t, to: x });
    assert(m2.links.contains(Link::Target { from: t, to: c }));
    if target_unique(m2.links) {
        reveal(target_unique);
    }
}

/// A timeline without a thread place gets one exactly where the view lands in
/// another group than its own, and only in the centre.
proof fn lemma_the_place(
    m: LayoutModel,
    m2: LayoutModel,
    t: PanelId,
    facts: PanelFacts,
    place: SidePlace,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        is_timeline(m, t),
        no_place(m, t),
        found(m, facts.context) is None,
        open_side_post(m, m2, t, facts, place, p, next),
    ensures
        forall|g: NodeId| #[trigger]
            m2.links.contains(Link::Target { from: t, to: g }) <==> m.panel_region(t) is Centre && g
                == m2.info[p].group && g != m.info[t].group,
{
    lemma_side_lands(m, t, place);
    m.lemma_panel(t);
    let h = m2.info[p].group;
    let kept = repaired_links(m2, m.links, None, None, false);
    assert forall|l: Link| #[trigger] kept.contains(l) implies m.links.contains(l) by {
        let l1 = choose|l1: Link|
            m.links.contains(l1) && #[trigger] repaired_link(m2, l1, None, None, false) == Some(l);
        assert(l1 == l);
    }
    assert(link_target(m, t) is None);
}

/// Holding a view keeps the arrangement well formed (LT-1).
proof fn lemma_held_wf(m: LayoutModel, nav: PanelId, p: PanelId)
    requires
        m.wf(),
        can_hold(m, nav, p),
    ensures
        held(m, nav, p).wf(),
        mark_fits(m, p, Some((nav, OpenedAs::Preview))),
{
    let mark = Some((nav, OpenedAs::Preview));
    assert forall|x: PanelId| #[trigger]
        m.info.contains_key(x) && x != p implies m.info[x].opened_by != mark by {
        assert(!is_marked(m, x, nav, OpenedAs::Preview));
    }
    lemma_set_mark_core(m, held(m, nav, p), p, mark);
    lemma_set_mark_rest(m, held(m, nav, p), p, mark);
}

/// A context that no panel shows is not found.
proof fn lemma_none_found(m1: LayoutModel, key: ContextKey)
    requires
        m1.wf(),
        forall|q: PanelId| #[trigger] m1.info.contains_key(q) ==> m1.info[q].facts.context != key,
    ensures
        found(m1, key) is None,
{
    lemma_first_such(m1.mru, holds(m1, key));
    assert forall|g: NodeId| !(#[trigger] holds(m1, key)(g)) by {
        lemma_first_such(m1.tabs(g), shows(m1, key));
    }
    assert forall|x: PanelId| !least_showing(m1, key, x) by {}
}

/// Holding a view opens no context.
proof fn lemma_found_held(m: LayoutModel, nav: PanelId, p: PanelId, facts: PanelFacts)
    requires
        m.wf(),
        can_hold(m, nav, p),
        found(m, facts.context) is None,
    ensures
        found(held(m, nav, p), facts.context) is None,
{
    lemma_found_none(m, facts.context);
    lemma_held_wf(m, nav, p);
    let m1 = held(m, nav, p);
    assert forall|q: PanelId| #[trigger] m1.info.contains_key(q) implies m1.info[q].facts.context
        != facts.context by {
        assert(m.info.contains_key(q));
    }
    lemma_none_found(m1, facts.context);
}

/// The closed list after one panel closed has its entry in front.
proof fn lemma_one_closed(closed: Seq<ClosedPanel>, e: ClosedPanel)
    ensures
        closed_all(closed, seq![e]).len() > 0,
        closed_all(closed, seq![e])[0] == e,
{
    assert(seq![e].drop_last().len() == 0);
    assert(closed_all(closed, seq![e]) == closed_push(closed_all(closed, seq![e].drop_last()), e));
}

/// The view `u` of `t`, in the centre, gives way to `p`, and `t` is as it was.
proof fn lemma_view_after_view(
    m: LayoutModel,
    m2: LayoutModel,
    t: PanelId,
    facts: PanelFacts,
    place: SidePlace,
    u: PanelId,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        m2.wf(),
        is_marked(m, u, t, OpenedAs::Thread),
        u != t,
        m.panel_region(u) is Centre,
        m.info[t].opened_by matches Some((o, k)) ==> k is Preview && o != u,
        found(m, facts.context) is None,
        open_side_post(m, m2, t, facts, place, p, next),
    ensures
        m2.info.dom() == m.info.dom().remove(u).insert(p),
        m2.info[p].group == m.info[u].group,
        p != u,
        !m.info.contains_key(p),
        m2.tabs(m.info[u].group) == m.tabs(m.info[u].group).update(
            m.tabs(m.info[u].group).index_of(u),
            p,
        ),
        m2.tabs(m.info[u].group).index_of(p) == m.tabs(m.info[u].group).index_of(u),
        m2.focused_panel() == p,
        is_marked(m2, p, t, OpenedAs::Thread),
        m2.info[p].facts == facts,
        m2.panel_region(p) is Centre,
        m2.info[t] == m.info[t],
        m2.info.contains_key(t),
        p != t,
        forall|q: PanelId| #[trigger]
            m2.info.contains_key(q) && q != p ==> m.info.contains_key(q) && m2.info[q].facts
                == m.info[q].facts,
{
    lemma_a_view_has_a_timeline(m, u, t);
    lemma_lt62_a_view_takes_the_place_of_the_one_before(m, m2, t, facts, place, u, p, next);
    lemma_own_view(m, t, u, place);
    assert(m2.info.dom().contains(t) && m.info.dom().contains(t));
    assert(m.mark_ok(t)) by {
        reveal(LayoutModel::marks_wf);
    }
    if let Some((o, _)) = m.info[t].opened_by {
        assert(m2.info.dom().contains(o));
    }
    m.lemma_panel(u);
    let g = m.info[u].group;
    m.lemma_node(g);
    m2.lemma_node(g);
    let i = m.tabs(g).index_of(u);
    assert(m.tabs(g)[i] == u);
    assert(m2.tabs(g)[i] == p);
    assert(m2.tabs(g).no_duplicates());
    assert(m2.info[t] == m.info[t]);
    assert forall|q: PanelId| #[trigger]
        m2.info.contains_key(q) && q != p implies m.info.contains_key(q) && m2.info[q].facts
        == m.info[q].facts by {
        assert(m2.info.dom().contains(q));
    }
}

/// The context of the focused panel is in front.
proof fn lemma_focused_in_front(m: LayoutModel)
    requires
        m.wf(),
    ensures
        in_front(m, m.info[m.focused_panel()].facts.context),
{
    assert(m.is_group(m.focus));
}

/// The timeline of [`side_opener`] is live.
proof fn lemma_opener_lives(m: LayoutModel, from: PanelId, nav: Option<PanelId>)
    requires
        m.wf(),
    ensures
        side_opener(m, from, nav) matches Some(t) ==> is_timeline(m, t),
{
    reveal(LayoutModel::marks_wf);
    let pred = fronts_a_timeline(m);
    lemma_first_such(m.mru, pred);
    if m.info.contains_key(from) {
        assert(m.mark_ok(from));
    }
    if let Some(g) = first_such(m.mru, pred) {
        m.lemma_node(g);
        m.lemma_tab(g, m.nodes[g].kind->active as int);
        assert(m.mark_ok(front(m, g)));
    }
}

/// What `open_side` leaves shows the context and has the focus.
proof fn lemma_open_side_shows(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    from: PanelId,
    nav: Option<PanelId>,
    facts: PanelFacts,
    place: SidePlace,
    p: PanelId,
)
    requires
        w.now.wf(),
        open_side_contract(w, w2, from, nav, facts, place, p),
    ensures
        w2.now.info.contains_key(p),
        w2.now.info[p].facts.context == facts.context,
        w2.now.focused_panel() == p,
{
    let t = side_opener(w.now, from, nav).unwrap();
    lemma_side_lands(w.now, t, place);
    if let Some(q) = found(w.now, facts.context) {
        lemma_jumped_to_is(w.now, w2.now, q);
    }
}

/// The refusals of an open for timeline `t`, in literal terms.
proof fn lemma_side_err(
    m: LayoutModel,
    t: PanelId,
    facts: PanelFacts,
    place: SidePlace,
    next: nat,
    e: EditError,
)
    requires
        m.wf(),
        is_timeline(m, t),
        side_err(m, t, facts, place, next, e),
    ensures
        e is Exhausted || e is Full,
        e is Exhausted <==> next == u64::MAX,
        found(m, facts.context) is None,
        e is Full ==> place is Beside && needs_a_group(m, t),
{
    lemma_side_lands(m, t, place);
    m.lemma_panel(t);
    m.lemma_node(m.info[t].group);
    assert forall|u: PanelId|
        is_marked(m, u, t, OpenedAs::Thread) && u != t && m.panel_region(
            u,
        ) is Centre implies side_plan(m, t, place) is Replace by {
        lemma_own_view(m, t, u, place);
    }
}

/// The refusals of `open_side`, in literal terms.
proof fn lemma_open_side_refused(
    m: LayoutModel,
    from: PanelId,
    nav: Option<PanelId>,
    facts: PanelFacts,
    place: SidePlace,
    next: nat,
    e: EditError,
)
    requires
        m.wf(),
        open_side_err(m, from, nav, facts, place, next, e),
    ensures
        e is Stale || e is StartPanel || e is NotNavigation || e is Exhausted || e is Full,
        e is Exhausted ==> next == u64::MAX && found(m, facts.context) is None,
        e is Full ==> place is Beside && needs_a_group(m, side_opener(m, from, nav).unwrap()),
{
    lemma_opener_lives(m, from, nav);
    if m.info.contains_key(from) && facts.role !is Start {
        if let Some(t) = side_opener(m, from, nav) {
            lemma_side_err(m, t, facts, place, next, e);
        }
    }
}

/// What `jump_beside` leaves shows the entry and has the focus.
proof fn lemma_jump_beside_shows(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    back: bool,
    place: SidePlace,
    p: PanelId,
)
    requires
        w.wf(),
        jump_beside_contract(w, w2, back, place, p),
    ensures
        jump_entry(w, back) matches Some(e) && w2.now.info.contains_key(p)
            && w2.now.info[p].facts.context == e.context && w2.now.focused_panel() == p,
{
    let m = w.now;
    let e = jump_entry(w, back).unwrap();
    if let Some(t) = jump_opener(m) {
        lemma_side_lands(m, t, place);
        if let Some(q) = found(m, e.context) {
            lemma_jumped_to_is(m, w2.now, q);
        }
    } else if let Some(q) = found(m, e.context) {
        lemma_jumped_to_is(m, w2.now, q);
    }
}

/// The refusals of `jump_beside`, in literal terms.
proof fn lemma_jump_beside_refused(w: WorkspaceModel, back: bool, place: SidePlace, e: EditError)
    requires
        w.wf(),
        jump_beside_err(w, back, place, e),
        w.next_panel <= u64::MAX,
    ensures
        e is Exhausted || e is Full,
        e is Exhausted <==> w.next_panel == u64::MAX,
        jump_entry(w, back) matches Some(f) && found(w.now, f.context) is None,
        e is Full ==> (jump_opener(w.now) matches Some(t) && needs_a_group(w.now, t)),
{
    let f = jump_entry(w, back).unwrap();
    lemma_opener_lives(w.now, w.now.focused_panel(), None);
    if let Some(t) = jump_opener(w.now) {
        lemma_side_err(w.now, t, f, place, w.next_panel, e);
    }
}

/// A jump that brings a view leaves the jump list and the position it set.
proof fn lemma_jump_beside_keeps_the_list(
    w: WorkspaceModel,
    m2: LayoutModel,
    back: bool,
    t: PanelId,
    place: SidePlace,
    p: PanelId,
)
    requires
        w.wf(),
        jump_entry(w, back) is Some,
        open_side_post(w.now, m2, t, jump_entry(w, back).unwrap(), place, p, w.next_panel),
        is_timeline(w.now, t),
    ensures
        ({
            let at = jump_to(w, back).unwrap();
            let e = w.jumps[at - 1];
            let w2 = jumped(
                w,
                m2,
                at,
                found(w.now, e.context) is None,
                side_closes(w.now, t, e, place),
            );
            w2.jumps == w.jumps && w2.jump_at == at && w2.now == m2
        }),
{
    let e = jump_entry(w, back).unwrap();
    lemma_side_lands(w.now, t, place);
    if let Some(q) = found(w.now, e.context) {
        lemma_jumped_to_is(w.now, m2, q);
    }
}

/// A context is found exactly when a panel shows it (LT-19).
proof fn lemma_found_is_open(m: LayoutModel, key: ContextKey)
    requires
        m.wf(),
    ensures
        found(m, key) is None <==> forall|q: PanelId| #[trigger]
            m.info.contains_key(q) ==> m.info[q].facts.context != key,
{
    if found(m, key) is None {
        lemma_found_none(m, key);
    }
    if forall|q: PanelId| #[trigger] m.info.contains_key(q) ==> m.info[q].facts.context != key {
        lemma_none_found(m, key);
    }
}

} // verus!
