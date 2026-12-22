// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The edits of the link graph (LT-17, LT-24): `link`, `unlink`,
//! `clear_links` and `clear_incoming`, and `pin_preview` and `filters_for`.
//!
//! A link is checked when it is made: a target link needs a navigation
//! panel or a timeline as its source and a tab group other than the
//! source's own as its target, and a filter link must not close a cycle.
//! The cycle check computes the panels reached from the link's driven end
//! and is proved to answer exactly whether the new edge would close a
//! cycle.
use super::arena::Arena;
#[cfg(verus_only)]
use super::edit::*;
use super::model::LayoutModel;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::open::*;
#[cfg(verus_only)]
use super::repair::*;
#[cfg(verus_only)]
use super::util::*;
use super::util::{get, index_of_panel};
#[cfg(verus_only)]
use super::*;
use super::{
    ClosedPanel, EditError, Layout, Link, NodeId, OpenedAs, PanelAccounts, PanelId, PanelRole,
};
use vstd::prelude::*;

verus! {

/// What the shell says about the two views a filter link would join
/// (LT-24). The layout does not see view kinds, so the shell names the
/// case; the layout decides.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FilterPair {
    /// The views do not support this pair.
    Unsupported,
    /// The driver is an account list: it cannot filter a panel bound to
    /// one account.
    ByAccount,
    /// Any other pair the views support.
    Supported,
}

/// One step of a walk along filter links: `path[i]` filters `path[i + 1]`.
pub open spec fn hop(links: ISet<Link>, path: Seq<PanelId>, i: int) -> bool {
    links.contains(Link::Filter { from: path[i], to: path[i + 1] })
}

/// A walk along filter links: each panel filters the next. Unlike
/// [`filter_path`], a walk may be a single panel.
pub open spec fn filter_walk(links: ISet<Link>, path: Seq<PanelId>) -> bool {
    forall|i: int| 0 <= i < path.len() - 1 ==> #[trigger] hop(links, path, i)
}

/// Panel `b` is reached from panel `a` along one or more filter links.
#[verifier::opaque]
pub open spec fn reaches(links: ISet<Link>, a: PanelId, b: PanelId) -> bool {
    exists|path: Seq<PanelId>| #[trigger]
        filter_path(links, path) && path.first() == a && path.last() == b
}

/// The panel that link `l` leads to from panel `a`, when `l` is a filter
/// link that `a` drives.
pub open spec fn steps(l: Link, a: PanelId) -> Option<PanelId> {
    match l {
        Link::Filter { from, to } => if from == a {
            Some(to)
        } else {
            None
        },
        Link::Target { .. } => None,
    }
}

/// The links after `from`'s target link is set to `to`: its previous
/// target link, if any, is replaced (LT-24).
pub open spec fn retargeted(links: ISet<Link>, from: PanelId, to: NodeId) -> ISet<Link> {
    ISet::new(
        |l: Link| (links.contains(l) && !targets_from(l, from)) || l == (Link::Target { from, to }),
    )
}

/// The panel records after `opener`'s preview ends: the panel that was its
/// preview stays, without the mark (LT-20).
pub open spec fn preview_ended(m: LayoutModel, opener: PanelId) -> IMap<PanelId, PanelInfoModel> {
    match marked_by(m, opener, OpenedAs::Preview) {
        Some(u) => m.info.insert(u, PanelInfoModel { opened_by: None, ..m.info[u] }),
        None => m.info,
    }
}

/// The views forbid the filter link (LT-24): the pair is not supported, or
/// an account list would drive a panel bound to one account.
pub open spec fn incompatible(m: LayoutModel, to: PanelId, pair: FilterPair) -> bool {
    pair is Unsupported || (pair is ByAccount && m.info[to].facts.accounts is One)
}

/// LT-24, LT-17: the link may be made. A target link's source is a live
/// navigation panel or timeline, and its target a live tab group other
/// than the one that holds the source (WF-16). A filter link's ends are
/// live, its driver is a navigation panel, the views support the pair,
/// and with it the filter links still form no cycle.
pub open spec fn link_allowed(m: LayoutModel, l: Link, pair: FilterPair) -> bool {
    match l {
        Link::Target { from, to } => {
            &&& m.info.contains_key(from)
            &&& (m.info[from].facts.role is Navigation || m.info[from].facts.role is Timeline)
            &&& m.is_group(to)
            &&& m.info[from].group != to
        },
        Link::Filter { from, to } => {
            &&& m.info.contains_key(from)
            &&& m.info.contains_key(to)
            &&& m.info[from].facts.role is Navigation
            &&& filter_acyclic(m.links.insert(l))
            &&& !incompatible(m, to, pair)
        },
    }
}

/// What `link(l)` does (LT-24): only the link set changes, and for a target
/// link the source's preview ends. A target link replaces its source's
/// previous one.
pub open spec fn link_post(m: LayoutModel, m2: LayoutModel, l: Link) -> bool {
    match l {
        Link::Target { from, to } => m2 == (LayoutModel {
            links: retargeted(m.links, from, to),
            info: preview_ended(m, from),
            ..m
        }),
        Link::Filter { .. } => m2 == (LayoutModel { links: m.links.insert(l), ..m }),
    }
}

/// Why `link` was refused (LT-17, LT-24). `Cycle` is returned exactly when
/// the new filter edge would close a cycle.
pub open spec fn link_err(m: LayoutModel, l: Link, pair: FilterPair, e: EditError) -> bool {
    match l {
        Link::Target { from, to } => if !m.info.contains_key(from) {
            e is Stale
        } else if !(m.info[from].facts.role is Navigation || m.info[from].facts.role is Timeline) {
            e is NotNavigation
        } else if !m.is_group(to) {
            group_err(m, to, e)
        } else {
            e is SelfTarget && m.info[from].group == to
        },
        Link::Filter { from, to } => if !m.info.contains_key(from) || !m.info.contains_key(to) {
            e is Stale
        } else if m.info[from].facts.role !is Navigation {
            e is NotNavigation
        } else if !filter_acyclic(m.links.insert(l)) {
            e is Cycle
        } else {
            e is Incompatible && incompatible(m, to, pair)
        },
    }
}

/// What `unlink(l)` does (LT-24): the link leaves the set, and when it was
/// a target link its source's preview ends. Nothing else changes.
pub open spec fn unlink_post(m: LayoutModel, m2: LayoutModel, l: Link) -> bool {
    m2 == (LayoutModel {
        links: m.links.remove(l),
        info: match l {
            Link::Target { from, .. } => preview_ended(m, from),
            Link::Filter { .. } => m.info,
        },
        ..m
    })
}

/// Panel `p` is an end of link `l`: its source, or the panel it filters.
pub open spec fn touches(l: Link, p: PanelId) -> bool {
    match l {
        Link::Target { from, .. } => from == p,
        Link::Filter { from, to } => from == p || to == p,
    }
}

/// What `clear_links(p)` does (LT-24): `p`'s links are removed and no
/// other, and when `p` had a target link its preview ends.
pub open spec fn clear_links_post(m: LayoutModel, m2: LayoutModel, p: PanelId) -> bool {
    m2 == (LayoutModel {
        links: ISet::new(|l: Link| m.links.contains(l) && !touches(l, p)),
        info: if link_target(m, p) is Some {
            preview_ended(m, p)
        } else {
            m.info
        },
        ..m
    })
}

/// Panel `x` is the preview of a panel whose target link names group `g`.
pub open spec fn previews_into(m: LayoutModel, x: PanelId, g: NodeId) -> bool {
    match m.info[x].opened_by {
        Some((n, OpenedAs::Preview)) => m.links.contains(Link::Target { from: n, to: g }),
        _ => false,
    }
}

/// What `clear_incoming(g)` does (LT-24): exactly the target links whose
/// target is `g` are removed, and the previews of their sources end.
pub open spec fn clear_incoming_post(m: LayoutModel, m2: LayoutModel, g: NodeId) -> bool {
    &&& m2 == (LayoutModel {
        links: ISet::new(|l: Link| m.links.contains(l) && !(l is Target && l->Target_to == g)),
        info: m2.info,
        ..m
    })
    &&& m2.info.dom() == m.info.dom()
    &&& forall|x: PanelId| #[trigger]
        m.info.contains_key(x) ==> m2.info[x] == (if previews_into(m, x, g) {
            PanelInfoModel { opened_by: None, ..m.info[x] }
        } else {
            m.info[x]
        })
}

/// A set of links meets WF-11 and WF-16 in arrangement `m`.
pub open spec fn links_fit(m: LayoutModel, links: ISet<Link>) -> bool {
    &&& forall|l: Link| #[trigger] links.contains(l) ==> m.link_ok(l)
    &&& target_unique(links)
    &&& filter_acyclic(links)
}

/// Whether two links are the same.
fn same_link(a: Link, b: Link) -> (r: bool)
    ensures
        r == (a == b),
{
    match (a, b) {
        (Link::Target { from: f1, to: t1 }, Link::Target { from: f2, to: t2 }) => f1.same(f2)
            && t1.same(t2),
        (Link::Filter { from: f1, to: t1 }, Link::Filter { from: f2, to: t2 }) => f1.same(f2)
            && t1.same(t2),
        _ => false,
    }
}

/// Whether `l` is one of `ls`.
fn has_link(ls: &Vec<Link>, l: Link) -> (r: bool)
    ensures
        r == ls@.contains(l),
{
    let mut k: usize = 0;
    while k < ls.len()
        invariant
            k <= ls@.len(),
            forall|j: int| 0 <= j < k ==> ls@[j] != l,
        decreases ls@.len() - k,
    {
        if same_link(get(ls, k), l) {
            return true;
        }
        k += 1;
    }
    false
}

impl Arena {
    /// Replaces the link set by one that meets WF-11 and WF-16.
    fn replace_links(&mut self, links: Vec<Link>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            links_fit(old(self)@, seq_set(links@)),
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.wf(),
            final(self)@ == (LayoutModel { links: seq_set(links@), ..old(self)@ }),
    {
        let ghost m = self@;
        self.set_links(links);
        proof {
            lemma_frame(m, self@);
            assert(self@.links_wf()) by {
                reveal(LayoutModel::links_wf);
            }
        }
    }

    /// Ends `opener`'s preview, if it has one (LT-20): the panel stays,
    /// without the mark.
    fn end_preview_of(&mut self, opener: PanelId)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.wf(),
            final(self)@ == (LayoutModel { info: preview_ended(old(self)@, opener), ..old(self)@ }),
    {
        if let Some(u) = self.marked_by_op(opener, OpenedAs::Preview) {
            self.set_mark(u, None);
        }
    }

    /// The panels reached from `start` along filter links, `start` first
    /// (LT-17). The result is closed under the links, and every panel in
    /// it other than `start` is reached from `start`.
    #[expect(
        clippy::collapsible_match,
        reason = "in the guard, the lookup's result would be hidden from the other arm's proof"
    )]
    pub(crate) fn reach_op(&self, start: PanelId) -> (r: Vec<PanelId>)
        requires
            self.repr_ok(),
            self@.links_wf(),
            self@.info.contains_key(start),
        ensures
            r@.len() >= 1,
            r@[0] == start,
            forall|a: PanelId, b: PanelId|
                r@.contains(a) && #[trigger] self@.links.contains(Link::Filter { from: a, to: b })
                    ==> r@.contains(b),
            forall|i: int| 1 <= i < r@.len() ==> reaches(self@.links, start, #[trigger] r@[i]),
    {
        let ghost m = self@;
        let ls = self.links();
        let _ids = self.panel_ids();
        let mut out: Vec<PanelId> = Vec::new();
        out.push(start);
        let mut i: usize = 0;
        proof {
            lemma_links_ok(m);
            assert(_ids@.contains(start));
            assert forall|x: PanelId| out@.contains(x) implies _ids@.contains(x) by {
                let j = choose|j: int| 0 <= j < out@.len() && out@[j] == x;
                assert(j == 0);
            }
            lemma_distinct_within(out@, _ids@);
        }
        while i < out.len()
            invariant
                i <= out@.len(),
                1 <= out@.len() <= _ids@.len(),
                out@[0] == start,
                m.links == seq_set(ls@),
                forall|l: Link| #[trigger] m.links.contains(l) ==> m.link_ok(l),
                forall|p: PanelId| _ids@.contains(p) <==> m.info.contains_key(p),
                out@.no_duplicates(),
                forall|j: int| 0 <= j < out@.len() ==> m.info.contains_key(#[trigger] out@[j]),
                forall|j: int| 1 <= j < out@.len() ==> reaches(m.links, start, #[trigger] out@[j]),
                forall|j: int, k: int|
                    0 <= j < i && 0 <= k < ls@.len() && steps(
                        #[trigger] ls@[k],
                        #[trigger] out@[j],
                    ) is Some ==> out@.contains(steps(ls@[k], out@[j]).unwrap()),
            decreases _ids@.len() - i,
        {
            let cur = get(&out, i);
            let mut k: usize = 0;
            while k < ls.len()
                invariant
                    k <= ls@.len(),
                    i < out@.len(),
                    1 <= out@.len() <= _ids@.len(),
                    out@[0] == start,
                    out@[i as int] == cur,
                    m.links == seq_set(ls@),
                    forall|l: Link| #[trigger] m.links.contains(l) ==> m.link_ok(l),
                    forall|p: PanelId| _ids@.contains(p) <==> m.info.contains_key(p),
                    out@.no_duplicates(),
                    forall|j: int| 0 <= j < out@.len() ==> m.info.contains_key(#[trigger] out@[j]),
                    forall|j: int|
                        1 <= j < out@.len() ==> reaches(m.links, start, #[trigger] out@[j]),
                    forall|j: int, k2: int|
                        0 <= j < i && 0 <= k2 < ls@.len() && steps(
                            #[trigger] ls@[k2],
                            #[trigger] out@[j],
                        ) is Some ==> out@.contains(steps(ls@[k2], out@[j]).unwrap()),
                    forall|k2: int|
                        0 <= k2 < k && steps(#[trigger] ls@[k2], cur) is Some ==> out@.contains(
                            steps(ls@[k2], cur).unwrap(),
                        ),
                decreases ls@.len() - k,
            {
                let ghost prev = out@;
                match get(&ls, k) {
                    Link::Filter { from: src, to: dst } if src.same(cur) => {
                        if index_of_panel(&out, dst).is_none() {
                            proof {
                                assert(ls@.contains(ls@[k as int]));
                                assert(m.links.contains(Link::Filter { from: cur, to: dst }));
                                assert(m.link_ok(Link::Filter { from: cur, to: dst }));
                                lemma_reach_step(m.links, start, cur, dst);
                            }
                            out.push(dst);
                            proof {
                                lemma_push_contains(prev, dst);
                                assert(_ids@.contains(dst));
                                assert forall|x: int, y: int|
                                    0 <= x < out@.len() && 0 <= y < out@.len() && x
                                        != y implies out@[x] != out@[y] by {
                                    if x < prev.len() && y < prev.len() {
                                    } else if x < prev.len() {
                                        assert(prev.contains(prev[x]));
                                    } else {
                                        assert(prev.contains(prev[y]));
                                    }
                                }
                                assert forall|x: PanelId| out@.contains(x) implies _ids@.contains(
                                    x,
                                ) by {
                                    if prev.contains(x) {
                                        let j = choose|j: int| 0 <= j < prev.len() && prev[j] == x;
                                        assert(m.info.contains_key(prev[j]));
                                    }
                                }
                                lemma_distinct_within(out@, _ids@);
                            }
                        }
                    },
                    _ => {},
                }
                proof {
                    assert forall|x: PanelId| prev.contains(x) implies out@.contains(x) by {
                        if out@.len() > prev.len() {
                            lemma_push_contains(prev, out@.last());
                            assert(out@ =~= prev.push(out@.last()));
                        }
                    }
                }
                k += 1;
            }
            i += 1;
        }
        proof {
            assert forall|x: PanelId, b: PanelId|
                out@.contains(x) && #[trigger] m.links.contains(
                    Link::Filter { from: x, to: b },
                ) implies out@.contains(b) by {
                let j = choose|j: int| 0 <= j < out@.len() && out@[j] == x;
                let l = Link::Filter { from: x, to: b };
                assert(ls@.contains(l));
                let k = choose|k: int| 0 <= k < ls@.len() && ls@[k] == l;
                assert(steps(ls@[k], out@[j]) == Some(b));
            }
        }
        out
    }

    /// `link`: makes a target link or a filter link (LT-17, LT-24).
    pub(crate) fn link_op(&mut self, l: Link, pair: FilterPair) -> (r: Result<(), EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(()) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& link_allowed(old(self)@, l, pair)
                    &&& link_post(old(self)@, final(self)@, l)
                },
                Err(e) => !link_allowed(old(self)@, l, pair) && link_err(old(self)@, l, pair, e),
            },
    {
        let ghost m = self@;
        let ls = self.links();
        proof {
            lemma_links_ok(m);
        }
        match l {
            Link::Target { from, to } => {
                if !self.has_panel(from) {
                    return Err(EditError::Stale);
                }
                if !matches!(
                    self.panel_facts(from).role,
                    PanelRole::Navigation | PanelRole::Timeline
                ) {
                    return Err(EditError::NotNavigation);
                }
                match self.check_group(to) {
                    Ok(()) => {},
                    Err(e) => {
                        return Err(e);
                    },
                }
                if self.panel_group(from).same(to) {
                    return Err(EditError::SelfTarget);
                }
                let mut out: Vec<Link> = Vec::new();
                let mut k: usize = 0;
                while k < ls.len()
                    invariant
                        k <= ls@.len(),
                        forall|x: Link|
                            out@.contains(x) <==> exists|j: int|
                                0 <= j < k && #[trigger] ls@[j] == x && !targets_from(x, from),
                    decreases ls@.len() - k,
                {
                    let x = get(&ls, k);
                    let ghost prev = out@;
                    let drop = match x {
                        Link::Target { from: f, .. } => f.same(from),
                        Link::Filter { .. } => false,
                    };
                    if !drop {
                        out.push(x);
                        proof {
                            lemma_push_contains(prev, x);
                        }
                    }
                    proof {
                        assert forall|y: Link|
                            out@.contains(y) <==> exists|j: int|
                                0 <= j < k + 1 && #[trigger] ls@[j] == y && !targets_from(
                                    y,
                                    from,
                                ) by {
                            if out@.contains(y) {
                                if prev.contains(y) {
                                    let j = choose|j: int|
                                        0 <= j < k && #[trigger] ls@[j] == y && !targets_from(
                                            y,
                                            from,
                                        );
                                    assert(0 <= j < k + 1);
                                } else {
                                    assert(ls@[k as int] == y);
                                }
                            }
                            if exists|j: int|
                                0 <= j < k + 1 && #[trigger] ls@[j] == y && !targets_from(y, from) {
                                let j = choose|j: int|
                                    0 <= j < k + 1 && #[trigger] ls@[j] == y && !targets_from(
                                        y,
                                        from,
                                    );
                                if j < k {
                                    assert(prev.contains(y));
                                }
                            }
                        }
                    }
                    k += 1;
                }
                let ghost kept = out@;
                out.push(l);
                proof {
                    lemma_push_contains(kept, l);
                    let want = retargeted(m.links, from, to);
                    assert forall|x: Link| seq_set(out@).contains(x) <==> want.contains(x) by {
                        if kept.contains(x) {
                            let j = choose|j: int|
                                0 <= j < ls@.len() && #[trigger] ls@[j] == x && !targets_from(
                                    x,
                                    from,
                                );
                            assert(ls@.contains(ls@[j]));
                        }
                        if m.links.contains(x) && !targets_from(x, from) {
                            assert(ls@.contains(x));
                            let j = choose|j: int| 0 <= j < ls@.len() && ls@[j] == x;
                            assert(ls@[j] == x && !targets_from(x, from));
                        }
                    }
                    assert(seq_set(out@) =~= want);
                    lemma_retarget_fits(m, from, to);
                }
                self.replace_links(out);
                let ghost m1 = self@;
                proof {
                    lemma_preview_same(m, m1, from);
                }
                self.end_preview_of(from);
                Ok(())
            },
            Link::Filter { from, to } => {
                if !self.has_panel(from) || !self.has_panel(to) {
                    return Err(EditError::Stale);
                }
                if !matches!(self.panel_facts(from).role, PanelRole::Navigation) {
                    return Err(EditError::NotNavigation);
                }
                let reached = self.reach_op(to);
                let cycle = from.same(to) || index_of_panel(&reached, from).is_some();
                if cycle {
                    proof {
                        if from != to {
                            let j = choose|j: int| 0 <= j < reached@.len() && reached@[j] == from;
                            assert(reaches(m.links, to, reached@[j]));
                        }
                        lemma_cycle_added(m.links, from, to);
                    }
                    return Err(EditError::Cycle);
                }
                proof {
                    lemma_no_cycle_added(m.links, from, to, reached@);
                }
                let unsupported = matches!(pair, FilterPair::Unsupported);
                let one_account = matches!(pair, FilterPair::ByAccount)
                    && matches!(
                    self.panel_facts(to).accounts,
                    PanelAccounts::One(_)
                );
                if unsupported || one_account {
                    return Err(EditError::Incompatible);
                }
                let mut out = ls;
                if !has_link(&out, l) {
                    let ghost prev = out@;
                    out.push(l);
                    proof {
                        lemma_push_contains(prev, l);
                    }
                }
                proof {
                    assert(seq_set(out@) =~= m.links.insert(l));
                    lemma_filter_fits(m, from, to);
                }
                self.replace_links(out);
                Ok(())
            },
        }
    }

    /// `unlink`: removes a link (LT-24).
    pub(crate) fn unlink_op(&mut self, l: Link) -> (r: Result<(), EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(()) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& old(self)@.links.contains(l)
                    &&& unlink_post(old(self)@, final(self)@, l)
                },
                Err(e) => e is Stale && !old(self)@.links.contains(l),
            },
    {
        let ghost m = self@;
        let ls = self.links();
        if !has_link(&ls, l) {
            return Err(EditError::Stale);
        }
        let out = Self::links_without(&ls, l, Ghost(m));
        self.replace_links(out);
        let ghost m1 = self@;
        if let Link::Target { from, .. } = l {
            proof {
                lemma_preview_same(m, m1, from);
            }
            self.end_preview_of(from);
        }
        Ok(())
    }

    /// The links of `ls` other than `l`.
    fn links_without(ls: &Vec<Link>, l: Link, Ghost(m): Ghost<LayoutModel>) -> (out: Vec<Link>)
        requires
            m.wf(),
            m.links == seq_set(ls@),
        ensures
            seq_set(out@) == m.links.remove(l),
            links_fit(m, seq_set(out@)),
    {
        let mut out: Vec<Link> = Vec::new();
        let mut k: usize = 0;
        while k < ls.len()
            invariant
                k <= ls@.len(),
                forall|x: Link|
                    out@.contains(x) <==> exists|j: int|
                        0 <= j < k && #[trigger] ls@[j] == x && x != l,
            decreases ls@.len() - k,
        {
            let x = get(ls, k);
            let ghost prev = out@;
            if !same_link(x, l) {
                out.push(x);
                proof {
                    lemma_push_contains(prev, x);
                }
            }
            proof {
                assert forall|y: Link|
                    out@.contains(y) <==> exists|j: int|
                        0 <= j < k + 1 && #[trigger] ls@[j] == y && y != l by {
                    if out@.contains(y) {
                        if prev.contains(y) {
                            let j = choose|j: int| 0 <= j < k && #[trigger] ls@[j] == y && y != l;
                            assert(0 <= j < k + 1);
                        } else {
                            assert(ls@[k as int] == y);
                        }
                    }
                    if exists|j: int| 0 <= j < k + 1 && #[trigger] ls@[j] == y && y != l {
                        let j = choose|j: int| 0 <= j < k + 1 && #[trigger] ls@[j] == y && y != l;
                        if j < k {
                            assert(prev.contains(y));
                        }
                    }
                }
            }
            k += 1;
        }
        proof {
            let want = m.links.remove(l);
            assert forall|x: Link| seq_set(out@).contains(x) <==> want.contains(x) by {
                if out@.contains(x) {
                    let j = choose|j: int| 0 <= j < ls@.len() && #[trigger] ls@[j] == x && x != l;
                    assert(ls@.contains(ls@[j]));
                }
                if m.links.contains(x) && x != l {
                    assert(ls@.contains(x));
                    let j = choose|j: int| 0 <= j < ls@.len() && ls@[j] == x;
                    assert(ls@[j] == x && x != l);
                }
            }
            assert(seq_set(out@) =~= want);
            lemma_subset_fits(m, want);
        }
        out
    }

    /// `clear_links`: removes every link panel `p` is an end of (LT-24).
    /// Returns whether any link was removed.
    pub(crate) fn clear_links_op(&mut self, p: PanelId) -> (r: Result<bool, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(changed) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& old(self)@.info.contains_key(p)
                    &&& clear_links_post(old(self)@, final(self)@, p)
                    &&& changed == (final(self)@.links != old(self)@.links)
                    &&& !changed ==> final(self)@ == old(self)@
                },
                Err(e) => e is Stale && !old(self)@.info.contains_key(p),
            },
    {
        let ghost m = self@;
        if !self.has_panel(p) {
            return Err(EditError::Stale);
        }
        let ls = self.links();
        let had_target = self.link_target_op(p).is_some();
        let mut out: Vec<Link> = Vec::new();
        let mut changed = false;
        let mut k: usize = 0;
        while k < ls.len()
            invariant
                k <= ls@.len(),
                forall|x: Link|
                    out@.contains(x) <==> exists|j: int|
                        0 <= j < k && #[trigger] ls@[j] == x && !touches(x, p),
                changed <==> exists|j: int| 0 <= j < k && touches(#[trigger] ls@[j], p),
            decreases ls@.len() - k,
        {
            let x = get(&ls, k);
            let ghost prev = out@;
            let hit = match x {
                Link::Target { from, .. } => from.same(p),
                Link::Filter { from, to } => from.same(p) || to.same(p),
            };
            if hit {
                changed = true;
            } else {
                out.push(x);
                proof {
                    lemma_push_contains(prev, x);
                }
            }
            proof {
                assert forall|y: Link|
                    out@.contains(y) <==> exists|j: int|
                        0 <= j < k + 1 && #[trigger] ls@[j] == y && !touches(y, p) by {
                    if out@.contains(y) {
                        if prev.contains(y) {
                            let j = choose|j: int|
                                0 <= j < k && #[trigger] ls@[j] == y && !touches(y, p);
                            assert(0 <= j < k + 1);
                        } else {
                            assert(ls@[k as int] == y);
                        }
                    }
                    if exists|j: int| 0 <= j < k + 1 && #[trigger] ls@[j] == y && !touches(y, p) {
                        let j = choose|j: int|
                            0 <= j < k + 1 && #[trigger] ls@[j] == y && !touches(y, p);
                        if j < k {
                            assert(prev.contains(y));
                        }
                    }
                }
                if hit {
                    assert(touches(ls@[k as int], p));
                } else if changed {
                    let j = choose|j: int| 0 <= j < k && touches(#[trigger] ls@[j], p);
                    assert(0 <= j < k + 1);
                }
            }
            k += 1;
        }
        proof {
            let want = ISet::new(|l: Link| m.links.contains(l) && !touches(l, p));
            assert forall|x: Link| seq_set(out@).contains(x) <==> want.contains(x) by {
                if out@.contains(x) {
                    let j = choose|j: int|
                        0 <= j < ls@.len() && #[trigger] ls@[j] == x && !touches(x, p);
                    assert(ls@.contains(ls@[j]));
                }
                if m.links.contains(x) && !touches(x, p) {
                    assert(ls@.contains(x));
                    let j = choose|j: int| 0 <= j < ls@.len() && ls@[j] == x;
                    assert(ls@[j] == x && !touches(x, p));
                }
            }
            assert(seq_set(out@) =~= want);
            lemma_subset_fits(m, want);
            if changed {
                let j = choose|j: int| 0 <= j < ls@.len() && touches(#[trigger] ls@[j], p);
                assert(ls@.contains(ls@[j]));
                assert(m.links.contains(ls@[j]) && !want.contains(ls@[j]));
            } else {
                assert forall|x: Link| m.links.contains(x) implies want.contains(x) by {
                    assert(ls@.contains(x));
                    let j = choose|j: int| 0 <= j < ls@.len() && ls@[j] == x;
                    assert(!touches(ls@[j], p));
                }
                assert(want =~= m.links);
                // No target link of `p` was there to remove.
                assert(link_target(m, p) is None) by {
                    if link_target(m, p) is Some {
                        let t = link_target(m, p).unwrap();
                        assert(m.links.contains(Link::Target { from: p, to: t }));
                        assert(touches(Link::Target { from: p, to: t }, p));
                    }
                }
            }
        }
        if changed {
            self.replace_links(out);
            let ghost m1 = self@;
            if had_target {
                proof {
                    lemma_preview_same(m, m1, p);
                }
                self.end_preview_of(p);
            }
        }
        Ok(changed)
    }

    /// `clear_incoming`: removes the target links whose target is tab group
    /// `g` (LT-24). Returns whether any link was removed.
    pub(crate) fn clear_incoming_op(&mut self, g: NodeId) -> (r: Result<bool, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(changed) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& old(self)@.is_group(g)
                    &&& clear_incoming_post(old(self)@, final(self)@, g)
                    &&& changed == (final(self)@.links != old(self)@.links)
                    &&& !changed ==> final(self)@ == old(self)@
                },
                Err(e) => group_err(old(self)@, g, e),
            },
    {
        let ghost m = self@;
        match self.check_group(g) {
            Ok(()) => {},
            Err(e) => {
                return Err(e);
            },
        }
        let ls = self.links();
        let mut out: Vec<Link> = Vec::new();
        let mut changed = false;
        let mut k: usize = 0;
        while k < ls.len()
            invariant
                k <= ls@.len(),
                forall|x: Link|
                    out@.contains(x) <==> exists|j: int|
                        0 <= j < k && #[trigger] ls@[j] == x && !(x is Target && x->Target_to == g),
                changed <==> exists|j: int|
                    0 <= j < k && (#[trigger] ls@[j]) is Target && ls@[j]->Target_to == g,
            decreases ls@.len() - k,
        {
            let x = get(&ls, k);
            let ghost prev = out@;
            let hit = match x {
                Link::Target { to, .. } => to.same(g),
                Link::Filter { .. } => false,
            };
            if hit {
                changed = true;
            } else {
                out.push(x);
                proof {
                    lemma_push_contains(prev, x);
                }
            }
            proof {
                assert forall|y: Link|
                    out@.contains(y) <==> exists|j: int|
                        0 <= j < k + 1 && #[trigger] ls@[j] == y && !(y is Target && y->Target_to
                            == g) by {
                    if out@.contains(y) {
                        if prev.contains(y) {
                            let j = choose|j: int|
                                0 <= j < k && #[trigger] ls@[j] == y && !(y is Target
                                    && y->Target_to == g);
                            assert(0 <= j < k + 1);
                        } else {
                            assert(ls@[k as int] == y);
                        }
                    }
                    if exists|j: int|
                        0 <= j < k + 1 && #[trigger] ls@[j] == y && !(y is Target && y->Target_to
                            == g) {
                        let j = choose|j: int|
                            0 <= j < k + 1 && #[trigger] ls@[j] == y && !(y is Target
                                && y->Target_to == g);
                        if j < k {
                            assert(prev.contains(y));
                        }
                    }
                }
                if hit {
                    assert(ls@[k as int] is Target && ls@[k as int]->Target_to == g);
                } else if changed {
                    let j = choose|j: int|
                        0 <= j < k && (#[trigger] ls@[j]) is Target && ls@[j]->Target_to == g;
                    assert(0 <= j < k + 1);
                }
            }
            k += 1;
        }
        let ghost want = ISet::new(
            |l: Link| m.links.contains(l) && !(l is Target && l->Target_to == g),
        );
        proof {
            assert forall|x: Link| seq_set(out@).contains(x) <==> want.contains(x) by {
                if out@.contains(x) {
                    let j = choose|j: int|
                        0 <= j < ls@.len() && #[trigger] ls@[j] == x && !(x is Target
                            && x->Target_to == g);
                    assert(ls@.contains(ls@[j]));
                }
                if m.links.contains(x) && !(x is Target && x->Target_to == g) {
                    assert(ls@.contains(x));
                    let j = choose|j: int| 0 <= j < ls@.len() && ls@[j] == x;
                    assert(ls@[j] == x);
                }
            }
            assert(seq_set(out@) =~= want);
            lemma_subset_fits(m, want);
            if changed {
                let j = choose|j: int|
                    0 <= j < ls@.len() && (#[trigger] ls@[j]) is Target && ls@[j]->Target_to == g;
                assert(ls@.contains(ls@[j]));
                assert(m.links.contains(ls@[j]) && !want.contains(ls@[j]));
            } else {
                assert forall|x: Link| m.links.contains(x) implies want.contains(x) by {
                    assert(ls@.contains(x));
                    let j = choose|j: int| 0 <= j < ls@.len() && ls@[j] == x;
                    assert(!(ls@[j] is Target && ls@[j]->Target_to == g));
                }
                assert(want =~= m.links);
            }
        }
        if !changed {
            proof {
                assert forall|x: PanelId| #[trigger] m.info.contains_key(x) implies !previews_into(
                    m,
                    x,
                    g,
                ) by {
                    if previews_into(m, x, g) {
                        let n = m.info[x].opened_by.unwrap().0;
                        assert(want.contains(Link::Target { from: n, to: g }));
                    }
                }
            }
            return Ok(false);
        }
        // The previews of the sources end: their target link has changed.

        let ids = self.panel_ids();
        let mut at: usize = 0;
        let ghost aged_from_993 = *self;
        while at < ids.len()
            invariant
                self.aged(aged_from_993),
                at <= ids@.len(),
                self.repr_ok(),
                m.wf(),
                m.links == seq_set(ls@),
                ids@.no_duplicates(),
                forall|panel: PanelId| ids@.contains(panel) <==> m.info.contains_key(panel),
                self@ == (LayoutModel { info: self@.info, ..m }),
                self@.info.dom() == m.info.dom(),
                forall|panel: PanelId| #[trigger]
                    m.info.contains_key(panel) ==> self@.info[panel] == (if ids@.take(
                        at as int,
                    ).contains(panel) && previews_into(m, panel, g) {
                        PanelInfoModel { opened_by: None, ..m.info[panel] }
                    } else {
                        m.info[panel]
                    }),
            decreases ids@.len() - at,
        {
            let panel = get(&ids, at);
            proof {
                assert(ids@.contains(ids@[at as int]));
                lemma_push_contains(ids@.take(at as int), panel);
                assert(ids@.take(at as int + 1) =~= ids@.take(at as int).push(panel));
                if ids@.take(at as int).contains(panel) {
                    let y = choose|y: int|
                        0 <= y < ids@.take(at as int).len() && ids@.take(at as int)[y] == panel;
                    assert(ids@[y] == ids@[at as int]);
                }
            }
            let hit = match self.panel_mark(panel) {
                Some((n, OpenedAs::Preview)) => has_link(&ls, Link::Target { from: n, to: g }),
                _ => false,
            };
            proof {
                assert(hit == previews_into(m, panel, g));
            }
            if hit {
                self.table_set_mark(panel, None);
                proof {
                    assert(self@.info.dom() =~= m.info.dom());
                }
            }
            at += 1;
        }
        proof {
            assert(ids@.take(ids@.len() as int) =~= ids@);
            assert(info_kept(m, self@));
            super::local::lemma_wf_marks(m, self@);
        }
        let ghost m1 = self@;
        proof {
            assert forall|l: Link| #[trigger] want.contains(l) implies m1.link_ok(l) by {
                lemma_links_ok(m1);
            }
        }
        self.replace_links(out);
        Ok(true)
    }

    /// `pin_preview`: ends panel `p`'s preview or thread mark (LT-20,
    /// LT-30).
    pub(crate) fn pin_preview_op(&mut self, p: PanelId) -> (r: Result<(), EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(()) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& old(self)@.info.contains_key(p)
                    &&& final(self)@ == (LayoutModel {
                        info: old(self)@.info.insert(
                            p,
                            PanelInfoModel { opened_by: None, ..old(self)@.info[p] },
                        ),
                        ..old(self)@
                    })
                },
                Err(e) => e is Stale && !old(self)@.info.contains_key(p),
            },
    {
        if !self.has_panel(p) {
            return Err(EditError::Stale);
        }
        self.set_mark(p, None);
        Ok(())
    }

    /// `filters_for`: the panels whose selection filters panel `p`.
    #[expect(
        clippy::collapsible_match,
        reason = "in the guard, the lookup's result would be hidden from the other arm's proof"
    )]
    pub(crate) fn filters_for_op(&self, p: PanelId) -> (r: Vec<PanelId>)
        ensures
            r@.no_duplicates(),
            forall|d: PanelId|
                r@.contains(d) <==> self@.links.contains(Link::Filter { from: d, to: p }),
    {
        let ghost m = self@;
        let ls = self.links();
        let mut out: Vec<PanelId> = Vec::new();
        let mut k: usize = 0;
        while k < ls.len()
            invariant
                k <= ls@.len(),
                out@.no_duplicates(),
                forall|d: PanelId|
                    out@.contains(d) <==> exists|j: int|
                        0 <= j < k && #[trigger] ls@[j] == (Link::Filter { from: d, to: p }),
            decreases ls@.len() - k,
        {
            let ghost prev = out@;
            match get(&ls, k) {
                Link::Filter { from, to } if to.same(p) => {
                    if index_of_panel(&out, from).is_none() {
                        out.push(from);
                        proof {
                            lemma_push_contains(prev, from);
                        }
                    }
                },
                _ => {},
            }
            proof {
                assert forall|d: PanelId|
                    out@.contains(d) <==> exists|j: int|
                        0 <= j < k + 1 && #[trigger] ls@[j] == (Link::Filter {
                            from: d,
                            to: p,
                        }) by {
                    if out@.contains(d) {
                        if prev.contains(d) {
                            let j = choose|j: int|
                                0 <= j < k && #[trigger] ls@[j] == (Link::Filter {
                                    from: d,
                                    to: p,
                                });
                            assert(0 <= j < k + 1);
                        } else {
                            assert(ls@[k as int] == (Link::Filter { from: d, to: p }));
                        }
                    }
                    if exists|j: int|
                        0 <= j < k + 1 && #[trigger] ls@[j] == (Link::Filter { from: d, to: p }) {
                        let j = choose|j: int|
                            0 <= j < k + 1 && #[trigger] ls@[j] == (Link::Filter {
                                from: d,
                                to: p,
                            });
                        if j < k {
                            assert(prev.contains(d));
                        }
                    }
                }
            }
            k += 1;
        }
        proof {
            assert forall|d: PanelId|
                out@.contains(d) <==> m.links.contains(Link::Filter { from: d, to: p }) by {
                let l = Link::Filter { from: d, to: p };
                if out@.contains(d) {
                    let j = choose|j: int| 0 <= j < ls@.len() && #[trigger] ls@[j] == l;
                    assert(ls@.contains(ls@[j]));
                }
                if m.links.contains(l) {
                    assert(ls@.contains(l));
                    let j = choose|j: int| 0 <= j < ls@.len() && ls@[j] == l;
                    assert(ls@[j] == l);
                }
            }
        }
        out
    }
}

/// A sequence without duplicates, all of whose elements are in another
/// sequence, is no longer than it.
pub(crate) proof fn lemma_distinct_within<T>(a: Seq<T>, b: Seq<T>)
    requires
        a.no_duplicates(),
        forall|x: T| a.contains(x) ==> b.contains(x),
    ensures
        a.len() <= b.len(),
{
    a.unique_seq_to_set();
    b.lemma_cardinality_of_set();
    a.to_set_ensures();
    b.to_set_ensures();
    assert(a.to_set().subset_of(b.to_set()));
    vstd::set_lib::lemma_len_subset(a.to_set(), b.to_set());
}

/// A path of filter links is a walk of two or more panels.
pub(crate) proof fn lemma_path_walk(links: ISet<Link>, path: Seq<PanelId>)
    ensures
        filter_path(links, path) <==> path.len() >= 2 && filter_walk(links, path),
{
    if filter_path(links, path) {
        assert forall|i: int| 0 <= i < path.len() - 1 implies #[trigger] hop(links, path, i) by {
            let x = path[i];
        }
    }
    if path.len() >= 2 && filter_walk(links, path) {
        assert forall|i: int| #![trigger path[i]] 0 <= i < path.len() - 1 implies links.contains(
            Link::Filter { from: path[i], to: path[i + 1] },
        ) by {
            assert(hop(links, path, i));
        }
    }
}

/// One more filter link extends a walk from `start`.
proof fn lemma_reach_step(links: ISet<Link>, start: PanelId, a: PanelId, b: PanelId)
    requires
        a == start || reaches(links, start, a),
        links.contains(Link::Filter { from: a, to: b }),
    ensures
        reaches(links, start, b),
{
    hide(filter_path);
    reveal(reaches);
    if a == start {
        let path = seq![start, b];
        assert forall|i: int| 0 <= i < path.len() - 1 implies #[trigger] hop(links, path, i) by {
            assert(i == 0);
            assert(path[0] == start && path[1] == b);
        }
        lemma_path_walk(links, path);
        assert(filter_path(links, path) && path.first() == start && path.last() == b);
    } else {
        let w = choose|path: Seq<PanelId>| #[trigger]
            filter_path(links, path) && path.first() == start && path.last() == a;
        lemma_path_walk(links, w);
        let path = w.push(b);
        assert forall|i: int| 0 <= i < path.len() - 1 implies #[trigger] hop(links, path, i) by {
            if i < w.len() - 1 {
                assert(hop(links, w, i));
                assert(path[i] == w[i] && path[i + 1] == w[i + 1]);
            } else {
                assert(path[i] == w.last() && path[i + 1] == b);
            }
        }
        lemma_path_walk(links, path);
        assert(filter_path(links, path) && path.first() == start && path.last() == b);
    }
}

/// A walk that starts inside a set closed under the old links, which does
/// not hold `from`, stays inside it and uses old links only.
proof fn lemma_walk_stays(
    links: ISet<Link>,
    from: PanelId,
    to: PanelId,
    r: Seq<PanelId>,
    path: Seq<PanelId>,
    n: int,
)
    requires
        filter_walk(links.insert(Link::Filter { from, to }), path),
        path.len() >= 1,
        r.contains(path[0]),
        forall|a: PanelId, b: PanelId|
            r.contains(a) && #[trigger] links.contains(Link::Filter { from: a, to: b })
                ==> r.contains(b),
        !r.contains(from),
        0 <= n < path.len(),
    ensures
        r.contains(path[n]),
        forall|i: int| 0 <= i < n ==> #[trigger] hop(links, path, i),
    decreases n,
{
    if n > 0 {
        lemma_walk_stays(links, from, to, r, path, n - 1);
        assert(hop(links.insert(Link::Filter { from, to }), path, n - 1));
        assert(hop(links, path, n - 1));
    }
}

/// LT-17: a filter link from `from` to `to` closes no cycle when `from`
/// is outside a set that holds `to` and is closed under the links.
proof fn lemma_no_cycle_added(links: ISet<Link>, from: PanelId, to: PanelId, r: Seq<PanelId>)
    requires
        filter_acyclic(links),
        r.contains(to),
        forall|a: PanelId, b: PanelId|
            r.contains(a) && #[trigger] links.contains(Link::Filter { from: a, to: b })
                ==> r.contains(b),
        !r.contains(from),
    ensures
        filter_acyclic(links.insert(Link::Filter { from, to })),
{
    hide(filter_path);
    reveal(filter_acyclic);
    let new = links.insert(Link::Filter { from, to });
    assert forall|path: Seq<PanelId>| #[trigger] filter_path(new, path) implies path.first()
        != path.last() by {
        lemma_path_walk(new, path);
        lemma_path_walk(links, path);
        if path.first() == path.last() {
            if forall|i: int| 0 <= i < path.len() - 1 ==> #[trigger] hop(links, path, i) {
                assert(filter_walk(links, path));
                assert(filter_path(links, path));
            } else {
                let i = choose|i: int| 0 <= i < path.len() - 1 && !(#[trigger] hop(links, path, i));
                assert(hop(new, path, i));
                assert(path[i] == from && path[i + 1] == to);
                // From `to` the walk stays in `r`, to the path's end.
                let tail = path.skip(i + 1);
                assert forall|j: int| 0 <= j < tail.len() - 1 implies #[trigger] hop(
                    new,
                    tail,
                    j,
                ) by {
                    assert(hop(new, path, i + 1 + j));
                    assert(tail[j] == path[i + 1 + j]);
                    assert(tail[j + 1] == path[i + 1 + j + 1]);
                }
                assert(tail[0] == to);
                lemma_walk_stays(links, from, to, r, tail, tail.len() - 1);
                assert(tail[tail.len() - 1] == path.last());
                // The path begins where it ends, so its head stays in `r`
                // too, up to `from`.
                lemma_walk_stays(links, from, to, r, path, i);
                assert(false);
            }
        }
    }
}

/// LT-17: a filter link from `from` to `to` closes a cycle when the two
/// are one panel or `from` is reached from `to`.
pub(crate) proof fn lemma_cycle_added(links: ISet<Link>, from: PanelId, to: PanelId)
    requires
        from == to || reaches(links, to, from),
    ensures
        !filter_acyclic(links.insert(Link::Filter { from, to })),
{
    hide(filter_path);
    reveal(filter_acyclic);
    reveal(reaches);
    let new = links.insert(Link::Filter { from, to });
    if from == to {
        let path = seq![from, to];
        assert forall|i: int| 0 <= i < path.len() - 1 implies #[trigger] hop(new, path, i) by {
            assert(i == 0);
            assert(path[0] == from && path[1] == to);
        }
        lemma_path_walk(new, path);
        assert(filter_path(new, path));
        assert(path.first() == path.last());
    } else {
        let w = choose|path: Seq<PanelId>| #[trigger]
            filter_path(links, path) && path.first() == to && path.last() == from;
        lemma_path_walk(links, w);
        let path = seq![from] + w;
        assert forall|i: int| 0 <= i < path.len() - 1 implies #[trigger] hop(new, path, i) by {
            if i == 0 {
                assert(path[0] == from && path[1] == w[0]);
            } else {
                assert(hop(links, w, i - 1));
                assert(path[i] == w[i - 1] && path[i + 1] == w[i - 1 + 1]);
            }
        }
        lemma_path_walk(new, path);
        assert(filter_path(new, path));
        assert(path.first() == from);
        assert(path.last() == w.last());
    }
}

/// Setting a panel's target link to a fitting group keeps the links sound
/// (WF-11, WF-16).
pub(crate) proof fn lemma_retarget_fits(m: LayoutModel, from: PanelId, to: NodeId)
    requires
        m.wf(),
        m.info.contains_key(from),
        m.info[from].facts.role is Navigation || m.info[from].facts.role is Timeline,
        m.is_group(to),
        m.info[from].group != to,
    ensures
        links_fit(m, retargeted(m.links, from, to)),
{
    let new = retargeted(m.links, from, to);
    lemma_links_ok(m);
    assert(target_unique(new)) by {
        reveal(target_unique);
        assert forall|f: PanelId, t1: NodeId, t2: NodeId|
            #![trigger new.contains(Link::Target { from: f, to: t1 }), new.contains(Link::Target { from: f, to: t2 })]
            new.contains(Link::Target { from: f, to: t1 }) && new.contains(
                Link::Target { from: f, to: t2 },
            ) implies t1 == t2 by {
            if f != from {
                assert(m.links.contains(Link::Target { from: f, to: t1 }));
                assert(m.links.contains(Link::Target { from: f, to: t2 }));
            }
        }
    }
    assert(filter_acyclic(new)) by {
        reveal(filter_acyclic);
        assert forall|path: Seq<PanelId>| #[trigger] filter_path(new, path) implies path.first()
            != path.last() by {
            assert(filter_path(m.links, path));
        }
    }
}

/// A filter link that closes no cycle keeps the links sound (WF-11).
proof fn lemma_filter_fits(m: LayoutModel, from: PanelId, to: PanelId)
    requires
        m.wf(),
        m.info.contains_key(from),
        m.info.contains_key(to),
        m.info[from].facts.role is Navigation,
        filter_acyclic(m.links.insert(Link::Filter { from, to })),
    ensures
        links_fit(m, m.links.insert(Link::Filter { from, to })),
{
    let l = Link::Filter { from, to };
    let new = m.links.insert(l);
    lemma_links_ok(m);
    assert(from != to) by {
        if from == to {
            lemma_cycle_added(m.links, from, to);
        }
    }
    assert(target_unique(new)) by {
        reveal(target_unique);
        assert forall|f: PanelId, t1: NodeId, t2: NodeId|
            #![trigger new.contains(Link::Target { from: f, to: t1 }), new.contains(Link::Target { from: f, to: t2 })]
            new.contains(Link::Target { from: f, to: t1 }) && new.contains(
                Link::Target { from: f, to: t2 },
            ) implies t1 == t2 by {
            assert(m.links.contains(Link::Target { from: f, to: t1 }));
            assert(m.links.contains(Link::Target { from: f, to: t2 }));
        }
    }
}

/// A subset of a well-formed arrangement's links is sound (WF-11).
proof fn lemma_subset_fits(m: LayoutModel, links: ISet<Link>)
    requires
        m.wf(),
        forall|l: Link| #[trigger] links.contains(l) ==> m.links.contains(l),
    ensures
        links_fit(m, links),
{
    lemma_links_ok(m);
    assert(target_unique(links)) by {
        reveal(target_unique);
        assert forall|f: PanelId, t1: NodeId, t2: NodeId|
            #![trigger links.contains(Link::Target { from: f, to: t1 }), links.contains(Link::Target { from: f, to: t2 })]
            links.contains(Link::Target { from: f, to: t1 }) && links.contains(
                Link::Target { from: f, to: t2 },
            ) implies t1 == t2 by {
            assert(m.links.contains(Link::Target { from: f, to: t1 }));
            assert(m.links.contains(Link::Target { from: f, to: t2 }));
        }
    }
    assert(filter_acyclic(links)) by {
        reveal(filter_acyclic);
        assert forall|path: Seq<PanelId>| #[trigger] filter_path(links, path) implies path.first()
            != path.last() by {
            assert(filter_path(m.links, path));
        }
    }
}

/// An arrangement that differs only in its links has the same previews.
proof fn lemma_preview_same(m: LayoutModel, m1: LayoutModel, opener: PanelId)
    requires
        m.core(),
        m1.info == m.info,
    ensures
        preview_ended(m1, opener) == preview_ended(m, opener),
{
    assert forall|u: PanelId|
        is_marked(m1, u, opener, OpenedAs::Preview) == is_marked(
            m,
            u,
            opener,
            OpenedAs::Preview,
        ) by {}
    if exists|u: PanelId| is_marked(m, u, opener, OpenedAs::Preview) {
        let u = choose|u: PanelId| is_marked(m, u, opener, OpenedAs::Preview);
        assert(is_marked(m1, u, opener, OpenedAs::Preview));
        let u1 = choose|u: PanelId| is_marked(m1, u, opener, OpenedAs::Preview);
        assert(is_marked(m, u1, opener, OpenedAs::Preview));
        assert(u1 == u) by {
            reveal(LayoutModel::marks_unique);
            assert(m.info[u1].opened_by == m.info[u].opened_by);
        }
    } else {
        assert forall|u: PanelId| !is_marked(m1, u, opener, OpenedAs::Preview) by {
            assert(!is_marked(m, u, opener, OpenedAs::Preview));
        }
    }
}

/// Making a link that is there already leaves the links as they are: its
/// source has no other target link (WF-11).
proof fn lemma_link_again(m: LayoutModel, l: Link)
    requires
        m.core(),
        m.links.contains(l),
    ensures
        m.links.insert(l) == m.links,
        l matches Link::Target { from, to } ==> retargeted(m.links, from, to) == m.links,
{
    assert(m.links.insert(l) =~= m.links);
    if let Link::Target { from, to } = l {
        reveal(target_unique);
        assert(retargeted(m.links, from, to) =~= m.links) by {
            assert forall|x: Link| m.links.contains(x) && targets_from(x, from) implies x == l by {
                assert(m.links.contains(Link::Target { from, to: x->Target_to }));
            }
        }
    }
}

impl Layout {
    /// Makes a link (LT-17, LT-24). A target link replaces its source's
    /// previous one and ends the source's preview. `pair` is what the shell
    /// says about the two views of a filter link; it is not read for a
    /// target link. Only the link set changes, and a preview mark. A link
    /// that is there already, made again while it ends no preview, changes
    /// nothing: no undo entry, the redo stack kept (LT-36, L1-17).
    ///
    /// # Errors
    ///
    /// `Stale` when a panel or the group is not live (LT-10), `NotTabGroup`
    /// when the target is a split, `NotNavigation` when the source is not a
    /// navigation panel (or, for a target link, a timeline), `SelfTarget`
    /// when the target group holds the source, `Cycle` when the filter link
    /// would close a cycle, and `Incompatible` when the views forbid the
    /// filter link. The workspace is unchanged (LT-2).
    pub fn link(&mut self, link: Link, pair: FilterPair) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    &&& link_allowed(old(self)@.now, link, pair)
                    &&& link_post(old(self)@.now, final(self)@.now, link)
                    &&& final(self)@ == pushed_unless_same(old(self)@, final(self)@.now)
                },
                Err(e) => final(self)@ == old(self)@ && !link_allowed(old(self)@.now, link, pair)
                    && link_err(old(self)@.now, link, pair, e),
            },
            // L1-17, in literal terms: a link made again leaves the
            // workspace as it was, unless a panel is still marked as its
            // source's preview, whose mark a target link ends.
            r is Ok && old(self)@.now.links.contains(link) && (link matches Link::Target {
                from,
                ..
            } ==> forall|u: PanelId| #[trigger]
                old(self)@.now.info.contains_key(u) ==> old(self)@.now.info[u].opened_by != Some(
                    (from, OpenedAs::Preview),
                )) ==> final(self)@ == old(self)@,
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut a = self.arena.dup();
        if let Err(e) = a.link_op(link, pair) {
            Err(e)
        } else {
            // A target link ends its source's preview; a filter link ends
            // none.
            let ends_preview = match link {
                Link::Target { from, .. } => self.arena.marked_by_op(
                    from,
                    OpenedAs::Preview,
                ).is_some(),
                Link::Filter { .. } => false,
            };
            let there = has_link(&self.arena.links(), link);
            if there && !ends_preview {
                proof {
                    lemma_link_again(self@.now, link);
                }
            } else {
                proof {
                    assert(a@.links.contains(link));
                }
                let closed: Vec<ClosedPanel> = Vec::new();
                self.commit(a, self.next_panel, true, true, None, &closed);
            }
            Ok(())
        }
    }

    /// Removes a link (LT-24). Removing a target link ends its source's
    /// preview. Only the link set changes, and that mark.
    ///
    /// # Errors
    ///
    /// `Stale` when the workspace has no such link. The workspace is
    /// unchanged (LT-2).
    pub fn unlink(&mut self, link: Link) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    &&& old(self)@.now.links.contains(link)
                    &&& unlink_post(old(self)@.now, final(self)@.now, link)
                    &&& final(self)@ == pushed(old(self)@, final(self)@.now, 0, Seq::empty())
                },
                Err(e) => final(self)@ == old(self)@ && e is Stale && !old(
                    self,
                )@.now.links.contains(link),
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut a = self.arena.dup();
        if let Err(e) = a.unlink_op(link) {
            Err(e)
        } else {
            let closed: Vec<ClosedPanel> = Vec::new();
            self.commit(a, self.next_panel, true, true, None, &closed);
            Ok(())
        }
    }

    /// Removes every link `panel` is an end of, and no other (LT-24): its
    /// target link, the filter links it drives and the ones that filter it.
    /// When it had a target link its preview ends. When it had no link the
    /// workspace is unchanged.
    ///
    /// # Errors
    ///
    /// `Stale` when `panel` is not a panel of the workspace (LT-10). The
    /// workspace is unchanged (LT-2).
    pub fn clear_links(&mut self, panel: PanelId) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    &&& old(self)@.now.info.contains_key(panel)
                    &&& clear_links_post(old(self)@.now, final(self)@.now, panel)
                    &&& final(self)@ == (if final(self)@.now.links == old(self)@.now.links {
                        old(self)@
                    } else {
                        pushed(old(self)@, final(self)@.now, 0, Seq::empty())
                    })
                },
                Err(e) => final(self)@ == old(self)@ && e is Stale && !old(
                    self,
                )@.now.info.contains_key(panel),
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut a = self.arena.dup();
        match a.clear_links_op(panel) {
            Err(e) => Err(e),
            Ok(changed) => {
                if changed {
                    let closed: Vec<ClosedPanel> = Vec::new();
                    self.commit(a, self.next_panel, true, true, None, &closed);
                }
                Ok(())
            },
        }
    }

    /// Removes exactly the target links whose target is `group` (LT-24),
    /// and ends the previews of their sources. When no link names the
    /// group the workspace is unchanged.
    ///
    /// # Errors
    ///
    /// `Stale` or `NotTabGroup` when `group` is not a live tab group
    /// (LT-10). The workspace is unchanged (LT-2).
    pub fn clear_incoming(&mut self, group: NodeId) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    &&& old(self)@.now.is_group(group)
                    &&& clear_incoming_post(old(self)@.now, final(self)@.now, group)
                    &&& final(self)@ == (if final(self)@.now.links == old(self)@.now.links {
                        old(self)@
                    } else {
                        pushed(old(self)@, final(self)@.now, 0, Seq::empty())
                    })
                },
                Err(e) => final(self)@ == old(self)@ && group_err(old(self)@.now, group, e),
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut a = self.arena.dup();
        match a.clear_incoming_op(group) {
            Err(e) => Err(e),
            Ok(changed) => {
                if changed {
                    let closed: Vec<ClosedPanel> = Vec::new();
                    self.commit(a, self.next_panel, true, true, None, &closed);
                }
                Ok(())
            },
        }
    }

    /// Ends `panel`'s preview, or its thread mark, so that the next open
    /// from its opener does not replace it (LT-20, LT-30). Nothing else
    /// changes, and nothing is pushed onto the undo stack.
    ///
    /// # Errors
    ///
    /// `Stale` when `panel` is not a panel of the workspace (LT-10). The
    /// workspace is unchanged (LT-2).
    pub fn pin_preview(&mut self, panel: PanelId) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    let m = old(self)@.now;
                    &&& m.info.contains_key(panel)
                    &&& final(self)@.now == (LayoutModel {
                        info: m.info.insert(
                            panel,
                            PanelInfoModel { opened_by: None, ..m.info[panel] },
                        ),
                        ..m
                    })
                    &&& final(self)@ == replaced(old(self)@, final(self)@.now)
                },
                Err(e) => final(self)@ == old(self)@ && e is Stale && !old(
                    self,
                )@.now.info.contains_key(panel),
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut a = self.arena.dup();
        if let Err(e) = a.pin_preview_op(panel) {
            Err(e)
        } else {
            let closed: Vec<ClosedPanel> = Vec::new();
            self.commit(a, self.next_panel, false, false, None, &closed);
            Ok(())
        }
    }

    /// The panels whose selection filters `panel`: the drivers of the
    /// filter links that end at it, each once.
    pub fn filters_for(&self, panel: PanelId) -> (r: Vec<PanelId>)
        ensures
            r@.no_duplicates(),
            forall|d: PanelId|
                r@.contains(d) <==> self@.now.links.contains(Link::Filter { from: d, to: panel }),
    {
        self.arena.filters_for_op(panel)
    }
}

} // verus!
