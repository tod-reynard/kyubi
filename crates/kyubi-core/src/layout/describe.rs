// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! A workspace as its description, for saving (LT-53 to LT-55).
//!
//! A session file and a named layout hold the workspace as the plain data
//! the loaders read, a [`LayoutDesc`]. [`Layout::describe`] is the way
//! there, so what a save keeps and leaves out is the core's decision
//! (D15), and the shell only writes the description down.
//!
//! The rule has two halves. [`saved`] is the arrangement a save keeps
//! (LT-53): the workspace's own, with every preview left out as `close`
//! closes a panel, lowest `PanelId` first, and without its zoom.
//! [`describes`] says that a description means that arrangement up to a
//! renumbering of its nodes and panels (LT-54): a description numbers them
//! by their place in its tables, so no ID of the workspace is in it, and
//! [`same_up_to_renumbering`] is the relation that takes the place of
//! equality. The shape-only form of a save is the description of
//! `shape_only`'s workspace (LT-55).
use super::arena::Arena;
#[cfg(verus_only)]
use super::desc::*;
use super::desc::{LayoutDesc, LinkDesc, NodeDesc, NodeRef, PanelDesc, PanelRef, RegionDesc};
#[cfg(verus_only)]
use super::load::loaded;
use super::model::LayoutModel;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::ops::*;
#[cfg(verus_only)]
use super::repair::*;
#[cfg(verus_only)]
use super::reshape::*;
#[cfg(verus_only)]
use super::shape::{shape_post, shaped_out};
use super::trace::CloseTrace;
#[cfg(verus_only)]
use super::trace::*;
#[cfg(verus_only)]
use super::util::*;
#[cfg(verus_only)]
use super::*;
use super::{
    ContextKey, EditError, Layout, Link, NodeId, OpenedAs, PanelId, PanelRole, Region, Visibility,
};
use vstd::prelude::*;

verus! {

/// A mark that says its panel is a navigation panel's preview.
pub open spec fn is_preview_mark(o: Option<(PanelId, OpenedAs)>) -> bool {
    match o {
        Some((_, OpenedAs::Preview)) => true,
        _ => false,
    }
}

/// LT-53: a save leaves panel `p` out: it is a preview. A start panel is
/// never left out; one that carries a preview mark is saved without it.
pub open spec fn left_out(m: LayoutModel, p: PanelId) -> bool {
    is_preview_mark(m.info[p].opened_by) && m.info[p].facts.role !is Start
}

/// No panel of `m` carries a preview mark.
pub open spec fn no_previews(m: LayoutModel) -> bool {
    forall|p: PanelId| #[trigger] m.info.contains_key(p) ==> !is_preview_mark(m.info[p].opened_by)
}

/// Every panel of the centre is left out, so a save puts a start panel in
/// their place (D29).
pub open spec fn centre_left_out(m: LayoutModel) -> bool {
    forall|p: PanelId| #[trigger]
        m.info.contains_key(p) && m.panel_region(p) is Centre ==> left_out(m, p)
}

/// Region `r` holds no panel that a save leaves out.
pub open spec fn region_kept(m: LayoutModel, r: Region) -> bool {
    forall|p: PanelId| #[trigger]
        m.info.contains_key(p) && m.panel_region(p) == r ==> !left_out(m, p)
}

/// LT-53: `victims` are the panels a save of `m` leaves out, each once,
/// lowest `PanelId` first.
pub open spec fn leaves_out(m: LayoutModel, victims: Seq<PanelId>) -> bool {
    &&& forall|p: PanelId|
        #![trigger victims.contains(p)]
        #![trigger m.info.contains_key(p)]
        victims.contains(p) <==> m.info.contains_key(p) && left_out(m, p)
    &&& forall|i: int, j: int|
        0 <= i < j < victims.len() ==> (#[trigger] victims[i]).spec_raw() < (
        #[trigger] victims[j]).spec_raw()
}

/// The focus history after a close took `c` to `c2` (LT-8): the group
/// that then has focus, followed by the earlier entries that are still
/// tab groups, in their order.
pub open spec fn history_after(c: LayoutModel, c2: LayoutModel) -> Seq<NodeId> {
    seq![c2.focus] + keep(c.mru, live_other(c2.nodes, c2.focus))
}

/// Step `i` of trace `t` leaves the focus history as [`history_after`]
/// says. `close`'s own statement (LT-4) is silent on the history when a
/// group goes, and where focus lands next is read from it.
pub open spec fn history_step(t: CloseTrace, i: int) -> bool {
    t.mids[i + 1].mru == history_after(t.mids[i], t.mids[i + 1])
}

/// LT-53: trace `t` leaves each of `victims` out, in order, from the
/// arrangement `m` to `m2`: each is closed by `close`'s rules (LT-4), so a
/// group left empty is removed and its weight goes to its sibling, a dock
/// left empty has no tree, the centre's last panel is replaced by a start
/// panel, the links are repaired (LT-18) and focus leaves a removed group
/// as LT-4 says. The focus history follows each step.
pub open spec fn saves_in_order(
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

/// LT-53: the mark panel `q` is saved with. A thread mark is kept while
/// its timeline is saved too; a save holds no preview mark, and a start
/// panel a save makes has none.
pub open spec fn saved_mark(m: LayoutModel, m2: LayoutModel, q: PanelId) -> Option<
    (PanelId, OpenedAs),
> {
    if m.info.contains_key(q) {
        match m.info[q].opened_by {
            Some((o, OpenedAs::Thread)) => if m2.info.contains_key(o) {
                Some((o, OpenedAs::Thread))
            } else {
                None
            },
            _ => None,
        }
    } else {
        None
    }
}

/// LT-53: the visibility dock `r` is saved with: its own, except that a
/// dock the left-out panels emptied is hidden, and a hidden dock that
/// focus fell into is shown (WF-15).
pub open spec fn saved_visibility(m: LayoutModel, m2: LayoutModel, r: Region) -> Visibility {
    if m.roots.contains_key(r) && !m2.roots.contains_key(r) {
        Visibility::Hidden
    } else if m2.nodes[m2.focus].region == r && m.dock_visibility[r] is Hidden {
        Visibility::Shown
    } else {
        m.dock_visibility[r]
    }
}

/// LT-53: what a save keeps of `m`, when `m2` is `m` with its previews
/// left out: `m2`'s trees, panels, links, focus and focus history, `m`'s
/// dock sizes, each panel's mark as [`saved_mark`] gives it and each
/// dock's visibility as [`saved_visibility`] gives it, and no zoom.
pub open spec fn saved_from(m: LayoutModel, m2: LayoutModel) -> LayoutModel {
    LayoutModel {
        info: IMap::new(
            |q: PanelId| m2.info.contains_key(q),
            |q: PanelId| PanelInfoModel { opened_by: saved_mark(m, m2, q), ..m2.info[q] },
        ),
        dock_size: IMap::new(|r: Region| r !is Centre, |r: Region| m.dock_size[r]),
        dock_visibility: IMap::new(
            |r: Region| r !is Centre,
            |r: Region| saved_visibility(m, m2, r),
        ),
        zoomed: None,
        ..m2
    }
}

/// LT-53: `s` is the arrangement a save of workspace `w` keeps: the
/// current one with every preview left out, lowest `PanelId` first, and
/// without its zoom. The closed-panel list, the jump list and the undo
/// and redo stacks are not part of it.
pub open spec fn saved(w: WorkspaceModel, s: LayoutModel) -> bool {
    exists|t: CloseTrace, victims: Seq<PanelId>, m2: LayoutModel, next2: nat|
        #![trigger saves_in_order(t, w.now, m2, victims, w.next_panel, next2, w.start)]
        leaves_out(w.now, victims) && saves_in_order(
            t,
            w.now,
            m2,
            victims,
            w.next_panel,
            next2,
            w.start,
        ) && s == saved_from(w.now, m2)
}

/// An arrangement with no zoom, its docks' sizes and visibility as they
/// are: what a save keeps of a workspace that has no preview.
pub open spec fn unzoomed(m: LayoutModel) -> LayoutModel {
    LayoutModel {
        dock_size: IMap::new(|r: Region| r !is Centre, |r: Region| m.dock_size[r]),
        dock_visibility: IMap::new(|r: Region| r !is Centre, |r: Region| m.dock_visibility[r]),
        zoomed: None,
        ..m
    }
}

/// LT-54: a renumbering of an arrangement's nodes and panels: where each
/// ID goes, and the way back.
pub ghost struct Renumbering {
    /// The new ID of each node.
    pub node: spec_fn(NodeId) -> NodeId,
    /// The node each new ID names.
    pub node_back: spec_fn(NodeId) -> NodeId,
    /// The new ID of each panel.
    pub panel: spec_fn(PanelId) -> PanelId,
    /// The panel each new ID names.
    pub panel_back: spec_fn(PanelId) -> PanelId,
}

/// LT-54: `k` renumbers the nodes and the panels of `e` apart: the way
/// back takes each new ID to the one it came from, so no two nodes and no
/// two panels share a new ID.
pub open spec fn renumbers(e: LayoutModel, k: Renumbering) -> bool {
    &&& forall|n: NodeId| #[trigger] e.nodes.contains_key(n) ==> (k.node_back)((k.node)(n)) == n
    &&& forall|p: PanelId| #[trigger] e.info.contains_key(p) ==> (k.panel_back)((k.panel)(p)) == p
}

/// The renumbering that goes the other way.
pub open spec fn turned(k: Renumbering) -> Renumbering {
    Renumbering { node: k.node_back, node_back: k.node, panel: k.panel_back, panel_back: k.panel }
}

/// A node's data with every ID in it renumbered: its parent, a split's
/// children in their order, a tab group's panels in their order. Its
/// region, depth, axis, weights, active tab and collapsed flag stay.
pub open spec fn renumber_node(nd: NodeModel, k: Renumbering) -> NodeModel {
    NodeModel {
        parent: match nd.parent {
            Some(p) => Some((k.node)(p)),
            None => None,
        },
        kind: match nd.kind {
            KindModel::Split { axis, children, weights } => KindModel::Split {
                axis,
                children: Seq::new(children.len(), |i: int| (k.node)(children[i])),
                weights,
            },
            KindModel::TabGroup { panels, active, collapsed } => KindModel::TabGroup {
                panels: Seq::new(panels.len(), |i: int| (k.panel)(panels[i])),
                active,
                collapsed,
            },
        },
        ..nd
    }
}

/// A mark with the panel it names renumbered.
pub open spec fn renumber_mark(o: Option<(PanelId, OpenedAs)>, k: Renumbering) -> Option<
    (PanelId, OpenedAs),
> {
    match o {
        Some((q, kind)) => Some(((k.panel)(q), kind)),
        None => None,
    }
}

/// A link with both its ends renumbered.
pub open spec fn renumber_link(l: Link, k: Renumbering) -> Link {
    match l {
        Link::Target { from, to } => Link::Target { from: (k.panel)(from), to: (k.node)(to) },
        Link::Filter { from, to } => Link::Filter { from: (k.panel)(from), to: (k.panel)(to) },
    }
}

/// LT-54: arrangement `e` with every `NodeId` and every `PanelId`
/// renumbered by `k`. The trees, the weights, the tab order and the
/// active tabs, each panel's facts, group and mark, the links, the roots,
/// the docks' sizes and visibility, focus, zoom and the focus history in
/// its order are the same up to the new names. It holds nothing else: a
/// node, a panel or a link of it is one of `e`'s under its new name.
pub open spec fn renumber(e: LayoutModel, k: Renumbering) -> LayoutModel {
    LayoutModel {
        nodes: IMap::new(
            |x: NodeId| e.nodes.contains_key((k.node_back)(x)) && (k.node)((k.node_back)(x)) == x,
            |x: NodeId| renumber_node(e.nodes[(k.node_back)(x)], k),
        ),
        roots: IMap::new(|r: Region| e.roots.contains_key(r), |r: Region| (k.node)(e.roots[r])),
        dock_size: e.dock_size,
        dock_visibility: e.dock_visibility,
        info: IMap::new(
            |q: PanelId|
                e.info.contains_key((k.panel_back)(q)) && (k.panel)((k.panel_back)(q)) == q,
            |q: PanelId|
                PanelInfoModel {
                    facts: e.info[(k.panel_back)(q)].facts,
                    opened_by: renumber_mark(e.info[(k.panel_back)(q)].opened_by, k),
                    group: (k.node)(e.info[(k.panel_back)(q)].group),
                },
        ),
        links: ISet::new(
            |l: Link|
                e.links.contains(renumber_link(l, turned(k))) && renumber_link(
                    renumber_link(l, turned(k)),
                    k,
                ) == l,
        ),
        focus: (k.node)(e.focus),
        zoomed: match e.zoomed {
            Some(z) => Some((k.node)(z)),
            None => None,
        },
        mru: Seq::new(e.mru.len(), |i: int| (k.node)(e.mru[i])),
    }
}

/// LT-54: `b` is `a` up to a renumbering of its nodes and panels.
pub open spec fn same_up_to_renumbering(a: LayoutModel, b: LayoutModel) -> bool {
    exists|k: Renumbering| #[trigger] renumbers(a, k) && b == renumber(a, k)
}

/// LT-54: description `d` is workspace `w` as a save writes it. It is
/// well formed, so `from_nested` loads it (LT-12); it gives the focus
/// history, so the loader takes no default; it lists no link twice; and
/// the arrangement it means is the one a save keeps ([`saved`]) up to a
/// renumbering of nodes and panels.
pub open spec fn describes(w: WorkspaceModel, d: LayoutSpec) -> bool {
    &&& desc_wf(d)
    &&& d.mru is Some
    &&& d.links.no_duplicates()
    &&& exists|s: LayoutModel| #[trigger] saved(w, s) && same_up_to_renumbering(s, described(d))
}

/// LT-53, in terms of one panel entry of a description: its facts are
/// those of a panel of the workspace that is not left out, or those of
/// the start panel a save makes when every panel of the centre is.
pub open spec fn kept_facts(w: WorkspaceModel, f: PanelFacts) -> bool {
    ||| exists|p: PanelId| #[trigger]
        w.now.info.contains_key(p) && !left_out(w.now, p) && w.now.info[p].facts == f
    ||| (f == start_facts(w.start) && centre_left_out(w.now))
}

impl Layout {
    /// This workspace as a description, for a save (LT-53, LT-54): the
    /// plain data that [`Layout::from_nested`] loads back to the same
    /// arrangement, up to a renumbering of its nodes and panels. It holds
    /// the trees with their weights, tab order, active tabs and collapsed
    /// groups, the docks' sizes and visibility, each panel's facts, the
    /// links, the thread marks, focus and the focus history. Every preview
    /// is left out as `close` closes a panel, lowest `PanelId` first, and
    /// the zoom, the closed-panel list, the jump list and the undo history
    /// are not in it. This workspace is not changed.
    ///
    /// The shape-only form of a save is `self.shape_only()?.describe()`
    /// (LT-55).
    ///
    /// # Errors
    ///
    /// `Exhausted` exactly when the panel counter is spent.
    pub fn describe(&self) -> (r: Result<LayoutDesc, EditError>)
        ensures
            r is Ok <==> self@.next_panel < u64::MAX,
            r matches Err(e) ==> e is Exhausted,
            r matches Ok(d) ==> describes(self@, d@),
            r matches Ok(d) ==> (no_previews(self@.now) ==> same_up_to_renumbering(
                unzoomed(self@.now),
                described(d@),
            )),
            r matches Ok(d) ==> forall|x: Region, i: int|
                0 <= i < region_desc(d@, x).panels.len() ==> kept_facts(
                    self@,
                    (#[trigger] region_desc(d@, x).panels[i]).facts,
                ),
    {
        proof {
            use_type_invariant(self);
        }
        if self.next_panel == u64::MAX {
            return Err(EditError::Exhausted);
        }
        let ghost w = self@;
        let ghost m = self@.now;
        let victims = previews(&self.arena);
        let mut a = self.arena.dup();
        let _traced = close_victims(
            &mut a,
            victims.as_slice(),
            self.next_panel,
            self.start,
            Ghost(m),
        );
        let ghost np = _traced@.0;
        let ghost tr = _traced@.1;
        let ghost c = a@;
        save_marks(&mut a, &self.arena);
        save_docks(&mut a, &self.arena);
        let ghost s = a@;
        proof {
            self.arena.lemma_dock_domains();
            assert(s.info =~= saved_from(m, c).info);
            assert(s.dock_size =~= saved_from(m, c).dock_size);
            assert(s.dock_visibility =~= saved_from(m, c).dock_visibility);
            assert(s == saved_from(m, c));
            assert(leaves_out(w.now, victims@) && saves_in_order(
                tr,
                w.now,
                c,
                victims@,
                w.next_panel,
                np as nat,
                w.start,
            ) && s == saved_from(w.now, c));
            assert(saved(w, s));
            lemma_lt53_what_a_save_leaves_out(w, s);
        }
        let t = build_tables(&a);
        let centre = write_region(&a, &t, Region::Centre);
        let left = write_region(&a, &t, Region::Left);
        let right = write_region(&a, &t, Region::Right);
        let bottom = write_region(&a, &t, Region::Bottom);
        let links = write_links(&a, &t);
        let focus = node_ref_at(&a, &t, a.focus());
        let mru = write_mru(&a, &t);
        let d = LayoutDesc { centre, left, right, bottom, links, focus, mru: Some(mru) };
        proof {
            assert(s.info.dom() =~= c.info.dom());
            assert(tr.nexts[0] == w.next_panel && (victims@.len() == 0 ==> tr.nexts[0] == np));
            lemma_saved_counts(w, c, s, a, t, victims@, np as nat);
            assert(d@ == desc_spec(t, s, d@.links));
            lemma_written(t, s, d@.links);
            let k = renum(t, s);
            lemma_renumber_wf(s, k);
            assert(renumbers(s, k) && described(d@) == renumber(s, k));
            assert(same_up_to_renumbering(s, described(d@)));
            assert(saved(w, s) && same_up_to_renumbering(s, described(d@)));
            assert(describes(w, d@));
            lemma_described_facts_kept(w, d@);
        }
        Ok(d)
    }
}

/// What the writers need of a save's arrangement holds: its tables number
/// at most `u32::MAX` nodes and fewer than `u64::MAX` panels, and each
/// node, dock and mark fits the description.
proof fn lemma_saved_counts(
    w: WorkspaceModel,
    c: LayoutModel,
    s: LayoutModel,
    a: Arena,
    t: Tables,
    victims: Seq<PanelId>,
    np: nat,
)
    requires
        w.wf(),
        w.next_panel < u64::MAX,
        a.repr_ok(),
        a@ == s,
        s.wf(),
        s.zoomed is None,
        forall|q: PanelId| #[trigger]
            s.info.contains_key(q) ==> !is_preview_mark(s.info[q].opened_by),
        s.info.dom() == c.info.dom(),
        c.panels_below(np),
        leaves_out(w.now, victims),
        kept_upto(w.now, c, victims, victims.len() as int, w.next_panel, np, w.start),
        victims.len() == 0 ==> np == w.next_panel,
        tables_ok(t, s),
        forall|i: int|
            0 <= i < t.nodes_of(Region::Centre).len() ==> node_fits(
                s,
                #[trigger] t.nodes_of(Region::Centre)[i],
            ),
        forall|i: int|
            0 <= i < t.nodes_of(Region::Left).len() ==> node_fits(
                s,
                #[trigger] t.nodes_of(Region::Left)[i],
            ),
        forall|i: int|
            0 <= i < t.nodes_of(Region::Right).len() ==> node_fits(
                s,
                #[trigger] t.nodes_of(Region::Right)[i],
            ),
        forall|i: int|
            0 <= i < t.nodes_of(Region::Bottom).len() ==> node_fits(
                s,
                #[trigger] t.nodes_of(Region::Bottom)[i],
            ),
        s.dock_size[Region::Left] <= u32::MAX,
        s.dock_size[Region::Right] <= u32::MAX,
        s.dock_size[Region::Bottom] <= u32::MAX,
    ensures
        write_ok(t, s),
{
    let m = w.now;
    a.lemma_dock_domains();
    lemma_all_nodes_ok(t, s);
    a.lemma_live_count(all_nodes(t));
    lemma_all_panels_ok(t, s);
    let ps = all_panels(t);
    assert forall|i: int| 0 <= i < ps.len() implies ((#[trigger] ps[i]).spec_raw() as int) < np by {
        assert(c.info.contains_key(ps[i]));
    }
    if victims.len() > 0 {
        let h = victims[0];
        assert(victims.contains(h));
        assert(m.info.contains_key(h));
        assert(victims.take(victims.len() as int) =~= victims);
        assert(!c.info.contains_key(h));
        assert(!ps.contains(h)) by {
            if ps.contains(h) {
                let i = choose|i: int| 0 <= i < ps.len() && ps[i] == h;
                assert(s.info.contains_key(ps[i]));
            }
        }
        lemma_raws_fit(ps, np as int, Some(h));
    } else {
        lemma_raws_fit(ps, np as int, None);
    }
    assert forall|n: NodeId| #[trigger] s.nodes.contains_key(n) implies node_fits(s, n) by {
        lemma_nidx(t, s, n);
        let r = s.nodes[n].region;
        let i = nidx(t, s, n);
        match r {
            Region::Centre => assert(node_fits(s, t.nodes_of(Region::Centre)[i])),
            Region::Left => assert(node_fits(s, t.nodes_of(Region::Left)[i])),
            Region::Right => assert(node_fits(s, t.nodes_of(Region::Right)[i])),
            Region::Bottom => assert(node_fits(s, t.nodes_of(Region::Bottom)[i])),
        }
    }
    assert forall|r: Region| r !is Centre implies #[trigger] s.dock_size[r] <= u32::MAX by {}
}

/// LT-53, by what leaves and what stays. The saved arrangement is well
/// formed and has no zoom. Exactly the previews leave. Every panel that
/// stays keeps its facts and its group, and its thread mark while its
/// timeline stays; no panel is saved with a preview mark. A panel joins
/// only as the start panel that takes the place of a centre whose every
/// panel left. No dock's size changes, and a region that holds no preview
/// keeps every node as it was. A workspace without a preview mark is
/// saved as it is, less its zoom.
pub proof fn lemma_lt53_what_a_save_leaves_out(w: WorkspaceModel, s: LayoutModel)
    requires
        w.wf(),
        saved(w, s),
    ensures
        s.wf(),
        s.zoomed is None,
        forall|p: PanelId| #[trigger]
            w.now.info.contains_key(p) ==> (s.info.contains_key(p) <==> !left_out(w.now, p)),
        forall|q: PanelId| #[trigger]
            s.info.contains_key(q) && w.now.info.contains_key(q) ==> s.info[q].facts
                == w.now.info[q].facts && s.info[q].group == w.now.info[q].group
                && s.info[q].opened_by == saved_mark(w.now, s, q),
        forall|q: PanelId| #[trigger]
            s.info.contains_key(q) ==> !is_preview_mark(s.info[q].opened_by),
        forall|q: PanelId| #[trigger]
            s.info.contains_key(q) && !w.now.info.contains_key(q) ==> s.info[q].facts
                == start_facts(w.start) && s.info[q].opened_by is None && centre_left_out(w.now),
        forall|r: Region| r !is Centre ==> #[trigger] s.dock_size[r] == w.now.dock_size[r],
        forall|n: NodeId| #[trigger]
            w.now.nodes.contains_key(n) && region_kept(w.now, w.now.nodes[n].region)
                ==> s.nodes.contains_key(n) && s.nodes[n] == w.now.nodes[n],
        no_previews(w.now) ==> s == unzoomed(w.now),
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
    assert(victims.take(n) =~= victims);
    lemma_saved_from_wf(m, m2);
    assert forall|q: PanelId| #[trigger] s.info.contains_key(q) implies !is_preview_mark(
        s.info[q].opened_by,
    ) by {}
    assert forall|p: PanelId| #[trigger] w.now.info.contains_key(p) implies (s.info.contains_key(p)
        <==> !left_out(w.now, p)) by {
        if left_out(m, p) {
            assert(victims.contains(p));
        }
    }
    if no_previews(m) {
        if n > 0 {
            assert(victims.contains(victims[0]));
            assert(is_preview_mark(m.info[victims[0]].opened_by));
        }
        assert(t.mids[0] == m2);
        lemma_saved_from_itself(m);
    }
}

/// LT-53: a workspace is saved as one arrangement. The rule leaves
/// nothing to choose: not the order the previews leave in, nor where
/// focus lands, nor a weight.
pub proof fn lemma_lt53_the_saved_arrangement_is_one(
    w: WorkspaceModel,
    s1: LayoutModel,
    s2: LayoutModel,
)
    requires
        w.wf(),
        saved(w, s1),
        saved(w, s2),
    ensures
        s1 == s2,
{
    let (t1, v1, a1, n1) = choose|t: CloseTrace, victims: Seq<PanelId>, m2: LayoutModel, next2: nat|

        #![trigger saves_in_order(t, w.now, m2, victims, w.next_panel, next2, w.start)]
        leaves_out(w.now, victims) && saves_in_order(
            t,
            w.now,
            m2,
            victims,
            w.next_panel,
            next2,
            w.start,
        ) && s1 == saved_from(w.now, m2);
    let (t2, v2, a2, n2) = choose|t: CloseTrace, victims: Seq<PanelId>, m2: LayoutModel, next2: nat|

        #![trigger saves_in_order(t, w.now, m2, victims, w.next_panel, next2, w.start)]
        leaves_out(w.now, victims) && saves_in_order(
            t,
            w.now,
            m2,
            victims,
            w.next_panel,
            next2,
            w.start,
        ) && s2 == saved_from(w.now, m2);
    assert forall|x: PanelId| v1.contains(x) <==> v2.contains(x) by {
        assert(v1.contains(x) <==> w.now.info.contains_key(x) && left_out(w.now, x));
        assert(v2.contains(x) <==> w.now.info.contains_key(x) && left_out(w.now, x));
    }
    lemma_ascending_one(v1, v2);
    let n = v1.len() as int;
    lemma_traces_agree(t1, t2, w.now, a1, a2, v1, w.next_panel, n1, n2, w.start, n);
    lemma_saved_from_agree(w.now, a1, a2);
}

/// LT-54: a renumbering keeps an arrangement well formed, and goes back:
/// the renumbered arrangement, renumbered the other way, is the one it
/// came from. So `same_up_to_renumbering` loses and adds nothing.
pub proof fn lemma_lt54_a_renumbering_goes_back(e: LayoutModel, k: Renumbering)
    requires
        e.wf(),
        renumbers(e, k),
    ensures
        renumber(e, k).wf(),
        renumbers(renumber(e, k), turned(k)),
        renumber(renumber(e, k), turned(k)) == e,
        same_up_to_renumbering(renumber(e, k), e),
{
    lemma_renumber_wf(e, k);
    lemma_renumber_back(e, k);
    assert(renumbers(renumber(e, k), turned(k)) && e == renumber(renumber(e, k), turned(k)));
}

/// A region of the example of [`lemma_lt54_renumbering_in_values`] that
/// holds nothing: an empty dock, hidden, of size `size`.
pub open spec fn example_empty(size: u32) -> RegionSpec {
    RegionSpec {
        nodes: Seq::empty(),
        root: None,
        panels: Seq::empty(),
        size,
        visibility: Visibility::Hidden,
    }
}

/// The example's left dock: one tab group with the panel of facts `n`.
pub open spec fn example_left(n: PanelFacts) -> RegionSpec {
    RegionSpec {
        nodes: seq![
            NodeSpec::Tabs {
                parent: None,
                depth: 0,
                panels: seq![0usize],
                active: 0,
                collapsed: false,
            },
        ],
        root: Some(0usize),
        panels: seq![PanelDesc { facts: n, group: 0, thread_of: None }],
        size: 20,
        visibility: Visibility::Shown,
    }
}

/// The example of [`lemma_lt54_renumbering_in_values`]. The centre is a
/// horizontal split of weights `w0` and `w1`: first a group with the
/// panel of facts `x`, then a group with the panels of facts `y` and `z`,
/// in that order when `swap_tabs` is not set, the second tab active. The
/// left dock holds the panel of facts `n`, whose target link, when
/// `linked`, names the second group. Focus is on the second group, and
/// the focus history is that group, then the first group and the dock's
/// group, the last two exchanged when `swap_history` is set.
pub open spec fn example(
    x: PanelFacts,
    y: PanelFacts,
    z: PanelFacts,
    n: PanelFacts,
    w0: u32,
    w1: u32,
    swap_tabs: bool,
    linked: bool,
    swap_history: bool,
) -> LayoutSpec {
    let second = NodeRef { region: Region::Centre, index: 2 };
    let first = NodeRef { region: Region::Centre, index: 1 };
    let dock = NodeRef { region: Region::Left, index: 0 };
    LayoutSpec {
        centre: RegionSpec {
            nodes: seq![
                NodeSpec::Split {
                    parent: None,
                    depth: 0,
                    axis: Axis::Horizontal,
                    children: seq![1usize, 2usize],
                    weights: seq![w0, w1],
                },
                NodeSpec::Tabs {
                    parent: Some(0usize),
                    depth: 1,
                    panels: seq![0usize],
                    active: 0,
                    collapsed: false,
                },
                NodeSpec::Tabs {
                    parent: Some(0usize),
                    depth: 1,
                    panels: if swap_tabs {
                        seq![2usize, 1usize]
                    } else {
                        seq![1usize, 2usize]
                    },
                    active: 1,
                    collapsed: false,
                },
            ],
            root: Some(0usize),
            panels: seq![
                PanelDesc { facts: x, group: 1, thread_of: None },
                PanelDesc { facts: y, group: 2, thread_of: None },
                PanelDesc { facts: z, group: 2, thread_of: None },
            ],
            size: 0,
            visibility: Visibility::Shown,
        },
        left: example_left(n),
        right: example_empty(12),
        bottom: example_empty(4),
        links: if linked {
            seq![LinkDesc::Target { from: PanelRef { region: Region::Left, index: 0 }, to: second }]
        } else {
            Seq::empty()
        },
        focus: second,
        mru: Some(
            if swap_history {
                seq![second, dock, first]
            } else {
                seq![second, first, dock]
            },
        ),
    }
}

/// The workspace of [`example`] with the centre's tables in another
/// order: the second group first, then the first group, then the split;
/// and the panels of facts `z`, `x` and `y`.
pub open spec fn example_reordered(
    x: PanelFacts,
    y: PanelFacts,
    z: PanelFacts,
    n: PanelFacts,
) -> LayoutSpec {
    let second = NodeRef { region: Region::Centre, index: 0 };
    let first = NodeRef { region: Region::Centre, index: 1 };
    let dock = NodeRef { region: Region::Left, index: 0 };
    LayoutSpec {
        centre: RegionSpec {
            nodes: seq![
                NodeSpec::Tabs {
                    parent: Some(2usize),
                    depth: 1,
                    panels: seq![2usize, 0usize],
                    active: 1,
                    collapsed: false,
                },
                NodeSpec::Tabs {
                    parent: Some(2usize),
                    depth: 1,
                    panels: seq![1usize],
                    active: 0,
                    collapsed: false,
                },
                NodeSpec::Split {
                    parent: None,
                    depth: 0,
                    axis: Axis::Horizontal,
                    children: seq![1usize, 0usize],
                    weights: seq![3000u32, 7000u32],
                },
            ],
            root: Some(2usize),
            panels: seq![
                PanelDesc { facts: z, group: 0, thread_of: None },
                PanelDesc { facts: x, group: 1, thread_of: None },
                PanelDesc { facts: y, group: 0, thread_of: None },
            ],
            size: 0,
            visibility: Visibility::Shown,
        },
        left: example_left(n),
        right: example_empty(12),
        bottom: example_empty(4),
        links: seq![
            LinkDesc::Target { from: PanelRef { region: Region::Left, index: 0 }, to: second },
        ],
        focus: second,
        mru: Some(seq![second, first, dock]),
    }
}

/// LT-54, in values. Two descriptions of one workspace whose tables are
/// in different orders mean the same arrangement up to a renumbering.
/// A description that differs in what a save keeps does not: with the
/// two weights of a split exchanged, with two tabs of a group exchanged,
/// without a link, with the focus history in another order, or with the
/// facts of two panels exchanged.
pub proof fn lemma_lt54_renumbering_in_values(
    x: PanelFacts,
    y: PanelFacts,
    z: PanelFacts,
    n: PanelFacts,
)
    requires
        x != y,
        x != z,
        x != n,
        y != z,
        y != n,
        z != n,
    ensures
        same_up_to_renumbering(
            described(example(x, y, z, n, 3000, 7000, false, true, false)),
            described(example_reordered(x, y, z, n)),
        ),
        !same_up_to_renumbering(
            described(example(x, y, z, n, 3000, 7000, false, true, false)),
            described(example(x, y, z, n, 7000, 3000, false, true, false)),
        ),
        !same_up_to_renumbering(
            described(example(x, y, z, n, 3000, 7000, false, true, false)),
            described(example(x, y, z, n, 3000, 7000, true, true, false)),
        ),
        !same_up_to_renumbering(
            described(example(x, y, z, n, 3000, 7000, false, true, false)),
            described(example(x, y, z, n, 3000, 7000, false, false, false)),
        ),
        !same_up_to_renumbering(
            described(example(x, y, z, n, 3000, 7000, false, true, false)),
            described(example(x, y, z, n, 3000, 7000, false, true, true)),
        ),
        !same_up_to_renumbering(
            described(example(x, y, z, n, 3000, 7000, false, true, false)),
            described(example(y, x, z, n, 3000, 7000, false, true, false)),
        ),
{
    lemma_ex_reordered(x, y, z, n);
    lemma_ex_variants(x, y, z, n);
}

/// LT-54, for the caller: what `from_nested` makes of a workspace's
/// description is the arrangement a save keeps, up to a renumbering of
/// its nodes and panels, with no zoom, no preview mark and the panel
/// counter one past its panels (LT-12).
pub proof fn lemma_lt54_a_description_loads_to_what_was_saved(
    w: WorkspaceModel,
    d: LayoutSpec,
    l: WorkspaceModel,
    start: ContextKey,
)
    requires
        w.wf(),
        describes(w, d),
        loaded(l, d, start),
    ensures
        exists|s: LayoutModel| #[trigger] saved(w, s) && same_up_to_renumbering(s, l.now),
        l.now.zoomed is None,
        forall|q: PanelId| #[trigger]
            l.now.info.contains_key(q) ==> !is_preview_mark(l.now.info[q].opened_by),
        l.next_panel == panel_count(d),
{
}

/// LT-55: the shape-only form of a save. The description of the
/// workspace `shape_only` makes of `w` (LT-37) holds no room, thread or
/// space: every panel entry's facts are those of a panel of `w` that
/// shows none, or a start panel's.
pub proof fn lemma_lt55_a_shape_only_description_names_no_room(
    w: WorkspaceModel,
    l: WorkspaceModel,
    d: LayoutSpec,
)
    requires
        w.wf(),
        l.wf(),
        shape_post(w.now, l.now, w.next_panel, l.next_panel, w.start),
        l.start == w.start,
        describes(l, d),
    ensures
        forall|x: Region, i: int|
            0 <= i < region_desc(d, x).panels.len() ==> !shaped_out(
                (#[trigger] region_desc(d, x).panels[i]).facts,
            ),
        forall|x: Region, i: int|
            0 <= i < region_desc(d, x).panels.len() ==> {
                let f = (#[trigger] region_desc(d, x).panels[i]).facts;
                ||| f == start_facts(w.start)
                ||| exists|p: PanelId| #[trigger]
                    w.now.info.contains_key(p) && !shaped_out(w.now.info[p].facts)
                        && w.now.info[p].facts == f
            },
{
    lemma_described_facts_kept(l, d);
    assert forall|x: Region, i: int| 0 <= i < region_desc(d, x).panels.len() implies !shaped_out(
        (#[trigger] region_desc(d, x).panels[i]).facts,
    ) && {
        let f = region_desc(d, x).panels[i].facts;
        ||| f == start_facts(w.start)
        ||| exists|p: PanelId| #[trigger]
            w.now.info.contains_key(p) && !shaped_out(w.now.info[p].facts) && w.now.info[p].facts
                == f
    } by {
        let f = region_desc(d, x).panels[i].facts;
        assert(kept_facts(l, f));
        if f != start_facts(l.start) || !centre_left_out(l.now) {
            let p = choose|p: PanelId| #[trigger]
                l.now.info.contains_key(p) && !left_out(l.now, p) && l.now.info[p].facts == f;
            if w.now.info.contains_key(p) {
                assert(!shaped_out(w.now.info[p].facts));
                assert(w.now.info[p].facts == f);
            } else {
                assert(f == start_facts(w.start));
            }
        }
    }
}

/// What the first `k` steps of a save's trace keep, from the arrangement
/// `m` to `c`, with the panel counter gone from `next0` to `nextk`.
/// Exactly the first `k` victims left; every panel that stays keeps its
/// facts, its group and its group's region; a panel that joined is a start
/// panel made when every panel of the centre was left out; a region that
/// holds no preview keeps every node; at most one start panel was made, and
/// one that was made is still there.
pub(super) open spec fn kept_upto(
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
    &&& forall|q: PanelId| #[trigger]
        c.info.contains_key(q) && m.info.contains_key(q) ==> c.info[q].facts == m.info[q].facts
            && c.info[q].group == m.info[q].group && c.nodes[c.info[q].group].region
            == m.nodes[m.info[q].group].region
    &&& forall|q: PanelId| #[trigger]
        c.info.contains_key(q) && !m.info.contains_key(q) ==> c.info[q].facts == start_facts(key)
            && next0 <= q.spec_raw() < nextk && centre_left_out(m)
    &&& forall|n: NodeId| #[trigger]
        m.nodes.contains_key(n) && region_kept(m, m.nodes[n].region) ==> c.nodes.contains_key(n)
            && c.nodes[n] == m.nodes[n]
    &&& next0 <= nextk <= next0 + 1
    &&& nextk == next0 + 1 ==> exists|q: PanelId| #[trigger]
        c.info.contains_key(q) && !m.info.contains_key(q)
}

/// A panel of a centre whose root is the tab group `g` is one of `g`'s.
pub(super) proof fn lemma_centre_root_holds(c: LayoutModel, g: NodeId, x: PanelId)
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

/// One step of a save's trace keeps [`kept_upto`].
proof fn lemma_kept_step(
    m: LayoutModel,
    c: LayoutModel,
    c2: LayoutModel,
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
        leaves_out(m, victims),
        0 <= k < victims.len(),
        kept_upto(m, c, victims, k, next0, nextk, key),
        c.wf(),
        c.info.contains_key(victims[k]),
        close_post(c, c2, victims[k], nextk, key, start),
        close_frame(c, c2, victims[k]),
    ensures
        kept_upto(m, c2, victims, k + 1, next0, nextk + made(start), key),
{
    let p = victims[k];
    let g = c.info[p].group;
    let r = c.nodes[g].region;
    assert(victims.contains(p));
    assert(m.info.contains_key(p) && left_out(m, p));
    assert(victims.take(k + 1) =~= victims.take(k).push(p));
    c.lemma_panel(p);
    assert(r == m.nodes[m.info[p].group].region);
    assert(!region_kept(m, r)) by {
        assert(m.panel_region(p) == r);
    }
    if start is Some {
        let s = start.unwrap();
        assert(!m.info.contains_key(s)) by {
            if m.info.contains_key(s) {
                assert((s.spec_raw() as nat) < next0);
            }
        }
        // Only the first start panel can be made: one made before is a
        // start panel of the centre, so `p` would not be the centre's last.
        if nextk == next0 + 1 {
            let q0 = choose|q: PanelId| #[trigger]
                c.info.contains_key(q) && !m.info.contains_key(q);
            c.lemma_panel(q0);
            assert(c.info[q0].facts.role is Start);
            lemma_centre_root_holds(c, g, q0);
            assert(c.tabs(g).len() == 1);
            assert(c.tabs(g).contains(p)) by {
                c.lemma_panel(p);
            }
            assert(q0 == p);
            assert(false);
        }
        assert(centre_left_out(m)) by {
            assert forall|x: PanelId| #[trigger]
                m.info.contains_key(x) && m.panel_region(x) is Centre implies left_out(m, x) by {
                if !victims.take(k).contains(x) {
                    assert(c.info.contains_key(x));
                    lemma_centre_root_holds(c, g, x);
                    assert(c.tabs(g).len() == 1);
                    assert(c.tabs(g).contains(p)) by {
                        c.lemma_panel(p);
                    }
                    assert(x == p);
                } else {
                    let i = choose|i: int| 0 <= i < k && victims.take(k)[i] == x;
                    assert(victims[i] == x);
                    assert(victims.contains(x));
                }
            }
        }
    }
    assert forall|q: PanelId| #[trigger] m.info.contains_key(q) implies (c2.info.contains_key(q)
        <==> !victims.take(k + 1).contains(q)) by {
        lemma_push_contains(victims.take(k), p);
    }
    assert forall|q: PanelId| #[trigger]
        c2.info.contains_key(q) && m.info.contains_key(q) implies c2.info[q].facts
        == m.info[q].facts && c2.info[q].group == m.info[q].group
        && c2.nodes[c2.info[q].group].region == m.nodes[m.info[q].group].region by {
        assert(c.info.contains_key(q));
        c.lemma_panel(q);
        let gq = c.info[q].group;
        if gq == g {
            if empties_group(c, p) {
                c.lemma_tab(g, 0);
                assert(c.tabs(g).contains(q));
                assert(c.tabs(g).contains(p)) by {
                    c.lemma_panel(p);
                }
                assert(q == p);
            }
        } else {
            assert(c.is_group(gq));
        }
    }
    assert forall|n: NodeId| #[trigger]
        m.nodes.contains_key(n) && region_kept(m, m.nodes[n].region) implies c2.nodes.contains_key(
        n,
    ) && c2.nodes[n] == m.nodes[n] by {
        assert(c.nodes.contains_key(n) && c.nodes[n] == m.nodes[n]);
        assert(c.nodes[n].region != r);
    }
    if start is None && nextk == next0 + 1 {
        let q0 = choose|q: PanelId| #[trigger] c.info.contains_key(q) && !m.info.contains_key(q);
        assert(c2.info.contains_key(q0));
    }
    if start is Some {
        assert(c2.info.contains_key(start.unwrap()));
    }
}

/// The first `k` steps of a save's trace keep [`kept_upto`].
pub(super) proof fn lemma_kept_trace(
    t: CloseTrace,
    m: LayoutModel,
    m2: LayoutModel,
    victims: Seq<PanelId>,
    next: nat,
    next2: nat,
    key: ContextKey,
    k: int,
)
    requires
        m.wf(),
        m.panels_below(next),
        leaves_out(m, victims),
        closes_in_order(t, m, m2, victims, next, next2, key),
        0 <= k <= victims.len(),
    ensures
        kept_upto(m, t.mids[k], victims, k, next, t.nexts[k], key),
    decreases k,
{
    if k == 0 {
        assert(victims.take(0) =~= Seq::<PanelId>::empty());
    } else {
        lemma_kept_trace(t, m, m2, victims, next, next2, key, k - 1);
        assert(close_step(t, victims, key, k - 1));
        lemma_kept_step(
            m,
            t.mids[k - 1],
            t.mids[k],
            victims,
            k - 1,
            next,
            t.nexts[k - 1],
            key,
            t.starts[k - 1],
        );
    }
}

/// What a save keeps is well formed, when `m2` comes from `m` by closes
/// that keep the facts of every panel that stays.
proof fn lemma_saved_from_wf(m: LayoutModel, m2: LayoutModel)
    requires
        m.wf(),
        m2.wf(),
        forall|q: PanelId| #[trigger]
            m2.info.contains_key(q) && m.info.contains_key(q) ==> m2.info[q].facts
                == m.info[q].facts,
    ensures
        saved_from(m, m2).wf(),
{
    let s = saved_from(m, m2);
    reveal(LayoutModel::tree_wf);
    reveal(LayoutModel::panels_core);
    reveal(LayoutModel::marks_unique);
    reveal(LayoutModel::marks_wf);
    reveal(LayoutModel::links_wf);
    assert forall|n: NodeId| #[trigger] s.nodes.contains_key(n) implies s.node_wf(n) by {
        assert(m2.node_wf(n));
        if s.nodes[n].kind is TabGroup {
            let t = s.tabs(n);
            assert forall|i: int| 0 <= i < t.len() implies s.info.contains_key(#[trigger] t[i])
                && s.info[t[i]].group == n by {
                assert(m2.info.contains_key(t[i]));
            }
        }
        if s.nodes[n].kind is Split {
            let ch = s.children(n);
            let i0 = choose|i: int| 0 <= i < ch.len() && !m2.is_collapsed(#[trigger] ch[i]);
            assert(!s.is_collapsed(ch[i0]));
        }
    }
    assert(s.tree_wf());
    assert forall|p: PanelId| #[trigger] s.info.contains_key(p) implies s.panel_core(p) by {
        assert(m2.panel_core(p));
    }
    assert(s.panels_core());
    assert forall|p1: PanelId, p2: PanelId|
        #![trigger s.info[p1], s.info[p2]]
        s.info.contains_key(p1) && s.info.contains_key(p2) && s.info[p1].opened_by is Some
            && s.info[p1].opened_by == s.info[p2].opened_by implies p1 == p2 by {
        assert(m.info.contains_key(p1) && m.info.contains_key(p2));
        assert(m.info[p1].opened_by == m.info[p2].opened_by);
        assert(m.info[p1] == m.info[p1] && m.info[p2] == m.info[p2]);
    }
    assert(s.marks_unique());
    assert(m2.core());
    assert(s.docks_wf()) by {
        assert(m.docks_wf());
    }
    assert(s.core());
    assert forall|p: PanelId| #[trigger] s.info.contains_key(p) implies s.mark_ok(p) by {
        if s.info[p].opened_by is Some {
            assert(m.info.contains_key(p));
            assert(m.mark_ok(p));
            let o = s.info[p].opened_by.unwrap().0;
            assert(m2.info.contains_key(o));
            assert(m.info.contains_key(o));
        }
    }
    assert(s.marks_wf());
    assert forall|l: Link| #[trigger] s.links.contains(l) implies s.link_ok(l) by {
        assert(m2.link_ok(l));
    }
    assert(s.links_wf());
    let f = m2.focus;
    let rf = m2.nodes[f].region;
    m2.lemma_region_root(f);
    if rf !is Centre {
        assert(s.dock_visibility[rf] !is Hidden);
    }
    assert(s.focus_wf());
}

/// A workspace with no preview mark is saved as it is, less its zoom.
proof fn lemma_saved_from_itself(m: LayoutModel)
    requires
        m.wf(),
        no_previews(m),
    ensures
        saved_from(m, m) == unzoomed(m),
{
    reveal(LayoutModel::marks_wf);
    let s = saved_from(m, m);
    let u = unzoomed(m);
    assert forall|q: PanelId| #[trigger] m.info.contains_key(q) implies s.info[q] == m.info[q] by {
        assert(m.mark_ok(q));
        assert(!is_preview_mark(m.info[q].opened_by));
    }
    assert(s.info =~= m.info);
    assert forall|r: Region| r !is Centre implies #[trigger] saved_visibility(m, m, r)
        == m.dock_visibility[r] by {}
    assert(s.dock_visibility =~= u.dock_visibility);
    assert(s.dock_size =~= u.dock_size);
}

/// Two sequences of panels in ascending `PanelId` order that hold the same
/// panels are one sequence.
proof fn lemma_ascending_one(v1: Seq<PanelId>, v2: Seq<PanelId>)
    requires
        forall|i: int, j: int|
            0 <= i < j < v1.len() ==> (#[trigger] v1[i]).spec_raw() < (#[trigger] v1[j]).spec_raw(),
        forall|i: int, j: int|
            0 <= i < j < v2.len() ==> (#[trigger] v2[i]).spec_raw() < (#[trigger] v2[j]).spec_raw(),
        forall|x: PanelId| v1.contains(x) <==> v2.contains(x),
    ensures
        v1 == v2,
    decreases v1.len(),
{
    if v1.len() == 0 {
        if v2.len() > 0 {
            assert(v2.contains(v2[0]));
        }
        assert(v1 =~= v2);
    } else {
        assert(v1.contains(v1[0]));
        let j = choose|j: int| 0 <= j < v2.len() && v2[j] == v1[0];
        assert(v2.contains(v2[0]));
        let i = choose|i: int| 0 <= i < v1.len() && v1[i] == v2[0];
        if j > 0 {
            assert(v2[0].spec_raw() < v2[j].spec_raw());
            if i > 0 {
                assert(v1[0].spec_raw() < v1[i].spec_raw());
            }
            assert(false);
        }
        let r1 = v1.drop_first();
        let r2 = v2.drop_first();
        assert forall|x: PanelId| r1.contains(x) <==> r2.contains(x) by {
            if r1.contains(x) {
                let a = choose|a: int| 0 <= a < r1.len() && r1[a] == x;
                assert(v1[a + 1] == x);
                assert(v1.contains(x));
                let b = choose|b: int| 0 <= b < v2.len() && v2[b] == x;
                if b == 0 {
                    assert(v1[0].spec_raw() < v1[a + 1].spec_raw());
                    assert(false);
                }
                assert(r2[b - 1] == x);
            }
            if r2.contains(x) {
                let a = choose|a: int| 0 <= a < r2.len() && r2[a] == x;
                assert(v2[a + 1] == x);
                assert(v2.contains(x));
                let b = choose|b: int| 0 <= b < v1.len() && v1[b] == x;
                if b == 0 {
                    assert(v2[0].spec_raw() < v2[a + 1].spec_raw());
                    assert(false);
                }
                assert(r1[b - 1] == x);
            }
        }
        assert forall|a: int, b: int| 0 <= a < b < r1.len() implies (#[trigger] r1[a]).spec_raw()
            < (#[trigger] r1[b]).spec_raw() by {
            assert(v1[a + 1] == r1[a] && v1[b + 1] == r1[b]);
        }
        assert forall|a: int, b: int| 0 <= a < b < r2.len() implies (#[trigger] r2[a]).spec_raw()
            < (#[trigger] r2[b]).spec_raw() by {
            assert(v2[a + 1] == r2[a] && v2[b + 1] == r2[b]);
        }
        lemma_ascending_one(r1, r2);
        assert forall|a: int| 0 <= a < v1.len() implies v1[a] == v2[a] by {
            if a > 0 {
                assert(v1[a] == r1[a - 1]);
                assert(v2[a] == r2[a - 1]);
            }
        }
        assert(v1 =~= v2);
    }
}

/// Two arrangements agree on all that a save reads of a close's result:
/// the trees, the roots, the panels with their facts and groups, the
/// links, focus and the focus history. Marks, zoom and the docks may
/// differ, since `close`'s contract does not fix them.
spec fn agree(a: LayoutModel, b: LayoutModel) -> bool {
    &&& a.nodes == b.nodes
    &&& a.roots == b.roots
    &&& a.info.dom() == b.info.dom()
    &&& forall|q: PanelId| #[trigger]
        a.info.contains_key(q) ==> a.info[q].facts == b.info[q].facts && a.info[q].group
            == b.info[q].group
    &&& a.links == b.links
    &&& a.focus == b.focus
    &&& a.mru == b.mru
}

/// Two arrangements with one set of trees have one set of roots.
proof fn lemma_roots_from_nodes(a: LayoutModel, b: LayoutModel)
    requires
        a.core(),
        b.core(),
        a.nodes == b.nodes,
    ensures
        a.roots == b.roots,
{
    a.lemma_roots();
    b.lemma_roots();
    assert forall|r: Region| a.roots.contains_key(r) implies b.roots.contains_key(r) && b.roots[r]
        == a.roots[r] by {
        b.lemma_node(a.roots[r]);
    }
    assert forall|r: Region| b.roots.contains_key(r) implies a.roots.contains_key(r) by {
        a.lemma_node(b.roots[r]);
    }
    assert(a.roots =~= b.roots);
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

/// Two closes of one panel from two arrangements that agree make the same
/// start panel, and arrangements that agree, when each pins the focus
/// history as a save does.
proof fn lemma_step_agree(
    c1: LayoutModel,
    d1: LayoutModel,
    c2: LayoutModel,
    d2: LayoutModel,
    p: PanelId,
    next: nat,
    key: ContextKey,
    s1: Option<PanelId>,
    s2: Option<PanelId>,
)
    requires
        c1.wf(),
        c2.wf(),
        d1.wf(),
        d2.wf(),
        agree(c1, c2),
        c1.info.contains_key(p),
        close_post(c1, d1, p, next, key, s1),
        close_frame(c1, d1, p),
        d1.mru == history_after(c1, d1),
        close_post(c2, d2, p, next, key, s2),
        close_frame(c2, d2, p),
        d2.mru == history_after(c2, d2),
    ensures
        s1 == s2,
        agree(d1, d2),
{
    let g = c1.info[p].group;
    assert(c2.info[p].group == g);
    c1.lemma_panel(p);
    assert(c1.tabs(g) == c2.tabs(g));
    assert(last_centre_panel(c1, p) == last_centre_panel(c2, p));
    assert(empties_group(c1, p) == empties_group(c2, p));
    if s1 is Some {
        assert(s1.unwrap().spec_raw() == s2.unwrap().spec_raw());
        assert(s1 == s2);
    }
    assert(d1.info.dom() =~= d2.info.dom());
    assert forall|q: PanelId| #[trigger] d1.info.contains_key(q) implies d1.info[q].facts
        == d2.info[q].facts && d1.info[q].group == d2.info[q].group by {
        if c1.info.contains_key(q) {
            assert(c2.info.contains_key(q));
            assert(d2.info.contains_key(q));
        }
    }
    if empties_group(c1, p) {
        lemma_removal_agree(c1, c2, g);
        assert(d1.nodes == d2.nodes);
    } else {
        let n1 = d1.nodes[g];
        let n2 = d2.nodes[g];
        assert(n1.kind == n2.kind);
        assert(n1 == n2);
        assert(d1.nodes =~= d2.nodes);
    }
    lemma_roots_from_nodes(d1, d2);
    if empties_group(c1, p) {
        assert(repair_target(c1, d1, g) == repair_target(c2, d2, g));
        lemma_repaired_agree(d1, d2, c1.links, Some(g), repair_target(c1, d1, g), true);
        assert(focus_after_removal(c1, d1, g) == focus_after_removal(c2, d2, g));
    } else {
        lemma_repaired_agree(d1, d2, c1.links, None, None, true);
    }
}

/// Two traces of one save agree at every step.
proof fn lemma_traces_agree(
    t1: CloseTrace,
    t2: CloseTrace,
    m: LayoutModel,
    a1: LayoutModel,
    a2: LayoutModel,
    victims: Seq<PanelId>,
    next: nat,
    n1: nat,
    n2: nat,
    key: ContextKey,
    k: int,
)
    requires
        m.wf(),
        saves_in_order(t1, m, a1, victims, next, n1, key),
        saves_in_order(t2, m, a2, victims, next, n2, key),
        0 <= k <= victims.len(),
    ensures
        agree(t1.mids[k], t2.mids[k]),
        t1.nexts[k] == t2.nexts[k],
        t1.mids[k].wf(),
        t2.mids[k].wf(),
    decreases k,
{
    let n = victims.len() as int;
    if k < n {
        assert(close_step(t1, victims, key, k));
        assert(close_step(t2, victims, key, k));
    }
    if k == 0 {
        assert(agree(m, m));
    } else {
        lemma_traces_agree(t1, t2, m, a1, a2, victims, next, n1, n2, key, k - 1);
        assert(close_step(t1, victims, key, k - 1));
        assert(close_step(t2, victims, key, k - 1));
        assert(history_step(t1, k - 1));
        assert(history_step(t2, k - 1));
        lemma_step_agree(
            t1.mids[k - 1],
            t1.mids[k],
            t2.mids[k - 1],
            t2.mids[k],
            victims[k - 1],
            t1.nexts[k - 1],
            key,
            t1.starts[k - 1],
            t2.starts[k - 1],
        );
    }
}

/// What a save keeps is the same of two arrangements that agree.
proof fn lemma_saved_from_agree(m: LayoutModel, a: LayoutModel, b: LayoutModel)
    requires
        agree(a, b),
    ensures
        saved_from(m, a) == saved_from(m, b),
{
    let s1 = saved_from(m, a);
    let s2 = saved_from(m, b);
    assert forall|q: PanelId| #[trigger] s1.info.contains_key(q) implies s1.info[q]
        == s2.info[q] by {
        assert(saved_mark(m, a, q) == saved_mark(m, b, q));
    }
    assert(s1.info =~= s2.info);
    assert(s1.dock_visibility =~= s2.dock_visibility);
    assert(s1.dock_size =~= s2.dock_size);
}

/// What the renumbered arrangement holds for a node of the old one.
proof fn lemma_renumber_node(e: LayoutModel, k: Renumbering, n: NodeId)
    requires
        renumbers(e, k),
        e.nodes.contains_key(n),
    ensures
        renumber(e, k).nodes.contains_key((k.node)(n)),
        renumber(e, k).nodes[(k.node)(n)] == renumber_node(e.nodes[n], k),
        renumber(e, k).is_group((k.node)(n)) == e.is_group(n),
        renumber(e, k).is_split((k.node)(n)) == e.is_split(n),
        renumber(e, k).is_collapsed((k.node)(n)) == e.is_collapsed(n),
{
}

/// What the renumbered arrangement holds for a panel of the old one.
proof fn lemma_renumber_panel(e: LayoutModel, k: Renumbering, p: PanelId)
    requires
        renumbers(e, k),
        e.info.contains_key(p),
    ensures
        renumber(e, k).info.contains_key((k.panel)(p)),
        renumber(e, k).info[(k.panel)(p)] == (PanelInfoModel {
            facts: e.info[p].facts,
            opened_by: renumber_mark(e.info[p].opened_by, k),
            group: (k.node)(e.info[p].group),
        }),
{
}

/// A renumbering keeps WF-1 to WF-7 and WF-14 for the trees.
proof fn lemma_renumber_tree(e: LayoutModel, k: Renumbering)
    requires
        e.core(),
        renumbers(e, k),
    ensures
        renumber(e, k).tree_wf(),
{
    let m2 = renumber(e, k);
    let f = k.node;
    let inv = k.node_back;
    e.lemma_roots();
    assert forall|r: Region| #[trigger] m2.roots.contains_key(r) implies m2.nodes.contains_key(
        m2.roots[r],
    ) && m2.nodes[m2.roots[r]].parent is None && m2.nodes[m2.roots[r]].region == r by {
        lemma_renumber_node(e, k, e.roots[r]);
    }
    assert forall|x: NodeId| #[trigger] m2.nodes.contains_key(x) implies m2.node_wf(x) by {
        let n = inv(x);
        e.lemma_node(n);
        lemma_renumber_node(e, k, n);
        let nd = e.nodes[n];
        match nd.parent {
            None => {},
            Some(p) => {
                lemma_renumber_node(e, k, p);
                let i = choose|i: int| 0 <= i < e.children(p).len() && e.children(p)[i] == n;
                assert(m2.children(f(p))[i] == f(n));
            },
        }
        match nd.kind {
            KindModel::Split { axis, children, weights } => {
                let c2 = m2.children(x);
                assert(c2.len() == children.len());
                assert forall|i: int| 0 <= i < c2.len() implies m2.nodes.contains_key(
                    #[trigger] c2[i],
                ) && m2.nodes[c2[i]].parent == Some(x) by {
                    e.lemma_child(n, i);
                    lemma_renumber_node(e, k, children[i]);
                    assert(c2[i] == f(children[i]));
                }
                assert forall|i: int, j: int|
                    0 <= i < c2.len() && 0 <= j < c2.len() && i != j implies c2[i] != c2[j] by {
                    e.lemma_child(n, i);
                    e.lemma_child(n, j);
                    assert(c2[i] == f(children[i]));
                    assert(c2[j] == f(children[j]));
                    assert(inv(f(children[i])) == children[i]);
                    assert(inv(f(children[j])) == children[j]);
                }
                let i0 = choose|i: int|
                    0 <= i < children.len() && !e.is_collapsed(#[trigger] children[i]);
                e.lemma_child(n, i0);
                lemma_renumber_node(e, k, children[i0]);
                assert(c2[i0] == f(children[i0]));
                assert(!m2.is_collapsed(c2[i0]));
            },
            KindModel::TabGroup { panels, active, collapsed } => {
                let t2 = m2.tabs(x);
                assert(t2.len() == panels.len());
                assert forall|i: int| 0 <= i < t2.len() implies m2.info.contains_key(
                    #[trigger] t2[i],
                ) && m2.info[t2[i]].group == x by {
                    e.lemma_tab(n, i);
                    lemma_renumber_panel(e, k, panels[i]);
                    assert(t2[i] == (k.panel)(panels[i]));
                }
                assert forall|i: int, j: int|
                    0 <= i < t2.len() && 0 <= j < t2.len() && i != j implies t2[i] != t2[j] by {
                    e.lemma_tab(n, i);
                    e.lemma_tab(n, j);
                    assert(t2[i] == (k.panel)(panels[i]));
                    assert(t2[j] == (k.panel)(panels[j]));
                    assert((k.panel_back)((k.panel)(panels[i])) == panels[i]);
                    assert((k.panel_back)((k.panel)(panels[j])) == panels[j]);
                }
            },
        }
    }
    reveal(LayoutModel::tree_wf);
}

/// A renumbering keeps WF-7, WF-10 and WF-12 for the panel records.
proof fn lemma_renumber_panels(e: LayoutModel, k: Renumbering)
    requires
        e.core(),
        e.marks_wf(),
        renumbers(e, k),
    ensures
        renumber(e, k).panels_core(),
        renumber(e, k).marks_unique(),
        renumber(e, k).marks_wf(),
{
    let m2 = renumber(e, k);
    reveal(LayoutModel::marks_wf);
    assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies m2.panel_core(q) by {
        let p = (k.panel_back)(q);
        e.lemma_panel(p);
        let g = e.info[p].group;
        lemma_renumber_node(e, k, g);
        let i = choose|i: int| 0 <= i < e.tabs(g).len() && e.tabs(g)[i] == p;
        assert(m2.tabs((k.node)(g))[i] == q);
    }
    reveal(LayoutModel::panels_core);
    assert(m2.marks_unique()) by {
        reveal(LayoutModel::marks_unique);
        assert forall|q1: PanelId, q2: PanelId|
            #![trigger m2.info[q1], m2.info[q2]]
            m2.info.contains_key(q1) && m2.info.contains_key(q2) && m2.info[q1].opened_by is Some
                && m2.info[q1].opened_by == m2.info[q2].opened_by implies q1 == q2 by {
            let p1 = (k.panel_back)(q1);
            let p2 = (k.panel_back)(q2);
            assert(e.mark_ok(p1));
            assert(e.mark_ok(p2));
            let o1 = e.info[p1].opened_by.unwrap().0;
            let o2 = e.info[p2].opened_by.unwrap().0;
            assert((k.panel_back)((k.panel)(o1)) == o1);
            assert((k.panel_back)((k.panel)(o2)) == o2);
            assert(e.info[p1].opened_by == e.info[p2].opened_by);
            assert(e.info[p1] == e.info[p1] && e.info[p2] == e.info[p2]);
        }
    }
    assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies m2.mark_ok(q) by {
        let p = (k.panel_back)(q);
        assert(e.mark_ok(p));
        if e.info[p].opened_by is Some {
            lemma_renumber_panel(e, k, e.info[p].opened_by.unwrap().0);
        }
    }
}

/// A renumbering keeps WF-11 and WF-16 for the links.
proof fn lemma_renumber_links(e: LayoutModel, k: Renumbering)
    requires
        e.core(),
        e.links_wf(),
        renumbers(e, k),
    ensures
        renumber(e, k).links_wf(),
        target_unique(renumber(e, k).links),
        filter_acyclic(renumber(e, k).links),
{
    lemma_renumber_link_ok(e, k);
    lemma_renumber_target(e, k);
    lemma_renumber_acyclic(e, k);
}

/// A renumbering keeps WF-11 and WF-16 for each link.
proof fn lemma_renumber_link_ok(e: LayoutModel, k: Renumbering)
    requires
        e.core(),
        e.links_wf(),
        renumbers(e, k),
    ensures
        renumber(e, k).links_wf(),
{
    let m2 = renumber(e, k);
    let tk = turned(k);
    lemma_links_ok(e);
    assert forall|l: Link| #[trigger] m2.links.contains(l) implies m2.link_ok(l) by {
        let l0 = renumber_link(l, tk);
        assert(e.link_ok(l0));
        match l0 {
            Link::Target { from, to } => {
                e.lemma_panel(from);
                lemma_renumber_panel(e, k, from);
                lemma_renumber_node(e, k, to);
                lemma_renumber_node(e, k, e.info[from].group);
                assert((k.node_back)((k.node)(to)) == to);
                assert((k.node_back)((k.node)(e.info[from].group)) == e.info[from].group);
            },
            Link::Filter { from, to } => {
                lemma_renumber_panel(e, k, from);
                lemma_renumber_panel(e, k, to);
                assert((k.panel_back)((k.panel)(to)) == to);
                assert((k.panel_back)((k.panel)(from)) == from);
            },
        }
    }
    assert(m2.links_wf()) by {
        reveal(LayoutModel::links_wf);
    }
}

/// A renumbering keeps WF-11's target links unique.
proof fn lemma_renumber_target(e: LayoutModel, k: Renumbering)
    requires
        e.core(),
        renumbers(e, k),
    ensures
        target_unique(renumber(e, k).links),
{
    let m2 = renumber(e, k);
    let tk = turned(k);
    assert(target_unique(m2.links)) by {
        reveal(target_unique);
        assert forall|p: PanelId, t1: NodeId, t2: NodeId|
            #![trigger m2.links.contains(Link::Target { from: p, to: t1 }), m2.links.contains(Link::Target { from: p, to: t2 })]
            m2.links.contains(Link::Target { from: p, to: t1 }) && m2.links.contains(
                Link::Target { from: p, to: t2 },
            ) implies t1 == t2 by {
            let a = renumber_link(Link::Target { from: p, to: t1 }, tk);
            let b = renumber_link(Link::Target { from: p, to: t2 }, tk);
            assert(e.links.contains(a));
            assert(e.links.contains(b));
            assert((k.node_back)(t1) == (k.node_back)(t2));
            assert(renumber_link(a, k) == Link::Target { from: p, to: t1 });
            assert(renumber_link(b, k) == Link::Target { from: p, to: t2 });
        }
    }
}

/// A renumbering keeps WF-11's filter links free of cycles.
proof fn lemma_renumber_acyclic(e: LayoutModel, k: Renumbering)
    requires
        e.core(),
        renumbers(e, k),
    ensures
        filter_acyclic(renumber(e, k).links),
{
    // `renumber` is read through `lemma_renumbered_filter` alone, which
    // keeps this proof's context small (the second mutation pass found it
    // over the resource limit in runs that changed this file).
    hide(renumber);
    let m2 = renumber(e, k);
    assert(filter_acyclic(m2.links)) by {
        reveal(filter_acyclic);
        assert forall|path: Seq<PanelId>| #[trigger]
            filter_path(m2.links, path) implies path.first() != path.last() by {
            let back = Seq::new(path.len(), |i: int| (k.panel_back)(path[i]));
            assert forall|i: int|
                #![trigger back[i]]
                0 <= i < back.len() - 1 implies e.links.contains(
                Link::Filter { from: back[i], to: back[i + 1] },
            ) by {
                assert(m2.links.contains(Link::Filter { from: path[i], to: path[i + 1] }));
                lemma_renumbered_filter(e, k, path[i], path[i + 1]);
            }
            assert(filter_path(e.links, back));
            assert(back.first() != back.last());
        }
    }
}

/// A filter link of a renumbered arrangement is a filter link of the
/// arrangement, its ends named the way back.
proof fn lemma_renumbered_filter(e: LayoutModel, k: Renumbering, a: PanelId, b: PanelId)
    requires
        renumber(e, k).links.contains(Link::Filter { from: a, to: b }),
    ensures
        e.links.contains(Link::Filter { from: (k.panel_back)(a), to: (k.panel_back)(b) }),
{
    assert(renumber_link(Link::Filter { from: a, to: b }, turned(k)) == Link::Filter {
        from: (k.panel_back)(a),
        to: (k.panel_back)(b),
    });
}

/// A renumbering keeps WF-8, WF-13 and WF-15: focus, zoom, the focus
/// history and the docks.
proof fn lemma_renumber_focus(e: LayoutModel, k: Renumbering)
    requires
        e.core(),
        e.focus_wf(),
        renumbers(e, k),
    ensures
        renumber(e, k).focus_wf(),
        renumber(e, k).docks_wf(),
{
    let m2 = renumber(e, k);
    lemma_renumber_node(e, k, e.focus);
    assert forall|i: int| 0 <= i < m2.mru.len() implies m2.is_group(#[trigger] m2.mru[i]) by {
        assert(e.is_group(e.mru[i]));
        lemma_renumber_node(e, k, e.mru[i]);
    }
    assert forall|i: int, j: int|
        0 <= i < m2.mru.len() && 0 <= j < m2.mru.len() && i != j implies m2.mru[i] != m2.mru[j] by {
        assert(e.is_group(e.mru[i]));
        assert(e.is_group(e.mru[j]));
        assert((k.node_back)((k.node)(e.mru[i])) == e.mru[i]);
        assert((k.node_back)((k.node)(e.mru[j])) == e.mru[j]);
    }
}

/// LT-54: a well-formed arrangement stays well formed when its nodes and
/// its panels are renumbered apart.
proof fn lemma_renumber_wf(e: LayoutModel, k: Renumbering)
    requires
        e.wf(),
        renumbers(e, k),
    ensures
        renumber(e, k).wf(),
{
    lemma_renumber_tree(e, k);
    lemma_renumber_panels(e, k);
    lemma_renumber_links(e, k);
    lemma_renumber_focus(e, k);
}

/// LT-54: a renumbering, turned, takes the renumbered arrangement back.
proof fn lemma_renumber_back(e: LayoutModel, k: Renumbering)
    requires
        e.wf(),
        renumbers(e, k),
    ensures
        renumbers(renumber(e, k), turned(k)),
        renumber(renumber(e, k), turned(k)) == e,
{
    let m2 = renumber(e, k);
    let tk = turned(k);
    let e2 = renumber(m2, tk);
    assert(turned(tk) == k);
    e.lemma_roots();
    reveal(LayoutModel::marks_wf);
    lemma_links_ok(e);
    // Nodes.
    assert forall|y: NodeId| #[trigger] e2.nodes.contains_key(y) <==> e.nodes.contains_key(y) by {
        if e.nodes.contains_key(y) {
            lemma_renumber_node(e, k, y);
        }
    }
    assert forall|y: NodeId| #[trigger] e.nodes.contains_key(y) implies e2.nodes[y]
        == e.nodes[y] by {
        e.lemma_node(y);
        lemma_renumber_node(e, k, y);
        let nd = e.nodes[y];
        let back = renumber_node(renumber_node(nd, k), tk);
        match nd.parent {
            Some(p) => {
                assert((k.node_back)((k.node)(p)) == p);
            },
            None => {},
        }
        match nd.kind {
            KindModel::Split { axis, children, weights } => {
                assert forall|i: int| 0 <= i < children.len() implies (k.node_back)(
                    (k.node)(#[trigger] children[i]),
                ) == children[i] by {
                    e.lemma_child(y, i);
                }
                assert(back.kind->children =~= children);
            },
            KindModel::TabGroup { panels, active, collapsed } => {
                assert forall|i: int| 0 <= i < panels.len() implies (k.panel_back)(
                    (k.panel)(#[trigger] panels[i]),
                ) == panels[i] by {
                    e.lemma_tab(y, i);
                }
                assert(back.kind->panels =~= panels);
            },
        }
        assert(back == nd);
    }
    assert(e2.nodes =~= e.nodes);
    // Roots.
    assert forall|r: Region| #[trigger] e.roots.contains_key(r) implies (k.node_back)(
        (k.node)(e.roots[r]),
    ) == e.roots[r] by {}
    assert(e2.roots =~= e.roots);
    // Panels.
    assert forall|q: PanelId| #[trigger] e2.info.contains_key(q) <==> e.info.contains_key(q) by {
        if e.info.contains_key(q) {
            lemma_renumber_panel(e, k, q);
        }
    }
    assert forall|q: PanelId| #[trigger] e.info.contains_key(q) implies e2.info[q] == e.info[q] by {
        lemma_renumber_panel(e, k, q);
        e.lemma_panel(q);
        assert((k.node_back)((k.node)(e.info[q].group)) == e.info[q].group);
        assert(e.mark_ok(q));
        if e.info[q].opened_by is Some {
            let o = e.info[q].opened_by.unwrap().0;
            assert((k.panel_back)((k.panel)(o)) == o);
        }
    }
    assert(e2.info =~= e.info);
    // Links.
    assert forall|l: Link| #[trigger] e2.links.contains(l) <==> e.links.contains(l) by {
        if e.links.contains(l) {
            assert(e.link_ok(l));
            match l {
                Link::Target { from, to } => {
                    assert((k.panel_back)((k.panel)(from)) == from);
                    assert((k.node_back)((k.node)(to)) == to);
                },
                Link::Filter { from, to } => {
                    assert((k.panel_back)((k.panel)(from)) == from);
                    assert((k.panel_back)((k.panel)(to)) == to);
                },
            }
            assert(renumber_link(renumber_link(l, k), tk) == l);
            assert(m2.links.contains(renumber_link(l, k)));
        }
        if e2.links.contains(l) {
            let x = renumber_link(l, k);
            assert(m2.links.contains(x));
            assert(renumber_link(x, tk) == l);
        }
    }
    assert(e2.links =~= e.links);
    // Focus, zoom and the focus history.
    assert(e.is_group(e.focus));
    assert forall|i: int| 0 <= i < e.mru.len() implies (k.node_back)((k.node)(#[trigger] e.mru[i]))
        == e.mru[i] by {
        assert(e.is_group(e.mru[i]));
    }
    assert(e2.mru =~= e.mru);
    assert(e2 == e);
}

/// LT-53, LT-54: every panel entry of a workspace's description holds the
/// facts of a panel a save keeps.
proof fn lemma_described_facts_kept(w: WorkspaceModel, d: LayoutSpec)
    requires
        w.wf(),
        describes(w, d),
    ensures
        forall|x: Region, i: int|
            0 <= i < region_desc(d, x).panels.len() ==> kept_facts(
                w,
                (#[trigger] region_desc(d, x).panels[i]).facts,
            ),
{
    let s = choose|s: LayoutModel| #[trigger]
        saved(w, s) && same_up_to_renumbering(s, described(d));
    let k = choose|k: Renumbering| #[trigger] renumbers(s, k) && described(d) == renumber(s, k);
    lemma_lt53_what_a_save_leaves_out(w, s);
    assert forall|x: Region, i: int| 0 <= i < region_desc(d, x).panels.len() implies kept_facts(
        w,
        (#[trigger] region_desc(d, x).panels[i]).facts,
    ) by {
        let j = panel_base(d, x) + i;
        let f = region_desc(d, x).panels[i].facts;
        assert(panel_region_of(d, j) == x);
        let q = panel_id(j);
        assert(q.spec_raw() == j);
        let e = described(d);
        assert(e.info.contains_key(q));
        assert(e.info[q].facts == f);
        let p = (k.panel_back)(q);
        assert(s.info.contains_key(p));
        assert(s.info[p].facts == f);
        if w.now.info.contains_key(p) {
            assert(w.now.info.contains_key(p) && !left_out(w.now, p) && w.now.info[p].facts == f);
        }
    }
}

/// `anc_at` reads only the trees.
proof fn lemma_anc_at_agree(a: LayoutModel, b: LayoutModel, n: NodeId, lvl: nat)
    requires
        a.nodes == b.nodes,
    ensures
        anc_at(a, n, lvl) == anc_at(b, n, lvl),
    decreases a.nodes[n].depth,
{
    if a.nodes[n].depth > lvl && a.nodes[n].parent is Some
        && a.nodes[a.nodes[n].parent.unwrap()].depth < a.nodes[n].depth {
        lemma_anc_at_agree(a, b, a.nodes[n].parent.unwrap(), lvl);
    }
}

/// The trees after a group is removed depend only on the trees before.
proof fn lemma_removal_agree(a: LayoutModel, b: LayoutModel, g: NodeId)
    requires
        a.nodes == b.nodes,
    ensures
        nodes_after_removal(a, g) == nodes_after_removal(b, g),
{
    reveal(nodes_after_removal);
    match a.nodes[g].parent {
        None => {},
        Some(s) => {
            let i = a.children(s).index_of(g);
            if a.children(s).len() >= 3 {
                assert(rest_collapsed(a, s, i) == rest_collapsed(b, s, i)) by {
                    if rest_collapsed(a, s, i) {
                        assert forall|x: int|
                            0 <= x < b.children(s).len() && x != i implies b.is_collapsed(
                            #[trigger] b.children(s)[x],
                        ) by {
                            assert(a.is_collapsed(a.children(s)[x]));
                        }
                    }
                    if rest_collapsed(b, s, i) {
                        assert forall|x: int|
                            0 <= x < a.children(s).len() && x != i implies a.is_collapsed(
                            #[trigger] a.children(s)[x],
                        ) by {
                            assert(b.is_collapsed(b.children(s)[x]));
                        }
                    }
                }
            } else {
                let c = a.children(s)[heir_index(i)];
                let j = slot_of(a, s);
                assert(slot_of(b, s) == j);
                assert forall|n: NodeId| #[trigger]
                    promoted_node(a, s, c, j, n) == promoted_node(b, s, c, j, n) by {
                    lemma_anc_at_agree(a, b, n, a.nodes[c].depth);
                }
                assert(nodes_after_removal(a, g) =~= nodes_after_removal(b, g));
            }
        },
    }
}

// ---------------------------------------------------------------------
// The body of `describe`: the previews, lowest `PanelId` first.
// ---------------------------------------------------------------------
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

/// A sequence without duplicates keeps none with a new element at its end.
proof fn lemma_push_no_dup<T>(s: Seq<T>, x: T)
    requires
        s.no_duplicates(),
        !s.contains(x),
    ensures
        s.push(x).no_duplicates(),
{
    let w = s.push(x);
    assert forall|i: int, j: int| 0 <= i < w.len() && 0 <= j < w.len() && i != j implies w[i]
        != w[j] by {
        if i == s.len() {
            assert(s[j] == w[j]);
        } else if j == s.len() {
            assert(s[i] == w[i]);
        } else {
            assert(s[i] == w[i] && s[j] == w[j]);
        }
    }
}

/// The element at index `i` of a sequence without duplicates is not among
/// the ones before it.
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

/// The panels a save of `a` leaves out, lowest `PanelId` first (LT-53).
fn previews(a: &Arena) -> (r: Vec<PanelId>)
    requires
        a.repr_ok(),
    ensures
        leaves_out(a@, r@),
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
            ascending(out@),
            forall|p: PanelId|
                out@.contains(p) <==> ids@.take(i as int).contains(p) && left_out(a@, p),
        decreases ids@.len() - i,
    {
        let p = ids[i];
        proof {
            lemma_not_before(ids@, i as int);
        }
        let mark = a.panel_mark(p);
        let facts = a.panel_facts(p);
        let lo = match mark {
            Some((_, OpenedAs::Preview)) => !matches!(facts.role, PanelRole::Start),
            _ => false,
        };
        if lo {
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

// ---------------------------------------------------------------------
// The body of `describe`: closing the previews.
// ---------------------------------------------------------------------
/// The focus history plays no part in the core, the marks or the links.
proof fn lemma_mru_free(c: LayoutModel, mru: Seq<NodeId>)
    requires
        c.wf(),
    ensures
        (LayoutModel { mru, ..c }).core(),
        (LayoutModel { mru, ..c }).marks_wf(),
        (LayoutModel { mru, ..c }).links_wf(),
{
    reveal(LayoutModel::tree_wf);
    reveal(LayoutModel::panels_core);
    reveal(LayoutModel::marks_unique);
    reveal(LayoutModel::marks_wf);
    reveal(LayoutModel::links_wf);
    let x = LayoutModel { mru, ..c };
    assert forall|n: NodeId| #[trigger] x.nodes.contains_key(n) implies x.node_wf(n) by {
        assert(c.node_wf(n));
    }
    assert forall|p: PanelId| #[trigger] x.info.contains_key(p) implies x.panel_core(p) by {
        assert(c.panel_core(p));
    }
    assert forall|p: PanelId| #[trigger] x.info.contains_key(p) implies x.mark_ok(p) by {
        assert(c.mark_ok(p));
    }
    assert forall|l: Link| #[trigger] x.links.contains(l) implies x.link_ok(l) by {
        assert(c.link_ok(l));
    }
}

/// A close whose focus history is then pinned as a save pins it is still
/// a close by `close`'s rules (LT-4), with the history a save takes.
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

/// A close of the next victim is not refused: it is a panel of the
/// arrangement, not a start panel, and the centre's last panel only while
/// no start panel has been made, when the counter is not spent.
proof fn lemma_close_cannot_fail(
    m: LayoutModel,
    c: LayoutModel,
    victims: Seq<PanelId>,
    k: int,
    next0: nat,
    nextk: nat,
    key: ContextKey,
    e: EditError,
)
    requires
        m.wf(),
        leaves_out(m, victims),
        0 <= k < victims.len(),
        kept_upto(m, c, victims, k, next0, nextk, key),
        c.wf(),
        c.info.contains_key(victims[k]),
        next0 < u64::MAX,
        close_err(c, victims[k], nextk, e),
    ensures
        false,
{
    let p = victims[k];
    assert(victims.contains(p));
    assert(m.info.contains_key(p) && left_out(m, p));
    assert(c.info[p].facts == m.info[p].facts);
    if e is Exhausted {
        assert(nextk == next0 + 1);
        let g = c.info[p].group;
        let q0 = choose|q: PanelId| #[trigger] c.info.contains_key(q) && !m.info.contains_key(q);
        c.lemma_panel(q0);
        c.lemma_panel(p);
        assert(c.info[q0].facts.role is Start);
        lemma_centre_root_holds(c, g, q0);
        assert(c.tabs(g).len() == 1);
        assert(c.tabs(g).contains(p));
        assert(q0 == p);
    }
}

/// Closes each of `victims` in order, by `close`'s rules, and pins the
/// focus history after each as a save does (LT-53). Returns the panel
/// counter afterwards and the trace of the closes.
fn close_victims(
    a: &mut Arena,
    victims: &[PanelId],
    next: u64,
    key: ContextKey,
    Ghost(m): Ghost<LayoutModel>,
) -> (r: Ghost<(nat, CloseTrace)>)
    requires
        old(a).repr_ok(),
        old(a)@ == m,
        m.wf(),
        m.panels_below(next as nat),
        next < u64::MAX,
        leaves_out(m, victims@),
    ensures
        final(a).repr_ok(),
        final(a)@.wf(),
        final(a)@.dock_size == m.dock_size,
        final(a)@.panels_below(r@.0),
        saves_in_order(r@.1, m, final(a)@, victims@, next as nat, r@.0, key),
        kept_upto(m, final(a)@, victims@, victims@.len() as int, next as nat, r@.0, key),
{
    let mut np = next;
    let ghost mut t = CloseTrace { mids: seq![m], starts: Seq::empty(), nexts: seq![next as nat] };
    let mut i: usize = 0;
    proof {
        assert(victims@.take(0) =~= Seq::<PanelId>::empty());
    }
    while i < victims.len()
        invariant
            i <= victims@.len(),
            m.wf(),
            m.panels_below(next as nat),
            next < u64::MAX,
            leaves_out(m, victims@),
            a.repr_ok(),
            a@.wf(),
            a@.panels_below(np as nat),
            a@.dock_size == m.dock_size,
            trace_upto(t, m, a@, victims@, i as int, next as nat, np as nat, key),
            forall|j: int| 0 <= j < i ==> #[trigger] history_step(t, j),
            kept_upto(m, a@, victims@, i as int, next as nat, np as nat, key),
        decreases victims@.len() - i,
    {
        let p = victims[i];
        let ghost c = a@;
        proof {
            assert(victims@.contains(p));
            assert(!victims@.take(i as int).contains(p)) by {
                if victims@.take(i as int).contains(p) {
                    let j = choose|j: int| 0 <= j < i && victims@.take(i as int)[j] == p;
                    assert(victims@[j] == p);
                    assert(victims@[j].spec_raw() < victims@[i as int].spec_raw());
                }
            }
            assert(c.info.contains_key(p));
        }
        let prev = a.mru();
        let res = a.close_op(p, np, key);
        proof {
            if res is Err {
                lemma_close_cannot_fail(
                    m,
                    c,
                    victims@,
                    i as int,
                    next as nat,
                    np as nat,
                    key,
                    res->Err_0,
                );
            }
        }
        if let Ok(out) = res {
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
                lemma_kept_step(
                    m,
                    c,
                    c3,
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
        }
        i += 1;
    }
    Ghost((np as nat, t))
}

/// Writes each panel's mark as a save keeps it (LT-53): a thread mark of
/// `o`, the arrangement the save began from, while its timeline is still
/// here, and no other.
fn save_marks(a: &mut Arena, o: &Arena)
    requires
        old(a).repr_ok(),
        o.repr_ok(),
    ensures
        final(a).repr_ok(),
        final(a)@ == (LayoutModel {
            info: IMap::new(
                |q: PanelId| old(a)@.info.contains_key(q),
                |q: PanelId|
                    PanelInfoModel { opened_by: saved_mark(o@, old(a)@, q), ..old(a)@.info[q] },
            ),
            ..old(a)@
        }),
{
    let ghost m2 = a@;
    let ids = a.panel_ids();
    let mut i: usize = 0;
    while i < ids.len()
        invariant
            i <= ids@.len(),
            a.repr_ok(),
            o.repr_ok(),
            ids@.no_duplicates(),
            forall|p: PanelId| ids@.contains(p) <==> m2.info.contains_key(p),
            a@ == (LayoutModel { info: a@.info, ..m2 }),
            a@.info.dom() == m2.info.dom(),
            forall|q: PanelId| #[trigger]
                m2.info.contains_key(q) ==> a@.info[q] == (if ids@.take(i as int).contains(q) {
                    PanelInfoModel { opened_by: saved_mark(o@, m2, q), ..m2.info[q] }
                } else {
                    m2.info[q]
                }),
        decreases ids@.len() - i,
    {
        let q = ids[i];
        proof {
            lemma_not_before(ids@, i as int);
        }
        let mark = if o.has_panel(q) {
            match o.panel_mark(q) {
                Some((timeline, OpenedAs::Thread)) => if a.has_panel(timeline) {
                    Some((timeline, OpenedAs::Thread))
                } else {
                    None
                },
                _ => None,
            }
        } else {
            None
        };
        proof {
            assert(mark == saved_mark(o@, m2, q));
        }
        a.table_set_mark(q, mark);
        proof {
            assert(a@.info.dom() =~= m2.info.dom());
        }
        i += 1;
    }
    proof {
        assert(ids@.take(ids@.len() as int) =~= ids@);
        assert(a@.info =~= IMap::new(
            |q: PanelId| m2.info.contains_key(q),
            |q: PanelId| PanelInfoModel { opened_by: saved_mark(o@, m2, q), ..m2.info[q] },
        ));
    }
}

/// The visibility dock `r` is saved with (LT-53, [`saved_visibility`]).
fn saved_vis(a: &Arena, o: &Arena, r: Region, fr: Region) -> (v: Visibility)
    requires
        r !is Centre,
        fr == a@.nodes[a@.focus].region,
    ensures
        v == saved_visibility(o@, a@, r),
{
    if o.root(r).is_some() && a.root(r).is_none() {
        Visibility::Hidden
    } else {
        let own = o.dock_visibility(r);
        if fr.same(r) {
            match own {
                Visibility::Hidden => Visibility::Shown,
                _ => own,
            }
        } else {
            own
        }
    }
}

/// Writes each dock's visibility as a save keeps it, and clears the zoom
/// (LT-53).
fn save_docks(a: &mut Arena, o: &Arena)
    requires
        old(a).repr_ok(),
        old(a)@.nodes.contains_key(old(a)@.focus),
    ensures
        final(a).repr_ok(),
        final(a)@ == (LayoutModel {
            dock_visibility: IMap::new(
                |r: Region| r !is Centre,
                |r: Region| saved_visibility(o@, old(a)@, r),
            ),
            zoomed: None,
            ..old(a)@
        }),
{
    let ghost m2 = a@;
    proof {
        (*a).lemma_dock_domains();
    }
    let fr = a.region(a.focus());
    let vl = saved_vis(a, o, Region::Left, fr);
    let vr = saved_vis(a, o, Region::Right, fr);
    let vb = saved_vis(a, o, Region::Bottom, fr);
    a.set_dock_visibility(Region::Left, vl);
    a.set_dock_visibility(Region::Right, vr);
    a.set_dock_visibility(Region::Bottom, vb);
    a.set_zoomed(None);
    proof {
        assert(a@.dock_visibility =~= IMap::new(
            |r: Region| r !is Centre,
            |r: Region| saved_visibility(o@, m2, r),
        ));
    }
}

// ---------------------------------------------------------------------
// The body of `describe`: the tables a description numbers by.
// ---------------------------------------------------------------------
/// Each region's nodes and panels, in the order a description numbers
/// them.
struct Tables {
    nc: Vec<NodeId>,
    nl: Vec<NodeId>,
    nr: Vec<NodeId>,
    nb: Vec<NodeId>,
    pc: Vec<PanelId>,
    pl: Vec<PanelId>,
    pr: Vec<PanelId>,
    pb: Vec<PanelId>,
}

impl Tables {
    /// The nodes of region `r`.
    spec fn nodes_of(&self, r: Region) -> Seq<NodeId> {
        match r {
            Region::Centre => self.nc@,
            Region::Left => self.nl@,
            Region::Right => self.nr@,
            Region::Bottom => self.nb@,
        }
    }

    /// The panels of region `r`.
    spec fn panels_of(&self, r: Region) -> Seq<PanelId> {
        match r {
            Region::Centre => self.pc@,
            Region::Left => self.pl@,
            Region::Right => self.pr@,
            Region::Bottom => self.pb@,
        }
    }

    fn node_table(&self, r: Region) -> (v: &Vec<NodeId>)
        ensures
            v@ == self.nodes_of(r),
    {
        match r {
            Region::Centre => &self.nc,
            Region::Left => &self.nl,
            Region::Right => &self.nr,
            Region::Bottom => &self.nb,
        }
    }

    fn panel_table(&self, r: Region) -> (v: &Vec<PanelId>)
        ensures
            v@ == self.panels_of(r),
    {
        match r {
            Region::Centre => &self.pc,
            Region::Left => &self.pl,
            Region::Right => &self.pr,
            Region::Bottom => &self.pb,
        }
    }
}

/// The tables of region `r` list its nodes and its panels, each once.
spec fn region_tables_ok(t: Tables, s: LayoutModel, r: Region) -> bool {
    &&& t.nodes_of(r).no_duplicates()
    &&& t.panels_of(r).no_duplicates()
    &&& t.nodes_of(r).len() <= usize::MAX
    &&& t.panels_of(r).len() <= usize::MAX
    &&& forall|n: NodeId| #[trigger]
        t.nodes_of(r).contains(n) <==> s.nodes.contains_key(n) && s.nodes[n].region == r
    &&& forall|p: PanelId| #[trigger]
        t.panels_of(r).contains(p) <==> s.info.contains_key(p) && s.panel_region(p) == r
}

/// The tables of every region are right.
spec fn tables_ok(t: Tables, s: LayoutModel) -> bool {
    &&& region_tables_ok(t, s, Region::Centre)
    &&& region_tables_ok(t, s, Region::Left)
    &&& region_tables_ok(t, s, Region::Right)
    &&& region_tables_ok(t, s, Region::Bottom)
}

proof fn lemma_tables_at(t: Tables, s: LayoutModel, r: Region)
    requires
        tables_ok(t, s),
    ensures
        region_tables_ok(t, s, r),
{
}

/// The nodes of region `r`, in the order `all` lists them.
fn region_nodes(a: &Arena, all: &[NodeId], r: Region) -> (out: Vec<NodeId>)
    requires
        all@.no_duplicates(),
        forall|n: NodeId| all@.contains(n) <==> a@.nodes.contains_key(n),
    ensures
        out@.no_duplicates(),
        out@.len() <= usize::MAX,
        forall|n: NodeId| #[trigger]
            out@.contains(n) <==> a@.nodes.contains_key(n) && a@.nodes[n].region == r,
{
    let mut out: Vec<NodeId> = Vec::new();
    let mut i: usize = 0;
    while i < all.len()
        invariant
            i <= all@.len(),
            all@.no_duplicates(),
            forall|n: NodeId| all@.contains(n) <==> a@.nodes.contains_key(n),
            out@.no_duplicates(),
            forall|n: NodeId|
                out@.contains(n) <==> all@.take(i as int).contains(n) && a@.nodes[n].region == r,
        decreases all@.len() - i,
    {
        let x = all[i];
        proof {
            lemma_not_before(all@, i as int);
        }
        if a.region(x).same(r) {
            proof {
                lemma_push_no_dup(out@, x);
                lemma_push_contains(out@, x);
            }
            out.push(x);
        }
        i += 1;
    }
    proof {
        assert(all@.take(all@.len() as int) =~= all@);
    }
    let _len = out.len();
    out
}

/// The panels of region `r`, in the order `ids` lists them.
fn region_panels(a: &Arena, ids: &[PanelId], r: Region) -> (out: Vec<PanelId>)
    requires
        a.repr_ok(),
        a@.wf(),
        ids@.no_duplicates(),
        forall|p: PanelId| ids@.contains(p) <==> a@.info.contains_key(p),
    ensures
        out@.no_duplicates(),
        out@.len() <= usize::MAX,
        forall|p: PanelId| #[trigger]
            out@.contains(p) <==> a@.info.contains_key(p) && a@.panel_region(p) == r,
{
    let mut out: Vec<PanelId> = Vec::new();
    let mut i: usize = 0;
    while i < ids.len()
        invariant
            i <= ids@.len(),
            a.repr_ok(),
            a@.wf(),
            ids@.no_duplicates(),
            forall|p: PanelId| ids@.contains(p) <==> a@.info.contains_key(p),
            out@.no_duplicates(),
            forall|p: PanelId|
                out@.contains(p) <==> ids@.take(i as int).contains(p) && a@.panel_region(p) == r,
        decreases ids@.len() - i,
    {
        let x = ids[i];
        proof {
            lemma_not_before(ids@, i as int);
            a@.lemma_panel(x);
        }
        let group = a.panel_group(x);
        if a.region(group).same(r) {
            proof {
                lemma_push_no_dup(out@, x);
                lemma_push_contains(out@, x);
            }
            out.push(x);
        }
        i += 1;
    }
    proof {
        assert(ids@.take(ids@.len() as int) =~= ids@);
    }
    let _len = out.len();
    out
}

/// The tables of `a`.
fn build_tables(a: &Arena) -> (t: Tables)
    requires
        a.repr_ok(),
        a@.wf(),
    ensures
        tables_ok(t, a@),
{
    let all = a.node_ids();
    let ids = a.panel_ids();
    Tables {
        nc: region_nodes(a, all.as_slice(), Region::Centre),
        nl: region_nodes(a, all.as_slice(), Region::Left),
        nr: region_nodes(a, all.as_slice(), Region::Right),
        nb: region_nodes(a, all.as_slice(), Region::Bottom),
        pc: region_panels(a, ids.as_slice(), Region::Centre),
        pl: region_panels(a, ids.as_slice(), Region::Left),
        pr: region_panels(a, ids.as_slice(), Region::Right),
        pb: region_panels(a, ids.as_slice(), Region::Bottom),
    }
}

/// The index of `n` in `v`.
fn find_node(v: &[NodeId], n: NodeId) -> (i: usize)
    requires
        v@.contains(n),
        v@.no_duplicates(),
    ensures
        i < v@.len(),
        v@[i as int] == n,
        i as int == v@.index_of(n),
{
    let mut i: usize = 0;
    while i < v.len()
        invariant
            i <= v@.len(),
            v@.contains(n),
            v@.no_duplicates(),
            forall|k: int| 0 <= k < i ==> v@[k] != n,
        decreases v@.len() - i,
    {
        if v[i].same(n) {
            proof {
                let j = v@.index_of(n);
                assert(0 <= j < v@.len() && v@[j] == n);
            }
            return i;
        }
        i += 1;
    }
    proof {
        let j = choose|j: int| 0 <= j < v@.len() && v@[j] == n;
        assert(v@[j] != n);
    }
    0
}

/// The index of `p` in `v`.
fn find_panel(v: &[PanelId], p: PanelId) -> (i: usize)
    requires
        v@.contains(p),
        v@.no_duplicates(),
    ensures
        i < v@.len(),
        v@[i as int] == p,
        i as int == v@.index_of(p),
{
    let mut i: usize = 0;
    while i < v.len()
        invariant
            i <= v@.len(),
            v@.contains(p),
            v@.no_duplicates(),
            forall|k: int| 0 <= k < i ==> v@[k] != p,
        decreases v@.len() - i,
    {
        if v[i].same(p) {
            proof {
                let j = v@.index_of(p);
                assert(0 <= j < v@.len() && v@[j] == p);
            }
            return i;
        }
        i += 1;
    }
    proof {
        let j = choose|j: int| 0 <= j < v@.len() && v@[j] == p;
        assert(v@[j] != p);
    }
    0
}

/// The index of node `n` in its region's table.
spec fn nidx(t: Tables, s: LayoutModel, n: NodeId) -> int {
    t.nodes_of(s.nodes[n].region).index_of(n)
}

/// The index of panel `p` in its region's table.
spec fn pidx(t: Tables, s: LayoutModel, p: PanelId) -> int {
    t.panels_of(s.panel_region(p)).index_of(p)
}

/// The reference a description gives node `n`.
spec fn nref(t: Tables, s: LayoutModel, n: NodeId) -> NodeRef {
    NodeRef { region: s.nodes[n].region, index: nidx(t, s, n) as usize }
}

/// The reference a description gives panel `p`.
spec fn pref(t: Tables, s: LayoutModel, p: PanelId) -> PanelRef {
    PanelRef { region: s.panel_region(p), index: pidx(t, s, p) as usize }
}

/// Where node `n` is in its region's table.
proof fn lemma_nidx(t: Tables, s: LayoutModel, n: NodeId)
    requires
        tables_ok(t, s),
        s.nodes.contains_key(n),
    ensures
        0 <= nidx(t, s, n) < t.nodes_of(s.nodes[n].region).len(),
        t.nodes_of(s.nodes[n].region)[nidx(t, s, n)] == n,
        nidx(t, s, n) as usize as int == nidx(t, s, n),
        forall|i: int|
            0 <= i < t.nodes_of(s.nodes[n].region).len() && t.nodes_of(s.nodes[n].region)[i] == n
                ==> i == nidx(t, s, n),
{
    let r = s.nodes[n].region;
    lemma_tables_at(t, s, r);
    assert(t.nodes_of(r).contains(n));
}

/// Where panel `p` is in its region's table.
proof fn lemma_pidx(t: Tables, s: LayoutModel, p: PanelId)
    requires
        tables_ok(t, s),
        s.info.contains_key(p),
    ensures
        0 <= pidx(t, s, p) < t.panels_of(s.panel_region(p)).len(),
        t.panels_of(s.panel_region(p))[pidx(t, s, p)] == p,
        pidx(t, s, p) as usize as int == pidx(t, s, p),
        forall|i: int|
            0 <= i < t.panels_of(s.panel_region(p)).len() && t.panels_of(s.panel_region(p))[i] == p
                ==> i == pidx(t, s, p),
{
    let r = s.panel_region(p);
    lemma_tables_at(t, s, r);
    assert(t.panels_of(r).contains(p));
}

fn node_ref_at(a: &Arena, t: &Tables, n: NodeId) -> (r: NodeRef)
    requires
        tables_ok(*t, a@),
        a@.nodes.contains_key(n),
    ensures
        r == nref(*t, a@, n),
{
    let reg = a.region(n);
    proof {
        lemma_tables_at(*t, a@, reg);
        assert(t.nodes_of(reg).contains(n));
    }
    let i = find_node(t.node_table(reg).as_slice(), n);
    NodeRef { region: reg, index: i }
}

fn panel_ref_at(a: &Arena, t: &Tables, p: PanelId) -> (r: PanelRef)
    requires
        a.repr_ok(),
        a@.wf(),
        tables_ok(*t, a@),
        a@.info.contains_key(p),
    ensures
        r == pref(*t, a@, p),
{
    proof {
        a@.lemma_panel(p);
    }
    let group = a.panel_group(p);
    let reg = a.region(group);
    proof {
        lemma_tables_at(*t, a@, reg);
        assert(t.panels_of(reg).contains(p));
    }
    let index = find_panel(t.panel_table(reg).as_slice(), p);
    PanelRef { region: reg, index }
}

// ---------------------------------------------------------------------
// The body of `describe`: writing the description.
// ---------------------------------------------------------------------
/// The description of node `n`.
spec fn node_spec(t: Tables, s: LayoutModel, n: NodeId) -> NodeSpec {
    let nd = s.nodes[n];
    let parent = match nd.parent {
        Some(p) => Some(nidx(t, s, p) as usize),
        None => None,
    };
    match nd.kind {
        KindModel::Split { axis, children, weights } => NodeSpec::Split {
            parent,
            depth: nd.depth as u8,
            axis,
            children: Seq::new(children.len(), |j: int| nidx(t, s, children[j]) as usize),
            weights,
        },
        KindModel::TabGroup { panels, active, collapsed } => NodeSpec::Tabs {
            parent,
            depth: nd.depth as u8,
            panels: Seq::new(panels.len(), |j: int| pidx(t, s, panels[j]) as usize),
            active: active as usize,
            collapsed,
        },
    }
}

/// A node's depth fits a `u8`, and a tab group's active index a `usize`.
spec fn node_fits(s: LayoutModel, n: NodeId) -> bool {
    &&& s.nodes[n].depth <= u8::MAX
    &&& s.is_group(n) ==> s.nodes[n].kind->active <= usize::MAX
}

/// The description of panel `p`.
spec fn panel_spec(t: Tables, s: LayoutModel, p: PanelId) -> PanelDesc {
    PanelDesc {
        facts: s.info[p].facts,
        group: nidx(t, s, s.info[p].group) as usize,
        thread_of: match s.info[p].opened_by {
            Some((o, OpenedAs::Thread)) => Some(pref(t, s, o)),
            _ => None,
        },
    }
}

/// The description of link `l`.
spec fn link_spec(t: Tables, s: LayoutModel, l: Link) -> LinkDesc {
    match l {
        Link::Target { from, to } => LinkDesc::Target {
            from: pref(t, s, from),
            to: nref(t, s, to),
        },
        Link::Filter { from, to } => LinkDesc::Filter {
            from: pref(t, s, from),
            to: pref(t, s, to),
        },
    }
}

/// The description of region `r`.
spec fn region_spec(t: Tables, s: LayoutModel, r: Region) -> RegionSpec {
    RegionSpec {
        nodes: Seq::new(t.nodes_of(r).len(), |i: int| node_spec(t, s, t.nodes_of(r)[i])),
        root: if s.roots.contains_key(r) {
            Some(nidx(t, s, s.roots[r]) as usize)
        } else {
            None
        },
        panels: Seq::new(t.panels_of(r).len(), |i: int| panel_spec(t, s, t.panels_of(r)[i])),
        size: if r is Centre {
            0u32
        } else {
            s.dock_size[r] as u32
        },
        visibility: if r is Centre {
            Visibility::Shown
        } else {
            s.dock_visibility[r]
        },
    }
}

/// The description of the whole arrangement, its links as given.
spec fn desc_spec(t: Tables, s: LayoutModel, links: Seq<LinkDesc>) -> LayoutSpec {
    LayoutSpec {
        centre: region_spec(t, s, Region::Centre),
        left: region_spec(t, s, Region::Left),
        right: region_spec(t, s, Region::Right),
        bottom: region_spec(t, s, Region::Bottom),
        links,
        focus: nref(t, s, s.focus),
        mru: Some(Seq::new(s.mru.len(), |i: int| nref(t, s, s.mru[i]))),
    }
}

fn write_node(a: &Arena, t: &Tables, n: NodeId) -> (out: NodeDesc)
    requires
        a.repr_ok(),
        a@.wf(),
        tables_ok(*t, a@),
        a@.nodes.contains_key(n),
    ensures
        out@ == node_spec(*t, a@, n),
        node_fits(a@, n),
{
    proof {
        a@.lemma_node(n);
    }
    let mut parent = None;
    if let Some(up) = a.parent(n) {
        parent = Some(node_ref_at(a, t, up).index);
    }
    let depth = a.depth(n);
    if a.is_group(n) {
        let tabs = a.tabs(n);
        let mut idx: Vec<usize> = Vec::new();
        let mut j: usize = 0;
        while j < tabs.len()
            invariant
                j <= tabs@.len(),
                a.repr_ok(),
                a@.wf(),
                tables_ok(*t, a@),
                a@.is_group(n),
                tabs@ == a@.tabs(n),
                idx@.len() == j,
                forall|k: int| 0 <= k < j ==> #[trigger] idx@[k] == pidx(*t, a@, tabs@[k]) as usize,
            decreases tabs@.len() - j,
        {
            proof {
                a@.lemma_tab(n, j as int);
            }
            let pr = panel_ref_at(a, t, tabs[j]);
            idx.push(pr.index);
            j += 1;
        }
        let active = a.active(n);
        let collapsed = a.is_collapsed(n);
        proof {
            assert(idx@ =~= Seq::new(tabs@.len(), |k: int| pidx(*t, a@, tabs@[k]) as usize));
        }
        NodeDesc::Tabs { parent, depth, panels: idx, active, collapsed }
    } else {
        let ch = a.children(n);
        let mut idx: Vec<usize> = Vec::new();
        let mut j: usize = 0;
        while j < ch.len()
            invariant
                j <= ch@.len(),
                a.repr_ok(),
                a@.wf(),
                tables_ok(*t, a@),
                a@.is_split(n),
                a@.node_wf(n),
                ch@ == a@.children(n),
                idx@.len() == j,
                forall|k: int| 0 <= k < j ==> #[trigger] idx@[k] == nidx(*t, a@, ch@[k]) as usize,
            decreases ch@.len() - j,
        {
            let nr = node_ref_at(a, t, ch[j]);
            idx.push(nr.index);
            j += 1;
        }
        let axis = a.axis(n);
        let weights = a.weights(n);
        proof {
            assert(idx@ =~= Seq::new(ch@.len(), |k: int| nidx(*t, a@, ch@[k]) as usize));
        }
        NodeDesc::Split { parent, depth, axis, children: idx, weights }
    }
}

fn write_panel(a: &Arena, t: &Tables, p: PanelId) -> (out: PanelDesc)
    requires
        a.repr_ok(),
        a@.wf(),
        tables_ok(*t, a@),
        a@.info.contains_key(p),
    ensures
        out == panel_spec(*t, a@, p),
{
    proof {
        a@.lemma_panel(p);
        reveal(LayoutModel::marks_wf);
        assert(a@.mark_ok(p));
    }
    let facts = a.panel_facts(p);
    let home = a.panel_group(p);
    let group = node_ref_at(a, t, home).index;
    let thread_of = match a.panel_mark(p) {
        Some((timeline, OpenedAs::Thread)) => Some(panel_ref_at(a, t, timeline)),
        _ => None,
    };
    PanelDesc { facts, group, thread_of }
}

fn write_region(a: &Arena, t: &Tables, r: Region) -> (out: RegionDesc)
    requires
        a.repr_ok(),
        a@.wf(),
        tables_ok(*t, a@),
    ensures
        out@ == region_spec(*t, a@, r),
        forall|i: int| 0 <= i < t.nodes_of(r).len() ==> node_fits(a@, #[trigger] t.nodes_of(r)[i]),
        r !is Centre ==> a@.dock_size[r] <= u32::MAX,
{
    proof {
        lemma_tables_at(*t, a@, r);
    }
    let nv = t.node_table(r);
    let mut nodes: Vec<NodeDesc> = Vec::new();
    let mut i: usize = 0;
    while i < nv.len()
        invariant
            i <= nv@.len(),
            a.repr_ok(),
            a@.wf(),
            tables_ok(*t, a@),
            region_tables_ok(*t, a@, r),
            nv@ == t.nodes_of(r),
            nodes@.len() == i,
            forall|k: int| 0 <= k < i ==> (#[trigger] nodes@[k])@ == node_spec(*t, a@, nv@[k]),
            forall|k: int| 0 <= k < i ==> node_fits(a@, #[trigger] nv@[k]),
        decreases nv@.len() - i,
    {
        proof {
            assert(nv@.contains(nv@[i as int]));
        }
        let nd = write_node(a, t, nv[i]);
        nodes.push(nd);
        i += 1;
    }
    let pv = t.panel_table(r);
    let mut panels: Vec<PanelDesc> = Vec::new();
    let mut i: usize = 0;
    while i < pv.len()
        invariant
            i <= pv@.len(),
            a.repr_ok(),
            a@.wf(),
            tables_ok(*t, a@),
            region_tables_ok(*t, a@, r),
            pv@ == t.panels_of(r),
            panels@.len() == i,
            forall|k: int| 0 <= k < i ==> #[trigger] panels@[k] == panel_spec(*t, a@, pv@[k]),
        decreases pv@.len() - i,
    {
        proof {
            assert(pv@.contains(pv@[i as int]));
        }
        let pd = write_panel(a, t, pv[i]);
        panels.push(pd);
        i += 1;
    }
    let root = match a.root(r) {
        Some(top) => {
            proof {
                a@.lemma_roots();
            }
            Some(node_ref_at(a, t, top).index)
        },
        None => None,
    };
    let (size, visibility) = match r {
        Region::Centre => (0u32, Visibility::Shown),
        _ => (a.dock_size(r), a.dock_visibility(r)),
    };
    let out = RegionDesc { nodes, root, panels, size, visibility };
    proof {
        assert(out@.nodes =~= region_spec(*t, a@, r).nodes);
        assert(out@.panels =~= region_spec(*t, a@, r).panels);
    }
    out
}

fn write_link(a: &Arena, t: &Tables, l: Link) -> (out: LinkDesc)
    requires
        a.repr_ok(),
        a@.wf(),
        tables_ok(*t, a@),
        a@.link_ok(l),
    ensures
        out == link_spec(*t, a@, l),
{
    match l {
        Link::Target { from, to } => LinkDesc::Target {
            from: panel_ref_at(a, t, from),
            to: node_ref_at(a, t, to),
        },
        Link::Filter { from, to } => LinkDesc::Filter {
            from: panel_ref_at(a, t, from),
            to: panel_ref_at(a, t, to),
        },
    }
}

fn panel_ref_same(x: PanelRef, y: PanelRef) -> (r: bool)
    ensures
        r == (x == y),
{
    x.region.same(y.region) && x.index == y.index
}

fn link_desc_same(x: LinkDesc, y: LinkDesc) -> (r: bool)
    ensures
        r == (x == y),
{
    match (x, y) {
        (LinkDesc::Target { from: f1, to: t1 }, LinkDesc::Target { from: f2, to: t2 }) => {
            panel_ref_same(f1, f2) && t1.region.same(t2.region) && t1.index == t2.index
        },
        (LinkDesc::Filter { from: f1, to: t1 }, LinkDesc::Filter { from: f2, to: t2 }) => {
            panel_ref_same(f1, f2) && panel_ref_same(t1, t2)
        },
        _ => false,
    }
}

fn has_link(v: &[LinkDesc], x: LinkDesc) -> (r: bool)
    ensures
        r == v@.contains(x),
{
    let mut i: usize = 0;
    while i < v.len()
        invariant
            i <= v@.len(),
            forall|k: int| 0 <= k < i ==> v@[k] != x,
        decreases v@.len() - i,
    {
        if link_desc_same(v[i], x) {
            proof {
                assert(v@[i as int] == x);
            }
            return true;
        }
        i += 1;
    }
    false
}

fn write_links(a: &Arena, t: &Tables) -> (out: Vec<LinkDesc>)
    requires
        a.repr_ok(),
        a@.wf(),
        tables_ok(*t, a@),
    ensures
        out@.no_duplicates(),
        forall|desc: LinkDesc|
            out@.contains(desc) <==> exists|l: Link| #[trigger]
                a@.links.contains(l) && link_spec(*t, a@, l) == desc,
{
    let ls = a.links();
    proof {
        lemma_links_ok(a@);
    }
    let mut out: Vec<LinkDesc> = Vec::new();
    let mut i: usize = 0;
    while i < ls.len()
        invariant
            i <= ls@.len(),
            a.repr_ok(),
            a@.wf(),
            tables_ok(*t, a@),
            a@.links == seq_set(ls@),
            forall|l: Link| #[trigger] a@.links.contains(l) ==> a@.link_ok(l),
            out@.no_duplicates(),
            forall|desc: LinkDesc|
                out@.contains(desc) <==> exists|k: int|
                    0 <= k < i && link_spec(*t, a@, #[trigger] ls@[k]) == desc,
        decreases ls@.len() - i,
    {
        let l = ls[i];
        proof {
            assert(ls@.contains(l));
            assert(a@.links.contains(l));
        }
        let desc = write_link(a, t, l);
        let ghost before = out@;
        if !has_link(out.as_slice(), desc) {
            proof {
                lemma_push_no_dup(out@, desc);
            }
            out.push(desc);
        }
        proof {
            lemma_push_contains(before, desc);
            assert forall|y: LinkDesc|
                out@.contains(y) <==> exists|k: int|
                    0 <= k < i + 1 && link_spec(*t, a@, #[trigger] ls@[k]) == y by {
                if out@.contains(y) && !before.contains(y) {
                    assert(link_spec(*t, a@, ls@[i as int]) == y);
                }
                if exists|k: int| 0 <= k < i + 1 && link_spec(*t, a@, #[trigger] ls@[k]) == y {
                    let k = choose|k: int|
                        0 <= k < i + 1 && link_spec(*t, a@, #[trigger] ls@[k]) == y;
                    if k < i {
                        assert(before.contains(y));
                    }
                }
            }
        }
        i += 1;
    }
    proof {
        assert forall|desc: LinkDesc|
            out@.contains(desc) <==> exists|l: Link| #[trigger]
                a@.links.contains(l) && link_spec(*t, a@, l) == desc by {
            if out@.contains(desc) {
                let k = choose|k: int|
                    0 <= k < ls@.len() && link_spec(*t, a@, #[trigger] ls@[k]) == desc;
                assert(ls@.contains(ls@[k]));
                assert(a@.links.contains(ls@[k]));
            }
            if exists|l: Link| #[trigger] a@.links.contains(l) && link_spec(*t, a@, l) == desc {
                let l = choose|l: Link| #[trigger]
                    a@.links.contains(l) && link_spec(*t, a@, l) == desc;
                assert(ls@.contains(l));
                let k = choose|k: int| 0 <= k < ls@.len() && ls@[k] == l;
                assert(link_spec(*t, a@, ls@[k]) == desc);
            }
        }
    }
    out
}

fn write_mru(a: &Arena, t: &Tables) -> (out: Vec<NodeRef>)
    requires
        a.repr_ok(),
        a@.wf(),
        tables_ok(*t, a@),
    ensures
        out@ == Seq::new(a@.mru.len(), |i: int| nref(*t, a@, a@.mru[i])),
{
    let mru = a.mru();
    let mut out: Vec<NodeRef> = Vec::new();
    let mut i: usize = 0;
    while i < mru.len()
        invariant
            i <= mru@.len(),
            a.repr_ok(),
            a@.wf(),
            tables_ok(*t, a@),
            mru@ == a@.mru,
            out@.len() == i,
            forall|k: int| 0 <= k < i ==> #[trigger] out@[k] == nref(*t, a@, mru@[k]),
        decreases mru@.len() - i,
    {
        proof {
            assert(a@.is_group(a@.mru[i as int]));
        }
        let x = node_ref_at(a, t, mru[i]);
        out.push(x);
        i += 1;
    }
    proof {
        assert(out@ =~= Seq::new(a@.mru.len(), |i: int| nref(*t, a@, a@.mru[i])));
    }
    out
}

// ---------------------------------------------------------------------
// The body of `describe`: the description means the saved arrangement,
// renumbered by place in the tables (LT-54).
// ---------------------------------------------------------------------
/// Every node of the tables, in table order.
spec fn all_nodes(t: Tables) -> Seq<NodeId> {
    t.nc@ + t.nl@ + t.nr@ + t.nb@
}

/// Every panel of the tables, in table order.
spec fn all_panels(t: Tables) -> Seq<PanelId> {
    t.pc@ + t.pl@ + t.pr@ + t.pb@
}

/// The place in [`all_nodes`] of region `r`'s first node.
spec fn nbase(t: Tables, r: Region) -> int {
    match r {
        Region::Centre => 0,
        Region::Left => t.nc@.len() as int,
        Region::Right => (t.nc@.len() + t.nl@.len()) as int,
        Region::Bottom => (t.nc@.len() + t.nl@.len() + t.nr@.len()) as int,
    }
}

/// The place in [`all_panels`] of region `r`'s first panel.
spec fn pbase(t: Tables, r: Region) -> int {
    match r {
        Region::Centre => 0,
        Region::Left => t.pc@.len() as int,
        Region::Right => (t.pc@.len() + t.pl@.len()) as int,
        Region::Bottom => (t.pc@.len() + t.pl@.len() + t.pr@.len()) as int,
    }
}

/// The region whose table holds place `k` of [`all_nodes`].
spec fn nrgn(t: Tables, k: int) -> Region {
    if k < nbase(t, Region::Left) {
        Region::Centre
    } else if k < nbase(t, Region::Right) {
        Region::Left
    } else if k < nbase(t, Region::Bottom) {
        Region::Right
    } else {
        Region::Bottom
    }
}

/// The region whose table holds place `k` of [`all_panels`].
spec fn prgn(t: Tables, k: int) -> Region {
    if k < pbase(t, Region::Left) {
        Region::Centre
    } else if k < pbase(t, Region::Right) {
        Region::Left
    } else if k < pbase(t, Region::Bottom) {
        Region::Right
    } else {
        Region::Bottom
    }
}

/// The renumbering a description makes: each node and panel by its place
/// in the tables.
spec fn renum(t: Tables, s: LayoutModel) -> Renumbering {
    Renumbering {
        node: |n: NodeId| node_id(nbase(t, s.nodes[n].region) + nidx(t, s, n)),
        node_back: |x: NodeId| all_nodes(t)[x.spec_index() as int],
        panel: |p: PanelId| panel_id(pbase(t, s.panel_region(p)) + pidx(t, s, p)),
        panel_back: |q: PanelId| all_panels(t)[q.spec_raw() as int],
    }
}

/// Place `i` of region `r`'s node table in [`all_nodes`].
proof fn lemma_all_nodes_at(t: Tables, r: Region, i: int)
    requires
        0 <= i < t.nodes_of(r).len(),
    ensures
        0 <= nbase(t, r) + i < all_nodes(t).len(),
        all_nodes(t)[nbase(t, r) + i] == t.nodes_of(r)[i],
        nrgn(t, nbase(t, r) + i) == r,
{
    let ab = t.nc@ + t.nl@;
    let abc = ab + t.nr@;
    assert(all_nodes(t) == abc + t.nb@);
    match r {
        Region::Centre => {
            assert(ab[i] == t.nc@[i]);
            assert(abc[i] == ab[i]);
        },
        Region::Left => {
            let k = nbase(t, r) + i;
            assert(ab[k] == t.nl@[i]);
            assert(abc[k] == ab[k]);
        },
        Region::Right => {
            let k = nbase(t, r) + i;
            assert(abc[k] == t.nr@[i]);
        },
        Region::Bottom => {},
    }
}

/// Place `k` of [`all_nodes`] in its region's node table.
proof fn lemma_all_nodes_where(t: Tables, k: int)
    requires
        0 <= k < all_nodes(t).len(),
    ensures
        nbase(t, nrgn(t, k)) <= k < nbase(t, nrgn(t, k)) + t.nodes_of(nrgn(t, k)).len(),
        all_nodes(t)[k] == t.nodes_of(nrgn(t, k))[k - nbase(t, nrgn(t, k))],
{
    let r = nrgn(t, k);
    lemma_all_nodes_at(t, r, k - nbase(t, r));
}

/// Place `i` of region `r`'s panel table in [`all_panels`].
proof fn lemma_all_panels_at(t: Tables, r: Region, i: int)
    requires
        0 <= i < t.panels_of(r).len(),
    ensures
        0 <= pbase(t, r) + i < all_panels(t).len(),
        all_panels(t)[pbase(t, r) + i] == t.panels_of(r)[i],
        prgn(t, pbase(t, r) + i) == r,
{
    let ab = t.pc@ + t.pl@;
    let abc = ab + t.pr@;
    assert(all_panels(t) == abc + t.pb@);
    match r {
        Region::Centre => {
            assert(ab[i] == t.pc@[i]);
            assert(abc[i] == ab[i]);
        },
        Region::Left => {
            let k = pbase(t, r) + i;
            assert(ab[k] == t.pl@[i]);
            assert(abc[k] == ab[k]);
        },
        Region::Right => {
            let k = pbase(t, r) + i;
            assert(abc[k] == t.pr@[i]);
        },
        Region::Bottom => {},
    }
}

/// Place `k` of [`all_panels`] in its region's panel table.
proof fn lemma_all_panels_where(t: Tables, k: int)
    requires
        0 <= k < all_panels(t).len(),
    ensures
        pbase(t, prgn(t, k)) <= k < pbase(t, prgn(t, k)) + t.panels_of(prgn(t, k)).len(),
        all_panels(t)[k] == t.panels_of(prgn(t, k))[k - pbase(t, prgn(t, k))],
{
    let r = prgn(t, k);
    lemma_all_panels_at(t, r, k - pbase(t, r));
}

/// Where node `n` goes, and that the way back brings it home.
proof fn lemma_node_num(t: Tables, s: LayoutModel, n: NodeId)
    requires
        tables_ok(t, s),
        all_nodes(t).len() <= u32::MAX,
        s.nodes.contains_key(n),
    ensures
        0 <= nbase(t, s.nodes[n].region) + nidx(t, s, n) < all_nodes(t).len(),
        all_nodes(t)[nbase(t, s.nodes[n].region) + nidx(t, s, n)] == n,
        (renum(t, s).node)(n) == node_id(nbase(t, s.nodes[n].region) + nidx(t, s, n)),
        (renum(t, s).node)(n).spec_index() as int == nbase(t, s.nodes[n].region) + nidx(t, s, n),
        (renum(t, s).node)(n).spec_generation() == 0,
        (renum(t, s).node_back)((renum(t, s).node)(n)) == n,
{
    lemma_nidx(t, s, n);
    lemma_all_nodes_at(t, s.nodes[n].region, nidx(t, s, n));
}

/// The node at place `k` of the tables, and where it goes.
proof fn lemma_node_back(t: Tables, s: LayoutModel, k: int)
    requires
        tables_ok(t, s),
        all_nodes(t).len() <= u32::MAX,
        0 <= k < all_nodes(t).len(),
    ensures
        s.nodes.contains_key(all_nodes(t)[k]),
        s.nodes[all_nodes(t)[k]].region == nrgn(t, k),
        nbase(t, nrgn(t, k)) + nidx(t, s, all_nodes(t)[k]) == k,
        (renum(t, s).node)(all_nodes(t)[k]) == node_id(k),
{
    lemma_all_nodes_where(t, k);
    let r = nrgn(t, k);
    let x = all_nodes(t)[k];
    lemma_tables_at(t, s, r);
    assert(t.nodes_of(r).contains(x));
    lemma_nidx(t, s, x);
}

/// Where panel `p` goes, and that the way back brings it home.
proof fn lemma_panel_num(t: Tables, s: LayoutModel, p: PanelId)
    requires
        tables_ok(t, s),
        all_panels(t).len() < u64::MAX,
        s.info.contains_key(p),
    ensures
        0 <= pbase(t, s.panel_region(p)) + pidx(t, s, p) < all_panels(t).len(),
        all_panels(t)[pbase(t, s.panel_region(p)) + pidx(t, s, p)] == p,
        (renum(t, s).panel)(p) == panel_id(pbase(t, s.panel_region(p)) + pidx(t, s, p)),
        (renum(t, s).panel)(p).spec_raw() as int == pbase(t, s.panel_region(p)) + pidx(t, s, p),
        (renum(t, s).panel_back)((renum(t, s).panel)(p)) == p,
{
    lemma_pidx(t, s, p);
    lemma_all_panels_at(t, s.panel_region(p), pidx(t, s, p));
}

/// The panel at place `k` of the tables, and where it goes.
proof fn lemma_panel_back(t: Tables, s: LayoutModel, k: int)
    requires
        tables_ok(t, s),
        all_panels(t).len() < u64::MAX,
        0 <= k < all_panels(t).len(),
    ensures
        s.info.contains_key(all_panels(t)[k]),
        s.panel_region(all_panels(t)[k]) == prgn(t, k),
        pbase(t, prgn(t, k)) + pidx(t, s, all_panels(t)[k]) == k,
        (renum(t, s).panel)(all_panels(t)[k]) == panel_id(k),
{
    lemma_all_panels_where(t, k);
    let r = prgn(t, k);
    let x = all_panels(t)[k];
    lemma_tables_at(t, s, r);
    assert(t.panels_of(r).contains(x));
    lemma_pidx(t, s, x);
}

/// The tables list each node of `s` once.
proof fn lemma_all_nodes_ok(t: Tables, s: LayoutModel)
    requires
        tables_ok(t, s),
    ensures
        all_nodes(t).no_duplicates(),
        forall|i: int|
            0 <= i < all_nodes(t).len() ==> s.nodes.contains_key(#[trigger] all_nodes(t)[i]),
{
    let v = all_nodes(t);
    assert forall|i: int| 0 <= i < v.len() implies s.nodes.contains_key(#[trigger] v[i])
        && s.nodes[v[i]].region == nrgn(t, i) by {
        lemma_all_nodes_where(t, i);
        lemma_tables_at(t, s, nrgn(t, i));
        assert(t.nodes_of(nrgn(t, i)).contains(v[i]));
    }
    assert forall|i: int, j: int| 0 <= i < v.len() && 0 <= j < v.len() && i != j implies v[i]
        != v[j] by {
        lemma_all_nodes_where(t, i);
        lemma_all_nodes_where(t, j);
        if v[i] == v[j] {
            let r = nrgn(t, i);
            assert(nrgn(t, j) == r);
            lemma_tables_at(t, s, r);
            assert(t.nodes_of(r)[i - nbase(t, r)] == t.nodes_of(r)[j - nbase(t, r)]);
        }
    }
}

/// The tables list each panel of `s` once.
proof fn lemma_all_panels_ok(t: Tables, s: LayoutModel)
    requires
        tables_ok(t, s),
    ensures
        all_panels(t).no_duplicates(),
        forall|i: int|
            0 <= i < all_panels(t).len() ==> s.info.contains_key(#[trigger] all_panels(t)[i]),
{
    let v = all_panels(t);
    assert forall|i: int| 0 <= i < v.len() implies s.info.contains_key(#[trigger] v[i])
        && s.panel_region(v[i]) == prgn(t, i) by {
        lemma_all_panels_where(t, i);
        lemma_tables_at(t, s, prgn(t, i));
        assert(t.panels_of(prgn(t, i)).contains(v[i]));
    }
    assert forall|i: int, j: int| 0 <= i < v.len() && 0 <= j < v.len() && i != j implies v[i]
        != v[j] by {
        lemma_all_panels_where(t, i);
        lemma_all_panels_where(t, j);
        if v[i] == v[j] {
            let r = prgn(t, i);
            assert(prgn(t, j) == r);
            lemma_tables_at(t, s, r);
            assert(t.panels_of(r)[i - pbase(t, r)] == t.panels_of(r)[j - pbase(t, r)]);
        }
    }
}

/// Panels, none twice, whose counter values are below `bound` are at most
/// `bound`; fewer when one such value is missing.
proof fn lemma_raws_fit(ps: Seq<PanelId>, bound: int, hole: Option<PanelId>)
    requires
        0 <= bound,
        ps.no_duplicates(),
        forall|i: int| 0 <= i < ps.len() ==> ((#[trigger] ps[i]).spec_raw() as int) < bound,
        hole is Some ==> !ps.contains(hole.unwrap()) && (hole.unwrap().spec_raw() as int) < bound,
    ensures
        ps.len() <= bound,
        hole is Some ==> ps.len() < bound,
{
    let ints = ps.map_values(|p: PanelId| p.spec_raw() as int);
    assert forall|i: int, j: int|
        0 <= i < ints.len() && 0 <= j < ints.len() && i != j implies ints[i] != ints[j] by {
        if ints[i] == ints[j] {
            assert(ps[i].spec_raw() == ps[j].spec_raw());
            assert(ps[i] == ps[j]);
        }
    }
    ints.unique_seq_to_set();
    vstd::set_lib::lemma_int_range(0, bound);
    let range = vstd::set_lib::set_int_range(0, bound);
    if hole is Some {
        let h = hole.unwrap();
        let r2 = range.remove(h.spec_raw() as int);
        assert forall|x: int| #[trigger] ints.to_set().contains(x) implies r2.contains(x) by {
            let i = choose|i: int| 0 <= i < ints.len() && ints[i] == x;
            if x == h.spec_raw() as int {
                assert(ps[i].spec_raw() == h.spec_raw());
                assert(ps[i] == h);
                assert(ps.contains(h));
            }
        }
        vstd::set_lib::lemma_len_subset(ints.to_set(), r2);
        assert(range.contains(h.spec_raw() as int));
        assert(r2.len() == range.len() - 1);
    } else {
        assert forall|x: int| #[trigger] ints.to_set().contains(x) implies range.contains(x) by {
            let i = choose|i: int| 0 <= i < ints.len() && ints[i] == x;
        }
        vstd::set_lib::lemma_len_subset(ints.to_set(), range);
    }
}

/// What the writers need of the saved arrangement and its tables.
spec fn write_ok(t: Tables, s: LayoutModel) -> bool {
    &&& s.wf()
    &&& tables_ok(t, s)
    &&& all_nodes(t).len() <= u32::MAX
    &&& all_panels(t).len() < u64::MAX
    &&& forall|n: NodeId| #[trigger] s.nodes.contains_key(n) ==> node_fits(s, n)
    &&& forall|r: Region| #[trigger] s.dock_size.contains_key(r) <==> r !is Centre
    &&& forall|r: Region| #[trigger] s.dock_visibility.contains_key(r) <==> r !is Centre
    &&& forall|r: Region| r !is Centre ==> #[trigger] s.dock_size[r] <= u32::MAX
    &&& s.zoomed is None
    &&& forall|q: PanelId| #[trigger]
        s.info.contains_key(q) ==> !is_preview_mark(s.info[q].opened_by)
}

/// The description's tables are the writers' tables, so it numbers as they
/// do.
proof fn lemma_desc_shape(t: Tables, s: LayoutModel, links: Seq<LinkDesc>)
    ensures
        forall|r: Region| #[trigger] region_desc(desc_spec(t, s, links), r) == region_spec(t, s, r),
        forall|r: Region| #[trigger] node_base(desc_spec(t, s, links), r) == nbase(t, r),
        forall|r: Region| #[trigger] panel_base(desc_spec(t, s, links), r) == pbase(t, r),
        node_count(desc_spec(t, s, links)) == all_nodes(t).len(),
        panel_count(desc_spec(t, s, links)) == all_panels(t).len(),
        forall|k: int| #[trigger] node_region(desc_spec(t, s, links), k) == nrgn(t, k),
        forall|k: int| #[trigger] panel_region_of(desc_spec(t, s, links), k) == prgn(t, k),
{
    let d = desc_spec(t, s, links);
    assert forall|r: Region| #[trigger] region_desc(d, r) == region_spec(t, s, r) by {}
    assert(d.centre.nodes.len() == t.nc@.len());
    assert(d.left.nodes.len() == t.nl@.len());
    assert(d.right.nodes.len() == t.nr@.len());
    assert(d.bottom.nodes.len() == t.nb@.len());
    assert(d.centre.panels.len() == t.pc@.len());
    assert(d.left.panels.len() == t.pl@.len());
    assert(d.right.panels.len() == t.pr@.len());
    assert(d.bottom.panels.len() == t.pb@.len());
}

/// A node's description, read back, is the node renumbered.
proof fn lemma_node_model(t: Tables, s: LayoutModel, n: NodeId)
    requires
        write_ok(t, s),
        s.nodes.contains_key(n),
    ensures
        node_model(
            node_spec(t, s, n),
            s.nodes[n].region,
            nbase(t, s.nodes[n].region),
            pbase(t, s.nodes[n].region),
        ) == renumber_node(s.nodes[n], renum(t, s)),
        node_refs_ok(
            node_spec(t, s, n),
            t.nodes_of(s.nodes[n].region).len() as int,
            t.panels_of(s.nodes[n].region).len() as int,
        ),
{
    let k = renum(t, s);
    let nd = s.nodes[n];
    let r = nd.region;
    let nb = nbase(t, r);
    let pb = pbase(t, r);
    s.lemma_node(n);
    assert(node_fits(s, n));
    if let Some(p) = nd.parent {
        lemma_nidx(t, s, p);
        lemma_node_num(t, s, p);
    }
    match nd.kind {
        KindModel::Split { axis, children, weights } => {
            let ix = Seq::new(children.len(), |j: int| nidx(t, s, children[j]) as usize);
            assert forall|j: int| 0 <= j < children.len() implies node_id(nb + ix[j]) == (k.node)(
                children[j],
            ) && ix[j] < t.nodes_of(r).len() by {
                s.lemma_child(n, j);
                lemma_nidx(t, s, children[j]);
            }
            assert(Seq::new(children.len(), |j: int| node_id(nb + ix[j])) =~= Seq::new(
                children.len(),
                |i: int| (k.node)(children[i]),
            ));
        },
        KindModel::TabGroup { panels, active, collapsed } => {
            let ix = Seq::new(panels.len(), |j: int| pidx(t, s, panels[j]) as usize);
            assert forall|j: int| 0 <= j < panels.len() implies panel_id(pb + ix[j]) == (k.panel)(
                panels[j],
            ) && ix[j] < t.panels_of(r).len() by {
                s.lemma_tab(n, j);
                lemma_pidx(t, s, panels[j]);
            }
            assert(Seq::new(panels.len(), |j: int| panel_id(pb + ix[j])) =~= Seq::new(
                panels.len(),
                |i: int| (k.panel)(panels[i]),
            ));
        },
    }
}

/// A panel's description, read back, is the panel's record renumbered.
proof fn lemma_panel_model(t: Tables, s: LayoutModel, links: Seq<LinkDesc>, p: PanelId)
    requires
        write_ok(t, s),
        s.info.contains_key(p),
    ensures
        panel_model(desc_spec(t, s, links), s.panel_region(p), panel_spec(t, s, p)) == (
        PanelInfoModel {
            facts: s.info[p].facts,
            opened_by: renumber_mark(s.info[p].opened_by, renum(t, s)),
            group: (renum(t, s).node)(s.info[p].group),
        }),
        panel_refs_ok(
            desc_spec(t, s, links),
            panel_spec(t, s, p),
            t.nodes_of(s.panel_region(p)).len() as int,
        ),
{
    let d = desc_spec(t, s, links);
    lemma_desc_shape(t, s, links);
    s.lemma_panel(p);
    lemma_nidx(t, s, s.info[p].group);
    reveal(LayoutModel::marks_wf);
    assert(s.mark_ok(p));
    assert(!is_preview_mark(s.info[p].opened_by));
    if let Some((o, kind)) = s.info[p].opened_by {
        lemma_pidx(t, s, o);
        assert(region_desc(d, s.panel_region(o)) == region_spec(t, s, s.panel_region(o)));
    }
}

/// A link's description, read back, is the link renumbered, and the way
/// back brings it home.
proof fn lemma_link_of(t: Tables, s: LayoutModel, links: Seq<LinkDesc>, l: Link)
    requires
        write_ok(t, s),
        s.link_ok(l),
    ensures
        link_of(desc_spec(t, s, links), link_spec(t, s, l)) == renumber_link(l, renum(t, s)),
        renumber_link(renumber_link(l, renum(t, s)), turned(renum(t, s))) == l,
        link_refs_ok(desc_spec(t, s, links), link_spec(t, s, l)),
{
    let d = desc_spec(t, s, links);
    lemma_desc_shape(t, s, links);
    match l {
        Link::Target { from, to } => {
            lemma_panel_num(t, s, from);
            lemma_node_num(t, s, to);
            lemma_pidx(t, s, from);
            lemma_nidx(t, s, to);
            assert(region_desc(d, s.panel_region(from)) == region_spec(t, s, s.panel_region(from)));
            assert(region_desc(d, s.nodes[to].region) == region_spec(t, s, s.nodes[to].region));
        },
        Link::Filter { from, to } => {
            lemma_panel_num(t, s, from);
            lemma_panel_num(t, s, to);
            lemma_pidx(t, s, from);
            lemma_pidx(t, s, to);
            assert(region_desc(d, s.panel_region(from)) == region_spec(t, s, s.panel_region(from)));
            assert(region_desc(d, s.panel_region(to)) == region_spec(t, s, s.panel_region(to)));
        },
    }
}

/// The description's nodes are the saved nodes renumbered.
proof fn lemma_written_nodes(t: Tables, s: LayoutModel, links: Seq<LinkDesc>)
    requires
        write_ok(t, s),
    ensures
        described(desc_spec(t, s, links)).nodes == renumber(s, renum(t, s)).nodes,
{
    let d = desc_spec(t, s, links);
    let k = renum(t, s);
    let a = described(d);
    let e = renumber(s, k);
    lemma_desc_shape(t, s, links);
    assert forall|x: NodeId| #[trigger] a.nodes.contains_key(x) <==> e.nodes.contains_key(x) by {
        if a.nodes.contains_key(x) {
            let i = x.spec_index() as int;
            lemma_node_back(t, s, i);
            assert(x == node_id(i));
        }
        if e.nodes.contains_key(x) {
            lemma_node_num(t, s, (k.node_back)(x));
        }
    }
    assert forall|x: NodeId| #[trigger] e.nodes.contains_key(x) implies a.nodes[x]
        == e.nodes[x] by {
        let n = (k.node_back)(x);
        lemma_node_num(t, s, n);
        let r = s.nodes[n].region;
        let i = x.spec_index() as int;
        assert(i == nbase(t, r) + nidx(t, s, n));
        lemma_nidx(t, s, n);
        lemma_all_nodes_at(t, r, nidx(t, s, n));
        assert(node_region(d, i) == r);
        assert(region_desc(d, r).nodes[nidx(t, s, n)] == node_spec(t, s, n));
        lemma_node_model(t, s, n);
    }
    assert(a.nodes =~= e.nodes);
}

/// The description's panels are the saved panels renumbered.
proof fn lemma_written_info(t: Tables, s: LayoutModel, links: Seq<LinkDesc>)
    requires
        write_ok(t, s),
    ensures
        described(desc_spec(t, s, links)).info == renumber(s, renum(t, s)).info,
{
    let d = desc_spec(t, s, links);
    let k = renum(t, s);
    let a = described(d);
    let e = renumber(s, k);
    lemma_desc_shape(t, s, links);
    assert forall|q: PanelId| #[trigger] a.info.contains_key(q) <==> e.info.contains_key(q) by {
        if a.info.contains_key(q) {
            let i = q.spec_raw() as int;
            lemma_panel_back(t, s, i);
            assert(q == panel_id(i));
        }
        if e.info.contains_key(q) {
            lemma_panel_num(t, s, (k.panel_back)(q));
        }
    }
    assert forall|q: PanelId| #[trigger] e.info.contains_key(q) implies a.info[q] == e.info[q] by {
        let p = (k.panel_back)(q);
        lemma_panel_num(t, s, p);
        let r = s.panel_region(p);
        let i = q.spec_raw() as int;
        assert(i == pbase(t, r) + pidx(t, s, p));
        lemma_pidx(t, s, p);
        lemma_all_panels_at(t, r, pidx(t, s, p));
        assert(panel_region_of(d, i) == r);
        assert(region_desc(d, r).panels[pidx(t, s, p)] == panel_spec(t, s, p));
        lemma_panel_model(t, s, links, p);
    }
    assert(a.info =~= e.info);
}

/// The description's links are the saved links renumbered.
proof fn lemma_written_links(t: Tables, s: LayoutModel, links: Seq<LinkDesc>)
    requires
        write_ok(t, s),
        forall|x: LinkDesc|
            links.contains(x) <==> exists|l: Link| #[trigger]
                s.links.contains(l) && link_spec(t, s, l) == x,
    ensures
        described(desc_spec(t, s, links)).links == renumber(s, renum(t, s)).links,
        links_refs_ok(desc_spec(t, s, links)),
{
    let d = desc_spec(t, s, links);
    let k = renum(t, s);
    let a = described(d);
    let e = renumber(s, k);
    lemma_links_ok(s);
    assert forall|l: Link| #[trigger] a.links.contains(l) <==> e.links.contains(l) by {
        if a.links.contains(l) {
            let i = choose|i: int| 0 <= i < d.links.len() && link_of(d, #[trigger] d.links[i]) == l;
            assert(links.contains(links[i]));
            let l0 = choose|l0: Link| #[trigger]
                s.links.contains(l0) && link_spec(t, s, l0) == links[i];
            lemma_link_of(t, s, links, l0);
        }
        if e.links.contains(l) {
            let l0 = renumber_link(l, turned(k));
            lemma_link_of(t, s, links, l0);
            assert(links.contains(link_spec(t, s, l0)));
            let i = choose|i: int| 0 <= i < links.len() && links[i] == link_spec(t, s, l0);
            assert(link_of(d, d.links[i]) == l);
        }
    }
    assert(a.links =~= e.links);
    assert forall|i: int| 0 <= i < d.links.len() implies link_refs_ok(d, #[trigger] d.links[i]) by {
        assert(links.contains(links[i]));
        let l0 = choose|l0: Link| #[trigger]
            s.links.contains(l0) && link_spec(t, s, l0) == links[i];
        lemma_link_of(t, s, links, l0);
    }
}

/// The description's roots, docks, focus, zoom and history are the saved
/// ones renumbered.
proof fn lemma_written_rest(t: Tables, s: LayoutModel, links: Seq<LinkDesc>)
    requires
        write_ok(t, s),
    ensures
        described(desc_spec(t, s, links)).roots == renumber(s, renum(t, s)).roots,
        described(desc_spec(t, s, links)).dock_size == renumber(s, renum(t, s)).dock_size,
        described(desc_spec(t, s, links)).dock_visibility == renumber(
            s,
            renum(t, s),
        ).dock_visibility,
        described(desc_spec(t, s, links)).focus == renumber(s, renum(t, s)).focus,
        described(desc_spec(t, s, links)).zoomed == renumber(s, renum(t, s)).zoomed,
        described(desc_spec(t, s, links)).mru == renumber(s, renum(t, s)).mru,
        node_ref_ok(desc_spec(t, s, links), desc_spec(t, s, links).focus),
        mru_refs_ok(desc_spec(t, s, links)),
        forall|r: Region| #[trigger] root_ref_ok(desc_spec(t, s, links), r),
        desc_spec(t, s, links).centre.root is Some,
{
    let d = desc_spec(t, s, links);
    let k = renum(t, s);
    let a = described(d);
    let e = renumber(s, k);
    lemma_desc_shape(t, s, links);
    s.lemma_roots();
    assert forall|r: Region| s.roots.contains_key(r) implies #[trigger] desc_root(d, r) == (k.node)(
        s.roots[r],
    ) && root_ref_ok(d, r) by {
        lemma_nidx(t, s, s.roots[r]);
    }
    assert forall|r: Region| #[trigger] root_ref_ok(d, r) by {
        if s.roots.contains_key(r) {
            lemma_nidx(t, s, s.roots[r]);
        }
    }
    assert(a.roots =~= e.roots);
    assert(a.dock_size =~= e.dock_size);
    assert(a.dock_visibility =~= e.dock_visibility);
    lemma_nidx(t, s, s.focus);
    assert(region_desc(d, s.nodes[s.focus].region) == region_spec(t, s, s.nodes[s.focus].region));
    assert forall|i: int| 0 <= i < s.mru.len() implies node_of(d, nref(t, s, #[trigger] s.mru[i]))
        == (k.node)(s.mru[i]) && node_ref_ok(d, nref(t, s, s.mru[i])) by {
        assert(s.is_group(s.mru[i]));
        lemma_nidx(t, s, s.mru[i]);
        assert(region_desc(d, s.nodes[s.mru[i]].region) == region_spec(
            t,
            s,
            s.nodes[s.mru[i]].region,
        ));
    }
    assert(a.mru =~= e.mru);
}

/// Every index the description of region `r` holds is in range.
proof fn lemma_written_region_refs(t: Tables, s: LayoutModel, links: Seq<LinkDesc>, r: Region)
    requires
        write_ok(t, s),
    ensures
        nodes_refs_ok(desc_spec(t, s, links), r),
        panels_refs_ok(desc_spec(t, s, links), r),
{
    let d = desc_spec(t, s, links);
    lemma_desc_shape(t, s, links);
    lemma_tables_at(t, s, r);
    let x = region_desc(d, r);
    assert forall|i: int| 0 <= i < x.nodes.len() implies node_refs_ok(
        #[trigger] x.nodes[i],
        x.nodes.len() as int,
        x.panels.len() as int,
    ) by {
        let n = t.nodes_of(r)[i];
        assert(t.nodes_of(r).contains(n));
        lemma_node_model(t, s, n);
    }
    assert forall|i: int| 0 <= i < x.panels.len() implies panel_refs_ok(
        d,
        #[trigger] x.panels[i],
        x.nodes.len() as int,
    ) by {
        let p = t.panels_of(r)[i];
        assert(t.panels_of(r).contains(p));
        lemma_panel_model(t, s, links, p);
    }
}

/// LT-54 for what the writers write: the description is well indexed and
/// means the saved arrangement, renumbered by place in the tables.
proof fn lemma_written(t: Tables, s: LayoutModel, links: Seq<LinkDesc>)
    requires
        write_ok(t, s),
        forall|x: LinkDesc|
            links.contains(x) <==> exists|l: Link| #[trigger]
                s.links.contains(l) && link_spec(t, s, l) == x,
    ensures
        refs_ok(desc_spec(t, s, links)),
        renumbers(s, renum(t, s)),
        described(desc_spec(t, s, links)) == renumber(s, renum(t, s)),
{
    let d = desc_spec(t, s, links);
    let k = renum(t, s);
    lemma_desc_shape(t, s, links);
    lemma_written_nodes(t, s, links);
    lemma_written_info(t, s, links);
    lemma_written_links(t, s, links);
    lemma_written_rest(t, s, links);
    lemma_written_region_refs(t, s, links, Region::Centre);
    lemma_written_region_refs(t, s, links, Region::Left);
    lemma_written_region_refs(t, s, links, Region::Right);
    lemma_written_region_refs(t, s, links, Region::Bottom);
    assert(region_refs_ok(d, Region::Centre));
    assert(region_refs_ok(d, Region::Left));
    assert(region_refs_ok(d, Region::Right));
    assert(region_refs_ok(d, Region::Bottom));
    assert forall|n: NodeId| #[trigger] s.nodes.contains_key(n) implies (k.node_back)((k.node)(n))
        == n by {
        lemma_node_num(t, s, n);
    }
    assert forall|p: PanelId| #[trigger] s.info.contains_key(p) implies (k.panel_back)((k.panel)(p))
        == p by {
        lemma_panel_num(t, s, p);
    }
}

// ---------------------------------------------------------------------
// LT-54 in values: the example's renumbering, and why the variants have
// none.
// ---------------------------------------------------------------------
/// The example's renumbering of nodes: the split and the second group
/// change places.
spec fn ex_node(x: NodeId) -> NodeId {
    if x == node_id(0) {
        node_id(2)
    } else if x == node_id(2) {
        node_id(0)
    } else {
        x
    }
}

/// The example's renumbering of panels: `x`, `y` and `z` move on by one.
spec fn ex_panel(q: PanelId) -> PanelId {
    if q == panel_id(0) {
        panel_id(1)
    } else if q == panel_id(1) {
        panel_id(2)
    } else if q == panel_id(2) {
        panel_id(0)
    } else {
        q
    }
}

/// The way back from [`ex_panel`].
spec fn ex_panel_back(q: PanelId) -> PanelId {
    if q == panel_id(1) {
        panel_id(0)
    } else if q == panel_id(2) {
        panel_id(1)
    } else if q == panel_id(0) {
        panel_id(2)
    } else {
        q
    }
}

/// The renumbering that takes the example to its reordered description.
spec fn ex_renum() -> Renumbering {
    Renumbering {
        node: |x: NodeId| ex_node(x),
        node_back: |x: NodeId| ex_node(x),
        panel: |q: PanelId| ex_panel(q),
        panel_back: |q: PanelId| ex_panel_back(q),
    }
}

/// The first four loaded IDs are four, and a loaded ID below four is one
/// of them.
proof fn lemma_ex_ids()
    ensures
        node_id(0) != node_id(1),
        node_id(0) != node_id(2),
        node_id(0) != node_id(3),
        node_id(1) != node_id(2),
        node_id(1) != node_id(3),
        node_id(2) != node_id(3),
        panel_id(0) != panel_id(1),
        panel_id(0) != panel_id(2),
        panel_id(0) != panel_id(3),
        panel_id(1) != panel_id(2),
        panel_id(1) != panel_id(3),
        panel_id(2) != panel_id(3),
        forall|k: int| 0 <= k < 4 ==> (#[trigger] node_id(k)).spec_index() == k,
        forall|k: int| 0 <= k < 4 ==> (#[trigger] node_id(k)).spec_generation() == 0,
        forall|k: int| 0 <= k < 4 ==> (#[trigger] panel_id(k)).spec_raw() == k,
        forall|x: NodeId|
            x.spec_generation() == 0 && (x.spec_index() as int) < 4 ==> x == node_id(
                x.spec_index() as int,
            ),
        forall|q: PanelId| (q.spec_raw() as int) < 4 ==> q == panel_id(q.spec_raw() as int),
{
}

/// LT-54, the positive half: the example and its reordered description
/// are one arrangement up to [`ex_renum`].
proof fn lemma_ex_reordered(x: PanelFacts, y: PanelFacts, z: PanelFacts, n: PanelFacts)
    ensures
        same_up_to_renumbering(
            described(example(x, y, z, n, 3000, 7000, false, true, false)),
            described(example_reordered(x, y, z, n)),
        ),
{
    let d1 = example(x, y, z, n, 3000, 7000, false, true, false);
    let d2 = example_reordered(x, y, z, n);
    let e1 = described(d1);
    let e2 = described(d2);
    let k = ex_renum();
    let e = renumber(e1, k);
    lemma_ex_ids();
    let n0 = node_id(0);
    let n1 = node_id(1);
    let n2 = node_id(2);
    let n3 = node_id(3);
    let p0 = panel_id(0);
    let p1 = panel_id(1);
    let p2 = panel_id(2);
    let p3 = panel_id(3);
    assert(node_count(d1) == 4 && node_count(d2) == 4);
    assert(panel_count(d1) == 4 && panel_count(d2) == 4);
    assert(renumbers(e1, k));
    // The nodes.
    assert forall|a: NodeId| #[trigger] e2.nodes.contains_key(a) <==> e.nodes.contains_key(a) by {
        if e2.nodes.contains_key(a) || e1.nodes.contains_key(ex_node(a)) {
            assert(a == n0 || a == n1 || a == n2 || a == n3 || ex_node(a) == n0 || ex_node(a) == n1
                || ex_node(a) == n2 || ex_node(a) == n3);
        }
    }
    assert(e2.nodes[n0] == e.nodes[n0]) by {
        assert(e2.nodes[n0].kind->panels =~= seq![p2, p0]);
        assert(e.nodes[n0].kind->panels =~= seq![p2, p0]);
    }
    assert(e2.nodes[n1] == e.nodes[n1]) by {
        assert(e2.nodes[n1].kind->panels =~= seq![p1]);
        assert(e.nodes[n1].kind->panels =~= seq![p1]);
    }
    assert(e2.nodes[n2] == e.nodes[n2]) by {
        assert(e2.nodes[n2].kind->children =~= seq![n1, n0]);
        assert(e.nodes[n2].kind->children =~= seq![n1, n0]);
    }
    assert(e2.nodes[n3] == e.nodes[n3]) by {
        assert(e2.nodes[n3].kind->panels =~= seq![p3]);
        assert(e.nodes[n3].kind->panels =~= seq![p3]);
    }
    assert(e2.nodes =~= e.nodes);
    // The panels.
    assert forall|q: PanelId| #[trigger] e2.info.contains_key(q) <==> e.info.contains_key(q) by {
        if e2.info.contains_key(q) || e1.info.contains_key(ex_panel_back(q)) {
            assert(q == p0 || q == p1 || q == p2 || q == p3 || ex_panel_back(q) == p0
                || ex_panel_back(q) == p1 || ex_panel_back(q) == p2 || ex_panel_back(q) == p3);
        }
    }
    assert(e2.info[p0] == e.info[p0]);
    assert(e2.info[p1] == e.info[p1]);
    assert(e2.info[p2] == e.info[p2]);
    assert(e2.info[p3] == e.info[p3]);
    assert(e2.info =~= e.info);
    // The roots, the docks, focus and the history.
    assert(e2.roots =~= e.roots);
    assert(e2.dock_size =~= e.dock_size);
    assert(e2.dock_visibility =~= e.dock_visibility);
    assert(e2.mru =~= e.mru);
    // The link.
    let l1 = Link::Target { from: p3, to: n2 };
    let l2 = Link::Target { from: p3, to: n0 };
    assert(link_of(d1, d1.links[0]) == l1);
    assert(link_of(d2, d2.links[0]) == l2);
    assert forall|l: Link| #[trigger] e2.links.contains(l) <==> e.links.contains(l) by {
        if e2.links.contains(l) {
            let i = choose|i: int|
                0 <= i < d2.links.len() && link_of(d2, #[trigger] d2.links[i]) == l;
            assert(i == 0);
            assert(renumber_link(l, turned(k)) == l1);
            assert(e1.links.contains(l1));
        }
        if e.links.contains(l) {
            let l0 = renumber_link(l, turned(k));
            assert(e1.links.contains(l0));
            let i = choose|i: int|
                0 <= i < d1.links.len() && link_of(d1, #[trigger] d1.links[i]) == l0;
            assert(i == 0);
            assert(l0 == l1);
            assert(l == l2);
            assert(desc_has_link(d2, l));
        }
    }
    assert(e2.links =~= e.links);
    assert(e2 == e);
    assert(renumbers(e1, k) && e2 == renumber(e1, k));
}

/// The arrangement the example or one of its variants means, kept opaque
/// so the variants' proofs reason from [`lemma_ex_facts`] alone.
#[verifier::opaque]
spec fn ex_model(
    x: PanelFacts,
    y: PanelFacts,
    z: PanelFacts,
    n: PanelFacts,
    w0: u32,
    w1: u32,
    swap_tabs: bool,
    linked: bool,
    swap_history: bool,
) -> LayoutModel {
    described(example(x, y, z, n, w0, w1, swap_tabs, linked, swap_history))
}

/// The facts the four loaded panels of the example and its variants hold,
/// and the nodes of its centre.
proof fn lemma_ex_facts(
    x: PanelFacts,
    y: PanelFacts,
    z: PanelFacts,
    n: PanelFacts,
    w0: u32,
    w1: u32,
    swap_tabs: bool,
    linked: bool,
    swap_history: bool,
)
    ensures
        ({
            let e = ex_model(x, y, z, n, w0, w1, swap_tabs, linked, swap_history);
            &&& e.nodes.contains_key(node_id(0))
            &&& e.nodes.contains_key(node_id(1))
            &&& e.nodes.contains_key(node_id(2))
            &&& e.nodes.contains_key(node_id(3))
            &&& e.info.contains_key(panel_id(0))
            &&& e.info.contains_key(panel_id(1))
            &&& e.info.contains_key(panel_id(2))
            &&& e.info.contains_key(panel_id(3))
            &&& e.info[panel_id(0)].facts == x
            &&& e.info[panel_id(1)].facts == y
            &&& e.info[panel_id(2)].facts == z
            &&& e.info[panel_id(3)].facts == n
            &&& e.roots.contains_key(Region::Centre)
            &&& e.roots[Region::Centre] == node_id(0)
            &&& e.nodes[node_id(0)].kind is Split
            &&& e.nodes[node_id(1)].kind is TabGroup
            &&& e.nodes[node_id(2)].kind is TabGroup
            &&& e.nodes[node_id(0)].kind->weights == seq![w0, w1]
            &&& e.nodes[node_id(1)].kind->panels =~= seq![panel_id(0)]
            &&& e.nodes[node_id(2)].kind->panels =~= (if swap_tabs {
                seq![panel_id(2), panel_id(1)]
            } else {
                seq![panel_id(1), panel_id(2)]
            })
            &&& e.nodes[node_id(1)].region == Region::Centre
            &&& e.nodes[node_id(3)].region == Region::Left
            &&& e.focus == node_id(2)
            &&& e.mru =~= (if swap_history {
                seq![node_id(2), node_id(3), node_id(1)]
            } else {
                seq![node_id(2), node_id(1), node_id(3)]
            })
            &&& (linked ==> e.links.contains(Link::Target { from: panel_id(3), to: node_id(2) }))
            &&& (!linked ==> forall|l: Link| !(#[trigger] e.links.contains(l)))
        }),
{
    reveal(ex_model);
    lemma_ex_ids();
    let d = example(x, y, z, n, w0, w1, swap_tabs, linked, swap_history);
    if linked {
        assert(link_of(d, d.links[0]) == Link::Target { from: panel_id(3), to: node_id(2) });
    }
}

/// A renumbering of the example that keeps it whole sends each of its
/// nodes and panels to one whose way back is where it came from, and its
/// roots, focus and focus history to the new names of theirs. The
/// variants' proofs hide `renumber` and read it through this lemma alone,
/// which keeps their contexts small (the second mutation pass found them
/// over the resource limit in 23 of 29 runs that changed this file).
proof fn lemma_ex_back(e1: LayoutModel, k: Renumbering)
    requires
        renumbers(e1, k),
    ensures
        forall|a: NodeId| #[trigger]
            e1.nodes.contains_key(a) ==> (k.node_back)((k.node)(a)) == a && renumber(e1, k).nodes[(
            k.node)(a)] == renumber_node(e1.nodes[a], k),
        forall|q: PanelId| #[trigger]
            e1.info.contains_key(q) ==> (k.panel_back)((k.panel)(q)) == q && renumber(e1, k).info[(
            k.panel)(q)].facts == e1.info[q].facts,
        e1.roots.contains_key(Region::Centre) ==> renumber(e1, k).roots[Region::Centre] == (k.node)(
            e1.roots[Region::Centre],
        ),
        renumber(e1, k).focus == (k.node)(e1.focus),
        forall|i: int|
            0 <= i < e1.mru.len() ==> #[trigger] renumber(e1, k).mru[i] == (k.node)(e1.mru[i]),
{
}

/// LT-54, in values: with the weights exchanged, the root keeps its place
/// and its weights differ.
proof fn lemma_ex_weights(x: PanelFacts, y: PanelFacts, z: PanelFacts, n: PanelFacts)
    ensures
        !same_up_to_renumbering(
            ex_model(x, y, z, n, 3000, 7000, false, true, false),
            ex_model(x, y, z, n, 7000, 3000, false, true, false),
        ),
{
    hide(renumber);
    let e1 = ex_model(x, y, z, n, 3000, 7000, false, true, false);
    let ew = ex_model(x, y, z, n, 7000, 3000, false, true, false);
    if same_up_to_renumbering(e1, ew) {
        lemma_ex_ids();
        lemma_ex_facts(x, y, z, n, 3000, 7000, false, true, false);
        lemma_ex_facts(x, y, z, n, 7000, 3000, false, true, false);
        let n0 = node_id(0);
        let k = choose|k: Renumbering| #[trigger] renumbers(e1, k) && ew == renumber(e1, k);
        lemma_ex_back(e1, k);
        assert(ew.roots[Region::Centre] == (k.node)(e1.roots[Region::Centre]));
        assert((k.node)(n0) == n0);
        assert(ew.nodes[n0] == renumber_node(e1.nodes[n0], k));
        assert(ew.nodes[n0].kind->weights[0] != e1.nodes[n0].kind->weights[0]);
    }
}

/// LT-54, in values: with the tabs exchanged, the focused group keeps its
/// place, so its tabs name the panels of facts `y` and `z` the other way
/// round.
proof fn lemma_ex_tabs(x: PanelFacts, y: PanelFacts, z: PanelFacts, n: PanelFacts)
    requires
        y != z,
    ensures
        !same_up_to_renumbering(
            ex_model(x, y, z, n, 3000, 7000, false, true, false),
            ex_model(x, y, z, n, 3000, 7000, true, true, false),
        ),
{
    hide(renumber);
    let e1 = ex_model(x, y, z, n, 3000, 7000, false, true, false);
    let es = ex_model(x, y, z, n, 3000, 7000, true, true, false);
    if same_up_to_renumbering(e1, es) {
        lemma_ex_ids();
        lemma_ex_facts(x, y, z, n, 3000, 7000, false, true, false);
        lemma_ex_facts(x, y, z, n, 3000, 7000, true, true, false);
        let n2 = node_id(2);
        let p1 = panel_id(1);
        let p2 = panel_id(2);
        let k = choose|k: Renumbering| #[trigger] renumbers(e1, k) && es == renumber(e1, k);
        lemma_ex_back(e1, k);
        assert(es.focus == (k.node)(e1.focus));
        assert((k.node)(n2) == n2);
        assert(es.nodes[n2] == renumber_node(e1.nodes[n2], k));
        assert(es.nodes[n2].kind->panels[0] == (k.panel)(p1));
        assert((k.panel)(p1) == p2);
        assert(es.info[p2].facts == e1.info[p1].facts);
    }
}

/// LT-54, in values: without the link, the example's link has no image.
proof fn lemma_ex_link(x: PanelFacts, y: PanelFacts, z: PanelFacts, n: PanelFacts)
    ensures
        !same_up_to_renumbering(
            ex_model(x, y, z, n, 3000, 7000, false, true, false),
            ex_model(x, y, z, n, 3000, 7000, false, false, false),
        ),
{
    let e1 = ex_model(x, y, z, n, 3000, 7000, false, true, false);
    let el = ex_model(x, y, z, n, 3000, 7000, false, false, false);
    if same_up_to_renumbering(e1, el) {
        lemma_ex_ids();
        lemma_ex_facts(x, y, z, n, 3000, 7000, false, true, false);
        lemma_ex_facts(x, y, z, n, 3000, 7000, false, false, false);
        let k = choose|k: Renumbering| #[trigger] renumbers(e1, k) && el == renumber(e1, k);
        lemma_ex_back(e1, k);
        let l1 = Link::Target { from: panel_id(3), to: node_id(2) };
        let l = renumber_link(l1, k);
        assert(renumber_link(l, turned(k)) == l1);
        assert(renumber(e1, k).links.contains(l));
        assert(!el.links.contains(l));
    }
}

/// LT-54, in values: with the history reordered, the group second in it is
/// in the left dock, but the example's second is in the centre.
proof fn lemma_ex_history(x: PanelFacts, y: PanelFacts, z: PanelFacts, n: PanelFacts)
    ensures
        !same_up_to_renumbering(
            ex_model(x, y, z, n, 3000, 7000, false, true, false),
            ex_model(x, y, z, n, 3000, 7000, false, true, true),
        ),
{
    hide(renumber);
    let e1 = ex_model(x, y, z, n, 3000, 7000, false, true, false);
    let eh = ex_model(x, y, z, n, 3000, 7000, false, true, true);
    if same_up_to_renumbering(e1, eh) {
        lemma_ex_ids();
        lemma_ex_facts(x, y, z, n, 3000, 7000, false, true, false);
        lemma_ex_facts(x, y, z, n, 3000, 7000, false, true, true);
        let n1 = node_id(1);
        let n3 = node_id(3);
        let k = choose|k: Renumbering| #[trigger] renumbers(e1, k) && eh == renumber(e1, k);
        lemma_ex_back(e1, k);
        assert(eh.mru[1] == (k.node)(e1.mru[1]));
        assert((k.node)(n1) == n3);
        assert(eh.nodes[n3] == renumber_node(e1.nodes[n1], k));
        assert(eh.nodes[n3].region != e1.nodes[n1].region);
    }
}

/// LT-54, in values: with the facts exchanged, the first group keeps its
/// place, and its panel's facts differ.
proof fn lemma_ex_swapped_facts(x: PanelFacts, y: PanelFacts, z: PanelFacts, n: PanelFacts)
    requires
        x != y,
    ensures
        !same_up_to_renumbering(
            ex_model(x, y, z, n, 3000, 7000, false, true, false),
            ex_model(y, x, z, n, 3000, 7000, false, true, false),
        ),
{
    hide(renumber);
    let e1 = ex_model(x, y, z, n, 3000, 7000, false, true, false);
    let ef = ex_model(y, x, z, n, 3000, 7000, false, true, false);
    if same_up_to_renumbering(e1, ef) {
        lemma_ex_ids();
        lemma_ex_facts(x, y, z, n, 3000, 7000, false, true, false);
        lemma_ex_facts(y, x, z, n, 3000, 7000, false, true, false);
        let n1 = node_id(1);
        let p0 = panel_id(0);
        let k = choose|k: Renumbering| #[trigger] renumbers(e1, k) && ef == renumber(e1, k);
        lemma_ex_back(e1, k);
        assert(ef.mru[1] == (k.node)(e1.mru[1]));
        assert((k.node)(n1) == n1);
        assert(ef.nodes[n1] == renumber_node(e1.nodes[n1], k));
        assert(ef.nodes[n1].kind->panels[0] == (k.panel)(p0));
        assert((k.panel)(p0) == p0);
        assert(ef.info[p0].facts == e1.info[p0].facts);
    }
}

/// LT-54, in values: each variant of the example is outside its
/// renumbering class.
proof fn lemma_ex_variants(x: PanelFacts, y: PanelFacts, z: PanelFacts, n: PanelFacts)
    requires
        x != y,
        y != z,
    ensures
        !same_up_to_renumbering(
            described(example(x, y, z, n, 3000, 7000, false, true, false)),
            described(example(x, y, z, n, 7000, 3000, false, true, false)),
        ),
        !same_up_to_renumbering(
            described(example(x, y, z, n, 3000, 7000, false, true, false)),
            described(example(x, y, z, n, 3000, 7000, true, true, false)),
        ),
        !same_up_to_renumbering(
            described(example(x, y, z, n, 3000, 7000, false, true, false)),
            described(example(x, y, z, n, 3000, 7000, false, false, false)),
        ),
        !same_up_to_renumbering(
            described(example(x, y, z, n, 3000, 7000, false, true, false)),
            described(example(x, y, z, n, 3000, 7000, false, true, true)),
        ),
        !same_up_to_renumbering(
            described(example(x, y, z, n, 3000, 7000, false, true, false)),
            described(example(y, x, z, n, 3000, 7000, false, true, false)),
        ),
{
    lemma_ex_weights(x, y, z, n);
    lemma_ex_tabs(x, y, z, n);
    lemma_ex_link(x, y, z, n);
    lemma_ex_history(x, y, z, n);
    lemma_ex_swapped_facts(x, y, z, n);
    reveal(ex_model);
}

} // verus!
