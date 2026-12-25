// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of `tabs.keep_previews = "when-asked"` (D960): nothing that
//! is done in a preview makes it a tab, and nothing written there is lost
//! by that. Without the setting the rules of D99 hold, which
//! `open_by_mouse_tests.rs` and `mouse_alone_tests.rs` test. An edit and a
//! room's settings that are left unfinished are tested where they are
//! (`view_tests/message_edit.rs`, `view_tests/moderation.rs`).

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::layout::{Dest, Region};
use kyubi_matrix::account::actor::AccountEvent;
use kyubi_matrix::account::crypto::{FlowKey, RecoveryKey, VerificationStep};
use kyubi_matrix::account::rows::RoomKey;

use super::context_menu_tests::{pick, right_click};
use super::drag_tests::{open, press, reading, rooms, run};
use super::mouse_alone_tests::verify;
use super::open_by_mouse_tests::{BACK, centre, click_room, room, side_button, tab_bar};
use super::stage_tests::Config;
use super::{PanelKind, Workspace};
use crate::actions;
use crate::settings::SettingsGlobal;
use crate::views::ViewKind;

/// Has previews become tabs only when that is asked for.
pub(super) fn only_when_asked(cx: &mut TestAppContext) {
    let text = r#"{ "tabs": { "keep_previews": "when-asked" } }"#;
    let settings = Config::new(&[("default", text)]).load();
    cx.update(|cx| cx.set_global(SettingsGlobal(settings)));
}

fn write(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
    cx.run_until_parked();
}

/// What the focused room's composer holds.
fn draft(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel().raw();
        let composer = ws.composers.get(&panel).expect("a room has the focus");
        composer.read(cx).value().to_string()
    })
}

/// Rooms that are written in take each other's place, with no tab bar, and
/// each has its draft again when it comes back: by a click and by the
/// mouse's back button.
#[gpui::test]
fn writing_makes_no_tab_and_the_drafts_come_back(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let (workspace, cx) = rooms(cx);
    for (at, text) in [(0, "one"), (1, "two"), (2, "three")] {
        click_room(cx, at);
        write(cx, text);
        assert_eq!(centre(&workspace, cx).0.len(), 1);
        assert!(!tab_bar(cx));
    }
    assert_eq!(open(&workspace, cx), [(3, true)]);
    side_button(cx, BACK);
    assert_eq!(open(&workspace, cx), [(2, true)]);
    assert_eq!(draft(&workspace, cx), "two");
    click_room(cx, 0);
    assert_eq!(draft(&workspace, cx), "one");
    write(cx, "!");
    press(cx, "enter");
    assert_eq!(open(&workspace, cx), [(1, true)], "nor does sending");
}

/// A double click, the menu, the key and a split each still make a tab,
/// and the next room stands beside it.
#[gpui::test]
fn asking_makes_a_tab(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let (workspace, cx) = rooms(cx);
    click_room(cx, 0);
    write(cx, "one");
    run(cx, actions::panel::KeepOpen { panel: None });
    assert_eq!(open(&workspace, cx), [(1, false)]);
    click_room(cx, 1);
    assert_eq!(open(&workspace, cx), [(1, false), (2, true)]);
    let at = room(cx, 1).bounds.center();
    right_click(cx, at);
    pick(cx, "open_tab");
    assert_eq!(open(&workspace, cx), [(1, false), (2, false)]);
    let at = room(cx, 2).bounds.center();
    right_click(cx, at);
    pick(cx, "open_right");
    assert!(open(&workspace, cx).contains(&(3, false)));
    assert_eq!(centre(&workspace, cx).1, 2, "a split of its own");
}

/// What goes to a room without asking for a tab, such as a link or a
/// notification, shows it in the one place; a room that is a preview stays
/// one, and a tab is gone to.
#[gpui::test]
fn a_room_gone_to_takes_the_one_place(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let (workspace, cx) = rooms(cx);
    let go = |cx: &mut VisualTestContext, room| {
        workspace.update_in(cx, |ws, window, cx| {
            ws.show_room(0, RoomKey(room), window, cx);
        });
        cx.run_until_parked();
        reading(&workspace, cx)
    };
    click_room(cx, 0);
    assert_eq!(go(cx, 2), Some(2));
    assert_eq!(open(&workspace, cx), [(2, true)]);
    assert_eq!(go(cx, 2), Some(2));
    assert_eq!(open(&workspace, cx), [(2, true)]);
    run(cx, actions::panel::KeepOpen { panel: None });
    assert_eq!(go(cx, 3), Some(3));
    assert_eq!(go(cx, 2), Some(2));
    assert_eq!(open(&workspace, cx), [(2, false), (3, true)]);
}

/// A list of rooms, such as a search or the inbox, has no preview of its
/// own beside the navigator's then: a room it leads to takes the one place.
#[gpui::test]
fn another_list_leads_to_the_same_place(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let (workspace, cx) = rooms(cx);
    click_room(cx, 0);
    workspace.update_in(cx, |ws, window, cx| ws.open_search(false, window, cx));
    cx.run_until_parked();
    for (place, go) in [(2, true), (3, false)] {
        workspace.update_in(cx, |ws, window, cx| {
            let panels = ws.layout.panels();
            let search = panels
                .into_iter()
                .find(|p| matches!(ws.panel_kind(*p), PanelKind::Search(..)))
                .expect("the search is open");
            ws.activate_panel(search.raw(), window, cx);
            assert_eq!(ws.layout.focused_panel(), search);
            if go {
                ws.show_room(0, RoomKey(place), window, cx);
            } else {
                ws.preview_room(0, RoomKey(place), true, window, cx);
            }
        });
        cx.run_until_parked();
        assert_eq!(open(&workspace, cx), [(place, true)]);
    }
}

/// A list in the centre is where the preview is drawn: a look at a room
/// from there leaves the focus, and so the keys and what is marked as read,
/// with the navigator. One in a dock keeps it.
#[gpui::test]
fn a_look_from_a_list_leaves_the_room_unfocused(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let (workspace, cx) = rooms(cx);
    let look = |cx: &mut VisualTestContext, place| {
        workspace.update_in(cx, |ws, window, cx| {
            ws.preview_room(0, RoomKey(place), false, window, cx);
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            ws.panel_kind(ws.layout.focused_panel())
        })
    };
    click_room(cx, 0);
    run(cx, crate::notify::actions::OpenInbox);
    let inbox = look(cx, 2);
    assert!(
        matches!(inbox, PanelKind::View(ViewKind::Notifications)),
        "{inbox:?}"
    );
    assert_eq!(open(&workspace, cx), [(2, true)]);
    workspace.update_in(cx, |ws, window, cx| {
        let inbox = ws.layout.focused_panel();
        let to = Dest::Region(Region::Centre);
        ws.edited(window, cx, |l| l.move_panel(inbox, to));
        ws.activate_panel(inbox.raw(), window, cx);
    });
    cx.run_until_parked();
    let list = look(cx, 3);
    assert!(
        matches!(list, PanelKind::View(ViewKind::Navigator)),
        "{list:?}"
    );
    assert_eq!(open(&workspace, cx), [(3, true)]);
}

/// Without the setting, a room gone to is a tab, as before.
#[gpui::test]
fn a_room_gone_to_is_a_tab_by_default(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    click_room(cx, 0);
    workspace.update_in(cx, |ws, window, cx| {
        ws.show_room(0, RoomKey(2), window, cx);
    });
    cx.run_until_parked();
    assert!(open(&workspace, cx).contains(&(2, false)));
}

/// A recovery key that is shown outlives a click on a room without a tab of
/// its own: the panel opened next shows it again, until the user closes the
/// panel.
#[gpui::test]
fn a_recovery_key_waits_for_the_next_panel(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let (workspace, cx) = rooms(cx);
    verify(cx);
    workspace.update(cx, |ws, cx| {
        let key = RecoveryKey::from_text("EsTbFakeRecoveryKeyText".to_owned());
        ws.verification_event(0, AccountEvent::NewRecoveryKey(key), cx);
    });
    cx.run_until_parked();
    let shown = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).verification_key_context(0))
            == "Verification key_shown"
    };
    for at in [0, 1] {
        click_room(cx, at);
        assert_eq!(centre(&workspace, cx).0.len(), 1, "no tab was made");
        let said = cx.update(|_, cx| workspace.read(cx).notice.is_some());
        assert!(said, "the notice says where the key is");
        workspace.update(cx, |ws, _| ws.verification_again(0));
        verify(cx);
        assert_eq!(centre(&workspace, cx).0, [PanelKind::Verification(0)]);
        assert!(shown(cx));
    }
    run(cx, actions::Close);
    assert!(!shown(cx), "a close drops it, as before");
}

/// A request to verify that arrives makes no tab behind the room: the
/// notice says it, and the panel has it when it is opened.
#[gpui::test]
fn a_request_arrives_without_a_tab(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let (workspace, cx) = rooms(cx);
    click_room(cx, 0);
    workspace.update(cx, |ws, cx| {
        let step = VerificationStep::Requested { own_user: true };
        let flow = FlowKey(3);
        ws.verification_event(0, AccountEvent::Verification { flow, step }, cx);
    });
    cx.run_until_parked();
    assert_eq!(centre(&workspace, cx).0.len(), 1);
    assert!(cx.update(|_, cx| workspace.read(cx).notice.is_some()));
}
