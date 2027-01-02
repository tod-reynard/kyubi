// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The account's drafts, kept across restarts
//! ([D412](../../../../docs/architecture.md#decision-records)).
//!
//! All of them are one value in the account's SDK state store, sealed under
//! the account's store key for this purpose alone, since the store keeps
//! custom values as given. Room, thread, event and user IDs stand inside the
//! seal only: the key names none, and the UI names everything by the
//! account's own keys. Nothing of it is sent, and the logs say only whether
//! the store took it.
//!
//! What is stored and when is the core's decision, asked by the UI
//! (`kyubi_core::completion`, CM-10 to CM-12). Here a draft is converted and
//! written.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use matrix_sdk::ruma::{EventId, OwnedEventId, OwnedRoomId, OwnedUserId};
use matrix_sdk::{Client, RoomState};
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use super::mentions::{DraftMention, DraftText, MentionTo};
use super::quotes::DraftQuote;
use super::rows::{Keys, RoomKey, RowKey};
use super::threads::{ThreadKey, ThreadKeys};
use crate::fault::{self, Fault};
use crate::log_events;
use crate::storage::StoreKey;
use crate::storage::sealed::{Purpose, open, seal};

/// The state-store key of the drafts. It names no identifier, and not the
/// client.
const DRAFTS_KEY: &[u8] = b"composer.drafts.v1";

/// The room or the thread a draft is written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DraftPlace {
    /// The room.
    pub room: RoomKey,
    /// The thread, for a thread's composer.
    pub thread: Option<ThreadKey>,
}

/// The message a draft answers.
#[derive(Clone, PartialEq, Eq)]
pub enum Answers {
    /// A row of the room's open timeline.
    Row(RowKey),
    /// A message a stored draft answers, before its row is found.
    Stored(StoredReply),
}

impl std::fmt::Debug for Answers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Row(row) => f.debug_tuple("Row").field(row).finish(),
            Self::Stored(_) => f.write_str("Stored(..)"),
        }
    }
}

/// The message a stored draft answers. It holds an event ID, which its
/// `Debug` does not print and which nothing but [`DraftCommand`] takes.
#[derive(Clone, PartialEq, Eq)]
pub struct StoredReply(OwnedEventId);

impl std::fmt::Debug for StoredReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StoredReply(..)")
    }
}

/// A draft as the UI gives it to be stored, and gets it back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    /// The text and its mentions.
    pub text: DraftText,
    /// The message it answers.
    pub answers: Option<Answers>,
    /// Whether such an answer notifies the person who wrote the message: the
    /// bell's choice (D695).
    pub notify: bool,
}

impl Default for Draft {
    /// Nothing typed. An answer notifies unless it is told not to.
    fn default() -> Self {
        Self {
            text: DraftText::default(),
            answers: None,
            notify: true,
        }
    }
}

/// What reading the stored drafts gave.
pub type Drafts = Vec<(DraftPlace, Draft)>;

/// A draft command from the UI.
#[derive(Debug)]
pub enum DraftCommand {
    /// Read the stored drafts.
    Load {
        /// Answered with them, or `None` when the store could not be read.
        done: oneshot::Sender<Option<Drafts>>,
    },
    /// Store a place's draft over the one stored for it, or take that away.
    Store {
        /// The place.
        place: DraftPlace,
        /// The draft; `None` to store none.
        draft: Option<Draft>,
        /// Answered whether the store took it whole: a draft that answers a
        /// message the homeserver does not have yet is stored without that,
        /// and has to be given again.
        done: oneshot::Sender<bool>,
    },
    /// Answer once what was given before is written.
    Settle {
        /// Answered then.
        done: oneshot::Sender<bool>,
    },
    /// Find a message a stored draft answers: in the open timeline of its
    /// place, or, where that has not loaded it, among the messages the account
    /// looks for because a reply answers them (D692).
    FindReply {
        /// The place of the draft.
        place: DraftPlace,
        /// The message.
        reply: StoredReply,
        /// Answered with it.
        done: oneshot::Sender<Option<FoundReply>>,
    },
}

/// Where a message a stored draft answers was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FoundReply {
    /// It is a row of the open timeline of the draft's place.
    Row(RowKey),
    /// The timeline has not loaded it: what the account knows of it so far.
    /// `AccountEvent::Quotes` says when that changes.
    Quote(DraftQuote),
}

/// A mention as it is stored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct SavedMention {
    #[serde(rename = "s")]
    start: usize,
    #[serde(rename = "e")]
    end: usize,
    #[serde(rename = "t")]
    to: SavedTo,
}

/// Whom a stored mention names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum SavedTo {
    #[serde(rename = "u")]
    User(OwnedUserId),
    #[serde(rename = "r")]
    Room(OwnedRoomId),
    #[serde(rename = "a")]
    Everyone,
    #[serde(rename = "l")]
    Link(String),
    #[serde(rename = "e")]
    Emoji(String),
}

/// A draft as it is stored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Saved {
    #[serde(rename = "x")]
    text: String,
    #[serde(default, rename = "m", skip_serializing_if = "Vec::is_empty")]
    mentions: Vec<SavedMention>,
    #[serde(default, rename = "a", skip_serializing_if = "Option::is_none")]
    answers: Option<OwnedEventId>,
    /// Whether the answer notifies nobody by itself. Kept only then, so that
    /// a draft stored before there was a choice reads as it was meant.
    #[serde(default, rename = "q", skip_serializing_if = "std::ops::Not::not")]
    silent: bool,
}

/// The stored drafts of one room: its own, and its threads' by their root.
#[derive(Debug, Default, Serialize, Deserialize)]
struct SavedRoom {
    #[serde(default, rename = "d", skip_serializing_if = "Option::is_none")]
    draft: Option<Saved>,
    #[serde(default, rename = "t", skip_serializing_if = "BTreeMap::is_empty")]
    threads: BTreeMap<OwnedEventId, Saved>,
}

/// Everything stored, by room.
type SavedDrafts = BTreeMap<OwnedRoomId, SavedRoom>;

/// A draft to be stored, with the event of the message it answers.
pub(crate) struct GivenDraft {
    pub(crate) text: DraftText,
    pub(crate) answers: Option<OwnedEventId>,
    pub(crate) notify: bool,
}

/// A draft that was given and is not written yet.
struct Given {
    room: OwnedRoomId,
    /// The thread's root, for a thread's composer.
    root: Option<OwnedEventId>,
    draft: Option<Saved>,
    /// Whether the draft is all of what the UI gave.
    whole: bool,
    done: oneshot::Sender<bool>,
}

/// The account's stored drafts. Its owner calls one method at a time, so
/// what was given last is what is stored.
pub(crate) struct DraftStore {
    client: Client,
    keys: Keys,
    threads: ThreadKeys,
    /// The account's store key, which seals the drafts.
    key: Arc<StoreKey>,
    /// What the store holds, once it was read.
    saved: Option<SavedDrafts>,
    /// What was given and is not answered yet, oldest first. A draft stays
    /// here until its write has ended, so a write that a stop cuts short is
    /// made again and answered (B490).
    given: VecDeque<Given>,
    /// Whether the last write of it failed.
    unwritten: bool,
}

impl DraftStore {
    pub(crate) fn new(client: Client, keys: Keys, threads: ThreadKeys, key: Arc<StoreKey>) -> Self {
        Self {
            client,
            keys,
            threads,
            key,
            saved: None,
            given: VecDeque::new(),
            unwritten: false,
        }
    }

    /// Writes again what a write that was cut short, or that failed, left
    /// out.
    pub(crate) async fn finish(&mut self) {
        self.write_given().await;
        if let Some(saved) = self.saved.as_ref().filter(|_| self.unwritten) {
            self.unwritten = !wrote(write(&self.client, &self.key, saved).await);
        }
    }

    /// Every stored draft; `None` when the store could not be read. Those
    /// of the rooms the account has left are taken away: no composer shows
    /// them, so nobody could delete them.
    pub(crate) async fn load(&mut self) -> Option<Drafts> {
        self.read().await;
        if let Some(saved) = &mut self.saved {
            let before = saved.len();
            saved.retain(|room, _| {
                let state = self.client.get_room(room).map(|room| room.state());
                !matches!(state, Some(RoomState::Left | RoomState::Banned))
            });
            if saved.len() < before {
                let _written = wrote(write(&self.client, &self.key, saved).await);
            }
        }
        let saved = self.saved.as_ref();
        log_events::ended!(
            saved.is_some(), debug | warn,
            name: log_events::ACCOUNT_DRAFTS_READ,
            read = saved.is_some()
        );
        let mut drafts = Vec::new();
        for (room, held) in saved? {
            let key = self.keys.room(room);
            let place = |thread| DraftPlace { room: key, thread };
            if let Some(draft) = &held.draft {
                drafts.push((place(None), self.given(draft)));
            }
            for (root, draft) in &held.threads {
                let thread = self.threads.key(room, root);
                drafts.push((place(Some(thread)), self.given(draft)));
            }
        }
        Some(drafts)
    }

    /// Takes `draft` to be stored for `place`, or none to take away what is
    /// stored for it; [`Self::write_given`] writes it. `whole` says whether that is all the UI gave.
    /// `done` is answered whether the store took it whole. A place the
    /// account does not know stores nothing.
    pub(crate) fn give(
        &mut self,
        place: DraftPlace,
        draft: Option<GivenDraft>,
        whole: bool,
        done: oneshot::Sender<bool>,
    ) {
        let Some((room, root)) = self.named(place) else {
            let _gone = done.send(false);
            return;
        };
        let draft = draft.map(|draft| self.saved(draft));
        self.given.push_back(Given {
            room,
            root,
            draft,
            whole,
            done,
        });
    }

    /// Writes and answers what was given, one after another. It may be
    /// dropped at any point: the next call goes on with the draft that was
    /// being written.
    pub(crate) async fn write_given(&mut self) {
        while !self.given.is_empty() {
            self.read().await;
            // A store that cannot be read is not written over: it may hold
            // the drafts of other rooms.
            let written = match (&mut self.saved, self.given.front()) {
                (Some(saved), Some(given)) => {
                    put(saved, given);
                    let written = write(&self.client, &self.key, saved).await;
                    self.unwritten = written.is_err();
                    written
                }
                _ => Err("not_read"),
            };
            let written = wrote(written);
            if let Some(given) = self.given.pop_front() {
                let _gone = given.done.send(written && given.whole);
            }
        }
    }

    /// The room and the thread's root of a place.
    fn named(&self, place: DraftPlace) -> Option<(OwnedRoomId, Option<OwnedEventId>)> {
        let room = self.keys.room_id(place.room)?;
        match place.thread {
            None => Some((room, None)),
            Some(thread) => {
                let (of, root) = self.threads.root(thread)?;
                (of == room).then_some((room, Some(root)))
            }
        }
    }

    /// Reads the store, unless it was read before.
    async fn read(&mut self) {
        if self.saved.is_some() {
            return;
        }
        // Drafts that do not open or are not drafts are as good as none.
        match self.client.state_store().get_custom_value(DRAFTS_KEY).await {
            Ok(held) => {
                let drafts = held
                    .and_then(|sealed| open(self.key.as_bytes(), Purpose::Drafts, &sealed).ok())
                    .and_then(|json| serde_json::from_slice(&json).ok());
                self.saved = Some(drafts.unwrap_or_default());
            }
            Err(error) => fault::failed("read_drafts", &error),
        }
    }

    /// A draft as the store holds it.
    fn saved(&self, draft: GivenDraft) -> Saved {
        let GivenDraft {
            text,
            answers,
            notify,
        } = draft;
        let mentions = text.mentions.into_iter().filter_map(|mention| {
            let to = match mention.to {
                MentionTo::User(key) => SavedTo::User(self.keys.user_id(key)?),
                MentionTo::Room(key) => SavedTo::Room(self.keys.room_id(key)?),
                MentionTo::Everyone => SavedTo::Everyone,
                MentionTo::Link(href) => SavedTo::Link(href),
                // No composer holds one: a command makes it as it is sent.
                MentionTo::Nobody => return None,
                MentionTo::Emoji(uri) => SavedTo::Emoji(uri),
            };
            Some(SavedMention {
                start: mention.range.start,
                end: mention.range.end,
                to,
            })
        });
        Saved {
            mentions: mentions.collect(),
            text: text.text,
            silent: answers.is_some() && !notify,
            answers,
        }
    }

    /// A stored draft as the UI has it.
    fn given(&self, saved: &Saved) -> Draft {
        let mentions = saved.mentions.iter().map(|mention| DraftMention {
            range: mention.start..mention.end,
            to: match &mention.to {
                SavedTo::User(user) => MentionTo::User(self.keys.user(user)),
                SavedTo::Room(room) => MentionTo::Room(self.keys.room(room)),
                SavedTo::Everyone => MentionTo::Everyone,
                SavedTo::Link(href) => MentionTo::Link(href.clone()),
                SavedTo::Emoji(uri) => MentionTo::Emoji(uri.clone()),
            },
        });
        Draft {
            text: DraftText {
                mentions: mentions.collect(),
                text: saved.text.clone(),
                ..DraftText::default()
            },
            answers: saved
                .answers
                .clone()
                .map(|e| Answers::Stored(StoredReply(e))),
            notify: !saved.silent,
        }
    }
}

impl StoredReply {
    /// The message whose event ID is `event`, for a view test's account,
    /// which has no store to read one from.
    #[must_use]
    pub fn of(event: &str) -> Option<Self> {
        event.try_into().ok().map(Self)
    }

    /// The message.
    pub(crate) fn event(&self) -> &EventId {
        &self.0
    }
}

/// Puts a given draft in its place of `saved`, or takes away what is there.
/// Doing it twice changes nothing.
fn put(saved: &mut SavedDrafts, given: &Given) {
    let held = saved.entry(given.room.clone()).or_default();
    match (&given.root, &given.draft) {
        (None, draft) => held.draft.clone_from(draft),
        (Some(root), Some(draft)) => {
            held.threads.insert(root.clone(), draft.clone());
        }
        (Some(root), None) => {
            held.threads.remove(root);
        }
    }
    if held.draft.is_none() && held.threads.is_empty() {
        saved.remove(&given.room);
    }
}

/// Seals `saved` and writes it; false when the store did not take it. With
/// no draft left the value is taken away.
///
/// # Errors
///
/// With the log's word for what kept the drafts from the store.
async fn write(client: &Client, key: &StoreKey, saved: &SavedDrafts) -> Result<(), &'static str> {
    let store = client.state_store();
    if saved.is_empty() {
        let removed = store.remove_custom_value(DRAFTS_KEY).await;
        return removed.map(|_value| ()).map_err(|_store| "store");
    }
    let json = serde_json::to_vec(saved).map_err(|_json| "json")?;
    let sealed = seal(key.as_bytes(), Purpose::Drafts, &json).map_err(|e| Fault::of(&e).why)?;
    let stored = store.set_custom_value(DRAFTS_KEY, sealed).await;
    stored.map(|_value| ()).map_err(|_store| "store")
}

/// Logs how a write of the drafts ended, and whether it went well.
fn wrote(ended: Result<(), &'static str>) -> bool {
    let (written, why) = (ended.is_ok(), ended.err());
    log_events::ended!(
        written, debug | warn,
        name: log_events::ACCOUNT_DRAFTS_WRITTEN,
        written, why
    );
    written
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::task::Poll;

    use matrix_sdk::ruma::{owned_event_id, owned_room_id, room_id, user_id};
    use matrix_sdk::test_utils::mocks::MatrixMockServer;
    use matrix_sdk_test::LeftRoomBuilder;

    use tokio::sync::oneshot;

    use super::{
        Answers, DRAFTS_KEY, Draft, DraftPlace, DraftStore, GivenDraft, Saved, StoredReply,
    };
    use crate::account::mentions::{DraftMention, DraftText, MentionTo};
    use crate::account::rows::Keys;
    use crate::account::threads::ThreadKeys;
    use crate::storage::{AcctId, FileStore, StoreKey};

    /// A draft of `text`, which answers nothing.
    fn given(text: impl Into<DraftText>) -> GivenDraft {
        GivenDraft {
            text: text.into(),
            answers: None,
            notify: true,
        }
    }

    impl DraftStore {
        /// Gives one draft and writes it; whether the store took it.
        async fn store(&mut self, place: DraftPlace, draft: Option<GivenDraft>) -> bool {
            let (done, written) = oneshot::channel();
            self.give(place, draft, true, done);
            self.write_given().await;
            written.await == Ok(true)
        }
    }

    /// Drafts come back in a new process, which has other keys for the same
    /// rooms and people; what the store holds is sealed; and an emptied one
    /// is gone.
    #[tokio::test]
    async fn drafts_outlive_the_process() {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        let dir = std::env::temp_dir().join(format!("kyubi-drafts-{}", AcctId::new_random()));
        let secrets = FileStore::new(&dir).expect("a fixture store");
        let key = Arc::new(StoreKey::create(&secrets, AcctId::new_random()).expect("a key"));
        let start = || {
            let (keys, threads) = (Keys::default(), ThreadKeys::default());
            let store = DraftStore::new(
                client.clone(),
                keys.clone(),
                threads.clone(),
                Arc::clone(&key),
            );
            (keys, threads, store)
        };
        let room = &owned_room_id!("!room:hs.test");
        let root = &owned_event_id!("$root:hs.test");
        let carol = user_id!("@carol:hs.test");
        let answered = owned_event_id!("$answered:hs.test");
        let mention = |to, range| DraftMention { range, to };

        let (keys, threads, mut store) = start();
        assert_eq!(store.load().await, Some(Vec::new()));
        let whole = DraftPlace {
            room: keys.room(room),
            thread: None,
        };
        let thread = DraftPlace {
            room: keys.room(room),
            thread: Some(threads.key(room, root)),
        };
        let written = DraftText {
            text: "hi @Carol, see #Tea and @room :wave:".to_owned(),
            mentions: vec![
                mention(MentionTo::User(keys.user(carol)), 3..9),
                mention(MentionTo::Room(keys.room(room)), 15..19),
                mention(MentionTo::Everyone, 24..29),
                mention(MentionTo::Emoji("mxc://hs.test/wave".to_owned()), 30..36),
            ],
            ..DraftText::default()
        };
        let silent = GivenDraft {
            answers: Some(answered.clone()),
            notify: false,
            ..given(written.clone())
        };
        store.store(whole, Some(silent)).await;
        store.store(thread, Some(given("secret"))).await;

        let held = client
            .state_store()
            .get_custom_value(DRAFTS_KEY)
            .await
            .expect("the store reads")
            .expect("the drafts were written");
        let held = String::from_utf8_lossy(&held);
        assert!(!held.contains("secret") && !held.contains("hs.test"));

        let (keys, threads, mut store) = start();
        // Other keys than before.
        let _taken = keys.user(user_id!("@dave:hs.test"));
        let drafts = store.load().await.expect("the store reads");
        let whole = DraftPlace {
            room: keys.room(room),
            thread: None,
        };
        let thread = DraftPlace {
            room: keys.room(room),
            thread: Some(threads.key(room, root)),
        };
        let mut back = written;
        back.mentions[0].to = MentionTo::User(keys.user(carol));
        back.mentions[1].to = MentionTo::Room(keys.room(room));
        assert_eq!(
            drafts,
            [
                (
                    whole,
                    Draft {
                        text: back,
                        answers: Some(Answers::Stored(StoredReply(answered))),
                        notify: false,
                    }
                ),
                (
                    thread,
                    Draft {
                        text: "secret".into(),
                        ..Draft::default()
                    }
                ),
            ]
        );

        store.store(whole, None).await;
        let (_, _, mut store) = start();
        assert_eq!(store.load().await.map(|drafts| drafts.len()), Some(1));
        store.store(thread, None).await;
        // The old process's keys name nothing here, so nothing is written.
        let (_, _, mut store) = start();
        assert_eq!(store.load().await.map(|drafts| drafts.len()), Some(1));
        let _removed = std::fs::remove_dir_all(dir);
    }

    /// The draft of a room the account has left goes at the next start; one
    /// of a room the store does not know stays.
    #[tokio::test]
    async fn the_draft_of_a_left_room_goes() {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        let dir = std::env::temp_dir().join(format!("kyubi-drafts-{}", AcctId::new_random()));
        let secrets = FileStore::new(&dir).expect("a fixture store");
        let key = Arc::new(StoreKey::create(&secrets, AcctId::new_random()).expect("a key"));
        let keys = Keys::default();
        let start = || {
            let threads = ThreadKeys::default();
            DraftStore::new(client.clone(), keys.clone(), threads, Arc::clone(&key))
        };
        let (left, other) = (room_id!("!left:hs.test"), room_id!("!other:hs.test"));
        let mut store = start();
        for room in [left, other] {
            let place = DraftPlace {
                room: keys.room(room),
                thread: None,
            };
            assert!(store.store(place, Some(given("text"))).await);
        }
        server.sync_room(&client, LeftRoomBuilder::new(left)).await;
        for _start in 0..2 {
            let drafts = start().load().await.expect("the store reads");
            let rooms: Vec<_> = drafts.iter().map(|(place, _)| place.room).collect();
            assert_eq!(rooms, [keys.room(other)]);
        }
        let _removed = std::fs::remove_dir_all(dir);
    }

    /// A draft that is stored under another key than the account's is none,
    /// and what is written next replaces it.
    #[tokio::test]
    async fn drafts_that_do_not_open_are_none() {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        client
            .state_store()
            .set_custom_value(DRAFTS_KEY, b"KYS1 not sealed".to_vec())
            .await
            .expect("the store writes");
        let dir = std::env::temp_dir().join(format!("kyubi-drafts-{}", AcctId::new_random()));
        let secrets = FileStore::new(&dir).expect("a fixture store");
        let key = Arc::new(StoreKey::create(&secrets, AcctId::new_random()).expect("a key"));
        let keys = Keys::default();
        let threads = ThreadKeys::default();
        let mut store = DraftStore::new(client.clone(), keys.clone(), threads, key);
        assert_eq!(store.load().await, Some(Vec::new()));
        let place = DraftPlace {
            room: keys.room(room_id!("!room:hs.test")),
            thread: None,
        };
        store.store(place, Some(given("again"))).await;
        assert_eq!(store.load().await.map(|drafts| drafts.len()), Some(1));

        // A write that failed is made again, and only that.
        let held = async || {
            let store = client.state_store();
            store.get_custom_value(DRAFTS_KEY).await.expect("it reads")
        };
        let _gone = client.state_store().remove_custom_value(DRAFTS_KEY).await;
        store.finish().await;
        assert!(held().await.is_none());
        store.unwritten = true;
        store.finish().await;
        assert!(held().await.is_some());
        let _removed = std::fs::remove_dir_all(dir);
    }

    /// A stop may come at any point of a write, the first reading of the
    /// store included: what was given is written and answered all the same,
    /// in its order (B490).
    #[tokio::test]
    async fn a_draft_cut_short_is_written_at_the_end() {
        let server = MatrixMockServer::new().await;
        let dir = std::env::temp_dir().join(format!("kyubi-drafts-{}", AcctId::new_random()));
        let secrets = FileStore::new(&dir).expect("a fixture store");
        let key = Arc::new(StoreKey::create(&secrets, AcctId::new_random()).expect("a key"));
        let mut cut = 0_usize;
        // Polls the write `cut` times and drops it, until it ends first.
        loop {
            let client = server.client_builder().build().await;
            let keys = Keys::default();
            let start = || {
                let threads = ThreadKeys::default();
                DraftStore::new(client.clone(), keys.clone(), threads, Arc::clone(&key))
            };
            let place = DraftPlace {
                room: keys.room(room_id!("!room:hs.test")),
                thread: None,
            };
            let mut store = start();
            let answers = ["half a", "half a tho"].map(|text| {
                let (done, written) = oneshot::channel();
                store.give(place, Some(given(text)), true, done);
                written
            });
            let ended = {
                let mut write = Box::pin(store.write_given());
                let mut polls = 0;
                std::future::poll_fn(|cx| {
                    if polls == cut {
                        return Poll::Ready(false);
                    }
                    polls += 1;
                    let state = write.as_mut().poll(cx);
                    if state.is_pending() {
                        cx.waker().wake_by_ref();
                    }
                    state.map(|()| true)
                })
                .await
            };
            store.finish().await;
            for mut written in answers {
                assert_eq!(written.try_recv(), Ok(true), "cut after {cut} polls");
            }
            let drafts = start().load().await.expect("the store reads");
            let texts: Vec<_> = drafts.iter().map(|(_, d)| d.text.text.as_str()).collect();
            assert_eq!(texts, ["half a tho"], "cut after {cut} polls");
            if ended {
                break;
            }
            cut += 1;
        }
        let _removed = std::fs::remove_dir_all(dir);
    }

    /// A reply stored before there was a bell notifies whom it answers, as it
    /// did then (D695), and one whose bell is on is stored as it was then.
    #[test]
    fn a_reply_stored_before_the_bell_notifies() {
        let before = r#"{"x":"hi","a":"$answered:hs.test"}"#;
        let saved: Saved = serde_json::from_str(before).expect("a stored draft");
        assert!(!saved.silent);
        let again = serde_json::to_string(&saved).expect("JSON");
        assert_eq!(again, before);
        let silent = Saved {
            silent: true,
            ..saved
        };
        let stored = serde_json::to_string(&silent).expect("JSON");
        assert_eq!(serde_json::from_str::<Saved>(&stored).ok(), Some(silent));
    }

    /// What people wrote and whom they answer is not printed.
    #[test]
    fn a_draft_prints_no_content() {
        let draft = Draft {
            text: "secret".into(),
            answers: Some(Answers::Stored(StoredReply(owned_event_id!(
                "$answered:hs.test"
            )))),
            notify: true,
        };
        let printed = format!("{draft:?}");
        assert!(!printed.contains("secret") && !printed.contains("hs.test"));
    }
}
