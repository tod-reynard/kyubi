// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The key-pool policy: which accounts of a profile may decrypt for another,
//! whether the requesting account may show what one of them decrypted,
//! whether an action on a row asks first, how a key backup is downloaded, and
//! which waiting rows are asked again when an account receives keys (D46).
//!
//! Component 3 of [verification.md](../../../docs/verification.md),
//! properties KS-17 to KS-40. No key and no message content passes through
//! this module: it reads account facts, room, session and event identifiers
//! and verification levels, and answers.
//!
//! `kyubi-matrix` builds a [`PoolFacts`] from the registry, the actor states
//! and the resolved `key_pool.enabled`, with [`PoolFacts::new`], which
//! refuses a list that names an account twice. Each entry of the list is a
//! [`PoolMember::new`] of what the pool knows of the account's actor (KS-36),
//! and the setting is [`pool_enabled`] of what reading it gave (KS-34). It
//! asks:
//!
//! - [`SeenRows::sight`] whether a row its timeline reports is taken up: on
//!   its first sight in the run, and never again (KS-30);
//! - [`pool_eligible`] whether a row that could not be decrypted is one the
//!   pool takes (KS-29);
//! - [`candidates`] which accounts to ask, in which order (KS-17 to KS-20);
//! - [`permit`] for the [`KeyPoolPermit`] of each account it asks. The
//!   decrypting actor takes the permit by value and reads the room and its own
//!   account from it (KS-21, KS-26);
//! - [`show_pooled`] whether the requesting account may show the result,
//!   given both accounts' `encryption.receive_from` and the verification
//!   state the decrypting account reports (KS-22, KS-23);
//! - [`needs_confirmation`] before an action on a row: a reply, a quote, a
//!   reaction, a forward, a pin, an unpin or a report (KS-24, D56);
//! - [`asks_first`] for the same, with what reading the room's
//!   `key_pool.confirm` gave: under a value read as `allow` no action asks
//!   (KS-41, D80). It is to take [`needs_confirmation`]'s place at every
//!   call;
//! - [`download_plan`] when an account's client is built, and
//!   [`backup_fetch_allowed`] before any fetch of one key from a backup
//!   (KS-25);
//! - [`SessionFetch::row_seen`] at each sight of an undecryptable row of the
//!   account's own, which says whether the row's key is fetched from the
//!   backup now, and [`SessionFetch::answered`] when that fetch ends: a row
//!   fetches at its first sight only, and a session is fetched again after
//!   a fetch that found nothing only at the first sight of another of its
//!   rows (KS-42). It is to take [`backup_fetch_allowed`]'s place at the
//!   per-row fetch;
//! - [`retry_targets`] which waiting rows to ask an account for when it
//!   receives keys, with a [`ProfileFacts`] (KS-27);
//! - [`retry_all`] which waiting rows to ask an account for when it starts
//!   or when its room-key stream lost batches: the rows [`retry_targets`] would name had the account received
//!   every waiting row's key (KS-31);
//! - [`keeps_result`] whether a result a row already has stays, which is
//!   exactly while [`permit`] would still be issued to its decrypter (KS-32);
//! - [`row_standing`], [`row_pending`] and [`row_provenance`] how a row
//!   stands: the account's own decryption before the pool's result, and a
//!   row waiting exactly while neither shows it (KS-33).
//!
//! The coordinator's bookkeeping is two step functions and two choices of
//! rows (KS-37 to KS-40). It keeps an [`ActorRecord`] for each account and a
//! [`RowAsk`] for each ask in progress, and asks:
//!
//! - [`ActorRecord::step`] what a seat taken, a rejected token and a stop do
//!   to an account's record, and what follows: the account's own rows are
//!   forgotten, the results are checked, the waiting rows are asked of it
//!   (KS-39, KS-40). [`ActorRecord::state`] is the `ActorState` of the
//!   account's [`PoolMember`];
//! - [`rows_kept_at_stop`] which rows stay when an account's actor stops:
//!   every row of another requester (KS-40);
//! - [`pool_switch`] what a new read of `key_pool.enabled` does to a
//!   profile's pool, and [`turned_on_targets`] which waiting rows are asked
//!   again when it turns on: those of the profile's accounts (KS-38);
//! - [`RowAsk::begin`] which accounts one ask goes through, all candidates
//!   or the one it is narrowed to, and [`RowAsk::next`] which of them is
//!   asked next and when the ask ends: when the row no longer waits, or no
//!   account is left (KS-37).
//!
//! `kyubi-ui` asks [`selectable`] which rows of a timeline the selection may
//! rest on (KS-35): messages, rows that show as undecryptable, and the rows
//! a feature module's renderer or the generic fallback draws (D55).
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
/// was decrypted by the pool, and the action is not a read receipt. So a
/// reply, a quote, a reaction, a forward, a pin, an unpin and a report each
/// ask first (D46, D56).
pub closed spec fn spec_needs_confirmation(action: RowAction, row: Provenance) -> bool {
    row is Pooled && !(action is ReadReceipt)
}

/// KS-41. Whether a read of the room's `key_pool.confirm` leaves the asking
/// on: every read does but a value read as `allow`. So `ask`, a read that
/// failed and a setting nothing has been read for all ask.
pub closed spec fn spec_confirm_asks(confirm: ConfirmRead) -> bool {
    confirm != ConfirmRead::Value(PoolConfirm::Allow)
}

/// KS-41. Whether an action on a row asks the user first, under what reading
/// the room's `key_pool.confirm` gave: the action is one KS-24 asks for, and
/// the read leaves the asking on (D80).
pub closed spec fn spec_asks_first(
    action: RowAction,
    row: Provenance,
    confirm: ConfirmRead,
) -> bool {
    spec_needs_confirmation(action, row) && spec_confirm_asks(confirm)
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

/// KS-42. Whether a session's record leaves a fetch of its key open: none is
/// in flight, and none has had the backup return a key.
pub closed spec fn spec_session_open(record: SessionFetch) -> bool {
    !(record is InFlight) && !(record is KeyReturned)
}

/// KS-42. Whether one sight of an undecryptable row fetches the key of the
/// row's session from the account's backup: KS-25 allows the fetch, the row
/// lacks a key, the sight is the row's first in the run, and the session's
/// record leaves a fetch open.
pub closed spec fn spec_row_fetch(
    record: SessionFetch,
    plan: DownloadPlan,
    cause: FetchCause,
    reason: UtdReason,
    first_sight: bool,
) -> bool {
    spec_fetch_allowed(plan, cause) && spec_pool_eligible(reason) && first_sight
        && spec_session_open(record)
}

/// KS-42. One sight of a row: the fetch goes out and the session's record
/// says so, or nothing goes out and the record is as it was.
pub closed spec fn spec_row_seen(
    record: SessionFetch,
    plan: DownloadPlan,
    cause: FetchCause,
    reason: UtdReason,
    first_sight: bool,
) -> FetchStep {
    if spec_row_fetch(record, plan, cause, reason, first_sight) {
        FetchStep { record: SessionFetch::InFlight, fetch: true }
    } else {
        FetchStep { record, fetch: false }
    }
}

/// KS-42. The record a fetch's outcome leaves.
pub closed spec fn spec_outcome_record(outcome: FetchOutcome) -> SessionFetch {
    match outcome {
        FetchOutcome::KeyReturned => SessionFetch::KeyReturned,
        FetchOutcome::NotInBackup => SessionFetch::NotInBackup,
        FetchOutcome::NoBackup => SessionFetch::NoBackup,
        FetchOutcome::Failed => SessionFetch::Failed,
    }
}

/// KS-42. A session's record after an outcome is told: the outcome's, when
/// a fetch was in flight, and the record as it was otherwise.
pub closed spec fn spec_answered(record: SessionFetch, outcome: FetchOutcome) -> SessionFetch {
    if record is InFlight {
        spec_outcome_record(outcome)
    } else {
        record
    }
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

/// The texts of a list of event IDs.
spec fn texts(events: Seq<String>) -> Seq<Seq<char>> {
    Seq::new(events.len(), |i: int| events[i]@)
}

/// KS-30. One sight of a row, named by the text of its event ID: the rows
/// seen afterwards, and whether the row is taken up. A row not seen before is
/// added and taken up; a row seen before changes nothing and is not.
pub closed spec fn spec_sight(seen: Seq<Seq<char>>, event: Seq<char>) -> (Seq<Seq<char>>, bool) {
    if seen.contains(event) {
        (seen, false)
    } else {
        (seen.push(event), true)
    }
}

/// KS-30. The rows seen after a run of sights, by an asker that had seen
/// none before it.
pub closed spec fn seen_after(sights: Seq<Seq<char>>) -> Seq<Seq<char>>
    decreases sights.len(),
{
    if sights.len() == 0 {
        Seq::empty()
    } else {
        spec_sight(seen_after(sights.drop_last()), sights.last()).0
    }
}

/// KS-30. Whether sight `i` of a run takes its row up.
pub closed spec fn taken_up_at(sights: Seq<Seq<char>>, i: int) -> bool {
    0 <= i < sights.len() && spec_sight(seen_after(sights.take(i)), sights[i]).1
}

/// KS-31. The room and session of every row, in the rows' order: the keys an
/// account is treated as having received when every waiting row is asked
/// again.
pub closed spec fn keys_of(rows: Seq<RowModel>) -> Seq<KeyModel> {
    Seq::new(rows.len(), |i: int| KeyModel { room: rows[i].room, session: rows[i].session })
}

/// KS-31. Whether every row's room and session are among the keys.
pub closed spec fn every_key_received(keys: Seq<KeyModel>, rows: Seq<RowModel>) -> bool {
    forall|i: int| 0 <= i < rows.len() ==> key_received(keys, #[trigger] rows[i])
}

/// KS-33. How a row stands, from two facts: whether the account's own client
/// holds it as undecryptable, and what the pool holds for it. A row the
/// account's own client decrypted, or never had to, is its own, whatever the
/// pool holds. Otherwise it is pooled when the pool shows a result, hidden
/// when the pool has a result that the account's trust requirement hides,
/// and waiting when the pool has none.
pub closed spec fn spec_row_standing(own_undecryptable: bool, result: PoolResult) -> RowStanding {
    if !own_undecryptable {
        RowStanding::Own
    } else {
        match result {
            PoolResult::Nothing => RowStanding::Waiting,
            PoolResult::Shown => RowStanding::Pooled,
            PoolResult::Hidden => RowStanding::Hidden,
        }
    }
}

/// KS-33. Whether a row waits for a key: nothing shows it, so it stands as
/// waiting or as hidden.
pub closed spec fn spec_row_pending(own_undecryptable: bool, result: PoolResult) -> bool {
    spec_row_standing(own_undecryptable, result) is Waiting || spec_row_standing(
        own_undecryptable,
        result,
    ) is Hidden
}

/// KS-33. Whose keys decrypted what a row shows: another account's exactly
/// when the row stands as pooled.
pub closed spec fn spec_row_provenance(own_undecryptable: bool, result: PoolResult) -> Provenance {
    if spec_row_standing(own_undecryptable, result) is Pooled {
        Provenance::Pooled
    } else {
        Provenance::Own
    }
}

/// KS-34. Whether the pool is on for a profile, from what reading
/// `key_pool.enabled` gave: on exactly when the setting was read and its
/// resolved value is `true`.
pub closed spec fn spec_pool_enabled(read: EnabledRead) -> bool {
    read == EnabledRead::Value(true)
}

/// KS-35. Whether a timeline's selection may rest on a row: on a message, on
/// a row that shows as undecryptable, and on a row that a feature module's
/// renderer or the generic fallback draws (D55).
pub closed spec fn spec_selectable(kind: RowKind) -> bool {
    kind is Message || kind is Undecryptable || kind is Module || kind is Fallback
}

/// KS-36. What an account's actor makes of it for the pool: signed in exactly
/// while the actor runs and the server has not rejected its access token,
/// and unlocked exactly while the actor runs.
pub closed spec fn spec_availability(state: ActorState) -> Availability {
    Availability { signed_in: state is Running, unlocked: !(state is Stopped) }
}

/// KS-36. The entry of an account whose actor is in `state`.
pub closed spec fn spec_member(
    acct: AcctId,
    profile: Seq<char>,
    order: u32,
    state: ActorState,
) -> MemberModel {
    MemberModel {
        acct,
        profile,
        order,
        signed_in: spec_availability(state).signed_in,
        unlocked: spec_availability(state).unlocked,
    }
}

/// KS-37. One step of the asking of a row, given what the row holds now: the
/// account named and the ask that is left, while the row waits (KS-33) and the
/// list has an account that was not named; `None` when the ask ends.
pub closed spec fn spec_ask_next(
    m: AskModel,
    own_undecryptable: bool,
    result: PoolResult,
) -> Option<(AcctId, AskModel)> {
    if spec_row_pending(own_undecryptable, result) && m.asked < m.list.len() {
        Some((m.list[m.asked as int], AskModel { list: m.list, asked: m.asked + 1 }))
    } else {
        None
    }
}

/// KS-37. Why an ask that ends does: the row no longer waits, or it waits
/// and every account of the list was named. Whether the row waits is read
/// first, so an ask whose last account gave a result that is shown ends
/// because the row no longer waits.
pub closed spec fn spec_ask_end(own_undecryptable: bool, result: PoolResult) -> AskEnd {
    if spec_row_pending(own_undecryptable, result) {
        AskEnd::Exhausted
    } else {
        AskEnd::NotWaiting
    }
}

/// KS-37. The ask after a run of steps from `m`, each given what the row held
/// then; `None` once a step has ended it.
pub closed spec fn spec_ask_after(m: AskModel, facts: Seq<(bool, PoolResult)>) -> Option<AskModel>
    decreases facts.len(),
{
    if facts.len() == 0 {
        Some(m)
    } else {
        match spec_ask_after(m, facts.drop_last()) {
            Some(s) => match spec_ask_next(s, facts.last().0, facts.last().1) {
                Some(step) => Some(step.1),
                None => None,
            },
            None => None,
        }
    }
}

/// KS-37. The account that step `i` of a run from `m` names; `None` when the
/// step ends the ask or the ask had ended before it.
pub closed spec fn spec_named_at(m: AskModel, facts: Seq<(bool, PoolResult)>, i: int) -> Option<
    AcctId,
> {
    if 0 <= i < facts.len() {
        match spec_ask_after(m, facts.take(i)) {
            Some(s) => match spec_ask_next(s, facts[i].0, facts[i].1) {
                Some(step) => Some(step.0),
                None => None,
            },
            None => None,
        }
    } else {
        None
    }
}

/// Whether the row waited at each of the first `n` steps of a run.
spec fn waited_through(facts: Seq<(bool, PoolResult)>, n: int) -> bool {
    forall|j: int| 0 <= j < n ==> spec_row_pending((#[trigger] facts[j]).0, facts[j].1)
}

/// KS-38. What a new read of `key_pool.enabled` does to a profile's pool:
/// it turns on when it was off and is on now (KS-34), off when it was on and
/// is off now, and is unchanged otherwise.
pub closed spec fn spec_pool_switch(before: EnabledRead, after: EnabledRead) -> PoolSwitch {
    if spec_pool_enabled(before) == spec_pool_enabled(after) {
        PoolSwitch::Unchanged
    } else if spec_pool_enabled(after) {
        PoolSwitch::TurnedOn
    } else {
        PoolSwitch::TurnedOff
    }
}

/// KS-38. Whether a list has an entry of `acct` in the profile `profile`.
pub closed spec fn in_profile(members: Seq<MemberModel>, acct: AcctId, profile: Seq<char>) -> bool {
    exists|k: int|
        0 <= k < members.len() && (#[trigger] members[k]).acct == acct && members[k].profile
            == profile
}

/// KS-39. The record of an account no actor runs for: no seat is taken and
/// no rejected token is noted.
pub closed spec fn spec_no_actor() -> ActorRecord {
    ActorRecord { seated: false, token_rejected: false }
}

/// KS-39, KS-40. One step of an account's record: the record afterwards and
/// what the coordinator does. A seat taken leaves a noted rejection in place
/// and has the waiting rows asked of the account; a rejected token is noted,
/// seat or no seat, and has the results checked; a stop empties the seat,
/// clears the note, and has the account's own rows forgotten and then the
/// results checked.
pub closed spec fn spec_actor_step(record: ActorRecord, event: ActorEvent) -> ActorStep {
    match event {
        ActorEvent::SeatTaken => ActorStep {
            record: ActorRecord { seated: true, token_rejected: record.token_rejected },
            forget_own_rows: false,
            recheck_results: false,
            ask_waiting: true,
        },
        ActorEvent::TokenRejected => ActorStep {
            record: ActorRecord { seated: record.seated, token_rejected: true },
            forget_own_rows: false,
            recheck_results: true,
            ask_waiting: false,
        },
        ActorEvent::Stopped => ActorStep {
            record: spec_no_actor(),
            forget_own_rows: true,
            recheck_results: true,
            ask_waiting: false,
        },
    }
}

/// KS-39. The record after a run of events, from an account no actor runs
/// for.
pub closed spec fn spec_record_after(events: Seq<ActorEvent>) -> ActorRecord
    decreases events.len(),
{
    if events.len() == 0 {
        spec_no_actor()
    } else {
        spec_actor_step(spec_record_after(events.drop_last()), events.last()).record
    }
}

/// KS-39. Whether event `i` of a run came since the run's last stop: neither
/// it nor any event after it is `Stopped`.
pub closed spec fn since_last_stop(events: Seq<ActorEvent>, i: int) -> bool {
    &&& 0 <= i < events.len()
    &&& forall|j: int| i <= j < events.len() ==> !(#[trigger] events[j] is Stopped)
}

/// KS-40. Whether an answer names exactly the rows that stay when `stopped`'s
/// actor stops, given each row's requester: the places of the rows of every
/// other requester, each once and in the rows' order.
pub closed spec fn kept_at_stop(
    stopped: AcctId,
    requesters: Seq<AcctId>,
    kept: Seq<usize>,
) -> bool {
    &&& forall|i: usize|
        #![trigger kept.contains(i)]
        kept.contains(i) <==> i < requesters.len() && requesters[i as int] != stopped
    &&& forall|a: int, b: int| 0 <= a < b < kept.len() ==> #[trigger] kept[a] < #[trigger] kept[b]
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

/// The asking of one row as the policy reads it.
pub ghost struct AskModel {
    /// The accounts the ask goes through, in order.
    pub list: Seq<AcctId>,
    /// How many of them have been named.
    pub asked: nat,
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
    pub(crate) fn same(self, other: AcctId) -> (r: bool)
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

impl PoolMember {
    /// The entry of a registered account, from its place in the registry and
    /// what the pool knows of its actor. The shell builds every entry here,
    /// so that which actor counts as signed in and unlocked is decided once.
    ///
    /// KS-36: the entry is signed in exactly when `state` is `Running`, and
    /// unlocked exactly when it is not `Stopped`. So the account of an actor
    /// whose access token the server rejected, or of no actor, is never a
    /// candidate. KS-28: no precondition and no panic.
    pub fn new(acct: AcctId, profile: String, order: u32, state: ActorState) -> (member: PoolMember)
        ensures
            member@ == spec_member(acct, profile@, order, state),
            member@.acct == acct,
            member@.profile == profile@,
            member@.order == order,
            member@.signed_in <==> state is Running,
            member@.unlocked <==> !(state is Stopped),
    {
        let available = availability(state);
        PoolMember {
            acct,
            profile,
            order,
            signed_in: available.signed_in,
            unlocked: available.unlocked,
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
    /// Pins it: its event ID goes into room state that every member sees
    /// (D56).
    Pin,
    /// Unpins it: the room's pinned list is sent again without it.
    Unpin,
    /// Reports it, or its sender by it, to the homeserver: the event's ID or
    /// its sender's, and the reason, leave the machine (D56).
    Report,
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

/// How one fetch of a key from an account's backup ended (KS-42), as far as
/// the shell reads the answer of the SDK's `Backups::download_room_key`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FetchOutcome {
    /// `Ok(true)`: the homeserver answered with the session's key data and
    /// the SDK handed it to its store. The SDK does not say whether the key
    /// could be read or decrypts the row.
    KeyReturned,
    /// The fetch found nothing: the homeserver answered that the backup
    /// holds no key for the session (`M_NOT_FOUND`, which the SDK returns as
    /// an error).
    NotInBackup,
    /// `Ok(false)`: the account holds no backup key or no backup version,
    /// and the SDK sent nothing.
    NoBackup,
    /// Any other error, and a fetch that ended without an answer: one the
    /// shell dropped, or one whose actor stopped.
    Failed,
}

/// What is known of the fetches of one session's key from one account's
/// backup in a run (KS-42). The shell keeps one for each room and session of
/// an account whose row it has reported, in memory only, and passes back the
/// value the core last gave it: it starts from [`SessionFetch::unasked`],
/// and only [`SessionFetch::row_seen`] and [`SessionFetch::answered`] change
/// it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SessionFetch {
    /// No fetch of the session's key has gone out in this run.
    Unasked,
    /// A fetch is out and its outcome has not been told.
    InFlight,
    /// The last fetch ended as [`FetchOutcome::KeyReturned`].
    KeyReturned,
    /// The last fetch found nothing ([`FetchOutcome::NotInBackup`]).
    NotInBackup,
    /// The last fetch sent nothing ([`FetchOutcome::NoBackup`]).
    NoBackup,
    /// The last fetch failed ([`FetchOutcome::Failed`]).
    Failed,
}

/// The answer to one sight of an undecryptable row (KS-42).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FetchStep {
    /// The session's record after the sight.
    pub record: SessionFetch,
    /// Whether the shell now calls `Backups::download_room_key` for the
    /// row's room and session, once.
    pub fetch: bool,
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
    /// Any other reason. A row that names no Megolm session (an event of
    /// another algorithm), and a row the account's event cache does not hold
    /// as undecryptable, have this one: the shell converts every row it
    /// reports and drops none before [`pool_eligible`] is asked.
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
/// pool takes (KS-29) and that nothing shows yet (KS-33). The account's own
/// client has not decrypted it, and the pool shows no result for it; a row
/// that another account decrypted and the requester's trust requirement
/// hides still waits.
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

/// The rows of one account's timelines that its asker has been shown in a
/// run, each named by the text of its event ID. Only [`SeenRows::empty`]
/// makes one, and only [`SeenRows::sight`] adds to it (KS-30). Its view is
/// the event IDs in the order of their first sight.
pub struct SeenRows {
    /// The event IDs, in the order of their first sight.
    events: Vec<String>,
}

impl View for SeenRows {
    type V = Seq<Seq<char>>;

    closed spec fn view(&self) -> Seq<Seq<char>> {
        texts(self.events@)
    }
}

impl SeenRows {
    /// Each row is held once.
    #[verifier::type_invariant]
    spec fn each_row_once(self) -> bool {
        texts(self.events@).no_duplicates()
    }

    /// The rows of an asker that has been shown none: the state a run starts
    /// from.
    pub fn empty() -> (seen: SeenRows)
        ensures
            seen@ == Seq::<Seq<char>>::empty(),
            seen@ == seen_after(Seq::<Seq<char>>::empty()),
    {
        SeenRows { events: Vec::new() }
    }

    /// Records one sight of the row whose event ID is `event`, and decides
    /// whether the row is taken up: the asker goes on to ask why it could
    /// not be decrypted ([`pool_eligible`]) and, for a row the pool takes,
    /// asks the candidates.
    ///
    /// KS-30: the answer is `true` exactly when the row was not seen before
    /// in the run, and the row is seen afterwards. So a row is taken up on
    /// its first sight and on no later one, whatever the first sight led to;
    /// it is asked again only through [`retry_targets`], [`retry_all`],
    /// [`turned_on_targets`] and a dropped result ([`keeps_result`]). KS-28:
    /// no precondition and no panic.
    pub fn sight(&mut self, event: &str) -> (first: bool)
        ensures
            first == spec_sight(old(self)@, event@).1,
            final(self)@ == spec_sight(old(self)@, event@).0,
            // KS-30. Taken up exactly on the first sight.
            first <==> !old(self)@.contains(event@),
            first ==> final(self)@ == old(self)@.push(event@),
            !first ==> final(self)@ == old(self)@,
            // Seen afterwards, and each row held once.
            final(self)@.contains(event@),
            old(self)@.no_duplicates(),
            final(self)@.no_duplicates(),
    {
        proof {
            use_type_invariant(&*self);
        }
        if seen_before(self.events.as_slice(), event) {
            return false;
        }
        let ghost before = texts(self.events@);
        let mut events: Vec<String> = Vec::new();
        core::mem::swap(&mut events, &mut self.events);
        events.push(event.to_owned());
        proof {
            assert(texts(events@) =~= before.push(event@));
            assert(before.push(event@)[before.len() as int] == event@);
        }
        self.events = events;
        true
    }

    /// The number of rows seen, each counted once.
    pub fn count(&self) -> (count: usize)
        ensures
            count == self@.len(),
            self@.no_duplicates(),
    {
        proof {
            use_type_invariant(self);
        }
        self.events.len()
    }
}

/// What the pool holds for a row of a requester's timeline.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PoolResult {
    /// No result: no account has decrypted the row for the requester, or its
    /// result was dropped (KS-32).
    Nothing,
    /// Another account decrypted the row, and the requester may show the
    /// result ([`show_pooled`]).
    Shown,
    /// Another account decrypted the row, and the requester's trust
    /// requirement hides the result (KS-22).
    Hidden,
}

/// How a row stands (KS-33).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RowStanding {
    /// The account's own client shows it: it decrypted the row, or the row
    /// was never one it could not decrypt.
    Own,
    /// The pool shows it, decrypted with another account's keys.
    Pooled,
    /// Another account decrypted it, and the account's trust requirement
    /// hides the result. The row shows as undecryptable and still waits.
    Hidden,
    /// Nothing has decrypted it. The row shows as undecryptable and waits.
    Waiting,
}

/// What reading `key_pool.enabled` for a profile gave (KS-34).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EnabledRead {
    /// The read succeeded: the setting's resolved value for the profile,
    /// which is its registered default where no layer sets it.
    Value(bool),
    /// There are settings and the read failed: the profile's layers could
    /// not be stacked, or the setting's group could not be read from them.
    Failed,
    /// Nothing has been read for the profile in this run: the window has not
    /// told the pool yet, or the process has no settings to read.
    Unresolved,
}

/// The room-scope setting `key_pool.confirm` (KS-41, D80): whether acting on
/// a row the pool decrypted asks the user first.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PoolConfirm {
    /// `ask`, the default: every action KS-24 names asks first.
    Ask,
    /// `allow`: no action asks, and each goes ahead under its permit as
    /// after a confirmation.
    Allow,
}

/// What reading `key_pool.confirm` for a room gave (KS-41).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConfirmRead {
    /// The read succeeded: the setting's resolved value for the room in the
    /// acting account's context, which is its registered default, `ask`,
    /// where no layer sets it.
    Value(PoolConfirm),
    /// There are settings and the read failed: the room's layers could not
    /// be stacked, the setting's group could not be read from them, or the
    /// value read is neither `ask` nor `allow`.
    Failed,
    /// Nothing has been read for the room in this run, or the process has
    /// no settings to read.
    Unresolved,
}

/// What a timeline row shows, as far as the selection reads it (KS-35).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    /// A message, the account's own decryption or the pool's.
    Message,
    /// An encrypted event that shows as undecryptable: nothing has decrypted
    /// it, or the account's trust requirement hides the pool's result.
    Undecryptable,
    /// Any other event the core timeline would draw itself: membership,
    /// state.
    Other,
    /// A day divider, the read marker or the start of the timeline.
    Virtual,
    /// A row that a feature module's renderer draws, such as a poll (D55).
    Module,
    /// A row that the generic fallback draws: an unsupported event's body,
    /// one of its text representations, or its stub (D55).
    Fallback,
    /// A row that nothing draws: one the generic fallback hides, or a row of
    /// a module's or the fallback's in a view that draws none of them.
    Undrawn,
}

/// What the pool knows of an account's actor (KS-36).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActorState {
    /// The actor runs the account's client, and the server has not rejected
    /// its access token.
    Running,
    /// The actor runs the account's client, and the server rejected its
    /// access token (`SessionChange::UnknownToken`, soft or hard).
    TokenRejected,
    /// No actor runs the account's client: the account never started, or it
    /// is paused, locked, signed out, removed or shut down.
    Stopped,
}

/// Whether an account is signed in and unlocked, as [`PoolMember`] holds the
/// two (KS-36).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Availability {
    /// Whether the account is signed in.
    pub signed_in: bool,
    /// Whether the account is unlocked.
    pub unlocked: bool,
}

/// The asking of one waiting row: the accounts to ask for it, fixed when the
/// ask begins, and how many of them have been named. Only [`RowAsk::begin`]
/// makes one, and [`RowAsk::next`] takes it by value and gives it back only
/// with the next account, so an ask that has ended is gone (KS-37).
pub struct RowAsk {
    /// The accounts the ask goes through, in order: the candidate list, or
    /// the one account the ask was narrowed to.
    list: Vec<AcctId>,
    /// How many of them have been named.
    asked: usize,
}

impl View for RowAsk {
    type V = AskModel;

    closed spec fn view(&self) -> AskModel {
        AskModel { list: self.list@, asked: self.asked as nat }
    }
}

/// What the coordinator does next for a row it asks about (KS-37).
pub enum AskStep {
    /// Ask this account to decrypt the row, under a [`KeyPoolPermit`] issued
    /// from facts built now, and record what it gives (KS-22). Then ask
    /// [`RowAsk::next`] of `rest` with what the row holds.
    Ask {
        /// The account to ask.
        candidate: AcctId,
        /// The ask that is left.
        rest: RowAsk,
    },
    /// The ask has ended. No further account is asked for the row until
    /// another ask begins.
    Ended(AskEnd),
}

/// Why an ask ended (KS-37).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AskEnd {
    /// The row no longer waits (KS-33): the pool shows a result for it, or
    /// the account's own client decrypted it.
    NotWaiting,
    /// The row still waits and every account of the list was named: none
    /// gave a result that is shown.
    Exhausted,
}

/// What a new read of `key_pool.enabled` does to a profile's pool (KS-38).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PoolSwitch {
    /// The pool is on or off as it was. The coordinator does nothing.
    Unchanged,
    /// The pool was off and is on. The coordinator asks [`keeps_result`] for
    /// every row that has a result, then asks again, of every candidate, for
    /// each row [`turned_on_targets`] names.
    TurnedOn,
    /// The pool was on and is off. The coordinator asks [`keeps_result`] for
    /// every row that has a result, which drops them all (KS-32).
    TurnedOff,
}

/// What the pool has been told of an account's actor: whether one has taken
/// the account's seat, and whether the server rejected an access token of
/// the account since its actor last stopped. Only [`ActorRecord::no_actor`]
/// and [`ActorRecord::step`] make one (KS-39).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ActorRecord {
    /// Whether an actor has taken the account's seat and has not stopped.
    seated: bool,
    /// Whether a rejected token was noted since the actor last stopped.
    token_rejected: bool,
}

/// What the pool is told of an account's actor (KS-39).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActorEvent {
    /// The actor took the account's seat in the pool: it runs the account's
    /// client and serves the pool's requests.
    SeatTaken,
    /// The server rejected the account's access token
    /// (`SessionChange::UnknownToken`, soft or hard). It can arrive before
    /// the actor has taken its seat.
    TokenRejected,
    /// The account's actor stopped.
    Stopped,
}

/// The answer to one [`ActorEvent`]: the account's record afterwards, and
/// what the coordinator does, in the order of the fields (KS-39, KS-40).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ActorStep {
    /// The account's record after the event.
    pub record: ActorRecord,
    /// Whether the rows of the account's own timelines are forgotten: the
    /// coordinator keeps the rows [`rows_kept_at_stop`] names and no other.
    pub forget_own_rows: bool,
    /// Whether every row that has a result is checked with [`keeps_result`],
    /// under facts built from the new record.
    pub recheck_results: bool,
    /// Whether the account is asked for the waiting rows [`retry_all`] names
    /// for it, under facts built from the new record.
    pub ask_waiting: bool,
}

impl RowAsk {
    /// No more accounts are named than the list holds, and the list names no
    /// account twice.
    #[verifier::type_invariant]
    spec fn in_bounds_each_once(self) -> bool {
        self.asked <= self.list@.len() && self.list@.no_duplicates()
    }

    /// Begins the asking of one waiting row of the requester of `f`, and
    /// fixes the accounts it goes through. `only` narrows the ask to one
    /// account: the one that received keys, started, or lost batches of its
    /// room-key stream ([`retry_targets`], [`retry_all`]). Without it every
    /// candidate is asked.
    ///
    /// KS-37: the list holds exactly the candidates under `f` (KS-17), and
    /// with `only` exactly that account if it is one of them and nothing if
    /// it is not. The accounts are in the order of the candidate list
    /// (KS-19), each once, and none was named yet. KS-28: no precondition
    /// and no panic.
    pub fn begin(f: &PoolFacts, only: Option<AcctId>) -> (ask: RowAsk)
        ensures
            ask@.asked == 0,
            // KS-37. The candidates, narrowed to `only`.
            forall|c: AcctId|
                #![trigger ask@.list.contains(c)]
                ask@.list.contains(c) <==> is_candidate(f@, c) && (only matches Some(o) ==> c == o),
            only is None ==> candidate_list(f@, ask@.list),
            only matches Some(o) ==> ask@.list == (if is_candidate(f@, o) {
                seq![o]
            } else {
                Seq::<AcctId>::empty()
            }),
            // Each once, in the order of the candidate list.
            ask@.list.no_duplicates(),
            forall|x: int, y: int|
                0 <= x < y < ask@.list.len() ==> listed_before(
                    f@.members,
                    #[trigger] ask@.list[x],
                    #[trigger] ask@.list[y],
                ),
            !ask@.list.contains(f@.requester),
            listed_once(f@.members),
    {
        proof {
            use_type_invariant(f);
        }
        match only {
            None => RowAsk { list: candidates(f), asked: 0 },
            Some(o) => {
                let mut list: Vec<AcctId> = Vec::new();
                if check_candidate(f.members.as_slice(), f.enabled, f.requester, o) {
                    list.push(o);
                }
                proof {
                    if is_candidate(f@, o) {
                        assert(list@[0] == o);
                    }
                }
                RowAsk { list, asked: 0 }
            },
        }
    }

    /// Decides what the coordinator does next for the row, given what the
    /// row holds now: `own_undecryptable` is whether the account's own
    /// client holds it as undecryptable, and `result` is what the pool holds
    /// for it, after whatever the account named last gave was recorded.
    ///
    /// KS-37: the answer names the next account of the list exactly while
    /// the row waits ([`row_pending`], KS-33) and an account is left. So a
    /// result the requester's trust requirement hides never ends an ask that
    /// has an account left, and a result that is shown always does.
    /// Otherwise the ask ends: as `NotWaiting` when the row no longer waits,
    /// whether or not an account is left, and as `Exhausted` when it waits
    /// and none is. KS-28: no precondition and no panic.
    pub fn next(self, own_undecryptable: bool, result: PoolResult) -> (step: AskStep)
        ensures
            step matches AskStep::Ask { candidate, rest } ==> spec_ask_next(
                self@,
                own_undecryptable,
                result,
            ) == Some((candidate, rest@)),
            step matches AskStep::Ended(end) ==> spec_ask_next(
                self@,
                own_undecryptable,
                result,
            ) is None && end == spec_ask_end(own_undecryptable, result),
            // KS-37. On exactly while the row waits and an account is left.
            step is Ask <==> own_undecryptable && !(result is Shown) && self@.asked
                < self@.list.len(),
            step matches AskStep::Ask { candidate, rest } ==> candidate
                == self@.list[self@.asked as int] && rest@.list == self@.list && rest@.asked
                == self@.asked + 1,
            // KS-37. Why it ends.
            step matches AskStep::Ended(end) ==> (end is NotWaiting <==> !own_undecryptable
                || result is Shown),
            step matches AskStep::Ended(end) ==> (end is Exhausted <==> own_undecryptable && !(
            result is Shown) && self@.asked == self@.list.len()),
            self@.asked <= self@.list.len(),
            self@.list.no_duplicates(),
    {
        proof {
            use_type_invariant(&self);
        }
        if !row_pending(own_undecryptable, result) {
            return AskStep::Ended(AskEnd::NotWaiting);
        }
        if self.asked >= self.list.len() {
            return AskStep::Ended(AskEnd::Exhausted);
        }
        let candidate = self.list.as_slice()[self.asked];
        let rest = RowAsk { list: self.list, asked: self.asked + 1 };
        AskStep::Ask { candidate, rest }
    }

    /// How many accounts the ask has named.
    pub fn named(&self) -> (count: usize)
        ensures
            count == self@.asked,
            count <= self@.list.len(),
    {
        proof {
            use_type_invariant(self);
        }
        self.asked
    }

    /// How many accounts the ask goes through, each listed once.
    pub fn listed(&self) -> (count: usize)
        ensures
            count == self@.list.len(),
            self@.list.no_duplicates(),
    {
        proof {
            use_type_invariant(self);
        }
        self.list.len()
    }
}

impl ActorRecord {
    /// Whether an actor has taken the account's seat and has not stopped.
    pub closed spec fn spec_seated(&self) -> bool {
        self.seated
    }

    /// Whether a rejected token was noted since the account's actor last
    /// stopped.
    pub closed spec fn spec_token_rejected(&self) -> bool {
        self.token_rejected
    }

    /// KS-39. What the record makes of the actor for [`PoolMember::new`]:
    /// `Stopped` without a seat, whatever is noted; with a seat,
    /// `TokenRejected` when a rejection is noted and `Running` when none is.
    pub closed spec fn spec_state(&self) -> ActorState {
        if !self.seated {
            ActorState::Stopped
        } else if self.token_rejected {
            ActorState::TokenRejected
        } else {
            ActorState::Running
        }
    }

    /// The record of an account no actor runs for: the one a registered
    /// account starts with.
    pub fn no_actor() -> (record: ActorRecord)
        ensures
            record == spec_no_actor(),
            !record.spec_seated(),
            !record.spec_token_rejected(),
            record.spec_state() is Stopped,
    {
        ActorRecord { seated: false, token_rejected: false }
    }

    /// Whether an actor has taken the account's seat and has not stopped.
    pub fn seated(self) -> (seated: bool)
        ensures
            seated == self.spec_seated(),
    {
        self.seated
    }

    /// Whether a rejected token was noted since the account's actor last
    /// stopped.
    pub fn token_rejected(self) -> (rejected: bool)
        ensures
            rejected == self.spec_token_rejected(),
    {
        self.token_rejected
    }

    /// Decides what the pool knows of the account's actor, for
    /// [`PoolMember::new`] (KS-36).
    ///
    /// KS-39: the answer is `Stopped` exactly when no actor has the seat,
    /// `TokenRejected` exactly when one has and a rejection is noted, and
    /// `Running` exactly when one has and none is. KS-28: no precondition
    /// and no panic.
    pub fn state(self) -> (state: ActorState)
        ensures
            state == self.spec_state(),
            state is Stopped <==> !self.spec_seated(),
            state is TokenRejected <==> self.spec_seated() && self.spec_token_rejected(),
            state is Running <==> self.spec_seated() && !self.spec_token_rejected(),
    {
        if !self.seated {
            ActorState::Stopped
        } else if self.token_rejected {
            ActorState::TokenRejected
        } else {
            ActorState::Running
        }
    }

    /// Decides what one event does to the account's record, and what the
    /// coordinator does after it.
    ///
    /// KS-39: a rejected token is noted whether or not the seat is taken,
    /// and only a stop clears the note; a seat taken leaves the note as it
    /// is; a stop empties the seat. The results are checked
    /// ([`keeps_result`]) after a rejected token and after a stop, which
    /// are the only events that end an account's being signed in or
    /// unlocked, and the waiting rows are asked of the account
    /// ([`retry_all`]) after its seat is taken, the only event that makes
    /// it signed in. KS-40: the account's own rows are forgotten exactly
    /// at a stop. KS-28: no precondition and no panic.
    pub fn step(self, event: ActorEvent) -> (step: ActorStep)
        ensures
            step == spec_actor_step(self, event),
            // KS-39. The note is set by a rejection and cleared by a stop.
            step.record.spec_token_rejected() <==> !(event is Stopped) && (
            self.spec_token_rejected() || event is TokenRejected),
            step.record.spec_seated() <==> !(event is Stopped) && (self.spec_seated()
                || event is SeatTaken),
            // KS-39, KS-40. What the coordinator does.
            step.forget_own_rows <==> event is Stopped,
            step.recheck_results <==> event is TokenRejected || event is Stopped,
            step.ask_waiting <==> event is SeatTaken,
            // KS-39. No account stops being signed in or unlocked unchecked,
            // and none becomes signed in unasked.
            spec_availability(self.spec_state()).signed_in && !spec_availability(
                step.record.spec_state(),
            ).signed_in ==> step.recheck_results,
            spec_availability(self.spec_state()).unlocked && !spec_availability(
                step.record.spec_state(),
            ).unlocked ==> step.recheck_results,
            !spec_availability(self.spec_state()).signed_in && spec_availability(
                step.record.spec_state(),
            ).signed_in ==> step.ask_waiting,
    {
        match event {
            ActorEvent::SeatTaken => ActorStep {
                record: ActorRecord { seated: true, token_rejected: self.token_rejected },
                forget_own_rows: false,
                recheck_results: false,
                ask_waiting: true,
            },
            ActorEvent::TokenRejected => ActorStep {
                record: ActorRecord { seated: self.seated, token_rejected: true },
                forget_own_rows: false,
                recheck_results: true,
                ask_waiting: false,
            },
            ActorEvent::Stopped => ActorStep {
                record: ActorRecord { seated: false, token_rejected: false },
                forget_own_rows: true,
                recheck_results: true,
                ask_waiting: false,
            },
        }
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

/// Whether an event ID is among those seen.
fn seen_before(events: &[String], event: &str) -> (r: bool)
    ensures
        r == texts(events@).contains(event@),
{
    let mut at: usize = 0;
    while at < events.len()
        invariant
            at <= events@.len(),
            forall|i: int| 0 <= i < at ==> (#[trigger] texts(events@)[i]) != event@,
        decreases events@.len() - at,
    {
        if same_text(events[at].as_str(), event) {
            proof {
                assert(texts(events@)[at as int] == event@);
            }
            return true;
        }
        at += 1;
    }
    false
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
/// failed for any other reason, is never pooled. An event that is not
/// Megolm-encrypted names no session, so the shell passes `Other` for it and
/// the answer is `false`. KS-28: no precondition and no panic.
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
                    ) by {
                        // The witness, named. In a run where nothing fails
                        // the solver finds it unaided; in a run where a
                        // function before this one fails it did not, and this
                        // function was reported with it (ledger, 2026-12-02,
                        // the coordinator's decisions).
                        let (i, j) = choose|i: int, j: int| #[trigger]
                            pools_with(fm.members, fm.requester, i, j) && fm.members[j].acct == c;
                        assert(pools_with(ms, fm.requester, rp as int, j));
                    }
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
/// and the action is a reply, a quote, a reaction, a forward, a pin, an
/// unpin or a report (D46, D56). A read receipt never needs it, and no
/// action on a row the account decrypted itself does. KS-28: no precondition
/// and no panic.
pub fn needs_confirmation(action: RowAction, row: Provenance) -> (r: bool)
    ensures
        r == spec_needs_confirmation(action, row),
        r <==> row is Pooled && (action is Reply || action is Quote || action is React
            || action is Forward || action is Pin || action is Unpin || action is Report),
        action is ReadReceipt ==> !r,
        row is Own ==> !r,
        // D56. A pin, an unpin and a report of a pooled row ask first.
        row is Pooled && (action is Pin || action is Unpin || action is Report) ==> r,
{
    match row {
        Provenance::Own => false,
        Provenance::Pooled => match action {
            RowAction::Reply
            | RowAction::Quote
            | RowAction::React
            | RowAction::Forward
            | RowAction::Pin
            | RowAction::Unpin
            | RowAction::Report => true,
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

impl SessionFetch {
    /// The record of a session no fetch has gone out for: the state every
    /// session starts a run from (KS-42).
    pub fn unasked() -> (record: SessionFetch)
        ensures
            record is Unasked,
            spec_session_open(record),
    {
        SessionFetch::Unasked
    }

    /// Decides, at one sight of an undecryptable row, whether the key of the
    /// row's session is fetched from the account's backup now, and gives the
    /// session's record afterwards. `self` is the record of the row's room
    /// and session, `plan` the plan the account's client was built with,
    /// `reason` why the account's own client could not decrypt the row, and
    /// `first_sight` the answer of [`SeenRows::sight`] for the row.
    ///
    /// KS-42: the fetch goes out exactly when KS-25 allows it (the
    /// account's own row, under a plan with the own-row fetch; never a
    /// pooled attempt), the row lacks a key (a missing session or an unknown
    /// message index), this is the row's first sight in the run, no fetch of
    /// the session is in flight, and none has had the backup return a key.
    /// So a row fetches at most once in a run, whatever its fetch gave; and
    /// after a fetch that found nothing, that sent nothing or that failed,
    /// the session is fetched again exactly at the first sight of another of
    /// its rows. When the fetch goes out the record is `InFlight`; otherwise
    /// it is as it was. KS-28: no precondition and no panic.
    pub fn row_seen(
        self,
        plan: DownloadPlan,
        cause: FetchCause,
        reason: UtdReason,
        first_sight: bool,
    ) -> (step: FetchStep)
        ensures
            step == spec_row_seen(self, plan, cause, reason, first_sight),
            // KS-42. The rule in the terms of its five arguments.
            step.fetch <==> cause is OwnRow && plan.own_row_fetch && (reason is MissingSession
                || reason is UnknownIndex) && first_sight && !(self is InFlight) && !(
            self is KeyReturned),
            // KS-25, kept. No pooled attempt fetches or changes a record, and
            // nothing is fetched under a plan without the own-row fetch.
            step.fetch ==> spec_fetch_allowed(plan, cause),
            cause is PooledAttempt ==> !step.fetch && step.record == self,
            !plan.own_row_fetch ==> !step.fetch,
            // KS-42. A row fetches at its first sight only, and only for a
            // key it lacks.
            !first_sight ==> !step.fetch,
            reason is SenderNotTrusted || reason is Other ==> !step.fetch,
            // KS-42. One fetch of a session at a time, and none after the
            // backup returned its key.
            self is InFlight || self is KeyReturned ==> !step.fetch,
            // KS-42. After a fetch that found nothing, that sent nothing or
            // that failed, the session is as one never asked.
            self is NotInBackup || self is NoBackup || self is Failed || self is Unasked ==> (
            step.fetch <==> cause is OwnRow && plan.own_row_fetch && (reason is MissingSession
                || reason is UnknownIndex) && first_sight),
            // KS-42. The record: in flight exactly when the fetch goes out.
            step.fetch ==> step.record is InFlight,
            !step.fetch ==> step.record == self,
    {
        // KS-25 and KS-29 decide through their own functions, so the fetch
        // goes out only where both already allow it.
        let open = match self {
            SessionFetch::InFlight | SessionFetch::KeyReturned => false,
            SessionFetch::Unasked
            | SessionFetch::NotInBackup
            | SessionFetch::NoBackup
            | SessionFetch::Failed => true,
        };
        if backup_fetch_allowed(plan, cause) && pool_eligible(reason) && first_sight && open {
            FetchStep { record: SessionFetch::InFlight, fetch: true }
        } else {
            FetchStep { record: self, fetch: false }
        }
    }

    /// Records how the fetch that [`SessionFetch::row_seen`] sent out ended.
    /// The shell tells every such fetch's end, once, a fetch it dropped
    /// included ([`FetchOutcome::Failed`]).
    ///
    /// KS-42: a record in flight becomes the outcome's: `KeyReturned`,
    /// `NotInBackup`, `NoBackup` or `Failed`. Any other record is as it was:
    /// an outcome no fetch in flight stands for changes nothing. No record
    /// is in flight afterwards. KS-28: no precondition and no panic.
    #[must_use]
    pub fn answered(self, outcome: FetchOutcome) -> (after: SessionFetch)
        ensures
            after == spec_answered(self, outcome),
            // KS-42. The outcome of the fetch in flight is the record.
            self is InFlight && outcome is KeyReturned ==> after is KeyReturned,
            self is InFlight && outcome is NotInBackup ==> after is NotInBackup,
            self is InFlight && outcome is NoBackup ==> after is NoBackup,
            self is InFlight && outcome is Failed ==> after is Failed,
            // KS-42. An outcome nothing in flight stands for changes nothing.
            !(self is InFlight) ==> after == self,
            // KS-42. Nothing is in flight afterwards.
            !(after is InFlight),
    {
        match self {
            SessionFetch::InFlight => match outcome {
                FetchOutcome::KeyReturned => SessionFetch::KeyReturned,
                FetchOutcome::NotInBackup => SessionFetch::NotInBackup,
                FetchOutcome::NoBackup => SessionFetch::NoBackup,
                FetchOutcome::Failed => SessionFetch::Failed,
            },
            SessionFetch::Unasked
            | SessionFetch::KeyReturned
            | SessionFetch::NotInBackup
            | SessionFetch::NoBackup
            | SessionFetch::Failed => self,
        }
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

/// Decides which waiting rows are asked again of `candidate` when every
/// waiting row is: when `candidate`'s actor starts, and when its room-key
/// stream lost batches. When `key_pool.enabled` turns on, the coordinator
/// asks again the rows [`turned_on_targets`] names instead, each of all its
/// candidates ([`RowAsk::begin`] without a narrowing), so that one row's
/// candidates are asked in KS-19's order. `f` holds every registered
/// account and `key_pool.enabled` as resolved for `candidate`'s profile.
/// The answer holds places in `pending`.
///
/// KS-31: the answer holds exactly the rows whose requester has `candidate`
/// as a candidate, each once and in the order of `pending`. They are the rows
/// [`retry_targets`] names when `candidate` has received the key of every
/// waiting row. So it never holds a row of `candidate` itself or of an
/// account of another profile, and none while the pool is off. KS-28: no
/// precondition and no panic.
pub fn retry_all(f: &ProfileFacts, candidate: AcctId, pending: &[PendingRow]) -> (r: Vec<usize>)
    ensures
        listed_once(f@.members),
        // KS-31. Exactly the rows `candidate` may decrypt for.
        forall|i: usize|
            #![trigger r@.contains(i)]
            r@.contains(i) <==> i < pending@.len() && is_candidate(
                f@.facts_for(rows_model(pending@)[i as int].requester),
                candidate,
            ),
        // KS-31. As if `candidate` had received every waiting row's key.
        forall|i: usize|
            #![trigger r@.contains(i)]
            r@.contains(i) <==> i < pending@.len() && retried(
                f@,
                candidate,
                keys_of(rows_model(pending@)),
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
    let ghost rm = rows_model(pending@);
    let mut out: Vec<usize> = Vec::new();
    let mut i: usize = 0;
    while i < pending.len()
        invariant
            i <= pending@.len(),
            listed_once(members_model(members@)),
            fm.members == members_model(members@),
            fm.enabled == enabled,
            rm == rows_model(pending@),
            forall|a: int|
                0 <= a < out@.len() ==> (#[trigger] out@[a]) < i && is_candidate(
                    fm.facts_for(rm[out@[a] as int].requester),
                    candidate,
                ),
            forall|x: int|
                0 <= x < i && is_candidate(fm.facts_for((#[trigger] rm[x]).requester), candidate)
                    ==> out@.contains(x as usize),
            forall|a: int, b: int|
                0 <= a < b < out@.len() ==> #[trigger] out@[a] < #[trigger] out@[b],
        decreases pending@.len() - i,
    {
        if check_candidate(members, enabled, pending[i].requester, candidate) {
            proof {
                assert forall|x: int|
                    0 <= x < i && is_candidate(
                        fm.facts_for((#[trigger] rm[x]).requester),
                        candidate,
                    ) implies out@.push(i).contains(x as usize) by {
                    let a = choose|a: int| 0 <= a < out@.len() && out@[a] == x as usize;
                    assert(out@.push(i)[a] == x as usize);
                }
                assert(out@.push(i)[out@.len() as int] == i);
            }
            out.push(i);
        }
        i += 1;
    }
    proof {
        lemma_every_row_has_its_key(rm);
    }
    out
}

/// Decides whether the result a row has stays: `by` is the account that
/// decrypted the row for the requester of `f`, whether the requester shows
/// the result or its trust requirement hides it. The coordinator asks for
/// every such row whenever an account stops, the server rejects an account's
/// token, or `key_pool.enabled` changes (a start adds candidates and drops
/// none), with facts built then: [`ActorRecord::step`] and [`pool_switch`]
/// say when.
/// On `false` it drops the result at once and asks for the row again, of
/// every candidate.
///
/// KS-32: the answer is `true` exactly while `by` is a candidate for the
/// requester, which is exactly while [`permit`] would issue a permit to `by`
/// for the requester, whatever the room. KS-28: no precondition and no panic.
pub fn keeps_result(f: &PoolFacts, by: AcctId) -> (keep: bool)
    ensures
        keep == is_candidate(f@, by),
        keep <==> candidate_set(f@).contains(by),
        listed_once(f@.members),
{
    proof {
        use_type_invariant(f);
    }
    check_candidate(f.members.as_slice(), f.enabled, f.requester, by)
}

/// Decides how a row stands. `own_undecryptable` is whether the account's
/// own client holds the row as undecryptable now, and `result` is what the
/// pool holds for it.
///
/// KS-33: a row the account's own client does not hold as undecryptable is
/// `Own`, whatever the pool holds, so the account's own decryption wins.
/// Otherwise the row is `Pooled` for a shown result, `Hidden` for a hidden
/// one and `Waiting` for none. KS-28: no precondition and no panic.
pub fn row_standing(own_undecryptable: bool, result: PoolResult) -> (standing: RowStanding)
    ensures
        standing == spec_row_standing(own_undecryptable, result),
        standing is Own <==> !own_undecryptable,
        standing is Pooled <==> own_undecryptable && result is Shown,
        standing is Hidden <==> own_undecryptable && result is Hidden,
        standing is Waiting <==> own_undecryptable && result is Nothing,
{
    if own_undecryptable {
        match result {
            PoolResult::Nothing => RowStanding::Waiting,
            PoolResult::Shown => RowStanding::Pooled,
            PoolResult::Hidden => RowStanding::Hidden,
        }
    } else {
        RowStanding::Own
    }
}

/// Decides whether a row waits for a key: whether it is among the rows
/// [`retry_targets`] and [`retry_all`] are asked about, and whether a
/// candidate is asked for it at all.
///
/// KS-33: the answer is `true` exactly when nothing shows the row: the
/// account's own client holds it as undecryptable, and the pool shows no
/// result for it. So a row whose result the account's trust requirement
/// hides keeps waiting, and a row the account decrypted itself never does.
/// KS-28: no precondition and no panic.
pub fn row_pending(own_undecryptable: bool, result: PoolResult) -> (pending: bool)
    ensures
        pending == spec_row_pending(own_undecryptable, result),
        pending <==> own_undecryptable && !(result is Shown),
        pending <==> spec_row_standing(own_undecryptable, result) is Waiting || spec_row_standing(
            own_undecryptable,
            result,
        ) is Hidden,
        own_undecryptable && result is Hidden ==> pending,
        !own_undecryptable ==> !pending,
{
    own_undecryptable && !matches!(result, PoolResult::Shown)
}

/// Decides whether an action on a row asks the user first, given what
/// reading the room's `key_pool.confirm` gave. `row` is
/// [`row_provenance`]'s answer for the row, and `confirm` the setting as it
/// was read for the room, in the acting account's context, in the step that
/// decides the action.
///
/// KS-41 (D80): the answer is `true` exactly when the row was decrypted by
/// the pool, the action is a reply, a quote, a reaction, a forward, a pin,
/// an unpin or a report, and the setting was not read as `allow`. Under a
/// value read as `allow` no action asks, the unpin and the report of the
/// row's sender included. A read that failed, and a room nothing has been
/// read for, ask as `ask` does: asking is the safe end of the setting, and a
/// user who left it at `ask` is not overruled while the value is unknown.
/// Under every read but `allow` the answer is [`needs_confirmation`]'s. A
/// read receipt never asks, and no action on a row the account decrypted
/// itself does. KS-28: no precondition and no panic.
pub fn asks_first(action: RowAction, row: Provenance, confirm: ConfirmRead) -> (r: bool)
    ensures
        r == spec_asks_first(action, row, confirm),
        // KS-41. The rule in the terms of its three arguments.
        r <==> row is Pooled && (action is Reply || action is Quote || action is React
            || action is Forward || action is Pin || action is Unpin || action is Report) && confirm
            != ConfirmRead::Value(PoolConfirm::Allow),
        // KS-41. Under `allow` nothing asks.
        confirm == ConfirmRead::Value(PoolConfirm::Allow) ==> !r,
        // KS-41. `ask`, a failed read and an unread setting ask alike: the
        // answer is KS-24's.
        confirm == ConfirmRead::Value(PoolConfirm::Ask) || confirm is Failed
            || confirm is Unresolved ==> r == spec_needs_confirmation(action, row),
        // KS-24, kept. A read receipt and a row of the account's own never
        // ask, whatever the setting.
        action is ReadReceipt ==> !r,
        row is Own ==> !r,
{
    let allowed = matches!(confirm, ConfirmRead::Value(PoolConfirm::Allow));
    needs_confirmation(action, row) && !allowed
}

/// Decides whose keys decrypted what a row shows, for [`needs_confirmation`].
///
/// KS-33: the answer is `Pooled` exactly when the row stands as pooled: the
/// account's own client holds it as undecryptable and the pool shows a
/// result. A row the account decrypted itself is `Own` even while the pool
/// still holds a result for it, and so is a hidden or a waiting row. KS-28:
/// no precondition and no panic.
pub fn row_provenance(own_undecryptable: bool, result: PoolResult) -> (provenance: Provenance)
    ensures
        provenance == spec_row_provenance(own_undecryptable, result),
        provenance is Pooled <==> own_undecryptable && result is Shown,
        provenance is Pooled <==> spec_row_standing(own_undecryptable, result) is Pooled,
        !own_undecryptable ==> provenance is Own,
{
    if own_undecryptable && matches!(result, PoolResult::Shown) {
        Provenance::Pooled
    } else {
        Provenance::Own
    }
}

/// Decides whether the pool is on for a profile, from what reading
/// `key_pool.enabled` for it gave. The answer is the `enabled` of every
/// [`PoolFacts`] and [`ProfileFacts`] built for the profile.
///
/// KS-34: the pool is on exactly when the setting was read and its resolved
/// value is `true`. A read that failed, and a profile nothing has been read
/// for yet, are off: off is the safe end of the setting, and a user who
/// turned it off is not overruled while the value is unknown. KS-28: no
/// precondition and no panic.
pub fn pool_enabled(read: EnabledRead) -> (on: bool)
    ensures
        on == spec_pool_enabled(read),
        on <==> read == EnabledRead::Value(true),
        read matches EnabledRead::Value(value) ==> on == value,
        read is Failed ==> !on,
        read is Unresolved ==> !on,
{
    match read {
        EnabledRead::Value(value) => value,
        EnabledRead::Failed | EnabledRead::Unresolved => false,
    }
}

/// Decides whether a timeline's selection may rest on a row, from what the
/// row shows. The selection is what a reply, a quote, a reaction, view
/// source and a module's row actions act on.
///
/// KS-35: the answer is `true` exactly for a message, for a row that shows
/// as undecryptable, and for a row that a feature module's renderer or the
/// generic fallback draws (D55). Any other event, a day divider, the read
/// marker or the start of the timeline, and a row that nothing draws, is
/// never selected. KS-28: no precondition and no panic.
pub fn selectable(kind: RowKind) -> (r: bool)
    ensures
        r == spec_selectable(kind),
        r <==> kind is Message || kind is Undecryptable || kind is Module || kind is Fallback,
        kind is Other || kind is Virtual || kind is Undrawn ==> !r,
{
    match kind {
        RowKind::Message | RowKind::Undecryptable | RowKind::Module | RowKind::Fallback => true,
        RowKind::Other | RowKind::Virtual | RowKind::Undrawn => false,
    }
}

/// Decides whether an account counts as signed in and as unlocked, from what
/// the pool knows of its actor. [`PoolMember::new`] asks it for every entry.
///
/// KS-36: the account is signed in exactly while its actor runs and the
/// server has not rejected its access token, and unlocked exactly while its
/// actor runs. So a running actor gives both, a rejected token leaves the
/// account unlocked and not signed in, and no actor gives neither. KS-28: no
/// precondition and no panic.
pub fn availability(state: ActorState) -> (available: Availability)
    ensures
        available == spec_availability(state),
        available.signed_in <==> state is Running,
        available.unlocked <==> !(state is Stopped),
        state is Running ==> available.signed_in && available.unlocked,
        state is TokenRejected ==> !available.signed_in && available.unlocked,
        state is Stopped ==> !available.signed_in && !available.unlocked,
{
    match state {
        ActorState::Running => Availability { signed_in: true, unlocked: true },
        ActorState::TokenRejected => Availability { signed_in: false, unlocked: true },
        ActorState::Stopped => Availability { signed_in: false, unlocked: false },
    }
}

/// Whether a list has an entry of `acct` in the profile `profile`.
fn member_in_profile(members: &[PoolMember], acct: AcctId, profile: &str) -> (r: bool)
    ensures
        r == in_profile(members_model(members@), acct, profile@),
{
    let mut k: usize = 0;
    while k < members.len()
        invariant
            k <= members@.len(),
            forall|x: int|
                0 <= x < k ==> !((#[trigger] members_model(members@)[x]).acct == acct
                    && members_model(members@)[x].profile == profile@),
        decreases members@.len() - k,
    {
        let entry = &members[k];
        if entry.acct.same(acct) && same_text(entry.profile.as_str(), profile) {
            proof {
                assert(members_model(members@)[k as int].acct == acct);
            }
            return true;
        }
        k += 1;
    }
    false
}

/// Decides what a new read of `key_pool.enabled` does to a profile's pool:
/// `before` is what reading the setting gave last, `Unresolved` when nothing
/// was read yet, and `after` is what it gives now. The coordinator asks for
/// every read, and does what the answer's variant says.
///
/// KS-38: the pool turns on exactly when it was off under `before` and is on
/// under `after` ([`pool_enabled`], KS-34), turns off in the reverse case,
/// and is unchanged otherwise, so a second read of the same value does
/// nothing. KS-28: no precondition and no panic.
pub fn pool_switch(before: EnabledRead, after: EnabledRead) -> (switch: PoolSwitch)
    ensures
        switch == spec_pool_switch(before, after),
        switch is TurnedOn <==> !spec_pool_enabled(before) && spec_pool_enabled(after),
        switch is TurnedOff <==> spec_pool_enabled(before) && !spec_pool_enabled(after),
        switch is Unchanged <==> spec_pool_enabled(before) == spec_pool_enabled(after),
        switch is TurnedOn <==> before != EnabledRead::Value(true) && after == EnabledRead::Value(
            true,
        ),
        switch is TurnedOff <==> before == EnabledRead::Value(true) && after != EnabledRead::Value(
            true,
        ),
{
    let was = pool_enabled(before);
    let is = pool_enabled(after);
    if was == is {
        PoolSwitch::Unchanged
    } else if is {
        PoolSwitch::TurnedOn
    } else {
        PoolSwitch::TurnedOff
    }
}

/// Decides which waiting rows are asked again, each of every candidate, when
/// the pool turns on for `profile` ([`pool_switch`]). `f` holds every
/// registered account, and `pending` the rows that wait ([`row_pending`]).
/// The answer holds places in `pending`.
///
/// KS-38: the answer holds exactly the rows whose requester is listed in
/// `profile`, each once and in the order of `pending`. So it never holds a
/// row of an account of another profile, or of an account that is not
/// listed. KS-28: no precondition and no panic.
pub fn turned_on_targets(f: &ProfileFacts, profile: &str, pending: &[PendingRow]) -> (r: Vec<usize>)
    ensures
        listed_once(f@.members),
        // KS-38. Exactly the rows of the profile's accounts.
        forall|i: usize|
            #![trigger r@.contains(i)]
            r@.contains(i) <==> i < pending@.len() && in_profile(
                f@.members,
                rows_model(pending@)[i as int].requester,
                profile@,
            ),
        // Each once, in the order of `pending`.
        forall|a: int, b: int| 0 <= a < b < r@.len() ==> #[trigger] r@[a] < #[trigger] r@[b],
{
    proof {
        use_type_invariant(f);
    }
    let members = f.members.as_slice();
    let ghost ms = members_model(members@);
    let ghost rm = rows_model(pending@);
    let mut out: Vec<usize> = Vec::new();
    let mut i: usize = 0;
    while i < pending.len()
        invariant
            i <= pending@.len(),
            ms == members_model(members@),
            rm == rows_model(pending@),
            forall|a: int|
                0 <= a < out@.len() ==> (#[trigger] out@[a]) < i && in_profile(
                    ms,
                    rm[out@[a] as int].requester,
                    profile@,
                ),
            forall|x: int|
                0 <= x < i && in_profile(ms, (#[trigger] rm[x]).requester, profile@)
                    ==> out@.contains(x as usize),
            forall|a: int, b: int|
                0 <= a < b < out@.len() ==> #[trigger] out@[a] < #[trigger] out@[b],
        decreases pending@.len() - i,
    {
        if member_in_profile(members, pending[i].requester, profile) {
            proof {
                assert forall|x: int|
                    0 <= x < i && in_profile(
                        ms,
                        (#[trigger] rm[x]).requester,
                        profile@,
                    ) implies out@.push(i).contains(x as usize) by {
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

/// Decides which rows stay when the actor of `stopped` stops, which is when
/// [`ActorRecord::step`] says to forget the account's own rows.
/// `requesters` holds the requester of every row the pool took, waiting or
/// not, in the rows' order. The answer holds places in `requesters`, and
/// the coordinator keeps those rows and no other.
///
/// KS-40: the answer holds exactly the rows of every other requester, each
/// once and in the order of `requesters`. So every row of the stopped
/// account is forgotten, whatever it holds, and no row of another account
/// is forgotten or moved. KS-28: no precondition and no panic.
pub fn rows_kept_at_stop(stopped: AcctId, requesters: &[AcctId]) -> (kept: Vec<usize>)
    ensures
        kept_at_stop(stopped, requesters@, kept@),
        // KS-40. Exactly the rows of the other requesters.
        forall|i: usize|
            #![trigger kept@.contains(i)]
            kept@.contains(i) <==> i < requesters@.len() && requesters@[i as int] != stopped,
        // Each once, in the order of `requesters`.
        forall|a: int, b: int|
            0 <= a < b < kept@.len() ==> #[trigger] kept@[a] < #[trigger] kept@[b],
{
    let mut kept: Vec<usize> = Vec::new();
    let mut i: usize = 0;
    while i < requesters.len()
        invariant
            i <= requesters@.len(),
            forall|a: int|
                0 <= a < kept@.len() ==> (#[trigger] kept@[a]) < i && requesters@[kept@[a] as int]
                    != stopped,
            forall|x: int|
                0 <= x < i && (#[trigger] requesters@[x]) != stopped ==> kept@.contains(x as usize),
            forall|a: int, b: int|
                0 <= a < b < kept@.len() ==> #[trigger] kept@[a] < #[trigger] kept@[b],
        decreases requesters@.len() - i,
    {
        if !requesters[i].same(stopped) {
            proof {
                assert forall|x: int|
                    0 <= x < i && (#[trigger] requesters@[x]) != stopped implies kept@.push(
                    i,
                ).contains(x as usize) by {
                    let a = choose|a: int| 0 <= a < kept@.len() && kept@[a] == x as usize;
                    assert(kept@.push(i)[a] == x as usize);
                }
                assert(kept@.push(i)[kept@.len() as int] == i);
            }
            kept.push(i);
        }
        i += 1;
    }
    kept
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

/// Two lists that hold the same items, each in the strict order `before`,
/// are one list.
proof fn lemma_sorted_lists_of_one_set_are_equal<T>(
    before: spec_fn(T, T) -> bool,
    a: Seq<T>,
    b: Seq<T>,
)
    requires
        forall|u: T, v: T| !(#[trigger] before(u, v) && before(v, u)),
        forall|x: int, y: int| 0 <= x < y < a.len() ==> before(#[trigger] a[x], #[trigger] a[y]),
        forall|x: int, y: int| 0 <= x < y < b.len() ==> before(#[trigger] b[x], #[trigger] b[y]),
        forall|c: T| a.contains(c) <==> b.contains(c),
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
        assert forall|c: T| a1.contains(c) <==> b1.contains(c) by {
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
/// by the pool and the action is a reply, a quote, a reaction, a forward, a
/// pin, an unpin or a report (D46, D56). A read receipt never needs it, and
/// no action on an `Own` row does.
pub proof fn lemma_ks24_confirmation_only_for_acting_on_a_pooled_row(
    action: RowAction,
    row: Provenance,
)
    ensures
        spec_needs_confirmation(action, row) <==> row is Pooled && (action is Reply
            || action is Quote || action is React || action is Forward || action is Pin
            || action is Unpin || action is Report),
        !spec_needs_confirmation(RowAction::ReadReceipt, row),
        !spec_needs_confirmation(action, Provenance::Own),
        spec_needs_confirmation(RowAction::Reply, Provenance::Pooled),
        spec_needs_confirmation(RowAction::Quote, Provenance::Pooled),
        spec_needs_confirmation(RowAction::React, Provenance::Pooled),
        spec_needs_confirmation(RowAction::Forward, Provenance::Pooled),
        spec_needs_confirmation(RowAction::Pin, Provenance::Pooled),
        spec_needs_confirmation(RowAction::Unpin, Provenance::Pooled),
        spec_needs_confirmation(RowAction::Report, Provenance::Pooled),
{
}

/// KS-41. The setting, in values: under `allow` none of the eight actions
/// asks on a pooled row; under `ask`, under a failed read and under an
/// unread setting each of the seven that KS-24 names asks, and a read
/// receipt does not; and a row of the account's own asks under no read.
pub proof fn lemma_ks41_cases()
    ensures
        ({
            let pooled = Provenance::Pooled;
            let allow = ConfirmRead::Value(PoolConfirm::Allow);
            let ask = ConfirmRead::Value(PoolConfirm::Ask);
            let failed = ConfirmRead::Failed;
            let unread = ConfirmRead::Unresolved;
            // `allow`: nothing asks.
            &&& !spec_asks_first(RowAction::Reply, pooled, allow)
            &&& !spec_asks_first(RowAction::Quote, pooled, allow)
            &&& !spec_asks_first(RowAction::React, pooled, allow)
            &&& !spec_asks_first(RowAction::Forward, pooled, allow)
            &&& !spec_asks_first(RowAction::Pin, pooled, allow)
            &&& !spec_asks_first(RowAction::Unpin, pooled, allow)
            &&& !spec_asks_first(RowAction::Report, pooled, allow)
            &&& !spec_asks_first(
                RowAction::ReadReceipt,
                pooled,
                allow,
            )
            // `ask`: the seven ask.
            &&& spec_asks_first(RowAction::Reply, pooled, ask)
            &&& spec_asks_first(RowAction::Quote, pooled, ask)
            &&& spec_asks_first(RowAction::React, pooled, ask)
            &&& spec_asks_first(RowAction::Forward, pooled, ask)
            &&& spec_asks_first(RowAction::Pin, pooled, ask)
            &&& spec_asks_first(RowAction::Unpin, pooled, ask)
            &&& spec_asks_first(RowAction::Report, pooled, ask)
            &&& !spec_asks_first(
                RowAction::ReadReceipt,
                pooled,
                ask,
            )
            // A read that failed asks.
            &&& spec_asks_first(RowAction::Reply, pooled, failed)
            &&& spec_asks_first(RowAction::Unpin, pooled, failed)
            &&& spec_asks_first(RowAction::Report, pooled, failed)
            &&& !spec_asks_first(
                RowAction::ReadReceipt,
                pooled,
                failed,
            )
            // A setting nothing has been read for asks.
            &&& spec_asks_first(RowAction::Reply, pooled, unread)
            &&& spec_asks_first(RowAction::Unpin, pooled, unread)
            &&& spec_asks_first(RowAction::Report, pooled, unread)
            &&& !spec_asks_first(
                RowAction::ReadReceipt,
                pooled,
                unread,
            )
            // A row of the account's own never asks.
            &&& !spec_asks_first(RowAction::Reply, Provenance::Own, ask)
            &&& !spec_asks_first(RowAction::Report, Provenance::Own, failed)
            &&& !spec_asks_first(RowAction::Pin, Provenance::Own, allow)
        }),
{
}

/// KS-41. The setting only takes asking away, and only as `allow`: an
/// action asks under a read exactly when KS-24 asks for it and the read is
/// not a value read as `allow`; whatever asks under any read asks under
/// `ask`; and two reads of which neither is `allow` answer alike. Over a
/// row as the pool's bookkeeping gives it (KS-33): an action asks exactly
/// when the pool shows the row, the action is no read receipt and the read
/// is not `allow`, so a row that waits, a hidden one and one the account
/// decrypted itself ask under no read.
pub proof fn lemma_ks41_the_setting_only_takes_asking_away(
    action: RowAction,
    row: Provenance,
    confirm: ConfirmRead,
    other: ConfirmRead,
    own_undecryptable: bool,
    result: PoolResult,
)
    ensures
        spec_asks_first(action, row, confirm) <==> spec_needs_confirmation(action, row) && confirm
            != ConfirmRead::Value(PoolConfirm::Allow),
        spec_confirm_asks(confirm) <==> confirm != ConfirmRead::Value(PoolConfirm::Allow),
        spec_asks_first(action, row, confirm) ==> spec_asks_first(
            action,
            row,
            ConfirmRead::Value(PoolConfirm::Ask),
        ),
        spec_asks_first(action, row, ConfirmRead::Value(PoolConfirm::Ask))
            == spec_needs_confirmation(action, row),
        confirm != ConfirmRead::Value(PoolConfirm::Allow) && other != ConfirmRead::Value(
            PoolConfirm::Allow,
        ) ==> spec_asks_first(action, row, confirm) == spec_asks_first(action, row, other),
        spec_asks_first(action, spec_row_provenance(own_undecryptable, result), confirm) <==> (
        spec_row_standing(own_undecryptable, result) is Pooled && !(action is ReadReceipt)
            && confirm != ConfirmRead::Value(PoolConfirm::Allow)),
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

/// KS-42. The re-fetch, in values, under the plan of `once-and-per-message`
/// and for the account's own row unless said otherwise: a first sight of a
/// row that lacks a key fetches for a session never asked, and again after
/// a fetch that found nothing, that sent nothing and that failed; it does
/// not while a fetch is in flight or after the backup returned a key; a
/// later sight of a row fetches under no record; a row refused for sender
/// trust or for another reason does not fetch; nothing fetches under
/// `once`, and no pooled attempt does. And the records: a fetch that goes
/// out is in flight, each outcome is the record of the fetch in flight, and
/// an outcome told to a record not in flight changes nothing.
pub proof fn lemma_ks42_cases()
    ensures
        ({
            let per_message = spec_download_plan(BackupDownload::OnceAndPerMessage);
            let once = spec_download_plan(BackupDownload::Once);
            let own = FetchCause::OwnRow;
            let pooled = FetchCause::PooledAttempt;
            let missing = UtdReason::MissingSession;
            let index = UtdReason::UnknownIndex;
            let out = FetchStep { record: SessionFetch::InFlight, fetch: true };
            let kept = |record: SessionFetch| FetchStep { record, fetch: false };
            // A first sight of a row that lacks a key: fetched.
            &&& spec_row_seen(SessionFetch::Unasked, per_message, own, missing, true) == out
            &&& spec_row_seen(SessionFetch::Unasked, per_message, own, index, true)
                == out
            // Again after a fetch that found nothing, sent nothing or failed.
            &&& spec_row_seen(SessionFetch::NotInBackup, per_message, own, missing, true) == out
            &&& spec_row_seen(SessionFetch::NoBackup, per_message, own, missing, true) == out
            &&& spec_row_seen(SessionFetch::Failed, per_message, own, index, true)
                == out
            // Not while one is in flight, and not after a key came back.
            &&& spec_row_seen(SessionFetch::InFlight, per_message, own, missing, true) == kept(
                SessionFetch::InFlight,
            )
            &&& spec_row_seen(SessionFetch::KeyReturned, per_message, own, index, true) == kept(
                SessionFetch::KeyReturned,
            )
            // A later sight of a row fetches under no record.
            &&& spec_row_seen(SessionFetch::Unasked, per_message, own, missing, false) == kept(
                SessionFetch::Unasked,
            )
            &&& spec_row_seen(SessionFetch::NotInBackup, per_message, own, missing, false) == kept(
                SessionFetch::NotInBackup,
            )
            &&& spec_row_seen(SessionFetch::Failed, per_message, own, index, false) == kept(
                SessionFetch::Failed,
            )
            // A row a key would not cure does not fetch.
            &&& !spec_row_seen(
                SessionFetch::Unasked,
                per_message,
                own,
                UtdReason::SenderNotTrusted,
                true,
            ).fetch
            &&& !spec_row_seen(
                SessionFetch::NotInBackup,
                per_message,
                own,
                UtdReason::Other,
                true,
            ).fetch
            // Nothing under `once`, and no pooled attempt.
            &&& spec_row_seen(SessionFetch::Unasked, once, own, missing, true) == kept(
                SessionFetch::Unasked,
            )
            &&& spec_row_seen(SessionFetch::NotInBackup, once, own, missing, true) == kept(
                SessionFetch::NotInBackup,
            )
            &&& spec_row_seen(SessionFetch::Unasked, per_message, pooled, missing, true) == kept(
                SessionFetch::Unasked,
            )
            &&& spec_row_seen(SessionFetch::NotInBackup, per_message, pooled, missing, true)
                == kept(
                SessionFetch::NotInBackup,
            )
            // Each outcome is the record of the fetch in flight.
            &&& spec_answered(SessionFetch::InFlight, FetchOutcome::KeyReturned)
                == SessionFetch::KeyReturned
            &&& spec_answered(SessionFetch::InFlight, FetchOutcome::NotInBackup)
                == SessionFetch::NotInBackup
            &&& spec_answered(SessionFetch::InFlight, FetchOutcome::NoBackup)
                == SessionFetch::NoBackup
            &&& spec_answered(SessionFetch::InFlight, FetchOutcome::Failed)
                == SessionFetch::Failed
            // An outcome told to a record not in flight changes nothing.
            &&& spec_answered(SessionFetch::Unasked, FetchOutcome::KeyReturned)
                == SessionFetch::Unasked
            &&& spec_answered(SessionFetch::NotInBackup, FetchOutcome::KeyReturned)
                == SessionFetch::NotInBackup
            &&& spec_answered(SessionFetch::KeyReturned, FetchOutcome::NotInBackup)
                == SessionFetch::KeyReturned
            &&& spec_answered(SessionFetch::Failed, FetchOutcome::NoBackup) == SessionFetch::Failed
        }),
{
}

/// KS-42. The re-fetch over a run of one session's record. A fetch goes out
/// only where KS-25 allows one, so for no pooled attempt and under no plan
/// of `once`; a sight that fetches nothing leaves the record as it was.
/// While a fetch is in flight no sight sends a second one, and once the
/// backup returned a key no sight sends another. After a fetch that found
/// nothing, that sent nothing or that failed, a sight fetches exactly as it
/// would for a session never asked. No answer leaves a fetch in flight, and
/// a second answer to one fetch changes nothing.
pub proof fn lemma_ks42_one_fetch_at_a_time_and_again_only_at_a_new_row(
    record: SessionFetch,
    plan: DownloadPlan,
    cause: FetchCause,
    reason: UtdReason,
    first_sight: bool,
    plan2: DownloadPlan,
    cause2: FetchCause,
    reason2: UtdReason,
    first_sight2: bool,
    setting: BackupDownload,
    outcome: FetchOutcome,
    outcome2: FetchOutcome,
)
    ensures
        ({
            let step = spec_row_seen(record, plan, cause, reason, first_sight);
            let told = spec_answered(step.record, outcome);
            let next = spec_row_seen(told, plan2, cause2, reason2, first_sight2);
            let fresh = spec_row_seen(SessionFetch::Unasked, plan2, cause2, reason2, first_sight2);
            // Only where KS-25 allows.
            &&& step.fetch ==> spec_fetch_allowed(plan, cause)
            &&& step.fetch ==> cause is OwnRow && plan.own_row_fetch
            &&& !spec_row_seen(record, plan, FetchCause::PooledAttempt, reason, first_sight).fetch
            &&& !spec_row_seen(
                record,
                spec_download_plan(BackupDownload::Once),
                cause,
                reason,
                first_sight,
            ).fetch
            &&& spec_row_seen(record, spec_download_plan(setting), cause, reason, first_sight).fetch
                ==> setting is OnceAndPerMessage
            // The record moves exactly when the fetch goes out.
            &&& step.fetch ==> step.record is InFlight && !(record is InFlight)
            &&& !step.fetch ==> step.record
                == record
            // One fetch at a time.
            &&& step.fetch ==> !spec_row_seen(
                step.record,
                plan2,
                cause2,
                reason2,
                first_sight2,
            ).fetch
            // None after the backup returned a key.
            &&& step.fetch && outcome is KeyReturned ==> !next.fetch && next.record
                == told
            // After a fetch that did not return a key, as for a session
            // never asked.
            &&& step.fetch && !(outcome is KeyReturned) ==> next.fetch
                == fresh.fetch
            // No answer leaves a fetch in flight, and a second answer
            // changes nothing.
            &&& !(told is InFlight)
            &&& spec_answered(told, outcome2) == told
        }),
{
}

/// KS-42 over KS-30. A row fetches at most once in a run: its second sight
/// is not a first one (`SeenRows::sight`), and a sight that is not the
/// first fetches nothing and leaves the record as it was, whatever the
/// record, the plan and the reason.
pub proof fn lemma_ks42_a_row_fetches_at_most_once(
    seen: Seq<Seq<char>>,
    event: Seq<char>,
    record: SessionFetch,
    plan: DownloadPlan,
    cause: FetchCause,
    reason: UtdReason,
)
    ensures
        ({
            let again = spec_sight(spec_sight(seen, event).0, event).1;
            &&& !again
            &&& spec_row_seen(record, plan, cause, reason, again) == FetchStep {
                record,
                fetch: false,
            }
        }),
{
    // KS-30: the second sight of a row is not a first one.
    lemma_ks30_a_sight_takes_up_an_unseen_row(seen, event);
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

/// The place of the first sight of the row that sight `i` shows.
proof fn lemma_first_sight(sights: Seq<Seq<char>>, i: int) -> (first: int)
    requires
        0 <= i < sights.len(),
    ensures
        0 <= first <= i,
        sights[first] == sights[i],
        forall|j: int| 0 <= j < first ==> (#[trigger] sights[j]) != sights[i],
    decreases i,
{
    if exists|j: int| 0 <= j < i && (#[trigger] sights[j]) == sights[i] {
        let j = choose|j: int| 0 <= j < i && (#[trigger] sights[j]) == sights[i];
        lemma_first_sight(sights, j)
    } else {
        i
    }
}

/// Every row's room and session are among the keys of the rows.
proof fn lemma_every_row_has_its_key(rows: Seq<RowModel>)
    ensures
        every_key_received(keys_of(rows), rows),
{
    assert forall|i: int| 0 <= i < rows.len() implies key_received(
        keys_of(rows),
        #[trigger] rows[i],
    ) by {
        assert(key_matches(keys_of(rows)[i], rows[i]));
    }
}

/// A sight of a run takes its row up exactly when no earlier sight showed
/// that row.
proof fn lemma_taken_up_exactly_when_not_shown_before(sights: Seq<Seq<char>>, i: int)
    requires
        0 <= i < sights.len(),
    ensures
        taken_up_at(sights, i) <==> forall|j: int|
            0 <= j < i ==> (#[trigger] sights[j]) != sights[i],
{
    let earlier = sights.take(i);
    lemma_ks30_the_rows_seen_are_the_rows_of_the_sights(earlier);
    if exists|j: int| 0 <= j < i && (#[trigger] sights[j]) == sights[i] {
        let j = choose|j: int| 0 <= j < i && (#[trigger] sights[j]) == sights[i];
        assert(earlier[j] == sights[i]);
    }
}

/// KS-30. One sight: a row is taken up exactly when it was not seen before,
/// and it is seen afterwards. A row seen before changes nothing, a row not
/// seen before is added after the others, and a second sight straight after
/// the first is not taken up. A list that held each row once still does.
pub proof fn lemma_ks30_a_sight_takes_up_an_unseen_row(seen: Seq<Seq<char>>, event: Seq<char>)
    ensures
        spec_sight(seen, event).1 <==> !seen.contains(event),
        spec_sight(seen, event).0 == (if seen.contains(event) {
            seen
        } else {
            seen.push(event)
        }),
        spec_sight(seen, event).0.contains(event),
        !spec_sight(spec_sight(seen, event).0, event).1,
        seen.no_duplicates() ==> spec_sight(seen, event).0.no_duplicates(),
{
    assert(seen.push(event)[seen.len() as int] == event);
}

/// KS-30. A run of sights, from an asker that had seen none: the rows seen
/// after it are the rows of its sights, each held once, and one more sight
/// extends the run by one step.
pub proof fn lemma_ks30_the_rows_seen_are_the_rows_of_the_sights(sights: Seq<Seq<char>>)
    ensures
        seen_after(Seq::<Seq<char>>::empty()) == Seq::<Seq<char>>::empty(),
        seen_after(sights).no_duplicates(),
        forall|e: Seq<char>|
            #![trigger seen_after(sights).contains(e)]
            #![trigger sights.contains(e)]
            seen_after(sights).contains(e) <==> sights.contains(e),
        forall|event: Seq<char>| #[trigger]
            seen_after(sights.push(event)) == spec_sight(seen_after(sights), event).0,
    decreases sights.len(),
{
    assert forall|event: Seq<char>| #[trigger]
        seen_after(sights.push(event)) == spec_sight(seen_after(sights), event).0 by {
        assert(sights.push(event).drop_last() =~= sights);
    }
    if sights.len() > 0 {
        let rest = sights.drop_last();
        let last = sights.last();
        let before = seen_after(rest);
        lemma_ks30_the_rows_seen_are_the_rows_of_the_sights(rest);
        assert forall|e: Seq<char>|
            #![trigger seen_after(sights).contains(e)]
            #![trigger sights.contains(e)]
            seen_after(sights).contains(e) <==> sights.contains(e) by {
            if sights.contains(e) {
                let k = choose|k: int| 0 <= k < sights.len() && sights[k] == e;
                if k < rest.len() {
                    assert(rest[k] == e);
                }
            }
            if !before.contains(last) {
                assert(before.push(last)[before.len() as int] == last);
                if before.contains(e) {
                    let k = choose|k: int| 0 <= k < before.len() && before[k] == e;
                    assert(before.push(last)[k] == e);
                }
            }
        }
    }
}

/// KS-30. Ask once: over a run of sights from an asker that had seen none,
/// a sight takes its row up exactly when no earlier sight showed that row.
/// So no later sight of the row is taken up, and every row shown is taken up
/// at one sight, its first.
pub proof fn lemma_ks30_a_row_is_taken_up_at_its_first_sight_alone(sights: Seq<Seq<char>>, i: int)
    requires
        0 <= i < sights.len(),
    ensures
        taken_up_at(sights, i) <==> forall|j: int|
            0 <= j < i ==> (#[trigger] sights[j]) != sights[i],
        forall|k: int|
            #![trigger taken_up_at(sights, k)]
            i < k < sights.len() && sights[k] == sights[i] ==> !taken_up_at(sights, k),
        exists|j: int| 0 <= j <= i && sights[j] == sights[i] && #[trigger] taken_up_at(sights, j),
{
    lemma_taken_up_exactly_when_not_shown_before(sights, i);
    assert forall|k: int|
        #![trigger taken_up_at(sights, k)]
        i < k < sights.len() && sights[k] == sights[i] implies !taken_up_at(sights, k) by {
        lemma_taken_up_exactly_when_not_shown_before(sights, k);
    }
    let first = lemma_first_sight(sights, i);
    lemma_taken_up_exactly_when_not_shown_before(sights, first);
}

/// KS-31. Ask everything again: when every waiting row's room and session
/// are among the keys, a row is asked again exactly when the account is a
/// candidate for the row's requester. The keys of the rows themselves are
/// such a list, and so is any list that holds them, whatever else it holds
/// and however often. No row of the account itself is asked again, and none
/// while the pool is off.
pub proof fn lemma_ks31_with_every_key_a_row_is_asked_exactly_of_a_candidate(
    f: ProfileFactsModel,
    candidate: AcctId,
    keys: Seq<KeyModel>,
    rows: Seq<RowModel>,
    i: int,
)
    requires
        0 <= i < rows.len(),
    ensures
        every_key_received(keys_of(rows), rows),
        keys_of(rows).len() == rows.len(),
        keys_of(rows)[i] == (KeyModel { room: rows[i].room, session: rows[i].session }),
        every_key_received(keys, rows) <==> forall|x: int|
            0 <= x < rows.len() ==> key_received(keys, #[trigger] rows[x]),
        key_received(keys, rows[i]) <==> exists|k: int|
            0 <= k < keys.len() && (#[trigger] keys[k]).room == rows[i].room && keys[k].session
                == rows[i].session,
        every_key_received(keys, rows) ==> (retried(f, candidate, keys, rows[i]) <==> is_candidate(
            f.facts_for(rows[i].requester),
            candidate,
        )),
        every_key_received(keys, rows) && retried(f, candidate, keys, rows[i]) ==> rows[i].requester
            != candidate && f.enabled,
{
    lemma_every_row_has_its_key(rows);
}

/// KS-31. Asking everything again is a retry with every key: an answer of
/// `retry_all` and an answer of `retry_targets` for keys among which every
/// waiting row's room and session are, for the same facts, account and rows,
/// are one list.
pub proof fn lemma_ks31_asking_everything_again_is_a_retry_with_every_key(
    f: ProfileFactsModel,
    candidate: AcctId,
    keys: Seq<KeyModel>,
    rows: Seq<RowModel>,
    all: Seq<usize>,
    targets: Seq<usize>,
)
    requires
        every_key_received(keys, rows),
        // `all` is an answer of `retry_all`.
        forall|i: usize|
            #![trigger all.contains(i)]
            all.contains(i) <==> i < rows.len() && is_candidate(
                f.facts_for(rows[i as int].requester),
                candidate,
            ),
        forall|a: int, b: int| 0 <= a < b < all.len() ==> #[trigger] all[a] < #[trigger] all[b],
        // `targets` is an answer of `retry_targets` for `keys`.
        forall|i: usize|
            #![trigger targets.contains(i)]
            targets.contains(i) <==> i < rows.len() && retried(f, candidate, keys, rows[i as int]),
        forall|a: int, b: int|
            0 <= a < b < targets.len() ==> #[trigger] targets[a] < #[trigger] targets[b],
    ensures
        all == targets,
{
    let before = |u: usize, v: usize| u < v;
    lemma_sorted_lists_of_one_set_are_equal(before, all, targets);
}

/// KS-32. Drop a result: a result stays exactly while its decrypter is a
/// candidate for the requester. So none stays while the pool is off, none of
/// the requester's own, none of an account that is not listed, and, in a
/// list that names no account twice, none of an account that is not signed
/// in, is not unlocked, or is in another profile than the requester. A
/// result stays under the facts its permit was issued under.
pub proof fn lemma_ks32_a_result_stays_exactly_while_its_decrypter_is_a_candidate(
    f: PoolModel,
    by: AcctId,
    j: int,
)
    ensures
        !f.enabled ==> !is_candidate(f, by),
        !is_candidate(f, f.requester),
        (forall|k: int| 0 <= k < f.members.len() ==> (#[trigger] f.members[k]).acct != by)
            ==> !is_candidate(f, by),
        listed_once(f.members) && 0 <= j < f.members.len() && f.members[j].acct == by && (
        !f.members[j].signed_in || !f.members[j].unlocked) ==> !is_candidate(f, by),
        listed_once(f.members) && 0 <= j < f.members.len() && f.members[j].acct == by ==> forall|
            i: int,
        |
            0 <= i < f.members.len() && (#[trigger] f.members[i]).acct == f.requester
                && f.members[i].profile != f.members[j].profile ==> !is_candidate(f, by),
        forall|p: PermitModel| #[trigger]
            permit_ok(p, f) && p.decrypter == by ==> is_candidate(f, by),
{
}

/// KS-33. How a row stands: the account's own decryption comes before the
/// pool's result, and a row waits exactly while nothing shows it. A row is
/// its own exactly when the account's client does not hold it as
/// undecryptable; otherwise it is pooled, hidden or waiting as the pool
/// shows a result, hides one or has none. It waits exactly when it is
/// waiting or hidden, so a hidden row keeps waiting, and a row the account
/// or the pool shows does not. It is `Pooled` for the confirmation exactly
/// when it stands as pooled, so an action needs the confirmation only then.
pub proof fn lemma_ks33_a_row_waits_exactly_while_nothing_shows_it(
    own_undecryptable: bool,
    result: PoolResult,
    action: RowAction,
)
    ensures
        ({
            let standing = spec_row_standing(own_undecryptable, result);
            let pending = spec_row_pending(own_undecryptable, result);
            let provenance = spec_row_provenance(own_undecryptable, result);
            &&& standing is Own <==> !own_undecryptable
            &&& standing is Pooled <==> own_undecryptable && result is Shown
            &&& standing is Hidden <==> own_undecryptable && result is Hidden
            &&& standing is Waiting <==> own_undecryptable && result is Nothing
            &&& pending <==> standing is Waiting || standing is Hidden
            &&& pending <==> !(standing is Own) && !(standing is Pooled)
            &&& pending <==> own_undecryptable && !(result is Shown)
            &&& provenance is Pooled <==> standing is Pooled
            &&& pending ==> provenance is Own
            &&& spec_needs_confirmation(action, provenance) <==> standing is Pooled && !(
            action is ReadReceipt)
        }),
{
}

/// KS-34. Unset means off: the pool is on exactly when `key_pool.enabled`
/// was read and its resolved value is `true`. A value that was read decides.
/// A read that failed and a profile nothing has been read for are off, and
/// then no account is a candidate, whoever asks and whatever the accounts.
pub proof fn lemma_ks34_the_pool_is_on_only_for_a_value_read_as_true(
    read: EnabledRead,
    requester: AcctId,
    members: Seq<MemberModel>,
    c: AcctId,
)
    ensures
        spec_pool_enabled(read) <==> read == EnabledRead::Value(true),
        read matches EnabledRead::Value(value) ==> spec_pool_enabled(read) == value,
        !spec_pool_enabled(EnabledRead::Failed),
        !spec_pool_enabled(EnabledRead::Unresolved),
        read != EnabledRead::Value(true) ==> !is_candidate(
            PoolModel { requester, members, enabled: spec_pool_enabled(read) },
            c,
        ),
{
}

/// KS-35. Selectable rows: the selection rests on a message, on a row that
/// shows as undecryptable, or on a row that a feature module's renderer or
/// the generic fallback draws (D55), and on nothing else.
pub proof fn lemma_ks35_the_selection_rests_on_the_rows_that_are_drawn(kind: RowKind)
    ensures
        spec_selectable(kind) <==> kind is Message || kind is Undecryptable || kind is Module
            || kind is Fallback,
        spec_selectable(RowKind::Message),
        spec_selectable(RowKind::Undecryptable),
        spec_selectable(RowKind::Module),
        spec_selectable(RowKind::Fallback),
        !spec_selectable(RowKind::Other),
        !spec_selectable(RowKind::Virtual),
        !spec_selectable(RowKind::Undrawn),
{
}

/// KS-36. Signed in: an entry made from an actor's state is signed in
/// exactly while the actor runs and the server has not rejected its token,
/// and unlocked exactly while the actor runs. In a list that names no
/// account twice, the account of an actor whose token was rejected, or of no
/// actor, is never a candidate. The account of a running actor is one
/// exactly when the pool is on, it is not the requester, and the requester
/// is listed in its profile.
pub proof fn lemma_ks36_only_the_account_of_a_running_actor_is_a_candidate(
    f: PoolModel,
    j: int,
    state: ActorState,
)
    requires
        listed_once(f.members),
        0 <= j < f.members.len(),
        f.members[j] == spec_member(
            f.members[j].acct,
            f.members[j].profile,
            f.members[j].order,
            state,
        ),
    ensures
        spec_availability(state).signed_in <==> state is Running,
        spec_availability(state).unlocked <==> !(state is Stopped),
        f.members[j].signed_in <==> state is Running,
        f.members[j].unlocked <==> !(state is Stopped),
        state is TokenRejected || state is Stopped ==> !is_candidate(f, f.members[j].acct),
        state is Running ==> (is_candidate(f, f.members[j].acct) <==> f.enabled && f.members[j].acct
            != f.requester && exists|i: int|
            0 <= i < f.members.len() && (#[trigger] f.members[i]).acct == f.requester
                && f.members[i].profile == f.members[j].profile),
{
    if state is Running && f.enabled && f.members[j].acct != f.requester && exists|i: int|
        0 <= i < f.members.len() && (#[trigger] f.members[i]).acct == f.requester
            && f.members[i].profile == f.members[j].profile {
        let i = choose|i: int|
            0 <= i < f.members.len() && (#[trigger] f.members[i]).acct == f.requester
                && f.members[i].profile == f.members[j].profile;
        assert(pools_with(f.members, f.requester, i, j));
    }
}

/// The ask after a run of steps: it lives exactly when the row waited at
/// every step and the list had an account for each, and has then named one
/// account a step. A run of no steps leaves the ask as it was.
proof fn lemma_ask_after_a_run(m: AskModel, facts: Seq<(bool, PoolResult)>)
    ensures
        spec_ask_after(m, facts) == (if waited_through(facts, facts.len() as int) && (facts.len()
            == 0 || m.asked + facts.len() <= m.list.len()) {
            Some(AskModel { list: m.list, asked: m.asked + facts.len() })
        } else {
            None::<AskModel>
        }),
    decreases facts.len(),
{
    if facts.len() > 0 {
        let rest = facts.drop_last();
        let last = facts.last();
        let n = facts.len() as int;
        lemma_ask_after_a_run(m, rest);
        assert(waited_through(facts, n) <==> waited_through(rest, n - 1) && spec_row_pending(
            last.0,
            last.1,
        )) by {
            if waited_through(rest, n - 1) && spec_row_pending(last.0, last.1) {
                assert forall|j: int| 0 <= j < n implies spec_row_pending(
                    (#[trigger] facts[j]).0,
                    facts[j].1,
                ) by {
                    if j < n - 1 {
                        assert(spec_row_pending(rest[j].0, rest[j].1));
                    }
                }
            }
        }
    }
}

/// KS-37. One step of an ask: it names the next account of the list exactly
/// while the row waits and an account is left, and the ask that is left has
/// the same list with one more account named. A hidden result never ends an
/// ask that has an account left, and a shown result, or the account's own
/// decryption, always ends it. An ask ends as `NotWaiting` exactly when the
/// row no longer waits, whether or not an account is left.
pub proof fn lemma_ks37_an_ask_goes_on_exactly_while_the_row_waits(
    m: AskModel,
    own_undecryptable: bool,
    result: PoolResult,
)
    ensures
        spec_ask_next(m, own_undecryptable, result) is Some <==> own_undecryptable && !(
        result is Shown) && m.asked < m.list.len(),
        spec_ask_next(m, own_undecryptable, result) is Some <==> spec_row_pending(
            own_undecryptable,
            result,
        ) && m.asked < m.list.len(),
        spec_ask_next(m, own_undecryptable, result) matches Some(step) ==> step.0
            == m.list[m.asked as int] && step.1 == (AskModel { list: m.list, asked: m.asked + 1 }),
        own_undecryptable && result is Hidden && m.asked < m.list.len() ==> spec_ask_next(
            m,
            own_undecryptable,
            result,
        ) is Some,
        result is Shown || !own_undecryptable ==> spec_ask_next(
            m,
            own_undecryptable,
            result,
        ) is None && spec_ask_end(own_undecryptable, result) is NotWaiting,
        spec_ask_end(own_undecryptable, result) is NotWaiting <==> !own_undecryptable
            || result is Shown,
        spec_ask_end(own_undecryptable, result) is Exhausted <==> own_undecryptable && !(
        result is Shown),
{
}

/// KS-37. A run of steps, each given what the row held then: step `i` names
/// entry `i` of the accounts the ask had left exactly when the row waited at
/// every step up to it and the list is that long, and names nothing
/// otherwise. So the accounts named are a prefix of the list, in its order;
/// once a step names nothing, no later step names one; and in a list that
/// holds each account once, no account is named twice.
pub proof fn lemma_ks37_an_ask_names_its_list_in_order_until_it_ends(
    m: AskModel,
    facts: Seq<(bool, PoolResult)>,
    i: int,
)
    requires
        0 <= i < facts.len(),
    ensures
        spec_named_at(m, facts, i) == (if (forall|j: int|
            0 <= j <= i ==> spec_row_pending((#[trigger] facts[j]).0, facts[j].1)) && m.asked + i
            < m.list.len() {
            Some(m.list[m.asked + i])
        } else {
            None::<AcctId>
        }),
        spec_named_at(m, facts, i) is None ==> forall|k: int|
            i < k < facts.len() ==> #[trigger] spec_named_at(m, facts, k) is None,
        m.list.no_duplicates() && spec_named_at(m, facts, i) is Some ==> forall|k: int|
            i < k < facts.len() ==> #[trigger] spec_named_at(m, facts, k) != spec_named_at(
                m,
                facts,
                i,
            ),
{
    lemma_named_at(m, facts, i);
    assert forall|k: int| i < k < facts.len() implies (spec_named_at(m, facts, i) is None
        ==> #[trigger] spec_named_at(m, facts, k) is None) && (m.list.no_duplicates()
        && spec_named_at(m, facts, i) is Some ==> spec_named_at(m, facts, k) != spec_named_at(
        m,
        facts,
        i,
    )) by {
        lemma_named_at(m, facts, k);
    }
}

/// The account a step of a run names, in closed form.
proof fn lemma_named_at(m: AskModel, facts: Seq<(bool, PoolResult)>, i: int)
    requires
        0 <= i < facts.len(),
    ensures
        spec_named_at(m, facts, i) == (if waited_through(facts, i + 1) && m.asked + i
            < m.list.len() {
            Some(m.list[m.asked + i])
        } else {
            None::<AcctId>
        }),
        waited_through(facts, i + 1) <==> forall|j: int|
            0 <= j <= i ==> spec_row_pending((#[trigger] facts[j]).0, facts[j].1),
{
    let before = facts.take(i);
    lemma_ask_after_a_run(m, before);
    if waited_through(before, i) && spec_row_pending(facts[i].0, facts[i].1) {
        assert forall|j: int| 0 <= j < i + 1 implies spec_row_pending(
            (#[trigger] facts[j]).0,
            facts[j].1,
        ) by {
            if j < i {
                assert(spec_row_pending(before[j].0, before[j].1));
            }
        }
    }
}

/// KS-38. Asking again when the pool turns on. The pool turns on exactly
/// when the setting was not read as `true` before and is now, and off in the
/// reverse case. While it is unchanged no account becomes or stops being a
/// candidate through the setting; once it has turned off there is none, and
/// before it turned on there was none. A row is named exactly when the list
/// has an entry of its requester in the profile. In a list that names no
/// account twice, every candidate of such a requester is in the profile
/// too, and a requester outside the profile has no candidate in it: the
/// rows named are the ones the profile's accounts can be asked for.
pub proof fn lemma_ks38_the_pool_turns_on_for_the_rows_of_its_profile(
    before: EnabledRead,
    after: EnabledRead,
    members: Seq<MemberModel>,
    requester: AcctId,
    profile: Seq<char>,
    c: AcctId,
)
    ensures
        spec_pool_switch(before, after) is TurnedOn <==> before != EnabledRead::Value(true) && after
            == EnabledRead::Value(true),
        spec_pool_switch(before, after) is TurnedOff <==> before == EnabledRead::Value(true)
            && after != EnabledRead::Value(true),
        spec_pool_switch(before, after) is Unchanged <==> (before == EnabledRead::Value(true)) == (
        after == EnabledRead::Value(true)),
        spec_pool_switch(before, after) is Unchanged ==> (is_candidate(
            PoolModel { requester, members, enabled: spec_pool_enabled(before) },
            c,
        ) <==> is_candidate(
            PoolModel { requester, members, enabled: spec_pool_enabled(after) },
            c,
        )),
        spec_pool_switch(before, after) is TurnedOff ==> !is_candidate(
            PoolModel { requester, members, enabled: spec_pool_enabled(after) },
            c,
        ),
        spec_pool_switch(before, after) is TurnedOn ==> !is_candidate(
            PoolModel { requester, members, enabled: spec_pool_enabled(before) },
            c,
        ),
        in_profile(members, requester, profile) <==> exists|k: int|
            0 <= k < members.len() && (#[trigger] members[k]).acct == requester
                && members[k].profile == profile,
        forall|enabled: bool|
            listed_once(members) && in_profile(members, requester, profile)
                && #[trigger] is_candidate(PoolModel { requester, members, enabled }, c)
                ==> in_profile(members, c, profile),
        forall|enabled: bool|
            listed_once(members) && !in_profile(members, requester, profile)
                && #[trigger] is_candidate(PoolModel { requester, members, enabled }, c)
                ==> !in_profile(members, c, profile),
{
}

/// The record after a run that one more event extends.
proof fn lemma_record_after_one_more(events: Seq<ActorEvent>, event: ActorEvent)
    ensures
        spec_record_after(events.push(event)) == spec_actor_step(
            spec_record_after(events),
            event,
        ).record,
{
    assert(events.push(event).drop_last() =~= events);
}

/// KS-39. One step of an account's record. A rejected token is noted
/// whether or not the seat is taken, and only a stop clears the note; a seat
/// taken does not. The record reads as `Stopped` without a seat, as
/// `TokenRejected` with a seat and a note, and as `Running` with a seat and
/// no note, so with KS-36 the account is signed in exactly then. The results
/// are checked exactly after a rejected token and after a stop, and no step
/// ends an account's being signed in or unlocked without that check. The
/// waiting rows are asked of the account exactly after its seat is taken,
/// and no step makes an account signed in without that. KS-40: the
/// account's own rows are forgotten exactly at a stop.
pub proof fn lemma_ks39_one_step_of_an_actors_record(record: ActorRecord, event: ActorEvent)
    ensures
        ({
            let step = spec_actor_step(record, event);
            let before = spec_availability(record.spec_state());
            let after = spec_availability(step.record.spec_state());
            &&& step.record.spec_token_rejected() <==> !(event is Stopped) && (
            record.spec_token_rejected() || event is TokenRejected)
            &&& step.record.spec_seated() <==> !(event is Stopped) && (record.spec_seated()
                || event is SeatTaken)
            &&& record.spec_state() is Stopped <==> !record.spec_seated()
            &&& record.spec_state() is TokenRejected <==> record.spec_seated()
                && record.spec_token_rejected()
            &&& record.spec_state() is Running <==> record.spec_seated()
                && !record.spec_token_rejected()
            &&& before.signed_in <==> record.spec_seated() && !record.spec_token_rejected()
            &&& before.unlocked <==> record.spec_seated()
            &&& step.forget_own_rows <==> event is Stopped
            &&& step.recheck_results <==> event is TokenRejected || event is Stopped
            &&& step.ask_waiting <==> event is SeatTaken
            &&& before.signed_in && !after.signed_in ==> step.recheck_results
            &&& before.unlocked && !after.unlocked ==> step.recheck_results
            &&& !before.signed_in && after.signed_in ==> step.ask_waiting
            &&& event is Stopped ==> step.record == spec_no_actor()
            &&& !spec_no_actor().spec_seated() && !spec_no_actor().spec_token_rejected()
        }),
{
}

/// KS-39. A run of events, from an account no actor runs for: a rejected
/// token is noted exactly when one arrived since the last stop, before or
/// after the seat was taken, and the seat is taken exactly when one was
/// taken since the last stop. So the record reads as `Running` exactly when
/// a seat was taken and no token was rejected since the last stop, and a
/// rejection is forgotten by a stop alone.
pub proof fn lemma_ks39_a_rejection_is_forgotten_only_by_a_stop(events: Seq<ActorEvent>)
    ensures
        spec_record_after(Seq::<ActorEvent>::empty()) == spec_no_actor(),
        forall|event: ActorEvent| #[trigger]
            spec_record_after(events.push(event)) == spec_actor_step(
                spec_record_after(events),
                event,
            ).record,
        forall|i: int| #[trigger]
            since_last_stop(events, i) <==> 0 <= i < events.len() && forall|j: int|
                i <= j < events.len() ==> !(#[trigger] events[j] is Stopped),
        spec_record_after(events).spec_token_rejected() <==> exists|i: int| #[trigger]
            since_last_stop(events, i) && events[i] is TokenRejected,
        spec_record_after(events).spec_seated() <==> exists|i: int| #[trigger]
            since_last_stop(events, i) && events[i] is SeatTaken,
        spec_record_after(events).spec_state() is Running <==> (exists|i: int| #[trigger]
            since_last_stop(events, i) && events[i] is SeatTaken) && !(exists|i: int| #[trigger]
            since_last_stop(events, i) && events[i] is TokenRejected),
    decreases events.len(),
{
    assert forall|event: ActorEvent| #[trigger]
        spec_record_after(events.push(event)) == spec_actor_step(
            spec_record_after(events),
            event,
        ).record by {
        lemma_record_after_one_more(events, event);
    }
    if events.len() > 0 {
        let rest = events.drop_last();
        let last = events.last();
        let n = events.len() as int;
        lemma_ks39_a_rejection_is_forgotten_only_by_a_stop(rest);
        // An event of the shorter run came since its last stop exactly when
        // it did in the longer one, unless the event added is a stop.
        assert forall|i: int| 0 <= i < n - 1 implies (#[trigger] since_last_stop(events, i) <==> !(
        last is Stopped) && since_last_stop(rest, i)) by {
            if !(last is Stopped) && since_last_stop(rest, i) {
                assert forall|j: int| i <= j < events.len() implies !(
                #[trigger] events[j] is Stopped) by {
                    if j < n - 1 {
                        assert(!(rest[j] is Stopped));
                    }
                }
            }
        }
        assert(since_last_stop(events, n - 1) <==> !(last is Stopped));
        if exists|i: int| #[trigger] since_last_stop(rest, i) && rest[i] is TokenRejected {
            let i = choose|i: int| #[trigger] since_last_stop(rest, i) && rest[i] is TokenRejected;
            assert(!(last is Stopped) ==> since_last_stop(events, i) && events[i] is TokenRejected);
        }
        if exists|i: int| #[trigger] since_last_stop(rest, i) && rest[i] is SeatTaken {
            let i = choose|i: int| #[trigger] since_last_stop(rest, i) && rest[i] is SeatTaken;
            assert(!(last is Stopped) ==> since_last_stop(events, i) && events[i] is SeatTaken);
        }
    }
}

/// KS-39. With KS-36: in a list that names no account twice, an account
/// whose entry is made from its record is no candidate while a token of it
/// was rejected since its actor last stopped, whether the rejection came
/// before or after the seat was taken; nor is it one while no seat was
/// taken since then.
pub proof fn lemma_ks39_a_rejected_account_is_no_candidate_until_its_actor_stops(
    f: PoolModel,
    j: int,
    events: Seq<ActorEvent>,
)
    requires
        listed_once(f.members),
        0 <= j < f.members.len(),
        f.members[j] == spec_member(
            f.members[j].acct,
            f.members[j].profile,
            f.members[j].order,
            spec_record_after(events).spec_state(),
        ),
    ensures
        (exists|i: int| #[trigger] since_last_stop(events, i) && events[i] is TokenRejected)
            ==> !is_candidate(f, f.members[j].acct),
        !(exists|i: int| #[trigger] since_last_stop(events, i) && events[i] is SeatTaken)
            ==> !is_candidate(f, f.members[j].acct),
{
    lemma_ks39_a_rejection_is_forgotten_only_by_a_stop(events);
}

/// KS-40. A stopped requester: an answer names the rows that stay exactly
/// when it holds the place of every row of another requester and of no row
/// of the stopped account, each once and in the rows' order. So every row
/// of the stopped account goes, no row of another account goes or moves,
/// and the rows that stay are a function of the rows: two answers are one
/// list.
pub proof fn lemma_ks40_a_stop_forgets_the_stopped_accounts_rows_alone(
    stopped: AcctId,
    requesters: Seq<AcctId>,
    kept: Seq<usize>,
    other: Seq<usize>,
)
    requires
        kept_at_stop(stopped, requesters, kept),
    ensures
        forall|i: usize|
            #![trigger kept.contains(i)]
            kept.contains(i) <==> i < requesters.len() && requesters[i as int] != stopped,
        forall|a: int, b: int| 0 <= a < b < kept.len() ==> #[trigger] kept[a] < #[trigger] kept[b],
        forall|k: int|
            0 <= k < kept.len() ==> (#[trigger] kept[k]) < requesters.len()
                && requesters[kept[k] as int] != stopped,
        kept_at_stop(stopped, requesters, other) ==> other == kept,
{
    assert forall|k: int| 0 <= k < kept.len() implies (#[trigger] kept[k]) < requesters.len()
        && requesters[kept[k] as int] != stopped by {
        assert(kept.contains(kept[k]));
    }
    if kept_at_stop(stopped, requesters, other) {
        let before = |u: usize, v: usize| u < v;
        lemma_sorted_lists_of_one_set_are_equal(before, other, kept);
    }
}

} // verus!
