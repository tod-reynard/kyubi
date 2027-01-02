// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the navigator's dialog that creates a room or a space or
//! opens an address (`create_join.rs`, D177), with fake accounts that keep
//! what they are asked: its keys move between its pages and submit, nothing
//! goes out for an empty name or for what is no address, a room is
//! encrypted unless that is turned off, what was made opens and the
//! navigator shows it, a failure is told in the dialog or, once that is
//! closed, in the status line, and nothing typed reaches the snapshot.

use std::sync::{Arc, Mutex};

use gpui::{Entity, Focusable as _, TestAppContext, VisualTestContext};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::layout::{OpenKind, Region};
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command, Tab};
use kyubi_matrix::account::avatars::Face;
use kyubi_matrix::account::links::{LinkCommand, LinkError, LinkOutcome, LinkTarget};
use kyubi_matrix::account::new_room::{CreateError, CreateOutcome, Created, Encrypts, NewRoomKind};
use kyubi_matrix::account::rows::{RoomEntry, RoomKey, SpaceTab};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{AccountInfo, Options, Settings};
use tokio::sync::oneshot;

use super::create_join::{Arriving, CreateJoinSnap, actions as create};
use super::view_tests::workspace_of;
use super::{PanelKind, Workspace};
use crate::settings::SettingsGlobal;
use crate::snapshot::ModelSnap;

/// What a fake account was asked that these tests are about, with the
/// channel its answer goes to.
enum Asked {
    Create(String, NewRoomKind, oneshot::Sender<CreateOutcome>),
    Open(String, bool, oneshot::Sender<LinkOutcome>),
}

type Inbox = Arc<Mutex<Vec<Asked>>>;

struct Keeping {
    acct: AcctId,
    inbox: Inbox,
}

impl AccountHandle for Keeping {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let asked = match command {
            Command::CreateRoom(c) => Asked::Create(c.name, c.kind, c.done),
            Command::Links(LinkCommand::Open {
                href,
                confirmed,
                reason: None,
                own: None,
                done,
            }) => Asked::Open(href, confirmed, done),
            _ => return Ok(()),
        };
        if let Ok(mut inbox) = self.inbox.lock() {
            inbox.push(asked);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A window with `N` accounts and the dialog open for the first.
fn dialog<const N: usize>(
    cx: &mut TestAppContext,
) -> (Entity<Workspace>, [Inbox; N], &mut VisualTestContext) {
    let inboxes: [Inbox; N] = std::array::from_fn(|_| Inbox::default());
    let handles = inboxes
        .iter()
        .map(|inbox| {
            Arc::new(Keeping {
                acct: AcctId::new_random(),
                inbox: Arc::clone(inbox),
            }) as Arc<dyn AccountHandle>
        })
        .collect();
    let (workspace, cx) = workspace_of(cx, handles);
    cx.dispatch_action(create::OpenCreateJoin);
    cx.run_until_parked();
    (workspace, inboxes, cx)
}

fn room(encrypts: Encrypts) -> NewRoomKind {
    NewRoomKind::Room { encrypts }
}

fn made(room: u64, named: bool) -> Created {
    let room = RoomKey(room);
    Created { room, named }
}

/// Takes what the account was asked since the last call.
fn take(inbox: &Inbox) -> Vec<Asked> {
    inbox
        .lock()
        .map_or_else(|_| Vec::new(), |mut all| std::mem::take(&mut *all))
}

/// The dialog, as the navigator's snapshot has it.
fn snap(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<CreateJoinSnap> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.layout
            .panels()
            .into_iter()
            .find_map(|p| match ws.panel_model(p, cx) {
                Some(ModelSnap::Navigator { create, .. }) => create,
                _ => None,
            })
    })
}

/// Types into the page's field, which has the keys.
fn write(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, text: &str) {
    workspace.update_in(cx, |ws, window, cx| {
        let field = ws.create_field().expect("the dialog is open");
        assert!(
            field.read(cx).focus_handle(cx).is_focused(window),
            "the field has the keys"
        );
        field.update(cx, |state, cx| state.set_value(text, window, cx));
    });
    cx.run_until_parked();
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

fn entry(key: u64, space: bool) -> RoomEntry {
    RoomEntry {
        membership: kyubi_matrix::account::rows::Membership::Joined,
        messages: 0,
        notifications: 0,
        room: RoomKey(key),
        name: format!("made {key}"),
        direct: false,
        highlights: 0,
        everyone: 0,
        silent: 0,
        space,
        encrypted: true,
        topic: None,
        face: Face::default(),
        address: "#made:example.org".to_owned(),
        direct_with: Vec::new(),
        latest: None,
    }
}

/// The room the focused panel shows.
fn open_room(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<RoomKey> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_kind(ws.layout.focused_panel()) {
            PanelKind::Timeline(_, room) => Some(room),
            _ => None,
        }
    })
}

/// `tab` and `shift-tab` go along the three pages, each with its own word
/// on the button, an empty name and a text that is no address send nothing,
/// and `escape` closes the dialog and gives the tree its keys back.
#[gpui::test]
fn the_dialogs_keys_move_and_close_and_nothing_empty_is_sent(cx: &mut TestAppContext) {
    let (workspace, [inbox], cx) = dialog(cx);
    let page = |cx: &mut VisualTestContext| {
        let snap = snap(&workspace, cx).expect("the dialog");
        (snap.page, snap.submit)
    };
    assert_eq!(page(cx), ("room", "Create room"));
    press(cx, "enter");
    assert_eq!(snap(&workspace, cx).and_then(|s| s.problem), Some("empty"));
    press(cx, "tab");
    assert_eq!(page(cx), ("space", "Create space"));
    assert_eq!(snap(&workspace, cx).and_then(|s| s.problem), None);
    press(cx, "enter");
    assert_eq!(snap(&workspace, cx).and_then(|s| s.problem), Some("empty"));
    press(cx, "tab");
    assert_eq!(page(cx), ("address", "Join"));
    write(&workspace, cx, "example.org");
    press(cx, "enter");
    assert_eq!(
        snap(&workspace, cx).and_then(|s| s.problem),
        Some("address")
    );
    write(&workspace, cx, "@someone:example.org");
    assert_eq!(page(cx), ("address", "Start a chat"));
    press(cx, "shift-tab");
    assert_eq!(page(cx), ("space", "Create space"));
    assert!(take(&inbox).is_empty(), "nothing was sent");

    press(cx, "escape");
    assert_eq!(snap(&workspace, cx), None);
    let on_the_tree = workspace.update_in(cx, |ws, window, _| ws.read_list_keys(window));
    assert!(on_the_tree.is_some(), "the navigator has its keys back");
}

/// A room is created through the browsed account, encrypted unless that was
/// turned off, with the blanks around its name taken off. It opens, and the
/// navigator selects it once the account lists it.
#[gpui::test]
fn a_new_room_opens_and_is_shown(cx: &mut TestAppContext) {
    let (workspace, [inbox, other], cx) = dialog(cx);
    write(&workspace, cx, "  Garden ");
    let before = snap(&workspace, cx).expect("the dialog");
    assert!(before.encrypted);
    assert_eq!(before.chars, 9, "its length and not its text");
    press(cx, "enter");
    let mut asked = take(&inbox);
    assert_eq!(asked.len(), 1);
    let Some(Asked::Create(name, kind, done)) = asked.pop() else {
        panic!("a creation");
    };
    assert_eq!(name, "Garden");
    assert_eq!(kind, room(Encrypts::Messages));
    assert!(snap(&workspace, cx).is_some_and(|s| s.sending));
    // A second `enter` sends nothing while the first is out.
    press(cx, "enter");
    assert!(take(&inbox).is_empty());

    done.send(Ok(made(77, true))).expect("the dialog waits");
    cx.run_until_parked();
    assert_eq!(snap(&workspace, cx), None);
    assert_eq!(open_room(&workspace, cx), Some(RoomKey(77)));
    workspace.update(cx, |ws, cx| {
        assert_eq!(
            ws.navigator.arriving,
            Some(Arriving::new(0, RoomKey(77), false))
        );
        if let Some(model) = ws.accounts.get_mut(0) {
            model.rooms = [entry(76, false), entry(77, false)].into_iter().collect();
            model.tab_rooms = model.rooms.clone();
            model.tab_rooms_for = Some(Tab::Outside);
        }
        ws.settle_arrival(cx);
        assert_eq!(
            ws.nav_rows().get(ws.nav.selection).map(|row| row.room),
            Some(RoomKey(77))
        );
    });

    cx.dispatch_action(create::OpenCreateJoin);
    cx.run_until_parked();
    write(&workspace, cx, "Open garden");
    press(cx, "secondary-e");
    press(cx, "enter");
    assert!(matches!(
        take(&inbox).as_slice(),
        [Asked::Create(_, kind, _)] if *kind == room(Encrypts::Nothing)
    ));
    assert!(take(&other).is_empty(), "no other account is asked");
}

/// A new space has no timeline to open: the navigator browses its tab once
/// the account lists it.
#[gpui::test]
fn a_new_space_is_browsed(cx: &mut TestAppContext) {
    let (workspace, [inbox], cx) = dialog(cx);
    press(cx, "tab");
    write(&workspace, cx, "Workshop");
    press(cx, "enter");
    let Some(Asked::Create(_, NewRoomKind::Space, done)) = take(&inbox).pop() else {
        panic!("a new space");
    };
    done.send(Ok(made(90, true))).expect("the dialog waits");
    cx.run_until_parked();
    assert_eq!(open_room(&workspace, cx), None);
    workspace.update(cx, |ws, cx| {
        if let Some(model) = ws.accounts.get_mut(0) {
            // Before a sync says what it is.
            model.rooms = std::iter::once(entry(90, false)).collect();
        }
        ws.settle_arrival(cx);
        assert!(ws.navigator.arriving.is_some(), "it is still awaited");
        if let Some(model) = ws.accounts.get_mut(0) {
            model.rooms = std::iter::once(entry(90, true)).collect();
        }
        ws.settle_arrival(cx);
        assert_eq!(ws.nav.tab, Tab::Outside, "its tab is not here yet");
        if let Some(model) = ws.accounts.get_mut(0) {
            model.strip = std::iter::once(SpaceTab {
                space: RoomKey(90),
                name: "Workshop".to_owned(),
                face: Face::default(),
            })
            .collect();
        }
        ws.settle_arrival(cx);
        assert_eq!(ws.nav.tab, Tab::Space(RoomKey(90)));
        assert_eq!(ws.navigator.arriving, None);
    });
}

/// What an address named is shown as a room, and once a sync says that it
/// is a space, by its tab.
#[gpui::test]
fn a_joined_space_is_browsed_once_it_is_known_as_one(cx: &mut TestAppContext) {
    let (workspace, [inbox], cx) = dialog(cx);
    press(cx, "tab");
    press(cx, "tab");
    write(&workspace, cx, "#workshop:example.org");
    press(cx, "enter");
    let Some(Asked::Open(_, true, done)) = take(&inbox).pop() else {
        panic!("a confirmed link");
    };
    done.send(Ok(LinkTarget::Room {
        room: RoomKey(90),
        event: None,
    }))
    .expect("the dialog waits");
    cx.run_until_parked();
    workspace.update(cx, |ws, cx| {
        for space in [false, true] {
            if let Some(model) = ws.accounts.get_mut(0) {
                model.rooms = std::iter::once(entry(90, space)).collect();
                model.tab_rooms = std::iter::once(entry(90, space)).collect();
                model.tab_rooms_for = Some(Tab::Outside);
                if space {
                    model.strip = std::iter::once(SpaceTab {
                        space: RoomKey(90),
                        name: "Workshop".to_owned(),
                        face: Face::default(),
                    })
                    .collect();
                }
            }
            ws.settle_arrival(cx);
            let expected = if space {
                Tab::Space(RoomKey(90))
            } else {
                Tab::Outside
            };
            assert_eq!(ws.nav.tab, expected);
        }
        assert_eq!(ws.navigator.arriving, None);
    });
}

/// An address goes the way of a confirmed link (LA-9), and a failure stays
/// in the dialog with what was typed.
#[gpui::test]
fn an_address_goes_the_way_of_a_link(cx: &mut TestAppContext) {
    let (workspace, [inbox], cx) = dialog(cx);
    press(cx, "tab");
    press(cx, "tab");
    write(&workspace, cx, "#garden:example.org");
    press(cx, "enter");
    let Some(Asked::Open(href, true, done)) = take(&inbox).pop() else {
        panic!("a confirmed link");
    };
    assert_eq!(href, "https://matrix.to/#/#garden:example.org");
    done.send(Err(LinkError::JoinFailed))
        .expect("the dialog waits");
    cx.run_until_parked();
    let after = snap(&workspace, cx).expect("the dialog stays");
    assert_eq!((after.problem, after.sending), (Some("link"), false));
    assert_eq!(after.chars, 19);

    press(cx, "enter");
    let Some(Asked::Open(_, true, done)) = take(&inbox).pop() else {
        panic!("a second try");
    };
    done.send(Ok(LinkTarget::Room {
        room: RoomKey(5),
        event: None,
    }))
    .expect("the dialog waits");
    cx.run_until_parked();
    assert_eq!(snap(&workspace, cx), None);
    assert_eq!(open_room(&workspace, cx), Some(RoomKey(5)));
}

/// Browsing something else closes the dialog and leaves the keys with the
/// navigator; what it sent goes on, and a failure is told in the status
/// line, not in a dialog opened since.
#[gpui::test]
fn an_outcome_reaches_only_the_dialog_that_asked(cx: &mut TestAppContext) {
    let (workspace, [inbox], cx) = dialog(cx);
    write(&workspace, cx, "Garden");
    press(cx, "enter");
    let Some(Asked::Create(_, _, done)) = take(&inbox).pop() else {
        panic!("a creation");
    };
    cx.dispatch_action(crate::accounts::navigator::ShowDirect);
    cx.run_until_parked();
    assert_eq!(snap(&workspace, cx), None);
    let keys = workspace.update_in(cx, |ws, window, _| ws.read_list_keys(window));
    assert!(keys.is_some(), "the navigator has its keys back");
    cx.dispatch_action(create::OpenCreateJoin);
    cx.run_until_parked();
    done.send(Err(CreateError::Unclear)).expect("still awaited");
    cx.run_until_parked();
    let later = snap(&workspace, cx).expect("the later dialog");
    assert_eq!((later.problem, later.sending), (None, false));
    workspace.update(cx, |ws, _| {
        let said = ws.status.as_ref().map(|s| s.text().to_string());
        assert!(said.is_some_and(|s| s.contains("may have created it")));
    });
}

/// An answer that comes after the dialog was closed, or while the user is
/// at work in another panel, opens nothing and leaves the focus where it
/// is: focus moves only on what the user does (D11). The status line says
/// that the room is there.
#[gpui::test]
fn a_late_answer_takes_no_focus(cx: &mut TestAppContext) {
    let (workspace, [inbox, _], cx) = dialog(cx);
    for closed in [true, false] {
        if !closed {
            cx.dispatch_action(create::OpenCreateJoin);
            cx.run_until_parked();
        }
        write(&workspace, cx, "Garden");
        press(cx, "enter");
        let Some(Asked::Create(_, _, done)) = take(&inbox).pop() else {
            panic!("a creation");
        };
        if closed {
            press(cx, "escape");
        }
        workspace.update_in(cx, |ws, window, cx| {
            if let Some(model) = ws.accounts.get_mut(1) {
                model.rooms = std::iter::once(entry(5, false)).collect();
            }
            ws.open_room(1, RoomKey(5), OpenKind::Target, window, cx);
        });
        cx.run_until_parked();
        assert_eq!(open_room(&workspace, cx), Some(RoomKey(5)));
        done.send(Ok(made(77, true))).expect("still awaited");
        cx.run_until_parked();
        assert_eq!(open_room(&workspace, cx), Some(RoomKey(5)));
        assert_eq!(snap(&workspace, cx), None);
        workspace.update(cx, |ws, _| {
            let said = ws.status.as_ref().map(|s| s.text().to_string());
            assert!(said.is_some_and(|s| s.contains("room list")), "{closed}");
        });
    }
}

/// The dialog asks the account it was opened for, which is the browsed one
/// and not the first, and opens the room as that account; a removed account
/// is asked for nothing.
#[gpui::test]
fn the_browsed_account_is_the_one_asked(cx: &mut TestAppContext) {
    let (workspace, [first, second], cx) = dialog(cx);
    press(cx, "escape");
    cx.dispatch_action(crate::accounts::navigator::BrowseAccount { account: 2 });
    cx.dispatch_action(create::OpenCreateJoin);
    cx.run_until_parked();
    write(&workspace, cx, "Garden");
    press(cx, "enter");
    let Some(Asked::Create(_, _, done)) = take(&second).pop() else {
        panic!("the second account creates it");
    };
    assert!(take(&first).is_empty());
    done.send(Ok(made(77, true))).expect("the dialog waits");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        assert!(matches!(
            ws.panel_kind(ws.layout.focused_panel()),
            PanelKind::Timeline(1, RoomKey(77))
        ));
    });

    cx.dispatch_action(create::OpenCreateJoin);
    cx.run_until_parked();
    write(&workspace, cx, "Garden");
    workspace.update(cx, |ws, _| {
        if let Some(model) = ws.accounts.get_mut(1) {
            model.removed = true;
        }
    });
    press(cx, "enter");
    assert!(take(&first).is_empty() && take(&second).is_empty());
    assert_eq!(
        snap(&workspace, cx).and_then(|s| s.problem),
        Some("stopped")
    );
}

/// With no account there is nobody to create a room as.
#[gpui::test]
fn no_account_opens_no_dialog(cx: &mut TestAppContext) {
    let (workspace, [], cx) = dialog::<0>(cx);
    assert_eq!(snap(&workspace, cx), None);
    workspace.update(cx, |ws, _| {
        let said = ws.status.as_ref().map(|s| s.text().to_string());
        assert!(said.is_some_and(|s| s.starts_with("Refused")));
        assert!(ws.layout.root(Region::Centre).is_some());
    });
}

/// Turns `labs.encrypted_state` on for the first account.
pub(super) fn with_labs(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    let thread = std::thread::current().id();
    let dir = format!("kyubi-labs-{}-{thread:?}", std::process::id());
    let dir = std::env::temp_dir().join(dir);
    let _clean = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the config directory");
    let on = r#"{ "labs.encrypted_state": true }"#;
    std::fs::write(dir.join("settings.jsonc"), on).expect("the user file");
    let mut settings = Settings::load(Options {
        config: dir.clone(),
        machine_policy: None,
        env: kyubi_core::network::EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Jsonc,
    })
    .expect("the settings load")
    .with_memory_accounts();
    let _removed = std::fs::remove_dir_all(&dir);
    let acct = workspace.read_with(cx, |ws, _| ws.accounts.first().map(|m| m.acct.to_string()));
    settings.set_account(
        &acct.expect("an account"),
        AccountInfo {
            profile: "default".to_owned(),
            network: NetworkPolicy::Direct,
        },
    );
    cx.update(|_, cx| cx.set_global(SettingsGlobal(settings)));
}

/// A room's name and topic can be encrypted too where `labs.encrypted_state`
/// says so, and only with its messages; it is not chosen by itself. Where the
/// name then didn't go out, the room opens and the user is told (D1093).
#[gpui::test]
fn a_new_rooms_name_is_encrypted_when_asked_for(cx: &mut TestAppContext) {
    let (workspace, [inbox], cx) = dialog(cx);
    let choice = |cx: &mut VisualTestContext| {
        let snap = snap(&workspace, cx).expect("the dialog");
        (snap.encrypted, snap.encrypted_state)
    };
    press(cx, "secondary-shift-e");
    assert_eq!(choice(cx), (true, None), "not offered");
    with_labs(&workspace, cx);
    assert_eq!(choice(cx), (true, Some(false)));
    press(cx, "secondary-shift-e");
    assert_eq!(choice(cx), (true, Some(true)));
    press(cx, "secondary-e");
    assert_eq!(choice(cx), (false, None), "not without its messages");
    press(cx, "secondary-e");
    write(&workspace, cx, "Garden");
    press(cx, "enter");
    let Some(Asked::Create(_, kind, done)) = take(&inbox).pop() else {
        panic!("a creation");
    };
    assert_eq!(kind, room(Encrypts::MessagesAndState));
    done.send(Ok(made(77, false))).expect("the dialog waits");
    cx.run_until_parked();
    assert_eq!(open_room(&workspace, cx), Some(RoomKey(77)));
    let told = workspace.read_with(cx, |ws, _| ws.status.clone());
    assert!(told.is_some_and(|line| line.text().contains("could not be sent encrypted")));
}
