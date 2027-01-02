// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Opening a context (LT-16, LT-19, LT-20, LT-29, LT-30): the rules of
//! "Where an open lands" in docs/ui-and-keyboard.md, as one decision over the
//! workspace, the opening panel, the context key and the kind of open.
//!
//! [`open_plan`] is the decision, a spec function of the arrangement alone.
//! [`open_post`] says what carrying each plan out does. The exec code
//! computes the same plan and carries it out with the private tree edits and
//! `repair`.
use super::arena::Arena;
#[cfg(verus_only)]
use super::background::lemma_edge_leaf_is_a_group;
#[cfg(verus_only)]
use super::edit::*;
#[cfg(verus_only)]
use super::frame::*;
#[cfg(verus_only)]
use super::keyboard::alone_in_region;
use super::links::FilterPair;
#[cfg(verus_only)]
use super::links::{preview_ended, retargeted};
#[cfg(verus_only)]
use super::local::*;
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
use super::props::{
    lemma_lt20_next_preview_replaces_preview, lemma_lt35_a_jump_is_a_preview_open_and_a_focus,
};
#[cfg(verus_only)]
use super::repair::*;
#[cfg(verus_only)]
use super::reshape::{anc_at, under};
#[cfg(verus_only)]
use super::tree::*;
#[cfg(verus_only)]
use super::util::*;
use super::util::{get, index_of_panel};
#[cfg(verus_only)]
use super::*;
use super::{
    Axis, ClosedPanel, ContextKey, EditError, Layout, Link, NodeId, OpenedAs, PanelFacts, PanelId,
    PanelRole, Region, Side, Visibility,
};
use vstd::prelude::*;

verus! {

/// How `open` is asked to open a context.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OpenKind {
    /// In the opening panel's target, focused.
    Target,
    /// As the opening navigation panel's preview: focus stays (LT-20).
    Preview,
    /// In a new group beside the target, along this axis and on this side.
    Beside(Axis, Side),
    /// As the opening timeline's thread panel (LT-30).
    Thread,
}

/// Where a panel's opens land when it has no target link (D17).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OpenTarget {
    /// In this tab group of the centre.
    Group(NodeId),
    /// In a new group to the right of this one, the centre's only group.
    RightOf(NodeId),
}

/// What an `open` does, as the rules of "Where an open lands" decide it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OpenPlan {
    /// The context is open in this panel, which is focused (LT-19).
    Focus(PanelId),
    /// The context is open in this panel, which is revealed (LT-29).
    Reveal(PanelId),
    /// A new panel takes this panel's place, in its group and at its tab
    /// index: the opener's preview (LT-20), its thread panel (LT-30) or the
    /// start panel.
    Replace(PanelId),
    /// A new panel becomes the tab after the active one of this group.
    Tab(NodeId),
    /// A new panel becomes the tab at this index of this group: a reopened
    /// panel goes back to the place it was closed from (LT-34).
    TabAt(NodeId, usize),
    /// A new panel becomes a new group beside this one.
    Beside(NodeId, Axis, Side),
}

/// LT-19: the panels that show context `key`.
pub open spec fn shows(m: LayoutModel, key: ContextKey) -> spec_fn(PanelId) -> bool {
    |p: PanelId| m.info.contains_key(p) && m.info[p].facts.context == key
}

/// The tab groups that hold a panel showing `key`.
pub open spec fn holds(m: LayoutModel, key: ContextKey) -> spec_fn(NodeId) -> bool {
    |g: NodeId| m.is_group(g) && first_such(m.tabs(g), shows(m, key)) is Some
}

/// `p` shows `key` and has the least ID of the panels that do.
pub open spec fn least_showing(m: LayoutModel, key: ContextKey, p: PanelId) -> bool {
    &&& m.info.contains_key(p)
    &&& m.info[p].facts.context == key
    &&& forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && m.info[q].facts.context == key ==> p.spec_raw() <= q.spec_raw()
}

/// LT-19: the open panel that shows `key`, if any. Among several it is the
/// one whose group is most recent in the focus history, and in that group
/// the first such tab. When no group that holds one is in the history, it
/// is the one with the least ID.
pub open spec fn found(m: LayoutModel, key: ContextKey) -> Option<PanelId> {
    match first_such(m.mru, holds(m, key)) {
        Some(g) => first_such(m.tabs(g), shows(m, key)),
        None => if exists|p: PanelId| least_showing(m, key, p) {
            Some(choose|p: PanelId| least_showing(m, key, p))
        } else {
            None
        },
    }
}

/// Panel `u` carries the mark of `opener`'s preview or thread panel.
pub open spec fn is_marked(m: LayoutModel, u: PanelId, opener: PanelId, kind: OpenedAs) -> bool {
    m.info.contains_key(u) && m.info[u].opened_by == Some((opener, kind))
}

/// The panel `opener` opened as its preview, or as its thread panel: WF-12
/// allows one of each.
pub open spec fn marked_by(m: LayoutModel, opener: PanelId, kind: OpenedAs) -> Option<PanelId> {
    if exists|u: PanelId| is_marked(m, u, opener, kind) {
        Some(choose|u: PanelId| is_marked(m, u, opener, kind))
    } else {
        None
    }
}

/// The tab group `from`'s target link names, if it has one (WF-11 allows
/// one): where its opens land, or for a timeline its thread place.
pub open spec fn link_target(m: LayoutModel, from: PanelId) -> Option<NodeId> {
    if exists|t: NodeId| m.links.contains(Link::Target { from, to: t }) {
        Some(choose|t: NodeId| m.links.contains(Link::Target { from, to: t }))
    } else {
        None
    }
}

/// `l` is a target link of panel `from`.
pub open spec fn targets_from(l: Link, from: PanelId) -> bool {
    match l {
        Link::Target { from: f, .. } => f == from,
        Link::Filter { .. } => false,
    }
}

/// D17's default target of `from`: the centre's most recently focused tab
/// group; if `from` is itself in that group, the most recent other centre
/// group; if the centre has no other group, a new group to the right of
/// `from`'s group. It is always a centre group.
///
/// Two readings are fixed here. A start panel opens into its own group,
/// where the new panel replaces it. When no other centre group is in the
/// focus history, the centre's first tab group is taken, else its last.
pub open spec fn default_target(m: LayoutModel, from: PanelId) -> OpenTarget {
    let gf = m.info[from].group;
    if m.info[from].facts.role is Start {
        OpenTarget::Group(gf)
    } else {
        match first_such(m.mru, pick_pred(m.nodes, Some(Region::Centre), Some(gf), false)) {
            Some(g) => OpenTarget::Group(g),
            None => {
                let root = m.roots[Region::Centre];
                let a = edge_leaf(m.nodes, root, false);
                let b = edge_leaf(m.nodes, root, true);
                if a != gf {
                    OpenTarget::Group(a)
                } else if b != gf {
                    OpenTarget::Group(b)
                } else {
                    OpenTarget::RightOf(gf)
                }
            },
        }
    }
}

/// LT-16: a region an open from `from` may land in: the centre, or the dock
/// that holds the group `from`'s target link names.
pub open spec fn allowed_region(m: LayoutModel, from: PanelId, r: Region) -> bool {
    r is Centre || (link_target(m, from) is Some && m.nodes[link_target(m, from).unwrap()].region
        == r)
}

/// Rules 5 and 6: an open into tab group `g` replaces the start panel there,
/// and otherwise makes a new tab after the active one, or a new group
/// beside `g` when the kind asks for it.
pub open spec fn land_in(m: LayoutModel, g: NodeId, kind: OpenKind) -> OpenPlan {
    if replaces_start(m, g) {
        OpenPlan::Replace(m.tabs(g)[0])
    } else {
        match kind {
            OpenKind::Beside(axis, side) => OpenPlan::Beside(g, axis, side),
            _ => OpenPlan::Tab(g),
        }
    }
}

/// An open into a default target: into the group, or into a new group
/// beside the centre's only group.
pub open spec fn land_at(m: LayoutModel, t: OpenTarget, kind: OpenKind) -> OpenPlan {
    match t {
        OpenTarget::Group(g) => land_in(m, g, kind),
        OpenTarget::RightOf(g) => match kind {
            OpenKind::Beside(axis, side) => OpenPlan::Beside(g, axis, side),
            _ => OpenPlan::Beside(g, Axis::Horizontal, Side::After),
        },
    }
}

/// LT-43: where a thread that becomes a tab of timeline `from`'s own group
/// goes. With `replaces`, `messages.threads.tab_replaces` (D60), it takes the place
/// of the timeline's marked thread panel when that panel is in the group.
/// Without it, and when no such panel is there, it is a new tab after the
/// active one.
pub open spec fn own_tab_plan(m: LayoutModel, from: PanelId, replaces: bool) -> OpenPlan {
    let earlier = marked_by(m, from, OpenedAs::Thread);
    let g = m.info[from].group;
    if replaces && earlier is Some && earlier.unwrap() != from && m.info[earlier.unwrap()].group
        == g {
        OpenPlan::Replace(earlier.unwrap())
    } else {
        OpenPlan::Tab(g)
    }
}

/// LT-30: the panels some timeline opened as its thread panel and that still
/// carry its mark, whichever timeline that is.
pub open spec fn thread_marked(m: LayoutModel) -> spec_fn(PanelId) -> bool {
    |p: PanelId| m.info.contains_key(p) && m.info[p].opened_by matches Some((_, OpenedAs::Thread))
}

/// LT-30: the tab groups of the centre, other than `own`, that hold a
/// timeline's thread panel.
pub open spec fn holds_thread(m: LayoutModel, own: NodeId) -> spec_fn(NodeId) -> bool {
    |g: NodeId|
        m.is_group(g) && m.nodes[g].region is Centre && g != own && first_such(
            m.tabs(g),
            thread_marked(m),
        ) is Some
}

/// LT-30: where a thread of timeline `from` goes when `from` is in the
/// centre and has no thread place (D615). Where the centre is split already
/// it is a tab of a group that is there: the most recent other one that
/// holds a thread panel, so that threads gather in one group, and else
/// `from`'s default target, the most recent other one. In a centre that is
/// not split the default target is a new group to the right of `from`'s
/// own. The group it lands in becomes the thread place ([`opened_links`]).
pub open spec fn first_thread_plan(m: LayoutModel, from: PanelId) -> OpenPlan {
    match first_such(m.mru, holds_thread(m, m.info[from].group)) {
        Some(g) => land_in(m, g, OpenKind::Thread),
        None => land_at(m, default_target(m, from), OpenKind::Thread),
    }
}

/// Rules 2 to 6 of "Where an open lands", for a context that is not open.
///
/// A thread lands in the timeline's thread place, where it replaces the
/// timeline's marked thread panel if that is still there. A timeline of the
/// centre without a thread place gets one ([`first_thread_plan`]); one in a
/// dock gets none, and its thread lands in the default target (LT-30). A
/// preview replaces the opener's preview, when that is where the rules
/// allow an open to land (LT-20, LT-16). In every other case, and for an
/// open of any other kind always, the open lands in the group the opener's
/// target link names, else in the default target: a panel that is kept
/// takes no preview's place (rule 4).
pub open spec fn create_plan(m: LayoutModel, from: PanelId, kind: OpenKind) -> OpenPlan {
    let link = link_target(m, from);
    let lands = match link {
        Some(t) => land_in(m, t, kind),
        None => land_at(m, default_target(m, from), kind),
    };
    match kind {
        OpenKind::Preview => {
            let old = marked_by(m, from, OpenedAs::Preview);
            if old is Some && old.unwrap() != from && allowed_region(
                m,
                from,
                m.panel_region(old.unwrap()),
            ) {
                OpenPlan::Replace(old.unwrap())
            } else {
                lands
            }
        },
        OpenKind::Thread => {
            let old = marked_by(m, from, OpenedAs::Thread);
            if old is Some && old.unwrap() != from && link == Some(m.info[old.unwrap()].group) {
                OpenPlan::Replace(old.unwrap())
            } else if link is None && m.nodes[m.info[from].group].region is Centre {
                first_thread_plan(m, from)
            } else {
                lands
            }
        },
        _ => lands,
    }
}

/// "Where an open lands": what `open(from, facts, kind)` does. Rule 1 comes
/// first: a context that is open is focused, or revealed by a preview open
/// (LT-19, LT-29).
pub open spec fn open_plan(
    m: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    kind: OpenKind,
) -> OpenPlan {
    match found(m, facts.context) {
        Some(q) => if kind is Preview {
            OpenPlan::Reveal(q)
        } else {
            OpenPlan::Focus(q)
        },
        None => create_plan(m, from, kind),
    }
}

/// The plan makes a panel.
pub open spec fn creates(plan: OpenPlan) -> bool {
    plan is Replace || plan is Tab || plan is TabAt || plan is Beside
}

/// The closed-list entry of the panel the plan replaces, if it is not the
/// start panel (LT-4).
pub open spec fn open_closes(m: LayoutModel, plan: OpenPlan) -> Option<ClosedPanel> {
    match plan {
        OpenPlan::Replace(u) => close_entry(m, u),
        _ => None,
    }
}

/// A plan that makes a panel names live nodes, and lands where LT-16
/// allows.
pub open spec fn plan_lands(m: LayoutModel, from: PanelId, plan: OpenPlan) -> bool {
    match plan {
        OpenPlan::Replace(u) => m.info.contains_key(u) && allowed_region(m, from, m.panel_region(u))
            && (u == from ==> m.info[from].facts.role is Start),
        OpenPlan::Tab(g) => m.is_group(g) && !replaces_start(m, g) && allowed_region(
            m,
            from,
            m.nodes[g].region,
        ),
        OpenPlan::Beside(g, _, _) => m.is_group(g) && allowed_region(m, from, m.nodes[g].region),
        _ => false,
    }
}

/// The arrangement after focus moves to tab group `q` (LT-8, LT-21): `q` is
/// at the front of the focus history, a zoom on another group is cleared,
/// and a hidden dock that holds `q` is shown.
pub open spec fn refocus(m: LayoutModel, q: NodeId) -> LayoutModel {
    LayoutModel {
        focus: q,
        zoomed: zoom_after(m, q),
        mru: mru_after(m, q),
        dock_visibility: shown_for(m, q),
        ..m
    }
}

/// LT-35: what a jump to a context that panel `q` already shows does.
/// `q`'s tab is activated, its group is focused and its region shown. No
/// panel is made or closed, the links are as they were, and no mark
/// changes: the jump only moves focus, which ends no preview (LT-20, D99).
pub open spec fn jump_focus_post(m: LayoutModel, m2: LayoutModel, q: PanelId) -> bool {
    let g = m.info[q].group;
    let i = m.tabs(g).index_of(q);
    m2 == refocus(LayoutModel { nodes: with_kind(m, g, with_active(m, g, i as nat)), ..m }, g)
}

/// LT-19: what `open` does to a context that panel `q` already shows. `q`'s
/// tab is activated, its group is focused and its region shown, and a
/// preview mark on `q` ends: to open a context that a preview shows is one
/// of the ways to keep it (LT-20, D99), as a double click on its room does.
/// No panel is made or closed, and the links are as they were.
pub open spec fn open_focus_post(m: LayoutModel, m2: LayoutModel, q: PanelId) -> bool {
    let g = m.info[q].group;
    let i = m.tabs(g).index_of(q);
    m2 == refocus(
        LayoutModel {
            nodes: with_kind(m, g, with_active(m, g, i as nat)),
            info: m.info.insert(q, unpreviewed(m.info[q])),
            ..m
        },
        g,
    )
}

/// LT-29: what a preview open does to a context that panel `q` already
/// shows. Only the active index of `q`'s group changes, the visibility of
/// `q`'s dock when it was hidden, and the zoom, which is cleared when `q`
/// is outside it. Focus stays, no panel is made or closed, no mark changes,
/// and the links are as they were.
pub open spec fn open_reveal_post(m: LayoutModel, m2: LayoutModel, q: PanelId) -> bool {
    let g = m.info[q].group;
    let i = m.tabs(g).index_of(q);
    m2 == (LayoutModel {
        nodes: with_kind(m, g, with_active(m, g, i as nat)),
        dock_visibility: show_dock(m.dock_visibility, m.nodes[g].region),
        zoomed: if m.zoomed == Some(g) {
            m.zoomed
        } else {
            None
        },
        ..m
    })
}

/// Where the new panel `p` is, by the plan (LT-3, LT-20, LT-30), and what
/// the open leaves alone: in a group that was there, every other node of the
/// trees, and of that group all but its tabs ([`group_with`]); beside one,
/// on the side of it that the plan names and with the weights `split` gives
/// ([`grown_beside`], L1-8, L1-9), every other group, its collapsed flag
/// included, and every split but the one that then holds both
/// ([`beside_frame`]).
pub open spec fn placed(m: LayoutModel, m2: LayoutModel, plan: OpenPlan, p: PanelId) -> bool {
    match plan {
        OpenPlan::Replace(u) => {
            let g = m.info[u].group;
            let i = m.tabs(g).index_of(u);
            &&& m2.info.dom() == m.info.dom().remove(u).insert(p)
            &&& m2.info[p].group == g
            &&& m2.is_group(g)
            &&& m2.nodes[g].region == m.nodes[g].region
            &&& m2.tabs(g) == m.tabs(g).update(i, p)
            &&& m2.nodes[g].kind->active == i
            &&& groups_kept(m, m2, Some(g))
            &&& m2.nodes == m.nodes.insert(g, m2.nodes[g])
            &&& m2.nodes[g] == group_with(m, g, m.tabs(g).update(i, p), i as nat)
        },
        OpenPlan::Tab(g) => {
            let a = m.nodes[g].kind->active as int;
            &&& m2.info.dom() == m.info.dom().insert(p)
            &&& m2.info[p].group == g
            &&& m2.is_group(g)
            &&& m2.nodes[g].region == m.nodes[g].region
            &&& m2.tabs(g) == m.tabs(g).insert(a + 1, p)
            &&& m2.nodes[g].kind->active == a + 1
            &&& groups_kept(m, m2, Some(g))
            &&& m2.nodes == m.nodes.insert(g, m2.nodes[g])
            &&& m2.nodes[g] == group_with(m, g, m.tabs(g).insert(a + 1, p), (a + 1) as nat)
        },
        OpenPlan::TabAt(g, idx) => {
            &&& m2.info.dom() == m.info.dom().insert(p)
            &&& m2.info[p].group == g
            &&& m2.is_group(g)
            &&& m2.nodes[g].region == m.nodes[g].region
            &&& m2.tabs(g) == m.tabs(g).insert(idx as int, p)
            &&& m2.nodes[g].kind->active == idx
            &&& groups_kept(m, m2, Some(g))
            &&& m2.nodes == m.nodes.insert(g, m2.nodes[g])
            &&& m2.nodes[g] == group_with(m, g, m.tabs(g).insert(idx as int, p), idx as nat)
        },
        OpenPlan::Beside(g, axis, side) => {
            let h = m2.info[p].group;
            &&& m2.info.dom() == m.info.dom().insert(p)
            &&& !m.nodes.contains_key(h)
            &&& m2.tabs(h) == seq![p]
            &&& m2.nodes[h].region == m.nodes[g].region
            &&& m2.nodes[h].parent is Some
            &&& m2.nodes[h].parent == m2.nodes[g].parent
            &&& groups_kept(m, m2, None)
            &&& beside_frame(m, m2, g)
            &&& placed_beside(m2, g, h, axis, side)
            &&& grown_beside(m, m2, g, h, axis, side, tabs_of_one(p))
            &&& forall|x: NodeId| #[trigger] m.is_group(x) ==> m2.nodes[x].kind == m.nodes[x].kind
        },
        _ => false,
    }
}

/// The mark of the panel an open of `kind` made (LT-20, LT-30): the
/// opener's preview, wherever it landed, the focused group included (D99);
/// or the timeline's thread panel. An open of any other kind sets none. It
/// is also the mark the open takes from the panel that carried it.
pub open spec fn open_mark(from: PanelId, kind: OpenKind) -> Option<(PanelId, OpenedAs)> {
    match kind {
        OpenKind::Preview => Some((from, OpenedAs::Preview)),
        OpenKind::Thread => Some((from, OpenedAs::Thread)),
        _ => None,
    }
}

/// LT-30: an open of `kind` from `from` that carries out `plan` makes the
/// opening timeline a thread place: it is a thread open, the timeline is in
/// the centre and has no target link, and the thread lands in another group
/// than the timeline's own, which no target link names (WF-16). The one plan
/// that does is [`first_thread_plan`]'s.
pub open spec fn makes_thread_place(
    m: LayoutModel,
    from: PanelId,
    kind: OpenKind,
    plan: OpenPlan,
) -> bool {
    let own = m.info[from].group;
    kind is Thread && m.nodes[own].region is Centre && link_target(m, from) is None && match plan {
        OpenPlan::Replace(u) => m.info[u].group != own,
        OpenPlan::Tab(g) => g != own,
        OpenPlan::Beside(_, _, _) => true,
        _ => false,
    }
}

/// LT-18, LT-30: the links after an open from `from` that put its panel in
/// group `h`: the repaired ones, and in the same edit, when the open made a
/// thread place, the target link from `from` to `h`, as [`Layout::link`]
/// makes one.
pub open spec fn opened_links(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    kind: OpenKind,
    plan: OpenPlan,
    h: NodeId,
) -> ISet<Link> {
    let kept = repaired_links(m2, m.links, None, None, false);
    if makes_thread_place(m, from, kind, plan) {
        retargeted(kept, from, h)
    } else {
        kept
    }
}

/// LT-20, LT-30, D615: the preview whose thread place the new panel of an open
/// takes over. A room previewed in place of another stands where that stood, so
/// its threads go where that room's threads went: it is the panel `plan`
/// replaces, when that and the new panel, with `facts`, are both timelines. An
/// open of another kind takes over nothing: it replaces a panel only as its own
/// thread panel, or a start panel.
pub open spec fn place_giver(
    m: LayoutModel,
    kind: OpenKind,
    plan: OpenPlan,
    facts: PanelFacts,
) -> Option<PanelId> {
    match plan {
        OpenPlan::Replace(u) => if kind is Preview {
            timeline_replaced(m, u, facts)
        } else {
            None
        },
        _ => None,
    }
}

/// Panel `u`, if it is a timeline and `facts` are one's.
pub open spec fn timeline_replaced(m: LayoutModel, u: PanelId, facts: PanelFacts) -> Option<
    PanelId,
> {
    if m.info[u].facts.role is Timeline && facts.role is Timeline {
        Some(u)
    } else {
        None
    }
}

/// LT-20, LT-30: the mark `o` of a panel that stays, where the new panel `p`
/// takes over the thread place of `giver`: `giver`'s thread panel is `p`'s from
/// then on, and every other mark is as [`mark_left`] says.
pub open spec fn mark_given(
    o: Option<(PanelId, OpenedAs)>,
    giver: Option<PanelId>,
    p: PanelId,
    m2: LayoutModel,
) -> Option<(PanelId, OpenedAs)> {
    if giver matches Some(u) && o == Some((u, OpenedAs::Thread)) {
        Some((p, OpenedAs::Thread))
    } else {
        mark_left(o, m2)
    }
}

/// LT-18, LT-30: `links`, and where the new panel `p` takes over the thread
/// place of `giver`, the target link from `p` to the group that place was.
pub open spec fn links_given(
    links: ISet<Link>,
    m: LayoutModel,
    giver: Option<PanelId>,
    p: PanelId,
) -> ISet<Link> {
    match giver {
        Some(u) => match link_target(m, u) {
            Some(t) => retargeted(links, p, t),
            None => links,
        },
        None => links,
    }
}

/// LT-30: where a thread open made a group, the new group `h` is the next
/// one beside the plan's group on the plan's side. Of any other open it
/// says nothing.
pub open spec fn thread_place_beside(
    m2: LayoutModel,
    kind: OpenKind,
    plan: OpenPlan,
    h: NodeId,
) -> bool {
    kind is Thread ==> (plan matches OpenPlan::Beside(g, axis, side) ==> placed_beside(
        m2,
        g,
        h,
        axis,
        side,
    ))
}

/// What an `open` that makes panel `p` does (LT-3, LT-16, LT-20, LT-30).
///
/// `p` is fresh, has `facts`, and is the active tab of the group the plan
/// put it in. It is marked as the opener's preview or thread panel when the
/// kind says so, and no other panel then carries that mark (WF-12); every
/// other mark stays while the panel that opened it does, the focused
/// panel's too (LT-20, D99). So an open that sets no mark leaves the
/// opener's preview one. The plan's replaced panel is the only panel that
/// leaves.
/// Every other panel keeps its facts and its group, nothing outside the
/// landing region changes, and the links are repaired. The first thread open
/// from a timeline of the centre makes the group it lands in the opener's
/// thread place, and no other open makes a link ([`opened_links`]). A preview open leaves focus and the
/// focus history as they were; any other open focuses the new panel's
/// group. A zoom on another group is cleared, and a hidden dock that
/// receives the panel is shown.
///
/// A timeline that takes a timeline's place as the preview takes over its
/// thread place ([`place_giver`]).
pub open spec fn open_create_post(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    kind: OpenKind,
    plan: OpenPlan,
    p: PanelId,
    next: nat,
) -> bool {
    open_made_post(m, m2, from, facts, kind, plan, place_giver(m, kind, plan, facts), p, next)
}

/// [`open_create_post`], with the panel `giver` whose thread place `p` takes
/// over.
pub open spec fn open_made_post(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    kind: OpenKind,
    plan: OpenPlan,
    giver: Option<PanelId>,
    p: PanelId,
    next: nat,
) -> bool {
    let h = m2.info[p].group;
    let r = m2.nodes[h].region;
    &&& p.spec_raw() == next
    &&& !m.info.contains_key(p)
    &&& m2.info.contains_key(p)
    &&& m2.info[p].facts == facts
    &&& m2.is_group(h)
    &&& m2.tabs(h)[m2.nodes[h].kind->active as int] == p
    &&& m2.info[p].opened_by == open_mark(from, kind)
    &&& placed(m, m2, plan, p)
    &&& panels_stay(m, m2)
    &&& forall|q: PanelId| #[trigger]
        m2.info.contains_key(q) && q != p ==> m2.info[q].opened_by == (if open_mark(
            from,
            kind,
        ) is Some && m.info[q].opened_by == open_mark(from, kind) {
            None
        } else {
            mark_given(m.info[q].opened_by, giver, p, m2)
        })
    &&& same_outside(m, m2, r)
    &&& m2.dock_size == m.dock_size
    &&& m2.links == links_given(opened_links(m, m2, from, kind, plan, h), m, giver, p)
    &&& thread_place_beside(m2, kind, plan, h)
    &&& if kind is Preview {
        m2.focus == m.focus && m2.mru == m.mru
    } else {
        m2.focus == h && m2.mru == mru_after(LayoutModel { nodes: m2.nodes, ..m }, h)
    }
    &&& m2.zoomed == (if m.zoomed == Some(h) {
        m.zoomed
    } else {
        None
    })
    &&& m2.dock_visibility == show_dock(m.dock_visibility, r)
}

/// What `open(from, facts, kind)` does and returns (LT-16, LT-19, LT-20,
/// LT-29, LT-30): the panel that was focused, revealed or made.
///
/// A context that is open is never opened twice (LT-19): the plan makes a
/// panel only when no panel shows the key. A panel that is made lands in a
/// dock only when that dock holds the group the opener's target link names
/// (LT-16).
pub open spec fn open_post(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    kind: OpenKind,
    p: PanelId,
    next: nat,
) -> bool {
    let plan = open_plan(m, from, facts, kind);
    match plan {
        OpenPlan::Focus(q) => p == q && m.info.contains_key(q) && m.info[q].facts.context
            == facts.context && open_focus_post(m, m2, q),
        OpenPlan::Reveal(q) => p == q && m.info.contains_key(q) && m.info[q].facts.context
            == facts.context && open_reveal_post(m, m2, q),
        _ => {
            &&& forall|q: PanelId| #[trigger]
                m.info.contains_key(q) ==> m.info[q].facts.context != facts.context
            &&& plan_lands(m, from, plan)
            &&& room_for(m, plan)
            &&& open_create_post(m, m2, from, facts, kind, plan, p, next)
            &&& allowed_region(m, from, m2.nodes[m2.info[p].group].region)
        },
    }
}

/// L1-7: a plan that makes a new group beside group `g` along `axis` is
/// one that `split`'s rules allow ([`split_fits`]), since a new group is
/// made by them (LT-3): an open succeeds there only where the split fits.
/// Every other plan needs no room in the splits.
pub open spec fn room_for(m: LayoutModel, plan: OpenPlan) -> bool {
    match plan {
        OpenPlan::Beside(g, axis, _) => split_fits(m, g, axis),
        _ => true,
    }
}

/// Why `open` was refused.
pub open spec fn open_err(
    m: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    kind: OpenKind,
    next: nat,
    e: EditError,
) -> bool {
    if !m.info.contains_key(from) {
        e is Stale
    } else if facts.role is Start {
        e is StartPanel
    } else if (kind is Preview && m.info[from].facts.role !is Navigation) || (kind is Thread
        && m.info[from].facts.role !is Timeline) {
        e is NotNavigation
    } else {
        &&& found(m, facts.context) is None
        &&& if next == u64::MAX {
            e is Exhausted
        } else {
            match open_plan(m, from, facts, kind) {
                OpenPlan::Beside(g, axis, _) => beside_err(m, g, axis, e),
                _ => false,
            }
        }
    }
}

/// LT-43: where a thread opened as a tab lands, for a context that is not
/// open. From a timeline in the centre it is a tab of the timeline's own
/// group: with `replaces`, in place of the timeline's marked thread panel
/// when that is still in the group, and otherwise after the active tab
/// ([`own_tab_plan`]). From a timeline in a dock it lands where a thread
/// open does (LT-30), whatever `replaces` says: in the timeline's thread
/// place, else in the default target, so nothing enters a dock without a
/// link (LT-16).
pub open spec fn thread_tab_plan(m: LayoutModel, from: PanelId, replaces: bool) -> OpenPlan {
    if m.nodes[m.info[from].group].region is Centre {
        own_tab_plan(m, from, replaces)
    } else {
        create_plan(m, from, OpenKind::Thread)
    }
}

/// The closed-list entry of the thread tab that `open_thread_tab` replaces,
/// if it replaces one (LT-4).
pub open spec fn thread_tab_closes(
    m: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    replaces: bool,
) -> Option<ClosedPanel> {
    if found(m, facts.context) is None {
        open_closes(m, thread_tab_plan(m, from, replaces))
    } else {
        None
    }
}

/// LT-43: what `open_thread_tab(from, facts, replaces)` does and returns
/// (D60).
///
/// A context that is open is focused and nothing is made, as for any open
/// (LT-19). Otherwise one panel is made where [`thread_tab_plan`] says,
/// marked as the timeline's thread panel and focused. From a timeline in
/// the centre it is in the timeline's own group: with `replaces`, in place
/// of the timeline's earlier thread tab, at its tab index, when that tab is
/// still in the group, and else as a new tab. The replaced panel is the
/// only panel that leaves; every other panel keeps its facts and its group;
/// no other panel carries the timeline's thread mark afterwards (without
/// `replaces` an earlier thread tab stays and loses it, WF-12), and a mark
/// changes only by being cleared; every link afterwards was a link before,
/// so none is made; and the new panel is in a dock only when that dock
/// holds the group the timeline's target link names (LT-16).
pub open spec fn thread_tab_post(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    replaces: bool,
    p: PanelId,
    next: nat,
) -> bool {
    match found(m, facts.context) {
        Some(q) => p == q && m.info.contains_key(q) && m.info[q].facts.context == facts.context
            && open_focus_post(m, m2, q),
        None => {
            let plan = thread_tab_plan(m, from, replaces);
            let g = m.info[from].group;
            &&& forall|q: PanelId| #[trigger]
                m.info.contains_key(q) ==> m.info[q].facts.context != facts.context
            &&& plan_lands(m, from, plan)
            &&& open_create_post(m, m2, from, facts, OpenKind::Thread, plan, p, next)
            &&& allowed_region(m, from, m2.nodes[m2.info[p].group].region)
            &&& m.nodes[g].region is Centre ==> m2.info[p].group == g
            &&& m2.info[p].opened_by == Some((from, OpenedAs::Thread))
            &&& forall|l: Link| #[trigger] m2.links.contains(l) ==> m.links.contains(l)
        },
    }
}

/// Why `open_thread_tab` was refused. It does not depend on
/// `messages.threads.tab_replaces`, and want of room is no reason: a thread tab
/// lands in a group that is there (LT-43).
pub open spec fn thread_tab_err(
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
    } else if m.info[from].facts.role !is Timeline {
        e is NotNavigation
    } else {
        &&& found(m, facts.context) is None
        &&& e is Exhausted
        &&& next == u64::MAX
    }
}

/// The centre's most recently focused tab group, else its first tab group:
/// where a panel lands that no panel opened (LT-34, LT-35).
pub open spec fn default_group(m: LayoutModel) -> NodeId {
    match first_such(m.mru, pick_pred(m.nodes, Some(Region::Centre), None, false)) {
        Some(g) => g,
        None => edge_leaf(m.nodes, m.roots[Region::Centre], false),
    }
}

/// What making panel `p` with `facts` where `plan` says, and focusing it,
/// does (LT-3): `p` is fresh, unmarked, and the active tab of its group,
/// which is focused. The plan's replaced panel is the only panel that
/// leaves; every other panel keeps its facts, its group and, while the
/// panel that opened it is there, its mark (LT-20, D99); nothing outside
/// the landing region changes, and the links are repaired.
pub open spec fn made_post(
    m: LayoutModel,
    m2: LayoutModel,
    facts: PanelFacts,
    plan: OpenPlan,
    p: PanelId,
    next: nat,
) -> bool {
    let h = m2.info[p].group;
    let r = m2.nodes[h].region;
    &&& p.spec_raw() == next
    &&& !m.info.contains_key(p)
    &&& m2.info.contains_key(p)
    &&& m2.info[p].facts == facts
    &&& m2.info[p].opened_by is None
    &&& m2.is_group(h)
    &&& m2.tabs(h)[m2.nodes[h].kind->active as int] == p
    &&& placed(m, m2, plan, p)
    &&& panels_stay(m, m2)
    &&& marks_stay(m, m2)
    &&& same_outside(m, m2, r)
    &&& m2.dock_size == m.dock_size
    &&& m2.links == repaired_links(m2, m.links, None, None, false)
    &&& m2.focus == h
    &&& m2.mru == mru_after(LayoutModel { nodes: m2.nodes, ..m }, h)
    &&& m2.zoomed == (if m.zoomed == Some(h) {
        m.zoomed
    } else {
        None
    })
    &&& m2.dock_visibility == show_dock(m.dock_visibility, r)
}

/// What bringing back the context of `facts` does (LT-34, LT-35), with
/// `place` the tab group and index a closed panel was in, if that is
/// asked for. Open-existing comes first: a panel that shows the context is
/// focused (LT-19). Otherwise a panel is made at `place` when its group is
/// still a live tab group, and else in the default group, in the centre.
/// A start panel where it lands is replaced.
pub open spec fn summon_plan(
    m: LayoutModel,
    facts: PanelFacts,
    place: Option<(NodeId, usize)>,
) -> OpenPlan {
    match found(m, facts.context) {
        Some(q) => OpenPlan::Focus(q),
        None => if place is Some && m.is_group(place.unwrap().0) {
            let g = place.unwrap().0;
            let idx = place.unwrap().1;
            if replaces_start(m, g) {
                OpenPlan::Replace(m.tabs(g)[0])
            } else if idx <= m.tabs(g).len() {
                OpenPlan::TabAt(g, idx)
            } else {
                OpenPlan::TabAt(g, m.tabs(g).len() as usize)
            }
        } else {
            land_in(m, default_group(m), OpenKind::Target)
        },
    }
}

/// What carrying out [`summon_plan`] does and returns: the panel that was
/// focused or made. No second panel of an open context is made (LT-19).
/// With a `place`, as `reopen_closed` gives one, a panel found open is
/// opened, which ends its preview (LT-34); without one, as for `jump`, it
/// is only focused, and its preview stays (LT-35, D99).
pub open spec fn summon_post(
    m: LayoutModel,
    m2: LayoutModel,
    facts: PanelFacts,
    place: Option<(NodeId, usize)>,
    p: PanelId,
    next: nat,
) -> bool {
    let plan = summon_plan(m, facts, place);
    &&& m2.focused_panel() == p
    &&& m2.info[p].facts.context == facts.context
    &&& match plan {
        OpenPlan::Focus(q) => p == q && m.info.contains_key(q) && if place is Some {
            open_focus_post(m, m2, q)
        } else {
            jump_focus_post(m, m2, q)
        },
        _ => {
            &&& forall|q: PanelId| #[trigger]
                m.info.contains_key(q) ==> m.info[q].facts.context != facts.context
            &&& plan_fits(m, plan)
            &&& made_post(m, m2, facts, plan, p, next)
        },
    }
}

/// LT-35 (D205): some tab group has context `key` in front: its active tab
/// shows it. Any tab group counts, focused or not and in any region.
pub open spec fn in_front(m: LayoutModel, key: ContextKey) -> bool {
    exists|g: NodeId| #[trigger]
        m.is_group(g) && m.info[m.tabs(g)[m.nodes[g].kind->active as int]].facts.context == key
}

/// LT-35 (D205): the panels whose place a jump may take: the previews.
/// Whose preview it is does not matter, only that its opener is another
/// panel, which therefore stays when the preview goes.
pub open spec fn replaceable_preview(m: LayoutModel) -> spec_fn(PanelId) -> bool {
    |p: PanelId|
        m.info.contains_key(p) && match m.info[p].opened_by {
            Some((opener, OpenedAs::Preview)) => opener != p,
            _ => false,
        }
}

/// The centre's tab groups that hold a preview.
pub open spec fn holds_a_preview(m: LayoutModel) -> spec_fn(NodeId) -> bool {
    |g: NodeId|
        m.is_group(g) && m.nodes[g].region is Centre && first_such(
            m.tabs(g),
            replaceable_preview(m),
        ) is Some
}

/// LT-35 (D205): the panel whose place a jump to context `key` takes, if it
/// takes one. A context that is open takes none: its panel is focused. A
/// context that no panel shows takes the place of the first preview tab of
/// the centre group that had focus last among those that hold one.
pub open spec fn jump_place(m: LayoutModel, key: ContextKey) -> Option<PanelId> {
    if found(m, key) is Some {
        None
    } else {
        match first_such(m.mru, holds_a_preview(m)) {
            Some(g) => first_such(m.tabs(g), replaceable_preview(m)),
            None => None,
        }
    }
}

/// What a jump to the context of `facts` does (LT-35): it takes the place
/// [`jump_place`] names, and otherwise brings the context back as
/// [`summon_plan`] does without a place.
pub open spec fn jump_plan(m: LayoutModel, facts: PanelFacts) -> OpenPlan {
    match jump_place(m, facts.context) {
        Some(u) => OpenPlan::Replace(u),
        None => summon_plan(m, facts, None),
    }
}

/// LT-35 (D205): what a jump that takes the place of preview `u` does. The
/// fresh panel `p` with `facts` stands in `u`'s tab group at `u`'s tab
/// index, is the active tab there, and is the preview of the panel `u` was
/// the preview of. `u` is the only panel that leaves; every other panel
/// keeps its facts, its group and, while the panel that opened it is there,
/// its mark; nothing outside the centre changes, and the links are
/// repaired. As for a preview open, a timeline that takes a timeline's place
/// takes over its thread place ([`timeline_replaced`]). The group is focused,
/// and a zoom on another group is cleared.
pub open spec fn preview_taken_post(
    m: LayoutModel,
    m2: LayoutModel,
    facts: PanelFacts,
    u: PanelId,
    p: PanelId,
    next: nat,
) -> bool {
    let g = m.info[u].group;
    let giver = timeline_replaced(m, u, facts);
    &&& p.spec_raw() == next
    &&& !m.info.contains_key(p)
    &&& m2.info.contains_key(p)
    &&& m2.info[p].facts == facts
    &&& m2.info[p].opened_by == m.info[u].opened_by
    &&& placed(m, m2, OpenPlan::Replace(u), p)
    &&& panels_stay(m, m2)
    &&& forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && m2.info.contains_key(q) ==> m2.info[q].opened_by == mark_given(
            m.info[q].opened_by,
            giver,
            p,
            m2,
        )
    &&& same_outside(m, m2, Region::Centre)
    &&& m2.dock_size == m.dock_size
    &&& m2.dock_visibility == m.dock_visibility
    &&& m2.links == links_given(repaired_links(m2, m.links, None, None, false), m, giver, p)
    &&& m2.focus == g
    &&& m2.mru == mru_after(LayoutModel { nodes: m2.nodes, ..m }, g)
    &&& m2.zoomed == (if m.zoomed == Some(g) {
        m.zoomed
    } else {
        None
    })
}

/// What carrying out [`jump_plan`] does and returns (LT-35): the panel that
/// was focused or made. With no preview to replace it is [`summon_post`]
/// without a place, so a context that is open is only focused and keeps its
/// mark, and one that is made has none.
pub open spec fn jump_post(
    m: LayoutModel,
    m2: LayoutModel,
    facts: PanelFacts,
    p: PanelId,
    next: nat,
) -> bool {
    match jump_place(m, facts.context) {
        Some(u) => {
            &&& forall|q: PanelId| #[trigger]
                m.info.contains_key(q) ==> m.info[q].facts.context != facts.context
            &&& m.info.contains_key(u)
            &&& m.panel_region(u) is Centre
            &&& m2.focused_panel() == p
            &&& preview_taken_post(m, m2, facts, u, p, next)
        },
        None => summon_post(m, m2, facts, None, p, next),
    }
}

/// What `open` returns to the public edit: the panel, whether it was made,
/// and the closed-list entry of a panel it replaced.
pub(crate) struct OpenOut {
    pub panel: PanelId,
    pub created: bool,
    pub entry: Option<ClosedPanel>,
}

/// Whether two marks are of the same kind.
fn same_mark(a: OpenedAs, b: OpenedAs) -> (r: bool)
    ensures
        r == (a == b),
{
    matches!((a, b), (OpenedAs::Preview, OpenedAs::Preview) | (OpenedAs::Thread, OpenedAs::Thread))
}

impl Arena {
    /// The first tab of group `g` that shows `key`.
    fn tab_showing(&self, g: NodeId, key: ContextKey) -> (r: Option<PanelId>)
        requires
            self.repr_ok(),
            self@.core(),
            self@.is_group(g),
        ensures
            r == first_such(self@.tabs(g), shows(self@, key)),
            r matches Some(q) ==> self@.info.contains_key(q) && self@.info[q].facts.context == key,
    {
        let ghost pred = shows(self@, key);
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
                pred == shows(self@, key),
                first_such(tabs@, pred) == first_such(tabs@.skip(k as int), pred),
            decreases tabs@.len() - k,
        {
            let p = get(&tabs, k);
            proof {
                self@.lemma_tab(g, k as int);
            }
            if self.panel_facts(p).context.same(key) {
                proof {
                    assert(tabs@.skip(k as int)[0] == p);
                }
                return Some(p);
            }
            proof {
                lemma_first_such_step(tabs@, pred, k as int);
            }
            k += 1;
        }
        proof {
            assert(tabs@.skip(tabs@.len() as int).len() == 0);
        }
        None
    }

    /// `find`: the open panel that shows `key`, if any (LT-19).
    pub(crate) fn find_op(&self, key: ContextKey) -> (r: Option<PanelId>)
        requires
            self.repr_ok(),
            self@.wf(),
        ensures
            r == found(self@, key),
            r matches Some(q) ==> self@.info.contains_key(q) && self@.info[q].facts.context == key,
            r is None ==> forall|q: PanelId| #[trigger]
                self@.info.contains_key(q) ==> self@.info[q].facts.context != key,
    {
        let ghost m = self@;
        let ghost pred = holds(m, key);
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
                pred == holds(m, key),
                first_such(mru@, pred) == first_such(mru@.skip(k as int), pred),
            decreases mru@.len() - k,
        {
            let g = get(&mru, k);
            proof {
                assert(m.is_group(m.mru[k as int]));
            }
            let hit = self.tab_showing(g, key);
            if hit.is_some() {
                proof {
                    assert(mru@.skip(k as int)[0] == g);
                    assert(pred(g));
                }
                return hit;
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
        let ids = self.panel_ids();
        let mut best: Option<PanelId> = None;
        let mut j: usize = 0;
        while j < ids.len()
            invariant
                j <= ids@.len(),
                self@ == m,
                self.repr_ok(),
                forall|p: PanelId| ids@.contains(p) <==> m.info.contains_key(p),
                match best {
                    Some(b) => m.info.contains_key(b) && m.info[b].facts.context == key && forall|
                        i: int,
                    |
                        0 <= i < j && m.info[#[trigger] ids@[i]].facts.context == key
                            ==> b.spec_raw() <= ids@[i].spec_raw(),
                    None => forall|i: int|
                        0 <= i < j ==> m.info[#[trigger] ids@[i]].facts.context != key,
                },
            decreases ids@.len() - j,
        {
            let p = get(&ids, j);
            proof {
                assert(ids@.contains(ids@[j as int]));
            }
            if self.panel_facts(p).context.same(key) {
                let better = match best {
                    Some(b) => p.raw < b.raw,
                    None => true,
                };
                if better {
                    best = Some(p);
                }
            }
            j += 1;
        }
        proof {
            match best {
                Some(b) => {
                    assert forall|q: PanelId| #[trigger]
                        m.info.contains_key(q) && m.info[q].facts.context
                            == key implies b.spec_raw() <= q.spec_raw() by {
                        assert(ids@.contains(q));
                        let i = choose|i: int| 0 <= i < ids@.len() && ids@[i] == q;
                        assert(m.info[ids@[i]].facts.context == key);
                    }
                    assert(least_showing(m, key, b));
                    let c = choose|p: PanelId| least_showing(m, key, p);
                    assert(least_showing(m, key, c));
                    assert(c.spec_raw() == b.spec_raw());
                    assert(c == b);
                },
                None => {
                    assert forall|q: PanelId| #[trigger]
                        m.info.contains_key(q) implies m.info[q].facts.context != key by {
                        assert(ids@.contains(q));
                        let i = choose|i: int| 0 <= i < ids@.len() && ids@[i] == q;
                        assert(m.info[ids@[i]].facts.context != key);
                    }
                    assert forall|p: PanelId| !least_showing(m, key, p) by {
                        if m.info.contains_key(p) {
                            assert(m.info[p].facts.context != key);
                        }
                    }
                },
            }
        }
        best
    }

    /// The panel that `opener` opened as its preview or thread panel
    /// (WF-12).
    pub(crate) fn marked_by_op(&self, opener: PanelId, kind: OpenedAs) -> (r: Option<PanelId>)
        requires
            self.repr_ok(),
            self@.core(),
        ensures
            r == marked_by(self@, opener, kind),
            r matches Some(u) ==> is_marked(self@, u, opener, kind) && forall|x: PanelId|
                is_marked(self@, x, opener, kind) ==> x == u,
            r is None ==> forall|x: PanelId| !is_marked(self@, x, opener, kind),
    {
        let ghost m = self@;
        let ids = self.panel_ids();
        let mut k: usize = 0;
        while k < ids.len()
            invariant
                k <= ids@.len(),
                self.repr_ok(),
                self@ == m,
                m.core(),
                forall|p: PanelId| ids@.contains(p) <==> m.info.contains_key(p),
                forall|i: int| 0 <= i < k ==> !is_marked(m, #[trigger] ids@[i], opener, kind),
            decreases ids@.len() - k,
        {
            let u = get(&ids, k);
            proof {
                assert(ids@.contains(ids@[k as int]));
            }
            let hit = match self.panel_mark(u) {
                Some((q, kd)) => q.same(opener) && same_mark(kd, kind),
                None => false,
            };
            if hit {
                proof {
                    assert(is_marked(m, u, opener, kind));
                    assert forall|x: PanelId| is_marked(m, x, opener, kind) implies x == u by {
                        reveal(LayoutModel::marks_unique);
                        assert(m.info[x].opened_by == m.info[u].opened_by);
                    }
                }
                return Some(u);
            }
            k += 1;
        }
        proof {
            assert forall|x: PanelId| !is_marked(m, x, opener, kind) by {
                if m.info.contains_key(x) {
                    assert(ids@.contains(x));
                    let i = choose|i: int| 0 <= i < ids@.len() && ids@[i] == x;
                    assert(!is_marked(m, ids@[i], opener, kind));
                }
            }
        }
        None
    }

    /// The tab group `from`'s target link names, if it has one (WF-11).
    pub(crate) fn link_target_op(&self, from: PanelId) -> (r: Option<NodeId>)
        requires
            self@.core(),
        ensures
            r == link_target(self@, from),
            r matches Some(t) ==> self@.links.contains(Link::Target { from, to: t }),
    {
        let ghost m = self@;
        let ls = self.links();
        let mut k: usize = 0;
        while k < ls.len()
            invariant
                k <= ls@.len(),
                self@ == m,
                m.core(),
                m.links == seq_set(ls@),
                forall|i: int| 0 <= i < k ==> !targets_from(#[trigger] ls@[i], from),
            decreases ls@.len() - k,
        {
            match get(&ls, k) {
                Link::Target { from: f, to } if f.same(from) => {
                    proof {
                        assert(ls@.contains(ls@[k as int]));
                        assert(m.links.contains(Link::Target { from, to }));
                        let c = choose|t: NodeId| m.links.contains(Link::Target { from, to: t });
                        assert(c == to) by {
                            reveal(target_unique);
                        }
                    }
                    return Some(to);
                },
                _ => {},
            }
            k += 1;
        }
        proof {
            assert forall|t: NodeId| !m.links.contains(Link::Target { from, to: t }) by {
                if ls@.contains(Link::Target { from, to: t }) {
                    let i = choose|i: int|
                        0 <= i < ls@.len() && ls@[i] == (Link::Target { from, to: t });
                    assert(!targets_from(ls@[i], from));
                }
            }
        }
        None
    }

    /// `default_target`: where `from`'s opens land when it has no target
    /// link (D17). It is always in the centre.
    pub(crate) fn default_target_op(&self, from: PanelId) -> (r: OpenTarget)
        requires
            self.repr_ok(),
            self@.wf(),
            self@.info.contains_key(from),
        ensures
            r == default_target(self@, from),
            match r {
                OpenTarget::Group(g) => self@.is_group(g) && self@.nodes[g].region is Centre,
                OpenTarget::RightOf(g) => g == self@.info[from].group && self@.is_group(g)
                    && self@.nodes[g].region is Centre && self@.info[from].facts.role !is Start,
            },
    {
        let ghost m = self@;
        let gf = self.panel_group(from);
        proof {
            m.lemma_panel(from);
        }
        if is_start(self.panel_facts(from).role) {
            return OpenTarget::Group(gf);
        }
        if let Some(g) = self.mru_pick(Some(Region::Centre), Some(gf), false) {
            return OpenTarget::Group(g);
        }
        proof {
            m.lemma_roots();
        }
        let root = match self.root(Region::Centre) {
            Some(c) => c,
            None => gf,
        };
        let a = self.edge_leaf(root, false);
        let b = self.edge_leaf(root, true);
        if !a.same(gf) {
            OpenTarget::Group(a)
        } else if !b.same(gf) {
            OpenTarget::Group(b)
        } else {
            OpenTarget::RightOf(gf)
        }
    }

    /// Rules 5 and 6 for an open into tab group `g`.
    pub(crate) fn land_in_op(&self, g: NodeId, kind: OpenKind) -> (r: OpenPlan)
        requires
            self.repr_ok(),
            self@.core(),
            self@.is_group(g),
        ensures
            r == land_in(self@, g, kind),
            match r {
                OpenPlan::Replace(u) => self@.info.contains_key(u) && self@.info[u].group == g
                    && self@.info[u].facts.role is Start,
                OpenPlan::Tab(x) => x == g && !replaces_start(self@, g),
                OpenPlan::Beside(x, _, _) => x == g,
                _ => false,
            },
    {
        proof {
            self@.lemma_node(g);
            self@.lemma_tab(g, 0);
        }
        let first = get(&self.tabs(g), 0);
        if is_start(self.panel_facts(first).role) {
            OpenPlan::Replace(first)
        } else {
            match kind {
                OpenKind::Beside(axis, side) => OpenPlan::Beside(g, axis, side),
                _ => OpenPlan::Tab(g),
            }
        }
    }

    /// Where a thread that becomes a tab of timeline `from`'s own group goes
    /// (LT-43).
    fn own_tab_op(&self, from: PanelId, replaces: bool) -> (r: OpenPlan)
        requires
            self.repr_ok(),
            self@.core(),
            self@.info.contains_key(from),
        ensures
            r == own_tab_plan(self@, from, replaces),
    {
        let g = self.panel_group(from);
        let earlier = if replaces {
            self.marked_by_op(from, OpenedAs::Thread)
        } else {
            None
        };
        match earlier {
            Some(u) if !u.same(from) && self.panel_group(u).same(g) => OpenPlan::Replace(u),
            _ => OpenPlan::Tab(g),
        }
    }

    /// Whether group `g` holds a timeline's thread panel (LT-30).
    fn has_thread(&self, g: NodeId) -> (r: bool)
        requires
            self.repr_ok(),
            self@.core(),
            self@.is_group(g),
        ensures
            r == (first_such(self@.tabs(g), thread_marked(self@)) is Some),
    {
        let ghost pred = thread_marked(self@);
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
                pred == thread_marked(self@),
                first_such(tabs@, pred) == first_such(tabs@.skip(k as int), pred),
            decreases tabs@.len() - k,
        {
            let p = get(&tabs, k);
            proof {
                self@.lemma_tab(g, k as int);
            }
            if matches!(self.panel_mark(p), Some((_, OpenedAs::Thread))) {
                proof {
                    assert(tabs@.skip(k as int)[0] == p);
                    assert(pred(p));
                }
                return true;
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
        false
    }

    /// The most recent tab group of the centre, other than `own`, that holds
    /// a timeline's thread panel (LT-30).
    pub(crate) fn thread_group_op(&self, own: NodeId) -> (r: Option<NodeId>)
        requires
            self.repr_ok(),
            self@.wf(),
        ensures
            r == first_such(self@.mru, holds_thread(self@, own)),
            r matches Some(g) ==> holds_thread(self@, own)(g),
    {
        let ghost m = self@;
        let ghost pred = holds_thread(m, own);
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
                pred == holds_thread(m, own),
                first_such(mru@, pred) == first_such(mru@.skip(k as int), pred),
            decreases mru@.len() - k,
        {
            let g = get(&mru, k);
            proof {
                assert(m.is_group(m.mru[k as int]));
            }
            if matches!(self.region(g), Region::Centre) && !g.same(own) && self.has_thread(g) {
                proof {
                    assert(mru@.skip(k as int)[0] == g);
                    assert(pred(g));
                }
                return Some(g);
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

    /// Whether a thread that `plan` puts somewhere gives timeline `from` its
    /// thread place (LT-30).
    fn makes_place_op(&self, from: PanelId, kind: OpenKind, plan: OpenPlan) -> (r: bool)
        requires
            self.repr_ok(),
            self@.wf(),
            self@.info.contains_key(from),
            plan_lands(self@, from, plan),
        ensures
            r == makes_thread_place(self@, from, kind, plan),
    {
        let own = self.panel_group(from);
        proof {
            self@.lemma_panel(from);
        }
        matches!(kind, OpenKind::Thread) && matches!(self.region(own), Region::Centre)
            && self.link_target_op(from).is_none() && match plan {
            OpenPlan::Replace(u) => !self.panel_group(u).same(own),
            OpenPlan::Tab(g) => !g.same(own),
            OpenPlan::Beside(_, _, _) => true,
            _ => false,
        }
    }

    /// Rules 2 to 6: where an open of a context that is not open lands.
    fn create_plan_op(&self, from: PanelId, kind: OpenKind) -> (r: OpenPlan)
        requires
            self.repr_ok(),
            self@.wf(),
            self@.info.contains_key(from),
            kind is Thread ==> self@.info[from].facts.role is Timeline,
        ensures
            r == create_plan(self@, from, kind),
            plan_lands(self@, from, r),
    {
        let ghost m = self@;
        // A kept panel takes no preview's place (rule 4).
        let old = match kind {
            OpenKind::Preview => self.marked_by_op(from, OpenedAs::Preview),
            OpenKind::Thread => self.marked_by_op(from, OpenedAs::Thread),
            _ => None,
        };
        let link = self.link_target_op(from);
        proof {
            lemma_links_ok(m);
            m.lemma_panel(from);
            if let Some(u) = old {
                m.lemma_panel(u);
            }
        }
        let replaced = if matches!(kind, OpenKind::Thread) {
            match (old, link) {
                (Some(u), Some(t)) if !u.same(from) && self.panel_group(u).same(t) => Some(u),
                _ => None,
            }
        } else {
            match old {
                Some(u) if !u.same(from) => {
                    let r = self.region(self.panel_group(u));
                    let allowed = matches!(r, Region::Centre) || match link {
                        Some(t) => self.region(t).same(r),
                        None => false,
                    };
                    if allowed {
                        Some(u)
                    } else {
                        None
                    }
                },
                _ => None,
            }
        };
        if let Some(u) = replaced {
            return OpenPlan::Replace(u);
        }
        let g = self.panel_group(from);
        if matches!(kind, OpenKind::Thread) && link.is_none()
            && matches!(
            self.region(g),
            Region::Centre
        ) {
            // A timeline of the centre without a thread place: where threads
            // are shown already. Without such a group the default target
            // below is a group that is there, and in a centre that is not
            // split a new one to the right of the timeline's own.
            if let Some(t) = self.thread_group_op(g) {
                let plan = self.land_in_op(t, kind);
                proof {
                    if let OpenPlan::Replace(u) = plan {
                        m.lemma_panel(u);
                    }
                }
                return plan;
            }
        }
        match link {
            Some(t) => {
                let plan = self.land_in_op(t, kind);
                proof {
                    if let OpenPlan::Replace(u) = plan {
                        m.lemma_panel(u);
                    }
                }
                plan
            },
            None => match self.default_target_op(from) {
                OpenTarget::Group(g) => {
                    let plan = self.land_in_op(g, kind);
                    proof {
                        if let OpenPlan::Replace(u) = plan {
                            m.lemma_panel(u);
                            if u == from {
                            }
                        }
                    }
                    plan
                },
                OpenTarget::RightOf(g) => match kind {
                    OpenKind::Beside(axis, side) => OpenPlan::Beside(g, axis, side),
                    _ => OpenPlan::Beside(g, Axis::Horizontal, Side::After),
                },
            },
        }
    }

    /// Sets or clears the mark of panel `p` (WF-12).
    pub(crate) fn set_mark(&mut self, p: PanelId, mark: Option<(PanelId, OpenedAs)>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.info.contains_key(p),
            mark_fits(old(self)@, p, mark),
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.wf(),
            final(self)@ == (LayoutModel {
                info: old(self)@.info.insert(
                    p,
                    PanelInfoModel { opened_by: mark, ..old(self)@.info[p] },
                ),
                ..old(self)@
            }),
    {
        let ghost m = self@;
        self.table_set_mark(p, mark);
        proof {
            lemma_set_mark_core(m, self@, p, mark);
            lemma_set_mark_rest(m, self@, p, mark);
        }
    }

    /// Shows the dock that holds tab group `g` when it is hidden.
    fn show_region(&mut self, g: NodeId)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.is_group(g),
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.wf(),
            final(self)@ == (LayoutModel {
                dock_visibility: show_dock(old(self)@.dock_visibility, old(self)@.nodes[g].region),
                ..old(self)@
            }),
    {
        let ghost m = self@;
        let r = self.region(g);
        if !matches!(r, Region::Centre) && matches!(self.dock_visibility(r), Visibility::Hidden) {
            self.set_dock_visibility(r, Visibility::Shown);
            proof {
                lemma_frame(m, self@);
                lemma_wf_local(m, self@);
            }
        }
    }

    /// Makes panel `q` the active tab of its group, which it returns.
    /// Nothing else changes.
    fn activate_panel(&mut self, q: PanelId) -> (g: NodeId)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.info.contains_key(q),
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.wf(),
            g == old(self)@.info[q].group,
            final(self)@.is_group(g),
            final(self)@ == (LayoutModel {
                nodes: with_kind(
                    old(self)@,
                    g,
                    with_active(old(self)@, g, old(self)@.tabs(g).index_of(q) as nat),
                ),
                ..old(self)@
            }),
    {
        let ghost m = self@;
        let g = self.panel_group(q);
        proof {
            m.lemma_panel(q);
            m.lemma_node(g);
            let tabs = m.tabs(g);
            let x = choose|x: int| 0 <= x < tabs.len() && tabs[x] == q;
            assert(tabs.index_of(q) == x);
        }
        let tabs = self.tabs(g);
        let i = if let Some(i) = index_of_panel(&tabs, q) {
            i
        } else {
            proof {
                assert(false);
            }
            0
        };
        proof {
            assert(m.tabs(g).index_of(q) == i as int);
        }
        self.activate(g, i);
        proof {
            let m1 = self@;
            assert(m1.nodes =~= with_kind(m, g, with_active(m, g, i as nat)));
            lemma_wf_local(m, m1);
        }
        g
    }

    /// Focuses the panel `q` that already shows the context of a jump or a
    /// send-as, and leaves its mark (LT-31, LT-35, D99).
    pub(crate) fn jump_existing(&mut self, q: PanelId)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.info.contains_key(q),
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.wf(),
            jump_focus_post(old(self)@, final(self)@, q),
    {
        let g = self.activate_panel(q);
        self.focus_set(g);
    }

    /// Rule 1: focuses the panel `q` that already shows the context, or
    /// reveals it for a preview open (LT-19, LT-29).
    pub(crate) fn open_existing(&mut self, q: PanelId, reveal: bool)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.info.contains_key(q),
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.wf(),
            final(self)@.info.dom() == old(self)@.info.dom(),
            if reveal {
                open_reveal_post(old(self)@, final(self)@, q)
            } else {
                open_focus_post(old(self)@, final(self)@, q)
            },
    {
        let ghost m = self@;
        let g = self.activate_panel(q);
        if reveal {
            self.show_region(g);
            let other_zoom = match self.zoomed() {
                Some(z) => !z.same(g),
                None => false,
            };
            if other_zoom {
                self.unzoom();
            }
        } else {
            self.end_preview(q);
            proof {
                assert(self@.info.dom() =~= m.info.dom());
            }
            self.focus_set(g);
        }
    }

    /// The tree edit of an open that makes panel `p`: `p` replaces a panel,
    /// joins a group as a tab, or becomes a new group (LT-3). Returns the
    /// group that holds `p` and the closed-list entry of a replaced panel.
    fn open_place(&mut self, plan: OpenPlan, p: PanelId, facts: PanelFacts) -> (r: Result<
        (NodeId, Option<ClosedPanel>),
        EditError,
    >)
        requires
            old(self).repr_ok(),
            old(self)@.core(),
            !old(self)@.info.contains_key(p),
            facts.role !is Start,
            plan_fits(old(self)@, plan),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok((h, entry)) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.core()
                    &&& placed_tree(old(self)@, final(self)@, plan, p, facts, h)
                    &&& room_for(old(self)@, plan)
                    &&& entry == open_closes(old(self)@, plan)
                },
                Err(e) => match plan {
                    OpenPlan::Beside(g, axis, _) => beside_err(old(self)@, g, axis, e),
                    _ => false,
                },
            },
    {
        let ghost m = self@;
        proof {
            m.lemma_roots();
        }
        match plan {
            OpenPlan::Replace(u) => {
                proof {
                    m.lemma_panel(u);
                    let tabs = m.tabs(m.info[u].group);
                    let x = choose|x: int| 0 <= x < tabs.len() && tabs[x] == u;
                    assert(tabs.index_of(u) == x);
                }
                let uf = self.panel_facts(u);
                let (g, i) = self.replace_panel(u, p, facts);
                proof {
                    assert(m.tabs(g).index_of(u) == i as int);
                }
                self.activate(g, i);
                let entry = if is_start(uf.role) {
                    None
                } else {
                    Some(ClosedPanel { facts: uf, group: g, index: i })
                };
                proof {
                    let m1 = self@;
                    assert(m1.info.dom() =~= m.info.dom().remove(u).insert(p));
                    assert(m1.nodes =~= m.nodes.insert(g, m1.nodes[g]));
                    assert(same_outside(m, m1, m1.nodes[g].region));
                }
                Ok((g, entry))
            },
            OpenPlan::Tab(g) => {
                proof {
                    m.lemma_node(g);
                }
                let a = self.active(g);
                let _n = self.tab_count(g);
                self.add_panel(g, a + 1, p, facts, a + 1);
                proof {
                    let m1 = self@;
                    assert(m1.info.dom() =~= m.info.dom().insert(p));
                    assert(m1.nodes =~= m.nodes.insert(g, m1.nodes[g]));
                    assert(same_outside(m, m1, m1.nodes[g].region));
                }
                Ok((g, None))
            },
            OpenPlan::TabAt(g, idx) => {
                self.add_panel(g, idx, p, facts, idx);
                proof {
                    let m1 = self@;
                    assert(m1.info.dom() =~= m.info.dom().insert(p));
                    assert(m1.nodes =~= m.nodes.insert(g, m1.nodes[g]));
                    assert(same_outside(m, m1, m1.nodes[g].region));
                }
                Ok((g, None))
            },
            OpenPlan::Beside(g, axis, side) => {
                let h = match self.add_group_beside(g, axis, side, p, facts) {
                    Ok(h) => h,
                    Err(e) => {
                        return Err(e);
                    },
                };
                proof {
                    let m1 = self@;
                    assert(m1.info.dom() =~= m.info.dom().insert(p));
                    assert(m1.tabs(h) =~= seq![p]);
                    assert(groups_kept(m, m1, None));
                }
                Ok((h, None))
            },
            _ => Ok((self.focus(), None)),
        }
    }

    /// The last step of an open that made panel `p` in group `h`: a preview
    /// open clears a zoom on another group, shows a hidden dock that
    /// received the panel and marks the panel as the opener's preview; a
    /// thread open marks it as the timeline's thread panel, and links the
    /// timeline to `h` when `plan` made that group (LT-20, LT-30).
    fn open_settle(&mut self, from: PanelId, kind: OpenKind, place: bool, p: PanelId, h: NodeId)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.info.contains_key(p),
            old(self)@.is_group(h),
            mark_fits(old(self)@, p, open_mark(from, kind)),
            place_fits(old(self)@, from, place, h),
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.wf(),
            final(self)@ == settled(old(self)@, from, kind, place, p, h),
    {
        match kind {
            OpenKind::Preview => {
                let other_zoom = match self.zoomed() {
                    Some(z) => !z.same(h),
                    None => false,
                };
                if other_zoom {
                    self.unzoom();
                }
                self.show_region(h);
                self.set_mark(p, Some((from, OpenedAs::Preview)));
            },
            OpenKind::Thread => {
                self.set_mark(p, Some((from, OpenedAs::Thread)));
                if place {
                    let ghost m1 = self@;
                    // The thread place, in the same edit (LT-30).
                    let _made = self.link_op(Link::Target { from, to: h }, FilterPair::Supported);
                    proof {
                        assert(_made is Ok);
                        lemma_no_preview_of_a_timeline(m1, from);
                    }
                }
            },
            _ => {},
        }
    }

    /// Gives panel `p` a thread place that was another timeline's: `thread`,
    /// its thread panel, is `p`'s from now on, and `place` the group `p`'s
    /// threads go to (LT-20, LT-30).
    fn take_place(&mut self, p: PanelId, thread: Option<PanelId>, place: Option<NodeId>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            place_free(old(self)@, p, thread, place),
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.wf(),
            final(self)@ == place_taken(old(self)@, p, thread, place),
    {
        if let Some(t) = thread {
            self.set_mark(t, Some((p, OpenedAs::Thread)));
        }
        if let Some(g) = place {
            let ghost m1 = self@;
            let _made = self.link_op(Link::Target { from: p, to: g }, FilterPair::Supported);
            proof {
                assert(_made is Ok);
                lemma_no_preview_of_a_timeline(m1, p);
            }
        }
    }

    /// Rules 2 to 6: makes the new panel where `plan` says, repairs, and
    /// focuses it unless the open is a preview (LT-3, LT-20, LT-30).
    pub(crate) fn open_create(
        &mut self,
        from: PanelId,
        facts: PanelFacts,
        kind: OpenKind,
        plan: OpenPlan,
        next_panel: u64,
    ) -> (r: Result<(PanelId, Option<ClosedPanel>), EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
            next_panel < u64::MAX,
            old(self)@.info.contains_key(from),
            facts.role !is Start,
            kind is Preview ==> old(self)@.info[from].facts.role is Navigation,
            kind is Thread ==> old(self)@.info[from].facts.role is Timeline,
            plan_lands(old(self)@, from, plan),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok((p, entry)) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& room_for(old(self)@, plan)
                    &&& open_create_post(
                        old(self)@,
                        final(self)@,
                        from,
                        facts,
                        kind,
                        plan,
                        p,
                        next_panel as nat,
                    )
                    &&& entry == open_closes(old(self)@, plan)
                    &&& final(self)@.panels_below(next_panel as nat + 1)
                },
                Err(e) => match plan {
                    OpenPlan::Beside(g, axis, _) => beside_err(old(self)@, g, axis, e),
                    _ => false,
                },
            },
    {
        let ghost m = self@;
        let p = PanelId { raw: next_panel };
        let old_focus = self.focus();
        let place = self.makes_place_op(from, kind, plan);
        // The timeline a previewed one replaces, with its thread panel and its
        // thread place, which the new one takes over.
        let giver = match plan {
            OpenPlan::Replace(u) if matches!(kind, OpenKind::Preview)
                && matches!(
                self.panel_facts(u).role,
                PanelRole::Timeline
            )
                && matches!(facts.role, PanelRole::Timeline) => Some(u),
            _ => None,
        };
        let (left, group) = match giver {
            Some(u) => (
                match self.marked_by_op(u, OpenedAs::Thread) {
                    Some(t) if !t.same(u) => Some(t),
                    _ => None,
                },
                self.link_target_op(u),
            ),
            None => (None, None),
        };
        // The opener's earlier preview or thread panel loses the mark the new
        // panel takes: it is replaced below, or it is no longer the one to
        // replace.
        let earlier = match kind {
            OpenKind::Preview => self.marked_by_op(from, OpenedAs::Preview),
            OpenKind::Thread => self.marked_by_op(from, OpenedAs::Thread),
            _ => None,
        };
        if let Some(u0) = earlier {
            self.set_mark(u0, None);
        }
        let ghost m0 = self@;
        proof {
            lemma_marks_cleared(m, m0, from, kind, earlier);
            assert(m0.nodes == m.nodes);
            match plan {
                OpenPlan::Replace(u) => {
                    assert(m0.info.dom().contains(u));
                },
                OpenPlan::Tab(g) => {
                    m.lemma_node(g);
                    m.lemma_tab(g, 0);
                    assert(m0.is_group(g));
                    assert(m0.info.dom().contains(m.tabs(g)[0]));
                    assert(m0.info.contains_key(m0.tabs(g)[0]));
                },
                OpenPlan::Beside(g, _, _) => {
                    assert(m0.is_group(g));
                },
                _ => {},
            }
            assert(plan_fits(m0, plan));
            assert(!m0.info.dom().contains(p));
        }
        let (h, entry) = match self.open_place(plan, p, facts) {
            Ok(x) => x,
            Err(e) => {
                return Err(e);
            },
        };
        let ghost m1 = self@;
        let q = if matches!(kind, OpenKind::Preview) {
            old_focus
        } else {
            h
        };
        proof {
            assert(m0.is_group(m.focus));
        }
        self.finish(q, None, None, false);
        let ghost m2 = self@;
        proof {
            assert(finished(m1, m2, q));
            lemma_settle_ready(m, m0, m1, m2, from, facts, kind, plan, p, h, q);
        }
        self.open_settle(from, kind, place, p, h);
        proof {
            lemma_open_create(m, m0, m1, m2, self@, from, facts, kind, plan, p, h);
        }
        if giver.is_some() {
            let ghost u = giver.unwrap();
            let ghost m3 = self@;
            proof {
                lemma_place_free(m, m3, from, facts, kind, plan, u, p, left, group);
            }
            self.take_place(p, left, group);
            proof {
                lemma_open_gives_place(m, m3, self@, from, facts, kind, plan, u, p, left, group);
            }
        }
        proof {
            lemma_open_below(m, self@, plan, p, next_panel as nat);
        }
        Ok((p, entry))
    }

    /// The centre's most recently focused tab group, else its first.
    pub(crate) fn default_group_op(&self) -> (g: NodeId)
        requires
            self.repr_ok(),
            self@.wf(),
        ensures
            g == default_group(self@),
            self@.is_group(g),
            self@.nodes[g].region is Centre,
    {
        if let Some(g) = self.mru_pick(Some(Region::Centre), None, false) {
            return g;
        }
        proof {
            self@.lemma_roots();
        }
        match self.root(Region::Centre) {
            Some(c) => self.edge_leaf(c, false),
            None => self.focus(),
        }
    }

    /// Makes a panel with `facts` where `plan` says and focuses its group
    /// (LT-3, LT-34, LT-35).
    fn open_plain(&mut self, facts: PanelFacts, plan: OpenPlan, next_panel: u64) -> (r: Result<
        (PanelId, Option<ClosedPanel>),
        EditError,
    >)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
            next_panel < u64::MAX,
            facts.role !is Start,
            plan_fits(old(self)@, plan),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok((p, entry)) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& made_post(old(self)@, final(self)@, facts, plan, p, next_panel as nat)
                    &&& entry == open_closes(old(self)@, plan)
                    &&& final(self)@.panels_below(next_panel as nat + 1)
                },
                Err(e) => match plan {
                    OpenPlan::Beside(g, axis, _) => beside_err(old(self)@, g, axis, e),
                    _ => false,
                },
            },
    {
        let ghost m = self@;
        let p = PanelId { raw: next_panel };
        let (h, entry) = match self.open_place(plan, p, facts) {
            Ok(x) => x,
            Err(e) => {
                return Err(e);
            },
        };
        let ghost m1 = self@;
        proof {
            assert(m.is_group(m.focus));
        }
        self.finish(h, None, None, false);
        proof {
            let m2 = self@;
            assert(finished(m1, m2, h));
            // This is an open of kind `Target`, which clears no mark.
            lemma_marks_cleared(m, m, p, OpenKind::Target, None);
            lemma_open_create(m, m, m1, m2, m2, p, facts, OpenKind::Target, plan, p, h);
            lemma_open_below(m, m2, plan, p, next_panel as nat);
        }
        Ok((p, entry))
    }

    /// Brings back the context of `facts`: focuses the panel that shows it,
    /// or makes one at `place` if its group is still live, else in the
    /// default group (LT-34, LT-35).
    pub(crate) fn summon_op(
        &mut self,
        facts: PanelFacts,
        place: Option<(NodeId, usize)>,
        next_panel: u64,
    ) -> (r: Result<OpenOut, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
            facts.role !is Start,
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(out) => {
                    let plan = summon_plan(old(self)@, facts, place);
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& summon_post(
                        old(self)@,
                        final(self)@,
                        facts,
                        place,
                        out.panel,
                        next_panel as nat,
                    )
                    &&& out.created == creates(plan)
                    &&& out.entry == open_closes(old(self)@, plan)
                    &&& (out.created ==> next_panel < u64::MAX)
                    &&& final(self)@.panels_below(
                        next_panel as nat + if out.created {
                            1nat
                        } else {
                            0nat
                        },
                    )
                },
                Err(e) => e is Exhausted && next_panel == u64::MAX && found(
                    old(self)@,
                    facts.context,
                ) is None,
            },
    {
        let ghost m = self@;
        if let Some(q) = self.find_op(facts.context) {
            if place.is_some() {
                self.open_existing(q, false);
                proof {
                    lemma_focused_is(m, self@, q);
                }
            } else {
                self.jump_existing(q);
                proof {
                    lemma_jumped_to_is(m, self@, q);
                }
            }
            return Ok(OpenOut { panel: q, created: false, entry: None });
        }
        if next_panel == u64::MAX {
            return Err(EditError::Exhausted);
        }
        let recorded = match place {
            Some((g, idx)) if self.is_group(g) => Some((g, idx)),
            _ => None,
        };
        let plan = if let Some((g, idx)) = recorded {
            proof {
                m.lemma_node(g);
                m.lemma_tab(g, 0);
            }
            let tabs = self.tabs(g);
            if is_start(self.panel_facts(get(&tabs, 0)).role) {
                OpenPlan::Replace(get(&tabs, 0))
            } else if idx <= tabs.len() {
                OpenPlan::TabAt(g, idx)
            } else {
                OpenPlan::TabAt(g, tabs.len())
            }
        } else {
            let g = self.default_group_op();
            self.land_in_op(g, OpenKind::Target)
        };
        match self.open_plain(facts, plan, next_panel) {
            Ok((p, entry)) => Ok(OpenOut { panel: p, created: true, entry }),
            Err(e) => Err(e),
        }
    }

    /// Whether some tab group has context `key` in front (LT-35, D205).
    pub(crate) fn in_front_op(&self, key: ContextKey) -> (r: bool)
        requires
            self.repr_ok(),
            self@.core(),
        ensures
            r == in_front(self@, key),
    {
        let ghost m = self@;
        let ids = self.node_ids();
        let mut k: usize = 0;
        while k < ids.len()
            invariant
                k <= ids@.len(),
                self.repr_ok(),
                self@ == m,
                m.core(),
                forall|n: NodeId| ids@.contains(n) <==> m.nodes.contains_key(n),
                forall|i: int|
                    0 <= i < k && m.is_group(#[trigger] ids@[i]) ==> m.info[m.tabs(
                        ids@[i],
                    )[m.nodes[ids@[i]].kind->active as int]].facts.context != key,
            decreases ids@.len() - k,
        {
            let g = get(&ids, k);
            if self.is_group(g) {
                proof {
                    m.lemma_node(g);
                }
                let p = get(&self.tabs(g), self.active(g));
                if self.panel_facts(p).context.same(key) {
                    return true;
                }
            }
            k += 1;
        }
        proof {
            assert forall|g: NodeId| #[trigger] m.is_group(g) implies m.info[m.tabs(
                g,
            )[m.nodes[g].kind->active as int]].facts.context != key by {
                assert(ids@.contains(g));
            }
        }
        false
    }

    /// The first tab of group `g` whose place a jump may take, and the panel
    /// whose preview it is (LT-35, D205).
    fn preview_tab(&self, g: NodeId) -> (r: Option<(PanelId, PanelId)>)
        requires
            self.repr_ok(),
            self@.core(),
            self@.is_group(g),
        ensures
            match r {
                Some((u, opener)) => {
                    &&& first_such(self@.tabs(g), replaceable_preview(self@)) == Some(u)
                    &&& is_marked(self@, u, opener, OpenedAs::Preview)
                    &&& opener != u
                    &&& self@.info[u].group == g
                },
                None => first_such(self@.tabs(g), replaceable_preview(self@)) is None,
            },
    {
        let ghost pred = replaceable_preview(self@);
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
                pred == replaceable_preview(self@),
                first_such(tabs@, pred) == first_such(tabs@.skip(k as int), pred),
            decreases tabs@.len() - k,
        {
            let u = get(&tabs, k);
            proof {
                self@.lemma_tab(g, k as int);
            }
            match self.panel_mark(u) {
                Some((opener, OpenedAs::Preview)) if !opener.same(u) => {
                    return Some((u, opener));
                },
                _ => {},
            }
            proof {
                lemma_first_such_step(tabs@, pred, k as int);
            }
            k += 1;
        }
        None
    }

    /// The panel whose place a jump to context `key` takes, if it takes one,
    /// and the panel whose preview it is (LT-35, D205).
    fn jump_place_op(&self, key: ContextKey) -> (r: Option<(PanelId, PanelId)>)
        requires
            self.repr_ok(),
            self@.wf(),
        ensures
            match r {
                Some((u, opener)) => {
                    &&& jump_place(self@, key) == Some(u)
                    &&& is_marked(self@, u, opener, OpenedAs::Preview)
                    &&& opener != u
                    &&& self@.panel_region(u) is Centre
                    &&& forall|q: PanelId| #[trigger]
                        self@.info.contains_key(q) ==> self@.info[q].facts.context != key
                },
                None => jump_place(self@, key) is None,
            },
    {
        if self.find_op(key).is_some() {
            return None;
        }
        let ghost m = self@;
        let ghost pred = holds_a_preview(m);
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
                found(m, key) is None,
                forall|q: PanelId| #[trigger]
                    m.info.contains_key(q) ==> m.info[q].facts.context != key,
                pred == holds_a_preview(m),
                first_such(mru@, pred) == first_such(mru@.skip(k as int), pred),
            decreases mru@.len() - k,
        {
            let g = get(&mru, k);
            if matches!(self.region(g), Region::Centre) {
                let hit = self.preview_tab(g);
                if hit.is_some() {
                    return hit;
                }
            }
            proof {
                lemma_first_such_step(mru@, pred, k as int);
            }
            k += 1;
        }
        None
    }

    /// Goes to the context of `facts` (LT-35, D205): makes it in the place
    /// [`Self::jump_place_op`] names, as a preview open from the panel whose
    /// preview stood there and then a focus on its group, and with no such
    /// place brings it back as [`Self::summon_op`] does.
    pub(crate) fn jump_op(&mut self, facts: PanelFacts, next_panel: u64) -> (r: Result<
        OpenOut,
        EditError,
    >)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
            facts.role !is Start,
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(out) => {
                    let plan = jump_plan(old(self)@, facts);
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& jump_post(old(self)@, final(self)@, facts, out.panel, next_panel as nat)
                    &&& out.created == creates(plan)
                    &&& out.entry == open_closes(old(self)@, plan)
                    &&& (out.created ==> next_panel < u64::MAX)
                    &&& final(self)@.panels_below(
                        next_panel as nat + if out.created {
                            1nat
                        } else {
                            0nat
                        },
                    )
                },
                Err(e) => e is Exhausted && next_panel == u64::MAX && found(
                    old(self)@,
                    facts.context,
                ) is None,
            },
    {
        let ghost m = self@;
        let Some((u, opener)) = self.jump_place_op(facts.context) else {
            return self.summon_op(facts, None, next_panel);
        };
        if next_panel == u64::MAX {
            return Err(EditError::Exhausted);
        }
        proof {
            assert(m.mark_ok(u)) by {
                reveal(LayoutModel::marks_wf);
            }
            lemma_lt20_next_preview_replaces_preview(m, opener, facts, u);
        }
        match self.open_create(opener, facts, OpenKind::Preview, OpenPlan::Replace(u), next_panel) {
            Ok((p, entry)) => {
                let ghost m1 = self@;
                let g = self.panel_group(p);
                self.focus_set(g);
                proof {
                    lemma_lt35_a_jump_is_a_preview_open_and_a_focus(
                        m,
                        m1,
                        facts,
                        u,
                        opener,
                        p,
                        next_panel as nat,
                    );
                }
                Ok(OpenOut { panel: p, created: true, entry })
            },
            Err(e) => Err(e),
        }
    }

    /// `open`: applies the rules of "Where an open lands" and returns the
    /// panel that was focused, revealed or made (LT-16, LT-19, LT-20, LT-29,
    /// LT-30).
    pub(crate) fn open_op(
        &mut self,
        from: PanelId,
        facts: PanelFacts,
        kind: OpenKind,
        next_panel: u64,
    ) -> (r: Result<OpenOut, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(out) => {
                    let plan = open_plan(old(self)@, from, facts, kind);
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& old(self)@.info.contains_key(from)
                    &&& open_post(
                        old(self)@,
                        final(self)@,
                        from,
                        facts,
                        kind,
                        out.panel,
                        next_panel as nat,
                    )
                    &&& out.created == creates(plan)
                    &&& out.entry == open_closes(old(self)@, plan)
                    &&& (out.created ==> next_panel < u64::MAX)
                    &&& final(self)@.panels_below(
                        next_panel as nat + if out.created {
                            1nat
                        } else {
                            0nat
                        },
                    )
                },
                Err(e) => open_err(old(self)@, from, facts, kind, next_panel as nat, e) && (
                e is TooSmall || e is DepthLimit || e is Full ==> match open_plan(
                    old(self)@,
                    from,
                    facts,
                    kind,
                ) {
                    OpenPlan::Beside(g, _, _) => old(self)@.is_group(g),
                    _ => false,
                }),
            },
    {
        let ghost m = self@;
        if !self.has_panel(from) {
            return Err(EditError::Stale);
        }
        if is_start(facts.role) {
            return Err(EditError::StartPanel);
        }
        let role = self.panel_facts(from).role;
        let unfit = match kind {
            OpenKind::Preview => !matches!(role, PanelRole::Navigation),
            OpenKind::Thread => !matches!(role, PanelRole::Timeline),
            _ => false,
        };
        if unfit {
            return Err(EditError::NotNavigation);
        }
        if let Some(q) = self.find_op(facts.context) {
            self.open_existing(q, matches!(kind, OpenKind::Preview));
            Ok(OpenOut { panel: q, created: false, entry: None })
        } else {
            if next_panel == u64::MAX {
                return Err(EditError::Exhausted);
            }
            let plan = self.create_plan_op(from, kind);
            match self.open_create(from, facts, kind, plan, next_panel) {
                Ok((p, entry)) => {
                    proof {
                        let m2 = self@;
                        let h = m2.info[p].group;
                        assert(allowed_region(m, from, m2.nodes[h].region)) by {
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

    /// `open_thread_tab`: opens a thread as a tab of its timeline's own
    /// group, where with `replaces` it takes the place of the timeline's
    /// earlier thread tab (LT-43, D60).
    pub(crate) fn thread_tab_op(
        &mut self,
        from: PanelId,
        facts: PanelFacts,
        replaces: bool,
        next_panel: u64,
    ) -> (r: Result<OpenOut, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(out) => {
                    let m = old(self)@;
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& m.info.contains_key(from)
                    &&& thread_tab_post(
                        m,
                        final(self)@,
                        from,
                        facts,
                        replaces,
                        out.panel,
                        next_panel as nat,
                    )
                    &&& out.created == (found(m, facts.context) is None)
                    &&& out.entry == thread_tab_closes(m, from, facts, replaces)
                    &&& (out.created ==> next_panel < u64::MAX)
                    &&& final(self)@.panels_below(
                        next_panel as nat + if out.created {
                            1nat
                        } else {
                            0nat
                        },
                    )
                },
                Err(e) => thread_tab_err(old(self)@, from, facts, next_panel as nat, e) && !(
                e is TooSmall) && !(e is DepthLimit) && !(e is Full),
            },
    {
        let ghost m = self@;
        if !self.has_panel(from) {
            return Err(EditError::Stale);
        }
        if is_start(facts.role) {
            return Err(EditError::StartPanel);
        }
        let role = self.panel_facts(from).role;
        if !matches!(role, PanelRole::Timeline) {
            return Err(EditError::NotNavigation);
        }
        if let Some(q) = self.find_op(facts.context) {
            self.open_existing(q, false);
            Ok(OpenOut { panel: q, created: false, entry: None })
        } else {
            if next_panel == u64::MAX {
                return Err(EditError::Exhausted);
            }
            let g = self.panel_group(from);
            proof {
                m.lemma_panel(from);
            }
            let plan = if matches!(self.region(g), Region::Centre) {
                self.own_tab_op(from, replaces)
            } else {
                // A timeline in a dock opens its threads as LT-30 says, so
                // nothing lands in a dock without a link (LT-16).
                self.create_plan_op(from, OpenKind::Thread)
            };
            proof {
                assert(plan == thread_tab_plan(m, from, replaces));
                if m.nodes[g].region is Centre {
                    lemma_thread_tab_plan_lands(m, from, replaces);
                } else {
                    lemma_docked_thread_joins(m, from);
                }
            }
            match self.open_create(from, facts, OpenKind::Thread, plan, next_panel) {
                Ok((p, entry)) => {
                    proof {
                        let m2 = self@;
                        let h = m2.info[p].group;
                        assert(allowed_region(m, from, m2.nodes[h].region)) by {
                            if let OpenPlan::Replace(u) = plan {
                                m.lemma_panel(u);
                            }
                        }
                        lemma_thread_tab_lands(
                            m,
                            m2,
                            from,
                            facts,
                            replaces,
                            plan,
                            p,
                            next_panel as nat,
                        );
                    }
                    Ok(OpenOut { panel: p, created: true, entry })
                },
                Err(e) => Err(e),
            }
        }
    }
}

/// After `open` focused the panel `q` that shows a context, `q` is the
/// focused panel (LT-19).
pub(crate) proof fn lemma_focused_is(m: LayoutModel, m2: LayoutModel, q: PanelId)
    requires
        m.core(),
        m.info.contains_key(q),
        open_focus_post(m, m2, q),
    ensures
        m2.focused_panel() == q,
        m2.info.contains_key(q),
        m2.info[q].facts == m.info[q].facts,
        m2.info.dom() == m.info.dom(),
{
    let g = m.info[q].group;
    m.lemma_panel(q);
    let tabs = m.tabs(g);
    let x = choose|x: int| 0 <= x < tabs.len() && tabs[x] == q;
    assert(tabs.index_of(q) == x);
    assert(m2.info.dom() =~= m.info.dom());
}

/// After a jump focused the panel `q` that shows a context, `q` is the
/// focused panel (LT-35).
pub(crate) proof fn lemma_jumped_to_is(m: LayoutModel, m2: LayoutModel, q: PanelId)
    requires
        m.core(),
        m.info.contains_key(q),
        jump_focus_post(m, m2, q),
    ensures
        m2.focused_panel() == q,
        m2.info == m.info,
{
    let g = m.info[q].group;
    m.lemma_panel(q);
    let tabs = m.tabs(g);
    let x = choose|x: int| 0 <= x < tabs.len() && tabs[x] == q;
    assert(tabs.index_of(q) == x);
}

/// LT-43: from a timeline in the centre, the plan of a thread tab lands
/// where LT-16 allows and can be carried out. The timeline's group is a
/// live centre group that holds the timeline, so it does not hold the start
/// panel alone, and a marked thread panel in that group is a live panel
/// other than the timeline.
proof fn lemma_thread_tab_plan_lands(m: LayoutModel, from: PanelId, replaces: bool)
    requires
        m.wf(),
        m.info.contains_key(from),
        m.info[from].facts.role is Timeline,
        m.nodes[m.info[from].group].region is Centre,
    ensures
        plan_lands(m, from, thread_tab_plan(m, from, replaces)),
        !(thread_tab_plan(m, from, replaces) is Beside),
{
    let g = m.info[from].group;
    m.lemma_panel(from);
    let earlier = marked_by(m, from, OpenedAs::Thread);
    if earlier is Some {
        let u = choose|u: PanelId| is_marked(m, u, from, OpenedAs::Thread);
        assert(is_marked(m, u, from, OpenedAs::Thread));
        m.lemma_panel(u);
    }
    let tabs = m.tabs(g);
    let x = choose|x: int| 0 <= x < tabs.len() && tabs[x] == from;
    m.lemma_tab(g, 0);
    if replaces_start(m, g) {
        // A group that holds the start panel holds nothing else (WF-10),
        // and the timeline is in it.
        assert(tabs.len() == 1);
        assert(tabs[0] == from);
        assert(false);
    }
}

/// LT-43: a thread from a timeline in a dock never asks for a new group:
/// with no thread place it lands in the default target, which is a group of
/// the centre, since the timeline's own group is not in the centre.
pub(crate) proof fn lemma_docked_thread_joins(m: LayoutModel, from: PanelId)
    requires
        m.wf(),
        m.info.contains_key(from),
        m.info[from].facts.role is Timeline,
        m.nodes[m.info[from].group].region !is Centre,
    ensures
        !(create_plan(m, from, OpenKind::Thread) is Beside),
{
    m.lemma_roots();
    lemma_edge_leaf_is_a_group(m, m.roots[Region::Centre], false);
}

/// The ancestor one level above `x`'s ancestor `c` is `c`'s parent.
proof fn lemma_one_level_up(m: LayoutModel, x: NodeId, c: NodeId)
    requires
        m.core(),
        m.nodes.contains_key(x),
        m.nodes.contains_key(c),
        m.nodes[c].parent is Some,
        under(m, c, x),
    ensures
        under(m, m.nodes[c].parent.unwrap(), x),
    decreases m.nodes[x].depth,
{
    let n = m.nodes[c].parent.unwrap();
    m.lemma_node(x);
    m.lemma_node(c);
    m.lemma_node(n);
    if x == c {
        assert(anc_at(m, n, m.nodes[n].depth) == n);
    } else {
        assert(m.nodes[x].depth > m.nodes[c].depth);
        let s = m.nodes[x].parent.unwrap();
        m.lemma_node(s);
        lemma_one_level_up(m, s, c);
    }
}

/// The tab group at an edge of `n`'s subtree is under `n`.
proof fn lemma_edge_leaf_is_under(m: LayoutModel, n: NodeId, last: bool)
    requires
        m.core(),
        m.nodes.contains_key(n),
    ensures
        under(m, n, edge_leaf(m.nodes, n, last)),
    decreases MAX_DEPTH - m.nodes[n].depth,
{
    m.lemma_node(n);
    if m.is_split(n) {
        let ch = m.children(n);
        let i = if last {
            ch.len() - 1
        } else {
            0
        };
        m.lemma_child(n, i);
        lemma_edge_leaf_is_under(m, ch[i], last);
        lemma_edge_leaf_is_a_group(m, ch[i], last);
        lemma_one_level_up(m, edge_leaf(m.nodes, ch[i], last), ch[i]);
    }
}

/// A subtree whose first and last tab groups are one is that group.
proof fn lemma_one_edge_is_the_group(m: LayoutModel, n: NodeId)
    requires
        m.core(),
        m.nodes.contains_key(n),
        edge_leaf(m.nodes, n, false) == edge_leaf(m.nodes, n, true),
    ensures
        edge_leaf(m.nodes, n, false) == n,
        m.is_group(n),
{
    m.lemma_node(n);
    if m.is_split(n) {
        let ch = m.children(n);
        m.lemma_child(n, 0);
        m.lemma_child(n, ch.len() - 1);
        lemma_edge_leaf_is_under(m, ch[0], false);
        lemma_edge_leaf_is_under(m, ch[ch.len() - 1], true);
        assert(ch[0] != ch[ch.len() - 1]);
    }
}

/// Every node under a region's root that is a tab group is that root.
proof fn lemma_root_group_is_alone(m: LayoutModel, g: NodeId, x: NodeId)
    requires
        m.core(),
        m.is_group(g),
        m.nodes[g].parent is None,
        m.nodes.contains_key(x),
        m.nodes[x].region == m.nodes[g].region,
    ensures
        x == g,
    decreases m.nodes[x].depth,
{
    m.lemma_node(g);
    m.lemma_node(x);
    if let Some(s) = m.nodes[x].parent {
        lemma_root_group_is_alone(m, g, s);
    }
}

/// D17's default target of a timeline of the centre is a new group exactly
/// when the timeline's own is the centre's only one, and that group is the
/// root of the centre. Otherwise it is another group of the centre.
pub(crate) proof fn lemma_default_target_of_a_timeline(m: LayoutModel, from: PanelId)
    requires
        m.wf(),
        m.info.contains_key(from),
        m.info[from].facts.role is Timeline,
        m.panel_region(from) is Centre,
    ensures
        ({
            let own = m.info[from].group;
            match default_target(m, from) {
                OpenTarget::RightOf(g) => g == own && m.nodes[own].parent is None
                    && alone_in_region(m, own),
                OpenTarget::Group(g) => m.is_group(g) && g != own && m.nodes[g].region is Centre
                    && !alone_in_region(m, own),
            }
        }),
{
    let own = m.info[from].group;
    let root = m.roots[Region::Centre];
    let pred = pick_pred(m.nodes, Some(Region::Centre), Some(own), false);
    m.lemma_panel(from);
    m.lemma_node(own);
    m.lemma_roots();
    lemma_edge_leaf_is_a_group(m, root, false);
    lemma_edge_leaf_is_a_group(m, root, true);
    if let Some(g) = first_such(m.mru, pred) {
        lemma_first_such(m.mru, pred);
        assert(pred(g));
        assert(m.is_group(g));
    } else if edge_leaf(m.nodes, root, false) == own && edge_leaf(m.nodes, root, true) == own {
        lemma_one_edge_is_the_group(m, root);
        assert forall|x: NodeId| #[trigger]
            m.is_group(x) && m.nodes[x].region == m.nodes[own].region implies x == own by {
            lemma_root_group_is_alone(m, own, x);
        }
    }
}

/// LT-30: the first thread of a timeline of the centre asks for a new group
/// only beside the centre's only one, where the split always fits. Else it
/// lands in another group of the centre that is there, as a tab or in place
/// of the start panel.
pub(crate) proof fn lemma_first_thread_lands(m: LayoutModel, from: PanelId)
    requires
        m.wf(),
        m.info.contains_key(from),
        m.info[from].facts.role is Timeline,
        m.panel_region(from) is Centre,
    ensures
        ({
            let own = m.info[from].group;
            match first_thread_plan(m, from) {
                OpenPlan::Beside(g, axis, side) => g == own && axis is Horizontal && side is After
                    && alone_in_region(m, own) && split_fits(m, own, Axis::Horizontal),
                OpenPlan::Tab(g) => m.is_group(g) && g != own && m.nodes[g].region is Centre
                    && !alone_in_region(m, own),
                OpenPlan::Replace(u) => m.info.contains_key(u) && m.info[u].facts.role is Start
                    && m.info[u].group != own && m.panel_region(u) is Centre && !alone_in_region(
                    m,
                    own,
                ),
                _ => false,
            }
        }),
{
    let own = m.info[from].group;
    let pred = holds_thread(m, own);
    m.lemma_panel(from);
    m.lemma_node(own);
    lemma_default_target_of_a_timeline(m, from);
    let target = match first_such(m.mru, pred) {
        Some(g) => {
            lemma_first_such(m.mru, pred);
            Some(g)
        },
        None => match default_target(m, from) {
            OpenTarget::Group(g) => Some(g),
            OpenTarget::RightOf(_) => None,
        },
    };
    if let Some(g) = target {
        assert(m.is_group(g));
        m.lemma_node(g);
        m.lemma_tab(g, 0);
        m.lemma_panel(m.tabs(g)[0]);
    }
}

/// LT-43: a thread tab from a timeline in the centre lands in the
/// timeline's own group; wherever it lands it carries the timeline's
/// thread mark, and the open makes no link.
proof fn lemma_thread_tab_lands(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    replaces: bool,
    plan: OpenPlan,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        m.info.contains_key(from),
        m.info[from].facts.role is Timeline,
        plan == thread_tab_plan(m, from, replaces),
        open_create_post(m, m2, from, facts, OpenKind::Thread, plan, p, next),
    ensures
        m.nodes[m.info[from].group].region is Centre ==> m2.info[p].group == m.info[from].group,
        m2.info[p].opened_by == Some((from, OpenedAs::Thread)),
        forall|l: Link| #[trigger] m2.links.contains(l) ==> m.links.contains(l),
{
    if m.nodes[m.info[from].group].region !is Centre {
        lemma_docked_thread_joins(m, from);
    }
    assert forall|l: Link| #[trigger] m2.links.contains(l) implies m.links.contains(l) by {
        let l0 = choose|l0: Link|
            m.links.contains(l0) && #[trigger] repaired_link(m2, l0, None, None, false) == Some(l);
        assert(l0 == l);
    }
}

/// A plan that makes a panel names live nodes.
pub open spec fn plan_fits(m: LayoutModel, plan: OpenPlan) -> bool {
    match plan {
        OpenPlan::Replace(u) => m.info.contains_key(u),
        OpenPlan::Tab(g) => m.is_group(g) && !replaces_start(m, g),
        OpenPlan::TabAt(g, idx) => m.is_group(g) && !replaces_start(m, g) && idx <= m.tabs(g).len(),
        OpenPlan::Beside(g, _, _) => m.is_group(g),
        _ => false,
    }
}

/// What the tree edit of an open does: the new panel `p` is the active tab
/// of group `h`, where the plan put it, with `facts` and no mark; every
/// other panel record is as it was; every tab group is still one, in its
/// region; and nothing outside `h`'s region, nor focus, zoom, the focus
/// history, the docks or the links, has changed.
pub open spec fn placed_tree(
    m: LayoutModel,
    m1: LayoutModel,
    plan: OpenPlan,
    p: PanelId,
    facts: PanelFacts,
    h: NodeId,
) -> bool {
    &&& m1.info.contains_key(p)
    &&& m1.info[p] == (PanelInfoModel { facts, opened_by: None, group: h })
    &&& m1.is_group(h)
    &&& m1.tabs(h)[m1.nodes[h].kind->active as int] == p
    &&& placed(m, m1, plan, p)
    &&& (plan matches OpenPlan::Beside(g, axis, side) ==> placed_beside(m1, g, h, axis, side))
    &&& forall|q: PanelId| #[trigger]
        m1.info.contains_key(q) && q != p ==> m.info.contains_key(q) && m1.info[q] == m.info[q]
    &&& forall|x: NodeId| #[trigger]
        m.is_group(x) ==> m1.is_group(x) && m1.nodes[x].region == m.nodes[x].region
    &&& same_outside(m, m1, m1.nodes[h].region)
    &&& same_rest(m, m1)
}

/// The mark an open sets is free, and nothing else has changed: a panel
/// that carried `mark` has none, and every other panel's record is as it
/// was. With no mark to set, nothing has changed.
pub open spec fn marks_cleared(
    m: LayoutModel,
    m0: LayoutModel,
    mark: Option<(PanelId, OpenedAs)>,
) -> bool {
    &&& m0 == (LayoutModel { info: m0.info, ..m })
    &&& m0.info.dom() == m.info.dom()
    &&& forall|x: PanelId| #[trigger]
        m0.info.contains_key(x) ==> m0.info[x] == (if mark is Some && m.info[x].opened_by == mark {
            PanelInfoModel { opened_by: None, ..m.info[x] }
        } else {
            m.info[x]
        })
}

/// What `Arena::finish` with no group removed does: the trees, the roots
/// and the dock sizes stay, marks that name no live panel are cleared, the
/// links are repaired, and focus moves to `q`.
pub open spec fn finished(m1: LayoutModel, m2: LayoutModel, q: NodeId) -> bool {
    &&& m2.nodes == m1.nodes
    &&& m2.roots == m1.roots
    &&& m2.dock_size == m1.dock_size
    &&& info_kept(m1, m2)
    &&& marks_finished(m1, m2)
    &&& m2.links == repaired_links(m2, m1.links, None, None, false)
    &&& m2.focus == q
    &&& m2.zoomed == zoom_after(m1, q)
    &&& m2.mru == mru_after(m1, q)
    &&& m2.dock_visibility == shown_for(m1, q)
}

/// The arrangement after the last step of an open that made panel `p` in
/// group `h` (LT-20, LT-30): a preview or a thread is marked, and with
/// `place` the thread's group becomes the opener's thread place.
pub open spec fn settled(
    m: LayoutModel,
    from: PanelId,
    kind: OpenKind,
    place: bool,
    p: PanelId,
    h: NodeId,
) -> LayoutModel {
    match kind {
        OpenKind::Preview => LayoutModel {
            info: m.info.insert(
                p,
                PanelInfoModel { opened_by: Some((from, OpenedAs::Preview)), ..m.info[p] },
            ),
            zoomed: if m.zoomed == Some(h) {
                m.zoomed
            } else {
                None
            },
            dock_visibility: show_dock(m.dock_visibility, m.nodes[h].region),
            ..m
        },
        OpenKind::Thread => LayoutModel {
            info: m.info.insert(
                p,
                PanelInfoModel { opened_by: Some((from, OpenedAs::Thread)), ..m.info[p] },
            ),
            links: if place {
                retargeted(m.links, from, h)
            } else {
                m.links
            },
            ..m
        },
        _ => m,
    }
}

/// What a thread place must meet to be made (WF-11, WF-16): its timeline is
/// live and in another group than `h`.
pub open spec fn place_fits(m: LayoutModel, from: PanelId, place: bool, h: NodeId) -> bool {
    place ==> m.info.contains_key(from) && m.info[from].facts.role is Timeline && m.is_group(h)
        && m.info[from].group != h
}

/// Clearing the one mark an open of `kind` sets, if a panel carries it,
/// leaves no panel with that mark; an open that sets none clears nothing.
proof fn lemma_marks_cleared(
    m: LayoutModel,
    m0: LayoutModel,
    from: PanelId,
    kind: OpenKind,
    earlier: Option<PanelId>,
)
    requires
        match open_mark(from, kind) {
            Some((by, k)) => {
                &&& earlier matches Some(u) ==> is_marked(m, u, by, k) && (forall|x: PanelId|
                    is_marked(m, x, by, k) ==> x == u) && m0 == (LayoutModel {
                    info: m.info.insert(u, PanelInfoModel { opened_by: None, ..m.info[u] }),
                    ..m
                })
                &&& earlier is None ==> (forall|x: PanelId| !is_marked(m, x, by, k)) && m0 == m
            },
            None => m0 == m,
        },
    ensures
        marks_cleared(m, m0, open_mark(from, kind)),
{
    let mark = open_mark(from, kind);
    assert(m0.info.dom() =~= m.info.dom());
    assert forall|x: PanelId| #[trigger] m0.info.contains_key(x) implies m0.info[x] == (
    if mark is Some && m.info[x].opened_by == mark {
        PanelInfoModel { opened_by: None, ..m.info[x] }
    } else {
        m.info[x]
    }) by {
        assert(m.info.dom().contains(x));
        if let Some((by, k)) = mark {
            assert(is_marked(m, x, by, k) <==> m.info[x].opened_by == mark);
        }
    }
}

/// A timeline has no preview (WF-12), so ending it changes no record: a
/// thread place made by `link_op` adds the link and nothing else.
proof fn lemma_no_preview_of_a_timeline(m: LayoutModel, from: PanelId)
    requires
        m.wf(),
        m.info.contains_key(from),
        m.info[from].facts.role is Timeline,
    ensures
        preview_ended(m, from) == m.info,
{
    reveal(LayoutModel::marks_wf);
    assert forall|u: PanelId| !is_marked(m, u, from, OpenedAs::Preview) by {
        assert(m.info.contains_key(u) ==> m.mark_ok(u));
    }
}

/// After the tree edit and the repair, the new panel can take the opener's
/// mark: the opener is still there, and no other panel carries the mark.
proof fn lemma_settle_ready(
    m: LayoutModel,
    m0: LayoutModel,
    m1: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    kind: OpenKind,
    plan: OpenPlan,
    p: PanelId,
    h: NodeId,
    q: NodeId,
)
    requires
        m.wf(),
        m.info.contains_key(from),
        !m.info.contains_key(p),
        kind is Preview ==> m.info[from].facts.role is Navigation,
        kind is Thread ==> m.info[from].facts.role is Timeline,
        kind is Preview || kind is Thread ==> plan != OpenPlan::Replace(from),
        marks_cleared(m, m0, open_mark(from, kind)),
        plan_fits(m0, plan),
        placed_tree(m0, m1, plan, p, facts, h),
        finished(m1, m2, q),
    ensures
        m2.info.contains_key(p),
        m2.is_group(h),
        mark_fits(m2, p, open_mark(from, kind)),
        place_fits(m2, from, makes_thread_place(m, from, kind, plan), h),
{
    assert(m2.info.dom().contains(p));
    if let Some((_, k)) = open_mark(from, kind) {
        assert(m0.info.dom().contains(from));
        assert(m1.info.dom().contains(from));
        assert(m1.info.contains_key(from));
        assert(m1.info[from] == m0.info[from]);
        assert(m2.info.dom().contains(from));
        assert forall|x: PanelId| #[trigger]
            m2.info.contains_key(x) && x != p implies m2.info[x].opened_by != Some((from, k)) by {
            assert(m1.info.dom().contains(x));
            assert(m1.info.contains_key(x));
            assert(m0.info.contains_key(x));
        }
        lemma_mark_fits(m2, p, from, k);
    }
    if makes_thread_place(m, from, kind, plan) {
        // The thread is in another group than the timeline: a new one, or the
        // one the plan names.
        m.lemma_panel(from);
        assert(m0.info.contains_key(from));
        assert(m1.info[from] == m0.info[from]);
        assert(m0.nodes.contains_key(m.info[from].group));
        match plan {
            OpenPlan::Replace(u) => {
                assert(m0.info.contains_key(u));
                assert(h == m.info[u].group);
            },
            OpenPlan::Tab(g) => {
                assert(h == g);
            },
            _ => {},
        }
        assert(m2.info[from].group == m.info[from].group);
        assert(m2.info[from].facts == m.info[from].facts);
    }
}

/// Every panel after an open that made `p` is `p` or was there before, so
/// the panel counter moves by one (WF-9).
proof fn lemma_open_below(m: LayoutModel, m3: LayoutModel, plan: OpenPlan, p: PanelId, next: nat)
    requires
        m.panels_below(next),
        p.spec_raw() == next,
        placed(m, m3, plan, p),
    ensures
        m3.panels_below(next + 1),
{
    assert forall|x: PanelId| #[trigger] m3.info.contains_key(x) implies (x.spec_raw() as nat)
        < next + 1 by {
        assert(m3.info.dom().contains(x));
        if x != p {
            assert(m.info.dom().contains(x));
        }
    }
}

/// The account of an open that makes a panel, from its steps: `m0` after
/// the opener's earlier mark is cleared, `m1` after the tree edit, `m2`
/// after the repair, `m3` after the last step.
proof fn lemma_open_create(
    m: LayoutModel,
    m0: LayoutModel,
    m1: LayoutModel,
    m2: LayoutModel,
    m3: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    kind: OpenKind,
    plan: OpenPlan,
    p: PanelId,
    h: NodeId,
)
    requires
        m.wf(),
        !m.info.contains_key(p),
        marks_cleared(m, m0, open_mark(from, kind)),
        plan_fits(m0, plan),
        placed_tree(m0, m1, plan, p, facts, h),
        finished(
            m1,
            m2,
            if kind is Preview {
                m.focus
            } else {
                h
            },
        ),
        m3 == settled(m2, from, kind, makes_thread_place(m, from, kind, plan), p, h),
    ensures
        open_made_post(m, m3, from, facts, kind, plan, None, p, p.spec_raw() as nat),
{
    let mark = open_mark(from, kind);
    let q = if kind is Preview {
        m.focus
    } else {
        h
    };
    assert(m0.nodes == m.nodes);
    assert(m3.nodes == m1.nodes);
    assert(m3.info.dom() =~= m1.info.dom());
    assert(m2.info.dom().contains(p));
    assert(m3.info.contains_key(p));
    assert(m3.info[p].group == h);
    assert(m3.info[p].facts == facts);
    assert(m2.info[p].opened_by is None);
    assert forall|x: NodeId| #[trigger] m.is_group(x) implies m1.is_group(x) && m1.nodes[x].region
        == m.nodes[x].region by {
        assert(m0.is_group(x));
    }
    if kind is Preview {
        lemma_refocus_identity(m, m1);
    }
    // Every other panel record, step by step.

    lemma_marks_left(m, m1, m2);
    assert forall|x: PanelId| #[trigger]
        m3.info.contains_key(x) && x != p implies m.info.contains_key(x) && m3.info[x].facts
        == m.info[x].facts && m3.info[x].group == m.info[x].group && m3.info[x].opened_by == (
    if mark is Some && m.info[x].opened_by == mark {
        None
    } else {
        mark_left(m.info[x].opened_by, m3)
    }) by {
        assert(m1.info.dom().contains(x));
        assert(m1.info.contains_key(x));
        assert(m0.info.contains_key(x));
        assert(m2.info.dom().contains(x));
        assert(m3.info[x] == m2.info[x]);
    }
    assert(panels_stay(m, m3));
    lemma_open_placed(m, m0, m1, m3, plan, p);
    assert(same_outside(m, m3, m3.nodes[h].region));
    lemma_repair_marks(m2, m3, m.links, None, None, false);
    assert(m3.links == opened_links(m, m3, from, kind, plan, h));
    if !(kind is Preview) {
        assert(m3.mru == mru_after(LayoutModel { nodes: m3.nodes, ..m }, h));
    }
}

/// What a panel must meet to take over a thread place: it is a live timeline
/// that has no thread panel, `thread` is another live panel, and `place` is a
/// tab group other than the panel's own.
pub open spec fn place_free(
    m: LayoutModel,
    p: PanelId,
    thread: Option<PanelId>,
    place: Option<NodeId>,
) -> bool {
    &&& m.info.contains_key(p)
    &&& m.info[p].facts.role is Timeline
    &&& thread matches Some(t) ==> m.info.contains_key(t) && t != p && forall|x: PanelId|
     #[trigger]
        m.info.contains_key(x) ==> m.info[x].opened_by != Some((p, OpenedAs::Thread))
    &&& place matches Some(g) ==> m.is_group(g) && m.info[p].group != g
}

/// The arrangement after panel `p` took over a thread place.
pub open spec fn place_taken(
    m: LayoutModel,
    p: PanelId,
    thread: Option<PanelId>,
    place: Option<NodeId>,
) -> LayoutModel {
    LayoutModel {
        info: match thread {
            Some(t) => m.info.insert(
                t,
                PanelInfoModel { opened_by: Some((p, OpenedAs::Thread)), ..m.info[t] },
            ),
            None => m.info,
        },
        links: match place {
            Some(g) => retargeted(m.links, p, g),
            None => m.links,
        },
        ..m
    }
}

/// What `open_create` read of the timeline `u` before it was replaced: its
/// thread panel, unless that is `u` itself, and its thread place.
spec fn place_read(
    m: LayoutModel,
    u: PanelId,
    thread: Option<PanelId>,
    place: Option<NodeId>,
) -> bool {
    &&& match thread {
        Some(t) => t != u && is_marked(m, t, u, OpenedAs::Thread) && forall|x: PanelId|
            is_marked(m, x, u, OpenedAs::Thread) ==> x == t,
        None => forall|x: PanelId| is_marked(m, x, u, OpenedAs::Thread) ==> x == u,
    }
    &&& place == link_target(m, u)
    &&& place matches Some(g) ==> m.links.contains(Link::Target { from: u, to: g })
}

/// The new panel `p`, which took the place of timeline `u`, can take over
/// `u`'s thread place.
proof fn lemma_place_free(
    m: LayoutModel,
    m3: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    kind: OpenKind,
    plan: OpenPlan,
    u: PanelId,
    p: PanelId,
    thread: Option<PanelId>,
    place: Option<NodeId>,
)
    requires
        m.wf(),
        m.info.contains_key(u),
        m.info.contains_key(from),
        kind is Preview,
        plan == OpenPlan::Replace(u),
        facts.role is Timeline,
        place_read(m, u, thread, place),
        open_made_post(m, m3, from, facts, kind, plan, None, p, p.spec_raw() as nat),
    ensures
        place_free(m3, p, thread, place),
{
    if let Some(t) = thread {
        assert(m3.info.dom().contains(t));
        assert forall|x: PanelId| #[trigger] m3.info.contains_key(x) implies m3.info[x].opened_by
            != Some((p, OpenedAs::Thread)) by {
            if x != p {
                assert(m3.info.dom().contains(x));
                assert(m.info.contains_key(x));
                assert(m.mark_ok(x)) by {
                    reveal(LayoutModel::marks_wf);
                }
            }
        }
    }
    if let Some(g) = place {
        lemma_links_ok(m);
        assert(m.link_ok(Link::Target { from: u, to: g }));
        assert(m.is_group(g));
    }
}

/// The account of a preview open that also takes over a thread place: `m3`
/// before that last step, `m4` after it.
proof fn lemma_open_gives_place(
    m: LayoutModel,
    m3: LayoutModel,
    m4: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    kind: OpenKind,
    plan: OpenPlan,
    u: PanelId,
    p: PanelId,
    thread: Option<PanelId>,
    place: Option<NodeId>,
)
    requires
        m.wf(),
        m.info.contains_key(u),
        kind is Preview,
        plan == OpenPlan::Replace(u),
        place_read(m, u, thread, place),
        place_free(m3, p, thread, place),
        m4 == place_taken(m3, p, thread, place),
        open_made_post(m, m3, from, facts, kind, plan, None, p, p.spec_raw() as nat),
    ensures
        open_made_post(m, m4, from, facts, kind, plan, Some(u), p, p.spec_raw() as nat),
{
    assert(m4.info.dom() =~= m3.info.dom());
    assert(m4.nodes == m3.nodes);
    lemma_repair_marks(m3, m4, m.links, None, None, false);
    lemma_open_placed(m, m, m3, m4, plan, p);
    assert forall|q: PanelId| #[trigger]
        m4.info.contains_key(q) && q != p implies m4.info[q].opened_by == (if open_mark(
        from,
        kind,
    ) is Some && m.info[q].opened_by == open_mark(from, kind) {
        None
    } else {
        mark_given(m.info[q].opened_by, Some(u), p, m4)
    }) by {
        assert(m3.info.dom().contains(q));
        assert(m3.info.contains_key(q));
        assert(m.info.contains_key(q));
        assert(q != u);
        assert(is_marked(m, q, u, OpenedAs::Thread) <==> m.info[q].opened_by == Some(
            (u, OpenedAs::Thread),
        ));
    }
    assert(panels_stay(m, m4));
}

/// The new panel is where the plan put it, read against the arrangement
/// before the open and the one after it.
proof fn lemma_open_placed(
    m: LayoutModel,
    m0: LayoutModel,
    m1: LayoutModel,
    m3: LayoutModel,
    plan: OpenPlan,
    p: PanelId,
)
    requires
        m0.nodes == m.nodes,
        m0.info.dom() == m.info.dom(),
        forall|x: PanelId| #[trigger]
            m0.info.contains_key(x) ==> m0.info[x].group == m.info[x].group,
        placed(m0, m1, plan, p),
        m3.nodes == m1.nodes,
        m3.info.dom() == m1.info.dom(),
        m3.info[p].group == m1.info[p].group,
        m0.info.contains_key(p) == m.info.contains_key(p),
        plan matches OpenPlan::Replace(u) ==> m0.info.contains_key(u),
    ensures
        placed(m, m3, plan, p),
{
    match plan {
        OpenPlan::Replace(u) => {
            let g = m.info[u].group;
            assert(m0.info[u].group == g);
            assert(m3.info.dom() =~= m.info.dom().remove(u).insert(p));
            assert forall|x: NodeId| #[trigger]
                m.is_group(x) && Some(x) != Some(g) implies m3.is_group(x) && m3.tabs(x) == m.tabs(
                x,
            ) && m3.nodes[x].kind->active == m.nodes[x].kind->active && m3.nodes[x].region
                == m.nodes[x].region by {
                assert(m0.is_group(x));
            }
        },
        OpenPlan::Tab(g) => {
            assert(m3.info.dom() =~= m.info.dom().insert(p));
            assert forall|x: NodeId| #[trigger]
                m.is_group(x) && Some(x) != Some(g) implies m3.is_group(x) && m3.tabs(x) == m.tabs(
                x,
            ) && m3.nodes[x].kind->active == m.nodes[x].kind->active && m3.nodes[x].region
                == m.nodes[x].region by {
                assert(m0.is_group(x));
            }
        },
        OpenPlan::TabAt(g, _) => {
            assert(m3.info.dom() =~= m.info.dom().insert(p));
            assert forall|x: NodeId| #[trigger]
                m.is_group(x) && Some(x) != Some(g) implies m3.is_group(x) && m3.tabs(x) == m.tabs(
                x,
            ) && m3.nodes[x].kind->active == m.nodes[x].kind->active && m3.nodes[x].region
                == m.nodes[x].region by {
                assert(m0.is_group(x));
            }
        },
        OpenPlan::Beside(g, _, _) => {
            assert(m3.info.dom() =~= m.info.dom().insert(p));
            assert forall|x: NodeId| #[trigger] m.is_group(x) implies m3.is_group(x) && m3.tabs(x)
                == m.tabs(x) && m3.nodes[x].kind == m.nodes[x].kind && m3.nodes[x].region
                == m.nodes[x].region by {
                assert(m0.is_group(x));
            }
            assert(beside_frame(m, m3, g)) by {
                assert forall|x: NodeId| #[trigger]
                    m.is_split(x) && m.nodes[g].parent != Some(x) implies m3.nodes.contains_key(x)
                    && m3.nodes[x] == m.nodes[x] by {
                    assert(m0.is_split(x));
                }
                assert forall|x: NodeId| #[trigger] m3.is_split(x) implies m.is_split(x)
                    || m3.nodes[g].parent == Some(x) by {
                    assert(m1.is_split(x));
                    assert(m0.is_split(x) == m.is_split(x));
                }
            }
        },
        _ => {},
    }
}

/// What a mark must meet to be set on panel `p` (WF-12): its opener is a
/// live panel of the right role, and no other panel carries the same mark.
pub open spec fn mark_fits(m: LayoutModel, p: PanelId, mark: Option<(PanelId, OpenedAs)>) -> bool {
    match mark {
        None => true,
        Some((q, k)) => {
            &&& m.info.contains_key(q)
            &&& (k is Preview ==> m.info[q].facts.role is Navigation)
            &&& (k is Thread ==> m.info[q].facts.role is Timeline)
            &&& forall|x: PanelId| #[trigger]
                m.info.contains_key(x) && x != p ==> m.info[x].opened_by != mark
        },
    }
}

/// A mark of a live opener of the right role fits a panel when no other
/// panel carries it.
proof fn lemma_mark_fits(m: LayoutModel, p: PanelId, opener: PanelId, k: OpenedAs)
    requires
        m.info.contains_key(opener),
        k is Preview ==> m.info[opener].facts.role is Navigation,
        k is Thread ==> m.info[opener].facts.role is Timeline,
        forall|x: PanelId| #[trigger]
            m.info.contains_key(x) && x != p ==> m.info[x].opened_by != Some((opener, k)),
    ensures
        mark_fits(m, p, Some((opener, k))),
{
}

/// Setting a fitting mark keeps the core of well-formedness.
pub(crate) proof fn lemma_set_mark_core(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    mark: Option<(PanelId, OpenedAs)>,
)
    requires
        m.wf(),
        m.info.contains_key(p),
        mark_fits(m, p, mark),
        m2 == (LayoutModel {
            info: m.info.insert(p, PanelInfoModel { opened_by: mark, ..m.info[p] }),
            ..m
        }),
    ensures
        m2.core(),
{
    m.lemma_roots();
    assert(m2.tree_wf()) by {
        assert forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) implies m2.node_wf(n) by {
            m.lemma_node(n);
            if m.nodes[n].kind is TabGroup {
                assert forall|i: int| 0 <= i < m.tabs(n).len() implies m2.info.contains_key(
                    #[trigger] m.tabs(n)[i],
                ) && m2.info[m.tabs(n)[i]].group == n by {
                    assert(m.info.contains_key(m.tabs(n)[i]));
                }
            }
            lemma_node_kept(m, m2, n);
        }
        reveal(LayoutModel::tree_wf);
    }
    assert(m2.panels_core()) by {
        assert forall|x: PanelId| #[trigger] m2.info.contains_key(x) implies m2.panel_core(x) by {
            m.lemma_panel(x);
        }
        reveal(LayoutModel::panels_core);
    }
    assert(m2.marks_unique()) by {
        reveal(LayoutModel::marks_unique);
        assert forall|p1: PanelId, p2: PanelId|
            #![trigger m2.info[p1], m2.info[p2]]
            m2.info.contains_key(p1) && m2.info.contains_key(p2) && m2.info[p1].opened_by is Some
                && m2.info[p1].opened_by == m2.info[p2].opened_by implies p1 == p2 by {
            if p1 != p && p2 != p {
                assert(m.info[p1].opened_by == m.info[p2].opened_by);
            }
        }
    }
}

/// Setting a fitting mark keeps marks, links and focus sound.
pub(crate) proof fn lemma_set_mark_rest(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    mark: Option<(PanelId, OpenedAs)>,
)
    requires
        m.wf(),
        m.info.contains_key(p),
        mark_fits(m, p, mark),
        m2 == (LayoutModel {
            info: m.info.insert(p, PanelInfoModel { opened_by: mark, ..m.info[p] }),
            ..m
        }),
    ensures
        m2.marks_wf(),
        m2.links_wf(),
        m2.focus_wf(),
{
    reveal(LayoutModel::marks_wf);
    reveal(LayoutModel::links_wf);
    assert forall|x: PanelId| #[trigger] m2.info.contains_key(x) implies m2.mark_ok(x) by {
        assert(m.info.contains_key(x));
        assert(m.mark_ok(x));
    }
    assert forall|l: Link| #[trigger] m2.links.contains(l) implies m2.link_ok(l) by {
        assert(m.link_ok(l));
    }
    assert forall|i: int| 0 <= i < m2.mru.len() implies m2.is_group(#[trigger] m2.mru[i]) by {
        assert(m.is_group(m.mru[i]));
    }
    assert(m.is_group(m.focus));
}

/// Repair judged in an arrangement that differs only in marks gives the
/// same links.
pub(crate) proof fn lemma_repair_marks(
    m: LayoutModel,
    m2: LayoutModel,
    links: ISet<Link>,
    removed: Option<NodeId>,
    replacement: Option<NodeId>,
    drop_thread: bool,
)
    requires
        m2.nodes == m.nodes,
        m2.info.dom() == m.info.dom(),
        forall|p: PanelId| #[trigger]
            m.info.contains_key(p) ==> m2.info[p].facts == m.info[p].facts && m2.info[p].group
                == m.info[p].group,
    ensures
        repaired_links(m2, links, removed, replacement, drop_thread) == repaired_links(
            m,
            links,
            removed,
            replacement,
            drop_thread,
        ),
{
    assert forall|l: Link|
        repaired_link(m2, l, removed, replacement, drop_thread) == repaired_link(
            m,
            l,
            removed,
            replacement,
            drop_thread,
        ) by {
        assert forall|x: Link| m2.link_ok(x) == m.link_ok(x) by {
            match x {
                Link::Target { from, to } => {
                    assert(m2.info.dom().contains(from) == m.info.dom().contains(from));
                },
                Link::Filter { from, to } => {
                    assert(m2.info.dom().contains(from) == m.info.dom().contains(from));
                    assert(m2.info.dom().contains(to) == m.info.dom().contains(to));
                },
            }
        }
        match l {
            Link::Target { from, to } => {
                assert(m2.info.dom().contains(from) == m.info.dom().contains(from));
            },
            Link::Filter { .. } => {},
        }
    }
    assert(repaired_links(m2, links, removed, replacement, drop_thread) =~= repaired_links(
        m,
        links,
        removed,
        replacement,
        drop_thread,
    ));
}

impl Layout {
    /// Opens the context of `facts` from panel `from`, by the rules of
    /// "Where an open lands" (LT-16, LT-19, LT-20, LT-29, LT-30), and
    /// returns the panel that was focused, revealed or made.
    ///
    /// A context that is already open is focused, or for a `Preview` open
    /// revealed, and nothing is made (LT-19, LT-29); that pushes nothing
    /// onto the undo stack. Otherwise one panel is made: a `Preview` in
    /// place of the opener's preview, a `Thread` in place of its thread
    /// panel, and else in the group its target link names, or in the default
    /// target, which is in the centre (LT-16). A `Target` or a `Beside` open
    /// leaves the opener's preview where it is, and a preview (LT-20).
    ///
    /// A `Thread` from a timeline of the centre without a target link lands in
    /// another group of the centre when there is one: the most recent that
    /// holds a thread panel, and else the default target. In a centre that is
    /// not split it gets a new group to the right of the timeline's own. The
    /// same edit links the timeline to the group it landed in, its thread
    /// place (LT-30), so one undo takes both back. No other open makes a
    /// link.
    ///
    /// # Errors
    ///
    /// `Stale` when `from` is not a panel of the workspace (LT-10),
    /// `StartPanel` when `facts` are a start panel's, `NotNavigation` for a
    /// `Preview` open from a panel that is not a navigation panel or a
    /// `Thread` open from one that is not a timeline, `Exhausted` when the
    /// panel counter is spent, and, when the open makes a new group,
    /// `TooSmall` or `DepthLimit` exactly when `split`'s rules refuse it
    /// and `Full` only when they allow it (`beside_err`). A `Thread` open is
    /// refused with neither of the first two: it makes a new group only
    /// beside the centre's only one. Nothing else refuses an open. The workspace is
    /// unchanged (LT-2).
    pub fn open(&mut self, from: PanelId, facts: PanelFacts, kind: OpenKind) -> (r: Result<
        PanelId,
        EditError,
    >)
        ensures
            match r {
                Ok(p) => {
                    let m = old(self)@.now;
                    let plan = open_plan(m, from, facts, kind);
                    &&& m.info.contains_key(from)
                    &&& open_post(m, final(self)@.now, from, facts, kind, p, old(self)@.next_panel)
                    &&& final(self)@ == (if creates(plan) {
                        pushed(old(self)@, final(self)@.now, 1, entry_seq(open_closes(m, plan)))
                    } else {
                        replaced(old(self)@, final(self)@.now)
                    })
                },
                Err(e) => final(self)@ == old(self)@ && open_err(
                    old(self)@.now,
                    from,
                    facts,
                    kind,
                    old(self)@.next_panel,
                    e,
                ),
            },
            // L1-7, in literal terms: an open that makes a new group is
            // judged by `split`'s rules. Beside a region's root group only a
            // full arena refuses it, and beside a group whose parent split
            // lies along the axis with room for a child, a weight below
            // twice the minimum refuses it as too small.
            ({
                let m = old(self)@.now;
                m.info.contains_key(from) && facts.role !is Start && !(kind is Preview
                    && m.info[from].facts.role !is Navigation) && !(kind is Thread
                    && m.info[from].facts.role !is Timeline) && found(m, facts.context) is None
                    && old(self)@.next_panel < u64::MAX ==> (open_plan(
                    m,
                    from,
                    facts,
                    kind,
                ) matches OpenPlan::Beside(g, axis, _) ==> ((m.nodes[g].parent is None ==> (r is Ok
                    || r == Err::<PanelId, EditError>(EditError::Full))) && (
                m.nodes[g].parent matches Some(s) ==> ((m.nodes[s].kind->axis == axis && m.children(
                    s,
                ).len() < MAX_CHILDREN && (m.weights(s)[m.children(s).index_of(g)] as int) < 2 * (
                MIN_WEIGHT as int)) ==> r == Err::<PanelId, EditError>(EditError::TooSmall)))))
            }),
            // LT-30, in literal terms: no split too small and no tree too
            // deep refuses a thread, and a full arena only the first thread
            // of a timeline of the centre, whose target link is not set.
            kind is Thread ==> (r matches Err(e) ==> !(e is TooSmall) && !(e is DepthLimit) && (
            e is Full ==> old(self)@.now.panel_region(from) is Centre && forall|t: NodeId|
                !old(self)@.now.links.contains(Link::Target { from, to: t }))),
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut a = self.arena.dup();
        let np = self.next_panel;
        match a.open_op(from, facts, kind, np) {
            Err(e) => {
                proof {
                    let m = self@.now;
                    if let OpenPlan::Beside(g, _, _) = open_plan(m, from, facts, kind) {
                        if m.is_group(g) {
                            m.lemma_node(g);
                        }
                    }
                    if m.info.contains_key(from) && m.info[from].facts.role is Timeline {
                        if m.nodes[m.info[from].group].region is Centre {
                            lemma_first_thread_lands(m, from);
                        } else {
                            lemma_docked_thread_joins(m, from);
                        }
                    }
                }
                Err(e)
            },
            Ok(out) => {
                let mut closed: Vec<ClosedPanel> = Vec::new();
                if let Some(e) = out.entry {
                    closed.push(e);
                }
                proof {
                    assert(closed@ =~= entry_seq(
                        open_closes(old(self)@.now, open_plan(old(self)@.now, from, facts, kind)),
                    ));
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

    /// Opens the thread with `facts` from timeline `from` as a tab of the
    /// timeline's own group, and returns the panel that was focused or made
    /// (LT-43, D60). The threads module asks it when `messages.threads.open_in` is
    /// `tab`; `replaces` is `messages.threads.tab_replaces`.
    ///
    /// A context that is already open is focused and nothing is made
    /// (LT-19); that pushes nothing onto the undo stack. Otherwise one
    /// panel is made, marked as the timeline's thread panel and focused.
    /// From a timeline in the centre it is in the timeline's own group: with
    /// `replaces`, in place of the timeline's earlier thread tab, at its tab
    /// index, when that tab is still in the group, and else as a new tab
    /// after the active one. Without `replaces` it is always such a new tab,
    /// and no panel leaves. From a timeline in a dock it lands where a
    /// `Thread` open does (LT-30), whatever `replaces` says, so opened
    /// content stays out of docks without a link (LT-16). The replaced panel
    /// is the only panel that leaves, no link is made, and no other panel's
    /// mark changes except that an earlier thread panel that stays loses its
    /// mark (WF-12 allows one).
    ///
    /// # Errors
    ///
    /// `Stale` when `from` is not a panel of the workspace (LT-10),
    /// `StartPanel` when `facts` are a start panel's, `NotNavigation` when
    /// `from` is not a timeline, and `Exhausted` when the panel counter is
    /// spent; `replaces` changes none of them. It is never refused for room:
    /// a thread tab lands in a group that is there, the timeline's own, its
    /// thread place or the default target, which for a docked timeline is a
    /// centre group, so it makes no group. The workspace is unchanged
    /// (LT-2).
    pub fn open_thread_tab(&mut self, from: PanelId, facts: PanelFacts, replaces: bool) -> (r:
        Result<PanelId, EditError>)
        ensures
            match r {
                Ok(p) => {
                    let m = old(self)@.now;
                    &&& m.info.contains_key(from)
                    &&& thread_tab_post(
                        m,
                        final(self)@.now,
                        from,
                        facts,
                        replaces,
                        p,
                        old(self)@.next_panel,
                    )
                    &&& final(self)@ == (if found(m, facts.context) is None {
                        pushed(
                            old(self)@,
                            final(self)@.now,
                            1,
                            entry_seq(thread_tab_closes(m, from, facts, replaces)),
                        )
                    } else {
                        replaced(old(self)@, final(self)@.now)
                    })
                },
                Err(e) => final(self)@ == old(self)@ && thread_tab_err(
                    old(self)@.now,
                    from,
                    facts,
                    old(self)@.next_panel,
                    e,
                ),
            },
            // L1-7, in literal terms: a thread tab makes no group, so no
            // want of room refuses it.
            r matches Err(e) ==> !(e is TooSmall) && !(e is DepthLimit) && !(e is Full),
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut a = self.arena.dup();
        let np = self.next_panel;
        match a.thread_tab_op(from, facts, replaces, np) {
            Err(e) => Err(e),
            Ok(out) => {
                let mut closed: Vec<ClosedPanel> = Vec::new();
                if let Some(e) = out.entry {
                    closed.push(e);
                }
                proof {
                    assert(closed@ =~= entry_seq(
                        thread_tab_closes(old(self)@.now, from, facts, replaces),
                    ));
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

    /// The open panel that shows `key`, if any: the one `open` would focus
    /// (LT-19). Another window's switcher uses it to mark a room as open
    /// here.
    pub fn find(&self, key: ContextKey) -> (r: Option<PanelId>)
        ensures
            r == found(self@.now, key),
            r matches Some(q) ==> self@.now.info.contains_key(q) && self@.now.info[q].facts.context
                == key,
            r is None ==> forall|q: PanelId| #[trigger]
                self@.now.info.contains_key(q) ==> self@.now.info[q].facts.context != key,
    {
        proof {
            use_type_invariant(self);
        }
        self.arena.find_op(key)
    }

    /// Where panel `from`'s opens land when it has no target link (D17):
    /// always in the centre. None when `from` is not a panel of the
    /// workspace (LT-10).
    pub fn default_target(&self, from: PanelId) -> (r: Option<OpenTarget>)
        ensures
            r is Some <==> self@.now.info.contains_key(from),
            r matches Some(t) ==> t == default_target(self@.now, from) && (match t {
                OpenTarget::Group(g) => self@.now.is_group(g)
                    && self@.now.nodes[g].region is Centre,
                OpenTarget::RightOf(g) => self@.now.is_group(g)
                    && self@.now.nodes[g].region is Centre,
            }),
    {
        proof {
            use_type_invariant(self);
        }
        if self.arena.has_panel(from) {
            Some(self.arena.default_target_op(from))
        } else {
            None
        }
    }
}

} // verus!
