// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of an open that leaves focus where it is,
//! `Layout::open_background` (component 1 of verification.md, LT-47 and
//! LT-52), written by neither Verus role (D77). The expected arrangements
//! come from the design and the owner's answer to Q251, not from the
//! specification functions: an incoming verification request opens its
//! panel "in the background" (accounts-and-crypto.md, Verification), focus
//! moves only on the user's action (ui-and-keyboard.md), and the owner
//! confirmed on 2026-12-12 that the panel becomes a tab of the centre's
//! most recently focused group and is not activated, takes a start panel's
//! place only when that start panel is not focused, is refused on a
//! focused start panel, leaves a context that is open already as it is,
//! and is an undo step. The tab goes after the active one, as rule 6 of
//! "Where an open lands" places a new tab. A window shows only its
//! profile's accounts (D37, D79), by the test's own table of homes.
//!
//! Left out, because neither the design nor the item says them: which
//! refusal wins when two apply, an open of a start panel's facts, a spent
//! panel counter, and what becomes of links that named a replaced start
//! panel.

use std::fmt::Write as _;

use kyubi_core::layout::{
    AccountHome, AcctRef, Axis, BackgroundError, ContextKey, Dest, Direction, Layout, NodeId,
    NodeView, OpenKind, PanelAccounts, PanelFacts, PanelId, PanelRole, ProfileRef, Region, Side,
};

const START: u64 = 1;

const P: u32 = 1;
const Q: u32 = 2;

/// Two accounts of profile `P`.
const A1: u32 = 11;
const A2: u32 = 12;
/// An account of profile `Q`.
const B1: u32 = 21;
/// An account the registry's rows list under both profiles.
const TWICE: u32 = 31;
/// An account no row lists.
const UNLISTED: u32 = 41;

const REGIONS: [Region; 4] = [Region::Centre, Region::Left, Region::Right, Region::Bottom];

/// The registry's rows, as the shell is to hand them over.
fn homes() -> Vec<AccountHome> {
    [(A1, P), (A2, P), (B1, Q), (TWICE, P), (TWICE, Q)]
        .into_iter()
        .map(|(account, profile)| AccountHome {
            account: AcctRef::new(account),
            profile: ProfileRef::new(profile),
        })
        .collect()
}

/// The test's own table: whether a panel that names `accounts` may be in
/// a window of `profile` (an account listed once is at home in its
/// profile alone; one listed twice or not at all, nowhere).
fn belongs(accounts: PanelAccounts, profile: u32) -> bool {
    match accounts {
        PanelAccounts::One(account) => match account.raw() {
            A1 | A2 => profile == P,
            B1 => profile == Q,
            _ => false,
        },
        PanelAccounts::NoAccount | PanelAccounts::All => true,
    }
}

/// A verification panel's facts: one account's, naming no room.
fn verification(context: u64, account: u32) -> PanelFacts {
    PanelFacts {
        context: ContextKey::new(context),
        role: PanelRole::Other,
        accounts: PanelAccounts::One(AcctRef::new(account)),
        per_room: false,
    }
}

/// A timeline's facts.
fn timeline(context: u64, account: u32) -> PanelFacts {
    PanelFacts {
        context: ContextKey::new(context),
        role: PanelRole::Timeline,
        accounts: PanelAccounts::One(AcctRef::new(account)),
        per_room: true,
    }
}

/// A navigation panel's facts, of every account.
fn navigation(context: u64) -> PanelFacts {
    PanelFacts {
        context: ContextKey::new(context),
        role: PanelRole::Navigation,
        accounts: PanelAccounts::All,
        per_room: false,
    }
}

/// A tab group's tabs and its active index.
fn tabs(layout: &Layout, group: NodeId) -> Option<(Vec<PanelId>, usize)> {
    match layout.node(group) {
        Some(NodeView::TabGroup { panels, active, .. }) => Some((panels, active)),
        _ => None,
    }
}

/// Every tab group of a region, in the trees' order.
fn groups_of(layout: &Layout, region: Region) -> Vec<NodeId> {
    fn walk(layout: &Layout, node: NodeId, out: &mut Vec<NodeId>) {
        match layout.node(node) {
            Some(NodeView::Split { children, .. }) => {
                for child in children {
                    walk(layout, child, out);
                }
            }
            Some(NodeView::TabGroup { .. }) => out.push(node),
            None => {}
        }
    }
    let mut out = Vec::new();
    if let Some(root) = layout.root(region) {
        walk(layout, root, &mut out);
    }
    out
}

/// Every tab group of the workspace.
fn all_groups(layout: &Layout) -> Vec<NodeId> {
    REGIONS
        .iter()
        .flat_map(|region| groups_of(layout, *region))
        .collect()
}

/// A comparable picture of a node and what it holds.
fn node_picture(layout: &Layout, node: NodeId) -> String {
    match layout.node(node) {
        Some(NodeView::Split {
            axis,
            children,
            weights,
        }) => format!(
            "S{}{weights:?}[{}]",
            matches!(axis, Axis::Horizontal),
            children
                .into_iter()
                .map(|child| node_picture(layout, child))
                .collect::<Vec<_>>()
                .join(",")
        ),
        Some(NodeView::TabGroup {
            panels,
            active,
            collapsed,
        }) => format!(
            "G{node:?}{:?}a{active}c{collapsed}",
            panels
                .iter()
                .map(|panel| (panel.raw(), layout.facts(*panel).map(|f| f.context.raw())))
                .collect::<Vec<_>>()
        ),
        None => "?".to_owned(),
    }
}

/// A comparable picture of the whole workspace as the user sees it: every
/// region's tree with each panel's context, the docks, focus, the focused
/// panel and the zoom.
fn picture(layout: &Layout) -> String {
    let mut out = String::new();
    for region in REGIONS {
        let _infallible = write!(
            out,
            "{region:?}:{:?}:{}:{}|",
            layout.dock_visibility(region),
            layout.dock_size(region),
            layout
                .root(region)
                .map_or_else(|| "-".to_owned(), |root| node_picture(layout, root))
        );
    }
    let _infallible = write!(
        out,
        "f{:?} p{} z{:?}",
        layout.focus(),
        layout.focused_panel().raw(),
        layout.zoomed()
    );
    out
}

/// The same picture without node IDs, which undo and redo may renew (a
/// node ID an undo replaced no longer resolves): groups by their panels,
/// focus by its panel, the zoom by the first panel of its group.
fn shape(layout: &Layout) -> String {
    fn node(layout: &Layout, n: NodeId) -> String {
        match layout.node(n) {
            Some(NodeView::Split {
                axis,
                children,
                weights,
            }) => format!(
                "S{}{weights:?}[{}]",
                matches!(axis, Axis::Horizontal),
                children
                    .into_iter()
                    .map(|child| node(layout, child))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            Some(NodeView::TabGroup {
                panels,
                active,
                collapsed,
            }) => format!("G{panels:?}a{active}c{collapsed}"),
            None => "?".to_owned(),
        }
    }
    let mut out = String::new();
    for region in REGIONS {
        let _infallible = write!(
            out,
            "{region:?}:{:?}:{}:{}|",
            layout.dock_visibility(region),
            layout.dock_size(region),
            layout
                .root(region)
                .map_or_else(|| "-".to_owned(), |root| node(layout, root))
        );
    }
    let zoomed = layout
        .zoomed()
        .and_then(|group| tabs(layout, group))
        .map(|(panels, _)| panels.first().copied());
    let _infallible = write!(out, "p{:?} z{zoomed:?}", layout.focused_panel());
    out
}

/// The focus history as reads can see it: for every tab group, the group
/// `previous_group` names (the most recent other group of its region in
/// the history), or why there is none.
fn history(layout: &Layout) -> Vec<String> {
    all_groups(layout)
        .into_iter()
        .map(|group| format!("{group:?}>{:?}", layout.previous_group(group)))
        .collect()
}

/// What an open in the background must leave as it was, whatever it
/// answers: focus, the focused panel, the zoom and the focus history.
fn focus_state(layout: &Layout) -> (NodeId, PanelId, Option<NodeId>, Vec<String>) {
    (
        layout.focus(),
        layout.focused_panel(),
        layout.zoomed(),
        history(layout),
    )
}

/// The panel that shows `context`, by a search over the panels.
fn showing(layout: &Layout, context: u64) -> Option<PanelId> {
    layout.panels().into_iter().find(|panel| {
        layout
            .facts(*panel)
            .is_some_and(|facts| facts.context.raw() == context)
    })
}

/// The workspace this window starts with: the start panel alone, focused.
fn fresh(profile: u32) -> Layout {
    Layout::single(ContextKey::new(START), ProfileRef::new(profile))
}

/// A workspace with a navigation panel in the left dock, focused there,
/// and the centre's start panel behind it.
fn navigator_in_dock(profile: u32) -> (Layout, PanelId) {
    let mut layout = fresh(profile);
    let start = layout.focused_panel();
    let nav = layout
        .open(start, navigation(2), OpenKind::Target)
        .expect("the navigator opens");
    let _start_again = layout
        .move_panel(nav, Dest::Region(Region::Left))
        .expect("the navigator moves to the left dock");
    layout
        .focus_dock(Region::Left)
        .expect("the left dock takes focus");
    (layout, nav)
}

/// A workspace with one centre group of three timelines of `A1`, the
/// second active and focused.
fn three_tabs() -> (Layout, NodeId, [PanelId; 3]) {
    let mut layout = fresh(P);
    let group = layout.focus();
    // The first takes the start panel's place.
    let t1 = layout
        .insert(timeline(101, A1), group, 0)
        .expect("the first timeline is inserted");
    let t2 = layout
        .insert(timeline(102, A1), group, 1)
        .expect("the second timeline is inserted");
    let t3 = layout
        .insert(timeline(103, A1), group, 2)
        .expect("the third timeline is inserted");
    layout.focus_group(group).expect("the group focuses");
    layout.activate(group, 1).expect("the second tab activates");
    assert_eq!(
        tabs(&layout, group),
        Some((vec![t1, t2, t3], 1)),
        "the drawing: three tabs, the second active"
    );
    assert_eq!(layout.focus(), group);
    assert_eq!(layout.focused_panel(), t2);
    (layout, group, [t1, t2, t3])
}

/// A workspace with two groups side by side in the centre, `[t1]` and
/// `[t2]`, a navigator in the left dock, and focus where `then` puts it.
fn two_groups(then: impl FnOnce(&mut Layout, NodeId, NodeId)) -> (Layout, NodeId, NodeId) {
    let (mut layout, _nav) = navigator_in_dock(P);
    let start = groups_of(&layout, Region::Centre);
    assert_eq!(start.len(), 1, "the drawing: one centre group");
    let left = start[0];
    let t1 = layout
        .insert(timeline(201, A1), left, 0)
        .expect("a timeline takes the start panel's place");
    let right_panel = layout
        .split(left, Axis::Horizontal, Side::After, timeline(202, A2))
        .expect("a second group opens beside it");
    let right = layout
        .group_of(right_panel)
        .expect("the second timeline has a group");
    assert_eq!(tabs(&layout, left), Some((vec![t1], 0)));
    assert_eq!(tabs(&layout, right), Some((vec![right_panel], 0)));
    then(&mut layout, left, right);
    (layout, left, right)
}

/// LT-47 and Q251 (2): with focus in the centre, the panel becomes the tab
/// after the active one of the focused group, which goes on showing the
/// tab it showed; focus does not move.
#[test]
fn lt47_a_tab_after_the_active_one_of_the_focused_group() {
    let (mut layout, group, [t1, t2, t3]) = three_tabs();
    let before = focus_state(&layout);
    let made = layout
        .open_background(verification(300, A1), &homes())
        .expect("the panel opens");
    assert!(![t1, t2, t3].contains(&made), "a new panel");
    assert_eq!(
        tabs(&layout, group),
        Some((vec![t1, t2, made, t3], 1)),
        "the new tab after the active one, the active one unchanged"
    );
    assert_eq!(layout.facts(made), Some(verification(300, A1)));
    assert_eq!(focus_state(&layout), before);
    assert_eq!(layout.panels().len(), 4);

    // With the last tab active, the new one comes last.
    layout.activate(group, 3).expect("the last tab activates");
    let before = focus_state(&layout);
    let made_last = layout
        .open_background(verification(301, A2), &homes())
        .expect("the second panel opens");
    assert_eq!(
        tabs(&layout, group),
        Some((vec![t1, t2, made, t3, made_last], 3))
    );
    assert_eq!(focus_state(&layout), before);
}

/// Q251 (2): with focus in a dock, the panel lands in the centre's most
/// recently focused group, not activated, and the dock keeps focus.
#[test]
fn lt47_the_centres_most_recent_group_when_focus_is_in_a_dock() {
    for most_recent_is_left in [true, false] {
        let (mut layout, left, right) = two_groups(|layout, left, right| {
            let (first, second) = if most_recent_is_left {
                (right, left)
            } else {
                (left, right)
            };
            layout.focus_group(first).expect("a centre group focuses");
            layout.focus_group(second).expect("the other one focuses");
            layout
                .focus_dock(Region::Left)
                .expect("the left dock takes focus");
        });
        let (target, other) = if most_recent_is_left {
            (left, right)
        } else {
            (right, left)
        };
        assert_eq!(layout.region_of(layout.focus()), Some(Region::Left));
        let target_before = tabs(&layout, target).expect("the target is a group");
        let other_before = node_picture(&layout, other);
        let before = focus_state(&layout);
        let made = layout
            .open_background(verification(300, A1), &homes())
            .expect("the panel opens");
        let mut expected = target_before.0.clone();
        expected.insert(target_before.1 + 1, made);
        assert_eq!(
            tabs(&layout, target),
            Some((expected, target_before.1)),
            "most recent is left: {most_recent_is_left}"
        );
        assert_eq!(node_picture(&layout, other), other_before);
        assert_eq!(focus_state(&layout), before);
    }
}

/// Q251 (2): with two centre groups and focus in one of them, the focused
/// group is the most recent, whichever was focused before it.
#[test]
fn lt47_the_focused_group_when_focus_is_in_the_centre() {
    let (mut layout, left, right) = two_groups(|layout, _left, right| {
        layout.focus_group(right).expect("the right group focuses");
    });
    let left_before = node_picture(&layout, left);
    let before = focus_state(&layout);
    let shown = layout.focused_panel();
    let made = layout
        .open_background(verification(300, A1), &homes())
        .expect("the panel opens");
    assert_eq!(tabs(&layout, right), Some((vec![shown, made], 0)));
    assert_eq!(node_picture(&layout, left), left_before);
    assert_eq!(focus_state(&layout), before);
}

/// The zoom stays: a zoomed group that is focused gets the tab and stays
/// zoomed, and the other group is not touched.
#[test]
fn lt47_a_zoom_stays() {
    let (mut layout, left, right) = two_groups(|layout, _left, right| {
        layout.focus_group(right).expect("the right group focuses");
        layout.toggle_zoom(right).expect("the right group zooms");
    });
    assert_eq!(layout.zoomed(), Some(right));
    let left_before = node_picture(&layout, left);
    let before = focus_state(&layout);
    let made = layout
        .open_background(verification(300, A1), &homes())
        .expect("the panel opens");
    assert_eq!(tabs(&layout, right).map(|(t, _)| t.len()), Some(2));
    assert_eq!(layout.group_of(made), Some(right));
    assert_eq!(layout.zoomed(), Some(right));
    assert_eq!(node_picture(&layout, left), left_before);
    assert_eq!(focus_state(&layout), before);
}

/// Q251 (1): a start panel that is not focused is replaced, as in a new
/// window whose default layout focuses the room list in the left dock;
/// the dock keeps focus.
#[test]
fn lt47_a_start_panel_out_of_focus_is_replaced() {
    let (mut layout, nav) = navigator_in_dock(P);
    let centre = groups_of(&layout, Region::Centre);
    assert_eq!(centre.len(), 1, "the drawing: one centre group");
    let (start_tabs, _) = tabs(&layout, centre[0]).expect("the centre is a group");
    assert_eq!(start_tabs.len(), 1, "the drawing: the start panel alone");
    let start = start_tabs[0];
    assert_eq!(
        layout.facts(start).map(|facts| facts.role),
        Some(PanelRole::Start)
    );
    let before = focus_state(&layout);
    let made = layout
        .open_background(verification(300, A1), &homes())
        .expect("the panel opens");
    assert_eq!(tabs(&layout, centre[0]), Some((vec![made], 0)));
    assert_eq!(layout.facts(start), None, "the start panel is gone");
    assert_eq!(layout.focused_panel(), nav);
    assert_eq!(focus_state(&layout), before);
    let mut panels: Vec<u64> = layout.panels().iter().map(PanelId::raw).collect();
    panels.sort_unstable();
    let mut expected = vec![nav.raw(), made.raw()];
    expected.sort_unstable();
    assert_eq!(panels, expected, "no other panel came or went");
}

/// Q251 (1): on a focused start panel nothing opens and nothing changes,
/// so the request is left to its notice.
#[test]
fn lt47_a_focused_start_panel_refuses() {
    let mut layout = fresh(P);
    let before = picture(&layout);
    let history_before = history(&layout);
    for facts in [verification(300, A1), timeline(301, A2)] {
        assert_eq!(
            layout.open_background(facts, &homes()),
            Err(BackgroundError::NoPlace)
        );
        assert_eq!(picture(&layout), before);
        assert_eq!(history(&layout), history_before);
    }
    // Undo has nothing to take away.
    assert_ne!(layout.undo(), Ok(()), "the refusal is no undo step");
}

/// Q251 (3): a context that is open already is left as it is: not
/// revealed, its tab not activated, wherever it is, and focus stays.
#[test]
fn lt47_an_open_context_is_left_as_it_is() {
    // A background tab of the focused group.
    let (mut layout, _group, [t1, _t2, t3]) = three_tabs();
    for (panel, context) in [(t1, 101), (t3, 103)] {
        let before = picture(&layout);
        let history_before = history(&layout);
        let facts = layout.facts(panel).expect("the panel has facts");
        assert_eq!(facts.context.raw(), context);
        assert_eq!(layout.open_background(facts, &homes()), Ok(panel));
        assert_eq!(picture(&layout), before, "panel {}", panel.raw());
        assert_eq!(history(&layout), history_before);
    }
    // A group out of focus, and a dock's panel.
    let (mut layout, left, _right) = two_groups(|layout, _left, right| {
        layout.focus_group(right).expect("the right group focuses");
    });
    let in_left = tabs(&layout, left).expect("the left group").0[0];
    let nav = showing(&layout, 2).expect("the navigator");
    for (panel, facts) in [(in_left, timeline(201, A1)), (nav, navigation(2))] {
        let before = picture(&layout);
        let history_before = history(&layout);
        let answer = layout.open_background(facts, &homes());
        assert_eq!(answer, Ok(panel));
        assert_eq!(picture(&layout), before);
        assert_eq!(history(&layout), history_before);
    }
}

/// Q251 (4): the open is an undo step. `undo` takes the panel away,
/// `redo` brings it back, and an open after an undo empties the redo
/// stack. An open context, which changes nothing, is no undo step.
#[test]
fn lt47_the_open_is_an_undo_step() {
    let (mut layout, _group, _panels) = three_tabs();
    let before = shape(&layout);
    let made = layout
        .open_background(verification(300, A1), &homes())
        .expect("the panel opens");
    let after = shape(&layout);
    layout.undo().expect("the open is undone");
    assert_eq!(shape(&layout), before, "undo takes the panel away");
    assert_eq!(layout.facts(made), None);
    layout.redo().expect("the open is redone");
    assert_eq!(shape(&layout), after, "redo brings it back");

    // An undone edit, then an open: nothing is left to redo.
    let (mut layout, _group, [_t1, t2b, _t3]) = three_tabs();
    let fourth = layout
        .open(t2b, timeline(104, A1), OpenKind::Target)
        .expect("a fourth timeline opens");
    layout.undo().expect("the fourth timeline is undone");
    assert_eq!(layout.facts(fourth), None);
    let _made = layout
        .open_background(verification(300, A1), &homes())
        .expect("the panel opens");
    assert_ne!(layout.redo(), Ok(()), "the redo stack is empty");

    // An open context pushes nothing: undo takes back the edit before it.
    let (mut layout, _group, _panels) = three_tabs();
    let before_fourth = shape(&layout);
    let from = layout.focused_panel();
    let _fourth = layout
        .open(from, timeline(104, A1), OpenKind::Target)
        .expect("a fourth timeline opens");
    let open_context = timeline(101, A1);
    let shown = showing(&layout, 101).expect("the first timeline");
    assert_eq!(layout.open_background(open_context, &homes()), Ok(shown));
    layout.undo().expect("the fourth timeline is undone");
    assert_eq!(shape(&layout), before_fourth);
}

/// LT-52 and D79: the workspace's own profile is asked. A panel of an
/// account at home in another profile, of one listed twice and of one not
/// listed is refused and nothing changes; the same panel opens in a window
/// of its account's profile; a panel that names no one account opens in
/// either.
#[test]
fn lt52_the_workspaces_own_profile_is_asked() {
    let rows = homes();
    for profile in [P, Q] {
        let (mut layout, _nav) = navigator_in_dock(profile);
        let mut context = 300;
        for account in [A1, A2, B1, TWICE, UNLISTED] {
            context += 1;
            let facts = verification(context, account);
            let before = picture(&layout);
            let history_before = history(&layout);
            let answer = layout.open_background(facts, &rows);
            if belongs(facts.accounts, profile) {
                let made = answer.expect("an account at home opens");
                assert_eq!(layout.facts(made), Some(facts));
            } else {
                assert_eq!(
                    answer,
                    Err(BackgroundError::OtherProfile),
                    "account {account} in a window of profile {profile}"
                );
                assert_eq!(picture(&layout), before);
                assert_eq!(history(&layout), history_before);
            }
        }
        for accounts in [PanelAccounts::NoAccount, PanelAccounts::All] {
            context += 1;
            let facts = PanelFacts {
                accounts,
                ..verification(context, A1)
            };
            let _made = layout
                .open_background(facts, &rows)
                .expect("a panel of no one account opens");
        }
    }
    // With no rows at all, no one account is at home anywhere.
    let (mut layout, _nav) = navigator_in_dock(P);
    let before = picture(&layout);
    assert_eq!(
        layout.open_background(verification(300, A1), &[]),
        Err(BackgroundError::OtherProfile)
    );
    assert_eq!(picture(&layout), before);
}

/// A small generator: the same numbers on every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        // Knuth's MMIX constants.
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let high = usize::try_from(self.0 >> 33).unwrap_or(usize::MAX);
        high % sides
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> Option<T> {
        if items.is_empty() {
            None
        } else {
            Some(items[self.roll(items.len())])
        }
    }
}

const DIRECTIONS: [Direction; 4] = [
    Direction::Left,
    Direction::Right,
    Direction::Up,
    Direction::Down,
];

/// One random edit of the kinds a user makes between two requests. The
/// answer is ignored: a refused edit changes nothing.
fn random_edit(layout: &mut Layout, dice: &mut Dice, next_context: &mut u64) {
    let focused = layout.focused_panel();
    let group = layout.focus();
    let groups = all_groups(layout);
    let accounts = [A1, A2];
    match dice.roll(11) {
        0 | 1 => {
            *next_context += 1;
            let account = accounts[dice.roll(2)];
            let _answer = layout.open(focused, timeline(*next_context, account), OpenKind::Target);
        }
        2 => {
            *next_context += 1;
            let side = if dice.roll(2) == 0 {
                Side::Before
            } else {
                Side::After
            };
            let _answer = layout.open(
                focused,
                timeline(*next_context, A1),
                OpenKind::Beside(Axis::Horizontal, side),
            );
        }
        3 => {
            let _answer = layout.focus_move(DIRECTIONS[dice.roll(4)], true);
        }
        4 => {
            if let Some(target) = dice.pick(&groups) {
                let _answer = layout.focus_group(target);
            }
        }
        5 => {
            let _answer = layout.focus_dock(REGIONS[dice.roll(4)]);
        }
        6 => {
            let _answer = layout.toggle_zoom(group);
        }
        7 => {
            let count = tabs(layout, group).map_or(1, |(t, _)| t.len());
            let _answer = layout.activate(group, dice.roll(count.max(1)));
        }
        8 => {
            let _answer = layout.close(focused);
        }
        9 => {
            let _answer = layout.move_panel(focused, Dest::Region(REGIONS[dice.roll(4)]));
        }
        _ => {
            if dice.roll(2) == 0 {
                let _answer = layout.collapse(group);
            } else {
                let _answer = layout.restore(group);
            }
        }
    }
}

/// Where the test expects a background open to land, worked out from the
/// history of focus it kept itself: the centre group focused last, if it
/// is still a centre group, or else the centre's only group, which is the
/// most recent of one. `None` when the group focused last is gone and the
/// centre has several, where the test checks only that the panel landed
/// in some centre group.
fn last_centre(layout: &Layout, last: Option<NodeId>) -> Option<NodeId> {
    let centre = groups_of(layout, Region::Centre);
    last.filter(|group| centre.contains(group))
        .or_else(|| (centre.len() == 1).then(|| centre[0]))
}

/// LT-47, LT-52: over random runs of a user's edits with a background
/// open after each, the open leaves focus, the focused panel, the zoom and
/// the focus history as they were; refuses another profile's account and
/// changes nothing; leaves an open context as it is; and otherwise makes
/// one panel in the centre's most recently focused group, as the test
/// tracks it, after the active tab or in a start panel's place that is not
/// focused, with every other group as it was. Undo takes it away again.
#[test]
fn lt47_random_runs_leave_focus_where_it_is() {
    let rows = homes();
    let (mut tabs_made, mut replaced, mut refused, mut shown, mut no_place) = (0, 0, 0, 0, 0);
    let mut undone = 0;
    for seed in 0..60_u64 {
        let mut dice = Dice(seed);
        // Half the runs start as a new window does, with focus on the
        // navigator in a dock and the start panel behind it.
        let mut layout = if seed % 2 == 0 {
            fresh(P)
        } else {
            navigator_in_dock(P).0
        };
        let mut next_context = 1000_u64;
        let mut request = 5000_u64;
        let mut last: Option<NodeId> = Some(layout.focus());
        for step in 0..80 {
            random_edit(&mut layout, &mut dice, &mut next_context);
            if layout.region_of(layout.focus()) == Some(Region::Centre) {
                last = Some(layout.focus());
            }
            // The request: a new context of an account of either profile,
            // or a context that is open already.
            let open_contexts: Vec<u64> = layout
                .panels()
                .iter()
                .filter_map(|panel| layout.facts(*panel))
                .filter(|facts| facts.role != PanelRole::Start)
                .map(|facts| facts.context.raw())
                .collect();
            let facts = match dice.roll(5) {
                0 => match dice.pick(&open_contexts) {
                    Some(context) => {
                        let panel = showing(&layout, context).expect("a panel shows it");
                        layout.facts(panel).expect("it has facts")
                    }
                    None => continue,
                },
                1 => {
                    request += 1;
                    verification(request, B1)
                }
                _ => {
                    request += 1;
                    verification(request, [A1, A2][dice.roll(2)])
                }
            };
            let context = facts.context.raw();
            let target = last_centre(&layout, last);
            let target_before = target.and_then(|group| tabs(&layout, group));
            let start_alone = target_before.as_ref().is_some_and(|(old, _)| {
                old.len() == 1
                    && layout
                        .facts(old[0])
                        .is_some_and(|facts| facts.role == PanelRole::Start)
            });
            let groups_before: Vec<(NodeId, String)> = all_groups(&layout)
                .into_iter()
                .map(|group| (group, node_picture(&layout, group)))
                .collect();
            let before = picture(&layout);
            let before_shape = shape(&layout);
            let state = focus_state(&layout);
            let panels_before = layout.panels().len();
            let already = showing(&layout, context);
            let answer = layout.open_background(facts, &rows);
            let at = format!("seed {seed} step {step}");
            assert_eq!(focus_state(&layout), state, "{at}: focus moved");
            if !belongs(facts.accounts, P) {
                if let Ok(made) = answer {
                    panic!("{at}: another profile's account opened as {made:?}");
                }
                assert_eq!(picture(&layout), before, "{at}");
                refused += 1;
                continue;
            }
            if let Some(panel) = already {
                assert_eq!(answer, Ok(panel), "{at}: an open context");
                assert_eq!(picture(&layout), before, "{at}: an open context changed");
                shown += 1;
                continue;
            }
            let start_focused = layout
                .facts(layout.focused_panel())
                .is_some_and(|facts| facts.role == PanelRole::Start);
            let made = match answer {
                Ok(made) => made,
                Err(BackgroundError::NoPlace) => {
                    assert!(start_focused, "{at}: NoPlace with no start panel focused");
                    assert_eq!(picture(&layout), before, "{at}");
                    no_place += 1;
                    continue;
                }
                Err(error) => panic!("{at}: refused with {error:?}"),
            };
            assert_eq!(layout.facts(made), Some(facts), "{at}");
            let home = layout.group_of(made).expect("the panel has a group");
            assert_eq!(layout.region_of(home), Some(Region::Centre), "{at}");
            if let (Some(target), Some((old_tabs, old_active))) = (target, target_before) {
                assert_eq!(home, target, "{at}: not the most recent centre group");
                let (new_tabs, new_active) = tabs(&layout, home).expect("a group");
                if start_alone {
                    assert_eq!((new_tabs, new_active), (vec![made], 0), "{at}");
                    assert_eq!(layout.panels().len(), panels_before, "{at}");
                    replaced += 1;
                } else {
                    let mut expected = old_tabs;
                    expected.insert(old_active + 1, made);
                    assert_eq!((new_tabs, new_active), (expected, old_active), "{at}");
                    assert_eq!(layout.panels().len(), panels_before + 1, "{at}");
                    tabs_made += 1;
                }
            }
            for (group, group_before) in &groups_before {
                if *group != home {
                    assert_eq!(&node_picture(&layout, *group), group_before, "{at}");
                }
            }
            // Now and then: the open is one undo step. Undo may renew node
            // IDs, so the test's own record of the centre group focused
            // last starts again from the next focus in the centre.
            if dice.roll(6) == 0 {
                let after = shape(&layout);
                layout.undo().expect("the open is undone");
                assert_eq!(shape(&layout), before_shape, "{at}: undo");
                layout.redo().expect("the open is redone");
                assert_eq!(shape(&layout), after, "{at}: redo");
                last = None;
                undone += 1;
            }
        }
    }
    let counts = format!(
        "tabs {tabs_made}, replaced {replaced}, refused {refused}, shown {shown}, \
         no place {no_place}, undone {undone}"
    );
    assert!(tabs_made > 100, "{counts}");
    assert!(replaced > 5, "{counts}");
    assert!(refused > 50, "{counts}");
    assert!(shown > 50, "{counts}");
    assert!(no_place > 5, "{counts}");
    assert!(undone > 20, "{counts}");
}
