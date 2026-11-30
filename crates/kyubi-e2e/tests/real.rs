// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T1a, the real-server tier
//! ([testing-and-automation.md](../../../docs/testing-and-automation.md#tiers)):
//! scripted peers against the throwaway tuwunel that `just e2e` starts and
//! seeds. kyubi's own account actor joins these tests once it exists.
//!
//! Every test here is `#[ignore]`d, so `just test` lists it as skipped
//! instead of running it without a server. `just e2e` runs them with
//! `--run-ignored only` and the fixture's path in `KYUBI_E2E_FIXTURE`.
//! Without that variable a test fails; it never passes vacuously.

use std::path::PathBuf;
use std::time::Duration;

use kyubi_e2e_peer::{Fixture, Peer};

fn fixture() -> Fixture {
    let path = std::env::var_os("KYUBI_E2E_FIXTURE")
        .map(PathBuf::from)
        .expect("KYUBI_E2E_FIXTURE should name the fixture file `just e2e` wrote");
    Fixture::load(&path).expect("the fixture file should load")
}

/// A fresh synthetic user for one test, registered through the
/// registration-token stage (Q91).
async fn register(fixture: &Fixture, role: &str) -> Peer {
    let localpart = format!("{role}-{}", fixture.run_id);
    Peer::register(
        &fixture.homeserver,
        &localpart,
        "synthetic-password",
        &fixture.registration_token,
        None,
    )
    .await
    .expect("registration through the token stage should succeed")
}

/// Two peers register, one creates a room and invites the other, the
/// invitee joins and sends, and the creator reads the message back.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn two_peers_exchange_a_message() {
    let fixture = fixture();
    let alice = register(&fixture, "msg-a").await;
    let bob = register(&fixture, "msg-b").await;
    let bob_id = bob.user_id().expect("a registered peer has a user ID");

    let room = alice
        .create_room("exchange", std::slice::from_ref(&bob_id))
        .await
        .expect("room creation should succeed");
    bob.join(&room).await.expect("the invitee should join");
    let body = format!("hello from msg-b {}", fixture.run_id);
    let sent = bob
        .send_text(&room, &body)
        .await
        .expect("send should succeed");

    let (seen, sender) = alice
        .wait_for_text(&room, &body, Duration::from_secs(20))
        .await
        .expect("the creator should see the message");
    assert_eq!(seen, sent);
    assert_eq!(sender, bob_id);
}

/// A seeded peer logs in with its password and finds the seeded message
/// room, and a message sent there reaches the other seeded peer.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn seeded_peers_share_the_general_room() {
    let fixture = fixture();
    let room = fixture
        .room("general")
        .expect("the default scenario has a general room");
    let login = |role: &str| {
        let user = fixture.user(role).expect("the role is seeded");
        Peer::login(&fixture.homeserver, &user.localpart, &user.password, None)
    };
    let a = login("peer-a").await.expect("peer-a should log in");
    let b = login("peer-b").await.expect("peer-b should log in");
    a.sync_once().await.expect("peer-a should sync");
    let body = format!("seeded hello {}", fixture.run_id);
    a.send_text(&room.room_id, &body)
        .await
        .expect("peer-a should send in general");
    let (_, sender) = b
        .wait_for_text(&room.room_id, &body, Duration::from_secs(20))
        .await
        .expect("peer-b should see the message");
    assert_eq!(Some(sender), a.user_id());
}

/// Q7 for tuwunel: a client built with `VersionBuilder::Discover`, as kyubi
/// builds its own (D13), gets a simplified sliding-sync response whose list
/// carries a room the user just created.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn simplified_sliding_sync_lists_a_new_room() {
    let fixture = fixture();
    let peer = register(&fixture, "ss-a").await;
    let room = peer
        .create_room("sliding", &[])
        .await
        .expect("room creation should succeed");
    let rooms = peer
        .sliding_sync_rooms()
        .await
        .expect("a simplified sliding-sync request should succeed");
    assert!(
        rooms.contains(&room),
        "the sliding-sync response should carry the new room"
    );
}
