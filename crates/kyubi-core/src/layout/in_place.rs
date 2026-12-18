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
#[cfg(verus_only)]
use super::edit::*;
#[cfg(verus_only)]
use super::links::*;
#[cfg(verus_only)]
use super::local::*;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::moves::*;
#[cfg(verus_only)]
use super::open::*;
#[cfg(verus_only)]
use super::repair::*;
#[cfg(verus_only)]
use super::*;
use super::{EditError, Layout, PanelFacts, PanelId};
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
        // A stub (D71): the verus-prover writes the body. It refuses every
        // call, which the contract refuses. It reads its arguments so that
        // the build without Verus has none unused.
        let _ = (&*self, panel, facts);
        Err(EditError::Stale)
    }
}

} // verus!
