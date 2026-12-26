// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The navigator's sidebar (docs/verification.md, component 43; D94): when
//! the left dock is one, and what the shell does with an edit that would
//! end it. [`Layout`] itself knows no sidebar and refuses nothing for it:
//! the shell asks [`Layout::sidebar_answer`] first.
#[cfg(verus_only)]
use super::links::link_post;
#[cfg(verus_only)]
use super::local::*;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::moves::*;
#[cfg(verus_only)]
use super::open::*;
#[cfg(verus_only)]
use super::ops::*;
#[cfg(verus_only)]
use super::repair::*;
#[cfg(verus_only)]
use super::side::*;
use super::util::get;
#[cfg(verus_only)]
use super::*;
use super::{ContextKey, Layout, NodeId, PanelId, Region};
use vstd::prelude::*;

verus! {

/// A layout edit that could end the sidebar, as the shell is about to run
/// it. The shell asks about no other: focus, and showing, hiding and
/// resizing a dock, leave the trees alone.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SidebarEdit {
    /// [`Layout::split`] of this group.
    Split(NodeId),
    /// [`Layout::split_out`] of this panel.
    SplitOut(PanelId),
    /// [`Layout::toggle_zoom`] of this group.
    Zoom(NodeId),
    /// [`Layout::collapse`] of this group.
    Collapse(NodeId),
    /// [`Layout::close`] of this panel.
    Close(PanelId),
    /// [`Layout::close_group`] of this group.
    CloseGroup(NodeId),
    /// [`Layout::move_panel`] of this panel into this region.
    MovePanel(PanelId, Region),
    /// [`Layout::move_group`] of this group into this region, or
    /// [`Layout::join_group`] of it with a group of this region.
    MoveGroup(NodeId, Region),
    /// [`Layout::link`] of a target link that names this group.
    Target(NodeId),
}

/// What the shell does with a [`SidebarEdit`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SidebarAnswer {
    /// Run the edit. The layout's own rules still decide whether it
    /// succeeds.
    Run,
    /// Hide the left dock instead, and do not run the edit.
    HideDock,
    /// Do nothing: the edit would end the sidebar.
    Refused,
}

/// SB-1. The sidebar's tab group: the root of the left dock, when that root
/// is a tab group whose only panel shows `navigator`.
pub closed spec fn spec_sidebar(m: LayoutModel, navigator: ContextKey) -> Option<NodeId> {
    let root = m.roots[Region::Left];
    if m.roots.contains_key(Region::Left) && m.is_group(root) && m.tabs(root).len() == 1
        && m.info[m.tabs(root)[0]].facts.context == navigator {
        Some(root)
    } else {
        None
    }
}

/// `p` is a panel of the workspace, in tab group `g`.
closed spec fn spec_in_group(m: LayoutModel, p: PanelId, g: NodeId) -> bool {
    m.info.contains_key(p) && m.info[p].group == g
}

/// SB-2 to SB-5. The answer to `edit`, by whether what it names is the
/// sidebar's group or the panel in it. An ID that names nothing is neither.
pub closed spec fn spec_sidebar_answer(
    m: LayoutModel,
    navigator: ContextKey,
    edit: SidebarEdit,
) -> SidebarAnswer {
    match spec_sidebar(m, navigator) {
        None => SidebarAnswer::Run,
        Some(g) => {
            let refused = match edit {
                SidebarEdit::Split(n) => n == g,
                SidebarEdit::SplitOut(p) => spec_in_group(m, p, g),
                // Where the group is zoomed, the edit takes the zoom off.
                SidebarEdit::Zoom(n) => n == g && m.zoomed != Some(g),
                SidebarEdit::Collapse(n) => n == g,
                SidebarEdit::MovePanel(p, to) => spec_in_group(m, p, g) || (m.info.contains_key(p)
                    && to is Left),
                SidebarEdit::MoveGroup(n, to) => n == g || (m.is_group(n) && to is Left),
                SidebarEdit::Target(n) => n == g,
                SidebarEdit::Close(_) | SidebarEdit::CloseGroup(_) => false,
            };
            let hides = match edit {
                SidebarEdit::Close(p) => spec_in_group(m, p, g),
                SidebarEdit::CloseGroup(n) => n == g,
                _ => false,
            };
            if refused {
                SidebarAnswer::Refused
            } else if hides {
                SidebarAnswer::HideDock
            } else {
                SidebarAnswer::Run
            }
        },
    }
}

/// `n` is a live tab group of the left dock.
pub open spec fn left_group(m: LayoutModel, n: NodeId) -> bool {
    m.is_group(n) && m.region_of(n) is Left
}

/// `p` is a panel of the left dock.
pub open spec fn left_panel(m: LayoutModel, p: PanelId) -> bool {
    m.info.contains_key(p) && m.panel_region(p) is Left
}

impl Layout {
    /// The sidebar's tab group, or nothing when the left dock is none.
    /// `navigator` is the context key of the navigator's panel, which the
    /// shell interned: the core knows no kinds of view.
    ///
    /// SB-1: the left dock is the navigator's sidebar exactly when its root
    /// is a tab group that holds one panel, and that panel shows
    /// `navigator`. An empty dock, a split, a group of several tabs and
    /// another view are no sidebar. Whether the dock is shown does not
    /// matter. SB-7: there is no precondition, and nothing panics.
    pub fn sidebar(&self, navigator: ContextKey) -> (r: Option<NodeId>)
        ensures
            r == spec_sidebar(self@.now, navigator),
    {
        match self.arena.root(Region::Left) {
            Some(g) if self.shows_alone(g, navigator) => Some(g),
            _ => None,
        }
    }

    /// What the shell does with `edit`, asked before it runs it. Nothing
    /// changes here.
    ///
    /// - SB-2: with no sidebar ([`Self::sidebar`]), every edit runs.
    /// - SB-3: while it stands, these are refused: splitting, zooming,
    ///   collapsing or moving its group, splitting out or moving its panel,
    ///   moving any other panel or group into the left dock, and making its
    ///   group the target of a link. Taking a zoom off its group runs.
    /// - SB-4: closing its panel or its group hides the left dock instead,
    ///   so the navigator is never closed.
    /// - SB-5: every other edit runs, one that names nothing live included:
    ///   the layout refuses it as stale (LT-10).
    /// - SB-7: there is no precondition, and nothing panics.
    pub fn sidebar_answer(&self, navigator: ContextKey, edit: SidebarEdit) -> (r: SidebarAnswer)
        ensures
            r == spec_sidebar_answer(self@.now, navigator, edit),
            // SB-2. With no sidebar, every edit runs.
            spec_sidebar(self@.now, navigator) is None ==> r is Run,
            // SB-3. Refused: what would change the left dock's tree, zoom on
            // it, or open into it, told by regions.
            r is Refused <==> (spec_sidebar(self@.now, navigator) is Some && match edit {
                SidebarEdit::Split(n) => left_group(self@.now, n),
                SidebarEdit::SplitOut(p) => left_panel(self@.now, p),
                SidebarEdit::Zoom(n) => left_group(self@.now, n) && self@.now.zoomed != Some(n),
                SidebarEdit::Collapse(n) => left_group(self@.now, n),
                SidebarEdit::Close(_) => false,
                SidebarEdit::CloseGroup(_) => false,
                SidebarEdit::MovePanel(p, to) => left_panel(self@.now, p) || (
                self@.now.info.contains_key(p) && to == Region::Left),
                SidebarEdit::MoveGroup(n, to) => left_group(self@.now, n) || (self@.now.is_group(n)
                    && to == Region::Left),
                SidebarEdit::Target(n) => left_group(self@.now, n),
            }),
            // SB-4. The dock is hidden for a close in it, and for nothing
            // else.
            r is HideDock <==> (spec_sidebar(self@.now, navigator) is Some && match edit {
                SidebarEdit::Close(p) => left_panel(self@.now, p),
                SidebarEdit::CloseGroup(n) => left_group(self@.now, n),
                _ => false,
            }),
    {
        let Some(g) = self.sidebar(navigator) else {
            return SidebarAnswer::Run;
        };
        proof {
            use_type_invariant(self);
            lemma_the_sidebar_fills_the_dock(self@.now, navigator);
        }
        let own = match edit {
            SidebarEdit::SplitOut(p)
            | SidebarEdit::Close(p)
            | SidebarEdit::MovePanel(p, _) => self.holds(g, p),
            SidebarEdit::Split(n)
            | SidebarEdit::Zoom(n)
            | SidebarEdit::Collapse(n)
            | SidebarEdit::CloseGroup(n)
            | SidebarEdit::MoveGroup(n, _)
            | SidebarEdit::Target(n) => n.same(g),
        };
        let runs = match edit {
            // The edit takes the zoom off.
            SidebarEdit::Zoom(_) => !own || match self.arena.zoomed() {
                Some(z) => z.same(g),
                None => false,
            },
            SidebarEdit::MovePanel(p, Region::Left) => !self.arena.has_panel(p),
            SidebarEdit::MoveGroup(n, Region::Left) => !self.arena.is_group(n),
            _ => !own,
        };
        if runs {
            SidebarAnswer::Run
        } else if matches!(edit, SidebarEdit::Close(_) | SidebarEdit::CloseGroup(_)) {
            SidebarAnswer::HideDock
        } else {
            SidebarAnswer::Refused
        }
    }

    /// Whether `g` is a tab group whose only panel shows `context`.
    fn shows_alone(&self, g: NodeId, context: ContextKey) -> (r: bool)
        ensures
            r == (self@.now.is_group(g) && self@.now.tabs(g).len() == 1
                && self@.now.info[self@.now.tabs(g)[0]].facts.context == context),
    {
        if !self.arena.is_group(g) || self.arena.tab_count(g) != 1 {
            return false;
        }
        proof {
            use_type_invariant(self);
            self@.now.lemma_tab(g, 0);
        }
        self.arena.panel_facts(get(&self.arena.tabs(g), 0)).context.same(context)
    }

    /// Whether `p` is a panel of the workspace in tab group `g`.
    fn holds(&self, g: NodeId, p: PanelId) -> (r: bool)
        ensures
            r == spec_in_group(self@.now, p, g),
    {
        proof {
            use_type_invariant(self);
        }
        self.arena.has_panel(p) && self.arena.panel_group(p).same(g)
    }
}

/// While the sidebar stands, its group is the left dock's only node and
/// holds every panel of the left dock.
proof fn lemma_the_sidebar_fills_the_dock(m: LayoutModel, navigator: ContextKey)
    requires
        m.core(),
    ensures
        spec_sidebar(m, navigator) matches Some(g) ==> {
            &&& forall|n: NodeId| #[trigger] left_group(m, n) <==> n == g
            &&& forall|p: PanelId| #[trigger] left_panel(m, p) <==> spec_in_group(m, p, g)
        },
{
    if let Some(g) = spec_sidebar(m, navigator) {
        m.lemma_roots();
        assert forall|n: NodeId| #[trigger] left_group(m, n) implies n == g by {
            m.lemma_root_group_alone(g, n);
        }
        assert forall|p: PanelId| #[trigger] left_panel(m, p) implies spec_in_group(m, p, g) by {
            m.lemma_panel(p);
            m.lemma_root_group_alone(g, m.info[p].group);
        }
    }
}

/// The sidebar stands after an edit that left the left dock's root, its
/// node and its panel's record as they were.
pub(crate) proof fn lemma_the_sidebar_stands(m: LayoutModel, m2: LayoutModel, navigator: ContextKey)
    requires
        same_root(m, m2, Region::Left),
        spec_sidebar(m, navigator) matches Some(s) ==> m2.nodes.contains_key(s) && m2.nodes[s]
            == m.nodes[s] && m2.info[m.tabs(s)[0]] == m.info[m.tabs(s)[0]],
    ensures
        spec_sidebar(m, navigator) is Some ==> spec_sidebar(m2, navigator) == spec_sidebar(
            m,
            navigator,
        ),
{
}

/// What [`spec_sidebar_answer`] says of a split and of a move of a panel
/// or of a group, told by regions.
pub(crate) proof fn lemma_runs_by_region(m: LayoutModel, navigator: ContextKey)
    requires
        m.core(),
    ensures
        forall|n: NodeId| #[trigger]
            spec_sidebar_answer(m, navigator, SidebarEdit::Split(n)) is Run <==> spec_sidebar(
                m,
                navigator,
            ) is None || !left_group(m, n),
        forall|p: PanelId, to: Region| #[trigger]
            spec_sidebar_answer(m, navigator, SidebarEdit::MovePanel(p, to)) is Run <==> (
            spec_sidebar(m, navigator) is None || !(left_panel(m, p) || (m.info.contains_key(p)
                && to is Left))),
        forall|n: NodeId, to: Region| #[trigger]
            spec_sidebar_answer(m, navigator, SidebarEdit::MoveGroup(n, to)) is Run <==> (
            spec_sidebar(m, navigator) is None || !(left_group(m, n) || (m.is_group(n)
                && to is Left))),
{
    lemma_the_sidebar_fills_the_dock(m, navigator);
}

/// SB-1, told by panels. Where the sidebar stands, its group holds the
/// left dock's one panel, and that panel shows the navigator. And a panel
/// that shows the navigator, alone in a group that is the left dock's root,
/// makes that group the sidebar.
pub proof fn lemma_sb1_the_left_docks_only_panel(m: LayoutModel, navigator: ContextKey)
    requires
        m.wf(),
    ensures
        spec_sidebar(m, navigator) matches Some(g) ==> {
            &&& left_group(m, g)
            &&& m.tabs(g).len() == 1
            &&& left_panel(m, m.tabs(g)[0])
            &&& forall|q: PanelId| #[trigger]
                left_panel(m, q) ==> q == m.tabs(g)[0] && m.info[q].facts.context == navigator
        },
        forall|p: PanelId| #[trigger]
            left_panel(m, p) && m.info[p].facts.context == navigator
                && m.nodes[m.info[p].group].parent is None && m.tabs(m.info[p].group).len() == 1
                ==> spec_sidebar(m, navigator) == Some(m.info[p].group),
{
    lemma_the_sidebar_fills_the_dock(m, navigator);
    if let Some(g) = spec_sidebar(m, navigator) {
        m.lemma_tab(g, 0);
    }
    assert forall|p: PanelId| #[trigger] left_panel(m, p) implies m.tabs(m.info[p].group).contains(
        p,
    ) && m.node_wf(m.info[p].group) && m.is_group(m.info[p].group) by {
        m.lemma_panel(p);
    }
}

/// SB-5. An ID that names no panel, or no tab group, is not the sidebar's,
/// whatever the region asked for: the edit runs, and the layout says why it
/// refuses it.
pub proof fn lemma_sb5_a_stale_id_runs(
    m: LayoutModel,
    navigator: ContextKey,
    p: PanelId,
    n: NodeId,
    to: Region,
)
    requires
        m.wf(),
        !m.info.contains_key(p),
        !m.is_group(n),
    ensures
        spec_sidebar_answer(m, navigator, SidebarEdit::SplitOut(p)) is Run,
        spec_sidebar_answer(m, navigator, SidebarEdit::Close(p)) is Run,
        spec_sidebar_answer(m, navigator, SidebarEdit::MovePanel(p, to)) is Run,
        spec_sidebar_answer(m, navigator, SidebarEdit::Split(n)) is Run,
        spec_sidebar_answer(m, navigator, SidebarEdit::Zoom(n)) is Run,
        spec_sidebar_answer(m, navigator, SidebarEdit::Collapse(n)) is Run,
        spec_sidebar_answer(m, navigator, SidebarEdit::CloseGroup(n)) is Run,
        spec_sidebar_answer(m, navigator, SidebarEdit::MoveGroup(n, to)) is Run,
        spec_sidebar_answer(m, navigator, SidebarEdit::Target(n)) is Run,
{
}

/// `m2` is what `m` becomes when the layout carries out `edit`, as far as
/// the contract of its edit says. Of the two moves it says nothing: the
/// contract of a panel's does not state that a region the move does not
/// touch keeps its tree, and after a group's the sidebar is kept by the
/// lemmas of DP-8, which know where the group lands.
pub open spec fn edit_done(m: LayoutModel, m2: LayoutModel, edit: SidebarEdit) -> bool {
    match edit {
        SidebarEdit::Split(n) => m.is_group(n) && exists|p: PanelId, facts: PanelFacts, next: nat|
         #[trigger]
            split_post(m, m2, n, p, facts, next),
        SidebarEdit::SplitOut(p) => m.info.contains_key(p) && exists|h: NodeId| #[trigger]
            split_out_post(m, m2, p, h),
        SidebarEdit::Zoom(n) => m.is_group(n) && if m.zoomed == Some(n) {
            m2 == (LayoutModel { zoomed: None, ..m })
        } else {
            m2.zoomed == Some(n) && focused_post(
                m,
                LayoutModel { zoomed: zoom_after(m, n), ..m2 },
                n,
            )
        },
        SidebarEdit::Collapse(n) => m.is_group(n) && collapse_post(m, m2, n),
        SidebarEdit::Close(p) => m.info.contains_key(p) && exists|
            next: nat,
            key: ContextKey,
            start: Option<PanelId>,
        | #[trigger]
            close_post(m, m2, p, next, key, start),
        SidebarEdit::CloseGroup(n) => m.is_group(n) && exists|
            next: nat,
            next2: nat,
            key: ContextKey,
            start: Option<PanelId>,
        | #[trigger]
            close_all_post(m, m2, m.tabs(n), m.nodes[n].region, next, next2, key, start),
        SidebarEdit::Target(n) => m.is_group(n) && exists|from: PanelId|
            m.info.contains_key(from) && #[trigger] link_post(m, m2, Link::Target { from, to: n }),
        SidebarEdit::MovePanel(_, _) | SidebarEdit::MoveGroup(_, _) => true,
    }
}

/// SB-6. An edit the answer lets run leaves the sidebar standing, in the
/// same group, once the layout has carried it out. The two moves are left
/// out ([`edit_done`]).
pub proof fn lemma_sb6_an_edit_that_runs_keeps_the_sidebar(
    m: LayoutModel,
    m2: LayoutModel,
    navigator: ContextKey,
    edit: SidebarEdit,
)
    requires
        m.wf(),
        m2.wf(),
        spec_sidebar(m, navigator) is Some,
        spec_sidebar_answer(m, navigator, edit) is Run,
        edit_done(m, m2, edit),
        !(edit is MovePanel),
        !(edit is MoveGroup),
    ensures
        spec_sidebar(m2, navigator) == spec_sidebar(m, navigator),
{
    lemma_the_sidebar_fills_the_dock(m, navigator);
    let g = spec_sidebar(m, navigator)->0;
    let p0 = m.tabs(g)[0];
    m.lemma_tab(g, 0);
    assert(left_group(m, g));
    match edit {
        SidebarEdit::Split(n) => {
            assert(!left_group(m, n));
        },
        SidebarEdit::SplitOut(p) => {
            assert(!left_panel(m, p));
        },
        SidebarEdit::Close(p) => {
            assert(!left_panel(m, p));
            assert(m2.info.dom().contains(p0));
        },
        SidebarEdit::CloseGroup(n) => {
            assert(!left_group(m, n));
            if m.tabs(n).contains(p0) {
                let i = choose|i: int| 0 <= i < m.tabs(n).len() && m.tabs(n)[i] == p0;
                m.lemma_tab(n, i);
            }
        },
        _ => {},
    }
}

/// SB-3, LT-30: a thread place is never the sidebar, so the shell asks
/// [`Layout::sidebar_answer`] nothing before a thread open. The one link an
/// open makes names the group it made for the thread. That group is in the
/// region of the timeline's own, the centre, and the sidebar is the left
/// dock's root; the edit leaves the sidebar as it was.
pub proof fn lemma_sb3_a_thread_place_is_never_the_sidebar(
    m: LayoutModel,
    m2: LayoutModel,
    navigator: ContextKey,
    from: PanelId,
    facts: PanelFacts,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        m2.wf(),
        m.info.contains_key(from),
        m.info[from].facts.role is Timeline,
        found(m, facts.context) is None,
        link_target(m, from) is None,
        open_post(m, m2, from, facts, OpenKind::Thread, p, next),
    ensures
        forall|t: NodeId|
            #![trigger m2.links.contains(Link::Target { from, to: t })]
            m2.links.contains(Link::Target { from, to: t }) ==> m2.nodes[t].region is Centre
                && !left_group(m2, t) && spec_sidebar_answer(
                m2,
                navigator,
                SidebarEdit::Target(t),
            ) is Run,
        spec_sidebar(m, navigator) is Some ==> spec_sidebar(m2, navigator) == spec_sidebar(
            m,
            navigator,
        ),
{
    lemma_the_sidebar_fills_the_dock(m, navigator);
    lemma_the_sidebar_fills_the_dock(m2, navigator);
    m.lemma_panel(from);
    if m.nodes[m.info[from].group].region !is Centre {
        lemma_docked_thread_joins(m, from);
    }
    if let Some(s) = spec_sidebar(m, navigator) {
        m.lemma_tab(s, 0);
        // What the open replaces is in the centre, and the navigator's panel
        // is not.
        let p0 = m.tabs(s)[0];
        assert(left_panel(m, p0));
        if let OpenPlan::Replace(u) = open_plan(m, from, facts, OpenKind::Thread) {
            assert(m.panel_region(u) is Centre);
        }
        assert(m2.info.dom().contains(p0));
    }
    assert forall|t: NodeId| #[trigger]
        m2.links.contains(Link::Target { from, to: t }) implies m2.nodes[t].region is Centre
        && !left_group(m2, t) by {
        assert(!m.links.contains(Link::Target { from, to: t }));
    }
}

/// SB-3, LT-62, LT-64: a view opened beside a room, or brought there by back or
/// forward, leaves the sidebar as it was, so the shell asks
/// [`Layout::sidebar_answer`] nothing before `open_side` and `jump_beside`, as
/// before a thread open. Timeline `t`'s target link does not name the sidebar's
/// group, which SB-3 refuses when the link is made. The view is not in the left
/// dock, and no link made for it names a group there.
pub proof fn lemma_sb3_a_view_beside_a_room_is_never_in_the_sidebar(
    m: LayoutModel,
    m2: LayoutModel,
    navigator: ContextKey,
    t: PanelId,
    facts: PanelFacts,
    place: SidePlace,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        m2.wf(),
        is_timeline(m, t),
        spec_sidebar(m, navigator) is Some,
        forall|g: NodeId| m.links.contains(Link::Target { from: t, to: g }) ==> !left_group(m, g),
        found(m, facts.context) is None,
        open_side_post(m, m2, t, facts, place, p, next),
    ensures
        spec_sidebar(m2, navigator) == spec_sidebar(m, navigator),
        !left_panel(m2, p),
        forall|g: NodeId| #[trigger]
            m2.links.contains(Link::Target { from: t, to: g }) ==> !left_group(m2, g),
{
    lemma_the_sidebar_fills_the_dock(m, navigator);
    let s = spec_sidebar(m, navigator).unwrap();
    m.lemma_tab(s, 0);
    m.lemma_panel(t);
    let p0 = m.tabs(s)[0];
    assert(left_panel(m, p0));
    if link_target(m, t) is Some {
        let g = link_target(m, t).unwrap();
        assert(m.links.contains(Link::Target { from: t, to: g }));
        lemma_links_ok(m);
        assert(m.is_group(g));
        assert(!left_group(m, g));
        assert(m.nodes[g].region !is Left);
    }
    assert(m2.panel_region(p) !is Left);
    if let OpenPlan::Replace(u) = side_plan(m, t, place) {
        assert(m.panel_region(u) !is Left);
    }
    assert(m2.info.dom().contains(p0));
    assert(spec_sidebar(m2, navigator) == spec_sidebar(m, navigator));
    lemma_the_sidebar_fills_the_dock(m2, navigator);
    let kept = repaired_links(m2, m.links, None, None, false);
    assert forall|g: NodeId| #[trigger]
        m2.links.contains(Link::Target { from: t, to: g }) implies !left_group(m2, g) by {
        let l = Link::Target { from: t, to: g };
        if kept.contains(l) {
            let l1 = choose|l1: Link|
                m.links.contains(l1) && #[trigger] repaired_link(m2, l1, None, None, false) == Some(
                    l,
                );
            assert(l1 == l);
            assert(!left_group(m, g));
        }
    }
}

/// SB-6, LT-63: to settle a view leaves the sidebar as it was, so the shell asks
/// nothing before `settle_side` either. A view is never in the left dock
/// ([`lemma_sb3_a_view_beside_a_room_is_never_in_the_sidebar`]).
pub proof fn lemma_sb6_a_settled_view_leaves_the_sidebar(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    navigator: ContextKey,
    room: PanelId,
    view: PanelId,
    nav: Option<PanelId>,
    s: Settled,
)
    requires
        w.wf(),
        w2.wf(),
        spec_sidebar(w.now, navigator) is Some,
        !left_panel(w.now, view),
        settle_side_contract(w, w2, room, view, nav, s),
    ensures
        spec_sidebar(w2.now, navigator) == spec_sidebar(w.now, navigator),
{
    let m = w.now;
    let m2 = w2.now;
    lemma_the_sidebar_fills_the_dock(m, navigator);
    lemma_the_sidebar_fills_the_dock(m2, navigator);
    let g = spec_sidebar(m, navigator)->0;
    let p0 = m.tabs(g)[0];
    m.lemma_tab(g, 0);
    assert(left_group(m, g));
    if m.info.contains_key(view) {
        m.lemma_panel(view);
    }
    assert(m2.info.dom().contains(p0));
}

} // verus!
