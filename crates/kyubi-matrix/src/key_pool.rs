// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The local key pool (D46;
//! [accounts-and-crypto.md](../../docs/accounts-and-crypto.md#the-local-key-pool)):
//! an event one account cannot decrypt is decrypted, on this machine, by
//! another signed-in account of the same profile, inside that account's own
//! client, and shown in the first account's timeline with the shared-key
//! badge. No key leaves an account's store: nothing here exports, imports or
//! sends a key, and nothing pooled is written anywhere.
//!
//! Every decision is the verified key-pool policy's
//! (`kyubi_core::key_pool`, KS-17 to KS-40). This module gathers its facts,
//! calls it and carries out its answer (D15, D18):
//!
//! - [`KeyPool`] holds the profile's accounts as the registry lists them,
//!   the core's `ActorRecord` of each one's actor, which `ActorRecord::step`
//!   keeps for every seat taken, rejected token and stop (KS-39), and whose
//!   `state()` builds its `PoolMember` (KS-36); what reading
//!   `key_pool.enabled` gave for each profile (`pool_enabled`, KS-34); and
//!   the rows the pool took. It rebuilds the core's facts for every
//!   question, since a permit does not expire.
//! - The requesting account's actor reports each undecryptable row it
//!   shows, and each row its own client decrypted. Its `asker` takes a row
//!   up at its first sight only (`SeenRows::sight`, KS-30), reads why it
//!   failed from the account's event cache (a row of another algorithm
//!   than Megolm, or one the cache does not hold as undecryptable, is
//!   `UtdReason::Other`), and asks `pool_eligible`. One ask of a row is a
//!   `RowAsk` (KS-37): `RowAsk::begin` fixes the candidates it goes
//!   through, and before each one `RowAsk::next`, given what the row holds
//!   then, names the next or ends the ask. Each account named is asked
//!   under its own `KeyPoolPermit`.
//! - The decrypting account's actor answers in `decrypt_for`, the one
//!   caller of `Room::decrypt_event` (clippy.toml): it checks that the
//!   permit names it, that it holds the session (`get_encryption_info`,
//!   Q121), and only then decrypts.
//! - `show_pooled` decides whether the requester may show the result; the
//!   row is then marked, and the requester's open timeline re-emits it,
//!   standing as `row_standing` says.
//! - When an account receives room keys, `retry_targets` names the waiting
//!   rows to ask it for again (KS-27); when it starts or its key stream
//!   lags, `retry_all` does (KS-31). Every read of `key_pool.enabled` goes
//!   through `pool_switch`, and when the pool turns on, the rows
//!   `turned_on_targets` names are asked again of all their candidates
//!   (KS-38).
//! - Whenever an account stops, its token is rejected or the setting
//!   changes, `keeps_result` says which results stay (KS-32). When an
//!   account stops, the rows `rows_kept_at_stop` names are all that stay
//!   of the rows the pool took (KS-40).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use futures_util::StreamExt as _;
use kyubi_core::key_pool as policy;
use matrix_sdk::Client;
use matrix_sdk::deserialized_responses::{
    TimelineEventKind, UnableToDecryptReason, VerificationLevel, VerificationState,
};
use matrix_sdk::ruma::events::room::encrypted::OriginalSyncRoomEncryptedEvent;
use matrix_sdk::ruma::events::{
    AnySyncMessageLikeEvent, AnySyncTimelineEvent, SyncMessageLikeEvent,
};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{EventId, OwnedEventId, OwnedRoomId, OwnedUserId, RoomId};
use tokio::sync::{broadcast, mpsc, oneshot};
use tracing::Instrument as _;

use crate::account::ReceiveFrom;
use crate::account::rows::{Keys, PoolMark, RoomKey};
use crate::log_events;
use crate::storage::AcctId;

/// The core's name for an account: the number its `acct-id` writes.
fn core_acct(acct: AcctId) -> policy::AcctId {
    policy::AcctId::new(acct.as_u128())
}

/// The core's form of `encryption.receive_from`.
fn core_receive_from(r: ReceiveFrom) -> policy::ReceiveFrom {
    match r {
        ReceiveFrom::CrossSigned => policy::ReceiveFrom::CrossSigned,
        ReceiveFrom::CrossSignedOrLegacy => policy::ReceiveFrom::CrossSignedOrLegacy,
        ReceiveFrom::AnyDevice => policy::ReceiveFrom::AnyDevice,
    }
}

/// The core's reading of why an event could not be decrypted: a missing
/// session, whatever the withheld code, and an unknown message index are
/// the two the pool takes (KS-29).
fn utd_reason(reason: &UnableToDecryptReason) -> policy::UtdReason {
    match reason {
        UnableToDecryptReason::MissingMegolmSession { .. } => policy::UtdReason::MissingSession,
        UnableToDecryptReason::UnknownMegolmMessageIndex => policy::UtdReason::UnknownIndex,
        UnableToDecryptReason::SenderIdentityNotTrusted(_) => policy::UtdReason::SenderNotTrusted,
        _ => policy::UtdReason::Other,
    }
}

/// The core's form of the verification state the decrypting account
/// reports: `Unverified(None(_))`, whatever its link problem, is
/// `NoDeviceInfo`.
fn reported(state: &VerificationState) -> policy::Reported {
    match state {
        VerificationState::Verified => policy::Reported::Verified,
        VerificationState::Unverified(level) => match level {
            VerificationLevel::UnverifiedIdentity => policy::Reported::UnverifiedIdentity,
            VerificationLevel::UnsignedDevice => policy::Reported::UnsignedDevice,
            VerificationLevel::None(_) => policy::Reported::NoDeviceInfo,
            VerificationLevel::VerificationViolation => policy::Reported::VerificationViolation,
            VerificationLevel::MismatchedSender => policy::Reported::MismatchedSender,
        },
    }
}

/// What a pooled decryption shows: a message's text, or that it is
/// another kind of event.
#[derive(Clone, PartialEq, Eq)]
pub enum PooledContent {
    /// An `m.room.message`'s body.
    Message(String),
    /// Any other event.
    Other,
}

impl std::fmt::Debug for PooledContent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Message(_) => f.write_str("Message(..)"),
            Self::Other => f.write_str("Other"),
        }
    }
}

/// What the decrypting account answers.
enum Answer {
    /// It decrypted the event: what it shows, the verification state it
    /// reports for the sender, and the room's key in its own interner.
    Decrypted {
        content: PooledContent,
        reported: policy::Reported,
        room: RoomKey,
    },
    /// It has no room or no session for the event (steps 1 and 2).
    NotHeld,
    /// The SDK could not decrypt it.
    Failed,
    /// The permit names another account.
    Refused,
}

impl Answer {
    fn name(&self) -> &'static str {
        match self {
            Self::Decrypted { .. } => "decrypted",
            Self::NotHeld => "not_held",
            Self::Failed => "failed",
            Self::Refused => "refused",
        }
    }
}

/// One request to a decrypting account's actor: the permit, by value, and
/// the encrypted event as the requesting account's server served it.
pub(crate) struct Request {
    permit: policy::KeyPoolPermit,
    raw: Raw<OriginalSyncRoomEncryptedEvent>,
    session: String,
    sender: OwnedUserId,
    reply: oneshot::Sender<Answer>,
}

/// A note to the requesting account's asker.
pub(crate) enum Ask {
    /// A row of an open timeline could not be decrypted: its Megolm
    /// session, or `None` for an event of another algorithm.
    Seen {
        room: OwnedRoomId,
        event: OwnedEventId,
        session: Option<String>,
        sender: OwnedUserId,
    },
    /// A row of an open timeline is not undecryptable: the account's own
    /// client decrypted it, or never failed to.
    Decrypted { event: OwnedEventId },
    /// Ask again for a waiting row: every candidate, or only `only`.
    Retry {
        event: OwnedEventId,
        only: Option<AcctId>,
    },
}

/// What the pool holds for a row: the core's `PoolResult`, with what the
/// shell keeps beside it.
#[derive(Clone)]
enum Held {
    /// No result.
    Nothing,
    /// `by` decrypted it and the requester shows it.
    Shown {
        by: AcctId,
        room: RoomKey,
        content: PooledContent,
    },
    /// `by` decrypted it, but the requester's `encryption.receive_from`
    /// hides it (KS-22).
    Hidden { by: AcctId },
}

impl Held {
    /// The core's form.
    fn result(&self) -> policy::PoolResult {
        match self {
            Self::Nothing => policy::PoolResult::Nothing,
            Self::Shown { .. } => policy::PoolResult::Shown,
            Self::Hidden { .. } => policy::PoolResult::Hidden,
        }
    }

    /// The account that decrypted the row, if one did.
    fn by(&self) -> Option<AcctId> {
        match self {
            Self::Nothing => None,
            Self::Shown { by, .. } | Self::Hidden { by } => Some(*by),
        }
    }
}

/// A row of a running account's timeline that the pool takes (KS-29).
struct Row {
    requester: AcctId,
    room: OwnedRoomId,
    event: OwnedEventId,
    session: String,
    sender: OwnedUserId,
    raw: Raw<OriginalSyncRoomEncryptedEvent>,
    held: Held,
    /// Whether the requester's own client still holds the row as
    /// undecryptable, as its open timeline last reported.
    own_undecryptable: bool,
}

impl Row {
    /// Whether the row waits for a key: the core's `row_pending` (KS-33).
    fn pending(&self) -> bool {
        policy::row_pending(self.own_undecryptable, self.held.result())
    }
}

/// The routes to a running account's actor. They carry requests and
/// notes; what the pool knows of the actor is its [`Member::actor`].
#[derive(Clone)]
struct Running {
    receive_from: ReceiveFrom,
    decrypt: mpsc::UnboundedSender<Request>,
    asks: mpsc::UnboundedSender<Ask>,
    changed: broadcast::Sender<OwnedRoomId>,
}

/// A registered account.
struct Member {
    acct: AcctId,
    profile: String,
    order: u32,
    running: Option<Running>,
    /// What the pool was told of the account's actor, as the core's
    /// `ActorRecord::step` keeps it (KS-39).
    actor: policy::ActorRecord,
}

impl Member {
    /// What the pool knows of the account's actor, in the core's terms:
    /// the record's `state()` (KS-39).
    fn actor_state(&self) -> policy::ActorState {
        self.actor.state()
    }

    /// Feeds `event` to the core's `ActorRecord::step`, keeps the record it
    /// answers, and hands back the step for its orders (KS-39).
    fn step(&mut self, event: policy::ActorEvent) -> policy::ActorStep {
        let step = self.actor.step(event);
        self.actor = step.record;
        step
    }
}

#[derive(Default)]
struct Inner {
    members: Vec<Member>,
    /// What reading `key_pool.enabled` last gave for each profile.
    enabled: HashMap<String, policy::EnabledRead>,
    rows: Vec<Row>,
}

impl Inner {
    fn member(&self, acct: AcctId) -> Option<&Member> {
        self.members.iter().find(|m| m.acct == acct)
    }

    fn running(&self, acct: AcctId) -> Option<&Running> {
        self.member(acct).and_then(|m| m.running.as_ref())
    }

    /// Whether the pool is on for `profile`: the core's `pool_enabled` of
    /// what reading `key_pool.enabled` last gave, `Unresolved` until the
    /// caller has said (KS-34).
    fn enabled_for(&self, profile: &str) -> bool {
        policy::pool_enabled(
            self.enabled
                .get(profile)
                .copied()
                .unwrap_or(policy::EnabledRead::Unresolved),
        )
    }

    /// Every registered account as the core reads it, each entry the
    /// core's `PoolMember::new` of what the pool knows of its actor
    /// (KS-36).
    fn core_members(&self) -> Vec<policy::PoolMember> {
        self.members
            .iter()
            .map(|m| {
                policy::PoolMember::new(
                    core_acct(m.acct),
                    m.profile.clone(),
                    m.order,
                    m.actor_state(),
                )
            })
            .collect()
    }

    /// The facts of every question about `profile`'s accounts at once.
    fn profile_facts(&self, profile: &str) -> Option<policy::ProfileFacts> {
        policy::ProfileFacts::new(self.core_members(), self.enabled_for(profile)).ok()
    }

    /// The facts of one question from `requester`, rebuilt for every ask.
    fn facts(&self, requester: AcctId) -> Option<policy::PoolFacts> {
        let profile = &self.member(requester)?.profile;
        policy::PoolFacts::new(
            core_acct(requester),
            self.core_members(),
            self.enabled_for(profile),
        )
        .ok()
    }

    /// The registered account the core names.
    fn acct_of(&self, acct: policy::AcctId) -> Option<AcctId> {
        self.members
            .iter()
            .map(|m| m.acct)
            .find(|a| core_acct(*a) == acct)
    }

    fn row(&self, requester: AcctId, event: &EventId) -> Option<&Row> {
        self.rows
            .iter()
            .find(|r| r.requester == requester && r.event == event)
    }

    fn row_mut(&mut self, requester: AcctId, event: &EventId) -> Option<&mut Row> {
        self.rows
            .iter_mut()
            .find(|r| r.requester == requester && r.event == event)
    }

    /// Keeps exactly the rows the core's `rows_kept_at_stop` names among
    /// every row the pool took, given the requester of each in order
    /// (KS-40).
    fn forget_rows_of(&mut self, stopped: AcctId) {
        let requesters: Vec<policy::AcctId> =
            self.rows.iter().map(|r| core_acct(r.requester)).collect();
        let mut kept = policy::rows_kept_at_stop(core_acct(stopped), &requesters)
            .into_iter()
            .peekable();
        let mut at = 0usize;
        self.rows.retain(|_| {
            let keep = kept.next_if_eq(&at).is_some();
            at += 1;
            keep
        });
    }

    /// Tells the requester's open timeline of `room` that a row changed.
    fn notify(&self, requester: AcctId, room: &RoomId) {
        if let Some(running) = self.running(requester) {
            let _sent = running.changed.send(room.to_owned());
        }
    }

    /// The rows that wait (`row_pending`, KS-33) in the core's form, with
    /// the place of each in `rows`.
    fn pending(&self) -> (Vec<usize>, Vec<policy::PendingRow>) {
        let mut at = Vec::new();
        let mut pending = Vec::new();
        for (i, row) in self.rows.iter().enumerate() {
            if !row.pending() {
                continue;
            }
            // A room the core's parser refuses is never pooled.
            let Ok(room) = kyubi_core::ids::RoomId::parse(row.room.as_str()) else {
                continue;
            };
            at.push(i);
            pending.push(policy::PendingRow {
                requester: core_acct(row.requester),
                room,
                session: row.session.clone(),
            });
        }
        (at, pending)
    }

    /// The rows the core names by their places in `pending`, each as its
    /// requester and its event.
    fn named(&self, at: &[usize], named: Vec<usize>) -> Vec<(AcctId, OwnedEventId)> {
        named
            .into_iter()
            .filter_map(|k| at.get(k).and_then(|i| self.rows.get(*i)))
            .map(|row| (row.requester, row.event.clone()))
            .collect()
    }

    /// The waiting rows that `received_by` is to be asked for again, given
    /// the keys it received: the core's `retry_targets` (KS-27).
    fn retry_targets(
        &self,
        received_by: AcctId,
        keys: &[(OwnedRoomId, String)],
    ) -> Vec<(AcctId, OwnedEventId)> {
        let Some(facts) = self
            .member(received_by)
            .and_then(|m| self.profile_facts(&m.profile))
        else {
            return Vec::new();
        };
        let keys: Vec<policy::ReceivedKey> = keys
            .iter()
            .filter_map(|(room, session)| {
                Some(policy::ReceivedKey {
                    room: kyubi_core::ids::RoomId::parse(room.as_str()).ok()?,
                    session: session.clone(),
                })
            })
            .collect();
        let (at, pending) = self.pending();
        self.named(
            &at,
            policy::retry_targets(&facts, core_acct(received_by), &keys, &pending),
        )
    }

    /// The waiting rows that `candidate` is to be asked for when every
    /// waiting row is: the core's `retry_all` (KS-31).
    fn retry_all(&self, candidate: AcctId) -> Vec<(AcctId, OwnedEventId)> {
        let Some(facts) = self
            .member(candidate)
            .and_then(|m| self.profile_facts(&m.profile))
        else {
            return Vec::new();
        };
        let (at, pending) = self.pending();
        self.named(
            &at,
            policy::retry_all(&facts, core_acct(candidate), &pending),
        )
    }

    /// The waiting rows to ask again of all their candidates when the pool
    /// turns on for `profile`: the core's `turned_on_targets` (KS-38).
    fn turned_on_targets(&self, profile: &str) -> Vec<(AcctId, OwnedEventId)> {
        let Some(facts) = self.profile_facts(profile) else {
            return Vec::new();
        };
        let (at, pending) = self.pending();
        self.named(&at, policy::turned_on_targets(&facts, profile, &pending))
    }

    /// Sends each target to its requester's asker.
    fn send_retries(&self, targets: Vec<(AcctId, OwnedEventId)>, only: Option<AcctId>) {
        for (requester, event) in targets {
            if let Some(running) = self.running(requester) {
                let _sent = running.asks.send(Ask::Retry { event, only });
            }
        }
    }
}

/// The key pool of one process: every registered account, the profiles'
/// `key_pool.enabled`, and the rows that wait for a key. Cheap to clone;
/// all clones are one pool.
#[derive(Clone, Default)]
pub struct KeyPool {
    inner: Arc<Mutex<Inner>>,
}

impl std::fmt::Debug for KeyPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyPool").finish_non_exhaustive()
    }
}

/// An account's place in the pool while its actor runs. Dropping it does
/// nothing; [`Seat::leave`] takes the account out.
#[derive(Clone)]
pub(crate) struct Seat {
    pool: KeyPool,
    acct: AcctId,
    changed: broadcast::Sender<OwnedRoomId>,
    asks: mpsc::UnboundedSender<Ask>,
}

/// What the actor runs for its seat: the asker and the decryption server.
pub(crate) struct SeatTasks {
    pub(crate) asks: mpsc::UnboundedReceiver<Ask>,
    pub(crate) requests: mpsc::UnboundedReceiver<Request>,
}

impl KeyPool {
    /// An empty pool, with `key_pool.enabled` off for every profile until
    /// [`KeyPool::set_enabled`] says otherwise.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // A panic elsewhere cannot leave the pool's plain data half
        // changed in a way that matters more than losing the pool.
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Registers an account of the registry: its profile (D37) and its
    /// `order`. It is not a candidate until its actor runs. Registering it
    /// again updates both.
    pub fn register(&self, acct: AcctId, profile: &str, order: u32) {
        let mut inner = self.lock();
        if let Some(m) = inner.members.iter_mut().find(|m| m.acct == acct) {
            profile.clone_into(&mut m.profile);
            m.order = order;
        } else {
            inner.members.push(Member {
                acct,
                profile: profile.to_owned(),
                order,
                running: None,
                actor: policy::ActorRecord::no_actor(),
            });
        }
    }

    /// Forgets an account whose registry entry was deleted: it is no longer
    /// one of the facts the core reads, and the rows it asked about are
    /// dropped. An account whose actor still holds its seat is kept, since
    /// its stop tells the pool first (KS-40); removal stops the actor
    /// before it deletes the entry.
    pub fn forget(&self, acct: AcctId) {
        let mut inner = self.lock();
        inner
            .members
            .retain(|m| m.acct != acct || m.running.is_some());
        if inner.member(acct).is_none() {
            inner.rows.retain(|r| r.requester != acct);
        }
    }

    /// Records what reading `key_pool.enabled` for `profile` gave, and does
    /// what the core's `pool_switch` of the last read and this one says
    /// (KS-38): when the pool turns off, every result the core no longer
    /// keeps is dropped at once; when it turns on, the same check runs,
    /// then the waiting rows `turned_on_targets` names are asked again of
    /// all their candidates.
    pub fn set_enabled(&self, profile: &str, read: policy::EnabledRead) {
        let switch = {
            let mut inner = self.lock();
            let before = inner
                .enabled
                .get(profile)
                .copied()
                .unwrap_or(policy::EnabledRead::Unresolved);
            inner.enabled.insert(profile.to_owned(), read);
            policy::pool_switch(before, read)
        };
        match switch {
            policy::PoolSwitch::Unchanged => {}
            policy::PoolSwitch::TurnedOff => {
                tracing::info!(name: log_events::KEY_POOL_ENABLED, enabled = false);
                self.recheck();
            }
            policy::PoolSwitch::TurnedOn => {
                tracing::info!(name: log_events::KEY_POOL_ENABLED, enabled = true);
                self.recheck();
                let inner = self.lock();
                let targets = inner.turned_on_targets(profile);
                inner.send_retries(targets, None);
            }
        }
    }

    /// Whether the pool is on for `profile`, from what was last read.
    #[must_use]
    pub fn enabled(&self, profile: &str) -> bool {
        self.lock().enabled_for(profile)
    }

    /// The `encryption.receive_from` `acct`'s client was built with, while
    /// its actor holds a seat in the pool; `None` before it takes one and
    /// after it leaves.
    #[must_use]
    pub fn receive_from(&self, acct: AcctId) -> Option<ReceiveFrom> {
        self.lock()
            .running(acct)
            .map(|running| running.receive_from)
    }

    /// The server rejected the access token of `acct`'s actor, whether or
    /// not it has taken its seat yet: the core's record notes it, and the
    /// pool does what its step says (KS-39).
    pub(crate) fn token_rejected(&self, acct: AcctId) {
        let step = {
            let mut inner = self.lock();
            inner
                .members
                .iter_mut()
                .find(|m| m.acct == acct)
                .map(|m| m.step(policy::ActorEvent::TokenRejected))
        };
        if let Some(step) = step {
            self.carry_out(acct, step);
        }
    }

    /// Carries out the orders of a step of `acct`'s record, in the order of
    /// their fields (KS-39, KS-40): its own rows are forgotten, keeping
    /// those `rows_kept_at_stop` names; every result is checked with
    /// `keeps_result`; and it is asked for the waiting rows `retry_all`
    /// names for it.
    fn carry_out(&self, acct: AcctId, step: policy::ActorStep) {
        if step.forget_own_rows {
            self.lock().forget_rows_of(acct);
        }
        if step.recheck_results {
            self.recheck();
        }
        if step.ask_waiting {
            let inner = self.lock();
            let targets = inner.retry_all(acct);
            inner.send_retries(targets, Some(acct));
        }
    }

    /// Takes a running account's actor into the pool, with the
    /// `encryption.receive_from` its client was built with.
    pub(crate) fn attach(
        &self,
        acct: AcctId,
        receive_from: ReceiveFrom,
    ) -> Option<(Seat, SeatTasks)> {
        let (decrypt, requests) = mpsc::unbounded_channel();
        let (asks, asks_rx) = mpsc::unbounded_channel();
        let (changed, _) = broadcast::channel(256);
        let step = {
            let mut inner = self.lock();
            let member = inner.members.iter_mut().find(|m| m.acct == acct)?;
            member.running = Some(Running {
                receive_from,
                decrypt,
                asks: asks.clone(),
                changed: changed.clone(),
            });
            member.step(policy::ActorEvent::SeatTaken)
        };
        self.carry_out(acct, step);
        Some((
            Seat {
                pool: self.clone(),
                acct,
                changed,
                asks,
            },
            SeatTasks {
                asks: asks_rx,
                requests,
            },
        ))
    }

    /// Drops every result, shown or hidden, that the core's `keeps_result`
    /// does not keep (KS-32): the pool was turned off, or the decrypter
    /// stopped or lost its token. The plaintext goes, and the row is asked
    /// again of every candidate.
    fn recheck(&self) {
        let mut inner = self.lock();
        let mut dropped = Vec::new();
        for i in 0..inner.rows.len() {
            let Some(row) = inner.rows.get(i) else { break };
            let Some(by) = row.held.by() else { continue };
            let keep = inner
                .facts(row.requester)
                .is_some_and(|facts| policy::keeps_result(&facts, core_acct(by)));
            if !keep && let Some(row) = inner.rows.get_mut(i) {
                row.held = Held::Nothing;
                dropped.push((row.requester, row.room.clone(), row.event.clone()));
            }
        }
        for (requester, room, event) in dropped {
            inner.notify(requester, &room);
            if let Some(running) = inner.running(requester) {
                let _sent = running.asks.send(Ask::Retry { event, only: None });
            }
        }
    }

    /// How the requester's row of `event` stands, for its timeline.
    fn mark(&self, requester: AcctId, event: &EventId) -> Option<PoolMark> {
        let inner = self.lock();
        let row = inner
            .rows
            .iter()
            .find(|r| r.requester == requester && r.event == event)?;
        match &row.held {
            Held::Nothing => None,
            Held::Shown { by, room, content } => Some(PoolMark::Shown {
                by: *by,
                room: *room,
                content: content.clone(),
            }),
            Held::Hidden { by } => Some(PoolMark::Hidden { by: *by }),
        }
    }
}

impl Seat {
    /// What the pool holds for a row of this account.
    pub(crate) fn mark(&self, event: &EventId) -> Option<PoolMark> {
        self.pool.mark(self.acct, event)
    }

    /// Whose keys decrypted what a row of this account shows: the core's
    /// `row_provenance` (KS-33), given whether the account's own client
    /// holds the row as undecryptable now.
    pub(crate) fn provenance(
        &self,
        event: &EventId,
        own_undecryptable: bool,
    ) -> policy::Provenance {
        let result = self
            .mark(event)
            .map_or(policy::PoolResult::Nothing, |m| m.result());
        policy::row_provenance(own_undecryptable, result)
    }

    /// The signal an open timeline re-emits its rows on.
    pub(crate) fn changes(&self) -> broadcast::Receiver<OwnedRoomId> {
        self.changed.subscribe()
    }

    /// Where an open timeline reports the rows it could not decrypt.
    pub(crate) fn asks(&self) -> mpsc::UnboundedSender<Ask> {
        self.asks.clone()
    }

    /// The account's actor stopped: the pool feeds the core's record a
    /// stop and does what its step says (KS-39, KS-40). The account is no
    /// longer a candidate, its own rows go, and the rows it decrypted for
    /// others revert and are asked again. The actor calls it once nothing
    /// of its own can report to the pool any more.
    pub(crate) fn leave(&self) {
        let step = {
            let mut inner = self.pool.lock();
            inner
                .members
                .iter_mut()
                .find(|m| m.acct == self.acct)
                .map(|m| {
                    m.running = None;
                    m.step(policy::ActorEvent::Stopped)
                })
        };
        if let Some(step) = step {
            self.pool.carry_out(self.acct, step);
        }
    }
}

/// Runs the requesting side of an account's seat: takes up each
/// undecryptable row its open timelines report at its first sight
/// (KS-30), asks the core whether the pool takes it (KS-29), and asks the
/// candidates as the core's `RowAsk` says (KS-37). A row the account's own
/// client decrypts stops waiting.
pub(crate) async fn asker(seat: Seat, client: Client, mut asks: mpsc::UnboundedReceiver<Ask>) {
    let mut seen = policy::SeenRows::empty();
    while let Some(ask) = asks.recv().await {
        match ask {
            Ask::Seen {
                room,
                event,
                session,
                sender,
            } => {
                if !seen.sight(event.as_str()) {
                    continue;
                }
                // An event of another algorithm names no Megolm session,
                // and one the event cache does not hold as undecryptable
                // has no reason the pool reads: both are `Other`.
                let found = match &session {
                    Some(_) => utd_of(&client, &room, &event).await,
                    None => None,
                };
                let reason = found
                    .as_ref()
                    .map_or(policy::UtdReason::Other, |(reason, _)| utd_reason(reason));
                let eligible = policy::pool_eligible(reason);
                tracing::info!(name: log_events::KEY_POOL_ROW_SEEN, eligible);
                if !eligible {
                    continue;
                }
                let (Some(session), Some((_, raw))) = (session, found) else {
                    continue;
                };
                seat.pool.lock().rows.push(Row {
                    requester: seat.acct,
                    room,
                    event: event.clone(),
                    session,
                    sender,
                    raw,
                    held: Held::Nothing,
                    // The event cache holds it as undecryptable.
                    own_undecryptable: true,
                });
                ask_row(&seat, &event, None).await;
            }
            Ask::Decrypted { event } => {
                if let Some(row) = seat.pool.lock().row_mut(seat.acct, &event) {
                    row.own_undecryptable = false;
                }
            }
            Ask::Retry { event, only } => ask_row(&seat, &event, only).await,
        }
    }
}

/// Why the account's event cache holds `event` as undecryptable, and the
/// encrypted event itself. `None` when the cache does not hold it so, which
/// the pool reads as no reason it takes.
async fn utd_of(
    client: &Client,
    room: &RoomId,
    event: &EventId,
) -> Option<(UnableToDecryptReason, Raw<OriginalSyncRoomEncryptedEvent>)> {
    let cache = client.event_cache()?;
    let (room_cache, _handles) = cache.room(room).await.ok()?;
    let found = room_cache.find_event(event).await.ok()??;
    match found.kind {
        TimelineEventKind::UnableToDecrypt { event, utd_info } => {
            // The timeline type of an undecryptable event is its encrypted
            // form: ruma has no checked cast from the timeline union.
            Some((utd_info.reason, event.cast_unchecked()))
        }
        TimelineEventKind::Decrypted(_) | TimelineEventKind::PlainText { .. } => None,
    }
}

/// Asks for one waiting row, of every candidate or only `only`, as the
/// core's `RowAsk` says (KS-37): it begins from facts built now, and before
/// each account `RowAsk::next`, given what the row holds then, names the
/// account or ends the ask. Each account named is asked under a permit
/// issued from facts rebuilt for it. What an account gave is recorded and
/// the next step taken under one lock, so a result dropped in between
/// (KS-32) is read by that step.
async fn ask_row(seat: &Seat, event: &EventId, only: Option<AcctId>) {
    let mut ask = {
        let inner = seat.pool.lock();
        let Some(facts) = inner.facts(seat.acct) else {
            return;
        };
        policy::RowAsk::begin(&facts, only.map(core_acct))
    };
    let mut answered: Option<(AcctId, Answer)> = None;
    let mut asked = 0usize;
    loop {
        let (candidate, to, request, answer) = {
            let mut inner = seat.pool.lock();
            if let Some((by, answer)) = answered.take() {
                settle(&mut inner, seat.acct, event, by, answer);
            }
            let Some(row) = inner.row(seat.acct, event) else {
                return;
            };
            match ask.next(row.own_undecryptable, row.held.result()) {
                policy::AskStep::Ended(end) => {
                    if end == policy::AskEnd::Exhausted {
                        tracing::info!(name: log_events::KEY_POOL_UNANSWERED, asked);
                    }
                    return;
                }
                policy::AskStep::Ask { candidate, rest } => {
                    ask = rest;
                    let Some(candidate) = inner.acct_of(candidate) else {
                        continue;
                    };
                    let Some((request, answer)) = prepare(&inner, row, candidate) else {
                        continue;
                    };
                    let Some(to) = inner.running(candidate).map(|r| r.decrypt.clone()) else {
                        continue;
                    };
                    (candidate, to, request, answer)
                }
            }
        };
        asked += 1;
        if to.send(request).is_err() {
            continue;
        }
        let Ok(answer) = answer.await else {
            continue;
        };
        tracing::info!(name: log_events::KEY_POOL_ANSWERED, answer = answer.name());
        answered = Some((candidate, answer));
    }
}

/// The request to `candidate` for `row`, under a permit the core issues
/// from facts rebuilt now; `None` when the core issues none.
fn prepare(
    inner: &Inner,
    row: &Row,
    candidate: AcctId,
) -> Option<(Request, oneshot::Receiver<Answer>)> {
    let facts = inner.facts(row.requester)?;
    // A room the core's parser refuses is not pooled.
    let room = kyubi_core::ids::RoomId::parse(row.room.as_str()).ok()?;
    let permit = policy::permit(&facts, core_acct(candidate), room)?;
    let (reply, answer) = oneshot::channel();
    Some((
        Request {
            permit,
            raw: row.raw.clone(),
            session: row.session.clone(),
            sender: row.sender.clone(),
            reply,
        },
        answer,
    ))
}

/// Records what `by` answered for the requester's row of `event`: a
/// decryption is shown when the core's `show_pooled` lets the requester
/// show it, given the `receive_from` both clients were built with, and
/// hidden otherwise. Any other answer, and a decryption by an account or
/// for a requester that no longer runs, records nothing.
fn settle(inner: &mut Inner, requester: AcctId, event: &EventId, by: AcctId, answer: Answer) {
    let Answer::Decrypted {
        content,
        reported,
        room,
    } = answer
    else {
        return;
    };
    let (Some(mine), Some(theirs)) = (
        inner.running(requester).map(|r| r.receive_from),
        inner.running(by).map(|r| r.receive_from),
    ) else {
        return;
    };
    let shown = policy::show_pooled(core_receive_from(mine), core_receive_from(theirs), reported);
    let Some(row) = inner.row_mut(requester, event) else {
        return;
    };
    row.held = if shown {
        Held::Shown { by, room, content }
    } else {
        Held::Hidden { by }
    };
    let room = row.room.clone();
    inner.notify(requester, &room);
    tracing::info!(name: log_events::KEY_POOL_SETTLED, shown);
}

/// Serves the decrypting side of an account's seat: every request another
/// account of the profile sends it.
pub(crate) async fn server(
    acct: AcctId,
    client: Client,
    keys: Keys,
    mut requests: mpsc::UnboundedReceiver<Request>,
) {
    while let Some(request) = requests.recv().await {
        let Request {
            permit,
            raw,
            session,
            sender,
            reply,
        } = request;
        let answer = decrypt_for(acct, &client, &keys, permit, &raw, &session, &sender).await;
        let _answered = reply.send(answer);
    }
}

/// Decrypts one event for another account of the profile, in this
/// account's own client, under the permit the core issued: the permit must
/// name this account, the account must have the room, and it must hold the
/// session (`get_encryption_info`, accounts-and-crypto.md, Q121) before
/// `decrypt_event` runs, so a missing session queues no key request. The
/// push context is `None`: the result carries no push actions. Nothing is
/// written to either account's stores.
#[expect(
    clippy::disallowed_methods,
    reason = "the one sanctioned caller of Room::decrypt_event, under a KeyPoolPermit (D46)"
)]
async fn decrypt_for(
    acct: AcctId,
    client: &Client,
    keys: &Keys,
    permit: policy::KeyPoolPermit,
    raw: &Raw<OriginalSyncRoomEncryptedEvent>,
    session: &str,
    sender: &OwnedUserId,
) -> Answer {
    if permit.decrypter() != core_acct(acct) {
        return Answer::Refused;
    }
    let Ok(room_id) = RoomId::parse(permit.room().as_str()) else {
        return Answer::NotHeld;
    };
    let Some(room) = client.get_room(&room_id) else {
        return Answer::NotHeld;
    };
    if room.get_encryption_info(session, sender).await.is_none() {
        return Answer::NotHeld;
    }
    let Ok(decrypted) = room.decrypt_event(raw, None).await else {
        return Answer::Failed;
    };
    let TimelineEventKind::Decrypted(event) = &decrypted.kind else {
        return Answer::Failed;
    };
    let content = match decrypted.raw().deserialize() {
        Ok(AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomMessage(
            SyncMessageLikeEvent::Original(message),
        ))) => PooledContent::Message(message.content.body().to_owned()),
        _ => PooledContent::Other,
    };
    Answer::Decrypted {
        content,
        reported: reported(&event.encryption_info.verification_state),
        room: keys.room(&room_id),
    }
}

/// Follows the account's room-key stream: for each batch, the core's
/// `retry_targets` names the waiting rows of the profile's other accounts
/// to ask this account for again (KS-27). A lagged stream lost batches, so
/// the rows are those the core's `retry_all` names for this account
/// (KS-31).
pub(crate) async fn watch_keys(seat: Seat, client: Client) {
    let Some(stream) = client.encryption().room_keys_received_stream().await else {
        return;
    };
    let mut stream = std::pin::pin!(stream);
    while let Some(batch) = stream.next().await {
        let inner = seat.pool.lock();
        let (keys, targets) = match batch {
            Ok(infos) => {
                let keys: Vec<(OwnedRoomId, String)> = infos
                    .into_iter()
                    .map(|info| (info.room_id, info.session_id))
                    .collect();
                (keys.len(), inner.retry_targets(seat.acct, &keys))
            }
            Err(_lagged) => (0, inner.retry_all(seat.acct)),
        };
        tracing::info!(name: log_events::KEY_POOL_KEYS_RECEIVED, keys, retried = targets.len());
        inner.send_retries(targets, Some(seat.acct));
    }
}

/// Spawns the seat's three tasks in the current span.
pub(crate) fn spawn(
    seat: &Seat,
    tasks: SeatTasks,
    acct: AcctId,
    client: &Client,
    keys: &Keys,
) -> Vec<tokio::task::JoinHandle<()>> {
    vec![
        tokio::spawn(asker(seat.clone(), client.clone(), tasks.asks).in_current_span()),
        tokio::spawn(server(acct, client.clone(), keys.clone(), tasks.requests).in_current_span()),
        tokio::spawn(watch_keys(seat.clone(), client.clone()).in_current_span()),
    ]
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::serde::Raw;
    use matrix_sdk::ruma::{OwnedEventId, owned_event_id, owned_room_id, owned_user_id};
    use tokio::sync::mpsc::error::TryRecvError;

    use super::{AcctId, Ask, Held, KeyPool, PooledContent, ReceiveFrom, Row, SeatTasks, policy};
    use crate::account::rows::RoomKey;

    /// A synthetic account.
    fn acct(n: u8) -> AcctId {
        AcctId::parse(&format!("acct-00000000-0000-4000-8000-0000000000{n:02x}")).unwrap()
    }

    /// A row of `requester`, holding `held`; it waits when it holds nothing.
    fn row(requester: AcctId, event: OwnedEventId, held: Held) -> Row {
        Row {
            requester,
            room: owned_room_id!("!room:example.org"),
            event,
            session: "session".to_owned(),
            sender: owned_user_id!("@sender:example.org"),
            raw: Raw::from_json_string("{}".to_owned()).unwrap(),
            held,
            own_undecryptable: true,
        }
    }

    fn state(pool: &KeyPool, acct: AcctId) -> policy::ActorState {
        pool.lock().member(acct).unwrap().actor_state()
    }

    type Retries = Vec<(OwnedEventId, Option<AcctId>)>;

    /// The events of the retries waiting on a seat's asker, with whom
    /// each is narrowed to.
    fn retries(tasks: &mut SeatTasks) -> Retries {
        let mut out = Vec::new();
        loop {
            match tasks.asks.try_recv() {
                Ok(Ask::Retry { event, only }) => out.push((event, only)),
                Ok(_) => {}
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => return out,
            }
        }
    }

    #[test]
    fn a_rejection_before_the_seat_is_kept_until_the_actor_stops() {
        let pool = KeyPool::new();
        let (a, b) = (acct(1), acct(2));
        pool.register(a, "p", 0);
        pool.register(b, "p", 1);
        pool.set_enabled("p", policy::EnabledRead::Value(true));
        let (_seat_b, _tasks_b) = pool.attach(b, ReceiveFrom::CrossSignedOrLegacy).unwrap();

        // The session task reports a rejection before the seat is taken.
        pool.token_rejected(a);
        assert!(matches!(state(&pool, a), policy::ActorState::Stopped));
        let (seat_a, _tasks_a) = pool.attach(a, ReceiveFrom::CrossSignedOrLegacy).unwrap();
        assert!(matches!(state(&pool, a), policy::ActorState::TokenRejected));
        let facts = pool.lock().facts(b).unwrap();
        assert_eq!(policy::candidates(&facts).len(), 0);

        // Only a stop clears it.
        seat_a.leave();
        assert!(matches!(state(&pool, a), policy::ActorState::Stopped));
        let (_seat_a, _tasks_a) = pool.attach(a, ReceiveFrom::CrossSignedOrLegacy).unwrap();
        assert!(matches!(state(&pool, a), policy::ActorState::Running));
        let facts = pool.lock().facts(b).unwrap();
        assert_eq!(policy::candidates(&facts).len(), 1);
    }

    #[test]
    fn a_stopped_requester_loses_exactly_its_own_rows() {
        let pool = KeyPool::new();
        let (a, b) = (acct(1), acct(2));
        pool.register(a, "p", 0);
        pool.register(b, "p", 1);
        pool.set_enabled("p", policy::EnabledRead::Value(true));
        let (seat_a, _tasks_a) = pool.attach(a, ReceiveFrom::CrossSignedOrLegacy).unwrap();
        let (_seat_b, mut tasks_b) = pool.attach(b, ReceiveFrom::CrossSignedOrLegacy).unwrap();
        {
            let mut inner = pool.lock();
            inner
                .rows
                .push(row(a, owned_event_id!("$a1"), Held::Nothing));
            inner
                .rows
                .push(row(b, owned_event_id!("$b1"), Held::Hidden { by: a }));
            inner
                .rows
                .push(row(a, owned_event_id!("$a2"), Held::Hidden { by: b }));
            inner
                .rows
                .push(row(b, owned_event_id!("$b2"), Held::Nothing));
        }
        assert_eq!(retries(&mut tasks_b), Retries::new());

        seat_a.leave();
        let inner = pool.lock();
        let events: Vec<&str> = inner.rows.iter().map(|r| r.event.as_str()).collect();
        assert_eq!(events, ["$b1", "$b2"]);
        // What the stopped account decrypted for another is dropped, and
        // that row is asked again of every candidate.
        assert!(matches!(inner.rows.first().unwrap().held, Held::Nothing));
        drop(inner);
        assert_eq!(retries(&mut tasks_b), [(owned_event_id!("$b1"), None)]);
    }

    #[test]
    fn a_rejected_token_reverts_what_the_account_decrypted_for_another() {
        let pool = KeyPool::new();
        let (a, b) = (acct(1), acct(2));
        pool.register(a, "p", 0);
        pool.register(b, "p", 1);
        pool.set_enabled("p", policy::EnabledRead::Value(true));
        let (_seat_a, _tasks_a) = pool.attach(a, ReceiveFrom::CrossSignedOrLegacy).unwrap();
        let (_seat_b, mut tasks_b) = pool.attach(b, ReceiveFrom::CrossSignedOrLegacy).unwrap();
        {
            let mut inner = pool.lock();
            inner.rows.push(row(
                b,
                owned_event_id!("$b1"),
                Held::Shown {
                    by: a,
                    room: RoomKey(0),
                    content: PooledContent::Other,
                },
            ));
            inner
                .rows
                .push(row(a, owned_event_id!("$a1"), Held::Nothing));
        }

        pool.token_rejected(a);
        let inner = pool.lock();
        // The account stays a requester: its own row is kept.
        assert_eq!(inner.rows.len(), 2);
        assert!(inner.rows.iter().all(|r| matches!(r.held, Held::Nothing)));
        drop(inner);
        // The row it decrypted is asked again of every candidate.
        assert_eq!(retries(&mut tasks_b), [(owned_event_id!("$b1"), None)]);
    }

    #[test]
    fn turning_the_pool_on_asks_again_for_the_profiles_waiting_rows() {
        let pool = KeyPool::new();
        let (a, b, c) = (acct(1), acct(2), acct(3));
        pool.register(a, "p", 0);
        pool.register(b, "p", 1);
        pool.register(c, "q", 0);
        let (_seat_a, mut tasks_a) = pool.attach(a, ReceiveFrom::CrossSignedOrLegacy).unwrap();
        let (_seat_c, mut tasks_c) = pool.attach(c, ReceiveFrom::CrossSignedOrLegacy).unwrap();
        {
            let mut inner = pool.lock();
            inner
                .rows
                .push(row(a, owned_event_id!("$a1"), Held::Nothing));
            inner
                .rows
                .push(row(c, owned_event_id!("$c1"), Held::Nothing));
        }

        // Off, as it was: nothing is asked.
        pool.set_enabled("p", policy::EnabledRead::Value(false));
        pool.set_enabled("p", policy::EnabledRead::Failed);
        assert_eq!(retries(&mut tasks_a), Retries::new());

        // On: the profile's waiting row, of every candidate.
        pool.set_enabled("p", policy::EnabledRead::Value(true));
        assert_eq!(retries(&mut tasks_a), [(owned_event_id!("$a1"), None)]);
        assert_eq!(retries(&mut tasks_c), Retries::new());

        // A second read of the same value does nothing.
        pool.set_enabled("p", policy::EnabledRead::Value(true));
        assert_eq!(retries(&mut tasks_a), Retries::new());
    }
}
