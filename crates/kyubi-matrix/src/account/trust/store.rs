// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The store that stands between matrix-sdk and an account's key store
//! (D1415). Everything goes through unchanged. On the way it notes how a
//! private master key came (D1417), and tells [`super::watch`] what to look
//! at again.
//!
//! **Before the write.** What is known of a private key is written before the
//! key itself: a crash between the two leaves a note of a key that isn't
//! there, and never a key that nothing is noted of, which the next look would
//! take for one that was always there.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex as Lock, MutexGuard, PoisonError};

use async_trait::async_trait;
use kyubi_core::own_master::{Arrival, Held, Key, came};
use matrix_sdk::SqliteCryptoStore;
use matrix_sdk::ruma::events::secret::request::SecretName;
use matrix_sdk::ruma::{DeviceId, OwnedDeviceId, OwnedUserId, RoomId, TransactionId, UserId};
use matrix_sdk_base::cross_process_lock::CrossProcessLockGeneration;
use matrix_sdk_base::crypto::olm::SenderDataType;
use matrix_sdk_base::crypto::olm::{
    InboundGroupSession, OlmMessageHash, OutboundGroupSession, PrivateCrossSigningIdentity,
    SenderData, Session,
};
use matrix_sdk_base::crypto::store::types::{
    BackupKeys, Changes, DehydratedDeviceKey, PendingChanges, RoomKeyCounts, RoomKeyWithheldEntry,
    RoomPendingKeyBundleDetails, RoomSettings, StoredRoomKeyBundleData, TrackedUser,
};
use matrix_sdk_base::crypto::store::{CryptoStore, GossipRequest, SecretInfo};
use matrix_sdk_base::crypto::vodozemac::Curve25519PublicKey;
use matrix_sdk_base::crypto::{Account, DeviceData, UserIdentityData};
use tokio::sync::{Mutex, mpsc};
use zeroize::Zeroizing;

use super::super::backup_rooms::BackupRooms;
use super::record::{Record, StoredHeld};
use super::signed::signs_as;
use crate::fault::{self, Cause};
use crate::log_events;
use crate::storage::StoreKey;
use crate::storage::sealed::{Purpose, open, seal};

/// Why the record could not be read or written.
type Failure = Box<dyn std::error::Error + Send + Sync>;

type Result<T, E = <SqliteCryptoStore as CryptoStore>::Error> = std::result::Result<T, E>;

/// The key-store key of the record. It names no identifier, and not the
/// client.
const RECORD_KEY: &str = "identity.evidence.v1";

/// What may have another answer since something was stored or read.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) enum Look {
    /// The account's own identity, and all that hangs from it.
    Own,
    /// A person's identity and their devices.
    Person(OwnedUserId),
    /// The devices of a person, which matrix-sdk reads before it gives them a
    /// room key.
    Devices(OwnedUserId),
    /// The key backup.
    Backup,
    /// Who sent a room key.
    Sender(Box<SessionSender>),
}

/// What matrix-sdk says of who sent a room key.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct SessionSender {
    pub(super) user: OwnedUserId,
    pub(super) signing: [u8; 32],
    pub(super) agreement: [u8; 32],
    pub(super) first_hand: bool,
    pub(super) verified: bool,
}

impl SessionSender {
    /// What is to be looked at of `session`, where matrix-sdk names a sender.
    fn of(session: &InboundGroupSession) -> Option<Self> {
        let (known, verified) = match &session.sender_data {
            SenderData::SenderVerified(known) => (known, true),
            SenderData::SenderUnverified(known) | SenderData::VerificationViolation(known) => {
                (known, false)
            }
            _ => return None,
        };
        let signing = session
            .signing_keys()
            .iter()
            .find_map(|(_, key)| key.ed25519())?;
        Some(Self {
            user: known.user_id.clone(),
            signing: *signing.as_bytes(),
            agreement: session.sender_key().to_bytes(),
            first_hand: !session.has_been_imported() && session.forwarder_data.is_none(),
            verified,
        })
    }
}

/// What the store remembers while the account runs.
#[derive(Default)]
struct Noted {
    /// The record, none as long as it could not be read.
    record: Option<Record>,
    /// Whether the record is stored as it is here.
    stored: bool,
    /// The key that the recovery key opened, while the recovery runs.
    opened: Option<Key>,
    /// Whether a private key was stored while there was no record to note it
    /// in: what is here then is no find of a first look.
    missed: bool,
    /// Whether the log has it that the record could not be read.
    said: bool,
}

/// The account's key store with Kyubi's record beside it.
pub struct TrustStore {
    inner: SqliteCryptoStore,
    key: StoreKey,
    noted: Mutex<Noted>,
    /// Whose devices were told since they last changed.
    told: Lock<HashSet<OwnedUserId>>,
    looks: mpsc::UnboundedSender<Look>,
    /// Taken by the one who looks.
    looking: Lock<Option<mpsc::UnboundedReceiver<Look>>>,
    /// Which rooms' keys it gives for the key backup (D1421).
    backup_rooms: BackupRooms,
}

impl std::fmt::Debug for TrustStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrustStore").finish_non_exhaustive()
    }
}

/// Says in the log that the record could not be read or written.
pub(super) fn failed(step: &'static str, error: &(dyn std::error::Error + 'static)) {
    let Cause { why, status, code } = fault::cause(error);
    tracing::warn!(name: log_events::ACCOUNT_TRUST_FAILED, step, why, status, code);
}

impl TrustStore {
    /// Stands before `inner`, whose custom values are sealed under `key`.
    pub(crate) fn new(inner: SqliteCryptoStore, key: StoreKey) -> Self {
        let (looks, looking) = mpsc::unbounded_channel();
        Self {
            inner,
            key,
            noted: Mutex::default(),
            told: Lock::default(),
            looks,
            looking: Lock::new(Some(looking)),
            backup_rooms: BackupRooms::default(),
        }
    }

    /// What decides which rooms' keys go to the key backup; the account's
    /// actor answers it.
    pub(in crate::account) fn backup_rooms(&self) -> &BackupRooms {
        &self.backup_rooms
    }

    /// The store matrix-sdk's answers come from, for a look that starts no
    /// other.
    pub(super) fn inner(&self) -> &SqliteCryptoStore {
        &self.inner
    }

    /// Begins anew with what is stored, as after a restart.
    #[cfg(test)]
    pub(super) async fn forget(&self) {
        *self.noted.lock().await = Noted::default();
    }

    /// What to look at, for the one who asks first.
    pub(super) fn looks(&self) -> Option<mpsc::UnboundedReceiver<Look>> {
        lock(&self.looking).take()
    }

    /// Has `look` looked at.
    pub(super) fn ask(&self, look: Look) {
        // Nobody listens once the account has stopped.
        let _sent = self.looks.send(look);
    }

    /// The record as it is now, none where it could not be read.
    pub(super) async fn record(&self) -> Option<Record> {
        let mut noted = self.noted.lock().await;
        self.read(&mut noted).await;
        noted.record.clone()
    }

    /// Changes the record and stores it, if that changed anything or an
    /// earlier write failed; says whether it is stored now. One that could not
    /// be read is left as it is.
    pub(super) async fn change(&self, change: impl FnOnce(&mut Record) + Send) -> bool {
        let mut noted = self.noted.lock().await;
        self.read(&mut noted).await;
        self.change_in(&mut noted, change).await
    }

    async fn change_in(&self, noted: &mut Noted, change: impl FnOnce(&mut Record) + Send) -> bool {
        let Some(record) = &mut noted.record else {
            return false;
        };
        let before = record.clone();
        change(record);
        // Said before the write, which may be given up half-way.
        noted.stored &= *record == before;
        if !noted.stored {
            noted.stored = self.write(record).await;
        }
        noted.stored
    }

    /// Notes what the user's recovery key opened, from before the recovery
    /// until [`Self::recovered`]. Where the private key is here already, it is
    /// the recovered one from now on (OI-6).
    pub(super) async fn opened(&self, master: Option<Key>, backup: Option<Key>) {
        let mut noted = self.noted.lock().await;
        self.read(&mut noted).await;
        noted.opened = master;
        self.change_in(&mut noted, |record| {
            if let Some(backup) = backup {
                record.backup = Some(backup.into());
            }
            let gives = record.held.map(|held| Held::from(held).gives);
            record.held = note(record.held, gives, master, false, false);
        })
        .await;
    }

    /// The recovery is over, however it ended.
    pub(in crate::account) async fn recovered(&self) {
        self.noted.lock().await.opened = None;
        self.ask(Look::Own);
        self.ask(Look::Backup);
    }

    /// Reads what is noted from the store, until that went well once. Without
    /// a record this is Kyubi's first look at the account: the private master
    /// key that is here counts as found (D1417), and a record is written
    /// whatever there is. One that can't be written is kept here, and written
    /// with the next change.
    async fn read(&self, noted: &mut Noted) {
        if noted.record.is_some() {
            return;
        }
        match self.read_or_begin(noted.missed).await {
            Ok((record, as_stored)) => {
                noted.stored = as_stored || self.write(&record).await;
                noted.record = Some(record);
            }
            Err((step, error)) => {
                if !std::mem::replace(&mut noted.said, true) {
                    failed(step, &*error);
                }
            }
        }
    }

    /// The record, and whether it is stored as it is.
    async fn read_or_begin(
        &self,
        missed: bool,
    ) -> std::result::Result<(Record, bool), (&'static str, Failure)> {
        let sealed = self.inner.get_custom_value(RECORD_KEY).await;
        let sealed = sealed.map_err(|error| ("read", error.into()))?;
        let none = sealed.is_none();
        // One that doesn't open is no word that Kyubi never looked.
        let before = match sealed {
            None => Record::default(),
            Some(sealed) => self
                .opened_record(&sealed)
                .map_err(|error| ("read", error))?,
        };
        let private = self.inner.load_identity().await;
        let private = private.map_err(|error| ("first_look", error.into()))?;
        let gives = gives(private.as_ref()).await;
        // A key that is here and was not noted, since a write failed, is one
        // nobody knows the way of.
        let mut record = before.clone();
        record.held = note(record.held, gives, None, none && !missed, false);
        let as_stored = !none && record == before;
        Ok((record, as_stored))
    }

    fn opened_record(&self, sealed: &[u8]) -> std::result::Result<Record, Failure> {
        let json = open(self.key.as_bytes(), Purpose::TrustRecord, sealed)?;
        Ok(serde_json::from_slice(&json)?)
    }

    async fn write(&self, record: &Record) -> bool {
        let sealed = serde_json::to_vec(record)
            .map_err(Failure::from)
            .and_then(|json| Ok(seal(self.key.as_bytes(), Purpose::TrustRecord, &json)?));
        let written = match sealed {
            Ok(sealed) => self
                .inner
                .set_custom_value(RECORD_KEY, sealed)
                .await
                .map_err(Failure::from),
            Err(error) => Err(error),
        };
        if let Err(error) = &written {
            failed("write", &**error);
        }
        written.is_ok()
    }

    /// Notes how the private master key in `private`, about to be stored,
    /// came.
    async fn note_private(&self, private: &PrivateCrossSigningIdentity, with_identity: bool) {
        let gives = gives(Some(private)).await;
        let mut noted = self.noted.lock().await;
        self.read(&mut noted).await;
        noted.missed |= noted.record.is_none();
        let opened = noted.opened;
        self.change_in(&mut noted, |record| {
            record.held = note(record.held, gives, opened, false, with_identity);
        })
        .await;
    }

    /// Stores a record that could not be stored before the private key it
    /// tells of was, since a key without a note would count as found at the
    /// next start.
    async fn catch_up(&self) {
        self.change(|_| {}).await;
    }

    /// Tells the looks for what was just stored.
    fn tell(&self, looks: Vec<Look>) {
        for look in looks {
            if let Look::Person(user) = &look {
                lock(&self.told).remove(user);
            }
            self.ask(look);
        }
    }

    fn tell_sessions(&self, senders: HashSet<SessionSender>) {
        for sender in senders {
            self.ask(Look::Sender(Box::new(sender)));
        }
    }
}

fn lock<T>(held: &Lock<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The public key that the private master key gives, by Kyubi's library.
async fn gives(private: Option<&PrivateCrossSigningIdentity>) -> Option<Key> {
    let secret = private?
        .export_secret(&SecretName::CrossSigningMasterKey)
        .await?;
    signs_as(&Zeroizing::new(secret))
}

/// What is to be noted of the private master key that gives `gives`.
fn note(
    known: Option<StoredHeld>,
    gives: Option<Key>,
    opened: Option<Key>,
    first_look: bool,
    with_identity: bool,
) -> Option<StoredHeld> {
    let gives = gives?;
    let came = came(Arrival {
        gives,
        opened,
        known: known.map(Into::into),
        first_look,
        with_identity,
    });
    Some(Held { gives, came }.into())
}

/// What has to be looked at once `changes` are stored.
fn looks_of(changes: &Changes) -> Vec<Look> {
    let mut looks = Vec::new();
    let mut people = HashSet::new();
    if changes.private_identity.is_some() {
        looks.push(Look::Own);
    }
    if changes.backup_decryption_key.is_some() || changes.backup_version.is_some() {
        looks.push(Look::Backup);
    }
    let identities = &changes.identities;
    for identity in identities.new.iter().chain(&identities.changed) {
        people.insert(identity.user_id());
        if identity.own().is_some() {
            looks.push(Look::Own);
        }
    }
    // matrix-sdk marks the own identity as verified while it stores it as
    // unchanged.
    if identities.unchanged.iter().any(|one| one.own().is_some()) {
        looks.push(Look::Own);
    }
    for device in changes.devices.new.iter().chain(&changes.devices.changed) {
        people.insert(device.user_id());
    }
    looks.extend(people.into_iter().map(|user| Look::Person(user.to_owned())));
    looks
}

fn senders_of(sessions: &[InboundGroupSession]) -> HashSet<SessionSender> {
    sessions.iter().filter_map(SessionSender::of).collect()
}

#[async_trait]
impl CryptoStore for TrustStore {
    type Error = <SqliteCryptoStore as CryptoStore>::Error;

    async fn load_account(&self) -> Result<Option<Account>> {
        let account = self.inner.load_account().await?;
        // The first look, if there was none: the private keys can be read
        // once the account is, and nothing has been stored since.
        self.read(&mut *self.noted.lock().await).await;
        Ok(account)
    }

    async fn load_identity(&self) -> Result<Option<PrivateCrossSigningIdentity>> {
        self.inner.load_identity().await
    }

    async fn save_changes(&self, changes: Changes) -> Result<()> {
        let private = changes.private_identity.is_some();
        if let Some(private) = &changes.private_identity {
            // matrix-sdk stores an identity as a new one where it has just
            // made it, and as a changed one in a recovery and after a key
            // query, which say nothing of how the key came.
            let made = changes.identities.new.iter();
            let made = made.into_iter().any(|one| one.own().is_some());
            self.note_private(private, made).await;
        }
        let looks = looks_of(&changes);
        let senders = senders_of(&changes.inbound_group_sessions);
        let keys = !changes.inbound_group_sessions.is_empty();
        let saved = self.inner.save_changes(changes).await;
        // Told also where it failed: a part may have been saved.
        if keys {
            self.backup_rooms.keys_changed();
        }
        saved?;
        if private {
            self.catch_up().await;
        }
        self.tell(looks);
        self.tell_sessions(senders);
        Ok(())
    }

    async fn save_pending_changes(&self, changes: PendingChanges) -> Result<()> {
        self.inner.save_pending_changes(changes).await
    }

    async fn save_inbound_group_sessions(
        &self,
        sessions: Vec<InboundGroupSession>,
        backed_up_to_version: Option<&str>,
    ) -> Result<()> {
        let senders = senders_of(&sessions);
        let saved = self
            .inner
            .save_inbound_group_sessions(sessions, backed_up_to_version)
            .await;
        self.backup_rooms.keys_changed();
        saved?;
        self.tell_sessions(senders);
        Ok(())
    }

    async fn get_user_devices(
        &self,
        user_id: &UserId,
    ) -> Result<HashMap<OwnedDeviceId, DeviceData>> {
        let devices = self.inner.get_user_devices(user_id).await?;
        if !devices.is_empty() && lock(&self.told).insert(user_id.to_owned()) {
            self.ask(Look::Devices(user_id.to_owned()));
        }
        Ok(devices)
    }

    async fn get_sessions(&self, sender_key: &str) -> Result<Option<Vec<Session>>> {
        self.inner.get_sessions(sender_key).await
    }

    async fn get_inbound_group_session(
        &self,
        room_id: &RoomId,
        session_id: &str,
    ) -> Result<Option<InboundGroupSession>> {
        self.inner
            .get_inbound_group_session(room_id, session_id)
            .await
    }

    async fn get_withheld_info(
        &self,
        room_id: &RoomId,
        session_id: &str,
    ) -> Result<Option<RoomKeyWithheldEntry>> {
        self.inner.get_withheld_info(room_id, session_id).await
    }

    async fn get_withheld_sessions_by_room_id(
        &self,
        room_id: &RoomId,
    ) -> Result<Vec<RoomKeyWithheldEntry>> {
        self.inner.get_withheld_sessions_by_room_id(room_id).await
    }

    async fn get_inbound_group_sessions(&self) -> Result<Vec<InboundGroupSession>> {
        self.inner.get_inbound_group_sessions().await
    }

    async fn inbound_group_session_counts(
        &self,
        backup_version: Option<&str>,
    ) -> Result<RoomKeyCounts> {
        self.inner
            .inbound_group_session_counts(backup_version)
            .await
    }

    async fn get_inbound_group_sessions_by_room_id(
        &self,
        room_id: &RoomId,
    ) -> Result<Vec<InboundGroupSession>> {
        self.inner
            .get_inbound_group_sessions_by_room_id(room_id)
            .await
    }

    async fn get_inbound_group_sessions_for_device_batch(
        &self,
        curve_key: Curve25519PublicKey,
        sender_data_type: SenderDataType,
        after_session_id: Option<String>,
        limit: usize,
    ) -> Result<Vec<InboundGroupSession>> {
        self.inner
            .get_inbound_group_sessions_for_device_batch(
                curve_key,
                sender_data_type,
                after_session_id,
                limit,
            )
            .await
    }

    async fn inbound_group_sessions_for_backup(
        &self,
        backup_version: &str,
        limit: usize,
    ) -> Result<Vec<InboundGroupSession>> {
        self.backup_rooms
            .next(&self.inner, backup_version, limit)
            .await
    }

    async fn mark_inbound_group_sessions_as_backed_up(
        &self,
        backup_version: &str,
        room_and_session_ids: &[(&RoomId, &str)],
    ) -> Result<()> {
        self.inner
            .mark_inbound_group_sessions_as_backed_up(backup_version, room_and_session_ids)
            .await
    }

    async fn reset_backup_state(&self) -> Result<()> {
        let reset = self.inner.reset_backup_state().await;
        self.backup_rooms.keys_changed();
        reset
    }

    async fn load_backup_keys(&self) -> Result<BackupKeys> {
        self.inner.load_backup_keys().await
    }

    async fn load_dehydrated_device_pickle_key(&self) -> Result<Option<DehydratedDeviceKey>> {
        self.inner.load_dehydrated_device_pickle_key().await
    }

    async fn delete_dehydrated_device_pickle_key(&self) -> Result<()> {
        self.inner.delete_dehydrated_device_pickle_key().await
    }

    async fn get_outbound_group_session(
        &self,
        room_id: &RoomId,
    ) -> Result<Option<OutboundGroupSession>> {
        self.inner.get_outbound_group_session(room_id).await
    }

    async fn load_tracked_users(&self) -> Result<Vec<TrackedUser>> {
        self.inner.load_tracked_users().await
    }

    async fn save_tracked_users(&self, users: &[(&UserId, bool)]) -> Result<()> {
        self.inner.save_tracked_users(users).await
    }

    async fn get_device(
        &self,
        user_id: &UserId,
        device_id: &DeviceId,
    ) -> Result<Option<DeviceData>> {
        self.inner.get_device(user_id, device_id).await
    }

    async fn get_own_device(&self) -> Result<DeviceData> {
        self.inner.get_own_device().await
    }

    async fn get_user_identity(&self, user_id: &UserId) -> Result<Option<UserIdentityData>> {
        self.inner.get_user_identity(user_id).await
    }

    async fn is_message_known(&self, message_hash: &OlmMessageHash) -> Result<bool> {
        self.inner.is_message_known(message_hash).await
    }

    async fn get_outgoing_secret_requests(
        &self,
        request_id: &TransactionId,
    ) -> Result<Option<GossipRequest>> {
        self.inner.get_outgoing_secret_requests(request_id).await
    }

    async fn get_secret_request_by_info(
        &self,
        secret_info: &SecretInfo,
    ) -> Result<Option<GossipRequest>> {
        self.inner.get_secret_request_by_info(secret_info).await
    }

    async fn get_unsent_secret_requests(&self) -> Result<Vec<GossipRequest>> {
        self.inner.get_unsent_secret_requests().await
    }

    async fn delete_outgoing_secret_requests(&self, request_id: &TransactionId) -> Result<()> {
        self.inner.delete_outgoing_secret_requests(request_id).await
    }

    async fn get_secrets_from_inbox(
        &self,
        secret_name: &SecretName,
    ) -> Result<Vec<Zeroizing<String>>> {
        self.inner.get_secrets_from_inbox(secret_name).await
    }

    async fn delete_secrets_from_inbox(&self, secret_name: &SecretName) -> Result<()> {
        self.inner.delete_secrets_from_inbox(secret_name).await
    }

    async fn get_room_settings(&self, room_id: &RoomId) -> Result<Option<RoomSettings>> {
        self.inner.get_room_settings(room_id).await
    }

    async fn get_received_room_key_bundle_data(
        &self,
        room_id: &RoomId,
        user_id: &UserId,
    ) -> Result<Option<StoredRoomKeyBundleData>> {
        self.inner
            .get_received_room_key_bundle_data(room_id, user_id)
            .await
    }

    async fn get_pending_key_bundle_details_for_room(
        &self,
        room_id: &RoomId,
    ) -> Result<Option<RoomPendingKeyBundleDetails>> {
        self.inner
            .get_pending_key_bundle_details_for_room(room_id)
            .await
    }

    async fn get_all_rooms_pending_key_bundles(&self) -> Result<Vec<RoomPendingKeyBundleDetails>> {
        self.inner.get_all_rooms_pending_key_bundles().await
    }

    async fn has_downloaded_all_room_keys(&self, room_id: &RoomId) -> Result<bool> {
        self.inner.has_downloaded_all_room_keys(room_id).await
    }

    async fn get_custom_value(&self, key: &str) -> Result<Option<Vec<u8>>> {
        self.inner.get_custom_value(key).await
    }

    async fn set_custom_value(&self, key: &str, value: Vec<u8>) -> Result<()> {
        self.inner.set_custom_value(key, value).await
    }

    async fn remove_custom_value(&self, key: &str) -> Result<()> {
        self.inner.remove_custom_value(key).await
    }

    async fn try_take_leased_lock(
        &self,
        lease_duration_ms: u32,
        key: &str,
        holder: &str,
    ) -> Result<Option<CrossProcessLockGeneration>> {
        self.inner
            .try_take_leased_lock(lease_duration_ms, key, holder)
            .await
    }

    async fn next_batch_token(&self) -> Result<Option<String>> {
        self.inner.next_batch_token().await
    }

    async fn delete_next_batch_token(&self) -> Result<()> {
        self.inner.delete_next_batch_token().await
    }

    async fn close(&self) -> Result<()> {
        self.inner.close().await
    }

    async fn reopen(&self) -> Result<()> {
        self.inner.reopen().await
    }

    async fn get_size(&self) -> Result<Option<usize>> {
        self.inner.get_size().await
    }
}
