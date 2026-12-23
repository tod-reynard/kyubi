// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T1a, previews of rooms the account is not in, against the throwaway
//! tuwunel
//! ([ui-and-keyboard.md, Reading a room before joining](../../../docs/ui-and-keyboard.md#reading-a-room-before-joining);
//! D730, D731): kyubi's account reads a room that is open to everyone and
//! joins it, and gets no message of one that is not. What the homeserver
//! says of the account's membership is asked of the room's owner.
//!
//! Like `real.rs`, every test is `#[ignore]`d and runs through `just e2e`.

use eyeball_im::Vector;
use kyubi_core::room_preview::{Act, Says};
use kyubi_e2e_peer::Peer;
use kyubi_matrix::account::actor::{AccountHandle as _, Command};
use kyubi_matrix::account::focused::FocusEvent;
use kyubi_matrix::account::room_preview::{PreviewCommand, PreviewOf, PreviewState};
use kyubi_matrix::account::rows::{RowContent, TimelineRow};
use matrix_sdk::ruma::OwnedRoomId;
use matrix_sdk::ruma::api::client::room::create_room::v3::{Request as CreateRoom, RoomPreset};
use matrix_sdk::ruma::events::InitialStateEvent;
use matrix_sdk::ruma::events::room::history_visibility::{
    HistoryVisibility, RoomHistoryVisibilityEventContent,
};
use tokio::sync::oneshot;

use super::real::{Kyubi, fixture};

/// What the messages of a preview say, oldest first, from the updates
/// kyubi's actor sent for it.
fn said(kyubi: &Kyubi, preview: u64) -> Vec<String> {
    let mut held: Vector<TimelineRow> = Vector::new();
    for event in &kyubi.focused {
        match event {
            FocusEvent::Rows { focus, rows, .. } if *focus == preview => {
                held = rows.iter().cloned().collect();
            }
            FocusEvent::Timeline { focus, diffs, .. } if *focus == preview => {
                for diff in diffs.iter().cloned() {
                    diff.apply(&mut held);
                }
            }
            _ => {}
        }
    }
    held.iter()
        .filter_map(|row| match &row.content {
            RowContent::Message { body, .. } => Some(body.clone()),
            _ => None,
        })
        .collect()
}

/// How the preview stood last.
fn state(kyubi: &Kyubi, preview: u64) -> Option<&PreviewState> {
    kyubi.previews.iter().rev().find(|s| s.preview == preview)
}

/// A public room of `owner`'s whose history `visibility` says who may read,
/// with `messages` in it.
async fn room(
    owner: &Peer,
    name: &str,
    visibility: HistoryVisibility,
    messages: usize,
) -> OwnedRoomId {
    let mut create = CreateRoom::new();
    create.name = Some(name.to_owned());
    create.preset = Some(RoomPreset::PublicChat);
    create.initial_state = vec![
        InitialStateEvent::with_empty_state_key(RoomHistoryVisibilityEventContent::new(visibility))
            .to_raw_any(),
    ];
    let room = owner
        .client()
        .create_room(create)
        .await
        .expect("the owner creates the room")
        .room_id()
        .to_owned();
    for n in 1..=messages {
        owner
            .send_text(&room, &format!("message {n}"))
            .await
            .expect("the owner writes");
    }
    room
}

/// How many people the homeserver has in the room or on their way.
async fn members(owner: &Peer, room: &OwnedRoomId) -> usize {
    use matrix_sdk::ruma::api::client::membership::get_member_events::v3::Request;
    owner
        .client()
        .send(Request::new(room.clone()))
        .await
        .expect("the owner reads the members")
        .chunk
        .len()
}

/// T1a: `peer-a` makes a room everyone may read and writes 30 messages.
/// kyubi-a, who is not in it, sees its name and the newest 20, then the
/// older ones when it asks, and the room's member list does not change. It
/// joins from the preview, and the room is in its list. A room whose
/// history is for members gives its name and no message.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn kyubi_reads_an_open_room_before_it_joins() {
    let fixture = fixture();
    let owner = fixture.user("peer-a").expect("peer-a");
    let owner = Peer::login(&fixture.homeserver, &owner.localpart, &owner.password, None)
        .await
        .expect("peer-a logs in");
    owner.sync_once().await.expect("peer-a syncs");
    let name = format!("open-{}", fixture.run_id);
    let open = room(&owner, &name, HistoryVisibility::WorldReadable, 30).await;
    let closed = room(&owner, "for members", HistoryVisibility::Shared, 1).await;

    let mut a = Kyubi::login_as(&fixture, "kyubi-a", "room-preview").await;
    let preview = async |a: &Kyubi, preview: u64, room: &OwnedRoomId| {
        let (done, found) = oneshot::channel();
        a.handle
            .command(Command::RoomPreview(PreviewCommand::Open {
                preview,
                of: PreviewOf::Link(room.matrix_to_uri().to_string()),
                done,
            }))
            .expect("the actor takes commands");
        let found = found
            .await
            .expect("the actor answers")
            .expect("the homeserver knows the room");
        assert!(!found.joined);
        a.handle
            .command(Command::RoomPreview(PreviewCommand::Show { preview }))
            .expect("the actor takes commands");
    };

    preview(&a, 1, &open).await;
    a.until("the newest messages", |k| {
        said(k, 1).last().is_some_and(|m| m == "message 30")
            && state(k, 1).is_some_and(|s| s.asking.is_none())
    })
    .await;
    let shown = state(&a, 1).expect("the preview says how it stands");
    assert_eq!(shown.says, Says::Shown);
    assert!(shown.older);
    let about = shown.about.as_ref().expect("the summary came");
    assert_eq!(about.name.as_ref(), Some(&name));
    let newest = said(&a, 1).len();
    assert!(newest < 30, "one page is not the whole room");

    a.handle
        .command(Command::RoomPreview(PreviewCommand::Ask {
            preview: 1,
            act: Act::Older,
        }))
        .expect("the actor takes commands");
    a.until("the older messages", |k| said(k, 1).len() == 30)
        .await;
    let all: Vec<String> = (1..=30).map(|n| format!("message {n}")).collect();
    assert_eq!(said(&a, 1), all);
    assert_eq!(members(&owner, &open).await, 1, "reading joins nobody");

    preview(&a, 2, &closed).await;
    a.until("what the second room says", |k| {
        state(k, 2).is_some_and(|s| s.asking.is_none())
    })
    .await;
    assert_eq!(state(&a, 2).map(|s| s.says), Some(Says::MembersOnly));
    assert_eq!(said(&a, 2), Vec::<String>::new());

    let (done, joined) = oneshot::channel();
    a.handle
        .command(Command::RoomPreview(PreviewCommand::Join {
            preview: 1,
            done,
        }))
        .expect("the actor takes commands");
    joined
        .await
        .expect("the actor answers")
        .expect("kyubi-a joins the room it read");
    a.until("the room in kyubi-a's list", |k| {
        k.rooms.iter().any(|e| e.name == name)
    })
    .await;
    assert_eq!(members(&owner, &open).await, 2);
}
