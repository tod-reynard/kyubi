// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the members view's order and filter in `kyubi_core::members`
//! (component 38 of verification.md, MB-1 to MB-7), kept in the shell that
//! will consume it because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! They check that the specification says what was meant, against a rule
//! written apart with the standard library: a stable sort by a key, and a
//! search over the name's windows.

use std::cmp::Reverse;

use kyubi_core::members::{MemberSeen, member_order, selection_after};

fn member(creator: bool, power: i64, name: &[u32]) -> MemberSeen {
    MemberSeen {
        creator,
        power,
        name: name.to_vec(),
    }
}

/// The rule's key: creators first, then the higher power level, a creator's
/// not read, then a member with a name before one without, then the name.
fn key(member: &MemberSeen) -> (Reverse<bool>, Reverse<i64>, bool, &[u32]) {
    let power = if member.creator { 0 } else { member.power };
    (
        Reverse(member.creator),
        Reverse(power),
        member.name.is_empty(),
        &member.name,
    )
}

/// Whether the filter's text stands in the name.
fn stands_in(name: &[u32], filter: &[u32]) -> bool {
    filter.is_empty() || name.windows(filter.len()).any(|window| window == filter)
}

/// The list by the rule written apart: the places the filter keeps, sorted
/// by the key, places with one key in the order given.
fn wanted(members: &[MemberSeen], filter: &[u32]) -> Vec<usize> {
    let mut places: Vec<usize> = (0..members.len())
        .filter(|&place| stands_in(&members[place].name, filter))
        .collect();
    places.sort_by(|&a, &b| key(&members[a]).cmp(&key(&members[b])));
    places
}

/// Every kind of member the lists below are built from.
fn kinds() -> Vec<MemberSeen> {
    let names: [&[u32]; 6] = [&[], &[1], &[1, 1], &[1, 2], &[2], &[2, 1]];
    let mut all = Vec::new();
    for creator in [false, true] {
        for power in [-1, 0, 50, 100] {
            for name in names {
                all.push(member(creator, power, name));
            }
        }
    }
    all
}

const FILTERS: [&[u32]; 6] = [&[], &[1], &[2], &[1, 2], &[2, 1, 1], &[3]];

/// MB-1 to MB-3, MB-5: every list of up to three members of forty-eight
/// kinds, under six filters, is the list the rule written apart gives.
#[test]
fn the_list_is_the_rules() {
    let kinds = kinds();
    let copy = |m: &MemberSeen| member(m.creator, m.power, &m.name);
    let mut lists: Vec<Vec<MemberSeen>> = vec![Vec::new()];
    for a in &kinds {
        lists.push(vec![copy(a)]);
        for b in &kinds {
            lists.push(vec![copy(a), copy(b)]);
        }
    }
    for a in kinds.iter().step_by(5) {
        for b in &kinds {
            for c in &kinds {
                lists.push(vec![copy(a), copy(b), copy(c)]);
            }
        }
    }
    for members in &lists {
        for filter in FILTERS {
            assert_eq!(
                member_order(members, filter),
                wanted(members, filter),
                "{members:?} under {filter:?}"
            );
        }
    }
}

/// MB-1, MB-2: the filter keeps exactly the members it matches, each once,
/// and without a filter the list is a permutation of the members.
#[test]
fn the_filter_keeps_exactly_its_matches() {
    let members = kinds();
    for filter in FILTERS {
        let shown = member_order(&members, filter);
        for (place, member) in members.iter().enumerate() {
            let listed = shown.iter().filter(|&&p| p == place).count();
            let matched = stands_in(&member.name, filter);
            assert_eq!(
                listed,
                usize::from(matched),
                "place {place} under {filter:?}"
            );
        }
    }
    let mut all = member_order(&members, &[]);
    all.sort_unstable();
    assert_eq!(all, (0..members.len()).collect::<Vec<_>>());
    // A member without a name matches the empty filter alone.
    let unnamed = [member(false, 0, &[])];
    assert_eq!(member_order(&unnamed, &[]), [0]);
    let none: [usize; 0] = [];
    assert_eq!(member_order(&unnamed, &[1]), none);
}

/// MB-3: the rule's cases. A creator comes first whatever the power
/// levels say; power decides before names; a member without a name comes
/// last among its equals; members the rule does not tell apart keep their
/// order.
#[test]
fn creators_then_power_then_name() {
    let members = [
        member(false, 100, &[2]),
        member(false, 0, &[1]),
        member(true, -5, &[3]),
        member(false, 100, &[]),
        member(false, 100, &[1, 9]),
        member(true, 1000, &[1]),
        member(false, 100, &[1]),
        member(false, 0, &[1]),
        member(false, i64::MIN, &[1]),
        member(false, i64::MAX, &[9]),
    ];
    assert_eq!(member_order(&members, &[]), [5, 2, 9, 6, 4, 0, 3, 1, 7, 8]);
    // A shorter name comes before a longer one that starts with it.
    let names = [member(false, 0, &[1, 2]), member(false, 0, &[1])];
    assert_eq!(member_order(&names, &[]), [1, 0]);
}

/// MB-6: a filter does not reorder. The list under a filter is the list
/// without one with the places the filter drops taken out.
#[test]
fn a_filter_keeps_the_order() {
    let members = kinds();
    let all = member_order(&members, &[]);
    for filter in FILTERS {
        let kept: Vec<usize> = all
            .iter()
            .copied()
            .filter(|&place| stands_in(&members[place].name, filter))
            .collect();
        assert_eq!(member_order(&members, filter), kept, "{filter:?}");
    }
}

/// A room of 150,000 members is put in order while the user waits (B1030):
/// a sort that passes over the list for each member takes minutes here, and
/// this one a second or two unoptimized. The names come in no order, many of
/// them more than once.
#[test]
fn a_very_large_room_is_put_in_order_soon() {
    let members: Vec<MemberSeen> = (0..150_000_u32)
        .map(|i| {
            let mixed = i.wrapping_mul(2_654_435_761);
            let name = [mixed % 26, (mixed >> 8) % 26, (mixed >> 16) % 26];
            member(i == 77_777, i64::from(mixed % 1000 == 0) * 50, &name)
        })
        .collect();
    let begun = std::time::Instant::now();
    let shown = member_order(&members, &[]);
    let took = begun.elapsed();
    assert_eq!(shown, wanted(&members, &[]));
    println!("150,000 members in {took:?}");
    assert!(took < std::time::Duration::from_secs(20), "{took:?}");
}

/// Every list of up to `max` keys out of `keys`, the empty one first.
fn key_lists(keys: &[u64], max: usize) -> Vec<Vec<u64>> {
    let mut all: Vec<Vec<u64>> = vec![Vec::new()];
    let mut last: Vec<Vec<u64>> = vec![Vec::new()];
    for _ in 0..max {
        let mut next = Vec::new();
        for list in &last {
            for key in keys {
                let mut longer = list.clone();
                longer.push(*key);
                next.push(longer);
            }
        }
        all.extend(next.iter().cloned());
        last = next;
    }
    all
}

/// MB-8, written by neither Verus role (D77) from ui-and-keyboard.md's
/// members view ("the selection stays on its member while the list changes
/// and is dropped when the member is no longer listed") and the owner's
/// answer to Q250 (nothing else is selected in its stead): every list of up
/// to four keys out of three against no selection, each of the three keys
/// and a key never listed, by the standard library's search. A member's key
/// is the actor's interned key, one per member, so a list that holds a key
/// twice is not one the view draws; for those lists the answer is only
/// checked to be a place that holds the selected key.
#[test]
fn mb8_the_selection_stays_on_its_member_or_is_dropped() {
    let selections = [None, Some(1), Some(2), Some(3), Some(4)];
    let mut found = 0;
    for listed in key_lists(&[1, 2, 3], 4) {
        let unique = listed
            .iter()
            .enumerate()
            .all(|(at, key)| !listed[..at].contains(key));
        for selected in selections {
            let answer = selection_after(&listed, selected);
            let Some(key) = selected else {
                assert_eq!(answer, None, "{listed:?}: nothing selected stays so");
                continue;
            };
            let place = listed.iter().position(|&listed_key| listed_key == key);
            match (place, answer) {
                (None, answer) => {
                    assert_eq!(answer, None, "{listed:?} {key}: dropped");
                }
                (Some(place), Some(at)) => {
                    found += 1;
                    assert_eq!(listed.get(at), Some(&key), "{listed:?} {key}");
                    if unique {
                        assert_eq!(at, place, "{listed:?} {key}");
                    }
                }
                (Some(_), None) => panic!("{listed:?} {key}: a listed member lost"),
            }
        }
    }
    // 121 lists, each key a list holds selected once: 3 + 15 + 57 + 195.
    assert_eq!(found, 270);
}

/// MB-8's situations from the design: a new list that moves the member,
/// another membership or a filter that hides it, and a filter cleared
/// after it dropped the selection, which does not bring it back (Q250 (2)).
#[test]
fn mb8_the_designs_cases() {
    // The member moves: the selection follows it to its new place.
    assert_eq!(selection_after(&[3, 7, 5], Some(7)), Some(1));
    assert_eq!(selection_after(&[5, 9, 3, 7], Some(7)), Some(3));
    assert_eq!(selection_after(&[7], Some(7)), Some(0));
    // A filter or another membership hides it: nothing is selected, not a
    // neighbour and not the first member.
    assert_eq!(selection_after(&[3, 5], Some(7)), None);
    assert_eq!(selection_after(&[], Some(7)), None);
    // The filter cleared: the view asks with what it holds, nothing.
    assert_eq!(selection_after(&[3, 7, 5], None), None);
    // The key's whole value counts, the largest included.
    assert_eq!(selection_after(&[0, u64::MAX], Some(u64::MAX)), Some(1));
    assert_eq!(selection_after(&[u64::MAX - 1], Some(u64::MAX)), None);
}
