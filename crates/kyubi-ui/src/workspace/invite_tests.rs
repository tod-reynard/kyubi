// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the invite dialog and the failed-invite notice
//! (`invites.rs`) under GPUI's test platform, with a fake actor that
//! records the invite commands it is sent: text the core's parser refuses
//! sends nothing; an invite goes through the panel's account; a failed one
//! waits in the room's timeline for one of the two choices of Q70, which
//! name it by its key, and goes once it is sent; and the typed user ID never
//! reaches the snapshot.

use std::sync::{Arc, Mutex};

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::crypto::{CryptoError, InviteKey};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::AcctId;

use super::Workspace;
use super::invites::actions as invite;
use super::view_tests::workspace;
use crate::snapshot::ModelSnap;

/// The user ID the test types: a synthetic one.
const USER: &str = "@invitee:example.org";

/// What the fake heard: each invite command, written out.
type Heard = Arc<Mutex<Vec<String>>>;

/// An actor whose every new invite fails under key 5, and whose retries
/// and invites without history go out.
struct Inviting {
    acct: AcctId,
    heard: Heard,
}

impl AccountHandle for Inviting {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let said = match command {
            Command::Invite {
                room,
                user,
                reason,
                own: None,
                done,
            } => {
                let named = user.0.as_str() == USER;
                let why = reason.map_or_default(|why| format!(": {}", why.text()));
                let _answered = done.send(Err(CryptoError::InviteFailed(InviteKey(5))));
                format!("invite room {} named {named}{why}", room.0)
            }
            Command::RetryInvite { invite, done } => {
                let _answered = done.send(Ok(()));
                format!("retry {}", invite.0)
            }
            Command::InviteWithoutHistory { invite, done } => {
                let _answered = done.send(Ok(()));
                format!("without history {}", invite.0)
            }
            _ => return Ok(()),
        };
        if let Ok(mut heard) = self.heard.lock() {
            heard.push(said);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

fn heard(heard: &Heard) -> Vec<String> {
    heard.lock().map_or_else(|_| Vec::new(), |h| h.clone())
}

/// The focused timeline's invite dialog (its field's length) and its
/// failed invites' keys.
fn timeline(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (Option<usize>, Vec<u64>) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Timeline {
                invite,
                failed_invites,
                ..
            }) => (
                invite.map(|i| i.chars),
                failed_invites.iter().map(|f| f.invite).collect(),
            ),
            other => panic!("the focused panel is no timeline: {other:?}"),
        }
    })
}

/// Types `text` into the focused panel's invite field.
fn type_user(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, text: &str) {
    workspace.update_in(cx, |ws, window, cx| {
        let panel = ws.layout.focused_panel().raw();
        if let Some(input) = ws.invite_input(panel) {
            input.update(cx, |state, cx| state.set_value(text, window, cx));
        }
    });
}

/// The dialog invites through the panel's account only what the core reads
/// as a user ID; a failed invite waits in the room's timeline, a choice
/// needs its key once two wait, and a sent one goes.
#[gpui::test]
fn a_failed_invite_waits_for_the_users_choice(cx: &mut TestAppContext) {
    let sent = Heard::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Inviting {
        acct: AcctId::new_random(),
        heard: Arc::clone(&sent),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();

    // No failed invite: the choices refuse and send nothing.
    cx.dispatch_action(invite::RetryWithHistory::default());
    cx.run_until_parked();
    assert_eq!(heard(&sent), [] as [String; 0]);

    cx.dispatch_action(invite::Open);
    cx.run_until_parked();
    assert_eq!(timeline(&workspace, cx), (Some(0), vec![]));

    // Text the parser refuses sends nothing, and the dialog stays.
    type_user(&workspace, cx, "not a user");
    cx.dispatch_action(invite::Send);
    cx.run_until_parked();
    assert_eq!(heard(&sent), [] as [String; 0]);
    assert_eq!(timeline(&workspace, cx), (Some(10), vec![]));

    // A user ID goes through the panel's account; it fails, the dialog
    // closes and the notice waits under the invite's key. The snapshot has
    // the field's length only.
    type_user(&workspace, cx, USER);
    assert_eq!(timeline(&workspace, cx), (Some(USER.len()), vec![]));
    cx.dispatch_action(invite::Send);
    cx.run_until_parked();
    assert_eq!(heard(&sent), ["invite room 1 named true"]);
    assert_eq!(timeline(&workspace, cx), (None, vec![5]));

    // The actor's event for the same invite adds nothing; another failed
    // invite of the room makes two, and a choice without a key refuses.
    workspace.update(cx, |ws, cx| {
        ws.invite_failed(0, InviteKey(5), RoomKey(1), cx);
        ws.invite_failed(0, InviteKey(6), RoomKey(1), cx);
    });
    cx.run_until_parked();
    assert_eq!(timeline(&workspace, cx), (None, vec![5, 6]));
    cx.dispatch_action(invite::SendWithoutHistory::default());
    cx.run_until_parked();
    assert_eq!(heard(&sent).len(), 1);

    // Each choice by its key: sent, and its notice goes.
    cx.dispatch_action(invite::RetryWithHistory { invite: Some(5) });
    cx.run_until_parked();
    assert_eq!(timeline(&workspace, cx), (None, vec![6]));
    cx.dispatch_action(invite::SendWithoutHistory::default());
    cx.run_until_parked();
    assert_eq!(
        heard(&sent),
        ["invite room 1 named true", "retry 5", "without history 6"]
    );
    assert_eq!(timeline(&workspace, cx), (None, vec![]));

    // Another account's failed invite is not this panel's.
    workspace.update(cx, |ws, cx| {
        ws.invite_failed(1, InviteKey(7), RoomKey(1), cx);
    });
    cx.run_until_parked();
    assert_eq!(timeline(&workspace, cx), (None, vec![]));
}

/// The dialog's second field takes a reason: `tab` goes there and back,
/// `enter` sends from either, and the snapshot has its length alone.
#[gpui::test]
fn an_invitation_takes_a_reason(cx: &mut TestAppContext) {
    let sent = Heard::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Inviting {
        acct: AcctId::new_random(),
        heard: Arc::clone(&sent),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.dispatch_action(invite::Open);
    cx.run_until_parked();
    cx.simulate_input("@invitee");
    cx.simulate_keystrokes("tab");
    cx.simulate_input(" to plan ");
    cx.simulate_keystrokes("shift-tab");
    cx.simulate_input(":example.org");
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    let typed = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel();
        let field = ws.invite_reason(panel.raw()).expect("the field");
        assert_eq!(field.read(cx).value().as_ref(), " to plan ");
        match ws.panel_model(panel, cx) {
            Some(ModelSnap::Timeline { invite, .. }) => invite.map(|i| (i.chars, i.reason_chars)),
            _ => None,
        }
    });
    assert_eq!(typed, Some((USER.len(), 9)));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(heard(&sent), ["invite room 1 named true: to plan"]);
}
