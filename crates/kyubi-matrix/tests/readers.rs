// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the people beside a timeline's rows (D185, D186, D267): who
//! has read up to a row or reacted to it (`kyubi_matrix::account::readers`)
//! and who is typing,
//! as a started actor reports them from simplified sliding sync against
//! matrix-sdk's `MatrixMockServer`. They pin what kyubi takes from
//! matrix-sdk 0.20.1 without a check of its own (verification.md, section
//! 78): the receipts are sorted by thread before a timeline sees them, and
//! the account's own is never among a row's. Every identifier is synthetic.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eyeball_im::Vector;
use kyubi_matrix::account::actor::{
    self, AccountEvent, AccountHandle as _, ActorHandle, Command, Events, Options, SendError,
};
use kyubi_matrix::account::filter::TimelineClaims;
use kyubi_matrix::account::rows::{
    ContentKind, Person, RoomKey, RowContent, RowThread, TimelineRow,
};
use kyubi_matrix::account::send_as::{SendAs, Target};
use kyubi_matrix::account::threads::{ThreadCommand, ThreadEvent, ThreadKey};
use matrix_sdk::ruma::{event_id, room_id, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, Request, Respond, ResponseTemplate};
use matrix_sdk_test::event_factory::EventFactory;
use serde_json::{Value, json};
use tokio::sync::oneshot;

use super::actor_timelines::client_and_writer;

const ROOM: &str = "!read:hs.test";
/// The account's own user (`client_and_writer`).
const OWN: &str = "@alice:hs.test";
const BOB: &str = "@bob:hs.test";
const CAROL: &str = "@carol:hs.test";
const DAN: &str = "@dan:hs.test";
/// A member the sync leaves out, as sliding sync does with those it has no
/// reason to send; the room's member list has her as Erin.
const ERIN: &str = "@erin:hs.test";

/// How long an awaited state may take before the test fails.
const STEP: Duration = Duration::from_secs(30);

/// How long nothing may come for a state to count as the last one.
const QUIET: Duration = Duration::from_millis(500);

fn member(user: &str, name: Option<&str>, event: &str) -> Value {
    json!({
        "type": "m.room.member",
        "state_key": user,
        "event_id": event,
        "sender": user,
        "origin_server_ts": 1,
        "content": { "membership": "join", "displayname": name },
    })
}

fn message(n: u64, sender: &str) -> Value {
    json!({
        "type": "m.room.message",
        "event_id": format!("$m{n}:hs.test"),
        "sender": sender,
        "origin_server_ts": 1_000 + n,
        "content": { "msgtype": "m.text", "body": format!("m{n}") },
    })
}

/// Message `n`, a reply in the thread under message 1.
fn reply(n: u64, sender: &str) -> Value {
    let mut reply = message(n, sender);
    reply["content"]["m.relates_to"] = json!({ "rel_type": "m.thread", "event_id": "$m1:hs.test" });
    reply
}

/// A sync answer with `user`'s receipt at message `n`, for `thread` if it
/// names one.
fn receipt(user: &str, n: u64, thread: Option<&str>) -> Value {
    let mut receipt = json!({ "ts": 5_000 + n });
    if let Some(thread) = thread {
        receipt["thread_id"] = json!(thread);
    }
    json!({ "extensions": { "receipts": { "rooms": { ROOM: {
        "type": "m.receipt",
        "content": { format!("$m{n}:hs.test"): { "m.read": { user: receipt } } },
    } } } } })
}

fn typing(users: &[&str]) -> Value {
    json!({ "extensions": { "typing": { "rooms": { ROOM: {
        "type": "m.typing",
        "content": { "user_ids": users },
    } } } } })
}

/// The sliding-sync endpoint: the room list's connection gets the queued
/// answers one after the other, and every other request nothing new after a
/// short wait, as a long poll would.
struct Answers(Arc<Mutex<VecDeque<Value>>>);

impl Respond for Answers {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let room_list = serde_json::from_slice::<Value>(&request.body)
            .is_ok_and(|body| body["conn_id"] == "room-list");
        let next = room_list
            .then(|| self.0.lock().ok().and_then(|mut queue| queue.pop_front()))
            .flatten();
        match next {
            Some(mut body) => {
                body["pos"] = json!("next");
                ResponseTemplate::new(200).set_body_json(body)
            }
            None => ResponseTemplate::new(200)
                .set_body_json(json!({ "pos": "idle" }))
                .set_delay(Duration::from_millis(50)),
        }
    }
}

/// A started actor whose account has joined [`ROOM`], with the room's
/// timeline open, and what it said of the room.
struct Account {
    server: MatrixMockServer,
    answers: Arc<Mutex<VecDeque<Value>>>,
    handle: ActorHandle,
    events: Events,
    dir: std::path::PathBuf,
    room: RoomKey,
    rows: Vector<TimelineRow>,
    threads: HashMap<ThreadKey, Vector<TimelineRow>>,
    typing: Option<Vec<Person>>,
}

impl Account {
    /// Starts it with a room of Bob, Carol, Dan, who has no display name,
    /// and the account, whose timeline holds `timeline`.
    async fn start(name: &str, timeline: &[Value], hide_threads: bool) -> Self {
        let server = MatrixMockServer::new().await;
        server
            .mock_versions()
            .with_simplified_sliding_sync()
            .ok()
            .mount()
            .await;
        server
            .mock_get_members()
            .ok(vec![
                EventFactory::new()
                    .room(room_id!("!read:hs.test"))
                    .member(user_id!("@erin:hs.test"))
                    .display_name("Erin")
                    .event_id(event_id!("$j9:hs.test"))
                    .into_raw(),
            ])
            .mount()
            .await;
        let first = json!({
            "lists": { "all_rooms": { "count": 1 } },
            "rooms": { ROOM: {
                "name": "Read",
                "initial": true,
                "required_state": [
                    {
                        "type": "m.room.create",
                        "state_key": "",
                        "event_id": "$create:hs.test",
                        "sender": CAROL,
                        "origin_server_ts": 0,
                        "content": { "room_version": "11", "creator": CAROL },
                    },
                    member(OWN, Some("Alice"), "$j1:hs.test"),
                    member(BOB, Some("Bob"), "$j2:hs.test"),
                    member(CAROL, Some("Carol"), "$j3:hs.test"),
                    member(DAN, None, "$j4:hs.test"),
                ],
                "timeline": timeline,
            } },
        });
        let answers = Arc::new(Mutex::new(VecDeque::from([first])));
        server
            .mock_sliding_sync()
            .respond_with(Answers(Arc::clone(&answers)))
            .mount()
            .await;
        let (client, dir, writer) = client_and_writer(&server, name).await;
        let (handle, mut events) =
            actor::start_with(writer.acct, client, writer, Options::default())
                .await
                .expect("the actor starts");
        let room = tokio::time::timeout(STEP, async {
            loop {
                if let AccountEvent::Rooms(diffs) = events.recv().await.expect("the actor runs") {
                    let mut listed = Vector::new();
                    for diff in diffs {
                        diff.apply(&mut listed);
                    }
                    if let Some(entry) = listed.iter().next() {
                        return entry.room;
                    }
                }
            }
        })
        .await
        .expect("the room is listed");
        let account = Self {
            server,
            answers,
            handle,
            events,
            dir,
            room,
            rows: Vector::new(),
            threads: HashMap::new(),
            typing: None,
        };
        account.command(Command::Threads(ThreadCommand::HideThreaded {
            hide: hide_threads,
        }));
        account.command(Command::OpenTimeline {
            room,
            claims: TimelineClaims::none(),
        });
        account.command(Command::FetchTimelines);
        account
    }

    fn command(&self, command: Command) {
        self.handle.command(command).expect("the actor runs");
    }

    /// Queues the answer to the next sync.
    fn sync(&self, answer: Value) {
        if let Ok(mut answers) = self.answers.lock() {
            answers.push_back(answer);
        }
    }

    fn take(&mut self, event: AccountEvent) {
        match event {
            AccountEvent::Timeline { room, diffs, .. } if room == self.room => {
                for diff in diffs {
                    diff.apply(&mut self.rows);
                }
            }
            AccountEvent::Threads(ThreadEvent::Timeline { thread, diffs, .. }) => {
                let rows = self.threads.entry(thread).or_default();
                for diff in diffs {
                    diff.apply(rows);
                }
            }
            AccountEvent::Typing { room, people } if room == self.room => {
                self.typing = Some(people);
            }
            _ => {}
        }
    }

    /// Takes the actor's events until `done` holds and nothing more comes,
    /// so that what a late event would change is seen too.
    async fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let deadline = tokio::time::Instant::now() + STEP;
        loop {
            let wait = if done(self) {
                tokio::time::Instant::now() + QUIET
            } else {
                deadline
            };
            if let Ok(event) = tokio::time::timeout_at(wait, self.events.recv()).await {
                self.take(event.expect("the actor runs"));
                continue;
            }
            let threads: Vec<_> = self.threads.values().map(readers).collect();
            let rows = readers(&self.rows);
            assert!(done(self), "waited for {what}: {rows:?}, {threads:?}");
            return;
        }
    }

    /// Stops the actor, and checks that none of this told the homeserver
    /// what the account read or that it types (D185, D186).
    async fn stop(self) {
        let sent: Vec<String> = self
            .server
            .server()
            .received_requests()
            .await
            .expect("the server records its requests")
            .iter()
            .map(|r| r.url.path().to_owned())
            .filter(|path| {
                ["/receipt/", "/read_markers", "/typing/"]
                    .iter()
                    .any(|part| path.contains(part))
            })
            .collect();
        assert_eq!(sent, Vec::<String>::new());
        let (done, stopped) = oneshot::channel();
        self.command(Command::Stop { done });
        tokio::time::timeout(STEP, stopped)
            .await
            .expect("the actor stops in time")
            .expect("the actor stopped");
        drop(self.events);
        let _removed = std::fs::remove_dir_all(&self.dir);
    }
}

/// Each message among `rows` with the names of its readers.
fn readers(rows: &Vector<TimelineRow>) -> Vec<(String, Vec<String>)> {
    rows.iter()
        .filter_map(|row| match &row.content {
            RowContent::Message { body, .. } => Some((
                body.clone(),
                row.readers.iter().map(|r| r.person.name.clone()).collect(),
            )),
            _ => None,
        })
        .collect()
}

/// Whether `rows` are the messages `expected`, each with those readers.
fn read_by(rows: &Vector<TimelineRow>, expected: &[(&str, &[&str])]) -> bool {
    let mut shown = readers(rows);
    for (_, names) in &mut shown {
        names.sort();
    }
    let expected: Vec<(String, Vec<String>)> = expected
        .iter()
        .map(|(body, names)| {
            (
                (*body).to_owned(),
                names.iter().map(|n| (*n).to_owned()).collect(),
            )
        })
        .collect();
    shown == expected
}

/// A person stands at the last message they read, with their profile and
/// the receipt's time, moves with their next receipt, and is named anew
/// when their name changes. The account's own receipt is on no row, and a
/// sender has read up to their own message.
#[tokio::test(flavor = "multi_thread")]
async fn a_reader_stands_at_the_last_message_they_read() {
    let messages = [message(1, CAROL), message(2, CAROL), message(3, BOB)];
    let mut account = Account::start("readers", &messages, false).await;
    account
        .until("the senders at their own messages", |a| {
            read_by(
                &a.rows,
                &[("m1", &[]), ("m2", &["Carol"]), ("m3", &["Bob"])],
            )
        })
        .await;
    account.sync(receipt(DAN, 1, None));
    account.sync(receipt(OWN, 2, None));
    account
        .until("Dan at the first message, and not the account", |a| {
            read_by(
                &a.rows,
                &[("m1", &[DAN]), ("m2", &["Carol"]), ("m3", &["Bob"])],
            )
        })
        .await;
    let dan = account
        .rows
        .iter()
        .flat_map(|row| &row.readers)
        .find(|r| r.person.name == DAN)
        .cloned()
        .expect("Dan is a reader");
    assert_eq!(dan.at, Some(5_001), "the receipt's own time");
    assert_eq!(dan.person.display_name(), None, "no label names a user ID");
    let shown = format!("{:?}", account.rows);
    assert!(!shown.contains("hs.test"), "no user ID in a row's Debug");
    account.sync(receipt(DAN, 3, Some("main")));
    account
        .until("Dan at the last message", |a| {
            read_by(
                &a.rows,
                &[("m1", &[]), ("m2", &["Carol"]), ("m3", &[DAN, "Bob"])],
            )
        })
        .await;
    // The store takes a member from the required state alone, never from the
    // timeline, whose member events may be out of date.
    account.sync(json!({ "rooms": { ROOM: {
        "required_state": [member(BOB, Some("Robert"), "$j5:hs.test")],
    } } }));
    account
        .until("Bob by his new name", |a| {
            read_by(
                &a.rows,
                &[("m1", &[]), ("m2", &["Carol"]), ("m3", &[DAN, "Robert"])],
            )
        })
        .await;
    let avatar = |a: &Account| {
        a.rows
            .iter()
            .flat_map(|row| &row.readers)
            .find(|r| r.person.name == "Robert")
            .and_then(|r| r.person.face.avatar)
    };
    assert_eq!(avatar(&account), None);
    let mut pictured = member(BOB, Some("Robert"), "$j6:hs.test");
    pictured["content"]["avatar_url"] = json!("mxc://hs.test/robert");
    account.sync(json!({ "rooms": { ROOM: { "required_state": [pictured] } } }));
    account
        .until("Bob with his new avatar", |a| avatar(a).is_some())
        .await;
    account.stop().await;
}

/// A reader the sync left out of the members is named once the room's
/// member list, which opening the timeline asks for, is in.
#[tokio::test(flavor = "multi_thread")]
async fn a_reader_the_sync_left_out_is_named_by_the_member_list() {
    let mut account = Account::start("late-members", &[message(1, CAROL)], false).await;
    account.sync(receipt(ERIN, 1, None));
    account
        .until("Erin by her name", |a| {
            read_by(&a.rows, &[("m1", &["Carol", "Erin"])])
        })
        .await;
    account.stop().await;
}

/// Reaction `n`, to message 1.
fn react(n: u64, sender: &str, key: &str) -> Value {
    json!({
        "type": "m.reaction",
        "event_id": format!("$r{n}:hs.test"),
        "sender": sender,
        "origin_server_ts": 2_000 + n,
        "content": { "m.relates_to": {
            "rel_type": "m.annotation", "event_id": "$m1:hs.test", "key": key,
        } },
    })
}

/// The event `kind`, `$x{n}`, by Carol. It belongs to message 1 if `rel`
/// names how.
fn about(n: usize, kind: &str, rel: Option<&str>, mut content: Value) -> Value {
    if let Some(rel) = rel {
        content["m.relates_to"] = json!({ "rel_type": rel, "event_id": "$m1:hs.test" });
    }
    json!({
        "type": kind,
        "event_id": format!("$x{n}:hs.test"),
        "sender": CAROL,
        "origin_server_ts": 3_000 + n,
        "content": content,
    })
}

/// Whoever has read everything stands at the last message's row, whatever
/// the newest event is (B1000). Most of these events are joined onto another
/// message and have no row of their own, and a state event's row takes no
/// receipts (`TimelineReadReceiptTracking::MessageLikeEvents`).
#[tokio::test(flavor = "multi_thread")]
async fn who_has_read_everything_stands_at_the_last_message() {
    let text = |body: &str| json!({ "msgtype": "m.text", "body": body });
    let poll = json!({
        "question": { "org.matrix.msc1767.text": "Tea?" },
        "kind": "org.matrix.msc3381.poll.disclosed",
        "max_selections": 1,
        "answers": [
            { "id": "y", "org.matrix.msc1767.text": "Yes" },
            { "id": "n", "org.matrix.msc1767.text": "No" },
        ],
    });
    let beacon = |live: bool| {
        json!({
            "org.matrix.msc3488.ts": 1, "timeout": 60_000, "live": live,
            "org.matrix.msc3488.asset": { "type": "m.self" },
        })
    };
    let newest = [
        (
            "m.reaction",
            None,
            json!({ "m.relates_to": {
            "rel_type": "m.annotation", "event_id": "$m1:hs.test", "key": "a",
        } }),
        ),
        (
            "m.room.message",
            Some("m.replace"),
            json!({
                "msgtype": "m.text", "body": "* new", "m.new_content": text("new"),
            }),
        ),
        (
            "org.matrix.msc3381.poll.start",
            None,
            json!({
                "org.matrix.msc1767.text": "Tea?", "org.matrix.msc3381.poll.start": poll,
            }),
        ),
        (
            "org.matrix.msc3381.poll.start",
            Some("m.replace"),
            json!({
                "org.matrix.msc1767.text": "* Tea?", "m.new_content": {
                    "org.matrix.msc1767.text": "Tea?", "org.matrix.msc3381.poll.start": poll,
                },
            }),
        ),
        (
            "org.matrix.msc3381.poll.response",
            Some("m.reference"),
            json!({
                "org.matrix.msc3381.poll.response": { "answers": ["y"] },
            }),
        ),
        (
            "org.matrix.msc3381.poll.end",
            Some("m.reference"),
            json!({
                "org.matrix.msc3381.poll.end": {}, "org.matrix.msc1767.text": "Over",
            }),
        ),
        (
            "org.matrix.msc4310.rtc.decline",
            Some("m.reference"),
            json!({}),
        ),
        ("org.matrix.msc3672.beacon_info", None, beacon(true)),
        (
            "org.matrix.msc3672.beacon",
            Some("m.reference"),
            json!({
                "org.matrix.msc3488.location": { "uri": "geo:0,0" }, "org.matrix.msc3488.ts": 2,
            }),
        ),
        ("org.matrix.msc3672.beacon_info", None, beacon(false)),
        (
            "m.room.redaction",
            None,
            json!({ "redacts": "$m2:hs.test" }),
        ),
        ("m.key.verification.done", Some("m.reference"), json!({})),
        ("m.room.topic", None, json!({ "topic": "Tea" })),
        ("org.example.note", None, json!({ "body": "hi" })),
        (
            "m.room.message",
            None,
            json!({ "msgtype": "org.example.odd", "body": "hi" }),
        ),
        ("m.room.message", None, text("last")),
        // What a deleted reaction leaves behind.
        ("m.reaction", None, json!({})),
    ];
    let mut account =
        Account::start("read-all", &[message(1, CAROL), message(2, CAROL)], false).await;
    for (n, (kind, rel, content)) in newest.into_iter().enumerate() {
        let mut event = about(n, kind, rel, content);
        if kind.contains("beacon_info") {
            event["state_key"] = json!(CAROL);
        } else if kind == "m.room.topic" {
            event["state_key"] = json!("");
        } else if event["content"] == json!({}) {
            event["unsigned"] = json!({ "redacted_because": {
                "type": "m.room.redaction", "event_id": "$gone:hs.test", "sender": CAROL,
                "origin_server_ts": 9_000, "content": { "redacts": format!("$x{n}:hs.test") },
            } });
        }
        account.sync(json!({ "rooms": { ROOM: { "timeline": [event] } } }));
        let mut read = receipt(DAN, 1, None);
        let content = &mut read["extensions"]["receipts"]["rooms"][ROOM]["content"];
        *content = json!({ format!("$x{n}:hs.test"): { "m.read": { DAN: { "ts": 6_000 } } } });
        account.sync(read);
        account
            .until(
                &format!("Dan at the last message after {kind} ({n})"),
                |a| {
                    let places: Vec<usize> = (0..a.rows.len())
                        .filter(|&row| {
                            let mut readers = a.rows[row].readers.iter();
                            readers.any(|r| r.person.name == DAN)
                        })
                        .collect();
                    let last = a.rows.iter().rposition(|row| {
                        !matches!(
                            row.content,
                            RowContent::Change(_)
                                | RowContent::Other
                                | RowContent::Virtual(_)
                                | RowContent::Typed {
                                    kind: ContentKind::LiveLocation
                                }
                        )
                    });
                    last.is_some_and(|last| places == [last])
                },
            )
            .await;
    }
    account.stop().await;
}

/// A reaction and a second message by the account move nobody else.
#[tokio::test(flavor = "multi_thread")]
async fn a_second_message_leaves_the_readers_of_the_first() {
    let mut account = Account::start("second", &[message(1, OWN)], false).await;
    account.sync(json!({ "rooms": { ROOM: { "timeline": [react(1, BOB, "a")] } } }));
    account.sync(json!({ "rooms": { ROOM: { "timeline": [message(2, OWN)] } } }));
    account
        .until("Bob, who reacted, at the first message", |a| {
            read_by(&a.rows, &[("m1", &["Bob"]), ("m2", &[])])
        })
        .await;
    account.stop().await;
}

/// So is who wrote the latest reply in a thread, on the thread's root
/// (B610), and named anew when their name changes.
#[tokio::test(flavor = "multi_thread")]
async fn the_latest_to_reply_in_a_thread_is_named_by_the_member_list() {
    let messages = [message(1, CAROL), reply(2, ERIN)];
    let mut account = Account::start("late-replier", &messages, true).await;
    let latest = |a: &Account| {
        a.rows.iter().find_map(|row| match &row.thread {
            Some(RowThread::Root(summary)) => {
                summary.latest.as_ref().map(|l| l.sender_name.clone())
            }
            _ => None,
        })
    };
    account
        .until("Erin by her name", |a| latest(a).as_deref() == Some("Erin"))
        .await;
    let renamed = member(ERIN, Some("Erin F"), "$j7:hs.test");
    account.sync(json!({ "rooms": { ROOM: { "required_state": [renamed] } } }));
    account
        .until("Erin by her new name", |a| {
            latest(a).as_deref() == Some("Erin F")
        })
        .await;
    account.stop().await;
}

/// A room opened before the account learned that the threads module is on
/// takes the replies in threads out of its messages once it knows, and
/// shows them again when the module goes (B612).
#[tokio::test(flavor = "multi_thread")]
async fn an_open_room_follows_the_threads_module() {
    let messages = [message(1, CAROL), reply(2, BOB)];
    let mut account = Account::start("follow-threads", &messages, false).await;
    let bodies = |a: &Account| -> Vec<String> {
        let rows = readers(&a.rows);
        rows.into_iter().map(|(body, _)| body).collect()
    };
    let count = |a: &Account| bodies(a).len();
    account
        .until("the reply among the messages", |a| count(a) == 2)
        .await;
    for (hide, shown) in [(true, 1), (false, 2)] {
        account.command(Command::Threads(ThreadCommand::HideThreaded { hide }));
        account
            .until("the module's answer", |a| count(a) == shown)
            .await;
    }
    account.stop().await;
}

/// Each reaction to the first message, with its count, whether the account
/// sent it, and the names of all who did.
fn reacted(account: &Account) -> Vec<(String, usize, bool, Vec<String>)> {
    account
        .rows
        .iter()
        .filter(|row| matches!(&row.content, RowContent::Message { body, .. } if body == "m1"))
        .flat_map(|row| &row.reactions)
        .map(|r| {
            let people = r.people.iter().map(|p| p.name.clone()).collect();
            (r.key.clone(), r.count, r.own, people)
        })
        .collect()
}

/// A reaction names everybody who sent it, the account like anybody else
/// (D1230), in the order their reactions came: by the names the store has
/// for them, and by the new one when a name changes (D267).
#[tokio::test(flavor = "multi_thread")]
async fn a_reaction_names_who_sent_it() {
    let timeline = [
        message(1, CAROL),
        react(1, DAN, "+1"),
        react(2, OWN, "+1"),
        react(3, BOB, "+1"),
        react(4, BOB, "yes"),
    ];
    let mut account = Account::start("reactions", &timeline, false).await;
    let expected = |bob: &str| {
        vec![
            (
                "+1".to_owned(),
                3,
                true,
                vec![DAN.to_owned(), "Alice".to_owned(), bob.to_owned()],
            ),
            ("yes".to_owned(), 1, false, vec![bob.to_owned()]),
        ]
    };
    account
        .until("who sent each", |a| reacted(a) == expected("Bob"))
        .await;
    let shown = format!("{:?}", account.rows);
    assert!(!shown.contains("hs.test"), "no user ID in a row's Debug");
    account.sync(json!({ "rooms": { ROOM: {
        "required_state": [member(BOB, Some("Robert"), "$j5:hs.test")],
    } } }));
    account
        .until("Bob by his new name", |a| reacted(a) == expected("Robert"))
        .await;
    account.stop().await;
}

/// An emoji, its short codes and its other way to be written are one
/// reaction, which counts each person once; a skin tone and a code nobody
/// knows stay apart. A press on one the account sent takes back every form
/// of it the account sent and nothing else, and a press on another sends the
/// plain emoji, whatever form the others used (D513).
#[tokio::test(flavor = "multi_thread")]
async fn reactions_that_mean_one_emoji_are_one() {
    const THUMB: &str = "\u{1f44d}";
    let timeline = [
        message(1, CAROL),
        react(1, DAN, ":+1:"),
        react(2, OWN, THUMB),
        react(3, DAN, THUMB),
        react(4, OWN, ":thumbsup:"),
        react(5, BOB, "\u{1f44d}\u{1f3fd}"),
        react(6, BOB, ":heart:"),
        react(7, DAN, "\u{2764}"),
        react(8, OWN, ":nobody_knows:"),
    ];
    let mut account = Account::start("one-emoji", &timeline, false).await;
    let server = &account.server;
    let send = server.mock_room_send().ignore_access_token();
    send.ok(event_id!("$sent:hs.test")).mount().await;
    let redact = server.mock_room_redact().ignore_access_token();
    redact.ok(event_id!("$gone:hs.test")).mount().await;
    // Asked before a send.
    let encryption = server.mock_room_state_encryption();
    encryption.ignore_access_token().plain().mount().await;
    let (dan, bob) = (DAN.to_owned(), "Bob".to_owned());
    let me = "Alice".to_owned();
    let expected = [
        (THUMB, 2, true, vec![dan.clone(), me.clone()]),
        ("\u{1f44d}\u{1f3fd}", 1, false, vec![bob.clone()]),
        ("\u{2764}\u{fe0f}", 2, false, vec![bob, dan]),
        (":nobody_knows:", 1, true, vec![me]),
    ]
    .map(|(key, count, own, people)| (key.to_owned(), count, own, people));
    account
        .until("the merged reactions", |a| reacted(a) == expected)
        .await;

    let (room, acct) = (account.room, account.handle.acct());
    let message = |row: &&TimelineRow| matches!(&row.content, RowContent::Message { .. });
    let row = account.rows.iter().find(message).expect("the message").key;
    // Any form presses the same reaction.
    for key in [":heart:", ":+1:"] {
        let (done, pressed) = oneshot::channel();
        account.command(Command::React {
            thread: None,
            send_as: SendAs::new(acct),
            room,
            row,
            target: Target { acct, room },
            key: key.to_owned(),
            confirmed: false,
            done,
        });
        let answer = tokio::time::timeout(STEP, pressed).await;
        let answer = answer.expect("an answer in time").expect("the actor runs");
        answer.expect("the press is carried out");
    }
    account
        .until("what the presses changed", |a| {
            let reacted = reacted(a);
            let own = |key: &str| reacted.iter().any(|r| r.0 == key && r.2);
            own("\u{2764}\u{fe0f}") && !own(THUMB) && own(":nobody_knows:")
        })
        .await;
    let went = async |part: &str| {
        let requests = account.server.server().received_requests().await;
        let mut requests = requests.expect("the server records its requests");
        requests.retain(|r| r.url.path().contains(part));
        requests
    };
    tokio::time::timeout(STEP, async {
        while went("/send/m.reaction/").await.is_empty() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the reaction reaches the homeserver");
    let sent = went("/send/m.reaction/").await;
    assert_eq!(sent.len(), 1);
    let body: Value = serde_json::from_slice(&sent[0].body).expect("JSON");
    assert_eq!(body["m.relates_to"]["key"], "\u{2764}\u{fe0f}");
    let taken = went("/redact/").await;
    let mut taken: Vec<_> = taken.iter().map(|r| r.url.path()).collect();
    // They go together, in no order.
    taken.sort_unstable();
    assert!(
        matches!(taken[..], [plain, code] if plain.contains("r2:") && code.contains("r4:")),
        "each form once: {taken:?}"
    );
    account.stop().await;
}

/// A press that takes back two forms has the reaction gone from the row at
/// once, before the homeserver answers. One that is refused stands there
/// again as the account's, and the press says that it failed (D513).
#[tokio::test(flavor = "multi_thread")]
async fn a_form_that_is_not_taken_back_is_shown_again() {
    const THUMB: &str = "\u{1f44d}";
    let timeline = [
        message(1, CAROL),
        react(1, OWN, THUMB),
        react(2, OWN, ":+1:"),
    ];
    let mut account = Account::start("refused-form", &timeline, false).await;
    // The first form is taken back, the second refused, both after a while.
    let after = Duration::from_secs(3);
    let redact = |event: &str, answer: ResponseTemplate| {
        let path = format!("^/_matrix/client/v3/rooms/.*/redact/.*{event}.*");
        Mock::given(method("PUT"))
            .and(path_regex(path))
            .respond_with(answer.set_delay(after))
            .mount(account.server.server())
    };
    redact(
        "r1",
        ResponseTemplate::new(200).set_body_json(json!({ "event_id": "$gone:hs.test" })),
    )
    .await;
    let refused = json!({ "errcode": "M_FORBIDDEN", "error": "no" });
    redact("r2", ResponseTemplate::new(403).set_body_json(refused)).await;
    let own = vec![(THUMB.to_owned(), 1, true, vec!["Alice".to_owned()])];
    account.until("the reaction", |a| reacted(a) == own).await;
    let (room, acct) = (account.room, account.handle.acct());
    let message = |row: &&TimelineRow| matches!(&row.content, RowContent::Message { .. });
    let row = account.rows.iter().find(message).expect("the message").key;
    let (done, mut pressed) = oneshot::channel();
    account.command(Command::React {
        thread: None,
        send_as: SendAs::new(acct),
        room,
        row,
        target: Target { acct, room },
        key: THUMB.to_owned(),
        confirmed: false,
        done,
    });
    account.until("none", |a| reacted(a).is_empty()).await;
    assert!(
        pressed.try_recv().is_err(),
        "the homeserver has not answered"
    );
    let answer = tokio::time::timeout(STEP, pressed).await;
    let answer = answer.expect("an answer in time").expect("the actor runs");
    assert!(matches!(answer, Err(SendError::Queue(_))), "{answer:?}");
    account
        .until("the refused form", |a| reacted(a) == own)
        .await;
    account.stop().await;
}

/// matrix-sdk sorts the receipts by thread: one for a thread moves nobody
/// in the room's timeline, whether or not it shows thread replies, and
/// stands in the thread's; one for `main` or for no thread stands in the
/// room's.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_s_receipts_stand_in_its_own_timeline() {
    for hide in [true, false] {
        let timeline = [message(1, CAROL), message(2, CAROL), reply(3, CAROL)];
        let mut account = Account::start("thread-readers", &timeline, hide).await;
        account.sync(receipt(BOB, 1, Some("main")));
        let rooms: &[(&str, &[&str])] = if hide {
            // Carol wrote the reply that is not drawn here (D185).
            &[("m1", &["Bob"]), ("m2", &["Carol"])]
        } else {
            &[("m1", &["Bob"]), ("m2", &[]), ("m3", &["Carol"])]
        };
        account
            .until("Bob at the first message", |a| read_by(&a.rows, rooms))
            .await;
        let thread = account
            .rows
            .iter()
            .find_map(|row| match &row.thread {
                Some(RowThread::Root(root)) => Some(root.thread),
                _ => None,
            })
            .expect("the first message roots a thread");
        let room = account.room;
        account.command(Command::Threads(ThreadCommand::Open { room, thread }));
        // The root comes with the thread's history, which nothing serves here.
        let in_thread = |a: &Account, expected: &[(&str, &[&str])]| {
            a.threads.get(&thread).is_some_and(|r| read_by(r, expected))
        };
        account
            .until("the thread", |a| in_thread(a, &[("m3", &["Carol"])]))
            .await;
        account.sync(receipt(BOB, 3, Some("$m1:hs.test")));
        account
            .until("Bob at the reply in the thread alone", |a| {
                in_thread(a, &[("m3", &["Bob", "Carol"])]) && read_by(&a.rows, rooms)
            })
            .await;
        account.stop().await;
    }
}

/// The people typing come with their profiles, without the account itself,
/// and nobody is left typing in a timeline that is built again or closes, or
/// in a room the account left.
#[tokio::test(flavor = "multi_thread")]
async fn the_people_typing_are_named_until_the_timeline_closes() {
    let mut account = Account::start("typing", &[message(1, CAROL)], false).await;
    account
        .until("the timeline", |a| read_by(&a.rows, &[("m1", &["Carol"])]))
        .await;
    let names = |a: &Account| -> Option<Vec<String>> {
        let people = a.typing.as_ref()?;
        Some(people.iter().map(|p| p.name.clone()).collect())
    };
    let are = |a: &Account, expected: &[&str]| {
        names(a).is_some_and(|names| {
            names
                .iter()
                .map(String::as_str)
                .eq(expected.iter().copied())
        })
    };
    account.sync(typing(&[BOB, OWN, DAN]));
    account
        .until("Bob and Dan typing", |a| are(a, &["Bob", DAN]))
        .await;
    account.sync(typing(&[DAN]));
    account.until("Dan typing", |a| are(a, &[DAN])).await;
    let room = account.room;
    account.command(Command::OpenTimeline {
        room,
        claims: TimelineClaims::none(),
    });
    account
        .until("nobody typing in the new timeline", |a| are(a, &[]))
        .await;
    account.sync(typing(&[BOB]));
    account.until("Bob typing", |a| are(a, &["Bob"])).await;
    account.command(Command::CloseTimeline { room });
    account.until("nobody typing", |a| are(a, &[])).await;
    account.stop().await;
}

/// D186: a room the account left, from another client or by a kick, says no
/// more who stops typing, so its open timeline names nobody.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_types_in_a_room_the_account_left() {
    let mut account = Account::start("typing-left", &[message(1, CAROL)], false).await;
    account.sync(typing(&[BOB]));
    let typists = |a: &Account| a.typing.as_ref().map(Vec::len);
    account.until("Bob typing", |a| typists(a) == Some(1)).await;
    let mut left = member(OWN, Some("Alice"), "$j7:hs.test");
    left["content"]["membership"] = json!("leave");
    account.sync(json!({ "rooms": { ROOM: { "required_state": [left] } } }));
    account
        .until("nobody typing", |a| typists(a) == Some(0))
        .await;
    account.stop().await;
}
