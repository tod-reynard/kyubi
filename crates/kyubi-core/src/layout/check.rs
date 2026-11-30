// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The well-formedness check of an arrangement (LT-12): an exec function
//! that returns true exactly when the arrangement satisfies WF-1 to WF-8
//! and WF-10 to WF-16. The loaders build an arrangement from outside data
//! and accept it only when this check passes, so nothing enters a `Layout`
//! unchecked.
//!
//! Each condition of `LayoutModel::wf` has a function here whose result is
//! proved equal to it.
use super::arena::Arena;
#[cfg(verus_only)]
use super::links::*;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::repair::lemma_links_ok;
#[cfg(verus_only)]
use super::util::*;
use super::util::{get, index_of_node, index_of_panel};
#[cfg(verus_only)]
use super::*;
use super::{
    DOCK_MAX_EM, DOCK_MAX_LINES, DOCK_MIN_EM, DOCK_MIN_LINES, Link, MAX_CHILDREN, MAX_DEPTH,
    MIN_WEIGHT, NodeId, OpenedAs, PanelAccounts, PanelId, PanelRole, Region, Visibility,
    WEIGHT_TOTAL,
};
use vstd::prelude::*;

verus! {

/// Whether the nodes of `v` are all different.
fn distinct_nodes(v: &Vec<NodeId>) -> (r: bool)
    ensures
        r == v@.no_duplicates(),
{
    let mut i: usize = 0;
    while i < v.len()
        invariant
            i <= v@.len(),
            forall|a: int, b: int| 0 <= a < i && 0 <= b < v@.len() && a != b ==> v@[a] != v@[b],
        decreases v@.len() - i,
    {
        let mut j: usize = 0;
        while j < v.len()
            invariant
                i < v@.len(),
                j <= v@.len(),
                forall|b: int| 0 <= b < j && b != i ==> v@[i as int] != v@[b],
            decreases v@.len() - j,
        {
            if j != i && get(v, i).same(get(v, j)) {
                return false;
            }
            j += 1;
        }
        i += 1;
    }
    true
}

/// Whether the panels of `v` are all different.
fn distinct_panels(v: &Vec<PanelId>) -> (r: bool)
    ensures
        r == v@.no_duplicates(),
{
    let mut i: usize = 0;
    while i < v.len()
        invariant
            i <= v@.len(),
            forall|a: int, b: int| 0 <= a < i && 0 <= b < v@.len() && a != b ==> v@[a] != v@[b],
        decreases v@.len() - i,
    {
        let mut j: usize = 0;
        while j < v.len()
            invariant
                i < v@.len(),
                j <= v@.len(),
                forall|b: int| 0 <= b < j && b != i ==> v@[i as int] != v@[b],
            decreases v@.len() - j,
        {
            if j != i && get(v, i).same(get(v, j)) {
                return false;
            }
            j += 1;
        }
        i += 1;
    }
    true
}

/// Whether the weights of a split of at most `MAX_CHILDREN` children are
/// each at least `MIN_WEIGHT` and sum to `WEIGHT_TOTAL` (WF-5).
fn weights_ok(ws: &Vec<u32>) -> (r: bool)
    requires
        ws@.len() <= MAX_CHILDREN,
    ensures
        r == ((forall|i: int| 0 <= i < ws@.len() ==> #[trigger] ws@[i] >= MIN_WEIGHT) && wsum(ws@)
            == WEIGHT_TOTAL),
{
    let mut sum: u64 = 0;
    let mut i: usize = 0;
    while i < ws.len()
        invariant
            i <= ws@.len(),
            ws@.len() <= MAX_CHILDREN,
            sum == wsum(ws@.take(i as int)),
            sum <= i * 0xffff_ffff,
            forall|j: int| 0 <= j < i ==> #[trigger] ws@[j] >= MIN_WEIGHT,
        decreases ws@.len() - i,
    {
        let w = get(ws, i);
        if w < MIN_WEIGHT {
            return false;
        }
        proof {
            lemma_wsum_take_step(ws@, i as int);
        }
        sum += u64::from(w);
        i += 1;
    }
    proof {
        assert(ws@.take(ws@.len() as int) =~= ws@);
    }
    sum == u64::from(WEIGHT_TOTAL)
}

impl Arena {
    /// WF-3: every child a split lists is live and names it as its parent.
    fn children_ok(&self, n: NodeId, ch: &Vec<NodeId>) -> (r: bool)
        ensures
            r == forall|i: int|
                0 <= i < ch@.len() ==> self@.nodes.contains_key(#[trigger] ch@[i])
                    && self@.nodes[ch@[i]].parent == Some(n),
    {
        let mut i: usize = 0;
        while i < ch.len()
            invariant
                i <= ch@.len(),
                forall|j: int|
                    0 <= j < i ==> self@.nodes.contains_key(#[trigger] ch@[j])
                        && self@.nodes[ch@[j]].parent == Some(n),
            decreases ch@.len() - i,
        {
            let c = get(ch, i);
            if !self.is_live(c) {
                return false;
            }
            let ok = match self.parent(c) {
                Some(p) => p.same(n),
                None => false,
            };
            if !ok {
                return false;
            }
            i += 1;
        }
        true
    }

    /// WF-14: a split keeps a child that is not a collapsed group.
    fn some_expanded(&self, ch: &Vec<NodeId>) -> (r: bool)
        ensures
            r == exists|i: int| 0 <= i < ch@.len() && !self@.is_collapsed(#[trigger] ch@[i]),
    {
        let mut i: usize = 0;
        while i < ch.len()
            invariant
                i <= ch@.len(),
                forall|j: int| 0 <= j < i ==> self@.is_collapsed(#[trigger] ch@[j]),
            decreases ch@.len() - i,
        {
            if !self.is_collapsed(get(ch, i)) {
                return true;
            }
            i += 1;
        }
        false
    }

    /// WF-7: every panel a tab group lists is recorded as held by it.
    fn tabs_ok(&self, n: NodeId, tabs: &Vec<PanelId>) -> (r: bool)
        requires
            self.repr_ok(),
        ensures
            r == forall|i: int|
                0 <= i < tabs@.len() ==> self@.info.contains_key(#[trigger] tabs@[i])
                    && self@.info[tabs@[i]].group == n,
    {
        let mut i: usize = 0;
        while i < tabs.len()
            invariant
                i <= tabs@.len(),
                self.repr_ok(),
                forall|j: int|
                    0 <= j < i ==> self@.info.contains_key(#[trigger] tabs@[j])
                        && self@.info[tabs@[j]].group == n,
            decreases tabs@.len() - i,
        {
            let p = get(tabs, i);
            if !self.has_panel(p) {
                return false;
            }
            if !self.panel_group(p).same(n) {
                return false;
            }
            i += 1;
        }
        true
    }

    /// The local conditions on one node (WF-1 to WF-7, WF-14).
    fn check_node(&self, n: NodeId) -> (r: bool)
        requires
            self.repr_ok(),
            self@.nodes.contains_key(n),
        ensures
            r == self@.node_wf(n),
    {
        let depth = self.depth(n);
        if depth > MAX_DEPTH {
            return false;
        }
        let region = self.region(n);
        let par = self.parent(n);
        let placed = match par {
            None => {
                let at_root = match self.root(region) {
                    Some(x) => x.same(n),
                    None => false,
                };
                at_root && depth == 0
            },
            Some(p) => {
                if self.is_split(p) {
                    let siblings = self.children(p);
                    index_of_node(&siblings, n).is_some() && self.region(p).same(region)
                        && self.depth(p) < depth && depth - self.depth(p) == 1
                } else {
                    false
                }
            },
        };
        if !placed {
            return false;
        }
        if self.is_split(n) {
            let ch = self.children(n);
            let ws = self.weights(n);
            if ch.len() < 2 || ch.len() > MAX_CHILDREN {
                return false;
            }
            if ws.len() != ch.len() {
                return false;
            }
            distinct_nodes(&ch) && self.children_ok(n, &ch) && weights_ok(&ws)
                && self.some_expanded(&ch)
        } else {
            let tabs = self.tabs(n);
            if tabs.is_empty() {
                return false;
            }
            if self.active(n) >= tabs.len() {
                return false;
            }
            if par.is_none() && self.is_collapsed(n) {
                return false;
            }
            distinct_panels(&tabs) && self.tabs_ok(n, &tabs)
        }
    }

    /// The root of region `q`, if it has one, is a live parentless node of
    /// `q` (WF-1).
    fn check_root(&self, q: Region) -> (r: bool)
        ensures
            r == (self@.roots.contains_key(q) ==> self@.nodes.contains_key(self@.roots[q])
                && self@.nodes[self@.roots[q]].parent is None && self@.nodes[self@.roots[q]].region
                == q),
    {
        match self.root(q) {
            None => true,
            Some(n) => self.is_live(n) && self.parent(n).is_none() && self.region(n).same(q),
        }
    }

    /// WF-1 to WF-7 and WF-14 for the trees.
    fn check_tree(&self) -> (r: bool)
        requires
            self.repr_ok(),
        ensures
            r == self@.tree_wf(),
    {
        reveal(LayoutModel::tree_wf);
        let centre = self.root(Region::Centre).is_some();
        let roots = self.check_root(Region::Centre) && self.check_root(Region::Left)
            && self.check_root(Region::Right) && self.check_root(Region::Bottom);
        if !centre || !roots {
            proof {
                if centre {
                    assert(!(forall|q: Region| #[trigger]
                        self@.roots.contains_key(q) ==> self@.nodes.contains_key(self@.roots[q])
                            && self@.nodes[self@.roots[q]].parent is None
                            && self@.nodes[self@.roots[q]].region == q));
                }
            }
            return false;
        }
        proof {
            assert forall|q: Region| #[trigger]
                self@.roots.contains_key(q) implies self@.nodes.contains_key(self@.roots[q])
                && self@.nodes[self@.roots[q]].parent is None && self@.nodes[self@.roots[q]].region
                == q by {
                match q {
                    Region::Centre => {},
                    Region::Left => {},
                    Region::Right => {},
                    Region::Bottom => {},
                }
            }
        }
        let ids = self.node_ids();
        let mut k: usize = 0;
        while k < ids.len()
            invariant
                k <= ids@.len(),
                self.repr_ok(),
                forall|n: NodeId| ids@.contains(n) <==> self@.nodes.contains_key(n),
                forall|j: int| 0 <= j < k ==> self@.node_wf(#[trigger] ids@[j]),
            decreases ids@.len() - k,
        {
            proof {
                assert(ids@.contains(ids@[k as int]));
            }
            if !self.check_node(get(&ids, k)) {
                proof {
                    reveal(LayoutModel::tree_wf);
                    assert(self@.nodes.contains_key(ids@[k as int]));
                }
                return false;
            }
            k += 1;
        }
        proof {
            assert forall|n: NodeId| #[trigger] self@.nodes.contains_key(n) implies self@.node_wf(
                n,
            ) by {
                assert(ids@.contains(n));
                let j = choose|j: int| 0 <= j < ids@.len() && ids@[j] == n;
                assert(self@.node_wf(ids@[j]));
            }
        }
        true
    }

    /// WF-7 and WF-10 for one panel record.
    fn check_panel(&self, p: PanelId) -> (r: bool)
        requires
            self.repr_ok(),
            self@.info.contains_key(p),
        ensures
            r == self@.panel_core(p),
    {
        let g = self.panel_group(p);
        if !self.is_group(g) {
            return false;
        }
        let tabs = self.tabs(g);
        if index_of_panel(&tabs, p).is_none() {
            return false;
        }
        let facts = self.panel_facts(p);
        if matches!(facts.role, PanelRole::Start) {
            matches!(self.region(g), Region::Centre) && tabs.len() == 1
                && matches!(
                facts.accounts,
                PanelAccounts::NoAccount
            )
        } else {
            true
        }
    }

    /// WF-12, first half, for one panel.
    fn check_mark(&self, p: PanelId) -> (r: bool)
        requires
            self.repr_ok(),
            self@.info.contains_key(p),
        ensures
            r == self@.mark_ok(p),
    {
        match self.panel_mark(p) {
            None => true,
            Some((q, kind)) => {
                if self.has_panel(q) {
                    let role = self.panel_facts(q).role;
                    match kind {
                        OpenedAs::Preview => matches!(role, PanelRole::Navigation),
                        OpenedAs::Thread => matches!(role, PanelRole::Timeline),
                    }
                } else {
                    false
                }
            },
        }
    }

    /// WF-7, WF-10 and WF-12 for the panel records.
    fn check_panels(&self) -> (r: bool)
        requires
            self.repr_ok(),
        ensures
            r == (self@.panels_core() && self@.marks_wf() && self@.marks_unique()),
    {
        reveal(LayoutModel::panels_core);
        reveal(LayoutModel::marks_wf);
        reveal(LayoutModel::marks_unique);
        let ids = self.panel_ids();
        let mut k: usize = 0;
        while k < ids.len()
            invariant
                k <= ids@.len(),
                self.repr_ok(),
                ids@.no_duplicates(),
                forall|p: PanelId| ids@.contains(p) <==> self@.info.contains_key(p),
                forall|j: int|
                    0 <= j < k ==> self@.panel_core(#[trigger] ids@[j]) && self@.mark_ok(ids@[j]),
                forall|a: int, b: int|
                    0 <= a < k && 0 <= b < ids@.len() && a != b
                        && self@.info[#[trigger] ids@[a]].opened_by is Some
                        ==> self@.info[ids@[a]].opened_by
                        != self@.info[#[trigger] ids@[b]].opened_by,
            decreases ids@.len() - k,
        {
            let p = get(&ids, k);
            proof {
                assert(ids@.contains(ids@[k as int]));
            }
            if !self.check_panel(p) || !self.check_mark(p) {
                proof {
                    reveal(LayoutModel::panels_core);
                    reveal(LayoutModel::marks_wf);
                    assert(self@.info.contains_key(ids@[k as int]));
                }
                return false;
            }
            if let Some((q, kind)) = self.panel_mark(p) {
                let mut j: usize = 0;
                while j < ids.len()
                    invariant
                        j <= ids@.len(),
                        k < ids@.len(),
                        p == ids@[k as int],
                        ids@.no_duplicates(),
                        self.repr_ok(),
                        forall|x: PanelId| ids@.contains(x) <==> self@.info.contains_key(x),
                        self@.info[p].opened_by == Some((q, kind)),
                        forall|b: int|
                            0 <= b < j && b != k ==> self@.info[p].opened_by
                                != self@.info[#[trigger] ids@[b]].opened_by,
                    decreases ids@.len() - j,
                {
                    let other = get(&ids, j);
                    proof {
                        assert(ids@.contains(ids@[j as int]));
                    }
                    if j != k {
                        let same = match self.panel_mark(other) {
                            Some((q2, kind2)) => q2.same(q)
                                && matches!(
                                (kind, kind2),
                                (OpenedAs::Preview, OpenedAs::Preview) | (
                                    OpenedAs::Thread,
                                    OpenedAs::Thread,
                                )
                            ),
                            None => false,
                        };
                        if same {
                            proof {
                                reveal(LayoutModel::marks_unique);
                                assert(self@.info[ids@[k as int]].opened_by
                                    == self@.info[ids@[j as int]].opened_by);
                                assert(ids@[k as int] != ids@[j as int]);
                                assert(ids@.contains(ids@[k as int]));
                                assert(self@.info.contains_key(ids@[k as int]));
                                assert(self@.info.contains_key(ids@[j as int]));
                                assert(self@.info[ids@[k as int]].opened_by is Some);
                            }
                            return false;
                        }
                    }
                    j += 1;
                }
            }
            k += 1;
        }
        proof {
            assert forall|p: PanelId| #[trigger]
                self@.info.contains_key(p) implies self@.panel_core(p) && self@.mark_ok(p) by {
                assert(ids@.contains(p));
                let j = choose|j: int| 0 <= j < ids@.len() && ids@[j] == p;
                assert(self@.panel_core(ids@[j]));
            }
            assert forall|p1: PanelId, p2: PanelId|
                #![trigger self@.info[p1], self@.info[p2]]
                self@.info.contains_key(p1) && self@.info.contains_key(p2)
                    && self@.info[p1].opened_by is Some && self@.info[p1].opened_by
                    == self@.info[p2].opened_by implies p1 == p2 by {
                assert(ids@.contains(p1) && ids@.contains(p2));
                let a = choose|a: int| 0 <= a < ids@.len() && ids@[a] == p1;
                let b = choose|b: int| 0 <= b < ids@.len() && ids@[b] == p2;
                if a != b {
                    assert(self@.info[ids@[a]].opened_by != self@.info[ids@[b]].opened_by);
                }
            }
        }
        true
    }

    /// WF-13: every dock's size lies between its minimum and its maximum.
    #[expect(
        clippy::manual_range_contains,
        reason = "kept as comparisons: `RangeInclusive::contains` was not tried under Verus"
    )]
    fn check_docks(&self) -> (r: bool)
        ensures
            r == self@.docks_wf(),
    {
        let left = self.dock_size(Region::Left);
        let right = self.dock_size(Region::Right);
        let bottom = self.dock_size(Region::Bottom);
        let _lv = self.dock_visibility(Region::Left);
        let _rv = self.dock_visibility(Region::Right);
        let _bv = self.dock_visibility(Region::Bottom);
        DOCK_MIN_EM <= left && left <= DOCK_MAX_EM && DOCK_MIN_EM <= right && right <= DOCK_MAX_EM
            && DOCK_MIN_LINES <= bottom && bottom <= DOCK_MAX_LINES
    }

    /// WF-8 and WF-15: focus, zoom and the focus history.
    fn check_focus(&self) -> (r: bool)
        ensures
            r == self@.focus_wf(),
    {
        let f = self.focus();
        if !self.is_group(f) {
            return false;
        }
        let zoom_ok = match self.zoomed() {
            None => true,
            Some(z) => z.same(f),
        };
        if !zoom_ok {
            return false;
        }
        let mru = self.mru();
        if mru.is_empty() {
            return false;
        }
        if !get(&mru, 0).same(f) {
            return false;
        }
        if !distinct_nodes(&mru) {
            return false;
        }
        let mut i: usize = 0;
        while i < mru.len()
            invariant
                i <= mru@.len(),
                mru@ == self@.mru,
                forall|j: int| 0 <= j < i ==> self@.is_group(#[trigger] mru@[j]),
            decreases mru@.len() - i,
        {
            if !self.is_group(get(&mru, i)) {
                return false;
            }
            i += 1;
        }
        let region = self.region(f);
        match region {
            Region::Centre => true,
            _ => !matches!(self.dock_visibility(region), Visibility::Hidden),
        }
    }

    /// WF-11 and WF-16 for the links: every link is sound, each panel has
    /// at most one target link, and the filter links form no cycle
    /// (LT-17).
    fn check_links(&self) -> (r: bool)
        requires
            self.repr_ok(),
        ensures
            r == (self@.links_wf() && target_unique(self@.links) && filter_acyclic(self@.links)),
    {
        let ghost m = self@;
        let ls = self.links();
        let mut k: usize = 0;
        while k < ls.len()
            invariant
                k <= ls@.len(),
                self.repr_ok(),
                self@ == m,
                m.links == seq_set(ls@),
                forall|j: int| 0 <= j < k ==> m.link_ok(#[trigger] ls@[j]),
            decreases ls@.len() - k,
        {
            if !self.link_ok_exec(get(&ls, k)) {
                proof {
                    assert(ls@.contains(ls@[k as int]));
                    assert(m.links.contains(ls@[k as int]));
                    reveal(LayoutModel::links_wf);
                }
                return false;
            }
            k += 1;
        }
        proof {
            assert(m.links_wf()) by {
                reveal(LayoutModel::links_wf);
                assert forall|l: Link| #[trigger] m.links.contains(l) implies m.link_ok(l) by {
                    assert(ls@.contains(l));
                    let j = choose|j: int| 0 <= j < ls@.len() && ls@[j] == l;
                    assert(m.link_ok(ls@[j]));
                }
            }
        }
        // Each panel has at most one target link.
        let mut a: usize = 0;
        while a < ls.len()
            invariant
                a <= ls@.len(),
                self@ == m,
                m.links_wf(),
                m.links == seq_set(ls@),
                forall|x: int, y: int|
                    0 <= x < a && 0 <= y < ls@.len() ==> !two_targets(
                        #[trigger] ls@[x],
                        #[trigger] ls@[y],
                    ),
            decreases ls@.len() - a,
        {
            let mut b: usize = 0;
            while b < ls.len()
                invariant
                    a < ls@.len(),
                    b <= ls@.len(),
                    self@ == m,
                    m.links_wf(),
                    m.links == seq_set(ls@),
                    forall|y: int| 0 <= y < b ==> !two_targets(ls@[a as int], #[trigger] ls@[y]),
                decreases ls@.len() - b,
            {
                let clash = match (get(&ls, a), get(&ls, b)) {
                    (
                        Link::Target { from: f1, to: t1 },
                        Link::Target { from: f2, to: t2 },
                    ) => f1.same(f2) && !t1.same(t2),
                    _ => false,
                };
                if clash {
                    proof {
                        reveal(target_unique);
                        assert(ls@.contains(ls@[a as int]));
                        assert(ls@.contains(ls@[b as int]));
                        let f = ls@[a as int]->Target_from;
                        assert(m.links.contains(
                            Link::Target { from: f, to: ls@[a as int]->Target_to },
                        ));
                        assert(m.links.contains(
                            Link::Target { from: f, to: ls@[b as int]->Target_to },
                        ));
                    }
                    return false;
                }
                b += 1;
            }
            a += 1;
        }
        proof {
            assert(target_unique(m.links)) by {
                reveal(target_unique);
                assert forall|f: PanelId, t1: NodeId, t2: NodeId|
                    #![trigger m.links.contains(Link::Target { from: f, to: t1 }), m.links.contains(Link::Target { from: f, to: t2 })]
                    m.links.contains(Link::Target { from: f, to: t1 }) && m.links.contains(
                        Link::Target { from: f, to: t2 },
                    ) implies t1 == t2 by {
                    let l1 = Link::Target { from: f, to: t1 };
                    let l2 = Link::Target { from: f, to: t2 };
                    assert(ls@.contains(l1) && ls@.contains(l2));
                    let x = choose|x: int| 0 <= x < ls@.len() && ls@[x] == l1;
                    let y = choose|y: int| 0 <= y < ls@.len() && ls@[y] == l2;
                    assert(!two_targets(ls@[x], ls@[y]));
                }
            }
        }
        // No filter link closes a cycle: its driven end does not reach its
        // driver.
        let mut c: usize = 0;
        while c < ls.len()
            invariant
                c <= ls@.len(),
                self.repr_ok(),
                self@ == m,
                m.links_wf(),
                m.links == seq_set(ls@),
                forall|j: int| 0 <= j < c ==> !closes_cycle(m.links, #[trigger] ls@[j]),
            decreases ls@.len() - c,
        {
            if let Link::Filter { from, to } = get(&ls, c) {
                proof {
                    assert(ls@.contains(ls@[c as int]));
                    assert(m.links.contains(ls@[c as int]));
                    lemma_links_ok(m);
                    assert(m.link_ok(ls@[c as int]));
                }
                let reached = self.reach_op(to);
                if index_of_panel(&reached, from).is_some() {
                    proof {
                        let j = choose|j: int| 0 <= j < reached@.len() && reached@[j] == from;
                        assert(j >= 1);
                        assert(reaches(m.links, to, reached@[j]));
                        lemma_cycle_added(m.links, from, to);
                        assert(m.links.insert(Link::Filter { from, to }) =~= m.links);
                    }
                    return false;
                }
                proof {
                    assert(reached@.contains(reached@[0]));
                    lemma_not_closing(m.links, from, to, reached@);
                }
            }
            c += 1;
        }
        proof {
            lemma_no_closing_link(m.links, ls@);
        }
        true
    }

    /// WF-1 to WF-8 and WF-10 to WF-16: whether this arrangement is well
    /// formed (LT-12).
    pub(crate) fn check_wf(&self) -> (r: bool)
        requires
            self.repr_ok(),
        ensures
            r == self@.wf(),
    {
        self.check_tree() && self.check_panels() && self.check_links() && self.check_docks()
            && self.check_focus()
    }
}

/// Two target links of one panel that name different groups (WF-11).
pub open spec fn two_targets(a: Link, b: Link) -> bool {
    a is Target && b is Target && a->Target_from == b->Target_from && a->Target_to != b->Target_to
}

/// Filter link `l` closes a cycle: the panel it filters reaches its driver
/// along the filter links, or is its driver.
pub open spec fn closes_cycle(links: ISet<Link>, l: Link) -> bool {
    l is Filter && (l->Filter_from == l->Filter_to || reaches(links, l->Filter_to, l->Filter_from))
}

/// A walk that starts in a set closed under the links stays in it.
proof fn lemma_walk_closed(links: ISet<Link>, r: Seq<PanelId>, path: Seq<PanelId>, n: int)
    requires
        filter_walk(links, path),
        path.len() >= 1,
        r.contains(path[0]),
        forall|a: PanelId, b: PanelId|
            r.contains(a) && #[trigger] links.contains(Link::Filter { from: a, to: b })
                ==> r.contains(b),
        0 <= n < path.len(),
    ensures
        r.contains(path[n]),
    decreases n,
{
    if n > 0 {
        lemma_walk_closed(links, r, path, n - 1);
        assert(hop(links, path, n - 1));
    }
}

/// A filter link whose driver is outside a closed set that holds its
/// driven end closes no cycle.
proof fn lemma_not_closing(links: ISet<Link>, from: PanelId, to: PanelId, r: Seq<PanelId>)
    requires
        r.contains(to),
        forall|a: PanelId, b: PanelId|
            r.contains(a) && #[trigger] links.contains(Link::Filter { from: a, to: b })
                ==> r.contains(b),
        !r.contains(from),
    ensures
        !closes_cycle(links, Link::Filter { from, to }),
{
    hide(filter_path);
    reveal(reaches);
    if reaches(links, to, from) {
        let path = choose|path: Seq<PanelId>| #[trigger]
            filter_path(links, path) && path.first() == to && path.last() == from;
        lemma_path_walk(links, path);
        lemma_walk_closed(links, r, path, path.len() - 1);
    }
}

/// WF-11, LT-17: when no filter link closes a cycle, the filter links form
/// no cycle.
proof fn lemma_no_closing_link(links: ISet<Link>, ls: Seq<Link>)
    requires
        links == seq_set(ls),
        forall|j: int| 0 <= j < ls.len() ==> !closes_cycle(links, #[trigger] ls[j]),
    ensures
        filter_acyclic(links),
{
    hide(filter_path);
    reveal(filter_acyclic);
    reveal(reaches);
    assert forall|path: Seq<PanelId>| #[trigger] filter_path(links, path) implies path.first()
        != path.last() by {
        if path.first() == path.last() {
            lemma_path_walk(links, path);
            // The first link of the path closes a cycle: the rest of the
            // path leads from its driven end back to its driver.
            let l = Link::Filter { from: path[0], to: path[1] };
            assert(hop(links, path, 0));
            assert(ls.contains(l));
            let j = choose|j: int| 0 <= j < ls.len() && ls[j] == l;
            if path[0] != path[1] {
                let rest = path.skip(1);
                assert forall|i: int| 0 <= i < rest.len() - 1 implies #[trigger] hop(
                    links,
                    rest,
                    i,
                ) by {
                    assert(hop(links, path, i + 1));
                    assert(rest[i] == path[i + 1] && rest[i + 1] == path[i + 1 + 1]);
                }
                assert(rest.len() >= 2) by {
                    if rest.len() < 2 {
                        assert(path.len() == 2);
                        assert(path.last() == path[1]);
                    }
                }
                lemma_path_walk(links, rest);
                assert(filter_path(links, rest) && rest.first() == path[1] && rest.last()
                    == path[0]);
                assert(reaches(links, path[1], path[0]));
            }
            assert(closes_cycle(links, ls[j]));
        }
    }
}

} // verus!
