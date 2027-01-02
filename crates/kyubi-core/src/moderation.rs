// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Moderation: what an account may do to a person in a room or to the room
//! itself, and which steps ask first.
//!
//! Component 115 of [verification.md](../../../docs/verification.md),
//! "Moderation", for D470 to D473 of
//! [architecture.md](../../../docs/architecture.md#decision-records),
//! properties MO-1 to MO-15, MO-21, MO-22 and MO-24.
//!
//! - [`act_step`] says what an act on a person leads to: a refusal, a
//!   question to the user first, or an [`ActPermit`], which the call that
//!   sends the request takes by value. An ask about many people, or about one
//!   person in many rooms, is this step once for each (room, person) pair,
//!   from the facts just before that pair's request;
//! - [`answer_step`] says it of an act that answers a request to join, and
//!   lets in only who asks still;
//! - [`edit_step`] says the same of an edit of one of the room's settings,
//!   with an [`EditPermit`];
//! - [`levels_step`] says it of an edit of the power levels other than a
//!   person's own: which entry the account may not change, which permissions
//!   everyone would get and whether the account's own level falls, with a
//!   [`LevelsPermit`] that holds the edits;
//! - [`server_acl`] says it of the server access list, with a permit that
//!   holds the list.
//!
//! What is allowed follows the authorization rules of room version 12. The
//! homeserver judges each event again: a step here says what the account may
//! do by the state its client read, so that kyubi neither offers nor sends
//! what the servers would reject. Rooms and people are the shell's interned
//! keys, never Matrix identifiers.
use crate::membership::JoinRule;
use crate::room_list::Membership;
use vstd::prelude::*;

pub mod server_acl;

verus! {

/// A person's power in a room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Power {
    /// A creator of a room whose version gives its creators unlimited power:
    /// above every number. The creator of an older room is a [`Self::Level`]
    /// like anyone else.
    Creator,
    /// The effective power level: the person's own entry, or the room's
    /// default where they have none.
    Level(i64),
}

/// The account that acts, in the room it acts in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Own {
    /// Whether the account has joined the room.
    pub joined: bool,
    /// Its power there.
    pub power: Power,
}

/// The person acted on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Person {
    /// Whether this is the account itself.
    pub own: bool,
    /// Their membership of the room; `None` when they were never in it.
    pub membership: Option<Membership>,
    /// Their effective power.
    pub power: Power,
    /// Whether the power levels' `users` holds an entry of their own, so
    /// that their level is not the room's default.
    pub listed: bool,
}

/// The power levels a room asks for, with the defaults of the room's version
/// where its power levels name none.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Needs {
    /// For an invitation.
    pub invite: i64,
    /// For a removal.
    pub kick: i64,
    /// For a ban.
    pub ban: i64,
    /// For sending `m.room.power_levels`.
    pub power_levels: i64,
}

/// What is done to a person.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// Invite them, which also grants a request to join.
    Invite,
    /// Remove them, which also takes back an invitation or turns down a
    /// request to join.
    Remove,
    /// Ban them, whether or not they are in the room.
    Ban,
    /// Lift their ban.
    Unban,
    /// Give them this power level.
    SetLevel(i64),
}

/// Why an act on a person is refused.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The account has not joined the room.
    NotInRoom,
    /// The act is on the account itself. Leaving is
    /// [`membership`](crate::membership)'s.
    Yourself,
    /// The person is a creator, whom nobody acts on.
    Creator,
    /// The account's power does not reach this level, which the room asks
    /// for.
    Level(i64),
    /// The person's power is not below the account's.
    Rank,
    /// The level given is above the account's own.
    AboveOwn,
    /// The person is not in the room, not invited and has not asked to join.
    NotThere,
    /// The person has joined, or is invited already.
    AlreadyIn,
    /// The person is banned, so the ban has to be lifted instead.
    IsBanned,
    /// The person to ban is banned already.
    AlreadyBanned,
    /// The person whose ban is to be lifted is not banned.
    NotBanned,
    /// The person has that power level already.
    Unchanged,
    /// The person to let in does not ask to join, or not any more. Only
    /// [`answer_step`] says so.
    NotAsking,
}

/// What the account could not take back itself.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Lasting {
    /// Someone else gets the account's own power level, so the account can
    /// no longer lower it.
    Equal,
    /// The account lowers its own power level and cannot raise it again.
    OwnLevel,
    /// The account's power reaches a ban and not the lifting of one, which
    /// takes the level of a removal as well.
    NoUnban,
}

/// A question about one act on one person in one room: what the user is asked
/// and, once they agreed, all that they agreed to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ActQuestion {
    /// The room.
    pub room: u64,
    /// The person.
    pub user: u64,
    /// What would be done to them.
    pub act: Act,
    /// Their membership when the question was made, which says what the act
    /// is: a removal turns down who asked to join, takes back an invitation,
    /// or puts out who has joined.
    pub membership: Option<Membership>,
    /// What the account could not take back, which the question warns of.
    pub lasting: Option<Lasting>,
}

/// How the user asked for an act, and what they agreed to since.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Asked {
    /// The question the user agreed to, as [`ActStep::Ask`] held it; `None`
    /// before they agreed to any.
    pub agreed: Option<ActQuestion>,
    /// Whether the ask holds more than one (room, person) pair.
    pub many: bool,
    /// Whether the list came from a pattern or from "everywhere".
    pub pattern: bool,
    /// Whether a command came with `--yes`, which answers whatever is asked but
    /// for what is lasting.
    pub yes: bool,
}

/// MO-5. Whether one power is above another: a creator above every number, a
/// number above the smaller ones, and nobody above a creator.
pub closed spec fn spec_above(one: Power, other: Power) -> bool {
    match (one, other) {
        (Power::Creator, Power::Level(_)) => true,
        (Power::Level(a), Power::Level(b)) => a > b,
        (_, Power::Creator) => false,
    }
}

/// MO-4. Whether a power reaches the level a room asks for: a creator's
/// always, and a number from that level on.
pub open(crate) spec fn spec_reaches(own: Power, needed: i64) -> bool {
    match own {
        Power::Creator => true,
        Power::Level(level) => level >= needed,
    }
}

/// MO-4. The level a room asks for before an act: the act's own, and for
/// lifting a ban the higher of a ban's and a removal's, since both are asked
/// for.
pub closed spec fn spec_needed(act: Act, needs: Needs) -> i64 {
    match act {
        Act::Invite => needs.invite,
        Act::Remove => needs.kick,
        Act::Ban => needs.ban,
        Act::Unban => if needs.ban > needs.kick {
            needs.ban
        } else {
            needs.kick
        },
        Act::SetLevel(_) => needs.power_levels,
    }
}

/// MO-3. What about the person leaves an act nothing to do, whoever asks.
pub closed spec fn spec_pointless(act: Act, person: Person) -> Option<Refusal> {
    match (act, person.membership) {
        (Act::Invite, Some(Membership::Joined | Membership::Invited)) => Some(Refusal::AlreadyIn),
        (Act::Invite, Some(Membership::Banned)) => Some(Refusal::IsBanned),
        (Act::Remove, None | Some(Membership::Left)) => Some(Refusal::NotThere),
        (Act::Remove, Some(Membership::Banned)) => Some(Refusal::IsBanned),
        (Act::Ban, Some(Membership::Banned)) => Some(Refusal::AlreadyBanned),
        (Act::Unban, Some(Membership::Banned)) => None,
        (Act::Unban, _) => Some(Refusal::NotBanned),
        (Act::SetLevel(level), _) => if person.power == Power::Level(level) {
            Some(Refusal::Unchanged)
        } else {
            None
        },
        _ => None,
    }
}

/// MO-5. Whether an act asks for more power than the person has: a removal, a
/// ban and its lifting always, a power level where it changes someone else's
/// own entry, and an invitation never.
pub closed spec fn spec_asks_rank(act: Act, person: Person) -> bool {
    match act {
        Act::Invite => false,
        Act::Remove | Act::Ban | Act::Unban => true,
        Act::SetLevel(_) => !person.own && person.listed,
    }
}

/// MO-1 to MO-6. Why an act is refused, the first reason that holds; `None`
/// when it is allowed.
pub closed spec fn spec_act_refusal(act: Act, own: Own, needs: Needs, person: Person) -> Option<
    Refusal,
> {
    if !own.joined {
        Some(Refusal::NotInRoom)
    } else if person.own && !(act is SetLevel) {
        Some(Refusal::Yourself)
    } else if person.power is Creator && !(act is Invite) {
        Some(Refusal::Creator)
    } else if spec_pointless(act, person) is Some {
        spec_pointless(act, person)
    } else if !spec_reaches(own.power, spec_needed(act, needs)) {
        Some(Refusal::Level(spec_needed(act, needs)))
    } else if spec_asks_rank(act, person) && !spec_above(own.power, person.power) {
        Some(Refusal::Rank)
    } else if act is SetLevel && spec_above(Power::Level(act->SetLevel_0), own.power) {
        Some(Refusal::AboveOwn)
    } else {
        None
    }
}

/// MO-7. What an allowed act does that the account could not take back: it
/// makes someone its equal, lowers itself, or bans where its power does not
/// reach what lifting the ban asks for.
pub closed spec fn spec_lasting(act: Act, own: Own, needs: Needs, person: Person) -> Option<
    Lasting,
> {
    match act {
        Act::SetLevel(level) => if person.own {
            Some(Lasting::OwnLevel)
        } else if spec_above(own.power, Power::Level(level)) {
            None
        } else {
            Some(Lasting::Equal)
        },
        Act::Ban => if spec_reaches(own.power, spec_needed(Act::Unban, needs)) {
            None
        } else {
            Some(Lasting::NoUnban)
        },
        Act::Invite | Act::Remove | Act::Unban => None,
    }
}

/// MO-7. The question about an act, by what the facts are now.
pub closed spec fn spec_question(
    room: u64,
    user: u64,
    act: Act,
    own: Own,
    needs: Needs,
    person: Person,
) -> ActQuestion {
    ActQuestion {
        room,
        user,
        act,
        membership: person.membership,
        lasting: spec_lasting(act, own, needs, person),
    }
}

/// MO-8. Whether an allowed act waits for the user's answer to a question,
/// given or not.
pub closed spec fn spec_asks_first(act: Act, lasting: Option<Lasting>, asked: Asked) -> bool {
    act is Remove || act is Ban || asked.many || asked.pattern || lasting is Some
}

/// MO-9. Whether the question as it is now has its answer: the user agreed to
/// one about the same room, person, act and membership that warned of
/// everything that is lasting now, or gave `--yes` and nothing is lasting. One
/// `--yes` stands for one person, for many and for a pattern alike (D466).
pub closed spec fn spec_answered(now: ActQuestion, asked: Asked) -> bool {
    ||| asked.agreed matches Some(agreed) && (now.lasting is None || agreed.lasting == now.lasting)
        && agreed == (ActQuestion { lasting: agreed.lasting, ..now })
    ||| asked.yes && now.lasting is None
}

/// MO-9. Whether what the user agreed to is about this act on this person in
/// this room, with this membership.
pub open spec fn spec_is_about(
    agreed: Option<ActQuestion>,
    room: u64,
    user: u64,
    act: Act,
    membership: Option<Membership>,
) -> bool {
    agreed matches Some(question) && question.room == room && question.user == user && question.act
        == act && question.membership == membership
}

/// MO-1 to MO-10. What an act on a person leads to.
pub closed spec fn spec_act_step(
    room: u64,
    user: u64,
    act: Act,
    own: Own,
    needs: Needs,
    person: Person,
    asked: Asked,
) -> ActStepModel {
    let question = spec_question(room, user, act, own, needs, person);
    match spec_act_refusal(act, own, needs, person) {
        Some(refusal) => ActStepModel::Refuse(refusal),
        None => if spec_asks_first(act, question.lasting, asked) && !spec_answered(
            question,
            asked,
        ) {
            ActStepModel::Ask(question)
        } else {
            ActStepModel::Do(ActModel { room, user, act })
        },
    }
}

/// MO-10. Whether these facts lead to this act: what holds of every
/// [`ActPermit`] and the facts it was issued under.
pub closed spec fn spec_act_allowed(facts: ActFacts, act: ActModel) -> bool {
    spec_act_step(act.room, act.user, act.act, facts.own, facts.needs, facts.person, facts.asked)
        == ActStepModel::Do(act)
}

/// What an [`ActPermit`] names.
pub ghost struct ActModel {
    /// The room.
    pub room: u64,
    /// The person.
    pub user: u64,
    /// What is done to them.
    pub act: Act,
}

/// The facts [`act_step`] was given, besides the room, the person and the
/// act, when it issued an [`ActPermit`].
pub ghost struct ActFacts {
    /// The account in the room.
    pub own: Own,
    /// The levels the room asks for.
    pub needs: Needs,
    /// The person there.
    pub person: Person,
    /// How the user asked, and what they agreed to.
    pub asked: Asked,
}

/// What an act leads to, as the specification reads it: an [`ActStep`] with
/// what its permit names in the permit's place.
pub ghost enum ActStepModel {
    /// [`ActStep::Refuse`].
    Refuse(Refusal),
    /// [`ActStep::Ask`].
    Ask(ActQuestion),
    /// [`ActStep::Do`].
    Do(ActModel),
}

/// The permission for one act on one person in one room. Its fields are
/// private and it cannot be copied: the only way to one is [`act_step`], and
/// the call that sends the request takes it by value.
pub struct ActPermit {
    /// The room.
    room: u64,
    /// The person.
    user: u64,
    /// What is done to them.
    act: Act,
    /// The facts the permit was issued under. It is ghost state, erased from
    /// the built code; the underscore tells rustc the field is unread there
    /// on purpose.
    _issued: Ghost<ActFacts>,
}

impl View for ActPermit {
    type V = ActModel;

    closed spec fn view(&self) -> ActModel {
        ActModel { room: self.room, user: self.user, act: self.act }
    }
}

impl ActPermit {
    /// The facts this permit was issued under.
    pub closed spec fn issued_under(self) -> ActFacts {
        self._issued@
    }

    /// MO-10. The facts the permit was issued under lead to the act it names.
    #[verifier::type_invariant]
    spec fn issued_for_this_act(self) -> bool {
        spec_act_allowed(self._issued@, self@)
    }

    /// The room acted in. The call that takes the permit checks that it acts
    /// in this room.
    ///
    /// MO-10: the permit satisfies its invariant.
    pub fn room(&self) -> (room: u64)
        ensures
            room == self@.room,
            spec_act_allowed(self.issued_under(), self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.room
    }

    /// The person acted on.
    ///
    /// MO-10: the permit satisfies its invariant.
    pub fn user(&self) -> (user: u64)
        ensures
            user == self@.user,
            spec_act_allowed(self.issued_under(), self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.user
    }

    /// What is done to them.
    ///
    /// MO-10: the permit satisfies its invariant.
    pub fn act(&self) -> (act: Act)
        ensures
            act == self@.act,
            spec_act_allowed(self.issued_under(), self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.act
    }
}

/// What an act on a person leads to. It is not `Copy` and not `Clone`, since
/// it may carry a permit.
pub enum ActStep {
    /// Nothing is sent, and the user is told why.
    Refuse(Refusal),
    /// Nothing is sent yet: the user is asked this first, and warned of what
    /// it names as lasting. The same act comes again when they agree, with
    /// this question in [`Asked::agreed`].
    Ask(ActQuestion),
    /// Send what the permit names.
    Do(ActPermit),
}

impl View for ActStep {
    type V = ActStepModel;

    closed spec fn view(&self) -> ActStepModel {
        match self {
            ActStep::Refuse(refusal) => ActStepModel::Refuse(*refusal),
            ActStep::Ask(question) => ActStepModel::Ask(*question),
            ActStep::Do(permit) => ActStepModel::Do(permit@),
        }
    }
}

/// Whether a power reaches the level a room asks for, as `spec_reaches`.
pub(crate) fn reaches(own: Power, needed: i64) -> (reached: bool)
    ensures
        reached == spec_reaches(own, needed),
{
    match own {
        Power::Creator => true,
        Power::Level(level) => level >= needed,
    }
}

/// Whether one power is above another, as `spec_above`.
fn above(one: Power, other: Power) -> (is_above: bool)
    ensures
        is_above == spec_above(one, other),
{
    match (one, other) {
        (Power::Creator, Power::Level(_)) => true,
        (Power::Level(a), Power::Level(b)) => a > b,
        (_, Power::Creator) => false,
    }
}

/// The level a room asks for before an act, as `spec_needed`.
fn needed_for(act: Act, needs: Needs) -> (needed: i64)
    ensures
        needed == spec_needed(act, needs),
{
    match act {
        Act::Invite => needs.invite,
        Act::Remove => needs.kick,
        Act::Ban => needs.ban,
        Act::Unban => if needs.ban > needs.kick {
            needs.ban
        } else {
            needs.kick
        },
        Act::SetLevel(_) => needs.power_levels,
    }
}

/// What about the person leaves an act nothing to do, as `spec_pointless`.
fn pointless(act: Act, person: Person) -> (why: Option<Refusal>)
    ensures
        why == spec_pointless(act, person),
{
    match (act, person.membership) {
        (Act::Invite, Some(Membership::Joined | Membership::Invited)) => Some(Refusal::AlreadyIn),
        (Act::Invite | Act::Remove, Some(Membership::Banned)) => Some(Refusal::IsBanned),
        (Act::Remove, None | Some(Membership::Left)) => Some(Refusal::NotThere),
        (Act::Ban, Some(Membership::Banned)) => Some(Refusal::AlreadyBanned),
        (Act::Unban, Some(Membership::Banned)) => None,
        (Act::Unban, _) => Some(Refusal::NotBanned),
        (Act::SetLevel(level), _) => match person.power {
            Power::Level(held) if held == level => Some(Refusal::Unchanged),
            _ => None,
        },
        _ => None,
    }
}

/// Why an act is refused, as `spec_act_refusal`.
fn act_refusal(act: Act, own: Own, needs: Needs, person: Person) -> (why: Option<Refusal>)
    ensures
        why == spec_act_refusal(act, own, needs, person),
{
    if !own.joined {
        return Some(Refusal::NotInRoom);
    }
    if person.own && !matches!(act, Act::SetLevel(_)) {
        return Some(Refusal::Yourself);
    }
    if matches!(person.power, Power::Creator) && !matches!(act, Act::Invite) {
        return Some(Refusal::Creator);
    }
    if let Some(why) = pointless(act, person) {
        return Some(why);
    }
    let needed = needed_for(act, needs);
    if !reaches(own.power, needed) {
        return Some(Refusal::Level(needed));
    }
    let asks_rank = match act {
        Act::Invite => false,
        Act::Remove | Act::Ban | Act::Unban => true,
        Act::SetLevel(_) => !person.own && person.listed,
    };
    if asks_rank && !above(own.power, person.power) {
        return Some(Refusal::Rank);
    }
    match act {
        Act::SetLevel(level) if above(Power::Level(level), own.power) => Some(Refusal::AboveOwn),
        _ => None,
    }
}

/// What the account could not take back of an act, as `spec_lasting`.
fn lasting_of(act: Act, own: Own, needs: Needs, person: Person) -> (lasting: Option<Lasting>)
    ensures
        lasting == spec_lasting(act, own, needs, person),
{
    match act {
        Act::SetLevel(level) => if person.own {
            Some(Lasting::OwnLevel)
        } else if above(own.power, Power::Level(level)) {
            None
        } else {
            Some(Lasting::Equal)
        },
        Act::Ban => if reaches(own.power, needed_for(Act::Unban, needs)) {
            None
        } else {
            Some(Lasting::NoUnban)
        },
        Act::Invite | Act::Remove | Act::Unban => None,
    }
}

/// Whether two acts are the same. The solver does not see through `==` on an
/// enum, here and in the comparisons below.
fn same_act(one: Act, other: Act) -> (same: bool)
    ensures
        same == (one == other),
{
    match (one, other) {
        (Act::Invite, Act::Invite)
        | (Act::Remove, Act::Remove)
        | (Act::Ban, Act::Ban)
        | (Act::Unban, Act::Unban) => true,
        (Act::SetLevel(a), Act::SetLevel(b)) => a == b,
        _ => false,
    }
}

/// Whether two memberships are the same.
fn same_membership(one: Option<Membership>, other: Option<Membership>) -> (same: bool)
    ensures
        same == (one == other),
{
    matches!(
        (one, other),
        (None, None)
        | (Some(Membership::Joined), Some(Membership::Joined))
        | (Some(Membership::Left), Some(Membership::Left))
        | (Some(Membership::Invited), Some(Membership::Invited))
        | (Some(Membership::Knocked), Some(Membership::Knocked))
        | (Some(Membership::Banned), Some(Membership::Banned))
    )
}

/// Whether two questions warn of the same.
fn same_lasting(one: Option<Lasting>, other: Option<Lasting>) -> (same: bool)
    ensures
        same == (one == other),
{
    matches!(
        (one, other),
        (None, None)
        | (Some(Lasting::Equal), Some(Lasting::Equal))
        | (Some(Lasting::OwnLevel), Some(Lasting::OwnLevel))
        | (Some(Lasting::NoUnban), Some(Lasting::NoUnban))
    )
}

/// Whether the question as it is now has its answer, as `spec_answered`.
fn answered(now: ActQuestion, asked: Asked) -> (is_answered: bool)
    ensures
        is_answered == spec_answered(now, asked),
{
    let agreed = match asked.agreed {
        Some(agreed) => agreed.room == now.room && agreed.user == now.user && same_act(
            agreed.act,
            now.act,
        ) && same_membership(agreed.membership, now.membership) && (now.lasting.is_none()
            || same_lasting(agreed.lasting, now.lasting)),
        None => false,
    };
    agreed || asked.yes && now.lasting.is_none()
}

/// Decides what an act on a person in a room leads to. `room` and `user` are
/// the shell's interned keys. `own`, `needs` and `person` are read from the
/// room's state just before the act; `person.own` holds exactly when `user`
/// is the account, and then `person.power` is `own.power`.
///
/// - MO-1: outside the room nothing is done, and to oneself nothing but
///   setting one's level.
/// - MO-2: nothing is done to a creator, but that one who is not in the room
///   can be invited. An invitation is never refused with `Creator`: for one
///   who is in the room the reason is MO-3's.
/// - MO-3: an act with nothing to do is refused, with the reason.
/// - MO-4: the account's power reaches the level the room asks for, for
///   lifting a ban both a ban's and a removal's.
/// - MO-5: a removal, a ban, its lifting and a change of someone else's own
///   entry need more power than the person has, and nobody gives a level above
///   their own.
/// - MO-6: of several reasons the first in this order is given: `NotInRoom`,
///   `Yourself`, `Creator`, the reason of MO-3, `Level`, `Rank`, `AboveOwn`.
/// - MO-7: `Ask` names this room, person and act, the membership the person
///   has, and what the account could not take back.
/// - MO-8: a removal, a ban, one act of many, one of a list from a pattern and
///   what is lasting ask first, and nothing else does.
/// - MO-9: the user's agreement answers the question where it was given to one
///   about the same room, person, act and membership, unless something is
///   lasting now that it was not warned of; `--yes` answers it too, for one
///   person, many or a pattern, but for what is lasting.
/// - MO-10: the permit names this room, this person and this act, and was
///   issued under these facts.
/// - MO-21: the function has no precondition and never panics.
pub fn act_step(
    room: u64,
    user: u64,
    act: Act,
    own: Own,
    needs: Needs,
    person: Person,
    asked: Asked,
) -> (answer: ActStep)
    ensures
        answer@ == spec_act_step(room, user, act, own, needs, person, asked),
        // MO-1.
        answer == ActStep::Refuse(Refusal::NotInRoom) <==> !own.joined,
        answer == ActStep::Refuse(Refusal::Yourself) <==> own.joined && person.own && !(
        act is SetLevel),
        // MO-2.
        answer == ActStep::Refuse(Refusal::Creator) <==> {
            &&& own.joined
            &&& person.power is Creator
            &&& act is SetLevel || !person.own && (act is Remove || act is Ban || act is Unban)
        },
        // MO-3. What is so already; only an invitation looks past a creator.
        answer == ActStep::Refuse(Refusal::AlreadyIn) <==> {
            &&& own.joined && !person.own && act is Invite
            &&& person.membership == Some(Membership::Joined) || person.membership == Some(
                Membership::Invited,
            )
        },
        answer == ActStep::Refuse(Refusal::NotThere) <==> {
            &&& own.joined && !person.own && person.power is Level && act is Remove
            &&& person.membership is None || person.membership == Some(Membership::Left)
        },
        answer == ActStep::Refuse(Refusal::IsBanned) <==> {
            &&& own.joined && !person.own && person.membership == Some(Membership::Banned)
            &&& act is Invite || act is Remove && person.power is Level
        },
        answer == ActStep::Refuse(Refusal::AlreadyBanned) <==> {
            &&& own.joined && !person.own && person.power is Level && act is Ban
            &&& person.membership == Some(Membership::Banned)
        },
        answer == ActStep::Refuse(Refusal::NotBanned) <==> {
            &&& own.joined && !person.own && person.power is Level && act is Unban
            &&& person.membership != Some(Membership::Banned)
        },
        answer == ActStep::Refuse(Refusal::Unchanged) <==> {
            &&& own.joined && act is SetLevel
            &&& person.power == Power::Level(act->SetLevel_0)
        },
        // MO-7. What a question is about, and what it warns of.
        answer is Ask ==> spec_is_about(Some(answer->Ask_0), room, user, act, person.membership),
        answer is Ask ==> (answer->Ask_0.lasting == Some(Lasting::OwnLevel) <==> person.own),
        answer is Ask ==> (answer->Ask_0.lasting == Some(Lasting::Equal) <==> {
            &&& !person.own && act is SetLevel
            &&& own.power == Power::Level(act->SetLevel_0)
        }),
        answer is Ask ==> (answer->Ask_0.lasting == Some(Lasting::NoUnban) <==> {
            &&& act is Ban
            &&& own.power is Level && own.power->Level_0 < needs.kick
        }),
        // MO-8 and MO-9. Without an answer about this very act nothing of this
        // kind is done, and `--yes` is none for what is lasting.
        answer is Do && (act is Remove || act is Ban || asked.many || asked.pattern) ==> asked.yes
            || spec_is_about(asked.agreed, room, user, act, person.membership),
        // MO-9. Behind `--yes` nothing asks but what is lasting, a pattern no more
        // than a name.
        answer is Ask && asked.yes ==> answer->Ask_0.lasting is Some,
        answer is Do && act is SetLevel && person.own ==> spec_is_about(
            asked.agreed,
            room,
            user,
            act,
            person.membership,
        ) && asked.agreed->0.lasting == Some(Lasting::OwnLevel),
        answer is Do && act is Ban && own.power is Level && own.power->Level_0 < needs.kick
            ==> spec_is_about(asked.agreed, room, user, act, person.membership)
            && asked.agreed->0.lasting == Some(Lasting::NoUnban),
        // MO-10.
        answer matches ActStep::Do(permit) ==> permit@ == (ActModel { room, user, act })
            && permit.issued_under() == (ActFacts { own, needs, person, asked }),
{
    if let Some(refusal) = act_refusal(act, own, needs, person) {
        return ActStep::Refuse(refusal);
    }
    let question = ActQuestion {
        room,
        user,
        act,
        membership: person.membership,
        lasting: lasting_of(act, own, needs, person),
    };
    let asks_first = matches!(act, Act::Remove | Act::Ban) || asked.many || asked.pattern
        || question.lasting.is_some();
    if asks_first && !answered(question, asked) {
        return ActStep::Ask(question);
    }
    ActStep::Do(
        ActPermit { room, user, act, _issued: Ghost(ActFacts { own, needs, person, asked }) },
    )
}

/// MO-24. What an act leads to that answers somebody's request to join: what it
/// leads to anyway, but that nobody is invited who does not ask.
pub closed spec fn spec_answer_step(
    room: u64,
    user: u64,
    act: Act,
    own: Own,
    needs: Needs,
    person: Person,
    asked: Asked,
) -> ActStepModel {
    let step = spec_act_step(room, user, act, own, needs, person, asked);
    if act is Invite && !(step is Refuse) && person.membership != Some(Membership::Knocked) {
        ActStepModel::Refuse(Refusal::NotAsking)
    } else {
        step
    }
}

/// Decides what an act on a person leads to that answers their request to
/// join a room: letting them in (`Act::Invite`), turning them down
/// (`Act::Remove`) or banning them. The arguments are [`act_step`]'s, and
/// `person.membership` is the one read just before the act: the request may be
/// gone since the user saw it.
///
/// - MO-24: it is [`act_step`]'s answer, but that an invitation which that one
///   would do or ask about is refused with `NotAsking` where the person does
///   not ask to join: they withdrew, were turned down, or were never known
///   there. A removal and a ban of somebody who does not ask any more are not
///   refused for that: they ask first, and the question names the membership.
/// - MO-21: the function has no precondition and never panics.
pub fn answer_step(
    room: u64,
    user: u64,
    act: Act,
    own: Own,
    needs: Needs,
    person: Person,
    asked: Asked,
) -> (answer: ActStep)
    ensures
        answer@ == spec_answer_step(room, user, act, own, needs, person, asked),
        // MO-24. Whoever is let in asks, and nothing the user agreed to or gave
        // with the command stands in for it.
        act is Invite && !(answer is Refuse) ==> person.membership == Some(Membership::Knocked),
        answer == ActStep::Refuse(Refusal::NotAsking) <==> {
            &&& own.joined && !person.own && act is Invite
            &&& person.membership is None || person.membership == Some(Membership::Left)
            &&& own.power is Creator || own.power->Level_0 >= needs.invite
        },
        // Whoever asks is let in without a question, one by one and by name.
        act is Invite && person.membership == Some(Membership::Knocked) && own.joined && !person.own
            && (own.power is Creator || own.power->Level_0 >= needs.invite) ==> !(answer is Refuse)
            && (!asked.many && !asked.pattern ==> answer is Do),
        // The other reasons not to let somebody in are given as they were.
        act is Invite ==> {
            &&& answer == ActStep::Refuse(Refusal::NotInRoom) <==> !own.joined
            &&& answer == ActStep::Refuse(Refusal::Yourself) <==> own.joined && person.own
            &&& answer == ActStep::Refuse(Refusal::AlreadyIn) <==> own.joined && !person.own && (
            person.membership == Some(Membership::Joined) || person.membership == Some(
                Membership::Invited,
            ))
            &&& answer == ActStep::Refuse(Refusal::IsBanned) <==> own.joined && !person.own
                && person.membership == Some(Membership::Banned)
            &&& answer == ActStep::Refuse(Refusal::Level(needs.invite)) <==> {
                &&& own.joined && !person.own
                &&& own.power is Level && own.power->Level_0 < needs.invite
                &&& person.membership is None || person.membership == Some(Membership::Left)
                    || person.membership == Some(Membership::Knocked)
            }
        },
        // Nobody is turned down or banned but by an answer about them as they
        // are now, or `--yes`, and the question says what they are.
        !(act is Invite) ==> answer@ == spec_act_step(room, user, act, own, needs, person, asked),
        answer is Ask ==> spec_is_about(Some(answer->Ask_0), room, user, act, person.membership),
        answer is Do && (act is Remove || act is Ban) ==> asked.yes || spec_is_about(
            asked.agreed,
            room,
            user,
            act,
            person.membership,
        ),
        // MO-10.
        answer matches ActStep::Do(permit) ==> permit@ == (ActModel { room, user, act })
            && permit.issued_under() == (ActFacts { own, needs, person, asked }),
{
    let step = act_step(room, user, act, own, needs, person, asked);
    if matches!(act, Act::Invite) && !matches!(step, ActStep::Refuse(_)) && !same_membership(
        person.membership,
        Some(Membership::Knocked),
    ) {
        return ActStep::Refuse(Refusal::NotAsking);
    }
    step
}

/// Who can read a room's earlier messages.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum History {
    /// Anyone, without joining.
    World,
    /// Members, all of it.
    Shared,
    /// Members, from their invitation on.
    Invited,
    /// Members, from their joining on.
    Joined,
    /// A setting kyubi does not know.
    Other,
}

/// An edit of one of a room's settings. The power levels are
/// [`levels_step`]'s and the server access list is
/// [`acl_step`](server_acl::acl_step)'s.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    /// Its name.
    Name,
    /// Its topic.
    Topic,
    /// Its picture.
    Picture,
    /// Its addresses.
    Addresses,
    /// Turn on encryption.
    Encrypt,
    /// Who can join.
    Join(JoinRule),
    /// Who can read earlier messages.
    History(History),
    /// Whether it is in the homeserver's public list.
    Listed(bool),
}

/// What a room's state is now, as far as an edit is judged by it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RoomNow {
    /// Whether it is encrypted.
    pub encrypted: bool,
    /// Who can join.
    pub join: JoinRule,
    /// Who can read earlier messages.
    pub history: History,
    /// Whether it is in the homeserver's public list.
    pub listed: bool,
}

/// Why an edit of a room is refused.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditRefusal {
    /// The account has not joined the room.
    NotInRoom,
    /// The account's power does not reach this level, which the room asks
    /// for.
    Level(i64),
    /// The room is that way already.
    Unchanged,
}

/// What the question before an edit of a setting warns of.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Warning {
    /// Encryption cannot be turned off again.
    CannotUndo,
    /// Anyone could join.
    AnyoneJoins,
    /// Anyone could read the room without joining.
    AnyoneReads,
}

/// MO-11. Whether an edit would leave the room as it is: encryption that is
/// on, and a join rule, history setting or listing the room has already. Of a
/// name, a topic, a picture and addresses the shell sends only real changes.
pub closed spec fn spec_same(edit: Edit, now: RoomNow) -> bool {
    match edit {
        Edit::Encrypt => now.encrypted,
        Edit::Join(rule) => rule == now.join,
        Edit::History(history) => history == now.history,
        Edit::Listed(listed) => listed == now.listed,
        Edit::Name | Edit::Topic | Edit::Picture | Edit::Addresses => false,
    }
}

/// MO-11. Why an edit is refused, the first reason that holds; `None` when it
/// is allowed.
pub closed spec fn spec_edit_refusal(edit: Edit, own: Own, needed: i64, now: RoomNow) -> Option<
    EditRefusal,
> {
    if !own.joined {
        Some(EditRefusal::NotInRoom)
    } else if spec_same(edit, now) {
        Some(EditRefusal::Unchanged)
    } else if !spec_reaches(own.power, needed) {
        Some(EditRefusal::Level(needed))
    } else {
        None
    }
}

/// MO-12. What the user is warned of before an edit that is no
/// `spec_same`; `None` for one that is made without a question.
pub closed spec fn spec_warning(edit: Edit) -> Option<Warning> {
    match edit {
        Edit::Encrypt => Some(Warning::CannotUndo),
        Edit::Join(JoinRule::Public) => Some(Warning::AnyoneJoins),
        Edit::History(History::World) => Some(Warning::AnyoneReads),
        _ => None,
    }
}

/// MO-11 to MO-13. What an edit of a room leads to.
pub closed spec fn spec_edit_step(
    room: u64,
    edit: Edit,
    own: Own,
    needed: i64,
    now: RoomNow,
    agreed: Option<Warning>,
) -> EditStepModel {
    match (spec_edit_refusal(edit, own, needed, now), spec_warning(edit)) {
        (Some(refusal), _) => EditStepModel::Refuse(refusal),
        (None, Some(warning)) => if agreed == Some(warning) {
            EditStepModel::Do(EditModel { room, edit })
        } else {
            EditStepModel::Ask(warning)
        },
        (None, None) => EditStepModel::Do(EditModel { room, edit }),
    }
}

/// MO-13. Whether these facts lead to this edit: what holds of every
/// [`EditPermit`] and the facts it was issued under.
pub closed spec fn spec_edit_allowed(facts: EditFacts, edit: EditModel) -> bool {
    spec_edit_step(edit.room, edit.edit, facts.own, facts.needed, facts.now, facts.agreed)
        == EditStepModel::Do(edit)
}

/// What an [`EditPermit`] names.
pub ghost struct EditModel {
    /// The room.
    pub room: u64,
    /// What is edited.
    pub edit: Edit,
}

/// The facts [`edit_step`] was given, besides the room and the edit, when it
/// issued an [`EditPermit`].
pub ghost struct EditFacts {
    /// The account in the room.
    pub own: Own,
    /// The level the room asks for.
    pub needed: i64,
    /// The room as it was.
    pub now: RoomNow,
    /// The warning the user had agreed to.
    pub agreed: Option<Warning>,
}

/// What an edit leads to, as the specification reads it: an [`EditStep`]
/// with what its permit names in the permit's place.
pub ghost enum EditStepModel {
    /// [`EditStep::Refuse`].
    Refuse(EditRefusal),
    /// [`EditStep::Ask`].
    Ask(Warning),
    /// [`EditStep::Do`].
    Do(EditModel),
}

/// The permission for one edit of one room. Its fields are private and it
/// cannot be copied: the only way to one is [`edit_step`], and the call that
/// sends the event takes it by value.
pub struct EditPermit {
    /// The room.
    room: u64,
    /// What is edited.
    edit: Edit,
    /// The facts the permit was issued under, as in [`ActPermit`].
    _issued: Ghost<EditFacts>,
}

impl View for EditPermit {
    type V = EditModel;

    closed spec fn view(&self) -> EditModel {
        EditModel { room: self.room, edit: self.edit }
    }
}

impl EditPermit {
    /// The facts this permit was issued under.
    pub closed spec fn issued_under(self) -> EditFacts {
        self._issued@
    }

    /// MO-13. The facts the permit was issued under lead to the edit it
    /// names.
    #[verifier::type_invariant]
    spec fn issued_for_this_edit(self) -> bool {
        spec_edit_allowed(self._issued@, self@)
    }

    /// The room that is edited. The call that takes the permit checks that it
    /// edits this room.
    ///
    /// MO-13: the permit satisfies its invariant.
    pub fn room(&self) -> (room: u64)
        ensures
            room == self@.room,
            spec_edit_allowed(self.issued_under(), self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.room
    }

    /// What is edited. For the name, the topic, the picture and the addresses
    /// it says which of them, and not what they become.
    ///
    /// MO-13: the permit satisfies its invariant.
    pub fn edit(&self) -> (edit: Edit)
        ensures
            edit == self@.edit,
            spec_edit_allowed(self.issued_under(), self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.edit
    }
}

/// What an edit of a room leads to. It is not `Copy` and not `Clone`, since
/// it may carry a permit.
pub enum EditStep {
    /// Nothing is sent, and the user is told why.
    Refuse(EditRefusal),
    /// Nothing is sent yet: the user is asked first, with this warning. The
    /// same edit comes again when they agree, with the warning as agreed.
    Ask(Warning),
    /// Send the edit the permit names.
    Do(EditPermit),
}

impl View for EditStep {
    type V = EditStepModel;

    closed spec fn view(&self) -> EditStepModel {
        match self {
            EditStep::Refuse(refusal) => EditStepModel::Refuse(*refusal),
            EditStep::Ask(warning) => EditStepModel::Ask(*warning),
            EditStep::Do(permit) => EditStepModel::Do(permit@),
        }
    }
}

/// Whether two join rules are the same.
pub(crate) fn same_join(one: JoinRule, other: JoinRule) -> (same: bool)
    ensures
        same == (one == other),
{
    matches!(
        (one, other),
        (JoinRule::Public, JoinRule::Public)
        | (JoinRule::Knock, JoinRule::Knock)
        | (JoinRule::Restricted, JoinRule::Restricted)
        | (JoinRule::KnockRestricted, JoinRule::KnockRestricted)
        | (JoinRule::Invite, JoinRule::Invite)
        | (JoinRule::Private, JoinRule::Private)
        | (JoinRule::Other, JoinRule::Other)
    )
}

/// Whether two history settings are the same.
pub(crate) fn same_history(one: History, other: History) -> (same: bool)
    ensures
        same == (one == other),
{
    matches!(
        (one, other),
        (History::World, History::World)
        | (History::Shared, History::Shared)
        | (History::Invited, History::Invited)
        | (History::Joined, History::Joined)
        | (History::Other, History::Other)
    )
}

/// Whether the user agreed to this very warning.
fn agreed_to(warning: Warning, agreed: Option<Warning>) -> (is_agreed: bool)
    ensures
        is_agreed == (agreed == Some(warning)),
{
    matches!(
        (warning, agreed),
        (Warning::CannotUndo, Some(Warning::CannotUndo))
        | (Warning::AnyoneJoins, Some(Warning::AnyoneJoins))
        | (Warning::AnyoneReads, Some(Warning::AnyoneReads))
    )
}

/// What the user is warned of before an edit, as `spec_warning`.
fn warning_of(edit: Edit) -> (warning: Option<Warning>)
    ensures
        warning == spec_warning(edit),
{
    match edit {
        Edit::Encrypt => Some(Warning::CannotUndo),
        Edit::Join(JoinRule::Public) => Some(Warning::AnyoneJoins),
        Edit::History(History::World) => Some(Warning::AnyoneReads),
        _ => None,
    }
}

/// Decides what an edit of one of a room's settings leads to. `needed` is the
/// level the room asks for to send this edit's event, and `now` the room's
/// state, both read just before the edit. `agreed` is the warning the user
/// agreed to for this room.
///
/// - MO-11: outside the room, for a room that is that way already, and below
///   the level asked for the edit is refused, in that order of reasons.
/// - MO-12: turning on encryption, letting anyone join and letting anyone read
///   ask first, each with its own warning, until the user agreed to that very
///   one. Nothing else asks.
/// - MO-13: the permit names this room and this edit, and was issued under
///   these facts.
/// - MO-21: the function has no precondition and never panics.
pub fn edit_step(
    room: u64,
    edit: Edit,
    own: Own,
    needed: i64,
    now: RoomNow,
    agreed: Option<Warning>,
) -> (answer: EditStep)
    ensures
        answer@ == spec_edit_step(room, edit, own, needed, now, agreed),
        // MO-11.
        answer == EditStep::Refuse(EditRefusal::NotInRoom) <==> !own.joined,
        answer == EditStep::Refuse(EditRefusal::Unchanged) <==> own.joined && {
            ||| edit is Encrypt && now.encrypted
            ||| edit == Edit::Join(now.join)
            ||| edit == Edit::History(now.history)
            ||| edit == Edit::Listed(now.listed)
        },
        answer matches EditStep::Refuse(EditRefusal::Level(level)) ==> level == needed
            && own.power is Level && own.power->Level_0 < needed,
        own.power is Level && own.power->Level_0 < needed ==> answer is Refuse,
        own.power is Creator ==> !(answer matches EditStep::Refuse(EditRefusal::Level(_))),
        // MO-12. Without the user's word for this very warning nothing is sent.
        answer is Do && edit is Encrypt ==> agreed == Some(Warning::CannotUndo),
        answer is Do && edit == Edit::Join(JoinRule::Public) ==> agreed == Some(
            Warning::AnyoneJoins,
        ),
        answer is Do && edit == Edit::History(History::World) ==> agreed == Some(
            Warning::AnyoneReads,
        ),
        answer matches EditStep::Ask(warning) ==> agreed != Some(warning),
        // MO-13.
        answer matches EditStep::Do(permit) ==> permit@ == (EditModel { room, edit })
            && permit.issued_under() == (EditFacts { own, needed, now, agreed }),
{
    if !own.joined {
        return EditStep::Refuse(EditRefusal::NotInRoom);
    }
    let same = match edit {
        Edit::Encrypt => now.encrypted,
        Edit::Join(rule) => same_join(rule, now.join),
        Edit::History(history) => same_history(history, now.history),
        Edit::Listed(listed) => listed == now.listed,
        Edit::Name | Edit::Topic | Edit::Picture | Edit::Addresses => false,
    };
    if same {
        return EditStep::Refuse(EditRefusal::Unchanged);
    }
    if !reaches(own.power, needed) {
        return EditStep::Refuse(EditRefusal::Level(needed));
    }
    match warning_of(edit) {
        Some(warning) if !agreed_to(warning, agreed) => EditStep::Ask(warning),
        _ => EditStep::Do(
            EditPermit { room, edit, _issued: Ghost(EditFacts { own, needed, now, agreed }) },
        ),
    }
}

/// One entry of a room's power levels, other than those of `users`, before and
/// after an edit.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LevelEdit {
    /// The entry the room holds; `None` when it holds none.
    pub old: Option<i64>,
    /// The entry after the edit; `None` when the edit takes it out.
    pub new: Option<i64>,
}

/// Why a changed entry of the power levels is refused.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LevelRefusal {
    /// The entry the room holds is above the account's own power.
    HeldAbove,
    /// The entry it would get is above the account's own power.
    AboveOwn,
}

/// MO-14. Why an account may not change an entry; `None` when it may, or when
/// nothing about the entry changes.
pub closed spec fn spec_level_refusal(own: Power, edit: LevelEdit) -> Option<LevelRefusal> {
    if edit.old == edit.new {
        None
    } else if edit.old is Some && spec_above(Power::Level(edit.old->0), own) {
        Some(LevelRefusal::HeldAbove)
    } else if edit.new is Some && spec_above(Power::Level(edit.new->0), own) {
        Some(LevelRefusal::AboveOwn)
    } else {
        None
    }
}

/// MO-14. The first entry the account may not change, by its place, and why.
pub closed spec fn spec_first_refused(own: Power, edits: Seq<LevelEdit>) -> Option<
    (int, LevelRefusal),
>
    decreases edits.len(),
{
    if edits.len() == 0 {
        None
    } else {
        let before = spec_first_refused(own, edits.drop_last());
        match (before, spec_level_refusal(own, edits.last())) {
            (Some(_), _) => before,
            (None, Some(why)) => Some((edits.len() - 1, why)),
            (None, None) => None,
        }
    }
}

/// MO-14. The entry the account may not change, and why: `users_default`
/// (`None`) before the first of the others, by its place.
pub closed spec fn spec_entry_refused(
    own: Power,
    default: LevelEdit,
    edits: Seq<LevelEdit>,
) -> Option<(Option<int>, LevelRefusal)> {
    match (spec_level_refusal(own, default), spec_first_refused(own, edits)) {
        (Some(why), _) => Some((None, why)),
        (None, Some((at, why))) => Some((Some(at), why)),
        (None, None) => None,
    }
}

/// MO-22. Whether an edit changes no entry of the power levels, neither
/// `users_default` nor another.
pub closed spec fn spec_changes_nothing(default: LevelEdit, edits: Seq<LevelEdit>) -> bool {
    &&& default.old == default.new
    &&& forall|i: int| 0 <= i < edits.len() ==> (#[trigger] edits[i]).old == edits[i].new
}

/// MO-15. The level `users_default` gives everyone without an entry of their
/// own: the entry's, and 0 where there is none.
pub open spec fn spec_default_level(entry: Option<i64>) -> i64 {
    match entry {
        Some(level) => level,
        None => 0,
    }
}

/// The power level a permission takes, before an edit and after it, the
/// room's defaults put in where it has no entry.
pub struct Need {
    /// The permission's name, which no other permission of the room has. It is
    /// only compared, to tell which ones the user agreed to.
    pub name: Vec<u8>,
    /// Before the edit.
    pub before: i64,
    /// After it.
    pub after: i64,
}

/// A [`Need`] as the specification reads it.
#[verifier::ext_equal]
pub ghost struct NeedModel {
    /// The permission's name.
    pub name: Seq<u8>,
    /// Before the edit.
    pub before: i64,
    /// After it.
    pub after: i64,
}

impl View for Need {
    type V = NeedModel;

    open spec fn view(&self) -> NeedModel {
        NeedModel { name: self.name@, before: self.before, after: self.after }
    }
}

/// The permissions as the specification reads them.
pub open spec fn spec_needs(needs: Seq<Need>) -> Seq<NeedModel> {
    needs.map_values(|need: Need| need@)
}

/// What the user agreed to about an edit of the power levels.
pub struct LevelsAgreed {
    /// The room the question was about.
    pub room: u64,
    /// The names of the permissions everyone would get.
    pub opens: Vec<Vec<u8>>,
    /// Whether they were warned that the account's own level falls.
    pub own_falls: bool,
}

/// A [`LevelsAgreed`] as the specification reads it.
#[verifier::ext_equal]
pub ghost struct LevelsAgreedModel {
    /// The room the question was about.
    pub room: u64,
    /// The names of the permissions everyone would get.
    pub opens: Seq<Seq<u8>>,
    /// Whether they were warned that the account's own level falls.
    pub own_falls: bool,
}

impl View for LevelsAgreed {
    type V = LevelsAgreedModel;

    open spec fn view(&self) -> LevelsAgreedModel {
        LevelsAgreedModel {
            room: self.room,
            opens: server_acl::spec_entries(self.opens@),
            own_falls: self.own_falls,
        }
    }
}

/// The agreement as the specification reads it.
pub open spec fn spec_levels_agreed(agreed: Option<&LevelsAgreed>) -> Option<LevelsAgreedModel> {
    match agreed {
        Some(agreed) => Some(agreed@),
        None => None,
    }
}

/// MO-15. Whether the default level reaches a permission after an edit and
/// did not reach it before.
pub closed spec fn spec_newly_open(
    default_before: i64,
    default_after: i64,
    before: i64,
    after: i64,
) -> bool {
    default_before < before && default_after >= after
}

/// MO-15. The places of the permissions that everyone with the default level
/// gets by an edit and did not have before, rising.
pub closed spec fn spec_opened(
    default_before: i64,
    default_after: i64,
    needs: Seq<NeedModel>,
) -> Seq<int>
    decreases needs.len(),
{
    if needs.len() == 0 {
        seq![]
    } else {
        let before = spec_opened(default_before, default_after, needs.drop_last());
        let last = needs.last();
        if spec_newly_open(default_before, default_after, last.before, last.after) {
            before.push(needs.len() - 1)
        } else {
            before
        }
    }
}

/// MO-15. Whether an edit lowers the account's own level: it has a number, no
/// entry of its own, and the default falls.
pub closed spec fn spec_own_falls(
    own: Power,
    listed: bool,
    default_before: i64,
    default_after: i64,
) -> bool {
    own is Level && !listed && default_after < default_before
}

/// MO-15. Whether nothing has to be asked about an edit, or the user agreed to
/// everything it would do in this room: to each permission it opens by its
/// name, and to the fall of the account's own level.
pub closed spec fn spec_levels_answered(
    room: u64,
    needs: Seq<NeedModel>,
    opened: Seq<int>,
    own_falls: bool,
    agreed: Option<LevelsAgreedModel>,
) -> bool {
    ||| opened.len() == 0 && !own_falls
    ||| agreed matches Some(agreed) && {
        &&& agreed.room == room
        &&& own_falls ==> agreed.own_falls
        &&& forall|k: int|
            0 <= k < opened.len() ==> agreed.opens.contains(needs[#[trigger] opened[k]].name)
    }
}

/// MO-14, MO-15 and MO-22. What an edit of the power levels leads to.
pub closed spec fn spec_levels_step(facts: LevelsFacts, change: LevelsChange) -> LevelsStepModel {
    let refused = spec_entry_refused(facts.own.power, change.default, change.edits);
    let before = spec_default_level(change.default.old);
    let after = spec_default_level(change.default.new);
    let opened = spec_opened(before, after, facts.needs);
    let own_falls = spec_own_falls(facts.own.power, facts.listed, before, after);
    if !facts.own.joined {
        LevelsStepModel::Refuse(EditRefusal::NotInRoom)
    } else if !spec_reaches(facts.own.power, facts.needed) {
        LevelsStepModel::Refuse(EditRefusal::Level(facts.needed))
    } else if refused is Some {
        LevelsStepModel::Entry((refused->0).0, (refused->0).1)
    } else if spec_changes_nothing(change.default, change.edits) {
        LevelsStepModel::Refuse(EditRefusal::Unchanged)
    } else if !spec_levels_answered(change.room, facts.needs, opened, own_falls, facts.agreed) {
        LevelsStepModel::Ask(opened, own_falls)
    } else {
        LevelsStepModel::Do(change)
    }
}

/// What a [`LevelsPermit`] names.
#[verifier::ext_equal]
pub ghost struct LevelsChange {
    /// The room.
    pub room: u64,
    /// `users_default`.
    pub default: LevelEdit,
    /// The other entries.
    pub edits: Seq<LevelEdit>,
}

/// The facts [`levels_step`] was given, besides the room and the entries,
/// when it issued a [`LevelsPermit`].
#[verifier::ext_equal]
pub ghost struct LevelsFacts {
    /// The account in the room.
    pub own: Own,
    /// The level the room asks for.
    pub needed: i64,
    /// Whether the account has an entry of its own.
    pub listed: bool,
    /// What the permissions take, before and after.
    pub needs: Seq<NeedModel>,
    /// What the user had agreed to.
    pub agreed: Option<LevelsAgreedModel>,
}

/// What an edit of the power levels leads to, as the specification reads it: a
/// [`LevelsStep`] with what its permit names in the permit's place.
#[verifier::ext_equal]
pub ghost enum LevelsStepModel {
    /// [`LevelsStep::Refuse`].
    Refuse(EditRefusal),
    /// [`LevelsStep::Entry`].
    Entry(Option<int>, LevelRefusal),
    /// [`LevelsStep::Ask`].
    Ask(Seq<int>, bool),
    /// [`LevelsStep::Do`].
    Do(LevelsChange),
}

/// The permission for one edit of one room's power levels. Its fields are
/// private and it cannot be copied: the only way to one is [`levels_step`],
/// and the call that sends the event takes it by value.
pub struct LevelsPermit {
    /// The room.
    room: u64,
    /// `users_default` as it was judged.
    default: LevelEdit,
    /// The edits that were judged.
    edits: Vec<LevelEdit>,
    /// The facts the permit was issued under, as in [`ActPermit`].
    _issued: Ghost<LevelsFacts>,
}

impl View for LevelsPermit {
    type V = LevelsChange;

    closed spec fn view(&self) -> LevelsChange {
        LevelsChange { room: self.room, default: self.default, edits: self.edits@ }
    }
}

impl LevelsPermit {
    /// The facts this permit was issued under.
    pub closed spec fn issued_under(self) -> LevelsFacts {
        self._issued@
    }

    /// MO-22. The facts the permit was issued under lead to the edits it
    /// names.
    #[verifier::type_invariant]
    spec fn issued_for_these_edits(self) -> bool {
        spec_levels_step(self._issued@, self@) == LevelsStepModel::Do(self@)
    }

    /// The room whose power levels are edited. The call that takes the permit
    /// checks that it edits this room.
    ///
    /// MO-22: the permit satisfies its invariant.
    pub fn room(&self) -> (room: u64)
        ensures
            room == self@.room,
            spec_levels_step(self.issued_under(), self@) == LevelsStepModel::Do(self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.room
    }

    /// `users_default` before and after the edit, as it was judged; both are
    /// the same where it stays.
    ///
    /// MO-22: the permit satisfies its invariant.
    pub fn default(&self) -> (default: LevelEdit)
        ensures
            default == self@.default,
            spec_levels_step(self.issued_under(), self@) == LevelsStepModel::Do(self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.default
    }

    /// The other edits that were judged, each at the place it was given.
    ///
    /// MO-22: the permit satisfies its invariant.
    pub fn edits(&self) -> (edits: &Vec<LevelEdit>)
        ensures
            edits@ == self@.edits,
            spec_levels_step(self.issued_under(), self@) == LevelsStepModel::Do(self@),
    {
        proof {
            use_type_invariant(self);
        }
        &self.edits
    }
}

/// What an edit of the power levels leads to. It is not `Copy` and not
/// `Clone`, since it may carry a permit.
pub enum LevelsStep {
    /// Nothing is sent, and the user is told why.
    Refuse(EditRefusal),
    /// Nothing is sent: the account may not change this entry, the first such
    /// one: `users_default` (`None`), which is judged first, or the one at this
    /// place in the edits.
    Entry(Option<usize>, LevelRefusal),
    /// Nothing is sent yet: the user is asked first. The places in the needs of
    /// the permissions everyone would newly get, rising, and whether the
    /// account's own level falls. The same edit comes again when they agree,
    /// with those names and that in a [`LevelsAgreed`].
    Ask(Vec<usize>, bool),
    /// Write the edits the permit holds.
    Do(LevelsPermit),
}

impl View for LevelsStep {
    type V = LevelsStepModel;

    closed spec fn view(&self) -> LevelsStepModel {
        match self {
            LevelsStep::Refuse(refusal) => LevelsStepModel::Refuse(*refusal),
            LevelsStep::Entry(at, why) => LevelsStepModel::Entry(
                match at {
                    Some(at) => Some(*at as int),
                    None => None,
                },
                *why,
            ),
            LevelsStep::Ask(opened, own_falls) => LevelsStepModel::Ask(
                opened@.map_values(|at: usize| at as int),
                *own_falls,
            ),
            LevelsStep::Do(permit) => LevelsStepModel::Do(permit@),
        }
    }
}

/// Whether two entries of the power levels are the same.
fn same_level(one: Option<i64>, other: Option<i64>) -> (same: bool)
    ensures
        same == (one == other),
{
    match (one, other) {
        (None, None) => true,
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// Whether an entry is above a power; one that is not there never is.
fn entry_above(entry: Option<i64>, own: Power) -> (is_above: bool)
    ensures
        is_above == (entry is Some && spec_above(Power::Level(entry->0), own)),
{
    match entry {
        Some(level) => above(Power::Level(level), own),
        None => false,
    }
}

/// Why an account may not change an entry, as `spec_level_refusal`.
fn level_refusal(own: Power, edit: LevelEdit) -> (why: Option<LevelRefusal>)
    ensures
        why == spec_level_refusal(own, edit),
{
    if same_level(edit.old, edit.new) {
        None
    } else if entry_above(edit.old, own) {
        Some(LevelRefusal::HeldAbove)
    } else if entry_above(edit.new, own) {
        Some(LevelRefusal::AboveOwn)
    } else {
        None
    }
}

/// The first entry the account may not change, as `spec_first_refused`.
fn first_refused(own: Power, edits: &[LevelEdit]) -> (refused: Option<(usize, LevelRefusal)>)
    ensures
        refused matches Some((at, why)) ==> spec_first_refused(own, edits@) == Some(
            (at as int, why),
        ),
        refused is None ==> spec_first_refused(own, edits@) is None,
{
    proof {
        lemma_first_refused(own, edits@);
    }
    let mut at: usize = 0;
    while at < edits.len()
        invariant
            at <= edits@.len(),
            forall|i: int| 0 <= i < at ==> spec_level_refusal(own, #[trigger] edits@[i]) is None,
        decreases edits@.len() - at,
    {
        if let Some(why) = level_refusal(own, edits[at]) {
            proof {
                lemma_first_refused(own, edits@);
            }
            return Some((at, why));
        }
        at += 1;
    }
    None
}

/// Whether an edit changes no entry, as `spec_changes_nothing`.
fn changes_nothing(default: LevelEdit, edits: &[LevelEdit]) -> (nothing: bool)
    ensures
        nothing == spec_changes_nothing(default, edits@),
{
    if !same_level(default.old, default.new) {
        return false;
    }
    let mut at: usize = 0;
    while at < edits.len()
        invariant
            at <= edits@.len(),
            default.old == default.new,
            forall|i: int| 0 <= i < at ==> (#[trigger] edits@[i]).old == edits@[i].new,
        decreases edits@.len() - at,
    {
        let edit = edits[at];
        if !same_level(edit.old, edit.new) {
            assert(edits@[at as int].old != edits@[at as int].new);
            return false;
        }
        at += 1;
    }
    true
}

/// The places in a list, as the specification counts them.
spec fn spec_places(places: Seq<usize>) -> Seq<int> {
    places.map_values(|at: usize| at as int)
}

/// The places of the permissions an edit opens to everyone, as `spec_opened`.
fn newly_open(default_before: i64, default_after: i64, needs: &[Need]) -> (opened: Vec<usize>)
    ensures
        spec_places(opened@) == spec_opened(default_before, default_after, spec_needs(needs@)),
{
    let ghost all = spec_needs(needs@);
    let mut opened: Vec<usize> = Vec::new();
    let mut at: usize = 0;
    while at < needs.len()
        invariant
            at <= needs@.len(),
            all == spec_needs(needs@),
            spec_places(opened@) =~= spec_opened(
                default_before,
                default_after,
                all.take(at as int),
            ),
        decreases needs@.len() - at,
    {
        let need = &needs[at];
        proof {
            assert(all.take(at + 1).drop_last() =~= all.take(at as int));
            assert(all[at as int] == need@);
        }
        if default_before < need.before && default_after >= need.after {
            opened.push(at);
        }
        at += 1;
    }
    assert(all.take(at as int) =~= all);
    opened
}

/// Whether two names are the same bytes.
fn same_bytes(one: &[u8], other: &[u8]) -> (same: bool)
    ensures
        same == (one@ == other@),
{
    if one.len() != other.len() {
        return false;
    }
    let mut at: usize = 0;
    while at < one.len()
        invariant
            one@.len() == other@.len(),
            at <= one@.len(),
            forall|i: int| 0 <= i < at ==> one@[i] == other@[i],
        decreases one@.len() - at,
    {
        if one[at] != other[at] {
            return false;
        }
        at += 1;
    }
    assert(one@ =~= other@);
    true
}

/// Whether a list of names holds this one, byte for byte.
fn names_hold(names: &[Vec<u8>], name: &[u8]) -> (held: bool)
    ensures
        held == server_acl::spec_entries(names@).contains(name@),
{
    let ghost all = server_acl::spec_entries(names@);
    let mut at: usize = 0;
    while at < names.len()
        invariant
            at <= names@.len(),
            all == server_acl::spec_entries(names@),
            forall|i: int| 0 <= i < at ==> #[trigger] all[i] != name@,
        decreases names@.len() - at,
    {
        assert(all[at as int] == names@[at as int]@);
        if same_bytes(&names[at], name) {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether nothing has to be asked about an edit of the power levels, or the
/// user agreed to all of it, as `spec_levels_answered`.
fn levels_answered(
    room: u64,
    needs: &[Need],
    opened: &[usize],
    own_falls: bool,
    agreed: Option<&LevelsAgreed>,
) -> (answered: bool)
    requires
        forall|k: int| 0 <= k < opened@.len() ==> #[trigger] opened@[k] < needs@.len(),
    ensures
        answered == spec_levels_answered(
            room,
            spec_needs(needs@),
            spec_places(opened@),
            own_falls,
            spec_levels_agreed(agreed),
        ),
{
    if opened.is_empty() && !own_falls {
        return true;
    }
    let Some(given) = agreed else {
        return false;
    };
    if given.room != room || own_falls && !given.own_falls {
        return false;
    }
    let ghost all = spec_needs(needs@);
    let ghost places = spec_places(opened@);
    let mut k: usize = 0;
    while k < opened.len()
        invariant
            k <= opened@.len(),
            all == spec_needs(needs@),
            places == spec_places(opened@),
            agreed == Some(given),
            forall|i: int| 0 <= i < opened@.len() ==> #[trigger] opened@[i] < needs@.len(),
            forall|i: int| 0 <= i < k ==> given@.opens.contains(all[#[trigger] places[i]].name),
        decreases opened@.len() - k,
    {
        assert(all[places[k as int]].name == needs@[opened@[k as int] as int].name@);
        if !names_hold(&given.opens, &needs[opened[k]].name) {
            return false;
        }
        k += 1;
    }
    true
}

/// A copy of the edits, for the permit.
fn copy_of(edits: &[LevelEdit]) -> (copy: Vec<LevelEdit>)
    ensures
        copy@ == edits@,
{
    let mut copy: Vec<LevelEdit> = Vec::new();
    let mut at: usize = 0;
    while at < edits.len()
        invariant
            at <= edits@.len(),
            copy@ =~= edits@.take(at as int),
        decreases edits@.len() - at,
    {
        copy.push(edits[at]);
        at += 1;
    }
    assert(copy@ =~= edits@);
    copy
}

/// Decides what an edit of a room's power levels, other than those of its
/// `users`, leads to. `needed` is the level the room asks for to send
/// `m.room.power_levels`, `listed` whether the account has an entry of its own
/// there, `default` is `users_default` before and after the edit, the same
/// where it stays, `edits` the other entries, and `needs` what every permission
/// of the room takes before and after the edit. `agreed` is what the user
/// agreed to, with the room they were asked about.
///
/// - MO-14: an entry is refused exactly when it changes and what the room
///   holds, or what it would get, is above the account's own level, the first
///   reason before the second. A level equal to the account's is no obstacle,
///   an entry that is not there is above nobody, and a creator is refused no
///   entry. `Entry` names the first one, `users_default` before the rest.
/// - MO-15: an absent `users_default` is 0. `Ask` holds exactly the places of the permissions that the default
///   level reaches after the edit and did not before, and whether the
///   account, a number without an entry of its own, falls with the default. An
///   agreement answers when it is for this room and names each of those
///   permissions, and the fall where there is one. What it names beyond that is
///   no matter.
/// - MO-22: outside the room, below the level asked for, for an entry the
///   account may not change, and where no entry changes the edit is refused,
///   the first reason in that order. The permit holds this room, this
///   `default` and these edits, and was issued under these facts.
/// - MO-21: the function has no precondition and never panics.
#[expect(clippy::too_many_arguments, reason = "each is one plain fact of the room or the ask")]
pub fn levels_step(
    room: u64,
    own: Own,
    needed: i64,
    listed: bool,
    default: LevelEdit,
    edits: &[LevelEdit],
    needs: &[Need],
    agreed: Option<&LevelsAgreed>,
) -> (answer: LevelsStep)
    ensures
        answer@ == spec_levels_step(
            LevelsFacts {
                own,
                needed,
                listed,
                needs: spec_needs(needs@),
                agreed: spec_levels_agreed(agreed),
            },
            LevelsChange { room, default, edits: edits@ },
        ),
        // MO-22. The reasons before any entry is looked at.
        answer == LevelsStep::Refuse(EditRefusal::NotInRoom) <==> !own.joined,
        answer == LevelsStep::Refuse(EditRefusal::Level(needed)) <==> own.joined
            && own.power is Level && own.power->Level_0 < needed,
        // MO-14. In numbers. `users_default` is judged first and by name.
        (answer matches LevelsStep::Entry(None, _)) <==> {
            &&& own.joined && own.power is Level && own.power->Level_0 >= needed
            &&& default.old != default.new
            &&& {
                ||| default.old matches Some(old) && old > own.power->Level_0
                ||| default.new matches Some(new) && new > own.power->Level_0
            }
        },
        answer matches LevelsStep::Entry(at, why) ==> own.power is Level && {
            let mine = own.power->Level_0;
            let entry = match at {
                None => default,
                Some(at) => edits@[at as int],
            };
            &&& at matches Some(at) ==> at < edits@.len()
            &&& match why {
                LevelRefusal::HeldAbove => entry.old matches Some(old) && old > mine,
                LevelRefusal::AboveOwn => entry.new matches Some(new) && new > mine,
            }
        },
        answer matches LevelsStep::Entry(Some(at), _) ==> forall|i: int|
            0 <= i < at ==> spec_level_refusal(own.power, #[trigger] edits@[i]) is None,
        answer is Ask || answer is Do ==> forall|i: int|
            0 <= i < edits@.len() && own.power is Level && (#[trigger] edits@[i]).old
                != edits@[i].new ==> {
                &&& edits@[i].old matches Some(old) ==> old <= own.power->Level_0
                &&& edits@[i].new matches Some(new) ==> new <= own.power->Level_0
            },
        // MO-22. An edit of nothing is never asked about nor sent.
        answer == LevelsStep::Refuse(EditRefusal::Unchanged) ==> default.old == default.new
            && forall|i: int| 0 <= i < edits@.len() ==> (#[trigger] edits@[i]).old == edits@[i].new,
        answer is Ask || answer is Do ==> default.old != default.new || exists|i: int|
            0 <= i < edits@.len() && (#[trigger] edits@[i]).old != edits@[i].new,
        // MO-15. What is asked, and only when there is something to ask.
        answer matches LevelsStep::Ask(opened, own_falls) ==> {
            let before = spec_default_level(default.old);
            let after = spec_default_level(default.new);
            &&& forall|i: usize| #[trigger]
                opened@.contains(i) <==> i < needs@.len() && before < needs@[i as int].before
                    && after >= needs@[i as int].after
            &&& forall|a: int, b: int|
                0 <= a < b < opened@.len() ==> #[trigger] opened@[a] < #[trigger] opened@[b]
            &&& own_falls <==> own.power is Level && !listed && after < before
            &&& opened@.len() > 0 || own_falls
        },
        // MO-15. Without the user's word for each of them, given for this room,
        // nothing is sent.
        answer is Do ==> forall|i: int|
            0 <= i < needs@.len() && spec_default_level(default.old) < (#[trigger] needs@[i]).before
                && spec_default_level(default.new) >= needs@[i].after ==> agreed is Some
                && agreed->0.room == room && exists|j: int|
                0 <= j < agreed->0.opens@.len() && (#[trigger] agreed->0.opens@[j])@
                    == needs@[i].name@,
        answer is Do && own.power is Level && !listed && spec_default_level(default.new)
            < spec_default_level(default.old) ==> agreed is Some && agreed->0.room == room
            && agreed->0.own_falls,
        // MO-22. What is sent is what was judged.
        answer matches LevelsStep::Do(permit) ==> permit@ == (LevelsChange {
            room,
            default,
            edits: edits@,
        }) && permit.issued_under() == (LevelsFacts {
            own,
            needed,
            listed,
            needs: spec_needs(needs@),
            agreed: spec_levels_agreed(agreed),
        }),
{
    let ghost facts = LevelsFacts {
        own,
        needed,
        listed,
        needs: spec_needs(needs@),
        agreed: spec_levels_agreed(agreed),
    };
    if !own.joined {
        return LevelsStep::Refuse(EditRefusal::NotInRoom);
    }
    if !reaches(own.power, needed) {
        return LevelsStep::Refuse(EditRefusal::Level(needed));
    }
    if let Some(why) = level_refusal(own.power, default) {
        return LevelsStep::Entry(None, why);
    }
    proof {
        lemma_first_refused(own.power, edits@);
    }
    if let Some((at, why)) = first_refused(own.power, edits) {
        return LevelsStep::Entry(Some(at), why);
    }
    if changes_nothing(default, edits) {
        return LevelsStep::Refuse(EditRefusal::Unchanged);
    }
    let default_before = default.old.unwrap_or(0);
    let default_after = default.new.unwrap_or(0);
    let own_falls = matches!(own.power, Power::Level(_)) && !listed && default_after
        < default_before;
    let opened = newly_open(default_before, default_after, needs);
    let ghost all = spec_needs(needs@);
    let ghost places = spec_opened(default_before, default_after, all);
    proof {
        lemma_opened(default_before, default_after, all);
        assert forall|k: int| 0 <= k < opened@.len() implies #[trigger] opened@[k]
            < needs@.len() by {
            assert(places[k] == opened@[k]);
        }
        assert(opened@.map_values(|at: usize| at as int) =~= places);
        assert forall|i: usize| #[trigger] opened@.contains(i) <==> places.contains(i as int) by {
            if opened@.contains(i) {
                let k = opened@.index_of(i);
                assert(places[k] == i);
            }
            if places.contains(i as int) {
                let k = places.index_of(i as int);
                assert(opened@[k] == i);
            }
        }
        assert forall|a: int, b: int| 0 <= a < b < opened@.len() implies #[trigger] opened@[a]
            < #[trigger] opened@[b] by {
            assert(places[a] < places[b]);
        }
        assert forall|i: int| 0 <= i < needs@.len() implies (#[trigger] all[i]) == needs@[i]@ by {}
        assert forall|i: int|
            0 <= i < edits@.len() && own.power is Level && (#[trigger] edits@[i]).old
                != edits@[i].new implies {
            &&& edits@[i].old matches Some(old) ==> old <= own.power->Level_0
            &&& edits@[i].new matches Some(new) ==> new <= own.power->Level_0
        } by {
            assert(spec_level_refusal(own.power, edits@[i]) is None);
        }
    }
    if !levels_answered(room, needs, &opened, own_falls, agreed) {
        return LevelsStep::Ask(opened, own_falls);
    }
    proof {
        assert forall|i: int|
            0 <= i < needs@.len() && default_before < (#[trigger] needs@[i]).before && default_after
                >= needs@[i].after implies agreed is Some && agreed->0.room == room && exists|
            j: int,
        |
            0 <= j < agreed->0.opens@.len() && (#[trigger] agreed->0.opens@[j])@
                == needs@[i].name@ by {
            assert(all[i] == needs@[i]@);
            assert(places.contains(i));
            let k = places.index_of(i);
            assert(places[k] == i);
            let names = agreed->0@.opens;
            assert(names.contains(all[places[k]].name));
            let j = names.index_of(all[i].name);
            assert(agreed->0.opens@[j]@ == needs@[i].name@);
        }
    }
    LevelsStep::Do(LevelsPermit { room, default, edits: copy_of(edits), _issued: Ghost(facts) })
}

/// MO-4 and MO-5. The two comparisons in numbers: a creator is above every
/// number and nobody is above a creator, equal is not above, and a level is
/// reached from itself on.
pub proof fn lemma_mo5_power_in_values(level: i64)
    ensures
        spec_above(Power::Creator, Power::Level(level)),
        spec_above(Power::Creator, Power::Level(i64::MAX)),
        !spec_above(Power::Level(level), Power::Creator),
        !spec_above(Power::Creator, Power::Creator),
        !spec_above(Power::Level(level), Power::Level(level)),
        spec_above(Power::Level(51), Power::Level(50)),
        !spec_above(Power::Level(50), Power::Level(51)),
        spec_above(Power::Level(0), Power::Level(-1 as i64)),
        spec_reaches(Power::Creator, level),
        spec_reaches(Power::Level(level), level),
        spec_reaches(Power::Level(51), 50),
        !spec_reaches(Power::Level(49), 50),
        !spec_reaches(Power::Level(-1 as i64), 0),
{
}

/// MO-1 to MO-5. What the authorization rules of room version 12 allow, rule
/// by rule and in numbers. `own` stands for the sender and `person` for the
/// target.
pub proof fn lemma_mo5_the_authorization_rules(own: Own, needs: Needs, person: Person, level: i64)
    ensures
        ({
            let allowed = |act: Act| spec_act_refusal(act, own, needs, person) is None;
            let creator = own.power is Creator;
            let mine = own.power->Level_0;
            let theirs = person.power->Level_0;
            // Of one other person, who is no creator and has less power.
            let below = !person.own && person.power is Level && (creator || theirs < mine);
            &&& allowed(Act::Invite) <==> {
                &&& own.joined
                &&& !person.own
                &&& person.membership != Some(Membership::Joined)
                &&& person.membership != Some(
                    Membership::Banned,
                )
                // Not a rule of the servers': kyubi sends no second invitation.
                &&& person.membership != Some(Membership::Invited)
                &&& creator || mine >= needs.invite
            }
            &&& allowed(Act::Remove) <==> {
                &&& own.joined && below
                &&& {
                    ||| person.membership == Some(Membership::Joined)
                    ||| person.membership == Some(Membership::Invited)
                    ||| person.membership == Some(Membership::Knocked)
                }
                &&& creator || mine >= needs.kick
            }
            &&& allowed(Act::Ban) <==> {
                &&& own.joined && below
                &&& person.membership != Some(Membership::Banned)
                &&& creator || mine >= needs.ban
            }
            &&& allowed(Act::Unban) <==> {
                &&& own.joined && below
                &&& person.membership == Some(Membership::Banned)
                &&& creator || mine >= needs.ban && mine >= needs.kick
            }
            &&& allowed(Act::SetLevel(level)) <==> {
                &&& own.joined
                &&& person.power is Level
                &&& theirs != level
                &&& creator || mine >= needs.power_levels && level <= mine
                &&& creator || person.own || !person.listed || theirs < mine
            }
        }),
{
}

/// MO-3. Who is out of the room already, by the reason a removal or a ban is
/// refused with: somebody else, no creator, whom an account in the room would
/// have removed or banned had they not left, never come or been banned before.
pub proof fn lemma_mo3_who_is_out_already(own: Own, needs: Needs, person: Person)
    ensures
        ({
            let removal = spec_act_refusal(Act::Remove, own, needs, person);
            let ban = spec_act_refusal(Act::Ban, own, needs, person);
            let other = own.joined && !person.own && person.power is Level;
            &&& removal == Some(Refusal::NotThere) <==> other && (person.membership is None
                || person.membership == Some(Membership::Left))
            &&& removal == Some(Refusal::IsBanned) <==> other && person.membership == Some(
                Membership::Banned,
            )
            &&& ban == Some(Refusal::AlreadyBanned) <==> other && person.membership == Some(
                Membership::Banned,
            )
        }),
{
}

/// MO-4 to MO-6. Which power is lacking. Of an act that a creator could do
/// here, an account with a number is refused with the level the room asks for
/// exactly when it does not reach that; else with the person's rank exactly
/// when that is in the way; and else because the level it gives is above its
/// own.
pub proof fn lemma_mo6_which_power_is_lacking(act: Act, mine: i64, needs: Needs, person: Person)
    requires
        spec_act_refusal(act, Own { joined: true, power: Power::Creator }, needs, person) is None,
    ensures
        ({
            let refusal = spec_act_refusal(
                act,
                Own { joined: true, power: Power::Level(mine) },
                needs,
                person,
            );
            let short = match act {
                Act::Invite => mine < needs.invite,
                Act::Remove => mine < needs.kick,
                Act::Ban => mine < needs.ban,
                Act::Unban => mine < needs.ban || mine < needs.kick,
                Act::SetLevel(_) => mine < needs.power_levels,
            };
            let outranked = person.power->Level_0 >= mine && match act {
                Act::Invite => false,
                Act::Remove | Act::Ban | Act::Unban => true,
                Act::SetLevel(_) => person.listed && !person.own,
            };
            let too_much = act matches Act::SetLevel(level) && level > mine;
            &&& (refusal matches Some(Refusal::Level(_))) <==> short
            &&& refusal == Some(Refusal::Rank) <==> !short && outranked
            &&& refusal == Some(Refusal::AboveOwn) <==> !short && !outranked && too_much
            &&& refusal is None <==> !short && !outranked
                && !too_much
            // The level named is enough, and nothing below it is.
            &&& refusal matches Some(Refusal::Level(level)) ==> level > mine && !(spec_act_refusal(
                act,
                Own { joined: true, power: Power::Level(level) },
                needs,
                person,
            ) matches Some(Refusal::Level(_))) && forall|less: i64|
                less < level ==> #[trigger] spec_act_refusal(
                    act,
                    Own { joined: true, power: Power::Level(less) },
                    needs,
                    person,
                ) == Some(Refusal::Level(level))
        }),
{
}

/// MO-6. What no power changes is said first: a reason that would refuse a
/// creator in the room refuses everyone in it, in the same words. And more
/// power never takes an act away.
pub proof fn lemma_mo6_what_no_power_changes_is_said_first(
    act: Act,
    less: i64,
    more: i64,
    needs: Needs,
    person: Person,
)
    requires
        less <= more,
    ensures
        ({
            let refusal = |power: Power|
                spec_act_refusal(act, Own { joined: true, power }, needs, person);
            &&& refusal(Power::Creator) is Some ==> refusal(Power::Level(less)) == refusal(
                Power::Creator,
            )
            &&& refusal(Power::Creator) is Some ==> !(refusal(Power::Creator) matches Some(
                Refusal::Level(_)
                | Refusal::Rank
                | Refusal::AboveOwn,
            ))
            &&& refusal(Power::Level(less)) is None ==> refusal(Power::Level(more)) is None
            &&& refusal(Power::Level(less)) is None ==> refusal(Power::Creator) is None
        }),
{
}

/// MO-7. What is lasting is what the account could not take back: after a
/// level is given, giving the old one again is refused to the same account
/// exactly when the act was lasting. It is said of a person whose old level
/// was not above the account's own, since a level above it can be given back
/// by nobody who lacks it.
pub proof fn lemma_mo7_lasting_is_what_cannot_be_taken_back(
    own: Own,
    needs: Needs,
    person: Person,
    level: i64,
)
    requires
        spec_act_refusal(Act::SetLevel(level), own, needs, person) is None,
        person.own ==> person.power == own.power,
        !spec_above(person.power, own.power),
    ensures
        ({
            let own_after = if person.own {
                Own { power: Power::Level(level), ..own }
            } else {
                own
            };
            let person_after = Person { power: Power::Level(level), listed: true, ..person };
            let back = Act::SetLevel(person.power->Level_0);
            spec_lasting(Act::SetLevel(level), own, needs, person) is None <==> spec_act_refusal(
                back,
                own_after,
                needs,
                person_after,
            ) is None
        }),
{
}

/// MO-7. The same of a ban: it is lasting exactly when the same account,
/// asked right after to lift it, is refused.
pub proof fn lemma_mo7_a_ban_lasts_where_it_cannot_be_lifted(own: Own, needs: Needs, person: Person)
    requires
        spec_act_refusal(Act::Ban, own, needs, person) is None,
    ensures
        ({
            let banned = Person { membership: Some(Membership::Banned), ..person };
            let lasting = spec_lasting(Act::Ban, own, needs, person);
            &&& lasting is None <==> spec_act_refusal(Act::Unban, own, needs, banned) is None
            &&& lasting is Some ==> lasting == Some(Lasting::NoUnban)
        }),
{
}

/// MO-7. What is lasting, in numbers, for an account with level 50 and for a
/// creator.
pub proof fn lemma_mo7_lasting_in_values(person: Person, needs: Needs)
    ensures
        ({
            let other = Person { own: false, power: Power::Level(0), ..person };
            let itself = Person { own: true, power: Power::Level(50), ..person };
            let own = Own { joined: true, power: Power::Level(50) };
            let creator = Own { joined: true, power: Power::Creator };
            let takes = |ban: i64, kick: i64| Needs { ban, kick, ..needs };
            &&& spec_lasting(Act::SetLevel(50), own, needs, other) == Some(Lasting::Equal)
            &&& spec_lasting(Act::SetLevel(49), own, needs, other) is None
            &&& spec_lasting(Act::SetLevel(100), creator, needs, other) is None
            &&& spec_lasting(Act::SetLevel(i64::MAX), creator, needs, other) is None
            &&& spec_lasting(Act::SetLevel(49), own, needs, itself) == Some(Lasting::OwnLevel)
            &&& spec_lasting(Act::SetLevel(0), own, needs, itself) == Some(Lasting::OwnLevel)
            &&& spec_lasting(Act::Ban, own, takes(50, 50), other) is None
            &&& spec_lasting(Act::Ban, own, takes(0, 50), other) is None
            &&& spec_lasting(Act::Ban, own, takes(50, 51), other) == Some(Lasting::NoUnban)
            &&& spec_lasting(Act::Ban, own, takes(0, 100), other) == Some(Lasting::NoUnban)
            &&& spec_lasting(Act::Ban, creator, takes(50, 100), other) is None
            &&& spec_lasting(Act::Invite, own, needs, other) is None
            &&& spec_lasting(Act::Remove, own, needs, other) is None
            &&& spec_lasting(Act::Unban, own, needs, other) is None
        }),
{
}

/// MO-8 and MO-9. What asks, case by case, of an allowed act the user has not
/// agreed to yet: a removal and a ban ask but for `--yes`; an invitation, the
/// lifting of a ban and a change of role that is not lasting do not ask when
/// they stand alone and by name; many ask but for `--yes`, and so does a
/// pattern, also one of a single person; and what is lasting asks always.
pub proof fn lemma_mo8_what_asks_first(
    room: u64,
    user: u64,
    act: Act,
    own: Own,
    needs: Needs,
    person: Person,
)
    requires
        spec_act_refusal(act, own, needs, person) is None,
    ensures
        ({
            let question = spec_question(room, user, act, own, needs, person);
            let lasting = question.lasting;
            let asks = |many: bool, pattern: bool, yes: bool|
                spec_act_step(
                    room,
                    user,
                    act,
                    own,
                    needs,
                    person,
                    Asked { agreed: None, many, pattern, yes },
                ) == ActStepModel::Ask(question);
            let done = |many: bool, pattern: bool, yes: bool|
                spec_act_step(
                    room,
                    user,
                    act,
                    own,
                    needs,
                    person,
                    Asked { agreed: None, many, pattern, yes },
                ) == ActStepModel::Do(ActModel { room, user, act });
            &&& act is Remove || act is Ban ==> asks(false, false, false)
            &&& act is Invite || act is Unban ==> done(false, false, false)
            &&& act is SetLevel && lasting is None ==> done(false, false, false)
            &&& asks(true, false, false)
            &&& asks(false, true, false) && asks(true, true, false)
            &&& lasting is None ==> done(false, false, true) && done(true, false, true)
            &&& lasting is None ==> done(false, true, true) && done(true, true, true)
            &&& lasting is Some ==> asks(false, false, false) && asks(false, false, true)
            &&& lasting is Some ==> asks(true, false, true) && asks(false, true, true) && asks(
                true,
                true,
                true,
            )
        }),
{
}

/// MO-9. D466 in values: `/ban @*:a` with `--yes` bans the members it matches,
/// one after another, though a pattern named them. The same command without
/// `--yes` asks. And `/op` of a pattern to the account's own level asks with
/// `--yes` too, since it could not be taken back, and is done once the user
/// agreed to that.
pub proof fn lemma_mo9_yes_answers_for_a_pattern(room: u64, user: u64)
    ensures
        ({
            let own = Own { joined: true, power: Power::Level(50) };
            let needs = Needs { invite: 0, kick: 50, ban: 50, power_levels: 50 };
            let person = Person {
                own: false,
                membership: Some(Membership::Joined),
                power: Power::Level(0),
                listed: false,
            };
            let step = |act: Act, agreed: Option<ActQuestion>, yes: bool|
                spec_act_step(
                    room,
                    user,
                    act,
                    own,
                    needs,
                    person,
                    Asked { agreed, many: true, pattern: true, yes },
                );
            let raised = ActQuestion {
                room,
                user,
                act: Act::SetLevel(50),
                membership: Some(Membership::Joined),
                lasting: Some(Lasting::Equal),
            };
            &&& step(Act::Ban, None, true) == ActStepModel::Do(
                ActModel { room, user, act: Act::Ban },
            )
            &&& step(Act::Ban, None, false) is Ask
            &&& step(Act::SetLevel(49), None, true) is Do
            &&& step(Act::SetLevel(50), None, true) == ActStepModel::Ask(raised)
            &&& step(Act::SetLevel(50), Some(raised), true) is Do
        }),
{
}

/// MO-9. Agreeing answers the question that was asked. Whatever is asked,
/// agreeing to it as it was asked leads to the act. What has become lasting
/// since is asked again, and so is another thing that is lasting than the one
/// agreed to; what is no longer lasting is not. Nothing the user says or
/// agrees to undoes a refusal, or brings one.
pub proof fn lemma_mo9_agreeing_answers_what_was_asked(
    room: u64,
    user: u64,
    act: Act,
    own: Own,
    needs: Needs,
    person: Person,
    asked: Asked,
    warned: Option<Lasting>,
    other: Asked,
)
    ensures
        ({
            let step = |asked: Asked| spec_act_step(room, user, act, own, needs, person, asked);
            let before = step(asked);
            &&& before matches ActStepModel::Ask(question) ==> {
                let answered = |lasting: Option<Lasting>|
                    step(Asked { agreed: Some(ActQuestion { lasting, ..question }), ..asked });
                &&& answered(question.lasting) == ActStepModel::Do(
                    ActModel { room, user, act },
                )
                // A question that warned of more than is lasting now is
                // answered too.
                &&& question.lasting is None ==> answered(warned) is Do
                &&& question.lasting is Some && warned != question.lasting ==> answered(warned)
                    == before
            }
            &&& before is Refuse ==> step(other) == before
        }),
{
}

/// MO-9. A refused act leads to that refusal, however the user asks and
/// whatever they agreed to.
pub proof fn lemma_mo9_a_refused_act_stays_refused(
    room: u64,
    user: u64,
    act: Act,
    own: Own,
    needs: Needs,
    person: Person,
    asked: Asked,
)
    ensures
        spec_act_refusal(act, own, needs, person) matches Some(refusal) ==> spec_act_step(
            room,
            user,
            act,
            own,
            needs,
            person,
            asked,
        ) == ActStepModel::Refuse(refusal),
{
}

/// MO-9. An agreement to a question about another room, another person,
/// another act or another membership is as good as none: it never leads to an
/// act where something is asked.
pub proof fn lemma_mo9_an_agreement_to_something_else_is_none(
    room: u64,
    user: u64,
    act: Act,
    own: Own,
    needs: Needs,
    person: Person,
    asked: Asked,
    agreed: ActQuestion,
)
    requires
        agreed.room != room || agreed.user != user || agreed.act != act || agreed.membership
            != person.membership,
    ensures
        ({
            let step = |agreed: Option<ActQuestion>|
                spec_act_step(room, user, act, own, needs, person, Asked { agreed, ..asked });
            &&& step(Some(agreed)) == step(None)
            &&& step(None) is Ask ==> !(step(Some(agreed)) is Do)
        }),
{
}

/// MO-9. D470's "never widened", in values: the user agrees to turn down
/// someone who asked to join, or to take an invitation back. If that person
/// has joined by then, nothing is sent and the user is asked about removing a
/// member; if they have left, there is nothing to do.
pub proof fn lemma_mo9_a_request_turned_down_removes_no_member(room: u64, user: u64)
    ensures
        ({
            let own = Own { joined: true, power: Power::Level(50) };
            let needs = Needs { invite: 0, kick: 50, ban: 50, power_levels: 100 };
            let person = |membership: Membership|
                Person {
                    own: false,
                    membership: Some(membership),
                    power: Power::Level(0),
                    listed: false,
                };
            let about = |membership: Membership|
                ActQuestion {
                    room,
                    user,
                    act: Act::Remove,
                    membership: Some(membership),
                    lasting: None,
                };
            let step = |membership: Membership, agreed: Option<ActQuestion>|
                spec_act_step(
                    room,
                    user,
                    Act::Remove,
                    own,
                    needs,
                    person(membership),
                    Asked { agreed, many: false, pattern: false, yes: false },
                );
            let asking = about(Membership::Knocked);
            &&& step(Membership::Knocked, None) == ActStepModel::Ask(asking)
            &&& step(Membership::Knocked, Some(asking)) is Do
            &&& step(Membership::Joined, Some(asking)) == ActStepModel::Ask(
                about(Membership::Joined),
            )
            &&& step(Membership::Joined, Some(about(Membership::Invited))) == ActStepModel::Ask(
                about(Membership::Joined),
            )
            &&& step(Membership::Joined, Some(about(Membership::Joined))) is Do
            &&& step(Membership::Left, Some(asking)) == ActStepModel::Refuse(Refusal::NotThere)
        }),
{
}

/// MO-10. What a permit stands for, in literal terms: the account is in the
/// room, a removal, a ban or its lifting is of someone else below it who is no
/// creator, the user agreed to this very removal or ban or gave `--yes`, and so
/// with many and with a pattern, and to what is lasting they agreed.
pub proof fn lemma_mo10_what_a_permit_stands_for(facts: ActFacts, act: ActModel)
    requires
        spec_act_allowed(facts, act),
    ensures
        ({
            let agreed = spec_is_about(
                facts.asked.agreed,
                act.room,
                act.user,
                act.act,
                facts.person.membership,
            );
            let warned = facts.asked.agreed->0.lasting;
            let mine = facts.own.power->Level_0;
            &&& facts.own.joined
            &&& act.act is Remove || act.act is Ban || act.act is Unban ==> {
                &&& !facts.person.own
                &&& facts.person.power is Level
                &&& facts.own.power is Creator || facts.person.power->Level_0 < mine
            }
            &&& act.act is Remove || act.act is Ban ==> agreed || facts.asked.yes
            &&& facts.asked.many ==> agreed || facts.asked.yes
            &&& facts.asked.pattern ==> agreed || facts.asked.yes
            &&& act.act is SetLevel && facts.person.own ==> agreed && warned == Some(
                Lasting::OwnLevel,
            )
            &&& act.act is SetLevel && !facts.person.own && facts.own.power == Power::Level(
                act.act->SetLevel_0,
            ) ==> agreed && warned == Some(Lasting::Equal)
            &&& act.act is Ban && facts.own.power is Level && mine < facts.needs.kick ==> agreed
                && warned == Some(Lasting::NoUnban)
        }),
{
}

/// MO-24. Somebody whom the account may let in while they ask is not let in once
/// anything else is so, however the user asks and whatever they agreed to: who
/// withdrew or was turned down does not ask, who has joined or was invited by
/// somebody else is in already, and who was banned is banned. An account that
/// may not let them in hears of its power, whether they ask or not.
pub proof fn lemma_mo24_who_withdrew_is_not_let_in(
    room: u64,
    user: u64,
    own: Own,
    needs: Needs,
    person: Person,
    asked: Asked,
    later: Asked,
)
    ensures
        ({
            let step = |membership: Option<Membership>, asked: Asked|
                spec_answer_step(
                    room,
                    user,
                    Act::Invite,
                    own,
                    needs,
                    Person { membership, ..person },
                    asked,
                );
            let refused = |refusal: Refusal| ActStepModel::Refuse(refusal);
            let asking = step(Some(Membership::Knocked), asked);
            &&& !(asking is Refuse) ==> {
                &&& step(Some(Membership::Left), later) == refused(Refusal::NotAsking)
                &&& step(None, later) == refused(Refusal::NotAsking)
                &&& step(Some(Membership::Joined), later) == refused(Refusal::AlreadyIn)
                &&& step(Some(Membership::Invited), later) == refused(Refusal::AlreadyIn)
                &&& step(Some(Membership::Banned), later) == refused(Refusal::IsBanned)
            }
            &&& asking is Refuse ==> step(Some(Membership::Left), later) == asking && step(
                None,
                later,
            ) == asking
        }),
{
}

/// MO-24. Beside [`act_step`]: the two answer alike for everybody who asks and
/// for every act but an invitation; where they differ, `act_step` refuses
/// nothing and this one says `NotAsking`, which `act_step` never does; and what
/// this one lets be done, `act_step` does.
pub proof fn lemma_mo24_beside_the_act_alone(
    room: u64,
    user: u64,
    act: Act,
    own: Own,
    needs: Needs,
    person: Person,
    asked: Asked,
)
    ensures
        ({
            let alone = spec_act_step(room, user, act, own, needs, person, asked);
            let answer = spec_answer_step(room, user, act, own, needs, person, asked);
            let not_asking = ActStepModel::Refuse(Refusal::NotAsking);
            &&& person.membership == Some(Membership::Knocked) ==> answer == alone
            &&& !(act is Invite) ==> answer == alone
            &&& alone is Refuse ==> answer == alone
            &&& alone != not_asking
            &&& answer != alone ==> answer == not_asking && act is Invite
            &&& answer matches ActStepModel::Do(done) ==> alone == ActStepModel::Do(done)
        }),
{
}

/// MO-24 in values: a moderator with level 50 lets in who asks, and nobody who
/// left or was never there, one of many or with `--yes` too; a member with
/// level 0, where 50 may invite, hears of the 50; and turning down or banning
/// somebody who left meanwhile is what it is without a request.
pub proof fn lemma_mo24_in_values(room: u64, user: u64)
    ensures
        ({
            let at = |level: i64| Own { joined: true, power: Power::Level(level) };
            let needs = Needs { invite: 50, kick: 50, ban: 50, power_levels: 100 };
            let person = |membership: Option<Membership>|
                Person { own: false, membership, power: Power::Level(0), listed: false };
            let step = |level: i64, act: Act, membership: Option<Membership>, many: bool, yes: bool|

                spec_answer_step(
                    room,
                    user,
                    act,
                    at(level),
                    needs,
                    person(membership),
                    Asked { agreed: None, many, pattern: false, yes },
                );
            let asks = Some(Membership::Knocked);
            let left = Some(Membership::Left);
            let question = |act: Act, membership: Option<Membership>|
                ActStepModel::Ask(ActQuestion { room, user, act, membership, lasting: None });
            let refused = |refusal: Refusal| ActStepModel::Refuse(refusal);
            let done = |act: Act| ActStepModel::Do(ActModel { room, user, act });
            &&& step(50, Act::Invite, asks, false, false) == done(Act::Invite)
            &&& step(50, Act::Invite, asks, true, false) == question(Act::Invite, asks)
            &&& step(50, Act::Invite, asks, true, true) == done(Act::Invite)
            &&& step(50, Act::Invite, left, false, false) == refused(Refusal::NotAsking)
            &&& step(50, Act::Invite, left, true, false) == refused(Refusal::NotAsking)
            &&& step(50, Act::Invite, left, true, true) == refused(Refusal::NotAsking)
            &&& step(50, Act::Invite, None, false, false) == refused(Refusal::NotAsking)
            &&& step(0, Act::Invite, asks, false, false) == refused(Refusal::Level(50))
            &&& step(0, Act::Invite, left, false, false) == refused(Refusal::Level(50))
            &&& step(50, Act::Remove, asks, false, false) == question(Act::Remove, asks)
            &&& step(50, Act::Remove, left, false, false) == refused(Refusal::NotThere)
            &&& step(50, Act::Ban, asks, false, false) == question(Act::Ban, asks)
            &&& step(50, Act::Ban, left, false, false) == question(Act::Ban, left)
        }),
{
}

/// MO-12. The warnings, edit by edit: of the join rules only the public one
/// warns, of the history settings only the one that lets anyone read,
/// encryption always, and a name, a topic and the public list never. Which
/// rule the room has makes no difference to a rule it does not have.
pub proof fn lemma_mo12_the_warnings()
    ensures
        spec_warning(Edit::Encrypt) == Some(Warning::CannotUndo),
        forall|rule: JoinRule| #[trigger]
            spec_warning(Edit::Join(rule)) == if rule is Public {
                Some(Warning::AnyoneJoins)
            } else {
                None
            },
        forall|history: History| #[trigger]
            spec_warning(Edit::History(history)) == if history is World {
                Some(Warning::AnyoneReads)
            } else {
                None
            },
        spec_warning(Edit::Name) is None,
        spec_warning(Edit::Topic) is None,
        spec_warning(Edit::Picture) is None,
        spec_warning(Edit::Addresses) is None,
        spec_warning(Edit::Listed(true)) is None,
        spec_warning(Edit::Listed(false)) is None,
{
}

/// MO-12. Agreeing answers the question that was asked and no other, and
/// never undoes a refusal.
pub proof fn lemma_mo12_agreeing_answers_what_was_asked(
    room: u64,
    edit: Edit,
    own: Own,
    needed: i64,
    now: RoomNow,
    agreed: Option<Warning>,
)
    ensures
        ({
            let step = |agreed: Option<Warning>|
                spec_edit_step(room, edit, own, needed, now, agreed);
            &&& step(None) matches EditStepModel::Ask(warning) ==> {
                &&& step(Some(warning)) == EditStepModel::Do(EditModel { room, edit })
                &&& agreed != Some(warning) ==> step(agreed) == step(None)
            }
            &&& !(step(None) is Ask) ==> step(agreed) == step(None)
        }),
{
}

/// MO-13. What a permit for an edit stands for, in literal terms: the account
/// is in the room and has the level, the edit changes something, and the user
/// agreed to what it warns of.
pub proof fn lemma_mo13_what_an_edit_permit_stands_for(facts: EditFacts, edit: EditModel)
    requires
        spec_edit_allowed(facts, edit),
    ensures
        facts.own.joined,
        facts.own.power is Creator || facts.own.power->Level_0 >= facts.needed,
        edit.edit is Encrypt ==> !facts.now.encrypted && facts.agreed == Some(Warning::CannotUndo),
        edit.edit != Edit::Join(facts.now.join),
        edit.edit != Edit::History(facts.now.history),
        edit.edit != Edit::Listed(facts.now.listed),
        edit.edit == Edit::Join(JoinRule::Public) ==> facts.agreed == Some(Warning::AnyoneJoins),
        edit.edit == Edit::History(History::World) ==> facts.agreed == Some(Warning::AnyoneReads),
{
}

/// MO-14. The entries an account with level 50 may change, in numbers.
pub proof fn lemma_mo14_entries_in_values()
    ensures
        ({
            let refusal = |old: Option<i64>, new: Option<i64>|
                spec_level_refusal(Power::Level(50), LevelEdit { old, new });
            &&& refusal(Some(50), Some(0)) is None
            &&& refusal(Some(0), Some(50)) is None
            &&& refusal(None, Some(50)) is None
            &&& refusal(Some(50), None) is None
            &&& refusal(Some(51), Some(50)) == Some(LevelRefusal::HeldAbove)
            &&& refusal(Some(51), None) == Some(LevelRefusal::HeldAbove)
            &&& refusal(Some(51), Some(52)) == Some(LevelRefusal::HeldAbove)
            &&& refusal(Some(50), Some(51)) == Some(LevelRefusal::AboveOwn)
            &&& refusal(None, Some(51)) == Some(LevelRefusal::AboveOwn)
            &&& refusal(Some(100), Some(100)) is None
            &&& refusal(None, None) is None
        }),
{
}

/// MO-14. A change of an entry is refused exactly when its reverse is: what
/// an account may do to the power levels' other entries it may also take
/// back. And more power never brings a refusal.
pub proof fn lemma_mo14_a_change_can_be_taken_back(
    own: Power,
    more: Power,
    old: Option<i64>,
    new: Option<i64>,
)
    ensures
        spec_level_refusal(own, LevelEdit { old, new }) is None <==> spec_level_refusal(
            own,
            LevelEdit { old: new, new: old },
        ) is None,
        spec_level_refusal(Power::Creator, LevelEdit { old, new }) is None,
        spec_above(more, own) && spec_level_refusal(own, LevelEdit { old, new }) is None
            ==> spec_level_refusal(more, LevelEdit { old, new }) is None,
{
}

/// MO-15. What everyone gets, in numbers: a ban for level 50 where the
/// default is 0, and what an edit makes of it.
pub proof fn lemma_mo15_newly_open_in_values()
    ensures
        spec_newly_open(0, 0, 50, 0),
        spec_newly_open(0, 0, 50, -1 as i64),
        !spec_newly_open(0, 0, 50, 1),
        !spec_newly_open(0, 0, 50, 50),
        !spec_newly_open(0, 0, 0, 0),
        !spec_newly_open(0, 0, 0, 50),
        spec_newly_open(0, 50, 50, 50),
        !spec_newly_open(0, 49, 50, 50),
        !spec_newly_open(0, 50, 50, 100),
        !spec_newly_open(50, 0, 50, 0),
{
}

/// MO-15. Neither raising what a permission takes nor lowering the default
/// opens anything, and what an edit has opened is not newly open to the next.
pub proof fn lemma_mo15_only_loosening_opens(
    default_before: i64,
    default_after: i64,
    before: i64,
    after: i64,
    later: i64,
)
    ensures
        after >= before && default_after <= default_before ==> !spec_newly_open(
            default_before,
            default_after,
            before,
            after,
        ),
        spec_newly_open(default_before, default_after, before, after) ==> !spec_newly_open(
            default_after,
            default_after,
            after,
            later,
        ),
{
}

/// MO-15. The account's own level falls exactly when it is lower after the
/// edit than before: an account with an entry of its own keeps that, one
/// without has the default. And in numbers, from a default of 50.
pub proof fn lemma_mo15_when_the_own_level_falls(
    mine: i64,
    listed: bool,
    default_before: i64,
    default_after: i64,
)
    requires
        !listed ==> mine == default_before,
    ensures
        ({
            let mine_after = if listed {
                mine
            } else {
                default_after
            };
            spec_own_falls(Power::Level(mine), listed, default_before, default_after)
                <==> mine_after < mine
        }),
        !spec_own_falls(Power::Creator, listed, default_before, default_after),
        spec_own_falls(Power::Level(50), false, 50, 49),
        !spec_own_falls(Power::Level(50), true, 50, 49),
        !spec_own_falls(Power::Level(50), false, 50, 50),
        !spec_own_falls(Power::Level(50), false, 50, 51),
{
}

/// MO-15. Agreeing answers the question that was asked: naming every
/// permission it held, and the fall of the own level where there is one, leads
/// to the edit. An agreement that leaves one of them out, such as one that
/// became newly open since, answers nothing, nor does one for another room,
/// whatever it names; and none undoes a refusal.
pub proof fn lemma_mo15_agreeing_answers_what_was_asked(
    facts: LevelsFacts,
    change: LevelsChange,
    agreed: LevelsAgreedModel,
)
    ensures
        ({
            let step = |agreed: Option<LevelsAgreedModel>|
                spec_levels_step(LevelsFacts { agreed, ..facts }, change);
            let names = |opened: Seq<int>| opened.map_values(|at: int| facts.needs[at].name);
            &&& step(None) matches LevelsStepModel::Ask(opened, own_falls) ==> {
                &&& step(
                    Some(LevelsAgreedModel { room: change.room, opens: names(opened), own_falls }),
                ) == LevelsStepModel::Do(change)
                &&& own_falls && !agreed.own_falls ==> step(Some(agreed)) == step(None)
                &&& (exists|k: int|
                    0 <= k < opened.len() && !agreed.opens.contains(
                        facts.needs[#[trigger] opened[k]].name,
                    )) ==> step(Some(agreed)) == step(None)
            }
            &&& agreed.room != change.room ==> step(Some(agreed)) == step(None)
            &&& !(step(None) is Ask) ==> step(Some(agreed)) == step(None)
        }),
{
    let before = spec_default_level(change.default.old);
    let after = spec_default_level(change.default.new);
    let o = spec_opened(before, after, facts.needs);
    lemma_opened(before, after, facts.needs);
    lemma_first_refused(facts.own.power, change.edits);
    let names = o.map_values(|at: int| facts.needs[at].name);
    assert forall|k: int| 0 <= k < o.len() implies names.contains(
        facts.needs[#[trigger] o[k]].name,
    ) by {
        assert(names[k] == facts.needs[o[k]].name);
    }
}

/// MO-14, MO-15 and MO-22. `users_default` in values, for an account with
/// level 50 in a room that asks for 50 for its power levels and for a ban: an
/// absent entry is 0, whether it comes or goes; a change of it alone is a
/// change, even one that leaves everyone's level; and it is judged like every
/// entry, by name and before the others.
pub proof fn lemma_mo22_the_default_in_values(room: u64, name: Seq<u8>)
    ensures
        ({
            let step = |listed: bool, old: Option<i64>, new: Option<i64>, edits: Seq<LevelEdit>|
                spec_levels_step(
                    LevelsFacts {
                        own: Own { joined: true, power: Power::Level(50) },
                        needed: 50,
                        listed,
                        needs: seq![NeedModel { name, before: 50, after: 50 }],
                        agreed: None,
                    },
                    LevelsChange { room, default: LevelEdit { old, new }, edits },
                );
            let unchanged = LevelsStepModel::Refuse(EditRefusal::Unchanged);
            let above = seq![LevelEdit { old: Some(0), new: Some(51) }];
            &&& step(true, None, Some(50), seq![]) == LevelsStepModel::Ask(seq![0int], false)
            &&& step(true, None, Some(49), seq![]) is Do
            &&& step(false, Some(50), None, seq![]) == LevelsStepModel::Ask(seq![], true)
            &&& step(true, Some(50), None, seq![]) is Do
            &&& step(true, None, Some(0), seq![]) is Do
            &&& step(true, None, None, seq![]) == unchanged
            &&& step(true, Some(0), Some(0), seq![]) == unchanged
            &&& step(true, None, Some(51), above) == LevelsStepModel::Entry(
                None,
                LevelRefusal::AboveOwn,
            )
            &&& step(true, Some(51), None, seq![]) == LevelsStepModel::Entry(
                None,
                LevelRefusal::HeldAbove,
            )
            &&& step(true, None, Some(50), above) == LevelsStepModel::Entry(
                Some(0int),
                LevelRefusal::AboveOwn,
            )
            &&& step(true, Some(51), Some(51), above) == LevelsStepModel::Entry(
                Some(0int),
                LevelRefusal::AboveOwn,
            )
        }),
{
    let above = seq![LevelEdit { old: Some(0), new: Some(51) }];
    let needs = seq![NeedModel { name, before: 50, after: 50 }];
    lemma_first_refused(Power::Level(50), seq![]);
    lemma_first_refused(Power::Level(50), above);
    assert(spec_level_refusal(Power::Level(50), above[0]) == Some(LevelRefusal::AboveOwn));
    assert(needs.drop_last() =~= seq![]);
    assert(needs.last() == needs[0]);
    assert forall|b: i64, a: i64| #[trigger]
        spec_opened(b, a, needs) =~= if spec_newly_open(b, a, 50, 50) {
            seq![0int]
        } else {
            seq![]
        } by {
        reveal_with_fuel(spec_opened, 3);
    }
}

/// MO-22. What a permit for an edit of the power levels stands for, in literal
/// terms: the account is in the room and has the level, some entry changes,
/// `users_default` or another, and each that does was and stays within the
/// account's own level, and the user agreed for this room, by name to every
/// permission everyone gets and to the fall of the account's own level.
pub proof fn lemma_mo22_what_a_levels_permit_stands_for(facts: LevelsFacts, change: LevelsChange)
    requires
        spec_levels_step(facts, change) == LevelsStepModel::Do(change),
    ensures
        facts.own.joined,
        facts.own.power is Creator || facts.own.power->Level_0 >= facts.needed,
        change.default.old != change.default.new || exists|i: int|
            0 <= i < change.edits.len() && (#[trigger] change.edits[i]).old != change.edits[i].new,
        facts.own.power is Level && change.default.old != change.default.new ==> {
            &&& change.default.old matches Some(old) ==> old <= facts.own.power->Level_0
            &&& change.default.new matches Some(new) ==> new <= facts.own.power->Level_0
        },
        facts.own.power is Level ==> forall|i: int|
            0 <= i < change.edits.len() && (#[trigger] change.edits[i]).old != change.edits[i].new
                ==> {
                &&& change.edits[i].old matches Some(old) ==> old <= facts.own.power->Level_0
                &&& change.edits[i].new matches Some(new) ==> new <= facts.own.power->Level_0
            },
        forall|i: int|
            0 <= i < facts.needs.len() && spec_default_level(change.default.old) < (
            #[trigger] facts.needs[i]).before && facts.needs[i].after <= spec_default_level(
                change.default.new,
            ) ==> facts.agreed is Some && facts.agreed->0.room == change.room
                && facts.agreed->0.opens.contains(facts.needs[i].name),
        facts.own.power is Level && !facts.listed && spec_default_level(change.default.new)
            < spec_default_level(change.default.old) ==> facts.agreed is Some
            && facts.agreed->0.room == change.room && facts.agreed->0.own_falls,
{
    let before = spec_default_level(change.default.old);
    let after = spec_default_level(change.default.new);
    let o = spec_opened(before, after, facts.needs);
    lemma_opened(before, after, facts.needs);
    lemma_first_refused(facts.own.power, change.edits);
    assert forall|i: int|
        0 <= i < change.edits.len() && (#[trigger] change.edits[i]).old != change.edits[i].new
            && facts.own.power is Level implies {
        &&& change.edits[i].old matches Some(old) ==> old <= facts.own.power->Level_0
        &&& change.edits[i].new matches Some(new) ==> new <= facts.own.power->Level_0
    } by {
        assert(spec_level_refusal(facts.own.power, change.edits[i]) is None);
    }
    assert forall|i: int|
        0 <= i < facts.needs.len() && before < (#[trigger] facts.needs[i]).before
            && facts.needs[i].after <= after implies facts.agreed is Some && facts.agreed->0.room
        == change.room && facts.agreed->0.opens.contains(facts.needs[i].name) by {
        assert(o.contains(i));
        let k = choose|k: int| 0 <= k < o.len() && o[k] == i;
        assert(facts.needs[o[k]].name == facts.needs[i].name);
    }
}

/// The places of the permissions newly open are those permissions' and no
/// others, rising.
proof fn lemma_opened(db: i64, da: i64, needs: Seq<NeedModel>)
    ensures
        forall|i: int| #[trigger]
            spec_opened(db, da, needs).contains(i) <==> 0 <= i < needs.len() && spec_newly_open(
                db,
                da,
                needs[i].before,
                needs[i].after,
            ),
        forall|a: int, b: int|
            0 <= a < b < spec_opened(db, da, needs).len() ==> #[trigger] spec_opened(
                db,
                da,
                needs,
            )[a] < #[trigger] spec_opened(db, da, needs)[b],
        forall|a: int|
            0 <= a < spec_opened(db, da, needs).len() ==> 0 <= #[trigger] spec_opened(
                db,
                da,
                needs,
            )[a] < needs.len(),
    decreases needs.len(),
{
    let s = spec_opened(db, da, needs);
    if needs.len() > 0 {
        let q = needs.drop_last();
        lemma_opened(db, da, q);
        let b = spec_opened(db, da, q);
        assert forall|i: int| #[trigger]
            s.contains(i) <==> 0 <= i < needs.len() && spec_newly_open(
                db,
                da,
                needs[i].before,
                needs[i].after,
            ) by {
            if s.contains(i) {
                let k = choose|k: int| 0 <= k < s.len() && s[k] == i;
                if k < b.len() {
                    assert(b[k] == i);
                    assert(b.contains(i));
                    assert(q[i] == needs[i]);
                }
            }
            if 0 <= i < needs.len() && spec_newly_open(db, da, needs[i].before, needs[i].after) {
                if i < q.len() {
                    assert(q[i] == needs[i]);
                    assert(b.contains(i));
                    let k = choose|k: int| 0 <= k < b.len() && b[k] == i;
                    assert(s[k] == i);
                } else {
                    assert(s[s.len() - 1] == i);
                }
            }
        }
    }
}

/// The first refusal is one, and no entry before it is refused.
proof fn lemma_first_refused(own: Power, edits: Seq<LevelEdit>)
    ensures
        spec_first_refused(own, edits) is None <==> forall|i: int|
            0 <= i < edits.len() ==> spec_level_refusal(own, #[trigger] edits[i]) is None,
        spec_first_refused(own, edits) matches Some(r) ==> 0 <= r.0 < edits.len()
            && spec_level_refusal(own, edits[r.0]) == Some(r.1) && forall|i: int|
            0 <= i < r.0 ==> spec_level_refusal(own, #[trigger] edits[i]) is None,
    decreases edits.len(),
{
    if edits.len() > 0 {
        let q = edits.drop_last();
        lemma_first_refused(own, q);
        assert forall|i: int| 0 <= i < q.len() implies q[i] == edits[i] by {}
        if spec_first_refused(own, edits) is None {
            assert forall|i: int| 0 <= i < edits.len() implies spec_level_refusal(
                own,
                #[trigger] edits[i],
            ) is None by {
                if i < q.len() {
                    assert(q[i] == edits[i]);
                }
            }
        } else {
            let r = spec_first_refused(own, edits)->0;
            assert(edits.last() == edits[edits.len() - 1]);
            assert forall|i: int| 0 <= i < r.0 implies spec_level_refusal(
                own,
                #[trigger] edits[i],
            ) is None by {
                assert(q[i] == edits[i]);
            }
            if spec_first_refused(own, q) is Some {
                assert(q[r.0] == edits[r.0]);
            }
        }
    }
}

} // verus!
