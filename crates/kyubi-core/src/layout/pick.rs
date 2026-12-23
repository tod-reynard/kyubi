// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! How an edit chooses a tab group: the most recent one in the focus
//! history that meets a condition, or the tab group at the first or last
//! edge of a subtree (LT-4, LT-21, LT-22).
#[cfg(verus_only)]
use super::MAX_DEPTH;
use super::arena::Arena;
#[cfg(verus_only)]
use super::model::*;
use super::util::get;
#[cfg(verus_only)]
use super::util::*;
#[cfg(verus_only)]
use super::*;
use super::{NodeId, Region, Visibility};
use vstd::prelude::*;

verus! {

/// The tab group reached from `n` by always taking the first child, or
/// always the last: the group at that edge of `n`'s subtree.
pub open spec fn edge_leaf(nodes: IMap<NodeId, NodeModel>, n: NodeId, last: bool) -> NodeId
    decreases MAX_DEPTH - nodes[n].depth,
{
    match nodes[n].kind {
        KindModel::TabGroup { .. } => n,
        KindModel::Split { children, .. } => {
            let c = if last {
                children.last()
            } else {
                children.first()
            };
            if nodes[n].depth < nodes[c].depth <= MAX_DEPTH {
                edge_leaf(nodes, c, last)
            } else {
                n
            }
        },
    }
}

/// The tab groups an edit may choose among: live tab groups, of `region`
/// when one is given, other than `excl`, and not collapsed when `expanded`
/// is asked.
pub open spec fn pick_pred(
    nodes: IMap<NodeId, NodeModel>,
    region: Option<Region>,
    excl: Option<NodeId>,
    expanded: bool,
) -> spec_fn(NodeId) -> bool {
    |x: NodeId|
        nodes.contains_key(x) && nodes[x].kind is TabGroup && (region is None || region == Some(
            nodes[x].region,
        )) && excl != Some(x) && (expanded ==> !nodes[x].kind->collapsed)
}

/// Region `r` is one whose tab groups may be drawn: the centre, or a dock
/// that is not hidden. An auto-hide dock counts as one, as it does for
/// `focus_move` and for a restored session.
pub open spec fn not_hidden(vis: IMap<Region, Visibility>, r: Region) -> bool {
    r is Centre || vis[r] !is Hidden
}

/// The tab groups of `nodes` that focus may fall to when a dock closes
/// (LT-4): live tab groups that are not in a dock `vis` hides.
pub open spec fn shown_group(
    nodes: IMap<NodeId, NodeModel>,
    vis: IMap<Region, Visibility>,
) -> spec_fn(NodeId) -> bool {
    |x: NodeId|
        nodes.contains_key(x) && nodes[x].kind is TabGroup && not_hidden(vis, nodes[x].region)
}

impl Arena {
    /// The tab group at the first or last edge of `n`'s subtree.
    pub(crate) fn edge_leaf(&self, n: NodeId, last: bool) -> (r: NodeId)
        requires
            self@.core(),
            self@.nodes.contains_key(n),
        ensures
            r == edge_leaf(self@.nodes, n, last),
            self@.is_group(r),
            self@.nodes[r].region == self@.nodes[n].region,
    {
        let mut cur = n;
        while !self.is_group(cur)
            invariant
                self@.core(),
                self@.nodes.contains_key(cur),
                edge_leaf(self@.nodes, cur, last) == edge_leaf(self@.nodes, n, last),
                self@.nodes[cur].region == self@.nodes[n].region,
            decreases MAX_DEPTH - self@.nodes[cur].depth,
        {
            proof {
                self@.lemma_node(cur);
            }
            let ch = self.children(cur);
            let i = if last {
                ch.len() - 1
            } else {
                0
            };
            let c = get(&ch, i);
            proof {
                self@.lemma_child(cur, i as int);
            }
            cur = c;
        }
        cur
    }

    /// The most recent entry of the focus history that is a live tab group,
    /// of `region` when one is given, other than `excl`, and expanded when
    /// `expanded` is asked.
    pub(crate) fn mru_pick(
        &self,
        region: Option<Region>,
        excl: Option<NodeId>,
        expanded: bool,
    ) -> (r: Option<NodeId>)
        ensures
            r == first_such(self@.mru, pick_pred(self@.nodes, region, excl, expanded)),
            r is Some ==> pick_pred(self@.nodes, region, excl, expanded)(r.unwrap()),
    {
        let ghost pred = pick_pred(self@.nodes, region, excl, expanded);
        let mru = self.mru();
        let mut k: usize = 0;
        proof {
            assert(mru@.skip(0) =~= mru@);
        }
        while k < mru.len()
            invariant
                k <= mru@.len(),
                mru@ == self@.mru,
                pred == pick_pred(self@.nodes, region, excl, expanded),
                first_such(mru@, pred) == first_such(mru@.skip(k as int), pred),
            decreases mru@.len() - k,
        {
            let x = get(&mru, k);
            let ok = self.is_group(x) && (match region {
                None => true,
                Some(r) => self.region(x).same(r),
            }) && (match excl {
                None => true,
                Some(e) => !e.same(x),
            }) && (!expanded || !self.is_collapsed(x));
            if ok {
                proof {
                    assert(mru@.skip(k as int)[0] == x);
                }
                return Some(x);
            }
            proof {
                lemma_first_such_step(mru@, pred, k as int);
            }
            k += 1;
        }
        proof {
            assert(mru@.skip(mru@.len() as int).len() == 0);
        }
        None
    }

    /// The most recent entry of the focus history that is a live tab group
    /// and not in a hidden dock.
    pub(crate) fn mru_pick_shown(&self) -> (r: Option<NodeId>)
        ensures
            r == first_such(self@.mru, shown_group(self@.nodes, self@.dock_visibility)),
            r is Some ==> shown_group(self@.nodes, self@.dock_visibility)(r.unwrap()),
    {
        let ghost pred = shown_group(self@.nodes, self@.dock_visibility);
        let mru = self.mru();
        let mut k: usize = 0;
        proof {
            assert(mru@.skip(0) =~= mru@);
        }
        while k < mru.len()
            invariant
                k <= mru@.len(),
                mru@ == self@.mru,
                pred == shown_group(self@.nodes, self@.dock_visibility),
                first_such(mru@, pred) == first_such(mru@.skip(k as int), pred),
            decreases mru@.len() - k,
        {
            let x = get(&mru, k);
            let ok = self.is_group(x) && match self.region(x) {
                Region::Centre => true,
                d => !matches!(self.dock_visibility(d), Visibility::Hidden),
            };
            if ok {
                proof {
                    assert(mru@.skip(k as int)[0] == x);
                }
                return Some(x);
            }
            proof {
                lemma_first_such_step(mru@, pred, k as int);
            }
            k += 1;
        }
        proof {
            assert(mru@.skip(mru@.len() as int).len() == 0);
        }
        None
    }
}

/// `first_such` finds the same for two predicates that agree on the
/// elements.
pub(crate) proof fn lemma_first_such_agree<T>(
    s: Seq<T>,
    p1: spec_fn(T) -> bool,
    p2: spec_fn(T) -> bool,
)
    requires
        forall|i: int| 0 <= i < s.len() ==> p1(#[trigger] s[i]) == p2(s[i]),
    ensures
        first_such(s, p1) == first_such(s, p2),
    decreases s.len(),
{
    if s.len() > 0 {
        let t = s.drop_first();
        assert forall|i: int| 0 <= i < t.len() implies p1(#[trigger] t[i]) == p2(t[i]) by {
            assert(t[i] == s[i + 1]);
        }
        lemma_first_such_agree(t, p1, p2);
        assert(s[0] == s[0]);
    }
}

} // verus!
