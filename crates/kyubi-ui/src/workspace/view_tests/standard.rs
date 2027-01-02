// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the `standard` preset's way into the composer and out of it
//! (`workspace/into_composer.rs`, D568), through the real keymap, the
//! window's input handler and the text field.

use gpui::{ClipboardItem, Entity, InputHandler as _, TestAppContext, VisualTestContext};
use kyubi_core::layout::{FilterPair, Link, NodeView, OpenKind};
use kyubi_matrix::account::rows::{RoomKey, RowKey};
use kyubi_matrix::account::send_as::Target;
use kyubi_settings::groups::KeymapPreset;

use super::super::into_composer::TypesThrough;
use super::super::read_only::REFUSED;
use super::super::send_as::PendingSend;
use super::super::{PanelKind, Workspace};
use super::message_edit::setting_of;
use super::vim::{draft, fed, press, release, room, selected_row, writing};
use super::{MAC, MESSAGES};
use crate::actions;
use crate::views::ViewKind;

const STANDARD: KeymapPreset = KeymapPreset::Standard;

/// Whether the focused panel shows room 1.
fn in_the_room(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_kind(ws.layout.focused_panel()) == PanelKind::Timeline(0, RoomKey(1))
    })
}

/// A letter typed among the messages begins a message, its first character
/// included, and goes on the draft that waits.
#[gpui::test]
fn what_is_typed_among_the_messages_is_written(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, STANDARD);
    fed(&workspace, cx, 3);
    cx.simulate_input("t");
    press(cx, "up");
    assert!(!writing(&workspace, cx));
    cx.simulate_input("hey");
    assert!(writing(&workspace, cx));
    assert_eq!(draft(&workspace, cx), "they");
    // `space` and `enter` are the focused thing's, and write nothing.
    press(cx, "up");
    press(cx, "space");
    assert!(!writing(&workspace, cx));
    assert_eq!(draft(&workspace, cx), "they");
}

/// From the navigator, the room beside it gets the text and the focus; from
/// a view in the centre without a message field nobody does.
#[gpui::test]
fn the_room_beside_a_dock_gets_what_is_typed_there(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, STANDARD);
    press(cx, "secondary-shift-e");
    let navigator = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_kind(ws.layout.focused_panel()) == PanelKind::View(ViewKind::Navigator)
    });
    assert!(navigator);
    cx.simulate_input("hi");
    assert!(in_the_room(&workspace, cx));
    assert!(writing(&workspace, cx));
    assert_eq!(draft(&workspace, cx), "hi");

    press(cx, "secondary-,");
    assert!(!in_the_room(&workspace, cx));
    cx.simulate_input("lost");
    assert!(!in_the_room(&workspace, cx));
    press(cx, "secondary-w");
    assert!(in_the_room(&workspace, cx));
    assert_eq!(draft(&workspace, cx), "hi");
}

/// A dock whose rooms open in a group of their own types into that group's
/// room, though another had the focus last (D17).
#[gpui::test]
fn a_linked_dock_types_where_its_rooms_open(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, STANDARD);
    let first = cx.update(|_, cx| workspace.read(cx).layout.focus());
    cx.dispatch_action(actions::SplitRight);
    cx.run_until_parked();
    let second = cx.update(|_, cx| workspace.read(cx).layout.focus());
    assert_ne!(first, second);
    press(cx, "secondary-shift-e");
    workspace.update_in(cx, |ws, window, cx| {
        let navigator = ws.layout.focused_panel();
        let link = Link::Target {
            from: navigator,
            to: first,
        };
        ws.edit(window, cx, |l| l.link(link, FilterPair::Supported));
    });
    cx.run_until_parked();
    cx.simulate_input("x");
    assert_eq!(cx.update(|_, cx| workspace.read(cx).layout.focus()), first);
    assert_eq!(draft(&workspace, cx), "x");
}

/// A question in the room beside the dock would take the text for its answer.
#[gpui::test]
fn a_question_in_the_room_beside_keeps_the_text_out(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, STANDARD);
    fed(&workspace, cx, 1);
    let ask = |cx: &mut VisualTestContext, asks: bool| {
        workspace.update(cx, |ws, cx| {
            let account = ws.accounts.first().expect("an account").acct;
            let ui = ws.timeline_ui.values_mut().next().expect("a timeline");
            ui.send_confirm = asks.then(|| PendingSend::React {
                row: RowKey(1),
                key: "👍".to_owned(),
                pooled: false,
                several: None,
                target: Target {
                    acct: account,
                    room: RoomKey(1),
                },
            });
            cx.notify();
        });
        cx.run_until_parked();
    };
    press(cx, "secondary-shift-e");
    ask(cx, true);
    cx.simulate_input("no");
    assert!(!in_the_room(&workspace, cx));
    ask(cx, false);
    cx.simulate_input("yes");
    assert!(in_the_room(&workspace, cx));
    assert_eq!(draft(&workspace, cx), "yes");
}

/// A palette, a menu or a question has the keys to itself.
#[gpui::test]
fn what_waits_for_an_answer_keeps_the_keys(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, STANDARD);
    fed(&workspace, cx, 3);
    press(cx, MESSAGES);
    press(cx, "shift-f10");
    assert!(cx.update(|_, cx| workspace.read(cx).menu.is_some()));
    cx.simulate_input("ab");
    assert_eq!(draft(&workspace, cx), "");
    press(cx, "escape");
    press(cx, "secondary-k");
    cx.simulate_input("ab");
    assert_eq!(draft(&workspace, cx), "");
    press(cx, "escape");
    assert!(!writing(&workspace, cx));
}

/// A room that is only read says so and takes nothing (D350).
#[gpui::test]
fn a_room_that_is_only_read_takes_nothing(cx: &mut TestAppContext) {
    cx.update(|cx| crate::features::install(kyubi_feature_api::registry::Modules::collect(), cx));
    let (workspace, cx) = room(cx, STANDARD);
    fed(&workspace, cx, 3);
    setting_of(&workspace, cx, "writing.composer.read_only", [true, true]);
    cx.simulate_input("a");
    assert!(!writing(&workspace, cx));
    let said = cx.update(|_, cx| workspace.read(cx).status.as_ref().map(ToString::to_string));
    assert_eq!(said.as_deref(), Some(REFUSED));
}

/// Letters are commands in the other presets, where nothing is typed
/// through.
#[gpui::test]
fn no_other_preset_types_through(cx: &mut TestAppContext) {
    for preset in [KeymapPreset::Kyubi, KeymapPreset::Vim] {
        let (workspace, cx) = room(cx, preset);
        fed(&workspace, cx, 3);
        press(cx, MESSAGES);
        assert!(!writing(&workspace, cx), "{preset:?}");
        cx.simulate_input("z");
        assert!(!writing(&workspace, cx), "{preset:?}");
        assert_eq!(draft(&workspace, cx), "", "{preset:?}");
    }
}

/// A dead key and an input method begin to compose outside the field too,
/// and go on in the composer before the next frame.
#[gpui::test]
fn an_input_method_composes_in_the_composer(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, STANDARD);
    fed(&workspace, cx, 1);
    press(cx, MESSAGES);
    let mut hears = TypesThrough::new(workspace.downgrade());
    cx.update(|window, cx| {
        assert!(hears.accepts_text_input(window, cx));
        assert_eq!(hears.marked_text_range(window, cx), None);
        // What Windows sends where nothing is composed.
        hears.replace_text_in_range(None, "", window, cx);
        assert!(hears.selected_text_range(false, window, cx).is_none());
        hears.replace_and_mark_text_in_range(None, "´", Some(1..1), window, cx);
        assert_eq!(hears.marked_text_range(window, cx), Some(0..1));
        hears.replace_text_in_range(None, "é", window, cx);
        assert_eq!(hears.marked_text_range(window, cx), None);
    });
    cx.run_until_parked();
    assert!(writing(&workspace, cx));
    assert_eq!(draft(&workspace, cx), "é");
}

/// `secondary-v` outside a field pastes into the composer.
#[gpui::test]
fn a_paste_goes_into_the_composer(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, STANDARD);
    fed(&workspace, cx, 1);
    press(cx, MESSAGES);
    cx.write_to_clipboard(ClipboardItem::new_string("copied".to_owned()));
    press(cx, "secondary-v");
    assert!(writing(&workspace, cx));
    assert_eq!(draft(&workspace, cx), "copied");
}

/// `up` goes line by line and from the first line to the newest message,
/// `down` from there back to where the caret was, and a key held down stops
/// at the edge.
#[gpui::test]
fn the_arrow_keys_go_over_the_edge(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, STANDARD);
    fed(&workspace, cx, 3);
    cx.simulate_input("one");
    press(cx, "shift-enter");
    release(cx, "shift-enter");
    cx.simulate_input("two");
    press(cx, "up");
    assert!(writing(&workspace, cx), "the line above");
    press(cx, "up");
    assert!(writing(&workspace, cx), "held down");
    release(cx, "up");
    press(cx, "up");
    assert!(!writing(&workspace, cx));
    assert_eq!(selected_row(&workspace, cx), Some(3));
    release(cx, "up");
    press(cx, "up");
    assert_eq!(selected_row(&workspace, cx), Some(2));
    press(cx, "down");
    press(cx, "down");
    assert!(!writing(&workspace, cx), "held down");
    release(cx, "down");
    press(cx, "down");
    assert!(writing(&workspace, cx));
    cx.simulate_input("!");
    assert_eq!(draft(&workspace, cx), "one!\ntwo");
}

/// The wraps of a long line are lines too.
#[gpui::test]
fn up_goes_through_the_wraps_of_a_line(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, STANDARD);
    fed(&workspace, cx, 1);
    cx.simulate_input(&"word ".repeat(80));
    press(cx, "up");
    release(cx, "up");
    assert!(writing(&workspace, cx));
    press(cx, if MAC { "cmd-up" } else { "ctrl-home" });
    press(cx, "up");
    assert!(!writing(&workspace, cx));
}

/// `up` in an empty composer edits the last message where one can be edited,
/// and else leads to the messages.
#[gpui::test]
fn up_in_an_empty_composer_without_a_message_to_edit(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, STANDARD);
    fed(&workspace, cx, 3);
    press(cx, "up");
    assert!(!writing(&workspace, cx));
    assert_eq!(selected_row(&workspace, cx), Some(3));
}

/// `escape` closes what is open and never takes the keys out of the field.
#[gpui::test]
fn escape_stays_in_the_composer(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, STANDARD);
    fed(&workspace, cx, 3);
    cx.simulate_input(":smile");
    cx.run_until_parked();
    let open = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let panel = ws.layout.focused_panel().raw();
            ws.completion.open_in(panel).is_some()
        })
    };
    assert!(open(cx));
    press(cx, "escape");
    assert!(!open(cx));
    press(cx, "escape escape");
    assert!(writing(&workspace, cx));
    assert_eq!(draft(&workspace, cx), ":smile");
}

/// `secondary` with a digit goes to that tab, and with `9` to the last, from
/// the composer too.
#[gpui::test]
fn the_digits_go_to_the_tabs_as_in_a_browser(cx: &mut TestAppContext) {
    let (workspace, cx) = room(cx, STANDARD);
    press(cx, "secondary-t");
    press(cx, "secondary-t");
    let place = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let layout = &workspace.read(cx).layout;
            match layout.node(layout.focus()) {
                Some(NodeView::TabGroup { panels, active, .. }) => (panels.len(), active),
                _ => panic!("a group"),
            }
        })
    };
    let (tabs, _) = place(cx);
    assert!(tabs >= 2);
    press(cx, "secondary-1");
    assert_eq!(place(cx), (tabs, 0));
    press(cx, "secondary-9");
    assert_eq!(place(cx), (tabs, tabs - 1));
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        ws.focus_composer(window, cx);
    });
    cx.run_until_parked();
    press(cx, "secondary-1");
    assert_eq!(place(cx).1, 0);
}
