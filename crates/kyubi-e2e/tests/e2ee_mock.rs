// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0, the end-to-end encryption scenarios on matrix-sdk's encryption mocks
//! ([testing-and-automation.md, E2EE scenarios](../../../docs/testing-and-automation.md#e2ee-scenarios)):
//! a kyubi account built through kyubi's own constructor and driven
//! through its actor's `AccountHandle`, against `MatrixMockServer`, with
//! `MockClientBuilder` clients as the other members. Kyubi's client takes
//! part in the mocks by restoring the token
//! `client_builder_for_crypto_end_to_end` registered for its user (Q99).
//! Fully offline, on every platform; not `#[ignore]`d, so the mock tier
//! and `just test` run them.
//!
//! Every ID here is synthetic. The mocks hold every key the clients upload,
//! so a member's device keys, identity and one-time keys reach kyubi's
//! client as they would from a homeserver; room events reach it through
//! `/v3/sync` responses this file writes, and its sends are read back from
//! the requests the mock server recorded.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eyeball_im::Vector;
use kyubi_core::egress::Stage;
use kyubi_core::network::Environment;
use kyubi_matrix::account::actor::{
    self, AccountEvent, AccountHandle as _, ActorHandle, Command, Options, SessionWriter,
};
use kyubi_matrix::account::crypto::CryptoError;
use kyubi_matrix::account::identity_reset::{
    Cause, Outcome, ResetMove, ResetReport, ResetStage, Said,
};
use kyubi_matrix::account::rows::{RoomEntry, RoomKey, RowContent, SendState, TimelineRow};
use kyubi_matrix::account::send_as::SendAs;
use kyubi_matrix::account::{AccountDirs, BackupDownload, ClientSpec, ReceiveFrom, build_client};
use kyubi_matrix::storage::{AcctId, FileStore, NetworkPolicy, SecretStore, StoreKey};
use matrix_sdk::authentication::matrix::MatrixSession;
use matrix_sdk::config::SyncSettings;
use matrix_sdk::encryption::EncryptionSettings;
use matrix_sdk::ruma::{OwnedUserId, UserId, device_id, owned_device_id, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, Request, ResponseTemplate};
use matrix_sdk::{Client, SessionMeta, SessionTokens};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

/// How long one step may take against the in-process mocks.
const STEP: Duration = Duration::from_secs(30);

/// The room every scenario here runs in.
const ROOM: &str = "!rotation:hs.test";

/// Its name, as the room list shows it.
const ROOM_NAME: &str = "rotation";

const ALICE: &str = "@alice:hs.test";
const BOB: &str = "@bob:hs.test";
const CARL: &str = "@carl:hs.test";

/// A temporary data root, removed on drop.
struct TempRoot(std::path::PathBuf);

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.0);
    }
}

/// One `m.room.member` state event.
fn member(user: &str, membership: &str, sender: &str, n: usize) -> Value {
    json!({
        "type": "m.room.member",
        "state_key": user,
        "sender": sender,
        "event_id": format!("$member-{n}:hs.test"),
        "origin_server_ts": 1_700_000_000_000_u64 + n as u64,
        "content": { "membership": membership },
    })
}

/// One state event with an empty state key.
fn state(kind: &str, content: &Value, n: usize) -> Value {
    json!({
        "type": kind,
        "state_key": "",
        "sender": BOB,
        "event_id": format!("$state-{n}:hs.test"),
        "origin_server_ts": 1_700_000_000_000_u64 + n as u64,
        "content": content,
    })
}

/// The mock homeserver's view of the room: who is joined, which the
/// `/members` answer reads.
#[derive(Clone, Default)]
struct Members(Arc<Mutex<Vec<(String, String)>>>);

impl Members {
    fn set(&self, user: &str, membership: &str) {
        let mut all = self.0.lock().expect("the members lock");
        all.retain(|(u, _)| u != user);
        all.push((user.to_owned(), membership.to_owned()));
    }

    fn events(&self) -> Vec<Value> {
        self.0
            .lock()
            .expect("the members lock")
            .iter()
            .enumerate()
            .map(|(n, (u, m))| member(u, m, u, 100 + n))
            .collect()
    }
}

/// The scenario's mock homeserver and the two other members' clients.
struct Scene {
    server: MatrixMockServer,
    members: Members,
    bob: Client,
    carl: Client,
    batch: AtomicUsize,
}

/// The encryption settings the other members' clients are built with: each
/// bootstraps its own cross-signing identity, as kyubi's client does, so
/// kyubi's `IdentityBasedStrategy` (MSC4153) shares room keys with their
/// devices.
fn cross_signing() -> EncryptionSettings {
    EncryptionSettings {
        auto_enable_cross_signing: true,
        ..EncryptionSettings::default()
    }
}

impl Scene {
    /// The mock server with the crypto endpoints, the members' clients, and
    /// every endpoint kyubi's actor reaches while it opens the room and
    /// sends. Alice's token is the first registered, `TOKEN_0`.
    async fn new() -> Self {
        let server = MatrixMockServer::new().await;
        server.mock_crypto_endpoints_preset().await;
        server
            .mock_versions()
            .with_simplified_sliding_sync()
            .ok()
            .mount()
            .await;
        server
            .mock_sliding_sync()
            .ok_json(json!({ "pos": "0" }))
            .mount()
            .await;
        let _alice = server.client_builder_for_crypto_end_to_end(
            user_id!("@alice:hs.test"),
            device_id!("ALICEDEV"),
        );
        let bob = server
            .client_builder_for_crypto_end_to_end(user_id!("@bob:hs.test"), device_id!("BOBDEV"))
            .on_builder(|b| b.with_encryption_settings(cross_signing()))
            .build()
            .await;
        let carl = server
            .client_builder_for_crypto_end_to_end(user_id!("@carl:hs.test"), device_id!("CARLDEV"))
            .on_builder(|b| b.with_encryption_settings(cross_signing()))
            .build()
            .await;
        bob.encryption().wait_for_e2ee_initialization_tasks().await;
        carl.encryption().wait_for_e2ee_initialization_tasks().await;

        let members = Members::default();
        for user in [ALICE, BOB, CARL] {
            members.set(user, "join");
        }
        let answer = members.clone();
        Mock::given(method("GET"))
            .and(path_regex(r"^/_matrix/client/v3/rooms/[^/]+/members$"))
            .respond_with(move |_: &Request| {
                ResponseTemplate::new(200).set_body_json(json!({ "chunk": answer.events() }))
            })
            .named("the room's members")
            .mount(server.server())
            .await;
        Mock::given(method("GET"))
            .and(path_regex(r"^/_matrix/client/v3/rooms/[^/]+/messages$"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({ "chunk": [], "start": "p0" })),
            )
            .named("no older messages")
            .mount(server.server())
            .await;
        let sent = Arc::new(AtomicUsize::new(0));
        Mock::given(method("PUT"))
            .and(path_regex(
                r"^/_matrix/client/v3/rooms/[^/]+/send/m\.room\.encrypted/[^/]+$",
            ))
            .respond_with(move |_: &Request| {
                let n = sent.fetch_add(1, Ordering::SeqCst);
                ResponseTemplate::new(200)
                    .set_body_json(json!({ "event_id": format!("$sent-{n}:hs.test") }))
            })
            .named("an encrypted send")
            .mount(server.server())
            .await;
        Mock::given(method("PUT"))
            .and(path_regex(r"^/_matrix/client/v3/sendToDevice/[^/]+/[^/]+$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
            .named("a to-device message")
            .mount(server.server())
            .await;
        Self {
            server,
            members,
            bob,
            carl,
            batch: AtomicUsize::new(1),
        }
    }

    /// Runs one `/v3/sync` on `client` with `response` as the answer.
    async fn sync(&self, client: &Client, mut response: Value) {
        let n = self.batch.fetch_add(1, Ordering::SeqCst);
        response["next_batch"] = json!(format!("s{n}"));
        let guard = Mock::given(method("GET"))
            .and(path("/_matrix/client/v3/sync"))
            .respond_with(ResponseTemplate::new(200).set_body_json(response))
            .up_to_n_times(1)
            .expect(1)
            .named("one sync")
            .mount_as_scoped(self.server.server())
            .await;
        client
            .sync_once(SyncSettings::default().timeout(Duration::ZERO))
            .await
            .expect("the sync is answered");
        drop(guard);
    }

    /// Has `client` track `users` and sync until it holds their device keys
    /// and identities, as a homeserver's device-list changes would bring.
    async fn learn(&self, client: &Client, users: &[&str]) {
        let users: Vec<OwnedUserId> = users
            .iter()
            .map(|u| UserId::parse(*u).expect("a synthetic user ID"))
            .collect();
        client
            .update_tracked_users_for_testing(users.iter().map(AsRef::as_ref))
            .await;
        self.sync(client, json!({})).await;
        self.sync(client, json!({})).await;
    }

    /// The encrypted room joined by Alice, Bob and Carl, as Alice's first
    /// sync of it brings it.
    async fn join_room(&self, alice: &Client) {
        let mut events = vec![
            state("m.room.create", &json!({ "room_version": "11" }), 1),
            state(
                "m.room.encryption",
                &json!({ "algorithm": "m.megolm.v1.aes-sha2" }),
                2,
            ),
            state("m.room.name", &json!({ "name": ROOM_NAME }), 3),
            state(
                "m.room.history_visibility",
                &json!({ "history_visibility": "shared" }),
                4,
            ),
        ];
        events.extend(self.members.events());
        self.sync(
            alice,
            json!({
                "rooms": { "join": { ROOM: {
                    "state": { "events": events },
                    "timeline": { "events": [], "limited": false, "prev_batch": "p0" },
                    "summary": { "m.joined_member_count": 3, "m.invited_member_count": 0 },
                }}}
            }),
        )
        .await;
    }

    /// Carl's membership changes to `membership`, sent by `sender`, and
    /// Alice's next sync brings the change.
    async fn carl_becomes(&self, alice: &Client, membership: &str, sender: &str) {
        self.members.set(CARL, membership);
        self.sync(
            alice,
            json!({
                "rooms": { "join": { ROOM: {
                    "timeline": {
                        "events": [member(CARL, membership, sender, 200)],
                        "limited": false,
                        "prev_batch": "p1",
                    },
                    "summary": { "m.joined_member_count": 2, "m.invited_member_count": 0 },
                }}}
            }),
        )
        .await;
    }

    /// Each encrypted send the server received, in order: its Megolm
    /// session ID.
    async fn sessions(&self) -> Vec<String> {
        self.requests(r"/send/m.room.encrypted/")
            .await
            .iter()
            .map(|body| {
                body["session_id"]
                    .as_str()
                    .expect("an encrypted send names its session")
                    .to_owned()
            })
            .collect()
    }

    /// The bodies of the requests whose path holds `part`, in order.
    async fn requests(&self, part: &str) -> Vec<Value> {
        self.server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| r.url.path().contains(part))
            .map(|r| serde_json::from_slice(&r.body).unwrap_or(Value::Null))
            .collect()
    }

    /// The users the to-device messages received after the first `skip`
    /// were addressed to.
    async fn to_device_users_after(&self, skip: usize) -> Vec<String> {
        self.requests("/sendToDevice/")
            .await
            .iter()
            .skip(skip)
            .flat_map(|body| {
                body["messages"]
                    .as_object()
                    .map_or_else(Vec::new, |m| m.keys().cloned().collect::<Vec<_>>())
            })
            .collect()
    }
}

/// Kyubi's account: its client built through `build_client` and restored
/// with `TOKEN_0`, and its running actor.
struct Account {
    _root: TempRoot,
    acct: AcctId,
    client: Client,
    handle: ActorHandle,
    events: mpsc::UnboundedReceiver<AccountEvent>,
    rooms: Vector<RoomEntry>,
    rows: std::collections::HashMap<RoomKey, Vector<TimelineRow>>,
    /// Every report of an identity reset, in order.
    resets: Vec<ResetReport>,
}

impl Account {
    /// Alice's client, through kyubi's constructor, restored with the token
    /// the mocks map to her; her cross-signing bootstrap has finished.
    async fn client(server: &MatrixMockServer) -> (Client, SessionWriter, TempRoot, AcctId) {
        let mut raw = [0u8; 8];
        getrandom::fill(&mut raw).expect("randomness");
        let root = TempRoot(
            std::env::temp_dir().join(format!("kyubi-t0-e2ee-{:016x}", u64::from_le_bytes(raw))),
        );
        let acct = AcctId::new_random();
        let store: Arc<dyn SecretStore> =
            Arc::new(FileStore::new(&root.0.join("secrets")).expect("fixture store"));
        let key = Arc::new(StoreKey::create(store.as_ref(), acct).expect("store key"));
        let dirs = AccountDirs::new(&root.0.join("data"), &root.0.join("cache"), acct);
        let uri = server.uri();
        let harness = [kyubi_matrix::account::url_parts(&uri, "harness").expect("harness URL")];
        let spec = ClientSpec {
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
            threading: kyubi_matrix::account::Threading::Off,
            versions: kyubi_matrix::account::Versions::Discover,
        };
        let client = build_client(&spec).await.expect("build");
        client
            .restore_session(MatrixSession {
                meta: SessionMeta {
                    user_id: user_id!("@alice:hs.test").to_owned(),
                    device_id: owned_device_id!("ALICEDEV"),
                },
                tokens: SessionTokens {
                    access_token: "TOKEN_0".to_owned(),
                    refresh_token: None,
                },
            })
            .await
            .expect("restore");
        client
            .encryption()
            .wait_for_e2ee_initialization_tasks()
            .await;
        let writer = SessionWriter {
            store,
            data: dirs.data.clone(),
            acct,
            key,
        };
        (client, writer, root, acct)
    }

    async fn start(client: Client, writer: SessionWriter, root: TempRoot, acct: AcctId) -> Self {
        let (handle, events) = actor::start_with(acct, client.clone(), writer, Options::default())
            .await
            .expect("the actor starts");
        Self {
            _root: root,
            acct,
            client,
            handle,
            events,
            rooms: Vector::new(),
            rows: std::collections::HashMap::new(),
            resets: Vec::new(),
        }
    }

    fn apply(&mut self, event: AccountEvent) {
        match event {
            AccountEvent::Rooms(diffs) => {
                for diff in diffs {
                    diff.apply(&mut self.rooms);
                }
            }
            AccountEvent::Timeline { room, diffs, .. } => {
                let rows = self.rows.entry(room).or_default();
                for diff in diffs {
                    diff.apply(rows);
                }
            }
            AccountEvent::IdentityReset(report) => self.resets.push(report),
            _ => {}
        }
    }

    /// Makes a move of the identity reset, which the actor takes.
    async fn reset_move(&self, by_user: ResetMove) {
        let (done, taken) = oneshot::channel();
        self.handle
            .command(Command::ResetIdentity { by_user, done })
            .expect("the actor runs");
        let taken = taken.await.expect("the actor answers");
        taken.expect("the actor takes the move");
    }

    /// Waits for a report of the reset after the first `skip` that `wanted`
    /// takes, and returns it.
    async fn reset_until(
        &mut self,
        what: &str,
        skip: usize,
        wanted: impl Fn(&ResetReport) -> bool,
    ) -> ResetReport {
        self.until(what, |a| a.resets.iter().skip(skip).any(&wanted))
            .await;
        let mut after = self.resets.iter().skip(skip);
        after
            .find(|r| wanted(r))
            .cloned()
            .expect("the report is there")
    }

    #[expect(
        clippy::panic,
        reason = "a test helper that fails the test with what it waited for"
    )]
    async fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let deadline = tokio::time::Instant::now() + STEP;
        while !done(self) {
            let event = tokio::time::timeout_at(deadline, self.events.recv())
                .await
                .unwrap_or_else(|_| panic!("timed out waiting for {what}"))
                .expect("the actor is running");
            self.apply(event);
        }
    }

    async fn room(&mut self) -> RoomKey {
        self.until("the room in the room list", |a| {
            a.rooms.iter().any(|e| e.name == ROOM_NAME)
        })
        .await;
        self.rooms
            .iter()
            .find(|e| e.name == ROOM_NAME)
            .map(|e| e.room)
            .expect("the room is listed")
    }

    fn open(&self, room: RoomKey) {
        self.handle
            .command(Command::OpenTimeline {
                room,
                claims: kyubi_matrix::account::filter::TimelineClaims::none(),
            })
            .expect("the actor takes commands");
        self.handle
            .command(Command::FetchTimelines)
            .expect("the actor takes commands");
    }

    /// Sends `body` through the actor and waits until the server took it.
    async fn send(&mut self, room: RoomKey, body: &str) {
        let (done, queued) = oneshot::channel();
        self.handle
            .command(Command::SendText {
                send_as: SendAs::new(self.acct),
                room,
                body: body.to_owned().into(),
                done,
            })
            .expect("the actor takes commands");
        let mut queued = std::pin::pin!(queued);
        let deadline = tokio::time::Instant::now() + STEP;
        loop {
            tokio::select! {
                answer = &mut queued => {
                    answer.expect("the actor answers").expect("the message is queued");
                    break;
                }
                event = self.events.recv() => self.apply(event.expect("the actor is running")),
                () = tokio::time::sleep_until(deadline) => {
                    #[expect(clippy::panic, reason = "a test helper that fails the test")]
                    { panic!("the send was not queued in time") }
                }
            }
        }
        self.until("the message to be sent", |a| {
            a.rows.get(&room).is_some_and(|rows| {
                rows.iter().any(|r| {
                    matches!(r.send_state, SendState::Sent | SendState::Remote)
                        && matches!(&r.content, RowContent::Message { body: b, .. } if b == body)
                })
            })
        })
        .await;
    }

    async fn stop(self) {
        let (done, stopped) = oneshot::channel();
        self.handle
            .command(Command::Stop { done })
            .expect("the actor runs");
        stopped.await.expect("the actor stopped");
    }
}

/// The key-rotation scenario's steps up to the membership change: Alice,
/// kyubi's account, sends twice in the room shared with Bob and Carl.
async fn two_sends_before(scene: &Scene) -> (Account, RoomKey) {
    let (client, writer, root, acct) = Account::client(&scene.server).await;
    scene.learn(&client, &[BOB, CARL]).await;
    scene.learn(&scene.bob, &[ALICE]).await;
    scene.learn(&scene.carl, &[ALICE]).await;
    scene.join_room(&client).await;
    let mut alice = Account::start(client, writer, root, acct).await;
    let room = alice.room().await;
    alice.open(room);
    alice.send(room, "first").await;
    alice.send(room, "second").await;
    (alice, room)
}

/// What both key-rotation tests assert once Carl is gone: the two sends
/// before the change share one Megolm session, the send after it uses a
/// new one, and the new session's key went to Bob's device and not to
/// Carl's.
async fn rotated_after(scene: &Scene, mut alice: Account, room: RoomKey, why: &str) {
    let before = scene.sessions().await;
    assert_eq!(before.len(), 2, "two encrypted sends: {before:?}");
    assert_eq!(
        before[0], before[1],
        "the sends before the change share a session"
    );
    let to_device_before = scene.requests("/sendToDevice/").await.len();
    alice
        .until("the membership change applied", |a| {
            a.client
                .get_room(matrix_sdk::ruma::room_id!("!rotation:hs.test"))
                .is_some_and(|r| r.joined_members_count() == 2)
        })
        .await;
    alice.send(room, "third").await;
    let after = scene.sessions().await;
    assert_eq!(after.len(), 3, "three encrypted sends: {after:?}");
    assert_ne!(
        after[2], after[0],
        "the send after {why} uses a new session"
    );
    let users = scene.to_device_users_after(to_device_before).await;
    assert!(
        users.iter().any(|u| u == BOB),
        "the new session's key went to Bob: {users:?}"
    );
    assert!(
        !users.iter().any(|u| u == CARL),
        "nothing went to Carl after {why}: {users:?}"
    );
    alice.stop().await;
}

/// Key rotation, a member leaves: kyubi's next message in the room is sent
/// under a new Megolm session whose key the member who left never gets.
#[tokio::test(flavor = "multi_thread")]
async fn a_member_who_leaves_ends_the_rooms_megolm_session() {
    let scene = Scene::new().await;
    let (alice, room) = two_sends_before(&scene).await;
    scene.carl_becomes(&alice.client, "leave", CARL).await;
    rotated_after(&scene, alice, room, "the leave").await;
}

/// Key rotation, a member is banned: as for a leave, kyubi's next message
/// is sent under a new session that the banned member's device does not
/// receive.
#[tokio::test(flavor = "multi_thread")]
async fn a_member_who_is_banned_ends_the_rooms_megolm_session() {
    let scene = Scene::new().await;
    let (alice, room) = two_sends_before(&scene).await;
    scene.carl_becomes(&alice.client, "ban", BOB).await;
    rotated_after(&scene, alice, room, "the ban").await;
}

/// The page on which the mock's authorization server would have the user
/// approve a reset.
const APPROVAL: &str = "https://auth.hs.test/account?action=org.matrix.cross_signing_reset";

/// An identity reset on a server that wants it approved on a page of its
/// own (MSC4312's `m.oauth` stage, which matrix-sdk asks about every half
/// second). The page's address is reported; the wait can be cancelled and
/// ends the reset with nothing changed; sync rests while it lasts (B333). A
/// second reset goes on by itself once the approval counts. While one stands, the account asks no other
/// device to verify it and makes no recovery key.
#[tokio::test(flavor = "multi_thread")]
async fn a_reset_waits_for_the_approval_and_can_be_cancelled() {
    let scene = Scene::new().await;
    let (client, writer, root, acct) = Account::client(&scene.server).await;
    scene.learn(&client, &[ALICE]).await;
    let approved = Arc::new(AtomicBool::new(false));
    let asks = Arc::clone(&approved);
    let answers = Arc::new(AtomicUsize::new(0));
    let answered = Arc::clone(&answers);
    Mock::given(method("POST"))
        .and(path_regex(
            r"^/_matrix/client/.*/keys/device_signing/upload$",
        ))
        .and(move |_: &Request| !asks.load(Ordering::SeqCst))
        .respond_with(move |_: &Request| {
            answered.fetch_add(1, Ordering::SeqCst);
            ResponseTemplate::new(401).set_body_json(json!({
                "session": "approval",
                "flows": [{ "stages": ["m.oauth"] }],
                "params": { "m.oauth": { "url": APPROVAL } },
            }))
        })
        .with_priority(1)
        .named("new signing keys, not approved yet")
        .mount(scene.server.server())
        .await;
    let mut alice = Account::start(client, writer, root, acct).await;
    let identity = master_key(&alice.client).await;

    alice.reset_move(ResetMove::Confirm).await;
    let asked = alice
        .reset_until("the approval page", 0, |r| r.stage == ResetStage::Approval)
        .await;
    assert_eq!(asked.approval.as_deref(), Some(APPROVAL));
    let (done, verified) = oneshot::channel();
    alice
        .handle
        .command(Command::RequestOwnVerification { done })
        .expect("the actor runs");
    let verified = verified.await.expect("the actor answers");
    assert!(matches!(verified, Err(CryptoError::Resetting)));
    let (done, renewed) = oneshot::channel();
    alice
        .handle
        .command(Command::RenewRecoveryKey { done })
        .expect("the actor runs");
    let renewed = renewed.await.expect("the actor answers");
    assert!(matches!(renewed, Err(CryptoError::Resetting)));

    alice.reset_move(ResetMove::Approved).await;
    alice
        .reset_until("the wait for the approval", 0, |r| {
            r.stage == ResetStage::CheckingApproval { cancelled: false }
        })
        .await;
    // Sync has stopped once the keys are offered.
    let before = answers.load(Ordering::SeqCst);
    asked_again(&answers, before + 1).await;
    let synced = scene.requests("/sync").await.len();
    asked_again(&answers, before + 3).await;
    assert_eq!(
        scene.requests("/sync").await.len(),
        synced,
        "sync rests while the server is asked to take the keys"
    );
    alice.reset_move(ResetMove::Cancel).await;
    let cancelled = Some(Said::Ended(Outcome::Unchanged(Cause::Cancelled)));
    alice
        .reset_until("the end of the cancelled reset", 0, |r| {
            r.stage == ResetStage::Idle && r.said == cancelled
        })
        .await;
    assert_eq!(
        master_key(&alice.client).await,
        identity,
        "a cancelled reset changes nothing"
    );
    let deadline = tokio::time::Instant::now() + STEP;
    while scene.requests("/sync").await.len() == synced {
        assert!(
            tokio::time::Instant::now() < deadline,
            "sync goes on after the reset"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let first = alice.resets.len();
    alice.reset_move(ResetMove::Confirm).await;
    alice
        .reset_until("the approval page again", first, |r| {
            r.stage == ResetStage::Approval
        })
        .await;
    alice.reset_move(ResetMove::Approved).await;
    approved.store(true, Ordering::SeqCst);
    alice
        .reset_until("the steps after the approval", first, |r| {
            r.stage == ResetStage::Signing
        })
        .await;
    assert_ne!(
        master_key(&alice.client).await,
        identity,
        "the server took a new identity"
    );
    alice.stop().await;
}

/// Waits until the server has answered `count` offers of new keys.
async fn asked_again(answers: &AtomicUsize, count: usize) {
    let deadline = tokio::time::Instant::now() + STEP;
    while answers.load(Ordering::SeqCst) < count {
        assert!(
            tokio::time::Instant::now() < deadline,
            "the server is asked again"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// The public master key of the client's own identity, in its store.
async fn master_key(client: &Client) -> Option<String> {
    let user = client.user_id().expect("the client is signed in");
    let identity = client.encryption().get_user_identity(user).await;
    let identity = identity.expect("the store is read")?;
    let key = identity.master_key().get_first_key()?;
    Some(key.to_base64())
}
