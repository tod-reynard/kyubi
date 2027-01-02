// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Makes the map's graph of what the accounts told
//! ([D1282](../../../../../docs/architecture.md#decision-records)).
//!
//! Of a large profile that is some hundred thousand memberships, so it is done
//! on a background thread: the interface hands over what it has by reference
//! and takes the finished map. Which node and line there is the core decides
//! (`kyubi_core::network_map::build_graph`).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use kyubi_core::network_map::{
    AccountObs, Filter, NetworkGraph, NodeKind, NodeRef, ParentClaim, PersonObs, RoomObs,
    build_graph, canonical_hull_members,
};
use kyubi_matrix::account::network_map::NetworkMapSnapshot;

use super::sim::Wiring;
use super::{PersonMeta, RoomMeta};

/// Memberships up to which a graph is made at once, without a detour over
/// another thread.
const AT_ONCE: usize = 256;

/// What one account told.
pub(super) struct Told {
    /// The account's 0-based index.
    pub(super) index: usize,
    /// Whether its counts are of the window that is shown.
    pub(super) same_window: bool,
    pub(super) snapshot: Arc<NetworkMapSnapshot>,
}

/// What a graph is made of.
pub(super) struct Parts {
    pub(super) told: Vec<Told>,
    pub(super) accounts: Vec<AccountObs>,
    /// The rooms of accounts that have told nothing yet, as the navigator
    /// knows them.
    pub(super) rooms: Vec<RoomObs>,
    pub(super) room_meta: HashMap<u64, RoomMeta>,
    pub(super) filter: Filter,
    /// Whether every account has told what it knows.
    pub(super) whole: bool,
}

/// A graph, and what is looked up in it while it is drawn.
pub(super) struct Built {
    pub(super) graph: NetworkGraph,
    pub(super) wiring: Wiring,
    pub(super) room_kinds: HashMap<u64, NodeKind>,
    pub(super) canonical_hulls: Vec<(u64, Vec<NodeRef>)>,
    pub(super) observed_people: usize,
    pub(super) room_meta: HashMap<u64, RoomMeta>,
    /// Of the people in the graph alone.
    pub(super) person_meta: HashMap<u64, PersonMeta>,
    pub(super) whole: bool,
}

impl Parts {
    /// Whether this is so little that it is made at once.
    pub(super) fn is_small(&self) -> bool {
        let given: usize = self.told.iter().map(|t| t.snapshot.memberships.len()).sum();
        given <= AT_ONCE
    }

    pub(super) fn build(self) -> Built {
        let Self {
            told,
            accounts,
            mut rooms,
            mut room_meta,
            filter,
            whole,
        } = self;
        let mut people =
            Vec::with_capacity(told.iter().map(|t| t.snapshot.memberships.len()).sum());
        for account in &told {
            add_rooms(account, &mut rooms, &mut room_meta);
            add_people(account, &mut people);
        }
        let graph = build_graph(&accounts, &rooms, &people, &filter);

        let mut room_kinds = HashMap::new();
        let mut shown = HashSet::new();
        for node in &graph.nodes {
            match node.kind {
                NodeKind::Room | NodeKind::Space => {
                    room_kinds.insert(node.id, node.kind);
                }
                NodeKind::Person => {
                    shown.insert(node.id);
                }
                NodeKind::Account => {}
            }
        }
        let canonical_hulls = graph
            .nodes
            .iter()
            .filter(|node| node.kind == NodeKind::Space)
            .map(|space| (space.id, canonical_hull_members(&graph, space.id)))
            .filter(|(_, members)| members.len() >= 2)
            .collect();
        let own: HashSet<u64> = accounts.iter().map(|account| account.user_id).collect();
        let observed: HashSet<u64> = people
            .iter()
            .filter(|seen| !own.contains(&seen.person) && room_kinds.contains_key(&seen.room))
            .map(|seen| seen.person)
            .collect();
        let mut person_meta = HashMap::with_capacity(shown.len());
        for person in told.iter().flat_map(|t| &t.snapshot.people) {
            if shown.contains(&person.shared_id) {
                person_meta
                    .entry(person.shared_id)
                    .or_insert_with(|| PersonMeta {
                        name: Arc::clone(&person.name),
                        colour_seed: person.colour_seed,
                    });
            }
        }
        Built {
            wiring: Wiring::of(&graph),
            graph,
            room_kinds,
            canonical_hulls,
            observed_people: observed.len(),
            room_meta,
            person_meta,
            whole,
        }
    }
}

fn number(index: usize) -> u64 {
    u64::try_from(index).unwrap_or(u64::MAX)
}

fn add_rooms(account: &Told, rooms: &mut Vec<RoomObs>, room_meta: &mut HashMap<u64, RoomMeta>) {
    for room in &account.snapshot.rooms {
        let meta = room_meta.entry(room.shared_id).or_default();
        if meta.name.is_empty() {
            meta.name.clone_from(&room.name);
            meta.colour_seed = room.colour_seed;
        }
        meta.is_space |= room.is_space;
        meta.is_direct |= room.is_direct;
        meta.encrypted |= room.encrypted;
        meta.seen_by_accounts.insert(account.index);
        meta.lists.insert(account.index, room.coverage);
        meta.members = meta.members.max(room.members);
        meta.keys.insert(account.index, room.room_key);

        let (msgs_in_window, observed_span_days) = if account.same_window {
            (room.msgs_in_window, room.observed_span_days)
        } else {
            (0, 1)
        };
        let parents = room
            .parents
            .iter()
            .map(|&(space, canonical, sender_level)| ParentClaim {
                space,
                canonical,
                sender_level,
            })
            .collect();
        rooms.push(RoomObs {
            account: number(account.index),
            room: room.shared_id,
            is_space: room.is_space,
            members: room.members,
            msgs_in_window,
            observed_span_days,
            child_level: room.child_level,
            children: room.children.clone(),
            parents,
        });
    }
}

fn add_people(account: &Told, people: &mut Vec<PersonObs>) {
    people.extend(account.snapshot.memberships.iter().map(|m| PersonObs {
        account: number(account.index),
        person: m.person,
        room: m.room,
        msgs_in_window: if account.same_window {
            m.msgs_in_window
        } else {
            0
        },
    }));
}
