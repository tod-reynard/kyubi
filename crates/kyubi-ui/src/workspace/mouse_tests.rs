// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of what the mouse alone does with messages (D206, D207):
//! pointing at one shows its buttons, a scroll bar is dragged, and a drag
//! over the text selects it; and of the keys beside each.

use eyeball_im::VectorDiff;
use gpui::{
    Bounds, Entity, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point,
    TestAppContext, VisualTestContext, point, px,
};
use gpui_component::Root;
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::rows::{RoomKey, RowKey, TimelineRow};
use kyubi_settings::groups::KeymapPreset;

use super::Workspace;
use super::preset_tests::account_one;
use super::view_tests::message_row;
use super::view_tests::rich::html_row;
use crate::a11y::Pressables;

const NONE: Modifiers = Modifiers {
    control: false,
    alt: false,
    shift: false,
    platform: false,
    function: false,
};

/// Room 1 with `rows`, focused, under gpui-component's `Root`, which holds
/// the window's text selection as in the app. Gives the panel's number.
fn room(
    cx: &mut TestAppContext,
    rows: Vec<TimelineRow>,
) -> (Entity<Workspace>, &mut VisualTestContext, u64) {
    // A run before this one, on the same thread, left its parses behind.
    super::rich_rows::forget_prepared();
    cx.update(|cx| {
        gpui_component::init(cx);
        cx.set_reduce_motion(true);
        crate::keymap::bind_preset(cx, KeymapPreset::Kyubi);
    });
    let mut made = None;
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let ws = gpui::AppContext::new(cx, |cx| Workspace::new(window, cx));
        made = Some(ws.clone());
        Root::new(ws, window, cx)
    });
    let ws = made.expect("the window made its workspace");
    ws.update(cx, |ws, _| ws.accounts.push(account_one()));
    ws.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let diffs = vec![VectorDiff::Reset {
        values: rows.into_iter().collect(),
    }];
    let panel = ws.update(cx, |ws, cx| {
        let batch = ws.accounts[0].apply_timeline(RoomKey(1), diffs, &[]);
        ws.timeline_batch(0, RoomKey(1), &batch, cx);
        ws.layout.focused_panel().raw()
    });
    settle(cx);
    (ws, cx, panel)
}

/// Runs what waits and draws a frame of what it left, twice: the parse of a
/// body asks for the second.
fn settle(cx: &mut VisualTestContext) {
    for _ in 0..2 {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }
    cx.run_until_parked();
}

fn found(cx: &mut VisualTestContext, selector: &str) -> Option<Bounds<Pixels>> {
    // `debug_bounds` takes a `&'static str`; a test leaks a few bytes.
    cx.debug_bounds(Box::leak(selector.to_owned().into_boxed_str()))
}

fn bounds(cx: &mut VisualTestContext, selector: &str) -> Bounds<Pixels> {
    found(cx, selector).unwrap_or_else(|| panic!("{selector} is drawn"))
}

fn point_at(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_move(at, None, NONE);
    settle(cx);
}

fn drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    cx.simulate_mouse_move(from, None, NONE);
    cx.simulate_mouse_down(from, MouseButton::Left, NONE);
    settle(cx);
    for at in [from + (to - from) * 0.5, to] {
        cx.simulate_mouse_move(at, MouseButton::Left, NONE);
        settle(cx);
    }
    cx.simulate_mouse_up(to, MouseButton::Left, NONE);
    settle(cx);
}

fn clicks(cx: &mut VisualTestContext, at: Point<Pixels>, count: usize) {
    for click_count in 1..=count {
        cx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: NONE,
            click_count,
            first_mouse: false,
        });
        settle(cx);
        cx.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: NONE,
            click_count,
        });
        settle(cx);
    }
}

fn selected_text(cx: &mut VisualTestContext) -> String {
    cx.update(gpui_base::TextSelection::selected_text)
}

fn clipboard(cx: &mut VisualTestContext) -> String {
    let item = cx.update(|_, cx| cx.read_from_clipboard());
    item.and_then(|item| item.text()).unwrap_or_default()
}

fn selected_row(ws: &Entity<Workspace>, p: u64, cx: &mut VisualTestContext) -> Option<RowKey> {
    cx.update(|_, cx| ws.read(cx).timeline_ui.get(&p)?.selected)
}

/// The messages whose buttons the last frame drew.
fn with_buttons(cx: &mut VisualTestContext, p: u64) -> Vec<u64> {
    let start = format!("kyubi.panel.timeline.{p}.row.");
    cx.update(|window, cx| {
        Pressables::drawn(window, cx)
            .iter()
            .filter_map(|d| {
                let row = d.id.strip_prefix(start.as_str())?.strip_suffix(".reply")?;
                row.parse().ok()
            })
            .collect()
    })
}

/// Pointing at a message shows its buttons and selects nothing; they stay
/// while the pointer is on them, and a press on one acts on their message.
#[gpui::test]
fn pointing_at_a_message_shows_its_buttons(cx: &mut TestAppContext) {
    let (ws, cx, p) = room(cx, vec![message_row(6, false), message_row(7, false)]);
    let before = selected_row(&ws, p, cx);
    for row in [6, 7, 6] {
        let at = bounds(cx, &format!("row-{p}-{row}-frame")).center();
        point_at(cx, at);
        assert_eq!(with_buttons(cx, p), [row]);
    }
    let buttons = bounds(cx, &format!("row-buttons-{p}-6"));
    point_at(cx, buttons.center());
    assert_eq!(with_buttons(cx, p), [6], "the pointer is on them");
    assert_eq!(selected_row(&ws, p, cx), before, "nothing is selected");
    let reply = cx.update(|window, cx| {
        let all = Pressables::drawn(window, cx);
        let id = format!("kyubi.panel.timeline.{p}.row.6.reply");
        let button = all.iter().find(|d| d.id.as_ref() == id);
        button.expect("the reply button").bounds.center()
    });
    cx.simulate_click(reply, NONE);
    settle(cx);
    let to = cx.update(|_, cx| ws.read(cx).timeline_ui[&p].reply_to.as_ref().map(|r| r.0));
    assert_eq!(to, Some(RowKey(6)));
    // Away from the messages, only a selected one keeps its buttons.
    point_at(cx, point(px(1.), px(1.)));
    assert_ne!(with_buttons(cx, p), [7]);
}

/// A drag over a message's text selects it, letter by letter, `ctrl-c`
/// copies it from the composer too, and `y` copies it where it is in the
/// selected message and the whole message otherwise.
#[gpui::test]
fn a_drag_selects_a_messages_text(cx: &mut TestAppContext) {
    let (ws, cx, p) = room(
        cx,
        vec![
            html_row(6, "alpha beta gamma", "alpha <b>beta</b> gamma"),
            message_row(7, false),
        ],
    );
    let text = bounds(cx, &format!("text-{p}-6-0"));
    let from = point(text.left() + px(0.5), text.center().y);
    drag(cx, from, point(text.right() - px(1.), text.center().y));
    assert_eq!(selected_text(cx), "alpha beta gamma");
    clicks(cx, from, 2);
    assert_eq!(selected_text(cx), "alpha", "a double click selects a word");
    assert_eq!(selected_row(&ws, p, cx), Some(RowKey(6)));
    cx.simulate_keystrokes("y");
    settle(cx);
    assert_eq!(clipboard(cx), "alpha");
    cx.simulate_keystrokes("j y");
    settle(cx);
    assert_eq!(selected_row(&ws, p, cx), Some(RowKey(7)));
    assert_ne!(clipboard(cx), "alpha", "the whole of the other message");
    cx.simulate_keystrokes("i ctrl-c");
    settle(cx);
    assert_eq!(clipboard(cx), "alpha", "from the composer");
    clicks(cx, from, 1);
    assert_eq!(selected_text(cx), "", "a click selects nothing");
}

/// A drag goes on into the next message, and neither shows nor copies a
/// masked spoiler; the menu copies what is selected.
#[gpui::test]
fn a_drag_over_two_messages_keeps_a_spoiler_masked(cx: &mut TestAppContext) {
    let (_ws, cx, p) = room(
        cx,
        vec![
            html_row(
                6,
                "alpha secret gamma",
                "alpha <span data-mx-spoiler>secret</span> gamma",
            ),
            html_row(7, "delta", "<p>delta</p>"),
        ],
    );
    let first = bounds(cx, &format!("text-{p}-6-0"));
    let next = bounds(cx, &format!("text-{p}-7-0"));
    let from = point(first.left() + px(0.5), first.center().y);
    let to = point(next.right() - px(1.), next.center().y);
    drag(cx, from, to);
    assert_eq!(selected_text(cx), "alpha (spoiler) gamma\ndelta");
    cx.simulate_event(MouseDownEvent {
        button: MouseButton::Right,
        position: next.center(),
        modifiers: NONE,
        click_count: 1,
        first_mouse: false,
    });
    cx.simulate_mouse_up(next.center(), MouseButton::Right, NONE);
    settle(cx);
    let copy = cx.update(|window, cx| {
        let all = Pressables::drawn(window, cx);
        let entry = all
            .iter()
            .find(|d| d.id.starts_with("kyubi.menu.item.") && d.id.ends_with(".copy"));
        entry.expect("the menu copies").bounds.center()
    });
    clicks(cx, copy, 1);
    assert_eq!(clipboard(cx), "alpha (spoiler) gamma\ndelta");
}

/// A revealed spoiler is copied as text, a part of a masked one as
/// "(spoiler)", and a drag that ends on it does not reveal it.
#[gpui::test]
fn a_spoiler_is_copied_as_text_once_it_is_revealed(cx: &mut TestAppContext) {
    let (_ws, cx, p) = room(
        cx,
        vec![html_row(
            6,
            "secret end",
            "<span data-mx-spoiler>secret</span> end",
        )],
    );
    let text = bounds(cx, &format!("text-{p}-6-0"));
    let from = point(text.left() + px(0.5), text.center().y);
    let part = from + point(px(20.), px(0.));
    drag(cx, from, part);
    assert_eq!(selected_text(cx), "(spoiler)", "a part, still masked");
    clicks(cx, from, 1);
    drag(cx, from, point(text.right() - px(1.), text.center().y));
    assert_eq!(selected_text(cx), "secret end");
}

/// A drag that ends on the link it began on selects its text and opens
/// nothing; a click opens it.
#[gpui::test]
fn a_drag_over_a_link_does_not_open_it(cx: &mut TestAppContext) {
    let (ws, cx, p) = room(
        cx,
        vec![html_row(
            6,
            "a linked page",
            "<a href=\"https://example.org/\">a linked page</a>",
        )],
    );
    let asked =
        |cx: &mut VisualTestContext| cx.update(|_, cx| ws.read(cx).timeline_ui[&p].link.is_some());
    let text = bounds(cx, &format!("text-{p}-6-0"));
    let from = point(text.left() + px(0.5), text.center().y);
    drag(cx, from, from + point(px(40.), px(0.)));
    assert_ne!(selected_text(cx), "");
    assert!(!asked(cx), "the drag presses nothing");
    clicks(cx, from, 1);
    assert!(asked(cx), "a click opens it");
}

/// The timeline's scroll bar: a drag of its thumb to the top reaches the
/// oldest message and one to the end the newest.
#[gpui::test]
fn a_scroll_bar_is_dragged(cx: &mut TestAppContext) {
    let rows: Vec<_> = (1..=80).map(|key| message_row(key, false)).collect();
    let (_ws, cx, p) = room(cx, rows);
    let newest = format!("row-{p}-80-frame");
    let oldest = format!("row-{p}-1-frame");
    assert!(found(cx, &newest).is_some() && found(cx, &oldest).is_none());
    let list = bounds(cx, &format!("rows-{p}"));
    let edge = list.right() - px(6.);
    let (top, end) = (
        point(edge, list.top() + px(2.)),
        point(edge, list.bottom() - px(8.)),
    );
    // The bar shows once the pointer is at it.
    point_at(cx, end);
    drag(cx, end, top);
    assert!(found(cx, &oldest).is_some() && found(cx, &newest).is_none());
    drag(cx, point(edge, list.top() + px(8.)), end);
    assert!(found(cx, &newest).is_some() && found(cx, &oldest).is_none());
}

/// `shift-v` opens the selected message's text for the keys: `shift` and an
/// arrow select, `y` or `enter` copies and closes, and `escape` closes.
#[gpui::test]
fn the_keys_select_a_part_of_a_message(cx: &mut TestAppContext) {
    let (ws, cx, p) = room(
        cx,
        vec![html_row(
            6,
            "alpha secret",
            "alpha <span data-mx-spoiler>secret</span>",
        )],
    );
    let at = bounds(cx, &format!("text-{p}-6-0")).center();
    clicks(cx, at, 1);
    cx.simulate_keystrokes("shift-v shift-right shift-right shift-right y");
    settle(cx);
    assert_eq!(clipboard(cx), "alp");
    let open = |cx: &mut VisualTestContext| cx.update(|_, cx| ws.read(cx).text_dialogs.is_open(p));
    assert!(!open(cx));
    cx.simulate_keystrokes("shift-v x y");
    settle(cx);
    assert_eq!(clipboard(cx), "alpha (spoiler)", "all of it, and read-only");
    cx.simulate_keystrokes("shift-v shift-right enter");
    settle(cx);
    assert_eq!(clipboard(cx), "a");
    assert!(!open(cx));
    cx.simulate_keystrokes("shift-v escape");
    settle(cx);
    assert!(!open(cx));
    assert_eq!(selected_row(&ws, p, cx), Some(RowKey(6)));
}
