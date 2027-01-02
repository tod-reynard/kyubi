// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the fetching of old messages into the message index
//! (`kyubi_matrix::account::history`, D893) by a started actor, against a
//! pretended homeserver that keeps each room's history and notes every page
//! it is asked for: nothing is asked for until somebody chose how far back;
//! then page after page comes, each once, up to the beginning or the day
//! chosen, and is found by a search; what a cut sync left out is asked for; a
//! token that the homeserver does not take is replaced; a room it refuses
//! holds up no other; a pause and a cancel hold over a restart; a room
//! switched off is emptied; a message whose key comes later is found then;
//! and a run that did not end in order is made good. Every identifier is
//! synthetic.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kyubi_core::egress::Stage;
use kyubi_core::history::Cover;
use kyubi_core::moderation::Act;
use kyubi_core::network::Environment;
use kyubi_matrix::account::actor::{
    self, AccountEvent, AccountHandle as _, ActorHandle, Command, Events, Options, SessionWriter,
};
use kyubi_matrix::account::history::{HistoryCommand, HistoryStands, ProfileIndexes, RoomHistory};
use kyubi_matrix::account::moderation::{Batch, ModerationCommand, Pair, stopper};
use kyubi_matrix::account::read_only::READ_ONLY;
use kyubi_matrix::account::room_settings::{RoomRequest, RoomSettingsLookups, RoomsOwn};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::search::{
    Bounds, Older, Reaches, SearchCommand, SearchEvent, SearchResults, SearchScope,
};
use kyubi_matrix::account::shared_rooms::Boards;
use kyubi_matrix::account::{
    AccountDirs, BackupDownload, ClientSpec, ReceiveFrom, Threading, Versions, restore, url_parts,
};
use kyubi_matrix::storage::{AccountBook, AcctId, FileStore, NetworkPolicy, SecretStore, StoreKey};
use matrix_sdk::authentication::matrix::MatrixSession;
use matrix_sdk::ruma::{RoomId, UserId, owned_device_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, Request, Respond, ResponseTemplate};
use matrix_sdk::{Client, SessionMeta, SessionTokens};
use matrix_sdk_base::crypto::olm::ExportedRoomKey;
use matrix_sdk_base::crypto::types::EventEncryptionAlgorithm;
use matrix_sdk_base::crypto::vodozemac::Curve25519PublicKey;
use matrix_sdk_base::crypto::vodozemac::megolm::{
    GroupSession, InboundGroupSession, SessionConfig,
};
use serde_json::{Map, Value, json};
use tokio::sync::{mpsc, oneshot};

const TEA: &str = "!tea:hs.test";
const JAM: &str = "!jam:hs.test";
const ALICE: &str = "@alice:hs.test";
const BOB: &str = "@bob:hs.test";
const CAROL: &str = "@carol:hs.test";
#[path = "fetching/shared.rs"]
mod shared;
#[path = "fetching/undecryptable.rs"]
mod undecryptable;

const DAY_MS: u64 = 86_400_000;

/// How long one awaited step may take before the test fails.
const STEP: Duration = Duration::from_secs(30);

/// How many times faster than the time the waits between requests pass.
const TIMES: u32 = 100;

/// The name of a room, which its messages begin with.
fn word(id: &str) -> &str {
    let name = id.trim_start_matches('!').split(':').next();
    name.expect("a room ID")
}

fn locked<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now_ms() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    u64::try_from(now.expect("after 1970").as_millis()).expect("a time")
}

/// A room as the homeserver holds it.
#[derive(Clone, Default)]
struct Room {
    /// Its messages, the oldest first. The token `t<n>` is the place after
    /// the first `n`.
    events: Vec<Value>,
    encrypted: bool,
    /// Who may read what was sent before they joined; `None`: nobody says.
    visible: Option<&'static str>,
    /// Tokens the homeserver no longer takes.
    stale: Vec<String>,
    /// The status it answers a page with, in the place of one.
    refuses: Option<u16>,
    /// How often it asks to wait before it gives a page.
    busy: u32,
    /// Whether it takes a while over each page.
    slow: bool,
}

/// A page or a place that was asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Asked {
    /// From this token, or from the newest.
    Page(String, Option<String>),
    /// Of this event.
    Place(String, String),
}

fn page(room: &str, from: u64) -> Asked {
    Asked::Page(room.to_owned(), Some(format!("t{from}")))
}

fn newest(room: &str) -> Asked {
    Asked::Page(room.to_owned(), None)
}

#[derive(Default)]
struct World {
    rooms: BTreeMap<String, Room>,
    asked: Vec<Asked>,
}

/// The two endpoints that old messages come from.
struct Rooms(Arc<Mutex<World>>);

fn error(status: u16, code: &str) -> ResponseTemplate {
    ResponseTemplate::new(status).set_body_json(json!({ "errcode": code, "error": "no" }))
}

impl Respond for Rooms {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let path = request.url.path().replace("%21", "!").replace("%3A", ":");
        let path = path.replace("%24", "$");
        let mut parts = path.rsplit('/');
        let (last, before) = (
            parts.next().expect("a path").to_owned(),
            parts.next().expect("a path").to_owned(),
        );
        let mut world = locked(&self.0);
        let world = &mut *world;
        if before == "context" {
            let id = parts.next().expect("a room").to_owned();
            assert_eq!(request.url.query(), Some("limit=0"));
            let room = &world.rooms[&id];
            let at = room
                .events
                .iter()
                .position(|event| event["event_id"] == *last);
            let at = at.expect("an event of the room");
            world.asked.push(Asked::Place(id, last));
            return ResponseTemplate::new(200).set_body_json(json!({
                "start": format!("t{at}"),
                "end": format!("t{}", at + 1),
                "event": room.events[at],
            }));
        }
        let query: BTreeMap<String, String> = request.url.query_pairs().into_owned().collect();
        let from = query.get("from").cloned();
        // Nothing else is said, a filter least of all.
        assert_eq!(query["dir"], "b");
        assert_eq!(query["limit"], "100");
        assert_eq!(query.len(), if from.is_some() { 3 } else { 2 });
        let room = world.rooms.get_mut(&before).expect("a room of the test");
        let id = before.clone();
        world.asked.push(Asked::Page(before, from.clone()));
        if room.busy > 0 {
            room.busy -= 1;
            return ResponseTemplate::new(429)
                .insert_header("Retry-After", "1")
                .set_body_json(json!({ "errcode": "M_LIMIT_EXCEEDED", "error": "wait" }));
        }
        if let Some(status) = room.refuses {
            return error(status, "M_FORBIDDEN");
        }
        if from.as_ref().is_some_and(|from| room.stale.contains(from)) {
            return error(400, "M_UNKNOWN");
        }
        let top = from.map_or(room.events.len(), |from| {
            let place = from.strip_prefix('t').expect("a token");
            place.parse().expect("a token of this server")
        });
        let bottom = top.saturating_sub(100);
        let mut chunk: Vec<Value> = room.events[bottom..top].iter().rev().cloned().collect();
        if bottom == 0 {
            chunk.push(create(&id));
        }
        let mut body = json!({ "start": format!("t{top}"), "chunk": chunk });
        if bottom > 0 {
            body["end"] = json!(format!("t{bottom}"));
        }
        let long = Duration::from_millis(if room.slow { 500 } else { 0 });
        ResponseTemplate::new(200)
            .set_body_json(body)
            .set_delay(long)
    }
}

/// Answers the room list's requests with what the test lets out, one after
/// another, and every other with nothing new.
struct Syncs(Arc<Mutex<VecDeque<Value>>>);

impl Respond for Syncs {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let room_list = serde_json::from_slice::<Value>(&request.body)
            .is_ok_and(|body| body["conn_id"] == "room-list");
        let next = room_list.then(|| locked(&self.0).pop_front()).flatten();
        next.map_or_else(
            || {
                ResponseTemplate::new(200)
                    .set_body_json(json!({ "pos": "idle" }))
                    .set_delay(Duration::from_millis(50))
            },
            |body| ResponseTemplate::new(200).set_body_json(body),
        )
    }
}

/// What the settings are.
struct Chosen {
    history: &'static str,
    /// Of the rooms that are encrypted, where that is another.
    encrypted: Option<&'static str>,
    rooms: HashMap<&'static str, &'static str>,
    /// After how long messages are deleted. `None`: nobody says.
    delete_after: Option<&'static str>,
    /// Of the rooms with a value of their own.
    kept: HashMap<&'static str, &'static str>,
    /// `None`: nobody says.
    max_disk: Option<u64>,
    /// The rooms whose `messages.search.history` was asked for.
    asked_for: HashSet<String>,
}

/// The account's homeserver, its settings and its files, over all its runs.
struct Home {
    server: MatrixMockServer,
    user: &'static str,
    world: Arc<Mutex<World>>,
    syncs: Arc<Mutex<VecDeque<Value>>>,
    chosen: Arc<Mutex<Chosen>>,
    /// Shared by the accounts of the profile.
    dir: Arc<PathBuf>,
    book: Arc<AccountBook>,
    acct: AcctId,
    key: Arc<StoreKey>,
    indexes: ProfileIndexes,
}

impl Drop for Home {
    fn drop(&mut self) {
        if Arc::strong_count(&self.dir) == 1 {
            let _gone = std::fs::remove_dir_all(&*self.dir);
        }
    }
}

/// A message of `room` that says `body`.
fn message(room: &str, number: u64, time: u64, body: &str) -> Value {
    let name: String = room.chars().filter(char::is_ascii_alphanumeric).collect();
    json!({
        "type": "m.room.message",
        "event_id": format!("$m{number}{name}"),
        "room_id": room,
        "sender": CAROL,
        "origin_server_ts": time,
        "content": { "msgtype": "m.text", "body": body },
    })
}

fn state(room: &str, kind: &str, content: Value) -> Value {
    let id: String = format!("{kind}{room}")
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    let mut event = json!({
        "type": kind,
        "state_key": "",
        "event_id": format!("${id}"),
        "room_id": room,
        "sender": CAROL,
        "origin_server_ts": 1,
    });
    event["content"] = content;
    event
}

/// The beginning of `room`.
fn create(room: &str) -> Value {
    let content = json!({ "room_version": "11", "creator": CAROL });
    state(room, "m.room.create", content)
}

impl Home {
    async fn new(history: &'static str) -> Self {
        let dir = std::env::temp_dir().join(format!("kyubi-fetching-{}", uuid::Uuid::new_v4()));
        let store = FileStore::new(&dir.join("secrets")).expect("fixture store");
        std::fs::create_dir_all(dir.join("data")).expect("a directory");
        let book = Arc::new(AccountBook::open(&store, &dir.join("data")).expect("a new book"));
        let indexes = ProfileIndexes::new(
            Arc::clone(&book),
            dir.join("cache"),
            "main".to_owned(),
            Boards::default().profile("main").hurried(TIMES),
        );
        Self::of(ALICE, history, Arc::new(dir), book, indexes).await
    }

    /// Another account of the same profile, at a homeserver of its own.
    async fn beside(&self, history: &'static str) -> Self {
        let (dir, book) = (Arc::clone(&self.dir), Arc::clone(&self.book));
        Self::of(BOB, history, dir, book, self.indexes.clone()).await
    }

    async fn of(
        user: &'static str,
        history: &'static str,
        dir: Arc<PathBuf>,
        book: Arc<AccountBook>,
        indexes: ProfileIndexes,
    ) -> Self {
        let server = MatrixMockServer::new().await;
        server
            .mock_versions()
            .with_simplified_sliding_sync()
            .ok()
            .mount()
            .await;
        let syncs = Arc::<Mutex<VecDeque<Value>>>::default();
        let answers = Syncs(Arc::clone(&syncs));
        server
            .mock_sliding_sync()
            .respond_with(answers)
            .mount()
            .await;
        let world = Arc::<Mutex<World>>::default();
        Mock::given(method("GET"))
            .and(path_regex("/rooms/[^/]+/(messages|context/[^/]+)$"))
            .respond_with(Rooms(Arc::clone(&world)))
            .mount(server.server())
            .await;
        let acct = AcctId::new_random();
        let store = FileStore::new(&dir.join("secrets")).expect("fixture store");
        let key = Arc::new(StoreKey::create(&store, acct).expect("store key"));
        book.add(acct, "hs.test", NetworkPolicy::Direct, "main")
            .expect("the account is added");
        let chosen = Chosen {
            history,
            encrypted: None,
            rooms: HashMap::new(),
            delete_after: Some("never"),
            kept: HashMap::new(),
            max_disk: Some(1_000),
            asked_for: HashSet::new(),
        };
        Self {
            server,
            user,
            world,
            syncs,
            chosen: Arc::new(Mutex::new(chosen)),
            dir,
            book,
            acct,
            key,
            indexes,
        }
    }

    /// A room of `count` messages, `tea 1` and so on for [`TEA`], one minute
    /// apart, the last a minute ago.
    fn room(&self, id: &str, count: u64) {
        self.room_over(id, count, 60_000);
    }

    /// The same with `apart_ms` between two messages.
    fn room_over(&self, id: &str, count: u64, apart_ms: u64) {
        let word = word(id);
        let now = now_ms();
        let events = (1..=count)
            .map(|n| {
                message(
                    id,
                    n,
                    now - (count - n + 1) * apart_ms,
                    &format!("{word} {n}"),
                )
            })
            .collect();
        let room = Room {
            events,
            ..Room::default()
        };
        locked(&self.world).rooms.insert(id.to_owned(), room);
    }

    fn change(&self, id: &str, change: impl FnOnce(&mut Room)) {
        change(locked(&self.world).rooms.get_mut(id).expect("a room"));
    }

    /// The room `count` messages longer, sent just now.
    fn grows(&self, id: &str, count: u64) {
        self.change(id, |room| {
            let sent = u64::try_from(room.events.len()).expect("few");
            let now = now_ms();
            for n in 1..=count {
                let text = format!("{} {}", word(id), sent + n);
                let time = now - (count - n);
                room.events.push(message(id, sent + n, time, &text));
            }
        });
    }

    /// Lets a sync out that says how the account stands to `room`.
    fn membership(&self, id: &str, membership: &str) {
        let mut member = state(id, "m.room.member", json!({ "membership": membership }));
        member["state_key"] = json!(self.user);
        member["sender"] = json!(self.user);
        member["event_id"] = json!(format!("${}", uuid::Uuid::new_v4().simple()));
        let body = json!({ "required_state": [member], "membership": membership });
        locked(&self.syncs).push_back(json!({ "pos": "1", "rooms": { id: body } }));
    }

    /// Lets a sync out that says whom the account ignores.
    fn ignores(&self, person: &str) {
        let list = json!({
            "type": "m.ignored_user_list",
            "content": { "ignored_users": { person: {} } },
        });
        locked(&self.syncs).push_back(json!({
            "pos": "1",
            "extensions": { "account_data": { "global": [list] } },
        }));
    }

    /// Lets a sync out with the last `newest` messages of each room of
    /// `rooms`; one that is limited says where the others are.
    fn sync(&self, rooms: &[(&str, usize, bool)]) {
        let world = locked(&self.world);
        let mut answer = Map::new();
        for (id, newest, limited) in rooms {
            let room = &world.rooms[*id];
            let at = room.events.len() - newest;
            let mut required = vec![create(id)];
            if room.encrypted {
                let sealed = json!({ "algorithm": "m.megolm.v1.aes-sha2" });
                required.push(state(id, "m.room.encryption", sealed));
            }
            if let Some(visible) = room.visible {
                let content = json!({ "history_visibility": visible });
                let mut event = state(id, "m.room.history_visibility", content);
                event["event_id"] = json!(format!("${visible}{}", word(id)));
                required.push(event);
            }
            let mut body = json!({
                "name": word(id),
                "initial": true,
                "limited": limited,
                "required_state": required,
                "timeline": room.events[at..],
            });
            if *limited {
                body["prev_batch"] = json!(format!("t{at}"));
            }
            answer.insert((*id).to_owned(), body);
        }
        locked(&self.syncs).push_back(json!({
            "pos": "1",
            "lists": { "all_rooms": { "count": world.rooms.len() } },
            "rooms": answer,
        }));
    }

    fn asked(&self) -> Vec<Asked> {
        locked(&self.world).asked.clone()
    }

    /// Waits until so much was asked for.
    async fn asked_for(&self, count: usize) {
        let waited = tokio::time::timeout(STEP, async {
            while self.asked().len() < count {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        });
        waited.await.expect("asked for in time");
    }

    /// Waits until the task asked how far back `room` is wanted.
    async fn setting_read(&self, room: &str) {
        let waited = tokio::time::timeout(STEP, async {
            while !locked(&self.chosen).asked_for.contains(room) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        });
        waited.await.expect("asked for in time");
    }

    /// How many bytes the index takes.
    fn indexed(&self) -> u64 {
        let dirs = AccountDirs::new(&self.dir.join("data"), &self.dir.join("cache"), self.acct);
        let files = std::fs::read_dir(dirs.cache).expect("the cache's directory");
        files
            .filter_map(Result::ok)
            .filter(|file| file.file_name().to_string_lossy().starts_with("messages."))
            .filter_map(|file| file.metadata().ok())
            .map(|file| file.len())
            .sum()
    }

    /// Waits until the index takes no more than `bytes`. How much a message
    /// takes is an estimate, so it can need another look, which `run` has at
    /// once for a setting that is read again, and by itself within the hour.
    async fn fits(&self, bytes: u64, run: &Run) {
        let began = tokio::time::Instant::now();
        while self.indexed() > bytes {
            assert!(began.elapsed() < STEP, "{}", self.indexed());
            run.say(Command::RefreshRoomSettings);
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    fn settings(&self) -> RoomSettingsLookups {
        let (route, mut requests) = RoomSettingsLookups::channel();
        let chosen = Arc::clone(&self.chosen);
        tokio::spawn(async move {
            while let Some(request) = requests.recv().await {
                match request {
                    RoomRequest::Lookup(lookup) => {
                        let values = lookup.keys.iter().map(|key| match &**key {
                            READ_ONLY => Some(json!(false)),
                            "messages.search.history" => Some(json!(locked(&chosen).history)),
                            "messages.search.max_disk" => locked(&chosen).max_disk.map(Value::from),
                            "messages.search.delete_after" => {
                                locked(&chosen).delete_after.map(Value::from)
                            }
                            _ => None,
                        });
                        let _gone = lookup.reply.send(values.collect());
                    }
                    RoomRequest::Rooms(lookup) => {
                        let own = |id: &RoomId, encrypted: bool| {
                            let mut chosen = locked(&chosen);
                            chosen.asked_for.insert(id.to_string());
                            let own = chosen.rooms.get(id.as_str());
                            let every = chosen.encrypted.as_ref().filter(|_| encrypted);
                            let every = every.unwrap_or(&chosen.history);
                            Some(RoomsOwn {
                                value: json!(own.unwrap_or(every)),
                                own: own.is_some(),
                                locked: false,
                                certain: true,
                            })
                        };
                        let kept = |id: &RoomId| {
                            let chosen = locked(&chosen);
                            let own = chosen.kept.get(id.as_str()).copied();
                            own.or(chosen.delete_after).map(|after| RoomsOwn {
                                value: json!(after),
                                own: own.is_some(),
                                locked: false,
                                certain: true,
                            })
                        };
                        let values = lookup.rooms.iter().map(|(id, facts)| match &*lookup.key {
                            "messages.search.history" => own(id, facts.encrypted),
                            "messages.search.delete_after" => kept(id),
                            _ => None,
                        });
                        let _gone = lookup.reply.send(values.collect());
                    }
                    other => {
                        let _others = other.into_lookup();
                    }
                }
            }
        });
        route
    }

    /// The account's client as a start makes it, and what comes with it.
    async fn restored(&self) -> (Client, kyubi_matrix::account::Beside) {
        let dirs = AccountDirs::new(&self.dir.join("data"), &self.dir.join("cache"), self.acct);
        let uri = self.server.uri();
        let harness = [url_parts(&uri, "harness").expect("harness URL")];
        let spec = ClientSpec {
            homeserver: &uri,
            network: &NetworkPolicy::Direct,
            stage: Stage::Account,
            env: Environment::Plain,
            harness: &harness,
            dirs: &dirs,
            store_key: &self.key,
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
        let session = MatrixSession {
            meta: SessionMeta {
                user_id: UserId::parse(self.user).expect("a user ID"),
                device_id: owned_device_id!("ALICEDEV"),
            },
            tokens: SessionTokens {
                access_token: "TOKEN".to_owned(),
                refresh_token: None,
            },
        };
        restore(&spec, session).await.expect("the account's client")
    }

    async fn start(&self) -> Run {
        let (client, beside) = self.restored().await;
        let store = FileStore::new(&self.dir.join("secrets")).expect("fixture store");
        let writer = SessionWriter {
            store: Arc::new(store) as Arc<dyn SecretStore>,
            data: self.dir.join("data"),
            acct: self.acct,
            key: Arc::clone(&self.key),
        };
        let options = Options {
            index: Some(beside.index),
            sharing: Some(beside.history),
            backup: Some(beside.backup),
            indexes: Some(self.indexes.clone()),
            room_settings: Some(self.settings()),
            history_times: Some(TIMES),
            ..Options::default()
        };
        let (handle, events) = actor::start_with(self.acct, client.clone(), writer, options)
            .await
            .expect("the actor starts");
        Run {
            handle,
            events,
            client: Some(client),
            stands: HistoryStands::Unknown,
            rooms: HashMap::new(),
            searches: 0,
            here: None,
        }
    }
}

/// A started actor, and what it said last of the fetching.
struct Run {
    handle: ActorHandle,
    events: Events,
    /// Given up before the actor stops, as the app holds none.
    client: Option<Client>,
    stands: HistoryStands,
    rooms: HashMap<u64, RoomHistory>,
    searches: u64,
    /// What the last search says is here.
    here: Option<Reaches>,
}

impl Run {
    fn say(&self, command: Command) {
        self.handle.command(command).expect("the actor runs");
    }

    /// The next event that is not about the fetching.
    async fn next(&mut self) -> AccountEvent {
        let event = tokio::time::timeout(STEP, self.events.recv()).await;
        let event = event.expect("in time").expect("the actor runs");
        if let AccountEvent::History(now) = &event {
            self.stands = now.stands;
            self.rooms
                .extend(now.rooms.iter().map(|(room, stands)| (room.0, *stands)));
        }
        event
    }

    /// Waits until the fetching stands so.
    async fn until(&mut self, stands: HistoryStands) {
        while self.stands != stands {
            self.next().await;
        }
    }

    /// How many messages a search of the account finds, and how many it could
    /// not read.
    async fn find(&mut self, text: &str) -> (usize, usize) {
        let found = self.look(text, SearchScope::Account).await;
        (found.found, found.unreadable)
    }

    /// What a search of `scope` for `text` answers.
    async fn look(&mut self, text: &str, scope: SearchScope) -> SearchResults {
        self.searches += 1;
        let search = self.searches;
        self.say(Command::Search(SearchCommand::Open { search, scope }));
        self.say(Command::Search(SearchCommand::Query {
            search,
            asked: 1,
            text: text.to_owned(),
            bounds: Bounds::default(),
        }));
        loop {
            let event = self.next().await;
            if let AccountEvent::Search(SearchEvent::Results(found)) = event
                && (found.search, found.asked, found.running) == (search, 1, false)
            {
                assert!(!found.failed);
                self.say(Command::Search(SearchCommand::Close { search }));
                self.here = found.reaches;
                return *found;
            }
        }
    }

    /// Searches until so many are found.
    async fn found(&mut self, text: &str, count: usize) {
        let began = tokio::time::Instant::now();
        loop {
            let (found, _unread) = self.find(text).await;
            if found == count {
                return;
            }
            assert!(began.elapsed() < STEP, "{found} found, not {count}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// Whether a search of its one room can load older messages.
    async fn older(&mut self) -> Older {
        let room = *self.rooms.keys().next().expect("a room that was fetched");
        let scope = SearchScope::Room(RoomKey(room));
        self.look("tea", scope).await.older
    }

    /// Since when nothing is missing, as the last search says: 0 for
    /// everything, and how many rooms are said to be switched off or given
    /// up.
    fn here(&self) -> (u64, usize, usize) {
        let here = self.here.expect("a room was looked through");
        let since = match here.cover.expect("every room is followed") {
            Cover::Whole => 0,
            Cover::Since(ms) => ms,
        };
        (since, here.off, here.given_up)
    }

    /// Searches until it is known since when nothing is missing: a message
    /// may be found before its room is followed.
    async fn followed(&mut self) {
        let began = tokio::time::Instant::now();
        while self.here.is_none_or(|here| here.cover.is_none()) {
            assert!(began.elapsed() < STEP, "a room is not followed");
            tokio::time::sleep(Duration::from_millis(50)).await;
            self.find("tea").await;
        }
    }

    /// Waits until something is said to be missing that is older than `ms`,
    /// and nothing that is newer.
    async fn lacks_before(&mut self, ms: u64) {
        let began = tokio::time::Instant::now();
        while !matches!(self.here.and_then(|here| here.cover), Some(Cover::Since(since)) if since > ms)
        {
            assert!(began.elapsed() < STEP, "nothing is missing");
            tokio::time::sleep(Duration::from_millis(50)).await;
            self.find("tea").await;
        }
    }

    async fn stop(mut self) {
        self.client = None;
        self.end().await;
    }

    async fn end(&mut self) {
        let (done, stopped) = oneshot::channel();
        self.say(Command::Stop { done });
        tokio::time::timeout(STEP, stopped)
            .await
            .expect("the actor stops in time")
            .expect("the actor stopped");
    }
}

/// Every page is asked for once, from the place the sync named down to the
/// room's beginning, and all of it is found.
#[tokio::test(flavor = "multi_thread")]
async fn old_messages_are_fetched_to_the_beginning() {
    let home = Home::new("everything").await;
    home.room(TEA, 250);
    home.sync(&[(TEA, 5, true)]);
    let mut run = home.start().await;
    run.until(HistoryStands::Fetches).await;
    run.until(HistoryStands::Done).await;
    assert_eq!(
        home.asked(),
        [page(TEA, 245), page(TEA, 145), page(TEA, 45)]
    );
    assert_eq!(run.rooms.values().collect::<Vec<_>>(), [&RoomHistory::Done]);
    // Each of them once.
    assert_eq!(run.find("tea").await, (250, 0));
    assert_eq!(run.find("tea 17").await, (13, 0));
    assert_eq!(run.here(), (0, 0, 0));

    // A second run has nothing to ask.
    run.stop().await;
    let mut run = home.start().await;
    run.until(HistoryStands::Done).await;
    run.found("tea", 250).await;
    run.stop().await;
    assert_eq!(home.asked().len(), 3);
}

/// Until somebody chose how far back, nothing is asked for. Then it is, as
/// far as the day chosen and no page further.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_fetched_before_somebody_chose() {
    let home = Home::new("ask").await;
    home.room(TEA, 350);
    let now = now_ms();
    home.change(TEA, |room| {
        for (event, n) in room.events.iter_mut().zip(0_u64..) {
            // One a day.
            event["origin_server_ts"] = json!(now - (350 - n) * DAY_MS);
        }
    });
    home.sync(&[(TEA, 5, true)]);
    let mut run = home.start().await;
    run.until(HistoryStands::Unasked).await;
    run.found("tea 34", 4).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(home.asked(), []);
    let day = |ago: u64| now - ago * DAY_MS;
    run.followed().await;
    assert!(run.here().0 >= day(6), "only what the sync brought");

    locked(&home.chosen).history = "90-days";
    run.say(Command::RefreshRoomSettings);
    run.until(HistoryStands::Done).await;
    assert_eq!(home.asked(), [page(TEA, 345)]);
    // Those from 340 to 349, and 334.
    run.found("tea 34", 11).await;
    let (since, ..) = run.here();
    assert_eq!(run.older().await, Older::Can);
    assert!((day(110)..=day(90)).contains(&since), "{since}");
    locked(&home.chosen).history = "1-year";
    run.say(Command::RefreshRoomSettings);
    run.until(HistoryStands::Fetches).await;
    run.until(HistoryStands::Done).await;
    let rest = [page(TEA, 245), page(TEA, 145), page(TEA, 45)];
    assert_eq!(home.asked()[1..], rest);
    run.stop().await;
}

/// A command on several people goes before the fetching, and not only with
/// the step that is under way: no page is asked for between two of its steps
/// (D1361).
#[tokio::test(flavor = "multi_thread")]
async fn a_command_goes_first_with_all_its_steps() {
    let home = Home::new("everything").await;
    home.room(TEA, 20);
    home.sync(&[(TEA, 5, true)]);
    let mut run = home.start().await;
    run.until(HistoryStands::Fetches).await;
    run.until(HistoryStands::Done).await;
    let room = RoomKey(*run.rooms.keys().next().expect("a room that was fetched"));
    let mut pairs = Vec::new();
    for n in 0..5 {
        let (done, person) = oneshot::channel();
        let id = format!("@guest{n}:hs.test");
        run.say(Command::Moderation(ModerationCommand::Person { id, done }));
        let user = person.await.expect("an answer").expect("a user ID");
        pairs.push(Pair {
            room,
            user,
            agreed: None,
            own: None,
        });
    }
    Mock::given(method("GET"))
        .and(path_regex("/rooms/[^/]+/state/"))
        .respond_with(error(403, "M_FORBIDDEN").set_delay(Duration::from_millis(400)))
        .mount(home.server.server())
        .await;
    let (answers, mut answered) = mpsc::unbounded_channel();
    let (_stopper, stop) = stopper();
    let batch = Batch {
        act: Act::Remove,
        pairs,
        reason: None,
        answers: false,
        pattern: false,
        yes: false,
        unshared: false,
        ahead: Vec::new(),
    };
    run.say(Command::Moderation(ModerationCommand::Act {
        batch,
        stop,
        answers,
    }));
    home.room(JAM, 150);
    home.sync(&[(JAM, 5, true)]);
    let began = tokio::time::Instant::now();
    let mut steps = Vec::new();
    while let Some((_, answer)) = tokio::time::timeout(STEP, answered.recv())
        .await
        .expect("in time")
    {
        steps.push(answer);
    }
    assert_eq!(steps.len(), 5);
    let took = began.elapsed();
    assert!(took >= Duration::from_secs(2), "{steps:?} without asking");
    assert_eq!(home.asked(), [page(TEA, 15)]);
    run.found("jam", 150).await;
    assert_eq!(home.asked()[1..], [page(JAM, 145), page(JAM, 45)]);
    run.stop().await;
}

/// What a sync left out is asked for from where it says, up to what is there.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_cut_sync_left_out_is_fetched() {
    let home = Home::new("everything").await;
    home.room(TEA, 20);
    home.sync(&[(TEA, 5, true)]);
    let mut run = home.start().await;
    run.until(HistoryStands::Fetches).await;
    run.until(HistoryStands::Done).await;
    assert_eq!(home.asked(), [page(TEA, 15)]);
    assert_eq!(run.older().await, Older::Start, "nothing is left to load");

    home.room(TEA, 60);
    home.sync(&[(TEA, 3, true)]);
    run.found("tea", 60).await;
    run.until(HistoryStands::Done).await;
    assert_eq!(home.asked()[1..], [page(TEA, 57)]);
    run.stop().await;
}

/// A token that the homeserver no longer takes gives way to one asked for by
/// the oldest message held.
#[tokio::test(flavor = "multi_thread")]
async fn a_token_that_is_not_taken_is_replaced() {
    let home = Home::new("everything").await;
    home.room(TEA, 20);
    home.change(TEA, |room| room.stale = vec!["t15".to_owned()]);
    home.sync(&[(TEA, 5, true)]);
    let mut run = home.start().await;
    run.found("tea", 20).await;
    let oldest = Asked::Place(TEA.to_owned(), "$m16teahstest".to_owned());
    assert_eq!(home.asked(), [page(TEA, 15), oldest, page(TEA, 16)]);
    run.stop().await;
}

/// A room that the homeserver refuses is not asked about again in this run,
/// and the others go on. One where it asks to wait is asked again after that.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_room_holds_up_no_other() {
    let home = Home::new("everything").await;
    home.room(TEA, 20);
    home.room(JAM, 30);
    home.change(TEA, |room| room.refuses = Some(403));
    home.change(JAM, |room| room.busy = 1);
    home.sync(&[(TEA, 5, true), (JAM, 5, true)]);
    let mut run = home.start().await;
    run.found("jam", 30).await;
    run.until(HistoryStands::Done).await;
    let mut asked = home.asked();
    asked.sort_by_key(|asked| format!("{asked:?}"));
    assert_eq!(asked, [page(JAM, 25), page(JAM, 25), page(TEA, 15)]);
    let mut rooms: Vec<RoomHistory> = run.rooms.values().copied().collect();
    rooms.sort_by_key(|stands| format!("{stands:?}"));
    assert_eq!(rooms, [RoomHistory::Done, RoomHistory::Refused]);
    // What is said of the other room does not suffer for it.
    run.found("jam", 30).await;
    assert_eq!(run.here(), (0, 0, 1));
    run.stop().await;
}

/// What is older than the setting allows is deleted and not asked for, and
/// is fetched again once the user keeps more.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_too_old_is_deleted_and_not_fetched() {
    let home = Home::new("everything").await;
    home.room_over(TEA, 60, DAY_MS);
    home.sync(&[(TEA, 5, true)]);
    let mut run = home.start().await;
    run.found("tea", 60).await;
    run.until(HistoryStands::Done).await;
    let asked = home.asked().len();
    locked(&home.chosen).delete_after = Some("30-days");
    run.say(Command::RefreshRoomSettings);
    run.found("tea", 29).await;
    run.until(HistoryStands::Done).await;
    let (since, ..) = run.here();
    let cut = now_ms() - 30 * DAY_MS;
    assert!(since.abs_diff(cut) < DAY_MS, "{since} and not {cut}");
    run.stop().await;

    // A new run asks for nothing that it would delete.
    let mut run = home.start().await;
    run.until(HistoryStands::Done).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    run.found("tea", 29).await;
    assert_eq!(home.asked().len(), asked);

    locked(&home.chosen).delete_after = Some("never");
    run.say(Command::RefreshRoomSettings);
    run.found("tea", 60).await;
    run.until(HistoryStands::Done).await;
    assert_eq!(run.find("tea").await, (60, 0));
    assert_eq!(run.here().0, 0);
    assert_eq!(home.asked()[asked..], [newest(TEA)]);
    run.stop().await;
}

/// Fetched for the first time under the setting, nothing older than it is
/// kept, however large the pages are.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_too_old_is_kept_of_a_page() {
    let home = Home::new("everything").await;
    locked(&home.chosen).delete_after = Some("90-days");
    home.room_over(TEA, 400, DAY_MS);
    home.sync(&[(TEA, 5, true)]);
    let mut run = home.start().await;
    run.until(HistoryStands::Done).await;
    run.found("tea", 89).await;
    assert_eq!(home.asked(), [page(TEA, 395)]);
    run.stop().await;
}

/// Where there is more than the space, the oldest go, the newest day stays,
/// and what went is not fetched before there is more space.
#[tokio::test(flavor = "multi_thread")]
async fn the_oldest_make_room() {
    let home = Home::new("everything").await;
    home.room_over(TEA, 60, DAY_MS);
    home.sync(&[(TEA, 5, true)]);
    let mut run = home.start().await;
    run.found("tea", 60).await;
    run.until(HistoryStands::Done).await;
    let asked = home.asked().len();
    locked(&home.chosen).max_disk = Some(0);
    run.say(Command::RefreshRoomSettings);
    run.found("tea", 1).await;
    run.until(HistoryStands::Trimmed).await;
    run.stop().await;

    let mut run = home.start().await;
    run.until(HistoryStands::Trimmed).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    run.found("tea", 1).await;
    assert_eq!(home.asked().len(), asked);
    locked(&home.chosen).max_disk = Some(1_000);
    run.say(Command::RefreshRoomSettings);
    run.found("tea", 60).await;
    assert_eq!(home.asked()[asked..], [newest(TEA)]);
    run.stop().await;
}

/// A room's own setting holds instead of the account's, also after the account
/// has left the room.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_keeps_its_messages_for_as_long_as_it_says() {
    let home = Home::new("everything").await;
    home.room_over(TEA, 60, DAY_MS);
    home.room_over(JAM, 60, DAY_MS);
    locked(&home.chosen).kept.insert(TEA, "never");
    home.sync(&[(TEA, 5, true), (JAM, 5, true)]);
    let mut run = home.start().await;
    run.found("tea", 60).await;
    run.found("jam", 60).await;
    locked(&home.chosen).delete_after = Some("30-days");
    run.say(Command::RefreshRoomSettings);
    run.found("jam", 29).await;
    run.found("tea", 60).await;
    let asked = home.asked().len();
    home.membership(TEA, "leave");
    tokio::time::sleep(Duration::from_millis(500)).await;
    run.stop().await;

    // A new run looks at the room that was left too.
    let mut run = home.start().await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    run.found("tea", 0).await;
    home.membership(TEA, "join");
    run.found("tea", 60).await;
    assert_eq!(home.asked().len(), asked, "nothing was fetched again");
    run.stop().await;
}

/// The oldest give way until the file keeps to the space, and no more of them:
/// neither at another look nor where the deletion was cut short.
#[tokio::test(flavor = "multi_thread")]
async fn no_more_goes_than_the_space_takes() {
    for cut_short in [false, true] {
        let home = Home::new("arriving").await;
        // 200 days of messages with letters enough for two megabytes.
        home.room_over(TEA, 4_000, DAY_MS / 20);
        home.change(TEA, |room| {
            for (n, event) in room.events.iter_mut().enumerate() {
                let words: Vec<String> = (1..12).map(|k| (n * k * 7_919).to_string()).collect();
                event["content"]["body"] = json!(format!("tea {}", words.join(" ")));
            }
        });
        home.sync(&[(TEA, 4_000, true)]);
        let mut run = home.start().await;
        run.found("tea", 4_000).await;
        let size = home.indexed();
        assert!(size > 1_200_000, "{size}");
        locked(&home.chosen).max_disk = Some(1);
        run.say(Command::RefreshRoomSettings);
        let mut left = 4_000;
        while left == 4_000 {
            left = run.find("tea").await.0;
        }
        if cut_short {
            run.stop().await;
            run = home.start().await;
        }
        home.fits(1_000_000, &run).await;
        // None of the later looks has more go.
        for _again in 0..3 {
            tokio::time::sleep(Duration::from_secs(1)).await;
            run.say(Command::RefreshRoomSettings);
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        left = run.find("tea").await.0;
        home.fits(1_000_000, &run).await;
        let share = 4_000 * 950_000 / usize::try_from(size).expect("small");
        assert!(left * 10 >= share * 8, "{left} left, {share} fit");
        run.stop().await;
    }
}

/// Nothing is deleted where nobody says how much is to be kept.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_deleted_without_an_answer() {
    let home = Home::new("everything").await;
    home.room_over(TEA, 60, DAY_MS);
    home.sync(&[(TEA, 5, true)]);
    let mut run = home.start().await;
    run.found("tea", 60).await;
    locked(&home.chosen).delete_after = None;
    locked(&home.chosen).max_disk = None;
    run.say(Command::RefreshRoomSettings);
    tokio::time::sleep(Duration::from_millis(500)).await;
    run.found("tea", 60).await;
    run.stop().await;
    let mut run = home.start().await;
    run.until(HistoryStands::Done).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    run.found("tea", 60).await;
    run.stop().await;
}

/// The space used up, nothing is asked for.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_fetched_without_space() {
    let home = Home::new("everything").await;
    locked(&home.chosen).max_disk = Some(0);
    home.room(TEA, 20);
    home.sync(&[(TEA, 5, true)]);
    let mut run = home.start().await;
    // Right after midnight nothing older is of the one day that stays.
    while !matches!(run.stands, HistoryStands::Full | HistoryStands::Trimmed) {
        run.next().await;
    }
    assert_eq!(home.asked(), []);
    locked(&home.chosen).max_disk = Some(1);
    run.say(Command::RefreshRoomSettings);
    run.found("tea", 20).await;
    run.stop().await;
}

/// A pause holds over a restart; what goes on after it begins where it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_pause_holds_over_a_restart() {
    let home = Home::new("everything").await;
    home.room(TEA, 250);
    home.sync(&[(TEA, 5, true)]);
    // The pause comes while the first page does.
    home.change(TEA, |room| room.slow = true);
    let mut run = home.start().await;
    home.asked_for(1).await;
    run.say(Command::History(HistoryCommand::Pause));
    run.until(HistoryStands::Paused).await;
    run.stop().await;
    let mut run = home.start().await;
    run.until(HistoryStands::Paused).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(home.asked(), [page(TEA, 245)]);
    run.say(Command::History(HistoryCommand::GoOn));
    run.until(HistoryStands::Done).await;
    assert_eq!(home.asked()[1..], [page(TEA, 145), page(TEA, 45)]);
    run.stop().await;
}

/// A pause and a cancel hold in the next run although the account stops before
/// the request that is on its way has its answer. Nothing is said to be still
/// fetched after the cancel, whose setting is not saved here.
#[tokio::test(flavor = "multi_thread")]
async fn what_the_user_asked_for_last_outlives_a_stop() {
    for (command, stands) in [
        (HistoryCommand::Pause, HistoryStands::Paused),
        (HistoryCommand::Cancel, HistoryStands::Done),
    ] {
        let home = Home::new("everything").await;
        home.room(TEA, 250);
        home.sync(&[(TEA, 5, true)]);
        home.change(TEA, |room| room.slow = true);
        let mut run = home.start().await;
        home.asked_for(1).await;
        run.until(HistoryStands::Fetches).await;
        run.say(Command::History(command));
        run.stop().await;
        let mut run = home.start().await;
        run.until(stands).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(home.asked(), [page(TEA, 245)], "{command:?}");
        run.find("tea").await;
        let more = |how: &RoomHistory| matches!(how, RoomHistory::Since(_));
        let paused = command == HistoryCommand::Pause;
        assert_eq!(run.rooms.values().any(more), paused, "{command:?}");
        run.stop().await;
    }
}

/// Where another depth is chosen before the account has heard of a cancel, the
/// first it says after that names every room that is fetched again, though
/// nothing of it changed.
#[tokio::test(flavor = "multi_thread")]
async fn every_room_is_told_again_after_a_cancel() {
    let home = Home::new("everything").await;
    home.room(TEA, 250);
    home.sync(&[(TEA, 5, true)]);
    home.change(TEA, |room| room.slow = true);
    let mut run = home.start().await;
    home.asked_for(1).await;
    run.until(HistoryStands::Fetches).await;
    // It is read once the account hears of the cancel, and not before.
    locked(&home.chosen).history = "5-years";
    run.say(Command::History(HistoryCommand::Cancel));
    let heard = loop {
        if let AccountEvent::History(now) = run.next().await
            && now.cancels == 1
        {
            break now;
        }
    };
    assert_eq!(heard.stands, HistoryStands::Fetches);
    assert!(
        matches!(heard.rooms[..], [(_, RoomHistory::Since(_))]),
        "{heard:?}"
    );
    run.found("tea", 250).await;
    run.stop().await;
}

/// After a cancel nothing old is fetched, in the next run either, but what a
/// cut sync leaves out then is. Chosen anew, all of it is wanted again.
#[tokio::test(flavor = "multi_thread")]
async fn a_cancel_leaves_what_arrives() {
    let home = Home::new("everything").await;
    home.room(TEA, 250);
    home.sync(&[(TEA, 5, true)]);
    home.change(TEA, |room| room.slow = true);
    let mut run = home.start().await;
    home.asked_for(1).await;
    run.until(HistoryStands::Fetches).await;
    run.say(Command::History(HistoryCommand::Cancel));
    // Once the page on its way is taken in.
    run.until(HistoryStands::Done).await;
    // The window writes the setting.
    locked(&home.chosen).history = "arriving";
    run.say(Command::RefreshRoomSettings);
    run.stop().await;

    let mut run = home.start().await;
    run.until(HistoryStands::Done).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(home.asked(), [page(TEA, 245)]);
    home.change(TEA, |room| {
        let before = now_ms() - 300;
        for n in 251..=300 {
            room.events
                .push(message(TEA, n, before + n, &format!("tea {n}")));
        }
    });
    home.sync(&[(TEA, 5, true)]);
    run.found("tea", 155).await;
    assert_eq!(home.asked()[1..], [page(TEA, 295)]);

    locked(&home.chosen).history = "everything";
    run.say(Command::RefreshRoomSettings);
    run.found("tea", 300).await;
    assert_eq!(home.asked()[2..], [page(TEA, 145), page(TEA, 45)]);
    run.stop().await;
}

/// Where only what arrives is wanted, nothing is asked for that was there
/// before, at a first start or at one where that is chosen, in a room of the
/// account or one that it comes into; what a cut sync leaves out is.
#[tokio::test(flavor = "multi_thread")]
async fn only_what_arrives_asks_for_nothing_older() {
    let home = Home::new("arriving").await;
    home.room(TEA, 250);
    home.sync(&[(TEA, 5, true)]);
    let mut run = home.start().await;
    run.found("tea", 5).await;
    run.until(HistoryStands::Done).await;
    home.room(JAM, 40);
    home.sync(&[(JAM, 1, true)]);
    run.found("jam", 1).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(home.asked(), []);
    home.grows(TEA, 50);
    home.sync(&[(TEA, 5, true)]);
    run.found("tea", 105).await;
    assert_eq!(home.asked(), [page(TEA, 295)]);
    run.stop().await;

    let mut run = home.start().await;
    run.until(HistoryStands::Done).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(home.asked().len(), 1, "a run that ended in order");
    run.stop().await;
}

/// Chosen after other settings, it asks for nothing that was missing then.
#[tokio::test(flavor = "multi_thread")]
async fn only_what_arrives_counts_from_when_it_is_chosen() {
    let home = Home::new("ask").await;
    home.room(TEA, 250);
    let mut run = home.start().await;
    run.until(HistoryStands::Unasked).await;
    let began = now_ms();
    home.sync(&[(TEA, 5, true)]);
    // One first read after the choice counts from when it was followed.
    home.setting_read(TEA).await;
    // The messages of a sync can be found before what it left out is on
    // record, which counts from that moment: so each sync is waited for until
    // it is, the first too, or it would be taken for the second.
    run.lacks_before(began).await;
    let grew = now_ms();
    home.grows(TEA, 50);
    home.sync(&[(TEA, 5, true)]);
    run.lacks_before(grew).await;
    run.found("tea", 10).await;
    locked(&home.chosen).history = "arriving";
    run.say(Command::RefreshRoomSettings);
    run.until(HistoryStands::Done).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(home.asked(), []);
    run.stop().await;
}

/// A cancel holds over a restart where its setting was never saved, until the
/// user has it go on or chooses another.
#[tokio::test(flavor = "multi_thread")]
async fn a_cancel_holds_without_its_setting() {
    for goes_on in [true, false] {
        let home = Home::new("everything").await;
        home.room(TEA, 250);
        home.sync(&[(TEA, 5, true)]);
        home.change(TEA, |room| room.slow = true);
        let mut run = home.start().await;
        home.asked_for(1).await;
        run.until(HistoryStands::Fetches).await;
        run.say(Command::History(HistoryCommand::Cancel));
        run.until(HistoryStands::Done).await;
        run.stop().await;
        let mut run = home.start().await;
        run.until(HistoryStands::Done).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(home.asked(), [page(TEA, 245)]);
        if goes_on {
            run.say(Command::History(HistoryCommand::GoOn));
        } else {
            locked(&home.chosen).history = "5-years";
            run.say(Command::RefreshRoomSettings);
        }
        run.found("tea", 250).await;
        assert_eq!(home.asked()[1..], [page(TEA, 145), page(TEA, 45)]);
        run.stop().await;
    }
}

/// A room refused is asked for again once the account left it and came back,
/// and not for anything else that comes of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_joined_again_is_no_longer_refused() {
    let home = Home::new("everything").await;
    home.room(TEA, 20);
    home.change(TEA, |room| room.refuses = Some(403));
    home.sync(&[(TEA, 5, true)]);
    let mut run = home.start().await;
    run.until(HistoryStands::Fetches).await;
    run.until(HistoryStands::Done).await;
    home.grows(TEA, 1);
    home.sync(&[(TEA, 1, false)]);
    run.found("tea", 6).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(home.asked().len(), 1);
    home.change(TEA, |room| room.refuses = None);
    home.membership(TEA, "leave");
    home.membership(TEA, "join");
    run.found("tea", 21).await;
    run.stop().await;
}

/// The same where both are over before the task looks at its rooms again, since
/// it waits for a page of another one, and where one answer to a sync holds
/// both and says only that the account is there.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_joined_again_during_a_request_is_no_longer_refused() {
    for comes in [&["leave", "join"][..], &["join"]] {
        let home = Home::new("everything").await;
        home.room(TEA, 20);
        home.change(TEA, |room| room.refuses = Some(403));
        home.sync(&[(TEA, 5, true)]);
        home.membership(TEA, "join");
        let mut run = home.start().await;
        run.until(HistoryStands::Fetches).await;
        run.until(HistoryStands::Done).await;
        home.room(JAM, 250);
        home.change(JAM, |room| room.slow = true);
        home.sync(&[(JAM, 5, true)]);
        let page_of_jam = || {
            let asked = home.asked();
            asked
                .iter()
                .any(|a| matches!(a, Asked::Page(id, _) if id == JAM))
        };
        let began = tokio::time::Instant::now();
        while !page_of_jam() {
            assert!(began.elapsed() < STEP, "the other room is not asked for");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        home.change(TEA, |room| room.refuses = None);
        for membership in comes {
            home.membership(TEA, membership);
        }
        run.found("tea", 20).await;
        run.found("jam", 250).await;
        run.stop().await;
    }
}

/// The setting of a room can depend on what the room is: one that becomes
/// encrypted is let go of where nothing is kept of those that are.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_whose_setting_changes_with_it_is_let_go_of() {
    let home = Home::new("everything").await;
    locked(&home.chosen).encrypted = Some("off");
    home.room(TEA, 20);
    home.sync(&[(TEA, 5, true)]);
    let mut run = home.start().await;
    run.found("tea", 20).await;
    home.change(TEA, |room| room.encrypted = true);
    home.sync(&[(TEA, 0, false)]);
    run.found("tea", 0).await;
    run.stop().await;
}

/// Nothing is kept of a room switched off, and nothing fetched; switched on
/// again, it is fetched from its newest message.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_switched_off_is_emptied() {
    let home = Home::new("everything").await;
    home.room(TEA, 20);
    home.room(JAM, 20);
    home.sync(&[(TEA, 5, true), (JAM, 5, true)]);
    let mut run = home.start().await;
    run.found("tea", 20).await;
    run.found("jam", 20).await;
    locked(&home.chosen).rooms.insert(TEA, "off");
    run.say(Command::RefreshRoomSettings);
    run.found("tea", 0).await;
    run.found("jam", 20).await;
    assert_eq!(run.here(), (0, 1, 0));
    let asked = home.asked().len();
    run.stop().await;
    let mut run = home.start().await;
    run.until(HistoryStands::Done).await;
    run.found("tea", 0).await;
    assert_eq!(home.asked().len(), asked);

    locked(&home.chosen).rooms.clear();
    run.say(Command::RefreshRoomSettings);
    run.found("tea", 20).await;
    assert_eq!(home.asked()[asked..], [newest(TEA)]);
    run.stop().await;
}

/// Encrypts `event` of [`TEA`] with `session`.
fn seal(event: &mut Value, session: &mut GroupSession) {
    let plain = json!({
        "type": event["type"],
        "content": event["content"],
        "room_id": TEA,
    });
    let sealed = session.encrypt(plain.to_string());
    event["type"] = json!("m.room.encrypted");
    event["content"] = json!({
        "algorithm": "m.megolm.v1.aes-sha2",
        "sender_key": Curve25519PublicKey::from_bytes([7; 32]).to_base64(),
        "device_id": "CAROLDEV",
        "session_id": session.session_id(),
        "ciphertext": sealed.to_base64(),
    });
}

/// The key of the session `session` as an export holds it.
fn exported(session: &GroupSession) -> ExportedRoomKey {
    let inbound = InboundGroupSession::new(&session.session_key(), SessionConfig::version_1());
    ExportedRoomKey {
        algorithm: EventEncryptionAlgorithm::MegolmV1AesSha2,
        room_id: RoomId::parse(TEA).expect("a room ID"),
        sender_key: Curve25519PublicKey::from_bytes([7; 32]),
        session_id: session.session_id(),
        session_key: inbound.export_at_first_known_index(),
        sender_claimed_keys: std::iter::empty().collect(),
        forwarding_curve25519_key_chain: Vec::new(),
        shared_history: false,
    }
}

/// Old messages of an encrypted room are found as soon as their key is here,
/// however long after they were fetched.
#[tokio::test(flavor = "multi_thread")]
async fn a_fetched_message_is_found_once_its_key_comes() {
    let home = Home::new("everything").await;
    home.room(TEA, 20);
    let mut session = GroupSession::new(SessionConfig::version_1());
    let key = exported(&session);
    home.change(TEA, |room| {
        room.encrypted = true;
        for event in &mut room.events {
            seal(event, &mut session);
        }
    });
    home.sync(&[(TEA, 5, true)]);
    let mut run = home.start().await;
    run.until(HistoryStands::Fetches).await;
    run.until(HistoryStands::Done).await;
    assert_eq!(home.asked(), [page(TEA, 15)]);
    while run.find("tea").await != (0, 20) {}

    let client = run.client.clone().expect("held");
    let machine = client.olm_machine_for_testing().await;
    let store = machine.as_ref().expect("its encryption").store();
    store
        .import_exported_room_keys(vec![key], |_, _| {})
        .await
        .expect("the key is kept");
    drop(machine);
    drop(client);
    run.found("tea", 20).await;
    assert_eq!(run.find("tea").await.1, 0);
    assert_eq!(home.asked().len(), 1);
    run.stop().await;
}

/// A run that was cut off may have missed what a sync brought: the next asks
/// for the newest messages of each room, and only until it meets what is
/// there.
#[tokio::test(flavor = "multi_thread")]
async fn a_run_that_was_cut_off_is_made_good() {
    let home = Home::new("everything").await;
    home.room(TEA, 250);
    home.sync(&[(TEA, 5, true)]);
    let mut run = home.start().await;
    run.found("tea", 250).await;
    run.until(HistoryStands::Done).await;
    let asked = home.asked().len();
    // Somebody still holds the client: more could come of it.
    run.end().await;
    drop(run);

    home.room(TEA, 260);
    let mut run = home.start().await;
    run.found("tea", 260).await;
    run.until(HistoryStands::Done).await;
    assert_eq!(home.asked()[asked..], [newest(TEA)]);
    run.stop().await;
}
