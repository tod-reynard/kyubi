// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a closed panel goes (docs/verification.md, component 148; D780):
//! which of the panels an edit would close go back to the dock their view
//! belongs in. [`Layout`] itself knows no homes: the shell asks
//! [`Layout::close_plan`] before it runs an edit that closes panels.
#[cfg(verus_only)]
use super::PanelRole;
#[cfg(verus_only)]
use super::model::*;
use super::{ContextKey, Layout, NodeId, PanelId, Region};
use vstd::prelude::*;

verus! {

/// The dock a view belongs in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ViewHome {
    /// The view, by the key every panel of it has.
    pub view: ContextKey,
    /// Its dock. The centre is no home: such an entry sends nothing back.
    pub dock: Region,
}

/// An edit that closes panels.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Closing {
    /// This panel (`close`).
    Panel(PanelId),
    /// Every panel of this tab group (`close_group`).
    Group(NodeId),
    /// Every panel of this tab group but its active one
    /// (`close_other_tabs`).
    OtherTabs(NodeId),
    /// Every panel of this tab group's region that is not in the group
    /// (`close_others`).
    OtherGroups(NodeId),
}

/// A panel that goes back in place of closing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct GoesBack {
    /// The panel.
    pub panel: PanelId,
    /// The dock it goes to. Never the centre.
    pub dock: Region,
}

/// What the shell does in place of an edit that closes panels.
pub struct ClosePlan {
    /// The panels that go back to their docks first.
    pub back: Vec<GoesBack>,
    /// Whether the edit is run after that.
    pub closes: bool,
}

/// HM-1. Whether the edit `what` would close the live panel `p`.
pub closed spec fn spec_takes(m: LayoutModel, what: Closing, p: PanelId) -> bool {
    match what {
        Closing::Panel(q) => q == p,
        Closing::Group(g) => m.group_of(p) == g,
        Closing::OtherTabs(g) => m.is_group(g) && m.group_of(p) == g && m.tabs(
            g,
        )[m.nodes[g].kind->active as int] != p,
        Closing::OtherGroups(g) => m.is_group(g) && m.group_of(p) != g && m.panel_region(p)
            == m.region_of(g),
    }
}

/// HM-2. The dock the first entry for `view` names.
pub closed spec fn spec_home(homes: Seq<ViewHome>, view: ContextKey) -> Option<Region>
    decreases homes.len(),
{
    if homes.len() == 0 {
        None
    } else if homes[0].view == view {
        Some(homes[0].dock)
    } else {
        spec_home(homes.drop_first(), view)
    }
}

/// HM-3 and HM-4. The dock the live panel `p` goes back to when it is
/// closed, or nothing when it closes.
pub closed spec fn spec_goes_back(m: LayoutModel, homes: Seq<ViewHome>, p: PanelId) -> Option<
    Region,
> {
    let home = spec_home(homes, m.info[p].facts.context);
    if m.info[p].facts.role is Start || home is None || home == Some(Region::Centre) || home
        == Some(m.panel_region(p)) || exists|q: PanelId| #[trigger]
        m.info.contains_key(q) && q != p && m.info[q].facts.context == m.info[p].facts.context {
        None
    } else {
        home
    }
}

impl Layout {
    /// What the shell does in place of the edit `what`, which closes
    /// panels, where `homes` names the views that belong in a dock. Nothing
    /// changes here.
    ///
    /// - HM-1: only panels the edit would close go back.
    /// - HM-2: a view's home is the dock its first entry names.
    /// - HM-3: a panel goes back exactly when it is outside its view's
    ///   home, which is a dock. In its home it closes.
    /// - HM-4: a panel of a view that another panel shows too closes, and
    ///   so does a start panel.
    /// - HM-5: the edit is still run unless every panel it would close goes
    ///   back. An edit that would close nothing is run, so the layout
    ///   refuses a stale ID (LT-10).
    /// - HM-6: there is no precondition, and nothing panics.
    pub fn close_plan(&self, what: Closing, homes: &[ViewHome]) -> (r: ClosePlan)
        ensures
    // HM-1 to HM-4, each panel once.

            forall|b: GoesBack| #[trigger]
                r.back@.contains(b) <==> self@.now.info.contains_key(b.panel) && spec_takes(
                    self@.now,
                    what,
                    b.panel,
                ) && spec_goes_back(self@.now, homes@, b.panel) == Some(b.dock),
            r.back@.no_duplicates(),
            // HM-5.
            r.closes <==> r.back@.len() == 0 || exists|p: PanelId| #[trigger]
                self@.now.info.contains_key(p) && spec_takes(self@.now, what, p) && spec_goes_back(
                    self@.now,
                    homes@,
                    p,
                ) is None,
            // HM-3 and HM-4, without the specification functions: what goes
            // back is a live panel, no start panel, outside the dock it goes
            // to, which one of the entries names for its view, and the only
            // panel of that view.
            forall|b: GoesBack| #[trigger]
                r.back@.contains(b) ==> {
                    &&& self@.now.info.contains_key(b.panel)
                    &&& !(self@.now.info[b.panel].facts.role is Start)
                    &&& b.dock is Left || b.dock is Right || b.dock is Bottom
                    &&& self@.now.panel_region(b.panel) != b.dock
                    &&& homes@.contains(
                        ViewHome { view: self@.now.info[b.panel].facts.context, dock: b.dock },
                    )
                    &&& forall|q: PanelId| #[trigger]
                        self@.now.info.contains_key(q) && self@.now.info[q].facts.context
                            == self@.now.info[b.panel].facts.context ==> q == b.panel
                },
            // HM-1 and HM-5, for one panel: it goes back or it closes, and
            // no other is touched.
            what matches Closing::Panel(p) ==> r.closes == (r.back@.len() == 0) && forall|
                b: GoesBack,
            | #[trigger]
                r.back@.contains(b) ==> b.panel == p,
            // HM-1, for the others, on the tabs.
            what matches Closing::Group(g) ==> forall|b: GoesBack| #[trigger]
                r.back@.contains(b) ==> self@.now.tabs(g).contains(b.panel),
            what matches Closing::OtherTabs(g) ==> forall|b: GoesBack| #[trigger]
                r.back@.contains(b) ==> self@.now.tabs(g).contains(b.panel) && self@.now.tabs(
                    g,
                )[self@.now.nodes[g].kind->active as int] != b.panel,
            what matches Closing::OtherGroups(g) ==> forall|b: GoesBack| #[trigger]
                r.back@.contains(b) ==> !self@.now.tabs(g).contains(b.panel) && self@.now.region_of(
                    g,
                ) == self@.now.panel_region(b.panel),
            // HM-2. Without homes everything is as it was.
            homes@.len() == 0 ==> r.back@.len() == 0 && r.closes,
    {
        ClosePlan { back: Vec::new(), closes: true }
    }
}

/// HM-3, on D780's own example. The view `log` belongs in the bottom dock
/// and one panel shows it: in the centre or in a side dock it goes back to
/// the bottom dock, and in the bottom dock it closes. A panel of any other
/// view closes wherever it is.
pub proof fn lemma_hm3_the_log_in_values(
    m: LayoutModel,
    log: ContextKey,
    inbox: ContextKey,
    p: PanelId,
)
    requires
        m.wf(),
        m.info.contains_key(p),
        m.info[p].facts.role is Other || m.info[p].facts.role is Navigation,
        log != inbox,
        forall|q: PanelId| #[trigger]
            m.info.contains_key(q) && m.info[q].facts.context == m.info[p].facts.context ==> q == p,
    ensures
        ({
            let homes = seq![
                ViewHome { view: inbox, dock: Region::Bottom },
                ViewHome { view: log, dock: Region::Bottom },
            ];
            let view = m.info[p].facts.context;
            let r = m.panel_region(p);
            &&& (view == log || view == inbox) && (r is Centre || r is Left || r is Right)
                ==> spec_goes_back(m, homes, p) == Some(Region::Bottom)
            &&& r is Bottom ==> spec_goes_back(m, homes, p) is None
            &&& view != log && view != inbox ==> spec_goes_back(m, homes, p) is None
        }),
{
}

/// HM-4, in values: while two panels show one view, neither goes back.
pub proof fn lemma_hm4_a_second_panel_closes(
    m: LayoutModel,
    homes: Seq<ViewHome>,
    p: PanelId,
    q: PanelId,
)
    requires
        m.info.contains_key(p),
        m.info.contains_key(q),
        p != q,
        m.info[p].facts.context == m.info[q].facts.context,
    ensures
        spec_goes_back(m, homes, p) is None,
        spec_goes_back(m, homes, q) is None,
{
}

/// HM-2, in values: of two entries for one view the first counts, and an
/// entry for another view does not.
pub proof fn lemma_hm2_the_first_entry_counts(a: ContextKey, b: ContextKey, x: Region, y: Region)
    requires
        a != b,
    ensures
        spec_home(seq![ViewHome { view: a, dock: x }, ViewHome { view: a, dock: y }], a) == Some(x),
        spec_home(seq![ViewHome { view: b, dock: x }, ViewHome { view: a, dock: y }], a) == Some(y),
        spec_home(seq![ViewHome { view: b, dock: x }], a) is None,
{
}

} // verus!
