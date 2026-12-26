// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::membership` (component 95 of
//! verification.md, JL-1 to JL-5 and JL-7; D77), and of RL-24 of
//! `kyubi_core::room_list`, which tab lists a space the account has not
//! joined
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! Written by neither Verus role, from D280 and D281, from
//! ui-and-keyboard.md's "Navigator" and "Invitations and leaving", from D176
//! for the tab of direct messages, and from what the Matrix specification
//! says of each join rule. Its author has read the functions' signatures and
//! their documentation, and neither the module nor its specification. Every
//! `match` names each variant, so a new one stops the build here.
//!
//! Left out: what each step sends, which `membership.rs` tests against the
//! mock homeserver and `kyubi-e2e` against a real one, and how the actor
//! reads the facts it gives these functions. Tested here, verified in
//! `kyubi-core`.

use kyubi_core::membership::{
    Ask, JoinRule, LeaveNotice, LeaveWay, Offers, Others, Refusal, Return, Step, leave_notice,
    offers, step,
};
use kyubi_core::room_list::{Membership, SpaceList, Tab, room_facts, tab_entries, tab_lists};
use proptest::prelude::*;

const BOOLS: [bool; 2] = [false, true];

const ASKS: [Ask; 4] = [Ask::Accept, Ask::Decline, Ask::Leave, Ask::Withdraw];

/// Each membership, and a room the account's client does not have.
const MEMBERSHIPS: [Option<Membership>; 6] = [
    None,
    Some(Membership::Joined),
    Some(Membership::Left),
    Some(Membership::Invited),
    Some(Membership::Knocked),
    Some(Membership::Banned),
];

const RULES: [JoinRule; 7] = [
    JoinRule::Public,
    JoinRule::Knock,
    JoinRule::Restricted,
    JoinRule::KnockRestricted,
    JoinRule::Invite,
    JoinRule::Private,
    JoinRule::Other,
];

/// What an ask leads to, with what the permit of a leave names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Refused(Refusal),
    AskedFirst,
    Joined,
    Left { room: u64, way: LeaveWay },
}

/// Carries an ask to the core, and reads the permit of a leave.
fn outcome(
    room: u64,
    ask: Ask,
    membership: Option<Membership>,
    confirmed: bool,
    predecessor: bool,
) -> Outcome {
    match step(room, ask, membership, confirmed, predecessor) {
        Step::Refuse(refusal) => Outcome::Refused(refusal),
        Step::Confirm => Outcome::AskedFirst,
        Step::Join => Outcome::Joined,
        Step::Leave(permit) => Outcome::Left {
            room: permit.room(),
            way: permit.way(),
        },
    }
}

/// What D280 and D281 have an ask lead to. An ask that does not fit the
/// membership is refused with what is missing, only leaving a joined room
/// asks first, and the SDK's own leave is for a room that names no
/// predecessor.
fn designed(
    room: u64,
    ask: Ask,
    membership: Option<Membership>,
    confirmed: bool,
    predecessor: bool,
) -> Outcome {
    let left = Outcome::Left {
        room,
        way: if predecessor {
            LeaveWay::ThisRoomOnly
        } else {
            LeaveWay::WithTheSdk
        },
    };
    match (ask, membership) {
        (Ask::Accept | Ask::Decline | Ask::Leave | Ask::Withdraw, None) => {
            Outcome::Refused(Refusal::UnknownRoom)
        }
        (Ask::Accept, Some(Membership::Invited)) => Outcome::Joined,
        (Ask::Decline, Some(Membership::Invited)) | (Ask::Withdraw, Some(Membership::Knocked)) => {
            left
        }
        (Ask::Leave, Some(Membership::Joined)) => {
            if confirmed {
                left
            } else {
                Outcome::AskedFirst
            }
        }
        (
            Ask::Accept | Ask::Decline,
            Some(Membership::Joined | Membership::Left | Membership::Knocked | Membership::Banned),
        ) => Outcome::Refused(Refusal::NotInvited),
        (
            Ask::Leave,
            Some(Membership::Left | Membership::Invited | Membership::Knocked | Membership::Banned),
        ) => Outcome::Refused(Refusal::NotJoined),
        (
            Ask::Withdraw,
            Some(Membership::Joined | Membership::Left | Membership::Invited | Membership::Banned),
        ) => Outcome::Refused(Refusal::NotKnocked),
    }
}

/// Whether a window offers an ask.
fn offered(offers: Offers, ask: Ask) -> bool {
    match ask {
        Ask::Accept => offers.accept,
        Ask::Decline => offers.decline,
        Ask::Leave => offers.leave,
        Ask::Withdraw => offers.withdraw,
    }
}

/// JL-1 to JL-4, with the reason of each refusal: all 96 asks, each for the
/// lowest and the highest room key and one between.
#[test]
fn each_ask_leads_to_what_the_membership_allows() {
    let mut asked = 0;
    for ask in ASKS {
        for membership in MEMBERSHIPS {
            for confirmed in BOOLS {
                for predecessor in BOOLS {
                    asked += 1;
                    for room in [0, 7, u64::MAX] {
                        assert_eq!(
                            outcome(room, ask, membership, confirmed, predecessor),
                            designed(room, ask, membership, confirmed, predecessor),
                            "{ask:?} in room {room}, {membership:?}, confirmed: {confirmed}, \
                             predecessor: {predecessor}"
                        );
                    }
                }
            }
        }
    }
    assert_eq!(asked, 96);
}

/// JL-5: an invitation can be accepted or declined, a joined room left and a
/// request to join withdrawn. A room left, banned from or unknown offers
/// nothing.
#[test]
fn a_window_offers_the_asks_that_fit_the_membership() {
    let nothing = Offers {
        accept: false,
        decline: false,
        leave: false,
        withdraw: false,
    };
    for membership in MEMBERSHIPS {
        let expected = match membership {
            Some(Membership::Invited) => Offers {
                accept: true,
                decline: true,
                ..nothing
            },
            Some(Membership::Joined) => Offers {
                leave: true,
                ..nothing
            },
            Some(Membership::Knocked) => Offers {
                withdraw: true,
                ..nothing
            },
            None | Some(Membership::Left | Membership::Banned) => nothing,
        };
        for ask in ASKS {
            assert_eq!(
                offered(offers(membership), ask),
                offered(expected, ask),
                "{ask:?}, {membership:?}"
            );
        }
    }
}

/// D280: a button drawn before a sync came in cannot join or leave the wrong
/// way round. An ask is carried out, or asked first, while the membership is
/// the one it was offered for, and refused once that has changed.
#[test]
fn a_button_drawn_before_a_sync_does_nothing_after_it() {
    for drawn in MEMBERSHIPS {
        for ask in ASKS {
            if !offered(offers(drawn), ask) {
                continue;
            }
            for now in MEMBERSHIPS {
                for confirmed in BOOLS {
                    for predecessor in BOOLS {
                        let refused = matches!(
                            outcome(7, ask, now, confirmed, predecessor),
                            Outcome::Refused(_)
                        );
                        assert_eq!(refused, now != drawn, "{ask:?}, {drawn:?}, then {now:?}");
                    }
                }
            }
        }
    }
}

/// How the account could come back, from what the Matrix specification says
/// of the rule. A room without a join rule takes invited people only, so a
/// rule kyubi cannot read promises no more than that, and neither does
/// `private`, which has no meaning yet.
///
/// A `knock_restricted` room lets in members of other rooms and takes
/// requests, and the question has one sentence for both. D280 does not
/// choose. Asking is the way expected here, since it is open whatever other
/// rooms the account is in.
fn way_back(rule: JoinRule) -> Return {
    match rule {
        JoinRule::Public => Return::Freely,
        JoinRule::Restricted => Return::FromAnotherRoom,
        JoinRule::Knock | JoinRule::KnockRestricted => Return::ByAsking,
        JoinRule::Invite | JoinRule::Private | JoinRule::Other => Return::ByInvitation,
    }
}

/// Checks one notice against the sentences of "Invitations and leaving": how
/// the account could come back, and, where it is so, that the room is empty
/// afterwards or loses its last administrator. Members that could not be
/// read are not guessed at.
fn check_notice(rule: JoinRule, members: Option<Others>) {
    let LeaveNotice {
        again,
        empties,
        last_manager,
    } = leave_notice(rule, members);
    let (empty, unmanaged) = match members {
        None => (false, false),
        Some(Others { joined: 0, .. }) => (true, false),
        Some(Others {
            managers,
            own_manages,
            ..
        }) => (false, own_manages && managers == 0),
    };
    assert_eq!(again, way_back(rule), "{rule:?}, {members:?}");
    assert_eq!(empties, empty, "empties: {rule:?}, {members:?}");
    assert_eq!(last_manager, unmanaged, "manager: {rule:?}, {members:?}");
}

/// JL-7: each join rule, with members unknown, none, one and several, none,
/// some or all of them administrators, and the account one or not. The last
/// count is one whose low half is zero.
#[test]
fn the_question_warns_of_what_a_leave_costs() {
    for rule in RULES {
        check_notice(rule, None);
        for joined in [0, 1, 2, 3, 1 << 32] {
            for managers in 0..=joined.min(3) {
                for own_manages in BOOLS {
                    check_notice(
                        rule,
                        Some(Others {
                            joined,
                            managers,
                            own_manages,
                        }),
                    );
                }
            }
        }
    }
}

/// Where the account's joined spaces hold a room.
#[derive(Clone, Copy, Debug)]
enum HeldBy {
    NoSpace,
    TopLevelSpace,
    SpaceBelow,
}

const HELD: [HeldBy; 3] = [HeldBy::NoSpace, HeldBy::TopLevelSpace, HeldBy::SpaceBelow];

const TOP_LEVEL: u64 = 100;
const BELOW: u64 = 110;

/// Two joined spaces, one below the other, and `room` in the list of the one
/// that holds it.
fn lists(room: u64, held: HeldBy) -> Vec<SpaceList> {
    let (mut top, mut below) = (vec![BELOW, 1], vec![2]);
    match held {
        HeldBy::NoSpace => {}
        HeldBy::TopLevelSpace => top.push(room),
        HeldBy::SpaceBelow => below.push(room),
    }
    let list = |space, top_level, rooms| SpaceList {
        space,
        top_level,
        rooms,
    };
    vec![list(TOP_LEVEL, true, top), list(BELOW, false, below)]
}

/// RL-24 (D280): an invitation to a space, or a request to join one, is a row
/// of the Rooms tab when no joined space holds it, and of the holding space's
/// tab when a top-level one does; one that `m.direct` names is a row of the
/// tab of direct messages instead of the Rooms tab. A joined space has a tab or a place in the
/// tree of its own and is never a row of a pinned tab. A space that was left,
/// or that the account is banned from, is on no tab.
#[test]
fn a_space_not_joined_is_listed_like_a_room() {
    let space = 50;
    for membership in MEMBERSHIPS.into_iter().flatten() {
        for held in HELD {
            for direct in BOOLS {
                let lists = lists(space, held);
                let facts = room_facts(space, membership, true, direct);
                let on = |tab| tab_lists(tab, facts, &lists);
                let (rooms, chats) = (on(Tab::Outside), on(Tab::Direct));
                let case = format!("{membership:?}, {held:?}, direct: {direct}");

                let (stays, waits) = match membership {
                    Membership::Joined => (true, false),
                    Membership::Invited | Membership::Knocked => (true, true),
                    Membership::Left | Membership::Banned => (false, false),
                };
                let (in_top_level, in_none) = match held {
                    HeldBy::NoSpace => (false, true),
                    HeldBy::TopLevelSpace => (true, false),
                    HeldBy::SpaceBelow => (false, false),
                };
                assert_eq!(on(Tab::Space(TOP_LEVEL)), stays && in_top_level, "{case}");
                // A space below another has no tab.
                assert!(!on(Tab::Space(BELOW)), "{case}");
                assert_eq!(rooms, waits && in_none && !direct, "{case}");
                assert_eq!(chats, waits && direct, "{case}");
            }
        }
    }
}

/// A membership, evenly among the five.
fn membership() -> impl Strategy<Value = Membership> {
    prop_oneof![
        Just(Membership::Joined),
        Just(Membership::Left),
        Just(Membership::Invited),
        Just(Membership::Knocked),
        Just(Membership::Banned),
    ]
}

fn rule() -> impl Strategy<Value = JoinRule> {
    proptest::sample::select(RULES.to_vec())
}

proptest! {
    /// D281: a leave names the room it was asked for and no other, whichever
    /// key the shell gave it, and the SDK's leave is never chosen for a room
    /// that may name a predecessor.
    #[test]
    fn a_leave_names_the_room_of_the_question(room: u64, predecessor: bool) {
        let way = if predecessor { LeaveWay::ThisRoomOnly } else { LeaveWay::WithTheSdk };
        let joined = Some(Membership::Joined);
        prop_assert_eq!(
            outcome(room, Ask::Leave, joined, false, predecessor),
            Outcome::AskedFirst
        );
        for (ask, membership) in [
            (Ask::Leave, Membership::Joined),
            (Ask::Decline, Membership::Invited),
            (Ask::Withdraw, Membership::Knocked),
        ] {
            prop_assert_eq!(
                outcome(room, ask, Some(membership), true, predecessor),
                Outcome::Left { room, way }
            );
        }
    }

    /// JL-7 for rooms of any size.
    #[test]
    fn the_warnings_hold_in_rooms_of_any_size(
        rule in rule(),
        (joined, managers) in (0..=u64::MAX).prop_flat_map(|joined| (Just(joined), 0..=joined)),
        nobody_else: bool,
        own_manages: bool,
    ) {
        let managers = if nobody_else { 0 } else { managers };
        check_notice(rule, Some(Others { joined, managers, own_manages }));
    }

    /// RL-24 in a whole room list: the Rooms tab holds, in the list's order,
    /// the plain rooms the account has not left and the spaces it has been
    /// invited to or has asked to join, and no space it has joined.
    #[test]
    fn invited_spaces_stand_among_the_rooms(
        rows in proptest::collection::vec((membership(), any::<bool>()), 0..12),
    ) {
        let mut rooms = Vec::new();
        let mut expected = Vec::new();
        for (place, (membership, is_space)) in rows.into_iter().enumerate() {
            let room = 1_000 + u64::try_from(place).unwrap_or(u64::MAX);
            rooms.push(room_facts(room, membership, is_space, false));
            let listed = match membership {
                Membership::Joined => !is_space,
                Membership::Invited | Membership::Knocked => true,
                Membership::Left | Membership::Banned => false,
            };
            if listed {
                expected.push(place);
            }
        }
        let lists = lists(50, HeldBy::NoSpace);
        prop_assert_eq!(tab_entries(Tab::Outside, &rooms, &lists), expected);
        prop_assert_eq!(tab_entries(Tab::Direct, &rooms, &lists), Vec::<usize>::new());
    }
}
