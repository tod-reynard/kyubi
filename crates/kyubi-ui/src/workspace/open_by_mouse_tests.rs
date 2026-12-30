// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of opening things and going back with the mouse and typed
//! text alone (D200, D205). Where back leads is the core's, proved there
//! (LT-35); here it is what the presses of the mouse make of it.

use eyeball_im::VectorDiff;
use gpui::{
    AppContext as _, ClickEvent, Entity, Modifiers, MouseButton, MouseClickEvent, MouseDownEvent,
    NavigationDirection, TestAppContext, VisualTestContext, point, px,
};
use kyubi_core::layout::Region;
use kyubi_matrix::account::rows::{RoomKey, RowKey};
use kyubi_settings::groups::KeymapPreset;

use super::account_manager::manager_actions as manager;
use super::context_menu_tests::{click, drawn, pick, right_click};
use super::drag_tests::{groups, open, panel_of, press, reading, rooms, run, two_and_one};
use super::guard_tests::two;
use super::preset_tests::{account_one, workspace_with};
use super::room_picker::RoomPicker;
use super::start::StartStep;
use super::view_tests::message_row;
use super::{PanelKind, Workspace};
use crate::a11y::{Pressables, Pressed};
use crate::accounts::Text;
use crate::actions;
use crate::palette::Listing;
use crate::views::ViewKind;

/// The navigator's room at row `nth`, from 0, as the last frame drew it.
pub(super) fn room(cx: &mut VisualTestContext, nth: usize) -> Pressed {
    cx.update(|window, cx| {
        let drawn = Pressables::drawn(window, cx);
        let mut rooms = drawn.into_iter().filter(|d| d.id.contains(".entry."));
        rooms.nth(nth).expect("the row is drawn")
    })
}

/// Clicks the navigator's room at row `nth`, from 0.
pub(super) fn click_room(cx: &mut VisualTestContext, nth: usize) {
    let at = room(cx, nth).bounds.center();
    click(cx, at);
}

/// Types `text` with nothing pressed first.
fn write(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
    cx.run_until_parked();
}

/// The drafts of the open rooms, in the layout's order of panels.
fn drafts(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<(u64, String)> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.layout
            .panels()
            .into_iter()
            .filter_map(|p| match ws.panel_kind(p) {
                PanelKind::Timeline(_, room) => {
                    let draft = ws.composers.get(&p.raw())?.read(cx).value().to_string();
                    Some((room.0, draft))
                }
                _ => None,
            })
            .collect()
    })
}

/// What the centre's panels show, by kind, and how many groups it has.
pub(super) fn centre(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (Vec<PanelKind>, usize) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let kinds = ws
            .layout
            .panels()
            .into_iter()
            .filter(|p| {
                let group = ws.layout.group_of(*p);
                group.and_then(|g| ws.layout.region_of(g)) == Some(Region::Centre)
            })
            .map(|p| ws.panel_kind(p))
            .collect();
        (kinds, ws.layout.reading_order(Region::Centre).len())
    })
}

/// Whether the last frame drew a pressable tab with some size: a tab bar.
pub(super) fn tab_bar(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| {
        Pressables::drawn(window, cx)
            .iter()
            .any(|d| d.id.starts_with("kyubi.tab."))
    })
}

/// Presses the mouse's back or forward button in the middle of the centre.
pub(super) fn side_button(cx: &mut VisualTestContext, way: NavigationDirection) {
    let size = cx.update(|window, _| window.viewport_size());
    side_button_at(cx, way, 0.6, size.height * 0.5);
}

fn side_button_at(
    cx: &mut VisualTestContext,
    way: NavigationDirection,
    across: f32,
    y: gpui::Pixels,
) {
    let width = cx.update(|window, _| window.viewport_size()).width;
    let at = point(width * across, y);
    let button = MouseButton::Navigate(way);
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_event(MouseDownEvent {
        button,
        position: at,
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    });
    cx.simulate_mouse_up(at, button, Modifiers::default());
    cx.run_until_parked();
}

pub(super) const BACK: NavigationDirection = NavigationDirection::Back;
pub(super) const FORWARD: NavigationDirection = NavigationDirection::Forward;

/// A click on a room is ready to type in, whether the click opened the
/// room, another room is open, or it was open already.
#[gpui::test]
fn text_typed_after_a_click_on_a_room_is_its_draft(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    click_room(cx, 1);
    assert_eq!(open(&workspace, cx), [(2, true)]);
    write(cx, "hello");
    assert_eq!(drafts(&workspace, cx), [(2, "hello".into())]);
    assert_eq!(open(&workspace, cx), [(2, false)], "writing keeps it (D99)");
    click_room(cx, 2);
    write(cx, "do");
    let both = [(2, "hello".into()), (3, "do".into())];
    assert_eq!(drafts(&workspace, cx), both);
    click_room(cx, 1);
    assert_eq!(reading(&workspace, cx), Some(2));
    write(cx, "!");
    let both = [(2, "hello!".into()), (3, "do".into())];
    assert_eq!(drafts(&workspace, cx), both);
}

/// A double click keeps the room as a tab and ends in its composer, and so
/// does a click on a room of *On screen* and *Open* on its menu.
#[gpui::test]
fn the_other_clicks_on_a_room_are_ready_to_type_too(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let at = room(cx, 0).bounds.center();
    for click_count in 1..=2 {
        cx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(gpui::MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count,
        });
        cx.run_until_parked();
    }
    assert_eq!(open(&workspace, cx), [(1, false)]);
    write(cx, "a");
    assert_eq!(drafts(&workspace, cx), [(1, "a".into())]);

    let at = room(cx, 1).bounds.center();
    right_click(cx, at);
    pick(cx, "open");
    assert_eq!(open(&workspace, cx), [(1, false), (2, true)]);
    write(cx, "b");
    assert_eq!(drafts(&workspace, cx), [(1, "a".into()), (2, "b".into())]);

    // *On screen* is there once the centre is split.
    let at = room(cx, 2).bounds.center();
    right_click(cx, at);
    pick(cx, "open_right");
    assert_eq!(reading(&workspace, cx), Some(3));
    let second = panel_of(&workspace, 2, cx).raw();
    let at = drawn(cx, "kyubi.panel.navigator.", &format!(".shown.{second}"));
    click(cx, at);
    write(cx, "c");
    let drafts = drafts(&workspace, cx);
    assert!(drafts.contains(&(2, "bc".into())), "{drafts:?}");
}

/// `i` in the navigator is the click's key, and `p` still only looks: it
/// leaves the focus in the navigator and sends no receipt, where a click
/// sends the one of a focused room (D11, D200).
#[gpui::test]
fn i_writes_and_p_only_looks(cx: &mut TestAppContext) {
    let (workspace, actors, cx) = two(cx);
    cx.update(|window, _| window.activate_window());
    press(cx, "p");
    assert_eq!(open(&workspace, cx), [(1, true)]);
    assert_eq!(reading(&workspace, cx), None);
    assert_eq!(actors[0].take(), Vec::<String>::new());
    press(cx, "i");
    assert_eq!(reading(&workspace, cx), Some(1));
    assert_eq!(actors[0].take(), ["read 1"]);
    write(cx, "x");
    assert_eq!(drafts(&workspace, cx)[0], (1, "x".into()));
}

/// Three rooms, the settings and the accounts, clicked through without
/// writing, are one panel in the centre at every step, with no tab bar.
#[gpui::test]
fn clicking_through_rooms_and_views_shows_one_place(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    for at in 0..3 {
        click_room(cx, at);
        assert_eq!(centre(&workspace, cx).0.len(), 1);
        assert!(!tab_bar(cx));
    }
    for action in [
        Box::new(actions::OpenSettings) as Box<dyn gpui::Action>,
        Box::new(actions::OpenAccountManager),
        Box::new(crate::features::actions::Open),
        Box::new(actions::OpenSettings),
    ] {
        cx.update(|window, cx| window.dispatch_action(action, cx));
        cx.run_until_parked();
        let (kinds, groups) = centre(&workspace, cx);
        assert_eq!((kinds.len(), groups), (1, 1), "{kinds:?}");
        assert!(!matches!(kinds[0], PanelKind::Timeline(..)));
        assert!(!tab_bar(cx), "{kinds:?}");
    }
    click_room(cx, 0);
    assert_eq!(open(&workspace, cx), [(1, true)]);
    assert_eq!(centre(&workspace, cx).0.len(), 1);
}

/// The account manager that comes back after the settings took its place
/// still has its account selected (B163), unless that account was removed.
/// There are two, since an only account needs no selecting (D261).
#[gpui::test]
fn the_accounts_come_back_with_the_same_one_selected(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    workspace.update(cx, |ws, _| ws.accounts.push(account_one()));
    let selected = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let panel = ws.focused_manager().expect("the account manager");
            ws.manager_selection(panel)
        })
    };
    run(cx, actions::OpenAccountManager);
    assert_eq!(selected(cx), None);
    run(cx, manager::Select { account: 1 });
    run(cx, actions::OpenSettings);
    run(cx, actions::OpenAccountManager);
    assert_eq!(selected(cx), Some(0));

    run(cx, actions::OpenSettings);
    workspace.update(cx, |ws, _| ws.forget_manager_account(0));
    run(cx, actions::OpenAccountManager);
    assert_eq!(selected(cx), None);
}

/// A view alone in the centre is closed by its header's button.
#[gpui::test]
fn a_lone_views_header_closes_it(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    run(cx, actions::OpenSettings);
    assert!(matches!(
        centre(&workspace, cx).0[..],
        [PanelKind::Settings(_)]
    ));
    let close = drawn(cx, "kyubi.header.", ".close");
    click(cx, close);
    assert_eq!(centre(&workspace, cx).0, [PanelKind::View(ViewKind::Start)]);
}

/// Back and forward walk the clicked rooms in the one place, each ready to
/// type in, and back from the settings leads to the room they replaced.
#[gpui::test]
fn the_side_buttons_go_back_and_forward_in_one_place(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    for at in 0..3 {
        click_room(cx, at);
    }
    let steps = [(BACK, 2), (BACK, 1), (BACK, 1), (FORWARD, 2), (FORWARD, 3)];
    for (way, room) in steps {
        side_button(cx, way);
        assert_eq!(open(&workspace, cx), [(room, true)], "{way:?}");
        assert!(!tab_bar(cx));
    }
    run(cx, actions::OpenSettings);
    side_button(cx, BACK);
    assert_eq!(open(&workspace, cx), [(3, true)]);
    side_button(cx, BACK);
    assert_eq!(open(&workspace, cx), [(2, true)]);
    write(cx, "l");
    assert_eq!(drafts(&workspace, cx), [(2, "l".into())]);
}

/// The buttons beside the profile, and the keys a browser has for it, go
/// back and forward from a composer to a composer, so typing goes on; with
/// a dialog or the palette over the panels they do nothing (D494).
#[gpui::test]
fn back_and_forward_by_buttons_and_keys(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    for at in 0..3 {
        click_room(cx, at);
    }
    let (back, forward) = match crate::keymap::host_os() {
        gpui::OperatingSystem::Mac => ("cmd-[", "cmd-]"),
        _ => ("alt-left", "alt-right"),
    };
    press(cx, back);
    assert_eq!(open(&workspace, cx), [(2, true)]);
    // Which keeps the room's preview as a tab.
    write(cx, "a");
    press(cx, forward);
    assert_eq!(reading(&workspace, cx), Some(3));
    let button = |cx: &mut VisualTestContext, which: &str| {
        let at = drawn(cx, "kyubi.bar.", which);
        click(cx, at);
    };
    button(cx, "back");
    write(cx, "b");
    assert_eq!(drafts(&workspace, cx)[0], (2, "ab".into()));
    run(cx, actions::palette::Open);
    press(cx, back);
    press_escape(cx);
    assert_eq!(reading(&workspace, cx), Some(2));
}

/// The side buttons do not focus what is under the pointer: back over the
/// other half of a split goes back from the panel that has the focus, and
/// the way forward is still there. Over the navigator and the window bar
/// they work too, and under an open palette or menu they do nothing.
#[gpui::test]
fn the_side_buttons_act_wherever_the_pointer_is(cx: &mut TestAppContext) {
    let (workspace, cx) = two_and_one(cx);
    assert_eq!(groups(&workspace, cx), [vec![1, 2], vec![3]]);
    let now = reading(&workspace, cx);
    let half = cx.update(|window, _| window.viewport_size()).height * 0.5;
    side_button_at(cx, BACK, 0.95, half);
    let before = reading(&workspace, cx);
    assert_ne!(before, now);
    side_button_at(cx, FORWARD, 0.95, half);
    assert_eq!(reading(&workspace, cx), now);
    side_button_at(cx, BACK, 0.05, half);
    assert_eq!(reading(&workspace, cx), before);
    side_button_at(cx, FORWARD, 0.5, px(18.));
    assert_eq!(reading(&workspace, cx), now);
    run(cx, actions::palette::Open);
    side_button_at(cx, BACK, 0.5, half);
    assert_eq!(reading(&workspace, cx), now);
    press_escape(cx);
    let at = room(cx, 0).bounds.center();
    right_click(cx, at);
    assert!(cx.update(|_, cx| workspace.read(cx).menu.is_some()));
    let (now, shown) = (reading(&workspace, cx), open(&workspace, cx));
    side_button_at(cx, BACK, 0.5, half);
    assert_eq!(reading(&workspace, cx), now);
    assert_eq!(open(&workspace, cx), shown);
}

/// Each of the start panel's buttons is drawn and does what it says.
#[gpui::test]
fn the_start_panels_buttons_take_a_click(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let press = |step: StartStep, cx: &mut VisualTestContext| {
        let at = drawn(cx, "kyubi.panel.start.", &format!(".{}", step.name()));
        click(cx, at);
    };
    press(StartStep::FindRoom, cx);
    let listed = cx.update(|_, cx| Some(workspace.read(cx).palette.as_ref()?.read(cx).listing()));
    assert!(listed == Some(Listing::Places), "the quick switcher");
    press_escape(cx);

    press(StartStep::Commands, cx);
    assert!(cx.update(|_, cx| workspace.read(cx).palette.is_some()));
    press_escape(cx);

    press(StartStep::CreateOrJoin, cx);
    assert!(cx.update(|_, cx| workspace.read(cx).navigator.create.is_some()));
    press_escape(cx);

    press(StartStep::Settings, cx);
    assert!(matches!(
        centre(&workspace, cx).0[..],
        [PanelKind::Settings(_)]
    ));
    let close = drawn(cx, "kyubi.header.", ".close");
    click(cx, close);
    press(StartStep::Accounts, cx);
    let accounts = PanelKind::View(ViewKind::AccountManager);
    assert_eq!(centre(&workspace, cx).0, [accounts]);
}

fn press_escape(cx: &mut VisualTestContext) {
    press(cx, "escape");
}

/// With no account the first step is to add one, and nothing that needs an
/// account is offered.
#[gpui::test]
fn a_window_without_an_account_offers_to_add_one(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_with(cx, KeymapPreset::Kyubi);
    workspace.update(cx, |ws, cx| {
        ws.accounts.clear();
        cx.notify();
    });
    cx.run_until_parked();
    let words = cx.update(|_, cx| workspace.read(cx).start_words(&["No room open"]));
    assert_eq!(words.0, Some("Welcome to Kyubi"));
    assert!(words.1.starts_with("Add a Matrix account"));
    let steps = cx.update(|_, cx| workspace.read(cx).start_steps());
    assert_eq!(steps.first(), Some(&StartStep::AddAccount));
    assert!(!steps.contains(&StartStep::FindRoom));
    assert!(!steps.contains(&StartStep::CreateOrJoin));
    let add = drawn(cx, "kyubi.panel.start.", ".add_account");
    click(cx, add);
    let form = drawn(cx, "kyubi.panel.account_manager.", ".add.submit");
    assert!(form.x > px(0.), "the form is open");
}

/// Hint mode presses what a click presses: a room it opens is ready to type
/// in.
#[gpui::test]
fn a_pressed_room_is_the_same_as_a_clicked_one(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    let room = room(cx, 2);
    cx.update(|window, cx| (room.press)(&ClickEvent::default(), window, cx));
    cx.run_until_parked();
    write(cx, "h");
    assert_eq!(drafts(&workspace, cx), [(3, "h".into())]);
}

/// A room that a loaded workspace shows with focus is where back leads
/// after something else was opened, although no click recorded it.
#[gpui::test]
fn back_leads_to_the_room_a_loaded_workspace_showed(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    click_room(cx, 1);
    run(cx, actions::ResetLayout);
    assert_eq!(reading(&workspace, cx), Some(2), "it is carried over");
    run(cx, actions::OpenSettings);
    assert_eq!(reading(&workspace, cx), None);
    side_button(cx, BACK);
    assert_eq!(reading(&workspace, cx), Some(2));
}

/// The rooms' letters while something over them has the keys: hint mode's
/// labels, the room picker's filter and a dialog's field keep what is typed
/// after a side button was pressed, and no room gets it.
#[gpui::test]
fn the_side_buttons_leave_the_keys_where_a_layer_has_them(cx: &mut TestAppContext) {
    let (workspace, actors, cx) = two(cx);
    cx.update(|window, _| window.activate_window());
    click_room(cx, 0);
    click_room(cx, 1);
    assert_eq!(reading(&workspace, cx), Some(2));
    actors[0].take();

    run(cx, super::hints::actions::Start);
    side_button(cx, BACK);
    assert!(cx.update(|_, cx| workspace.read(cx).hints.running()));
    press_escape(cx);

    workspace.update_in(cx, |ws, window, cx| {
        let (weak, name) = (cx.entity().downgrade(), Text::from("first".to_owned()));
        let tokens = ws.tokens.clone();
        let picker = cx.new(|cx| RoomPicker::new(weak, 0, Vec::new(), name, tokens, window, cx));
        picker.update(cx, |p, cx| p.focus(window, cx));
        ws.room_picker = Some(picker);
        cx.notify();
    });
    cx.run_until_parked();
    side_button(cx, BACK);
    write(cx, "name");
    workspace.update_in(cx, Workspace::close_room_picker);
    cx.run_until_parked();

    let panel = panel_of(&workspace, 2, cx).raw();
    workspace.update_in(cx, |ws, window, cx| {
        let values = std::iter::once(message_row(6, false)).collect();
        let diffs = vec![VectorDiff::Reset { values }];
        let batch = ws.accounts[0].apply_timeline(RoomKey(2), diffs, &[]);
        ws.timeline_batch(0, RoomKey(2), &batch, cx);
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(6));
        ws.open_message_text(window, cx);
        assert!(ws.text_dialogs.is_open(panel), "the text is open");
    });
    cx.run_until_parked();
    side_button(cx, BACK);
    write(cx, "text");
    workspace.update_in(cx, |ws, window, cx| {
        assert!(ws.text_dialogs.is_open(panel), "the text is still there");
        ws.close_message_text(window, cx);
    });
    actors[0].take();

    workspace.update_in(cx, |ws, window, cx| ws.open_poll_dialog(panel, window, cx));
    cx.run_until_parked();
    side_button(cx, BACK);
    write(cx, "question");
    let dialogs = cx.update(|_, cx| workspace.read(cx).poll_dialogs.dialogs.len());
    assert_eq!(dialogs, 1, "the dialog is still there");

    assert_eq!(reading(&workspace, cx), Some(2));
    assert_eq!(drafts(&workspace, cx), [(2, String::new())]);
    assert_eq!(actors[0].take(), Vec::<String>::new());
}

/// A side button with nowhere to go leaves the keys where they are.
#[gpui::test]
fn a_side_button_that_leads_nowhere_moves_no_focus(cx: &mut TestAppContext) {
    let (workspace, cx) = rooms(cx);
    press(cx, "enter");
    assert_eq!(reading(&workspace, cx), Some(1));
    side_button(cx, FORWARD);
    write(cx, "z");
    assert_eq!(drafts(&workspace, cx), [(1, String::new())]);
}

/// A click on a row whose room has left since the frame was drawn opens
/// nothing, and what is typed next is no other room's draft.
#[gpui::test]
fn a_click_on_a_room_that_left_opens_no_other(cx: &mut TestAppContext) {
    let (workspace, actors, cx) = two(cx);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    actors[0].take();
    let stale = room(cx, 1);
    for click_count in 1..=2 {
        cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                let model = &mut ws.accounts[0];
                model.rooms.retain(|e| e.room != RoomKey(2));
                model.tab_rooms.retain(|e| e.room != RoomKey(2));
                cx.notify();
            });
            let mut click = MouseClickEvent::default();
            click.down.click_count = click_count;
            click.up.click_count = click_count;
            (stale.press)(&ClickEvent::Mouse(click), window, cx);
        });
        cx.run_until_parked();
        write(cx, "x");
        assert_eq!(open(&workspace, cx), []);
        assert!(actors[0].take().iter().all(|h| !h.starts_with("read")));
        let status = super::drag_tests::status(&workspace, cx);
        assert_eq!(
            status.as_deref(),
            Some("Refused: the navigator lists no such entry")
        );
    }
}

/// A click opens the room through the account that is browsed, and that
/// account's actor alone hears of it.
#[gpui::test]
fn a_click_reads_through_the_browsed_account_alone(cx: &mut TestAppContext) {
    let (workspace, actors, cx) = two(cx);
    cx.update(|window, _| window.activate_window());
    workspace.update(cx, |ws, cx| ws.browse_account(1, cx));
    cx.run_until_parked();
    actors[0].take();
    actors[1].take();
    click_room(cx, 1);
    let kind = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_kind(ws.layout.focused_panel())
    });
    assert_eq!(kind, PanelKind::Timeline(1, RoomKey(2)));
    assert!(actors[1].take().contains(&"read 2".to_owned()));
    assert!(actors[0].take().iter().all(|h| !h.starts_with("read")));
}
