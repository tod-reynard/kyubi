// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Giving a room's older messages to somebody already in it, and taking
//! those that somebody offers (D1100 to D1103;
//! [accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md#sharing-history-with-somebody-already-in-the-room);
//! inventory rows 31 to 36, 87 and 88).
//!
//! What goes is a bundle of room keys as MSC4268 has it, the one the SDK
//! sends on an invitation. The core decides, in
//! `kyubi_core::history_share`: whether anything goes and what is asked
//! first (`share_history`), which sessions (`session_goes`) and which
//! devices (`SharePermit::device_gets`). This file reads the facts, asks
//! the homeserver and carries the answer out. What arrives is in
//! [`offers`].
//!
//! matrix-sdk 0.20.1 has no public call for either. Kyubi opens the
//! account's key store itself and keeps a handle on it ([`HistoryParts`]):
//! to read the sessions that go, and to import a bundle through a second
//! `OlmMachine` that never encrypts, decrypts or changes the account's own
//! keys, since two machines on one Olm session would use its keys twice
//! (D1103).
//!
//! No room, person, address or session is logged.

use std::collections::HashSet;
use std::io::Cursor;
use std::pin::Pin;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use futures_util::{Stream, StreamExt as _};
use kyubi_core::history_share::{
    HeldSession, HistoryVisibility, MOST_BUNDLE_KEYS, Mentions, OwnSigning, PersonIdentity,
    ShareAnswer, ShareFacts, SharePermit, ShareRefusal, ShareYes, TheirDevice, download_goes_on,
    session_goes, share_history,
};
use kyubi_core::key_verification::{PartyKind, party};
use kyubi_core::person;
use kyubi_core::room_list::Membership;
use kyubi_core::wrong_account::Act;
use matrix_sdk::config::RequestConfig;
use matrix_sdk::encryption::identities::Device;
use matrix_sdk::ruma::api::client::state::get_state_event_for_key;
use matrix_sdk::ruma::api::error::ErrorKind;
use matrix_sdk::ruma::events::AnyToDeviceEventContent;
use matrix_sdk::ruma::events::StateEventType;
use matrix_sdk::ruma::events::room::EncryptedFile;
use matrix_sdk::ruma::events::room::history_visibility::HistoryVisibility as RoomHistory;
use matrix_sdk::ruma::events::room::member::MembershipState;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedRoomId, OwnedUserId, RoomId, UserId};
use matrix_sdk::{Client, EncryptionState, HttpError, Room, RoomState};
use matrix_sdk_base::crypto::store::types::Changes;
use matrix_sdk_base::crypto::store::{DynCryptoStore, IntoCryptoStore};
use matrix_sdk_base::crypto::types::events::room_key_bundle::RoomKeyBundleContent;
use matrix_sdk_base::crypto::types::events::room_key_withheld::RoomKeyWithheldContent;
use matrix_sdk_base::crypto::types::room_history::RoomKeyBundle;
use matrix_sdk_base::crypto::{
    CollectStrategy, OlmMachine, OlmMachineBuilder, UserIdentity as CryptoIdentity,
};
use matrix_sdk_base::deserialized_responses::WithheldCode;
use tokio::sync::{broadcast, mpsc, oneshot};
use zeroize::Zeroizing;

use self::ahead::{Ahead, AheadNote, AheadNotes, AheadParts, AheadPlan, Planner};
use self::offers::{Note, Waits, Watch};
pub(super) use self::own_joins::OwnJoins;
use super::SendTo;
use super::actor::{AccountEvent, Busy};
use super::identities::Identities;
use super::moderation;
use super::own_users::EveryAccount;
use super::person::beats;
use super::read_only::{HeldBack, ReadOnly};
use super::rows::{Keys, RoomKey, UserKey};
use super::steer::Turns;
use crate::log_events;
use crate::storage::StoreKey;

pub mod ahead;
pub mod offers;
mod own_joins;

/// What sharing history needs beside the account's client, made with it.
#[derive(Clone)]
pub struct HistoryParts {
    /// The account's key store, the one its client holds.
    store: Arc<DynCryptoStore>,
    /// The account's HTTP client, for a file whose length is not trusted.
    downloads: kyubi_net::Downloads,
    imported: ImportedKeys,
    /// Who the accounts are that Kyubi holds; none, and nothing is shared
    /// with anybody or taken from them.
    accounts: Option<EveryAccount>,
}

impl std::fmt::Debug for HistoryParts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HistoryParts").finish_non_exhaustive()
    }
}

impl HistoryParts {
    /// The parts of an account whose client holds `store` and sends through
    /// the client `downloads` was made of.
    pub fn new(store: impl IntoCryptoStore, downloads: kyubi_net::Downloads) -> Self {
        Self {
            store: store.into_crypto_store(),
            downloads,
            imported: ImportedKeys::default(),
            accounts: None,
        }
    }

    /// With how to read who the accounts are that Kyubi holds, none of which
    /// is given keys or gives any (D46, D821).
    #[must_use]
    pub fn with_accounts(mut self, accounts: EveryAccount) -> Self {
        self.accounts = Some(accounts);
        self
    }

    /// Where the sessions of imported bundles are told.
    #[must_use]
    pub fn imported(&self) -> ImportedKeys {
        self.imported.clone()
    }
}

/// The sessions of one room that an approved bundle brought.
#[derive(Clone)]
pub struct Imported {
    /// The room.
    pub room: OwnedRoomId,
    /// The sessions, by ID.
    pub sessions: Arc<[String]>,
}

/// Tells which room keys came with an approved bundle. The account's own
/// machine does not know of them, so the SDK's `room_keys_received_stream`
/// is silent (D1103). Whoever waits for keys listens to both, with
/// [`keys_received`].
#[derive(Clone)]
pub struct ImportedKeys(broadcast::Sender<Imported>);

impl Default for ImportedKeys {
    fn default() -> Self {
        Self(broadcast::channel(16).0)
    }
}

/// Room keys that came, each as its room and session, or `None` where some
/// were missed.
pub type KeysReceived = Option<Vec<(OwnedRoomId, String)>>;

/// The room keys the account receives from now on, by the SDK's stream and,
/// where there are parts, by approved bundles. `None` where the client has
/// no encryption.
pub async fn keys_received(
    client: &Client,
    imported: Option<&ImportedKeys>,
) -> Option<Pin<Box<dyn Stream<Item = KeysReceived> + Send>>> {
    let bundles = imported.map(|keys| keys.0.subscribe());
    let stream = client.encryption().room_keys_received_stream().await?;
    let sdk = stream.map(|batch| -> KeysReceived {
        let infos = batch.ok()?;
        let keys = infos.into_iter();
        Some(keys.map(|key| (key.room_id, key.session_id)).collect())
    });
    let Some(bundles) = bundles else {
        return Some(Box::pin(sdk));
    };
    let bundles = futures_util::stream::unfold(bundles, async |mut bundles| {
        let came = match bundles.recv().await {
            Ok(came) => Some(
                came.sessions
                    .iter()
                    .map(|session| (came.room.clone(), session.clone()))
                    .collect(),
            ),
            Err(broadcast::error::RecvError::Lagged(_)) => None,
            Err(broadcast::error::RecvError::Closed) => return None,
        };
        Some((came, bundles))
    });
    Some(Box::pin(futures_util::stream::select(sdk, bundles)))
}

/// The people about whom something changed; `None` for whom the account
/// ignores.
type PeopleChanges = Pin<Box<dyn Stream<Item = Option<Vec<OwnedUserId>>> + Send>>;

/// A command about a room's older messages.
pub enum HistoryCommand {
    /// Give the room's older messages to a person who is in it, or ask what
    /// the user has to agree to first.
    Share {
        /// The room.
        room: RoomKey,
        /// The person.
        user: UserKey,
        /// What the user has said to it: with a yes, the question they saw.
        yes: ShareYes,
        /// Answered with what came of it.
        done: oneshot::Sender<ShareOutcome>,
    },
    /// Get the messages of an offer, as its notice showed it.
    Take {
        /// The offer.
        key: u64,
        /// How the notice said the user knows the person.
        shown_as: kyubi_core::history_share::KnownAs,
        /// Answered when the messages' keys are here, or with why not.
        done: oneshot::Sender<offers::TakeOutcome>,
    },
    /// The user doesn't want an offer now.
    NotNow {
        /// The offer.
        key: u64,
    },
    /// The user opened a room, or came back to its open timeline: what came
    /// with an invitation to its space is taken now (D1107).
    Visited {
        /// The room.
        room: RoomKey,
    },
    /// The user went elsewhere: to another room or place, or to another
    /// window. An offer that is taken as soon as they are back isn't asked
    /// about meanwhile (B1428).
    Left {
        /// The room.
        room: RoomKey,
    },
    /// Which rooms' history an invitation of these people to these spaces can
    /// share ahead (D1104). Asks the homeserver for the people's identities.
    AheadRooms {
        /// The spaces.
        spaces: Vec<RoomKey>,
        /// The people.
        people: Vec<UserKey>,
        /// Answered with a plan for each space.
        done: oneshot::Sender<Vec<AheadPlan>>,
    },
    /// The user doesn't want to share a room's missing messages with these
    /// people now (D1105).
    KeepMissing {
        /// The room.
        room: RoomKey,
        /// The people its notice named.
        people: Vec<UserKey>,
    },
}

impl std::fmt::Debug for HistoryCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Share { .. } => "Share",
            Self::Take { .. } => "Take",
            Self::NotNow { .. } => "NotNow",
            Self::Visited { .. } => "Visited",
            Self::Left { .. } => "Left",
            Self::AheadRooms { .. } => "AheadRooms",
            Self::KeepMissing { .. } => "KeepMissing",
        })
    }
}

/// What came of a [`HistoryCommand::Share`] that was not refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShareEnd {
    /// Nothing went: the user is asked first, and told this much.
    Ask(Mentions),
    /// The keys went.
    Sent {
        /// To how many of the person's devices.
        devices: usize,
        /// How many the room's sessions are.
        sessions: usize,
    },
}

/// Why no keys went. The messages name no identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ShareError {
    /// The account does not know the room or the person.
    #[error("no such room or person was found")]
    Unknown,
    /// Something stands against it.
    #[error("the room's older messages can't be shared with this person")]
    Refused(ShareRefusal),
    /// The homeserver did not answer or refused, in the step named.
    #[error("the homeserver could not do it ({0})")]
    Failed(&'static str),
    /// The room has more keys than Kyubi or any other client should have to
    /// read at once (HX-16, HX-17).
    #[error("the room has too many older messages to share at once")]
    TooMuch,
    /// None of the person's devices could be reached.
    #[error("none of the person's devices could be given the keys")]
    NoDevice,
    /// The account is read-only (D350); nothing was sent.
    #[error(transparent)]
    HeldBack(#[from] HeldBack),
}

impl ShareError {
    /// The reason as a written-out word, for the log outline.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Refused(why) => refusal_name(why),
            Self::Failed(step) => step,
            Self::TooMuch => "too_much",
            Self::NoDevice => "no_device",
            Self::HeldBack(why) => why.name(),
        }
    }
}

/// Why a bundle was not uploaded.
#[derive(Debug, thiserror::Error)]
pub(super) enum UploadError {
    /// It was not made.
    #[error(transparent)]
    Not(#[from] ShareError),
    /// The homeserver did not take it.
    #[error("the homeserver did not take the file")]
    Sdk(#[from] matrix_sdk::Error),
}

impl From<UploadError> for ShareError {
    fn from(why: UploadError) -> Self {
        match why {
            UploadError::Not(why) => why,
            UploadError::Sdk(why)
                if matches!(why.client_api_error_kind(), Some(ErrorKind::TooLarge)) =>
            {
                Self::TooMuch
            }
            UploadError::Sdk(_names_the_server) => Self::Failed("upload"),
        }
    }
}

/// The core's refusal as a written-out word, for the log outline and
/// snapshots.
#[must_use]
pub const fn refusal_name(why: ShareRefusal) -> &'static str {
    match why {
        ShareRefusal::Yourself => "yourself",
        ShareRefusal::AccountsNotRead => "accounts_not_read",
        ShareRefusal::OwnAccount => "own_account",
        ShareRefusal::NotJoined => "not_joined",
        ShareRefusal::EncryptionUnknown => "encryption_unknown",
        ShareRefusal::NotEncrypted => "not_encrypted",
        ShareRefusal::HistoryUnknown => "history_unknown",
        ShareRefusal::HistoryClosed => "history_closed",
        ShareRefusal::OnlyInvited => "only_invited",
        ShareRefusal::PersonNotHere => "person_not_here",
        ShareRefusal::NoOwnIdentity => "no_own_identity",
        ShareRefusal::ThisDeviceNotSigned => "this_device_not_signed",
        ShareRefusal::NoIdentity => "no_identity",
        ShareRefusal::IdentityChanged => "identity_changed",
        ShareRefusal::VerifiedPeopleOnly => "verified_people_only",
        ShareRefusal::NoSignedDevice => "no_signed_device",
        ShareRefusal::DevicesBlocked => "devices_blocked",
        ShareRefusal::BackupNotRead => "backup_not_read",
        ShareRefusal::NoKeys => "no_keys",
    }
}

/// What a [`HistoryCommand::Share`] is answered with.
pub type ShareOutcome = Result<ShareEnd, ShareError>;

/// Reads what the core asks about people and rooms, for shares and offers
/// alike.
#[derive(Clone)]
pub(super) struct Reader {
    /// Whether the account may write in a room, asked again after an upload;
    /// none in a test that is not about it.
    pub(super) read_only: Option<ReadOnly>,
    pub(super) client: Client,
    pub(super) keys: Keys,
    pub(super) parts: HistoryParts,
    /// The `security.encryption.send_to` the client was built with.
    pub(super) send_to: SendTo,
    /// What the account remembers of people's identities; none in a test that
    /// is not about it.
    pub(super) identities: Option<Identities>,
}

impl Reader {
    /// A machine over the account's own store, for reading identities and
    /// importing a bundle. It must never encrypt or decrypt (see above).
    /// `None` where the store holds no account: a machine would make one.
    async fn machine(&self) -> Option<OlmMachine> {
        let store = Arc::clone(&self.parts.store);
        let (Some(user), Some(device)) = (self.client.user_id(), self.client.device_id()) else {
            return None;
        };
        store.load_account().await.ok()??;
        OlmMachineBuilder::new(user, device)
            .with_crypto_store(store)
            .build()
            .await
            .ok()
    }

    /// Who `user` is to the account (KV-13), by all the accounts Kyubi
    /// holds, of every profile (D821). While one of them can't be read, the
    /// core is told so, and refuses.
    async fn whose(&self, user: &UserId) -> PartyKind {
        let Some(own) = self.client.user_id() else {
            return PartyKind::Unread;
        };
        let held = match &self.parts.accounts {
            Some(accounts) => accounts.read().await,
            None => None,
        };
        let list: Option<Vec<&[u8]>> = held
            .as_ref()
            .map(|held| held.iter().map(|user| user.as_bytes()).collect());
        party(own.as_bytes(), user.as_bytes(), list.as_deref()).kind()
    }

    /// The person's identity as the store has it. One whose verification is
    /// owed stands as before it was asked for (D873), which the SDK no
    /// longer says: what is owed is written before the SDK forgets, so it is
    /// read after.
    async fn identity(&self, user: &UserId) -> PersonIdentity {
        let Some(machine) = self.machine().await else {
            return PersonIdentity::Missing;
        };
        match machine.get_identity(user, None).await {
            Ok(Some(CryptoIdentity::Other(identity))) => {
                if identity.has_verification_violation() {
                    PersonIdentity::Changed
                } else if identity.is_verified() {
                    PersonIdentity::Verified
                } else if let Some(known) = &self.identities
                    && known.owes(user).await
                {
                    PersonIdentity::Changed
                } else if identity.identity_needs_user_approval() {
                    PersonIdentity::Replaced
                } else {
                    PersonIdentity::NotVerified
                }
            }
            Ok(Some(CryptoIdentity::Own(_)) | None) | Err(_) => PersonIdentity::Missing,
        }
    }

    /// The person's devices as the store has them.
    async fn devices(&self, user: &UserId) -> Vec<Device> {
        let devices = self.client.encryption().get_user_devices(user).await;
        devices.map_or_else(|_store| Vec::new(), |devices| devices.devices().collect())
    }

    /// Says when something may have changed about people: whom the account
    /// ignores or has yet to verify again (`None`), or somebody's identity or
    /// devices.
    async fn people_changes(&self) -> PeopleChanges {
        let encryption = self.client.encryption();
        let ignored = self.client.subscribe_to_ignore_user_list_changes();
        let mut changes: Vec<PeopleChanges> = vec![Box::pin(ignored.map(|_list| None))];
        if let Some(known) = &self.identities {
            changes.push(Box::pin(beats(known.owed_changes()).map(|()| None)));
        }
        if let Ok(identities) = encryption.user_identities_stream().await {
            changes.push(Box::pin(identities.map(|update| {
                let users = update.new.into_keys().chain(update.changed.into_keys());
                Some(users.collect())
            })));
        }
        if let Ok(devices) = encryption.devices_stream().await {
            changes.push(Box::pin(devices.map(|update| {
                let users = update.new.into_keys().chain(update.changed.into_keys());
                Some(users.collect())
            })));
        }
        Box::pin(futures_util::stream::select_all(changes))
    }

    /// The account's own cross-signing.
    async fn signing(&self) -> OwnSigning {
        let encryption = self.client.encryption();
        let Some(user) = self.client.user_id() else {
            return OwnSigning::NoIdentity;
        };
        if !matches!(encryption.get_user_identity(user).await, Ok(Some(_))) {
            return OwnSigning::NoIdentity;
        }
        match encryption.get_own_device().await {
            Ok(Some(device)) if device.is_cross_signed_by_owner() => OwnSigning::DeviceSigned,
            _ => OwnSigning::DeviceNotSigned,
        }
    }

    /// Whether the account's backup may hold keys of `room` that this
    /// computer has not got.
    async fn more_in_backup(&self, room: &RoomId) -> bool {
        let read = self.parts.store.has_downloaded_all_room_keys(room).await;
        if matches!(read, Ok(true)) {
            return false;
        }
        // One that this computer has no key for gives nothing.
        self.client.encryption().backups().are_enabled().await
    }

    /// The facts about a share of `room` with `user`. What the homeserver
    /// alone knows was asked before, but for their membership where the store
    /// doesn't have them in the room: without its answer there are no facts,
    /// since they may be banned.
    async fn share_facts(
        &self,
        room: &Room,
        user: &UserId,
        yes: ShareYes,
        more_in_backup: bool,
    ) -> Result<(ShareFacts, Vec<TheirDevice>), ShareError> {
        let member = room.get_member(user).await.ok().flatten();
        let here = match member.as_ref().map(|member| member.membership().clone()) {
            Some(MembershipState::Join) => Some(Membership::Joined),
            // The store may have missed that they came (B410).
            stored if room.state() == RoomState::Joined => {
                let now = membership_now(&self.client, room, user).await;
                let now = now.map_err(|Unread| ShareError::Failed("membership"))?;
                now.or_else(|| stored.as_ref().and_then(membership))
            }
            stored => stored.as_ref().and_then(membership),
        };
        let encrypted = match room.latest_encryption_state().await {
            Ok(EncryptionState::NotEncrypted) => Some(false),
            Ok(state) => state.is_encrypted().then_some(true),
            Err(_store) => None,
        };
        let devices = self
            .devices(user)
            .await
            .iter()
            .map(their_device)
            .collect::<Vec<_>>();
        let key = self.keys.room(room.room_id()).0;
        let held = self
            .parts
            .store
            .get_inbound_group_sessions_by_room_id(room.room_id())
            .await
            .unwrap_or_default();
        let going = held
            .iter()
            .filter(|session| self.goes(key, session.room_id(), session.shared_history()));
        let facts = ShareFacts {
            room: key,
            person: self.keys.user(user).0,
            whose: self.whose(user).await,
            membership: Some(super::actor::membership(room.state())),
            encrypted,
            visibility: visibility(&room.history_visibility_or_default()),
            their_membership: here,
            signing: self.signing().await,
            identity: self.identity(user).await,
            send_to: rule(self.send_to),
            sessions: u64::try_from(going.count()).unwrap_or(u64::MAX),
            more_in_backup,
            // Only a list that was read whole can say that nobody else has it.
            same_name: member
                .filter(|_member| room.are_members_synced())
                .map(|member| member.name_ambiguous()),
            yes,
        };
        Ok((facts, devices))
    }

    /// Whether an invitation of `user` to `room` that is just out shared its
    /// history. The SDK says nothing where it left that out: the room's
    /// history is closed, the account can't share, or no device of the person
    /// may have it (`share_room_history`).
    async fn invitation_shared(&self, room: &Room, user: &UserId) -> bool {
        if !moderation::shares_history(room).await {
            return false;
        }
        let encryption = self.client.encryption();
        let own = match self.client.user_id() {
            Some(own) => encryption.get_user_identity(own).await.ok().flatten(),
            None => None,
        };
        let owner = encryption.get_user_identity(user).await.ok().flatten();
        // The SDK takes no laxer rule for a bundle.
        let send_to = match self.send_to {
            SendTo::VerifiedDevices => person::SendTo::Verified,
            SendTo::CrossSignedDevices | SendTo::AllDevices => person::SendTo::CrossSigned,
        };
        let devices = self.devices(user).await;
        own.is_some()
            && devices.iter().any(|device| {
                person::device_reads(
                    send_to,
                    super::person::own_identity(own.as_ref()),
                    super::person::owner_identity(owner.as_ref()),
                    super::person::device_facts(device, false, false),
                ) == person::DeviceReads::Reads
            })
    }

    /// Whether a session of the room `of` goes into the bundle of `room`.
    fn goes(&self, room: u64, of: &RoomId, shareable: bool) -> bool {
        session_goes(
            room,
            HeldSession {
                room: self.keys.room(of).0,
                shareable,
            },
        )
    }

    /// Carries out a [`HistoryCommand::Share`].
    pub(super) async fn share(&self, room: RoomKey, user: UserKey, yes: ShareYes) -> ShareOutcome {
        let outcome = self.shared(room, user, yes).await;
        let word = match &outcome {
            Ok(ShareEnd::Ask(_)) => "asks",
            Ok(ShareEnd::Sent { .. }) => "sent",
            Err(why) => why.name(),
        };
        log_events::ended!(
            outcome.is_ok(), info | warn,
            name: log_events::ACCOUNT_HISTORY_SHARED,
            outcome = word
        );
        outcome
    }

    async fn shared(&self, room: RoomKey, user: UserKey, yes: ShareYes) -> ShareOutcome {
        let known = self
            .keys
            .room_id(room)
            .and_then(|id| self.client.get_room(&id));
        let (Some(room), Some(user)) = (known, self.keys.user_id(user)) else {
            return Err(ShareError::Unknown);
        };
        self.ask_for_devices(&user).await?;
        let mut more = self.more_in_backup(room.room_id()).await;
        // A backup is read only for a share the user wants, since its keys
        // stay here.
        if more && !matches!(yes, ShareYes::NotAsked) {
            more = !self.read_backup(room.room_id()).await;
        }
        let (facts, devices) = self.share_facts(&room, &user, yes, more).await?;
        match share_history(facts, &devices) {
            ShareAnswer::Refused(why) => Err(ShareError::Refused(why)),
            ShareAnswer::Ask(mentions) => Ok(ShareEnd::Ask(mentions)),
            ShareAnswer::Go(permit) => self.send(permit, &room, &user, yes).await,
        }
    }

    /// Asks the homeserver for the person's devices and identity, so that
    /// both are judged as they are now. Where the person is of another
    /// homeserver that doesn't answer, the account's own says so in a part of
    /// its answer that the SDK only logs, and what the store has counts, as
    /// for every message the account sends.
    async fn ask_for_devices(&self, user: &UserId) -> Result<(), ShareError> {
        let encryption = self.client.encryption();
        match encryption.request_user_identity(user).await {
            Ok(_identity) => Ok(()),
            Err(_names_people) => Err(ShareError::Failed("devices")),
        }
    }

    /// Gets the room's keys out of the account's backup, and says whether
    /// that is done. What was got is written down, as the SDK does on an
    /// invitation, so that neither gets them again.
    async fn read_backup(&self, room: &RoomId) -> bool {
        let backups = self.client.encryption().backups();
        if backups.download_room_keys_for_room(room).await.is_err() {
            return false;
        }
        let changes = Changes {
            room_key_backups_fully_downloaded: [room.to_owned()].into(),
            ..Changes::default()
        };
        self.parts.store.save_changes(changes).await.is_ok()
    }

    /// Sends the keys the permit stands for, and nothing without it: the
    /// file first, encrypted, and then its key to each device that may have
    /// it. The upload can take a while, so the core is asked again after it,
    /// with everything as it is then: only its second permit lets the key of
    /// the file go.
    async fn send(
        &self,
        permit: SharePermit,
        room: &Room,
        user: &UserId,
        yes: ShareYes,
    ) -> ShareOutcome {
        let (file, sessions) = self.upload(permit.room(), room, None, None).await?;
        let sessions = sessions.len();
        self.ask_for_devices(user).await?;
        if let Some(read_only) = &self.read_only {
            let key = self.keys.room(room.room_id());
            read_only.check_room(Act::Invite, key).await?;
        }
        let mut changes = self.people_changes().await;
        let (facts, devices) = self.share_facts(room, user, yes, false).await?;
        let identity = facts.identity;
        let permit = match share_history(facts, &devices) {
            ShareAnswer::Refused(why) => return Err(ShareError::Refused(why)),
            ShareAnswer::Ask(mentions) => return Ok(ShareEnd::Ask(mentions)),
            ShareAnswer::Go(permit) => permit,
        };
        let send_to = rule(self.send_to);
        let devices: Vec<Device> = self
            .devices(user)
            .await
            .into_iter()
            .filter(|device| permit.device_gets(identity, send_to, their_device(device)))
            .collect();
        if devices.is_empty() {
            return Err(ShareError::NoDevice);
        }
        let gets =
            |identity, device: &Device| permit.device_gets(identity, send_to, their_device(device));
        let refused = async {
            while changes.next().await.is_some() {
                let identity = self.identity(user).await;
                let now = self.same_devices(user, &devices).await;
                if !now.is_some_and(|now| now.iter().all(|device| gets(identity, device))) {
                    return;
                }
            }
            std::future::pending::<()>().await;
        };
        let devices = self.send_key(room, file, &devices, refused).await?;
        if devices == 0 {
            return Err(ShareError::NoDevice);
        }
        Ok(ShareEnd::Sent { devices, sessions })
    }

    /// Uploads the bundle of the sessions of `room` that go, or of those of
    /// them that `only` names, encrypted, and gives the file with its key and
    /// the sessions in it. What the homeserver gets is unreadable; the file's
    /// key goes to nobody here.
    #[expect(
        clippy::disallowed_methods,
        reason = "a bundle of room keys, for a room the core's SharePermit or AheadPermit names (D1100, D1104, inventory rows 87 and 89)"
    )]
    pub(super) async fn upload(
        &self,
        key: u64,
        room: &Room,
        only: Option<&HashSet<String>>,
        config: Option<RequestConfig>,
    ) -> Result<(EncryptedFile, Vec<String>), UploadError> {
        let bundle = self.bundle(key, room.room_id(), only).await?;
        let sessions: Vec<String> = bundle
            .room_keys
            .iter()
            .map(|key| key.session_id.clone())
            .collect();
        if sessions.is_empty() {
            return Err(ShareError::Refused(ShareRefusal::NoKeys).into());
        }
        let plain = written(bundle)?;
        let mut plain = Cursor::new(plain.as_slice());
        let mut upload = self.client.upload_encrypted_file(&mut plain);
        if let Some(config) = config {
            upload = upload.with_request_config(config);
        }
        Ok((upload.await?, sessions))
    }

    /// `devices` as the store has them now, `None` where one is gone.
    async fn same_devices(&self, user: &UserId, devices: &[Device]) -> Option<Vec<Device>> {
        let mut now = self.devices(user).await;
        now.retain(|now| {
            let mut asked = devices.iter();
            asked.any(|device| device.device_id() == now.device_id())
        });
        (now.len() == devices.len()).then_some(now)
    }

    /// Sends the key of `file` to `devices`, each of which a permit has let
    /// have it, and says to how many it went.
    ///
    /// The SDK first waits for the homeserver where it has no Olm session with
    /// one of them, and only then sends (`claim_one_time_keys`). What ends the
    /// permission in that time ends `refused`, and nothing is sent any more. A
    /// message that is on its way by then is not taken back.
    #[expect(
        clippy::disallowed_methods,
        reason = "a bundle of room keys, under the core's SharePermit or AheadPermit (D1100, D1104, inventory rows 87 and 89)"
    )]
    pub(super) async fn send_key(
        &self,
        room: &Room,
        file: EncryptedFile,
        devices: &[Device],
        refused: impl Future<Output = ()>,
    ) -> Result<usize, ShareError> {
        let content = RoomKeyBundleContent {
            room_id: room.room_id().to_owned(),
            file,
        };
        let content = Raw::new(&content)
            .map_err(|_never| ShareError::Failed("bundle"))?
            .cast_unchecked::<AnyToDeviceEventContent>();
        // The SDK's own rule beside the permit's, never a laxer one: it
        // takes no other for a bundle on an invitation either.
        let strategy = match self.send_to {
            SendTo::VerifiedDevices => CollectStrategy::OnlyTrustedDevices,
            SendTo::CrossSignedDevices | SendTo::AllDevices => {
                CollectStrategy::IdentityBasedStrategy
            }
        };
        let encryption = self.client.encryption();
        let sent = encryption.encrypt_and_send_raw_to_device(
            devices.iter().collect(),
            <RoomKeyBundleContent as matrix_sdk_base::crypto::types::events::EventType>::EVENT_TYPE,
            content,
            strategy,
        );
        let missed = tokio::select! {
            biased;
            () = refused => return Err(ShareError::Failed("changed")),
            sent = sent => sent.map_err(|_names_people| ShareError::Failed("send"))?,
        };
        Ok(devices.len().saturating_sub(missed.len()))
    }

    /// The bundle of the sessions that go, with the list of those that don't
    /// go, as the SDK makes it (`Store::build_room_key_bundle`): the list
    /// lets the person's client say why a message stays closed.
    async fn bundle(
        &self,
        key: u64,
        room: &RoomId,
        only: Option<&HashSet<String>>,
    ) -> Result<RoomKeyBundle, ShareError> {
        let store = &self.parts.store;
        let unread = |_store| ShareError::Failed("store");
        let device = self
            .client
            .device_id()
            .ok_or(ShareError::Failed("store"))?
            .to_owned();
        let held = store
            .get_inbound_group_sessions_by_room_id(room)
            .await
            .map_err(unread)?;
        let mut bundle = RoomKeyBundle::default();
        for session in held {
            if self.goes(key, session.room_id(), session.shared_history()) {
                if only.is_some_and(|only| !only.contains(session.session_id())) {
                    continue;
                }
                bundle.room_keys.push(session.export().await.into());
            } else {
                bundle.withheld.push(RoomKeyWithheldContent::new(
                    session.algorithm().to_owned(),
                    WithheldCode::HistoryNotShared,
                    session.room_id().to_owned(),
                    session.session_id().to_owned(),
                    session.sender_key(),
                    device.clone(),
                ));
            }
        }
        if bundle.room_keys.len() > MOST_BUNDLE_KEYS {
            return Err(ShareError::TooMuch);
        }
        let withheld = store
            .get_withheld_sessions_by_room_id(room)
            .await
            .map_err(unread)?;
        bundle.withheld.extend(
            withheld
                .into_iter()
                .map(|entry| entry.content)
                .filter(|content| content.withheld_code() == WithheldCode::HistoryNotShared),
        );
        Ok(bundle)
    }
}

/// Counts what is written to it.
struct Count(usize);

impl std::io::Write for Count {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self.0.saturating_add(bytes.len());
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// `bundle` as the file that is encrypted. One that would be too long for a
/// recipient goes without its list of what is withheld, which only explains
/// why a message stays closed.
fn written(mut bundle: RoomKeyBundle) -> Result<Zeroizing<Vec<u8>>, ShareError> {
    let length = |bundle: &RoomKeyBundle| {
        let mut count = Count(0);
        serde_json::to_writer(&mut count, bundle).map_err(|_never| ShareError::Failed("bundle"))?;
        Ok::<usize, ShareError>(count.0)
    };
    let fits = |length: usize| u64::try_from(length).is_ok_and(download_goes_on);
    let mut long = length(&bundle)?;
    if !fits(long) {
        bundle.withheld.clear();
        long = length(&bundle)?;
        if !fits(long) {
            return Err(ShareError::TooMuch);
        }
    }
    // Made as long as it gets: one that grows leaves keys behind in memory.
    let mut plain = Zeroizing::new(Vec::with_capacity(long));
    serde_json::to_writer(&mut *plain, &bundle).map_err(|_never| ShareError::Failed("bundle"))?;
    Ok(plain)
}

/// Runs `join`, which joins `room` by the SDK, and tells `joins` that this
/// device joined it, if it did.
pub(super) async fn joining<T>(
    joins: Option<OwnJoins>,
    room: Option<OwnedRoomId>,
    join: impl Future<Output = T>,
) -> T {
    let Some((joins, room)) = joins.zip(room) else {
        return join.await;
    };
    let before = joins.before(Some(&room)).await;
    let joined = join.await;
    before.over(&room);
    joined
}

/// The account's side of sharing history: what its actor holds.
pub(super) struct History {
    reader: Option<Reader>,
    notes: mpsc::UnboundedSender<Note>,
    ahead: AheadNotes,
    planner: Option<Planner>,
    busy: Busy,
}

/// The tasks of an account's history: the one that keeps what people offer
/// it, and the one that keeps what it shared ahead.
pub(super) struct HistoryTasks {
    pub(super) offers: Watch,
    pub(super) ahead: Ahead,
}

impl History {
    /// The side of an account, with its tasks. An account without the parts
    /// shares and takes nothing.
    pub(super) fn new(
        reader: Option<Reader>,
        events: mpsc::UnboundedSender<AccountEvent>,
        key: Arc<StoreKey>,
        busy: Busy,
        read_only: ReadOnly,
        turns: Turns,
    ) -> (Self, Option<HistoryTasks>) {
        let (notes, heard) = mpsc::unbounded_channel();
        let (tell_ahead, ahead_heard) = mpsc::unbounded_channel();
        let tasks = reader.clone().map(|reader| HistoryTasks {
            offers: Watch::new(
                reader.clone(),
                events.clone(),
                Arc::clone(&key),
                (notes.clone(), heard),
            ),
            ahead: Ahead::new(
                reader,
                AheadParts {
                    events,
                    key,
                    read_only,
                    turns,
                },
                (tell_ahead.clone(), ahead_heard),
            ),
        });
        let history = Self {
            reader,
            notes,
            ahead: AheadNotes(tell_ahead),
            planner: tasks.as_ref().map(|tasks| tasks.ahead.planner()),
            busy,
        };
        (history, tasks)
    }

    /// Whom to tell of the rooms this device joins; nobody without the
    /// parts.
    pub(super) fn own_joins(&self) -> Option<OwnJoins> {
        let client = self.reader.as_ref()?.client.clone();
        Some(OwnJoins::new(client, self.notes.clone()))
    }

    /// Whom to tell of invitations.
    pub(super) fn ahead(&self) -> AheadNotes {
        self.ahead.clone()
    }

    /// Carries out a command; what takes long is in the task given back.
    pub(super) fn command(&self, command: HistoryCommand) -> Option<BoxFuture<'static, ()>> {
        match command {
            HistoryCommand::Share {
                room,
                user,
                yes,
                done,
            } => {
                let reader = self.reader.clone();
                let busy = self.busy.raise();
                let ahead = self.ahead();
                return Some(Box::pin(async move {
                    let outcome = match reader {
                        Some(reader) => reader.share(room, user, yes).await,
                        None => Err(ShareError::Unknown),
                    };
                    if let Ok(ShareEnd::Sent { .. }) = outcome {
                        ahead.tell(AheadNote::Shared { room, person: user });
                    }
                    let _gone = done.send(outcome);
                    drop(busy);
                }));
            }
            HistoryCommand::Take {
                key,
                shown_as,
                done,
            } => {
                let busy = self.busy.raise();
                let waits = Waits::asked(done, busy);
                self.note(Note::Take {
                    key,
                    shown_as,
                    waits,
                });
            }
            HistoryCommand::NotNow { key } => self.note(Note::NotNow { key }),
            HistoryCommand::Visited { room } => self.note(Note::Visited(room)),
            HistoryCommand::Left { room } => self.note(Note::Left(room)),
            HistoryCommand::AheadRooms {
                spaces,
                people,
                done,
            } => {
                let planner = self.planner.clone()?;
                let busy = self.busy.raise();
                return Some(Box::pin(async move {
                    let _gone = done.send(planner.plan(spaces, people).await);
                    drop(busy);
                }));
            }
            HistoryCommand::KeepMissing { room, people } => {
                self.ahead.tell(AheadNote::NotNow { room, people });
            }
        }
        None
    }

    /// A room's timeline opened.
    pub(super) fn opened(&self, room: RoomKey) {
        self.note(Note::Opened(room));
    }

    /// The homeserver may be asked about a room whose timeline is open.
    pub(super) fn may_ask(&self, room: RoomKey) {
        self.ahead.tell(AheadNote::Opened(room));
    }

    /// A room's timeline closed.
    pub(super) fn closed(&self, room: RoomKey) {
        self.note(Note::Closed(room));
    }

    fn note(&self, note: Note) {
        let _no_task = self.notes.send(note);
    }
}

/// The homeserver gave no answer.
struct Unread;

/// Tells a homeserver that has no such event from one that did not answer.
fn unless_missing<T>(answer: Result<T, HttpError>) -> Result<Option<T>, Unread> {
    match answer {
        Ok(answer) => Ok(Some(answer)),
        Err(why) if matches!(why.client_api_error_kind(), Some(ErrorKind::NotFound)) => Ok(None),
        Err(_names_people) => Err(Unread),
    }
}

/// The person's membership as the homeserver has it now, by one request;
/// `None` where they never had one.
async fn membership_now(
    client: &Client,
    room: &Room,
    user: &UserId,
) -> Result<Option<Membership>, Unread> {
    let request = get_state_event_for_key::v3::Request::new(
        room.room_id().to_owned(),
        StateEventType::RoomMember,
        user.to_string(),
    );
    let Some(answer) = unless_missing(client.send(request).await)? else {
        return Ok(None);
    };
    let content: serde_json::Value =
        serde_json::from_str(answer.event_or_content.get()).map_err(|_not_json| Unread)?;
    let state = content.get("membership").and_then(|state| state.as_str());
    Ok(state.and_then(|state| membership(&MembershipState::from(state))))
}

fn membership(state: &MembershipState) -> Option<Membership> {
    match state {
        MembershipState::Join => Some(Membership::Joined),
        MembershipState::Invite => Some(Membership::Invited),
        MembershipState::Knock => Some(Membership::Knocked),
        MembershipState::Leave => Some(Membership::Left),
        MembershipState::Ban => Some(Membership::Banned),
        _ => None,
    }
}

const fn visibility(room: &RoomHistory) -> HistoryVisibility {
    match room {
        RoomHistory::WorldReadable => HistoryVisibility::WorldReadable,
        RoomHistory::Shared => HistoryVisibility::Shared,
        RoomHistory::Invited => HistoryVisibility::Invited,
        RoomHistory::Joined => HistoryVisibility::Joined,
        _ => HistoryVisibility::Unknown,
    }
}

const fn rule(send_to: SendTo) -> person::SendTo {
    match send_to {
        SendTo::AllDevices => person::SendTo::All,
        SendTo::CrossSignedDevices => person::SendTo::CrossSigned,
        SendTo::VerifiedDevices => person::SendTo::Verified,
    }
}

fn their_device(device: &Device) -> TheirDevice {
    TheirDevice {
        signed: device.is_cross_signed_by_owner(),
        blocked: device.is_blacklisted(),
    }
}

/// A channel for a share's answer.
pub fn share_reply() -> (
    oneshot::Sender<ShareOutcome>,
    oneshot::Receiver<ShareOutcome>,
) {
    oneshot::channel()
}

/// A channel for a take's answer.
pub fn take_reply() -> (
    oneshot::Sender<offers::TakeOutcome>,
    oneshot::Receiver<offers::TakeOutcome>,
) {
    oneshot::channel()
}
