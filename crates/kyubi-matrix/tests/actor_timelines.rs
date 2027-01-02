// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of a started actor's live timelines against matrix-sdk's
//! `MatrixMockServer`: a client built through `build_client`, with its
//! SQLite stores and a restored session, as an account's actor holds it,
//! and the actor's own `SyncService` over simplified sliding sync. The
//! tests send the actor the UI's commands and read what reaches the
//! homeserver. Every identifier is synthetic.

use std::collections::{BTreeSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eyeball_im::{Vector, VectorDiff};
use kyubi_core::attachment::NameMode;
use kyubi_core::egress::Stage;
use kyubi_core::layout::AcctRef;
use kyubi_core::message_arrivals::Came;
use kyubi_core::network::Environment;
use kyubi_core::quiet::Mute;
use kyubi_core::send::PrivacyRead;
use kyubi_core::space::{BrowserContext, hierarchy_permit};
use kyubi_matrix::account::actor::{
    self, AccountEvent, AccountHandle as _, ActorHandle, Command, Events, Options, PageAnswer,
    SendError, SessionWriter, page_reply, resets_list,
};
use kyubi_matrix::account::attachments::{self, NotSent, Reviewed, ReviewedFile, RoomAttachments};
use kyubi_matrix::account::bots::{Listing, RoomCommands};
use kyubi_matrix::account::broadcast::{
    BroadcastCommand, BroadcastError, BroadcastSend, KEEP_OUT, KeptOut,
};
use kyubi_matrix::account::crypto::{CryptoError, InviteKey, Invitee};
use kyubi_matrix::account::edits::RedactRights;
use kyubi_matrix::account::filter::TimelineClaims;
use kyubi_matrix::account::focused::FocusEvent;
use kyubi_matrix::account::held::Held;
use kyubi_matrix::account::image_packs::ImagePack;
use kyubi_matrix::account::levels::Levels;
use kyubi_matrix::account::links::{LinkCommand, LinkError, LinkedEvent, Reach};
use kyubi_matrix::account::mentions::{DraftText, ReadAs};
use kyubi_matrix::account::moderation::ModerationEvent;
use kyubi_matrix::account::notify::{ProfileIds, ThreadsActive};
use kyubi_matrix::account::own_deleted::DeletedByOther;
use kyubi_matrix::account::own_users::OwnUsers;
use kyubi_matrix::account::polls::{PollCommand, is_poll_start};
use kyubi_matrix::account::quiet::{Parts, Quiet};
use kyubi_matrix::account::read_only::{HeldBack, READ_ONLY};
use kyubi_matrix::account::room_info::{RoomDetails, RoomInfoEvent};
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::account::rows::{
    Keys, RoomEntry, RoomKey, RowContent, RowKey, SpaceTab, TimelineRow,
};
use kyubi_matrix::account::send_as::{SendAs, Target};
use kyubi_matrix::account::spaces::{
    HierarchyUpdate, SpaceChild, SpaceTarget, join_reply, space_reply,
};
use kyubi_matrix::account::threads::{ThreadCommand, ThreadEvent, ThreadKey};
use kyubi_matrix::account::uploads::UploadNow;
use kyubi_matrix::account::{
    AccountDirs, BackupDownload, ClientSpec, ReceiveFrom, Threading, Versions, build_client,
    url_parts,
};
use kyubi_matrix::reason::Reason;
use kyubi_matrix::storage::{AcctId, FileStore, NetworkPolicy, SecretStore, StoreKey};
use kyubi_media::Prepared;
use matrix_sdk::authentication::matrix::MatrixSession;
use matrix_sdk::ruma::{EventId, RoomId, event_id, mxc_uri, owned_device_id, room_id, user_id};
use matrix_sdk::test_utils::mocks::{MatrixMockServer, RoomRelationsResponseTemplate};
use matrix_sdk::test_utils::wiremock::matchers::path_regex;
use matrix_sdk::test_utils::wiremock::{Mock, Request, Respond, ResponseTemplate};
use matrix_sdk::{Client, SessionMeta, SessionTokens};
use serde_json::{Value, json};
use tokio::sync::oneshot;

pub(crate) const ROOM: &str = "!history:hs.test";
pub(crate) const SENDER: &str = "@carol:hs.test";

/// How long one awaited step may take before the test fails.
pub(crate) const STEP: Duration = Duration::from_secs(60);

/// How long the actor's events must stay quiet for a step to count as
/// settled.
const QUIET: Duration = Duration::from_millis(750);

/// The event that turns the room's encryption on.
pub(crate) fn encryption() -> Value {
    json!({
        "type": "m.room.encryption",
        "event_id": "$encryption:hs.test",
        "sender": "@alice:hs.test",
        "origin_server_ts": 2,
        "state_key": "",
        "content": { "algorithm": "m.megolm.v1.aes-sha2" },
    })
}

/// The room's `m.room.create`.
pub(crate) fn create() -> Value {
    json!({
        "type": "m.room.create",
        "state_key": "",
        "event_id": "$create:hs.test",
        "room_id": ROOM,
        "sender": SENDER,
        "origin_server_ts": 0,
        "content": { "room_version": "11", "creator": SENDER },
    })
}

/// The room's `n`th message, counted from 1, the oldest.
fn message(n: u64) -> Value {
    json!({
        "type": "m.room.message",
        "event_id": format!("$m{n}:hs.test"),
        "room_id": ROOM,
        "sender": SENDER,
        "origin_server_ts": 1_000 + n,
        "content": { "msgtype": "m.text", "body": format!("message {n}") },
    })
}

/// A poll, newer than every message.
fn poll() -> Value {
    json!({
        "type": "org.matrix.msc3381.poll.start",
        "event_id": "$poll:hs.test",
        "room_id": ROOM,
        "sender": SENDER,
        "origin_server_ts": 5_000,
        "content": {
            "org.matrix.msc3381.poll.start": {
                "question": { "org.matrix.msc1767.text": "Tea?" },
                "answers": [
                    { "id": "a", "org.matrix.msc1767.text": "Yes" },
                    { "id": "b", "org.matrix.msc1767.text": "No" },
                ],
            },
            "org.matrix.msc1767.text": "Tea? 1. Yes 2. No",
        },
    })
}

/// Whether a row shows a poll.
fn is_poll(row: &TimelineRow) -> bool {
    is_poll_start(&row.content)
}

/// The number of the message a row shows, if it shows one of [`message`]'s.
fn number(row: &TimelineRow) -> Option<u64> {
    match &row.content {
        RowContent::Message { body, .. } => body.strip_prefix("message ")?.parse().ok(),
        _ => None,
    }
}

/// The message numbers among `rows`.
fn numbers<'r>(rows: impl IntoIterator<Item = &'r TimelineRow>) -> BTreeSet<u64> {
    rows.into_iter().filter_map(number).collect()
}

/// The room's `/messages`: the page below the token `t<k>` holds messages
/// `k`, `k - 1`, … as many as `limit` asks for, newest first, with the
/// token of the next page while older messages are left. Messages 1 to `k`
/// of the token the sync gave are the history the sync left out.
struct History;

impl Respond for History {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let (top, limit) = asked_page(request);
        ResponseTemplate::new(200).set_body_json(page_below(top, limit))
    }
}

/// The `k` of the token `t<k>` a request for a page names, and its limit.
fn asked_page(request: &Request) -> (u64, u64) {
    let mut top = 0_u64;
    let mut limit = 10_u64;
    for (name, value) in request.url.query_pairs() {
        match &*name {
            "from" => {
                top = value
                    .strip_prefix('t')
                    .and_then(|n| n.parse().ok())
                    .unwrap_or(0);
            }
            "limit" => limit = value.parse().unwrap_or(10),
            _ => {}
        }
    }
    (top, limit)
}

/// The page of `limit` messages from message `top` down.
fn page_below(top: u64, limit: u64) -> Value {
    let bottom = top.saturating_sub(limit);
    let chunk: Vec<Value> = (bottom + 1..=top).rev().map(message).collect();
    let mut body = json!({ "start": format!("t{top}"), "chunk": chunk });
    if bottom > 0 {
        body["end"] = json!(format!("t{bottom}"));
    }
    body
}

/// The sliding-sync endpoint, which both of the SDK's connections share.
///
/// `SyncService` runs the room list's connection (`conn_id` `room-list`)
/// and the encryption sync's (`encryption`) at once, against the same
/// path. An answer handed to whichever request comes first can go to the
/// encryption sync, which has no lists or room subscriptions and so
/// drops the rooms it is given (matrix-sdk 0.20.0,
/// `SlidingSync::must_process_rooms_response`); the room would then never
/// be listed. So the room goes, once, to the first request of the room
/// list's connection, read from the request's body; every other request
/// is answered with nothing new after a short wait, as a long poll would.
pub(crate) struct Syncs {
    pub(crate) first: Mutex<Option<Value>>,
}

impl Respond for Syncs {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let room_list = serde_json::from_slice::<Value>(&request.body)
            .is_ok_and(|body| body["conn_id"] == "room-list");
        let first = room_list
            .then(|| self.first.lock().ok().and_then(|mut first| first.take()))
            .flatten();
        match first {
            Some(body) => ResponseTemplate::new(200).set_body_json(body),
            None => ResponseTemplate::new(200)
                .set_body_json(json!({ "pos": "2" }))
                .set_delay(Duration::from_millis(50)),
        }
    }
}

/// [`History`], a while later.
struct SlowHistory;

impl Respond for SlowHistory {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        History
            .respond(request)
            .set_delay(Duration::from_millis(400))
    }
}

/// The first sliding-sync answer: the room, with its `m.room.create` and
/// its last `synced` messages of `history`, limited, and the token of the
/// rest.
pub(crate) fn first_sync(history: u64, synced: u64) -> Value {
    let timeline: Vec<Value> = (history - synced + 1..=history).map(message).collect();
    json!({
        "pos": "1",
        "lists": { "all_rooms": { "count": 1 } },
        "rooms": {
            ROOM: {
                "name": "History",
                "initial": true,
                "limited": true,
                "prev_batch": format!("t{}", history - synced),
                "required_state": [create()],
                "timeline": timeline,
            }
        },
    })
}

/// A restored client of `@alice:hs.test` on `server`, built through
/// `build_client` with its stores in a temporary directory, and the session
/// writer its actor is started with.
pub(crate) async fn client_and_writer(
    server: &MatrixMockServer,
    name: &str,
) -> (Client, std::path::PathBuf, SessionWriter) {
    let mut raw = [0u8; 8];
    getrandom::fill(&mut raw).expect("randomness");
    let dir =
        std::env::temp_dir().join(format!("kyubi-t0-{name}-{:016x}", u64::from_le_bytes(raw)));
    let acct = AcctId::new_random();
    let store = FileStore::new(&dir.join("secrets")).expect("fixture store");
    let key = StoreKey::create(&store, acct).expect("store key");
    let dirs = AccountDirs::new(&dir.join("data"), &dir.join("cache"), acct);
    let uri = server.uri();
    let harness = [url_parts(&uri, "harness").expect("harness URL")];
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
        threading: Threading::Off,
        versions: Versions::Discover,
    };
    let client = build_client(&spec).await.expect("build");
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
    (client, dir, writer)
}

/// A session writer like `writer`.
fn same_writer(writer: &SessionWriter) -> SessionWriter {
    SessionWriter {
        store: Arc::clone(&writer.store),
        data: writer.data.clone(),
        acct: writer.acct,
        key: Arc::clone(&writer.key),
    }
}

/// A started actor whose account has joined [`ROOM`], and what the test
/// has seen of the room's live timeline.
pub(crate) struct Account {
    pub(crate) server: MatrixMockServer,
    pub(crate) handle: ActorHandle,
    /// The actor's own client, for what a test does behind its back.
    pub(crate) client: Client,
    events: Events,
    dir: std::path::PathBuf,
    /// The session writer, for another start.
    writer: SessionWriter,
    pub(crate) room: RoomKey,
    /// The room's rows, as the actor's diffs built them.
    pub(crate) rows: Vector<TimelineRow>,
    /// The rows of the one thread a test opens.
    pub(crate) thread_rows: Vector<TimelineRow>,
    /// What the account may redact in the room, as the actor said it.
    pub(crate) rights: Vec<RedactRights>,
    /// What holds back the room's sends, as the actor said it last.
    pub(crate) held: Option<Held>,
    /// The rooms the actor lists.
    pub(crate) listed: Vector<RoomEntry>,
    /// The room's bot commands, as each answer gave them, and whether the
    /// homeserver had been heard.
    pub(crate) bot_commands: Vec<(Arc<RoomCommands>, Listing)>,
    /// The room's image packs, as each answer gave them.
    pub(crate) packs: Vec<Vec<ImagePack>>,
    /// The same of other rooms.
    pub(crate) other_packs: Vec<(RoomKey, Vec<ImagePack>)>,
    /// The account's uploads, each time it told of one.
    pub(crate) uploads: Vec<UploadNow>,
    /// The reactions the account sent most, as each report gave them.
    pub(crate) uses: Vec<Vec<String>>,
    /// The spaces the actor lists.
    pub(crate) spaces: Vector<SpaceTab>,
    /// When the messages of rows came in, as the actor said it.
    pub(crate) came: Vec<(RowKey, Came)>,
    /// For each batch that replaced the list, the messages it held.
    resets: Vec<BTreeSet<u64>>,
    /// The rows of the one event panel a test opens.
    pub(crate) focus_rows: Vector<TimelineRow>,
    /// What the followed room is, as the actor said it last.
    pub(crate) details: Option<Box<RoomDetails>>,
    /// How a room open in Manage has its name, as each read gave it.
    pub(crate) managed: Vec<Option<kyubi_core::encrypted_state::Shown>>,
    /// The rows of the one space browser a test opens.
    children: Vector<SpaceChild>,
}

impl Account {
    /// Starts an actor against a server whose room holds `history`
    /// messages, the last `synced` of them in the first sliding-sync
    /// answer, and waits until the room is listed.
    async fn start(name: &str, history: u64, synced: u64) -> Self {
        Self::start_with(name, history, synced, Options::default()).await
    }

    /// [`Self::start`], with the actor's options.
    pub(crate) async fn start_with(
        name: &str,
        history: u64,
        synced: u64,
        options: Options,
    ) -> Self {
        let syncs = Syncs {
            first: Mutex::new(Some(first_sync(history, synced))),
        };
        Self::start_over(name, syncs, options, async |_| {}).await
    }

    /// Starts an actor with `options` against a server that answers sliding
    /// sync with `syncs`, whose first answer lists the room, once `earlier`
    /// has done to the client what an earlier run left.
    pub(crate) async fn start_over(
        name: &str,
        syncs: impl Respond + 'static,
        options: Options,
        earlier: impl AsyncFnOnce(&Client),
    ) -> Self {
        let server = MatrixMockServer::new().await;
        server
            .mock_versions()
            .with_simplified_sliding_sync()
            .ok()
            .mount()
            .await;
        // The room once, to the room list's connection; then answers that
        // hold nothing new (`Syncs`).
        server.mock_sliding_sync().respond_with(syncs).mount().await;
        // The prebuilt mock expects the mock server's default access token,
        // and this client was restored with its own.
        server
            .mock_room_messages()
            .ignore_access_token()
            .respond_with(History)
            .mount()
            .await;
        if options.pool.is_some() {
            let version = server.mock_add_room_keys_version();
            version.ignore_access_token().ok().mount().await;
        }
        // For an account that an earlier run gave a key backup.
        server
            .mock_add_room_keys_version()
            .ignore_access_token()
            .ok()
            .mount()
            .await;
        let (client, dir, writer) = client_and_writer(&server, name).await;
        earlier(&client).await;
        Self::run(server, client, dir, writer, options).await
    }

    /// Stops the actor and starts one again on what the first left on disk.
    pub(crate) async fn start_again(self, options: Options) -> Self {
        let (done, stopped) = oneshot::channel();
        self.command(Command::Stop { done });
        let stopped = tokio::time::timeout(STEP, stopped).await;
        stopped
            .expect("the actor stops in time")
            .expect("it stopped");
        drop(self.events);
        // The actor closed the client's stores.
        self.client.resume().await.expect("the stores open again");
        let writer = same_writer(&self.writer);
        Self::run(self.server, self.client, self.dir, writer, options).await
    }

    /// Starts the actor and waits until it lists the room.
    async fn run(
        server: MatrixMockServer,
        client: Client,
        dir: std::path::PathBuf,
        writer: SessionWriter,
        options: Options,
    ) -> Self {
        let kept = same_writer(&writer);
        if let Some(pool) = &options.pool {
            pool.register(writer.acct, "profile", 0);
        }
        if let Some(pool) = &options.pool {
            // As the account manager does for every account.
            pool.register(writer.acct, "default", 0);
        }
        let (handle, mut events) = actor::start_with(writer.acct, client.clone(), writer, options)
            .await
            .expect("the actor starts");
        let (room, listed) = tokio::time::timeout(STEP, async {
            loop {
                if let AccountEvent::Rooms(diffs) = events.recv().await.expect("the actor runs") {
                    let mut listed = Vector::new();
                    for diff in diffs {
                        diff.apply(&mut listed);
                    }
                    if let Some(room) = listed.iter().next().map(|entry: &RoomEntry| entry.room) {
                        return (room, listed);
                    }
                }
            }
        })
        .await
        .expect("the room is listed");
        Self {
            server,
            handle,
            client,
            events,
            dir,
            writer: kept,
            room,
            rows: Vector::new(),
            thread_rows: Vector::new(),
            uses: Vec::new(),
            rights: Vec::new(),
            held: None,
            listed,
            bot_commands: Vec::new(),
            packs: Vec::new(),
            other_packs: Vec::new(),
            uploads: Vec::new(),
            spaces: Vector::new(),
            came: Vec::new(),
            resets: Vec::new(),
            focus_rows: Vector::new(),
            details: None,
            children: Vector::new(),
            managed: Vec::new(),
        }
    }

    /// The next list of own messages that somebody else deleted.
    async fn deletions(&mut self) -> Vec<DeletedByOther> {
        tokio::time::timeout(STEP, async {
            loop {
                let event = self.events.recv().await.expect("the actor runs");
                if let AccountEvent::DeletedByOthers(list) = event {
                    return list;
                }
            }
        })
        .await
        .expect("the list is told")
    }

    /// Takes one of the actor's events into the rows.
    fn take(&mut self, event: AccountEvent) {
        if let AccountEvent::RedactRights { room, rights } = &event
            && *room == self.room
        {
            self.rights.push(*rights);
        }
        if let AccountEvent::Held { room, held } = &event
            && *room == self.room
        {
            self.held = *held;
        }
        let (room, diffs) = match event {
            AccountEvent::Timeline { room, diffs, .. } => (room, diffs),
            AccountEvent::Hierarchy {
                update: HierarchyUpdate::Rooms(diffs),
                ..
            } => {
                for diff in diffs {
                    diff.apply(&mut self.children);
                }
                return;
            }
            AccountEvent::Threads(ThreadEvent::Timeline { diffs, .. }) => {
                for diff in diffs {
                    diff.apply(&mut self.thread_rows);
                }
                return;
            }
            AccountEvent::Rooms(diffs) => {
                for diff in diffs {
                    diff.apply(&mut self.listed);
                }
                return;
            }
            AccountEvent::Spaces(diffs) => {
                for diff in diffs {
                    diff.apply(&mut self.spaces);
                }
                return;
            }
            AccountEvent::BotCommands {
                room,
                commands,
                listing,
            } => {
                assert_eq!(room, self.room);
                self.bot_commands.push((commands, listing));
                return;
            }
            AccountEvent::RoomInfo(RoomInfoEvent::Read { details, .. }) => {
                self.details = details;
                return;
            }
            AccountEvent::Moderation(ModerationEvent::Room(read)) => {
                let marks = read.outcome.ok().and_then(|admin| admin.sealed);
                self.managed.push(marks.map(|marks| marks.name));
                return;
            }
            AccountEvent::ReactionUses(uses) => {
                let uses = uses.iter().map(ToString::to_string);
                self.uses.push(uses.collect());
                return;
            }
            AccountEvent::Arrived(times) => {
                self.came.extend(times);
                return;
            }
            AccountEvent::Upload(now) => return self.uploads.push(now),
            AccountEvent::ImagePacks { room, packs } => {
                if room == self.room {
                    self.packs.push(packs);
                } else {
                    self.other_packs.push((room, packs));
                }
                return;
            }
            AccountEvent::Focused(FocusEvent::Rows { rows, .. }) => {
                self.focus_rows = rows.into();
                return;
            }
            AccountEvent::Focused(FocusEvent::Timeline { diffs, .. }) => {
                for diff in diffs {
                    diff.apply(&mut self.focus_rows);
                }
                return;
            }
            _ => return,
        };
        if room != self.room {
            return;
        }
        if resets_list(&diffs) {
            // Changes to the rows before may come ahead of the reset.
            let mut fresh = self.rows.clone();
            for diff in diffs.iter().cloned() {
                diff.apply(&mut fresh);
            }
            self.resets.push(numbers(&fresh));
        }
        for diff in diffs {
            diff.apply(&mut self.rows);
        }
    }

    /// Takes the actor's events until none came for [`QUIET`].
    pub(crate) async fn settle(&mut self) {
        tokio::time::timeout(STEP, async {
            while let Ok(event) = tokio::time::timeout(QUIET, self.events.recv()).await {
                self.take(event.expect("the actor runs"));
            }
        })
        .await
        .expect("the events settle");
    }

    /// Takes the actor's events until `met` holds.
    pub(crate) async fn until(&mut self, met: impl Fn(&Self) -> bool) {
        tokio::time::timeout(STEP, async {
            while !met(self) {
                let event = self.events.recv().await;
                self.take(event.expect("the actor runs"));
            }
        })
        .await
        .expect("the events come");
    }

    /// Takes the actor's events until `answer` comes.
    pub(crate) async fn answer<T>(&mut self, mut answer: oneshot::Receiver<T>) -> T {
        tokio::time::timeout(STEP, async {
            loop {
                tokio::select! {
                    biased;
                    answered = &mut answer => return answered.expect("answered"),
                    event = self.events.recv() => self.take(event.expect("the actor runs")),
                }
            }
        })
        .await
        .expect("the answer comes")
    }

    pub(crate) fn command(&self, command: Command) {
        self.handle.command(command).expect("the actor runs");
    }

    /// Waits until the actor has served every command sent before: it
    /// serves commands in order, and answers a page request for a room
    /// whose timeline is not open at once.
    async fn served(&mut self) {
        let (done, answer) = page_reply();
        self.command(Command::Paginate {
            room: RoomKey(u64::MAX),
            done,
        });
        assert_eq!(self.answer(answer).await, PageAnswer::Failed);
    }

    /// Opens the room's live timeline with `claims`, as the UI does, and
    /// waits until the actor has built it and filled its first screen.
    pub(crate) async fn open(&mut self, claims: TimelineClaims) {
        self.command(Command::OpenTimeline {
            room: self.room,
            claims,
        });
        self.command(Command::FetchTimelines);
        self.served().await;
    }

    /// Loads one page of older rows, as the UI does.
    async fn page(&mut self) -> PageAnswer {
        let (done, answer) = page_reply();
        self.command(Command::Paginate {
            room: self.room,
            done,
        });
        self.answer(answer).await
    }

    /// The sliding-sync requests the server received, in order, as JSON.
    pub(crate) async fn sync_requests(&self) -> Vec<Value> {
        self.server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| r.url.path().ends_with("simplified_msc3575/sync"))
            .filter_map(|r| serde_json::from_slice(&r.body).ok())
            .collect()
    }

    /// How many `/messages` requests the server received.
    async fn messages_requests(&self) -> usize {
        self.server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| r.url.path().ends_with("/messages"))
            .count()
    }

    /// The path of every request about a room, in order.
    async fn requests(&self) -> Vec<String> {
        self.server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .map(|r| r.url.path().to_owned())
            .filter(|path| path.contains("/rooms/"))
            .collect()
    }

    /// How many events the account sent in rooms.
    async fn sends(&self) -> usize {
        self.asked("/send/").await
    }

    /// How many requests went to a path that holds `part`.
    pub(crate) async fn asked(&self, part: &str) -> usize {
        self.server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| r.url.path().contains(part))
            .count()
    }

    /// The messages the room's rows show.
    fn shown(&self) -> BTreeSet<u64> {
        numbers(&self.rows)
    }

    /// Stops the actor and removes the temporary directory.
    pub(crate) async fn stop(self) {
        let (done, stopped) = oneshot::channel();
        self.command(Command::Stop { done });
        tokio::time::timeout(STEP, stopped)
            .await
            .expect("the actor stops in time")
            .expect("the actor stopped");
        drop(self.events);
        drop(self.client);
        let _removed = std::fs::remove_dir_all(&self.dir);
    }
}

/// The room subscription a sliding-sync request carries for [`ROOM`].
fn subscription(request: &Value) -> Option<&Value> {
    request.get("room_subscriptions")?.get(ROOM)
}

/// Whether a room subscription asks for the room's `m.room.pinned_events`.
fn asks_pinned(subscription: &Value) -> bool {
    subscription
        .get("required_state")
        .and_then(Value::as_array)
        .is_some_and(|state| {
            state
                .iter()
                .any(|pair| pair.get(0).and_then(Value::as_str) == Some("m.room.pinned_events"))
        })
}

/// The pinned events item (TODO.md, "The actor never closed a live
/// timeline"): an open timeline's room is in the account's room
/// subscriptions, which ask for its `m.room.pinned_events`; once the UI
/// closes the timeline (`Command::CloseTimeline`) the room leaves them,
/// and every request after the first without it stays without it.
#[tokio::test(flavor = "multi_thread")]
async fn a_closed_timeline_leaves_the_room_subscriptions() {
    let mut account = Account::start("close", 30, 20).await;
    assert!(
        account
            .sync_requests()
            .await
            .iter()
            .all(|r| subscription(r).is_none()),
        "no room is subscribed before a timeline opens"
    );

    account.open(TimelineClaims::none()).await;
    tokio::time::timeout(STEP, async {
        while !account
            .sync_requests()
            .await
            .iter()
            .any(|r| subscription(r).is_some_and(asks_pinned))
        {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("a request subscribes to the open room, with its pinned events");

    account.command(Command::CloseTimeline { room: account.room });
    account.command(Command::FetchTimelines);
    account.served().await;
    let closed = account.sync_requests().await.len();
    // The first request without the room after the close, and five more.
    let requests = tokio::time::timeout(STEP, async {
        loop {
            let requests = account.sync_requests().await;
            if let Some(first) = requests
                .iter()
                .skip(closed)
                .position(|r| subscription(r).is_none())
                && requests.len() > closed + first + 5
            {
                return requests
                    .into_iter()
                    .skip(closed + first)
                    .collect::<Vec<_>>();
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("requests come after the close");
    assert!(
        requests.iter().all(|r| subscription(r).is_none()),
        "the closed room stays out of the room subscriptions"
    );
    account.stop().await;
}

/// B472: an opened timeline shows what the store holds, and neither opening
/// nor closing one asks the homeserver anything, so that several accounts'
/// can be opened and closed together. `Command::FetchTimelines` is what
/// asks: for the rows, the members and the room subscription of an opened
/// one, and for the end of a closed one's subscription.
#[tokio::test(flavor = "multi_thread")]
async fn opening_and_closing_ask_nothing_until_told_to_fetch() {
    /// Waits for five more of the room list's sync requests, and gives them.
    async fn more_syncs(account: &Account) -> Vec<Value> {
        let lists = async || {
            let mut requests = account.sync_requests().await;
            requests.retain(|r| r["conn_id"] == "room-list");
            requests
        };
        let before = lists().await.len();
        tokio::time::timeout(STEP, async {
            loop {
                let requests = lists().await;
                if requests.len() > before + 5 {
                    return requests.into_iter().skip(before + 1).collect();
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("the account syncs on")
    }

    // Among the messages here is a poll, whose votes are to be asked for.
    let mut first = first_sync(100, 20);
    let timeline = first["rooms"][ROOM]["timeline"].as_array_mut();
    timeline.expect("the timeline").push(poll());
    let syncs = Syncs {
        first: Mutex::new(Some(first)),
    };
    let mut account = Account::start_over("fetch", syncs, Options::default(), async |_| {}).await;
    // The room is listed a moment before its first answer is taken in, and
    // a timeline open by then has its rows replaced, which fills it again.
    account.settle().await;
    let before = account.requests().await;
    account.command(Command::OpenTimeline {
        room: account.room,
        claims: TimelineClaims::none(),
    });
    account.command(Command::Polls(PollCommand::Room {
        room: account.room,
        active: true,
    }));
    // The rows that are here come.
    account
        .until(|a| a.shown().contains(&100) && a.rows.iter().any(is_poll))
        .await;
    account.settle().await;
    let syncs = more_syncs(&account).await;
    assert!(syncs.iter().all(|r| subscription(r).is_none()));
    assert_eq!(account.requests().await, before, "nothing is asked");
    // The threads module goes on, which builds the timeline again (B685).
    let keys = |a: &Account| a.rows.iter().map(|row| row.key).collect::<Vec<_>>();
    let earlier = keys(&account);
    account.command(Command::Threads(ThreadCommand::HideThreaded { hide: true }));
    account
        .until(|a| a.shown().contains(&100) && !keys(a).iter().any(|k| earlier.contains(k)))
        .await;
    account.settle().await;
    assert_eq!(account.requests().await, before, "nor for that");

    account.resets.clear();
    account.command(Command::FetchTimelines);
    account.served().await;
    let pages = account.messages_requests().await;
    assert!(pages > 0, "older rows");
    tokio::time::timeout(STEP, async {
        while account.asked("/relations/").await == 0 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the poll's votes are asked for");
    let syncs = more_syncs(&account).await;
    assert!(syncs.iter().any(|r| subscription(r).is_some()));
    tokio::time::timeout(STEP, async {
        while account.asked("/members").await == 0 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the members are asked for");

    account.command(Command::FetchTimelines);
    account.served().await;
    let syncs = more_syncs(&account).await;
    assert!(syncs.iter().all(|r| subscription(r).is_some()));
    // On a slow machine the SDK gives the whole list again once the
    // members' names are in it. It is no shorter for that, so nothing is
    // asked (B687, EF-12).
    account.settle().await;
    assert_eq!(account.messages_requests().await, pages, "nothing is new");
    assert_eq!(account.asked("/members").await, 1, "the members, once");

    // The polls module goes off and on again, as a setting does for every
    // account in one moment (B1454).
    let votes = account.asked("/relations/").await;
    for active in [false, true] {
        let room = account.room;
        account.command(Command::Polls(PollCommand::Room { room, active }));
    }
    account.served().await;
    account.settle().await;
    assert_eq!(account.asked("/relations/").await, votes, "nor for that");
    account.command(Command::FetchTimelines);
    tokio::time::timeout(STEP, async {
        while account.asked("/relations/").await == votes {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the votes are asked for in the account's turn");

    account.command(Command::CloseTimeline { room: account.room });
    account.served().await;
    let syncs = more_syncs(&account).await;
    assert!(
        syncs.iter().all(|r| subscription(r).is_some()),
        "a close alone changes no request"
    );
    account.command(Command::FetchTimelines);
    account.served().await;
    let syncs = more_syncs(&account).await;
    assert!(syncs.last().is_some_and(|r| subscription(r).is_none()));
    account.stop().await;
}

/// B472: the SDK asks the homeserver whether a room is encrypted when it
/// does not know, as in a room only just joined, before it builds the room's
/// timeline. Such a room opens at the account's turn, and not at all if it
/// closed before.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_of_unknown_encryption_opens_with_the_fetch() {
    let mut account = Account::start("unknown", 20, 20).await;
    let id = <&RoomId>::try_from("!new:hs.test").expect("a room ID");
    account
        .server
        .mock_room_join(id)
        .ignore_access_token()
        .ok()
        .mount()
        .await;
    account
        .server
        .mock_room_state_encryption()
        .ignore_access_token()
        .plain()
        .mount()
        .await;
    let known = account.room;
    let joined = account.client.join_room_by_id(id).await;
    assert!(joined.is_ok(), "the account joins");
    account.until(|a| a.listed.len() == 2).await;
    account.settle().await;
    let mut rooms = account.listed.iter().map(|entry| entry.room);
    account.room = rooms.find(|room| *room != known).expect("the new room");
    let room = account.client.get_room(id).expect("the room");
    assert!(room.encryption_state().is_unknown());

    let before = account.requests().await;
    let open = || Command::OpenTimeline {
        room: account.room,
        claims: TimelineClaims::none(),
    };
    let opening = open();
    let again = open();
    account.command(opening);
    account.settle().await;
    assert_eq!(account.requests().await, before, "nothing is asked");
    assert_eq!(account.resets, Vec::<BTreeSet<u64>>::new(), "nothing opens");

    account.command(Command::CloseTimeline { room: account.room });
    account.command(Command::FetchTimelines);
    account.settle().await;
    assert_eq!(account.requests().await, before, "it closed");
    assert_eq!(account.resets, Vec::<BTreeSet<u64>>::new());

    account.command(again);
    account.command(Command::FetchTimelines);
    account.until(|a| !a.resets.is_empty()).await;
    assert_eq!(account.asked("/state/m.room.encryption").await, 1);
    account.stop().await;
}

/// B472: with several rooms opened by one fetch, each room's members are
/// asked for once, after the rooms are subscribed to, which has the SDK take
/// them for missing.
#[tokio::test(flavor = "multi_thread")]
async fn a_fetch_leaves_the_members_known() {
    const OTHER: &str = "!other:hs.test";
    let mut first = first_sync(100, 20);
    let mut other = first["rooms"][ROOM].clone();
    other["timeline"] = json!([]);
    other["prev_batch"] = json!("t80");
    first["rooms"][OTHER] = other;
    first["lists"]["all_rooms"]["count"] = json!(2);
    let syncs = Syncs {
        first: Mutex::new(Some(first)),
    };
    let mut account = Account::start_over("two", syncs, Options::default(), async |_| {}).await;
    account.settle().await;
    // The pages take longer than the members.
    account.server.server().reset().await;
    account
        .server
        .mock_sliding_sync()
        .respond_with(Syncs {
            first: Mutex::new(None),
        })
        .mount()
        .await;
    account
        .server
        .mock_room_messages()
        .ignore_access_token()
        .respond_with(SlowHistory)
        .mount()
        .await;
    account
        .server
        .mock_get_members()
        .ignore_access_token()
        .ok(Vec::new())
        .mount()
        .await;
    let rooms: Vec<RoomKey> = account.listed.iter().map(|entry| entry.room).collect();
    assert_eq!(rooms.len(), 2);
    for room in rooms {
        account.command(Command::OpenTimeline {
            room,
            claims: TimelineClaims::none(),
        });
    }
    account.command(Command::FetchTimelines);
    account.served().await;
    tokio::time::timeout(STEP, async {
        for id in [ROOM, OTHER] {
            let id = <&RoomId>::try_from(id).expect("a room ID");
            let room = account.client.get_room(id).expect("the room");
            while !room.are_members_synced() {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    })
    .await
    .expect("the members of both rooms are known, and stay so");
    assert_eq!(account.asked("/members").await, 2, "once for each room");
    account.stop().await;
}

/// B1261, B472: one fetch for several rooms, of a homeserver that is slow to
/// answer, holds the commands after it back no longer than one room would.
#[tokio::test(flavor = "multi_thread")]
async fn a_fetch_for_many_slow_rooms_holds_little_back() {
    struct NoAnswer;
    impl Respond for NoAnswer {
        fn respond(&self, request: &Request) -> ResponseTemplate {
            History.respond(request).set_delay(Duration::from_secs(30))
        }
    }
    let mut first = first_sync(100, 1);
    for n in 0..7 {
        let other = first["rooms"][ROOM].clone();
        first["rooms"][format!("!slow{n}:hs.test")] = other;
    }
    first["lists"]["all_rooms"]["count"] = json!(8);
    let syncs = Syncs {
        first: Mutex::new(Some(first)),
    };
    let mut account = Account::start_over("slow", syncs, Options::default(), async |_| {}).await;
    account.settle().await;
    account.server.server().reset().await;
    account
        .server
        .mock_sliding_sync()
        .respond_with(Syncs {
            first: Mutex::new(None),
        })
        .mount()
        .await;
    account
        .server
        .mock_room_messages()
        .ignore_access_token()
        .respond_with(NoAnswer)
        .mount()
        .await;
    let rooms: Vec<RoomKey> = account.listed.iter().map(|entry| entry.room).collect();
    assert_eq!(rooms.len(), 8);
    for room in rooms {
        account.command(Command::OpenTimeline {
            room,
            claims: TimelineClaims::none(),
        });
    }
    account.served().await;
    let begun = tokio::time::Instant::now();
    account.command(Command::FetchTimelines);
    account.served().await;
    let held = begun.elapsed();
    assert!(held < Duration::from_secs(5), "{held:?}, a second at best");
    tokio::time::timeout(STEP, async {
        while account.messages_requests().await < 8 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("every room's first screen is asked for");
    account.stop().await;
}

/// [Q47](../../../docs/open-questions.md#settled-by-a-test-or-prototype):
/// what reopening a timeline after a gate change costs. The actor rebuilds
/// a room's live timeline when `Command::OpenTimeline` brings another claim
/// set: it drops the old timeline, builds the new one and fills its first
/// screen (`FIRST_SCREEN`). Here a room of 400 messages, the last 20 of
/// them synced, is paged back as the UI pages until the rows hold 300,
/// then rebuilt with a claim set the actor takes as another (a new
/// `TimelineClaims` value; whether the filter answers differently does not
/// change what the rebuild loads).
///
/// What the rebuilt timeline starts with depends on the room's event cache
/// (matrix-sdk 0.20.0): once its last subscriber is dropped, a message to
/// a background task shrinks it to its last chunk, but only if no
/// subscriber is there when that task runs (`caches/subscriber.rs`,
/// `Drop for Subscriber`; `caches/room/state.rs`,
/// `auto_shrink_if_no_subscribers`). So the first batch is either the last
/// chunk alone or every event the cache held. In every local run it was
/// the last chunk, and the test accepts both. After a shrink the fill
/// reads the SQLite event-cache store and asks the homeserver nothing;
/// without one the rows are all there already. Either way, reaching the
/// old timeline's depth asks the homeserver at most once, for the page
/// that crosses below it.
#[tokio::test(flavor = "multi_thread")]
async fn a_rebuilt_timeline_reads_the_store_and_asks_the_homeserver_nothing() {
    const HISTORY: u64 = 400;
    const SYNCED: u64 = 20;
    const DEPTH: usize = 300;
    let mut account = Account::start("reopen", HISTORY, SYNCED).await;

    account.open(TimelineClaims::none()).await;
    account.settle().await;
    let opened_requests = account.messages_requests().await;
    assert!(
        opened_requests > 0,
        "the first open fills from the homeserver"
    );

    while account.shown().len() < DEPTH {
        let answer = account.page().await;
        assert_ne!(answer, PageAnswer::Failed, "a page loads");
    }
    account.settle().await;
    let before = account.shown();
    let deepest = before.first().copied().expect("rows");
    let paged_requests = account.messages_requests().await;

    // The rebuild.
    account.resets.clear();
    account.open(TimelineClaims::none()).await;
    let built_requests = account.messages_requests().await;
    account.settle().await;
    let filled_requests = account.messages_requests().await;
    let rebuilt = account.resets.clone();
    let after_fill = account.shown();

    // Back to where the old timeline stood.
    let mut pages = 0_u32;
    while account.shown().first().is_none_or(|&n| n > deepest) {
        let answer = account.page().await;
        assert_ne!(answer, PageAnswer::Failed, "a page loads");
        pages += 1;
    }
    account.settle().await;
    let back_requests = account.messages_requests().await;

    let last_chunk: BTreeSet<u64> = (HISTORY - SYNCED + 1..=HISTORY).collect();
    let shrunk = rebuilt.first() == Some(&last_chunk);
    eprintln!(
        "q47: paged to {} rows ({} /messages); rebuilt first batch {:?} \
         (shrunk: {shrunk}), {} /messages to its fill, {} rows after it; \
         back to the old depth in {pages} pages, {} /messages",
        before.len(),
        paged_requests - opened_requests,
        rebuilt.iter().map(BTreeSet::len).collect::<Vec<_>>(),
        filled_requests - paged_requests,
        after_fill.len(),
        back_requests - filled_requests,
    );
    assert_eq!(rebuilt.len(), 1, "the rebuilt timeline's one reset");
    assert!(
        shrunk
            || rebuilt
                .first()
                .is_some_and(|first| first.is_superset(&before)),
        "the first batch is the last chunk, or every row the cache held"
    );
    assert_eq!(
        built_requests, filled_requests,
        "nothing after the fill asks the homeserver"
    );
    if shrunk {
        assert_eq!(
            filled_requests, paged_requests,
            "the rebuild and its fill ask the homeserver nothing"
        );
        let filled: BTreeSet<u64> =
            (HISTORY - SYNCED - u64::from(actor::FIRST_SCREEN) + 1..=HISTORY).collect();
        assert_eq!(
            after_fill, filled,
            "the fill reads FIRST_SCREEN rows from the store"
        );
    } else {
        // The cache kept every row, so the fill pages below the old depth.
        assert!(
            filled_requests - paged_requests <= 1,
            "the rebuild asks the homeserver only for the page below the old depth"
        );
    }
    assert!(
        back_requests - filled_requests <= 1,
        "the old depth is read back from the store, all but the page below it"
    );
    account.stop().await;
}

/// Opening the panel of a room that banned the account before it was ever in
/// it asks the homeserver for no messages and no members, and doesn't
/// subscribe to the room (D439).
#[tokio::test(flavor = "multi_thread")]
async fn a_room_never_entered_is_asked_nothing() {
    const BANNED: &str = "!never:hs.test";
    let mut first = first_sync(3, 3);
    first["rooms"][BANNED] = json!({
        "name": "Free money",
        "initial": true,
        "limited": true,
        "prev_batch": "t9",
        "required_state": [{
            "type": "m.room.member",
            "state_key": "@alice:hs.test",
            "event_id": "$ban:hs.test",
            "sender": SENDER,
            "origin_server_ts": 5,
            "content": { "membership": "ban" },
        }],
        "timeline": [],
    });
    let syncs = Syncs {
        first: Mutex::new(Some(first)),
    };
    let options = Options {
        notify: Some(ProfileIds::default()),
        ..Options::default()
    };
    let mut account = Account::start_over("never-in", syncs, options, async |_| {}).await;
    account.settle().await;
    let banned = RoomId::parse(BANNED).expect("a room ID");
    let state = account.client.get_room(&banned).map(|room| room.state());
    assert_eq!(state, Some(matrix_sdk::RoomState::Banned));
    // The account numbers its rooms from the first one on.
    for n in 0..8 {
        account.command(Command::OpenTimeline {
            room: RoomKey(n),
            claims: TimelineClaims::none(),
        });
    }
    account.command(Command::FetchTimelines);
    account.served().await;
    account.settle().await;
    assert_eq!(account.asked("never:hs.test").await, 0);
    let requests = account.sync_requests().await;
    let subscribed = |room: &str| {
        let mut requests = requests.iter();
        requests.any(|r| r["room_subscriptions"].get(room).is_some())
    };
    assert!(subscribed(ROOM), "the other room is open");
    assert!(!subscribed(BANNED));
    account.stop().await;
}

/// Bug B377: a live timeline can hold more rows than it has handed to the
/// UI, as after a sync of many messages. A message among those is no row the
/// UI could go to, so it is not said to be there until the pages before it
/// have come, from the store.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_is_reached_only_once_its_row_is_here() {
    const HISTORY: u64 = 200;
    const SYNCED: u64 = 150;
    const WANTED: u64 = 80;
    let ids = ProfileIds::default();
    let options = Options {
        notify: Some(ids.clone()),
        ..Options::default()
    };
    let mut account = Account::start_with("reach", HISTORY, SYNCED, options).await;
    account.open(TimelineClaims::none()).await;
    account.settle().await;
    // Another claim set builds the timeline anew, over what the event cache
    // has read by now: all of it, of which the UI is given the newest.
    account.open(TimelineClaims::none()).await;
    account.settle().await;
    assert!(!account.shown().contains(&WANTED), "it is not here yet");
    let asked = account.messages_requests().await;

    let name = |n: u64| EventId::parse(format!("$m{n}:hs.test")).expect("an event ID");
    let room = RoomId::parse(ROOM).expect("a room ID");
    let event = ids.event(&room, &name(WANTED));
    let (done, answer) = oneshot::channel();
    account.command(Command::Links(LinkCommand::Locate {
        room: account.room,
        event,
        done,
    }));
    let found = account.answer(answer).await;
    assert!(
        matches!(found, Some(LinkedEvent::NotLoaded(_))),
        "{found:?}"
    );

    let (done, answer) = oneshot::channel();
    account.command(Command::Reach(Reach {
        room: account.room,
        thread: None,
        event,
        done,
    }));
    let found = account.answer(answer).await;
    let Some(LinkedEvent::Row(row)) = found else {
        panic!("the message is reached: {found:?}");
    };
    account.settle().await;
    let here = account.rows.iter().find(|held| held.key == row);
    assert_eq!(here.and_then(number), Some(WANTED));
    assert_eq!(account.messages_requests().await, asked, "from the store");
    account.stop().await;
}

/// D136: `Command::FetchSentEvent` asks the account's homeserver for the
/// event of the row it names, in the open timeline's room, and answers
/// with the server's JSON; a room whose timeline is not open, or a row the
/// timeline does not hold, is answered at once and asks nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_row_s_sent_event_is_asked_of_the_homeserver() {
    use kyubi_matrix::account::actor::SentEvent;
    use matrix_sdk::test_utils::wiremock::Mock;
    use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};

    let mut account = Account::start("sent", 30, 20).await;
    let sent = json!({
        "type": "m.room.encrypted",
        "event_id": "$m30:hs.test",
        "room_id": ROOM,
        "sender": SENDER,
        "origin_server_ts": 1_030,
        "content": { "algorithm": "m.megolm.v1.aes-sha2", "ciphertext": "AAAA" },
    });
    Mock::given(method("GET"))
        .and(path_regex(r"/rooms/[^/]+/event/[^/]+$"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&sent))
        .mount(account.server.server())
        .await;
    let fetch = |account: &Account, room: RoomKey, row: RowKey| {
        let (done, answer) = oneshot::channel();
        account.command(Command::FetchSentEvent { room, row, done });
        answer
    };

    // Before the timeline is open.
    let answer = fetch(&account, account.room, RowKey(1));
    assert_eq!(account.answer(answer).await, SentEvent::NotOpen);

    account.open(TimelineClaims::none()).await;
    account.settle().await;
    let row = account
        .rows
        .iter()
        .find(|r| number(r) == Some(30))
        .map(|r| r.key)
        .expect("the newest message has a row");
    let answer = fetch(&account, account.room, row);
    let SentEvent::Fetched(json) = account.answer(answer).await else {
        panic!("the homeserver's event");
    };
    assert_eq!(
        serde_json::from_str::<Value>(&json).expect("JSON"),
        sent,
        "the answer is the server's JSON as it came"
    );
    let asked: Vec<String> = account
        .server
        .server()
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|r| r.url.path().contains("/event/"))
        .map(|r| percent_decode(r.url.path()))
        .collect();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(
        asked
            .iter()
            .all(|p| p.ends_with(&format!("/rooms/{ROOM}/event/$m30:hs.test"))),
        "the request names the row's own room and event: {asked:?}"
    );

    // A row the timeline does not hold asks nothing.
    let answer = fetch(&account, account.room, RowKey(u64::MAX));
    assert_eq!(account.answer(answer).await, SentEvent::NoSuchRow);
    let after = account
        .server
        .server()
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|r| r.url.path().contains("/event/"))
        .count();
    assert_eq!(after, 1);
    account.stop().await;
}

/// `path` with its `%XX` escapes decoded, for the ASCII the test's IDs
/// hold.
pub(crate) fn percent_decode(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&b) = bytes.get(at) {
        let hex = bytes
            .get(at + 1..at + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        if let (b'%', Some(decoded)) = (b, hex) {
            out.push(decoded);
            at += 3;
        } else {
            out.push(b);
            at += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Each of the actor's three ways to send a text puts the message out as
/// `kyubi_matrix::markdown` made it (D180): a room message, a reply and a
/// thread reply. No request to the homeserver holds a spoiler's text outside
/// `formatted_body`.
#[tokio::test(flavor = "multi_thread")]
async fn every_send_goes_out_as_markdown() {
    let mut account = Account::start("markdown", 3, 3).await;
    account
        .server
        .mock_room_state_encryption()
        .ignore_access_token()
        .plain()
        .mount()
        .await;
    account
        .server
        .mock_room_send()
        .ignore_access_token()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    account
        .server
        .mock_room_relations()
        .ignore_access_token()
        .ok(RoomRelationsResponseTemplate::default())
        .mount()
        .await;
    account.open(TimelineClaims::none()).await;
    account.settle().await;
    let row = account
        .rows
        .iter()
        .find(|row| number(row) == Some(2))
        .expect("the message to answer")
        .key;
    let room = account.room;
    let acct = account.handle.acct();
    let send_as = SendAs::new(acct);
    let target = Target { acct, room };
    let text = |n: u8| format!("**{n}** ||hidden||");

    let (done, sent) = oneshot::channel();
    account.command(Command::SendText {
        send_as,
        room,
        body: text(1).into(),
        done,
    });
    account.answer(sent).await.expect("the message is queued");

    let (done, sent) = oneshot::channel();
    account.command(Command::SendReply {
        send_as,
        target,
        room,
        thread: None,
        row,
        body: text(2).into(),
        notify: true,
        confirmed: false,
        done,
    });
    account.answer(sent).await.expect("the reply is queued");

    let (done, resolved) = oneshot::channel();
    account.command(Command::Threads(ThreadCommand::Resolve { room, row, done }));
    let thread = account.answer(resolved).await.expect("a thread's root");
    account.command(Command::Threads(ThreadCommand::Open { room, thread }));
    let (done, sent) = oneshot::channel();
    account.command(Command::Threads(ThreadCommand::Send {
        send_as,
        target,
        room,
        thread,
        body: text(3).into(),
        confirmed: false,
        done,
    }));
    account
        .answer(sent)
        .await
        .expect("the thread reply is queued");

    let sent = tokio::time::timeout(STEP, async {
        loop {
            let requests = account
                .server
                .server()
                .received_requests()
                .await
                .unwrap_or_default();
            let sent: Vec<Value> = requests
                .iter()
                .filter(|r| r.url.path().contains("/send/m.room.message/"))
                .filter_map(|r| serde_json::from_slice(&r.body).ok())
                .collect();
            if sent.len() >= 3 {
                return sent;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("three messages reach the homeserver");
    for (n, content) in (1..).zip(&sent) {
        assert_eq!(content["body"], format!("{n} [Spoiler]"), "{content}");
        assert_eq!(content["format"], "org.matrix.custom.html");
        assert_eq!(
            content["formatted_body"],
            format!("<strong>{n}</strong> <span data-mx-spoiler>hidden</span>")
        );
    }
    assert_eq!(sent[0].get("m.relates_to"), None);
    assert_eq!(
        sent[1]["m.relates_to"]["m.in_reply_to"]["event_id"],
        "$m2:hs.test"
    );
    assert_eq!(sent[2]["m.relates_to"]["rel_type"], "m.thread");
    account.stop().await;
}

/// A broadcast's message to a thread goes out as a reply in that thread,
/// and the same text to the room as an ordinary message (D132), while a
/// thread whose panel is closed is refused and gets nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_broadcast_replies_in_a_thread_and_writes_in_its_room() {
    use kyubi_matrix::account::mentions::{DraftMention, MentionTo};
    use kyubi_matrix::account::rows::UserKey;

    let mut account = Account::start("broadcast", 3, 3).await;
    account
        .server
        .mock_room_state_encryption()
        .ignore_access_token()
        .plain()
        .mount()
        .await;
    account
        .server
        .mock_room_send()
        .ignore_access_token()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    account
        .server
        .mock_room_relations()
        .ignore_access_token()
        .ok(RoomRelationsResponseTemplate::default())
        .mount()
        .await;
    account.open(TimelineClaims::none()).await;
    account.settle().await;
    let row = account
        .rows
        .iter()
        .find(|row| number(row) == Some(2))
        .expect("the thread's root")
        .key;
    let room = account.room;
    let send_as = SendAs::new(account.handle.acct());
    let (done, resolved) = oneshot::channel();
    account.command(Command::Threads(ThreadCommand::Resolve { room, row, done }));
    let root = account.answer(resolved).await.expect("a thread's root");
    let send_text = |thread, body, done| {
        Command::Broadcast(BroadcastCommand::Send(BroadcastSend {
            send_as,
            room,
            thread,
            body,
            file: None,
            again: false,
            done,
        }))
    };
    let send = |thread, done| send_text(thread, "**hello**".into(), done);

    // Neither the room nor its threads ask before a send here.
    let places = vec![(room, LookupFor::Room), (room, LookupFor::Thread)];
    let (done, quiet) = oneshot::channel();
    let asked = BroadcastCommand::Quiet {
        places: places.clone(),
        done,
    };
    account.command(Command::Broadcast(asked));
    assert_eq!(account.answer(quiet).await, places);

    let (done, closed) = oneshot::channel();
    account.command(send(Some(root), done));
    assert!(
        account.answer(closed).await.is_err(),
        "no panel shows the thread"
    );

    account.command(Command::Threads(ThreadCommand::Open { room, thread: root }));
    for thread in [Some(root), None] {
        let (done, sent) = oneshot::channel();
        account.command(send(thread, done));
        account.answer(sent).await.expect("the server has it");
    }
    // A forwarded text says itself how it is read (D235).
    let typed = DraftText {
        read_as: ReadAs::Typed,
        ..DraftText::from("**hello**")
    };
    let (done, sent) = oneshot::channel();
    account.command(send_text(None, typed, done));
    account.answer(sent).await.expect("the server has it");
    // Whom a message mentions by this account's keys becomes links, which
    // any account can send (D236); a custom emoji becomes its name (D512).
    let sender = account.rows.iter().find_map(|r| r.sender).expect("a key");
    let mention = |range, to| DraftMention { range, to };
    let draft = DraftText {
        mentions: vec![
            mention(4..10, MentionTo::User(sender)),
            mention(11..18, MentionTo::Room(room)),
            mention(19..24, MentionTo::Everyone),
            mention(25..31, MentionTo::Emoji("mxc://hs.test/wave".to_owned())),
            mention(32..36, MentionTo::User(UserKey(u64::MAX))),
        ],
        ..DraftText::from("ask @Carol #garden @room :wave: @Bob")
    };
    assert!(draft.has_keys() && draft.calls_room());
    assert_eq!(draft.people(), 2);
    let (done, carried) = oneshot::channel();
    let asked = BroadcastCommand::Carry { draft, done };
    account.command(Command::Broadcast(asked));
    let carried = account.answer(carried).await;
    assert!(!carried.has_keys() && carried.calls_room());
    assert_eq!(carried.people(), 1);
    // Neither the emoji nor a key the account does not know.
    assert!(
        carried.mentions[3..]
            .iter()
            .all(|m| m.to == MentionTo::Nobody)
    );
    let (done, sent) = oneshot::channel();
    account.command(send_text(None, carried, done));
    account.answer(sent).await.expect("the server has it");
    let mut sent: Vec<Value> = account
        .server
        .server()
        .received_requests()
        .await
        .expect("recorded")
        .iter()
        .filter(|r| r.url.path().contains("/send/m.room.message/"))
        .filter_map(|r| serde_json::from_slice(&r.body).ok())
        .collect();
    assert_eq!(sent.len(), 4, "{sent:?}");
    let calls = sent.pop().expect("the last");
    assert_eq!(calls["body"], "ask @Carol #garden @room :wave: @Bob");
    assert_eq!(calls["m.mentions"]["room"], true);
    let people = calls["m.mentions"]["user_ids"].as_array().expect("people");
    assert_eq!(people.len(), 1, "{calls}");
    let person = people[0].as_str().expect("a user ID");
    let html = calls["formatted_body"].as_str().expect("HTML");
    assert!(
        html.contains(&format!(
            "<a href=\"https://matrix.to/#/{person}\">@Carol</a>"
        )),
        "{html}"
    );
    assert!(html.contains(">#garden</a>"), "{html}");
    assert!(html.contains(":wave:") && !html.contains("mxc:"), "{html}");
    assert!(sent.iter().all(|c| c["body"] == "**hello**"), "{sent:?}");
    let formatted = |at: usize| sent[at].get("formatted_body").is_some();
    assert_eq!([0, 1, 2].map(formatted), [true, true, false]);
    assert_eq!(sent[0]["m.relates_to"]["rel_type"], "m.thread");
    assert_eq!(sent[0]["m.relates_to"]["event_id"], "$m2:hs.test");
    assert_eq!(sent[1].get("m.relates_to"), None);
    account.stop().await;
}

/// An invitation's reason is kept while the invitation waits for the user's
/// choice, and goes out with either choice (D463, Q70). Where the history
/// is shared it follows the SDK's own request, and is tried once.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_invitation_keeps_its_reason() {
    // The sync says that the room is encrypted, as a homeserver does. The SDK
    // takes a room for unencrypted when an answer that it asked for the
    // encryption event has none, and the invitation then shares no history.
    // The room is listed a moment before the SDK keeps what the answer says,
    // so the request below is answered too.
    let mut first = first_sync(1, 1);
    first["rooms"][ROOM]["required_state"] = json!([create(), encryption()]);
    let syncs = Syncs {
        first: Mutex::new(Some(first)),
    };
    let options = Options::default();
    let mut account = Account::start_over("invite-why", syncs, options, async |_| {}).await;
    account
        .server
        .mock_room_state_encryption()
        .ignore_access_token()
        .encrypted()
        .mount()
        .await;
    // Which of the requests the homeserver refuses, first to last.
    let refused = Mutex::new(VecDeque::from([
        true, false, false, true, false, false, true,
    ]));
    let answers = move |_: &Request| {
        if refused.lock().expect("lock").pop_front() == Some(true) {
            ResponseTemplate::new(403)
                .set_body_json(json!({ "errcode": "M_FORBIDDEN", "error": "no" }))
        } else {
            ResponseTemplate::new(200).set_body_json(json!({}))
        }
    };
    Mock::given(path_regex(r"^/_matrix/client/v3/rooms/.*/invite$"))
        .respond_with(answers)
        .mount(account.server.server())
        .await;
    let room = account.room;
    let invite = |done| Command::Invite {
        room,
        user: Invitee(user_id!("@bob:hs.test").to_owned()),
        reason: Reason::given("for the plans"),
        own: None,
        done,
    };
    let failed = |outcome: Result<(), CryptoError>| -> InviteKey {
        match outcome {
            Err(CryptoError::InviteFailed(key)) => key,
            other => unreachable!("the invitation fails: {other:?}"),
        }
    };

    let (done, answer) = oneshot::channel();
    account.command(invite(done));
    let key = failed(account.answer(answer).await);
    let (done, answer) = oneshot::channel();
    account.command(Command::RetryInvite { invite: key, done });
    account.answer(answer).await.expect("it goes out");

    let (done, answer) = oneshot::channel();
    account.command(invite(done));
    let key = failed(account.answer(answer).await);
    let (done, answer) = oneshot::channel();
    account.command(Command::InviteWithoutHistory { invite: key, done });
    account.answer(answer).await.expect("it goes out");

    // Invited, but the reason is refused: nothing waits for a choice.
    let (done, answer) = oneshot::channel();
    account.command(invite(done));
    let outcome = account.answer(answer).await;
    assert!(
        matches!(outcome, Err(CryptoError::ReasonNotSent)),
        "{outcome:?}"
    );

    let sent: Vec<bool> = account
        .server
        .server()
        .received_requests()
        .await
        .expect("recorded")
        .iter()
        .filter(|r| r.url.path().ends_with("/invite"))
        .filter_map(|r| serde_json::from_slice::<Value>(&r.body).ok())
        .map(|body| body["reason"] == "for the plans")
        .collect();
    assert_eq!(sent, [false, false, true, false, true, false, true]);
    account.stop().await;
}

/// An account that is stopped while a broadcast's message is on its way
/// answers that it may still go, and keeps it in a queue that stays
/// stopped, for the next start (D232, B186).
#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_account_keeps_a_broadcasts_message() {
    let account = Account::start("broadcast-stop", 3, 3).await;
    account
        .server
        .mock_room_state_encryption()
        .ignore_access_token()
        .plain()
        .mount()
        .await;
    account
        .server
        .mock_room_send()
        .ignore_access_token()
        .with_delay(Duration::from_secs(60))
        .ok(event_id!("$late:hs.test"))
        .mount()
        .await;
    let (done, mut sent) = oneshot::channel();
    account.command(Command::Broadcast(BroadcastCommand::Send(BroadcastSend {
        send_as: SendAs::new(account.handle.acct()),
        room: account.room,
        thread: None,
        body: "hello".into(),
        file: None,
        again: false,
        done,
    })));
    let room = account.client.rooms().remove(0);
    let queue = room.send_queue();
    tokio::time::timeout(STEP, async {
        while queue.subscribe().await.expect("the queue").0.is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the message is queued");
    assert!(sent.try_recv().is_err(), "it has no outcome yet");

    let (done, stopped) = oneshot::channel();
    account.command(Command::Stop { done });
    tokio::time::timeout(STEP, stopped)
        .await
        .expect("the actor stops in time")
        .expect("the actor stopped");
    let told = sent.try_recv().expect("answered before the stop is");
    assert!(matches!(told, Err(BroadcastError::StillQueued)), "{told:?}");
    assert!(!queue.is_enabled(), "nothing starts the queue again");
    // The stop closed the databases. Opened again, they still hold it.
    account.client.resume().await.expect("the databases open");
    assert_eq!(queue.subscribe().await.expect("the queue").0.len(), 1);
    let _removed = std::fs::remove_dir_all(&account.dir);
}

/// Where the settings refuse a file for what was found in it; `InThreads` is
/// a `[thread]` block.
#[derive(Clone, Copy)]
enum Refuses {
    Nowhere,
    InThreads,
    Everywhere,
}

/// The route of an actor's settings lookups: files are sent without a
/// question, and `privacy.attachments.unstrippable` refuses where `refuses`
/// says.
fn attachment_settings(refuses: &Arc<Mutex<Refuses>>) -> RoomSettingsLookups {
    let (route, mut asked) = RoomSettingsLookups::channel();
    let refuses = Arc::clone(refuses);
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let unstrippable = match *refuses.lock().expect("the setting") {
                Refuses::Everywhere => "refuse",
                Refuses::InThreads if lookup.facts.thread => "refuse",
                Refuses::InThreads | Refuses::Nowhere => "ask",
            };
            let value = |key: &str| {
                Some(match key {
                    "writing.composer.confirm_send" => json!("never"),
                    attachments::STRIP => json!(true),
                    READ_ONLY | KEEP_OUT | attachments::ORIGINAL_QUALITY => json!(false),
                    attachments::FILENAME_MODE => json!("neutral"),
                    attachments::UNSTRIPPABLE => json!(unstrippable),
                    attachments::REVIEW => json!("always"),
                    attachments::MAX_DIMENSION => json!(2048),
                    attachments::JPEG_QUALITY => json!(85),
                    _ => return None,
                })
            };
            let answer = lookup.keys.iter().map(|k| value(k)).collect();
            let _answered = lookup.reply.send(answer);
        }
    });
    route
}

/// Two accounts of one profile name the room they are both in alike, and as
/// the profile names its events, whatever each calls it by itself (D830), and
/// so they do the root of a thread there (D508). A room or a thread an account
/// does not know has no number, nor has any before its actor runs or without
/// a profile.
#[tokio::test(flavor = "multi_thread")]
async fn two_accounts_of_a_profile_number_a_room_alike() {
    let ids = ProfileIds::default();
    // So that the profile's numbers are not the accounts' own.
    let _another = ids.room(room_id!("!another:hs.test"));
    let options = || Options {
        notify: Some(ids.clone()),
        ..Options::default()
    };
    let (one, two, alone) = tokio::join!(
        Account::start_with("numbers-one", 1, 1, options()),
        Account::start_with("numbers-two", 1, 1, options()),
        Account::start("numbers-alone", 1, 1),
    );
    let number = one.handle.shared_room(one.room);
    let id = one.client.joined_rooms()[0].room_id().to_owned();
    assert_eq!(number, Some(ids.room(&id)));
    assert_eq!(two.handle.shared_room(two.room), number);
    assert_eq!(one.handle.shared_room(RoomKey(u64::MAX)), None);
    assert_eq!(alone.handle.shared_room(alone.room), None);
    let (waiting, _pending, _events) = actor::prepare(AcctId::new_random());
    assert_eq!(waiting.shared_room(one.room), None);

    let root = ids.event(&id, event_id!("$root:hs.test"));
    for account in [&one, &two] {
        let (done, thread) = oneshot::channel();
        account.command(Command::Threads(ThreadCommand::Find {
            room: account.room,
            root,
            done,
        }));
        let thread = thread.await.unwrap().unwrap();
        assert_eq!(account.handle.shared_root(thread), Some(root.id));
        assert_eq!(account.handle.shared_root(ThreadKey(u64::MAX)), None);
        assert_eq!(waiting.shared_root(thread), None);
    }
    for account in [one, two, alone] {
        account.stop().await;
    }
}

/// B1860: while the homeserver takes its time over a page of a space, a join
/// from it and a summary, the actor does what else it is asked, and stops
/// when it is told to.
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_space_holds_no_other_command_up() {
    let mut account = Account::start("slow-space", 1, 1).await;
    let child = room_id!("!child:hs.test");
    let summary = |id: &RoomId, children: Value| {
        json!({
            "room_id": id,
            "num_joined_members": 1,
            "world_readable": false,
            "guest_can_join": false,
            "join_rule": "public",
            "children_state": children,
        })
    };
    let names_child = json!([{
        "type": "m.space.child",
        "state_key": child,
        "content": { "via": ["hs.test"] },
        "sender": SENDER,
        "origin_server_ts": 1,
    }]);
    let space = <&RoomId>::try_from(ROOM).expect("a room ID");
    let rooms = json!({
        "rooms": [summary(space, names_child), summary(child, json!([]))],
        "next_batch": "more",
    });
    let first = Mock::given(path_regex("/hierarchy$"));
    let first = first.respond_with(ResponseTemplate::new(200).set_body_json(rooms));
    let first = first.up_to_n_times(1);
    first.mount(account.server.server()).await;
    let slow = Mock::given(path_regex("/hierarchy$|/join/|summary"));
    let slow = slow.respond_with(ResponseTemplate::new(200).set_delay(STEP * 2));
    slow.mount(account.server.server()).await;
    let one = AcctRef::new(1);
    // Any room will do for a space: the account's own one.
    account.command(Command::OpenHierarchy {
        browser: 1,
        target: SpaceTarget::Room(account.room),
        account: one,
        space: 7,
    });
    let context = BrowserContext {
        account: one,
        space: 7,
    };
    let page = || {
        let permit = hierarchy_permit(Some(context), one, 7);
        let permit = permit.expect("the browser's own account");
        Command::PageHierarchy { browser: 1, permit }
    };
    account.command(page());
    account.until(|account| account.children.len() == 1).await;
    let room = account.children[0].room;
    let (done, joined) = join_reply();
    account.command(Command::JoinChild {
        browser: 1,
        room,
        done,
    });
    let (done, previewed) = space_reply();
    account.command(Command::PreviewChild {
        browser: 1,
        room,
        done,
    });
    account.command(page());
    for (part, times) in [("/join/", 1), ("summary", 1), ("/hierarchy", 2)] {
        while account.asked(part).await < times {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    account.served().await;
    account.stop().await;
    assert!(joined.await.is_err(), "the one who asked hears of the end");
    previewed.await.expect_err("and so does the other");
}

/// The actor hears of the deletions of its syncs, and of what the user has
/// seen of them (D1081). Another account of the profile is known by what the
/// profile says of its users.
#[tokio::test(flavor = "multi_thread")]
async fn what_somebody_else_deleted_is_told_and_seen() {
    let own = |n: u64| {
        let mut own = message(n);
        own["sender"] = json!("@alice:hs.test");
        own
    };
    let deletion = |n: u64, sender: &str| {
        json!({
            "type": "m.room.redaction",
            "event_id": format!("$d{n}:hs.test"),
            "room_id": ROOM,
            "sender": sender,
            "origin_server_ts": 2_000 + n,
            "content": { "redacts": format!("$m{n}:hs.test") },
        })
    };
    let mut first = first_sync(3, 3);
    first["rooms"][ROOM]["timeline"] = json!([own(1), own(2), own(3)]);
    let gone = [deletion(1, "@second:hs.test"), deletion(2, SENDER)];
    let later = json!({
        "pos": "2",
        "lists": { "all_rooms": { "count": 1 } },
        "rooms": { ROOM: { "timeline": gone } },
    });
    // The room's list comes before the deletions: each answer waits for the
    // request after the one before.
    let answers = Arc::new(Mutex::new(vec![later, first]));
    let syncs = move |request: &Request| {
        let next = answers.lock().ok().and_then(|mut answers| {
            let body = serde_json::from_slice::<Value>(&request.body).ok()?;
            (body["conn_id"] == "room-list").then(|| answers.pop())?
        });
        Syncs {
            first: Mutex::new(next),
        }
        .respond(request)
    };
    let own_users = OwnUsers::new();
    let second = AcctId::new_random();
    own_users.record(second, "profile", user_id!("@second:hs.test"));
    let options = Options {
        notify: Some(ProfileIds::default()),
        own_users: Some(own_users.profile("profile")),
        ..Options::default()
    };
    let mut account = Account::start_over("deleted", syncs, options, async |_| {}).await;
    let first = account.deletions().await;
    assert_eq!(first.len(), 1, "{first:?}");
    assert!(!first[0].deletion.seen);
    account.command(Command::DeletionsSeen(vec![first[0].deletion.event]));
    let after = account.deletions().await;
    assert!(after[0].deletion.seen);
    account.stop().await;
}

/// A file reviewed once goes to a room and to a thread of it, each with an
/// upload of its own and the draft as its caption (D232). What was found in
/// it needs the user's confirmation in every room, and a room whose settings
/// refuse such a file gets nothing, whatever was confirmed.
#[tokio::test(flavor = "multi_thread")]
async fn a_reviewed_file_goes_to_a_room_and_a_thread_as_their_settings_allow() {
    let refuses = Arc::new(Mutex::new(Refuses::Nowhere));
    let options = Options {
        room_settings: Some(attachment_settings(&refuses)),
        ..Options::default()
    };
    let mut account = Account::start_with("broadcast-file", 3, 3, options).await;
    let server = &account.server;
    let plain = server.mock_room_state_encryption().ignore_access_token();
    plain.plain().mount().await;
    let sends = server.mock_room_send().ignore_access_token();
    sends.ok(event_id!("$sent:hs.test")).mount().await;
    let relations = server.mock_room_relations().ignore_access_token();
    relations
        .ok(RoomRelationsResponseTemplate::default())
        .mount()
        .await;
    let limits = server
        .mock_authenticated_media_config()
        .ignore_access_token();
    limits.ok_default().mount().await;
    // An address of its own for each upload, as every homeserver gives.
    for address in [mxc_uri!("mxc://hs.test/a"), mxc_uri!("mxc://hs.test/b")] {
        let upload = server.mock_upload().ignore_access_token().ok(address);
        upload.up_to_n_times(1).mount().await;
    }
    account.open(TimelineClaims::none()).await;
    account.settle().await;
    let root = account
        .rows
        .iter()
        .find(|row| number(row) == Some(2))
        .expect("the thread's root")
        .key;
    let room = account.room;
    let (done, resolved) = oneshot::channel();
    account.command(Command::Threads(ThreadCommand::Resolve {
        room,
        row: root,
        done,
    }));
    let root = account.answer(resolved).await.expect("a thread's root");
    account.command(Command::Threads(ThreadCommand::Open { room, thread: root }));

    // A photo sent as it is, with the comment it holds.
    let as_it_is = RoomAttachments {
        strip: false,
        original_quality: true,
        ..RoomAttachments::DEFAULTS
    };
    let policy = kyubi_core::egress::NetworkPolicy::Direct;
    let step = attachments::settings(as_it_is, None, policy);
    let item = Prepared::new(crate::attachments::photo(), &step).expect("a photo");
    let found: Vec<u64> = item.inventory().findings.iter().map(|f| f.id).collect();
    assert_ne!(found, [] as [u64; 0]);
    let item = Reviewed::new("The plan.jpg", [0; 32], item);
    let send_as = SendAs::new(account.handle.acct());
    let mut answers = Vec::new();
    for (refuse, confirmed, thread) in [
        (Refuses::Nowhere, Vec::new(), None),
        (Refuses::Everywhere, found.clone(), None),
        (Refuses::InThreads, found.clone(), Some(root)),
        (Refuses::Nowhere, found.clone(), Some(root)),
        (Refuses::InThreads, found, None),
    ] {
        *refuses.lock().expect("the setting") = refuse;
        let (done, sent) = oneshot::channel();
        account.command(Command::Broadcast(BroadcastCommand::Send(BroadcastSend {
            send_as,
            room,
            thread,
            body: "as **agreed**".into(),
            file: Some(ReviewedFile {
                item: item.clone().into(),
                name: NameMode::Random,
                confirmed,
            }),
            again: false,
            done,
        })));
        let answer = account.answer(sent).await;
        answers.push(match answer {
            Ok(()) => None,
            Err(BroadcastError::Refused(SendError::NotSent(why))) => Some(why),
            Err(other) => panic!("not refused by the permit: {other}"),
        });
    }
    let refused = Some(NotSent::Refused);
    assert_eq!(
        answers,
        [Some(NotSent::Unconfirmed), refused, refused, None, None]
    );
    assert_eq!(account.asked("/media/v3/upload").await, 2, "one each");
    let sent: Vec<Value> = account
        .server
        .server()
        .received_requests()
        .await
        .expect("recorded")
        .iter()
        .filter(|r| r.url.path().contains("/send/m.room.message/"))
        .filter_map(|r| serde_json::from_slice(&r.body).ok())
        .collect();
    assert_eq!(sent.len(), 2, "{sent:?}");
    for event in &sent {
        assert_eq!(event["msgtype"], "m.image");
        assert_eq!(event["body"], "as **agreed**");
    }
    // Named at random, each room's upload by bytes of its own (D583).
    let names: Vec<&str> = sent
        .iter()
        .filter_map(|event| event["filename"].as_str())
        .collect();
    assert_eq!(names.len(), 2);
    assert_ne!(names[0], names[1]);
    for name in names {
        let digits = name.strip_suffix(".jpg").expect("the type that is sent");
        assert_eq!(digits.len(), 16);
        assert!(
            digits
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        );
    }
    assert_eq!(sent[0]["m.relates_to"]["rel_type"], "m.thread");
    assert_eq!(sent[0]["m.relates_to"]["event_id"], "$m2:hs.test");
    assert_eq!(sent[1].get("m.relates_to"), None);
    account.stop().await;
}

/// A started actor asks the gate of read-only rooms before it carries a
/// command out (D350): while `writing.composer.read_only` is on, a message and a
/// reaction are answered with the reason and no request writes in the room.
/// Turned off, the same commands reach the homeserver.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_only_account_s_actor_sends_nothing() {
    let on = Arc::new(AtomicBool::new(true));
    let (route, mut asked) = RoomSettingsLookups::channel();
    let value = Arc::clone(&on);
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let read_only = value.load(Ordering::SeqCst);
            let answer = lookup
                .keys
                .iter()
                .map(|k| match k.as_str() {
                    READ_ONLY => Some(json!(read_only)),
                    "writing.composer.confirm_send" => Some(json!("never")),
                    "writing.composer.markdown" => Some(json!(true)),
                    _ => None,
                })
                .collect();
            let _answered = lookup.reply.send(answer);
        }
    });
    let options = Options {
        room_settings: Some(route),
        ..Options::default()
    };
    let mut account = Account::start_with("read-only", 3, 3, options).await;
    account
        .server
        .mock_room_state_encryption()
        .ignore_access_token()
        .plain()
        .mount()
        .await;
    account
        .server
        .mock_room_send()
        .ignore_access_token()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    account.open(TimelineClaims::none()).await;
    account.settle().await;
    let row = account.rows.last().expect("a message").key;
    let room = account.room;
    let acct = account.handle.acct();
    let send_as = SendAs::new(acct);

    for read_only in [true, false] {
        on.store(read_only, Ordering::SeqCst);
        let (done, text) = oneshot::channel();
        account.command(Command::SendText {
            send_as,
            room,
            body: "hello".into(),
            done,
        });
        let text = account.answer(text).await;
        let (done, reaction) = oneshot::channel();
        account.command(Command::React {
            send_as,
            room,
            thread: None,
            row,
            target: Target { acct, room },
            key: "+".to_owned(),
            confirmed: false,
            done,
        });
        let reaction = account.answer(reaction).await;
        // The rooms to send one message to say which of them only read, and a
        // message sent there all the same is refused.
        let (done, rooms) = oneshot::channel();
        account.command(Command::Broadcast(BroadcastCommand::Rooms { done }));
        let rooms = account.answer(rooms).await;
        let listed = rooms.iter().find(|r| r.room == room).expect("the room");
        assert_eq!(listed.read_only, read_only);
        // A confirmed link to a person makes a chat and invites them. The
        // gate lets a link through, and its opener asks (D350).
        let (done, link) = oneshot::channel();
        account.command(Command::Links(LinkCommand::Open {
            href: "https://matrix.to/#/@stranger:hs.test".into(),
            confirmed: true,
            reason: None,
            own: None,
            done,
        }));
        let link = account.answer(link).await;
        let held = matches!(link, Err(LinkError::HeldBack(HeldBack::ReadOnly)));
        assert_eq!(held, read_only, "{link:?}");
        assert_eq!(account.asked("/createRoom").await > 0, !read_only);
        // Who a link names is read in a read-only account too, and asks the
        // homeserver nothing (D714).
        let before = account.asked("/profile/").await;
        for (href, names) in [
            ("https://matrix.to/#/@stranger:hs.test", true),
            ("https://matrix.to/#/!room:hs.test", false),
        ] {
            let (done, person) = oneshot::channel();
            let href = href.to_owned();
            account.command(Command::Links(LinkCommand::Person { href, done }));
            assert_eq!(account.answer(person).await.is_ok(), names);
        }
        assert_eq!(account.asked("/profile/").await, before);
        if read_only {
            let (done, one) = oneshot::channel();
            account.command(Command::Broadcast(BroadcastCommand::Send(BroadcastSend {
                send_as,
                room,
                thread: None,
                body: "hello".into(),
                file: None,
                again: false,
                done,
            })));
            let one = account.answer(one).await;
            assert!(
                matches!(
                    one,
                    Err(BroadcastError::Refused(SendError::HeldBack(
                        HeldBack::ReadOnly
                    )))
                ),
                "{one:?}"
            );
            for refused in [text, reaction] {
                assert!(
                    matches!(refused, Err(SendError::HeldBack(HeldBack::ReadOnly))),
                    "{refused:?}"
                );
            }
            account.settle().await;
            assert_eq!(account.sends().await, 0, "nothing reaches the room");
        } else {
            text.expect("the message is queued");
            reaction.expect("the reaction is queued");
        }
    }
    tokio::time::timeout(STEP, async {
        while account.sends().await < 2 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("both reach the homeserver");
    account.stop().await;
}

/// The room's `/messages` as [`History`] answers them, with every message
/// above `last` a reply in the thread of the first one.
struct Threaded {
    last: u64,
    /// The message each page was asked from, and when.
    asked: Arc<Mutex<Vec<(u64, Instant)>>>,
}

/// `message`, the room's `n`th, as a reply in the thread of the first one.
fn in_thread(mut message: Value) -> Value {
    message["content"]["m.relates_to"] = json!({
        "rel_type": "m.thread",
        "event_id": "$m1:hs.test",
        "is_falling_back": true,
        "m.in_reply_to": { "event_id": "$m1:hs.test" },
    });
    message
}

impl Respond for Threaded {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let (from, limit) = asked_page(request);
        self.asked
            .lock()
            .expect("one test")
            .push((from, Instant::now()));
        let mut body = page_below(from, limit);
        if let Some(chunk) = body["chunk"].as_array_mut() {
            for (event, n) in chunk.iter_mut().zip((1..=from).rev()) {
                if n > self.last {
                    *event = in_thread(event.take());
                }
            }
        }
        ResponseTemplate::new(200).set_body_json(body)
    }
}

/// B709: a room whose newest messages are all replies in a thread, more of
/// them than a first screen loads, goes on loading until it has a message of
/// its own to show, and asks for no more than that. Each page gets its time
/// to show before the next is asked for, also where the room's list was
/// cleared meanwhile and two tasks wait for a message (B1446).
#[tokio::test(flavor = "multi_thread")]
async fn a_room_of_thread_replies_loads_until_it_shows_a_message() {
    let mut first = first_sync(200, 5);
    for event in first["rooms"][ROOM]["timeline"]
        .as_array_mut()
        .expect("events")
    {
        *event = in_thread(event.take());
    }
    let syncs = Syncs {
        first: Mutex::new(Some(first)),
    };
    let asked = Arc::new(Mutex::new(Vec::new()));
    let mut account =
        Account::start_over("threaded", syncs, Options::default(), async |_| {}).await;
    Mock::given(path_regex("/messages$"))
        .respond_with(Threaded {
            last: 100,
            asked: Arc::clone(&asked),
        })
        .with_priority(1)
        .mount(account.server.server())
        .await;
    account.command(Command::Threads(ThreadCommand::HideThreaded { hide: true }));
    account.open(TimelineClaims::none()).await;
    account.until(|a| !a.shown().is_empty()).await;
    account.settle().await;
    let shown = account.shown();
    assert_eq!(shown.last(), Some(&100), "the newest message of the room");
    // The same page comes twice where the sync clears the list while it is
    // on its way.
    let mut pages: Vec<(u64, Instant)> = Vec::new();
    for (from, at) in asked.lock().expect("one test").drain(..) {
        if pages.iter().all(|(known, _)| *known != from) {
            pages.push((from, at));
        }
    }
    // 95 replies are left out by the sync, 30 are asked for at a time, and
    // a page may be on its way when the message comes.
    assert!((4..=5).contains(&pages.len()), "{} pages", pages.len());
    // The opening and the clearing may ask for one page each at once. A slow
    // machine makes the times after them longer, never shorter.
    for pair in pages[2..].windows(2) {
        let waited = pair[1].1.duration_since(pair[0].1);
        assert!(waited >= Duration::from_millis(250), "after {waited:?}");
    }
    account.stop().await;
}

/// D516: a reaction the account sends is counted by its plain key, one it
/// takes back is not, nor one sent where its setting is 0, and the counts go
/// where that is the account's. They are told after each change.
#[tokio::test(flavor = "multi_thread")]
async fn the_reactions_an_account_sends_are_counted() {
    /// What is set for the account and for the room.
    static MOST: Mutex<(u64, u64)> = Mutex::new((3, 3));
    let set = |most| *MOST.lock().expect("one test") = most;
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let (account, room) = *MOST.lock().expect("one test");
            let most = if lookup.room_id.is_some() {
                room
            } else {
                account
            };
            let answers = lookup.keys.iter().map(|key| match key.as_str() {
                "messages.reactions.most_used" => Some(json!(most)),
                "writing.composer.confirm_send" => Some(json!("never")),
                READ_ONLY => Some(json!(false)),
                _ => None,
            });
            let _answered = lookup.reply.send(answers.collect());
        }
    });
    let options = Options {
        room_settings: Some(route),
        ..Options::default()
    };
    let mut account = Account::start_with("uses", 3, 3, options).await;
    let server = &account.server;
    let encryption = server.mock_room_state_encryption();
    encryption.ignore_access_token().plain().mount().await;
    let sends = server.mock_room_send().ignore_access_token();
    sends.ok(event_id!("$sent:hs.test")).mount().await;
    let redacts = server.mock_room_redact().ignore_access_token();
    redacts.ok(event_id!("$gone:hs.test")).mount().await;
    account.open(TimelineClaims::none()).await;
    account.settle().await;
    let (room, acct) = (account.room, account.handle.acct());
    let messages = account.rows.iter();
    let messages = messages.filter(|row| matches!(row.content, RowContent::Message { .. }));
    let rows: Vec<_> = messages.map(|row| row.key).collect();
    let press = async |account: &mut Account, row: usize, key: &str| {
        let (done, answer) = oneshot::channel();
        account.command(Command::React {
            send_as: SendAs::new(acct),
            room,
            thread: None,
            row: rows[row],
            target: Target { acct, room },
            key: key.to_owned(),
            confirmed: false,
            done,
        });
        account.answer(answer).await.expect("queued");
        account.settle().await;
        std::mem::take(&mut account.uses)
    };
    let (party, thumb) = ("\u{1f389}", "\u{1f44d}");
    let told = |uses: &[&str]| vec![uses.iter().map(|key| (*key).to_owned()).collect::<Vec<_>>()];
    let none = Vec::<Vec<String>>::new();
    assert_eq!(press(&mut account, 0, ":tada:").await, told(&[party]));
    assert_eq!(press(&mut account, 0, thumb).await, told(&[thumb, party]));
    assert_eq!(press(&mut account, 0, thumb).await, none, "taken back");
    assert_eq!(
        press(&mut account, 0, "see you there").await,
        none,
        "a text"
    );
    set((3, 0));
    assert_eq!(
        press(&mut account, 1, party).await,
        none,
        "not in this room"
    );
    set((3, 3));
    assert_eq!(press(&mut account, 2, party).await, told(&[party, thumb]));

    // The settings changed, and still count them.
    account.command(Command::LookAtReactionUses);
    account.settle().await;
    assert_eq!(std::mem::take(&mut account.uses), told(&[party, thumb]));
    set((0, 3));
    account.command(Command::LookAtReactionUses);
    account.settle().await;
    assert_eq!(std::mem::take(&mut account.uses), told(&[]));
    assert_eq!(press(&mut account, 1, thumb).await, none, "nor in any room");
    account.stop().await;
}

/// D516: at its start an account set to 0 deletes counts it still has, also
/// what does not open, and one whose setting cannot be read deletes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_start_deletes_the_counts_that_are_off() {
    const USES: &[u8] = b"reactions.uses.v1";
    for (name, most) in [
        ("uses-off", Some(0)),
        ("uses-unread", None),
        ("uses-on", Some(3)),
    ] {
        let (route, mut asked) = RoomSettingsLookups::channel();
        tokio::spawn(async move {
            while let Some(request) = asked.recv().await {
                let Some(lookup) = request.into_lookup() else {
                    continue;
                };
                let answers = lookup.keys.iter().map(|key| {
                    let most = most.map(|most: u64| json!(most));
                    most.filter(|_| key == "messages.reactions.most_used")
                });
                let _answered = lookup.reply.send(answers.collect());
            }
        });
        let options = Options {
            room_settings: Some(route),
            ..Options::default()
        };
        let syncs = Syncs {
            first: Mutex::new(Some(first_sync(1, 1))),
        };
        let earlier = async |client: &Client| {
            let store = client.state_store();
            let kept = store.set_custom_value(USES, b"no counts".to_vec()).await;
            kept.expect("written");
        };
        let mut account = Account::start_over(name, syncs, options, earlier).await;
        account.settle().await;
        let held = account.client.state_store().get_custom_value(USES).await;
        assert_eq!(held.expect("readable").is_none(), most == Some(0), "{name}");
        account.stop().await;
    }
}

/// A started actor reads `writing.several_rooms.keep_out` again before each message to
/// several rooms (D237): one the picker was told is open refuses once the
/// setting is on or cannot be read, in a thread as in the room, by the
/// room's own value and not the thread's. A message to that room alone goes.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_kept_out_takes_only_messages_of_its_own() {
    let keep_out = Arc::new(Mutex::new(Some(false)));
    let (route, mut asked) = RoomSettingsLookups::channel();
    let value = Arc::clone(&keep_out);
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let room = *value.lock().expect("the setting");
            let answer = lookup
                .keys
                .iter()
                .map(|k| match k.as_str() {
                    // A `[thread]` block that says otherwise.
                    KEEP_OUT if lookup.facts.thread => Some(json!(room != Some(true))),
                    KEEP_OUT => room.map(|on| json!(on)),
                    READ_ONLY => Some(json!(false)),
                    "writing.composer.confirm_send" => Some(json!("never")),
                    "writing.composer.markdown" => Some(json!(true)),
                    _ => None,
                })
                .collect();
            let _answered = lookup.reply.send(answer);
        }
    });
    let options = Options {
        room_settings: Some(route),
        ..Options::default()
    };
    let mut account = Account::start_with("kept-out", 3, 3, options).await;
    account
        .server
        .mock_room_state_encryption()
        .ignore_access_token()
        .plain()
        .mount()
        .await;
    account
        .server
        .mock_room_send()
        .ignore_access_token()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    account.open(TimelineClaims::none()).await;
    account.settle().await;
    let room = account.room;
    let send_as = SendAs::new(account.handle.acct());
    let (done, resolved) = oneshot::channel();
    account.command(Command::Threads(ThreadCommand::Resolve {
        room,
        row: account.rows.last().expect("a message").key,
        done,
    }));
    let root = account.answer(resolved).await.expect("a thread's root");
    account.command(Command::Threads(ThreadCommand::Open { room, thread: root }));

    for (now, read, refused) in [
        (Some(false), PrivacyRead::Value(false), None),
        (Some(true), PrivacyRead::Value(true), Some(KeptOut::Set)),
        (None, PrivacyRead::Failed, Some(KeptOut::Unread)),
    ] {
        *keep_out.lock().expect("the setting") = now;
        let (done, rooms) = oneshot::channel();
        account.command(Command::Broadcast(BroadcastCommand::Rooms { done }));
        let rooms = account.answer(rooms).await;
        let listed = rooms.iter().find(|r| r.room == room).expect("the room");
        assert!(listed.keep_out == read, "{now:?}");
        for thread in [None, Some(root)] {
            let before = account.sends().await;
            let (done, sent) = oneshot::channel();
            account.command(Command::Broadcast(BroadcastCommand::Send(BroadcastSend {
                send_as,
                room,
                thread,
                body: "hello".into(),
                file: None,
                again: false,
                done,
            })));
            let why = match account.answer(sent).await {
                Ok(()) => None,
                Err(BroadcastError::KeptOut(why)) => Some(why),
                Err(other) => panic!("refused for another reason: {other}"),
            };
            assert_eq!(why, refused, "{now:?} {thread:?}");
            let sent = account.sends().await - before;
            assert_eq!(sent, usize::from(refused.is_none()), "{now:?}");
        }
    }

    // A file is refused before any of it is uploaded.
    *keep_out.lock().expect("the setting") = Some(true);
    let policy = kyubi_core::egress::NetworkPolicy::Direct;
    let step = attachments::settings(RoomAttachments::DEFAULTS, None, policy);
    let item = Prepared::new(b"A note.\n".to_vec(), &step).expect("a text file");
    let (done, sent) = oneshot::channel();
    account.command(Command::Broadcast(BroadcastCommand::Send(BroadcastSend {
        send_as,
        room,
        thread: None,
        body: String::new().into(),
        file: Some(ReviewedFile {
            item: Reviewed::new("note.txt", [7; 32], item).into(),
            name: NameMode::Random,
            confirmed: Vec::new(),
        }),
        again: false,
        done,
    })));
    let refused = account.answer(sent).await;
    assert!(
        matches!(refused, Err(BroadcastError::KeptOut(KeptOut::Set))),
        "{refused:?}"
    );
    assert_eq!(account.asked("/media/").await, 0, "nothing was uploaded");

    let before = account.sends().await;
    let (done, alone) = oneshot::channel();
    account.command(Command::SendText {
        send_as,
        room,
        body: "hello".into(),
        done,
    });
    account.answer(alone).await.expect("the message is queued");
    tokio::time::timeout(STEP, async {
        while account.sends().await == before {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("it reaches the homeserver");
    account.stop().await;
}

/// D340: the mutes are told before the account reports anything a sync
/// brought. A mute is kept in the account's store, and then its actor
/// starts.
#[tokio::test(flavor = "multi_thread")]
async fn the_mutes_come_before_what_a_sync_brings() {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_simplified_sliding_sync()
        .ok()
        .mount()
        .await;
    server
        .mock_sliding_sync()
        .respond_with(Syncs {
            first: Mutex::new(Some(first_sync(20, 20))),
        })
        .mount()
        .await;
    let (client, dir, writer) = client_and_writer(&server, "mutes").await;
    let (kept, _told) = tokio::sync::mpsc::unbounded_channel();
    let before = Quiet::start(Parts {
        client: client.clone(),
        acct: writer.acct,
        keys: Keys::default(),
        ids: None,
        lookups: None,
        levels: Levels::new(client.clone(), writer.acct, None),
        threads: ThreadsActive::default(),
        events: kept,
        key: Arc::clone(&writer.key),
    })
    .await;
    assert!(before.mute(None, Some(Mute::Always)).await);
    drop(before);

    let (handle, mut events) = actor::start_with(writer.acct, client, writer, Options::default())
        .await
        .expect("the actor starts");
    let mut told = None;
    tokio::time::timeout(STEP, async {
        loop {
            match events.recv().await.expect("the actor runs") {
                AccountEvent::Mutes(mutes) => told = Some(mutes),
                AccountEvent::Rooms(diffs) if bring_a_room(&diffs) => break,
                _ => {}
            }
        }
    })
    .await
    .expect("the room is listed");
    assert_eq!(told.and_then(|mutes| mutes.account), Some(Mute::Always));
    let (done, stopped) = oneshot::channel();
    handle
        .command(Command::Stop { done })
        .expect("the actor runs");
    stopped.await.expect("the actor stopped");
    let _removed = std::fs::remove_dir_all(dir);
}

/// Whether `diffs` fill an empty list.
fn bring_a_room(diffs: &[VectorDiff<RoomEntry>]) -> bool {
    let mut rooms = Vector::new();
    for diff in diffs.iter().cloned() {
        diff.apply(&mut rooms);
    }
    !rooms.is_empty()
}
