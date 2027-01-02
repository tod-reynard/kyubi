// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of what the mouse alone does with messages (D206, D207):
//! pointing at one shows its buttons, a scroll bar is dragged, and a drag
//! over the text selects it; and of the keys beside each.

use eyeball_im::VectorDiff;
use gpui::{
    Bounds, Entity, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point,
    TestAppContext, VisualTestContext, point, px, size,
};
use gpui_component::Root;
use kyubi_core::layout::{Axis, OpenKind, Side};
use kyubi_matrix::account::rows::{
    Reaction, RoomKey, RowContent, RowKey, RowReader, SentAs, Shield, TimelineRow, UserKey,
};
use kyubi_settings::groups::KeymapPreset;

use super::Workspace;
use super::people::tests::person;
use super::preset_tests::account_one;
use super::view_tests::message_row;
use super::view_tests::rich::html_row;
use super::view_tests::row_notes::shielded;
use super::view_tests::text_files::{Asked, Holding, file_row};
use crate::a11y::Pressables;
use crate::paste_check;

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
        crate::os_window::pretend_less_motion(true, cx);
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

/// The HTML beside the clipboard's text.
fn formatted(cx: &mut VisualTestContext) -> Option<String> {
    let text = clipboard(cx);
    cx.update(|_, cx| crate::clipboard::html(&text, cx))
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
    let to = cx.update(|_, cx| ws.read(cx).timeline_ui[&p].reply_to.as_ref().map(|r| r.row));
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
    cx.simulate_keystrokes("i secondary-c");
    settle(cx);
    assert_eq!(clipboard(cx), "alpha", "from the composer");
    clicks(cx, from, 1);
    assert_eq!(selected_text(cx), "", "a click selects nothing");
}

/// `ctrl-c` keeps the formatting of the text a drag selected, over messages
/// and from the composer, and `ctrl-shift-c` copies the same text without.
/// A whole message's copy does as well, by key and plain from its menu.
#[gpui::test]
fn a_copy_keeps_its_formatting_unless_asked_for_plain(cx: &mut TestAppContext) {
    let (_ws, cx, p) = room(
        cx,
        vec![
            html_row(6, "alpha beta gamma", "alpha <b>beta</b> gamma"),
            html_row(7, "- one\n- two", "<ul><li>one</li><li>two</li></ul>"),
        ],
    );
    let first = bounds(cx, &format!("text-{p}-6-0"));
    let last = bounds(cx, &format!("text-{p}-7-1"));
    let start = point(first.left() + px(0.5), first.center().y);
    let text = "alpha beta gamma\n\u{2022} one\n\u{2022} two";
    let html = "<p>alpha <strong>beta</strong> gamma</p><ul><li>one</li><li>two</li></ul>";
    drag(cx, start, point(last.right() - px(1.), last.center().y));
    for (keys, kept) in [
        ("secondary-c", Some(html)),
        ("secondary-shift-c", None),
        ("i secondary-c", Some(html)),
        ("secondary-shift-c", None),
    ] {
        cx.simulate_keystrokes(keys);
        settle(cx);
        assert_eq!(clipboard(cx), text, "{keys}");
        assert_eq!(formatted(cx).as_deref(), kept, "{keys}");
    }
    cx.simulate_keystrokes("escape");
    settle(cx);

    // One message, with nothing selected.
    clicks(cx, start, 1);
    assert_eq!(selected_text(cx), "");
    let html = "alpha <strong>beta</strong> gamma";
    for (keys, kept) in [("y", Some(html)), ("secondary-shift-c", None)] {
        cx.simulate_keystrokes(keys);
        settle(cx);
        assert_eq!(clipboard(cx), "alpha beta gamma", "{keys}");
        assert_eq!(formatted(cx).as_deref(), kept, "{keys}");
    }
    cx.dispatch_action(crate::accounts::CopyText);
    settle(cx);
    assert!(formatted(cx).is_some());
    cx.dispatch_action(crate::accounts::CopyPlain { message: true });
    settle(cx);
    assert_eq!(formatted(cx), None);
    cx.dispatch_action(crate::accounts::CopyText);
    settle(cx);
    assert!(formatted(cx).is_some(), "the next copy is not plain");
    let key = cx.update(|window, cx| {
        let focus = window.focused(cx).expect("the timeline has the keys");
        crate::a11y::shortcut(
            &crate::accounts::CopyPlain { message: true },
            &focus,
            window,
            cx,
        )
    });
    assert!(
        key.is_some_and(|key| key.ends_with("shift-c")),
        "the menu names the key"
    );
}

/// Selected text is copied as the account of the panel it is selected in,
/// also when the keys are in another account's composer beside it (D351).
#[gpui::test]
fn selected_text_is_copied_as_its_panels_account(cx: &mut TestAppContext) {
    let (ws, cx, p) = room(cx, vec![message_row(6, false)]);
    let other = ws.update_in(cx, |ws, window, cx| {
        ws.accounts.push(account_one());
        let beside = OpenKind::Beside(Axis::Horizontal, Side::After);
        ws.open_room(1, RoomKey(1), beside, window, cx);
        ws.layout.focused_panel().raw()
    });
    settle(cx);
    assert_ne!(other, p);
    let text = bounds(cx, &format!("text-{p}-6-0"));
    drag(
        cx,
        point(text.left() + px(0.5), text.center().y),
        point(text.right() - px(1.), text.center().y),
    );
    let selected = selected_text(cx);
    assert_ne!(selected, "");
    ws.update_in(cx, |ws, window, cx| {
        let composer = ws.composers[&other].clone();
        window.focus(&gpui::Focusable::focus_handle(&composer, cx), cx);
    });
    settle(cx);
    assert_eq!(selected_text(cx), selected, "the selection stays");
    cx.simulate_keystrokes("secondary-c");
    settle(cx);
    assert_eq!(clipboard(cx), selected);
    let (own, asked) = ws.update(cx, |ws, cx| {
        let into = ws.origin(1).expect("the other account");
        let every = serde_json::json!("other-account");
        let asked = paste_check::check(&selected, &into, Some(&every), cx);
        (ws.accounts[0].acct, asked.expect("it asks"))
    });
    assert!(asked.is_from(own));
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

/// The cells of a table's column begin at one place, rows lie below each
/// other, and a drag over cells copies each row as one line.
#[gpui::test]
fn a_table_is_a_grid_and_is_copied_by_rows(cx: &mut TestAppContext) {
    let html = "<table><tr><th>Bed</th><th>Who</th></tr>\
                <tr><td>Runner beans</td><td>Hana</td></tr></table>";
    let (_ws, cx, p) = room(cx, vec![html_row(6, "Bed Who", html)]);
    let cell = |cx: &mut VisualTestContext, at| bounds(cx, &format!("text-{p}-6-{at}"));
    let [bed, who, beans, hana] = [0, 1, 2, 3].map(|at| cell(cx, at));
    assert_eq!(bed.left(), beans.left());
    assert_eq!(who.left(), hana.left());
    assert!(who.left() > beans.left() && bed.top() == who.top());
    assert!(beans.top() > bed.bottom());
    let from = point(bed.left() + px(0.5), bed.center().y);
    let to = |r: Bounds<Pixels>| point(r.right() - px(1.), r.center().y);
    drag(cx, from, to(hana));
    cx.simulate_keystrokes("secondary-c");
    settle(cx);
    assert_eq!(
        clipboard(cx),
        "Bed \u{2502} Who\nRunner beans \u{2502} Hana"
    );
    drag(cx, from, to(beans));
    cx.simulate_keystrokes("secondary-c");
    settle(cx);
    assert_eq!(clipboard(cx), "Bed \u{2502} Who\nRunner beans");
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
    let asked = |cx: &mut VisualTestContext| cx.update(|_, cx| ws.read(cx).link_asking(p));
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

/// A press on the window's last pixel takes the thumb of the scroll bar
/// there and drags it, also while the pointer stays at the edge, and the
/// wheel scrolls there (D812).
#[gpui::test]
fn a_scroll_bar_is_dragged_from_the_edge(cx: &mut TestAppContext) {
    let rows: Vec<_> = (1..=80).map(|key| message_row(key, false)).collect();
    let (_ws, cx, p) = room(cx, rows);
    let newest = format!("row-{p}-80-frame");
    let oldest = format!("row-{p}-1-frame");
    let list = bounds(cx, &format!("rows-{p}"));
    let edge = cx.update(|window, _| window.viewport_size().width) - px(0.5);
    // A little into the thumb, which a press beside it would bring under the
    // pointer by its middle: by as much as that, the list would then move.
    let end = point(edge, list.bottom() - px(8.));
    point_at(cx, end);
    let before = bounds(cx, &newest);
    cx.simulate_mouse_down(end, MouseButton::Left, NONE);
    cx.simulate_mouse_up(end, MouseButton::Left, NONE);
    settle(cx);
    assert_eq!(bounds(cx, &newest), before, "a press alone moves nothing");
    drag(cx, end, point(edge, list.top() + px(2.)));
    assert!(found(cx, &oldest).is_some() && found(cx, &newest).is_none());

    let top = bounds(cx, &oldest).top();
    cx.simulate_event(gpui::ScrollEvent {
        position: point(edge, list.center().y),
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-40.))),
        ..gpui::ScrollEvent::default()
    });
    settle(cx);
    assert!(found(cx, &oldest).is_none_or(|row| row.top() < top));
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

/// Message `key` with reactions: a thumb by Mika, by the account as Kai and
/// by one person more than the store named, and a word by Ren.
fn reacted_row(key: u64) -> TimelineRow {
    let mut row = message_row(key, false);
    let one = |key: &str, count, own, people| Reaction {
        key: key.to_owned(),
        count,
        own,
        people,
        image: None,
    };
    row.reactions = vec![
        one(
            "\u{1f44d}",
            3,
            true,
            vec![
                person(1, Some("Mika"), "@mika:example.org"),
                person(3, Some("Kai"), "@kai:example.org"),
            ],
        ),
        one(
            "well said",
            1,
            false,
            vec![person(2, Some("Ren"), "@ren:example.org")],
        ),
    ];
    row
}

/// Rests the pointer on the pressable part whose ID ends in `end` until its
/// tooltip opens.
fn rest_on(cx: &mut VisualTestContext, end: &str) {
    let at = cx
        .update(|window, cx| {
            Pressables::drawn(window, cx)
                .into_iter()
                .find(|p| p.id.ends_with(end))
                .map(|p| p.bounds.center())
        })
        .unwrap_or_else(|| panic!("{end} is drawn"));
    rest_at(cx, at);
}

/// Rests the pointer at `at` until a tooltip there opens.
fn rest_at(cx: &mut VisualTestContext, at: Point<Pixels>) {
    point_at(cx, at);
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    let _before = crate::emoji::drawn::take();
    cx.update(|window, _| window.refresh());
    settle(cx);
}

/// D267: pointing at a reaction shows its emoji large, and by name who sent
/// it, the account like anybody else (D1230); on the selected message it shows the key that does what a click does
/// too.
#[gpui::test]
fn a_reactions_tooltip_names_who_reacted(cx: &mut TestAppContext) {
    let (ws, cx, p) = room(cx, vec![reacted_row(1), reacted_row(2)]);
    assert!(found(cx, "reaction-tip").is_none(), "no tooltip yet");
    rest_on(cx, ".row.1.reaction.1");
    let drawn = crate::emoji::drawn::take();
    let who = ["Mika", "@mika", ":example.org", "Kai", "@kai", "and 1 more"];
    for said in who.into_iter().chain(["thumbs up", ":+1: :thumbsup:"]) {
        assert!(drawn.contains(said), "{said:?} is not among {drawn:?}");
    }
    let pill = cx.update(|window, _| window.rem_size()) * (21. / 16.);
    let emoji = bounds(cx, "reaction-tip-key");
    assert!(emoji.size.height > pill * 2., "large: {emoji:?}");
    assert!(found(cx, "tip-key-1").is_none(), "the keys act elsewhere");
    ws.update(cx, |ws, cx| {
        ws.timeline_ui.entry(p).or_default().selected = Some(RowKey(1));
        ws.list_keys = Some(p);
        cx.notify();
    });
    settle(cx);
    point_at(cx, point(px(1.), px(1.)));
    rest_on(cx, ".row.1.reaction.2");
    let drawn = crate::emoji::drawn::take();
    for who in ["Ren", "@ren", ":example.org"] {
        assert!(drawn.contains(who), "{who:?} is not among {drawn:?}");
    }
    assert!(found(cx, "tip-key-2").is_some(), "its own key");
}

/// D267, D200: the keys show the same in a card, which follows the
/// selection, leaves the rows their keys and closes with `escape`.
#[gpui::test]
fn the_keys_show_who_reacted(cx: &mut TestAppContext) {
    let rows = vec![message_row(1, false), reacted_row(2), reacted_row(3)];
    let (ws, cx, p) = room(cx, rows);
    let card = format!("kyubi.panel.timeline.{p}.reacted");
    let entry = |i: usize| format!("reacted-{p}-{i}");
    let status = |cx: &mut VisualTestContext| {
        ws.update(cx, |ws, _| ws.status.as_ref().map(ToString::to_string))
    };
    cx.simulate_keystrokes("g g g +");
    settle(cx);
    assert!(found(cx, &card).is_none(), "the first has no reactions");
    assert_eq!(
        status(cx).as_deref(),
        Some("Nobody has reacted to the selected message")
    );
    cx.simulate_keystrokes("j g +");
    let _before = crate::emoji::drawn::take();
    settle(cx);
    assert!(found(cx, &card).is_some(), "the card opens");
    assert!(found(cx, &entry(1)).is_some() && found(cx, &entry(2)).is_none());
    let drawn = crate::emoji::drawn::take();
    let who = "Mika @mika:example.org, Kai @kai:example.org, and 1 more";
    for said in [who, "thumbs up", ":+1: :thumbsup:"] {
        assert!(drawn.contains(said), "{said:?} is not among {drawn:?}");
    }
    let selected = |cx: &mut VisualTestContext| {
        ws.update(cx, |ws, _| ws.timeline_ui.get(&p).and_then(|u| u.selected))
    };
    cx.simulate_keystrokes("k");
    settle(cx);
    assert_eq!(selected(cx), Some(RowKey(1)), "the rows keep their keys");
    assert!(found(cx, &card).is_some() && found(cx, &entry(0)).is_none());
    cx.simulate_keystrokes("j j");
    settle(cx);
    assert!(found(cx, &entry(0)).is_some(), "it follows the selection");
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert!(found(cx, &card).is_none());
    assert_eq!(selected(cx), Some(RowKey(3)), "the selection stays");
}

/// D514: pointing at an emoji in a message shows it large with its name and
/// its short codes, the next one as the pointer moves on to it, and nothing
/// over the text beside them. One in a link has the link's tooltip alone,
/// and one in a masked spoiler none until it is revealed.
#[gpui::test]
fn pointing_at_an_emoji_shows_it_large(cx: &mut TestAppContext) {
    let html = "<a href=\"https://example.org/\">\u{1f389} party</a> \
                <span data-mx-spoiler>\u{1f98a}</span> \u{1f680}";
    let mut plain = message_row(1, false);
    if let RowContent::Message { body, .. } = &mut plain.content {
        "it is \u{1f389}\u{1f44d}\u{1f3fd} time".clone_into(body);
    }
    let rows = vec![plain, html_row(2, "party", html)];
    let (ws, cx, p) = room(cx, rows);
    let spot = |row: u64, n: usize| format!("emoji-{p}-{row}-0-{n}-0");
    for (n, said, others) in [
        (0, ["party popper", ":tada:"], "thumbs up"),
        (
            1,
            ["thumbs up: medium skin tone", ":+1: :thumbsup:"],
            "party",
        ),
    ] {
        let at = bounds(cx, &spot(1, n)).center();
        rest_at(cx, at);
        let drawn = crate::emoji::drawn::take();
        for said in said {
            assert!(drawn.contains(said), "{said:?} is not among {drawn:?}");
        }
        assert!(
            !drawn.iter().any(|text| text.starts_with(others)),
            "{drawn:?}"
        );
        let (small, large) = (bounds(cx, &spot(1, n)), bounds(cx, "emoji-tip-large"));
        assert!(large.size.height > small.size.height * 2., "{large:?}");
    }
    let text = bounds(cx, &format!("text-{p}-1-0"));
    rest_at(cx, point(text.left() + px(2.), text.center().y));
    assert!(found(cx, "emoji-tip").is_none(), "over the words");
    // The rocket alone.
    assert!(found(cx, &spot(2, 0)).is_some() && found(cx, &spot(2, 1)).is_none());
    ws.update(cx, |ws, cx| {
        let ui = ws.timeline_ui.entry(p).or_default();
        ui.spoilers.insert(RowKey(2));
        cx.notify();
    });
    settle(cx);
    assert!(found(cx, &spot(2, 1)).is_some(), "the fox, once revealed");
}

/// D514, D200: the keys show every emoji of the selected message in a card
/// that takes the place of who reacted, follows the selection and closes as
/// that does.
#[gpui::test]
fn the_keys_show_a_messages_emoji(cx: &mut TestAppContext) {
    let mut festive = reacted_row(2);
    if let RowContent::Message { body, .. } = &mut festive.content {
        "\u{1f389} \u{1f680} \u{1f389}".clone_into(body);
    }
    let rows = vec![message_row(1, false), festive];
    let (ws, cx, p) = room(cx, rows);
    let card = format!("kyubi.panel.timeline.{p}.emoji");
    let reacted = format!("kyubi.panel.timeline.{p}.reacted");
    let entry = |i: usize| format!("large-{p}-{i}");
    cx.simulate_keystrokes("g g g e");
    settle(cx);
    assert!(found(cx, &card).is_none(), "the first has none");
    let status = ws.update(cx, |ws, _| ws.status.as_ref().map(ToString::to_string));
    assert_eq!(status.as_deref(), Some("The selected message has no emoji"));
    cx.simulate_keystrokes("j g +");
    settle(cx);
    assert!(found(cx, &reacted).is_some());
    cx.simulate_keystrokes("g e");
    let _before = crate::emoji::drawn::take();
    settle(cx);
    assert!(found(cx, &reacted).is_none() && found(cx, &card).is_some());
    assert!(found(cx, &entry(1)).is_some() && found(cx, &entry(2)).is_none());
    let drawn = crate::emoji::drawn::take();
    for said in ["party popper", ":tada:", "rocket", ":rocket:"] {
        assert!(drawn.contains(said), "{said:?} is not among {drawn:?}");
    }
    cx.simulate_keystrokes("k");
    settle(cx);
    assert!(found(cx, &card).is_some() && found(cx, &entry(0)).is_none());
    cx.simulate_keystrokes("j escape");
    settle(cx);
    assert!(found(cx, &card).is_none());
    cx.simulate_keystrokes("g e");
    settle(cx);
    assert!(found(cx, &card).is_some());
    cx.simulate_keystrokes("g e");
    settle(cx);
    assert!(found(cx, &card).is_none(), "the same keys close it");
}

/// The middle of message `row`'s button `name`.
fn button(cx: &mut VisualTestContext, p: u64, row: u64, name: &str) -> Point<Pixels> {
    let id = format!("kyubi.panel.timeline.{p}.row.{row}.{name}");
    cx.update(|window, cx| {
        let all = Pressables::drawn(window, cx);
        let button = all.iter().find(|d| d.id.as_ref() == id);
        button.expect("the button is drawn").bounds.center()
    })
}

/// B710, D700: the pointer reaches the buttons of the message it is on by the
/// straight way from anywhere in it, for a message with a head or without
/// (D264), the topmost and the last too: on the way the buttons stay where
/// they are and stay that message's, and a press replies to it. The selections
/// and the message's lower half are tried in the wide panel alone: the landing
/// runs this test 50 times, and each step of the pointer draws the window.
#[gpui::test]
fn the_pointer_reaches_a_message_s_buttons(cx: &mut TestAppContext) {
    let said = |key: u64, person: u64, minute: u64| {
        let mut row = message_row(key, false);
        row.sender = Some(UserKey(person));
        row.time = Some(1_765_000_000_000 + minute * 60_000);
        row
    };
    // 6 and 9 have a head; 7 and 8 follow 6, and 10 follows 9.
    let rows = vec![
        said(6, 1, 0),
        said(7, 1, 1),
        said(8, 1, 2),
        said(9, 2, 3),
        said(10, 2, 4),
    ];
    let (ws, cx, p) = room(cx, rows);
    for (width, tried) in [(1400., 5), (700., 1), (420., 1)] {
        cx.simulate_resize(size(px(width), px(700.)));
        settle(cx);
        for row in [6, 8, 10] {
            let all = [(None, 0.15), (None, 0.85), (Some(row), 0.5)];
            let all = all
                .into_iter()
                .chain([(Some(row + 1), 0.85), (Some(row - 1), 0.15)]);
            for (selected, down) in all.take(tried) {
                ws.update(cx, |ws, cx| {
                    ws.timeline_ui.entry(p).or_default().selected = selected.map(RowKey);
                    ws.list_keys = Some(p);
                    cx.notify();
                });
                let frame = bounds(cx, &format!("row-{p}-{row}-frame"));
                let from = point(
                    frame.left() + frame.size.width * 0.2,
                    frame.top() + frame.size.height * down,
                );
                let case = format!("{width}, row {row}, {selected:?}, {down}");
                point_at(cx, from);
                let buttons = bounds(cx, &format!("row-buttons-{p}-{row}"));
                let reply = button(cx, p, row, "reply");
                for way in [0.5, 0.8, 0.9, 1.] {
                    point_at(cx, from + (reply - from) * way);
                    assert_eq!(
                        found(cx, &format!("row-buttons-{p}-{row}")),
                        Some(buttons),
                        "{case}, {way} of the way"
                    );
                }
                cx.simulate_click(reply, NONE);
                settle(cx);
                ws.update(cx, |ws, _| {
                    let shown = ws.timeline_ui.entry(p).or_default();
                    let to = shown.reply_to.take().map(|reply| reply.row);
                    assert_eq!(to, Some(RowKey(row)), "{case}");
                    ws.list_keys = Some(p);
                });
            }
        }
    }
}

/// The React button opens the emoji picker for its message, which keeps its
/// buttons where they are while the picker is open, and sends nothing by
/// itself.
#[gpui::test]
fn the_react_button_opens_the_picker(cx: &mut TestAppContext) {
    let mut follows = message_row(7, false);
    let mut first = message_row(6, false);
    for (row, minute) in [(&mut first, 0), (&mut follows, 1)] {
        row.sender = Some(UserKey(1));
        row.time = Some(1_765_000_000_000 + minute * 60_000);
    }
    let (ws, cx, p) = room(cx, vec![first, follows]);
    for row in [6, 7] {
        let frame = bounds(cx, &format!("row-{p}-{row}-frame"));
        point_at(cx, frame.center());
        let buttons = bounds(cx, &format!("row-buttons-{p}-{row}"));
        let react = button(cx, p, row, "react");
        point_at(cx, react);
        cx.simulate_click(react, NONE);
        settle(cx);
        cx.update(|_, cx| {
            assert_eq!(ws.read(cx).picking_reaction(p, RowKey(row)), Some(false));
        });
        cx.simulate_keystrokes("h e a");
        settle(cx);
        let now = found(cx, &format!("row-buttons-{p}-{row}"));
        assert_eq!(now, Some(buttons), "row {row}");
        cx.simulate_keystrokes("escape");
        settle(cx);
        cx.update(|_, cx| assert!(ws.read(cx).emoji_picker.is_none()));
    }
}

/// B216: a message's buttons stand beside every message's notes, time and
/// readers, whether it is pointed at or selected, in a wide panel and a
/// narrow one, with a head or without (D264), and the shield's tooltip opens
/// under the pointer.
#[gpui::test]
fn a_messages_buttons_leave_its_marks_alone(cx: &mut TestAppContext) {
    let marked = |key, notes: bool| {
        let mut row = message_row(key, false);
        row.time = Some(1_765_000_000_000);
        row.sender = Some(UserKey(1));
        if notes {
            row.source = Some(shielded(Shield::Red("unsigned device")));
            (row.edited, row.pinned) = (true, true);
        }
        row
    };
    // The first and the last have a head, and the three between them none.
    let mut last = marked(10, true);
    last.time = Some(1_765_000_900_000);
    let mut rows = vec![
        marked(6, true),
        marked(7, true),
        marked(8, false),
        marked(9, true),
        last,
    ];
    // Somebody read up to 6, 8 and 9, and nobody's place is the others'.
    for (at, reader) in [(0, 11), (2, 12), (3, 13)] {
        rows[at].readers.push(RowReader {
            person: person(reader, Some("Ren"), "@ren:example.org"),
            at: None,
        });
    }
    let (ws, cx, p) = room(cx, rows);
    for width in [1400., 700., 420.] {
        cx.simulate_resize(size(px(width), px(700.)));
        settle(cx);
        for row in 6..=10 {
            for selected in [false, true] {
                ws.update(cx, |ws, cx| {
                    ws.timeline_ui.entry(p).or_default().selected = selected.then_some(RowKey(row));
                    ws.list_keys = Some(p);
                    cx.notify();
                });
                let frame = bounds(cx, &format!("row-{p}-{row}-frame"));
                point_at(cx, frame.center());
                let buttons = bounds(cx, &format!("row-buttons-{p}-{row}"));
                for other in 6..=10 {
                    let headed = [6, 10].contains(&other);
                    let avatar = found(cx, &format!("row-{p}-{other}-avatar"));
                    assert_eq!(avatar.is_some(), headed, "{other}");
                    for part in ["edited", "shield", "time", "readers"] {
                        let Some(marks) = found(cx, &format!("row-{p}-{other}-{part}")) else {
                            let none = match part {
                                "readers" => [7, 10].contains(&other),
                                part => part != "time" && other == 8,
                            };
                            assert!(none, "{part} of {other}");
                            continue;
                        };
                        assert!(
                            !buttons.intersects(&marks),
                            "{width}, row {row}, {part} of {other}: {buttons:?} {marks:?}"
                        );
                    }
                }
                assert!(buttons.left() >= frame.left(), "inside the panel");
            }
        }
    }
    ws.update(cx, |ws, cx| {
        ws.timeline_ui.entry(p).or_default().selected = None;
        cx.notify();
    });
    let shield = bounds(cx, &format!("row-{p}-9-shield")).center();
    point_at(cx, shield);
    assert!(found(cx, "tip").is_none(), "no tooltip yet");
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    settle(cx);
    assert_eq!(with_buttons(cx, p), [9], "its buttons are there too");
    assert!(found(cx, "tip").is_some(), "the shield's tooltip");
}

/// B1770: a message's buttons stand in one place on every message, in the
/// middle of its first line and as far from its right edge, with a head or
/// without, answering something or not, pointed at or chosen with the mouse,
/// whether messages lie on cards or not and however far apart they are. With
/// the keys those of one without a head end as far to the right, and lie over
/// the message above, clear of the chosen one's words (D700).
#[gpui::test]
fn a_messages_buttons_have_one_place(cx: &mut TestAppContext) {
    buttons_have_one_place(cx, ["", r#""appearance.shape.spacing": 200"#]);
}

/// The same on cards. The two are apart since one of both, run 50 times as
/// the nightly run does, would come near its limit.
#[gpui::test]
fn a_messages_buttons_have_one_place_on_cards(cx: &mut TestAppContext) {
    buttons_have_one_place(
        cx,
        [
            r#""appearance.shape.message_cards": true"#,
            r#""appearance.shape.message_cards": true, "appearance.shape.message_gaps": 20"#,
            r#""appearance.shape.message_cards": true, "appearance.shape.card_padding": 20"#,
        ],
    );
}

fn buttons_have_one_place<const N: usize>(cx: &mut TestAppContext, looks: [&str; N]) {
    use super::stage_tests::Config;
    use crate::settings::SettingsGlobal;

    let said = |key: u64, words: usize| {
        let mut row = message_row(key, false);
        (row.time, row.sender) = (Some(1_765_000_000_000), Some(UserKey(1)));
        row.content = RowContent::Message {
            body: "word ".repeat(words).trim_end().to_owned(),
            sent_as: SentAs::Text,
        };
        row
    };
    for look in looks {
        let config = Config::new(&[]);
        config.write("settings.jsonc", &format!("{{ {look} }}"));
        let settings = config.load();
        cx.update(|cx| cx.set_global(SettingsGlobal(settings)));
        // The first has a head, and the others none: of one line, of several,
        // and one that somebody read.
        let mut read = said(4, 2);
        read.readers.push(RowReader {
            person: person(11, Some("Ren"), "@ren:example.org"),
            at: None,
        });
        let (ws, cx, p) = room(cx, vec![said(1, 2), said(2, 2), said(3, 300), read]);
        cx.simulate_resize(size(px(1000.), px(900.)));
        ws.update_in(cx, Workspace::apply_appearance);
        settle(cx);
        let mut places = Vec::new();
        for row in 1..=4 {
            let frame = bounds(cx, &format!("row-{p}-{row}-frame"));
            let line = if row == 1 { "head" } else { "time" };
            let line = bounds(cx, &format!("row-{p}-{row}-{line}"));
            assert_eq!(
                found(cx, &format!("row-{p}-{row}-head")).is_some(),
                row == 1
            );
            for chosen in [false, true] {
                let at = point(frame.left() + px(90.), frame.bottom() - px(3.));
                point_at(cx, at);
                if chosen {
                    clicks(cx, at, 1);
                }
                let buttons = bounds(cx, &format!("row-buttons-{p}-{row}"));
                let case = format!("{look}, row {row}, {chosen}: {buttons:?} in {frame:?}");
                // Without a head the time's place is as high as the message.
                let middle = line.top() + line.size.height.min(px(20.)) / 2.;
                let off = f32::from(buttons.center().y - middle).abs();
                assert!(off <= 1.5, "{case}: on its first line, {line:?}");
                places.push((f32::from(frame.right() - buttons.right()), case));
            }
        }
        for row in 2..=4 {
            let before = bounds(cx, &format!("row-{p}-{}-frame", row - 1));
            point_at(cx, before.center());
            clicks(
                cx,
                point(before.left() + px(90.), before.bottom() - px(3.)),
                1,
            );
            cx.simulate_keystrokes("j");
            settle(cx);
            let frame = bounds(cx, &format!("row-{p}-{row}-frame"));
            let buttons = bounds(cx, &format!("row-buttons-{p}-{row}"));
            let case = format!("{look}, row {row}, by key: {buttons:?} in {frame:?}");
            assert!(buttons.bottom() <= frame.top() + px(1.), "{case}");
            places.push((f32::from(frame.right() - buttons.right()), case));
        }
        let (first, _) = places[0].clone();
        for (place, case) in places {
            assert!((place - first).abs() <= 1., "{case}: {place}, not {first}");
        }
    }
}

/// A drag over a text file in the media viewer selects of it, and the copy is
/// the file's own text: on one line where the window wrapped it, and with
/// what is drawn by its name as itself (D570).
#[gpui::test]
fn a_drag_selects_of_a_text_file(cx: &mut TestAppContext) {
    let (ws, cx, _) = room(cx, vec![file_row(3, "fox.txt")]);
    let asked = std::sync::Arc::<std::sync::Mutex<Asked>>::default();
    let handle = Holding {
        acct: kyubi_matrix::storage::AcctId::new_random(),
        asked: std::sync::Arc::clone(&asked),
    };
    ws.update_in(cx, |ws, window, cx| {
        ws.accounts[0].handle = std::sync::Arc::new(handle);
        ws.sync_focus(window, cx);
    });
    cx.dispatch_action(super::media::actions::Open {
        panel: None,
        row: Some(3),
        drawing: None,
    });
    settle(cx);
    let text = format!("a\t\u{202e}b\r\n{}\nend\n", "word ".repeat(400));
    let whole = asked.lock().map(|mut asked| asked.whole.pop());
    let (_, done) = whole.ok().flatten().expect("the text is asked for");
    let answer = kyubi_matrix::account::texts::WholeText(text.as_str().into());
    assert!(done.send(Ok(answer)).is_ok(), "the viewer waits");
    settle(cx);

    let first = bounds(cx, "media-viewer-row-0");
    let third = bounds(cx, "media-viewer-row-2");
    let from = point(first.left() + px(80.), first.center().y);
    let to = point(third.right() - px(100.), third.center().y);
    drag(cx, from, to);
    assert!(!clipboard(cx).contains("word"));
    cx.simulate_keystrokes("secondary-c");
    settle(cx);
    let copied = clipboard(cx);
    assert!(copied.contains("b\r\nword word "), "{copied:?}");
    assert_eq!(copied.matches('\n').count(), 1, "{copied:?}");
    assert!(text.contains(&copied), "{copied:?}");
    assert!(copied.len() > 200, "more than one row: {copied:?}");

    // A click beside the text ends the selection, and not the viewer.
    clicks(cx, point(first.left() + px(4.), first.center().y), 1);
    let open = cx.update(|_, cx| ws.read(cx).snapshot(cx).viewer);
    assert!(open.is_some());
}
