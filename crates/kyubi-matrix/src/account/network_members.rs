// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Fetching rooms' member lists for the network map, and which of them were
//! fetched before
//! ([D1071, D1270, D1271](../../../../docs/architecture.md#decision-records)).
//!
//! The user asks for it on the map. It is a task: the rooms go one after
//! another, each request in the account's turn among its bulk work and held
//! to the user's pause and cancel (`super::steer`, D681), and it goes on
//! whether the map is open or not. Which rooms, in which order and through
//! which account is the caller's (`kyubi_core::member_lists`), and so is
//! when each account's turn comes (`kyubi_core::timing`).
//!
//! A room whose list can't be had does not keep the next from its own. A big
//! room's list can take the homeserver more than half a minute
//! (<https://github.com/element-hq/synapse/issues/16872>, which the SDK's
//! own limits are made for), so one that is late says nothing of the others.
//!
//! matrix-sdk takes its mark of a whole list back whenever a sync left
//! something out, so [`FetchedLists`] keeps the rooms whose list was whole
//! once, sealed in the account's store.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use matrix_sdk::ruma::OwnedRoomId;
use matrix_sdk::ruma::api::error::ErrorKind;
use matrix_sdk::{Client, HttpError, Room, RoomState};
use tokio::sync::{Mutex, mpsc, oneshot};

use super::moderation::{Failure, Sent, Tries, room_of};
use super::rows::{Keys, RoomKey};
use super::steer::Stop;
use crate::fault;
use crate::storage::StoreKey;
use crate::storage::sealed::{Purpose, open, seal};

/// The pause between two rooms' requests.
const PAUSE: Duration = Duration::from_millis(250);

/// How long one room's list may take, with the SDK's own tries again: it
/// waits a minute for each answer.
const LONGEST: Duration = Duration::from_secs(90);

/// After how many rooms in a row without an answer the others are not asked
/// for: then it is not the rooms.
const SILENT: usize = 2;

/// Where the store keeps the rooms whose list was fetched.
const LISTS_KEY: &[u8] = b"kyubi.member_lists";

/// Fetch the member lists of rooms, in this order.
#[derive(Debug)]
pub struct FetchMembers {
    /// The rooms.
    pub rooms: Vec<RoomKey>,
    /// Told when the account's turn has come; `None` starts at once. A
    /// sender that is dropped untold calls the run off.
    pub turn: Option<oneshot::Receiver<()>>,
    /// Pauses or ends the run, whose steps the rooms are.
    pub stop: Stop,
    /// Told of each room, in order.
    pub done: mpsc::UnboundedSender<Fetched>,
}

/// What became of one room of a [`FetchMembers`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fetched {
    /// The room.
    pub room: RoomKey,
    /// Whether the account holds its whole list now.
    pub list: Result<(), NotFetched>,
}

/// Why a room's list was not fetched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotFetched {
    /// The homeserver refused, or its answer could not be used.
    Failed,
    /// The homeserver gave no answer in time.
    NoAnswer,
    /// The homeserver could not be reached.
    Unreached,
    /// The account is not in the room any more.
    Left,
    /// The run was cancelled or called off before.
    Stopped,
}

/// Fetches the lists, one after another, until the run is ended or the
/// homeserver can't be reached. Each room is answered for.
pub async fn fetch(client: &Client, keys: &Keys, lists: &FetchedLists, command: FetchMembers) {
    let FetchMembers {
        rooms,
        turn,
        mut stop,
        done,
    } = command;
    let begins = match turn {
        Some(turn) => tokio::select! {
            biased;
            () = stop.ended() => false,
            come = turn => come.is_ok(),
        },
        None => true,
    };
    let mut ended = (!begins).then_some(NotFetched::Stopped);
    let mut rests = false;
    let mut silent = 0;
    for (at, key) in rooms.into_iter().enumerate() {
        if rests && ended.is_none() {
            tokio::select! {
                () = stop.ended() => ended = Some(NotFetched::Stopped),
                () = tokio::time::sleep(PAUSE) => {}
            }
        }
        let list = match ended {
            Some(why) => Err(why),
            None => {
                let one = fetch_one(client, keys, key, &mut Tries::new(&stop, vec![at])).await;
                rests = matches!(one, One::Got | One::Not(_) | One::SignedOut);
                silent = match one {
                    One::Not(NotFetched::NoAnswer) => silent + 1,
                    One::Got => 0,
                    _ => silent,
                };
                match one {
                    One::Held => Ok(()),
                    One::Got => {
                        lists.note(client, keys, key).await;
                        Ok(())
                    }
                    One::Gone => Err(NotFetched::Left),
                    One::Not(why) => {
                        let over = match why {
                            NotFetched::Stopped | NotFetched::Unreached => true,
                            NotFetched::NoAnswer => silent >= SILENT,
                            NotFetched::Failed | NotFetched::Left => false,
                        };
                        ended = over.then_some(why);
                        Err(why)
                    }
                    One::SignedOut => {
                        // Nor would any other request of this account be
                        // answered.
                        ended = Some(NotFetched::Failed);
                        Err(NotFetched::Failed)
                    }
                }
            }
        };
        if done.send(Fetched { room: key, list }).is_err() {
            return;
        }
    }
}

/// What came of asking for one room's list.
enum One {
    /// The account held it already, and nothing was asked.
    Held,
    /// It came.
    Got,
    /// The account is not in the room, and nothing was asked.
    Gone,
    /// It did not come.
    Not(NotFetched),
    /// The homeserver does not take the account's session any more.
    SignedOut,
}

/// Asks for one room's list, after each pause anew.
async fn fetch_one(client: &Client, keys: &Keys, key: RoomKey, tries: &mut Tries) -> One {
    let Ok(room) = room_of(client, keys, key) else {
        return One::Gone;
    };
    loop {
        if room.state() != RoomState::Joined {
            return One::Gone;
        }
        if room.are_members_synced() {
            return One::Held;
        }
        // Asking changes nothing at the homeserver, so a cancel drops the
        // request at once, with the SDK's own tries again.
        let mut stop = tries.stop.clone();
        let sent = tokio::select! {
            biased;
            () = stop.ended() => return One::Not(NotFetched::Stopped),
            sent = tries.sdk(LONGEST, room.sync_members()) => sent,
        };
        let why = match sent {
            Ok(Sent::Got(Ok(()))) => return One::Got,
            Ok(Sent::Got(Err(error))) => {
                if tries.put_off_by(&error) {
                    continue;
                }
                fault::failed("fetch_members", &error);
                if matches!(
                    error.client_api_error_kind(),
                    Some(ErrorKind::UnknownToken { .. })
                ) {
                    return One::SignedOut;
                }
                if let matrix_sdk::Error::Http(error) = &error
                    && matches!(**error, HttpError::Reqwest(_))
                {
                    NotFetched::Unreached
                } else {
                    NotFetched::Failed
                }
            }
            Ok(Sent::Paused) => continue,
            Err(Failure::Stopped) => NotFetched::Stopped,
            Err(_) => {
                fault::failed_by("fetch_members", "timeout");
                NotFetched::NoAnswer
            }
        };
        return One::Not(why);
    }
}

/// The rooms of one account whose member list was fetched whole before.
#[derive(Clone)]
pub struct FetchedLists(Arc<Record>);

struct Record {
    key: Arc<StoreKey>,
    /// None until the store was read.
    rooms: Mutex<Option<BTreeSet<OwnedRoomId>>>,
}

impl FetchedLists {
    /// Those of the account whose store key is `key`.
    #[must_use]
    pub fn new(key: Arc<StoreKey>) -> Self {
        Self(Arc::new(Record {
            key,
            rooms: Mutex::default(),
        }))
    }

    /// Which of `joined`, all rooms the account is in, had a whole list at
    /// some time. One the SDK marks as whole now is among them from here on,
    /// whatever had it fetched, and a room the account left is not.
    pub(super) async fn look(&self, client: &Client, joined: &[Room]) -> BTreeSet<OwnedRoomId> {
        let mut held = self.0.rooms.lock().await;
        let before = self.read(client, &mut held).await;
        let now: BTreeSet<OwnedRoomId> = joined
            .iter()
            .filter(|room| {
                room.are_members_synced()
                    || before
                        .as_ref()
                        .is_some_and(|before| before.contains(room.room_id()))
            })
            .map(|room| room.room_id().to_owned())
            .collect();
        if let Some(before) = before
            && now != *before
        {
            before.clone_from(&now);
            self.write(client, before).await;
        }
        now
    }

    /// The list of room `key` came.
    async fn note(&self, client: &Client, keys: &Keys, key: RoomKey) {
        let Some(room) = keys.room_id(key) else {
            return;
        };
        let mut held = self.0.rooms.lock().await;
        // Where they can't be read, the SDK's mark has to do until `look`.
        if let Some(rooms) = self.read(client, &mut held).await
            && rooms.insert(room)
        {
            self.write(client, rooms).await;
        }
    }

    /// Reads the store, unless it was read before. What does not open is as
    /// good as nothing: the lists are fetched again when the user asks. None
    /// where the store did not answer: what it holds is not written over,
    /// and it is asked again the next time.
    async fn read<'a>(
        &self,
        client: &Client,
        held: &'a mut Option<BTreeSet<OwnedRoomId>>,
    ) -> Option<&'a mut BTreeSet<OwnedRoomId>> {
        if held.is_none() {
            let sealed = client.state_store().get_custom_value(LISTS_KEY).await;
            let sealed = sealed
                .inspect_err(|error| fault::failed("read_member_lists", error))
                .ok()?;
            let rooms = sealed
                .and_then(|bytes| open(self.0.key.as_bytes(), Purpose::MemberLists, &bytes).ok())
                .and_then(|json| serde_json::from_slice(&json).ok());
            *held = Some(rooms.unwrap_or_default());
        }
        held.as_mut()
    }

    /// Writes them. What the store does not take is lost with the session.
    async fn write(&self, client: &Client, rooms: &BTreeSet<OwnedRoomId>) {
        let sealed = serde_json::to_vec(rooms)
            .ok()
            .and_then(|json| seal(self.0.key.as_bytes(), Purpose::MemberLists, &json).ok());
        let Some(sealed) = sealed else {
            fault::failed_by("write_member_lists", "not_sealed");
            return;
        };
        let store = client.state_store();
        if let Err(error) = store.set_custom_value(LISTS_KEY, sealed).await {
            fault::failed("write_member_lists", &error);
        }
    }
}
