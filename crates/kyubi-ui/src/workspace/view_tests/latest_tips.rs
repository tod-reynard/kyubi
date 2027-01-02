// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! More of a room's latest message than its row in the navigator shows
//! (`latest_tip.rs`, D1404): in the row's tooltip, where the setting says
//! so, and by key in a card that follows the selection.

use std::time::Duration;

use gpui::{Bounds, Entity, Modifiers, Pixels, Point, TestAppContext, VisualTestContext};
use kyubi_matrix::account::latest::LatestKind;
use kyubi_settings::groups::{RoomRows, RoomTips};

use super::super::{PanelKind, Workspace};
use super::navigator::{browsing, hearing, take};
use super::space_rows::{change, part, select, show, wrote};
use crate::views::ViewKind;

fn set_tips(ws: &Entity<Workspace>, cx: &mut VisualTestContext, tips: RoomTips) {
    ws.update(cx, |ws, cx| {
        if let Some(model) = ws.accounts.get_mut(0) {
            model.navigator.tooltips = tips;
        }
        cx.notify();
    });
    cx.run_until_parked();
}

/// The middle of the row of room `key`.
fn middle(ws: &Entity<Workspace>, cx: &mut VisualTestContext, key: u64) -> Point<Pixels> {
    let row = part(ws, cx, "row", key);
    row.expect("the row is drawn").center()
}

/// The tooltip, once the pointer has rested on the row of room `key`.
fn tip_of(ws: &Entity<Workspace>, cx: &mut VisualTestContext, key: u64) -> Option<Bounds<Pixels>> {
    // Away from every row first, which ends the last one's.
    cx.simulate_mouse_move(
        gpui::point(gpui::px(1.), gpui::px(1.)),
        None,
        Modifiers::default(),
    );
    cx.run_until_parked();
    let at = middle(ws, cx, key);
    for _ in 0..2 {
        cx.simulate_mouse_move(at, None, Modifiers::default());
        cx.run_until_parked();
    }
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.debug_bounds("latest-tip")
}

/// The card of the navigator, as drawn.
fn card(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
    let navigator = ws.update(cx, |ws, _| {
        let of = PanelKind::View(ViewKind::Navigator);
        let mut panels = ws.layout.panels().into_iter();
        panels.find(|p| ws.panel_kind(*p) == of).map(|p| p.raw())
    })?;
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.debug_bounds(format!("kyubi.panel.navigator.{navigator}.latest.message").leak())
}

/// A tooltip has the message where the setting says so: by default only
/// where the row shows it too. It has several lines and an end, and the
/// account hears nothing of it.
#[gpui::test]
fn a_rooms_tooltip_has_more_of_its_latest_message(cx: &mut TestAppContext) {
    let (handle, heard) = hearing();
    let (ws, cx) = browsing(cx, handle);
    let says = |lines: usize| vec!["a line of the message"; lines].join("\n");
    change(&ws, cx, 1, |e| {
        e.latest = Some(wrote(LatestKind::Text, &says(1)));
    });
    drop(take(&heard));
    for (rows, tips, has) in [
        (RoomRows::Compact, RoomTips::AsRows, false),
        (RoomRows::Compact, RoomTips::Always, true),
        (RoomRows::Compact, RoomTips::Never, false),
        (RoomRows::Preview, RoomTips::Never, false),
        (RoomRows::Preview, RoomTips::Always, true),
        (RoomRows::Preview, RoomTips::AsRows, true),
    ] {
        show(&ws, cx, rows);
        set_tips(&ws, cx, tips);
        assert_eq!(tip_of(&ws, cx, 1).is_some(), has, "{rows:?} {tips:?}");
    }
    assert_eq!(tip_of(&ws, cx, 21), None, "a room without a message");

    let mut height = |lines| {
        change(&ws, cx, 1, |e| {
            e.latest = Some(wrote(LatestKind::Text, &says(lines)));
        });
        let tip = tip_of(&ws, cx, 1).expect("the tooltip is drawn");
        f32::from(tip.size.height)
    };
    let (one, five, twelve, many) = (height(1), height(5), height(12), height(60));
    assert!(five > one * 2. && twelve > five, "{one} {five} {twelve}");
    assert!((many - twelve).abs() < 1., "{twelve} {many}");
    assert_eq!(take(&heard), [], "nothing is asked for");
}

/// `g m` shows the selected room's message whatever the setting says, the
/// card goes with the selection, and `g m` or `escape` closes it.
#[gpui::test]
fn the_keys_show_the_latest_message_in_a_card(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (ws, cx) = browsing(cx, handle);
    set_tips(&ws, cx, RoomTips::Never);
    change(&ws, cx, 1, |e| {
        e.latest = Some(wrote(LatestKind::Text, "hello"));
    });
    change(&ws, cx, 21, |e| {
        e.latest = Some(wrote(LatestKind::Text, &"word\n".repeat(100)));
    });
    // What happened in a space is no message of it.
    change(&ws, cx, 11, |e| {
        e.latest = Some(wrote(LatestKind::Joined, ""));
    });
    select(&ws, cx, 11);
    cx.simulate_keystrokes("g m");
    cx.run_until_parked();
    assert_eq!(card(&ws, cx), None);
    let said = ws.update(cx, |ws, _| ws.status.as_ref().map(|s| s.text().to_string()));
    assert_eq!(
        said.as_deref(),
        Some("Kyubi has no message of the selected room yet")
    );

    select(&ws, cx, 1);
    cx.simulate_keystrokes("g m");
    cx.run_until_parked();
    let short = card(&ws, cx).expect("the card is open");
    select(&ws, cx, 21);
    let long = card(&ws, cx).expect("it goes with the selection");
    assert!(
        long.size.height > short.size.height * 10.,
        "all of it, to scroll through"
    );
    cx.simulate_keystrokes("pagedown");
    cx.run_until_parked();
    let scrolled = card(&ws, cx).expect("still open");
    assert!(scrolled.top() < long.top());
    select(&ws, cx, 1);
    select(&ws, cx, 21);
    let again = card(&ws, cx).expect("still open");
    assert_eq!(again.top(), long.top(), "another room begins at its top");

    for close in ["escape", "g m"] {
        cx.simulate_keystrokes(close);
        cx.run_until_parked();
        assert_eq!(card(&ws, cx), None, "{close} closes it");
        cx.simulate_keystrokes("g m");
        cx.run_until_parked();
        assert!(card(&ws, cx).is_some());
    }
}
