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
//! (`kyubi_core::key_pool`, KS-17 to KS-29). This module gathers its facts,
//! calls it and carries out its answer (D15, D18):
//!
//! - [`KeyPool`] holds the profile's accounts as the registry lists them,
//!   whether each one's actor runs, `key_pool.enabled` for each profile and
//!   the rows that wait for a key. It rebuilds the core's facts for every
//!   question, since a permit does not expire.
//! - The requesting account's actor reports each undecryptable row it
//!   shows; its `asker` reads why it failed from the account's event cache,
//!   asks `pool_eligible`, then asks the core's `candidates` one at a time,
//!   each under its own `KeyPoolPermit`.
//! - The decrypting account's actor answers in `decrypt_for`, the one
//!   caller of `Room::decrypt_event` (clippy.toml): it checks that the
//!   permit names it, that it holds the session (`get_encryption_info`,
//!   Q121), and only then decrypts.
//! - `show_pooled` decides whether the requester may show the result; the
//!   row is then marked, and the requester's open timeline re-emits it.
//! - When an account receives room keys, `retry_targets` names the waiting
//!   rows to ask it for again (KS-27).

use std::collections::{HashMap, HashSet};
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
    /// A row of an open timeline could not be decrypted.
    Seen {
        room: OwnedRoomId,
        event: OwnedEventId,
        session: String,
        sender: OwnedUserId,
    },
    /// Ask again for a waiting row: every candidate, or only `only`.
    Retry {
        event: OwnedEventId,
        only: Option<AcctId>,
    },
}

/// How a waiting row stands.
#[derive(Clone)]
enum State {
    /// Nothing decrypted it.
    Waiting,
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

/// A row of a running account's timeline that the pool takes (KS-29).
struct Row {
    requester: AcctId,
    room: OwnedRoomId,
    event: OwnedEventId,
    session: String,
    sender: OwnedUserId,
    raw: Raw<OriginalSyncRoomEncryptedEvent>,
    state: State,
}

/// The routes to a running account's actor.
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
}

#[derive(Default)]
struct Inner {
    members: Vec<Member>,
    enabled: HashMap<String, bool>,
    rows: Vec<Row>,
}

impl Inner {
    fn member(&self, acct: AcctId) -> Option<&Member> {
        self.members.iter().find(|m| m.acct == acct)
    }

    fn running(&self, acct: AcctId) -> Option<&Running> {
        self.member(acct).and_then(|m| m.running.as_ref())
    }

    /// `key_pool.enabled` as the caller resolved it for `profile`; off
    /// until the caller has said, since off is the safe end.
    fn enabled_for(&self, profile: &str) -> bool {
        self.enabled.get(profile).copied().unwrap_or(false)
    }

    /// Every registered account as the core reads it: signed in and
    /// unlocked exactly while its actor runs, since an account that is
    /// paused, locked or signed out runs no client.
    fn core_members(&self) -> Vec<policy::PoolMember> {
        self.members
            .iter()
            .map(|m| policy::PoolMember {
                acct: core_acct(m.acct),
                profile: m.profile.clone(),
                order: m.order,
                signed_in: m.running.is_some(),
                unlocked: m.running.is_some(),
            })
            .collect()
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

    fn row_mut(&mut self, requester: AcctId, event: &EventId) -> Option<&mut Row> {
        self.rows
            .iter_mut()
            .find(|r| r.requester == requester && r.event == event)
    }

    /// Tells the requester's open timeline of `room` that a row changed.
    fn notify(&self, requester: AcctId, room: &RoomId) {
        if let Some(running) = self.running(requester) {
            let _sent = running.changed.send(room.to_owned());
        }
    }

    /// The waiting rows (nothing shows them yet) that `received_by` is to
    /// be asked for again, given the keys it received: the core's
    /// `retry_targets` (KS-27). Each answer names the requester and the
    /// row's event.
    fn retry_targets(
        &self,
        received_by: AcctId,
        keys: &[(OwnedRoomId, String)],
    ) -> Vec<(AcctId, OwnedEventId)> {
        let Some(profile) = self.member(received_by).map(|m| m.profile.clone()) else {
            return Vec::new();
        };
        let Ok(facts) = policy::ProfileFacts::new(self.core_members(), self.enabled_for(&profile))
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
        let mut at = Vec::new();
        let mut pending = Vec::new();
        for (i, row) in self.rows.iter().enumerate() {
            if matches!(row.state, State::Shown { .. }) {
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
        policy::retry_targets(&facts, core_acct(received_by), &keys, &pending)
            .into_iter()
            .filter_map(|k| at.get(k).and_then(|i| self.rows.get(*i)))
            .map(|row| (row.requester, row.event.clone()))
            .collect()
    }

    /// The (room, session) of every row that waits, as if `received_by`
    /// had just received all of them: what a candidate that becomes
    /// available, or whose key stream lagged, is asked again for, through
    /// the same `retry_targets`.
    fn all_waiting_keys(&self) -> Vec<(OwnedRoomId, String)> {
        self.rows
            .iter()
            .filter(|r| !matches!(r.state, State::Shown { .. }))
            .map(|r| (r.room.clone(), r.session.clone()))
            .collect()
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
            });
        }
    }

    /// Sets `key_pool.enabled` as resolved for `profile`. Turning it off
    /// drops every pooled result the core no longer permits, at once;
    /// turning it on asks again for every waiting row.
    pub fn set_enabled(&self, profile: &str, enabled: bool) {
        let changed = {
            let mut inner = self.lock();
            let before = inner.enabled.insert(profile.to_owned(), enabled);
            before != Some(enabled)
        };
        if changed {
            tracing::info!(name: log_events::KEY_POOL_ENABLED, enabled);
            self.recheck();
            self.retry_everyone();
        }
    }

    /// Whether `key_pool.enabled` is on for `profile`, as last set.
    #[must_use]
    pub fn enabled(&self, profile: &str) -> bool {
        self.lock().enabled_for(profile)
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
        {
            let mut inner = self.lock();
            let member = inner.members.iter_mut().find(|m| m.acct == acct)?;
            member.running = Some(Running {
                receive_from,
                decrypt,
                asks: asks.clone(),
                changed: changed.clone(),
            });
        }
        // A candidate that becomes available is asked for every waiting
        // row it is a candidate for.
        self.retry_everyone();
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

    /// For every running account, the waiting rows `retry_targets` names
    /// for it, as if it had received every waiting row's key.
    fn retry_everyone(&self) {
        let inner = self.lock();
        let keys = inner.all_waiting_keys();
        if keys.is_empty() {
            return;
        }
        let running: Vec<AcctId> = inner
            .members
            .iter()
            .filter(|m| m.running.is_some())
            .map(|m| m.acct)
            .collect();
        for acct in running {
            let targets = inner.retry_targets(acct, &keys);
            inner.send_retries(targets, Some(acct));
        }
    }

    /// Drops every pooled result whose decrypter the core would no longer
    /// issue a permit to for its requester and room: the pool was turned
    /// off, or the decrypter stopped. The row waits again and is asked
    /// again.
    fn recheck(&self) {
        let mut inner = self.lock();
        let mut dropped = Vec::new();
        for i in 0..inner.rows.len() {
            let Some(row) = inner.rows.get(i) else { break };
            let by = match &row.state {
                State::Waiting => continue,
                State::Shown { by, .. } | State::Hidden { by } => *by,
            };
            let permitted = inner.facts(row.requester).is_some_and(|facts| {
                kyubi_core::ids::RoomId::parse(row.room.as_str())
                    .is_ok_and(|room| policy::permit(&facts, core_acct(by), room).is_some())
            });
            if !permitted && let Some(row) = inner.rows.get_mut(i) {
                row.state = State::Waiting;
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
        match &row.state {
            State::Waiting => None,
            State::Shown { by, room, content } => Some(PoolMark::Shown {
                by: *by,
                room: *room,
                content: content.clone(),
            }),
            State::Hidden { by } => Some(PoolMark::Hidden { by: *by }),
        }
    }
}

impl Seat {
    /// How a row of this account stands in the pool.
    pub(crate) fn mark(&self, event: &EventId) -> Option<PoolMark> {
        self.pool.mark(self.acct, event)
    }

    /// Whether a row is shown from the pool: the core's `Provenance`.
    pub(crate) fn provenance(&self, event: &EventId) -> policy::Provenance {
        match self.mark(event) {
            Some(PoolMark::Shown { .. }) => policy::Provenance::Pooled,
            Some(PoolMark::Hidden { .. }) | None => policy::Provenance::Own,
        }
    }

    /// The signal an open timeline re-emits its rows on.
    pub(crate) fn changes(&self) -> broadcast::Receiver<OwnedRoomId> {
        self.changed.subscribe()
    }

    /// Where an open timeline reports the rows it could not decrypt.
    pub(crate) fn asks(&self) -> mpsc::UnboundedSender<Ask> {
        self.asks.clone()
    }

    /// The account's actor stopped: it is no longer a candidate, its own
    /// waiting rows go, and the rows it decrypted for others revert and are
    /// asked again.
    pub(crate) fn leave(&self) {
        {
            let mut inner = self.pool.lock();
            if let Some(m) = inner.members.iter_mut().find(|m| m.acct == self.acct) {
                m.running = None;
            }
            inner.rows.retain(|r| r.requester != self.acct);
        }
        self.pool.recheck();
    }
}

/// Runs the requesting side of an account's seat: takes each undecryptable
/// row its open timelines report, asks the core whether the pool takes it,
/// and asks the candidates in the core's order.
pub(crate) async fn asker(seat: Seat, client: Client, mut asks: mpsc::UnboundedReceiver<Ask>) {
    let mut seen: HashSet<OwnedEventId> = HashSet::new();
    while let Some(ask) = asks.recv().await {
        match ask {
            Ask::Seen {
                room,
                event,
                session,
                sender,
            } => {
                if !seen.insert(event.clone()) {
                    continue;
                }
                let Some((reason, raw)) = utd_of(&client, &room, &event).await else {
                    continue;
                };
                let eligible = policy::pool_eligible(utd_reason(&reason));
                tracing::info!(name: log_events::KEY_POOL_ROW_SEEN, eligible);
                if !eligible {
                    continue;
                }
                seat.pool.lock().rows.push(Row {
                    requester: seat.acct,
                    room,
                    event: event.clone(),
                    session,
                    sender,
                    raw,
                    state: State::Waiting,
                });
                ask_row(&seat, &event, None).await;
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

/// Asks the candidates for one waiting row, one at a time in the core's
/// order, or only `only`; each under a permit issued from facts rebuilt for
/// that ask. The first result the core lets the requester show is the
/// answer.
async fn ask_row(seat: &Seat, event: &EventId, only: Option<AcctId>) {
    let candidates: Vec<AcctId> = {
        let inner = seat.pool.lock();
        let Some(facts) = inner.facts(seat.acct) else {
            return;
        };
        policy::candidates(&facts)
            .into_iter()
            .filter_map(|c| inner.acct_of(c))
            .filter(|c| only.is_none_or(|o| o == *c))
            .collect()
    };
    let mut asked = 0usize;
    for candidate in candidates {
        let prepared = {
            let inner = seat.pool.lock();
            prepare(&inner, seat.acct, event, candidate)
        };
        let Some((request, answer)) = prepared else {
            continue;
        };
        asked += 1;
        let Some(to) = seat
            .pool
            .lock()
            .running(candidate)
            .map(|r| r.decrypt.clone())
        else {
            continue;
        };
        if to.send(request).is_err() {
            continue;
        }
        let Ok(answer) = answer.await else {
            continue;
        };
        tracing::info!(name: log_events::KEY_POOL_ANSWERED, answer = answer.name());
        if let Answer::Decrypted {
            content,
            reported,
            room,
        } = answer
            && settle(seat, event, candidate, content, reported, room)
        {
            return;
        }
    }
    tracing::info!(name: log_events::KEY_POOL_UNANSWERED, asked);
}

/// The request to `candidate` for the requester's row of `event`, under a
/// permit the core issues from facts rebuilt now; `None` when the row no
/// longer waits or the core issues none.
fn prepare(
    inner: &Inner,
    requester: AcctId,
    event: &EventId,
    candidate: AcctId,
) -> Option<(Request, oneshot::Receiver<Answer>)> {
    let row = inner
        .rows
        .iter()
        .find(|r| r.requester == requester && r.event == event)?;
    if matches!(row.state, State::Shown { .. }) {
        return None;
    }
    let facts = inner.facts(requester)?;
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

/// Records a decryption: shown when the core's `show_pooled` lets the
/// requester show it, given the `receive_from` both clients were built
/// with, hidden otherwise. Answers whether it is shown.
fn settle(
    seat: &Seat,
    event: &EventId,
    by: AcctId,
    content: PooledContent,
    level: policy::Reported,
    room: RoomKey,
) -> bool {
    let mut inner = seat.pool.lock();
    let (Some(mine), Some(theirs)) = (
        inner.running(seat.acct).map(|r| r.receive_from),
        inner.running(by).map(|r| r.receive_from),
    ) else {
        return false;
    };
    let shown = policy::show_pooled(core_receive_from(mine), core_receive_from(theirs), level);
    let Some(row) = inner.row_mut(seat.acct, event) else {
        return false;
    };
    row.state = if shown {
        State::Shown { by, room, content }
    } else {
        State::Hidden { by }
    };
    let room = row.room.clone();
    inner.notify(seat.acct, &room);
    tracing::info!(name: log_events::KEY_POOL_SETTLED, shown);
    shown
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
/// every waiting row is treated as if its key had arrived.
pub(crate) async fn watch_keys(seat: Seat, client: Client) {
    let Some(stream) = client.encryption().room_keys_received_stream().await else {
        return;
    };
    let mut stream = std::pin::pin!(stream);
    while let Some(batch) = stream.next().await {
        let inner = seat.pool.lock();
        let keys: Vec<(OwnedRoomId, String)> = match batch {
            Ok(infos) => infos
                .into_iter()
                .map(|info| (info.room_id, info.session_id))
                .collect(),
            Err(_lagged) => inner.all_waiting_keys(),
        };
        let targets = inner.retry_targets(seat.acct, &keys);
        tracing::info!(name: log_events::KEY_POOL_KEYS_RECEIVED, keys = keys.len(), retried = targets.len());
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
