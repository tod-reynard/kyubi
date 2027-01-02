// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T1a, the polls module against the harness homeserver: a scripted peer
//! starts an unstable MSC3381 poll and votes; kyubi's actor carries the
//! poll's related events on its row, and the module's conversion shows the
//! core's tally. kyubi votes, is refused an end it may not make (PL-1),
//! ends the poll once the peer makes it a moderator, a vote after the end
//! does not count, and a poll kyubi starts shows on its own row, where it
//! votes for both answers of a poll of two selections, one toggle at a
//! time, then takes both back with two toggles in quick succession, the
//! second starting from the ballot the first queued. Each of the
//! account's own responses comes back through its own sync carrying the
//! transaction it was sent under. A poll started in a thread shows its tally in the thread's
//! timeline and takes a vote there. The same round runs in an encrypted
//! room, where the row's JSON is the decrypted event (Q48).

use kyubi_core::egress::NetworkPolicy;
use kyubi_core::gate::Resolution;
use kyubi_e2e_peer::Peer;
use kyubi_feature_api::registry::{ModuleEntry, Modules};
use kyubi_feature_polls::convert::PollView;
use kyubi_feature_polls::{Create, End, Polls, Vote, create_command, end_command, vote_command};
use kyubi_matrix::account::actor::{AccountHandle as _, Command};
use kyubi_matrix::account::facts::ServerFactsData;
use kyubi_matrix::account::poll_start::AnswerRef;
use kyubi_matrix::account::polls::{PollCommand, PollError, PollNames};
use kyubi_matrix::account::rows::{ContentKind, RoomKey, RowContent, TimelineRow};
use kyubi_matrix::account::send_as::{SendAs, Target};
use kyubi_matrix::account::threads::{ThreadCommand, ThreadEvent, ThreadKey};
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
            thread,
            row,
            names,
            answer,
            ..
        } => PollCommand::Respond {
            send_as,
            target,
            room,
            thread,
            row,
            names,
            answer,
            done,
        },
        PollCommand::End {
            send_as,
            target,
            room,
            thread,
            row,
            names,
            ..
        } => PollCommand::End {
            send_as,
            target,
            room,
            thread,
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

/// The room a round runs in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RoomKind {
    /// Unencrypted, with the fixture's `kyubi-a`.
    Plain,
    /// Encrypted, with a user the round registers, so that kyubi's login is
    /// the one that bootstraps its cross-signing identity. The peer
    /// bootstraps its own: under kyubi's MSC4153 defaults
    /// (`IdentityBasedStrategy` to send, `CrossSignedOrLegacy` to receive,
    /// accounts-and-crypto.md) kyubi neither shares a room key with nor
    /// accepts one from a device its owner never cross-signed, which is why
    /// the round failed with a peer that had no identity (TODO.md, the
    /// encrypted poll round, 2026-12-03 and 2026-12-06).
    Encrypted,
}

async fn round(kind: RoomKind) {
    let fixture = fixture();
    let fresh = match kind {
        RoomKind::Plain => None,
        RoomKind::Encrypted => Some(crate::e2ee::new_user(&fixture, "pollee").await),
    };
    let (kyubi_id, localpart, password) = if let Some(user) = &fresh {
        (
            user.user_id.clone(),
            user.localpart.clone(),
            user.password.clone(),
        )
    } else {
        let user = fixture.user("kyubi-a").expect("kyubi-a");
        (
            user.user_id.clone(),
            user.localpart.clone(),
            user.password.clone(),
        )
    };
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
    let room_id = match kind {
        RoomKind::Plain => peer
            .create_room(&name, std::slice::from_ref(&kyubi_id))
            .await
            .expect("peer-a creates the room"),
        RoomKind::Encrypted => {
            peer.bootstrap_cross_signing("synthetic-password")
                .await
                .expect("the peer bootstraps cross-signing");
            peer.create_encrypted_room(&name, std::slice::from_ref(&kyubi_id))
                .await
                .expect("the peer creates the encrypted room")
        }
    };
    let mut kyubi = Kyubi::login_credentials(
        &fixture,
        &localpart,
        &password,
        &name,
        kyubi_matrix::account::Threading::Off,
        None,
    )
    .await;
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
    let echoes = OwnEchoes::watch(&kyubi, &room_id, &kyubi_id);
    // What the module's account hook sends where it resolves active.
    kyubi
        .handle
        .command(Command::Polls(PollCommand::Room { room, active: true }))
        .expect("the actor takes commands");
    kyubi
        .handle
        .command(Command::FetchTimelines)
        .expect("the actor takes commands");

    // In the encrypted room kyubi sends first, which has its client fetch
    // the peer's device keys and identity, and the peer reads it: the room
    // key reached the peer's cross-signed device.
    if kind == RoomKind::Encrypted {
        let hello = format!("hello {tag}");
        let (done, queued) = oneshot::channel();
        kyubi
            .handle
            .command(Command::SendText {
                send_as: SendAs::new(kyubi.handle.acct()),
                room,
                body: hello.clone().into(),
                done,
            })
            .expect("the actor takes commands");
        queued
            .await
            .expect("the actor answers")
            .expect("the text is queued");
        peer.wait_for_text(&room_id, &hello, std::time::Duration::from_secs(60))
            .await
            .expect("the peer decrypts kyubi's text");
    }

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
    // Q48: the row's JSON, which the module's conversion reads, is the
    // decrypted event, not the `m.room.encrypted` envelope.
    let source = poll_row(&kyubi, &question)
        .and_then(|r| r.source.clone())
        .expect("the poll row's source");
    assert_eq!(source.encrypted, kind == RoomKind::Encrypted);
    assert!(
        source
            .latest()
            .is_some_and(|j| j.contains(r#""type":"org.matrix.msc3381.poll.start""#)
                && !j.contains(r#""type":"m.room.encrypted""#)),
        "the row's JSON is the poll start itself"
    );
    vote(&peer, &room_id, &poll, "pizza").await;
    // A vote waits for the poll's back-fill to end (`NotLoaded` before),
    // which the view's `complete` shows.
    kyubi
        .until("the peer's vote on the poll's row, back-filled", |k| {
            view(k, &question).is_some_and(|v| v.complete && counts(&v) == [Some(1), Some(0)])
        })
        .await;
    let row = poll_row(&kyubi, &question).expect("the poll row").key;
    let shown = view(&kyubi, &question).expect("a view");
    assert!(!shown.closed && !shown.voted && !shown.may_end);

    // kyubi-a votes through the module's action.
    let resolution = resolution();
    let action = Vote {
        row: Some(row.0),
        answer: Some("soup".to_owned()),
        number: None,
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
        &End { row: Some(row.0) },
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
        &End { row: Some(row.0) },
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

    // kyubi-a starts a poll of its own, of two selections; its row shows
    // it once echoed.
    let own_question = format!("Tea {}?", fixture.run_id);
    let create = Create {
        question: own_question.clone(),
        answers: vec!["Yes".to_owned(), "No".to_owned()],
        undisclosed: false,
        max_selections: 2,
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

    // kyubi-a votes for both answers, one toggle at a time, by number as a
    // key binding does: the second ballot holds both (PL-14).
    let own_row = poll_row(&kyubi, &own_question)
        .expect("the own poll row")
        .key;
    for (number, counted) in [(1, [Some(1), Some(0)]), (2, [Some(1), Some(1)])] {
        let action = Vote {
            row: Some(own_row.0),
            answer: None,
            number: Some(number),
        };
        let made =
            vote_command(&action, kyubi.handle.acct(), Some(room), resolution).expect("a command");
        // The first toggle may come before the back-fill of a fresh poll
        // has ended; it is refused, and asked again.
        let mut queued = command(&kyubi, |done| with_reply(made, done)).await;
        for _ in 0..50 {
            if !matches!(queued, Err(PollError::NotLoaded)) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            let made = vote_command(&action, kyubi.handle.acct(), Some(room), resolution)
                .expect("a command");
            queued = command(&kyubi, |done| with_reply(made, done)).await;
        }
        queued.expect("the toggle is queued");
        kyubi
            .until("kyubi-a's ballot counted", |k| {
                view(k, &own_question).is_some_and(|v| v.voted && counts(&v) == counted)
            })
            .await;
    }

    // Two toggles in quick succession, the second sent before the
    // first's echo is awaited: it starts from the ballot the first one
    // queued (PL-19, D67). Over the ballot of both answers, toggling the
    // first sends the second alone, and toggling the second then sends
    // none, so the poll ends with nothing counted. A second toggle that
    // started from the tally would send the first answer back, and the
    // counts would never both be 0.
    for number in [1, 2] {
        let action = Vote {
            row: Some(own_row.0),
            answer: None,
            number: Some(number),
        };
        let made =
            vote_command(&action, kyubi.handle.acct(), Some(room), resolution).expect("a command");
        command(&kyubi, |done| with_reply(made, done))
            .await
            .expect("the quick toggle is queued");
    }
    kyubi
        .until("both quick toggles counted", |k| {
            view(k, &own_question).is_some_and(|v| !v.voted && counts(&v) == [Some(0), Some(0)])
        })
        .await;

    // Every response of the account's own came back through its own sync
    // with the transaction it was sent under, in `unsigned`: the echo the
    // actor drops a response's note by when the queue's report of it was
    // missed (verification.md §26, Not proved). Five were sent: the vote
    // on the peer's poll, two single toggles and the two quick ones.
    echoes.expect_transactions(5).await;
}

/// Each own event a sync handed over: its type, and its transaction.
type Seen = std::sync::Arc<std::sync::Mutex<Vec<(String, Option<String>)>>>;

/// The account's own poll responses as its own sync hands them over, with
/// the transaction each carries in `unsigned`, read by a room event
/// handler on the account's client, as the actor's aggregator reads them
/// (`kyubi_matrix::account::polls`).
struct OwnEchoes {
    /// One entry per own event: its type, and for a response its
    /// transaction.
    seen: Seen,
}

impl OwnEchoes {
    fn watch(kyubi: &Kyubi, room: &OwnedRoomId, own: &matrix_sdk::ruma::UserId) -> Self {
        use matrix_sdk::ruma::events::AnySyncTimelineEvent;
        use matrix_sdk::ruma::serde::Raw;
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let into = std::sync::Arc::clone(&seen);
        let own = own.to_string();
        let _handle =
            kyubi
                .client
                .add_room_event_handler(room, move |raw: Raw<AnySyncTimelineEvent>| {
                    let event: serde_json::Value =
                        serde_json::from_str(raw.json().get()).unwrap_or_default();
                    if event["sender"] == own.as_str() {
                        let kind = event["type"].as_str().unwrap_or_default().to_owned();
                        let txn = event["unsigned"]["transaction_id"]
                            .as_str()
                            .map(str::to_owned);
                        into.lock().expect("the echo list").push((kind, txn));
                    }
                    std::future::ready(())
                });
        Self { seen }
    }

    /// The transactions of the own responses seen so far.
    fn responses(&self) -> Vec<Option<String>> {
        self.seen
            .lock()
            .expect("the echo list")
            .iter()
            .filter(|(kind, _)| {
                kind == "org.matrix.msc3381.poll.response" || kind == "m.poll.response"
            })
            .map(|(_, txn)| txn.clone())
            .collect()
    }

    /// Waits up to 30 s until `count` own responses came back by sync, and
    /// checks that each carries its transaction.
    #[expect(
        clippy::panic,
        reason = "a test helper that fails the test with what the sync handed over"
    )]
    async fn expect_transactions(&self, count: usize) {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(30);
        while self.responses().len() < count {
            if tokio::time::Instant::now() >= deadline {
                let kinds: Vec<String> = self
                    .seen
                    .lock()
                    .expect("the echo list")
                    .iter()
                    .map(|(kind, _)| kind.clone())
                    .collect();
                panic!(
                    "{} of {count} own responses came back by sync; own event types seen: {kinds:?}",
                    self.responses().len()
                );
            }
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        let responses = self.responses();
        assert!(
            responses.iter().all(Option::is_some),
            "every own response's echo carries its transaction: {} of {} do",
            responses.iter().filter(|t| t.is_some()).count(),
            responses.len()
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_poll_is_tallied_voted_on_and_ended() {
    round(RoomKind::Plain).await;
}

/// The same round in an encrypted room: the peer's poll start and votes
/// decrypt for kyubi, the module reads the decrypted JSON (Q48), and
/// kyubi's own votes, end and poll are sent encrypted.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn an_encrypted_poll_is_tallied_voted_on_and_ended() {
    round(RoomKind::Encrypted).await;
}

/// The rows of a thread timeline, from every timeline event so far.
fn thread_rows(kyubi: &Kyubi, thread: ThreadKey) -> Vec<TimelineRow> {
    let mut rows = eyeball_im::Vector::new();
    for event in &kyubi.threads {
        if let ThreadEvent::Timeline {
            thread: t, diffs, ..
        } = event
            && *t == thread
        {
            for diff in diffs.clone() {
                diff.apply(&mut rows);
            }
        }
    }
    rows.into_iter().collect()
}

/// The poll asking `question` in a thread's timeline, with its view once
/// its relations arrived. The row is found by its kind as well as its
/// JSON: once the server bundles the thread's latest event into the
/// root's `unsigned` (`m.relations`, `m.thread`), the root's JSON names the
/// question too, and the root comes first.
fn thread_poll(
    kyubi: &Kyubi,
    thread: ThreadKey,
    question: &str,
) -> Option<(TimelineRow, PollView)> {
    let row = thread_rows(kyubi, thread).into_iter().find(|r| {
        matches!(
            r.content,
            RowContent::Typed {
                kind: ContentKind::Poll
            }
        ) && r.json().is_some_and(|j| j.contains(question))
    })?;
    row.poll.as_ref()?;
    let view = PollView::of_row(&row, row.json()?)?;
    Some((row, view))
}

/// A poll started in a thread: the thread's timeline carries its relations,
/// so its row shows the peer's vote, and kyubi's vote from the thread
/// panel finds the row in the thread's timeline and counts there.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_poll_in_a_thread_is_tallied_and_takes_a_vote() {
    let fixture = fixture();
    let kyubi_id = fixture.user("kyubi-a").expect("kyubi-a").user_id.clone();
    let tag = format!(
        "{}-{}",
        fixture.run_id,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos())
    );
    let peer = Peer::register(
        &fixture.homeserver,
        &format!("threadpoller-{tag}"),
        "synthetic-password",
        &fixture.registration_token,
        None,
    )
    .await
    .expect("the peer registers through the token stage");
    let name = format!("thread-polls-{tag}");
    let room_id = peer
        .create_room(&name, std::slice::from_ref(&kyubi_id))
        .await
        .expect("the peer creates the room");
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
    kyubi
        .handle
        .command(Command::Polls(PollCommand::Room { room, active: true }))
        .expect("the actor takes commands");
    kyubi
        .handle
        .command(Command::FetchTimelines)
        .expect("the actor takes commands");

    peer.sync_once().await.expect("the peer syncs");
    let root_body = format!("thread root {tag}");
    let root = peer
        .send_text(&room_id, &root_body)
        .await
        .expect("the peer starts the thread");
    let question = format!("Thread lunch {tag}?");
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
        "m.relates_to": {
            "rel_type": "m.thread",
            "event_id": root,
            "is_falling_back": true,
            "m.in_reply_to": { "event_id": root },
        },
    });
    let poll = send(&peer, &room_id, "org.matrix.msc3381.poll.start", start).await;
    kyubi
        .until("the thread's root", |k| {
            k.rows.iter().any(
                |r| matches!(&r.content, RowContent::Message { body, .. } if *body == root_body),
            )
        })
        .await;
    let root_row = kyubi
        .rows
        .iter()
        .find(|r| matches!(&r.content, RowContent::Message { body, .. } if *body == root_body))
        .map(|r| r.key)
        .expect("the root's row");
    let (done, resolved) = oneshot::channel();
    kyubi
        .handle
        .command(Command::Threads(ThreadCommand::Resolve {
            room,
            row: root_row,
            done,
        }))
        .expect("the actor takes commands");
    let thread = resolved
        .await
        .expect("the actor answers")
        .expect("the root's thread");
    kyubi
        .handle
        .command(Command::Threads(ThreadCommand::Open { room, thread }))
        .expect("the actor takes commands");
    kyubi
        .until(
            "the poll in the thread's timeline, with its relations",
            |k| thread_poll(k, thread, &question).is_some(),
        )
        .await;
    vote(&peer, &room_id, &poll, "pizza").await;
    kyubi
        .until("the peer's vote in the thread", |k| {
            thread_poll(k, thread, &question).is_some_and(|(_, v)| counts(&v) == [Some(1), Some(0)])
        })
        .await;

    // kyubi-a votes from the thread panel: the command names the thread.
    let (row, _) = thread_poll(&kyubi, thread, &question).expect("the poll");
    let acct = kyubi.handle.acct();
    command(&kyubi, |done| PollCommand::Respond {
        send_as: SendAs::new(acct),
        target: Target { acct, room },
        room,
        thread: Some(thread),
        row: row.key,
        names: PollNames::Unstable,
        answer: AnswerRef::Id("soup".to_owned()),
        done,
    })
    .await
    .expect("the vote from the thread is queued");
    kyubi
        .until("kyubi-a's vote in the thread", |k| {
            thread_poll(k, thread, &question)
                .is_some_and(|(_, v)| v.voted && counts(&v) == [Some(1), Some(1)])
        })
        .await;
}
