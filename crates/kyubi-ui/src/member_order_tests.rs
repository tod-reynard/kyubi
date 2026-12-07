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

use kyubi_core::members::{MemberSeen, member_order};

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
