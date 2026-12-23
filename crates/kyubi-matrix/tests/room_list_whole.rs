// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 test of a started actor's room lists against matrix-sdk's
//! `MatrixMockServer` (TODO.md, "Rooms the navigator and the space browser
//! show wrongly", RL-1 of the 2026-12-16 audit): an account with more
//! rooms than one page of matrix-sdk-ui's dynamic adapters lists every
//! one, in the account's whole list and in the pinned tab, and a quiet
//! space's children, which sort last, are among the rooms listed, so the
//! navigator's tree can draw them under their space. Every identifier is
//! synthetic.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use eyeball_im::Vector;
use kyubi_matrix::account::actor::{self, AccountEvent, AccountHandle as _, Command, Options, Tab};
use kyubi_matrix::account::rows::RoomEntry;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use serde_json::{Map, Value, json};
use tokio::sync::oneshot;

use crate::actor_timelines::{Syncs, client_and_writer};

/// How long one awaited step may take before the test fails.
const STEP: Duration = Duration::from_secs(60);

/// Rooms in no space, each more recent than every room of the space.
/// More than the 200 of one page.
const BUSY: u64 = 240;

const SPACE: &str = "!space:hs.test";
const SUBSPACE: &str = "!sub:hs.test";
const DEEP: &str = "!deep:hs.test";
/// The space's rooms, beside the subspace.
const OLD: [&str; 3] = ["!old0:hs.test", "!old1:hs.test", "!old2:hs.test"];

/// A state event of `room`, its event ID made of the type, state key and
/// room with every other character than a letter or digit dropped, so it
/// has no server part.
pub(crate) fn state(room: &str, kind: &str, key: &str, content: Value) -> Value {
    let id: String = format!("{kind}{key}{room}")
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    let mut event = json!({
        "type": kind,
        "state_key": key,
        "event_id": format!("${id}"),
        "room_id": room,
        "sender": "@carol:hs.test",
        "origin_server_ts": 1_000,
    });
    event["content"] = content;
    event
}

/// One room of the sliding-sync answer: its `m.room.create`, its name,
/// `children` as its `m.space.child` events if it is a space, and its
/// recency stamp.
fn room(id: &str, name: &str, space: bool, children: &[&str], bump: u64) -> Value {
    let mut create = json!({ "room_version": "11", "creator": "@carol:hs.test" });
    if space {
        create["type"] = json!("m.space");
    }
    let mut required = vec![
        state(id, "m.room.create", "", create),
        state(id, "m.room.name", "", json!({ "name": name })),
    ];
    for child in children {
        required.push(state(
            id,
            "m.space.child",
            child,
            json!({ "via": ["hs.test"] }),
        ));
    }
    json!({
        "name": name,
        "initial": true,
        "required_state": required,
        "timeline": [],
        "bump_stamp": bump,
    })
}

/// The account's rooms, by ID: [`BUSY`] busy rooms, then a space whose
/// rooms and subspace are all quieter than any of them.
fn rooms() -> Map<String, Value> {
    let mut rooms = Map::new();
    for n in 0..BUSY {
        rooms.insert(
            format!("!busy{n}:hs.test"),
            room(
                &format!("!busy{n}:hs.test"),
                &format!("Busy {n}"),
                false,
                &[],
                1_000 + n,
            ),
        );
    }
    let mut children: Vec<&str> = OLD.to_vec();
    children.push(SUBSPACE);
    rooms.insert(SPACE.to_owned(), room(SPACE, "Space", true, &children, 1));
    rooms.insert(SUBSPACE.to_owned(), room(SUBSPACE, "Sub", true, &[DEEP], 2));
    rooms.insert(DEEP.to_owned(), room(DEEP, "Deep", false, &[], 3));
    for ((n, id), bump) in OLD.iter().enumerate().zip(4_u64..) {
        rooms.insert(
            (*id).to_owned(),
            room(id, &format!("Old {n}"), false, &[], bump),
        );
    }
    rooms
}

/// The names of a list's rooms.
fn names(list: &Vector<RoomEntry>) -> BTreeSet<String> {
    list.iter().map(|entry| entry.name.clone()).collect()
}

/// What the test has seen of the actor's lists.
#[derive(Default)]
struct Seen {
    rooms: Vector<RoomEntry>,
    outside: Vector<RoomEntry>,
    children: Vec<(u64, Vec<u64>)>,
}

impl Seen {
    fn take(&mut self, event: AccountEvent) {
        match event {
            AccountEvent::Rooms(diffs) => {
                for diff in diffs {
                    diff.apply(&mut self.rooms);
                }
            }
            AccountEvent::TabRooms { tab, diffs } => {
                // Only the pinned tab is browsed here.
                assert_eq!(tab, Tab::Outside);
                for diff in diffs {
                    diff.apply(&mut self.outside);
                }
            }
            AccountEvent::SpaceChildren(children) => {
                self.children = children
                    .into_iter()
                    .map(|(space, rooms)| (space.0, rooms.into_iter().map(|r| r.0).collect()))
                    .collect();
            }
            _ => {}
        }
    }

    /// Each space's children by name, through the names the whole list
    /// gives their keys; a child the list does not hold has no name.
    fn children_by_name(&self) -> BTreeMap<Option<String>, BTreeSet<Option<String>>> {
        let name = |key: u64| {
            self.rooms
                .iter()
                .find(|entry| entry.room.0 == key)
                .map(|entry| entry.name.clone())
        };
        self.children
            .iter()
            .map(|(space, rooms)| (name(*space), rooms.iter().map(|r| name(*r)).collect()))
            .collect()
    }
}

/// RL-1: every room is listed, past the first 200, and so is each child a
/// quiet space names. Before the fix the actor's room-list views stopped at
/// 200 rooms, the most recent, and the space, its subspace and their rooms
/// were on neither the whole list nor the tree.
#[tokio::test(flavor = "multi_thread")]
async fn every_room_is_listed_past_one_page() {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_simplified_sliding_sync()
        .ok()
        .mount()
        .await;
    let rooms = rooms();
    let count = rooms.len();
    server
        .mock_sliding_sync()
        .respond_with(Syncs {
            first: std::sync::Mutex::new(Some(json!({
                "pos": "1",
                "lists": { "all_rooms": { "count": count } },
                "rooms": rooms,
            }))),
        })
        .mount()
        .await;
    let (client, dir, writer) = client_and_writer(&server, "whole-list").await;
    let (handle, mut events) = actor::start_with(writer.acct, client, writer, Options::default())
        .await
        .expect("the actor starts");

    let busy: BTreeSet<String> = (0..BUSY).map(|n| format!("Busy {n}")).collect();
    let mut every = busy.clone();
    every.extend(
        ["Space", "Sub", "Deep", "Old 0", "Old 1", "Old 2"]
            .iter()
            .map(|n| (*n).to_owned()),
    );
    let some = |n: &str| Some(n.to_owned());
    let tree = BTreeMap::from([
        (
            some("Space"),
            BTreeSet::from([some("Old 0"), some("Old 1"), some("Old 2"), some("Sub")]),
        ),
        (some("Sub"), BTreeSet::from([some("Deep")])),
    ]);

    let mut seen = Seen::default();
    let settled = tokio::time::timeout(STEP, async {
        loop {
            if names(&seen.rooms) == every
                && seen.rooms.len() == every.len()
                && names(&seen.outside) == busy
                && seen.outside.len() == busy.len()
                && seen.children_by_name() == tree
            {
                return;
            }
            seen.take(events.recv().await.expect("the actor runs"));
        }
    })
    .await;
    assert!(
        settled.is_ok(),
        "every room listed: {} of {} in the whole list, {} of {} in the pinned tab, \
         children {:?}",
        seen.rooms.len(),
        every.len(),
        seen.outside.len(),
        busy.len(),
        seen.children_by_name(),
    );

    let (done, stopped) = oneshot::channel();
    handle
        .command(Command::Stop { done })
        .expect("the actor runs");
    tokio::time::timeout(STEP, stopped)
        .await
        .expect("the actor stops in time")
        .expect("the actor stopped");
    drop(events);
    let _removed = std::fs::remove_dir_all(&dir);
}

/// Answers the room list's requests with `answers`, one after another, each
/// once the test let it out by adding it, and every other request with
/// nothing new.
pub(crate) struct Queue(
    pub(crate) std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<Value>>>,
);

impl matrix_sdk::test_utils::wiremock::Respond for Queue {
    fn respond(
        &self,
        request: &matrix_sdk::test_utils::wiremock::Request,
    ) -> matrix_sdk::test_utils::wiremock::ResponseTemplate {
        let room_list = serde_json::from_slice::<Value>(&request.body)
            .is_ok_and(|body| body["conn_id"] == "room-list");
        let answer = room_list
            .then(|| self.0.lock().ok().and_then(|mut all| all.pop_front()))
            .flatten();
        match answer {
            Some(body) => {
                matrix_sdk::test_utils::wiremock::ResponseTemplate::new(200).set_body_json(body)
            }
            None => matrix_sdk::test_utils::wiremock::ResponseTemplate::new(200)
                .set_body_json(json!({ "pos": "idle" }))
                .set_delay(Duration::from_millis(50)),
        }
    }
}

/// D175: a space whose admin moves one of its rooms, which leaves the SDK's
/// space filters as they were, gives its rooms in the new order.
#[tokio::test(flavor = "multi_thread")]
async fn a_moved_child_is_listed_in_its_new_place() {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_simplified_sliding_sync()
        .ok()
        .mount()
        .await;
    let mut rooms = Map::new();
    rooms.insert(SPACE.to_owned(), room(SPACE, "Space", true, &OLD, 1));
    for (n, id) in OLD.iter().enumerate() {
        let name = format!("Old {n}");
        rooms.insert((*id).to_owned(), room(id, &name, false, &[], 2));
    }
    let answers = std::sync::Arc::new(std::sync::Mutex::new(std::collections::VecDeque::from([
        json!({
            "pos": "1",
            "lists": { "all_rooms": { "count": rooms.len() } },
            "rooms": rooms,
        }),
    ])));
    server
        .mock_sliding_sync()
        .respond_with(Queue(std::sync::Arc::clone(&answers)))
        .mount()
        .await;
    let (client, dir, writer) = client_and_writer(&server, "moved-child").await;
    let (handle, mut events) = actor::start_with(writer.acct, client, writer, Options::default())
        .await
        .expect("the actor starts");

    let mut seen = Seen::default();
    for (expected, next) in [
        (["Old 0", "Old 1", "Old 2"], true),
        (["Old 2", "Old 0", "Old 1"], false),
    ] {
        let settled = tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                let order: Vec<String> = seen
                    .children
                    .iter()
                    .flat_map(|(_, rooms)| rooms)
                    .filter_map(|key| {
                        let entry = seen.rooms.iter().find(|entry| entry.room.0 == *key)?;
                        Some(entry.name.clone())
                    })
                    .collect();
                if order == expected {
                    return;
                }
                seen.take(events.recv().await.expect("the actor runs"));
            }
        })
        .await;
        assert!(
            settled.is_ok(),
            "{expected:?}, children {:?}",
            seen.children
        );
        if next {
            let mut moved = state(
                SPACE,
                "m.space.child",
                OLD[2],
                json!({ "via": ["hs.test"], "order": "a" }),
            );
            moved["event_id"] = json!("$moved");
            answers.lock().expect("the answers").push_back(json!({
                "pos": "2",
                "lists": { "all_rooms": { "count": 4 } },
                "rooms": { SPACE: { "required_state": [moved], "timeline": [], "bump_stamp": 1 } },
            }));
        }
    }

    let (done, stopped) = oneshot::channel();
    handle
        .command(Command::Stop { done })
        .expect("the actor runs");
    tokio::time::timeout(STEP, stopped)
        .await
        .expect("the actor stops in time")
        .expect("the actor stopped");
    drop(events);
    let _removed = std::fs::remove_dir_all(&dir);
}
