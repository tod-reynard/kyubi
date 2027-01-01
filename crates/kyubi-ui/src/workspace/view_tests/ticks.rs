// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of selecting several things (D1010), with the member list: by
//! the boxes and the mouse alone, by the keys alone, and what a menu, a
//! filter and `escape` do to them. Which rows a step ticks is the core's
//! (`kyubi_core::ticks`), proved there.

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use kyubi_matrix::account::members::MembersEvent;
use kyubi_matrix::account::moderation::Rights;

use super::super::Workspace;
use super::super::context_menu_tests::{bounds, click, drawn, entries, pick, right_click};
use super::super::members::actions as members;
use super::super::status_bar::Lead;
use super::members_two;
use super::moderation::{open, person, press, question};
use crate::snapshot::ModelSnap;

/// The list of room 1 with `users`, where the account has `may`.
fn members_of(users: &[u64], may: Rights) -> MembersEvent {
    let mut list = members_two();
    let MembersEvent::List {
        outcome, rights, ..
    } = &mut list;
    *outcome = Ok(users.iter().map(|user| person(*user, 0)).collect());
    *rights = Some(may);
    list
}

/// Opens room 1's members view with four people, whom the account may ban.
fn open_members(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    cx.dispatch_action(members::OpenMembers);
    cx.run_until_parked();
    let list = members_of(&[2, 3, 4, 5], super::commands::rights());
    workspace.update(cx, |ws, cx| ws.members_event(0, list, cx));
    cx.run_until_parked();
}

/// The ticked members and the selected one of the focused list.
fn ticked(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> (Vec<u64>, Option<u64>) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Members {
                members, selected, ..
            }) => (
                members
                    .iter()
                    .filter(|m| m.marked)
                    .map(|m| m.user)
                    .collect(),
                selected,
            ),
            _ => panic!("the members have the keys"),
        }
    })
}

/// The middle of the box of `member`, and its row's.
fn places(
    cx: &mut VisualTestContext,
    member: u64,
) -> (gpui::Point<gpui::Pixels>, gpui::Point<gpui::Pixels>) {
    let row = drawn(cx, "kyubi.panel.members.", &format!(".member.{member}"));
    let panel = cx.update(|window, cx| {
        crate::a11y::Pressables::drawn(window, cx)
            .iter()
            .find_map(|d| Some(d.id.strip_suffix(&format!(".member.{member}"))?.to_owned()))
            .expect("the row is drawn")
    });
    let tick = bounds(cx, &format!("{panel}.member.{member}.tick"));
    (tick.center(), row)
}

/// What a screen reader is given of a new frame.
fn tree(cx: &mut VisualTestContext) -> String {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|window, _| window.debug_a11y_tree_json())
        .expect("a frame is drawn")
}

/// What the bar says, if it is there.
fn said(cx: &mut VisualTestContext) -> Option<String> {
    let tree = tree(cx);
    let at = tree.find(" selected")?;
    let start = tree.get(..at)?.rfind('"')? + 1;
    let end = at + tree.get(at..)?.find('"')?;
    tree.get(start..end).map(str::to_owned)
}

/// The mouse alone: a click on a box ticks its row and one on the row does
/// not, `shift` takes in what lies between, and the bar bans them all and
/// takes the ticks off.
#[gpui::test]
fn boxes_are_clicked(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = open(cx);
    open_members(&workspace, cx);
    let (tick, row) = places(cx, 3);
    click(cx, row);
    assert_eq!(ticked(&workspace, cx), (vec![], Some(3)));
    assert_eq!(said(cx), None);
    // The first box is there to be clicked though nothing is ticked yet.
    click(cx, tick);
    assert_eq!(ticked(&workspace, cx), (vec![3], Some(3)));
    assert_eq!(said(cx).as_deref(), Some("1 selected"));
    // The whole margin takes the click, up to the row's edges.
    let (tick, row) = places(cx, 4);
    let above = gpui::point(tick.x - gpui::px(9.), tick.y - gpui::px(15.));
    click(cx, above);
    assert_eq!(ticked(&workspace, cx).0, [3, 4]);
    // A click beside the box moves the selection and leaves the ticks.
    click(cx, row);
    let (_, fifth) = places(cx, 5);
    click(cx, fifth);
    assert_eq!(ticked(&workspace, cx), (vec![3, 4], Some(5)));
    // The box of a ticked row takes its tick off.
    click(cx, tick);
    assert_eq!(ticked(&workspace, cx).0, [3]);
    let all = drawn(cx, "kyubi.panel.members.", ".ticked.clear");
    click(cx, all);
    assert_eq!(ticked(&workspace, cx).0, Vec::<u64>::new());
    // With `shift`, on the box and on the row alike.
    let ((from, _), (to, _)) = (places(cx, 2), places(cx, 4));
    click(cx, from);
    cx.simulate_click(to, Modifiers::shift());
    cx.run_until_parked();
    assert_eq!(ticked(&workspace, cx), (vec![2, 3, 4], Some(4)));
    let (_, third) = places(cx, 3);
    cx.simulate_click(third, Modifiers::shift());
    cx.run_until_parked();
    assert_eq!(ticked(&workspace, cx).0, [2, 3], "the same range, shorter");
    let secondary = cx.update(|_, cx| Modifiers::secondary_key(cx));
    cx.simulate_click(fifth, secondary);
    cx.run_until_parked();
    assert_eq!(ticked(&workspace, cx).0, [2, 3, 5]);
    let all = drawn(cx, "kyubi.panel.members.", ".ticked.all");
    click(cx, all);
    assert_eq!(ticked(&workspace, cx).0, [2, 3, 4, 5]);
    let ban = drawn(cx, "kyubi.panel.members.", ".ticked.ban");
    click(cx, ban);
    let asked = question(&workspace, cx).expect("the user is asked");
    assert_eq!(asked.listed.len(), 4);
}

/// The keys alone: `x` and `space` tick, `shift` with a step takes in the
/// next row, `secondary-a` ticks all, and `escape` takes the ticks off
/// before it does anything else.
#[gpui::test]
fn the_keys_tick(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = open(cx);
    open_members(&workspace, cx);
    press(cx, "j x");
    assert_eq!(ticked(&workspace, cx), (vec![2], Some(2)));
    press(cx, "j j space");
    assert_eq!(ticked(&workspace, cx), (vec![2, 4], Some(4)));
    press(cx, "space");
    assert_eq!(ticked(&workspace, cx).0, [2]);
    press(cx, "escape");
    assert_eq!(ticked(&workspace, cx), (vec![], Some(4)));
    press(cx, "k k shift-j");
    assert_eq!(ticked(&workspace, cx), (vec![2, 3], Some(3)));
    press(cx, "shift-down");
    assert_eq!(ticked(&workspace, cx).0, [2, 3, 4]);
    press(cx, "shift-k");
    assert_eq!(ticked(&workspace, cx), (vec![2, 3], Some(3)));
    press(cx, "secondary-a");
    assert_eq!(ticked(&workspace, cx), (vec![2, 3, 4, 5], Some(3)));
    press(cx, "secondary-a");
    assert_eq!(ticked(&workspace, cx).0, Vec::<u64>::new());
}

/// In the sidebar the first `escape` takes the ticks off and the second goes
/// back to the messages.
#[gpui::test]
fn escape_takes_the_ticks_off_first(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = open(cx);
    cx.dispatch_action(members::FocusMembers);
    cx.run_until_parked();
    let list = members_of(&[2, 3], super::commands::rights());
    workspace.update(cx, |ws, cx| ws.members_event(0, list, cx));
    cx.run_until_parked();
    let state = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let p = ws.layout.focused_panel().raw();
            (ws.members_ticked(p), ws.active_sidebar(p).is_some())
        })
    };
    press(cx, "j x");
    assert_eq!(state(cx), (true, true));
    press(cx, "escape");
    assert_eq!(state(cx), (false, true));
    press(cx, "escape");
    assert_eq!(state(cx), (false, false));
}

/// A right click on somebody without a tick is about them alone and leaves
/// the ticks; "Select" there adds them. On a ticked one it is about all.
#[gpui::test]
fn a_menu_beside_the_ticks_is_about_its_row(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = open(cx);
    open_members(&workspace, cx);
    for member in [2, 3] {
        let (tick, _) = places(cx, member);
        click(cx, tick);
    }
    let (_, row) = places(cx, 5);
    right_click(cx, row);
    assert!(entries(&workspace, cx).contains(&"ban"));
    pick(cx, "ban");
    let asked = question(&workspace, cx).expect("the user is asked");
    let users: Vec<u64> = asked.listed.iter().map(|(_, user, _)| *user).collect();
    assert_eq!(users, [5]);
    press(cx, "n");
    assert_eq!(ticked(&workspace, cx), (vec![2, 3], Some(5)));
    // A key takes the ticked ones, wherever the selection is.
    press(cx, "shift-b");
    let asked = question(&workspace, cx).expect("the user is asked");
    assert_eq!(asked.listed.len(), 2);
    press(cx, "n");
    right_click(cx, row);
    pick(cx, "mark");
    assert_eq!(ticked(&workspace, cx).0, [2, 3, 5]);
    right_click(cx, row);
    // It says how many it is about, and holds nothing about one person.
    assert!(!entries(&workspace, cx).contains(&"profile"));
    assert!(tree(cx).contains("Ban from room (3)"));
    pick(cx, "ban");
    let asked = question(&workspace, cx).expect("the user is asked");
    assert_eq!(asked.listed.len(), 3);
}

/// The ticked people leave the room while the menu about them is open: its
/// entry asks about nobody, and not about whoever is selected (B1421).
#[gpui::test]
fn a_menu_of_people_who_left_is_about_nobody(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = open(cx);
    open_members(&workspace, cx);
    for member in [2, 3] {
        let (tick, _) = places(cx, member);
        click(cx, tick);
    }
    press(cx, "j");
    let selected = ticked(&workspace, cx).1.expect("somebody is selected");
    assert!(![2, 3].contains(&selected));
    cx.dispatch_action(crate::workspace::context_menu_actions::Open::default());
    cx.run_until_parked();
    assert!(entries(&workspace, cx).contains(&"ban"));
    let list = members_of(&[1, 4, 5], super::commands::rights());
    workspace.update(cx, |ws, cx| ws.members_event(0, list, cx));
    cx.run_until_parked();
    assert_eq!(ticked(&workspace, cx), (vec![], Some(selected)));
    pick(cx, "ban");
    assert!(question(&workspace, cx).is_none());
}

/// Where the account may do nothing to anybody, no row has a box, the menu
/// has no "Select" and the status bar names no key for it.
#[gpui::test]
fn no_boxes_where_nothing_can_be_done(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = open(cx);
    open_members(&workspace, cx);
    press(cx, "j");
    let named = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            let leads = workspace.read(cx).leads_now(window, cx);
            leads.iter().any(|(_, lead)| *lead == Lead::Select)
        })
    };
    assert!(named(cx));
    let (_, row) = places(cx, 2);
    assert!(tree(cx).contains("Select Person 2"));
    let list = members_of(&[2, 3], super::commands::ordinary());
    workspace.update(cx, |ws, cx| ws.members_event(0, list, cx));
    cx.run_until_parked();
    assert!(!named(cx));
    assert!(!tree(cx).contains("Select Person 2"));
    right_click(cx, row);
    assert!(!entries(&workspace, cx).contains(&"mark"));
}

/// A filter hides ticked people and keeps their ticks; the bar says how
/// many, and an act takes them too.
#[gpui::test]
fn a_filter_hides_ticked_people(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = open(cx);
    open_members(&workspace, cx);
    press(cx, "secondary-a");
    press(cx, "/ 3 enter");
    assert_eq!(said(cx).as_deref(), Some("4 selected, 3 hidden"));
    press(cx, "shift-b");
    let asked = question(&workspace, cx).expect("the user is asked");
    assert_eq!(asked.listed.len(), 4);
    let first = asked.listed.first().map(|(_, user, _)| *user);
    assert_eq!(first, Some(3), "who is shown comes first");
}
