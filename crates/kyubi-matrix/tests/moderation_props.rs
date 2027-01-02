// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::moderation` and its `server_acl`
//! (component 115 of verification.md, MO-1 to MO-23;
//! [D77](../../../docs/architecture.md#decision-records)), kept in the shell
//! that calls it because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! It is written from D470 to D473 and the authorization rules of room
//! version 12 by neither Verus role, and its author has not read the module
//! or its specification, only the names, types and doc comments it exports.
//! What an account may do to a person is judged by ruma-events'
//! `RoomPowerLevels` and the memberships the rules name, what cannot be
//! taken back by asking ruma for the way back, a server access list by
//! ruma's `RoomServerAclEventContent::is_allowed`, and an entry of one by
//! ruma's `ServerName` and the grammar of server names in the
//! specification. The design does not say which of several reasons a
//! refusal gives, nor how two spellings of one entry are kept; there the
//! tests hold the module to its own doc comments.
//!
//! Left out: that the actor reads the state again before each act, sends
//! nothing for a refusal or a question, and honours a read-only room (D350).
//! That needs the actor and a homeserver.

use std::collections::BTreeSet;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use kyubi_core::membership::JoinRule;
use kyubi_core::moderation::server_acl::{
    AclEdit, AclHalf, AclStep, EntryFault, Host, ServerAcl, ServersAgreed, acl_step, admits,
    edited, entry_fault,
};
use kyubi_core::moderation::{
    Act, ActQuestion, ActStep, Asked, Edit, EditRefusal, EditStep, History, Lasting, LevelEdit,
    LevelRefusal, LevelsAgreed, LevelsStep, Need, Needs, Own, Person, Power, Refusal, RoomNow,
    Warning, act_step, edit_step, levels_step,
};
use kyubi_core::room_list::Membership;
use proptest::collection::vec;
use proptest::option;
use proptest::prelude::*;
use proptest::sample::{select, subsequence};
use ruma::events::StateEventType;
use ruma::events::room::power_levels::{
    PowerLevelUserAction, RoomPowerLevels, RoomPowerLevelsSource,
};
use ruma::events::room::server_acl::RoomServerAclEventContent;
use ruma::room_version_rules::AuthorizationRules;
use ruma::{Int, OwnedServerName, ServerName, UserId, user_id};

const ROOM: u64 = 7;
const OTHER_ROOM: u64 = 8;
const ACCOUNT: u64 = 1;
const PERSON: u64 = 2;
const SOMEONE_ELSE: u64 = 3;

// People: who may do what to whom.

/// Every membership, and none.
const MEMBERSHIPS: [Option<Membership>; 6] = [
    None,
    Some(Membership::Joined),
    Some(Membership::Left),
    Some(Membership::Invited),
    Some(Membership::Knocked),
    Some(Membership::Banned),
];

/// Every standing on a scale of few levels, a creator's among them.
const POWERS: [Power; 5] = [
    Power::Level(-1),
    Power::Level(0),
    Power::Level(1),
    Power::Level(2),
    Power::Creator,
];

const ACTS: [Act; 8] = [
    Act::Invite,
    Act::Remove,
    Act::Ban,
    Act::Unban,
    Act::SetLevel(-1),
    Act::SetLevel(0),
    Act::SetLevel(1),
    Act::SetLevel(2),
];

/// An ask for one act on one person by name, answered by nothing yet.
const PLAIN: Asked = Asked {
    agreed: None,
    many: false,
    pattern: false,
    yes: false,
};

/// Whether a power is at least a level.
fn reaches(power: Power, level: i64) -> bool {
    match power {
        Power::Creator => true,
        Power::Level(own) => own >= level,
    }
}

/// Whether a power is above another one. No creator is above another.
fn above(power: Power, other: Power) -> bool {
    match (power, other) {
        (Power::Level(power), Power::Level(other)) => power > other,
        (Power::Creator, Power::Level(_)) => true,
        (Power::Creator | Power::Level(_), Power::Creator) => false,
    }
}

/// The levels a room can ask for, each of the four apart from the others.
fn all_needs() -> Vec<Needs> {
    let levels = [0, 1, 2];
    let mut all = Vec::new();
    for invite in levels {
        for kick in levels {
            for ban in levels {
                for power_levels in levels {
                    all.push(Needs {
                        invite,
                        kick,
                        ban,
                        power_levels,
                    });
                }
            }
        }
    }
    all
}

/// The account itself, and somebody else of every membership and power, with
/// an entry of their own and without. A creator never has one.
fn people(own: Own) -> Vec<Person> {
    let mut all = Vec::new();
    for listed in [true, false] {
        if !(listed && own.power == Power::Creator) {
            all.push(Person {
                own: true,
                membership: Some(if own.joined {
                    Membership::Joined
                } else {
                    Membership::Left
                }),
                power: own.power,
                listed,
            });
        }
        for membership in MEMBERSHIPS {
            for power in POWERS {
                if !(listed && power == Power::Creator) {
                    all.push(Person {
                        own: false,
                        membership,
                        power,
                        listed,
                    });
                }
            }
        }
    }
    all
}

fn key_of(person: Person) -> u64 {
    if person.own { ACCOUNT } else { PERSON }
}

/// What the step leads to for somebody, with the permit's names read out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Led {
    Refused(Refusal),
    Asks(ActQuestion),
    Done(u64, u64, Act),
}

fn led(act: Act, own: Own, needs: Needs, person: Person, asked: Asked) -> Led {
    match act_step(ROOM, key_of(person), act, own, needs, person, asked) {
        ActStep::Refuse(why) => Led::Refused(why),
        ActStep::Ask(question) => Led::Asks(question),
        ActStep::Do(permit) => Led::Done(permit.room(), permit.user(), permit.act()),
    }
}

fn account_id() -> &'static UserId {
    user_id!("@alice:hs.test")
}

fn id_of(person: Person) -> &'static UserId {
    if person.own {
        account_id()
    } else {
        user_id!("@bob:hs.test")
    }
}

/// The same room as ruma holds it, of room version 12.
fn room_in_ruma(own: Own, needs: Needs, person: Person) -> RoomPowerLevels {
    let mut creators = Vec::new();
    let mut users = Vec::new();
    let mut default = 0;
    for (id, power, listed) in [
        (account_id(), own.power, !person.own || person.listed),
        (id_of(person), person.power, person.listed),
    ] {
        match power {
            Power::Creator => creators.push(id.to_owned()),
            Power::Level(level) if listed => users.push((id.to_owned(), int(level))),
            Power::Level(level) => default = level,
        }
    }
    let mut room = RoomPowerLevels::new(
        RoomPowerLevelsSource::None,
        &AuthorizationRules::V12,
        creators,
    );
    room.invite = int(needs.invite);
    room.kick = int(needs.kick);
    room.ban = int(needs.ban);
    room.events.insert(
        StateEventType::RoomPowerLevels.into(),
        int(needs.power_levels),
    );
    room.users.extend(users);
    room.users_default = int(default);
    room
}

fn int(level: i64) -> Int {
    Int::try_from(level).expect("the levels of these tests are small")
}

fn ruma_lets(room: &RoomPowerLevels, person: Person, action: PowerLevelUserAction) -> bool {
    room.user_can_do_to_user(account_id(), id_of(person), action)
}

/// The membership an act leaves a person with.
fn afterwards(act: Act) -> Option<Membership> {
    match act {
        Act::Invite => Some(Membership::Invited),
        Act::Remove | Act::Unban => Some(Membership::Left),
        Act::Ban => Some(Membership::Banned),
        Act::SetLevel(_) => None,
    }
}

/// Whether the act does anything to a person of this standing, and is the
/// act the user means: whoever is banned is unbanned and not removed.
fn does_something(act: Act, person: Person) -> bool {
    let now = person.membership.unwrap_or(Membership::Left);
    let banned = now == Membership::Banned;
    match act {
        Act::Invite | Act::Ban => afterwards(act) != Some(now),
        Act::Remove => !banned && afterwards(act) != Some(now),
        Act::Unban => banned,
        Act::SetLevel(level) => person.power != Power::Level(level),
    }
}

/// Whether the authorization rules of room version 12 take the event of an
/// act: ruma judges the powers, and the memberships are the rules' own.
fn the_rules_take(act: Act, own: Own, needs: Needs, person: Person) -> bool {
    let room = room_in_ruma(own, needs, person);
    let lets = |action| ruma_lets(&room, person, action);
    own.joined
        && match act {
            Act::Invite => {
                lets(PowerLevelUserAction::Invite)
                    && match person.membership {
                        None
                        | Some(Membership::Left | Membership::Invited | Membership::Knocked) => {
                            true
                        }
                        Some(Membership::Joined | Membership::Banned) => false,
                    }
            }
            Act::Remove => lets(PowerLevelUserAction::Kick),
            Act::Ban => lets(PowerLevelUserAction::Ban),
            Act::Unban => lets(PowerLevelUserAction::Unban),
            Act::SetLevel(level) => {
                lets(PowerLevelUserAction::ChangePowerLevel)
                    && room.for_user(account_id()) >= int(level)
            }
        }
}

/// Why an act on a person is refused: the first reason that holds, in the
/// order the function's doc comment gives, each worked out from D470. The
/// rules let a creator who is not in the room be invited like anyone else.
/// Neither the design nor the doc comment says whether inviting one who has
/// joined is refused for the creator or for the joining; the step says the
/// latter, which is what the user needs to know.
fn first_reason(act: Act, own: Own, needs: Needs, person: Person) -> Option<Refusal> {
    let sets_level = matches!(act, Act::SetLevel(_));
    let idle = match act {
        Act::Invite => match person.membership {
            Some(Membership::Joined | Membership::Invited) => Some(Refusal::AlreadyIn),
            Some(Membership::Banned) => Some(Refusal::IsBanned),
            None | Some(Membership::Left | Membership::Knocked) => None,
        },
        Act::Remove => match person.membership {
            None | Some(Membership::Left) => Some(Refusal::NotThere),
            Some(Membership::Banned) => Some(Refusal::IsBanned),
            Some(Membership::Joined | Membership::Invited | Membership::Knocked) => None,
        },
        Act::Ban => match person.membership {
            Some(Membership::Banned) => Some(Refusal::AlreadyBanned),
            None
            | Some(
                Membership::Joined | Membership::Left | Membership::Invited | Membership::Knocked,
            ) => None,
        },
        Act::Unban => match person.membership {
            Some(Membership::Banned) => None,
            None
            | Some(
                Membership::Joined | Membership::Left | Membership::Invited | Membership::Knocked,
            ) => Some(Refusal::NotBanned),
        },
        Act::SetLevel(level) => (person.power == Power::Level(level)).then_some(Refusal::Unchanged),
    };
    let (needed, outranks) = match act {
        Act::Invite => (needs.invite, false),
        Act::Remove => (needs.kick, true),
        Act::Ban => (needs.ban, true),
        Act::Unban => (needs.ban.max(needs.kick), true),
        Act::SetLevel(_) => (needs.power_levels, !person.own && person.listed),
    };
    let gives_more = match act {
        Act::SetLevel(level) => !reaches(own.power, level),
        Act::Invite | Act::Remove | Act::Ban | Act::Unban => false,
    };
    let creator = person.power == Power::Creator && act != Act::Invite;
    [
        (!own.joined).then_some(Refusal::NotInRoom),
        (person.own && !sets_level).then_some(Refusal::Yourself),
        creator.then_some(Refusal::Creator),
        idle,
        (!reaches(own.power, needed)).then_some(Refusal::Level(needed)),
        (outranks && !above(own.power, person.power)).then_some(Refusal::Rank),
        gives_more.then_some(Refusal::AboveOwn),
    ]
    .into_iter()
    .flatten()
    .next()
}

/// What the account could not take back itself, by applying the act in ruma
/// and asking it for the way back. The three further acts Q770 names do not
/// count, as it recommends.
fn no_way_back(act: Act, own: Own, needs: Needs, person: Person) -> Option<Lasting> {
    let mut room = room_in_ruma(own, needs, person);
    let before = room.for_user(account_id());
    match act {
        Act::Invite | Act::Remove | Act::Unban => None,
        Act::Ban => {
            (!ruma_lets(&room, person, PowerLevelUserAction::Unban)).then_some(Lasting::NoUnban)
        }
        Act::SetLevel(level) => {
            room.users.insert(id_of(person).to_owned(), int(level));
            if person.own {
                (room.for_user(account_id()) < before).then_some(Lasting::OwnLevel)
            } else {
                (!ruma_lets(&room, person, PowerLevelUserAction::ChangePowerLevel))
                    .then_some(Lasting::Equal)
            }
        }
    }
}

/// Runs over every account, room, person and act of the small scale.
fn everybody(mut check: impl FnMut(Act, Own, Needs, Person)) {
    let needs = all_needs();
    for joined in [true, false] {
        for power in POWERS {
            let own = Own { joined, power };
            for person in people(own) {
                for &needs in &needs {
                    for act in ACTS {
                        check(act, own, needs, person);
                    }
                }
            }
        }
    }
}

/// An act goes on exactly when the authorization rules take its event, it
/// does something, and it is not on the account itself, which leaves a room
/// instead and may only lower its own level.
#[test]
fn an_act_goes_on_exactly_when_the_rules_of_the_room_take_it() {
    everybody(|act, own, needs, person| {
        let on_oneself = person.own && !matches!(act, Act::SetLevel(_));
        let expected =
            the_rules_take(act, own, needs, person) && does_something(act, person) && !on_oneself;
        let step = led(act, own, needs, person, PLAIN);
        assert_eq!(
            !matches!(step, Led::Refused(_)),
            expected,
            "{act:?} by {own:?} on {person:?} with {needs:?}: {step:?}"
        );
    });
}

/// A refusal gives the first of the reasons that hold, and names the level
/// that is missing. An act of many, from a pattern or with `--yes` is
/// refused for the same reason as one alone.
#[test]
fn a_refusal_gives_the_first_reason_that_holds() {
    let bulk = Asked {
        agreed: None,
        many: true,
        pattern: true,
        yes: true,
    };
    everybody(|act, own, needs, person| {
        let expected = first_reason(act, own, needs, person);
        for asked in [PLAIN, bulk] {
            let refused = match led(act, own, needs, person, asked) {
                Led::Refused(why) => Some(why),
                Led::Asks(_) | Led::Done(..) => None,
            };
            assert_eq!(
                refused, expected,
                "{act:?} by {own:?} on {person:?} with {needs:?}"
            );
        }
    });
}

/// Every mix of many, a pattern and `--yes`.
fn ways_to_ask() -> Vec<Asked> {
    let mut all = Vec::new();
    for many in [false, true] {
        for pattern in [false, true] {
            for yes in [false, true] {
                all.push(Asked {
                    agreed: None,
                    many,
                    pattern,
                    yes,
                });
            }
        }
    }
    all
}

/// Whether an ask waits for the user, when they agreed to nothing yet: a
/// removal and a ban, many, a pattern and what is lasting do, and `--yes`
/// answers all but the last (D466).
fn waits(act: Act, asked: Asked, lasting: Option<Lasting>) -> bool {
    let always = match act {
        Act::Remove | Act::Ban => true,
        Act::Invite | Act::Unban | Act::SetLevel(_) => false,
    };
    lasting.is_some() || ((always || asked.many || asked.pattern) && !asked.yes)
}

/// What asks first is what D470 and D466 name, the question holds all of
/// the act and what cannot be taken back, and the permit names this room,
/// person and act.
#[test]
fn only_what_the_design_names_asks_first() {
    let ways = ways_to_ask();
    let mut lasted = Vec::new();
    everybody(|act, own, needs, person| {
        if first_reason(act, own, needs, person).is_some() {
            return;
        }
        let lasting = no_way_back(act, own, needs, person);
        if let Some(lasting) = lasting.filter(|lasting| !lasted.contains(lasting)) {
            lasted.push(lasting);
        }
        for &asked in &ways {
            let expected = if waits(act, asked, lasting) {
                Led::Asks(ActQuestion {
                    room: ROOM,
                    user: key_of(person),
                    act,
                    membership: person.membership,
                    lasting,
                })
            } else {
                Led::Done(ROOM, key_of(person), act)
            };
            assert_eq!(
                led(act, own, needs, person, asked),
                expected,
                "{act:?} by {own:?} on {person:?} with {needs:?}, {asked:?}"
            );
        }
    });
    assert_eq!(lasted.len(), 3, "each kind came up: {lasted:?}");
}

/// The answers a user may have given: to this question, and to ones that
/// differ from it in one thing.
fn answers(question: ActQuestion) -> Vec<ActQuestion> {
    let mut all = vec![
        question,
        ActQuestion {
            room: OTHER_ROOM,
            ..question
        },
        ActQuestion {
            user: SOMEONE_ELSE,
            ..question
        },
    ];
    all.extend(ACTS.map(|act| ActQuestion { act, ..question }));
    all.extend(MEMBERSHIPS.map(|membership| ActQuestion {
        membership,
        ..question
    }));
    all.extend(
        [
            None,
            Some(Lasting::Equal),
            Some(Lasting::OwnLevel),
            Some(Lasting::NoUnban),
        ]
        .map(|lasting| ActQuestion {
            lasting,
            ..question
        }),
    );
    all
}

/// An agreement covers this person in this room, this act and the membership
/// they had, and what it was warned of. What became lasting since is asked
/// again; a warning that no longer holds is no matter. An agreement to
/// something else changes nothing.
#[test]
fn an_agreement_covers_what_was_shown_and_nothing_more() {
    let ways = ways_to_ask();
    everybody(|act, own, needs, person| {
        // The invitations' level is no part of what is agreed to.
        if needs.invite != 0 || first_reason(act, own, needs, person).is_some() {
            return;
        }
        let question = ActQuestion {
            room: ROOM,
            user: key_of(person),
            act,
            membership: person.membership,
            lasting: no_way_back(act, own, needs, person),
        };
        for agreed in answers(question) {
            let covers = agreed.room == question.room
                && agreed.user == question.user
                && agreed.act == question.act
                && agreed.membership == question.membership
                && (question.lasting.is_none() || agreed.lasting == question.lasting);
            for &way in &ways {
                let asked = Asked {
                    agreed: Some(agreed),
                    ..way
                };
                let expected = if waits(act, way, question.lasting) && !covers {
                    Led::Asks(question)
                } else {
                    Led::Done(ROOM, question.user, act)
                };
                assert_eq!(
                    led(act, own, needs, person, asked),
                    expected,
                    "{act:?} by {own:?} on {person:?} with {needs:?}, {asked:?}"
                );
            }
        }
    });
}

/// A level now and then at the end of what the type holds, and otherwise
/// near the others.
fn wide_level() -> impl Strategy<Value = i64> + Clone {
    prop_oneof![
        6 => 0..=4_i64,
        1 => select(vec![i64::MIN, i64::MIN + 1, i64::MAX - 1, i64::MAX, 50, 100]),
        1 => any::<i64>(),
    ]
}

fn wide_power() -> impl Strategy<Value = Power> {
    prop_oneof![
        1 => Just(Power::Creator),
        6 => wide_level().prop_map(Power::Level),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    /// The same reasons hold for levels at the ends of the type, where a sum
    /// or a difference would overflow.
    #[test]
    fn levels_of_any_size_are_judged_alike(
        (joined, power) in (prop::bool::weighted(0.9), wide_power()),
        (invite, kick, ban, power_levels) in
            (wide_level(), wide_level(), wide_level(), wide_level()),
        (themselves, membership) in (any::<bool>(), select(MEMBERSHIPS.to_vec())),
        (their_power, listed) in (wide_power(), any::<bool>()),
        act in prop_oneof![
            select(vec![Act::Invite, Act::Remove, Act::Ban, Act::Unban]),
            wide_level().prop_map(Act::SetLevel),
        ],
    ) {
        let own = Own { joined, power };
        let person = if themselves {
            Person { own: true, membership: Some(Membership::Joined), power, listed }
        } else {
            Person { own: false, membership, power: their_power, listed }
        };
        let needs = Needs { invite, kick, ban, power_levels };
        let refused = match led(act, own, needs, person, PLAIN) {
            Led::Refused(why) => Some(why),
            Led::Asks(_) | Led::Done(..) => None,
        };
        prop_assert_eq!(refused, first_reason(act, own, needs, person));
    }
}

// The settings of a room.

const JOIN_RULES: [JoinRule; 7] = [
    JoinRule::Public,
    JoinRule::Knock,
    JoinRule::Restricted,
    JoinRule::KnockRestricted,
    JoinRule::Invite,
    JoinRule::Private,
    JoinRule::Other,
];

const HISTORIES: [History; 5] = [
    History::World,
    History::Shared,
    History::Invited,
    History::Joined,
    History::Other,
];

fn edits() -> Vec<Edit> {
    let mut all = vec![
        Edit::Name,
        Edit::Topic,
        Edit::Picture,
        Edit::Addresses,
        Edit::Encrypt,
        Edit::Listed(true),
        Edit::Listed(false),
    ];
    all.extend(JOIN_RULES.map(Edit::Join));
    all.extend(HISTORIES.map(Edit::History));
    all
}

/// What D471 warns of: opening the room to anyone, letting anyone read it
/// without joining, and encryption, which cannot be turned off again.
fn warning(edit: Edit) -> Option<Warning> {
    match edit {
        Edit::Encrypt => Some(Warning::CannotUndo),
        Edit::Join(rule) => match rule {
            JoinRule::Public => Some(Warning::AnyoneJoins),
            JoinRule::Knock
            | JoinRule::Restricted
            | JoinRule::KnockRestricted
            | JoinRule::Invite
            | JoinRule::Private
            | JoinRule::Other => None,
        },
        Edit::History(history) => match history {
            History::World => Some(Warning::AnyoneReads),
            History::Shared | History::Invited | History::Joined | History::Other => None,
        },
        Edit::Name | Edit::Topic | Edit::Picture | Edit::Addresses | Edit::Listed(_) => None,
    }
}

/// Whether the room is known to be that way already. Nobody can tell that of
/// a name, a topic, a picture or addresses, which the step is not given.
fn is_so_already(edit: Edit, now: RoomNow) -> bool {
    match edit {
        Edit::Name | Edit::Topic | Edit::Picture | Edit::Addresses => false,
        Edit::Encrypt => now.encrypted,
        Edit::Join(rule) => now.join == rule,
        Edit::History(history) => now.history == history,
        Edit::Listed(listed) => now.listed == listed,
    }
}

/// A setting is edited by who has joined and reaches the level the room asks
/// for, is asked about with its own warning, and with no other.
#[test]
fn a_setting_is_edited_with_the_level_for_it_and_its_own_warning() {
    let mut rooms = Vec::new();
    for encrypted in [false, true] {
        for listed in [false, true] {
            for join in JOIN_RULES {
                for history in HISTORIES {
                    rooms.push(RoomNow {
                        encrypted,
                        join,
                        history,
                        listed,
                    });
                }
            }
        }
    }
    let mut accounts = Vec::new();
    for joined in [true, false] {
        for power in POWERS {
            accounts.push(Own { joined, power });
        }
    }
    let answers = [
        None,
        Some(Warning::CannotUndo),
        Some(Warning::AnyoneJoins),
        Some(Warning::AnyoneReads),
    ];
    for edit in edits() {
        for &now in &rooms {
            for &own in &accounts {
                for needed in [0, 1, 2] {
                    for agreed in answers {
                        let refused = if !own.joined {
                            Some(EditRefusal::NotInRoom)
                        } else if is_so_already(edit, now) {
                            Some(EditRefusal::Unchanged)
                        } else if !reaches(own.power, needed) {
                            Some(EditRefusal::Level(needed))
                        } else {
                            None
                        };
                        let case =
                            format!("{edit:?} by {own:?} at {needed} in {now:?}, {agreed:?}");
                        match edit_step(ROOM, edit, own, needed, now, agreed) {
                            EditStep::Refuse(why) => assert_eq!(refused, Some(why), "{case}"),
                            EditStep::Ask(warned) => {
                                assert_eq!(refused, None, "{case}");
                                assert_eq!(warning(edit), Some(warned), "{case}");
                                assert_ne!(agreed, Some(warned), "asked again: {case}");
                            }
                            EditStep::Do(permit) => {
                                assert_eq!(refused, None, "{case}");
                                assert!(
                                    warning(edit).is_none() || warning(edit) == agreed,
                                    "not asked: {case}"
                                );
                                assert_eq!((permit.room(), permit.edit()), (ROOM, edit));
                            }
                        }
                    }
                }
            }
        }
    }
}

// The levels a room asks for.

/// An edit of the power levels, and all it is judged by.
#[derive(Clone, Debug)]
struct Levels {
    own: Own,
    needed: i64,
    listed: bool,
    default: LevelEdit,
    edits: Vec<LevelEdit>,
    /// What each permission takes before and after; its name is its place.
    needs: Vec<(i64, i64)>,
    /// The room, the permissions by their places, and the fall agreed to.
    agreed: Option<(u64, Vec<usize>, bool)>,
}

/// What an edit of the power levels leads to, with the permit read out.
#[derive(Clone, Debug, PartialEq, Eq)]
enum LevelsLed {
    Refused(EditRefusal),
    Entry(Option<usize>, LevelRefusal),
    Asks(Vec<usize>, bool),
    Done(u64, LevelEdit, Vec<LevelEdit>),
}

fn permission(place: usize) -> Vec<u8> {
    format!("permission {place}").into_bytes()
}

impl Levels {
    fn led(&self) -> LevelsLed {
        let needs: Vec<Need> = self
            .needs
            .iter()
            .enumerate()
            .map(|(place, &(before, after))| Need {
                name: permission(place),
                before,
                after,
            })
            .collect();
        let agreed = self
            .agreed
            .as_ref()
            .map(|(room, opens, own_falls)| LevelsAgreed {
                room: *room,
                opens: opens.iter().map(|&place| permission(place)).collect(),
                own_falls: *own_falls,
            });
        let step = levels_step(
            ROOM,
            self.own,
            self.needed,
            self.listed,
            self.default,
            &self.edits,
            &needs,
            agreed.as_ref(),
        );
        match step {
            LevelsStep::Refuse(why) => LevelsLed::Refused(why),
            LevelsStep::Entry(place, why) => LevelsLed::Entry(place, why),
            LevelsStep::Ask(opens, falls) => LevelsLed::Asks(opens, falls),
            LevelsStep::Do(permit) => {
                LevelsLed::Done(permit.room(), permit.default(), permit.edits().clone())
            }
        }
    }

    /// Why the authorization rules reject one entry: what is changed or
    /// taken out may not be above the sender, nor what is put in.
    fn entry_refused(&self, entry: LevelEdit) -> Option<LevelRefusal> {
        if entry.old == entry.new {
            None
        } else if entry.old.is_some_and(|old| !reaches(self.own.power, old)) {
            Some(LevelRefusal::HeldAbove)
        } else if entry.new.is_some_and(|new| !reaches(self.own.power, new)) {
            Some(LevelRefusal::AboveOwn)
        } else {
            None
        }
    }

    /// The permissions everyone would newly get.
    fn opens(&self) -> Vec<usize> {
        let everyone_before = self.default.old.unwrap_or(0);
        let everyone_after = self.default.new.unwrap_or(0);
        self.needs
            .iter()
            .enumerate()
            .filter(|(_, (before, after))| everyone_before < *before && everyone_after >= *after)
            .map(|(place, _)| place)
            .collect()
    }

    /// Whether the account lowers its own level with what everyone has.
    fn own_falls(&self) -> bool {
        match self.own.power {
            Power::Creator => false,
            Power::Level(own) => !self.listed && self.default.new.unwrap_or(0) < own,
        }
    }

    fn expected(&self) -> LevelsLed {
        if !self.own.joined {
            return LevelsLed::Refused(EditRefusal::NotInRoom);
        }
        if !reaches(self.own.power, self.needed) {
            return LevelsLed::Refused(EditRefusal::Level(self.needed));
        }
        if let Some(why) = self.entry_refused(self.default) {
            return LevelsLed::Entry(None, why);
        }
        for (place, &entry) in self.edits.iter().enumerate() {
            if let Some(why) = self.entry_refused(entry) {
                return LevelsLed::Entry(Some(place), why);
            }
        }
        if self.default.old == self.default.new && self.edits.iter().all(|e| e.old == e.new) {
            return LevelsLed::Refused(EditRefusal::Unchanged);
        }
        let opens = self.opens();
        let falls = self.own_falls();
        let agreed = self.agreed.as_ref().is_some_and(|(room, names, fall)| {
            *room == ROOM && opens.iter().all(|place| names.contains(place)) && (*fall || !falls)
        });
        if (opens.is_empty() && !falls) || agreed {
            LevelsLed::Done(ROOM, self.default, self.edits.clone())
        } else {
            LevelsLed::Asks(opens, falls)
        }
    }
}

fn level_edit(level: impl Strategy<Value = i64> + Clone) -> impl Strategy<Value = LevelEdit> {
    let entry = option::weighted(0.8, level);
    prop_oneof![
        1 => entry.clone().prop_map(|old| LevelEdit { old, new: old }),
        3 => (entry.clone(), entry).prop_map(|(old, new)| LevelEdit { old, new }),
    ]
}

/// Edits of the power levels by an account that mostly may make them. An
/// account without an entry of its own has the level everyone has.
fn levels(level: impl Strategy<Value = i64> + Clone + 'static) -> impl Strategy<Value = Levels> {
    let own = (
        prop::bool::weighted(0.95),
        prop_oneof![
            1 => Just(Power::Creator),
            2 => Just(Power::Level(4)),
            2 => level.clone().prop_map(Power::Level),
        ],
        any::<bool>(),
    );
    let needs = vec((level.clone(), level.clone()), 0..5);
    let agreed = option::weighted(
        0.7,
        (
            prop_oneof![4 => Just(ROOM), 1 => Just(OTHER_ROOM)],
            prop_oneof![
                Just((0..6).collect::<Vec<_>>()),
                subsequence((0..6).collect::<Vec<_>>(), 0..=6).prop_shuffle(),
            ],
            any::<bool>(),
        ),
    );
    (
        own,
        level.clone(),
        level_edit(level.clone()),
        vec(level_edit(level), 0..4),
        needs,
        agreed,
    )
        .prop_map(
            |((joined, power, listed), needed, default, edits, needs, agreed)| Levels {
                own: Own {
                    joined,
                    power: match power {
                        Power::Level(_) if !listed => Power::Level(default.old.unwrap_or(0)),
                        Power::Creator | Power::Level(_) => power,
                    },
                },
                needed: needed.min(2),
                listed: listed && power != Power::Creator,
                default,
                edits,
                needs,
                agreed,
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16384))]

    /// The changed levels are held to the rules entry by entry, the question
    /// has what everyone would newly get and the fall of the account's own
    /// level, and an agreement answers it that names all of that for this
    /// room.
    #[test]
    fn changed_levels_are_judged_by_the_rules(levels in levels(0..=4_i64)) {
        prop_assert_eq!(levels.led(), levels.expected());
    }

    /// The same at the ends of what a level can be.
    #[test]
    fn changed_levels_of_any_size_are_judged_alike(levels in levels(wide_level())) {
        prop_assert_eq!(levels.led(), levels.expected());
    }
}

/// Every edit of `users_default` alone, by every account: the rules let it
/// be set, changed and taken out up to the account's own level, that level
/// included, and one that is not there is 0.
#[test]
fn what_everyone_has_is_changed_up_to_ones_own_level() {
    let entries = [None, Some(0), Some(1), Some(2), Some(3)];
    for power in POWERS {
        for listed in [true, false] {
            for old in entries {
                for new in entries {
                    let everyone = Power::Level(old.unwrap_or(0));
                    if !listed && power != everyone && power != Power::Creator {
                        continue;
                    }
                    for needs in [vec![], vec![(1, 1)], vec![(3, 3), (2, 2), (0, 0)]] {
                        let levels = Levels {
                            own: Own {
                                joined: true,
                                power,
                            },
                            needed: -1,
                            listed: listed && power != Power::Creator,
                            default: LevelEdit { old, new },
                            edits: Vec::new(),
                            needs,
                            agreed: None,
                        };
                        assert_eq!(levels.led(), levels.expected(), "{levels:?}");
                    }
                }
            }
        }
    }
}

/// Giving everyone a permission by lowering what it takes asks, taking it
/// from everyone does not, and neither does one that everyone has already.
#[test]
fn a_permission_everyone_gets_is_asked_about_once() {
    let edit = |old, new, agreed| Levels {
        own: Own {
            joined: true,
            power: Power::Level(100),
        },
        needed: 100,
        listed: true,
        default: LevelEdit {
            old: None,
            new: None,
        },
        edits: vec![LevelEdit {
            old: Some(old),
            new: Some(new),
        }],
        needs: vec![(50, 50), (old, new), (0, 0)],
        agreed,
    };
    let entry = |old, new| LevelEdit {
        old: Some(old),
        new: Some(new),
    };
    let default = LevelEdit {
        old: None,
        new: None,
    };
    let done = |old, new| LevelsLed::Done(ROOM, default, vec![entry(old, new)]);
    assert_eq!(edit(50, 0, None).led(), LevelsLed::Asks(vec![1], false));
    assert_eq!(edit(50, 1, None).led(), done(50, 1));
    assert_eq!(edit(0, 50, None).led(), done(0, 50));
    assert_eq!(edit(0, -1, None).led(), done(0, -1));
    assert_eq!(edit(50, 0, Some((ROOM, vec![1], false))).led(), done(50, 0));
    assert_eq!(
        edit(50, 0, Some((ROOM, vec![0], true))).led(),
        LevelsLed::Asks(vec![1], false)
    );
    assert_eq!(
        edit(50, 0, Some((OTHER_ROOM, vec![1], true))).led(),
        LevelsLed::Asks(vec![1], false)
    );
}

// The server access list.

/// A server as the core is given it: the name without its port, and whether
/// it is an IP address.
fn host(name: &ServerName) -> Host {
    Host {
        name: name.host().as_bytes().to_vec(),
        ip: name.is_ip_literal(),
    }
}

/// A list as plain strings, which can be copied and compared.
#[derive(Clone, Debug, PartialEq, Eq)]
struct List {
    allow: Vec<String>,
    deny: Vec<String>,
    ip_literals: bool,
}

fn bytes(entries: &[String]) -> Vec<Vec<u8>> {
    entries
        .iter()
        .map(|entry| entry.as_bytes().to_vec())
        .collect()
}

impl List {
    /// What a room without a list counts as: everyone is let in.
    fn absent() -> Self {
        Self {
            allow: vec!["*".to_owned()],
            deny: Vec::new(),
            ip_literals: true,
        }
    }

    fn acl(&self) -> ServerAcl {
        ServerAcl {
            allow: bytes(&self.allow),
            deny: bytes(&self.deny),
            ip_literals: self.ip_literals,
        }
    }

    fn holds(&self, acl: &ServerAcl) -> bool {
        acl.allow == bytes(&self.allow)
            && acl.deny == bytes(&self.deny)
            && acl.ip_literals == self.ip_literals
    }

    /// Whether ruma lets a server in.
    fn lets_in(&self, server: &ServerName) -> bool {
        RoomServerAclEventContent::new(self.ip_literals, self.allow.clone(), self.deny.clone())
            .is_allowed(server)
    }
}

/// What the user changes in a list.
#[derive(Clone, Debug)]
struct Change {
    allow_add: Vec<String>,
    allow_remove: Vec<String>,
    deny_add: Vec<String>,
    deny_remove: Vec<String>,
    ip_literals: Option<bool>,
}

impl Change {
    fn edit(&self) -> AclEdit {
        AclEdit {
            allow_add: bytes(&self.allow_add),
            allow_remove: bytes(&self.allow_remove),
            deny_add: bytes(&self.deny_add),
            deny_remove: bytes(&self.deny_remove),
            ip_literals: self.ip_literals,
        }
    }

    /// The list with only what the user changed changed: what they took out
    /// is gone however it is spelt, what they put in is there once, and all
    /// the rest is as it was.
    fn applied(&self, list: &List) -> List {
        let half = |held: &[String], remove: &[String], add: &[String]| {
            let mut kept: Vec<String> = held
                .iter()
                .filter(|entry| !remove.iter().any(|gone| gone.eq_ignore_ascii_case(entry)))
                .cloned()
                .collect();
            for entry in add {
                if !kept.iter().any(|held| held.eq_ignore_ascii_case(entry)) {
                    kept.push(entry.clone());
                }
            }
            kept
        };
        List {
            allow: half(&list.allow, &self.allow_remove, &self.allow_add),
            deny: half(&list.deny, &self.deny_remove, &self.deny_add),
            ip_literals: self.ip_literals.unwrap_or(list.ip_literals),
        }
    }
}

/// Server names of few letters, IP addresses, and names with a port.
fn server() -> impl Strategy<Value = OwnedServerName> {
    let name = prop_oneof![
        4 => "[abAB.-]{1,6}",
        2 => select(vec!["hs.test", "matrix.hs.test", "HS.test", "evil.example"])
            .prop_map(str::to_owned),
        2 => select(vec!["1.2.3.4", "1.2.3.44", "[::1]", "[::a]", "[1:2::A:B]"])
            .prop_map(str::to_owned),
    ];
    (name, select(vec!["", "", ":8448"])).prop_map(|(name, port)| {
        OwnedServerName::try_from(name + port).expect("each is a server's name")
    })
}

/// Entries that often match one of those names, and some that match none.
fn entry() -> impl Strategy<Value = String> {
    prop_oneof![
        5 => "[abAB.*?-]{0,6}",
        2 => Just("*".to_owned()),
        4 => select(vec![
            "hs.test", "HS.TEST", "*.hs.test", "*hs.test", "h?.test", "??.test", "*.example",
            "*.*", "1.2.3.*", "1.2.3.4?", "?.?.?.?", "[*]", "[::?]", "[::A]", "[*", "*]", "*:*",
            "**", "*?*", "?", "", "hs.test:8448", "ü", "a b", "[::1]:8448",
        ])
        .prop_map(str::to_owned),
    ]
}

fn list() -> impl Strategy<Value = List> {
    (
        prop_oneof![
            2 => vec(entry(), 0..4),
            2 => Just(vec!["*".to_owned()]),
        ],
        vec(entry(), 0..3),
        any::<bool>(),
    )
        .prop_map(|(allow, deny, ip_literals)| List {
            allow,
            deny,
            ip_literals,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16384))]

    /// A list lets in whom ruma lets in: `*` and `?`, any ASCII case, the
    /// name without its port, deny before allow, and IP addresses apart.
    #[test]
    fn a_list_lets_in_whom_ruma_lets_in(list in list(), server in server()) {
        prop_assert_eq!(
            admits(Some(&list.acl()), &host(&server)),
            list.lets_in(&server)
        );
    }

    /// One entry alone, allowed and denied, which finds a wrong match that
    /// the other entries of a list would hide.
    #[test]
    fn an_entry_matches_what_ruma_matches(entry in entry(), server in server()) {
        let alone = List { allow: vec![entry.clone()], deny: Vec::new(), ip_literals: true };
        let denied = List { deny: vec![entry], ..List::absent() };
        let server_host = host(&server);
        prop_assert_eq!(admits(Some(&alone.acl()), &server_host), alone.lets_in(&server));
        prop_assert_eq!(admits(Some(&denied.acl()), &server_host), denied.lets_in(&server));
    }
}

/// The words of D472: no list lets everyone in, one with nothing allowed
/// nobody, `evil.example` does not cover the servers under it and
/// `*.evil.example` does, and case counts for nothing in ASCII only (where
/// ruma also takes the Kelvin sign for a `k`).
#[test]
fn the_design_s_own_examples_of_a_list_hold() {
    let named = |name: &str| {
        host(&OwnedServerName::try_from(name).expect("a server's name of these tests"))
    };
    for name in ["hs.test", "1.2.3.4", "[::1]:8448"] {
        assert!(admits(None, &named(name)));
        let nobody = List {
            allow: Vec::new(),
            ..List::absent()
        };
        assert!(!admits(Some(&nobody.acl()), &named(name)));
    }
    let denies = |entry: &str, name: &str| {
        let list = List {
            deny: vec![entry.to_owned()],
            ..List::absent()
        };
        !admits(Some(&list.acl()), &named(name))
    };
    assert!(denies("evil.example", "evil.example"));
    assert!(denies("evil.example", "Evil.Example:8448"));
    assert!(!denies("evil.example", "matrix.evil.example"));
    assert!(denies("*.evil.example", "matrix.evil.example"));
    assert!(!denies("*.evil.example", "evil.example"));
    assert!(!denies("evil.example:8448", "evil.example:8448"));
    assert!(denies("k.example", "K.example"));
    assert!(!denies("\u{212a}.example", "k.example"));
}

/// Entries of many `*` on the longest name are judged in bounded time. Any
/// room's administrator can write one, and a matcher that tries every way
/// to share the name out would not end.
#[test]
fn an_entry_of_many_stars_is_judged_in_bounded_time() {
    let (tell, told) = mpsc::channel();
    thread::spawn(move || {
        let name = "a".repeat(255);
        let server = OwnedServerName::try_from(name).expect("the longest name is one");
        let entries = [
            ("*".repeat(1000), true),
            ("*".repeat(1000) + "b", false),
            ("*a".repeat(200) + "*", true),
            ("*a".repeat(200) + "b", false),
            ("*a".repeat(1000) + "*b", false),
            ("*?".repeat(255), true),
            ("*?".repeat(256), false),
        ];
        let answers = entries.map(|(entry, expected)| {
            let list = List {
                allow: vec![entry],
                deny: Vec::new(),
                ip_literals: true,
            };
            admits(Some(&list.acl()), &host(&server)) == expected
        });
        tell.send(answers).expect("the test waits for the answer");
    });
    let answers = told
        .recv_timeout(Duration::from_secs(60))
        .expect("each entry is judged in time");
    assert_eq!(answers, [true; 7]);
}

/// Where the reader of a server's name stands, by the grammar in the
/// specification's appendix: a DNS name or IPv4 address of letters, digits,
/// `-` and `.`, or hexadecimal digits, `:` and `.` between brackets. How
/// long either may be (1 to 255 characters, and 2 to 45 between brackets)
/// is left out: D472 says nothing of an entry that only a name too long or
/// too short would match, such as `[]`, and `entry_fault` finds none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    Start,
    Name,
    Brackets,
    End,
}

impl Place {
    fn after(self, byte: u8) -> Option<Self> {
        let plain = byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'.';
        let inside = byte.is_ascii_hexdigit() || byte == b':' || byte == b'.';
        match self {
            Self::Start if byte == b'[' => Some(Self::Brackets),
            Self::Start | Self::Name if plain => Some(Self::Name),
            Self::Brackets if inside => Some(Self::Brackets),
            Self::Brackets if byte == b']' => Some(Self::End),
            Self::Start | Self::Name | Self::Brackets | Self::End => None,
        }
    }

    /// Where any one character can lead, one of each kind standing for all.
    fn after_any(self) -> impl Iterator<Item = Self> {
        b"ag1-.:[]".iter().filter_map(move |&byte| self.after(byte))
    }
}

/// Whether a server's name of some length matches an entry, by following it
/// through the grammar.
fn some_name_matches(entry: &[u8]) -> bool {
    let mut places = BTreeSet::from([Place::Start]);
    for &byte in entry {
        places = match byte {
            b'*' => {
                let mut open: Vec<Place> = places.iter().copied().collect();
                while let Some(place) = open.pop() {
                    open.extend(place.after_any().filter(|&next| places.insert(next)));
                }
                places
            }
            b'?' => places.into_iter().flat_map(Place::after_any).collect(),
            _ => places
                .into_iter()
                .filter_map(|place| place.after(byte))
                .collect(),
        };
    }
    places.contains(&Place::Name) || places.contains(&Place::End)
}

/// A server's name with some of it given up for `*` and `?`.
fn wildcards_over(name: String) -> impl Strategy<Value = String> {
    let length = name.len();
    vec(select(vec!['=', '=', '=', '?', '*', '-']), length).prop_map(move |kinds| {
        let mut entry = String::new();
        for (character, kind) in name.chars().zip(kinds) {
            match kind {
                '?' => entry.push('?'),
                '*' => entry.push('*'),
                // Taken in by a `*` before it, where there is one.
                '-' if entry.ends_with('*') => {}
                _ => entry.push(character),
            }
        }
        entry
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16384))]

    /// An entry that matches a name ruma takes for a server's is no fault,
    /// and neither is that name itself, without its port.
    #[test]
    fn an_entry_that_matches_a_server_has_no_fault(
        (server, entry) in server().prop_flat_map(|server| {
            let entry = wildcards_over(server.host().to_owned());
            (Just(server), entry)
        }),
    ) {
        prop_assert_eq!(entry_fault(server.host().as_bytes()), None);
        prop_assert_eq!(entry_fault(entry.as_bytes()), None);
    }

    /// An entry with a port is refused with that reason.
    #[test]
    fn an_entry_with_a_port_is_told_so(server in server(), port in 0..=u16::MAX) {
        let entry = format!("{}:{port}", server.host());
        prop_assert!(<&ServerName>::try_from(entry.as_str()).is_ok());
        prop_assert_eq!(entry_fault(entry.as_bytes()), Some(EntryFault::Port));
    }

    /// Any entry at all has a fault exactly when no name made as the
    /// specification's grammar has it matches it, whatever its length.
    #[test]
    fn a_fault_is_an_entry_no_server_can_match(
        entry in prop_oneof!["[ag1.:*?\\[\\]-]{0,7}", "\\[[ag1.:*?-]{0,7}\\]", "[a_ /@ü*?\\[:]{0,4}"],
    ) {
        prop_assert_eq!(
            entry_fault(entry.as_bytes()).is_none(),
            some_name_matches(entry.as_bytes()),
            "{:?}", entry
        );
    }
}

/// The reasons by example, those of the design and one of each kind.
#[test]
fn a_fault_is_named_for_what_is_wrong() {
    for entry in [
        "*",
        "?",
        "hs.test",
        "*.evil.example",
        "1.2.3.4",
        "[::1]",
        "[*]",
        "[1:2::?]",
    ] {
        assert_eq!(entry_fault(entry.as_bytes()), None, "{entry}");
    }
    for (entry, fault) in [
        ("", EntryFault::Empty),
        ("hs.test:8448", EntryFault::Port),
        ("*.hs.test:8448", EntryFault::Port),
        ("1.2.3.4:80", EntryFault::Port),
        ("[::1]:8448", EntryFault::Port),
        ("::1", EntryFault::Port),
        ("https://hs.test", EntryFault::Character),
        ("hs test", EntryFault::Character),
        ("hs_test", EntryFault::Character),
        ("@alice", EntryFault::Character),
        ("ü.example", EntryFault::Character),
        ("[::1", EntryFault::Character),
    ] {
        assert_eq!(entry_fault(entry.as_bytes()), Some(fault), "{entry}");
    }
}

fn change() -> impl Strategy<Value = Change> {
    let few = || prop_oneof![2 => Just(Vec::new()), 3 => vec(entry(), 0..3)];
    (
        few(),
        few(),
        few(),
        few(),
        option::weighted(0.3, any::<bool>()),
    )
        .prop_map(
            |(allow_add, allow_remove, deny_add, deny_remove, ip_literals)| Change {
                allow_add,
                allow_remove,
                deny_add,
                deny_remove,
                ip_literals,
            },
        )
}

/// A change whose additions some server could match, but for one now and
/// then, and whose removals often name what the list holds.
fn sound_change(list: Option<&List>) -> impl Strategy<Value = Change> + use<> {
    let held = list.cloned().unwrap_or_else(List::absent);
    let gone = |held: Vec<String>| {
        let held: Vec<String> = held
            .into_iter()
            .flat_map(|entry| [entry.to_ascii_uppercase(), entry])
            .chain(["hs.test".to_owned()])
            .collect();
        prop_oneof![3 => Just(Vec::new()), 2 => vec(select(held), 1..3)]
    };
    let addition = || {
        prop_oneof![
            30 => entry().prop_map(|entry| match entry_kind(&entry) {
                None => entry,
                Some(_) => "*.example".to_owned(),
            }),
            1 => select(vec!["", "hs.test:8448", "a b"]).prop_map(str::to_owned),
        ]
    };
    let few = || prop_oneof![2 => Just(Vec::new()), 3 => vec(addition(), 0..3)];
    (
        few(),
        gone(held.allow),
        few(),
        gone(held.deny),
        option::weighted(0.3, any::<bool>()),
    )
        .prop_map(
            |(allow_add, allow_remove, deny_add, deny_remove, ip_literals)| Change {
                allow_add,
                allow_remove,
                deny_add,
                deny_remove,
                ip_literals,
            },
        )
}

/// The fault of an entry of these tests, by the grammar and, of the kinds,
/// by what is in it.
fn entry_kind(entry: &str) -> Option<EntryFault> {
    if some_name_matches(entry.as_bytes()) {
        None
    } else if entry.is_empty() {
        Some(EntryFault::Empty)
    } else if entry.ends_with(":8448") {
        Some(EntryFault::Port)
    } else {
        Some(EntryFault::Character)
    }
}

/// An edit of a list, and all it is judged by.
#[derive(Clone, Debug)]
struct Servers {
    own: Own,
    needed: i64,
    list: Option<List>,
    change: Change,
    host: OwnedServerName,
    servers: Vec<OwnedServerName>,
    agreed: Option<(u64, Vec<OwnedServerName>)>,
}

/// What an edit of a list leads to, with the permit read out.
#[derive(Clone, Debug, PartialEq, Eq)]
enum ServersLed {
    Refused(EditRefusal),
    Entry(AclHalf, usize, EntryFault),
    ShutsOutOwn,
    Asks(Vec<usize>),
    Done(u64, List),
}

fn text(entries: &[Vec<u8>]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| String::from_utf8_lossy(entry).into_owned())
        .collect()
}

impl Servers {
    fn led(&self) -> ServersLed {
        let list = self.list.as_ref().map(List::acl);
        let servers: Vec<Host> = self.servers.iter().map(|server| host(server)).collect();
        let agreed = self.agreed.as_ref().map(|(room, names)| ServersAgreed {
            room: *room,
            names: names
                .iter()
                .map(|name| name.host().as_bytes().to_vec())
                .collect(),
        });
        let step = acl_step(
            ROOM,
            self.own,
            self.needed,
            list.as_ref(),
            &self.change.edit(),
            &host(&self.host),
            &servers,
            agreed.as_ref(),
        );
        match step {
            AclStep::Refuse(why) => ServersLed::Refused(why),
            AclStep::Entry(half, place, fault) => ServersLed::Entry(half, place, fault),
            AclStep::ShutsOutOwn => ServersLed::ShutsOutOwn,
            AclStep::Ask(out) => ServersLed::Asks(out),
            AclStep::Do(permit) => ServersLed::Done(
                permit.room(),
                List {
                    allow: text(&permit.list().allow),
                    deny: text(&permit.list().deny),
                    ip_literals: permit.list().ip_literals,
                },
            ),
        }
    }

    fn expected(&self) -> ServersLed {
        if !self.own.joined {
            return ServersLed::Refused(EditRefusal::NotInRoom);
        }
        if !reaches(self.own.power, self.needed) {
            return ServersLed::Refused(EditRefusal::Level(self.needed));
        }
        for (half, added) in [
            (AclHalf::Allow, &self.change.allow_add),
            (AclHalf::Deny, &self.change.deny_add),
        ] {
            for (place, entry) in added.iter().enumerate() {
                if let Some(fault) = entry_kind(entry) {
                    return ServersLed::Entry(half, place, fault);
                }
            }
        }
        let before = self.list.clone().unwrap_or_else(List::absent);
        let after = self.change.applied(&before);
        if after == before {
            return ServersLed::Refused(EditRefusal::Unchanged);
        }
        if !after.lets_in(&self.host) {
            return ServersLed::ShutsOutOwn;
        }
        let out: Vec<usize> = (0..self.servers.len())
            .filter(|&at| before.lets_in(&self.servers[at]) && !after.lets_in(&self.servers[at]))
            .collect();
        let agreed = self.agreed.as_ref().is_some_and(|(room, names)| {
            *room == ROOM
                && out.iter().all(|&at| {
                    names
                        .iter()
                        .any(|name| name.host() == self.servers[at].host())
                })
        });
        if out.is_empty() || agreed {
            ServersLed::Done(ROOM, after)
        } else {
            ServersLed::Asks(out)
        }
    }
}

fn servers() -> impl Strategy<Value = Servers> {
    let own = (
        prop::bool::weighted(0.97),
        select(vec![
            Power::Creator,
            Power::Level(2),
            Power::Level(1),
            Power::Level(0),
        ]),
    )
        .prop_map(|(joined, power)| Own { joined, power });
    let members = vec(server(), 0..5);
    (option::weighted(0.8, list()), members).prop_flat_map(move |(list, servers)| {
        let agreed = option::weighted(
            0.6,
            (
                prop_oneof![4 => Just(ROOM), 1 => Just(OTHER_ROOM)],
                prop_oneof![
                    Just(servers.clone()),
                    subsequence(servers.clone(), 0..=servers.len()).prop_shuffle(),
                ],
            ),
        );
        (
            own.clone(),
            select(vec![0, 0, 1, 2]),
            sound_change(list.as_ref()),
            server(),
            agreed,
        )
            .prop_map(move |(own, needed, change, host, agreed)| Servers {
                own,
                needed,
                list: list.clone(),
                change,
                host,
                servers: servers.clone(),
                agreed,
            })
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16384))]

    /// Only what the user changed is changed in the list the room holds now.
    #[test]
    fn an_edited_list_keeps_what_the_user_did_not_change(
        list in option::weighted(0.8, list()),
        change in change(),
    ) {
        let expected = change.applied(&list.clone().unwrap_or_else(List::absent));
        let acl = edited(list.as_ref().map(List::acl).as_ref(), &change.edit());
        prop_assert!(expected.holds(&acl), "{:?} is not {:?}", acl, expected);
    }

    /// A list goes out when the account may send it, some server could match
    /// each new entry, it changes something, it lets the account's own server
    /// in, and the user agreed to each server it newly shuts out.
    #[test]
    fn a_list_is_sent_only_with_every_server_it_shuts_out_agreed_to(edit in servers()) {
        prop_assert_eq!(edit.led(), edit.expected());
    }

    /// No agreement sends a list that shuts the account's own server out,
    /// though it names that server.
    #[test]
    fn no_answer_shuts_out_the_account_s_own_server(edit in servers()) {
        let mut edit = edit;
        edit.servers.push(edit.host.clone());
        edit.agreed = Some((ROOM, edit.servers.clone()));
        if let ServersLed::Done(_, list) = edit.led() {
            prop_assert!(list.lets_in(&edit.host));
        }
    }
}

/// An entry nothing can match that the room holds already can be taken out,
/// and does not stand in the way of another edit: only what is added is
/// checked.
#[test]
fn a_faulty_entry_the_room_holds_can_be_taken_out() {
    let edit = |allow_add: &[&str], deny_remove: &[&str]| Servers {
        own: Own {
            joined: true,
            power: Power::Level(50),
        },
        needed: 50,
        list: Some(List {
            allow: vec!["*".to_owned()],
            deny: vec!["evil.example:8448".to_owned()],
            ip_literals: false,
        }),
        change: Change {
            allow_add: allow_add.iter().map(|&entry| entry.to_owned()).collect(),
            allow_remove: Vec::new(),
            deny_add: Vec::new(),
            deny_remove: deny_remove.iter().map(|&entry| entry.to_owned()).collect(),
            ip_literals: None,
        },
        host: OwnedServerName::try_from("hs.test").expect("a server's name"),
        servers: Vec::new(),
        agreed: None,
    };
    for (allow_add, deny_remove) in [
        (&[][..], &["evil.example:8448"][..]),
        (&["hs.test"][..], &[][..]),
    ] {
        let edit = edit(allow_add, deny_remove);
        assert!(matches!(edit.led(), ServersLed::Done(..)), "{edit:?}");
        assert_eq!(edit.led(), edit.expected());
    }
}
