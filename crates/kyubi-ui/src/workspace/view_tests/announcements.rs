// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of what the announcer says of an account's events: a message
//! that failed to send (AN-10) and a lost Tor connection (AN-11). Both are
//! the account's, so any of its panels hears them, whether or not it shows
//! a room; a panel of no account hears neither.

use std::sync::Arc;

use eyeball_im::VectorDiff;
use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::actor::{AccountEvent, AccountState};
use kyubi_matrix::account::rows::{RoomKey, SendFailure, SendState, TimelineRow, UserKey};
use kyubi_matrix::storage::AcctId;

use super::super::Workspace;
use super::rich::Quiet;
use super::{message_row, workspace};
use crate::views::ViewKind;

/// A workspace of one account that reaches its homeserver through Tor.
fn over_tor(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    let acct = AcctId::new_random();
    let (workspace, cx) = workspace(cx, Arc::new(Quiet { acct }));
    workspace.update(cx, |ws, _| ws.accounts[0].policy = NetworkPolicy::Tor);
    (workspace, cx)
}

/// Gives the account's events to the window, as its drain does.
fn events(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    events: impl IntoIterator<Item = AccountEvent>,
) {
    workspace.update(cx, |ws, cx| {
        for event in events {
            ws.account_event(0, event, cx);
        }
    });
    cx.run_until_parked();
}

/// What the live region says, if it has said anything.
fn said(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| workspace.read(cx).announcer.said())
}

/// The account's own message in `state`.
fn own(send_state: SendState) -> TimelineRow {
    TimelineRow {
        own: true,
        send_state,
        ..message_row(1, false)
    }
}

/// Room 1's timeline holds a message that is being sent, and then fails.
fn a_send_fails() -> [AccountEvent; 2] {
    let timeline = |diff| AccountEvent::Timeline {
        room: RoomKey(1),
        diffs: vec![diff],
        carried: Vec::new(),
    };
    [
        timeline(VectorDiff::Reset {
            values: [own(SendState::Sending)].into_iter().collect(),
        }),
        timeline(VectorDiff::Set {
            index: 0,
            value: own(SendState::Failed(SendFailure::Other)),
        }),
    ]
}

/// The account syncs, and then waits for its Tor connection.
fn tor_goes() -> [AccountEvent; 2] {
    [AccountState::Syncing, AccountState::WaitingForTor].map(AccountEvent::State)
}

fn open(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, view: ViewKind) {
    workspace.update_in(cx, |ws, window, cx| ws.open_view(view, window, cx));
    cx.run_until_parked();
}

/// Both are heard from the room itself.
#[gpui::test]
fn a_room_hears_its_accounts_failures(cx: &mut TestAppContext) {
    let (workspace, cx) = over_tor(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(said(&workspace, cx), None);
    events(&workspace, cx, a_send_fails());
    assert_eq!(said(&workspace, cx).as_deref(), Some("Message not sent"));
    events(&workspace, cx, tor_goes());
    assert_eq!(said(&workspace, cx).as_deref(), Some("Tor connection lost"));
}

/// The navigator shows no room, and browses the account (B344).
#[gpui::test]
fn a_panel_without_a_room_hears_its_accounts_failures(cx: &mut TestAppContext) {
    let (workspace, cx) = over_tor(cx);
    open(&workspace, cx, ViewKind::Navigator);
    events(&workspace, cx, a_send_fails());
    assert_eq!(said(&workspace, cx).as_deref(), Some("Message not sent"));
    events(&workspace, cx, tor_goes());
    assert_eq!(said(&workspace, cx).as_deref(), Some("Tor connection lost"));
}

/// The log is no account's panel.
#[gpui::test]
fn a_panel_of_no_account_hears_nothing(cx: &mut TestAppContext) {
    let (workspace, cx) = over_tor(cx);
    open(&workspace, cx, ViewKind::Log);
    events(&workspace, cx, a_send_fails());
    events(&workspace, cx, tor_goes());
    assert_eq!(said(&workspace, cx), None);
}

/// Alice's message comes in the same turn as a failed send, before a frame
/// is drawn: the failure is still there for a screen reader to speak (B680).
#[gpui::test]
fn a_message_does_not_take_a_failures_place(cx: &mut TestAppContext) {
    let (workspace, cx) = over_tor(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let [sending, fails] = a_send_fails();
    let message = AccountEvent::Timeline {
        room: RoomKey(1),
        diffs: vec![VectorDiff::Insert {
            index: 1,
            value: TimelineRow {
                sender: Some(UserKey(5)),
                ..message_row(2, false)
            },
        }],
        carried: Vec::new(),
    };
    // An event that is shown, so that what comes after it is new.
    let shown = AccountEvent::Timeline {
        room: RoomKey(1),
        diffs: vec![VectorDiff::PushFront {
            value: message_row(3, false),
        }],
        carried: Vec::new(),
    };
    let fails = match fails {
        AccountEvent::Timeline { room, carried, .. } => AccountEvent::Timeline {
            room,
            diffs: vec![VectorDiff::Set {
                index: 1,
                value: own(SendState::Failed(SendFailure::Other)),
            }],
            carried,
        },
        other => other,
    };
    events(&workspace, cx, [sending, shown, fails, message]);
    let regions = cx.update(|_, cx| {
        let regions = workspace.read(cx).announcer.regions();
        regions.map(str::to_owned)
    });
    assert!(regions[0].starts_with("New message from "), "{regions:?}");
    assert_eq!(regions[1], "Message not sent");
}
