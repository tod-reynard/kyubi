// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! `move`, `move_group` and `join_group` as whole steps on one arrangement
//! (LT-5, LT-14, LT-33, LT-56): a panel, or a tab group's panels as one new
//! group or as tabs of another, leaves its place and arrives at a
//! destination in the same region or another. No panel is lost on the way,
//! and every panel keeps its ID and facts.
use super::arena::Arena;
#[cfg(verus_only)]
use super::frame::*;
#[cfg(verus_only)]
use super::model::*;
use super::moves::is_start;
#[cfg(verus_only)]
use super::moves::*;
#[cfg(verus_only)]
use super::ops::*;
#[cfg(verus_only)]
use super::pick::*;
#[cfg(verus_only)]
use super::repair::*;
#[cfg(verus_only)]
use super::reshape::*;
#[cfg(verus_only)]
use super::tree::*;
use super::util::get;
#[cfg(verus_only)]
use super::util::*;
#[cfg(verus_only)]
use super::*;
use super::{
    Axis, ContextKey, Dest, Direction, EditError, MAX_CHILDREN, MAX_DEPTH, MIN_WEIGHT, NodeId,
    PanelAccounts, PanelFacts, PanelId, PanelRole, Region, Side,
};
use vstd::prelude::*;

verus! {

/// The axis and side of a direction: left and right lie along the
/// horizontal axis, up and down along the vertical one.
pub open spec fn dir_axis(d: Direction) -> (Axis, Side) {
    match d {
        Direction::Left => (Axis::Horizontal, Side::Before),
        Direction::Right => (Axis::Horizontal, Side::After),
        Direction::Up => (Axis::Vertical, Side::Before),
        Direction::Down => (Axis::Vertical, Side::After),
    }
}

/// A plan is one the arrangement can carry out for panel `p`.
pub open spec fn plan_ok(m: LayoutModel, p: PanelId, plan: Plan) -> bool {
    let g1 = m.info[p].group;
    match plan {
        Plan::Noop => true,
        Plan::Into(g2, idx) => m.is_group(g2) && g2 != g1 && idx <= m.tabs(g2).len(),
        Plan::Reorder(idx) => m.tabs(g1).len() >= 2 && idx < m.tabs(g1).len() && m.tabs(
            g1,
        )[idx as int] != p,
        Plan::Beside(g2, _, _) => m.is_group(g2) && !(g2 == g1 && m.tabs(g1).len() == 1),
        Plan::NewDock(d) => d !is Centre && !m.roots.contains_key(d),
    }
}

/// A plan puts the panel where `dest` says (LT-5). Into its own group, a
/// panel stays as it is when the index is the one it has, so also when it
/// is alone there; beside its own group, when it is alone there. Any other
/// is moved.
pub open spec fn plan_meets(m: LayoutModel, p: PanelId, dest: Dest, plan: Plan) -> bool {
    let g1 = m.info[p].group;
    match dest {
        Dest::Into(g2, idx) => plan == (if g2 != g1 {
            Plan::Into(g2, idx)
        } else if idx < m.tabs(g1).len() && m.tabs(g1)[idx as int] == p {
            Plan::Noop
        } else {
            Plan::Reorder(idx)
        }),
        Dest::Beside(g2, dir) => plan == (if g2 == g1 && m.tabs(g1).len() == 1 {
            Plan::Noop
        } else {
            Plan::Beside(g2, dir_axis(dir).0, dir_axis(dir).1)
        }),
        Dest::Region(r) => plan == region_plan(m, p, r) && match plan {
            Plan::Noop => m.nodes[g1].region == r,
            Plan::Into(g2, _) => m.nodes[g2].region == r,
            Plan::Reorder(_) => false,
            Plan::Beside(g2, _, _) => m.nodes[g2].region == r,
            Plan::NewDock(d) => d == r,
        },
    }
}

/// LT-5: the tab group a move into region `r` lands in: the most recent
/// tab group of `r` in the focus history, else the first tab group of the
/// region's tree. `r` has a tree.
pub open spec fn region_group_of(m: LayoutModel, r: Region) -> NodeId {
    match first_such(m.mru, pick_pred(m.nodes, Some(r), None, false)) {
        Some(x) => x,
        None => edge_leaf(m.nodes, m.roots[r], false),
    }
}

/// LT-5: the edge of a centre group nearest dock `from`, as the axis and
/// side of a new group beside it: the left edge for the left dock, the
/// right edge for the right dock and the lower edge for the bottom dock.
pub open spec fn dock_edge(from: Region) -> Option<(Axis, Side)> {
    match from {
        Region::Left => Some((Axis::Horizontal, Side::Before)),
        Region::Right => Some((Axis::Horizontal, Side::After)),
        Region::Bottom => Some((Axis::Vertical, Side::After)),
        Region::Centre => None,
    }
}

/// LT-5, LT-14: what `Dest::Region(r)` means for panel `p`.
///
/// Into a dock with no tree, `p` becomes that dock's single group.
/// Otherwise the destination is [`region_group_of`]. A navigation panel that
/// comes from a dock into the centre goes into a new group beside it, on
/// its edge nearest that dock, when `split`'s rules allow that group
/// ([`split_fits`]). Any other panel, and a navigation panel whose split
/// would fail, becomes the tab after the destination's active tab; when
/// the destination is the group that already holds `p`, nothing moves.
pub open spec fn region_plan(m: LayoutModel, p: PanelId, r: Region) -> Plan {
    let g1 = m.info[p].group;
    let target = region_group_of(m, r);
    let edge = dock_edge(m.nodes[g1].region);
    if !m.roots.contains_key(r) {
        Plan::NewDock(r)
    } else if r is Centre && m.info[p].facts.role is Navigation && edge is Some && split_fits(
        m,
        target,
        edge.unwrap().0,
    ) {
        Plan::Beside(target, edge.unwrap().0, edge.unwrap().1)
    } else if target == g1 {
        Plan::Noop
    } else {
        Plan::Into(target, (m.nodes[target].kind->active + 1) as usize)
    }
}

/// The tab group a move of `p` removes: `p`'s own, when `p` is its only
/// panel and not the centre's last (LT-5).
pub open spec fn vacated(m: LayoutModel, p: PanelId) -> Option<NodeId> {
    if empties_group(m, p) {
        Some(m.info[p].group)
    } else {
        None
    }
}

/// LT-18: where the target links that named the group a move of `p`
/// removes point afterwards ([`heir_target`]).
pub open spec fn vacated_target(m: LayoutModel, p: PanelId) -> Option<NodeId> {
    if empties_group(m, p) {
        heir_target(m, m.info[p].group)
    } else {
        None
    }
}

/// The arrangement whose splits a new group for `p` joins: `p` has left its
/// group, and the group went with it when `p` was its only panel (LT-5,
/// [`vacated`]). Only the nodes matter here, so `p`'s own record stays.
pub open spec fn without_vacated(m: LayoutModel, p: PanelId) -> LayoutModel {
    match vacated(m, p) {
        Some(g1) => LayoutModel { nodes: nodes_after_removal(m, g1), ..m },
        None => m,
    }
}

/// Why `move(p, dest)` was refused, `next` being the panel counter: a panel
/// that is not live, a start panel, a destination group that is not live or
/// not a tab group, or a tab index past the end (within `p`'s own group the
/// last index is the last tab's). A move that names none of these is
/// refused only for want of room, and never when `p` is there already:
///
/// - `Exhausted`, and nothing else, when `p` is the centre's last panel and
///   the counter cannot give the start panel that takes its place;
/// - beside a group, what [`beside_err`] says of the splits after `p` has
///   left;
/// - into a region, `Full` when the panel gets a group of its own there. A
///   navigation panel whose split would fail becomes a tab instead.
///
/// So a move to a tab index of a live group is refused for no other want of
/// room than the first.
pub open spec fn move_err(m: LayoutModel, p: PanelId, dest: Dest, next: nat, e: EditError) -> bool {
    let spent = next == u64::MAX && last_centre_panel(m, p);
    if !m.info.contains_key(p) {
        e is Stale
    } else if m.info[p].facts.role is Start {
        e is StartPanel
    } else {
        match dest {
            Dest::Into(g, idx) => if !m.is_group(g) {
                group_err(m, g, e)
            } else if idx > m.tabs(g).len() || (g == m.info[p].group && idx == m.tabs(g).len()) {
                e is OutOfRange
            } else {
                !plan_meets(m, p, dest, Plan::Noop) && spent && e is Exhausted
            },
            Dest::Beside(g, dir) => if !m.is_group(g) {
                group_err(m, g, e)
            } else {
                !plan_meets(m, p, dest, Plan::Noop) && if spent {
                    e is Exhausted
                } else {
                    beside_err(without_vacated(m, p), g, dir_axis(dir).0, e)
                }
            },
            Dest::Region(r) => !plan_meets(m, p, dest, Plan::Noop) && if spent {
                e is Exhausted
            } else {
                e is Full && (region_plan(m, p, r) is Beside || region_plan(m, p, r) is NewDock)
            },
        }
    }
}

/// LT-5 (L1-2): a plan that gives `p` a group of its own beside another is
/// one that `split`'s rules allow on the splits as they are once `p` has
/// left ([`without_vacated`]). Where they do not, [`move_err`] refuses the
/// move as too small or too deep, so a move succeeds beside a group only
/// where the split fits. Every other plan needs no room in the splits.
pub open spec fn beside_fits(m: LayoutModel, p: PanelId, plan: Plan) -> bool {
    match plan {
        Plan::Beside(g2, axis, _) => split_fits(without_vacated(m, p), g2, axis),
        _ => true,
    }
}

/// The moved panel `p` is where the plan put it (LT-5, LT-14): at the tab
/// index the plan names in the group it names, where it takes the place of
/// a start panel; alone in a new group on the named side of the group the
/// plan names; or alone in the dock the plan names, which is shown.
pub open spec fn landed(m: LayoutModel, m2: LayoutModel, p: PanelId, plan: Plan) -> bool {
    let h = m2.info[p].group;
    match plan {
        Plan::Noop => true,
        Plan::Into(g2, idx) => h == g2 && m2.nodes[h].region == m.nodes[g2].region && m2.tabs(g2)
            == (if replaces_start(m, g2) {
            seq![p]
        } else {
            m.tabs(g2).insert(idx as int, p)
        }),
        Plan::Reorder(idx) => h == m.info[p].group && m2.nodes[h].region == m.nodes[h].region
            && m2.tabs(h) == m.tabs(h).remove(m.tabs(h).index_of(p)).insert(idx as int, p),
        Plan::Beside(g2, axis, side) => h != g2 && m2.is_group(g2) && m2.tabs(h) == seq![p]
            && m2.nodes[h].region == m.nodes[g2].region && m2.nodes[h].parent is Some
            && m2.nodes[h].parent == m2.nodes[g2].parent && placed_beside(m2, g2, h, axis, side),
        Plan::NewDock(d) => m2.tabs(h) == seq![p] && m2.nodes[h].region == d
            && m2.roots.contains_key(d) && m2.roots[d] == h && m2.dock_visibility[d] !is Hidden,
    }
}

/// What `move(p, dest)` does when it changes anything (LT-5, LT-14,
/// LT-18).
///
/// `p` keeps its ID and facts, loses its mark, and is in the destination's
/// group and region, which is focused, as its active tab. Every other
/// panel that remains keeps its facts and its group. The panel set is
/// unchanged, except that one fresh start panel joins it when the move
/// emptied the centre, and a start panel that `p` joined in its group is
/// gone (WF-10). The links are repaired: a target link that named the group
/// the move removed names [`vacated_target`], and a link that is no longer
/// sound, such as one from `p` to the group it joined, is cleared (LT-28).
/// A dock the move emptied has no tree and is hidden (LT-23). Every other
/// panel keeps its mark, the one focus leaves and the one it passes by
/// alike (LT-20, D99).
///
/// The trees are those `close` leaves when `p` goes ([`nodes_without`]),
/// with `p` put where the plan says ([`arrived`]), and nothing else in them
/// changes: not another group's tabs, active tab or collapsed flag, nor a
/// weight that the removal and the new group do not name (L1-3, L1-9).
/// Focus history, zoom and docks are what [`rest_arrived`] says.
pub open spec fn move_post(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    plan: Plan,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
) -> bool {
    let g1 = m.info[p].group;
    let h = m2.info[p].group;
    &&& (start is Some <==> last_centre_panel(m, p))
    &&& m2.info.contains_key(p)
    &&& m2.info[p].facts == m.info[p].facts
    &&& m2.info[p].opened_by is None
    &&& m2.is_group(h)
    &&& m2.tabs(h).contains(p)
    &&& landed(m, m2, p, plan)
    &&& facts_stay(m, m2)
    &&& forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && m2.info.contains_key(q) && q != p ==> m2.info[q].group
            == m.info[q].group && m2.info[q].opened_by == m.info[q].opened_by
    &&& forall|q: PanelId| #[trigger]
        m2.info.contains_key(q) ==> m.info.contains_key(q) || Some(q) == start
    &&& forall|q: PanelId| #[trigger]
        m.info.contains_key(q) ==> m2.info.contains_key(q) || (m.info[q].facts.role is Start
            && m.info[q].group == h)
    &&& (start matches Some(s) ==> s.spec_raw() == next && !m.info.contains_key(s)
        && m2.info.contains_key(s) && m2.info[s].facts == start_facts(start_key) && m2.info[s].group
        == g1 && m2.info[s].opened_by is None)
    &&& arrived(over(m, nodes_without(m, p, start)), m2, p, plan, g1, h)
    &&& rest_arrived(m, m2)
    &&& m2.focus == h
    &&& m2.dock_size == m.dock_size
    &&& m2.tabs(h)[m2.nodes[h].kind->active as int] == p
    &&& m2.links == repaired_links(m2, m.links, vacated(m, p), vacated_target(m, p), false)
    &&& (vacated(m, p) is Some && m.nodes[g1].parent is None ==> !m2.roots.contains_key(
        m.nodes[g1].region,
    ) && m2.dock_visibility[m.nodes[g1].region] is Hidden)
}

/// `m1` is `m` with panel `p` taken out of its group (LT-5): by itself
/// when the group holds other panels, with a fresh start panel in its
/// place when it was the centre's last panel, and with its group
/// otherwise. No other panel changes.
pub open spec fn taken_out(
    m: LayoutModel,
    m1: LayoutModel,
    p: PanelId,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
    removed: Option<NodeId>,
) -> bool {
    let g1 = m.info[p].group;
    &&& (start is Some <==> last_centre_panel(m, p))
    &&& (start matches Some(s) ==> s.spec_raw() == next && !m.info.contains_key(s)
        && m1.info.contains_key(s) && m1.info[s].facts == start_facts(start_key) && m1.info[s].group
        == g1 && m1.info[s].opened_by is None)
    &&& m1.nodes == nodes_without(m, p, start)
    &&& m1.zoomed == m.zoomed
    &&& !m1.info.contains_key(p)
    &&& forall|x: PanelId| #[trigger]
        m1.info.contains_key(x) ==> (m.info.contains_key(x) && m1.info[x] == m.info[x]) || Some(x)
            == start
    &&& forall|x: PanelId| #[trigger] m.info.contains_key(x) && x != p ==> m1.info.contains_key(x)
    &&& removed == (if empties_group(m, p) {
        Some(g1)
    } else {
        None
    })
    &&& forall|x: NodeId| #[trigger]
        m.is_group(x) && Some(x) != removed ==> m1.is_group(x) && m1.nodes[x].region
            == m.nodes[x].region && (x != g1 ==> m1.tabs(x) == m.tabs(x))
    &&& if removed is Some {
        m1.nodes == nodes_after_removal(m, g1)
    } else {
        &&& m1.nodes == m.nodes.insert(g1, m1.nodes[g1])
        &&& m1.nodes[g1].parent == m.nodes[g1].parent
        &&& m1.nodes[g1].depth == m.nodes[g1].depth
    }
    &&& (removed is None && start is None ==> m1.tabs(g1) == m.tabs(g1).remove(
        m.tabs(g1).index_of(p),
    ))
    &&& forall|d: Region| !m.roots.contains_key(d) ==> !(#[trigger] m1.roots.contains_key(d))
    &&& m1.dock_size == m.dock_size
    &&& m1.mru == m.mru
    &&& m1.links == m.links
    &&& same_outside(m, m1, m.nodes[g1].region)
    &&& m1.dock_visibility == (if removed is Some && m.nodes[g1].parent is None {
        m.dock_visibility.insert(m.nodes[g1].region, Visibility::Hidden)
    } else {
        m.dock_visibility
    })
    &&& (removed is Some && m.nodes[g1].parent is None ==> !m1.roots.contains_key(
        m.nodes[g1].region,
    ))
}

/// The plan can be carried out in `m1`, where the panel has already left
/// its group `g1`.
pub open spec fn plan_now(m1: LayoutModel, plan: Plan, g1: NodeId) -> bool {
    match plan {
        Plan::Noop => false,
        Plan::Into(g2, idx) => m1.is_group(g2) && idx <= m1.tabs(g2).len(),
        Plan::Reorder(idx) => m1.is_group(g1) && idx <= m1.tabs(g1).len() && m1.info[m1.tabs(
            g1,
        )[0]].facts.role !is Start,
        Plan::Beside(g2, _, _) => m1.is_group(g2),
        Plan::NewDock(d) => d !is Centre && !m1.roots.contains_key(d),
    }
}

/// `m2` is `m1` with the absent panel `p` put where the plan says, in tab
/// group `q`. A start panel that `p` joins in its group goes (WF-10); no
/// other panel changes.
pub open spec fn put_in_post(
    m1: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    facts: PanelFacts,
    plan: Plan,
    g1: NodeId,
    q: NodeId,
) -> bool {
    &&& m2.info.contains_key(p)
    &&& m2.info[p] == (PanelInfoModel { facts, opened_by: None, group: q })
    &&& m2.is_group(q)
    &&& m2.tabs(q).contains(p)
    &&& forall|x: PanelId| #[trigger]
        m2.info.contains_key(x) && x != p ==> m1.info.contains_key(x) && m2.info[x] == m1.info[x]
    &&& forall|x: PanelId| #[trigger]
        m1.info.contains_key(x) ==> m2.info.contains_key(x) || (m1.info[x].facts.role is Start
            && m1.info[x].group == q)
    &&& match plan {
        Plan::Noop => true,
        Plan::Into(g2, idx) => q == g2 && m2.nodes[q].region == m1.nodes[q].region && m2.tabs(q)
            == (if m1.info[m1.tabs(g2)[0]].facts.role is Start {
            seq![p]
        } else {
            m1.tabs(g2).insert(idx as int, p)
        }),
        Plan::Reorder(idx) => q == g1 && m2.nodes[q].region == m1.nodes[q].region && m2.tabs(q)
            == m1.tabs(g1).insert(idx as int, p),
        Plan::Beside(g2, axis, side) => !m1.nodes.contains_key(q) && m2.is_group(g2) && m2.tabs(q)
            == seq![p] && m2.nodes[q].region == m1.nodes[g2].region && m2.nodes[q].parent is Some
            && m2.nodes[q].parent == m2.nodes[g2].parent && placed_beside(m2, g2, q, axis, side),
        Plan::NewDock(d) => !m1.nodes.contains_key(q) && m2.tabs(q) == seq![p] && m2.nodes[q].region
            == d && m2.roots.contains_key(d) && m2.roots[d] == q,
    }
    &&& arrived(m1, m2, p, plan, g1, q)
    &&& m2.zoomed == m1.zoomed
    &&& m2.dock_size == m1.dock_size
    &&& m2.mru == m1.mru
    &&& m2.links == m1.links
    &&& m2.tabs(q)[m2.nodes[q].kind->active as int] == p
    &&& m2.dock_visibility == m1.dock_visibility
    &&& forall|d: Region| #[trigger]
        m2.roots.contains_key(d) ==> m1.roots.contains_key(d) || plan == Plan::NewDock(d)
}

/// Where a moved group goes, once the destination is resolved.
pub open spec fn group_plan_ok(m: LayoutModel, g: NodeId, plan: Plan) -> bool {
    match plan {
        Plan::Noop => true,
        Plan::Beside(t, _, _) => m.is_group(t) && t != g,
        Plan::NewDock(d) => d !is Centre && !m.roots.contains_key(d),
        _ => false,
    }
}

/// `g` is the centre's only tab group, so that taking its panels away
/// leaves a fresh start panel in it (D29).
pub open spec fn fills_centre(m: LayoutModel, g: NodeId) -> bool {
    m.nodes[g].parent is None && m.nodes[g].region is Centre
}

/// LT-33: what `Dest::Region(r)` means for tab group `g`. In its own region
/// it stays. A dock with no tree gets it as its single group. Otherwise it
/// goes after [`region_group_of`]: below it in a side dock, which stacks its
/// groups, and to the right of it in the centre and the bottom dock.
pub open spec fn group_region_plan(m: LayoutModel, g: NodeId, r: Region) -> Plan {
    if m.nodes[g].region == r {
        Plan::Noop
    } else if !m.roots.contains_key(r) {
        Plan::NewDock(r)
    } else if r is Left || r is Right {
        Plan::Beside(region_group_of(m, r), Axis::Vertical, Side::After)
    } else {
        Plan::Beside(region_group_of(m, r), Axis::Horizontal, Side::After)
    }
}

/// LT-33: a plan puts tab group `g` where `dest` says. Beside itself it
/// stays as it is, and beside any other group it moves, also when it stands
/// there already. There is no plan inside a group: that is `join_group`.
pub open spec fn group_plan_meets(m: LayoutModel, g: NodeId, dest: Dest, plan: Plan) -> bool {
    match dest {
        Dest::Into(_, _) => false,
        Dest::Beside(t, dir) => plan == (if t == g {
            Plan::Noop
        } else {
            Plan::Beside(t, dir_axis(dir).0, dir_axis(dir).1)
        }),
        Dest::Region(r) => plan == group_region_plan(m, g, r),
    }
}

/// The arrangement whose splits a moved group joins: `g` has left, and its
/// weight went to a sibling (LT-4). Only the nodes matter here, so the
/// records of its panels stay.
pub open spec fn without_group(m: LayoutModel, g: NodeId) -> LayoutModel {
    LayoutModel { nodes: nodes_after_removal(m, g), ..m }
}

/// Why `move_group(g, dest)` was refused, `next` being the panel counter: a
/// group that is not a live tab group or holds the start panel, a
/// destination inside a group, or one beside what is not a live tab group.
/// A move that names none of these is refused only for want of room, and
/// never when the group stays where it is:
///
/// - `Exhausted`, and nothing else, when `g` is the centre's only group and
///   the counter cannot give the start panel that takes its place;
/// - beside a group, what [`beside_err`] says of the splits after `g` has
///   left;
/// - as the single group of a dock, `Full`.
///
/// `Full` is the arena's capacity, which the model does not hold: that a
/// move is refused for it only when the arena is full is not said, as for
/// `split` and `move`.
pub open spec fn move_group_err(
    m: LayoutModel,
    g: NodeId,
    dest: Dest,
    next: nat,
    e: EditError,
) -> bool {
    let spent = next == u64::MAX && fills_centre(m, g);
    if !m.is_group(g) {
        group_err(m, g, e)
    } else if start_of(m, g) is Some {
        e is StartPanel
    } else {
        match dest {
            Dest::Into(_, _) => e is Incompatible,
            Dest::Beside(t, dir) => if !m.is_group(t) {
                group_err(m, t, e)
            } else {
                t != g && if spent {
                    e is Exhausted
                } else {
                    beside_err(without_group(m, g), t, dir_axis(dir).0, e)
                }
            },
            Dest::Region(r) => match group_region_plan(m, g, r) {
                Plan::Noop => false,
                Plan::Beside(t, axis, _) => if spent {
                    e is Exhausted
                } else {
                    beside_err(without_group(m, g), t, axis, e)
                },
                _ => if spent {
                    e is Exhausted
                } else {
                    e is Full
                },
            },
        }
    }
}

/// What `move_group(g, dest)` does when it changes anything (LT-33).
///
/// `g`'s panels are, in order and with the same active tab, the panels of
/// one new tab group `h` at the destination, which is focused; beside a
/// group, `h` stands on the side the plan names ([`placed_beside`]). Every panel
/// keeps its ID and facts; the panel set is unchanged, except that one
/// fresh start panel takes `g`'s place when `g` was the centre's only
/// group. The panels that move lose their marks, and no other mark changes
/// (LT-20, LT-30). The target links that named `g` name `h`.
///
/// `g` goes as `close` removes a group (LT-4), or stays with that start
/// panel. Beside a group, `h` is there by `split`'s rules in the splits
/// `g` leaves ([`without_group`]), with the weights those rules give
/// ([`grown_beside`], L1-9), and no split but the one that takes `h`
/// changes further; in a dock of its own, no node does. Every other group
/// keeps its tabs, its active tab and its region. A region that `g` was not
/// in and `h` is not in is as it was (LT-15). A dock that `g` left empty
/// has no tree and is hidden (LT-23), a hidden dock that gets `h` is shown,
/// and the other docks are shown as they were. Nothing is zoomed, and `h`
/// is put before the focus history.
pub open spec fn move_group_post(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    plan: Plan,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
) -> bool {
    let h = m2.focus;
    let left = without_group(m, g);
    let from = m.nodes[g].region;
    let empties_dock = m.nodes[g].parent is None && from !is Centre;
    // The new group and its place.
    &&& m2.is_group(h)
    &&& !m.nodes.contains_key(h)
    &&& m2.tabs(h) == m.tabs(g)
    &&& m2.nodes[h].kind->active == m.nodes[g].kind->active
    &&& !m2.is_collapsed(h)
    &&& match plan {
        Plan::Beside(t, axis, side) => m2.nodes[h].region == m.nodes[t].region
            && m2.nodes[h].parent is Some && m2.nodes[h].parent == m2.nodes[t].parent
            && placed_beside(m2, t, h, axis, side) && split_fits(left, t, axis) && beside_frame(
            left,
            m2,
            t,
        ) && grown_beside(
            over(m, nodes_left(m, g, start)),
            m2,
            t,
            h,
            axis,
            side,
            KindModel::TabGroup {
                panels: m.tabs(g),
                active: m.nodes[g].kind->active,
                collapsed: false,
            },
        ),
        Plan::NewDock(d) => m2.nodes[h].region == d && m2.roots.contains_key(d) && m2.roots[d] == h
            && m2.nodes.remove(h) == nodes_left(m, g, start),
        _ => true,
    }
    // What the move leaves: of the group, of the other groups, of the
    // regions it does not touch, and of the docks.
    &&& match start {
        Some(s) => m2.is_group(g) && m2.tabs(g) == seq![s],
        None => !m2.nodes.contains_key(g),
    }
    &&& forall|x: NodeId| #[trigger]
        left.is_group(x) ==> m2.is_group(x) && m2.nodes[x].kind == left.nodes[x].kind
    &&& forall|x: NodeId| #[trigger]
        m.is_group(x) && x != g ==> m2.is_group(x) && m2.tabs(x) == m.tabs(x)
            && m2.nodes[x].kind->active == m.nodes[x].kind->active && m2.nodes[x].region
            == m.nodes[x].region
    &&& forall|n: NodeId| #[trigger]
        m.nodes.contains_key(n) && m.nodes[n].region != from && m.nodes[n].region
            != m2.nodes[h].region ==> m2.nodes.contains_key(n) && m2.nodes[n] == m.nodes[n]
    &&& forall|d: Region| d != from && d != m2.nodes[h].region ==> #[trigger] same_root(m, m2, d)
    &&& m2.roots.contains_key(from) <==> !empties_dock
    &&& m2.dock_visibility == show_dock(
        if empties_dock {
            m.dock_visibility.insert(from, Visibility::Hidden)
        } else {
            m.dock_visibility
        },
        m2.nodes[h].region,
    )
    &&& m2.dock_size == m.dock_size
    // The panels.
    &&& forall|q: PanelId| #[trigger]
        m.info.contains_key(q) ==> m2.info.contains_key(q) && m2.info[q].facts == m.info[q].facts
            && m2.info[q].group == (if m.info[q].group == g {
            h
        } else {
            m.info[q].group
        }) && m2.info[q].opened_by == (if m.info[q].group == g {
            None
        } else {
            m.info[q].opened_by
        })
    &&& forall|q: PanelId| #[trigger]
        m2.info.contains_key(q) ==> m.info.contains_key(q) || Some(q) == start
    &&& (start is Some <==> m.nodes[g].parent is None && m.nodes[g].region is Centre)
    &&& (start matches Some(s) ==> s.spec_raw() == next && !m.info.contains_key(s)
        && m2.info.contains_key(s) && m2.info[s] == (PanelInfoModel {
        facts: start_facts(start_key),
        opened_by: None,
        group: g,
    }))
    // The rest.
    &&& m2.links == repaired_links(m2, m.links, Some(g), Some(h), false)
    &&& m2.zoomed is None
    &&& m2.mru == seq![h] + keep(m.mru, live_other(m2.nodes, h))
}

/// The tabs of `into` after `join_group(g, into, index)` (LT-56): `g`'s
/// tabs, in order, before the tab that was at `index`, and last when
/// `index` is the number of tabs. A start panel in `into` gives its place
/// up (WF-10).
pub open spec fn joined_tabs(m: LayoutModel, g: NodeId, into: NodeId, index: int) -> Seq<PanelId> {
    if replaces_start(m, into) {
        m.tabs(g)
    } else {
        m.tabs(into).take(index) + m.tabs(g) + m.tabs(into).skip(index)
    }
}

/// The index in [`joined_tabs`] of the tab that was active in `g`.
pub open spec fn joined_active(m: LayoutModel, g: NodeId, into: NodeId, index: int) -> nat {
    if replaces_start(m, into) {
        m.nodes[g].kind->active
    } else {
        index as nat + m.nodes[g].kind->active
    }
}

/// The panel set after `join_group(g, into, index)`: the same, less a start
/// panel that `into` showed, and with the start panel that was made.
pub open spec fn joined_panels(m: LayoutModel, into: NodeId, start: Option<PanelId>) -> ISet<
    PanelId,
> {
    let kept = match start_of(m, into) {
        Some(s) => m.info.dom().remove(s),
        None => m.info.dom(),
    };
    match start {
        Some(s) => kept.insert(s),
        None => kept,
    }
}

/// The nodes once the panels of tab group `g` have left (LT-56): `g` is
/// removed as `close` removes a group, or stays with the fresh start panel
/// `start`.
pub open spec fn nodes_left(m: LayoutModel, g: NodeId, start: Option<PanelId>) -> IMap<
    NodeId,
    NodeModel,
> {
    match start {
        Some(s) => m.nodes.insert(g, NodeModel { kind: tabs_of_one(s), ..m.nodes[g] }),
        None => nodes_after_removal(m, g),
    }
}

/// What `join_group(g, into, index)` does (LT-56).
///
/// `g`'s panels are tabs of `into` ([`joined_tabs`]), where the one that was
/// active in `g` is active, and `into` is focused. They keep their IDs and
/// facts and lose their marks. `g` goes as `close` removes a group, and when
/// it was the centre's only group a fresh start panel is left in it. The
/// panel set is otherwise unchanged, but for a start panel that `into`
/// showed, which is gone (WF-10). Every other panel keeps its record, and
/// every other group its tabs, its active tab and its region. A region that
/// held neither group is as it was. The target links that named `g` name
/// `into`, and a link that is no longer sound is cleared (LT-18, LT-28). A
/// dock that `g` left empty has no tree and is hidden (LT-23), and a hidden
/// dock that holds `into` is shown.
pub open spec fn join_group_post(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    into: NodeId,
    index: int,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
) -> bool {
    let left = nodes_left(m, g, start);
    let from = m.nodes[g].region;
    let empties_dock = m.nodes[g].parent is None && from !is Centre;
    // The trees, whole.
    &&& m2.nodes == left.insert(
        into,
        NodeModel {
            kind: KindModel::TabGroup {
                panels: joined_tabs(m, g, into, index),
                active: joined_active(m, g, into, index),
                collapsed: left[into].kind->collapsed,
            },
            ..left[into]
        },
    )
    &&& m2.roots.contains_key(from) <==> !empties_dock
    &&& forall|d: Region|
        d != from ==> #[trigger] same_root(
            m,
            m2,
            d,
        )
    // The same again, by groups.
    &&& m2.is_group(into)
    &&& m2.nodes[into].region == m.nodes[into].region
    &&& m2.focused_panel() == m.tabs(g)[m.nodes[g].kind->active as int]
    &&& match start {
        Some(s) => m2.is_group(g) && m2.tabs(g) == seq![s],
        None => !m2.nodes.contains_key(g),
    }
    &&& forall|x: NodeId| #[trigger]
        m.is_group(x) && x != g && x != into ==> m2.is_group(x) && m2.tabs(x) == m.tabs(x)
            && m2.nodes[x].kind->active == m.nodes[x].kind->active && m2.nodes[x].region
            == m.nodes[x].region
    &&& forall|n: NodeId| #[trigger]
        m.nodes.contains_key(n) && m.nodes[n].region != from && m.nodes[n].region
            != m.nodes[into].region ==> m2.nodes.contains_key(n) && m2.nodes[n]
            == m.nodes[n]
    // The panels.
    &&& m2.info.dom() == joined_panels(m, into, start)
    &&& forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && m2.info.contains_key(q) ==> m2.info[q] == (if m.info[q].group
            == g {
            PanelInfoModel { facts: m.info[q].facts, opened_by: None, group: into }
        } else {
            m.info[q]
        })
    &&& (start is Some <==> fills_centre(m, g))
    &&& (start matches Some(s) ==> s.spec_raw() == next && !m.info.contains_key(s) && m2.info[s]
        == (PanelInfoModel {
        facts: start_facts(start_key),
        opened_by: None,
        group: g,
    }))
    // The rest.
    &&& m2.links == repaired_links(m2, m.links, Some(g), Some(into), false)
    &&& m2.focus == into
    &&& m2.mru == seq![into] + keep(m.mru, live_other(m2.nodes, into))
    &&& m2.zoomed == zoom_after(m, into)
    &&& m2.dock_size == m.dock_size
    &&& m2.dock_visibility == show_dock(
        if empties_dock {
            m.dock_visibility.insert(from, Visibility::Hidden)
        } else {
            m.dock_visibility
        },
        m.nodes[into].region,
    )
}

/// Why `join_group(g, into, index)` was refused, `next` being the panel
/// counter (LT-56): either is not a live tab group, they are the same, `g`
/// holds the start panel, or `index` is past the last tab of `into`. A join
/// that names none of these needs no room: it is refused only when `g` is
/// the centre's only group and the counter cannot give the start panel that
/// takes its place.
pub open spec fn join_group_err(
    m: LayoutModel,
    g: NodeId,
    into: NodeId,
    index: int,
    next: nat,
    e: EditError,
) -> bool {
    if !m.is_group(g) {
        group_err(m, g, e)
    } else if !m.is_group(into) {
        group_err(m, into, e)
    } else if g == into {
        e is Alone
    } else if start_of(m, g) is Some {
        e is StartPanel
    } else if index > m.tabs(into).len() {
        e is OutOfRange
    } else {
        e is Exhausted && next == u64::MAX && fills_centre(m, g)
    }
}

/// `m1` is `m` with the panels of tab group `g` taken out (LT-33, LT-56):
/// `g` is removed, or, when it was the centre's only group, holds a fresh
/// start panel ([`nodes_left`]). No other panel or group changes, nothing
/// outside `g`'s region does, and a dock left empty is hidden.
pub open spec fn group_taken(
    m: LayoutModel,
    m1: LayoutModel,
    g: NodeId,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
) -> bool {
    let from = m.nodes[g].region;
    let empties_dock = m.nodes[g].parent is None && from !is Centre;
    &&& m1.nodes == nodes_left(m, g, start)
    &&& (start is None ==> !m1.nodes.contains_key(g))
    &&& (start is Some <==> m.nodes[g].parent is None && m.nodes[g].region is Centre)
    &&& (start matches Some(s) ==> s.spec_raw() == next && !m.info.contains_key(s)
        && m1.info.contains_key(s) && m1.info[s] == (PanelInfoModel {
        facts: start_facts(start_key),
        opened_by: None,
        group: g,
    }))
    &&& forall|x: PanelId| #[trigger]
        m1.info.contains_key(x) ==> (m.info.contains_key(x) && m.info[x].group != g && m1.info[x]
            == m.info[x]) || Some(x) == start
    &&& forall|x: PanelId| #[trigger]
        m.info.contains_key(x) && m.info[x].group != g ==> m1.info.contains_key(x)
    &&& groups_kept(m, m1, Some(g))
    &&& same_outside(m, m1, from)
    &&& (m1.roots.contains_key(from) <==> !empties_dock)
    &&& forall|d: Region| !m.roots.contains_key(d) ==> !(#[trigger] m1.roots.contains_key(d))
    &&& m1.dock_visibility == (if empties_dock {
        m.dock_visibility.insert(from, Visibility::Hidden)
    } else {
        m.dock_visibility
    })
    &&& m1.dock_size == m.dock_size
    &&& m1.zoomed == m.zoomed
    &&& m1.mru == m.mru
    &&& m1.links == m.links
}

/// `m3` is `m1` with the absent panels `tabs`, with their `facts`, put in
/// as one new tab group `h` where the plan says, with tab `a` active. Every
/// other group is as it was, as are the splits but the one that takes `h`,
/// and nothing outside `h`'s region changes.
pub open spec fn group_put(
    m1: LayoutModel,
    m3: LayoutModel,
    tabs: Seq<PanelId>,
    facts: Seq<PanelFacts>,
    a: nat,
    plan: Plan,
    h: NodeId,
) -> bool {
    &&& !m1.nodes.contains_key(h)
    &&& m3.is_group(h)
    &&& m3.tabs(h) == tabs
    &&& m3.nodes[h].kind->active == a
    &&& !m3.is_collapsed(h)
    &&& match plan {
        Plan::Beside(t, axis, side) => m3.nodes[h].region == m1.nodes[t].region
            && m3.nodes[h].parent is Some && m3.nodes[h].parent == m3.nodes[t].parent
            && placed_beside(m3, t, h, axis, side) && split_fits(m1, t, axis) && beside_frame(
            m1,
            m3,
            t,
        ) && grown_beside(
            m1,
            m3,
            t,
            h,
            axis,
            side,
            KindModel::TabGroup { panels: tabs, active: a, collapsed: false },
        ),
        Plan::NewDock(d) => m3.nodes[h].region == d && m3.roots.contains_key(d) && m3.roots[d] == h
            && m3.nodes.remove(h) == m1.nodes,
        _ => true,
    }
    &&& forall|x: NodeId| #[trigger]
        m1.is_group(x) ==> m3.is_group(x) && m3.nodes[x].kind == m1.nodes[x].kind
            && m3.nodes[x].region == m1.nodes[x].region
    &&& same_outside(m1, m3, m3.nodes[h].region)
    &&& m3.roots.contains_key(m3.nodes[h].region)
    &&& m3.info.dom() == m1.info.dom().union(seq_set(tabs))
    &&& forall|i: int|
        0 <= i < tabs.len() ==> m3.info[#[trigger] tabs[i]] == (PanelInfoModel {
            facts: facts[i],
            opened_by: None,
            group: h,
        })
    &&& forall|x: PanelId| #[trigger] m1.info.contains_key(x) ==> m3.info[x] == m1.info[x]
    &&& m3.dock_visibility == m1.dock_visibility
    &&& m3.dock_size == m1.dock_size
    &&& m3.zoomed == m1.zoomed
    &&& m3.mru == m1.mru
    &&& m3.links == m1.links
}

/// One more panel when a start panel was made.
pub open spec fn one_more(start: Option<PanelId>) -> nat {
    if start is Some {
        1
    } else {
        0
    }
}

/// What a move returns to the public edit: the start panel it made, if
/// any, and whether anything changed.
pub(crate) struct MoveOut {
    pub start: Option<PanelId>,
    pub changed: bool,
}

/// What taking a panel out of its group leaves: the start panel made in its
/// place, the group removed with it, and the group that the removed group's
/// target links move to.
type Taken = (Option<PanelId>, Option<NodeId>, Option<NodeId>);

/// Where a moved panel goes, once the destination is resolved.
#[derive(Clone, Copy)]
pub enum Plan {
    /// The destination is where the panel already is.
    Noop,
    /// A tab of another group, at this index.
    Into(NodeId, usize),
    /// Another tab index in its own group.
    Reorder(usize),
    /// A new group beside this one.
    Beside(NodeId, Axis, Side),
    /// The single group of this empty dock.
    NewDock(Region),
}

/// The axis and side of a direction.
pub(crate) fn dir_axis_exec(d: Direction) -> (r: (Axis, Side))
    ensures
        r == dir_axis(d),
{
    match d {
        Direction::Left => (Axis::Horizontal, Side::Before),
        Direction::Right => (Axis::Horizontal, Side::After),
        Direction::Up => (Axis::Vertical, Side::Before),
        Direction::Down => (Axis::Vertical, Side::After),
    }
}

impl Arena {
    /// Whether a new group can go beside `target` along `axis`: the checks
    /// `add_group_beside` makes before it changes anything.
    pub(super) fn can_beside(&self, target: NodeId, axis: Axis) -> (r: bool)
        requires
            self@.core(),
            self@.is_group(target),
        ensures
            r == split_fits(self@, target, axis),
    {
        proof {
            self@.lemma_node(target);
        }
        match self.parent(target) {
            Some(s) => {
                if self.axis(s).same(axis) && self.child_count(s) < MAX_CHILDREN {
                    let ch = self.children(s);
                    let ws = self.weights(s);
                    proof {
                        self@.lemma_node(s);
                    }
                    match super::util::index_of_node(&ch, target) {
                        Some(i) => {
                            proof {
                                assert(ch@.index_of(target) == i as int);
                            }
                            get(&ws, i) / 2 >= MIN_WEIGHT
                        },
                        None => false,
                    }
                } else {
                    self.depth(target) < MAX_DEPTH
                }
            },
            None => self.depth(target) < MAX_DEPTH,
        }
    }

    /// The most recent tab group of region `r` in the focus history, else
    /// the region's first tab group; `r` has a tree.
    pub(crate) fn region_group(&self, r: Region, root: NodeId) -> (q: NodeId)
        requires
            self@.core(),
            self@.roots.contains_key(r),
            self@.roots[r] == root,
        ensures
            self@.is_group(q),
            self@.nodes[q].region == r,
            q == region_group_of(self@, r),
    {
        proof {
            self@.lemma_roots();
        }
        match self.mru_pick(Some(r), None, false) {
            Some(x) => x,
            None => self.edge_leaf(root, false),
        }
    }

    /// Resolves the destination of `move(p, dest)` (LT-5).
    fn plan_move(&self, p: PanelId, dest: Dest) -> (r: Result<Plan, EditError>)
        requires
            self.repr_ok(),
            self@.wf(),
            self@.info.contains_key(p),
        ensures
            r matches Ok(plan) ==> plan_ok(self@, p, plan) && plan_meets(self@, p, dest, plan),
            r matches Err(e) ==> match dest {
                Dest::Into(g, idx) => if !self@.is_group(g) {
                    group_err(self@, g, e)
                } else {
                    e is OutOfRange && (idx > self@.tabs(g).len() || (g == self@.info[p].group
                        && idx == self@.tabs(g).len()))
                },
                Dest::Beside(g, _) => !self@.is_group(g) && group_err(self@, g, e),
                Dest::Region(_) => false,
            },
    {
        let ghost m = self@;
        proof {
            m.lemma_panel(p);
        }
        let g1 = self.panel_group(p);
        let len = self.tab_count(g1);
        match dest {
            Dest::Into(g2, idx) => {
                match self.check_group(g2) {
                    Ok(()) => {},
                    Err(e) => {
                        return Err(e);
                    },
                }
                if g2.same(g1) {
                    if idx >= len {
                        Err(EditError::OutOfRange)
                    } else if get(&self.tabs(g1), idx).same(p) {
                        // The index `p` has: it stays as it is (L1-17).
                        Ok(Plan::Noop)
                    } else {
                        Ok(Plan::Reorder(idx))
                    }
                } else if idx > self.tab_count(g2) {
                    Err(EditError::OutOfRange)
                } else {
                    Ok(Plan::Into(g2, idx))
                }
            },
            Dest::Beside(g2, dir) => {
                match self.check_group(g2) {
                    Ok(()) => {},
                    Err(e) => {
                        return Err(e);
                    },
                }
                if g2.same(g1) && len == 1 {
                    Ok(Plan::Noop)
                } else {
                    let (axis, side) = dir_axis_exec(dir);
                    Ok(Plan::Beside(g2, axis, side))
                }
            },
            Dest::Region(r) => {
                let r1 = self.region(g1);
                proof {
                    m.lemma_roots();
                }
                match self.root(r) {
                    None => {
                        match r {
                            Region::Centre => Ok(Plan::Noop),
                            _ => Ok(Plan::NewDock(r)),
                        }
                    },
                    Some(root) => {
                        let target = self.region_group(r, root);
                        let navigation = matches!(self.panel_facts(p).role, PanelRole::Navigation);
                        // A navigation panel that comes from a dock goes
                        // beside the centre group, on the edge nearest that
                        // dock, so that it does not cover the conversation.
                        let beside = match (r, r1) {
                            (Region::Centre, Region::Left) => Some(
                                (Axis::Horizontal, Side::Before),
                            ),
                            (Region::Centre, Region::Right) => Some(
                                (Axis::Horizontal, Side::After),
                            ),
                            (Region::Centre, Region::Bottom) => Some((Axis::Vertical, Side::After)),
                            _ => None,
                        };
                        match beside {
                            Some((axis, side)) if navigation && self.can_beside(target, axis) => {
                                return Ok(Plan::Beside(target, axis, side));
                            },
                            _ => {},
                        }
                        if target.same(g1) {
                            Ok(Plan::Noop)
                        } else {
                            proof {
                                m.lemma_node(target);
                            }
                            let count = self.tab_count(target);
                            let act = self.active(target);
                            let at = if act < count {
                                act + 1
                            } else {
                                count
                            };
                            proof {
                                assert(at == (m.nodes[target].kind->active + 1) as usize);
                            }
                            Ok(Plan::Into(target, at))
                        }
                    },
                }
            },
        }
    }

    /// Takes panel `p` out of its group (LT-5): alone when the group holds
    /// other panels, with a fresh start panel in its place when it was the
    /// centre's last panel, and with its group otherwise. Returns the
    /// start panel made, the group removed, and the group that the target
    /// links of the removed group move to.
    fn take_out(&mut self, p: PanelId, next_panel: u64, start_key: ContextKey) -> (r: Result<
        Taken,
        EditError,
    >)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.info.contains_key(p),
            old(self)@.info[p].facts.role !is Start,
            old(self)@.panels_below(next_panel as nat),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(out) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.core()
                    &&& taken_out(
                        old(self)@,
                        final(self)@,
                        p,
                        next_panel as nat,
                        start_key,
                        out.0,
                        out.1,
                    )
                    &&& (out.0 is Some ==> next_panel < u64::MAX)
                    &&& out.2 == vacated_target(old(self)@, p)
                },
                Err(e) => e is Exhausted && next_panel == u64::MAX && last_centre_panel(
                    old(self)@,
                    p,
                ),
            },
    {
        let ghost m = self@;
        proof {
            m.lemma_panel(p);
            m.lemma_roots();
        }
        let g1 = self.panel_group(p);
        let single = self.tab_count(g1) == 1;
        let last_centre = single && self.parent(g1).is_none()
            && matches!(self.region(g1), Region::Centre);
        proof {
            let tabs = m.tabs(g1);
            let x = choose|x: int| 0 <= x < tabs.len() && tabs[x] == p;
            assert(tabs.index_of(p) == x);
        }
        if !single {
            let _r = self.remove_panel(p);
            proof {
                assert(m.tabs(g1).index_of(p) == _r.1 as int);
            }
            Ok((None, None, None))
        } else if last_centre {
            if next_panel == u64::MAX {
                return Err(EditError::Exhausted);
            }
            let s = PanelId { raw: next_panel };
            let sf = PanelFacts {
                context: start_key,
                role: PanelRole::Start,
                accounts: PanelAccounts::NoAccount,
                per_room: false,
            };
            let _r = self.replace_panel(p, s, sf);
            Ok((Some(s), None, None))
        } else {
            let heir = self.remove_group(g1);
            let mut replacement: Option<NodeId> = None;
            if let Some((h, before)) = heir {
                replacement = Some(self.edge_leaf(h, before));
                proof {
                    lemma_heir_edge_kept(m, g1, before);
                }
            }
            proof {
                assert(m.tabs(g1) =~= seq![p]);
                assert forall|x: PanelId| seq_set(m.tabs(g1)).contains(x) <==> x == p by {
                    if m.tabs(g1).contains(x) {
                        let k = choose|k: int| 0 <= k < m.tabs(g1).len() && m.tabs(g1)[k] == x;
                        assert(k == 0);
                    }
                    assert(m.tabs(g1)[0] == p);
                }
                m.lemma_region_root(g1);
            }
            Ok((None, Some(g1), replacement))
        }
    }

    /// Puts the absent panel `p` where the plan says (LT-5). `g1` is the
    /// group it left, for a move within that group.
    fn put_in(&mut self, p: PanelId, facts: PanelFacts, plan: Plan, g1: NodeId) -> (r: Result<
        NodeId,
        EditError,
    >)
        requires
            old(self).repr_ok(),
            old(self)@.core(),
            !old(self)@.info.contains_key(p),
            facts.role !is Start,
            plan_now(old(self)@, plan, g1),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(q) => final(self).repr_ok() && final(self)@.core() && put_in_post(
                    old(self)@,
                    final(self)@,
                    p,
                    facts,
                    plan,
                    g1,
                    q,
                ) && match plan {
                    Plan::Beside(g2, axis, _) => split_fits(old(self)@, g2, axis),
                    _ => true,
                },
                Err(e) => match plan {
                    Plan::Beside(g2, axis, _) => beside_err(old(self)@, g2, axis, e),
                    Plan::NewDock(_) => e is Full,
                    _ => false,
                },
            },
    {
        let ghost m1 = self@;
        proof {
            m1.lemma_roots();
        }
        match plan {
            Plan::Into(g2, idx) => {
                proof {
                    m1.lemma_node(g2);
                    m1.lemma_tab(g2, 0);
                }
                let first = get(&self.tabs(g2), 0);
                if is_start(self.panel_facts(first).role) {
                    let _r = self.replace_panel(first, p, facts);
                    proof {
                        assert(m1.tabs(g2) =~= seq![first]);
                        assert(self@.tabs(g2)[0] == p);
                        assert(self@.tabs(g2) =~= seq![p]);
                    }
                } else {
                    self.add_panel(g2, idx, p, facts, idx);
                    proof {
                        lemma_insert_props(m1.tabs(g2), idx as int, p);
                        assert(self@.tabs(g2)[idx as int] == p);
                    }
                }
                Ok(g2)
            },
            Plan::Reorder(idx) => {
                proof {
                    m1.lemma_node(g1);
                }
                self.add_panel(g1, idx, p, facts, idx);
                proof {
                    lemma_insert_props(m1.tabs(g1), idx as int, p);
                    assert(self@.tabs(g1)[idx as int] == p);
                }
                Ok(g1)
            },
            Plan::Beside(g2, axis, side) => {
                match self.add_group_beside(g2, axis, side, p, facts) {
                    Ok(h) => {
                        proof {
                            assert(seq![p][0] == p);
                            assert(m1.is_group(g2));
                            m1.lemma_region_root(g2);
                        }
                        Ok(h)
                    },
                    Err(e) => Err(e),
                }
            },
            Plan::NewDock(d) => {
                match self.new_dock_root(d, p, facts) {
                    Ok(h) => {
                        proof {
                            assert(seq![p][0] == p);
                        }
                        Ok(h)
                    },
                    Err(e) => Err(e),
                }
            },
            Plan::Noop => Err(EditError::Full),
        }
    }

    /// `move`: takes panel `p` out of its group and puts it at `dest`
    /// (LT-5, LT-14). The destination is resolved before the removal.
    pub(crate) fn move_panel_op(
        &mut self,
        p: PanelId,
        dest: Dest,
        next_panel: u64,
        start_key: ContextKey,
    ) -> (r: Result<MoveOut, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(out) => {
                    &&& old(self)@.info.contains_key(p)
                    &&& old(self)@.info[p].facts.role !is Start
                    &&& if out.changed {
                        &&& final(self).repr_ok()
                        &&& final(self)@.wf()
                        &&& exists|plan: Plan|
                            #![trigger plan_meets(old(self)@, p, dest, plan)]
                            plan_meets(old(self)@, p, dest, plan) && !(plan is Noop) && beside_fits(
                                old(self)@,
                                p,
                                plan,
                            ) && move_post(
                                old(self)@,
                                final(self)@,
                                p,
                                plan,
                                next_panel as nat,
                                start_key,
                                out.start,
                            )
                        &&& (out.start is Some ==> next_panel < u64::MAX)
                        &&& final(self)@.panels_below(
                            next_panel as nat + if out.start is Some {
                                1nat
                            } else {
                                0nat
                            },
                        )
                    } else {
                        out.start is None && plan_meets(old(self)@, p, dest, Plan::Noop)
                    }
                },
                Err(e) => move_err(old(self)@, p, dest, next_panel as nat, e),
            },
    {
        let ghost m = self@;
        if !self.has_panel(p) {
            return Err(EditError::Stale);
        }
        let facts = self.panel_facts(p);
        if is_start(facts.role) {
            return Err(EditError::StartPanel);
        }
        proof {
            m.lemma_panel(p);
        }
        let g1 = self.panel_group(p);
        let plan = match self.plan_move(p, dest) {
            Ok(plan) => plan,
            Err(e) => {
                return Err(e);
            },
        };
        if matches!(plan, Plan::Noop) {
            return Ok(MoveOut { start: None, changed: false });
        }
        let (start, removed, replacement) = match self.take_out(p, next_panel, start_key) {
            Ok(x) => x,
            Err(e) => {
                return Err(e);
            },
        };
        let ghost m1 = self@;
        proof {
            lemma_plan_now(m, m1, p, plan, next_panel as nat, start_key, start, removed);
        }
        let q = match self.put_in(p, facts, plan, g1) {
            Ok(q) => q,
            Err(e) => {
                proof {
                    // A navigation panel's split into the centre was checked
                    // before the panel left its dock, which the centre does
                    // not see: only a full arena can refuse it now.
                    if let Plan::Beside(g2, axis, _) = plan {
                        if dest is Region {
                            lemma_split_fits_outside(m, m1, g2, axis, m.nodes[g1].region);
                        } else {
                            lemma_beside_err_taken(
                                m,
                                m1,
                                p,
                                next_panel as nat,
                                start_key,
                                start,
                                removed,
                                g2,
                                axis,
                                e,
                            );
                        }
                    }
                }
                return Err(e);
            },
        };
        let ghost m2 = self@;
        self.finish(q, removed, replacement, false);
        proof {
            if let Plan::Beside(g2, axis, _) = plan {
                lemma_beside_err_taken(
                    m,
                    m1,
                    p,
                    next_panel as nat,
                    start_key,
                    start,
                    removed,
                    g2,
                    axis,
                    EditError::Full,
                );
            }
            lemma_move_post(
                m,
                m1,
                m2,
                self@,
                p,
                plan,
                next_panel as nat,
                start_key,
                start,
                removed,
                replacement,
                q,
            );
            assert(plan_meets(m, p, dest, plan));
        }
        Ok(MoveOut { start, changed: true })
    }

    /// Resolves the destination of `move_group(g, dest)` (LT-33).
    fn plan_group(&self, g: NodeId, dest: Dest) -> (r: Result<Plan, EditError>)
        requires
            self.repr_ok(),
            self@.wf(),
            self@.is_group(g),
        ensures
            match r {
                Ok(plan) => group_plan_ok(self@, g, plan) && group_plan_meets(self@, g, dest, plan),
                Err(e) => match dest {
                    Dest::Into(_, _) => e is Incompatible,
                    Dest::Beside(t, _) => !self@.is_group(t) && group_err(self@, t, e),
                    Dest::Region(_) => false,
                },
            },
    {
        proof {
            self@.lemma_roots();
        }
        match dest {
            Dest::Into(_, _) => Err(EditError::Incompatible),
            Dest::Beside(t, dir) => {
                match self.check_group(t) {
                    Ok(()) => {},
                    Err(e) => {
                        return Err(e);
                    },
                }
                if t.same(g) {
                    Ok(Plan::Noop)
                } else {
                    let (axis, side) = dir_axis_exec(dir);
                    Ok(Plan::Beside(t, axis, side))
                }
            },
            Dest::Region(r) => {
                if self.region(g).same(r) {
                    return Ok(Plan::Noop);
                }
                match self.root(r) {
                    None => match r {
                        Region::Centre => Ok(Plan::Noop),
                        _ => Ok(Plan::NewDock(r)),
                    },
                    Some(root) => {
                        let target = self.region_group(r, root);
                        // A side dock stacks its groups; the centre and the
                        // bottom dock put them side by side.
                        let axis = match r {
                            Region::Left | Region::Right => Axis::Vertical,
                            _ => Axis::Horizontal,
                        };
                        Ok(Plan::Beside(target, axis, Side::After))
                    },
                }
            },
        }
    }

    /// Takes the panels of tab group `g` out (LT-33): `g` is removed, or,
    /// when it is the centre's only group, keeps a fresh start panel.
    fn take_group_out(
        &mut self,
        g: NodeId,
        tabs: &Vec<PanelId>,
        next_panel: u64,
        start_key: ContextKey,
    ) -> (r: Result<Option<PanelId>, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.is_group(g),
            tabs@ == old(self)@.tabs(g),
            start_of(old(self)@, g) is None,
            old(self)@.panels_below(next_panel as nat),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(start) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.core()
                    &&& group_taken(
                        old(self)@,
                        final(self)@,
                        g,
                        next_panel as nat,
                        start_key,
                        start,
                    )
                    &&& (start is Some ==> next_panel < u64::MAX)
                },
                Err(e) => e is Exhausted && next_panel == u64::MAX && fills_centre(old(self)@, g),
            },
    {
        let ghost m = self@;
        proof {
            m.lemma_node(g);
            m.lemma_roots();
            m.lemma_region_root(g);
        }
        let last_centre = self.parent(g).is_none() && matches!(self.region(g), Region::Centre);
        if last_centre {
            if next_panel == u64::MAX {
                return Err(EditError::Exhausted);
            }
            let s = PanelId { raw: next_panel };
            let sf = PanelFacts {
                context: start_key,
                role: PanelRole::Start,
                accounts: PanelAccounts::NoAccount,
                per_room: false,
            };
            let mut j: usize = tabs.len();
            proof {
                assert(tabs@.take(j as int) =~= tabs@);
                assert forall|x: int| 0 <= x < tabs@.len() implies m.info.contains_key(
                    #[trigger] tabs@[x],
                ) && m.info[tabs@[x]].group == g by {
                    m.lemma_tab(g, x);
                }
            }
            let ghost aged_from_947 = *self;
            while j > 1
                invariant
                    self.aged(aged_from_947),
                    1 <= j <= tabs@.len(),
                    self.repr_ok(),
                    self@.core(),
                    m.wf(),
                    m.is_group(g),
                    tabs@ == m.tabs(g),
                    tabs@.no_duplicates(),
                    self@.is_group(g),
                    self@.tabs(g) == tabs@.take(j as int),
                    self@.nodes == m.nodes.insert(g, self@.nodes[g]),
                    self@.nodes[g].region == m.nodes[g].region,
                    self@.nodes[g].parent == m.nodes[g].parent,
                    self@.nodes[g].depth == m.nodes[g].depth,
                    self@.nodes[g].kind->collapsed == m.nodes[g].kind->collapsed,
                    forall|x: int|
                        0 <= x < j ==> self@.info.contains_key(#[trigger] tabs@[x])
                            && self@.info[tabs@[x]].group == g,
                    forall|x: int|
                        j <= x < tabs@.len() ==> !self@.info.contains_key(#[trigger] tabs@[x]),
                    forall|q: PanelId| #[trigger]
                        self@.info.contains_key(q) ==> m.info.contains_key(q) && self@.info[q]
                            == m.info[q],
                    forall|q: PanelId| #[trigger]
                        m.info.contains_key(q) && m.info[q].group != g ==> self@.info.contains_key(
                            q,
                        ),
                    forall|x: NodeId| #[trigger]
                        m.is_group(x) ==> self@.is_group(x) && self@.nodes[x].region
                            == m.nodes[x].region,
                    self@.roots == m.roots,
                    self@.dock_visibility == m.dock_visibility,
                    self@.zoomed == m.zoomed,
                    self@.dock_size == m.dock_size,
                    self@.links == m.links,
                    self@.mru == m.mru,
                decreases j,
            {
                let ghost before = self@;
                proof {
                    assert(tabs@.take(j as int)[j - 1] == tabs@[j - 1]);
                }
                let _r = self.remove_panel(get(tabs, j - 1));
                proof {
                    assert(before.tabs(g)[j - 1] == tabs@[j - 1]);
                    before.lemma_node(g);
                    assert(_r.1 == j - 1);
                    assert(tabs@.take(j as int).remove(j - 1) =~= tabs@.take(j - 1));
                }
                j -= 1;
            }
            proof {
                assert(self@.tabs(g) =~= seq![tabs@[0]]);
                self@.lemma_node(g);
            }
            let _r = self.replace_panel(get(tabs, 0), s, sf);
            proof {
                assert(self@.tabs(g) =~= seq![s]);
                assert(self@.nodes =~= nodes_left(m, g, Some(s)));
                assert forall|x: PanelId| #[trigger] self@.info.contains_key(x) implies (
                m.info.contains_key(x) && m.info[x].group != g && self@.info[x] == m.info[x])
                    || Some(x) == Some(s) by {
                    if x != s {
                        m.lemma_panel(x);
                        if m.info[x].group == g {
                            let k = choose|k: int| 0 <= k < tabs@.len() && tabs@[k] == x;
                            assert(tabs@[k] == x);
                        }
                    }
                }
            }
            Ok(Some(s))
        } else {
            let _heir = self.remove_group(g);
            proof {
                assert(groups_kept(m, self@, Some(g)));
                assert forall|x: PanelId| #[trigger] self@.info.contains_key(x) implies (
                m.info.contains_key(x) && m.info[x].group != g && self@.info[x] == m.info[x]) by {
                    m.lemma_panel(x);
                    if m.info[x].group == g {
                        assert(seq_set(m.tabs(g)).contains(x));
                    }
                }
                assert forall|x: PanelId| #[trigger]
                    m.info.contains_key(x) && m.info[x].group != g implies self@.info.contains_key(
                    x,
                ) by {
                    if m.tabs(g).contains(x) {
                        let k = choose|k: int| 0 <= k < m.tabs(g).len() && m.tabs(g)[k] == x;
                        m.lemma_tab(g, k);
                    }
                }
            }
            Ok(None)
        }
    }

    /// Puts the absent panels `tabs`, with their `facts`, in as one new tab
    /// group where the plan says, with tab `a` active (LT-33).
    fn put_group_in(
        &mut self,
        tabs: &Vec<PanelId>,
        facts: &Vec<PanelFacts>,
        a: usize,
        plan: Plan,
    ) -> (r: Result<NodeId, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.core(),
            tabs@.len() >= 1,
            facts@.len() == tabs@.len(),
            tabs@.no_duplicates(),
            a < tabs@.len(),
            forall|i: int|
                0 <= i < tabs@.len() ==> !old(self)@.info.contains_key(#[trigger] tabs@[i])
                    && facts@[i].role !is Start,
            match plan {
                Plan::Beside(t, _, _) => old(self)@.is_group(t),
                Plan::NewDock(d) => d !is Centre && !old(self)@.roots.contains_key(d),
                _ => false,
            },
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(h) => final(self).repr_ok() && final(self)@.core() && group_put(
                    old(self)@,
                    final(self)@,
                    tabs@,
                    facts@,
                    a as nat,
                    plan,
                    h,
                ),
                Err(e) => match plan {
                    Plan::Beside(t, axis, _) => beside_err(old(self)@, t, axis, e),
                    _ => e is Full,
                },
            },
    {
        let ghost m1 = self@;
        proof {
            assert forall|i: int| 0 <= i < tabs@.len() implies !m1.info.contains_key(
                #[trigger] tabs@[i],
            ) by {}
            assert forall|i: int| 0 <= i < tabs@.len() implies (
            #[trigger] facts@[i]).role !is Start by {
                assert(!m1.info.contains_key(tabs@[i]));
            }
        }
        let p0 = get(tabs, 0);
        let f0 = get(facts, 0);
        let h = match plan {
            Plan::Beside(t, axis, side) => {
                match self.add_group_beside(t, axis, side, p0, f0) {
                    Ok(h) => h,
                    Err(e) => {
                        return Err(e);
                    },
                }
            },
            Plan::NewDock(d) => {
                match self.new_dock_root(d, p0, f0) {
                    Ok(h) => h,
                    Err(e) => {
                        return Err(e);
                    },
                }
            },
            _ => {
                return Err(EditError::Full);
            },
        };
        let ghost m2 = self@;
        proof {
            assert(m2.tabs(h) =~= tabs@.take(1));
            assert forall|x: PanelId| seq_set(tabs@.take(1)).contains(x) <==> x == p0 by {
                if tabs@.take(1).contains(x) {
                    let y = choose|y: int| 0 <= y < tabs@.take(1).len() && tabs@.take(1)[y] == x;
                    assert(y == 0);
                }
                assert(tabs@.take(1)[0] == p0);
            }
            assert(m2.info.dom() =~= m1.info.dom().union(seq_set(tabs@.take(1))));
            assert(m1 == old(self)@);
            assert forall|i: int| 0 <= i < tabs@.len() implies !m1.info.contains_key(
                #[trigger] tabs@[i],
            ) && facts@[i].role !is Start by {}
        }
        let mut j: usize = 1;
        let ghost aged_from_1124 = *self;
        while j < tabs.len()
            invariant
                self.aged(aged_from_1124),
                1 <= j <= tabs@.len(),
                self.repr_ok(),
                self@.core(),
                tabs@.no_duplicates(),
                facts@.len() == tabs@.len(),
                forall|i: int|
                    0 <= i < tabs@.len() ==> !m1.info.contains_key(#[trigger] tabs@[i])
                        && facts@[i].role !is Start,
                self@.is_group(h),
                self@.tabs(h) == tabs@.take(j as int),
                self@.nodes[h].kind->active == 0,
                self@.nodes[h].region == m2.nodes[h].region,
                self@.nodes[h].parent == m2.nodes[h].parent,
                self@.nodes[h].depth == m2.nodes[h].depth,
                !self@.nodes[h].kind->collapsed,
                self@.nodes == m2.nodes.insert(h, self@.nodes[h]),
                self@.dock_visibility == m2.dock_visibility,
                self@.zoomed == m2.zoomed,
                self@.info.dom() == m1.info.dom().union(seq_set(tabs@.take(j as int))),
                forall|x: int|
                    0 <= x < j ==> self@.info[#[trigger] tabs@[x]] == (PanelInfoModel {
                        facts: facts@[x],
                        opened_by: None,
                        group: h,
                    }),
                forall|q: PanelId| #[trigger]
                    m1.info.contains_key(q) ==> self@.info[q] == m1.info[q],
                forall|x: NodeId| #[trigger]
                    m2.nodes.contains_key(x) && x != h ==> self@.nodes.contains_key(x)
                        && self@.nodes[x] == m2.nodes[x],
                self@.roots == m2.roots,
                self@.dock_size == m2.dock_size,
                self@.links == m2.links,
                self@.mru == m2.mru,
            decreases tabs@.len() - j,
        {
            let ghost before = self@;
            proof {
                lemma_push_contains(tabs@.take(j as int), tabs@[j as int]);
                assert(tabs@.take(j as int + 1) =~= tabs@.take(j as int).push(tabs@[j as int]));
                before.lemma_node(h);
                assert(tabs@.take(j as int)[0] == tabs@[0]);
                if tabs@.take(j as int).contains(tabs@[j as int]) {
                    let x = choose|x: int|
                        0 <= x < tabs@.take(j as int).len() && tabs@.take(j as int)[x]
                            == tabs@[j as int];
                    assert(tabs@[x] == tabs@[j as int]);
                }
                assert(!before.info.contains_key(tabs@[j as int])) by {
                    assert(!before.info.dom().contains(tabs@[j as int]));
                }
                assert(before.info[tabs@[0]].facts == facts@[0]);
            }
            self.add_panel(h, j, get(tabs, j), get(facts, j), 0);
            proof {
                assert(tabs@.take(j as int).insert(j as int, tabs@[j as int]) =~= tabs@.take(
                    j as int + 1,
                ));
                assert(self@.info.dom() =~= m1.info.dom().union(seq_set(tabs@.take(j as int + 1))));
                assert forall|x: int| 0 <= x < j + 1 implies self@.info[#[trigger] tabs@[x]] == (
                PanelInfoModel { facts: facts@[x], opened_by: None, group: h }) by {
                    if x < j {
                        assert(tabs@[x] != tabs@[j as int]);
                    }
                }
            }
            j += 1;
        }
        proof {
            assert(tabs@.take(tabs@.len() as int) =~= tabs@);
            self@.lemma_node(h);
        }
        self.activate(h, a);
        proof {
            let m3 = self@;
            assert(m3.nodes =~= m2.nodes.insert(h, m3.nodes[h]));
            assert forall|x: NodeId| #[trigger] m1.is_group(x) implies m3.is_group(x)
                && m3.nodes[x].kind == m1.nodes[x].kind && m3.nodes[x].region
                == m1.nodes[x].region by {
                assert(m2.is_group(x));
            }
            match plan {
                Plan::Beside(t, axis, side) => {
                    assert(m1.is_group(t));
                    assert(m2.is_group(t));
                    assert(t != h);
                    assert(placed_beside(m2, t, h, axis, side));
                    assert(m2.is_split(m2.nodes[t].parent.unwrap()));
                    assert(beside_frame(m1, m2, t));
                    assert forall|x: NodeId| #[trigger] m3.is_split(x) implies m1.is_split(x)
                        || m3.nodes[t].parent == Some(x) by {
                        assert(m2.is_split(x));
                    }
                    assert(beside_frame(m1, m3, t));
                    lemma_grown_refilled(
                        m1,
                        m2,
                        m3,
                        t,
                        h,
                        axis,
                        side,
                        tabs_of_one(p0),
                        m3.nodes[h].kind,
                    );
                },
                Plan::NewDock(_) => {
                    assert(m3.nodes.remove(h) =~= m1.nodes);
                },
                _ => {},
            }
        }
        Ok(h)
    }

    /// `move_group`: moves every panel of `g`, in order and keeping its
    /// active tab, as one new group at `dest` (LT-33).
    pub(crate) fn move_group_op(
        &mut self,
        g: NodeId,
        dest: Dest,
        next_panel: u64,
        start_key: ContextKey,
    ) -> (r: Result<MoveOut, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(out) => {
                    &&& old(self)@.is_group(g)
                    &&& start_of(old(self)@, g) is None
                    &&& if out.changed {
                        &&& final(self).repr_ok()
                        &&& final(self)@.wf()
                        &&& exists|plan: Plan|
                            #![trigger group_plan_meets(old(self)@, g, dest, plan)]
                            group_plan_meets(old(self)@, g, dest, plan) && group_plan_ok(
                                old(self)@,
                                g,
                                plan,
                            ) && !(plan is Noop) && move_group_post(
                                old(self)@,
                                final(self)@,
                                g,
                                plan,
                                next_panel as nat,
                                start_key,
                                out.start,
                            )
                        &&& (out.start is Some ==> next_panel < u64::MAX)
                        &&& final(self)@.panels_below(
                            next_panel as nat + if out.start is Some {
                                1nat
                            } else {
                                0nat
                            },
                        )
                    } else {
                        out.start is None && group_plan_meets(old(self)@, g, dest, Plan::Noop)
                    }
                },
                Err(e) => move_group_err(old(self)@, g, dest, next_panel as nat, e),
            },
    {
        let ghost m = self@;
        match self.check_group(g) {
            Ok(()) => {},
            Err(e) => {
                return Err(e);
            },
        }
        proof {
            m.lemma_node(g);
            m.lemma_tab(g, 0);
        }
        let tabs = self.tabs(g);
        if is_start(self.panel_facts(get(&tabs, 0)).role) {
            return Err(EditError::StartPanel);
        }
        let plan = match self.plan_group(g, dest) {
            Ok(plan) => plan,
            Err(e) => {
                return Err(e);
            },
        };
        if matches!(plan, Plan::Noop) {
            return Ok(MoveOut { start: None, changed: false });
        }
        let a = self.active(g);
        // The facts of `g`'s panels, read before they leave.
        let mut facts: Vec<PanelFacts> = Vec::new();
        let mut k: usize = 0;
        while k < tabs.len()
            invariant
                k <= tabs@.len(),
                self@ == m,
                self.repr_ok(),
                m.core(),
                m.is_group(g),
                tabs@ == m.tabs(g),
                facts@.len() == k,
                forall|j: int|
                    0 <= j < k ==> m.info.contains_key(#[trigger] tabs@[j]) && facts@[j]
                        == m.info[tabs@[j]].facts && m.info[tabs@[j]].group == g,
            decreases tabs@.len() - k,
        {
            proof {
                m.lemma_tab(g, k as int);
            }
            facts.push(self.panel_facts(get(&tabs, k)));
            k += 1;
        }
        let start = match self.take_group_out(g, &tabs, next_panel, start_key) {
            Ok(start) => start,
            Err(e) => {
                return Err(e);
            },
        };
        let ghost m1 = self@;
        proof {
            lemma_group_ready(m, m1, g, tabs@, facts@, plan, next_panel as nat, start_key, start);
        }
        let h = match self.put_group_in(&tabs, &facts, a, plan) {
            Ok(h) => h,
            Err(e) => {
                proof {
                    if let Plan::Beside(t, axis, _) = plan {
                        lemma_group_gone_fits(
                            m,
                            m1,
                            g,
                            next_panel as nat,
                            start_key,
                            start,
                            t,
                            axis,
                            e,
                        );
                    }
                }
                return Err(e);
            },
        };
        let ghost m3 = self@;
        proof {
            // A node the move took away is dead, so `h` is not `g` again.
            self.lemma_dead_not_live();
        }
        self.finish(h, Some(g), Some(h), false);
        proof {
            lemma_move_group_post(
                m,
                m1,
                m3,
                self@,
                g,
                tabs@,
                facts@,
                plan,
                next_panel as nat,
                start_key,
                start,
                h,
            );
        }
        Ok(MoveOut { start, changed: true })
    }

    /// `join_group`: moves every panel of `g`, in order and keeping its
    /// active tab, into `into` before the tab at `index`, removes `g` and
    /// focuses `into` (LT-56).
    pub(crate) fn join_group_op(
        &mut self,
        g: NodeId,
        into: NodeId,
        index: usize,
        next_panel: u64,
        start_key: ContextKey,
    ) -> (r: Result<Option<PanelId>, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(start) => {
                    &&& old(self)@.is_group(g)
                    &&& old(self)@.is_group(into)
                    &&& g != into
                    &&& start_of(old(self)@, g) is None
                    &&& index <= old(self)@.tabs(into).len()
                    &&& (start is Some ==> next_panel < u64::MAX)
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& join_group_post(
                        old(self)@,
                        final(self)@,
                        g,
                        into,
                        index as int,
                        next_panel as nat,
                        start_key,
                        start,
                    )
                    &&& final(self)@.panels_below(
                        next_panel as nat + if start is Some {
                            1nat
                        } else {
                            0nat
                        },
                    )
                },
                Err(e) => join_group_err(old(self)@, g, into, index as int, next_panel as nat, e),
            },
    {
        let ghost m = self@;
        match self.check_group(g) {
            Ok(()) => {},
            Err(e) => {
                return Err(e);
            },
        }
        match self.check_group(into) {
            Ok(()) => {},
            Err(e) => {
                return Err(e);
            },
        }
        if g.same(into) {
            return Err(EditError::Alone);
        }
        proof {
            m.lemma_node(g);
            m.lemma_node(into);
            m.lemma_tab(g, 0);
            m.lemma_tab(into, 0);
        }
        let tabs = self.tabs(g);
        if is_start(self.panel_facts(get(&tabs, 0)).role) {
            return Err(EditError::StartPanel);
        }
        let into_len = self.tab_count(into);
        if index > into_len {
            return Err(EditError::OutOfRange);
        }
        let a = self.active(g);
        // The facts of `g`'s panels, read before they leave.
        let mut facts: Vec<PanelFacts> = Vec::new();
        let mut k: usize = 0;
        while k < tabs.len()
            invariant
                k <= tabs@.len(),
                self@ == m,
                self.repr_ok(),
                m.core(),
                m.is_group(g),
                tabs@ == m.tabs(g),
                facts@.len() == k,
                forall|j: int|
                    0 <= j < k ==> m.info.contains_key(#[trigger] tabs@[j]) && facts@[j]
                        == m.info[tabs@[j]].facts && m.info[tabs@[j]].group == g,
            decreases tabs@.len() - k,
        {
            proof {
                m.lemma_tab(g, k as int);
            }
            facts.push(self.panel_facts(get(&tabs, k)));
            k += 1;
        }
        let into_first = get(&self.tabs(into), 0);
        let into_start = is_start(self.panel_facts(into_first).role);
        let start = match self.take_group_out(g, &tabs, next_panel, start_key) {
            Ok(start) => start,
            Err(e) => {
                return Err(e);
            },
        };
        let ghost m1 = self@;
        let ghost rest = if into_start {
            m1.info.dom().remove(into_first)
        } else {
            m1.info.dom()
        };
        proof {
            assert forall|i: int| 0 <= i < tabs@.len() implies !m1.info.contains_key(
                #[trigger] tabs@[i],
            ) && facts@[i].role !is Start by {
                m.lemma_tab(g, i);
                if m.info[tabs@[i]].facts.role is Start {
                    assert(m.tabs(g).len() == 1);
                }
            }
            assert(m1.is_group(into));
            assert(m1.tabs(into) == m.tabs(into));
            assert(m1.info.contains_key(into_first));
            assert(m1.info[into_first] == m.info[into_first]);
            assert(into_start == replaces_start(m, into));
        }
        let mut j: usize = 0;
        if into_start {
            proof {
                m.lemma_panel(into_first);
                assert(m.tabs(into) =~= seq![into_first]);
            }
            let _r = self.replace_panel(into_first, get(&tabs, 0), get(&facts, 0));
            j = 1;
            proof {
                assert(self@.tabs(into) =~= tabs@.take(1));
                assert forall|x: PanelId| seq_set(tabs@.take(1)).contains(x) <==> x == tabs@[0] by {
                    if tabs@.take(1).contains(x) {
                        let y = choose|y: int|
                            0 <= y < tabs@.take(1).len() && tabs@.take(1)[y] == x;
                        assert(y == 0);
                    }
                    assert(tabs@.take(1)[0] == tabs@[0]);
                }
                assert(self@.info.dom() =~= rest.union(seq_set(tabs@.take(1))));
            }
        } else {
            proof {
                assert(self@.info.dom() =~= rest.union(seq_set(tabs@.take(0))));
                assert(m.tabs(into).take(index as int) + tabs@.take(0) + m.tabs(into).skip(
                    index as int,
                ) =~= m.tabs(into));
            }
        }
        let base: usize = if into_start {
            0
        } else {
            index
        };
        let ghost aged_from_join = *self;
        while j < tabs.len()
            invariant
                self.aged(aged_from_join),
                j <= tabs@.len(),
                self.repr_ok(),
                self@.core(),
                m.core(),
                m.is_group(g),
                m.is_group(into),
                g != into,
                tabs@ == m.tabs(g),
                tabs@.no_duplicates(),
                facts@.len() == tabs@.len(),
                forall|x: int|
                    0 <= x < tabs@.len() ==> m.info.contains_key(#[trigger] tabs@[x]) && facts@[x]
                        == m.info[tabs@[x]].facts && facts@[x].role !is Start
                        && m.info[tabs@[x]].group == g && !m1.info.contains_key(tabs@[x]),
                into_len == m.tabs(into).len(),
                index <= into_len,
                into_start ==> base == 0 && j >= 1,
                !into_start ==> base == index,
                rest == (if into_start {
                    m1.info.dom().remove(into_first)
                } else {
                    m1.info.dom()
                }),
                self@.is_group(into),
                self@.tabs(into) == (if into_start {
                    tabs@.take(j as int)
                } else {
                    m.tabs(into).take(index as int) + tabs@.take(j as int) + m.tabs(into).skip(
                        index as int,
                    )
                }),
                self@.nodes[into] == (NodeModel {
                    kind: KindModel::TabGroup {
                        panels: self@.tabs(into),
                        active: self@.nodes[into].kind->active,
                        collapsed: m1.nodes[into].kind->collapsed,
                    },
                    ..m1.nodes[into]
                }),
                self@.nodes == m1.nodes.insert(into, self@.nodes[into]),
                m1.nodes.contains_key(into),
                self@.info.contains_key(self@.tabs(into)[0]),
                self@.info[self@.tabs(into)[0]].facts.role !is Start,
                self@.info.dom() == rest.union(seq_set(tabs@.take(j as int))),
                forall|x: int|
                    0 <= x < j ==> self@.info[#[trigger] tabs@[x]] == (PanelInfoModel {
                        facts: facts@[x],
                        opened_by: None,
                        group: into,
                    }),
                forall|q: PanelId| #[trigger]
                    m1.info.contains_key(q) && self@.info.contains_key(q) ==> self@.info[q]
                        == m1.info[q],
                self@.roots == m1.roots,
                self@.dock_size == m1.dock_size,
                self@.dock_visibility == m1.dock_visibility,
                self@.links == m1.links,
                self@.focus == m1.focus,
                self@.zoomed == m1.zoomed,
                self@.mru == m1.mru,
            decreases tabs@.len() - j,
        {
            let ghost before = self@;
            let _cur_len = self.tab_count(into);
            proof {
                lemma_push_contains(tabs@.take(j as int), tabs@[j as int]);
                assert(tabs@.take(j as int + 1) =~= tabs@.take(j as int).push(tabs@[j as int]));
                before.lemma_node(into);
                if tabs@.take(j as int).contains(tabs@[j as int]) {
                    let x = choose|x: int|
                        0 <= x < tabs@.take(j as int).len() && tabs@.take(j as int)[x]
                            == tabs@[j as int];
                    assert(tabs@[x] == tabs@[j as int]);
                }
                assert(!before.info.contains_key(tabs@[j as int])) by {
                    assert(!before.info.dom().contains(tabs@[j as int]));
                }
                assert(base + j <= _cur_len);
            }
            self.add_panel(into, base + j, get(&tabs, j), get(&facts, j), 0);
            proof {
                let t = tabs@.take(j as int);
                if into_start {
                    assert(t.insert(j as int, tabs@[j as int]) =~= tabs@.take(j as int + 1));
                } else {
                    let left = m.tabs(into).take(index as int);
                    let right = m.tabs(into).skip(index as int);
                    assert((left + t + right).insert(index + j, tabs@[j as int]) =~= left
                        + tabs@.take(j as int + 1) + right);
                }
                assert(self@.info.dom() =~= rest.union(seq_set(tabs@.take(j as int + 1))));
                assert(self@.tabs(into)[0] == before.tabs(into)[0] || self@.tabs(into)[0]
                    == tabs@[j as int]);
                assert forall|x: int| 0 <= x < j + 1 implies self@.info[#[trigger] tabs@[x]] == (
                PanelInfoModel { facts: facts@[x], opened_by: None, group: into }) by {
                    if x < j {
                        assert(tabs@[x] != tabs@[j as int]);
                    }
                }
                assert(self@.nodes =~= m1.nodes.insert(into, self@.nodes[into]));
            }
            j += 1;
        }
        proof {
            assert(tabs@.take(tabs@.len() as int) =~= tabs@);
            self@.lemma_node(into);
            m.lemma_node(g);
        }
        let _now_len = self.tab_count(into);
        proof {
            assert(a < tabs@.len());
            assert(!into_start ==> index + a < _now_len);
        }
        let act: usize = if into_start {
            a
        } else {
            index + a
        };
        self.activate(into, act);
        let ghost m2 = self@;
        proof {
            assert(m2.nodes =~= m1.nodes.insert(
                into,
                NodeModel {
                    kind: KindModel::TabGroup {
                        panels: joined_tabs(m, g, into, index as int),
                        active: joined_active(m, g, into, index as int),
                        collapsed: m1.nodes[into].kind->collapsed,
                    },
                    ..m1.nodes[into]
                },
            ));
        }
        self.finish(into, Some(g), Some(into), false);
        proof {
            lemma_join_group_post(
                m,
                m1,
                m2,
                self@,
                g,
                into,
                index as int,
                tabs@,
                facts@,
                next_panel as nat,
                start_key,
                start,
            );
        }
        Ok(start)
    }
}

/// LT-5: whether `split`'s rules allow a new group beside `target` does not
/// depend on any region but `target`'s own.
proof fn lemma_split_fits_outside(
    m: LayoutModel,
    m1: LayoutModel,
    target: NodeId,
    axis: Axis,
    r: Region,
)
    requires
        m.core(),
        m.is_group(target),
        same_outside(m, m1, r),
    ensures
        m.nodes[target].region != r ==> split_fits(m1, target, axis) == split_fits(m, target, axis),
{
    m.lemma_node(target);
    if m.nodes[target].parent is Some {
        m.lemma_node(m.nodes[target].parent.unwrap());
    }
}

/// Whether a new group fits beside `target` once `p` has left its group,
/// and why it does not, is told by the nodes [`without_vacated`] keeps: the group `p` left
/// is no split, so no check reads what is left in it.
proof fn lemma_beside_err_taken(
    m: LayoutModel,
    m1: LayoutModel,
    p: PanelId,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
    removed: Option<NodeId>,
    target: NodeId,
    axis: Axis,
    e: EditError,
)
    requires
        m.wf(),
        m.info.contains_key(p),
        m.is_group(target),
        taken_out(m, m1, p, next, start_key, start, removed),
    ensures
        split_fits(m1, target, axis) == split_fits(without_vacated(m, p), target, axis),
        beside_err(m1, target, axis, e) == beside_err(without_vacated(m, p), target, axis, e),
{
    m.lemma_panel(p);
    m.lemma_node(target);
}

/// A plan that was sound before panel `p` left its group can still be
/// carried out afterwards.
proof fn lemma_plan_now(
    m: LayoutModel,
    m1: LayoutModel,
    p: PanelId,
    plan: Plan,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
    removed: Option<NodeId>,
)
    requires
        m.wf(),
        m1.core(),
        m.info.contains_key(p),
        m.info[p].facts.role !is Start,
        plan_ok(m, p, plan),
        !(plan is Noop),
        taken_out(m, m1, p, next, start_key, start, removed),
    ensures
        plan_now(m1, plan, m.info[p].group),
{
    let g1 = m.info[p].group;
    m.lemma_panel(p);
    match plan {
        Plan::Into(g2, idx) => {
            assert(m.is_group(g2));
        },
        Plan::Reorder(idx) => {
            assert(m.is_group(g1));
            assert(m1.is_group(g1));
            let i = m.tabs(g1).index_of(p);
            let x = choose|x: int| 0 <= x < m.tabs(g1).len() && m.tabs(g1)[x] == p;
            assert(i == x);
            lemma_remove_props(m.tabs(g1), i);
            m1.lemma_tab(g1, 0);
            let y = m1.tabs(g1)[0];
            assert(m.tabs(g1).contains(y));
            let k = choose|k: int| 0 <= k < m.tabs(g1).len() && m.tabs(g1)[k] == y;
            m.lemma_tab(g1, k);
        },
        Plan::Beside(g2, _, _) => {
            assert(m.is_group(g2));
        },
        Plan::NewDock(d) => {
            assert(!m1.roots.contains_key(d));
        },
        Plan::Noop => {},
    }
}

/// Where `move` puts the panel, and what it leaves of focus history, zoom
/// and docks, from its steps: `m1` after `p` left its group, `m2` after it
/// arrived in `q`, `m3` after repair.
proof fn lemma_move_arrived(
    m: LayoutModel,
    m1: LayoutModel,
    m2: LayoutModel,
    m3: LayoutModel,
    p: PanelId,
    plan: Plan,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
    removed: Option<NodeId>,
    q: NodeId,
)
    requires
        m.wf(),
        m1.core(),
        m2.core(),
        m.info.contains_key(p),
        plan_ok(m, p, plan),
        !(plan is Noop),
        taken_out(m, m1, p, next, start_key, start, removed),
        put_in_post(m1, m2, p, m.info[p].facts, plan, m.info[p].group, q),
        m3.nodes == m2.nodes,
        m3.roots == m2.roots,
        m3.dock_size == m2.dock_size,
        m3.focus == q,
        m3.dock_visibility == shown_for(m2, q),
        m3.zoomed == zoom_after(m2, q),
        m3.mru == mru_after(m2, q),
    ensures
        arrived(over(m, nodes_without(m, p, start)), m3, p, plan, m.info[p].group, q),
        rest_arrived(m, m3),
{
    let g1 = m.info[p].group;
    let left = over(m, nodes_without(m, p, start));
    m.lemma_panel(p);
    match plan {
        Plan::Into(g2, _) => {
            m.lemma_node(g2);
        },
        Plan::Reorder(_) => {
            m1.lemma_node(g1);
            m1.lemma_tab(g1, 0);
        },
        Plan::Beside(g2, axis, side) => {
            lemma_nodes_alone(m1, left, m3, g2, q, axis, side, tabs_of_one(p));
        },
        _ => {},
    }
    // No dock but the one `p` left loses its tree.
    m1.lemma_roots();
    assert forall|d: Region| #[trigger] m1.roots.contains_key(d) implies m2.roots.contains_key(
        d,
    ) by {
        let x = m1.roots[d];
        m2.lemma_region_root(x);
    }
    assert(m2.dock_visibility =~= docks_left(m, m2)) by {
        m.lemma_node(g1);
        if m.nodes[g1].parent is Some {
            // The region `p` left still has a node: the group, or the
            // sibling that took its space.
            let s = m.nodes[g1].parent.unwrap();
            m.lemma_node(s);
            m.lemma_child(s, heir_index(m.children(s).index_of(g1)));
            let x = if removed is Some {
                m.children(s)[heir_index(m.children(s).index_of(g1))]
            } else {
                g1
            };
            reveal(nodes_after_removal);
            assert(m1.nodes.contains_key(x) && m1.nodes[x].region == m.nodes[g1].region);
            m1.lemma_region_root(x);
        } else if removed is None {
            m1.lemma_region_root(g1);
        }
    }
    lemma_finish_rest(m, m2, m3);
}

/// The account of `move` from its steps: `m1` after `p` left its group,
/// `m2` after it arrived in `q`, `m3` after repair.
proof fn lemma_move_post(
    m: LayoutModel,
    m1: LayoutModel,
    m2: LayoutModel,
    m3: LayoutModel,
    p: PanelId,
    plan: Plan,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
    removed: Option<NodeId>,
    replacement: Option<NodeId>,
    q: NodeId,
)
    requires
        m.wf(),
        m.panels_below(next),
        m.info.contains_key(p),
        m.info[p].facts.role !is Start,
        plan_ok(m, p, plan),
        !(plan is Noop),
        taken_out(m, m1, p, next, start_key, start, removed),
        put_in_post(m1, m2, p, m.info[p].facts, plan, m.info[p].group, q),
        m1.core(),
        m2.core(),
        replacement == vacated_target(m, p),
        m3.nodes == m2.nodes,
        m3.roots == m2.roots,
        m3.dock_size == m2.dock_size,
        info_kept(m2, m3),
        marks_finished(m2, m3),
        m3.focus == q,
        m3.links == repaired_links(m3, m2.links, removed, replacement, false),
        m3.dock_visibility == shown_for(m2, q),
        m3.zoomed == zoom_after(m2, q),
        m3.mru == mru_after(m2, q),
    ensures
        move_post(m, m3, p, plan, next, start_key, start),
        m3.panels_below(next + one_more(start)),
{
    let g1 = m.info[p].group;
    m.lemma_panel(p);
    m.lemma_region_root(g1);
    m2.lemma_region_root(q);
    assert(m3.info.dom() =~= m2.info.dom());
    assert(m3.info.contains_key(p));
    assert(m3.info[p].group == q);
    match plan {
        Plan::Into(g2, idx) => {
            m.lemma_node(g2);
            m.lemma_tab(g2, 0);
            let first = m.tabs(g2)[0];
            assert(m1.info.contains_key(first));
            assert(m1.tabs(g2) == m.tabs(g2));
        },
        Plan::Reorder(idx) => {
            assert(m1.tabs(g1) == m.tabs(g1).remove(m.tabs(g1).index_of(p)));
        },
        _ => {},
    }
    assert forall|x: PanelId| #[trigger] m3.info.contains_key(x) implies m.info.contains_key(x)
        || Some(x) == start by {
        assert(m2.info.dom().contains(x));
        if x != p {
            assert(m1.info.contains_key(x));
        }
    }
    assert forall|x: PanelId| #[trigger] m.info.contains_key(x) implies m3.info.contains_key(x) || (
    m.info[x].facts.role is Start && m.info[x].group == m3.info[p].group) by {
        if x != p {
            assert(m1.info.contains_key(x));
            if m2.info.contains_key(x) {
                assert(m3.info.dom().contains(x));
            }
        }
    }
    assert(facts_stay(m, m3)) by {
        assert forall|x: PanelId| #[trigger]
            m.info.contains_key(x) && m3.info.contains_key(x) implies m3.info[x].facts
            == m.info[x].facts by {
            assert(m2.info.dom().contains(x));
            if x != p {
                assert(m1.info.contains_key(x));
            }
        }
    }
    lemma_marks_held(m, m2, m3);
    assert forall|x: PanelId| #[trigger]
        m.info.contains_key(x) && m3.info.contains_key(x) && x != p implies m3.info[x].group
        == m.info[x].group && m3.info[x].opened_by == m.info[x].opened_by by {
        assert(m2.info.dom().contains(x));
        assert(m1.info.contains_key(x));
    }
    if start is Some {
        let s = start.unwrap();
        assert(m1.info.contains_key(s));
        assert(m.is_group(g1));
        assert(m1.is_group(g1));
        assert(m1.nodes.contains_key(g1));
        assert(m2.info.contains_key(s));
        assert(m3.info.dom().contains(s));
    }
    lemma_move_arrived(m, m1, m2, m3, p, plan, next, start_key, start, removed, q);
    assert forall|x: PanelId| #[trigger] m3.info.contains_key(x) implies (x.spec_raw() as nat)
        < next + one_more(start) by {
        if m.info.contains_key(x) {
        } else {
            assert(Some(x) == start);
        }
    }
}

/// Once the panels of `g` have left, they and the plan are as
/// `put_group_in` needs them.
proof fn lemma_group_ready(
    m: LayoutModel,
    m1: LayoutModel,
    g: NodeId,
    tabs: Seq<PanelId>,
    facts: Seq<PanelFacts>,
    plan: Plan,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
)
    requires
        m.wf(),
        m.is_group(g),
        tabs == m.tabs(g),
        facts.len() == tabs.len(),
        forall|i: int|
            0 <= i < tabs.len() ==> m.info.contains_key(#[trigger] tabs[i]) && facts[i]
                == m.info[tabs[i]].facts,
        m.info[tabs[0]].facts.role !is Start,
        group_plan_ok(m, g, plan),
        !(plan is Noop),
        group_taken(m, m1, g, next, start_key, start),
    ensures
        forall|i: int| 0 <= i < tabs.len() ==> !m1.info.contains_key(#[trigger] tabs[i]),
        forall|i: int| 0 <= i < tabs.len() ==> (#[trigger] facts[i]).role !is Start,
        match plan {
            Plan::Beside(t, _, _) => m1.is_group(t),
            Plan::NewDock(d) => d !is Centre && !m1.roots.contains_key(d),
            _ => false,
        },
{
    assert forall|i: int| 0 <= i < tabs.len() implies !m1.info.contains_key(#[trigger] tabs[i]) by {
        m.lemma_tab(g, i);
    }
    assert forall|i: int| 0 <= i < tabs.len() implies (#[trigger] facts[i]).role !is Start by {
        m.lemma_tab(g, i);
    }
}

/// Whether a new group fits beside `t` once `g`'s panels have left is told
/// by the nodes [`without_group`] keeps: a `g` that stays with the start
/// panel is no split, so no check reads it.
proof fn lemma_group_gone_fits(
    m: LayoutModel,
    m1: LayoutModel,
    g: NodeId,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
    t: NodeId,
    axis: Axis,
    e: EditError,
)
    requires
        m.wf(),
        m.is_group(g),
        m.is_group(t),
        t != g,
        group_taken(m, m1, g, next, start_key, start),
    ensures
        split_fits(m1, t, axis) == split_fits(without_group(m, g), t, axis),
        beside_err(m1, t, axis, e) == beside_err(without_group(m, g), t, axis, e),
{
    m.lemma_node(t);
    if start is Some {
        reveal(nodes_after_removal);
    }
}

/// The account of `move_group` from its steps: `m1` after `g`'s panels
/// left, `m3` after they arrived as the new group `h`, `m4` after repair.
proof fn lemma_move_group_post(
    m: LayoutModel,
    m1: LayoutModel,
    m3: LayoutModel,
    m4: LayoutModel,
    g: NodeId,
    tabs: Seq<PanelId>,
    facts: Seq<PanelFacts>,
    plan: Plan,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
    h: NodeId,
)
    requires
        m.wf(),
        m.panels_below(next),
        m.is_group(g),
        tabs == m.tabs(g),
        facts.len() == tabs.len(),
        forall|i: int|
            0 <= i < tabs.len() ==> m.info.contains_key(#[trigger] tabs[i]) && facts[i]
                == m.info[tabs[i]].facts && m.info[tabs[i]].group == g,
        group_plan_ok(m, g, plan),
        !(plan is Noop),
        group_taken(m, m1, g, next, start_key, start),
        group_put(m1, m3, tabs, facts, m.nodes[g].kind->active, plan, h),
        // LT-10: a node that went with `g`, or `g`, is not used again.
        forall|n: NodeId| #[trigger]
            m3.nodes.contains_key(n) && m.nodes.contains_key(n) ==> m1.nodes.contains_key(n),
        m4.nodes == m3.nodes,
        m4.roots == m3.roots,
        m4.dock_size == m3.dock_size,
        info_kept(m3, m4),
        marks_finished(m3, m4),
        m4.links == repaired_links(m4, m3.links, Some(g), Some(h), false),
        m4.focus == h,
        m4.zoomed == zoom_after(m3, h),
        m4.mru == mru_after(m3, h),
        m4.dock_visibility == shown_for(m3, h),
    ensures
        move_group_post(m, m4, g, plan, next, start_key, start),
        m4.panels_below(next + one_more(start)),
{
    assert(m4.info.dom() =~= m3.info.dom());
    assert forall|q: PanelId| #[trigger] m.info.contains_key(q) implies m4.info.contains_key(q)
        && m4.info[q].facts == m.info[q].facts && m4.info[q].group == (if m.info[q].group == g {
        h
    } else {
        m.info[q].group
    }) && m3.info.contains_key(q) && m3.info[q].facts == m.info[q].facts && m3.info[q].opened_by
        == (if m.info[q].group == g {
        None
    } else {
        m.info[q].opened_by
    }) by {
        m.lemma_panel(q);
        if m.info[q].group == g {
            let i = choose|i: int| 0 <= i < tabs.len() && tabs[i] == q;
            assert(tabs[i] == q);
            assert(seq_set(tabs).contains(q));
            assert(m3.info.dom().contains(q));
        } else {
            assert(m1.info.contains_key(q));
            assert(m3.info.dom().contains(q));
        }
        assert(m4.info.dom().contains(q));
    }
    lemma_marks_held(m, m3, m4);
    assert forall|q: PanelId| #[trigger] m4.info.contains_key(q) implies m.info.contains_key(q)
        || Some(q) == start by {
        assert(m3.info.dom().contains(q));
        if seq_set(tabs).contains(q) {
            let i = choose|i: int| 0 <= i < tabs.len() && tabs[i] == q;
        } else {
            assert(m1.info.contains_key(q));
        }
    }
    if start is Some {
        let s = start.unwrap();
        assert(m1.info.contains_key(s));
        assert(m3.info.dom().contains(s));
        assert(m4.info.dom().contains(s));
        assert(m3.info[s] == m1.info[s]);
    }
    let from = m.nodes[g].region;
    let to = m4.nodes[h].region;
    let left = without_group(m, g);
    assert(!m.nodes.contains_key(h));
    assert(m4.zoomed is None);
    m.lemma_region_root(g);
    if start is Some {
        reveal(nodes_after_removal);
        assert(m1.is_group(g));
    }
    assert forall|x: NodeId| #[trigger] left.nodes.contains_key(x) implies m1.nodes.contains_key(x)
        && m1.nodes[x] == left.nodes[x] by {}
    assert forall|x: NodeId| #[trigger] left.is_group(x) implies m4.is_group(x) && m4.nodes[x].kind
        == left.nodes[x].kind by {
        assert(m1.is_group(x));
    }
    match plan {
        Plan::Beside(t, axis, _) => {
            assert(m.is_group(t));
            m.lemma_node(t);
            if m.nodes[g].parent is None && m.nodes[t].region == from {
                // `g` is all of its region, so `t` is not in it.
                m.lemma_root_group_alone(g, t);
            }
            lemma_group_gone_fits(m, m1, g, next, start_key, start, t, axis, EditError::Full);
            assert forall|x: NodeId| #[trigger]
                left.is_split(x) && left.nodes[t].parent != Some(x) implies m4.nodes.contains_key(x)
                && m4.nodes[x] == left.nodes[x] by {
                assert(m1.is_split(x));
            }
            assert forall|x: NodeId| #[trigger] m4.is_split(x) implies left.is_split(x)
                || m4.nodes[t].parent == Some(x) by {
                assert(m3.is_split(x));
                if m1.is_split(x) {
                    assert(x != g);
                }
            }
            assert(beside_frame(left, m4, t));
        },
        _ => {},
    }
    assert(m4.roots.contains_key(from) <==> !(m.nodes[g].parent is None && from !is Centre));
    assert forall|d: Region| d != from && d != to implies #[trigger] same_root(m, m4, d) by {
        match d {
            Region::Centre => {},
            Region::Left => {},
            Region::Right => {},
            Region::Bottom => {},
        }
    }
    assert forall|x: PanelId| #[trigger] m4.info.contains_key(x) implies (x.spec_raw() as nat)
        < next + one_more(start) by {
        if m.info.contains_key(x) {
        } else {
            assert(Some(x) == start);
        }
    }
}

/// The account of `join_group` from its steps: `m1` after `g`'s panels
/// left, `m2` after they joined `into`, `m3` after repair.
proof fn lemma_join_group_post(
    m: LayoutModel,
    m1: LayoutModel,
    m2: LayoutModel,
    m3: LayoutModel,
    g: NodeId,
    into: NodeId,
    index: int,
    tabs: Seq<PanelId>,
    facts: Seq<PanelFacts>,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
)
    requires
        m.wf(),
        m.panels_below(next),
        m.is_group(g),
        m.is_group(into),
        g != into,
        start_of(m, g) is None,
        0 <= index <= m.tabs(into).len(),
        tabs == m.tabs(g),
        facts.len() == tabs.len(),
        forall|i: int|
            0 <= i < tabs.len() ==> m.info.contains_key(#[trigger] tabs[i]) && facts[i]
                == m.info[tabs[i]].facts && m.info[tabs[i]].group == g && !m1.info.contains_key(
                tabs[i],
            ),
        group_taken(m, m1, g, next, start_key, start),
        m2.nodes == m1.nodes.insert(
            into,
            NodeModel {
                kind: KindModel::TabGroup {
                    panels: joined_tabs(m, g, into, index),
                    active: joined_active(m, g, into, index),
                    collapsed: m1.nodes[into].kind->collapsed,
                },
                ..m1.nodes[into]
            },
        ),
        m2.info.dom() == (if replaces_start(m, into) {
            m1.info.dom().remove(m.tabs(into)[0])
        } else {
            m1.info.dom()
        }).union(seq_set(tabs)),
        forall|i: int|
            0 <= i < tabs.len() ==> m2.info[#[trigger] tabs[i]] == (PanelInfoModel {
                facts: facts[i],
                opened_by: None,
                group: into,
            }),
        forall|q: PanelId| #[trigger]
            m1.info.contains_key(q) && m2.info.contains_key(q) ==> m2.info[q] == m1.info[q],
        m2.roots == m1.roots,
        m2.dock_size == m1.dock_size,
        m2.dock_visibility == m1.dock_visibility,
        m2.links == m1.links,
        m2.zoomed == m1.zoomed,
        m2.mru == m1.mru,
        m3.nodes == m2.nodes,
        m3.roots == m2.roots,
        m3.dock_size == m2.dock_size,
        info_kept(m2, m3),
        marks_finished(m2, m3),
        m3.links == repaired_links(m3, m2.links, Some(g), Some(into), false),
        m3.focus == into,
        m3.zoomed == zoom_after(m2, into),
        m3.mru == mru_after(m2, into),
        m3.dock_visibility == shown_for(m2, into),
    ensures
        join_group_post(m, m3, g, into, index, next, start_key, start),
        m3.panels_below(next + one_more(start)),
{
    let from = m.nodes[g].region;
    let first = m.tabs(into)[0];
    m.lemma_node(g);
    m.lemma_node(into);
    m.lemma_tab(into, 0);
    if m.nodes[g].parent is None && m.nodes[into].region == from {
        // `g` is all of its region, so `into` is not in it.
        m.lemma_root_group_alone(g, into);
    }
    assert(m1.is_group(into));
    assert(m1.nodes[into].region == m.nodes[into].region);
    if start is Some {
        reveal(nodes_after_removal);
        assert(m1.is_group(g));
    }
    // The tab that was active in `g` is active in `into`.

    let a = m.nodes[g].kind->active as int;
    if !replaces_start(m, into) {
        let jt = joined_tabs(m, g, into, index);
        assert(jt[index + a] == tabs[a]);
    }
    assert(m3.focused_panel() == m.tabs(g)[a]);
    // The other groups, and the regions the join does not touch.
    assert forall|x: NodeId| #[trigger] m.is_group(x) && x != g && x != into implies m3.is_group(x)
        && m3.tabs(x) == m.tabs(x) && m3.nodes[x].kind->active == m.nodes[x].kind->active
        && m3.nodes[x].region == m.nodes[x].region by {
        assert(m1.is_group(x));
    }
    assert forall|n: NodeId| #[trigger]
        m.nodes.contains_key(n) && m.nodes[n].region != from && m.nodes[n].region
            != m.nodes[into].region implies m3.nodes.contains_key(n) && m3.nodes[n]
        == m.nodes[n] by {
        assert(m1.nodes.contains_key(n));
    }
    assert forall|d: Region| d != from implies #[trigger] same_root(m, m3, d) by {
        match d {
            Region::Centre => {},
            Region::Left => {},
            Region::Right => {},
            Region::Bottom => {},
        }
    }
    // The panels.
    assert forall|q: PanelId| #[trigger]
        m3.info.dom().contains(q) <==> joined_panels(m, into, start).contains(q) by {
        if seq_set(tabs).contains(q) {
            let i = choose|i: int| 0 <= i < tabs.len() && tabs[i] == q;
            assert(tabs[i] == q);
        }
        if m.info.contains_key(q) {
            m.lemma_panel(q);
            if m.info[q].group == g {
                let i = choose|i: int| 0 <= i < tabs.len() && tabs[i] == q;
                assert(tabs[i] == q);
                assert(seq_set(tabs).contains(q));
            }
        }
        if start == Some(q) {
            assert(m1.info.contains_key(q));
        }
    }
    assert(m3.info.dom() =~= joined_panels(m, into, start));
    assert forall|o: PanelId| #[trigger] m.info.contains_key(o) implies (m2.info.contains_key(o)
        && m2.info[o].facts == m.info[o].facts) || (!m2.info.contains_key(o)
        && m.info[o].facts.role is Start) by {
        m.lemma_panel(o);
        if m.info[o].group == g {
            let i = choose|i: int| 0 <= i < tabs.len() && tabs[i] == o;
            assert(tabs[i] == o);
            assert(seq_set(tabs).contains(o));
        } else {
            assert(m1.info.contains_key(o));
            if m2.info.contains_key(o) {
            } else {
                assert(o == first);
            }
        }
    }
    lemma_marks_held(m, m2, m3);
    assert forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && m3.info.contains_key(q) implies m3.info[q] == (if m.info[q].group
        == g {
        PanelInfoModel { facts: m.info[q].facts, opened_by: None, group: into }
    } else {
        m.info[q]
    }) by {
        assert(m2.info.contains_key(q));
        if m.info[q].group == g {
            m.lemma_panel(q);
            let i = choose|i: int| 0 <= i < tabs.len() && tabs[i] == q;
            assert(tabs[i] == q);
            assert(m2.info[q].opened_by is None);
        } else {
            assert(m1.info.contains_key(q));
            assert(m2.info[q] == m.info[q]);
        }
    }
    if start is Some {
        let s = start.unwrap();
        assert(m1.info.contains_key(s));
        assert(s != first);
        assert(!seq_set(tabs).contains(s));
        assert(m2.info.contains_key(s));
        assert(m2.info[s] == m1.info[s]);
        assert(m3.info[s] == m2.info[s]);
    }
    assert forall|x: PanelId| #[trigger] m3.info.contains_key(x) implies (x.spec_raw() as nat)
        < next + one_more(start) by {
        if m.info.contains_key(x) {
        } else {
            assert(joined_panels(m, into, start).contains(x));
        }
    }
}

} // verus!
