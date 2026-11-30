// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The private edits of the arena that take a tab group out of its tree or
//! move groups within it: removal with promotion (LT-4), exchange of two
//! groups (LT-6) and rotation of a split's children.
//!
//! Removing a group whose parent split is left with one child promotes that
//! child into the split's place. Every node below the promoted child then
//! sits one step nearer the root, so their recorded depths are lowered by
//! one; `under` says which nodes those are.
use super::arena::Arena;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::pick::edge_leaf;
#[cfg(verus_only)]
use super::util::*;
use super::util::{get, index_of_node, vec_copy, vec_insert, vec_remove, vec_set};
#[cfg(verus_only)]
use super::*;
#[cfg(verus_only)]
use super::{MIN_WEIGHT, PanelId, Region, WEIGHT_TOTAL};
use super::{NodeId, Visibility};
use vstd::prelude::*;

verus! {

/// The ancestor of `n` at depth `lvl`, or `n` itself when it is no deeper.
pub open spec fn anc_at(m: LayoutModel, n: NodeId, lvl: nat) -> NodeId
    decreases m.nodes[n].depth,
{
    if m.nodes[n].depth > lvl && m.nodes[n].parent is Some
        && m.nodes[m.nodes[n].parent.unwrap()].depth < m.nodes[n].depth {
        anc_at(m, m.nodes[n].parent.unwrap(), lvl)
    } else {
        n
    }
}

/// `n` is `c` or a node below it.
pub open spec fn under(m: LayoutModel, c: NodeId, n: NodeId) -> bool {
    m.nodes[n].depth >= m.nodes[c].depth && anc_at(m, n, m.nodes[c].depth) == c
}

/// The index of the sibling that takes the weight of the child at `i`: the
/// one before it, or the one after it when it is first (LT-4).
pub open spec fn heir_index(i: int) -> int {
    if i > 0 {
        i - 1
    } else {
        1
    }
}

/// The sibling that takes the space of group `g` when `g` is removed: none
/// when `g` is its region's root.
pub open spec fn heir_of(m: LayoutModel, g: NodeId) -> Option<NodeId> {
    match m.nodes[g].parent {
        None => None,
        Some(s) => Some(m.children(s)[heir_index(m.children(s).index_of(g))]),
    }
}

/// A node with its collapsed flag cleared, if it is a tab group.
pub open spec fn expanded(k: KindModel) -> KindModel {
    match k {
        KindModel::TabGroup { panels, active, collapsed } => KindModel::TabGroup {
            panels,
            active,
            collapsed: false,
        },
        KindModel::Split { .. } => k,
    }
}

/// Node `n` after `c` is promoted into the place of its parent split `s`,
/// which is the child at `j` of its own parent, if it has one.
pub open spec fn promoted_node(
    m: LayoutModel,
    s: NodeId,
    c: NodeId,
    j: int,
    n: NodeId,
) -> NodeModel {
    let nd = m.nodes[n];
    let depth = if under(m, c, n) {
        (nd.depth - 1) as nat
    } else {
        nd.depth
    };
    if n == c {
        NodeModel { parent: m.nodes[s].parent, region: nd.region, depth, kind: expanded(nd.kind) }
    } else if m.nodes[s].parent == Some(n) {
        NodeModel {
            parent: nd.parent,
            region: nd.region,
            depth,
            kind: KindModel::Split {
                axis: nd.kind->axis,
                children: m.children(n).update(j, c),
                weights: m.weights(n),
            },
        }
    } else {
        NodeModel { parent: nd.parent, region: nd.region, depth, kind: nd.kind }
    }
}

/// What removing tab group `g` with its panels does (LT-4): `g` and its
/// panels' records are gone, every other tab group keeps its panels, active
/// tab and region, nothing outside `g`'s region changes, and a dock that
/// lost its only group has no tree and is hidden (LT-23). `heir` is the
/// sibling that took `g`'s space.
pub open spec fn removed_post(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    heir: Option<NodeId>,
) -> bool {
    let r = m.nodes[g].region;
    &&& !m2.nodes.contains_key(g)
    &&& m2.info == m.info.remove_keys(seq_set(m.tabs(g)))
    &&& groups_kept(m, m2, Some(g))
    &&& forall|n: NodeId| #[trigger]
        m2.nodes.contains_key(n) ==> m.nodes.contains_key(n) && m2.nodes[n].region
            == m.nodes[n].region && (m2.nodes[n].kind is TabGroup <==> m.nodes[n].kind is TabGroup)
    &&& same_outside(m, m2, r)
    &&& m2.dock_size == m.dock_size
    &&& m2.links == m.links
    &&& m2.focus == m.focus
    &&& m2.zoomed == m.zoomed
    &&& m2.mru == m.mru
    &&& heir == heir_of(m, g)
    &&& match heir {
        None => !m2.roots.contains_key(r) && m2.dock_visibility == m.dock_visibility.insert(
            r,
            Visibility::Hidden,
        ),
        Some(h) => m2.nodes.contains_key(h) && m2.nodes[h].region == r && m2.roots.contains_key(r)
            && m2.dock_visibility == m.dock_visibility,
    }
}

/// The nodes after tab groups `a` and `b` exchange their positions. The
/// weights and the collapsed flags stay with the positions (LT-6).
pub open spec fn swap_nodes(m: LayoutModel, a: NodeId, b: NodeId) -> IMap<NodeId, NodeModel> {
    let pa = m.nodes[a].parent.unwrap();
    let pb = m.nodes[b].parent.unwrap();
    let ia = m.children(pa).index_of(a);
    let ib = m.children(pb).index_of(b);
    let na = NodeModel {
        parent: Some(pb),
        region: m.nodes[a].region,
        depth: m.nodes[b].depth,
        kind: KindModel::TabGroup {
            panels: m.tabs(a),
            active: m.nodes[a].kind->active,
            collapsed: m.nodes[b].kind->collapsed,
        },
    };
    let nb = NodeModel {
        parent: Some(pa),
        region: m.nodes[b].region,
        depth: m.nodes[a].depth,
        kind: KindModel::TabGroup {
            panels: m.tabs(b),
            active: m.nodes[b].kind->active,
            collapsed: m.nodes[a].kind->collapsed,
        },
    };
    let base = m.nodes.insert(a, na).insert(b, nb);
    if pa == pb {
        base.insert(
            pa,
            NodeModel {
                kind: KindModel::Split {
                    axis: m.nodes[pa].kind->axis,
                    children: m.children(pa).update(ia, b).update(ib, a),
                    weights: m.weights(pa),
                },
                ..m.nodes[pa]
            },
        )
    } else {
        base.insert(
            pa,
            NodeModel {
                kind: KindModel::Split {
                    axis: m.nodes[pa].kind->axis,
                    children: m.children(pa).update(ia, b),
                    weights: m.weights(pa),
                },
                ..m.nodes[pa]
            },
        ).insert(
            pb,
            NodeModel {
                kind: KindModel::Split {
                    axis: m.nodes[pb].kind->axis,
                    children: m.children(pb).update(ib, a),
                    weights: m.weights(pb),
                },
                ..m.nodes[pb]
            },
        )
    }
}

/// A split's children rotated by one position: forward moves the last
/// child to the front, backward the first to the end.
pub open spec fn rotated(ch: Seq<NodeId>, forward: bool) -> Seq<NodeId> {
    if forward {
        ch.drop_last().insert(0, ch.last())
    } else {
        ch.remove(0).push(ch[0])
    }
}

/// The nodes after tab group `g`, the child at `i` of split `s`, is removed
/// and its weight given to the sibling at `heir_index(i)`, which is expanded
/// when `restore` holds.
pub open spec fn child_removed(m: LayoutModel, g: NodeId, s: NodeId, i: int, restore: bool) -> IMap<
    NodeId,
    NodeModel,
> {
    let ch = m.children(s);
    let ws = m.weights(s);
    let k = heir_index(i);
    let hid = ch[k];
    let base = m.nodes.remove(g).insert(
        s,
        NodeModel {
            kind: KindModel::Split {
                axis: m.nodes[s].kind->axis,
                children: ch.remove(i),
                weights: ws.update(k, (ws[k] + ws[i]) as u32).remove(i),
            },
            ..m.nodes[s]
        },
    );
    if restore {
        base.insert(hid, NodeModel { kind: expanded(m.nodes[hid].kind), ..m.nodes[hid] })
    } else {
        base
    }
}

/// Every child of split `s` other than the one at `i` is a collapsed tab
/// group. Removing the child at `i` then expands the sibling that takes its
/// weight, so that the split keeps a child that is not a collapsed group
/// (WF-14).
pub open spec fn rest_collapsed(m: LayoutModel, s: NodeId, i: int) -> bool {
    forall|x: int|
        0 <= x < m.children(s).len() && x != i ==> m.is_collapsed(#[trigger] m.children(s)[x])
}

/// The index of node `s` among its parent's children, or zero for a root.
pub open spec fn slot_of(m: LayoutModel, s: NodeId) -> int {
    match m.nodes[s].parent {
        Some(q) => m.children(q).index_of(s),
        None => 0,
    }
}

/// LT-4: the nodes after tab group `g` is removed.
///
/// A dock's only group goes alone. In a split that keeps two or more
/// children, the group's weight goes to the sibling before it, or to the
/// one after it when it was first ([`child_removed`]). A split left with one
/// child goes too, and that child takes its place in the split's parent, or
/// becomes the region's root; every node below it sits one step nearer the
/// root ([`promoted_node`]).
#[verifier::opaque]
pub open spec fn nodes_after_removal(m: LayoutModel, g: NodeId) -> IMap<NodeId, NodeModel> {
    match m.nodes[g].parent {
        None => m.nodes.remove(g),
        Some(s) => {
            let i = m.children(s).index_of(g);
            if m.children(s).len() >= 3 {
                child_removed(m, g, s, i, rest_collapsed(m, s, i))
            } else {
                IMap::new(
                    |n: NodeId| m.nodes.contains_key(n) && n != g && n != s,
                    |n: NodeId| promoted_node(m, s, m.children(s)[heir_index(i)], slot_of(m, s), n),
                )
            }
        },
    }
}

/// LT-18: where a target link that named tab group `g` points once `g` is
/// removed: the sibling that took `g`'s weight if that is a tab group, and
/// otherwise the tab group of that sibling's subtree at the edge nearest
/// `g` (its last when the sibling came before `g`, its first when after).
/// None when `g` was the last group of its region. It is judged in the
/// arrangement before the removal; [`lemma_heir_edge_kept`] shows that the
/// removal does not change it.
pub open spec fn heir_target(m: LayoutModel, g: NodeId) -> Option<NodeId> {
    match heir_of(m, g) {
        None => None,
        Some(h) => Some(
            edge_leaf(m.nodes, h, m.children(m.nodes[g].parent.unwrap()).index_of(g) > 0),
        ),
    }
}

/// The premises of [`lemma_remove_child`].
spec fn rc_pre(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    s: NodeId,
    i: int,
    restore: bool,
) -> bool {
    &&& m.core()
    &&& m.is_group(g)
    &&& m.nodes[g].parent == Some(s)
    &&& 0 <= i < m.children(s).len()
    &&& m.children(s)[i] == g
    &&& m.children(s).len() >= 3
    &&& (restore ==> m.is_collapsed(m.children(s)[heir_index(i)]))
    &&& (!restore ==> exists|x: int|
        0 <= x < m.children(s).len() && x != i && !m.is_collapsed(#[trigger] m.children(s)[x]))
    &&& m2.nodes == child_removed(m, g, s, i, restore)
    &&& m2.roots == m.roots
    &&& m2.info == m.info.remove_keys(seq_set(m.tabs(g)))
    &&& same_rest(m, m2)
}

/// The premises of [`lemma_promote`].
spec fn promote_pre(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    s: NodeId,
    c: NodeId,
    i: int,
    j: int,
) -> bool {
    &&& m.core()
    &&& m.is_group(g)
    &&& m.nodes[g].parent == Some(s)
    &&& m.children(s).len() == 2
    &&& 0 <= i < 2
    &&& m.children(s)[i] == g
    &&& c == m.children(s)[heir_index(i)]
    &&& (m.nodes[s].parent is Some ==> 0 <= j < m.children(m.nodes[s].parent.unwrap()).len()
        && m.children(m.nodes[s].parent.unwrap())[j] == s)
    &&& forall|n: NodeId| #[trigger]
        m2.nodes.contains_key(n) ==> m.nodes.contains_key(n) && n != g && n != s
    &&& forall|n: NodeId| #[trigger]
        m.nodes.contains_key(n) && n != g && n != s ==> m2.nodes.contains_key(n) && m2.nodes[n]
            == promoted_node(m, s, c, j, n)
    &&& m2.roots == (match m.nodes[s].parent {
        None => m.roots.insert(m.nodes[s].region, c),
        Some(_) => m.roots,
    })
    &&& m2.info == m.info.remove_keys(seq_set(m.tabs(g)))
    &&& same_rest(m, m2)
}

/// The premises of [`lemma_swap`].
spec fn swap_pre(m: LayoutModel, m2: LayoutModel, a: NodeId, b: NodeId) -> bool {
    &&& m.core()
    &&& m.is_group(a)
    &&& m.is_group(b)
    &&& a != b
    &&& m.nodes[a].region == m.nodes[b].region
    &&& m.nodes[a].parent is Some
    &&& m.nodes[b].parent is Some
    &&& m2 == (LayoutModel { nodes: swap_nodes(m, a, b), ..m })
}

impl Arena {
    /// The ancestor of `n` at depth `lvl`, or `n` when it is no deeper.
    fn ancestor_at(&self, n: NodeId, lvl: u8) -> (r: NodeId)
        requires
            self@.core(),
            self@.nodes.contains_key(n),
        ensures
            r == anc_at(self@, n, lvl as nat),
            self@.nodes.contains_key(r),
    {
        let mut cur = n;
        while self.depth(cur) > lvl
            invariant
                self@.core(),
                self@.nodes.contains_key(cur),
                anc_at(self@, cur, lvl as nat) == anc_at(self@, n, lvl as nat),
            decreases self@.nodes[cur].depth,
        {
            proof {
                self@.lemma_node(cur);
            }
            match self.parent(cur) {
                Some(p) => {
                    cur = p;
                },
                None => {
                    return cur;
                },
            }
        }
        cur
    }

    /// Every node that is `c` or below it.
    fn under_list(&self, c: NodeId) -> (r: Vec<NodeId>)
        requires
            self@.core(),
            self@.nodes.contains_key(c),
        ensures
            r@.no_duplicates(),
            forall|n: NodeId| #[trigger]
                r@.contains(n) <==> self@.nodes.contains_key(n) && under(self@, c, n),
    {
        let all = self.node_ids();
        let lvl = self.depth(c);
        let ghost m = self@;
        let ghost pred = |n: NodeId| under(m, c, n);
        let mut out: Vec<NodeId> = Vec::new();
        let mut k: usize = 0;
        while k < all.len()
            invariant
                k <= all@.len(),
                m == self@,
                m.core(),
                m.nodes.contains_key(c),
                lvl as nat == m.nodes[c].depth,
                pred == |n: NodeId| under(m, c, n),
                forall|n: NodeId| all@.contains(n) <==> m.nodes.contains_key(n),
                out@ == keep(all@.take(k as int), pred),
            decreases all@.len() - k,
        {
            let n = get(&all, k);
            proof {
                assert(all@.contains(all@[k as int]));
                lemma_keep_step(all@, pred, k as int);
            }
            let is_under = if self.depth(n) >= lvl {
                self.ancestor_at(n, lvl).same(c)
            } else {
                false
            };
            if is_under {
                out.push(n);
            }
            k += 1;
        }
        proof {
            assert(all@.take(all@.len() as int) =~= all@);
            lemma_keep_no_duplicates(all@, pred);
            assert forall|n: NodeId| #[trigger]
                out@.contains(n) <==> m.nodes.contains_key(n) && under(m, c, n) by {
                lemma_keep_contains(all@, pred, n);
            }
        }
        out
    }

    /// Removes tab group `g` and the records of its panels (LT-4). `g` is
    /// not the centre's only group. Returns the sibling that took `g`'s
    /// space and whether it came before `g`, or nothing when `g` was a
    /// dock's only group.
    ///
    /// The weight of `g` goes to the sibling before it, or to the one after
    /// it when it was first. A parent split left with one child is replaced
    /// by that child. If every group left beside `g` under its parent is
    /// collapsed, the sibling that took the weight is expanded, so the split
    /// keeps a child that is not a collapsed group (WF-14).
    pub(crate) fn remove_group(&mut self, g: NodeId) -> (r: Option<(NodeId, bool)>)
        requires
            old(self).repr_ok(),
            old(self)@.core(),
            old(self)@.is_group(g),
            old(self)@.nodes[g].parent is None ==> old(self)@.nodes[g].region !is Centre,
        ensures
            final(self).repr_ok(),
            final(self).aged(*old(self)),
            final(self)@.core(),
            removed_post(
                old(self)@,
                final(self)@,
                g,
                match r {
                    Some(walk) => Some(walk.0),
                    None => None,
                },
            ),
            r is Some ==> (r.unwrap().1 <==> old(self)@.children(
                old(self)@.nodes[g].parent.unwrap(),
            ).index_of(g) > 0),
            final(self)@.nodes == nodes_after_removal(old(self)@, g),
    {
        let ghost m = self@;
        let ghost a0 = *self;
        let region = self.region(g);
        let par = self.parent(g);
        // The nodes at or below the sibling that a promotion would move up,
        // read before anything changes.
        let unders: Vec<NodeId> = match par {
            Some(split_id) => {
                proof {
                    m.lemma_node(g);
                    m.lemma_node(split_id);
                }
                if self.child_count(split_id) == 2 {
                    let ch0 = self.children(split_id);
                    let c0 = if get(&ch0, 0).same(g) {
                        get(&ch0, 1)
                    } else {
                        get(&ch0, 0)
                    };
                    proof {
                        m.lemma_child(split_id, 0);
                        m.lemma_child(split_id, 1);
                    }
                    self.under_list(c0)
                } else {
                    Vec::new()
                }
            },
            None => Vec::new(),
        };
        let tabs = self.tabs(g);
        proof {
            m.lemma_node(g);
        }
        proof {
            assert(m.info.remove_keys(seq_set(tabs@.take(0))) =~= m.info);
        }
        let mut tab_at: usize = 0;
        while tab_at < tabs.len()
            invariant
                tab_at <= tabs@.len(),
                self.repr_ok(),
                self.dead() == a0.dead(),
                m.core(),
                m.is_group(g),
                tabs@ == m.tabs(g),
                tabs@.no_duplicates(),
                self@ == (LayoutModel {
                    info: m.info.remove_keys(seq_set(tabs@.take(tab_at as int))),
                    ..m
                }),
            decreases tabs@.len() - tab_at,
        {
            proof {
                m.lemma_tab(g, tab_at as int);
                lemma_push_contains(tabs@.take(tab_at as int), tabs@[tab_at as int]);
                assert(tabs@.take(tab_at as int + 1) =~= tabs@.take(tab_at as int).push(
                    tabs@[tab_at as int],
                ));
                if tabs@.take(tab_at as int).contains(tabs@[tab_at as int]) {
                    let walk = choose|walk: int|
                        0 <= walk < tabs@.take(tab_at as int).len() && tabs@.take(
                            tab_at as int,
                        )[walk] == tabs@[tab_at as int];
                    assert(tabs@[walk] == tabs@[tab_at as int]);
                }
            }
            self.table_remove(get(&tabs, tab_at));
            proof {
                assert(self@.info =~= m.info.remove_keys(seq_set(tabs@.take(tab_at as int + 1))));
            }
            tab_at += 1;
        }
        proof {
            assert(tabs@.take(tabs@.len() as int) =~= tabs@);
        }
        match par {
            None => {
                self.free_node(g);
                self.set_root(region, None);
                self.set_dock_visibility(region, Visibility::Hidden);
                proof {
                    lemma_remove_root(m, self@, g);
                    assert(self@.nodes == nodes_after_removal(m, g)) by {
                        reveal(nodes_after_removal);
                    }
                }
                None
            },
            Some(split_id) => {
                proof {
                    m.lemma_node(split_id);
                }
                let ch = self.children(split_id);
                let ws = self.weights(split_id);
                let i = if let Some(i) = index_of_node(&ch, g) {
                    i
                } else {
                    proof {
                        assert(false);
                    }
                    0
                };
                let k: usize = if i > 0 {
                    i - 1
                } else {
                    1
                };
                let heir = get(&ch, k);
                proof {
                    assert(ch@.index_of(g) == i as int);
                    m.lemma_child(split_id, k as int);
                    lemma_wsum_bound(ws@, i as int);
                    lemma_wsum_bound(ws@, k as int);
                }
                if ch.len() >= 3 {
                    let mut ch2 = vec_copy(&ch);
                    let _gone = vec_remove(&mut ch2, i);
                    let mut ws2 = vec_copy(&ws);
                    vec_set(&mut ws2, k, get(&ws, k) + get(&ws, i));
                    let _w = vec_remove(&mut ws2, i);
                    let mut any = false;
                    let mut walk: usize = 0;
                    proof {
                        lemma_remove_props(ch@, i as int);
                    }
                    while walk < ch2.len()
                        invariant
                            walk <= ch2@.len(),
                            (i as int) < ch@.len(),
                            ch2@ == ch@.remove(i as int),
                            self@.nodes == m.nodes,
                            any <==> exists|y: int|
                                0 <= y < walk && !m.is_collapsed(#[trigger] ch2@[y]),
                        decreases ch2@.len() - walk,
                    {
                        if !self.is_collapsed(get(&ch2, walk)) {
                            any = true;
                        }
                        walk += 1;
                    }
                    self.free_node(g);
                    self.set_children(split_id, ch2, ws2);
                    if !any {
                        proof {
                            let k2 = if k < i {
                                k as int
                            } else {
                                k as int - 1
                            };
                            assert(ch@.remove(i as int)[k2] == heir);
                            assert(m.is_collapsed(heir));
                        }
                        self.set_collapsed(heir, false);
                    }
                    proof {
                        if any {
                            let y = choose|y: int|
                                0 <= y < ch@.remove(i as int).len() && !m.is_collapsed(
                                    #[trigger] ch@.remove(i as int)[y],
                                );
                            let y2 = if y < i {
                                y
                            } else {
                                y + 1
                            };
                            assert(ch@[y2] == ch@.remove(i as int)[y]);
                        }
                        lemma_remove_child(m, self@, g, split_id, i as int, !any);
                        lemma_child_nodes(m, self@, g, split_id, i as int, any);
                    }
                } else {
                    let moved = heir;
                    let ghost m1 = self@;
                    let mut under_at: usize = 0;
                    while under_at < unders.len()
                        invariant
                            under_at <= unders@.len(),
                            self.repr_ok(),
                            self.dead() == a0.dead(),
                            m.core(),
                            m.nodes.contains_key(moved),
                            unders@.no_duplicates(),
                            forall|n: NodeId| #[trigger]
                                unders@.contains(n) <==> m.nodes.contains_key(n) && under(
                                    m,
                                    moved,
                                    n,
                                ),
                            m.nodes[moved].depth >= 1,
                            self@ == (LayoutModel { nodes: self@.nodes, ..m1 }),
                            forall|n: NodeId| #[trigger]
                                self@.nodes.contains_key(n) <==> m.nodes.contains_key(n),
                            forall|n: NodeId| #[trigger]
                                m.nodes.contains_key(n) ==> self@.nodes[n] == (if unders@.take(
                                    under_at as int,
                                ).contains(n) {
                                    NodeModel { depth: (m.nodes[n].depth - 1) as nat, ..m.nodes[n] }
                                } else {
                                    m.nodes[n]
                                }),
                        decreases unders@.len() - under_at,
                    {
                        let n = get(&unders, under_at);
                        proof {
                            assert(unders@.contains(unders@[under_at as int]));
                            lemma_push_contains(unders@.take(under_at as int), n);
                            assert(unders@.take(under_at as int + 1) =~= unders@.take(
                                under_at as int,
                            ).push(n));
                            if unders@.take(under_at as int).contains(n) {
                                let walk = choose|walk: int|
                                    0 <= walk < unders@.take(under_at as int).len() && unders@.take(
                                        under_at as int,
                                    )[walk] == n;
                                assert(unders@[walk] == unders@[under_at as int]);
                            }
                        }
                        let old_depth = self.depth(n);
                        self.set_depth(n, old_depth - 1);
                        under_at += 1;
                    }
                    proof {
                        assert(unders@.take(unders@.len() as int) =~= unders@);
                        m.lemma_node(moved);
                    }
                    let spar = self.parent(split_id);
                    let ghost j: int = 0;
                    if let Some(q) = spar {
                        proof {
                            m.lemma_node(q);
                        }
                        let mut qch = self.children(q);
                        let qws = self.weights(q);
                        let jj = if let Some(jj) = index_of_node(&qch, split_id) {
                            jj
                        } else {
                            proof {
                                assert(false);
                            }
                            0
                        };
                        proof {
                            j = jj as int;
                        }
                        vec_set(&mut qch, jj, moved);
                        self.set_children(q, qch, qws);
                        self.set_parent(moved, Some(q));
                    } else {
                        self.set_root(region, Some(moved));
                        self.set_parent(moved, None);
                    }
                    self.free_node(split_id);
                    self.free_node(g);
                    if self.is_collapsed(moved) {
                        self.set_collapsed(moved, false);
                    }
                    proof {
                        lemma_promote(m, self@, g, split_id, moved, i as int, j);
                        lemma_promote_nodes(m, self@, g, split_id, moved, i as int, j);
                    }
                }
                Some((heir, i > 0))
            },
        }
    }

    /// Exchanges the positions of tab groups `a` and `b`, which share a
    /// region and are not roots (LT-6).
    pub(crate) fn swap_groups(&mut self, a: NodeId, b: NodeId)
        requires
            old(self).repr_ok(),
            old(self)@.core(),
            old(self)@.is_group(a),
            old(self)@.is_group(b),
            a != b,
            old(self)@.nodes[a].region == old(self)@.nodes[b].region,
            old(self)@.nodes[a].parent is Some,
            old(self)@.nodes[b].parent is Some,
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.core(),
            final(self)@ == (LayoutModel { nodes: swap_nodes(old(self)@, a, b), ..old(self)@ }),
    {
        let ghost m = self@;
        proof {
            m.lemma_node(a);
            m.lemma_node(b);
        }
        let pa = match self.parent(a) {
            Some(p) => p,
            None => a,
        };
        let pb = match self.parent(b) {
            Some(p) => p,
            None => b,
        };
        proof {
            m.lemma_node(pa);
            m.lemma_node(pb);
        }
        let da = self.depth(a);
        let db = self.depth(b);
        let ca = self.is_collapsed(a);
        let cb = self.is_collapsed(b);
        let mut cha = self.children(pa);
        let wsa = self.weights(pa);
        let ia = if let Some(i) = index_of_node(&cha, a) {
            i
        } else {
            proof {
                assert(false);
            }
            0
        };
        let chb = self.children(pb);
        let ib = if let Some(i) = index_of_node(&chb, b) {
            i
        } else {
            proof {
                assert(false);
            }
            0
        };
        proof {
            assert(m.children(pa).index_of(a) == ia as int);
            assert(m.children(pb).index_of(b) == ib as int);
        }
        if pa.same(pb) {
            vec_set(&mut cha, ia, b);
            vec_set(&mut cha, ib, a);
            self.set_children(pa, cha, wsa);
        } else {
            let mut chb = chb;
            let wsb = self.weights(pb);
            vec_set(&mut cha, ia, b);
            vec_set(&mut chb, ib, a);
            self.set_children(pa, cha, wsa);
            self.set_children(pb, chb, wsb);
        }
        self.set_place(a, Some(pb), db);
        self.set_collapsed(a, cb);
        self.set_place(b, Some(pa), da);
        self.set_collapsed(b, ca);
        proof {
            assert(self@.nodes =~= swap_nodes(m, a, b));
            lemma_swap(m, self@, a, b);
        }
    }

    /// Rotates the children of split `s` by one position; the weights stay
    /// with the positions.
    pub(crate) fn rotate_split(&mut self, s: NodeId, forward: bool)
        requires
            old(self).repr_ok(),
            old(self)@.core(),
            old(self)@.is_split(s),
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.core(),
            final(self)@ == (LayoutModel {
                nodes: old(self)@.nodes.insert(
                    s,
                    NodeModel {
                        kind: KindModel::Split {
                            axis: old(self)@.nodes[s].kind->axis,
                            children: rotated(old(self)@.children(s), forward),
                            weights: old(self)@.weights(s),
                        },
                        ..old(self)@.nodes[s]
                    },
                ),
                ..old(self)@
            }),
    {
        let ghost m = self@;
        proof {
            m.lemma_node(s);
        }
        let mut ch = self.children(s);
        let ws = self.weights(s);
        if forward {
            if let Some(last) = ch.pop() {
                vec_insert(&mut ch, 0, last);
            }
        } else {
            let first = vec_remove(&mut ch, 0);
            ch.push(first);
        }
        proof {
            assert(ch@ =~= rotated(m.children(s), forward));
        }
        self.set_children(s, ch, ws);
        proof {
            lemma_rotate(m, self@, s, forward);
        }
    }
}

/// Removing a dock's only tab group, with its panels, keeps the core and
/// leaves the dock without a tree and hidden (LT-23).
proof fn lemma_remove_root(m: LayoutModel, m2: LayoutModel, g: NodeId)
    requires
        m.core(),
        m.is_group(g),
        m.nodes[g].parent is None,
        m.nodes[g].region !is Centre,
        m2 == (LayoutModel {
            nodes: m.nodes.remove(g),
            roots: m.roots.remove(m.nodes[g].region),
            info: m.info.remove_keys(seq_set(m.tabs(g))),
            dock_visibility: m.dock_visibility.insert(m.nodes[g].region, Visibility::Hidden),
            ..m
        }),
    ensures
        m2.core(),
        removed_post(m, m2, g, None),
{
    m.lemma_roots();
    let d = m.nodes[g].region;
    m.lemma_node(g);
    assert forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) implies m2.node_wf(n) by {
        m.lemma_node(n);
        if m.nodes[n].kind is Split {
            let c = m.children(n);
            let i0 = choose|x: int| 0 <= x < c.len() && !m.is_collapsed(#[trigger] c[x]);
            assert(!m2.is_collapsed(c[i0]));
            assert forall|x: int| 0 <= x < c.len() implies m2.nodes.contains_key(#[trigger] c[x])
                && m2.nodes[c[x]].parent == Some(n) by {
                assert(c[x] != g);
            }
        } else {
            let t = m.tabs(n);
            assert forall|x: int| 0 <= x < t.len() implies m2.info.contains_key(#[trigger] t[x])
                && m2.info[t[x]].group == n by {
                assert(m.info[t[x]].group == n);
                if m.tabs(g).contains(t[x]) {
                    let y = choose|y: int| 0 <= y < m.tabs(g).len() && m.tabs(g)[y] == t[x];
                    assert(m.info[m.tabs(g)[y]].group == g);
                }
            }
        }
    }
    assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies m2.panel_core(q) by {
        m.lemma_panel(q);
    }
    assert forall|r: Region| #[trigger] m2.roots.contains_key(r) implies m2.nodes.contains_key(
        m2.roots[r],
    ) && m2.nodes[m2.roots[r]].parent is None && m2.nodes[m2.roots[r]].region == r by {}
    assert(groups_kept(m, m2, Some(g)));
    assert(same_outside(m, m2, d));
    lemma_core_intro(m, m2);
}

/// [`lemma_remove_child`] for the split that lost the child.
proof fn lemma_rc_split(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    s: NodeId,
    i: int,
    restore: bool,
)
    requires
        rc_pre(m, m2, g, s, i, restore),
    ensures
        m2.node_wf(s),
{
    let ch = m.children(s);
    let ws = m.weights(s);
    let k = heir_index(i);
    let hid = ch[k];
    let ws1 = ws.update(k, (ws[k] + ws[i]) as u32);
    let ch2 = ch.remove(i);
    let ws2 = ws1.remove(i);
    m.lemma_node(g);
    m.lemma_node(s);
    m.lemma_child(s, k);
    lemma_remove_props(ch, i);
    lemma_remove_props(ws1, i);
    lemma_wsum_bound(ws, i);
    lemma_wsum_bound(ws, k);
    lemma_wsum_update(ws, k, (ws[k] + ws[i]) as u32);
    lemma_wsum_remove(ws1, i);
    let k2 = if k < i {
        k
    } else {
        k - 1
    };
    assert(ch2[k2] == hid);
    assert forall|x: int| 0 <= x < ch2.len() implies m2.nodes.contains_key(#[trigger] ch2[x])
        && m2.nodes[ch2[x]].parent == Some(s) by {
        let x2 = if x < i {
            x
        } else {
            x + 1
        };
        assert(ch2[x] == ch[x2]);
    }
    assert forall|x: int| 0 <= x < ws2.len() implies #[trigger] ws2[x] >= MIN_WEIGHT by {
        let x2 = if x < i {
            x
        } else {
            x + 1
        };
        assert(ws2[x] == ws1[x2]);
    }
    if restore {
        assert(!m2.is_collapsed(ch2[k2]));
    } else {
        let x = choose|x: int| 0 <= x < ch.len() && x != i && !m.is_collapsed(#[trigger] ch[x]);
        let x2 = if x < i {
            x
        } else {
            x - 1
        };
        assert(ch2[x2] == ch[x]);
        assert(!m2.is_collapsed(ch2[x2]));
    }
    if m.nodes[s].parent is Some {
        let ps = m.nodes[s].parent.unwrap();
        m.lemma_node(ps);
    }
}

/// [`lemma_remove_child`] for every other node.
proof fn lemma_rc_other(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    s: NodeId,
    i: int,
    restore: bool,
    n: NodeId,
)
    requires
        rc_pre(m, m2, g, s, i, restore),
        m2.nodes.contains_key(n),
        n != s,
    ensures
        m2.node_wf(n),
{
    let ch = m.children(s);
    let k = heir_index(i);
    let ch2 = ch.remove(i);
    m.lemma_roots();
    m.lemma_node(g);
    m.lemma_node(s);
    m.lemma_child(s, k);
    m.lemma_node(n);
    lemma_remove_props(ch, i);
    if m.nodes[n].parent == Some(s) {
        let x = choose|x: int| 0 <= x < ch.len() && ch[x] == n;
        assert(ch2.contains(ch[x]));
    }
    if m.nodes[n].kind is Split {
        let c = m.children(n);
        let i0 = choose|x: int| 0 <= x < c.len() && !m.is_collapsed(#[trigger] c[x]);
        assert(c[i0] != g);
        assert(!m2.is_collapsed(c[i0]));
        assert forall|x: int| 0 <= x < c.len() implies m2.nodes.contains_key(#[trigger] c[x])
            && m2.nodes[c[x]].parent == Some(n) by {
            assert(c[x] != g);
        }
    } else {
        let t = m.tabs(n);
        assert forall|x: int| 0 <= x < t.len() implies m2.info.contains_key(#[trigger] t[x])
            && m2.info[t[x]].group == n by {
            assert(m.info[t[x]].group == n);
            if m.tabs(g).contains(t[x]) {
                let y = choose|y: int| 0 <= y < m.tabs(g).len() && m.tabs(g)[y] == t[x];
                assert(m.info[m.tabs(g)[y]].group == g);
            }
        }
    }
}

/// [`lemma_remove_child`]'s account of what changed.
proof fn lemma_rc_post(m: LayoutModel, m2: LayoutModel, g: NodeId, s: NodeId, i: int, restore: bool)
    requires
        rc_pre(m, m2, g, s, i, restore),
    ensures
        removed_post(m, m2, g, Some(m.children(s)[heir_index(i)])),
{
    let ch = m.children(s);
    let k = heir_index(i);
    m.lemma_roots();
    m.lemma_node(g);
    m.lemma_node(s);
    m.lemma_child(s, k);
    m.lemma_region_root(g);
    assert(ch.index_of(g) == i);
    assert(groups_kept(m, m2, Some(g)));
    assert(same_outside(m, m2, m.nodes[g].region));
}

/// Removing a tab group from a split that keeps two or more children, and
/// giving its weight to the sibling before it (or after it, when it was
/// first), keeps the core. With `restore`, that sibling is a collapsed
/// group and is expanded.
proof fn lemma_remove_child(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    s: NodeId,
    i: int,
    restore: bool,
)
    requires
        rc_pre(m, m2, g, s, i, restore),
    ensures
        m2.core(),
        removed_post(m, m2, g, Some(m.children(s)[heir_index(i)])),
{
    m.lemma_roots();
    m.lemma_node(g);
    m.lemma_node(s);
    assert forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) implies m2.node_wf(n) by {
        if n == s {
            lemma_rc_split(m, m2, g, s, i, restore);
        } else {
            lemma_rc_other(m, m2, g, s, i, restore, n);
        }
    }
    assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies m2.panel_core(q) by {
        m.lemma_panel(q);
        m.lemma_child(s, heir_index(i));
    }
    lemma_rc_post(m, m2, g, s, i, restore);
    lemma_core_intro(m, m2);
}

/// One step up from a node deeper than `lvl` does not change its ancestor
/// at `lvl`.
proof fn lemma_anc_step(m: LayoutModel, n: NodeId, lvl: nat)
    requires
        m.core(),
        m.nodes.contains_key(n),
        m.nodes[n].depth > lvl,
    ensures
        m.nodes[n].parent is Some,
        anc_at(m, n, lvl) == anc_at(m, m.nodes[n].parent.unwrap(), lvl),
        m.nodes[m.nodes[n].parent.unwrap()].depth + 1 == m.nodes[n].depth,
{
    m.lemma_node(n);
}

/// Whether a node is below `c`, from whether its parent is.
proof fn lemma_under_step(m: LayoutModel, c: NodeId, n: NodeId)
    requires
        m.core(),
        m.nodes.contains_key(n),
        m.nodes.contains_key(c),
    ensures
        m.nodes[n].depth < m.nodes[c].depth ==> !under(m, c, n),
        m.nodes[n].depth == m.nodes[c].depth ==> (under(m, c, n) <==> n == c),
        m.nodes[n].depth > m.nodes[c].depth ==> m.nodes[n].parent is Some && (under(m, c, n)
            <==> under(m, c, m.nodes[n].parent.unwrap())),
{
    m.lemma_node(n);
    if m.nodes[n].depth > m.nodes[c].depth {
        lemma_anc_step(m, n, m.nodes[c].depth);
    }
}

/// The facts about `g`, `s` and `c` that the cases of [`lemma_promote`]
/// share: `s` has just those two children, and `c` is one step below `s`.
proof fn lemma_promote_facts(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    s: NodeId,
    c: NodeId,
    i: int,
    j: int,
)
    requires
        promote_pre(m, m2, g, s, c, i, j),
    ensures
        m.is_split(s),
        m.nodes.contains_key(c),
        c != g,
        c != s,
        m.nodes[c].parent == Some(s),
        m.nodes[c].region == m.nodes[s].region,
        m.nodes[g].region == m.nodes[s].region,
        m.nodes[c].depth == m.nodes[s].depth + 1,
        m.children(s).index_of(g) == i,
        under(m, c, c),
        !under(m, c, s),
        !under(m, c, g),
        forall|n: NodeId| #[trigger]
            m.nodes.contains_key(n) && m.nodes[n].parent == Some(s) ==> n == g || n == c,
        m.nodes[s].parent is Some ==> {
            let q = m.nodes[s].parent.unwrap();
            &&& m.is_split(q)
            &&& q != g && q != s && q != c
            &&& !under(m, c, q)
            &&& m.nodes[q].depth + 1 == m.nodes[s].depth
            &&& m.nodes[q].region == m.nodes[s].region
            &&& !m.children(q).contains(c)
            &&& m.children(q).update(j, c).no_duplicates()
        },
{
    let ch = m.children(s);
    m.lemma_node(g);
    m.lemma_node(s);
    assert(heir_index(i) == 1 - i);
    m.lemma_child(s, 1 - i);
    assert(ch.index_of(g) == i);
    lemma_under_step(m, c, c);
    lemma_under_step(m, c, s);
    lemma_under_step(m, c, g);
    assert forall|n: NodeId| #[trigger]
        m.nodes.contains_key(n) && m.nodes[n].parent == Some(s) implies n == g || n == c by {
        m.lemma_node(n);
        let x = choose|x: int| 0 <= x < ch.len() && ch[x] == n;
        assert(x == 0 || x == 1);
    }
    if m.nodes[s].parent is Some {
        let q = m.nodes[s].parent.unwrap();
        m.lemma_node(q);
        lemma_update_props(m.children(q), j, c);
        lemma_under_step(m, c, q);
        assert(!m.children(q).contains(c)) by {
            if m.children(q).contains(c) {
                let x = choose|x: int| 0 <= x < m.children(q).len() && m.children(q)[x] == c;
                assert(m.nodes[m.children(q)[x]].parent == Some(q));
            }
        }
    }
}

/// [`lemma_promote`] for one node: its parent side.
proof fn lemma_promote_parent(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    s: NodeId,
    c: NodeId,
    i: int,
    j: int,
    n: NodeId,
)
    requires
        promote_pre(m, m2, g, s, c, i, j),
        m2.nodes.contains_key(n),
    ensures
        m2.nodes[n].depth <= super::MAX_DEPTH,
        match m2.nodes[n].parent {
            None => m2.roots.contains_key(m2.nodes[n].region) && m2.roots[m2.nodes[n].region] == n
                && m2.nodes[n].depth == 0,
            Some(p) => {
                &&& m2.is_split(p)
                &&& m2.children(p).contains(n)
                &&& m2.nodes[p].region == m2.nodes[n].region
                &&& m2.nodes[n].depth == m2.nodes[p].depth + 1
            },
        },
{
    let spar = m.nodes[s].parent;
    lemma_promote_facts(m, m2, g, s, c, i, j);
    m.lemma_roots();
    m.lemma_node(n);
    m.lemma_node(s);
    lemma_under_step(m, c, n);
    let nd = m.nodes[n];
    assert(m2.nodes[n] == promoted_node(m, s, c, j, n));
    if n == c {
        if spar is Some {
            let q = spar.unwrap();
            assert(m2.nodes[q] == promoted_node(m, s, c, j, q));
            assert(m.children(q).update(j, c)[j] == c);
        }
    } else {
        if nd.parent is Some {
            let pn = nd.parent.unwrap();
            m.lemma_node(pn);
            assert(pn != s);
            assert(pn != g);
            assert(m2.nodes[pn] == promoted_node(m, s, c, j, pn));
            lemma_under_step(m, c, pn);
            let x = choose|x: int| 0 <= x < m.children(pn).len() && m.children(pn)[x] == n;
            if spar == Some(pn) {
                assert(x != j);
                assert(m.children(pn).update(j, c)[x] == n);
            } else {
                assert(m2.children(pn)[x] == n);
            }
        }
    }
}

/// [`lemma_promote`] for one node: its children or its panels.
proof fn lemma_promote_kind(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    s: NodeId,
    c: NodeId,
    i: int,
    j: int,
    n: NodeId,
)
    requires
        promote_pre(m, m2, g, s, c, i, j),
        m2.nodes.contains_key(n),
        m2.nodes[n].depth <= super::MAX_DEPTH,
        match m2.nodes[n].parent {
            None => m2.roots.contains_key(m2.nodes[n].region) && m2.roots[m2.nodes[n].region] == n
                && m2.nodes[n].depth == 0,
            Some(p) => {
                &&& m2.is_split(p)
                &&& m2.children(p).contains(n)
                &&& m2.nodes[p].region == m2.nodes[n].region
                &&& m2.nodes[n].depth == m2.nodes[p].depth + 1
            },
        },
    ensures
        m2.node_wf(n),
{
    let spar = m.nodes[s].parent;
    lemma_promote_facts(m, m2, g, s, c, i, j);
    m.lemma_node(n);
    let nd = m.nodes[n];
    assert(m2.nodes[n] == promoted_node(m, s, c, j, n));
    if nd.kind is Split {
        let cs = m.children(n);
        if spar == Some(n) {
            let c2 = cs.update(j, c);
            assert forall|x: int| 0 <= x < c2.len() implies m2.nodes.contains_key(#[trigger] c2[x])
                && m2.nodes[c2[x]].parent == Some(n) by {
                if x != j {
                    assert(c2[x] == cs[x]);
                    assert(m.nodes[cs[x]].parent == Some(n));
                    assert(cs[x] != s);
                    assert(cs[x] != g);
                    assert(cs[x] != c);
                    assert(m2.nodes[cs[x]] == promoted_node(m, s, c, j, cs[x]));
                } else {
                    assert(m2.nodes[c] == promoted_node(m, s, c, j, c));
                }
            }
            let i0 = choose|x: int| 0 <= x < cs.len() && !m.is_collapsed(#[trigger] cs[x]);
            if i0 == j {
                assert(m2.nodes[c] == promoted_node(m, s, c, j, c));
                assert(!m2.is_collapsed(c2[j]));
            } else {
                assert(c2[i0] == cs[i0]);
                assert(cs[i0] != c);
                assert(m.nodes[cs[i0]].parent == Some(n));
                assert(m2.nodes[cs[i0]] == promoted_node(m, s, c, j, cs[i0]));
                assert(!m2.is_collapsed(c2[i0]));
            }
        } else {
            assert forall|x: int| 0 <= x < cs.len() implies m2.nodes.contains_key(#[trigger] cs[x])
                && m2.nodes[cs[x]].parent == Some(n) by {
                assert(m.nodes[cs[x]].parent == Some(n));
                assert(cs[x] != s);
                assert(cs[x] != g);
                assert(cs[x] != c);
                assert(m2.nodes[cs[x]] == promoted_node(m, s, c, j, cs[x]));
            }
            let i0 = choose|x: int| 0 <= x < cs.len() && !m.is_collapsed(#[trigger] cs[x]);
            assert(m.nodes[cs[i0]].parent == Some(n));
            assert(cs[i0] != c);
            assert(m2.nodes[cs[i0]] == promoted_node(m, s, c, j, cs[i0]));
            assert(!m2.is_collapsed(cs[i0]));
        }
    } else {
        let t = m.tabs(n);
        assert forall|x: int| 0 <= x < t.len() implies m2.info.contains_key(#[trigger] t[x])
            && m2.info[t[x]].group == n by {
            assert(m.info[t[x]].group == n);
            if m.tabs(g).contains(t[x]) {
                let y = choose|y: int| 0 <= y < m.tabs(g).len() && m.tabs(g)[y] == t[x];
                m.lemma_tab(g, y);
            }
        }
    }
}

/// [`lemma_promote`]'s account of what changed.
proof fn lemma_promote_post(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    s: NodeId,
    c: NodeId,
    i: int,
    j: int,
)
    requires
        promote_pre(m, m2, g, s, c, i, j),
    ensures
        removed_post(m, m2, g, Some(c)),
{
    lemma_promote_facts(m, m2, g, s, c, i, j);
    m.lemma_roots();
    m.lemma_node(g);
    m.lemma_region_root(g);
    assert(m2.nodes[c] == promoted_node(m, s, c, j, c));
    assert forall|h: NodeId| #[trigger] m.is_group(h) && Some(h) != Some(g) implies m2.is_group(h)
        && m2.tabs(h) == m.tabs(h) && m2.nodes[h].kind->active == m.nodes[h].kind->active
        && m2.nodes[h].region == m.nodes[h].region by {
        assert(m2.nodes[h] == promoted_node(m, s, c, j, h));
    }
    assert forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) implies m.nodes.contains_key(n)
        && m2.nodes[n].region == m.nodes[n].region && (m2.nodes[n].kind is TabGroup
        <==> m.nodes[n].kind is TabGroup) by {
        assert(m2.nodes[n] == promoted_node(m, s, c, j, n));
    }
    assert forall|n: NodeId| #[trigger]
        m.nodes.contains_key(n) && m.nodes[n].region
            != m.nodes[g].region implies m2.nodes.contains_key(n) && m2.nodes[n] == m.nodes[n] by {
        m.lemma_node(n);
        if under(m, c, n) {
            lemma_region_differs(m, c, n);
        }
        assert(m2.nodes[n] == promoted_node(m, s, c, j, n));
    }
    assert(same_outside(m, m2, m.nodes[g].region));
}

/// Removing a tab group whose parent split is left with one child, and
/// putting that child in the split's place one step nearer the root, keeps
/// the core (LT-4's promotion).
proof fn lemma_promote(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    s: NodeId,
    c: NodeId,
    i: int,
    j: int,
)
    requires
        promote_pre(m, m2, g, s, c, i, j),
    ensures
        m2.core(),
        removed_post(m, m2, g, Some(c)),
{
    lemma_promote_facts(m, m2, g, s, c, i, j);
    m.lemma_roots();
    let spar = m.nodes[s].parent;
    assert forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) implies m2.node_wf(n) by {
        lemma_promote_parent(m, m2, g, s, c, i, j, n);
        lemma_promote_kind(m, m2, g, s, c, i, j, n);
    }
    assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies m2.panel_core(q) by {
        m.lemma_panel(q);
        let gq = m.info[q].group;
        assert(gq != g) by {
            if gq == g {
                assert(m.tabs(g).contains(q));
            }
        }
        assert(m2.nodes[gq] == promoted_node(m, s, c, j, gq));
    }
    assert(m2.nodes[c] == promoted_node(m, s, c, j, c));
    assert forall|r: Region| #[trigger] m2.roots.contains_key(r) implies m2.nodes.contains_key(
        m2.roots[r],
    ) && m2.nodes[m2.roots[r]].parent is None && m2.nodes[m2.roots[r]].region == r by {
        if spar is None && r == m.nodes[s].region {
        } else {
            let rt = m.roots[r];
            assert(m.nodes.contains_key(rt));
            m.lemma_node(rt);
            assert(rt != g);
            assert(rt != c);
            assert(m2.nodes[rt] == promoted_node(m, s, c, j, rt));
        }
    }
    lemma_promote_post(m, m2, g, s, c, i, j);
    lemma_core_intro(m, m2);
}

/// A node below `c` is in `c`'s region.
proof fn lemma_region_differs(m: LayoutModel, c: NodeId, n: NodeId)
    requires
        m.core(),
        m.nodes.contains_key(n),
        m.nodes.contains_key(c),
        under(m, c, n),
    ensures
        m.nodes[n].region == m.nodes[c].region,
    decreases m.nodes[n].depth,
{
    lemma_under_step(m, c, n);
    m.lemma_node(n);
    if m.nodes[n].depth > m.nodes[c].depth {
        lemma_region_differs(m, c, m.nodes[n].parent.unwrap());
    }
}

/// Exchanging two elements of a duplicate-free sequence keeps it
/// duplicate-free, with the same elements.
proof fn lemma_swap_seq(s: Seq<NodeId>, i: int, j: int)
    requires
        s.no_duplicates(),
        0 <= i < s.len(),
        0 <= j < s.len(),
    ensures
        s.update(i, s[j]).update(j, s[i]).no_duplicates(),
        forall|x: NodeId| #[trigger]
            s.update(i, s[j]).update(j, s[i]).contains(x) <==> s.contains(x),
{
    let t = s.update(i, s[j]).update(j, s[i]);
    assert forall|x: NodeId| #[trigger] t.contains(x) <==> s.contains(x) by {
        if t.contains(x) {
            let k = choose|k: int| 0 <= k < t.len() && t[k] == x;
            if k == i {
                assert(s[j] == x);
            } else if k == j {
                assert(s[i] == x);
            } else {
                assert(s[k] == x);
            }
        }
        if s.contains(x) {
            let k = choose|k: int| 0 <= k < s.len() && s[k] == x;
            if k == i {
                assert(t[j] == x);
            } else if k == j {
                assert(t[i] == x);
            } else {
                assert(t[k] == x);
            }
        }
    }
}

/// What the two parents list after the exchange: at every position the
/// child that was there, except that `a` and `b` have changed places.
proof fn lemma_swap_children(m: LayoutModel, m2: LayoutModel, a: NodeId, b: NodeId)
    requires
        swap_pre(m, m2, a, b),
    ensures
        ({
            let pa = m.nodes[a].parent.unwrap();
            let pb = m.nodes[b].parent.unwrap();
            let ia = m.children(pa).index_of(a);
            let ib = m.children(pb).index_of(b);
            &&& m.is_split(pa) && m.is_split(pb)
            &&& 0 <= ia < m.children(pa).len() && m.children(pa)[ia] == a
            &&& 0 <= ib < m.children(pb).len() && m.children(pb)[ib] == b
            &&& m2.is_split(pa) && m2.is_split(pb)
            &&& m2.children(pa).len() == m.children(pa).len()
            &&& m2.children(pb).len() == m.children(pb).len()
            &&& m2.children(pa).no_duplicates() && m2.children(pb).no_duplicates()
            &&& m2.children(pa)[ia] == b && m2.children(pb)[ib] == a
            &&& forall|x: int|
                0 <= x < m.children(pa).len() && m.children(pa)[x] != a && m.children(pa)[x] != b
                    ==> #[trigger] m2.children(pa)[x] == m.children(pa)[x]
            &&& forall|x: int|
                0 <= x < m.children(pb).len() && m.children(pb)[x] != a && m.children(pb)[x] != b
                    ==> #[trigger] m2.children(pb)[x] == m.children(pb)[x]
            &&& m2.weights(pa) == m.weights(pa) && m2.weights(pb) == m.weights(pb)
            &&& m2.nodes[pa].parent == m.nodes[pa].parent && m2.nodes[pb].parent
                == m.nodes[pb].parent
            &&& m2.nodes[pa].depth == m.nodes[pa].depth && m2.nodes[pb].depth == m.nodes[pb].depth
            &&& m2.nodes[pa].region == m.nodes[pa].region && m2.nodes[pb].region
                == m.nodes[pb].region
        }),
{
    let pa = m.nodes[a].parent.unwrap();
    let pb = m.nodes[b].parent.unwrap();
    m.lemma_node(a);
    m.lemma_node(b);
    m.lemma_node(pa);
    m.lemma_node(pb);
    let cha = m.children(pa);
    let chb = m.children(pb);
    let ia = cha.index_of(a);
    let ib = chb.index_of(b);
    assert(0 <= ia < cha.len() && cha[ia] == a);
    assert(0 <= ib < chb.len() && chb[ib] == b);
    if pa == pb {
        lemma_swap_seq(cha, ia, ib);
    } else {
        lemma_update_props(cha, ia, b);
        lemma_update_props(chb, ib, a);
        assert(!cha.contains(b)) by {
            if cha.contains(b) {
                let x = choose|x: int| 0 <= x < cha.len() && cha[x] == b;
                assert(m.nodes[cha[x]].parent == Some(pa));
            }
        }
        assert(!chb.contains(a)) by {
            if chb.contains(a) {
                let x = choose|x: int| 0 <= x < chb.len() && chb[x] == a;
                assert(m.nodes[chb[x]].parent == Some(pb));
            }
        }
    }
}

/// [`lemma_swap`] for one node.
proof fn lemma_swap_node(m: LayoutModel, m2: LayoutModel, a: NodeId, b: NodeId, n: NodeId)
    requires
        swap_pre(m, m2, a, b),
        m2.nodes.contains_key(n),
    ensures
        m2.node_wf(n),
{
    let pa = m.nodes[a].parent.unwrap();
    let pb = m.nodes[b].parent.unwrap();
    let ia = m.children(pa).index_of(a);
    let ib = m.children(pb).index_of(b);
    lemma_swap_children(m, m2, a, b);
    m.lemma_roots();
    m.lemma_node(a);
    m.lemma_node(b);
    m.lemma_node(n);
    if n == a {
        assert(m2.children(pb)[ib] == a);
    } else if n == b {
        assert(m2.children(pa)[ia] == b);
    } else if n == pa || n == pb {
        let c = m.children(n);
        let c2 = m2.children(n);
        assert forall|x: int| 0 <= x < c2.len() implies m2.nodes.contains_key(#[trigger] c2[x])
            && m2.nodes[c2[x]].parent == Some(n) && (m2.is_collapsed(c2[x]) <==> m.is_collapsed(
            c[x],
        )) by {
            assert(m.nodes.contains_key(c[x]));
            assert(m.nodes[c[x]].parent == Some(n));
            if c[x] == a {
                assert(n == pa);
                assert(x == ia);
            } else if c[x] == b {
                assert(n == pb);
                assert(x == ib);
            }
        }
        let i0 = choose|x: int| 0 <= x < c.len() && !m.is_collapsed(#[trigger] c[x]);
        assert(!m2.is_collapsed(c2[i0]));
        if m.nodes[n].parent is Some {
            let pn = m.nodes[n].parent.unwrap();
            m.lemma_node(pn);
            let x = choose|x: int| 0 <= x < m.children(pn).len() && m.children(pn)[x] == n;
            if pn == pa || pn == pb {
                assert(m2.children(pn)[x] == n);
            } else {
                assert(m2.children(pn)[x] == n);
            }
        }
    } else {
        if m.nodes[n].parent is Some {
            let pn = m.nodes[n].parent.unwrap();
            m.lemma_node(pn);
            let x = choose|x: int| 0 <= x < m.children(pn).len() && m.children(pn)[x] == n;
            assert(m2.children(pn)[x] == n);
        }
        if m.nodes[n].kind is Split {
            let c = m.children(n);
            let i0 = choose|x: int| 0 <= x < c.len() && !m.is_collapsed(#[trigger] c[x]);
            assert(m.nodes[c[i0]].parent == Some(n));
            assert(!m2.is_collapsed(c[i0]));
            assert forall|x: int| 0 <= x < c.len() implies m2.nodes.contains_key(#[trigger] c[x])
                && m2.nodes[c[x]].parent == Some(n) by {
                assert(m.nodes[c[x]].parent == Some(n));
            }
        }
    }
}

/// Exchanging the positions of two tab groups of one region keeps the core
/// (LT-6).
proof fn lemma_swap(m: LayoutModel, m2: LayoutModel, a: NodeId, b: NodeId)
    requires
        swap_pre(m, m2, a, b),
    ensures
        m2.core(),
{
    m.lemma_roots();
    m.lemma_node(a);
    m.lemma_node(b);
    assert forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) implies m2.node_wf(n) by {
        lemma_swap_node(m, m2, a, b, n);
    }
    assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies m2.panel_core(q) by {
        m.lemma_panel(q);
    }
    lemma_core_intro(m, m2);
}

/// Rotating a split's children keeps the core.
proof fn lemma_rotate(m: LayoutModel, m2: LayoutModel, s: NodeId, forward: bool)
    requires
        m.core(),
        m.is_split(s),
        m2 == (LayoutModel {
            nodes: m.nodes.insert(
                s,
                NodeModel {
                    kind: KindModel::Split {
                        axis: m.nodes[s].kind->axis,
                        children: rotated(m.children(s), forward),
                        weights: m.weights(s),
                    },
                    ..m.nodes[s]
                },
            ),
            ..m
        }),
    ensures
        m2.core(),
{
    m.lemma_roots();
    let ch = m.children(s);
    let ch2 = rotated(ch, forward);
    let len = ch.len() as int;
    m.lemma_node(s);
    assert(ch2.len() == len);
    assert forall|x: int| 0 <= x < len implies #[trigger] ch2[x] == ch[if forward {
        if x == 0 {
            len - 1
        } else {
            x - 1
        }
    } else {
        if x == len - 1 {
            0
        } else {
            x + 1
        }
    }] by {
        if forward {
            lemma_insert_props(ch.drop_last(), 0, ch.last());
        } else {
            lemma_remove_props(ch, 0);
        }
    }
    let back = |x: int|
        if forward {
            if x == 0 {
                len - 1
            } else {
                x - 1
            }
        } else {
            if x == len - 1 {
                0
            } else {
                x + 1
            }
        };
    let fwd = |y: int|
        if forward {
            if y == len - 1 {
                0
            } else {
                y + 1
            }
        } else {
            if y == 0 {
                len - 1
            } else {
                y - 1
            }
        };
    assert forall|x: int| 0 <= x < len implies #[trigger] ch2[x] == ch[back(x)] by {}
    assert forall|y: int| 0 <= y < len implies ch2[fwd(y)] == #[trigger] ch[y] by {
        assert(back(fwd(y)) == y);
    }
    assert(ch2.no_duplicates()) by {
        assert forall|x: int, y: int| 0 <= x < len && 0 <= y < len && x != y implies ch2[x]
            != ch2[y] by {
            assert(ch2[x] == ch[back(x)]);
            assert(ch2[y] == ch[back(y)]);
        }
    }
    assert forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) implies m2.node_wf(n) by {
        m.lemma_node(n);
        if n == s {
            assert forall|x: int| 0 <= x < ch2.len() implies m2.nodes.contains_key(
                #[trigger] ch2[x],
            ) && m2.nodes[ch2[x]].parent == Some(s) by {
                assert(ch2[x] == ch[back(x)]);
            }
            let i0 = choose|x: int| 0 <= x < ch.len() && !m.is_collapsed(#[trigger] ch[x]);
            assert(ch2[fwd(i0)] == ch[i0]);
            assert(!m2.is_collapsed(ch2[fwd(i0)]));
        } else {
            if m.nodes[n].parent == Some(s) {
                let x = choose|x: int| 0 <= x < ch.len() && ch[x] == n;
                assert(ch2[fwd(x)] == ch[x]);
            }
            if m.nodes[n].kind is Split {
                let c = m.children(n);
                let i0 = choose|x: int| 0 <= x < c.len() && !m.is_collapsed(#[trigger] c[x]);
                assert(!m2.is_collapsed(c[i0]));
            }
        }
    }
    assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies m2.panel_core(q) by {
        m.lemma_panel(q);
    }
    lemma_core_intro(m, m2);
}

/// What the scan of a split's other children says: none of them is expanded
/// exactly when all of them are collapsed.
proof fn lemma_rest_collapsed(m: LayoutModel, s: NodeId, i: int, any: bool)
    requires
        0 <= i < m.children(s).len(),
        any <==> exists|y: int|
            0 <= y < m.children(s).remove(i).len() && !m.is_collapsed(
                #[trigger] m.children(s).remove(i)[y],
            ),
    ensures
        !any == rest_collapsed(m, s, i),
{
    let ch = m.children(s);
    let ch2 = ch.remove(i);
    if !any {
        assert forall|x: int| 0 <= x < ch.len() && x != i implies m.is_collapsed(
            #[trigger] ch[x],
        ) by {
            let y = if x < i {
                x
            } else {
                x - 1
            };
            assert(ch2[y] == ch[x]);
        }
    } else {
        let y = choose|y: int| 0 <= y < ch2.len() && !m.is_collapsed(#[trigger] ch2[y]);
        let x = if y < i {
            y
        } else {
            y + 1
        };
        assert(ch[x] == ch2[y]);
    }
}

/// LT-4: the nodes [`lemma_remove_child`] leaves are those of
/// [`nodes_after_removal`].
proof fn lemma_child_nodes(m: LayoutModel, m2: LayoutModel, g: NodeId, s: NodeId, i: int, any: bool)
    requires
        rc_pre(m, m2, g, s, i, !any),
        any <==> exists|y: int|
            0 <= y < m.children(s).remove(i).len() && !m.is_collapsed(
                #[trigger] m.children(s).remove(i)[y],
            ),
    ensures
        m2.nodes == nodes_after_removal(m, g),
{
    reveal(nodes_after_removal);
    m.lemma_node(g);
    m.lemma_node(s);
    assert(m.children(s).index_of(g) == i);
    lemma_rest_collapsed(m, s, i, any);
}

/// LT-4: the nodes [`lemma_promote`] leaves are those of
/// [`nodes_after_removal`].
proof fn lemma_promote_nodes(
    m: LayoutModel,
    m2: LayoutModel,
    g: NodeId,
    s: NodeId,
    c: NodeId,
    i: int,
    j: int,
)
    requires
        promote_pre(m, m2, g, s, c, i, j),
    ensures
        m2.nodes == nodes_after_removal(m, g),
{
    reveal(nodes_after_removal);
    lemma_promote_facts(m, m2, g, s, c, i, j);
    let want = nodes_after_removal(m, g);
    let k = slot_of(m, s);
    if m.nodes[s].parent is Some {
        let q = m.nodes[s].parent.unwrap();
        m.lemma_node(q);
        assert(m.children(q).index_of(s) == j);
    }
    assert forall|n: NodeId| #[trigger] want.contains_key(n) implies m2.nodes.contains_key(n)
        && m2.nodes[n] == want[n] by {
        assert(m2.nodes[n] == promoted_node(m, s, c, j, n));
        assert(promoted_node(m, s, c, j, n) == promoted_node(m, s, c, k, n));
    }
    assert(m2.nodes =~= want);
}

/// Removing a tab group adds no node, and takes the group away.
pub(crate) proof fn lemma_removal_dom(m: LayoutModel, g: NodeId)
    requires
        m.core(),
        m.is_group(g),
    ensures
        forall|n: NodeId| #[trigger]
            nodes_after_removal(m, g).contains_key(n) ==> m.nodes.contains_key(n) && n != g,
{
    reveal(nodes_after_removal);
    m.lemma_node(g);
    if m.nodes[g].parent is Some {
        let s = m.nodes[g].parent.unwrap();
        m.lemma_node(s);
        let i = m.children(s).index_of(g);
        assert(0 <= i < m.children(s).len() && m.children(s)[i] == g);
        m.lemma_child(s, heir_index(i));
    }
}

/// LT-4: a split that loses a tab group and keeps two or more children is
/// still a split on the same axis, in the same place, with its other
/// children in the same order.
pub(crate) proof fn lemma_removal_split(m: LayoutModel, g: NodeId)
    requires
        m.core(),
        m.is_group(g),
        m.nodes[g].parent is Some,
        m.children(m.nodes[g].parent.unwrap()).len() >= 3,
    ensures
        ({
            let s = m.nodes[g].parent.unwrap();
            let i = m.children(s).index_of(g);
            let b = nodes_after_removal(m, g);
            &&& m.is_split(s)
            &&& 0 <= i < m.children(s).len()
            &&& m.children(s)[i] == g
            &&& b.contains_key(s)
            &&& b[s].kind is Split
            &&& b[s].kind->children == m.children(s).remove(i)
            &&& b[s].kind->axis == m.nodes[s].kind->axis
            &&& b[s].region == m.nodes[s].region
        }),
{
    reveal(nodes_after_removal);
    let s = m.nodes[g].parent.unwrap();
    m.lemma_node(g);
    m.lemma_node(s);
    let i = m.children(s).index_of(g);
    assert(0 <= i < m.children(s).len() && m.children(s)[i] == g);
    m.lemma_child(s, heir_index(i));
}

/// The tab group at an edge of `n`'s subtree is the same in the nodes `b`
/// as in `m`, when every node at or below `top` has in `b` the same kind,
/// but for a collapsed flag, and a depth that is less by `shift`.
proof fn lemma_edge_leaf_same(
    m: LayoutModel,
    b: IMap<NodeId, NodeModel>,
    top: NodeId,
    n: NodeId,
    last: bool,
    shift: nat,
)
    requires
        m.core(),
        m.nodes.contains_key(top),
        m.nodes.contains_key(n),
        under(m, top, n),
        forall|x: NodeId| #[trigger]
            m.nodes.contains_key(x) && under(m, top, x) ==> b.contains_key(x) && b[x].depth + shift
                == m.nodes[x].depth && (b[x].kind is TabGroup <==> m.nodes[x].kind is TabGroup) && (
            m.nodes[x].kind is Split ==> b[x].kind == m.nodes[x].kind),
    ensures
        edge_leaf(b, n, last) == edge_leaf(m.nodes, n, last),
    decreases super::MAX_DEPTH - m.nodes[n].depth,
{
    m.lemma_node(n);
    assert(b.contains_key(n));
    if m.nodes[n].kind is Split {
        let ch = m.children(n);
        let x = if last {
            ch.len() - 1
        } else {
            0
        };
        let c = ch[x];
        assert(c == if last {
            ch.last()
        } else {
            ch.first()
        });
        m.lemma_child(n, x);
        lemma_under_step(m, top, c);
        assert(under(m, top, c));
        assert(b.contains_key(c));
        lemma_edge_leaf_same(m, b, top, c, last, shift);
    }
}

/// LT-18: the tab group that takes over the target links of a removed group
/// is the same whether it is read before the removal or after it: removing
/// `g` changes nothing below the sibling that takes its space but depths
/// and that sibling's collapsed flag.
pub(crate) proof fn lemma_heir_edge_kept(m: LayoutModel, g: NodeId, last: bool)
    requires
        m.core(),
        m.is_group(g),
        m.nodes[g].parent is Some,
    ensures
        edge_leaf(nodes_after_removal(m, g), heir_of(m, g).unwrap(), last) == edge_leaf(
            m.nodes,
            heir_of(m, g).unwrap(),
            last,
        ),
{
    reveal(nodes_after_removal);
    let s = m.nodes[g].parent.unwrap();
    let ch = m.children(s);
    let i = ch.index_of(g);
    let h = ch[heir_index(i)];
    let b = nodes_after_removal(m, g);
    m.lemma_node(g);
    m.lemma_node(s);
    assert(0 <= i < ch.len() && ch[i] == g);
    m.lemma_child(s, heir_index(i));
    lemma_under_step(m, h, h);
    lemma_under_step(m, h, g);
    let shift: nat = if ch.len() >= 3 {
        0
    } else {
        1
    };
    assert forall|x: NodeId| #[trigger]
        m.nodes.contains_key(x) && under(m, h, x) implies b.contains_key(x) && b[x].depth + shift
        == m.nodes[x].depth && (b[x].kind is TabGroup <==> m.nodes[x].kind is TabGroup) && (
    m.nodes[x].kind is Split ==> b[x].kind == m.nodes[x].kind) by {
        assert(x != s);
        assert(x != g);
        if m.nodes[s].parent == Some(x) {
            m.lemma_node(s);
        }
    }
    lemma_edge_leaf_same(m, b, h, h, last, shift);
}

} // verus!
