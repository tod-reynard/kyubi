// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a new-tab panel opens takes its place (LT-57), from D112 and the row
//! for `open_in_place` in ui-and-keyboard.md's
//! [Edit operations](../../../../docs/ui-and-keyboard.md#edit-operations),
//! not from the specification functions: workspaces drawn by hand with the
//! tabs written out after the edit, and random runs in which it changes one
//! tab and nothing else.

#![expect(
    clippy::unwrap_used,
    reason = "a workspace drawn by hand that cannot be drawn must fail its test"
)]

use kyubi_core::layout::{
    AccountHome, AcctRef, ContextKey, Dest, EditError, FilterPair, Layout, Link, NodeId, PanelId,
    PanelRole, ProfileError, ProfileRef, Region, Visibility,
};
use proptest::prelude::*;

use super::jumps::{Step, arrangement, shown, step, take, window};
use super::refusals::{alone, navigation, of_account, two};
use super::{START, facts, picture, tabs, timeline};

/// A new-tab panel: a view like any other to the core.
const NEW_TAB: u64 = 60;

/// Carries out the edit and checks what every success has in common: the
/// new panel is focused, and the old one is gone.
#[track_caller]
fn opened(layout: &mut Layout, place: PanelId, room: u64) -> PanelId {
    let new = layout.open_in_place(place, timeline(room)).unwrap();
    assert_ne!(new, place);
    assert_eq!(layout.focused_panel(), new);
    assert_eq!(layout.facts(new).unwrap().context.raw(), room);
    assert!(layout.facts(place).is_none());
    new
}

#[test]
fn a_room_takes_the_new_tabs_place_among_other_tabs() {
    let (mut layout, left, right) = two();
    let place = layout.insert(facts(NEW_TAB), left, 1).unwrap();
    layout.insert(facts(12), left, 2).unwrap();
    layout.activate(left, 0).unwrap();
    assert_eq!(shown(&layout, left), (vec![10, NEW_TAB, 12], 0));
    let new = opened(&mut layout, place, 20);
    assert_eq!(shown(&layout, left), (vec![10, 20, 12], 1));
    assert_eq!(shown(&layout, right), (vec![11], 0));
    assert!(!layout.is_preview(new));

    // One undo step, and the new-tab panel is not among the closed ones.
    let nothing = layout.reopen_closed().unwrap_err();
    assert_eq!(nothing, EditError::NothingClosed);
    layout.undo().unwrap();
    let left = layout.reading_order(Region::Centre)[0];
    assert_eq!(shown(&layout, left), (vec![10, NEW_TAB, 12], 0));
}

/// "Choosing a room another panel shows makes a second view of it", in the
/// same group too.
#[test]
fn a_room_that_is_open_is_opened_again() {
    let (mut layout, left, right) = two();
    let room = layout.insert(timeline(20), left, 1).unwrap();
    let place = layout.insert(facts(NEW_TAB), right, 1).unwrap();
    let second = opened(&mut layout, place, 20);
    assert_eq!(shown(&layout, left).0, [10, 20]);
    assert_eq!(shown(&layout, right), (vec![11, 20], 1));
    assert!(layout.facts(room).is_some());

    let place = layout.insert(facts(NEW_TAB), right, 2).unwrap();
    let third = opened(&mut layout, place, 20);
    assert_ne!(second, third);
    assert_eq!(shown(&layout, right), (vec![11, 20, 20], 2));
}

#[test]
fn a_new_tab_alone_in_a_dock_keeps_its_dock() {
    let (mut layout, centre, _) = alone();
    let place = layout.insert(facts(NEW_TAB), centre, 1).unwrap();
    layout
        .move_panel(place, Dest::Region(Region::Right))
        .unwrap();
    let dock = layout.group_of(place).unwrap();
    layout.focus_group(centre).unwrap();
    layout
        .set_dock_visibility(Region::Right, Visibility::Hidden)
        .unwrap();
    opened(&mut layout, place, 20);
    assert_eq!(layout.focus(), dock);
    assert_eq!(layout.dock_visibility(Region::Right), Visibility::Shown);
    assert_eq!(shown(&layout, dock), (vec![20], 0));
    assert_eq!(shown(&layout, centre), (vec![10], 0));
}

/// "The new panel replaces it as an `insert` would."
#[test]
fn a_view_takes_the_start_panels_place() {
    let start = || Layout::single(ContextKey::new(START), ProfileRef::new(0));
    let mut layout = start();
    let place = layout.focused_panel();
    opened(&mut layout, place, 20);
    let mut inserted = start();
    let group = inserted.focus();
    inserted.insert(timeline(20), group, 0).unwrap();
    assert_eq!(picture(&layout), picture(&inserted));
    let nothing = layout.reopen_closed().unwrap_err();
    assert_eq!(nothing, inserted.reopen_closed().unwrap_err());
}

/// The zoom stays on the group it opens in and leaves another one.
#[test]
fn a_zoom_elsewhere_is_cleared() {
    let (mut layout, left, right) = two();
    let first = layout.insert(facts(NEW_TAB), left, 1).unwrap();
    let second = layout.insert(facts(NEW_TAB), right, 1).unwrap();
    layout.toggle_zoom(right).unwrap();
    opened(&mut layout, second, 20);
    assert_eq!(layout.zoomed(), Some(right));
    opened(&mut layout, first, 21);
    assert_eq!(layout.zoomed(), None);
    assert_eq!(layout.focus(), left);
}

/// "Links naming `panel` move to the new panel": the list goes on filtering
/// what stands there.
#[test]
fn a_filter_goes_on_to_the_new_panel() {
    let (mut layout, left, right) = two();
    let list = layout.insert(navigation(40), left, 1).unwrap();
    let place = layout.insert(facts(NEW_TAB), right, 1).unwrap();
    let to = |to| Link::Filter { from: list, to };
    layout.link(to(place), FilterPair::Supported).unwrap();
    let new = opened(&mut layout, place, 20);
    assert_eq!(layout.links(), [to(new)]);
    assert_eq!(layout.filters_for(new), [list]);
}

#[test]
fn what_is_no_place_is_refused() {
    let (mut layout, left, _) = two();
    let list = layout.insert(navigation(40), left, 1).unwrap();
    let room = layout.insert(timeline(20), left, 2).unwrap();
    let place = layout.insert(facts(NEW_TAB), left, 3).unwrap();
    let gone = layout.insert(facts(12), left, 4).unwrap();
    layout.close(gone).unwrap();
    let start = kyubi_core::layout::PanelFacts {
        role: PanelRole::Start,
        ..facts(START)
    };
    let before = picture(&layout);
    for (panel, what, why) in [
        (gone, timeline(21), EditError::Stale),
        (list, timeline(21), EditError::NotInPlace),
        (room, timeline(21), EditError::NotInPlace),
        (place, start, EditError::StartPanel),
    ] {
        assert_eq!(layout.open_in_place(panel, what).unwrap_err(), why);
        assert_eq!(picture(&layout), before);
    }
}

/// An account of another profile opens in no place of this window (LT-49).
#[test]
fn another_profiles_room_is_refused() {
    let homes = [(1, 0), (2, 1)].map(|(account, profile)| AccountHome {
        account: AcctRef::new(account),
        profile: ProfileRef::new(profile),
    });
    let (mut layout, group, _) = alone();
    let place = layout.insert(facts(NEW_TAB), group, 1).unwrap();
    let before = picture(&layout);
    let foreign = of_account(20, 2);
    let why = layout
        .open_in_place_within(place, foreign, &homes)
        .unwrap_err();
    assert!(matches!(why, ProfileError::OtherProfile));
    assert_eq!(picture(&layout), before);
    let own = of_account(20, 1);
    layout.open_in_place_within(place, own, &homes).unwrap();
    assert_eq!(shown(&layout, group), (vec![10, 20], 1));
}

/// The panels that a view may open in place of, in reading order.
fn places(layout: &Layout) -> Vec<(NodeId, usize, PanelId)> {
    [Region::Centre, Region::Left, Region::Right, Region::Bottom]
        .into_iter()
        .flat_map(|r| layout.reading_order(r))
        .flat_map(|g| {
            let tabs = tabs(layout, g).into_iter().enumerate();
            tabs.map(move |(at, p)| (g, at, p))
        })
        .filter(|(_, _, p)| {
            let role = layout.facts(*p).unwrap().role;
            matches!(role, PanelRole::Other | PanelRole::Start)
        })
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, .. ProptestConfig::default() })]

    /// Wherever the panel stands, its tab changes and no other.
    #[test]
    fn in_place_changes_one_tab(
        steps in proptest::collection::vec((step(), any::<u8>(), 20_u64..25), 1..40),
    ) {
        let (mut layout, _, _) = window();
        for (step, pick, room) in steps {
            if matches!(step, Step::Jump(_)) {
                let places = places(&layout);
                let Some(&(group, at, place)) = places.get(usize::from(pick) % places.len().max(1))
                else {
                    continue;
                };
                let marked = layout.is_preview(place);
                let (mut tabs, mut previews) = arrangement(&layout);
                let new = opened(&mut layout, place, room);
                tabs.get_mut(&(group.index(), group.generation())).unwrap()[at] = new;
                previews.retain(|p| *p != place.raw());
                if marked {
                    previews.push(new.raw());
                    previews.sort_unstable();
                }
                prop_assert_eq!(arrangement(&layout), (tabs, previews));
                prop_assert_eq!(layout.focus(), group);
            } else {
                take(&mut layout, &step);
            }
        }
    }
}
