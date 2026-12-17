// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Room-scope settings lookups through the account actor
//! ([D54](../../../docs/architecture.md#decision-records)).
//!
//! A setting whose max scope is `room` (a module's `features.<id>` flag,
//! `timeline.unsupported_events`) resolves for a room only with the room's
//! ID, its condition facts and the account's space graph. `kyubi-ui`
//! holds rooms as `RoomKey`s, so the actor reads those inputs here, sends
//! them as a [`RoomLookup`] to whoever serves [`RoomSettingsLookups`] (the
//! `kyubi` binary, on the GPUI main thread, against the one settings store),
//! and reports the answer to the UI as [`AccountEvent::RoomSettings`] by
//! `RoomKey`. The settings store and the core's resolver decide (the space
//! chain is `kyubi_core::settings::space_chain`); this file only converts
//! what the SDK holds into the core's plain facts (D15, D18).
//!
//! The room ID reaches the lookup's server and no further: the answer
//! carries the keys and their values only.
//!
//! [`AccountEvent::RoomSettings`]: super::actor::AccountEvent::RoomSettings

use kyubi_core::settings::{Facts, JoinRule, Membership, ParentEvent, RoomFacts, SpaceGraph};
use matrix_sdk::deserialized_responses::SyncOrStrippedState;
use matrix_sdk::ruma::events::room::join_rules::JoinRule as SdkJoinRule;
use matrix_sdk::ruma::events::space::child::SpaceChildEventContent;
use matrix_sdk::ruma::events::space::parent::SpaceParentEventContent;
use matrix_sdk::ruma::events::{StateEventType, SyncStateEvent};
use matrix_sdk::ruma::{OwnedRoomId, OwnedUserId, RoomId, UserId};
use matrix_sdk::{Client, Room, RoomState};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};

/// One room-scope lookup: the room's inputs, the keys wanted and where the
/// values go. It carries a room ID, so it has no `Debug` that prints one,
/// and it is never logged.
pub struct RoomLookup {
    /// The account's `acct-id`, as the settings store names accounts.
    pub account: String,
    /// The room; `None` asks for the account's values outside any room,
    /// and the facts and the graph then say nothing.
    pub room_id: Option<OwnedRoomId>,
    /// Its condition facts.
    pub facts: Facts,
    /// The account's space facts; the store pins and the core selects the
    /// chain.
    pub graph: SpaceGraph,
    /// The keys wanted, each a setting the store's registry knows.
    pub keys: Vec<String>,
    /// The resolved value of each key, in `keys` order; `None` for a key
    /// that could not be resolved.
    pub reply: oneshot::Sender<Vec<Option<Value>>>,
}

impl std::fmt::Debug for RoomLookup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomLookup")
            .field("keys", &self.keys)
            .finish_non_exhaustive()
    }
}

/// Where the actors send [`RoomLookup`]s. Cloned into every actor; the
/// receiving end is served on the thread that holds the settings store.
#[derive(Clone, Debug)]
pub struct RoomSettingsLookups(mpsc::UnboundedSender<RoomLookup>);

impl RoomSettingsLookups {
    /// A lookup route and its receiving end.
    #[must_use]
    pub fn channel() -> (Self, mpsc::UnboundedReceiver<RoomLookup>) {
        let (tx, rx) = mpsc::unbounded_channel();
        (Self(tx), rx)
    }

    /// Asks for `keys` in the room `inputs` describe. `None` when nothing
    /// serves the lookups any more.
    pub(crate) async fn ask(
        &self,
        account: &str,
        inputs: &RoomInputs,
        keys: &[String],
    ) -> Option<Vec<Option<Value>>> {
        let room = Some(inputs.room_id.clone());
        self.send(account, room, inputs.facts, inputs.graph(), keys)
            .await
    }

    /// Asks for `keys` as they stand for `account` outside any room.
    /// `None` when nothing serves the lookups any more.
    pub(crate) async fn ask_account(
        &self,
        account: &str,
        keys: &[String],
    ) -> Option<Vec<Option<Value>>> {
        let facts = Facts {
            direct: false,
            encrypted: false,
            join_rule: JoinRule::Other,
            membership: Membership::Other,
            low_priority: false,
            favourite: false,
            thread: false,
        };
        let graph = SpaceGraph { rooms: Vec::new() };
        self.send(account, None, facts, graph, keys).await
    }

    async fn send(
        &self,
        account: &str,
        room_id: Option<OwnedRoomId>,
        facts: Facts,
        graph: SpaceGraph,
        keys: &[String],
    ) -> Option<Vec<Option<Value>>> {
        let (reply, answer) = oneshot::channel();
        self.0
            .send(RoomLookup {
                account: account.to_owned(),
                room_id,
                facts,
                graph,
                keys: keys.to_vec(),
                reply,
            })
            .ok()?;
        answer.await.ok()
    }
}

/// The resolved values of a watched room's room-scope settings, as the UI
/// receives them: each key with its value, `None` where the lookup could
/// not resolve it. The keys are setting names kyubi declares.
#[derive(Clone, PartialEq, Eq)]
pub struct RoomSettingValues(pub Vec<(String, Option<Value>)>);

impl RoomSettingValues {
    /// The value of `key`, if the lookup resolved it.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0
            .iter()
            .find(|(k, _)| k == key)
            .and_then(|(_, v)| v.as_ref())
    }
}

impl std::fmt::Debug for RoomSettingValues {
    // Values are a user's settings: the outline gives keys only.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.0.iter().map(|(k, _)| k))
            .finish()
    }
}

/// One room or space of the graph, as read; compared to tell whether the
/// inputs changed.
#[derive(Clone, PartialEq, Eq)]
struct Node {
    id: String,
    joined_space: bool,
    children: Vec<String>,
    child_level: i64,
    /// Each `m.space.parent` event: the parent, its `canonical` flag and
    /// its sender's level in the parent.
    parents: Vec<(String, bool, i64)>,
}

/// What a room-scope lookup of one room needs: the room's ID, its
/// condition facts and the account's space graph. Compared, so a watch
/// asks again only when one of them changed.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct RoomInputs {
    room_id: OwnedRoomId,
    facts: Facts,
    nodes: Vec<Node>,
}

impl RoomInputs {
    /// The graph in the core's types. `settings_parent` is the store's to
    /// fill from the account file.
    fn graph(&self) -> SpaceGraph {
        SpaceGraph {
            rooms: self
                .nodes
                .iter()
                .map(|n| RoomFacts {
                    id: n.id.as_bytes().to_vec(),
                    joined_space: n.joined_space,
                    children: n.children.iter().map(|c| c.as_bytes().to_vec()).collect(),
                    child_level: n.child_level,
                    parents: n
                        .parents
                        .iter()
                        .map(|(parent, canonical, sender_level)| ParentEvent {
                            parent: parent.as_bytes().to_vec(),
                            canonical: *canonical,
                            sender_level: *sender_level,
                        })
                        .collect(),
                    settings_parent: None,
                })
                .collect(),
        }
    }
}

/// Reads a room's inputs from the client's local state: nothing is sent.
pub(crate) async fn read_inputs(client: &Client, room: &Room) -> RoomInputs {
    let facts = Facts {
        // An unreadable store reads as "not direct": a condition that does
        // not hold applies nothing.
        direct: room.is_direct().await.unwrap_or(false),
        encrypted: room.encryption_state().is_encrypted(),
        join_rule: join_rule(room.join_rule().as_ref()),
        membership: match room.state() {
            RoomState::Joined => Membership::Join,
            RoomState::Invited => Membership::Invite,
            _ => Membership::Other,
        },
        low_priority: room.is_low_priority(),
        favourite: room.is_favourite(),
        thread: false,
    };
    let mut nodes = vec![node(client, room).await];
    for space in client.joined_space_rooms() {
        if space.room_id() != room.room_id() {
            nodes.push(node(client, &space).await);
        }
    }
    RoomInputs {
        room_id: room.room_id().to_owned(),
        facts,
        nodes,
    }
}

pub(super) fn join_rule(rule: Option<&SdkJoinRule>) -> JoinRule {
    match rule {
        Some(SdkJoinRule::Public) => JoinRule::Public,
        Some(SdkJoinRule::Invite) => JoinRule::Invite,
        Some(SdkJoinRule::Knock) => JoinRule::Knock,
        Some(SdkJoinRule::Restricted(_)) => JoinRule::Restricted,
        Some(SdkJoinRule::KnockRestricted(_)) => JoinRule::KnockRestricted,
        _ => JoinRule::Other,
    }
}

/// The children an `m.space.child` event names in the room's state. A
/// redacted event, or one with no `via`, is a removed edge (spec v1.19,
/// spaces) and names nothing.
async fn children(room: &Room) -> Vec<String> {
    room.get_state_events_static::<SpaceChildEventContent>()
        .await
        .unwrap_or_default()
        .iter()
        .filter_map(|raw| match raw.deserialize().ok()? {
            SyncOrStrippedState::Sync(SyncStateEvent::Original(ev))
                if !ev.content.via.is_empty() =>
            {
                Some(ev.state_key.to_string())
            }
            _ => None,
        })
        .collect()
}

/// The room's `m.space.parent` events: each parent, its `canonical` flag
/// and its sender. A redacted event, or one with no `via`, names nothing.
async fn parent_events(room: &Room) -> Vec<(String, bool, OwnedUserId)> {
    room.get_state_events_static::<SpaceParentEventContent>()
        .await
        .unwrap_or_default()
        .iter()
        .filter_map(|raw| match raw.deserialize().ok()? {
            SyncOrStrippedState::Sync(SyncStateEvent::Original(ev))
                if !ev.content.via.is_empty() =>
            {
                Some((ev.state_key.to_string(), ev.content.canonical, ev.sender))
            }
            _ => None,
        })
        .collect()
}

/// A user's power level in a room, with a room creator's unlimited power
/// (room version 12, MSC4289) as `i64::MAX`.
async fn level_in(room: &Room, user: &UserId) -> i64 {
    let rules = room.clone_info().room_version_rules_or_default();
    if rules.authorization.explicitly_privilege_room_creators
        && room
            .creators()
            .is_some_and(|creators| creators.iter().any(|c| c == user))
    {
        return i64::MAX;
    }
    let levels = room.power_levels_or_default().await;
    i64::from(
        levels
            .users
            .get(user)
            .copied()
            .unwrap_or(levels.users_default),
    )
}

/// One room's or space's facts. A parent's sender level is read in the
/// parent, which the account must have joined to see it; otherwise it is
/// the lowest level, which proves nothing.
async fn node(client: &Client, room: &Room) -> Node {
    let child_level = i64::from(
        room.power_levels_or_default()
            .await
            .for_state(StateEventType::SpaceChild),
    );
    let mut parents = Vec::new();
    for (parent, canonical, sender) in parent_events(room).await {
        let joined = RoomId::parse(&parent)
            .ok()
            .and_then(|id| client.get_room(&id))
            .filter(|p| p.state() == RoomState::Joined);
        let sender_level = match joined {
            Some(p) => level_in(&p, &sender).await,
            None => i64::MIN,
        };
        parents.push((parent, canonical, sender_level));
    }
    Node {
        id: room.room_id().to_string(),
        joined_space: room.is_space() && room.state() == RoomState::Joined,
        children: children(room).await,
        child_level,
        parents,
    }
}
