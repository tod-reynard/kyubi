// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What this device knows of its own joinings (D1107): which rooms it joined
//! itself less than a day ago, and whose invitations to spaces it accepted.
//! With these the core tells a bundle that came with an invitation to a space
//! from every other offer (`kyubi_core::history_ahead::taken_unasked`).
//!
//! Nothing here is read from an event: the time is this device's clock when
//! its own request succeeded. The notes are written to the account's own
//! store, sealed.

use std::collections::{HashMap, HashSet};

use kyubi_core::history_ahead::AcceptedSpace;
use matrix_sdk::ruma::{OwnedRoomId, OwnedUserId, RoomId};
use matrix_sdk::{Client, Room, RoomState};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use super::offers::Note;
use crate::account::notify::now_ms;
use crate::account::rows::Keys;

/// How long a joining is remembered: the core takes nothing by itself later.
const KEPT_MS: u64 = 86_400_000;

/// Tells the account's history of the rooms it joins by its own requests.
#[derive(Clone)]
pub(in crate::account) struct OwnJoins {
    client: Client,
    notes: mpsc::UnboundedSender<Note>,
}

/// What stood before a request to join.
pub(in crate::account) struct Joining {
    of: OwnJoins,
    joined: HashSet<OwnedRoomId>,
    /// The rooms the account was invited to, and who invited it.
    invited: HashMap<OwnedRoomId, Option<OwnedUserId>>,
}

/// A room this device joined.
pub(in crate::account) struct Joined {
    pub(super) room: OwnedRoomId,
    /// Whether the account was invited to it.
    pub(super) invited: bool,
    /// Who had invited it, where the room says so.
    pub(super) by: Option<OwnedUserId>,
    pub(super) at_ms: u64,
}

impl OwnJoins {
    pub(super) const fn new(client: Client, notes: mpsc::UnboundedSender<Note>) -> Self {
        Self { client, notes }
    }

    /// Reads what stands before a request that joins `room`, or a room that
    /// is known only afterwards.
    pub(in crate::account) async fn before(&self, room: Option<&RoomId>) -> Joining {
        let known: Vec<Room> = match room {
            Some(room) => self.client.get_room(room).into_iter().collect(),
            None => self.client.rooms(),
        };
        let mut joining = Joining {
            of: self.clone(),
            joined: HashSet::new(),
            invited: HashMap::new(),
        };
        for room in known {
            match room.state() {
                RoomState::Joined => {
                    joining.joined.insert(room.room_id().to_owned());
                }
                RoomState::Invited => {
                    let details = room.invite_details().await;
                    let by = details.ok().map(|details| details.inviter_id);
                    joining.invited.insert(room.room_id().to_owned(), by);
                }
                _ => {}
            }
        }
        joining
    }
}

impl Joining {
    /// The homeserver let the account into `room`.
    pub(in crate::account) fn joined(&self, room: &RoomId) {
        let Some(at_ms) = now_ms().filter(|_| !self.joined.contains(room)) else {
            return;
        };
        let _ended = self.of.notes.send(Note::Joined(Joined {
            room: room.to_owned(),
            invited: self.invited.contains_key(room),
            by: self.invited.get(room).cloned().flatten(),
            at_ms,
        }));
    }

    /// The SDK's own join of `room` is over. It marks the room as joined with
    /// the homeserver's answer, and can fail in what it does after that.
    pub(in crate::account) fn over(&self, room: &RoomId) {
        let known = self.of.client.get_room(room);
        if known.is_some_and(|room| room.state() == RoomState::Joined) {
            self.joined(room);
        }
    }
}

/// The notes, as they are written down.
#[derive(Default, Serialize, Deserialize)]
pub(super) struct OwnJoinings {
    rooms: Vec<OwnRoom>,
    /// The accepted invitations to spaces, one of each space.
    spaces: Vec<OwnSpace>,
}

#[derive(Serialize, Deserialize)]
struct OwnRoom {
    room: OwnedRoomId,
    invited: bool,
    at_ms: u64,
}

#[derive(Serialize, Deserialize)]
struct OwnSpace {
    space: OwnedRoomId,
    by: OwnedUserId,
    /// The identity key they had then.
    identity: String,
}

impl OwnJoinings {
    /// Notes a room this device joined. An invitation to a space counts only
    /// once [`Self::accepted`] has the inviter's identity.
    pub(super) fn joined(&mut self, joined: &Joined) {
        self.forget_old();
        self.rooms.retain(|room| room.room != joined.room);
        self.spaces.retain(|space| space.space != joined.room);
        self.rooms.push(OwnRoom {
            room: joined.room.clone(),
            invited: joined.invited,
            at_ms: joined.at_ms,
        });
    }

    /// Notes whose invitation to `space` was accepted.
    pub(super) fn accepted(&mut self, space: OwnedRoomId, by: OwnedUserId, identity: String) {
        self.spaces.retain(|accepted| accepted.space != space);
        self.spaces.push(OwnSpace {
            space,
            by,
            identity,
        });
    }

    fn forget_old(&mut self) {
        if let Some(now) = now_ms() {
            self.rooms
                .retain(|room| now.saturating_sub(room.at_ms) < KEPT_MS);
        }
    }

    /// Forgets a room or space the account left, and says whether it had one.
    pub(super) fn left(&mut self, room: &RoomId) -> bool {
        let before = (self.rooms.len(), self.spaces.len());
        self.rooms.retain(|joined| joined.room != room);
        self.spaces.retain(|accepted| accepted.space != room);
        before != (self.rooms.len(), self.spaces.len())
    }

    /// How long ago this device joined `room`, and whether it was invited to
    /// it. `None` where it did not, or the clock says that it is still to
    /// come.
    pub(super) fn own(&self, room: &RoomId) -> Option<(u64, bool)> {
        let joined = self.rooms.iter().find(|joined| joined.room == room)?;
        let ago = now_ms()?.checked_sub(joined.at_ms)?;
        Some((ago, joined.invited))
    }

    /// The accepted invitations as the core takes them, with `identity` for
    /// the identity key `now` and other numbers for others.
    pub(super) fn for_core(
        &self,
        client: &Client,
        keys: &Keys,
        now: Option<&str>,
        identity: u64,
    ) -> Vec<AcceptedSpace> {
        let spaces = self.spaces.iter().map(|accepted| {
            let known = client.get_room(&accepted.space);
            AcceptedSpace {
                space: keys.room(&accepted.space).0,
                by: keys.user(&accepted.by).0,
                identity: if now == Some(accepted.identity.as_str()) {
                    identity
                } else {
                    identity.wrapping_add(1)
                },
                still_in: known.is_some_and(|space| space.state() == RoomState::Joined),
            }
        });
        spaces.collect()
    }
}
