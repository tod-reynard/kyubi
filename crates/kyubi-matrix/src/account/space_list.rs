// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a space browser lists, from its first moment on
//! ([D1440](../../../../docs/architecture.md#decision-records)).
//!
//! A homeserver can take long to answer for a space: it asks the servers of
//! the rooms it isn't in, one after another. So a browser doesn't wait for
//! it. Its [`Listing`] puts together what there is: the rooms that the space's
//! own state names, the account's own rooms among them as its client knows
//! them, the homeserver's last answer as it was kept, and the pages of this
//! browser as they come. Which rooms have a row, where its facts come from,
//! in which order, how many are still waited for and what is kept for the
//! next time are the core's (`kyubi_core::space_list`, CH-1 to CH-7): this
//! file reads, asks the core and converts.
//!
//! Nothing here sends a request. What is kept is a custom value of the
//! account's own state store for each space, sealed under the account's store
//! key ([`Purpose::SpaceList`]) and named by a keyed hash, so one account's
//! answers never reach another's browser.

use std::collections::HashMap;
use std::sync::Arc;

use eyeball_im::{Vector, VectorDiff};
use futures_util::{FutureExt as _, Stream, StreamExt as _};
use kyubi_core::room_list::Membership;
use kyubi_core::space_list::{HeldRoom, ListRow, Source, kept_next, space_rows};
use matrix_sdk::ruma::room::RoomType;
use matrix_sdk::ruma::{OwnedRoomId, OwnedServerName, RoomId};
use matrix_sdk::{Client, Room, RoomState};
use matrix_sdk_ui::spaces::SpaceRoom;
use matrix_sdk_ui::spaces::room_list::{SpaceRoomList, SpaceRoomListPaginationState};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{mpsc, oneshot};

use super::actor::AccountEvent;
use super::encrypted_state::{room_name, room_topic};
use super::rows::{Keys, RoomKey};
use super::space_children::{Named, named_children};
use super::spaces::{
    HierarchyUpdate, JoinRule, Paging, SpaceChild, SpaceRef, Vias, join_rule, membership, paging,
};
use crate::fault::Fault;
use crate::log_events;
use crate::storage::StoreKey;
use crate::storage::sealed::{Purpose, open, seal};

/// How many rooms of a space's answer are kept at most.
const MOST: usize = 500;

/// How many characters of a name or a topic are kept: more than a row shows.
const CHARS: usize = 300;

/// What the key that names spaces in the store is derived for.
const NAMES: &str = "kyubi 2027-01-02 space lists: names of spaces";

/// What a [`Listing`] is made with.
pub(super) struct Parts {
    /// The account's client.
    pub(super) client: Client,
    /// The account's interner.
    pub(super) keys: Keys,
    /// Where the browser's updates go.
    pub(super) events: mpsc::UnboundedSender<AccountEvent>,
    /// The account's store key; without one nothing is kept.
    pub(super) key: Option<Arc<StoreKey>>,
    /// The browser's number.
    pub(super) browser: u64,
    /// The space.
    pub(super) space: OwnedRoomId,
    /// The SDK's list of the homeserver's pages.
    pub(super) list: Arc<SpaceRoomList>,
    /// Where the `via` servers of the rows go.
    pub(super) vias: Vias,
}

/// A page was asked for, and the homeserver answered or didn't.
pub(super) struct Paged {
    /// Whether it gave the page.
    pub(super) ok: bool,
    /// Answered once the UI was told.
    pub(super) told: oneshot::Sender<()>,
}

/// What the homeserver said of a room, as a page gave it and as it is kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Fact {
    room: OwnedRoomId,
    name: String,
    topic: Option<String>,
    members: u64,
    rule: JoinRule,
    is_space: bool,
    suggested: bool,
    via: Vec<OwnedServerName>,
}

impl Fact {
    fn of(room: &SpaceRoom) -> Self {
        Self {
            room: room.room_id.clone(),
            name: room.display_name.clone(),
            topic: room.topic.clone(),
            members: room.num_joined_members,
            rule: join_rule(room.join_rule.as_ref()),
            is_space: matches!(room.room_type, Some(RoomType::Space)),
            suggested: room.suggested,
            via: room.via.clone(),
        }
    }

    /// The fact with texts no longer than what is kept of them.
    fn cut(mut self) -> Self {
        let cut = |text: &mut String| {
            if let Some((at, _)) = text.char_indices().nth(CHARS) {
                text.truncate(at);
            }
        };
        cut(&mut self.name);
        self.topic.as_mut().map(cut);
        self
    }
}

/// One browser's list.
pub(super) struct Listing {
    parts: Parts,
    /// What the space's state names, or `None` where the store has none.
    named: Option<Vec<Named>>,
    /// What the pages of this browser listed, in the order they came.
    paged: Vec<Fact>,
    /// The homeserver's last answer, as it was kept when the browser opened.
    kept: Vec<Fact>,
    /// What the store holds now.
    stored: Vec<Fact>,
    /// Whether the last page was loaded.
    whole: bool,
    /// The rows as the UI has them, and how many more are waited for.
    shown: (Vec<SpaceChild>, usize),
    /// The SDK's rooms, as they were when the listing began to hear of them.
    first: Vector<SpaceRoom>,
    rooms: std::pin::Pin<Box<dyn Stream<Item = Vec<VectorDiff<SpaceRoom>>> + Send>>,
    /// The browser closed.
    gone: bool,
}

impl Listing {
    /// Reads what there is of the space and tells the UI.
    pub(super) async fn open(parts: Parts) -> Self {
        let (first, rooms) = parts.list.subscribe_to_room_updates().await;
        let kept = parts.read().await;
        let mut listing = Self {
            named: None,
            paged: Vec::new(),
            stored: kept.clone(),
            kept,
            whole: false,
            shown: (Vec::new(), 0),
            first,
            rooms: Box::pin(rooms),
            gone: false,
            parts,
        };
        let first = std::mem::take(&mut listing.first);
        listing.take(vec![VectorDiff::Append { values: first }]);
        listing.read_named().await;
        listing.shown = listing.rows();
        listing.tell_rows();
        listing.tell_space();
        listing
    }

    /// Tells the UI of every change until the browser closes.
    pub(super) async fn follow(mut self, mut pages: mpsc::UnboundedReceiver<Paged>) {
        let mut updates = self.parts.client.subscribe_to_all_room_updates();
        let list = Arc::clone(&self.parts.list);
        let mut spaces = std::pin::pin!(list.subscribe_to_space_updates());
        // What came between the first reading and the subscription.
        self.read_named().await;
        self.changed();
        while !self.gone {
            tokio::select! {
                page = pages.recv() => {
                    let Some(Paged { ok, told }) = page else { break };
                    self.page(ok).await;
                    let _asker_left = told.send(());
                }
                Some(diffs) = self.rooms.next() => self.take(diffs),
                update = updates.recv() => match update {
                    Ok(update) => {
                        let mut ids = update
                            .joined
                            .keys()
                            .chain(update.left.keys())
                            .chain(update.invited.keys())
                            .chain(update.knocked.keys());
                        let space = ids.clone().any(|id| *id == self.parts.space);
                        if space || ids.any(|id| self.holds(id)) {
                            if space {
                                self.read_named().await;
                            }
                            self.changed();
                        }
                    }
                    // Updates were lost, so any room may have changed.
                    Err(RecvError::Lagged(_)) => {
                        self.read_named().await;
                        self.changed();
                    }
                    Err(RecvError::Closed) => break,
                },
                Some(_) = spaces.next() => self.tell_space(),
            }
        }
    }

    /// Takes in that a page was asked for.
    async fn page(&mut self, ok: bool) {
        // The rooms of the page are in the stream before the page is told of.
        while let Some(Some(diffs)) = self.rooms.next().now_or_never() {
            self.take(diffs);
        }
        let state = self.parts.list.pagination_state();
        if ok {
            self.whole = matches!(
                state,
                SpaceRoomListPaginationState::Idle { end_reached: true }
            );
            self.changed();
            self.tell_space();
            self.tell(HierarchyUpdate::Paging(paging(&state)));
            self.keep().await;
        } else {
            self.changed();
            self.tell(HierarchyUpdate::Paging(Paging::Failed));
        }
    }

    /// Takes in what pages listed. A room the SDK replaces is one that a sync
    /// named, which is read from the client, and its replacement lacks what
    /// the space says of it; a list that starts over (B1862) takes nothing
    /// away.
    fn take(&mut self, diffs: Vec<VectorDiff<SpaceRoom>>) {
        for diff in diffs {
            match diff {
                VectorDiff::Append { values } | VectorDiff::Reset { values } => {
                    values.iter().for_each(|room| self.add(room));
                }
                VectorDiff::PushFront { value }
                | VectorDiff::PushBack { value }
                | VectorDiff::Insert { value, .. } => self.add(&value),
                _ => {}
            }
        }
    }

    /// Adds what a page said of `room`. A whole list comes again when this task
    /// was behind, as after every page of more than 16 rooms, with the SDK's
    /// replacements in it. They name no server, which no room of a page does,
    /// and take no fact's place (B1861).
    fn add(&mut self, room: &SpaceRoom) {
        let fact = Fact::of(room);
        match self.paged.iter_mut().find(|held| held.room == fact.room) {
            Some(held) if !fact.via.is_empty() => *held = fact,
            Some(_) => {}
            None => self.paged.push(fact),
        }
    }

    async fn read_named(&mut self) {
        self.named = match self.parts.client.get_room(&self.parts.space) {
            Some(space) => named_children(&space).await,
            None => None,
        };
    }

    /// Whether the browser knows of `room`.
    fn holds(&self, room: &RoomId) -> bool {
        self.named.iter().flatten().any(|named| named.room == *room)
            || self.paged.iter().any(|fact| fact.room == *room)
            || self.kept.iter().any(|fact| fact.room == *room)
    }

    /// The rows that the core lists, and how many rooms are waited for. The
    /// `via` servers of the rows go where a join finds them.
    fn rows(&self) -> (Vec<SpaceChild>, usize) {
        let Parts { client, keys, .. } = &self.parts;
        let space = client.get_room(&self.parts.space);
        let space = space.map(|space| super::actor::membership(space.state()));
        let mut known: HashMap<u64, Known<'_>> = HashMap::new();
        // Of a space the account isn't in, its store may have an old state,
        // whose word counts for nothing (CH-2), for the servers to join over
        // either.
        let counts = space == Some(Membership::Joined);
        let named = self.named.as_ref().filter(|_| counts);
        let named: Option<Vec<u64>> = named.map(|named| {
            let of = |named| Known::at(&mut known, &self.parts, Said::Named(named));
            named.iter().map(of).collect()
        });
        let paged: Vec<u64> = (self.paged.iter())
            .map(|fact| Known::at(&mut known, &self.parts, Said::Paged(fact)))
            .collect();
        let kept: Vec<u64> = (self.kept.iter())
            .map(|fact| Known::at(&mut known, &self.parts, Said::Kept(fact)))
            .collect();
        let held: Vec<HeldRoom> = known
            .iter()
            .filter_map(|(room, known)| {
                let held = known.held.as_ref()?;
                // A room that was joined a moment ago has nothing in the store
                // until a sync brings it. What the homeserver said of it is
                // drawn until then.
                let told = known.paged.is_some() || !self.whole && known.kept.is_some();
                if told && held.create_content().is_none() {
                    return None;
                }
                Some(HeldRoom {
                    room: *room,
                    membership: super::actor::membership(held.state()),
                })
            })
            .collect();
        let list = space_rows(named.as_deref(), space, &held, &paged, &kept, self.whole);
        let rows = list
            .rows
            .iter()
            .filter_map(|row| known.get(&row.room)?.child(*row, keys))
            .collect();
        if let Ok(mut vias) = self.parts.vias.lock() {
            *vias = (list.rows.iter())
                .filter_map(|row| Some((RoomKey(row.room), known.get(&row.room)?.via())))
                .collect();
        }
        (rows, list.waiting)
    }

    /// Tells the UI the rows if they are others than it has.
    fn changed(&mut self) {
        let now = self.rows();
        if now != self.shown {
            self.shown = now;
            self.tell_rows();
        }
    }

    fn tell_rows(&mut self) {
        let (rows, waiting) = &self.shown;
        let (waiting, values) = (*waiting, rows.iter().cloned().collect());
        self.tell(HierarchyUpdate::Waiting(waiting));
        self.tell(HierarchyUpdate::Rooms(vec![VectorDiff::Reset { values }]));
    }

    /// Tells the UI what the space is called, as soon as anything says so.
    fn tell_space(&mut self) {
        let Some(space) = self.parts.list.space() else {
            return;
        };
        let held = self.parts.client.get_room(&self.parts.space);
        let named = held
            .filter(|held| held.state() == RoomState::Joined)
            .and_then(|held| room_name(&self.parts.keys, &held));
        self.tell(HierarchyUpdate::Space {
            name: named.unwrap_or(space.display_name),
            topic: space.topic,
            members: space.num_joined_members,
        });
    }

    fn tell(&mut self, update: HierarchyUpdate) {
        let browser = self.parts.browser;
        let sent = self
            .parts
            .events
            .send(AccountEvent::Hierarchy { browser, update });
        self.gone |= sent.is_err();
    }

    /// Keeps what the homeserver said for the next time (CH-6), unless the
    /// account has left the space ([`forget_left`]).
    async fn keep(&mut self) {
        let Some(key) = &self.parts.key else { return };
        let space = self.parts.client.get_room(&self.parts.space);
        if space.is_some_and(|space| left(&space)) {
            return;
        }
        let of = |facts: &[Fact]| -> Vec<u64> {
            let keys = &self.parts.keys;
            facts.iter().map(|fact| keys.room(&fact.room).0).collect()
        };
        let (paged, kept) = (of(&self.paged), of(&self.kept));
        let next: Vec<Fact> = kept_next(&paged, &kept, self.whole, MOST)
            .into_iter()
            .filter_map(|ListRow { room, from }| {
                let (rooms, facts) = match from {
                    Source::Page | Source::Own => (&paged, &self.paged),
                    Source::Kept => (&kept, &self.kept),
                };
                let at = rooms.iter().position(|held| *held == room)?;
                Some(facts.get(at)?.clone().cut())
            })
            .collect();
        if next == self.stored {
            return;
        }
        let (place, purpose) = place(key, &self.parts.space);
        let sealed = serde_json::to_vec(&next)
            .ok()
            .and_then(|json| seal(key.as_bytes(), purpose, &json).ok());
        let why = match sealed {
            Some(sealed) => {
                let store = self.parts.client.state_store();
                let written = store.set_custom_value(&place, sealed).await;
                written.err().map(|error| Fault::of(&error).why)
            }
            None => Some("not_sealed"),
        };
        match why {
            None => self.stored = next,
            Some(why) => tracing::warn!(name: log_events::ACCOUNT_SPACE_LIST_NOT_KEPT, why),
        }
    }
}

impl Parts {
    /// The answer that was kept of the space. One that doesn't open or read is
    /// none: the homeserver is asked anyway.
    async fn read(&self) -> Vec<Fact> {
        let Some(key) = &self.key else {
            return Vec::new();
        };
        let (place, purpose) = place(key, &self.space);
        let stored = self.client.state_store().get_custom_value(&place).await;
        stored
            .ok()
            .flatten()
            .and_then(|bytes| open(key.as_bytes(), purpose, &bytes).ok())
            .and_then(|json| serde_json::from_slice(&json).ok())
            .unwrap_or_default()
    }
}

/// Whether the account was in `space` and isn't any more.
fn left(space: &Room) -> bool {
    matches!(space.state(), RoomState::Left | RoomState::Banned)
}

/// Deletes what is kept of each space the account leaves, from now on, and
/// first of those it left before. Called before the sync starts, so that no
/// answer is missed.
pub(super) fn forget_left(
    client: Client,
    key: Arc<StoreKey>,
) -> impl Future<Output = ()> + Send + 'static {
    let mut updates = client.subscribe_to_all_room_updates();
    async move {
        sweep(&client, &key).await;
        loop {
            match updates.recv().await {
                Ok(update) => {
                    for id in update.left.keys() {
                        forget(&client, &key, id).await;
                    }
                }
                Err(RecvError::Lagged(_)) => sweep(&client, &key).await,
                Err(RecvError::Closed) => return,
            }
        }
    }
}

async fn sweep(client: &Client, key: &StoreKey) {
    for room in client.rooms() {
        if left(&room) {
            forget(client, key, room.room_id()).await;
        }
    }
}

async fn forget(client: &Client, key: &StoreKey, space: &RoomId) {
    let (place, _) = place(key, space);
    let store = client.state_store();
    // Most of what was left is no space, and a removal writes.
    if matches!(store.get_custom_value(&place).await, Ok(None)) {
        return;
    }
    if let Err(error) = store.remove_custom_value(&place).await {
        let why = Fault::of(&error).why;
        tracing::warn!(name: log_events::ACCOUNT_SPACE_LIST_NOT_KEPT, why);
    }
}

/// Where the answer for `space` is stored, and what it is sealed for: by a
/// hash that nobody without the account's store key can aim at.
fn place(key: &StoreKey, space: &RoomId) -> (Vec<u8>, Purpose) {
    let names = blake3::derive_key(NAMES, key.as_bytes());
    let name = blake3::keyed_hash(&names, space.as_bytes());
    let place = format!("spaces.list.v1.{name}");
    (place.into_bytes(), Purpose::SpaceList(*name.as_bytes()))
}

/// Who says something of a room.
#[derive(Clone, Copy)]
enum Said<'a> {
    Named(&'a Named),
    Paged(&'a Fact),
    Kept(&'a Fact),
}

/// Everything there is of one room.
struct Known<'a> {
    held: Option<Room>,
    named: Option<&'a Named>,
    paged: Option<&'a Fact>,
    kept: Option<&'a Fact>,
}

impl<'a> Known<'a> {
    /// Adds what is said of a room, and gives the room's key.
    fn at(known: &mut HashMap<u64, Self>, parts: &Parts, said: Said<'a>) -> u64 {
        let id = match said {
            Said::Named(named) => &named.room,
            Said::Paged(fact) | Said::Kept(fact) => &fact.room,
        };
        let key = parts.keys.room(id).0;
        let entry = known.entry(key).or_insert_with(|| Self {
            held: parts.client.get_room(id),
            named: None,
            paged: None,
            kept: None,
        });
        match said {
            Said::Named(named) => entry.named = Some(named),
            Said::Paged(fact) => entry.paged = Some(fact),
            Said::Kept(fact) => entry.kept = Some(fact),
        }
        key
    }

    /// The row the core asks for.
    fn child(&self, row: ListRow, keys: &Keys) -> Option<SpaceChild> {
        let held = self.held.as_ref();
        let state = membership(held.map(|room| room.state()));
        let (id, name, topic, members, rule, is_space) = match row.from {
            Source::Own => {
                let room = held?;
                (
                    room.room_id(),
                    room_name(keys, room).unwrap_or_default(),
                    room_topic(keys, room),
                    room.joined_members_count(),
                    join_rule(room.join_rule().map(Into::into).as_ref()),
                    room.is_space(),
                )
            }
            Source::Page | Source::Kept => {
                let fact = match row.from {
                    Source::Page => self.paged?,
                    _ => self.kept?,
                };
                let Fact {
                    room, name, topic, ..
                } = fact;
                (
                    &**room,
                    name.clone(),
                    topic.clone(),
                    fact.members,
                    fact.rule,
                    fact.is_space,
                )
            }
        };
        let said = [self.paged, self.kept].into_iter().flatten().next();
        let suggested = match self.named {
            Some(named) => named.suggested,
            None => said.is_some_and(|fact| fact.suggested),
        };
        Some(SpaceChild {
            room: RoomKey(row.room),
            handle: SpaceRef::to(id),
            face: keys.room_face(id, None),
            name,
            topic,
            members,
            join_rule: rule,
            is_space,
            membership: state,
            suggested,
        })
    }

    /// The servers to join the room over: what the space's state says, or
    /// else the homeserver.
    fn via(&self) -> Vec<OwnedServerName> {
        let said = [self.named.map(|n| &n.via)]
            .into_iter()
            .chain([self.paged, self.kept].map(|fact| fact.map(|f| &f.via)));
        said.flatten()
            .find(|via| !via.is_empty())
            .cloned()
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use matrix_sdk::ruma::room_id;
    use matrix_sdk::test_utils::mocks::MatrixMockServer;
    use matrix_sdk_test::{JoinedRoomBuilder, LeftRoomBuilder};

    use super::{Arc, Client, RoomId, StoreKey, forget_left, place};
    use crate::storage::{AcctId, FileStore};

    async fn kept(client: &Client, key: &StoreKey, space: &RoomId) -> bool {
        let (place, _) = place(key, space);
        let store = client.state_store();
        let value = store.get_custom_value(&place).await;
        value.expect("the store reads").is_some()
    }

    /// What was kept of a space goes when the account leaves it, and at the
    /// next start if it was left while nobody looked. That of another stays.
    #[tokio::test]
    async fn what_is_kept_goes_with_the_space() {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        let dir = std::env::temp_dir().join(format!("kyubi-spaces-{}", AcctId::new_random()));
        let secrets = FileStore::new(&dir).expect("a fixture store");
        let key = StoreKey::create(&secrets, AcctId::new_random()).expect("a store key");
        let key = Arc::new(key);
        let [before, now, stays] = [
            room_id!("!before:a.example"),
            room_id!("!now:a.example"),
            room_id!("!stays:a.example"),
        ];
        server.sync_joined_room(&client, now).await;
        server.sync_joined_room(&client, stays).await;
        server
            .sync_room(&client, LeftRoomBuilder::new(before))
            .await;
        for space in [before, now, stays] {
            let (place, _) = place(&key, space);
            let written = client.state_store().set_custom_value(&place, vec![1]).await;
            written.expect("the store writes");
        }
        let task = tokio::spawn(forget_left(client.clone(), Arc::clone(&key)));
        let gone = async |space| {
            while kept(&client, &key, space).await {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        let limit = Duration::from_secs(10);
        let swept = tokio::time::timeout(limit, gone(before)).await;
        swept.expect("swept at the start");
        assert!(kept(&client, &key, now).await);
        server.sync_room(&client, LeftRoomBuilder::new(now)).await;
        let left = tokio::time::timeout(limit, gone(now)).await;
        left.expect("gone with the space");
        server.sync_room(&client, JoinedRoomBuilder::new(now)).await;
        assert!(kept(&client, &key, stays).await);
        task.abort();
        let _gone = std::fs::remove_dir_all(dir);
    }
}
