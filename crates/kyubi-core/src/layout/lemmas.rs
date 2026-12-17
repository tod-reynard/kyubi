// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The property lemmas of the workspace layout, named for the properties
//! of docs/verification.md, component 1. Each states a numbered property
//! as it follows from the type invariant, or from the contract of the edit
//! that carries it. LT-2 (an edit that fails changes nothing) and LT-10 (a
//! stale ID makes an edit fail) are clauses of every public edit's
//! `ensures` and have no lemma of their own.
#[cfg(verus_only)]
use super::edit::*;
#[cfg(verus_only)]
use super::focus::*;
#[cfg(verus_only)]
use super::geometry::*;
#[cfg(verus_only)]
use super::keyboard::*;
#[cfg(verus_only)]
use super::local::*;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::moves::*;
#[cfg(verus_only)]
use super::ops::*;
#[cfg(verus_only)]
use super::pick::*;
#[cfg(verus_only)]
use super::read::*;
#[cfg(verus_only)]
use super::relocate::*;
#[cfg(verus_only)]
use super::repair::*;
#[cfg(verus_only)]
use super::reshape::*;
#[cfg(verus_only)]
use super::trace::*;
#[cfg(verus_only)]
use super::tree::{placed_beside, split_fits};
#[cfg(verus_only)]
use super::util::*;
#[cfg(verus_only)]
use super::*;
use vstd::prelude::*;

verus! {

/// LT-1: a `Layout` is well formed. Every constructor and every edit is
/// checked against this, because well-formedness is the type invariant.
pub proof fn lemma_lt1_layout_is_well_formed(tracked l: &Layout)
    ensures
        l@.wf(),
{
    use_type_invariant(l);
}

/// LT-3: `split` adds exactly one panel, a fresh one, in `group`'s region,
/// and focuses the new tab group that holds it.
pub proof fn lemma_lt3_split_adds_one_panel(
    m: LayoutModel,
    m2: LayoutModel,
    group: NodeId,
    p: PanelId,
    facts: PanelFacts,
    next: nat,
)
    requires
        split_post(m, m2, group, p, facts, next),
    ensures
        !m.panels().contains(p),
        m2.panels() == m.panels().insert(p),
        m2.panel_region(p) == m.region_of(group),
        m2.focus == m2.group_of(p),
{
}

/// LT-3: `insert` adds exactly one panel, a fresh one, to `group`, unless
/// `group` held the start panel, which the new panel then replaces
/// (WF-10).
pub proof fn lemma_lt3_insert_adds_one_panel(
    m: LayoutModel,
    m2: LayoutModel,
    group: NodeId,
    index: int,
    p: PanelId,
    facts: PanelFacts,
    next: nat,
)
    requires
        insert_post(m, m2, group, index, p, facts, next),
    ensures
        !m.panels().contains(p),
        !replaces_start(m, group) ==> m2.panels() == m.panels().insert(p),
        replaces_start(m, group) ==> m2.panels() == m.panels().remove(m.tabs(group)[0]).insert(p),
        m2.group_of(p) == group,
{
}

/// LT-4: `close(p)` removes exactly `p`, and adds one fresh start panel
/// exactly when `p` was the centre's last panel. No other panel is lost.
pub proof fn lemma_lt4_close_removes_exactly_p(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
)
    requires
        close_post(m, m2, p, next, start_key, start),
    ensures
        start is None ==> m2.panels() == m.panels().remove(p),
        start matches Some(s) ==> m2.panels() == m.panels().remove(p).insert(s)
            && !m.panels().contains(s),
        start is Some <==> last_centre_panel(m, p),
{
}

/// LT-4, LT-23: when `close(p)` empties a dock, the dock has no tree and
/// is hidden, and its size is kept.
pub proof fn lemma_lt4_emptied_dock_is_hidden(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
)
    requires
        close_post(m, m2, p, next, start_key, start),
        empties_group(m, p),
        m.nodes[m.info[p].group].parent is None,
    ensures
        !m2.roots.contains_key(m.panel_region(p)),
        m2.dock_visibility[m.panel_region(p)] is Hidden,
        m2.dock_size == m.dock_size,
{
}

/// LT-5: after a `move(p, dest)` that changes anything, the panel is where
/// `dest` says: in the named group for `Into`, alone in a new group in the
/// named group's region for `Beside`, and in the named region for
/// `Region`. A group that was there before is still in the region it was
/// in. The panel has lost its mark, and its group is focused.
pub proof fn lemma_lt5_move_puts_panel_at_dest(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    dest: Dest,
    plan: Plan,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
)
    requires
        plan_meets(m, p, dest, plan),
        !(plan is Noop),
        move_post(m, m2, p, plan, next, start_key, start),
    ensures
        m2.focus == m2.info[p].group,
        m2.info[p].opened_by is None,
        match dest {
            Dest::Into(g2, _) => m2.info[p].group == g2 && m2.nodes[g2].region
                == m.nodes[g2].region,
            Dest::Beside(g2, _) => m2.tabs(m2.info[p].group) == seq![p]
                && m2.nodes[m2.info[p].group].region == m.nodes[g2].region,
            Dest::Region(r) => m2.nodes[m2.info[p].group].region == r,
        },
{
}

/// LT-5, LT-14: after `move`, the panel is in the destination's group, the
/// panel set has lost no panel but a start panel that the moved panel
/// displaced, and has gained only a fresh start panel when the move
/// emptied the centre.
pub proof fn lemma_lt14_move_loses_no_panel(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    plan: Plan,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
)
    requires
        move_post(m, m2, p, plan, next, start_key, start),
    ensures
        m2.panels().contains(p),
        m2.info[p].facts == m.info[p].facts,
        forall|q: PanelId|
            #![trigger m.info[q]]
            m.panels().contains(q) && m.info[q].facts.role !is Start ==> m2.panels().contains(q)
                && m2.info[q].facts == m.info[q].facts,
        forall|q: PanelId| #[trigger]
            m2.panels().contains(q) ==> m.panels().contains(q) || Some(q) == start,
        start is Some <==> last_centre_panel(m, p),
{
    assert forall|q: PanelId|
        #![trigger m.info[q]]
        m.panels().contains(q) && m.info[q].facts.role !is Start implies m2.panels().contains(q)
        && m2.info[q].facts == m.info[q].facts by {
        assert(m.info.contains_key(q));
        assert(m2.info.contains_key(q));
    }
}

/// LT-5: `Region(r)` into a region that has a tree puts the panel in the
/// region's most recent tab group, as the tab after its active one, and
/// focuses it there. A start panel that was the group's only panel gives
/// way to it. (The navigation panel that comes from a dock into the centre
/// is [`lemma_lt5_navigation_panel_lands_beside`].)
pub proof fn lemma_lt5_region_lands_in_most_recent_group(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    r: Region,
    plan: Plan,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
)
    requires
        plan_meets(m, p, Dest::Region(r), plan),
        !(plan is Noop),
        move_post(m, m2, p, plan, next, start_key, start),
        m.roots.contains_key(r),
        !(r is Centre && m.info[p].facts.role is Navigation
            && m.nodes[m.info[p].group].region !is Centre),
        m.nodes[region_group_of(m, r)].kind->active < usize::MAX,
    ensures
        ({
            let t = region_group_of(m, r);
            &&& plan == Plan::Into(t, (m.nodes[t].kind->active + 1) as usize)
            &&& m2.info[p].group == t
            &&& m2.focus == t
            &&& m2.focused_panel() == p
            &&& m2.nodes[t].region == r
            &&& m2.tabs(t) == (if replaces_start(m, t) {
                seq![p]
            } else {
                m.tabs(t).insert(m.nodes[t].kind->active as int + 1, p)
            })
        }),
{
}

/// LT-5: a navigation panel moved by `Region(Centre)` from a dock lands in
/// a new tab group beside the centre's most recent group, on that group's
/// edge nearest the dock it came from. It becomes a tab of that group only
/// when `split`'s rules do not allow the new group.
pub proof fn lemma_lt5_navigation_panel_lands_beside(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    plan: Plan,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
)
    requires
        m.wf(),
        m.info.contains_key(p),
        m.info[p].facts.role is Navigation,
        m.nodes[m.info[p].group].region !is Centre,
        plan_meets(m, p, Dest::Region(Region::Centre), plan),
        move_post(m, m2, p, plan, next, start_key, start),
    ensures
        ({
            let t = region_group_of(m, Region::Centre);
            let edge = dock_edge(m.nodes[m.info[p].group].region).unwrap();
            let h = m2.info[p].group;
            &&& !(plan is Noop)
            &&& m2.focus == h
            &&& m2.nodes[h].region is Centre
            &&& split_fits(m, t, edge.0) ==> plan == Plan::Beside(t, edge.0, edge.1) && h != t
                && m2.tabs(h) == seq![p] && placed_beside(m2, t, h, edge.0, edge.1)
            &&& !split_fits(m, t, edge.0) ==> h == t
        }),
{
    m.lemma_roots();
}

/// LT-5: a move into a region is never refused because a navigation
/// panel's split would not fit: the panel becomes a tab instead. Only a
/// stale or start panel, a spent panel counter or a full arena refuses it.
pub proof fn lemma_lt5_region_move_is_refused_only_for_capacity(
    m: LayoutModel,
    p: PanelId,
    r: Region,
    next: nat,
    e: EditError,
)
    requires
        move_err(m, p, Dest::Region(r), next, e),
    ensures
        e is Stale || e is StartPanel || e is Exhausted || e is Full,
        e !is TooSmall,
        e !is DepthLimit,
        e is Exhausted ==> next == u64::MAX,
{
}

/// LT-5: a move of a tab needs no room. A panel that shares its group moves
/// to any tab index of any live group, its own included, and no error is
/// one `move` may answer: with the tabs A and B, B goes before A. The same
/// holds of a panel that is alone in a dock, and of any panel while the
/// counter is not spent.
pub proof fn lemma_lt5_a_move_to_a_tab_is_not_refused(
    m: LayoutModel,
    p: PanelId,
    g: NodeId,
    idx: usize,
    next: nat,
    e: EditError,
)
    requires
        m.info.contains_key(p),
        m.info[p].facts.role !is Start,
        m.is_group(g),
        idx < m.tabs(g).len(),
        m.tabs(m.info[p].group).len() >= 2 || m.panel_region(p) !is Centre || next < u64::MAX,
    ensures
        !move_err(m, p, Dest::Into(g, idx), next, e),
{
}

/// LT-5: beside a group, a move is judged as `split` is. For a panel that
/// shares its group, whatever `split_fits` allows on the arrangement as it
/// is, only a full arena refuses. A panel alone in its group takes the
/// group with it first, and its weight goes to a sibling, so the room is
/// that of the arrangement `close` would leave.
pub proof fn lemma_lt5_a_move_beside_is_judged_after_the_panel_left(
    m: LayoutModel,
    p: PanelId,
    g: NodeId,
    dir: Direction,
    next: nat,
    e: EditError,
)
    requires
        m.info.contains_key(p),
        m.info[p].facts.role !is Start,
        m.is_group(g),
        next < u64::MAX,
        move_err(m, p, Dest::Beside(g, dir), next, e),
    ensures
        m.tabs(m.info[p].group).len() >= 2 ==> (e is Full <==> split_fits(m, g, dir_axis(dir).0)),
        m.tabs(m.info[p].group).len() == 1 && m.nodes[m.info[p].group].parent is Some ==> (e is Full
            <==> split_fits(
            LayoutModel { nodes: nodes_after_removal(m, m.info[p].group), ..m },
            g,
            dir_axis(dir).0,
        )),
        e is Full || e is TooSmall || e is DepthLimit,
{
}

/// LT-14: `Region(d)` into a dock with no tree makes the panel that dock's
/// single group, focuses it and shows the dock.
pub proof fn lemma_lt14_region_into_empty_dock(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    d: Region,
    plan: Plan,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
)
    requires
        plan_meets(m, p, Dest::Region(d), plan),
        !(plan is Noop),
        !m.roots.contains_key(d),
        move_post(m, m2, p, plan, next, start_key, start),
    ensures
        plan == Plan::NewDock(d),
        m2.roots.contains_key(d),
        m2.roots[d] == m2.info[p].group,
        m2.tabs(m2.roots[d]) == seq![p],
        m2.nodes[m2.roots[d]].region == d,
        m2.focus == m2.roots[d],
        m2.dock_visibility[d] !is Hidden,
{
}

/// LT-14, LT-23: a dock that a move empties has no tree afterwards and is
/// hidden, and keeps its size.
pub proof fn lemma_lt14_emptied_dock_is_hidden(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    plan: Plan,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
)
    requires
        move_post(m, m2, p, plan, next, start_key, start),
        empties_group(m, p),
        m.nodes[m.info[p].group].parent is None,
    ensures
        !m2.roots.contains_key(m.panel_region(p)),
        m2.dock_visibility[m.panel_region(p)] is Hidden,
        m2.dock_size == m.dock_size,
{
}

/// LT-18: the links after a move are exactly what repair makes of the old
/// ones. A link that did not name the group the move removed is kept when
/// it is still sound and cleared when it is not, as a target link from the
/// moved panel to the group it joined is (LT-28). A target link that named
/// the removed group names the group that took its place, if there is one
/// and the link is sound there, and is cleared otherwise. No link joins.
pub proof fn lemma_lt18_move_links_are_repaired(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    plan: Plan,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
    l: Link,
)
    requires
        move_post(m, m2, p, plan, next, start_key, start),
    ensures
        m2.links == repaired_links(m2, m.links, vacated(m, p), vacated_target(m, p), false),
        m.links.contains(l) && !(l is Target && Some(l->Target_to) == vacated(m, p)) ==> (
        m2.links.contains(l) <==> m2.link_ok(l)),
        (l is Target && m.links.contains(l) && Some(l->Target_to) == vacated(m, p)
            && vacated_target(m, p) is Some && m2.link_ok(
            Link::Target { from: l->Target_from, to: vacated_target(m, p).unwrap() },
        )) ==> m2.links.contains(
            Link::Target { from: l->Target_from, to: vacated_target(m, p).unwrap() },
        ),
        m2.links.contains(l) ==> exists|o: Link|
            m.links.contains(o) && #[trigger] repaired_link(
                m2,
                o,
                vacated(m, p),
                vacated_target(m, p),
                false,
            ) == Some(l),
{
    let removed = vacated(m, p);
    let target = vacated_target(m, p);
    if m.links.contains(l) && !(l is Target && Some(l->Target_to) == removed) {
        assert(repaired_link(m2, l, removed, target, false) == (if m2.link_ok(l) {
            Some(l)
        } else {
            None
        }));
        if m2.links.contains(l) {
            let o = choose|o: Link|
                m.links.contains(o) && #[trigger] repaired_link(m2, o, removed, target, false)
                    == Some(l);
            assert(m2.link_ok(l));
        }
    }
    if l is Target && m.links.contains(l) && Some(l->Target_to) == removed && target is Some {
        let x = Link::Target { from: l->Target_from, to: target.unwrap() };
        if m2.link_ok(x) {
            assert(repaired_link(m2, l, removed, target, false) == Some(x));
        }
    }
    if m2.links.contains(l) {
        let o = choose|o: Link|
            m.links.contains(o) && #[trigger] repaired_link(m2, o, removed, target, false) == Some(
                l,
            );
        assert(repaired_link(m2, o, removed, target, false) == Some(l));
    }
}

/// LT-18: the group that `close` moves the target links of a removed group
/// to is the one LT-18 names: the sibling that took the group's weight if
/// that is a tab group, else that sibling's tab group nearest the removed
/// one. It is the same whether it is read before the removal or after.
pub proof fn lemma_lt18_repair_target_is_the_heirs_nearest_group(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
)
    requires
        m.wf(),
        m.info.contains_key(p),
        close_post(m, m2, p, next, start_key, start),
        close_frame(m, m2, p),
        empties_group(m, p),
    ensures
        repair_target(m, m2, m.info[p].group) == heir_target(m, m.info[p].group),
        m2.links == repaired_links(
            m2,
            m.links,
            Some(m.info[p].group),
            heir_target(m, m.info[p].group),
            true,
        ),
{
    let g = m.info[p].group;
    m.lemma_panel(p);
    if m.nodes[g].parent is Some {
        lemma_heir_edge_kept(m, g, m.children(m.nodes[g].parent.unwrap()).index_of(g) > 0);
    }
}

/// LT-4: the closed-list entries of a group's panels follow tab order:
/// when none of them is a start panel, there is one entry per panel, with
/// that panel's facts, the group and the tab index it closed at.
pub proof fn lemma_lt4_entries_follow_tab_order(
    m: LayoutModel,
    g: NodeId,
    tabs: Seq<PanelId>,
    index: usize,
    i: int,
)
    requires
        0 <= i < tabs.len(),
        forall|j: int| 0 <= j < tabs.len() ==> m.info[#[trigger] tabs[j]].facts.role !is Start,
    ensures
        entries_at(m, g, tabs, index).len() == tabs.len(),
        entries_at(m, g, tabs, index)[i] == (ClosedPanel {
            facts: m.info[tabs[i]].facts,
            group: g,
            index,
        }),
    decreases tabs.len(),
{
    let d = tabs.drop_last();
    assert forall|j: int| 0 <= j < d.len() implies m.info[#[trigger] d[j]].facts.role !is Start by {
        assert(d[j] == tabs[j]);
    }
    assert(tabs.last() == tabs[tabs.len() - 1]);
    if d.len() > 0 {
        lemma_lt4_entries_follow_tab_order(
            m,
            g,
            d,
            index,
            if i < d.len() {
                i
            } else {
                0
            },
        );
    }
}

/// LT-4: the panel an edit closed last is at the front of the closed list.
pub proof fn lemma_lt4_last_closed_is_at_the_front(
    closed: Seq<ClosedPanel>,
    entries: Seq<ClosedPanel>,
)
    requires
        entries.len() > 0,
    ensures
        closed_all(closed, entries)[0] == entries.last(),
{
}

/// LT-4: `close_group(g)` moves focus as `close` does when it removes a
/// group. Focus that was elsewhere stays. Focus that was on `g` goes to
/// the most recent live group of `g`'s region in the focus history, else
/// to the first tab group of the sibling that took `g`'s space; from a
/// dock that `g` left empty, to the most recent live group of any region,
/// else the centre's first tab group. The centre's only group stays, with
/// a start panel, and focus does not move.
pub proof fn lemma_lt4_close_group_moves_focus_as_close(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    next: nat,
    next2: nat,
)
    requires
        group_closed(m, m2, g, next, next2),
    ensures
        m.focus != g ==> m2.focus == m.focus,
        centre_only(m, g) ==> m2.focus == m.focus && m2.is_group(g) && next2 == next + 1,
        !centre_only(m, g) ==> m2.focus == focus_after_removal(m, m2, g) && !m2.nodes.contains_key(
            g,
        ) && next2 == next,
        m.focus == g && m.nodes[g].parent is Some ==> m2.nodes[m2.focus].region
            == m.nodes[g].region,
{
}

/// LT-4: `close_other_tabs(g)` leaves `g` with its active panel alone and
/// focus where it was, and records the other tabs in tab order: those
/// before the active one at tab index 0, those after it at tab index 1.
pub proof fn lemma_lt4_close_other_tabs_keeps_the_active_tab(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    next: nat,
    next2: nat,
)
    requires
        other_tabs_closed(m, m2, g, next, next2),
    ensures
        m2.tabs(g) == seq![m.tabs(g)[m.nodes[g].kind->active as int]],
        m2.focus == m.focus,
        m2.mru == m.mru,
        next2 == next,
        forall|n: NodeId| #[trigger]
            m.nodes.contains_key(n) && n != g ==> m2.nodes[n] == m.nodes[n],
        other_tabs_entries(m, g) == entries_at(
            m,
            g,
            m.tabs(g).take(m.nodes[g].kind->active as int),
            0,
        ) + entries_at(m, g, m.tabs(g).skip(m.nodes[g].kind->active as int + 1), 1),
{
}

/// LT-4: after `close_others(g)`, focus that was in `g`'s region is on
/// `g`, and focus that was in another region has not moved.
pub proof fn lemma_lt4_close_others_leaves_focus_on_the_group(m: LayoutModel, g: NodeId)
    ensures
        m.nodes[m.focus].region == m.nodes[g].region ==> focus_after_others(m, g) == g,
        m.nodes[m.focus].region != m.nodes[g].region ==> focus_after_others(m, g) == m.focus,
{
}

/// LT-18: in an edit that closes several panels, the links after each
/// close are what repair makes of the links before it, exactly as LT-18
/// says for `close`: nothing else changes them along the way.
pub proof fn lemma_lt18_multi_close_repairs_links_at_each_step(
    t: CloseTrace,
    m: LayoutModel,
    m2: LayoutModel,
    victims: Seq<PanelId>,
    next: nat,
    next2: nat,
    key: ContextKey,
    i: int,
)
    requires
        closes_in_order(t, m, m2, victims, next, next2, key),
        0 <= i < victims.len(),
    ensures
        ({
            let c = t.mids[i];
            let c2 = t.mids[i + 1];
            let p = victims[i];
            let g = c.info[p].group;
            &&& c.wf()
            &&& c.info.contains_key(p)
            &&& close_post(c, c2, p, t.nexts[i], key, t.starts[i])
            &&& c2.links == (if empties_group(c, p) {
                repaired_links(c2, c.links, Some(g), heir_target(c, g), true)
            } else {
                repaired_links(c2, c.links, None, None, true)
            })
        }),
{
    assert(close_step(t, victims, key, i));
    let c = t.mids[i];
    let p = victims[i];
    if empties_group(c, p) {
        lemma_lt18_repair_target_is_the_heirs_nearest_group(
            c,
            t.mids[i + 1],
            p,
            t.nexts[i],
            key,
            t.starts[i],
        );
    }
}

/// LT-6: `swap` leaves the panel set, and every panel's group, unchanged.
pub proof fn lemma_lt6_swap_keeps_panels(m: LayoutModel, a: NodeId, b: NodeId)
    requires
        m.core(),
        m.is_group(a),
        m.is_group(b),
        a != b,
        m.nodes[a].parent is Some,
        m.nodes[b].parent is Some,
    ensures
        ({
            let m2 = LayoutModel { nodes: swap_nodes(m, a, b), ..m };
            &&& m2.panels() == m.panels()
            &&& m2.info == m.info
            &&& m2.tabs(a) == m.tabs(a)
            &&& m2.tabs(b) == m.tabs(b)
        }),
{
    m.lemma_node(a);
    m.lemma_node(b);
}

/// LT-7: `resize` keeps the sum of the split's weights and every weight at
/// least the minimum, whatever `delta` is asked for.
pub proof fn lemma_lt7_resize_keeps_sum(ws: Seq<u32>, i: int, delta: int)
    requires
        0 <= i,
        i + 1 < ws.len(),
        wsum(ws) == WEIGHT_TOTAL,
        forall|k: int| 0 <= k < ws.len() ==> #[trigger] ws[k] >= MIN_WEIGHT,
    ensures
        ({
            let d = clamp_delta(delta, ws[i] as int, ws[i + 1] as int);
            let ws2 = ws.update(i, (ws[i] + d) as u32).update(i + 1, (ws[i + 1] - d) as u32);
            &&& wsum(ws2) == WEIGHT_TOTAL
            &&& forall|k: int| 0 <= k < ws2.len() ==> #[trigger] ws2[k] >= MIN_WEIGHT
            &&& forall|k: int| 0 <= k < ws.len() && k != i && k != i + 1 ==> ws2[k] == ws[k]
        }),
{
    let d = clamp_delta(delta, ws[i] as int, ws[i + 1] as int);
    lemma_wsum_bound(ws, i);
    lemma_wsum_bound(ws, i + 1);
    lemma_wsum_update(ws, i, (ws[i] + d) as u32);
    lemma_wsum_update(ws.update(i, (ws[i] + d) as u32), i + 1, (ws[i + 1] - d) as u32);
}

/// LT-8: when `focus_move` answers a group, it is a live tab group other
/// than the focused one; and when a candidate exists inside the focused
/// region, the answer is in that region, so a move across the centre never
/// stops in a dock (LT-15).
pub proof fn lemma_lt8_focus_move_stays_in_region(
    m: LayoutModel,
    dir: Direction,
    enters_docks: bool,
    q: NodeId,
    c: NodeId,
)
    requires
        focus_move_answer(m, dir, enters_docks, Some(q)),
        is_cand(m, m.focus, dir, c),
    ensures
        q != m.focus,
        m.is_group(q),
        m.region_of(q) == m.region_of(m.focus),
{
    assert(cand_pred(m, m.focus, dir, false)(c));
}

/// LT-8: `focus_move` answers nothing exactly when no tab group qualifies:
/// there is no wrap.
pub proof fn lemma_lt8_none_means_no_candidate(
    m: LayoutModel,
    dir: Direction,
    enters_docks: bool,
    c: NodeId,
)
    requires
        focus_move_answer(m, dir, enters_docks, None),
    ensures
        !is_cand(m, m.focus, dir, c),
        enters_docks ==> !is_edge_cand(m, m.focus, dir, c),
{
    assert(!cand_pred(m, m.focus, dir, false)(c));
    if enters_docks {
        assert(!cand_pred(m, m.focus, dir, true)(c));
    }
}

/// LT-9: along a split's axis the children's intervals tile the split's:
/// the first child begins where the split begins, each child begins where
/// the one before it ends, and the last child ends where the split ends.
/// The other axis is the split's own.
pub proof fn lemma_lt9_children_tile(r: Rect, axis: Axis, ws: Seq<u32>, i: int)
    requires
        0 <= i < ws.len(),
    ensures
        ({
            let c = child_rect(r, axis, ws, i);
            if axis is Horizontal {
                &&& c.y0 == r.y0 && c.y1 == r.y1
                &&& (i == 0 ==> c.x0 == r.x0)
                &&& (i == ws.len() - 1 ==> c.x1 == r.x1)
                &&& (i + 1 < ws.len() ==> c.x1 == child_rect(r, axis, ws, i + 1).x0)
            } else {
                &&& c.x0 == r.x0 && c.x1 == r.x1
                &&& (i == 0 ==> c.y0 == r.y0)
                &&& (i == ws.len() - 1 ==> c.y1 == r.y1)
                &&& (i + 1 < ws.len() ==> c.y1 == child_rect(r, axis, ws, i + 1).y0)
            }
        }),
{
    assert(ws.take(0) =~= Seq::<u32>::empty());
    assert(wsum(ws.take(0)) == 0);
    let len = if axis is Horizontal {
        r.x1 - r.x0
    } else {
        r.y1 - r.y0
    };
    assert((len * 0) / (WEIGHT_TOTAL as int) == 0) by (nonlinear_arith);
}

/// LT-9: collapsing a tab group changes no rectangle. A rectangle is
/// computed from parents, axes, children and weights, and never from a
/// collapsed flag.
pub proof fn lemma_lt9_collapse_keeps_rects(m: LayoutModel, g: NodeId, collapsed: bool, n: NodeId)
    requires
        m.core(),
        m.is_group(g),
        m.nodes.contains_key(n),
    ensures
        rect_of(LayoutModel { nodes: with_kind(m, g, with_collapsed(m, g, collapsed)), ..m }, n)
            == rect_of(m, n),
    decreases m.nodes[n].depth,
{
    let m2 = LayoutModel { nodes: with_kind(m, g, with_collapsed(m, g, collapsed)), ..m };
    m.lemma_node(n);
    if let Some(p) = m.nodes[n].parent {
        assert(p != g);
        assert(m2.nodes[p] == m.nodes[p]);
        lemma_lt9_collapse_keeps_rects(m, g, collapsed, p);
    }
}

/// LT-11: an edit that keeps a panel keeps its `ContextKey` and its role,
/// so the shell's entity map stays valid.
pub proof fn lemma_lt11_identity_kept(m: LayoutModel, m2: LayoutModel, p: PanelId)
    requires
        facts_stay(m, m2) || info_kept(m, m2) || panels_stay(m, m2) || survivors_stay(m, m2),
        m.info.contains_key(p),
        m2.info.contains_key(p),
    ensures
        m2.info[p].facts.context == m.info[p].facts.context,
        m2.info[p].facts.role == m.info[p].facts.role,
{
}

/// LT-13: every panel lives in exactly one tab group and one region, and
/// that region has a tree.
pub proof fn lemma_lt13_one_region_one_group(m: LayoutModel, p: PanelId, g: NodeId)
    requires
        m.wf(),
        m.panels().contains(p),
    ensures
        m.is_group(m.group_of(p)),
        m.tabs(m.group_of(p)).contains(p),
        m.is_group(g) && m.tabs(g).contains(p) ==> g == m.group_of(p),
        m.roots.contains_key(m.panel_region(p)),
{
    m.lemma_panel(p);
    m.lemma_region_root(m.group_of(p));
    if m.is_group(g) && m.tabs(g).contains(p) {
        let i = choose|i: int| 0 <= i < m.tabs(g).len() && m.tabs(g)[i] == p;
        m.lemma_tab(g, i);
    }
}

/// LT-15: `equalize` on one region leaves every other region as it was,
/// with every dock's size and visibility: the docks are unchanged when the
/// centre is equalized.
pub proof fn lemma_lt15_equalize_spares_other_regions(m: LayoutModel, m2: LayoutModel, r: Region)
    requires
        equalize_post(m, m2, r),
    ensures
        same_outside(m, m2, r),
        m2.dock_size == m.dock_size,
        m2.dock_visibility == m.dock_visibility,
        m2.info == m.info,
        m2.links == m.links,
{
    assert forall|n: NodeId| #[trigger]
        m2.nodes.contains_key(n) && m2.nodes[n].region != r implies m.nodes.contains_key(n)
        && m.nodes[n] == m2.nodes[n] by {
        assert(m.nodes.contains_key(n));
    }
}

/// LT-15: a focus move, by direction or to a named group or dock, changes
/// no tree, no panel's place and no dock's size, and `toggle_zoom` changes
/// only the zoom and focus, so the docks reappear unchanged on unzoom.
pub proof fn lemma_lt15_focus_changes_no_tree(m: LayoutModel, m2: LayoutModel, q: NodeId)
    requires
        focused_post(m, m2, q),
    ensures
        m2.nodes == m.nodes,
        m2.roots == m.roots,
        m2.dock_size == m.dock_size,
        m2.panels() == m.panels(),
        m2.links == m.links,
{
}

/// LT-18: no link dangles. Every target link's source is a live panel and
/// its target a live tab group, and both ends of every filter link are
/// live panels.
pub proof fn lemma_lt18_no_link_dangles(m: LayoutModel, l: Link)
    requires
        m.wf(),
        m.links.contains(l),
    ensures
        match l {
            Link::Target { from, to } => m.panels().contains(from) && m.is_group(to),
            Link::Filter { from, to } => m.panels().contains(from) && m.panels().contains(to),
        },
{
    reveal(LayoutModel::links_wf);
    assert(m.link_ok(l));
}

/// LT-18: after an edit that removed a group, each link is what repair
/// makes of an old link: nothing else joins the links.
pub proof fn lemma_lt18_links_come_from_repair(
    m2: LayoutModel,
    old_links: ISet<Link>,
    removed: Option<NodeId>,
    replacement: Option<NodeId>,
    drop_thread: bool,
    l: Link,
)
    requires
        m2.links == repaired_links(m2, old_links, removed, replacement, drop_thread),
        m2.links.contains(l),
    ensures
        exists|o: Link|
            old_links.contains(o) && #[trigger] repaired_link(
                m2,
                o,
                removed,
                replacement,
                drop_thread,
            ) == Some(l),
        m2.link_ok(l),
{
    let o = choose|o: Link|
        old_links.contains(o) && #[trigger] repaired_link(m2, o, removed, replacement, drop_thread)
            == Some(l);
    assert(repaired_link(m2, o, removed, replacement, drop_thread) == Some(l));
}

/// LT-21: a reading order lists every tab group of its region exactly
/// once.
pub proof fn lemma_lt21_reading_order_lists_each_group_once(
    m: LayoutModel,
    r: Region,
    s: Seq<NodeId>,
    g: NodeId,
)
    requires
        is_reading_order(m, r, s),
    ensures
        s.no_duplicates(),
        s.contains(g) <==> m.is_group(g) && m.region_of(g) == r,
{
}

/// LT-22: `restore` after `collapse` gives back the trees as they were.
pub proof fn lemma_lt22_restore_undoes_collapse(m: LayoutModel, g: NodeId)
    requires
        m.is_group(g),
        !m.nodes[g].kind->collapsed,
    ensures
        ({
            let m1 = LayoutModel { nodes: with_kind(m, g, with_collapsed(m, g, true)), ..m };
            with_kind(m1, g, with_collapsed(m1, g, false)) == m.nodes
        }),
{
    let m1 = LayoutModel { nodes: with_kind(m, g, with_collapsed(m, g, true)), ..m };
    assert(with_kind(m1, g, with_collapsed(m1, g, false)) =~= m.nodes);
}

/// LT-22: `collapse` changes only the collapsed flag of `g` in the trees:
/// weights, panels and links stay as they were.
pub proof fn lemma_lt22_collapse_changes_one_flag(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    n: NodeId,
)
    requires
        collapse_post(m, m2, g),
        m.nodes.contains_key(n),
        n != g,
    ensures
        m2.nodes[n] == m.nodes[n],
        m2.tabs(g) == m.tabs(g),
        m2.links == m.links,
        m2.panels() == m.panels(),
{
}

/// LT-23: `resize_dock` keeps the size between the dock's minimum and its
/// maximum, whatever `delta` is asked for.
pub proof fn lemma_lt23_dock_size_clamped(d: Region, size: int, delta: int)
    ensures
        dock_min(d) <= clamp_dock(d, size, delta) <= dock_max(d),
{
}

/// LT-26: `merge` loses no panel but a start panel, which it closes
/// instead of moving, and puts `g`'s panels in `into`.
pub proof fn lemma_lt26_merge_keeps_panels(m: LayoutModel, m2: LayoutModel, g: NodeId, into: NodeId)
    requires
        merge_post(m, m2, g, into),
    ensures
        merge_closes(m, g, into) is None ==> m2.panels() == m.panels(),
        merge_closes(m, g, into) matches Some(s) ==> m2.panels() == m.panels().remove(s),
        m2.focus == into,
{
}

/// LT-26: `split_out` leaves the panel set unchanged.
pub proof fn lemma_lt26_split_out_keeps_panels(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    h: NodeId,
)
    requires
        split_out_post(m, m2, p, h),
    ensures
        m2.panels() == m.panels(),
        m2.group_of(p) == h,
{
}

/// LT-27: the focused group is drawn in full, for every window size.
pub proof fn lemma_lt27_focused_group_drawn_in_full(m: LayoutModel, win_em: nat, win_lines: nat)
    requires
        m.wf(),
    ensures
        draw_state(m, m.focus, win_em, win_lines) is Full,
{
}

/// LT-28: no target link names the tab group that holds its own source.
pub proof fn lemma_lt28_no_self_target(m: LayoutModel, from: PanelId, to: NodeId)
    requires
        m.wf(),
        m.links.contains(Link::Target { from, to }),
    ensures
        to != m.group_of(from),
{
    reveal(LayoutModel::links_wf);
    assert(m.link_ok(Link::Target { from, to }));
}

/// LT-33: `move_group` keeps the panel set, but for a fresh start panel
/// when it emptied the centre, and keeps the group's panels in order with
/// the same active tab.
pub proof fn lemma_lt33_move_group_keeps_panels(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    plan: Plan,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
)
    requires
        move_group_post(m, m2, g, plan, next, start_key, start),
    ensures
        start is None ==> m2.panels() == m.panels(),
        start matches Some(s) ==> m2.panels() == m.panels().insert(s),
        m2.tabs(m2.focus) == m.tabs(g),
        m2.nodes[m2.focus].kind->active == m.nodes[g].kind->active,
{
    match start {
        None => {
            assert(m2.info.dom() =~= m.info.dom());
        },
        Some(s) => {
            assert(m2.info.dom() =~= m.info.dom().insert(s));
        },
    }
}

/// LT-33: `close_group` and `close_other_tabs` remove exactly the panels
/// they name; every other panel stays, and whatever joins is a fresh start
/// panel.
pub proof fn lemma_lt33_close_removes_named_panels(
    m: LayoutModel,
    m2: LayoutModel,
    victims: Seq<PanelId>,
    r: Region,
    next: nat,
    next2: nat,
    start_key: ContextKey,
    q: PanelId,
)
    requires
        closed_set_post(m, m2, victims, r, next, next2, start_key),
        m.panels().contains(q),
    ensures
        m2.panels().contains(q) <==> !victims.contains(q),
{
    assert(m.info.contains_key(q));
}

/// LT-36: an edit that changes a tree, the panel set, a dock's visibility
/// or the links pushes the arrangement it replaced onto the undo stack,
/// which stays within its bound, and empties the redo stack.
pub proof fn lemma_lt36_edit_pushes_undo(
    w: WorkspaceModel,
    now: LayoutModel,
    new_panels: nat,
    closed: Seq<ClosedPanel>,
)
    requires
        w.undo.len() <= UNDO_MAX,
    ensures
        ({
            let w2 = pushed(w, now, new_panels, closed);
            &&& w2.undo.len() <= UNDO_MAX
            &&& w2.undo.last() == w.now
            &&& w2.redo.len() == 0
            &&& w2.next_panel >= w.next_panel
        }),
{
}

/// LT-36: a focus move, `activate` and `toggle_zoom` push nothing.
pub proof fn lemma_lt36_focus_pushes_nothing(w: WorkspaceModel, now: LayoutModel)
    ensures
        replaced(w, now).undo == w.undo,
        replaced(w, now).redo == w.redo,
        replaced(w, now).next_panel == w.next_panel,
{
}

/// LT-38: the previous group of `g` is another tab group of `g`'s region,
/// so a group that is its region's only one has none.
pub proof fn lemma_lt38_previous_group_is_another_group(m: LayoutModel, g: NodeId, q: NodeId)
    requires
        previous_answer(m, g, q),
    ensures
        m.is_group(q),
        q != g,
        m.region_of(q) == m.region_of(g),
        !alone_in_region(m, g),
{
}

/// LT-38: when another tab group of `g`'s region is in the focus history,
/// the previous group of `g` is the most recent of them: it stands in the
/// history at or before each of them.
pub proof fn lemma_lt38_previous_group_is_most_recent(m: LayoutModel, g: NodeId, q: NodeId, k: int)
    requires
        previous_answer(m, g, q),
        0 <= k < m.mru.len(),
        m.is_group(m.mru[k]),
        m.mru[k] != g,
        m.region_of(m.mru[k]) == m.region_of(g),
    ensures
        exists|i: int| 0 <= i <= k && m.mru[i] == q,
{
    let pred = pick_pred(m.nodes, Some(m.nodes[g].region), Some(g), false);
    lemma_first_such(m.mru, pred);
}

/// LT-38: `merge_previous(g)` is `merge` into the previous group of `g`,
/// so LT-26 holds for it: no panel is lost but a start panel, `g` is gone,
/// and its panels are in the previous group, which is focused.
pub proof fn lemma_lt38_merge_previous_keeps_panels(m: LayoutModel, m2: LayoutModel, g: NodeId)
    requires
        previous_answer(m, g, m2.focus),
        merge_post(m, m2, g, m2.focus),
    ensures
        merge_closes(m, g, m2.focus) is None ==> m2.panels() == m.panels(),
        merge_closes(m, g, m2.focus) matches Some(s) ==> m2.panels() == m.panels().remove(s),
        !m2.nodes.contains_key(g),
        m2.is_group(m2.focus),
        m.region_of(m2.focus) == m.region_of(g),
        m2.tabs(m2.focus) == merged_tabs(m, g, m2.focus),
{
}

/// LT-38: `focus_previous` moves focus to the previous group of the
/// focused group, a group of the same region, and changes no tree, no
/// panel, no link and no dock.
pub proof fn lemma_lt38_focus_previous_moves_focus_only(m: LayoutModel, m2: LayoutModel)
    requires
        m.wf(),
        previous_answer(m, m.focus, m2.focus),
        focused_post(m, m2, m2.focus),
    ensures
        m2.focus != m.focus,
        m.region_of(m2.focus) == m.region_of(m.focus),
        m2.nodes == m.nodes,
        m2.roots == m.roots,
        m2.panels() == m.panels(),
        m2.links == m.links,
        m2.dock_size == m.dock_size,
        m2.dock_visibility == m.dock_visibility,
{
}

/// LT-39, LT-15: `focus_cycle` focuses another tab group of the focused
/// group's own region, never one of another region, and changes no tree,
/// no panel, no link and no dock.
pub proof fn lemma_lt39_cycle_stays_in_region(m: LayoutModel, m2: LayoutModel, forward: bool)
    requires
        m.wf(),
        cycle_answer(m, forward, m2.focus),
        focused_post(m, m2, m2.focus),
    ensures
        m2.focus != m.focus,
        m2.is_group(m2.focus),
        m2.region_of(m2.focus) == m.region_of(m.focus),
        m2.nodes == m.nodes,
        m2.roots == m.roots,
        m2.panels() == m.panels(),
        m2.links == m.links,
        m2.dock_size == m.dock_size,
        m2.dock_visibility == m.dock_visibility,
{
}

/// LT-39: cycling wraps at the ends. In an order that lists `g`, the
/// partner of `g` is in the order, cycling the other way from it comes
/// back to `g`, the last group's partner forward is the first and the
/// first group's partner backward is the last, and the partner is `g`
/// itself exactly when `g` is the only group, which is when `focus_cycle`
/// leaves the workspace unchanged.
pub proof fn lemma_lt39_cycle_wraps(s: Seq<NodeId>, g: NodeId, forward: bool)
    requires
        s.no_duplicates(),
        s.contains(g),
    ensures
        s.contains(cycle_partner(s, g, forward)),
        cycle_partner(s, cycle_partner(s, g, forward), !forward) == g,
        cycle_partner(s, g, forward) == g <==> s.len() == 1,
        forward && s.last() == g ==> cycle_partner(s, g, forward) == s.first(),
        !forward && s.first() == g ==> cycle_partner(s, g, forward) == s.last(),
{
}

/// LT-40: `activate_relative` makes the tab after the active tab of `g`
/// active, or the one before it, wrapping at the ends, so that a step the
/// other way comes back. It changes no other node, no panel's record, its
/// mark included (LT-20, D99), no link, no dock and neither focus nor its
/// history; and it changes nothing else at all unless, as for `activate`,
/// another group is zoomed.
pub proof fn lemma_lt40_activate_relative_changes_one_tab(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    forward: bool,
    n: NodeId,
)
    requires
        m.wf(),
        m.is_group(g),
        activated(m, m2, g, relative_tab(m, g, forward)),
        m.nodes.contains_key(n),
        n != g,
    ensures
        relative_tab(m, g, forward) < m.tabs(g).len(),
        m2.nodes[g].kind->active == relative_tab(m, g, forward),
        relative_tab(m2, g, !forward) == m.nodes[g].kind->active,
        m2.tabs(g) == m.tabs(g),
        m2.nodes[g].kind->collapsed == m.nodes[g].kind->collapsed,
        m2.nodes[n] == m.nodes[n],
        m2.info == m.info,
        m2.roots == m.roots,
        m2.links == m.links,
        m2.focus == m.focus,
        m2.mru == m.mru,
        m2.dock_size == m.dock_size,
        m2.dock_visibility == m.dock_visibility,
        m.zoomed is None || m.zoomed == Some(g) ==> m2 == (LayoutModel {
            nodes: with_kind(m, g, with_active(m, g, relative_tab(m, g, forward))),
            ..m
        }),
{
    m.lemma_node(g);
    assert(m2.info.dom() =~= m.info.dom());
}

/// LT-41: the split `resize_toward` resizes is the nearest ancestor split
/// of `g` along the direction's axis: the first of `g`'s ancestors, going
/// up, that lies along it. It is a live split of `g`'s region, and the
/// boundary the edit moves is one between two of its children. When no
/// ancestor lies along the axis there is no such split.
pub proof fn lemma_lt41_resize_toward_takes_nearest_split(m: LayoutModel, g: NodeId, dir: Direction)
    requires
        m.wf(),
        m.is_group(g),
    ensures
        match axis_child(m, g, dir_axis(dir).0) {
            Some(c) => {
                let s = m.nodes[c].parent.unwrap();
                &&& first_such(ancestors(m, g), on_axis(m, dir_axis(dir).0)) == Some(s)
                &&& m.is_split(s)
                &&& m.nodes[s].kind->axis == dir_axis(dir).0
                &&& m.region_of(s) == m.region_of(g)
                &&& m.children(s).contains(c)
                &&& 0 <= toward_child(m, c)
                &&& toward_child(m, c) + 1 < m.children(s).len()
            },
            None => first_such(ancestors(m, g), on_axis(m, dir_axis(dir).0)) is None,
        },
{
    let axis = dir_axis(dir).0;
    lemma_axis_child(m, g, axis);
    lemma_axis_child_nearest(m, g, axis);
    if let Some(c) = axis_child(m, g, axis) {
        m.lemma_node(m.nodes[c].parent.unwrap());
    }
}

/// LT-41, LT-7: when `resize_toward` resizes a split, a step right or down
/// never makes the child that holds `g` smaller, and a step left or up
/// never makes it larger; its weight moves by at most `step`. The split's
/// weights keep their sum and their minimum, only the two weights at the
/// moved boundary change, and no other node changes.
pub proof fn lemma_lt41_resize_toward_grows_or_shrinks(
    m: LayoutModel,
    g: NodeId,
    dir: Direction,
    step: u32,
    n: NodeId,
)
    requires
        m.wf(),
        m.is_group(g),
        axis_child(m, g, dir_axis(dir).0) is Some,
    ensures
        ({
            let c = axis_child(m, g, dir_axis(dir).0).unwrap();
            let s = m.nodes[c].parent.unwrap();
            let i = m.children(s).index_of(c);
            let j = toward_child(m, c);
            let m2 = resize_result(m, s, j, toward_delta(m, c, dir, step));
            let ws = m.weights(s);
            let ws2 = m2.weights(s);
            &&& ws2.len() == ws.len()
            &&& wsum(ws2) == WEIGHT_TOTAL
            &&& forall|k: int| 0 <= k < ws2.len() ==> #[trigger] ws2[k] >= MIN_WEIGHT
            &&& forall|k: int| 0 <= k < ws.len() && k != j && k != j + 1 ==> ws2[k] == ws[k]
            &&& (grows(dir) ==> ws[i] <= ws2[i] <= ws[i] + step)
            &&& (!grows(dir) ==> ws[i] - step <= ws2[i] <= ws[i])
            &&& m2.children(s) == m.children(s)
            &&& m2.nodes[s].kind->axis == m.nodes[s].kind->axis
            &&& (m.nodes.contains_key(n) && n != s ==> m2.nodes[n] == m.nodes[n])
            &&& m2 == (LayoutModel { nodes: m2.nodes, ..m })
        }),
{
    let c = axis_child(m, g, dir_axis(dir).0).unwrap();
    let s = m.nodes[c].parent.unwrap();
    let j = toward_child(m, c);
    let ws = m.weights(s);
    lemma_lt41_resize_toward_takes_nearest_split(m, g, dir);
    m.lemma_node(s);
    lemma_wsum_bound(ws, j);
    lemma_wsum_bound(ws, j + 1);
    lemma_lt7_resize_keeps_sum(ws, j, toward_delta(m, c, dir, step));
}

/// LT-41, LT-23: when no ancestor split lies along the direction,
/// `resize_toward` changes only the size of the dock that holds `g`: by
/// 2 em in a side dock for a horizontal step and by one line in the bottom
/// dock for a vertical one, larger for a step right or down and smaller
/// for a step left or up, and never past the dock's limits. In the centre,
/// and for a step across a dock's own axis, there is nothing to resize.
pub proof fn lemma_lt41_resize_toward_dock_step(
    m: LayoutModel,
    r: Region,
    dir: Direction,
    d: Region,
)
    requires
        m.docks_wf(),
    ensures
        match toward_dock(r, dir) {
            Some(delta) => {
                let m2 = dock_result(m, r, delta);
                &&& r !is Centre
                &&& (r is Bottom <==> dir is Up || dir is Down)
                &&& delta == (if r is Bottom {
                    1int
                } else {
                    2int
                }) * (if grows(dir) {
                    1int
                } else {
                    -1int
                })
                &&& dock_min(r) <= m2.dock_size[r] <= dock_max(r)
                &&& (grows(dir) ==> m.dock_size[r] <= m2.dock_size[r] <= m.dock_size[r] + delta)
                &&& (!grows(dir) ==> m.dock_size[r] + delta <= m2.dock_size[r] <= m.dock_size[r])
                &&& (d != r ==> m2.dock_size[d] == m.dock_size[d])
                &&& m2 == (LayoutModel { dock_size: m2.dock_size, ..m })
            },
            None => r is Centre || (r is Bottom <==> dir is Left || dir is Right),
        },
{
}

/// LT-42: `toggle_dock` shows a hidden dock and hides a shown or auto-hide
/// one, and `toggle_dock_auto_hide` sets auto-hide on a dock that is not
/// auto-hide and shows one that is. Each toggle undoes itself between the
/// two states it names.
pub proof fn lemma_lt42_toggle_states(v: Visibility)
    ensures
        toggled(v) is Shown <==> v is Hidden,
        toggled(v) is Hidden <==> v !is Hidden,
        v !is AutoHide ==> toggled(toggled(v)) == v,
        auto_hide_toggled(v) is Shown <==> v is AutoHide,
        auto_hide_toggled(v) is AutoHide <==> v !is AutoHide,
        v !is Hidden ==> auto_hide_toggled(auto_hide_toggled(v)) == v,
{
}

/// LT-42, LT-23: a toggle behaves as `set_dock_visibility`. Dock `d` gets
/// the toggled visibility, no other dock's visibility changes, and no
/// size, tree, panel or link changes. Focus moves only out of a dock that
/// the toggle hides, and then to a group of the centre.
pub proof fn lemma_lt42_toggle_sets_one_visibility(
    m: LayoutModel,
    m2: LayoutModel,
    d: Region,
    v: Visibility,
    other: Region,
)
    requires
        m.wf(),
        d !is Centre,
        visibility_set(m, m2, d, v),
    ensures
        m2.dock_visibility[d] == v,
        other != d ==> m2.dock_visibility[other] == m.dock_visibility[other],
        m2.dock_size == m.dock_size,
        m2.nodes == m.nodes,
        m2.roots == m.roots,
        m2.panels() == m.panels(),
        m2.links == m.links,
        v is Hidden && m.region_of(m.focus) == d ==> m2.region_of(m2.focus) is Centre,
        !(v is Hidden && m.region_of(m.focus) == d) ==> m2.focus == m.focus,
{
    if v is Hidden && m.nodes[m.focus].region == d {
        let q = m2.focus;
        let pred = pick_pred(m.nodes, Some(Region::Centre), None, false);
        lemma_first_such(m.mru, pred);
        if first_such(m.mru, pred) is None {
            let s = choose|s: Seq<NodeId>| #[trigger]
                is_reading_order(m, Region::Centre, s) && s.len() > 0 && s[0] == q;
            assert(s.contains(s[0]));
        }
    }
}

} // verus!
