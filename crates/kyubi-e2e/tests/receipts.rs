// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T1a, automatic read receipts against the throwaway tuwunel (D11, D61;
//! ui-and-keyboard.md, Focus rules): kyubi-a's actor sends a read receipt
//! only under the core's `ReceiptPermit`, which `receipt_permit` issues
//! only for the focused panel at its tail in an active window. `peer-a`
//! makes a room, invites kyubi-a and sends a message; the receipt is made
//! public through the room-scope lookup of `privacy.receipts.public`, so
//! the peer can see it. While no permit is issued the peer sees no receipt
//! of kyubi-a's; once the focused panel's permit is sent, it sees one on
//! its message.
//!
//! Like `real.rs`, every test is `#[ignore]`d and runs through `just e2e`.

use std::time::Duration;

use kyubi_core::layout::AcctRef;
use kyubi_core::send::{FocusFacts, PanelContext, ReceiptKind, receipt_permit};
use kyubi_e2e_peer::Peer;
use kyubi_matrix::account::actor::{AccountHandle as _, Command};
use kyubi_matrix::account::receipts::ReceiptCommand;
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::account::rows::RowContent;
use matrix_sdk::ruma::events::receipt::{ReceiptThread, ReceiptType};
use matrix_sdk::ruma::{OwnedEventId, RoomId, UserId};
use serde_json::json;
use tokio::sync::oneshot;

use crate::real::{Kyubi, fixture};

/// The event kyubi-a's public read receipt in `room` points at, as `peer`
/// sees it after one sync.
async fn receipt_of(peer: &Peer, room: &RoomId, user: &UserId) -> Option<OwnedEventId> {
    peer.sync_once().await.expect("the peer syncs");
    let room = peer.client().get_room(room)?;
    room.load_user_receipt(ReceiptType::Read, &ReceiptThread::Unthreaded, user)
        .await
        .ok()
        .flatten()
        .map(|(event, _)| event)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_read_receipt_goes_only_from_the_focused_panel_at_its_tail() {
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
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let name = format!("receipts-{}-{stamp}", fixture.run_id);
    let room_id = peer
        .create_room(&name, std::slice::from_ref(&kyubi_id))
        .await
        .expect("peer-a creates the room");

    // Public receipts in every room, so the peer sees kyubi-a's.
    let (lookups, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let answer = lookup
                .keys
                .iter()
                .map(|k| (k == "privacy.receipts.public").then(|| json!(true)))
                .collect();
            let _answered = lookup.reply.send(answer);
        }
    });
    let mut kyubi = Kyubi::login_full(
        &fixture,
        "kyubi-a",
        "receipts",
        kyubi_matrix::account::Threading::Off,
        Some(lookups),
    )
    .await;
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
    let body = format!("read me {stamp}");
    peer.sync_once().await.expect("the peer syncs");
    let event = peer.send_text(&room_id, &body).await.expect("peer-a sends");
    kyubi
        .until("the peer's message in kyubi's rows", |k| {
            k.rows
                .iter()
                .any(|r| matches!(&r.content, RowContent::Message { body: b } if *b == body))
        })
        .await;

    // The panel of kyubi-a (the layout's first account) on the room's
    // main timeline.
    let panel = PanelContext {
        account: AcctRef::new(1),
        room: room.0,
        thread: None,
    };
    let focused = FocusFacts {
        panel: Some(panel),
        composer_focused: false,
        draft_nonempty: false,
        at_tail: true,
        window_active: true,
    };
    // Unfocused, scrolled up, the window inactive: no permit, so nothing
    // can be sent, and the timeline sends nothing of its own.
    for facts in [
        FocusFacts {
            panel: None,
            ..focused
        },
        FocusFacts {
            at_tail: false,
            ..focused
        },
        FocusFacts {
            window_active: false,
            ..focused
        },
    ] {
        assert!(receipt_permit(facts, panel, ReceiptKind::Read).is_none());
    }
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_ne!(
        receipt_of(&peer, &room_id, &kyubi_id).await,
        Some(event.clone()),
        "no receipt without a permit"
    );

    let permit = receipt_permit(focused, panel, ReceiptKind::Read).expect("a permit");
    kyubi
        .handle
        .command(Command::Receipts(ReceiptCommand::Permitted(permit)))
        .expect("the actor takes commands");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    loop {
        if receipt_of(&peer, &room_id, &kyubi_id).await.as_ref() == Some(&event) {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the peer sees kyubi-a's receipt on its message"
        );
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}
