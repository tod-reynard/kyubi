// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the actor's poll path (`kyubi_matrix::account::polls`)
//! against matrix-sdk's `MatrixMockServer`: a poll row in a room where the
//! polls module is active carries its related events, back-filled from
//! `/relations` and kept from sync, each once and none redacted, with each
//! end's `can_redact` from the room's power levels; a room where the module
//! is not active makes no request; and creating, answering and ending a
//! poll send the identifier set the command names, with the core's
//! generated text (AT-5 of verification.md, component 17) as the fallback
//! of a start and of an end; a vote toggles one answer and sends the
//! core's next ballot (PL-13 to PL-16), and nothing before the poll's
//! relations are loaded. A failed back-fill is asked for again after the
//! core's wait or on a vote (PL-20 to PL-25), a dropped poll's wait asks
//! nothing of the next watch, and a response the send queue held before
//! the actor watched it is noted (PL-19). When sync comes back after it was
//! offline, a failed poll is asked for again once the core's wait is over
//! and sync still runs, and a complete one is not (PL-26, PL-27).

use std::fmt::Write as _;
use std::sync::Arc;
use std::time::Duration;

use kyubi_core::account_state::SyncReport;
use kyubi_core::attachment::{Generated, generated_text};
use kyubi_core::poll::BallotRefusal;
use kyubi_core::poll::DraftFault;
use kyubi_matrix::account::actor::{SendError, StateCell};
use kyubi_matrix::account::filter::{self, TimelineClaims};
use kyubi_matrix::account::poll_start::AnswerRef;
use kyubi_matrix::account::polls::{
    NewPollKind, PollCommand, PollError, PollNames, PollRelations, Polls, Waits,
};
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::account::rows::{self, ContentKind, Keys, RoomKey, RowContent, TimelineRow};
use kyubi_matrix::account::send_as::{SendAs, SendChecks, SendRefusal, Target};
use kyubi_matrix::storage::AcctId;
use matrix_sdk::Client;
use matrix_sdk::ruma::events::poll::unstable_response::UnstablePollResponseEventContent;
use matrix_sdk::ruma::events::{
    AnyMessageLikeEventContent, AnySyncStateEvent, AnySyncTimelineEvent,
};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{RoomId, event_id, room_id};
use matrix_sdk::test_utils::mocks::{MatrixMockServer, RoomRelationsResponseTemplate};
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_ui::timeline::{Timeline, TimelineBuilder, TimelineItem};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

const ROOM: &str = "!polls:hs.test";
const POLL: &str = "$poll:hs.test";
const CREATOR: &str = "@carol:hs.test";
const MODERATOR: &str = "@mod:hs.test";
const MEMBER: &str = "@dave:hs.test";

fn sync_event(value: &Value) -> Raw<AnySyncTimelineEvent> {
    serde_json::from_value(value.clone()).expect("a raw event")
}

/// An unstable poll start with two answers, `a` and `b`.
fn poll_start() -> Value {
    json!({
        "type": "org.matrix.msc3381.poll.start",
        "event_id": POLL,
        "sender": CREATOR,
        "origin_server_ts": 1_000,
        "content": {
            "org.matrix.msc3381.poll.start": {
                "question": { "org.matrix.msc1767.text": "Lunch?" },
                "kind": "org.matrix.msc3381.poll.disclosed",
                "max_selections": 1,
                "answers": [
                    { "id": "a", "org.matrix.msc1767.text": "Pizza" },
                    { "id": "b", "org.matrix.msc1767.text": "Soup" },
                ],
            },
        },
    })
}

/// An unstable poll start with three answers, `a`, `b` and `c`, of which
/// one user may select two.
fn poll_of_two() -> Value {
    let mut start = poll_start();
    start["content"]["org.matrix.msc3381.poll.start"]["max_selections"] = json!(2);
    start["content"]["org.matrix.msc3381.poll.start"]["answers"] = json!([
        { "id": "a", "org.matrix.msc1767.text": "Pizza" },
        { "id": "b", "org.matrix.msc1767.text": "Soup" },
        { "id": "c", "org.matrix.msc1767.text": "Salad" },
    ]);
    start
}

fn create() -> Value {
    json!({
        "type": "m.room.create",
        "state_key": "",
        "event_id": "$create:hs.test",
        "sender": CREATOR,
        "origin_server_ts": 0,
        "content": { "room_version": "11", "creator": CREATOR },
    })
}

fn power_levels(own: &str, own_level: i64) -> Value {
    json!({
        "type": "m.room.power_levels",
        "state_key": "",
        "event_id": "$pl:hs.test",
        "sender": CREATOR,
        "origin_server_ts": 1,
        "content": {
            "users": { CREATOR: 100, MODERATOR: 50, own: own_level },
            "users_default": 0,
            "events_default": 0,
            "redact": 50,
        },
    })
}

fn reference() -> Value {
    json!({ "rel_type": "m.reference", "event_id": POLL })
}

fn response(id: &str, sender: &str, ts: u64, stable: bool, answers: &[&str]) -> Value {
    let (kind, content) = if stable {
        (
            "m.poll.response",
            json!({ "m.relates_to": reference(), "m.selections": answers }),
        )
    } else {
        (
            "org.matrix.msc3381.poll.response",
            json!({
                "m.relates_to": reference(),
                "org.matrix.msc3381.poll.response": { "answers": answers },
            }),
        )
    };
    json!({
        "type": kind, "event_id": id, "sender": sender, "origin_server_ts": ts,
        "room_id": ROOM, "content": content,
    })
}

fn end(id: &str, sender: &str, ts: u64) -> Value {
    json!({
        "type": "org.matrix.msc3381.poll.end", "event_id": id, "sender": sender,
        "origin_server_ts": ts, "room_id": ROOM,
        "content": {
            "m.relates_to": reference(),
            "org.matrix.msc1767.text": "Ended",
            "org.matrix.msc3381.poll.end": {},
        },
    })
}

/// The test room.
fn room() -> &'static RoomId {
    room_id!("!polls:hs.test")
}

struct Account {
    server: MatrixMockServer,
    client: Client,
    keys: Keys,
    polls: Polls,
    /// The account's state, which a wait given on the return of sync asks.
    state: StateCell,
    room: RoomKey,
    timeline: Arc<Timeline>,
    /// The account's `acct-id`, which its sends carry.
    acct: AcctId,
    /// The waits the actor armed after a failed back-fill: the seconds
    /// the core gave, and the sender that ends the wait. A wait whose
    /// sender is held never ends.
    waits: mpsc::UnboundedReceiver<(u32, oneshot::Sender<()>)>,
}

/// Waits the test ends itself, so that no test waits the core's seconds.
fn held_waits() -> (Waits, mpsc::UnboundedReceiver<(u32, oneshot::Sender<()>)>) {
    let (armed, waits) = mpsc::unbounded_channel();
    let held: Waits = Arc::new(move |secs| {
        let (end, ended) = oneshot::channel();
        let _armed = armed.send((secs, end));
        Box::pin(async move {
            let _over = ended.await;
        })
    });
    (held, waits)
}

async fn account() -> Account {
    account_with(0, &poll_start()).await
}

/// An account whose user has `own_level` in the room's power levels.
async fn account_with(own_level: i64, start: &Value) -> Account {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let own = client.user_id().expect("logged in").to_string();
    let room_id = room_id!("!polls:hs.test");
    let sdk_room = server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id)
                .add_state_event(
                    serde_json::from_value::<Raw<AnySyncStateEvent>>(create()).expect("raw state"),
                )
                .add_state_event(
                    serde_json::from_value::<Raw<AnySyncStateEvent>>(power_levels(&own, own_level))
                        .expect("raw state"),
                )
                .add_timeline_event(sync_event(start)),
        )
        .await;
    let timeline = Arc::new(
        // kyubi's own filter, with no module's claims: the stable start
        // reaches the timeline through its fallback term.
        TimelineBuilder::new(&sdk_room)
            .event_filter(filter::compose(TimelineClaims::none()))
            .build()
            .await
            .expect("a timeline"),
    );
    let keys = Keys::default();
    let room = keys.room(room_id);
    let (held, waits) = held_waits();
    let (events, _heard) = mpsc::unbounded_channel();
    let state = StateCell::starting(events);
    let _ran = state.sync_reported(SyncReport::Running);
    let polls = Polls::with_waits(client.clone(), keys.clone(), state.clone(), held);
    Account {
        server,
        client,
        keys,
        polls,
        state,
        room,
        timeline,
        acct: AcctId::new_random(),
        waits,
    }
}

impl Account {
    /// The poll's item in the open timeline.
    async fn poll_item(&self) -> Arc<TimelineItem> {
        self.timeline
            .items()
            .await
            .iter()
            .find(|i| {
                i.as_event()
                    .and_then(|e| e.event_id())
                    .is_some_and(|e| e == event_id!("$poll:hs.test"))
            })
            .cloned()
            .expect("the poll's item")
    }

    /// The poll's row as the forwarding task converts it.
    async fn row(&self) -> TimelineRow {
        let item = self.poll_item().await;
        let mut row = rows::row(&self.keys, self.room, 0, &item, None);
        self.polls.watch().attach(room(), &item, &mut row);
        row
    }

    /// Waits until the poll's row carries relations that `done` accepts.
    #[expect(
        clippy::panic,
        reason = "a test helper that fails the test with what it waited for"
    )]
    async fn until(&self, what: &str, done: impl Fn(&PollRelations) -> bool) -> PollRelations {
        for _ in 0..200 {
            if let Some(poll) = self.row().await.poll
                && done(&poll)
            {
                return (*poll).clone();
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("timed out waiting for {what}");
    }

    /// The next wait the actor armed.
    async fn next_wait(&mut self) -> (u32, oneshot::Sender<()>) {
        tokio::time::timeout(Duration::from_secs(5), self.waits.recv())
            .await
            .expect("a wait is armed in time")
            .expect("the actor's waits are open")
    }

    async fn activate(&mut self) {
        let room = self.room;
        self.polls
            .command(PollCommand::Room { room, active: true }, None, None)
            .await;
    }

    async fn relation_requests(&self) -> usize {
        self.server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| r.url.path().contains("/relations/"))
            .count()
    }

    /// The bodies of the events sent, with their types.
    async fn sent(&self) -> Vec<(String, Value)> {
        self.server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| r.method.as_str() == "PUT" && r.url.path().contains("/send/"))
            .map(|r| {
                let parts: Vec<&str> = r.url.path().split('/').collect();
                let kind = parts
                    .iter()
                    .position(|p| *p == "send")
                    .and_then(|i| parts.get(i + 1))
                    .map_or_else(String::new, |k| (*k).to_owned());
                (kind, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
            })
            .collect()
    }

    async fn until_sent(&self, count: usize) -> Vec<(String, Value)> {
        for _ in 0..200 {
            let sent = self.sent().await;
            if sent.len() >= count {
                return sent;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        self.sent().await
    }

    /// The room, and what a send from the account's panel on it carries:
    /// the account, and the panel's context for a relation.
    fn sends(&self) -> (RoomKey, SendAs, Target) {
        (
            self.room,
            SendAs::new(self.acct),
            Target {
                acct: self.acct,
                room: self.room,
            },
        )
    }

    /// Carries out a command as the actor does: a send with the send-as
    /// check's permit for the account's own sends.
    async fn command(
        &mut self,
        make: impl FnOnce(oneshot::Sender<Result<(), PollError>>) -> PollCommand,
    ) -> Result<(), PollError> {
        let (done, answer) = oneshot::channel();
        let timeline = Some((Arc::clone(&self.timeline), 0));
        let command = make(done);
        let permit = match command.send_check() {
            Some((send_as, room, target)) => {
                match SendChecks::new(self.acct, None)
                    .check(
                        &self.client,
                        &self.keys,
                        send_as,
                        room,
                        LookupFor::Room,
                        target,
                    )
                    .await
                {
                    Ok(permit) => Some(permit),
                    Err(refusal) => {
                        command.refuse(refusal);
                        return answer.await.expect("answered");
                    }
                }
            }
            None => None,
        };
        self.polls.command(command, timeline, permit).await;
        answer.await.expect("answered")
    }
}

/// The SDK shows the unstable start as a poll, which the row keeps.
#[tokio::test(flavor = "multi_thread")]
async fn an_unstable_start_is_a_poll_row() {
    let a = account().await;
    let row = a.row().await;
    assert!(matches!(
        row.content,
        RowContent::Typed {
            kind: ContentKind::Poll
        }
    ));
    assert!(row.poll.is_none(), "the module is not active in the room");
}

/// Where the module is not active, a poll row carries nothing and nothing
/// is asked of `/relations`.
#[tokio::test(flavor = "multi_thread")]
async fn an_inactive_room_asks_for_nothing() {
    let a = account().await;
    let _row = a.row().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(a.row().await.poll.is_none());
    assert_eq!(a.relation_requests().await, 0);
}

/// The back-fill keeps both identifier sets, every response and end once,
/// in the server's order, with each end's sender power from the room's
/// power levels and the account's own.
#[tokio::test(flavor = "multi_thread")]
async fn the_backfill_keeps_both_names_and_the_redaction_power() {
    let mut a = account().await;
    a.server
        .mock_room_relations()
        .match_target_event(event_id!("$poll:hs.test").to_owned())
        .ok(RoomRelationsResponseTemplate::default().events(vec![
            serde_json::from_value::<Raw<_>>(response("$r1:hs.test", MEMBER, 2_000, false, &["a"]))
                .expect("raw"),
            serde_json::from_value::<Raw<_>>(response(
                "$r2:hs.test",
                MODERATOR,
                2_100,
                true,
                &["b"],
            ))
            .expect("raw"),
            serde_json::from_value::<Raw<_>>(end("$e1:hs.test", MEMBER, 2_200)).expect("raw"),
            serde_json::from_value::<Raw<_>>(end("$e2:hs.test", MODERATOR, 2_300)).expect("raw"),
        ]))
        .mount()
        .await;
    a.activate().await;
    let poll = a.until("the back-fill", |p| p.complete).await;
    assert_eq!(poll.responses.len(), 2);
    let member = a.keys.user(matrix_sdk::ruma::user_id!("@dave:hs.test"));
    let moderator = a.keys.user(matrix_sdk::ruma::user_id!("@mod:hs.test"));
    assert_eq!(poll.responses[0].sender, member);
    assert_eq!(poll.responses[0].ts, 2_000);
    assert_eq!(poll.responses[0].answers, vec!["a".to_owned()]);
    assert_eq!(poll.responses[1].sender, moderator);
    assert_eq!(poll.responses[1].answers, vec!["b".to_owned()]);
    assert_eq!(poll.ends.len(), 2);
    assert_eq!(
        (poll.ends[0].sender, poll.ends[0].can_redact),
        (member, false)
    );
    assert_eq!(
        (poll.ends[1].sender, poll.ends[1].can_redact),
        (moderator, true)
    );
    assert_eq!(poll.own, a.client.user_id().map(|u| a.keys.user(u)));
    assert!(
        !poll.own_can_redact,
        "the account's user has the default level"
    );
    assert_eq!(a.relation_requests().await, 1, "one page, asked once");
}

/// A response that arrives by sync is kept once, and a redaction of it
/// drops it (MSC3381: the vote before it counts again).
#[tokio::test(flavor = "multi_thread")]
async fn sync_adds_responses_and_redactions_drop_them() {
    let mut a = account().await;
    a.server
        .mock_room_relations()
        .ok(RoomRelationsResponseTemplate::default())
        .mount()
        .await;
    a.activate().await;
    let _empty = a.until("the back-fill", |p| p.complete).await;
    let live = response("$live:hs.test", MEMBER, 3_000, false, &["b"]);
    for _ in 0..2 {
        a.server
            .sync_room(
                &a.client,
                JoinedRoomBuilder::new(room()).add_timeline_event(sync_event(&live)),
            )
            .await;
    }
    let poll = a
        .until("the live response", |p| !p.responses.is_empty())
        .await;
    assert_eq!(poll.responses.len(), 1, "kept once");
    let redaction = json!({
        "type": "m.room.redaction", "event_id": "$x:hs.test", "sender": MEMBER,
        "origin_server_ts": 3_100, "redacts": "$live:hs.test", "content": {},
    });
    a.server
        .sync_room(
            &a.client,
            JoinedRoomBuilder::new(room()).add_timeline_event(sync_event(&redaction)),
        )
        .await;
    let poll = a.until("the redaction", |p| p.responses.is_empty()).await;
    assert!(poll.complete);
}

/// Turning the module off for a room forgets its polls' relations.
#[tokio::test(flavor = "multi_thread")]
async fn turning_the_room_off_forgets_its_polls() {
    let mut a = account().await;
    a.server
        .mock_room_relations()
        .ok(RoomRelationsResponseTemplate::default())
        .mount()
        .await;
    a.activate().await;
    let _loaded = a.until("the back-fill", |p| p.complete).await;
    let room = a.room;
    a.polls
        .command(
            PollCommand::Room {
                room,
                active: false,
            },
            None,
            None,
        )
        .await;
    assert!(a.row().await.poll.is_none());
}

/// Creating, answering and ending send the names the command carries: the
/// unstable start with random answer IDs and the core's fallback text (the
/// question, then a numbered line an answer), the response with exactly
/// the answers chosen, and the end with its fixed text (AT-5).
#[tokio::test(flavor = "multi_thread")]
async fn sends_use_the_names_given() {
    let mut a = account_with(50, &poll_start()).await;
    a.server.mock_room_state_encryption().plain().mount().await;
    a.server
        .mock_room_send()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    let (room, send_as, target) = a.sends();
    let created = a
        .command(|done| PollCommand::Create {
            send_as,
            room,
            names: PollNames::Unstable,
            question: "Tea?".to_owned(),
            answers: vec!["Yes".to_owned(), "No".to_owned()],
            kind: NewPollKind::Undisclosed,
            max_selections: 1,
            done,
        })
        .await;
    created.expect("the poll is queued");
    // A vote reads the account's ballot from the poll's relations, so they
    // are loaded first (none here).
    a.server
        .mock_room_relations()
        .ok(RoomRelationsResponseTemplate::default())
        .mount()
        .await;
    a.activate().await;
    a.until("the back-fill", |p| p.complete).await;
    let row = a.row().await.key;
    let answered = a
        .command(|done| PollCommand::Respond {
            send_as,
            target,
            room,
            thread: None,
            row,
            names: PollNames::Unstable,
            answer: AnswerRef::Id("a".to_owned()),
            done,
        })
        .await;
    answered.expect("the response is queued");
    let ended = a
        .command(|done| PollCommand::End {
            send_as,
            target,
            room,
            thread: None,
            row,
            names: PollNames::Stable,
            done,
        })
        .await;
    ended.expect("the end is queued");
    let sent = a.until_sent(3).await;
    let start = sent
        .iter()
        .find(|(k, _)| k == "org.matrix.msc3381.poll.start")
        .map(|(_, v)| v)
        .expect("the start was sent");
    let block = &start["org.matrix.msc3381.poll.start"];
    assert_eq!(block["question"]["org.matrix.msc1767.text"], "Tea?");
    assert_eq!(block["kind"], "org.matrix.msc3381.poll.undisclosed");
    let ids: Vec<&str> = block["answers"]
        .as_array()
        .expect("answers")
        .iter()
        .filter_map(|a| a["id"].as_str())
        .collect();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
    assert!(
        ids.iter().all(|id| id.len() > 4),
        "random IDs, not positions"
    );
    assert_eq!(start["org.matrix.msc1767.text"], "Tea?\n1. Yes\n2. No");
    let response = sent
        .iter()
        .find(|(k, _)| k == "org.matrix.msc3381.poll.response")
        .map(|(_, v)| v)
        .expect("the response was sent");
    assert_eq!(
        response["org.matrix.msc3381.poll.response"]["answers"],
        json!(["a"])
    );
    assert_eq!(response["m.relates_to"]["event_id"], POLL);
    let end = sent
        .iter()
        .find(|(k, _)| k == "m.poll.end")
        .map(|(_, v)| v)
        .expect("the end was sent under the stable name");
    assert_eq!(end["m.relates_to"]["event_id"], POLL);
    assert_eq!(end["m.text"][0]["body"], "The poll has ended.");
    assert_eq!(generated_text(Generated::PollEnd), "The poll has ended.");
}

/// A stable start carries the same fallback as an unstable one, as its
/// `m.text` (AT-5).
#[tokio::test(flavor = "multi_thread")]
async fn a_stable_start_carries_the_fallback() {
    let mut a = account().await;
    a.server.mock_room_state_encryption().plain().mount().await;
    a.server
        .mock_room_send()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    let (room, send_as, _target) = a.sends();
    let created = a
        .command(|done| PollCommand::Create {
            send_as,
            room,
            names: PollNames::Stable,
            question: "Tea?".to_owned(),
            answers: vec!["Yes".to_owned(), "No".to_owned()],
            kind: NewPollKind::Disclosed,
            max_selections: 1,
            done,
        })
        .await;
    created.expect("the poll is queued");
    let sent = a.until_sent(1).await;
    let start = sent
        .iter()
        .find(|(k, _)| k == "m.poll.start")
        .map(|(_, v)| v)
        .expect("the start was sent under the stable name");
    assert_eq!(start["m.text"][0]["body"], "Tea?\n1. Yes\n2. No");
    assert_eq!(start["m.poll"]["question"]["m.text"][0]["body"], "Tea?");
}

/// AT-5: the core's poll fallback is the text matrix-sdk-ffi 0.20.0's
/// `PollData::fallback_text` builds (`bindings/matrix-sdk-ffi/src/timeline/mod.rs`,
/// read 2026-12-04 at the tag `matrix-sdk-0.20.0`), written out again
/// here: the question, then `"\n{index + 1}. {answer}"` for each answer.
/// The numbers cross 9 to 10 and 99 to 100, and the user's text is kept
/// byte for byte, line breaks and non-ASCII included.
#[test]
fn the_poll_fallback_is_the_bindings_text() {
    let questions = ["Tea?", "", "Où ça ?\nIci", "1. Not an answer"];
    let pool = [
        "Yes",
        "No",
        "",
        "Thé 🍵",
        "two\nlines",
        " spaced ",
        "7. seven",
    ];
    for question in questions {
        for count in [0_usize, 1, 2, 9, 10, 11, 20, 99, 100, 101] {
            let answers: Vec<String> = (0..count)
                .map(|i| pool[i % pool.len()].to_owned())
                .collect();
            let expected =
                answers
                    .iter()
                    .enumerate()
                    .fold(question.to_owned(), |mut acc, (index, answer)| {
                        write!(&mut acc, "\n{}. {answer}", index + 1).expect("a String takes it");
                        acc
                    });
            let text = generated_text(Generated::PollFallback {
                question,
                answers: &answers,
            });
            assert_eq!(text, expected, "{count} answers");
        }
    }
}

/// AT-5: the texts without a place for the user's own are the table's
/// constants.
#[test]
fn the_fixed_texts_are_the_tables() {
    assert_eq!(generated_text(Generated::VoiceMessage), "Voice message");
    assert_eq!(generated_text(Generated::Location), "Location");
    assert_eq!(
        generated_text(Generated::LocationAttachment),
        "location attachment"
    );
    assert_eq!(generated_text(Generated::PollEnd), "The poll has ended.");
}

/// The core refuses a poll without answers (PL-17), and nothing is sent.
#[tokio::test(flavor = "multi_thread")]
async fn a_poll_needs_an_answer() {
    let mut a = account().await;
    let (room, send_as, _target) = a.sends();
    let refused = a
        .command(|done| PollCommand::Create {
            send_as,
            room,
            names: PollNames::Unstable,
            question: "Tea?".to_owned(),
            answers: Vec::new(),
            kind: NewPollKind::Disclosed,
            max_selections: 1,
            done,
        })
        .await;
    assert!(matches!(
        refused,
        Err(PollError::Draft(DraftFault::NoAnswers))
    ));
    assert_eq!(a.sent().await, Vec::new());
}

/// Every draft the core's `check_poll_draft` refuses (PL-17) is refused by
/// the actor with the core's fault, under both sets of names, and nothing
/// is sent: a blank question, too many answers, a blank answer, and a
/// number of selections outside 1 to the number of answers.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_the_core_refuses_is_not_sent() {
    let mut a = account().await;
    let (room, send_as, _target) = a.sends();
    let two = || vec!["Yes".to_owned(), "No".to_owned()];
    let many: Vec<String> = (1..=21).map(|n| format!("Answer {n}")).collect();
    let drafts: Vec<(&str, Vec<String>, u64, DraftFault)> = vec![
        ("", two(), 1, DraftFault::NoQuestion),
        (" \t\n", two(), 1, DraftFault::NoQuestion),
        ("Tea?", many, 1, DraftFault::TooManyAnswers),
        (
            "Tea?",
            vec!["Yes".to_owned(), "  ".to_owned()],
            1,
            DraftFault::BlankAnswer,
        ),
        ("Tea?", two(), 0, DraftFault::NoSelections),
        ("Tea?", two(), 3, DraftFault::TooManySelections),
    ];
    for (question, answers, max_selections, fault) in drafts {
        for names in [PollNames::Unstable, PollNames::Stable] {
            let answers = answers.clone();
            let refused = a
                .command(|done| PollCommand::Create {
                    send_as,
                    room,
                    names,
                    question: question.to_owned(),
                    answers,
                    kind: NewPollKind::Disclosed,
                    max_selections,
                    done,
                })
                .await;
            assert!(
                matches!(refused, Err(PollError::Draft(f)) if f == fault),
                "expected {fault:?}"
            );
        }
    }
    assert_eq!(a.sent().await, Vec::new());
}

/// A row that is not a poll is refused for a response.
#[tokio::test(flavor = "multi_thread")]
async fn only_poll_rows_take_responses() {
    let mut a = account().await;
    let (room, send_as, target) = a.sends();
    let refused = a
        .command(|done| PollCommand::Respond {
            send_as,
            target,
            room,
            thread: None,
            row: rows::RowKey(u64::MAX),
            names: PollNames::Unstable,
            answer: AnswerRef::Id("a".to_owned()),
            done,
        })
        .await;
    assert!(matches!(refused, Err(PollError::NoSuchPoll)));
}

/// PL-1 in the actor: an account that neither created the poll nor may
/// redact others' events is refused, and nothing is sent.
#[tokio::test(flavor = "multi_thread")]
async fn only_the_creator_or_a_moderator_ends() {
    let mut a = account().await;
    a.server
        .mock_room_send()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    let (room, send_as, target) = a.sends();
    let row = a.row().await.key;
    let refused = a
        .command(|done| PollCommand::End {
            send_as,
            target,
            room,
            thread: None,
            row,
            names: PollNames::Unstable,
            done,
        })
        .await;
    assert!(matches!(refused, Err(PollError::NotAllowed)));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(a.sent().await, Vec::new());
}

/// A change of the room's power levels is published at once: the account's
/// own `can_redact`, which the module's `may_end` reads, follows it.
#[tokio::test(flavor = "multi_thread")]
async fn new_power_levels_are_published() {
    let mut a = account().await;
    a.server
        .mock_room_relations()
        .ok(RoomRelationsResponseTemplate::default())
        .mount()
        .await;
    a.activate().await;
    let before = a.until("the back-fill", |p| p.complete).await;
    assert!(!before.own_can_redact);
    let own = a.client.user_id().expect("logged in").to_string();
    let mut raised = power_levels(&own, 50);
    raised["event_id"] = json!("$pl2:hs.test");
    a.server
        .sync_room(
            &a.client,
            JoinedRoomBuilder::new(room()).add_timeline_event(sync_event(&raised)),
        )
        .await;
    let after = a.until("the new power levels", |p| p.own_can_redact).await;
    assert!(after.complete);
}

/// A stable `m.poll.start`, which the SDK keeps as `Other`, reaches the
/// timeline through kyubi's filter, carries its relations under the stable
/// names, and takes a response.
#[tokio::test(flavor = "multi_thread")]
async fn a_stable_poll_is_read_and_answered() {
    let stable = json!({
        "type": "m.poll.start",
        "event_id": POLL,
        "sender": CREATOR,
        "origin_server_ts": 1_000,
        "content": {
            "m.text": [{ "body": "Lunch?" }],
            "m.poll": {
                "question": { "m.text": [{ "body": "Lunch?" }] },
                "kind": "m.disclosed",
                "max_selections": 1,
                "answers": [
                    { "m.id": "a", "m.text": [{ "body": "Pizza" }] },
                    { "m.id": "b", "m.text": [{ "body": "Soup" }] },
                ],
            },
        },
    });
    let mut a = account_with(0, &stable).await;
    let row = a.row().await;
    assert!(matches!(
        &row.content,
        RowContent::OtherMessageLike { event_type } if event_type == "m.poll.start"
    ));
    a.server
        .mock_room_relations()
        .ok(RoomRelationsResponseTemplate::default().events(vec![
            serde_json::from_value::<Raw<_>>(response("$r1:hs.test", MEMBER, 2_000, true, &["a"]))
                .expect("raw"),
        ]))
        .mount()
        .await;
    a.activate().await;
    let poll = a.until("the stable back-fill", |p| p.complete).await;
    assert_eq!(poll.responses.len(), 1);
    assert_eq!(poll.responses[0].answers, ["a"]);
    a.server.mock_room_state_encryption().plain().mount().await;
    a.server
        .mock_room_send()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    let (room, send_as, target) = a.sends();
    let key = row.key;
    let answered = a
        .command(|done| PollCommand::Respond {
            send_as,
            target,
            room,
            thread: None,
            row: key,
            names: PollNames::Unstable,
            answer: AnswerRef::Id("b".to_owned()),
            done,
        })
        .await;
    answered.expect("a stable poll takes a response");
}

/// A poll's start, response and end go through the send-as check like a
/// message (SA-4, SA-5, SA-7): one that names another account, or whose
/// row was selected in another context, is refused and sends nothing, and
/// a send that reaches the poll path without the check's permit is
/// refused too.
#[tokio::test(flavor = "multi_thread")]
async fn poll_sends_take_the_send_as_permit() {
    let mut a = account_with(50, &poll_start()).await;
    a.server.mock_room_state_encryption().plain().mount().await;
    a.server
        .mock_room_send()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    let (room, _own, target) = a.sends();
    let other = SendAs::new(AcctId::new_random());
    let created = a
        .command(|done| PollCommand::Create {
            send_as: other,
            room,
            names: PollNames::Unstable,
            question: "Tea?".to_owned(),
            answers: vec!["Yes".to_owned(), "No".to_owned()],
            kind: NewPollKind::Disclosed,
            max_selections: 1,
            done,
        })
        .await;
    assert!(matches!(
        created,
        Err(PollError::SendAs(SendError::Refused(
            SendRefusal::NotOwnAccount
        )))
    ));
    let row = a.row().await.key;
    let elsewhere = Target {
        acct: AcctId::new_random(),
        room,
    };
    let answered = a
        .command(|done| PollCommand::Respond {
            send_as: SendAs::new(target.acct),
            target: elsewhere,
            room,
            thread: None,
            row,
            names: PollNames::Unstable,
            answer: AnswerRef::Id("a".to_owned()),
            done,
        })
        .await;
    assert!(matches!(
        answered,
        Err(PollError::SendAs(SendError::Refused(
            SendRefusal::CrossContext
        )))
    ));
    let (done, answer) = oneshot::channel();
    let timeline = Some((Arc::clone(&a.timeline), 0));
    a.polls
        .command(
            PollCommand::End {
                send_as: SendAs::new(target.acct),
                target,
                room,
                thread: None,
                row,
                names: PollNames::Unstable,
                done,
            },
            timeline,
            None,
        )
        .await;
    assert!(matches!(
        answer.await.expect("answered"),
        Err(PollError::NoPermit)
    ));
    assert!(a.sent().await.is_empty(), "nothing was sent");
}

/// The answers of each response the account sent, in the order sent.
async fn sent_ballots(a: &Account, count: usize) -> Vec<Value> {
    a.until_sent(count)
        .await
        .into_iter()
        .filter(|(k, _)| k == "org.matrix.msc3381.poll.response")
        .map(|(_, v)| v["org.matrix.msc3381.poll.response"]["answers"].clone())
        .collect()
}

/// An account in a room with `start`, whose own earlier response selects
/// `own`, with the poll's relations loaded and sends answered.
async fn voter(start: &Value, own: &[&str]) -> Account {
    let mut a = account_with(0, start).await;
    let user = a.client.user_id().expect("logged in").to_string();
    a.server
        .mock_room_relations()
        .ok(RoomRelationsResponseTemplate::default().events(vec![
            serde_json::from_value::<Raw<_>>(response("$own:hs.test", &user, 2_000, false, own))
                .expect("raw"),
        ]))
        .mount()
        .await;
    a.activate().await;
    a.until("the back-fill", |p| p.complete).await;
    a.server.mock_room_state_encryption().plain().mount().await;
    a.server
        .mock_room_send()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    a
}

/// Toggles `answer` of the poll's row as the account's own panel.
async fn toggle(a: &mut Account, answer: AnswerRef) -> Result<(), PollError> {
    let (room, send_as, target) = a.sends();
    let row = a.row().await.key;
    a.command(|done| PollCommand::Respond {
        send_as,
        target,
        room,
        thread: None,
        row,
        names: PollNames::Unstable,
        answer,
        done,
    })
    .await
}

/// PL-13 to PL-16 and PL-19 in the actor: in a poll of two selections
/// where the tally counts the account for `a`, toggling `b` sends both.
/// Toggling `a` then (by its number, as a key binding names it), before
/// the first response's echo, starts from the ballot just queued and takes
/// `a` out of it: `b` stays (D67).
#[tokio::test(flavor = "multi_thread")]
async fn a_toggle_sends_the_cores_next_ballot() {
    let mut a = voter(&poll_of_two(), &["a"]).await;
    toggle(&mut a, AnswerRef::Id("b".to_owned()))
        .await
        .expect("the ballot with both answers is queued");
    toggle(&mut a, AnswerRef::Number(1))
        .await
        .expect("the ballot without the first answer is queued");
    assert_eq!(
        sent_ballots(&a, 2).await,
        [json!(["a", "b"]), json!(["b"])],
        "the second toggle starts from the response still on its way"
    );
}

/// PL-19 in the actor: once a queued response's echo is among the events
/// the actor holds, the next vote starts from the tally again. The account
/// queues `a` and `b`; the server takes the response as `$sent`, and its
/// echo arrives by sync; then a later response of the account, from
/// another device, takes its vote back. Toggling `a` now sends `a` alone:
/// the response that was queued no longer stands in for the tally.
#[tokio::test(flavor = "multi_thread")]
async fn an_echoed_response_no_longer_stands_in_for_the_tally() {
    let mut a = voter(&poll_of_two(), &["a"]).await;
    let user = a.client.user_id().expect("logged in").to_string();
    toggle(&mut a, AnswerRef::Id("b".to_owned()))
        .await
        .expect("queued");
    assert_eq!(sent_ballots(&a, 1).await, [json!(["a", "b"])]);
    // The send queue's report that the server took it reaches the actor
    // before the echo does.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let echo = response("$sent:hs.test", &user, 3_000, false, &["a", "b"]);
    let elsewhere = response("$elsewhere:hs.test", &user, 4_000, false, &[]);
    a.server
        .sync_room(
            &a.client,
            JoinedRoomBuilder::new(room())
                .add_timeline_event(sync_event(&echo))
                .add_timeline_event(sync_event(&elsewhere)),
        )
        .await;
    let _held = a.until("the echo", |p| p.responses.len() == 3).await;
    toggle(&mut a, AnswerRef::Id("a".to_owned()))
        .await
        .expect("queued");
    assert_eq!(
        sent_ballots(&a, 2).await,
        [json!(["a", "b"]), json!(["a"])],
        "the vote starts from the tally once the echo is held"
    );
}

/// PL-18 in the actor (D67): after the poll's back-fill failed, an earlier
/// answer of the account may be missing from what the actor holds, and a
/// vote is refused rather than sent over it.
#[tokio::test(flavor = "multi_thread")]
async fn a_vote_after_a_failed_backfill_is_refused() {
    let mut a = account_with(0, &poll_of_two()).await;
    a.server.mock_room_relations().error500().mount().await;
    a.activate().await;
    let failed = a.until("the back-fill's end", |_| true).await;
    assert!(!failed.complete, "the back-fill failed");
    a.server.mock_room_state_encryption().plain().mount().await;
    a.server
        .mock_room_send()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    assert!(matches!(
        toggle(&mut a, AnswerRef::Id("a".to_owned())).await,
        Err(PollError::Incomplete)
    ));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(a.sent().await.is_empty(), "nothing was sent");
}

/// In a poll of one selection a new answer replaces the old one (PL-14).
#[tokio::test(flavor = "multi_thread")]
async fn one_selection_is_replaced() {
    let mut a = voter(&poll_start(), &["a"]).await;
    toggle(&mut a, AnswerRef::Id("b".to_owned()))
        .await
        .expect("queued");
    assert_eq!(sent_ballots(&a, 1).await, [json!(["b"])]);
}

/// PL-15 in the actor: a full ballot, an answer the poll lacks and a number
/// past its answers send nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_toggle_sends_nothing() {
    let mut a = voter(&poll_of_two(), &["a", "b"]).await;
    assert!(matches!(
        toggle(&mut a, AnswerRef::Id("c".to_owned())).await,
        Err(PollError::Ballot(BallotRefusal::Full))
    ));
    assert!(matches!(
        toggle(&mut a, AnswerRef::Id("z".to_owned())).await,
        Err(PollError::Ballot(BallotRefusal::UnknownAnswer))
    ));
    assert!(matches!(
        toggle(&mut a, AnswerRef::Number(4)).await,
        Err(PollError::Ballot(BallotRefusal::UnknownAnswer))
    ));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(a.sent().await.is_empty(), "nothing was sent");
}

/// Before the poll's relations are loaded the account's ballot is unknown,
/// and a vote is refused rather than guessed.
#[tokio::test(flavor = "multi_thread")]
async fn a_vote_waits_for_the_relations() {
    let mut a = account().await;
    a.server.mock_room_state_encryption().plain().mount().await;
    a.server
        .mock_room_send()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    assert!(matches!(
        toggle(&mut a, AnswerRef::Id("a".to_owned())).await,
        Err(PollError::NotLoaded)
    ));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(a.sent().await.is_empty(), "nothing was sent");
}

/// Mounts a `/relations` answer that fails once and then holds the
/// account's own earlier response, which selects `a`.
async fn fails_once(a: &Account) {
    let user = a.client.user_id().expect("logged in").to_string();
    a.server
        .mock_room_relations()
        .error500()
        .up_to_n_times(1)
        .mount()
        .await;
    a.server
        .mock_room_relations()
        .ok(RoomRelationsResponseTemplate::default().events(vec![
            serde_json::from_value::<Raw<_>>(response("$own:hs.test", &user, 2_000, false, &["a"]))
                .expect("raw"),
        ]))
        .mount()
        .await;
}

async fn sends_answered(a: &Account) {
    a.server.mock_room_state_encryption().plain().mount().await;
    a.server
        .mock_room_send()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
}

/// PL-20 to PL-22 in the actor: a back-fill that fails gives the core's
/// wait, 30 to 60 seconds after the first failure, and nothing is asked
/// before the wait is over; once it is, the actor asks `/relations`
/// again, the poll completes, and a vote goes through from the account's
/// earlier response.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_backfill_is_asked_again_after_the_cores_wait() {
    let mut a = account_with(0, &poll_of_two()).await;
    fails_once(&a).await;
    a.activate().await;
    let failed = a.until("the failed back-fill", |_| true).await;
    assert!(!failed.complete);
    let (secs, release) = a.next_wait().await;
    assert!(
        (30..=60).contains(&secs),
        "the first wait is {secs} seconds"
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(a.relation_requests().await, 1, "nothing before the wait");
    release.send(()).expect("the wait is armed");
    let _complete = a.until("the retried back-fill", |p| p.complete).await;
    assert_eq!(a.relation_requests().await, 2);
    sends_answered(&a).await;
    toggle(&mut a, AnswerRef::Id("b".to_owned()))
        .await
        .expect("the vote goes through");
    assert_eq!(sent_ballots(&a, 1).await, [json!(["a", "b"])]);
}

/// Sync stops on a network error, and a response arrives: the step the actor's
/// sync tasks hand it, on which it calls `Polls::returned`.
fn offline_and_back(a: &Account) {
    assert!(!a.state.sync_reported(SyncReport::Offline).returned);
    assert!(a.state.responded().returned);
}

/// PL-26 and PL-27 in the actor: when sync comes back, a poll whose
/// back-fill failed gets a wait of at most 30 seconds, and is asked for
/// again once that is over; a complete poll gets none on the next return.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_poll_is_asked_again_when_sync_comes_back() {
    let mut a = account_with(0, &poll_of_two()).await;
    fails_once(&a).await;
    a.activate().await;
    let _failed = a.until("the failed back-fill", |_| true).await;
    let (_secs, _retry) = a.next_wait().await;
    offline_and_back(&a);
    a.polls.returned();
    let (secs, release) = a.next_wait().await;
    assert!(secs <= 30, "the wait after a return is {secs} seconds");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(a.relation_requests().await, 1, "nothing before the wait");
    release.send(()).expect("the wait is armed");
    let _complete = a.until("the back-fill", |p| p.complete).await;
    assert_eq!(a.relation_requests().await, 2);
    offline_and_back(&a);
    a.polls.returned();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(a.waits.try_recv().is_err(), "a complete poll gets no wait");
}

/// PL-27 in the actor: a wait that is over while sync is offline again asks
/// nothing, and the next return gives another.
#[tokio::test(flavor = "multi_thread")]
async fn a_returns_wait_over_while_offline_asks_nothing() {
    let mut a = account_with(0, &poll_of_two()).await;
    fails_once(&a).await;
    a.activate().await;
    let _failed = a.until("the failed back-fill", |_| true).await;
    let (_secs, _retry) = a.next_wait().await;
    offline_and_back(&a);
    a.polls.returned();
    let (_secs, release) = a.next_wait().await;
    let _offline = a.state.sync_reported(SyncReport::Offline);
    release.send(()).expect("the wait is armed");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(a.relation_requests().await, 1, "nothing while offline");
    assert!(a.state.responded().returned);
    a.polls.returned();
    let (_secs, release) = a.next_wait().await;
    release.send(()).expect("the wait is armed");
    let _complete = a.until("the back-fill", |p| p.complete).await;
}

/// PL-23 in the actor: a vote on a poll whose back-fill failed is refused,
/// and asks `/relations` again at once, while the core's wait is still
/// out; once that back-fill completed, the next vote goes through.
#[tokio::test(flavor = "multi_thread")]
async fn a_vote_on_a_failed_poll_asks_again_and_the_next_vote_goes_through() {
    let mut a = account_with(0, &poll_of_two()).await;
    fails_once(&a).await;
    a.activate().await;
    let _failed = a.until("the failed back-fill", |p| !p.complete).await;
    let (_secs, _held) = a.next_wait().await;
    sends_answered(&a).await;
    assert!(matches!(
        toggle(&mut a, AnswerRef::Id("b".to_owned())).await,
        Err(PollError::Incomplete)
    ));
    let _complete = a
        .until("the back-fill the vote asked for", |p| p.complete)
        .await;
    assert_eq!(a.relation_requests().await, 2);
    toggle(&mut a, AnswerRef::Id("b".to_owned()))
        .await
        .expect("the vote goes through");
    assert_eq!(
        sent_ballots(&a, 1).await,
        [json!(["a", "b"])],
        "only the second vote was sent, from the back-filled response"
    );
}

/// A room's polls are dropped and kept again while a wait of the old
/// watch is out: the new watch's first back-fill fails too, at failure 1
/// as the old one did, and the old wait's end asks nothing of it. The new
/// watch's own wait does.
#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_polls_wait_asks_nothing_of_the_new_watch() {
    let mut a = account_with(0, &poll_of_two()).await;
    a.server.mock_room_relations().error500().mount().await;
    a.activate().await;
    let _failed = a.until("the failed back-fill", |p| !p.complete).await;
    let (_secs, old) = a.next_wait().await;
    let room = a.room;
    a.polls
        .command(
            PollCommand::Room {
                room,
                active: false,
            },
            None,
            None,
        )
        .await;
    a.activate().await;
    let _failed = a.until("the new watch's failure", |p| !p.complete).await;
    let (_secs, new) = a.next_wait().await;
    assert_eq!(a.relation_requests().await, 2);
    // The old wait's task was stopped with the room's polls; were it not,
    // its end would find another watch's tag.
    let _gone = old.send(());
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(a.relation_requests().await, 2, "the old wait asked nothing");
    new.send(()).expect("the new wait is armed");
    for _ in 0..200 {
        if a.relation_requests().await == 3 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(a.relation_requests().await, 3, "the new watch's wait asked");
}

/// A response of the account's own that the room's send queue still holds
/// when the actor starts to watch the queue (here held back by a disabled
/// queue, as one from an earlier run of kyubi is) is noted, so the next
/// vote starts from it: toggling `a` over the held ballot of `a` and `b`
/// sends `b` alone, where the tally (`a`) would have sent nothing (PL-19).
#[tokio::test(flavor = "multi_thread")]
async fn a_response_the_queue_held_before_is_noted() {
    let mut a = account_with(0, &poll_of_two()).await;
    let user = a.client.user_id().expect("logged in").to_string();
    a.server
        .mock_room_relations()
        .ok(RoomRelationsResponseTemplate::default().events(vec![
            serde_json::from_value::<Raw<_>>(response("$own:hs.test", &user, 2_000, false, &["a"]))
                .expect("raw"),
        ]))
        .mount()
        .await;
    sends_answered(&a).await;
    let queue = a.client.get_room(room()).expect("the room").send_queue();
    queue.set_enabled(false);
    let _held = queue
        .send(AnyMessageLikeEventContent::UnstablePollResponse(
            UnstablePollResponseEventContent::new(
                vec!["a".to_owned(), "b".to_owned()],
                event_id!("$poll:hs.test").to_owned(),
            ),
        ))
        .await
        .expect("the response is held");
    a.activate().await;
    let _complete = a.until("the back-fill", |p| p.complete).await;
    // The queue's watcher hands what it held over when it starts.
    tokio::time::sleep(Duration::from_millis(200)).await;
    toggle(&mut a, AnswerRef::Id("a".to_owned()))
        .await
        .expect("queued");
    queue.set_enabled(true);
    assert_eq!(
        sent_ballots(&a, 2).await,
        [json!(["a", "b"]), json!(["b"])],
        "the vote started from the response the queue held"
    );
}
