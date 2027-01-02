// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the navigator's room tree (component 41 of verification.md,
//! RT-1 to RT-13) and of the orders of its rooms (component 70, RO-1 to
//! RO-8), from the shell that draws it, by neither Verus role
//! ([D77](../../../../docs/architecture.md#decision-records)). Random space
//! graphs, loops and spaces that hold themselves included, are drawn by a
//! recursive reference written from ui-and-keyboard.md and D38: a room
//! stands under each open space that holds it, a subspace in the first
//! place it gets. What a room is held by is worked out here as a closure
//! over pairs, not by a search from the room.

use std::collections::BTreeSet;

use kyubi_core::room_list::Tab;
use kyubi_core::room_order::{
    LatestNames, LatestSays, LatestTips, NamedRoom, RoomOrder, WriteScope, latest_names,
    next_order, ordered_rows, tip_shows, write_scope,
};
use kyubi_core::room_tree::{
    Presence, SpaceChildren, TreeRoom, opened_for, presence, reveal_tab, tree_rows,
};
use proptest::prelude::*;

/// The rooms of the account; those below [`SPACES`] are spaces.
const ROOMS: u64 = 9;
const SPACES: u64 = 5;

/// A row: the room, its depth, whether it is open, and its parent.
type Row = (u64, usize, bool, Option<u64>);

const fn room(key: u64) -> TreeRoom {
    TreeRoom {
        room: key,
        space: key < SPACES,
    }
}

/// What the reference draws from.
struct Account<'a> {
    root: Option<u64>,
    rooms: &'a [u64],
    /// Each space with a room directly in it.
    within: BTreeSet<(u64, u64)>,
    closed: &'a [u64],
    /// The order, as D175 puts it.
    order: RoomOrder,
    names: &'a [String],
    /// What each space lists, in its order.
    lists: &'a [(u64, Vec<u64>)],
}

impl Account<'_> {
    /// Sorts what stands directly under `parent`: by name, or as the space
    /// lists it. Entries that compare equal, or that the space does not
    /// list, keep the order they came in, the latter last.
    fn sort(&self, entries: &mut [u64], parent: Option<u64>) {
        match self.order {
            RoomOrder::Recent => {}
            RoomOrder::Name => entries.sort_by_key(|key| self.name(*key)),
            RoomOrder::Space => {
                let list = self.lists.iter().find(|(space, _)| Some(*space) == parent);
                if let Some((_, list)) = list {
                    entries.sort_by_key(|key| {
                        list.iter().position(|k| k == key).unwrap_or(usize::MAX)
                    });
                }
            }
        }
    }

    fn name(&self, key: u64) -> String {
        usize::try_from(key)
            .ok()
            .and_then(|at| self.names.get(at))
            .cloned()
            .unwrap_or_default()
    }

    /// Draws `entries` at `depth` under `parent`, the rooms first, and
    /// below each open space what it holds.
    fn draw(
        &self,
        entries: &[u64],
        parent: Option<u64>,
        depth: usize,
        placed: &mut BTreeSet<u64>,
        rows: &mut Vec<Row>,
    ) {
        let mut entries = entries.to_vec();
        self.sort(&mut entries, parent.or(self.root));
        let (spaces, plain): (Vec<u64>, Vec<u64>) = entries.iter().partition(|key| **key < SPACES);
        rows.extend(plain.iter().map(|key| (*key, depth, false, parent)));
        placed.extend(&spaces);
        for space in spaces {
            let open = !self.closed.contains(&space);
            rows.push((space, depth, open, parent));
            if open {
                let held: Vec<u64> = self
                    .rooms
                    .iter()
                    .copied()
                    .filter(|key| {
                        self.within.contains(&(space, *key))
                            && self.root != Some(*key)
                            && !placed.contains(key)
                    })
                    .collect();
                self.draw(&held, Some(space), depth + 1, placed, rows);
            }
        }
    }
}

fn pairs(spaces: &[(u64, Vec<u64>)]) -> BTreeSet<(u64, u64)> {
    spaces
        .iter()
        .flat_map(|(space, held)| held.iter().map(|key| (*space, *key)))
        .collect()
}

/// Every pair of a space and a room it holds through any number of
/// subspaces, but for a space and itself.
fn holds(spaces: &[(u64, Vec<u64>)]) -> BTreeSet<(u64, u64)> {
    let mut pairs = pairs(spaces);
    for through in 0..ROOMS {
        for above in 0..ROOMS {
            for below in 0..ROOMS {
                if pairs.contains(&(above, through)) && pairs.contains(&(through, below)) {
                    pairs.insert((above, below));
                }
            }
        }
    }
    pairs.retain(|(above, below)| above != below);
    pairs
}

fn graph(spaces: &[(u64, Vec<u64>)]) -> Vec<SpaceChildren> {
    spaces
        .iter()
        .map(|(space, held)| SpaceChildren {
            space: *space,
            children: held.clone(),
        })
        .collect()
}

/// Some of the keys below `n`, each at most once, in any order.
fn some(n: u64) -> impl Strategy<Value = Vec<u64>> {
    proptest::sample::subsequence(
        (0..n).collect::<Vec<_>>(),
        0..=usize::try_from(n).unwrap_or(0),
    )
    .prop_shuffle()
}

/// The spaces with their children, keys the account has not joined among
/// them.
fn spaces() -> impl Strategy<Value = Vec<(u64, Vec<u64>)>> {
    proptest::collection::vec(some(ROOMS + 2), usize::try_from(SPACES).unwrap_or(0))
        .prop_map(|held| (0..SPACES).zip(held).collect())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4000))]

    /// RT-1 to RT-6.
    #[test]
    fn the_tree_is_the_references(
        root in proptest::option::of(0..SPACES),
        top in some(ROOMS),
        rooms in some(ROOMS),
        spaces in spaces(),
        closed in some(SPACES),
    ) {
        let account = Account {
            root,
            rooms: &rooms,
            within: pairs(&spaces),
            closed: &closed,
            order: RoomOrder::Recent,
            names: &[],
            lists: &spaces,
        };
        let top: Vec<u64> = top.into_iter().filter(|key| root != Some(*key)).collect();
        let mut expected = Vec::new();
        // A tab's own spaces all have their places before any is opened.
        account.draw(&top, None, 0, &mut BTreeSet::new(), &mut expected);

        let given: Vec<TreeRoom> = root.into_iter().chain(top.iter().copied()).map(room).collect();
        let all: Vec<TreeRoom> = rooms.iter().copied().map(room).collect();
        let rows: Vec<Row> = tree_rows(root, &given, &all, &graph(&spaces), &closed)
            .iter()
            .map(|row| (row.room, row.depth, row.open, row.parent))
            .collect();
        prop_assert_eq!(rows, expected);
    }

    /// RO-1 to RO-6: under every order the rows are the reference's, and
    /// the same rooms as under the recent one.
    #[test]
    fn every_order_is_the_references(
        root in proptest::option::of(0..SPACES),
        top in some(ROOMS),
        rooms in some(ROOMS),
        spaces in spaces(),
        closed in some(SPACES),
        names in proptest::collection::vec("[ab]{0,2}", usize::try_from(ROOMS).unwrap_or(0)),
    ) {
        let top: Vec<u64> = top.into_iter().filter(|key| root != Some(*key)).collect();
        let named = |key: &u64| NamedRoom {
            room: *key,
            space: *key < SPACES,
            name: usize::try_from(*key)
                .ok()
                .and_then(|at| names.get(at))
                .map_or_else(Vec::new, |name| name.chars().map(u32::from).collect()),
        };
        let given: Vec<NamedRoom> = root.iter().chain(&top).map(named).collect();
        let all: Vec<NamedRoom> = rooms.iter().map(named).collect();
        let mut shown = Vec::new();
        for order in [RoomOrder::Recent, RoomOrder::Name, RoomOrder::Space] {
            let account = Account {
                root,
                rooms: &rooms,
                within: pairs(&spaces),
                closed: &closed,
                order,
                names: &names,
                lists: &spaces,
            };
            let mut expected = Vec::new();
            account.draw(&top, None, 0, &mut BTreeSet::new(), &mut expected);
            let rows: Vec<Row> =
                ordered_rows(order, root, &given, &all, &graph(&spaces), &closed)
                    .iter()
                    .map(|row| (row.room, row.depth, row.open, row.parent))
                    .collect();
            prop_assert_eq!(&rows, &expected);
            shown.push(rows.iter().map(|row| row.0).collect::<BTreeSet<u64>>());
        }
        prop_assert!(shown.windows(2).all(|two| two[0] == two[1]));
    }

    /// RT-8, RT-9 and RT-10.
    #[test]
    fn showing_a_room_finds_its_tab_and_opens_what_hides_it(
        browsed in proptest::option::of(0..SPACES),
        tabs in some(SPACES),
        shown in 0..ROOMS,
        spaces in spaces(),
        closed in some(SPACES),
        from_direct in any::<bool>(),
        direct in any::<bool>(),
    ) {
        let holds = holds(&spaces);
        let listed = graph(&spaces);
        let held = |space: &u64| holds.contains(&(*space, shown));
        let expected = if tabs.contains(&shown) {
            Some(shown)
        } else {
            browsed.filter(held).or_else(|| tabs.iter().copied().find(held))
        };
        // RT-13: a direct chat stays on the tab of direct messages when
        // that is browsed, and goes there when no space's tab shows it.
        let pinned = if from_direct { Tab::Direct } else { Tab::Outside };
        let from = browsed.map_or(pinned, Tab::Space);
        let found = reveal_tab(from, &tabs, shown, &listed, direct);
        if direct && from == Tab::Direct && !tabs.contains(&shown) {
            prop_assert!(found == Tab::Direct);
            return Ok(());
        }
        let elsewhere = if direct { Tab::Direct } else { Tab::Outside };
        prop_assert!(found == expected.map_or(elsewhere, Tab::Space));
        let tab = expected;

        let left: Vec<u64> = closed.iter().copied().filter(|space| !held(space)).collect();
        let opened = opened_for(&closed, shown, &listed);
        prop_assert_eq!(&opened, &left);

        // Its row is there, unless it is the tab itself. The tab's own
        // entries are what its space holds directly.
        if let Some(root) = tab.filter(|root| *root != shown) {
            let all: Vec<TreeRoom> = (0..ROOMS).map(room).collect();
            let top: Vec<TreeRoom> = all
                .iter()
                .copied()
                .filter(|entry| pairs(&spaces).contains(&(root, entry.room)))
                .collect();
            let rows = tree_rows(Some(root), &top, &all, &listed, &opened);
            prop_assert!(rows.iter().any(|row| row.room == shown));
        }
    }

    /// RT-11.
    #[test]
    fn a_key_is_as_visible_as_its_most_visible_panel(
        panels in proptest::collection::vec((0..3_u64, any::<bool>()), 0..6),
        key in 0..3_u64,
    ) {
        let seen = panels.iter().filter(|(of, _)| *of == key).map(|(_, on)| *on).max();
        let mark = presence(&panels, key);
        let expected = match seen {
            None => Presence::None,
            Some(true) => Presence::Visible,
            Some(false) => Presence::Background,
        };
        prop_assert!(mark == expected);
    }
}

/// RO-7: the button goes round the three orders.
#[test]
fn the_next_order_goes_round() {
    let mut order = RoomOrder::Recent;
    for expected in [RoomOrder::Name, RoomOrder::Space, RoomOrder::Recent] {
        order = next_order(order);
        assert_eq!(order, expected);
    }
}

/// RO-8: a change goes to the account's file only where that sets it.
#[test]
fn a_change_goes_where_the_setting_is() {
    for profile in [false, true] {
        assert_eq!(write_scope(true, profile), WriteScope::Account);
        assert_eq!(write_scope(false, profile), WriteScope::Profile);
    }
}

/// RO-9: the line under a room's name names whom D452 says, over every
/// kind of latest message.
#[test]
fn a_latest_message_names_whom_d452_says() {
    use LatestSays::{Emote, Happening, Invitation, Message};

    for says in [Message, Emote, Happening, Invitation] {
        // A new kind does not compile until it has a place here; it needs
        // one in the list above too.
        let expected = match says {
            // "name: message".
            Message => LatestNames::Before,
            // An emote, and what is told of a person, begin with the name.
            Emote | Happening => LatestNames::Begins,
            // An invitation says only that.
            Invitation => LatestNames::Nobody,
        };
        assert!(latest_names(says) == expected, "kind {}", says as u8);
    }
}

/// RO-10: a tooltip says what D1404 says, for every setting and row.
#[test]
fn a_tooltip_shows_a_message_where_d1404_says() {
    for (tips, beside_a_line, beside_a_name) in [
        (LatestTips::Always, true, true),
        // No message that the list keeps off the screen.
        (LatestTips::AsRows, true, false),
        (LatestTips::Never, false, false),
    ] {
        assert_eq!(tip_shows(tips, true), beside_a_line, "{tips:?}");
        assert_eq!(tip_shows(tips, false), beside_a_name, "{tips:?}");
    }
}
