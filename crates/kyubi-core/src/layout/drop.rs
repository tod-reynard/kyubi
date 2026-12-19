// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Drops (docs/verification.md, component 44; D100, D102): where a pointer
//! is over a tab group's panel, and what dropping a panel, a room or a whole
//! tab group there does to the layout. Nothing changes here: the shell asks
//! for a [`DropPlan`] and runs the edits it names. `panel::Drop`, the
//! pointer, `tab_group::MovePanel` and `tab_group::MoveGroup` all ask here,
//! so they cannot differ.
#[cfg(verus_only)]
use super::focus::*;
#[cfg(verus_only)]
use super::model::*;
use super::moves::is_start;
#[cfg(verus_only)]
use super::moves::*;
#[cfg(verus_only)]
use super::open::found;
#[cfg(verus_only)]
use super::ops::last_centre_panel;
use super::relocate::dir_axis_exec;
#[cfg(verus_only)]
use super::relocate::*;
#[cfg(verus_only)]
use super::sidebar::*;
use super::util::{get, index_of_panel};
#[cfg(verus_only)]
use super::*;
use super::{Axis, ContextKey, Dest, Direction, Layout, NodeId, PanelId, Side};
#[cfg(verus_only)]
use vstd::arithmetic::mul::{
    lemma_mul_inequality, lemma_mul_is_commutative, lemma_mul_is_distributive_add_other_way,
    lemma_mul_strict_inequality, lemma_mul_strictly_positive,
};
use vstd::prelude::*;

verus! {

/// Where a pointer is over a tab group's panel.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DropZone {
    /// Further than 26 % from every edge: the drop joins the group.
    Centre,
    /// Near this edge: the drop makes a new group there.
    Edge(Direction),
}

/// What is dragged.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dragged {
    /// A panel, by its tab, its header or its row of the *On screen* list.
    Panel(PanelId),
    /// A room of the navigator, by its context. When a panel shows it, that
    /// panel is what is dragged.
    Context(ContextKey),
    /// A tab group with all its tabs, by the free part of its tab bar.
    Group(NodeId),
}

/// Where it is dropped.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DropAt {
    /// On the panel of this tab group.
    Body(NodeId, DropZone),
    /// On the tab bar of this tab group, before the tab at this index as
    /// the bar is drawn now, the dragged tab included. The number of tabs,
    /// or more, is after the last.
    Tab(NodeId, usize),
}

/// What the shell does with a drop.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DropPlan {
    /// Nothing, and nothing can: the drop would end or enter the
    /// navigator's sidebar, or names something that is not live, or drags
    /// a start panel.
    Refused,
    /// Nothing: what is dragged is there already. It is a panel alone in
    /// its group, or a group dropped on itself.
    Nothing,
    /// [`Layout::activate`] and [`Layout::focus_group`] on this panel where
    /// it is, and [`Layout::pin_preview`] if it is a preview: on a thread's
    /// panel that edit would end the thread mark, which a drop in place
    /// does not.
    Keep(PanelId),
    /// [`Layout::move_panel`], which activates and focuses the panel and
    /// ends its preview.
    Move(PanelId, Dest),
    /// [`Layout::move_group`] of this group to this place, which is always
    /// beside another group. It focuses the group and ends its previews.
    MoveGroup(NodeId, Dest),
    /// [`Layout::join_group`]: the tabs of the first group go into the
    /// second, at this tab index. It focuses that group and ends the
    /// previews of the first.
    JoinGroup(NodeId, NodeId, usize),
    /// No panel shows the context: [`Layout::insert`] one into this group
    /// at this tab index, then focus the group.
    Insert(NodeId, usize),
    /// No panel shows the context: [`Layout::split`] this group for one.
    Split(NodeId, Axis, Side),
}

/// The lesser of two numbers.
pub open spec fn lesser(a: int, b: int) -> int {
    if a <= b {
        a
    } else {
        b
    }
}

/// DP-1. The zone of the point `x`, `y` in a body of `w` by `h`. A point
/// past the body's end counts as on its far edge. The distance to an edge
/// is a share of the body's size in that direction, and the four shares are
/// compared over the common denominator `w * h`, so nothing is rounded. A
/// body without width or height has no edges.
pub closed spec fn spec_drop_zone(x: nat, y: nat, w: nat, h: nat) -> DropZone {
    let px = lesser(x as int, w as int);
    let py = lesser(y as int, h as int);
    let top = py * w;
    let bottom = (h - py) * w;
    let left = px * h;
    let right = (w - px) * h;
    let least = lesser(lesser(top, bottom), lesser(left, right));
    if w == 0 || h == 0 || 100 * least >= 26 * (w * h) {
        DropZone::Centre
    } else if top == least {
        DropZone::Edge(Direction::Up)
    } else if bottom == least {
        DropZone::Edge(Direction::Down)
    } else if left == least {
        DropZone::Edge(Direction::Left)
    } else {
        DropZone::Edge(Direction::Right)
    }
}

/// `near` pixels from an edge, of `size` in that direction, is less than
/// 26 % of the way across.
pub open spec fn within_edge(near: int, size: int) -> bool {
    100 * near < 26 * size
}

/// Where a pointer at `x`, `y` is over the panel of a tab group. `x` and
/// `y` are from the panel's top left corner, and `w` and `h` are its size,
/// all in whole pixels.
///
/// DP-1: the zone is the edge the point is nearest to, the distances taken
/// as shares of the panel's width and height, when that is less than 26 %;
/// and the centre otherwise. Edges at the same distance are taken in the
/// order top, bottom, left, right. A point outside the panel is taken to be
/// on the edge it is past, and a panel without width or height is all
/// centre. DP-11: there is no precondition, and nothing overflows.
pub fn drop_zone(x: u32, y: u32, w: u32, h: u32) -> (r: DropZone)
    ensures
        r == spec_drop_zone(x as nat, y as nat, w as nat, h as nat),
        // The centre is what no edge reaches, told edge by edge in pixels.
        r is Centre <==> (w == 0 || h == 0 || {
            let px = lesser(x as int, w as int);
            let py = lesser(y as int, h as int);
            &&& !within_edge(px, w as int)
            &&& !within_edge(w - px, w as int)
            &&& !within_edge(py, h as int)
            &&& !within_edge(h - py, h as int)
        }),
        // The edge that is named is one the point is near.
        r == DropZone::Edge(Direction::Up) ==> within_edge(y as int, h as int),
        r == DropZone::Edge(Direction::Down) ==> within_edge(h - y, h as int),
        r == DropZone::Edge(Direction::Left) ==> within_edge(x as int, w as int),
        r == DropZone::Edge(Direction::Right) ==> within_edge(w - x, w as int),
{
    if w == 0 || h == 0 {
        return DropZone::Centre;
    }
    let px = if x <= w {
        x
    } else {
        w
    };
    let py = if y <= h {
        y
    } else {
        h
    };
    proof {
        lemma_zone_in_pixels(x as nat, y as nat, w as nat, h as nat);
        lemma_product_fits(py, w);
        lemma_product_fits((h - py) as u32, w);
        lemma_product_fits(px, h);
        lemma_product_fits((w - px) as u32, h);
        lemma_product_fits(w, h);
    }
    let top = u64::from(py) * u64::from(w);
    let bottom = u64::from(h - py) * u64::from(w);
    let left = u64::from(px) * u64::from(h);
    let right = u64::from(w - px) * u64::from(h);
    let size = u64::from(w) * u64::from(h);
    let least = least_of(least_of(top, bottom), least_of(left, right));
    // A hundred times the largest body does not fit a `u64`.
    if 100 * u128::from(least) >= 26 * u128::from(size) {
        DropZone::Centre
    } else if top == least {
        DropZone::Edge(Direction::Up)
    } else if bottom == least {
        DropZone::Edge(Direction::Down)
    } else if left == least {
        DropZone::Edge(Direction::Left)
    } else {
        DropZone::Edge(Direction::Right)
    }
}

/// The lesser of two numbers.
fn least_of(a: u64, b: u64) -> (r: u64)
    ensures
        r as int == lesser(a as int, b as int),
{
    if a <= b {
        a
    } else {
        b
    }
}

/// The product of two `u32` fits a `u64`.
proof fn lemma_product_fits(a: u32, b: u32)
    ensures
        0 <= a * b <= u64::MAX,
{
    assert(0 <= a * b <= u64::MAX) by (nonlinear_arith)
        requires
            0 <= a <= u32::MAX,
            0 <= b <= u32::MAX,
    ;
}

/// A distance is less than 26 % of a size exactly when both, taken `other`
/// times, are.
proof fn lemma_share(near: int, size: int, other: int)
    requires
        other > 0,
    ensures
        100 * (near * other) < 26 * (size * other) <==> within_edge(near, size),
{
    assert(100 * (near * other) == (100 * near) * other) by (nonlinear_arith);
    assert(26 * (size * other) == (26 * size) * other) by (nonlinear_arith);
    if within_edge(near, size) {
        lemma_mul_strict_inequality(100 * near, 26 * size, other);
    } else {
        lemma_mul_inequality(26 * size, 100 * near, other);
    }
}

/// DP-1, edge by edge in pixels: what the contract of [`drop_zone`] says
/// beside its specification.
proof fn lemma_zone_in_pixels(x: nat, y: nat, w: nat, h: nat)
    requires
        w > 0,
        h > 0,
    ensures
        ({
            let r = spec_drop_zone(x, y, w, h);
            let px = lesser(x as int, w as int);
            let py = lesser(y as int, h as int);
            &&& r is Centre <==> {
                &&& !within_edge(px, w as int)
                &&& !within_edge(w - px, w as int)
                &&& !within_edge(py, h as int)
                &&& !within_edge(h - py, h as int)
            }
            &&& r == DropZone::Edge(Direction::Up) ==> within_edge(y as int, h as int)
            &&& r == DropZone::Edge(Direction::Down) ==> within_edge(h - y, h as int)
            &&& r == DropZone::Edge(Direction::Left) ==> within_edge(x as int, w as int)
            &&& r == DropZone::Edge(Direction::Right) ==> within_edge(w - x, w as int)
        }),
{
    let px = lesser(x as int, w as int);
    let py = lesser(y as int, h as int);
    lemma_share(py, h as int, w as int);
    lemma_share(h - py, h as int, w as int);
    lemma_share(px, w as int, h as int);
    lemma_share(w - px, w as int, h as int);
    lemma_mul_is_commutative(w as int, h as int);
}

/// The tab group a drop names.
pub open spec fn drop_group(at: DropAt) -> NodeId {
    match at {
        DropAt::Body(g, _) => g,
        DropAt::Tab(g, _) => g,
    }
}

/// DP-2. The panel a drag moves: the one it names, or the one that shows
/// the room ([`Layout::find`]), if any does. A dragged group moves as one,
/// and is no panel's drag.
pub open spec fn dragged_panel(m: LayoutModel, dragged: Dragged) -> Option<PanelId> {
    match dragged {
        Dragged::Panel(p) => Some(p),
        Dragged::Context(key) => found(m, key),
        Dragged::Group(_) => None,
    }
}

/// The tab index of panel `p` in its group.
pub open spec fn tab_place(m: LayoutModel, p: PanelId) -> int {
    m.tabs(m.info[p].group).index_of(p)
}

/// DP-4. What dropping panel `p` on its own group `g` does.
closed spec fn spec_drop_home(m: LayoutModel, p: PanelId, at: DropAt) -> DropPlan {
    let g = m.info[p].group;
    let len = m.tabs(g).len() as int;
    match at {
        DropAt::Body(_, DropZone::Centre) => DropPlan::Keep(p),
        DropAt::Body(_, DropZone::Edge(dir)) => if len == 1 {
            DropPlan::Nothing
        } else {
            DropPlan::Move(p, Dest::Beside(g, dir))
        },
        DropAt::Tab(_, index) => {
            let place = tab_place(m, p);
            let before = lesser(index as int, len);
            // The panel leaves its place first, which moves every later tab
            // down by one.
            let to = if before > place {
                before - 1
            } else {
                before
            };
            if to == place {
                DropPlan::Keep(p)
            } else {
                DropPlan::Move(p, Dest::Into(g, to as usize))
            }
        },
    }
}

/// DP-5. What dropping panel `p` on the tab group `g`, which does not hold
/// it, does. A start panel has no edges and gives its place up.
closed spec fn spec_drop_away(m: LayoutModel, p: PanelId, g: NodeId, at: DropAt) -> DropPlan {
    let last = m.tabs(g).len() as int;
    match at {
        DropAt::Body(_, DropZone::Edge(dir)) if !replaces_start(m, g) => DropPlan::Move(
            p,
            Dest::Beside(g, dir),
        ),
        DropAt::Tab(_, index) if !replaces_start(m, g) => DropPlan::Move(
            p,
            Dest::Into(g, lesser(index as int, last) as usize),
        ),
        _ => DropPlan::Move(p, Dest::Into(g, last as usize)),
    }
}

/// DP-6. What dropping a room that no panel shows on tab group `g` does:
/// as DP-5, with a new panel.
closed spec fn spec_drop_new(m: LayoutModel, g: NodeId, at: DropAt) -> DropPlan {
    let last = m.tabs(g).len() as int;
    match at {
        DropAt::Body(_, DropZone::Edge(dir)) if !replaces_start(m, g) => DropPlan::Split(
            g,
            dir_axis(dir).0,
            dir_axis(dir).1,
        ),
        DropAt::Tab(_, index) if !replaces_start(m, g) => DropPlan::Insert(
            g,
            lesser(index as int, last) as usize,
        ),
        _ => DropPlan::Insert(g, last as usize),
    }
}

/// DP-3 to DP-5, for a whole tab group. What dropping group `g` on the live
/// tab group `t` does, `t` not being the sidebar: nothing on itself; on an
/// edge of another group, a move beside it; and anywhere else its tabs join
/// that group's, last or before the tab that was named. A group that shows
/// a start panel has no edges and no places.
closed spec fn spec_drop_group(
    m: LayoutModel,
    navigator: ContextKey,
    g: NodeId,
    t: NodeId,
    at: DropAt,
) -> DropPlan {
    let last = m.tabs(t).len() as int;
    if !m.is_group(g) || start_of(m, g) is Some || spec_sidebar(m, navigator) == Some(g) {
        DropPlan::Refused
    } else if g == t {
        DropPlan::Nothing
    } else {
        match at {
            DropAt::Body(_, DropZone::Edge(dir)) if !replaces_start(m, t) => DropPlan::MoveGroup(
                g,
                Dest::Beside(t, dir),
            ),
            DropAt::Tab(_, index) if !replaces_start(m, t) => DropPlan::JoinGroup(
                g,
                t,
                lesser(index as int, last) as usize,
            ),
            _ => DropPlan::JoinGroup(g, t, last as usize),
        }
    }
}

/// DP-2 to DP-6. What a drop does.
pub closed spec fn spec_drop_plan(
    m: LayoutModel,
    navigator: ContextKey,
    dragged: Dragged,
    at: DropAt,
) -> DropPlan {
    let g = drop_group(at);
    let sidebar = spec_sidebar(m, navigator);
    if !m.is_group(g) || sidebar == Some(g) {
        DropPlan::Refused
    } else if let Dragged::Group(h) = dragged {
        spec_drop_group(m, navigator, h, g, at)
    } else {
        match dragged_panel(m, dragged) {
            Some(p) => if !m.info.contains_key(p) || m.info[p].facts.role is Start || sidebar
                == Some(m.info[p].group) {
                DropPlan::Refused
            } else if m.info[p].group == g {
                spec_drop_home(m, p, at)
            } else {
                spec_drop_away(m, p, g, at)
            },
            None => spec_drop_new(m, g, at),
        }
    }
}

/// DP-10. What moving the focused panel in direction `dir` does, when
/// `next` is the neighbouring group on that side: a drop on that group's
/// middle, and with no such group, a drop on that edge of its own.
pub closed spec fn spec_move_plan(
    m: LayoutModel,
    navigator: ContextKey,
    next: Option<NodeId>,
    dir: Direction,
) -> DropPlan {
    let at = match next {
        Some(g) => DropAt::Body(g, DropZone::Centre),
        None => DropAt::Body(m.focus, DropZone::Edge(dir)),
    };
    spec_drop_plan(m, navigator, Dragged::Panel(m.focused_panel()), at)
}

/// DP-10. What moving the focused group in direction `dir` does, when `next`
/// is the neighbouring group on that side: a drop of it on that group's far
/// edge, which is the edge `dir`, so it goes past that group. With no such
/// group it is a drop on itself, which does nothing.
pub closed spec fn spec_move_group_plan(
    m: LayoutModel,
    navigator: ContextKey,
    next: Option<NodeId>,
    dir: Direction,
) -> DropPlan {
    let at = match next {
        Some(t) => DropAt::Body(t, DropZone::Edge(dir)),
        None => DropAt::Body(m.focus, DropZone::Centre),
    };
    spec_drop_plan(m, navigator, Dragged::Group(m.focus), at)
}

/// DP-3, told by regions. A drop is refused exactly when the group it names
/// is not a live tab group, what it drags is a stale or a start panel, or a
/// group that is not live or holds a start panel, or either is in the left
/// dock while that is the navigator's sidebar.
pub open spec fn drop_refused(
    m: LayoutModel,
    navigator: ContextKey,
    dragged: Dragged,
    at: DropAt,
) -> bool {
    let sidebar = spec_sidebar(m, navigator) is Some;
    ||| !m.is_group(drop_group(at))
    ||| sidebar && left_group(m, drop_group(at))
    ||| match dragged_panel(m, dragged) {
        Some(p) => !m.info.contains_key(p) || m.info[p].facts.role is Start || (sidebar
            && left_panel(m, p)),
        None => false,
    }
    ||| dragged matches Dragged::Group(g) && (!m.is_group(g) || m.info[m.tabs(
        g,
    )[0]].facts.role is Start || (sidebar && left_group(m, g)))
}

impl Layout {
    /// What dropping `dragged` at `at` does, for the shell to run. Nothing
    /// changes here. `navigator` is the context key of the navigator's
    /// panel, as for [`Layout::sidebar`].
    ///
    /// - DP-2: a room some panel shows is that panel, so it is moved and
    ///   never opened twice; only a room no panel shows gets a new panel.
    /// - DP-3: refused when the group is not a live tab group, the panel is
    ///   not live or a start panel, or either is the navigator's sidebar's.
    /// - DP-4: on its own group, the middle keeps the panel where it is, an
    ///   edge moves it into a new group there unless it is alone, and a tab
    ///   bar moves it before the tab that was named.
    /// - DP-5: on another group, the middle makes it the last tab, a tab
    ///   bar puts it before the tab that was named, and an edge makes a new
    ///   group there. A group that shows a start panel is all middle.
    /// - DP-6: the same for a new panel.
    /// - DP-3 to DP-5 for a whole group: refused when it is not a live tab
    ///   group, holds a start panel or is the navigator's sidebar; nothing
    ///   on itself, wherever on it; on another group's edge it moves beside
    ///   that group; on its middle or its tab bar its tabs join that
    ///   group's, as DP-5 has it for a panel.
    /// - DP-11: there is no precondition, and nothing panics.
    pub fn drop_plan(&self, navigator: ContextKey, dragged: Dragged, at: DropAt) -> (r: DropPlan)
        ensures
            r == spec_drop_plan(self@.now, navigator, dragged, at),
            // DP-3.
            r is Refused <==> drop_refused(self@.now, navigator, dragged, at),
            // DP-4. Nothing happens only to a panel dropped on an edge of
            // the group it is alone in, and to a group dropped on itself.
            r is Nothing <==> !drop_refused(self@.now, navigator, dragged, at) && ((dragged_panel(
                self@.now,
                dragged,
            ) matches Some(p) && self@.now.tabs(drop_group(at)) == seq![p] && (
            at matches DropAt::Body(_, DropZone::Edge(_)))) || dragged == Dragged::Group(
                drop_group(at),
            )),
            // DP-4. A panel is kept where it is, in the group it is dropped
            // on: on the middle, or on either side of its own tab.
            r matches DropPlan::Keep(p) ==> {
                &&& Some(p) == dragged_panel(self@.now, dragged)
                &&& self@.now.info.contains_key(p)
                &&& self@.now.info[p].group == drop_group(at)
                &&& match at {
                    DropAt::Body(_, zone) => zone is Centre,
                    DropAt::Tab(g, index) => index == tab_place(self@.now, p) || index == tab_place(
                        self@.now,
                        p,
                    ) + 1 || (index >= self@.now.tabs(g).len() && self@.now.tabs(g).last() == p),
                }
            },
            // DP-4, DP-5. What moves is what was dragged, into or beside
            // the group it was dropped on, and beside it only from an edge.
            r matches DropPlan::Move(p, dest) ==> {
                &&& Some(p) == dragged_panel(self@.now, dragged)
                &&& match dest {
                    Dest::Into(g, _) => g == drop_group(at),
                    Dest::Beside(g, dir) => at == DropAt::Body(g, DropZone::Edge(dir)),
                    Dest::Region(_) => false,
                }
            },
            // DP-4, DP-5. A group goes whole, and only a group does. What
            // it does on another group is one of the two edits.
            r is MoveGroup || r is JoinGroup <==> !drop_refused(self@.now, navigator, dragged, at)
                && dragged is Group && dragged != Dragged::Group(drop_group(at)),
            // DP-5. It moves beside the group it was dropped on from an
            // edge, and from nowhere else.
            r matches DropPlan::MoveGroup(g, dest) ==> dragged == Dragged::Group(g) && (
            at matches DropAt::Body(t, DropZone::Edge(dir)) && dest == Dest::Beside(t, dir)),
            // DP-5. Its tabs go before the tab that was named, and after the
            // last for anything else.
            r matches DropPlan::JoinGroup(g, into, index) ==> {
                let len = self@.now.tabs(into).len();
                let start = replaces_start(self@.now, into);
                &&& dragged == Dragged::Group(g)
                &&& into == drop_group(at)
                &&& match at {
                    DropAt::Body(_, DropZone::Centre) => index == len,
                    DropAt::Body(_, DropZone::Edge(_)) => start && index == 1,
                    DropAt::Tab(_, i) => if i < len && !start {
                        index == i
                    } else {
                        index == len
                    },
                }
            },
            // DP-6. A new panel is for a room that no panel shows, and such
            // a room always gets one.
            r is Insert || r is Split <==> !drop_refused(self@.now, navigator, dragged, at) && (
            dragged matches Dragged::Context(key) && forall|q: PanelId| #[trigger]
                self@.now.info.contains_key(q) ==> self@.now.info[q].facts.context != key),
            r matches DropPlan::Insert(g, index) ==> g == drop_group(at) && index <= self@.now.tabs(
                g,
            ).len(),
            r matches DropPlan::Split(g, axis, side) ==> (at matches DropAt::Body(
                t,
                DropZone::Edge(dir),
            ) && t == g && (axis is Horizontal <==> dir is Left || dir is Right) && (side is Before
                <==> dir is Left || dir is Up)),
            // DP-5, DP-6. A start panel has no edges.
            self@.now.is_group(drop_group(at)) && replaces_start(self@.now, drop_group(at)) ==> !(
            r is Split) && !(r matches DropPlan::Move(_, Dest::Beside(_, _))) && !(r is MoveGroup),
    {
        proof {
            use_type_invariant(self);
            lemma_sidebar_by_region(self@.now, navigator);
        }
        let g = match at {
            DropAt::Body(g, _) | DropAt::Tab(g, _) => g,
        };
        let sidebar = self.sidebar(navigator);
        if !self.arena.is_group(g) || is_node(sidebar, g) {
            return DropPlan::Refused;
        }
        let moved = match dragged {
            Dragged::Panel(p) => Some(p),
            Dragged::Context(key) => self.find(key),
            Dragged::Group(h) => {
                proof {
                    // A group that shows a start panel has one tab (WF-10).
                    self@.now.lemma_node(g);
                    self@.now.lemma_tab(g, 0);
                    if replaces_start(self@.now, g) {
                        assert(self@.now.tabs(g).len() == 1);
                    }
                }
                return self.drop_whole_group(navigator, sidebar, h, g, at);
            },
        };
        let Some(p) = moved else {
            return self.drop_new(g, at);
        };
        if !self.arena.has_panel(p) || is_start(self.arena.panel_facts(p).role) || is_node(
            sidebar,
            self.arena.panel_group(p),
        ) {
            return DropPlan::Refused;
        }
        proof {
            lemma_home(self@.now, p);
            self@.now.lemma_node(g);
            if self@.now.info[p].group == g && self@.now.tabs(g).len() == 1 {
                assert(self@.now.tabs(g) =~= seq![p]);
            }
        }
        if self.arena.panel_group(p).same(g) {
            self.drop_home(p, at)
        } else {
            self.drop_away(p, g, at)
        }
    }

    /// DP-4: what dropping panel `p` on its own group does.
    fn drop_home(&self, p: PanelId, at: DropAt) -> (r: DropPlan)
        requires
            self@.now.info.contains_key(p),
        ensures
            r == spec_drop_home(self@.now, p, at),
    {
        proof {
            use_type_invariant(self);
            lemma_home(self@.now, p);
        }
        let g = self.arena.panel_group(p);
        let tabs = self.arena.tabs(g);
        match at {
            DropAt::Body(_, DropZone::Centre) => DropPlan::Keep(p),
            DropAt::Body(_, DropZone::Edge(dir)) => if tabs.len() == 1 {
                DropPlan::Nothing
            } else {
                DropPlan::Move(p, Dest::Beside(g, dir))
            },
            DropAt::Tab(_, index) => {
                let place = if let Some(i) = index_of_panel(&tabs, p) {
                    i
                } else {
                    proof {
                        assert(false);
                    }
                    0
                };
                let before = if index <= tabs.len() {
                    index
                } else {
                    tabs.len()
                };
                // The panel leaves its place first, which moves every later
                // tab down by one.
                let to = if before > place {
                    before - 1
                } else {
                    before
                };
                if to == place {
                    DropPlan::Keep(p)
                } else {
                    DropPlan::Move(p, Dest::Into(g, to))
                }
            },
        }
    }

    /// DP-5: what dropping panel `p` on group `g`, which does not hold it,
    /// does.
    fn drop_away(&self, p: PanelId, g: NodeId, at: DropAt) -> (r: DropPlan)
        requires
            self@.now.is_group(g),
        ensures
            r == spec_drop_away(self@.now, p, g, at),
    {
        match at {
            DropAt::Body(_, DropZone::Edge(dir)) if !self.shows_start(g) => DropPlan::Move(
                p,
                Dest::Beside(g, dir),
            ),
            _ => DropPlan::Move(p, Dest::Into(g, self.drop_index(g, at))),
        }
    }

    /// DP-3 to DP-5 for a whole tab group: what dropping group `h` on the
    /// live group `g` does, `sidebar` being the navigator's sidebar.
    fn drop_whole_group(
        &self,
        _navigator: ContextKey,
        sidebar: Option<NodeId>,
        h: NodeId,
        g: NodeId,
        at: DropAt,
    ) -> (r: DropPlan)
        requires
            self@.now.is_group(g),
            sidebar == spec_sidebar(self@.now, _navigator),
        ensures
            r == spec_drop_group(self@.now, _navigator, h, g, at),
            r matches DropPlan::JoinGroup(x, y, index) ==> {
                let len = self@.now.tabs(g).len();
                let start = replaces_start(self@.now, g);
                &&& x == h
                &&& y == g
                &&& match at {
                    DropAt::Body(_, DropZone::Centre) => index == len,
                    DropAt::Body(_, DropZone::Edge(_)) => start && index == len,
                    DropAt::Tab(_, i) => if i < len && !start {
                        index == i
                    } else {
                        index == len
                    },
                }
            },
    {
        proof {
            use_type_invariant(self);
        }
        if !self.arena.is_group(h) || self.shows_start(h) || is_node(sidebar, h) {
            return DropPlan::Refused;
        }
        if h.same(g) {
            return DropPlan::Nothing;
        }
        match at {
            DropAt::Body(_, DropZone::Edge(dir)) if !self.shows_start(g) => DropPlan::MoveGroup(
                h,
                Dest::Beside(g, dir),
            ),
            _ => DropPlan::JoinGroup(h, g, self.drop_index(g, at)),
        }
    }

    /// DP-6: what dropping a room that no panel shows on group `g` does.
    fn drop_new(&self, g: NodeId, at: DropAt) -> (r: DropPlan)
        requires
            self@.now.is_group(g),
        ensures
            r == spec_drop_new(self@.now, g, at),
    {
        match at {
            DropAt::Body(_, DropZone::Edge(dir)) if !self.shows_start(g) => {
                let (axis, side) = dir_axis_exec(dir);
                DropPlan::Split(g, axis, side)
            },
            _ => DropPlan::Insert(g, self.drop_index(g, at)),
        }
    }

    /// The tab index at which a panel from elsewhere joins group `g`: before
    /// the tab a drop on the bar names, and else after the last.
    fn drop_index(&self, g: NodeId, at: DropAt) -> (r: usize)
        requires
            self@.now.is_group(g),
        ensures
            r as int == match at {
                DropAt::Tab(_, index) if !replaces_start(self@.now, g) => lesser(
                    index as int,
                    self@.now.tabs(g).len() as int,
                ),
                _ => self@.now.tabs(g).len() as int,
            },
    {
        let last = self.arena.tab_count(g);
        match at {
            DropAt::Tab(_, index) if index < last && !self.shows_start(g) => index,
            _ => last,
        }
    }

    /// Whether group `g` shows a start panel.
    fn shows_start(&self, g: NodeId) -> (r: bool)
        requires
            self@.now.is_group(g),
        ensures
            r == replaces_start(self@.now, g),
    {
        proof {
            use_type_invariant(self);
            self@.now.lemma_node(g);
        }
        is_start(self.arena.panel_facts(get(&self.arena.tabs(g), 0)).role)
    }

    /// What `tab_group::MovePanel` does with the focused panel, for the
    /// shell to run. Nothing changes here.
    ///
    /// DP-10: the panel goes to the tab group of its region that
    /// [`Layout::focus_move`] would focus in direction `dir` without
    /// entering docks, as by a drop on that group's middle. Where there is
    /// none it goes into a new group on that edge of its own, and nothing
    /// happens when it is alone in its group. DP-3 refuses a start panel
    /// and the navigator's sidebar. DP-11: there is no precondition, and
    /// nothing panics.
    pub fn move_plan(&self, navigator: ContextKey, dir: Direction) -> (r: DropPlan)
        ensures
            exists|next: Option<NodeId>| #[trigger]
                focus_move_answer(self@.now, dir, false, next) && r == spec_move_plan(
                    self@.now,
                    navigator,
                    next,
                    dir,
                ),
            // DP-3, of the focused panel in its own group.
            r is Refused <==> {
                let p = self@.now.focused_panel();
                self@.now.info[p].facts.role is Start || (spec_sidebar(self@.now, navigator) is Some
                    && left_panel(self@.now, p))
            },
            // The other outcomes, each by what stands on that side.
            match r {
                DropPlan::Refused => true,
                DropPlan::Nothing => no_cand(self@.now, self@.now.focus, dir, false)
                    && self@.now.tabs(self@.now.focus).len() == 1,
                DropPlan::Move(p, Dest::Into(g, index)) => p == self@.now.focused_panel()
                    && is_cand(self@.now, self@.now.focus, dir, g) && index == self@.now.tabs(
                    g,
                ).len(),
                DropPlan::Move(p, Dest::Beside(g, d)) => p == self@.now.focused_panel() && g
                    == self@.now.focus && d == dir && no_cand(
                    self@.now,
                    self@.now.focus,
                    dir,
                    false,
                ) && self@.now.tabs(g).len() >= 2,
                _ => false,
            },
    {
        proof {
            use_type_invariant(self);
        }
        let focus = self.arena.focus();
        let next = self.arena.neighbour(dir, false);
        let at = match next {
            Some(g) => DropAt::Body(g, DropZone::Centre),
            None => DropAt::Body(focus, DropZone::Edge(dir)),
        };
        let p = self.focused_panel();
        proof {
            let m = self@.now;
            m.lemma_node(m.focus);
        }
        let _count = match next {
            Some(g) => self.arena.tab_count(g),
            None => 0,
        };
        self.drop_plan(navigator, Dragged::Panel(p), at)
    }

    /// What `tab_group::MoveGroup` does with the focused group, for the
    /// shell to run. Nothing changes here.
    ///
    /// DP-10: the group goes past the tab group of its region that
    /// [`Layout::focus_move`] would focus in direction `dir` without
    /// entering docks, as by a drop on that group's far edge, which is the
    /// edge `dir`. Where that group shows a start panel, which has no edges,
    /// the tabs take its place. With no group on that side nothing happens.
    /// DP-3 refuses a start panel and the navigator's sidebar. DP-11: there
    /// is no precondition, and nothing panics.
    pub fn move_group_plan(&self, navigator: ContextKey, dir: Direction) -> (r: DropPlan)
        ensures
            exists|next: Option<NodeId>| #[trigger]
                focus_move_answer(self@.now, dir, false, next) && r == spec_move_group_plan(
                    self@.now,
                    navigator,
                    next,
                    dir,
                ),
            // DP-3, of the focused group, whatever stands on that side.
            r is Refused <==> self@.now.info[self@.now.focused_panel()].facts.role is Start || (
            spec_sidebar(self@.now, navigator) is Some && left_group(self@.now, self@.now.focus)),
            // The other outcomes, each by what stands on that side.
            match r {
                DropPlan::Refused => true,
                DropPlan::Nothing => no_cand(self@.now, self@.now.focus, dir, false),
                DropPlan::MoveGroup(g, Dest::Beside(t, d)) => g == self@.now.focus && d == dir
                    && is_cand(self@.now, self@.now.focus, dir, t) && !replaces_start(self@.now, t),
                DropPlan::JoinGroup(g, t, index) => g == self@.now.focus && index == 1 && is_cand(
                    self@.now,
                    self@.now.focus,
                    dir,
                    t,
                ) && replaces_start(self@.now, t),
                _ => false,
            },
    {
        proof {
            use_type_invariant(self);
        }
        let focus = self.arena.focus();
        let next = self.arena.neighbour(dir, false);
        let at = match next {
            Some(t) => DropAt::Body(t, DropZone::Edge(dir)),
            None => DropAt::Body(focus, DropZone::Centre),
        };
        proof {
            let m = self@.now;
            m.lemma_node(m.focus);
            // The focused panel is a start panel exactly when the group's
            // first tab is: a start panel is alone in its group (WF-10).
            m.lemma_tab(m.focus, 0);
            m.lemma_tab(m.focus, m.nodes[m.focus].kind->active as int);
            if let Some(t) = next {
                // The neighbour is in the focused group's region.
                assert(cand_pred(m, m.focus, dir, false)(t));
                assert(is_cand(m, m.focus, dir, t));
            }
        }
        self.drop_plan(navigator, Dragged::Group(focus), at)
    }
}

/// Whether `slot` holds node `n`.
fn is_node(slot: Option<NodeId>, n: NodeId) -> (r: bool)
    ensures
        r == (slot == Some(n)),
{
    match slot {
        Some(s) => s.same(n),
        None => false,
    }
}

/// A panel stands in its group once, at [`tab_place`], and a panel that is
/// no start panel shares its group with none (WF-10).
proof fn lemma_home(m: LayoutModel, p: PanelId)
    requires
        m.wf(),
        m.info.contains_key(p),
    ensures
        m.is_group(m.info[p].group),
        0 <= tab_place(m, p) < m.tabs(m.info[p].group).len(),
        m.tabs(m.info[p].group)[tab_place(m, p)] == p,
        forall|i: int|
            0 <= i < m.tabs(m.info[p].group).len() && #[trigger] m.tabs(m.info[p].group)[i] == p
                ==> i == tab_place(m, p),
        m.info[p].facts.role !is Start ==> !replaces_start(m, m.info[p].group),
{
    let g = m.info[p].group;
    m.lemma_panel(p);
    m.lemma_tab(g, 0);
    let tabs = m.tabs(g);
    let x = choose|x: int| 0 <= x < tabs.len() && tabs[x] == p;
    assert(tabs.index_of(p) == x);
}

/// While the sidebar stands, its group is the left dock's only group and
/// holds the dock's only panel.
proof fn lemma_sidebar_by_region(m: LayoutModel, navigator: ContextKey)
    requires
        m.wf(),
    ensures
        spec_sidebar(m, navigator) matches Some(s) ==> {
            &&& m.is_group(s)
            &&& forall|n: NodeId| #[trigger] left_group(m, n) <==> n == s
            &&& forall|p: PanelId| #[trigger]
                left_panel(m, p) <==> m.info.contains_key(p) && m.info[p].group == s
        },
{
    lemma_sb1_the_left_docks_only_panel(m, navigator);
    if let Some(s) = spec_sidebar(m, navigator) {
        m.lemma_tab(s, 0);
        assert forall|n: NodeId| #[trigger] left_group(m, n) implies n == s by {
            m.lemma_node(n);
            assert(left_panel(m, m.tabs(n)[0]));
        }
    }
}

/// DP-1, in values. In a panel 200 wide and 100 high, 26 % is 52 across and
/// 26 down: at that distance the point is in the centre, and one pixel
/// nearer it is at the edge. The nearer edge wins by share, not by pixels.
/// Corners go to the top and the bottom. A point past an edge is on it, and
/// nothing has edges without a size.
pub proof fn lemma_dp1_the_zone_in_values()
    ensures
        spec_drop_zone(100, 50, 200, 100) == DropZone::Centre,
        // Each edge, at 26 % and one pixel inside it.
        spec_drop_zone(52, 50, 200, 100) == DropZone::Centre,
        spec_drop_zone(51, 50, 200, 100) == DropZone::Edge(Direction::Left),
        spec_drop_zone(148, 50, 200, 100) == DropZone::Centre,
        spec_drop_zone(149, 50, 200, 100) == DropZone::Edge(Direction::Right),
        spec_drop_zone(100, 26, 200, 100) == DropZone::Centre,
        spec_drop_zone(100, 25, 200, 100) == DropZone::Edge(Direction::Up),
        spec_drop_zone(100, 74, 200, 100) == DropZone::Centre,
        spec_drop_zone(100, 75, 200, 100) == DropZone::Edge(Direction::Down),
        // 15 pixels from the left is 7.5 %, and 10 from the top is 10 %.
        spec_drop_zone(15, 10, 200, 100) == DropZone::Edge(Direction::Left),
        // Ties, at the corners and on the diagonals.
        spec_drop_zone(0, 0, 200, 100) == DropZone::Edge(Direction::Up),
        spec_drop_zone(200, 0, 200, 100) == DropZone::Edge(Direction::Up),
        spec_drop_zone(0, 100, 200, 100) == DropZone::Edge(Direction::Down),
        spec_drop_zone(180, 90, 200, 100) == DropZone::Edge(Direction::Down),
        spec_drop_zone(20, 10, 200, 100) == DropZone::Edge(Direction::Up),
        // Outside the panel.
        spec_drop_zone(900, 50, 200, 100) == DropZone::Edge(Direction::Right),
        spec_drop_zone(100, 900, 200, 100) == DropZone::Edge(Direction::Down),
        // No size.
        spec_drop_zone(0, 0, 0, 0) == DropZone::Centre,
        spec_drop_zone(0, 5, 0, 10) == DropZone::Centre,
        spec_drop_zone(5, 0, 10, 0) == DropZone::Centre,
{
}

/// DP-1, as a relation. Turning the panel left to right turns the answer
/// left to right and leaves top, bottom and centre; turning it upside down
/// does the same the other way. So no edge is favoured over the one
/// opposite.
pub proof fn lemma_dp1_opposite_edges_are_alike(x: nat, y: nat, w: nat, h: nat)
    requires
        x <= w,
        y <= h,
    ensures
        spec_drop_zone((w - x) as nat, y, w, h) == (match spec_drop_zone(x, y, w, h) {
            DropZone::Edge(Direction::Left) => DropZone::Edge(Direction::Right),
            DropZone::Edge(Direction::Right) => DropZone::Edge(Direction::Left),
            z => z,
        }),
        spec_drop_zone(x, (h - y) as nat, w, h) == (match spec_drop_zone(x, y, w, h) {
            DropZone::Edge(Direction::Up) => DropZone::Edge(Direction::Down),
            DropZone::Edge(Direction::Down) => DropZone::Edge(Direction::Up),
            z => z,
        }),
{
    let (x, y, w, h) = (x as int, y as int, w as int, h as int);
    if w > 0 && h > 0 {
        lemma_mul_is_distributive_add_other_way(h, x, w - x);
        lemma_mul_is_distributive_add_other_way(w, y, h - y);
        lemma_mul_is_commutative(w, h);
    }
}

/// DP-2. Dragging a room that is open is dragging the panel that shows it,
/// wherever it is dropped.
pub proof fn lemma_dp2_an_open_room_is_dragged_as_its_panel(
    m: LayoutModel,
    navigator: ContextKey,
    key: ContextKey,
    p: PanelId,
    at: DropAt,
)
    requires
        found(m, key) == Some(p),
    ensures
        spec_drop_plan(m, navigator, Dragged::Context(key), at) == spec_drop_plan(
            m,
            navigator,
            Dragged::Panel(p),
            at,
        ),
{
}

/// DP-5. A group of one tab is dragged as that tab's panel is: dropped on
/// any other group, the two drags are refused together, and they go to the
/// same place.
pub proof fn lemma_dp5_a_group_of_one_is_dragged_as_its_panel(
    m: LayoutModel,
    navigator: ContextKey,
    g: NodeId,
    p: PanelId,
    at: DropAt,
)
    requires
        m.wf(),
        m.is_group(g),
        m.tabs(g) == seq![p],
        drop_group(at) != g,
    ensures
        spec_drop_plan(m, navigator, Dragged::Group(g), at) == (match spec_drop_plan(
            m,
            navigator,
            Dragged::Panel(p),
            at,
        ) {
            DropPlan::Move(_, Dest::Into(t, index)) => DropPlan::JoinGroup(g, t, index),
            DropPlan::Move(_, Dest::Beside(t, dir)) => DropPlan::MoveGroup(g, Dest::Beside(t, dir)),
            _ => DropPlan::Refused,
        }),
        spec_drop_plan(m, navigator, Dragged::Group(g), at) is Refused <==> spec_drop_plan(
            m,
            navigator,
            Dragged::Panel(p),
            at,
        ) is Refused,
{
    m.lemma_tab(g, 0);
    assert(m.tabs(g)[0] == p);
}

/// DP-7. Where a tab lands, told by its neighbours and not by indices. When
/// a panel is moved by a drop on a tab bar, and `m2` is the arrangement
/// after the move ([`landed`]), the panel stands right before the tab the
/// pointer was on, and last when the pointer was after the last tab; and
/// the other tabs are in the order they were in. Moving a tab to the right
/// in its own group is the case an index gets wrong by one.
///
/// In a solver of its own (rule 5 of the proof rules in verification.md):
/// on 2026-12-19 it ran out of the default rlimit once LT-57 (D112) was
/// merged beside the restored window, with no line of it changed.
#[verifier::spinoff_prover]
pub proof fn lemma_dp7_a_tab_lands_before_the_one_it_was_dropped_on(
    m: LayoutModel,
    m2: LayoutModel,
    navigator: ContextKey,
    dragged: Dragged,
    g: NodeId,
    index: usize,
    p: PanelId,
    dest: Dest,
    plan: Plan,
)
    requires
        m.wf(),
        !replaces_start(m, g),
        spec_drop_plan(m, navigator, dragged, DropAt::Tab(g, index)) == DropPlan::Move(p, dest),
        plan_meets(m, p, dest, plan),
        landed(m, m2, p, plan),
    ensures
        m2.info[p].group == g,
        ({
            let old = m.tabs(g);
            let new = m2.tabs(g);
            let at = new.index_of(p);
            let others = if m.info[p].group == g {
                old.remove(old.index_of(p))
            } else {
                old
            };
            &&& 0 <= at < new.len()
            &&& new[at] == p
            &&& new.remove(at) == others
            &&& if index < old.len() {
                at + 1 < new.len() && new[at + 1] == old[index as int]
            } else {
                at + 1 == new.len()
            }
        }),
{
    lemma_home(m, p);
    let old = m.tabs(g);
    let new = m2.tabs(g);
    let place = tab_place(m, p);
    let others = if m.info[p].group == g {
        old.remove(place)
    } else {
        old
    };
    let to = dest->Into_1 as int;
    assert forall|i: int| 0 <= i < others.len() implies others[i] != p by {
        if m.info[p].group != g {
            m.lemma_tab(g, i);
        }
    }
    assert(new[to] == p);
}

/// DP-7, for a new panel: [`Layout::insert`] at the index a drop on a tab
/// bar gives puts it right before the tab the pointer was on, and last when
/// the pointer was after the last tab.
pub proof fn lemma_dp7_a_new_tab_lands_before_the_one_it_was_dropped_on(
    m: LayoutModel,
    m2: LayoutModel,
    navigator: ContextKey,
    dragged: Dragged,
    g: NodeId,
    index: usize,
    at: usize,
    p: PanelId,
    facts: PanelFacts,
    next: nat,
)
    requires
        m.wf(),
        !replaces_start(m, g),
        spec_drop_plan(m, navigator, dragged, DropAt::Tab(g, index)) == DropPlan::Insert(g, at),
        insert_post(m, m2, g, at as int, p, facts, next),
    ensures
        m2.tabs(g)[at as int] == p,
        m2.tabs(g).remove(at as int) == m.tabs(g),
        if index < m.tabs(g).len() {
            m2.tabs(g)[at + 1] == m.tabs(g)[index as int]
        } else {
            at + 1 == m2.tabs(g).len()
        },
{
}

/// DP-7, for a drop on the middle of a group that does not hold the panel:
/// it is the last tab, and takes the place of a start panel. A model does not
/// say that a group's tabs can be counted in a `usize`; the arena's `Vec`
/// does.
pub proof fn lemma_dp7_on_the_middle_it_is_the_last_tab(
    m: LayoutModel,
    m2: LayoutModel,
    navigator: ContextKey,
    dragged: Dragged,
    g: NodeId,
    p: PanelId,
    dest: Dest,
    plan: Plan,
)
    requires
        m.wf(),
        m.tabs(g).len() <= usize::MAX,
        spec_drop_plan(m, navigator, dragged, DropAt::Body(g, DropZone::Centre)) == DropPlan::Move(
            p,
            dest,
        ),
        plan_meets(m, p, dest, plan),
        landed(m, m2, p, plan),
    ensures
        m2.info[p].group == g,
        m2.tabs(g) == (if replaces_start(m, g) {
            seq![p]
        } else {
            m.tabs(g).push(p)
        }),
{
}

/// DP-7, for a whole group. When a group's tabs join another by a drop on
/// its tab bar, and `m2` is the arrangement after it, they stand together
/// and in their order, right before the tab the pointer was on, and last
/// when the pointer was after the last tab. Without them the other tabs are
/// as they were.
pub proof fn lemma_dp7_a_groups_tabs_land_before_the_one_they_were_dropped_on(
    m: LayoutModel,
    m2: LayoutModel,
    navigator: ContextKey,
    g: NodeId,
    t: NodeId,
    index: usize,
    to: usize,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
)
    requires
        m.wf(),
        !replaces_start(m, t),
        spec_drop_plan(m, navigator, Dragged::Group(g), DropAt::Tab(t, index))
            == DropPlan::JoinGroup(g, t, to),
        join_group_post(m, m2, g, t, to as int, next, start_key, start),
    ensures
        ({
            let old = m.tabs(t);
            let block = m.tabs(g);
            let new = m2.tabs(t);
            let first = new.index_of(block[0]);
            let end = first + block.len();
            &&& 0 <= first
            &&& end <= new.len()
            &&& new.subrange(first, end) == block
            &&& new.take(first) + new.skip(end) == old
            &&& if index < old.len() {
                end < new.len() && new[end] == old[index as int]
            } else {
                end == new.len()
            }
        }),
{
    let old = m.tabs(t);
    let block = m.tabs(g);
    let new = m2.tabs(t);
    let at = to as int;
    let n = block.len() as int;
    m.lemma_node(g);
    m.lemma_tab(g, 0);
    assert(new == old.take(at) + block + old.skip(at));
    assert(new[at] == block[0]);
    assert forall|i: int| 0 <= i < new.len() && #[trigger] new[i] == block[0] implies i == at by {
        if i < at {
            m.lemma_tab(t, i);
        } else if i >= at + n {
            m.lemma_tab(t, i - n);
        }
    }
    assert(new.index_of(block[0]) == at);
    assert(new.subrange(at, at + n) =~= block);
    assert(new.take(at) + new.skip(at + n) =~= old);
}

/// DP-7, for a whole group dropped on the middle of another: its tabs come
/// after that group's, in their order. Dropped anywhere on a group that
/// shows a start panel, they are its only tabs, and the start panel is gone.
/// The tab that was active in the dragged group is the focused one. As for a
/// panel, the arena's `Vec` gives that the tabs can be counted.
pub proof fn lemma_dp7_on_the_middle_a_groups_tabs_are_the_last(
    m: LayoutModel,
    m2: LayoutModel,
    navigator: ContextKey,
    g: NodeId,
    at: DropAt,
    to: usize,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
)
    requires
        m.wf(),
        m.tabs(drop_group(at)).len() <= usize::MAX,
        replaces_start(m, drop_group(at)) || at == DropAt::Body(drop_group(at), DropZone::Centre),
        spec_drop_plan(m, navigator, Dragged::Group(g), at) == DropPlan::JoinGroup(
            g,
            drop_group(at),
            to,
        ),
        join_group_post(m, m2, g, drop_group(at), to as int, next, start_key, start),
    ensures
        m2.tabs(drop_group(at)) == (if replaces_start(m, drop_group(at)) {
            m.tabs(g)
        } else {
            m.tabs(drop_group(at)) + m.tabs(g)
        }),
        replaces_start(m, drop_group(at)) ==> !m2.info.contains_key(m.tabs(drop_group(at))[0]),
        m2.focus == drop_group(at),
        m2.focused_panel() == m.tabs(g)[m.nodes[g].kind->active as int],
{
    let t = drop_group(at);
    m.lemma_node(g);
    m.lemma_node(t);
    m.lemma_tab(t, 0);
    if fills_centre(m, g) && replaces_start(m, t) {
        m.lemma_root_group_alone(g, t);
    }
    assert(m.tabs(t).take(m.tabs(t).len() as int) + m.tabs(g) + m.tabs(t).skip(
        m.tabs(t).len() as int,
    ) =~= m.tabs(t) + m.tabs(g));
}

/// DP-8. The sidebar is never touched by a drop: the edit a plan names is
/// one [`Layout::sidebar_answer`] lets run. For a move, of a panel or of a
/// group, and for a join, it is asked with the region of the group that was
/// dropped on; an insertion, which it is never asked about, is not into the
/// left dock while that is the sidebar.
pub proof fn lemma_dp8_a_plan_leaves_the_sidebar_alone(
    m: LayoutModel,
    navigator: ContextKey,
    dragged: Dragged,
    at: DropAt,
)
    requires
        m.wf(),
    ensures
        match spec_drop_plan(m, navigator, dragged, at) {
            DropPlan::Refused | DropPlan::Nothing => true,
            DropPlan::Keep(p) => spec_sidebar(m, navigator) is Some ==> !left_panel(m, p),
            DropPlan::Move(p, _) => spec_sidebar_answer(
                m,
                navigator,
                SidebarEdit::MovePanel(p, m.region_of(drop_group(at))),
            ) is Run,
            DropPlan::MoveGroup(g, _) | DropPlan::JoinGroup(g, _, _) => spec_sidebar_answer(
                m,
                navigator,
                SidebarEdit::MoveGroup(g, m.region_of(drop_group(at))),
            ) is Run,
            DropPlan::Insert(g, _) => spec_sidebar(m, navigator) is Some ==> !left_group(m, g),
            DropPlan::Split(g, _, _) => spec_sidebar_answer(
                m,
                navigator,
                SidebarEdit::Split(g),
            ) is Run,
        },
{
    lemma_sidebar_by_region(m, navigator);
    lemma_runs_by_region(m, navigator);
    let g = drop_group(at);
    if let Some(s) = spec_sidebar(m, navigator) {
        assert(left_group(m, g) <==> g == s);
        if let Dragged::Group(h) = dragged {
            assert(left_group(m, h) <==> h == s);
        }
    }
}

/// DP-8, after the edit. Once a group's tabs have joined another by a drop,
/// the sidebar stands in the same group.
pub proof fn lemma_dp8_a_join_keeps_the_sidebar(
    m: LayoutModel,
    m2: LayoutModel,
    navigator: ContextKey,
    g: NodeId,
    at: DropAt,
    into: NodeId,
    index: usize,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
)
    requires
        m.wf(),
        m2.wf(),
        spec_sidebar(m, navigator) is Some,
        spec_drop_plan(m, navigator, Dragged::Group(g), at) == DropPlan::JoinGroup(g, into, index),
        join_group_post(m, m2, g, into, index as int, next, start_key, start),
    ensures
        spec_sidebar(m2, navigator) == spec_sidebar(m, navigator),
{
    lemma_sidebar_by_region(m, navigator);
    let s = spec_sidebar(m, navigator).unwrap();
    assert(left_group(m, s));
    m.lemma_node(s);
    m.lemma_tab(s, 0);
    assert(left_group(m, g) <==> g == s);
    assert(left_group(m, into) <==> into == s);
    m.lemma_node(into);
    m.lemma_tab(into, 0);
    assert(m.info.contains_key(m.tabs(s)[0]) && m2.info.contains_key(m.tabs(s)[0]));
    assert(m.nodes.contains_key(s) && m2.nodes[s] == m.nodes[s]);
    assert(same_root(m, m2, Region::Left));
    lemma_the_sidebar_stands(m, m2, navigator);
}

/// DP-8, after the edit. Once a group has moved beside another by a drop or
/// by a key, the sidebar stands in the same group: the move starts and ends
/// outside the left dock, and the contract of `move_group` leaves every
/// other region as it was (LT-33).
pub proof fn lemma_dp8_a_group_move_keeps_the_sidebar(
    m: LayoutModel,
    m2: LayoutModel,
    navigator: ContextKey,
    g: NodeId,
    at: DropAt,
    dest: Dest,
    plan: Plan,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
)
    requires
        m.wf(),
        m2.wf(),
        spec_sidebar(m, navigator) is Some,
        spec_drop_plan(m, navigator, Dragged::Group(g), at) == DropPlan::MoveGroup(g, dest),
        group_plan_meets(m, g, dest, plan),
        move_group_post(m, m2, g, plan, next, start_key, start),
    ensures
        spec_sidebar(m2, navigator) == spec_sidebar(m, navigator),
{
    lemma_sidebar_by_region(m, navigator);
    let s = spec_sidebar(m, navigator).unwrap();
    let t = drop_group(at);
    assert(left_group(m, s));
    m.lemma_node(s);
    m.lemma_tab(s, 0);
    assert(left_group(m, g) <==> g == s);
    assert(left_group(m, t) <==> t == s);
    assert(m.info.contains_key(m.tabs(s)[0]) && m2.info.contains_key(m.tabs(s)[0]));
    assert(m.nodes.contains_key(s) && m2.nodes[s] == m.nodes[s]);
    assert(same_root(m, m2, Region::Left));
    lemma_the_sidebar_stands(m, m2, navigator);
}

/// DP-9. A plan names live things, so the edit it names is refused only for
/// want of room: never as stale, as no tab group, as a start panel, as one
/// group named twice, as a place inside a group, or as out of range. A drop
/// that makes a panel a tab needs no room: only the centre's last panel,
/// with the counter spent, is refused, and a move of a panel that shares its
/// group never is. The same holds of a group whose tabs join another, for
/// the centre's only group. A move is never one that changes nothing.
/// `facts` are the new panel's, which is no start panel, and `next` is the
/// panel counter.
pub proof fn lemma_dp9_the_edit_is_refused_only_for_want_of_room(
    m: LayoutModel,
    navigator: ContextKey,
    dragged: Dragged,
    at: DropAt,
    facts: PanelFacts,
    next: nat,
    e: EditError,
)
    requires
        m.wf(),
        facts.role !is Start,
    ensures
        match spec_drop_plan(m, navigator, dragged, at) {
            DropPlan::Refused | DropPlan::Nothing => true,
            DropPlan::Keep(p) => m.info.contains_key(p) && m.is_group(m.info[p].group) && 0
                <= tab_place(m, p) < m.tabs(m.info[p].group).len(),
            DropPlan::Move(p, dest) => {
                &&& m.info.contains_key(p)
                &&& move_err(m, p, dest, next, e) ==> match dest {
                    Dest::Into(_, _) => e is Exhausted && next == u64::MAX && last_centre_panel(
                        m,
                        p,
                    ),
                    Dest::Beside(_, _) => e is TooSmall || e is DepthLimit || e is Full || (
                    e is Exhausted && next == u64::MAX && last_centre_panel(m, p)),
                    Dest::Region(_) => false,
                }
                &&& !plan_meets(m, p, dest, Plan::Noop)
            },
            DropPlan::MoveGroup(g, dest) => {
                &&& m.is_group(g)
                &&& move_group_err(m, g, dest, next, e) ==> e is TooSmall || e is DepthLimit
                    || e is Full || (e is Exhausted && next == u64::MAX && fills_centre(m, g))
                &&& !group_plan_meets(m, g, dest, Plan::Noop)
            },
            DropPlan::JoinGroup(g, into, index) => join_group_err(m, g, into, index as int, next, e)
                ==> e is Exhausted && next == u64::MAX && fills_centre(m, g),
            DropPlan::Insert(g, index) => insert_err(m, g, index as int, facts, next, e)
                ==> e is Exhausted,
            DropPlan::Split(g, _, _) => split_err(m, g, facts, next, e) ==> e is Exhausted
                || e is TooSmall || e is DepthLimit || e is Full,
        },
{
    if let Some(p) = dragged_panel(m, dragged) {
        if m.info.contains_key(p) {
            lemma_home(m, p);
        }
    }
}

/// DP-10. Moving the focused panel by key is a drop: with a neighbour `g`
/// on that side, the drop of the focused panel on `g`'s middle, and without
/// one, its drop on that edge of its own group. The neighbour is of the
/// focused group's region, so the move never takes a panel into a dock or
/// out of one.
pub proof fn lemma_dp10_a_move_by_key_is_a_drop(
    m: LayoutModel,
    navigator: ContextKey,
    dir: Direction,
    next: Option<NodeId>,
)
    requires
        m.wf(),
        focus_move_answer(m, dir, false, next),
    ensures
        next matches Some(g) ==> m.region_of(g) == m.region_of(m.focus) && spec_move_plan(
            m,
            navigator,
            next,
            dir,
        ) == spec_drop_plan(
            m,
            navigator,
            Dragged::Panel(m.focused_panel()),
            DropAt::Body(g, DropZone::Centre),
        ),
        next is None ==> spec_move_plan(m, navigator, next, dir) == spec_drop_plan(
            m,
            navigator,
            Dragged::Panel(m.focused_panel()),
            DropAt::Body(m.focus, DropZone::Edge(dir)),
        ),
{
}

/// DP-10. Moving the focused group by key is a drop: with a neighbour `t` on
/// that side, the drop of the group on `t`'s edge `dir`, and without one its
/// drop anywhere on itself. The neighbour is of the group's own region, so
/// the move never takes a group into a dock or out of one.
pub proof fn lemma_dp10_a_group_move_by_key_is_a_drop(
    m: LayoutModel,
    navigator: ContextKey,
    dir: Direction,
    next: Option<NodeId>,
    zone: DropZone,
)
    requires
        m.wf(),
        focus_move_answer(m, dir, false, next),
    ensures
        next matches Some(t) ==> t != m.focus && m.region_of(t) == m.region_of(m.focus)
            && spec_move_group_plan(m, navigator, next, dir) == spec_drop_plan(
            m,
            navigator,
            Dragged::Group(m.focus),
            DropAt::Body(t, DropZone::Edge(dir)),
        ),
        next is None ==> spec_move_group_plan(m, navigator, next, dir) == spec_drop_plan(
            m,
            navigator,
            Dragged::Group(m.focus),
            DropAt::Body(m.focus, zone),
        ),
{
}

} // verus!
