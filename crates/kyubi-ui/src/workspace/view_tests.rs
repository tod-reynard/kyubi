// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of a whole workspace under GPUI's test platform, with fake
//! accounts whose actors answer as a test says: the confirmation
//! `composer.confirm_send` asks for (`send_as.rs`), drawn and answered
//! through the real actions and the semantic snapshot.

use std::sync::{Arc, Mutex};

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command, SendError};
use kyubi_matrix::account::rows::{RoomEntry, RoomKey};
use kyubi_matrix::storage::AcctId;

use super::Workspace;
use super::send_as::PendingSend;
use crate::accounts::{AccountModel, Marker, send_as};
use crate::snapshot::ModelSnap;

/// What a fake actor saw of each message it was asked to send: its body
/// and the account its confirmation named.
type Sent = Arc<Mutex<Vec<(String, Option<AcctId>)>>>;

/// An actor whose `composer.confirm_send` is `always` (SA-6): it answers an
/// unconfirmed send `ConfirmSend`, and queues one confirmed for itself.
struct Asking {
    acct: AcctId,
    sent: Sent,
}

impl AccountHandle for Asking {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::SendText {
            send_as,
            body,
            done,
            ..
        } = command
        {
            if let Ok(mut sent) = self.sent.lock() {
                sent.push((body, send_as.confirmed_for));
            }
            let answer = if send_as.confirmed_for == Some(self.acct) {
                Ok(())
            } else {
                Err(SendError::ConfirmSend)
            };
            let _answered = done.send(answer);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A workspace in a test window, with one account of `handle` that has
/// joined room 1, `general`.
fn workspace(
    cx: &mut TestAppContext,
    handle: Arc<dyn AccountHandle>,
) -> (Entity<Workspace>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::keymap::bind_defaults(cx);
    });
    let (workspace, cx) = cx.add_window_view(Workspace::new);
    workspace.update(cx, |ws, _| {
        let mut model = AccountModel {
            acct: handle.acct(),
            handle,
            label: "Account 1".to_owned(),
            order: 0,
            profile: "default".to_owned(),
            marker: Marker::new(0, &kyubi_settings::groups::AccountMarkers::default()),
            homeserver: "https://hs.invalid".to_owned(),
            state: kyubi_matrix::account::actor::AccountState::Syncing,
            rooms: eyeball_im::Vector::new(),
            timelines: std::collections::HashMap::new(),
            spaces: eyeball_im::Vector::new(),
            tab_rooms: eyeball_im::Vector::new(),
            tab_rooms_for: None,
        };
        model.rooms.push_back(RoomEntry {
            room: RoomKey(1),
            name: "general".to_owned(),
            direct: false,
            highlights: 0,
        });
        ws.accounts.push(model);
    });
    cx.run_until_parked();
    (workspace, cx)
}

/// The focused panel's `send_as` confirmation in the snapshot: what is
/// waiting, and the text that names the account.
fn waiting(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<(String, String)> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel();
        match ws.panel_model(panel, cx) {
            Some(ModelSnap::Timeline {
                send_as: Some(s), ..
            }) => Some((s.send.to_owned(), s.text)),
            _ => None,
        }
    })
}

/// A message the actor asks about waits in its timeline panel behind the
/// dialog that names the account; `send_as::Confirm` sends it again confirmed for the panel's account,
/// and `send_as::Cancel` drops a second one without sending it.
#[gpui::test]
fn the_send_as_dialog_holds_a_message_until_it_is_answered(cx: &mut TestAppContext) {
    let acct = AcctId::new_random();
    let sent = Sent::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Asking {
        acct,
        sent: Arc::clone(&sent),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());

    workspace.update_in(cx, |ws, window, cx| {
        let pending = PendingSend::Text {
            body: "hello".to_owned(),
            reply: None,
        };
        ws.dispatch_send(panel, 0, RoomKey(1), pending, false, window, cx);
    });
    cx.run_until_parked();
    let (send, text) = waiting(&workspace, cx).expect("the dialog waits");
    assert_eq!(send, "message");
    assert!(text.contains("Account 1"), "{text}");

    cx.dispatch_action(send_as::Confirm);
    cx.run_until_parked();
    assert_eq!(waiting(&workspace, cx), None, "answered");

    workspace.update_in(cx, |ws, window, cx| {
        let pending = PendingSend::Text {
            body: "second".to_owned(),
            reply: None,
        };
        ws.dispatch_send(panel, 0, RoomKey(1), pending, false, window, cx);
    });
    cx.run_until_parked();
    assert!(waiting(&workspace, cx).is_some());
    cx.dispatch_action(send_as::Cancel);
    cx.run_until_parked();
    assert_eq!(waiting(&workspace, cx), None, "dropped");

    let sends = sent.lock().map_or_else(|_| Vec::new(), |s| s.clone());
    assert_eq!(
        sends,
        [
            ("hello".to_owned(), None),
            ("hello".to_owned(), Some(acct)),
            ("second".to_owned(), None),
        ],
        "the confirmed send names the panel's account; the cancelled one is not sent again"
    );
}
