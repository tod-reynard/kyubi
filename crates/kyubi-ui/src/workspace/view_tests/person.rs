// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the person view (`person.rs`) with a fake account: who
//! each way of opening it opens and why the account is told so, that the
//! view follows them until it closes, what its keys do, that a new direct
//! chat is asked about first, and that neither its snapshot nor its labels
//! hold an ID.

use std::sync::{Arc, Mutex};

use gpui::{Context, Entity, Modifiers, TestAppContext, VisualTestContext};
use kyubi_core::device_trust::DeviceTrust;
use kyubi_core::layout::{NodeView, OpenKind, PanelId, Region};
use kyubi_core::membership::JoinRule;
use kyubi_core::person::{Cause, DeviceReads};
use kyubi_feature_api::host::HostRequest;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command};
use kyubi_matrix::account::avatars::Face;
use kyubi_matrix::account::device_blocks::act_name;
use kyubi_matrix::account::downloads::FileKey;
use kyubi_matrix::account::identities::IdentityCommand;
use kyubi_matrix::account::members::{ChatError, MembersCommand, Membership, Power, Role};
use kyubi_matrix::account::person::{
    Asked, CutText, DeviceOf, OtherField, PersonCommand, PersonDetails, PersonEvent, PersonIn,
    PersonRef, ProfileFields, RoleThere, SeenRoom, Verified,
};
use kyubi_matrix::account::previews::{PreviewAnswer, PreviewKey};
use kyubi_matrix::account::reach::{OwnAsked, ReachStep};
use kyubi_matrix::account::reporting::Subject;
use kyubi_matrix::account::rows::{Keys, RoomKey, RowKey, TimelineRow, UserKey};
use kyubi_matrix::account::spaces::SpaceRef;
use kyubi_matrix::storage::AcctId;

use super::super::person::actions as person;
use super::super::row_actions::TimelineUi;
use super::super::{PanelKind, Workspace};
use super::{message_row, workspace_of};
use crate::snapshot::ModelSnap;

/// Whom the tests look at: user 5 in room 1.
pub(super) const HANA: PersonIn = PersonIn {
    room: RoomKey(1),
    user: UserKey(5),
};

/// What the fake heard, written out.
pub(super) type Heard = Arc<Mutex<Vec<String>>>;

/// An actor that records what a person view asks, has no direct chat with
/// anybody, and starts one in room 8.
struct Knowing {
    acct: AcctId,
    heard: Heard,
    /// The question it has where user 5 is an account of the user's own.
    own: Option<OwnAsked>,
}

fn why(cause: Cause) -> &'static str {
    match cause {
        Cause::Opened => "opened",
        Cause::Refreshed => "refreshed",
        Cause::Restored => "restored",
        Cause::KeysAsked => "keys",
    }
}

impl AccountHandle for Knowing {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let said = match command {
            Command::Person(PersonCommand::Open { person, cause }) => {
                format!("open {} {}", person.user.0, why(cause))
            }
            Command::Person(PersonCommand::Ask { person, cause }) => {
                format!("ask {} {}", person.user.0, why(cause))
            }
            Command::Person(PersonCommand::Close { person }) => format!("close {}", person.user.0),
            Command::Person(PersonCommand::Look { .. }) => "look".to_owned(),
            Command::Person(PersonCommand::EndLook { .. }) => "end look".to_owned(),
            Command::Person(PersonCommand::Block {
                act, id, online, ..
            }) => {
                let online = if online { "" } else { " offline" };
                format!("{} {id}{online}", act_name(act))
            }
            Command::Person(PersonCommand::BlockTurn { id, online, .. }) => {
                let online = if online { "" } else { " offline" };
                format!("block turn {id}{online}")
            }
            Command::Person(PersonCommand::EndBlock { .. }) => "end block".to_owned(),
            Command::Identities(IdentityCommand::BlockPerson { who, act, done }) => {
                let _answered = done.send(Ok(()));
                format!("{} all of {}", act_name(act), who.0)
            }
            Command::Person(PersonCommand::LookAsk { cause, turn, .. }) => {
                let mut said = format!("turn {}", why(cause));
                for (on, what) in [
                    (turn.online, " online"),
                    (turn.rooms, " rooms"),
                    (turn.names, " names"),
                ] {
                    said.push_str(if on { what } else { "" });
                }
                said
            }
            Command::Members(MembersCommand::OpenChat { member, done }) => {
                let _answered = done.send(Err(ChatError::NoChat(self.own)));
                format!("chat {}", member.0)
            }
            Command::Members(MembersCommand::StartChat { member, own, done }) => {
                let _answered = done.send(if own == self.own {
                    Ok(RoomKey(8))
                } else {
                    Err(ChatError::NoChat(self.own))
                });
                format!("start {}", member.0)
            }
            Command::RequestMemberVerification { user, .. } => format!("verify {}", user.0),
            Command::ViewImage { file, .. } => format!("view {}", file.0),
            Command::LoadAvatars { asks } => {
                let wants: Vec<String> = asks
                    .iter()
                    .filter(|ask| ask.anew)
                    .map(|ask| ask.want.avatar.0.to_string())
                    .collect();
                if wants.is_empty() {
                    return Ok(());
                }
                format!("pictures {}", wants.join(" "))
            }
            Command::LoadPreviews { wants } => {
                // What the media rules decide on is not the view's to ask.
                let clicked: Vec<String> = wants
                    .iter()
                    .filter(|want| want.clicked)
                    .map(|want| want.preview.0.to_string())
                    .collect();
                if clicked.is_empty() {
                    return Ok(());
                }
                format!("load {}", clicked.join(" "))
            }
            Command::Report(report) => {
                let _answered = report.done.send(Ok(()));
                format!(
                    "report {:?} in {}: {}",
                    report.subject, report.room.0, report.reason
                )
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

/// What was heard since the last call.
pub(super) fn said(heard: &Heard) -> Vec<String> {
    heard
        .lock()
        .map_or_else(|_| Vec::new(), |mut h| std::mem::take(&mut *h))
}

pub(super) fn text(text: &str) -> CutText {
    CutText {
        text: text.to_owned(),
        cut: false,
    }
}

/// Room `!<id>:example.org` as an account sees it that calls it `room`, with
/// the person in it.
pub(in crate::workspace) fn seen(id: &str, room: u64, name: &str) -> SeenRoom {
    let keys = Keys::default();
    let full = format!("!{id}:example.org");
    let interned = keys.room(full.as_str().try_into().expect("a room ID"));
    SeenRoom {
        handle: SpaceRef::of(&keys, interned).expect("an interned room"),
        room: RoomKey(room),
        name: name.to_owned(),
        face: Face::default(),
        space: false,
        rule: JoinRule::Invite,
        person: true,
        nick: None,
        role: Some(RoleThere {
            role: Role::User,
            power: Power::Level(0),
            everyone: 0,
        }),
    }
}

pub(in crate::workspace) fn details() -> PersonDetails {
    let mut profile = ProfileFields::default();
    profile.name = Some(text("Hana on tour"));
    profile.status = Some(text("Out for tea"));
    profile.pronouns = Some(text("they/them"));
    profile.bio = Some(text("Likes trains.\nAnd tea."));
    profile.time_zone = Some(text("Asia/Tokyo"));
    profile.others = vec![OtherField {
        name: text("org.example.colour"),
        value: text("@hana:example.org"),
    }];
    let device = |name, id: &str, trust, reads| DeviceOf {
        name: Some(text(name)),
        id: id.to_owned(),
        trust,
        reads,
        this: false,
        facts: super::device_blocks::facts(kyubi_core::person::Trust::Unset),
    };
    PersonDetails {
        who: PersonRef::of("@hana:example.org").expect("a user ID"),
        user_id: "@hana:example.org".to_owned(),
        own: false,
        name: Some("Hana".to_owned()),
        face: Face::default(),
        picture: Some(PreviewKey(3)),
        whole: Some(FileKey(4)),
        banner: None,
        membership: Some(Membership::Joined),
        verified: Verified::No,
        devices: vec![
            device(
                "Kitchen tablet",
                "TABLETID",
                DeviceTrust::Signed,
                DeviceReads::Reads,
            ),
            device(
                "Old phone",
                "PHONEID",
                DeviceTrust::NotSigned,
                DeviceReads::NotSigned,
            ),
        ],
        blocked: Some(false),
        devices_followed: true,
        devices_askable: false,
        devices_asked: Asked::No,
        profile: Some(Arc::new(profile)),
        profile_asked: Asked::Answered,
        rooms: Arc::new(
            (1..=20)
                .map(|room| seen(&format!("r{room}"), room, &format!("room {room:02}")))
                .collect(),
        ),
        mutual_asked: Asked::Answered,
    }
}

/// A window on room 1 with a message of user 5 selected in it.
fn in_room(cx: &mut TestAppContext) -> (Entity<Workspace>, Heard, u64, &mut VisualTestContext) {
    in_room_with(cx, None)
}

/// [`in_room`], with the account's question about user 5 as one of the
/// user's own.
fn in_room_with(
    cx: &mut TestAppContext,
    own: Option<OwnAsked>,
) -> (Entity<Workspace>, Heard, u64, &mut VisualTestContext) {
    let heard = Heard::default();
    let handle = Arc::new(Knowing {
        acct: AcctId::new_random(),
        heard: Arc::clone(&heard),
        own,
    });
    let (workspace, panel, cx) = room_shown(cx, vec![handle]);
    (workspace, heard, panel, cx)
}

/// An account that records what a person view asks.
pub(super) fn knowing(heard: &Heard) -> Arc<dyn AccountHandle> {
    Arc::new(Knowing {
        acct: AcctId::new_random(),
        heard: Arc::clone(heard),
        own: None,
    })
}

/// [`in_room`] with `count` accounts, the room being the first one's.
pub(super) fn in_room_of(
    cx: &mut TestAppContext,
    count: usize,
) -> (Entity<Workspace>, Vec<Heard>, u64, &mut VisualTestContext) {
    let heard: Vec<Heard> = (0..count).map(|_| Heard::default()).collect();
    let (workspace, panel, cx) = room_shown(cx, heard.iter().map(knowing).collect());
    (workspace, heard, panel, cx)
}

/// A window of `accounts` on room 1 of the first, with a message of user 5
/// selected in it.
fn room_shown(
    cx: &mut TestAppContext,
    accounts: Vec<Arc<dyn AccountHandle>>,
) -> (Entity<Workspace>, u64, &mut VisualTestContext) {
    let (workspace, cx) = workspace_of(cx, accounts);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = workspace.update(cx, |ws, cx| {
        say_by(ws, HANA.user, cx);
        let panel = ws.layout.focused_panel().raw();
        ws.timeline_ui.insert(
            panel,
            TimelineUi {
                selected: Some(RowKey(6)),
                ..TimelineUi::default()
            },
        );
        cx.notify();
        panel
    });
    settle(cx);
    (workspace, panel, cx)
}

/// Room 1 holds one message, which `user` sent.
fn say_by(ws: &mut Workspace, user: UserKey, cx: &mut Context<'_, Workspace>) {
    let row = TimelineRow {
        sender: Some(user),
        sender_name: "Hana".to_owned(),
        sender_id: Some("@hana:example.org".into()),
        ..message_row(6, false)
    };
    let diffs = vec![eyeball_im::VectorDiff::Reset {
        values: std::iter::once(row).collect(),
    }];
    let batch = ws.accounts[0].apply_timeline(RoomKey(1), diffs, &[]);
    ws.timeline_batch(0, RoomKey(1), &batch, cx);
}

/// Focuses the panel numbered `raw`.
pub(super) fn to_panel(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, raw: u64) {
    workspace.update_in(cx, |ws, window, cx| {
        let panel = ws.panel_numbered(raw).expect("the panel is open");
        let group = ws.layout.group_of(panel).expect("it is in a group");
        ws.edit(window, cx, |l| l.focus_group(group));
    });
    settle(cx);
}

pub(super) fn settle(cx: &mut VisualTestContext) {
    for _ in 0..2 {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }
    cx.run_until_parked();
}

pub(super) fn tell(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    details: PersonDetails,
) {
    workspace.update(cx, |ws, cx| {
        let event = PersonEvent::Read {
            person: HANA,
            details: Some(Box::new(details)),
        };
        ws.person_event(0, event, cx);
    });
    settle(cx);
}

pub(super) fn focused(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (PanelId, PanelKind) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel();
        (panel, ws.panel_kind(panel))
    })
}

pub(super) fn model(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> ModelSnap {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_model(ws.layout.focused_panel(), cx)
            .expect("the panel has a model")
    })
}

pub(super) fn status(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| {
        let status = workspace.read(cx).status.as_ref();
        status.map(|status| status.text().to_string())
    })
}

/// How many tab groups the centre has.
fn groups(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> usize {
    cx.update(|_, cx| {
        let layout = &workspace.read(cx).layout;
        layout
            .reading_order(Region::Centre)
            .into_iter()
            .filter(|node| matches!(layout.node(*node), Some(NodeView::TabGroup { .. })))
            .count()
    })
}

/// `u` opens the sender of the selected message where any other view opens,
/// to the right of a lone tab group, and the account is told that they were
/// opened. Opened again they are only focused, and the account is told once
/// their view closes.
#[gpui::test]
fn a_person_is_followed_while_a_view_shows_them(cx: &mut TestAppContext) {
    let (workspace, heard, timeline, cx) = in_room(cx);
    let before = groups(&workspace, cx);
    cx.simulate_keystrokes("u");
    settle(cx);
    let (panel, kind) = focused(&workspace, cx);
    assert_eq!(kind, PanelKind::Person(0, HANA));
    assert_eq!(said(&heard), ["open 5 opened"]);
    assert_eq!(groups(&workspace, cx), before + 1);
    tell(&workspace, cx, details());

    for key in ["u", "shift-u"] {
        to_panel(&workspace, cx, timeline);
        cx.simulate_keystrokes(key);
        settle(cx);
        assert_eq!(focused(&workspace, cx).0, panel, "{key}");
        assert_eq!(groups(&workspace, cx), before + 1, "{key}");
    }
    assert_eq!(said(&heard), Vec::<String>::new());
    workspace.update_in(cx, |ws, window, cx| ws.edit(window, cx, |l| l.close(panel)));
    settle(cx);
    assert_eq!(said(&heard), ["close 5"]);
}

/// Beside a second tab group, `u` makes a tab of it and `shift-u` a group of
/// its own.
#[gpui::test]
fn a_person_opens_as_a_tab_or_as_a_split(cx: &mut TestAppContext) {
    let (workspace, _heard, timeline, cx) = in_room(cx);
    cx.simulate_keystrokes("u");
    settle(cx);
    let before = groups(&workspace, cx);
    for (user, key, more) in [(6, "u", 0), (7, "shift-u", 1)] {
        to_panel(&workspace, cx, timeline);
        workspace.update(cx, |ws, cx| say_by(ws, UserKey(user), cx));
        settle(cx);
        cx.simulate_keystrokes(key);
        settle(cx);
        let person = PersonIn {
            user: UserKey(user),
            ..HANA
        };
        assert_eq!(focused(&workspace, cx).1, PanelKind::Person(0, person));
        assert_eq!(groups(&workspace, cx), before + more, "{key}");
    }
}

/// A click on a message's avatar, its sender's name or their ID opens them,
/// and selects no other message.
#[gpui::test]
fn a_click_on_a_name_or_an_avatar_opens_the_sender(cx: &mut TestAppContext) {
    let (workspace, _heard, timeline, cx) = in_room(cx);
    for part in ["avatar", "name", "user-id"] {
        to_panel(&workspace, cx, timeline);
        workspace.update(cx, |ws, _| {
            if let Some(ui) = ws.timeline_ui.get_mut(&timeline) {
                ui.selected = None;
            }
        });
        let selector = format!("row-{timeline}-6-{part}").leak();
        let at = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("the {part} is drawn"));
        cx.simulate_click(at.center(), Modifiers::default());
        settle(cx);
        assert_eq!(focused(&workspace, cx).1, PanelKind::Person(0, HANA));
        let selected = workspace.update(cx, |ws, _| ws.timeline_ui[&timeline].selected);
        assert_eq!(selected, None, "the {part} is not the message");
    }
}

/// The snapshot says who they are and what each device can read, and holds
/// no ID, nor does a label or an accessibility ID; the user ID is copied.
#[gpui::test]
fn a_persons_ids_are_drawn_and_copied_and_nowhere_else(cx: &mut TestAppContext) {
    let (workspace, _heard, _, cx) = in_room(cx);
    cx.simulate_keystrokes("u");
    settle(cx);
    tell(&workspace, cx, details());
    cx.dispatch_action(person::ToggleFields);
    settle(cx);
    let written = format!("{:?}", model(&workspace, cx));
    for word in [
        "Hana on tour",
        "Out for tea",
        "they/them",
        "Likes trains.",
        "Kitchen tablet",
        "not_signed",
        "room 20",
        "other_fields: 1",
        "fields_open: true",
    ] {
        assert!(written.contains(word), "{word} in {written}");
    }
    let secret = ["example.org", "TABLETID", "PHONEID", "org.example"];
    for id in secret {
        assert!(!written.contains(id), "{id} in {written}");
        assert!(!format!("{:?}", details()).contains(id), "{id} is logged");
    }
    let title = workspace.update(cx, |ws, _| ws.panel_title(ws.layout.focused_panel()));
    assert!(title.starts_with("Profile of Hana - "), "{title}");

    cx.simulate_keystrokes("y");
    settle(cx);
    let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text()));
    assert_eq!(copied.as_deref(), Some("@hana:example.org"));
}

/// Under `all-devices` every device reads what is sent. One that its owner
/// did not confirm says so beside that, and is not drawn as one that
/// somebody vouches for (D1300).
#[gpui::test]
fn a_device_that_reads_says_who_vouches_for_it(cx: &mut TestAppContext) {
    let (workspace, _heard, _, cx) = in_room(cx);
    cx.simulate_keystrokes("u");
    settle(cx);
    let mut read = details();
    for device in &mut read.devices {
        device.reads = DeviceReads::Reads;
    }
    tell(&workspace, cx, read);
    let ModelSnap::Person { devices, .. } = model(&workspace, cx) else {
        panic!("it is the person's view");
    };
    let says = devices.iter().map(|device| (device.trust, device.reads));
    assert_eq!(
        says.collect::<Vec<_>>(),
        [("signed", "reads"), ("not_signed", "reads")]
    );
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let tree = cx.update(|window, _| window.debug_a11y_tree_json());
    let tree = tree.expect("a frame is drawn");
    for line in [
        "Kitchen tablet: Confirmed by its owner. Reads what you send",
        "Old phone: Not confirmed by its owner. Reads what you send",
    ] {
        assert!(tree.contains(line), "{line}");
    }
    for mark in [
        "device-mark-0-Lock-Safe",
        "device-mark-1-ShieldWarning-Careful",
    ] {
        assert!(cx.debug_bounds(mark).is_some(), "{mark}");
    }
}

/// The rooms both are in are walked by key among those drawn, the first ones
/// until all are asked for, and `enter` opens one.
#[gpui::test]
fn a_shared_room_is_opened_by_key(cx: &mut TestAppContext) {
    let (workspace, _heard, _, cx) = in_room(cx);
    cx.simulate_keystrokes("u");
    settle(cx);
    tell(&workspace, cx, details());
    let selected = |cx: &mut VisualTestContext| match model(&workspace, cx) {
        ModelSnap::Person { selected, .. } => selected,
        other => panic!("{other:?}"),
    };
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: select a room first")
    );
    cx.simulate_keystrokes("shift-j shift-j shift-j shift-k");
    settle(cx);
    assert_eq!(selected(cx), Some(2));
    cx.simulate_keystrokes("shift-j ".repeat(20).trim());
    settle(cx);
    assert_eq!(selected(cx), Some(12), "the last one drawn");
    cx.simulate_keystrokes("shift-m shift-j");
    settle(cx);
    assert_eq!(selected(cx), Some(13));
    // Folded again, the selection is not on a room that is not drawn.
    cx.simulate_keystrokes("shift-m");
    settle(cx);
    assert_eq!(selected(cx), None);
    cx.simulate_keystrokes("shift-m enter");
    settle(cx);
    assert_eq!(
        focused(&workspace, cx).1,
        PanelKind::Timeline(0, RoomKey(13))
    );
}

/// `m` asks before a direct chat is created, `escape` drops the question,
/// and only `enter` on it creates the chat, which then opens.
#[gpui::test]
fn a_new_direct_chat_is_asked_about_first(cx: &mut TestAppContext) {
    let (workspace, heard, _, cx) = in_room(cx);
    cx.simulate_keystrokes("u");
    settle(cx);
    tell(&workspace, cx, details());
    said(&heard);
    let asks = |cx: &mut VisualTestContext| {
        matches!(
            model(&workspace, cx),
            ModelSnap::Person { chat: Some(_), .. }
        )
    };
    cx.simulate_keystrokes("m");
    settle(cx);
    assert!(asks(cx));
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert!(!asks(cx));
    assert_eq!(said(&heard), ["chat 5"]);
    cx.simulate_keystrokes("m");
    settle(cx);
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(said(&heard)[..2], ["chat 5", "start 5"]);
    assert_eq!(
        focused(&workspace, cx).1,
        PanelKind::Timeline(0, RoomKey(8))
    );
}

/// A person who is another account of the user's own is named as that in the
/// question, and `enter` alone agrees to it (D821).
#[gpui::test]
fn an_account_of_the_users_own_is_asked_about(cx: &mut TestAppContext) {
    let own = OwnAsked::new(
        AcctId::new_random(),
        HANA.user,
        ReachStep::DirectChat,
        false,
    );
    let (workspace, heard, _, cx) = in_room_with(cx, Some(own));
    cx.simulate_keystrokes("u");
    settle(cx);
    tell(&workspace, cx, details());
    said(&heard);
    cx.simulate_keystrokes("m");
    settle(cx);
    let ModelSnap::Person { chat, .. } = model(&workspace, cx) else {
        unreachable!("the person view has the keys");
    };
    let text = chat.expect("it asks").text;
    assert!(text.contains("is another of your accounts"), "{text}");
    assert!(!text.contains("@hana"), "no identifier in it: {text}");
    assert_eq!(said(&heard), ["chat 5"]);
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(said(&heard)[..1], ["start 5"]);
    assert_eq!(
        focused(&workspace, cx).1,
        PanelKind::Timeline(0, RoomKey(8))
    );
}

/// An account that leaves the window, removed or moved to another profile
/// (D240), leaves nothing behind of the people it showed.
#[gpui::test]
fn an_account_that_leaves_takes_its_people_along(cx: &mut TestAppContext) {
    let (workspace, _, _, cx) = in_room(cx);
    cx.simulate_keystrokes("u");
    settle(cx);
    tell(&workspace, cx, details());
    assert!(workspace.read_with(cx, |ws, _| ws.person.shows_anybody()));
    workspace.update(cx, |ws, cx| {
        ws.empty_slot(0, cx);
        assert!(!ws.person.shows_anybody());
        assert!(!ws.through.holds_anything());
    });
}

/// The profile is asked for again, and the devices only where the account
/// does not keep them up to date; neither while an answer is on its way.
#[gpui::test]
fn asking_again_goes_to_the_account_once(cx: &mut TestAppContext) {
    let (workspace, heard, _, cx) = in_room(cx);
    cx.simulate_keystrokes("u");
    settle(cx);
    cx.simulate_keystrokes("r");
    settle(cx);
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: the person is not read yet")
    );
    tell(&workspace, cx, details());
    said(&heard);
    cx.simulate_keystrokes("r d");
    settle(cx);
    assert_eq!(said(&heard), ["ask 5 refreshed"]);
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: this account keeps their list of devices up to date")
    );
    tell(
        &workspace,
        cx,
        PersonDetails {
            profile_asked: Asked::Running,
            devices_askable: true,
            devices_followed: false,
            ..details()
        },
    );
    cx.simulate_keystrokes("r d");
    settle(cx);
    assert_eq!(said(&heard), ["ask 5 keys"]);
}

/// Opened again after the account did not know them, a person is looked for
/// again; and one the account knows but asked nothing about is asked about.
#[gpui::test]
fn opening_somebody_again_asks_what_was_not_asked(cx: &mut TestAppContext) {
    let (workspace, heard, timeline, cx) = in_room(cx);
    let open = |cx: &mut VisualTestContext| {
        to_panel(&workspace, cx, timeline);
        cx.simulate_keystrokes("u");
        settle(cx);
    };
    open(cx);
    open(cx);
    assert_eq!(said(&heard), ["open 5 opened"], "it is on its way");
    workspace.update(cx, |ws, cx| {
        let event = PersonEvent::Read {
            person: HANA,
            details: None,
        };
        ws.person_event(0, event, cx);
    });
    open(cx);
    assert_eq!(said(&heard), ["open 5 opened"], "looked for again");
    let unasked = PersonDetails {
        profile: None,
        profile_asked: Asked::No,
        ..details()
    };
    tell(&workspace, cx, unasked);
    open(cx);
    assert_eq!(said(&heard), ["ask 5 opened"]);
}

/// What became of the banner, 7, or the picture, 3.
fn preview(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    preview: u64,
    answer: PreviewAnswer,
) {
    let event = AccountEvent::Preview {
        preview: PreviewKey(preview),
        room: HANA.room,
        answer,
    };
    workspace.update(cx, |ws, cx| {
        ws.account_event(0, event, cx);
        cx.notify();
    });
    settle(cx);
}

/// A banner the settings held back, or that did not load, is loaded by its
/// button and by `b`, whether the person has a picture or not; and `v` on a
/// picture held back loads both.
#[gpui::test]
fn a_banner_held_back_is_loaded_by_click_and_by_key(cx: &mut TestAppContext) {
    let (workspace, heard, _, cx) = in_room(cx);
    cx.simulate_keystrokes("u");
    settle(cx);
    let panel = focused(&workspace, cx).0.raw();
    let button = format!("person-{panel}-load-banner").leak();
    let bannered = PersonDetails {
        picture: None,
        whole: None,
        banner: Some(PreviewKey(7)),
        ..details()
    };
    tell(&workspace, cx, bannered.clone());
    said(&heard);
    let offered =
        |cx: &mut VisualTestContext| cx.update(|_, cx| workspace.read(cx).person_offers().banner);
    cx.simulate_keystrokes("b");
    settle(cx);
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: no banner waits to be loaded")
    );
    assert!(!offered(cx));

    preview(&workspace, cx, 7, PreviewAnswer::Held);
    assert!(offered(cx));
    let at = cx.debug_bounds(button).expect("the button is drawn");
    cx.simulate_click(at.center(), Modifiers::default());
    settle(cx);
    assert_eq!(said(&heard), ["load 7"], "by click");
    assert!(!offered(cx), "it is on its way");
    preview(&workspace, cx, 7, PreviewAnswer::Failed);
    cx.simulate_keystrokes("b");
    settle(cx);
    assert_eq!(said(&heard), ["load 7"], "by key");

    let both = PersonDetails {
        picture: Some(PreviewKey(3)),
        whole: Some(FileKey(4)),
        ..bannered
    };
    tell(&workspace, cx, both);
    for held in [3, 7] {
        preview(&workspace, cx, held, PreviewAnswer::Held);
    }
    said(&heard);
    cx.simulate_keystrokes("v");
    settle(cx);
    let mut loaded = said(&heard).join(" ");
    loaded.retain(|c| c.is_ascii_digit());
    assert_eq!(loaded, "37", "both, and the viewer stays closed");
}

/// A report from the view names the person it shows, in the room it was
/// opened from, through the panel's account. It is refused for the
/// account's own user, and while the view asks about a new chat.
#[gpui::test]
fn a_person_is_reported_from_their_view(cx: &mut TestAppContext) {
    let (workspace, heard, _, cx) = in_room(cx);
    cx.simulate_keystrokes("u");
    settle(cx);
    let panel = focused(&workspace, cx).0.raw();
    let report = |cx: &mut VisualTestContext| {
        let opened = workspace.update_in(cx, |ws, window, cx| {
            ws.host_request(HostRequest::ReportSelectedSender, panel, window, cx)
        });
        settle(cx);
        opened.is_ok()
    };
    assert!(!report(cx), "nobody is read yet");
    let own = PersonDetails {
        own: true,
        ..details()
    };
    tell(&workspace, cx, own);
    assert!(!report(cx), "the account's own user");
    tell(&workspace, cx, details());
    cx.simulate_keystrokes("m");
    settle(cx);
    assert!(!report(cx), "the view asks something else");
    cx.simulate_keystrokes("escape");
    settle(cx);
    said(&heard);

    assert!(report(cx));
    workspace.update_in(cx, |ws, window, cx| {
        let input = ws.reason_input(panel).expect("the dialog is open");
        input.update(cx, |state, cx| state.set_value("spam", window, cx));
    });
    cx.dispatch_action(super::super::reporting::actions::Send);
    settle(cx);
    let member = Subject::Member(HANA.user);
    assert_eq!(said(&heard), [format!("report {member:?} in 1: spam")]);
}

/// `v` opens the picture whole in the media viewer, which shows that one
/// alone and saves nothing; and it closes when the picture changes.
#[gpui::test]
fn the_picture_opens_in_the_viewer(cx: &mut TestAppContext) {
    let (workspace, heard, _, cx) = in_room(cx);
    cx.simulate_keystrokes("u");
    settle(cx);
    tell(&workspace, cx, details());
    said(&heard);
    cx.simulate_keystrokes("v");
    settle(cx);
    let viewer = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).snapshot(cx).viewer)
            .map(|v| (v.row, v.nth, v.count))
    };
    assert_eq!(viewer(cx), Some((None, Some(1), 1)));
    assert_eq!(said(&heard), ["view 4"]);
    cx.dispatch_action(super::super::media_viewer::actions::Save);
    settle(cx);
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: only the file of a message can be saved")
    );
    tell(
        &workspace,
        cx,
        PersonDetails {
            whole: Some(FileKey(9)),
            ..details()
        },
    );
    assert_eq!(viewer(cx), None);
}

/// Verifying goes through the panel's account, and neither that nor a
/// message is offered to the account's own user.
#[gpui::test]
fn the_accounts_own_user_is_not_verified_or_written_to(cx: &mut TestAppContext) {
    let (workspace, heard, _, cx) = in_room(cx);
    cx.simulate_keystrokes("u");
    settle(cx);
    tell(
        &workspace,
        cx,
        PersonDetails {
            own: true,
            ..details()
        },
    );
    said(&heard);
    for key in ["m", "shift-v"] {
        cx.simulate_keystrokes(key);
        settle(cx);
        assert_eq!(
            status(&workspace, cx).as_deref(),
            Some("Refused: that is this account"),
            "{key}"
        );
    }
    assert_eq!(said(&heard), Vec::<String>::new());
    tell(&workspace, cx, details());
    cx.simulate_keystrokes("shift-v");
    settle(cx);
    assert_eq!(said(&heard)[0], "verify 5");
    assert_eq!(focused(&workspace, cx).1, PanelKind::Verification(0));
}
