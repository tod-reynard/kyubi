// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a new-tab panel opens: `open_in_place`, which puts a new panel in
//! a panel's place, in its group at its tab index, and focuses it (LT-57,
//! D112).
//!
//! It is `replace_context`'s swap (LT-31) without D17's first rule: the
//! panel is made even when another panel shows its context, since a place
//! the user made on purpose asks for it. The panel it replaces is not
//! recorded among the closed panels, and its group is focused. Only a
//! panel that a view opens in place of is replaced: one of role `Other`,
//! as a new-tab panel is, or the start panel, which goes as `insert`
//! takes it.
#[cfg(verus_only)]
use super::account::*;
use super::arena::Arena;
#[cfg(verus_only)]
use super::edit::*;
#[cfg(verus_only)]
use super::links::*;
#[cfg(verus_only)]
use super::local::*;
#[cfg(verus_only)]
use super::model::*;
use super::moves::is_start;
#[cfg(verus_only)]
use super::moves::*;
#[cfg(verus_only)]
use super::open::*;
#[cfg(verus_only)]
use super::repair::*;
use super::util::get;
#[cfg(verus_only)]
use super::util::*;
#[cfg(verus_only)]
use super::*;
use super::{ClosedPanel, EditError, Layout, Link, PanelFacts, PanelId, PanelRole};
use vstd::prelude::*;

verus! {

/// LT-57: panel `p` is one a view opens in place of: a panel of role
/// `Other`, as a new-tab panel is (D112), or the start panel. A navigation
/// panel or a timeline is not.
pub open spec fn opens_in_place(m: LayoutModel, p: PanelId) -> bool {
    m.info[p].facts.role is Other || m.info[p].facts.role is Start
}

/// LT-57: the arrangement with `p` taken over by the new panel `n`, before
/// focus moves. For a panel of role `Other` it is `replace_context`'s swap
/// ([`swapped`]): `n` in `p`'s group at `p`'s tab index, every link end and
/// mark that named `p` naming `n`, and `n` carrying `p`'s own mark. For the
/// start panel it is what `insert` into its group leaves (WF-10): `n` in
/// its place with no mark, and the links as they were, so that the repair
/// drops any that named the start panel.
pub open spec fn taken_over(
    m: LayoutModel,
    p: PanelId,
    n: PanelId,
    facts: PanelFacts,
) -> LayoutModel {
    let s = swapped(m, p, n, facts);
    if m.info[p].facts.role is Start {
        LayoutModel {
            info: s.info.insert(n, PanelInfoModel { opened_by: None, ..s.info[n] }),
            links: m.links,
            ..s
        }
    } else {
        s
    }
}

/// LT-57: the arrangement `open_in_place(p, facts)` makes with the new
/// panel `n`, before the marks and links that `n`'s role cannot carry are
/// dropped: [`taken_over`], then `n` as the group's active tab, and the
/// group focused as `focus` focuses one: first in the focus history, its
/// dock shown if hidden, and a zoom on another group cleared.
pub open spec fn placed_in(
    m: LayoutModel,
    p: PanelId,
    n: PanelId,
    facts: PanelFacts,
) -> LayoutModel {
    let g = m.info[p].group;
    let s = taken_over(m, p, n, facts);
    refocus(
        LayoutModel {
            nodes: with_kind(s, g, with_active(s, g, m.tabs(g).index_of(p) as nat)),
            ..s
        },
        g,
    )
}

/// What `open_in_place(p, facts)` does when it makes the panel `n` from
/// the panel counter at `next` (LT-57). The result is [`placed_in`],
/// except that a mark or a link the new panel's role cannot carry, or
/// that names a panel no longer there, is dropped (WF-11, WF-12), as for
/// `replace_context` (LT-31). D17's first rule does not apply: nothing
/// here asks whether a panel shows `facts.context` already. The roots and
/// the docks' sizes are as they were.
pub open spec fn open_in_place_post(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    n: PanelId,
    facts: PanelFacts,
    next: nat,
) -> bool {
    let t = placed_in(m, p, n, facts);
    &&& n.spec_raw() == next
    &&& !m.info.contains_key(n)
    &&& m2.nodes == t.nodes
    &&& m2.roots == m.roots
    &&& m2.dock_size == m.dock_size
    &&& m2.dock_visibility == t.dock_visibility
    &&& m2.focus == t.focus
    &&& m2.zoomed == t.zoomed
    &&& m2.mru == t.mru
    &&& info_kept(t, m2)
    &&& forall|x: PanelId| #[trigger]
        t.info.contains_key(x) && t.mark_ok(x) ==> m2.info[x].opened_by == t.info[x].opened_by
    &&& m2.links == repaired_links(m2, t.links, None, None, false)
}

/// Why `open_in_place(p, facts)` was refused (LT-57), in this order: `p`
/// is no live panel (LT-10), `p` is a navigation panel or a timeline,
/// `facts` are a start panel's, or the panel counter is spent.
pub open spec fn open_in_place_err(
    m: LayoutModel,
    p: PanelId,
    facts: PanelFacts,
    next: nat,
    e: EditError,
) -> bool {
    if !m.info.contains_key(p) {
        e is Stale
    } else if !opens_in_place(m, p) {
        e is NotInPlace
    } else if facts.role is Start {
        e is StartPanel
    } else {
        e is Exhausted && next == u64::MAX
    }
}

/// LT-57 in values, told by tabs and panels rather than by [`placed_in`]:
/// the panel set is the old one without `p` and with the fresh `n`, which
/// has exactly `facts` and stands in `p`'s group where `p` stood, as its
/// active tab; that group is focused, first in the focus history. Every
/// other tab of that group, every other node and every other panel's facts
/// and group are as they were, and a zoom stays only on that group. It says
/// nothing of the marks, the links, the docks' visibility, the rest of the
/// focus history or the workspace's histories: the other lemmas and the
/// contract state those.
pub proof fn lemma_lt57_in_place_in_values(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    n: PanelId,
    facts: PanelFacts,
    next: nat,
)
    requires
        m.wf(),
        m.info.contains_key(p),
        open_in_place_post(m, m2, p, n, facts, next),
    ensures
        ({
            let g = m.info[p].group;
            &&& !m.info.contains_key(n)
            &&& n.spec_raw() == next
            &&& m2.info.dom() == m.info.dom().remove(p).insert(n)
            &&& m2.info[n].facts == facts
            &&& m2.info[n].group == g
            &&& m2.is_group(g)
            &&& m2.nodes[g].region == m.nodes[g].region
            &&& m2.tabs(g).len() == m.tabs(g).len()
            &&& forall|j: int|
                0 <= j < m.tabs(g).len() ==> #[trigger] m2.tabs(g)[j] == (if m.tabs(g)[j] == p {
                    n
                } else {
                    m.tabs(g)[j]
                })
            &&& m2.tabs(g)[m2.nodes[g].kind->active as int] == n
            &&& m2.focus == g
            &&& m2.mru[0] == g
            &&& m2.zoomed == (if m.zoomed == Some(g) {
                Some(g)
            } else {
                None
            })
            &&& m2.nodes.dom() == m.nodes.dom()
            &&& forall|h: NodeId| #[trigger]
                m.nodes.contains_key(h) && h != g ==> m2.nodes[h] == m.nodes[h]
            &&& forall|q: PanelId| #[trigger]
                m.info.contains_key(q) && q != p ==> m2.info.contains_key(q) && m2.info[q].facts
                    == m.info[q].facts && m2.info[q].group == m.info[q].group
            &&& m2.roots == m.roots
            &&& m2.dock_size == m.dock_size
        }),
{
    let g = m.info[p].group;
    let i = m.tabs(g).index_of(p);
    let w = swapped(m, p, n, facts);
    let s = taken_over(m, p, n, facts);
    let t = placed_in(m, p, n, facts);
    lemma_placed_in(m, p, n, facts);
    // The panel records: those of `s`, whose facts and groups are `w`'s.
    assert(t.info == s.info);
    assert(s.info.dom() =~= m.info.dom().remove(p).insert(n));
    assert(m2.info.dom() =~= m.info.dom().remove(p).insert(n));
    assert(m2.info.contains_key(n));
    assert(s.info[n].facts == facts && s.info[n].group == g);
    assert forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && q != p implies m2.info.contains_key(q) && m2.info[q].facts
        == m.info[q].facts && m2.info[q].group == m.info[q].group by {
        assert(q != n);
        assert(s.info.contains_key(q));
        assert(s.info[q].facts == w.info[q].facts && s.info[q].group == w.info[q].group);
    }
    // The tabs: `p`'s tab holds `n`, the active one; no other tab is `p`.
    assert forall|j: int| 0 <= j < m.tabs(g).len() implies #[trigger] m2.tabs(g)[j] == (if m.tabs(
        g,
    )[j] == p {
        n
    } else {
        m.tabs(g)[j]
    }) by {
        if j != i {
            assert(m.tabs(g)[j] != m.tabs(g)[i]);
        }
    }
    assert(m2.nodes.dom() =~= m.nodes.dom());
    assert(t.mru == seq![g] + keep(s.mru, live_other(t.nodes, g)));
    assert(m2.mru[0] == g);
}

/// What [`placed_in`] is, told by its parts: `p`'s group `g` holds `n` at
/// `p`'s tab index `i`, as its active tab, and is focused; the panel
/// records are those of [`taken_over`]. The panel `p` stands once in `g`.
proof fn lemma_placed_in(m: LayoutModel, p: PanelId, n: PanelId, facts: PanelFacts)
    requires
        m.wf(),
        m.info.contains_key(p),
    ensures
        ({
            let g = m.info[p].group;
            let i = m.tabs(g).index_of(p);
            let s = taken_over(m, p, n, facts);
            let t = placed_in(m, p, n, facts);
            &&& m.is_group(g)
            &&& 0 <= i < m.tabs(g).len()
            &&& m.tabs(g)[i] == p
            &&& m.tabs(g).no_duplicates()
            &&& t.nodes == m.nodes.insert(
                g,
                NodeModel {
                    kind: KindModel::TabGroup {
                        panels: m.tabs(g).update(i, n),
                        active: i as nat,
                        collapsed: m.nodes[g].kind->collapsed,
                    },
                    ..m.nodes[g]
                },
            )
            &&& t.is_group(g)
            &&& t.tabs(g) == m.tabs(g).update(i, n)
            &&& t.tabs(g).len() == m.tabs(g).len()
            &&& t.tabs(g)[i] == n
            &&& t.nodes[g].kind->active == i
            &&& t.nodes[g].region == m.nodes[g].region
            &&& t.info == s.info
            &&& t.links == s.links
            &&& t.roots == m.roots
            &&& t.dock_size == m.dock_size
            &&& t.focus == g
            &&& t.zoomed == (if m.zoomed == Some(g) {
                Some(g)
            } else {
                None
            })
        }),
{
    let g = m.info[p].group;
    let i = m.tabs(g).index_of(p);
    let t = placed_in(m, p, n, facts);
    m.lemma_panel(p);
    assert(m.tabs(g).contains(p));
    assert(t.nodes =~= m.nodes.insert(
        g,
        NodeModel {
            kind: KindModel::TabGroup {
                panels: m.tabs(g).update(i, n),
                active: i as nat,
                collapsed: m.nodes[g].kind->collapsed,
            },
            ..m.nodes[g]
        },
    ));
}

/// LT-57 against LT-19: D17's first rule does not apply. When another live
/// panel `q` shows the context being opened, `q` stays with its facts and
/// the new panel `n` is made all the same, a second panel of that context,
/// and it is `n`'s group that is focused.
pub proof fn lemma_lt57_an_open_context_is_opened_again(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    n: PanelId,
    facts: PanelFacts,
    next: nat,
    q: PanelId,
)
    requires
        m.wf(),
        m.info.contains_key(p),
        m.info.contains_key(q),
        q != p,
        m.info[q].facts.context == facts.context,
        open_in_place_post(m, m2, p, n, facts, next),
    ensures
        m2.info.contains_key(q),
        m2.info[q].facts == m.info[q].facts,
        m2.info.contains_key(n),
        n != q,
        m2.info[n].facts.context == m2.info[q].facts.context,
        m2.focus == m.info[p].group,
{
    lemma_lt57_in_place_in_values(m, m2, p, n, facts, next);
}

/// LT-57 against LT-31: for a panel that is not the start panel, where no
/// panel shows the context, `open_in_place` and `replace_context`'s swap
/// make the same panels, with the same records and marks, the same links,
/// the same roots and the same tabs, and every other node alike. The lemma
/// does not compare the rest: `open_in_place` also makes the new panel its
/// group's active tab and focuses that group, which may change the focus
/// history, the zoom and a dock's visibility, where `replace_context`
/// leaves focus where it was.
pub proof fn lemma_lt57_send_as_but_focused(
    m: LayoutModel,
    m2r: LayoutModel,
    m2o: LayoutModel,
    p: PanelId,
    n: PanelId,
    facts: PanelFacts,
    next: nat,
)
    requires
        m.wf(),
        m.info.contains_key(p),
        m.info[p].facts.role !is Start,
        found(m, facts.context) is None,
        replace_context_post(m, m2r, p, facts, n, next),
        open_in_place_post(m, m2o, p, n, facts, next),
        m2r.wf(),
        m2o.wf(),
    ensures
        m2o.info == m2r.info,
        m2o.links == m2r.links,
        m2o.roots == m2r.roots,
        m2o.nodes.dom() == m2r.nodes.dom(),
        m2o.tabs(m.info[p].group) == m2r.tabs(m.info[p].group),
        forall|h: NodeId| #[trigger]
            m2r.nodes.contains_key(h) && h != m.info[p].group ==> m2o.nodes[h] == m2r.nodes[h],
        m2r.focus == m.focus,
        m2o.focus == m.info[p].group,
{
    let g = m.info[p].group;
    let w = swapped(m, p, n, facts);
    let t = placed_in(m, p, n, facts);
    lemma_placed_in(m, p, n, facts);
    assert(replaced_post(m, m2r, p, n, facts, next));
    assert(taken_over(m, p, n, facts) == w);
    // The panel records: both keep `w`'s facts and groups and its sound
    // marks, and both are well formed, so neither keeps a mark that is not
    // sound in `w`.
    reveal(LayoutModel::marks_wf);
    assert forall|x: PanelId| #[trigger] m2o.info.contains_key(x) implies m2r.info.contains_key(x)
        && m2o.info[x] == m2r.info[x] by {
        assert(w.info.contains_key(x));
        if !w.mark_ok(x) {
            assert(m2o.mark_ok(x));
            assert(m2r.mark_ok(x));
            if m2o.info[x].opened_by is Some {
                let q = m2o.info[x].opened_by.unwrap().0;
                assert(m2o.info.contains_key(q));
                assert(w.info.contains_key(q));
                assert(m2o.info[q].facts == w.info[q].facts);
            }
            if m2r.info[x].opened_by is Some {
                let q = m2r.info[x].opened_by.unwrap().0;
                assert(m2r.info.contains_key(q));
                assert(w.info.contains_key(q));
                assert(m2r.info[q].facts == w.info[q].facts);
            }
        }
    }
    assert(m2o.info =~= m2r.info);
    // The links: both repair `w`'s, judged in arrangements with the same
    // panel records and the same tab groups.
    assert forall|x: NodeId| m2o.is_group(x) == m2r.is_group(x) by {}
    assert forall|l: Link|
        repaired_link(m2o, l, None, None, false) == repaired_link(m2r, l, None, None, false) by {}
    assert(m2o.links =~= m2r.links);
    assert(m2o.nodes.dom() =~= m2r.nodes.dom());
}

/// LT-57 against LT-3 and WF-10: in place of the start panel, the result
/// is exactly what `insert(facts, g, 0)` into the start panel's group `g`
/// leaves, with `g` then focused as `focus` focuses it. So the new panel
/// has no mark, and a link that named the start panel is gone, as after
/// `insert`. The other clauses say the same of the tabs and the panels in
/// literal terms.
pub proof fn lemma_lt57_a_start_panel_goes_as_insert_takes_it(
    m: LayoutModel,
    m2o: LayoutModel,
    m2i: LayoutModel,
    s: PanelId,
    n: PanelId,
    facts: PanelFacts,
    next: nat,
)
    requires
        m.wf(),
        m.info.contains_key(s),
        m.info[s].facts.role is Start,
        open_in_place_post(m, m2o, s, n, facts, next),
        insert_post(m, m2i, m.info[s].group, 0, n, facts, next),
        insert_frame(m, m2i, m.info[s].group, n),
    ensures
        m2o == refocus(m2i, m.info[s].group),
        m2o.tabs(m.info[s].group) == seq![n],
        m2o.info[n].opened_by is None,
        forall|l: Link| #[trigger] m2o.links.contains(l) ==> m.links.contains(l) && !touches(l, s),
        m2o.nodes.dom() == m2i.nodes.dom(),
        m2o.info.dom() == m2i.info.dom(),
        forall|q: PanelId| #[trigger] m2o.info.contains_key(q) ==> m2o.info[q] == m2i.info[q],
{
    let g = m.info[s].group;
    let to = taken_over(m, s, n, facts);
    let t = placed_in(m, s, n, facts);
    let r = refocus(m2i, g);
    lemma_placed_in(m, s, n, facts);
    m.lemma_panel(s);
    // The start panel is its group's single panel (WF-10), so `insert`
    // into that group replaces it.
    assert(m.tabs(g).len() == 1);
    assert(m.tabs(g).index_of(s) == 0);
    assert(replaces_start(m, g));
    assert(m.nodes[g].kind->active == 0);
    assert(m.tabs(g).update(0, n) =~= seq![n]);
    // The trees: `g` holds `n` alone, as its active tab, in both.
    assert(m2i.nodes[g] == t.nodes[g]);
    assert(m2o.nodes =~= m2i.nodes);
    // The panel records. No mark names the start panel, which is neither a
    // navigation panel nor a timeline (WF-12), so every other panel keeps
    // its record, its mark sound.
    reveal(LayoutModel::marks_wf);
    assert forall|x: PanelId| #[trigger] m2o.info.contains_key(x) implies m2i.info.contains_key(x)
        && m2o.info[x] == m2i.info[x] by {
        if x != n {
            assert(m.info.contains_key(x) && x != s);
            assert(m.mark_ok(x));
            if m.info[x].opened_by is Some {
                let q = m.info[x].opened_by.unwrap().0;
                assert(m.info.contains_key(q));
                assert(q != s);
                assert(q != n);
                assert(to.info.contains_key(q));
                assert(to.info[q].facts == m.info[q].facts);
            }
            assert(to.info[x] == m.info[x]);
            assert(t.mark_ok(x));
            assert(m2i.info.contains_key(x));
        }
    }
    assert(m2o.info =~= m2i.info);
    // The links: both repair `m`'s, in the same arrangement.
    lemma_repair_same(m2i, m2o, m.links, None, None, false);
    assert(m2o.links == m2i.links);
    // Focus: both move it to `g` from the same zoom, history and docks.
    assert(m2o.zoomed == r.zoomed);
    assert(m2o.mru == r.mru);
    assert(m2o.dock_visibility == r.dock_visibility);
    assert(m2o.focus == r.focus);
    assert(m2o == r);
    assert forall|l: Link| #[trigger] m2o.links.contains(l) implies m.links.contains(l) && !touches(
        l,
        s,
    ) by {
        let l0 = choose|l0: Link|
            m.links.contains(l0) && #[trigger] repaired_link(m2o, l0, None, None, false) == Some(l);
        assert(l0 == l);
        assert(m2o.link_ok(l));
        assert(!m2o.info.contains_key(s));
    }
}

/// Whether a view opens in place of a panel of this role: one of role
/// `Other`, as a new-tab panel is, or the start panel (LT-57).
fn opens_in_place_role(role: PanelRole) -> (r: bool)
    ensures
        r == (role is Other || role is Start),
{
    is_start(role) || matches!(role, PanelRole::Other)
}

impl Arena {
    /// `open_in_place`: a new panel in `p`'s place, as its group's active
    /// tab, and that group focused (LT-57).
    #[expect(
        clippy::many_single_char_names,
        reason = "the names are those of the property's statement in docs/verification.md"
    )]
    pub(crate) fn open_in_place_op(&mut self, p: PanelId, facts: PanelFacts, next_panel: u64) -> (r:
        Result<PanelId, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(n) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& old(self)@.info.contains_key(p)
                    &&& opens_in_place(old(self)@, p)
                    &&& facts.role !is Start
                    &&& open_in_place_post(old(self)@, final(self)@, p, n, facts, next_panel as nat)
                    &&& next_panel < u64::MAX
                    &&& final(self)@.panels_below(next_panel as nat + 1)
                },
                Err(e) => open_in_place_err(old(self)@, p, facts, next_panel as nat, e),
            },
    {
        let ghost m = self@;
        if !self.has_panel(p) {
            return Err(EditError::Stale);
        }
        let pf = self.panel_facts(p);
        if !opens_in_place_role(pf.role) {
            return Err(EditError::NotInPlace);
        }
        if is_start(facts.role) {
            return Err(EditError::StartPanel);
        }
        if next_panel == u64::MAX {
            return Err(EditError::Exhausted);
        }
        let start = is_start(pf.role);
        let n = PanelId { raw: next_panel };
        let pm = self.panel_mark(p);
        let ls = self.links();
        proof {
            lemma_placed_in(m, p, n, facts);
            // No mark names `p`: a mark names a navigation panel or a
            // timeline (WF-12), and `p` is neither.
            reveal(LayoutModel::marks_wf);
            assert forall|x: PanelId| #[trigger] m.info.contains_key(x) implies swap_opener(
                m.info[x].opened_by,
                p,
                n,
            ) == m.info[x].opened_by by {
                assert(m.mark_ok(x));
            }
        }
        let (g, i) = self.replace_panel(p, n, facts);
        let ghost m1 = self@;
        let ghost w = swapped(m, p, n, facts);
        let ghost s = taken_over(m, p, n, facts);
        proof {
            assert(m.tabs(g).index_of(p) == i as int);
            assert(m1.nodes == w.nodes);
        }
        if !start {
            // `n` takes `p`'s own mark.
            self.table_set_mark(n, pm);
            // Every link end that named `p` names `n`.
            let mut out: Vec<Link> = Vec::new();
            let mut k: usize = 0;
            while k < ls.len()
                invariant
                    k <= ls@.len(),
                    out@.len() == k,
                    forall|y: int| 0 <= y < k ==> #[trigger] out@[y] == swap_link(ls@[y], p, n),
                decreases ls@.len() - k,
            {
                let l = match get(&ls, k) {
                    Link::Target { from, to } => Link::Target {
                        from: if from.same(p) {
                            n
                        } else {
                            from
                        },
                        to,
                    },
                    Link::Filter { from, to } => Link::Filter {
                        from: if from.same(p) {
                            n
                        } else {
                            from
                        },
                        to: if to.same(p) {
                            n
                        } else {
                            to
                        },
                    },
                };
                out.push(l);
                k += 1;
            }
            self.set_links(out);
            proof {
                let m2 = self@;
                assert forall|l: Link| seq_set(out@).contains(l) <==> w.links.contains(l) by {
                    if out@.contains(l) {
                        let y = choose|y: int| 0 <= y < out@.len() && out@[y] == l;
                        assert(ls@.contains(ls@[y]));
                        assert(swap_link(ls@[y], p, n) == l);
                    }
                    if w.links.contains(l) {
                        let l0 = choose|l0: Link|
                            m.links.contains(l0) && #[trigger] swap_link(l0, p, n) == l;
                        assert(ls@.contains(l0));
                        let y = choose|y: int| 0 <= y < ls@.len() && ls@[y] == l0;
                        assert(out@[y] == l);
                    }
                }
                assert(m2.links =~= w.links);
                assert forall|x: PanelId| #[trigger] w.info.contains_key(x) implies m2.info[x]
                    == w.info[x] by {
                    if x != n {
                        assert(m.info.contains_key(x));
                    }
                }
                assert forall|x: PanelId| m2.info.contains_key(x) <==> w.info.contains_key(x) by {}
                assert(m2.info =~= w.info);
                assert(m2 == w);
                lemma_swapped_core(m, m1, p, n, facts);
            }
        }
        let ghost m2 = self@;
        proof {
            if start {
                // The start panel goes as `insert` takes it: the tree edit
                // alone, with no mark and the links as they were.
                assert forall|x: PanelId| #[trigger] s.info.contains_key(x) implies m1.info[x]
                    == s.info[x] by {
                    if x != n {
                        assert(m.info.contains_key(x));
                    }
                }
                assert forall|x: PanelId| m1.info.contains_key(x) <==> s.info.contains_key(x) by {}
                assert(m1.info =~= s.info);
                assert(m1 == s);
            }
            assert(m2 == s);
            assert(m2.core());
            assert(m2.is_group(g));
        }
        self.activate(g, i);
        let ghost m3 = self@;
        proof {
            let pl = LayoutModel {
                nodes: with_kind(s, g, with_active(s, g, m.tabs(g).index_of(p) as nat)),
                ..s
            };
            assert(m3.nodes =~= pl.nodes);
            assert(m3 == pl);
        }
        self.finish(g, None, None, false);
        proof {
            let m4 = self@;
            let t = placed_in(m, p, n, facts);
            assert(t.info == m3.info);
            assert forall|x: PanelId| #[trigger]
                t.info.contains_key(x) && t.mark_ok(x) implies m4.info[x].opened_by
                == t.info[x].opened_by by {
                assert(m3.mark_ok(x));
                reveal(marks_finished);
            }
            assert forall|x: PanelId| #[trigger] m4.info.contains_key(x) implies (
            x.spec_raw() as nat) < next_panel as nat + 1 by {
                assert(m3.info.dom().contains(x));
                if x != n {
                    assert(m.info.contains_key(x));
                }
            }
        }
        Ok(n)
    }
}

impl Layout {
    /// Opens a panel with `facts` in `panel`'s place: what a new-tab panel
    /// does with what is chosen in it (LT-57, D112). A new panel takes
    /// `panel`'s place, in its group and at its tab index, as that group's
    /// active tab, and the group is focused, its dock shown and a zoom on
    /// another group cleared. `panel` goes, and is not recorded among the
    /// closed panels. Every link end and mark that named `panel` names the
    /// new panel, which also takes `panel`'s own mark; those its role
    /// cannot carry are dropped. When `panel` is the start panel, the
    /// result is what `insert` into its group leaves, with that group
    /// focused: the new panel has no mark, and a link that named the start
    /// panel is dropped. Unlike `open` and `replace_context`, it makes the
    /// panel even when another panel shows the same context. One undo
    /// step. Returns the new panel.
    ///
    /// # Errors
    ///
    /// `Stale` when `panel` is not a panel of the workspace (LT-10),
    /// `NotInPlace` when it is a navigation panel or a timeline,
    /// `StartPanel` when `facts` are a start panel's, and `Exhausted` when
    /// the panel counter is spent, in that order. The workspace is
    /// unchanged (LT-2).
    pub fn open_in_place(&mut self, panel: PanelId, facts: PanelFacts) -> (r: Result<
        PanelId,
        EditError,
    >)
        ensures
            (r is Ok) <==> ({
                let m = old(self)@.now;
                &&& m.info.contains_key(panel)
                &&& (m.info[panel].facts.role is Other || m.info[panel].facts.role is Start)
                &&& facts.role !is Start
                &&& old(self)@.next_panel < u64::MAX
            }),
            match r {
                Ok(n) => {
                    let w = old(self)@;
                    &&& w.now.info.contains_key(panel)
                    &&& opens_in_place(w.now, panel)
                    &&& open_in_place_post(w.now, final(self)@.now, panel, n, facts, w.next_panel)
                    &&& final(self)@ == pushed(
                        w,
                        final(self)@.now,
                        1,
                        Seq::empty(),
                    )
                    // LT-57 in literal terms: nothing is recorded in the
                    // closed list, one ID is spent, and the edit is one
                    // undo step.
                    &&& final(self)@.closed == w.closed
                    &&& final(self)@.next_panel == w.next_panel + 1
                    &&& final(self)@.undo.len() >= 1
                    &&& final(self)@.undo.last() == w.now
                    &&& final(self)@.redo.len() == 0
                },
                Err(e) => final(self)@ == old(self)@ && open_in_place_err(
                    old(self)@.now,
                    panel,
                    facts,
                    old(self)@.next_panel,
                    e,
                ),
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut a = self.arena.dup();
        let np = self.next_panel;
        match a.open_in_place_op(panel, facts, np) {
            Err(e) => Err(e),
            Ok(n) => {
                // The replaced panel is not recorded among the closed panels.
                let closed: Vec<ClosedPanel> = Vec::new();
                proof {
                    assert(closed@ =~= Seq::<ClosedPanel>::empty());
                }
                self.commit(a, np + 1, true, true, None, &closed);
                proof {
                    let w = old(self)@;
                    assert(closed_all(w.closed, Seq::<ClosedPanel>::empty()) == w.closed);
                    assert(push_bounded(w.undo, w.now).last() == w.now);
                }
                Ok(n)
            },
        }
    }
}

} // verus!
