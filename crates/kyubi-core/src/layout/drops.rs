// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a checked loader drops (LT-50, D110): the panels of the workspace a
//! loader made that the window cannot hold leave one by one, lowest
//! `PanelId` first, as `close` closes a panel, with the focus history
//! pinned after each as a close leaves it; then each dock's visibility is
//! set and the zoom cleared (`after_drops`).
#[cfg(verus_only)]
use super::account::bound_to;
use super::arena::Arena;
#[cfg(verus_only)]
use super::background::lemma_edge_leaf_is_a_group;
#[cfg(verus_only)]
use super::load::fresh;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::moves::panels_stay;
#[cfg(verus_only)]
use super::ops::*;
#[cfg(verus_only)]
use super::pick::edge_leaf;
use super::profile::admits;
#[cfg(verus_only)]
use super::profile::*;
#[cfg(verus_only)]
use super::repair::*;
#[cfg(verus_only)]
use super::reshape::{lemma_removal_dom, nodes_after_removal};
use super::restore::fresh_layout;
#[cfg(verus_only)]
use super::shape::{
    lemma_centre_root_holds, lemma_links_survive_step, lemma_made_start, lemma_no_second_start,
    lemma_start_stays, links_survive,
};
#[cfg(verus_only)]
use super::trace::*;
use super::util::index_of_panel;
#[cfg(verus_only)]
use super::util::{keep, lemma_keep_drop_first, lemma_push_contains};
#[cfg(verus_only)]
use super::*;
use super::{
    AccountHome, CloseTrace, ContextKey, Dropped, Layout, LayoutModel, PanelId, PanelRole,
    ProfileRef, Region, Visibility,
};
use vstd::prelude::*;

verus! {

/// Every panel of the centre of `m` is one of `victims`.
pub(crate) open spec fn centre_dropped(m: LayoutModel, victims: Seq<PanelId>) -> bool {
    forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && m.panel_region(q) is Centre ==> victims.contains(q)
}

/// What the first `k` drops of `victims` keep, from the arrangement `m` to
/// `c`, with the panel counter gone from `next0` to `nextk`. Exactly the
/// first `k` victims left; every panel that stays keeps its facts, its
/// group and its group's region, and its mark while its opener stays; a
/// panel that joined is a start panel of the centre, made when every panel
/// of the centre was a victim; at most one was made, and while it is there
/// it is the only panel of the centre's root; no dock's size changed, and
/// the links are those of what stays.
pub(crate) open spec fn drop_upto(
    m: LayoutModel,
    c: LayoutModel,
    victims: Seq<PanelId>,
    k: int,
    next0: nat,
    nextk: nat,
    key: ContextKey,
) -> bool {
    &&& forall|p: PanelId| #[trigger]
        m.info.contains_key(p) ==> (c.info.contains_key(p) <==> !victims.take(k).contains(p))
    &&& survivors_stay(m, c)
    &&& forall|q: PanelId| #[trigger]
        c.info.contains_key(q) && !m.info.contains_key(q) ==> c.info[q].facts == start_facts(key)
            && next0 <= q.spec_raw() < nextk && centre_dropped(m, victims) && c.panel_region(
            q,
        ) is Centre
    &&& next0 <= nextk <= next0 + 1
    &&& nextk == next0 + 1 ==> exists|s: PanelId| #[trigger]
        c.info.contains_key(s) && !m.info.contains_key(s) && c.roots.contains_key(Region::Centre)
            && c.is_group(c.roots[Region::Centre]) && c.tabs(c.roots[Region::Centre]) == seq![s]
    &&& marks_stay(m, c)
    &&& c.dock_size == m.dock_size
    &&& links_survive(m, c)
}

/// Victim `k` is a panel of `m` that a load drops, named once.
proof fn lemma_victim(
    m: LayoutModel,
    homes: Seq<AccountHome>,
    window: ProfileRef,
    named: spec_fn(PanelId) -> bool,
    victims: Seq<PanelId>,
    k: int,
)
    requires
        drop_list(m, homes, window, named, victims),
        0 <= k < victims.len(),
    ensures
        victims.contains(victims[k]),
        load_drops(m, homes, window, named, victims[k]),
        m.info.contains_key(victims[k]),
        m.info[victims[k]].facts.role !is Start,
        !victims.take(k).contains(victims[k]),
{
    let p = victims[k];
    assert(victims[k] == p);
    assert(victims.contains(p));
    if victims.take(k).contains(p) {
        let j = choose|j: int| 0 <= j < k && victims.take(k)[j] == p;
        assert(victims[j] == p);
        assert(victims[j].spec_raw() < victims[k].spec_raw());
    }
}

/// Nothing dropped yet keeps everything.
pub(crate) proof fn lemma_drop_start(
    m: LayoutModel,
    victims: Seq<PanelId>,
    next: nat,
    key: ContextKey,
)
    requires
        m.wf(),
    ensures
        drop_upto(m, m, victims, 0, next, next, key),
{
    reveal(LayoutModel::marks_wf);
    reveal(LayoutModel::links_wf);
    assert(victims.take(0) =~= Seq::<PanelId>::empty());
    assert forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && m.info.contains_key(q) implies m.info[q].opened_by == mark_left(
        m.info[q].opened_by,
        m,
    ) by {
        assert(m.mark_ok(q));
    }
    assert forall|from: PanelId, to: NodeId| #[trigger]
        m.links.contains(Link::Target { from, to }) implies m.is_group(to) by {
        assert(m.link_ok(Link::Target { from, to }));
    }
}

/// When victim `k` is the centre's last panel, every panel of the centre
/// of `m` is a victim.
proof fn lemma_last_centre_dropped(
    m: LayoutModel,
    c: LayoutModel,
    homes: Seq<AccountHome>,
    window: ProfileRef,
    named: spec_fn(PanelId) -> bool,
    victims: Seq<PanelId>,
    k: int,
    next0: nat,
    nextk: nat,
    key: ContextKey,
)
    requires
        c.wf(),
        drop_list(m, homes, window, named, victims),
        0 <= k < victims.len(),
        drop_upto(m, c, victims, k, next0, nextk, key),
        c.info.contains_key(victims[k]),
        last_centre_panel(c, victims[k]),
    ensures
        centre_dropped(m, victims),
{
    let p = victims[k];
    let g = c.info[p].group;
    c.lemma_panel(p);
    lemma_victim(m, homes, window, named, victims, k);
    assert forall|x: PanelId| #[trigger]
        m.info.contains_key(x) && m.panel_region(x) is Centre implies victims.contains(x) by {
        if !victims.take(k).contains(x) {
            assert(c.info.contains_key(x));
            lemma_centre_root_holds(c, g, x);
            let i = choose|i: int| 0 <= i < c.tabs(g).len() && c.tabs(g)[i] == x;
            let j = choose|j: int| 0 <= j < c.tabs(g).len() && c.tabs(g)[j] == p;
            assert(i == 0 && j == 0);
            assert(x == p);
        } else {
            let i = choose|i: int| 0 <= i < k && victims.take(k)[i] == x;
            assert(victims[i] == x);
        }
    }
}

/// One drop keeps `drop_upto`.
pub(crate) proof fn lemma_drop_step(
    m: LayoutModel,
    c: LayoutModel,
    c2: LayoutModel,
    homes: Seq<AccountHome>,
    window: ProfileRef,
    named: spec_fn(PanelId) -> bool,
    victims: Seq<PanelId>,
    k: int,
    next0: nat,
    nextk: nat,
    key: ContextKey,
    start: Option<PanelId>,
)
    requires
        m.wf(),
        m.panels_below(next0),
        drop_list(m, homes, window, named, victims),
        0 <= k < victims.len(),
        drop_upto(m, c, victims, k, next0, nextk, key),
        c.wf(),
        c2.wf(),
        c.info.contains_key(victims[k]),
        close_post(c, c2, victims[k], nextk, key, start),
        close_frame(c, c2, victims[k]),
    ensures
        drop_upto(m, c2, victims, k + 1, next0, nextk + made(start), key),
{
    let p = victims[k];
    let g = c.info[p].group;
    let r = c.nodes[g].region;
    lemma_victim(m, homes, window, named, victims, k);
    assert(victims.take(k + 1) =~= victims.take(k).push(p));
    lemma_push_contains(victims.take(k), p);
    c.lemma_panel(p);
    c.lemma_roots();
    if start is Some {
        let s = start.unwrap();
        assert(!m.info.contains_key(s)) by {
            if m.info.contains_key(s) {
                assert((s.spec_raw() as nat) < next0);
            }
        }
    }
    // A panel of `m` that `c2` holds was in `c`.

    assert forall|q: PanelId|
        m.info.contains_key(q) && c2.info.contains_key(q) implies #[trigger] c.info.contains_key(
        q,
    ) by {
        if start is Some && q == start.unwrap() {
            assert((q.spec_raw() as nat) < next0);
        }
    }
    // The start panel made before stays the centre's only panel.
    if nextk == next0 + 1 {
        let s = choose|s: PanelId| #[trigger]
            c.info.contains_key(s) && !m.info.contains_key(s) && c.roots.contains_key(
                Region::Centre,
            ) && c.is_group(c.roots[Region::Centre]) && c.tabs(c.roots[Region::Centre]) == seq![s];
        let root = c.roots[Region::Centre];
        assert(c.panel_region(s) is Centre);
        lemma_start_stays(m, c, c2, p, s, nextk, key, start);
        if r is Centre {
            lemma_centre_root_holds(c, root, p);
            let i = choose|i: int| 0 <= i < c.tabs(root).len() && c.tabs(root)[i] == p;
            assert(i == 0);
            assert(false);
        }
        assert(c.nodes[root].region is Centre);
        assert(c2.nodes.contains_key(root) && c2.nodes[root] == c.nodes[root]);
        assert(c2.roots.contains_key(Region::Centre) && c2.roots[Region::Centre] == root);
        assert(c2.info.contains_key(s) && !m.info.contains_key(s) && c2.roots.contains_key(
            Region::Centre,
        ) && c2.is_group(c2.roots[Region::Centre]) && c2.tabs(c2.roots[Region::Centre]) == seq![s]);
    }
    if start is Some {
        let s = start.unwrap();
        assert(nextk == next0);
        assert(last_centre_panel(c, p));
        lemma_last_centre_dropped(m, c, homes, window, named, victims, k, next0, nextk, key);
        lemma_made_start(c, c2, p, nextk, key, start);
        let root = c.roots[Region::Centre];
        c.lemma_root_group_alone(g, root);
        assert(root == g);
        assert(!empties_group(c, p));
        let i = choose|i: int| 0 <= i < c.tabs(g).len() && c.tabs(g)[i] == p;
        assert(i == 0);
        assert(c.tabs(g).index_of(p) == 0);
        assert(c2.tabs(g) =~= seq![s]);
        assert(c2.roots == c.roots);
        assert(c2.info.contains_key(s) && !m.info.contains_key(s) && c2.roots.contains_key(
            Region::Centre,
        ) && c2.is_group(c2.roots[Region::Centre]) && c2.tabs(c2.roots[Region::Centre]) == seq![s]);
    }
    assert forall|q: PanelId| #[trigger] m.info.contains_key(q) implies (c2.info.contains_key(q)
        <==> !victims.take(k + 1).contains(q)) by {
        if start is Some {
            assert((q.spec_raw() as nat) < next0);
        }
    }
    assert forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && c2.info.contains_key(q) implies c2.info[q].facts
        == m.info[q].facts && c2.info[q].group == m.info[q].group
        && c2.nodes[c2.info[q].group].region == m.nodes[m.info[q].group].region by {
        assert(c.info.contains_key(q));
        c.lemma_panel(q);
        let gq = c.info[q].group;
        if gq == g {
            if empties_group(c, p) {
                let i = choose|i: int| 0 <= i < c.tabs(g).len() && c.tabs(g)[i] == q;
                let j = choose|j: int| 0 <= j < c.tabs(g).len() && c.tabs(g)[j] == p;
                assert(i == 0 && j == 0);
                assert(q == p);
            }
        } else {
            assert(c.is_group(gq));
        }
    }
    assert forall|q: PanelId| #[trigger]
        c2.info.contains_key(q) && !m.info.contains_key(q) implies c2.info[q].facts == start_facts(
        key,
    ) && next0 <= q.spec_raw() < nextk + made(start) && centre_dropped(m, victims)
        && c2.panel_region(q) is Centre by {
        if c.info.contains_key(q) {
            lemma_start_stays(m, c, c2, p, q, nextk, key, start);
        } else {
            assert(start is Some && q == start.unwrap());
        }
    }
    // The marks.
    lemma_marks_stay_trans(m, c, c2);
    // The links.
    let removed = if empties_group(c, p) {
        Some(g)
    } else {
        None
    };
    let replacement = if empties_group(c, p) {
        repair_target(c, c2, g)
    } else {
        None
    };
    if empties_group(c, p) {
        lemma_removal_dom(c, g);
    }
    assert forall|n: NodeId| #[trigger]
        c2.nodes.contains_key(n) && m.nodes.contains_key(n) implies c.nodes.contains_key(n) by {
        if empties_group(c, p) {
            assert(nodes_after_removal(c, g).contains_key(n));
        }
    }
    assert forall|x: NodeId| #[trigger]
        c.is_group(x) && c2.nodes.contains_key(x) implies c2.is_group(x) by {}
    assert(panels_stay(c, c2));
    lemma_links_survive_step(m, c, c2, removed, replacement);
}

/// The first `k` drops of a trace keep `drop_upto`.
pub(crate) proof fn lemma_drop_trace(
    t: CloseTrace,
    m: LayoutModel,
    m2: LayoutModel,
    homes: Seq<AccountHome>,
    window: ProfileRef,
    named: spec_fn(PanelId) -> bool,
    victims: Seq<PanelId>,
    next: nat,
    next2: nat,
    key: ContextKey,
    k: int,
)
    requires
        m.wf(),
        m.panels_below(next),
        drop_list(m, homes, window, named, victims),
        closes_in_order(t, m, m2, victims, next, next2, key),
        0 <= k <= victims.len(),
    ensures
        drop_upto(m, t.mids[k], victims, k, next, t.nexts[k], key),
    decreases k,
{
    if k == 0 {
        lemma_drop_start(m, victims, next, key);
    } else {
        lemma_drop_trace(t, m, m2, homes, window, named, victims, next, next2, key, k - 1);
        assert(close_step(t, victims, key, k - 1));
        if k < victims.len() {
            assert(close_step(t, victims, key, k));
        }
        lemma_drop_step(
            m,
            t.mids[k - 1],
            t.mids[k],
            homes,
            window,
            named,
            victims,
            k - 1,
            next,
            t.nexts[k - 1],
            key,
            t.starts[k - 1],
        );
    }
}

/// What a load gives after its drops is well formed.
pub(crate) proof fn lemma_after_drops_wf(m: LayoutModel, m2: LayoutModel)
    requires
        m.wf(),
        m2.wf(),
    ensures
        after_drops(m, m2).wf(),
{
    let x = after_drops(m, m2);
    lemma_frame(m2, x);
    assert(x.docks_wf());
    assert(x.core());
    let f = m2.focus;
    m2.lemma_region_root(f);
    assert(x.focus_wf());
}

/// A load that drops nothing from a workspace without zoom, whose dock
/// tables have exactly the docks, shows that workspace.
pub(crate) proof fn lemma_after_no_drops(m: LayoutModel)
    requires
        m.wf(),
        m.zoomed is None,
        forall|r: Region| #[trigger] m.dock_visibility.contains_key(r) <==> r !is Centre,
    ensures
        after_drops(m, m) == m,
{
    assert(after_drops(m, m).dock_visibility =~= m.dock_visibility);
}

/// Every element of `s` meets `pred`, so the filter keeps them all.
proof fn lemma_filter_all(s: Seq<PanelId>, pred: spec_fn(PanelId) -> bool)
    requires
        forall|i: int| 0 <= i < s.len() ==> pred(#[trigger] s[i]),
    ensures
        s.filter(pred) == s,
    decreases s.len(),
{
    reveal(Seq::filter);
    if s.len() > 0 {
        let t = s.drop_last();
        assert forall|i: int| 0 <= i < t.len() implies pred(#[trigger] t[i]) by {
            assert(t[i] == s[i]);
        }
        lemma_filter_all(t, pred);
        assert(pred(s[s.len() - 1]));
        assert(s.filter(pred) =~= s);
    } else {
        assert(s.filter(pred) =~= s);
    }
}

/// What `dropped_on_load` says in terms of sets, and that what it gives
/// holds only accounts at home in `window` (LT-50, LT-51).
pub(crate) proof fn lemma_drops_keep(
    l: WorkspaceModel,
    l2: WorkspaceModel,
    homes: Seq<AccountHome>,
    window: ProfileRef,
    named: spec_fn(PanelId) -> bool,
    dropped: Dropped,
)
    requires
        l.wf(),
        dropped_on_load(l, l2, homes, window, named, dropped),
    ensures
        forall|q: PanelId| #[trigger]
            l.now.info.contains_key(q) ==> (l2.now.info.contains_key(q) <==> !load_drops(
                l.now,
                homes,
                window,
                named,
                q,
            )),
        forall|q: PanelId| #[trigger]
            l2.now.info.contains_key(q) && !l.now.info.contains_key(q) ==> l2.now.info[q].facts
                == start_facts(l.start) && drops_the_centre(l.now, homes, window, named),
        survivors_stay(l.now, l2.now),
        marks_stay(l.now, l2.now),
        l2.now.dock_size == l.now.dock_size,
        links_survive(l.now, l2.now),
        l2.now.zoomed is None,
        arrangement_admitted(l2.now, homes, window),
        spec_confined(l2, homes, window),
        dropped.other_profile <= dropped.panels,
        (forall|q: PanelId| !(#[trigger] named(q))) ==> dropped.other_profile == dropped.panels,
        (forall|q: PanelId| !(#[trigger] load_drops(l.now, homes, window, named, q)))
            ==> dropped.panels == 0 && l2.now == after_drops(l.now, l.now) && l2.next_panel
            == l.next_panel,
        drops_the_centre(l.now, homes, window, named) ==> {
            &&& l2.next_panel == l.next_panel + 1
            &&& l2.now.roots.contains_key(Region::Centre)
            &&& l2.now.is_group(l2.now.roots[Region::Centre])
            &&& exists|s: PanelId| #[trigger]
                l2.now.info.contains_key(s) && l2.now.tabs(l2.now.roots[Region::Centre]) == seq![s]
                    && l2.now.info[s].facts == start_facts(l.start)
        },
{
    let m = l.now;
    let (t, victims, m2) = choose|t: CloseTrace, victims: Seq<PanelId>, m2: LayoutModel|
        #![trigger drops_in_order(t, l.now, m2, victims, l.next_panel, l2.next_panel, l.start)]
        {
            &&& drop_list(l.now, homes, window, named, victims)
            &&& drops_in_order(t, l.now, m2, victims, l.next_panel, l2.next_panel, l.start)
            &&& l2.now == after_drops(l.now, m2)
            &&& dropped.panels == victims.len()
            &&& dropped.other_profile == other_profile_count(l.now, homes, window, victims)
        };
    let n = victims.len() as int;
    lemma_drop_trace(
        t,
        m,
        m2,
        homes,
        window,
        named,
        victims,
        l.next_panel,
        l2.next_panel,
        l.start,
        n,
    );
    assert(victims.take(n) =~= victims);
    assert(t.mids[n] == m2);
    assert(l2.now.info == m2.info);
    assert(l2.now.nodes == m2.nodes);
    // The counts.
    let pred = |q: PanelId| !spec_admits(homes, window, m.info[q].facts.accounts);
    victims.lemma_filter_len(pred);
    if forall|q: PanelId| !(#[trigger] named(q)) {
        assert forall|i: int| 0 <= i < victims.len() implies pred(#[trigger] victims[i]) by {
            lemma_victim(m, homes, window, named, victims, i);
        }
        lemma_filter_all(victims, pred);
    }
    if forall|q: PanelId| !(#[trigger] load_drops(l.now, homes, window, named, q)) {
        if victims.len() > 0 {
            lemma_victim(m, homes, window, named, victims, 0);
        }
        assert(m2 == m);
    }
    // What stays is admitted.

    assert forall|q: PanelId| #[trigger] l2.now.info.contains_key(q) implies spec_admits(
        homes,
        window,
        l2.now.info[q].facts.accounts,
    ) by {
        if m.info.contains_key(q) {
            m.lemma_panel(q);
            assert(!load_drops(m, homes, window, named, q));
        }
    }
    assert forall|a: AcctRef| #[trigger] spec_names(l2, a) implies spec_at_home(
        homes,
        a,
        window,
    ) by {
        let q = choose|q: PanelId| #[trigger]
            l2.now.info.contains_key(q) && bound_to(l2.now.info[q].facts, a);
        assert(spec_admits(homes, window, l2.now.info[q].facts.accounts));
    }
    // A centre the drops empty gets a start panel.
    if drops_the_centre(m, homes, window, named) {
        assert(centre_dropped(m, victims));
        m2.lemma_roots();
        let root = m2.roots[Region::Centre];
        if l2.next_panel == l.next_panel {
            let g = edge_leaf(m2.nodes, root, false);
            lemma_edge_leaf_is_a_group(m2, root, false);
            m2.lemma_node(g);
            let x = m2.tabs(g)[0];
            m2.lemma_tab(g, 0);
            if m.info.contains_key(x) {
                assert(m.panel_region(x) is Centre);
                assert(victims.contains(x));
            }
            assert(false);
        }
        assert(l2.next_panel == l.next_panel + 1);
        let s = choose|s: PanelId| #[trigger]
            m2.info.contains_key(s) && !m.info.contains_key(s) && m2.roots.contains_key(
                Region::Centre,
            ) && m2.is_group(m2.roots[Region::Centre]) && m2.tabs(m2.roots[Region::Centre]) == seq![
                s,
            ];
        assert(l2.now.info.contains_key(s) && l2.now.tabs(l2.now.roots[Region::Centre]) == seq![s]
            && l2.now.info[s].facts == start_facts(l.start));
    }
}

/// The focus history plays no part in the core, the marks or the links.
proof fn lemma_mru_free(c: LayoutModel, mru: Seq<NodeId>)
    requires
        c.wf(),
    ensures
        (LayoutModel { mru, ..c }).core(),
        (LayoutModel { mru, ..c }).marks_wf(),
        (LayoutModel { mru, ..c }).links_wf(),
{
    lemma_frame(c, LayoutModel { mru, ..c });
}

/// Repair reads of the arrangement only its trees and its panels' facts
/// and groups.
proof fn lemma_repaired_agree(
    a: LayoutModel,
    b: LayoutModel,
    links: ISet<Link>,
    removed: Option<NodeId>,
    replacement: Option<NodeId>,
    drop_thread: bool,
)
    requires
        a.nodes == b.nodes,
        a.info.dom() == b.info.dom(),
        forall|q: PanelId| #[trigger]
            a.info.contains_key(q) ==> a.info[q].facts == b.info[q].facts && a.info[q].group
                == b.info[q].group,
    ensures
        repaired_links(a, links, removed, replacement, drop_thread) == repaired_links(
            b,
            links,
            removed,
            replacement,
            drop_thread,
        ),
{
    assert forall|l: Link|
        #![trigger repaired_link(a, l, removed, replacement, drop_thread)]
        #![trigger repaired_link(b, l, removed, replacement, drop_thread)]
        repaired_link(a, l, removed, replacement, drop_thread) == repaired_link(
            b,
            l,
            removed,
            replacement,
            drop_thread,
        ) by {
        match l {
            Link::Target { from, to } => {
                assert(a.info.contains_key(from) == b.info.contains_key(from));
            },
            Link::Filter { from, to } => {
                assert(a.info.contains_key(from) == b.info.contains_key(from));
                assert(a.info.contains_key(to) == b.info.contains_key(to));
            },
        }
    }
    assert(repaired_links(a, links, removed, replacement, drop_thread) =~= repaired_links(
        b,
        links,
        removed,
        replacement,
        drop_thread,
    ));
}

/// A close whose result then has no zoom is still a close by `close`'s
/// rules (LT-4), from an arrangement without zoom.
pub(crate) proof fn lemma_close_unzoomed(
    c: LayoutModel,
    c1: LayoutModel,
    c2: LayoutModel,
    p: PanelId,
    next: nat,
    key: ContextKey,
    start: Option<PanelId>,
)
    requires
        c.wf(),
        c.zoomed is None,
        c.info.contains_key(p),
        close_post(c, c1, p, next, key, start),
        close_frame(c, c1, p),
        c2 == (LayoutModel { zoomed: None, ..c1 }),
    ensures
        close_post(c, c2, p, next, key, start),
        close_frame(c, c2, p),
{
    let g = c.info[p].group;
    c.lemma_panel(p);
    if empties_group(c, p) {
        lemma_repaired_agree(c2, c1, c.links, Some(g), repair_target(c, c1, g), true);
        assert(repair_target(c, c2, g) == repair_target(c, c1, g));
        assert(focus_after_removal(c, c2, g) == focus_after_removal(c, c1, g));
    } else {
        lemma_repaired_agree(c2, c1, c.links, None, None, true);
    }
}

/// A close whose focus history is then pinned as a load pins it is still
/// a close by `close`'s rules (LT-4), with the history `history_after`
/// says.
proof fn lemma_repinned(
    c: LayoutModel,
    c2: LayoutModel,
    c3: LayoutModel,
    p: PanelId,
    next: nat,
    key: ContextKey,
    start: Option<PanelId>,
)
    requires
        c.wf(),
        c2.wf(),
        c.info.contains_key(p),
        close_post(c, c2, p, next, key, start),
        close_frame(c, c2, p),
        c3 == ({
            let x = LayoutModel { mru: c.mru, ..c2 };
            LayoutModel {
                focus: c2.focus,
                zoomed: zoom_after(x, c2.focus),
                mru: mru_after(x, c2.focus),
                dock_visibility: shown_for(x, c2.focus),
                ..x
            }
        }),
    ensures
        close_post(c, c3, p, next, key, start),
        close_frame(c, c3, p),
        c3.mru == history_after(c, c3),
{
    let f = c2.focus;
    let x = LayoutModel { mru: c.mru, ..c2 };
    assert(shown_for(x, f) == c2.dock_visibility);
    assert(zoom_after(x, f) == c2.zoomed);
    assert(c3 == LayoutModel { mru: c3.mru, ..c2 });
    let g = c.info[p].group;
    c.lemma_panel(p);
    if empties_group(c, p) {
        lemma_repaired_agree(c3, c2, c.links, Some(g), repair_target(c, c2, g), true);
        assert(repair_target(c, c3, g) == repair_target(c, c2, g));
        assert(focus_after_removal(c, c3, g) == focus_after_removal(c, c2, g));
    } else {
        lemma_repaired_agree(c3, c2, c.links, None, None, true);
        let pred = live_other(c2.nodes, f);
        assert(f == c.focus);
        assert(c.mru[0] == f);
        assert forall|i: int| 1 <= i < c.mru.len() implies pred(#[trigger] c.mru[i]) by {
            assert(c.is_group(c.mru[i]));
            assert(c.mru[i] != c.mru[0]);
            if c.mru[i] != g {
                assert(c2.is_group(c.mru[i]));
            }
        }
        lemma_keep_drop_first(c.mru, pred);
        assert(c3.mru =~= c.mru);
    }
}

/// Panels in ascending `PanelId` order.
spec fn ascending(v: Seq<PanelId>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < v.len() ==> (#[trigger] v[i]).spec_raw() < (#[trigger] v[j]).spec_raw()
}

/// A sequence in ascending order stays so with a greater panel at its end.
proof fn lemma_ascending_push(v: Seq<PanelId>, x: PanelId)
    requires
        ascending(v),
        v.len() > 0 ==> v.last().spec_raw() < x.spec_raw(),
    ensures
        ascending(v.push(x)),
{
    let w = v.push(x);
    assert forall|i: int, j: int| 0 <= i < j < w.len() implies (#[trigger] w[i]).spec_raw() < (
    #[trigger] w[j]).spec_raw() by {
        assert(w[i] == v[i]);
        if j == v.len() {
            if i < v.len() - 1 {
                assert(v[i].spec_raw() < v[v.len() - 1].spec_raw());
            }
        } else {
            assert(w[j] == v[j]);
        }
    }
}

/// An element of a sequence without duplicates is not before its index.
proof fn lemma_not_before<T>(s: Seq<T>, i: int)
    requires
        s.no_duplicates(),
        0 <= i < s.len(),
    ensures
        !s.take(i).contains(s[i]),
        s.contains(s[i]),
        s.take(i + 1) == s.take(i).push(s[i]),
        forall|x: T| #[trigger] s.take(i + 1).contains(x) <==> s.take(i).contains(x) || x == s[i],
{
    assert(s.take(i + 1) =~= s.take(i).push(s[i]));
    lemma_push_contains(s.take(i), s[i]);
    if s.take(i).contains(s[i]) {
        let j = choose|j: int| 0 <= j < i && s.take(i)[j] == s[i];
        assert(s[j] == s[i]);
    }
}

/// `v` with `p` in its place in ascending order.
fn insert_ascending(v: &[PanelId], p: PanelId) -> (r: Vec<PanelId>)
    requires
        ascending(v@),
        !v@.contains(p),
    ensures
        ascending(r@),
        forall|cur: PanelId| r@.contains(cur) <==> v@.contains(cur) || cur == p,
{
    let mut r: Vec<PanelId> = Vec::new();
    let mut placed = false;
    let mut i: usize = 0;
    while i < v.len()
        invariant
            i <= v@.len(),
            ascending(v@),
            !v@.contains(p),
            ascending(r@),
            forall|cur: PanelId|
                r@.contains(cur) <==> v@.take(i as int).contains(cur) || (placed && cur == p),
            i < v@.len() && r@.len() > 0 ==> r@.last().spec_raw() < v@[i as int].spec_raw(),
            !placed && r@.len() > 0 ==> r@.last().spec_raw() < p.spec_raw(),
        decreases v@.len() - i,
    {
        let cur = v[i];
        proof {
            assert(v@.take(i as int + 1) =~= v@.take(i as int).push(cur));
            lemma_push_contains(v@.take(i as int), cur);
            assert(v@.contains(cur));
        }
        if !placed && p.raw() < cur.raw() {
            proof {
                lemma_ascending_push(r@, p);
                lemma_push_contains(r@, p);
            }
            r.push(p);
            placed = true;
        }
        proof {
            lemma_ascending_push(r@, cur);
            lemma_push_contains(r@, cur);
            if !placed {
                assert(cur != p);
                assert(cur.spec_raw() != p.spec_raw());
            }
            if i + 1 < v@.len() {
                assert(v@[i as int].spec_raw() < v@[i + 1].spec_raw());
            }
        }
        r.push(cur);
        i += 1;
    }
    if !placed {
        proof {
            lemma_ascending_push(r@, p);
            lemma_push_contains(r@, p);
        }
        r.push(p);
    }
    proof {
        assert(v@.take(v@.len() as int) =~= v@);
    }
    r
}

/// The panels a load drops from `a`, lowest `PanelId` first (LT-50).
fn drop_victims(
    a: &Arena,
    homes: &[AccountHome],
    window: ProfileRef,
    named: &Vec<PanelId>,
    Ghost(named_spec): Ghost<spec_fn(PanelId) -> bool>,
) -> (r: Vec<PanelId>)
    requires
        a.repr_ok(),
        forall|q: PanelId| #[trigger] named@.contains(q) <==> named_spec(q),
    ensures
        drop_list(a@, homes@, window, named_spec, r@),
{
    let ids = a.panel_ids();
    let mut out: Vec<PanelId> = Vec::new();
    let mut i: usize = 0;
    while i < ids.len()
        invariant
            i <= ids@.len(),
            a.repr_ok(),
            ids@.no_duplicates(),
            forall|p: PanelId| ids@.contains(p) <==> a@.info.contains_key(p),
            forall|q: PanelId| #[trigger] named@.contains(q) <==> named_spec(q),
            ascending(out@),
            forall|p: PanelId|
                out@.contains(p) <==> ids@.take(i as int).contains(p) && load_drops(
                    a@,
                    homes@,
                    window,
                    named_spec,
                    p,
                ),
        decreases ids@.len() - i,
    {
        let p = ids[i];
        proof {
            lemma_not_before(ids@, i as int);
        }
        let facts = a.panel_facts(p);
        let start = matches!(facts.role, PanelRole::Start);
        let here = admits(homes, window, facts.accounts);
        let at = index_of_panel(named, p);
        let listed = at.is_some();
        proof {
            assert(ids@[i as int] == p);
            assert(ids@.contains(p));
            assert(a@.info.contains_key(p));
            assert(facts == a@.info[p].facts);
            assert(start == (facts.role is Start));
            assert(here == spec_admits(homes@, window, facts.accounts));
            if listed {
                let j = at.unwrap();
                assert(named@[j as int] == p);
                assert(named@.contains(p));
            }
            assert(listed == named@.contains(p));
            assert(listed == named_spec(p));
        }
        let goes = !start && (!here || listed);
        proof {
            assert(goes == load_drops(a@, homes@, window, named_spec, p));
        }
        if goes {
            proof {
                assert(!out@.contains(p));
            }
            out = insert_ascending(out.as_slice(), p);
        }
        i += 1;
    }
    proof {
        assert(ids@.take(ids@.len() as int) =~= ids@);
    }
    out
}

/// Closes each of `victims` in order, by `close`'s rules, and pins the
/// focus history after each as `history_after` says (LT-50). Returns the
/// panel counter afterwards and the trace of the closes, or nothing when
/// the counter cannot give the start panel the emptied centre needs.
#[expect(clippy::type_complexity, reason = "the ghost tuple carries the proof's context")]
fn close_drops(
    a: &mut Arena,
    victims: &[PanelId],
    next: u64,
    key: ContextKey,
    Ghost(g): Ghost<(LayoutModel, Seq<AccountHome>, ProfileRef, spec_fn(PanelId) -> bool)>,
) -> (r: Result<(u64, Ghost<CloseTrace>), ()>)
    requires
        ({
            let (m, homes, window, named) = g;
            &&& old(a).repr_ok()
            &&& old(a)@ == m
            &&& m.wf()
            &&& m.panels_below(next as nat)
            &&& drop_list(m, homes, window, named, victims@)
        }),
    ensures
        ({
            let (m, homes, window, named) = g;
            match r {
                Ok((np, t)) => {
                    &&& final(a).repr_ok()
                    &&& final(a)@.wf()
                    &&& final(a)@.panels_below(np as nat)
                    &&& drops_in_order(t@, m, final(a)@, victims@, next as nat, np as nat, key)
                },
                Err(()) => next == u64::MAX && centre_dropped(m, victims@),
            }
        }),
{
    let ghost (m, homes, window, named) = g;
    let mut np = next;
    let ghost mut t = CloseTrace { mids: seq![m], starts: Seq::empty(), nexts: seq![next as nat] };
    let mut i: usize = 0;
    proof {
        lemma_drop_start(m, victims@, next as nat, key);
    }
    while i < victims.len()
        invariant
            i <= victims@.len(),
            g == (m, homes, window, named),
            m.wf(),
            m.panels_below(next as nat),
            drop_list(m, homes, window, named, victims@),
            a.repr_ok(),
            a@.wf(),
            a@.panels_below(np as nat),
            trace_upto(t, m, a@, victims@, i as int, next as nat, np as nat, key),
            forall|j: int| 0 <= j < i ==> #[trigger] history_step(t, j),
            drop_upto(m, a@, victims@, i as int, next as nat, np as nat, key),
        decreases victims@.len() - i,
    {
        let p = victims[i];
        let ghost c = a@;
        proof {
            lemma_victim(m, homes, window, named, victims@, i as int);
            assert(c.info.contains_key(p));
        }
        let prev = a.mru();
        match a.close_op(p, np, key) {
            Err(_e) => {
                proof {
                    assert(c.info[p].facts == m.info[p].facts);
                    assert(_e is Exhausted);
                    assert(np == u64::MAX);
                    assert(last_centre_panel(c, p));
                    assert(next as nat <= np as nat && np as nat <= next as nat + 1);
                    if np as nat == next as nat + 1 {
                        let s = choose|s: PanelId| #[trigger]
                            c.info.contains_key(s) && !m.info.contains_key(s)
                                && c.roots.contains_key(Region::Centre) && c.is_group(
                                c.roots[Region::Centre],
                            ) && c.tabs(c.roots[Region::Centre]) == seq![s];
                        lemma_no_second_start(c, m, p, s);
                    }
                    lemma_last_centre_dropped(
                        m,
                        c,
                        homes,
                        window,
                        named,
                        victims@,
                        i as int,
                        next as nat,
                        np as nat,
                        key,
                    );
                    assert(next == u64::MAX);
                    assert(centre_dropped(m, victims@));
                }
                return Err(());
            },
            Ok(out) => {
                let ghost c2 = a@;
                proof {
                    lemma_mru_free(c2, prev@);
                }
                a.set_mru(prev);
                let f = a.focus();
                a.focus_set(f);
                let ghost c3 = a@;
                proof {
                    lemma_repinned(c, c2, c3, p, np as nat, key, out.start);
                    lemma_drop_step(
                        m,
                        c,
                        c3,
                        homes,
                        window,
                        named,
                        victims@,
                        i as int,
                        next as nat,
                        np as nat,
                        key,
                        out.start,
                    );
                    let t2 = CloseTrace {
                        mids: t.mids.push(c3),
                        starts: t.starts.push(out.start),
                        nexts: t.nexts.push(np as nat + made(out.start)),
                    };
                    assert forall|j: int| 0 <= j < i + 1 implies #[trigger] close_step(
                        t2,
                        victims@,
                        key,
                        j,
                    ) by {
                        if j < i {
                            assert(close_step(t, victims@, key, j));
                        }
                    }
                    assert forall|j: int| 0 <= j < i + 1 implies #[trigger] history_step(t2, j) by {
                        if j < i {
                            assert(history_step(t, j));
                        }
                    }
                    t = t2;
                }
                if out.start.is_some() {
                    np += 1;
                }
            },
        }
        i += 1;
    }
    Ok((np, Ghost(t)))
}

/// The visibility dock `r` has after the drops took the arrangement `m`,
/// in which `r` had a tree when `had` and was `own`, to `a@`, whose focus
/// is in region `fr` (`visibility_after_drops`).
fn visibility_after(
    a: &Arena,
    r: Region,
    had: bool,
    own: Visibility,
    fr: Region,
    Ghost(m): Ghost<LayoutModel>,
) -> (v: Visibility)
    requires
        r !is Centre,
        had == m.roots.contains_key(r),
        own == m.dock_visibility[r],
        fr == a@.nodes[a@.focus].region,
    ensures
        v == visibility_after_drops(m, a@, r),
{
    if had && a.root(r).is_none() {
        Visibility::Hidden
    } else if fr.same(r) {
        match own {
            Visibility::Hidden => Visibility::Shown,
            _ => own,
        }
    } else {
        own
    }
}

/// How many of `victims` are bound to an account that is not at home in
/// `window` (`other_profile_count`).
fn count_other(a: &Arena, homes: &[AccountHome], window: ProfileRef, victims: &[PanelId]) -> (n:
    usize)
    requires
        a.repr_ok(),
        forall|i: int| 0 <= i < victims@.len() ==> a@.info.contains_key(#[trigger] victims@[i]),
    ensures
        n == other_profile_count(a@, homes@, window, victims@),
{
    let ghost pred = |q: PanelId| !spec_admits(homes@, window, a@.info[q].facts.accounts);
    let mut n: usize = 0;
    let mut i: usize = 0;
    proof {
        reveal(Seq::filter);
        assert(victims@.take(0) =~= Seq::<PanelId>::empty());
    }
    while i < victims.len()
        invariant
            i <= victims@.len(),
            n <= i,
            a.repr_ok(),
            forall|i: int| 0 <= i < victims@.len() ==> a@.info.contains_key(#[trigger] victims@[i]),
            pred == (|q: PanelId| !spec_admits(homes@, window, a@.info[q].facts.accounts)),
            n == victims@.take(i as int).filter(pred).len(),
        decreases victims@.len() - i,
    {
        let q = victims[i];
        let other = !admits(homes, window, a.panel_facts(q).accounts);
        if other {
            n += 1;
        }
        proof {
            reveal(Seq::filter);
            assert(victims@.take(i as int + 1).drop_last() =~= victims@.take(i as int));
            assert(victims@.take(i as int + 1).last() == q);
            assert(pred(q) == other);
            assert(n == victims@.take(i as int + 1).filter(pred).len());
        }
        i += 1;
    }
    proof {
        assert(victims@.take(victims@.len() as int) =~= victims@);
    }
    n
}

impl Layout {
    /// What a checked loader gives when the loader it checks gave this
    /// workspace (LT-50, D110): each panel a load drops (`load_drops`,
    /// `named` listing the panels the shell named) is closed by `close`'s
    /// rules, lowest `PanelId` first, the docks' visibility is set and the
    /// zoom cleared. This workspace is not changed. Nothing when the
    /// drops empty the centre and the panel counter cannot give the start
    /// panel that takes its place.
    pub(super) fn drop_on_load(
        &self,
        homes: &[AccountHome],
        named: &Vec<PanelId>,
        Ghost(named_spec): Ghost<spec_fn(PanelId) -> bool>,
    ) -> (r: Result<(Layout, Dropped), ()>)
        requires
            forall|q: PanelId| #[trigger] named@.contains(q) <==> named_spec(q),
        ensures
            match r {
                Ok((l2, dropped)) => dropped_on_load(
                    self@,
                    l2@,
                    homes@,
                    self@.profile,
                    named_spec,
                    dropped,
                ),
                Err(()) => self@.next_panel >= u64::MAX && drops_the_centre(
                    self@.now,
                    homes@,
                    self@.profile,
                    named_spec,
                ),
            },
    {
        proof {
            use_type_invariant(self);
        }
        let ghost l = self@;
        let ghost m = self.arena@;
        let mut a = self.arena.dup();
        let victims = drop_victims(&a, homes, self.profile, named, Ghost(named_spec));
        let other = count_other(&a, homes, self.profile, &victims);
        let hl = a.root(Region::Left).is_some();
        let hr = a.root(Region::Right).is_some();
        let hb = a.root(Region::Bottom).is_some();
        let vl = a.dock_visibility(Region::Left);
        let vr = a.dock_visibility(Region::Right);
        let vb = a.dock_visibility(Region::Bottom);
        proof {
            assert forall|i: int| 0 <= i < victims@.len() implies m.info.contains_key(
                #[trigger] victims@[i],
            ) by {
                lemma_victim(m, homes@, self.profile, named_spec, victims@, i);
            }
        }
        let (np, _gt) = match close_drops(
            &mut a,
            &victims,
            self.next_panel,
            self.start,
            Ghost((m, homes@, self.profile, named_spec)),
        ) {
            Err(()) => {
                proof {
                    assert forall|q: PanelId| #[trigger]
                        m.info.contains_key(q) && m.panel_region(q) is Centre implies load_drops(
                        m,
                        homes@,
                        self.profile,
                        named_spec,
                        q,
                    ) by {
                        assert(victims@.contains(q));
                    }
                }
                return Err(());
            },
            Ok(x) => x,
        };
        let ghost t = _gt@;
        let ghost m2 = a@;
        proof {
            a.lemma_dock_domains();
        }
        let fr = a.region(a.focus());
        let wl = visibility_after(&a, Region::Left, hl, vl, fr, Ghost(m));
        let wr = visibility_after(&a, Region::Right, hr, vr, fr, Ghost(m));
        let wb = visibility_after(&a, Region::Bottom, hb, vb, fr, Ghost(m));
        a.set_dock_visibility(Region::Left, wl);
        a.set_dock_visibility(Region::Right, wr);
        a.set_dock_visibility(Region::Bottom, wb);
        a.set_zoomed(None);
        proof {
            assert(a@.dock_visibility =~= IMap::new(
                |r: Region| r !is Centre,
                |r: Region| visibility_after_drops(m, m2, r),
            ));
            assert(a@ == after_drops(m, m2));
            lemma_after_drops_wf(m, m2);
        }
        let l2 = fresh_layout(a, np, self.start, self.profile);
        let dropped = Dropped { panels: victims.len(), other_profile: other };
        proof {
            assert(drops_in_order(t, l.now, m2, victims@, l.next_panel, l2@.next_panel, l.start));
        }
        Ok((l2, dropped))
    }
}

} // verus!
