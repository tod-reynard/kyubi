// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What every edit runs after it has changed the trees and the panel set:
//! marks and links that no longer name live ends are cleared or repaired
//! (WF-11, WF-12, WF-16; LT-18, LT-28), and focus, zoom, the focus history
//! and a hidden dock that now holds focus are put right (WF-8, WF-15).
//!
//! The private edits of `tree` and `reshape` keep the core of
//! well-formedness; [`Arena::finish`] restores the rest, so that an edit
//! ends in a well-formed arrangement whatever it removed.
use super::arena::Arena;
#[cfg(verus_only)]
use super::model::*;
use super::util::get;
#[cfg(verus_only)]
use super::util::*;
#[cfg(verus_only)]
use super::*;
use super::{EditError, Link, NodeId, OpenedAs, PanelRole, Region, Visibility};
use vstd::prelude::*;

verus! {

/// The tab groups of `nodes` other than `q`, as a predicate.
pub open spec fn live_other(nodes: IMap<NodeId, NodeModel>, q: NodeId) -> spec_fn(NodeId) -> bool {
    |x: NodeId| nodes.contains_key(x) && nodes[x].kind is TabGroup && x != q
}

/// The focus history after focus moves to `q`: `q`, then the earlier
/// entries that are still live tab groups, without `q` (LT-8).
pub open spec fn mru_after(m: LayoutModel, q: NodeId) -> Seq<NodeId> {
    seq![q] + keep(m.mru, live_other(m.nodes, q))
}

/// The docks' visibility after focus moves to `q`: a hidden dock that holds
/// `q` is shown (LT-21, WF-15).
pub open spec fn shown_for(m: LayoutModel, q: NodeId) -> IMap<Region, Visibility> {
    let r = m.nodes[q].region;
    if r !is Centre && m.dock_visibility[r] is Hidden {
        m.dock_visibility.insert(r, Visibility::Shown)
    } else {
        m.dock_visibility
    }
}

/// The zoom after focus moves to `q`: it is kept only on `q` itself.
pub open spec fn zoom_after(m: LayoutModel, q: NodeId) -> Option<NodeId> {
    if m.zoomed == Some(q) {
        Some(q)
    } else {
        None
    }
}

/// What becomes of link `l` when group `removed` is gone and `replacement`
/// took its place (LT-18). A target link that named `removed` names
/// `replacement` instead, or is dropped when there is none, or when
/// `drop_thread` holds and its source is a timeline (a thread place whose
/// group was closed). Whatever results is kept only if it is sound in `m`:
/// its ends are live and it does not target its own source's group (LT-28).
pub open spec fn repaired_link(
    m: LayoutModel,
    l: Link,
    removed: Option<NodeId>,
    replacement: Option<NodeId>,
    drop_thread: bool,
) -> Option<Link> {
    let moved = match l {
        Link::Target { from, to } => if Some(to) == removed {
            match replacement {
                Some(r) => if drop_thread && m.info.contains_key(from)
                    && m.info[from].facts.role is Timeline {
                    None
                } else {
                    Some(Link::Target { from, to: r })
                },
                None => None,
            }
        } else {
            Some(l)
        },
        Link::Filter { .. } => Some(l),
    };
    match moved {
        Some(x) => if m.link_ok(x) {
            Some(x)
        } else {
            None
        },
        None => None,
    }
}

/// The links after repair: what [`repaired_link`] makes of each (LT-18).
pub open spec fn repaired_links(
    m: LayoutModel,
    links: ISet<Link>,
    removed: Option<NodeId>,
    replacement: Option<NodeId>,
    drop_thread: bool,
) -> ISet<Link> {
    ISet::new(
        |x: Link|
            exists|l: Link|
                links.contains(l) && #[trigger] repaired_link(
                    m,
                    l,
                    removed,
                    replacement,
                    drop_thread,
                ) == Some(x),
    )
}

/// The panels and what the layout records of them are the same, except
/// that marks may have been cleared (LT-11).
pub open spec fn info_kept(a: LayoutModel, b: LayoutModel) -> bool {
    &&& b.info.dom() == a.info.dom()
    &&& forall|p: PanelId| #[trigger]
        b.info.contains_key(p) ==> b.info[p].facts == a.info[p].facts && b.info[p].group
            == a.info[p].group && (b.info[p].opened_by == a.info[p].opened_by
            || b.info[p].opened_by is None)
}

/// Panel `p`'s record with a `Preview` mark cleared, as an `open` that is
/// not a preview leaves the panel it finds open (LT-19, LT-20).
pub open spec fn unpreviewed(i: PanelInfoModel) -> PanelInfoModel {
    match i.opened_by {
        Some((_, OpenedAs::Preview)) => PanelInfoModel { opened_by: None, ..i },
        _ => i,
    }
}

/// What `finish` leaves of the panel records (WF-12): a record whose mark
/// names a live panel of the right role is as it was, the focused panel's
/// too, since focus ends no preview (LT-20, D99), and every other mark is
/// cleared.
#[verifier::opaque]
pub open spec fn marks_finished(m: LayoutModel, m2: LayoutModel) -> bool {
    forall|p: PanelId| #[trigger]
        m.info.contains_key(p) ==> m2.info[p] == (if m.mark_ok(p) {
            m.info[p]
        } else {
            PanelInfoModel { opened_by: None, ..m.info[p] }
        })
}

/// The mark `o` after an edit that does not name its panel: the same while
/// the panel that opened it is still there, and else none (WF-12).
pub open spec fn mark_left(o: Option<(PanelId, OpenedAs)>, m2: LayoutModel) -> Option<
    (PanelId, OpenedAs),
> {
    match o {
        Some((by, _)) => if m2.info.contains_key(by) {
            o
        } else {
            None
        },
        None => None,
    }
}

/// LT-20, LT-30: every panel that is in both arrangements has the mark it
/// had, unless the panel that opened it is gone ([`mark_left`]). So an edit
/// ends no preview by where it puts focus (D99).
pub open spec fn marks_stay(m: LayoutModel, m2: LayoutModel) -> bool {
    forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && m2.info.contains_key(q) ==> m2.info[q].opened_by == mark_left(
            m.info[q].opened_by,
            m2,
        )
}

/// What `finish` leaves of the marks of an arrangement `m` that an edit
/// made into `m1`: a panel whose mark the edit left alone keeps it while its
/// opener is there, and a panel without a mark gets none.
pub(crate) proof fn lemma_marks_left(m: LayoutModel, m1: LayoutModel, m2: LayoutModel)
    requires
        m.marks_wf(),
        marks_finished(m1, m2),
        m2.info.dom() == m1.info.dom(),
        forall|o: PanelId| #[trigger]
            m1.info.contains_key(o) && m.info.contains_key(o) ==> m1.info[o].facts
                == m.info[o].facts,
    ensures
        forall|q: PanelId|
            m.info.contains_key(q) && m2.info.contains_key(q) && m1.info[q].opened_by
                == m.info[q].opened_by ==> (#[trigger] m2.info[q]).opened_by == mark_left(
                m.info[q].opened_by,
                m2,
            ),
        forall|q: PanelId|
            m2.info.contains_key(q) && m1.info[q].opened_by is None ==> (
            #[trigger] m2.info[q]).opened_by is None,
{
    reveal(marks_finished);
    reveal(LayoutModel::marks_wf);
}

/// After an edit that closed at most a start panel, `finish` clears no mark
/// the edit left alone: a start panel opens nothing.
pub(crate) proof fn lemma_marks_held(m: LayoutModel, m1: LayoutModel, m2: LayoutModel)
    requires
        m.marks_wf(),
        marks_finished(m1, m2),
        m2.info.dom() == m1.info.dom(),
        forall|o: PanelId| #[trigger]
            m.info.contains_key(o) ==> (m1.info.contains_key(o) && m1.info[o].facts
                == m.info[o].facts) || (!m1.info.contains_key(o) && m.info[o].facts.role is Start),
    ensures
        forall|q: PanelId|
            m.info.contains_key(q) && m2.info.contains_key(q) && m1.info[q].opened_by
                == m.info[q].opened_by ==> (#[trigger] m2.info[q]).opened_by == m.info[q].opened_by,
        forall|q: PanelId|
            m2.info.contains_key(q) && m1.info[q].opened_by is None ==> (
            #[trigger] m2.info[q]).opened_by is None,
{
    lemma_marks_left(m, m1, m2);
    assert forall|q: PanelId|
        m.info.contains_key(q) && m2.info.contains_key(q) && m1.info[q].opened_by
            == m.info[q].opened_by implies (#[trigger] m2.info[q]).opened_by
        == m.info[q].opened_by by {
        assert(m.mark_ok(q)) by {
            reveal(LayoutModel::marks_wf);
        }
    }
}

/// `finish` changes no panel's record in an arrangement whose marks are
/// sound (LT-20, D99).
pub(crate) proof fn lemma_marks_kept(m: LayoutModel, m2: LayoutModel)
    requires
        m.marks_wf(),
        marks_finished(m, m2),
        m2.info.dom() == m.info.dom(),
    ensures
        m2.info == m.info,
{
    reveal(marks_finished);
    reveal(LayoutModel::marks_wf);
}

/// [`marks_stay`] holds over two edits in a row, when the second brings no
/// panel back that the first closed.
pub(crate) proof fn lemma_marks_stay_trans(m: LayoutModel, c: LayoutModel, c2: LayoutModel)
    requires
        m.marks_wf(),
        marks_stay(m, c),
        marks_stay(c, c2),
        forall|x: PanelId| #[trigger]
            m.info.contains_key(x) && c2.info.contains_key(x) ==> c.info.contains_key(x),
    ensures
        marks_stay(m, c2),
{
    reveal(LayoutModel::marks_wf);
}

/// Why node `g` is not a live tab group: `Stale` when it is not a live node
/// (LT-10), `NotTabGroup` when it is a split.
pub open spec fn group_err(m: LayoutModel, g: NodeId, e: EditError) -> bool {
    if m.nodes.contains_key(g) {
        e is NotTabGroup && !m.is_group(g)
    } else {
        e is Stale
    }
}

impl Arena {
    /// Whether link `l` is sound: its ends are live and of the right role,
    /// and it does not target its own source's group (WF-11, WF-16).
    pub(crate) fn link_ok_exec(&self, l: Link) -> (r: bool)
        requires
            self.repr_ok(),
        ensures
            r == self@.link_ok(l),
    {
        match l {
            Link::Target { from, to } => {
                if !self.has_panel(from) {
                    return false;
                }
                let role_ok =
                    matches!(self.panel_facts(from).role, PanelRole::Navigation | PanelRole::Timeline);
                role_ok && self.is_group(to) && !self.panel_group(from).same(to)
            },
            Link::Filter { from, to } => {
                if !self.has_panel(from) {
                    return false;
                }
                let role_ok = matches!(self.panel_facts(from).role, PanelRole::Navigation);
                role_ok && self.has_panel(to) && !from.same(to)
            },
        }
    }

    /// Clears every mark that no longer names a live panel of the right
    /// role (WF-12).
    pub(crate) fn fix_marks(&mut self)
        requires
            old(self).repr_ok(),
            old(self)@.core(),
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.core(),
            final(self)@.marks_wf(),
            final(self)@ == (LayoutModel { info: final(self)@.info, ..old(self)@ }),
            info_kept(old(self)@, final(self)@),
            forall|p: PanelId| #[trigger]
                old(self)@.info.contains_key(p) ==> final(self)@.info[p] == (if old(self)@.mark_ok(
                    p,
                ) {
                    old(self)@.info[p]
                } else {
                    PanelInfoModel { opened_by: None, ..old(self)@.info[p] }
                }),
    {
        let ghost m = self@;
        let ids = self.panel_ids();
        let mut k: usize = 0;
        let ghost aged_from_192 = *self;
        while k < ids.len()
            invariant
                self.aged(aged_from_192),
                k <= ids@.len(),
                self.repr_ok(),
                ids@.no_duplicates(),
                forall|p: PanelId| ids@.contains(p) <==> m.info.contains_key(p),
                self@ == (LayoutModel { info: self@.info, ..m }),
                self@.info.dom() == m.info.dom(),
                forall|p: PanelId| #[trigger]
                    m.info.contains_key(p) ==> self@.info[p] == (if ids@.take(k as int).contains(p)
                        && !m.mark_ok(p) {
                        PanelInfoModel { opened_by: None, ..m.info[p] }
                    } else {
                        m.info[p]
                    }),
            decreases ids@.len() - k,
        {
            let p = get(&ids, k);
            proof {
                assert(ids@.contains(ids@[k as int]));
                lemma_push_contains(ids@.take(k as int), p);
                assert(ids@.take(k as int + 1) =~= ids@.take(k as int).push(p));
                if ids@.take(k as int).contains(p) {
                    let x = choose|x: int|
                        0 <= x < ids@.take(k as int).len() && ids@.take(k as int)[x] == p;
                    assert(ids@[x] == ids@[k as int]);
                }
            }
            let ok = match self.panel_mark(p) {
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
            };
            proof {
                assert(ok == m.mark_ok(p)) by {
                    match m.info[p].opened_by {
                        None => {},
                        Some((q, kind)) => {
                            assert(self@.info.contains_key(q) <==> m.info.contains_key(q));
                        },
                    }
                }
            }
            if !ok {
                self.table_set_mark(p, None);
                proof {
                    assert(self@.info.dom() =~= m.info.dom());
                }
            }
            k += 1;
        }
        proof {
            assert(ids@.take(ids@.len() as int) =~= ids@);
            lemma_core_info(m, self@);
            assert forall|p: PanelId| #[trigger] self@.info.contains_key(p) implies self@.mark_ok(
                p,
            ) by {
                assert(m.info.contains_key(p));
                assert(ids@.contains(p));
            }
            assert(self@.marks_wf()) by {
                reveal(LayoutModel::marks_wf);
            }
        }
    }

    /// Repairs the links after group `removed` went and `replacement` took
    /// its place, then drops every link that is not sound (LT-18, LT-28).
    pub(crate) fn fix_links(
        &mut self,
        removed: Option<NodeId>,
        replacement: Option<NodeId>,
        drop_thread: bool,
    )
        requires
            old(self).repr_ok(),
            old(self)@.core(),
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.core(),
            final(self)@.links_wf(),
            old(self)@.marks_wf() ==> final(self)@.marks_wf(),
            final(self)@ == (LayoutModel {
                links: repaired_links(
                    old(self)@,
                    old(self)@.links,
                    removed,
                    replacement,
                    drop_thread,
                ),
                ..old(self)@
            }),
    {
        let ghost m = self@;
        let ls = self.links();
        let mut out: Vec<Link> = Vec::new();
        let mut k: usize = 0;
        while k < ls.len()
            invariant
                k <= ls@.len(),
                self.repr_ok(),
                self@ == m,
                forall|x: Link| #[trigger]
                    out@.contains(x) <==> exists|j: int|
                        0 <= j < k && #[trigger] repaired_link(
                            m,
                            ls@[j],
                            removed,
                            replacement,
                            drop_thread,
                        ) == Some(x),
            decreases ls@.len() - k,
        {
            let l = get(&ls, k);
            let moved = match l {
                Link::Target { from, to } => {
                    let hit = match removed {
                        Some(g) => g.same(to),
                        None => false,
                    };
                    if hit {
                        match replacement {
                            Some(r) => {
                                let thread = drop_thread && self.has_panel(from)
                                    && matches!(
                                    self.panel_facts(from).role,
                                    PanelRole::Timeline
                                );
                                if thread {
                                    None
                                } else {
                                    Some(Link::Target { from, to: r })
                                }
                            },
                            None => None,
                        }
                    } else {
                        Some(l)
                    }
                },
                Link::Filter { .. } => Some(l),
            };
            let kept = match moved {
                Some(x) if self.link_ok_exec(x) => Some(x),
                _ => None,
            };
            proof {
                assert(kept == repaired_link(m, ls@[k as int], removed, replacement, drop_thread));
            }
            let ghost prev = out@;
            if let Some(x) = kept {
                out.push(x);
                proof {
                    lemma_push_contains(prev, x);
                }
            }
            proof {
                assert forall|x: Link| #[trigger]
                    out@.contains(x) <==> exists|j: int|
                        0 <= j < k + 1 && #[trigger] repaired_link(
                            m,
                            ls@[j],
                            removed,
                            replacement,
                            drop_thread,
                        ) == Some(x) by {
                    if out@.contains(x) {
                        if prev.contains(x) {
                            let j = choose|j: int|
                                0 <= j < k && #[trigger] repaired_link(
                                    m,
                                    ls@[j],
                                    removed,
                                    replacement,
                                    drop_thread,
                                ) == Some(x);
                            assert(0 <= j < k + 1);
                        } else {
                            assert(repaired_link(
                                m,
                                ls@[k as int],
                                removed,
                                replacement,
                                drop_thread,
                            ) == Some(x));
                        }
                    }
                    if exists|j: int|
                        0 <= j < k + 1 && #[trigger] repaired_link(
                            m,
                            ls@[j],
                            removed,
                            replacement,
                            drop_thread,
                        ) == Some(x) {
                        let j = choose|j: int|
                            0 <= j < k + 1 && #[trigger] repaired_link(
                                m,
                                ls@[j],
                                removed,
                                replacement,
                                drop_thread,
                            ) == Some(x);
                        if j < k {
                            assert(prev.contains(x));
                        }
                    }
                }
            }
            k += 1;
        }
        self.set_links(out);
        proof {
            let want = repaired_links(m, m.links, removed, replacement, drop_thread);
            assert forall|x: Link| seq_set(out@).contains(x) <==> want.contains(x) by {
                if out@.contains(x) {
                    let j = choose|j: int|
                        0 <= j < ls@.len() && #[trigger] repaired_link(
                            m,
                            ls@[j],
                            removed,
                            replacement,
                            drop_thread,
                        ) == Some(x);
                    assert(ls@.contains(ls@[j]));
                    assert(m.links.contains(ls@[j]));
                }
                if want.contains(x) {
                    let l = choose|l: Link|
                        m.links.contains(l) && #[trigger] repaired_link(
                            m,
                            l,
                            removed,
                            replacement,
                            drop_thread,
                        ) == Some(x);
                    assert(ls@.contains(l));
                    let j = choose|j: int| 0 <= j < ls@.len() && ls@[j] == l;
                    assert(repaired_link(m, ls@[j], removed, replacement, drop_thread) == Some(x));
                }
            }
            assert(seq_set(out@) =~= want);
            lemma_links_repaired(m, removed, replacement, drop_thread);
            lemma_frame(m, self@);
            assert forall|x: Link| #[trigger] self@.links.contains(x) implies self@.link_ok(x) by {
                let l = choose|l: Link|
                    m.links.contains(l) && #[trigger] repaired_link(
                        m,
                        l,
                        removed,
                        replacement,
                        drop_thread,
                    ) == Some(x);
                assert(m.link_ok(x));
            }
            assert(self@.links_wf()) by {
                reveal(LayoutModel::links_wf);
            }
        }
    }

    /// Moves focus to tab group `q`: `q` goes to the front of the focus
    /// history, entries that are no longer live tab groups leave it, a zoom
    /// on another group is cleared, and a hidden dock that holds `q` is
    /// shown (WF-8, WF-15; LT-8, LT-21).
    pub(crate) fn focus_set(&mut self, q: NodeId)
        requires
            old(self).repr_ok(),
            old(self)@.core(),
            old(self)@.marks_wf(),
            old(self)@.links_wf(),
            old(self)@.is_group(q),
            old(self)@.mru.no_duplicates(),
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.wf(),
            final(self)@ == (LayoutModel {
                focus: q,
                zoomed: zoom_after(old(self)@, q),
                mru: mru_after(old(self)@, q),
                dock_visibility: shown_for(old(self)@, q),
                ..old(self)@
            }),
    {
        let ghost m = self@;
        let ghost pred = live_other(m.nodes, q);
        let old_mru = self.mru();
        let mut out: Vec<NodeId> = Vec::new();
        out.push(q);
        let mut k: usize = 0;
        while k < old_mru.len()
            invariant
                k <= old_mru@.len(),
                self@ == m,
                pred == live_other(m.nodes, q),
                out@ == seq![q] + keep(old_mru@.take(k as int), pred),
            decreases old_mru@.len() - k,
        {
            let x = get(&old_mru, k);
            proof {
                lemma_keep_step(old_mru@, pred, k as int);
            }
            if self.is_group(x) && !x.same(q) {
                out.push(x);
                proof {
                    assert(out@ =~= seq![q] + keep(old_mru@.take(k as int), pred).push(x));
                }
            }
            k += 1;
        }
        proof {
            assert(old_mru@.take(old_mru@.len() as int) =~= old_mru@);
        }
        self.set_mru(out);
        self.set_focus(q);
        match self.zoomed() {
            Some(z) if !z.same(q) => {
                self.set_zoomed(None);
            },
            _ => {},
        }
        let r = self.region(q);
        if !matches!(r, Region::Centre) && matches!(self.dock_visibility(r), Visibility::Hidden) {
            self.set_dock_visibility(r, Visibility::Shown);
        }
        proof {
            let kept = keep(m.mru, pred);
            lemma_keep_no_duplicates(m.mru, pred);
            assert forall|x: NodeId| kept.contains(x) implies m.is_group(x) && x != q by {
                lemma_keep_contains(m.mru, pred, x);
            }
            let s = self@.mru;
            assert(s =~= seq![q] + kept);
            assert forall|i: int| 0 <= i < s.len() implies self@.is_group(#[trigger] s[i]) by {
                if i > 0 {
                    assert(s[i] == kept[i - 1]);
                    assert(kept.contains(kept[i - 1]));
                }
            }
            assert forall|i: int, j: int|
                0 <= i < s.len() && 0 <= j < s.len() && i != j implies s[i] != s[j] by {
                if i > 0 {
                    assert(s[i] == kept[i - 1]);
                    assert(kept.contains(kept[i - 1]));
                }
                if j > 0 {
                    assert(s[j] == kept[j - 1]);
                    assert(kept.contains(kept[j - 1]));
                }
            }
            lemma_frame(m, self@);
        }
    }

    /// Ends an edit: repairs marks and links and moves focus to `q`
    /// (LT-1). `removed` and `replacement` say which group the edit took
    /// away and which took its place, for the target links that named it
    /// (LT-18). A preview that focus enters stays one (LT-20, D99).
    pub(crate) fn finish(
        &mut self,
        q: NodeId,
        removed: Option<NodeId>,
        replacement: Option<NodeId>,
        drop_thread: bool,
    )
        requires
            old(self).repr_ok(),
            old(self)@.core(),
            old(self)@.is_group(q),
            old(self)@.mru.no_duplicates(),
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.wf(),
            final(self)@.nodes == old(self)@.nodes,
            final(self)@.roots == old(self)@.roots,
            final(self)@.dock_size == old(self)@.dock_size,
            info_kept(old(self)@, final(self)@),
            final(self)@.links == repaired_links(
                final(self)@,
                old(self)@.links,
                removed,
                replacement,
                drop_thread,
            ),
            final(self)@.focus == q,
            final(self)@.zoomed == zoom_after(old(self)@, q),
            final(self)@.mru == mru_after(old(self)@, q),
            final(self)@.dock_visibility == shown_for(old(self)@, q),
            marks_finished(old(self)@, final(self)@),
    {
        let ghost m = self@;
        self.fix_marks();
        let ghost m2 = self@;
        self.fix_links(removed, replacement, drop_thread);
        let ghost m3 = self@;
        self.focus_set(q);
        proof {
            assert(self@.info.dom() =~= m.info.dom());
            lemma_repair_same(m2, self@, m.links, removed, replacement, drop_thread);
            assert(marks_finished(m, self@)) by {
                reveal(marks_finished);
            }
        }
    }
}

impl Arena {
    /// Whether `g` is a live tab group, and the error to return when it is
    /// not (LT-10).
    pub(crate) fn check_group(&self, g: NodeId) -> (r: Result<(), EditError>)
        ensures
            r is Ok <==> self@.is_group(g),
            r matches Err(e) ==> group_err(self@, g, e),
    {
        if self.is_group(g) {
            Ok(())
        } else if self.is_live(g) {
            Err(EditError::NotTabGroup)
        } else {
            Err(EditError::Stale)
        }
    }

    /// Clears the zoom.
    pub(crate) fn unzoom(&mut self)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.wf(),
            final(self)@ == (LayoutModel { zoomed: None, ..old(self)@ }),
    {
        self.set_zoomed(None);
        proof {
            lemma_frame(old(self)@, self@);
        }
    }

    /// Zooms the focused group.
    pub(crate) fn zoom_focus(&mut self)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.wf(),
            final(self)@ == (LayoutModel { zoomed: Some(old(self)@.focus), ..old(self)@ }),
    {
        let f = self.focus();
        self.set_zoomed(Some(f));
        proof {
            lemma_frame(old(self)@, self@);
        }
    }
}

/// Changing only what is recorded of marks keeps the core.
pub(crate) proof fn lemma_core_info(m: LayoutModel, m2: LayoutModel)
    requires
        m.core(),
        m2 == (LayoutModel { info: m2.info, ..m }),
        info_kept(m, m2),
    ensures
        m2.core(),
{
    m.lemma_roots();
    assert forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) implies m2.node_wf(n) by {
        m.lemma_node(n);
        if m.nodes[n].kind is TabGroup {
            assert forall|i: int| 0 <= i < m.tabs(n).len() implies m2.info.contains_key(
                #[trigger] m.tabs(n)[i],
            ) && m2.info[m.tabs(n)[i]].group == n by {
                assert(m.info.contains_key(m.tabs(n)[i]));
                assert(m2.info.dom().contains(m.tabs(n)[i]));
            }
        }
        super::model::lemma_node_kept(m, m2, n);
    }
    assert forall|p: PanelId| #[trigger] m2.info.contains_key(p) implies m2.panel_core(p) by {
        assert(m.info.dom().contains(p));
        m.lemma_panel(p);
    }
    assert forall|p: PanelId| #[trigger]
        m2.info.contains_key(p) && m2.info[p].opened_by is Some implies m.info.contains_key(p)
        && m.info[p].opened_by == m2.info[p].opened_by by {
        assert(m.info.dom().contains(p));
    }
    super::model::lemma_core_intro(m, m2);
}

/// An arrangement with the same trees, roots, panel records and dock sizes
/// meets every condition that reads only those.
pub(crate) proof fn lemma_frame(m: LayoutModel, m2: LayoutModel)
    requires
        m2.nodes == m.nodes,
        m2.roots == m.roots,
        m2.info == m.info,
    ensures
        m.tree_wf() ==> m2.tree_wf(),
        m.panels_core() ==> m2.panels_core(),
        m.marks_unique() ==> m2.marks_unique(),
        m.marks_wf() ==> m2.marks_wf(),
        m.links_wf() && m2.links == m.links ==> m2.links_wf(),
        forall|l: Link| m.link_ok(l) == m2.link_ok(l),
        forall|n: NodeId| m.is_group(n) == m2.is_group(n),
{
    reveal(LayoutModel::tree_wf);
    reveal(LayoutModel::panels_core);
    reveal(LayoutModel::marks_unique);
    reveal(LayoutModel::marks_wf);
    reveal(LayoutModel::links_wf);
    if m.tree_wf() {
        assert forall|n: NodeId| #[trigger] m2.nodes.contains_key(n) implies m2.node_wf(n) by {
            assert(m.node_wf(n));
            super::model::lemma_node_kept(m, m2, n);
        }
    }
    if m.panels_core() {
        assert forall|p: PanelId| #[trigger] m2.info.contains_key(p) implies m2.panel_core(p) by {
            assert(m.panel_core(p));
        }
    }
    if m.marks_wf() {
        assert forall|p: PanelId| #[trigger] m2.info.contains_key(p) implies m2.mark_ok(p) by {
            assert(m.mark_ok(p));
        }
    }
    if m.links_wf() && m2.links == m.links {
        assert forall|l: Link| #[trigger] m2.links.contains(l) implies m2.link_ok(l) by {
            assert(m.link_ok(l));
        }
    }
}

/// Repair keeps each panel's target link unique and adds no filter cycle
/// (WF-11, LT-17).
pub(crate) proof fn lemma_links_repaired(
    m: LayoutModel,
    removed: Option<NodeId>,
    replacement: Option<NodeId>,
    drop_thread: bool,
)
    requires
        target_unique(m.links),
        filter_acyclic(m.links),
    ensures
        target_unique(repaired_links(m, m.links, removed, replacement, drop_thread)),
        filter_acyclic(repaired_links(m, m.links, removed, replacement, drop_thread)),
{
    reveal(target_unique);
    reveal(filter_acyclic);
    let links2 = repaired_links(m, m.links, removed, replacement, drop_thread);
    assert forall|f: PanelId, t1: NodeId, t2: NodeId|
        #![trigger links2.contains(Link::Target { from: f, to: t1 }), links2.contains(Link::Target { from: f, to: t2 })]
        links2.contains(Link::Target { from: f, to: t1 }) && links2.contains(
            Link::Target { from: f, to: t2 },
        ) implies t1 == t2 by {
        let l1 = choose|l: Link|
            m.links.contains(l) && #[trigger] repaired_link(m, l, removed, replacement, drop_thread)
                == Some(Link::Target { from: f, to: t1 });
        let l2 = choose|l: Link|
            m.links.contains(l) && #[trigger] repaired_link(m, l, removed, replacement, drop_thread)
                == Some(Link::Target { from: f, to: t2 });
        assert(l1 matches Link::Target { from, to } && from == f);
        assert(l2 matches Link::Target { from, to } && from == f);
        assert(m.links.contains(Link::Target { from: f, to: l1->Target_to }));
        assert(m.links.contains(Link::Target { from: f, to: l2->Target_to }));
    }
    assert forall|path: Seq<PanelId>| #[trigger] filter_path(links2, path) implies path.first()
        != path.last() by {
        assert forall|i: int| #![trigger path[i]] 0 <= i < path.len() - 1 implies m.links.contains(
            Link::Filter { from: path[i], to: path[i + 1] },
        ) by {
            let x = Link::Filter { from: path[i], to: path[i + 1] };
            assert(links2.contains(x));
            let l = choose|l: Link|
                m.links.contains(l) && #[trigger] repaired_link(
                    m,
                    l,
                    removed,
                    replacement,
                    drop_thread,
                ) == Some(x);
            assert(l == x);
        }
        assert(filter_path(m.links, path));
    }
}

/// Repair judged in a later arrangement with the same trees and the same
/// facts and groups of the panels gives the same links.
pub(crate) proof fn lemma_repair_same(
    m: LayoutModel,
    m2: LayoutModel,
    links: ISet<Link>,
    removed: Option<NodeId>,
    replacement: Option<NodeId>,
    drop_thread: bool,
)
    requires
        m2.nodes == m.nodes,
        m2.info == m.info,
    ensures
        repaired_links(m2, links, removed, replacement, drop_thread) == repaired_links(
            m,
            links,
            removed,
            replacement,
            drop_thread,
        ),
{
    assert forall|l: Link|
        repaired_link(m2, l, removed, replacement, drop_thread) == repaired_link(
            m,
            l,
            removed,
            replacement,
            drop_thread,
        ) by {}
    assert(repaired_links(m2, links, removed, replacement, drop_thread) =~= repaired_links(
        m,
        links,
        removed,
        replacement,
        drop_thread,
    ));
}

/// An arrangement that differs from a well-formed one only inside its
/// nodes or in its docks, and keeps every tab group in its region, is well
/// formed once its core is and focus is not in a hidden dock.
pub(crate) proof fn lemma_wf_local(m: LayoutModel, m2: LayoutModel)
    requires
        m.wf(),
        m2.core(),
        m2.info == m.info,
        m2.links == m.links,
        m2.focus == m.focus,
        m2.zoomed == m.zoomed,
        m2.mru == m.mru,
        forall|x: NodeId| #[trigger]
            m.is_group(x) ==> m2.is_group(x) && m2.nodes[x].region == m.nodes[x].region,
        m2.nodes[m2.focus].region !is Centre
            ==> m2.dock_visibility[m2.nodes[m2.focus].region] !is Hidden,
    ensures
        m2.wf(),
{
    reveal(LayoutModel::marks_wf);
    reveal(LayoutModel::links_wf);
    assert forall|p: PanelId| #[trigger] m2.info.contains_key(p) implies m2.mark_ok(p) by {
        assert(m.mark_ok(p));
    }
    assert forall|l: Link| #[trigger] m2.links.contains(l) implies m2.link_ok(l) by {
        assert(m.link_ok(l));
        match l {
            Link::Target { from, to } => {
                assert(m.is_group(to));
            },
            Link::Filter { .. } => {},
        }
    }
    assert forall|i: int| 0 <= i < m2.mru.len() implies m2.is_group(#[trigger] m2.mru[i]) by {
        assert(m.is_group(m.mru[i]));
    }
    assert(m.is_group(m.focus));
}

/// Moving focus to the group that already has it changes neither the focus
/// history, nor the zoom, nor any dock's visibility.
pub(crate) proof fn lemma_refocus_identity(m: LayoutModel, m1: LayoutModel)
    requires
        m.focus_wf(),
        m1.mru == m.mru,
        m1.zoomed == m.zoomed,
        m1.dock_visibility == m.dock_visibility,
        forall|x: NodeId| #[trigger]
            m.is_group(x) ==> m1.is_group(x) && m1.nodes[x].region == m.nodes[x].region,
    ensures
        mru_after(m1, m.focus) == m.mru,
        zoom_after(m1, m.focus) == m.zoomed,
        shown_for(m1, m.focus) == m.dock_visibility,
{
    let pred = live_other(m1.nodes, m.focus);
    assert forall|i: int| 1 <= i < m.mru.len() implies pred(#[trigger] m.mru[i]) by {
        assert(m.is_group(m.mru[i]));
        assert(m.mru[i] != m.mru[0]);
    }
    lemma_keep_drop_first(m.mru, pred);
    assert(seq![m.focus] + m.mru.drop_first() =~= m.mru);
    assert(m.is_group(m.focus));
}

/// Repair with no group removed keeps the links as they are, when every
/// link is still sound.
pub(crate) proof fn lemma_repair_identity(m: LayoutModel, m2: LayoutModel, drop_thread: bool)
    requires
        forall|l: Link| #[trigger] m.links.contains(l) ==> m2.link_ok(l),
    ensures
        repaired_links(m2, m.links, None, None, drop_thread) == m.links,
{
    let r = repaired_links(m2, m.links, None, None, drop_thread);
    assert forall|x: Link| r.contains(x) <==> m.links.contains(x) by {
        if r.contains(x) {
            let l = choose|l: Link|
                m.links.contains(l) && #[trigger] repaired_link(m2, l, None, None, drop_thread)
                    == Some(x);
            assert(l == x);
        }
        if m.links.contains(x) {
            assert(repaired_link(m2, x, None, None, drop_thread) == Some(x));
        }
    }
    assert(r =~= m.links);
}

/// Every link of a well-formed arrangement is sound.
pub(crate) proof fn lemma_links_ok(m: LayoutModel)
    requires
        m.links_wf(),
    ensures
        forall|l: Link| #[trigger] m.links.contains(l) ==> m.link_ok(l),
{
    reveal(LayoutModel::links_wf);
}

} // verus!
