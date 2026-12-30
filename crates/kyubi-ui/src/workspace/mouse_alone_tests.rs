// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of what the mouse alone could not reach before (D200, D810,
//! D811): the menu of Kyubi as a whole, the buttons that empty a filter,
//! an account's verification in the one place clicks lead to, splits of
//! equal size, and marking everybody. The keyboard only types text here.

use gpui::{
    Entity, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, TestAppContext, VisualTestContext,
};
use kyubi_core::layout::Region;
use kyubi_matrix::account::actor::AccountEvent;
use kyubi_matrix::account::crypto::{
    DeviceStatus, FlowKey, RecoveryKey, RecoveryStatus, VerificationStep,
};
use kyubi_matrix::account::rows::UserKey;

use super::context_menu_tests::{bounds, click, drawn, entries, pick, right_click, split};
use super::drag_tests::{open, rooms, run, two_and_one};
use super::open_by_mouse_tests::{centre, click_room, side_button, tab_bar};
use super::stage_tests::{Config, show, staged};
use super::view_tests::members_two;
use super::{PanelKind, Workspace};
use crate::a11y::Pressables;
use crate::actions;
use crate::views::ViewKind;

/// Clicks the control whose ID starts and ends as given.
fn press(cx: &mut VisualTestContext, start: &str, end: &str) {
    let at = drawn(cx, start, end);
    click(cx, at);
}

/// Whether the last frame drew a control whose ID ends as given.
fn has(cx: &mut VisualTestContext, end: &str) -> bool {
    cx.update(|window, cx| {
        Pressables::drawn(window, cx)
            .iter()
            .any(|d| d.id.ends_with(end))
    })
}

fn write(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
    cx.run_until_parked();
}

fn focused(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> PanelKind {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_kind(ws.layout.focused_panel())
    })
}

/// Opens the menu of Kyubi as a whole and chooses `entry` in it.
pub(super) fn choose(cx: &mut VisualTestContext, entry: &str) {
    press(cx, "kyubi.bar.menu", "");
    pick(cx, entry);
}

/// The mark in the window bar opens a menu of what is of no one room, and
/// its entries do what they say. It lists nothing that would do nothing.
#[gpui::test]
fn the_mark_opens_the_menu_of_kyubi_as_a_whole(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    press(cx, "kyubi.bar.menu", "");
    let all = entries(&workspace, cx);
    assert_eq!(
        all,
        [
            "search",
            "new_tab",
            "reopen",
            "quiet",
            "zoom_in",
            "zoom_out",
            "layouts",
            "reset_layout",
            "inbox",
            "accounts",
            "settings",
            "log",
            "quit"
        ],
        "no zoom to reset, and the status bar is shown"
    );
    pick(cx, "search");
    assert_eq!(focused(&workspace, cx), PanelKind::Search(0, None));

    choose(cx, "new_tab");
    assert_eq!(focused(&workspace, cx), PanelKind::View(ViewKind::NewTab));
    choose(cx, "log");
    assert_eq!(focused(&workspace, cx), PanelKind::View(ViewKind::Log));
}

/// A right click on the mark opens the same menu.
#[gpui::test]
fn the_mark_has_its_menu_under_the_right_button_too(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let at = drawn(cx, "kyubi.bar.menu", "");
    right_click(cx, at);
    assert!(entries(&workspace, cx).contains(&"quit"));
}

/// A tab closed by mistake comes back from the same menu.
#[gpui::test]
fn a_closed_tab_comes_back_by_mouse(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    click_room(cx, 1);
    press(cx, "kyubi.panel.timeline.", ".close");
    assert_eq!(open(&workspace, cx), []);
    choose(cx, "reopen");
    assert_eq!(open(&workspace, cx).first().map(|r| r.0), Some(2));
}

/// The navigator's filter is emptied by the button in it and, where no room
/// matches, by the one under what the list says.
#[gpui::test]
fn the_navigators_filter_is_emptied_by_mouse(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let listed =
        |cx: &mut VisualTestContext| cx.update(|_, cx| workspace.read(cx).nav_rows().len());
    assert_eq!(listed(cx), 3);
    assert!(!has(cx, ".filter.clear"), "nothing to clear");
    for button in [".filter.clear", ".show_all"] {
        press(cx, "kyubi.panel.navigator.", ".filter");
        write(cx, "nowhere");
        assert_eq!(listed(cx), 0);
        press(cx, "kyubi.panel.navigator.", button);
        assert_eq!(listed(cx), 3, "{button}");
        assert!(!has(cx, button));
    }
}

/// So are the filters of the members and of a new tab, and the message
/// search; the settings' and the log's have their tests beside the others of
/// those views.
#[gpui::test]
fn every_panels_filter_is_emptied_by_mouse(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    click_room(cx, 0);
    run(cx, super::members::actions::OpenMembers);
    workspace.update(cx, |ws, cx| ws.members_event(0, members_two(), cx));
    cx.run_until_parked();
    empties(cx, "members", ".filter", true);
    choose(cx, "new_tab");
    empties(cx, "new_tab", ".filter", true);
    choose(cx, "search");
    empties(cx, "search", ".field", false);
}

/// Types what matches nothing into the field `field` of the open `view`,
/// and empties it by the button in the field, and by the one where nothing
/// matches if it `has_second`.
pub(super) fn empties(cx: &mut VisualTestContext, view: &str, field: &str, has_second: bool) {
    let panel = format!("kyubi.panel.{view}.");
    let clear = format!("{field}.clear");
    let buttons = [clear.as_str(), ".show_all"];
    for button in &buttons[..if has_second { 2 } else { 1 }] {
        assert!(!has(cx, &clear), "{view} has nothing to clear");
        if view != "new_tab" {
            press(cx, &panel, field);
        }
        write(cx, "qqqq");
        assert_eq!(has(cx, ".show_all"), has_second, "{view}");
        press(cx, &panel, button);
        assert!(!has(cx, &clear), "{view} is empty after {button}");
        assert!(!has(cx, ".show_all"), "{view} lists again");
    }
}

/// Opens account 1's verification from its row in the account manager.
pub(super) fn verify(cx: &mut VisualTestContext) {
    choose(cx, "accounts");
    let row = drawn(cx, "kyubi.panel.account_manager.", ".entry.1");
    right_click(cx, row);
    pick(cx, "verify");
}

/// Verification opened from the accounts takes their place, with no split
/// and no tab bar; while nothing is done there the next click takes its
/// place in turn, and back leads to the room before.
#[gpui::test]
fn verification_opens_where_clicks_lead(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    click_room(cx, 0);
    verify(cx);
    assert_eq!(
        centre(&workspace, cx),
        (vec![PanelKind::Verification(0)], 1)
    );
    assert!(!tab_bar(cx));
    click_room(cx, 1);
    assert_eq!(open(&workspace, cx), [(2, true)]);
    side_button(cx, super::open_by_mouse_tests::BACK);
    assert_eq!(open(&workspace, cx), [(1, true)]);
    assert!(!tab_bar(cx));
}

/// Once something is done in it, or asked of it, a click elsewhere leaves
/// it open.
#[gpui::test]
fn a_click_elsewhere_does_not_end_a_verification_unseen(cx: &mut TestAppContext) {
    let kept = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext| {
        click_room(cx, 1);
        assert_eq!(open(workspace, cx), [(2, true)]);
        let (kinds, groups) = centre(workspace, cx);
        assert_eq!(groups, 1);
        assert!(kinds.contains(&PanelKind::Verification(0)), "{kinds:?}");
    };
    // The user opened the field for the recovery key.
    let (workspace, cx) = rooms(cx);
    workspace.update(cx, |ws, cx| {
        let event = AccountEvent::Device(DeviceStatus::Unverified);
        ws.verification_event(0, event, cx);
    });
    verify(cx);
    press(cx, "kyubi.panel.verification.", ".enter_recovery_key");
    kept(&workspace, cx);
    let still = cx.update(|_, cx| workspace.read(cx).recovery_entry(0).is_some());
    assert!(still, "the field is still open");
}

/// Opens room 1 with a click, and checks that the verification of the
/// account is still open beside it.
fn outlives_a_click(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    click_room(cx, 1);
    assert_eq!(open(workspace, cx), [(2, true)]);
    let kinds = centre(workspace, cx).0;
    assert!(kinds.contains(&PanelKind::Verification(0)), "{kinds:?}");
}

/// Tells the workspace that its first account's device is not verified.
fn unverified(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    workspace.update(cx, |ws, cx| {
        let event = AccountEvent::Device(DeviceStatus::Unverified);
        ws.verification_event(0, event, cx);
    });
}

/// Asking the account's other devices keeps the verification open.
#[gpui::test]
fn a_click_elsewhere_does_not_end_asking_the_other_devices(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    unverified(&workspace, cx);
    verify(cx);
    press(cx, "kyubi.panel.verification.", ".verify_device");
    outlives_a_click(&workspace, cx);
}

/// The question before a reset of the identity keeps it open.
#[gpui::test]
fn a_click_elsewhere_does_not_drop_the_resets_question(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    unverified(&workspace, cx);
    verify(cx);
    press(cx, "kyubi.panel.verification.", ".reset_identity");
    assert!(has(cx, ".confirm_question"));
    outlives_a_click(&workspace, cx);
}

/// Setting up recovery keeps it open.
#[gpui::test]
fn a_click_elsewhere_does_not_end_setting_up_recovery(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    workspace.update(cx, |ws, cx| {
        for event in [
            AccountEvent::Device(DeviceStatus::Verified),
            AccountEvent::Recovery(RecoveryStatus::Disabled),
        ] {
            ws.verification_event(0, event, cx);
        }
    });
    verify(cx);
    press(cx, "kyubi.panel.verification.", ".set_up_recovery");
    outlives_a_click(&workspace, cx);
}

/// Asking another person to verify, from outside the panel, keeps the panel
/// it opens, before the account has answered with the verification.
#[gpui::test]
fn a_click_elsewhere_does_not_end_asking_a_person(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.ask_to_verify(0, UserKey(42), None, window, cx);
    });
    cx.run_until_parked();
    outlives_a_click(&workspace, cx);
}

/// A verification that still runs when the panel is closed and opened again
/// keeps it too; one that is over does not.
#[gpui::test]
fn a_running_verification_keeps_the_panel_opened_on_it(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let reopened = |cx: &mut VisualTestContext, step, room| {
        workspace.update(cx, |ws, cx| {
            let flow = FlowKey(3);
            ws.verification_event(0, AccountEvent::Verification { flow, step }, cx);
        });
        cx.run_until_parked();
        verify(cx);
        run(cx, actions::Close);
        verify(cx);
        click_room(cx, room);
        let kinds = centre(&workspace, cx).0;
        kinds.contains(&PanelKind::Verification(0))
    };
    assert!(reopened(cx, VerificationStep::Ready, 1), "it still runs");
    let over = VerificationStep::Cancelled { by_us: false };
    assert!(!reopened(cx, over, 0), "it is over");
}

/// A request that arrives while the panel is a preview keeps it.
#[gpui::test]
fn a_request_keeps_the_verification_it_arrives_in(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    verify(cx);
    workspace.update(cx, |ws, cx| {
        let event = AccountEvent::Verification {
            flow: FlowKey(3),
            step: VerificationStep::Requested { own_user: true },
        };
        ws.verification_event(0, event, cx);
    });
    cx.run_until_parked();
    click_room(cx, 1);
    assert!(
        centre(&workspace, cx)
            .0
            .contains(&PanelKind::Verification(0))
    );
}

/// A recovery key that came while no panel was open is shown by the one
/// opened next, once: a click elsewhere must not drop it.
#[gpui::test]
fn a_click_elsewhere_does_not_drop_a_recovery_key(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    workspace.update(cx, |ws, cx| {
        let key = RecoveryKey::from_text("EsTbFakeRecoveryKeyText".to_owned());
        ws.verification_event(0, AccountEvent::NewRecoveryKey(key), cx);
    });
    cx.run_until_parked();
    verify(cx);
    let shown = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).verification_key_context(0))
    };
    assert_eq!(shown(cx), "Verification key_shown");
    click_room(cx, 1);
    assert_eq!(shown(cx), "Verification key_shown");
    assert!(
        centre(&workspace, cx)
            .0
            .contains(&PanelKind::Verification(0))
    );
}

/// A double click on a divider gives both sides the same size, whichever
/// region has the focus.
#[gpui::test]
fn a_double_click_on_a_divider_evens_the_split(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    let (name, even) = split(&workspace, cx);
    let handle = format!("divider-handle-{name}-0");
    let at = bounds(cx, &handle).center();
    super::context_menu_tests::drag(cx, at, at + gpui::point(gpui::px(120.), gpui::px(0.)));
    assert_ne!(split(&workspace, cx).1, even);
    run(cx, actions::OpenNavigator);
    let region = cx.update(|_, cx| {
        let layout = &workspace.read(cx).layout;
        layout.region_of(layout.focus())
    });
    assert_ne!(region, Some(Region::Centre));
    let position = bounds(cx, &handle).center();
    for click_count in [1, 2] {
        cx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers: Modifiers::default(),
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position,
            modifiers: Modifiers::default(),
            click_count,
        });
    }
    cx.run_until_parked();
    assert_eq!(split(&workspace, cx).1, even);
}

/// With no profile connected the mark is a picture, not a button: nothing
/// there would carry its menu's actions out.
#[gpui::test]
fn the_mark_is_a_button_only_beside_a_profile(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}"), ("home", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    assert!(!has(cx, "kyubi.bar.menu"));
    let _work = show(&stage, cx, "work");
    assert!(has(cx, "kyubi.bar.menu"));
}
