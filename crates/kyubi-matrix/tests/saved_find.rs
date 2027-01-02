// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A restore's question to a started actor, through `MatrixMockServer`
//! (D110; ui-and-keyboard.md, Persistence): the actor answers which saved
//! rooms its account still has only once its room list is complete for
//! the run, and holds the question until then, so that a room not yet
//! loaded is never answered gone. Two sequences: a cold store asked before
//! the first response, and a store asked while the list of every room
//! still grows, with a saved room in a later batch. Every identifier is
//! synthetic.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use eyeball_im::Vector;
use kyubi_core::egress::Stage;
use kyubi_core::network::Environment;
use kyubi_matrix::account::actor::{
    self, AccountEvent, AccountHandle as _, ActorHandle, Command, Events, Options, SessionWriter,
};
use kyubi_matrix::account::saved::{Found, SavedCommand, SavedId};
use kyubi_matrix::account::{
    AccountDirs, BackupDownload, ClientSpec, ReceiveFrom, Threading, Versions, build_client,
    url_parts,
};
use kyubi_matrix::storage::{AcctId, FileStore, NetworkPolicy, SecretStore, StoreKey};
use matrix_sdk::authentication::matrix::MatrixSession;
use matrix_sdk::ruma::{owned_device_id, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::{Request, Respond, ResponseTemplate};
use matrix_sdk::{SessionMeta, SessionTokens};
use serde_json::{Value, json};
use tokio::sync::oneshot;

const SENDER: &str = "@carol:hs.test";
const FIRST: &str = "!first:hs.test";
const LATER: &str = "!later:hs.test";

/// How long one awaited step may take before the test fails.
const STEP: Duration = Duration::from_secs(60);

/// A room as a sliding-sync answer carries it the first time.
fn room(id: &str, n: usize) -> Value {
    json!({
        "name": "Saved",
        "initial": true,
        "required_state": [{
            "type": "m.room.create",
            "state_key": "",
            "event_id": format!("$create{n}:hs.test"),
            "room_id": id,
            "sender": SENDER,
            "origin_server_ts": 0,
            "content": { "room_version": "11", "creator": SENDER },
        }],
        "timeline": [],
    })
}

/// The sliding-sync endpoint. Every answer to the room list's connection
/// (`conn_id` `room-list`) says the account has `count` rooms, and the
/// `n`th carries the rooms `rooms` places at `n`; the first comes after
/// `first_delay`, the others after a short wait, as a long poll would. The
/// encryption sync's requests are answered with nothing. `served` counts
/// the room list's answers.
struct Lists {
    count: u32,
    rooms: Vec<(usize, &'static str)>,
    first_delay: Duration,
    served: Arc<AtomicUsize>,
}

impl Respond for Lists {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let room_list = serde_json::from_slice::<Value>(&request.body)
            .is_ok_and(|body| body["conn_id"] == "room-list");
        if !room_list {
            return ResponseTemplate::new(200)
                .set_body_json(json!({ "pos": "e" }))
                .set_delay(Duration::from_millis(50));
        }
        let n = self.served.fetch_add(1, Ordering::SeqCst) + 1;
        let rooms: serde_json::Map<String, Value> = self
            .rooms
            .iter()
            .filter(|(at, _)| *at == n)
            .map(|(_, id)| ((*id).to_owned(), room(id, n)))
            .collect();
        let delay = if n == 1 {
            self.first_delay
        } else {
            Duration::from_millis(20)
        };
        ResponseTemplate::new(200)
            .set_body_json(json!({
                "pos": n.to_string(),
                "lists": { "all_rooms": { "count": self.count } },
                "rooms": rooms,
            }))
            .set_delay(delay)
    }
}

/// A started actor of `@alice:hs.test` against a server whose room list
/// answers as `lists` says, its events, and its directory.
async fn start(
    name: &str,
    lists: Lists,
) -> (MatrixMockServer, ActorHandle, Events, std::path::PathBuf) {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_simplified_sliding_sync()
        .ok()
        .mount()
        .await;
    server.mock_sliding_sync().respond_with(lists).mount().await;
    let mut raw = [0u8; 8];
    getrandom::fill(&mut raw).expect("randomness");
    let dir = std::env::temp_dir().join(format!(
        "kyubi-find-{name}-{:016x}",
        u64::from_le_bytes(raw)
    ));
    let acct = AcctId::new_random();
    let store = FileStore::new(&dir.join("secrets")).expect("fixture store");
    let key = StoreKey::create(&store, acct).expect("store key");
    let dirs = AccountDirs::new(&dir.join("data"), &dir.join("cache"), acct);
    let uri = server.uri();
    let harness = [url_parts(&uri, "harness").expect("harness URL")];
    let client = build_client(&ClientSpec {
        homeserver: &uri,
        network: &NetworkPolicy::Direct,
        stage: Stage::Account,
        env: Environment::Plain,
        harness: &harness,
        dirs: &dirs,
        store_key: &key,
        socks: None,
        tor: None,
        ipv4_only: false,
        require_tor: false,
        detect_environment: true,
        key_exchange: kyubi_matrix::account::KeyExchange::default(),
        backup_download: BackupDownload::Once,
        receive_from: ReceiveFrom::CrossSignedOrLegacy,
        send_to: kyubi_matrix::account::SendTo::CrossSignedDevices,
        threading: Threading::Off,
        versions: Versions::Discover,
    })
    .await
    .expect("build");
    client
        .restore_session(MatrixSession {
            meta: SessionMeta {
                user_id: user_id!("@alice:hs.test").to_owned(),
                device_id: owned_device_id!("ALICEDEV"),
            },
            tokens: SessionTokens {
                access_token: "TOKEN".to_owned(),
                refresh_token: None,
            },
        })
        .await
        .expect("restore");
    let writer = SessionWriter {
        store: Arc::new(store) as Arc<dyn SecretStore>,
        data: dir.join("data"),
        acct,
        key: Arc::new(key),
    };
    let (handle, events) = actor::start_with(acct, client, writer, Options::default())
        .await
        .expect("the actor starts");
    (server, handle, events, dir)
}

/// Asks the actor which of `rooms` its account still has.
fn ask(handle: &ActorHandle, rooms: &[&str]) -> oneshot::Receiver<Found> {
    let (done, answer) = oneshot::channel();
    handle
        .command(Command::Saved(SavedCommand::Find {
            rooms: rooms
                .iter()
                .map(|r| SavedId::new((*r).to_owned()))
                .collect(),
            threads: Vec::new(),
            people: Vec::new(),
            done,
        }))
        .expect("the actor takes commands");
    answer
}

/// Stops the actor and removes its directory.
async fn stop(handle: &ActorHandle, dir: std::path::PathBuf) {
    let (done, stopped) = oneshot::channel();
    if handle.command(Command::Stop { done }).is_ok() {
        let _stopped = tokio::time::timeout(STEP, stopped).await;
    }
    let _removed = std::fs::remove_dir_all(dir);
}

/// A cold store asked at start, before the first answer of the room list
/// arrives, holds no room and cannot say one is gone: the question is
/// held, not dropped, and answered once the list is complete, after the
/// service has run on, with the room found. Nothing asks it again.
#[tokio::test(flavor = "multi_thread")]
async fn a_cold_store_answers_once_its_room_list_is_complete() {
    let served = Arc::new(AtomicUsize::new(0));
    let (_server, handle, _events, dir) = start(
        "cold",
        Lists {
            count: 1,
            rooms: vec![(1, FIRST)],
            first_delay: Duration::from_millis(500),
            served: Arc::clone(&served),
        },
    )
    .await;
    let answer = ask(&handle, &[FIRST, "!never:hs.test"]);
    // The first request may be there already; its answer is held back.
    assert!(
        served.load(Ordering::SeqCst) <= 1,
        "asked before any answer"
    );
    let found = tokio::time::timeout(STEP, answer)
        .await
        .expect("answered within the step")
        .expect("the question is held, not dropped");
    // The first answer sets the list up; it is complete only after the
    // service runs on.
    assert!(served.load(Ordering::SeqCst) >= 2);
    assert!(found.rooms.first().copied().flatten().is_some(), "found");
    assert_eq!(found.rooms.get(1), Some(&None), "never had");
    stop(&handle, dir).await;
}

/// A store that already holds rooms while the list of every room still
/// grows holds the question too: a saved room in a later answer is found,
/// never answered gone because it was not loaded yet. The answer comes
/// only once the store holds the server's count of two rooms, at the
/// fifth answer.
#[tokio::test(flavor = "multi_thread")]
async fn a_growing_room_list_holds_the_question_until_it_is_complete() {
    let served = Arc::new(AtomicUsize::new(0));
    let (_server, handle, mut events, dir) = start(
        "growing",
        Lists {
            count: 2,
            rooms: vec![(1, FIRST), (5, LATER)],
            first_delay: Duration::from_millis(20),
            served: Arc::clone(&served),
        },
    )
    .await;
    // The first room is in the store before the question.
    tokio::time::timeout(STEP, async {
        let mut listed = Vector::new();
        loop {
            if let AccountEvent::Rooms(diffs) = events.recv().await.expect("the actor runs") {
                for diff in diffs {
                    diff.apply(&mut listed);
                }
                if !listed.is_empty() {
                    return;
                }
            }
        }
    })
    .await
    .expect("the first room is listed");
    let answer = ask(&handle, &[FIRST, LATER]);
    let found = tokio::time::timeout(STEP, answer)
        .await
        .expect("answered within the step")
        .expect("the question is held, not dropped");
    assert!(
        served.load(Ordering::SeqCst) >= 5,
        "answered while the list grew"
    );
    assert!(
        found.rooms.iter().all(Option::is_some),
        "both rooms found: {found:?}"
    );
    stop(&handle, dir).await;
}
