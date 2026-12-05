// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi-core::room_list` from the shell
//! ([verification.md](../../../docs/verification.md#property-tests-in-the-shell)):
//! the navigator's tabs and their rooms against a naive reading of D38
//! and of the tab filter the account actor builds from the SDK's space
//! filters, and the space-edit offer against the power-level rule of
//! accounts-and-crypto.md's "Spaces across accounts", written here
//! independently of the specs. RL-7 and RL-10 to RL-19, and SH-8 of
//! `kyubi-core::space`, which reads the same memberships.

use kyubi_core::layout::AcctRef;
use kyubi_core::room_list::{
    EditorFacts, Membership, RoomFacts, SpaceList, Tab, TabStep, first_editor, kept_tab,
    kept_tab_after, nav_tabs, next_editor, required_level, room_facts, space_edit_permit,
    space_editors, tab_entries, tab_lists,
};
use kyubi_core::space::{PreviewSource, preview_source};
use kyubi_core::timeline::DiffKind;

const BOOLS: [bool; 2] = [false, true];

/// One account's lists. Space 100 is top-level and holds room 1, room 2 and
/// subspace 110; space 200 is top-level and holds room 3 and, again, room
/// 2; subspace 110's list holds everything under it, room 4. Rooms 5 and 6
/// are in no space, and the account has left room 6 and room 3.
fn lists() -> Vec<SpaceList> {
    vec![
        SpaceList {
            space: 100,
            top_level: true,
            rooms: vec![1, 2, 110],
        },
        SpaceList {
            space: 200,
            top_level: true,
            rooms: vec![3, 2],
        },
        SpaceList {
            space: 110,
            top_level: false,
            rooms: vec![4],
        },
    ]
}

fn rooms() -> Vec<RoomFacts> {
    let room = |room, left, is_space| RoomFacts {
        room,
        left,
        is_space,
    };
    vec![
        room(5, false, false),
        room(1, false, false),
        room(100, false, true),
        room(2, false, false),
        room(110, false, true),
        room(3, true, false),
        room(4, false, false),
        room(6, true, false),
        room(200, false, true),
    ]
}

/// The rooms a tab's entries name, in order.
fn listed(tab: Tab) -> Vec<u64> {
    let rooms = rooms();
    tab_entries(tab, &rooms, &lists())
        .into_iter()
        .map(|place| rooms[place].room)
        .collect()
}

#[test]
fn rl10_the_pinned_tab_comes_first_then_the_spaces_in_order() {
    assert_eq!(nav_tabs(&[]), [Tab::Outside]);
    assert_eq!(
        nav_tabs(&[200, 100]),
        [Tab::Outside, Tab::Space(200), Tab::Space(100)]
    );
}

#[test]
fn rl11_the_pinned_tab_lists_rooms_outside_every_space() {
    // Room 5 alone: 6 was left, 4 is under a subspace, and no space is
    // listed there.
    assert_eq!(listed(Tab::Outside), [5]);
}

#[test]
fn rl12_a_space_tab_lists_its_direct_children() {
    // Space 100: its rooms and its subspace, not room 4 below the subspace.
    assert_eq!(listed(Tab::Space(100)), [1, 2, 110]);
    // Space 200: room 2 again (a room in several spaces appears under each),
    // and not room 3, which the account left.
    assert_eq!(listed(Tab::Space(200)), [2]);
    // A subspace is no tab of its own: its list is not a top-level one.
    assert_eq!(listed(Tab::Space(110)), [0_u64; 0]);
    // A space the actor reports nothing for lists nothing.
    assert_eq!(listed(Tab::Space(999)), [0_u64; 0]);
}

#[test]
fn rl11_rl12_rl13_entries_are_the_rooms_the_tab_lists() {
    let rooms = rooms();
    let lists = lists();
    for tab in [
        Tab::Outside,
        Tab::Space(100),
        Tab::Space(200),
        Tab::Space(110),
        Tab::Space(999),
    ] {
        // The actor's filter, read from `tab_filter`: not left, and for the
        // pinned tab no space and in no list, for a space's tab in the
        // space's level-0 list.
        let naive: Vec<usize> = rooms
            .iter()
            .enumerate()
            .filter(|(_, room)| {
                !room.left
                    && match tab {
                        Tab::Outside => {
                            !room.is_space && !lists.iter().any(|l| l.rooms.contains(&room.room))
                        }
                        Tab::Space(space) => lists.iter().any(|l| {
                            l.space == space && l.top_level && l.rooms.contains(&room.room)
                        }),
                    }
            })
            .map(|(place, _)| place)
            .collect();
        assert_eq!(tab_entries(tab, &rooms, &lists), naive, "{tab:?}");
        for (place, room) in rooms.iter().enumerate() {
            assert_eq!(
                tab_lists(tab, *room, &lists),
                naive.contains(&place),
                "{tab:?} {room:?}"
            );
        }
    }
}

#[test]
fn rl14_the_tab_of_a_space_that_is_gone_falls_back_to_the_pinned_tab() {
    assert_eq!(kept_tab(Tab::Space(100), &[200, 100]), Tab::Space(100));
    assert_eq!(kept_tab(Tab::Space(100), &[200]), Tab::Outside);
    assert_eq!(kept_tab(Tab::Space(100), &[]), Tab::Outside);
    assert_eq!(kept_tab(Tab::Outside, &[200]), Tab::Outside);
    // The answer is always one of the account's tabs.
    for spaces in [vec![], vec![200], vec![200, 100]] {
        for current in [Tab::Outside, Tab::Space(100), Tab::Space(200)] {
            assert!(nav_tabs(&spaces).contains(&kept_tab(current, &spaces)));
        }
    }
}

/// Every kind of change a batch can end with.
const DIFFS: [DiffKind; 11] = [
    DiffKind::Append,
    DiffKind::Clear,
    DiffKind::PushFront,
    DiffKind::PushBack,
    DiffKind::PopFront,
    DiffKind::PopBack,
    DiffKind::Insert,
    DiffKind::Set,
    DiffKind::Remove,
    DiffKind::Truncate,
    DiffKind::Reset,
];

/// RL-16: after a batch that holds nothing or ends in a clear the navigator
/// waits, whatever the list holds; after every other batch it keeps its tab
/// while the tab's space is listed and browses the pinned tab when it is
/// not, which is RL-14's tab.
#[test]
fn rl16_the_navigator_waits_while_the_spaces_are_being_replaced() {
    let lists = [vec![], vec![200], vec![200, 100]];
    let tabs = [Tab::Outside, Tab::Space(100), Tab::Space(200)];
    for spaces in &lists {
        for current in tabs {
            assert_eq!(kept_tab_after(current, &[], spaces), TabStep::Wait);
            for before in DIFFS {
                let batch = [before, DiffKind::Clear];
                assert_eq!(kept_tab_after(current, &batch, spaces), TabStep::Wait);
            }
            assert_eq!(
                kept_tab_after(current, &[DiffKind::Clear], spaces),
                TabStep::Wait
            );
        }
    }
    for last in DIFFS {
        if last == DiffKind::Clear {
            continue;
        }
        for first in [None, Some(DiffKind::Clear), Some(DiffKind::Append)] {
            let batch: Vec<DiffKind> = first.into_iter().chain([last]).collect();
            for spaces in &lists {
                for current in tabs {
                    let listed = match current {
                        Tab::Outside => true,
                        Tab::Space(space) => spaces.contains(&space),
                    };
                    let want = if listed {
                        TabStep::Keep
                    } else {
                        TabStep::Browse(Tab::Outside)
                    };
                    let step = kept_tab_after(current, &batch, spaces);
                    assert_eq!(step, want, "{current:?} {batch:?} {spaces:?}");
                    let after = match step {
                        TabStep::Browse(tab) => tab,
                        TabStep::Wait | TabStep::Keep => current,
                    };
                    assert_eq!(after, kept_tab(current, spaces));
                }
            }
        }
    }
}

/// RL-16: the SDK's clear and append, in two batches, never move the
/// navigator off a tab whose space is listed again after the append.
#[test]
fn rl16_a_replacement_in_two_batches_decides_as_one_change() {
    let tab = Tab::Space(100);
    assert_eq!(kept_tab_after(tab, &[DiffKind::Clear], &[]), TabStep::Wait);
    assert_eq!(
        kept_tab_after(tab, &[DiffKind::Append], &[200, 100]),
        TabStep::Keep
    );
    assert_eq!(
        kept_tab_after(tab, &[DiffKind::Clear, DiffKind::Append], &[200, 100]),
        TabStep::Keep
    );
    // The space is gone: the pinned tab, at the append and not before.
    assert_eq!(
        kept_tab_after(tab, &[DiffKind::Append], &[200]),
        TabStep::Browse(Tab::Outside)
    );
    assert_eq!(
        kept_tab_after(tab, &[DiffKind::Clear, DiffKind::Append], &[]),
        TabStep::Browse(Tab::Outside)
    );
}

/// RL-17: a room counts as left when the account left it or is banned
/// from it, as matrix-sdk-ui's filter of rooms not left has it, and then no
/// tab lists it; a room joined, invited to or knocked on is not left.
#[test]
fn rl17_a_left_or_banned_room_is_on_no_tab() {
    let memberships = [
        (Membership::Joined, false),
        (Membership::Left, true),
        (Membership::Invited, false),
        (Membership::Knocked, false),
        (Membership::Banned, true),
    ];
    let lists = lists();
    for (membership, left) in memberships {
        for is_space in BOOLS {
            // Room 1 is a child of space 100, room 5 is in no space.
            for room in [1, 5] {
                let facts = room_facts(room, membership, is_space);
                assert_eq!(
                    (facts.room, facts.left, facts.is_space),
                    (room, left, is_space),
                    "{membership:?}"
                );
                if left {
                    assert!(!tab_lists(Tab::Outside, facts, &lists));
                    assert!(!tab_lists(Tab::Space(100), facts, &lists));
                }
            }
        }
        assert_eq!(
            tab_lists(Tab::Space(100), room_facts(1, membership, false), &lists),
            !left
        );
        assert_eq!(
            tab_lists(Tab::Outside, room_facts(5, membership, false), &lists),
            !left
        );
    }
}

/// RL-18: a space without a level for `m.space.child` asks for the highest
/// level there is, so no power level a room can hold reaches it, and only a
/// creator with unlimited power is offered; a level that is there is passed
/// on unchanged.
#[test]
fn rl18_a_space_without_a_level_is_edited_by_its_creators_only() {
    assert_eq!(required_level(None), i64::MAX);
    for level in [i64::MIN, -1, 0, 50, 100, i64::MAX] {
        assert_eq!(required_level(Some(level)), level);
    }
    // The largest power level canonical JSON can hold.
    let highest = (1_i64 << 53) - 1;
    for power in [0, 100, highest] {
        for joined in BOOLS {
            for creators_unlimited in BOOLS {
                for is_creator in BOOLS {
                    let facts = EditorFacts {
                        account: AcctRef::new(1),
                        joined,
                        power,
                        required: required_level(None),
                        creators_unlimited,
                        is_creator,
                    };
                    let offered = !space_editors(&[facts]).is_empty();
                    assert_eq!(
                        offered,
                        joined && creators_unlimited && is_creator,
                        "{facts:?}"
                    );
                }
            }
        }
    }
}

/// What account `raw` reports of a space.
fn editor(raw: u32, joined: bool, power: i64, required: i64) -> EditorFacts {
    EditorFacts {
        account: AcctRef::new(raw),
        joined,
        power,
        required,
        creators_unlimited: false,
        is_creator: false,
    }
}

#[test]
fn rl7_accounts_are_offered_by_power_level_and_creators_as_gt6_has_them() {
    for joined in BOOLS {
        for creators_unlimited in BOOLS {
            for is_creator in BOOLS {
                for (power, required) in [(0, 50), (50, 50), (100, 50), (-1, 0), (0, 0)] {
                    let facts = EditorFacts {
                        creators_unlimited,
                        is_creator,
                        ..editor(1, joined, power, required)
                    };
                    // "offering only accounts with the needed power level";
                    // a creator of a version 12 room is above every level.
                    let expected =
                        joined && ((creators_unlimited && is_creator) || power >= required);
                    let offered = space_editors(&[facts]);
                    assert_eq!(offered == [0], expected, "{facts:?}");
                    assert_eq!(offered.is_empty(), !expected, "{facts:?}");
                    let permit = space_edit_permit(7, &[facts], AcctRef::new(1));
                    assert_eq!(permit.is_some(), expected, "{facts:?}");
                }
            }
        }
    }
}

#[test]
fn rl7_rl15_an_edit_goes_only_through_an_offered_account() {
    let candidates = [
        editor(1, true, 100, 50),
        editor(2, true, 0, 50),
        editor(3, false, 100, 50),
        editor(4, true, 50, 50),
    ];
    assert_eq!(space_editors(&candidates), [0, 3]);
    let permit = space_edit_permit(7, &candidates, AcctRef::new(1)).expect("an admin");
    assert_eq!(permit.account(), AcctRef::new(1));
    assert_eq!(permit.space(), 7);
    assert!(space_edit_permit(7, &candidates, AcctRef::new(4)).is_some());
    // Too low a level, not joined, and not a candidate at all.
    assert!(space_edit_permit(7, &candidates, AcctRef::new(2)).is_none());
    assert!(space_edit_permit(7, &candidates, AcctRef::new(3)).is_none());
    assert!(space_edit_permit(7, &candidates, AcctRef::new(9)).is_none());
    assert!(space_edit_permit(7, &[], AcctRef::new(1)).is_none());
    // An account named twice gets a permit only if both entries may edit.
    let twice = [editor(1, true, 100, 50), editor(1, true, 0, 50)];
    assert!(space_edit_permit(7, &twice, AcctRef::new(1)).is_none());
}

/// RL-19: of the accounts offered, the first is shown first and each next
/// one in turn, the first again after the last, so every offered account
/// is reached and no place outside the list is; with none offered, none
/// is shown.
#[test]
fn rl19_the_first_offered_account_is_shown_first_and_each_in_turn() {
    assert_eq!(first_editor(0), None);
    for shown in [0, 1, 7, usize::MAX] {
        assert_eq!(next_editor(0, shown), None);
    }
    for count in 1..=5_usize {
        assert_eq!(first_editor(count), Some(0));
        // A walk of `count` steps from the first visits every place once
        // and ends where it began.
        let mut place = 0;
        let mut seen = Vec::new();
        for _ in 0..count {
            seen.push(place);
            let next = next_editor(count, place).expect("an offered account");
            assert_eq!(next, (place + 1) % count);
            place = next;
        }
        assert_eq!(place, 0);
        assert_eq!(seen, (0..count).collect::<Vec<_>>());
        // A place outside the list is followed by the first.
        assert_eq!(next_editor(count, count), Some(0));
        assert_eq!(next_editor(count, usize::MAX), Some(0));
    }
}

/// SH-8: a space child's preview comes from the account's own store for a
/// room it has joined or is banned from, the two memberships matrix-sdk
/// 0.20.0 previews without a request, and from the summary endpoint for
/// every other room and for one the client does not hold.
#[test]
fn sh8_a_joined_or_banned_room_is_previewed_from_the_store() {
    let memberships = [
        (None, PreviewSource::Summary),
        (Some(Membership::Joined), PreviewSource::Store),
        (Some(Membership::Left), PreviewSource::Summary),
        (Some(Membership::Invited), PreviewSource::Summary),
        (Some(Membership::Knocked), PreviewSource::Summary),
        (Some(Membership::Banned), PreviewSource::Store),
    ];
    for (membership, source) in memberships {
        assert_eq!(preview_source(membership), source, "{membership:?}");
    }
}
