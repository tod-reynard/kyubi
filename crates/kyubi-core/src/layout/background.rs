// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Opening a context without moving focus (LT-47): the open the shell asks
//! for when something arrives that the user did not ask for, such as a
//! verification request.
//!
//! Focus moves only on the user's action (docs/ui-and-keyboard.md, "Focus
//! rules"), so [`Layout::open`], which focuses the panel it opens, is not for an
//! arriving request. [`Layout::open_background`] opens the context and
//! leaves the focused group, the focused panel, the zoom and the focus
//! history as they are:
//!
//! - a context that is open already is left exactly as it is, and its
//!   panel is answered;
//! - otherwise one panel is made in the centre's most recently focused tab
//!   group (`default_group`), as the tab after the active one, and the
//!   group goes on showing the tab it showed;
//! - where that group holds the start panel and is not focused, the new
//!   panel takes the start panel's place (WF-10);
//! - where that group holds the start panel and is focused, nothing is
//!   opened: the new panel would take the focused panel's place.
//!
//! No panel opens it, so it follows no target link and makes no mark. It
//! stands behind the profile check of LT-44, as [`Layout::open_within`]
//! does, and since LT-52 it asks the workspace's own profile (LT-48), as
//! the other checked edits do (LT-49): the shell hands it no profile.
//! `background_plan` is the decision, a spec function of the workspace,
//! the facts and the registry's rows; `background_contract` says what
//! carrying it out leaves.
#[cfg(verus_only)]
use super::account::*;
#[cfg(verus_only)]
use super::edit::*;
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
use super::pick::*;
#[cfg(verus_only)]
use super::profile::*;
#[cfg(verus_only)]
use super::repair::*;
use super::util::get;
#[cfg(verus_only)]
use super::util::*;
#[cfg(verus_only)]
use super::*;
use super::{AccountHome, ClosedPanel, Layout, NodeId, PanelFacts, PanelId, admits};
use vstd::prelude::*;

verus! {

/// Why `open_background` opened nothing. Nothing changed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BackgroundError {
    /// The panel is bound to an account that is not at home in the
    /// workspace's profile (D37, D79).
    OtherProfile,
    /// The facts are a start panel's.
    StartPanel,
    /// The centre's most recently focused group holds the start panel and
    /// is focused, so the new panel would take the focused panel's place.
    NoPlace,
    /// The panel counter is spent.
    Exhausted,
}

/// What a background open does.
pub ghost enum BackgroundPlan {
    /// Nothing: it is refused for this reason.
    Refuse(BackgroundError),
    /// Nothing: this panel shows the context already.
    Shown(PanelId),
    /// A new panel becomes the tab after the active one of this group,
    /// which keeps its active tab.
    Tab(NodeId),
    /// A new panel takes the place of the start panel, the single panel of
    /// this group, which is not the focused one.
    Replace(NodeId),
}

/// LT-47, LT-52. What `open_background(facts, homes)` does in workspace
/// `w`, in this order. A panel that is not admitted in the workspace's own
/// profile, `w.profile` (LT-48), is refused before anything else (LT-44),
/// and so are a start panel's
/// facts. A context that is open is left as it is (LT-19 names the panel).
/// Otherwise a panel is made in the centre's most recently focused tab
/// group: in the start panel's place when the group holds it and is not
/// focused, nowhere when the group holds it and is focused, and else as a
/// tab that is not activated. A spent panel counter refuses the panel that
/// would be made.
pub open spec fn background_plan(
    w: WorkspaceModel,
    facts: PanelFacts,
    homes: Seq<AccountHome>,
) -> BackgroundPlan {
    let m = w.now;
    let g = default_group(m);
    if !spec_admits(homes, w.profile, facts.accounts) {
        BackgroundPlan::Refuse(BackgroundError::OtherProfile)
    } else if facts.role is Start {
        BackgroundPlan::Refuse(BackgroundError::StartPanel)
    } else if found(m, facts.context) is Some {
        BackgroundPlan::Shown(found(m, facts.context).unwrap())
    } else if replaces_start(m, g) && g == m.focus {
        BackgroundPlan::Refuse(BackgroundError::NoPlace)
    } else if w.next_panel == u64::MAX {
        BackgroundPlan::Refuse(BackgroundError::Exhausted)
    } else if replaces_start(m, g) {
        BackgroundPlan::Replace(g)
    } else {
        BackgroundPlan::Tab(g)
    }
}

/// LT-47. The arrangement after panel `p` with `facts` became the tab after
/// the active one of group `g`: the group lists it there and keeps its
/// active tab, `p` is recorded as held by `g` and carries no mark, and
/// nothing else is different.
pub open spec fn background_tab(
    m: LayoutModel,
    facts: PanelFacts,
    g: NodeId,
    p: PanelId,
) -> LayoutModel {
    let active = m.nodes[g].kind->active;
    LayoutModel {
        nodes: with_kind(
            m,
            g,
            KindModel::TabGroup {
                panels: m.tabs(g).insert(active as int + 1, p),
                active,
                collapsed: m.nodes[g].kind->collapsed,
            },
        ),
        info: m.info.insert(p, PanelInfoModel { facts, opened_by: None, group: g }),
        ..m
    }
}

/// LT-47. The arrangement after panel `p` with `facts` took the place of
/// the start panel, the single panel of group `g`: the group holds `p`
/// alone, the start panel's record is gone, a link that named the start
/// panel is dropped (LT-18), and nothing else is different.
pub open spec fn background_replaced(
    m: LayoutModel,
    facts: PanelFacts,
    g: NodeId,
    p: PanelId,
) -> LayoutModel {
    let start = m.tabs(g)[0];
    let trees = LayoutModel {
        nodes: with_kind(
            m,
            g,
            KindModel::TabGroup {
                panels: seq![p],
                active: 0,
                collapsed: m.nodes[g].kind->collapsed,
            },
        ),
        info: m.info.remove(start).insert(p, PanelInfoModel { facts, opened_by: None, group: g }),
        ..m
    };
    LayoutModel { links: repaired_links(trees, m.links, None, None, false), ..trees }
}

/// LT-47. What `open_background(facts, homes)` leaves of workspace
/// `w` when it answers `r`: `w2`. A refusal and a context that is open
/// change nothing. A panel that is made takes the next panel ID, and the
/// edit is recorded as every edit that changes the panel set is (LT-36):
/// the arrangement it replaced is pushed onto the undo stack and the redo
/// stack is emptied. No panel is recorded as closed, since the start panel
/// never is (WF-10).
pub open spec fn background_contract(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    facts: PanelFacts,
    homes: Seq<AccountHome>,
    r: Result<PanelId, BackgroundError>,
) -> bool {
    match background_plan(w, facts, homes) {
        BackgroundPlan::Refuse(e) => r == Err::<PanelId, BackgroundError>(e) && w2 == w,
        BackgroundPlan::Shown(q) => r == Ok::<PanelId, BackgroundError>(q) && w2 == w,
        BackgroundPlan::Tab(g) => r matches Ok(p) && (p.spec_raw() == w.next_panel && w2 == pushed(
            w,
            background_tab(w.now, facts, g, p),
            1,
            Seq::empty(),
        )),
        BackgroundPlan::Replace(g) => r matches Ok(p) && (p.spec_raw() == w.next_panel && w2
            == pushed(w, background_replaced(w.now, facts, g, p), 1, Seq::empty())),
    }
}

/// LT-52. The answer of a background open is the profile's refusal.
pub open spec fn is_background_other_profile(r: Result<PanelId, BackgroundError>) -> bool {
    match r {
        Err(BackgroundError::OtherProfile) => true,
        _ => false,
    }
}

impl Layout {
    /// Opens the context of `facts` without moving focus, and returns the
    /// panel that shows it: the one that showed it already, or the one
    /// that was made. `homes` are the registry's rows, as [`admits`] reads
    /// them. The profile asked about is the workspace's own (LT-52).
    ///
    /// LT-47: the focused group, the focused panel and its record, the zoom
    /// and the focus history are the same afterwards, whatever the answer.
    /// A context that is open is left exactly as it is: its panel is not
    /// revealed, its tab is not activated, and nothing is pushed onto the
    /// undo stack. Otherwise one panel is made, unmarked, in the centre's
    /// most recently focused tab group, which is the focused group when
    /// focus is in the centre: as the tab after the active one, the group
    /// showing the tab it showed; or, where that group holds the start
    /// panel and is not focused, in the start panel's place. No other panel
    /// leaves, no link is made, and nothing outside that group changes. The
    /// edit is one undo step (LT-36).
    ///
    /// # Errors
    ///
    /// `OtherProfile` when the panel is bound to an account that is not at
    /// home in the workspace's profile, before any other refusal (LT-44,
    /// LT-52); `StartPanel`
    /// when `facts` are a start panel's; and, for a context that is not
    /// open, `NoPlace` when the centre's most recently focused group holds
    /// the start panel and is focused, then `Exhausted` when the panel
    /// counter is spent. The workspace is unchanged (LT-2).
    pub fn open_background(&mut self, facts: PanelFacts, homes: &[AccountHome]) -> (r: Result<
        PanelId,
        BackgroundError,
    >)
        ensures
            background_contract(old(self)@, final(self)@, facts, homes@, r),
            // LT-52. The workspace keeps its profile (LT-48), and the
            // profile's refusal is the answer exactly when the facts are
            // not admitted in it (the clause on `OtherProfile` below).
            final(self)@.profile == old(self)@.profile,
            is_background_other_profile(r) <==> !spec_admits(
                homes@,
                old(self)@.profile,
                facts.accounts,
            ),
            // LT-47 a second time, without the plan. Focus is where it
            // was: the focused group, the focused panel with its record,
            // the zoom and the focus history.
            final(self)@.now.focus == old(self)@.now.focus,
            final(self)@.now.focused_panel() == old(self)@.now.focused_panel(),
            final(self)@.now.info[final(self)@.now.focused_panel()] == old(self)@.now.info[old(
                self,
            )@.now.focused_panel()],
            final(self)@.now.zoomed == old(self)@.now.zoomed,
            final(self)@.now.mru == old(self)@.now.mru,
            // A refusal changes nothing, and neither does a context that
            // was open.
            r is Err ==> final(self)@ == old(self)@,
            r matches Ok(p) ==> (old(self)@.now.info.contains_key(p) ==> final(self)@ == old(
                self,
            )@),
            // The panel answered shows the context.
            r matches Ok(p) ==> (final(self)@.now.info.contains_key(p)
                && final(self)@.now.info[p].facts.context == facts.context),
            // A panel that was made is new, has the facts given and no
            // mark, and stands in a tab group of the centre that was
            // there, without being the focused panel.
            r matches Ok(p) ==> (!old(self)@.now.info.contains_key(p) ==> {
                let m = old(self)@.now;
                let m2 = final(self)@.now;
                let g = m2.info[p].group;
                &&& p.spec_raw() == old(self)@.next_panel
                &&& m2.info[p].facts == facts
                &&& m2.info[p].opened_by is None
                &&& m.is_group(g)
                &&& m2.is_group(g)
                &&& m2.nodes[g].region is Centre
                &&& m2.tabs(g).contains(p)
                &&& p
                    != m2.focused_panel()
                // That group is the centre's most recently focused one, or
                // the centre's first when none was focused: the focused
                // group when focus is in the centre, no group of the
                // centre stands before it in the focus history, and the
                // history holds it when it holds a group of the centre.
                &&& g == default_group(m)
                &&& (m.nodes[m.focus].region is Centre ==> g == m.focus)
                &&& forall|i: int, j: int|
                    #![trigger m.mru[i], m.mru[j]]
                    0 <= j < i < m.mru.len() && m.mru[i] == g
                        ==> m.nodes[m.mru[j]].region !is Centre
                &&& forall|j: int|
                    0 <= j < m.mru.len() && m.nodes[#[trigger] m.mru[j]].region is Centre
                        ==> m.mru.contains(
                        g,
                    )
                // Only that group differs, and only in its tabs.
                &&& m2.nodes == m.nodes.insert(g, m2.nodes[g])
                &&& m2.nodes[g] == (NodeModel { kind: m2.nodes[g].kind, ..m.nodes[g] })
                &&& m2.roots == m.roots
                &&& m2.dock_size == m.dock_size
                &&& m2.dock_visibility
                    == m.dock_visibility
                // Every panel that was there and is no start panel stays,
                // with the record it had, and no other panel joins.
                &&& forall|q: PanelId| #[trigger]
                    m.info.contains_key(q) && m.info[q].facts.role !is Start
                        ==> m2.info.contains_key(q) && m2.info[q] == m.info[q]
                &&& forall|q: PanelId| #[trigger]
                    m2.info.contains_key(q) ==> q == p || m.info.contains_key(
                        q,
                    )
                // The group is collapsed or not as it was.
                &&& m2.nodes[g].kind->collapsed
                    == m.nodes[g].kind->collapsed
                // In a group that did not hold the start panel, the panel
                // is the tab after the one the group shows; the group shows
                // the tab it showed, and its other tabs stand as they
                // stood.
                &&& (!replaces_start(m, g) ==> {
                    let at = m.nodes[g].kind->active as int + 1;
                    &&& m2.nodes[g].kind->active == m.nodes[g].kind->active
                    &&& m2.tabs(g)[at] == p
                    &&& m2.tabs(g).remove(at) == m.tabs(g)
                    &&& m2.tabs(g)[m2.nodes[g].kind->active as int] == m.tabs(
                        g,
                    )[m.nodes[g].kind->active as int]
                })
                // In the start panel's group it is the single tab.
                &&& (replaces_start(m, g) ==> m2.tabs(g) == seq![
                    p,
                ])
                // No link is made. None is dropped where no start panel
                // left, and where one left, only a link that is no longer
                // sound (LT-18).
                &&& forall|l: Link| #[trigger] m2.links.contains(l) ==> m.links.contains(l)
                &&& (!replaces_start(m, g) ==> m2.links == m.links)
                &&& forall|l: Link| #[trigger]
                    m.links.contains(l) && m2.link_ok(l) ==> m2.links.contains(
                        l,
                    )
                // One undo step, and nothing recorded as closed.
                &&& final(self)@.next_panel == old(self)@.next_panel + 1
                &&& final(self)@.undo.len() >= 1
                &&& final(self)@.undo.last() == m
                &&& final(self)@.redo.len() == 0
                &&& final(self)@.closed == old(self)@.closed
            }),
            // Each refusal, exactly when.
            r == Err::<PanelId, BackgroundError>(BackgroundError::OtherProfile) <==> !spec_admits(
                homes@,
                old(self)@.profile,
                facts.accounts,
            ),
            r == Err::<PanelId, BackgroundError>(BackgroundError::StartPanel) <==> spec_admits(
                homes@,
                old(self)@.profile,
                facts.accounts,
            ) && facts.role is Start,
            // A context that is open is answered, and only then is the
            // panel answered one that was there.
            (r matches Ok(p) && old(self)@.now.info.contains_key(p)) <==> spec_admits(
                homes@,
                old(self)@.profile,
                facts.accounts,
            ) && facts.role !is Start && found(old(self)@.now, facts.context) is Some,
            r matches Ok(p) ==> (old(self)@.now.info.contains_key(p) ==> found(
                old(self)@.now,
                facts.context,
            ) == Some(p)),
            r == Err::<PanelId, BackgroundError>(BackgroundError::NoPlace) <==> {
                let m = old(self)@.now;
                &&& spec_admits(homes@, old(self)@.profile, facts.accounts)
                &&& facts.role !is Start
                &&& found(m, facts.context) is None
                &&& replaces_start(m, default_group(m))
                &&& default_group(m) == m.focus
            },
            r == Err::<PanelId, BackgroundError>(BackgroundError::Exhausted) <==> {
                let m = old(self)@.now;
                &&& spec_admits(homes@, old(self)@.profile, facts.accounts)
                &&& facts.role !is Start
                &&& found(m, facts.context) is None
                &&& !(replaces_start(m, default_group(m)) && default_group(m) == m.focus)
                &&& old(self)@.next_panel == u64::MAX
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let ghost w = self@;
        let ghost m = self@.now;
        if !admits(homes, self.profile, facts.accounts) {
            return Err(BackgroundError::OtherProfile);
        }
        if is_start(facts.role) {
            return Err(BackgroundError::StartPanel);
        }
        if let Some(q) = self.arena.find_op(facts.context) {
            return Ok(q);
        }
        let g = self.arena.default_group_op();
        proof {
            m.lemma_node(g);
            m.lemma_tab(g, 0);
        }
        let tabs = self.arena.tabs(g);
        let first = get(&tabs, 0);
        let replaces = is_start(self.arena.panel_facts(first).role);
        if replaces && g.same(self.arena.focus()) {
            return Err(BackgroundError::NoPlace);
        }
        let np = self.next_panel;
        if np == u64::MAX {
            return Err(BackgroundError::Exhausted);
        }
        let p = PanelId { raw: np };
        let mut a = self.arena.dup();
        if replaces {
            let _r = a.replace_panel(first, p, facts);
            proof {
                assert(m.tabs(g).update(0, p) =~= seq![p]);
            }
            a.fix_links(None, None, false);
        } else {
            let act = self.arena.active(g);
            a.add_panel(g, act + 1, p, facts, act);
        }
        proof {
            assert(a@ == background_made(m, facts, p));
            lemma_background_made_wf(m, facts, p, np as nat);
        }
        let closed: Vec<ClosedPanel> = Vec::new();
        self.commit(a, np + 1, true, true, None, &closed);
        proof {
            lemma_lt47_a_background_panel_lands_in_the_centre(m);
            lemma_background_keeps_focus(m, facts, p);
            lemma_background_made_post(m, facts, p);
            lemma_one_undo_step(w, a@);
        }
        Ok(p)
    }
}

/// The arrangement a background open makes in `m`: panel `p` with `facts`
/// in the centre's most recently focused group, in the start panel's place
/// or as the tab after the active one.
spec fn background_made(m: LayoutModel, facts: PanelFacts, p: PanelId) -> LayoutModel {
    let g = default_group(m);
    if replaces_start(m, g) {
        background_replaced(m, facts, g, p)
    } else {
        background_tab(m, facts, g, p)
    }
}

/// The tab group at an edge of `n`'s subtree is a tab group of `n`'s
/// region.
pub(crate) proof fn lemma_edge_leaf_is_a_group(m: LayoutModel, n: NodeId, last: bool)
    requires
        m.core(),
        m.nodes.contains_key(n),
    ensures
        m.is_group(edge_leaf(m.nodes, n, last)),
        m.nodes[edge_leaf(m.nodes, n, last)].region == m.nodes[n].region,
    decreases MAX_DEPTH - m.nodes[n].depth,
{
    m.lemma_node(n);
    if m.is_split(n) {
        let ch = m.children(n);
        let i = if last {
            ch.len() - 1
        } else {
            0
        };
        m.lemma_child(n, i);
        lemma_edge_leaf_is_a_group(m, ch[i], last);
    }
}

/// Some panel that shows `key` has the least ID of those that do.
proof fn lemma_least_showing_exists(m: LayoutModel, key: ContextKey, q: PanelId)
    requires
        m.info.contains_key(q),
        m.info[q].facts.context == key,
    ensures
        exists|p: PanelId| least_showing(m, key, p),
    decreases q.spec_raw(),
{
    if !least_showing(m, key, q) {
        let q2 = choose|q2: PanelId|
            m.info.contains_key(q2) && m.info[q2].facts.context == key && !(q.spec_raw()
                <= q2.spec_raw());
        lemma_least_showing_exists(m, key, q2);
    }
}

/// LT-19: no panel shows a context that `found` does not find.
pub(crate) proof fn lemma_found_none(m: LayoutModel, key: ContextKey)
    requires
        found(m, key) is None,
    ensures
        forall|q: PanelId| #[trigger] m.info.contains_key(q) ==> m.info[q].facts.context != key,
{
    lemma_first_such(m.mru, holds(m, key));
    assert forall|q: PanelId| #[trigger] m.info.contains_key(q) implies m.info[q].facts.context
        != key by {
        if m.info[q].facts.context == key {
            lemma_least_showing_exists(m, key, q);
        }
    }
}

/// LT-19: a context that one panel alone shows is found in that panel.
proof fn lemma_found_alone(m: LayoutModel, key: ContextKey, p: PanelId)
    requires
        m.info.contains_key(p),
        m.info[p].facts.context == key,
        forall|q: PanelId| #[trigger]
            m.info.contains_key(q) && m.info[q].facts.context == key ==> q == p,
    ensures
        found(m, key) == Some(p),
{
    lemma_first_such(m.mru, holds(m, key));
    match first_such(m.mru, holds(m, key)) {
        Some(h) => {
            lemma_first_such(m.tabs(h), shows(m, key));
        },
        None => {
            assert(least_showing(m, key, p));
        },
    }
}

/// What a background open that makes a panel leaves of the panel records:
/// `p` with `facts` in `default_group(m)`, and every other panel as it was.
proof fn lemma_background_records(m: LayoutModel, facts: PanelFacts, p: PanelId)
    requires
        m.wf(),
        !m.info.contains_key(p),
    ensures
        ({
            let m2 = background_made(m, facts, p);
            &&& m2.info.contains_key(p)
            &&& m2.info[p] == (PanelInfoModel { facts, opened_by: None, group: default_group(m) })
            &&& forall|q: PanelId| #[trigger]
                m2.info.contains_key(q) && q != p ==> m.info.contains_key(q) && m2.info[q]
                    == m.info[q]
            &&& forall|q: PanelId| #[trigger]
                m.info.contains_key(q) && !(replaces_start(m, default_group(m)) && q == m.tabs(
                    default_group(m),
                )[0]) ==> m2.info.contains_key(q)
        }),
{
}

/// A background open that makes a panel leaves a well-formed arrangement,
/// whose panel IDs stay below the counter it advanced.
proof fn lemma_background_made_wf(m: LayoutModel, facts: PanelFacts, p: PanelId, n: nat)
    requires
        m.wf(),
        m.panels_below(n),
        p.spec_raw() == n,
        facts.role !is Start,
        background_made(m, facts, p).core(),
    ensures
        background_made(m, facts, p).wf(),
        background_made(m, facts, p).panels_below(n + 1),
{
    let g = default_group(m);
    let m2 = background_made(m, facts, p);
    lemma_lt47_a_background_panel_lands_in_the_centre(m);
    lemma_background_records(m, facts, p);
    reveal(LayoutModel::marks_wf);
    reveal(LayoutModel::links_wf);
    assert forall|l: Link| #[trigger] m2.links.contains(l) implies m2.link_ok(l) by {
        if replaces_start(m, g) {
            let t = LayoutModel { links: m.links, ..m2 };
            let k = choose|k: Link|
                m.links.contains(k) && #[trigger] repaired_link(t, k, None, None, false) == Some(l);
            assert(k == l);
        } else {
            assert(m.link_ok(l));
        }
    }
}

/// LT-47: a background open that makes a panel keeps the focused group,
/// the focused panel with its record, the zoom and the focus history, and
/// the panel it makes is not the focused one.
proof fn lemma_background_keeps_focus(m: LayoutModel, facts: PanelFacts, p: PanelId)
    requires
        m.wf(),
        !m.info.contains_key(p),
        !(replaces_start(m, default_group(m)) && default_group(m) == m.focus),
    ensures
        ({
            let m2 = background_made(m, facts, p);
            &&& m2.focus == m.focus
            &&& m2.focused_panel() == m.focused_panel()
            &&& m2.info[m2.focused_panel()] == m.info[m.focused_panel()]
            &&& m2.zoomed == m.zoomed
            &&& m2.mru == m.mru
            &&& p != m2.focused_panel()
        }),
{
    let g = default_group(m);
    let f = m.focus;
    let act = m.nodes[f].kind->active as int;
    m.lemma_node(f);
    m.lemma_tab(f, act);
    lemma_lt47_a_background_panel_lands_in_the_centre(m);
    m.lemma_node(g);
    m.lemma_tab(g, 0);
    lemma_background_records(m, facts, p);
    if f == g {
        m.tabs(g).insert_ensures(act + 1, p);
    }
}

/// LT-47's second statement of a background open that makes a panel: what
/// it leaves of the trees, the panel records and the links.
proof fn lemma_background_made_post(m: LayoutModel, facts: PanelFacts, p: PanelId)
    requires
        m.wf(),
        !m.info.contains_key(p),
        facts.role !is Start,
    ensures
        ({
            let m2 = background_made(m, facts, p);
            let g = m2.info[p].group;
            &&& m2.info.contains_key(p)
            &&& m2.info[p].facts == facts
            &&& m2.info[p].opened_by is None
            &&& m.is_group(g)
            &&& m2.is_group(g)
            &&& m2.nodes[g].region is Centre
            &&& m2.tabs(g).contains(p)
            &&& g == default_group(m)
            &&& m2.nodes == m.nodes.insert(g, m2.nodes[g])
            &&& m2.nodes[g] == (NodeModel { kind: m2.nodes[g].kind, ..m.nodes[g] })
            &&& m2.roots == m.roots
            &&& m2.dock_size == m.dock_size
            &&& m2.dock_visibility == m.dock_visibility
            &&& forall|q: PanelId| #[trigger]
                m.info.contains_key(q) && m.info[q].facts.role !is Start ==> m2.info.contains_key(q)
                    && m2.info[q] == m.info[q]
            &&& forall|q: PanelId| #[trigger]
                m2.info.contains_key(q) ==> q == p || m.info.contains_key(q)
            &&& m2.nodes[g].kind->collapsed == m.nodes[g].kind->collapsed
            &&& (!replaces_start(m, g) ==> {
                let at = m.nodes[g].kind->active as int + 1;
                &&& m2.nodes[g].kind->active == m.nodes[g].kind->active
                &&& m2.tabs(g)[at] == p
                &&& m2.tabs(g).remove(at) == m.tabs(g)
                &&& m2.tabs(g)[m2.nodes[g].kind->active as int] == m.tabs(
                    g,
                )[m.nodes[g].kind->active as int]
            })
            &&& (replaces_start(m, g) ==> m2.tabs(g) == seq![p])
            &&& forall|l: Link| #[trigger] m2.links.contains(l) ==> m.links.contains(l)
            &&& (!replaces_start(m, g) ==> m2.links == m.links)
            &&& forall|l: Link| #[trigger]
                m.links.contains(l) && m2.link_ok(l) ==> m2.links.contains(l)
        }),
{
    let g = default_group(m);
    let m2 = background_made(m, facts, p);
    lemma_lt47_a_background_panel_lands_in_the_centre(m);
    lemma_background_records(m, facts, p);
    m.lemma_node(g);
    if replaces_start(m, g) {
        assert(m2.tabs(g)[0] == p);
        let t = LayoutModel { links: m.links, ..m2 };
        assert forall|l: Link| #[trigger] m2.links.contains(l) implies m.links.contains(l) by {
            let k = choose|k: Link|
                m.links.contains(k) && #[trigger] repaired_link(t, k, None, None, false) == Some(l);
            assert(k == l);
        }
        assert forall|l: Link| #[trigger]
            m.links.contains(l) && m2.link_ok(l) implies m2.links.contains(l) by {
            assert(repaired_link(t, l, None, None, false) == Some(l));
        }
    } else {
        let at = m.nodes[g].kind->active as int + 1;
        m.tabs(g).insert_ensures(at, p);
        assert(m2.tabs(g).remove(at) =~= m.tabs(g));
    }
}

/// An edit recorded as one undo step pushes the arrangement it replaced
/// and records no closed panel.
proof fn lemma_one_undo_step(w: WorkspaceModel, now: LayoutModel)
    ensures
        pushed(w, now, 1, Seq::empty()).undo.len() >= 1,
        pushed(w, now, 1, Seq::empty()).undo.last() == w.now,
        pushed(w, now, 1, Seq::empty()).closed == w.closed,
{
}

/// LT-47. Where a background open makes its panel, in a well-formed
/// arrangement: `default_group` is a tab group of the centre; it is the
/// focused group when focus is in the centre; and otherwise, when the focus
/// history holds a tab group of the centre, it is the first one the history
/// holds, so no group of the centre was focused more recently.
pub proof fn lemma_lt47_a_background_panel_lands_in_the_centre(m: LayoutModel)
    requires
        m.wf(),
    ensures
        m.is_group(default_group(m)),
        m.nodes[default_group(m)].region is Centre,
        m.nodes[m.focus].region is Centre ==> default_group(m) == m.focus,
        forall|i: int, j: int|
            #![trigger m.mru[i], m.mru[j]]
            0 <= j < i < m.mru.len() && m.mru[i] == default_group(m)
                ==> m.nodes[m.mru[j]].region !is Centre,
        forall|j: int|
            0 <= j < m.mru.len() && m.nodes[#[trigger] m.mru[j]].region is Centre
                ==> m.mru.contains(default_group(m)),
{
    let pred = pick_pred(m.nodes, Some(Region::Centre), None, false);
    lemma_first_such(m.mru, pred);
    m.lemma_roots();
    match first_such(m.mru, pred) {
        Some(g) => {
            let k = choose|k: int|
                0 <= k < m.mru.len() && m.mru[k] == g && pred(g) && forall|j: int|
                    0 <= j < k ==> !pred(#[trigger] m.mru[j]);
            assert forall|i: int, j: int|
                #![trigger m.mru[i], m.mru[j]]
                0 <= j < i < m.mru.len() && m.mru[i]
                    == g implies m.nodes[m.mru[j]].region !is Centre by {
                assert(m.is_group(m.mru[j]));
                if i != k {
                    assert(m.mru[i] == m.mru[k]);
                }
                assert(!pred(m.mru[j]));
            }
        },
        None => {
            lemma_edge_leaf_is_a_group(m, m.roots[Region::Centre], false);
            assert forall|j: int|
                0 <= j < m.mru.len() implies m.nodes[#[trigger] m.mru[j]].region !is Centre by {
                assert(!pred(m.mru[j]));
                assert(m.is_group(m.mru[j]));
            }
        },
    }
}

/// LT-47. An arriving request that is repeated makes one panel: after a
/// background open that answered a panel, the same open answers that panel
/// again and changes nothing.
pub proof fn lemma_lt47_a_repeated_background_open_makes_nothing(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    w3: WorkspaceModel,
    facts: PanelFacts,
    homes: Seq<AccountHome>,
    r: Result<PanelId, BackgroundError>,
    again: Result<PanelId, BackgroundError>,
)
    requires
        w.wf(),
        w2.wf(),
        background_contract(w, w2, facts, homes, r),
        r is Ok,
        background_contract(w2, w3, facts, homes, again),
    ensures
        again == r,
        w3 == w2,
{
    let m = w.now;
    match background_plan(w, facts, homes) {
        BackgroundPlan::Tab(_) | BackgroundPlan::Replace(_) => {
            let p = r->Ok_0;
            lemma_found_none(m, facts.context);
            lemma_background_records(m, facts, p);
            lemma_found_alone(w2.now, facts.context, p);
        },
        _ => {},
    }
}

/// LT-47 and LT-45. A background open names no account its workspace did
/// not name before, apart from the one its facts are bound to; and a
/// workspace that holds only its profile's accounts still does afterwards,
/// whatever the answer.
pub proof fn lemma_lt47_a_background_open_keeps_a_window_to_its_profile(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    facts: PanelFacts,
    homes: Seq<AccountHome>,
    r: Result<PanelId, BackgroundError>,
)
    requires
        w.wf(),
        w2.wf(),
        background_contract(w, w2, facts, homes, r),
    ensures
        forall|a: AcctRef| #[trigger] spec_names(w2, a) ==> spec_names(w, a) || bound_to(facts, a),
        // LT-52: the profile is the workspace's own and stays (LT-48), so
        // a workspace within its profile (LT-51) still is.
        w2.profile == w.profile,
        spec_confined(w, homes, w.profile) ==> spec_confined(w2, homes, w2.profile),
{
    let m = w.now;
    match background_plan(w, facts, homes) {
        BackgroundPlan::Tab(_) | BackgroundPlan::Replace(_) => {
            let p = r->Ok_0;
            let m2 = w2.now;
            lemma_background_records(m, facts, p);
            assert forall|a: AcctRef| #[trigger] spec_names(w2, a) implies spec_names(w, a)
                || bound_to(facts, a) by {
                if arrangement_names(m2, a) {
                } else if exists|i: int|
                    0 <= i < w2.jumps.len() && bound_to(#[trigger] w2.jumps[i], a) {
                    let i = choose|i: int|
                        0 <= i < w2.jumps.len() && bound_to(#[trigger] w2.jumps[i], a);
                    lemma_jumps_after_names(w.jumps, w.jump_at, m2, a, i);
                } else if exists|i: int|
                    0 <= i < w2.undo.len() && arrangement_names(#[trigger] w2.undo[i], a) {
                    let i = choose|i: int|
                        0 <= i < w2.undo.len() && arrangement_names(#[trigger] w2.undo[i], a);
                }
            }
        },
        _ => {},
    }
}

/// LT-52. The profile a background open asks about is the workspace's own
/// and nothing the caller hands it. The profile's refusal is the plan
/// exactly when the facts are not admitted in `w.profile`. And of two
/// workspaces that differ in their profile alone, each is asked about its
/// own: the one whose profile does not admit the facts refuses them, and
/// where both admit them the plan is the same.
pub proof fn lemma_lt52_a_background_open_asks_the_workspaces_own_profile(
    w: WorkspaceModel,
    facts: PanelFacts,
    homes: Seq<AccountHome>,
    other: ProfileRef,
)
    ensures
        background_plan(w, facts, homes) == BackgroundPlan::Refuse(BackgroundError::OtherProfile)
            <==> !spec_admits(homes, w.profile, facts.accounts),
        ({
            let moved = WorkspaceModel { profile: other, ..w };
            &&& !spec_admits(homes, other, facts.accounts) ==> background_plan(moved, facts, homes)
                == BackgroundPlan::Refuse(BackgroundError::OtherProfile)
            &&& spec_admits(homes, other, facts.accounts) && spec_admits(
                homes,
                w.profile,
                facts.accounts,
            ) ==> background_plan(moved, facts, homes) == background_plan(w, facts, homes)
        }),
{
}

/// LT-52 in values. Account `a` is at home in profile `p` and account `b`
/// in profile `q`. A background open of a panel bound to `a` is refused
/// with `OtherProfile` and changes nothing in a workspace of profile `q`,
/// whatever else is true of the workspace, and is not refused for the
/// profile in a workspace of profile `p`. A panel that spans all accounts,
/// or names none, is never refused for the profile.
pub proof fn lemma_lt52_which_workspace_refuses_in_values(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    facts: PanelFacts,
    r: Result<PanelId, BackgroundError>,
    a: AcctRef,
    b: AcctRef,
    p: ProfileRef,
    q: ProfileRef,
)
    requires
        a != b,
        p != q,
        background_contract(
            w,
            w2,
            facts,
            seq![AccountHome { account: a, profile: p }, AccountHome { account: b, profile: q }],
            r,
        ),
    ensures
        facts.accounts == PanelAccounts::One(a) && w.profile == q ==> r == Err::<
            PanelId,
            BackgroundError,
        >(BackgroundError::OtherProfile) && w2 == w,
        facts.accounts == PanelAccounts::One(a) && w.profile == p ==> r != Err::<
            PanelId,
            BackgroundError,
        >(BackgroundError::OtherProfile),
        facts.accounts == PanelAccounts::One(b) && w.profile == p ==> r == Err::<
            PanelId,
            BackgroundError,
        >(BackgroundError::OtherProfile) && w2 == w,
        facts.accounts is All || facts.accounts is NoAccount ==> r != Err::<
            PanelId,
            BackgroundError,
        >(BackgroundError::OtherProfile),
{
}

} // verus!
