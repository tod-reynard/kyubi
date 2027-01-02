// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of component 248 (CH-1 to CH-7): `space_rows` and
//! `kept_next` of `kyubi_core::space_list` against D1440's sentences, read
//! from the record and the prose of verification.md §248 and not from the
//! specification functions (D77). The reference asks of each room by itself
//! whether it has a row and at which place, and sorts.

use std::collections::BTreeSet;

use kyubi_core::room_list::Membership;
use kyubi_core::space_list::{HeldRoom, ListRow, Source, kept_next, space_rows};
use proptest::prelude::*;

const MEMBERSHIPS: [Option<Membership>; 6] = [
    None,
    Some(Membership::Joined),
    Some(Membership::Left),
    Some(Membership::Invited),
    Some(Membership::Knocked),
    Some(Membership::Banned),
];

/// Fails to build when a membership is added that the list lacks.
const fn listed(membership: Option<Membership>) -> usize {
    match membership {
        None => 0,
        Some(Membership::Joined) => 1,
        Some(Membership::Left) => 2,
        Some(Membership::Invited) => 3,
        Some(Membership::Knocked) => 4,
        Some(Membership::Banned) => 5,
    }
}

/// What is known of a space.
#[derive(Clone, Debug)]
struct Case {
    named: Option<Vec<u64>>,
    space: usize,
    held: Vec<(u64, usize)>,
    paged: Vec<u64>,
    kept: Vec<u64>,
    whole: bool,
}

type Rows = Vec<(u64, &'static str)>;

fn source(from: Source) -> &'static str {
    match from {
        Source::Own => "own",
        Source::Page => "page",
        Source::Kept => "kept",
    }
}

fn plain(rows: &[ListRow]) -> Rows {
    let rows = rows.iter().map(|row| (row.room, source(row.from)));
    rows.collect()
}

impl Case {
    fn answer(&self) -> (Rows, usize) {
        let held: Vec<HeldRoom> = (self.held.iter())
            .filter_map(|(room, membership)| {
                Some(HeldRoom {
                    room: *room,
                    membership: MEMBERSHIPS[*membership]?,
                })
            })
            .collect();
        let list = space_rows(
            self.named.as_deref(),
            MEMBERSHIPS[self.space],
            &held,
            &self.paged,
            &self.kept,
            self.whole,
        );
        (plain(&list.rows), list.waiting)
    }

    /// The space's own state says which rooms are in it only while the
    /// account is in the space.
    fn state(&self) -> Option<&[u64]> {
        let counts = self.space == listed(Some(Membership::Joined));
        self.named.as_deref().filter(|_| counts)
    }

    fn joined(&self, room: u64) -> bool {
        let known = self.held.iter().filter(|(_, m)| *m != listed(None));
        let first = known.clone().find(|(held, _)| *held == room);
        first.is_some_and(|(_, m)| *m == listed(Some(Membership::Joined)))
    }

    fn expected(&self) -> (Rows, usize) {
        let at = |list: &[u64], room| list.iter().position(|other| *other == room);
        let state = self.state();
        let rooms: BTreeSet<u64> = [self.named.as_deref().unwrap_or_default()]
            .into_iter()
            .chain([&*self.paged, &*self.kept])
            .flatten()
            .copied()
            .collect();
        let mut rows = Vec::new();
        let mut waiting = 0;
        for room in rooms {
            let named = state.and_then(|state| at(state, room));
            let (paged, kept) = (at(&self.paged, room), at(&self.kept, room));
            let still_kept = !self.whole && kept.is_some() && (state.is_none() || named.is_some());
            let from = if self.joined(room) {
                "own"
            } else if paged.is_some() {
                "page"
            } else {
                "kept"
            };
            if paged.is_some() || named.is_some() && self.joined(room) || still_kept {
                let place = (named.map(|n| (0, n)))
                    .or(paged.map(|n| (1, n)))
                    .or(kept.map(|n| (2, n)));
                rows.push((place, room, from));
            } else if named.is_some() && !self.whole {
                waiting += 1;
            }
        }
        rows.sort_unstable();
        let rows = rows.into_iter().map(|(_, room, from)| (room, from));
        (rows.collect(), waiting)
    }
}

/// Every list of up to three of two rooms.
fn lists() -> Vec<Vec<u64>> {
    let mut lists = vec![Vec::new()];
    for length in 1..=3_u32 {
        for bits in 0..1_u64 << length {
            lists.push((0..length).map(|at| bits >> at & 1).collect());
        }
    }
    lists
}

/// Every space that two rooms are said to be in, by whatever said it, with
/// every membership of the account.
#[test]
fn every_small_space_is_listed_as_designed() {
    for (at, membership) in MEMBERSHIPS.into_iter().enumerate() {
        assert_eq!(listed(membership), at);
    }
    let states: Vec<Option<Vec<u64>>> = std::iter::once(None)
        .chain(lists().into_iter().map(Some))
        .collect();
    for named in states {
        for space in 0..MEMBERSHIPS.len() {
            for (first, second) in (0..36).map(|both| (both / 6, both % 6)) {
                for paged in lists() {
                    for kept in lists() {
                        for whole in [false, true] {
                            let case = Case {
                                named: named.clone(),
                                space,
                                held: vec![(0, first), (1, second)],
                                paged: paged.clone(),
                                kept: kept.clone(),
                                whole,
                            };
                            assert_eq!(case.answer(), case.expected(), "{case:?}");
                        }
                    }
                }
            }
        }
    }
}

fn rooms() -> impl Strategy<Value = Vec<u64>> {
    prop::collection::vec(0..12_u64, 0..12)
}

prop_compose! {
    fn cases()(
        named in prop::option::weighted(0.85, rooms()),
        joined in any::<bool>(),
        other in 0..MEMBERSHIPS.len(),
        held in prop::collection::vec((0..12_u64, 0..MEMBERSHIPS.len()), 0..12),
        paged in rooms(),
        kept in rooms(),
        whole in any::<bool>(),
    ) -> Case {
        let space = if joined { 1 } else { other };
        Case { named, space, held, paged, kept, whole }
    }
}

proptest! {
    /// Longer lists, and a client that says two things of one room.
    #[test]
    fn a_space_is_listed_as_designed(case in cases()) {
        prop_assert_eq!(case.answer(), case.expected());
    }

    /// While the space's state counts, a page moves no row and takes none
    /// away, and the last one takes only what was kept and it left out.
    #[test]
    fn a_page_moves_no_row(mut case in cases(), pages in prop::collection::vec(rooms(), 1..4)) {
        case.space = listed(Some(Membership::Joined));
        case.named.get_or_insert_default();
        (case.paged, case.whole) = (Vec::new(), false);
        let last = pages.len() - 1;
        for (at, page) in pages.into_iter().enumerate() {
            let (before, waited) = case.answer();
            case.paged.extend(page);
            case.whole = at == last;
            let (after, waits) = case.answer();
            let stay: Vec<u64> = (after.iter().map(|row| row.0))
                .filter(|room| before.iter().any(|row| row.0 == *room))
                .collect();
            let stood: Vec<u64> = (before.iter())
                .filter(|(room, from)| {
                    !case.whole || *from != "kept" || case.paged.contains(room)
                })
                .map(|row| row.0)
                .collect();
            prop_assert_eq!(stay, stood);
            prop_assert!(waits <= waited);
        }
    }

    /// What is kept: what the pages listed, then what was kept before and
    /// they haven't come to, each once, and no more than `most`. In the end
    /// it is what one page with all of the answer would have kept.
    #[test]
    fn the_answer_is_kept_as_it_came(
        pages in prop::collection::vec(rooms(), 1..4),
        kept in rooms(),
        most in 0..16_usize,
    ) {
        let mut paged = Vec::new();
        let last = pages.len() - 1;
        for (at, page) in pages.into_iter().enumerate() {
            paged.extend(page);
            let whole = at == last;
            let (mut wanted, mut seen) = (Vec::new(), BTreeSet::new());
            for room in &paged {
                if seen.insert(*room) {
                    wanted.push((*room, "page"));
                }
            }
            for room in kept.iter().filter(|_| !whole) {
                if seen.insert(*room) {
                    wanted.push((*room, "kept"));
                }
            }
            wanted.truncate(most);
            prop_assert_eq!(plain(&kept_next(&paged, &kept, whole, most)), wanted);
        }
        let at_once = kept_next(&paged, &[], true, most);
        prop_assert_eq!(plain(&kept_next(&paged, &kept, true, most)), plain(&at_once));
    }
}
