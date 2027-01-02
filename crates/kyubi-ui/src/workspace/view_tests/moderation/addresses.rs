// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of a room's addresses in the Manage view (D1265).

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::addresses::Stands;
use kyubi_matrix::account::moderation::Failure;
use kyubi_matrix::account::room_addresses::Address;
use kyubi_matrix::account::room_admin::{RoomAdmin, RoomEdit};

use super::{click, deliver, drawn, hear, manage, managed, open, open_manage, press, room, select};
use crate::workspace::Workspace;

const TEA: &str = "#tea:home.example.org";
const OLD: &str = "#old:home.example.org";
const AWAY: &str = "#tea:away.example.org";

/// Room 1 with a main address, one of another server that is listed, and
/// one that is in no list; the account has level `own`.
fn with_addresses(own: i64) -> RoomAdmin {
    let mut admin = room(own);
    let held = admin.addresses.as_mut().expect("the test's addresses");
    let address = |text: &str, main, listed| Address {
        text: text.to_owned(),
        own: text.ends_with(":home.example.org"),
        here: text.ends_with(":home.example.org"),
        main,
        listed,
    };
    held.all = vec![
        address(TEA, true, false),
        address(AWAY, false, true),
        address(OLD, false, false),
    ];
    admin
}

/// What the lines of the addresses say, and whether each is changed.
fn said(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<(String, bool)> {
    let lines = managed(workspace, cx).lines.into_iter();
    lines
        .filter(|line| line.line.starts_with("address."))
        .map(|line| (line.value, line.changed))
        .collect()
}

fn add(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, typed: &str) {
    let at = managed(workspace, cx).at("new_address");
    select(cx, at);
    press(cx, "enter");
    cx.simulate_input(typed);
    cx.run_until_parked();
    press(cx, "enter escape");
}

fn lines(of: &[(&str, bool)]) -> Vec<(String, bool)> {
    let of = of.iter();
    of.map(|(value, changed)| ((*value).to_owned(), *changed))
        .collect()
}

/// An address is typed, made the main one and another taken away by keys;
/// the old main one is listed then, and says that it changed. Nothing is
/// freed before the question.
#[gpui::test]
fn addresses_are_added_chosen_and_taken_away(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = open(cx);
    open_manage(&workspace, cx, 100);
    deliver(&workspace, cx, with_addresses(100));
    let was = lines(&[("main", false), ("listed", false), ("unlisted", false)]);
    assert_eq!(said(&workspace, cx), was);
    let names = format!("{:?}", managed(&workspace, cx).lines);
    assert!(
        !names.contains("tea") && !names.contains("example"),
        "{names}"
    );

    add(&workspace, cx, "green");
    let first = managed(&workspace, cx).first("address.");
    select(cx, first);
    press(cx, "h");
    assert_eq!(
        said(&workspace, cx),
        lines(&[
            ("main", true),
            ("listed", true),
            ("listed", false),
            ("unlisted", false)
        ])
    );
    // The old main address has no change of its own: the new one's goes.
    select(cx, first + 1);
    press(cx, "u");
    assert_eq!(said(&workspace, cx), was);

    add(&workspace, cx, "#green:home.example.org");
    let old = managed(&workspace, cx).first("address.") + 3;
    select(cx, old);
    press(cx, "x");
    assert_eq!(said(&workspace, cx)[3], ("gone".to_owned(), true));
    press(cx, "x");
    assert_eq!(said(&workspace, cx)[3], ("unlisted".to_owned(), false));
    press(cx, "x");
    assert_eq!(managed(&workspace, cx).changes, 2);
    press(cx, "secondary-s");
    assert_eq!(managed(&workspace, cx).questions, ["frees_addresses"]);
    assert!(hear(&heard, |h| h.edited.is_empty()));
    press(cx, "y");
    hear(&heard, |h| {
        let sent = h.edited.first().and_then(|changes| changes.first());
        let Some(RoomEdit::Addresses(edit)) = sent.map(|change| &change.edit) else {
            panic!("the addresses are what was changed");
        };
        assert_eq!(edit.of("#green:home.example.org"), Some(Stands::Listed));
        assert_eq!(edit.of(OLD), Some(Stands::Gone));
        assert_eq!(edit.len(), 2);
    });
}

/// By mouse alone, and what is no address, or is there already, is not taken.
#[gpui::test]
fn addresses_work_by_mouse(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = open(cx);
    open_manage(&workspace, cx, 100);
    deliver(&workspace, cx, with_addresses(100));
    for typed in ["", "green tea", "tea", AWAY] {
        add(&workspace, cx, typed);
        assert_eq!(managed(&workspace, cx).changes, 0, "{typed:?}");
        cx.dispatch_action(manage::Discard);
        cx.run_until_parked();
        let field = managed(&workspace, cx).at("new_address");
        select(cx, field);
        press(cx, "enter secondary-a backspace escape");
    }
    let old = managed(&workspace, cx).first("address.") + 2;
    // It may be below the fold.
    select(cx, old);
    let at = drawn(cx, "kyubi.panel.manage.", &format!("address.{old}.value.0"));
    click(cx, at);
    let now = lines(&[("listed", true), ("listed", false), ("main", true)]);
    assert_eq!(said(&workspace, cx), now);
    // One of another server is in the room's list or is none of its.
    let values = workspace.update(cx, |ws, _| {
        let panel = ws.layout.focused_panel().raw();
        let lines = ws.manage_lines(panel).to_vec();
        let of = |at: usize| ws.manage_values(panel, &lines[at]).len();
        [old - 2, old - 1, old].map(of)
    });
    assert_eq!(values, [3, 2, 3]);
    let at = drawn(
        cx,
        "kyubi.panel.manage.",
        &format!("address.{}.take_off", old - 1),
    );
    click(cx, at);
    assert_eq!(said(&workspace, cx)[1], ("gone".to_owned(), true));
}

/// An address that leads to another room is pointed at by the selection:
/// what is said aloud names none.
#[gpui::test]
fn a_taken_address_is_selected(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = open(cx);
    open_manage(&workspace, cx, 100);
    deliver(&workspace, cx, with_addresses(100));
    add(&workspace, cx, "taken");
    add(&workspace, cx, "green");
    press(cx, "secondary-s");
    let view = managed(&workspace, cx);
    assert_eq!((view.problems, view.changes), (1, 2));
    assert_eq!(view.selected, view.first("address.") + 1);
    assert!(hear(&heard, |h| h.edited.is_empty()));
    let problem = super::said(&workspace, cx);
    assert!(!problem.contains("taken"), "{problem}");
}

/// Of very many addresses only some are lines; a changed one always is, also
/// while another is looked for, and one that could not be read says so.
#[gpui::test]
fn a_changed_address_stays_in_sight(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = open(cx);
    open_manage(&workspace, cx, 100);
    let mut admin = with_addresses(100);
    let held = admin.addresses.as_mut().expect("the test's addresses");
    held.all.extend((0..90).map(|at| Address {
        text: format!("#many{at}:home.example.org"),
        own: true,
        here: true,
        main: false,
        listed: false,
    }));
    deliver(&workspace, cx, admin);
    assert_eq!(said(&workspace, cx).len(), 60);
    let field = managed(&workspace, cx).at("new_address");
    select(cx, field);
    press(cx, "enter");
    cx.simulate_input("many77");
    cx.run_until_parked();
    press(cx, "escape");
    assert_eq!(said(&workspace, cx).len(), 1);
    let first = managed(&workspace, cx).first("address.");
    select(cx, first);
    press(cx, "x");
    select(cx, field);
    press(cx, "enter secondary-a backspace escape");
    let all = said(&workspace, cx);
    assert_eq!((all.len(), all[0].clone()), (60, ("gone".to_owned(), true)));
}

/// Addresses that could not be read are said to be so, and none is added.
#[gpui::test]
fn unread_addresses_are_not_added_to(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = open(cx);
    cx.dispatch_action(manage::Open);
    cx.run_until_parked();
    let mut admin = with_addresses(100);
    admin.addresses = Err(Failure::Unreadable);
    deliver(&workspace, cx, admin);
    assert_eq!(said(&workspace, cx), []);
    let at = managed(&workspace, cx).at("new_address");
    select(cx, at);
    press(cx, "enter");
    // The keys are still the lines'.
    press(cx, "j");
    assert_eq!(managed(&workspace, cx).selected, at + 1);
    cx.dispatch_action(manage::AddAddress);
    cx.run_until_parked();
    assert_eq!(managed(&workspace, cx).changes, 0);
}

/// Who may not change the addresses reads them.
#[gpui::test]
fn addresses_are_read_without_the_power(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = open(cx);
    open_manage(&workspace, cx, 0);
    deliver(&workspace, cx, with_addresses(0));
    let view = managed(&workspace, cx);
    assert!(view.lines.iter().all(|line| line.line != "new_address"));
    assert_eq!(said(&workspace, cx).len(), 3);
    select(cx, view.first("address."));
    press(cx, "x");
    assert_eq!(managed(&workspace, cx).changes, 0);
}
