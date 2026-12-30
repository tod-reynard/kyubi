// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T1a, pinned events against the throwaway tuwunel
//! ([features-and-mscs.md, Pinned events](../../../docs/features-and-mscs.md#pinned-events)):
//! `peer-a` makes a room, gives kyubi-a the power to change its state and
//! sends a message. kyubi-a pins the message from its live timeline
//! through its own actor (`Room::pin_event`), the peer reads the pinned
//! list back from `m.room.pinned_events`, kyubi-a's pinned-events list
//! (`TimelineFocus::PinnedEvents`) shows the message, the list's entry
//! opens as an event-focused timeline whose rows hold the message as
//! its event (D68, `Command::Focus`), and kyubi-a unpins it from the
//! list.
//!
//! Like `real.rs`, every test is `#[ignore]`d and runs through `just e2e`.

use kyubi_e2e_peer::Peer;
use kyubi_matrix::account::actor::{AccountHandle as _, Command};
use kyubi_matrix::account::focused::{FocusCommand, FocusEvent, FocusTarget};

use kyubi_matrix::account::pins::{PinChange, PinCommand, PinEvent, pin_reply};
use kyubi_matrix::account::rows::{RowContent, TimelineRow};
use matrix_sdk::ruma::Int;
use tokio::sync::oneshot;

use crate::real::{Kyubi, fixture};

/// The rows of the last pinned-events list kyubi's actor sent.
fn listed(kyubi: &Kyubi) -> Vec<TimelineRow> {
    kyubi
        .pins
        .iter()
        .rev()
        .map(|PinEvent::List { rows, .. }| rows.clone())
        .next()
        .unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn kyubi_pins_lists_and_unpins_against_tuwunel() {
    let fixture = fixture();
    let peer_user = fixture.user("peer-a").expect("peer-a");
    let kyubi_id = fixture.user("kyubi-a").expect("kyubi-a").user_id.clone();
    let peer = Peer::login(
        &fixture.homeserver,
        &peer_user.localpart,
        &peer_user.password,
        None,
    )
    .await
    .expect("peer-a logs in");
    // Unique per run, so a run against a reused fixture (`just e2e-up`)
    // finds its own room.
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let name = format!("pins-{}-{stamp}", fixture.run_id);
    let room_id = peer
        .create_room(&name, std::slice::from_ref(&kyubi_id))
        .await
        .expect("peer-a creates the room");
    peer.sync_once().await.expect("peer-a syncs");
    let peer_room = peer
        .client()
        .get_room(&room_id)
        .expect("peer-a is in the room");
    peer_room
        .update_power_levels(vec![(&kyubi_id, Int::from(50))])
        .await
        .expect("peer-a lets kyubi-a send state");
    let body = format!("pin me {}-{stamp}", fixture.run_id);
    let event = peer
        .send_text(&room_id, &body)
        .await
        .expect("peer-a sends the message");

    let mut kyubi = Kyubi::login_as(&fixture, "kyubi-a", "pins").await;
    kyubi
        .until("the invite in the room list", |k| {
            k.rooms.iter().any(|e| e.name == name)
        })
        .await;
    let room = kyubi
        .rooms
        .iter()
        .find(|e| e.name == name)
        .map(|e| e.room)
        .expect("the room is listed");
    let (done, joined) = oneshot::channel();
    kyubi
        .handle
        .command(Command::Join { room, done })
        .expect("the actor takes commands");
    joined
        .await
        .expect("the actor answers")
        .expect("kyubi-a joins the room");
    kyubi.open(&name).await;
    kyubi
        .until("the message in the timeline", |k| {
            k.rows
                .iter()
                .any(|r| matches!(&r.content, RowContent::Message { body: b, .. } if *b == body))
        })
        .await;
    let row = kyubi
        .rows
        .iter()
        .find(|r| matches!(&r.content, RowContent::Message { body: b, .. } if *b == body))
        .map(|r| r.key)
        .expect("the message row");

    // Pin it from the live timeline.
    let (done, answer) = pin_reply();
    kyubi
        .handle
        .command(Command::Pins(PinCommand::Pin {
            room,
            rows: vec![row],
            confirmed: false,
            done,
        }))
        .expect("the actor takes commands");
    assert!(matches!(
        answer.await.expect("the actor answers"),
        Ok(PinChange::Changed)
    ));

    // The peer reads the list back.
    let mut pinned = Vec::new();
    for _ in 0..40 {
        peer.sync_once().await.expect("peer-a syncs");
        pinned = peer_room.pinned_event_ids().unwrap_or_default();
        if !pinned.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    assert_eq!(
        pinned,
        std::slice::from_ref(&event),
        "the message is pinned"
    );

    // kyubi's pinned-events list shows it.
    kyubi
        .handle
        .command(Command::Pins(PinCommand::OpenList { room }))
        .expect("the actor takes commands");
    kyubi
        .until("a pinned list with a row", |k| !listed(k).is_empty())
        .await;
    let kinds: Vec<&str> = listed(&kyubi)
        .iter()
        .map(|r| match &r.content {
            RowContent::Message { .. } => "message",
            RowContent::Undecryptable => "undecryptable",
            _ => "other",
        })
        .collect();
    assert!(
        listed(&kyubi)
            .iter()
            .any(|r| matches!(&r.content, RowContent::Message { body: b, .. } if *b == body)),
        "the pinned list shows the message: {kinds:?}"
    );
    let entry = listed(&kyubi)
        .first()
        .map(|r| r.key)
        .expect("one pinned row");
    assert_ne!(entry, row, "the list's rows are keyed apart");

    // The entry opens as an event-focused timeline (D68): the actor
    // resolves the entry to its event, and the event's row is named.
    kyubi
        .handle
        .command(Command::Focus(FocusCommand::Open {
            room,
            target: FocusTarget::Pinned(entry),
            focus: 77,
        }))
        .expect("the actor takes commands");
    kyubi
        .until("the focused timeline names its event", |k| {
            k.focused.iter().any(|e| match e {
                FocusEvent::Rows {
                    focus: 77,
                    rows,
                    target: Some(at),
                } => rows.iter().any(|r| {
                    r.key == *at
                        && matches!(&r.content, RowContent::Message { body: b, .. } if *b == body)
                }),
                _ => false,
            })
        })
        .await;
    assert!(
        !kyubi
            .focused
            .iter()
            .any(|e| matches!(e, FocusEvent::Failed { .. })),
        "the focused timeline opened"
    );
    kyubi
        .handle
        .command(Command::Focus(FocusCommand::Close { focus: 77 }))
        .expect("the actor takes commands");

    // Unpin it from the list.
    let (done, answer) = pin_reply();
    kyubi
        .handle
        .command(Command::Pins(PinCommand::Unpin {
            room,
            rows: vec![entry],
            confirmed: false,
            done,
        }))
        .expect("the actor takes commands");
    assert!(matches!(
        answer.await.expect("the actor answers"),
        Ok(PinChange::Changed)
    ));
    kyubi
        .until("the pinned list empties", |k| listed(k).is_empty())
        .await;
    kyubi
        .handle
        .command(Command::Pins(PinCommand::CloseList { room }))
        .expect("the actor takes commands");
}
