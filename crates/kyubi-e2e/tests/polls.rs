// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T1a, the polls module against the harness homeserver: a scripted peer
//! starts an unstable MSC3381 poll and votes; kyubi's actor carries the
//! poll's related events on its row, and the module's conversion shows the
//! core's tally. kyubi votes, is refused an end it may not make (PL-1),
//! ends the poll once the peer makes it a moderator, a vote after the end
//! does not count, and a poll kyubi starts shows on its own row. The same round in an encrypted room, which
//! would settle Q48, is not here yet (TODO.md, the encrypted poll round).

use kyubi_core::egress::NetworkPolicy;
use kyubi_core::gate::Resolution;
use kyubi_e2e_peer::Peer;
use kyubi_feature_api::registry::{ModuleEntry, Modules};
use kyubi_feature_polls::convert::PollView;
use kyubi_feature_polls::{Create, End, Polls, Vote, create_command, end_command, vote_command};
use kyubi_matrix::account::actor::{AccountHandle as _, Command};
use kyubi_matrix::account::facts::ServerFactsData;
use kyubi_matrix::account::polls::{PollCommand, PollError};
use kyubi_matrix::account::rows::{ContentKind, RoomKey, RowContent, TimelineRow};
use matrix_sdk::ruma::{Int, OwnedEventId, OwnedRoomId};
use serde_json::json;
use tokio::sync::oneshot;

use crate::real::{Kyubi, fixture};

/// The module's resolution on a harness account: the module is client-only,
/// so the server facts change nothing but the policy, which is `direct`.
fn resolution() -> Resolution {
    let modules = Modules::freeze([&Polls as &'static dyn kyubi_feature_api::FeatureModule]);
    let facts = ServerFactsData {
        versions: Vec::new(),
        flags: Vec::new(),
        capabilities: Vec::new(),
        policy: NetworkPolicy::Direct,
    };
    modules
        .resolve(&mut |_m: &ModuleEntry| true, &facts, None)
        .first()
        .expect("one module")
        .1
}

async fn send(
    peer: &Peer,
    room: &OwnedRoomId,
    kind: &str,
    content: serde_json::Value,
) -> OwnedEventId {
    peer.client()
        .get_room(room)
        .expect("the peer is in the room")
        .send_raw(kind, content)
        .await
        .expect("the peer's event is sent")
        .response
        .event_id
}

async fn vote(peer: &Peer, room: &OwnedRoomId, poll: &OwnedEventId, answer: &str) {
    let content = json!({
        "m.relates_to": { "rel_type": "m.reference", "event_id": poll },
        "org.matrix.msc3381.poll.response": { "answers": [answer] },
    });
    let _sent = send(peer, room, "org.matrix.msc3381.poll.response", content).await;
}

/// The poll row with `question`, by the JSON the actor carries.
fn poll_row<'a>(kyubi: &'a Kyubi, question: &str) -> Option<&'a TimelineRow> {
    kyubi.rows.iter().find(|r| {
        matches!(
            r.content,
            RowContent::Typed {
                kind: ContentKind::Poll
            }
        ) && r.json().is_some_and(|j| j.contains(question))
    })
}

/// The view of the poll row with `question`, once its relations arrived.
fn view(kyubi: &Kyubi, question: &str) -> Option<PollView> {
    let row = poll_row(kyubi, question)?;
    row.poll.as_ref()?;
    PollView::of_row(row, row.json()?)
}

fn counts(view: &PollView) -> Vec<Option<usize>> {
    view.answers.iter().map(|a| a.votes).collect()
}

/// Sends a poll command and waits for the actor's answer.
async fn command(
    kyubi: &Kyubi,
    make: impl FnOnce(oneshot::Sender<Result<(), PollError>>) -> PollCommand,
) -> Result<(), PollError> {
    let (done, answer) = oneshot::channel();
    kyubi
        .handle
        .command(Command::Polls(make(done)))
        .expect("the actor takes commands");
    answer.await.expect("the actor answers")
}

/// Rewires a module command's reply so the test can wait for it.
fn with_reply(command: PollCommand, done: oneshot::Sender<Result<(), PollError>>) -> PollCommand {
    match command {
        PollCommand::Respond {
            send_as,
            target,
            room,
            row,
            names,
            answers,
            ..
        } => PollCommand::Respond {
            send_as,
            target,
            room,
            row,
            names,
            answers,
            done,
        },
        PollCommand::End {
            send_as,
            target,
            room,
            row,
            names,
            ..
        } => PollCommand::End {
            send_as,
            target,
            room,
            row,
            names,
            done,
        },
        PollCommand::Create {
            send_as,
            room,
            names,
            question,
            answers,
            kind,
            max_selections,
            ..
        } => PollCommand::Create {
            send_as,
            room,
            names,
            question,
            answers,
            kind,
            max_selections,
            done,
        },
        other @ PollCommand::Room { .. } => other,
    }
}

async fn round() {
    let fixture = fixture();
    let kyubi_user = fixture.user("kyubi-a").expect("kyubi-a");
    let kyubi_id = kyubi_user.user_id.clone();
    // A fresh user per run, so a second run on one server starts clean.
    let tag = format!(
        "{}-{}",
        fixture.run_id,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos())
    );
    let peer = Peer::register(
        &fixture.homeserver,
        &format!("poller-{tag}"),
        "synthetic-password",
        &fixture.registration_token,
        None,
    )
    .await
    .expect("the peer registers through the token stage");
    let name = format!("polls-{tag}");
    let room_id = peer
        .create_room(&name, std::slice::from_ref(&kyubi_id))
        .await
        .expect("peer-a creates the room");
    let mut kyubi = Kyubi::login_as(&fixture, "kyubi-a", &name).await;
    kyubi
        .until("the invite in the room list", |k| {
            k.rooms.iter().any(|e| e.name == name)
        })
        .await;
    let room: RoomKey = kyubi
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
        .expect("kyubi-a joins");
    kyubi.open(&name).await;
    // What the module's account hook sends where it resolves active.
    kyubi
        .handle
        .command(Command::Polls(PollCommand::Room { room, active: true }))
        .expect("the actor takes commands");

    // The peer starts a poll once it sees kyubi-a joined, and votes.
    peer.sync_once().await.expect("peer-a syncs");
    let question = format!("Lunch {}?", fixture.run_id);
    let start = json!({
        "org.matrix.msc3381.poll.start": {
            "question": { "org.matrix.msc1767.text": question },
            "kind": "org.matrix.msc3381.poll.disclosed",
            "max_selections": 1,
            "answers": [
                { "id": "pizza", "org.matrix.msc1767.text": "Pizza" },
                { "id": "soup", "org.matrix.msc1767.text": "Soup" },
            ],
        },
        "org.matrix.msc1767.text": question,
    });
    let poll = send(&peer, &room_id, "org.matrix.msc3381.poll.start", start).await;
    kyubi
        .until("the poll's row, decrypted", |k| {
            poll_row(k, &question).is_some()
        })
        .await;
    vote(&peer, &room_id, &poll, "pizza").await;
    kyubi
        .until("the peer's vote on the poll's row", |k| {
            view(k, &question).is_some_and(|v| counts(&v) == [Some(1), Some(0)])
        })
        .await;
    let row = poll_row(&kyubi, &question).expect("the poll row").key;
    let shown = view(&kyubi, &question).expect("a view");
    assert!(!shown.closed && !shown.voted && !shown.may_end);

    // kyubi-a votes through the module's action.
    let resolution = resolution();
    let action = Vote {
        row: row.0,
        answer: "soup".to_owned(),
    };
    let made =
        vote_command(&action, kyubi.handle.acct(), Some(room), resolution).expect("a command");
    command(&kyubi, |done| with_reply(made, done))
        .await
        .expect("the vote is queued");
    kyubi
        .until("kyubi-a's own vote", |k| {
            view(k, &question).is_some_and(|v| v.voted && counts(&v) == [Some(1), Some(1)])
        })
        .await;

    // Not the creator and no moderator: refused, nothing sent (PL-1).
    let made = end_command(
        &End { row: row.0 },
        kyubi.handle.acct(),
        Some(room),
        resolution,
    )
    .expect("a command");
    let refused = command(&kyubi, |done| with_reply(made, done)).await;
    assert!(matches!(refused, Err(PollError::NotAllowed)), "{refused:?}");

    // The peer makes kyubi-a a moderator; kyubi-a ends the poll.
    peer.client()
        .get_room(&room_id)
        .expect("the room")
        .update_power_levels(vec![(&kyubi_id, Int::from(50))])
        .await
        .expect("peer-a raises kyubi-a");
    kyubi
        .until("kyubi-a may end the poll", |k| {
            view(k, &question).is_some_and(|v| v.may_end)
        })
        .await;
    let made = end_command(
        &End { row: row.0 },
        kyubi.handle.acct(),
        Some(room),
        resolution,
    )
    .expect("a command");
    command(&kyubi, |done| with_reply(made, done))
        .await
        .expect("the end is queued");
    kyubi
        .until("the poll closed", |k| {
            view(k, &question).is_some_and(|v| v.closed)
        })
        .await;

    // A late vote changes nothing (PL-9).
    vote(&peer, &room_id, &poll, "soup").await;
    kyubi
        .until("the late vote among the poll's relations", |k| {
            poll_row(k, &question)
                .and_then(|r| r.poll.as_ref())
                .is_some_and(|p| p.responses.len() == 3)
        })
        .await;
    let closed = view(&kyubi, &question).expect("a view");
    assert_eq!(counts(&closed), [Some(1), Some(1)]);
    assert!(closed.complete, "every relation was back-filled");

    // kyubi-a starts a poll of its own; its row shows it once echoed.
    let own_question = format!("Tea {}?", fixture.run_id);
    let create = Create {
        question: own_question.clone(),
        answers: vec!["Yes".to_owned(), "No".to_owned()],
        undisclosed: false,
        max_selections: 1,
    };
    let made =
        create_command(&create, kyubi.handle.acct(), Some(room), resolution).expect("a command");
    command(&kyubi, |done| with_reply(made, done))
        .await
        .expect("the poll is queued");
    kyubi
        .until("kyubi-a's own poll", |k| {
            view(k, &own_question).is_some_and(|v| !v.closed && v.may_end && v.answers.len() == 2)
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_poll_is_tallied_voted_on_and_ended() {
    round().await;
}
