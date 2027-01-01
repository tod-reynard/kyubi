// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of hint mode over every element that can be pressed
//! (`hints.rs`, D122): `secondary-j` labels a space in the rail, an
//! account, a room in the navigator, a tab, a timeline row, a member and
//! the composer as well as the tab groups, from the composer too; a
//! completed label does what a click on its target does; and a label
//! finished with `shift` opens a navigator room in a split.

use gpui::{Entity, Focusable as _, TestAppContext, VisualTestContext, px};
use kyubi_matrix::account::avatars::Face;
use kyubi_matrix::account::rows::{RoomKey, SpaceTab};
use kyubi_settings::groups::KeymapPreset;

use super::drag_tests::{entry, groups, open, panel_of, press, reading, run};
use super::preset_tests::workspace_with;
use super::view_tests::{members_two, message_row};
use super::{PanelKind, Workspace};
use crate::actions;
use crate::snapshot::{HintSnap, ModelSnap};
use crate::views::ViewKind;

/// A workspace with the `kyubi` preset and one account whose navigator
/// lists rooms 1 and 2, each with messages 1 and 2, and whose rail holds
/// space 10; focus is on the navigator.
fn rooms(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    let (workspace, cx) = workspace_with(cx, KeymapPreset::Kyubi);
    workspace.update(cx, |ws, cx| {
        let model = ws.accounts.first_mut().expect("one account");
        model.rooms.clear();
        for key in 1..=2 {
            model.rooms.push_back(entry(key, false));
            model.tab_rooms.push_back(entry(key, false));
            let rows = [1, 2].map(|row| message_row(row, false));
            model
                .timelines
                .insert(RoomKey(key), rows.into_iter().collect());
        }
        model.rooms.push_back(entry(10, true));
        let space = SpaceTab {
            space: RoomKey(10),
            name: "space".to_owned(),
            face: Face::default(),
        };
        model.spaces.push_back(space.clone());
        model.strip.push_back(space);
        cx.notify();
    });
    run(cx, actions::OpenNavigator);
    (workspace, cx)
}

/// The navigator panel's number.
fn navigator_panel(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> u64 {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.layout
            .panels()
            .into_iter()
            .find(|p| ws.panel_kind(*p) == PanelKind::View(ViewKind::Navigator))
            .expect("the navigator is open")
            .raw()
    })
}

/// The navigator entry's place of room `room`, as its accessibility ID
/// carries it.
fn place(workspace: &Entity<Workspace>, room: u64, cx: &mut VisualTestContext) -> u64 {
    workspace.update(cx, |ws, _| ws.timeline_context(0, RoomKey(room)).raw())
}

/// Starts hint mode with `keys` and gives its labels.
fn start(workspace: &Entity<Workspace>, keys: &str, cx: &mut VisualTestContext) -> Vec<HintSnap> {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    press(cx, keys);
    cx.update(|_, cx| workspace.read(cx).hints.snap())
}

/// The label of target `target`.
fn label_of(labels: &[HintSnap], target: &str) -> String {
    labels.iter().find(|h| h.target == target).map_or_else(
        || panic!("{target} is labelled: {labels:?}"),
        |h| h.label.clone(),
    )
}

/// Types `label`, its last letter with `shift` where `shifted`.
fn type_label(label: &str, shifted: bool, cx: &mut VisualTestContext) {
    let count = label.chars().count();
    let keys: Vec<String> = label
        .chars()
        .enumerate()
        .map(|(at, c)| {
            if shifted && at + 1 == count {
                format!("shift-{c}")
            } else {
                c.to_string()
            }
        })
        .collect();
    press(cx, &keys.join(" "));
}

/// Starts hint mode and types the label of `target`.
fn press_hint(
    workspace: &Entity<Workspace>,
    target: &str,
    shifted: bool,
    cx: &mut VisualTestContext,
) {
    let labels = start(workspace, "secondary-j", cx);
    let label = label_of(&labels, target);
    type_label(&label, shifted, cx);
    assert_eq!(
        shown(workspace, cx),
        Vec::<String>::new(),
        "hint mode ended"
    );
}

/// The targets hint mode labels now, by their accessibility IDs.
fn shown(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|_, cx| {
        let labels = workspace.read(cx).hints.snap();
        labels.into_iter().map(|h| h.target).collect()
    })
}

/// Room `room` (1 or 2) kept open in the navigator's target and focused,
/// as `shift-enter` on its row of the navigator opens it, a second room as
/// a tab beside the first; gives its panel.
fn kept(workspace: &Entity<Workspace>, room: u64, cx: &mut VisualTestContext) -> u64 {
    run(cx, actions::OpenNavigator);
    workspace.update(cx, |ws, cx| {
        ws.nav.selection = usize::from(room == 2);
        cx.notify();
    });
    cx.run_until_parked();
    press(cx, "shift-enter");
    assert_eq!(reading(workspace, cx), Some(room), "the room is open");
    panel_of(workspace, room, cx).raw()
}

/// `secondary-j` labels every kind of element that can be pressed, each by
/// its accessibility ID, as well as the tab groups.
#[gpui::test]
fn every_kind_of_pressable_element_is_labelled(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    // Two rooms, so that the group has a tab bar.
    let other = kept(&workspace, 1, cx);
    let room = kept(&workspace, 2, cx);
    run(cx, actions::OpenNavigator);
    let nav = navigator_panel(&workspace, cx);
    let entry = place(&workspace, 2, cx);
    let labels = start(&workspace, "secondary-j", cx);
    let targets: Vec<&str> = labels.iter().map(|h| h.target.as_str()).collect();
    for target in [
        format!("kyubi.panel.navigator.{nav}.tab.outside"),
        format!("kyubi.panel.navigator.{nav}.tab.10"),
        format!("kyubi.panel.navigator.{nav}.account.1"),
        format!("kyubi.panel.navigator.{nav}.entry.{entry}"),
        format!("kyubi.tab.{room}"),
        format!("kyubi.tab.{other}"),
        format!("kyubi.panel.timeline.{room}.composer"),
        "kyubi.bar.palette".to_owned(),
    ] {
        assert!(targets.contains(&target.as_str()), "{target}: {targets:?}");
    }
    let row = format!("kyubi.panel.timeline.{room}.row.");
    assert!(
        targets.iter().any(|t| t.starts_with(&row)),
        "a row: {targets:?}"
    );
    assert!(
        targets.iter().any(|t| t.starts_with("kyubi.group.")),
        "a group: {targets:?}"
    );
    let mut letters: Vec<&str> = labels.iter().map(|h| h.label.as_str()).collect();
    letters.sort_unstable();
    letters.dedup();
    assert_eq!(letters.len(), labels.len(), "every label is its own");
    // `escape` ends it and the navigator has the focus again.
    press(cx, "escape");
    assert_eq!(shown(&workspace, cx), Vec::<String>::new());
    let focused = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    assert_eq!(focused, nav);
}

/// A space's label in the rail shows the space, as a click on it does.
#[gpui::test]
fn a_spaces_label_shows_the_space(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let nav = navigator_panel(&workspace, cx);
    press_hint(
        &workspace,
        &format!("kyubi.panel.navigator.{nav}.tab.10"),
        false,
        cx,
    );
    let tab = cx.update(|_, cx| workspace.read(cx).nav.tab);
    assert_eq!(
        tab,
        kyubi_matrix::account::actor::Tab::Space(RoomKey(10)),
        "the space is shown"
    );
}

/// A room's label in the navigator shows it as a preview, ready to type in,
/// as a click does (D200); finished with `shift`, it opens the
/// room in a group right of the target, as `navigator::OpenRight` does.
#[gpui::test]
fn a_rooms_label_previews_it_and_shift_splits(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let nav = navigator_panel(&workspace, cx);
    let first = place(&workspace, 1, cx);
    press_hint(
        &workspace,
        &format!("kyubi.panel.navigator.{nav}.entry.{first}"),
        false,
        cx,
    );
    assert_eq!(open(&workspace, cx), [(1, true)], "a preview");
    assert_eq!(reading(&workspace, cx), Some(1), "focused");

    run(cx, actions::OpenNavigator);
    press(cx, "shift-enter");
    assert_eq!(open(&workspace, cx), [(1, false)], "kept");
    run(cx, actions::OpenNavigator);
    let second = place(&workspace, 2, cx);
    press_hint(
        &workspace,
        &format!("kyubi.panel.navigator.{nav}.entry.{second}"),
        true,
        cx,
    );
    assert_eq!(groups(&workspace, cx), [vec![1], vec![2]], "a split");
    assert_eq!(open(&workspace, cx), [(1, false), (2, false)]);
}

/// A tab's label brings its panel forward and focuses it, as a click does.
#[gpui::test]
fn a_tabs_label_focuses_its_panel(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let first = kept(&workspace, 1, cx);
    let second = kept(&workspace, 2, cx);
    assert_eq!(groups(&workspace, cx), [vec![1, 2]], "one group");
    assert_eq!(reading(&workspace, cx), Some(2));
    press_hint(&workspace, &format!("kyubi.tab.{first}"), false, cx);
    assert_eq!(reading(&workspace, cx), Some(1));
    press_hint(&workspace, &format!("kyubi.tab.{second}"), false, cx);
    assert_eq!(reading(&workspace, cx), Some(2));
}

/// `secondary-j` starts hint mode from the composer, where the letters are
/// text; `escape` gives the composer its focus back, and the composer's
/// label focuses it from elsewhere, as a click does.
#[gpui::test]
fn the_composer_starts_hint_mode_and_is_a_target(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let room = kept(&workspace, 1, cx);
    let composer_focused = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            let ws = workspace.read(cx);
            ws.composers
                .get(&room)
                .is_some_and(|c| c.read(cx).focus_handle(cx).is_focused(window))
        })
    };
    run(cx, crate::accounts::FocusComposer);
    assert!(composer_focused(cx), "the composer has the focus");
    start(&workspace, "secondary-j", cx);
    assert_ne!(
        shown(&workspace, cx),
        Vec::<String>::new(),
        "hint mode runs"
    );
    assert!(!composer_focused(cx), "the overlay has the focus");
    press(cx, "escape");
    assert!(composer_focused(cx), "the focus is back");

    run(cx, actions::OpenNavigator);
    assert!(!composer_focused(cx));
    press_hint(
        &workspace,
        &format!("kyubi.panel.timeline.{room}.composer"),
        false,
        cx,
    );
    assert!(composer_focused(cx), "the label focused it");
    assert_eq!(reading(&workspace, cx), Some(1), "in its panel");
}

/// A label's letters stand beside each other on one line, with room for each
/// (B1430): typing the first makes the label narrower and no lower.
#[gpui::test]
fn a_label_is_one_line(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let labels = start(&workspace, "secondary-j", cx);
    let label = labels.first().expect("something is labelled").label.clone();
    assert_eq!(label.chars().count(), 2, "{label}");
    let bounds = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let name: &'static str = format!("hint-{label}").leak();
        cx.debug_bounds(name).expect("it is drawn").size
    };
    let both = bounds(cx);
    let first: String = label.chars().take(1).collect();
    press(cx, &first);
    let one = bounds(cx);
    assert_eq!(both.height, one.height, "one line");
    // Bold at 11 px, no letter of the alphabet's faces is narrower than this.
    assert!(both.width - one.width > px(3.), "{both:?} and {one:?}");
}

/// `secondary-j` while its labels show takes them away as `escape` does, also
/// once a letter is typed: nothing is pressed, and the composer has its focus
/// back. The next one starts anew (D1143).
#[gpui::test]
fn the_chord_again_ends_hint_mode(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let room = kept(&workspace, 1, cx);
    run(cx, crate::accounts::FocusComposer);
    for typed in [false, true] {
        let labels = start(&workspace, "secondary-j", cx);
        let first = labels.first().expect("something is labelled").label.clone();
        assert!(first.chars().count() > 1, "a letter leaves labels: {first}");
        if typed {
            let letter: String = first.chars().take(1).collect();
            press(cx, &letter);
            assert_ne!(shown(&workspace, cx), Vec::<String>::new());
        }
        press(cx, "secondary-j");
        assert_eq!(shown(&workspace, cx), Vec::<String>::new(), "it ended");
        let (focused, text) = cx.update(|window, cx| {
            let ws = workspace.read(cx);
            let composer = ws.composers.get(&room).expect("it is there").read(cx);
            (
                composer.focus_handle(cx).is_focused(window),
                composer.value().to_string(),
            )
        });
        assert!(focused, "the composer has the keys back");
        assert_eq!(text, "", "and no letter");
        assert_eq!(reading(&workspace, cx), Some(1), "nothing was pressed");
    }
}

/// A member's label selects the member, as a click does.
#[gpui::test]
fn a_members_label_selects_the_member(cx: &mut TestAppContext) {
    use super::members::actions as members;
    let (workspace, cx) = rooms(cx);
    kept(&workspace, 1, cx);
    run(cx, members::OpenMembers);
    workspace.update(cx, |ws, cx| ws.members_event(0, members_two(), cx));
    cx.run_until_parked();
    let selected = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            match ws.panel_model(ws.layout.focused_panel(), cx) {
                Some(ModelSnap::Members { selected, .. }) => selected,
                _ => None,
            }
        })
    };
    assert_eq!(selected(cx), None);
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    press_hint(
        &workspace,
        &format!("kyubi.panel.members.{panel}.member.42"),
        false,
        cx,
    );
    assert_eq!(selected(cx), Some(42), "the second member");
}

/// A completed label is the overlay's alone: the typed letters reach
/// neither the composer that had the focus nor the navigator.
#[gpui::test]
fn the_label_reaches_nothing_but_its_target(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let first = kept(&workspace, 1, cx);
    let room = kept(&workspace, 2, cx);
    run(cx, crate::accounts::FocusComposer);
    let selection =
        |cx: &mut VisualTestContext| cx.update(|_, cx| workspace.read(cx).nav.selection);
    let before = selection(cx);
    press_hint(&workspace, &format!("kyubi.tab.{first}"), false, cx);
    assert_eq!(reading(&workspace, cx), Some(1), "the tab's room");
    let typed = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.composers
            .get(&room)
            .map(|c| c.read(cx).value().to_string())
    });
    assert_eq!(typed.as_deref(), Some(""), "no letter in the composer");
    assert_eq!(selection(cx), before, "nor in the navigator");
}
