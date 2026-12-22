// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T1a, the send-as check through kyubi-a's actor against the throwaway
//! tuwunel ([accounts-and-crypto.md, Never sending from the wrong account](../../../docs/accounts-and-crypto.md#never-sending-from-the-wrong-account)):
//! a command naming another `acct-id` is refused, `composer.confirm_send =
//! always` asks first, and the confirmed send reaches `peer-a`; neither
//! refused text does.
//!
//! Like `real.rs`, every test is `#[ignore]`d and runs through `just e2e`.

use std::time::Duration;

use kyubi_e2e_peer::Peer;
use kyubi_matrix::account::actor::{AccountHandle as _, Command, SendError, SendOutcome};
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::account::send_as::{SendAs, SendRefusal};
use kyubi_matrix::storage::AcctId;
use serde_json::json;
use tokio::sync::oneshot;

use crate::real::{Kyubi, fixture};

async fn send(
    kyubi: &Kyubi,
    send_as: SendAs,
    room: kyubi_matrix::account::rows::RoomKey,
    body: &str,
) -> SendOutcome {
    let (done, sent) = oneshot::channel();
    kyubi
        .handle
        .command(Command::SendText {
            send_as,
            room,
            body: body.to_owned(),
            done,
        })
        .expect("the actor takes commands");
    sent.await.expect("the actor answers")
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_send_goes_only_as_its_own_account_and_after_the_confirmation() {
    let fixture = fixture();
    // `composer.confirm_send = always` and `composer.markdown = true` in
    // every room.
    let (lookups, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let answer = lookup
                .keys
                .iter()
                .map(|k| match k.as_str() {
                    "composer.confirm_send" => Some(json!("always")),
                    "composer.markdown" => Some(json!(true)),
                    _ => None,
                })
                .collect();
            let _answered = lookup.reply.send(answer);
        }
    });
    let mut kyubi = Kyubi::login_full(
        &fixture,
        "kyubi-a",
        "send-as",
        kyubi_matrix::account::Threading::Off,
        Some(lookups),
    )
    .await;
    let own = kyubi.handle.acct();
    let room = kyubi.open("general").await;
    kyubi
        .until("the timeline to open", |k| !k.rows.is_empty())
        .await;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());

    let other = format!("as another account {stamp}");
    assert!(matches!(
        send(&kyubi, SendAs::new(AcctId::new_random()), room, &other).await,
        Err(SendError::Refused(SendRefusal::NotOwnAccount))
    ));
    let unconfirmed = format!("unconfirmed {stamp}");
    assert!(matches!(
        send(&kyubi, SendAs::new(own), room, &unconfirmed).await,
        Err(SendError::ConfirmSend)
    ));
    // The message hides a word, which its `body` leaves out (D180).
    let typed = format!("confirmed {stamp} ||https://example.org/||");
    let body = format!("confirmed {stamp} [Spoiler]");
    let confirmed = SendAs {
        acct: own,
        confirmed_for: Some(own),
    };
    send(&kyubi, confirmed, room, &typed)
        .await
        .expect("the confirmed message is queued");

    let general = fixture.room("general").expect("the general room");
    let peer = fixture.user("peer-a").expect("peer-a");
    let peer = Peer::login(&fixture.homeserver, &peer.localpart, &peer.password, None)
        .await
        .expect("peer-a logs in");
    peer.wait_for_text(&general.room_id, &body, Duration::from_secs(30))
        .await
        .expect("peer-a reads the confirmed message");
    for refused in [&other, &unconfirmed] {
        assert!(
            peer.wait_for_text(&general.room_id, refused, Duration::from_secs(1))
                .await
                .is_err(),
            "a refused text never reaches the room"
        );
    }
}
