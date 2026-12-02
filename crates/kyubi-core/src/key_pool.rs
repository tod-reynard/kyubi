// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The key-pool policy: which accounts of a profile may decrypt for another,
//! whether the requesting account may show what one of them decrypted,
//! whether an action on a row asks first, how a key backup is downloaded, and
//! which waiting rows are asked again when an account receives keys (D46).
//!
//! Component 3 of [verification.md](../../../docs/verification.md),
//! properties KS-17 to KS-29. No key and no message content passes through
//! this module: it reads account facts, room and session identifiers and
//! verification levels, and answers.
//!
//! `kyubi-matrix` builds a [`PoolFacts`] from the registry, the actor states
//! and the resolved `key_pool.enabled`, with [`PoolFacts::new`], which
//! refuses a list that names an account twice. It asks:
//!
//! - [`pool_eligible`] whether a row that could not be decrypted is one the
//!   pool takes (KS-29);
//! - [`candidates`] which accounts to ask, in which order (KS-17 to KS-20);
//! - [`permit`] for the [`KeyPoolPermit`] of each account it asks. The
//!   decrypting actor takes the permit by value and reads the room and its own
//!   account from it (KS-21, KS-26);
//! - [`show_pooled`] whether the requesting account may show the result,
//!   given both accounts' `encryption.receive_from` and the verification
//!   state the decrypting account reports (KS-22, KS-23);
//! - [`needs_confirmation`] before an action on a row (KS-24);
//! - [`download_plan`] when an account's client is built, and
//!   [`backup_fetch_allowed`] before any fetch of one key from a backup
//!   (KS-25);
//! - [`retry_targets`] which waiting rows to ask an account for when it
//!   receives keys, with a [`ProfileFacts`] (KS-27).
//!
//! KS-28 is a fact about every function here: none has a precondition, and
//! none panics or overflows.
use crate::ids::RoomId;
use vstd::prelude::*;

verus! {

/// The models of a list of accounts.
pub open spec fn members_model(members: Seq<PoolMember>) -> Seq<MemberModel> {
    Seq::new(members.len(), |i: int| members[i]@)
}

/// The models of a list of received keys.
pub open spec fn keys_model(keys: Seq<ReceivedKey>) -> Seq<KeyModel> {
    Seq::new(keys.len(), |i: int| keys[i]@)
}

/// The models of a list of waiting rows.
pub open spec fn rows_model(rows: Seq<PendingRow>) -> Seq<RowModel> {
    Seq::new(rows.len(), |i: int| rows[i]@)
}

/// Whether a list names no account twice. Every [`PoolFacts`] and
/// [`ProfileFacts`] holds such a list, so each account has one profile, one
/// order and one state.
pub closed spec fn listed_once(members: Seq<MemberModel>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < members.len() ==> (#[trigger] members[i]).acct != (#[trigger] members[j]).acct
}

/// KS-17. Whether entry `j` of a list is a candidate for the requester, whose
/// own entry is `i`: another account, of the requester's profile, signed in
/// and unlocked.
pub closed spec fn pools_with(
    members: Seq<MemberModel>,
    requester: AcctId,
    i: int,
    j: int,
) -> bool {
    &&& 0 <= i < members.len()
    &&& 0 <= j < members.len()
    &&& members[i].acct == requester
    &&& members[j].acct != requester
    &&& members[j].profile == members[i].profile
    &&& members[j].signed_in
    &&& members[j].unlocked
}

/// KS-17. Whether account `c` is a candidate: the pool is on, the requester
/// is listed, and `c` is another account of the requester's profile that is
/// signed in and unlocked.
pub closed spec fn is_candidate(f: PoolModel, c: AcctId) -> bool {
    f.enabled && exists|i: int, j: int| #[trigger]
        pools_with(f.members, f.requester, i, j) && f.members[j].acct == c
}

/// KS-17. The candidates: the accounts that may be asked to decrypt for the
/// requester.
pub closed spec fn candidate_set(f: PoolModel) -> ISet<AcctId> {
    ISet::new(|c: AcctId| is_candidate(f, c))
}

/// KS-19. Whether one entry comes before another: by the registry's `order`,
/// and for equal orders by `acct-id`.
pub closed spec fn key_before(a: MemberModel, b: MemberModel) -> bool {
    a.order < b.order || (a.order == b.order && a.acct.spec_raw() < b.acct.spec_raw())
}

/// Whether entries `i` and `j` of a list are in that order.
spec fn in_order(members: Seq<MemberModel>, i: int, j: int) -> bool {
    &&& 0 <= i < members.len()
    &&& 0 <= j < members.len()
    &&& key_before(members[i], members[j])
}

/// KS-19. Whether account `a` is listed with an entry that comes before an
/// entry of account `b`.
pub closed spec fn listed_before(members: Seq<MemberModel>, a: AcctId, b: AcctId) -> bool {
    exists|i: int, j: int| #[trigger]
        in_order(members, i, j) && members[i].acct == a && members[j].acct == b
}

/// KS-17, KS-19. Whether `list` is the candidate list of `f`: it holds
/// exactly the candidates, each before every candidate that the order puts
/// after it.
pub closed spec fn candidate_list(f: PoolModel, list: Seq<AcctId>) -> bool {
    &&& forall|c: AcctId|
        #![trigger list.contains(c)]
        #![trigger is_candidate(f, c)]
        list.contains(c) <==> is_candidate(f, c)
    &&& forall|x: int, y: int|
        0 <= x < y < list.len() ==> listed_before(f.members, #[trigger] list[x], #[trigger] list[y])
}

/// Whether the requester of `f` is listed in the profile `profile`.
spec fn requester_in(f: PoolModel, profile: Seq<char>) -> bool {
    exists|i: int|
        0 <= i < f.members.len() && (#[trigger] f.members[i]).acct == f.requester
            && f.members[i].profile == profile
}

/// KS-20. Whether entry `k` of `g` is entry `k` of `f` with nothing that
/// makes its account more available to `f`'s requester: the same account,
/// signed in only if it was, unlocked only if it was, and in the same profile
/// or, for an account other than the requester, in a profile the requester is
/// not in.
spec fn entry_restricted(f: PoolModel, g: PoolModel, k: int) -> bool {
    let was = f.members[k];
    let now = g.members[k];
    &&& now.acct == was.acct
    &&& now.signed_in ==> was.signed_in
    &&& now.unlocked ==> was.unlocked
    &&& now.profile == was.profile || (was.acct != f.requester && !requester_in(f, now.profile))
}

/// KS-20. Whether `g` is `f` with nothing more available to the requester:
/// the same requester, the pool on only if it was, and every entry the same
/// account, signed in only if it was, unlocked only if it was, and in the
/// same profile or, for an account other than the requester, moved to a
/// profile the requester is not in. The orders may differ.
pub closed spec fn no_more_available(f: PoolModel, g: PoolModel) -> bool {
    &&& g.requester == f.requester
    &&& g.enabled ==> f.enabled
    &&& g.members.len() == f.members.len()
    &&& forall|k: int| 0 <= k < f.members.len() ==> #[trigger] entry_restricted(f, g, k)
}

/// KS-20. Whether moving entry `k` of `f` to `profile` makes account `c` a
/// candidate that it was not, in a list that names no account twice.
pub closed spec fn move_adds(f: PoolModel, k: int, profile: Seq<char>, c: AcctId) -> bool {
    &&& 0 <= k < f.members.len()
    &&& listed_once(f.members)
    &&& !is_candidate(f, c)
    &&& is_candidate(
        PoolModel { members: f.members.update(k, MemberModel { profile, ..f.members[k] }), ..f },
        c,
    )
}

/// KS-21, KS-26. What every [`KeyPoolPermit`] satisfies, with the facts it
/// was issued under: those facts name no account twice, their requester is
/// the permit's, and the permit's decrypter was a candidate under them.
pub closed spec fn permit_ok(p: PermitModel, f: PoolModel) -> bool {
    &&& listed_once(f.members)
    &&& f.requester == p.requester
    &&& is_candidate(f, p.decrypter)
}

/// KS-22, KS-23. The place of a trust requirement in the safety order
/// `cross-signed` ⊑ `cross-signed-or-legacy` ⊑ `any-device`: 0 for the
/// strictest.
pub closed spec fn strictness(requirement: ReceiveFrom) -> int {
    match requirement {
        ReceiveFrom::CrossSigned => 0,
        ReceiveFrom::CrossSignedOrLegacy => 1,
        ReceiveFrom::AnyDevice => 2,
    }
}

/// KS-22, KS-23. Whether requirement `a` is at least as strict as `b`.
pub closed spec fn at_least_as_strict(a: ReceiveFrom, b: ReceiveFrom) -> bool {
    strictness(a) <= strictness(b)
}

/// KS-22. Whether a reported verification state meets a requirement without
/// the exception for legacy sessions: `Verified` and `UnverifiedIdentity`
/// meet every requirement, and every other state meets `any-device` alone.
pub closed spec fn meets_without_legacy(requirement: ReceiveFrom, level: Reported) -> bool {
    level is Verified || level is UnverifiedIdentity || requirement is AnyDevice
}

/// KS-22. A model of matrix-sdk-crypto 0.20.0's
/// `check_sender_trust_requirement` (`src/machine/mod.rs`, lines 2326 to
/// 2404, read 2026-12-02): whether a client whose requirement is
/// `requirement` returns an event whose verification state is `level`, from
/// a session whose `legacy_session` flag is `legacy`. The arms are the SDK's,
/// in its order. It is a transcription, re-read on every matrix-sdk bump, and
/// no proof about the SDK.
pub closed spec fn sdk_accepts(requirement: ReceiveFrom, level: Reported, legacy: bool) -> bool {
    match level {
        // Lines 2339 to 2342: `VerificationState::Verified => return Ok(())`.
        Reported::Verified => true,
        // `VerificationState::Unverified(verification_level)`.
        _ => match requirement {
            // Line 2345: `TrustRequirement::Untrusted => true`.
            ReceiveFrom::AnyDevice => true,
            // Lines 2347 to 2385: `TrustRequirement::CrossSignedOrLegacy`.
            ReceiveFrom::CrossSignedOrLegacy => match level {
                // Line 2371: `(UnverifiedIdentity, _) => true`.
                Reported::UnverifiedIdentity => true,
                // Line 2374: `(UnsignedDevice, true) => true`; line 2382:
                // `(UnsignedDevice, false) => false`.
                Reported::UnsignedDevice => legacy,
                // Line 2377: `(None(_), true) => true`; line 2383:
                // `(None(_), false) => false`.
                Reported::NoDeviceInfo => legacy,
                // Lines 2380 and 2381: `(VerificationViolation, _)` and
                // `(MismatchedSender, _)` are `false`.
                _ => false,
            },
            // Lines 2390 to 2397: `TrustRequirement::CrossSigned`.
            ReceiveFrom::CrossSigned => level is UnverifiedIdentity,
        },
    }
}

/// KS-22. Whether a pooled result is shown: the decrypting account's
/// requirement is at least as strict as the requester's, or the state it
/// reports meets the requester's requirement without the legacy exception.
pub closed spec fn spec_show_pooled(
    requester: ReceiveFrom,
    decrypter: ReceiveFrom,
    level: Reported,
) -> bool {
    at_least_as_strict(decrypter, requester) || meets_without_legacy(requester, level)
}

/// KS-24. Whether an action on a row needs the user's confirmation: the row
/// was decrypted by the pool, and the action is not a read receipt.
pub closed spec fn spec_needs_confirmation(action: RowAction, row: Provenance) -> bool {
    row is Pooled && !(action is ReadReceipt)
}

/// KS-25. The download plan of a setting: the one-time download always, and
/// kyubi's own fetch for the account's own rows under
/// `once-and-per-message`.
pub closed spec fn spec_download_plan(setting: BackupDownload) -> DownloadPlan {
    DownloadPlan { one_shot: true, own_row_fetch: setting is OnceAndPerMessage }
}

/// KS-25. Whether one key may be fetched from a backup: for the account's own
/// row, under a plan with the own-row fetch, and never for a pooled attempt.
pub closed spec fn spec_fetch_allowed(plan: DownloadPlan, cause: FetchCause) -> bool {
    cause is OwnRow && plan.own_row_fetch
}

/// KS-29. Whether the pool takes a row that could not be decrypted: one that
/// lacks a key, for a missing session or an unknown message index.
pub closed spec fn spec_pool_eligible(reason: UtdReason) -> bool {
    reason is MissingSession || reason is UnknownIndex
}

/// Whether a received key is the key of a waiting row: the same room and the
/// same session.
spec fn key_matches(key: KeyModel, row: RowModel) -> bool {
    key.room == row.room && key.session == row.session
}

/// KS-27. Whether a waiting row's room and session are among the received
/// keys.
pub closed spec fn key_received(keys: Seq<KeyModel>, row: RowModel) -> bool {
    exists|k: int| 0 <= k < keys.len() && key_matches(#[trigger] keys[k], row)
}

/// KS-27. Whether a waiting row is asked again when `received_by` receives
/// `keys`: its room and session are among them, and `received_by` is a
/// candidate for the row's requester.
pub closed spec fn retried(
    f: ProfileFactsModel,
    received_by: AcctId,
    keys: Seq<KeyModel>,
    row: RowModel,
) -> bool {
    key_received(keys, row) && is_candidate(f.facts_for(row.requester), received_by)
}

/// Whether entry `j` qualifies and comes after the entry listed last.
spec fn waiting(
    members: Seq<MemberModel>,
    requester: AcctId,
    rp: int,
    last: Option<usize>,
    j: int,
) -> bool {
    pools_with(members, requester, rp, j) && after_last(members, last, j)
}

/// Whether entry `j` comes after the entry listed last, if there is one.
spec fn after_last(members: Seq<MemberModel>, last: Option<usize>, j: int) -> bool {
    match last {
        Some(l) => key_before(members[l as int], members[j]),
        None => true,
    }
}

/// Whether account `c` has an entry that qualifies, given the requester's
/// entry `rp`.
spec fn qualifying(members: Seq<MemberModel>, requester: AcctId, rp: int, c: AcctId) -> bool {
    exists|j: int| #[trigger] pools_with(members, requester, rp, j) && members[j].acct == c
}

/// One registered account as the policy reads it.
pub ghost struct MemberModel {
    /// The account.
    pub acct: AcctId,
    /// The name of the profile the account belongs to.
    pub profile: Seq<char>,
    /// The registry's `order`.
    pub order: u32,
    /// Whether the account is signed in.
    pub signed_in: bool,
    /// Whether the account is unlocked.
    pub unlocked: bool,
}

/// The facts of one question to the pool: who asks, every registered account,
/// and whether the pool is on for the requester's profile.
pub ghost struct PoolModel {
    /// The account that could not decrypt.
    pub requester: AcctId,
    /// Every registered account.
    pub members: Seq<MemberModel>,
    /// `key_pool.enabled`, resolved for the requester's profile.
    pub enabled: bool,
}

/// The facts of a pool without a requester.
pub ghost struct ProfileFactsModel {
    /// Every registered account.
    pub members: Seq<MemberModel>,
    /// `key_pool.enabled`, resolved for one profile.
    pub enabled: bool,
}

impl ProfileFactsModel {
    /// The facts with a requester.
    pub open spec fn facts_for(self, requester: AcctId) -> PoolModel {
        PoolModel { requester, members: self.members, enabled: self.enabled }
    }
}

/// What a [`KeyPoolPermit`] names.
pub ghost struct PermitModel {
    /// The account that could not decrypt.
    pub requester: AcctId,
    /// The account that decrypts for it.
    pub decrypter: AcctId,
    /// The text of the room's ID.
    pub room: Seq<char>,
}

/// One received key as the policy reads it.
pub ghost struct KeyModel {
    /// The text of the room's ID.
    pub room: Seq<char>,
    /// The session ID.
    pub session: Seq<char>,
}

/// One waiting row as the policy reads it.
pub ghost struct RowModel {
    /// The account whose timeline holds the row.
    pub requester: AcctId,
    /// The text of the room's ID.
    pub room: Seq<char>,
    /// The session ID of the row's event.
    pub session: Seq<char>,
}

/// A local account, named by its `acct-id`: the UUID after `acct-`, as the
/// 128-bit number its 32 hexadecimal digits write (`Uuid::as_u128` in the
/// shell). The order of the numbers is the order of the `acct-id`s as text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct AcctId {
    raw: u128,
}

impl AcctId {
    /// The number of the `acct-id`, as a spec value.
    pub closed spec fn spec_raw(&self) -> u128 {
        self.raw
    }

    /// Wraps the number of an `acct-id`.
    pub fn new(raw: u128) -> (r: AcctId)
        ensures
            r.spec_raw() == raw,
    {
        AcctId { raw }
    }

    /// The number of the `acct-id`.
    pub fn raw(self) -> (r: u128)
        ensures
            r == self.spec_raw(),
    {
        self.raw
    }

    /// Whether two accounts are the same.
    fn same(self, other: AcctId) -> (r: bool)
        ensures
            r == (self == other),
    {
        self.raw == other.raw
    }
}

/// One registered account: where it is in the registry, and whether its
/// actor runs a client that is signed in and unlocked.
pub struct PoolMember {
    /// The account.
    pub acct: AcctId,
    /// The name of the profile the account belongs to (D37).
    pub profile: String,
    /// The registry's `order`.
    pub order: u32,
    /// Whether the account is signed in.
    pub signed_in: bool,
    /// Whether the account is unlocked.
    pub unlocked: bool,
}

impl View for PoolMember {
    type V = MemberModel;

    open spec fn view(&self) -> MemberModel {
        MemberModel {
            acct: self.acct,
            profile: self.profile@,
            order: self.order,
            signed_in: self.signed_in,
            unlocked: self.unlocked,
        }
    }
}

/// Why a list of accounts is not the facts of a pool.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FactsError {
    /// The list names this account twice.
    ListedTwice(AcctId),
}

/// The facts of one question to the pool: the requester, every registered
/// account, and `key_pool.enabled` as resolved for the requester's profile.
/// Only [`PoolFacts::new`] makes one, and only from a list that names no
/// account twice.
pub struct PoolFacts {
    /// The account that could not decrypt.
    requester: AcctId,
    /// Every registered account.
    members: Vec<PoolMember>,
    /// `key_pool.enabled`, resolved for the requester's profile.
    enabled: bool,
}

impl View for PoolFacts {
    type V = PoolModel;

    closed spec fn view(&self) -> PoolModel {
        PoolModel {
            requester: self.requester,
            members: members_model(self.members@),
            enabled: self.enabled,
        }
    }
}

impl PoolFacts {
    /// The list names no account twice.
    #[verifier::type_invariant]
    spec fn accounts_listed_once(self) -> bool {
        listed_once(members_model(self.members@))
    }

    /// Checks the facts of one question to the pool: `requester` is the
    /// account that could not decrypt, `members` holds every registered
    /// account, and `enabled` is `key_pool.enabled` as resolved for the
    /// requester's profile.
    ///
    /// The answer is `Ok` exactly when `members` names no account twice, and
    /// the facts are then the arguments, unchanged. KS-28: no precondition
    /// and no panic.
    ///
    /// # Errors
    ///
    /// [`FactsError::ListedTwice`] with an account the list names twice.
    pub fn new(requester: AcctId, members: Vec<PoolMember>, enabled: bool) -> (r: Result<
        PoolFacts,
        FactsError,
    >)
        ensures
            r is Ok <==> listed_once(members_model(members@)),
            r is Ok <==> forall|i: int, j: int|
                0 <= i < j < members@.len() ==> (#[trigger] members@[i]).acct != (
                #[trigger] members@[j]).acct,
            r matches Ok(f) ==> f@ == (PoolModel {
                requester,
                members: members_model(members@),
                enabled,
            }),
            r matches Err(FactsError::ListedTwice(acct)) ==> exists|i: int, j: int|
                0 <= i < j < members@.len() && (#[trigger] members@[i]).acct == acct && (
                #[trigger] members@[j]).acct == acct,
    {
        proof {
            lemma_listed_once_of_a_list(members@);
        }
        match first_repeat(members.as_slice()) {
            Some(acct) => Err(FactsError::ListedTwice(acct)),
            None => Ok(PoolFacts { requester, members, enabled }),
        }
    }

    /// The account that could not decrypt.
    pub fn requester(&self) -> (acct: AcctId)
        ensures
            acct == self@.requester,
    {
        self.requester
    }

    /// Whether the pool is on for the requester's profile.
    pub fn enabled(&self) -> (enabled: bool)
        ensures
            enabled == self@.enabled,
    {
        self.enabled
    }

    /// The number of registered accounts, each listed once.
    pub fn member_count(&self) -> (count: usize)
        ensures
            count == self@.members.len(),
            listed_once(self@.members),
    {
        proof {
            use_type_invariant(self);
        }
        self.members.len()
    }
}

/// The facts of a pool without a requester: every registered account, and
/// `key_pool.enabled` as resolved for the profile of the account
/// [`retry_targets`] is asked about. Only [`ProfileFacts::new`] makes one,
/// and only from a list that names no account twice.
pub struct ProfileFacts {
    /// Every registered account.
    members: Vec<PoolMember>,
    /// `key_pool.enabled`, resolved for one profile.
    enabled: bool,
}

impl View for ProfileFacts {
    type V = ProfileFactsModel;

    closed spec fn view(&self) -> ProfileFactsModel {
        ProfileFactsModel { members: members_model(self.members@), enabled: self.enabled }
    }
}

impl ProfileFacts {
    /// The list names no account twice.
    #[verifier::type_invariant]
    spec fn accounts_listed_once(self) -> bool {
        listed_once(members_model(self.members@))
    }

    /// Checks the facts of a pool without a requester: `members` holds every
    /// registered account, and `enabled` is `key_pool.enabled` as resolved
    /// for the profile of the account that received keys.
    ///
    /// The answer is `Ok` exactly when `members` names no account twice, and
    /// the facts are then the arguments, unchanged. KS-28: no precondition
    /// and no panic.
    ///
    /// # Errors
    ///
    /// [`FactsError::ListedTwice`] with an account the list names twice.
    pub fn new(members: Vec<PoolMember>, enabled: bool) -> (r: Result<ProfileFacts, FactsError>)
        ensures
            r is Ok <==> listed_once(members_model(members@)),
            r is Ok <==> forall|i: int, j: int|
                0 <= i < j < members@.len() ==> (#[trigger] members@[i]).acct != (
                #[trigger] members@[j]).acct,
            r matches Ok(f) ==> f@ == (ProfileFactsModel {
                members: members_model(members@),
                enabled,
            }),
            r matches Err(FactsError::ListedTwice(acct)) ==> exists|i: int, j: int|
                0 <= i < j < members@.len() && (#[trigger] members@[i]).acct == acct && (
                #[trigger] members@[j]).acct == acct,
    {
        proof {
            lemma_listed_once_of_a_list(members@);
        }
        match first_repeat(members.as_slice()) {
            Some(acct) => Err(FactsError::ListedTwice(acct)),
            None => Ok(ProfileFacts { members, enabled }),
        }
    }

    /// Whether the pool is on for the profile.
    pub fn enabled(&self) -> (enabled: bool)
        ensures
            enabled == self@.enabled,
    {
        self.enabled
    }

    /// The number of registered accounts, each listed once.
    pub fn member_count(&self) -> (count: usize)
        ensures
            count == self@.members.len(),
            listed_once(self@.members),
    {
        proof {
            use_type_invariant(self);
        }
        self.members.len()
    }
}

/// The permission for one account to decrypt, in its own client, events of
/// one room for another account of its profile. Only [`permit`] issues one,
/// it cannot be copied, and the decrypting actor's call takes it by value
/// (KS-21, KS-26).
pub struct KeyPoolPermit {
    /// The account that could not decrypt.
    requester: AcctId,
    /// The account that decrypts for it.
    decrypter: AcctId,
    /// The room whose events may be decrypted.
    room: RoomId,
    /// The facts the permit was issued under. It is ghost state, erased from
    /// the built code; the underscore tells rustc the field is unread there
    /// on purpose.
    _issued: Ghost<PoolModel>,
}

impl View for KeyPoolPermit {
    type V = PermitModel;

    closed spec fn view(&self) -> PermitModel {
        PermitModel { requester: self.requester, decrypter: self.decrypter, room: self.room.text() }
    }
}

impl KeyPoolPermit {
    /// The facts this permit was issued under.
    pub closed spec fn issued_under(self) -> PoolModel {
        self._issued@
    }

    /// KS-26. The decrypter was a candidate for the requester under the facts
    /// the permit was issued under.
    #[verifier::type_invariant]
    spec fn issued_to_a_candidate(self) -> bool {
        permit_ok(self@, self._issued@)
    }

    /// The account that could not decrypt, and that shows the result.
    ///
    /// KS-26: it is not the decrypter, and the permit satisfies its
    /// invariant.
    pub fn requester(&self) -> (acct: AcctId)
        ensures
            acct == self@.requester,
            acct != self@.decrypter,
            permit_ok(self@, self.issued_under()),
    {
        proof {
            use_type_invariant(self);
        }
        self.requester
    }

    /// The account that decrypts. The actor that takes the permit checks
    /// that this is its own account.
    ///
    /// KS-26: it is not the requester, it was a candidate for the requester
    /// when the permit was issued, and the permit satisfies its invariant.
    pub fn decrypter(&self) -> (acct: AcctId)
        ensures
            acct == self@.decrypter,
            acct != self@.requester,
            is_candidate(self.issued_under(), acct),
            permit_ok(self@, self.issued_under()),
    {
        proof {
            use_type_invariant(self);
        }
        self.decrypter
    }

    /// The room whose events the decrypter may decrypt under this permit.
    pub fn room(&self) -> (room: &RoomId)
        ensures
            room.text() == self@.room,
            permit_ok(self@, self.issued_under()),
    {
        proof {
            use_type_invariant(self);
        }
        &self.room
    }
}

/// The resolved `encryption.receive_from` of an account: the trust it
/// requires of a sender's device before its client returns an event.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReceiveFrom {
    /// `cross-signed`: the SDK's `TrustRequirement::CrossSigned`.
    CrossSigned,
    /// `cross-signed-or-legacy`: the SDK's
    /// `TrustRequirement::CrossSignedOrLegacy`.
    CrossSignedOrLegacy,
    /// `any-device`: the SDK's `TrustRequirement::Untrusted`.
    AnyDevice,
}

/// The verification state of a decrypted event as the decrypting account
/// reports it: the SDK's `VerificationState`, with the levels of its
/// `Unverified` variant.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reported {
    /// `VerificationState::Verified`.
    Verified,
    /// `VerificationLevel::UnverifiedIdentity`.
    UnverifiedIdentity,
    /// `VerificationLevel::UnsignedDevice`.
    UnsignedDevice,
    /// `VerificationLevel::None`, whatever its reason.
    NoDeviceInfo,
    /// `VerificationLevel::VerificationViolation`.
    VerificationViolation,
    /// `VerificationLevel::MismatchedSender`.
    MismatchedSender,
}

/// What the user does with a timeline row.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RowAction {
    /// Replies to it.
    Reply,
    /// Quotes it.
    Quote,
    /// Reacts to it.
    React,
    /// Forwards it.
    Forward,
    /// Sends a read receipt for it.
    ReadReceipt,
}

/// Whose keys decrypted a row.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Provenance {
    /// The account's own.
    Own,
    /// Another account's, through the pool.
    Pooled,
}

/// The resolved `encryption.backup_download` of an account.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BackupDownload {
    /// `once`: the whole backup, once.
    Once,
    /// `once-and-per-message`: that, and one key at a time for the account's
    /// own rows.
    OnceAndPerMessage,
}

/// Why one key would be fetched from an account's backup.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FetchCause {
    /// A row of the account's own timeline could not be decrypted.
    OwnRow,
    /// The account was asked to decrypt for another, and could not.
    PooledAttempt,
}

/// How an account downloads its key backup (KS-25).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DownloadPlan {
    /// Whether the client is built to download the whole backup once: the
    /// SDK's `BackupDownloadStrategy::OneShot`.
    pub one_shot: bool,
    /// Whether kyubi fetches one key at a time for the account's own rows.
    pub own_row_fetch: bool,
}

/// Why an event could not be decrypted, as far as the pool reads the SDK's
/// `UnableToDecryptReason`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UtdReason {
    /// `MissingMegolmSession`: the account has no key for the session.
    MissingSession,
    /// `UnknownMegolmMessageIndex`: the account's key starts at a later
    /// message.
    UnknownIndex,
    /// `SenderIdentityNotTrusted`: the account's own trust requirement
    /// refused the sender.
    SenderNotTrusted,
    /// Any other reason.
    Other,
}

/// One key an account received: its room and its session.
pub struct ReceivedKey {
    /// The room.
    pub room: RoomId,
    /// The session ID.
    pub session: String,
}

impl View for ReceivedKey {
    type V = KeyModel;

    open spec fn view(&self) -> KeyModel {
        KeyModel { room: self.room.text(), session: self.session@ }
    }
}

/// One row that waits for a key: a row of `requester`'s timeline that the
/// pool takes (KS-29) and that nothing has decrypted yet.
pub struct PendingRow {
    /// The account whose timeline holds the row.
    pub requester: AcctId,
    /// The room.
    pub room: RoomId,
    /// The session ID of the row's event.
    pub session: String,
}

impl View for PendingRow {
    type V = RowModel;

    open spec fn view(&self) -> RowModel {
        RowModel { requester: self.requester, room: self.room.text(), session: self.session@ }
    }
}

/// Whether two texts are the same. It compares their UTF-8 bytes: under
/// `-V check-api-safety` the pinned Verus panics on a call to `String`'s `==`
/// (docs/implementation/verus.md, Kyubi gotchas).
fn same_text(left: &str, right: &str) -> (same: bool)
    ensures
        same == (left@ == right@),
{
    let left_bytes = left.as_bytes();
    let right_bytes = right.as_bytes();
    if left_bytes.len() != right_bytes.len() {
        return false;
    }
    let mut at: usize = 0;
    while at < left_bytes.len()
        invariant
            left_bytes@ == vstd::utf8::encode_utf8(left@),
            right_bytes@ == vstd::utf8::encode_utf8(right@),
            left_bytes@.len() == right_bytes@.len(),
            at <= left_bytes@.len(),
            forall|t: int| 0 <= t < at ==> left_bytes@[t] == right_bytes@[t],
        decreases left_bytes@.len() - at,
    {
        if left_bytes[at] != right_bytes[at] {
            return false;
        }
        at += 1;
    }
    proof {
        // Equal encodings decode to equal texts.
        assert(left_bytes@ =~= right_bytes@);
        vstd::utf8::encode_utf8_decode_utf8(left@);
        vstd::utf8::encode_utf8_decode_utf8(right@);
    }
    true
}

/// An account that the list names twice, if there is one.
fn first_repeat(members: &[PoolMember]) -> (r: Option<AcctId>)
    ensures
        r is None <==> listed_once(members_model(members@)),
        r matches Some(acct) ==> exists|i: int, j: int|
            0 <= i < j < members@.len() && (#[trigger] members@[i]).acct == acct && (
            #[trigger] members@[j]).acct == acct,
{
    let ghost ms = members_model(members@);
    let mut i: usize = 0;
    while i < members.len()
        invariant
            ms == members_model(members@),
            i <= members@.len(),
            forall|x: int, y: int|
                0 <= x < i && x < y < ms.len() ==> (#[trigger] ms[x]).acct != (
                #[trigger] ms[y]).acct,
        decreases members@.len() - i,
    {
        let mut j: usize = i + 1;
        while j < members.len()
            invariant
                ms == members_model(members@),
                i < members@.len(),
                i < j <= members@.len(),
                forall|y: int| i < y < j ==> ms[i as int].acct != (#[trigger] ms[y]).acct,
            decreases members@.len() - j,
        {
            if members[i].acct.same(members[j].acct) {
                proof {
                    assert(ms[i as int].acct == ms[j as int].acct);
                }
                return Some(members[i].acct);
            }
            j += 1;
        }
        i += 1;
    }
    None
}

/// The place of an account in a list, if it is listed.
fn find_member(members: &[PoolMember], acct: AcctId) -> (r: Option<usize>)
    ensures
        r matches Some(i) ==> i < members@.len() && members_model(members@)[i as int].acct == acct,
        r is None ==> forall|i: int|
            0 <= i < members@.len() ==> (#[trigger] members_model(members@)[i]).acct != acct,
{
    let mut at: usize = 0;
    while at < members.len()
        invariant
            at <= members@.len(),
            forall|i: int| 0 <= i < at ==> (#[trigger] members_model(members@)[i]).acct != acct,
        decreases members@.len() - at,
    {
        if members[at].acct.same(acct) {
            return Some(at);
        }
        at += 1;
    }
    None
}

/// Whether entry `j` is a candidate for the requester, whose entry is `rp`.
fn qualifies_at(members: &[PoolMember], requester: AcctId, rp: usize, j: usize) -> (r: bool)
    requires
        rp < members@.len(),
        j < members@.len(),
        members_model(members@)[rp as int].acct == requester,
    ensures
        r == pools_with(members_model(members@), requester, rp as int, j as int),
{
    let entry = &members[j];
    !entry.acct.same(requester) && entry.signed_in && entry.unlocked && same_text(
        entry.profile.as_str(),
        members[rp].profile.as_str(),
    )
}

/// Whether one entry comes before another.
fn key_precedes(a: &PoolMember, b: &PoolMember) -> (r: bool)
    ensures
        r == key_before(a@, b@),
{
    a.order < b.order || (a.order == b.order && a.acct.raw < b.acct.raw)
}

/// The first, in the order of the candidate list, of the entries that qualify
/// and come after the entry listed last.
fn next_candidate(
    members: &[PoolMember],
    requester: AcctId,
    rp: usize,
    last: Option<usize>,
) -> (best: Option<usize>)
    requires
        rp < members@.len(),
        members_model(members@)[rp as int].acct == requester,
        last matches Some(l) ==> l < members@.len(),
    ensures
        best matches Some(b) ==> b < members@.len() && waiting(
            members_model(members@),
            requester,
            rp as int,
            last,
            b as int,
        ) && forall|k: int| #[trigger]
            waiting(members_model(members@), requester, rp as int, last, k) ==> !key_before(
                members_model(members@)[k],
                members_model(members@)[b as int],
            ),
        best is None ==> forall|k: int|
            !#[trigger] waiting(members_model(members@), requester, rp as int, last, k),
{
    let ghost ms = members_model(members@);
    let mut best: Option<usize> = None;
    let mut j: usize = 0;
    while j < members.len()
        invariant
            ms == members_model(members@),
            j <= members@.len(),
            rp < members@.len(),
            ms[rp as int].acct == requester,
            last matches Some(l) ==> l < members@.len(),
            best matches Some(b) ==> b < j && waiting(ms, requester, rp as int, last, b as int)
                && forall|k: int|
                0 <= k < j && #[trigger] waiting(ms, requester, rp as int, last, k) ==> !key_before(
                    ms[k],
                    ms[b as int],
                ),
            best is None ==> forall|k: int|
                0 <= k < j ==> !#[trigger] waiting(ms, requester, rp as int, last, k),
        decreases members@.len() - j,
    {
        let after = match last {
            Some(l) => key_precedes(&members[l], &members[j]),
            None => true,
        };
        if after && qualifies_at(members, requester, rp, j) {
            let better = match best {
                Some(b) => key_precedes(&members[j], &members[b]),
                None => true,
            };
            if better {
                best = Some(j);
            }
        }
        j += 1;
    }
    best
}

/// The accounts whose entries qualify, given the requester's entry `rp`, each
/// once, in the order of the candidate list.
fn sorted_candidates(members: &[PoolMember], requester: AcctId, rp: usize) -> (r: Vec<AcctId>)
    requires
        listed_once(members_model(members@)),
        rp < members@.len(),
        members_model(members@)[rp as int].acct == requester,
    ensures
        forall|x: int|
            0 <= x < r@.len() ==> qualifying(
                members_model(members@),
                requester,
                rp as int,
                #[trigger] r@[x],
            ),
        forall|c: AcctId| #[trigger]
            qualifying(members_model(members@), requester, rp as int, c) ==> r@.contains(c),
        forall|x: int, y: int|
            0 <= x < y < r@.len() ==> listed_before(
                members_model(members@),
                #[trigger] r@[x],
                #[trigger] r@[y],
            ),
{
    let ghost ms = members_model(members@);
    let mut out: Vec<AcctId> = Vec::new();
    // The places of the entries listed so far.
    let ghost mut picked: Seq<int> = Seq::empty();
    let mut last: Option<usize> = None;
    let mut done = false;
    while !done
        invariant
            ms == members_model(members@),
            listed_once(ms),
            rp < members@.len(),
            ms[rp as int].acct == requester,
            picked.len() == out@.len(),
            forall|x: int|
                0 <= x < picked.len() ==> pools_with(ms, requester, rp as int, #[trigger] picked[x])
                    && out@[x] == ms[picked[x]].acct,
            forall|x: int, y: int|
                0 <= x < y < picked.len() ==> key_before(
                    ms[#[trigger] picked[x]],
                    ms[#[trigger] picked[y]],
                ),
            last matches Some(l) ==> picked.len() > 0 && picked[picked.len() - 1] == l,
            last is None ==> picked.len() == 0,
            forall|j: int| #[trigger]
                pools_with(ms, requester, rp as int, j) && !after_last(ms, last, j)
                    ==> picked.contains(j),
            done ==> forall|j: int| #[trigger]
                pools_with(ms, requester, rp as int, j) ==> picked.contains(j),
        decreases
                (if done {
                    0int
                } else {
                    1int
                }),
                (if last is None {
                    1int
                } else {
                    0int
                }),
                (match last {
                    Some(l) => u32::MAX - ms[l as int].order,
                    None => 0int,
                }),
                (match last {
                    Some(l) => u128::MAX - ms[l as int].acct.spec_raw(),
                    None => 0int,
                }),
    {
        match next_candidate(members, requester, rp, last) {
            None => {
                proof {
                    assert forall|j: int| #[trigger]
                        pools_with(ms, requester, rp as int, j) implies picked.contains(j) by {
                        assert(!waiting(ms, requester, rp as int, last, j));
                    }
                }
                done = true;
            },
            Some(b) => {
                proof {
                    assert forall|j: int| #[trigger]
                        pools_with(ms, requester, rp as int, j) && !key_before(
                            ms[b as int],
                            ms[j],
                        ) implies picked.push(b as int).contains(j) by {
                        if after_last(ms, last, j) {
                            // Entry `j` waited too, so it does not come before
                            // `b`; nor does `b` come before it. They are one
                            // entry.
                            assert(waiting(ms, requester, rp as int, last, j));
                            assert(picked.push(b as int)[picked.len() as int] == j);
                        } else {
                            let x = choose|x: int| 0 <= x < picked.len() && picked[x] == j;
                            assert(picked.push(b as int)[x] == j);
                        }
                    }
                }
                out.push(members[b].acct);
                proof {
                    picked = picked.push(b as int);
                }
                last = Some(b);
            },
        }
    }
    proof {
        assert forall|x: int| 0 <= x < out@.len() implies qualifying(
            ms,
            requester,
            rp as int,
            #[trigger] out@[x],
        ) by {
            assert(pools_with(ms, requester, rp as int, picked[x]));
        }
        assert forall|x: int, y: int| 0 <= x < y < out@.len() implies listed_before(
            ms,
            #[trigger] out@[x],
            #[trigger] out@[y],
        ) by {
            assert(in_order(ms, picked[x], picked[y]));
        }
    }
    out
}

/// Whether `acct` is a candidate for `requester`.
fn check_candidate(members: &[PoolMember], enabled: bool, requester: AcctId, acct: AcctId) -> (r:
    bool)
    requires
        listed_once(members_model(members@)),
    ensures
        r == is_candidate(PoolModel { requester, members: members_model(members@), enabled }, acct),
{
    let ghost f = PoolModel { requester, members: members_model(members@), enabled };
    if !enabled {
        return false;
    }
    match find_member(members, requester) {
        None => false,
        Some(rp) => match find_member(members, acct) {
            None => false,
            Some(j) => {
                let r = qualifies_at(members, requester, rp, j);
                proof {
                    if r {
                        // The witness of `is_candidate`, named for the facts
                        // as the `ensures` writes them.
                        assert(pools_with(f.members, f.requester, rp as int, j as int));
                    }
                }
                r
            },
        },
    }
}

/// Whether a row's room and session are among the keys.
fn key_listed(keys: &[ReceivedKey], row: &PendingRow) -> (r: bool)
    ensures
        r == key_received(keys_model(keys@), row@),
{
    let mut k: usize = 0;
    while k < keys.len()
        invariant
            k <= keys@.len(),
            forall|x: int| 0 <= x < k ==> !key_matches(#[trigger] keys_model(keys@)[x], row@),
        decreases keys@.len() - k,
    {
        let key = &keys[k];
        if same_text(key.room.as_str(), row.room.as_str()) && same_text(
            key.session.as_str(),
            row.session.as_str(),
        ) {
            proof {
                assert(key_matches(keys_model(keys@)[k as int], row@));
            }
            return true;
        }
        k += 1;
    }
    false
}

/// Decides whether the pool takes a row that could not be decrypted, from
/// the reason the requesting account's own client gave.
///
/// KS-29: the answer is `true` exactly for a missing session and an unknown
/// message index. A row the account refused for sender trust, and a row that
/// failed for any other reason, is never pooled. KS-28: no precondition and
/// no panic.
pub fn pool_eligible(reason: UtdReason) -> (r: bool)
    ensures
        r == spec_pool_eligible(reason),
        r <==> reason is MissingSession || reason is UnknownIndex,
        reason is SenderNotTrusted || reason is Other ==> !r,
{
    match reason {
        UtdReason::MissingSession | UtdReason::UnknownIndex => true,
        UtdReason::SenderNotTrusted | UtdReason::Other => false,
    }
}

/// Decides which accounts are asked to decrypt for the requester, and in
/// which order.
///
/// KS-17: the answer holds exactly the candidates, the other accounts of the
/// requester's profile that are signed in and unlocked. The requester is
/// never among them, and there is none when `key_pool.enabled` is off or the
/// requester is not listed. KS-18: none is of another profile. KS-19: each
/// candidate is listed once, ordered by the registry's `order` and then by
/// `acct-id`. KS-28: no precondition and no panic.
pub fn candidates(f: &PoolFacts) -> (r: Vec<AcctId>)
    ensures
        candidate_list(f@, r@),
        // KS-17. Exactly the candidates.
        r@.to_iset() == candidate_set(f@),
        forall|c: AcctId| #![trigger r@.contains(c)] r@.contains(c) <==> is_candidate(f@, c),
        !f@.enabled ==> r@.len() == 0,
        !r@.contains(f@.requester),
        // KS-19. Each once, in order.
        r@.no_duplicates(),
        forall|x: int, y: int|
            0 <= x < y < r@.len() ==> listed_before(f@.members, #[trigger] r@[x], #[trigger] r@[y]),
        listed_once(f@.members),
{
    proof {
        use_type_invariant(f);
    }
    let members = f.members.as_slice();
    let ghost fm = f@;
    let ghost ms = members_model(members@);
    if f.enabled {
        match find_member(members, f.requester) {
            Some(rp) => {
                let out = sorted_candidates(members, f.requester, rp);
                proof {
                    assert forall|c: AcctId| #[trigger] is_candidate(fm, c) implies qualifying(
                        ms,
                        fm.requester,
                        rp as int,
                        c,
                    ) by {}
                }
                out
            },
            None => Vec::new(),
        }
    } else {
        Vec::new()
    }
}

/// Issues the permit for `decrypter` to decrypt events of `room` for the
/// requester, in its own client.
///
/// KS-21: the answer is a permit exactly when `decrypter` is a candidate, and
/// the permit names the requester of `f`, `decrypter` and `room`. KS-18: so
/// no permit names an account of another profile. KS-26: the permit satisfies
/// its invariant under `f`. KS-28: no precondition and no panic.
pub fn permit(f: &PoolFacts, decrypter: AcctId, room: RoomId) -> (r: Option<KeyPoolPermit>)
    ensures
        r is Some <==> candidate_set(f@).contains(decrypter),
        r is Some <==> is_candidate(f@, decrypter),
        r matches Some(p) ==> {
            &&& p@ == PermitModel { requester: f@.requester, decrypter, room: room.text() }
            &&& p.issued_under() == f@
            &&& permit_ok(p@, f@)
            &&& p@.requester != p@.decrypter
        },
{
    proof {
        use_type_invariant(f);
    }
    if check_candidate(f.members.as_slice(), f.enabled, f.requester, decrypter) {
        Some(KeyPoolPermit { requester: f.requester, decrypter, room, _issued: Ghost(f@) })
    } else {
        None
    }
}

/// Decides whether the requesting account may show what another account
/// decrypted. `requester` and `decrypter` are the two accounts' resolved
/// `encryption.receive_from`, and `level` is the verification state of the
/// result as the decrypting account reports it.
///
/// KS-22: the answer is `true` exactly when the decrypter's requirement is at
/// least as strict as the requester's, or the reported state meets the
/// requester's requirement without the legacy exception. So whatever the
/// session's legacy flag, a result the decrypter's client returned is shown
/// only if the requester's own requirement accepts the reported state; and
/// with `requester` `CrossSigned` it is shown only when `decrypter` is
/// `CrossSigned` or the state is `Verified` or `UnverifiedIdentity`. KS-28:
/// no precondition and no panic.
pub fn show_pooled(requester: ReceiveFrom, decrypter: ReceiveFrom, level: Reported) -> (r: bool)
    ensures
        r == spec_show_pooled(requester, decrypter, level),
        r == (at_least_as_strict(decrypter, requester) || meets_without_legacy(requester, level)),
        // KS-22. Over the arguments.
        r <==> requester is AnyDevice || decrypter is CrossSigned || (
        decrypter is CrossSignedOrLegacy && requester is CrossSignedOrLegacy) || level is Verified
            || level is UnverifiedIdentity,
        // KS-22. Strict trust is never loosened.
        r ==> forall|legacy: bool| #[trigger]
            sdk_accepts(decrypter, level, legacy) ==> sdk_accepts(requester, level, legacy),
        r && requester is CrossSigned ==> decrypter is CrossSigned || level is Verified
            || level is UnverifiedIdentity,
{
    let strict_enough = match requester {
        ReceiveFrom::AnyDevice => true,
        ReceiveFrom::CrossSignedOrLegacy => !matches!(decrypter, ReceiveFrom::AnyDevice),
        ReceiveFrom::CrossSigned => matches!(decrypter, ReceiveFrom::CrossSigned),
    };
    let meets = matches!(requester, ReceiveFrom::AnyDevice)
        || matches!(
        level,
        Reported::Verified | Reported::UnverifiedIdentity
    );
    strict_enough || meets
}

/// Decides whether an action on a row needs the user's confirmation first.
///
/// KS-24: the answer is `true` exactly when the row was decrypted by the pool
/// and the action is a reply, a quote, a reaction or a forward. A read
/// receipt never needs it, and no action on a row the account decrypted
/// itself does. KS-28: no precondition and no panic.
pub fn needs_confirmation(action: RowAction, row: Provenance) -> (r: bool)
    ensures
        r == spec_needs_confirmation(action, row),
        r <==> row is Pooled && (action is Reply || action is Quote || action is React
            || action is Forward),
        action is ReadReceipt ==> !r,
        row is Own ==> !r,
{
    match row {
        Provenance::Own => false,
        Provenance::Pooled => match action {
            RowAction::Reply | RowAction::Quote | RowAction::React | RowAction::Forward => true,
            RowAction::ReadReceipt => false,
        },
    }
}

/// Decides how an account downloads its key backup, from its resolved
/// `encryption.backup_download`. The client builder asks when it builds the
/// account's client.
///
/// KS-25: every plan asks for the one-time download, and the own-row fetch is
/// on exactly under `once-and-per-message`. KS-28: no precondition and no
/// panic.
pub fn download_plan(setting: BackupDownload) -> (plan: DownloadPlan)
    ensures
        plan == spec_download_plan(setting),
        plan.one_shot,
        plan.own_row_fetch <==> setting is OnceAndPerMessage,
{
    DownloadPlan {
        one_shot: true,
        own_row_fetch: matches!(setting, BackupDownload::OnceAndPerMessage),
    }
}

/// Decides whether one key may be fetched from an account's backup, under the
/// plan its client was built with. The actor asks before every such fetch.
///
/// KS-25: the answer is `false` for every pooled attempt, whatever the plan,
/// and `true` for the account's own row exactly when the plan has the own-row
/// fetch. KS-28: no precondition and no panic.
pub fn backup_fetch_allowed(plan: DownloadPlan, cause: FetchCause) -> (r: bool)
    ensures
        r == spec_fetch_allowed(plan, cause),
        r <==> cause is OwnRow && plan.own_row_fetch,
        cause is PooledAttempt ==> !r,
{
    match cause {
        FetchCause::OwnRow => plan.own_row_fetch,
        FetchCause::PooledAttempt => false,
    }
}

/// Decides which waiting rows are asked again when `received_by` receives
/// `keys`. `f` holds every registered account and `key_pool.enabled` as
/// resolved for `received_by`'s profile. The answer holds places in
/// `pending`.
///
/// KS-27: the answer holds exactly the rows whose room and session are among
/// the keys and whose requester has `received_by` as a candidate, each once
/// and in the order of `pending`. So it never holds a row of `received_by`
/// itself or of an account of another profile. KS-28: no precondition and no
/// panic.
pub fn retry_targets(
    f: &ProfileFacts,
    received_by: AcctId,
    keys: &[ReceivedKey],
    pending: &[PendingRow],
) -> (r: Vec<usize>)
    ensures
        listed_once(f@.members),
        // KS-27. Exactly the rows to ask again.
        forall|i: usize|
            #![trigger r@.contains(i)]
            r@.contains(i) <==> i < pending@.len() && retried(
                f@,
                received_by,
                keys_model(keys@),
                rows_model(pending@)[i as int],
            ),
        // Each once, in the order of `pending`.
        forall|a: int, b: int| 0 <= a < b < r@.len() ==> #[trigger] r@[a] < #[trigger] r@[b],
{
    proof {
        use_type_invariant(f);
    }
    let members = f.members.as_slice();
    let enabled = f.enabled;
    let ghost fm = f@;
    let ghost km = keys_model(keys@);
    let ghost rm = rows_model(pending@);
    let mut out: Vec<usize> = Vec::new();
    let mut i: usize = 0;
    while i < pending.len()
        invariant
            i <= pending@.len(),
            listed_once(members_model(members@)),
            fm.members == members_model(members@),
            fm.enabled == enabled,
            km == keys_model(keys@),
            rm == rows_model(pending@),
            forall|a: int|
                0 <= a < out@.len() ==> (#[trigger] out@[a]) < i && retried(
                    fm,
                    received_by,
                    km,
                    rm[out@[a] as int],
                ),
            forall|x: int|
                0 <= x < i && retried(fm, received_by, km, #[trigger] rm[x]) ==> out@.contains(
                    x as usize,
                ),
            forall|a: int, b: int|
                0 <= a < b < out@.len() ==> #[trigger] out@[a] < #[trigger] out@[b],
        decreases pending@.len() - i,
    {
        let row = &pending[i];
        if key_listed(keys, row) && check_candidate(members, enabled, row.requester, received_by) {
            proof {
                assert forall|x: int|
                    0 <= x < i && retried(fm, received_by, km, #[trigger] rm[x]) implies out@.push(
                    i,
                ).contains(x as usize) by {
                    let a = choose|a: int| 0 <= a < out@.len() && out@[a] == x as usize;
                    assert(out@.push(i)[a] == x as usize);
                }
                assert(out@.push(i)[out@.len() as int] == i);
            }
            out.push(i);
        }
        i += 1;
    }
    out
}

/// An account is its number: two accounts are the same exactly when their
/// `acct-id`s write the same number.
pub proof fn lemma_acct_id_is_its_number(a: AcctId, b: AcctId)
    ensures
        a == b <==> a.spec_raw() == b.spec_raw(),
{
}

/// What it means for a list to name no account twice.
pub proof fn lemma_listed_once_means_distinct_accounts(members: Seq<MemberModel>)
    ensures
        listed_once(members) <==> forall|i: int, j: int|
            0 <= i < j < members.len() ==> (#[trigger] members[i]).acct != (
            #[trigger] members[j]).acct,
        listed_once(members) ==> forall|i: int, j: int|
            0 <= i < members.len() && 0 <= j < members.len() && (#[trigger] members[i]).acct == (
            #[trigger] members[j]).acct ==> i == j,
{
}

/// A list of accounts names none twice exactly when its models do.
proof fn lemma_listed_once_of_a_list(members: Seq<PoolMember>)
    ensures
        listed_once(members_model(members)) <==> forall|i: int, j: int|
            0 <= i < j < members.len() ==> (#[trigger] members[i]).acct != (
            #[trigger] members[j]).acct,
{
    let ms = members_model(members);
    if listed_once(ms) {
        assert forall|i: int, j: int| 0 <= i < j < members.len() implies (
        #[trigger] members[i]).acct != (#[trigger] members[j]).acct by {
            assert(ms[i].acct != ms[j].acct);
        }
    }
}

/// Two lists that hold the same accounts, each in the strict order `before`,
/// are one list.
proof fn lemma_sorted_lists_of_one_set_are_equal(
    before: spec_fn(AcctId, AcctId) -> bool,
    a: Seq<AcctId>,
    b: Seq<AcctId>,
)
    requires
        forall|u: AcctId, v: AcctId| !(#[trigger] before(u, v) && before(v, u)),
        forall|x: int, y: int| 0 <= x < y < a.len() ==> before(#[trigger] a[x], #[trigger] a[y]),
        forall|x: int, y: int| 0 <= x < y < b.len() ==> before(#[trigger] b[x], #[trigger] b[y]),
        forall|c: AcctId| a.contains(c) <==> b.contains(c),
    ensures
        a == b,
    decreases a.len(),
{
    if a.len() == 0 {
        if b.len() > 0 {
            assert(b.contains(b[0]));
        }
    } else {
        let top = a.last();
        assert(a.contains(top));
        let p = choose|p: int| 0 <= p < b.len() && b[p] == top;
        if p != b.len() - 1 {
            // Something follows `top` in `b`, and it is in `a`, at or before
            // `top`.
            assert(b.contains(b.last()));
        }
        let a1 = a.drop_last();
        let b1 = b.drop_last();
        assert forall|c: AcctId| a1.contains(c) <==> b1.contains(c) by {
            if a1.contains(c) {
                let q = choose|q: int| 0 <= q < a1.len() && a1[q] == c;
                assert(a.contains(c));
                let s = choose|s: int| 0 <= s < b.len() && b[s] == c;
                assert(b1[s] == c);
            }
            if b1.contains(c) {
                let s = choose|s: int| 0 <= s < b1.len() && b1[s] == c;
                assert(b.contains(c));
                let q = choose|q: int| 0 <= q < a.len() && a[q] == c;
                assert(a1[q] == c);
            }
        }
        lemma_sorted_lists_of_one_set_are_equal(before, a1, b1);
        assert(b =~= b1.push(top));
    }
}

/// A candidate under one list is a candidate under every list that holds the
/// first one's entries, for the same requester and setting.
proof fn lemma_candidates_follow_the_entries(f: PoolModel, g: PoolModel, c: AcctId)
    requires
        g.requester == f.requester,
        g.enabled == f.enabled,
        forall|m: MemberModel| f.members.contains(m) ==> g.members.contains(m),
        is_candidate(f, c),
    ensures
        is_candidate(g, c),
{
    let (i, j) = choose|i: int, j: int| #[trigger]
        pools_with(f.members, f.requester, i, j) && f.members[j].acct == c;
    assert(f.members.contains(f.members[i]));
    assert(f.members.contains(f.members[j]));
    let i2 = choose|i2: int| 0 <= i2 < g.members.len() && g.members[i2] == f.members[i];
    let j2 = choose|j2: int| 0 <= j2 < g.members.len() && g.members[j2] == f.members[j];
    assert(pools_with(g.members, g.requester, i2, j2));
}

/// "Listed before" under one list holds under every list that holds the
/// first one's entries.
proof fn lemma_listed_before_follows_the_entries(
    f: Seq<MemberModel>,
    g: Seq<MemberModel>,
    a: AcctId,
    b: AcctId,
)
    requires
        forall|m: MemberModel| f.contains(m) ==> g.contains(m),
        listed_before(f, a, b),
    ensures
        listed_before(g, a, b),
{
    let (i, j) = choose|i: int, j: int| #[trigger]
        in_order(f, i, j) && f[i].acct == a && f[j].acct == b;
    assert(f.contains(f[i]));
    assert(f.contains(f[j]));
    let i2 = choose|i2: int| 0 <= i2 < g.len() && g[i2] == f[i];
    let j2 = choose|j2: int| 0 <= j2 < g.len() && g[j2] == f[j];
    assert(in_order(g, i2, j2));
}

/// KS-17. Candidates: an account is a candidate exactly when the pool is on,
/// the account is not the requester, and the list holds an entry of the
/// requester and an entry of the account, in the same profile, the account's
/// signed in and unlocked. So the requester is never a candidate, and there
/// is none when `key_pool.enabled` is off or the requester is not listed.
pub proof fn lemma_ks17_candidates_are_the_available_others_of_the_profile(f: PoolModel, c: AcctId)
    ensures
        is_candidate(f, c) <==> f.enabled && c != f.requester && exists|i: int, j: int|
            #![trigger f.members[i], f.members[j]]
            0 <= i < f.members.len() && 0 <= j < f.members.len() && f.members[i].acct == f.requester
                && f.members[j].acct == c && f.members[j].profile == f.members[i].profile
                && f.members[j].signed_in && f.members[j].unlocked,
        candidate_set(f).contains(c) <==> is_candidate(f, c),
        !is_candidate(f, f.requester),
        !f.enabled ==> !is_candidate(f, c),
        (forall|i: int| 0 <= i < f.members.len() ==> (#[trigger] f.members[i]).acct != f.requester)
            ==> !is_candidate(f, c),
{
    if f.enabled && c != f.requester && exists|i: int, j: int|
        #![trigger f.members[i], f.members[j]]
        0 <= i < f.members.len() && 0 <= j < f.members.len() && f.members[i].acct == f.requester
            && f.members[j].acct == c && f.members[j].profile == f.members[i].profile
            && f.members[j].signed_in && f.members[j].unlocked {
        let (i, j) = choose|i: int, j: int|
            #![trigger f.members[i], f.members[j]]
            0 <= i < f.members.len() && 0 <= j < f.members.len() && f.members[i].acct == f.requester
                && f.members[j].acct == c && f.members[j].profile == f.members[i].profile
                && f.members[j].signed_in && f.members[j].unlocked;
        assert(pools_with(f.members, f.requester, i, j));
    }
}

/// KS-18. Profile boundary: in a list that names no account twice, a
/// candidate's entry is in the profile of the requester's entry. So an
/// account in another profile is never a candidate, whatever its `order` and
/// whether or not it is signed in and unlocked.
pub proof fn lemma_ks18_no_candidate_from_another_profile(f: PoolModel, i: int, j: int)
    requires
        listed_once(f.members),
        0 <= i < f.members.len(),
        0 <= j < f.members.len(),
        f.members[i].acct == f.requester,
    ensures
        is_candidate(f, f.members[j].acct) ==> f.members[j].profile == f.members[i].profile
            && f.members[j].signed_in && f.members[j].unlocked,
        f.members[j].profile != f.members[i].profile ==> !is_candidate(f, f.members[j].acct)
            && !candidate_set(f).contains(f.members[j].acct),
{
}

/// KS-19. Order: a candidate list names each candidate once, and each before
/// every candidate whose entry has a greater `order`, or the same `order`
/// and a greater `acct-id`.
pub proof fn lemma_ks19_candidate_list_is_in_order_without_repeats(f: PoolModel, list: Seq<AcctId>)
    requires
        listed_once(f.members),
        candidate_list(f, list),
    ensures
        list.no_duplicates(),
        list.to_iset() == candidate_set(f),
        forall|x: int, y: int, i: int, j: int|
            #![trigger list[x], list[y], f.members[i], f.members[j]]
            0 <= x < y < list.len() && 0 <= i < f.members.len() && 0 <= j < f.members.len()
                && f.members[i].acct == list[x] && f.members[j].acct == list[y]
                ==> f.members[i].order < f.members[j].order || (f.members[i].order
                == f.members[j].order && list[x].spec_raw() < list[y].spec_raw()),
        forall|a: MemberModel, b: MemberModel| #[trigger]
            key_before(a, b) <==> a.order < b.order || (a.order == b.order && a.acct.spec_raw()
                < b.acct.spec_raw()),
{
}

/// KS-19. The candidate list is a function of the set of members: two lists
/// of facts that name no account twice and hold the same entries, in
/// whatever order, with the same requester and setting, have one candidate
/// list.
pub proof fn lemma_ks19_candidate_list_is_a_function_of_the_set_of_members(
    f: PoolModel,
    g: PoolModel,
    a: Seq<AcctId>,
    b: Seq<AcctId>,
)
    requires
        listed_once(f.members),
        g.requester == f.requester,
        g.enabled == f.enabled,
        forall|m: MemberModel| f.members.contains(m) <==> g.members.contains(m),
        candidate_list(f, a),
        candidate_list(g, b),
    ensures
        a == b,
        forall|c: AcctId| is_candidate(f, c) <==> is_candidate(g, c),
        candidate_set(f) == candidate_set(g),
{
    assert forall|c: AcctId| is_candidate(f, c) <==> is_candidate(g, c) by {
        if is_candidate(f, c) {
            lemma_candidates_follow_the_entries(f, g, c);
        }
        if is_candidate(g, c) {
            lemma_candidates_follow_the_entries(g, f, c);
        }
    }
    let before = |u: AcctId, v: AcctId| listed_before(f.members, u, v);
    assert forall|x: int, y: int| 0 <= x < y < b.len() implies before(
        #[trigger] b[x],
        #[trigger] b[y],
    ) by {
        lemma_listed_before_follows_the_entries(g.members, f.members, b[x], b[y]);
    }
    lemma_sorted_lists_of_one_set_are_equal(before, a, b);
}

/// KS-20. Anti-monotonicity: when nothing is more available to the requester
/// (the pool on only if it was, each account signed in only if it was,
/// unlocked only if it was, and in the same profile or, for an account other
/// than the requester, moved to a profile the requester is not in), no
/// account becomes a candidate.
pub proof fn lemma_ks20_fewer_available_never_adds(f: PoolModel, g: PoolModel, c: AcctId)
    requires
        no_more_available(f, g),
        is_candidate(g, c),
    ensures
        is_candidate(f, c),
{
    let (i, j) = choose|i: int, j: int| #[trigger]
        pools_with(g.members, g.requester, i, j) && g.members[j].acct == c;
    assert(entry_restricted(f, g, i));
    assert(entry_restricted(f, g, j));
    assert(pools_with(f.members, f.requester, i, j));
}

/// KS-20. The four changes: turning `key_pool.enabled` off leaves no
/// candidate; signing an account out or locking it never adds one; and
/// neither does moving an account other than the requester to a profile the
/// requester is not in. In a list that names no account twice, the account
/// signed out, locked or so moved is itself no candidate afterwards.
pub proof fn lemma_ks20_off_signed_out_locked_or_moved_away_never_adds(
    f: PoolModel,
    k: int,
    profile: Seq<char>,
    c: AcctId,
)
    requires
        0 <= k < f.members.len(),
    ensures
        ({
            let entry = f.members[k];
            let off = PoolModel { enabled: false, ..f };
            let signed_out = PoolModel {
                members: f.members.update(k, MemberModel { signed_in: false, ..entry }),
                ..f
            };
            let locked = PoolModel {
                members: f.members.update(k, MemberModel { unlocked: false, ..entry }),
                ..f
            };
            let moved = PoolModel {
                members: f.members.update(k, MemberModel { profile, ..entry }),
                ..f
            };
            let away = entry.acct != f.requester && forall|i: int|
                0 <= i < f.members.len() && (#[trigger] f.members[i]).acct == f.requester
                    ==> f.members[i].profile != profile;
            &&& !is_candidate(off, c)
            &&& is_candidate(signed_out, c) ==> is_candidate(f, c)
            &&& is_candidate(locked, c) ==> is_candidate(f, c)
            &&& away && is_candidate(moved, c) ==> is_candidate(f, c)
            &&& listed_once(f.members) ==> !is_candidate(signed_out, entry.acct) && !is_candidate(
                locked,
                entry.acct,
            )
            &&& listed_once(f.members) && away ==> !is_candidate(moved, entry.acct)
        }),
{
    let entry = f.members[k];
    let signed_out = PoolModel {
        members: f.members.update(k, MemberModel { signed_in: false, ..entry }),
        ..f
    };
    let locked = PoolModel {
        members: f.members.update(k, MemberModel { unlocked: false, ..entry }),
        ..f
    };
    let moved = PoolModel { members: f.members.update(k, MemberModel { profile, ..entry }), ..f };
    let away = entry.acct != f.requester && forall|i: int|
        0 <= i < f.members.len() && (#[trigger] f.members[i]).acct == f.requester
            ==> f.members[i].profile != profile;
    if is_candidate(signed_out, c) {
        lemma_ks20_fewer_available_never_adds(f, signed_out, c);
    }
    if is_candidate(locked, c) {
        lemma_ks20_fewer_available_never_adds(f, locked, c);
    }
    if away && is_candidate(moved, c) {
        lemma_ks20_fewer_available_never_adds(f, moved, c);
    }
}

/// KS-20. Why the move is a move away: moving an account into the
/// requester's profile makes it a candidate, and moving the requester itself
/// to another profile makes that profile's accounts its candidates. Each
/// happens in a list of two accounts.
pub proof fn lemma_ks20_a_move_into_the_requesters_profile_adds()
    ensures
        exists|f: PoolModel, k: int, profile: Seq<char>, c: AcctId| #[trigger]
            move_adds(f, k, profile, c) && f.members[k].acct != f.requester,
        exists|f: PoolModel, k: int, profile: Seq<char>, c: AcctId| #[trigger]
            move_adds(f, k, profile, c) && f.members[k].acct == f.requester,
{
    let asker = AcctId { raw: 0 };
    let other = AcctId { raw: 1 };
    let here: Seq<char> = seq!['a'];
    let there: Seq<char> = seq!['b'];
    assert(here[0] != there[0]);
    let first = MemberModel {
        acct: asker,
        profile: here,
        order: 0,
        signed_in: true,
        unlocked: true,
    };
    let second = MemberModel {
        acct: other,
        profile: there,
        order: 1,
        signed_in: true,
        unlocked: true,
    };
    let f = PoolModel { requester: asker, members: seq![first, second], enabled: true };
    // The other account moves into the requester's profile.
    let joined = PoolModel {
        members: f.members.update(1, MemberModel { profile: here, ..f.members[1] }),
        ..f
    };
    assert(pools_with(joined.members, joined.requester, 0, 1));
    assert(move_adds(f, 1, here, other));
    // The requester moves into the other account's profile.
    let followed = PoolModel {
        members: f.members.update(0, MemberModel { profile: there, ..f.members[0] }),
        ..f
    };
    assert(pools_with(followed.members, followed.requester, 0, 1));
    assert(move_adds(f, 0, there, other));
}

/// KS-22. The SDK's check as transcribed: `Verified` is accepted under every
/// requirement and `UnverifiedIdentity` under every requirement;
/// `any-device` accepts every state; `cross-signed-or-legacy` accepts
/// `UnsignedDevice` and `NoDeviceInfo` exactly for a legacy session; and no
/// requirement but `any-device` accepts `VerificationViolation` or
/// `MismatchedSender`. The accepted states nest along the safety order.
pub proof fn lemma_ks22_what_the_sdk_accepts(
    requirement: ReceiveFrom,
    level: Reported,
    legacy: bool,
)
    ensures
        sdk_accepts(requirement, level, legacy) <==> level is Verified
            || level is UnverifiedIdentity || requirement is AnyDevice || (
        requirement is CrossSignedOrLegacy && legacy && (level is UnsignedDevice
            || level is NoDeviceInfo)),
        sdk_accepts(ReceiveFrom::CrossSigned, level, legacy) ==> sdk_accepts(
            ReceiveFrom::CrossSignedOrLegacy,
            level,
            legacy,
        ),
        sdk_accepts(ReceiveFrom::CrossSignedOrLegacy, level, legacy) ==> sdk_accepts(
            ReceiveFrom::AnyDevice,
            level,
            legacy,
        ),
{
}

/// KS-22. Strict trust is never loosened: for every reported state and every
/// legacy flag, a result that the decrypting account's client returned and
/// that is shown is one the requesting account's own requirement accepts.
/// With `requester` `CrossSigned`, a result is shown only when `decrypter` is
/// `CrossSigned` or the state is `Verified` or `UnverifiedIdentity`.
pub proof fn lemma_ks22_strict_trust_is_never_loosened(
    requester: ReceiveFrom,
    decrypter: ReceiveFrom,
    level: Reported,
    legacy: bool,
)
    ensures
        sdk_accepts(decrypter, level, legacy) && spec_show_pooled(requester, decrypter, level)
            ==> sdk_accepts(requester, level, legacy),
        spec_show_pooled(requester, decrypter, level) <==> at_least_as_strict(decrypter, requester)
            || meets_without_legacy(requester, level),
        meets_without_legacy(requester, level) <==> level is Verified || level is UnverifiedIdentity
            || requester is AnyDevice,
        requester is CrossSigned && spec_show_pooled(requester, decrypter, level)
            ==> decrypter is CrossSigned || level is Verified || level is UnverifiedIdentity,
{
}

/// KS-22. The rule hides no more than it must: a result that the decrypting
/// account's client can return is shown exactly when no legacy flag would
/// make the requesting account's requirement refuse what the decrypter's
/// accepts. The legacy flag is not in the result, so the rule cannot ask
/// which flag the session has.
pub proof fn lemma_ks22_hidden_only_when_the_requester_might_refuse(
    requester: ReceiveFrom,
    decrypter: ReceiveFrom,
    level: Reported,
)
    requires
        exists|legacy: bool| sdk_accepts(decrypter, level, legacy),
    ensures
        spec_show_pooled(requester, decrypter, level) <==> forall|legacy: bool| #[trigger]
            sdk_accepts(decrypter, level, legacy) ==> sdk_accepts(requester, level, legacy),
{
    if !spec_show_pooled(requester, decrypter, level) {
        assert(!(sdk_accepts(decrypter, level, true) ==> sdk_accepts(requester, level, true)) || !(
        sdk_accepts(decrypter, level, false) ==> sdk_accepts(requester, level, false)));
    }
}

/// KS-23. Trust is monotone: tightening the requester's requirement, or
/// loosening the decrypter's, never turns a hidden result into a shown one.
/// The safety order is `cross-signed` ⊑ `cross-signed-or-legacy` ⊑
/// `any-device`.
pub proof fn lemma_ks23_trust_is_monotone(
    requester: ReceiveFrom,
    tighter_requester: ReceiveFrom,
    decrypter: ReceiveFrom,
    looser_decrypter: ReceiveFrom,
    level: Reported,
)
    requires
        at_least_as_strict(tighter_requester, requester),
        at_least_as_strict(decrypter, looser_decrypter),
        !spec_show_pooled(requester, decrypter, level),
    ensures
        !spec_show_pooled(tighter_requester, looser_decrypter, level),
{
}

/// KS-23. The safety order: `cross-signed` is at least as strict as every
/// requirement, `cross-signed-or-legacy` as itself and `any-device`, and
/// `any-device` as itself alone.
pub proof fn lemma_ks23_safety_order(a: ReceiveFrom, b: ReceiveFrom)
    ensures
        at_least_as_strict(a, b) <==> a is CrossSigned || b is AnyDevice || (
        a is CrossSignedOrLegacy && b is CrossSignedOrLegacy),
        at_least_as_strict(a, a),
        at_least_as_strict(a, b) || at_least_as_strict(b, a),
        at_least_as_strict(a, b) && at_least_as_strict(b, a) ==> a == b,
{
}

/// KS-24. Confirmation: an action needs it exactly when the row was decrypted
/// by the pool and the action is a reply, a quote, a reaction or a forward. A
/// read receipt never needs it, and no action on an `Own` row does.
pub proof fn lemma_ks24_confirmation_only_for_acting_on_a_pooled_row(
    action: RowAction,
    row: Provenance,
)
    ensures
        spec_needs_confirmation(action, row) <==> row is Pooled && (action is Reply
            || action is Quote || action is React || action is Forward),
        !spec_needs_confirmation(RowAction::ReadReceipt, row),
        !spec_needs_confirmation(action, Provenance::Own),
        spec_needs_confirmation(RowAction::Reply, Provenance::Pooled),
        spec_needs_confirmation(RowAction::Quote, Provenance::Pooled),
        spec_needs_confirmation(RowAction::React, Provenance::Pooled),
        spec_needs_confirmation(RowAction::Forward, Provenance::Pooled),
{
}

/// KS-25. Backup download: every setting's plan asks for the one-time
/// download; no pooled attempt fetches from a backup, under any plan, so
/// under any setting; and an own row's key is fetched exactly when the
/// setting is `once-and-per-message`.
pub proof fn lemma_ks25_no_pooled_attempt_fetches_from_a_backup(
    setting: BackupDownload,
    plan: DownloadPlan,
    cause: FetchCause,
)
    ensures
        spec_download_plan(setting).one_shot,
        spec_download_plan(setting).own_row_fetch <==> setting is OnceAndPerMessage,
        !spec_fetch_allowed(plan, FetchCause::PooledAttempt),
        !spec_fetch_allowed(spec_download_plan(setting), FetchCause::PooledAttempt),
        spec_fetch_allowed(spec_download_plan(setting), FetchCause::OwnRow)
            <==> setting is OnceAndPerMessage,
        spec_fetch_allowed(plan, cause) <==> cause is OwnRow && plan.own_row_fetch,
{
}

/// KS-26. Token integrity: under the facts a permit was issued under, its
/// requester and decrypter differ, both are listed, in one profile, and the
/// decrypter was a candidate: the pool was on, and the decrypter signed in
/// and unlocked. KS-18: no entry of the decrypter is in another profile than
/// the requester's.
pub proof fn lemma_ks26_permit_names_two_accounts_of_one_profile(p: PermitModel, f: PoolModel)
    requires
        permit_ok(p, f),
    ensures
        p.requester != p.decrypter,
        p.requester == f.requester,
        f.enabled,
        listed_once(f.members),
        is_candidate(f, p.decrypter),
        candidate_set(f).contains(p.decrypter),
        exists|i: int, j: int|
            #![trigger f.members[i], f.members[j]]
            0 <= i < f.members.len() && 0 <= j < f.members.len() && f.members[i].acct == p.requester
                && f.members[j].acct == p.decrypter,
        forall|i: int, j: int|
            #![trigger f.members[i], f.members[j]]
            0 <= i < f.members.len() && 0 <= j < f.members.len() && f.members[i].acct == p.requester
                && f.members[j].acct == p.decrypter ==> f.members[j].profile == f.members[i].profile
                && f.members[j].signed_in && f.members[j].unlocked,
{
}

/// KS-27. Retry: a waiting row is asked again exactly when its room and
/// session are among the received keys and the account that received them is
/// a candidate for the row's requester. So no row of that account itself is
/// asked again, none while the pool is off, and, in a list that names no
/// account twice, none of an account in another profile.
pub proof fn lemma_ks27_retried_rows_are_the_pools_own(
    f: ProfileFactsModel,
    received_by: AcctId,
    keys: Seq<KeyModel>,
    row: RowModel,
)
    ensures
        retried(f, received_by, keys, row) <==> (exists|k: int|
            0 <= k < keys.len() && (#[trigger] keys[k]).room == row.room && keys[k].session
                == row.session) && is_candidate(f.facts_for(row.requester), received_by),
        retried(f, received_by, keys, row) ==> candidate_set(f.facts_for(row.requester)).contains(
            received_by,
        ),
        retried(f, received_by, keys, row) ==> row.requester != received_by && f.enabled,
        listed_once(f.members) && retried(f, received_by, keys, row) ==> forall|i: int, j: int|
            #![trigger f.members[i], f.members[j]]
            0 <= i < f.members.len() && 0 <= j < f.members.len() && f.members[i].acct
                == row.requester && f.members[j].acct == received_by ==> f.members[j].profile
                == f.members[i].profile,
{
}

/// KS-29. Eligibility: the pool takes a row exactly for a missing session or
/// an unknown message index. A row the requester refused for sender trust,
/// and any other failure, is never pooled.
pub proof fn lemma_ks29_only_rows_that_lack_a_key_are_pooled(reason: UtdReason)
    ensures
        spec_pool_eligible(reason) <==> reason is MissingSession || reason is UnknownIndex,
        spec_pool_eligible(UtdReason::MissingSession),
        spec_pool_eligible(UtdReason::UnknownIndex),
        !spec_pool_eligible(UtdReason::SenderNotTrusted),
        !spec_pool_eligible(UtdReason::Other),
{
}

} // verus!
