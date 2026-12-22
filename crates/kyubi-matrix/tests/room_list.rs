// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi-core::room_list` from the shell
//! ([verification.md](../../../docs/verification.md#property-tests-in-the-shell)):
//! the navigator's tabs and their rooms against a naive reading of D38
//! and of the tab filter the account actor builds from the SDK's space
//! filters, and the space-edit offer against the power-level rule of
//! accounts-and-crypto.md's "Spaces across accounts", written here
//! independently of the specs. RL-7 and RL-10 to RL-20, and SH-8 of
//! `kyubi-core::space`, which reads the same memberships. SH-9 to SH-15,
//! what a space browser does with the rows it shows, are checked here too,
//! each against a rule written apart from its specification.

use kyubi_core::layout::AcctRef;
use kyubi_core::room_list::{
    EditorFacts, Membership, RoomFacts, SpaceList, StripStep, Tab, TabStep, first_editor, kept_tab,
    kept_tab_after, nav_tabs, next_editor, required_level, room_facts, space_edit_permit,
    space_editors, strip_after, tab_entries, tab_lists,
};
use kyubi_core::space::{
    CollapseTarget, ExpandAnswer, Expanded, HeldBy, JoinAnswer, ListPaging, OpenAnswer,
    PreviewSource, SelectedChild, ShownRow, collapse_target, dropped_with, expand_answer,
    join_answer, list_holding, may_ask_page, may_remove, open_answer, preview_source,
    select_asks_page,
};
use kyubi_core::timeline::DiffKind;

const BOOLS: [bool; 2] = [false, true];

/// One account's lists. Space 100 is top-level and holds room 1, room 2 and
/// subspace 110; space 200 is top-level and holds room 3 and, again, room
/// 2; subspace 110's list holds everything under it, room 4. Rooms 5 to 8
/// are in no space, and the account has left rooms 3, 6 and 8. Rooms 2, 7
/// and 8 are direct chats.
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
        direct: [2, 7, 8].contains(&room),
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
        room(7, false, false),
        room(8, true, false),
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
fn rl10_the_pinned_tabs_come_first_then_the_spaces_in_order() {
    assert_eq!(nav_tabs(&[]), [Tab::Outside, Tab::Direct]);
    assert_eq!(
        nav_tabs(&[200, 100]),
        [Tab::Outside, Tab::Direct, Tab::Space(200), Tab::Space(100)]
    );
}

#[test]
fn rl11_the_pinned_tab_lists_rooms_outside_every_space() {
    // Room 5 alone: 6 was left, 4 is under a subspace, 7 is a direct chat,
    // and no space is listed there.
    assert_eq!(listed(Tab::Outside), [5]);
}

#[test]
fn rl23_the_direct_tab_lists_every_direct_chat() {
    // Room 2 is in two spaces and still there; room 8 was left.
    assert_eq!(listed(Tab::Direct), [2, 7]);
    // A space that the account data names is no chat.
    let space = room_facts(100, Membership::Joined, true, true);
    assert!(!tab_lists(Tab::Direct, space, &lists()));
}

/// RL-23: every room the account has not left is on some tab, unless only a
/// subspace holds it, whose rows the tree draws.
#[test]
fn rl23_no_room_is_on_no_tab() {
    let lists = lists();
    for room in rooms() {
        let below = lists
            .iter()
            .any(|l| !l.top_level && l.rooms.contains(&room.room));
        if room.left || room.is_space || below {
            continue;
        }
        let tabs = nav_tabs(&[100, 200]);
        assert!(
            tabs.into_iter().any(|tab| tab_lists(tab, room, &lists)),
            "{room:?}"
        );
    }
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
        Tab::Direct,
        Tab::Space(100),
        Tab::Space(200),
        Tab::Space(110),
        Tab::Space(999),
    ] {
        // The actor's filter, read from `tab_filter`: not left, and for the
        // Rooms tab no space, not direct and in no list, for the direct
        // tab no space and direct, for a space's tab in the
        // space's level-0 list.
        let naive: Vec<usize> = rooms
            .iter()
            .enumerate()
            .filter(|(_, room)| {
                !room.left
                    && match tab {
                        Tab::Outside => {
                            !room.is_space
                                && !room.direct
                                && !lists.iter().any(|l| l.rooms.contains(&room.room))
                        }
                        Tab::Direct => !room.is_space && room.direct,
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
    assert_eq!(kept_tab(Tab::Direct, &[]), Tab::Direct);
    // The answer is always one of the account's tabs.
    for spaces in [vec![], vec![200], vec![200, 100]] {
        for current in [Tab::Outside, Tab::Direct, Tab::Space(100), Tab::Space(200)] {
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
    let tabs = [Tab::Outside, Tab::Direct, Tab::Space(100), Tab::Space(200)];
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
                        Tab::Outside | Tab::Direct => true,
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

/// One change to an account's list of spaces, as the tests of RL-20 apply
/// it to a plain list.
#[derive(Clone, Debug)]
enum SpacesDiff {
    Clear,
    Append(Vec<u64>),
    Reset(Vec<u64>),
    Remove(usize),
    PushBack(u64),
}

impl SpacesDiff {
    fn kind(&self) -> DiffKind {
        match self {
            Self::Clear => DiffKind::Clear,
            Self::Append(_) => DiffKind::Append,
            Self::Reset(_) => DiffKind::Reset,
            Self::Remove(_) => DiffKind::Remove,
            Self::PushBack(_) => DiffKind::PushBack,
        }
    }

    fn apply(&self, spaces: &mut Vec<u64>) {
        match self {
            Self::Clear => spaces.clear(),
            Self::Append(more) => spaces.extend(more),
            Self::Reset(all) => spaces.clone_from(all),
            Self::Remove(at) => {
                if *at < spaces.len() {
                    spaces.remove(*at);
                }
            }
            Self::PushBack(space) => spaces.push(*space),
        }
    }
}

/// RL-20: the strip holds exactly when the navigator waits, for every
/// batch of up to two kinds: a batch that holds nothing or ends in a clear.
#[test]
fn rl20_the_strip_holds_exactly_while_the_navigator_waits() {
    assert_eq!(strip_after(&[]), StripStep::Hold);
    for last in DIFFS {
        for first in [None, Some(DiffKind::Clear), Some(DiffKind::Append)] {
            let batch: Vec<DiffKind> = first.into_iter().chain([last]).collect();
            let want = if last == DiffKind::Clear {
                StripStep::Hold
            } else {
                StripStep::Show
            };
            assert_eq!(strip_after(&batch), want, "{batch:?}");
            for current in [Tab::Outside, Tab::Space(100)] {
                for spaces in [vec![], vec![100], vec![200]] {
                    let waits = kept_tab_after(current, &batch, &spaces) == TabStep::Wait;
                    assert_eq!(strip_after(&batch) == StripStep::Hold, waits);
                }
            }
        }
    }
}

/// RL-20: over every run of up to three batches from a small alphabet, the
/// strip is the account's spaces as they were after the last batch that
/// neither was empty nor ended in a clear, and the tab the navigator
/// browses is always one of the tabs the strip draws.
#[test]
fn rl20_the_tab_browsed_is_always_on_the_strip() {
    let alphabet: [Vec<SpacesDiff>; 9] = [
        vec![],
        vec![SpacesDiff::Clear],
        vec![SpacesDiff::Append(vec![200, 100])],
        vec![SpacesDiff::Append(vec![300])],
        vec![SpacesDiff::Append(vec![])],
        vec![SpacesDiff::Clear, SpacesDiff::Append(vec![100, 300])],
        vec![SpacesDiff::Reset(vec![200])],
        vec![SpacesDiff::Remove(0)],
        vec![SpacesDiff::PushBack(400), SpacesDiff::Clear],
    ];
    let starts = [vec![], vec![100], vec![100, 200]];
    for start in &starts {
        let mut tabs = vec![Tab::Outside];
        tabs.extend(start.iter().map(|space| Tab::Space(*space)));
        for first_tab in tabs {
            for a in &alphabet {
                for b in &alphabet {
                    for c in &alphabet {
                        let mut mirror = start.clone();
                        let mut strip = start.clone();
                        // The rule, kept apart: the list as it stood after
                        // the last batch that settled it.
                        let mut settled = start.clone();
                        let mut tab = first_tab;
                        for batch in [a, b, c] {
                            let kinds: Vec<DiffKind> = batch.iter().map(SpacesDiff::kind).collect();
                            for diff in batch {
                                diff.apply(&mut mirror);
                            }
                            let ends_in_clear = matches!(batch.last(), Some(SpacesDiff::Clear));
                            if !batch.is_empty() && !ends_in_clear {
                                settled.clone_from(&mirror);
                            }
                            if let TabStep::Browse(to) = kept_tab_after(tab, &kinds, &mirror) {
                                tab = to;
                            }
                            match strip_after(&kinds) {
                                StripStep::Hold => {}
                                StripStep::Show => strip.clone_from(&mirror),
                            }
                            assert_eq!(strip, settled, "{start:?} {a:?} {b:?} {c:?}");
                            assert!(
                                nav_tabs(&strip).contains(&tab),
                                "{tab:?} is not on {strip:?}: {start:?} {a:?} {b:?} {c:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}

/// RL-20: the SDK's clear and append in two batches leave the strip as it
/// was between them, where the account's list is empty and `nav_tabs` of it
/// is the two pinned tabs alone, and show the new spaces after the append.
#[test]
fn rl20_the_strip_holds_through_a_replacement_in_two_batches() {
    let shown = vec![200_u64, 100];
    assert_eq!(nav_tabs(&[]), [Tab::Outside, Tab::Direct]);
    assert_eq!(strip_after(&[DiffKind::Clear]), StripStep::Hold);
    assert!(nav_tabs(&shown).contains(&Tab::Space(100)));
    assert_eq!(strip_after(&[DiffKind::Append]), StripStep::Show);
    assert_eq!(
        strip_after(&[DiffKind::Clear, DiffKind::Append]),
        StripStep::Show
    );
    // The account's last space: the SDK's append is empty, and it shows.
    assert_eq!(strip_after(&[DiffKind::Append]), StripStep::Show);
    assert_eq!(nav_tabs(&[]).len(), 2);
}

/// RL-17: a room counts as left when the account left it or is banned
/// from it, as matrix-sdk-ui's filter of rooms not left has it, and then no
/// tab lists it; a room joined, invited to or knocked on is not left.
/// RL-24: a space counts as one only while the account has joined it.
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
            let joined_space = match membership {
                Membership::Joined => is_space,
                Membership::Left
                | Membership::Invited
                | Membership::Knocked
                | Membership::Banned => false,
            };
            // Room 1 is a child of space 100, room 5 is in no space.
            for room in [1, 5] {
                let facts = room_facts(room, membership, is_space, false);
                assert_eq!(
                    (facts.room, facts.left, facts.is_space),
                    (room, left, joined_space),
                    "{membership:?}"
                );
                if left {
                    assert!(!tab_lists(Tab::Outside, facts, &lists));
                    assert!(!tab_lists(Tab::Space(100), facts, &lists));
                    let direct = room_facts(room, membership, is_space, true);
                    assert!(!tab_lists(Tab::Direct, direct, &lists));
                }
            }
        }
        assert_eq!(
            tab_lists(
                Tab::Space(100),
                room_facts(1, membership, false, false),
                &lists
            ),
            !left
        );
        assert_eq!(
            tab_lists(
                Tab::Outside,
                room_facts(5, membership, false, false),
                &lists
            ),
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

/// SH-9: a list is asked for a page only while it has more and none is
/// loading; one whose last page failed may be asked again.
#[test]
fn sh9_a_page_is_asked_only_of_a_list_with_more_that_is_not_loading() {
    assert!(may_ask_page(ListPaging::Idle { end: false }));
    assert!(may_ask_page(ListPaging::Failed));
    assert!(!may_ask_page(ListPaging::Loading));
    assert!(!may_ask_page(ListPaging::Idle { end: true }));
}

/// SH-10: a join goes through the list of the first row shown that names
/// the room, over every list of up to four rows of three rooms in three
/// lists; where no row names it, through none.
#[test]
fn sh10_a_join_goes_through_the_list_of_the_first_row_that_names_the_room() {
    let lists = [None, Some(40), Some(50)];
    let mut all: Vec<ShownRow> = Vec::new();
    for list in lists {
        for room in 1..=3 {
            all.push(ShownRow { list, room });
        }
    }
    let mut checked = 0_u32;
    // Every sequence of up to four rows, as a number in base ten.
    for code in 0..10_000_usize {
        let mut rows: Vec<ShownRow> = Vec::new();
        let mut rest = code;
        for _ in 0..4 {
            let digit = rest % 10;
            rest /= 10;
            if let Some(row) = digit.checked_sub(1).and_then(|at| all.get(at)) {
                rows.push(*row);
            }
        }
        for room in 1..=4 {
            let expected = match rows.iter().find(|row| row.room == room) {
                None => HeldBy::Nothing,
                Some(ShownRow { list: None, .. }) => HeldBy::Own,
                Some(ShownRow {
                    list: Some(number), ..
                }) => HeldBy::Expansion(*number),
            };
            assert_eq!(list_holding(&rows, room), expected, "{rows:?} {room}");
            checked += 1;
        }
    }
    assert!(checked > 0);
}

/// The numbers of the expansions under `target`, written without the core
/// as a fixed point: the target where it is listed, then every expansion
/// whose parent is among them and stands before it, until none is added.
fn under(expanded: &[Expanded], target: u64) -> Vec<u64> {
    let mut gone = vec![false; expanded.len()];
    let mut grew = true;
    while grew {
        grew = false;
        for (at, expansion) in expanded.iter().enumerate() {
            if gone.get(at) == Some(&true) {
                continue;
            }
            let parent_gone = expansion.parent.is_some_and(|parent| {
                expanded
                    .iter()
                    .zip(&gone)
                    .take(at)
                    .any(|(before, gone)| *gone && before.number == parent)
            });
            if (expansion.number == target || parent_gone)
                && let Some(flag) = gone.get_mut(at)
            {
                *flag = true;
                grew = true;
            }
        }
    }
    expanded
        .iter()
        .zip(&gone)
        .filter(|(_, gone)| **gone)
        .map(|(expansion, _)| expansion.number)
        .collect()
}

/// SH-11: collapsing drops the target and everything shown under it, and
/// nothing else, over every way to nest up to five expansions made one
/// after another (each under the browser's own list or under an earlier
/// one), and for every target.
#[test]
fn sh11_collapsing_drops_what_is_under_the_target_and_nothing_else() {
    let mut checked = 0_u32;
    // The parent of expansion `i` is `None` or one of the `i` before it:
    // (i + 1) choices, so 1 * 2 * 3 * 4 * 5 trees of five.
    for code in 0..120_usize {
        let mut expanded: Vec<Expanded> = Vec::new();
        let mut rest = code;
        for at in 0..5_usize {
            let choice = rest % (at + 1);
            rest /= at + 1;
            let parent = choice
                .checked_sub(1)
                .and_then(|before| expanded.get(before))
                .map(|before| before.number);
            let number = 10 * (u64::try_from(at).unwrap_or(0) + 1);
            expanded.push(Expanded { number, parent });
        }
        for target in [10, 20, 30, 40, 50, 60] {
            let dropped = dropped_with(&expanded, target);
            assert_eq!(dropped, under(&expanded, target), "{expanded:?} {target}");
            // A tree's own reading: an expansion goes exactly when the
            // chain of its parents reaches the target.
            for expansion in &expanded {
                let mut at = Some(expansion.number);
                let mut reaches = false;
                while let Some(number) = at {
                    if number == target {
                        reaches = true;
                    }
                    at = expanded
                        .iter()
                        .find(|e| e.number == number)
                        .and_then(|e| e.parent);
                }
                assert_eq!(dropped.contains(&expansion.number), reaches);
            }
            checked += 1;
        }
    }
    assert!(checked > 0);
    // The shell's own example: 30 under 20 under 10, and 40 beside them.
    let nested = [
        Expanded {
            number: 10,
            parent: None,
        },
        Expanded {
            number: 20,
            parent: Some(10),
        },
        Expanded {
            number: 30,
            parent: Some(20),
        },
        Expanded {
            number: 40,
            parent: None,
        },
    ];
    assert_eq!(dropped_with(&nested, 10), [10, 20, 30]);
    assert_eq!(dropped_with(&nested, 20), [20, 30]);
    assert_eq!(dropped_with(&nested, 40), [40]);
    let none: [u64; 0] = [];
    assert_eq!(dropped_with(&nested, 99), none);
}

/// SH-11: `Collapse` on an expanded subspace collapses that subspace and
/// the selection stays; on any other row shown in place it collapses the
/// expansion that lists the row and the selection moves to it; on a row of
/// the browser's own list that is not expanded it collapses nothing.
#[test]
fn sh11_collapse_names_the_rows_own_expansion_or_the_one_that_lists_it() {
    for list in [None, Some(7)] {
        assert_eq!(
            collapse_target(Some(9), list),
            Some(CollapseTarget {
                number: 9,
                selects_parent: false
            })
        );
    }
    assert_eq!(
        collapse_target(None, Some(7)),
        Some(CollapseTarget {
            number: 7,
            selects_parent: true
        })
    );
    assert_eq!(collapse_target(None, None), None);
}

/// SH-12, SH-13: only a row of the browser's own list is removed from its
/// space, and only a subspace that is not shown in place expands.
#[test]
fn sh12_sh13_what_a_row_takes() {
    assert!(may_remove(None));
    assert!(!may_remove(Some(7)));
    assert_eq!(expand_answer(true, false), ExpandAnswer::Expand);
    assert_eq!(expand_answer(true, true), ExpandAnswer::AlreadyShown);
    for expanded in BOOLS {
        assert_eq!(expand_answer(false, expanded), ExpandAnswer::NotASpace);
    }
}

/// SH-14: a move of the selection asks the browser's own list for a page
/// exactly when no row shown stands after the selection. The rule is
/// written here as a count of the rows after it, over every selection and
/// every number of rows up to eight, and at the largest numbers, where
/// nothing wraps.
#[test]
fn sh14_only_the_last_row_asks_for_a_page() {
    for shown in 0..=8_usize {
        for selection in 0..=9_usize {
            let after = (0..shown).filter(|row| *row > selection).count();
            assert_eq!(
                select_asks_page(selection, shown),
                after == 0,
                "{selection} of {shown}"
            );
        }
    }
    assert!(select_asks_page(0, 0), "an empty browser asks");
    assert!(select_asks_page(4, 5), "the last row");
    assert!(!select_asks_page(3, 5), "the row before the last");
    assert!(select_asks_page(usize::MAX, usize::MAX));
    assert!(select_asks_page(usize::MAX - 1, usize::MAX));
    assert!(!select_asks_page(usize::MAX - 2, usize::MAX));
    assert!(select_asks_page(usize::MAX, 0));
    assert!(!select_asks_page(0, usize::MAX));
}

/// SH-15: what `Open` and `Join` do with a browser's selected row, for
/// every membership and both kinds of row, against a table written from
/// the sentence "a subspace opens a browser, a joined room its timeline,
/// any other room asks to join; a joined room is not joined again".
#[test]
fn sh15_what_open_and_join_do_with_a_childs_membership() {
    assert_eq!(open_answer(None), OpenAnswer::NothingSelected);
    assert_eq!(join_answer(None), JoinAnswer::NothingSelected);
    let memberships = [
        None,
        Some(Membership::Joined),
        Some(Membership::Left),
        Some(Membership::Invited),
        Some(Membership::Knocked),
        Some(Membership::Banned),
    ];
    for membership in memberships {
        let joined = matches!(membership, Some(Membership::Joined));
        // A subspace opens a browser of its own, joined or not.
        let space = Some(SelectedChild {
            is_space: true,
            membership,
        });
        assert_eq!(open_answer(space), OpenAnswer::Browser, "{membership:?}");
        // A room opens its timeline only when joined, and asks otherwise.
        let room = Some(SelectedChild {
            is_space: false,
            membership,
        });
        let opens = if joined {
            OpenAnswer::Timeline
        } else {
            OpenAnswer::AskJoin
        };
        assert_eq!(open_answer(room), opens, "{membership:?}");
        // What is joined is not joined again; everything else asks, a
        // subspace included.
        let joins = if joined {
            JoinAnswer::AlreadyJoined
        } else {
            JoinAnswer::AskJoin
        };
        assert_eq!(join_answer(space), joins, "a space, {membership:?}");
        assert_eq!(join_answer(room), joins, "a room, {membership:?}");
    }
}
