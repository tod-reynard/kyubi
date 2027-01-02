// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Property tests of `kyubi-core::layout`, from the shell that consumes it
//! ([verification.md](../../../docs/verification.md#property-tests-in-the-shell)).
//! Random edit sequences are checked against facts the proofs promise,
//! written here independently of the specs: LT-2 (an error changes
//! nothing), LT-3 and LT-4 (panel counts), LT-13 (one region, one group per
//! panel), LT-14 (moves lose no panel) and the focus part of WF-8.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use kyubi_core::layout::{
    Axis, ContextKey, Dest, Direction, Layout, NodeId, NodeView, PanelAccounts, PanelFacts,
    PanelId, PanelRole, ProfileRef, Region, Side, Visibility,
};
use proptest::prelude::*;

#[path = "core/address_facts.rs"]
mod address_facts;
#[path = "layout/background.rs"]
mod background;
#[path = "core/do_answers.rs"]
mod do_answers;
#[path = "layout/frames.rs"]
mod frames;
#[path = "core/id_escapes.rs"]
mod id_escapes;
#[path = "core/identity_colours.rs"]
mod identity_colours;
#[path = "layout/in_place.rs"]
mod in_place;
#[path = "core/interface_zoom.rs"]
mod interface_zoom;
#[path = "layout/jumps.rs"]
mod jumps;
#[path = "core/link_guard.rs"]
mod link_guard;
#[path = "core/playing.rs"]
mod playing;
#[path = "layout/profiles.rs"]
mod profiles;
#[path = "core/quiet_props.rs"]
mod quiet_props;
#[path = "core/received.rs"]
mod received;
#[path = "core/recent_props.rs"]
mod recent_props;
#[path = "layout/refusals.rs"]
mod refusals;
#[path = "layout/restored.rs"]
mod restored;
#[path = "core/room_tree.rs"]
mod room_tree;
#[path = "core/row_readers.rs"]
mod row_readers;
#[path = "core/settings_search.rs"]
mod settings_search;
#[path = "core/space_order.rs"]
mod space_order;
#[path = "core/status_bar_props.rs"]
mod status_bar_props;
#[path = "core/sums.rs"]
mod sums;
#[path = "core/text_file.rs"]
mod text_file;
#[path = "layout/thread_places.rs"]
mod thread_places;
#[path = "core/tor_circuit.rs"]
mod tor_circuit;
#[path = "core/unread_wait.rs"]
mod unread_wait;
#[path = "core/user_colours.rs"]
mod user_colours;
#[path = "core/window_chrome.rs"]
mod window_chrome;

const START: u64 = 1;

fn facts(context: u64) -> PanelFacts {
    PanelFacts {
        context: ContextKey::new(context),
        role: if context == 2 {
            PanelRole::Navigation
        } else {
            PanelRole::Other
        },
        accounts: PanelAccounts::NoAccount,
        per_room: false,
    }
}

/// Every panel the trees hold, with the group that holds it.
fn placement(layout: &Layout) -> BTreeMap<u64, Vec<(Region, NodeId)>> {
    #[expect(
        clippy::panic,
        reason = "a test helper: a child or root that does not resolve must fail the test"
    )]
    fn walk(
        layout: &Layout,
        region: Region,
        node: NodeId,
        out: &mut BTreeMap<u64, Vec<(Region, NodeId)>>,
    ) {
        match layout.node(node) {
            Some(NodeView::Split { children, .. }) => {
                for child in children {
                    walk(layout, region, child, out);
                }
            }
            Some(NodeView::TabGroup { panels, .. }) => {
                for p in panels {
                    out.entry(p.raw()).or_default().push((region, node));
                }
            }
            None => panic!("a child or root does not resolve"),
        }
    }
    let mut out = BTreeMap::new();
    for region in [Region::Centre, Region::Left, Region::Right, Region::Bottom] {
        if let Some(root) = layout.root(region) {
            walk(layout, region, root, &mut out);
        }
    }
    out
}

/// A comparable picture of the whole layout.
fn picture(layout: &Layout) -> String {
    fn node(layout: &Layout, n: NodeId) -> String {
        match layout.node(n) {
            Some(NodeView::Split {
                axis,
                children,
                weights,
            }) => format!(
                "S{}{:?}[{}]",
                matches!(axis, Axis::Horizontal),
                weights,
                children
                    .into_iter()
                    .map(|c| node(layout, c))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            Some(NodeView::TabGroup {
                panels,
                active,
                collapsed,
            }) => format!(
                "G{}.{}{:?}a{}c{}",
                n.index(),
                n.generation(),
                panels.iter().map(PanelId::raw).collect::<Vec<_>>(),
                active,
                collapsed
            ),
            None => "?".to_owned(),
        }
    }
    let mut out = String::new();
    for region in [Region::Centre, Region::Left, Region::Right, Region::Bottom] {
        let _infallible = write!(
            out,
            "{region:?}:{:?}:{}:{}|",
            layout.dock_visibility(region),
            layout.dock_size(region),
            layout
                .root(region)
                .map_or_else(|| "-".to_owned(), |r| node(layout, r))
        );
    }
    let _infallible = write!(
        out,
        "f{}.{}",
        layout.focus().index(),
        layout.focus().generation()
    );
    out
}

#[derive(Clone, Debug)]
enum Op {
    Insert(u64),
    Split(bool, u64),
    SplitOut(bool),
    Close,
    MoveTo(u8),
    MoveBeside(u8),
    Merge,
    Swap,
    Focus(u8),
    FocusDock(u8),
    Collapse,
    Restore,
    Zoom,
    Dock(u8, u8),
    ResizeDock(u8, i8),
    Resize(i16),
    Equalize,
    Rotate(bool),
    Flip,
    CloseGroup,
    CloseOthers,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        (2u64..6).prop_map(Op::Insert),
        (any::<bool>(), 2u64..6).prop_map(|(a, c)| Op::Split(a, c)),
        any::<bool>().prop_map(Op::SplitOut),
        Just(Op::Close),
        (0u8..4).prop_map(Op::MoveTo),
        (0u8..4).prop_map(Op::MoveBeside),
        Just(Op::Merge),
        Just(Op::Swap),
        (0u8..4).prop_map(Op::Focus),
        (1u8..4).prop_map(Op::FocusDock),
        Just(Op::Collapse),
        Just(Op::Restore),
        Just(Op::Zoom),
        (1u8..4, 0u8..3).prop_map(|(d, v)| Op::Dock(d, v)),
        (1u8..4, any::<i8>()).prop_map(|(d, x)| Op::ResizeDock(d, x)),
        any::<i16>().prop_map(Op::Resize),
        Just(Op::Equalize),
        any::<bool>().prop_map(Op::Rotate),
        Just(Op::Flip),
        Just(Op::CloseGroup),
        Just(Op::CloseOthers),
    ]
}

fn region(i: u8) -> Region {
    match i % 4 {
        0 => Region::Centre,
        1 => Region::Left,
        2 => Region::Right,
        _ => Region::Bottom,
    }
}

fn direction(i: u8) -> Direction {
    match i % 4 {
        0 => Direction::Left,
        1 => Direction::Right,
        2 => Direction::Up,
        _ => Direction::Down,
    }
}

/// Applies one op; returns how many panels it should add or remove when it
/// succeeds, or `None` when the change is not a fixed count.
fn apply(layout: &mut Layout, op: &Op) -> (bool, Option<i64>) {
    let g = layout.focus();
    let p = layout.focused_panel();
    let groups: Vec<NodeId> = placement(layout)
        .values()
        .flatten()
        .map(|(_, n)| *n)
        .collect();
    let pick = |i: u8| {
        groups
            .get(usize::from(i) % groups.len().max(1))
            .copied()
            .unwrap_or(g)
    };
    match *op {
        Op::Insert(c) => (layout.insert(facts(c), g, 0).is_ok(), None),
        Op::Split(a, c) => {
            let axis = if a { Axis::Horizontal } else { Axis::Vertical };
            (
                layout.split(g, axis, Side::After, facts(c)).is_ok(),
                Some(1),
            )
        }
        Op::SplitOut(a) => {
            let axis = if a { Axis::Horizontal } else { Axis::Vertical };
            (layout.split_out(p, axis, Side::Before).is_ok(), Some(0))
        }
        Op::Close => (layout.close(p).is_ok(), None),
        Op::MoveTo(r) => (layout.move_panel(p, Dest::Region(region(r))).is_ok(), None),
        Op::MoveBeside(i) => (
            layout
                .move_panel(p, Dest::Beside(pick(i), direction(i)))
                .is_ok(),
            None,
        ),
        Op::Merge => {
            let into = pick(1);
            (layout.merge(g, into).is_ok(), None)
        }
        Op::Swap => (layout.swap_next(g).is_ok(), Some(0)),
        Op::Focus(i) => (layout.focus_move(direction(i), true).is_some(), Some(0)),
        Op::FocusDock(d) => (layout.focus_dock(region(d)).is_ok(), Some(0)),
        Op::Collapse => (layout.collapse(g).is_ok(), Some(0)),
        Op::Restore => (layout.restore(g).is_ok(), Some(0)),
        Op::Zoom => (layout.toggle_zoom(g).is_ok(), Some(0)),
        Op::Dock(d, v) => {
            let v =
                [Visibility::Shown, Visibility::Hidden, Visibility::AutoHide][usize::from(v) % 3];
            (layout.set_dock_visibility(region(d), v).is_ok(), Some(0))
        }
        Op::ResizeDock(d, x) => (layout.resize_dock(region(d), i64::from(x)).is_ok(), Some(0)),
        Op::Resize(delta) => {
            let parent = groups.iter().find_map(|n| match layout.node(*n) {
                Some(NodeView::Split { .. }) => Some(*n),
                _ => None,
            });
            match parent {
                Some(split) => (layout.resize(split, 0, i64::from(delta)).is_ok(), Some(0)),
                None => (false, Some(0)),
            }
        }
        Op::Equalize => {
            let r = layout.region_of(g).unwrap_or(Region::Centre);
            (layout.equalize(r).is_ok(), Some(0))
        }
        Op::Rotate(f) => (layout.rotate(g, f).is_ok(), Some(0)),
        Op::Flip => (layout.flip_axis(g).is_ok(), Some(0)),
        Op::CloseGroup => (layout.close_group(g).is_ok(), None),
        Op::CloseOthers => (layout.close_others(g).is_ok(), None),
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, .. ProptestConfig::default() })]

    #[test]
    fn edits_keep_the_layout_sound(ops in proptest::collection::vec(op(), 1..40)) {
        let mut layout = Layout::single(ContextKey::new(START), ProfileRef::new(0));
        for op in &ops {
            let before = picture(&layout);
            let count_before = placement(&layout).len();
            let ids_before: Vec<u64> = placement(&layout).keys().copied().collect();
            let (ok, delta) = apply(&mut layout, op);
            let after = placement(&layout);

            // LT-2: a refused edit changes nothing.
            if !ok {
                prop_assert_eq!(&before, &picture(&layout), "a refused {:?} changed the layout", op);
            }
            // LT-13: every panel is in exactly one group of exactly one region.
            for (panel, places) in &after {
                prop_assert_eq!(places.len(), 1, "panel {} is in {} groups after {:?}", panel, places.len(), op);
            }
            prop_assert_eq!(after.len(), layout.panels().len());
            // The centre always has a tree (D29).
            prop_assert!(layout.root(Region::Centre).is_some());
            // WF-8: focus is a live tab group holding the focused panel.
            let focus = layout.focus();
            let is_group = matches!(layout.node(focus), Some(NodeView::TabGroup { .. }));
            prop_assert!(is_group, "focus is not a live tab group after {:?}", op);
            let focused = layout.focused_panel().raw();
            prop_assert_eq!(after.get(&focused).map(|v| v[0].1), Some(focus));
            // LT-3, LT-14 and friends: fixed-count edits move the count exactly.
            if ok
                && let Some(d) = delta {
                    let expected = i64::try_from(count_before).unwrap() + d;
                    prop_assert_eq!(i64::try_from(after.len()).unwrap(), expected, "{:?} changed the panel count", op);
                    if d == 0 {
                        let ids_after: Vec<u64> = after.keys().copied().collect();
                        prop_assert_eq!(&ids_before, &ids_after, "{:?} changed which panels exist", op);
                    }
                }
        }
    }
}

#[test]
fn single_has_one_start_panel_in_the_centre() {
    let layout = Layout::single(ContextKey::new(START), ProfileRef::new(0));
    let placed = placement(&layout);
    assert_eq!(placed.len(), 1);
    let (region, _) = placed.values().next().unwrap()[0];
    assert_eq!(region, Region::Centre);
    let p = layout.focused_panel();
    assert_eq!(layout.facts(p).map(|f| f.role), Some(PanelRole::Start));
    for dock in [Region::Left, Region::Right, Region::Bottom] {
        assert!(layout.root(dock).is_none());
    }
}

#[test]
fn closing_the_last_centre_panel_leaves_a_start_panel() {
    let mut layout = Layout::single(ContextKey::new(START), ProfileRef::new(0));
    let g = layout.focus();
    let log = layout.insert(facts(5), g, 0).unwrap();
    // Inserting replaced the start panel (WF-10).
    assert_eq!(layout.panels().len(), 1);
    let made = layout.close(log).unwrap();
    assert!(
        made.is_some(),
        "the centre emptied, so a start panel is made (LT-4)"
    );
    let start = layout.focused_panel();
    assert_eq!(layout.facts(start).map(|f| f.role), Some(PanelRole::Start));
    // Closing the centre's only start panel is refused.
    layout.close(start).unwrap_err();
}

#[test]
fn split_refuses_a_start_panel_and_moves_lose_nothing() {
    let mut layout = Layout::single(ContextKey::new(START), ProfileRef::new(0));
    let g = layout.focus();
    let start_facts = PanelFacts {
        context: ContextKey::new(START),
        role: PanelRole::Start,
        accounts: PanelAccounts::NoAccount,
        per_room: false,
    };
    assert!(
        layout
            .split(g, Axis::Horizontal, Side::After, start_facts)
            .is_err(),
        "WF-10: a split never makes a second start panel"
    );
    let log = layout.insert(facts(5), g, 0).unwrap();
    let copy = layout
        .split(layout.focus(), Axis::Horizontal, Side::After, facts(5))
        .unwrap();
    assert_ne!(log, copy);
    assert_eq!(layout.panels().len(), 2);
    layout.move_panel(copy, Dest::Region(Region::Left)).unwrap();
    assert_eq!(
        layout.region_of(layout.group_of(copy).unwrap()),
        Some(Region::Left)
    );
    assert_eq!(layout.dock_visibility(Region::Left), Visibility::Shown);
    assert_eq!(layout.panels().len(), 2);
}

/// A timeline's or a thread's facts.
fn timeline(context: u64) -> PanelFacts {
    PanelFacts {
        context: ContextKey::new(context),
        role: PanelRole::Timeline,
        accounts: PanelAccounts::NoAccount,
        per_room: true,
    }
}

/// The panels of a tab group, in tab order.
fn tabs(layout: &Layout, group: NodeId) -> Vec<PanelId> {
    match layout.node(group) {
        Some(NodeView::TabGroup { panels, .. }) => panels,
        _ => Vec::new(),
    }
}

/// LT-43 (D60): a thread opened as a tab lands in its timeline's own group;
/// the timeline's next thread takes its place, at its tab index, and the
/// earlier one is the only panel that goes. A thread that is already open
/// is focused, and nothing is made. No link is made.
#[test]
fn a_thread_tab_takes_the_place_of_the_timelines_earlier_one() {
    let mut layout = Layout::single(ContextKey::new(START), ProfileRef::new(0));
    let g = layout.focus();
    let room = layout.insert(timeline(10), g, 0).unwrap();
    let other = layout.insert(facts(5), g, 1).unwrap();
    layout.activate(g, 0).unwrap();

    let first = layout.open_thread_tab(room, timeline(11), true).unwrap();
    assert_eq!(layout.group_of(first), Some(g));
    assert_eq!(layout.focused_panel(), first);
    assert_eq!(layout.panels().len(), 3);
    let at = tabs(&layout, g).iter().position(|p| *p == first).unwrap();

    // The next thread takes the first one's place.
    let second = layout.open_thread_tab(room, timeline(12), true).unwrap();
    assert_ne!(second, first);
    assert_eq!(layout.group_of(second), Some(g));
    assert!(layout.facts(first).is_none(), "the earlier thread tab goes");
    assert_eq!(layout.panels().len(), 3);
    assert_eq!(
        tabs(&layout, g).iter().position(|p| *p == second),
        Some(at),
        "at the earlier tab's index"
    );
    assert!(layout.facts(room).is_some() && layout.facts(other).is_some());
    assert_eq!(layout.focused_panel(), second);
    assert!(layout.links().is_empty(), "a thread tab makes no link");

    // A thread that is open is focused, and nothing is made (LT-19).
    layout.activate(g, 0).unwrap();
    let again = layout.open_thread_tab(room, timeline(12), true).unwrap();
    assert_eq!(again, second);
    assert_eq!(layout.panels().len(), 3);
    assert_eq!(layout.focused_panel(), second);
}

/// LT-43: only a timeline opens a thread tab, a stale opener is refused,
/// and a refused open changes nothing (LT-2).
#[test]
fn a_thread_tab_needs_a_live_timeline() {
    let mut layout = Layout::single(ContextKey::new(START), ProfileRef::new(0));
    let g = layout.focus();
    let log = layout.insert(facts(5), g, 0).unwrap();
    let before = picture(&layout);
    layout.open_thread_tab(log, timeline(11), true).unwrap_err();
    assert_eq!(picture(&layout), before);
    let room = layout.insert(timeline(10), g, 1).unwrap();
    layout.close(room).unwrap();
    let before = picture(&layout);
    layout
        .open_thread_tab(room, timeline(11), true)
        .unwrap_err();
    assert_eq!(picture(&layout), before);
}

/// LT-43 with LT-16: a timeline in a dock opens its thread as a `Thread`
/// open does, in the centre, so nothing enters a dock without a link.
#[test]
fn a_docked_timelines_thread_tab_stays_out_of_the_dock() {
    let mut layout = Layout::single(ContextKey::new(START), ProfileRef::new(0));
    let g = layout.focus();
    let log = layout.insert(facts(5), g, 0).unwrap();
    let room = layout.insert(timeline(10), g, 1).unwrap();
    layout.move_panel(room, Dest::Region(Region::Left)).unwrap();
    let thread = layout.open_thread_tab(room, timeline(11), true).unwrap();
    let landed = layout.group_of(thread).unwrap();
    assert_eq!(layout.region_of(landed), Some(Region::Centre));
    assert_ne!(Some(landed), layout.group_of(room));
    assert!(layout.facts(log).is_some());
}
