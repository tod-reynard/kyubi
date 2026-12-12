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
//! does. `background_plan` is the decision, a spec function of the
//! workspace, the facts and the registry's rows; `background_contract`
//! says what carrying it out leaves.
#[cfg(verus_only)]
use super::account::*;
#[cfg(verus_only)]
use super::edit::*;
#[cfg(verus_only)]
use super::local::*;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::moves::*;
#[cfg(verus_only)]
use super::open::*;
#[cfg(verus_only)]
use super::profile::*;
#[cfg(verus_only)]
use super::repair::*;
#[cfg(verus_only)]
use super::*;
use super::{AccountHome, Layout, NodeId, PanelFacts, PanelId, ProfileRef};
use vstd::prelude::*;

verus! {

/// Why `open_background` opened nothing. Nothing changed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BackgroundError {
    /// The panel is bound to an account that is not at home in the
    /// window's profile (D37).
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

/// LT-47. What `open_background(facts, homes, window)` does in workspace
/// `w`, in this order. A panel that is not admitted in the window's profile
/// is refused before anything else (LT-44), and so are a start panel's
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
    window: ProfileRef,
) -> BackgroundPlan {
    let m = w.now;
    let g = default_group(m);
    if !spec_admits(homes, window, facts.accounts) {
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

/// LT-47. What `open_background(facts, homes, window)` leaves of workspace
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
    window: ProfileRef,
    r: Result<PanelId, BackgroundError>,
) -> bool {
    match background_plan(w, facts, homes, window) {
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

impl Layout {
    /// Opens the context of `facts` in a window of profile `window` without
    /// moving focus, and returns the panel that shows it: the one that
    /// showed it already, or the one that was made. `homes` are the
    /// registry's rows, as [`admits`](super::admits) reads them.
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
    /// home in `window`, before any other refusal (LT-44); `StartPanel`
    /// when `facts` are a start panel's; and, for a context that is not
    /// open, `NoPlace` when the centre's most recently focused group holds
    /// the start panel and is focused, then `Exhausted` when the panel
    /// counter is spent. The workspace is unchanged (LT-2).
    pub fn open_background(
        &mut self,
        facts: PanelFacts,
        homes: &[AccountHome],
        window: ProfileRef,
    ) -> (r: Result<PanelId, BackgroundError>)
        ensures
            background_contract(old(self)@, final(self)@, facts, homes@, window, r),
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
                window,
                facts.accounts,
            ),
            r == Err::<PanelId, BackgroundError>(BackgroundError::StartPanel) <==> spec_admits(
                homes@,
                window,
                facts.accounts,
            ) && facts.role is Start,
            // A context that is open is answered, and only then is the
            // panel answered one that was there.
            (r matches Ok(p) && old(self)@.now.info.contains_key(p)) <==> spec_admits(
                homes@,
                window,
                facts.accounts,
            ) && facts.role !is Start && found(old(self)@.now, facts.context) is Some,
            r matches Ok(p) ==> (old(self)@.now.info.contains_key(p) ==> found(
                old(self)@.now,
                facts.context,
            ) == Some(p)),
            r == Err::<PanelId, BackgroundError>(BackgroundError::NoPlace) <==> {
                let m = old(self)@.now;
                &&& spec_admits(homes@, window, facts.accounts)
                &&& facts.role !is Start
                &&& found(m, facts.context) is None
                &&& replaces_start(m, default_group(m))
                &&& default_group(m) == m.focus
            },
            r == Err::<PanelId, BackgroundError>(BackgroundError::Exhausted) <==> {
                let m = old(self)@.now;
                &&& spec_admits(homes@, window, facts.accounts)
                &&& facts.role !is Start
                &&& found(m, facts.context) is None
                &&& !(replaces_start(m, default_group(m)) && default_group(m) == m.focus)
                &&& old(self)@.next_panel == u64::MAX
            },
    {
        // A stub (D77): the code and its proof are the verus-prover's. It
        // reads the workspace and its arguments so that the build without
        // Verus has no unused one.
        let _ = (self.next_panel, facts, homes, window);
        Err(BackgroundError::OtherProfile)
    }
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
    window: ProfileRef,
    r: Result<PanelId, BackgroundError>,
    again: Result<PanelId, BackgroundError>,
)
    requires
        w.wf(),
        w2.wf(),
        background_contract(w, w2, facts, homes, window, r),
        r is Ok,
        background_contract(w2, w3, facts, homes, window, again),
    ensures
        again == r,
        w3 == w2,
{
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
    window: ProfileRef,
    r: Result<PanelId, BackgroundError>,
)
    requires
        w.wf(),
        w2.wf(),
        background_contract(w, w2, facts, homes, window, r),
    ensures
        forall|a: AcctRef| #[trigger] spec_names(w2, a) ==> spec_names(w, a) || bound_to(facts, a),
        spec_confined(w, homes, window) ==> spec_confined(w2, homes, window),
{
}

} // verus!
