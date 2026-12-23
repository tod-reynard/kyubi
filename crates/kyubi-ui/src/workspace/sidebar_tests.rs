// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Property tests of the navigator's sidebar (component 43 of
//! verification.md), written by neither Verus role (D77) from D94's text.
//! From each built-in layout, random runs of the layout edits the shell
//! makes, each one the core has a question for asked about first and
//! carried out as answered, leave the left dock holding the one navigator
//! alone. The runs hold what no proof covers: the two moves, opens,
//! threads, links, undo, redo, reopening, jumps and a removed account. And
//! each answer is compared with a table written here, for left docks that
//! are the sidebar and that are not.
//!
//! The same runs test docks and the centre's edits (component 61), from
//! D160's text and again for neither role: they split and fill the right
//! and the bottom dock, and every group is answered by where it is.

use kyubi_core::layout::{
    AccountHome, AcctRef, Axis, CentreAnswer, ContextKey, Dest, Direction, FilterPair, Layout,
    Link, NodeId, NodeView, OpenKind, PanelAccounts, PanelFacts, PanelId, PanelRole, ProfileRef,
    Region, Side, SidebarAnswer, SidebarEdit, Visibility,
};
use proptest::prelude::*;

use super::layouts::Preset;
use crate::views::ViewKind;

const REGIONS: [Region; 4] = [Region::Centre, Region::Left, Region::Right, Region::Bottom];

fn preset(preset: Preset) -> Layout {
    Layout::from_nested(&preset.desc(), ViewKind::Start.key(), ProfileRef::new(0))
        .expect("a built-in layout loads")
}

/// Every tab group of region `region`, with its panels.
fn groups_in(layout: &Layout, region: Region) -> Vec<(NodeId, Vec<PanelId>)> {
    let mut found = Vec::new();
    let mut left: Vec<NodeId> = layout.root(region).into_iter().collect();
    while let Some(node) = left.pop() {
        match layout.node(node) {
            Some(NodeView::Split { children, .. }) => left.extend(children),
            Some(NodeView::TabGroup { panels, .. }) => found.push((node, panels)),
            None => {}
        }
    }
    found
}

/// Every tab group of the window.
fn groups(layout: &Layout) -> Vec<(NodeId, Vec<PanelId>)> {
    REGIONS
        .into_iter()
        .flat_map(|r| groups_in(layout, r))
        .collect()
}

/// The panels that show the navigator.
fn navigators(layout: &Layout) -> Vec<PanelId> {
    layout
        .panels()
        .into_iter()
        .filter(|&p| layout.facts(p).map(|f| f.context) == Some(ViewKind::Navigator.key()))
        .collect()
}

/// A room's timeline, or a thread's, of account 1 or 2.
fn timeline(n: u8) -> PanelFacts {
    PanelFacts {
        context: ContextKey::new(1000 + u64::from(n % 6)),
        role: PanelRole::Timeline,
        accounts: PanelAccounts::One(AcctRef::new(1 + u32::from(n % 2))),
        per_room: true,
    }
}

/// Asks the core about `edit` and carries out its answer, as
/// `Workspace::sidebar_edit` does.
fn ask(layout: &mut Layout, edit: SidebarEdit, run: impl FnOnce(&mut Layout) -> bool) -> bool {
    match layout.sidebar_answer(ViewKind::Navigator.key(), edit) {
        SidebarAnswer::Run => run(layout),
        SidebarAnswer::HideDock => layout
            .set_dock_visibility(Region::Left, Visibility::Hidden)
            .is_ok(),
        SidebarAnswer::Refused => false,
    }
}

/// One of the shell's edits: which, and three free choices for what it
/// names.
type Op = (u8, u8, u8, u8);

/// How many kinds of edit [`step`] knows.
const KINDS: u8 = 37;

/// Runs one edit. Where the shell edits only the focused panel or group,
/// any one is taken: the rule does not rest on focus.
fn step(layout: &mut Layout, (kind, a, b, c): Op) -> bool {
    fn pick<T: Copy>(from: &[T], at: u8) -> Option<T> {
        from.get(usize::from(at) % from.len().max(1)).copied()
    }
    let all = groups(layout);
    let Some((group, tabs)) = all.get(usize::from(a) % all.len().max(1)).cloned() else {
        return false;
    };
    let panels = layout.panels();
    let (Some(panel), Some(own)) = (pick(&panels, a), pick(&tabs, b)) else {
        return false;
    };
    let region = REGIONS[usize::from(b) % 4];
    let dock = REGIONS[1 + usize::from(b) % 3];
    let axis = if c.is_multiple_of(2) {
        Axis::Horizontal
    } else {
        Axis::Vertical
    };
    let dir = [
        Direction::Left,
        Direction::Right,
        Direction::Up,
        Direction::Down,
    ][usize::from(b) % 4];
    let views: Vec<PanelFacts> = ViewKind::ALL
        .into_iter()
        .filter(|k| *k != ViewKind::Start)
        .map(ViewKind::facts)
        .collect();
    let rooms: Vec<PanelId> = panels
        .iter()
        .copied()
        .filter(|&panel| {
            layout
                .facts(panel)
                .is_some_and(|f| f.role == PanelRole::Timeline)
        })
        .collect();
    match kind {
        // The edits the core has a question for.
        0 => {
            let Some(facts) = layout.facts(own) else {
                return false;
            };
            ask(layout, SidebarEdit::Split(group), |l| {
                l.split(group, axis, Side::After, facts).is_ok()
            })
        }
        1 => ask(layout, SidebarEdit::SplitOut(panel), |l| {
            l.split_out(panel, axis, Side::After).is_ok()
        }),
        2 => ask(layout, SidebarEdit::Zoom(group), |l| {
            l.toggle_zoom(group).is_ok()
        }),
        3 => ask(layout, SidebarEdit::Collapse(group), |l| {
            l.collapse(group).is_ok()
        }),
        4 => ask(layout, SidebarEdit::Close(panel), |l| {
            l.close(panel).is_ok()
        }),
        5 => ask(layout, SidebarEdit::CloseGroup(group), |l| {
            l.close_group(group).is_ok()
        }),
        6 | 7 => ask(layout, SidebarEdit::MovePanel(panel, region), |l| {
            l.move_panel(panel, Dest::Region(region)).is_ok()
        }),
        8 | 9 => ask(layout, SidebarEdit::MoveGroup(group, region), |l| {
            l.move_group(group, Dest::Region(region)).is_ok()
        }),
        10 | 11 => {
            let Some(from) = pick(&panels, c) else {
                return false;
            };
            ask(layout, SidebarEdit::Target(group), |l| {
                l.link(Link::Target { from, to: group }, FilterPair::Supported)
                    .is_ok()
            })
        }
        // The rest, which the shell runs without asking.
        12 | 13 => pick(&views, b).is_some_and(|f| layout.open(panel, f, OpenKind::Target).is_ok()),
        14 => layout.open(panel, timeline(b), OpenKind::Target).is_ok(),
        15 => layout.open(panel, timeline(b), OpenKind::Preview).is_ok(),
        16 => layout
            .open(panel, timeline(b), OpenKind::Beside(axis, Side::After))
            .is_ok(),
        17 => layout.open(panel, timeline(b), OpenKind::Thread).is_ok(),
        18 => pick(&rooms, a).is_some_and(|r| layout.open_thread_tab(r, timeline(b), true).is_ok()),
        19 => pick(&rooms, a)
            .and_then(|r| layout.group_of(r))
            .is_some_and(|group| layout.insert(timeline(b), group, 0).is_ok()),
        20 => pick(&rooms, a).is_some_and(|r| layout.replace_context(r, timeline(b)).is_ok()),
        21 => layout
            .open_background(
                timeline(b),
                &[
                    AccountHome {
                        account: AcctRef::new(1),
                        profile: ProfileRef::new(0),
                    },
                    AccountHome {
                        account: AcctRef::new(2),
                        profile: ProfileRef::new(0),
                    },
                ],
            )
            .is_ok(),
        22 => layout.undo().is_ok(),
        23 => layout.redo().is_ok(),
        24 => layout.reopen_closed().is_ok(),
        25 => layout.jump(c.is_multiple_of(2)).is_ok(),
        26 => layout
            .close_account(AcctRef::new(1 + u32::from(b % 2)))
            .is_ok(),
        27 => layout.close_other_tabs(group).is_ok(),
        28 => layout.close_others(group).is_ok(),
        29 => layout.merge_previous(group).is_ok(),
        30 => layout.swap_next(group).is_ok() || layout.flip_axis(group).is_ok(),
        31 => layout.rotate(group, c.is_multiple_of(2)).is_ok(),
        32 => layout.restore(group).is_ok() || layout.equalize(region).is_ok(),
        33 => {
            if c.is_multiple_of(2) {
                layout.toggle_dock(dock).is_ok()
            } else {
                layout.toggle_dock_auto_hide(dock).is_ok()
            }
        }
        34 => layout.focus_dock(dock).is_ok() || layout.toggle_dock_focus().is_ok(),
        35 => layout.resize_dock(dock, i64::from(c) - 128).is_ok(),
        _ => layout.resize_toward(group, dir, 50).is_ok() || layout.focus_group(group).is_ok(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2000, .. ProptestConfig::default() })]

    /// D94: "While the left dock holds the navigator alone, as every
    /// built-in layout starts, it stays so", and "there is always one
    /// navigator".
    #[test]
    fn the_sidebar_keeps_standing(
        two_chats in any::<bool>(),
        ops in proptest::collection::vec((0..KINDS, any::<u8>(), any::<u8>(), any::<u8>()), 1..60),
    ) {
        let mut layout = preset(if two_chats { Preset::TwoChats } else { Preset::Classic });
        let navigator = navigators(&layout);
        prop_assert_eq!(navigator.len(), 1);
        for op in ops {
            let _done = step(&mut layout, op);
            let held: Vec<Vec<PanelId>> =
                groups_in(&layout, Region::Left).into_iter().map(|(_, p)| p).collect();
            prop_assert_eq!(&held, &vec![navigator.clone()], "the left dock after {:?}", op);
            prop_assert_eq!(&navigators(&layout), &navigator, "the navigators after {:?}", op);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 1000, .. ProptestConfig::default() })]

    /// D160: an edit meant for the centre's groups runs on none of a dock's,
    /// and the answer names the dock. A split, and an ID that names nothing
    /// any more, are the layout's own to refuse.
    #[test]
    fn a_docks_group_is_answered_by_its_dock(
        two_chats in any::<bool>(),
        ops in proptest::collection::vec((0..KINDS, any::<u8>(), any::<u8>(), any::<u8>()), 1..60),
    ) {
        let mut layout = preset(if two_chats { Preset::TwoChats } else { Preset::Classic });
        let mut seen: Vec<NodeId> = Vec::new();
        for op in ops {
            let _done = step(&mut layout, op);
            for region in REGIONS {
                let wanted = match region {
                    Region::Centre => CentreAnswer::Run,
                    Region::Left => CentreAnswer::Dock(Region::Left),
                    Region::Right => CentreAnswer::Dock(Region::Right),
                    Region::Bottom => CentreAnswer::Dock(Region::Bottom),
                };
                for (group, _) in groups_in(&layout, region) {
                    let answer = layout.centre_answer(group);
                    prop_assert!(answer == wanted, "a group of the {} after {:?}", region, op);
                    seen.push(group);
                }
                if let Some(root) = layout.root(region)
                    && matches!(layout.node(root), Some(NodeView::Split { .. }))
                {
                    prop_assert!(layout.centre_answer(root) == CentreAnswer::Run, "a split");
                }
            }
            for gone in seen.iter().filter(|id| layout.node(**id).is_none()) {
                prop_assert!(layout.centre_answer(*gone) == CentreAnswer::Run, "a stale ID");
            }
        }
    }
}

/// What D94 says of `edit`, told by where the panels are.
fn wanted(layout: &Layout, edit: SidebarEdit) -> SidebarAnswer {
    let left = groups_in(layout, Region::Left);
    let alone = match left.as_slice() {
        [(_, tabs)] => tabs.len() == 1 && navigators(layout).contains(&tabs[0]),
        _ => false,
    };
    if !alone {
        return SidebarAnswer::Run;
    }
    let (sidebar, navigator) = (left[0].0, left[0].1[0]);
    let live_panel = |p: PanelId| layout.panels().contains(&p);
    let live_group = |g: NodeId| groups(layout).iter().any(|(n, _)| *n == g);
    let (closes, changes) = match edit {
        SidebarEdit::Close(p) => (p == navigator, false),
        SidebarEdit::CloseGroup(g) => (g == sidebar, false),
        SidebarEdit::Split(g) | SidebarEdit::Collapse(g) | SidebarEdit::Target(g) => {
            (false, g == sidebar)
        }
        // A zoom may always be taken off (verification.md, 43, reading 1).
        SidebarEdit::Zoom(g) => (false, g == sidebar && layout.zoomed() != Some(g)),
        SidebarEdit::SplitOut(p) => (false, p == navigator),
        SidebarEdit::MovePanel(p, to) => (
            false,
            p == navigator || (to == Region::Left && live_panel(p)),
        ),
        SidebarEdit::MoveGroup(g, to) => {
            (false, g == sidebar || (to == Region::Left && live_group(g)))
        }
    };
    match (closes, changes) {
        (true, _) => SidebarAnswer::HideDock,
        (false, true) => SidebarAnswer::Refused,
        (false, false) => SidebarAnswer::Run,
    }
}

/// Every answer against [`wanted`], for a left dock that is the sidebar
/// (shown, hidden and zoomed) and for one that is empty, a split, of two
/// tabs and of another view; with every panel, group and split of the
/// window, and with IDs that name nothing any more.
#[test]
fn every_answer_is_the_designs() {
    let start = || {
        let mut layout = preset(Preset::TwoChats);
        let (centre, _) = groups_in(&layout, Region::Centre)[0];
        layout
            .insert(ViewKind::Settings.facts(), centre, 0)
            .expect("a centre panel");
        let features = layout
            .insert(ViewKind::Features.facts(), centre, 0)
            .expect("a panel for the right dock");
        layout
            .move_panel(features, Dest::Region(Region::Right))
            .expect("a right dock");
        let (left, tabs) = groups_in(&layout, Region::Left)[0].clone();
        (layout, left, tabs[0])
    };
    let log = ViewKind::Log.facts();
    let mut docks: Vec<(&str, bool, Layout)> = Vec::new();

    docks.push(("the sidebar", true, start().0));
    let (mut hidden, ..) = start();
    hidden
        .set_dock_visibility(Region::Left, Visibility::Hidden)
        .expect("a dock hides");
    docks.push(("a hidden sidebar", true, hidden));
    let (mut zoomed, left, _) = start();
    zoomed.toggle_zoom(left).expect("the core itself zooms it");
    docks.push(("a zoomed sidebar", true, zoomed));
    let (mut empty, _, navigator) = start();
    empty.close(navigator).expect("the core itself closes it");
    docks.push(("an empty dock", false, empty));
    let (mut split, left, _) = start();
    split
        .split(left, Axis::Vertical, Side::After, log)
        .expect("the core itself splits it");
    docks.push(("a split", false, split));
    let (mut tabbed, left, _) = start();
    tabbed.insert(log, left, 1).expect("a second tab");
    docks.push(("two tabs", false, tabbed));
    let (mut other, left, navigator) = start();
    other.insert(log, left, 1).expect("a second tab");
    other.close(navigator).expect("the core itself closes it");
    docks.push(("another view", false, other));

    // A panel and a group that were closed, so their IDs name nothing.
    let (mut gone, ..) = start();
    let (centre, _) = groups_in(&gone, Region::Centre)[1];
    let stale_panel = gone
        .split(centre, Axis::Vertical, Side::After, log)
        .expect("a group to close");
    let stale_group = gone.group_of(stale_panel).expect("its group");

    for (name, stands, layout) in docks {
        assert_eq!(
            layout.sidebar(ViewKind::Navigator.key()).is_some(),
            stands,
            "{name}"
        );
        let mut nodes: Vec<NodeId> = groups(&layout).into_iter().map(|(n, _)| n).collect();
        nodes.extend(REGIONS.into_iter().filter_map(|r| layout.root(r)));
        if layout.node(stale_group).is_none() {
            nodes.push(stale_group);
        }
        let mut panels = layout.panels();
        if !panels.contains(&stale_panel) {
            panels.push(stale_panel);
        }
        let mut edits = Vec::new();
        for n in nodes {
            edits.extend([
                SidebarEdit::Split(n),
                SidebarEdit::Zoom(n),
                SidebarEdit::Collapse(n),
                SidebarEdit::CloseGroup(n),
                SidebarEdit::Target(n),
            ]);
            edits.extend(REGIONS.map(|r| SidebarEdit::MoveGroup(n, r)));
        }
        for p in panels {
            edits.extend([SidebarEdit::SplitOut(p), SidebarEdit::Close(p)]);
            edits.extend(REGIONS.map(|r| SidebarEdit::MovePanel(p, r)));
        }
        for (at, edit) in edits.into_iter().enumerate() {
            let answer = layout.sidebar_answer(ViewKind::Navigator.key(), edit);
            assert!(answer == wanted(&layout, edit), "{name}, edit {at}");
        }
    }
}
