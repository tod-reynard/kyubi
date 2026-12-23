// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where focus goes in a session part of which cannot be loaded (LT-37),
//! and which docks a window draws (LT-23), from ui-and-keyboard.md's
//! [Persistence](../../../../docs/ui-and-keyboard.md#persistence),
//! [Zoom](../../../../docs/ui-and-keyboard.md#zoom) and
//! [Regions](../../../../docs/ui-and-keyboard.md#regions), not from the
//! specification functions. The first session is the one-time audit's
//! finding L2-5, the docks under a zoom its L2-6.

#![expect(
    clippy::unwrap_used,
    reason = "a workspace drawn by hand that cannot be drawn must fail its test"
)]

use kyubi_core::layout::{
    ContextKey, Dest, DockExtent, Layout, LayoutDesc, LinkDesc, NodeDesc, NodeRef, PanelDesc,
    PanelFacts, PanelRef, ProfileRef, Region, RegionDesc, SessionCase, SessionReport, Visibility,
};
use proptest::prelude::*;

use super::refusals::{alone, navigation};
use super::{START, facts, timeline};

use Region::{Bottom, Centre, Left, Right};

const DOCKS: [Region; 3] = [Left, Right, Bottom];

/// A region with one tab group, which holds `panels`.
fn one_group(panels: &[PanelFacts], visibility: Visibility) -> RegionDesc {
    let panel = |facts: &PanelFacts| PanelDesc {
        facts: *facts,
        group: 0,
        thread_of: None,
        preview_of: None,
    };
    RegionDesc {
        nodes: vec![NodeDesc::Tabs {
            parent: None,
            depth: 0,
            panels: (0..panels.len()).collect(),
            active: 0,
            collapsed: false,
        }],
        root: Some(0),
        panels: panels.iter().map(panel).collect(),
        size: 20,
        visibility,
    }
}

fn group(region: Region) -> NodeRef {
    NodeRef { region, index: 0 }
}

/// A session with a list and what it filters in each dock, whose focus
/// history is `history`: the first of it has focus.
fn session(docks: [Visibility; 3], history: &[Region]) -> LayoutDesc {
    let dock = |n: u64, shown| one_group(&[navigation(40 + n), facts(50 + n)], shown);
    let filter = |region| LinkDesc::Filter {
        from: PanelRef { region, index: 0 },
        to: PanelRef { region, index: 1 },
    };
    LayoutDesc {
        centre: one_group(&[timeline(10), facts(11)], Visibility::Shown),
        left: dock(0, docks[0]),
        right: dock(1, docks[1]),
        bottom: dock(2, docks[2]),
        links: DOCKS.map(filter).to_vec(),
        focus: group(history[0]),
        mru: Some(history.iter().copied().map(group).collect()),
    }
}

/// The region's group has its active tab past its end.
fn broken(mut session: LayoutDesc, region: Region) -> LayoutDesc {
    let at = match region {
        Centre => &mut session.centre,
        Left => &mut session.left,
        Right => &mut session.right,
        Bottom => &mut session.bottom,
    };
    if let Some(NodeDesc::Tabs { active, .. }) = at.nodes.first_mut() {
        *active = 9;
    }
    session
}

/// What the window opens with where the session does not load.
fn fallback() -> LayoutDesc {
    let hidden = Visibility::Hidden;
    LayoutDesc {
        centre: one_group(&[facts(90)], Visibility::Shown),
        left: one_group(&[navigation(91)], Visibility::Shown),
        right: one_group(&[facts(92)], hidden),
        bottom: one_group(&[facts(93)], hidden),
        links: Vec::new(),
        focus: group(Centre),
        mru: None,
    }
}

fn restore(session: &LayoutDesc) -> (Layout, SessionReport) {
    Layout::restore_session(
        session,
        &fallback(),
        ContextKey::new(START),
        ProfileRef::new(0),
    )
}

/// The regions of the focus history as the next save would write it.
fn history(layout: &Layout) -> Vec<Region> {
    let saved = layout.describe().unwrap();
    let history: Vec<Region> = saved.mru.unwrap().iter().map(|n| n.region).collect();
    assert_eq!(history.first(), Some(&saved.focus.region));
    history
}

/// Restores a session of which only `lost` fails its check, and compares
/// the focus history, focus first, with `wanted`. Whatever it is, the
/// regions that load keep their links.
#[track_caller]
fn falls_back(docks: [Visibility; 3], before: &[Region], lost: Region, wanted: &[Region]) {
    let written = broken(session(docks, before), lost);
    let (layout, report) = restore(&written);
    assert!(matches!(report.case, SessionCase::Merged));
    let rejected: Vec<Region> = report.rejected.iter().map(|(r, _)| *r).collect();
    assert_eq!(rejected, [lost], "one region is replaced");
    assert_eq!(history(&layout), wanted, "the focus history");
    assert_eq!(report.focus_dropped, before[0] == lost);
    let gone: Vec<usize> = (0..before.len()).filter(|i| before[*i] == lost).collect();
    assert_eq!(report.dropped_history, gone);
    let links: Vec<usize> = (0..3).filter(|i| DOCKS[*i] == lost).collect();
    assert_eq!(report.dropped_links, links);
    assert_eq!(layout.links().len(), 3 - links.len());
    for (dock, shown) in DOCKS.into_iter().zip(docks) {
        if dock != lost {
            assert_eq!(layout.dock_visibility(dock), shown, "a loaded dock");
        }
    }
}

const SHOWN: Visibility = Visibility::Shown;
const HIDDEN: Visibility = Visibility::Hidden;
const AUTO: Visibility = Visibility::AutoHide;

/// L2-5: an ordinary hidden dock in the history cost the session its links.
#[test]
fn a_history_that_leads_to_a_hidden_dock_keeps_the_links() {
    let docks = [HIDDEN, SHOWN, SHOWN];
    falls_back(docks, &[Centre, Left], Centre, &[Centre, Left]);
}

#[test]
fn focus_falls_to_the_first_dock_that_is_not_hidden() {
    falls_back([SHOWN; 3], &[Centre, Left], Centre, &[Left]);
    falls_back([AUTO; 3], &[Centre, Bottom], Centre, &[Bottom]);
    let docks = [HIDDEN, SHOWN, AUTO];
    let before = [Centre, Left, Right, Bottom];
    falls_back(docks, &before, Centre, &[Right, Left, Bottom]);
    let before = [Centre, Left, Bottom, Right];
    falls_back(docks, &before, Centre, &[Bottom, Left, Right]);
}

#[test]
fn with_only_hidden_docks_focus_is_the_centres() {
    let before = [Centre, Bottom, Left, Right];
    falls_back([HIDDEN; 3], &before, Centre, &before);
}

/// A history that lost its every entry is one that is missing: the focused
/// group, then every region's groups, the centre's first.
#[test]
fn a_history_with_nothing_left_begins_anew() {
    let all = [Centre, Left, Right, Bottom];
    falls_back([SHOWN; 3], &[Centre], Centre, &all);
}

#[test]
fn a_lost_dock_leaves_the_rest_as_it_was() {
    let docks = [SHOWN, HIDDEN, AUTO];
    falls_back(docks, &[Left, Centre], Left, &[Centre]);
    falls_back(docks, &[Centre, Left, Bottom], Left, &[Centre, Bottom]);
    falls_back(docks, &[Bottom, Right, Centre], Right, &[Bottom, Centre]);
    falls_back(docks, &[Left, Right, Bottom], Left, &[Bottom, Right]);
}

#[test]
fn a_whole_session_is_loaded_as_written() {
    let before = [Left, Centre, Right];
    let (layout, report) = restore(&session([SHOWN, HIDDEN, AUTO], &before));
    assert!(matches!(report.case, SessionCase::AsWritten));
    assert!(report.rejected.is_empty() && !report.focus_dropped);
    assert_eq!(history(&layout), before);
    assert_eq!(layout.links().len(), 3);
}

/// The least the centre gets, in em and in lines.
const CENTRE: (u32, u32) = (30, 8);

/// How a dock is drawn: its size, and whether it lies over the centre.
fn drawn(extent: DockExtent) -> (u32, bool) {
    (extent.size, extent.overlay)
}

/// The docks of a window as the page on regions draws them. The docks that
/// are shown yield, the right one before the left, until the centre fits
/// between them; the bottom one alone takes height.
fn wanted(layout: &Layout, em: u32, lines: u32) -> [(u32, bool); 3] {
    if layout.zoomed().is_some() {
        return [(0, false); 3];
    }
    let mut takes = DOCKS.map(|d| match layout.dock_visibility(d) {
        Visibility::Shown => layout.dock_size(d),
        _ => 0,
    });
    for dock in [1, 0] {
        if takes[0] + takes[1] + CENTRE.0 > em {
            takes[dock] = 0;
        }
    }
    if takes[2] + CENTRE.1 > lines {
        takes[2] = 0;
    }
    let focus = layout.region_of(layout.focus());
    let mut all = [(0, false); 3];
    for (n, dock) in DOCKS.into_iter().enumerate() {
        let hidden = matches!(layout.dock_visibility(dock), Visibility::Hidden);
        all[n] = if takes[n] > 0 {
            (takes[n], false)
        } else if !hidden && focus == Some(dock) {
            (layout.dock_size(dock), true)
        } else {
            (0, false)
        };
    }
    all
}

/// A panel in the centre and one in each dock, at the design's own sizes:
/// 28 and 32 em at the sides and 16 lines below. The centre has focus.
fn four_regions() -> Layout {
    let (mut layout, centre, _) = alone();
    for (context, dock) in (20..).zip(DOCKS) {
        let panel = layout.insert(facts(context), centre, 1).unwrap();
        layout.move_panel(panel, Dest::Region(dock)).unwrap();
    }
    for (dock, size) in DOCKS.into_iter().zip([28, 32, 16]) {
        let now = i64::from(layout.dock_size(dock));
        layout.resize_dock(dock, size - now).unwrap();
        assert_eq!(i64::from(layout.dock_size(dock)), size);
    }
    layout.focus_group(centre).unwrap();
    layout
}

fn extents(layout: &Layout, em: u32, lines: u32) -> [(u32, bool); 3] {
    let e = layout.dock_extents(em, lines);
    [drawn(e.left), drawn(e.right), drawn(e.bottom)]
}

#[test]
fn a_narrow_window_takes_the_right_dock_first() {
    let layout = four_regions();
    let all = [(28, false), (32, false), (16, false)];
    assert_eq!(extents(&layout, 90, 24), all);
    assert_eq!(
        extents(&layout, 89, 24),
        [(28, false), (0, false), (16, false)]
    );
    assert_eq!(
        extents(&layout, 58, 24),
        [(28, false), (0, false), (16, false)]
    );
    assert_eq!(
        extents(&layout, 57, 24),
        [(0, false), (0, false), (16, false)]
    );
    assert_eq!(
        extents(&layout, 90, 23),
        [(28, false), (32, false), (0, false)]
    );
}

/// L2-6: a zoomed group fills the window, a dock's own too, so no dock has
/// a band beside it.
#[test]
fn no_dock_is_drawn_under_a_zoom() {
    let mut layout = four_regions();
    layout.toggle_zoom(layout.focus()).unwrap();
    assert_eq!(extents(&layout, 200, 60), [(0, false); 3]);
    layout.toggle_zoom(layout.focus()).unwrap();
    assert_eq!(extents(&layout, 200, 60)[0], (28, false));

    layout.focus_dock(Right).unwrap();
    layout.toggle_zoom(layout.focus()).unwrap();
    assert_eq!(layout.zoomed(), Some(layout.focus()));
    assert_eq!(extents(&layout, 200, 60), [(0, false); 3]);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 4_000, .. ProptestConfig::default() })]

    #[test]
    fn docks_are_drawn_as_the_design_says(
        docks in proptest::array::uniform3((0_usize..3, -30_i64..60)),
        focus in 0_usize..4,
        zoom in proptest::bool::weighted(0.2),
        em in 0_u32..220,
        lines in 0_u32..90,
    ) {
        let mut layout = four_regions();
        for (dock, (shown, by)) in DOCKS.into_iter().zip(docks) {
            // A size below the least is refused or cut; either will do here.
            let _size = layout.resize_dock(dock, by);
            layout.set_dock_visibility(dock, [SHOWN, HIDDEN, AUTO][shown]).unwrap();
        }
        if let Some(dock) = DOCKS.get(focus) {
            // This shows a hidden dock.
            layout.focus_dock(*dock).unwrap();
        }
        if zoom {
            layout.toggle_zoom(layout.focus()).unwrap();
        }
        prop_assert_eq!(extents(&layout, em, lines), wanted(&layout, em, lines));
    }
}
