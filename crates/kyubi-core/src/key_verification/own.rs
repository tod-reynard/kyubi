// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Interactive verification and the user's own accounts: no flow between
//! two of them.
//!
//! Properties KV-13 to KV-17 of component 25 of
//! [verification.md](../../../../docs/verification.md). The rule is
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
//! A user ID is compared byte for byte, as KV-9 compares two and as ruma
//! compares a `UserId`. Which accounts the list holds is the caller's, and
//! a list that could not be read is `None`: it refuses every user but the
//! account's own, as KV-9 refuses under a setting that could not be read.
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

} // verus!
