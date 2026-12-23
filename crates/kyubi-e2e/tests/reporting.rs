// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T1a, reports against the throwaway tuwunel
//! ([features-and-mscs.md, Reporting](../../../docs/features-and-mscs.md#reporting)):
//! kyubi-a, in a room with `peer-a`, reports the room (MSC4151), peer-a's
//! message (`/report/{eventId}`) and peer-a as its sender (MSC4260) to its
//! own homeserver through its actor. tuwunel v2.1.0 advertises v1.19 and
//! serves all three endpoints (`src/api/client/report/` at that tag), so
//! each goes on its stable path; the unstable paths and the
//! `M_UNRECOGNIZED` answer are covered by `kyubi-matrix`'s mock-server
//! tests.
//!
//! Like `real.rs`, every test is `#[ignore]`d and runs through `just e2e`.

use kyubi_e2e_peer::Peer;
use kyubi_matrix::account::actor::{AccountHandle as _, Command};
use kyubi_matrix::account::reporting::{ReportCommand, Subject, report_reply};
use kyubi_matrix::account::rows::{RoomKey, RowContent};
use tokio::sync::oneshot;

use crate::real::{Kyubi, fixture};

async fn report(kyubi: &Kyubi, room: RoomKey, subject: Subject, reason: &str) {
    let (done, answer) = report_reply();
    kyubi
        .handle
        .command(Command::Report(ReportCommand {
            room,
            subject,
            reason: reason.to_owned(),
            confirmed: false,
            done,
        }))
        .expect("the actor takes commands");
    let outcome = answer.await.expect("the actor answers");
    assert!(
        outcome.is_ok(),
        "the {} report is taken: {outcome:?}",
        subject.name()
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn kyubi_reports_a_room_a_user_and_an_event_to_tuwunel() {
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
    let name = format!("reports-{}", fixture.run_id);
    let room_id = peer
        .create_room(&name, std::slice::from_ref(&kyubi_id))
        .await
        .expect("peer-a creates the room");
    peer.sync_once().await.expect("peer-a syncs");
    let body = format!("report me {}", fixture.run_id);
    peer.send_text(&room_id, &body)
        .await
        .expect("peer-a sends the message");

    let mut kyubi = Kyubi::login_as(&fixture, "kyubi-a", "reports").await;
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

    report(&kyubi, room, Subject::Room, "a test report of the room").await;
    report(
        &kyubi,
        room,
        Subject::Event(row),
        "a test report of the event",
    )
    .await;
    report(
        &kyubi,
        room,
        Subject::Sender(row),
        "a test report of the sender",
    )
    .await;
    // An event report's reason is optional; an empty one is sent as none.
    report(&kyubi, room, Subject::Event(row), "").await;
}
