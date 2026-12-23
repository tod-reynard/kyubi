// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Asking to join a room: when an account may ask, what is sent, what became
//! of a request, and which requests of others are listed and told of.
//!
//! Component 144 of [verification.md](../../../docs/verification.md),
//! "Asking to join", properties KN-1 to KN-14 (D740, D741, D742).
//!
//! - [`way_in`] says what a window offers for a room, or does next: open it,
//!   show its invitation, wait, try to join, or open the question that asks;
//! - [`knock_step`] says what asking leads to, from the account's membership
//!   at the moment the request would be sent: a refusal, the question first,
//!   or a [`KnockPermit`], which names the room, holds the reason, and which
//!   the call that sends the request takes by value;
//! - [`outcome`] says what a change of the account's own membership means for
//!   its request;
//! - [`listing`] says whether somebody's request is listed for an account, only
//!   where that account could do something about it, and whether it is told of
//!   it, only where it could also turn the request down;
//! - [`newest`] says which requests of a room are listed, and in which order;
//! - [`Watch`] says when the desktop is told that somebody asks: once a room
//!   until the user has looked, and never twice for one person it remembers;
//! - [`read_wait`] says how long to wait before a room's list is read again;
//! - [`shown_reason`] says what is drawn of a reason a stranger wrote.
//!
//! Rooms and people are the shell's interned keys, never Matrix identifiers.
use crate::membership::JoinRule;
use crate::moderation::{Needs, Own, Person, Power};
#[cfg(verus_only)]
use crate::moderation::{
    Act, Asked, lemma_mo5_the_authorization_rules, lemma_mo8_what_asks_first,
    lemma_mo9_a_refused_act_stays_refused, spec_act_refusal, spec_act_step,
};
use crate::room_list::Membership;
use vstd::prelude::*;
use vstd::slice::slice_to_vec;
#[cfg(verus_only)]
use vstd::std_specs::char::is_white_space;

verus! {

/// KN-2, KN-4, KN-11. The most characters of a reason, sent or shown (D740,
/// D742, proposed). A character is a Unicode code point.
pub const MOST_REASON_CHARS: usize = 500;

/// KN-13. The most requests of one room that are listed (D742, proposed).
pub const MOST_LISTED: usize = 500;

/// KN-8. The most people a [`Watch`] remembers (D742), but for a single list
/// that is longer.
pub const MOST_SEEN: usize = 2000;

/// KN-14. The least time between two reads of who asks to join one room, in
/// milliseconds (D742).
pub const READ_GAP_MS: u64 = 10_000;

/// KN-1. What a window offers for a room, or does next: by the account's
/// membership, and for a room it is not in, not invited to, has not asked to
/// join and is not banned from, by the join rule and whether a join was
/// refused as forbidden.
pub closed spec fn spec_way_in(
    rule: Option<JoinRule>,
    membership: Option<Membership>,
    join_refused: bool,
) -> WayIn {
    match membership {
        Some(Membership::Joined) => WayIn::Open,
        Some(Membership::Invited) => WayIn::Invitation,
        Some(Membership::Knocked) => WayIn::Waiting,
        Some(Membership::Banned) => WayIn::Barred,
        Some(Membership::Left) | None => match rule {
            Some(JoinRule::Knock) => WayIn::Ask,
            Some(JoinRule::KnockRestricted) => if join_refused {
                WayIn::Ask
            } else {
                WayIn::Join
            },
            _ => if join_refused {
                WayIn::Closed
            } else {
                WayIn::Join
            },
        },
    }
}

/// KN-1, KN-2, KN-3. Whether an account is outside a room and nothing stands
/// between them: it left, or was never there.
pub open spec fn spec_outside(membership: Option<Membership>) -> bool {
    membership is None || membership == Some(Membership::Left)
}

/// KN-4, KN-10. A text without the blanks at its ends. A blank is a character
/// of Unicode's `White_Space`, as `char::is_whitespace` has it.
pub closed spec fn spec_trimmed(text: Seq<char>) -> Seq<char>
    decreases text.len(),
{
    if text.len() == 0 {
        text
    } else if is_white_space(text[0]) {
        spec_trimmed(text.drop_first())
    } else if is_white_space(text.last()) {
        spec_trimmed(text.drop_last())
    } else {
        text
    }
}

/// KN-4. The reason that is sent of what was typed: `None` when nothing but
/// blanks was.
pub closed spec fn spec_reason(typed: Seq<char>) -> Option<Seq<char>> {
    let reason = spec_trimmed(typed);
    if reason.len() == 0 {
        None
    } else {
        Some(reason)
    }
}

/// KN-2. Why an account with this membership does not ask to join.
pub closed spec fn spec_no_need(membership: Option<Membership>) -> Option<Refusal> {
    match membership {
        Some(Membership::Joined) => Some(Refusal::AlreadyIn),
        Some(Membership::Invited) => Some(Refusal::Invited),
        Some(Membership::Knocked) => Some(Refusal::AlreadyAsked),
        Some(Membership::Banned) => Some(Refusal::Banned),
        Some(Membership::Left) | None => None,
    }
}

/// KN-2, KN-3, KN-4. What asking to join a room leads to: a refusal by the
/// membership, a refusal of a reason that is too long, the question while the
/// user has not agreed to it, and otherwise the request.
pub closed spec fn spec_knock_step(
    room: u64,
    membership: Option<Membership>,
    typed: Seq<char>,
    confirmed: bool,
) -> KnockStepModel {
    match spec_no_need(membership) {
        Some(refusal) => KnockStepModel::Refuse(refusal),
        None => if spec_trimmed(typed).len() > MOST_REASON_CHARS {
            KnockStepModel::Refuse(Refusal::ReasonTooLong)
        } else if !confirmed {
            KnockStepModel::Confirm
        } else {
            KnockStepModel::Send(KnockModel { room, reason: spec_reason(typed) })
        },
    }
}

/// KN-3. Whether these facts lead to this request: what holds of every
/// [`KnockPermit`] and the facts it was issued under.
pub closed spec fn spec_knock_allowed(facts: KnockFacts, knock: KnockModel) -> bool {
    spec_knock_step(knock.room, facts.membership, facts.typed, facts.confirmed)
        == KnockStepModel::Send(knock)
}

/// KN-2. Whether a typed reason is too long, said of the text itself: two
/// characters that are not blanks stand 500 places or more apart, so 501 at
/// the least go from the one to the other.
pub open spec fn spec_too_long(typed: Seq<char>) -> bool {
    exists|i: int, j: int|
        0 <= i && i + 500 <= j < typed.len() && !is_white_space(#[trigger] typed[i])
            && !is_white_space(#[trigger] typed[j])
}

/// KN-4. Whether a reason is what stands in the typed text from a place on,
/// with only blanks before it and after it.
pub open spec fn spec_stands_at(typed: Seq<char>, reason: Seq<char>, at: int) -> bool {
    &&& 0 <= at
    &&& at + reason.len() <= typed.len()
    &&& typed.subrange(at, at + reason.len()) == reason
    &&& forall|k: int| 0 <= k < at ==> is_white_space(#[trigger] typed[k])
    &&& forall|k: int|
        at + reason.len() <= k < typed.len() ==> is_white_space(#[trigger] typed[k])
}

/// KN-5. What a change of the account's own membership says of its request.
pub closed spec fn spec_outcome(
    before: Option<Membership>,
    now: Option<Membership>,
    by_self: Option<bool>,
) -> Option<Outcome> {
    if before != Some(Membership::Knocked) {
        None
    } else {
        match now {
            Some(Membership::Invited) => Some(Outcome::LetIn),
            Some(Membership::Joined) => Some(Outcome::Joined),
            Some(Membership::Left) => match by_self {
                Some(true) => Some(Outcome::Withdrawn),
                Some(false) => Some(Outcome::TurnedDown),
                None => Some(Outcome::Ended),
            },
            Some(Membership::Banned) => Some(Outcome::Banned),
            Some(Membership::Knocked) | None => None,
        }
    }
}

/// KN-6. Whether a request of a person is listed for an account, and whether
/// the account is told of it: neither where the user keeps the room read-only,
/// where the person is not asking to join, or where moderation refuses the
/// account all of letting them in, turning them down and banning them; both
/// where it does not refuse one of the last two; and listed only where the
/// account could do no more than let them in.
pub closed spec fn spec_listing(
    own: Own,
    needs: Needs,
    person: Person,
    read_only: bool,
) -> Listing {
    if read_only || person.membership != Some(Membership::Knocked) {
        Listing::Hidden
    } else if spec_act_refusal(Act::Remove, own, needs, person) is None || spec_act_refusal(
        Act::Ban,
        own,
        needs,
        person,
    ) is None {
        Listing::Told
    } else if spec_act_refusal(Act::Invite, own, needs, person) is None {
        Listing::Listed
    } else {
        Listing::Hidden
    }
}

/// KN-6. In numbers, whether an account could let somebody in who asks: it has
/// joined, they are somebody else, and its power reaches an invitation.
pub open spec fn spec_may_let_in(own: Own, needs: Needs, person: Person) -> bool {
    &&& own.joined && !person.own
    &&& own.power is Creator || own.power is Level && own.power->Level_0 >= needs.invite
}

/// KN-6. In numbers, whether an account could turn somebody down who asks, or
/// ban them: it has joined, they are somebody else and no creator, and it is a
/// creator itself, or has more power than they have and its power reaches a
/// removal or a ban.
pub open spec fn spec_may_turn_down(own: Own, needs: Needs, person: Person) -> bool {
    &&& own.joined && !person.own && person.power is Level
    &&& {
        ||| own.power is Creator
        ||| {
            &&& own.power is Level && own.power->Level_0 > person.power->Level_0
            &&& own.power->Level_0 >= needs.kick || own.power->Level_0 >= needs.ban
        }
    }
}

/// KN-13. How many of the first `upto` requests are listed before the one at a
/// position: those made later, and those made at the same time that stand
/// before it. The place of a request in the list is this number for all of
/// them, and it is listed when its place is below [`MOST_LISTED`].
pub closed spec fn spec_ahead(asked_at: Seq<u64>, at: int, upto: nat) -> nat
    decreases upto,
{
    if upto == 0 {
        0
    } else {
        let k = upto - 1;
        let ahead: nat = if k < at && asked_at[k] >= asked_at[at] || k > at && asked_at[k]
            > asked_at[at] {
            1
        } else {
            0
        };
        spec_ahead(asked_at, at, k as nat) + ahead
    }
}

/// KN-14. How many milliseconds to wait before a room's list is read again:
/// none where it was not read yet, what is left of the gap since it was, and
/// the whole gap where the clock says that it was read later than now.
pub closed spec fn spec_read_wait(last: Option<u64>, now: u64) -> int {
    match last {
        None => 0,
        Some(last) => if now < last {
            READ_GAP_MS as int
        } else if now - last < READ_GAP_MS {
            READ_GAP_MS - (now - last)
        } else {
            0
        },
    }
}

/// KN-7. Whether somebody asks who was not seen.
pub closed spec fn spec_somebody_new(seen: Seq<u64>, asking: Seq<u64>) -> bool {
    exists|k: int| 0 <= k < asking.len() && !seen.contains(#[trigger] asking[k])
}

/// KN-7. Whether a list of who asks brings a notification.
pub closed spec fn spec_tells(
    watch: WatchModel,
    asking: Seq<u64>,
    quiet: bool,
    start: bool,
) -> bool {
    watch.stage is Listening && !quiet && !start && spec_somebody_new(watch.seen, asking)
}

/// KN-8. Who was seen, and after them the people of a list who were not, each
/// once and in the list's order.
pub closed spec fn spec_added(seen: Seq<u64>, asking: Seq<u64>) -> Seq<u64>
    decreases asking.len(),
{
    if asking.len() == 0 {
        seen
    } else {
        let before = spec_added(seen, asking.drop_last());
        if before.contains(asking.last()) {
            before
        } else {
            before.push(asking.last())
        }
    }
}

/// KN-8. Who counts as seen once a list is taken as seen: the people of the
/// list besides those who did before, and where somebody new would make them
/// more than [`MOST_SEEN`], the list alone.
pub closed spec fn spec_remembered(seen: Seq<u64>, asking: Seq<u64>) -> Seq<u64> {
    let all = spec_added(seen, asking);
    if spec_somebody_new(seen, asking) && all.len() > MOST_SEEN {
        asking
    } else {
        all
    }
}

/// KN-7, KN-8, KN-9. The watch after a list of who asks. Between being told and
/// the next look only what a start found is taken as seen; otherwise every list
/// is, the one that brings the notification too. Only the notification changes
/// where the watch stands.
pub closed spec fn spec_heard(
    watch: WatchModel,
    asking: Seq<u64>,
    quiet: bool,
    start: bool,
) -> WatchModel {
    WatchModel {
        stage: if spec_tells(watch, asking, quiet, start) {
            Stage::Told
        } else {
            watch.stage
        },
        seen: if watch.stage is Told && !start {
            watch.seen
        } else {
            spec_remembered(watch.seen, asking)
        },
    }
}

/// KN-9. The watch after the user looked at the requests: what they saw is
/// taken as seen, and the next new person is told of again.
pub closed spec fn spec_looked(watch: WatchModel, asking: Seq<u64>) -> WatchModel {
    WatchModel { stage: Stage::Listening, seen: spec_remembered(watch.seen, asking) }
}

/// KN-8. What taking a list as seen does, said of who was seen before and
/// after it, apart from the functions above: everybody on the list is seen, and
/// nobody else who was not; those seen before stay, in their places, unless
/// they and the list come to more than 2000, and then the list alone is left;
/// more than 2000 are remembered only where nothing changed or the list alone
/// is longer; and a list with nobody new changes nothing.
pub open spec fn spec_takes_in(before: Seq<u64>, asking: Seq<u64>, after: Seq<u64>) -> bool {
    &&& forall|k: int| 0 <= k < asking.len() ==> after.contains(#[trigger] asking[k])
    &&& forall|k: int|
        0 <= k < after.len() ==> before.contains(#[trigger] after[k]) || asking.contains(after[k])
    &&& before.is_prefix_of(after) || after == asking && before.len() + asking.len() > 2000
    &&& after.len() <= 2000 || after == before || after == asking
    &&& (forall|k: int| 0 <= k < asking.len() ==> before.contains(#[trigger] asking[k])) ==> after
        == before
}

/// KN-10. Whether a character changes the direction or the order the text
/// around it is drawn in: Unicode's `Bidi_Control`.
pub closed spec fn spec_reorders(c: char) -> bool {
    ||| c as u32 == 0x061C
    ||| c as u32 == 0x200E
    ||| c as u32 == 0x200F
    ||| 0x202A <= c as u32 <= 0x202E
    ||| 0x2066 <= c as u32 <= 0x2069
}

/// KN-10. Whether a character breaks a line or is a control character: U+0000
/// to U+001F, U+007F to U+009F, and the line and paragraph separators U+2028
/// and U+2029.
pub closed spec fn spec_breaks(c: char) -> bool {
    ||| c as u32 <= 0x1F
    ||| 0x7F <= c as u32 <= 0x9F
    ||| c as u32 == 0x2028
    ||| c as u32 == 0x2029
}

/// KN-10. A text made fit for one line, character by character and in order:
/// what reorders text is left out, what breaks a line becomes a space, and
/// every other character stays.
pub closed spec fn spec_one_line(text: Seq<char>) -> Seq<char>
    decreases text.len(),
{
    if text.len() == 0 {
        text
    } else {
        let before = spec_one_line(text.drop_last());
        let c = text.last();
        if spec_reorders(c) {
            before
        } else if spec_breaks(c) {
            before.push(' ')
        } else {
            before.push(c)
        }
    }
}

/// KN-10, KN-11. What is drawn of a reason: made fit for one line, without
/// the blanks at its ends, and of more than 500 characters the first 500,
/// again without the blanks they end in. `None` when nothing is left.
pub closed spec fn spec_shown(text: Seq<char>) -> Option<ShownModel> {
    let whole = spec_trimmed(spec_one_line(text));
    if whole.len() == 0 {
        None
    } else if whole.len() <= MOST_REASON_CHARS {
        Some(ShownModel { text: whole, cut: false })
    } else {
        Some(
            ShownModel {
                text: spec_trimmed(whole.subrange(0, MOST_REASON_CHARS as int)),
                cut: true,
            },
        )
    }
}

/// KN-10, KN-11. Whether a text is fit to be drawn as it stands but for its
/// length: it begins and ends with something, and holds no control character,
/// no line or paragraph separator and none of the characters that reorder
/// text. Said by their numbers, apart from the functions above.
pub open spec fn spec_plain_line(text: Seq<char>) -> bool {
    &&& text.len() > 0
    &&& !is_white_space(text[0])
    &&& !is_white_space(text[text.len() - 1])
    &&& forall|k: int|
        0 <= k < text.len() ==> {
            let code = #[trigger] text[k] as u32;
            &&& code >= 0x20
            &&& !(0x7F <= code <= 0x9F)
            &&& code != 0x061C
            &&& code != 0x200E
            &&& code != 0x200F
            &&& !(0x2028 <= code <= 0x202E)
            &&& !(0x2066 <= code <= 0x2069)
        }
}

/// What a window offers for a room, or does next.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WayIn {
    /// Open the room: the account has joined it.
    Open,
    /// Show the invitation the account has.
    Invitation,
    /// Say that the account's request to join is waiting.
    Waiting,
    /// Say that the account is banned from the room.
    Barred,
    /// Open the question that asks to join.
    Ask,
    /// Join the room, or try to.
    Join,
    /// Say that there is no way in without an invitation: a join was refused
    /// as forbidden, and the room is not known to take requests.
    Closed,
}

/// Why an account does not ask to join a room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The account has joined the room.
    AlreadyIn,
    /// The account is invited, so there is an invitation to accept.
    Invited,
    /// The account's request is waiting already.
    AlreadyAsked,
    /// The account is banned from the room.
    Banned,
    /// The reason has more than [`MOST_REASON_CHARS`] characters.
    ReasonTooLong,
}

/// What a [`KnockPermit`] names.
pub ghost struct KnockModel {
    /// The room that is asked.
    pub room: u64,
    /// The reason that is sent, if any.
    pub reason: Option<Seq<char>>,
}

/// The facts [`knock_step`] was given, besides the room, when it issued a
/// [`KnockPermit`].
pub ghost struct KnockFacts {
    /// The account's membership of the room.
    pub membership: Option<Membership>,
    /// The reason as it was typed.
    pub typed: Seq<char>,
    /// Whether the user had agreed to the question, or named the room in the
    /// command.
    pub confirmed: bool,
}

/// The permission to ask to join one room, with one reason or none. Its fields
/// are private and it cannot be copied: the only way to one is [`knock_step`],
/// and the call that sends the request takes it by value, so one answer asks
/// one room once (KN-3).
pub struct KnockPermit {
    /// The room that is asked.
    room: u64,
    /// The reason that is sent.
    reason: Option<String>,
    /// The facts the permit was issued under. It is ghost state, erased from
    /// the built code; the underscore tells rustc the field is unread there
    /// on purpose.
    _issued: Ghost<KnockFacts>,
}

impl View for KnockPermit {
    type V = KnockModel;

    closed spec fn view(&self) -> KnockModel {
        KnockModel {
            room: self.room,
            reason: match self.reason {
                Some(reason) => Some(reason@),
                None => None,
            },
        }
    }
}

impl KnockPermit {
    /// The facts this permit was issued under.
    pub closed spec fn issued_under(self) -> KnockFacts {
        self._issued@
    }

    /// KN-3. The facts the permit was issued under lead to the request it
    /// names.
    #[verifier::type_invariant]
    spec fn issued_for_this_request(self) -> bool {
        spec_knock_allowed(self._issued@, self@)
    }

    /// The room that is asked. The call that takes the permit checks that it
    /// asks this room.
    ///
    /// KN-3: the permit satisfies its invariant.
    pub fn room(&self) -> (room: u64)
        ensures
            room == self@.room,
            spec_knock_allowed(self.issued_under(), self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.room
    }

    /// The reason that is sent, `None` for a request without one. The call
    /// that takes the permit sends this and nothing else as the reason.
    ///
    /// KN-3, KN-4: the permit satisfies its invariant.
    pub fn reason(&self) -> (reason: Option<&str>)
        ensures
            match reason {
                Some(reason) => self@.reason == Some(reason@),
                None => self@.reason is None,
            },
            spec_knock_allowed(self.issued_under(), self@),
    {
        proof {
            use_type_invariant(self);
        }
        match &self.reason {
            Some(reason) => Some(reason.as_str()),
            None => None,
        }
    }
}

/// What asking to join leads to. It is not `Copy` and not `Clone`, since it
/// may carry a permit.
pub enum KnockStep {
    /// Nothing is sent, and the user is told why.
    Refuse(Refusal),
    /// Nothing is sent yet: the user is asked first, and the same ask comes
    /// again, confirmed, when they agree.
    Confirm,
    /// Ask to join the room the permit names, with its reason.
    Send(KnockPermit),
}

/// What asking to join leads to, as the specification reads it: a
/// [`KnockStep`] with what its permit names in the permit's place.
pub ghost enum KnockStepModel {
    /// [`KnockStep::Refuse`].
    Refuse(Refusal),
    /// [`KnockStep::Confirm`].
    Confirm,
    /// [`KnockStep::Send`].
    Send(KnockModel),
}

impl View for KnockStep {
    type V = KnockStepModel;

    closed spec fn view(&self) -> KnockStepModel {
        match self {
            KnockStep::Refuse(refusal) => KnockStepModel::Refuse(*refusal),
            KnockStep::Confirm => KnockStepModel::Confirm,
            KnockStep::Send(permit) => KnockStepModel::Send(permit@),
        }
    }
}

/// What became of the account's request to join.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Somebody let the account in: it has an invitation now.
    LetIn,
    /// The account is in the room.
    Joined,
    /// Somebody turned the request down.
    TurnedDown,
    /// The account was banned.
    Banned,
    /// The account withdrew the request itself, here or on another device.
    Withdrawn,
    /// The request is over, and who ended it is not known: it was turned down
    /// or withdrawn.
    Ended,
}

/// Whether somebody's request to join is listed for an account, and whether the
/// account is told of it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Listing {
    /// Neither listed nor counted, and nobody is told.
    Hidden,
    /// Listed and counted, without a notification: the account could only let
    /// the person in.
    Listed,
    /// Listed and counted, and the desktop may be told: the account could also
    /// turn the person down or ban them.
    Told,
}

/// Where a [`Watch`] stands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Nothing was told since the user last looked: the next new person is.
    Listening,
    /// The user was told, and has not looked since.
    Told,
}

/// A [`Watch`] as the specification reads it.
pub ghost struct WatchModel {
    /// Where it stands.
    pub stage: Stage,
    /// The people who count as seen, in the order they came in.
    pub seen: Seq<u64>,
}

/// Decides when the desktop is told that somebody asks to join a room; one for
/// each profile and room, for as long as kyubi runs. Every value of its fields
/// is a state it may be in, so it carries no type invariant.
pub struct Watch {
    /// Where it stands.
    stage: Stage,
    /// The people who count as seen.
    seen: Vec<u64>,
}

impl View for Watch {
    type V = WatchModel;

    closed spec fn view(&self) -> WatchModel {
        WatchModel { stage: self.stage, seen: self.seen@ }
    }
}

/// What is drawn of a reason a stranger wrote.
pub struct ShownReason {
    /// The text, for one line: 1 to [`MOST_REASON_CHARS`] characters.
    pub text: String,
    /// Whether the reason goes on after it.
    pub cut: bool,
}

/// A [`ShownReason`] as the specification reads it.
pub ghost struct ShownModel {
    /// The text.
    pub text: Seq<char>,
    /// Whether the reason goes on after it.
    pub cut: bool,
}

impl View for ShownReason {
    type V = ShownModel;

    open spec fn view(&self) -> ShownModel {
        ShownModel { text: self.text@, cut: self.cut }
    }
}

/// Decides what a window offers for a room, or does next. `rule` is the room's
/// join rule as far as it is known, `None` when it is not; `membership` is the
/// account's, `None` when its client has no such room; `join_refused` is
/// whether the homeserver refused a join of this room as forbidden since the
/// user asked for it.
///
/// - KN-1: by the membership first, whatever the rule. An account outside the
///   room asks where the rule is `knock`, and where it is `knock_restricted`
///   and a join was refused; it finds no way in where a join was refused and
///   the rule is any other or unknown; and otherwise it joins.
/// - KN-12: the function has no precondition and never panics.
pub fn way_in(
    rule: Option<JoinRule>,
    membership: Option<Membership>,
    join_refused: bool,
) -> (way: WayIn)
    ensures
        way == spec_way_in(rule, membership, join_refused),
        // KN-1.
        way is Open <==> membership == Some(Membership::Joined),
        way is Invitation <==> membership == Some(Membership::Invited),
        way is Waiting <==> membership == Some(Membership::Knocked),
        way is Barred <==> membership == Some(Membership::Banned),
        way is Ask <==> spec_outside(membership) && (rule == Some(JoinRule::Knock) || rule == Some(
            JoinRule::KnockRestricted,
        ) && join_refused),
        way is Join <==> spec_outside(membership) && !join_refused && rule != Some(JoinRule::Knock),
        way is Closed <==> spec_outside(membership) && join_refused && rule != Some(JoinRule::Knock)
            && rule != Some(JoinRule::KnockRestricted),
{
    match membership {
        Some(Membership::Joined) => WayIn::Open,
        Some(Membership::Invited) => WayIn::Invitation,
        Some(Membership::Knocked) => WayIn::Waiting,
        Some(Membership::Banned) => WayIn::Barred,
        Some(Membership::Left) | None => match (rule, join_refused) {
            (Some(JoinRule::Knock), _) | (Some(JoinRule::KnockRestricted), true) => WayIn::Ask,
            (_, false) => WayIn::Join,
            (_, true) => WayIn::Closed,
        },
    }
}

/// Decides what asking to join a room leads to. `room` is the room as the
/// shell's interned key; `membership` is the account's as its client has it
/// now, `None` when the client has no such room; `reason` is what the user
/// typed; `confirmed` is whether they agreed to the question about this room
/// with this reason, or named this one room in the command.
///
/// - KN-2: refused, with the reason why, exactly for an account that is in the
///   room, invited to it, waiting already or banned from it, and otherwise for
///   a reason of more than 500 characters without the blanks at its ends. A
///   reason is never cut.
/// - KN-3: what is not refused is asked about first, and sent once confirmed.
///   The permit names this room and was issued under these facts.
/// - KN-4: the permit holds the reason without the blanks at its ends, and
///   none where nothing is left.
/// - KN-12: the function has no precondition and never panics.
pub fn knock_step(
    room: u64,
    membership: Option<Membership>,
    reason: &str,
    confirmed: bool,
) -> (answer: KnockStep)
    ensures
        answer@ == spec_knock_step(room, membership, reason@, confirmed),
        // KN-2.
        answer == KnockStep::Refuse(Refusal::AlreadyIn) <==> membership == Some(Membership::Joined),
        answer == KnockStep::Refuse(Refusal::Invited) <==> membership == Some(Membership::Invited),
        answer == KnockStep::Refuse(Refusal::AlreadyAsked) <==> membership == Some(
            Membership::Knocked,
        ),
        answer == KnockStep::Refuse(Refusal::Banned) <==> membership == Some(Membership::Banned),
        answer == KnockStep::Refuse(Refusal::ReasonTooLong) <==> spec_outside(membership)
            && spec_too_long(reason@),
        // KN-3.
        answer is Confirm <==> spec_outside(membership) && !spec_too_long(reason@) && !confirmed,
        answer is Send <==> spec_outside(membership) && !spec_too_long(reason@) && confirmed,
        answer matches KnockStep::Send(permit) ==> permit@.room == room && permit.issued_under()
            == (KnockFacts { membership, typed: reason@, confirmed }),
        // KN-4.
        answer matches KnockStep::Send(permit) ==> match permit@.reason {
            None => forall|k: int| 0 <= k < reason@.len() ==> is_white_space(#[trigger] reason@[k]),
            Some(sent) => {
                &&& 1 <= sent.len() <= 500
                &&& !is_white_space(sent[0])
                &&& !is_white_space(sent[sent.len() - 1])
                &&& exists|at: int| #[trigger] spec_stands_at(reason@, sent, at)
            },
        },
{
    let refusal = match membership {
        Some(Membership::Joined) => Some(Refusal::AlreadyIn),
        Some(Membership::Invited) => Some(Refusal::Invited),
        Some(Membership::Knocked) => Some(Refusal::AlreadyAsked),
        Some(Membership::Banned) => Some(Refusal::Banned),
        Some(Membership::Left) | None => None,
    };
    if let Some(refusal) = refusal {
        return KnockStep::Refuse(refusal);
    }
    let typed = characters(reason);
    let (from, to) = without_blanks(&typed, 0, typed.len());
    proof {
        assert(typed@.subrange(0, typed@.len() as int) =~= reason@);
        let at = lemma_trimmed(reason@);
    }
    if to - from > MOST_REASON_CHARS {
        return KnockStep::Refuse(Refusal::ReasonTooLong);
    }
    if !confirmed {
        return KnockStep::Confirm;
    }
    let reason_sent = if from < to {
        Some(text_of(&typed, from, to))
    } else {
        None
    };
    KnockStep::Send(
        KnockPermit {
            room,
            reason: reason_sent,
            _issued: Ghost(KnockFacts { membership, typed: reason@, confirmed }),
        },
    )
}

/// Says what a change of the account's own membership of a room means for its
/// request to join. `before` and `now` are the memberships its client had and
/// has, `None` where the client has no such room; `by_self` is whether the
/// account itself is the sender of the event that made the change, on whatever
/// device, and `None` where that event could not be read.
///
/// - KN-5: only a change away from a request says anything. An invitation says
///   the account was let in; being in the room, that it is; being out of it,
///   that it withdrew when it did so itself, that it was turned down when
///   somebody else did it, and only that the request ended when that is not
///   known; and a ban, that it was banned. A room the client no longer has says
///   nothing. Who made the change matters to no other change.
/// - KN-12: the function has no precondition and never panics.
pub fn outcome(
    before: Option<Membership>,
    now: Option<Membership>,
    by_self: Option<bool>,
) -> (said: Option<Outcome>)
    ensures
        said == spec_outcome(before, now, by_self),
        // KN-5.
        said == Some(Outcome::LetIn) <==> before == Some(Membership::Knocked) && now == Some(
            Membership::Invited,
        ),
        said == Some(Outcome::Joined) <==> before == Some(Membership::Knocked) && now == Some(
            Membership::Joined,
        ),
        said == Some(Outcome::TurnedDown) <==> before == Some(Membership::Knocked) && now == Some(
            Membership::Left,
        ) && by_self == Some(false),
        said == Some(Outcome::Withdrawn) <==> before == Some(Membership::Knocked) && now == Some(
            Membership::Left,
        ) && by_self == Some(true),
        said == Some(Outcome::Ended) <==> before == Some(Membership::Knocked) && now == Some(
            Membership::Left,
        ) && by_self is None,
        said == Some(Outcome::Banned) <==> before == Some(Membership::Knocked) && now == Some(
            Membership::Banned,
        ),
        said is None <==> before != Some(Membership::Knocked) || now is None || now == Some(
            Membership::Knocked,
        ),
{
    if !matches!(before, Some(Membership::Knocked)) {
        return None;
    }
    match now {
        Some(Membership::Invited) => Some(Outcome::LetIn),
        Some(Membership::Joined) => Some(Outcome::Joined),
        Some(Membership::Left) => Some(
            match by_self {
                Some(true) => Outcome::Withdrawn,
                Some(false) => Outcome::TurnedDown,
                None => Outcome::Ended,
            },
        ),
        Some(Membership::Banned) => Some(Outcome::Banned),
        Some(Membership::Knocked) | None => None,
    }
}

/// Decides whether a person's request to join a room is listed for an account,
/// in the inbox, in the members view and in the count, and whether the desktop
/// may be told of it. `own`, `needs` and `person` are what [`act_step`] is
/// given for the same account, room and person; `read_only` is whether the user
/// keeps the room read-only for the account (D350).
///
/// - KN-6: hidden where the room is read-only, the person is not asking to
///   join, or moderation refuses the account all of inviting, removing and
///   banning them; told where it does not refuse one of removing and banning
///   them; and listed otherwise. In numbers: the account has joined and the
///   person is not the account; an invitation takes a power that reaches it;
///   and a removal or a ban takes a power that reaches it and is above the
///   person's, who is no creator.
/// - KN-12: the function has no precondition and never panics.
///
/// [`act_step`]: crate::moderation::act_step
pub fn listing(own: Own, needs: Needs, person: Person, read_only: bool) -> (listing: Listing)
    ensures
        listing == spec_listing(own, needs, person, read_only),
        // KN-6.
        listing is Told <==> !read_only && person.membership == Some(Membership::Knocked)
            && spec_may_turn_down(own, needs, person),
        listing is Listed <==> !read_only && person.membership == Some(Membership::Knocked)
            && spec_may_let_in(own, needs, person) && !spec_may_turn_down(own, needs, person),
        listing is Hidden <==> read_only || person.membership != Some(Membership::Knocked) || !(
        spec_may_let_in(own, needs, person) || spec_may_turn_down(own, needs, person)),
{
    proof {
        lemma_listing_in_numbers(own, needs, person, read_only);
    }
    if read_only || !matches!(person.membership, Some(Membership::Knocked)) || !own.joined
        || person.own {
        return Listing::Hidden;
    }
    let turns_down = match (own.power, person.power) {
        (_, Power::Creator) => false,
        (Power::Creator, Power::Level(_)) => true,
        (Power::Level(mine), Power::Level(theirs)) => mine > theirs && (mine >= needs.kick || mine
            >= needs.ban),
    };
    let lets_in = match own.power {
        Power::Creator => true,
        Power::Level(mine) => mine >= needs.invite,
    };
    if turns_down {
        Listing::Told
    } else if lets_in {
        Listing::Listed
    } else {
        Listing::Hidden
    }
}

/// Decides which requests of a room are listed, and in which order: the
/// positions in `asked_at`, which holds the time of each request as the shell
/// has it, held back to the present.
///
/// - KN-13: the newest first, of two made at the same time the one at the lower
///   position first, at most [`MOST_LISTED`]; each listed once, and nothing
///   left out goes before anything listed.
/// - KN-12: the function has no precondition and never panics.
pub fn newest(asked_at: &[u64]) -> (listed: Vec<usize>)
    ensures
        listed@.len() == if asked_at@.len() <= MOST_LISTED {
            asked_at@.len()
        } else {
            MOST_LISTED as nat
        },
        forall|i: int|
            0 <= i < listed@.len() ==> (#[trigger] listed@[i]) < asked_at@.len() && spec_ahead(
                asked_at@,
                listed@[i] as int,
                asked_at@.len(),
            ) == i,
        // KN-13, by the times themselves.
        listed@.len() <= 500,
        listed@.len() < 500 ==> listed@.len() == asked_at@.len(),
        forall|i: int, j: int|
            0 <= i < j < listed@.len() ==> {
                let one = #[trigger] listed@[i];
                let other = #[trigger] listed@[j];
                asked_at@[one as int] > asked_at@[other as int] || asked_at@[one as int]
                    == asked_at@[other as int] && one < other
            },
        forall|i: int, out: usize|
            0 <= i < listed@.len() && out < asked_at@.len() && !#[trigger] listed@.contains(out)
                ==> {
                let one = #[trigger] listed@[i];
                asked_at@[one as int] > asked_at@[out as int] || asked_at@[one as int]
                    == asked_at@[out as int] && one < out
            },
{
    let mut listed: Vec<usize> = Vec::new();
    let mut next = 0;
    while next < asked_at.len()
        invariant
            next <= asked_at@.len(),
            spec_first_listed(asked_at@, next as nat, listed@),
        decreases asked_at@.len() - next,
    {
        insert_newest(asked_at, &mut listed, next);
        next += 1;
    }
    proof {
        lemma_first_listed(asked_at@, listed@);
    }
    listed
}

/// Decides how many milliseconds to wait before the list of who asks to join a
/// room is read again. `last` is when it was read last, `None` when it was not;
/// `now` is the present, by the same clock.
///
/// - KN-14: no wait where it was not read yet; otherwise what is left of
///   [`READ_GAP_MS`] since then, and nothing once that is over; and the whole
///   of it where `last` is after `now`. Never more.
/// - KN-12: the function has no precondition and never panics.
pub fn read_wait(last: Option<u64>, now: u64) -> (wait: u64)
    ensures
        wait as int == spec_read_wait(last, now),
        // KN-14.
        wait <= 10_000,
        last is None ==> wait == 0,
        last matches Some(last) ==> now < last ==> wait == 10_000,
        last matches Some(last) ==> now >= last ==> (wait == 0 <==> now >= last + 10_000),
        last matches Some(last) ==> now >= last && wait > 0 ==> now + wait == last + 10_000,
{
    match last {
        None => 0,
        Some(last) => if now < last {
            READ_GAP_MS
        } else {
            READ_GAP_MS.saturating_sub(now - last)
        },
    }
}

impl Watch {
    /// A watch that has heard nothing yet. It listens at once: what a start
    /// finds is handed to [`Self::heard`] as that.
    ///
    /// KN-9.
    #[expect(
        clippy::new_without_default,
        reason = "the shell makes one for each profile and room, and asks for it by name"
    )]
    pub fn new() -> (watch: Watch)
        ensures
            watch@.stage is Listening,
            watch@.seen.len() == 0,
    {
        Watch { stage: Stage::Listening, seen: Vec::new() }
    }

    /// Takes the list of who asks to join now, and says whether to notify.
    /// `quiet` is whether a mute, quiet hours, "do not disturb" or
    /// notifications that are off drop the notification at this moment; `start`
    /// is whether this is what a start found.
    ///
    /// - KN-7: notifies exactly when it is neither quiet nor what a start
    ///   found, nothing was told since the user last looked, and somebody asks
    ///   who was not seen.
    /// - KN-8: the list is taken as seen: its people are added to who was seen,
    ///   and where that would make more than [`MOST_SEEN`], the list takes
    ///   their place. Only a list that comes between being told and the next
    ///   look is not, unless a start found it.
    /// - KN-9: what a start found neither begins nor ends the wait for a look.
    /// - KN-12: the function has no precondition and never panics.
    pub fn heard(&mut self, asking: &[u64], quiet: bool, start: bool) -> (notify: bool)
        ensures
            notify == spec_tells(old(self)@, asking@, quiet, start),
            final(self)@ == spec_heard(old(self)@, asking@, quiet, start),
            // KN-7.
            notify <==> old(self)@.stage == Stage::Listening && !quiet && !start && exists|k: int|
                0 <= k < asking@.len() && !old(self)@.seen.contains(#[trigger] asking@[k]),
            final(self)@.stage is Told <==> notify || old(self)@.stage is Told,
            // KN-8.
            old(self)@.stage is Told && !start ==> final(self)@.seen == old(self)@.seen,
            old(self)@.stage is Listening || start ==> spec_takes_in(
                old(self)@.seen,
                asking@,
                final(self)@.seen,
            ),
            // KN-9.
            start ==> !notify && final(self)@.stage == old(self)@.stage,
    {
        let told = matches!(self.stage, Stage::Told);
        if told && !start {
            return false;
        }
        proof {
            lemma_takes_in(self.seen@, asking@);
        }
        let somebody_new = remember(&mut self.seen, asking);
        let notify = somebody_new && !told && !quiet && !start;
        if notify {
            self.stage = Stage::Told;
        }
        notify
    }

    /// Takes that the user looked at the room's requests, with the list they
    /// saw.
    ///
    /// - KN-8, KN-9: the people on the list are taken as seen, besides those
    ///   who were seen before, and the next new person is told of again.
    /// - KN-12: the function has no precondition and never panics.
    pub fn looked(&mut self, asking: &[u64])
        ensures
            final(self)@ == spec_looked(old(self)@, asking@),
            // KN-9.
            final(self)@.stage is Listening,
            // KN-8.
            spec_takes_in(old(self)@.seen, asking@, final(self)@.seen),
    {
        proof {
            lemma_takes_in(self.seen@, asking@);
        }
        remember(&mut self.seen, asking);
        self.stage = Stage::Listening;
    }
}

/// Decides what is drawn of a reason a stranger wrote, `None` when there is
/// nothing to draw.
///
/// - KN-10: a character that reorders text (Unicode's `Bidi_Control`) is left
///   out; a control character and a line or paragraph separator becomes a
///   space; every other character stays, in order; and the blanks at the ends
///   are dropped. Nothing is drawn exactly when the reason holds nothing else.
/// - KN-11: of more than 500 characters left the first 500 are drawn, without
///   the blanks they may end in, and the answer says that it was cut.
/// - KN-12: the function has no precondition and never panics.
pub fn shown_reason(text: &str) -> (shown: Option<ShownReason>)
    ensures
        match shown {
            Some(shown) => spec_shown(text@) == Some(shown@),
            None => spec_shown(text@) is None,
        },
        // KN-10. Nothing to draw, by the characters themselves.
        shown is None <==> forall|k: int|
            0 <= k < text@.len() ==> {
                let code = #[trigger] text@[k] as u32;
                ||| is_white_space(text@[k])
                ||| code <= 0x1F
                ||| 0x7F <= code <= 0x9F
                ||| code == 0x061C
                ||| code == 0x200E
                ||| code == 0x200F
                ||| 0x202A <= code <= 0x202E
                ||| 0x2066 <= code <= 0x2069
            },
        // What is drawn is fit for one line and within the limit.
        shown matches Some(shown) ==> spec_plain_line(shown.text@) && shown.text@.len() <= 500,
        // KN-11. A reason that is fit for one line is drawn as it is up to 500
        // characters; of a longer one its beginning, up to the last character
        // of the first 500 that is no blank.
        shown matches Some(shown) ==> (shown.cut ==> text@.len() > 500),
        spec_plain_line(text@) && text@.len() <= 500 ==> (shown matches Some(shown) && shown.text@
            == text@ && !shown.cut),
        spec_plain_line(text@) && text@.len() > 500 ==> (shown matches Some(shown) && shown.cut
            && shown.text@.is_prefix_of(text@) && forall|k: int|
            shown.text@.len() <= k < 500 ==> is_white_space(#[trigger] text@[k])),
{
    let line = one_line(text);
    let (from, to) = without_blanks(&line, 0, line.len());
    let ghost cleaned = spec_one_line(text@);
    let ghost whole = spec_trimmed(cleaned);
    proof {
        assert(line@.subrange(0, line@.len() as int) =~= cleaned);
        lemma_nothing_to_draw(text@);
        lemma_whole_is_plain(text@);
        if spec_plain_line(text@) {
            lemma_a_plain_line_stays(text@);
        }
    }
    if from == to {
        return None;
    }
    if to - from <= MOST_REASON_CHARS {
        return Some(ShownReason { text: text_of(&line, from, to), cut: false });
    }
    let (_, end) = without_blanks(&line, from, from + MOST_REASON_CHARS);
    proof {
        let first = whole.subrange(0, MOST_REASON_CHARS as int);
        assert(line@.subrange(from as int, from + MOST_REASON_CHARS) =~= first);
        lemma_the_first_of_a_line(whole);
    }
    Some(ShownReason { text: text_of(&line, from, end), cut: true })
}

/// The characters of a text.
fn characters(text: &str) -> (chars: Vec<char>)
    ensures
        chars@ == text@,
{
    let mut chars: Vec<char> = Vec::new();
    for c in it: text.chars()
        invariant
            it.seq() == text@,
            chars@ == text@.subrange(0, it.index()),
    {
        chars.push(c);
    }
    chars
}

/// The characters of a stretch as a text.
fn text_of(chars: &[char], from: usize, to: usize) -> (text: String)
    requires
        from <= to <= chars@.len(),
    ensures
        text@ == chars@.subrange(from as int, to as int),
{
    let mut text = String::new();
    let mut at = from;
    while at < to
        invariant
            from <= at <= to <= chars@.len(),
            text@ == chars@.subrange(from as int, at as int),
        decreases to - at,
    {
        text.push(chars[at]);
        at += 1;
    }
    text
}

/// KN-4, KN-10. Where a stretch of a text begins and ends without the blanks at
/// its ends, as `spec_trimmed`.
fn without_blanks(chars: &[char], start: usize, end: usize) -> (stretch: (usize, usize))
    requires
        start <= end <= chars@.len(),
    ensures
        start <= stretch.0 <= stretch.1 <= end,
        chars@.subrange(stretch.0 as int, stretch.1 as int) == spec_trimmed(
            chars@.subrange(start as int, end as int),
        ),
        start < end && !is_white_space(chars@[start as int]) ==> stretch.0 == start,
{
    let ghost all = chars@.subrange(start as int, end as int);
    let mut from = start;
    while from < end && chars[from].is_whitespace()
        invariant
            start <= from <= end <= chars@.len(),
            forall|k: int| start <= k < from ==> is_white_space(#[trigger] chars@[k]),
        decreases end - from,
    {
        from += 1;
    }
    let mut to = end;
    while from < to && chars[to - 1].is_whitespace()
        invariant
            start <= from <= to <= end <= chars@.len(),
            forall|k: int| to <= k < end ==> is_white_space(#[trigger] chars@[k]),
        decreases to - from,
    {
        to -= 1;
    }
    proof {
        let kept = chars@.subrange(from as int, to as int);
        assert(all.subrange(from - start, from - start + kept.len()) =~= kept);
        lemma_trimmed_is(all, kept, from - start);
    }
    (from, to)
}

/// KN-10. A text made fit for one line, as `spec_one_line`.
fn one_line(text: &str) -> (line: Vec<char>)
    ensures
        line@ == spec_one_line(text@),
{
    let mut line: Vec<char> = Vec::new();
    for c in it: text.chars()
        invariant
            it.seq() == text@,
            line@ == spec_one_line(text@.subrange(0, it.index())),
    {
        proof {
            let next = text@.subrange(0, it.index() + 1);
            assert(next.drop_last() =~= text@.subrange(0, it.index()));
        }
        let code = c as u32;
        let reorders = matches!(
            code,
            0x061C | 0x200E | 0x200F | 0x202A..=0x202E | 0x2066..=0x2069
        );
        let breaks = matches!(code, 0..=0x1F | 0x7F..=0x9F | 0x2028 | 0x2029);
        if !reorders {
            line.push(
                if breaks {
                    ' '
                } else {
                    c
                },
            );
        }
    }
    proof {
        assert(text@.subrange(0, text@.len() as int) =~= text@);
    }
    line
}

/// Whether somebody is on a list.
fn holds(list: &[u64], person: u64) -> (held: bool)
    ensures
        held == list@.contains(person),
{
    let mut at = 0;
    while at < list.len()
        invariant
            at <= list@.len(),
            forall|k: int| 0 <= k < at ==> #[trigger] list@[k] != person,
        decreases list@.len() - at,
    {
        if list[at] == person {
            return true;
        }
        at += 1;
    }
    false
}

/// KN-8. Takes a list as seen, as `spec_remembered`, and says whether somebody
/// is on it who was not seen.
fn remember(seen: &mut Vec<u64>, asking: &[u64]) -> (somebody_new: bool)
    ensures
        final(seen)@ == spec_remembered(old(seen)@, asking@),
        somebody_new == spec_somebody_new(old(seen)@, asking@),
{
    let before = seen.len();
    let mut next = 0;
    while next < asking.len()
        invariant
            next <= asking@.len(),
            seen@ == spec_added(old(seen)@, asking@.take(next as int)),
        decreases asking@.len() - next,
    {
        let person = asking[next];
        proof {
            lemma_added_push(old(seen)@, asking@.take(next as int), person);
            assert(asking@.take(next as int).push(person) =~= asking@.take(next + 1));
        }
        if !holds(seen, person) {
            seen.push(person);
        }
        next += 1;
    }
    proof {
        assert(asking@.take(asking@.len() as int) =~= asking@);
        lemma_added(old(seen)@, asking@);
    }
    let somebody_new = seen.len() > before;
    if somebody_new && seen.len() > MOST_SEEN {
        *seen = slice_to_vec(asking);
    }
    somebody_new
}

/// KN-13. Puts the request at `next` in its place among the listed ones of
/// those before it, and drops the last of more than [`MOST_LISTED`].
fn insert_newest(asked_at: &[u64], listed: &mut Vec<usize>, next: usize)
    requires
        next < asked_at@.len(),
        spec_first_listed(asked_at@, next as nat, old(listed)@),
    ensures
        spec_first_listed(asked_at@, next as nat + 1, final(listed)@),
{
    let ghost before = listed@;
    let time = asked_at[next];
    let mut place = listed.len();
    while place > 0 && asked_at[listed[place - 1]] < time
        invariant
            next < asked_at@.len(),
            time == asked_at@[next as int],
            listed@ == before,
            place <= before.len(),
            spec_first_listed(asked_at@, next as nat, before),
            forall|i: int|
                place <= i < before.len() ==> asked_at@[#[trigger] before[i] as int] < time,
        decreases place,
    {
        place -= 1;
    }
    proof {
        lemma_insert_newest(asked_at@, before, next as int, place as int);
    }
    if place < MOST_LISTED {
        listed.insert(place, next);
        if listed.len() > MOST_LISTED {
            listed.pop();
        }
    }
}

/// KN-1. What a refused join changes: for an account outside the room, "join"
/// becomes the question where the room takes requests and no way in where it is
/// not known to, and nothing else changes. So a join that was refused is never
/// tried again by itself, and a rule never matters to an account that is in the
/// room, invited, waiting or banned.
pub proof fn lemma_kn1_what_a_refused_join_changes(
    rule: Option<JoinRule>,
    other: Option<JoinRule>,
    membership: Option<Membership>,
)
    ensures
        ({
            let before = spec_way_in(rule, membership, false);
            let after = spec_way_in(rule, membership, true);
            let takes_requests = rule == Some(JoinRule::Knock) || rule == Some(
                JoinRule::KnockRestricted,
            );
            &&& !(after is Join)
            &&& !(before is Closed)
            &&& before is Join ==> after == if takes_requests {
                WayIn::Ask
            } else {
                WayIn::Closed
            }
            &&& !(before is Join) ==> after == before
            &&& membership is Some && membership != Some(Membership::Left) ==> spec_way_in(
                other,
                membership,
                true,
            ) == before
        }),
{
}

/// KN-1. The ways in by example: a public room and one whose rule is unknown
/// are joined, an invite-only one is tried once; a room that takes requests is
/// asked, one that also lets in the members of other rooms only after a join
/// was refused; and a banned account is not sent to ask.
pub proof fn lemma_kn1_the_ways_in_values()
    ensures
        spec_way_in(Some(JoinRule::Public), None, false) == WayIn::Join,
        spec_way_in(None, None, false) == WayIn::Join,
        spec_way_in(None, None, true) == WayIn::Closed,
        spec_way_in(Some(JoinRule::Invite), None, false) == WayIn::Join,
        spec_way_in(Some(JoinRule::Invite), Some(Membership::Left), true) == WayIn::Closed,
        spec_way_in(Some(JoinRule::Restricted), None, false) == WayIn::Join,
        spec_way_in(Some(JoinRule::Restricted), None, true) == WayIn::Closed,
        spec_way_in(Some(JoinRule::Knock), None, false) == WayIn::Ask,
        spec_way_in(Some(JoinRule::Knock), Some(Membership::Left), false) == WayIn::Ask,
        spec_way_in(Some(JoinRule::KnockRestricted), None, false) == WayIn::Join,
        spec_way_in(Some(JoinRule::KnockRestricted), None, true) == WayIn::Ask,
        spec_way_in(Some(JoinRule::Knock), Some(Membership::Banned), false) == WayIn::Barred,
        spec_way_in(Some(JoinRule::Knock), Some(Membership::Invited), true) == WayIn::Invitation,
{
}

/// KN-1, KN-2. The two decisions agree: where the way in is to join, to ask or
/// closed, a request with no reason is not refused, and where it is any other
/// it is, with the matching reason. So the question never opens for a request
/// that would be refused, but for a reason that is too long.
pub proof fn lemma_kn2_the_question_opens_only_where_one_may_ask(
    room: u64,
    rule: Option<JoinRule>,
    membership: Option<Membership>,
    join_refused: bool,
    confirmed: bool,
)
    ensures
        ({
            let way = spec_way_in(rule, membership, join_refused);
            let step = spec_knock_step(room, membership, Seq::empty(), confirmed);
            &&& step == KnockStepModel::Refuse(Refusal::AlreadyIn) <==> way is Open
            &&& step == KnockStepModel::Refuse(Refusal::Invited) <==> way is Invitation
            &&& step == KnockStepModel::Refuse(Refusal::AlreadyAsked) <==> way is Waiting
            &&& step == KnockStepModel::Refuse(Refusal::Banned) <==> way is Barred
            &&& !(step is Refuse) <==> way is Ask || way is Join || way is Closed
        }),
{
}

/// KN-3. Agreeing answers the question and changes nothing else: a confirmed
/// ask is never asked about again, the ask that waited becomes a request, and a
/// refusal stays the refusal it was.
pub proof fn lemma_kn3_confirming_only_answers_the_question(
    room: u64,
    membership: Option<Membership>,
    typed: Seq<char>,
)
    ensures
        ({
            let before = spec_knock_step(room, membership, typed, false);
            let after = spec_knock_step(room, membership, typed, true);
            &&& !(before is Send)
            &&& !(after is Confirm)
            &&& before is Confirm ==> after is Send
            &&& !(before is Confirm) ==> after == before
        }),
{
}

/// KN-3, KN-4. What a permit stands for, in literal terms: an account outside
/// the room, a user who agreed, and what was typed without the blanks at its
/// ends, whole, or no reason where only blanks were typed.
pub proof fn lemma_kn3_what_a_permit_stands_for(facts: KnockFacts, knock: KnockModel)
    ensures
        spec_knock_allowed(facts, knock) <==> {
            &&& spec_outside(facts.membership)
            &&& facts.confirmed
            &&& match knock.reason {
                None => forall|k: int|
                    0 <= k < facts.typed.len() ==> is_white_space(#[trigger] facts.typed[k]),
                Some(sent) => {
                    &&& 1 <= sent.len() <= 500
                    &&& !is_white_space(sent[0])
                    &&& !is_white_space(sent[sent.len() - 1])
                    &&& exists|at: int| #[trigger] spec_stands_at(facts.typed, sent, at)
                },
            }
        },
{
    let at = lemma_trimmed(facts.typed);
}

/// KN-2, KN-4. Blanks at the ends of what was typed change nothing: not
/// whether it is refused, not what is sent.
pub proof fn lemma_kn4_blanks_at_the_ends_change_nothing(
    room: u64,
    membership: Option<Membership>,
    typed: Seq<char>,
    confirmed: bool,
    blank: char,
)
    requires
        is_white_space(blank),
    ensures
        spec_knock_step(room, membership, seq![blank] + typed, confirmed) == spec_knock_step(
            room,
            membership,
            typed,
            confirmed,
        ),
        spec_knock_step(room, membership, typed.push(blank), confirmed) == spec_knock_step(
            room,
            membership,
            typed,
            confirmed,
        ),
{
    lemma_trimmed_past_a_blank(typed, blank);
}

/// KN-2, KN-4. The reason in values: the blanks between words and a line break
/// inside stay, a text of 500 characters is sent whole and one of 501 is
/// refused, the blanks around it do not count, and those inside it do.
pub proof fn lemma_kn4_the_reason_in_values(room: u64)
    ensures
        ({
            let sent = |typed: Seq<char>| spec_knock_step(room, None, typed, true);
            let with = |reason: Seq<char>|
                KnockStepModel::Send(KnockModel { room, reason: Some(reason) });
            let without = KnockStepModel::Send(KnockModel { room, reason: None });
            let too_long = KnockStepModel::Refuse(Refusal::ReasonTooLong);
            let letters = |count: nat| Seq::new(count, |k: int| 'a');
            let blanks = |count: nat| Seq::new(count, |k: int| ' ');
            &&& sent(Seq::empty()) == without
            &&& sent(seq![' ', '\t', '\r', '\n', '\u{a0}', '\u{3000}']) == without
            &&& sent(seq![' ', '\t', 'h', 'i', '\r', '\n']) == with(seq!['h', 'i'])
            &&& sent(seq!['a', ' ', '\n', 'b', ' ']) == with(seq!['a', ' ', '\n', 'b'])
            &&& sent(letters(500)) == with(letters(500))
            &&& sent(letters(501)) == too_long
            &&& sent(blanks(300) + letters(500) + blanks(300)) == with(letters(500))
            &&& sent(seq!['a'] + blanks(498) + seq!['b']) == with(
                seq!['a'] + blanks(498) + seq!['b'],
            )
            &&& sent(seq!['a'] + blanks(499) + seq!['b']) == too_long
            &&& sent(blanks(501)) == without
        }),
{
    let letters = |count: nat| Seq::new(count, |k: int| 'a');
    let blanks = |count: nat| Seq::new(count, |k: int| ' ');
    lemma_trimmed_to_nothing(seq![' ', '\t', '\r', '\n', '\u{a0}', '\u{3000}']);
    let hi = seq![' ', '\t', 'h', 'i', '\r', '\n'];
    assert(hi.subrange(2, 4) =~= seq!['h', 'i']);
    lemma_trimmed_is(hi, seq!['h', 'i'], 2);
    let two = seq!['a', ' ', '\n', 'b', ' '];
    assert(two.subrange(0, 4) =~= seq!['a', ' ', '\n', 'b']);
    lemma_trimmed_is(two, seq!['a', ' ', '\n', 'b'], 0);
    let padded = blanks(300) + letters(500) + blanks(300);
    assert(padded.subrange(300, 800) =~= letters(500));
    lemma_trimmed_is(padded, letters(500), 300);
    lemma_trimmed_to_nothing(blanks(501));
}

/// KN-5. Who made the change matters only to a request that ended with the
/// account out of the room, and there it tells a withdrawal from an answer;
/// where it is not known neither is claimed; what is not a change says nothing;
/// and a request is answered once: the change after an answer says nothing,
/// whatever it is.
pub proof fn lemma_kn5_a_request_is_answered_once(
    before: Option<Membership>,
    now: Option<Membership>,
    next: Option<Membership>,
    by_self: Option<bool>,
    other: Option<bool>,
)
    ensures
        by_self != other ==> (spec_outcome(before, now, by_self) != spec_outcome(before, now, other)
            <==> before == Some(Membership::Knocked) && now == Some(Membership::Left)),
        spec_outcome(now, now, by_self) is None,
        spec_outcome(before, now, by_self) is Some ==> spec_outcome(now, next, other) is None,
        spec_outcome(before, now, by_self) == Some(Outcome::Withdrawn) ==> by_self == Some(true),
        spec_outcome(before, now, by_self) == Some(Outcome::TurnedDown) ==> by_self == Some(false),
{
}

/// KN-6. A request that is listed can be answered: moderation's step, asked for
/// one act by itself, does not refuse turning down or banning somebody the
/// account is told of, and of somebody who is only listed it refuses both and
/// not letting them in. Of a hidden one who asks it refuses all three, but
/// where the room is read-only, which hides every request.
pub proof fn lemma_kn6_a_listed_request_can_be_answered(
    room: u64,
    user: u64,
    own: Own,
    needs: Needs,
    person: Person,
)
    requires
        person.membership == Some(Membership::Knocked),
    ensures
        ({
            let asked = Asked { agreed: None, many: false, pattern: false, yes: false };
            let refused = |act: Act|
                spec_act_step(room, user, act, own, needs, person, asked) is Refuse;
            let listing = spec_listing(own, needs, person, false);
            &&& listing is Told <==> !refused(Act::Remove) || !refused(Act::Ban)
            &&& listing is Listed <==> refused(Act::Remove) && refused(Act::Ban) && !refused(
                Act::Invite,
            )
            &&& listing is Hidden <==> refused(Act::Remove) && refused(Act::Ban) && refused(
                Act::Invite,
            )
            &&& spec_listing(own, needs, person, true) is Hidden
        }),
{
    let asked = Asked { agreed: None, many: false, pattern: false, yes: false };
    lemma_mo9_a_refused_act_stays_refused(room, user, Act::Remove, own, needs, person, asked);
    lemma_mo9_a_refused_act_stays_refused(room, user, Act::Ban, own, needs, person, asked);
    lemma_mo9_a_refused_act_stays_refused(room, user, Act::Invite, own, needs, person, asked);
    if spec_act_refusal(Act::Remove, own, needs, person) is None {
        lemma_mo8_what_asks_first(room, user, Act::Remove, own, needs, person);
    }
    if spec_act_refusal(Act::Ban, own, needs, person) is None {
        lemma_mo8_what_asks_first(room, user, Act::Ban, own, needs, person);
    }
    if spec_act_refusal(Act::Invite, own, needs, person) is None {
        lemma_mo8_what_asks_first(room, user, Act::Invite, own, needs, person);
    }
}

/// KN-6. Who is told, in numbers. Where anyone may invite, every member has the
/// request listed and only those who may also remove or ban are told; where an
/// invitation takes 50, a member at 0 sees nothing; a moderator who may not
/// invite is told for the removal or the ban, but not about somebody who has
/// their own power; nobody turns a creator down; and nothing is listed in a
/// read-only room, for who has left, about oneself, or about somebody who no
/// longer asks.
pub proof fn lemma_kn6_who_is_told_in_values()
    ensures
        ({
            let own = |level: i64| Own { joined: true, power: Power::Level(level) };
            let creator = Own { joined: true, power: Power::Creator };
            let needs = |invite: i64, kick: i64, ban: i64|
                Needs { invite, kick, ban, power_levels: 100 };
            let asking = |level: i64|
                Person {
                    own: false,
                    membership: Some(Membership::Knocked),
                    power: Power::Level(level),
                    listed: false,
                };
            let asking_creator = Person { power: Power::Creator, ..asking(0) };
            let hidden = Listing::Hidden;
            let listed = Listing::Listed;
            let told = Listing::Told;
            &&& spec_listing(own(0), needs(0, 50, 50), asking(0), false) == listed
            &&& spec_listing(own(49), needs(0, 50, 50), asking(0), false) == listed
            &&& spec_listing(own(50), needs(0, 50, 50), asking(0), false) == told
            &&& spec_listing(own(50), needs(0, 50, 50), asking(0), true) == hidden
            &&& spec_listing(own(0), needs(50, 50, 50), asking(0), false) == hidden
            &&& spec_listing(own(49), needs(50, 50, 50), asking(0), false) == hidden
            &&& spec_listing(own(50), needs(50, 50, 50), asking(0), false) == told
            &&& spec_listing(own(50), needs(50, 100, 100), asking(0), false) == listed
            &&& spec_listing(own(50), needs(100, 50, 100), asking(0), false) == told
            &&& spec_listing(own(50), needs(100, 100, 50), asking(0), false) == told
            &&& spec_listing(own(50), needs(100, 100, 100), asking(0), false) == hidden
            &&& spec_listing(own(50), needs(100, 50, 50), asking(49), false) == told
            &&& spec_listing(own(50), needs(100, 50, 50), asking(50), false) == hidden
            &&& spec_listing(own(50), needs(50, 50, 50), asking(50), false) == listed
            &&& spec_listing(own(50), needs(100, 50, 50), asking_creator, false) == hidden
            &&& spec_listing(own(50), needs(50, 50, 50), asking_creator, false) == listed
            &&& spec_listing(creator, needs(100, 100, 100), asking(0), false) == told
            &&& spec_listing(creator, needs(100, 100, 100), asking_creator, false) == listed
            &&& spec_listing(creator, needs(100, 100, 100), asking(0), true) == hidden
            &&& spec_listing(
                Own { joined: false, power: Power::Creator },
                needs(0, 0, 0),
                asking(0),
                false,
            ) == hidden
            &&& spec_listing(
                own(100),
                needs(0, 0, 0),
                Person { own: true, ..asking(0) },
                false,
            ) == hidden
            &&& spec_listing(
                own(100),
                needs(0, 0, 0),
                Person { membership: Some(Membership::Invited), ..asking(0) },
                false,
            ) == hidden
            &&& spec_listing(
                own(100),
                needs(0, 0, 0),
                Person { membership: None, ..asking(0) },
                false,
            ) == hidden
        }),
{
    assert forall|own: Own, needs: Needs, person: Person, read_only: bool| #[trigger]
        spec_listing(own, needs, person, read_only) == if read_only || person.membership != Some(
            Membership::Knocked,
        ) {
            Listing::Hidden
        } else if spec_may_turn_down(own, needs, person) {
            Listing::Told
        } else if spec_may_let_in(own, needs, person) {
            Listing::Listed
        } else {
            Listing::Hidden
        } by {
        lemma_listing_in_numbers(own, needs, person, read_only);
    }
}

/// KN-13. The place of a request changes only by one that is newer: a further
/// request, wherever its time puts it, moves exactly the older ones back by one
/// place, and stands behind those that are as new.
pub proof fn lemma_kn13_only_a_newer_request_goes_before(asked_at: Seq<u64>, at: int, time: u64)
    requires
        0 <= at < asked_at.len(),
    ensures
        spec_ahead(asked_at.push(time), at, asked_at.len() + 1) == spec_ahead(
            asked_at,
            at,
            asked_at.len(),
        ) + if time > asked_at[at] {
            1int
        } else {
            0int
        },
{
    lemma_ahead_reads_the_first(asked_at, asked_at.push(time), at, asked_at.len());
}

/// KN-13. No two requests have one place, and the places have no gap at their
/// end: every one is below the number of requests.
pub proof fn lemma_kn13_each_request_has_its_own_place(asked_at: Seq<u64>, one: int, other: int)
    requires
        0 <= one < asked_at.len(),
        0 <= other < asked_at.len(),
        one != other,
    ensures
        spec_ahead(asked_at, one, asked_at.len()) != spec_ahead(asked_at, other, asked_at.len()),
        spec_ahead(asked_at, one, asked_at.len()) < asked_at.len(),
{
    lemma_ahead_below(asked_at, one, asked_at.len());
    if spec_goes_before(asked_at, one, other) {
        lemma_ahead_in_order(asked_at, one, other, asked_at.len());
    } else {
        lemma_ahead_in_order(asked_at, other, one, asked_at.len());
    }
}

/// KN-13. The places in values: the newest is first, of two at one time the one
/// at the lower position; and of 501 at one time the last is the one left out,
/// unless it is newer, when it is first and the one before it is left out.
pub proof fn lemma_kn13_the_places_in_values()
    ensures
        ({
            let place = |asked_at: Seq<u64>, at: int| spec_ahead(asked_at, at, asked_at.len());
            let four = seq![30u64, 50, 50, 10];
            let same = Seq::new(501, |k: int| 7u64);
            let last_newer = Seq::new(
                501,
                |k: int|
                    if k == 500 {
                        8u64
                    } else {
                        7u64
                    },
            );
            &&& place(four, 1) == 0
            &&& place(four, 2) == 1
            &&& place(four, 0) == 2
            &&& place(four, 3) == 3
            &&& place(same, 0) == 0
            &&& place(same, 499) == 499
            &&& place(same, 500) == 500
            &&& place(last_newer, 500) == 0
            &&& place(last_newer, 0) == 1
            &&& place(last_newer, 499) == 500
        }),
{
    let four = seq![30u64, 50, 50, 10];
    reveal_with_fuel(spec_ahead, 5);
    let same = Seq::new(501, |k: int| 7u64);
    lemma_ahead_among_equals(same, 0, 501);
    lemma_ahead_among_equals(same, 499, 501);
    lemma_ahead_among_equals(same, 500, 501);
    let last_newer = Seq::new(
        501,
        |k: int|
            if k == 500 {
                8u64
            } else {
                7u64
            },
    );
    lemma_ahead_of_the_newest(last_newer, 500, 500);
    lemma_ahead_among_equals(last_newer, 0, 500);
    lemma_ahead_among_equals(last_newer, 499, 500);
}

/// KN-14. The wait is as long as it has to be and no longer: at any later
/// moment there is a wait exactly while less than the gap has passed since the
/// list was read, and after the wait there is none. Where the clock went
/// backwards the wait is the longest there is.
pub proof fn lemma_kn14_the_wait_ends_when_the_gap_is_over(last: u64, now: u64, later: u64)
    requires
        now <= later,
    ensures
        last <= now ==> (spec_read_wait(Some(last), later) > 0 <==> later - now < spec_read_wait(
            Some(last),
            now,
        )),
        now < last ==> spec_read_wait(Some(last), now) >= spec_read_wait(Some(last), later),
{
}

/// KN-14. The wait in values.
pub proof fn lemma_kn14_the_wait_in_values()
    ensures
        spec_read_wait(None, 0) == 0,
        spec_read_wait(None, 5) == 0,
        spec_read_wait(Some(0), 0) == 10_000,
        spec_read_wait(Some(1_000), 1_000) == 10_000,
        spec_read_wait(Some(1_000), 1_001) == 9_999,
        spec_read_wait(Some(1_000), 10_999) == 1,
        spec_read_wait(Some(1_000), 11_000) == 0,
        spec_read_wait(Some(1_000), 90_000) == 0,
        spec_read_wait(Some(1_000), 999) == 10_000,
        spec_read_wait(Some(u64::MAX), 0) == 10_000,
        spec_read_wait(Some(u64::MAX), u64::MAX) == 10_000,
{
}

/// What a [`Watch`] is told, for the statements over a run of calls.
pub ghost enum WatchEvent {
    /// [`Watch::heard`]: who asks, whether it was quiet, and whether a start
    /// found it.
    Heard(Seq<u64>, bool, bool),
    /// [`Watch::looked`]: who the user saw asking.
    Looked(Seq<u64>),
}

/// The list a call hands to a [`Watch`].
pub open spec fn spec_list(event: WatchEvent) -> Seq<u64> {
    match event {
        WatchEvent::Heard(asking, _, _) => asking,
        WatchEvent::Looked(asking) => asking,
    }
}

/// The watch after a run of calls, the first one first.
pub closed spec fn spec_after(watch: WatchModel, events: Seq<WatchEvent>) -> WatchModel
    decreases events.len(),
{
    if events.len() == 0 {
        watch
    } else {
        let before = spec_after(watch, events.drop_last());
        match events.last() {
            WatchEvent::Heard(asking, quiet, start) => spec_heard(before, asking, quiet, start),
            WatchEvent::Looked(asking) => spec_looked(before, asking),
        }
    }
}

/// How many notifications a run of calls brings.
pub closed spec fn spec_times_told(watch: WatchModel, events: Seq<WatchEvent>) -> nat
    decreases events.len(),
{
    if events.len() == 0 {
        0
    } else {
        let before = spec_after(watch, events.drop_last());
        let now: nat = match events.last() {
            WatchEvent::Heard(asking, quiet, start) => if spec_tells(
                before,
                asking,
                quiet,
                start,
            ) {
                1
            } else {
                0
            },
            WatchEvent::Looked(_) => 0,
        };
        spec_times_told(watch, events.drop_last()) + now
    }
}

/// How often the user looked in a run of calls.
pub closed spec fn spec_times_looked(events: Seq<WatchEvent>) -> nat
    decreases events.len(),
{
    if events.len() == 0 {
        0
    } else {
        let now: nat = if events.last() is Looked {
            1
        } else {
            0
        };
        spec_times_looked(events.drop_last()) + now
    }
}

/// KN-7. A flood stays small: whatever the lists are and however long the run,
/// there is at most one notification between two looks, and none between being
/// told and the next look.
pub proof fn lemma_kn7_at_most_one_between_two_looks(watch: WatchModel, events: Seq<WatchEvent>)
    ensures
        spec_times_told(watch, events) <= 1 + spec_times_looked(events),
        watch.stage is Told ==> spec_times_told(watch, events) <= spec_times_looked(events),
{
    lemma_told_and_looked(watch, events);
}

/// KN-7. While it is not quiet and the user does not look, a run of lists
/// brings a notification exactly when somebody is on one of them who was not
/// seen when it began, and then one.
pub proof fn lemma_kn7_told_exactly_when_somebody_new_came(
    watch: WatchModel,
    lists: Seq<Seq<u64>>,
)
    requires
        watch.stage is Listening,
    ensures
        ({
            let told = spec_times_told(
                watch,
                Seq::new(lists.len(), |i: int| WatchEvent::Heard(lists[i], false, false)),
            );
            let somebody_new = exists|i: int, k: int|
                0 <= i < lists.len() && 0 <= k < lists[i].len() && !watch.seen.contains(
                    #[trigger] lists[i][k],
                );
            &&& somebody_new ==> told == 1
            &&& !somebody_new ==> told == 0
        }),
{
    lemma_told_over_lists(watch, lists);
}

/// KN-7, KN-9. Neither quiet nor a start nor a look uses the notification up:
/// after any number of lists that came in quiet, were found by a start or were
/// looked at, the first list outside quiet with somebody who was on none of
/// them and not seen before is told of, where nothing was told before.
pub proof fn lemma_kn7_quiet_does_not_use_it_up(
    watch: WatchModel,
    events: Seq<WatchEvent>,
    asking: Seq<u64>,
    person: u64,
)
    requires
        watch.stage is Listening,
        asking.contains(person),
        !watch.seen.contains(person),
        forall|i: int|
            0 <= i < events.len() ==> !spec_list(#[trigger] events[i]).contains(person) && (
            events[i] matches WatchEvent::Heard(_, quiet, start) ==> quiet || start),
    ensures
        spec_times_told(watch, events) == 0,
        spec_times_told(watch, events.push(WatchEvent::Heard(asking, false, false))) == 1,
{
    lemma_quiet_keeps_listening(watch, events, person);
    let last = WatchEvent::Heard(asking, false, false);
    assert(events.push(last).drop_last() =~= events);
}

/// KN-7, KN-8. Nobody rings twice: while no more than 2000 different people
/// asked, a watch brings no more notifications than there are people, however
/// often they withdraw and ask again, and however often the user looks. So one
/// who is told of, withdraws before the look and asks again after it brings no
/// second notification.
pub proof fn lemma_kn7_at_most_one_for_each_person(events: Seq<WatchEvent>, people: Seq<u64>)
    requires
        people.len() <= 2000,
        forall|i: int, k: int|
            0 <= i < events.len() && 0 <= k < spec_list(events[i]).len() ==> people.contains(
                #[trigger] spec_list(events[i])[k],
            ),
    ensures
        spec_times_told(WatchModel { stage: Stage::Listening, seen: Seq::empty() }, events)
            <= people.len(),
{
    lemma_told_at_most_once_each(events, people);
}

/// KN-8. Who came while it was quiet is not told of afterwards, whatever the
/// watch was: a later list that holds only people of the quiet one brings
/// nothing.
pub proof fn lemma_kn8_who_came_in_quiet_is_not_told_of_later(
    watch: WatchModel,
    asking: Seq<u64>,
    later: Seq<u64>,
)
    requires
        forall|k: int| 0 <= k < later.len() ==> asking.contains(#[trigger] later[k]),
    ensures
        !spec_tells(spec_heard(watch, asking, true, false), later, false, false),
{
    lemma_takes_in(watch.seen, asking);
}

/// KN-8. People who were seen come and go without a word, quiet or not, looked
/// at or not: lists that hold nobody else bring no notification and leave the
/// watch as it was, however many it remembers.
pub proof fn lemma_kn8_coming_back_is_not_new(watch: WatchModel, events: Seq<WatchEvent>)
    requires
        watch.stage is Listening,
        forall|i: int, k: int|
            0 <= i < events.len() && 0 <= k < spec_list(events[i]).len() ==> watch.seen.contains(
                #[trigger] spec_list(events[i])[k],
            ),
    ensures
        spec_after(watch, events) == watch,
        spec_times_told(watch, events) == 0,
{
    lemma_nobody_new_in_a_run(watch, events);
}

/// KN-8. Who was seen stays seen, across looks, quiet and starts, as long as
/// they and all who ask are no more than 2000 different people. `people` names
/// them; a list may hold them again and again.
pub proof fn lemma_kn8_who_was_seen_stays_seen(
    watch: WatchModel,
    events: Seq<WatchEvent>,
    people: Seq<u64>,
    person: u64,
)
    requires
        people.len() <= 2000,
        watch.seen.no_duplicates(),
        watch.seen.contains(person),
        forall|k: int| 0 <= k < watch.seen.len() ==> people.contains(#[trigger] watch.seen[k]),
        forall|i: int, k: int|
            0 <= i < events.len() && 0 <= k < spec_list(events[i]).len() ==> people.contains(
                #[trigger] spec_list(events[i])[k],
            ),
    ensures
        spec_after(watch, events).seen.contains(person),
{
    lemma_seen_among(watch, events, people);
}

/// KN-8. The watch stays small: when it remembers at most `most` people, no
/// list is longer than that, and it is 2000 or more, it never remembers more.
/// With the lists [`newest`] gives, that is 2000.
pub proof fn lemma_kn8_the_watch_stays_small(watch: WatchModel, events: Seq<WatchEvent>, most: nat)
    requires
        2000 <= most,
        watch.seen.len() <= most,
        forall|i: int|
            0 <= i < events.len() ==> spec_list(#[trigger] events[i]).len() <= most,
    ensures
        spec_after(watch, events).seen.len() <= most,
{
    lemma_watch_stays_small(watch, events, most);
}

/// KN-8. The limit in values, people being numbers: the 2000th person is
/// remembered with all before them, also when they come on a list of 500 with
/// 499 who were seen; the 2001st leaves their list alone; and a list of 2001 is
/// remembered whole, and stays when it comes again.
pub proof fn lemma_kn8_the_limit_in_values()
    ensures
        ({
            let people = |from: int, to: int|
                Seq::new((to - from) as nat, |k: int| (from + k) as u64);
            &&& spec_remembered(Seq::empty(), people(0, 3)) == people(0, 3)
            &&& spec_remembered(people(0, 3), seq![2u64, 9, 0, 8]) == seq![0u64, 1, 2, 9, 8]
            &&& spec_remembered(people(0, 1500), people(1500, 2000)) == people(0, 2000)
            &&& spec_remembered(people(0, 1999), people(1500, 2000)) == people(0, 2000)
            &&& spec_remembered(people(0, 2000), people(1500, 2000)) == people(0, 2000)
            &&& spec_remembered(people(0, 2000), people(1501, 2001)) == people(1501, 2001)
            &&& spec_remembered(people(0, 2000), seq![]) == people(0, 2000)
            &&& spec_remembered(people(0, 5), people(5, 2006)) == people(5, 2006)
            &&& spec_remembered(people(5, 2006), people(5, 2006)) == people(5, 2006)
        }),
{
    let people = |from: int, to: int| Seq::new((to - from) as nat, |k: int| (from + k) as u64);
    assert(people(0, 0) =~= Seq::<u64>::empty());
    lemma_people_in_a_row(0, 0, 0, 3);
    lemma_people_in_a_row(0, 1500, 1500, 2000);
    lemma_people_in_a_row(0, 1500, 1999, 2000);
    lemma_people_in_a_row(0, 1500, 2000, 2000);
    lemma_people_in_a_row(0, 1501, 2000, 2001);
    lemma_people_in_a_row(0, 5, 5, 2006);
    lemma_people_in_a_row(5, 5, 2006, 2006);
    let three = seq![0u64, 1, 2];
    let four = three.push(9);
    assert(people(0, 3) =~= three);
    lemma_added(three, seq![2u64]);
    lemma_added_push(three, seq![2u64], 9);
    lemma_added_push(three, seq![2u64].push(9), 0);
    lemma_added_push(three, seq![2u64].push(9).push(0), 8);
    assert(seq![2u64].push(9).push(0).push(8) =~= seq![2u64, 9, 0, 8]);
    assert(four.push(8) =~= seq![0u64, 1, 2, 9, 8]);
}

/// KN-9. What a start finds brings nothing and leaves the watch where it stood,
/// before or after others and whether or not the user was told; and nobody on
/// it is told of afterwards.
pub proof fn lemma_kn9_what_a_start_finds_is_not_told_of(
    watch: WatchModel,
    found: Seq<u64>,
    quiet: bool,
    later: Seq<u64>,
)
    requires
        forall|k: int| 0 <= k < later.len() ==> found.contains(#[trigger] later[k]),
    ensures
        ({
            let after = spec_heard(watch, found, quiet, true);
            &&& !spec_tells(watch, found, quiet, true)
            &&& after.stage == watch.stage
            &&& !spec_tells(after, later, false, false)
            &&& !spec_tells(spec_looked(after, Seq::empty()), later, false, false)
        }),
{
    lemma_takes_in(watch.seen, found);
}

/// KN-9. After a look the user is told again, whatever was told before, and of
/// nobody they saw: the next list brings a notification only when it is neither
/// quiet nor a start's and somebody is on it who was not on the list looked at;
/// and it does when that person was not seen before the look either.
pub proof fn lemma_kn9_a_look_starts_over(
    watch: WatchModel,
    looked: Seq<u64>,
    asking: Seq<u64>,
    quiet: bool,
    start: bool,
)
    ensures
        ({
            let tells = spec_tells(spec_looked(watch, looked), asking, quiet, start);
            &&& tells ==> !quiet && !start && exists|k: int|
                0 <= k < asking.len() && !looked.contains(#[trigger] asking[k])
            &&& !quiet && !start && (exists|k: int|
                0 <= k < asking.len() && !looked.contains(#[trigger] asking[k])
                    && !watch.seen.contains(asking[k])) ==> tells
        }),
{
    lemma_takes_in(watch.seen, looked);
}

/// KN-7 to KN-9. A day at one room, by example. Who waits at the start brings
/// nothing; the second person does, a third does not. A start of the profile's
/// other account changes nothing. The user looks when only the third is left:
/// the others come back unnoticed. Somebody comes in quiet and is not told of
/// after it. One who came and went before the look, unseen, is told of; and
/// having been told of and gone before the next look, is not told of again.
pub proof fn lemma_kn7_a_day_by_example()
    ensures
        ({
            let new = WatchModel { stage: Stage::Listening, seen: Seq::empty() };
            let day = seq![
                WatchEvent::Heard(seq![1u64], false, true),
                WatchEvent::Heard(seq![1u64, 2], false, false),
                WatchEvent::Heard(seq![1u64, 2, 3], false, false),
                WatchEvent::Heard(seq![7u64], false, true),
                WatchEvent::Heard(seq![3u64, 8], false, false),
                WatchEvent::Looked(seq![3u64]),
                WatchEvent::Heard(seq![1u64, 2, 3, 7], false, false),
                WatchEvent::Heard(seq![3u64, 4], true, false),
                WatchEvent::Heard(seq![3u64, 4], false, false),
                WatchEvent::Heard(seq![8u64], false, false),
                WatchEvent::Looked(seq![]),
                WatchEvent::Heard(seq![1u64, 8], false, false),
            ];
            let told = |count: int| spec_times_told(new, day.take(count));
            &&& told(1) == 0
            &&& told(2) == 1
            &&& told(6) == 1
            &&& told(9) == 1
            &&& told(10) == 2
            &&& told(12) == 2
            &&& spec_after(new, day.take(5)) == (WatchModel {
                stage: Stage::Told,
                seen: seq![1u64, 2, 7],
            })
            &&& spec_after(new, day) == (WatchModel {
                stage: Stage::Listening,
                seen: seq![1u64, 2, 7, 3, 4, 8],
            })
        }),
{
    let new = WatchModel { stage: Stage::Listening, seen: Seq::empty() };
    let day = seq![
        WatchEvent::Heard(seq![1u64], false, true),
        WatchEvent::Heard(seq![1u64, 2], false, false),
        WatchEvent::Heard(seq![1u64, 2, 3], false, false),
        WatchEvent::Heard(seq![7u64], false, true),
        WatchEvent::Heard(seq![3u64, 8], false, false),
        WatchEvent::Looked(seq![3u64]),
        WatchEvent::Heard(seq![1u64, 2, 3, 7], false, false),
        WatchEvent::Heard(seq![3u64, 4], true, false),
        WatchEvent::Heard(seq![3u64, 4], false, false),
        WatchEvent::Heard(seq![8u64], false, false),
        WatchEvent::Looked(seq![]),
        WatchEvent::Heard(seq![1u64, 8], false, false),
    ];
    assert forall|count: int| 0 <= count < day.len() implies #[trigger] spec_called(
        new,
        day,
        count,
    ) by {
        lemma_one_more_call(new, day, count);
    }
    let one = seq![1u64];
    let two = seq![1u64, 2];
    let three = seq![1u64, 2, 7];
    let four = seq![1u64, 2, 7, 3];
    let five = seq![1u64, 2, 7, 3, 4];
    let six = seq![1u64, 2, 7, 3, 4, 8];
    assert(one.push(2) =~= two);
    assert(two.push(7) =~= three);
    assert(three.push(3) =~= four);
    assert(four.push(4) =~= five);
    assert(five.push(8) =~= six);
    assert(seq![3u64].push(4) =~= seq![3u64, 4]);
    lemma_one_new(Seq::empty(), Seq::empty(), 1);
    lemma_one_new(one, seq![1u64], 2);
    lemma_one_new(two, Seq::empty(), 7);
    lemma_one_new(three, Seq::empty(), 3);
    lemma_nobody_new(four, seq![1u64, 2, 3, 7]);
    lemma_one_new(four, seq![3u64], 4);
    lemma_nobody_new(five, seq![3u64, 4]);
    lemma_one_new(five, Seq::empty(), 8);
    lemma_nobody_new(six, seq![1u64, 8]);
    assert(spec_called(new, day, 0));
    assert(spec_called(new, day, 1));
    assert(spec_called(new, day, 2));
    assert(spec_called(new, day, 3));
    assert(spec_called(new, day, 4));
    assert(spec_called(new, day, 5));
    assert(spec_called(new, day, 6));
    assert(spec_called(new, day, 7));
    assert(spec_called(new, day, 8));
    assert(spec_called(new, day, 9));
    assert(spec_called(new, day, 10));
    assert(spec_called(new, day, 11));
}

/// KN-10. What cleaning does to each character, wherever it stands: one that
/// reorders text changes nothing, a control character or a separator of lines
/// is a space, and a blank at either end changes nothing.
pub proof fn lemma_kn10_character_by_character(before: Seq<char>, c: char, after: Seq<char>)
    ensures
        c as u32 == 0x061C || c as u32 == 0x200E || c as u32 == 0x200F || 0x202A <= c as u32
            <= 0x202E || 0x2066 <= c as u32 <= 0x2069 ==> spec_shown(before.push(c) + after)
            == spec_shown(before + after),
        c as u32 <= 0x1F || 0x7F <= c as u32 <= 0x9F || c as u32 == 0x2028 || c as u32 == 0x2029
            ==> spec_shown(before.push(c) + after) == spec_shown(before.push(' ') + after),
        is_white_space(c) ==> spec_shown(seq![c] + after) == spec_shown(after),
        is_white_space(c) ==> spec_shown(before.push(c)) == spec_shown(before),
{
    let line = spec_one_line(before);
    let rest = spec_one_line(after);
    assert(before.push(c).drop_last() =~= before);
    assert(before.push(' ').drop_last() =~= before);
    lemma_one_line_joins(before, after);
    lemma_one_line_joins(before.push(c), after);
    lemma_one_line_joins(before.push(' '), after);
    if is_white_space(c) {
        lemma_one_line_joins(seq![c], after);
        assert(seq![c].drop_last() =~= Seq::<char>::empty());
        assert(spec_one_line(Seq::<char>::empty()) =~= Seq::<char>::empty());
        let blank = spec_one_line(seq![c]);
        lemma_trimmed_past_a_blank(rest, blank[0]);
        lemma_trimmed_past_a_blank(line, blank[0]);
    }
}

/// KN-10, KN-11. What is drawn, in values: lines run on with a space for each
/// break, an override is left out and the emoji's joiner stays, blanks in the
/// middle stay, and nothing is drawn of blanks and controls. 500 characters
/// are drawn whole and of 501 the first 500, counted after the cleaning; and a
/// cut that falls into blanks goes back to the last word.
pub proof fn lemma_kn10_what_is_drawn_in_values()
    ensures
        ({
            let whole = |text: Seq<char>| Some(ShownModel { text, cut: false });
            let cut = |text: Seq<char>| Some(ShownModel { text, cut: true });
            let letters = |count: nat| Seq::new(count, |k: int| 'a');
            let blanks = |count: nat| Seq::new(count, |k: int| ' ');
            let marks = |count: nat| Seq::new(count, |k: int| '\u{200e}');
            &&& spec_shown(Seq::empty()) is None
            &&& spec_shown(seq![' ', '\n', '\u{0}', '\u{202e}', '\u{2029}', '\u{3000}']) is None
            &&& spec_shown(seq!['\n', 'h', 'i', '\u{202e}', '!', '\t']) == whole(
                seq!['h', 'i', '!'],
            )
            &&& spec_shown(seq!['a', '\r', '\n', 'b']) == whole(seq!['a', ' ', ' ', 'b'])
            &&& spec_shown(seq!['a', '\u{2028}', 'b', '\u{85}', 'c']) == whole(
                seq!['a', ' ', 'b', ' ', 'c'],
            )
            &&& spec_shown(seq!['\u{1f469}', '\u{200d}', '\u{1f4bb}']) == whole(
                seq!['\u{1f469}', '\u{200d}', '\u{1f4bb}'],
            )
            &&& spec_shown(seq!['a', '\u{a0}', 'b', '\u{206a}']) == whole(
                seq!['a', '\u{a0}', 'b', '\u{206a}'],
            )
            &&& spec_shown(letters(500)) == whole(letters(500))
            &&& spec_shown(letters(501)) == cut(letters(500))
            &&& spec_shown(blanks(40) + letters(500) + blanks(40)) == whole(letters(500))
            &&& spec_shown(marks(40) + letters(500) + marks(40)) == whole(letters(500))
            &&& spec_shown(letters(3) + blanks(600) + letters(1)) == cut(letters(3))
        }),
{
    lemma_short_reasons_drawn();
    let letters = |count: nat| Seq::new(count, |k: int| 'a');
    let blanks = |count: nat| Seq::new(count, |k: int| ' ');
    let marks = |count: nat| Seq::new(count, |k: int| '\u{200e}');
    let none = Seq::<char>::empty();
    lemma_a_plain_line_stays(letters(500));
    lemma_a_plain_line_stays(letters(501));
    assert(letters(501).subrange(0, 500) =~= letters(500));
    let padded = blanks(40) + letters(500) + blanks(40);
    lemma_one_line_stays(padded);
    assert(padded.subrange(40, 540) =~= letters(500));
    lemma_trimmed_is(padded, letters(500), 40);
    lemma_one_line_drops(marks(40));
    lemma_one_line_joins(marks(40), letters(500));
    lemma_one_line_joins(marks(40) + letters(500), marks(40));
    let gap = letters(3) + blanks(600) + letters(1);
    lemma_a_plain_line_stays(gap);
    let first = gap.subrange(0, 500);
    assert(first.subrange(0, 3) =~= letters(3));
    lemma_trimmed_is(first, letters(3), 0);
}

/// Where what is left of a text without the blanks at its ends stands in it,
/// and that it begins and ends with something.
proof fn lemma_trimmed(text: Seq<char>) -> (at: int)
    ensures
        spec_stands_at(text, spec_trimmed(text), at),
        spec_trimmed(text).len() > 0 ==> !is_white_space(spec_trimmed(text)[0]) && !is_white_space(
            spec_trimmed(text)[spec_trimmed(text).len() - 1],
        ),
    decreases text.len(),
{
    let kept = spec_trimmed(text);
    if text.len() == 0 {
        assert(text.subrange(0, 0) =~= kept);
        0
    } else if is_white_space(text[0]) {
        let rest = text.drop_first();
        let at = lemma_trimmed(rest);
        assert(text.subrange(at + 1, at + 1 + kept.len()) =~= rest.subrange(at, at + kept.len()));
        assert forall|k: int| 0 <= k < at + 1 implies is_white_space(#[trigger] text[k]) by {
            if k > 0 {
                assert(is_white_space(rest[k - 1]));
            }
        }
        assert forall|k: int| at + 1 + kept.len() <= k < text.len() implies is_white_space(
            #[trigger] text[k],
        ) by {
            assert(is_white_space(rest[k - 1]));
        }
        at + 1
    } else if is_white_space(text.last()) {
        let rest = text.drop_last();
        let at = lemma_trimmed(rest);
        assert(text.subrange(at, at + kept.len()) =~= rest.subrange(at, at + kept.len()));
        assert forall|k: int| at + kept.len() <= k < text.len() implies is_white_space(
            #[trigger] text[k],
        ) by {
            if k < text.len() - 1 {
                assert(is_white_space(rest[k]));
            }
        }
        at
    } else {
        assert(text.subrange(0, text.len() as int) =~= kept);
        0
    }
}

/// Only one stretch of a text begins and ends with something and has nothing
/// but blanks around it: the text without the blanks at its ends.
proof fn lemma_trimmed_is(text: Seq<char>, kept: Seq<char>, at: int)
    requires
        spec_stands_at(text, kept, at),
        kept.len() > 0 ==> !is_white_space(kept[0]) && !is_white_space(kept[kept.len() - 1]),
    ensures
        kept == spec_trimmed(text),
{
    let other = spec_trimmed(text);
    let place = lemma_trimmed(text);
}

/// Of a text of nothing but blanks nothing is left.
proof fn lemma_trimmed_to_nothing(text: Seq<char>)
    requires
        forall|k: int| 0 <= k < text.len() ==> is_white_space(#[trigger] text[k]),
    ensures
        spec_trimmed(text) == Seq::<char>::empty(),
{
    assert(text.subrange(0, 0) =~= Seq::<char>::empty());
    lemma_trimmed_is(text, Seq::empty(), 0);
}

/// A blank before or after a text goes with those at its ends.
proof fn lemma_trimmed_past_a_blank(text: Seq<char>, blank: char)
    requires
        is_white_space(blank),
    ensures
        spec_trimmed(seq![blank] + text) == spec_trimmed(text),
        spec_trimmed(text.push(blank)) == spec_trimmed(text),
{
    assert((seq![blank] + text).drop_first() =~= text);
    let kept = spec_trimmed(text);
    let at = lemma_trimmed(text);
    let longer = text.push(blank);
    assert(longer.subrange(at, at + kept.len()) =~= text.subrange(at, at + kept.len()));
    lemma_trimmed_is(longer, kept, at);
}

/// KN-6. Whom a request is listed for and who is told, in numbers.
proof fn lemma_listing_in_numbers(own: Own, needs: Needs, person: Person, read_only: bool)
    ensures
        spec_listing(own, needs, person, read_only) == if read_only || person.membership != Some(
            Membership::Knocked,
        ) {
            Listing::Hidden
        } else if spec_may_turn_down(own, needs, person) {
            Listing::Told
        } else if spec_may_let_in(own, needs, person) {
            Listing::Listed
        } else {
            Listing::Hidden
        },
{
    lemma_mo5_the_authorization_rules(own, needs, person, 0);
}

/// KN-13. Whether one request goes before another: it was made later, or at the
/// same time and stands before it.
spec fn spec_goes_before(asked_at: Seq<u64>, one: int, other: int) -> bool {
    asked_at[one] > asked_at[other] || asked_at[one] == asked_at[other] && one < other
}

/// KN-13. Whether these are the requests listed of the first `count`: 500 or
/// all of them, each at its place.
spec fn spec_first_listed(asked_at: Seq<u64>, count: nat, listed: Seq<usize>) -> bool {
    &&& listed.len() == if count <= MOST_LISTED {
        count
    } else {
        MOST_LISTED as nat
    }
    &&& forall|i: int|
        0 <= i < listed.len() ==> (#[trigger] listed[i]) < count && spec_ahead(
            asked_at,
            listed[i] as int,
            count,
        ) == i
}

/// Fewer go before a request than there are others among those counted.
proof fn lemma_ahead_below(asked_at: Seq<u64>, at: int, upto: nat)
    requires
        0 <= at,
    ensures
        spec_ahead(asked_at, at, upto) <= upto,
        at < upto ==> spec_ahead(asked_at, at, upto) < upto,
    decreases upto,
{
    if upto > 0 {
        lemma_ahead_below(asked_at, at, (upto - 1) as nat);
    }
}

/// Of two requests the one that goes before the other has the lower place.
proof fn lemma_ahead_in_order(asked_at: Seq<u64>, one: int, other: int, upto: nat)
    requires
        0 <= one,
        0 <= other,
        spec_goes_before(asked_at, one, other),
    ensures
        spec_ahead(asked_at, one, upto) <= spec_ahead(asked_at, other, upto),
        one < upto ==> spec_ahead(asked_at, one, upto) < spec_ahead(asked_at, other, upto),
    decreases upto,
{
    if upto > 0 {
        lemma_ahead_in_order(asked_at, one, other, (upto - 1) as nat);
    }
}

/// The place of a request among the first ones is read off these alone.
proof fn lemma_ahead_reads_the_first(one: Seq<u64>, other: Seq<u64>, at: int, upto: nat)
    requires
        0 <= at < one.len(),
        upto <= one.len(),
        one.is_prefix_of(other),
    ensures
        spec_ahead(one, at, upto) == spec_ahead(other, at, upto),
    decreases upto,
{
    if upto > 0 {
        lemma_ahead_reads_the_first(one, other, at, (upto - 1) as nat);
    }
}

/// Of requests made at one time those that stand before one go before it.
proof fn lemma_ahead_among_equals(asked_at: Seq<u64>, at: int, upto: nat)
    requires
        0 <= at,
        forall|k: int| 0 <= k < upto ==> #[trigger] asked_at[k] == asked_at[at],
    ensures
        spec_ahead(asked_at, at, upto) == if at < upto {
            at
        } else {
            upto as int
        },
    decreases upto,
{
    if upto > 0 {
        lemma_ahead_among_equals(asked_at, at, (upto - 1) as nat);
    }
}

/// Of older requests none goes before one.
proof fn lemma_ahead_of_the_newest(asked_at: Seq<u64>, at: int, upto: nat)
    requires
        forall|k: int| 0 <= k < upto ==> #[trigger] asked_at[k] < asked_at[at],
    ensures
        spec_ahead(asked_at, at, upto) == 0,
    decreases upto,
{
    if upto > 0 {
        lemma_ahead_of_the_newest(asked_at, at, (upto - 1) as nat);
    }
}

/// KN-13. What one more request does to the list: it goes behind those that are
/// as new, and the older ones move back by one place.
proof fn lemma_insert_newest(asked_at: Seq<u64>, listed: Seq<usize>, next: int, place: int)
    requires
        0 <= next < asked_at.len(),
        next <= usize::MAX,
        spec_first_listed(asked_at, next as nat, listed),
        0 <= place <= listed.len(),
        forall|i: int|
            place <= i < listed.len() ==> asked_at[#[trigger] listed[i] as int] < asked_at[next],
        place > 0 ==> asked_at[listed[place - 1] as int] >= asked_at[next],
    ensures
        ({
            let longer = listed.insert(place, next as usize);
            &&& place < MOST_LISTED && longer.len() <= MOST_LISTED ==> spec_first_listed(
                asked_at,
                next as nat + 1,
                longer,
            )
            &&& place < MOST_LISTED && longer.len() > MOST_LISTED ==> spec_first_listed(
                asked_at,
                next as nat + 1,
                longer.drop_last(),
            )
            &&& place >= MOST_LISTED ==> spec_first_listed(asked_at, next as nat + 1, listed)
        }),
{
    let count = next as nat;
    let longer = listed.insert(place, next as usize);
    // Those before the place are as new or newer, since the last of them is.
    assert forall|i: int| 0 <= i < place implies asked_at[#[trigger] listed[i] as int]
        >= asked_at[next] by {
        let last = listed[place - 1] as int;
        let one = listed[i] as int;
        if asked_at[one] < asked_at[next] {
            lemma_ahead_in_order(asked_at, last, one, count);
        }
    }
    // The place of the new one.
    lemma_ahead_below(asked_at, next, count);
    if place > 0 {
        lemma_ahead_in_order(asked_at, listed[place - 1] as int, next, count);
    }
    if place < listed.len() {
        lemma_ahead_in_order(asked_at, next, listed[place] as int, count + 1);
    }
}

/// KN-13. What the clauses of [`newest`] say by the times follows from the
/// places.
proof fn lemma_first_listed(asked_at: Seq<u64>, listed: Seq<usize>)
    requires
        asked_at.len() <= usize::MAX,
        spec_first_listed(asked_at, asked_at.len(), listed),
    ensures
        forall|i: int, j: int|
            0 <= i < j < listed.len() ==> spec_goes_before(
                asked_at,
                (#[trigger] listed[i]) as int,
                (#[trigger] listed[j]) as int,
            ),
        forall|i: int, out: usize|
            0 <= i < listed.len() && out < asked_at.len() && !#[trigger] listed.contains(out)
                ==> spec_goes_before(asked_at, (#[trigger] listed[i]) as int, out as int),
{
    let count = asked_at.len();
    assert forall|i: int, j: int| 0 <= i < j < listed.len() implies spec_goes_before(
        asked_at,
        (#[trigger] listed[i]) as int,
        (#[trigger] listed[j]) as int,
    ) by {
        if !spec_goes_before(asked_at, listed[i] as int, listed[j] as int) && listed[i]
            != listed[j] {
            lemma_ahead_in_order(asked_at, listed[j] as int, listed[i] as int, count);
        }
    }
    assert forall|i: int, out: usize|
        0 <= i < listed.len() && out < asked_at.len() && !#[trigger] listed.contains(
            out,
        ) implies spec_goes_before(asked_at, (#[trigger] listed[i]) as int, out as int) by {
        if !spec_goes_before(asked_at, listed[i] as int, out as int) {
            lemma_ahead_in_order(asked_at, out as int, listed[i] as int, count);
            let place = spec_ahead(asked_at, out as int, count) as int;
            let there = listed[place];
            if spec_goes_before(asked_at, there as int, out as int) {
                lemma_ahead_in_order(asked_at, there as int, out as int, count);
            } else {
                lemma_ahead_in_order(asked_at, out as int, there as int, count);
            }
        }
    }
}

/// What one more person on a list adds.
proof fn lemma_added_push(seen: Seq<u64>, asking: Seq<u64>, person: u64)
    ensures
        spec_added(seen, asking.push(person)) == if spec_added(seen, asking).contains(person) {
            spec_added(seen, asking)
        } else {
            spec_added(seen, asking).push(person)
        },
{
    assert(asking.push(person).drop_last() =~= asking);
}

/// Who is seen after the people of a list were added: those before, in their
/// places, and those of the list, and nobody else.
proof fn lemma_added(seen: Seq<u64>, asking: Seq<u64>)
    ensures
        ({
            let all = spec_added(seen, asking);
            &&& seen.is_prefix_of(all)
            &&& all.len() <= seen.len() + asking.len()
            &&& forall|k: int| 0 <= k < asking.len() ==> all.contains(#[trigger] asking[k])
            &&& forall|k: int|
                0 <= k < all.len() ==> seen.contains(#[trigger] all[k]) || asking.contains(all[k])
            &&& spec_somebody_new(seen, asking) <==> all.len() > seen.len()
            &&& !spec_somebody_new(seen, asking) ==> all == seen
            &&& seen.no_duplicates() ==> all.no_duplicates()
        }),
    decreases asking.len(),
{
    let all = spec_added(seen, asking);
    if asking.len() > 0 {
        let front = asking.drop_last();
        let last = asking.last();
        let before = spec_added(seen, front);
        lemma_added(seen, front);
        assert forall|k: int| 0 <= k < asking.len() implies all.contains(#[trigger] asking[k]) by {
            if k < front.len() {
                let i = before.index_of(front[k]);
                assert(all[i] == asking[k]);
            } else if !before.contains(last) {
                assert(all[before.len() as int] == last);
            }
        }
    }
}

/// KN-8. Taking a list as seen does what `spec_takes_in` says.
proof fn lemma_takes_in(seen: Seq<u64>, asking: Seq<u64>)
    ensures
        spec_takes_in(seen, asking, spec_remembered(seen, asking)),
{
    lemma_added(seen, asking);
}

/// A list and then another add what the two in a row do.
proof fn lemma_added_in_two(seen: Seq<u64>, one: Seq<u64>, other: Seq<u64>)
    ensures
        spec_added(seen, one + other) == spec_added(spec_added(seen, one), other),
    decreases other.len(),
{
    if other.len() > 0 {
        assert((one + other).drop_last() =~= one + other.drop_last());
        lemma_added_in_two(seen, one, other.drop_last());
    }
}

/// People of whom none was seen and none is named twice are all added, in
/// their order.
proof fn lemma_added_new(seen: Seq<u64>, asking: Seq<u64>)
    requires
        asking.no_duplicates(),
        forall|k: int| 0 <= k < asking.len() ==> !seen.contains(#[trigger] asking[k]),
    ensures
        spec_added(seen, asking) == seen + asking,
    decreases asking.len(),
{
    if asking.len() > 0 {
        let front = asking.drop_last();
        lemma_added_new(seen, front);
    }
}

/// People who are all different and all among others are no more than these.
proof fn lemma_no_more_than(some: Seq<u64>, people: Seq<u64>)
    requires
        some.no_duplicates(),
        forall|k: int| 0 <= k < some.len() ==> people.contains(#[trigger] some[k]),
    ensures
        some.len() <= people.len(),
{
    some.unique_seq_to_set();
    people.lemma_cardinality_of_set();
    vstd::set_lib::lemma_len_subset(some.to_set(), people.to_set());
}

/// KN-7, KN-8. While no more than 2000 different people ask, those seen stay in
/// their places, all different and all of them people who asked, and each
/// notification comes with one more of them.
proof fn lemma_seen_among(watch: WatchModel, events: Seq<WatchEvent>, people: Seq<u64>)
    requires
        people.len() <= 2000,
        watch.seen.no_duplicates(),
        forall|k: int| 0 <= k < watch.seen.len() ==> people.contains(#[trigger] watch.seen[k]),
        forall|i: int, k: int|
            0 <= i < events.len() && 0 <= k < spec_list(events[i]).len() ==> people.contains(
                #[trigger] spec_list(events[i])[k],
            ),
    ensures
        ({
            let seen = spec_after(watch, events).seen;
            &&& watch.seen.is_prefix_of(seen)
            &&& seen.no_duplicates()
            &&& forall|k: int| 0 <= k < seen.len() ==> people.contains(#[trigger] seen[k])
            &&& watch.seen.len() + spec_times_told(watch, events) <= seen.len()
        }),
    decreases events.len(),
{
    if events.len() > 0 {
        let before = spec_after(watch, events.drop_last());
        let list = spec_list(events.last());
        lemma_seen_among(watch, events.drop_last(), people);
        lemma_added(before.seen, list);
        let all = spec_added(before.seen, list);
        lemma_no_more_than(all, people);
    }
}

/// KN-7. The notifications of a run, and one if it began after one, are at most
/// the looks, and one if the user is still to look at its end.
proof fn lemma_told_and_looked(watch: WatchModel, events: Seq<WatchEvent>)
    ensures
        spec_times_told(watch, events) + if watch.stage is Told {
            1int
        } else {
            0int
        } <= spec_times_looked(events) + if spec_after(watch, events).stage is Told {
            1int
        } else {
            0int
        },
    decreases events.len(),
{
    if events.len() > 0 {
        lemma_told_and_looked(watch, events.drop_last());
    }
}

/// KN-7. A run of lists outside quiet: one notification from the first list
/// with somebody new on, and until then the watch stays as it was.
proof fn lemma_told_over_lists(watch: WatchModel, lists: Seq<Seq<u64>>)
    requires
        watch.stage is Listening,
    ensures
        ({
            let events = Seq::new(lists.len(), |i: int| WatchEvent::Heard(lists[i], false, false));
            let somebody_new = exists|i: int, k: int|
                0 <= i < lists.len() && 0 <= k < lists[i].len() && !watch.seen.contains(
                    #[trigger] lists[i][k],
                );
            &&& somebody_new ==> spec_times_told(watch, events) == 1 && spec_after(
                watch,
                events,
            ).stage is Told
            &&& !somebody_new ==> spec_times_told(watch, events) == 0 && spec_after(watch, events)
                == watch
        }),
    decreases lists.len(),
{
    let events = Seq::new(lists.len(), |i: int| WatchEvent::Heard(lists[i], false, false));
    if lists.len() > 0 {
        let front = lists.drop_last();
        let last = lists.last();
        assert(events.drop_last() =~= Seq::new(
            front.len(),
            |i: int| WatchEvent::Heard(front[i], false, false),
        ));
        lemma_told_over_lists(watch, front);
        if exists|i: int, k: int|
            0 <= i < front.len() && 0 <= k < front[i].len() && !watch.seen.contains(
                #[trigger] front[i][k],
            ) {
            let (i, k) = choose|i: int, k: int|
                0 <= i < front.len() && 0 <= k < front[i].len() && !watch.seen.contains(
                    #[trigger] front[i][k],
                );
        } else if spec_somebody_new(watch.seen, last) {
            let k = choose|k: int| 0 <= k < last.len() && !watch.seen.contains(#[trigger] last[k]);
        } else {
            assert forall|i: int, k: int|
                0 <= i < lists.len() && 0 <= k < lists[i].len() implies watch.seen.contains(
                #[trigger] lists[i][k],
            ) by {
                if i < front.len() {
                    assert(watch.seen.contains(front[i][k]));
                }
            }
            lemma_added(watch.seen, last);
        }
    }
}

/// KN-7, KN-9. Lists in quiet, lists of starts and looks leave a watch
/// listening, and somebody who was on none of them new.
proof fn lemma_quiet_keeps_listening(watch: WatchModel, events: Seq<WatchEvent>, person: u64)
    requires
        watch.stage is Listening,
        !watch.seen.contains(person),
        forall|i: int|
            0 <= i < events.len() ==> !spec_list(#[trigger] events[i]).contains(person) && (
            events[i] matches WatchEvent::Heard(_, quiet, start) ==> quiet || start),
    ensures
        spec_times_told(watch, events) == 0,
        spec_after(watch, events).stage is Listening,
        !spec_after(watch, events).seen.contains(person),
    decreases events.len(),
{
    if events.len() > 0 {
        let front = events.drop_last();
        lemma_quiet_keeps_listening(watch, front, person);
        let before = spec_after(watch, front);
        lemma_takes_in(before.seen, spec_list(events.last()));
    }
}

/// KN-7, KN-8. From a new watch on, no more notifications than people.
proof fn lemma_told_at_most_once_each(events: Seq<WatchEvent>, people: Seq<u64>)
    requires
        people.len() <= 2000,
        forall|i: int, k: int|
            0 <= i < events.len() && 0 <= k < spec_list(events[i]).len() ==> people.contains(
                #[trigger] spec_list(events[i])[k],
            ),
    ensures
        spec_times_told(WatchModel { stage: Stage::Listening, seen: Seq::empty() }, events)
            <= people.len(),
{
    let new = WatchModel { stage: Stage::Listening, seen: Seq::empty() };
    lemma_seen_among(new, events, people);
    lemma_no_more_than(spec_after(new, events).seen, people);
}

/// KN-8. A run of lists with nobody new on them leaves a listening watch as it
/// was, and tells nothing.
proof fn lemma_nobody_new_in_a_run(watch: WatchModel, events: Seq<WatchEvent>)
    requires
        watch.stage is Listening,
        forall|i: int, k: int|
            0 <= i < events.len() && 0 <= k < spec_list(events[i]).len() ==> watch.seen.contains(
                #[trigger] spec_list(events[i])[k],
            ),
    ensures
        spec_after(watch, events) == watch,
        spec_times_told(watch, events) == 0,
    decreases events.len(),
{
    if events.len() > 0 {
        let before = events.drop_last();
        lemma_nobody_new_in_a_run(watch, before);
        let list = spec_list(events.last());
        lemma_takes_in(watch.seen, list);
    }
}

/// KN-8. A run of lists that are no longer than `most`, which is 2000 or more,
/// leaves no more than that remembered.
proof fn lemma_watch_stays_small(watch: WatchModel, events: Seq<WatchEvent>, most: nat)
    requires
        2000 <= most,
        watch.seen.len() <= most,
        forall|i: int|
            0 <= i < events.len() ==> spec_list(#[trigger] events[i]).len() <= most,
    ensures
        spec_after(watch, events).seen.len() <= most,
    decreases events.len(),
{
    if events.len() > 0 {
        let before = events.drop_last();
        lemma_watch_stays_small(watch, before, most);
        lemma_takes_in(spec_after(watch, before).seen, spec_list(events.last()));
    }
}

/// KN-8. People as numbers in a row: a list of some who were seen, up to the
/// last of them, and of the ones after.
proof fn lemma_people_in_a_row(first: int, from: int, last: int, to: int)
    requires
        0 <= first <= from <= last <= to <= 3000,
    ensures
        ({
            let people = |from: int, to: int|
                Seq::new((to - from) as nat, |k: int| (from + k) as u64);
            spec_remembered(people(first, last), people(from, to)) == if to > last && to - first
                > 2000 {
                people(from, to)
            } else {
                people(first, to)
            }
        }),
{
    let people = |from: int, to: int| Seq::new((to - from) as nat, |k: int| (from + k) as u64);
    let seen = people(first, last);
    let asking = people(from, to);
    let back = people(from, last);
    let new = people(last, to);
    assert(asking =~= back + new);
    lemma_added_in_two(seen, back, new);
    assert forall|k: int| 0 <= k < back.len() implies seen.contains(#[trigger] back[k]) by {
        assert(seen[from - first + k] == back[k]);
    }
    lemma_added(seen, back);
    lemma_added_new(seen, new);
}

/// One more day's list with nobody new on it.
proof fn lemma_nobody_new(seen: Seq<u64>, asking: Seq<u64>)
    requires
        forall|k: int| 0 <= k < asking.len() ==> seen.contains(#[trigger] asking[k]),
    ensures
        spec_remembered(seen, asking) == seen,
        !spec_somebody_new(seen, asking),
{
    lemma_added(seen, asking);
}

/// A list whose last person alone is new.
proof fn lemma_one_new(seen: Seq<u64>, others: Seq<u64>, person: u64)
    requires
        seen.len() < 2000,
        forall|k: int| 0 <= k < others.len() ==> seen.contains(#[trigger] others[k]),
        !seen.contains(person),
    ensures
        spec_remembered(seen, others.push(person)) == seen.push(person),
        spec_somebody_new(seen, others.push(person)),
{
    lemma_added(seen, others);
    lemma_added_push(seen, others, person);
}

/// Whether the call at `count` leads from the watch before it to the one after
/// it, and tells what it should.
spec fn spec_called(watch: WatchModel, events: Seq<WatchEvent>, count: int) -> bool {
    let before = spec_after(watch, events.take(count));
    let after = spec_after(watch, events.take(count + 1));
    let told = spec_times_told(watch, events.take(count + 1)) - spec_times_told(
        watch,
        events.take(count),
    );
    match events[count] {
        WatchEvent::Heard(asking, quiet, start) => {
            &&& after == spec_heard(before, asking, quiet, start)
            &&& told == if spec_tells(before, asking, quiet, start) {
                1int
            } else {
                0int
            }
        },
        WatchEvent::Looked(asking) => after == spec_looked(before, asking) && told == 0,
    }
}

/// Each call of a run does so.
proof fn lemma_one_more_call(watch: WatchModel, events: Seq<WatchEvent>, count: int)
    requires
        0 <= count < events.len(),
    ensures
        spec_called(watch, events, count),
{
    assert(events.take(count + 1).drop_last() =~= events.take(count));
}

/// What cleaning does to one more character.
broadcast proof fn lemma_one_line_push(text: Seq<char>, c: char)
    ensures
        #[trigger] spec_one_line(text.push(c)) == if spec_reorders(c) {
            spec_one_line(text)
        } else if spec_breaks(c) {
            spec_one_line(text).push(' ')
        } else {
            spec_one_line(text).push(c)
        },
{
    assert(text.push(c).drop_last() =~= text);
}

/// What cleaning does to a text and then another.
proof fn lemma_one_line_joins(one: Seq<char>, other: Seq<char>)
    ensures
        spec_one_line(one + other) == spec_one_line(one) + spec_one_line(other),
    decreases other.len(),
{
    if other.len() > 0 {
        let front = other.drop_last();
        assert((one + other).drop_last() =~= one + front);
        lemma_one_line_joins(one, front);
    }
}

/// What cleaning leaves is no longer than the text, holds nothing that
/// reorders text or breaks a line, and is blank exactly when the text holds
/// nothing but blanks and what cleaning takes.
proof fn lemma_one_line(text: Seq<char>)
    ensures
        ({
            let line = spec_one_line(text);
            &&& line.len() <= text.len()
            &&& forall|k: int|
                0 <= k < line.len() ==> !spec_reorders(#[trigger] line[k]) && !spec_breaks(line[k])
            &&& (forall|k: int| 0 <= k < line.len() ==> is_white_space(#[trigger] line[k])) <==> (
            forall|k: int|
                0 <= k < text.len() ==> is_white_space(#[trigger] text[k]) || spec_reorders(text[k])
                    || spec_breaks(text[k]))
        }),
    decreases text.len(),
{
    if text.len() > 0 {
        let front = text.drop_last();
        let before = spec_one_line(front);
        let line = spec_one_line(text);
        let c = text.last();
        lemma_one_line(front);
        let gone = |text: Seq<char>|
            forall|k: int|
                0 <= k < text.len() ==> is_white_space(#[trigger] text[k]) || spec_reorders(text[k])
                    || spec_breaks(text[k]);
        let blank = |line: Seq<char>|
            forall|k: int| 0 <= k < line.len() ==> is_white_space(#[trigger] line[k]);
        assert(gone(text) <==> gone(front) && (is_white_space(c) || spec_reorders(c)
            || spec_breaks(c))) by {
            if !gone(text) && gone(front) {
                let k = choose|k: int|
                    0 <= k < text.len() && !(is_white_space(#[trigger] text[k]) || spec_reorders(
                        text[k],
                    ) || spec_breaks(text[k]));
                if k < front.len() {
                    assert(front[k] == text[k]);
                }
            }
        }
        if !spec_reorders(c) {
            let kept = line.last();
            assert(blank(line) <==> blank(before) && is_white_space(kept)) by {
                if blank(line) {
                    assert forall|k: int| 0 <= k < before.len() implies is_white_space(
                        #[trigger] before[k],
                    ) by {
                        assert(before[k] == line[k]);
                    }
                }
            }
        }
    }
}

/// A text without anything that reorders text or breaks a line stays as it is.
proof fn lemma_one_line_stays(text: Seq<char>)
    requires
        forall|k: int|
            0 <= k < text.len() ==> !spec_reorders(#[trigger] text[k]) && !spec_breaks(text[k]),
    ensures
        spec_one_line(text) == text,
    decreases text.len(),
{
    if text.len() > 0 {
        let front = text.drop_last();
        lemma_one_line_stays(front);
    }
}

/// Of a text of nothing but what reorders text nothing is left.
proof fn lemma_one_line_drops(text: Seq<char>)
    requires
        forall|k: int| 0 <= k < text.len() ==> spec_reorders(#[trigger] text[k]),
    ensures
        spec_one_line(text) == Seq::<char>::empty(),
    decreases text.len(),
{
    if text.len() > 0 {
        let front = text.drop_last();
        lemma_one_line_drops(front);
    }
}

/// KN-10. Nothing is drawn of a reason exactly when it holds nothing but blanks
/// and what cleaning takes.
proof fn lemma_nothing_to_draw(text: Seq<char>)
    ensures
        spec_shown(text) is None <==> forall|k: int|
            0 <= k < text.len() ==> is_white_space(#[trigger] text[k]) || spec_reorders(text[k])
                || spec_breaks(text[k]),
{
    lemma_one_line(text);
    let at = lemma_trimmed(spec_one_line(text));
}

/// KN-10. What is left of a reason, if anything, is fit to be drawn but for its
/// length, and no longer than the reason.
proof fn lemma_whole_is_plain(text: Seq<char>)
    ensures
        ({
            let whole = spec_trimmed(spec_one_line(text));
            &&& whole.len() <= text.len()
            &&& whole.len() > 0 ==> spec_plain_line(whole)
        }),
{
    lemma_one_line(text);
    let at = lemma_trimmed(spec_one_line(text));
}

/// KN-11. A reason that is fit for one line is left as it is.
proof fn lemma_a_plain_line_stays(text: Seq<char>)
    requires
        spec_plain_line(text),
    ensures
        spec_trimmed(spec_one_line(text)) == text,
{
    lemma_one_line_stays(text);
}

/// KN-11. The first 500 characters of a line without the blanks they end in: a
/// beginning of the line, fit to be drawn.
proof fn lemma_the_first_of_a_line(whole: Seq<char>)
    requires
        spec_plain_line(whole),
        whole.len() > 500,
    ensures
        ({
            let shown = spec_trimmed(whole.subrange(0, 500));
            &&& spec_plain_line(shown)
            &&& shown.len() <= 500
            &&& shown.is_prefix_of(whole)
            &&& forall|k: int| shown.len() <= k < 500 ==> is_white_space(#[trigger] whole[k])
        }),
{
    let first = whole.subrange(0, 500);
    let shown = spec_trimmed(first);
    let at = lemma_trimmed(first);
    assert forall|k: int| shown.len() <= k < 500 implies is_white_space(#[trigger] whole[k]) by {
        assert(first[k] == whole[k]);
    }
}

/// KN-10. The short examples of `lemma_kn10_what_is_drawn_in_values`.
proof fn lemma_short_reasons_drawn()
    ensures
        ({
            let whole = |text: Seq<char>| Some(ShownModel { text, cut: false });
            &&& spec_shown(Seq::empty()) is None
            &&& spec_shown(seq![' ', '\n', '\u{0}', '\u{202e}', '\u{2029}', '\u{3000}']) is None
            &&& spec_shown(seq!['\n', 'h', 'i', '\u{202e}', '!', '\t']) == whole(
                seq!['h', 'i', '!'],
            )
            &&& spec_shown(seq!['a', '\r', '\n', 'b']) == whole(seq!['a', ' ', ' ', 'b'])
            &&& spec_shown(seq!['a', '\u{2028}', 'b', '\u{85}', 'c']) == whole(
                seq!['a', ' ', 'b', ' ', 'c'],
            )
            &&& spec_shown(seq!['\u{1f469}', '\u{200d}', '\u{1f4bb}']) == whole(
                seq!['\u{1f469}', '\u{200d}', '\u{1f4bb}'],
            )
            &&& spec_shown(seq!['a', '\u{a0}', 'b', '\u{206a}']) == whole(
                seq!['a', '\u{a0}', 'b', '\u{206a}'],
            )
        }),
{
    broadcast use lemma_one_line_push;

    let none = Seq::<char>::empty();
    let nothing = none.push(' ').push('\n').push('\u{0}').push('\u{202e}').push('\u{2029}').push(
        '\u{3000}',
    );
    assert(nothing =~= seq![' ', '\n', '\u{0}', '\u{202e}', '\u{2029}', '\u{3000}']);
    lemma_trimmed_to_nothing(spec_one_line(nothing));
    let hi = none.push('\n').push('h').push('i').push('\u{202e}').push('!').push('\t');
    assert(hi =~= seq!['\n', 'h', 'i', '\u{202e}', '!', '\t']);
    assert(spec_one_line(hi).subrange(1, 4) =~= seq!['h', 'i', '!']);
    lemma_trimmed_is(spec_one_line(hi), seq!['h', 'i', '!'], 1);
    let two = none.push('a').push('\r').push('\n').push('b');
    assert(two =~= seq!['a', '\r', '\n', 'b']);
    assert(spec_one_line(two) =~= seq!['a', ' ', ' ', 'b']);
    let three = none.push('a').push('\u{2028}').push('b').push('\u{85}').push('c');
    assert(three =~= seq!['a', '\u{2028}', 'b', '\u{85}', 'c']);
    assert(spec_one_line(three) =~= seq!['a', ' ', 'b', ' ', 'c']);
    lemma_a_plain_line_stays(seq!['\u{1f469}', '\u{200d}', '\u{1f4bb}']);
    lemma_a_plain_line_stays(seq!['a', '\u{a0}', 'b', '\u{206a}']);
}

} // verus!
