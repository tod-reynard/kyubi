// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the folded line of bans from rooms one was never in
//! (D439): it asks for nothing, opens by mouse and by keyboard, names no
//! room and nobody by their ID in a snapshot, and is put away by marking it
//! read, which only the account hears.

use super::*;
use crate::notify::actions::{SelectFirst, SetTab, TabArg, ToggleBans};

/// A ban from room `key`, which the client had never heard of.
fn other(key: u64, reason: Option<&str>) -> OutOf {
    OutOf {
        quiet: true,
        ..out(key, How::Banned, Some(warden()), reason)
    }
}

/// The kind of each row, and what it says.
fn said(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    let rows = inbox(workspace, cx).rows.into_iter();
    rows.map(|row| {
        let text = row.text.unwrap_or_default();
        format!("{} {}: {text}", row.kind, row.name)
    })
    .collect()
}

/// They are in no number, under no filter and on no way to the next unread
/// room. The line opens with a key, and lists the latest first; somebody or
/// a room without a name is not named by an ID in the snapshot.
#[gpui::test]
fn they_ask_for_nothing_and_say_everything(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window(cx);
    let nameless = OutOf {
        named: false,
        by: Some(person(78, None, "@nameless:example.org")),
        ..other(3, None)
    };
    let spam = other(2, Some("Spam\nand more"));
    put_out(&workspace, cx, vec![spam, nameless]);
    assert_eq!(said(&workspace, cx), ["bans : Banned from 2 other rooms"]);
    let snap = inbox(&workspace, cx);
    assert_eq!((snap.waiting, snap.rows[0].unread), (0, 2));
    act(cx, OpenNextUnread);
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("No other room is unread")
    );

    act(cx, OpenInbox);
    act(cx, ToggleBans);
    let open = [
        "bans : Banned from 2 other rooms".to_owned(),
        format!(
            "ban A room without a name: {UNNAMED_PERSON} banned you from this room: no reason was given"
        ),
        "ban room 2: Warden banned you from this room: \u{201c}Spam and more\u{201d}".to_owned(),
    ];
    assert_eq!(said(&workspace, cx), open);
    let snap = inbox(&workspace, cx);
    assert_eq!((snap.waiting, snap.selected), (0, Some(0)));
    assert!(!format!("{snap:?}").contains("@nameless") && !format!("{snap:?}").contains("!3"));

    for filter in [FilterArg::Mentions, FilterArg::Direct, FilterArg::Threads] {
        act(cx, SetFilter { filter });
        assert_eq!(said(&workspace, cx), Vec::<String>::new());
        act(cx, ToggleBans);
        let refused = status(&workspace, cx).unwrap_or_default();
        assert!(refused.starts_with("Refused"), "{refused}");
    }
    let tab = TabArg::Invites;
    act(cx, SetTab { tab });
    assert_eq!(said(&workspace, cx), Vec::<String>::new());
    let filter = FilterArg::All;
    act(cx, SetFilter { filter });
    assert_eq!(said(&workspace, cx), open, "it is as it was left");
    // Folding it takes the selection from an entry to the line.
    act(cx, SelectLast);
    act(cx, ToggleBans);
    assert_eq!(inbox(&workspace, cx).selected, Some(0));
    assert_eq!(said(&workspace, cx).len(), 1);
}

/// The mouse alone opens the line, opens an entry's room, which says all of
/// it, and marks the rest read with the line's button.
#[gpui::test]
fn it_works_by_mouse(cx: &mut TestAppContext) {
    let (workspace, asked, cx) = window(cx);
    cx.update(|window, _| window.activate_window());
    let first = vec![other(4, None), other(3, None), other(2, Some("Spam"))];
    put_out(&workspace, cx, first);
    let inbox_panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    let line = format!("kyubi.panel.notifications.{inbox_panel}.bans");
    click(cx, &line);
    assert_eq!(said(&workspace, cx).len(), 4);
    let key = cx.update(|_, cx| workspace.read(cx).interned_context(0, RoomKey(2)));
    let key = key.expect("the row was drawn");
    click(cx, &format!("notifications.{inbox_panel}.room.{key}"));
    assert_eq!(shown(&workspace, cx), Some((0, 2)));
    let bar = bar(&workspace, cx).expect("the room says it");
    assert!(bar.how == "banned" && bar.reason_chars == 4 && !bar.rejoins);
    assert_eq!(seen(&asked), [RoomKey(2)], "it was looked at");
    assert_eq!(said(&workspace, cx).len(), 3);

    click(cx, &format!("{line}.mark_read"));
    assert_eq!(seen(&asked), [RoomKey(4), RoomKey(3)]);
    assert_eq!(said(&workspace, cx), Vec::<String>::new());
    act(cx, OpenInbox);
    act(cx, ToggleRead);
    let snap = inbox(&workspace, cx);
    assert_eq!(snap.rows.len(), 4, "with those read, and still open");
    assert!(snap.rows.iter().all(|row| row.read && row.unread == 0));
    let receipts = asked
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .receipts;
    assert_eq!(receipts, 0);
}

/// Enter on the line opens it, and on an entry its room; "Mark read" is
/// about the entry selected. A ban that was lifted offers to join, and not
/// "again".
#[gpui::test]
fn it_works_by_keyboard(cx: &mut TestAppContext) {
    let (workspace, asked, cx) = window(cx);
    cx.update(|window, _| window.activate_window());
    let mut lifted = other(2, None);
    lifted.removal.lifted = true;
    put_out(&workspace, cx, vec![other(3, None), lifted]);
    act(cx, SelectFirst);
    act(cx, OpenSelected);
    assert_eq!(said(&workspace, cx).len(), 3);
    act(cx, SelectLast);
    act(cx, OpenSelected);
    assert_eq!(shown(&workspace, cx), Some((0, 2)));
    assert!(bar(&workspace, cx).is_some_and(|bar| bar.lifted && bar.rejoins));
    click(cx, "put_out.join_again");
    let ways = asked
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .rejoins
        .len();
    assert_eq!(ways, 1);
    assert_eq!(seen(&asked), [RoomKey(2)]);

    act(cx, OpenInbox);
    act(cx, SelectLast);
    act(cx, MarkRoomRead::default());
    assert_eq!(seen(&asked), [RoomKey(3)]);
    act(cx, ToggleRead);
    act(cx, SelectLast);
    act(cx, MarkRoomRead::default());
    let refused = status(&workspace, cx).unwrap_or_default();
    assert!(refused.starts_with("Refused"), "{refused}");
    assert_eq!(seen(&asked), [], "it is told once");
}

/// "Mark all read" covers them: without a question where nothing else is
/// unread, since nothing is sent, and with the rooms otherwise.
#[gpui::test]
fn marking_all_read_covers_them(cx: &mut TestAppContext) {
    let (workspace, asked, cx) = window(cx);
    put_out(&workspace, cx, vec![other(3, None), other(2, None)]);
    act(cx, MarkAllRead);
    assert_eq!(inbox(&workspace, cx).asking, None);
    assert_eq!(seen(&asked), [RoomKey(3), RoomKey(2)]);
    act(cx, MarkAllRead);
    let refused = status(&workspace, cx).unwrap_or_default();
    assert!(refused.starts_with("Refused"), "{refused}");

    let loud = out(5, How::Banned, Some(warden()), None);
    put_out(&workspace, cx, vec![loud, other(4, None)]);
    assert_eq!(inbox(&workspace, cx).waiting, 1, "the loud one");
    act(cx, MarkAllRead);
    assert_eq!(inbox(&workspace, cx).asking, Some(2));
    act(cx, ConfirmMarkAll);
    let mut told = seen(&asked);
    told.sort_unstable();
    assert_eq!(told, [RoomKey(4), RoomKey(5)]);
    assert_eq!(said(&workspace, cx), Vec::<String>::new());
}

/// Those of a muted account wait until it is no longer muted, and one of a
/// room the account is in by now is gone.
#[gpui::test]
fn a_muted_accounts_bans_wait(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window(cx);
    put_out(&workspace, cx, vec![other(3, None), other(2, None)]);
    let mute = |cx: &mut VisualTestContext, account| {
        let rooms = Vec::new();
        tell(
            &workspace,
            cx,
            0,
            AccountEvent::Mutes(Mutes { account, rooms }),
        );
    };
    mute(cx, Some(Mute::Always));
    assert_eq!(said(&workspace, cx), Vec::<String>::new());
    mute(cx, None);
    assert_eq!(said(&workspace, cx).len(), 1);
    list(&workspace, cx, 0, vec![room(3, "room 3", 0, 0)]);
    assert_eq!(said(&workspace, cx), ["bans : Banned from 1 other room"]);
}
