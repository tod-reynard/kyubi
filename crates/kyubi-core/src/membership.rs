// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Joining and leaving a room: what an account may do about its membership
//! of a room, and what each ask leads to.
//!
//! Component 95 of [verification.md](../../../docs/verification.md),
//! "Joining and leaving a room", properties JL-1 to JL-10 (D280 to D282).
//!
//! - [`offers`] says which of the four asks a window offers for a room;
//! - [`step`] says what an ask leads to, from the account's membership at
//!   the moment the ask is carried out: a refusal, a question to the user
//!   first, a join or a leave. A leave comes with a [`LeavePermit`], which
//!   names the room and the way it is left, and which the call that leaves
//!   takes by value;
//! - [`leave_notice`] says what the question warns of: how the account could
//!   come back, and whether the room is left with nobody in it or with nobody
//!   to manage it;
//! - [`words_cut`] says how much of a text on an invitation is shown, which a
//!   stranger wrote;
//! - [`common`] says which of the rooms the account shares with the sender an
//!   invitation lists, those that take only people somebody let in first.
//!
//! There are two ways to leave. matrix-sdk 0.20.1's `Room::leave` also leaves
//! every earlier version of the room the account is in, by the `predecessor`
//! the room's creator wrote. So it is used only for a room whose create event
//! the client holds and that names none, and any other room is left with a
//! request that names that room alone.
//!
//! The account's actor reads the membership and the create event just before
//! it acts. A button drawn before a sync came in then asks for something the
//! membership no longer allows, and is refused. Rooms are the shell's
//! interned keys, never room IDs.
#[cfg(verus_only)]
use crate::person::spec_is_cut;
use crate::person::text_cut;
use crate::room_list::Membership;
use vstd::prelude::*;

verus! {

/// JL-4. Which way a room is left: by the SDK's own leave when the room
/// cannot name a predecessor, and by a request for this room alone when it
/// names one or may still turn out to.
pub closed spec fn spec_leave_way(may_name_predecessor: bool) -> LeaveWay {
    if may_name_predecessor {
        LeaveWay::ThisRoomOnly
    } else {
        LeaveWay::WithTheSdk
    }
}

/// JL-1, JL-2, JL-5. Whether an ask fits the account's membership of a room,
/// which is `None` for a room the account's client does not have: an
/// invitation is accepted or declined, a joined room is left, and a request
/// to join is withdrawn.
pub closed spec fn spec_fits(ask: Ask, membership: Option<Membership>) -> bool {
    match ask {
        Ask::Accept | Ask::Decline => membership == Some(Membership::Invited),
        Ask::Leave => membership == Some(Membership::Joined),
        Ask::Withdraw => membership == Some(Membership::Knocked),
    }
}

/// JL-6. Why an ask that does not fit is refused.
pub closed spec fn spec_refusal(ask: Ask, membership: Option<Membership>) -> Refusal {
    if membership is None {
        Refusal::UnknownRoom
    } else {
        match ask {
            Ask::Accept | Ask::Decline => Refusal::NotInvited,
            Ask::Leave => Refusal::NotJoined,
            Ask::Withdraw => Refusal::NotKnocked,
        }
    }
}

/// JL-1 to JL-4 and JL-6. What an ask leads to: a refusal when it does not
/// fit the account's membership; otherwise a join for an invitation accepted,
/// a question for a joined room whose leave the user has not confirmed, and a
/// leave of this room for the rest.
pub closed spec fn spec_step(
    room: u64,
    ask: Ask,
    membership: Option<Membership>,
    confirmed: bool,
    may_name_predecessor: bool,
) -> StepModel {
    if !spec_fits(ask, membership) {
        StepModel::Refuse(spec_refusal(ask, membership))
    } else if ask is Accept {
        StepModel::Join
    } else if ask is Leave && !confirmed {
        StepModel::Confirm
    } else {
        StepModel::Leave(LeaveModel { room, way: spec_leave_way(may_name_predecessor) })
    }
}

/// JL-2, JL-4. Whether these facts lead to this leave, of this room and this
/// way: what holds of every [`LeavePermit`] and the facts it was issued
/// under.
pub closed spec fn spec_leave_allowed(facts: LeaveFacts, leave: LeaveModel) -> bool {
    spec_step(leave.room, facts.ask, facts.membership, facts.confirmed, facts.may_name_predecessor)
        == StepModel::Leave(leave)
}

/// JL-5. The asks offered for a room: each that fits the membership.
pub closed spec fn spec_offers(membership: Option<Membership>) -> Offers {
    Offers {
        accept: spec_fits(Ask::Accept, membership),
        decline: spec_fits(Ask::Decline, membership),
        leave: spec_fits(Ask::Leave, membership),
        withdraw: spec_fits(Ask::Withdraw, membership),
    }
}

/// JL-7. How an account that left a room with this join rule can be in it
/// again.
pub closed spec fn spec_return(rule: JoinRule) -> Return {
    match rule {
        JoinRule::Public => Return::Freely,
        JoinRule::Restricted => Return::FromAnotherRoom,
        JoinRule::Knock | JoinRule::KnockRestricted => Return::ByAsking,
        JoinRule::Invite | JoinRule::Private | JoinRule::Other => Return::ByInvitation,
    }
}

/// JL-7. What the question before a leave warns of. Members that could not be
/// read are warned about in neither way.
pub closed spec fn spec_leave_notice(rule: JoinRule, members: Option<Others>) -> LeaveNotice {
    match members {
        None => LeaveNotice { again: spec_return(rule), empties: false, last_manager: false },
        Some(others) => LeaveNotice {
            again: spec_return(rule),
            empties: others.joined == 0,
            last_manager: others.joined > 0 && others.own_manages && others.managers == 0,
        },
    }
}

/// JL-8. The most characters of a name on an invitation that are shown.
pub const NAME_CHARS: usize = 100;

/// JL-8. The most characters of a topic or a reason that are shown.
pub const WORDS_CHARS: usize = 500;

/// JL-8. The most lines of a topic or a reason that are shown.
pub const WORDS_LINES: usize = 8;

/// JL-8. The most characters of a reason that a list of invitations shows.
pub const LISTED_CHARS: usize = 120;

/// JL-9. The most shared rooms an invitation lists.
pub const COMMON_LISTED: usize = 5;

/// JL-8. Whether `shown` characters are the longest beginning of a text on an
/// invitation that keeps to the limits of its kind.
pub closed spec fn spec_words_cut(text: Seq<char>, words: Words, shown: int) -> bool {
    match words {
        Words::Name => spec_is_cut(text, NAME_CHARS as int, 1, shown),
        Words::Topic | Words::Reason => spec_is_cut(
            text,
            WORDS_CHARS as int,
            WORDS_LINES as int,
            shown,
        ),
        Words::ListedReason => spec_is_cut(text, LISTED_CHARS as int, 1, shown),
    }
}

/// JL-9. Whether a room with this join rule takes only people somebody let
/// in, one by one. A room that takes the members of another one does not count:
/// the other may take anybody. Nor does one whose rule is not known.
pub closed spec fn spec_guarded(rule: JoinRule) -> bool {
    match rule {
        JoinRule::Knock | JoinRule::Invite | JoinRule::Private => true,
        JoinRule::Public | JoinRule::Restricted | JoinRule::KnockRestricted | JoinRule::Other => {
            false
        },
    }
}

/// JL-9. The places, rising, of the rooms the sender is in and that are
/// guarded or not, as `guarded` says.
pub closed spec fn spec_met(rooms: Seq<Met>, guarded: bool) -> Seq<int>
    decreases rooms.len(),
{
    if rooms.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_met(rooms.drop_last(), guarded);
        if rooms.last().here && spec_guarded(rooms.last().rule) == guarded {
            before.push(rooms.len() - 1)
        } else {
            before
        }
    }
}

/// JL-9. The places of all rooms the sender is in, in the order they are
/// listed: the guarded ones, then the others.
pub closed spec fn spec_listed(rooms: Seq<Met>) -> Seq<int> {
    spec_met(rooms, true) + spec_met(rooms, false)
}

/// JL-9 and JL-10. What an invitation says of the rooms.
pub closed spec fn spec_common(rooms: Seq<Met>, most: int, common: Common) -> bool {
    let listed = spec_listed(rooms);
    &&& common.all == listed.len()
    &&& common.shown@.map_values(|place: usize| place as int) == if listed.len() <= most {
        listed
    } else {
        listed.take(most)
    }
}

/// A text on an invitation, all of which somebody else wrote.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Words {
    /// The name of the room or of the sender.
    Name,
    /// The room's topic.
    Topic,
    /// The sender's reason, on the invitation's page.
    Reason,
    /// The sender's reason, in a list of invitations.
    ListedReason,
}

/// A room the account has joined, as its store has it, seen for the sender of
/// an invitation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Met {
    /// The store says that the sender is in it.
    pub here: bool,
    /// Who can join it.
    pub rule: JoinRule,
}

/// What an invitation says of the rooms the account shares with its sender.
#[derive(Clone, PartialEq, Eq)]
pub struct Common {
    /// The rooms it lists, as places into those it was asked about.
    pub shown: Vec<usize>,
    /// How many there are, listed or not.
    pub all: usize,
}

/// What the user asks about an account's membership of a room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// Accept the invitation.
    Accept,
    /// Decline the invitation.
    Decline,
    /// Leave the joined room.
    Leave,
    /// Withdraw the request to join.
    Withdraw,
}

/// How a room is left.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LeaveWay {
    /// By the SDK's `Room::leave`. The client holds the room's create event
    /// and that names no predecessor, so this leaves this room and no other.
    WithTheSdk,
    /// By a `/leave` request that names this room, and no other request. The
    /// SDK's `Room::leave` would follow the predecessor the room names, or may
    /// turn out to name.
    ThisRoomOnly,
}

/// Why an ask is refused.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The account's client has no such room.
    UnknownRoom,
    /// The account is not invited to the room, so there is no invitation to
    /// accept or decline.
    NotInvited,
    /// The account has not joined the room, so it cannot leave it.
    NotJoined,
    /// The account has not asked to join the room, so there is no request to
    /// withdraw.
    NotKnocked,
}

/// What a [`LeavePermit`] names.
pub ghost struct LeaveModel {
    /// The room that is left.
    pub room: u64,
    /// The way it is left.
    pub way: LeaveWay,
}

/// The facts [`step`] was given, besides the room, when it issued a
/// [`LeavePermit`].
pub ghost struct LeaveFacts {
    /// What the user asked.
    pub ask: Ask,
    /// The account's membership of the room.
    pub membership: Option<Membership>,
    /// Whether the user had agreed to the ask.
    pub confirmed: bool,
    /// Whether the room named a predecessor or might turn out to.
    pub may_name_predecessor: bool,
}

/// The permission to leave one room, one way. Its fields are private and it
/// cannot be copied: the only way to one is [`step`], and the call that
/// leaves takes it by value, so one answer leaves one room once (JL-2,
/// JL-4).
pub struct LeavePermit {
    /// The room that is left.
    room: u64,
    /// The way it is left.
    way: LeaveWay,
    /// The facts the permit was issued under. It is ghost state, erased from
    /// the built code; the underscore tells rustc the field is unread there
    /// on purpose.
    _issued: Ghost<LeaveFacts>,
}

impl View for LeavePermit {
    type V = LeaveModel;

    closed spec fn view(&self) -> LeaveModel {
        LeaveModel { room: self.room, way: self.way }
    }
}

impl LeavePermit {
    /// The facts this permit was issued under.
    pub closed spec fn issued_under(self) -> LeaveFacts {
        self._issued@
    }

    /// JL-2, JL-4. The facts the permit was issued under lead to a leave of
    /// the room it names, the way it names.
    #[verifier::type_invariant]
    spec fn issued_for_this_leave(self) -> bool {
        spec_leave_allowed(self._issued@, self@)
    }

    /// The room that is left. The call that takes the permit checks that it
    /// leaves this room.
    ///
    /// JL-2, JL-4: the permit satisfies its invariant.
    pub fn room(&self) -> (room: u64)
        ensures
            room == self@.room,
            spec_leave_allowed(self.issued_under(), self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.room
    }

    /// The way the room is left.
    ///
    /// JL-2, JL-4: the permit satisfies its invariant.
    pub fn way(&self) -> (way: LeaveWay)
        ensures
            way == self@.way,
            spec_leave_allowed(self.issued_under(), self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.way
    }
}

/// What an ask leads to. It is not `Copy` and not `Clone`, since a leave
/// carries its permit.
pub enum Step {
    /// Nothing is sent, and the user is told why.
    Refuse(Refusal),
    /// Nothing is sent yet: the user is asked first, and the same ask comes
    /// again, confirmed, when they agree.
    Confirm,
    /// Join the room, through the account's own join.
    Join,
    /// Leave the room the permit names, the way it names.
    Leave(LeavePermit),
}

/// What an ask leads to, as the specification reads it: a [`Step`] with what
/// its permit names in the permit's place.
pub ghost enum StepModel {
    /// [`Step::Refuse`].
    Refuse(Refusal),
    /// [`Step::Confirm`].
    Confirm,
    /// [`Step::Join`].
    Join,
    /// [`Step::Leave`].
    Leave(LeaveModel),
}

impl View for Step {
    type V = StepModel;

    closed spec fn view(&self) -> StepModel {
        match self {
            Step::Refuse(refusal) => StepModel::Refuse(*refusal),
            Step::Confirm => StepModel::Confirm,
            Step::Join => StepModel::Join,
            Step::Leave(permit) => StepModel::Leave(permit@),
        }
    }
}

/// The asks a window offers for a room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Offers {
    /// Whether [`Ask::Accept`] is offered.
    pub accept: bool,
    /// Whether [`Ask::Decline`] is offered.
    pub decline: bool,
    /// Whether [`Ask::Leave`] is offered.
    pub leave: bool,
    /// Whether [`Ask::Withdraw`] is offered.
    pub withdraw: bool,
}

/// A room's join rule, as the account's client holds it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum JoinRule {
    /// Anyone may join.
    Public,
    /// Anyone may ask to be invited.
    Knock,
    /// Members of other rooms the rule lists may join.
    Restricted,
    /// Members of other rooms the rule lists may join, and anyone may ask to
    /// be invited.
    KnockRestricted,
    /// Only invited people may join.
    Invite,
    /// Reserved by the Matrix specification, with no meaning yet.
    Private,
    /// A rule kyubi does not know, or none held.
    Other,
}

/// How an account that left a room can be in it again.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Return {
    /// By joining it.
    Freely,
    /// By joining it, while the account is in one of the rooms the join rule
    /// lists.
    FromAnotherRoom,
    /// By asking to join, and being let in.
    ByAsking,
    /// By being invited again, and no other way.
    ByInvitation,
}

/// The members of a room, as far as leaving it is concerned.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Others {
    /// How many members other than the account have joined.
    pub joined: u64,
    /// How many of those are administrators or creators.
    pub managers: u64,
    /// Whether the account is an administrator or a creator.
    pub own_manages: bool,
}

/// What the question before a leave warns of.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LeaveNotice {
    /// How the account could be in the room again.
    pub again: Return,
    /// Whether nobody is left in the room.
    pub empties: bool,
    /// Whether people are left in the room and none of them can manage it,
    /// where the account could.
    pub last_manager: bool,
}

/// Decides what an ask about an account's membership of a room leads to.
/// `room` is the room as the shell's interned key; `membership` is the
/// account's membership as its client has it now, `None` when the client has
/// no such room; `confirmed` is whether the user has already agreed to this
/// very ask. `may_name_predecessor` is whether the room's create event names
/// a predecessor, also when the account knows nothing of that room, or the
/// client holds no create event for the room, since one that arrives later
/// could name one.
///
/// - JL-1: a join, exactly for an invitation accepted.
/// - JL-2: a leave, exactly for an invitation declined, a joined room whose
///   leave is confirmed, and a request to join withdrawn. Its permit names
///   this room and was issued under these facts.
/// - JL-3: the user is asked first exactly for a joined room whose leave is
///   not confirmed, and about nothing else.
/// - JL-4: the permit names the SDK's own leave exactly for a room that
///   cannot name a predecessor.
/// - JL-6: every other ask is refused, with [`Refusal::UnknownRoom`] exactly
///   for a room the client does not have, and otherwise with what the ask
///   lacks. The function has no precondition and never panics.
pub fn step(
    room: u64,
    ask: Ask,
    membership: Option<Membership>,
    confirmed: bool,
    may_name_predecessor: bool,
) -> (answer: Step)
    ensures
        answer@ == spec_step(room, ask, membership, confirmed, may_name_predecessor),
        // JL-1.
        answer is Join <==> ask is Accept && membership == Some(Membership::Invited),
        // JL-2.
        answer is Leave <==> {
            ||| ask is Decline && membership == Some(Membership::Invited)
            ||| ask is Leave && membership == Some(Membership::Joined) && confirmed
            ||| ask is Withdraw && membership == Some(Membership::Knocked)
        },
        answer matches Step::Leave(permit) ==> permit@.room == room && permit.issued_under() == (
        LeaveFacts { ask, membership, confirmed, may_name_predecessor }),
        // JL-3.
        answer is Confirm <==> ask is Leave && membership == Some(Membership::Joined) && !confirmed,
        // JL-4.
        answer matches Step::Leave(permit) ==> (permit@.way is WithTheSdk
            <==> !may_name_predecessor),
        answer matches Step::Leave(permit) ==> (permit@.way is ThisRoomOnly
            <==> may_name_predecessor),
        // JL-6.
        answer == Step::Refuse(Refusal::UnknownRoom) <==> membership is None,
        answer == Step::Refuse(Refusal::NotInvited) <==> (ask is Accept || ask is Decline)
            && membership is Some && membership != Some(Membership::Invited),
        answer == Step::Refuse(Refusal::NotJoined) <==> ask is Leave && membership is Some
            && membership != Some(Membership::Joined),
        answer == Step::Refuse(Refusal::NotKnocked) <==> ask is Withdraw && membership is Some
            && membership != Some(Membership::Knocked),
{
    let Some(current) = membership else {
        return Step::Refuse(Refusal::UnknownRoom);
    };
    match (ask, current) {
        (Ask::Accept, Membership::Invited) => Step::Join,
        (Ask::Leave, Membership::Joined) if !confirmed => Step::Confirm,
        (Ask::Decline, Membership::Invited)
        | (Ask::Leave, Membership::Joined)
        | (Ask::Withdraw, Membership::Knocked) => Step::Leave(
            LeavePermit {
                room,
                way: if may_name_predecessor {
                    LeaveWay::ThisRoomOnly
                } else {
                    LeaveWay::WithTheSdk
                },
                _issued: Ghost(LeaveFacts { ask, membership, confirmed, may_name_predecessor }),
            },
        ),
        (Ask::Accept | Ask::Decline, _) => Step::Refuse(Refusal::NotInvited),
        (Ask::Leave, _) => Step::Refuse(Refusal::NotJoined),
        (Ask::Withdraw, _) => Step::Refuse(Refusal::NotKnocked),
    }
}

/// Decides which asks a window offers for a room, from the account's
/// membership of it, `None` when the account's client has no such room.
///
/// JL-5: exactly the asks [`step`] does not refuse with that membership,
/// whatever is confirmed and whatever the room names: an
/// invitation can be accepted and declined, a joined room left, a request to
/// join withdrawn, and nothing can be asked of any other room. JL-6: the
/// function has no precondition and never panics.
pub fn offers(membership: Option<Membership>) -> (offered: Offers)
    ensures
        offered == spec_offers(membership),
        offered.accept <==> membership == Some(Membership::Invited),
        offered.decline <==> membership == Some(Membership::Invited),
        offered.leave <==> membership == Some(Membership::Joined),
        offered.withdraw <==> membership == Some(Membership::Knocked),
{
    let invited = matches!(membership, Some(Membership::Invited));
    Offers {
        accept: invited,
        decline: invited,
        leave: matches!(membership, Some(Membership::Joined)),
        withdraw: matches!(membership, Some(Membership::Knocked)),
    }
}

/// Decides what the question before leaving a joined room warns of, from the
/// room's join rule and its members, `None` when they could not be read.
///
/// JL-7: an account can come back freely exactly to a public room, from
/// another room exactly to a restricted one, by asking exactly to one that
/// takes knocks, and by a new invitation alone to every other, one whose rule
/// is unknown included. The room is emptied exactly when the members are
/// known and no other has joined, and loses its last manager exactly when
/// they are known, others have joined, the account manages the room and none
/// of the others does. JL-6: the function has no precondition and never
/// panics.
pub fn leave_notice(rule: JoinRule, members: Option<Others>) -> (notice: LeaveNotice)
    ensures
        notice == spec_leave_notice(rule, members),
        notice.again is Freely <==> rule is Public,
        notice.again is FromAnotherRoom <==> rule is Restricted,
        notice.again is ByAsking <==> rule is Knock || rule is KnockRestricted,
        notice.again is ByInvitation <==> rule is Invite || rule is Private || rule is Other,
        notice.empties <==> (members matches Some(others) && others.joined == 0),
        notice.last_manager <==> (members matches Some(others) && others.joined > 0
            && others.own_manages && others.managers == 0),
{
    let again = match rule {
        JoinRule::Public => Return::Freely,
        JoinRule::Restricted => Return::FromAnotherRoom,
        JoinRule::Knock | JoinRule::KnockRestricted => Return::ByAsking,
        JoinRule::Invite | JoinRule::Private | JoinRule::Other => Return::ByInvitation,
    };
    let (empties, last_manager) = match members {
        None => (false, false),
        Some(others) => (
            others.joined == 0,
            others.joined > 0 && others.own_manages && others.managers == 0,
        ),
    };
    LeaveNotice { again, empties, last_manager }
}

/// Decides how many characters of a text on an invitation are shown, from its
/// start.
///
/// - JL-8: a name is cut at 100 characters and one line, a topic and a reason
///   at 500 characters and 8 lines, and a reason in a list at 120 characters
///   and one line, each as [`text_cut`] cuts (PV-13, PV-14): the answer is
///   the longest beginning that keeps to both limits.
/// - JL-6: the function has no precondition and never panics.
pub fn words_cut(text: &[char], words: Words) -> (shown: usize)
    ensures
        spec_words_cut(text@, words, shown as int),
        // The limits in numbers.
        words is Name ==> spec_is_cut(text@, 100, 1, shown as int),
        words is Topic || words is Reason ==> spec_is_cut(text@, 500, 8, shown as int),
        words is ListedReason ==> spec_is_cut(text@, 120, 1, shown as int),
        // What that is in the text, for a caller that reads no further.
        shown <= text@.len(),
        words is Name ==> shown <= 100,
        words is Topic || words is Reason ==> shown <= 500,
        words is ListedReason ==> shown <= 120,
        words is Name || words is ListedReason ==> forall|k: int|
            0 <= k < shown ==> (#[trigger] text@[k]) != '\n',
        shown < text@.len() ==> text@[shown as int] == '\n' || shown == match words {
            Words::Name => 100int,
            Words::Topic | Words::Reason => 500,
            Words::ListedReason => 120,
        },
{
    match words {
        Words::Name => text_cut(text, NAME_CHARS, 1),
        Words::Topic | Words::Reason => text_cut(text, WORDS_CHARS, WORDS_LINES),
        Words::ListedReason => text_cut(text, LISTED_CHARS, 1),
    }
}

/// Decides which of the rooms the account shares with the sender of an
/// invitation are listed.
///
/// - JL-9: only rooms the sender is in are listed, each once: first those
///   that take only people somebody let in (`knock`, `invite`, `private`),
///   then the others, each kind in the order of `rooms`. Where there are more
///   than five, the first five of that order are.
/// - JL-10: `all` counts every room the sender is in, listed or not.
/// - JL-6: the function has no precondition and never panics.
pub fn common(rooms: &[Met]) -> (common: Common)
    ensures
        spec_common(rooms@, COMMON_LISTED as int, common),
        // JL-9. Only rooms the sender is in.
        forall|k: int|
            0 <= k < common.shown@.len() ==> (#[trigger] common.shown@[k]) < rooms@.len()
                && rooms@[common.shown@[k] as int].here,
        // JL-9. The guarded ones first, each kind rising, so each room once.
        forall|j: int, k: int|
            0 <= j < k < common.shown@.len() ==> {
                let one = #[trigger] common.shown@[j];
                let other = #[trigger] common.shown@[k];
                let first = spec_guarded(rooms@[one as int].rule);
                let second = spec_guarded(rooms@[other as int].rule);
                first && !second || first == second && one < other
            },
        // JL-9. As many as fit, and JL-10.
        common.shown@.len() == if common.all <= 5 {
            common.all
        } else {
            5
        },
        common.all <= rooms@.len(),
        // JL-9. A room that is left out would have come after every listed
        // one.
        forall|i: int, k: int|
            0 <= i < rooms@.len() && (#[trigger] rooms@[i]).here && !common.shown@.contains(
                i as usize,
            ) && 0 <= k < common.shown@.len() ==> {
                let listed = #[trigger] common.shown@[k];
                let first = spec_guarded(rooms@[listed as int].rule);
                let second = spec_guarded(rooms@[i].rule);
                first && !second || first == second && listed < i
            },
        // JL-10. None is said to be shared exactly where the sender is in
        // none.
        common.all == 0 <==> forall|i: int| 0 <= i < rooms@.len() ==> !(#[trigger] rooms@[i]).here,
{
    let mut shown = met(rooms, true);
    let mut others = met(rooms, false);
    proof {
        lemma_the_listed_rooms(rooms@);
    }
    shown.append(&mut others);
    let all = shown.len();
    proof {
        assert(shown@.map_values(|place: usize| place as int) =~= spec_listed(rooms@));
    }
    let ghost listed = shown@;
    shown.truncate(COMMON_LISTED);
    proof {
        let answer = spec_listed(rooms@);
        assert forall|k: int| 0 <= k < listed.len() implies (#[trigger] listed[k]) as int
            == answer[k] by {
            assert(listed.map_values(|place: usize| place as int)[k] == listed[k] as int);
        }
        assert forall|k: int| 0 <= k < shown@.len() implies (#[trigger] shown@[k]) as int
            == answer[k] by {
            assert(shown@[k] == listed[k]);
        }
        if all <= COMMON_LISTED {
            assert(shown@.map_values(|place: usize| place as int) =~= answer);
        } else {
            assert(shown@.map_values(|place: usize| place as int) =~= answer.take(
                COMMON_LISTED as int,
            ));
        }
        assert forall|i: int, k: int|
            0 <= i < rooms@.len() && (#[trigger] rooms@[i]).here && !shown@.contains(i as usize)
                && 0 <= k < shown@.len() implies {
            let listed = #[trigger] shown@[k];
            let first = spec_guarded(rooms@[listed as int].rule);
            let second = spec_guarded(rooms@[i].rule);
            first && !second || first == second && listed < i
        } by {
            assert(answer.contains(i));
            let m = choose|m: int| 0 <= m < answer.len() && answer[m] == i;
            if m < shown@.len() {
                assert(shown@[m] == i as usize);
                assert(shown@.contains(i as usize));
            }
            assert(k < m);
            assert(answer[k] == shown@[k] as int);
            assert(spec_before(rooms@, answer[k], answer[m]));
        }
        if all == 0 {
            assert forall|i: int| 0 <= i < rooms@.len() implies !(#[trigger] rooms@[i]).here by {
                if rooms@[i].here {
                    assert(answer.contains(i));
                }
            }
        } else {
            assert(rooms@[answer[0]].here);
        }
        assert forall|j: int, k: int| 0 <= j < k < shown@.len() implies {
            let one = #[trigger] shown@[j];
            let other = #[trigger] shown@[k];
            let first = spec_guarded(rooms@[one as int].rule);
            let second = spec_guarded(rooms@[other as int].rule);
            first && !second || first == second && one < other
        } by {
            assert(spec_before(rooms@, answer[j], answer[k]));
        }
    }
    Common { shown, all }
}

/// JL-9. Whether a room with this join rule takes only people somebody let
/// in.
fn guarded(rule: JoinRule) -> (guarded: bool)
    ensures
        guarded == spec_guarded(rule),
{
    match rule {
        JoinRule::Knock | JoinRule::Invite | JoinRule::Private => true,
        JoinRule::Public | JoinRule::Restricted | JoinRule::KnockRestricted | JoinRule::Other => {
            false
        },
    }
}

/// JL-9. The places of the rooms the sender is in that are guarded, or of
/// those that are not.
fn met(rooms: &[Met], which: bool) -> (places: Vec<usize>)
    ensures
        places@.len() == spec_met(rooms@, which).len(),
        forall|k: int|
            0 <= k < places@.len() ==> (#[trigger] places@[k]) as int == spec_met(rooms@, which)[k],
{
    let mut places: Vec<usize> = Vec::new();
    let mut next: usize = 0;
    while next < rooms.len()
        invariant
            next <= rooms@.len(),
            places@.len() == spec_met(rooms@.subrange(0, next as int), which).len(),
            forall|k: int|
                0 <= k < places@.len() ==> (#[trigger] places@[k]) as int == spec_met(
                    rooms@.subrange(0, next as int),
                    which,
                )[k],
        decreases rooms@.len() - next,
    {
        let room = rooms[next];
        proof {
            let read = rooms@.subrange(0, next as int);
            assert(rooms@.subrange(0, next + 1) =~= read.push(room));
            assert(read.push(room).drop_last() =~= read);
        }
        if room.here && guarded(room.rule) == which {
            places.push(next);
        }
        next += 1;
    }
    proof {
        assert(rooms@.subrange(0, next as int) =~= rooms@);
    }
    places
}

/// JL-9. Whether one shared room is listed before another.
spec fn spec_before(rooms: Seq<Met>, one: int, other: int) -> bool {
    let first = spec_guarded(rooms[one].rule);
    let second = spec_guarded(rooms[other].rule);
    first && !second || first == second && one < other
}

/// JL-9. What the places of one kind are: rising places of rooms the sender
/// is in and that are of that kind, and all of them.
proof fn lemma_the_rooms_of_a_kind(rooms: Seq<Met>, which: bool)
    ensures
        forall|k: int|
            0 <= k < spec_met(rooms, which).len() ==> {
                let place = #[trigger] spec_met(rooms, which)[k];
                0 <= place < rooms.len() && rooms[place].here && spec_guarded(rooms[place].rule)
                    == which
            },
        forall|j: int, k: int|
            0 <= j < k < spec_met(rooms, which).len() ==> (#[trigger] spec_met(rooms, which)[j]) < (
            #[trigger] spec_met(rooms, which)[k]),
        forall|i: int|
            0 <= i < rooms.len() && (#[trigger] rooms[i]).here && spec_guarded(rooms[i].rule)
                == which ==> spec_met(rooms, which).contains(i),
    decreases rooms.len(),
{
    if rooms.len() > 0 {
        let read = rooms.drop_last();
        let before = spec_met(read, which);
        let after = spec_met(rooms, which);
        lemma_the_rooms_of_a_kind(read, which);
        assert forall|k: int| 0 <= k < after.len() implies {
            let place = #[trigger] after[k];
            0 <= place < rooms.len() && rooms[place].here && spec_guarded(rooms[place].rule)
                == which
        } by {
            if k < before.len() {
                assert(after[k] == before[k]);
                assert(read[before[k]] == rooms[before[k]]);
            }
        }
        assert forall|j: int, k: int| 0 <= j < k < after.len() implies (#[trigger] after[j]) < (
        #[trigger] after[k]) by {
            assert(after[j] == before[j]);
            if k < before.len() {
                assert(after[k] == before[k]);
            }
        }
        assert forall|i: int|
            0 <= i < rooms.len() && (#[trigger] rooms[i]).here && spec_guarded(rooms[i].rule)
                == which implies after.contains(i) by {
            if i < read.len() {
                assert(read[i] == rooms[i]);
                assert(before.contains(i));
                let k = choose|k: int| 0 <= k < before.len() && before[k] == i;
                assert(after[k] == i);
            } else {
                assert(after[before.len() as int] == i);
            }
        }
    }
}

/// JL-10. The two kinds are together no more than the rooms.
proof fn lemma_no_more_than_the_rooms(rooms: Seq<Met>)
    ensures
        spec_met(rooms, true).len() + spec_met(rooms, false).len() <= rooms.len(),
    decreases rooms.len(),
{
    if rooms.len() > 0 {
        lemma_no_more_than_the_rooms(rooms.drop_last());
    }
}

/// JL-9 and JL-10. The whole list: rooms the sender is in, each before those
/// that come after it, and none left out.
proof fn lemma_the_listed_rooms(rooms: Seq<Met>)
    ensures
        spec_listed(rooms).len() <= rooms.len(),
        forall|k: int|
            0 <= k < spec_listed(rooms).len() ==> {
                let place = #[trigger] spec_listed(rooms)[k];
                0 <= place < rooms.len() && rooms[place].here
            },
        forall|j: int, k: int|
            0 <= j < k < spec_listed(rooms).len() ==> #[trigger] spec_before(
                rooms,
                spec_listed(rooms)[j],
                spec_listed(rooms)[k],
            ),
        forall|i: int|
            0 <= i < rooms.len() && (#[trigger] rooms[i]).here ==> spec_listed(rooms).contains(i),
{
    let first = spec_met(rooms, true);
    let then = spec_met(rooms, false);
    let listed = spec_listed(rooms);
    lemma_the_rooms_of_a_kind(rooms, true);
    lemma_the_rooms_of_a_kind(rooms, false);
    lemma_no_more_than_the_rooms(rooms);
    assert(listed =~= first + then);
    assert forall|k: int| 0 <= k < listed.len() implies {
        let place = #[trigger] listed[k];
        0 <= place < rooms.len() && rooms[place].here && spec_guarded(rooms[place].rule) == (k
            < first.len())
    } by {
        if k < first.len() {
            assert(listed[k] == first[k]);
        } else {
            assert(listed[k] == then[k - first.len()]);
        }
    }
    assert forall|j: int, k: int| 0 <= j < k < listed.len() implies #[trigger] spec_before(
        rooms,
        listed[j],
        listed[k],
    ) by {
        if k < first.len() {
            assert(listed[j] == first[j] && listed[k] == first[k]);
        } else if j >= first.len() {
            assert(listed[j] == then[j - first.len()] && listed[k] == then[k - first.len()]);
        }
    }
    assert forall|i: int|
        0 <= i < rooms.len() && (#[trigger] rooms[i]).here implies listed.contains(i) by {
        if spec_guarded(rooms[i].rule) {
            assert(first.contains(i));
            let k = choose|k: int| 0 <= k < first.len() && first[k] == i;
            assert(listed[k] == i);
        } else {
            assert(then.contains(i));
            let k = choose|k: int| 0 <= k < then.len() && then[k] == i;
            assert(listed[first.len() + k] == i);
        }
    }
}

/// JL-2, JL-4. What a permit stands for, in literal terms: an invitation
/// declined, a joined room whose leave the user confirmed, or a request to
/// join withdrawn; and the SDK's leave exactly when the room could not name a
/// predecessor.
pub proof fn lemma_jl2_what_a_permit_stands_for(facts: LeaveFacts, leave: LeaveModel)
    ensures
        spec_leave_allowed(facts, leave) <==> {
            &&& {
                ||| facts.ask is Decline && facts.membership == Some(Membership::Invited)
                ||| facts.ask is Leave && facts.membership == Some(Membership::Joined)
                    && facts.confirmed
                ||| facts.ask is Withdraw && facts.membership == Some(Membership::Knocked)
            }
            &&& leave.way is WithTheSdk <==> !facts.may_name_predecessor
        },
{
}

/// JL-3. Confirming answers the question and changes nothing else: a
/// confirmed ask is never asked about again, the ask that was waiting for the
/// answer becomes a leave, and every other ask leads where it led.
pub proof fn lemma_jl3_confirming_only_answers_the_question(
    room: u64,
    ask: Ask,
    membership: Option<Membership>,
    may_name_predecessor: bool,
)
    ensures
        ({
            let before = spec_step(room, ask, membership, false, may_name_predecessor);
            let after = spec_step(room, ask, membership, true, may_name_predecessor);
            &&& !(after is Confirm)
            &&& before is Confirm ==> after is Leave
            &&& !(before is Confirm) ==> after == before
        }),
{
}

/// JL-4. What a room's creator wrote as its predecessor, or may have written,
/// changes only how the room is left. It never keeps the user from leaving or
/// declining, never brings a question or a join, never changes which room is
/// left, and never leads to the SDK's leave, which would leave the room named
/// too.
pub proof fn lemma_jl4_a_predecessor_changes_only_the_way(
    room: u64,
    ask: Ask,
    membership: Option<Membership>,
    confirmed: bool,
)
    ensures
        ({
            let named = spec_step(room, ask, membership, confirmed, true);
            let unnamed = spec_step(room, ask, membership, confirmed, false);
            let this_room_only = LeaveModel { room, way: LeaveWay::ThisRoomOnly };
            let with_the_sdk = LeaveModel { room, way: LeaveWay::WithTheSdk };
            &&& named is Leave ==> named == StepModel::Leave(this_room_only)
            &&& unnamed is Leave ==> unnamed == StepModel::Leave(with_the_sdk)
            &&& named is Leave <==> unnamed is Leave
            &&& !(unnamed is Leave) ==> named == unnamed
        }),
{
}

/// JL-5. An ask is offered exactly when it is not refused, whatever is
/// confirmed and whatever the room names.
pub proof fn lemma_jl5_the_offers_are_what_is_not_refused(
    room: u64,
    membership: Option<Membership>,
    confirmed: bool,
    may_name_predecessor: bool,
)
    ensures
        ({
            let refused = |ask: Ask|
                spec_step(room, ask, membership, confirmed, may_name_predecessor) is Refuse;
            let offered = spec_offers(membership);
            &&& offered.accept <==> !refused(Ask::Accept)
            &&& offered.decline <==> !refused(Ask::Decline)
            &&& offered.leave <==> !refused(Ask::Leave)
            &&& offered.withdraw <==> !refused(Ask::Withdraw)
        }),
{
}

/// JL-7. The warnings by example, for any join rule: members that could not
/// be read warn of nothing; a room the account is alone in is emptied, and
/// has nobody left who would miss a manager; one of two managers goes
/// without a warning and the only one does not; and a member who manages
/// nothing takes no manager away.
pub proof fn lemma_jl7_the_warnings_by_example(rule: JoinRule, joined: u64, managers: u64)
    ensures
        ({
            let warned = |members: Option<Others>|
                {
                    let notice = spec_leave_notice(rule, members);
                    (notice.empties, notice.last_manager)
                };
            &&& warned(None) == (false, false)
            &&& warned(Some(Others { joined: 0, managers, own_manages: true })) == (true, false)
            &&& warned(Some(Others { joined: 0, managers, own_manages: false })) == (true, false)
            &&& joined > 0 ==> {
                &&& warned(Some(Others { joined, managers: 0, own_manages: true })) == (false, true)
                &&& warned(Some(Others { joined, managers: 1, own_manages: true })) == (
                    false,
                    false,
                )
                &&& warned(Some(Others { joined, managers, own_manages: false })) == (false, false)
            }
        }),
{
}

/// JL-9. Which rules guard a room, in literal terms.
pub proof fn lemma_jl9_which_rooms_are_guarded(rule: JoinRule)
    ensures
        spec_guarded(rule) <==> rule is Knock || rule is Invite || rule is Private,
        rule is Public || rule is Other ==> !spec_guarded(rule),
        spec_return(rule) is Freely || spec_return(rule) is FromAnotherRoom ==> !spec_guarded(rule),
{
}

/// JL-9 and JL-10. The list by example: of a public room, a room the sender
/// is not in and an invite-only one, the invite-only one comes first, and
/// alone where only one fits; both are counted.
pub proof fn lemma_jl9_the_list_by_example(common: Common, most: int)
    requires
        0 <= most,
        spec_common(
            seq![
                Met { here: true, rule: JoinRule::Public },
                Met { here: false, rule: JoinRule::Invite },
                Met { here: true, rule: JoinRule::Invite },
            ],
            most,
            common,
        ),
    ensures
        common.all == 2,
        most == 0 ==> common.shown@.len() == 0,
        most == 1 ==> common.shown@ == seq![2usize],
        most >= 2 ==> common.shown@ == seq![2usize, 0usize],
{
    let public = Met { here: true, rule: JoinRule::Public };
    let elsewhere = Met { here: false, rule: JoinRule::Invite };
    let invited = Met { here: true, rule: JoinRule::Invite };
    let rooms = seq![public, elsewhere, invited];
    assert(rooms.drop_last() =~= seq![public, elsewhere]);
    assert(seq![public, elsewhere].drop_last() =~= seq![public]);
    assert(seq![public].drop_last() =~= Seq::<Met>::empty());
    reveal_with_fuel(spec_met, 4);
    assert(spec_met(rooms, true) =~= seq![2int]);
    assert(spec_met(rooms, false) =~= seq![0int]);
    let listed = spec_listed(rooms);
    assert(listed =~= seq![2int, 0int]);
    let shown = common.shown@.map_values(|place: usize| place as int);
    assert(shown.len() == common.shown@.len());
    assert forall|k: int| 0 <= k < common.shown@.len() implies (#[trigger] common.shown@[k]) as int
        == listed[k] by {
        assert(shown[k] == common.shown@[k] as int);
    }
    if most == 1 {
        assert(common.shown@ =~= seq![2usize]);
    }
    if most >= 2 {
        assert(common.shown@ =~= seq![2usize, 0usize]);
    }
}

} // verus!
