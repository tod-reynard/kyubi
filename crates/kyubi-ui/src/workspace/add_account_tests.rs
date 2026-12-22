// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the form for a new account (`add_account.rs`) in a window
//! with no account: opening the account manager opens it, its keys move
//! between its fields and submit it, an empty field or an incomplete
//! username sends nothing, the field for the server's address comes on
//! demand and after a try that found no server, the password leaves its field whatever comes of the login, a failure is told
//! in the form with the rest kept, and nothing typed reaches the snapshot.

use gpui::{Entity, Focusable as _, TestAppContext, VisualTestContext};
use kyubi_core::layout::Region;
use kyubi_matrix::account::manager::AddFailure;
use kyubi_settings::groups::KeymapPreset;

use super::add_account::{AddSnap, actions as add};
use super::{PanelKind, Workspace};
use crate::actions;
use crate::snapshot::ModelSnap;
use crate::views::ViewKind;

/// What the tests type as username and password: synthetic.
const TYPED: [&str; 2] = ["@someone:hs.invalid", "not-a-password"];

/// A window with no account and the vim-like preset.
fn workspace(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::keymap::bind_preset(cx, KeymapPreset::VimLike);
    });
    let (workspace, cx) = cx.add_window_view(Workspace::new);
    super::contract_tests::hold(&workspace, cx);
    cx.run_until_parked();
    (workspace, cx)
}

/// The focused panel's number, and what it shows.
fn focused(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> (u64, PanelKind) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel();
        (panel.raw(), ws.panel_kind(panel))
    })
}

/// The focused panel's form, as its snapshot has it.
fn form(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<AddSnap> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::AccountManager(manager)) => manager.add,
            _ => None,
        }
    })
}

/// Which field of the focused panel's form has focus.
fn field_focused(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<usize> {
    cx.update(|window, cx| {
        let ws = workspace.read(cx);
        ws.add_fields(ws.layout.focused_panel().raw())?
            .iter()
            .position(|f| f.read(cx).focus_handle(cx).is_focused(window))
    })
}

/// Types [`TYPED`] into the form's fields.
fn fill(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    workspace.update_in(cx, |ws, window, cx| {
        let fields = ws
            .add_fields(ws.layout.focused_panel().raw())
            .expect("the form is open");
        for (field, text) in fields.iter().zip(TYPED) {
            field.update(cx, |state, cx| state.set_value(text, window, cx));
        }
    });
    cx.run_until_parked();
}

/// With no account, `space o a` opens the account manager in the centre
/// with its form open and the username field focused, and pressing it
/// again goes back to the form rather than only to the panel.
#[gpui::test]
fn opening_the_account_manager_with_no_account_opens_the_form(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    cx.simulate_keystrokes("space o a");
    cx.run_until_parked();
    let (panel, kind) = focused(&workspace, cx);
    assert_eq!(kind, PanelKind::View(ViewKind::AccountManager));
    assert_eq!(field_focused(&workspace, cx), Some(0));

    cx.dispatch_action(actions::OpenNavigator);
    cx.run_until_parked();
    cx.simulate_keystrokes("space o a");
    cx.run_until_parked();
    assert_eq!(focused(&workspace, cx).0, panel, "the same panel");
    assert_eq!(field_focused(&workspace, cx), Some(0));
}

/// `tab`, `shift-tab` and `enter` move between the fields, `enter` in the
/// password submits, and `escape` closes the form; `a` opens it again.
#[gpui::test]
fn the_forms_keys_move_submit_and_close(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    cx.dispatch_action(add::Add);
    cx.run_until_parked();
    for (key, at) in [("tab", 1), ("shift-tab", 0), ("enter", 1)] {
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        assert_eq!(field_focused(&workspace, cx), Some(at), "{key}");
    }
    // Every field is empty: the form says so and nothing is sent.
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let snap = form(&workspace, cx).expect("the form stays open");
    assert_eq!(snap.problem, Some("empty"));
    assert!(!snap.sending);

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(form(&workspace, cx), None);
    cx.simulate_keystrokes("a");
    cx.run_until_parked();
    assert_eq!(field_focused(&workspace, cx), Some(0));
}

/// The snapshot tells lengths and never text, and the password leaves its
/// field as the form is submitted, while the rest stays for another try.
/// This window has no account manager behind it, so the login is refused.
#[gpui::test]
fn a_submitted_password_leaves_the_field(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    cx.dispatch_action(add::Add);
    cx.run_until_parked();
    fill(&workspace, cx);
    let before = form(&workspace, cx).expect("the form is open");
    assert_eq!(before.user_chars, TYPED[0].len());
    assert_eq!(before.homeserver_chars, None, "its field is hidden");
    assert!(before.password);
    let all = cx.update(|_, cx| format!("{:?}", workspace.read(cx).snapshot(cx)));
    for text in TYPED {
        assert!(!all.contains(text), "the snapshot holds typed text");
    }

    cx.dispatch_action(add::Submit);
    cx.run_until_parked();
    let after = form(&workspace, cx).expect("the form stays open");
    assert!(!after.password, "the password is gone");
    assert!(!after.sending, "no login runs");
    assert_eq!(after.user_chars, before.user_chars);
}

/// A failed login is told in the form that asked, which can then be sent
/// again or closed.
#[gpui::test]
fn a_failed_login_is_told_in_the_form(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    cx.dispatch_action(add::Add);
    cx.run_until_parked();
    fill(&workspace, cx);
    let (panel, _) = focused(&workspace, cx);
    let sent = workspace.update(cx, |ws, _| ws.add_sent(panel).expect("the form is open"));
    // While the login is out the form is neither closed nor sent again.
    for action in [
        Box::new(add::Cancel) as Box<dyn gpui::Action>,
        Box::new(add::Submit),
    ] {
        cx.update(|window, cx| window.dispatch_action(action, cx));
        cx.run_until_parked();
        let snap = form(&workspace, cx).expect("the form stays open");
        assert!(snap.sending && snap.password, "{snap:?}");
    }
    workspace.update_in(cx, |ws, window, cx| {
        ws.account_not_added(sent, AddFailure::Credentials, window, cx);
        cx.notify();
    });
    cx.run_until_parked();
    let snap = form(&workspace, cx).expect("the form stays open");
    assert_eq!(snap.problem, Some("credentials"));
    assert!(!snap.sending);
    assert_eq!(snap.user_chars, TYPED[0].len());
    cx.dispatch_action(add::Cancel);
    cx.run_until_parked();
    assert_eq!(form(&workspace, cx), None);
}

/// A login's outcome reaches the form that sent it and no later one, though
/// that one stands in a panel of the same number, as after a layout change.
#[gpui::test]
fn an_outcome_does_not_reach_a_later_form(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    cx.dispatch_action(add::Add);
    cx.run_until_parked();
    let (panel, _) = focused(&workspace, cx);
    let old = workspace.update(cx, |ws, _| {
        let sent = ws.add_sent(panel).expect("the form is open");
        ws.keep_add_forms(&[]);
        sent
    });
    cx.dispatch_action(add::Add);
    cx.run_until_parked();
    assert_eq!(focused(&workspace, cx).0, panel, "the same panel");
    fill(&workspace, cx);
    let later = workspace.update(cx, |ws, _| ws.add_sent(panel).expect("the form is open"));
    assert_ne!(old, later);
    workspace.update_in(cx, |ws, window, cx| {
        ws.account_not_added(old, AddFailure::NoServer, window, cx);
    });
    let snap = form(&workspace, cx).expect("the form is open");
    assert!(snap.sending, "its own login is still out");
    assert_eq!((snap.problem, snap.homeserver_chars), (None, None));
    workspace.update_in(cx, |ws, window, cx| ws.account_added(old, 0, window, cx));
    let snap = form(&workspace, cx).expect("the later form stays open");
    assert_eq!(snap.user_chars, TYPED[0].len());
}

/// A username that is no whole user ID is refused before anything is sent,
/// and the password stays for another try.
#[gpui::test]
fn the_username_must_be_a_whole_user_id(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    cx.dispatch_action(add::Add);
    cx.run_until_parked();
    fill(&workspace, cx);
    for user in ["someone", "@someone", "someone:hs.invalid", "@some one:"] {
        workspace.update_in(cx, |ws, window, cx| {
            let fields = ws
                .add_fields(ws.layout.focused_panel().raw())
                .expect("the form is open");
            let field = fields.first().expect("the username");
            field.update(cx, |state, cx| state.set_value(user, window, cx));
        });
        cx.dispatch_action(add::Submit);
        cx.run_until_parked();
        let snap = form(&workspace, cx).expect("the form stays open");
        assert_eq!(snap.problem, Some("username"), "{user}");
        assert!(snap.password && !snap.sending, "{user}: {snap:?}");
    }
}

/// The field for the server's address is shown by its key, between the
/// other two and focused, hidden by the same key, and shown without taking
/// focus when a login found no server.
#[gpui::test]
fn the_address_field_comes_on_demand(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    cx.dispatch_action(add::Add);
    cx.run_until_parked();
    cx.simulate_keystrokes("alt-h");
    cx.run_until_parked();
    assert_eq!(field_focused(&workspace, cx), Some(1));
    let snap = form(&workspace, cx).expect("the form is open");
    assert_eq!(snap.homeserver_chars, Some(0));
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert_eq!(field_focused(&workspace, cx), Some(2), "the password");
    cx.simulate_keystrokes("alt-h");
    cx.run_until_parked();
    assert_eq!(field_focused(&workspace, cx), Some(0), "the username");
    let snap = form(&workspace, cx).expect("the form is open");
    assert_eq!(snap.homeserver_chars, None);

    fill(&workspace, cx);
    let (panel, _) = focused(&workspace, cx);
    let sent = workspace.update(cx, |ws, _| ws.add_sent(panel).expect("the form is open"));
    workspace.update_in(cx, |ws, window, cx| {
        ws.account_not_added(sent, AddFailure::NoServer, window, cx);
        cx.notify();
    });
    cx.run_until_parked();
    let snap = form(&workspace, cx).expect("the form stays open");
    assert_eq!(snap.problem, Some("no_server"));
    assert_eq!(snap.homeserver_chars, Some(0));
    assert_eq!(field_focused(&workspace, cx), Some(0), "focus stays");
}

/// The navigator's sidebar is not split, zoomed, moved or shared, with no
/// account as with one, and closing it hides the dock that holds it; it is
/// the same panel when it is opened again (D94).
#[gpui::test]
fn the_navigator_stays_alone_in_its_dock(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    let (navigator, kind) = focused(&workspace, cx);
    assert_eq!(kind, PanelKind::View(ViewKind::Navigator));
    let panels =
        |cx: &mut VisualTestContext| cx.update(|_, cx| workspace.read(cx).layout.panels().len());
    let status = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            workspace
                .read(cx)
                .status
                .as_ref()
                .map(super::status::StatusLine::text)
        })
    };
    let region_of = |panel: u64, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let layout = &workspace.read(cx).layout;
            let panel = layout.panels().into_iter().find(|p| p.raw() == panel)?;
            layout.region_of(layout.group_of(panel)?)
        })
    };
    let count = panels(cx);

    for keys in [
        "ctrl-w v",
        "ctrl-w s",
        "ctrl-w shift-v",
        "ctrl-w o",
        "space m l",
    ] {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
        assert_eq!(panels(cx), count, "{keys}");
        assert_eq!(region_of(navigator, cx), Some(Region::Left), "{keys}");
        assert!(
            status(cx).is_some_and(|s| s.starts_with("Refused")),
            "{keys} is refused"
        );
    }
    assert!(cx.update(|_, cx| workspace.read(cx).layout.zoomed().is_none()));

    // Another panel does not move in. The log opens in the bottom dock
    // (D108) and stays there.
    cx.dispatch_action(actions::OpenLog);
    cx.run_until_parked();
    let (log, _) = focused(&workspace, cx);
    assert_eq!(region_of(log, cx), Some(Region::Bottom));
    cx.dispatch_action(actions::MoveToRegion {
        region: actions::RegionArg::Left,
    });
    cx.run_until_parked();
    assert_eq!(region_of(log, cx), Some(Region::Bottom));

    // The close key leaves it (D160), and closing it by name hides it.
    cx.dispatch_action(actions::OpenNavigator);
    cx.run_until_parked();
    cx.simulate_keystrokes("ctrl-w q");
    cx.run_until_parked();
    assert_eq!(focused(&workspace, cx).0, navigator, "it is not closed");
    cx.dispatch_action(actions::panel::Close { panel: navigator });
    cx.run_until_parked();
    let hidden = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).layout.dock_visibility(Region::Left))
            == kyubi_core::layout::Visibility::Hidden
    };
    assert!(hidden(cx));
    assert_ne!(focused(&workspace, cx).0, navigator, "focus left it");
    cx.dispatch_action(actions::OpenNavigator);
    cx.run_until_parked();
    assert!(!hidden(cx));
    assert_eq!(focused(&workspace, cx).0, navigator, "the same panel");
}

/// Hint mode labels the navigator's group to focus it, and not as the
/// target of a link (D94).
#[gpui::test]
fn the_navigators_group_is_no_link_target(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    let labelled = |start: Box<dyn gpui::Action>, cx: &mut VisualTestContext| {
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.update(|window, cx| window.dispatch_action(start, cx));
        cx.run_until_parked();
        cx.update(|_, cx| {
            let targets = workspace.read(cx).hints.snap();
            targets.into_iter().map(|h| h.target).collect::<Vec<_>>()
        })
    };
    let sidebar = cx.update(|_, cx| {
        let group = workspace
            .read(cx)
            .layout
            .sidebar(ViewKind::Navigator.key())
            .expect("the window starts with the sidebar");
        format!("kyubi.group.{}", super::node_name(group))
    });

    let all = labelled(Box::new(super::hint_actions::Start), cx);
    assert!(all.contains(&sidebar), "{all:?}");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    let targets = labelled(Box::new(super::hint_actions::SetTarget), cx);
    assert_ne!(targets, Vec::<String>::new());
    assert!(!targets.contains(&sidebar), "{targets:?}");
}

/// A dialog's button is a target of hint mode, started from the form's
/// field with `secondary-j`, and its label does what a click does: the
/// form's `Cancel` closes it (D122).
#[gpui::test]
fn a_forms_button_is_pressed_by_its_hint(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    cx.dispatch_action(add::Add);
    cx.run_until_parked();
    assert!(form(&workspace, cx).is_some(), "the form is open");
    assert_eq!(field_focused(&workspace, cx), Some(0));
    let (panel, _) = focused(&workspace, cx);
    let cancel = format!("kyubi.panel.account_manager.{panel}.add.cancel");
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.simulate_keystrokes("secondary-j");
    cx.run_until_parked();
    let labels = cx.update(|_, cx| workspace.read(cx).hints.snap());
    let label = labels.iter().find(|h| h.target == cancel).map_or_else(
        || panic!("{cancel} is labelled: {labels:?}"),
        |h| h.label.clone(),
    );
    let keys: Vec<String> = label.chars().map(String::from).collect();
    cx.simulate_keystrokes(&keys.join(" "));
    cx.run_until_parked();
    assert_eq!(form(&workspace, cx), None, "the form is closed");
}
