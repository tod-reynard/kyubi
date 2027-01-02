// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of whom a room's latest message names (D452), from a started
//! actor against matrix-sdk's `MatrixMockServer`: names come from the
//! account's own store and change there, no server is asked for one, and a
//! direct room names its two people like any other room.
//! Every identifier is synthetic.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eyeball_im::Vector;
use kyubi_core::room_order::LatestNames;
use kyubi_matrix::account::actor::{self, AccountEvent, AccountHandle as _, Command, Options};
use kyubi_matrix::account::latest::{Latest, LatestKind};
use kyubi_matrix::account::rows::RoomEntry;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::actor_timelines::client_and_writer;
use crate::room_list_whole::{Queue, state};

/// How long one awaited step may take before the test fails.
const STEP: Duration = Duration::from_secs(20);

const GROUP: &str = "!group:hs.test";
const DIRECT: &str = "!direct:hs.test";
const ME: &str = "@alice:hs.test";
const HANA: &str = "@hana:hs.test";

/// `user`'s member event in `room`, the `n`th of the test.
pub(crate) fn member(
    room: &str,
    user: &str,
    name: Option<&str>,
    membership: &str,
    n: u64,
) -> Value {
    let mut content = json!({ "membership": membership });
    if let Some(name) = name {
        content["displayname"] = json!(name);
    }
    let mut event = state(room, "m.room.member", user, content);
    event["sender"] = json!(user);
    event["event_id"] = json!(format!("$member{n}"));
    event["origin_server_ts"] = json!(1_000 + n);
    event
}

/// The `n`th message of the test: `content` from `sender`.
fn sent(sender: &str, kind: &str, content: Value, n: u64) -> Value {
    let mut event = json!({
        "type": kind,
        "event_id": format!("$sent{n}"),
        "sender": sender,
        "origin_server_ts": 2_000 + n,
    });
    event["content"] = content;
    event
}

pub(crate) fn text(sender: &str, n: u64) -> Value {
    sent(
        sender,
        "m.room.message",
        json!({ "msgtype": "m.text", "body": "hello" }),
        n,
    )
}

/// A sliding-sync answer about one room of `members` people.
pub(crate) fn sync(room: &str, members: u64, state: &[Value], timeline: &[Value], n: u64) -> Value {
    json!({
        "pos": format!("p{n}"),
        "lists": { "all_rooms": { "count": 1 } },
        "rooms": { room: {
            "required_state": state,
            "timeline": timeline,
            "joined_count": members,
            "invited_count": 0,
            "bump_stamp": 10 + n,
        } },
    })
}

/// A started actor whose room list the test answers.
pub(crate) struct Running {
    server: MatrixMockServer,
    answers: Arc<Mutex<VecDeque<Value>>>,
    handle: actor::ActorHandle,
    events: actor::Events,
    pub(crate) rooms: Vector<RoomEntry>,
    dir: std::path::PathBuf,
}

/// What a line would say of the latest message: the kind, the name where it
/// has a display name, and where the name stands.
type Line = (LatestKind, Option<String>, LatestNames);

fn line(latest: &Latest) -> Line {
    let name = latest
        .by
        .as_ref()
        .and_then(|by| by.display_name().map(ToOwned::to_owned));
    (latest.kind, name, latest.names)
}

impl Running {
    pub(crate) async fn start(name: &str) -> Self {
        let server = MatrixMockServer::new().await;
        server
            .mock_versions()
            .with_simplified_sliding_sync()
            .ok()
            .mount()
            .await;
        let answers = Arc::new(Mutex::new(VecDeque::new()));
        server
            .mock_sliding_sync()
            .respond_with(Queue(Arc::clone(&answers)))
            .mount()
            .await;
        let (client, dir, writer) = client_and_writer(&server, name).await;
        let (handle, events) = actor::start_with(writer.acct, client, writer, Options::default())
            .await
            .expect("the actor starts");
        Self {
            server,
            answers,
            handle,
            events,
            rooms: Vector::new(),
            dir,
        }
    }

    /// Answers the next room-list request with `answer` and waits until the
    /// one room's latest message reads as `expected`.
    async fn step(&mut self, answer: Value, expected: Line) {
        let latest = |room: &RoomEntry| room.latest.as_ref().map(line);
        self.until(answer, latest, &Some(expected)).await;
    }

    /// Answers the next room-list request with `answer` and waits until
    /// `read` of the one room is `expected`.
    pub(crate) async fn until<T: Default + PartialEq + std::fmt::Debug>(
        &mut self,
        answer: Value,
        read: impl Fn(&RoomEntry) -> T,
        expected: &T,
    ) {
        self.answers.lock().expect("the answers").push_back(answer);
        let mut last = T::default();
        let settled = tokio::time::timeout(STEP, async {
            loop {
                if let AccountEvent::Rooms(diffs) =
                    self.events.recv().await.expect("the actor runs")
                {
                    for diff in diffs {
                        diff.apply(&mut self.rooms);
                    }
                    last = self.rooms.get(0).map(&read).unwrap_or_default();
                    if last == *expected {
                        return;
                    }
                }
            }
        })
        .await;
        assert!(settled.is_ok(), "{expected:?}, but it stayed {last:?}");
    }

    /// Stops the actor. No request of the test asked for a member list, a
    /// name, or anyone's profile but the account's own avatar, which it
    /// reads when it starts.
    pub(crate) async fn stop(self) {
        let asked: Vec<String> = self
            .server
            .server()
            .received_requests()
            .await
            .expect("requests are recorded")
            .iter()
            .map(|request| request.url.path().to_owned())
            .filter(|path| path.contains("/members") || path.contains("/profile"))
            .filter(|path| !path.ends_with(&format!("/profile/{ME}/avatar_url")))
            .collect();
        let (done, stopped) = oneshot::channel();
        self.handle
            .command(Command::Stop { done })
            .expect("the actor runs");
        tokio::time::timeout(STEP, stopped)
            .await
            .expect("the actor stops in time")
            .expect("the actor stopped");
        drop(self.events);
        let _removed = std::fs::remove_dir_all(&self.dir);
        assert!(asked.is_empty(), "asked the server for {asked:?}");
    }
}

/// D452: a sender the store knows no name for has none, and gets the name
/// once a sync brings it, without a new message; so does a new name. The
/// account's own messages have its own name in the room, an emote and a
/// sticker are told apart.
#[tokio::test(flavor = "multi_thread")]
async fn a_name_that_becomes_known_is_the_latest_messages() {
    use LatestKind::{Emote, Sticker, Text};
    use LatestNames::{Before, Begins};
    let name = |name: &str| Some(name.to_owned());
    let mut running = Running::start("latest-names").await;
    let create = state(GROUP, "m.room.create", "", json!({ "room_version": "11" }));
    let me = member(GROUP, ME, Some("Alice of the group"), "join", 1);
    running
        .step(
            sync(GROUP, 4, &[create, me], &[text(HANA, 1)], 1),
            (Text, None, Before),
        )
        .await;
    for (n, known) in [(2, "Hana"), (3, "Hana K")] {
        running
            .step(
                sync(
                    GROUP,
                    4,
                    &[member(GROUP, HANA, Some(known), "join", n)],
                    &[],
                    n,
                ),
                (Text, name(known), Before),
            )
            .await;
    }
    running
        .step(
            sync(GROUP, 4, &[], &[text(ME, 4)], 4),
            (Text, name("Alice of the group"), Before),
        )
        .await;
    let waves = json!({ "msgtype": "m.emote", "body": "waves" });
    running
        .step(
            sync(GROUP, 4, &[], &[sent(HANA, "m.room.message", waves, 5)], 5),
            (Emote, name("Hana K"), Begins),
        )
        .await;
    let sticker = json!({ "body": "a fox", "url": "mxc://hs.test/fox", "info": {} });
    running
        .step(
            sync(GROUP, 4, &[], &[sent(HANA, "m.sticker", sticker, 6)], 6),
            (Sticker, name("Hana K"), Before),
        )
        .await;
    running.stop().await;
}

/// D452: in a direct room of two each is named by their own message, and
/// the other person still is once they have left, by the last name they
/// had: a server may send none with the leave.
#[tokio::test(flavor = "multi_thread")]
async fn both_people_of_a_direct_room_are_named() {
    use LatestKind::Text;
    use LatestNames::Before;
    let name = |name: &str| Some(name.to_owned());
    let mut running = Running::start("latest-direct").await;
    let state_of_it = [
        state(DIRECT, "m.room.create", "", json!({ "room_version": "11" })),
        member(DIRECT, ME, Some("Alice"), "join", 1),
        member(DIRECT, HANA, Some("Hana"), "join", 2),
    ];
    let mut first = sync(DIRECT, 2, &state_of_it, &[text(HANA, 1)], 1);
    first["extensions"] = json!({ "account_data": { "global": [
        { "type": "m.direct", "content": { HANA: [DIRECT] } },
    ] } });
    running.step(first, (Text, name("Hana"), Before)).await;
    for (n, sender, by) in [(2, ME, "Alice"), (3, HANA, "Hana")] {
        let answer = sync(DIRECT, 2, &[], &[text(sender, n)], n);
        running.step(answer, (Text, name(by), Before)).await;
    }
    assert!(running.rooms.iter().all(|room| room.direct));
    let gone = member(DIRECT, HANA, None, "leave", 20);
    running
        .step(
            sync(DIRECT, 1, &[gone], &[], 20),
            (Text, name("Hana"), Before),
        )
        .await;
    running.stop().await;
}
