// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Renaming the nodes of an arrangement (LT-36). Layout undo restores an
//! earlier arrangement under new `NodeId`s, so that no ID the shell held
//! before the restore names a restored node. [`rename`] is the arrangement
//! with every `NodeId` replaced, and the lemmas here prove that a
//! well-formed arrangement stays well formed under any renaming that maps
//! different nodes to different IDs.
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::*;
use vstd::prelude::*;

verus! {

/// `f` renames the nodes of `e` apart: `inv` takes each new ID back to the
/// node it names, so no two nodes share a new ID.
pub open spec fn renames(
    e: LayoutModel,
    f: spec_fn(NodeId) -> NodeId,
    inv: spec_fn(NodeId) -> NodeId,
) -> bool {
    forall|n: NodeId| #[trigger] e.nodes.contains_key(n) ==> inv(f(n)) == n
}

/// A node's data with every `NodeId` in it renamed.
pub open spec fn rename_node(nd: NodeModel, f: spec_fn(NodeId) -> NodeId) -> NodeModel {
    NodeModel {
        parent: match nd.parent {
            Some(p) => Some(f(p)),
            None => None,
        },
        kind: match nd.kind {
            KindModel::Split { axis, children, weights } => KindModel::Split {
                axis,
                children: Seq::new(children.len(), |i: int| f(children[i])),
                weights,
            },
            KindModel::TabGroup { .. } => nd.kind,
        },
        ..nd
    }
}

/// A link with its target group renamed.
pub open spec fn rename_link(l: Link, f: spec_fn(NodeId) -> NodeId) -> Link {
    match l {
        Link::Target { from, to } => Link::Target { from, to: f(to) },
        Link::Filter { .. } => l,
    }
}

/// LT-36: arrangement `e` with every `NodeId` renamed by `f`. Panels keep
/// their IDs, facts and marks; the trees, the roots, the links, focus, zoom
/// and the focus history are the same up to the new node names.
pub open spec fn rename(
    e: LayoutModel,
    f: spec_fn(NodeId) -> NodeId,
    inv: spec_fn(NodeId) -> NodeId,
) -> LayoutModel {
    LayoutModel {
        nodes: IMap::new(
            |k: NodeId| e.nodes.contains_key(inv(k)) && f(inv(k)) == k,
            |k: NodeId| rename_node(e.nodes[inv(k)], f),
        ),
        roots: IMap::new(|r: Region| e.roots.contains_key(r), |r: Region| f(e.roots[r])),
        dock_size: e.dock_size,
        dock_visibility: e.dock_visibility,
        info: IMap::new(
            |p: PanelId| e.info.contains_key(p),
            |p: PanelId| PanelInfoModel { group: f(e.info[p].group), ..e.info[p] },
        ),
        links: ISet::new(
            |l: Link|
                e.links.contains(rename_link(l, inv)) && rename_link(rename_link(l, inv), f) == l,
        ),
        focus: f(e.focus),
        zoomed: match e.zoomed {
            Some(z) => Some(f(z)),
            None => None,
        },
        mru: Seq::new(e.mru.len(), |i: int| f(e.mru[i])),
    }
}

/// What the renamed arrangement holds for a node of the old one.
pub(crate) proof fn lemma_rename_node(
    e: LayoutModel,
    f: spec_fn(NodeId) -> NodeId,
    inv: spec_fn(NodeId) -> NodeId,
    n: NodeId,
)
    requires
        renames(e, f, inv),
        e.nodes.contains_key(n),
    ensures
        rename(e, f, inv).nodes.contains_key(f(n)),
        rename(e, f, inv).nodes[f(n)] == rename_node(e.nodes[n], f),
        rename(e, f, inv).is_group(f(n)) == e.is_group(n),
        rename(e, f, inv).is_split(f(n)) == e.is_split(n),
        rename(e, f, inv).is_collapsed(f(n)) == e.is_collapsed(n),
        e.is_group(n) ==> rename(e, f, inv).tabs(f(n)) == e.tabs(n),
{
}

/// A renaming keeps WF-1 to WF-7 and WF-14 for the trees.
proof fn lemma_rename_tree(
    e: LayoutModel,
    f: spec_fn(NodeId) -> NodeId,
    inv: spec_fn(NodeId) -> NodeId,
)
    requires
        e.core(),
        renames(e, f, inv),
    ensures
        rename(e, f, inv).tree_wf(),
{
    let m2 = rename(e, f, inv);
    e.lemma_roots();
    assert forall|r: Region| #[trigger] m2.roots.contains_key(r) implies m2.nodes.contains_key(
        m2.roots[r],
    ) && m2.nodes[m2.roots[r]].parent is None && m2.nodes[m2.roots[r]].region == r by {
        lemma_rename_node(e, f, inv, e.roots[r]);
    }
    assert forall|k: NodeId| #[trigger] m2.nodes.contains_key(k) implies m2.node_wf(k) by {
        let n = inv(k);
        e.lemma_node(n);
        lemma_rename_node(e, f, inv, n);
        let nd = e.nodes[n];
        match nd.parent {
            None => {},
            Some(p) => {
                lemma_rename_node(e, f, inv, p);
                let i = choose|i: int| 0 <= i < e.children(p).len() && e.children(p)[i] == n;
                assert(m2.children(f(p))[i] == f(n));
            },
        }
        match nd.kind {
            KindModel::Split { axis, children, weights } => {
                let c2 = m2.children(k);
                assert(c2.len() == children.len());
                assert forall|i: int| 0 <= i < c2.len() implies m2.nodes.contains_key(
                    #[trigger] c2[i],
                ) && m2.nodes[c2[i]].parent == Some(k) by {
                    e.lemma_child(n, i);
                    lemma_rename_node(e, f, inv, children[i]);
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
                lemma_rename_node(e, f, inv, children[i0]);
                assert(c2[i0] == f(children[i0]));
                assert(!m2.is_collapsed(c2[i0]));
            },
            KindModel::TabGroup { panels, active, collapsed } => {
                assert forall|i: int| 0 <= i < panels.len() implies m2.info.contains_key(
                    #[trigger] panels[i],
                ) && m2.info[panels[i]].group == k by {
                    e.lemma_tab(n, i);
                }
            },
        }
    }
    reveal(LayoutModel::tree_wf);
}

/// A renaming keeps WF-7, WF-10 and WF-12 for the panel records.
proof fn lemma_rename_panels(
    e: LayoutModel,
    f: spec_fn(NodeId) -> NodeId,
    inv: spec_fn(NodeId) -> NodeId,
)
    requires
        e.core(),
        renames(e, f, inv),
    ensures
        rename(e, f, inv).panels_core(),
        rename(e, f, inv).marks_unique(),
        e.marks_wf() ==> rename(e, f, inv).marks_wf(),
{
    let m2 = rename(e, f, inv);
    assert forall|p: PanelId| #[trigger] m2.info.contains_key(p) implies m2.panel_core(p) by {
        e.lemma_panel(p);
        lemma_rename_node(e, f, inv, e.info[p].group);
    }
    reveal(LayoutModel::panels_core);
    assert(m2.marks_unique()) by {
        reveal(LayoutModel::marks_unique);
        assert forall|p1: PanelId, p2: PanelId|
            #![trigger m2.info[p1], m2.info[p2]]
            m2.info.contains_key(p1) && m2.info.contains_key(p2) && m2.info[p1].opened_by is Some
                && m2.info[p1].opened_by == m2.info[p2].opened_by implies p1 == p2 by {
            assert(e.info[p1].opened_by == e.info[p2].opened_by);
        }
    }
    if e.marks_wf() {
        reveal(LayoutModel::marks_wf);
        assert forall|p: PanelId| #[trigger] m2.info.contains_key(p) implies m2.mark_ok(p) by {
            assert(e.mark_ok(p));
        }
    }
}

/// A renaming keeps WF-11 and WF-16 for the links.
proof fn lemma_rename_links(
    e: LayoutModel,
    f: spec_fn(NodeId) -> NodeId,
    inv: spec_fn(NodeId) -> NodeId,
)
    requires
        e.core(),
        e.links_wf(),
        renames(e, f, inv),
    ensures
        rename(e, f, inv).links_wf(),
        target_unique(rename(e, f, inv).links),
        filter_acyclic(rename(e, f, inv).links),
{
    let m2 = rename(e, f, inv);
    super::repair::lemma_links_ok(e);
    assert forall|l: Link| #[trigger] m2.links.contains(l) implies m2.link_ok(l) by {
        let l0 = rename_link(l, inv);
        assert(e.link_ok(l0));
        match l0 {
            Link::Target { from, to } => {
                e.lemma_panel(from);
                lemma_rename_node(e, f, inv, to);
                lemma_rename_node(e, f, inv, e.info[from].group);
                assert(inv(f(to)) == to);
                assert(inv(f(e.info[from].group)) == e.info[from].group);
            },
            Link::Filter { .. } => {},
        }
    }
    assert(m2.links_wf()) by {
        reveal(LayoutModel::links_wf);
    }
    assert(target_unique(m2.links)) by {
        reveal(target_unique);
        assert forall|p: PanelId, t1: NodeId, t2: NodeId|
            #![trigger m2.links.contains(Link::Target { from: p, to: t1 }), m2.links.contains(Link::Target { from: p, to: t2 })]
            m2.links.contains(Link::Target { from: p, to: t1 }) && m2.links.contains(
                Link::Target { from: p, to: t2 },
            ) implies t1 == t2 by {
            let a = rename_link(Link::Target { from: p, to: t1 }, inv);
            let b = rename_link(Link::Target { from: p, to: t2 }, inv);
            assert(e.links.contains(Link::Target { from: p, to: inv(t1) }));
            assert(e.links.contains(Link::Target { from: p, to: inv(t2) }));
            assert(inv(t1) == inv(t2));
            assert(rename_link(a, f) == Link::Target { from: p, to: t1 });
            assert(rename_link(b, f) == Link::Target { from: p, to: t2 });
        }
    }
    assert(filter_acyclic(m2.links)) by {
        reveal(filter_acyclic);
        assert forall|path: Seq<PanelId>| #[trigger]
            filter_path(m2.links, path) implies path.first() != path.last() by {
            assert forall|i: int|
                #![trigger path[i]]
                0 <= i < path.len() - 1 implies e.links.contains(
                Link::Filter { from: path[i], to: path[i + 1] },
            ) by {
                let x = Link::Filter { from: path[i], to: path[i + 1] };
                assert(m2.links.contains(x));
                assert(rename_link(x, inv) == x);
            }
            assert(filter_path(e.links, path));
        }
    }
}

/// A renaming keeps WF-8, WF-13 and WF-15: focus, zoom, the focus history
/// and the docks.
proof fn lemma_rename_focus(
    e: LayoutModel,
    f: spec_fn(NodeId) -> NodeId,
    inv: spec_fn(NodeId) -> NodeId,
)
    requires
        e.core(),
        e.focus_wf(),
        renames(e, f, inv),
    ensures
        rename(e, f, inv).focus_wf(),
        rename(e, f, inv).docks_wf(),
{
    let m2 = rename(e, f, inv);
    lemma_rename_node(e, f, inv, e.focus);
    assert forall|i: int| 0 <= i < m2.mru.len() implies m2.is_group(#[trigger] m2.mru[i]) by {
        assert(e.is_group(e.mru[i]));
        lemma_rename_node(e, f, inv, e.mru[i]);
    }
    assert forall|i: int, j: int|
        0 <= i < m2.mru.len() && 0 <= j < m2.mru.len() && i != j implies m2.mru[i] != m2.mru[j] by {
        assert(e.is_group(e.mru[i]));
        assert(e.is_group(e.mru[j]));
        assert(inv(f(e.mru[i])) == e.mru[i]);
        assert(inv(f(e.mru[j])) == e.mru[j]);
    }
}

/// LT-36: a well-formed arrangement stays well formed when its nodes are
/// renamed apart.
pub(crate) proof fn lemma_rename_wf(
    e: LayoutModel,
    f: spec_fn(NodeId) -> NodeId,
    inv: spec_fn(NodeId) -> NodeId,
)
    requires
        e.wf(),
        renames(e, f, inv),
    ensures
        rename(e, f, inv).wf(),
{
    lemma_rename_tree(e, f, inv);
    lemma_rename_panels(e, f, inv);
    lemma_rename_links(e, f, inv);
    lemma_rename_focus(e, f, inv);
}

/// A renaming keeps the panel set, and every panel's facts and mark
/// (LT-11, WF-9).
pub(crate) proof fn lemma_rename_panels_below(
    e: LayoutModel,
    f: spec_fn(NodeId) -> NodeId,
    inv: spec_fn(NodeId) -> NodeId,
    bound: nat,
)
    requires
        e.panels_below(bound),
    ensures
        rename(e, f, inv).panels_below(bound),
{
}

} // verus!
