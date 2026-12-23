// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What the edits leave alone, in one vocabulary (findings L1-3, L1-8 to
//! L1-12, L2-1 and L2-10 of docs/audits/2026-12-16-core-specs).
//!
//! An edit of the trees does up to three things: it takes a panel or a group
//! away, it puts one down, and it repairs the rest. Each is said once here,
//! and the contracts of the edits name it:
//!
//! - the nodes once a panel has left its tab group ([`nodes_without`]), and
//!   once a group has ([`super::reshape::nodes_after_removal`],
//!   [`super::relocate::nodes_left`]);
//! - the nodes once a group stands beside another ([`grown_beside`]), once a
//!   panel is a tab of a group that is there ([`with_tab`]), and either of
//!   them by the plan of a move ([`arrived`]);
//! - focus history, zoom and docks, after closes ([`rest_after`]) and after
//!   an edit that puts something down ([`rest_arrived`]), and with them the
//!   marks after any number of closes ([`closes_leave`]).
//!
//! `nodes` determines the trees whole: the roots of a well-formed
//! arrangement are its parentless nodes (WF-1). So a contract that gives the
//! nodes leaves no weight, order, axis, tab or flag open.
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::moves::*;
#[cfg(verus_only)]
use super::ops::*;
#[cfg(verus_only)]
use super::pick::*;
#[cfg(verus_only)]
use super::relocate::*;
#[cfg(verus_only)]
use super::repair::*;
#[cfg(verus_only)]
use super::reshape::*;
#[cfg(verus_only)]
use super::shape::groups_stable;
#[cfg(verus_only)]
use super::trace::history_after;
#[cfg(verus_only)]
use super::tree::*;
#[cfg(verus_only)]
use super::util::*;
#[cfg(verus_only)]
use super::*;
use vstd::prelude::*;

verus! {

/// LT-4, LT-23: the docks' visibility once an edit has taken what it takes
/// away: a dock that had a tree and has none is hidden, and every other dock
/// is as it was, one without a tree that the user shows among them.
pub open spec fn docks_left(m: LayoutModel, m2: LayoutModel) -> IMap<Region, Visibility> {
    IMap::new(
        |d: Region| m.dock_visibility.contains_key(d),
        |d: Region|
            if m.roots.contains_key(d) && !m2.roots.contains_key(d) {
                Visibility::Hidden
            } else {
                m.dock_visibility[d]
            },
    )
}

/// LT-4, LT-8, LT-14, LT-23: what an edit that took `m` to `m2`, and may
/// have moved focus, leaves of the dock sizes, the zoom and the focus
/// history. The docks keep their sizes. The zoom stays while focus stays on
/// the zoomed group, and goes when focus goes elsewhere. The focus history
/// is the group that then has focus, followed by the earlier entries that
/// are still tab groups, in their order ([`history_after`]).
pub open spec fn focus_rest(m: LayoutModel, m2: LayoutModel) -> bool {
    &&& m2.dock_size == m.dock_size
    &&& m2.zoomed == zoom_after(m, m2.focus)
    &&& m2.mru == history_after(m, m2)
}

/// LT-4, LT-23 (B274): what an edit that only takes away, a close or
/// several, leaves of everything beside the trees, the panels and the links:
/// what [`focus_rest`] says, and the docks as [`docks_left`] says. So no
/// close shows a dock.
pub open spec fn rest_after(m: LayoutModel, m2: LayoutModel) -> bool {
    &&& focus_rest(m, m2)
    &&& m2.dock_visibility == docks_left(m, m2)
}

/// LT-5, LT-14, LT-21, LT-23, LT-26: what an edit that puts something down
/// and focuses it leaves of the same: what [`focus_rest`] says, and the
/// docks as [`docks_left`] says, but for the one it was put into, which is
/// shown if it was hidden.
pub open spec fn rest_arrived(m: LayoutModel, m2: LayoutModel) -> bool {
    &&& focus_rest(m, m2)
    &&& m2.dock_visibility == show_dock(docks_left(m, m2), m2.nodes[m2.focus].region)
}

/// What any number of closes leaves alone (LT-4, LT-20, LT-30): what
/// [`rest_after`] says; every mark but those of a panel that is gone
/// ([`marks_stay`]); focus, while the group that had it is there; and the
/// region with focus, while it has a tab group.
pub open spec fn closes_leave(m: LayoutModel, m2: LayoutModel) -> bool {
    let r = m.nodes[m.focus].region;
    &&& rest_after(m, m2)
    &&& marks_stay(m, m2)
    &&& (m2.is_group(m.focus) ==> m2.focus == m.focus)
    &&& (m2.roots.contains_key(r) ==> m2.nodes[m2.focus].region == r)
}

/// Closes only take away: no node and no root joins, and a tab group that
/// is still a node is a tab group of the same region.
pub open spec fn only_shrinks(m: LayoutModel, m2: LayoutModel) -> bool {
    &&& forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) ==> m.nodes.contains_key(n)
    &&& forall|d: Region| #[trigger] m2.roots.contains_key(d) ==> m.roots.contains_key(d)
    &&& groups_stable(m, m2)
}

/// Tab group `g` of `m` with these panels and this active tab, and with the
/// place and the collapsed flag it has.
pub open spec fn group_with(
    m: LayoutModel,
    g: NodeId,
    panels: Seq<PanelId>,
    active: nat,
) -> NodeModel {
    NodeModel {
        kind: KindModel::TabGroup { panels, active, collapsed: m.nodes[g].kind->collapsed },
        ..m.nodes[g]
    }
}

/// LT-4: the nodes once panel `p` has left its tab group. A group left
/// empty is removed ([`nodes_after_removal`]), unless it was the centre's
/// only one, where the fresh start panel `start` takes `p`'s place. A group
/// that keeps other panels loses the one tab, with the tab before `p`
/// active when `p` was. No other node changes.
pub open spec fn nodes_without(m: LayoutModel, p: PanelId, start: Option<PanelId>) -> IMap<
    NodeId,
    NodeModel,
> {
    let g = m.info[p].group;
    let i = m.tabs(g).index_of(p);
    let active = m.nodes[g].kind->active;
    match start {
        Some(s) => m.nodes.insert(g, group_with(m, g, m.tabs(g).update(i, s), active)),
        None => if empties_group(m, p) {
            nodes_after_removal(m, g)
        } else {
            m.nodes.insert(
                g,
                group_with(m, g, m.tabs(g).remove(i), active_after_remove(active, i as nat)),
            )
        },
    }
}

/// The arrangement `m` with these nodes: what the rest of an edit works on.
pub open spec fn over(m: LayoutModel, nodes: IMap<NodeId, NodeModel>) -> LayoutModel {
    LayoutModel { nodes, ..m }
}

/// The nodes once panel `p` is a tab of tab group `g`, before the tab at
/// `idx`, and its active tab. A start panel in `g` gives its place up
/// (WF-10). No other node changes.
pub open spec fn with_tab(m: LayoutModel, g: NodeId, idx: int, p: PanelId) -> IMap<
    NodeId,
    NodeModel,
> {
    m.nodes.insert(
        g,
        if replaces_start(m, g) {
            group_with(m, g, seq![p], 0)
        } else {
            group_with(m, g, m.tabs(g).insert(idx, p), idx as nat)
        },
    )
}

/// LT-3, LT-5: the nodes once the new tab group `h`, of kind `kind`, stands
/// beside tab group `target` along `axis` on `side`, by `split`'s rules.
///
/// When `target`'s parent is a split along `axis` with room
/// ([`joins_parent`]), `h` is one more child of it, next to `target`, and
/// has half of `target`'s weight; `target` keeps the other half, and the odd
/// unit of an odd weight. Otherwise the new split `s2` takes `target`'s
/// place in the tree, with its weight there, and holds the two alone, with
/// weights 5000 and 5000. No other node changes, and no other weight.
pub open spec fn nodes_beside(
    m: LayoutModel,
    target: NodeId,
    h: NodeId,
    s2: NodeId,
    axis: Axis,
    side: Side,
    kind: KindModel,
) -> IMap<NodeId, NodeModel> {
    let t = m.nodes[target];
    if joins_parent(m, target, axis) {
        let s = t.parent.unwrap();
        let i = m.children(s).index_of(target);
        let at = if side is Before {
            i
        } else {
            i + 1
        };
        let w = m.weights(s)[i];
        m.nodes.insert(h, NodeModel { kind, ..t }).insert(
            s,
            NodeModel {
                kind: KindModel::Split {
                    axis: m.nodes[s].kind->axis,
                    children: m.children(s).insert(at, h),
                    weights: m.weights(s).update(i, (w - w / 2) as u32).insert(at, (w / 2) as u32),
                },
                ..m.nodes[s]
            },
        )
    } else {
        let wrapped = m.nodes.insert(
            h,
            NodeModel { parent: Some(s2), region: t.region, depth: t.depth + 1, kind },
        ).insert(
            s2,
            NodeModel {
                parent: t.parent,
                region: t.region,
                depth: t.depth,
                kind: KindModel::Split {
                    axis,
                    children: if side is Before {
                        seq![h, target]
                    } else {
                        seq![target, h]
                    },
                    weights: seq![5000u32, 5000u32],
                },
            },
        ).insert(target, NodeModel { parent: Some(s2), depth: t.depth + 1, ..t });
        match t.parent {
            None => wrapped,
            Some(q) => wrapped.insert(
                q,
                NodeModel {
                    kind: KindModel::Split {
                        axis: m.nodes[q].kind->axis,
                        children: m.children(q).update(m.children(q).index_of(target), s2),
                        weights: m.weights(q),
                    },
                    ..m.nodes[q]
                },
            ),
        }
    }
}

/// LT-3, LT-5: `m2`'s trees are those of `m` with the new tab group `h`, of
/// kind `kind`, beside tab group `target` along `axis` on `side`
/// ([`nodes_beside`]). `h` is new, and so is the split that then holds the
/// two when `h` could not join `target`'s parent.
pub open spec fn grown_beside(
    m: LayoutModel,
    m2: LayoutModel,
    target: NodeId,
    h: NodeId,
    axis: Axis,
    side: Side,
    kind: KindModel,
) -> bool {
    let s2 = m2.nodes[target].parent.unwrap();
    &&& !m.nodes.contains_key(h)
    &&& (joins_parent(m, target, axis) || (!m.nodes.contains_key(s2) && s2 != h))
    &&& m2.nodes == nodes_beside(m, target, h, s2, axis, side, kind)
}

/// LT-5, LT-14: `m2`'s trees are those of `left`, where panel `p` has left
/// its tab group `g1`, with `p` put where the plan of a move says, in tab
/// group `h`: a tab of a group that is there, alone in a new group beside
/// one, or alone in the single group of a dock that had none.
pub open spec fn arrived(
    left: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    plan: Plan,
    g1: NodeId,
    h: NodeId,
) -> bool {
    match plan {
        Plan::Noop => true,
        Plan::Into(g2, idx) => m2.nodes == with_tab(left, g2, idx as int, p),
        Plan::Reorder(idx) => m2.nodes == with_tab(left, g1, idx as int, p),
        Plan::Beside(g2, axis, side) => grown_beside(left, m2, g2, h, axis, side, tabs_of_one(p)),
        Plan::NewDock(d) => !left.nodes.contains_key(h) && m2.nodes == left.nodes.insert(
            h,
            NodeModel { parent: None, region: d, depth: 0, kind: tabs_of_one(p) },
        ),
    }
}

/// The weight of node `n` among its siblings.
pub open spec fn weight_of(m: LayoutModel, n: NodeId) -> int {
    let s = m.nodes[n].parent.unwrap();
    m.weights(s)[m.children(s).index_of(n)] as int
}

/// What `finish` leaves is [`rest_arrived`], when the edit before it made
/// `m1` of `m` without touching focus history, zoom or dock sizes and hid
/// the docks it emptied, and [`rest_after`] when focus is not in a dock that
/// is then hidden.
pub(crate) proof fn lemma_finish_rest(m: LayoutModel, m1: LayoutModel, m2: LayoutModel)
    requires
        m1.mru == m.mru,
        m1.zoomed == m.zoomed,
        m1.dock_size == m.dock_size,
        m1.dock_visibility =~= docks_left(m, m1),
        m2.nodes == m1.nodes,
        m2.roots == m1.roots,
        m2.dock_size == m1.dock_size,
        m2.zoomed == zoom_after(m1, m2.focus),
        m2.mru == mru_after(m1, m2.focus),
        m2.dock_visibility == shown_for(m1, m2.focus),
    ensures
        rest_arrived(m, m2),
        not_hidden(m1.dock_visibility, m2.nodes[m2.focus].region) ==> rest_after(m, m2),
{
}

/// [`grown_beside`] reads only the nodes of the arrangement it starts from.
pub(crate) proof fn lemma_nodes_alone(
    a: LayoutModel,
    b: LayoutModel,
    m2: LayoutModel,
    target: NodeId,
    h: NodeId,
    axis: Axis,
    side: Side,
    kind: KindModel,
)
    requires
        a.nodes == b.nodes,
    ensures
        grown_beside(a, m2, target, h, axis, side, kind) == grown_beside(
            b,
            m2,
            target,
            h,
            axis,
            side,
            kind,
        ),
{
}

/// The new tab group of [`grown_beside`] may be given its panels afterwards:
/// no other node says what it holds.
pub(crate) proof fn lemma_grown_refilled(
    m: LayoutModel,
    m2: LayoutModel,
    m3: LayoutModel,
    target: NodeId,
    h: NodeId,
    axis: Axis,
    side: Side,
    kind: KindModel,
    kind3: KindModel,
)
    requires
        m.core(),
        m.is_group(target),
        grown_beside(m, m2, target, h, axis, side, kind),
        m3.nodes == m2.nodes.insert(h, NodeModel { kind: kind3, ..m2.nodes[h] }),
    ensures
        grown_beside(m, m3, target, h, axis, side, kind3),
{
    m.lemma_node(target);
    let s2 = m2.nodes[target].parent.unwrap();
    assert(m3.nodes =~= nodes_beside(m, target, h, s2, axis, side, kind3));
}

/// Filtering by `p2` what `p1` kept is filtering by `p2`, when `p2` accepts
/// only what `p1` accepts.
proof fn lemma_keep_twice<T>(s: Seq<T>, p1: spec_fn(T) -> bool, p2: spec_fn(T) -> bool)
    requires
        forall|i: int| 0 <= i < s.len() && p2(#[trigger] s[i]) ==> p1(s[i]),
    ensures
        keep(keep(s, p1), p2) == keep(s, p2),
    decreases s.len(),
{
    if s.len() > 0 {
        let t = s.drop_last();
        assert forall|i: int| 0 <= i < t.len() && p2(#[trigger] t[i]) implies p1(t[i]) by {
            assert(t[i] == s[i]);
        }
        lemma_keep_twice(t, p1, p2);
        assert(s.last() == s[s.len() - 1]);
        if p1(s.last()) {
            assert(keep(t, p1).push(s.last()).drop_last() =~= keep(t, p1));
        }
    }
}

/// An element that `pred` refuses may be dropped from the front.
proof fn lemma_keep_after_refused<T>(a: T, s: Seq<T>, pred: spec_fn(T) -> bool)
    requires
        !pred(a),
    ensures
        keep(seq![a] + s, pred) == keep(s, pred),
    decreases s.len(),
{
    let t = seq![a] + s;
    if s.len() == 0 {
        assert(t.drop_last() =~= Seq::<T>::empty());
        assert(t.last() == a);
        assert(keep(t.drop_last(), pred) =~= Seq::<T>::empty());
    } else {
        assert(t.drop_last() =~= seq![a] + s.drop_last());
        assert(t.last() == s.last());
        lemma_keep_after_refused(a, s.drop_last(), pred);
    }
}

/// [`closes_leave`] holds over several closes when it holds over each: a
/// removed group never comes back, and focus moves only when its group goes.
pub(crate) proof fn lemma_closes_leave_trans(m: LayoutModel, c: LayoutModel, m2: LayoutModel)
    requires
        m.wf(),
        c.wf(),
        m2.wf(),
        closes_leave(m, c),
        closes_leave(c, m2),
        only_shrinks(m, c),
        only_shrinks(c, m2),
        forall|q: PanelId| #[trigger]
            m.info.contains_key(q) && m2.info.contains_key(q) ==> c.info.contains_key(q),
    ensures
        closes_leave(m, m2),
        only_shrinks(m, m2),
{
    let p1 = live_other(c.nodes, c.focus);
    let p2 = live_other(m2.nodes, m2.focus);
    let f = m.nodes[m.focus].region;
    assert(!p2(c.focus));
    assert forall|i: int| 0 <= i < m.mru.len() && p2(#[trigger] m.mru[i]) implies p1(m.mru[i]) by {
        assert(m.is_group(m.mru[i]));
    }
    lemma_keep_twice(m.mru, p1, p2);
    lemma_keep_after_refused(c.focus, keep(m.mru, p1), p2);
    assert(m2.mru == history_after(m, m2));
    m.lemma_region_root(m.focus);
    c.lemma_region_root(c.focus);
    m2.lemma_region_root(m2.focus);
    assert(m2.is_group(m.focus) ==> c.is_group(m.focus)) by {
        assert(m2.nodes.contains_key(m.focus) ==> c.nodes.contains_key(m.focus));
    }
    assert(m2.dock_visibility =~= docks_left(m, m2));
    assert(m2.zoomed == zoom_after(m, m2.focus)) by {
        if m.zoomed is Some && m2.focus == m.focus {
            assert(m2.is_group(m.focus));
        }
    }
    assert(marks_stay(m, m2)) by {
        reveal(LayoutModel::marks_wf);
        super::repair::lemma_marks_stay_trans(m, c, m2);
    }
}

/// An arrangement leaves itself alone.
pub(crate) proof fn lemma_closes_leave_self(m: LayoutModel)
    requires
        m.wf(),
    ensures
        closes_leave(m, m),
        only_shrinks(m, m),
{
    lemma_refocus_identity(m, m);
    assert(docks_left(m, m) =~= m.dock_visibility);
    reveal(LayoutModel::marks_wf);
    assert forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && m.info.contains_key(q) implies m.info[q].opened_by == mark_left(
        m.info[q].opened_by,
        m,
    ) by {
        assert(m.mark_ok(q));
    }
}

/// One close by `close`'s rules is [`closes_leave`] and [`only_shrinks`].
pub(crate) proof fn lemma_a_close_leaves(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    next: nat,
    key: ContextKey,
    start: Option<PanelId>,
)
    requires
        m.wf(),
        m2.wf(),
        m.info.contains_key(p),
        close_post(m, m2, p, next, key, start),
        close_frame(m, m2, p),
    ensures
        closes_leave(m, m2),
        only_shrinks(m, m2),
{
    let g = m.info[p].group;
    let r = m.nodes[g].region;
    m.lemma_panel(p);
    m.lemma_region_root(g);
    assert forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) implies m.nodes.contains_key(
        n,
    ) by {
        reveal(nodes_after_removal);
        if empties_group(m, p) {
            if let Some(s) = m.nodes[g].parent {
                m.lemma_node(s);
                let i = m.children(s).index_of(g);
                assert(m.nodes.contains_key(m.children(s)[heir_index(i)]));
            }
        }
    }
    assert forall|d: Region| #[trigger] m2.roots.contains_key(d) implies m.roots.contains_key(
        d,
    ) by {
        match d {
            Region::Centre => {},
            Region::Left => {},
            Region::Right => {},
            Region::Bottom => {},
        }
    }
    assert(groups_stable(m, m2));
    assert(m2.roots.contains_key(m.nodes[m.focus].region) ==> m2.nodes[m2.focus].region
        == m.nodes[m.focus].region) by {
        assert(m.is_group(m.focus));
    }
}

} // verus!
