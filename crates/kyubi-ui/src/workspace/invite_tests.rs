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
use kyubi_matrix::account::avatars::Face;
use kyubi_matrix::account::crypto::{CryptoError, InviteKey};
use kyubi_matrix::account::members::{Candidate, MembersCommand, Mentionable};
use kyubi_matrix::account::rows::{RoomKey, UserKey};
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
            // Two direct chats, and a room with one of the two people in it.
            Command::Members(MembersCommand::Mentionable { room, full, done }) => {
                let (mika, ren, sora) = (person(1, "Mika"), person(2, "Ren"), person(3, "Sora"));
                let people = match room.0 {
                    1 => vec![sora],
                    2 => vec![mika, person(3, "Sora")],
                    3 => vec![ren],
                    _ => Vec::new(),
                };
                let _answered = done.send(Some(Mentionable {
                    people,
                    ..Mentionable::default()
                }));
                if !full {
                    return Ok(());
                }
                "asked the homeserver for members".to_owned()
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

/// Somebody called `name`, whose user ID says nothing of the name.
fn person(key: u64, name: &str) -> Candidate {
    Candidate {
        user: UserKey(key),
        display_name: Some(name.to_owned()),
        user_id: format!("@u{key}:example.org"),
        face: Face::default(),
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
            other => panic!("go to a room first: {other:?}"),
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

/// The dialog of room 1 with two direct chats beside it.
fn chatting(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext, Heard) {
    let sent = Heard::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Inviting {
        acct: AcctId::new_random(),
        heard: Arc::clone(&sent),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        for key in [2, 3] {
            let mut chat = ws.accounts[0].rooms[0].clone();
            (chat.room, chat.direct) = (RoomKey(key), true);
            ws.accounts[0].rooms.push_back(chat);
        }
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    cx.dispatch_action(invite::Open);
    cx.run_until_parked();
    (workspace, cx, sent)
}

/// The names the focused timeline's dialog suggests, the place of the
/// selected one, and what its field holds.
fn suggested(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (Vec<String>, Option<usize>, String) {
    cx.run_until_parked();
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let p = ws.layout.focused_panel().raw();
        let snap = ws.invite_snap(p, cx).expect("the dialog is open");
        let input = ws.invite_input(p).expect("its field");
        let typed = input.read(cx).value().to_string();
        (snap.people, snap.selected, typed)
    })
}

/// The dialog suggests those the account chats with and who are not in the
/// room, from the store alone; a name typed finds them, `enter` puts the
/// person's user ID in the field, and only the next one invites (D498).
#[gpui::test]
fn the_dialog_suggests_people_by_name(cx: &mut TestAppContext) {
    let (workspace, cx, sent) = chatting(cx);
    let names = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        suggested(&workspace, cx),
        (names(&["Mika", "Ren"]), None, String::new()),
        "Sora is in the room, and nobody is selected yet"
    );
    cx.simulate_keystrokes("enter");
    assert_eq!(suggested(&workspace, cx).2, "", "enter alone takes nobody");
    cx.simulate_keystrokes("down down");
    assert_eq!(suggested(&workspace, cx).1, Some(2));
    cx.simulate_keystrokes("up");
    assert_eq!(suggested(&workspace, cx).1, Some(1));
    cx.simulate_input("re");
    assert_eq!(
        suggested(&workspace, cx),
        (names(&["Ren"]), Some(1), "re".to_owned())
    );
    let nobody = |cx: &mut VisualTestContext| {
        workspace.update(cx, |ws, cx| {
            let p = ws.layout.focused_panel().raw();
            let input = ws.invite_input(p).expect("its field");
            let typed = input.read(cx).value();
            let people = ws.invites.people_mut(p).expect("the dialog is open");
            people.finds_nobody(&typed)
        })
    };
    assert!(!nobody(cx));
    cx.simulate_input("x");
    assert!(nobody(cx), "the dialog says that a user ID is needed");
    cx.simulate_keystrokes("backspace");
    cx.simulate_keystrokes("enter");
    assert_eq!(
        suggested(&workspace, cx),
        (vec![], None, "@u2:example.org".to_owned())
    );
    assert_eq!(heard(&sent), [] as [String; 0], "nothing is sent yet");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(heard(&sent), ["invite room 1 named false"]);
}

/// A click on a person puts them in the field, and a user ID finds them as
/// a name does; one who is in the room is not found (D498).
#[gpui::test]
fn a_click_takes_a_suggested_person(cx: &mut TestAppContext) {
    let (workspace, cx, sent) = chatting(cx);
    // A whole user ID selects nobody: `enter` invites it as it stands.
    let finds = [("u1", 1, Some(1)), ("@u2:ex", 1, None), ("sora", 0, None)];
    for (typed, found, selected) in finds {
        cx.simulate_keystrokes("secondary-a backspace");
        cx.simulate_input(typed);
        let (people, at, _) = suggested(&workspace, cx);
        assert_eq!((people.len(), at), (found, selected), "{typed}");
    }
    cx.simulate_keystrokes("secondary-a backspace");
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let p = workspace.read_with(cx, |ws, _| ws.layout.focused_panel().raw());
    let row = cx.debug_bounds(format!("invitee-{p}-1").leak());
    let at = row.expect("the second person").center();
    cx.simulate_click(at, gpui::Modifiers::default());
    assert_eq!(suggested(&workspace, cx).2, "@u2:example.org");
    assert_eq!(heard(&sent), [] as [String; 0], "nothing is sent yet");
}

/// The action opens the room's timeline first where another panel of the
/// room has the focus, as the member list's button does (D498).
#[gpui::test]
fn the_dialog_opens_from_the_member_list(cx: &mut TestAppContext) {
    let (workspace, cx, _) = chatting(cx);
    cx.simulate_keystrokes("escape");
    cx.dispatch_action(super::members::actions::OpenMembers);
    cx.run_until_parked();
    let kind = |cx: &mut VisualTestContext| {
        workspace.read_with(cx, |ws, _| ws.panel_kind(ws.layout.focused_panel()))
    };
    assert_eq!(kind(cx), super::PanelKind::Members(0, RoomKey(1)));
    cx.dispatch_action(invite::Open);
    cx.run_until_parked();
    assert_eq!(kind(cx), super::PanelKind::Timeline(0, RoomKey(1)));
    assert_eq!(suggested(&workspace, cx).0.len(), 2);
}
