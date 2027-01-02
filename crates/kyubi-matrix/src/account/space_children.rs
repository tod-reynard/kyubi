// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What each joined space holds, in the space's own order, for the
//! navigator's room tree (D38,
//! [D175](../../../../docs/architecture.md#decision-records)).

use std::collections::{BTreeMap, HashMap};

use matrix_sdk::deserialized_responses::SyncOrStrippedState;
use matrix_sdk::ruma::events::SyncStateEvent;
use matrix_sdk::ruma::events::space::child::{
    OriginalSyncSpaceChildEvent, SpaceChildEventContent, SpaceChildOrd as _,
};
use matrix_sdk::ruma::{OwnedRoomId, OwnedServerName};
use matrix_sdk::{Client, Room};
use matrix_sdk_ui::spaces::SpaceService;

use super::rows::{Keys, RoomKey};

/// The direct children of each joined space among the rooms the client
/// knows, from the space graph the SDK keeps over synced state (no
/// request). A room two spaces list is a child of both. Each space's
/// children come in the order the Matrix spec gives them, read from its
/// `m.space.child` events (ruma's `SpaceChildOrd`); a child the graph has
/// only from its own `m.space.parent` has no such event and comes after
/// them, by room ID (D175).
pub(super) async fn space_children(
    client: &Client,
    spaces: &SpaceService,
    keys: &Keys,
) -> Vec<(RoomKey, Vec<RoomKey>)> {
    let mut held: BTreeMap<OwnedRoomId, Vec<OwnedRoomId>> = BTreeMap::new();
    for room in client.rooms() {
        for parent in spaces.joined_parent_ids_of_child(room.room_id()).await {
            held.entry(parent)
                .or_default()
                .push(room.room_id().to_owned());
        }
    }
    let mut children = Vec::with_capacity(held.len());
    for (space, rooms) in held {
        let events = match client.get_room(&space) {
            Some(space) => child_events(&space).await,
            None => HashMap::new(),
        };
        let rooms = in_space_order(rooms, &events);
        children.push((
            keys.room(&space),
            rooms.iter().map(|room| keys.room(room)).collect(),
        ));
    }
    children
}

/// The rooms and spaces that `space` lists, in its order, as every member of
/// it sees the list: those whose `m.space.child` event names a server.
pub(super) async fn listed_children(space: &Room) -> Vec<OwnedRoomId> {
    let mut events = child_events(space).await;
    events.retain(|_child, event| !event.content.via.is_empty());
    in_space_order(events.keys().cloned().collect(), &events)
}

/// A space's `m.space.child` events, by child, as the client's store has
/// them. Where the store cannot be read there are none, and the space's
/// children are ordered by room ID.
async fn child_events(space: &Room) -> HashMap<OwnedRoomId, OriginalSyncSpaceChildEvent> {
    held_child_events(space).await.unwrap_or_default()
}

/// The same, or `None` where the store holds no such event at all or can't be
/// read. A space whose rooms were all taken away still has the emptied events
/// that did it, so it names nothing, which is not the same (CH-2).
async fn held_child_events(
    space: &Room,
) -> Option<HashMap<OwnedRoomId, OriginalSyncSpaceChildEvent>> {
    let held = space
        .get_state_events_static::<SpaceChildEventContent>()
        .await
        .ok()?;
    let events = held
        .iter()
        .filter_map(|event| match event.deserialize().ok()? {
            SyncOrStrippedState::Sync(SyncStateEvent::Original(event)) => {
                Some((event.state_key.clone(), event))
            }
            _ => None,
        })
        .collect();
    (!held.is_empty()).then_some(events)
}

/// A room that a space's own state names.
pub(super) struct Named {
    /// The room.
    pub(super) room: OwnedRoomId,
    /// The servers to join it over.
    pub(super) via: Vec<OwnedServerName>,
    /// Whether the space's administrators suggest it.
    pub(super) suggested: bool,
}

/// What the state of `space` names, in the space's order and without the space
/// itself, or `None` where the store has no such state.
pub(super) async fn named_children(space: &Room) -> Option<Vec<Named>> {
    let mut events = held_child_events(space).await?;
    events.retain(|child, event| !event.content.via.is_empty() && child != space.room_id());
    let order = in_space_order(events.keys().cloned().collect(), &events);
    let named = order.into_iter().filter_map(|room| {
        let content = events.remove(&room)?.content;
        Some(Named {
            room,
            via: content.via,
            suggested: content.suggested,
        })
    });
    Some(named.collect())
}

/// A space's children in its own order: ruma's comparison of their child
/// events, and those without one last, by room ID.
fn in_space_order(
    mut children: Vec<OwnedRoomId>,
    events: &HashMap<OwnedRoomId, OriginalSyncSpaceChildEvent>,
) -> Vec<OwnedRoomId> {
    children.sort_by(|a, b| match (events.get(a), events.get(b)) {
        (Some(one), Some(other)) => one.cmp_space_child(other),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.cmp(b),
    });
    children
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::serde::Raw;
    use matrix_sdk::ruma::{RoomId, room_id};
    use serde_json::json;

    use super::*;

    fn child(id: &RoomId, order: Option<&str>, at: u32) -> OriginalSyncSpaceChildEvent {
        let mut content = json!({ "via": ["example.org"] });
        if let Some(order) = order {
            content["order"] = json!(order);
        }
        Raw::from_json_string(
            json!({
                "type": "m.space.child",
                "event_id": "$child",
                "sender": "@fox:example.org",
                "origin_server_ts": at,
                "state_key": id,
                "content": content,
            })
            .to_string(),
        )
        .and_then(|raw: Raw<OriginalSyncSpaceChildEvent>| raw.deserialize())
        .expect("a child event")
    }

    /// D175: by `order`, then without one by the child event's time and the
    /// room ID, and last, by room ID, those with no child event.
    #[test]
    fn children_come_in_the_spaces_order_and_unlisted_ones_last() {
        let early = room_id!("!a:example.org");
        let left_out = room_id!("!b:example.org");
        let earlier = room_id!("!c:example.org");
        let second = room_id!("!d:example.org");
        let first = room_id!("!e:example.org");
        let left_out_too = room_id!("!f:example.org");
        let events: HashMap<_, _> = [
            child(early, None, 9),
            child(earlier, None, 3),
            child(second, Some("2"), 8),
            child(first, Some("10"), 9),
        ]
        .into_iter()
        .map(|event| (event.state_key.clone(), event))
        .collect();
        let given = [left_out_too, early, left_out, earlier, second, first]
            .map(ToOwned::to_owned)
            .to_vec();
        assert_eq!(
            in_space_order(given, &events),
            [first, second, earlier, early, left_out, left_out_too]
        );
    }
}
