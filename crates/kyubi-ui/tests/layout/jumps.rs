// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Back and forward through the rooms visited, from D205 and the row for
//! `jump` in ui-and-keyboard.md's
//! [Edit operations](../../../../docs/ui-and-keyboard.md#edit-operations),
//! not from the specification functions: workspaces drawn by hand with the
//! tabs, the preview marks, the closed list and the place in the jump list
//! written out, and random runs beside a jump list of the test's own.

#![expect(
    clippy::unwrap_used,
    reason = "a workspace drawn by hand that cannot be drawn must fail its test"
)]

use std::collections::BTreeMap;

use kyubi_core::layout::{
    Axis, ContextKey, Dest, FilterPair, JUMPS_MAX, Layout, Link, NodeId, NodeView, OpenKind,
    PanelFacts, PanelId, PanelRole, ProfileRef, Region, Side,
};
use proptest::prelude::*;

use super::refusals::{navigation, two};
use super::{START, direction, facts, picture, placement, region, tabs, timeline};

/// Any view that is no room, such as the settings.
const SETTINGS: u64 = 5;
const NAVIGATOR: u64 = 40;

fn context(layout: &Layout, panel: PanelId) -> u64 {
    layout.facts(panel).unwrap().context.raw()
}

/// What each tab of `group` shows, and which tab is in front.
pub(super) fn shown(layout: &Layout, group: NodeId) -> (Vec<u64>, usize) {
    match layout.node(group) {
        Some(NodeView::TabGroup { panels, active, .. }) => {
            (panels.iter().map(|p| context(layout, *p)).collect(), active)
        }
        _ => (Vec::new(), 0),
    }
}

fn visited(layout: &Layout) -> Vec<u64> {
    layout.visited().iter().map(ContextKey::raw).collect()
}

/// A navigator in the left dock beside an empty centre, which has focus.
pub(super) fn window() -> (Layout, PanelId, NodeId) {
    let mut layout = Layout::single(ContextKey::new(START), ProfileRef::new(0));
    let centre = layout.focus();
    let nav = layout.insert(facts(SETTINGS + 1), centre, 0).unwrap();
    let nav = dock_navigator(&mut layout, centre, NAVIGATOR, nav);
    layout.focus_group(centre).unwrap();
    (layout, nav, centre)
}

/// Makes a navigator in `group` and puts it in the left dock; `gone` was
/// there only to keep the group and is closed.
fn dock_navigator(layout: &mut Layout, group: NodeId, key: u64, gone: PanelId) -> PanelId {
    let nav = layout.insert(navigation(key), group, 1).unwrap();
    layout.move_panel(nav, Dest::Region(Region::Left)).unwrap();
    layout.close(gone).unwrap();
    nav
}

/// A click in the navigator: the preview shows `what`, and has focus.
fn click(layout: &mut Layout, nav: PanelId, what: PanelFacts) -> PanelId {
    let panel = layout.open(nav, what, OpenKind::Preview).unwrap();
    let group = layout.group_of(panel).unwrap();
    layout.focus_group(group).unwrap();
    let at = tabs(layout, group).iter().position(|p| *p == panel);
    layout.activate(group, at.unwrap()).unwrap();
    assert_eq!(layout.focused_panel(), panel);
    panel
}

/// Goes back or forward, and says what the focused panel then shows.
fn go(layout: &mut Layout, back: bool) -> Option<u64> {
    let there = layout.jump(back).unwrap()?;
    assert_eq!(layout.focused_panel(), there);
    Some(context(layout, there))
}

#[test]
fn back_from_the_settings_leads_to_the_room_they_replaced() {
    let (mut layout, nav, centre) = window();
    click(&mut layout, nav, timeline(20));
    click(&mut layout, nav, timeline(21));
    click(&mut layout, nav, facts(SETTINGS));
    assert_eq!(shown(&layout, centre), (vec![SETTINGS], 0));
    assert_eq!(visited(&layout), [20, 21]);

    assert_eq!(go(&mut layout, true), Some(21));
    assert_eq!(shown(&layout, centre), (vec![21], 0));
    assert!(layout.is_preview(layout.focused_panel()));

    // Again: one further, and then nowhere.
    assert_eq!(go(&mut layout, true), Some(20));
    let before = picture(&layout);
    assert_eq!(go(&mut layout, true), None);
    assert_eq!(picture(&layout), before);

    // The list is as it was, so forward leads through the rooms again; the
    // settings are no room and are not among them.
    assert_eq!(visited(&layout), [20, 21]);
    assert_eq!(go(&mut layout, false), Some(21));
    assert_eq!(go(&mut layout, false), None);
    assert_eq!(shown(&layout, centre), (vec![21], 0));
}

#[test]
fn back_works_with_a_single_room_visited() {
    let (mut layout, nav, centre) = window();
    click(&mut layout, nav, timeline(20));
    click(&mut layout, nav, facts(SETTINGS));
    assert_eq!(go(&mut layout, false), None);
    assert_eq!(go(&mut layout, true), Some(20));
    assert_eq!(shown(&layout, centre), (vec![20], 0));
    assert_eq!(go(&mut layout, true), None);
}

/// The room is on screen in the other split, so "the room last looked at"
/// is the one before it.
#[test]
fn back_passes_a_room_that_is_in_front_in_another_split() {
    let (mut layout, nav, left) = window();
    let first = click(&mut layout, nav, timeline(20));
    layout.pin_preview(first).unwrap();
    let second = layout.insert(timeline(21), left, 1).unwrap();
    layout
        .split(left, Axis::Horizontal, Side::After, facts(SETTINGS))
        .unwrap();
    assert_eq!(visited(&layout), [20, 21]);
    assert_eq!(shown(&layout, left), (vec![20, 21], 1));

    assert_eq!(layout.jump(true).unwrap(), Some(first));
    assert_eq!(layout.focus(), left);
    assert_eq!(shown(&layout, left), (vec![20, 21], 0));
    assert_eq!(layout.jump(false).unwrap(), Some(second));
}

/// Behind another tab the room is not in front: back goes to it, makes
/// nothing, and leaves it as it was, a preview too.
#[test]
fn back_only_focuses_a_room_behind_another_tab() {
    let (mut layout, nav, centre) = window();
    let kept = click(&mut layout, nav, timeline(20));
    layout.pin_preview(kept).unwrap();
    let preview = click(&mut layout, nav, timeline(21));
    layout.insert(facts(SETTINGS), centre, 2).unwrap();
    assert_eq!(shown(&layout, centre), (vec![20, 21, SETTINGS], 2));

    assert_eq!(layout.jump(true).unwrap(), Some(preview));
    assert_eq!(shown(&layout, centre), (vec![20, 21, SETTINGS], 1));
    assert!(layout.is_preview(preview));
    assert_eq!(layout.jump(true).unwrap(), Some(kept));
    assert_eq!(shown(&layout, centre), (vec![20, 21, SETTINGS], 0));
    assert!(!layout.is_preview(kept));
}

/// Two navigators, each with a preview in a group of its own: the one
/// focused last gives its place.
#[test]
fn a_closed_room_takes_the_preview_looked_at_last() {
    let (mut layout, nav, left) = window();
    let other = navigator_beside(&mut layout, nav);
    layout.focus_group(left).unwrap();
    let gone = click(&mut layout, nav, timeline(20));
    layout.close(gone).unwrap();
    click(&mut layout, nav, facts(SETTINGS));
    layout
        .split(left, Axis::Horizontal, Side::After, facts(8))
        .unwrap();
    let right = layout.focus();
    click(&mut layout, other, facts(9));
    assert_eq!(shown(&layout, left), (vec![SETTINGS], 0));
    assert_eq!(shown(&layout, right), (vec![8, 9], 1));

    layout.focus_group(left).unwrap();
    layout.focus_group(right).unwrap();
    assert_eq!(go(&mut layout, true), Some(20));
    assert_eq!(shown(&layout, left), (vec![SETTINGS], 0));
    assert_eq!(shown(&layout, right), (vec![8, 20], 1));

    // It is the other navigator's preview now: that one's next open takes
    // its place, and the first navigator's does not.
    assert!(layout.is_preview(layout.focused_panel()));
    click(&mut layout, other, timeline(22));
    assert_eq!(shown(&layout, right), (vec![8, 22], 1));
    assert_eq!(shown(&layout, left), (vec![SETTINGS], 0));
}

/// Another navigator beside the one there is, in its dock.
fn navigator_beside(layout: &mut Layout, nav: PanelId) -> PanelId {
    let dock = layout.group_of(nav).unwrap();
    layout.insert(navigation(NAVIGATOR + 1), dock, 1).unwrap()
}

/// "The first preview tab" of the group, whichever tab is in front.
#[test]
fn of_two_previews_in_one_group_the_first_tab_gives_its_place() {
    let (mut layout, nav, centre) = window();
    let other = navigator_beside(&mut layout, nav);
    layout.focus_group(centre).unwrap();
    let gone = click(&mut layout, nav, timeline(20));
    layout.close(gone).unwrap();
    click(&mut layout, nav, facts(8));
    click(&mut layout, other, facts(9));
    assert_eq!(shown(&layout, centre), (vec![8, 9], 1));
    assert_eq!(go(&mut layout, true), Some(20));
    assert_eq!(shown(&layout, centre), (vec![20, 9], 0));
}

/// A preview in a dock keeps its place, also when its group had focus
/// last. The room is a tab of the centre's most recent group, after the one
/// in front, and no preview.
#[test]
fn without_a_preview_in_the_centre_a_closed_room_is_a_tab() {
    let (mut layout, nav, centre) = window();
    let gone = click(&mut layout, nav, timeline(20));
    layout.close(gone).unwrap();
    layout.insert(facts(8), centre, 0).unwrap();
    let moved = layout.insert(facts(9), centre, 1).unwrap();
    layout
        .move_panel(moved, Dest::Region(Region::Right))
        .unwrap();
    layout.insert(facts(9), centre, 1).unwrap();
    layout.activate(centre, 0).unwrap();
    layout.focus_group(centre).unwrap();
    let dock = layout.group_of(moved).unwrap();
    let link = Link::Target {
        from: nav,
        to: dock,
    };
    layout.link(link, FilterPair::Supported).unwrap();
    let docked = click(&mut layout, nav, facts(SETTINGS));
    assert_eq!(layout.focus(), dock);
    assert!(layout.is_preview(docked));

    assert_eq!(go(&mut layout, true), Some(20));
    assert_eq!(layout.focus(), centre);
    assert_eq!(shown(&layout, centre), (vec![8, 20, 9], 1));
    assert!(!layout.is_preview(layout.focused_panel()));
    assert_eq!(shown(&layout, dock), (vec![9, SETTINGS], 1));
    assert!(layout.is_preview(docked));
}

#[test]
fn a_closed_room_takes_the_start_panels_place() {
    let (mut layout, nav, centre) = window();
    let gone = click(&mut layout, nav, timeline(20));
    layout.close(gone).unwrap();
    assert_eq!(shown(&layout, centre), (vec![START], 0));
    assert_eq!(go(&mut layout, true), Some(20));
    assert_eq!(shown(&layout, centre), (vec![20], 0));
    assert!(!layout.is_preview(layout.focused_panel()));
}

/// The panel that gave its place is the one "reopen closed" brings back.
#[test]
fn the_replaced_preview_can_be_opened_again() {
    let (mut layout, nav, centre) = window();
    click(&mut layout, nav, timeline(20));
    click(&mut layout, nav, facts(SETTINGS));
    assert_eq!(go(&mut layout, true), Some(20));
    let again = layout.reopen_closed().unwrap();
    assert_eq!(context(&layout, again), SETTINGS);
    assert_eq!(layout.group_of(again), Some(centre));
}

/// One key press is one undo step when it made a panel, and none when it
/// only moved focus.
#[test]
fn a_jump_is_one_undo_step_or_none() {
    let (mut layout, nav, _) = window();
    click(&mut layout, nav, timeline(20));
    click(&mut layout, nav, facts(SETTINGS));
    assert_eq!(go(&mut layout, true), Some(20));
    layout.undo().unwrap();
    assert_eq!(context(&layout, layout.focused_panel()), SETTINGS);

    let (mut layout, left, right) = two();
    layout.focus_group(left).unwrap();
    layout.insert(timeline(20), left, 1).unwrap();
    layout.focus_group(right).unwrap();
    layout.insert(timeline(21), right, 1).unwrap();
    layout.insert(facts(SETTINGS), right, 2).unwrap();
    layout.undo().unwrap();
    layout
        .focus_group(layout.reading_order(Region::Centre)[1])
        .unwrap();
    assert_eq!(go(&mut layout, true), Some(20));
    layout.redo().unwrap();
    assert!(layout.find(ContextKey::new(SETTINGS)).is_some());
}

#[test]
fn a_new_room_drops_the_ones_ahead() {
    let (mut layout, nav, _) = window();
    for room in [20, 21, 22] {
        click(&mut layout, nav, timeline(room));
    }
    assert_eq!(go(&mut layout, true), Some(21));
    assert_eq!(go(&mut layout, true), Some(20));
    click(&mut layout, nav, timeline(23));
    assert_eq!(visited(&layout), [20, 23]);
    assert_eq!(go(&mut layout, false), None);
    assert_eq!(go(&mut layout, true), Some(20));
}

#[test]
fn the_list_keeps_the_last_hundred() {
    let (mut layout, nav, _) = window();
    for room in 100..203 {
        click(&mut layout, nav, timeline(room));
    }
    assert_eq!(JUMPS_MAX, 100);
    assert_eq!(visited(&layout), (103..203).collect::<Vec<_>>());
    for room in (103..202).rev() {
        assert_eq!(go(&mut layout, true), Some(room));
    }
    assert_eq!(go(&mut layout, true), None);
}

/// The test's own jump list, and the groups in the order they last had
/// focus.
#[derive(Default)]
struct Walk {
    rooms: Vec<u64>,
    /// How many entries lie at or before the current one.
    at: usize,
    recent: Vec<NodeId>,
}

impl Walk {
    /// What an edit left focused is what was looked at.
    fn look(&mut self, layout: &Layout) {
        let group = layout.focus();
        self.recent.retain(|g| *g != group);
        self.recent.insert(0, group);
        let now = layout.facts(layout.focused_panel()).unwrap();
        let room = now.context.raw();
        if now.per_room && self.current() != Some(room) {
            self.rooms.truncate(self.at);
            self.rooms.push(room);
            self.at = self.rooms.len();
        }
    }

    fn current(&self) -> Option<u64> {
        self.at.checked_sub(1).map(|i| self.rooms[i])
    }

    /// The index a jump leads to.
    fn next(&self, layout: &Layout, back: bool) -> Option<usize> {
        if !back {
            return (self.at < self.rooms.len()).then_some(self.at);
        }
        let current = self.current()?;
        let in_front = groups(layout).into_iter().any(|g| {
            let (tabs, active) = shown(layout, g);
            tabs[active] == current
        });
        if in_front {
            self.at.checked_sub(2)
        } else {
            Some(self.at - 1)
        }
    }

    /// The centre's groups that were looked at, the last one first.
    fn centre(&self, layout: &Layout) -> Vec<NodeId> {
        self.recent
            .iter()
            .copied()
            .filter(|g| layout.region_of(*g) == Some(Region::Centre))
            .collect()
    }
}

fn groups(layout: &Layout) -> Vec<NodeId> {
    [Region::Centre, Region::Left, Region::Right, Region::Bottom]
        .into_iter()
        .flat_map(|r| layout.reading_order(r))
        .collect()
}

/// The tabs of each group, by the group's index and generation.
pub(super) type Groups = BTreeMap<(u32, u32), Vec<PanelId>>;

/// Every group's tabs, and which of all panels are previews.
pub(super) fn arrangement(layout: &Layout) -> (Groups, Vec<u64>) {
    let mut previews: Vec<u64> = layout
        .panels()
        .into_iter()
        .filter(|p| layout.is_preview(*p))
        .map(|p| p.raw())
        .collect();
    previews.sort_unstable();
    let tabs = groups(layout)
        .into_iter()
        .map(|g| ((g.index(), g.generation()), tabs(layout, g)))
        .collect();
    (tabs, previews)
}

#[derive(Clone, Debug)]
pub(super) enum Step {
    Click(u64),
    Look(u64),
    Open(u64),
    Split(u64),
    Close,
    CloseOthers,
    Merge(u8),
    Move(u8),
    Focus(u8),
    Go(u8),
    Tab(bool),
    Zoom,
    Collapse,
    Pin,
    Link(u8),
    Reopen,
    Jump(bool),
}

pub(super) fn step() -> impl Strategy<Value = Step> {
    // 20 to 24 are rooms; 5 and 6 are not.
    let what = || prop_oneof![4 => 20u64..25, 1 => 5u64..7];
    prop_oneof![
        5 => what().prop_map(Step::Click),
        2 => what().prop_map(Step::Look),
        2 => what().prop_map(Step::Open),
        1 => what().prop_map(Step::Split),
        2 => Just(Step::Close),
        1 => Just(Step::CloseOthers),
        1 => any::<u8>().prop_map(Step::Merge),
        1 => any::<u8>().prop_map(Step::Move),
        2 => any::<u8>().prop_map(Step::Focus),
        1 => (0u8..4).prop_map(Step::Go),
        2 => any::<bool>().prop_map(Step::Tab),
        1 => Just(Step::Zoom),
        1 => Just(Step::Collapse),
        1 => Just(Step::Pin),
        1 => any::<u8>().prop_map(Step::Link),
        1 => Just(Step::Reopen),
        6 => prop_oneof![2 => Just(true), 1 => Just(false)].prop_map(Step::Jump),
    ]
}

fn view(what: u64) -> PanelFacts {
    if what >= 20 {
        timeline(what)
    } else {
        facts(what)
    }
}

/// Carries out every step but a jump. A refused edit is as good as none.
pub(super) fn take(layout: &mut Layout, step: &Step) {
    let group = layout.focus();
    let panel = layout.focused_panel();
    let nav = layout
        .panels()
        .into_iter()
        .find(|p| layout.facts(*p).unwrap().role == PanelRole::Navigation);
    let any_group = |layout: &Layout, i: u8| {
        let all = groups(layout);
        all[usize::from(i) % all.len()]
    };
    let _refused = match *step {
        Step::Click(what) => nav.is_none_or(|nav| {
            // As the app does: the preview opens and is focused.
            let Ok(new) = layout.open(nav, view(what), OpenKind::Preview) else {
                return false;
            };
            layout.focus_group(layout.group_of(new).unwrap()).is_ok()
        }),
        Step::Look(what) => {
            nav.is_none_or(|nav| layout.open(nav, view(what), OpenKind::Preview).is_ok())
        }
        Step::Open(what) => layout.insert(view(what), group, 0).is_ok(),
        Step::Split(what) => layout
            .split(group, Axis::Horizontal, Side::After, view(what))
            .is_ok(),
        Step::Close => layout.close(panel).is_ok(),
        Step::CloseOthers => layout.close_others(group).is_ok(),
        Step::Merge(i) => layout.merge(group, any_group(layout, i)).is_ok(),
        Step::Move(i) => layout.move_panel(panel, Dest::Region(region(i))).is_ok(),
        Step::Focus(i) => layout.focus_group(any_group(layout, i)).is_ok(),
        Step::Go(i) => layout.focus_move(direction(i), true).is_some(),
        Step::Tab(forward) => layout.activate_relative(group, forward).is_ok(),
        Step::Zoom => layout.toggle_zoom(group).is_ok(),
        Step::Collapse => layout.collapse(group).is_ok(),
        Step::Pin => layout.pin_preview(panel).is_ok(),
        // The navigator's opens land in that group from now on, a dock's too.
        Step::Link(i) => nav.is_none_or(|from| {
            let to = any_group(layout, i);
            layout
                .link(Link::Target { from, to }, FilterPair::Supported)
                .is_ok()
        }),
        Step::Reopen => layout.reopen_closed().is_ok(),
        Step::Jump(_) => unreachable!("a jump is checked on its own"),
    };
}

/// A jump, compared with where the test's own list says it leads.
fn check_jump(layout: &mut Layout, walk: &mut Walk, back: bool) {
    let Some(entry) = walk.next(layout, back) else {
        let before = picture(layout);
        assert_eq!(layout.jump(back).unwrap(), None);
        assert_eq!(picture(layout), before);
        return;
    };
    let room = walk.rooms[entry];
    let (mut tabs_then, mut previews_then) = arrangement(layout);
    let open = layout
        .panels()
        .into_iter()
        .any(|p| context(layout, p) == room);
    let centre = walk.centre(layout);
    let preview = centre.iter().find_map(|g| {
        let at = tabs(layout, *g)
            .iter()
            .position(|p| layout.is_preview(*p))?;
        Some((*g, at))
    });
    // Nobody has looked at the empty group that takes the place of a centre
    // whose last panel went to a dock with the focus.
    let last = centre.first().copied();
    let last = last.unwrap_or_else(|| layout.reading_order(Region::Centre)[0]);
    let (last_shows, active) = shown(layout, last);

    let there = layout.jump(back).unwrap().unwrap();
    walk.at = entry + 1;
    assert_eq!(layout.focused_panel(), there);
    assert_eq!(context(layout, there), room);
    if !open {
        let (group, at, replaces) = match preview {
            Some((group, at)) => (group, at, true),
            None if last_shows == [START] => (last, 0, true),
            None => (last, active + 1, false),
        };
        assert_eq!(layout.focus(), group);
        let row = tabs_then
            .get_mut(&(group.index(), group.generation()))
            .unwrap();
        if replaces {
            let gone = std::mem::replace(&mut row[at], there);
            previews_then.retain(|p| *p != gone.raw());
        } else {
            row.insert(at, there);
        }
        if preview.is_some() {
            previews_then.push(there.raw());
            previews_then.sort_unstable();
        }
    }
    assert_eq!(arrangement(layout), (tabs_then, previews_then));
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, .. ProptestConfig::default() })]

    #[test]
    fn back_and_forward_follow_the_rooms_looked_at(
        steps in proptest::collection::vec(step(), 1..60),
    ) {
        let (mut layout, _, _) = window();
        let mut walk = Walk::default();
        walk.look(&layout);
        for step in &steps {
            if let Step::Jump(back) = *step {
                check_jump(&mut layout, &mut walk, back);
            } else {
                take(&mut layout, step);
            }
            walk.look(&layout);
            prop_assert_eq!(visited(&layout), walk.rooms.clone(), "after {:?}", step);
            prop_assert!(placement(&layout).values().all(|g| g.len() == 1));
        }
    }
}
