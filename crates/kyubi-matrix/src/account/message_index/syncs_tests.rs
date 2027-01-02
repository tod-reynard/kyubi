// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the syncs bring on its way to the index's record: updates that were
//! lost, rooms that are asked about beside the room list, questions that were
//! given up, and an index that cannot be written to for a while. Every
//! identifier is synthetic.

use std::collections::HashMap;

use kyubi_core::message_search::Stretch;
use matrix_sdk::deserialized_responses::TimelineEvent;
use matrix_sdk::ruma::room_id;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk_base::sync::{JoinedRoomUpdate, Timeline};
use rusqlite::Connection;
use serde_json::json;

use super::super::table;
use super::super::{ReadPage, now_ms};
use super::lines::Reaches;
use super::*;

fn tea() -> OwnedRoomId {
    room_id!("!tea:hs.test").to_owned()
}

fn jam() -> OwnedRoomId {
    room_id!("!jam:hs.test").to_owned()
}

/// A sync that brings the message `number` of `room`.
fn brings(room: OwnedRoomId, number: u32) -> RoomUpdates {
    let event = json!({
        "type": "m.room.message", "event_id": format!("${number}:hs.test"),
        "sender": "@hana:hs.test", "origin_server_ts": now_ms(),
        "content": { "msgtype": "m.text", "body": format!("tea {number}") },
    });
    let event = Raw::from_json_string(event.to_string()).expect("JSON");
    let timeline = Timeline {
        limited: false,
        prev_batch: None,
        events: vec![TimelineEvent::from_plaintext(event)],
    };
    let update = JoinedRoomUpdate {
        timeline,
        ..JoinedRoomUpdate::default()
    };
    RoomUpdates {
        joined: [(room, update)].into(),
        ..RoomUpdates::default()
    }
}

struct Temp(std::path::PathBuf);

impl Temp {
    fn new() -> Self {
        let name = format!("kyubi-syncs-{}", uuid::Uuid::new_v4());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir(&dir).expect("made");
        Self(dir)
    }

    /// The index's database, beside the index itself.
    fn database(&self) -> Connection {
        table::connect(&self.0.join(table::FILE)).expect("opened")
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _gone = std::fs::remove_dir_all(&self.0);
    }
}

/// What moves the updates on, and what it was heard to say.
struct Moving {
    updates: broadcast::Sender<RoomUpdates>,
    asks: Asks,
    moving: JoinHandle<bool>,
    heard: mpsc::UnboundedReceiver<Told>,
    _dir: Temp,
}

/// Moves on what is sent into a channel that holds `holds`, `sent` before it
/// began.
async fn moving(holds: usize, sent: Vec<RoomUpdates>) -> Moving {
    let dir = Temp::new();
    let index = MessageIndex::open(&dir.0).await;
    let heard = locked(&index.inner.heard).take().expect("never attended");
    let late = Duration::from_millis(200);
    let (updates, received) = broadcast::channel(holds);
    for update in sent {
        let _listeners = updates.send(update).expect("a listener");
    }
    let beside = Beside::default();
    let (over, overs) = mpsc::unbounded_channel();
    let moving = tokio::spawn(move_on(
        received,
        overs,
        Arc::clone(&beside),
        Arc::clone(&index.inner),
    ));
    Moving {
        updates,
        asks: Asks { beside, over, late },
        moving,
        heard,
        _dir: dir,
    }
}

impl Moving {
    /// What it says next, in short: a sync's room and whether it is in no
    /// line, or what was lost.
    async fn next(&mut self) -> (&'static str, Option<OwnedRoomId>) {
        match self.heard.recv().await.expect("the index is there") {
            Told::Synced { update, beside, .. } => {
                let (room, _) = update.joined.into_iter().next().expect("a room");
                let kind = if beside.contains(&room) {
                    "beside"
                } else {
                    "synced"
                };
                (kind, Some(room))
            }
            Told::Lost(room) => ("lost", room),
            _ => panic!("nothing else is said"),
        }
    }
}

/// Updates that nobody took in time are said to be lost, before those after
/// them.
#[tokio::test]
async fn updates_that_were_lost_are_said_to_be() {
    let sent = (1..=5).map(|number| brings(tea(), number)).collect();
    let mut it = moving(2, sent).await;
    assert_eq!(it.next().await, ("lost", None));
    assert_eq!(it.next().await, ("synced", Some(tea())));
    assert_eq!(it.next().await, ("synced", Some(tea())));
    drop(it.updates);
    assert!(it.moving.await.expect("ended"), "all of it was taken");
}

/// A room asked about beside the room list is in no line until all that came
/// while it was is off the channel, and may lack something then.
#[tokio::test]
async fn a_room_asked_about_is_in_no_line_until_that_ended() {
    let mut it = moving(8, Vec::new()).await;
    let asks = it.asks.clone();
    let first = asks.begin(&tea());
    let second = asks.begin(&tea());
    let _listeners = it.updates.send(brings(tea(), 1)).expect("a listener");
    let _listeners = it.updates.send(brings(jam(), 2)).expect("a listener");
    assert_eq!(it.next().await, ("beside", Some(tea())));
    assert_eq!(it.next().await, ("synced", Some(jam())));
    first.ended();
    tokio::task::yield_now().await;
    let _listeners = it.updates.send(brings(tea(), 3)).expect("a listener");
    assert_eq!(it.next().await, ("beside", Some(tea())), "one is still out");
    // What came before the end is taken before it.
    let _listeners = it.updates.send(brings(tea(), 4)).expect("a listener");
    second.ended();
    assert_eq!(it.next().await, ("beside", Some(tea())));
    assert_eq!(it.next().await, ("lost", Some(tea())));
    let _listeners = it.updates.send(brings(tea(), 5)).expect("a listener");
    assert_eq!(it.next().await, ("synced", Some(tea())));
}

/// A question that was given up is over a while later, not never.
#[tokio::test]
async fn a_question_given_up_ends_a_while_later() {
    let mut it = moving(8, Vec::new()).await;
    let began = tokio::time::Instant::now();
    drop(it.asks.begin(&tea()));
    let _listeners = it.updates.send(brings(tea(), 1)).expect("a listener");
    assert_eq!(it.next().await, ("beside", Some(tea())));
    assert_eq!(it.next().await, ("lost", Some(tea())));
    assert!(began.elapsed() >= it.asks.late);
    let _listeners = it.updates.send(brings(tea(), 2)).expect("a listener");
    assert_eq!(it.next().await, ("synced", Some(tea())));
}

/// The lines the room has, and its messages with the line each came in.
fn record(database: &Connection) -> (i64, Vec<(String, Option<i64>)>) {
    let line = database
        .query_row(
            "SELECT line FROM room WHERE room = ?1",
            [tea().as_str()],
            |row| row.get(0),
        )
        .expect("followed");
    let events = database
        .prepare("SELECT event, line FROM event ORDER BY event")
        .expect("asked")
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .expect("asked")
        .collect::<Result<_, _>>()
        .expect("read");
    (line, events)
}

/// While something of a sync could not be written, no later one goes on with
/// its line, and nothing is said of what is there. Once it can be, the room
/// has a gap where that was.
#[tokio::test]
async fn a_sync_that_could_not_be_written_leaves_a_gap() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    server.sync_joined_room(&client, &tea()).await;
    let dir = Temp::new();
    let index = MessageIndex::open(&dir.0).await;
    index.attend(client.clone());
    let sync = async |number| {
        let told = Told::Synced {
            update: Box::new(brings(tea(), number)),
            beside: BTreeSet::new(),
            came_ms: now_ms(),
        };
        let sent = index
            .inner
            .told
            .send(told)
            .map_err(|_gone| "nobody takes it");
        sent.expect("the index listens");
        index.settle().await;
    };
    sync(1).await;
    let database = dir.database();
    let id = |number: u32| format!("${number}:hs.test");
    assert_eq!(record(&database), (1, vec![(id(1), Some(1))]));
    let cover = async || {
        let query = table::Query {
            rooms: vec![tea()],
            asks: table::Asks::Own(HashMap::new()),
            words: Vec::new(),
            narrows: false,
            stretch: Stretch {
                from: None,
                until: None,
            },
            senders: HashMap::new(),
            ignored: Vec::new(),
        };
        let looked = index.look(query, Arc::default()).await.expect("read");
        let looked = looked.expect("nobody stops it");
        let cover = Reaches::of(looked.holds).cover;
        cover.filter(|_| !looked.lacks)
    };
    assert!(cover().await.is_some());

    let full = "CREATE TRIGGER full BEFORE INSERT ON event BEGIN SELECT RAISE(ABORT, 'full'); END;
                CREATE TRIGGER full2 BEFORE UPDATE ON room BEGIN SELECT RAISE(ABORT, 'full'); END";
    database.execute_batch(full).expect("made");
    sync(2).await;
    assert_eq!(cover().await, None, "nobody can say");
    // Now it takes events, but not that something was lost.
    database.execute_batch("DROP TRIGGER full").expect("gone");
    sync(3).await;
    assert_eq!(cover().await, None);
    let held = vec![(id(1), Some(1)), (id(3), None)];
    assert_eq!(record(&database), (1, held), "in no line");
    database.execute_batch("DROP TRIGGER full2").expect("gone");
    sync(4).await;
    let held = vec![(id(1), Some(1)), (id(3), None), (id(4), Some(2))];
    assert_eq!(record(&database), (2, held));
    assert!(cover().await.is_some());
    let gaps: i64 = database
        .query_row("SELECT count(*) FROM gap", [], |row| row.get(0))
        .expect("counted");
    assert_eq!(gaps, 2, "the one below the first line, and one between");
}

/// A run whose beginning could not be put on record is not taken for one that
/// ended in order.
#[tokio::test]
async fn a_run_that_could_not_be_noted_leaves_a_note() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let dir = Temp::new();
    let index = MessageIndex::open(&dir.0).await;
    let database = dir.database();
    let full =
        "CREATE TRIGGER full BEFORE UPDATE ON history BEGIN SELECT RAISE(ABORT, 'full'); END";
    database.execute_batch(full).expect("made");
    let _following = index.follow(&client).await;
    database.execute_batch("DROP TRIGGER full").expect("gone");
    drop(database);
    let (connection, _) = table::open(&dir.0).expect("opened");
    assert!(!lines::begin_run(&connection).expect("asked"));
}

/// The keys of a page's sessions may have come while it was read, and nobody
/// else asks about them: what the page lacked is asked about once it is
/// written (D1432), and so is what the key at hand did not open.
#[tokio::test]
async fn what_a_page_lacked_is_asked_about_again() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let room = server
        .sync_joined_room(&client, room_id!("!tea:hs.test"))
        .await;
    let dir = Temp::new();
    let index = MessageIndex::open(&dir.0).await;
    let mut heard = locked(&index.inner.heard).take().expect("never attended");
    let read = ReadPage {
        events: Vec::new(),
        lacking: vec!["none".to_owned()],
        early: vec!["an event".to_owned()],
    };
    let _paged = index
        .page(&room, 0, read, None, None, now_ms())
        .await
        .expect("written");
    let Some(Told::Keys(sessions)) = heard.recv().await else {
        panic!("the sessions are asked about");
    };
    assert_eq!(sessions, [(tea(), "none".to_owned())]);
    let Some(Told::Early(of, events)) = heard.recv().await else {
        panic!("the events are tried");
    };
    assert_eq!((of, events), (tea(), vec!["an event".to_owned()]));
}
