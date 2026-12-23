// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The edits that close several panels, step by step (LT-4, LT-18, LT-33).
//!
//! `close_group`, `close_other_tabs` and `close_others` close their panels
//! one after another by `close`'s rules. A [`CloseTrace`] records the
//! arrangement before each close and after the last, so everything `close`
//! says holds for each step ([`closes_in_order`]). From the trace this
//! module derives what the edits say in terms of the arrangement they
//! started from: which entries the closed list gains, in what order, and
//! where focus lands.
use super::PanelId;
#[cfg(verus_only)]
use super::edit::entry_seq;
#[cfg(verus_only)]
use super::geometry::is_reading_order;
use super::model::LayoutModel;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::ops::*;
#[cfg(verus_only)]
use super::repair::live_other;
#[cfg(verus_only)]
use super::reshape::*;
#[cfg(verus_only)]
use super::util::*;
#[cfg(verus_only)]
use super::weights::normalized;
#[cfg(verus_only)]
use super::*;
use vstd::prelude::*;

verus! {

/// The steps of an edit that closes several panels (LT-4).
pub ghost struct CloseTrace {
    /// The arrangement before the first close, then after each close.
    pub mids: Seq<LayoutModel>,
    /// The start panel each close made, if any.
    pub starts: Seq<Option<PanelId>>,
    /// The panel counter before the first close, then after each close.
    pub nexts: Seq<nat>,
}

/// Panels in ascending `PanelId` order, each once: the order in which an
/// edit that names a set of panels closes them, lowest `PanelId` first
/// (LT-32, LT-37, LT-50).
pub open spec fn ascending(v: Seq<PanelId>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < v.len() ==> (#[trigger] v[i]).spec_raw() < (#[trigger] v[j]).spec_raw()
}

/// An ascending sequence holds no panel twice.
pub(crate) proof fn lemma_ascending_distinct(v: Seq<PanelId>)
    requires
        ascending(v),
    ensures
        v.no_duplicates(),
{
    assert forall|i: int, j: int| 0 <= i < v.len() && 0 <= j < v.len() && i != j implies v[i]
        != v[j] by {
        if i < j {
            assert(v[i].spec_raw() < v[j].spec_raw());
        } else {
            assert(v[j].spec_raw() < v[i].spec_raw());
        }
    }
}

/// One new panel when a close made a start panel, none otherwise.
pub open spec fn made(start: Option<PanelId>) -> nat {
    if start is Some {
        1
    } else {
        0
    }
}

/// LT-4, LT-18: step `i` of trace `t` closes `victims[i]` by `close`'s
/// rules: what `close` ensures holds from the arrangement before the step
/// to the one after it.
pub open spec fn close_step(t: CloseTrace, victims: Seq<PanelId>, key: ContextKey, i: int) -> bool {
    let c = t.mids[i];
    let c2 = t.mids[i + 1];
    &&& c.wf()
    &&& c.info.contains_key(victims[i])
    &&& close_post(c, c2, victims[i], t.nexts[i], key, t.starts[i])
    &&& close_frame(c, c2, victims[i])
    &&& t.nexts[i + 1] == t.nexts[i] + made(t.starts[i])
}

/// The first `k` steps of trace `t` close the first `k` of `victims`, in
/// order, starting from the arrangement `m`.
pub open spec fn trace_pre(
    t: CloseTrace,
    m: LayoutModel,
    victims: Seq<PanelId>,
    k: int,
    key: ContextKey,
) -> bool {
    &&& 0 <= k <= victims.len()
    &&& t.mids.len() >= k + 1
    &&& t.starts.len() >= k
    &&& t.nexts.len() >= k + 1
    &&& t.mids[0] == m
    &&& forall|i: int| 0 <= i < k ==> #[trigger] close_step(t, victims, key, i)
}

/// Trace `t` holds exactly the first `k` closes of `victims`, from the
/// arrangement `m` and the panel counter `next` to `c` and `np`.
pub open spec fn trace_upto(
    t: CloseTrace,
    m: LayoutModel,
    c: LayoutModel,
    victims: Seq<PanelId>,
    k: int,
    next: nat,
    np: nat,
    key: ContextKey,
) -> bool {
    &&& trace_pre(t, m, victims, k, key)
    &&& t.mids.len() == k + 1
    &&& t.starts.len() == k
    &&& t.nexts.len() == k + 1
    &&& t.mids[k] == c
    &&& t.nexts[0] == next
    &&& t.nexts[k] == np
}

/// LT-4, LT-18: trace `t` closes each of `victims`, in order, by `close`'s
/// rules, from the arrangement `m` to `m2`. So the links after each step
/// are the repaired links of the step before, as LT-18 says for `close`.
pub open spec fn closes_in_order(
    t: CloseTrace,
    m: LayoutModel,
    m2: LayoutModel,
    victims: Seq<PanelId>,
    next: nat,
    next2: nat,
    key: ContextKey,
) -> bool {
    trace_upto(t, m, m2, victims, victims.len() as int, next, next2, key) && m2.wf()
}

/// The focus history after a close took `c` to `c2` (LT-8): the group
/// that then has focus, followed by the earlier entries that are still
/// tab groups, in their order.
pub open spec fn history_after(c: LayoutModel, c2: LayoutModel) -> Seq<NodeId> {
    seq![c2.focus] + keep(c.mru, live_other(c2.nodes, c2.focus))
}

/// Step `i` of trace `t` leaves the focus history as [`history_after`]
/// says. Since 2026-12-22 `close`'s own statement says it too
/// ([`super::frame::rest_after`], which every close step holds).
pub open spec fn history_step(t: CloseTrace, i: int) -> bool {
    t.mids[i + 1].mru == history_after(t.mids[i], t.mids[i + 1])
}

/// LT-50 (D110): trace `t` drops each of `victims`, in order, from the
/// arrangement `m` to `m2`, as `close` closes a panel (LT-4): a group left
/// empty is removed and its weight goes to its sibling, a dock left empty
/// has no tree and is hidden, the centre's last panel is replaced by a
/// start panel, the links are repaired (LT-18), a mark that named a
/// dropped panel is cleared (WF-12), and focus leaves a removed group as
/// LT-4 says. The focus history follows each step ([`history_step`]).
/// Until 2026-12-18 this was a save's rule for previews (LT-53).
pub open spec fn drops_in_order(
    t: CloseTrace,
    m: LayoutModel,
    m2: LayoutModel,
    victims: Seq<PanelId>,
    next: nat,
    next2: nat,
    key: ContextKey,
) -> bool {
    &&& closes_in_order(t, m, m2, victims, next, next2, key)
    &&& forall|i: int| 0 <= i < victims.len() ==> #[trigger] history_step(t, i)
}

/// LT-4: the closed-list entries the first `k` steps of trace `t` record,
/// in the order the panels closed.
pub open spec fn trace_entries(t: CloseTrace, victims: Seq<PanelId>, k: int) -> Seq<ClosedPanel>
    decreases k,
{
    if k <= 0 {
        Seq::empty()
    } else {
        trace_entries(t, victims, k - 1) + entry_seq(close_entry(t.mids[k - 1], victims[k - 1]))
    }
}

/// LT-4: the closed-list entry of panel `p` of tab group `g`, closed when
/// it was the group's tab `index`: its facts as they were in `m`, the
/// group and that index. A start panel is not recorded.
pub open spec fn entry_of(m: LayoutModel, p: PanelId, g: NodeId, index: usize) -> Option<
    ClosedPanel,
> {
    if m.info[p].facts.role is Start {
        None
    } else {
        Some(ClosedPanel { facts: m.info[p].facts, group: g, index })
    }
}

/// LT-4: the closed-list entries of the panels `tabs` of tab group `g`, in
/// order, each closed when it was the group's tab `index`.
pub open spec fn entries_at(m: LayoutModel, g: NodeId, tabs: Seq<PanelId>, index: usize) -> Seq<
    ClosedPanel,
>
    decreases tabs.len(),
{
    if tabs.len() == 0 {
        Seq::empty()
    } else {
        entries_at(m, g, tabs.drop_last(), index) + entry_seq(entry_of(m, tabs.last(), g, index))
    }
}

/// LT-4: the closed-list entries `close_other_tabs(g)` records: the tabs
/// before the active one, each closed as the group's first tab, then the
/// tabs after it, each closed as the tab after the active one.
pub open spec fn other_tabs_entries(m: LayoutModel, g: NodeId) -> Seq<ClosedPanel> {
    let a = m.nodes[g].kind->active as int;
    entries_at(m, g, m.tabs(g).take(a), 0) + entries_at(m, g, m.tabs(g).skip(a + 1), 1)
}

/// LT-4: the closed-list entries of every panel of the tab groups
/// `groups`, group by group in the order given and tab by tab in each.
pub open spec fn groups_entries(m: LayoutModel, groups: Seq<NodeId>) -> Seq<ClosedPanel>
    decreases groups.len(),
{
    if groups.len() == 0 {
        Seq::empty()
    } else {
        groups_entries(m, groups.drop_last()) + entries_at(
            m,
            groups.last(),
            m.tabs(groups.last()),
            0,
        )
    }
}

/// Tab group `g` is the centre's only group: closing its last panel puts a
/// start panel in its place (D29).
pub open spec fn centre_only(m: LayoutModel, g: NodeId) -> bool {
    m.nodes[g].parent is None && m.nodes[g].region is Centre
}

/// LT-4: where focus is after `close_group(g)`: where it was when `g` is
/// the centre's only group, which stays with a start panel; otherwise
/// where `close` puts it when it removes `g`.
pub open spec fn focus_after_group(m: LayoutModel, m2: LayoutModel, g: NodeId) -> NodeId {
    if centre_only(m, g) {
        m.focus
    } else {
        focus_after_removal(m, m2, g)
    }
}

/// LT-4, LT-33: what `close_group(g)` does beyond the panel set, in terms
/// of the arrangement it started from. Focus is [`focus_after_group`]; when
/// focus was on `g` and `g` had a sibling, it stays in `g`'s region. Every
/// other tab group keeps its panels, its active tab and its region, and no
/// node joins. `g` is removed unless it is the centre's only group, which
/// gets one start panel.
pub open spec fn group_closed(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    next: nat,
    next2: nat,
) -> bool {
    &&& m2.focus == focus_after_group(m, m2, g)
    &&& (m.focus != g ==> m2.focus == m.focus)
    &&& (m.focus == g && m.nodes[g].parent is Some ==> m2.nodes[m2.focus].region
        == m.nodes[g].region)
    &&& groups_kept(m, m2, Some(g))
    &&& forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) ==> m.nodes.contains_key(n)
    &&& if centre_only(m, g) {
        next2 == next + 1 && m2.is_group(g) && m2.tabs(g).len() == 1
    } else {
        next2 == next && !m2.nodes.contains_key(g)
    }
}

/// LT-4, LT-33: what `close_other_tabs(g)` leaves: `g` holds its active
/// panel alone, no other node changes, and the roots, focus, the focus
/// history and the zoom are as they were. No start panel is made.
pub open spec fn other_tabs_closed(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    next: nat,
    next2: nat,
) -> bool {
    &&& m2.is_group(g)
    &&& m2.tabs(g) == seq![m.tabs(g)[m.nodes[g].kind->active as int]]
    &&& m2.nodes == m.nodes.insert(g, m2.nodes[g])
    &&& m2.nodes[g].parent == m.nodes[g].parent
    &&& m2.nodes[g].region == m.nodes[g].region
    &&& m2.roots == m.roots
    &&& m2.focus == m.focus
    &&& m2.mru == m.mru
    &&& m2.zoomed == m.zoomed
    &&& next2 == next
}

/// What the arrangement `c` is while panels of tab group `g` of `m` close
/// and the group stays: only `g` differs, and only in its panels and its
/// active tab; every panel `c` has is a panel of `m` with the same facts
/// and group.
spec fn group_shrunk(m: LayoutModel, c: LayoutModel, g: NodeId) -> bool {
    &&& c.is_group(g)
    &&& c.nodes == m.nodes.insert(g, c.nodes[g])
    &&& c.nodes[g].parent == m.nodes[g].parent
    &&& c.nodes[g].region == m.nodes[g].region
    &&& c.roots == m.roots
    &&& c.focus == m.focus
    &&& c.mru == m.mru
    &&& c.zoomed == m.zoomed
    &&& c.dock_visibility == m.dock_visibility
    &&& forall|q: PanelId| #[trigger]
        c.info.contains_key(q) ==> m.info.contains_key(q) && c.info[q].facts == m.info[q].facts
            && c.info[q].group == m.info[q].group
}

/// `x` is still a tab group of `c`, in region `r`, with the panels it had
/// in `m`.
pub open spec fn pending(m: LayoutModel, c: LayoutModel, x: NodeId, r: Region) -> bool {
    c.is_group(x) && c.tabs(x) == m.tabs(x) && c.nodes[x].region == r
}

/// `q` is a panel of one of the first `j` tab groups of `order`, other
/// than `g`.
pub open spec fn others_gone(
    m: LayoutModel,
    order: Seq<NodeId>,
    g: NodeId,
    j: int,
    q: PanelId,
) -> bool {
    exists|x: int| 0 <= x < j && #[trigger] order[x] != g && m.info[q].group == order[x]
}

/// LT-4, LT-15: what `close_others(g)` has done once it has closed the
/// first `j` tab groups of its region's reading order `order`, other than
/// `g`. Exactly their panels are gone and no panel has joined; every
/// panel that stays keeps its facts, its group and its region; nothing
/// outside the region has changed; the groups still to close, and `g`,
/// hold the panels they held; and focus is where it was or, if it was in
/// the region, still in the region.
pub open spec fn others_closed_upto(
    m: LayoutModel,
    c: LayoutModel,
    order: Seq<NodeId>,
    g: NodeId,
    j: int,
) -> bool {
    let r = m.nodes[g].region;
    &&& forall|q: PanelId| #[trigger] c.info.contains_key(q) ==> m.info.contains_key(q)
    &&& forall|q: PanelId| #[trigger]
        m.info.contains_key(q) ==> (c.info.contains_key(q) <==> !others_gone(m, order, g, j, q))
    &&& survivors_stay(m, c)
    &&& same_outside(m, c, r)
    &&& c.dock_size == m.dock_size
    &&& forall|n: NodeId| #[trigger] c.nodes.contains_key(n) ==> m.nodes.contains_key(n)
    &&& c.is_group(g)
    &&& c.nodes[g].region == r
    &&& forall|x: int| j <= x < order.len() ==> pending(m, c, #[trigger] order[x], r)
    &&& (c.focus == m.focus || (m.nodes[m.focus].region == r && c.nodes[c.focus].region == r))
}

/// LT-4, LT-18: tab group `h` closes as `close_group` closes it, from the
/// arrangement `c` to `m2`: its panels in tab order, each by `close`'s
/// rules ([`closes_in_order`]), and no start panel is made.
pub open spec fn group_closes(
    c: LayoutModel,
    m2: LayoutModel,
    h: NodeId,
    next: nat,
    key: ContextKey,
) -> bool {
    exists|t: CloseTrace| #[trigger] closes_in_order(t, c, m2, c.tabs(h), next, next, key)
}

/// The arrangements `cs` lead from `m` to `m2`, one tab group of `groups`
/// closing at each step ([`group_closes`]).
pub open spec fn group_chain(
    cs: Seq<LayoutModel>,
    m: LayoutModel,
    m2: LayoutModel,
    groups: Seq<NodeId>,
    next: nat,
    key: ContextKey,
) -> bool {
    &&& cs.len() == groups.len() + 1
    &&& cs[0] == m
    &&& cs[groups.len() as int] == m2
    &&& forall|i: int|
        0 <= i < groups.len() ==> #[trigger] group_closes(cs[i], cs[i + 1], groups[i], next, key)
}

/// LT-4, LT-18: the tab groups `groups` close one after another, from the
/// arrangement `m` to `m2`, each as `close_group` closes it
/// ([`group_closes`]).
pub open spec fn groups_closed_in_order(
    m: LayoutModel,
    m2: LayoutModel,
    groups: Seq<NodeId>,
    next: nat,
    key: ContextKey,
) -> bool {
    exists|cs: Seq<LayoutModel>| #[trigger] group_chain(cs, m, m2, groups, next, key)
}

/// LT-4: where focus is after `close_others(g)`: on `g` when it was in
/// `g`'s region, whose other groups are gone, and where it was otherwise.
pub open spec fn focus_after_others(m: LayoutModel, g: NodeId) -> NodeId {
    if m.nodes[m.focus].region == m.nodes[g].region {
        g
    } else {
        m.focus
    }
}

/// LT-37: closing `p` takes its tab group out of a split that keeps two or
/// more children.
pub open spec fn loses_child(c: LayoutModel, p: PanelId) -> bool {
    let g = c.info[p].group;
    empties_group(c, p) && c.nodes[g].parent is Some && c.children(c.nodes[g].parent.unwrap()).len()
        >= 3
}

/// LT-37: `c2` is `c1`, the arrangement `close(p)` makes of `c`, as
/// `prune` leaves it. When the close took a child from a split that keeps
/// two or more, that split's weights are the largest-remainder
/// normalization of the weights its other children had, where `close`
/// gives the removed child's weight to a sibling; nothing else differs.
/// Otherwise `c2` is `c1`.
pub open spec fn reweighed(c: LayoutModel, c1: LayoutModel, c2: LayoutModel, p: PanelId) -> bool {
    let g = c.info[p].group;
    let s = c.nodes[g].parent.unwrap();
    let i = c.children(s).index_of(g);
    if loses_child(c, p) {
        &&& c1.is_split(s)
        &&& c1.children(s) == c.children(s).remove(i)
        &&& normalized(c.weights(s).remove(i), c2.weights(s))
        &&& c2 == (LayoutModel {
            nodes: c1.nodes.insert(
                s,
                NodeModel {
                    kind: KindModel::Split {
                        axis: c1.nodes[s].kind->axis,
                        children: c1.children(s),
                        weights: c2.weights(s),
                    },
                    ..c1.nodes[s]
                },
            ),
            ..c1
        })
    } else {
        c2 == c1
    }
}

/// LT-37: step `i` of trace `t` prunes `victims[i]`: it closes the panel
/// by `close`'s rules and then re-normalizes the weights of a split that
/// lost a child ([`reweighed`]).
pub open spec fn prune_step(t: CloseTrace, victims: Seq<PanelId>, key: ContextKey, i: int) -> bool {
    let c = t.mids[i];
    let c2 = t.mids[i + 1];
    &&& c.wf()
    &&& c.info.contains_key(victims[i])
    &&& t.nexts[i + 1] == t.nexts[i] + made(t.starts[i])
    &&& exists|c1: LayoutModel| #[trigger]
        close_post(c, c1, victims[i], t.nexts[i], key, t.starts[i]) && close_frame(
            c,
            c1,
            victims[i],
        ) && reweighed(c, c1, c2, victims[i])
}

/// Trace `t` holds exactly the first `k` prune steps of `victims`, from
/// the arrangement `m` and the panel counter `next` to `c` and `np`.
pub open spec fn prunes_upto(
    t: CloseTrace,
    m: LayoutModel,
    c: LayoutModel,
    victims: Seq<PanelId>,
    k: int,
    next: nat,
    np: nat,
    key: ContextKey,
) -> bool {
    &&& 0 <= k <= victims.len()
    &&& t.mids.len() == k + 1
    &&& t.starts.len() == k
    &&& t.nexts.len() == k + 1
    &&& t.mids[0] == m
    &&& t.mids[k] == c
    &&& t.nexts[0] == next
    &&& t.nexts[k] == np
    &&& forall|i: int| 0 <= i < k ==> #[trigger] prune_step(t, victims, key, i)
}

/// LT-37: trace `t` prunes each of `victims`, in order, from the
/// arrangement `m` to `m2`: each is closed by `close`'s rules, and each
/// split that loses a child and keeps two or more is re-normalized.
pub open spec fn prunes_in_order(
    t: CloseTrace,
    m: LayoutModel,
    m2: LayoutModel,
    victims: Seq<PanelId>,
    next: nat,
    next2: nat,
    key: ContextKey,
) -> bool {
    prunes_upto(t, m, m2, victims, victims.len() as int, next, next2, key) && m2.wf()
}

/// A step that closes a panel of `g` while `g` holds another keeps
/// [`group_shrunk`], removes the panel from `g`'s tabs, makes no start
/// panel, and records the panel at the tab index it had.
proof fn lemma_shrink_step(
    t: CloseTrace,
    m: LayoutModel,
    g: NodeId,
    victims: Seq<PanelId>,
    key: ContextKey,
    i: int,
    x: int,
)
    requires
        m.wf(),
        m.is_group(g),
        close_step(t, victims, key, i),
        group_shrunk(m, t.mids[i], g),
        t.mids[i].tabs(g).len() >= 2,
        0 <= x < t.mids[i].tabs(g).len(),
        t.mids[i].tabs(g)[x] == victims[i],
    ensures
        group_shrunk(m, t.mids[i + 1], g),
        t.mids[i + 1].tabs(g) == t.mids[i].tabs(g).remove(x),
        t.nexts[i + 1] == t.nexts[i],
        close_entry(t.mids[i], victims[i]) == entry_of(m, victims[i], g, x as usize),
{
    let c = t.mids[i];
    let c2 = t.mids[i + 1];
    let p = victims[i];
    c.lemma_node(g);
    c.lemma_tab(g, x);
    assert(c.info[p].group == g);
    assert(c.tabs(g).index_of(p) == x);
    assert(!empties_group(c, p));
    assert(!last_centre_panel(c, p));
    assert(t.starts[i] is None);
    assert(c2.nodes =~= m.nodes.insert(g, c2.nodes[g]));
    assert forall|q: PanelId| #[trigger] c2.info.contains_key(q) implies m.info.contains_key(q)
        && c2.info[q].facts == m.info[q].facts && c2.info[q].group == m.info[q].group by {
        assert(c.info.dom().remove(p).contains(q));
        assert(c.info.contains_key(q));
    }
    m.lemma_node(g);
    assert(m.info.contains_key(p));
}

/// The entries of a sequence of tabs with one more tab.
proof fn lemma_entries_push(m: LayoutModel, g: NodeId, tabs: Seq<PanelId>, p: PanelId, index: usize)
    ensures
        entries_at(m, g, tabs.push(p), index) == entries_at(m, g, tabs, index) + entry_seq(
            entry_of(m, p, g, index),
        ),
{
    assert(tabs.push(p).drop_last() =~= tabs);
}

/// The entries of a sequence of tabs read only the facts of those tabs.
pub(crate) proof fn lemma_entries_same(
    m: LayoutModel,
    c: LayoutModel,
    g: NodeId,
    tabs: Seq<PanelId>,
    index: usize,
)
    requires
        forall|j: int|
            0 <= j < tabs.len() ==> c.info[#[trigger] tabs[j]].facts == m.info[tabs[j]].facts,
    ensures
        entries_at(c, g, tabs, index) == entries_at(m, g, tabs, index),
    decreases tabs.len(),
{
    if tabs.len() > 0 {
        let d = tabs.drop_last();
        assert forall|j: int| 0 <= j < d.len() implies c.info[#[trigger] d[j]].facts
            == m.info[d[j]].facts by {
            assert(d[j] == tabs[j]);
        }
        lemma_entries_same(m, c, g, d, index);
        assert(tabs.last() == tabs[tabs.len() - 1]);
    }
}

/// Two traces that agree on their first `k` arrangements record the same
/// first `k` entries.
proof fn lemma_trace_entries_same(t: CloseTrace, t2: CloseTrace, victims: Seq<PanelId>, k: int)
    requires
        k <= t.mids.len(),
        k <= t2.mids.len(),
        forall|i: int| 0 <= i < k ==> t.mids[i] == t2.mids[i],
    ensures
        trace_entries(t, victims, k) == trace_entries(t2, victims, k),
    decreases k,
{
    if k > 0 {
        lemma_trace_entries_same(t, t2, victims, k - 1);
    }
}

/// LT-4: a trace with one more close.
pub(crate) proof fn lemma_trace_push(
    t: CloseTrace,
    m: LayoutModel,
    c: LayoutModel,
    c2: LayoutModel,
    victims: Seq<PanelId>,
    k: int,
    next: nat,
    np: nat,
    key: ContextKey,
    start: Option<PanelId>,
) -> (t2: CloseTrace)
    requires
        trace_upto(t, m, c, victims, k, next, np, key),
        k < victims.len(),
        c.wf(),
        c.info.contains_key(victims[k]),
        close_post(c, c2, victims[k], np, key, start),
        close_frame(c, c2, victims[k]),
    ensures
        trace_upto(t2, m, c2, victims, k + 1, next, np + made(start), key),
        trace_entries(t2, victims, k + 1) == trace_entries(t, victims, k) + entry_seq(
            close_entry(c, victims[k]),
        ),
{
    let t2 = CloseTrace {
        mids: t.mids.push(c2),
        starts: t.starts.push(start),
        nexts: t.nexts.push(np + made(start)),
    };
    assert forall|i: int| 0 <= i < k + 1 implies #[trigger] close_step(t2, victims, key, i) by {
        if i < k {
            assert(close_step(t, victims, key, i));
        }
    }
    lemma_trace_entries_same(t, t2, victims, k);
    t2
}

/// LT-4: while `close_group(g)` has closed `k` of `g`'s panels and one or
/// more remain, `g` holds the remaining ones, nothing else has changed, no
/// start panel was made, and the entries recorded are those of the first
/// `k` tabs, each closed as the group's first tab.
proof fn lemma_group_closing(t: CloseTrace, m: LayoutModel, g: NodeId, key: ContextKey, k: int)
    requires
        m.wf(),
        m.is_group(g),
        trace_pre(t, m, m.tabs(g), k, key),
        k < m.tabs(g).len(),
    ensures
        group_shrunk(m, t.mids[k], g),
        t.mids[k].tabs(g) == m.tabs(g).skip(k),
        t.nexts[k] == t.nexts[0],
        trace_entries(t, m.tabs(g), k) == entries_at(m, g, m.tabs(g).take(k), 0),
    decreases k,
{
    let tabs = m.tabs(g);
    m.lemma_node(g);
    if k == 0 {
        assert(m.nodes =~= m.nodes.insert(g, m.nodes[g]));
        assert(tabs.skip(0) =~= tabs);
        assert(tabs.take(0) =~= Seq::<PanelId>::empty());
    } else {
        lemma_group_closing(t, m, g, key, k - 1);
        let c = t.mids[k - 1];
        assert(close_step(t, tabs, key, k - 1));
        assert(c.tabs(g)[0] == tabs[k - 1]);
        lemma_shrink_step(t, m, g, tabs, key, k - 1, 0);
        assert(tabs.skip(k - 1).remove(0) =~= tabs.skip(k));
        assert(tabs.take(k) =~= tabs.take(k - 1).push(tabs[k - 1]));
        lemma_entries_push(m, g, tabs.take(k - 1), tabs[k - 1], 0);
    }
}

/// LT-4, LT-33: `close_group(g)`, from its steps. The closed list gains
/// `g`'s panels in tab order, each recorded as the group's first tab,
/// which it is when its turn comes; focus lands where [`group_closed`]
/// says.
pub(crate) proof fn lemma_lt4_close_group_steps(
    t: CloseTrace,
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    next: nat,
    next2: nat,
    key: ContextKey,
)
    requires
        m.wf(),
        m.is_group(g),
        closes_in_order(t, m, m2, m.tabs(g), next, next2, key),
    ensures
        trace_entries(t, m.tabs(g), m.tabs(g).len() as int) == entries_at(m, g, m.tabs(g), 0),
        group_closed(m, m2, g, next, next2),
{
    let tabs = m.tabs(g);
    let n = tabs.len() as int;
    m.lemma_node(g);
    lemma_group_closing(t, m, g, key, n - 1);
    let c = t.mids[n - 1];
    let p = tabs[n - 1];
    assert(close_step(t, tabs, key, n - 1));
    assert(c.tabs(g) =~= seq![p]);
    c.lemma_node(g);
    c.lemma_tab(g, 0);
    assert(c.tabs(g).index_of(p) == 0);
    assert(c.info[p].group == g);
    assert(close_entry(c, p) == entry_of(m, p, g, 0));
    assert(tabs.take(n) =~= tabs);
    assert(tabs =~= tabs.take(n - 1).push(p));
    lemma_entries_push(m, g, tabs.take(n - 1), p, 0);
    assert(last_centre_panel(c, p) == centre_only(m, g));
    assert forall|x: NodeId| #[trigger] m.is_group(x) && Some(x) != Some(g) implies m2.is_group(x)
        && m2.tabs(x) == m.tabs(x) && m2.nodes[x].kind->active == m.nodes[x].kind->active
        && m2.nodes[x].region == m.nodes[x].region by {
        assert(c.is_group(x));
    }
    if centre_only(m, g) {
        assert(!empties_group(c, p));
        let s = t.starts[n - 1].unwrap();
        assert(m2.tabs(g) =~= seq![s]);
        assert(m2.nodes =~= c.nodes.insert(g, m2.nodes[g]));
    } else {
        assert(empties_group(c, p));
        lemma_removal_dom(c, g);
        assert(heir_of(c, g) == heir_of(m, g)) by {
            if m.nodes[g].parent is Some {
                let s = m.nodes[g].parent.unwrap();
                assert(c.nodes[s] == m.nodes[s]);
            }
        }
        assert(focus_after_removal(c, m2, g) == focus_after_removal(m, m2, g));
    }
}

/// LT-4: while `close_other_tabs(g)` has closed `k` of the other tabs,
/// `g` holds the tabs not yet closed and the active one, nothing else has
/// changed, and the entries recorded are those of the tabs before the
/// active one, each closed as the group's first tab, then those after it,
/// each closed as the tab after the active one.
proof fn lemma_tabs_closing(t: CloseTrace, m: LayoutModel, g: NodeId, key: ContextKey, k: int)
    requires
        m.wf(),
        m.is_group(g),
        trace_pre(t, m, m.tabs(g).remove(m.nodes[g].kind->active as int), k, key),
    ensures
        ({
            let tabs = m.tabs(g);
            let a = m.nodes[g].kind->active as int;
            &&& group_shrunk(m, t.mids[k], g)
            &&& t.mids[k].tabs(g) == (if k <= a {
                tabs.skip(k)
            } else {
                seq![tabs[a]] + tabs.skip(k + 1)
            })
            &&& t.nexts[k] == t.nexts[0]
            &&& trace_entries(t, tabs.remove(a), k) == (if k <= a {
                entries_at(m, g, tabs.take(k), 0)
            } else {
                entries_at(m, g, tabs.take(a), 0) + entries_at(m, g, tabs.subrange(a + 1, k + 1), 1)
            })
        }),
    decreases k,
{
    let tabs = m.tabs(g);
    let a = m.nodes[g].kind->active as int;
    let victims = tabs.remove(a);
    m.lemma_node(g);
    if k == 0 {
        assert(m.nodes =~= m.nodes.insert(g, m.nodes[g]));
        assert(tabs.skip(0) =~= tabs);
        assert(tabs.take(0) =~= Seq::<PanelId>::empty());
    } else {
        lemma_tabs_closing(t, m, g, key, k - 1);
        let c = t.mids[k - 1];
        assert(close_step(t, victims, key, k - 1));
        if k - 1 < a {
            assert(victims[k - 1] == tabs[k - 1]);
            assert(c.tabs(g)[0] == tabs[k - 1]);
            lemma_shrink_step(t, m, g, victims, key, k - 1, 0);
            assert(tabs.skip(k - 1).remove(0) =~= tabs.skip(k));
            assert(tabs.take(k) =~= tabs.take(k - 1).push(tabs[k - 1]));
            lemma_entries_push(m, g, tabs.take(k - 1), tabs[k - 1], 0);
        } else {
            assert(victims[k - 1] == tabs[k]);
            assert(c.tabs(g)[1] == tabs[k]);
            lemma_shrink_step(t, m, g, victims, key, k - 1, 1);
            assert(c.tabs(g).remove(1) =~= seq![tabs[a]] + tabs.skip(k + 1));
            assert(tabs.subrange(a + 1, k + 1) =~= tabs.subrange(a + 1, k).push(tabs[k]));
            lemma_entries_push(m, g, tabs.subrange(a + 1, k), tabs[k], 1);
            if k - 1 == a {
                assert(tabs.subrange(a + 1, k) =~= Seq::<PanelId>::empty());
            }
        }
    }
}

/// LT-4, LT-33: `close_other_tabs(g)`, from its steps. The closed list
/// gains [`other_tabs_entries`], and the arrangement is
/// [`other_tabs_closed`]: focus stays where it was.
pub(crate) proof fn lemma_lt4_close_other_tabs_steps(
    t: CloseTrace,
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    next: nat,
    next2: nat,
    key: ContextKey,
)
    requires
        m.wf(),
        m.is_group(g),
        closes_in_order(
            t,
            m,
            m2,
            m.tabs(g).remove(m.nodes[g].kind->active as int),
            next,
            next2,
            key,
        ),
    ensures
        trace_entries(t, m.tabs(g).remove(m.nodes[g].kind->active as int), m.tabs(g).len() - 1)
            == other_tabs_entries(m, g),
        other_tabs_closed(m, m2, g, next, next2),
{
    let tabs = m.tabs(g);
    let a = m.nodes[g].kind->active as int;
    let n = tabs.len() as int;
    m.lemma_node(g);
    lemma_tabs_closing(t, m, g, key, n - 1);
    if n - 1 <= a {
        assert(tabs.skip(n - 1) =~= seq![tabs[a]]);
        assert(tabs.take(n - 1) =~= tabs.take(a));
        assert(tabs.skip(a + 1) =~= Seq::<PanelId>::empty());
        assert(entries_at(m, g, tabs.take(a), 0) + Seq::<ClosedPanel>::empty() =~= entries_at(
            m,
            g,
            tabs.take(a),
            0,
        ));
    } else {
        assert(seq![tabs[a]] + tabs.skip(n) =~= seq![tabs[a]]);
        assert(tabs.subrange(a + 1, n) =~= tabs.skip(a + 1));
    }
}

/// One more tab group closed after `groups`.
pub(crate) proof fn lemma_groups_closed_push(
    m: LayoutModel,
    c: LayoutModel,
    c2: LayoutModel,
    groups: Seq<NodeId>,
    h: NodeId,
    next: nat,
    key: ContextKey,
    t: CloseTrace,
)
    requires
        groups_closed_in_order(m, c, groups, next, key),
        closes_in_order(t, c, c2, c.tabs(h), next, next, key),
    ensures
        groups_closed_in_order(m, c2, groups.push(h), next, key),
{
    let cs = choose|cs: Seq<LayoutModel>| #[trigger] group_chain(cs, m, c, groups, next, key);
    let gs = groups.push(h);
    let cs2 = cs.push(c2);
    assert(group_closes(c, c2, h, next, key));
    assert forall|i: int| 0 <= i < gs.len() implies #[trigger] group_closes(
        cs2[i],
        cs2[i + 1],
        gs[i],
        next,
        key,
    ) by {
        if i < groups.len() {
            assert(group_closes(cs[i], cs[i + 1], groups[i], next, key));
        }
    }
    assert(group_chain(cs2, m, c2, gs, next, key));
}

/// Before any tab group has closed, the arrangement is the one the edit
/// started from.
pub(crate) proof fn lemma_groups_closed_none(m: LayoutModel, next: nat, key: ContextKey)
    ensures
        groups_closed_in_order(m, m, Seq::empty(), next, key),
{
    assert(group_chain(seq![m], m, m, Seq::empty(), next, key));
}

/// Before `close_others(g)` closes anything, [`others_closed_upto`] holds.
pub(crate) proof fn lemma_others_start(m: LayoutModel, order: Seq<NodeId>, g: NodeId)
    requires
        m.wf(),
        m.is_group(g),
        is_reading_order(m, m.nodes[g].region, order),
    ensures
        others_closed_upto(m, m, order, g, 0),
{
    let r = m.nodes[g].region;
    assert forall|x: int| 0 <= x < order.len() implies pending(m, m, #[trigger] order[x], r) by {
        assert(order.contains(order[x]));
    }
    assert forall|q: PanelId| #[trigger]
        m.info.contains_key(q) implies m.nodes[m.info[q].group].region
        == m.nodes[m.info[q].group].region by {}
}

/// `close_others(g)` passes `g` itself by.
pub(crate) proof fn lemma_others_skip(
    m: LayoutModel,
    c: LayoutModel,
    order: Seq<NodeId>,
    g: NodeId,
    j: int,
)
    requires
        0 <= j < order.len(),
        order[j] == g,
        others_closed_upto(m, c, order, g, j),
    ensures
        others_closed_upto(m, c, order, g, j + 1),
{
    assert forall|q: PanelId| #[trigger] m.info.contains_key(q) implies (others_gone(
        m,
        order,
        g,
        j + 1,
        q,
    ) <==> others_gone(m, order, g, j, q)) by {
        if others_gone(m, order, g, j + 1, q) {
            let x = choose|x: int|
                0 <= x < j + 1 && #[trigger] order[x] != g && m.info[q].group == order[x];
            assert(x < j);
        }
        if others_gone(m, order, g, j, q) {
            let x = choose|x: int|
                0 <= x < j && #[trigger] order[x] != g && m.info[q].group == order[x];
            assert(0 <= x < j + 1);
        }
    }
}

/// LT-4: one step of `close_others(g)`: closing the tab group `order[j]`
/// by `close_group` keeps [`others_closed_upto`], makes no start panel,
/// and records the entries of the group's panels as they were at first.
pub(crate) proof fn lemma_others_step(
    m: LayoutModel,
    c: LayoutModel,
    c2: LayoutModel,
    order: Seq<NodeId>,
    g: NodeId,
    j: int,
    next: nat,
    next2: nat,
    key: ContextKey,
    start: Option<PanelId>,
)
    requires
        m.wf(),
        c.wf(),
        c2.wf(),
        m.is_group(g),
        is_reading_order(m, m.nodes[g].region, order),
        0 <= j < order.len(),
        order[j] != g,
        others_closed_upto(m, c, order, g, j),
        close_all_post(c, c2, c.tabs(order[j]), c.nodes[order[j]].region, next, next2, key, start),
        group_closed(c, c2, order[j], next, next2),
    ensures
        others_closed_upto(m, c2, order, g, j + 1),
        next2 == next,
        entries_at(c, order[j], c.tabs(order[j]), 0) == entries_at(
            m,
            order[j],
            m.tabs(order[j]),
            0,
        ),
{
    let r = m.nodes[g].region;
    let h = order[j];
    assert(pending(m, c, h, r));
    assert(order.contains(order[j]));
    assert(m.is_group(h) && m.nodes[h].region == r);
    if c.nodes[h].parent is None {
        c.lemma_root_group_alone(h, g);
    }
    assert(!centre_only(c, h));
    assert(next2 == next);
    assert forall|q: PanelId| #[trigger] c2.info.contains_key(q) implies c.info.contains_key(q) by {
        if !c.info.contains_key(q) {
            assert(next <= q.spec_raw() < next2);
        }
    }
    assert forall|q: PanelId| #[trigger] m.info.contains_key(q) implies (c2.info.contains_key(q)
        <==> !others_gone(m, order, g, j + 1, q)) by {
        m.lemma_panel(q);
        let here = m.info[q].group == h;
        if here {
            assert(c.tabs(h).contains(q));
            assert(order[j] != g && m.info[q].group == order[j]);
            assert(others_gone(m, order, g, j + 1, q));
        } else if c.tabs(h).contains(q) {
            let i = choose|i: int| 0 <= i < m.tabs(h).len() && m.tabs(h)[i] == q;
            m.lemma_tab(h, i);
        }
        if others_gone(m, order, g, j, q) {
            let x = choose|x: int|
                0 <= x < j && #[trigger] order[x] != g && m.info[q].group == order[x];
            assert(0 <= x < j + 1);
            assert(others_gone(m, order, g, j + 1, q));
        }
        if others_gone(m, order, g, j + 1, q) && !here {
            let x = choose|x: int|
                0 <= x < j + 1 && #[trigger] order[x] != g && m.info[q].group == order[x];
            assert(x < j);
            assert(others_gone(m, order, g, j, q));
        }
    }
    assert forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && c2.info.contains_key(q) implies c2.info[q].facts
        == m.info[q].facts && c2.info[q].group == m.info[q].group
        && c2.nodes[c2.info[q].group].region == m.nodes[m.info[q].group].region by {
        assert(c.info.contains_key(q));
    }
    super::moves::lemma_outside_trans(m, c, c2, r);
    assert forall|x: int| j + 1 <= x < order.len() implies pending(
        m,
        c2,
        #[trigger] order[x],
        r,
    ) by {
        assert(pending(m, c, order[x], r));
        assert(order[x] != order[j]);
    }
    assert(c.is_group(c.focus));
    assert forall|i: int| 0 <= i < m.tabs(h).len() implies c.info[#[trigger] m.tabs(h)[i]].facts
        == m.info[m.tabs(h)[i]].facts by {
        c.lemma_tab(h, i);
        assert(m.info.contains_key(c.tabs(h)[i]));
    }
    lemma_entries_same(m, c, h, m.tabs(h), 0);
}

/// LT-4, LT-15: once `close_others(g)` has passed every tab group of the
/// region, exactly the panels of the region outside `g` are gone, and
/// focus is [`focus_after_others`].
pub(crate) proof fn lemma_others_done(m: LayoutModel, c: LayoutModel, order: Seq<NodeId>, g: NodeId)
    requires
        m.wf(),
        c.wf(),
        m.is_group(g),
        is_reading_order(m, m.nodes[g].region, order),
        others_closed_upto(m, c, order, g, order.len() as int),
    ensures
        forall|q: PanelId| #[trigger]
            m.info.contains_key(q) ==> (c.info.contains_key(q) <==> (m.panel_region(q)
                != m.nodes[g].region || m.info[q].group == g)),
        c.focus == focus_after_others(m, g),
{
    let r = m.nodes[g].region;
    let n = order.len() as int;
    assert forall|q: PanelId| #[trigger] m.info.contains_key(q) implies (c.info.contains_key(q)
        <==> (m.panel_region(q) != r || m.info[q].group == g)) by {
        m.lemma_panel(q);
        let grp = m.info[q].group;
        if others_gone(m, order, g, n, q) {
            let x = choose|x: int|
                0 <= x < n && #[trigger] order[x] != g && m.info[q].group == order[x];
            assert(order.contains(order[x]));
        }
        if m.panel_region(q) == r && grp != g {
            assert(order.contains(grp));
            let x = choose|x: int| 0 <= x < order.len() && order[x] == grp;
            assert(order[x] != g && m.info[q].group == order[x]);
        }
    }
    if m.nodes[m.focus].region == r {
        let f = c.focus;
        c.lemma_node(f);
        c.lemma_tab(f, 0);
        let q = c.tabs(f)[0];
        assert(m.info.contains_key(q));
        m.lemma_panel(q);
        assert(m.info[q].group == f);
        assert(m.nodes[f].region == r);
    }
}

/// LT-37: a prune trace with one more step.
pub(crate) proof fn lemma_prune_push(
    t: CloseTrace,
    m: LayoutModel,
    c: LayoutModel,
    c1: LayoutModel,
    c2: LayoutModel,
    victims: Seq<PanelId>,
    k: int,
    next: nat,
    np: nat,
    key: ContextKey,
    start: Option<PanelId>,
) -> (t2: CloseTrace)
    requires
        prunes_upto(t, m, c, victims, k, next, np, key),
        k < victims.len(),
        c.wf(),
        c.info.contains_key(victims[k]),
        close_post(c, c1, victims[k], np, key, start),
        close_frame(c, c1, victims[k]),
        reweighed(c, c1, c2, victims[k]),
    ensures
        prunes_upto(t2, m, c2, victims, k + 1, next, np + made(start), key),
{
    let t2 = CloseTrace {
        mids: t.mids.push(c2),
        starts: t.starts.push(start),
        nexts: t.nexts.push(np + made(start)),
    };
    assert forall|i: int| 0 <= i < k + 1 implies #[trigger] prune_step(t2, victims, key, i) by {
        if i < k {
            assert(prune_step(t, victims, key, i));
            let x = choose|x: LayoutModel| #[trigger]
                close_post(t.mids[i], x, victims[i], t.nexts[i], key, t.starts[i]) && close_frame(
                    t.mids[i],
                    x,
                    victims[i],
                ) && reweighed(t.mids[i], x, t.mids[i + 1], victims[i]);
            assert(close_post(t2.mids[i], x, victims[i], t2.nexts[i], key, t2.starts[i]));
        } else {
            assert(close_post(t2.mids[i], c1, victims[i], t2.nexts[i], key, t2.starts[i]));
        }
    }
    t2
}

/// The entries of a sequence of tab groups with one more group.
pub(crate) proof fn lemma_groups_entries_push(m: LayoutModel, groups: Seq<NodeId>, h: NodeId)
    ensures
        groups_entries(m, groups.push(h)) == groups_entries(m, groups) + entries_at(
            m,
            h,
            m.tabs(h),
            0,
        ),
{
    assert(groups.push(h).drop_last() =~= groups);
}

} // verus!
