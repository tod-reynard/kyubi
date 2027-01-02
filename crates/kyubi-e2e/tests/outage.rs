// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0, an account through an outage (D107, bug B2): a running account
//! actor on a client built by kyubi's own constructor, against
//! `MatrixMockServer`, reached through the harness relay
//! (`kyubi_e2e_peer::relay::Relay`), which can cut the network. The
//! account's network is dropped and restored, and the account syncs again
//! in the same actor, on the same client and service, without a restart of
//! kyubi: the done condition of the `TODO.md` items "Accounts come back
//! after a lost network or a sleep" and "A network outage is shown as an
//! error" (`Offline`, then `Syncing`). What the account's send queue kept
//! after a failure goes out again, once (D320, bug B39).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use kyubi_core::account_state::AccountState;
use kyubi_core::egress::Stage;
use kyubi_core::layout::AcctRef;
use kyubi_core::network::Environment;
use kyubi_core::send::{FocusFacts, PanelContext, ReceiptKind, ReceiptPermit, receipt_permit};
use kyubi_e2e_peer::relay::Relay;
use kyubi_matrix::account::actor::{
    self, AccountEvent, AccountHandle, ActorHandle, Command, Options, RestartBounds, SessionWriter,
};
use kyubi_matrix::account::polls::PollCommand;
use kyubi_matrix::account::read_only::READ_ONLY;
use kyubi_matrix::account::receipts::ReceiptCommand;
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::account::rows::{RoomKey, RowContent, RowThread};
use kyubi_matrix::account::send_as::{CONFIRM_SEND, MARKDOWN, SendAs};
use kyubi_matrix::account::threads::{self, ThreadCommand, ThreadKey};
use kyubi_matrix::account::wake::{self, WakeCause};
use kyubi_matrix::account::{
    AccountDirs, BackupDownload, ClientSpec, ReceiveFrom, Threading, Versions, build_client,
    url_parts,
};
use kyubi_matrix::storage::{AcctId, FileStore, NetworkPolicy, SecretStore, StoreKey};
use matrix_sdk::authentication::matrix::MatrixSession;
use matrix_sdk::ruma::events::room::message::RoomMessageEventContent;
use matrix_sdk::ruma::{RoomId, event_id, owned_device_id, room_id, user_id};
use matrix_sdk::send_queue::RoomSendQueueUpdate;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, Request, Respond, ResponseTemplate};
use matrix_sdk::{Client, SessionMeta, SessionTokens};
use serde_json::json;
use tokio::sync::{mpsc, oneshot};
use tracing_subscriber::filter::Targets;
use tracing_subscriber::layer::SubscriberExt as _;

/// A directory removed when the test ends.
struct TempRoot(std::path::PathBuf);

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.0);
    }
}

/// An account's actor whose homeserver is reached through a relay.
struct Account {
    handle: ActorHandle,
    events: mpsc::UnboundedReceiver<AccountEvent>,
    /// The client the actor runs on, to put requests in its send queue.
    client: Client,
    disk: Disk,
}

/// What an account leaves on disk between two runs of kyubi.
struct Disk {
    root: TempRoot,
    acct: AcctId,
    store: Arc<dyn SecretStore>,
    key: Arc<StoreKey>,
}

impl Account {
    /// Alice's account, restored on a client built by kyubi's constructor
    /// for `homeserver`, with the restart bounds given.
    async fn start(homeserver: &str, bounds: RestartBounds) -> Self {
        let mut raw = [0u8; 8];
        getrandom::fill(&mut raw).expect("randomness");
        let root = TempRoot(
            std::env::temp_dir().join(format!("kyubi-t0-outage-{:016x}", u64::from_le_bytes(raw))),
        );
        let acct = AcctId::new_random();
        let store: Arc<dyn SecretStore> =
            Arc::new(FileStore::new(&root.0.join("secrets")).expect("fixture store"));
        let key = Arc::new(StoreKey::create(store.as_ref(), acct).expect("store key"));
        let disk = Disk {
            root,
            acct,
            store,
            key,
        };
        Self::start_from(homeserver, bounds, disk).await
    }

    /// The same, from what an earlier run left on `disk`.
    async fn start_from(homeserver: &str, bounds: RestartBounds, disk: Disk) -> Self {
        let Disk {
            root,
            acct,
            store,
            key,
        } = &disk;
        let acct = *acct;
        let dirs = AccountDirs::new(&root.0.join("data"), &root.0.join("cache"), acct);
        let client = build_client(&ClientSpec {
            homeserver,
            network: &NetworkPolicy::Direct,
            stage: Stage::Account,
            env: Environment::Plain,
            harness: &[url_parts(homeserver, "harness").expect("harness URL")],
            dirs: &dirs,
            store_key: key,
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
                    // The token the mock server's endpoints ask for.
                    access_token: "1234".to_owned(),
                    refresh_token: None,
                },
            })
            .await
            .expect("restore");
        let writer = SessionWriter {
            store: Arc::clone(store),
            data: root.0.join("data"),
            acct,
            key: Arc::clone(key),
        };
        let options = Options {
            restart_bounds: Some(bounds),
            room_settings: Some(private_receipts()),
            ..Options::default()
        };
        let (handle, events) = actor::start_with(acct, client.clone(), writer, options)
            .await
            .expect("the actor starts");
        Self {
            handle,
            events,
            client,
            disk,
        }
    }

    /// The states the account publishes until `want`, which must come
    /// within `limit`.
    async fn until(&mut self, want: AccountState, limit: Duration) -> Vec<AccountState> {
        let mut seen = Vec::new();
        let waited = tokio::time::timeout(limit, async {
            while let Some(event) = self.events.recv().await {
                if let AccountEvent::State(state) = event {
                    seen.push(state);
                    if state == want {
                        return;
                    }
                }
            }
        })
        .await;
        assert!(
            waited.is_ok() && seen.last() == Some(&want),
            "no {want:?} within {limit:?}: {seen:?}"
        );
        seen
    }

    /// The states the account publishes within `span`.
    async fn during(&mut self, span: Duration) -> Vec<AccountState> {
        let mut seen = Vec::new();
        let _ended = tokio::time::timeout(span, async {
            while let Some(event) = self.events.recv().await {
                if let AccountEvent::State(state) = event {
                    seen.push(state);
                }
            }
        })
        .await;
        seen
    }

    /// Queues a message and waits until the queue has heard that the server
    /// took it. A network cut before that would have it sent again, under
    /// the same transaction ID.
    async fn send(&self, body: &str) {
        let mut updates = self.client.send_queue().subscribe();
        self.queue(body).await;
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                let update = updates.recv().await.expect("the queue's updates");
                if let RoomSendQueueUpdate::SentEvent { .. } = update.update {
                    return;
                }
            }
        })
        .await
        .expect("the server takes the message");
    }

    /// Puts a message in the send queue of the test's room, as the
    /// composer does through a timeline. The room is there soon after the
    /// account shows `Syncing`, not always at once.
    async fn queue(&self, body: &str) {
        let room = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Some(room) = self.client.get_room(kept_room()) {
                    return room;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the room is synced");
        let _handle = room
            .send_queue()
            .send(RoomMessageEventContent::text_plain(body).into())
            .await
            .expect("the message is queued");
    }

    /// Stops the actor, and hands back what it leaves on disk.
    async fn stop(self) -> Disk {
        let (done, stopped) = oneshot::channel();
        self.handle
            .command(Command::Stop { done })
            .expect("the actor runs");
        tokio::time::timeout(Duration::from_secs(30), stopped)
            .await
            .expect("the stop within the time")
            .expect("the actor stopped");
        self.disk
    }
}

/// Settings under which read receipts are private, no room is read-only and
/// no message is asked about.
fn private_receipts() -> RoomSettingsLookups {
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            if let Some(lookup) = request.into_lookup() {
                let answer = lookup.keys.iter().map(|key| match key.as_str() {
                    READ_ONLY => Some(json!(false)),
                    CONFIRM_SEND => Some(json!("never")),
                    MARKDOWN => Some(json!(true)),
                    "privacy.activity.read_receipts" => Some(json!("private")),
                    _ => None,
                });
                let _answered = lookup.reply.send(answer.collect());
            }
        }
    });
    route
}

/// The mock server with `/versions`, and a relay in front of it.
async fn server() -> (MatrixMockServer, Relay) {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_simplified_sliding_sync()
        .ok()
        .mount()
        .await;
    let relay = Relay::start(*server.server().address())
        .await
        .expect("the relay starts");
    (server, relay)
}

/// An empty sliding-sync answer.
fn synced() -> serde_json::Value {
    json!({ "pos": "0" })
}

/// How many sliding-sync requests reached the server.
async fn syncs(server: &MatrixMockServer) -> usize {
    server
        .server()
        .received_requests()
        .await
        .expect("wiremock records requests")
        .iter()
        .filter(|request| request.url.path().ends_with("simplified_msc3575/sync"))
        .count()
}

/// How many of them were the room list's.
async fn list_syncs(server: &MatrixMockServer) -> usize {
    let requests = server.server().received_requests().await;
    let requests = requests.expect("wiremock records requests");
    requests
        .iter()
        .filter(|request| {
            request
                .body_json::<serde_json::Value>()
                .is_ok_and(|body| body["conn_id"] == "room-list")
        })
        .count()
}

/// Answers what the SDK asks for the user's keys, with none, so that it does
/// not ask at every sync.
async fn serve_keys(server: &MatrixMockServer) {
    Mock::given(method("POST"))
        .and(path_regex(".*/keys/query$"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "device_keys": { "@alice:hs.test": {} } })),
        )
        .mount(server.server())
        .await;
}

/// How many requests for users' keys reached the server.
async fn key_queries(server: &MatrixMockServer) -> usize {
    let requests = server.server().received_requests().await;
    let requests = requests.expect("wiremock records requests");
    requests
        .iter()
        .filter(|request| request.url.path().ends_with("/keys/query"))
        .count()
}

/// Short bounds, so that the test's restarts come within a second.
const QUICK: RestartBounds = RestartBounds {
    first_ms: 100,
    cap_ms: 400,
    wake_ms: 50,
};

/// B2, D107: the account's network is dropped and restored. It shows
/// `Offline` (a failed transport, no answer), stays so while its restarts
/// fail, and syncs again once the network is back, in the same actor; the
/// first response brings it back to `Syncing`.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_syncs_again_after_its_network_comes_back() {
    let (server, relay) = server().await;
    server.mock_sliding_sync().ok_json(synced()).mount().await;
    let mut account = Account::start(relay.url(), QUICK).await;
    let _first = account
        .until(AccountState::Syncing, Duration::from_secs(30))
        .await;

    relay.cut(true);
    let _lost = account
        .until(AccountState::Offline, Duration::from_secs(60))
        .await;
    // Several restarts fail while the network is down (100–400 ms apart):
    // the account stays offline, and the service's own `Running` at each
    // start does not show it syncing.
    let down = account.during(Duration::from_secs(3)).await;
    assert!(
        down.iter().all(|state| *state == AccountState::Offline),
        "while the network is down: {down:?}"
    );

    let before = syncs(&server).await;
    relay.cut(false);
    let back = account
        .until(AccountState::Syncing, Duration::from_secs(30))
        .await;
    let (synced, before_it) = back.split_last().expect("at least the one awaited");
    assert_eq!(*synced, AccountState::Syncing);
    assert!(
        before_it
            .iter()
            .all(|state| *state == AccountState::Offline),
        "back from offline: {back:?}"
    );
    assert!(
        syncs(&server).await > before,
        "sync requests reach the server again"
    );
    let _disk = account.stop().await;
}

/// D396: an account asks for its own user's keys once, 5 seconds after its
/// network came back, for a device that was added while it did (B457).
#[tokio::test(flavor = "multi_thread")]
async fn a_returned_network_has_the_own_keys_asked_for_once() {
    let (server, relay) = server().await;
    server.mock_sliding_sync().ok_json(synced()).mount().await;
    serve_keys(&server).await;
    let mut account = Account::start(relay.url(), QUICK).await;
    let _first = account
        .until(AccountState::Syncing, Duration::from_secs(30))
        .await;
    // Past the question of its start, and past the one D393 has after it: this
    // server keeps no signature of the device. The next is 30 seconds on.
    let _asked = account.during(Duration::from_secs(12)).await;

    relay.cut(true);
    let _lost = account
        .until(AccountState::Offline, Duration::from_secs(60))
        .await;
    let before = key_queries(&server).await;
    relay.cut(false);
    let _back = account
        .until(AccountState::Syncing, Duration::from_secs(30))
        .await;
    let _asked = account.during(Duration::from_secs(12)).await;
    assert_eq!(key_queries(&server).await, before + 1, "asked once");
    let _disk = account.stop().await;
}

/// How many polls the room of [`PollRoom`] holds. Each draws a wait of its
/// own, any second from none to 30, so that all of them take longer than 20
/// seconds is a chance of (10/31)^12, about one in a million.
const POLLS: usize = 12;

/// The room with the polls, given once to the room list's connection; every
/// other sync is answered with nothing new after a short wait.
struct PollRoom(Mutex<Option<serde_json::Value>>);

impl PollRoom {
    fn new() -> Self {
        let event = |id: usize, kind: &str, key: Option<&str>, content: serde_json::Value| {
            let mut event = json!({
                "type": kind,
                "event_id": format!("${kind}{id}:hs.test"),
                "sender": "@other:hs.test",
                "origin_server_ts": 1_000,
                "content": content,
            });
            if let Some(key) = key {
                event["state_key"] = json!(key);
            }
            event
        };
        let poll = json!({
            "org.matrix.msc3381.poll.start": {
                "question": { "org.matrix.msc1767.text": "Lunch?" },
                "kind": "org.matrix.msc3381.poll.disclosed",
                "max_selections": 1,
                "answers": [
                    { "id": "a", "org.matrix.msc1767.text": "Pizza" },
                    { "id": "b", "org.matrix.msc1767.text": "Soup" },
                ],
            },
        });
        let create = json!({ "room_version": "11", "creator": "@other:hs.test" });
        let polls: Vec<_> = (0..POLLS)
            .map(|id| event(id, "org.matrix.msc3381.poll.start", None, poll.clone()))
            .collect();
        Self(Mutex::new(Some(json!({
            "pos": "1",
            "lists": { "all_rooms": { "count": 1 } },
            "rooms": {
                "!polls:hs.test": {
                    "name": "Polls",
                    "initial": true,
                    "required_state": [event(0, "m.room.create", Some(""), create)],
                    "timeline": polls,
                }
            },
        }))))
    }
}

impl Respond for PollRoom {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let room_list = serde_json::from_slice::<serde_json::Value>(&request.body)
            .is_ok_and(|body| body["conn_id"] == "room-list");
        let first = room_list
            .then(|| self.0.lock().ok().and_then(|mut first| first.take()))
            .flatten();
        match first {
            Some(body) => ResponseTemplate::new(200).set_body_json(body),
            None => ResponseTemplate::new(200)
                .set_body_json(json!({ "pos": "2" }))
                .set_delay(Duration::from_millis(50)),
        }
    }
}

/// PL-26 in a running account: a poll whose votes could not be loaded is
/// asked for again after the network comes back, and not only by its own
/// retry, whose first wait is 30 seconds at the least. A return draws a
/// wait of up to 30 seconds for each poll, so the room holds several, and
/// one of the waits ends well before that retry could. The network goes
/// only once: a wait that ends after it went, but before the account shows
/// `Offline`, asks into the dead network, and the server never hears it.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_poll_is_asked_for_again_after_an_outage() {
    let (server, relay) = server().await;
    Mock::given(method("POST"))
        .and(path_regex(r"simplified_msc3575/sync$"))
        .respond_with(PollRoom::new())
        .mount(server.server())
        .await;
    // `/relations` has no mock, so every back-fill of the votes fails.
    let mut account = Account::start(relay.url(), QUICK).await;
    let room = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            if let Some(AccountEvent::Rooms(diffs)) = account.events.recv().await {
                let mut rooms = eyeball_im::Vector::new();
                for diff in diffs {
                    diff.apply(&mut rooms);
                }
                if let Some(entry) = rooms.iter().next() {
                    return entry.room;
                }
            }
        }
    })
    .await
    .expect("the room is listed");
    for command in [
        Command::OpenTimeline {
            room,
            claims: kyubi_matrix::account::filter::TimelineClaims::none(),
        },
        Command::Polls(PollCommand::Room { room, active: true }),
        Command::FetchTimelines,
    ] {
        account.handle.command(command).expect("the actor runs");
    }
    let asked = async |want: usize, limit: Duration| {
        tokio::time::timeout(limit, async {
            loop {
                let requests = server.server().received_requests().await;
                let requests = requests.unwrap_or_default();
                let relations = requests
                    .iter()
                    .filter(|r| r.url.path().contains("/relations/"));
                if relations.count() >= want {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .is_ok()
    };
    assert!(
        asked(1, Duration::from_secs(20)).await,
        "the votes are asked for"
    );
    let first = tokio::time::Instant::now();
    assert!(
        asked(POLLS, Duration::from_secs(5)).await,
        "every poll's votes are asked for"
    );
    relay.cut(true);
    let _lost = account
        .until(AccountState::Offline, Duration::from_secs(20))
        .await;
    relay.cut(false);
    let _back = account
        .until(AccountState::Syncing, Duration::from_secs(20))
        .await;
    let left = Duration::from_secs(29).saturating_sub(first.elapsed());
    assert!(
        asked(POLLS + 1, left).await,
        "no return asked for the votes again"
    );
    account.stop().await;
}

/// D107: an error that is no lost network, a sync the server refuses,
/// shows `Error`, and the account syncs again once the server answers.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_syncs_again_after_its_server_refused_a_sync() {
    let (server, relay) = server().await;
    let working = server
        .mock_sliding_sync()
        .ok_json(synced())
        .mount_as_scoped()
        .await;
    let mut account = Account::start(relay.url(), QUICK).await;
    let _first = account
        .until(AccountState::Syncing, Duration::from_secs(30))
        .await;

    drop(working);
    let refusing = server
        .mock_sliding_sync()
        .respond_with_code_and_json(
            400,
            json!({ "errcode": "M_BAD_JSON", "error": "refused by the test" }),
        )
        .mount_as_scoped()
        .await;
    let failed = account
        .until(AccountState::Error, Duration::from_secs(60))
        .await;
    assert!(
        !failed.contains(&AccountState::Offline),
        "a server's answer is no lost network: {failed:?}"
    );

    drop(refusing);
    server.mock_sliding_sync().ok_json(synced()).mount().await;
    let _back = account
        .until(AccountState::Syncing, Duration::from_secs(30))
        .await;
    let _disk = account.stop().await;
}

/// D107: a wake brings an offline account back within its short delay,
/// long before the delay its failure armed.
#[tokio::test(flavor = "multi_thread")]
async fn a_wake_brings_an_offline_account_back_before_its_delay() {
    let (server, relay) = server().await;
    server.mock_sliding_sync().ok_json(synced()).mount().await;
    let slow = RestartBounds {
        first_ms: 120_000,
        cap_ms: 120_000,
        wake_ms: 50,
    };
    let mut account = Account::start(relay.url(), slow).await;
    let _first = account
        .until(AccountState::Syncing, Duration::from_secs(30))
        .await;

    relay.cut(true);
    let _lost = account
        .until(AccountState::Offline, Duration::from_secs(60))
        .await;
    relay.cut(false);
    // The failure's restart is a minute away at least; the wake's comes
    // within 50 ms. The actor publishes `Offline` before it hands the
    // failure to its command loop, and a wake served between the two is
    // replaced by the failure's delay, so the test wakes again every 2 s,
    // as the next one does.
    let mut seen = Vec::new();
    for _ in 0..10 {
        account
            .handle
            .command(Command::Wake)
            .expect("the actor runs");
        seen = account.during(Duration::from_secs(2)).await;
        if seen.contains(&AccountState::Syncing) {
            break;
        }
    }
    assert!(
        seen.contains(&AccountState::Syncing),
        "no sync within 20 s of the wakes: {seen:?}"
    );
    let _disk = account.stop().await;
}

/// D107, the platform's hooks: a resume and a network change, as
/// `kyubi-platform` reports them, each bring an offline account back
/// within the wake's short delay, long before the delay its failure armed.
/// The reports go through the conversion the app uses
/// (`kyubi_matrix::account::wake::wake_all`), which sends the actor
/// `Command::Wake`.
#[tokio::test(flavor = "multi_thread")]
async fn a_reported_resume_and_network_change_bring_an_offline_account_back() {
    let (server, relay) = server().await;
    server.mock_sliding_sync().ok_json(synced()).mount().await;
    let slow = RestartBounds {
        first_ms: 120_000,
        cap_ms: 120_000,
        wake_ms: 50,
    };
    let mut account = Account::start(relay.url(), slow).await;
    let _first = account
        .until(AccountState::Syncing, Duration::from_secs(30))
        .await;

    for cause in [WakeCause::Resumed, WakeCause::NetworkChanged] {
        relay.cut(true);
        let _lost = account
            .until(AccountState::Offline, Duration::from_secs(60))
            .await;
        relay.cut(false);
        // The failure's restart is two minutes away; the wake's comes
        // within 50 ms. The actor publishes `Offline` before it hands the
        // failure to its command loop, so a wake served between the two is
        // replaced by the failure's delay (the shell-reviewer's F3 and F4,
        // 2026-12-19). The test then wakes again, every 2 s until the
        // account is back, all well within the failure's two minutes.
        let mut seen = Vec::new();
        for _ in 0..10 {
            let handles: [&dyn AccountHandle; 1] = [&account.handle];
            assert_eq!(wake::wake_all(handles, cause), 1, "{cause:?}");
            seen = account.during(Duration::from_secs(2)).await;
            if seen.contains(&AccountState::Syncing) {
                break;
            }
        }
        assert!(
            seen.contains(&AccountState::Syncing),
            "{cause:?}: no sync within 20 s of the wakes: {seen:?}"
        );
    }
    let _disk = account.stop().await;
}

/// D107: a signed-out account is never started again. The server rejects
/// the account's token during a sync; the failure arms a restart, but once
/// the account is signed out no timer sends another sync (the shell reads
/// `restart_due` when its timer ends, stale input (a) of verification.md
/// §45).
#[tokio::test(flavor = "multi_thread")]
async fn a_signed_out_account_is_not_started_again() {
    let (server, relay) = server().await;
    let working = server
        .mock_sliding_sync()
        .ok_json(synced())
        .mount_as_scoped()
        .await;
    serve_keys(&server).await;
    let mut account = Account::start(relay.url(), QUICK).await;
    let _first = account
        .until(AccountState::Syncing, Duration::from_secs(30))
        .await;

    // Time for the account to hear that it is online.
    let _online = account.during(Duration::from_secs(1)).await;
    drop(working);
    server
        .mock_sliding_sync()
        .respond_with_code_and_json(
            401,
            json!({
                "errcode": "M_UNKNOWN_TOKEN",
                "error": "rejected by the test",
                "soft_logout": false,
            }),
        )
        .mount()
        .await;
    let _rejected = account
        .until(AccountState::SignedOut, Duration::from_secs(30))
        .await;
    // A restart the failure armed before the rejection was heard may still
    // send one request; after that, nothing.
    let _settled = account.during(Duration::from_secs(1)).await;
    let before = syncs(&server).await;
    let queries = key_queries(&server).await;
    // Several of QUICK's windows (at most 400 ms each), and the end of the
    // wait before the own user's keys are asked for (D396).
    let later = account.during(Duration::from_secs(8)).await;
    assert_eq!(
        key_queries(&server).await,
        queries,
        "a signed-out account asks for no keys (AS-2)"
    );
    assert_eq!(
        syncs(&server).await,
        before,
        "a signed-out account sends no sync"
    );
    assert!(
        later.iter().all(|state| *state == AccountState::SignedOut),
        "it stays signed out: {later:?}"
    );
    let _disk = account.stop().await;
}

/// Captures what the account logs, in memory.
#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Captured {
    /// The failures counted at each delay armed so far
    /// (`account.sync_restart_armed`).
    fn counts(&self) -> Vec<u32> {
        let log = String::from_utf8_lossy(&self.0.lock().expect("lock")).into_owned();
        log.split_whitespace()
            .filter_map(|word| word.strip_prefix("failures="))
            .map(|count| count.parse().expect("a count"))
            .collect()
    }

    /// Waits until the counts are as `enough` asks, and answers them.
    async fn armed(&self, enough: impl Fn(&[u32]) -> bool) -> Vec<u32> {
        tokio::time::timeout(Duration::from_secs(60), async {
            loop {
                let counts = self.counts();
                if enough(&counts) {
                    return counts;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the delays are armed")
    }
}

impl std::io::Write for Captured {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .map_err(|_poisoned| std::io::Error::other("a poisoned log buffer"))?
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// D107, SY-3: once the account's room list runs again, its count of
/// failures starts over, so the next outage begins with the shortest delay
/// and not where the last one ended.
#[tokio::test(flavor = "multi_thread")]
async fn a_recovered_account_starts_its_delays_over() {
    let captured = Captured::default();
    let writer = captured.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || writer.clone())
        .with_ansi(false)
        .with_max_level(tracing::Level::DEBUG)
        .finish()
        .with(Targets::new().with_target("kyubi_matrix", tracing::Level::DEBUG));
    // Global: the account's tasks run on the runtime's worker threads.
    // nextest runs each test in its own process.
    tracing::subscriber::set_global_default(subscriber).expect("one subscriber per test process");
    let (server, relay) = server().await;
    server.mock_sliding_sync().ok_json(synced()).mount().await;
    let growing = RestartBounds {
        first_ms: 100,
        cap_ms: 3_000,
        wake_ms: 50,
    };
    let mut account = Account::start(relay.url(), growing).await;
    let _first = account
        .until(AccountState::Syncing, Duration::from_secs(30))
        .await;

    // A long outage: several restarts fail. How long that takes is not
    // fixed: the SDK may try a request three times, over 1.5 s, before it
    // reports a failure.
    relay.cut(true);
    let _lost = account
        .until(AccountState::Offline, Duration::from_secs(60))
        .await;
    captured
        .armed(|counts| counts.last().is_some_and(|count| *count >= 3))
        .await;
    relay.cut(false);
    let _back = account
        .until(AccountState::Syncing, Duration::from_secs(30))
        .await;
    // The room list's `Running` comes with its second response, which the
    // SDK has taken in before it sends the third request after it. The
    // server answers at once, so the third is soon there; one more may have
    // been on its way when they were counted.
    let before = list_syncs(&server).await;
    tokio::time::timeout(Duration::from_secs(30), async {
        while list_syncs(&server).await < before + 4 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the room list goes on");
    let _running = account.during(Duration::from_millis(500)).await;
    let long = captured.counts().len();

    // A short outage: its first failure counts as the first, whose delay is
    // the shortest.
    relay.cut(true);
    let _lost_again = account
        .until(AccountState::Offline, Duration::from_secs(60))
        .await;
    relay.cut(false);
    let _back_again = account
        .until(AccountState::Syncing, Duration::from_secs(30))
        .await;
    let all = captured.armed(|counts| counts.len() > long).await;
    assert_eq!(
        all.get(long),
        Some(&1),
        "the count starts over: {all:?}, of them {long} in the long outage"
    );
    let _disk = account.stop().await;
}

/// The room the kept sends go to.
fn kept_room() -> &'static RoomId {
    room_id!("!kept:hs.test")
}

/// A sliding-sync answer with [`kept_room`], joined and not encrypted, from
/// a server that says the account has `rooms` rooms.
fn synced_room(rooms: usize) -> serde_json::Value {
    let state = |kind: &str, key: &str, id: &str, content: serde_json::Value| {
        json!({
            "type": kind,
            "state_key": key,
            "event_id": id,
            "sender": "@alice:hs.test",
            "origin_server_ts": 1_000,
            "content": content,
        })
    };
    json!({
        "pos": "0",
        "lists": { "all_rooms": { "count": rooms } },
        "rooms": {
            kept_room().as_str(): {
                "initial": true,
                "membership": "join",
                "required_state": [
                    state("m.room.create", "", "$create:hs.test", json!({ "room_version": "11" })),
                    state(
                        "m.room.member",
                        "@alice:hs.test",
                        "$member:hs.test",
                        json!({ "membership": "join" }),
                    ),
                ],
                "timeline": [],
            },
        },
    })
}

/// The bodies of the messages that reached the server, in their order.
async fn sent(server: &MatrixMockServer) -> Vec<String> {
    server
        .server()
        .received_requests()
        .await
        .expect("wiremock records requests")
        .iter()
        .filter(|request| request.url.path().contains("/send/m.room.message/"))
        .map(|request| {
            let content: serde_json::Value =
                serde_json::from_slice(&request.body).expect("a JSON body");
            content["body"].as_str().expect("a body").to_owned()
        })
        .collect()
}

/// Waits until `want` messages reached the server, at most `limit`.
async fn until_sent(server: &MatrixMockServer, want: usize, limit: Duration) -> Vec<String> {
    let end = tokio::time::Instant::now() + limit;
    loop {
        let bodies = sent(server).await;
        if bodies.len() >= want || tokio::time::Instant::now() >= end {
            return bodies;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// The server's answers to a sync, to the encryption state of [`kept_room`] and,
/// when `takes` is set, to a message.
async fn answers(server: &MatrixMockServer, takes: bool) {
    server
        .mock_sliding_sync()
        .ok_json(synced_room(1))
        .mount()
        .await;
    server.mock_room_state_encryption().plain().mount().await;
    if takes {
        server
            .mock_room_send()
            .ok(event_id!("$sent:hs.test"))
            .mount()
            .await;
    }
}

/// B39, D320: two messages sent while the network is down stay in the
/// queue, and once the account syncs again each reaches the server in one
/// request, in their order. The mock server takes every request it hears,
/// so a request whose answer is lost is not tried here.
#[tokio::test(flavor = "multi_thread")]
async fn messages_sent_during_an_outage_go_out_once_after_it() {
    let (server, relay) = server().await;
    answers(&server, true).await;
    let mut account = Account::start(relay.url(), QUICK).await;
    let _first = account
        .until(AccountState::Syncing, Duration::from_secs(30))
        .await;
    account.send("before").await;
    assert_eq!(sent(&server).await, ["before"]);

    relay.cut(true);
    let _lost = account
        .until(AccountState::Offline, Duration::from_secs(60))
        .await;
    account.queue("first").await;
    account.queue("second").await;
    // Long enough for the send to fail and for several of the timer's
    // windows, whose switches an offline account drops.
    let _down = account.during(Duration::from_secs(5)).await;
    assert_eq!(sent(&server).await, ["before"], "the network is down");

    relay.cut(false);
    let _back = account
        .until(AccountState::Syncing, Duration::from_secs(30))
        .await;
    assert_eq!(
        until_sent(&server, 3, Duration::from_secs(20)).await,
        ["before", "first", "second"]
    );
    let _later = account.during(Duration::from_secs(2)).await;
    assert_eq!(sent(&server).await.len(), 3, "none goes out twice");
    let _disk = account.stop().await;
}

/// B39, D320: a message whose send fails while the account goes on syncing
/// goes out by the timer, with no step of the account's state to ask.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_the_server_failed_to_take_is_sent_again() {
    let (server, relay) = server().await;
    answers(&server, false).await;
    let failing = server.mock_room_send().error500().mount_as_scoped().await;
    let mut account = Account::start(relay.url(), QUICK).await;
    let _first = account
        .until(AccountState::Syncing, Duration::from_secs(30))
        .await;
    let mut updates = account.client.send_queue().subscribe();
    account.queue("kept").await;
    // The queue's own quick tries are over once it reports the failure.
    let (recoverable, error) = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let update = updates.recv().await.expect("the queue's updates");
            if let RoomSendQueueUpdate::SendError {
                is_recoverable,
                error,
                ..
            } = update.update
            {
                return (is_recoverable, error);
            }
        }
    })
    .await
    .expect("the send fails within the time");
    assert!(
        recoverable,
        "a server's own failure is one the queue recovers from: {error:?}"
    );

    drop(failing);
    server
        .mock_room_send()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    let taken = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let update = updates.recv().await.expect("the queue's updates");
            if let RoomSendQueueUpdate::SentEvent { .. } = update.update {
                return;
            }
        }
    })
    .await;
    assert!(
        taken.is_ok(),
        "the message goes out once the server takes it"
    );
    let states = account.during(Duration::from_millis(200)).await;
    assert!(
        states.iter().all(|state| *state == AccountState::Syncing),
        "the account synced all along: {states:?}"
    );
    let _disk = account.stop().await;
}

/// D320: what an earlier run of kyubi left unsent goes out with the first
/// sync of the next one, with its room not opened.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_left_unsent_goes_out_in_the_next_run() {
    let (server, relay) = server().await;
    answers(&server, true).await;
    let mut account = Account::start(relay.url(), QUICK).await;
    let _first = account
        .until(AccountState::Syncing, Duration::from_secs(30))
        .await;
    account.send("sent").await;
    assert_eq!(sent(&server).await, ["sent"]);
    relay.cut(true);
    account.queue("left").await;
    let _down = account.during(Duration::from_secs(3)).await;
    let disk = account.stop().await;
    relay.cut(false);
    // The room's sending task may outlive the actor; it takes no request.
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(
        sent(&server).await,
        ["sent"],
        "nothing goes out after a stop"
    );

    let mut account = Account::start_from(relay.url(), QUICK, disk).await;
    let _again = account
        .until(AccountState::Syncing, Duration::from_secs(30))
        .await;
    assert_eq!(
        until_sent(&server, 2, Duration::from_secs(20)).await,
        ["sent", "left"]
    );
    let _later = account.during(Duration::from_secs(2)).await;
    assert_eq!(sent(&server).await.len(), 2, "it goes out once");
    let _disk = account.stop().await;
}

/// D320: what an earlier run left unsent waits until this run's room list
/// is complete, so that it goes out by what its room is now and not by what
/// the store last knew of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_left_unsent_waits_for_this_runs_rooms() {
    let (server, relay) = server().await;
    server.mock_room_state_encryption().plain().mount().await;
    server
        .mock_room_send()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    let whole = server
        .mock_sliding_sync()
        .ok_json(synced_room(1))
        .mount_as_scoped()
        .await;
    let mut account = Account::start(relay.url(), QUICK).await;
    let _first = account
        .until(AccountState::Syncing, Duration::from_secs(30))
        .await;
    account.send("sent").await;
    assert_eq!(sent(&server).await, ["sent"]);
    relay.cut(true);
    account.queue("left").await;
    let _down = account.during(Duration::from_secs(3)).await;
    let disk = account.stop().await;
    drop(whole);
    relay.cut(false);

    // In the next run the server counts a second room, which it has not
    // sent yet, and later no more.
    let partly = server
        .mock_sliding_sync()
        .ok_json(synced_room(2))
        .mount_as_scoped()
        .await;
    let mut account = Account::start_from(relay.url(), QUICK, disk).await;
    let _again = account
        .until(AccountState::Syncing, Duration::from_secs(30))
        .await;
    let _waiting = account.during(Duration::from_secs(3)).await;
    assert_eq!(
        sent(&server).await,
        ["sent"],
        "the room list is not complete"
    );

    drop(partly);
    server
        .mock_sliding_sync()
        .ok_json(synced_room(1))
        .mount()
        .await;
    assert_eq!(
        until_sent(&server, 2, Duration::from_secs(20)).await,
        ["sent", "left"]
    );
    let _disk = account.stop().await;
}

/// NP-4, B266: a stop does not wait behind the command being carried out,
/// here a sign-out the server does not answer, and no sync follows it.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_ends_an_account_in_the_middle_of_a_request() {
    use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
    use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};

    let (server, relay) = server().await;
    server.mock_sliding_sync().ok_json(synced()).mount().await;
    Mock::given(method("POST"))
        .and(path_regex("/logout$"))
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(60)))
        .mount(server.server())
        .await;
    let mut account = Account::start(relay.url(), QUICK).await;
    let _first = account
        .until(AccountState::Syncing, Duration::from_secs(30))
        .await;
    let (done, signed_out) = oneshot::channel();
    account
        .handle
        .command(Command::SignOut { done })
        .expect("the actor runs");
    let asked = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let requests = server.server().received_requests().await;
            if requests
                .expect("wiremock records requests")
                .iter()
                .any(|request| request.url.path().ends_with("/logout"))
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    asked.await.expect("the sign-out reaches the server");

    let stopping = tokio::time::Instant::now();
    let _disk = account.stop().await;
    let took = stopping.elapsed();
    assert!(took < Duration::from_secs(10), "stopped after {took:?}");
    assert!(signed_out.await.is_err(), "the sign-out was dropped");
    // A request that left before the stop may still be on its way through the
    // relay.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let before = syncs(&server).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(syncs(&server).await, before, "no sync after the stop");
}

/// [`synced_room`] with a message in its timeline, whose older messages the
/// server has not sent.
fn synced_message() -> serde_json::Value {
    let mut answer = synced_room(1);
    let room = &mut answer["rooms"][kept_room().as_str()];
    room["limited"] = json!(true);
    room["prev_batch"] = json!("older");
    room["timeline"] = json!([{
        "type": "m.room.message",
        "event_id": "$heard:hs.test",
        "sender": "@other:hs.test",
        "origin_server_ts": 2_000,
        "content": { "msgtype": "m.text", "body": "heard" },
    }]);
    answer
}

/// What an ailing server does with a request.
#[derive(Clone, Copy, Debug)]
enum Ails {
    /// What stands before it answers that it is not there.
    Gateway,
    /// It takes the request and says nothing.
    Silent,
}

impl Ails {
    fn answer(self) -> ResponseTemplate {
        match self {
            Self::Gateway => ResponseTemplate::new(502),
            Self::Silent => ResponseTemplate::new(200)
                .set_body_json(json!({}))
                .set_delay(Duration::from_secs(300)),
        }
    }
}

/// Waits until a request whose path holds `part` has reached the server.
async fn until_asked(server: &MatrixMockServer, part: &str) {
    let asked = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let requests = server.server().received_requests().await;
            let requests = requests.expect("wiremock records requests");
            if requests.iter().any(|r| r.url.path().contains(part)) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(asked.is_ok(), "nothing asked for {part}");
}

/// Asserts that no request whose path holds `part` reaches the server now
/// that the account has stopped (NP-4). A gateway's answer is met with
/// another request within two seconds.
async fn no_more_asked(server: &MatrixMockServer, part: &str) {
    let count = async || {
        let requests = server.server().received_requests().await;
        let requests = requests.expect("wiremock records requests");
        requests
            .iter()
            .filter(|r| r.url.path().contains(part))
            .count()
    };
    // A request that left before the stop may still be on its way through the
    // relay.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let before = count().await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(count().await, before, "{part} is asked for after the stop");
}

impl Account {
    /// The key of the test's room, once it is listed.
    async fn listed(&mut self) -> RoomKey {
        tokio::time::timeout(Duration::from_secs(30), async {
            let mut rooms = eyeball_im::Vector::new();
            loop {
                if let Some(AccountEvent::Rooms(diffs)) = self.events.recv().await {
                    for diff in diffs {
                        diff.apply(&mut rooms);
                    }
                    if let Some(entry) = rooms.iter().next() {
                        return entry.room;
                    }
                }
            }
        })
        .await
        .expect("the room is listed")
    }

    /// Opens the room, waits until its message is in its timeline, and gives
    /// the thread the message is a reply in, if it is one.
    async fn open(&mut self, room: RoomKey) -> Option<ThreadKey> {
        self.handle
            .command(Command::OpenTimeline {
                room,
                claims: kyubi_matrix::account::filter::TimelineClaims::none(),
            })
            .expect("the actor runs");
        self.handle
            .command(Command::FetchTimelines)
            .expect("the actor runs");
        tokio::time::timeout(Duration::from_secs(20), async {
            // An opening starts with all rows. What comes before that belongs
            // to an earlier one.
            let mut shown = None;
            loop {
                if let Some(AccountEvent::Timeline { diffs, .. }) = self.events.recv().await {
                    for diff in diffs {
                        if matches!(diff, eyeball_im::VectorDiff::Reset { .. }) {
                            shown = Some(eyeball_im::Vector::new());
                        }
                        if let Some(rows) = &mut shown {
                            diff.apply(rows);
                        }
                    }
                    let mut rows = shown.iter().flatten();
                    if let Some(row) =
                        rows.find(|row| matches!(row.content, RowContent::Message { .. }))
                    {
                        return match &row.thread {
                            Some(RowThread::Reply { thread }) => Some(*thread),
                            _ => None,
                        };
                    }
                }
            }
        })
        .await
        .expect("the message is shown")
    }

    /// Sends `body` as the composer does. The account must take it soon,
    /// whatever its server does: until then the draft stays in the composer
    /// and nothing on screen says that it was sent.
    async fn compose(&self, room: RoomKey, body: &str) {
        let (done, taken) = actor::send_reply();
        self.handle
            .command(Command::SendText {
                send_as: SendAs::new(self.disk.acct),
                room,
                body: body.into(),
                done,
            })
            .expect("the actor runs");
        tokio::time::timeout(Duration::from_secs(5), taken)
            .await
            .expect("the message is taken within the time")
            .expect("the actor answers")
            .expect("the message is queued");
    }

    /// The permit of the read receipt that the focused panel of `room` asks
    /// for.
    fn read(&self, room: RoomKey) -> ReceiptPermit {
        let panel = PanelContext {
            account: AcctRef::new(1),
            acct: kyubi_core::key_pool::AcctId::new(self.disk.acct.as_u128()),
            room: room.0,
            thread: None,
        };
        let focus = FocusFacts {
            panel: Some(panel),
            composer_focused: true,
            draft_nonempty: false,
            at_tail: true,
            window_active: true,
            covered: false,
        };
        receipt_permit(focus, panel, ReceiptKind::Read).expect("a permit")
    }
}

/// B1260: a read receipt the server does not take holds no message back. It
/// went out from the loop that takes the user's messages, and the SDK
/// repeats it for up to 15 minutes while a gateway answers for the server.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_is_taken_while_a_read_receipt_waits() {
    for ails in [Ails::Gateway, Ails::Silent] {
        let (server, relay) = server().await;
        server
            .mock_sliding_sync()
            .ok_json(synced_message())
            .mount()
            .await;
        server.mock_room_state_encryption().plain().mount().await;
        Mock::given(method("POST"))
            .and(path_regex("/receipt/"))
            .respond_with(ails.answer())
            .mount(server.server())
            .await;
        let mut account = Account::start(relay.url(), QUICK).await;
        let room = account.listed().await;
        let _thread = account.open(room).await;
        account
            .handle
            .command(Command::Receipts(ReceiptCommand::Permitted(
                account.read(room),
            )))
            .expect("the actor runs");
        until_asked(&server, "/receipt/").await;
        account.compose(room, "said").await;
        let _disk = account.stop().await;
        no_more_asked(&server, "/receipt/").await;
    }
}

/// B1261: a room whose older messages the server does not send can be
/// written in: opening it waited for them, and so did every message.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_is_taken_while_a_room_waits_for_its_older_ones() {
    for ails in [Ails::Gateway, Ails::Silent] {
        let (server, relay) = server().await;
        server
            .mock_sliding_sync()
            .ok_json(synced_message())
            .mount()
            .await;
        server.mock_room_state_encryption().plain().mount().await;
        Mock::given(method("GET"))
            .and(path_regex("/messages$"))
            .respond_with(ails.answer())
            .mount(server.server())
            .await;
        let mut account = Account::start(relay.url(), QUICK).await;
        let room = account.listed().await;
        let _thread = account.open(room).await;
        until_asked(&server, "/messages").await;
        account.compose(room, "said").await;
        // Closed and opened again while the first request is still out.
        account
            .handle
            .command(Command::CloseTimeline { room })
            .expect("the actor runs");
        let _thread = account.open(room).await;
        account.compose(room, "said again").await;
        let _disk = account.stop().await;
        no_more_asked(&server, "/messages").await;
    }
}

/// B1261, B1264: so it is with a thread, both while its replies are awaited
/// and while the receipt of a press of "Mark read" is out.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_is_taken_while_a_thread_waits() {
    for ails in [Ails::Gateway, Ails::Silent] {
        let (server, relay) = server().await;
        let mut answer = synced_message();
        answer["rooms"][kept_room().as_str()]["timeline"][0]["content"]["m.relates_to"] =
            json!({ "rel_type": "m.thread", "event_id": "$root:hs.test" });
        server.mock_sliding_sync().ok_json(answer).mount().await;
        server.mock_room_state_encryption().plain().mount().await;
        for (asks, part) in [("GET", "/relations/"), ("POST", "/receipt/")] {
            Mock::given(method(asks))
                .and(path_regex(part))
                .respond_with(ails.answer())
                .mount(server.server())
                .await;
        }
        let mut account = Account::start(relay.url(), QUICK).await;
        let room = account.listed().await;
        let thread = account.open(room).await.expect("a reply in a thread");
        account
            .handle
            .command(Command::Threads(ThreadCommand::Open { room, thread }))
            .expect("the actor runs");
        until_asked(&server, "/relations/").await;
        account.compose(room, "said").await;
        let (done, read) = threads::reply();
        account
            .handle
            .command(Command::Threads(ThreadCommand::MarkRead {
                room,
                thread,
                done,
            }))
            .expect("the actor runs");
        until_asked(&server, "/receipt/").await;
        account.compose(room, "said too").await;
        // The user waits for both, so the account is not paused under them.
        assert!(account.handle.busy() > 0, "{ails:?}");
        let _disk = account.stop().await;
        assert!(read.await.is_err(), "nothing says that it was sent");
        no_more_asked(&server, "/receipt/").await;
    }
}

/// B1262: nor does a message wait for what the server says it can do, which
/// is read at each start and after each outage.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_is_taken_while_the_servers_abilities_are_read() {
    for ails in [Ails::Gateway, Ails::Silent] {
        let (server, relay) = server().await;
        server
            .mock_sliding_sync()
            .ok_json(synced_message())
            .mount()
            .await;
        server.mock_room_state_encryption().plain().mount().await;
        Mock::given(method("GET"))
            .and(path_regex("/capabilities$"))
            .respond_with(ails.answer())
            .mount(server.server())
            .await;
        let mut account = Account::start(relay.url(), QUICK).await;
        let room = account.listed().await;
        let _thread = account.open(room).await;
        account
            .handle
            .command(Command::RefreshServerFacts {
                policy: kyubi_core::egress::NetworkPolicy::Direct,
                capabilities: vec!["m.change_password".to_owned()],
            })
            .expect("the actor runs");
        until_asked(&server, "/capabilities").await;
        account.compose(room, "said").await;
        // Nobody waits for them, so they keep no account from being paused.
        let idle = tokio::time::timeout(Duration::from_secs(5), async {
            while account.handle.busy() > 0 {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        });
        assert!(idle.await.is_ok(), "{ails:?}: still busy");
        let _disk = account.stop().await;
        no_more_asked(&server, "/capabilities").await;
    }
}
