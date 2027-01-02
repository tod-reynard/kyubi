// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Makes the map's graph of what the accounts told
//! ([D1282](../../../../../docs/architecture.md#decision-records)).
//!
//! Of a large profile that is some hundred thousand memberships, so it is done
//! on a background thread: the interface hands over what it has by reference
//! and takes the finished map. Which node and line there is the core decides
//! (`kyubi_core::network_map::build_graph`), and [`super::filter`] what of it
//! the user wants to see.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use kyubi_core::map_view::{Link, Pass, reached, size_with};
use kyubi_core::network_map::{
    AccountObs, Filter, NetworkGraph, NodeKind, NodeRef, ParentClaim, PersonObs, RoomObs,
    SpaceEdgeKind,
};
use kyubi_matrix::account::avatars::{AvatarKey, AvatarWant};
use kyubi_matrix::account::network_map::NetworkMapSnapshot;
use kyubi_matrix::account::rows::RoomKey;

use super::filter::{Chat, Choice, Drawn, Observed, PeopleLine, Spoken, graph_of};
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
    pub(super) choice: Choice,
    /// Whether a space's size counts the members of its rooms.
    pub(super) space_rooms: bool,
    /// Whether every account has told what it knows.
    pub(super) whole: bool,
}

/// A graph, and what is looked up in it while it is drawn.
pub(super) struct Built {
    pub(super) graph: NetworkGraph,
    /// Lines between two people.
    pub(super) lines: Vec<PeopleLine>,
    /// The direct chats that are such lines, by room.
    pub(super) chats: BTreeMap<u64, Chat>,
    pub(super) wiring: Wiring,
    /// The members each space's size counts.
    pub(super) space_sizes: HashMap<u64, u64>,
    pub(super) room_kinds: HashMap<u64, NodeKind>,
    pub(super) outlines: Vec<(u64, Vec<NodeRef>)>,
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
            choice,
            space_rooms,
            whole,
        } = self;
        let mut people =
            Vec::with_capacity(told.iter().map(|t| t.snapshot.memberships.len()).sum());
        for account in &told {
            add_rooms(account, &mut rooms, &mut room_meta);
            add_people(account, &mut people);
        }
        let under = filter
            .account
            .and_then(|account| usize::try_from(account).ok());
        let directs = room_meta
            .iter()
            .filter(|(_, meta)| meta.is_direct(under) && !meta.is_space)
            .map(|(room, _)| *room)
            .collect();
        let talk = spoken(&told, &accounts);
        let mut seen = Observed {
            accounts,
            rooms,
            people,
            directs,
            talk,
        };
        let Drawn {
            graph,
            lines,
            chats,
        } = graph_of(&mut seen, &filter, &choice);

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
        let outlines = outlines(&graph);
        let space_sizes = space_sizes(&graph, space_rooms);
        let own: HashSet<u64> = seen.accounts.iter().map(|own| own.user_id).collect();
        let is_there = |room| room_kinds.contains_key(room) || chats.contains_key(room);
        let observed: HashSet<u64> = seen
            .people
            .iter()
            .filter(|seen| !own.contains(&seen.person) && is_there(&seen.room))
            .map(|seen| seen.person)
            .collect();
        let mut person_meta = HashMap::with_capacity(shown.len());
        for account in &told {
            // A picture is asked for in a room that its person is in.
            let rooms: HashMap<u64, RoomKey> = account
                .snapshot
                .rooms
                .iter()
                .map(|room| (room.shared_id, room.room_key))
                .collect();
            let mut met: HashMap<u64, RoomKey> = HashMap::with_capacity(shown.len());
            for seen in &account.snapshot.memberships {
                if let (true, Some(&room)) = (shown.contains(&seen.person), rooms.get(&seen.room)) {
                    met.entry(seen.person).or_insert(room);
                }
            }
            for person in &account.snapshot.people {
                if !shown.contains(&person.shared_id) {
                    continue;
                }
                let meta = person_meta
                    .entry(person.shared_id)
                    .or_insert_with(|| PersonMeta {
                        name: Arc::clone(&person.name),
                        colour_seed: person.colour_seed,
                        picture: None,
                    });
                if let (None, Some(avatar), Some(&room)) =
                    (meta.picture, person.avatar, met.get(&person.shared_id))
                {
                    meta.picture = Some((account.index, held(avatar, room)));
                }
            }
        }
        let between: Vec<_> = lines.iter().map(|line| line.ends).collect();
        Built {
            wiring: Wiring::of(&graph, &between),
            graph,
            lines,
            chats,
            space_sizes,
            room_kinds,
            outlines,
            observed_people: observed.len(),
            room_meta,
            person_meta,
            whole,
        }
    }
}

/// Who spoke with whom in which room. What two accounts see of one room is the
/// same messages, so the one counts that knows of more.
fn spoken(told: &[Told], accounts: &[AccountObs]) -> Vec<Spoken> {
    let own: HashMap<u64, u64> = accounts
        .iter()
        .map(|own| (own.user_id, own.account))
        .collect();
    let mut most: BTreeMap<(u64, [u64; 2]), u64> = BTreeMap::new();
    for account in told.iter().filter(|account| account.same_window) {
        for talk in &account.snapshot.talk {
            let messages = most.entry((talk.room, talk.people)).or_default();
            *messages = talk.messages.max(*messages);
        }
    }
    let node = |person| match own.get(&person) {
        Some(&id) => NodeRef {
            kind: NodeKind::Account,
            id,
        },
        None => NodeRef {
            kind: NodeKind::Person,
            id: person,
        },
    };
    most.into_iter()
        .map(|((room, people), messages)| Spoken {
            room,
            ends: people.map(node),
            messages,
        })
        .collect()
}

/// What lies in the outline of each space that has anything in it: the space,
/// the rooms and spaces in it, and what is in those.
fn outlines(graph: &NetworkGraph) -> Vec<(u64, Vec<NodeRef>)> {
    let places: Vec<NodeRef> = graph
        .nodes
        .iter()
        .filter(|node| matches!(node.kind, NodeKind::Room | NodeKind::Space))
        .map(|node| NodeRef {
            kind: node.kind,
            id: node.id,
        })
        .collect();
    let at: HashMap<u64, u32> = (0..).zip(&places).map(|(at, node)| (node.id, at)).collect();
    let links: Vec<Link> = graph
        .space_edges
        .iter()
        .filter_map(|edge| {
            Some(Link {
                from: *at.get(&edge.parent)?,
                to: *at.get(&edge.child)?,
            })
        })
        .collect();
    let all = vec![Pass::Through; places.len()];
    // No way down is longer than there are spaces.
    let spaces = places.iter().filter(|node| node.kind == NodeKind::Space);
    let steps = u32::try_from(spaces.count()).unwrap_or(u32::MAX);
    (0_u32..)
        .zip(&places)
        .filter(|(_, node)| node.kind == NodeKind::Space)
        .filter_map(|(space, node)| {
            let inside = reached(&all, &links, &[space], false, steps);
            let inside: Vec<NodeRef> = places
                .iter()
                .zip(inside)
                .filter_map(|(place, inside)| inside.then_some(*place))
                .collect();
            (inside.len() > 1).then_some((node.id, inside))
        })
        .collect()
}

/// The members each space counts: its own, and those of the rooms in it where
/// `with_rooms` says so.
fn space_sizes(graph: &NetworkGraph, with_rooms: bool) -> HashMap<u64, u64> {
    let of = |kind: NodeKind| graph.nodes.iter().filter(move |node| node.kind == kind);
    let rooms: HashMap<u64, u64> = of(NodeKind::Room).map(|r| (r.id, r.members)).collect();
    let mut parts: HashMap<u64, Vec<u64>> = HashMap::new();
    for edge in &graph.space_edges {
        if edge.kind == SpaceEdgeKind::Canonical
            && let Some(members) = rooms.get(&edge.child)
        {
            parts.entry(edge.parent).or_default().push(*members);
        }
    }
    of(NodeKind::Space)
        .map(|space| {
            let parts = parts.get(&space.id).map_or(&[][..], Vec::as_slice);
            (space.id, size_with(space.members, parts, with_rooms))
        })
        .collect()
}

fn number(index: usize) -> u64 {
    u64::try_from(index).unwrap_or(u64::MAX)
}

/// The picture of a node, which no server is asked for.
const fn held(avatar: AvatarKey, room: RoomKey) -> AvatarWant {
    AvatarWant {
        avatar,
        room: Some(room),
        asks: false,
    }
}

fn add_rooms(account: &Told, rooms: &mut Vec<RoomObs>, room_meta: &mut HashMap<u64, RoomMeta>) {
    for room in &account.snapshot.rooms {
        let meta = room_meta.entry(room.shared_id).or_default();
        if meta.name.is_empty() {
            meta.name.clone_from(&room.name);
            meta.colour_seed = room.colour_seed;
        }
        meta.is_space |= room.is_space;
        if room.is_direct {
            meta.direct_to.insert(account.index);
        }
        meta.encrypted |= room.encrypted;
        meta.seen_by_accounts.insert(account.index);
        if room.members_synced {
            meta.members_synced_by.insert(account.index);
        }
        meta.keys.insert(account.index, room.room_key);
        if let (None, Some(avatar)) = (meta.picture, room.avatar) {
            meta.picture = Some((account.index, held(avatar, room.room_key)));
        }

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

#[cfg(test)]
mod tests {
    use kyubi_matrix::account::network_map::NetworkTalk;

    use super::*;

    /// Two accounts in one room read the same messages, so they count once.
    /// Counts of another window don't count.
    #[test]
    fn what_two_accounts_read_counts_once() {
        let told = |index, same_window, messages| Told {
            index,
            same_window,
            snapshot: Arc::new(NetworkMapSnapshot {
                talk: vec![NetworkTalk {
                    room: 20,
                    people: [501, 900],
                    messages,
                }],
                ..NetworkMapSnapshot::default()
            }),
        };
        let own = [AccountObs {
            account: 0,
            user_id: 900,
        }];
        let said = spoken(
            &[told(0, true, 3), told(1, true, 5), told(2, false, 9)],
            &own,
        );
        let ends = [(NodeKind::Person, 501), (NodeKind::Account, 0)];
        let one = Spoken {
            room: 20,
            ends: ends.map(|(kind, id)| NodeRef { kind, id }),
            messages: 5,
        };
        assert_eq!(said, [one]);
    }
}
