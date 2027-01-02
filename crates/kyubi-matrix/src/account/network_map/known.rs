// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The members of an account's rooms, kept while the network map is open
//! ([D1282](../../../../../docs/architecture.md#decision-records)).
//!
//! An account of some hundred rooms knows of some hundred thousand
//! memberships. Reading them from the store, unsealing and parsing each, takes
//! seconds of a processor, and the map reads again whenever a room changes. So
//! a room is read once, and after that only the people whose membership
//! changed. Everything here goes when the map closes.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use matrix_sdk::event_handler::EventHandlerDropGuard;
use matrix_sdk::ruma::events::room::member::{MembershipState, SyncRoomMemberEvent};
use matrix_sdk::ruma::{OwnedRoomId, OwnedUserId, RoomId, UserId};
use matrix_sdk::{Client, Room, RoomMemberships};
use matrix_sdk_base::RoomMembersUpdate;
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::TryRecvError;

use super::NetworkPersonInfo;
use crate::account::avatars;
use crate::account::notify::ProfileIds;

/// More changed members than this, and the room is read whole again.
const ONE_BY_ONE: usize = 64;

/// Who changed in which room since the last reading.
type Heard = Arc<Mutex<HashMap<OwnedRoomId, HashSet<OwnedUserId>>>>;

/// What is known of an account's rooms' members while its map is open.
/// `Debug` prints counts only.
#[derive(Default)]
pub struct Known {
    heard: Heard,
    /// Hears of changed members for as long as this is kept.
    listens: Option<EventHandlerDropGuard>,
    rooms: HashMap<OwnedRoomId, KnownRoom>,
    people: HashMap<u64, KnownPerson>,
}

struct KnownRoom {
    /// The SDK's own word on the members: that it fetched all of them, or,
    /// under `/v3/sync` alone, which of them changed.
    updates: broadcast::Receiver<RoomMembersUpdate>,
    /// The joined ones by their profile-wide number, in order.
    joined: Vec<u64>,
}

struct KnownPerson {
    name: Arc<str>,
    /// Whether `name` is one they chose, and not made of their user ID.
    chosen: bool,
    colour_seed: u64,
}

impl fmt::Debug for Known {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Known")
            .field("rooms", &self.rooms.len())
            .field("people", &self.people.len())
            .finish_non_exhaustive()
    }
}

/// What has to be read of a room.
#[derive(Debug, PartialEq, Eq)]
enum Stale {
    /// Everybody.
    All,
    /// These alone.
    Some(HashSet<OwnedUserId>),
}

impl KnownRoom {
    /// What the SDK said since the last reading, added to what was `heard`.
    fn stale(&mut self, mut heard: HashSet<OwnedUserId>) -> Stale {
        loop {
            match self.updates.try_recv() {
                Ok(RoomMembersUpdate::Partial(users)) => heard.extend(users),
                Ok(RoomMembersUpdate::FullReload)
                | Err(TryRecvError::Lagged(_) | TryRecvError::Closed) => return Stale::All,
                Err(TryRecvError::Empty) => break,
            }
        }
        if heard.len() > ONE_BY_ONE {
            Stale::All
        } else {
            Stale::Some(heard)
        }
    }
}

impl Known {
    /// Begins to hear of changes, before anything is read, so that none falls
    /// between the two.
    pub(super) fn listen(&mut self, client: &Client) {
        if self.listens.is_some() {
            return;
        }
        let heard = Arc::clone(&self.heard);
        let handler = client.add_event_handler(move |event: SyncRoomMemberEvent, room: Room| {
            let heard = Arc::clone(&heard);
            async move {
                heard
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .entry(room.room_id().to_owned())
                    .or_default()
                    .insert(event.state_key().clone());
            }
        });
        self.listens = Some(client.event_handler_drop_guard(handler));
    }

    /// Forgets the rooms that are not among `joined`.
    pub(super) fn keep_only(&mut self, joined: &[Room]) {
        let joined: HashSet<&RoomId> = joined.iter().map(|room| room.room_id()).collect();
        self.rooms.retain(|room, _| joined.contains(&**room));
        self.heard
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|room, _| joined.contains(&**room));
    }

    /// The joined members of `room` that this device knows of, as their
    /// profile-wide numbers in order. Reads what is not known yet, and asks no
    /// server.
    pub(super) async fn joined(
        &mut self,
        client: &Client,
        room: &Room,
        ids: &ProfileIds,
    ) -> &[u64] {
        let heard = self
            .heard
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(room.room_id())
            .unwrap_or_default();
        let stale = match self.rooms.get_mut(room.room_id()) {
            Some(known) => known.stale(heard),
            None => Stale::All,
        };
        match stale {
            Stale::Some(changed) => {
                for user in changed {
                    self.read_one(room, &user, ids).await;
                }
            }
            Stale::All => self.read_all(client, room, ids).await,
        }
        self.rooms
            .get(room.room_id())
            .map_or(&[], |known| known.joined.as_slice())
    }

    async fn read_all(&mut self, client: &Client, room: &Room, ids: &ProfileIds) {
        // From here on, so that a change during the reading is heard of.
        let updates = room.room_member_updates_sender.subscribe();
        // What can't be read is tried again the next time.
        let Some(members) = joined_members(client, room).await else {
            self.rooms.remove(room.room_id());
            return;
        };
        let again = self.rooms.contains_key(room.room_id());
        let mut joined = Vec::with_capacity(members.len());
        for (user, name) in members {
            joined.push(self.meet(&user, name.as_deref(), again, ids));
        }
        joined.sort_unstable();
        joined.dedup();
        self.rooms
            .insert(room.room_id().to_owned(), KnownRoom { updates, joined });
    }

    async fn read_one(&mut self, room: &Room, user: &UserId, ids: &ProfileIds) {
        let Ok(member) = room.get_member_no_sync(user).await else {
            // Everybody is read again, rather than one missed.
            self.rooms.remove(room.room_id());
            return;
        };
        let member = member.filter(|member| *member.membership() == MembershipState::Join);
        let id = match &member {
            Some(member) => self.meet(user, member.display_name(), true, ids),
            None => ids.user(user),
        };
        let Some(known) = self.rooms.get_mut(room.room_id()) else {
            return;
        };
        match (known.joined.binary_search(&id), member.is_some()) {
            (Err(at), true) => known.joined.insert(at, id),
            (Ok(at), false) => {
                known.joined.remove(at);
            }
            (Ok(_), true) | (Err(_), false) => {}
        }
    }

    /// The number of `user`, who goes by `name` in one of the rooms. People
    /// can have a name for each room. The map shows the one that was met
    /// first, and a `newer` one in its place.
    pub(super) fn meet(
        &mut self,
        user: &UserId,
        name: Option<&str>,
        newer: bool,
        ids: &ProfileIds,
    ) -> u64 {
        let id = ids.user(user);
        let name = name.map(str::trim).filter(|text| !text.is_empty());
        let person = self.people.entry(id).or_insert_with(|| KnownPerson {
            // Never the whole user ID, which names a server.
            name: Arc::from(name.unwrap_or_else(|| user.localpart())),
            chosen: name.is_some(),
            colour_seed: avatars::seed(user.as_str()),
        });
        if let Some(name) = name
            && (newer || !person.chosen)
            && *person.name != *name
        {
            person.name = Arc::from(name);
            person.chosen = true;
        }
        id
    }

    /// Everybody in `wanted`, in order of their numbers.
    pub(super) fn people(&self, wanted: impl Iterator<Item = u64>) -> Vec<NetworkPersonInfo> {
        let mut wanted: Vec<u64> = wanted.collect();
        wanted.sort_unstable();
        wanted.dedup();
        wanted
            .into_iter()
            .filter_map(|shared_id| {
                let person = self.people.get(&shared_id)?;
                Some(NetworkPersonInfo {
                    shared_id,
                    name: Arc::clone(&person.name),
                    colour_seed: person.colour_seed,
                })
            })
            .collect()
    }
}

/// The joined members of `room` in the local store, with the names they chose.
async fn joined_members(
    client: &Client,
    room: &Room,
) -> Option<Vec<(OwnedUserId, Option<String>)>> {
    let store = client.state_store();
    let users = store
        .get_user_ids(room.room_id(), RoomMemberships::JOIN)
        .await
        .ok()?;
    // The profile alone is enough: it is what each member last said of
    // themselves. The SDK's member holds their event, the room's power levels
    // and who else has their name besides, and takes twice as long to read.
    let mut profiles = store.get_profiles(room.room_id(), &users).await.ok()?;
    if profiles.len() == users.len() {
        let names: Vec<Option<String>> = users
            .iter()
            .map(|user| {
                profiles
                    .remove(&**user)
                    .and_then(|profile| profile.content.displayname.clone())
            })
            .collect();
        return Some(users.into_iter().zip(names).collect());
    }
    let members = room.members_no_sync(RoomMemberships::JOIN).await.ok()?;
    Some(
        members
            .into_iter()
            .map(|member| {
                let name = member.display_name().map(ToOwned::to_owned);
                (member.user_id().to_owned(), name)
            })
            .collect(),
    )
}
