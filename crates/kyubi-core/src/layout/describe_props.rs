// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a save keeps, said a second time (LT-53, LT-54).
//!
//! The second independent mutation pass (2026-12-14) found four rules of
//! `describe`'s specification that only one spec function stated: that a
//! start panel is never left out, that a dock the previews emptied is
//! saved hidden, that the previews leave lowest `PanelId` first, and that
//! a description lists no link twice. Each lemma here states one of them
//! over the workspace's own panels or the description's own entries. None
//! of their conclusions names `left_out`, `leaves_out`,
//! `saved_visibility` or `describes`' clause on the links, so a wrong
//! reading of one of those is false of a lemma here.
#[cfg(verus_only)]
use super::desc::*;
#[cfg(verus_only)]
use super::describe::*;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::ops::*;
#[cfg(verus_only)]
use super::trace::*;
#[cfg(verus_only)]
use super::*;
use vstd::prelude::*;

verus! {

/// Region `r` holds a panel of `m`.
pub open spec fn holds_a_panel(m: LayoutModel, r: Region) -> bool {
    exists|p: PanelId| #[trigger] m.info.contains_key(p) && m.panel_region(p) == r
}

/// Region `r` holds a panel of `m` that carries no preview mark.
pub open spec fn holds_a_panel_without_preview_mark(m: LayoutModel, r: Region) -> bool {
    exists|p: PanelId| #[trigger]
        m.info.contains_key(p) && m.panel_region(p) == r && !is_preview_mark(m.info[p].opened_by)
}

/// LT-53, panel by panel, in the panels' own marks and roles. A start
/// panel is never left out: it is saved with its facts and its group, and
/// without its preview mark when it carried one. A panel that carries a
/// preview mark and is not a start panel is not saved. A panel that
/// carries no preview mark is saved.
pub proof fn lemma_lt53_previews_leave_and_start_panels_stay(w: WorkspaceModel, s: LayoutModel)
    requires
        w.wf(),
        saved(w, s),
    ensures
        forall|p: PanelId| #[trigger]
            w.now.info.contains_key(p) && w.now.info[p].facts.role is Start ==> s.info.contains_key(
                p,
            ) && s.info[p].facts == w.now.info[p].facts && s.info[p].group == w.now.info[p].group
                && (is_preview_mark(w.now.info[p].opened_by) ==> s.info[p].opened_by is None),
        forall|p: PanelId| #[trigger]
            w.now.info.contains_key(p) && is_preview_mark(w.now.info[p].opened_by)
                && w.now.info[p].facts.role !is Start ==> !s.info.contains_key(p),
        forall|p: PanelId| #[trigger]
            w.now.info.contains_key(p) && !is_preview_mark(w.now.info[p].opened_by)
                ==> s.info.contains_key(p),
{
    lemma_lt53_what_a_save_leaves_out(w, s);
    assert forall|p: PanelId| #[trigger]
        w.now.info.contains_key(p) && w.now.info[p].facts.role is Start implies s.info.contains_key(
        p,
    ) && s.info[p].facts == w.now.info[p].facts && s.info[p].group == w.now.info[p].group && (
    is_preview_mark(w.now.info[p].opened_by) ==> s.info[p].opened_by is None) by {
        assert(!left_out(w.now, p));
    }
}

/// LT-53, for the description: every panel that carries no preview mark,
/// and every start panel, has an entry with its facts in the table of the
/// region that holds it.
pub proof fn lemma_lt53_every_kept_panel_is_described(w: WorkspaceModel, d: LayoutSpec, p: PanelId)
    requires
        w.wf(),
        describes(w, d),
        w.now.info.contains_key(p),
        !is_preview_mark(w.now.info[p].opened_by) || w.now.info[p].facts.role is Start,
    ensures
        exists|i: int|
            0 <= i < region_desc(d, w.now.panel_region(p)).panels.len() && (#[trigger] region_desc(
                d,
                w.now.panel_region(p),
            ).panels[i]).facts == w.now.info[p].facts,
{
    let m = w.now;
    let s = choose|s: LayoutModel| #[trigger]
        saved(w, s) && same_up_to_renumbering(s, described(d));
    let k = choose|k: Renumbering| #[trigger] renumbers(s, k) && described(d) == renumber(s, k);
    lemma_lt53_what_a_save_leaves_out(w, s);
    lemma_saved_regions(w, s);
    assert(!left_out(m, p));
    assert(s.info.contains_key(p));
    s.lemma_panel(p);
    let g = s.info[p].group;
    let r = m.panel_region(p);
    assert(s.nodes[g].region == r);
    // Under the renumbering: the panel and its group.
    let e = described(d);
    let pp = (k.panel)(p);
    let gg = (k.node)(g);
    assert(e.info.contains_key(pp));
    assert(e.info[pp].facts == m.info[p].facts);
    assert(e.info[pp].group == gg);
    assert(e.nodes.contains_key(gg));
    assert(e.nodes[gg].region == r);
    // In the description: the entry the panel is, and its group's table.
    let j = pp.spec_raw() as int;
    let rr = panel_region_of(d, j);
    let i = j - panel_base(d, rr);
    assert(0 <= i < region_desc(d, rr).panels.len());
    let pd = region_desc(d, rr).panels[i];
    assert(e.info[pp] == panel_model(d, rr, pd));
    assert(region_refs_ok(d, rr));
    assert(panel_refs_ok(d, pd, region_desc(d, rr).nodes.len() as int));
    let x = node_base(d, rr) + pd.group;
    assert(gg == node_id(x));
    assert(gg.spec_index() as int == x);
    assert(node_region(d, x) == rr);
    assert(e.nodes[gg] == desc_node(d, x));
    assert(rr == r);
    assert(region_desc(d, r).panels[i].facts == m.info[p].facts);
}

/// A panel a save keeps is in the region it was in.
proof fn lemma_saved_regions(w: WorkspaceModel, s: LayoutModel)
    requires
        w.wf(),
        saved(w, s),
    ensures
        forall|q: PanelId| #[trigger]
            s.info.contains_key(q) && w.now.info.contains_key(q) ==> s.panel_region(q)
                == w.now.panel_region(q),
{
    let m = w.now;
    let (t, victims, m2, next2) = choose|
        t: CloseTrace,
        victims: Seq<PanelId>,
        m2: LayoutModel,
        next2: nat,
    |
        #![trigger saves_in_order(t, w.now, m2, victims, w.next_panel, next2, w.start)]
        leaves_out(w.now, victims) && saves_in_order(
            t,
            w.now,
            m2,
            victims,
            w.next_panel,
            next2,
            w.start,
        ) && s == saved_from(w.now, m2);
    let n = victims.len() as int;
    lemma_kept_trace(t, m, m2, victims, w.next_panel, next2, w.start, n);
    assert forall|q: PanelId| #[trigger]
        s.info.contains_key(q) && m.info.contains_key(q) implies s.panel_region(q)
        == m.panel_region(q) by {
        assert(m2.info.contains_key(q));
    }
}

/// LT-53, dock by dock, in the dock's own panels. Dock `r` is saved with
/// a tree exactly when it holds a panel that carries no preview mark. A
/// dock whose every panel carries a preview mark is saved hidden. A dock
/// that holds no panel keeps its visibility. A dock that keeps a panel
/// keeps its visibility too, except that a hidden one that holds the
/// saved focus is saved shown (WF-15).
pub proof fn lemma_lt53_the_docks_a_save_keeps(w: WorkspaceModel, s: LayoutModel, r: Region)
    requires
        w.wf(),
        saved(w, s),
        r !is Centre,
    ensures
        s.roots.contains_key(r) <==> holds_a_panel_without_preview_mark(w.now, r),
        holds_a_panel(w.now, r) && !holds_a_panel_without_preview_mark(w.now, r)
            ==> s.dock_visibility[r] is Hidden,
        !holds_a_panel(w.now, r) ==> s.dock_visibility[r] == w.now.dock_visibility[r],
        holds_a_panel_without_preview_mark(w.now, r) ==> s.dock_visibility[r] == (
        if w.now.dock_visibility[r] is Hidden && s.nodes[s.focus].region == r {
            Visibility::Shown
        } else {
            w.now.dock_visibility[r]
        }),
{
    let m = w.now;
    lemma_lt53_what_a_save_leaves_out(w, s);
    let (t, victims, m2, next2) = choose|
        t: CloseTrace,
        victims: Seq<PanelId>,
        m2: LayoutModel,
        next2: nat,
    |
        #![trigger saves_in_order(t, w.now, m2, victims, w.next_panel, next2, w.start)]
        leaves_out(w.now, victims) && saves_in_order(
            t,
            w.now,
            m2,
            victims,
            w.next_panel,
            next2,
            w.start,
        ) && s == saved_from(w.now, m2);
    let n = victims.len() as int;
    lemma_kept_trace(t, m, m2, victims, w.next_panel, next2, w.start, n);
    assert(victims.take(n) =~= victims);
    // A panel without a preview mark stays, in its region, so the dock
    // keeps a tree.
    if holds_a_panel_without_preview_mark(m, r) {
        let p = choose|p: PanelId| #[trigger]
            m.info.contains_key(p) && m.panel_region(p) == r && !is_preview_mark(
                m.info[p].opened_by,
            );
        assert(!left_out(m, p));
        assert(m2.info.contains_key(p));
        m2.lemma_panel(p);
        m2.lemma_region_root(m2.info[p].group);
    }
    // A dock the save keeps a tree in holds a panel of the workspace that
    // stays, and one that stays in a dock carries no preview mark: a start
    // panel is in the centre.

    if m2.roots.contains_key(r) {
        m2.lemma_roots();
        lemma_node_holds_a_panel(m2, m2.roots[r]);
        let p = choose|p: PanelId| #[trigger] m2.info.contains_key(p) && m2.panel_region(p) == r;
        m2.lemma_panel(p);
        assert(m.info.contains_key(p));
        assert(m.panel_region(p) == r);
        m.lemma_panel(p);
        assert(!victims.contains(p));
        assert(!left_out(m, p));
        assert(holds_a_panel_without_preview_mark(m, r));
    }
    // A dock with a tree holds a panel.

    if holds_a_panel(m, r) {
        let p = choose|p: PanelId| #[trigger] m.info.contains_key(p) && m.panel_region(p) == r;
        m.lemma_panel(p);
        m.lemma_region_root(m.info[p].group);
    } else if m.roots.contains_key(r) {
        m.lemma_roots();
        lemma_node_holds_a_panel(m, m.roots[r]);
    }
    // Focus is in a region with a tree.

    m2.lemma_region_root(m2.focus);
    assert(s.dock_visibility[r] == saved_visibility(m, m2, r));
}

/// A node's region holds a panel: the subtree under it reaches a tab
/// group, and a tab group has a panel (WF-6, WF-7).
proof fn lemma_node_holds_a_panel(m: LayoutModel, n: NodeId)
    requires
        m.core(),
        m.nodes.contains_key(n),
    ensures
        holds_a_panel(m, m.nodes[n].region),
    decreases MAX_DEPTH - m.nodes[n].depth,
{
    m.lemma_node(n);
    if m.is_split(n) {
        m.lemma_child(n, 0);
        lemma_node_holds_a_panel(m, m.children(n)[0]);
    } else {
        m.lemma_tab(n, 0);
        let p = m.tabs(n)[0];
        assert(m.info.contains_key(p) && m.panel_region(p) == m.nodes[n].region);
    }
}

/// LT-53, for the description: a dock whose every panel carries a preview
/// mark is written without a root and hidden.
pub proof fn lemma_lt53_an_emptied_dock_is_described_hidden(
    w: WorkspaceModel,
    d: LayoutSpec,
    r: Region,
)
    requires
        w.wf(),
        describes(w, d),
        r !is Centre,
        holds_a_panel(w.now, r),
        !holds_a_panel_without_preview_mark(w.now, r),
    ensures
        region_desc(d, r).root is None,
        region_desc(d, r).visibility is Hidden,
{
    let s = choose|s: LayoutModel| #[trigger]
        saved(w, s) && same_up_to_renumbering(s, described(d));
    let k = choose|k: Renumbering| #[trigger] renumbers(s, k) && described(d) == renumber(s, k);
    lemma_lt53_the_docks_a_save_keeps(w, s, r);
    assert(!described(d).roots.contains_key(r));
    assert(described(d).dock_visibility[r] == s.dock_visibility[r]);
}

/// LT-53, the order the previews leave in, by what it decides. When a
/// save puts a start panel `q` in the centre, every panel of the centre
/// was a preview, and the one that left last is the one with the highest
/// `PanelId`, `last`: the start panel stands alone in the group `last`
/// stood in, and that group is the centre's root. Were the previews taken
/// in another order, the start panel would stand in another preview's
/// group.
pub proof fn lemma_lt53_the_start_panel_stands_where_the_highest_preview_stood(
    w: WorkspaceModel,
    s: LayoutModel,
    q: PanelId,
    last: PanelId,
)
    requires
        w.wf(),
        saved(w, s),
        s.info.contains_key(q),
        !w.now.info.contains_key(q),
        w.now.info.contains_key(last),
        w.now.panel_region(last) is Centre,
        forall|p: PanelId| #[trigger]
            w.now.info.contains_key(p) && w.now.panel_region(p) is Centre ==> p.spec_raw()
                <= last.spec_raw(),
    ensures
        s.info[q].group == w.now.info[last].group,
        s.is_group(w.now.info[last].group),
        s.tabs(w.now.info[last].group) == seq![q],
        s.roots[Region::Centre] == w.now.info[last].group,
{
    let m = w.now;
    let next0 = w.next_panel;
    let key = w.start;
    lemma_lt53_what_a_save_leaves_out(w, s);
    let (t, victims, m2, next2) = choose|
        t: CloseTrace,
        victims: Seq<PanelId>,
        m2: LayoutModel,
        next2: nat,
    |
        #![trigger saves_in_order(t, w.now, m2, victims, w.next_panel, next2, w.start)]
        leaves_out(w.now, victims) && saves_in_order(
            t,
            w.now,
            m2,
            victims,
            w.next_panel,
            next2,
            w.start,
        ) && s == saved_from(w.now, m2);
    let n = victims.len() as int;
    // `q` joined, so every panel of the centre left, `last` among them.
    assert(centre_left_out(m));
    assert(left_out(m, last));
    assert(victims.contains(last));
    let j = choose|j: int| 0 <= j < n && victims[j] == last;
    // No close before `last`'s made a start panel.
    lemma_no_start_before(t, m, m2, victims, next0, next2, key, j, j);
    lemma_kept_trace(t, m, m2, victims, next0, next2, key, j);
    assert(close_step(t, victims, key, j));
    let c = t.mids[j];
    let c2 = t.mids[j + 1];
    lemma_kept_trace(t, m, m2, victims, next0, next2, key, j + 1);
    if j + 1 < n {
        assert(close_step(t, victims, key, j + 1));
    }
    assert(c2.wf());
    assert(victims.take(j + 1)[j] == last);
    // Closing `last` made a start panel: without one, the centre would be
    // left with no panel.
    if t.starts[j] is None {
        c2.lemma_roots();
        lemma_node_holds_a_panel(c2, c2.roots[Region::Centre]);
        let x = choose|x: PanelId| #[trigger]
            c2.info.contains_key(x) && c2.panel_region(x) == Region::Centre;
        assert(m.info.contains_key(x));
        assert(m.panel_region(x) is Centre);
        assert(left_out(m, x));
        assert(victims.contains(x));
        let ix = choose|ix: int| 0 <= ix < n && victims[ix] == x;
        if ix > j {
            assert(victims[j].spec_raw() < victims[ix].spec_raw());
        }
        assert(victims.take(j + 1)[ix] == x);
        assert(false);
    }
    let sq = t.starts[j].unwrap();
    let g = c.info[last].group;
    assert(last_centre_panel(c, last));
    assert(g == m.info[last].group);
    c.lemma_panel(last);
    assert(c.tabs(g)[0] == last) by {
        let ii = choose|ii: int| 0 <= ii < c.tabs(g).len() && c.tabs(g)[ii] == last;
        assert(ii == 0);
    }
    assert(c.tabs(g).index_of(last) == 0);
    assert(!empties_group(c, last));
    assert(c2.tabs(g) =~= seq![sq]);
    assert(c.roots[Region::Centre] == g);
    assert(c2.roots == c.roots);
    assert(c2.info.contains_key(sq) && c2.info[sq].group == g);
    assert(!m.info.contains_key(sq));
    // Every later close is of a dock's panel, which leaves the centre alone.
    lemma_centre_frozen(t, m, m2, victims, next0, next2, key, j, g, sq, n);
    assert(t.mids[n] == m2);
    // `q` is that start panel: the save made one, numbered `next0`.
    lemma_kept_trace(t, m, m2, victims, next0, next2, key, n);
    assert(m2.info.contains_key(q));
    assert(q.spec_raw() == sq.spec_raw());
    assert(q == sq);
}

/// No close before step `j` of a save's trace makes a start panel, when
/// the panel closed at step `j` is in the centre: a close makes one only
/// of the centre's last panel, and that panel is still there.
proof fn lemma_no_start_before(
    t: CloseTrace,
    m: LayoutModel,
    m2: LayoutModel,
    victims: Seq<PanelId>,
    next: nat,
    next2: nat,
    key: ContextKey,
    j: int,
    i: int,
)
    requires
        m.wf(),
        m.panels_below(next),
        leaves_out(m, victims),
        closes_in_order(t, m, m2, victims, next, next2, key),
        0 <= j < victims.len(),
        m.panel_region(victims[j]) is Centre,
        0 <= i <= j,
    ensures
        t.nexts[i] == next,
    decreases i,
{
    if i > 0 {
        let h = i - 1;
        lemma_no_start_before(t, m, m2, victims, next, next2, key, j, h);
        assert(close_step(t, victims, key, h));
        lemma_kept_trace(t, m, m2, victims, next, next2, key, h);
        if t.starts[h] is Some {
            let c = t.mids[h];
            let v = victims[h];
            let last = victims[j];
            assert(victims.contains(last));
            assert(!victims.take(h).contains(last)) by {
                if victims.take(h).contains(last) {
                    let x = choose|x: int| 0 <= x < h && victims.take(h)[x] == last;
                    assert(victims[x] == last);
                    assert(victims[x].spec_raw() < victims[j].spec_raw());
                }
            }
            assert(c.info.contains_key(last));
            let g = c.info[v].group;
            c.lemma_panel(v);
            lemma_centre_root_holds(c, g, last);
            let a = choose|a: int| 0 <= a < c.tabs(g).len() && c.tabs(g)[a] == last;
            let b = choose|b: int| 0 <= b < c.tabs(g).len() && c.tabs(g)[b] == v;
            assert(a == 0 && b == 0);
            assert(victims[h].spec_raw() < victims[j].spec_raw());
            assert(false);
        }
    }
}

/// After the close at step `j` of a save's trace made the start panel
/// `sq` alone in the centre's root group `g`, the later closes leave the
/// centre as it is: each closes a panel of a dock, since `victims[j]` has
/// the highest `PanelId` of the centre.
proof fn lemma_centre_frozen(
    t: CloseTrace,
    m: LayoutModel,
    m2: LayoutModel,
    victims: Seq<PanelId>,
    next: nat,
    next2: nat,
    key: ContextKey,
    j: int,
    g: NodeId,
    sq: PanelId,
    k: int,
)
    requires
        m.wf(),
        m.panels_below(next),
        leaves_out(m, victims),
        closes_in_order(t, m, m2, victims, next, next2, key),
        0 <= j < victims.len(),
        forall|p: PanelId| #[trigger]
            m.info.contains_key(p) && m.panel_region(p) is Centre ==> p.spec_raw()
                <= victims[j].spec_raw(),
        !m.info.contains_key(sq),
        t.mids[j + 1].is_group(g),
        t.mids[j + 1].tabs(g) == seq![sq],
        t.mids[j + 1].nodes[g].region is Centre,
        t.mids[j + 1].roots.contains_key(Region::Centre),
        t.mids[j + 1].roots[Region::Centre] == g,
        t.mids[j + 1].info.contains_key(sq),
        t.mids[j + 1].info[sq].group == g,
        j + 1 <= k <= victims.len(),
    ensures
        t.mids[k].is_group(g),
        t.mids[k].tabs(g) == seq![sq],
        t.mids[k].nodes[g].region is Centre,
        t.mids[k].roots.contains_key(Region::Centre),
        t.mids[k].roots[Region::Centre] == g,
        t.mids[k].info.contains_key(sq),
        t.mids[k].info[sq].group == g,
    decreases k - j,
{
    if k > j + 1 {
        let h = k - 1;
        lemma_centre_frozen(t, m, m2, victims, next, next2, key, j, g, sq, h);
        assert(close_step(t, victims, key, h));
        lemma_kept_trace(t, m, m2, victims, next, next2, key, h);
        let c = t.mids[h];
        let c2 = t.mids[k];
        let v = victims[h];
        assert(victims.contains(v));
        assert(m.info.contains_key(v));
        assert(victims[j].spec_raw() < victims[h].spec_raw());
        assert(m.panel_region(v) !is Centre);
        assert(c.panel_region(v) == m.panel_region(v));
        assert(c2.nodes.contains_key(g) && c2.nodes[g] == c.nodes[g]);
        assert(!last_centre_panel(c, v));
        assert(sq != v);
        assert(c2.info.contains_key(sq));
    }
}

/// LT-54: a description lists no link twice, by what its entries mean. No
/// two entries of the link list name the same link of the arrangement, so
/// each link of the saved arrangement is written once.
pub proof fn lemma_lt54_no_link_is_described_twice(w: WorkspaceModel, d: LayoutSpec, i: int, j: int)
    requires
        describes(w, d),
        0 <= i < j < d.links.len(),
    ensures
        link_of(d, d.links[i]) != link_of(d, d.links[j]),
{
}

} // verus!
