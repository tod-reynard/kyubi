// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A space's row in the navigator, one line high among rooms of two, with
//! the unread message somebody wrote in the space itself, and the ways to
//! open that space's messages (D454).

use gpui::{Bounds, Entity, Modifiers, MouseButton, Pixels, TestAppContext, VisualTestContext};
use kyubi_core::room_order::LatestNames;
use kyubi_core::room_tree::SpaceChildren;
use kyubi_matrix::account::actor::Tab;
use kyubi_matrix::account::latest::{Latest, LatestKind};
use kyubi_matrix::account::rows::{RoomEntry, RoomKey};
use kyubi_settings::groups::RoomRows;

use super::super::{PanelKind, Workspace};
use super::navigator::{browsing, entry, hearing, latest, someone, tree};
use crate::views::ViewKind;

pub(super) fn wrote(kind: LatestKind, body: &str) -> Latest {
    Latest {
        kind,
        by: Some(someone("Hana")),
        names: LatestNames::Before,
        body: body.to_owned(),
        html: None,
    }
}

/// Changes room `key` of account 0, as a sync does.
pub(super) fn change(
    ws: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    key: u64,
    with: impl Fn(&mut RoomEntry),
) {
    ws.update(cx, |ws, cx| {
        if let Some(model) = ws.accounts.get_mut(0) {
            for list in [&mut model.rooms, &mut model.tab_rooms] {
                for entry in list.iter_mut().filter(|e| e.room == RoomKey(key)) {
                    with(entry);
                }
            }
        }
        cx.notify();
    });
    cx.run_until_parked();
}

pub(super) fn show(ws: &Entity<Workspace>, cx: &mut VisualTestContext, rows: RoomRows) {
    ws.update(cx, |ws, cx| {
        if let Some(model) = ws.accounts.get_mut(0) {
            model.navigator.rows = rows;
        }
        cx.notify();
    });
    cx.run_until_parked();
}

/// The part `part` of the first row of room `key`, as drawn.
pub(super) fn part(
    ws: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    part: &str,
    key: u64,
) -> Option<Bounds<Pixels>> {
    let name = ws.update(cx, |ws, _| {
        let navigator = PanelKind::View(ViewKind::Navigator);
        let mut panels = ws.layout.panels().into_iter();
        let panel = panels.find(|p| ws.panel_kind(*p) == navigator)?;
        let rows = ws.nav_rows();
        let row = rows.iter().find(|r| r.room == RoomKey(key))?;
        let key = |room| ws.interned_context(0, room);
        let under = row.parent.and_then(key);
        let place = under.map_or_else(String::new, |s| format!(".under.{s}"));
        let entry = key(row.room)?;
        Some(format!("navigator-{}-{part}-{entry}{place}", panel.raw()))
    })?;
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.debug_bounds(name.leak())
}

fn focused(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> PanelKind {
    cx.update(|_, cx| {
        let ws = ws.read(cx);
        ws.panel_kind(ws.layout.focused_panel())
    })
}

/// Gives the keys back to the navigator, with the row of `key` selected.
pub(super) fn select(ws: &Entity<Workspace>, cx: &mut VisualTestContext, key: u64) {
    ws.update_in(cx, |ws, window, cx| {
        ws.open_view(ViewKind::Navigator, window, cx);
        let rows = ws.nav_rows();
        let at = rows.iter().position(|r| r.room == RoomKey(key));
        ws.select_nav_row(at.expect("the row is listed"), cx);
    });
    cx.run_until_parked();
}

/// A space's row is one line high whatever it says. Its message is there
/// while it is unread, and only in rows that show messages; a join is none.
#[gpui::test]
fn a_space_has_one_line_and_its_unread_message(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (ws, cx) = browsing(cx, handle);
    change(&ws, cx, 1, |e| {
        e.latest = Some(wrote(LatestKind::Text, "hello"));
    });
    let height = |cx: &mut VisualTestContext, key| {
        let row = part(&ws, cx, "row", key).expect("the row is drawn");
        f32::from(row.size.height)
    };
    let line = height(cx, 11);
    assert!((height(cx, 1) - line).abs() < 0.1, "one line for all");

    show(&ws, cx, RoomRows::Preview);
    assert!(height(cx, 1) > line * 1.5, "a room has two");
    assert!((height(cx, 11) - line).abs() < 0.1);
    assert_eq!(part(&ws, cx, "latest", 11), None);

    let told = |e: &mut RoomEntry| {
        e.messages = 1;
        e.latest = Some(wrote(LatestKind::Text, "the hall is open"));
    };
    change(&ws, cx, 11, told);
    assert!((height(cx, 11) - line).abs() < 0.1, "it never grows");
    let (name, said) = (part(&ws, cx, "name", 11), part(&ws, cx, "latest", 11));
    let (name, said) = (name.expect("the name"), said.expect("the message"));
    assert_eq!(name.right(), said.left(), "on one line, the name first");
    assert!(part(&ws, cx, "unread", 11).is_some(), "with a mark");
    let shown = [
        ("general".to_owned(), "Hana: hello".to_owned()),
        ("design".to_owned(), "Hana: the hall is open".to_owned()),
    ];
    assert_eq!(latest(&ws, cx), shown);
    // Folded and unfolded alike.
    ws.update(cx, |ws, cx| ws.set_fold(RoomKey(11), true, cx));
    assert_eq!(latest(&ws, cx), shown);

    change(&ws, cx, 11, |e| {
        e.latest = Some(wrote(LatestKind::Joined, ""));
    });
    assert_eq!(latest(&ws, cx).len(), 1, "a join is no message");
    change(&ws, cx, 11, told);
    show(&ws, cx, RoomRows::Compact);
    assert_eq!(latest(&ws, cx), []);
    assert!(part(&ws, cx, "unread", 11).is_some(), "the mark stays");
    show(&ws, cx, RoomRows::Preview);
    change(&ws, cx, 11, |e| e.messages = 0);
    assert_eq!(latest(&ws, cx).len(), 1, "it was read");
    assert_eq!(part(&ws, cx, "unread", 11), None);
}

/// What is unread in the space itself marks its row, open or folded, and
/// the tab of the space above it.
#[gpui::test]
fn a_spaces_own_messages_count_in_its_marks(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (ws, cx) = browsing(cx, handle);
    let marks = |cx: &mut VisualTestContext| {
        ws.update(cx, |ws, _| {
            let rows = ws.nav_rows();
            let row = rows.iter().find(|r| r.room == RoomKey(12));
            let row = ws.row_shows(row.expect("the subspace is listed")).0;
            let marked = ws.marked_rooms(0);
            let tab = ws.tab_mark(0, &marked, Tab::Space(RoomKey(10)));
            ((row.unread, row.count), (tab.unread, tab.count))
        })
    };
    assert_eq!(marks(cx), ((false, 0), (false, 0)));
    change(&ws, cx, 23, |e| (e.messages, e.highlights) = (2, 2));
    assert_eq!(
        marks(cx),
        ((false, 0), (true, 2)),
        "an open row has its own"
    );
    change(&ws, cx, 12, |e| (e.messages, e.highlights) = (1, 1));
    assert_eq!(marks(cx), ((true, 1), (true, 3)));
    ws.update(cx, |ws, cx| ws.set_fold(RoomKey(12), true, cx));
    assert_eq!(marks(cx), ((true, 3), (true, 3)));
    change(&ws, cx, 10, |e| (e.messages, e.highlights) = (1, 1));
    assert_eq!(marks(cx), ((true, 3), (true, 4)), "the shown space's own");
}

/// `m` opens the selected space's messages, `shift-m` those of the space
/// shown, `v` beside; `enter` still folds. On a room `m` is refused.
#[gpui::test]
fn keys_open_a_spaces_messages(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (ws, cx) = browsing(cx, handle);
    select(&ws, cx, 11);
    cx.simulate_keystrokes("enter");
    assert!(tree(&ws, cx).0.contains(&"> design".to_owned()));
    assert_eq!(focused(&ws, cx), PanelKind::View(ViewKind::Navigator));

    cx.simulate_keystrokes("m");
    assert_eq!(focused(&ws, cx), PanelKind::Timeline(0, RoomKey(11)));
    assert!(tree(&ws, cx).0.contains(&"> design".to_owned()), "no fold");
    select(&ws, cx, 11);
    cx.simulate_keystrokes("shift-m");
    assert_eq!(focused(&ws, cx), PanelKind::Timeline(0, RoomKey(10)));
    select(&ws, cx, 12);
    cx.simulate_keystrokes("v");
    assert_eq!(focused(&ws, cx), PanelKind::Timeline(0, RoomKey(12)));

    select(&ws, cx, 1);
    cx.simulate_keystrokes("m");
    assert_eq!(focused(&ws, cx), PanelKind::View(ViewKind::Navigator));
    let said = cx.update(|_, cx| ws.read(cx).status.as_deref().map(str::to_owned));
    assert_eq!(
        said.as_deref(),
        Some("Refused: the selected entry is no space")
    );
}

/// By mouse: a press on the message opens it, one on the name folds the
/// space, and the button in the head opens those of the space shown.
#[gpui::test]
fn clicks_open_a_spaces_messages(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (ws, cx) = browsing(cx, handle);
    show(&ws, cx, RoomRows::Preview);
    change(&ws, cx, 11, |e| {
        e.messages = 1;
        e.latest = Some(wrote(LatestKind::Text, "the hall is open"));
    });
    let said = part(&ws, cx, "latest", 11).expect("the message");
    cx.simulate_mouse_down(said.center(), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(said.center(), MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(focused(&ws, cx), PanelKind::Timeline(0, RoomKey(11)));
    assert!(tree(&ws, cx).0.contains(&"v design".to_owned()), "no fold");

    let name = part(&ws, cx, "name", 11).expect("the name");
    cx.simulate_click(name.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(tree(&ws, cx).0.contains(&"> design".to_owned()));

    let head = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let drawn = cx.update(|window, cx| crate::a11y::Pressables::drawn(window, cx));
        let found = drawn.iter().find(|d| {
            d.id.starts_with("kyubi.panel.navigator.")
                && d.id.ends_with(".messages")
                && !d.id.contains(".entry.")
        });
        found.map(|d| d.id.to_string())
    };
    assert_eq!(head(cx), None);
    change(&ws, cx, 10, |e| e.messages = 1);
    let button = head(cx).expect("the shown space has a message");
    let at = cx
        .debug_bounds(button.leak())
        .expect("it is drawn")
        .center();
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(focused(&ws, cx), PanelKind::Timeline(0, RoomKey(10)));
}

/// Rows of two heights scroll as rows of one did: the selected row is whole
/// in the list wherever it stands, and each row begins where the last ends.
#[gpui::test]
fn a_far_row_is_scrolled_to_among_two_heights(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (ws, cx) = browsing(cx, handle);
    // Forty subspaces, each with two rooms.
    let spaces = || (100..140).map(|n| entry(n, &format!("space {n}"), true));
    let rooms = || (200..280).map(|n| entry(n, &format!("room {n}"), false));
    ws.update(cx, |ws, cx| {
        if let Some(model) = ws.accounts.get_mut(0) {
            model.navigator.rows = RoomRows::Preview;
            let own = std::iter::once(entry(10, "work", true));
            model.rooms = own.chain(spaces()).chain(rooms()).collect();
            let held = |space, children| SpaceChildren { space, children };
            model.space_children = std::iter::once(held(10, (100..140).collect()))
                .chain((0..40).map(|n| held(100 + n, vec![200 + 2 * n, 201 + 2 * n])))
                .collect();
            model.tab_rooms = spaces().collect();
        }
        cx.notify();
    });
    cx.run_until_parked();
    let list =
        |cx: &mut VisualTestContext| cx.update(|_, cx| ws.read(cx).navigator.scroll.0.bounds());
    for key in [279, 240, 120, 260, 100] {
        select(&ws, cx, key);
        let row = part(&ws, cx, "row", key).expect("the selected row is drawn");
        let list = list(cx);
        assert!(
            row.top() >= list.top() - gpui::px(0.5)
                && row.bottom() <= list.bottom() + gpui::px(0.5),
            "{key}: {row:?} in {list:?}"
        );
    }
    let mut end = None;
    for key in [100, 200, 201, 101, 202, 203] {
        let row = part(&ws, cx, "row", key).expect("one of the first rows");
        if let Some(end) = end {
            assert!((row.top() - end).abs() < gpui::px(1.), "{key}");
        }
        end = Some(row.bottom());
    }
}
