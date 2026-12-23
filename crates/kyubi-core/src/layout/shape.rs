// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The shape-only form of a workspace (LT-37): the workspace without its
//! rooms, threads and spaces, for a save that keeps the shape alone.
//!
//! Every panel that shows a room, thread or space leaves. A centre group
//! left empty keeps its place and gets a start panel, so the centre's
//! shape is the same; a dock group left empty is removed, as `close`
//! removes it.
use super::arena::Arena;
use super::drops::insert_ascending;
#[cfg(verus_only)]
use super::drops::lemma_close_unzoomed;
#[cfg(verus_only)]
use super::frame::*;
#[cfg(verus_only)]
use super::links::lemma_distinct_within;
#[cfg(verus_only)]
use super::load::fresh;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::moves::panels_stay;
#[cfg(verus_only)]
use super::ops::*;
#[cfg(verus_only)]
use super::repair::*;
#[cfg(verus_only)]
use super::reshape::{lemma_removal_dom, lemma_removal_split, nodes_after_removal};
#[cfg(verus_only)]
use super::trace::*;
#[cfg(verus_only)]
use super::util::*;
use super::util::{get, index_of_node, vec_remove};
use super::weights::normalize_weights;
#[cfg(verus_only)]
use super::weights::{lemma_lt37_renormalized_weights_keep_the_minimum, normalized};
#[cfg(verus_only)]
use super::*;
use super::{
    ContextKey, EditError, Layout, NodeId, PanelAccounts, PanelFacts, PanelId, PanelRole, Region,
};
#[cfg(verus_only)]
use super::{MIN_WEIGHT, WEIGHT_TOTAL};
use vstd::prelude::*;

verus! {

/// A panel that a shape-only save drops: it shows a room, thread or space.
/// A start panel is never dropped.
pub open spec fn shaped_out(f: PanelFacts) -> bool {
    f.per_room && f.role !is Start
}

/// What blanking panel `p` does (LT-37): the fresh start panel `s`, which
/// carries no mark, takes its place as the single panel of its centre
/// group. Every other panel keeps its facts and its group, that group keeps
/// its place and its collapsed flag, every other node is as it was, and the
/// roots, the docks, focus, the zoom and the focus history do not change.
/// The links are repaired, so `p`'s links are gone.
pub open spec fn blank_post(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    next: nat,
    start_key: ContextKey,
    s: PanelId,
) -> bool {
    let g = m.info[p].group;
    &&& s.spec_raw() == next
    &&& !m.info.contains_key(s)
    &&& m2.info.dom() == m.info.dom().remove(p).insert(s)
    &&& m2.info[s].facts == start_facts(start_key)
    &&& m2.info[s].group == g
    &&& m2.info[s].opened_by is None
    &&& panels_stay(m, m2)
    &&& m2.nodes == m.nodes.insert(g, group_with(m, g, seq![s], 0))
    &&& m2.nodes.dom() == m.nodes.dom()
    &&& forall|n: NodeId| #[trigger] m.nodes.contains_key(n) && n != g ==> m2.nodes[n] == m.nodes[n]
    &&& m2.is_group(g)
    &&& m2.nodes[g].region == m.nodes[g].region
    &&& m2.tabs(g) == seq![s]
    &&& m2.roots == m.roots
    &&& m2.dock_size == m.dock_size
    &&& m2.dock_visibility == m.dock_visibility
    &&& m2.focus == m.focus
    &&& m2.zoomed == m.zoomed
    &&& m2.mru == m.mru
    &&& m2.links == repaired_links(m2, m.links, None, None, true)
}

/// LT-37: step `i` of trace `t` drops `victims[i]` as `shape_only` does: the
/// single panel of a centre group is blanked ([`blank_post`]), and any
/// other panel is closed by `close`'s rules, which make no start panel.
pub open spec fn shape_step(t: CloseTrace, victims: Seq<PanelId>, key: ContextKey, i: int) -> bool {
    let c = t.mids[i];
    let c2 = t.mids[i + 1];
    let p = victims[i];
    let g = c.info[p].group;
    &&& c.wf()
    &&& c.info.contains_key(p)
    &&& if c.nodes[g].region is Centre && c.tabs(g).len() == 1 {
        t.starts[i] matches Some(s) && blank_post(c, c2, p, t.nexts[i], key, s) && marks_stay(c, c2)
    } else {
        t.starts[i] is None && close_post(c, c2, p, t.nexts[i], key, None) && close_frame(c, c2, p)
    }
    &&& t.nexts[i + 1] == t.nexts[i] + made(t.starts[i])
}

/// Trace `t` holds exactly the first `k` steps of `victims`
/// ([`shape_step`]), from the arrangement `m` and the panel counter `next`
/// to `c` and `np`.
pub open spec fn shapes_upto(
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
    &&& forall|i: int| 0 <= i < k ==> #[trigger] shape_step(t, victims, key, i)
}

/// LT-37: trace `t` drops each of `victims`, in order, from the arrangement
/// `m` to `m2`, as `shape_only` does ([`shape_step`]).
pub open spec fn shapes_in_order(
    t: CloseTrace,
    m: LayoutModel,
    m2: LayoutModel,
    victims: Seq<PanelId>,
    next: nat,
    next2: nat,
    key: ContextKey,
) -> bool {
    shapes_upto(t, m, m2, victims, victims.len() as int, next, next2, key) && m2.wf()
}

/// LT-37 (L2-1): `shape_only` takes the arrangement `m` to `m2` one panel
/// after another ([`shapes_in_order`]). The panels dropped are those that
/// show a room, thread or space, each once, lowest `PanelId` first
/// ([`ascending`]), as a load drops panels. So one arrangement gives one
/// result.
pub open spec fn shaped_in_steps(
    m: LayoutModel,
    m2: LayoutModel,
    next: nat,
    next2: nat,
    key: ContextKey,
) -> bool {
    exists|t: CloseTrace, victims: Seq<PanelId>| #[trigger]
        shapes_in_order(t, m, m2, victims, next, next2, key) && ascending(victims) && forall|
            q: PanelId,
        |
            victims.contains(q) <==> m.info.contains_key(q) && shaped_out(m.info[q].facts)
}

/// The panels of `m` that a shape-only save keeps.
pub open spec fn kept_by_shape(m: LayoutModel) -> spec_fn(PanelId) -> bool {
    |q: PanelId| !shaped_out(m.info[q].facts)
}

/// LT-37 (L2-1): no tab group leaves region `r` in a shape-only save: `r`
/// is the centre, or a dock none of whose groups is left empty.
pub open spec fn region_whole(m: LayoutModel, r: Region) -> bool {
    r is Centre || forall|g: NodeId| #[trigger]
        m.is_group(g) && m.nodes[g].region == r ==> !emptied_by_shape(m)(g)
}

/// LT-37 (L2-1): the shape a shape-only save keeps, read from the
/// arrangement it started from.
///
/// A tab group that keeps a panel keeps those it keeps in their order, and
/// its active tab when that one stays. In the centre, and in a dock none of
/// whose groups is left empty, every split is whole, with its children and
/// its weights, and every group keeps its place and its collapsed flag. No
/// node joins. Focus, zoom, the focus history, the marks and the docks are
/// as closes leave them ([`closes_leave`]).
pub open spec fn shape_frame(m: LayoutModel, m2: LayoutModel) -> bool {
    &&& closes_leave(m, m2)
    &&& forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) ==> m.nodes.contains_key(n)
    &&& forall|g: NodeId| #[trigger]
        m.is_group(g) && !emptied_by_shape(m)(g) ==> {
            let a = m.tabs(g)[m.nodes[g].kind->active as int];
            &&& m2.is_group(g)
            &&& m2.tabs(g) == keep(m.tabs(g), kept_by_shape(m))
            &&& (kept_by_shape(m)(a) ==> m2.tabs(g)[m2.nodes[g].kind->active as int] == a)
        }
    &&& forall|n: NodeId| #[trigger]
        m.is_split(n) && region_whole(m, m.nodes[n].region) ==> m2.nodes.contains_key(n)
            && m2.nodes[n] == m.nodes[n]
    &&& forall|g: NodeId| #[trigger]
        m.is_group(g) && region_whole(m, m.nodes[g].region) ==> m2.is_group(g) && m2.nodes[g].parent
            == m.nodes[g].parent && m2.nodes[g].depth == m.nodes[g].depth && m2.is_collapsed(g)
            == m.is_collapsed(g)
}

/// LT-37: the links of `m2` are the links of `m` without those of the
/// panels and groups that left. A filter link between two panels that
/// stay is kept, and so is a target link from a panel that stays to a
/// group that stays. No link joins: a filter link of `m2` is one of `m`,
/// and a target link of `m2` belongs to a panel that had one in `m` (its
/// group may be the one LT-18's repair chose when its own was removed).
pub open spec fn links_survive(m: LayoutModel, m2: LayoutModel) -> bool {
    &&& forall|from: PanelId, to: PanelId| #[trigger]
        m.links.contains(Link::Filter { from, to }) && m2.info.contains_key(from)
            && m2.info.contains_key(to) ==> m2.links.contains(Link::Filter { from, to })
    &&& forall|from: PanelId, to: NodeId| #[trigger]
        m.links.contains(Link::Target { from, to }) && m2.info.contains_key(from)
            && m2.nodes.contains_key(to) ==> m2.links.contains(Link::Target { from, to })
            && m2.is_group(to)
    &&& forall|from: PanelId, to: PanelId| #[trigger]
        m2.links.contains(Link::Filter { from, to }) ==> m.links.contains(Link::Filter { from, to })
    &&& forall|from: PanelId, to: NodeId| #[trigger]
        m2.links.contains(Link::Target { from, to }) ==> exists|t0: NodeId|
            m.links.contains(Link::Target { from, to: t0 })
}

/// Every tab group of the centre is still a tab group of the centre.
pub open spec fn centre_kept(m: LayoutModel, m2: LayoutModel) -> bool {
    forall|g: NodeId| #[trigger]
        m.is_group(g) && m.nodes[g].region is Centre ==> m2.is_group(g)
            && m2.nodes[g].region is Centre
}

/// Every tab group that is still a node is still a tab group of the same
/// region.
pub open spec fn groups_stable(m: LayoutModel, m2: LayoutModel) -> bool {
    forall|x: NodeId| #[trigger]
        m.is_group(x) && m2.nodes.contains_key(x) ==> m2.is_group(x) && m2.nodes[x].region
            == m.nodes[x].region
}

/// What closing each of `victims` does (LT-37): exactly those panels
/// leave. Every panel that stays keeps its facts, its group and its
/// region; any panel that joins is a fresh start panel; no dock's size
/// changes; and the links are those of the panels and groups that stay
/// ([`links_survive`]). With `blank`, a centre group never leaves: its
/// last panel is replaced by a start panel.
pub open spec fn listed_post(
    m: LayoutModel,
    m2: LayoutModel,
    victims: Seq<PanelId>,
    blank: bool,
    next: nat,
    next2: nat,
    start_key: ContextKey,
) -> bool {
    &&& forall|q: PanelId| #[trigger]
        m.info.contains_key(q) ==> (m2.info.contains_key(q) <==> !victims.contains(q))
    &&& forall|q: PanelId| #[trigger]
        m2.info.contains_key(q) && !m.info.contains_key(q) ==> next <= q.spec_raw() < next2
            && m2.info[q].facts == start_facts(start_key)
    &&& survivors_stay(m, m2)
    &&& next <= next2
    &&& m2.dock_size == m.dock_size
    &&& (blank ==> centre_kept(m, m2))
    &&& groups_stable(m, m2)
    &&& links_survive(m, m2)
}

/// What `shape_only` does to the arrangement (LT-37): exactly the panels
/// that show a room, thread or space leave. Every panel that stays keeps
/// its facts, its group and its region; any panel that joins is a fresh
/// start panel; every centre group is still there; no dock's size changes;
/// the links are those of the panels and groups that stay
/// ([`links_survive`]); and the shape is the shape it had
/// ([`shape_frame`]).
pub open spec fn shape_post(
    m: LayoutModel,
    m2: LayoutModel,
    next: nat,
    next2: nat,
    start_key: ContextKey,
) -> bool {
    &&& forall|q: PanelId| #[trigger]
        m.info.contains_key(q) ==> (m2.info.contains_key(q) <==> !shaped_out(m.info[q].facts))
    &&& forall|q: PanelId| #[trigger]
        m2.info.contains_key(q) && !m.info.contains_key(q) ==> next <= q.spec_raw() < next2
            && m2.info[q].facts == start_facts(start_key)
    &&& survivors_stay(m, m2)
    &&& next <= next2
    &&& m2.dock_size == m.dock_size
    &&& centre_kept(m, m2)
    &&& groups_stable(m, m2)
    &&& links_survive(m, m2)
    &&& shape_frame(m, m2)
}

/// `s` lists the tab groups of the centre, each once.
pub open spec fn lists_centre(m: LayoutModel, s: Seq<NodeId>) -> bool {
    &&& s.no_duplicates()
    &&& forall|g: NodeId| #[trigger] s.contains(g) <==> m.is_group(g) && m.nodes[g].region is Centre
}

/// LT-37 (L2-3): the tab groups whose every panel a shape-only save drops.
/// A centre group among them is left empty and gets one start panel.
pub open spec fn emptied_by_shape(m: LayoutModel) -> spec_fn(NodeId) -> bool {
    |g: NodeId|
        forall|i: int|
            0 <= i < m.tabs(g).len() ==> shaped_out(m.info[#[trigger] m.tabs(g)[i]].facts)
}

/// LT-37 (L2-3): `shape_only` cannot be carried out: the centre groups it
/// leaves empty need more start panels than the panel counter can give.
/// Each takes the next number, so with `k` of them the counter at `next`
/// must reach `next + k`, which no panel counter passes `u64::MAX` to do.
pub open spec fn shape_spent(m: LayoutModel, next: nat) -> bool {
    exists|s: Seq<NodeId>| #[trigger]
        lists_centre(m, s) && next + keep(s, emptied_by_shape(m)).len() > u64::MAX
}

/// One step of `shape_only` keeps [`links_survive`]: an edit that removes
/// panels and at most one group, and repairs the links.
pub(crate) proof fn lemma_links_survive_step(
    m: LayoutModel,
    c: LayoutModel,
    c2: LayoutModel,
    removed: Option<NodeId>,
    replacement: Option<NodeId>,
)
    requires
        m.wf(),
        c.wf(),
        links_survive(m, c),
        c2.links == repaired_links(c2, c.links, removed, replacement, true),
        forall|q: PanelId| #[trigger]
            c2.info.contains_key(q) && m.info.contains_key(q) ==> c.info.contains_key(q),
        panels_stay(c, c2),
        forall|n: NodeId| #[trigger]
            c2.nodes.contains_key(n) && m.nodes.contains_key(n) ==> c.nodes.contains_key(n),
        forall|x: NodeId| #[trigger] c.is_group(x) && c2.nodes.contains_key(x) ==> c2.is_group(x),
        removed matches Some(g) ==> !c2.nodes.contains_key(g),
    ensures
        links_survive(m, c2),
{
    reveal(LayoutModel::links_wf);
    assert forall|from: PanelId, to: PanelId| #[trigger]
        m.links.contains(Link::Filter { from, to }) && c2.info.contains_key(from)
            && c2.info.contains_key(to) implies c2.links.contains(Link::Filter { from, to }) by {
        let l = Link::Filter { from, to };
        assert(m.link_ok(l));
        assert(c.info.contains_key(from) && c.info.contains_key(to));
        assert(c.links.contains(l));
        assert(c.link_ok(l));
        assert(c2.link_ok(l));
        assert(repaired_link(c2, l, removed, replacement, true) == Some(l));
    }
    assert forall|from: PanelId, to: NodeId| #[trigger]
        m.links.contains(Link::Target { from, to }) && c2.info.contains_key(from)
            && c2.nodes.contains_key(to) implies c2.links.contains(Link::Target { from, to })
        && c2.is_group(to) by {
        let l = Link::Target { from, to };
        assert(m.link_ok(l));
        assert(m.nodes.contains_key(to));
        assert(c.info.contains_key(from) && c.nodes.contains_key(to));
        assert(c.links.contains(l) && c.is_group(to));
        assert(c.link_ok(l));
        assert(c2.is_group(to));
        assert(c2.link_ok(l));
        assert(repaired_link(c2, l, removed, replacement, true) == Some(l));
    }
    assert forall|from: PanelId, to: PanelId| #[trigger]
        c2.links.contains(Link::Filter { from, to }) implies m.links.contains(
        Link::Filter { from, to },
    ) by {
        let l = Link::Filter { from, to };
        let o = choose|o: Link|
            c.links.contains(o) && #[trigger] repaired_link(c2, o, removed, replacement, true)
                == Some(l);
        assert(o == l);
    }
    assert forall|from: PanelId, to: NodeId| #[trigger]
        c2.links.contains(Link::Target { from, to }) implies exists|t0: NodeId|
        m.links.contains(Link::Target { from, to: t0 }) by {
        let l = Link::Target { from, to };
        let o = choose|o: Link|
            c.links.contains(o) && #[trigger] repaired_link(c2, o, removed, replacement, true)
                == Some(l);
        assert(o matches Link::Target { from: f, to: _ } && f == from);
        assert(c.links.contains(Link::Target { from, to: o->Target_to }));
    }
}

/// Every panel tab group `g` had in `m` is one of the first `k` of
/// `victims`.
pub open spec fn tabs_gone(m: LayoutModel, victims: Seq<PanelId>, k: int, g: NodeId) -> bool {
    forall|j: int| 0 <= j < m.tabs(g).len() ==> victims.take(k).contains(#[trigger] m.tabs(g)[j])
}

/// `gs` are different tab groups of `m`'s centre, and the first `k` of
/// `victims` are every panel they had.
pub open spec fn blanked_upto(
    m: LayoutModel,
    victims: Seq<PanelId>,
    k: int,
    gs: Seq<NodeId>,
) -> bool {
    &&& gs.no_duplicates()
    &&& forall|i: int|
        0 <= i < gs.len() ==> m.is_group(#[trigger] gs[i]) && m.nodes[gs[i]].region is Centre
            && tabs_gone(m, victims, k, gs[i])
}

/// What the first closes emptied stays emptied.
proof fn lemma_blanked_later(
    m: LayoutModel,
    victims: Seq<PanelId>,
    k: int,
    k2: int,
    gs: Seq<NodeId>,
)
    requires
        0 <= k <= k2 <= victims.len(),
        blanked_upto(m, victims, k, gs),
    ensures
        blanked_upto(m, victims, k2, gs),
{
    assert forall|i: int| 0 <= i < gs.len() implies m.is_group(#[trigger] gs[i])
        && m.nodes[gs[i]].region is Centre && tabs_gone(m, victims, k2, gs[i]) by {
        let t = m.tabs(gs[i]);
        assert forall|j: int| 0 <= j < t.len() implies victims.take(k2).contains(
            #[trigger] m.tabs(gs[i])[j],
        ) by {
            assert(victims.take(k).contains(t[j]));
            let x = choose|x: int| 0 <= x < victims.take(k).len() && victims.take(k)[x] == t[j];
            assert(victims.take(k2)[x] == t[j]);
        }
    }
}

/// Closing the panel `victims[k]` that its centre group `g` holds alone in
/// `c` empties one more group of `m`.
proof fn lemma_blanked_push(
    m: LayoutModel,
    c: LayoutModel,
    victims: Seq<PanelId>,
    k: int,
    gs: Seq<NodeId>,
)
    requires
        m.wf(),
        c.wf(),
        0 <= k < victims.len(),
        victims.no_duplicates(),
        m.info.contains_key(victims[k]),
        c.info.contains_key(victims[k]),
        survivors_stay(m, c),
        forall|q: PanelId| #[trigger]
            m.info.contains_key(q) ==> (c.info.contains_key(q) <==> !victims.take(k).contains(q)),
        c.tabs(c.info[victims[k]].group).len() == 1,
        c.nodes[c.info[victims[k]].group].region is Centre,
        blanked_upto(m, victims, k, gs),
    ensures
        blanked_upto(m, victims, k + 1, gs.push(c.info[victims[k]].group)),
{
    let p = victims[k];
    let g = c.info[p].group;
    c.lemma_panel(p);
    m.lemma_panel(p);
    lemma_blanked_later(m, victims, k, k + 1, gs);
    assert(!gs.contains(g)) by {
        if gs.contains(g) {
            let i = choose|i: int| 0 <= i < gs.len() && gs[i] == g;
            assert(tabs_gone(m, victims, k, gs[i]));
            let j = choose|j: int| 0 <= j < m.tabs(g).len() && m.tabs(g)[j] == p;
            assert(victims.take(k).contains(m.tabs(g)[j]));
        }
    }
    assert(tabs_gone(m, victims, k + 1, g)) by {
        assert forall|j: int| 0 <= j < m.tabs(g).len() implies victims.take(k + 1).contains(
            #[trigger] m.tabs(g)[j],
        ) by {
            let q = m.tabs(g)[j];
            m.lemma_tab(g, j);
            assert(victims.take(k + 1)[k] == p);
            if c.info.contains_key(q) {
                c.lemma_panel(q);
                assert(c.tabs(g)[0] == p && c.tabs(g)[0] == q);
            } else {
                let x = choose|x: int| 0 <= x < victims.take(k).len() && victims.take(k)[x] == q;
                assert(victims.take(k + 1)[x] == q);
            }
        }
    }
    let gs2 = gs.push(g);
    assert forall|i: int| 0 <= i < gs2.len() implies m.is_group(#[trigger] gs2[i])
        && m.nodes[gs2[i]].region is Centre && tabs_gone(m, victims, k + 1, gs2[i]) by {
        if i < gs.len() {
            assert(gs2[i] == gs[i]);
        }
    }
    assert forall|i: int, j: int| 0 <= i < gs2.len() && 0 <= j < gs2.len() && i != j implies gs2[i]
        != gs2[j] by {
        if i < gs.len() {
            assert(gs.contains(gs[i]));
        }
        if j < gs.len() {
            assert(gs.contains(gs[j]));
        }
    }
}

/// The centre's tab groups that hold one of the first `k` of `ids`, each
/// once.
proof fn lemma_centre_groups_of(m: LayoutModel, ids: Seq<PanelId>, k: int) -> (s: Seq<NodeId>)
    requires
        m.core(),
        0 <= k <= ids.len(),
        forall|i: int| 0 <= i < ids.len() ==> m.info.contains_key(#[trigger] ids[i]),
    ensures
        s.no_duplicates(),
        forall|g: NodeId| #[trigger] s.contains(g) ==> m.is_group(g) && m.nodes[g].region is Centre,
        forall|i: int|
            0 <= i < k && m.panel_region(#[trigger] ids[i]) is Centre ==> s.contains(
                m.info[ids[i]].group,
            ),
    decreases k,
{
    if k == 0 {
        Seq::empty()
    } else {
        let s0 = lemma_centre_groups_of(m, ids, k - 1);
        let g = m.info[ids[k - 1]].group;
        m.lemma_panel(ids[k - 1]);
        if m.nodes[g].region is Centre && !s0.contains(g) {
            lemma_push_contains(s0, g);
            let s = s0.push(g);
            assert forall|i: int, j: int|
                0 <= i < s.len() && 0 <= j < s.len() && i != j implies s[i] != s[j] by {
                if i < s0.len() {
                    assert(s0.contains(s0[i]));
                }
                if j < s0.len() {
                    assert(s0.contains(s0[j]));
                }
            }
            s
        } else {
            s0
        }
    }
}

/// LT-37 (L2-3): when the groups `gs` that a shape-only save emptied ask
/// for more start panels than the counter can give, the centre's groups it
/// must empty do ([`shape_spent`]). `ids` lists every panel.
proof fn lemma_shape_spent(
    m: LayoutModel,
    ids: Seq<PanelId>,
    victims: Seq<PanelId>,
    gs: Seq<NodeId>,
    next: nat,
)
    requires
        m.wf(),
        forall|q: PanelId| ids.contains(q) <==> m.info.contains_key(q),
        forall|q: PanelId| victims.contains(q) ==> shaped_out(m.info[q].facts),
        blanked_upto(m, victims, victims.len() as int, gs),
        next + gs.len() > u64::MAX,
    ensures
        shape_spent(m, next),
{
    assert forall|i: int| 0 <= i < ids.len() implies m.info.contains_key(#[trigger] ids[i]) by {
        assert(ids.contains(ids[i]));
    }
    let s = lemma_centre_groups_of(m, ids, ids.len() as int);
    assert(lists_centre(m, s)) by {
        assert forall|g: NodeId| #[trigger]
            s.contains(g) <==> m.is_group(g) && m.nodes[g].region is Centre by {
            if m.is_group(g) && m.nodes[g].region is Centre {
                m.lemma_node(g);
                m.lemma_tab(g, 0);
                assert(ids.contains(m.tabs(g)[0]));
                let i = choose|i: int| 0 <= i < ids.len() && ids[i] == m.tabs(g)[0];
                assert(m.panel_region(ids[i]) is Centre);
            }
        }
    }
    let emptied = keep(s, emptied_by_shape(m));
    assert(victims.take(victims.len() as int) =~= victims);
    assert forall|i: int| 0 <= i < gs.len() implies emptied.contains(#[trigger] gs[i]) by {
        let g = gs[i];
        assert(tabs_gone(m, victims, victims.len() as int, g));
        assert(emptied_by_shape(m)(g)) by {
            assert forall|j: int| 0 <= j < m.tabs(g).len() implies shaped_out(
                m.info[#[trigger] m.tabs(g)[j]].facts,
            ) by {
                assert(victims.contains(m.tabs(g)[j]));
            }
        }
        assert(s.contains(g));
        lemma_keep_contains(s, emptied_by_shape(m), g);
    }
    lemma_distinct_within(gs, emptied);
}

impl Arena {
    /// LT-37: when closing `p` would take its tab group out of a split
    /// that keeps two or more children, that split and the weights of the
    /// children that stay, in order.
    #[expect(clippy::question_mark, reason = "Verus's API-safety check rejects the `?` operator")]
    pub(crate) fn sibling_weights(&self, p: PanelId) -> (r: Option<(NodeId, Vec<u32>)>)
        requires
            self.repr_ok(),
            self@.core(),
            self@.info.contains_key(p),
        ensures
            r is Some <==> loses_child(self@, p),
            r matches Some((s, ws)) ==> {
                let g = self@.info[p].group;
                &&& self@.nodes[g].parent == Some(s)
                &&& ws@ == self@.weights(s).remove(self@.children(s).index_of(g))
            },
    {
        proof {
            self@.lemma_panel(p);
        }
        let g = self.panel_group(p);
        if self.tab_count(g) != 1 {
            return None;
        }
        let Some(s) = self.parent(g) else {
            return None;
        };
        proof {
            self@.lemma_node(g);
            self@.lemma_node(s);
        }
        if self.child_count(s) < 3 {
            return None;
        }
        let ch = self.children(s);
        let mut ws = self.weights(s);
        let Some(i) = index_of_node(&ch, g) else {
            return None;
        };
        proof {
            assert(ch@.index_of(g) == i as int);
        }
        let _gone = vec_remove(&mut ws, i);
        Some((s, ws))
    }

    /// LT-37: sets the weights of split `s` to the largest-remainder
    /// normalization of `rest`, the weights its children had before a
    /// sibling of theirs left.
    pub(crate) fn renormalize(&mut self, s: NodeId, rest: &Vec<u32>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.is_split(s),
            rest@.len() == old(self)@.children(s).len(),
            0 < wsum(rest@) <= WEIGHT_TOTAL,
            forall|i: int| 0 <= i < rest@.len() ==> #[trigger] rest@[i] >= MIN_WEIGHT,
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.wf(),
            normalized(rest@, final(self)@.weights(s)),
            final(self)@ == (LayoutModel {
                nodes: old(self)@.nodes.insert(
                    s,
                    NodeModel {
                        kind: KindModel::Split {
                            axis: old(self)@.nodes[s].kind->axis,
                            children: old(self)@.children(s),
                            weights: final(self)@.weights(s),
                        },
                        ..old(self)@.nodes[s]
                    },
                ),
                ..old(self)@
            }),
    {
        let ghost m = self@;
        if let Some(nw) = normalize_weights(rest) {
            proof {
                lemma_lt37_renormalized_weights_keep_the_minimum(rest@, nw@);
            }
            self.set_weights(s, nw);
            proof {
                assert forall|x: NodeId| #[trigger] m.is_group(x) implies self@.is_group(x)
                    && self@.nodes[x].region == m.nodes[x].region by {}
                lemma_wf_local(m, self@);
            }
        }
    }

    /// Replaces panel `p`, the single panel of a centre group, by a fresh
    /// start panel with the ID `next_panel` (LT-37).
    pub(crate) fn blank_op(&mut self, p: PanelId, next_panel: u64, start: ContextKey) -> (r: Result<
        PanelId,
        EditError,
    >)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
            old(self)@.info.contains_key(p),
            old(self)@.nodes[old(self)@.info[p].group].region is Centre,
            old(self)@.tabs(old(self)@.info[p].group).len() == 1,
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(s) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& blank_post(old(self)@, final(self)@, p, next_panel as nat, start, s)
                    &&& marks_stay(old(self)@, final(self)@)
                    &&& next_panel < u64::MAX
                    &&& final(self)@.panels_below(next_panel as nat + 1)
                },
                Err(e) => e is Exhausted && next_panel == u64::MAX && final(self)@ == old(self)@,
            },
    {
        let ghost m = self@;
        if next_panel == u64::MAX {
            return Err(EditError::Exhausted);
        }
        proof {
            m.lemma_panel(p);
        }
        let old_focus = self.focus();
        let s = PanelId { raw: next_panel };
        let facts = PanelFacts {
            context: start,
            role: PanelRole::Start,
            accounts: PanelAccounts::NoAccount,
            per_room: false,
        };
        let _r = self.replace_panel(p, s, facts);
        let ghost m1 = self@;
        let ghost g = m.info[p].group;
        proof {
            assert(m.is_group(m.focus));
            assert(m1.is_group(old_focus));
            assert forall|x: NodeId| #[trigger] m.is_group(x) implies m1.is_group(x)
                && m1.nodes[x].region == m.nodes[x].region by {}
            lemma_refocus_identity(m, m1);
        }
        self.finish(old_focus, None, None, true);
        proof {
            m.lemma_panel(p);
            lemma_marks_left(m, m1, self@);
            assert(marks_stay(m, self@)) by {
                assert forall|q: PanelId| #[trigger]
                    m.info.contains_key(q) && self@.info.contains_key(
                        q,
                    ) implies self@.info[q].opened_by == mark_left(m.info[q].opened_by, self@) by {
                    assert(q != p && q != s);
                    assert(m1.info[q] == m.info[q]);
                }
            }
            assert(_r.1 == 0);
            assert(m.tabs(g).update(0, s) =~= seq![s]);
            assert(self@.info.dom() =~= m.info.dom().remove(p).insert(s));
            assert(self@.info.contains_key(s));
            assert(self@.nodes.dom() =~= m.nodes.dom());
        }
        Ok(s)
    }

    /// `shape_only`: closes every panel that shows a room, thread or space
    /// (LT-37). The single panel of a centre group is replaced by a start
    /// panel; any other is closed by `close`'s rules. Returns the panel
    /// counter afterwards.
    pub(crate) fn shape_only_op(&mut self, next_panel: u64, start_key: ContextKey) -> (r: Result<
        u64,
        EditError,
    >)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(next2) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& shape_post(
                        old(self)@,
                        final(self)@,
                        next_panel as nat,
                        next2 as nat,
                        start_key,
                    )
                    &&& shaped_in_steps(
                        old(self)@,
                        final(self)@,
                        next_panel as nat,
                        next2 as nat,
                        start_key,
                    )
                    &&& marks_stay(old(self)@, final(self)@)
                    &&& final(self)@.panels_below(next2 as nat)
                },
                Err(e) => e is Exhausted && shape_spent(old(self)@, next_panel as nat),
            },
    {
        let ghost m = self@;
        let ids = self.panel_ids();
        let mut victims: Vec<PanelId> = Vec::new();
        let mut i: usize = 0;
        while i < ids.len()
            invariant
                i <= ids@.len(),
                self.repr_ok(),
                self@ == m,
                ids@.no_duplicates(),
                forall|q: PanelId| ids@.contains(q) <==> m.info.contains_key(q),
                ascending(victims@),
                forall|q: PanelId|
                    victims@.contains(q) <==> ids@.take(i as int).contains(q) && shaped_out(
                        m.info[q].facts,
                    ),
            decreases ids@.len() - i,
        {
            let q0 = get(&ids, i);
            proof {
                assert(ids@.contains(ids@[i as int]));
                lemma_push_contains(ids@.take(i as int), q0);
                assert(ids@.take(i as int + 1) =~= ids@.take(i as int).push(q0));
                if ids@.take(i as int).contains(q0) {
                    let x = choose|x: int|
                        0 <= x < ids@.take(i as int).len() && ids@.take(i as int)[x] == q0;
                    assert(ids@[x] == ids@[i as int]);
                }
            }
            let facts = self.panel_facts(q0);
            if facts.per_room && !matches!(facts.role, PanelRole::Start) {
                victims = insert_ascending(victims.as_slice(), q0);
            }
            i += 1;
        }
        proof {
            assert(ids@.take(ids@.len() as int) =~= ids@);
            lemma_ascending_distinct(victims@);
            assert forall|i: int| 0 <= i < victims@.len() implies m.info.contains_key(
                #[trigger] victims@[i],
            ) && m.info[victims@[i]].facts.role !is Start by {
                assert(victims@.contains(victims@[i]));
            }
        }
        match self.close_listed(&victims, true, next_panel, start_key) {
            Ok(next2) => {
                proof {
                    let t = choose|t: CloseTrace| #[trigger]
                        shapes_in_order(
                            t,
                            m,
                            self@,
                            victims@,
                            next_panel as nat,
                            next2 as nat,
                            start_key,
                        );
                    lemma_shape_frame(
                        t,
                        m,
                        self@,
                        victims@,
                        next_panel as nat,
                        next2 as nat,
                        start_key,
                    );
                }
                Ok(next2)
            },
            Err(e) => {
                proof {
                    let gs = choose|gs: Seq<NodeId>| #[trigger]
                        blanked_upto(m, victims@, victims@.len() as int, gs) && next_panel
                            + gs.len() > u64::MAX;
                    lemma_shape_spent(m, ids@, victims@, gs, next_panel as nat);
                }
                Err(e)
            },
        }
    }

    /// Closes each of `victims`, which are distinct panels other than
    /// start panels (LT-37). With `blank`, as `shape_only` asks, the single
    /// panel of a centre group is replaced by a start panel, and every
    /// other panel is closed by `close`'s rules. Without it, as `prune`
    /// asks, every panel is closed by `close`'s rules and a split that
    /// loses a child and keeps two or more has its weights re-normalized by
    /// largest remainder. Returns the panel counter afterwards.
    pub(crate) fn close_listed(
        &mut self,
        victims: &Vec<PanelId>,
        blank: bool,
        next_panel: u64,
        start_key: ContextKey,
    ) -> (r: Result<u64, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
            victims@.no_duplicates(),
            forall|i: int|
                0 <= i < victims@.len() ==> old(self)@.info.contains_key(#[trigger] victims@[i])
                    && old(self)@.info[victims@[i]].facts.role !is Start,
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(next2) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& listed_post(
                        old(self)@,
                        final(self)@,
                        victims@,
                        blank,
                        next_panel as nat,
                        next2 as nat,
                        start_key,
                    )
                    &&& final(self)@.panels_below(next2 as nat)
                    &&& (blank ==> marks_stay(old(self)@, final(self)@))
                    &&& closes_leave(old(self)@, final(self)@)
                    &&& (blank ==> exists|t: CloseTrace| #[trigger]
                        shapes_in_order(
                            t,
                            old(self)@,
                            final(self)@,
                            victims@,
                            next_panel as nat,
                            next2 as nat,
                            start_key,
                        ))
                    &&& (!blank ==> exists|t: CloseTrace| #[trigger]
                        prunes_in_order(
                            t,
                            old(self)@,
                            final(self)@,
                            victims@,
                            next_panel as nat,
                            next2 as nat,
                            start_key,
                        ))
                    // Without `blank`, a workspace without zoom keeps none,
                    // and the start panel made is in the centre.
                    &&& (!blank && old(self)@.zoomed is None ==> final(self)@.zoomed is None)
                    &&& (!blank ==> next2 as nat <= next_panel as nat + 1)
                    &&& (!blank && next2 as nat == next_panel as nat + 1 ==> exists|s: PanelId|
                     #[trigger]
                        final(self)@.info.contains_key(s) && !old(self)@.info.contains_key(s)
                            && final(self)@.info[s].facts == start_facts(start_key)
                            && final(self)@.panel_region(s) is Centre)
                },
                // With `blank`, more centre groups lost every panel than
                // the counter can give start panels.
                Err(e) => e is Exhausted && (blank ==> exists|gs: Seq<NodeId>| #[trigger]
                    blanked_upto(old(self)@, victims@, victims@.len() as int, gs) && next_panel
                        + gs.len() > u64::MAX),
            },
            // Without `blank`, at most one start panel is made, when the
            // counter is first asked, so a counter below its end suffices.
            !blank && next_panel < u64::MAX ==> r is Ok,
    {
        let ghost m = self@;
        let ghost mut first: Option<PanelId> = None;
        // With `blank`, the centre groups whose last panel a start panel has
        // replaced: one number of the counter each.
        let ghost mut blanked: Seq<NodeId> = Seq::empty();
        // A prune of a workspace without zoom clears the zoom a close may
        // leave, so that what it gives has none (LT-50).
        let unzoomed = !blank && self.zoomed().is_none();
        proof {
            reveal(LayoutModel::links_wf);
            lemma_closes_leave_self(m);
            assert(links_survive(m, m)) by {
                assert forall|from: PanelId, to: NodeId| #[trigger]
                    m.links.contains(Link::Target { from, to }) implies m.is_group(to) by {
                    assert(m.link_ok(Link::Target { from, to }));
                }
            }
        }
        let mut np = next_panel;
        let mut k: usize = 0;
        let ghost mut t = CloseTrace {
            mids: seq![m],
            starts: Seq::empty(),
            nexts: seq![next_panel as nat],
        };
        while k < victims.len()
            invariant
                !blank ==> prunes_upto(
                    t,
                    m,
                    self@,
                    victims@,
                    k as int,
                    next_panel as nat,
                    np as nat,
                    start_key,
                ),
                blank ==> shapes_upto(
                    t,
                    m,
                    self@,
                    victims@,
                    k as int,
                    next_panel as nat,
                    np as nat,
                    start_key,
                ),
                closes_leave(m, self@),
                only_shrinks(m, self@),
                self.aged(*old(self)),
                m == old(self)@,
                k <= victims@.len(),
                self.repr_ok(),
                self@.wf(),
                m.wf(),
                m.panels_below(next_panel as nat),
                self@.panels_below(np as nat),
                next_panel <= np,
                victims@.no_duplicates(),
                forall|i: int|
                    0 <= i < victims@.len() ==> m.info.contains_key(#[trigger] victims@[i])
                        && m.info[victims@[i]].facts.role !is Start,
                forall|q: PanelId| #[trigger]
                    m.info.contains_key(q) ==> (self@.info.contains_key(q) <==> !victims@.take(
                        k as int,
                    ).contains(q)),
                forall|q: PanelId| #[trigger]
                    self@.info.contains_key(q) && !m.info.contains_key(q) ==> next_panel
                        <= q.spec_raw() < np && self@.info[q].facts == start_facts(start_key),
                survivors_stay(m, self@),
                self@.dock_size == m.dock_size,
                blank ==> centre_kept(m, self@),
                blank ==> blanked_upto(m, victims@, k as int, blanked) && np == next_panel
                    + blanked.len(),
                !blank ==> np <= next_panel + 1,
                !blank ==> (np == next_panel + 1 <==> first is Some),
                !blank && first is Some ==> self@.info.contains_key(first.unwrap())
                    && !m.info.contains_key(first.unwrap()) && self@.panel_region(
                    first.unwrap(),
                ) is Centre,
                unzoomed == (!blank && m.zoomed is None),
                unzoomed ==> self@.zoomed is None,
                groups_stable(m, self@),
                links_survive(m, self@),
            decreases victims@.len() - k,
        {
            let p = get(victims, k);
            let ghost c = self@;
            let ghost before = *self;
            proof {
                assert(victims@.contains(victims@[k as int]));
                lemma_push_contains(victims@.take(k as int), p);
                assert(victims@.take(k as int + 1) =~= victims@.take(k as int).push(p));
                if victims@.take(k as int).contains(p) {
                    let x = choose|x: int|
                        0 <= x < victims@.take(k as int).len() && victims@.take(k as int)[x] == p;
                    assert(victims@[x] == victims@[k as int]);
                }
                assert(c.info.contains_key(p));
                c.lemma_panel(p);
                m.lemma_panel(p);
            }
            let g = self.panel_group(p);
            let in_place = blank && self.tab_count(g) == 1
                && matches!(
                self.region(g),
                Region::Centre
            );
            // The weights to re-normalize, read before the group goes.
            let rest = if blank {
                None
            } else {
                self.sibling_weights(p)
            };
            let ghost np0 = np as nat;
            let ghost mut step_start: Option<PanelId> = None;
            let ghost removed: Option<NodeId>;
            let ghost replacement: Option<NodeId>;
            proof {
                if in_place {
                    lemma_blanked_push(m, c, victims@, k as int, blanked);
                    blanked = blanked.push(g);
                    lemma_blanked_later(m, victims@, k as int + 1, victims@.len() as int, blanked);
                } else if blank {
                    lemma_blanked_later(m, victims@, k as int, k as int + 1, blanked);
                }
            }
            if in_place {
                match self.blank_op(p, np, start_key) {
                    Ok(_s) => {
                        proof {
                            step_start = Some(_s);
                            lemma_blank_leaves(c, self@, p, np as nat, start_key, _s);
                        }
                        np += 1;
                    },
                    Err(e) => {
                        return Err(e);
                    },
                }
                proof {
                    removed = None;
                    replacement = None;
                }
            } else {
                match self.close_op(p, np, start_key) {
                    Ok(out) => {
                        proof {
                            step_start = out.start;
                            if !blank {
                                match first {
                                    Some(s) => {
                                        lemma_start_stays(
                                            m,
                                            c,
                                            self@,
                                            p,
                                            s,
                                            np as nat,
                                            start_key,
                                            out.start,
                                        );
                                    },
                                    None => {
                                        if out.start is Some {
                                            lemma_made_start(
                                                c,
                                                self@,
                                                p,
                                                np as nat,
                                                start_key,
                                                out.start,
                                            );
                                            assert(!m.info.contains_key(out.start.unwrap()));
                                            first = out.start;
                                        }
                                    },
                                }
                            }
                        }
                        if unzoomed {
                            let ghost c1z = self@;
                            self.unzoom();
                            proof {
                                lemma_close_unzoomed(
                                    c,
                                    c1z,
                                    self@,
                                    p,
                                    np as nat,
                                    start_key,
                                    out.start,
                                );
                            }
                        }
                        proof {
                            lemma_a_close_leaves(c, self@, p, np as nat, start_key, out.start);
                        }
                        if out.start.is_some() {
                            np += 1;
                        }
                    },
                    Err(e) => {
                        proof {
                            if !blank && next_panel < u64::MAX {
                                assert(c.info[p].facts == m.info[p].facts);
                                if e is Exhausted {
                                    lemma_no_second_start(c, m, p, first.unwrap());
                                }
                            }
                        }
                        return Err(e);
                    },
                }
                proof {
                    if empties_group(c, p) {
                        removed = Some(g);
                        replacement = repair_target(c, self@, g);
                    } else {
                        removed = None;
                        replacement = None;
                    }
                }
            }
            proof {
                let c2 = self@;
                before.lemma_dead_not_live();
                self.lemma_dead_not_live();
                assert forall|q: PanelId| #[trigger]
                    m.info.contains_key(q) && c2.info.contains_key(q) implies c2.info[q].facts
                    == m.info[q].facts && c2.info[q].group == m.info[q].group
                    && c2.nodes[c2.info[q].group].region == m.nodes[m.info[q].group].region by {
                    assert(c.info.contains_key(q));
                    c.lemma_panel(q);
                    c2.lemma_panel(q);
                    let gq = c.info[q].group;
                    if gq == g {
                    } else {
                        assert(c.is_group(gq));
                    }
                }
                if blank {
                    assert forall|x: NodeId| #[trigger]
                        m.is_group(x) && m.nodes[x].region is Centre implies c2.is_group(x)
                        && c2.nodes[x].region is Centre by {
                        assert(c.is_group(x) && c.nodes[x].region is Centre);
                    }
                }
                assert forall|n: NodeId| #[trigger]
                    c2.nodes.contains_key(n) && m.nodes.contains_key(
                        n,
                    ) implies c.nodes.contains_key(n) by {
                    if !c.nodes.contains_key(n) {
                        assert(before.dead().contains(n));
                        assert(self.dead().contains(n));
                    }
                }
                assert forall|x: NodeId| #[trigger]
                    c.is_group(x) && c2.nodes.contains_key(x) implies c2.is_group(x) by {}
                assert forall|x: NodeId| #[trigger]
                    m.is_group(x) && c2.nodes.contains_key(x) implies c2.is_group(x)
                    && c2.nodes[x].region == m.nodes[x].region by {
                    assert(m.nodes.contains_key(x));
                    assert(c.nodes.contains_key(x));
                    assert(c.is_group(x) && c.nodes[x].region == m.nodes[x].region);
                }
                lemma_links_survive_step(m, c, c2, removed, replacement);
                assert(survivors_stay(m, c2));
                assert(groups_stable(m, c2));
                assert(blank ==> centre_kept(m, c2));
                lemma_closes_leave_trans(m, c, c2);
            }
            let ghost c1 = self@;
            if let Some((s, ws)) = rest {
                proof {
                    lemma_removal_split(c, g);
                    c.lemma_node(s);
                    let i = c.children(s).index_of(g);
                    lemma_wsum_remove(c.weights(s), i);
                    lemma_remove_props(c.weights(s), i);
                    lemma_wsum_bound(c.weights(s), i);
                    lemma_wsum_bound(ws@, 0);
                    assert forall|x: int| 0 <= x < ws@.len() implies #[trigger] ws@[x]
                        >= MIN_WEIGHT by {
                        if x < i {
                            assert(ws@[x] == c.weights(s)[x]);
                        } else {
                            assert(ws@[x] == c.weights(s)[x + 1]);
                        }
                    }
                }
                proof {
                    if first is Some {
                        c1.lemma_panel(first.unwrap());
                    }
                }
                self.renormalize(s, &ws);
                proof {
                    lemma_reweighed_keeps(m, c1, self@, s);
                    if first is Some {
                        let gf = c1.info[first.unwrap()].group;
                        assert(gf != s);
                        assert(self@.nodes[gf] == c1.nodes[gf]);
                    }
                }
            }
            proof {
                if !blank {
                    t =
                    lemma_prune_push(
                        t,
                        m,
                        c,
                        c1,
                        self@,
                        victims@,
                        k as int,
                        next_panel as nat,
                        np0,
                        start_key,
                        step_start,
                    );
                } else {
                    t =
                    lemma_shape_push(
                        t,
                        m,
                        c,
                        self@,
                        victims@,
                        k as int,
                        next_panel as nat,
                        np0,
                        start_key,
                        step_start,
                    );
                }
            }
            k += 1;
        }
        proof {
            assert(victims@.take(victims@.len() as int) =~= victims@);
            if !blank && np as nat == next_panel as nat + 1 {
                let s = first.unwrap();
                assert(self@.info.contains_key(s) && !m.info.contains_key(s) && self@.info[s].facts
                    == start_facts(start_key) && self@.panel_region(s) is Centre);
            }
            if !blank {
                assert(prunes_in_order(
                    t,
                    m,
                    self@,
                    victims@,
                    next_panel as nat,
                    np as nat,
                    start_key,
                ));
            } else {
                assert(shapes_in_order(
                    t,
                    m,
                    self@,
                    victims@,
                    next_panel as nat,
                    np as nat,
                    start_key,
                ));
            }
        }
        Ok(np)
    }
}

impl Layout {
    /// The shape-only form of this workspace (LT-37): a new workspace with
    /// the same trees, docks and links, without the panels that show a
    /// room, thread or space. A centre group they leave empty gets one
    /// start panel; a dock group they leave empty is removed, by `close`'s
    /// rules, and the links of the panels and groups that left go with
    /// them. Its histories are empty. This workspace is not changed.
    ///
    /// # Errors
    ///
    /// `Exhausted` exactly when the centre groups left empty need more
    /// start panels than the panel counter can give (`shape_spent`).
    /// Nothing else refuses it.
    pub fn shape_only(&self) -> (r: Result<Layout, EditError>)
        ensures
            match r {
                Ok(l) => {
                    &&& shape_post(self@.now, l@.now, self@.next_panel, l@.next_panel, self@.start)
                    &&& shaped_in_steps(
                        self@.now,
                        l@.now,
                        self@.next_panel,
                        l@.next_panel,
                        self@.start,
                    )
                    // LT-55 (D110): a panel that stays keeps its mark while
                    // the panel that opened it stays, so the shape-only
                    // form saves no mark that was not on screen.
                    &&& marks_stay(self@.now, l@.now)
                    &&& fresh(l@, self@.start)
                    &&& l@.profile == self@.profile
                },
                Err(e) => e is Exhausted && shape_spent(self@.now, self@.next_panel),
            },
            // L2-3, in literal terms: a centre that shows no room, thread
            // or space needs no start panel, and the shape-only form is
            // always made.
            (forall|q: PanelId| #[trigger]
                self@.now.info.contains_key(q) && self@.now.panel_region(q) is Centre
                    ==> !self@.now.info[q].facts.per_room) ==> r is Ok,
    {
        proof {
            use_type_invariant(self);
        }
        let mut arena = self.arena.dup();
        match arena.shape_only_op(self.next_panel, self.start) {
            Err(e) => {
                proof {
                    lemma_spent_shows_a_room(self@.now, self@.next_panel);
                }
                Err(e)
            },
            Ok(next_panel) => Ok(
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
            ),
        }
    }
}

/// When the centre groups a shape-only save empties need more start panels
/// than the counter can give, there is such a group, and it shows a room.
proof fn lemma_spent_shows_a_room(m: LayoutModel, next: nat)
    requires
        m.wf(),
        next <= u64::MAX,
        shape_spent(m, next),
    ensures
        exists|q: PanelId| #[trigger]
            m.info.contains_key(q) && m.panel_region(q) is Centre && m.info[q].facts.per_room,
{
    let s = choose|s: Seq<NodeId>| #[trigger]
        lists_centre(m, s) && next + keep(s, emptied_by_shape(m)).len() > u64::MAX;
    let g = keep(s, emptied_by_shape(m))[0];
    assert(keep(s, emptied_by_shape(m)).contains(g));
    lemma_keep_contains(s, emptied_by_shape(m), g);
    assert(s.contains(g));
    m.lemma_node(g);
    m.lemma_tab(g, 0);
    assert(m.info.contains_key(m.tabs(g)[0]));
}

/// A panel of a centre whose root is the tab group `g` is one of `g`'s.
pub(crate) proof fn lemma_centre_root_holds(c: LayoutModel, g: NodeId, x: PanelId)
    requires
        c.wf(),
        c.is_group(g),
        c.nodes[g].parent is None,
        c.nodes[g].region is Centre,
        c.info.contains_key(x),
        c.panel_region(x) is Centre,
    ensures
        c.info[x].group == g,
        c.tabs(g).contains(x),
{
    c.lemma_panel(x);
    c.lemma_root_group_alone(g, c.info[x].group);
}

/// A panel `p` of `m` is not the centre's last while a panel `s` that
/// joined since `m` is in the centre too.
pub(crate) proof fn lemma_no_second_start(c: LayoutModel, m: LayoutModel, p: PanelId, s: PanelId)
    requires
        c.wf(),
        c.info.contains_key(p),
        m.info.contains_key(p),
        c.info.contains_key(s),
        !m.info.contains_key(s),
        c.panel_region(s) is Centre,
        last_centre_panel(c, p),
    ensures
        false,
{
    let g = c.info[p].group;
    c.lemma_panel(p);
    lemma_centre_root_holds(c, g, s);
    let t = c.tabs(g);
    let i = choose|i: int| 0 <= i < t.len() && t[i] == s;
    let j = choose|j: int| 0 <= j < t.len() && t[j] == p;
    assert(i == 0 && j == 0);
}

/// A close by `close`'s rules of a panel `p` of `m`, while a panel `s`
/// that joined since `m` is in the centre, makes no start panel and keeps
/// `s` in the centre.
pub(crate) proof fn lemma_start_stays(
    m: LayoutModel,
    c: LayoutModel,
    c2: LayoutModel,
    p: PanelId,
    s: PanelId,
    next: nat,
    key: ContextKey,
    start: Option<PanelId>,
)
    requires
        c.wf(),
        c.info.contains_key(p),
        m.info.contains_key(p),
        c.info.contains_key(s),
        !m.info.contains_key(s),
        c.panel_region(s) is Centre,
        close_post(c, c2, p, next, key, start),
    ensures
        start is None,
        c2.info.contains_key(s),
        c2.panel_region(s) is Centre,
{
    if last_centre_panel(c, p) {
        lemma_no_second_start(c, m, p, s);
    }
    assert(s != p);
    let g = c.info[p].group;
    let gs = c.info[s].group;
    c.lemma_panel(s);
    c.lemma_panel(p);
    assert(c2.info.contains_key(s));
    assert(c2.info[s].group == gs);
    if gs == g {
        if empties_group(c, p) {
            let t = c.tabs(g);
            let i = choose|i: int| 0 <= i < t.len() && t[i] == s;
            let j = choose|j: int| 0 <= j < t.len() && t[j] == p;
            assert(i == 0 && j == 0);
        }
    } else {
        assert(c.is_group(gs));
    }
}

/// A close by `close`'s rules that makes a start panel puts it in the
/// centre.
pub(crate) proof fn lemma_made_start(
    c: LayoutModel,
    c2: LayoutModel,
    p: PanelId,
    next: nat,
    key: ContextKey,
    start: Option<PanelId>,
)
    requires
        c.wf(),
        c.info.contains_key(p),
        close_post(c, c2, p, next, key, start),
        start is Some,
    ensures
        c2.info.contains_key(start.unwrap()),
        c2.panel_region(start.unwrap()) is Centre,
        start.unwrap().spec_raw() == next,
{
    assert(last_centre_panel(c, p));
    assert(!empties_group(c, p));
}

/// LT-37: a blanked panel leaves the rest alone, as a close does.
proof fn lemma_blank_leaves(
    c: LayoutModel,
    c2: LayoutModel,
    p: PanelId,
    next: nat,
    key: ContextKey,
    s: PanelId,
)
    requires
        c.wf(),
        c.info.contains_key(p),
        blank_post(c, c2, p, next, key, s),
        marks_stay(c, c2),
    ensures
        closes_leave(c, c2),
        only_shrinks(c, c2),
{
    c.lemma_panel(p);
    lemma_refocus_identity(c, c2);
    assert(c2.dock_visibility =~= docks_left(c, c2));
}

/// LT-37: a trace of `shape_only` with one more step.
proof fn lemma_shape_push(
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
        shapes_upto(t, m, c, victims, k, next, np, key),
        k < victims.len(),
        c.wf(),
        c.info.contains_key(victims[k]),
        ({
            let p = victims[k];
            let g = c.info[p].group;
            if c.nodes[g].region is Centre && c.tabs(g).len() == 1 {
                start matches Some(s) && blank_post(c, c2, p, np, key, s) && marks_stay(c, c2)
            } else {
                start is None && close_post(c, c2, p, np, key, None) && close_frame(c, c2, p)
            }
        }),
    ensures
        shapes_upto(t2, m, c2, victims, k + 1, next, np + made(start), key),
{
    let t2 = CloseTrace {
        mids: t.mids.push(c2),
        starts: t.starts.push(start),
        nexts: t.nexts.push(np + made(start)),
    };
    assert forall|i: int| 0 <= i < k + 1 implies #[trigger] shape_step(t2, victims, key, i) by {
        if i < k {
            assert(shape_step(t, victims, key, i));
        }
    }
    t2
}

/// The panels that are not among the first `k` of `victims`.
spec fn not_among(victims: Seq<PanelId>, k: int) -> spec_fn(PanelId) -> bool {
    |q: PanelId| !victims.take(k).contains(q)
}

/// Tab group `g` of `m` once the first `k` of `victims` are gone: it holds
/// the others in their order, with its active tab active if that stays.
spec fn tabs_held(
    m: LayoutModel,
    c: LayoutModel,
    victims: Seq<PanelId>,
    k: int,
    g: NodeId,
) -> bool {
    let a = m.tabs(g)[m.nodes[g].kind->active as int];
    &&& c.is_group(g)
    &&& c.nodes[g].region == m.nodes[g].region
    &&& c.tabs(g) == keep(m.tabs(g), not_among(victims, k))
    &&& (not_among(victims, k)(a) ==> c.tabs(g)[c.nodes[g].kind->active as int] == a)
}

/// Tab group `g` has the place and the collapsed flag it had.
spec fn place_held(m: LayoutModel, c: LayoutModel, g: NodeId) -> bool {
    &&& c.is_group(g)
    &&& c.nodes[g].parent == m.nodes[g].parent
    &&& c.nodes[g].depth == m.nodes[g].depth
    &&& c.nodes[g].region == m.nodes[g].region
    &&& c.is_collapsed(g) == m.is_collapsed(g)
}

/// LT-37: what [`shape_frame`] says of the trees, after the first `k` of
/// `victims` are dropped.
spec fn shape_held(m: LayoutModel, c: LayoutModel, victims: Seq<PanelId>, k: int) -> bool {
    &&& forall|q: PanelId| #[trigger]
        m.info.contains_key(q) ==> (c.info.contains_key(q) <==> not_among(victims, k)(q))
    &&& forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && c.info.contains_key(q) ==> c.info[q].group == m.info[q].group
    &&& forall|n: NodeId| #[trigger] c.nodes.contains_key(n) ==> m.nodes.contains_key(n)
    &&& forall|g: NodeId| #[trigger]
        m.is_group(g) && !tabs_gone(m, victims, k, g) ==> tabs_held(m, c, victims, k, g)
    &&& forall|n: NodeId| #[trigger]
        m.is_split(n) && region_whole(m, m.nodes[n].region) ==> c.nodes.contains_key(n)
            && c.nodes[n] == m.nodes[n]
    &&& forall|g: NodeId| #[trigger]
        m.is_group(g) && region_whole(m, m.nodes[g].region) ==> place_held(m, c, g)
}

/// LT-37: one more panel dropped keeps [`shape_held`]. A group leaves only
/// from a dock, and only when every panel it had is dropped, so its region
/// is not whole.
proof fn lemma_shape_held_step(
    t: CloseTrace,
    m: LayoutModel,
    victims: Seq<PanelId>,
    k: int,
    key: ContextKey,
)
    requires
        m.wf(),
        0 <= k < victims.len(),
        m.panels_below(t.nexts[k]),
        victims.no_duplicates(),
        forall|q: PanelId| #[trigger]
            victims.contains(q) ==> m.info.contains_key(q) && shaped_out(m.info[q].facts),
        shape_step(t, victims, key, k),
        shape_held(m, t.mids[k], victims, k),
    ensures
        shape_held(m, t.mids[k + 1], victims, k + 1),
{
    let c = t.mids[k];
    let c2 = t.mids[k + 1];
    let p = victims[k];
    let g = c.info[p].group;
    let was = not_among(victims, k);
    let now = not_among(victims, k + 1);
    assert(victims.contains(p));
    c.lemma_panel(p);
    c.lemma_node(g);
    m.lemma_panel(p);
    assert(victims.take(k + 1) =~= victims.take(k).push(p));
    lemma_push_contains(victims.take(k), p);
    assert forall|q: PanelId| #[trigger] now(q) <==> was(q) && q != p by {}
    assert(!tabs_gone(m, victims, k, g)) by {
        let i = choose|i: int| 0 <= i < m.tabs(g).len() && m.tabs(g)[i] == p;
        assert(!victims.take(k).contains(m.tabs(g)[i]));
    }
    if c.tabs(g).len() == 1 {
        assert forall|i: int| 0 <= i < m.tabs(g).len() implies victims.take(k + 1).contains(
            #[trigger] m.tabs(g)[i],
        ) by {
            lemma_keep_contains(m.tabs(g), was, m.tabs(g)[i]);
        }
        assert(emptied_by_shape(m)(g)) by {
            assert forall|i: int| 0 <= i < m.tabs(g).len() implies shaped_out(
                m.info[#[trigger] m.tabs(g)[i]].facts,
            ) by {
                let v = victims.take(k + 1);
                let x = choose|x: int| 0 <= x < v.len() && v[x] == m.tabs(g)[i];
                assert(victims.contains(victims[x]));
            }
        }
    }
    assert forall|x: NodeId| #[trigger]
        m.is_group(x) && !tabs_gone(m, victims, k + 1, x) implies tabs_held(
        m,
        c2,
        victims,
        k + 1,
        x,
    ) by {
        lemma_shape_held_tabs(t, m, victims, k, key, x);
    }
    if empties_group(c, p) {
        lemma_removal_dom(c, g);
    }
}

/// LT-37: the tabs of a group that keeps one after step `k`.
proof fn lemma_shape_held_tabs(
    t: CloseTrace,
    m: LayoutModel,
    victims: Seq<PanelId>,
    k: int,
    key: ContextKey,
    x: NodeId,
)
    requires
        m.wf(),
        0 <= k < victims.len(),
        m.info.contains_key(victims[k]),
        shape_step(t, victims, key, k),
        shape_held(m, t.mids[k], victims, k),
        m.is_group(x),
        !tabs_gone(m, victims, k + 1, x),
        x == t.mids[k].info[victims[k]].group ==> t.mids[k].tabs(x).len() >= 2,
        not_among(victims, k)(victims[k]),
    ensures
        tabs_held(m, t.mids[k + 1], victims, k + 1, x),
{
    let c = t.mids[k];
    let c2 = t.mids[k + 1];
    let p = victims[k];
    let g = c.info[p].group;
    let was = not_among(victims, k);
    let now = not_among(victims, k + 1);
    assert(victims.take(k + 1) =~= victims.take(k).push(p));
    lemma_push_contains(victims.take(k), p);
    assert forall|q: PanelId| #[trigger] now(q) <==> was(q) && q != p by {}
    m.lemma_node(x);
    if x == g {
        c.lemma_panel(p);
        let j = choose|j: int| 0 <= j < c.tabs(g).len() && c.tabs(g)[j] == p;
        assert(c.tabs(g).index_of(p) == j);
        lemma_keep_all_but(m.tabs(g), was, now, j);
        lemma_remove_props(c.tabs(g), j);
    } else {
        assert forall|i: int| 0 <= i < m.tabs(x).len() implies was(#[trigger] m.tabs(x)[i]) == now(
            m.tabs(x)[i],
        ) by {
            m.lemma_tab(x, i);
        }
        lemma_keep_agree(m.tabs(x), was, now);
    }
}

/// LT-37: [`shape_held`] after any number of steps.
proof fn lemma_shape_held(
    t: CloseTrace,
    m: LayoutModel,
    m2: LayoutModel,
    victims: Seq<PanelId>,
    k: int,
    next: nat,
    next2: nat,
    key: ContextKey,
)
    requires
        m.wf(),
        m.panels_below(next),
        shapes_in_order(t, m, m2, victims, next, next2, key),
        victims.no_duplicates(),
        forall|q: PanelId| #[trigger]
            victims.contains(q) ==> m.info.contains_key(q) && shaped_out(m.info[q].facts),
        0 <= k <= victims.len(),
    ensures
        shape_held(m, t.mids[k], victims, k),
        next <= t.nexts[k],
    decreases k,
{
    if k > 0 {
        lemma_shape_held(t, m, m2, victims, k - 1, next, next2, key);
        assert(shape_step(t, victims, key, k - 1));
        lemma_shape_held_step(t, m, victims, k - 1, key);
    } else {
        assert forall|g: NodeId| #[trigger] m.is_group(g) implies tabs_held(
            m,
            m,
            victims,
            0,
            g,
        ) by {
            lemma_keep_all(m.tabs(g), not_among(victims, 0));
        }
    }
}

/// LT-37 (L2-1): [`shape_frame`] from the steps.
proof fn lemma_shape_frame(
    t: CloseTrace,
    m: LayoutModel,
    m2: LayoutModel,
    victims: Seq<PanelId>,
    next: nat,
    next2: nat,
    key: ContextKey,
)
    requires
        m.wf(),
        m.panels_below(next),
        shapes_in_order(t, m, m2, victims, next, next2, key),
        victims.no_duplicates(),
        forall|q: PanelId|
            victims.contains(q) <==> m.info.contains_key(q) && shaped_out(m.info[q].facts),
        closes_leave(m, m2),
    ensures
        shape_frame(m, m2),
{
    let n = victims.len() as int;
    lemma_shape_held(t, m, m2, victims, n, next, next2, key);
    assert(victims.take(n) =~= victims);
    assert forall|g: NodeId| #[trigger] m.is_group(g) && !emptied_by_shape(m)(g) implies ({
        let a = m.tabs(g)[m.nodes[g].kind->active as int];
        &&& m2.is_group(g)
        &&& m2.tabs(g) == keep(m.tabs(g), kept_by_shape(m))
        &&& (kept_by_shape(m)(a) ==> m2.tabs(g)[m2.nodes[g].kind->active as int] == a)
    }) by {
        assert forall|i: int| 0 <= i < m.tabs(g).len() implies not_among(victims, n)(
            #[trigger] m.tabs(g)[i],
        ) == kept_by_shape(m)(m.tabs(g)[i]) by {
            m.lemma_tab(g, i);
        }
        lemma_keep_agree(m.tabs(g), not_among(victims, n), kept_by_shape(m));
        let i = choose|i: int|
            0 <= i < m.tabs(g).len() && !shaped_out(m.info[#[trigger] m.tabs(g)[i]].facts);
        assert(!victims.take(n).contains(m.tabs(g)[i]));
    }
}

/// Changing the weights of a split keeps what `close_listed` has
/// established about the panels, the tab groups and the links.
proof fn lemma_reweighed_keeps(m: LayoutModel, c1: LayoutModel, c2: LayoutModel, s: NodeId)
    requires
        c1.is_split(s),
        c2 == (LayoutModel { nodes: c1.nodes.insert(s, c2.nodes[s]), ..c1 }),
        c2.nodes[s].kind is Split,
        c2.nodes[s].region == c1.nodes[s].region,
    ensures
        survivors_stay(m, c1) ==> survivors_stay(m, c2),
        groups_stable(m, c1) ==> groups_stable(m, c2),
        centre_kept(m, c1) ==> centre_kept(m, c2),
        links_survive(m, c1) ==> links_survive(m, c2),
        closes_leave(m, c1) ==> closes_leave(m, c2),
        only_shrinks(m, c1) ==> only_shrinks(m, c2),
{
    lemma_keep_agree(m.mru, live_other(c1.nodes, c1.focus), live_other(c2.nodes, c1.focus));
    assert forall|x: NodeId| c1.is_group(x) == c2.is_group(x) by {}
    if links_survive(m, c1) {
        assert forall|from: PanelId, to: NodeId| #[trigger]
            m.links.contains(Link::Target { from, to }) && c2.info.contains_key(from)
                && c2.nodes.contains_key(to) implies c2.links.contains(Link::Target { from, to })
            && c2.is_group(to) by {
            assert(c1.nodes.contains_key(to));
        }
    }
}

} // verus!
