// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Property lemmas of the edits that complete component 1
//! (docs/verification.md): opening, the link graph, the histories, the
//! loaders and the geometry. Each lemma carries its property's ID in its
//! name, and states the property over the spec model, from what the edit's
//! `ensures` says. The lemmas of the earlier edits are in `lemmas`.
#[cfg(verus_only)]
use super::account::*;
#[cfg(verus_only)]
use super::desc::*;
#[cfg(verus_only)]
use super::edit::*;
#[cfg(verus_only)]
use super::extents::*;
#[cfg(verus_only)]
use super::frame::*;
#[cfg(verus_only)]
use super::geometry::*;
#[cfg(verus_only)]
use super::history::*;
#[cfg(verus_only)]
use super::links::*;
#[cfg(verus_only)]
use super::load::*;
#[cfg(verus_only)]
use super::local::*;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::moves::*;
#[cfg(verus_only)]
use super::open::*;
#[cfg(verus_only)]
use super::ops::*;
#[cfg(verus_only)]
use super::pick::{pick_pred, shown_group};
#[cfg(verus_only)]
use super::profile::*;
#[cfg(verus_only)]
use super::read::*;
#[cfg(verus_only)]
use super::relocate::*;
#[cfg(verus_only)]
use super::rename::*;
#[cfg(verus_only)]
use super::repair::*;
#[cfg(verus_only)]
use super::reshape::*;
#[cfg(verus_only)]
use super::restore::*;
#[cfg(verus_only)]
use super::shape::*;
#[cfg(verus_only)]
use super::tiling::*;
#[cfg(verus_only)]
use super::trace::*;
#[cfg(verus_only)]
use super::tree::*;
#[cfg(verus_only)]
use super::util::*;
#[cfg(verus_only)]
use super::weights::*;
#[cfg(verus_only)]
use super::*;
use vstd::prelude::*;

verus! {

/// LT-19: opening a context that is open makes nothing. The panel that
/// shows it is returned, the panel set, every panel's facts and group and
/// the links are as they were, and unless the open is a preview that
/// panel's group is focused with the panel as its active tab, in a region
/// that is shown.
pub proof fn lemma_lt19_open_existing_makes_nothing(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    kind: OpenKind,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        found(m, facts.context) is Some,
        open_post(m, m2, from, facts, kind, p, next),
    ensures
        p == found(m, facts.context).unwrap(),
        m.info.contains_key(p),
        m.info[p].facts.context == facts.context,
        m2.info.dom() == m.info.dom(),
        m2.links == m.links,
        forall|q: PanelId| #[trigger]
            m2.info.contains_key(q) ==> m2.info[q].facts == m.info[q].facts && m2.info[q].group
                == m.info[q].group,
        kind !is Preview ==> m2.focus == m.info[p].group && m2.focused_panel() == p && (
        m2.nodes[m2.focus].region !is Centre
            ==> m2.dock_visibility[m2.nodes[m2.focus].region] !is Hidden),
        kind is Preview ==> m2.focus == m.focus,
{
    let g = m.info[p].group;
    m.lemma_panel(p);
    let tabs = m.tabs(g);
    let x = choose|x: int| 0 <= x < tabs.len() && tabs[x] == p;
    assert(tabs.index_of(p) == x);
    assert(m2.info.dom() =~= m.info.dom());
    assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies m2.info[q].facts
        == m.info[q].facts && m2.info[q].group == m.info[q].group by {
        assert(m.info.dom().contains(q));
    }
}

/// LT-19: no `open` makes a second panel of a context that is open: when
/// some panel shows the key, the panel set does not change.
pub proof fn lemma_lt19_open_never_duplicates(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    kind: OpenKind,
    p: PanelId,
    next: nat,
    q: PanelId,
)
    requires
        open_post(m, m2, from, facts, kind, p, next),
        m.info.contains_key(q),
        m.info[q].facts.context == facts.context,
    ensures
        !creates(open_plan(m, from, facts, kind)),
        m2.info.dom() == m.info.dom(),
{
    assert(m2.info.dom() =~= m.info.dom());
}

/// LT-3: an `open` that makes a panel adds exactly one, a fresh one with
/// the given facts; the only panel that can leave is the one the plan
/// replaces.
pub proof fn lemma_lt3_open_adds_one_panel(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    kind: OpenKind,
    p: PanelId,
    next: nat,
)
    requires
        open_post(m, m2, from, facts, kind, p, next),
        creates(open_plan(m, from, facts, kind)),
    ensures
        !m.info.contains_key(p),
        p.spec_raw() == next,
        m2.info[p].facts == facts,
        m2.info.dom() == (match open_plan(m, from, facts, kind) {
            OpenPlan::Replace(u) => m.info.dom().remove(u).insert(p),
            _ => m.info.dom().insert(p),
        }),
{
}

/// LT-16: opened content stays out of docks without an explicit link. A
/// panel that `open` makes is in the centre, or in the dock that holds the
/// group the opening panel's target link names.
pub proof fn lemma_lt16_open_stays_out_of_docks(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    kind: OpenKind,
    p: PanelId,
    next: nat,
)
    requires
        open_post(m, m2, from, facts, kind, p, next),
        creates(open_plan(m, from, facts, kind)),
    ensures
        m2.panel_region(p) is Centre || (link_target(m, from) is Some && m.nodes[link_target(
            m,
            from,
        ).unwrap()].region == m2.panel_region(p)),
        link_target(m, from) is None ==> m2.panel_region(p) is Centre,
{
}

/// LT-20: a preview open leaves focus and the focus history as they were,
/// marks the new panel as the opener's preview, also when it landed in the
/// focused group (D99), leaves no other panel with that mark, and clears a
/// zoom on any group but the one the panel landed in.
pub proof fn lemma_lt20_preview_open_keeps_focus(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    p: PanelId,
    next: nat,
)
    requires
        open_post(m, m2, from, facts, OpenKind::Preview, p, next),
        creates(open_plan(m, from, facts, OpenKind::Preview)),
    ensures
        m2.focus == m.focus,
        m2.mru == m.mru,
        m2.info[p].opened_by == Some((from, OpenedAs::Preview)),
        forall|q: PanelId| #[trigger]
            m2.info.contains_key(q) && q != p ==> m2.info[q].opened_by != Some(
                (from, OpenedAs::Preview),
            ),
        m.zoomed != Some(m2.info[p].group) ==> m2.zoomed is None,
{
}

/// LT-20, as amended by D99: a focused preview is a preview like any
/// other. `m1` is `m` after focus moved to the group of `from`'s preview
/// `u`, where `u` is the active tab, and `m2` is `m1` after `from`
/// previewed another context. `u` carried its mark through the focus move;
/// the new panel stands where `u` stood, is the focused panel and carries
/// the mark; `u` is the only panel that left. So reading one room after
/// another leaves one tab.
pub proof fn lemma_lt20_a_focused_preview_is_replaced_in_place(
    m: LayoutModel,
    m1: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    u: PanelId,
    facts: PanelFacts,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        m1.wf(),
        is_marked(m, u, from, OpenedAs::Preview),
        u != from,
        focused_post(m, m1, m.info[u].group),
        m1.focused_panel() == u,
        allowed_region(m, from, m.panel_region(u)),
        forall|x: PanelId| #[trigger]
            m.info.contains_key(x) ==> m.info[x].facts.context != facts.context,
        open_post(m1, m2, from, facts, OpenKind::Preview, p, next),
    ensures
        is_marked(m1, u, from, OpenedAs::Preview),
        m2.info.dom() == m.info.dom().remove(u).insert(p),
        m2.tabs(m.info[u].group).len() == m.tabs(m.info[u].group).len(),
        m2.focused_panel() == p,
        is_marked(m2, p, from, OpenedAs::Preview),
{
    assert(is_marked(m1, u, from, OpenedAs::Preview));
    assert(marked_by(m1, from, OpenedAs::Preview) == Some(u)) by {
        reveal(LayoutModel::marks_unique);
    }
}

/// LT-20, as amended by D99: what keeps a preview. A `Target` or `Beside`
/// open of the context the preview `u` shows, which is what a double click
/// on its room asks for, leaves it an ordinary tab where it was: no panel
/// comes or goes, its group has the same tabs, and it is focused.
pub proof fn lemma_lt20_open_keeps_the_preview_it_finds(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    kind: OpenKind,
    u: PanelId,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        found(m, facts.context) == Some(u),
        kind is Target || kind is Beside,
        open_post(m, m2, from, facts, kind, p, next),
    ensures
        p == u,
        forall|by: PanelId| !is_marked(m2, u, by, OpenedAs::Preview),
        m2.info.dom() == m.info.dom(),
        m2.tabs(m.info[u].group) == m.tabs(m.info[u].group),
        m2.focused_panel() == u,
{
    lemma_focused_is(m, m2, u);
}

/// LT-20: the next preview from a navigation panel takes its preview's
/// place. When `u` is `from`'s preview, in a region the opening rules
/// allow, the plan of a preview open that makes a panel is to replace `u`.
pub proof fn lemma_lt20_next_preview_replaces_preview(
    m: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    u: PanelId,
)
    requires
        m.core(),
        found(m, facts.context) is None,
        is_marked(m, u, from, OpenedAs::Preview),
        u != from,
        allowed_region(m, from, m.panel_region(u)),
    ensures
        open_plan(m, from, facts, OpenKind::Preview) == OpenPlan::Replace(u),
{
    let c = choose|x: PanelId| is_marked(m, x, from, OpenedAs::Preview);
    assert(is_marked(m, c, from, OpenedAs::Preview));
    assert(c == u) by {
        reveal(LayoutModel::marks_unique);
        assert(m.info[c].opened_by == m.info[u].opened_by);
    }
}

/// LT-20: only a preview takes a preview's place (rule 4 of "Where an open
/// lands"). When `from`, whose preview is `u`, opens another context to
/// keep, `u` stays where it was and stays `from`'s preview; the new panel
/// is another one, is focused and has no mark, so `from` has one preview
/// still (WF-12). `u` is no start panel, which any open may replace.
pub proof fn lemma_lt20_a_kept_open_leaves_the_preview(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    kind: OpenKind,
    u: PanelId,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        found(m, facts.context) is None,
        kind is Target || kind is Beside,
        is_marked(m, u, from, OpenedAs::Preview),
        m.info[u].facts.role !is Start,
        open_post(m, m2, from, facts, kind, p, next),
    ensures
        is_marked(m2, u, from, OpenedAs::Preview),
        m2.info[u].facts == m.info[u].facts,
        m2.info[u].group == m.info[u].group,
        p != u,
        m2.info[p].opened_by is None,
        m2.focused_panel() == p,
        forall|q: PanelId| is_marked(m2, q, from, OpenedAs::Preview) ==> q == u,
{
    assert(m.mark_ok(u) && m.mark_ok(from)) by {
        reveal(LayoutModel::marks_wf);
    }
    assert(m2.info.dom().contains(u) && m2.info.dom().contains(from));
    assert forall|q: PanelId| is_marked(m2, q, from, OpenedAs::Preview) implies q == u by {
        reveal(LayoutModel::marks_unique);
    }
}

/// LT-20: `v` beside a preview splits. The opener has no target link, and
/// its opens land in the group of its preview `u`, as when the centre has
/// no other. An open of kind `Beside` then leaves that group with the tabs
/// it had, and the new panel is alone in a new group.
pub proof fn lemma_lt20_a_split_beside_a_preview_makes_a_group(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    axis: Axis,
    side: Side,
    u: PanelId,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        found(m, facts.context) is None,
        is_marked(m, u, from, OpenedAs::Preview),
        m.info[u].facts.role !is Start,
        link_target(m, from) is None,
        default_target(m, from) == OpenTarget::Group(m.info[u].group),
        open_post(m, m2, from, facts, OpenKind::Beside(axis, side), p, next),
    ensures
        m2.tabs(m.info[u].group) == m.tabs(m.info[u].group),
        m2.info[p].group != m.info[u].group,
        m2.tabs(m2.info[p].group) == seq![p],
        is_marked(m2, u, from, OpenedAs::Preview),
{
    let g = m.info[u].group;
    m.lemma_panel(u);
    m.lemma_tab(g, 0);
    assert(m.mark_ok(u)) by {
        reveal(LayoutModel::marks_wf);
    }
    assert(m2.info.dom().contains(u) && m2.info.dom().contains(from));
}

/// LT-20, LT-30: an open that replaces panel `u` puts the new panel in
/// `u`'s group at `u`'s tab index, as the active tab, and removes `u` and
/// no other panel.
pub proof fn lemma_lt20_replaced_panel_is_the_only_one_removed(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    kind: OpenKind,
    p: PanelId,
    next: nat,
    u: PanelId,
)
    requires
        open_post(m, m2, from, facts, kind, p, next),
        open_plan(m, from, facts, kind) == OpenPlan::Replace(u),
    ensures
        m2.info.dom() == m.info.dom().remove(u).insert(p),
        m2.info[p].group == m.info[u].group,
        m2.tabs(m.info[u].group) == m.tabs(m.info[u].group).update(
            m.tabs(m.info[u].group).index_of(u),
            p,
        ),
        m2.nodes[m.info[u].group].kind->active == m.tabs(m.info[u].group).index_of(u),
        forall|q: PanelId| #[trigger] m.info.contains_key(q) && q != u ==> m2.info.contains_key(q),
{
    assert forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && q != u implies m2.info.contains_key(q) by {
        assert(m.info.dom().remove(u).insert(p).contains(q));
    }
}

/// LT-29: a preview open of a context that panel `q` shows changes only
/// the active index of `q`'s group, the visibility of `q`'s dock when it
/// was hidden, and the zoom, which it clears when `q` is outside it. Focus,
/// the panel records with their marks, and the links are as they were.
pub proof fn lemma_lt29_reveal_changes_tab_dock_and_zoom_only(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        found(m, facts.context) is Some,
        open_post(m, m2, from, facts, OpenKind::Preview, p, next),
    ensures
        m2.focus == m.focus,
        m2.mru == m.mru,
        m2.info == m.info,
        m2.links == m.links,
        m2.roots == m.roots,
        m2.dock_size == m.dock_size,
        m2.nodes.dom() == m.nodes.dom(),
        forall|n: NodeId| #[trigger]
            m.nodes.contains_key(n) && n != m.info[p].group ==> m2.nodes[n] == m.nodes[n],
        m2.tabs(m.info[p].group) == m.tabs(m.info[p].group),
        m2.tabs(m.info[p].group)[m2.nodes[m.info[p].group].kind->active as int] == p,
        m2.zoomed == (if m.zoomed == Some(m.info[p].group) {
            m.zoomed
        } else {
            None
        }),
        forall|d: Region| #[trigger]
            m.dock_visibility.contains_key(d) && d != m.panel_region(p) ==> m2.dock_visibility[d]
                == m.dock_visibility[d],
        m.dock_visibility[m.panel_region(p)] !is Hidden ==> m2.dock_visibility == m.dock_visibility,
{
    let g = m.info[p].group;
    m.lemma_panel(p);
    let tabs = m.tabs(g);
    let x = choose|x: int| 0 <= x < tabs.len() && tabs[x] == p;
    assert(tabs.index_of(p) == x);
    assert(m2.nodes.dom() =~= m.nodes.dom());
}

/// LT-30: a thread open from a timeline whose marked thread panel `u` is
/// in the group its thread place names replaces `u`.
pub proof fn lemma_lt30_thread_open_replaces_marked_panel(
    m: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    u: PanelId,
)
    requires
        m.core(),
        found(m, facts.context) is None,
        link_target(m, from) is Some,
        is_marked(m, u, from, OpenedAs::Thread),
        u != from,
        m.info[u].group == link_target(m, from).unwrap(),
    ensures
        open_plan(m, from, facts, OpenKind::Thread) == OpenPlan::Replace(u),
{
    let c = choose|x: PanelId| is_marked(m, x, from, OpenedAs::Thread);
    assert(is_marked(m, c, from, OpenedAs::Thread));
    assert(c == u) by {
        reveal(LayoutModel::marks_unique);
        assert(m.info[c].opened_by == m.info[u].opened_by);
    }
}

/// LT-30: a thread open that makes a panel marks it as the timeline's
/// thread panel, makes it the active tab of its group and focuses that
/// group; no other panel then carries the mark.
pub proof fn lemma_lt30_thread_panel_is_marked_and_focused(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    p: PanelId,
    next: nat,
)
    requires
        open_post(m, m2, from, facts, OpenKind::Thread, p, next),
        creates(open_plan(m, from, facts, OpenKind::Thread)),
    ensures
        m2.info[p].opened_by == Some((from, OpenedAs::Thread)),
        m2.focus == m2.info[p].group,
        m2.focused_panel() == p,
        forall|q: PanelId| #[trigger]
            m2.info.contains_key(q) && q != p ==> m2.info[q].opened_by != Some(
                (from, OpenedAs::Thread),
            ),
{
}

/// Panel `from` has no target link: a timeline then has no thread place.
pub open spec fn no_place(m: LayoutModel, from: PanelId) -> bool {
    forall|t: NodeId| !m.links.contains(Link::Target { from, to: t })
}

/// LT-30, D615: where the centre is split already, the first thread of a
/// timeline makes no group. `from` has no target link and `x` is a tab group
/// of the centre other than the timeline's own. The thread is the active,
/// focused tab of a group of the centre that was there and is not the
/// timeline's own; every node of the trees is there still and no other is; the
/// timeline's own group is as it was; and no panel left but a start panel.
/// Said without the plan: "threads open in the split that is there".
pub proof fn lemma_lt30_the_first_thread_opens_in_the_split_that_is_there(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    p: PanelId,
    next: nat,
    x: NodeId,
)
    requires
        m.wf(),
        m.info.contains_key(from),
        m.info[from].facts.role is Timeline,
        m.panel_region(from) is Centre,
        no_place(m, from),
        found(m, facts.context) is None,
        m.is_group(x),
        m.nodes[x].region is Centre,
        x != m.info[from].group,
        open_post(m, m2, from, facts, OpenKind::Thread, p, next),
    ensures
        ({
            let own = m.info[from].group;
            let h = m2.info[p].group;
            &&& m.is_group(h)
            &&& h != own
            &&& m.nodes[h].region is Centre
            &&& m2.nodes.dom() == m.nodes.dom()
            &&& m2.nodes[own] == m.nodes[own]
            &&& m2.focused_panel() == p
            &&& m2.info.contains_key(from)
            &&& m2.info[from].group == own
            &&& forall|q: PanelId| #[trigger]
                m.info.contains_key(q) && m.info[q].facts.role !is Start ==> m2.info.contains_key(q)
                    && m2.info[q].group == m.info[q].group
        }),
{
    lemma_first_thread_plan(m, from, facts);
    lemma_first_thread_lands(m, from);
    m.lemma_panel(from);
    match first_thread_plan(m, from) {
        OpenPlan::Tab(g) => {
            assert(m.nodes.dom().contains(g));
        },
        OpenPlan::Replace(u) => {
            m.lemma_panel(u);
            assert(m.nodes.dom().contains(m.info[u].group));
        },
        _ => {},
    }
    assert(m2.nodes.dom() =~= m.nodes.dom());
    assert(m2.info.dom().contains(from));
    assert forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && m.info[q].facts.role !is Start implies m2.info.contains_key(q)
        && m2.info[q].group == m.info[q].group by {
        assert(m2.info.dom().contains(q));
    }
}

/// LT-30, D615: which group that is. `g` is a group of the centre other than
/// the timeline's own, and holds a panel that some timeline's thread open made
/// and that is still its thread panel. The thread lands in such a group too,
/// and in `g` when no such group is more recent in the focus history. So where
/// a third group holds the threads of one room, those of another join them. Two
/// rooms side by side with nothing else are not that case: the thread of each
/// opens in the other's group, since none opens over its own room (D615).
pub proof fn lemma_lt30_threads_gather_in_one_group(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    p: PanelId,
    next: nat,
    i: int,
    t: PanelId,
)
    requires
        m.wf(),
        m.info.contains_key(from),
        m.info[from].facts.role is Timeline,
        m.panel_region(from) is Centre,
        no_place(m, from),
        found(m, facts.context) is None,
        open_post(m, m2, from, facts, OpenKind::Thread, p, next),
        0 <= i < m.mru.len(),
        m.info.contains_key(t),
        m.info[t].group == m.mru[i],
        m.info[t].opened_by matches Some((_, OpenedAs::Thread)),
        m.panel_region(t) is Centre,
        m.mru[i] != m.info[from].group,
    ensures
        exists|t2: PanelId|
            m.info.contains_key(t2) && #[trigger] m.info[t2].group == m2.info[p].group && (
            m.info[t2].opened_by matches Some((_, OpenedAs::Thread))),
        (forall|j: int, t2: PanelId|
            0 <= j < i && #[trigger] m.info.contains_key(t2) && m.info[t2].group
                == #[trigger] m.mru[j] && m.panel_region(t2) is Centre && m.mru[j]
                != m.info[from].group ==> !(m.info[t2].opened_by matches Some(
                (_, OpenedAs::Thread),
            ))) ==> m2.info[p].group == m.mru[i],
{
    let own = m.info[from].group;
    let pred = holds_thread(m, own);
    let marked = thread_marked(m);
    lemma_first_thread_plan(m, from, facts);
    lemma_first_thread_lands(m, from);
    m.lemma_panel(t);
    lemma_first_such(m.tabs(m.mru[i]), marked);
    assert(marked(t));
    assert(m.tabs(m.mru[i]).contains(t));
    assert(pred(m.mru[i]));
    lemma_first_such(m.mru, pred);
    let g = first_such(m.mru, pred).unwrap();
    m.lemma_node(g);
    m.lemma_tab(g, 0);
    m.lemma_panel(m.tabs(g)[0]);
    lemma_first_such(m.tabs(g), marked);
    let t2 = first_such(m.tabs(g), marked).unwrap();
    m.lemma_tab(g, m.tabs(g).index_of(t2));
    assert(m2.info[p].group == g);
    assert(m.info[t2].group == g);
    if forall|j: int, t2: PanelId|
        0 <= j < i && #[trigger] m.info.contains_key(t2) && m.info[t2].group == #[trigger] m.mru[j]
            && m.panel_region(t2) is Centre && m.mru[j] != m.info[from].group ==> !(
        m.info[t2].opened_by matches Some((_, OpenedAs::Thread))) {
        let k = choose|k: int|
            0 <= k < m.mru.len() && m.mru[k] == g && pred(g) && forall|j: int|
                0 <= j < k ==> !pred(#[trigger] m.mru[j]);
        if k < i {
            assert(m.info.contains_key(t2) && m.info[t2].group == m.mru[k]);
        } else if k > i {
            assert(!pred(m.mru[i]));
        }
    }
}

/// LT-30, D615: which group it is where none of the others holds a thread: the
/// one used last, by position in the focus history. `m.mru[k]` is a group of
/// the centre other than the timeline's own, and every group used since is the
/// timeline's own or in a dock. The thread is the tab after the active one
/// there, or the only one where the group held the start panel; the tabs
/// before and after stay in order.
pub proof fn lemma_lt30_the_first_thread_opens_where_was_used_last(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    p: PanelId,
    next: nat,
    k: int,
)
    requires
        m.wf(),
        m.info.contains_key(from),
        m.info[from].facts.role is Timeline,
        m.panel_region(from) is Centre,
        no_place(m, from),
        found(m, facts.context) is None,
        open_post(m, m2, from, facts, OpenKind::Thread, p, next),
        forall|t: PanelId| #[trigger]
            m.info.contains_key(t) && m.panel_region(t) is Centre && m.info[t].group
                != m.info[from].group ==> !(m.info[t].opened_by matches Some(
                (_, OpenedAs::Thread),
            )),
        0 <= k < m.mru.len(),
        m.nodes[m.mru[k]].region is Centre,
        m.mru[k] != m.info[from].group,
        forall|j: int|
            0 <= j < k ==> #[trigger] m.mru[j] == m.info[from].group || !(
            m.nodes[m.mru[j]].region is Centre),
    ensures
        ({
            let g = m.mru[k];
            let a = m.nodes[g].kind->active as int;
            &&& m2.info[p].group == g
            &&& m2.tabs(g) == if m.info[m.tabs(g)[0]].facts.role is Start {
                seq![p]
            } else {
                m.tabs(g).insert(a + 1, p)
            }
        }),
{
    let own = m.info[from].group;
    let g = m.mru[k];
    let threads = holds_thread(m, own);
    m.lemma_panel(from);
    m.lemma_node(g);
    assert forall|j: int| 0 <= j < m.mru.len() implies !threads(#[trigger] m.mru[j]) by {
        let h = m.mru[j];
        if threads(h) {
            lemma_first_such(m.tabs(h), thread_marked(m));
            let t = first_such(m.tabs(h), thread_marked(m)).unwrap();
            m.lemma_tab(h, m.tabs(h).index_of(t));
            assert(m.info.contains_key(t));
        }
    }
    lemma_first_such(m.mru, threads);
    let pred = pick_pred(m.nodes, Some(Region::Centre), Some(own), false);
    lemma_first_such_at(m.mru, pred, k);
    lemma_first_thread_plan(m, from, facts);
    m.lemma_tab(g, 0);
    if m.info[m.tabs(g)[0]].facts.role is Start {
        assert(m2.tabs(g) =~= seq![p]);
    }
}

/// LT-30, L1-14, L1-15: in a centre that is not split, the first thread is
/// alone in a new group, the next to the right in a horizontal split; the
/// timeline's own group is as it was; and the same edit adds one link, the
/// timeline's target link to that group, and takes none away.
pub proof fn lemma_lt30_the_first_thread_opens_to_the_right(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        m.info.contains_key(from),
        m.info[from].facts.role is Timeline,
        m.panel_region(from) is Centre,
        no_place(m, from),
        found(m, facts.context) is None,
        forall|x: NodeId| #[trigger]
            m.is_group(x) && m.nodes[x].region is Centre ==> x == m.info[from].group,
        open_post(m, m2, from, facts, OpenKind::Thread, p, next),
    ensures
        ({
            let g = m.info[from].group;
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
            &&& m2.links == m.links.insert(Link::Target { from, to: h })
        }),
{
    lemma_first_thread_plan(m, from, facts);
    lemma_first_thread_lands(m, from);
    lemma_lt30_the_first_thread_adds_one_link(m, m2, from, facts, p, next);
    lemma_links_ok(m);
    assert(m2.links =~= m.links.insert(Link::Target { from, to: m2.info[p].group })) by {
        assert forall|l: Link| m.links.contains(l) implies m2.links.contains(l) by {
            assert(m.link_ok(l));
            if l is Filter {
                assert(m2.info.dom().contains(l->Filter_to));
            }
        }
    }
}

/// LT-30, L1-15: the first thread of a timeline of the centre gives the
/// timeline its thread place in the same edit: the links are the old ones and
/// the timeline's target link to the group the thread is in, whether that was
/// there or not. One old link can go: a filter link that drove the start panel
/// whose place the thread took.
pub proof fn lemma_lt30_the_first_thread_adds_one_link(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        m.info.contains_key(from),
        m.info[from].facts.role is Timeline,
        m.panel_region(from) is Centre,
        no_place(m, from),
        found(m, facts.context) is None,
        open_post(m, m2, from, facts, OpenKind::Thread, p, next),
    ensures
        ({
            let place = Link::Target { from, to: m2.info[p].group };
            &&& m2.links.contains(place)
            &&& forall|l: Link| #[trigger]
                m2.links.contains(l) ==> l == place || m.links.contains(l)
            &&& forall|l: Link| #[trigger]
                m.links.contains(l) && (l is Filter ==> m2.info.contains_key(l->Filter_to))
                    ==> m2.links.contains(l)
        }),
        m2.info[p].group != m2.info[from].group,
{
    lemma_first_thread_plan(m, from, facts);
    lemma_first_thread_lands(m, from);
    m.lemma_panel(from);
    let h = m2.info[p].group;
    let l0 = Link::Target { from, to: h };
    lemma_links_ok(m);
    assert(m2.info.dom().contains(from));
    let kept = repaired_links(m2, m.links, None, None, false);
    assert(m2.links == retargeted(kept, from, h));
    assert forall|l: Link| #[trigger] kept.contains(l) implies m.links.contains(l) by {
        let l1 = choose|l1: Link|
            m.links.contains(l1) && #[trigger] repaired_link(m2, l1, None, None, false) == Some(l);
        assert(l1 == l);
    }
    assert forall|l: Link| #[trigger]
        m.links.contains(l) && (l is Filter ==> m2.info.contains_key(
            l->Filter_to,
        )) implies m2.links.contains(l) by {
        assert(m.link_ok(l));
        match l {
            Link::Target { from: f, to } => {
                assert(m2.info.dom().contains(f));
                assert(m2.is_group(to));
            },
            Link::Filter { from: f, to } => {
                assert(m2.info.dom().contains(f));
            },
        }
        assert(repaired_link(m2, l, None, None, false) == Some(l));
        assert(kept.contains(l));
        if targets_from(l, from) {
            assert(m.links.contains(Link::Target { from, to: l->Target_to }));
        }
    }
}

/// LT-16, LT-30, L1-15: a timeline in a dock without a target link gets no
/// thread place. Its thread lands in the centre, no tab group but the one
/// it lands in changes, and no link is made.
pub proof fn lemma_lt30_a_docked_timeline_gets_no_thread_place(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        m.info.contains_key(from),
        m.info[from].facts.role is Timeline,
        m.panel_region(from) !is Centre,
        no_place(m, from),
        found(m, facts.context) is None,
        open_post(m, m2, from, facts, OpenKind::Thread, p, next),
    ensures
        m2.panel_region(p) is Centre,
        m2.tabs(m.info[from].group) == m.tabs(m.info[from].group),
        forall|l: Link| #[trigger] m2.links.contains(l) ==> m.links.contains(l),
        no_place(m2, from),
{
    m.lemma_panel(from);
    lemma_docked_thread_joins(m, from);
}

/// LT-30: a thread open makes a link only when it is the timeline's first. With
/// a thread place, or for any other kind of open, every link afterwards was a
/// link before, but for the thread place that a previewed room takes over,
/// which is the new panel's own.
pub proof fn lemma_lt30_no_other_open_makes_a_link(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    kind: OpenKind,
    p: PanelId,
    next: nat,
)
    requires
        open_post(m, m2, from, facts, kind, p, next),
        !(kind is Thread) || link_target(m, from) is Some,
    ensures
        forall|l: Link| #[trigger]
            m2.links.contains(l) ==> m.links.contains(l) || (kind is Preview && targets_from(l, p)),
{
}

/// LT-30, "threads reuse that place": after a first thread `p`, in a new group
/// or in one that was there, the next thread of the same timeline takes `p`'s
/// place.
pub proof fn lemma_lt30_the_next_thread_takes_the_first_ones_place(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    facts2: PanelFacts,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        m2.wf(),
        m.info.contains_key(from),
        m.info[from].facts.role is Timeline,
        m.panel_region(from) is Centre,
        no_place(m, from),
        found(m, facts.context) is None,
        open_post(m, m2, from, facts, OpenKind::Thread, p, next),
        found(m2, facts2.context) is None,
    ensures
        open_plan(m2, from, facts2, OpenKind::Thread) == OpenPlan::Replace(p),
{
    lemma_lt30_the_first_thread_adds_one_link(m, m2, from, facts, p, next);
    let h = m2.info[p].group;
    assert(m2.links.contains(Link::Target { from, to: h }));
    let t = link_target(m2, from).unwrap();
    assert(m2.links.contains(Link::Target { from, to: t }));
    assert(t == h) by {
        if t != h {
            assert(m.links.contains(Link::Target { from, to: t }));
        }
    }
    assert(is_marked(m2, p, from, OpenedAs::Thread));
    lemma_lt30_thread_open_replaces_marked_panel(m2, from, facts2, p);
}

/// LT-20, LT-30, D615: a room looked at in place of another goes on with its
/// thread place. `u`, a room, is `from`'s preview; `t` is `u`'s thread panel, in
/// the tab group its thread place names. After a preview of another room, `p`,
/// in `u`'s place, `t` is where it was and is `p`'s thread panel, the thread
/// place is `p`'s, and the thread that `p` opens next takes `t`'s place. So
/// reading the threads of one room after another leaves one thread tab, and
/// never makes a group. Focus stays where it was, as with any preview.
pub proof fn lemma_lt30_the_next_room_goes_on_with_the_thread_place(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    thread: PanelFacts,
    u: PanelId,
    t: PanelId,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        m2.wf(),
        is_marked(m, u, from, OpenedAs::Preview),
        u != from,
        m.panel_region(u) is Centre,
        m.info[u].facts.role is Timeline,
        facts.role is Timeline,
        is_marked(m, t, u, OpenedAs::Thread),
        t != u,
        m.links.contains(Link::Target { from: u, to: m.info[t].group }),
        found(m, facts.context) is None,
        open_post(m, m2, from, facts, OpenKind::Preview, p, next),
        found(m2, thread.context) is None,
    ensures
        m2.info[p].group == m.info[u].group,
        !m2.info.contains_key(u),
        m2.info.contains_key(t),
        m2.info[t].facts == m.info[t].facts,
        m2.info[t].group == m.info[t].group,
        m2.info[t].opened_by == Some((p, OpenedAs::Thread)),
        m2.links.contains(Link::Target { from: p, to: m.info[t].group }),
        open_plan(m2, p, thread, OpenKind::Thread) == OpenPlan::Replace(t),
        m2.focus == m.focus,
{
    lemma_lt20_next_preview_replaces_preview(m, from, facts, u);
    lemma_the_giver_has_one_place(m, u, m.info[t].group);
    assert(m2.info.dom().contains(t));
    assert(m2.info.contains_key(t));
    lemma_the_giver_has_one_place(m2, p, m.info[t].group);
    assert(is_marked(m2, t, p, OpenedAs::Thread));
    lemma_lt30_thread_open_replaces_marked_panel(m2, p, thread, t);
}

/// A panel's target link is the one it has (WF-11).
proof fn lemma_the_giver_has_one_place(m: LayoutModel, u: PanelId, g: NodeId)
    requires
        m.wf(),
        m.links.contains(Link::Target { from: u, to: g }),
    ensures
        link_target(m, u) == Some(g),
{
    let c = choose|x: NodeId| m.links.contains(Link::Target { from: u, to: x });
    assert(m.links.contains(Link::Target { from: u, to: c }));
    assert(c == g) by {
        reveal(target_unique);
    }
}

/// LT-20, LT-30: whose thread place a new panel can have, read back from the
/// arrangement after the open and without the plan. If the new panel `p`, of an
/// open of another kind than `Thread`, has a target link to `g`, or `q` is its
/// thread panel, then the open was a preview, `p` is a timeline, and a timeline
/// `u` that stood in `p`'s group and is gone had that link, or had `q` as its
/// thread panel. So a view that is no timeline, such as the settings, has
/// neither, nor has a room opened as a tab of its own.
pub proof fn lemma_lt30_a_thread_place_comes_from_the_timeline_replaced(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    kind: OpenKind,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        m.info.contains_key(from),
        !(kind is Thread),
        found(m, facts.context) is None,
        open_post(m, m2, from, facts, kind, p, next),
    ensures
        forall|g: NodeId| #[trigger]
            m2.links.contains(Link::Target { from: p, to: g }) ==> kind is Preview
                && facts.role is Timeline && exists|u: PanelId|
                #![trigger m.info[u]]
                gone_from(m, m2, u, m2.info[p].group) && m.links.contains(
                    Link::Target { from: u, to: g },
                ),
        forall|q: PanelId| #[trigger]
            m2.info.contains_key(q) && q != p && m2.info[q].opened_by == Some((p, OpenedAs::Thread))
                ==> kind is Preview && facts.role is Timeline && exists|u: PanelId|
                #![trigger m.info[u]]
                gone_from(m, m2, u, m2.info[p].group) && is_marked(m, q, u, OpenedAs::Thread),
{
    lemma_links_ok(m);
    let plan = open_plan(m, from, facts, kind);
    let giver = place_giver(m, kind, plan, facts);
    assert forall|g: NodeId| #[trigger]
        m2.links.contains(Link::Target { from: p, to: g }) implies kind is Preview
        && facts.role is Timeline && exists|u: PanelId|
        #![trigger m.info[u]]
        gone_from(m, m2, u, m2.info[p].group) && m.links.contains(
            Link::Target { from: u, to: g },
        ) by {
        let l = Link::Target { from: p, to: g };
        let kept = repaired_links(m2, m.links, None, None, false);
        if kept.contains(l) {
            let l1 = choose|l1: Link|
                m.links.contains(l1) && #[trigger] repaired_link(m2, l1, None, None, false) == Some(
                    l,
                );
            assert(l1 == l);
            assert(m.link_ok(l));
        }
        assert(p != from);
        let u = giver.unwrap();
        assert(gone_from(m, m2, u, m2.info[p].group)) by {
            assert(m.info[u].group == m2.info[p].group);
        }
        assert(m.links.contains(Link::Target { from: u, to: link_target(m, u).unwrap() }));
    }
    assert forall|q: PanelId| #[trigger]
        m2.info.contains_key(q) && q != p && m2.info[q].opened_by == Some(
            (p, OpenedAs::Thread),
        ) implies kind is Preview && facts.role is Timeline && exists|u: PanelId|
        #![trigger m.info[u]]
        gone_from(m, m2, u, m2.info[p].group) && is_marked(m, q, u, OpenedAs::Thread) by {
        assert(m.info.contains_key(q));
        assert(m.mark_ok(q)) by {
            reveal(LayoutModel::marks_wf);
        }
        let u = giver.unwrap();
        assert(gone_from(m, m2, u, m2.info[p].group)) by {
            assert(m.info[u].group == m2.info[p].group);
        }
        assert(is_marked(m, q, u, OpenedAs::Thread));
    }
}

/// Timeline `u` stood in tab group `g` before an edit and is no panel after it.
pub open spec fn gone_from(m: LayoutModel, m2: LayoutModel, u: PanelId, g: NodeId) -> bool {
    m.info.contains_key(u) && !m2.info.contains_key(u) && m.info[u].facts.role is Timeline
        && m.info[u].group == g
}

/// LT-30, LT-36, L1-15: one undo takes back a thread and its thread place.
/// The arrangement on top of the undo stack after an open that made a panel
/// is the one before it, with its links and without the panel.
pub proof fn lemma_lt30_one_undo_takes_back_the_thread_and_its_place(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    from: PanelId,
    facts: PanelFacts,
    p: PanelId,
)
    requires
        super::profile::open_contract(w, w2, from, facts, OpenKind::Thread, p),
        found(w.now, facts.context) is None,
    ensures
        w2.undo.last() == w.now,
        w2.undo.last().links == w.now.links,
        !w2.undo.last().info.contains_key(p),
{
}

/// The plan of a thread open from a timeline of the centre without a target
/// link.
proof fn lemma_first_thread_plan(m: LayoutModel, from: PanelId, facts: PanelFacts)
    requires
        m.info.contains_key(from),
        m.panel_region(from) is Centre,
        no_place(m, from),
        found(m, facts.context) is None,
    ensures
        link_target(m, from) is None,
        open_plan(m, from, facts, OpenKind::Thread) == first_thread_plan(m, from),
{
}

/// LT-43, L1-16: with `messages.threads.tab_replaces` off no panel leaves. The
/// thread is the tab after the active one of the timeline's own group, the
/// closed-panel list is as it was, no link is made, and the timeline's
/// earlier thread tab stays, without its mark (WF-12).
pub proof fn lemma_lt43_without_replacing_no_panel_leaves(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    from: PanelId,
    facts: PanelFacts,
    p: PanelId,
)
    requires
        super::profile::thread_tab_contract(w, w2, from, facts, false, p),
        w.now.wf(),
        w.now.panel_region(from) is Centre,
        found(w.now, facts.context) is None,
    ensures
        ({
            let m = w.now;
            let g = m.info[from].group;
            &&& w2.now.info.dom() == m.info.dom().insert(p)
            &&& w2.now.tabs(g) == m.tabs(g).insert(m.nodes[g].kind->active as int + 1, p)
            &&& w2.now.focused_panel() == p
            &&& w2.closed == w.closed
            &&& forall|l: Link| #[trigger] w2.now.links.contains(l) ==> m.links.contains(l)
            &&& forall|u: PanelId| #[trigger]
                m.info.contains_key(u) ==> w2.now.info.contains_key(u) && (is_marked(
                    m,
                    u,
                    from,
                    OpenedAs::Thread,
                ) ==> w2.now.info[u].opened_by is None)
        }),
{
    let m = w.now;
    assert forall|u: PanelId| #[trigger] m.info.contains_key(u) implies w2.now.info.contains_key(
        u,
    ) by {
        assert(w2.now.info.dom().contains(u));
    }
}

/// LT-43, D60: with `messages.threads.tab_replaces` on, the timeline's earlier
/// thread tab `u` in its own group is the one panel that leaves, and the
/// new thread has its tab index.
pub proof fn lemma_lt43_replacing_takes_the_earlier_tabs_place(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    u: PanelId,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        m.info.contains_key(from),
        m.panel_region(from) is Centre,
        found(m, facts.context) is None,
        is_marked(m, u, from, OpenedAs::Thread),
        u != from,
        m.info[u].group == m.info[from].group,
        thread_tab_post(m, m2, from, facts, true, p, next),
    ensures
        m2.info.dom() == m.info.dom().remove(u).insert(p),
        m2.tabs(m.info[from].group) == m.tabs(m.info[from].group).update(
            m.tabs(m.info[from].group).index_of(u),
            p,
        ),
{
    let c = choose|x: PanelId| is_marked(m, x, from, OpenedAs::Thread);
    assert(is_marked(m, c, from, OpenedAs::Thread));
    assert(c == u) by {
        reveal(LayoutModel::marks_unique);
        assert(m.info[c].opened_by == m.info[u].opened_by);
    }
}

/// LT-43: `messages.threads.tab_replaces` is asked only of a timeline in the centre
/// that has an earlier thread tab in its own group. Everywhere else, in a
/// dock with or without a target link too, the two values do the same.
pub proof fn lemma_lt43_replaces_is_read_only_for_an_earlier_thread_tab(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    facts: PanelFacts,
    p: PanelId,
    next: nat,
)
    requires
        m.info.contains_key(from),
        m.panel_region(from) !is Centre || forall|u: PanelId| #[trigger]
            m.info.contains_key(u) && u != from && m.info[u].group == m.info[from].group
                ==> m.info[u].opened_by != Some((from, OpenedAs::Thread)),
    ensures
        thread_tab_post(m, m2, from, facts, true, p, next) == thread_tab_post(
            m,
            m2,
            from,
            facts,
            false,
            p,
            next,
        ),
{
    if marked_by(m, from, OpenedAs::Thread) is Some {
        let u = choose|u: PanelId| is_marked(m, u, from, OpenedAs::Thread);
        assert(is_marked(m, u, from, OpenedAs::Thread));
    }
}

/// LT-17: filter links have no cycles. A link that `link` accepts leaves
/// the filter links without a cycle.
pub proof fn lemma_lt17_link_closes_no_cycle(
    m: LayoutModel,
    m2: LayoutModel,
    l: Link,
    pair: FilterPair,
)
    requires
        m.wf(),
        link_allowed(m, l, pair),
        link_post(m, m2, l),
    ensures
        filter_acyclic(m2.links),
{
    match l {
        Link::Target { from, to } => {
            lemma_retarget_fits(m, from, to);
        },
        Link::Filter { .. } => {},
    }
}

/// LT-17: `link` returns `Cycle` when the new filter edge would close a
/// cycle, and only then.
pub proof fn lemma_lt17_cycle_is_refused(
    m: LayoutModel,
    from: PanelId,
    to: PanelId,
    pair: FilterPair,
    e: EditError,
)
    requires
        m.info.contains_key(from),
        m.info.contains_key(to),
        m.info[from].facts.role is Navigation,
        link_err(m, Link::Filter { from, to }, pair, e),
    ensures
        e is Cycle <==> !filter_acyclic(m.links.insert(Link::Filter { from, to })),
{
}

/// LT-24: `link` changes only the link set, and for a target link the
/// mark of the source's preview. The trees, the docks, focus, zoom and the
/// focus history are as they were, and every panel keeps its facts and its
/// group.
pub proof fn lemma_lt24_link_changes_only_links(m: LayoutModel, m2: LayoutModel, l: Link)
    requires
        link_post(m, m2, l),
    ensures
        m2.nodes == m.nodes,
        m2.roots == m.roots,
        m2.dock_size == m.dock_size,
        m2.dock_visibility == m.dock_visibility,
        m2.focus == m.focus,
        m2.zoomed == m.zoomed,
        m2.mru == m.mru,
        info_kept(m, m2),
        l is Filter ==> m2.info == m.info,
{
    assert(m2.info.dom() =~= m.info.dom());
}

/// LT-24: a target link replaces its source's previous one: afterwards
/// the source has exactly the new target link, and every link of another
/// source or kind is as it was.
pub proof fn lemma_lt24_target_link_replaces_previous(
    m: LayoutModel,
    m2: LayoutModel,
    from: PanelId,
    to: NodeId,
)
    requires
        link_post(m, m2, Link::Target { from, to }),
    ensures
        m2.links.contains(Link::Target { from, to }),
        forall|t: NodeId| #[trigger] m2.links.contains(Link::Target { from, to: t }) ==> t == to,
        forall|l: Link|
            !targets_from(l, from) ==> (#[trigger] m2.links.contains(l) <==> m.links.contains(l)),
{
}

/// LT-24: an account-list driver never filters a panel bound to one
/// account, and a pair the views do not support is never linked.
pub proof fn lemma_lt24_incompatible_filter_is_refused(
    m: LayoutModel,
    from: PanelId,
    to: PanelId,
    pair: FilterPair,
)
    requires
        pair is Unsupported || (pair is ByAccount && m.info[to].facts.accounts is One),
    ensures
        !link_allowed(m, Link::Filter { from, to }, pair),
{
}

/// LT-24: `unlink` changes only the link set (and the mark of a target
/// link's source's preview): exactly the named link leaves.
pub proof fn lemma_lt24_unlink_removes_one_link(m: LayoutModel, m2: LayoutModel, l: Link, x: Link)
    requires
        unlink_post(m, m2, l),
    ensures
        m2.links.contains(x) <==> m.links.contains(x) && x != l,
        m2.nodes == m.nodes,
        m2.focus == m.focus,
{
}

/// LT-24: `clear_links(p)` removes `p`'s links and no other.
pub proof fn lemma_lt24_clear_links_removes_own_links_only(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    x: Link,
)
    requires
        clear_links_post(m, m2, p),
    ensures
        m2.links.contains(x) <==> m.links.contains(x) && !touches(x, p),
        m2.nodes == m.nodes,
        m2.focus == m.focus,
{
}

/// LT-24: `clear_incoming(g)` removes exactly the target links whose
/// target is `g`.
pub proof fn lemma_lt24_clear_incoming_removes_incoming_only(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    x: Link,
)
    requires
        clear_incoming_post(m, m2, g),
    ensures
        m2.links.contains(x) <==> m.links.contains(x) && !(x is Target && x->Target_to == g),
        m2.nodes == m.nodes,
        m2.focus == m.focus,
{
}

/// LT-10: a stale `NodeId` never resolves again. An ID that an edit of
/// this workspace retired names no node.
pub proof fn lemma_lt10_retired_id_never_resolves(w: WorkspaceModel, n: NodeId)
    requires
        w.wf(),
        w.retired.contains(n),
    ensures
        !w.now.nodes.contains_key(n),
{
}

/// LT-10: every edit retires each node it removes, and keeps every ID
/// that was retired. Each public edit's result is one of these workspaces,
/// so with [`lemma_lt10_retired_id_never_resolves`] an ID that has stopped
/// naming a node never names one again, whatever edits follow.
pub proof fn lemma_lt10_removed_node_is_retired(
    w: WorkspaceModel,
    now: LayoutModel,
    n: NodeId,
    new_panels: nat,
    closed: Seq<ClosedPanel>,
    split: NodeId,
)
    requires
        w.retired.contains(n) || (w.now.nodes.contains_key(n) && !now.nodes.contains_key(n)),
    ensures
        pushed(w, now, new_panels, closed).retired.contains(n),
        pushed_many(w, now, new_panels, closed).retired.contains(n),
        replaced(w, now).retired.contains(n),
        resized(w, now, split).retired.contains(n),
        undone(w, now).retired.contains(n),
        redone(w, now).retired.contains(n),
{
}

/// LT-36: `undo` makes the arrangement equal to the top entry of the undo
/// stack up to a renaming of its nodes. The restored arrangement is well
/// formed, it has the entry's panels with their facts and marks, none of
/// its node IDs was live or retired before, every node of the arrangement
/// it replaced is retired, that arrangement is on top of the redo stack,
/// and the panel counter has not moved, so no `PanelId` is reused (WF-9).
pub proof fn lemma_lt36_undo_restores_top_entry(w: WorkspaceModel, now: LayoutModel, n: NodeId)
    requires
        w.wf(),
        w.undo.len() > 0,
        restored(w, w.undo.last(), now),
    ensures
        now.wf(),
        now.info.dom() == w.undo.last().info.dom(),
        forall|p: PanelId| #[trigger]
            now.info.contains_key(p) ==> now.info[p].facts == w.undo.last().info[p].facts
                && now.info[p].opened_by == w.undo.last().info[p].opened_by,
        now.nodes.contains_key(n) ==> !w.now.nodes.contains_key(n) && !w.retired.contains(n),
        w.now.nodes.contains_key(n) ==> undone(w, now).retired.contains(n),
        undone(w, now).undo == w.undo.drop_last(),
        undone(w, now).redo.len() >= 1,
        undone(w, now).redo.last() == w.now,
        undone(w, now).next_panel == w.next_panel,
{
    let entry = w.undo.last();
    let (f, inv) = choose|f: spec_fn(NodeId) -> NodeId, inv: spec_fn(NodeId) -> NodeId| #[trigger]
        renames(entry, f, inv) && now == rename(entry, f, inv);
    lemma_rename_wf(entry, f, inv);
    assert(now.info.dom() =~= entry.info.dom());
}

/// LT-36: `redo` is the mirror image of `undo`: it restores the top entry
/// of the redo stack up to a renaming of its nodes and puts the
/// arrangement it replaced back on top of the undo stack.
pub proof fn lemma_lt36_redo_restores_top_entry(w: WorkspaceModel, now: LayoutModel, n: NodeId)
    requires
        w.wf(),
        w.redo.len() > 0,
        restored(w, w.redo.last(), now),
    ensures
        now.wf(),
        now.info.dom() == w.redo.last().info.dom(),
        now.nodes.contains_key(n) ==> !w.now.nodes.contains_key(n) && !w.retired.contains(n),
        w.now.nodes.contains_key(n) ==> redone(w, now).retired.contains(n),
        redone(w, now).redo == w.redo.drop_last(),
        redone(w, now).undo.len() >= 1,
        redone(w, now).undo.last() == w.now,
        redone(w, now).next_panel == w.next_panel,
{
    let entry = w.redo.last();
    let (f, inv) = choose|f: spec_fn(NodeId) -> NodeId, inv: spec_fn(NodeId) -> NodeId| #[trigger]
        renames(entry, f, inv) && now == rename(entry, f, inv);
    lemma_rename_wf(entry, f, inv);
    assert(now.info.dom() =~= entry.info.dom());
}

/// LT-35: an edit records the panel that has focus afterwards in the jump
/// list exactly when it shows a room, thread or space whose key differs
/// from the entry before the position. Its facts are then written at the
/// position, the entries after it are dropped, the list keeps its bound,
/// and the position is past the new entry.
pub proof fn lemma_lt35_focus_is_recorded(jumps: Seq<PanelFacts>, at: nat, now: LayoutModel)
    requires
        at <= jumps.len(),
        jumps.len() <= JUMPS_MAX,
    ensures
        ({
            let facts = now.info[now.focused_panel()].facts;
            let j2 = jumps_after(jumps, at, now);
            let at2 = jump_at_after(jumps, at, now);
            &&& at2 <= j2.len() <= JUMPS_MAX
            &&& if jump_records(jumps, at, facts) {
                &&& at2 == j2.len()
                &&& at2 >= 1
                &&& j2[at2 - 1] == facts
                &&& (at < JUMPS_MAX ==> j2 == jumps.take(at as int).push(facts))
            } else {
                j2 == jumps && at2 == at
            }
        }),
{
}

/// LT-23: a dock that `dock_extents` does not draw hides its tab groups,
/// and one it draws does not hide them: the two reads agree, with a zoom
/// too, for every group but the zoomed one (amended 2026-12-19, L2-6: it
/// required no zoom, and stepped round the disagreement). The zoomed group
/// is drawn in full and in no dock
/// ([`lemma_lt23_a_zoom_draws_no_dock`]).
pub proof fn lemma_lt23_dock_extents_agree_with_draw_state(
    m: LayoutModel,
    g: NodeId,
    win_em: nat,
    win_lines: nat,
)
    requires
        m.wf(),
        m.is_group(g),
        m.nodes[g].region !is Centre,
        m.zoomed != Some(g),
    ensures
        dock_extent(m, m.nodes[g].region, win_em, win_lines).size == 0 <==> draw_state(
            m,
            g,
            win_em,
            win_lines,
        ) is Hidden,
{
}

/// LT-23: without a zoom, an auto-hide dock, and a shown dock that yields,
/// is drawn exactly when the model's focus is in it, and then as an
/// overlay. A shown dock that does not yield is drawn beside the centre at
/// its stored size. (Amended 2026-12-19, L2-6: the zoom is now a
/// condition; with one, no dock is drawn,
/// [`lemma_lt23_a_zoom_draws_no_dock`].)
pub proof fn lemma_lt23_overlay_dock_is_drawn_with_focus(
    m: LayoutModel,
    d: Region,
    win_em: nat,
    win_lines: nat,
)
    requires
        m.wf(),
        d !is Centre,
        m.zoomed is None,
    ensures
        m.dock_visibility[d] is AutoHide || yields(m, d, win_em, win_lines) ==> (dock_extent(
            m,
            d,
            win_em,
            win_lines,
        ).size > 0 <==> m.nodes[m.focus].region == d) && (dock_extent(m, d, win_em, win_lines).size
            > 0 ==> dock_extent(m, d, win_em, win_lines).overlay),
        m.dock_visibility[d] is Shown && !yields(m, d, win_em, win_lines) ==> dock_extent(
            m,
            d,
            win_em,
            win_lines,
        ) == (DockExtent { size: m.dock_size[d] as u32, overlay: false }),
        m.dock_visibility[d] is Hidden ==> dock_extent(m, d, win_em, win_lines).size == 0,
{
}

/// LT-23, D17: while a group is zoomed, no dock is drawn and none takes
/// space from the centre, whatever its visibility and wherever focus is;
/// the zoomed group itself, in the centre or in a dock, is drawn in full
/// (it fills the window, so it is drawn in no dock's band). Stated in
/// literal values, apart from `dock_extent`'s own clause.
pub proof fn lemma_lt23_a_zoom_draws_no_dock(m: LayoutModel, d: Region, win_em: nat, win_lines: nat)
    requires
        m.wf(),
        d !is Centre,
        m.zoomed is Some,
    ensures
        dock_extent(m, d, win_em, win_lines) == (DockExtent { size: 0, overlay: false }),
        dock_takes(m, d, win_em, win_lines) == 0,
        draw_state(m, m.zoomed.unwrap(), win_em, win_lines) is Full,
{
}

/// LT-23, the case of finding L2-6 of the audit of 2026-12-16, in values:
/// a left dock shown at 28 em, a centre group zoomed, a window of 200 by
/// 60. The left dock is not drawn; the same workspace without the zoom
/// draws it beside the centre at 28 em, since 200 em leaves the centre
/// more than its 30.
pub proof fn lemma_lt23_a_zoom_hides_a_shown_dock_in_values(m: LayoutModel)
    requires
        m.wf(),
        m.dock_visibility[Region::Left] is Shown,
        m.dock_size[Region::Left] == 28,
        m.zoomed is Some,
        m.nodes[m.zoomed.unwrap()].region is Centre,
    ensures
        dock_extent(m, Region::Left, 200, 60) == (DockExtent { size: 0, overlay: false }),
        dock_extent(LayoutModel { zoomed: None, ..m }, Region::Left, 200, 60) == (DockExtent {
            size: 28,
            overlay: false,
        }),
{
}

/// LT-23: docks yield only when the centre would otherwise get less than
/// `CENTRE_MIN`, the right dock first, and no more of them than needed.
/// With the docks that are drawn beside it, the centre keeps its minimum
/// width and height whenever the window itself has them. The left dock
/// yields only when it alone leaves the centre too narrow, and then the
/// right dock, if shown, has yielded too. A dock that yields would not
/// have fitted.
pub proof fn lemma_lt23_docks_yield_only_when_needed(m: LayoutModel, win_em: nat, win_lines: nat)
    requires
        m.wf(),
    ensures
        win_em >= CENTRE_MIN_EM ==> win_em - dock_takes(m, Region::Left, win_em, win_lines)
            - dock_takes(m, Region::Right, win_em, win_lines) >= CENTRE_MIN_EM,
        win_lines >= CENTRE_MIN_LINES ==> win_lines - dock_takes(
            m,
            Region::Bottom,
            win_em,
            win_lines,
        ) >= CENTRE_MIN_LINES,
        yields(m, Region::Left, win_em, win_lines) && m.dock_visibility[Region::Right] is Shown
            ==> yields(m, Region::Right, win_em, win_lines),
        yields(m, Region::Right, win_em, win_lines) ==> win_em < shown_size(m, Region::Left)
            + shown_size(m, Region::Right) + CENTRE_MIN_EM,
        yields(m, Region::Left, win_em, win_lines) ==> win_em < m.dock_size[Region::Left]
            + CENTRE_MIN_EM,
        yields(m, Region::Bottom, win_em, win_lines) ==> win_lines < m.dock_size[Region::Bottom]
            + CENTRE_MIN_LINES,
{
}

/// LT-32: after `close_account(a)` no live panel names account `a` alone,
/// exactly the panels that did are gone, and the panels that span all
/// accounts or name none are where they were with their facts.
pub proof fn lemma_lt32_no_panel_of_the_account_remains(
    m: LayoutModel,
    m2: LayoutModel,
    a: AcctRef,
    next: nat,
    next2: nat,
    start_key: ContextKey,
    q: PanelId,
)
    requires
        close_account_post(m, m2, a, next, next2, start_key),
    ensures
        m2.info.contains_key(q) ==> !bound_to(m2.info[q].facts, a),
        m.info.contains_key(q) && bound_to(m.info[q].facts, a) ==> !m2.info.contains_key(q),
        m.info.contains_key(q) && !bound_to(m.info[q].facts, a) ==> m2.info.contains_key(q)
            && m2.info[q].facts == m.info[q].facts && m2.info[q].group == m.info[q].group,
{
}

/// LT-32, LT-20, LT-30: a removed account takes no other account's preview
/// or thread panel with it. The panel `q` that stays and that `opener`
/// opened keeps its mark while `opener` stays, and has none when `opener`
/// was the removed account's.
pub proof fn lemma_lt32_other_accounts_keep_their_marks(
    m: LayoutModel,
    m2: LayoutModel,
    a: AcctRef,
    next: nat,
    next2: nat,
    start_key: ContextKey,
    q: PanelId,
    opener: PanelId,
    kind: OpenedAs,
)
    requires
        close_account_post(m, m2, a, next, next2, start_key),
        m.info.contains_key(q),
        !bound_to(m.info[q].facts, a),
        m.info.contains_key(opener),
        m.info[q].opened_by == Some((opener, kind)),
    ensures
        m2.info[q].opened_by == (if bound_to(m.info[opener].facts, a) {
            None
        } else {
            Some((opener, kind))
        }),
{
}

/// LT-31, LT-20: to send as another account whose timeline of the room is
/// open already focuses that panel and changes no panel's record, so a
/// preview that is found stays one.
pub proof fn lemma_lt31_an_open_panel_is_only_focused(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    facts: PanelFacts,
    q: PanelId,
    r: PanelId,
    next: nat,
)
    requires
        m.wf(),
        found(m, facts.context) == Some(q),
        replace_context_post(m, m2, p, facts, r, next),
    ensures
        r == q,
        m2.info == m.info,
        m2.links == m.links,
        m2.focused_panel() == q,
{
    lemma_jumped_to_is(m, m2, q);
}

/// LT-32: after `close_account(a)` neither the closed list nor the jump
/// list has an entry of account `a`, and the undo and redo stacks are
/// empty, so no undo brings back a panel of the removed account.
pub proof fn lemma_lt32_histories_forget_the_account(
    w: WorkspaceModel,
    now: LayoutModel,
    a: AcctRef,
    next: nat,
    i: int,
)
    ensures
        account_closed(w, now, a, next).undo.len() == 0,
        account_closed(w, now, a, next).redo.len() == 0,
        0 <= i < account_closed(w, now, a, next).closed.len() ==> !bound_to(
            account_closed(w, now, a, next).closed[i].facts,
            a,
        ),
        0 <= i < keep(w.jumps, facts_not_of(a)).len() ==> !bound_to(
            keep(w.jumps, facts_not_of(a))[i],
            a,
        ),
{
    let c = keep(w.closed, entry_not_of(a));
    if 0 <= i < c.len() {
        assert(c.contains(c[i]));
        super::util::lemma_keep_contains(w.closed, entry_not_of(a), c[i]);
    }
    let j = keep(w.jumps, facts_not_of(a));
    if 0 <= i < j.len() {
        assert(j.contains(j[i]));
        super::util::lemma_keep_contains(w.jumps, facts_not_of(a), j[i]);
    }
}

/// LT-34: `reopen_closed` removes the front of the closed list, and then
/// behaves as an open of its key: it focuses a panel that already shows
/// the context, and otherwise makes one in its recorded group at its
/// recorded index when that group is still a live tab group (in place of
/// a start panel there), and else in the centre's most recent group.
pub proof fn lemma_lt34_reopen_lands_in_recorded_place(
    w: WorkspaceModel,
    now: LayoutModel,
    created: bool,
    entries: Seq<ClosedPanel>,
)
    requires
        w.now.wf(),
        w.closed.len() > 0,
    ensures
        reopened(w, now, created, entries).closed == (if created {
            closed_all(w.closed.drop_first(), entries)
        } else {
            w.closed.drop_first()
        }),
        ({
            let e = w.closed[0];
            let plan = summon_plan(w.now, e.facts, Some((e.group, e.index)));
            &&& found(w.now, e.facts.context) is Some ==> plan is Focus
            &&& found(w.now, e.facts.context) is None && w.now.is_group(e.group) ==> (
            plan matches OpenPlan::TabAt(g, idx) && g == e.group && (e.index <= w.now.tabs(
                e.group,
            ).len() ==> idx == e.index)) || (plan matches OpenPlan::Replace(s)
                && w.now.info[s].group == e.group)
            &&& found(w.now, e.facts.context) is None && !w.now.is_group(e.group) ==> plan
                == land_in(w.now, default_group(w.now), OpenKind::Target)
        }),
{
    let e = w.closed[0];
    if w.now.is_group(e.group) {
        w.now.lemma_node(e.group);
        w.now.lemma_tab(e.group, 0);
    }
}

/// The first element of `s` that meets `pred` is the one at `k`, when none
/// before it does.
proof fn lemma_first_such_at<T>(s: Seq<T>, pred: spec_fn(T) -> bool, k: int)
    requires
        0 <= k < s.len(),
        pred(s[k]),
        forall|j: int| 0 <= j < k ==> !pred(#[trigger] s[j]),
    ensures
        first_such(s, pred) == Some(s[k]),
{
    lemma_first_such(s, pred);
}

/// LT-35: where `jump` leaves the position. It is always at an entry of the
/// list; back moves it by at most one, forward by exactly one. Back finds
/// nothing only with no entry before the current one, and forward only with
/// none after it. Amended 2026-12-22 for D205: until then back always moved
/// the position by one.
pub proof fn lemma_lt35_jump_moves_at_most_one_step(w: WorkspaceModel, back: bool)
    requires
        w.jump_at <= w.jumps.len(),
    ensures
        match jump_to(w, back) {
            Some(at) => 1 <= at <= w.jumps.len() && (if back {
                at == w.jump_at || at + 1 == w.jump_at
            } else {
                at == w.jump_at + 1
            }),
            None => if back {
                w.jump_at <= 1
            } else {
                w.jump_at == w.jumps.len()
            },
        },
{
}

/// LT-35 (D205), said over panels: back leads to the room last looked at.
/// When every panel that shows the current entry's context is behind
/// another tab of its group, or there is no such panel, back goes to that
/// entry, also when it is the only one.
pub proof fn lemma_lt35_back_leads_to_the_room_last_looked_at(w: WorkspaceModel)
    requires
        w.wf(),
        w.jump_at >= 1,
        forall|q: PanelId| #[trigger]
            w.now.info.contains_key(q) && w.now.info[q].facts.context == w.jumps[w.jump_at
                - 1].context ==> w.now.tabs(
                w.now.info[q].group,
            )[w.now.nodes[w.now.info[q].group].kind->active as int] != q,
    ensures
        jump_to(w, true) == Some(w.jump_at),
{
    let m = w.now;
    let key = w.jumps[w.jump_at - 1].context;
    if in_front(m, key) {
        let g = choose|g: NodeId| #[trigger]
            m.is_group(g) && m.info[m.tabs(g)[m.nodes[g].kind->active as int]].facts.context == key;
        m.lemma_node(g);
    }
}

/// LT-35 (D205), said over panels: a room that is in front is not gone back
/// to. When panel `q` shows the current entry's context and is the active
/// tab of its group, be that group focused or not, back goes to the entry
/// before it, and nowhere when there is none.
pub proof fn lemma_lt35_back_passes_the_room_in_front(w: WorkspaceModel, q: PanelId)
    requires
        w.wf(),
        w.jump_at >= 1,
        w.now.info.contains_key(q),
        w.now.info[q].facts.context == w.jumps[w.jump_at - 1].context,
        w.now.tabs(w.now.info[q].group)[w.now.nodes[w.now.info[q].group].kind->active as int] == q,
    ensures
        w.jump_at == 1 ==> jump_to(w, true) is None,
        w.jump_at >= 2 ==> jump_to(w, true) == Some((w.jump_at - 1) as nat),
{
    w.now.lemma_panel(q);
}

/// LT-35 (D205): going back twice goes one entry further, so back never
/// stays where it is. A jump, in either direction, puts the entry it went
/// to in front; the next back leads to the entry before that one, and
/// nowhere when it was the first.
pub proof fn lemma_lt35_back_again_goes_one_further(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    back: bool,
    p: PanelId,
)
    requires
        w.wf(),
        w2.wf(),
        jump_contract(w, w2, back, p),
    ensures
        w2.now.focused_panel() == p,
        w2.now.info[p].facts.context == w.jumps[w2.jump_at - 1].context,
        w2.jump_at == 1 ==> jump_to(w2, true) is None,
        w2.jump_at >= 2 ==> jump_to(w2, true) == Some((w2.jump_at - 1) as nat),
{
}

/// LT-60, said by two jumps: a step one way opens the way for the other. A
/// jump back that went past the current entry leaves a way forward, and
/// after a jump forward there is a way back exactly when an entry was behind
/// the position before it: the entry it came from.
pub proof fn lemma_lt60_a_step_opens_the_way_it_came(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    back: bool,
    p: PanelId,
)
    requires
        w.wf(),
        w2.wf(),
        jump_contract(w, w2, back, p),
    ensures
        back && w2.jump_at != w.jump_at ==> jump_to(w2, false) == Some(w.jump_at),
        !back ==> (jump_to(w2, true) is Some <==> w.jump_at >= 1),
        !back && w.jump_at >= 1 ==> jump_to(w2, true) == Some(w.jump_at),
{
}

/// LT-35 (D205), over tabs and the focus history: a closed room comes back
/// as the preview. `u`, tab `i` of centre group `g`, is `n`'s preview; no
/// tab before it in `g` is a preview, and no tab of a centre group that had
/// focus after `g` had. A jump to a context that no panel shows puts the
/// new panel where `u` stood, active, focused and as `n`'s preview. `g` has
/// as many tabs as before, `u` is the only panel that left, every other
/// preview is one still while its opener is there, and every dock is as it
/// was.
pub proof fn lemma_lt35_a_closed_room_comes_back_as_the_preview(
    m: LayoutModel,
    m2: LayoutModel,
    facts: PanelFacts,
    p: PanelId,
    next: nat,
    k: int,
    g: NodeId,
    i: int,
    u: PanelId,
    n: PanelId,
)
    requires
        m.wf(),
        forall|q: PanelId| #[trigger]
            m.info.contains_key(q) ==> m.info[q].facts.context != facts.context,
        0 <= k < m.mru.len(),
        m.mru[k] == g,
        m.nodes[g].region is Centre,
        0 <= i < m.tabs(g).len(),
        m.tabs(g)[i] == u,
        m.info[u].opened_by == Some((n, OpenedAs::Preview)),
        n != u,
        forall|x: int|
            0 <= x < i ==> !super::describe::is_preview_mark(
                m.info[#[trigger] m.tabs(g)[x]].opened_by,
            ),
        forall|j: int, x: int|
            #![trigger m.tabs(m.mru[j])[x]]
            0 <= j < k && m.nodes[m.mru[j]].region is Centre && 0 <= x < m.tabs(m.mru[j]).len()
                ==> !super::describe::is_preview_mark(m.info[m.tabs(m.mru[j])[x]].opened_by),
        jump_post(m, m2, facts, p, next),
    ensures
        jump_plan(m, facts) == OpenPlan::Replace(u),
        !m.info.contains_key(p),
        m2.info.dom() == m.info.dom().remove(u).insert(p),
        m2.tabs(g) == m.tabs(g).update(i, p),
        m2.info[p].facts == facts,
        m2.info[p].group == g,
        m2.info[p].opened_by == Some((n, OpenedAs::Preview)),
        m2.focus == g,
        m2.focused_panel() == p,
        forall|q: PanelId| #[trigger]
            m.info.contains_key(q) && q != u ==> m2.info[q].facts == m.info[q].facts
                && m2.info[q].group == m.info[q].group && (m.info[q].opened_by is Some
                && m.info[q].opened_by.unwrap().0 != u ==> m2.info[q].opened_by
                == m.info[q].opened_by),
        m2.dock_size == m.dock_size,
        m2.dock_visibility == m.dock_visibility,
        forall|d: NodeId| #[trigger]
            m.nodes.contains_key(d) && m.nodes[d].region !is Centre ==> m2.nodes[d] == m.nodes[d],
{
    m.lemma_node(g);
    let pr = replaceable_preview(m);
    lemma_first_such_at(m.tabs(g), pr, i);
    let hp = holds_a_preview(m);
    assert forall|j: int| 0 <= j < k implies !hp(#[trigger] m.mru[j]) by {
        let h = m.mru[j];
        if hp(h) {
            lemma_first_such(m.tabs(h), pr);
        }
    }
    lemma_first_such_at(m.mru, hp, k);
    assert forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && q != u && m.info[q].opened_by is Some
            && m.info[q].opened_by.unwrap().0 != u implies m2.info[q].opened_by
        == m.info[q].opened_by by {
        assert(m.mark_ok(q)) by {
            reveal(LayoutModel::marks_wf);
        }
    }
}

/// LT-35: without a preview in a centre group that has had focus, a closed
/// room comes back as it did before D205: no panel but a start panel
/// leaves, and the new panel has no mark and is focused in the centre's
/// most recent group, `g`. So a preview in a dock is not replaced, and one
/// in a group that never had focus is not either.
pub proof fn lemma_lt35_without_a_preview_a_closed_room_is_a_tab(
    m: LayoutModel,
    m2: LayoutModel,
    facts: PanelFacts,
    p: PanelId,
    next: nat,
    k: int,
    g: NodeId,
)
    requires
        m.wf(),
        forall|q: PanelId| #[trigger]
            m.info.contains_key(q) ==> m.info[q].facts.context != facts.context && (m.panel_region(
                q,
            ) is Centre && m.mru.contains(m.info[q].group) ==> !super::describe::is_preview_mark(
                m.info[q].opened_by,
            )),
        0 <= k < m.mru.len(),
        m.mru[k] == g,
        m.nodes[g].region is Centre,
        forall|j: int| 0 <= j < k ==> m.nodes[#[trigger] m.mru[j]].region !is Centre,
        jump_post(m, m2, facts, p, next),
    ensures
        !m.info.contains_key(p),
        m2.info[p].facts == facts,
        m2.info[p].group == g,
        m2.info[p].opened_by is None,
        m2.focused_panel() == p,
        forall|q: PanelId| #[trigger]
            m.info.contains_key(q) && m.info[q].facts.role !is Start ==> m2.info.contains_key(q),
{
    let pr = replaceable_preview(m);
    let hp = holds_a_preview(m);
    lemma_first_such(m.mru, hp);
    if let Some(h) = first_such(m.mru, hp) {
        lemma_first_such(m.tabs(h), pr);
        let x = choose|x: int| 0 <= x < m.tabs(h).len() && pr(#[trigger] m.tabs(h)[x]);
        m.lemma_tab(h, x);
    }
    m.lemma_node(g);
    lemma_first_such_at(
        m.mru,
        super::pick::pick_pred(m.nodes, Some(Region::Centre), None, false),
        k,
    );
}

/// LT-35: a room that is open is only focused, wherever a preview is. The
/// panels, their marks and the links are as they were, and the panel that
/// has focus then showed the context before.
pub proof fn lemma_lt35_an_open_room_is_only_focused(
    m: LayoutModel,
    m2: LayoutModel,
    facts: PanelFacts,
    p: PanelId,
    next: nat,
    q: PanelId,
)
    requires
        m.wf(),
        m.info.contains_key(q),
        m.info[q].facts.context == facts.context,
        jump_post(m, m2, facts, p, next),
    ensures
        m.info.contains_key(p),
        m.info[p].facts.context == facts.context,
        m2.info == m.info,
        m2.links == m.links,
        m2.focused_panel() == p,
{
}

/// LT-35 against LT-20: a jump that takes a preview's place is a preview
/// open from the panel whose preview it is, and then a focus on the group
/// it landed in. So a room that comes back stands where a click in the
/// navigator would have put it, and the next click replaces it.
pub proof fn lemma_lt35_a_jump_is_a_preview_open_and_a_focus(
    m: LayoutModel,
    m1: LayoutModel,
    facts: PanelFacts,
    u: PanelId,
    n: PanelId,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        jump_place(m, facts.context) == Some(u),
        m.info[u].opened_by == Some((n, OpenedAs::Preview)),
        open_post(m, m1, n, facts, OpenKind::Preview, p, next),
    ensures
        open_plan(m, n, facts, OpenKind::Preview) == OpenPlan::Replace(u),
        m1.info[p].group == m.info[u].group,
        jump_post(m, refocus(m1, m1.info[p].group), facts, p, next),
{
    let pr = replaceable_preview(m);
    let hp = holds_a_preview(m);
    lemma_first_such(m.mru, hp);
    let g = first_such(m.mru, hp).unwrap();
    lemma_first_such(m.tabs(g), pr);
    let x = choose|x: int| 0 <= x < m.tabs(g).len() && #[trigger] m.tabs(g)[x] == u;
    m.lemma_tab(g, x);
    lemma_lt20_next_preview_replaces_preview(m, n, facts, u);
    let m2 = refocus(m1, m1.info[p].group);
    let giver = timeline_replaced(m, u, facts);
    assert forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && m2.info.contains_key(q) implies m2.info[q].opened_by
        == mark_given(m.info[q].opened_by, giver, p, m2) by {
        reveal(LayoutModel::marks_unique);
    }
    lemma_repair_marks(m1, m2, m.links, None, None, false);
}

/// LT-35, D205's own example: back from the settings leads to the room they
/// replaced. The dock's one tab is the navigator `n`; the centre's one tab
/// is the settings, `s`, its preview, with focus. Room `a` and then room
/// `b` were looked at, and no panel shows either. Back brings `b` to where
/// the settings were, as the navigator's preview, in one tab still, with
/// the position where it was; the settings are the panel closed last, and
/// one undo brings back what was on screen. The next back leads to `a`.
pub proof fn lemma_lt35_back_from_the_settings(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    a: PanelFacts,
    b: PanelFacts,
    c: NodeId,
    d: NodeId,
    s: PanelId,
    n: PanelId,
    p: PanelId,
)
    requires
        w.wf(),
        w2.wf(),
        w.jumps == seq![a, b],
        w.jump_at == 2,
        w.now.is_group(c) && w.now.is_group(d) && c != d,
        forall|g: NodeId| #[trigger] w.now.is_group(g) ==> g == c || g == d,
        w.now.nodes[c].region is Centre && w.now.nodes[d].region is Left,
        w.now.tabs(c) == seq![s],
        w.now.tabs(d) == seq![n],
        w.now.mru == seq![c, d],
        w.now.info[s].opened_by == Some((n, OpenedAs::Preview)),
        w.now.info[s].facts.role !is Start,
        w.now.info[s].facts.context != a.context && w.now.info[s].facts.context != b.context,
        w.now.info[n].facts.context != a.context && w.now.info[n].facts.context != b.context,
        jump_contract(w, w2, true, p),
    ensures
        w2.now.tabs(c) == seq![p],
        w2.now.tabs(d) == seq![n],
        w2.now.info[p].facts == b,
        w2.now.info[p].opened_by == Some((n, OpenedAs::Preview)),
        w2.now.focused_panel() == p,
        w2.jumps == seq![a, b],
        w2.jump_at == 2,
        w2.closed.len() >= 1 && w2.closed[0].facts == w.now.info[s].facts,
        w2.undo.last() == w.now,
        jump_to(w2, true) == Some(1nat),
{
    let m = w.now;
    assert forall|q: PanelId| #[trigger] m.info.contains_key(q) implies q == s || q == n by {
        m.lemma_panel(q);
    }
    m.lemma_node(c);
    m.lemma_node(d);
    let e = close_entry(m, s).unwrap();
    assert(seq![e].drop_last() =~= Seq::<ClosedPanel>::empty());
}

/// LT-31: `replace_context` gives the panel set `old - p + n` for the
/// fresh panel `n`, which has the new facts and sits in `p`'s group at
/// `p`'s tab index. Every other panel keeps its facts and its group, and
/// focus stays where it was.
pub proof fn lemma_lt31_replace_swaps_one_panel(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    n: PanelId,
    facts: PanelFacts,
    next: nat,
    q: PanelId,
)
    requires
        m.wf(),
        m.info.contains_key(p),
        replaced_post(m, m2, p, n, facts, next),
    ensures
        !m.info.contains_key(n),
        n.spec_raw() == next,
        m2.info.dom() == m.info.dom().remove(p).insert(n),
        m2.info[n].facts == facts,
        m2.info[n].group == m.info[p].group,
        m2.tabs(m.info[p].group) == m.tabs(m.info[p].group).update(
            m.tabs(m.info[p].group).index_of(p),
            n,
        ),
        m2.nodes[m.info[p].group].kind->active == m.nodes[m.info[p].group].kind->active,
        m.info.contains_key(q) && q != p ==> m2.info.contains_key(q) && m2.info[q].facts
            == m.info[q].facts && m2.info[q].group == m.info[q].group,
        m2.focus == m.focus,
{
    let s = swapped(m, p, n, facts);
    assert(m2.info.dom() =~= s.info.dom());
    assert(s.info.dom() =~= m.info.dom().remove(p).insert(n));
    assert(s.info.contains_key(n));
    if m.info.contains_key(q) && q != p {
        assert(s.info.contains_key(q));
        assert(m2.info.dom().contains(q));
    }
}

/// LT-31: after `replace_context` every link is a link of the old
/// arrangement with its ends that were `p` rewritten to name `n`, and
/// every mark is a mark of the old arrangement rewritten the same way, or
/// was dropped. No link and no mark names `p`.
pub proof fn lemma_lt31_links_and_marks_name_the_successor(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    n: PanelId,
    facts: PanelFacts,
    next: nat,
    l: Link,
    q: PanelId,
)
    requires
        m.wf(),
        m.info.contains_key(p),
        replaced_post(m, m2, p, n, facts, next),
    ensures
        m2.links.contains(l) ==> exists|l0: Link|
            m.links.contains(l0) && #[trigger] swap_link(l0, p, n) == l,
        m2.info.contains_key(q) && q != n ==> m2.info[q].opened_by is None || m2.info[q].opened_by
            == swap_opener(m.info[q].opened_by, p, n),
        m2.info[n].opened_by is None || m2.info[n].opened_by == swap_opener(
            m.info[p].opened_by,
            p,
            n,
        ),
{
    let s = swapped(m, p, n, facts);
    assert(m2.info.dom() =~= s.info.dom());
    assert(s.info.contains_key(n));
    assert(m2.info.dom().contains(n));
    if m2.links.contains(l) {
        let l1 = choose|l1: Link|
            s.links.contains(l1) && #[trigger] repaired_link(m2, l1, None, None, false) == Some(l);
        assert(l1 == l);
    }
    if m2.info.contains_key(q) && q != n {
        assert(s.info.contains_key(q));
    }
}

/// The arrangement loaded from a description has the description's nodes,
/// roots, docks, panels, links and focus, and no zoom.
proof fn lemma_loaded_parts(m: LayoutModel, d: LayoutSpec)
    requires
        loaded_now(m, d),
    ensures
        m == (LayoutModel { mru: m.mru, ..described(d) }),
{
}

/// LT-12: a restored workspace starts with no zoom and empty histories,
/// and its panel counter is past every panel: one more than the largest
/// `PanelId` present. Its marks are those the description gives
/// (`lemma_lt12_marks_are_kept`): since D110 a preview is restored as a
/// preview, so this lemma no longer says that no panel is marked
/// `Preview`.
pub proof fn lemma_lt12_restored_workspace_starts_clean(
    w: WorkspaceModel,
    d: LayoutSpec,
    start: ContextKey,
    p: PanelId,
)
    requires
        loaded(w, d, start),
        w.now.info.contains_key(p),
    ensures
        w.now.zoomed is None,
        w.undo.len() == 0,
        w.redo.len() == 0,
        w.closed.len() == 0,
        w.jumps.len() == 0,
        w.next_panel == panel_count(d),
        p.spec_raw() < w.next_panel,
        w.start == start,
{
    lemma_loaded_parts(w.now, d);
}

/// LT-12: marks are kept as given (D110): a panel is marked `Thread`
/// exactly when its description names a timeline, then with that
/// timeline; it is marked `Preview` exactly when its description names
/// a navigation panel whose preview it is, then with that panel; and it
/// is unmarked when its description names neither.
pub proof fn lemma_lt12_marks_are_kept(m: LayoutModel, d: LayoutSpec, r: Region, i: int)
    requires
        refs_ok(d),
        loaded_now(m, d),
        0 <= i < region_desc(d, r).panels.len(),
    ensures
        ({
            let p = panel_id(panel_base(d, r) + i);
            let x = region_desc(d, r).panels[i];
            &&& m.info.contains_key(p)
            &&& m.info[p].facts == x.facts
            &&& m.info[p].opened_by == (match (x.thread_of, x.preview_of) {
                (Some(t), _) => Some((panel_of(d, t), OpenedAs::Thread)),
                (None, Some(n)) => Some((panel_of(d, n), OpenedAs::Preview)),
                (None, None) => None,
            })
        }),
{
    lemma_loaded_parts(m, d);
    let k = panel_base(d, r) + i;
    assert(panel_region_of(d, k) == r);
    assert(panel_id(k).spec_raw() == k);
}

/// LT-12: the arrangement loaded from a description is determined. When
/// the description gives no focus history, the default one is the same
/// whichever reading orders are read, since each region has one (LT-21).
pub proof fn lemma_lt12_loaded_arrangement_is_determined(
    m1: LayoutModel,
    m2: LayoutModel,
    d: LayoutSpec,
)
    requires
        described(d).core(),
        loaded_now(m1, d),
        loaded_now(m2, d),
    ensures
        m1 == m2,
{
    if d.mru is None {
        let e = described(d);
        let (c1, l1, r1, b1) = choose|
            c: Seq<NodeId>,
            l: Seq<NodeId>,
            r: Seq<NodeId>,
            b: Seq<NodeId>,
        |
            #![trigger default_mru(e.focus, c, l, r, b)]
            {
                &&& is_reading_order(e, Region::Centre, c)
                &&& is_reading_order(e, Region::Left, l)
                &&& is_reading_order(e, Region::Right, r)
                &&& is_reading_order(e, Region::Bottom, b)
                &&& m1 == (LayoutModel { mru: default_mru(e.focus, c, l, r, b), ..e })
            };
        let (c2, l2, r2, b2) = choose|
            c: Seq<NodeId>,
            l: Seq<NodeId>,
            r: Seq<NodeId>,
            b: Seq<NodeId>,
        |
            #![trigger default_mru(e.focus, c, l, r, b)]
            {
                &&& is_reading_order(e, Region::Centre, c)
                &&& is_reading_order(e, Region::Left, l)
                &&& is_reading_order(e, Region::Right, r)
                &&& is_reading_order(e, Region::Bottom, b)
                &&& m2 == (LayoutModel { mru: default_mru(e.focus, c, l, r, b), ..e })
            };
        lemma_lt21_reading_order_is_unique(e, Region::Centre, c1, c2);
        lemma_lt21_reading_order_is_unique(e, Region::Left, l1, l2);
        lemma_lt21_reading_order_is_unique(e, Region::Right, r1, r2);
        lemma_lt21_reading_order_is_unique(e, Region::Bottom, b1, b2);
    }
}

/// LT-37: normalized weights are one per weight, sum to `WEIGHT_TOTAL`, and
/// are each within one unit of the weight's exact share.
pub proof fn lemma_lt37_normalized_weights_are_near_exact_shares(ws: Seq<u32>, r: Seq<u32>, i: int)
    requires
        normalized(ws, r),
        wsum(ws) > 0,
        0 <= i < ws.len(),
    ensures
        r.len() == ws.len(),
        wsum(r) == WEIGHT_TOTAL,
        ({
            let s = wsum(ws);
            let exact = ws[i] as int * WEIGHT_TOTAL as int;
            exact - s < r[i] as int * s <= exact + s
        }),
{
    let s = wsum(ws);
    let exact = ws[i] as int * WEIGHT_TOTAL as int;
    let q = exact / s;
    vstd::arithmetic::div_mod::lemma_fundamental_div_mod(exact, s);
    vstd::arithmetic::div_mod::lemma_mod_bound(exact, s);
    assert(r[i] == share_floor(ws[i], s) || r[i] == share_floor(ws[i], s) + 1);
    assert(s * q == q * s) by (nonlinear_arith);
    assert((q + 1) * s == q * s + s) by (nonlinear_arith);
}

/// LT-37: `shape_only` keeps every panel that shows no room, thread or
/// space, with its facts and its group, and removes every panel that
/// shows one.
pub proof fn lemma_lt37_shape_only_removes_exactly_the_rooms(
    m: LayoutModel,
    m2: LayoutModel,
    next: nat,
    next2: nat,
    key: ContextKey,
    q: PanelId,
)
    requires
        shape_post(m, m2, next, next2, key),
        m.info.contains_key(q),
    ensures
        m2.info.contains_key(q) <==> !(m.info[q].facts.per_room && m.info[q].facts.role !is Start),
        m2.info.contains_key(q) ==> m2.info[q].facts == m.info[q].facts && m2.info[q].group
            == m.info[q].group,
{
}

/// LT-37: `shape_only` gives a centre group left empty one start panel.
pub proof fn lemma_lt37_shape_only_blanks_an_emptied_centre_group(
    m: LayoutModel,
    m2: LayoutModel,
    next: nat,
    next2: nat,
    key: ContextKey,
    g: NodeId,
)
    requires
        m.wf(),
        m2.wf(),
        shape_post(m, m2, next, next2, key),
        m.is_group(g),
        m.nodes[g].region is Centre,
        forall|i: int|
            0 <= i < m.tabs(g).len() ==> shaped_out(m.info[#[trigger] m.tabs(g)[i]].facts),
    ensures
        m2.is_group(g),
        m2.tabs(g).len() == 1,
        m2.info[m2.tabs(g)[0]].facts == start_facts(key),
{
    m2.lemma_node(g);
    m2.lemma_tab(g, 0);
    let q = m2.tabs(g)[0];
    if m.info.contains_key(q) {
        m.lemma_panel(q);
        let i = choose|i: int| 0 <= i < m.tabs(g).len() && m.tabs(g)[i] == q;
        assert(shaped_out(m.info[m.tabs(g)[i]].facts));
    }
    m2.lemma_panel(q);
}

/// LT-37: `shape_only` removes a dock group left empty.
pub proof fn lemma_lt37_shape_only_removes_an_emptied_dock_group(
    m: LayoutModel,
    m2: LayoutModel,
    next: nat,
    next2: nat,
    key: ContextKey,
    g: NodeId,
)
    requires
        m.wf(),
        m2.wf(),
        shape_post(m, m2, next, next2, key),
        m.is_group(g),
        m.nodes[g].region !is Centre,
        forall|i: int|
            0 <= i < m.tabs(g).len() ==> shaped_out(m.info[#[trigger] m.tabs(g)[i]].facts),
    ensures
        !m2.nodes.contains_key(g),
{
    if m2.nodes.contains_key(g) {
        m2.lemma_node(g);
        m2.lemma_tab(g, 0);
        let q = m2.tabs(g)[0];
        if m.info.contains_key(q) {
            m.lemma_panel(q);
            let i = choose|i: int| 0 <= i < m.tabs(g).len() && m.tabs(g)[i] == q;
            assert(shaped_out(m.info[m.tabs(g)[i]].facts));
        }
        m2.lemma_panel(q);
    }
}

/// LT-37: `prune` removes each panel the list names, and keeps every panel
/// it does not name with its facts and its group.
pub proof fn lemma_lt37_prune_removes_exactly_the_named_panels(
    base: LayoutModel,
    m2: LayoutModel,
    d: LayoutSpec,
    unavailable: Seq<PanelRef>,
    next: nat,
    next2: nat,
    key: ContextKey,
    q: PanelId,
)
    requires
        prune_post(base, m2, d, unavailable, next, next2, key),
        base.info.contains_key(q),
    ensures
        forall|i: int|
            0 <= i < unavailable.len() && panel_ref_ok(d, #[trigger] unavailable[i]) && panel_of(
                d,
                unavailable[i],
            ) == q && base.info[q].facts.role !is Start ==> !m2.info.contains_key(q),
        m2.info.contains_key(q) ==> m2.info[q].facts == base.info[q].facts && m2.info[q].group
            == base.info[q].group,
        !m2.info.contains_key(q) ==> exists|i: int|
            0 <= i < unavailable.len() && panel_ref_ok(d, #[trigger] unavailable[i]) && panel_of(
                d,
                unavailable[i],
            ) == q,
{
    assert forall|i: int|
        0 <= i < unavailable.len() && panel_ref_ok(d, #[trigger] unavailable[i]) && panel_of(
            d,
            unavailable[i],
        ) == q && base.info[q].facts.role !is Start implies !m2.info.contains_key(q) by {
        assert(pruned_upto(d, base, unavailable, unavailable.len() as int, q));
    }
}

/// LT-37: `prune` re-normalizes the weights of each split that loses a
/// child. At the step that takes a tab group out of a split that keeps two
/// or more children, the split keeps its other children in order, and
/// their weights are the largest-remainder normalization of the weights
/// they had: they sum to `WEIGHT_TOTAL`, each is the weight's exact share
/// rounded down or one more, and none is smaller than it was.
pub proof fn lemma_lt37_prune_renormalizes_a_split_that_loses_a_child(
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
        prunes_in_order(t, m, m2, victims, next, next2, key),
        0 <= i < victims.len(),
        loses_child(t.mids[i], victims[i]),
    ensures
        ({
            let c = t.mids[i];
            let c2 = t.mids[i + 1];
            let g = c.info[victims[i]].group;
            let s = c.nodes[g].parent.unwrap();
            let rest = c.weights(s).remove(c.children(s).index_of(g));
            &&& c2.is_split(s)
            &&& c2.children(s) == c.children(s).remove(c.children(s).index_of(g))
            &&& normalized(rest, c2.weights(s))
            &&& wsum(c2.weights(s)) == WEIGHT_TOTAL
            &&& forall|k: int| 0 <= k < rest.len() ==> #[trigger] c2.weights(s)[k] >= rest[k]
        }),
{
    assert(prune_step(t, victims, key, i));
    let c = t.mids[i];
    let p = victims[i];
    let g = c.info[p].group;
    let s = c.nodes[g].parent.unwrap();
    c.lemma_panel(p);
    c.lemma_node(g);
    c.lemma_node(s);
    let x = c.children(s).index_of(g);
    assert(0 <= x < c.children(s).len() && c.children(s)[x] == g);
    let rest = c.weights(s).remove(x);
    lemma_wsum_remove(c.weights(s), x);
    lemma_wsum_bound(c.weights(s), x);
    lemma_wsum_bound(rest, 0);
    assert(rest[0] >= MIN_WEIGHT) by {
        if x == 0 {
            assert(rest[0] == c.weights(s)[1]);
        } else {
            assert(rest[0] == c.weights(s)[0]);
        }
    }
    lemma_lt37_renormalized_weights_keep_the_minimum(rest, t.mids[i + 1].weights(s));
}

/// LT-37: a step of `prune` that takes no child from a split that keeps
/// two or more is exactly `close`: nothing is re-weighted.
pub proof fn lemma_lt37_prune_otherwise_closes_as_close(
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
        prunes_in_order(t, m, m2, victims, next, next2, key),
        0 <= i < victims.len(),
        !loses_child(t.mids[i], victims[i]),
    ensures
        close_post(t.mids[i], t.mids[i + 1], victims[i], t.nexts[i], key, t.starts[i]),
        close_frame(t.mids[i], t.mids[i + 1], victims[i]),
{
    assert(prune_step(t, victims, key, i));
}

/// LT-37: `apply_layout` carries the focused panel into the new layout's
/// first centre group: a panel with its facts is made there and focused,
/// and the only panel it can replace is a start panel.
pub proof fn lemma_lt37_apply_layout_carries_the_focused_panel(
    m: LayoutModel,
    m2: LayoutModel,
    facts: PanelFacts,
    first: NodeId,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        m.is_group(first),
        found(m, facts.context) is None,
        summon_post(m, m2, facts, Some((first, usize::MAX)), p, next),
    ensures
        m2.info.contains_key(p),
        m2.info[p].facts == facts,
        m2.info[p].group == first,
        m2.focus == first,
        m2.focused_panel() == p,
        forall|q: PanelId| #[trigger]
            m.info.contains_key(q) && !m2.info.contains_key(q) ==> m.info[q].facts.role is Start,
        forall|q: PanelId| #[trigger]
            m.info.contains_key(q) && m2.info.contains_key(q) ==> m2.info[q].facts
                == m.info[q].facts && m2.info[q].group == m.info[q].group,
{
    m.lemma_node(first);
    m.lemma_tab(first, 0);
}

/// LT-37: `restore_session` loads a session that is well formed as it is
/// written, and rejects nothing.
pub proof fn lemma_lt37_restore_session_keeps_a_sound_session(
    l: WorkspaceModel,
    case: SessionCase,
    rejected: Seq<(Region, LoadError)>,
    d: LayoutSpec,
    f: LayoutSpec,
    start: ContextKey,
)
    requires
        session_restored(l, case, rejected, d, f, start),
        desc_wf(d),
    ensures
        case is AsWritten,
        loaded(l, d, start),
        rejected.len() == 0,
{
}

/// LT-37: when `restore_session` cannot load the session as written, the
/// rejection list names exactly the regions that failed their check. When
/// some region passed, each region the list does not name is the session's
/// region as written, without the thread marks that pointed into a
/// replaced region, and each region it names is the fallback's.
pub proof fn lemma_lt37_restore_session_rejects_exactly_the_failing_regions(
    l: WorkspaceModel,
    case: SessionCase,
    rejected: Seq<(Region, LoadError)>,
    d: LayoutSpec,
    f: LayoutSpec,
    start: ContextKey,
    r: Region,
)
    requires
        session_restored(l, case, rejected, d, f, start),
        !desc_wf(d),
    ensures
        rejects(rejected, r) <==> !kept(passing(d, f), r),
        any_kept(passing(d, f)) ==> (case is Merged || case is Plain) && region_desc(
            merged(d, f, passing(d, f), false),
            r,
        ) == strip_region(
            if rejects(rejected, r) {
                region_desc(f, r)
            } else {
                region_desc(d, r)
            },
            r,
            passing(d, f),
            false,
        ),
{
}

/// LT-37: which cases of `restore_session` a session can reach. With a
/// region that passed its check the workspace is a merge, never the
/// fallback alone or a start panel: the regions that pass are well formed
/// together, so the plain merge always loads. With no such region and a
/// well-formed fallback the workspace is the fallback's. So a single start
/// panel is returned only when no region passed and the fallback itself is
/// not well formed.
pub proof fn lemma_lt37_restore_session_cases(
    l: WorkspaceModel,
    case: SessionCase,
    rejected: Seq<(Region, LoadError)>,
    d: LayoutSpec,
    f: LayoutSpec,
    start: ContextKey,
)
    requires
        session_restored(l, case, rejected, d, f, start),
    ensures
        case is AsWritten <==> desc_wf(d),
        case is Merged || case is Plain <==> !desc_wf(d) && any_kept(passing(d, f)),
        case is Plain ==> desc_wf(merged(d, f, passing(d, f), true)) && loaded(
            l,
            merged(d, f, passing(d, f), true),
            start,
        ),
        case is Fallback <==> !desc_wf(d) && !any_kept(passing(d, f)) && desc_wf(f),
        case is Start <==> !desc_wf(d) && !any_kept(passing(d, f)) && !desc_wf(f),
        desc_wf(f) ==> case !is Start,
{
    if any_kept(passing(d, f)) {
        lemma_lt37_passing_regions_are_sound_together(d, f);
    }
}

/// LT-37: no repair of `restore_session` is silent. A session link that is
/// not in the workspace it returns is named in the report, and so is a
/// focus-history entry that was dropped: the report lists exactly the
/// indices that the merge did not keep.
pub proof fn lemma_lt37_restore_session_reports_what_it_dropped(
    rep: SessionReport,
    d: LayoutSpec,
    f: LayoutSpec,
    i: int,
)
    requires
        reported(rep, d, f),
        rep.case !is AsWritten,
        0 <= i < d.links.len(),
        d.links.len() <= usize::MAX,
    ensures
        rep.dropped_links@.contains(i as usize) <==> !(rep.case is Merged && link_kept(
            d.links[i],
            passing(d, f),
        )),
        rep.focus_dropped <==> !(rep.case is Merged && kept(passing(d, f), d.focus.region)),
{
    let mask = if rep.case is Merged || rep.case is Plain {
        passing(d, f)
    } else {
        (false, false, false, false)
    };
    let plain = !(rep.case is Merged);
    lemma_lt37_dropped_lists_what_failed(d.links, link_stays(mask, plain), i);
}

/// LT-37 (corrected 2026-12-19, L2-5 of the audit of 2026-12-16): when the
/// session's focus was in a replaced region, the merge's focus is a group
/// that can hold focus, in the result's own terms: in the centre, or in a
/// dock the result does not hide (WF-15). It is the first entry of the
/// remaining focus history that is not in a hidden dock; when every
/// remaining entry is in a hidden dock, or none remains, it is the first
/// tab group of the result's centre table. The history begins with it and
/// then holds every other remaining entry, in order, and every session
/// link with both ends kept stays. Written apart from `merged`'s
/// `merge_can_focus` and `first_accepted`: here an entry in a hidden dock
/// is read from the result's tables, and the history by `filter`. The
/// centre tables are no longer than a `Vec` can be, as `fallback_focus`
/// casts an index to `usize` (amended 2026-12-19 after the audit of the
/// frozen spec: without the bound the statement is false of a ghost table
/// longer than `usize::MAX`).
pub proof fn lemma_lt37_focus_falls_back_to_a_group_that_can_hold_it(
    d: LayoutSpec,
    f: LayoutSpec,
    mask: (bool, bool, bool, bool),
)
    requires
        !kept(mask, d.focus.region),
        merged_mru(d, mask).no_duplicates(),
        d.centre.nodes.len() <= usize::MAX,
        f.centre.nodes.len() <= usize::MAX,
    ensures
        ({
            let m = merged(d, f, mask, false);
            let h = merged_mru(d, mask);
            &&& m.focus.region is Centre || region_desc(m, m.focus.region).visibility !is Hidden
            &&& forall|i: int, j: int|
                0 <= j < i < h.len() && (#[trigger] h[i]) == m.focus ==> {
                    &&& (#[trigger] h[j]).region !is Centre
                    &&& region_desc(m, h[j].region).visibility is Hidden
                }
            &&& (forall|i: int| 0 <= i < h.len() ==> (#[trigger] h[i]) != m.focus) ==> {
                &&& m.focus.region is Centre
                &&& forall|i: int|
                    0 <= i < h.len() ==> (#[trigger] h[i]).region !is Centre && region_desc(
                        m,
                        h[i].region,
                    ).visibility is Hidden
                &&& forall|j: int|
                    0 <= j < m.focus.index ==> !((#[trigger] m.centre.nodes[j]) is Tabs)
                &&& (exists|j: int|
                    0 <= j < m.centre.nodes.len() && (#[trigger] m.centre.nodes[j]) is Tabs)
                    ==> m.focus.index < m.centre.nodes.len()
                    && m.centre.nodes[m.focus.index as int] is Tabs
            }
            &&& h.len() == 0 ==> m.mru is None
            &&& h.len() > 0 ==> m.mru is Some && m.mru.unwrap()[0] == m.focus
                && m.mru.unwrap().drop_first() == h.filter(|n: NodeRef| n != m.focus)
            &&& forall|i: int|
                0 <= i < d.links.len() && link_kept(#[trigger] d.links[i], mask)
                    ==> m.links.contains(d.links[i])
        }),
{
    let m = merged(d, f, mask, false);
    let h = merged_mru(d, mask);
    let p = merge_can_focus_pred(d, f, mask);
    let k = first_accepted(h, p, 0);
    lemma_first_accepted(h, p, 0);
    lemma_merged_regions(d, f, mask, false);
    // An entry that cannot hold focus is in a dock the result hides.
    assert forall|n: NodeRef| !(#[trigger] p(n)) implies n.region !is Centre && region_desc(
        m,
        n.region,
    ).visibility is Hidden by {
        lemma_merged_region_desc(d, f, mask, false, n.region);
    }
    assert(m.focus.region is Centre || region_desc(m, m.focus.region).visibility !is Hidden) by {
        if k < h.len() {
            lemma_merged_region_desc(d, f, mask, false, h[k].region);
        }
    }
    assert forall|i: int, j: int| 0 <= j < i < h.len() && (#[trigger] h[i]) == m.focus implies {
        &&& (#[trigger] h[j]).region !is Centre
        &&& region_desc(m, h[j].region).visibility is Hidden
    } by {
        if k < h.len() {
            assert(h[k] == m.focus);
            assert(i == k);
        }
        assert(!p(h[j]));
    }
    if forall|i: int| 0 <= i < h.len() ==> (#[trigger] h[i]) != m.focus {
        if k < h.len() {
            assert(h[k] == m.focus);
        }
        assert(k == h.len());
        assert forall|i: int| 0 <= i < h.len() implies (#[trigger] h[i]).region !is Centre
            && region_desc(m, h[i].region).visibility is Hidden by {
            assert(!p(h[i]));
        }
        lemma_tabs_from(m.centre.nodes, 0);
        assert(m.focus.index as int == tabs_from(m.centre.nodes, 0));
    }
    if h.len() > 0 {
        if k < h.len() {
            assert(m.focus == h[k]);
            lemma_filter_out_one(h, k, |n: NodeRef| n != merged(d, f, mask, false).focus);
            assert(m.mru.unwrap().drop_first() =~= h.remove(k));
        } else {
            assert forall|i: int| 0 <= i < h.len() implies (|n: NodeRef|
                n != merged(d, f, mask, false).focus)(#[trigger] h[i]) by {
                assert(!p(h[i]));
            }
            lemma_filter_keeps_all(h, |n: NodeRef| n != merged(d, f, mask, false).focus);
            assert(m.mru.unwrap().drop_first() =~= h);
        }
    }
    assert forall|i: int|
        0 <= i < d.links.len() && link_kept(#[trigger] d.links[i], mask) implies m.links.contains(
        d.links[i],
    ) by {
        lemma_keep_contains(d.links, link_kept_pred(mask), d.links[i]);
        assert(d.links.contains(d.links[i]));
    }
}

/// LT-37, the case of finding L2-5 of the audit of 2026-12-16, in literal
/// terms: the centre fails its check and the left dock passes; focus was in
/// the centre, and the focus history is a centre group `c`, then a group
/// `g` of the left dock. With the left dock hidden, focus falls to the
/// first tab group of the fallback's centre, the history is that group and
/// then `g`, and a filter link between two panels of the left dock stays.
/// With the left dock set to auto-hide, focus falls to `g`. With a third
/// entry `r` in a right dock the merge keeps and does not hide, after `g`
/// in a hidden left dock, focus falls to `r` and the history is `r`, `g`.
pub proof fn lemma_lt37_a_hidden_dock_keeps_the_links(
    d: LayoutSpec,
    f: LayoutSpec,
    mask: (bool, bool, bool, bool),
    c: NodeRef,
    g: NodeRef,
    r: NodeRef,
    from: PanelRef,
    to: PanelRef,
)
    requires
        !mask.0,
        mask.1,
        d.focus.region is Centre,
        c.region is Centre,
        g.region is Left,
        r.region is Right,
        from.region is Left,
        to.region is Left,
    ensures
        ({
            let m = merged(d, f, mask, false);
            let first = NodeRef {
                region: Region::Centre,
                index: tabs_from(f.centre.nodes, 0) as usize,
            };
            d.mru == Some(seq![c, g]) && d.left.visibility is Hidden ==> {
                &&& m.focus == first
                &&& m.mru == Some(seq![first, g])
                &&& d.links.contains(LinkDesc::Filter { from, to }) ==> m.links.contains(
                    LinkDesc::Filter { from, to },
                )
            }
        }),
        ({
            let m = merged(d, f, mask, false);
            d.mru == Some(seq![c, g]) && d.left.visibility is AutoHide ==> m.focus == g && m.mru
                == Some(seq![g])
        }),
        ({
            let m = merged(d, f, mask, false);
            d.mru == Some(seq![c, g, r]) && d.left.visibility is Hidden && mask.2
                && d.right.visibility !is Hidden ==> m.focus == r && m.mru == Some(seq![r, g])
        }),
{
    let m = merged(d, f, mask, false);
    let p = merge_can_focus_pred(d, f, mask);
    let kp = node_kept_pred(mask);
    let first = NodeRef { region: Region::Centre, index: tabs_from(f.centre.nodes, 0) as usize };
    assert(m.centre.nodes == f.centre.nodes);
    assert(!kp(c) && kp(g));
    assert(seq![c].drop_last() =~= Seq::<NodeRef>::empty());
    assert(keep(Seq::<NodeRef>::empty(), kp) == Seq::<NodeRef>::empty());
    assert(keep(seq![c], kp) == Seq::<NodeRef>::empty());
    assert(seq![c, g].drop_last() =~= seq![c]);
    assert(keep(seq![c, g], kp) =~= seq![g]);
    if d.mru == Some(seq![c, g]) {
        let h = merged_mru(d, mask);
        assert(h == seq![g]);
        if d.left.visibility is Hidden {
            assert(!p(g));
            assert(first_accepted(h, p, 1) == 1);
            assert(first_accepted(h, p, 0) == 1);
            assert(m.focus == first);
            assert(seq![first] + h =~= seq![first, g]);
            if d.links.contains(LinkDesc::Filter { from, to }) {
                lemma_keep_contains(d.links, link_kept_pred(mask), LinkDesc::Filter { from, to });
            }
        }
        if d.left.visibility is AutoHide {
            assert(p(g));
            assert(first_accepted(h, p, 0) == 0);
            assert(seq![g] + h.remove(0) =~= seq![g]);
        }
    }
    if d.mru == Some(seq![c, g, r]) && d.left.visibility is Hidden && mask.2
        && d.right.visibility !is Hidden {
        assert(kp(r));
        assert(seq![c, g, r].drop_last() =~= seq![c, g]);
        assert(keep(seq![c, g, r], kp) =~= seq![g, r]);
        let h = merged_mru(d, mask);
        assert(h == seq![g, r]);
        assert(!p(g));
        assert(p(r));
        assert(first_accepted(h, p, 1) == 1);
        assert(first_accepted(h, p, 0) == 1);
        assert(m.focus == r);
        assert(seq![r] + h.remove(1) =~= seq![r, g]);
    }
}

/// `keep` is `filter`.
proof fn lemma_keep_is_filter<T>(s: Seq<T>, pred: spec_fn(T) -> bool)
    ensures
        keep(s, pred) == s.filter(pred),
    decreases s.len(),
{
    reveal(Seq::filter);
    if s.len() > 0 {
        lemma_keep_is_filter(s.drop_last(), pred);
    }
}

/// Filtering by a predicate that every element satisfies changes nothing.
proof fn lemma_filter_keeps_all<T>(s: Seq<T>, pred: spec_fn(T) -> bool)
    requires
        forall|i: int| 0 <= i < s.len() ==> pred(#[trigger] s[i]),
    ensures
        s.filter(pred) == s,
{
    lemma_keep_is_filter(s, pred);
    lemma_keep_all(s, pred);
}

/// Filtering out the value of entry `k` of a sequence without duplicates
/// removes that entry and nothing else.
proof fn lemma_filter_out_one<T>(s: Seq<T>, k: int, pred: spec_fn(T) -> bool)
    requires
        s.no_duplicates(),
        0 <= k < s.len(),
        forall|x: T| #[trigger] pred(x) == (x != s[k]),
    ensures
        s.filter(pred) == s.remove(k),
    decreases s.len(),
{
    lemma_keep_is_filter(s, pred);
    let t = s.drop_last();
    if k == s.len() - 1 {
        assert forall|i: int| 0 <= i < t.len() implies pred(#[trigger] t[i]) by {
            assert(t[i] == s[i]);
        }
        lemma_keep_all(t, pred);
        assert(s.remove(k) =~= t);
        assert(!pred(s.last()));
    } else {
        assert forall|i: int, j: int| 0 <= i < t.len() && 0 <= j < t.len() && i != j implies t[i]
            != t[j] by {
            assert(t[i] == s[i] && t[j] == s[j]);
        }
        assert(t.no_duplicates());
        assert(t[k] == s[k]);
        lemma_filter_out_one(t, k, pred);
        lemma_keep_is_filter(t, pred);
        assert(s.last() == s[s.len() - 1]);
        assert(pred(s.last()));
        assert(t.remove(k).push(s.last()) =~= s.remove(k));
    }
}

/// `first_accepted` finds the first entry at or after `i` that `pred`
/// accepts.
proof fn lemma_first_accepted(s: Seq<NodeRef>, pred: spec_fn(NodeRef) -> bool, i: int)
    requires
        0 <= i <= s.len(),
    ensures
        i <= first_accepted(s, pred, i) <= s.len(),
        first_accepted(s, pred, i) < s.len() ==> pred(s[first_accepted(s, pred, i)]),
        forall|j: int| i <= j < first_accepted(s, pred, i) ==> !pred(#[trigger] s[j]),
    decreases s.len() - i,
{
    if i < s.len() && !pred(s[i]) {
        lemma_first_accepted(s, pred, i + 1);
    }
}

/// `tabs_from` finds the first tab group at or after `i`, and is zero when
/// there is none.
proof fn lemma_tabs_from(nodes: Seq<NodeSpec>, i: int)
    requires
        0 <= i <= nodes.len(),
    ensures
        tabs_from(nodes, i) == 0 || i <= tabs_from(nodes, i) < nodes.len(),
        forall|j: int| i <= j < tabs_from(nodes, i) ==> !((#[trigger] nodes[j]) is Tabs),
        (exists|j: int| i <= j < nodes.len() && (#[trigger] nodes[j]) is Tabs) ==> i <= tabs_from(
            nodes,
            i,
        ) < nodes.len() && nodes[tabs_from(nodes, i)] is Tabs,
    decreases nodes.len() - i,
{
    if i < nodes.len() && !(nodes[i] is Tabs) {
        lemma_tabs_from(nodes, i + 1);
    }
}

/// Region `r` of a merge, as `region_desc` reads it.
proof fn lemma_merged_region_desc(
    d: LayoutSpec,
    f: LayoutSpec,
    mask: (bool, bool, bool, bool),
    plain: bool,
    r: Region,
)
    ensures
        region_desc(merged(d, f, mask, plain), r) == merged_region(d, f, mask, plain, r),
        region_desc(merged(d, f, mask, plain), r).visibility == (if kept(mask, r) {
            region_desc(d, r)
        } else {
            region_desc(f, r)
        }).visibility,
{
    match r {
        Region::Centre => {},
        Region::Left => {},
        Region::Right => {},
        Region::Bottom => {},
    }
}

/// The centre of a merge has the node table of the description it is taken
/// from.
proof fn lemma_merged_regions(
    d: LayoutSpec,
    f: LayoutSpec,
    mask: (bool, bool, bool, bool),
    plain: bool,
)
    ensures
        merged(d, f, mask, plain).centre.nodes == (if mask.0 {
            d.centre.nodes
        } else {
            f.centre.nodes
        }),
{
}

/// LT-22: collapsing the focused group always moves focus, to another
/// expanded tab group of its region.
pub proof fn lemma_lt22_collapse_moves_focus(m: LayoutModel, m2: LayoutModel, g: NodeId)
    requires
        collapse_post(m, m2, g),
        m.focus == g,
    ensures
        m2.focus != g,
        m2.is_group(m2.focus),
        !m2.is_collapsed(m2.focus),
        m2.nodes[m2.focus].region == m.nodes[g].region,
{
}

/// LT-18: after an edit that closes several panels, a filter link between
/// two panels that stay is kept, and no filter link joins.
pub proof fn lemma_lt18_multi_close_keeps_other_filter_links(
    m: LayoutModel,
    m2: LayoutModel,
    victims: Seq<PanelId>,
    r: Region,
    next: nat,
    next2: nat,
    start_key: ContextKey,
    from: PanelId,
    to: PanelId,
)
    requires
        closed_set_post(m, m2, victims, r, next, next2, start_key),
    ensures
        m.links.contains(Link::Filter { from, to }) && m2.info.contains_key(from)
            && m2.info.contains_key(to) ==> m2.links.contains(Link::Filter { from, to }),
        m2.links.contains(Link::Filter { from, to }) ==> m.links.contains(
            Link::Filter { from, to },
        ),
{
}

/// LT-18: after an edit that closes several panels, a target link from a
/// panel that stays to a group that stays is kept, and a panel has a
/// target link only if it had one.
pub proof fn lemma_lt18_multi_close_keeps_other_target_links(
    m: LayoutModel,
    m2: LayoutModel,
    victims: Seq<PanelId>,
    r: Region,
    next: nat,
    next2: nat,
    start_key: ContextKey,
    from: PanelId,
    to: NodeId,
)
    requires
        closed_set_post(m, m2, victims, r, next, next2, start_key),
    ensures
        m.links.contains(Link::Target { from, to }) && m2.info.contains_key(from)
            && m2.nodes.contains_key(to) ==> m2.links.contains(Link::Target { from, to }),
        m2.links.contains(Link::Target { from, to }) ==> exists|t0: NodeId|
            m.links.contains(Link::Target { from, to: t0 }),
{
}

/// In a sequence without duplicates, an element is found where it is.
proof fn lemma_index_at<T>(s: Seq<T>, i: int)
    requires
        s.no_duplicates(),
        0 <= i < s.len(),
    ensures
        s.index_of(s[i]) == i,
{
    let j = s.index_of(s[i]);
    assert(0 <= j < s.len() && s[j] == s[i]);
}

/// LT-3, LT-5 (L1-9): a new tab group that joins the split its neighbour is
/// in takes half of the neighbour's weight and nothing else. The two
/// weights add up to the one there was, the new group's is the smaller half
/// of an odd one, every other child of the split keeps its weight, and
/// without the new group the split has the children it had, in their order.
/// No node but the new group and the split changes.
pub proof fn lemma_lt3_a_joining_group_takes_half_of_its_neighbour(
    m: LayoutModel,
    m2: LayoutModel,
    target: NodeId,
    h: NodeId,
    axis: Axis,
    side: Side,
    kind: KindModel,
)
    requires
        m.wf(),
        m.is_group(target),
        joins_parent(m, target, axis),
        grown_beside(m, m2, target, h, axis, side, kind),
    ensures
        ({
            let s = m.nodes[target].parent.unwrap();
            &&& m2.nodes[h].parent == Some(s)
            &&& m2.nodes[h].kind == kind
            &&& m2.nodes[target] == m.nodes[target]
            &&& weight_of(m2, h) + weight_of(m2, target) == weight_of(m, target)
            &&& weight_of(m2, h) <= weight_of(m2, target) <= weight_of(m2, h) + 1
            &&& forall|c: NodeId| #[trigger]
                m.children(s).contains(c) && c != target ==> weight_of(m2, c) == weight_of(m, c)
            &&& m2.children(s).len() == m.children(s).len() + 1
            &&& m2.children(s).remove(m2.children(s).index_of(h)) == m.children(s)
            &&& forall|n: NodeId| #[trigger]
                m.nodes.contains_key(n) && n != s ==> m2.nodes.contains_key(n) && m2.nodes[n]
                    == m.nodes[n]
        }),
{
    let s = m.nodes[target].parent.unwrap();
    m.lemma_node(target);
    m.lemma_node(s);
    let ch = m.children(s);
    let i = ch.index_of(target);
    assert(0 <= i < ch.len() && ch[i] == target);
    let at = if side is Before {
        i
    } else {
        i + 1
    };
    assert(!ch.contains(h)) by {
        if ch.contains(h) {
            let x = choose|x: int| 0 <= x < ch.len() && ch[x] == h;
            assert(m.nodes.contains_key(ch[x]));
        }
    }
    lemma_insert_props(ch, at, h);
    let ch2 = m2.children(s);
    assert(ch2 == ch.insert(at, h));
    lemma_index_at(ch2, at);
    assert(ch2.remove(at) =~= ch);
    let ti = if side is Before {
        i + 1
    } else {
        i
    };
    assert(ch2[ti] == target);
    lemma_index_at(ch2, ti);
    let w = m.weights(s)[i];
    assert(m2.weights(s)[at] == (w / 2) as u32);
    assert(m2.weights(s)[ti] == (w - w / 2) as u32);
    assert forall|c: NodeId| #[trigger] m.children(s).contains(c) && c != target implies weight_of(
        m2,
        c,
    ) == weight_of(m, c) by {
        let x = choose|x: int| 0 <= x < ch.len() && ch[x] == c;
        lemma_index_at(ch, x);
        let y = if x < at {
            x
        } else {
            x + 1
        };
        assert(ch2[y] == c);
        lemma_index_at(ch2, y);
        assert(m.nodes[ch[x]].parent == Some(s));
        assert(c != s) by {
            m.lemma_node(c);
        }
    }
}

/// LT-3, LT-5 (L1-8, L1-9): a new tab group that cannot join the split its
/// neighbour is in shares the neighbour's place with it, in a new split
/// that lies along the axis asked for: the two are its only children, on
/// the side asked for, each with 5,000 of its 10,000. The new split stands
/// where the neighbour stood, with the weight the neighbour had there, and
/// every other child of the split above keeps its weight.
pub proof fn lemma_lt3_a_wrapped_group_shares_its_neighbours_place(
    m: LayoutModel,
    m2: LayoutModel,
    target: NodeId,
    h: NodeId,
    axis: Axis,
    side: Side,
    kind: KindModel,
)
    requires
        m.wf(),
        m.is_group(target),
        !joins_parent(m, target, axis),
        grown_beside(m, m2, target, h, axis, side, kind),
    ensures
        ({
            let s2 = m2.nodes[target].parent.unwrap();
            &&& m2.nodes[target].parent is Some
            &&& !m.nodes.contains_key(s2)
            &&& m2.nodes[h].parent == Some(s2)
            &&& m2.nodes[h].kind == kind
            &&& m2.nodes[s2].kind == (KindModel::Split {
                axis,
                children: if side is Before {
                    seq![h, target]
                } else {
                    seq![target, h]
                },
                weights: seq![5000u32, 5000u32],
            })
            &&& m2.nodes[s2].parent == m.nodes[target].parent
            &&& (m.nodes[target].parent matches Some(q) ==> {
                &&& weight_of(m2, s2) == weight_of(m, target)
                &&& m2.weights(q) == m.weights(q)
                &&& forall|c: NodeId| #[trigger]
                    m.children(q).contains(c) && c != target ==> weight_of(m2, c) == weight_of(m, c)
            })
        }),
{
    m.lemma_node(target);
    let s2 = m2.nodes[target].parent.unwrap();
    if let Some(q) = m.nodes[target].parent {
        m.lemma_node(q);
        let ch = m.children(q);
        let i = ch.index_of(target);
        assert(0 <= i < ch.len() && ch[i] == target);
        let ch2 = m2.children(q);
        assert(ch2 == ch.update(i, s2));
        assert(!ch.contains(s2)) by {
            if ch.contains(s2) {
                let x = choose|x: int| 0 <= x < ch.len() && ch[x] == s2;
                assert(m.nodes.contains_key(ch[x]));
            }
        }
        assert forall|x: int, y: int|
            0 <= x < ch2.len() && 0 <= y < ch2.len() && x != y implies ch2[x] != ch2[y] by {
            assert(ch.contains(ch[x]) && ch.contains(ch[y]));
        }
        assert(ch2[i] == s2);
        lemma_index_at(ch2, i);
        assert forall|c: NodeId| #[trigger]
            m.children(q).contains(c) && c != target implies weight_of(m2, c) == weight_of(
            m,
            c,
        ) by {
            let x = choose|x: int| 0 <= x < ch.len() && ch[x] == c;
            lemma_index_at(ch, x);
            assert(ch2[x] == c);
            lemma_index_at(ch2, x);
            assert(m.nodes[ch[x]].parent == Some(q));
            assert(c != q) by {
                m.lemma_node(c);
            }
        }
    }
}

/// LT-3 (L1-9), worked in values: two groups side by side at 3,000 and
/// 7,000. A split to the right of the second gives 3,000, 3,500 and 3,500,
/// with the new group last. A split to its left gives the same weights with
/// the new group in the middle.
pub proof fn lemma_lt3_half_of_a_weight_in_values(
    m: LayoutModel,
    m2: LayoutModel,
    s: NodeId,
    a: NodeId,
    b: NodeId,
    h: NodeId,
    side: Side,
    kind: KindModel,
)
    requires
        m.wf(),
        m.is_split(s),
        m.nodes[s].kind == (KindModel::Split {
            axis: Axis::Horizontal,
            children: seq![a, b],
            weights: seq![3000u32, 7000u32],
        }),
        m.is_group(b),
        grown_beside(m, m2, b, h, Axis::Horizontal, side, kind),
    ensures
        m2.weights(s) == seq![3000u32, 3500u32, 3500u32],
        m2.children(s) == (if side is Before {
            seq![a, h, b]
        } else {
            seq![a, b, h]
        }),
{
    m.lemma_child(s, 1);
    let ch = m.children(s);
    assert(ch[1] == b);
    lemma_index_at(ch, 1);
    assert(m.weights(s)[1] == 7000u32);
    assert(joins_parent(m, b, Axis::Horizontal));
    if side is Before {
        assert(m2.children(s) =~= seq![a, h, b]);
    } else {
        assert(m2.children(s) =~= seq![a, b, h]);
    }
    assert(m2.weights(s) =~= seq![3000u32, 3500u32, 3500u32]);
}

/// LT-3 (L1-9), worked in values: the odd unit of an odd weight stays with
/// the group that was there. Beside a group of 7,001, the new one has 3,500
/// and the old one 3,501.
pub proof fn lemma_lt3_an_odd_weight_in_values(
    m: LayoutModel,
    m2: LayoutModel,
    s: NodeId,
    a: NodeId,
    b: NodeId,
    h: NodeId,
    kind: KindModel,
)
    requires
        m.wf(),
        m.is_split(s),
        m.nodes[s].kind == (KindModel::Split {
            axis: Axis::Horizontal,
            children: seq![a, b],
            weights: seq![2999u32, 7001u32],
        }),
        m.is_group(b),
        grown_beside(m, m2, b, h, Axis::Horizontal, Side::After, kind),
    ensures
        m2.weights(s) == seq![2999u32, 3501u32, 3500u32],
{
    m.lemma_child(s, 1);
    let ch = m.children(s);
    assert(ch[1] == b);
    lemma_index_at(ch, 1);
    assert(m.weights(s)[1] == 7001u32);
    assert(joins_parent(m, b, Axis::Horizontal));
    assert(m2.weights(s) =~= seq![2999u32, 3501u32, 3500u32]);
}

/// LT-4 (L1-11): the trees after `close(p)`, read as one map: they are
/// [`nodes_without`], so that no weight, tab, flag or order is left open.
pub proof fn lemma_lt4_a_close_changes_these_nodes_only(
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
    ensures
        m2.nodes == nodes_without(m, p, start),
{
    let g = m.info[p].group;
    m.lemma_panel(p);
    if !empties_group(m, p) {
        let after = nodes_without(m, p, start);
        assert(m2.nodes[g].kind is TabGroup);
        assert(m2.nodes[g].region == m.nodes[g].region);
        assert(m2.nodes[g] == after[g]);
        assert(m2.nodes =~= after);
    }
}

/// LT-4, LT-8 (L1-11), in literal terms: a zoom ends with the group it was
/// on, and with nothing else. Closing a panel of another group, or one of
/// several tabs of the zoomed group, leaves the zoom; closing the last
/// panel of the zoomed group ends it, and none begins.
pub proof fn lemma_lt4_a_zoom_ends_with_its_group_only(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
    z: NodeId,
)
    requires
        m.wf(),
        m2.wf(),
        m.info.contains_key(p),
        close_post(m, m2, p, next, start_key, start),
        close_frame(m, m2, p),
    ensures
        m.zoomed == Some(z) && m.info[p].group != z ==> m2.zoomed == Some(z),
        m.zoomed == Some(z) && m.tabs(z).len() >= 2 ==> m2.zoomed == Some(z),
        m.zoomed == Some(z) && m.info[p].group == z && empties_group(m, p) ==> m2.zoomed is None,
        m.zoomed is None ==> m2.zoomed is None,
{
}

/// The elements of `s` that satisfy `pred` are in `keep(s, pred)` in the
/// order they have in `s`.
proof fn lemma_keep_order<T>(s: Seq<T>, pred: spec_fn(T) -> bool, i: int, j: int) -> (at: (
    int,
    int,
))
    requires
        0 <= i < j < s.len(),
        pred(s[i]),
        pred(s[j]),
    ensures
        0 <= at.0 < at.1 < keep(s, pred).len(),
        keep(s, pred)[at.0] == s[i],
        keep(s, pred)[at.1] == s[j],
    decreases s.len(),
{
    let t = s.drop_last();
    if j < t.len() {
        let at = lemma_keep_order(t, pred, i, j);
        at
    } else {
        lemma_keep_contains(t, pred, s[i]);
        assert(t[i] == s[i]);
        let k = choose|k: int| 0 <= k < keep(t, pred).len() && keep(t, pred)[k] == s[i];
        (k, keep(t, pred).len() as int)
    }
}

/// LT-8 (L1-11, L2-10), without naming how the history is computed: after
/// any number of closes, two tab groups that are still there, and have not
/// received focus, stand in the focus history in the order they stood in,
/// the group with focus is first, and no group joins but that one.
pub proof fn lemma_lt8_closes_keep_the_order_of_the_focus_history(
    m: LayoutModel,
    m2: LayoutModel,
    i: int,
    j: int,
)
    requires
        focus_rest(m, m2),
        0 <= i < j < m.mru.len(),
        m2.is_group(m.mru[i]),
        m2.is_group(m.mru[j]),
        m.mru[i] != m2.focus,
        m.mru[j] != m2.focus,
    ensures
        m2.mru[0] == m2.focus,
        exists|x: int, y: int|
            0 < x < y < m2.mru.len() && #[trigger] m2.mru[x] == m.mru[i] && #[trigger] m2.mru[y]
                == m.mru[j],
        forall|k: int| 1 <= k < m2.mru.len() ==> m.mru.contains(#[trigger] m2.mru[k]),
{
    let pred = live_other(m2.nodes, m2.focus);
    let at = lemma_keep_order(m.mru, pred, i, j);
    assert(m2.mru[at.0 + 1] == m.mru[i]);
    assert(m2.mru[at.1 + 1] == m.mru[j]);
    assert forall|k: int| 1 <= k < m2.mru.len() implies m.mru.contains(#[trigger] m2.mru[k]) by {
        assert(m2.mru[k] == keep(m.mru, pred)[k - 1]);
        lemma_keep_contains(m.mru, pred, m2.mru[k]);
    }
}

/// LT-37 (L2-10), worked in values: the focus history is the focused `a`,
/// then `b`, `c` and `d`. When `b` alone goes it is `a`, `c`, `d`, and when
/// no group goes it is what it was.
pub proof fn lemma_lt37_the_focus_history_in_values(
    m: LayoutModel,
    m2: LayoutModel,
    a: NodeId,
    b: NodeId,
    c: NodeId,
    d: NodeId,
)
    requires
        m.wf(),
        m.mru == seq![a, b, c, d],
        closes_leave(m, m2),
        m2.is_group(a),
        m2.is_group(c),
        m2.is_group(d),
    ensures
        m2.focus == a,
        !m2.nodes.contains_key(b) ==> m2.mru == seq![a, c, d],
        m2.is_group(b) ==> m2.mru == seq![a, b, c, d],
{
    reveal_with_fuel(keep, 5);
    let pred = live_other(m2.nodes, m2.focus);
    let s = m.mru;
    assert(m.mru[0] == a && s[1] == b && s[2] == c && s[3] == d);
    assert(s.drop_last() =~= seq![a, b, c]);
    assert(seq![a, b, c].drop_last() =~= seq![a, b]);
    assert(seq![a, b].drop_last() =~= seq![a]);
    assert(seq![a].drop_last() =~= Seq::<NodeId>::empty());
    if !m2.nodes.contains_key(b) {
        assert(m2.mru =~= seq![a, c, d]);
    }
    if m2.is_group(b) {
        assert(m2.mru =~= seq![a, b, c, d]);
    }
}

/// LT-4, LT-21, LT-23 (L1-3, L1-11, L1-12, L2-1), in literal terms: which
/// docks an edit that takes panels away or moves them changes. A dock that
/// does not hold the focused group is as it was, shown or hidden, unless
/// the edit took its last group; one it left empty is hidden. So a dock the
/// user has hidden appears only when a move, a merge or a split-out puts
/// something into it, and never by a close
/// ([`lemma_lt23_no_close_shows_a_dock`]).
pub proof fn lemma_lt23_only_an_emptied_or_a_focused_dock_changes(
    m: LayoutModel,
    m2: LayoutModel,
    d: Region,
)
    requires
        m.wf(),
        rest_arrived(m, m2) || rest_after(m, m2),
        d !is Centre,
        m2.nodes[m2.focus].region != d,
    ensures
        !(m.roots.contains_key(d) && !m2.roots.contains_key(d)) ==> m2.dock_visibility[d]
            == m.dock_visibility[d],
        m.roots.contains_key(d) && !m2.roots.contains_key(d) ==> m2.dock_visibility[d] is Hidden,
        m2.dock_size == m.dock_size,
{
    assert(m.dock_ok(d));
}

/// LT-4, LT-23 (B274), in literal terms: a dock the user has hidden stays
/// hidden through any number of closes, wherever focus goes. `close`,
/// `close_group`, `close_other_tabs`, `close_others`, `close_account`,
/// `prune` and `shape_only` leave what [`closes_leave`] says. A dock that is
/// not hidden afterwards had the same visibility before.
pub proof fn lemma_lt23_no_close_shows_a_dock(m: LayoutModel, m2: LayoutModel, d: Region)
    requires
        m.wf(),
        closes_leave(m, m2),
        d !is Centre,
    ensures
        m.dock_visibility[d] is Hidden ==> m2.dock_visibility[d] is Hidden,
        m2.dock_visibility[d] !is Hidden ==> m2.dock_visibility[d] == m.dock_visibility[d],
{
    assert(m.dock_ok(d));
}

/// LT-50, LT-23 (B274): a load that drops panels shows no dock that was
/// saved hidden.
pub proof fn lemma_lt50_a_load_shows_no_dock(
    l: WorkspaceModel,
    l2: WorkspaceModel,
    homes: Seq<AccountHome>,
    window: ProfileRef,
    named: spec_fn(PanelId) -> bool,
    dropped: Dropped,
    d: Region,
)
    requires
        l.wf(),
        dropped_on_load(l, l2, homes, window, named, dropped),
        d !is Centre,
        l.now.dock_visibility[d] is Hidden,
    ensures
        l2.now.dock_visibility[d] is Hidden,
{
    let (t, victims, m2) = choose|t: CloseTrace, victims: Seq<PanelId>, m2: LayoutModel|
        #![trigger drops_in_order(t, l.now, m2, victims, l.next_panel, l2.next_panel, l.start)]
        {
            &&& drop_list(l.now, homes, window, named, victims)
            &&& drops_in_order(t, l.now, m2, victims, l.next_panel, l2.next_panel, l.start)
            &&& l2.now == after_drops(l.now, m2)
            &&& dropped.panels == victims.len()
            &&& dropped.other_profile == other_profile_count(l.now, homes, window, victims)
        };
    lemma_lt4_closes_in_order_leave_the_rest(
        t,
        l.now,
        m2,
        victims,
        l.next_panel,
        l2.next_panel,
        l.start,
    );
    lemma_lt23_no_close_shows_a_dock(l.now, m2, d);
    assert(m2.focus_wf());
}

/// LT-4 (B274), worked in values: the right dock's only panel closes. The
/// focus history is the right dock's group, a group of the left dock, which
/// the user has hidden, and a centre group. Focus goes to the centre group,
/// and the left dock stays hidden.
pub proof fn lemma_lt4_a_closed_dock_passes_over_a_hidden_one_in_values(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
    r: NodeId,
    l: NodeId,
    c: NodeId,
)
    requires
        m.wf(),
        m2.wf(),
        m.info.contains_key(p),
        m.info[p].group == r,
        m.tabs(r) == seq![p],
        m.nodes[r].parent is None,
        m.nodes[r].region is Right,
        m.nodes[l].region is Left,
        m.nodes[c].region is Centre,
        m.dock_visibility[Region::Left] is Hidden,
        m.mru == seq![r, l, c],
        close_post(m, m2, p, next, start_key, start),
        close_frame(m, m2, p),
    ensures
        m2.focus == c,
        m2.dock_visibility[Region::Left] is Hidden,
        m2.dock_visibility[Region::Right] is Hidden,
        m2.mru == seq![c, l],
{
    reveal_with_fuel(first_such, 4);
    reveal_with_fuel(keep, 4);
    m.lemma_panel(p);
    assert(m.mru[0] == r && m.mru[1] == l && m.mru[2] == c);
    assert(m.is_group(l) && m.is_group(c));
    assert(m.dock_ok(Region::Left) && m.dock_ok(Region::Right));
    assert(m2.is_group(l) && m2.is_group(c));
    let s = m.mru;
    let pred = shown_group(m2.nodes, m.dock_visibility);
    assert(!pred(s[0]) && !pred(s[1]) && pred(s[2]));
    assert(s.drop_first() =~= seq![l, c]);
    assert(seq![l, c].drop_first() =~= seq![c]);
    assert(first_such(s, pred) == Some(c));
    assert(m2.focus == c);
    assert(s.drop_last() =~= seq![r, l]);
    assert(seq![r, l].drop_last() =~= seq![r]);
    assert(seq![r].drop_last() =~= Seq::<NodeId>::empty());
    assert(m2.mru =~= seq![c, l]);
}

/// LT-4 (B274): when every group of the focus history but the one that went
/// is in a hidden dock, focus goes to the centre, though the history names
/// no group of it.
pub proof fn lemma_lt4_with_only_hidden_docks_left_focus_goes_to_the_centre(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
)
    requires
        m.wf(),
        m2.wf(),
        m.info.contains_key(p),
        m.focus == m.info[p].group,
        m.nodes[m.focus].parent is None,
        empties_group(m, p),
        forall|i: int|
            1 <= i < m.mru.len() ==> m.nodes[#[trigger] m.mru[i]].region !is Centre
                && m.dock_visibility[m.nodes[m.mru[i]].region] is Hidden,
        close_post(m, m2, p, next, start_key, start),
        close_frame(m, m2, p),
    ensures
        m2.is_group(m2.roots[Region::Centre]) ==> m2.focus == m2.roots[Region::Centre],
        !m.mru.contains(m2.focus),
{
    let g = m.focus;
    m.lemma_panel(p);
    let pred = shown_group(m2.nodes, m.dock_visibility);
    assert forall|i: int| 0 <= i < m.mru.len() implies !pred(#[trigger] m.mru[i]) by {
        if i > 0 {
            assert(m.is_group(m.mru[i]) && m.mru[i] != g);
            assert(m2.is_group(m.mru[i]));
        }
    }
    lemma_first_such(m.mru, pred);
    assert(first_such(m.mru, pred) is None);
    m2.lemma_roots();
    if m.mru.contains(m2.focus) {
        let i = choose|i: int| 0 <= i < m.mru.len() && m.mru[i] == m2.focus;
        assert(!pred(m.mru[i]));
        assert(m2.dock_visibility[m2.nodes[m2.focus].region] !is Hidden
            || m2.nodes[m2.focus].region is Centre);
        if i > 0 {
            assert(m2.is_group(m.mru[i]));
            let d = m.nodes[m.mru[i]].region;
            assert(m.dock_ok(d));
        }
    }
}

/// LT-4, LT-22, in literal terms: tab group `h` was beside the removed `g`
/// in a split of the two. It takes the split's place and is not collapsed,
/// whatever it was and whatever stands beside it there. With a third group
/// `x` in the split that is not collapsed, `h` keeps its flag.
pub proof fn lemma_lt4_a_promoted_group_is_not_collapsed(
    m: LayoutModel,
    g: NodeId,
    s: NodeId,
    h: NodeId,
    x: NodeId,
)
    requires
        m.wf(),
        m.is_group(g),
        m.is_group(h),
        m.nodes[g].parent == Some(s),
    ensures
        m.children(s) == seq![g, h] || m.children(s) == seq![h, g] ==> {
            let after = over(m, nodes_after_removal(m, g));
            &&& after.is_group(h)
            &&& !after.is_collapsed(h)
            &&& after.nodes[h].parent == m.nodes[s].parent
            &&& after.tabs(h) == m.tabs(h)
        },
        m.children(s) == seq![g, h, x] && !m.is_collapsed(x) ==> {
            let after = over(m, nodes_after_removal(m, g));
            &&& after.is_group(h)
            &&& after.is_collapsed(h) == m.is_collapsed(h)
        },
{
    reveal(nodes_after_removal);
    m.lemma_node(g);
    m.lemma_node(s);
    m.lemma_node(h);
    let ch = m.children(s);
    if ch == seq![g, h] {
        assert(ch[0] == g && ch[1] == h);
        lemma_index_at(ch, 0);
    }
    if ch == seq![h, g] {
        assert(ch[1] == g && ch[0] == h);
        lemma_index_at(ch, 1);
    }
    if ch == seq![g, h, x] {
        assert(ch[0] == g && ch[1] == h && ch[2] == x);
        lemma_index_at(ch, 0);
        m.lemma_child(s, 1);
    }
}

/// Two ascending sequences that hold the same panels are the same: an edit
/// that closes a set of panels lowest `PanelId` first closes them in one
/// order (LT-32, LT-37).
proof fn lemma_ascending_is_one(a: Seq<PanelId>, b: Seq<PanelId>)
    requires
        ascending(a),
        ascending(b),
        forall|q: PanelId| a.contains(q) <==> b.contains(q),
    ensures
        a == b,
    decreases a.len(),
{
    if a.len() == 0 {
        if b.len() > 0 {
            assert(b.contains(b[0]));
        }
        assert(a =~= b);
    } else {
        let x = a.last();
        assert(a.contains(a[a.len() - 1]));
        assert(b.contains(x));
        let j = choose|j: int| 0 <= j < b.len() && b[j] == x;
        let y = b.last();
        assert(b.contains(b[b.len() - 1]));
        assert(a.contains(y));
        let i = choose|i: int| 0 <= i < a.len() && a[i] == y;
        if j < b.len() - 1 {
            assert(b[j].spec_raw() < b[b.len() - 1].spec_raw());
            if i < a.len() - 1 {
                assert(a[i].spec_raw() < a[a.len() - 1].spec_raw());
            }
        }
        assert(x == y);
        let a0 = a.drop_last();
        let b0 = b.drop_last();
        lemma_ascending_distinct(a);
        lemma_ascending_distinct(b);
        assert forall|i: int, j: int| 0 <= i < j < a0.len() implies (#[trigger] a0[i]).spec_raw()
            < (#[trigger] a0[j]).spec_raw() by {
            assert(a[i].spec_raw() < a[j].spec_raw());
        }
        assert forall|i: int, j: int| 0 <= i < j < b0.len() implies (#[trigger] b0[i]).spec_raw()
            < (#[trigger] b0[j]).spec_raw() by {
            assert(b[i].spec_raw() < b[j].spec_raw());
        }
        assert(a =~= a0.push(x));
        assert(b =~= b0.push(x));
        lemma_push_contains(a0, x);
        lemma_push_contains(b0, x);
        assert forall|q: PanelId| a0.contains(q) <==> b0.contains(q) by {
            assert(a.contains(q) <==> b.contains(q));
            assert(!a0.contains(x)) by {
                if a0.contains(x) {
                    let k = choose|k: int| 0 <= k < a0.len() && a0[k] == x;
                    assert(a[k] == a[a.len() - 1]);
                }
            }
            assert(!b0.contains(x)) by {
                if b0.contains(x) {
                    let k = choose|k: int| 0 <= k < b0.len() && b0[k] == x;
                    assert(b[k] == b[b.len() - 1]);
                }
            }
        }
        lemma_ascending_is_one(a0, b0);
    }
}

/// The two panels `p` and `q`, `p` with the lower ID, in ascending order.
proof fn lemma_two_ascending(v: Seq<PanelId>, p: PanelId, q: PanelId)
    requires
        ascending(v),
        p.spec_raw() < q.spec_raw(),
        forall|x: PanelId| v.contains(x) <==> x == p || x == q,
    ensures
        v == seq![p, q],
{
    let w = seq![p, q];
    assert(w[0] == p && w[1] == q);
    assert forall|x: PanelId| w.contains(x) <==> x == p || x == q by {}
    lemma_ascending_is_one(v, w);
}

/// LT-32, worked in values: when the panels of account `a` are 4 and 7,
/// panel 4 closes first and then 7, whatever order they were opened, shown
/// or focused in.
pub proof fn lemma_lt32_close_account_closes_the_lowest_first_in_values(
    m: LayoutModel,
    m2: LayoutModel,
    a: AcctRef,
    next: nat,
    next2: nat,
    key: ContextKey,
    p: PanelId,
    q: PanelId,
)
    requires
        account_closed_in_steps(m, m2, a, next, next2, key),
        p.spec_raw() == 4,
        q.spec_raw() == 7,
        forall|x: PanelId| #[trigger]
            m.info.contains_key(x) && m.info[x].facts.accounts == PanelAccounts::One(a) <==> x == p
                || x == q,
    ensures
        exists|t: CloseTrace, v: Seq<PanelId>| #[trigger]
            closes_in_order(t, m, m2, v, next, next2, key) && v == seq![p, q],
{
    let (t, v) = choose|t: CloseTrace, v: Seq<PanelId>| #[trigger]
        closes_in_order(t, m, m2, v, next, next2, key) && ascending(v) && forall|x: PanelId|
            v.contains(x) <==> m.info.contains_key(x) && bound_to(m.info[x].facts, a);
    assert forall|x: PanelId| v.contains(x) <==> x == p || x == q by {
        assert(m.info.contains_key(x) && m.info[x].facts.accounts == PanelAccounts::One(a) <==> x
            == p || x == q);
    }
    lemma_two_ascending(v, p, q);
    assert(closes_in_order(t, m, m2, v, next, next2, key) && v == seq![p, q]);
}

/// LT-37 (L2-1), worked in values: when the panels that show a room are 4
/// and 7, a shape-only save drops 4 first and then 7. So when each is alone
/// in a centre group and the counter is at 9, the group that held 4 gets
/// start panel 9 and the other start panel 10.
pub proof fn lemma_lt37_shape_only_drops_the_lowest_first_in_values(
    m: LayoutModel,
    m2: LayoutModel,
    next2: nat,
    key: ContextKey,
    p: PanelId,
    q: PanelId,
)
    requires
        m.wf(),
        shaped_in_steps(m, m2, 9, next2, key),
        p.spec_raw() == 4,
        q.spec_raw() == 7,
        forall|x: PanelId| #[trigger]
            m.info.contains_key(x) && shaped_out(m.info[x].facts) <==> x == p || x == q,
        m.info[p].group != m.info[q].group,
        m.panel_region(p) is Centre && m.tabs(m.info[p].group).len() == 1,
        m.panel_region(q) is Centre && m.tabs(m.info[q].group).len() == 1,
    ensures
        m2.tabs(m.info[p].group).len() == 1,
        m2.tabs(m.info[p].group)[0].spec_raw() == 9,
        m2.tabs(m.info[q].group).len() == 1,
        m2.tabs(m.info[q].group)[0].spec_raw() == 10,
        next2 == 11,
{
    let (t, v) = choose|t: CloseTrace, v: Seq<PanelId>| #[trigger]
        shapes_in_order(t, m, m2, v, 9, next2, key) && ascending(v) && forall|x: PanelId|
            v.contains(x) <==> m.info.contains_key(x) && shaped_out(m.info[x].facts);
    assert forall|x: PanelId| v.contains(x) <==> x == p || x == q by {
        assert(m.info.contains_key(x) && shaped_out(m.info[x].facts) <==> x == p || x == q);
    }
    lemma_two_ascending(v, p, q);
    assert(m.info.contains_key(p) && m.info.contains_key(q));
    assert(shape_step(t, v, key, 0));
    assert(shape_step(t, v, key, 1));
    m.lemma_panel(p);
    m.lemma_panel(q);
}

/// LT-20, LT-30 (L1-10), in literal terms: closes elsewhere pin nothing. A
/// preview or a thread panel that is still there after any number of closes
/// carries the mark it carried while the panel that opened it is there, and
/// a panel without a mark gets none.
pub proof fn lemma_lt20_closes_pin_no_preview(m: LayoutModel, m2: LayoutModel, q: PanelId)
    requires
        closes_leave(m, m2),
        m.info.contains_key(q),
        m2.info.contains_key(q),
    ensures
        forall|by: PanelId, kind: OpenedAs|
            m.info[q].opened_by == Some((by, kind)) && m2.info.contains_key(by) ==> (
            #[trigger] m2.info[q].opened_by) == Some((by, kind)),
        m.info[q].opened_by is None ==> m2.info[q].opened_by is None,
{
}

/// LT-4, LT-20, LT-33 (L1-3, L1-10, L1-11): what one close leaves alone, any
/// number of closes does: `close_group`, `close_other_tabs` and the closes
/// of `close_account` are [`closes_in_order`], so [`closes_leave`] holds
/// from the arrangement they started from.
pub proof fn lemma_lt4_closes_in_order_leave_the_rest(
    t: CloseTrace,
    m: LayoutModel,
    m2: LayoutModel,
    victims: Seq<PanelId>,
    next: nat,
    next2: nat,
    key: ContextKey,
)
    requires
        m.panels_below(next),
        closes_in_order(t, m, m2, victims, next, next2, key),
    ensures
        closes_leave(m, m2),
        only_shrinks(m, m2),
        m2.panels_below(next2),
        next <= next2,
        forall|q: PanelId| #[trigger]
            m2.info.contains_key(q) ==> m.info.contains_key(q) || next <= q.spec_raw() < next2,
    decreases victims.len(),
{
    if victims.len() == 0 {
        lemma_closes_leave_self(m);
    } else {
        let k = victims.len() - 1;
        let c = t.mids[k];
        assert(close_step(t, victims, key, k));
        let before = victims.drop_last();
        let u = CloseTrace {
            mids: t.mids.take(k + 1),
            starts: t.starts.take(k),
            nexts: t.nexts.take(k + 1),
        };
        assert forall|i: int| 0 <= i < k implies #[trigger] close_step(u, before, key, i) by {
            assert(close_step(t, victims, key, i));
        }
        assert(closes_in_order(u, m, c, before, next, t.nexts[k], key));
        lemma_lt4_closes_in_order_leave_the_rest(u, m, c, before, next, t.nexts[k], key);
        assert(m.wf()) by {
            assert(close_step(t, victims, key, 0));
        }
        lemma_a_close_leaves(c, m2, victims[k], t.nexts[k], key, t.starts[k]);
        assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies c.info.contains_key(q)
            || q.spec_raw() == t.nexts[k] by {}
        lemma_closes_leave_trans(m, c, m2);
    }
}

/// LT-4, LT-15 (L1-10, L1-11): so does `close_others`, which closes one tab
/// group after another.
pub proof fn lemma_lt4_groups_closed_in_order_leave_the_rest(
    m: LayoutModel,
    m2: LayoutModel,
    groups: Seq<NodeId>,
    next: nat,
    key: ContextKey,
)
    requires
        m.wf(),
        m.panels_below(next),
        groups_closed_in_order(m, m2, groups, next, key),
    ensures
        closes_leave(m, m2),
        only_shrinks(m, m2),
        m2.wf(),
        m2.panels_below(next),
        forall|q: PanelId| #[trigger] m2.info.contains_key(q) ==> m.info.contains_key(q),
    decreases groups.len(),
{
    let cs = choose|cs: Seq<LayoutModel>| #[trigger] group_chain(cs, m, m2, groups, next, key);
    if groups.len() == 0 {
        lemma_closes_leave_self(m);
    } else {
        let k = groups.len() - 1;
        let c = cs[k];
        let before = groups.drop_last();
        let ds = cs.take(k + 1);
        assert forall|i: int| 0 <= i < k implies #[trigger] group_closes(
            ds[i],
            ds[i + 1],
            before[i],
            next,
            key,
        ) by {
            assert(group_closes(cs[i], cs[i + 1], groups[i], next, key));
        }
        assert(group_chain(ds, m, c, before, next, key));
        lemma_lt4_groups_closed_in_order_leave_the_rest(m, c, before, next, key);
        assert(group_closes(cs[k], cs[k + 1], groups[k], next, key));
        let t = choose|t: CloseTrace| #[trigger]
            closes_in_order(t, c, m2, c.tabs(groups[k]), next, next, key);
        lemma_lt4_closes_in_order_leave_the_rest(t, c, m2, c.tabs(groups[k]), next, next, key);
        lemma_closes_leave_trans(m, c, m2);
    }
}

/// LT-26 (L1-12), worked in values: three groups in a row at 2,000, 3,000
/// and 5,000. Merging the third into the second leaves the first two at
/// 2,000 and 8,000, with the tab that was in front in the third in front of
/// the second (D331).
/// A hidden bottom dock stays hidden.
pub proof fn lemma_lt26_merge_in_values(
    m: LayoutModel,
    m2: LayoutModel,
    s: NodeId,
    a: NodeId,
    b: NodeId,
    c: NodeId,
)
    requires
        m.wf(),
        m2.wf(),
        merge_post(m, m2, c, b),
        m.is_split(s),
        m.nodes[s].kind == (KindModel::Split {
            axis: Axis::Horizontal,
            children: seq![a, b, c],
            weights: seq![2000u32, 3000u32, 5000u32],
        }),
        m.nodes[s].region is Centre,
        m.is_group(b),
        m.is_group(c),
        start_of(m, b) is None,
        start_of(m, c) is None,
    ensures
        m2.children(s) == seq![a, b],
        m2.weights(s) == seq![2000u32, 8000u32],
        m2.tabs(b)[m2.nodes[b].kind->active as int] == m.tabs(c)[m.nodes[c].kind->active as int],
        m2.dock_visibility == m.dock_visibility,
{
    reveal(nodes_after_removal);
    let ch = m.children(s);
    m.lemma_child(s, 0);
    m.lemma_child(s, 1);
    m.lemma_child(s, 2);
    assert(ch[1] == b && ch[2] == c && ch[0] == a);
    lemma_index_at(ch, 2);
    let nodes = nodes_after_removal(m, c);
    assert(ch.remove(2) =~= seq![a, b]);
    assert(m.weights(s).update(1, 8000u32).remove(2) =~= seq![2000u32, 8000u32]);
    assert(m2.nodes[s] == nodes[s]);
    m.lemma_node(b);
    m.lemma_node(c);
    assert(same_root(m, m2, Region::Left) && same_root(m, m2, Region::Right) && same_root(
        m,
        m2,
        Region::Bottom,
    ));
    m2.lemma_roots();
    assert(docks_left(m, m2) =~= m.dock_visibility) by {
        assert forall|d: Region| m.roots.contains_key(d) implies #[trigger] m2.roots.contains_key(
            d,
        ) by {
            match d {
                Region::Centre => {},
                Region::Left => {},
                Region::Right => {},
                Region::Bottom => {},
            }
        }
    }
    assert(m2.dock_visibility =~= m.dock_visibility);
}

/// LT-26 (D331, B275), worked in values: `g` shows `v`, the second of `u`
/// and `v`, and `into` shows `x`, the first of `x` and `y`. After the merge
/// `into` holds `x`, `u`, `v` and `y` and shows `v`, its third tab. When
/// `into` holds the start panel instead, it holds `u` and `v` and shows `v`.
pub proof fn lemma_lt26_a_merge_shows_the_same_panel_in_values(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    into: NodeId,
    x: PanelId,
    y: PanelId,
    u: PanelId,
    v: PanelId,
)
    requires
        merge_post(m, m2, g, into),
        m.tabs(g) == seq![u, v],
        m.nodes[g].kind->active == 1,
        m.info[u].facts.role !is Start,
        m.nodes[into].kind->active == 0,
    ensures
        m.tabs(into) == seq![x, y] && m.info[x].facts.role !is Start ==> m2.tabs(into) == seq![
            x,
            u,
            v,
            y,
        ] && m2.nodes[into].kind->active == 2 && m2.focused_panel() == v,
        m.tabs(into) == seq![x] && m.info[x].facts.role is Start ==> m2.tabs(into) == seq![u, v]
            && m2.nodes[into].kind->active == 1 && m2.focused_panel() == v,
{
    assert(m.tabs(g)[0] == u && m.tabs(g)[1] == v);
    if m.tabs(into) == seq![x, y] && m.info[x].facts.role !is Start {
        assert(m.tabs(into)[0] == x);
        assert(m2.tabs(into) =~= seq![x, u, v, y]);
    }
    if m.tabs(into) == seq![x] && m.info[x].facts.role is Start {
        assert(m.tabs(into)[0] == x);
    }
}

/// LT-26 (D331), with a start panel in `g`: it closes, nothing arrives, and
/// `into` shows the tab it showed, with the tabs it had.
pub proof fn lemma_lt26_merging_a_start_panel_changes_no_tab(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    into: NodeId,
)
    requires
        merge_post(m, m2, g, into),
        m.info[m.tabs(g)[0]].facts.role is Start,
    ensures
        m2.tabs(into) == m.tabs(into),
        m2.nodes[into].kind->active == m.nodes[into].kind->active,
        m2.focus == into,
{
}

/// LT-14 (L1-3), in literal terms: a tab moved within its group, or into
/// another group of the region its own group stays in, changes no split and
/// no other group, and shows or hides no dock.
pub proof fn lemma_lt14_a_tab_move_leaves_the_rest(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    plan: Plan,
    next: nat,
    start_key: ContextKey,
    start: Option<PanelId>,
    d: Region,
)
    requires
        m.wf(),
        m2.wf(),
        m.info.contains_key(p),
        m.tabs(m.info[p].group).len() >= 2,
        plan is Into || plan is Reorder,
        plan_ok(m, p, plan),
        move_post(m, m2, p, plan, next, start_key, start),
        d !is Centre,
    ensures
        ({
            let g1 = m.info[p].group;
            let h = m2.info[p].group;
            &&& m2.nodes.dom() == m.nodes.dom()
            &&& forall|n: NodeId| #[trigger]
                m.nodes.contains_key(n) && n != g1 && n != h ==> m2.nodes[n] == m.nodes[n]
            &&& m2.roots == m.roots
            &&& (m2.nodes[h].region != d ==> m2.dock_visibility[d] == m.dock_visibility[d])
        }),
{
    m.lemma_panel(p);
    let g1 = m.info[p].group;
    let h = m2.info[p].group;
    assert(m2.nodes.dom() =~= m.nodes.dom());
    assert(m.dock_ok(d));
    assert forall|r: Region| m.roots.contains_key(r) <==> #[trigger] m2.roots.contains_key(r) by {
        if m.roots.contains_key(r) {
            m.lemma_roots();
            let n = m.roots[r];
            m2.lemma_node(n);
        }
        if m2.roots.contains_key(r) {
            m2.lemma_roots();
            let n = m2.roots[r];
            m.lemma_node(n);
        }
    }
    assert forall|r: Region| #[trigger] m.roots.contains_key(r) implies m2.roots[r]
        == m.roots[r] by {
        m.lemma_roots();
        m2.lemma_node(m.roots[r]);
    }
    assert(m2.roots =~= m.roots);
}

/// LT-37 (L2-1), worked in values: two centre groups side by side at 7,000
/// and 3,000 stand at 7,000 and 3,000 in the shape-only form, whatever they
/// showed, and a dock the user has hidden is hidden in it while the group
/// that has focus is there.
pub proof fn lemma_lt37_shape_only_in_values(
    m: LayoutModel,
    m2: LayoutModel,
    next: nat,
    next2: nat,
    key: ContextKey,
    s: NodeId,
    a: NodeId,
    b: NodeId,
    d: Region,
)
    requires
        m.wf(),
        m2.wf(),
        shape_post(m, m2, next, next2, key),
        m.is_split(s),
        m.nodes[s].region is Centre,
        m.nodes[s].kind == (KindModel::Split {
            axis: Axis::Horizontal,
            children: seq![a, b],
            weights: seq![7000u32, 3000u32],
        }),
        d !is Centre,
        m.dock_visibility[d] is Hidden,
        m2.is_group(m.focus),
    ensures
        m2.children(s) == seq![a, b],
        m2.weights(s) == seq![7000u32, 3000u32],
        m2.dock_visibility[d] is Hidden,
{
    assert(m.dock_ok(d));
    assert(region_whole(m, m.nodes[s].region));
    assert(m.is_group(m.focus));
}

/// LT-37 (L2-1), worked in values: a dock group with a room list, a room
/// and the settings, in that order, holds the list and the settings.
pub proof fn lemma_lt37_shape_only_keeps_the_other_tabs_in_values(
    m: LayoutModel,
    m2: LayoutModel,
    next: nat,
    next2: nat,
    key: ContextKey,
    g: NodeId,
    x: PanelId,
    y: PanelId,
    z: PanelId,
)
    requires
        m.wf(),
        m2.wf(),
        shape_post(m, m2, next, next2, key),
        m.is_group(g),
        m.tabs(g) == seq![x, y, z],
        !m.info[x].facts.per_room,
        m.info[y].facts.per_room && m.info[y].facts.role !is Start,
        !m.info[z].facts.per_room,
    ensures
        m2.tabs(g) == seq![x, z],
        m.nodes[g].kind->active == 2 ==> m2.nodes[g].kind->active == 1,
{
    reveal_with_fuel(keep, 4);
    m.lemma_node(g);
    let s = m.tabs(g);
    assert(s[0] == x && s[1] == y && s[2] == z);
    assert(!emptied_by_shape(m)(g)) by {
        assert(!shaped_out(m.info[m.tabs(g)[0]].facts));
    }
    assert(s.drop_last() =~= seq![x, y]);
    assert(seq![x, y].drop_last() =~= seq![x]);
    assert(seq![x].drop_last() =~= Seq::<PanelId>::empty());
    assert(keep(s, kept_by_shape(m)) =~= seq![x, z]);
    assert(m2.is_group(g));
    m2.lemma_node(g);
    assert(x != z);
}

} // verus!
