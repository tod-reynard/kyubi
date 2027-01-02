// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Local synced-state snapshot collector for the 2D profile network map
//! ([D1070](../../../docs/architecture.md#decision-records);
//! [plans/network-map.md](../../../docs/plans/network-map.md)).
//!
//! Everything here reads local synced state and the account's encrypted
//! local [`MessageIndex`] alone:
//!
//! - joined rooms and spaces via `Client::rooms()` (`RoomState::Joined`);
//! - membership totals via `Room::joined_members_count()`;
//! - local space hierarchy via `m.space.child`, `m.space.parent` (with its
//!   `canonical` flag and sender power level in joined parents) and each
//!   space's required `m.space.child` power level;
//! - locally cached joined members via [`Known`], which reads the state store
//!   (never `Room::members()`, which would fetch over the network under
//!   sliding sync lazy-loading), and a room's again only when they changed
//!   (D1282);
//! - message counts, local history span and active senders via
//!   `MessageIndex::network_activity`.
//!
//! No Matrix HTTP request is ever issued here. Every room and person crosses
//! to the UI as its opaque `u64` handle from [`ProfileIds`], and `Debug`
//! prints no room name, user name or Matrix identifier (D22, D92).

mod known;

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use matrix_sdk::ruma::events::StateEventType;
use matrix_sdk::ruma::events::room::member::MembershipState;
use matrix_sdk::ruma::{OwnedUserId, RoomId, UserId};
use matrix_sdk::{Client, Room, RoomState};
use tokio::sync::{mpsc, oneshot, watch};

pub use self::known::Known;
use super::avatars::AvatarKey;
use super::message_index::MessageIndex;
use super::message_index::table::NetworkActivity;
use super::notify::{ProfileIds, now_ms};
use super::room_settings::{children, level_in, parent_events};
use super::rows::{Keys, RoomKey};

/// Gentle pause between consecutive `GET /rooms/{roomId}/members` calls inside
/// one account's opt-in member-list fetch (D1071).
const MEMBER_SYNC_PAUSE: Duration = Duration::from_millis(250);

/// Maximum time to wait for one room's `/members` response before marking it
/// failed and continuing to the next room.
const MEMBER_SYNC_ROOM_LIMIT: Duration = Duration::from_secs(20);

/// One joined room or space as one local account observes it locally.
/// `Debug` omits the display name and carries no Matrix identifier.
#[derive(Clone, PartialEq, Eq)]
pub struct NetworkRoomInfo {
    /// Profile-wide opaque handle from [`ProfileIds::room`].
    pub shared_id: u64,
    /// Account-local room key for opening this room's timeline.
    pub room_key: RoomKey,
    /// Display name read from local room cache (never fetched).
    pub name: String,
    /// Deterministic identity-colour seed derived from the room ID.
    pub colour_seed: u64,
    /// The account's key of the room's avatar, if it has one.
    pub avatar: Option<AvatarKey>,
    /// Whether the room is a Matrix space.
    pub is_space: bool,
    /// Whether the room is marked as a direct chat in local state.
    pub is_direct: bool,
    /// Whether the room is end-to-end encrypted.
    pub encrypted: bool,
    /// Whether this account's local store holds the room's full member list
    /// (`Room::are_members_synced()`), or only lazy-loaded members (D1071).
    pub members_synced: bool,
    /// Total joined members from the synced room summary.
    pub members: u64,
    /// Messages observed locally within the requested window.
    pub msgs_in_window: u64,
    /// Local observed history span in whole days (at least 1).
    pub observed_span_days: u64,
    /// Power level required to send `m.space.child` in this room/space.
    pub child_level: i64,
    /// Profile-wide handles of direct `m.space.child` entries (non-empty `via`).
    pub children: Vec<u64>,
    /// Valid local `m.space.parent` claims: `(parent_shared_id, canonical, sender_level)`.
    pub parents: Vec<(u64, bool, i64)>,
}

impl fmt::Debug for NetworkRoomInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NetworkRoomInfo")
            .field("shared_id", &self.shared_id)
            .field("room_key", &self.room_key)
            .field("is_space", &self.is_space)
            .field("is_direct", &self.is_direct)
            .field("encrypted", &self.encrypted)
            .field("members_synced", &self.members_synced)
            .field("members", &self.members)
            .field("msgs_in_window", &self.msgs_in_window)
            .field("observed_span_days", &self.observed_span_days)
            .field("children", &self.children.len())
            .field("parents", &self.parents.len())
            .finish_non_exhaustive()
    }
}

/// One locally observed person, once however many rooms they are in.
/// `Debug` omits the display name and carries no Matrix identifier.
#[derive(Clone, PartialEq, Eq)]
pub struct NetworkPersonInfo {
    /// Profile-wide opaque handle from [`ProfileIds::user`].
    pub shared_id: u64,
    /// Local display name (or localpart fallback); never shown in `Debug`.
    pub name: Arc<str>,
    /// Deterministic identity-colour seed derived from the user ID.
    pub colour_seed: u64,
    /// The account's key of their avatar, if they have one.
    pub avatar: Option<AvatarKey>,
}

impl fmt::Debug for NetworkPersonInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NetworkPersonInfo")
            .field("shared_id", &self.shared_id)
            .finish_non_exhaustive()
    }
}

/// One person in one joined room: of a large account some hundred thousand,
/// so it holds numbers alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NetworkMembership {
    /// The person's profile-wide handle.
    pub person: u64,
    /// The joined room's profile-wide handle.
    pub room: u64,
    /// Messages by this person in this room during the requested window.
    pub msgs_in_window: u64,
}

/// Two people who spoke with each other in a room: one answered the other or
/// mentioned them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NetworkTalk {
    /// The room's profile-wide handle.
    pub room: u64,
    /// The two people's profile-wide handles, the smaller first.
    pub people: [u64; 2],
    /// Messages from either to the other during the requested window.
    pub messages: u64,
}

/// One account's complete local snapshot for the profile network map.
/// `Debug` prints counts only and no names or Matrix identifiers.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct NetworkMapSnapshot {
    /// Profile-wide opaque handle of this account's own user ID (0 if unknown).
    pub own_user_id: u64,
    /// Joined rooms and spaces observed locally by this account.
    pub rooms: Vec<NetworkRoomInfo>,
    /// Locally observed people in those joined rooms, each once.
    pub people: Vec<NetworkPersonInfo>,
    /// Who of them is in which room.
    pub memberships: Vec<NetworkMembership>,
    /// Who of them spoke with whom, as far as the local index knows.
    pub talk: Vec<NetworkTalk>,
    /// True when the local message index is absent or has rooms not yet read whole.
    pub activity_partial: bool,
}

impl fmt::Debug for NetworkMapSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NetworkMapSnapshot")
            .field("own_user_id", &self.own_user_id)
            .field("rooms", &self.rooms.len())
            .field("people", &self.people.len())
            .field("memberships", &self.memberships.len())
            .field("talk", &self.talk.len())
            .field("activity_partial", &self.activity_partial)
            .finish()
    }
}

/// Progress update from [`sync_missing_members`] (D1071).
/// Carries counts alone — no room ID, MXID, or display name (D22, D92).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NetworkMembersSyncProgress {
    /// Rooms whose full member list synced cleanly during this pass.
    pub synced: usize,
    /// Rooms whose member-list request failed or timed out.
    pub failed: usize,
    /// Total joined rooms whose member list was missing when this pass started.
    pub total: usize,
    /// True on the final update (completed, cancelled, or nothing to fetch).
    pub done: bool,
}

/// A live synced message signal for animating edge comets in the network map.
/// Carries opaque profile handles and a colour seed alone — no text or IDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NetworkPulse {
    /// Profile-wide handle of the room that received the message.
    pub room_shared_id: u64,
    /// Profile-wide handle of the sender.
    pub sender_shared_id: u64,
    /// Deterministic identity-colour seed of the sender.
    pub sender_colour_seed: u64,
}

/// Collects one account's local network-map snapshot without making any
/// Matrix HTTP request (D1070). Reads of the rooms' members what `known`
/// doesn't hold yet.
pub async fn collect(
    client: &Client,
    index: &MessageIndex,
    ids: &ProfileIds,
    keys: &Keys,
    known: &mut Known,
    cutoff_ms: u64,
) -> NetworkMapSnapshot {
    let now = now_ms().unwrap_or(0);
    collect_at(client, index, ids, keys, known, cutoff_ms, now).await
}

/// [`collect`] at an explicit wall-clock millisecond timestamp `now` (for
/// deterministic tests).
pub async fn collect_at(
    client: &Client,
    index: &MessageIndex,
    ids: &ProfileIds,
    keys: &Keys,
    known: &mut Known,
    cutoff_ms: u64,
    now: u64,
) -> NetworkMapSnapshot {
    let own_user_id = client.user_id().map_or(0, |user| {
        ids.add_own(user);
        ids.user(user)
    });

    let (activity, index_missing) = match index.network_activity(cutoff_ms, now).await {
        Ok(activity) => (activity, false),
        Err(_) => (NetworkActivity::default(), true),
    };
    let mut activity_partial = index_missing;

    let mut joined: Vec<Room> = client
        .rooms()
        .into_iter()
        .filter(|room| room.state() == RoomState::Joined)
        .collect();
    joined.sort_by(|a, b| a.room_id().cmp(b.room_id()));
    known.listen(client);
    known.keep_only(&joined);

    // Group per-room sender activity from the local index for fast lookup.
    let mut indexed_senders: HashMap<&RoomId, Vec<(&OwnedUserId, u64)>> = HashMap::new();
    for ((room_id, sender), count) in &activity.people {
        indexed_senders
            .entry(room_id.as_ref())
            .or_default()
            .push((sender, *count));
    }

    let mut rooms = Vec::with_capacity(joined.len());
    let mut memberships = Vec::new();

    for room in &joined {
        let room_id = room.room_id();
        let shared_id = ids.room(room_id);
        let room_key = keys.room(room_id);
        let is_space = room.is_space();
        let is_direct = room.is_direct().await.unwrap_or(false);
        let encrypted = room.encryption_state().is_encrypted();
        let members_synced = room.are_members_synced();
        let members = room.joined_members_count();
        let face = keys.room_face(room_id, room.avatar_url().as_deref());
        let name = room
            .cached_display_name()
            .map(|display| display.to_string())
            .filter(|text| !text.trim().is_empty())
            .unwrap_or_else(|| {
                if is_space {
                    "Unnamed space".to_owned()
                } else {
                    "Unnamed room".to_owned()
                }
            });

        let child_level = i64::from(
            room.power_levels_or_default()
                .await
                .for_state(StateEventType::SpaceChild),
        );

        let mut child_ids = Vec::new();
        // A child without a `via` is a removed edge, and a parent without one
        // makes none.
        for (raw_child, has_via) in children(room).await.unwrap_or_default() {
            if !has_via {
                continue;
            }
            if let Ok(parsed) = RoomId::parse(&raw_child) {
                child_ids.push(ids.room(&parsed));
            }
        }
        child_ids.sort_unstable();
        child_ids.dedup();

        let mut parents = Vec::new();
        for (raw_parent, canonical, sender) in parent_events(room).await.unwrap_or_default() {
            let Some(sender) = sender else {
                continue;
            };
            let Ok(parsed_parent) = RoomId::parse(&raw_parent) else {
                continue;
            };
            let parent_shared = ids.room(&parsed_parent);
            let joined_parent = client
                .get_room(&parsed_parent)
                .filter(|parent| parent.state() == RoomState::Joined);
            let sender_level = match joined_parent {
                Some(parent) => level_in(&parent, &sender).await,
                None => i64::MIN,
            };
            parents.push((parent_shared, canonical, sender_level));
        }

        let (msgs_in_window, observed_span_days) = if let Some(entry) = activity.rooms.get(room_id)
        {
            if !is_space && !entry.whole {
                activity_partial = true;
            }
            (entry.msgs_in_window, entry.observed_span_days.max(1))
        } else {
            if !is_space {
                activity_partial = true;
            }
            (0, 1)
        };

        // Who wrote here, by number; some of them have left since, or are not
        // known to be members.
        let mut wrote: HashMap<u64, u64> = HashMap::new();
        for (sender, count) in indexed_senders.get(room_id).into_iter().flatten() {
            // Who has left a direct chat can't be spoken to there.
            if is_direct && has_left(room, sender).await {
                continue;
            }
            wrote.insert(known.meet(sender, None, false, (ids, keys)), *count);
        }
        let here = known.joined(client, room, (ids, keys)).await;
        let cached_joined = u64::try_from(here.len()).unwrap_or(u64::MAX);
        for &person in here {
            memberships.push(NetworkMembership {
                person,
                room: shared_id,
                msgs_in_window: wrote.remove(&person).unwrap_or(0),
            });
        }
        let mut gone: Vec<(u64, u64)> = wrote.into_iter().collect();
        gone.sort_unstable();
        memberships.extend(gone.into_iter().map(|(person, count)| NetworkMembership {
            person,
            room: shared_id,
            msgs_in_window: count,
        }));
        let members = members.max(cached_joined);

        rooms.push(NetworkRoomInfo {
            shared_id,
            room_key,
            name,
            colour_seed: face.seed,
            avatar: face.avatar,
            is_space,
            is_direct,
            encrypted,
            members_synced,
            members,
            msgs_in_window,
            observed_span_days,
            child_level,
            children: child_ids,
            parents,
        });
    }

    let here: HashSet<&RoomId> = joined.iter().map(|room| room.room_id()).collect();
    let mut talk: Vec<NetworkTalk> = activity
        .talk
        .iter()
        .filter(|talk| here.contains(&*talk.room))
        .map(|talk| {
            let [one, two] = talk.people.each_ref().map(|person| ids.user(person));
            NetworkTalk {
                room: ids.room(&talk.room),
                people: [one.min(two), one.max(two)],
                messages: talk.messages,
            }
        })
        .collect();
    talk.sort_unstable_by_key(|talk| (talk.room, talk.people));

    NetworkMapSnapshot {
        own_user_id,
        rooms,
        people: known.people(memberships.iter().map(|m| m.person)),
        memberships,
        talk,
        activity_partial,
    }
}

/// Whether `user` is known to have left `room`. Of a room whose members load
/// lazily not everybody is known.
async fn has_left(room: &Room, user: &UserId) -> bool {
    let member = room.get_member_no_sync(user).await.ok().flatten();
    member.is_some_and(|member| {
        matches!(
            member.membership(),
            MembershipState::Leave | MembershipState::Ban
        )
    })
}

/// Fetches full joined-member lists (`GET /rooms/{roomId}/members`) for this
/// account's joined rooms that are still lazy-loaded (`!room.are_members_synced()`),
/// on the user's explicit network-map request (D1071).
///
/// When `turn` is `Some`, waits for the multi-account `fan_out_schedule` turn
/// before issuing any request (D11, D134). Cancelling (`cancel` becoming `true`
/// or its sender dropping) stops waiting or pacing immediately with no further
/// HTTP calls.
pub async fn sync_missing_members(
    client: &Client,
    turn: Option<oneshot::Receiver<()>>,
    mut cancel: watch::Receiver<bool>,
    progress: mpsc::UnboundedSender<NetworkMembersSyncProgress>,
) {
    if *cancel.borrow() {
        let _closed = progress.send(NetworkMembersSyncProgress {
            synced: 0,
            failed: 0,
            total: 0,
            done: true,
        });
        return;
    }

    if let Some(rx) = turn {
        let go = tokio::select! {
            biased;
            () = wait_cancelled(&mut cancel) => false,
            res = rx => res.is_ok(),
        };
        if !go || *cancel.borrow() {
            let _closed = progress.send(NetworkMembersSyncProgress {
                synced: 0,
                failed: 0,
                total: 0,
                done: true,
            });
            return;
        }
    }

    let mut missing: Vec<Room> = client
        .rooms()
        .into_iter()
        .filter(|room| room.state() == RoomState::Joined && !room.are_members_synced())
        .collect();
    missing.sort_by(|a, b| {
        a.joined_members_count()
            .cmp(&b.joined_members_count())
            .then_with(|| a.room_id().cmp(b.room_id()))
    });

    let mut total = missing.len();
    let initial_len = total;
    let mut synced = 0usize;
    let mut failed = 0usize;
    if total == 0 {
        let _closed = progress.send(NetworkMembersSyncProgress {
            synced: 0,
            failed: 0,
            total: 0,
            done: true,
        });
        return;
    }
    let _closed = progress.send(NetworkMembersSyncProgress {
        synced,
        failed,
        total,
        done: false,
    });

    for (i, room) in missing.into_iter().enumerate() {
        if *cancel.borrow() {
            break;
        }
        if room.state() != RoomState::Joined {
            total = total.saturating_sub(1);
            let _closed = progress.send(NetworkMembersSyncProgress {
                synced,
                failed,
                total,
                done: false,
            });
            continue;
        }
        if room.are_members_synced() {
            synced += 1;
            let _closed = progress.send(NetworkMembersSyncProgress {
                synced,
                failed,
                total,
                done: false,
            });
            continue;
        }
        let outcome = tokio::select! {
            biased;
            () = wait_cancelled(&mut cancel) => None,
            res = tokio::time::timeout(MEMBER_SYNC_ROOM_LIMIT, room.sync_members()) => Some(res),
        };
        match outcome {
            None => break,
            Some(Ok(Ok(()))) => synced += 1,
            Some(Ok(Err(_)) | Err(_)) => failed += 1,
        }
        let _closed = progress.send(NetworkMembersSyncProgress {
            synced,
            failed,
            total,
            done: false,
        });
        if i + 1 < initial_len {
            let cancelled = tokio::select! {
                biased;
                () = wait_cancelled(&mut cancel) => true,
                () = tokio::time::sleep(MEMBER_SYNC_PAUSE) => false,
            };
            if cancelled {
                break;
            }
        }
    }

    let _closed = progress.send(NetworkMembersSyncProgress {
        synced,
        failed,
        total,
        done: true,
    });
}

async fn wait_cancelled(cancel: &mut watch::Receiver<bool>) {
    if *cancel.borrow() {
        return;
    }
    loop {
        if cancel.changed().await.is_err() || *cancel.borrow() {
            return;
        }
    }
}
