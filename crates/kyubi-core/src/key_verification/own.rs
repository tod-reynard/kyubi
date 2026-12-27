// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Interactive verification and the user's own accounts: no flow between
//! two of them, and no invite from one to another without a question.
//!
//! Properties KV-13 to KV-17 and KV-23 to KV-25 of component 25 of
//! [verification.md](../../../../docs/verification.md). The rule of the
//! first five is
//! accounts-and-crypto.md's, under *Cross-verifying own accounts*:
//! interactive verification "creates a DM room between A and B that both
//! homeservers see. kyubi never uses it between its own accounts". Two
//! devices of one user verify each other as before: that is how a new
//! device is verified, it runs over to-device messages, and it tells a
//! homeserver nothing about a second account.
//!
//! The shell asks at two places. Before an account asks a user to verify,
//! and before the key query and the direct room that come first, it asks
//! [`request_permit`] with the account's own user ID, the other user's and
//! the user IDs of the user's own accounts, and names itself and the step;
//! each of those steps takes a permit, which is spent for that account and
//! that step alone (KV-17). Before each of the five actions of a flow it asks [`party`] who
//! the flow's other user is, and then [`permits_with`]; the panel asks
//! [`allowed_with`]. With another of the user's accounts a flow takes
//! `Cancel` and nothing else.
//!
//! An invite, and a direct chat, which begins with one, link the two
//! accounts as openly, but the user may want them. So [`reach`] says
//! whether one goes out or the user is asked first, every time (KV-23 to
//! KV-25; D821), and what goes takes a [`ReachPermit`].
//!
//! A user ID is compared byte for byte, as KV-9 compares two and as ruma
//! compares a `UserId`. The list is to hold every account kyubi holds, those
//! of other profiles too (D821); that it does is the caller's. A list that
//! could not be read is `None`: a verification is then refused with every
//! user but the account's own, as KV-9 refuses under a setting that could
//! not be read, and an invite to any of them is asked about.
use super::{ActionSet, FlowAction, FlowStep, allowed};
#[cfg(verus_only)]
use super::{only, spec_allowed, spec_allows, spec_has, spec_terminal};
use crate::key_pool::AcctId;
use crate::settings::bytes_eq;
use vstd::prelude::*;

verus! {

/// The user IDs of a list, as byte strings.
pub closed spec fn spec_users(list: Seq<&[u8]>) -> Seq<Seq<u8>> {
    Seq::new(list.len(), |i: int| list[i]@)
}

/// The list of the user's own accounts as it was read, as byte strings:
/// `None` when it could not be read.
pub closed spec fn spec_own(own_users: Option<&[&[u8]]>) -> Option<Seq<Seq<u8>>> {
    match own_users {
        Some(list) => Some(spec_users(list@)),
        None => None,
    }
}

/// KV-13. Whether a list of user IDs holds `user`, byte for byte.
pub closed spec fn spec_holds(own: Seq<Seq<u8>>, user: Seq<u8>) -> bool {
    exists|i: int| 0 <= i < own.len() && #[trigger] own[i] == user
}

/// KV-13. Who the other user of a verification is to an account, the first
/// that fits: the account's own user; an unknown one, when the list of the
/// user's own accounts could not be read; another of the user's accounts,
/// when the list holds the user ID; anyone else.
pub closed spec fn spec_party(
    account_user: Seq<u8>,
    other_user: Seq<u8>,
    own: Option<Seq<Seq<u8>>>,
) -> PartyKind {
    if other_user == account_user {
        PartyKind::SameUser
    } else {
        match own {
            None => PartyKind::Unread,
            Some(list) => if spec_holds(list, other_user) {
                PartyKind::OwnAccount
            } else {
                PartyKind::Other
            },
        }
    }
}

/// KV-14, KV-15. Whether kyubi takes part in a verification with a party:
/// not with another of the user's accounts, and not with a user it cannot
/// tell from one.
pub closed spec fn spec_refused(party: PartyKind) -> bool {
    party is OwnAccount || party is Unread
}

/// KV-15. Whether a step takes an action with a party: what the table of
/// KV-1 gives, and with a refused party `Cancel` alone.
pub closed spec fn spec_allows_with(step: FlowStep, action: FlowAction, party: PartyKind) -> bool {
    spec_allows(step, action) && (spec_refused(party) ==> action is Cancel)
}

/// KV-15. The actions a step takes with a party, as a set.
pub closed spec fn spec_allowed_with(step: FlowStep, party: PartyKind) -> ActionSet {
    ActionSet {
        accept: spec_allows_with(step, FlowAction::Accept, party),
        start_sas: spec_allows_with(step, FlowAction::StartSas, party),
        accept_sas: spec_allows_with(step, FlowAction::AcceptSas, party),
        confirm: spec_allows_with(step, FlowAction::Confirm, party),
        cancel: spec_allows_with(step, FlowAction::Cancel, party),
    }
}

/// KV-17. Whether a request permit issued to `account` for the step
/// `asked` may be spent by `actor` for the step `step`: by the account that
/// asked and for the step it asked for.
pub closed spec fn spec_spends(
    account: AcctId,
    asked: RequestStep,
    actor: AcctId,
    step: RequestStep,
) -> bool {
    account == actor && asked == step
}

/// KV-23. A question of [`reach`], as a spec value.
pub ghost struct ReachModel {
    /// The account that would send the invite.
    pub account: AcctId,
    /// The user it would invite.
    pub other: Seq<u8>,
    /// Whether for a room or for a direct chat.
    pub step: ReachStep,
    /// Whether the list could not be read.
    pub unread: bool,
}

/// KV-23. The question an invite needs a yes to, if it needs one: with
/// another of the user's accounts, and with a user kyubi cannot tell from
/// one, which it then says.
pub closed spec fn spec_reach_question(
    account: AcctId,
    account_user: Seq<u8>,
    other_user: Seq<u8>,
    own: Option<Seq<Seq<u8>>>,
    step: ReachStep,
) -> Option<ReachModel> {
    match spec_party(account_user, other_user, own) {
        PartyKind::SameUser | PartyKind::Other => None,
        PartyKind::OwnAccount => Some(
            ReachModel { account, other: other_user, step, unread: false },
        ),
        PartyKind::Unread => Some(ReachModel { account, other: other_user, step, unread: true }),
    }
}

/// KV-24. Whether an invite goes: it needs no question, or the user agreed
/// to exactly the one it needs.
pub closed spec fn spec_reach_goes(needed: Option<ReachModel>, agreed: Option<ReachModel>) -> bool {
    needed is None || agreed == needed
}

/// KV-25. Whether a permit issued to `account` for `asked` may be spent by
/// `actor` for `step`.
pub closed spec fn spec_reach_spends(
    account: AcctId,
    asked: ReachStep,
    actor: AcctId,
    step: ReachStep,
) -> bool {
    account == actor && asked == step
}

/// Who the other user of an interactive verification is, to the account
/// that would take part in it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PartyKind {
    /// The account's own user: another device of it.
    SameUser,
    /// The user of another of the user's own accounts.
    OwnAccount,
    /// Not the account's own user, and the list of the user's own accounts
    /// could not be read, so the user may be one of them.
    Unread,
    /// Anyone else.
    Other,
}

/// What [`party`] answered for one account and one other user (KV-13). Its
/// field is private and it cannot be copied: only [`party`] makes one, and
/// [`permits_with`] takes it, so that each command of a flow has the list
/// read for it.
pub struct Party {
    /// Who the other user is.
    kind: PartyKind,
}

impl View for Party {
    type V = PartyKind;

    closed spec fn view(&self) -> PartyKind {
        self.kind
    }
}

impl Party {
    /// Who the other user is.
    pub fn kind(&self) -> (kind: PartyKind)
        ensures
            kind == self@,
    {
        self.kind
    }
}

/// A step of an outgoing request that reaches a homeserver. Each takes a
/// permit of its own (KV-17).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RequestStep {
    /// The key query for the other user's identity.
    KeyQuery,
    /// Making the direct room with the other user, or inviting them to it.
    DirectRoom,
    /// The verification request itself.
    Request,
}

impl RequestStep {
    /// Whether two steps are the same.
    fn same(self, other: RequestStep) -> (same: bool)
        ensures
            same == (self == other),
    {
        match self {
            RequestStep::KeyQuery => matches!(other, RequestStep::KeyQuery),
            RequestStep::DirectRoom => matches!(other, RequestStep::DirectRoom),
            RequestStep::Request => matches!(other, RequestStep::Request),
        }
    }
}

/// The permission for one account to take one step of a request to a user
/// to verify. Only [`request_permit`] makes one, and it cannot be copied. It
/// names the account that asked, the user it was asked about and the step it
/// is for, and gives the user up only to [`RequestPermit::spend`].
pub struct RequestPermit<'a> {
    account: AcctId,
    other: &'a [u8],
    step: RequestStep,
}

impl<'a> RequestPermit<'a> {
    /// The account that asked, as a spec value.
    pub closed spec fn spec_account(&self) -> AcctId {
        self.account
    }

    /// The step the permit is for, as a spec value.
    pub closed spec fn spec_step(&self) -> RequestStep {
        self.step
    }

    /// The user the permit is for, as a spec value.
    pub closed spec fn spec_other(&self) -> Seq<u8> {
        self.other@
    }

    /// The user the permit is for: the user ID [`request_permit`] was asked
    /// about, byte for byte.
    pub(crate) fn other(&self) -> (user: &'a [u8])
        ensures
            user@ == self.spec_other(),
    {
        self.other
    }

    /// Spends the permit for one step: `actor` is the account that takes the
    /// step, and the answer is the user ID the step is for, byte for byte as
    /// [`request_permit`] was asked about it.
    ///
    /// - KV-17: there is an answer exactly when `actor` is the account that
    ///   asked and `step` is the step it asked for. Without one the step is
    ///   not taken. The permit is spent either way.
    /// - KV-16: no precondition, no panic.
    pub fn spend(self, actor: AcctId, step: RequestStep) -> (user: Option<&'a [u8]>)
        ensures
            user is Some <==> spec_spends(self.spec_account(), self.spec_step(), actor, step),
            // KV-17. The account that asked, and the step it asked for.
            user is Some <==> actor == self.spec_account() && step == self.spec_step(),
            // KV-14. The user it was asked about.
            user matches Some(u) ==> u@ == self.spec_other(),
    {
        if self.account.same(actor) && self.step.same(step) {
            Some(self.other)
        } else {
            None
        }
    }
}

/// Decides who the other user of an interactive verification is.
/// `account_user` is the user ID of the account that would take part,
/// `other_user` the other side's, and `own_users` the user IDs of the
/// user's own accounts as the shell read them, `None` when it could not.
///
/// - KV-13: the account's own user is `SameUser`, whatever the list holds
///   and whether or not it was read. Any other user is `Unread` when the
///   list could not be read, `OwnAccount` when the list holds its user ID
///   byte for byte, and `Other` when it does not.
/// - KV-16: no precondition, no panic.
pub fn party(account_user: &[u8], other_user: &[u8], own_users: Option<&[&[u8]]>) -> (who: Party)
    ensures
        who@ == spec_party(account_user@, other_user@, spec_own(own_users)),
        // KV-13. The account's own user, whatever the list says.
        who@ is SameUser <==> other_user@ == account_user@,
        // KV-13. A list that could not be read tells no other user apart.
        who@ is Unread <==> other_user@ != account_user@ && own_users is None,
        // KV-13. Another of the user's accounts: on the list, byte for byte.
        who@ is OwnAccount <==> other_user@ != account_user@ && (own_users matches Some(list)
            && exists|i: int| 0 <= i < list@.len() && (#[trigger] list@[i])@ == other_user@),
        // KV-13. Anyone else: a list that was read and does not hold them.
        who@ is Other <==> other_user@ != account_user@ && (own_users matches Some(list) && forall|
            i: int,
        |
            0 <= i < list@.len() ==> (#[trigger] list@[i])@ != other_user@),
{
    if bytes_eq(other_user, account_user) {
        return Party { kind: PartyKind::SameUser };
    }
    match own_users {
        None => Party { kind: PartyKind::Unread },
        Some(list) => {
            let mut at: usize = 0;
            while at < list.len()
                invariant
                    at <= list@.len(),
                    own_users == Some(list),
                    other_user@ != account_user@,
                    forall|k: int| 0 <= k < at ==> (#[trigger] list@[k])@ != other_user@,
                decreases list@.len() - at,
            {
                if bytes_eq(list[at], other_user) {
                    proof {
                        assert(spec_users(list@)[at as int] == other_user@);
                    }
                    return Party { kind: PartyKind::OwnAccount };
                }
                at += 1;
            }
            Party { kind: PartyKind::Other }
        },
    }
}

/// Decides whether an account may take one step of a request to a user to
/// verify: what the shell asks before the key query, before it creates or
/// invites to a direct room, and before it sends the request. `account` is
/// the asking account, `account_user` its user ID, and `step` the step that
/// comes next.
///
/// - KV-14: the permit is issued exactly when the other user is the
///   account's own, or the list of the user's own accounts was read and
///   does not hold the other user. So nothing is asked of a homeserver, no
///   room is made and no request is sent between two of the user's
///   accounts, nor while kyubi cannot tell. The step changes no answer.
/// - KV-14: the permit names the account that asked, the user it was asked
///   about and the step it is for.
/// - KV-16: no precondition, no panic.
pub fn request_permit<'a>(
    account: AcctId,
    account_user: &[u8],
    other_user: &'a [u8],
    own_users: Option<&[&[u8]]>,
    step: RequestStep,
) -> (permit: Option<RequestPermit<'a>>)
    ensures
        permit is Some <==> !spec_refused(
            spec_party(account_user@, other_user@, spec_own(own_users)),
        ),
        // KV-14. Issued for the account's own user, and for a user a list
        // that was read does not hold.
        permit is Some <==> other_user@ == account_user@ || (own_users matches Some(list) && forall|
            i: int,
        |
            0 <= i < list@.len() ==> (#[trigger] list@[i])@ != other_user@),
        // KV-14. Never for another user while the list could not be read.
        own_users is None && other_user@ != account_user@ ==> permit is None,
        // KV-14. The permit names the user it was asked about.
        permit matches Some(issued) ==> issued.spec_other() == other_user@,
        // KV-14. And the account that asked, and the step.
        permit matches Some(issued) ==> issued.spec_account() == account && issued.spec_step()
            == step,
{
    match party(account_user, other_user, own_users).kind {
        PartyKind::SameUser | PartyKind::Other => Some(
            RequestPermit { account, other: other_user, step },
        ),
        PartyKind::OwnAccount | PartyKind::Unread => None,
    }
}

/// Decides which of the panel's actions a step takes in a flow with `who`:
/// what the panel offers.
///
/// - KV-15: with another of the user's accounts, or a user kyubi cannot
///   tell from one, the set holds `Cancel` at every step that does not end
///   the flow, and nothing else. With the account's own user and with
///   anyone else it is [`super::allowed`]'s set.
/// - KV-16: no precondition, no panic.
pub fn allowed_with(step: FlowStep, who: &Party) -> (set: ActionSet)
    ensures
        set == spec_allowed_with(step, who@),
        // KV-15. With a refused party, Cancel until the flow has ended and
        // nothing else.
        who@ is OwnAccount || who@ is Unread ==> set == only(
            false,
            false,
            false,
            false,
            !(step is SasDone || step is Done || step is Cancelled),
        ),
        // KV-15. Otherwise the table of KV-1.
        who@ is SameUser || who@ is Other ==> set == spec_allowed(step),
{
    match who.kind {
        PartyKind::OwnAccount | PartyKind::Unread => ActionSet {
            accept: false,
            start_sas: false,
            accept_sas: false,
            confirm: false,
            cancel: !matches!(step, FlowStep::SasDone | FlowStep::Done | FlowStep::Cancelled),
        },
        PartyKind::SameUser | PartyKind::Other => allowed(step),
    }
}

/// Decides whether a step takes one action in a flow with `who`: what the
/// actor asks before it carries out a command.
///
/// - KV-15: with another of the user's accounts, or a user kyubi cannot
///   tell from one, only `Cancel` is permitted, at every step that does not
///   end the flow. With the account's own user and with anyone else the
///   answer is [`super::permits`]'s.
/// - KV-16: the answer is whether [`allowed_with`]'s set holds the action,
///   and it is never wider than [`super::permits`]'s. No precondition, no
///   panic.
///
/// The [`Party`] is spent: the next command asks [`party`] again, with the
/// list read then.
#[expect(
    clippy::needless_pass_by_value,
    reason = "the party is spent, so that one reading of the list allows one command"
)]
pub fn permits_with(step: FlowStep, action: FlowAction, who: Party) -> (ok: bool)
    ensures
        ok == spec_allows_with(step, action, who@),
        ok == spec_has(spec_allowed_with(step, who@), action),
        // KV-15. With a refused party, Cancel alone, until the flow ends.
        who@ is OwnAccount || who@ is Unread ==> (ok <==> action is Cancel && !(step is SasDone
            || step is Done || step is Cancelled)),
        // KV-15. Otherwise the table of KV-1.
        who@ is SameUser || who@ is Other ==> ok == spec_allows(step, action),
        // KV-16. Never wider than the table.
        ok ==> spec_allows(step, action),
{
    allowed_with(step, &who).has(action)
}

/// What an account sends to another user that links the two on their
/// homeservers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReachStep {
    /// An invite to a room that exists.
    Invite,
    /// A direct chat: a room made for the two, which invites the user.
    DirectChat,
}

impl ReachStep {
    /// Whether two steps are the same.
    fn same(self, other: ReachStep) -> (same: bool)
        ensures
            same == (self == other),
    {
        match self {
            ReachStep::Invite => matches!(other, ReachStep::Invite),
            ReachStep::DirectChat => matches!(other, ReachStep::DirectChat),
        }
    }
}

/// What the user is asked before an account invites another user (KV-23).
/// [`reach`] gives it, and takes it back once the user said yes to it.
#[derive(Clone, Copy)]
pub struct ReachQuestion<'a> {
    /// The account that would send the invite.
    pub account: AcctId,
    /// The user ID it would invite, byte for byte.
    pub other: &'a [u8],
    /// Whether for a room or for a direct chat.
    pub step: ReachStep,
    /// Whether the list of the user's own accounts could not be read. The
    /// question can then say only that the user may be one of them.
    pub unread: bool,
}

impl View for ReachQuestion<'_> {
    type V = ReachModel;

    closed spec fn view(&self) -> ReachModel {
        ReachModel {
            account: self.account,
            other: self.other@,
            step: self.step,
            unread: self.unread,
        }
    }
}

/// What the user agreed to, as a spec value.
pub closed spec fn spec_agreed(agreed: Option<ReachQuestion<'_>>) -> Option<ReachModel> {
    match agreed {
        Some(question) => Some(question@),
        None => None,
    }
}

/// The permission for one account to invite one user, or to start a direct
/// chat with them. Only [`reach`] makes one, and it cannot be copied. It
/// names the account, the user and which of the two it is for, and gives the
/// user up only to [`ReachPermit::spend`].
pub struct ReachPermit<'a> {
    account: AcctId,
    other: &'a [u8],
    step: ReachStep,
}

impl<'a> ReachPermit<'a> {
    /// The account that asked, as a spec value.
    pub closed spec fn spec_account(&self) -> AcctId {
        self.account
    }

    /// What the permit is for, as a spec value.
    pub closed spec fn spec_step(&self) -> ReachStep {
        self.step
    }

    /// The user the permit is for, as a spec value.
    pub closed spec fn spec_other(&self) -> Seq<u8> {
        self.other@
    }

    /// Spends the permit: `actor` is the account that sends the invite, and
    /// the answer is the user ID to invite, byte for byte as [`reach`] was
    /// asked about it.
    ///
    /// - KV-25: there is an answer exactly when `actor` is the account that
    ///   asked and `step` is what it asked for. Without one nothing is sent.
    ///   The permit is spent either way.
    /// - KV-25: no precondition, no panic.
    pub fn spend(self, actor: AcctId, step: ReachStep) -> (user: Option<&'a [u8]>)
        ensures
            user is Some <==> spec_reach_spends(self.spec_account(), self.spec_step(), actor, step),
            // KV-25. The account that asked, for what it asked.
            user is Some <==> actor == self.spec_account() && step == self.spec_step(),
            // KV-25. The user it was asked about.
            user matches Some(u) ==> u@ == self.spec_other(),
    {
        if self.account.same(actor) && self.step.same(step) {
            Some(self.other)
        } else {
            None
        }
    }
}

/// Whether an invite goes out, or what the user is asked first.
pub enum Reach<'a> {
    /// It goes, with the permit it takes.
    Goes(ReachPermit<'a>),
    /// Nothing is sent before the user has agreed to this.
    Asks(ReachQuestion<'a>),
}

/// Decides whether an account may invite a user, or start a direct chat
/// with them, or whether the user of kyubi is asked first: what the shell
/// asks right before the request. `account` is the account that would send
/// it, `account_user` its user ID, `other_user` the user it would invite,
/// `own_users` the user IDs of every account kyubi holds, `None` when they
/// could not be read, and `agreed` the question the user has just said yes
/// to, `None` before they said yes to any.
///
/// - KV-23: a question is needed exactly for another account of the user's,
///   and for every user but the account's own while the list could not be
///   read. The account's own user, and a user a list that was read does not
///   hold, are invited without one.
/// - KV-24: where one is needed the invite goes exactly when the user agreed
///   to that one: this account, this user, this step, and the same knowledge
///   of the list. No agreement serves another question.
/// - KV-24: a question that is asked is the one that is needed.
/// - KV-25: the permit names the account, the user and the step it was asked
///   about. No precondition, no panic.
pub fn reach<'a>(
    account: AcctId,
    account_user: &[u8],
    other_user: &'a [u8],
    own_users: Option<&[&[u8]]>,
    step: ReachStep,
    agreed: Option<ReachQuestion<'_>>,
) -> (answer: Reach<'a>)
    ensures
        answer is Goes <==> spec_reach_goes(
            spec_reach_question(account, account_user@, other_user@, spec_own(own_users), step),
            spec_agreed(agreed),
        ),
        answer matches Reach::Asks(question) ==> spec_reach_question(
            account,
            account_user@,
            other_user@,
            spec_own(own_users),
            step,
        ) == Some(question@),
        // KV-23. Without an agreement: the account's own user, or one that a
        // list that was read does not hold.
        agreed is None ==> (answer is Goes <==> other_user@ == account_user@ || (
        own_users matches Some(list) && forall|i: int|
            0 <= i < list@.len() ==> (#[trigger] list@[i])@ != other_user@)),
        // KV-24. With one: those, and what the user agreed to.
        agreed matches Some(yes) ==> (answer is Goes <==> other_user@ == account_user@ || (
        own_users matches Some(list) && forall|i: int|
            0 <= i < list@.len() ==> (#[trigger] list@[i])@ != other_user@) || (yes.account
            == account && yes.other@ == other_user@ && yes.step == step && yes.unread
            == own_users is None)),
        // KV-24. What is asked names the two accounts, what would be sent,
        // and whether the list was read.
        answer matches Reach::Asks(question) ==> question.account == account && question.other@
            == other_user@ && question.step == step && question.unread == own_users is None,
        // KV-25. What goes, goes from this account to this user.
        answer matches Reach::Goes(permit) ==> permit.spec_account() == account
            && permit.spec_other() == other_user@ && permit.spec_step() == step,
{
    let unread = match party(account_user, other_user, own_users).kind {
        PartyKind::SameUser | PartyKind::Other => {
            return Reach::Goes(ReachPermit { account, other: other_user, step });
        },
        PartyKind::OwnAccount => false,
        PartyKind::Unread => true,
    };
    let said_yes = match agreed {
        Some(yes) => yes.account.same(account) && bytes_eq(yes.other, other_user) && yes.step.same(
            step,
        ) && yes.unread == unread,
        None => false,
    };
    if said_yes {
        Reach::Goes(ReachPermit { account, other: other_user, step })
    } else {
        Reach::Asks(ReachQuestion { account, other: other_user, step, unread })
    }
}

/// KV-13 in values. Account `@a`, with `@a` and `@b` on the list: `@a` is
/// the account's own user, `@b` another of the user's accounts, and it is
/// the same the other way round; `@c` and `@B` are someone else, since a
/// user ID is compared byte for byte. With an empty list nobody is one of
/// the user's accounts, and with a list that could not be read everybody
/// but `@a` may be.
pub proof fn lemma_kv13_cases()
    ensures
        ({
            let a = seq![0x40u8, 0x61u8];
            let b = seq![0x40u8, 0x62u8];
            let c = seq![0x40u8, 0x63u8];
            let capital_b = seq![0x40u8, 0x42u8];
            let none = Seq::<Seq<u8>>::empty();
            &&& spec_party(a, a, Some(seq![a, b])) == PartyKind::SameUser
            &&& spec_party(a, b, Some(seq![a, b])) == PartyKind::OwnAccount
            &&& spec_party(b, a, Some(seq![a, b])) == PartyKind::OwnAccount
            &&& spec_party(a, c, Some(seq![a, b])) == PartyKind::Other
            &&& spec_party(a, capital_b, Some(seq![a, b])) == PartyKind::Other
            &&& spec_party(a, a, Some(none)) == PartyKind::SameUser
            &&& spec_party(a, b, Some(none)) == PartyKind::Other
            &&& spec_party(a, a, None) == PartyKind::SameUser
            &&& spec_party(a, b, None) == PartyKind::Unread
            &&& spec_party(a, c, None) == PartyKind::Unread
        }),
{
}

/// KV-13. What the list changes. It says nothing about the account's own
/// user. A user on it stays one of the user's accounts when the list grows
/// at either end, so adding an account never lifts a refusal. Two lists
/// that hold the same user IDs, in any order and any number of times,
/// answer alike. And two different users that are both on the list are each
/// the other's own account.
pub proof fn lemma_kv13_what_the_list_changes(
    account_user: Seq<u8>,
    other_user: Seq<u8>,
    own: Seq<Seq<u8>>,
    more: Seq<Seq<u8>>,
)
    ensures
        spec_party(account_user, other_user, Some(own)) is SameUser <==> other_user == account_user,
        spec_party(account_user, other_user, None) is SameUser <==> other_user == account_user,
        spec_party(account_user, other_user, Some(own)) is OwnAccount ==> spec_party(
            account_user,
            other_user,
            Some(own + more),
        ) is OwnAccount && spec_party(account_user, other_user, Some(more + own)) is OwnAccount,
        (forall|user: Seq<u8>| own.contains(user) <==> more.contains(user)) ==> spec_party(
            account_user,
            other_user,
            Some(own),
        ) == spec_party(account_user, other_user, Some(more)),
        account_user != other_user && own.contains(account_user) && own.contains(other_user)
            ==> spec_party(account_user, other_user, Some(own)) is OwnAccount && spec_party(
            other_user,
            account_user,
            Some(own),
        ) is OwnAccount,
        own.len() == 0 ==> !(spec_party(account_user, other_user, Some(own)) is OwnAccount),
{
    lemma_holds_is_contains(own, other_user);
    lemma_holds_is_contains(own, account_user);
    lemma_holds_grows(own, more, other_user);
}

/// A list holds a user exactly when it contains the user.
proof fn lemma_holds_is_contains(own: Seq<Seq<u8>>, user: Seq<u8>)
    ensures
        spec_holds(own, user) == own.contains(user),
{
    if own.contains(user) {
        let i = choose|i: int| 0 <= i < own.len() && own[i] == user;
        assert(own[i] == user);
    }
}

/// A user a list holds is held by the list grown at either end.
proof fn lemma_holds_grows(own: Seq<Seq<u8>>, more: Seq<Seq<u8>>, user: Seq<u8>)
    ensures
        spec_holds(own, user) ==> spec_holds(own + more, user) && spec_holds(more + own, user),
{
    if spec_holds(own, user) {
        let i = choose|i: int| 0 <= i < own.len() && #[trigger] own[i] == user;
        assert((own + more)[i] == user);
        assert((more + own)[more.len() + i] == user);
    }
}

/// KV-14. Who gets a permit: the account's own user always; no other user
/// while the list could not be read; and with a list that was read,
/// exactly the users it does not hold. A list that grows never turns a
/// refusal into a permit.
pub proof fn lemma_kv14_who_is_refused(
    account_user: Seq<u8>,
    other_user: Seq<u8>,
    own: Seq<Seq<u8>>,
    more: Seq<Seq<u8>>,
)
    ensures
        !spec_refused(spec_party(account_user, account_user, Some(own))),
        !spec_refused(spec_party(account_user, account_user, None)),
        other_user != account_user ==> spec_refused(spec_party(account_user, other_user, None)),
        other_user != account_user ==> (spec_refused(
            spec_party(account_user, other_user, Some(own)),
        ) <==> own.contains(other_user)),
        spec_refused(spec_party(account_user, other_user, Some(own))) ==> spec_refused(
            spec_party(account_user, other_user, Some(own + more)),
        ),
        spec_refused(PartyKind::OwnAccount),
        spec_refused(PartyKind::Unread),
        !spec_refused(PartyKind::SameUser),
        !spec_refused(PartyKind::Other),
{
    lemma_holds_is_contains(own, other_user);
    lemma_holds_grows(own, more, other_user);
}

/// KV-15. The table with another of the user's accounts, row by row, and
/// with a user kyubi cannot tell from one, which is the same; and the table
/// of KV-1 with the account's own user and with anyone else.
pub proof fn lemma_kv15_only_cancel(step: FlowStep, action: FlowAction, shown: bool)
    ensures
        spec_allowed_with(FlowStep::Created, PartyKind::OwnAccount) == only(
            false,
            false,
            false,
            false,
            true,
        ),
        spec_allowed_with(FlowStep::Requested, PartyKind::OwnAccount) == only(
            false,
            false,
            false,
            false,
            true,
        ),
        spec_allowed_with(FlowStep::Ready, PartyKind::OwnAccount) == only(
            false,
            false,
            false,
            false,
            true,
        ),
        spec_allowed_with(FlowStep::OtherMethod, PartyKind::OwnAccount) == only(
            false,
            false,
            false,
            false,
            true,
        ),
        spec_allowed_with(FlowStep::SasCreated, PartyKind::OwnAccount) == only(
            false,
            false,
            false,
            false,
            true,
        ),
        spec_allowed_with(FlowStep::SasStarted, PartyKind::OwnAccount) == only(
            false,
            false,
            false,
            false,
            true,
        ),
        spec_allowed_with(FlowStep::SasAccepted, PartyKind::OwnAccount) == only(
            false,
            false,
            false,
            false,
            true,
        ),
        spec_allowed_with(FlowStep::Emoji { shown }, PartyKind::OwnAccount) == only(
            false,
            false,
            false,
            false,
            true,
        ),
        spec_allowed_with(FlowStep::Confirmed, PartyKind::OwnAccount) == only(
            false,
            false,
            false,
            false,
            true,
        ),
        spec_allowed_with(FlowStep::SasDone, PartyKind::OwnAccount) == only(
            false,
            false,
            false,
            false,
            false,
        ),
        spec_allowed_with(FlowStep::Done, PartyKind::OwnAccount) == only(
            false,
            false,
            false,
            false,
            false,
        ),
        spec_allowed_with(FlowStep::Cancelled, PartyKind::OwnAccount) == only(
            false,
            false,
            false,
            false,
            false,
        ),
        spec_allowed_with(step, PartyKind::Unread) == spec_allowed_with(
            step,
            PartyKind::OwnAccount,
        ),
        spec_allowed_with(step, PartyKind::SameUser) == spec_allowed(step),
        spec_allowed_with(step, PartyKind::Other) == spec_allowed(step),
        spec_allows_with(step, action, PartyKind::OwnAccount) ==> action is Cancel,
        spec_allows_with(step, FlowAction::Cancel, PartyKind::OwnAccount) <==> !spec_terminal(step),
{
}

/// KV-16. Agreement: for every party, a step takes an action exactly when
/// the set of the step holds it, and never where the table of KV-1 does
/// not.
pub proof fn lemma_kv16_agreement(step: FlowStep, action: FlowAction, party: PartyKind)
    ensures
        spec_has(spec_allowed_with(step, party), action) == spec_allows_with(step, action, party),
        spec_allows_with(step, action, party) ==> spec_allows(step, action),
        spec_allows_with(step, FlowAction::Cancel, party) == spec_allows(step, FlowAction::Cancel),
{
}

/// KV-17. A request permit is one account's, for one step, in values: of the
/// three steps and two accounts, a permit is spent by the account it was
/// issued to for the step it was issued for, and by none of the other five
/// pairs. So a permit for the key query sends no request once the wait for
/// the direct room is over, and a permit for A to ask a user is none for B
/// to ask them.
pub proof fn lemma_kv17_one_account_and_one_step(a: AcctId, b: AcctId)
    requires
        a != b,
    ensures
        spec_spends(a, RequestStep::KeyQuery, a, RequestStep::KeyQuery),
        spec_spends(a, RequestStep::DirectRoom, a, RequestStep::DirectRoom),
        spec_spends(a, RequestStep::Request, a, RequestStep::Request),
        !spec_spends(a, RequestStep::KeyQuery, a, RequestStep::DirectRoom),
        !spec_spends(a, RequestStep::KeyQuery, a, RequestStep::Request),
        !spec_spends(a, RequestStep::DirectRoom, a, RequestStep::KeyQuery),
        !spec_spends(a, RequestStep::DirectRoom, a, RequestStep::Request),
        !spec_spends(a, RequestStep::Request, a, RequestStep::KeyQuery),
        !spec_spends(a, RequestStep::Request, a, RequestStep::DirectRoom),
        forall|asked: RequestStep, step: RequestStep| !#[trigger] spec_spends(a, asked, b, step),
        forall|asked: RequestStep, step: RequestStep| !#[trigger] spec_spends(b, asked, a, step),
{
}

/// KV-23 in values. Account `one` as `@a` and `two` as `@b`, both on the list:
/// an invite from one to the other needs a question, either way round and
/// for a room as for a direct chat, and `@a` to `@a`, `@a` to `@c` and `@a`
/// to `@B` need none. With `@b` off the list none is needed; with a list that
/// could not be read, one that says so is needed for everybody but `@a`.
pub proof fn lemma_kv23_cases(one: AcctId, two: AcctId, step: ReachStep)
    ensures
        ({
            let a = seq![0x40u8, 0x61u8];
            let b = seq![0x40u8, 0x62u8];
            let c = seq![0x40u8, 0x63u8];
            let capital_b = seq![0x40u8, 0x42u8];
            let both = Some(seq![a, b]);
            &&& spec_reach_question(one, a, b, both, step) == Some(
                ReachModel { account: one, other: b, step, unread: false },
            )
            &&& spec_reach_question(two, b, a, both, step) == Some(
                ReachModel { account: two, other: a, step, unread: false },
            )
            &&& spec_reach_question(one, a, a, both, step) is None
            &&& spec_reach_question(one, a, c, both, step) is None
            &&& spec_reach_question(one, a, capital_b, both, step) is None
            &&& spec_reach_question(one, a, b, Some(seq![a]), step) is None
            &&& spec_reach_question(one, a, a, None, step) is None
            &&& spec_reach_question(one, a, b, None, step) == Some(
                ReachModel { account: one, other: b, step, unread: true },
            )
            &&& spec_reach_question(one, a, c, None, step) == Some(
                ReachModel { account: one, other: c, step, unread: true },
            )
        }),
{
}

/// KV-23. An invite needs a question exactly where a verification is
/// refused (KV-14), so one list serves both. A list that grows at either
/// end, by the accounts of another profile say, lifts no question. And of
/// two different users that are both on the list, each needs one to reach
/// the other.
pub proof fn lemma_kv23_as_a_verification_is_refused(
    account: AcctId,
    account_user: Seq<u8>,
    other_user: Seq<u8>,
    own: Seq<Seq<u8>>,
    more: Seq<Seq<u8>>,
    step: ReachStep,
)
    ensures
        spec_reach_question(account, account_user, other_user, Some(own), step) is Some
            <==> spec_refused(spec_party(account_user, other_user, Some(own))),
        spec_reach_question(account, account_user, other_user, None, step) is Some
            <==> spec_refused(spec_party(account_user, other_user, None)),
        spec_reach_question(account, account_user, other_user, Some(own), step) is Some ==> {
            &&& spec_reach_question(account, account_user, other_user, Some(own + more), step)
                == spec_reach_question(account, account_user, other_user, Some(own), step)
            &&& spec_reach_question(account, account_user, other_user, Some(more + own), step)
                == spec_reach_question(account, account_user, other_user, Some(own), step)
        },
        account_user != other_user && own.contains(account_user) && own.contains(other_user) ==> {
            &&& spec_reach_question(account, account_user, other_user, Some(own), step) is Some
            &&& spec_reach_question(account, other_user, account_user, Some(own), step) is Some
        },
{
    lemma_holds_grows(own, more, other_user);
}

/// KV-24. A yes serves the question it was given to and no other: not
/// another account's, not one about another user, not a direct chat's for an
/// invite or the other way round, and not one asked while the list could not
/// be read once it was, nor the other way round. Without a yes nothing that
/// needs one goes, and what needs none goes whatever was agreed to.
pub proof fn lemma_kv24_a_yes_serves_one_question(asked: ReachModel, needed: ReachModel)
    ensures
        spec_reach_goes(Some(asked), Some(asked)),
        !spec_reach_goes(Some(needed), None),
        needed.account != asked.account ==> !spec_reach_goes(Some(needed), Some(asked)),
        needed.other != asked.other ==> !spec_reach_goes(Some(needed), Some(asked)),
        needed.step != asked.step ==> !spec_reach_goes(Some(needed), Some(asked)),
        needed.unread != asked.unread ==> !spec_reach_goes(Some(needed), Some(asked)),
        spec_reach_goes(None, None),
        spec_reach_goes(None, Some(asked)),
{
}

/// KV-25. A permit is one account's, for one of the two steps, in values.
pub proof fn lemma_kv25_one_account_and_one_step(a: AcctId, b: AcctId)
    requires
        a != b,
    ensures
        spec_reach_spends(a, ReachStep::Invite, a, ReachStep::Invite),
        spec_reach_spends(a, ReachStep::DirectChat, a, ReachStep::DirectChat),
        !spec_reach_spends(a, ReachStep::Invite, a, ReachStep::DirectChat),
        !spec_reach_spends(a, ReachStep::DirectChat, a, ReachStep::Invite),
        forall|asked: ReachStep, step: ReachStep| !#[trigger] spec_reach_spends(a, asked, b, step),
        forall|asked: ReachStep, step: ReachStep| !#[trigger] spec_reach_spends(b, asked, a, step),
{
}

} // verus!
