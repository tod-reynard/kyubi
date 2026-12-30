// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a closed panel goes (docs/verification.md, component 148; D780):
//! which of the panels an edit would close go back to the dock their view
//! belongs in. [`Layout`] itself knows no homes: the shell asks
//! [`Layout::close_plan`] before it runs an edit that closes panels.
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::pinned::{spec_closes, spec_pinned};
use super::util::get;
use super::{ContextKey, Layout, NodeId, PanelId, PanelRole, Region};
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
pub open spec fn spec_takes(m: LayoutModel, what: Closing, p: PanelId) -> bool {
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

/// The dock the first entry for `view` names (HM-2).
fn home_of(homes: &[ViewHome], view: ContextKey) -> (r: Option<Region>)
    ensures
        r == spec_home(homes@, view),
        r matches Some(d) ==> homes@.contains(ViewHome { view, dock: d }),
{
    let mut i: usize = 0;
    proof {
        assert(homes@.skip(0) =~= homes@);
    }
    while i < homes.len()
        invariant
            i <= homes@.len(),
            spec_home(homes@, view) == spec_home(homes@.skip(i as int), view),
        decreases homes@.len() - i,
    {
        let h = homes[i];
        if h.view.same(view) {
            return Some(h.dock);
        }
        proof {
            assert(homes@.skip(i as int).drop_first() =~= homes@.skip(i as int + 1));
        }
        i += 1;
    }
    None
}

impl Layout {
    /// Whether the edit `what` would close the live panel `p` (HM-1).
    pub(super) fn takes(&self, what: Closing, p: PanelId) -> (r: bool)
        requires
            self@.now.info.contains_key(p),
        ensures
            r == spec_takes(self@.now, what, p),
    {
        proof {
            use_type_invariant(self);
            self@.now.lemma_panel(p);
        }
        let held = self.arena.panel_group(p);
        match what {
            Closing::Panel(q) => q.same(p),
            Closing::Group(g) => held.same(g),
            Closing::OtherTabs(g) => held.same(g) && !get(
                &self.arena.tabs(g),
                self.arena.active(g),
            ).same(p),
            Closing::OtherGroups(g) => self.arena.is_group(g) && !held.same(g) && self.arena.region(
                held,
            ).same(self.arena.region(g)),
        }
    }

    /// Whether a panel other than `p` shows the view `p` shows (HM-4).
    fn shown_twice(&self, p: PanelId) -> (r: bool)
        requires
            self@.now.info.contains_key(p),
        ensures
            r == exists|q: PanelId| #[trigger]
                self@.now.info.contains_key(q) && q != p && self@.now.info[q].facts.context
                    == self@.now.info[p].facts.context,
    {
        proof {
            use_type_invariant(self);
        }
        let view = self.arena.panel_facts(p).context;
        let all = self.arena.panel_ids();
        let mut i: usize = 0;
        while i < all.len()
            invariant
                self.arena.repr_ok(),
                self@.now == self.arena@,
                view == self@.now.info[p].facts.context,
                i <= all@.len(),
                forall|q: PanelId|
                    #![trigger all@.contains(q)]
                    #![trigger self@.now.info.contains_key(q)]
                    all@.contains(q) <==> self@.now.info.contains_key(q),
                forall|k: int|
                    0 <= k < i ==> #[trigger] all@[k] == p || self@.now.info[all@[k]].facts.context
                        != view,
            decreases all@.len() - i,
        {
            let q = get(&all, i);
            if !q.same(p) && self.arena.panel_facts(q).context.same(view) {
                return true;
            }
            i += 1;
        }
        false
    }

    /// The dock the live panel `p` goes back to, or nothing when it closes
    /// (HM-2 to HM-4).
    fn goes_back(&self, homes: &[ViewHome], p: PanelId) -> (r: Option<Region>)
        requires
            self@.now.info.contains_key(p),
        ensures
            r == spec_goes_back(self@.now, homes@, p),
            r matches Some(d) ==> homes@.contains(
                ViewHome { view: self@.now.info[p].facts.context, dock: d },
            ),
    {
        proof {
            use_type_invariant(self);
            self@.now.lemma_panel(p);
        }
        let facts = self.arena.panel_facts(p);
        let home = home_of(homes, facts.context)?;
        if matches!(facts.role, PanelRole::Start) || matches!(home, Region::Centre) || home.same(
            self.arena.region(self.arena.panel_group(p)),
        ) || self.shown_twice(p) {
            None
        } else {
            Some(home)
        }
    }

    /// What the shell does in place of the edit `what`, which closes
    /// panels, where `homes` names the views that belong in a dock and `pins`
    /// are the pinned panels. Nothing changes here.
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
    /// - TO-7: a pinned tab neither closes nor goes back (D963), so none of
    ///   the above is about one: the edit is
    ///   [`Layout::close_unpinned`].
    /// - HM-6: there is no precondition, and nothing panics.
    pub fn close_plan(&self, what: Closing, homes: &[ViewHome], pins: &[PanelId]) -> (r: ClosePlan)
        ensures
    // HM-1 to HM-4, each panel once.

            forall|b: GoesBack| #[trigger]
                r.back@.contains(b) <==> self@.now.info.contains_key(b.panel) && spec_closes(
                    self@.now,
                    what,
                    pins@,
                    b.panel,
                ) && spec_goes_back(self@.now, homes@, b.panel) == Some(b.dock),
            r.back@.no_duplicates(),
            // HM-5.
            r.closes <==> r.back@.len() == 0 || exists|p: PanelId| #[trigger]
                self@.now.info.contains_key(p) && spec_closes(self@.now, what, pins@, p)
                    && spec_goes_back(self@.now, homes@, p) is None,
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
            // TO-7, without the specification functions of a close.
            forall|b: GoesBack| #[trigger]
                r.back@.contains(b) ==> !spec_pinned(self@.now, pins@, b.panel),
            // HM-2. Without homes everything is as it was.
            homes@.len() == 0 ==> r.back@.len() == 0 && r.closes,
    {
        let ghost m = self@.now;
        let all = self.panels();
        let mut back: Vec<GoesBack> = Vec::new();
        let mut stays = false;
        let mut i: usize = 0;
        while i < all.len()
            invariant
                m == self@.now,
                i <= all@.len(),
                all@.no_duplicates(),
                forall|p: PanelId|
                    #![trigger all@.contains(p)]
                    #![trigger m.info.contains_key(p)]
                    all@.contains(p) <==> m.info.contains_key(p),
                // What went back so far is of the panels seen, each once.
                forall|j: int|
                    0 <= j < back@.len() ==> {
                        let b = #[trigger] back@[j];
                        &&& all@.take(i as int).contains(b.panel)
                        &&& spec_closes(m, what, pins@, b.panel)
                        &&& spec_goes_back(m, homes@, b.panel) == Some(b.dock)
                        &&& homes@.contains(
                            ViewHome { view: m.info[b.panel].facts.context, dock: b.dock },
                        )
                    },
                back@.no_duplicates(),
                // Every panel seen that goes back is there.
                forall|p: PanelId| #[trigger]
                    all@.take(i as int).contains(p) && spec_closes(m, what, pins@, p)
                        ==> match spec_goes_back(m, homes@, p) {
                        Some(dock) => back@.contains(GoesBack { panel: p, dock }),
                        None => stays,
                    },
                stays ==> exists|p: PanelId| #[trigger]
                    m.info.contains_key(p) && spec_closes(m, what, pins@, p) && spec_goes_back(
                        m,
                        homes@,
                        p,
                    ) is None,
            decreases all@.len() - i,
        {
            let p = get(&all, i);
            proof {
                assert(all@.contains(p));
                assert(all@.take(i as int + 1) =~= all@.take(i as int).push(p));
            }
            if self.takes(what, p) && !self.is_pinned(pins, p) {
                match self.goes_back(homes, p) {
                    Some(dock) => back.push(GoesBack { panel: p, dock }),
                    None => stays = true,
                }
            }
            proof {
                broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

            }
            i += 1;
        }
        proof {
            use_type_invariant(self);
            assert(all@.take(i as int) =~= all@);
            assert(back@.len() > 0 ==> homes@.contains(
                ViewHome { view: m.info[back@[0].panel].facts.context, dock: back@[0].dock },
            ));
            assert forall|b: GoesBack| #[trigger] back@.contains(b) implies m.info.contains_key(
                b.panel,
            ) && m.is_group(m.group_of(b.panel)) && m.tabs(m.group_of(b.panel)).contains(
                b.panel,
            ) by {
                m.lemma_panel(b.panel);
            }
            if let Closing::OtherGroups(g) = what {
                assert forall|b: GoesBack| #[trigger] back@.contains(b) implies !m.tabs(g).contains(
                    b.panel,
                ) by {
                    if m.tabs(g).contains(b.panel) {
                        m.lemma_tab(g, m.tabs(g).index_of(b.panel));
                    }
                }
            }
        }
        let closes = back.is_empty() || stays;
        ClosePlan { back, closes }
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
    reveal_with_fuel(spec_home, 3);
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
    reveal_with_fuel(spec_home, 3);
}

} // verus!
