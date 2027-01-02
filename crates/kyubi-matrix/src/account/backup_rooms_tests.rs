// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which room keys a store hands out for the key backup (D1421), against the
//! SDK's own store in memory.

use std::collections::{BTreeMap, BTreeSet};

use matrix_sdk::ruma::events::AnySyncStateEvent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{device_id, owned_room_id, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk_base::crypto::OlmMachineBuilder;
use matrix_sdk_base::crypto::olm::ExportedRoomKey;
use matrix_sdk_base::crypto::store::MemoryStore;
use matrix_sdk_base::crypto::store::types::BackupDecryptionKey;
use matrix_sdk_base::crypto::types::EventEncryptionAlgorithm;
use matrix_sdk_base::crypto::vodozemac::{Curve25519PublicKey, megolm};
use matrix_sdk_test::{JoinedRoomBuilder, LeftRoomBuilder};
use proptest::prelude::*;
use serde_json::{Value as Json, json};
use tokio::task::JoinHandle;

use super::super::room_settings::RoomRequest;
use super::*;

const VERSION: &str = "1";
const LIMIT: usize = 100;

fn key(room: &RoomId) -> InboundGroupSession {
    let config = megolm::SessionConfig::version_1;
    let session = megolm::GroupSession::new(config());
    let inbound = megolm::InboundGroupSession::new(&session.session_key(), config());
    InboundGroupSession::from_export(&ExportedRoomKey {
        algorithm: EventEncryptionAlgorithm::MegolmV1AesSha2,
        room_id: room.to_owned(),
        sender_key: Curve25519PublicKey::from_bytes([7; 32]),
        session_id: session.session_id(),
        session_key: inbound.export_at_first_known_index(),
        sender_claimed_keys: std::iter::empty().collect(),
        forwarding_curve25519_key_chain: Vec::new(),
        shared_history: false,
    })
    .expect("a key")
}

/// A store, and what the settings say of each of its rooms.
struct Home {
    store: MemoryStore,
    rooms: BackupRooms,
    says: Arc<Mutex<BTreeMap<OwnedRoomId, Answer>>>,
    asked: Arc<AtomicUsize>,
    serving: Option<JoinHandle<()>>,
}

impl Home {
    fn new() -> Self {
        Self {
            store: MemoryStore::new(),
            rooms: BackupRooms::default(),
            says: Arc::default(),
            asked: Arc::default(),
            serving: None,
        }
    }

    /// Answers as the account's task does.
    fn serve(&mut self) {
        let (route, mut questions) = mpsc::unbounded_channel::<Question>();
        *locked(&self.rooms.0.route) = Some(route);
        let (says, asked) = (Arc::clone(&self.says), Arc::clone(&self.asked));
        self.serving = Some(tokio::spawn(async move {
            while let Some(Question { rooms, answers }) = questions.recv().await {
                asked.fetch_add(1, Ordering::Relaxed);
                let says = locked(&says).clone();
                for room in rooms {
                    let said = says.get(&room).copied().unwrap_or(Answer::Unread);
                    let _gone = answers.send((room, said));
                }
            }
        }));
    }

    fn set(&self, room: &RoomId, answer: Answer) {
        locked(&self.says).insert(room.to_owned(), answer);
        self.rooms.settings_changed();
    }

    async fn save(&self, room: &RoomId, many: usize) {
        let keys = (0..many).map(|_| key(room)).collect();
        self.store
            .save_inbound_group_sessions(keys, None)
            .await
            .expect("saved");
        self.rooms.keys_changed();
    }

    /// Uploads as the SDK does, until the store hands out nothing. How many
    /// keys of each room went.
    async fn upload(&self) -> BTreeMap<OwnedRoomId, usize> {
        let mut went = BTreeMap::new();
        loop {
            let keys = self
                .rooms
                .next(&self.store, VERSION, LIMIT)
                .await
                .expect("read");
            if keys.is_empty() {
                return went;
            }
            assert!(keys.len() <= LIMIT, "a batch is no larger than asked for");
            let sent: BTreeSet<&str> = keys.iter().map(InboundGroupSession::session_id).collect();
            assert_eq!(sent.len(), keys.len(), "each key goes once");
            let marks: Vec<(&RoomId, &str)> = keys
                .iter()
                .map(|key| (key.room_id(), key.session_id()))
                .collect();
            self.store
                .mark_inbound_group_sessions_as_backed_up(VERSION, &marks)
                .await
                .expect("marked");
            for key in &keys {
                *went.entry(key.room_id().to_owned()).or_default() += 1;
            }
        }
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::Relaxed)
    }
}

#[tokio::test]
async fn nothing_goes_before_the_settings_can_be_read() {
    let room = owned_room_id!("!a:example.org");
    let mut home = Home::new();
    home.save(&room, 3).await;
    locked(&home.says).insert(room.clone(), Answer::Goes);
    assert_eq!(home.upload().await, BTreeMap::new());

    // Nobody tells the store that the settings can be read now.
    home.serve();
    assert_eq!(home.upload().await, BTreeMap::from([(room, 3)]));
}

#[tokio::test]
async fn the_keys_of_a_room_that_is_left_out_stay_and_hold_nothing_up() {
    let (out, goes) = (
        owned_room_id!("!out:example.org"),
        owned_room_id!("!goes:example.org"),
    );
    let mut home = Home::new();
    home.serve();
    home.set(&out, Answer::Stays);
    home.set(&goes, Answer::Goes);
    home.save(&out, 450).await;
    home.save(&goes, 120).await;
    home.save(&out, 30).await;
    assert_eq!(home.upload().await, BTreeMap::from([(goes.clone(), 120)]));

    // They were not marked: turned on again, they go.
    home.set(&out, Answer::Goes);
    assert_eq!(home.upload().await, BTreeMap::from([(out, 480)]));
    assert_eq!(home.upload().await, BTreeMap::new());
}

#[tokio::test]
async fn a_look_is_saved_only_while_every_key_stays_and_nothing_changed() {
    let (out, unread) = (
        owned_room_id!("!out:example.org"),
        owned_room_id!("!unread:example.org"),
    );
    let mut home = Home::new();
    home.serve();
    home.set(&out, Answer::Stays);
    home.save(&out, 2).await;
    assert_eq!(home.upload().await, BTreeMap::new());
    let asked = home.asked();
    assert_eq!(home.upload().await, BTreeMap::new());
    assert_eq!(home.asked(), asked, "nothing changed, so nobody is asked");

    // A room whose settings can't be read is asked about each time, and goes
    // as soon as they can, without a word of it.
    home.save(&unread, 1).await;
    assert_eq!(home.upload().await, BTreeMap::new());
    let asked = home.asked();
    assert_eq!(home.upload().await, BTreeMap::new());
    assert!(
        home.asked() > asked,
        "what could not be read is asked again"
    );
    locked(&home.says).insert(unread.clone(), Answer::Goes);
    assert_eq!(home.upload().await, BTreeMap::from([(unread, 1)]));
}

#[tokio::test]
async fn nobody_answering_any_more_holds_everything_back() {
    let room = owned_room_id!("!a:example.org");
    let mut home = Home::new();
    home.serve();
    home.set(&room, Answer::Goes);
    home.save(&room, 1).await;
    let serving = home.serving.take().expect("served");
    serving.abort();
    let _ended = serving.await;
    assert_eq!(home.upload().await, BTreeMap::new());
    assert_eq!(home.rooms.answer(&room).await, Answer::Unread);
}

/// What is not known of a room holds it back, unless nothing that could come
/// to light would change the answer. A no needs no more than it says.
#[test]
fn only_a_sure_yes_lets_a_room_go() {
    let found = |value, certain| {
        Some(RoomsOwn {
            value,
            own: false,
            locked: false,
            certain,
        })
    };
    for (known, certain, yes) in [
        (true, true, Answer::Goes),
        (true, false, Answer::Goes),
        (false, true, Answer::Goes),
        (false, false, Answer::Unread),
    ] {
        assert_eq!(answer_of(found(json!(true), certain).as_ref(), known), yes);
        let no = found(json!(false), certain);
        assert_eq!(answer_of(no.as_ref(), known), Answer::Stays);
        let odd = found(json!("true"), certain);
        assert_eq!(answer_of(odd.as_ref(), known), Answer::Unread);
        assert_eq!(answer_of(None, known), Answer::Unread);
    }
}

/// A room turned off while the others are asked about does not go with what
/// was read before.
#[tokio::test]
async fn a_change_during_a_look_begins_it_again() {
    let (a, b) = (
        owned_room_id!("!a:example.org"),
        owned_room_id!("!b:example.org"),
    );
    let home = Home::new();
    home.save(&a, 1).await;
    home.save(&b, 1).await;
    let (route, mut questions) = mpsc::unbounded_channel::<Question>();
    *locked(&home.rooms.0.route) = Some(route);
    let rooms = home.rooms.clone();
    let left_out = a.clone();
    tokio::spawn(async move {
        let mut first = true;
        while let Some(Question { rooms: of, answers }) = questions.recv().await {
            for room in of {
                let stays = !first && room == left_out;
                let said = if stays { Answer::Stays } else { Answer::Goes };
                let _gone = answers.send((room, said));
            }
            if first {
                rooms.settings_changed();
            }
            first = false;
        }
    });
    assert_eq!(home.upload().await, BTreeMap::from([(b, 1)]));
}

/// The answers that came count, though the rest never does.
#[tokio::test]
async fn one_room_without_an_answer_holds_up_no_other() {
    let (answered, silent) = (
        owned_room_id!("!answered:example.org"),
        owned_room_id!("!silent:example.org"),
    );
    let home = Home::new();
    home.save(&silent, 2).await;
    home.save(&answered, 2).await;
    let (route, mut questions) = mpsc::unbounded_channel::<Question>();
    *locked(&home.rooms.0.route) = Some(route);
    let goes = answered.clone();
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Some(Question { rooms, answers }) = questions.recv().await {
            if rooms.contains(&goes) {
                let _gone = answers.send((goes.clone(), Answer::Goes));
            }
            held.push(answers);
        }
    });
    assert_eq!(home.upload().await, BTreeMap::from([(answered, 2)]));
}

/// A look that settled everything is not relied on for ever: a room can leave
/// the space that kept it out, and nobody tells.
#[tokio::test]
async fn a_saved_look_is_good_for_a_time() {
    let room = owned_room_id!("!a:example.org");
    let mut home = Home::new();
    home.serve();
    home.set(&room, Answer::Stays);
    home.save(&room, 1).await;
    assert_eq!(home.upload().await, BTreeMap::new());
    locked(&home.says).insert(room.clone(), Answer::Goes);
    assert_eq!(home.upload().await, BTreeMap::new(), "a saved look");
    // None where the computer has not run for that long, which counts alike.
    *locked(&home.rooms.0.looked) = Instant::now().checked_sub(LOOK_HOLDS);
    assert_eq!(home.upload().await, BTreeMap::from([(room, 1)]));
}

const SPACE: &str = "!space:hs.test";

fn state(sender: &str, kind: &str, key: &str, content: &Json) -> Raw<AnySyncStateEvent> {
    serde_json::from_value(json!({
        "type": kind,
        "state_key": key,
        "event_id": format!("${kind}{}:hs.test", key.len()),
        "sender": sender,
        "origin_server_ts": 0,
        "content": content,
    }))
    .expect("raw")
}

/// The state of a room or a space as a sync brings it, `more` in it. Without
/// `own`, the account's own membership has not come.
fn room(client: &Client, id: &str, own: bool, more: &[(&str, &str)]) -> JoinedRoomBuilder {
    let me = client.user_id().expect("logged in").as_str();
    let mut create = json!({ "room_version": "11" });
    if id.starts_with("!space") {
        create["type"] = json!("m.space");
    }
    let via = json!({ "via": ["hs.test"] });
    let mut events = vec![state(me, "m.room.create", "", &create)];
    events.extend(own.then(|| state(me, "m.room.member", me, &json!({ "membership": "join" }))));
    events.extend(more.iter().map(|(kind, key)| state(me, kind, key, &via)));
    JoinedRoomBuilder::new(&RoomId::parse(id).expect("a room ID")).add_state_bulk(events)
}

/// Settings by which the backup takes every room but those that name [`SPACE`]
/// or are listed by it. Nothing is `certain`, unless a room is called so.
fn all_but_the_space() -> RoomSettingsLookups {
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let RoomRequest::Rooms(asked) = request else {
                continue;
            };
            assert_eq!(asked.key, BACKUP_UPLOAD);
            let in_space = |id: &RoomId| {
                asked.graph.rooms.iter().any(|room| {
                    let lists = room.id == SPACE.as_bytes()
                        && room.children.iter().any(|child| child == id.as_bytes());
                    let names = room.id == id.as_bytes()
                        && room.parents.iter().any(|p| p.parent == SPACE.as_bytes());
                    lists || names
                })
            };
            let found = asked.rooms.iter().map(|(id, facts)| {
                assert!(facts.encrypted, "a room with keys is an encrypted one");
                Some(RoomsOwn {
                    value: json!(!in_space(id)),
                    own: false,
                    locked: false,
                    certain: id.as_str().starts_with("!certain"),
                })
            });
            let _gone = asked.reply.send(found.collect());
        }
    });
    route
}

/// What the settings say of a room counts as a yes only once the room, its
/// spaces and the list of rooms are known: a room that was joined a moment ago
/// may be in the space that leaves it out.
#[tokio::test]
async fn a_room_goes_only_once_it_and_its_spaces_are_known() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    for (id, own, more) in [
        (SPACE, true, &[("m.space.child", "!listed:hs.test")][..]),
        ("!plain:hs.test", true, &[]),
        ("!listed:hs.test", true, &[]),
        ("!names:hs.test", true, &[("m.space.parent", SPACE)]),
        ("!fresh:hs.test", false, &[]),
        ("!certain-fresh:hs.test", false, &[]),
        ("!left:hs.test", true, &[]),
    ] {
        server
            .sync_room(&client, room(&client, id, own, more))
            .await;
    }
    let left = RoomId::parse("!left:hs.test").expect("a room ID");
    server.sync_room(&client, LeftRoomBuilder::new(&left)).await;

    let lookups = all_but_the_space();
    let acct = AcctId::new_random();
    let rooms = [
        "!plain:hs.test",
        "!listed:hs.test",
        "!names:hs.test",
        "!fresh:hs.test",
        "!certain-fresh:hs.test",
        "!left:hs.test",
        "!unknown:hs.test",
        "!certain-unknown:hs.test",
    ]
    .map(|id| RoomId::parse(id).expect("a room ID"));
    let said = async |listed| {
        let said: BTreeMap<_, _> = says(&client, acct, Some(&lookups), &rooms, listed)
            .await
            .into_iter()
            .collect();
        rooms.each_ref().map(|room| said.get(room).copied())
    };
    use Answer::{Goes, Stays, Unread};
    assert_eq!(
        said(true).await,
        [Goes, Stays, Stays, Unread, Goes, Goes, Unread, Goes].map(Some)
    );
    // Before the list of rooms is whole, a space may be missing from it.
    assert_eq!(
        said(false).await,
        [Unread, Stays, Stays, Unread, Goes, Unread, Unread, Goes].map(Some)
    );
    assert_eq!(says(&client, acct, None, &rooms, true).await, []);

    // A space whose own state has not come may list any of them.
    let bare = room(&client, "!space-fresh:hs.test", false, &[]);
    server.sync_room(&client, bare).await;
    assert_eq!(
        said(true).await,
        [Unread, Stays, Stays, Unread, Goes, Unread, Unread, Goes].map(Some)
    );
}

/// An upload that failed is not sent again as it was: the next one holds what
/// the store hands out by then (the change of `BackupMachine::backup` in our
/// copy of matrix-sdk-crypto).
#[tokio::test]
async fn an_upload_that_failed_is_made_anew() {
    let (out, goes) = (
        owned_room_id!("!out:example.org"),
        owned_room_id!("!goes:example.org"),
    );
    let store = Arc::new(MemoryStore::new());
    let machine = OlmMachineBuilder::new(user_id!("@me:example.org"), device_id!("DEVICE"))
        .with_crypto_store(Arc::clone(&store))
        .build()
        .await
        .expect("a machine");
    let backup = BackupDecryptionKey::new().megolm_v1_public_key();
    backup.set_version(VERSION.to_owned());
    let machine = machine.backup_machine();
    machine.enable_backup_v1(backup).await.expect("enabled");
    let left_out = key(&out);
    let marks = (out.clone(), left_out.session_id().to_owned());
    store
        .save_inbound_group_sessions(vec![left_out, key(&goes)], None)
        .await
        .expect("saved");

    let (first, request) = machine.backup().await.expect("read").expect("keys");
    let rooms: Vec<_> = request.rooms.into_keys().collect();
    assert_eq!(rooms, [goes.clone(), out]);

    // The store stops handing one of them out.
    store
        .mark_inbound_group_sessions_as_backed_up(VERSION, &[(&marks.0, &marks.1)])
        .await
        .expect("marked");
    let (second, request) = machine.backup().await.expect("read").expect("a key");
    assert_ne!(first, second);
    assert_eq!(request.rooms.into_keys().collect::<Vec<_>>(), [goes]);
}

/// What happens to an account, in any order.
#[derive(Clone, Debug)]
enum Step {
    /// Keys of a room are saved.
    Save(usize, usize),
    /// The settings say something else of a room.
    Set(usize, Answer),
    /// The SDK asks for a batch. The change comes while the rooms of it are
    /// asked about.
    Batch(usize, Option<(usize, Answer)>),
    /// The state of the backup is reset: no key counts as in it.
    Reset,
}

fn answers() -> impl Strategy<Value = Answer> {
    prop_oneof![
        2 => Just(Answer::Goes),
        2 => Just(Answer::Stays),
        1 => Just(Answer::Unread),
    ]
}

fn steps() -> impl Strategy<Value = Vec<Step>> {
    let change = || (0..ROOMS, answers());
    let step = prop_oneof![
        3 => (0..ROOMS, 1..12_usize).prop_map(|(room, many)| Step::Save(room, many)),
        3 => change().prop_map(|(room, answer)| Step::Set(room, answer)),
        4 => (1..10_usize, proptest::option::of(change()))
            .prop_map(|(limit, midway)| Step::Batch(limit, midway)),
        1 => Just(Step::Reset),
    ];
    proptest::collection::vec(step, 1..30)
}

const ROOMS: usize = 3;

/// Runs `steps` against a store. Every batch holds only keys of rooms that go
/// by what the settings say once it is handed out; and once all go, every key
/// does.
async fn run(steps: Vec<Step>) {
    let rooms: [OwnedRoomId; ROOMS] = [
        owned_room_id!("!0:example.org"),
        owned_room_id!("!1:example.org"),
        owned_room_id!("!2:example.org"),
    ];
    let home = Home::new();
    let midway: Arc<Mutex<Option<(OwnedRoomId, Answer)>>> = Arc::default();
    let (route, mut questions) = mpsc::unbounded_channel::<Question>();
    *locked(&home.rooms.0.route) = Some(route);
    let (says, change, told) = (
        Arc::clone(&home.says),
        Arc::clone(&midway),
        home.rooms.clone(),
    );
    tokio::spawn(async move {
        while let Some(Question { rooms, answers }) = questions.recv().await {
            for room in rooms {
                let said = locked(&says).get(&room).copied();
                let _gone = answers.send((room, said.unwrap_or(Answer::Unread)));
                let change = locked(&change).take();
                if let Some((room, answer)) = change {
                    locked(&says).insert(room, answer);
                    told.settings_changed();
                }
            }
        }
    });
    let mut saved = 0;
    for step in steps {
        match step {
            Step::Save(room, many) => {
                saved += many;
                home.save(&rooms[room], many).await;
            }
            Step::Set(room, answer) => home.set(&rooms[room], answer),
            Step::Reset => {
                home.store.reset_backup_state().await.expect("reset");
                home.rooms.keys_changed();
            }
            Step::Batch(limit, change) => {
                *locked(&midway) = change.map(|(room, answer)| (rooms[room].clone(), answer));
                let keys = home.rooms.next(&home.store, VERSION, limit).await;
                let keys = keys.expect("read");
                locked(&midway).take();
                assert!(keys.len() <= limit);
                for key in &keys {
                    let says = locked(&home.says).get(key.room_id()).copied();
                    assert_eq!(says, Some(Answer::Goes), "a key of a room that stays");
                }
                let marks: Vec<_> = keys.iter().map(|k| (k.room_id(), k.session_id())).collect();
                let marked = home
                    .store
                    .mark_inbound_group_sessions_as_backed_up(VERSION, &marks)
                    .await;
                marked.expect("marked");
            }
        }
    }
    for room in &rooms {
        home.set(room, Answer::Goes);
    }
    home.upload().await;
    let counts = home
        .store
        .inbound_group_session_counts(Some(VERSION))
        .await
        .expect("counted");
    assert_eq!((counts.total, counts.backed_up), (saved, saved));
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, failure_persistence: None, ..ProptestConfig::default() })]

    /// No order of saved keys, settings, syncs and resets hands out a key of a
    /// room that stays, and none loses one that goes.
    #[test]
    fn no_order_of_things_hands_out_a_key_that_stays(steps in steps()) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        runtime.block_on(run(steps));
    }
}
