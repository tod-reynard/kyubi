// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a save keeps, said a second time (LT-53, LT-54).
//!
//! Since D110 (2026-12-18) a save keeps the arrangement as it is, previews
//! as previews, less its zoom. `describes` says so through `saved` and a
//! renumbering of nodes and panels. The lemmas here say it again over the
//! workspace's own panels, groups and docks and the description's own
//! entries, and none of their conclusions names `saved`, `unzoomed`,
//! `same_up_to_renumbering` or `describes`' clause on the links, so a wrong
//! reading of one of those is false of a lemma here.
//!
//! The lemmas of 2026-12-14 stated the rule of D110's predecessor: that a
//! start panel was never left out, that a dock the previews emptied was
//! saved hidden, and that the previews left lowest `PanelId` first. They
//! are withdrawn with that rule; `lemma_lt53_the_docks_a_save_keeps` is
//! stated again for the new one.
#[cfg(verus_only)]
use super::desc::*;
#[cfg(verus_only)]
use super::describe::*;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::*;
use vstd::prelude::*;

verus! {

/// Entry `i` of region `x`'s panel table in description `d` describes
/// panel `p` of arrangement `m`, mark and all: `x` is the region that holds
/// `p`, the entry has `p`'s facts, and it gives the mark `p` carries, of
/// the same kind, naming an entry in the region of `p`'s opener with the
/// opener's facts. A panel without a mark has an entry without one.
pub open spec fn entry_describes(
    m: LayoutModel,
    d: LayoutSpec,
    x: Region,
    i: int,
    p: PanelId,
) -> bool {
    let e = region_desc(d, x).panels[i];
    &&& 0 <= i < region_desc(d, x).panels.len()
    &&& x == m.panel_region(p)
    &&& e.facts == m.info[p].facts
    &&& match m.info[p].opened_by {
        None => e.thread_of is None && e.preview_of is None,
        Some((o, OpenedAs::Preview)) => {
            &&& e.thread_of is None
            &&& e.preview_of is Some
            &&& e.preview_of.unwrap().region == m.panel_region(o)
            &&& entry_facts(d, e.preview_of.unwrap()) == m.info[o].facts
        },
        Some((o, OpenedAs::Thread)) => {
            &&& e.preview_of is None
            &&& e.thread_of is Some
            &&& e.thread_of.unwrap().region == m.panel_region(o)
            &&& entry_facts(d, e.thread_of.unwrap()) == m.info[o].facts
        },
    }
}

/// LT-53, panel by panel (D110). Every panel of the workspace has an entry
/// in the table of the region that holds it, with its facts and its mark:
/// a preview is described as the preview of an entry with its navigation
/// panel's facts, and a thread panel as the thread panel of an entry with
/// its timeline's facts. No panel is left out for its mark, and no mark is
/// turned into another or dropped.
pub proof fn lemma_lt53_every_panel_is_described_with_its_mark(
    w: WorkspaceModel,
    d: LayoutSpec,
    p: PanelId,
)
    requires
        w.wf(),
        describes(w, d),
        w.now.info.contains_key(p),
    ensures
        exists|i: int| #[trigger] entry_describes(w.now, d, w.now.panel_region(p), i, p),
{
    let k = lemma_desc_saved(w, d);
    let i = lemma_panel_entry(w.now, d, k, p);
    lemma_mark_entry(w.now, d, k, p);
    assert(entry_describes(w.now, d, w.now.panel_region(p), i, p));
}

/// LT-53, entry by entry (D110). Every entry of a description's panel
/// tables describes a panel of the workspace, mark and all: a save adds no
/// panel, no start panel among them, and gives no panel a mark it did not
/// carry.
pub proof fn lemma_lt53_every_entry_is_a_panel(w: WorkspaceModel, d: LayoutSpec, x: Region, i: int)
    requires
        w.wf(),
        describes(w, d),
        0 <= i < region_desc(d, x).panels.len(),
    ensures
        exists|p: PanelId| #[trigger]
            w.now.info.contains_key(p) && entry_describes(w.now, d, x, i, p),
{
    let k = lemma_desc_saved(w, d);
    let s = unzoomed(w.now);
    let e = described(d);
    let j = panel_base(d, x) + i;
    let q = panel_id(j);
    assert(panel_region_of(d, j) == x);
    assert(q.spec_raw() == j);
    assert(e.info.contains_key(q));
    let p = (k.panel_back)(q);
    assert(s.info.contains_key(p) && (k.panel)(p) == q);
    let i2 = lemma_panel_entry(w.now, d, k, p);
    assert(i2 == i);
    lemma_mark_entry(w.now, d, k, p);
    assert(w.now.info.contains_key(p) && entry_describes(w.now, d, x, i, p));
}

/// LT-53, dock by dock, in the docks' own terms (D110). Each dock is
/// described with a tree exactly when it has one, with its own visibility
/// and its own size. No dock is hidden or shown by a save.
pub proof fn lemma_lt53_the_docks_a_save_keeps(w: WorkspaceModel, d: LayoutSpec, r: Region)
    requires
        w.wf(),
        describes(w, d),
        r !is Centre,
    ensures
        region_desc(d, r).root is Some <==> w.now.roots.contains_key(r),
        region_desc(d, r).visibility == w.now.dock_visibility[r],
        region_desc(d, r).size as nat == w.now.dock_size[r],
{
    let k = lemma_desc_saved(w, d);
    let s = unzoomed(w.now);
    let e = described(d);
    assert(e.roots.contains_key(r) <==> s.roots.contains_key(r));
    assert(e.dock_visibility[r] == s.dock_visibility[r]);
    assert(e.dock_size[r] == s.dock_size[r]);
}

/// LT-53, focus in the description's own entries (D110). The described
/// focus is a tab group of the region that holds the focused group, and
/// its active tab is an entry that describes the focused panel, mark and
/// all: a window saved while a preview has focus comes back with focus on
/// that preview (D99), not on another tab.
pub proof fn lemma_lt53_focus_stays_on_the_focused_panel(w: WorkspaceModel, d: LayoutSpec)
    requires
        w.wf(),
        describes(w, d),
    ensures
        d.focus.region == w.now.nodes[w.now.focus].region,
        region_desc(d, d.focus.region).nodes[d.focus.index as int] is Tabs,
        ({
            let g = region_desc(d, d.focus.region).nodes[d.focus.index as int];
            &&& g->active < g->panels.len()
            &&& entry_describes(
                w.now,
                d,
                d.focus.region,
                g->panels[g->active as int] as int,
                w.now.focused_panel(),
            )
        }),
{
    let k = lemma_desc_saved(w, d);
    let m = w.now;
    let s = unzoomed(m);
    let e = described(d);
    let fr = d.focus.region;
    let fi = d.focus.index as int;
    let ng = node_base(d, fr) + fi;
    assert(refs_ok(d) && e.wf());
    assert(node_ref_ok(d, d.focus));
    assert(node_region(d, ng) == fr);
    assert(node_id(ng).spec_index() == ng && node_id(ng).spec_generation() == 0);
    assert(e.focus == node_id(ng));
    assert(e.focus == (k.node)(m.focus));
    m.lemma_node(m.focus);
    assert((k.node_back)((k.node)(m.focus)) == m.focus);
    assert(e.nodes.contains_key(e.focus));
    assert(e.nodes[e.focus] == desc_node(d, ng));
    assert(e.nodes[e.focus] == renumber_node(m.nodes[m.focus], k));
    assert(fr == m.nodes[m.focus].region);
    let g = region_desc(d, fr).nodes[fi];
    assert(m.is_group(m.focus));
    assert(g is Tabs);
    let act = m.nodes[m.focus].kind->active;
    assert(ng - node_base(d, fr) == fi);
    assert(desc_node(d, ng) == node_model(g, fr, node_base(d, fr), panel_base(d, fr)));
    assert(e.tabs(e.focus).len() == g->panels.len());
    assert(e.tabs(e.focus).len() == m.tabs(m.focus).len());
    assert(g->active as nat == act);
    assert(g->panels.len() == m.tabs(m.focus).len());
    assert(g->active < g->panels.len());
    m.lemma_tab(m.focus, act as int);
    let fp = m.focused_panel();
    assert(fp == m.tabs(m.focus)[act as int]);
    assert(region_refs_ok(d, fr)) by {
        match fr {
            Region::Centre => {},
            Region::Left => {},
            Region::Right => {},
            Region::Bottom => {},
        }
    }
    assert(node_refs_ok(
        region_desc(d, fr).nodes[fi],
        region_desc(d, fr).nodes.len() as int,
        region_desc(d, fr).panels.len() as int,
    ));
    let idx = g->panels[g->active as int] as int;
    assert(0 <= idx < region_desc(d, fr).panels.len());
    let j = panel_base(d, fr) + idx;
    assert(e.tabs(e.focus)[act as int] == panel_id(j));
    assert(e.tabs(e.focus)[act as int] == (k.panel)(fp));
    assert(panel_region_of(d, j) == fr);
    assert(panel_id(j).spec_raw() == j);
    let i2 = lemma_panel_entry(m, d, k, fp);
    assert(i2 == idx);
    lemma_mark_entry(m, d, k, fp);
}

/// `describes` names one renumbering of the arrangement a save keeps.
proof fn lemma_desc_saved(w: WorkspaceModel, d: LayoutSpec) -> (k: Renumbering)
    requires
        describes(w, d),
    ensures
        renumbers(unzoomed(w.now), k),
        described(d) == renumber(unzoomed(w.now), k),
        refs_ok(d),
        described(d).wf(),
{
    let s = choose|s: LayoutModel| #[trigger]
        saved(w, s) && same_up_to_renumbering(s, described(d));
    choose|k: Renumbering| #[trigger] renumbers(s, k) && described(d) == renumber(s, k)
}

/// The region whose table holds a description's region `x` is `x`, for an
/// index in range of its node or panel table.
proof fn lemma_region_of_ref(d: LayoutSpec, x: Region, i: int)
    requires
        0 <= i,
    ensures
        i < region_desc(d, x).panels.len() ==> panel_region_of(d, panel_base(d, x) + i) == x,
        i < region_desc(d, x).nodes.len() ==> node_region(d, node_base(d, x) + i) == x,
{
}

/// Panel `p` of the workspace `m`, renumbered by `k`, is the entry at the
/// returned index of the panel table of the region that holds it, with
/// its facts and its mark renumbered, when `d` means `m` less its zoom
/// renumbered by `k`.
proof fn lemma_panel_entry(m: LayoutModel, d: LayoutSpec, k: Renumbering, p: PanelId) -> (i: int)
    requires
        m.wf(),
        refs_ok(d),
        renumbers(unzoomed(m), k),
        described(d) == renumber(unzoomed(m), k),
        m.info.contains_key(p),
    ensures
        0 <= i < region_desc(d, m.panel_region(p)).panels.len(),
        (k.panel)(p) == panel_id(panel_base(d, m.panel_region(p)) + i),
        (k.panel)(p).spec_raw() == panel_base(d, m.panel_region(p)) + i,
        region_desc(d, m.panel_region(p)).panels[i].facts == m.info[p].facts,
        mark_of(d, region_desc(d, m.panel_region(p)).panels[i]) == renumber_mark(
            m.info[p].opened_by,
            k,
        ),
{
    let s = unzoomed(m);
    let e = described(d);
    let q = (k.panel)(p);
    assert(s.info.contains_key(p));
    assert((k.panel_back)(q) == p);
    assert(e.info.contains_key(q));
    let j = q.spec_raw() as int;
    assert(j < panel_count(d));
    let x = panel_region_of(d, j);
    let i = j - panel_base(d, x);
    assert(0 <= i < region_desc(d, x).panels.len());
    assert(q == panel_id(j));
    let entry = region_desc(d, x).panels[i];
    assert(e.info[q] == panel_model(d, x, entry));
    assert(e.info[q].facts == m.info[p].facts);
    assert(e.info[q].opened_by == renumber_mark(m.info[p].opened_by, k));
    m.lemma_panel(p);
    let g = m.info[p].group;
    assert(m.nodes.contains_key(g));
    assert(e.info[q].group == (k.node)(g));
    assert((k.node_back)((k.node)(g)) == g);
    assert(e.nodes.contains_key((k.node)(g)));
    assert(e.nodes[(k.node)(g)] == renumber_node(m.nodes[g], k));
    assert(e.nodes[(k.node)(g)].region == m.nodes[g].region);
    assert(region_refs_ok(d, x)) by {
        match x {
            Region::Centre => {},
            Region::Left => {},
            Region::Right => {},
            Region::Bottom => {},
        }
    }
    assert(panel_refs_ok(d, entry, region_desc(d, x).nodes.len() as int));
    let ng = node_base(d, x) + entry.group;
    lemma_region_of_ref(d, x, entry.group as int);
    assert(node_region(d, ng) == x);
    assert(e.info[q].group == node_id(ng));
    assert(node_id(ng).spec_index() == ng && node_id(ng).spec_generation() == 0);
    assert(e.nodes[node_id(ng)] == desc_node(d, ng));
    assert(x == m.panel_region(p));
    i
}

/// Two references in range that name one panel are one reference.
proof fn lemma_panel_of_one(d: LayoutSpec, a: PanelRef, b: PanelRef)
    requires
        sizes_ok(d),
        panel_ref_ok(d, a),
        panel_ref_ok(d, b),
        panel_of(d, a) == panel_of(d, b),
    ensures
        a == b,
{
    let ja = panel_base(d, a.region) + a.index;
    let jb = panel_base(d, b.region) + b.index;
    assert(panel_id(ja).spec_raw() == ja);
    assert(panel_id(jb).spec_raw() == jb);
    assert(ja == jb);
    lemma_region_of_ref(d, a.region, a.index as int);
    lemma_region_of_ref(d, b.region, b.index as int);
    assert(a.region == b.region);
    assert(a.index == b.index);
}

/// The mark of panel `p`'s entry is the mark `p` carries, of the same
/// kind, naming the entry of its opener ([`entry_describes`]' last part).
proof fn lemma_mark_entry(m: LayoutModel, d: LayoutSpec, k: Renumbering, p: PanelId)
    requires
        m.wf(),
        refs_ok(d),
        renumbers(unzoomed(m), k),
        described(d) == renumber(unzoomed(m), k),
        m.info.contains_key(p),
    ensures
        ({
            let i = (k.panel)(p).spec_raw() as int - panel_base(d, m.panel_region(p));
            entry_describes(m, d, m.panel_region(p), i, p)
        }),
{
    let x = m.panel_region(p);
    let i = lemma_panel_entry(m, d, k, p);
    let e = region_desc(d, x).panels[i];
    assert(region_refs_ok(d, x)) by {
        match x {
            Region::Centre => {},
            Region::Left => {},
            Region::Right => {},
            Region::Bottom => {},
        }
    }
    assert(panel_refs_ok(d, e, region_desc(d, x).nodes.len() as int));
    reveal(LayoutModel::marks_wf);
    assert(m.mark_ok(p));
    match m.info[p].opened_by {
        None => {},
        Some((o, kind)) => {
            assert(m.info.contains_key(o));
            let io = lemma_panel_entry(m, d, k, o);
            let ro = PanelRef { region: m.panel_region(o), index: io as usize };
            assert(panel_ref_ok(d, ro));
            assert(panel_of(d, ro) == (k.panel)(o));
            match kind {
                OpenedAs::Preview => {
                    assert(e.thread_of is None);
                    let n = e.preview_of.unwrap();
                    assert(panel_of(d, n) == (k.panel)(o));
                    lemma_panel_of_one(d, n, ro);
                },
                OpenedAs::Thread => {
                    let t = e.thread_of.unwrap();
                    assert(panel_of(d, t) == (k.panel)(o));
                    lemma_panel_of_one(d, t, ro);
                },
            }
        },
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
