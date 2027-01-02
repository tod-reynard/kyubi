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
//! (`kyubi_core::key_pool`, KS-17 to KS-45). This module gathers its facts,
//! calls it and carries out its answer (D15, D18):
//!
//! - [`KeyPool`] holds the profile's accounts as the registry lists them,
//!   the core's `ActorRecord` of each one's actor, which `ActorRecord::step`
//!   keeps for every seat taken, rejected token and stop (KS-39), and whose
//!   `state()` builds its `PoolMember` (KS-36); whether each account's
//!   room-key stream is live; what reading `security.key_pool.enabled` gave for each
//!   profile (`pool_enabled`, KS-34); and the rows the pool took, each with
//!   the core's `OwnRecord` of what the account's own client last answered
//!   for it (KS-44). It rebuilds the core's facts for every question, since
//!   a permit does not expire.
//! - Each seat subscribes the account's room-key stream before its asker is
//!   spawned (`take_seat`); the stream is live from a subscription that
//!   gave one until it ends.
//! - The account's own client is read about a row of its own only under an
//!   `OwnReadPermit` that `own_read` issues in the step that starts the
//!   read, and only in `read_own`, which takes the permit by value and is
//!   the second caller of `Room::decrypt_event` (D114, clippy.toml). With
//!   no permit nothing is decrypted again: a sight is given what the client
//!   already holds, and a row taken keeps no known answer (KS-45).
//! - The requesting account's actor reports each row its open timelines
//!   show, an event-focused panel's included (`Seat::report`). Its
//!   `asker` asks `SeenRows::holds`, and for a row not held passes
//!   `SeenRows::sight` the own client's answer (KS-30). A row taken starts
//!   from `OwnRecord::taken()`, is read again after the take and asked of
//!   its candidates only when `OwnRecord::answered` says so. One ask of a
//!   row is a `RowAsk` (KS-37): `RowAsk::begin` fixes the candidates it
//!   goes through, and before each one `RowAsk::next`, given what the row
//!   holds then, names the next or ends the ask. Each account named is
//!   asked under its own `KeyPoolPermit`.
//! - The decrypting account's actor answers in `decrypt_for`, the first
//!   caller of `Room::decrypt_event` (clippy.toml): it checks that the
//!   permit names it, that it holds the session (`get_encryption_info`,
//!   Q121), and only then decrypts.
//! - `show_pooled` decides whether the requester may show the result, and
//!   `keeps_result`, asked before a result is recorded, whether it stays;
//!   the row is then marked, and the requester's open timeline re-emits it,
//!   standing as `row_standing` says.
//! - When an account receives room keys, `reread_targets` names its own
//!   rows whose answer the keys may change (KS-43), which `key_came` makes
//!   not known and the account's own client is read about again, and
//!   `retry_targets` names the waiting rows of others to ask it for again
//!   (KS-27). When its key stream lags, and whenever whether `own_read`
//!   gives the account a permit changes, every own row is named, and on a
//!   lag `retry_all` names the rows to ask it for (KS-31). The reads one
//!   change starts for several accounts go out one account at a time, by
//!   the core's `fan_out_schedule` (D11). Every read of `security.key_pool.enabled`
//!   goes through `pool_switch`, and when the pool turns on, the rows
//!   `turned_on_targets` names are asked again of all their candidates
//!   (KS-38).
//! - Whenever an account stops, its token is rejected or the setting
//!   changes, and whenever a row's record changes, `keeps_result` says
//!   which results stay (KS-32). When an account stops, the rows
//!   `rows_kept_at_stop` names are all that stay of the rows the pool took
//!   (KS-40).
//!
//! The asker also carries out `security.encryption.backup_download =
//! once-and-per-message` (KS-42, D391, D773): at each sight of an
//! undecryptable row of the account's own, `SessionFetch::row_seen` says
//! whether the key of its session is fetched from the account's own backup
//! now, which it is not for an hour after the backup had none; and the
//! user's request for a row's key by hand comes the same way. This is the account's own affair, pool or no pool: no pooled
//! attempt comes here, and what a fetch brings reaches the row through the
//! account's own store, like any other key.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use futures_util::StreamExt as _;
use futures_util::stream::BoxStream;
use kyubi_core::key_pool as policy;
use kyubi_core::timing::{Draw, GapBounds, fan_out_schedule};
use matrix_sdk::Client;
use matrix_sdk::deserialized_responses::{
    TimelineEvent, TimelineEventKind, UnableToDecryptReason, VerificationLevel, VerificationState,
};
use matrix_sdk::encryption::vodozemac::Ed25519PublicKey;
use matrix_sdk::ruma::api::error::ErrorKind;
use matrix_sdk::ruma::events::room::encrypted::OriginalSyncRoomEncryptedEvent;
use matrix_sdk::ruma::events::room::message::Relation;
use matrix_sdk::ruma::events::{
    AnySyncMessageLikeEvent, AnySyncTimelineEvent, SyncMessageLikeEvent,
};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{EventId, OwnedEventId, OwnedRoomId, OwnedUserId, RoomId, UserId};
use matrix_sdk_ui::timeline::{EncryptedMessage, EventTimelineItem, TimelineItem};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::time::Instant;
use tracing::Instrument as _;

use crate::account::history_share::{ImportedKeys, keys_received};
use crate::account::lending::{FileAsk, FileRoute, lender};
use crate::account::notify::html_body;
use crate::account::polls::is_poll_start_type;
use crate::account::rows::{
    self, FallbackText, Keys, PoolEntry, PoolMark, RoomKey, SentAs, Shield,
};
use crate::account::{BackupDownload, ReceiveFrom};
use crate::log_events;
use crate::storage::AcctId;

/// The least gap between two accounts' requests that one action causes, in
/// milliseconds: the own reads one change of the pool starts, and in
/// `kyubi-ui` the requests for older rows and the receipts of "Mark all
/// read". The core's `GapBounds` are in the unit the shell waits in, so its
/// `FAN_OUT_MIN_GAP` of one unit would be one millisecond here; the shell
/// sets the floor. One second, until the owner answers Q378.
pub const FAN_OUT_MIN_GAP_MS: u32 = 1_000;

/// The greatest gap between two such requests, in milliseconds: five
/// seconds, until the owner answers Q378.
pub const FAN_OUT_MAX_GAP_MS: u32 = 5_000;

/// A room ID no account holds, which [`Inner::reads_own`] asks the core's
/// `own_read` about: its answer does not depend on the room (KS-45), so it
/// is a fact of the account. The permit the core issues for it is dropped
/// at once and reads nothing; asking the core about a made-up room stands
/// in for a core function that answers for the account alone, which the
/// draft TODO item "Move the key pool's lag decision, its probe and the
/// no-permit mapping into the core (D15)" asks for.
const PROBE_ROOM: &str = "!kyubi-own-read-probe";

/// The core's name for an account: the number its `acct-id` writes.
fn core_acct(acct: AcctId) -> policy::AcctId {
    policy::AcctId::new(acct.as_u128())
}

/// The core's form of `security.encryption.receive_from`.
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

/// The core's form of what an event the account's own client holds or
/// gave shows: decrypted, or why it could not decrypt it. A plain event,
/// which no decryption of an encrypted one gives, is no answer.
fn own_of_kind(kind: &TimelineEventKind) -> policy::OwnDecryption {
    match kind {
        TimelineEventKind::Decrypted(_) => policy::OwnDecryption::Decrypted,
        TimelineEventKind::UnableToDecrypt { utd_info, .. } => {
            policy::OwnDecryption::Failed(utd_reason(&utd_info.reason))
        }
        TimelineEventKind::PlainText { .. } => policy::OwnDecryption::Unknown,
    }
}

/// A written-out word for an answer of the own client, for the log.
fn answer_name(own: policy::OwnDecryption) -> &'static str {
    match own {
        policy::OwnDecryption::Decrypted => "decrypted",
        policy::OwnDecryption::Failed(policy::UtdReason::MissingSession) => "missing_session",
        policy::OwnDecryption::Failed(policy::UtdReason::UnknownIndex) => "unknown_index",
        policy::OwnDecryption::Failed(policy::UtdReason::SenderNotTrusted) => "not_trusted",
        policy::OwnDecryption::Failed(policy::UtdReason::Other) => "other",
        policy::OwnDecryption::Unknown => "unknown",
    }
}

/// What a row of a timeline item stands on for the core's `row_standing`,
/// `row_pending` and `row_provenance` (KS-33): `Decrypted` for an item the
/// account's own client does not hold as undecryptable, and for one it
/// does, the `OwnRecord::own()` of the row the pool took, or `Unknown` for a
/// row the pool did not take.
pub(crate) fn item_own(
    undecryptable: bool,
    taken: Option<policy::OwnDecryption>,
) -> policy::OwnDecryption {
    if undecryptable {
        taken.unwrap_or(policy::OwnDecryption::Unknown)
    } else {
        policy::OwnDecryption::Decrypted
    }
}

/// Whose keys decrypted what a row shows: the core's `row_provenance`
/// (KS-33), from what the account's seat holds for the event, if it has a
/// seat and the row an event ID, and whether the account's own client holds
/// the item as undecryptable now.
pub(crate) fn provenance_of(
    seat: Option<&Seat>,
    event: Option<&EventId>,
    undecryptable: bool,
) -> policy::Provenance {
    match (seat, event) {
        (Some(seat), Some(event)) => seat.provenance(event, undecryptable),
        // Outside a pool, or a local echo: the pool holds nothing.
        _ => policy::row_provenance(item_own(undecryptable, None), policy::PoolResult::Nothing),
    }
}

/// What a pooled decryption shows.
#[derive(Clone, PartialEq, Eq)]
pub enum PooledContent {
    /// An `m.room.message`.
    Message {
        /// Its body.
        body: String,
        /// Which kind of message it is.
        sent_as: SentAs,
        /// Its HTML formatted body, or a media message's formatted
        /// caption: how the text looks, and what of it is a spoiler.
        html: Option<Arc<str>>,
    },
    /// Another event that has a row of its own, a sticker or a poll's
    /// start: the generic fallback draws it (`kyubi_feature_api::dispatch`).
    Dispatched {
        /// The event's type.
        event_type: String,
        /// What the fallback reads of it.
        text: Arc<FallbackText>,
    },
    /// An event that has no row of its own, such as a poll's answer.
    Other,
}

impl PooledContent {
    /// What `event`, decrypted by another account, shows.
    fn of(event: &Raw<AnySyncTimelineEvent>) -> Self {
        if let Ok(AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomMessage(
            SyncMessageLikeEvent::Original(message),
        ))) = event.deserialize()
        {
            // An edit has a row of its own here. Some clients format its
            // new content alone, which then says what a spoiler hides.
            let html = html_body(&message.content.msgtype).or_else(|| {
                let Some(Relation::Replacement(edit)) = &message.content.relates_to else {
                    return None;
                };
                html_body(&edit.new_content.msgtype)
            });
            return Self::Message {
                body: message.content.body().to_owned(),
                sent_as: SentAs::of(&message.content.msgtype),
                html: html.map(Arc::from),
            };
        }
        match event.get_field::<String>("type") {
            Ok(Some(event_type))
                if event_type == "m.sticker" || is_poll_start_type(&event_type) =>
            {
                Self::Dispatched {
                    event_type,
                    text: Arc::new(FallbackText::from_json(event.json().get())),
                }
            }
            _ => Self::Other,
        }
    }
}

impl std::fmt::Debug for PooledContent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Message { .. } => f.write_str("Message(..)"),
            Self::Dispatched { .. } => f.write_str("Dispatched(..)"),
            Self::Other => f.write_str("Other"),
        }
    }
}

/// What the decrypting account answers.
enum Answer {
    /// It decrypted the event: what it shows, the verification state it
    /// reports for the sender, the shield that state gives (D135), and the
    /// room's key in its own interner.
    Decrypted {
        content: PooledContent,
        reported: policy::Reported,
        shield: Shield,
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
    /// A row of an open timeline could not be decrypted: its room, its
    /// Megolm session (`None` for an event of another algorithm), its
    /// sender, and the encrypted event the timeline item was made from.
    Seen {
        room: OwnedRoomId,
        event: OwnedEventId,
        session: Option<String>,
        sender: OwnedUserId,
        raw: Option<Raw<OriginalSyncRoomEncryptedEvent>>,
    },
    /// The user asked for an undecryptable row's key by hand (D773): the
    /// row, as for `Seen`, the reason its timeline gives, and who waits
    /// for the outcome.
    LookFor {
        room: OwnedRoomId,
        event: OwnedEventId,
        session: Option<String>,
        sender: OwnedUserId,
        reason: policy::UtdReason,
        done: oneshot::Sender<KeyLookup>,
    },
    /// A row of an open timeline is not undecryptable: the account's own
    /// client decrypted it, never failed to, or shows it redacted.
    Decrypted { event: OwnedEventId },
    /// Ask again for a waiting row: every candidate, or only `only`.
    Retry {
        event: OwnedEventId,
        only: Option<AcctId>,
    },
    /// Read the account's own client again about these rows of its own
    /// once `due` has come, the account's turn among several (D11), however
    /// long the note waited to be taken; with `again`, then have the open
    /// timelines report every undecryptable item again, since a permit can
    /// be had again after none (KS-45).
    Read {
        events: Vec<OwnedEventId>,
        due: Instant,
        again: bool,
    },
}

/// What the pool holds for a row: the core's `PoolResult`, with what the
/// shell keeps beside it.
#[derive(Clone)]
enum Held {
    /// No result.
    Nothing,
    /// `by` decrypted it and the requester shows it, with the shield of
    /// `by`'s view of the sender (D135).
    Shown {
        by: AcctId,
        room: RoomKey,
        content: PooledContent,
        shield: Shield,
    },
    /// `by` decrypted it, but the requester's `security.encryption.receive_from`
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

    /// The mark the requester's timeline shows.
    fn mark(&self) -> Option<PoolMark> {
        match self {
            Self::Nothing => None,
            Self::Shown {
                by,
                room,
                content,
                shield,
            } => Some(PoolMark::Shown {
                by: *by,
                room: *room,
                content: content.clone(),
                shield: *shield,
            }),
            Self::Hidden { by } => Some(PoolMark::Hidden { by: *by }),
        }
    }
}

/// A row of a running account's timeline that the pool took (KS-30).
struct Row {
    requester: AcctId,
    room: OwnedRoomId,
    event: OwnedEventId,
    session: String,
    sender: OwnedUserId,
    raw: Raw<OriginalSyncRoomEncryptedEvent>,
    held: Held,
    /// What the requester's own client last answered for the row, and the
    /// epoch a read is tagged with (KS-44). Only the core's steps change it.
    record: policy::OwnRecord,
}

impl Row {
    /// Whether the row waits for a key: the core's `row_pending` (KS-33).
    fn pending(&self) -> bool {
        policy::row_pending(self.record.own(), self.held.result())
    }

    /// Replaces the record with what `step` makes of it.
    fn step(&mut self, step: impl FnOnce(policy::OwnRecord) -> policy::OwnRecord) {
        // `taken()` only holds the place while `step` runs.
        let record = std::mem::replace(&mut self.record, policy::OwnRecord::taken());
        self.record = step(record);
    }
}

/// The routes to a running account's actor. They carry requests and
/// notes; what the pool knows of the actor is its [`Member::actor`].
#[derive(Clone)]
struct Running {
    receive_from: ReceiveFrom,
    decrypt: mpsc::UnboundedSender<Request>,
    asks: mpsc::UnboundedSender<Ask>,
    files: FileRoute,
    changed: broadcast::Sender<OwnedRoomId>,
}

/// A registered account.
struct Member {
    acct: AcctId,
    profile: String,
    order: u32,
    running: Option<Running>,
    /// Whether the account's room-key stream is live: a subscription gave
    /// one and it has not ended (KS-45).
    keys_live: bool,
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
    /// What reading `security.key_pool.enabled` last gave for each profile.
    enabled: HashMap<String, policy::EnabledRead>,
    rows: Vec<Row>,
}

impl Inner {
    fn member(&self, acct: AcctId) -> Option<&Member> {
        self.members.iter().find(|m| m.acct == acct)
    }

    fn member_mut(&mut self, acct: AcctId) -> Option<&mut Member> {
        self.members.iter_mut().find(|m| m.acct == acct)
    }

    fn running(&self, acct: AcctId) -> Option<&Running> {
        self.member(acct).and_then(|m| m.running.as_ref())
    }

    /// Whether the pool is on for `profile`: the core's `pool_enabled` of
    /// what reading `security.key_pool.enabled` last gave, `Unresolved` until the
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

    /// The permit to read `acct`'s own client about its rows of `room`:
    /// the core's `own_read` of facts built now and whether the account's
    /// room-key stream is live (KS-45). `None` when the core issues none,
    /// and for a room the core's parser refuses.
    fn own_permit(&self, acct: AcctId, room: &RoomId) -> Option<policy::OwnReadPermit> {
        let room = kyubi_core::ids::RoomId::parse(room.as_str()).ok()?;
        self.own_permit_in(acct, room)
    }

    /// [`Inner::own_permit`] for a room in the core's form.
    fn own_permit_in(
        &self,
        acct: AcctId,
        room: kyubi_core::ids::RoomId,
    ) -> Option<policy::OwnReadPermit> {
        let keys_live = self.member(acct)?.keys_live;
        let facts = self.facts(acct)?;
        policy::own_read(&facts, room, keys_live)
    }

    /// Whether `acct`'s own client may be read now: whether the core's
    /// `own_read` issues a permit, asked for [`PROBE_ROOM`].
    fn reads_own(&self, acct: AcctId) -> bool {
        let Ok(probe) = kyubi_core::ids::RoomId::parse(PROBE_ROOM) else {
            return false;
        };
        self.own_permit_in(acct, probe).is_some()
    }

    /// The step that starts a read of `acct`'s own client about its row of
    /// `event` (KS-44, KS-45): the permit the core issues now, the
    /// encrypted event, and the record's epoch, all read under the one lock
    /// `self` is behind, so that a key handled after this step moves the
    /// record past the epoch the read is tagged with. `None` when the pool
    /// took no such row or the core issues no permit.
    fn begin_read(
        &self,
        acct: AcctId,
        event: &EventId,
    ) -> Option<(
        policy::OwnReadPermit,
        Raw<OriginalSyncRoomEncryptedEvent>,
        u64,
    )> {
        let row = self.row(acct, event)?;
        let permit = self.own_permit(acct, &row.room)?;
        Some((permit, row.raw.clone(), row.record.epoch()))
    }

    /// Whether each registered account's own client may be read now.
    fn read_answers(&self) -> Vec<(AcctId, bool)> {
        self.members
            .iter()
            .map(|m| (m.acct, self.reads_own(m.acct)))
            .collect()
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

    /// After a change of the record of the row at `at`, or before keeping
    /// a result: whether the core's `keeps_result` keeps what the row
    /// holds, given the record as it is now (KS-32). A result it does not
    /// keep is dropped at once, with its plaintext, and the requester's
    /// timeline told. Answers whether a result was dropped.
    fn check_result(&mut self, at: usize) -> bool {
        let Some(row) = self.rows.get(at) else {
            return false;
        };
        let Some(by) = row.held.by() else {
            return false;
        };
        let own = row.record.own();
        let keep = self
            .facts(row.requester)
            .is_some_and(|facts| policy::keeps_result(&facts, core_acct(by), own));
        if keep {
            return false;
        }
        let Some(row) = self.rows.get_mut(at) else {
            return false;
        };
        row.held = Held::Nothing;
        let (requester, room) = (row.requester, row.room.clone());
        self.notify(requester, &room);
        true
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
            let Some(core) = core_row(row) else { continue };
            at.push(i);
            pending.push(core);
        }
        (at, pending)
    }

    /// Every row the pool took, with what the requester's own client last
    /// answered for it, in the core's form (KS-43), with the place of each
    /// in `rows`.
    fn taken(&self) -> (Vec<usize>, Vec<policy::TakenRow>) {
        let mut at = Vec::new();
        let mut taken = Vec::new();
        for (i, row) in self.rows.iter().enumerate() {
            let Some(core) = core_row(row) else { continue };
            at.push(i);
            taken.push(policy::TakenRow {
                row: core,
                own: row.record.own(),
            });
        }
        (at, taken)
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
        keys: &[policy::ReceivedKey],
    ) -> Vec<(AcctId, OwnedEventId)> {
        let Some(facts) = self
            .member(received_by)
            .and_then(|m| self.profile_facts(&m.profile))
        else {
            return Vec::new();
        };
        let (at, pending) = self.pending();
        self.named(
            &at,
            policy::retry_targets(&facts, core_acct(received_by), keys, &pending),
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

    /// The step that handles keys `received_by` received, or a lag of its
    /// room-key stream (`lagged`): the rows the core's `reread_targets`
    /// names among every row the pool took (KS-43), each of which gets the
    /// core's `key_came`, so its answer is not known and its epoch moves on
    /// (KS-44), and then `keeps_result`, which drops its result (KS-32).
    /// Answers the events of the rows named, all `received_by`'s own, for
    /// its own client to be read about again.
    fn reread(
        &mut self,
        received_by: AcctId,
        keys: &[policy::ReceivedKey],
        lagged: bool,
    ) -> Vec<OwnedEventId> {
        let (at, taken) = self.taken();
        let named = policy::reread_targets(core_acct(received_by), keys, lagged, &taken);
        let mut events = Vec::new();
        for k in named {
            let Some(&i) = at.get(k) else { continue };
            let Some(row) = self.rows.get_mut(i) else {
                continue;
            };
            row.step(policy::OwnRecord::key_came);
            events.push(row.event.clone());
            self.check_result(i);
        }
        events
    }

    /// Sends each target to its requester's asker.
    fn send_retries(&self, targets: Vec<(AcctId, OwnedEventId)>, only: Option<AcctId>) {
        for (requester, event) in targets {
            if let Some(running) = self.running(requester) {
                let _sent = running.asks.send(Ask::Retry { event, only });
            }
        }
    }

    /// Has `acct`'s asker read its own client about `events` once `due`
    /// has come, and with `again` have its timelines report their
    /// undecryptable items again.
    fn send_reads(&self, acct: AcctId, events: Vec<OwnedEventId>, due: Instant, again: bool) {
        if events.is_empty() && !again {
            return;
        }
        if let Some(running) = self.running(acct) {
            let _sent = running.asks.send(Ask::Read { events, due, again });
        }
    }

    /// Sends the reads of the accounts a change has just given a permit
    /// to: one account's at once, and several accounts' one account at a
    /// time, at instants the core's `fan_out_schedule` sets apart, counted
    /// from one start, from a fresh seed of the operating system's for
    /// each account (D11, TM-1 to TM-4). An account no seed can be drawn
    /// for reads nothing now: its rows keep no known answer until its next
    /// keys or lag, and it reports nothing again.
    fn send_opened(&self, opened: Vec<(AcctId, Vec<OwnedEventId>)>) {
        let start = Instant::now();
        if opened.len() < 2 {
            for (acct, events) in opened {
                self.send_reads(acct, events, start, true);
            }
            return;
        }
        let mut draws = Vec::new();
        for (acct, _) in &opened {
            if let Ok(seed) = crate::storage::keys::random_seed() {
                draws.push(Draw {
                    account: core_acct(*acct),
                    seed,
                });
            }
        }
        let bounds = GapBounds {
            min: FAN_OUT_MIN_GAP_MS,
            max: FAN_OUT_MAX_GAP_MS,
        };
        let mut opened: Vec<(AcctId, Option<Vec<OwnedEventId>>)> = opened
            .into_iter()
            .map(|(acct, events)| (acct, Some(events)))
            .collect();
        // Each step's wait counts from the step before it.
        let mut after = Duration::ZERO;
        for step in fan_out_schedule(&draws, bounds) {
            after = after.saturating_add(Duration::from_millis(u64::from(step.wait)));
            let Some((acct, events)) = opened
                .iter_mut()
                .find(|(acct, _)| core_acct(*acct) == step.account)
            else {
                continue;
            };
            if let Some(events) = events.take() {
                self.send_reads(*acct, events, start + after, true);
            }
        }
    }
}

/// A row in the core's form; `None` for a room the core's parser refuses,
/// which is never pooled.
fn core_row(row: &Row) -> Option<policy::PendingRow> {
    Some(policy::PendingRow {
        requester: core_acct(row.requester),
        room: kyubi_core::ids::RoomId::parse(row.room.as_str()).ok()?,
        session: row.session.clone(),
    })
}

/// The keys of a batch in the core's form; a room the core's parser
/// refuses is left out.
fn core_keys(keys: &[(OwnedRoomId, String)]) -> Vec<policy::ReceivedKey> {
    keys.iter()
        .filter_map(|(room, session)| {
            Some(policy::ReceivedKey {
                room: kyubi_core::ids::RoomId::parse(room.as_str()).ok()?,
                session: session.clone(),
            })
        })
        .collect()
}

/// The key pool of one process: every registered account, the profiles'
/// `security.key_pool.enabled`, and the rows that wait for a key. Cheap to clone;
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
    /// Tells the account's open timelines to report every undecryptable
    /// item again (KS-45).
    again: broadcast::Sender<()>,
}

/// One batch of the account's room-key stream: the room and session of
/// each key received, or that the stream lost batches.
type KeyBatch = Result<Vec<(OwnedRoomId, String)>, Lagged>;

/// The account's room-key stream lost batches.
struct Lagged;

/// What the actor runs for its seat: the asker, the decryption server and
/// the watch of its room-key stream, if subscribing gave one.
pub(crate) struct SeatTasks {
    pub(crate) asks: mpsc::UnboundedReceiver<Ask>,
    pub(crate) requests: mpsc::UnboundedReceiver<Request>,
    /// What other accounts of the profile ask for of the account's media
    /// store (D1205).
    pub(crate) files: mpsc::UnboundedReceiver<FileAsk>,
    keys: Option<BoxStream<'static, KeyBatch>>,
}

impl KeyPool {
    /// An empty pool, with `security.key_pool.enabled` off for every profile until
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

    /// Makes `change` to the pool's facts under its lock, and in the same
    /// step handles, as a lag of an account's room-key stream, every change
    /// it makes between none and a permit in the core's `own_read` for that
    /// account (KS-43, KS-45): `reread_targets` with `lagged`, `key_came`
    /// and `keeps_result` on every row of the account's own, at once. An
    /// account that can be read now then reads those rows and reports its
    /// timelines' undecryptable items again; when one change opens several
    /// accounts, they read one account at a time (D11). A change that
    /// leaves every account's answer as it was is no lag.
    fn change_facts<R>(&self, change: impl FnOnce(&mut Inner) -> R) -> R {
        let mut inner = self.lock();
        let before = inner.read_answers();
        let out = change(&mut inner);
        let after = inner.read_answers();
        let mut opened = Vec::new();
        for (acct, now) in after {
            let was = before
                .iter()
                .find(|(a, _)| *a == acct)
                .is_some_and(|(_, was)| *was);
            if was == now {
                continue;
            }
            let events = inner.reread(acct, &[], true);
            tracing::debug!(name: log_events::KEY_POOL_LAG, permit = now, rows = events.len());
            if now {
                opened.push((acct, events));
            }
        }
        inner.send_opened(opened);
        out
    }

    /// Registers an account of the registry: its profile (D37) and its
    /// `order`. It is not a candidate until its actor runs. Registering it
    /// again updates both.
    pub fn register(&self, acct: AcctId, profile: &str, order: u32) {
        self.change_facts(|inner| {
            if let Some(m) = inner.member_mut(acct) {
                profile.clone_into(&mut m.profile);
                m.order = order;
            } else {
                inner.members.push(Member {
                    acct,
                    profile: profile.to_owned(),
                    order,
                    running: None,
                    keys_live: false,
                    actor: policy::ActorRecord::no_actor(),
                });
            }
        });
    }

    /// Gives a registered account its new `order`, which the user changed
    /// (D941); nothing for one that is not registered.
    pub fn reorder(&self, acct: AcctId, order: u32) {
        self.change_facts(|inner| {
            if let Some(m) = inner.member_mut(acct) {
                m.order = order;
            }
        });
    }

    /// Forgets an account whose registry entry was deleted: it is no longer
    /// one of the facts the core reads, and the rows it asked about are
    /// dropped. An account whose actor still holds its seat is kept, since
    /// its stop tells the pool first (KS-40); removal stops the actor
    /// before it deletes the entry.
    pub fn forget(&self, acct: AcctId) {
        self.change_facts(|inner| {
            inner
                .members
                .retain(|m| m.acct != acct || m.running.is_some());
            if inner.member(acct).is_none() {
                inner.rows.retain(|r| r.requester != acct);
            }
        });
    }

    /// Records what reading `security.key_pool.enabled` for `profile` gave, and does
    /// what the core's `pool_switch` of the last read and this one says
    /// (KS-38): when the pool turns off, every result the core no longer
    /// keeps is dropped at once; when it turns on, the same check runs,
    /// then the waiting rows `turned_on_targets` names are asked again of
    /// all their candidates. A turn is also a change of whether the own
    /// clients of the profile's accounts may be read, which the pool
    /// handles first (`KeyPool::change_facts`).
    pub fn set_enabled(&self, profile: &str, read: policy::EnabledRead) {
        self.set_enabled_all(&[(profile, read)]);
    }

    /// [`KeyPool::set_enabled`] for several profiles read at once, as one
    /// change: the accounts of all of them that it gives a permit read one
    /// account at a time on one schedule (D11), where a call per profile
    /// would start each profile's schedule from the same instant.
    pub fn set_enabled_all(&self, reads: &[(&str, policy::EnabledRead)]) {
        let switches: Vec<(&str, policy::PoolSwitch)> = self.change_facts(|inner| {
            reads
                .iter()
                .map(|&(profile, read)| {
                    let before = inner
                        .enabled
                        .get(profile)
                        .copied()
                        .unwrap_or(policy::EnabledRead::Unresolved);
                    inner.enabled.insert(profile.to_owned(), read);
                    (profile, policy::pool_switch(before, read))
                })
                .collect()
        });
        let mut changed = false;
        let mut turned_on = Vec::new();
        for (profile, switch) in switches {
            match switch {
                policy::PoolSwitch::Unchanged => {}
                policy::PoolSwitch::TurnedOff => {
                    tracing::info!(name: log_events::KEY_POOL_ENABLED, enabled = false);
                    changed = true;
                }
                policy::PoolSwitch::TurnedOn => {
                    tracing::info!(name: log_events::KEY_POOL_ENABLED, enabled = true);
                    changed = true;
                    turned_on.push(profile);
                }
            }
        }
        if changed {
            self.recheck();
        }
        let inner = self.lock();
        for profile in turned_on {
            let targets = inner.turned_on_targets(profile);
            inner.send_retries(targets, None);
        }
    }

    /// Whether the pool is on for `profile`, from what was last read.
    #[must_use]
    pub fn enabled(&self, profile: &str) -> bool {
        self.lock().enabled_for(profile)
    }

    /// The `security.encryption.receive_from` `acct`'s client was built with, while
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
                .member_mut(acct)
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
    /// Tells the pool that `acct`'s actor has stopped, as [`Seat::leave`]
    /// does. For an actor that was ended before it could.
    pub(crate) fn stopped(&self, acct: AcctId) {
        let step = self.change_facts(|inner| {
            inner.member_mut(acct).map(|m| {
                m.running = None;
                m.keys_live = false;
                m.step(policy::ActorEvent::Stopped)
            })
        });
        if let Some(step) = step {
            self.carry_out(acct, step);
        }
    }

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
    /// `security.encryption.receive_from` its client was built with and whether
    /// subscribing its room-key stream gave a stream (`keys_live`).
    pub(crate) fn attach(
        &self,
        acct: AcctId,
        receive_from: ReceiveFrom,
        keys_live: bool,
    ) -> Option<(Seat, SeatTasks)> {
        let (decrypt, requests) = mpsc::unbounded_channel();
        let (asks, asks_rx) = mpsc::unbounded_channel();
        let (files, files_rx) = mpsc::unbounded_channel();
        let (changed, _) = broadcast::channel(256);
        let (again, _) = broadcast::channel(16);
        let step = self.change_facts(|inner| {
            let member = inner.member_mut(acct)?;
            member.running = Some(Running {
                receive_from,
                decrypt,
                asks: asks.clone(),
                files,
                changed: changed.clone(),
            });
            member.keys_live = keys_live;
            Some(member.step(policy::ActorEvent::SeatTaken))
        })?;
        self.carry_out(acct, step);
        Some((
            Seat {
                pool: self.clone(),
                acct,
                changed,
                asks,
                again,
            },
            SeatTasks {
                asks: asks_rx,
                requests,
                files: files_rx,
                keys: None,
            },
        ))
    }

    /// The next account whose downloads `acct` may use, where its profile
    /// shares them (D1205), and the route to it; none of those `asked`. Who
    /// they are is the core's answer for the key pool (KS-17), asked as if
    /// that were on: the running accounts of the same profile but `acct`, in
    /// the registry's order.
    fn lender(&self, acct: AcctId, asked: &[AcctId]) -> Option<(AcctId, FileRoute)> {
        let inner = self.lock();
        let facts = policy::PoolFacts::new(core_acct(acct), inner.core_members(), true).ok()?;
        policy::candidates(&facts).iter().find_map(|other| {
            let member = inner.members.iter().find(|m| core_acct(m.acct) == *other)?;
            let route = member.running.as_ref()?.files.clone();
            (!asked.contains(&member.acct)).then_some((member.acct, route))
        })
    }

    /// `acct`'s room-key stream ended: it is not live any more (KS-45).
    fn keys_ended(&self, acct: AcctId) {
        self.change_facts(|inner| {
            if let Some(m) = inner.member_mut(acct) {
                m.keys_live = false;
            }
        });
    }

    /// Drops every result, shown or hidden, that the core's `keeps_result`
    /// does not keep (KS-32): the pool was turned off, or the decrypter
    /// stopped or lost its token. The plaintext goes, and the row is asked
    /// again of every candidate.
    fn recheck(&self) {
        let mut inner = self.lock();
        let mut dropped = Vec::new();
        for i in 0..inner.rows.len() {
            if inner.check_result(i)
                && let Some(row) = inner.rows.get(i)
            {
                dropped.push((row.requester, row.event.clone()));
            }
        }
        for (requester, event) in dropped {
            if let Some(running) = inner.running(requester) {
                let _sent = running.asks.send(Ask::Retry { event, only: None });
            }
        }
    }

    /// What the pool holds for the requester's row of `event`, if it took
    /// the row.
    fn entry(&self, requester: AcctId, event: &EventId) -> Option<PoolEntry> {
        let inner = self.lock();
        let row = inner.row(requester, event)?;
        Some(PoolEntry {
            own: row.record.own(),
            mark: row.held.mark(),
        })
    }

    /// The requester's own client shows the row of `event` as not
    /// undecryptable: the record's `shown`, then `keeps_result` (KS-44,
    /// KS-32).
    fn shown(&self, requester: AcctId, event: &EventId) {
        let mut inner = self.lock();
        let Some(at) = inner
            .rows
            .iter()
            .position(|r| r.requester == requester && r.event == event)
        else {
            return;
        };
        if let Some(row) = inner.rows.get_mut(at) {
            row.step(policy::OwnRecord::shown);
        }
        inner.check_result(at);
    }

    /// Gives the requester's row of `event` the own client's answer `read`,
    /// read from a start in epoch `started`: the record's `answered`, then
    /// `keeps_result` (KS-44, KS-32). Answers whether the row is now to be
    /// asked of its candidates from the start.
    fn answered(
        &self,
        requester: AcctId,
        event: &EventId,
        read: policy::OwnDecryption,
        started: u64,
    ) -> bool {
        let mut inner = self.lock();
        let Some(at) = inner
            .rows
            .iter()
            .position(|r| r.requester == requester && r.event == event)
        else {
            return false;
        };
        let Some(row) = inner.rows.get_mut(at) else {
            return false;
        };
        let record = std::mem::replace(&mut row.record, policy::OwnRecord::taken());
        let (record, ask) = record.answered(read, started);
        row.record = record;
        inner.check_result(at);
        ask
    }
}

impl Seat {
    /// An account that may have downloaded already what this one is about to,
    /// and was not `asked` yet (D1205).
    pub(crate) fn lender(&self, asked: &[AcctId]) -> Option<(AcctId, FileRoute)> {
        self.pool.lender(self.acct, asked)
    }

    /// What the pool holds for a row of this account, if it took the row.
    pub(crate) fn entry(&self, event: &EventId) -> Option<PoolEntry> {
        self.pool.entry(self.acct, event)
    }

    /// Whose keys decrypted what a row of this account shows: the core's
    /// `row_provenance` (KS-33), given whether the account's own client
    /// holds the row's item as undecryptable now.
    pub(crate) fn provenance(&self, event: &EventId, undecryptable: bool) -> policy::Provenance {
        let entry = self.entry(event);
        let result = entry
            .as_ref()
            .and_then(|e| e.mark.as_ref())
            .map_or(policy::PoolResult::Nothing, PoolMark::result);
        let own = item_own(undecryptable, entry.map(|e| e.own));
        policy::row_provenance(own, result)
    }

    /// The signal an open timeline re-emits its rows on.
    pub(crate) fn changes(&self) -> broadcast::Receiver<OwnedRoomId> {
        self.changed.subscribe()
    }

    /// The signal an open timeline reports every undecryptable item again
    /// on (KS-45).
    pub(crate) fn reports(&self) -> broadcast::Receiver<()> {
        self.again.subscribe()
    }

    /// Tells the asker how an item of an open timeline of `room` stands in
    /// the account's own client: undecryptable, with its Megolm session if
    /// it names one and the encrypted event it was made from, or not
    /// (any longer). Every forwarder of an open timeline, an event-focused
    /// panel's included, reports each item it receives.
    pub(crate) fn report(&self, room: &RoomId, item: &TimelineItem) {
        let Some(event) = item.as_event() else { return };
        let Some(event_id) = event.event_id() else {
            return;
        };
        let ask = match event.content().as_unable_to_decrypt() {
            Some(encrypted) => Ask::Seen {
                room: room.to_owned(),
                event: event_id.to_owned(),
                session: megolm_session(encrypted),
                sender: event.sender().to_owned(),
                // For an undecryptable item the original JSON is the
                // encrypted event, in an event-focused timeline as in the
                // room's own: matrix-sdk-ui 0.20.0
                // `timeline/event_handler.rs` L1072 keeps the event's raw
                // form, which for a failed decryption is the encrypted one
                // (matrix-sdk-common 0.20.0 `deserialized_responses.rs`
                // L958–968). ruma 0.18 has no checked cast from the
                // timeline union.
                raw: event
                    .original_json()
                    .map(|raw| raw.clone().cast_unchecked()),
            },
            None => Ask::Decrypted {
                event: event_id.to_owned(),
            },
        };
        let _sent = self.asks.send(ask);
    }

    /// Asks the account's own backup for the key of `item`, a row of a
    /// timeline of `room`, because the user asked for it (D773), and
    /// answers how that ended.
    pub(crate) async fn look_for_key(&self, room: &RoomId, item: &EventTimelineItem) -> KeyLookup {
        let Some(encrypted) = item.content().as_unable_to_decrypt() else {
            // It was undecryptable when the user asked.
            return KeyLookup::ReadableAlready;
        };
        let Some(event) = item.event_id() else {
            return KeyLookup::NoSuchRow;
        };
        let (done, answer) = oneshot::channel();
        let _sent = self.asks.send(Ask::LookFor {
            room: room.to_owned(),
            event: event.to_owned(),
            session: megolm_session(encrypted),
            sender: item.sender().to_owned(),
            reason: rows::utd_of(encrypted).reason(),
            done,
        });
        // Dropped with the account's tasks.
        answer.await.unwrap_or(KeyLookup::Failed)
    }

    /// Tells the asker that the account cannot decrypt `event`, a message
    /// that a reply in `room` answers and no timeline has loaded: it is
    /// seen as a row of a timeline is ([`Self::report`]).
    pub(crate) fn report_undecryptable(&self, room: &RoomId, event: &TimelineEvent) {
        let (Some(event_id), Some(sender)) = (event.event_id(), event.sender()) else {
            return;
        };
        let session = match &event.kind {
            TimelineEventKind::UnableToDecrypt { utd_info, .. } => utd_info.session_id.clone(),
            TimelineEventKind::Decrypted(_) | TimelineEventKind::PlainText { .. } => None,
        };
        let _sent = self.asks.send(Ask::Seen {
            room: room.to_owned(),
            event: event_id.to_owned(),
            session,
            sender,
            raw: Some(event.raw().clone().cast_unchecked()),
        });
    }

    /// Tells the asker that `event`, reported before, is undecryptable no
    /// longer.
    pub(crate) fn report_decrypted(&self, event: &EventId) {
        let _sent = self.asks.send(Ask::Decrypted {
            event: event.to_owned(),
        });
    }

    /// The account's actor stopped: the pool feeds the core's record a
    /// stop and does what its step says (KS-39, KS-40). The account is no
    /// longer a candidate, its key stream is no longer live, its own rows
    /// go, and the rows it decrypted for others revert and are asked again.
    /// The actor calls it once nothing of its own can report to the pool
    /// any more.
    pub(crate) fn leave(&self) {
        self.pool.stopped(self.acct);
    }
}

/// Waits for the pool's next request that an open timeline report every
/// undecryptable item again: `true` when it comes (or signals were lost),
/// `false` once the seat is gone, after which the receiver is dropped and
/// this never answers again; without a receiver, never.
pub(crate) async fn report_again(reports: &mut Option<broadcast::Receiver<()>>) -> bool {
    let Some(rx) = reports.as_mut() else {
        return std::future::pending().await;
    };
    match rx.recv().await {
        Ok(()) | Err(broadcast::error::RecvError::Lagged(_)) => true,
        Err(broadcast::error::RecvError::Closed) => {
            *reports = None;
            false
        }
    }
}

/// Takes `acct`'s seat in `pool` for its running actor: subscribes its
/// room-key stream first, so that no row is taken before a key could reach
/// the pool (matrix-sdk-crypto 0.20.0 `store/crypto_store_wrapper.rs`
/// L176 and L323 drop a batch sent while nobody listens; L337–341 subscribe
/// when called), and the seat's key stream is live exactly when that gave
/// a stream (KS-45).
pub(crate) async fn take_seat(
    pool: &KeyPool,
    acct: AcctId,
    receive_from: ReceiveFrom,
    client: &Client,
    imported: Option<&ImportedKeys>,
) -> Option<(Seat, SeatTasks)> {
    let keys: Option<BoxStream<'static, KeyBatch>> = keys_received(client, imported)
        .await
        .map(|stream| stream.map(|batch| batch.ok_or(Lagged)).boxed());
    let (seat, mut tasks) = pool.attach(acct, receive_from, keys.is_some())?;
    tasks.keys = keys;
    Some((seat, tasks))
}

/// Runs the requesting side of an account's seat: decides each
/// undecryptable row its open timelines report at its first sight with a
/// known answer (KS-30), reads its own client again about the rows it took
/// (KS-44), and asks the candidates as the core's `RowAsk` says (KS-37).
/// Beside that it says which keys `fetches` gets from the account's own
/// backup (KS-42).
pub(crate) async fn asker(
    seat: Seat,
    client: Client,
    mut fetches: Fetches,
    mut asks: mpsc::UnboundedReceiver<Ask>,
) {
    let mut seen = policy::SeenRows::empty();
    loop {
        // A fetch is taken in while the next ask is waited for, so a slow
        // server holds no other row up. `recv` and `ended` lose nothing when
        // they are dropped.
        let ask = tokio::select! {
            ask = asks.recv() => ask,
            () = fetches.ended() => continue,
        };
        let Some(ask) = ask else { return };
        match ask {
            Ask::Seen {
                room,
                event,
                session,
                sender,
                raw,
            } => {
                let sighting = Sighting {
                    room,
                    event,
                    session,
                    sender,
                    raw,
                };
                sight(&seat, &client, &mut seen, &mut fetches, sighting).await;
            }
            Ask::LookFor {
                room,
                event,
                session,
                sender,
                reason,
                done,
            } => {
                let Some(session) = session else {
                    let _heard = done.send(KeyLookup::NoKeyHelps);
                    continue;
                };
                let held = held_answer(&client, &room, &event, &session, &sender).await;
                match reason_by_hand(reason, held) {
                    Some(reason) => fetches.asked_by_hand(&room, &session, reason, done),
                    None => {
                        let _heard = done.send(KeyLookup::ReadableAlready);
                    }
                }
            }
            Ask::Decrypted { event } => seat.pool.shown(seat.acct, &event),
            Ask::Retry { event, only } => ask_row(&seat, &event, only).await,
            Ask::Read { events, due, again } => {
                if due <= Instant::now() {
                    read_rows(&seat, &client, &events).await;
                    if again {
                        let _reported = seat.again.send(());
                    }
                } else {
                    // The account's turn comes at `due`; the asker goes on
                    // meanwhile, and takes the note again then.
                    let asks = seat.asks.clone();
                    let _turn = tokio::spawn(
                        async move {
                            tokio::time::sleep_until(due).await;
                            let _sent = asks.send(Ask::Read { events, due, again });
                        }
                        .in_current_span(),
                    );
                }
            }
        }
    }
}

/// A room and the ID of one of its Megolm sessions.
type SessionOf = (OwnedRoomId, String);

/// How many keys one account fetches from its backup at a time, so that a
/// page of rows of many sessions, or a member who makes sessions up, does
/// not send as many requests at once.
const FETCHES_AT_A_TIME: usize = 4;

/// How long one fetch may take, the SDK's own retries included, before it
/// counts as failed and leaves its place to the next.
const FETCH_WAIT: Duration = Duration::from_secs(60);

/// What came of the user's request for a message's key (D773).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyLookup {
    /// The backup gave a key. Whether it decrypts the message is not known:
    /// it may start at a later one, and the SDK passes over a key it cannot
    /// read (matrix-sdk 0.20.1, `encryption/backups/mod.rs`).
    KeyCame,
    /// The account can read the message by now, and nothing was sent.
    ReadableAlready,
    /// The backup holds no key for the message.
    NotInBackup,
    /// This device has no key backup to ask, and nothing was sent.
    NoBackup,
    /// The request failed.
    Failed,
    /// No key would decrypt the message, and nothing was sent.
    NoKeyHelps,
    /// No open timeline has the row.
    NoSuchRow,
}

impl From<policy::FetchOutcome> for KeyLookup {
    fn from(outcome: policy::FetchOutcome) -> Self {
        match outcome {
            policy::FetchOutcome::KeyReturned => Self::KeyCame,
            policy::FetchOutcome::NotInBackup => Self::NotInBackup,
            policy::FetchOutcome::NoBackup => Self::NoBackup,
            policy::FetchOutcome::Failed => Self::Failed,
        }
    }
}

/// Why a row the user asks for cannot be decrypted, given what its timeline
/// says and what the account's client holds (verification.md, "For KS-42");
/// `None` where the client holds it decrypted. A trust refusal in the
/// timeline stands, since the client may still hold the reason of an
/// earlier attempt. `Unknown` means that the client has the session and no
/// stored reason, so its key starts at a later message.
fn reason_by_hand(
    shown: policy::UtdReason,
    held: policy::OwnDecryption,
) -> Option<policy::UtdReason> {
    match (shown, held) {
        (_, policy::OwnDecryption::Decrypted) => None,
        (policy::UtdReason::SenderNotTrusted | policy::UtdReason::Other, _) => Some(shown),
        (_, policy::OwnDecryption::Failed(reason)) => Some(reason),
        (_, policy::OwnDecryption::Unknown) => Some(policy::UtdReason::UnknownIndex),
    }
}

/// The fetches of single keys from the account's own backup in this run
/// (KS-42), as the asker sees them: the core's record of each session one
/// was decided for, in memory only, and the way to the [`fetcher`].
pub(crate) struct Fetches {
    plan: policy::DownloadPlan,
    /// The steady clock the core's records are kept by, in milliseconds.
    now_ms: Box<dyn Fn() -> u64 + Send>,
    records: HashMap<SessionOf, policy::SessionFetch>,
    /// Who waits for the end of a session's fetch: the user's requests.
    waiting: HashMap<SessionOf, Vec<oneshot::Sender<KeyLookup>>>,
    wanted: mpsc::UnboundedSender<Wanted>,
    ended: mpsc::UnboundedReceiver<(SessionOf, policy::FetchOutcome)>,
}

/// What [`Fetches`] tells the [`fetcher`] of a session. The core's record
/// says that a fetch is in flight from the first two on, though few are out
/// at once and the others wait their turn.
enum Wanted {
    /// Fetch its key, for a row: after what waits.
    ForRow(SessionOf),
    /// Fetch its key, for the user: before what waits.
    ByHand(SessionOf),
    /// The user asks for a session whose fetch is in flight: if it still
    /// waits, it is the next.
    Sooner(SessionOf),
}

/// Takes a word of [`Fetches`] into the sessions that wait, the next first.
fn take_wanted(waits: &mut VecDeque<SessionOf>, wanted: Wanted) {
    match wanted {
        Wanted::ForRow(of) => waits.push_back(of),
        Wanted::ByHand(of) => waits.push_front(of),
        Wanted::Sooner(of) => {
            if let Some(at) = waits.iter().position(|waiting| *waiting == of) {
                waits.remove(at);
                waits.push_front(of);
            }
        }
    }
}

/// The [`fetcher`]'s ends of the ways to and from [`Fetches`].
pub(crate) struct FetcherEnds {
    wanted: mpsc::UnboundedReceiver<Wanted>,
    ended: mpsc::UnboundedSender<(SessionOf, policy::FetchOutcome)>,
}

impl Fetches {
    pub(crate) fn new(plan: policy::DownloadPlan) -> (Self, FetcherEnds) {
        let started = Instant::now();
        let now_ms = move || u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        Self::timed(plan, now_ms)
    }

    /// [`Self::new`] with the clock given, which a test sets.
    fn timed(
        plan: policy::DownloadPlan,
        now_ms: impl Fn() -> u64 + Send + 'static,
    ) -> (Self, FetcherEnds) {
        let (wanted, wanted_rx) = mpsc::unbounded_channel();
        let (ended_tx, ended) = mpsc::unbounded_channel();
        let fetches = Self {
            plan,
            now_ms: Box::new(now_ms),
            records: HashMap::new(),
            waiting: HashMap::new(),
            wanted,
            ended,
        };
        let ends = FetcherEnds {
            wanted: wanted_rx,
            ended: ended_tx,
        };
        (fetches, ends)
    }

    /// The core's answer for a session at a sight or a request now, and the
    /// session it is for; `None` for an ID that names no session.
    fn step(
        &self,
        room: &RoomId,
        session: &str,
        cause: policy::FetchCause,
        reason: policy::UtdReason,
        first: bool,
    ) -> Option<(SessionOf, policy::FetchStep)> {
        // The sender wrote the ID. A Megolm session's ID is its public key
        // in base64, so anything else names no session, and must not get
        // into a request's path (`..` would ask for another resource).
        Ed25519PublicKey::from_base64(session).ok()?;
        let of = (room.to_owned(), session.to_owned());
        let record = self.records.get(&of).copied();
        let step = record
            .unwrap_or_else(policy::SessionFetch::unasked)
            .row_seen(self.plan, cause, reason, first, (self.now_ms)());
        Some((of, step))
    }

    /// One sight of an undecryptable row of the account's own; `first` is
    /// whether `SeenRows::sight` took the row up at it.
    fn row_seen(&mut self, room: &RoomId, session: &str, reason: policy::UtdReason, first: bool) {
        let cause = policy::FetchCause::OwnRow;
        if let Some((of, step)) = self.step(room, session, cause, reason, first)
            && step.fetch
            && self.wanted.send(Wanted::ForRow(of.clone())).is_ok()
        {
            self.records.insert(of, step.record);
        }
    }

    /// Whether a later sight of a row would fetch if the row lacked a key.
    /// Where not, why it cannot be decrypted need not be read.
    fn may_ask_again(&self, room: &RoomId, session: &str) -> bool {
        let (cause, missing) = (
            policy::FetchCause::OwnRow,
            policy::UtdReason::MissingSession,
        );
        self.step(room, session, cause, missing, false)
            .is_some_and(|(_, step)| step.fetch)
    }

    /// The user asks for the key of a row (D773). `done` hears how the
    /// fetch ends, the one that is in flight already where there is one.
    fn asked_by_hand(
        &mut self,
        room: &RoomId,
        session: &str,
        reason: policy::UtdReason,
        done: oneshot::Sender<KeyLookup>,
    ) {
        let cause = policy::FetchCause::ByHand;
        let step = self.step(room, session, cause, reason, false);
        let Some((of, step)) = step.filter(|_| policy::pool_eligible(reason)) else {
            let _heard = done.send(KeyLookup::NoKeyHelps);
            return;
        };
        let wanted = if step.fetch {
            Wanted::ByHand
        } else {
            Wanted::Sooner
        };
        if self.wanted.send(wanted(of.clone())).is_err() {
            let _heard = done.send(KeyLookup::Failed);
            return;
        }
        if step.fetch {
            self.records.insert(of.clone(), step.record);
        }
        self.waiting.entry(of).or_default().push(done);
    }

    /// Waits for a fetch to end and records how; never answers while none
    /// is out.
    async fn ended(&mut self) {
        let Some((of, outcome)) = self.ended.recv().await else {
            // The fetcher ends only with the account's other tasks.
            return std::future::pending().await;
        };
        log_events::ended!(
            !matches!(outcome, policy::FetchOutcome::Failed), debug | warn,
            name: log_events::BACKUP_KEY_FETCHED,
            outcome = outcome_name(outcome)
        );
        let now = (self.now_ms)();
        if let Some(record) = self.records.get_mut(&of) {
            *record = record.answered(outcome, now);
        }
        for done in self.waiting.remove(&of).unwrap_or_default() {
            let _heard = done.send(outcome.into());
        }
    }
}

/// Makes the fetches [`Fetches`] asks for, [`FETCHES_AT_A_TIME`] at once,
/// and tells how each ended. A task of its own, with the requests inside
/// it: the asker never waits for one, and once this task has ended, which
/// the actor waits for, none holds the client any more.
async fn fetcher(client: Client, ends: FetcherEnds) {
    fetcher_by(ends, FETCH_WAIT, |of| {
        let client = client.clone();
        async move { fetch_key(&client, &of).await }
    })
    .await;
}

/// [`fetcher`], with one fetch given as `fetch` and the wait for it as
/// `wait`, which a test replaces.
async fn fetcher_by<F>(ends: FetcherEnds, wait: Duration, fetch: impl Fn(SessionOf) -> F)
where
    F: Future<Output = policy::FetchOutcome>,
{
    let FetcherEnds { wanted, ended } = ends;
    let fetch = &fetch;
    // Asked for a session only when a place is free, so that until then the
    // user's requests still change which is the next.
    let next = async |(mut wanted, mut waits): (mpsc::UnboundedReceiver<Wanted>, VecDeque<_>)| {
        loop {
            while let Ok(told) = wanted.try_recv() {
                take_wanted(&mut waits, told);
            }
            if let Some(of) = waits.pop_front() {
                return Some((of, (wanted, waits)));
            }
            // Ends with the asker.
            take_wanted(&mut waits, wanted.recv().await?);
        }
    };
    let fetched = futures_util::stream::unfold((wanted, VecDeque::new()), next)
        .map(async |of| {
            let outcome = tokio::time::timeout(wait, fetch(of.clone()))
                .await
                .unwrap_or(policy::FetchOutcome::Failed);
            (of, outcome)
        })
        .buffer_unordered(FETCHES_AT_A_TIME);
    let mut fetched = std::pin::pin!(fetched);
    while let Some(end) = fetched.next().await {
        if ended.send(end).is_err() {
            return;
        }
    }
}

/// Fetches one session's key from the account's own backup, and names how
/// that ended. `download_room_key` gives `false`, without a request, when
/// the store holds no backup key or version. They stay in the store when the
/// backup is deleted (matrix-sdk 0.20.1), so the server is then asked for a
/// version that is gone. It answers `M_NOT_FOUND` to that, as it does when
/// the backup holds no such key (Client-Server API,
/// `GET /_matrix/client/v3/room_keys/keys/{roomId}/{sessionId}`).
async fn fetch_key(client: &Client, (room, session): &SessionOf) -> policy::FetchOutcome {
    let backups = client.encryption().backups();
    match backups.download_room_key(room, session).await {
        Ok(true) => policy::FetchOutcome::KeyReturned,
        Ok(false) => policy::FetchOutcome::NoBackup,
        Err(e) if matches!(e.client_api_error_kind(), Some(ErrorKind::NotFound)) => {
            policy::FetchOutcome::NotInBackup
        }
        Err(_) => policy::FetchOutcome::Failed,
    }
}

/// A fetch's outcome in logs.
const fn outcome_name(outcome: policy::FetchOutcome) -> &'static str {
    match outcome {
        policy::FetchOutcome::KeyReturned => "key_returned",
        policy::FetchOutcome::NotInBackup => "not_in_backup",
        policy::FetchOutcome::NoBackup => "no_backup",
        policy::FetchOutcome::Failed => "failed",
    }
}

/// The Megolm session an undecryptable event names, if it names one.
fn megolm_session(encrypted: &EncryptedMessage) -> Option<String> {
    match encrypted {
        EncryptedMessage::MegolmV1AesSha2 { session_id, .. } => Some(session_id.clone()),
        _ => None,
    }
}

/// One report of an undecryptable row.
struct Sighting {
    room: OwnedRoomId,
    event: OwnedEventId,
    session: Option<String>,
    sender: OwnedUserId,
    raw: Option<Raw<OriginalSyncRoomEncryptedEvent>>,
}

/// One sight of an undecryptable row (KS-30, KS-44, KS-45). A row
/// `SeenRows::holds` is never taken up again, and only its key may be asked
/// of the backup again ([`seen_again`]). Otherwise `SeenRows::sight` is given the own client's answer now; a row
/// it takes up joins the pool's rows with `OwnRecord::taken()` and is read
/// again after the take, which alone can start its ask. The same answer
/// says whether the row's key is fetched from the account's own backup
/// (KS-42).
async fn sight(
    seat: &Seat,
    client: &Client,
    seen: &mut policy::SeenRows,
    fetches: &mut Fetches,
    row: Sighting,
) {
    if seen.holds(row.event.as_str()) {
        seen_again(client, fetches, &row).await;
        return;
    }
    let own = match &row.session {
        // A row that names no Megolm session is `Other`, which the pool
        // never takes (KS-29).
        None => policy::OwnDecryption::Failed(policy::UtdReason::Other),
        Some(session) => sight_answer(seat, client, &row, session).await,
    };
    let taken = seen.sight(row.event.as_str(), own);
    tracing::debug!(name: log_events::KEY_POOL_ROW_SEEN, eligible = taken);
    if let (policy::OwnDecryption::Failed(reason), Some(session)) = (own, &row.session) {
        fetches.row_seen(&row.room, session, reason, taken);
    }
    if !taken {
        return;
    }
    // A row taken lacks a key, so it names a Megolm session; one whose
    // timeline item carried no event cannot be asked for.
    let (Some(session), Some(raw)) = (row.session, row.raw) else {
        return;
    };
    {
        let mut inner = seat.pool.lock();
        if inner.row(seat.acct, &row.event).is_some() {
            return;
        }
        inner.rows.push(Row {
            requester: seat.acct,
            room: row.room,
            event: row.event.clone(),
            session,
            sender: row.sender,
            raw,
            held: Held::Nothing,
            record: policy::OwnRecord::taken(),
        });
    }
    read_rows(seat, client, std::slice::from_ref(&row.event)).await;
}

/// A later sight of a row, which may have its key asked of the backup again
/// (KS-42, D773). The reason is the one the client holds already, so nothing
/// is decrypted for it; where the client holds none, nothing is asked.
async fn seen_again(client: &Client, fetches: &mut Fetches, row: &Sighting) {
    let Some(session) = &row.session else { return };
    if !fetches.may_ask_again(&row.room, session) {
        return;
    }
    let held = held_answer(client, &row.room, &row.event, session, &row.sender).await;
    if let policy::OwnDecryption::Failed(reason) = held {
        fetches.row_seen(&row.room, session, reason, false);
    }
}

/// The own client's answer for a row at its sight (KS-30, KS-45). Under an
/// `OwnReadPermit` issued now, the row is decrypted afresh. With none,
/// nothing is decrypted: the answer is what the client already holds
/// ([`held_answer`]).
async fn sight_answer(
    seat: &Seat,
    client: &Client,
    row: &Sighting,
    session: &str,
) -> policy::OwnDecryption {
    let permit = seat.pool.lock().own_permit(seat.acct, &row.room);
    let (own, permitted) = match permit {
        Some(permit) => {
            let own = match &row.raw {
                Some(raw) => read_own(seat.acct, client, permit, raw.clone()).await,
                None => policy::OwnDecryption::Unknown,
            };
            (own, true)
        }
        None => (
            held_answer(client, &row.room, &row.event, session, &row.sender).await,
            false,
        ),
    };
    tracing::debug!(
        name: log_events::KEY_POOL_OWN_READ,
        permit = permitted,
        answer = answer_name(own)
    );
    own
}

/// What the account's client already holds for a row, read with no permit
/// and decrypting nothing (KS-45, reading 14): the reason its event cache
/// stored for a row it holds undecryptable, `Decrypted` for one it holds
/// decrypted; for a row the cache does not hold (an event-focused panel's,
/// whose events `RoomEventCache::find_event` does not read: matrix-sdk
/// 0.20.0 `event_cache/caches/room/mod.rs` L207–218),
/// `Failed(MissingSession)` when the client holds no session of the row's
/// ID and `Unknown` when it holds one. `Room::get_encryption_info` reads the
/// account's own crypto store and sends nothing (matrix-sdk 0.20.0
/// `room/mod.rs` L2049–2057); it answers `None` for a store error too.
async fn held_answer(
    client: &Client,
    room: &RoomId,
    event: &EventId,
    session: &str,
    sender: &UserId,
) -> policy::OwnDecryption {
    if let Some(kind) = cached(client, room, event).await {
        return own_of_kind(&kind);
    }
    let Some(sdk_room) = client.get_room(room) else {
        return policy::OwnDecryption::Unknown;
    };
    match sdk_room.get_encryption_info(session, sender).await {
        None => policy::OwnDecryption::Failed(policy::UtdReason::MissingSession),
        Some(_) => policy::OwnDecryption::Unknown,
    }
}

/// How the account's event cache holds `event`; `None` when it does not
/// hold it or cannot be read.
async fn cached(client: &Client, room: &RoomId, event: &EventId) -> Option<TimelineEventKind> {
    let cache = client.event_cache()?;
    let (room_cache, _handles) = cache.room(room).await.ok()?;
    let found = room_cache.find_event(event).await.ok()??;
    Some(found.kind)
}

/// Reads the own client again about each of the account's rows of
/// `events` (KS-44, KS-45): under an `OwnReadPermit` issued in the step
/// that starts the read, from the record's epoch at that start, and gives
/// the answer to `OwnRecord::answered`. A row with no permit is not read
/// and keeps what its record holds. A row `answered` asks for is then
/// asked of all its candidates.
async fn read_rows(seat: &Seat, client: &Client, events: &[OwnedEventId]) {
    let acct = seat.acct;
    read_rows_by(seat, events, |permit, raw| {
        read_own(acct, client, permit, raw)
    })
    .await;
}

/// [`read_rows`], with the own client's read given as `read`, which a test
/// replaces to act between the start of a read and its answer.
async fn read_rows_by<F, R>(seat: &Seat, events: &[OwnedEventId], mut read: F)
where
    F: FnMut(policy::OwnReadPermit, Raw<OriginalSyncRoomEncryptedEvent>) -> R,
    R: Future<Output = policy::OwnDecryption>,
{
    let mut asked = Vec::new();
    for event in events {
        let start = seat.pool.lock().begin_read(seat.acct, event);
        let Some((permit, raw, started)) = start else {
            continue;
        };
        let own = read(permit, raw).await;
        tracing::debug!(name: log_events::KEY_POOL_OWN_READ, permit = true, answer = answer_name(own));
        if seat.pool.answered(seat.acct, event, own, started) {
            asked.push(event.clone());
        }
    }
    for event in asked {
        ask_row(seat, &event, None).await;
    }
}

/// Reads the account's own client's answer for one of its rows, now, under
/// the permit the core issued: the permit must name this account and the
/// account must have the room. `Room::decrypt_event` decrypts afresh
/// (matrix-sdk 0.20.0 `room/mod.rs` L1956–1987), so a refusal for sender
/// trust that came with a key is read here, where the event cache keeps the
/// reason of its first attempt (Q371). An error, a store error among them
/// (matrix-sdk-crypto 0.20.0 `machine/mod.rs` L3462–3464), is no answer.
/// The push context is `None`; nothing is written to the account's event
/// cache, and the plaintext of a decryption is not kept.
#[expect(
    clippy::disallowed_methods,
    reason = "the requester's own read under an OwnReadPermit, the second sanctioned use of Room::decrypt_event (D114)"
)]
async fn read_own(
    acct: AcctId,
    client: &Client,
    permit: policy::OwnReadPermit,
    raw: Raw<OriginalSyncRoomEncryptedEvent>,
) -> policy::OwnDecryption {
    if permit.requester() != core_acct(acct) {
        return policy::OwnDecryption::Unknown;
    }
    let Ok(room_id) = RoomId::parse(permit.room().as_str()) else {
        return policy::OwnDecryption::Unknown;
    };
    let Some(room) = client.get_room(&room_id) else {
        return policy::OwnDecryption::Unknown;
    };
    match room.decrypt_event(&raw, None).await {
        Ok(event) => own_of_kind(&event.kind),
        Err(_no_answer) => policy::OwnDecryption::Unknown,
    }
}

/// A message that a reply answers, decrypted afresh by the account that
/// fetched it, in its own client, once a room key of its own came (D690):
/// matrix-sdk decrypts again only what its event cache holds, and a fetched
/// message is not in it. No other account has a part in it, so it takes no
/// permit. `None` while it cannot be decrypted.
#[expect(
    clippy::disallowed_methods,
    reason = "an account's own fetched message in its own client, the third sanctioned use of Room::decrypt_event (D690)"
)]
pub(crate) async fn read_quoted(
    room: &matrix_sdk::Room,
    raw: &Raw<OriginalSyncRoomEncryptedEvent>,
) -> Option<TimelineEvent> {
    room.decrypt_event(raw, None).await.ok()
}

/// Whether the account's own client holds a key of `session` in `room`, by
/// which `sender` wrote there, from its first message on or from a later one.
/// Asked before a message is decrypted that may well have none: the SDK logs
/// a warning for each that it tries in vain (D1432). Not held, too, where the
/// client's store cannot be read.
pub(crate) async fn holds_key(room: &matrix_sdk::Room, session: &str, sender: &UserId) -> bool {
    room.get_encryption_info(session, sender).await.is_some()
}

/// A message for the account's index of its own (D893): an old one that it
/// fetched, or one that waited there for its key, decrypted in its own client
/// with the keys it holds. No other account has a part in it, so it takes no
/// permit. `None` where the client's store cannot be read; what has no key is
/// answered as such. Whether the key is here is asked first ([`holds_key`]).
#[expect(
    clippy::disallowed_methods,
    reason = "an account's own fetched message in its own client, as read_quoted (D893)"
)]
pub(crate) async fn read_indexed(
    room: &matrix_sdk::Room,
    raw: &Raw<OriginalSyncRoomEncryptedEvent>,
) -> Option<TimelineEvent> {
    room.decrypt_event(raw, None).await.ok()
}

/// A state event of a room, decrypted by the account that has it, in its own
/// client (D1090). As for [`read_quoted`], no other account has a part in it.
/// `None` if the account's store failed; without the key the answer is the
/// event as it was.
#[expect(
    clippy::disallowed_methods,
    reason = "an account's own encrypted state in its own client, the fourth sanctioned use of Room::decrypt_event (D1090)"
)]
pub(crate) async fn read_own_state(
    room: &matrix_sdk::Room,
    raw: &Raw<OriginalSyncRoomEncryptedEvent>,
) -> Option<TimelineEvent> {
    room.decrypt_event(raw, None).await.ok()
}

/// The type of an encrypted event that the account's own search for messages
/// to delete read (D467), decrypted in its own client with the keys it
/// holds. No other account has a part in it, so it takes no permit. `None`
/// where it cannot be decrypted.
#[expect(
    clippy::disallowed_methods,
    reason = "an account's own fetched message in its own client, as read_quoted (D467)"
)]
pub(crate) async fn read_type(
    room: &matrix_sdk::Room,
    raw: &Raw<OriginalSyncRoomEncryptedEvent>,
) -> Option<String> {
    let event = room.decrypt_event(raw, None).await.ok()?;
    if event.kind.is_utd() {
        return None;
    }
    event.raw().get_field::<String>("type").ok().flatten()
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
            match ask.next(row.record.own(), row.held.result()) {
                policy::AskStep::Ended(end) => {
                    if end == policy::AskEnd::Exhausted {
                        tracing::debug!(name: log_events::KEY_POOL_UNANSWERED, asked);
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
        tracing::debug!(name: log_events::KEY_POOL_ANSWERED, answer = answer.name());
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

/// Records what `by` answered for the requester's row of `event`. A result
/// is recorded only when the core's `keeps_result`, asked with the row's
/// record as it is now, keeps it (KS-32); otherwise nothing is recorded and
/// the plaintext is dropped with the answer. A decryption is shown when the
/// core's `show_pooled` lets the requester show it, given the
/// `receive_from` both clients were built with, and hidden otherwise. Any
/// other answer, and a decryption by an account or for a requester that no
/// longer runs, records nothing.
fn settle(inner: &mut Inner, requester: AcctId, event: &EventId, by: AcctId, answer: Answer) {
    let Answer::Decrypted {
        content,
        reported,
        shield,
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
    let Some(own) = inner.row(requester, event).map(|row| row.record.own()) else {
        return;
    };
    let keep = inner
        .facts(requester)
        .is_some_and(|facts| policy::keeps_result(&facts, core_acct(by), own));
    if !keep {
        return;
    }
    let shown = policy::show_pooled(core_receive_from(mine), core_receive_from(theirs), reported);
    let Some(row) = inner.row_mut(requester, event) else {
        return;
    };
    row.held = if shown {
        Held::Shown {
            by,
            room,
            content,
            shield,
        }
    } else {
        Held::Hidden { by }
    };
    let room = row.room.clone();
    inner.notify(requester, &room);
    tracing::debug!(name: log_events::KEY_POOL_SETTLED, shown);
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
    reason = "a candidate's pooled decryption under a KeyPoolPermit, the first sanctioned use of Room::decrypt_event (D46)"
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
    if !holds_key(&room, session, sender).await {
        return Answer::NotHeld;
    }
    let Ok(decrypted) = room.decrypt_event(raw, None).await else {
        return Answer::Failed;
    };
    let TimelineEventKind::Decrypted(event) = &decrypted.kind else {
        return Answer::Failed;
    };
    Answer::Decrypted {
        content: PooledContent::of(decrypted.raw()),
        reported: reported(&event.encryption_info.verification_state),
        // The decrypting account's view of the sender, as matrix-sdk-ui
        // would shield its own row (accounts-and-crypto.md, Shields).
        shield: {
            let info = &event.encryption_info;
            let state = info.verification_state.to_shield_state_lax().into();
            let own = client.user_id() == Some(&**sender);
            rows::shield_of(own, info.forwarder.is_some(), state).0
        },
        room: keys.room(&room_id),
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

/// Follows the account's room-key stream (KS-27, KS-31, KS-43). For each
/// batch, in one step under the pool's lock: `reread_targets` names the
/// account's own rows the keys may change, which get `key_came` and
/// `keeps_result` and are read again under a permit; and `retry_targets`
/// names the waiting rows of the profile's other accounts to ask this
/// account for again. A lagged stream lost batches, so every own row is
/// named, and the rows to ask it for are those `retry_all` names. When the
/// stream ends it is no longer live, which is a lag if it changes whether
/// the account's own client may be read (KS-45).
async fn watch_keys(seat: Seat, keys: Option<BoxStream<'static, KeyBatch>>) {
    let Some(mut stream) = keys else {
        return;
    };
    while let Some(batch) = stream.next().await {
        let mut inner = seat.pool.lock();
        // A batch lost to a lag is `Err(Lagged)`.
        let (count, reads, targets) = if let Ok(keys) = batch {
            let core = core_keys(&keys);
            let reads = inner.reread(seat.acct, &core, false);
            (keys.len(), reads, inner.retry_targets(seat.acct, &core))
        } else {
            let reads = inner.reread(seat.acct, &[], true);
            (0, reads, inner.retry_all(seat.acct))
        };
        tracing::debug!(
            name: log_events::KEY_POOL_KEYS_RECEIVED,
            keys = count,
            retried = targets.len()
        );
        inner.send_retries(targets, Some(seat.acct));
        inner.send_reads(seat.acct, reads, Instant::now(), false);
    }
    seat.pool.keys_ended(seat.acct);
}

/// Spawns the seat's tasks, and the one that lends the account's downloads
/// (D1205), in the current span.
pub(crate) fn spawn(
    seat: &Seat,
    tasks: SeatTasks,
    acct: AcctId,
    client: &Client,
    backup_download: BackupDownload,
    keys: &Keys,
) -> Vec<tokio::task::JoinHandle<()>> {
    let (fetches, ends) = Fetches::new(backup_download.plan());
    vec![
        tokio::spawn(watch_keys(seat.clone(), tasks.keys).in_current_span()),
        tokio::spawn(asker(seat.clone(), client.clone(), fetches, tasks.asks).in_current_span()),
        tokio::spawn(fetcher(client.clone(), ends).in_current_span()),
        tokio::spawn(server(acct, client.clone(), keys.clone(), tasks.requests).in_current_span()),
        tokio::spawn(lender(client.clone(), tasks.files).in_current_span()),
    ]
}

#[cfg(test)]
impl Seat {
    /// Asks the account's open timelines to report every undecryptable
    /// item again, as the asker does after a read that a lag gave a permit
    /// (KS-45).
    pub(crate) fn report_again_now(&self) {
        let _sent = self.again.send(());
    }
}

#[cfg(test)]
mod fetch_tests;
#[cfg(test)]
pub(crate) mod live_tests;

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use futures_util::StreamExt as _;
    use futures_util::stream::BoxStream;
    use matrix_sdk::ruma::serde::Raw;
    use matrix_sdk::ruma::{
        OwnedEventId, OwnedRoomId, owned_event_id, owned_room_id, owned_user_id,
    };
    use tokio::sync::mpsc;
    use tokio::sync::mpsc::error::TryRecvError;
    use tokio::time::Instant;

    use super::{
        AcctId, Answer, Ask, Held, KeyBatch, KeyPool, Lagged, PooledContent, ReceiveFrom, Row,
        Seat, SeatTasks, ask_row, policy, read_rows_by, watch_keys,
    };
    use crate::account::rows::{RoomKey, SentAs};

    /// How long one awaited step may take before the test fails.
    const STEP: Duration = Duration::from_secs(30);

    /// A synthetic account.
    fn acct(n: u8) -> AcctId {
        AcctId::parse(&format!("acct-00000000-0000-4000-8000-0000000000{n:02x}")).unwrap()
    }

    /// The record of a row whose own client, read after the take, lacks
    /// its session.
    fn lacking() -> policy::OwnRecord {
        let record = policy::OwnRecord::taken();
        let started = record.epoch();
        record
            .answered(
                policy::OwnDecryption::Failed(policy::UtdReason::MissingSession),
                started,
            )
            .0
    }

    /// A row of `requester`, holding `held`, whose own client lacks its
    /// key; it waits when it holds nothing.
    fn row(requester: AcctId, event: OwnedEventId, held: Held) -> Row {
        Row {
            requester,
            room: owned_room_id!("!room:example.org"),
            event,
            session: "session".to_owned(),
            sender: owned_user_id!("@sender:example.org"),
            raw: Raw::from_json_string("{}".to_owned()).unwrap(),
            held,
            record: lacking(),
        }
    }

    /// A result `by` decrypted, shown.
    fn shown_by(by: AcctId) -> Held {
        Held::Shown {
            by,
            room: RoomKey(0),
            content: PooledContent::Other,
            shield: crate::account::rows::Shield::None,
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

    type Read = (Vec<OwnedEventId>, Instant, bool);
    type Reads = Vec<Read>;

    /// The reads of the own client waiting on a seat's asker: the rows,
    /// the instant of the account's turn, and whether the timelines then
    /// report again.
    fn reads(tasks: &mut SeatTasks) -> Reads {
        let mut out = Vec::new();
        loop {
            match tasks.asks.try_recv() {
                Ok(Ask::Read { events, due, again }) => out.push((events, due, again)),
                Ok(_) => {}
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => return out,
            }
        }
    }

    /// The next read of the own client that reaches a seat's asker, the
    /// other notes passed over.
    async fn next_read(tasks: &mut SeatTasks) -> Read {
        tokio::time::timeout(STEP, async {
            loop {
                match tasks.asks.recv().await {
                    Some(Ask::Read { events, due, again }) => return (events, due, again),
                    Some(_) => {}
                    None => panic!("the seat's asks closed"),
                }
            }
        })
        .await
        .expect("a read comes in time")
    }

    /// A room-key stream the test feeds.
    fn key_stream() -> (
        mpsc::UnboundedSender<KeyBatch>,
        BoxStream<'static, KeyBatch>,
    ) {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let stream = futures_util::stream::poll_fn(move |cx| rx.poll_recv(cx)).boxed();
        (tx, stream)
    }

    #[test]
    fn a_rejection_before_the_seat_is_kept_until_the_actor_stops() {
        let pool = KeyPool::new();
        let (a, b) = (acct(1), acct(2));
        pool.register(a, "p", 0);
        pool.register(b, "p", 1);
        pool.set_enabled("p", policy::EnabledRead::Value(true));
        let (_seat_b, _tasks_b) = pool
            .attach(b, ReceiveFrom::CrossSignedOrLegacy, false)
            .unwrap();

        // The session task reports a rejection before the seat is taken.
        pool.token_rejected(a);
        assert!(matches!(state(&pool, a), policy::ActorState::Stopped));
        let (seat_a, _tasks_a) = pool
            .attach(a, ReceiveFrom::CrossSignedOrLegacy, false)
            .unwrap();
        assert!(matches!(state(&pool, a), policy::ActorState::TokenRejected));
        let facts = pool.lock().facts(b).unwrap();
        assert_eq!(policy::candidates(&facts).len(), 0);

        // Only a stop clears it.
        seat_a.leave();
        assert!(matches!(state(&pool, a), policy::ActorState::Stopped));
        let (_seat_a, _tasks_a) = pool
            .attach(a, ReceiveFrom::CrossSignedOrLegacy, false)
            .unwrap();
        assert!(matches!(state(&pool, a), policy::ActorState::Running));
        let facts = pool.lock().facts(b).unwrap();
        assert_eq!(policy::candidates(&facts).len(), 1);
    }

    /// The accounts are asked in the order the user gives them (D941).
    #[test]
    fn a_moved_account_is_asked_at_its_new_place() {
        let pool = KeyPool::new();
        let (a, b, c) = (acct(1), acct(2), acct(3));
        pool.set_enabled("p", policy::EnabledRead::Value(true));
        let mut seats = Vec::new();
        for (one, order) in [(a, 0), (b, 1), (c, 2)] {
            pool.register(one, "p", order);
            let seat = pool.attach(one, ReceiveFrom::CrossSignedOrLegacy, false);
            seats.push(seat.unwrap());
        }
        let asked = || policy::candidates(&pool.lock().facts(a).unwrap());
        let before = asked();
        pool.reorder(b, 2);
        pool.reorder(c, 1);
        let mut after = asked();
        assert_eq!(after.len(), 2);
        after.reverse();
        assert_eq!(after, before);
    }

    #[test]
    fn a_stopped_requester_loses_exactly_its_own_rows() {
        let pool = KeyPool::new();
        let (a, b) = (acct(1), acct(2));
        pool.register(a, "p", 0);
        pool.register(b, "p", 1);
        pool.set_enabled("p", policy::EnabledRead::Value(true));
        let (seat_a, _tasks_a) = pool
            .attach(a, ReceiveFrom::CrossSignedOrLegacy, false)
            .unwrap();
        let (_seat_b, mut tasks_b) = pool
            .attach(b, ReceiveFrom::CrossSignedOrLegacy, false)
            .unwrap();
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
        let (_seat_a, _tasks_a) = pool
            .attach(a, ReceiveFrom::CrossSignedOrLegacy, false)
            .unwrap();
        let (_seat_b, mut tasks_b) = pool
            .attach(b, ReceiveFrom::CrossSignedOrLegacy, false)
            .unwrap();
        {
            let mut inner = pool.lock();
            inner.rows.push(row(b, owned_event_id!("$b1"), shown_by(a)));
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
        // No key stream: no own read can be had, so a turn is no lag.
        let (_seat_a, mut tasks_a) = pool
            .attach(a, ReceiveFrom::CrossSignedOrLegacy, false)
            .unwrap();
        let (_seat_c, mut tasks_c) = pool
            .attach(c, ReceiveFrom::CrossSignedOrLegacy, false)
            .unwrap();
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

    /// KS-45, the shell's lag rule: turning the pool on for a profile of
    /// two accounts whose key streams are live gives both a permit, which
    /// is a lag of each: every row they took loses its answer and result
    /// at once, and their own clients are read one account at a time, the
    /// first after a gap and the second at least the least gap, one second,
    /// after it (D11, TM-3, Q378), each then reporting its timelines again.
    /// A third account joining the profile is no lag: no row is read and no
    /// result dropped.
    #[test]
    fn a_turn_for_two_accounts_reads_them_one_at_a_time_and_a_third_is_no_lag() {
        let pool = KeyPool::new();
        let (a, b, c) = (acct(1), acct(2), acct(3));
        pool.register(a, "p", 0);
        pool.register(b, "p", 1);
        let (_seat_a, mut tasks_a) = pool
            .attach(a, ReceiveFrom::CrossSignedOrLegacy, true)
            .unwrap();
        let (_seat_b, mut tasks_b) = pool
            .attach(b, ReceiveFrom::CrossSignedOrLegacy, true)
            .unwrap();
        {
            let mut inner = pool.lock();
            inner.rows.push(row(a, owned_event_id!("$a1"), shown_by(b)));
            inner
                .rows
                .push(row(b, owned_event_id!("$b1"), Held::Nothing));
        }
        assert_eq!(reads(&mut tasks_a), Reads::new(), "off: nothing read");

        let start = Instant::now();
        pool.set_enabled("p", policy::EnabledRead::Value(true));
        {
            let inner = pool.lock();
            for row in &inner.rows {
                assert_eq!(
                    row.record.own(),
                    policy::OwnDecryption::Unknown,
                    "the lag leaves no answer known"
                );
                assert!(matches!(row.held, Held::Nothing), "and keeps no result");
            }
        }
        let (read_a, read_b) = (reads(&mut tasks_a), reads(&mut tasks_b));
        assert_eq!(read_a.len(), 1, "one read of A's rows");
        assert_eq!(read_b.len(), 1, "one read of B's rows");
        let (events_a, due_a, again_a) = read_a.into_iter().next().unwrap();
        let (events_b, due_b, again_b) = read_b.into_iter().next().unwrap();
        assert_eq!(events_a, [owned_event_id!("$a1")]);
        assert_eq!(events_b, [owned_event_id!("$b1")]);
        assert!(again_a && again_b, "both report their timelines again");
        assert!(
            due_a.max(due_b) - due_a.min(due_b) >= Duration::from_secs(1),
            "the two accounts' reads are at least the least gap apart"
        );
        assert!(
            due_a.min(due_b) >= start + Duration::from_secs(1),
            "the first account waits a gap too"
        );
        assert!(
            due_a.max(due_b) <= Instant::now() + Duration::from_secs(10),
            "within two gaps"
        );

        // A third account joining is no lag.
        {
            let mut inner = pool.lock();
            if let Some(row) = inner.rows.get_mut(0) {
                row.record = lacking();
                row.held = shown_by(b);
            }
        }
        pool.register(c, "p", 2);
        assert_eq!(reads(&mut tasks_a), Reads::new());
        assert_eq!(reads(&mut tasks_b), Reads::new());
        assert!(matches!(
            pool.lock().rows.first().unwrap().held,
            Held::Shown { .. }
        ));
    }

    /// KS-45: an account alone in its profile, or whose key stream is not
    /// live, cannot be read; the first other account registered gives it a
    /// permit, a lag whose reads go out at once.
    #[test]
    fn the_first_other_account_opens_the_own_read_and_the_stream_is_needed() {
        let pool = KeyPool::new();
        let (a, b, c) = (acct(1), acct(2), acct(3));
        pool.register(a, "p", 0);
        pool.set_enabled("p", policy::EnabledRead::Value(true));
        let (_seat_a, mut tasks_a) = pool
            .attach(a, ReceiveFrom::CrossSignedOrLegacy, true)
            .unwrap();
        pool.register(c, "q", 0);
        let (_seat_c, mut tasks_c) = pool
            .attach(c, ReceiveFrom::CrossSignedOrLegacy, false)
            .unwrap();
        assert_eq!(reads(&mut tasks_a), Reads::new(), "alone: no permit");

        pool.register(b, "p", 1);
        let read = reads(&mut tasks_a);
        assert_eq!(read.len(), 1, "B's registration gives A a permit: a lag");
        let (events, due, again) = read.into_iter().next().unwrap();
        assert_eq!((events, again), (Vec::new(), true));
        assert!(due <= Instant::now(), "one account alone reads at once");

        pool.register(acct(4), "q", 1);
        assert_eq!(
            reads(&mut tasks_c),
            Reads::new(),
            "no key stream: no permit, whoever joins"
        );
    }
    /// Every note waiting on a seat's asker, drained.
    fn drain(tasks: &mut SeatTasks) -> usize {
        let mut count = 0;
        while tasks.asks.try_recv().is_ok() {
            count += 1;
        }
        count
    }

    /// A pool of A and B in one profile, on, with A's key stream live and
    /// a row of A's that B decrypted and A shows; the notes the seats took
    /// are drained. With A's seat.
    fn a_shown_row_seated() -> (KeyPool, AcctId, AcctId, Seat, SeatTasks, SeatTasks) {
        let pool = KeyPool::new();
        let (a, b) = (acct(1), acct(2));
        pool.register(a, "p", 0);
        pool.register(b, "p", 1);
        pool.set_enabled("p", policy::EnabledRead::Value(true));
        let (seat_a, mut tasks_a) = pool
            .attach(a, ReceiveFrom::CrossSignedOrLegacy, true)
            .unwrap();
        let (_seat_b, mut tasks_b) = pool
            .attach(b, ReceiveFrom::CrossSignedOrLegacy, false)
            .unwrap();
        pool.lock()
            .rows
            .push(row(a, owned_event_id!("$a1"), shown_by(b)));
        drain(&mut tasks_a);
        drain(&mut tasks_b);
        (pool, a, b, seat_a, tasks_a, tasks_b)
    }

    /// [`a_shown_row_seated`] without the seat.
    fn a_shown_row() -> (KeyPool, AcctId, AcctId, SeatTasks, SeatTasks) {
        let (pool, a, b, _seat_a, tasks_a, tasks_b) = a_shown_row_seated();
        (pool, a, b, tasks_a, tasks_b)
    }

    /// The key of the rows [`row`] makes.
    fn the_key() -> Vec<(OwnedRoomId, String)> {
        vec![(owned_room_id!("!room:example.org"), "session".to_owned())]
    }

    /// KS-43, KS-44 (test c): a key A receives for a row while a read of
    /// A's own client about it is under way drops the row's result at
    /// once, and the read's answer, begun before the key, is not kept and
    /// starts no ask.
    #[test]
    fn a_read_begun_before_a_key_is_not_kept() {
        let (pool, a, _b, _tasks_a, _tasks_b) = a_shown_row();
        let event = owned_event_id!("$a1");
        let started = pool.lock().row(a, &event).unwrap().record.epoch();

        let keys = [policy::ReceivedKey {
            room: kyubi_core::ids::RoomId::parse("!room:example.org").unwrap(),
            session: "session".to_owned(),
        }];
        let reads = pool.lock().reread(a, &keys, false);
        assert_eq!(reads, std::slice::from_ref(&event), "the row is read again");
        assert!(
            matches!(pool.lock().row(a, &event).unwrap().held, Held::Nothing),
            "the result is dropped when the key comes"
        );

        let ask = pool.answered(
            a,
            &event,
            policy::OwnDecryption::Failed(policy::UtdReason::MissingSession),
            started,
        );
        assert!(!ask, "a read begun before the key starts no ask");
        assert_eq!(
            pool.lock().row(a, &event).unwrap().record.own(),
            policy::OwnDecryption::Unknown,
            "and its answer is not kept"
        );
    }

    /// KS-44, KS-32 (test d): once A's own client shows a pooled row as
    /// not undecryptable, redacted or decrypted, the pool keeps no result
    /// for it, so no plaintext, and the row no longer waits, so no
    /// account is asked for it again.
    #[test]
    fn a_row_the_own_client_shows_keeps_no_result_and_is_not_asked_again() {
        let (pool, a, b, mut tasks_a, _tasks_b) = a_shown_row();
        let event = owned_event_id!("$a1");

        pool.shown(a, &event);
        let inner = pool.lock();
        let row = inner.row(a, &event).unwrap();
        assert!(matches!(row.held, Held::Nothing), "no plaintext is kept");
        assert_eq!(row.record.own(), policy::OwnDecryption::Decrypted);
        assert!(!row.pending(), "the row does not wait");
        assert_eq!(inner.retry_all(b), Vec::new(), "B is not asked for it");
        drop(inner);
        assert_eq!(retries(&mut tasks_a), Retries::new());
    }

    /// KS-45 (test f): when A's room-key stream ends, A's own client may
    /// not be read any more, which is a lag of the stream: no row of A's
    /// keeps a result, its answer is not known, and nothing is read or
    /// asked.
    #[test]
    fn an_ended_key_stream_keeps_no_result_and_asks_nothing() {
        let (pool, a, _b, mut tasks_a, mut tasks_b) = a_shown_row();
        let event = owned_event_id!("$a1");

        pool.keys_ended(a);
        let inner = pool.lock();
        let row = inner.row(a, &event).unwrap();
        assert!(matches!(row.held, Held::Nothing), "no result is kept");
        assert_eq!(row.record.own(), policy::OwnDecryption::Unknown);
        drop(inner);
        assert_eq!(drain(&mut tasks_a), 0, "A reads and asks nothing");
        assert_eq!(drain(&mut tasks_b), 0, "B is asked nothing");
    }

    /// KS-43 (review answer, K-3): a batch of A's room-key stream that holds
    /// the key of a row A shows drops the row's result and its answer at
    /// once, and has A's own client read about it again; so does a lag of
    /// the stream. The watch of the stream runs as the actor runs it.
    #[tokio::test]
    async fn a_key_batch_drops_the_rows_result_and_has_it_read_again() {
        let (pool, a, b, seat_a, mut tasks_a, _tasks_b) = a_shown_row_seated();
        let event = owned_event_id!("$a1");
        let (keys, stream) = key_stream();
        let watch = tokio::spawn(watch_keys(seat_a, Some(stream)));

        let before = Instant::now();
        keys.send(Ok(the_key())).unwrap();
        let (events, due, again) = next_read(&mut tasks_a).await;
        assert_eq!(
            events,
            std::slice::from_ref(&event),
            "the row is read again"
        );
        assert!(!again, "a key is no lag: nothing reports again");
        assert!(due >= before && due <= Instant::now(), "read at once");
        {
            let inner = pool.lock();
            let row = inner.row(a, &event).unwrap();
            assert!(matches!(row.held, Held::Nothing), "the result goes");
            assert_eq!(row.record.own(), policy::OwnDecryption::Unknown);
        }

        // As it stood, then a lag of the stream.
        {
            let mut inner = pool.lock();
            let row = inner.row_mut(a, &event).unwrap();
            row.record = lacking();
            row.held = shown_by(b);
        }
        keys.send(Err(Lagged)).unwrap();
        let (events, _due, again) = next_read(&mut tasks_a).await;
        assert_eq!(
            events,
            std::slice::from_ref(&event),
            "a lag reads every own row"
        );
        assert!(!again);
        assert!(matches!(
            pool.lock().row(a, &event).unwrap().held,
            Held::Nothing
        ));

        // The stream ends: A may not be read any more.
        drop(keys);
        tokio::time::timeout(STEP, watch)
            .await
            .expect("the watch ends with its stream")
            .unwrap();
        assert!(pool.lock().begin_read(a, &event).is_none());
    }

    /// KS-44 (review answer, K-3): the epoch a read of A's own client is
    /// tagged with is the record's at the step that issues its permit. A
    /// key handled while the read is under way moves the record on, so the
    /// read's answer, begun before the key, is not kept and starts no ask.
    /// The read here is the test's: it handles the key, then answers that
    /// the session is missing.
    #[tokio::test]
    async fn a_key_handled_while_the_own_client_is_read_leaves_the_answer_unkept() {
        let (pool, a, _b, seat_a, _tasks_a, tasks_b) = a_shown_row_seated();
        // B's routes are closed, so an ask, were one made, would end.
        drop(tasks_b);
        let event = owned_event_id!("$a1");
        let keys = super::core_keys(&the_key());
        read_rows_by(&seat_a, std::slice::from_ref(&event), |_permit, _raw| {
            let reads = pool.lock().reread(a, &keys, false);
            assert_eq!(reads, std::slice::from_ref(&event));
            std::future::ready(policy::OwnDecryption::Failed(
                policy::UtdReason::MissingSession,
            ))
        })
        .await;
        assert_eq!(
            pool.lock().row(a, &event).unwrap().record.own(),
            policy::OwnDecryption::Unknown,
            "the answer of a read begun before the key is not kept"
        );
    }

    /// KS-32 (review answer, K-3): a candidate's decryption that arrives
    /// after A's own client has come to show the row, here between B's
    /// request and its answer, is not recorded: the pool keeps no
    /// plaintext for a row A's own client shows. The ask runs as the asker
    /// runs it, and the test answers for B.
    #[tokio::test]
    async fn a_decryption_settling_after_the_own_client_shows_the_row_is_not_kept() {
        let (pool, a, _b, seat_a, _tasks_a, mut tasks_b) = a_shown_row_seated();
        let event = owned_event_id!("$a1");
        pool.lock().row_mut(a, &event).unwrap().held = Held::Nothing;
        let asked = event.clone();
        let ask = tokio::spawn(async move { ask_row(&seat_a, &asked, None).await });

        let request = tokio::time::timeout(STEP, tasks_b.requests.recv())
            .await
            .expect("B is asked in time")
            .expect("B's seat is open");
        pool.shown(a, &event);
        let _answered = request.reply.send(Answer::Decrypted {
            content: PooledContent::Message {
                body: "pooled".to_owned(),
                sent_as: SentAs::Text,
                html: None,
            },
            reported: policy::Reported::Verified,
            shield: crate::account::rows::Shield::None,
            room: RoomKey(0),
        });
        tokio::time::timeout(STEP, ask)
            .await
            .expect("the ask ends")
            .unwrap();
        let inner = pool.lock();
        let row = inner.row(a, &event).unwrap();
        assert!(matches!(row.held, Held::Nothing), "no plaintext is kept");
        assert_eq!(row.record.own(), policy::OwnDecryption::Decrypted);
    }

    /// Bug B265: a sticker and a poll another account decrypted keep what
    /// the generic fallback draws a row from, and a poll's answer, which has
    /// no row in any timeline, does not get one.
    #[test]
    fn a_pooled_sticker_and_a_pooled_poll_keep_what_their_rows_show() {
        let event = |kind: &str, content: serde_json::Value| {
            Raw::<super::AnySyncTimelineEvent>::from_json_string(
                serde_json::json!({
                    "type": kind,
                    "event_id": "$e:example.org",
                    "sender": "@mallory:example.org",
                    "origin_server_ts": 1,
                    "content": content,
                })
                .to_string(),
            )
            .unwrap()
        };
        let sticker = event(
            "m.sticker",
            serde_json::json!({
                "body": "a fox", "url": "mxc://example.org/fox", "info": {},
            }),
        );
        let PooledContent::Dispatched { event_type, text } = PooledContent::of(&sticker) else {
            panic!("a sticker has a row");
        };
        assert_eq!(event_type, "m.sticker");
        assert_eq!(text.body.as_deref(), Some("a fox"));
        let poll = event(
            "org.matrix.msc3381.poll.start",
            serde_json::json!({
                "org.matrix.msc1767.text": "Tea?\n1. Yes",
                "org.matrix.msc3381.poll.start": {
                    "question": { "org.matrix.msc1767.text": "Tea?" },
                    "answers": [{ "id": "y", "org.matrix.msc1767.text": "Yes" }],
                },
            }),
        );
        let PooledContent::Dispatched { text, .. } = PooledContent::of(&poll) else {
            panic!("a poll has a row");
        };
        assert_eq!(text.text.len(), 1);
        let answer = event(
            "org.matrix.msc3381.poll.response",
            serde_json::json!({
                "m.relates_to": { "rel_type": "m.reference", "event_id": "$p:example.org" },
                "org.matrix.msc3381.poll.response": { "answers": ["y"] },
            }),
        );
        assert_eq!(PooledContent::of(&answer), PooledContent::Other);
    }

    /// A message another account decrypted keeps its formatted body, or a
    /// file its formatted caption: without it a spoiler shows in the clear.
    #[test]
    fn a_pooled_message_keeps_what_hides_its_spoiler() {
        let html = "the end: <span data-mx-spoiler>secret</span>";
        let shown = |content: serde_json::Value| {
            PooledContent::of(
                &Raw::<super::AnySyncTimelineEvent>::from_json_string(
                    serde_json::json!({
                        "type": "m.room.message",
                        "event_id": "$e:example.org",
                        "sender": "@mallory:example.org",
                        "origin_server_ts": 1,
                        "content": content,
                    })
                    .to_string(),
                )
                .unwrap(),
            )
        };
        let hides = PooledContent::Message {
            body: "the end: secret".to_owned(),
            sent_as: SentAs::Text,
            html: Some(std::sync::Arc::from(html)),
        };
        let mut content = serde_json::json!({
            "msgtype": "m.text", "body": "the end: secret",
            "format": "org.matrix.custom.html", "formatted_body": html,
        });
        assert_eq!(shown(content.clone()), hides);
        content["msgtype"] = "m.file".into();
        content["filename"] = "fox.txt".into();
        content["url"] = "mxc://example.org/fox".into();
        assert_eq!(shown(content), hides);
        // An edit whose sender formatted its new content alone.
        let edit = serde_json::json!({
            "msgtype": "m.text", "body": "the end: secret",
            "m.new_content": {
                "msgtype": "m.text", "body": "the end: secret",
                "format": "org.matrix.custom.html", "formatted_body": html,
            },
            "m.relates_to": { "rel_type": "m.replace", "event_id": "$o:example.org" },
        });
        assert_eq!(shown(edit), hides);
        let plain = serde_json::json!({ "msgtype": "m.text", "body": "hello" });
        let PooledContent::Message { html, .. } = shown(plain) else {
            panic!("a message has a row");
        };
        assert_eq!(html, None);
    }

    /// KS-32 (audit K-1): a candidate's decryption that arrives after the
    /// user turned the pool off is not recorded, so nothing of it shows.
    #[tokio::test]
    async fn a_decryption_settling_after_the_pool_is_turned_off_is_not_kept() {
        let (pool, a, _b, seat_a, _tasks_a, mut tasks_b) = a_shown_row_seated();
        let event = owned_event_id!("$a1");
        pool.lock().row_mut(a, &event).unwrap().held = Held::Nothing;
        let asked = event.clone();
        let ask = tokio::spawn(async move { ask_row(&seat_a, &asked, None).await });
        let request = tokio::time::timeout(STEP, tasks_b.requests.recv())
            .await
            .expect("B is asked in time")
            .expect("B's seat is open");
        pool.set_enabled("p", policy::EnabledRead::Value(false));
        let _answered = request.reply.send(Answer::Decrypted {
            content: PooledContent::Message {
                body: "pooled".to_owned(),
                sent_as: SentAs::Text,
                html: None,
            },
            reported: policy::Reported::Verified,
            shield: crate::account::rows::Shield::None,
            room: RoomKey(0),
        });
        tokio::time::timeout(STEP, ask)
            .await
            .expect("the ask ends")
            .unwrap();
        assert!(matches!(
            pool.lock().row(a, &event).unwrap().held,
            Held::Nothing
        ));
    }

    /// KS-45 (review answer): forgetting the last other account of A's
    /// profile takes A's permit away, a lag: A's row loses its answer, and
    /// nothing is read while A has no permit. Registering an account again
    /// gives it back, and A's row is read at once.
    #[test]
    fn forgetting_the_last_profile_mate_is_a_lag_and_a_new_one_reads_again() {
        let pool = KeyPool::new();
        let (a, b) = (acct(1), acct(2));
        pool.register(a, "p", 0);
        pool.register(b, "p", 1);
        pool.set_enabled("p", policy::EnabledRead::Value(true));
        let (_seat_a, mut tasks_a) = pool
            .attach(a, ReceiveFrom::CrossSignedOrLegacy, true)
            .unwrap();
        pool.lock()
            .rows
            .push(row(a, owned_event_id!("$a1"), Held::Nothing));
        drain(&mut tasks_a);

        pool.forget(b);
        assert_eq!(
            pool.lock().rows.first().unwrap().record.own(),
            policy::OwnDecryption::Unknown,
            "the lag leaves no answer known"
        );
        assert_eq!(reads(&mut tasks_a), Reads::new(), "no permit: nothing read");

        pool.register(b, "p", 1);
        let read = reads(&mut tasks_a);
        assert_eq!(read.len(), 1);
        let (events, due, again) = read.into_iter().next().unwrap();
        assert_eq!(events, [owned_event_id!("$a1")]);
        assert!(again, "and the timelines report again");
        assert!(due <= Instant::now());
    }

    /// D11 (review answer): one read of the settings that turns the pool on
    /// for two profiles at once opens four accounts' own reads on one
    /// schedule: no two turns are less than the least gap apart, which two
    /// schedules started in the same instant would not keep.
    #[test]
    fn turning_two_profiles_on_at_once_reads_all_their_accounts_on_one_schedule() {
        let pool = KeyPool::new();
        let accounts = [
            (acct(1), "p"),
            (acct(2), "p"),
            (acct(3), "q"),
            (acct(4), "q"),
        ];
        let mut tasks = Vec::new();
        for (order, (account, profile)) in (0u32..).zip(accounts) {
            pool.register(account, profile, order);
        }
        for (account, _) in accounts {
            let (_seat, account_tasks) = pool
                .attach(account, ReceiveFrom::CrossSignedOrLegacy, true)
                .unwrap();
            tasks.push(account_tasks);
        }
        let start = Instant::now();
        pool.set_enabled_all(&[
            ("p", policy::EnabledRead::Value(true)),
            ("q", policy::EnabledRead::Value(true)),
        ]);
        let mut dues: Vec<Instant> = tasks
            .iter_mut()
            .map(|t| {
                let read = reads(t);
                assert_eq!(read.len(), 1, "one read of each account");
                read.first().unwrap().1
            })
            .collect();
        dues.sort_unstable();
        assert!(dues.first().unwrap() >= &(start + Duration::from_secs(1)));
        for pair in dues.windows(2) {
            assert!(
                pair[1] - pair[0] >= Duration::from_secs(1),
                "turns at least the least gap apart"
            );
        }
        assert!(dues.last().unwrap() <= &(Instant::now() + Duration::from_secs(20)));
    }
}
