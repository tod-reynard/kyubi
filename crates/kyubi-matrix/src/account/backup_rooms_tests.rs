// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which room keys a store hands out for the key backup (D1421), against the
//! SDK's own store in memory.

use std::collections::{BTreeMap, BTreeSet};

use matrix_sdk::ruma::owned_room_id;
use matrix_sdk_base::crypto::olm::ExportedRoomKey;
use matrix_sdk_base::crypto::store::MemoryStore;
use matrix_sdk_base::crypto::types::EventEncryptionAlgorithm;
use matrix_sdk_base::crypto::vodozemac::{Curve25519PublicKey, megolm};
use tokio::task::JoinHandle;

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
                let says = locked(&says);
                let read = rooms.iter().map(|room| says.get(room).copied());
                let read = read.map(|says| says.unwrap_or(Answer::Unread)).collect();
                let _gone = answers.send(read);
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

#[test]
fn only_a_plain_yes_lets_a_room_go() {
    use serde_json::json;
    assert_eq!(answer_of(Some(vec![Some(json!(true))])), Answer::Goes);
    assert_eq!(answer_of(Some(vec![Some(json!(false))])), Answer::Stays);
    for other in [
        None,
        Some(vec![]),
        Some(vec![None]),
        Some(vec![Some(json!("true"))]),
    ] {
        assert_eq!(answer_of(other), Answer::Unread);
    }
}
