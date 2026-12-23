// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Asking to join a room: when an account may ask, what is sent, what became
//! of a request, and which requests of others are listed and told of.
//!
//! Component 144 of [verification.md](../../../docs/verification.md),
//! "Asking to join", properties KN-1 to KN-12 (D740, D741, D742).
//!
//! - [`way_in`] says what a window offers for a room, or does next: open it,
//!   show its invitation, wait, try to join, or open the question that asks;
//! - [`knock_step`] says what asking leads to, from the account's membership
//!   at the moment the request would be sent: a refusal, the question first,
//!   or a [`KnockPermit`], which names the room, holds the reason, and which
//!   the call that sends the request takes by value;
//! - [`outcome`] says what a change of the account's own membership means for
//!   its request;
//! - [`answerable`] says whether somebody's request is listed for an account:
//!   only where that account could do something about it;
//! - [`Watch`] says when the desktop is told that somebody asks: once a room
//!   until the user has looked;
//! - [`shown_reason`] says what is drawn of a reason a stranger wrote.
//!
//! Rooms and people are the shell's interned keys, never Matrix identifiers.
use crate::membership::JoinRule;
use crate::moderation::{Needs, Own, Person};
#[cfg(verus_only)]
use crate::moderation::{Act, Asked, Power, spec_act_refusal, spec_act_step};
use crate::room_list::Membership;
use vstd::prelude::*;
#[cfg(verus_only)]
use vstd::std_specs::char::is_white_space;

verus! {

/// KN-2, KN-4, KN-11. The most characters of a reason, sent or shown (D740,
/// D742, proposed). A character is a Unicode code point.
pub const MOST_REASON_CHARS: usize = 500;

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
    by_self: bool,
) -> Option<Outcome> {
    if before != Some(Membership::Knocked) {
        None
    } else {
        match now {
            Some(Membership::Invited) => Some(Outcome::LetIn),
            Some(Membership::Joined) => Some(Outcome::Joined),
            Some(Membership::Left) => if by_self {
                Some(Outcome::Withdrawn)
            } else {
                Some(Outcome::TurnedDown)
            },
            Some(Membership::Banned) => Some(Outcome::Banned),
            Some(Membership::Knocked) | None => None,
        }
    }
}

/// KN-6. Whether a request of a person is listed for an account: they are
/// asking to join, and moderation refuses the account not every one of
/// letting them in, turning them down and banning them.
pub closed spec fn spec_answerable(own: Own, needs: Needs, person: Person) -> bool {
    &&& person.membership == Some(Membership::Knocked)
    &&& {
        ||| spec_act_refusal(Act::Invite, own, needs, person) is None
        ||| spec_act_refusal(Act::Remove, own, needs, person) is None
        ||| spec_act_refusal(Act::Ban, own, needs, person) is None
    }
}

/// KN-7. Whether somebody asks who was not seen.
pub closed spec fn spec_somebody_new(seen: Seq<u64>, asking: Seq<u64>) -> bool {
    exists|k: int| 0 <= k < asking.len() && !seen.contains(#[trigger] asking[k])
}

/// KN-7. Whether a list of who asks brings a notification.
pub closed spec fn spec_tells(watch: WatchModel, asking: Seq<u64>, quiet: bool) -> bool {
    watch.stage is Listening && !quiet && spec_somebody_new(watch.seen, asking)
}

/// KN-7, KN-8. The watch after a list of who asks. The first one is taken as
/// seen. After that a list changes something only while nothing was told and
/// when it brings somebody new: in quiet it is taken as seen, and otherwise
/// the user is told.
pub closed spec fn spec_heard(watch: WatchModel, asking: Seq<u64>, quiet: bool) -> WatchModel {
    if watch.stage is First {
        WatchModel { stage: Stage::Listening, seen: asking }
    } else if watch.stage is Told || !spec_somebody_new(watch.seen, asking) {
        watch
    } else if quiet {
        WatchModel { stage: Stage::Listening, seen: asking }
    } else {
        WatchModel { stage: Stage::Told, seen: watch.seen }
    }
}

/// KN-9. The watch after the user looked at the requests: what they saw is
/// seen, and the next new person is told of again. A watch that has not had
/// its first list yet still waits for it.
pub closed spec fn spec_looked(watch: WatchModel, asking: Seq<u64>) -> WatchModel {
    WatchModel {
        stage: if watch.stage is First {
            Stage::First
        } else {
            Stage::Listening
        },
        seen: asking,
    }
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
        let _ = self.room;
        0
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
        let _ = &self.reason;
        None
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
}

/// Where a [`Watch`] stands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// The first list has not come.
    First,
    /// Nothing was told since the user last looked: the next new person is.
    Listening,
    /// The user was told, and has not looked since.
    Told,
}

/// A [`Watch`] as the specification reads it.
pub ghost struct WatchModel {
    /// Where it stands.
    pub stage: Stage,
    /// The people who count as seen: one of the lists the watch was handed,
    /// as it was handed, or nobody.
    pub seen: Seq<u64>,
}

/// Decides when the desktop is told that somebody asks to join a room; one for
/// each account and room, for as long as kyubi runs. Every value of its fields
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
    let _ = (rule, membership, join_refused);
    WayIn::Barred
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
    let _ = (room, membership, reason, confirmed);
    KnockStep::Refuse(Refusal::Banned)
}

/// Says what a change of the account's own membership of a room means for its
/// request to join. `before` and `now` are the memberships its client had and
/// has, `None` where the client has no such room; `by_self` is whether the
/// account itself is the sender of the event that made the change, on whatever
/// device.
///
/// - KN-5: only a change away from a request says anything. An invitation says
///   the account was let in; being in the room, that it is; being out of it,
///   that it withdrew when it did so itself, and that it was turned down
///   otherwise; and a ban, that it was banned. A room the client no longer has
///   says nothing.
/// - KN-12: the function has no precondition and never panics.
pub fn outcome(before: Option<Membership>, now: Option<Membership>, by_self: bool) -> (said: Option<
    Outcome,
>)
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
        ) && !by_self,
        said == Some(Outcome::Withdrawn) <==> before == Some(Membership::Knocked) && now == Some(
            Membership::Left,
        ) && by_self,
        said == Some(Outcome::Banned) <==> before == Some(Membership::Knocked) && now == Some(
            Membership::Banned,
        ),
        said is None <==> before != Some(Membership::Knocked) || now is None || now == Some(
            Membership::Knocked,
        ),
{
    let _ = (before, now, by_self);
    None
}

/// Decides whether a person's request to join a room is listed for an account:
/// in the inbox, in the members view, in the count and for the notification.
/// `own`, `needs` and `person` are what [`act_step`] is given for the same
/// account, room and person.
///
/// - KN-6: exactly when the person is asking to join and moderation would let
///   the account invite, remove or ban them. In numbers: the account has
///   joined, the person is not the account, and either its power reaches an
///   invitation, or the person is no creator, has less power than it, and its
///   power reaches a removal or a ban.
/// - KN-12: the function has no precondition and never panics.
///
/// [`act_step`]: crate::moderation::act_step
pub fn answerable(own: Own, needs: Needs, person: Person) -> (listed: bool)
    ensures
        listed == spec_answerable(own, needs, person),
        // KN-6.
        listed <==> {
            &&& person.membership == Some(Membership::Knocked)
            &&& own.joined && !person.own
            &&& {
                ||| own.power is Creator
                ||| own.power is Level && own.power->Level_0 >= needs.invite
                ||| {
                    &&& own.power is Level && person.power is Level
                    &&& person.power->Level_0 < own.power->Level_0
                    &&& own.power->Level_0 >= needs.kick || own.power->Level_0 >= needs.ban
                }
            }
        },
{
    let _ = (own, needs, person);
    false
}

impl Watch {
    /// A watch that waits for its first list, as when kyubi starts.
    ///
    /// KN-9.
    #[expect(
        clippy::new_without_default,
        reason = "the shell makes one for each account and room, and asks for it by name"
    )]
    pub fn new() -> (watch: Watch)
        ensures
            watch@.stage is First,
            watch@.seen.len() == 0,
    {
        Watch { stage: Stage::Told, seen: Vec::new() }
    }

    /// Takes the list of who asks to join now, and says whether to notify.
    /// `quiet` is whether a mute, quiet hours, "do not disturb" or
    /// notifications that are off hold the notification back at this moment.
    ///
    /// - KN-7: notifies exactly when this is not the first list, it is not
    ///   quiet, nothing was told since the user last looked, and somebody asks
    ///   who was not seen.
    /// - KN-8: the first list is taken as seen. Later, who was not seen counts
    ///   as seen once they came while it was quiet; then the list takes the
    ///   place of the one before. No other list changes who was seen, and none
    ///   changes anything once the user was told. So the watch holds one of the
    ///   lists it was handed and never more.
    /// - KN-12: the function has no precondition and never panics.
    pub fn heard(&mut self, asking: &[u64], quiet: bool) -> (notify: bool)
        ensures
            notify == spec_tells(old(self)@, asking@, quiet),
            final(self)@ == spec_heard(old(self)@, asking@, quiet),
            // KN-7.
            notify <==> old(self)@.stage == Stage::Listening && !quiet && exists|k: int|
                0 <= k < asking@.len() && !old(self)@.seen.contains(#[trigger] asking@[k]),
            final(self)@.stage is Told <==> notify || old(self)@.stage is Told,
            !(final(self)@.stage is First),
            // KN-8.
            old(self)@.stage is First ==> final(self)@.seen == asking@,
            old(self)@.stage is Told || !quiet && old(self)@.stage is Listening
                ==> final(self)@.seen == old(self)@.seen,
            (forall|k: int|
                0 <= k < asking@.len() ==> old(self)@.seen.contains(#[trigger] asking@[k])) && !(
            old(self)@.stage is First) ==> final(self)@.seen == old(self)@.seen,
            old(self)@.stage is Listening && quiet && !(final(self)@.seen == old(self)@.seen)
                ==> final(self)@.seen == asking@,
            old(self)@.stage is Listening && quiet ==> forall|k: int|
                0 <= k < asking@.len() ==> final(self)@.seen.contains(#[trigger] asking@[k]),
    {
        let _ = (self.stage, asking, quiet);
        self.seen.clear();
        false
    }

    /// Takes that the user looked at the room's requests, with the list they
    /// saw.
    ///
    /// - KN-9: exactly those on the list count as seen, and the next new person
    ///   is told of again. A look before the first list leaves the watch
    ///   waiting for it.
    /// - KN-12: the function has no precondition and never panics.
    pub fn looked(&mut self, asking: &[u64])
        ensures
            final(self)@ == spec_looked(old(self)@, asking@),
            // KN-9.
            final(self)@.seen == asking@,
            final(self)@.stage is First <==> old(self)@.stage is First,
            final(self)@.stage is Listening <==> !(old(self)@.stage is First),
    {
        let _ = asking;
        self.seen.clear();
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
    let _ = text;
    None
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
}

/// KN-5. Who made the change matters only to a request that ended with the
/// account out of the room, and there it tells a withdrawal from an answer;
/// what is not a change says nothing; and a request is answered once: the
/// change after an answer says nothing, whatever it is.
pub proof fn lemma_kn5_a_request_is_answered_once(
    before: Option<Membership>,
    now: Option<Membership>,
    next: Option<Membership>,
    by_self: bool,
    next_by_self: bool,
)
    ensures
        spec_outcome(before, now, true) != spec_outcome(before, now, false) <==> before == Some(
            Membership::Knocked,
        ) && now == Some(Membership::Left),
        spec_outcome(now, now, by_self) is None,
        spec_outcome(before, now, by_self) is Some ==> spec_outcome(now, next, next_by_self)
            is None,
        spec_outcome(before, now, false) != Some(Outcome::Withdrawn),
        spec_outcome(before, now, true) != Some(Outcome::TurnedDown),
{
}

/// KN-6. A request that is listed can be answered: of letting in, turning down
/// and banning, there is one that moderation's step does not refuse when it is
/// asked for by itself. And with none of the three allowed it is not listed.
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
            let step = |act: Act| spec_act_step(room, user, act, own, needs, person, asked);
            &&& spec_answerable(own, needs, person) ==> !(step(Act::Invite) is Refuse) || !(step(
                Act::Remove,
            ) is Refuse) || !(step(Act::Ban) is Refuse)
            &&& !spec_answerable(own, needs, person) ==> spec_act_refusal(
                Act::Invite,
                own,
                needs,
                person,
            ) is Some && spec_act_refusal(Act::Remove, own, needs, person) is Some
                && spec_act_refusal(Act::Ban, own, needs, person) is Some
        }),
{
}

/// KN-6. Who is told, in numbers. Where anyone may invite, every member is
/// told; where an invitation takes 50, a member at 0 is not and a moderator at
/// 50 is; a moderator who may not invite is told for the removal or the ban,
/// but not about somebody who has their own power; and nobody is told who has
/// left, about themselves, or about somebody who no longer asks.
pub proof fn lemma_kn6_who_is_told_in_values()
    ensures
        ({
            let own = |level: i64| Own { joined: true, power: Power::Level(level) };
            let needs = |invite: i64, kick: i64, ban: i64|
                Needs { invite, kick, ban, power_levels: 100 };
            let asking = |level: i64|
                Person {
                    own: false,
                    membership: Some(Membership::Knocked),
                    power: Power::Level(level),
                    listed: false,
                };
            let creator = Person { power: Power::Creator, ..asking(0) };
            &&& spec_answerable(own(0), needs(0, 50, 50), asking(0))
            &&& !spec_answerable(own(0), needs(50, 50, 50), asking(0))
            &&& !spec_answerable(own(49), needs(50, 50, 50), asking(0))
            &&& spec_answerable(own(50), needs(50, 50, 50), asking(0))
            &&& spec_answerable(own(50), needs(100, 50, 100), asking(0))
            &&& spec_answerable(own(50), needs(100, 100, 50), asking(0))
            &&& !spec_answerable(own(50), needs(100, 100, 100), asking(0))
            &&& spec_answerable(own(50), needs(100, 50, 50), asking(49))
            &&& !spec_answerable(own(50), needs(100, 50, 50), asking(50))
            &&& spec_answerable(own(50), needs(50, 50, 50), asking(50))
            &&& !spec_answerable(own(50), needs(100, 50, 50), creator)
            &&& spec_answerable(own(50), needs(50, 50, 50), creator)
            &&& spec_answerable(
                Own { joined: true, power: Power::Creator },
                needs(100, 100, 100),
                asking(0),
            )
            &&& !spec_answerable(
                Own { joined: false, power: Power::Creator },
                needs(0, 0, 0),
                asking(0),
            )
            &&& !spec_answerable(own(100), needs(0, 0, 0), Person { own: true, ..asking(0) })
            &&& !spec_answerable(
                own(100),
                needs(0, 0, 0),
                Person { membership: Some(Membership::Invited), ..asking(0) },
            )
            &&& !spec_answerable(own(100), needs(0, 0, 0), Person { membership: None, ..asking(0) })
        }),
{
}

/// What a [`Watch`] is told, for the statements over a run of calls.
pub ghost enum WatchEvent {
    /// [`Watch::heard`]: who asks, and whether it was quiet.
    Heard(Seq<u64>, bool),
    /// [`Watch::looked`]: who the user saw asking.
    Looked(Seq<u64>),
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
            WatchEvent::Heard(asking, quiet) => spec_heard(before, asking, quiet),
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
            WatchEvent::Heard(asking, quiet) => if spec_tells(before, asking, quiet) {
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
                Seq::new(lists.len(), |i: int| WatchEvent::Heard(lists[i], false)),
            );
            let somebody_new = exists|i: int, k: int|
                0 <= i < lists.len() && 0 <= k < lists[i].len() && !watch.seen.contains(
                    #[trigger] lists[i][k],
                );
            &&& somebody_new ==> told == 1
            &&& !somebody_new ==> told == 0
        }),
{
}

/// KN-7. Quiet does not use the notification up: after any number of lists
/// that came while it was quiet, the first new person after them is told of,
/// where nothing was told before.
pub proof fn lemma_kn7_quiet_does_not_use_it_up(
    watch: WatchModel,
    lists: Seq<Seq<u64>>,
    asking: Seq<u64>,
    person: u64,
)
    requires
        watch.stage is Listening,
        asking.contains(person),
        !watch.seen.contains(person),
        forall|i: int| 0 <= i < lists.len() ==> !(#[trigger] lists[i]).contains(person),
    ensures
        ({
            let quiet = Seq::new(lists.len(), |i: int| WatchEvent::Heard(lists[i], true));
            &&& spec_times_told(watch, quiet) == 0
            &&& spec_times_told(watch, quiet.push(WatchEvent::Heard(asking, false))) == 1
        }),
{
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
        !spec_tells(spec_heard(watch, asking, true), later, false),
{
}

/// KN-8. People who were seen come and go without a word, quiet or not: lists
/// that hold nobody else bring no notification and leave the watch as it was,
/// so one who withdrew and asks again is still seen.
pub proof fn lemma_kn8_coming_back_is_not_new(watch: WatchModel, events: Seq<WatchEvent>)
    requires
        watch.stage is Listening,
        forall|i: int|
            0 <= i < events.len() ==> (#[trigger] events[i] matches WatchEvent::Heard(asking, _)
                && forall|k: int|
                0 <= k < asking.len() ==> watch.seen.contains(#[trigger] asking[k])),
    ensures
        spec_after(watch, events) == watch,
        spec_times_told(watch, events) == 0,
{
}

/// KN-8. The watch stays as small as the lists: when none it was handed is
/// longer than some length, and it held no more before, it holds no more.
pub proof fn lemma_kn8_the_watch_stays_small(watch: WatchModel, events: Seq<WatchEvent>, most: nat)
    requires
        watch.seen.len() <= most,
        forall|i: int|
            0 <= i < events.len() ==> match #[trigger] events[i] {
                WatchEvent::Heard(asking, _) => asking.len() <= most,
                WatchEvent::Looked(asking) => asking.len() <= most,
            },
    ensures
        spec_after(watch, events).seen.len() <= most,
{
}

/// KN-9. What a start finds brings nothing, quiet or not, and also when the
/// user looked before the first list came: whatever they saw then, the first
/// list is taken as seen, and from it on a new person is told of.
pub proof fn lemma_kn9_what_a_start_finds_is_not_told_of(
    looks: Seq<Seq<u64>>,
    first: Seq<u64>,
    quiet: bool,
)
    ensures
        ({
            let start = WatchModel { stage: Stage::First, seen: Seq::empty() };
            let events = Seq::new(looks.len(), |i: int| WatchEvent::Looked(looks[i])).push(
                WatchEvent::Heard(first, quiet),
            );
            &&& spec_times_told(start, events) == 0
            &&& spec_after(start, events) == (WatchModel { stage: Stage::Listening, seen: first })
        }),
{
}

/// KN-9. After a look exactly those who were on the list are seen, whatever
/// was seen or told before: once the first list has come, the next list brings
/// a notification exactly when it is not quiet and somebody is on it whom the
/// user did not see.
pub proof fn lemma_kn9_a_look_starts_over(
    watch: WatchModel,
    looked: Seq<u64>,
    asking: Seq<u64>,
    quiet: bool,
)
    requires
        !(watch.stage is First),
    ensures
        spec_tells(spec_looked(watch, looked), asking, quiet) <==> !quiet && exists|k: int|
            0 <= k < asking.len() && !looked.contains(#[trigger] asking[k]),
{
}

/// KN-7 to KN-9. A day at one room, by example: who waits at the start brings
/// nothing; the second person does, a third does not; the user looks when only
/// the third is left; the third comes back unnoticed; somebody comes in quiet
/// and is not told of after it, while the next one is; and the first, whom the
/// look did not find, would have been new again.
pub proof fn lemma_kn7_a_day_by_example()
    ensures
        ({
            let start = WatchModel { stage: Stage::First, seen: Seq::empty() };
            let day = seq![
                WatchEvent::Heard(seq![1u64], false),
                WatchEvent::Heard(seq![1u64, 2], false),
                WatchEvent::Heard(seq![1u64, 2, 3], false),
                WatchEvent::Heard(seq![3u64], false),
                WatchEvent::Looked(seq![3u64]),
                WatchEvent::Heard(seq![], false),
                WatchEvent::Heard(seq![3u64], false),
                WatchEvent::Heard(seq![3u64, 4], true),
                WatchEvent::Heard(seq![3u64, 4], false),
                WatchEvent::Heard(seq![4u64, 5], false),
            ];
            let told = |count: int| spec_times_told(start, day.take(count));
            &&& told(1) == 0
            &&& told(2) == 1
            &&& told(4) == 1
            &&& told(9) == 1
            &&& told(10) == 2
            &&& spec_times_told(start, day.take(7).push(WatchEvent::Heard(seq![1u64], false))) == 2
        }),
{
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
}

} // verus!
