// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the navigator's room tree (component 41 of verification.md,
//! RT-1 to RT-12), from the shell that draws it, by neither Verus role
//! ([D77](../../../../docs/architecture.md#decision-records)). Random space
//! graphs, loops and spaces that hold themselves included, are drawn by a
//! recursive reference written from ui-and-keyboard.md and D38: a room
//! stands under each open space that holds it, a subspace in the first
//! place it gets. What a room is held by is worked out here as a closure
//! over pairs, not by a search from the room.

use std::collections::BTreeSet;

use kyubi_core::room_list::Tab;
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
}

impl Account<'_> {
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
        let account = Account { root, rooms: &rooms, within: pairs(&spaces), closed: &closed };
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

    /// RT-8, RT-9 and RT-10.
    #[test]
    fn showing_a_room_finds_its_tab_and_opens_what_hides_it(
        browsed in proptest::option::of(0..SPACES),
        tabs in some(SPACES),
        shown in 0..ROOMS,
        spaces in spaces(),
        closed in some(SPACES),
    ) {
        let holds = holds(&spaces);
        let listed = graph(&spaces);
        let held = |space: &u64| holds.contains(&(*space, shown));
        let expected = if tabs.contains(&shown) {
            Some(shown)
        } else {
            browsed.filter(held).or_else(|| tabs.iter().copied().find(held))
        };
        let from = browsed.map_or(Tab::Outside, Tab::Space);
        let tab = match reveal_tab(from, &tabs, shown, &listed) {
            Tab::Outside => None,
            Tab::Space(space) => Some(space),
        };
        prop_assert_eq!(tab, expected);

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
