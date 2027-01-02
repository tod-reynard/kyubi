// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Independent property test of `kyubi_core::member_lists` (component 212,
//! ML-1 to ML-7; D77, D1270, D1271), kept here because the verified core
//! holds no tests.
//!
//! Written from D1270, D1271, the prose of section 212 of verification.md
//! and the public signatures and doc comments, by a session that wrote
//! neither the spec nor the proof. Tested here, verified in `kyubi-core`.

use kyubi_core::member_lists::{Coverage, Holder, List, Reach, Room, coverage, of_room, to_fetch};
use proptest::prelude::*;

/// A room and, for each account that is in it, what its store holds.
#[derive(Clone, Debug)]
struct Stored {
    members: u64,
    lists: Vec<Option<List>>,
}

/// The accounts (by their reach) and the rooms on the map.
#[derive(Clone, Debug)]
struct World {
    accounts: Vec<Reach>,
    rooms: Vec<Stored>,
}

fn rank(coverage: Coverage) -> u8 {
    match coverage {
        Coverage::Partial => 0,
        Coverage::Outdated => 1,
        Coverage::Full => 2,
    }
}

/// ML-1 and ML-2 as the prose says them.
fn expected_coverage(list: List) -> u8 {
    if list.marked || (list.joined > 0 && list.known == list.joined) {
        2
    } else {
        u8::from(list.fetched)
    }
}

/// The accounts in a room, in account order.
fn holding(room: &Stored) -> Vec<(usize, List)> {
    room.lists
        .iter()
        .enumerate()
        .filter_map(|(account, list)| list.map(|list| (account, list)))
        .collect()
}

/// ML-5 to ML-7 as the prose says them.
fn expected_places(rooms: &[Room]) -> Vec<usize> {
    let of = |wanted: u8| -> Vec<usize> {
        let mut places: Vec<usize> = (0..rooms.len())
            .filter(|&i| rooms[i].can && rank(rooms[i].coverage) == wanted)
            .collect();
        places.sort_by_key(|&i| (rooms[i].members, i));
        places
    };
    let partial = of(0);
    if partial.is_empty() { of(1) } else { partial }
}

/// What the map holds of each room, checked, and the account to use.
fn survey(world: &World) -> Result<(Vec<Room>, Vec<Option<usize>>), String> {
    let mut rooms = Vec::new();
    let mut through = Vec::new();
    for stored in &world.rooms {
        let holding = holding(stored);
        let mut views = Vec::new();
        for &(account, list) in &holding {
            let held = coverage(list);
            if rank(held) != expected_coverage(list) {
                return Err("wrong coverage".into());
            }
            views.push(Holder {
                coverage: held,
                reach: world.accounts[account],
            });
        }
        let held = of_room(&views);
        // ML-3: the best that any holder has.
        let best = holding.iter().map(|&(_, l)| expected_coverage(l)).max();
        if rank(held.coverage) != best.unwrap_or(0) {
            return Err("room coverage is not the best one".into());
        }
        // ML-4: the first connected, else the first that will be again.
        let first = |wanted: fn(&Reach) -> bool| {
            holding
                .iter()
                .position(|&(a, _)| wanted(&world.accounts[a]))
        };
        let expected = if best == Some(2) {
            None
        } else {
            first(|r| matches!(r, Reach::Now)).or_else(|| first(|r| matches!(r, Reach::Later)))
        };
        if held.through != expected {
            return Err("fetched through the wrong holder".into());
        }
        through.push(held.through.map(|view| holding[view].0));
        rooms.push(Room {
            coverage: held.coverage,
            can: held.through.is_some(),
            members: stored.members,
        });
    }
    Ok((rooms, through))
}

/// Fetches what `body` says, round by round, until it says nothing.
fn check(mut world: World, body: impl Fn(&[Room]) -> Vec<usize>) -> Result<(), String> {
    let mut whole = vec![false; world.rooms.len()];
    // One round for the missing lists and one for the outdated ones.
    for _ in 0..3 {
        let (rooms, through) = survey(&world)?;
        let places = body(&rooms);
        let mut seen = vec![false; rooms.len()];
        for &place in &places {
            if std::mem::replace(&mut seen[place], true) {
                return Err("a room twice in one round".into());
            }
            if whole[place] {
                return Err("a whole room again".into());
            }
        }
        if places != expected_places(&rooms) {
            return Err("wrong rooms or wrong order".into());
        }
        if places.is_empty() {
            // Every room that somebody can fetch is whole.
            for (stored, room) in world.rooms.iter().zip(&rooms) {
                let can = holding(stored)
                    .iter()
                    .any(|&(a, _)| !matches!(world.accounts[a], Reach::Never));
                if can && rank(room.coverage) != 2 {
                    return Err("a room was left".into());
                }
            }
            return Ok(());
        }
        for place in places {
            let Some(account) = through[place] else {
                return Err("nobody to fetch through".into());
            };
            if matches!(world.accounts[account], Reach::Never) {
                return Err("through an account that cannot".into());
            }
            let stored = &mut world.rooms[place];
            let Some(list) = stored.lists[account].as_mut() else {
                return Err("through an account not in the room".into());
            };
            list.marked = true;
            list.fetched = true;
            list.known = list.joined;
            whole[place] = true;
        }
    }
    Err("it does not end".into())
}

fn list() -> impl Strategy<Value = List> {
    (any::<bool>(), any::<bool>(), 0..4u64, 0..4u64).prop_map(|(marked, fetched, known, joined)| {
        List {
            marked,
            fetched,
            known,
            joined,
        }
    })
}

fn reach() -> impl Strategy<Value = Reach> {
    prop_oneof![Just(Reach::Never), Just(Reach::Later), Just(Reach::Now)]
}

fn world() -> impl Strategy<Value = World> {
    (1..5usize).prop_flat_map(|count| {
        let room = (
            0..5u64,
            prop::collection::vec(prop::option::of(list()), count),
        )
            .prop_map(|(members, lists)| Stored { members, lists });
        (
            prop::collection::vec(reach(), count),
            prop::collection::vec(room, 0..12),
        )
            .prop_map(|(accounts, rooms)| World { accounts, rooms })
    })
}

fn any_room() -> impl Strategy<Value = Room> {
    (0..3u8, any::<bool>(), prop_oneof![0..4u64, Just(u64::MAX)]).prop_map(|(c, can, members)| {
        let coverage = match c {
            0 => Coverage::Partial,
            1 => Coverage::Outdated,
            _ => Coverage::Full,
        };
        Room {
            coverage,
            can,
            members,
        }
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    #[test]
    fn fetching_ends_with_whole_rooms(world in world()) {
        prop_assert_eq!(check(world, to_fetch), Ok(()));
    }

    // Also rooms that `of_room` never makes, such as whole and fetchable.
    #[test]
    fn any_rooms_are_chosen_and_ordered(rooms in prop::collection::vec(any_room(), 0..40)) {
        prop_assert_eq!(to_fetch(&rooms), expected_places(&rooms));
    }

    // The numbers of a real room are larger than those of the worlds above.
    #[test]
    fn coverage_of_any_numbers(marked: bool, fetched: bool, known: u64, joined: u64, same: bool) {
        let known = if same { joined } else { known };
        let list = List { marked, fetched, known, joined };
        prop_assert_eq!(rank(coverage(list)), expected_coverage(list));
    }
}

/// One room that one connected account holds a part of.
fn one_room() -> World {
    let list = List {
        marked: false,
        fetched: false,
        known: 1,
        joined: 3,
    };
    World {
        accounts: vec![Reach::Now],
        rooms: vec![Stored {
            members: 3,
            lists: vec![Some(list)],
        }],
    }
}

#[test]
fn a_room_fetched_twice_is_caught() {
    let wrong = |rooms: &[Room]| to_fetch(rooms).into_iter().flat_map(|p| [p, p]).collect();
    assert_eq!(
        check(one_room(), wrong),
        Err("a room twice in one round".into())
    );
}

#[test]
fn a_forgotten_list_is_caught() {
    // Takes every list for one that was never fetched.
    let wrong = |rooms: &[Room]| {
        let forgot: Vec<Room> = rooms
            .iter()
            .map(|r| Room {
                coverage: Coverage::Partial,
                can: true,
                members: r.members,
            })
            .collect();
        to_fetch(&forgot)
    };
    assert_eq!(check(one_room(), wrong), Err("a whole room again".into()));
}
