// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The older messages people offer the account (D1101).
//!
//! The SDK keeps the details of every bundle that arrives, and takes one by
//! itself only from whoever invited the account. A task of the account
//! remembers the others in the core's `Offers`, shows those of the open
//! rooms, and gets one when the user says so. The core decides what is
//! remembered, shown and approved, when a download is too long and which of
//! its keys are taken; the task reads the facts and carries the answers
//! out, one input after another.
//!
//! The list is written to the account's own store, sealed, with a digest of
//! each bundle's details in place of the number the core knows it by.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read as _};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{FutureExt as _, Stream, StreamExt as _};
use kyubi_core::history_share::{
    ArrivalFacts, BundleAnswer, BundledKey, FetchEnd, FreshFacts, InviteTaken, KnownAs,
    OfferAction, OfferFacts, OfferInput, OfferPhase, OfferRefusal, Offers, PersonIdentity,
    SavedOffer, SenderDevice, bundle_keys, download_goes_on,
};
use kyubi_core::room_list::Membership;
use matrix_sdk::Room;
use matrix_sdk::event_cache::DecryptionRetryRequest;
use matrix_sdk::ruma::api::auth_scheme::SendAccessToken;
use matrix_sdk::ruma::api::client::authenticated_media::get_content;
use matrix_sdk::ruma::api::{Metadata as _, OutgoingRequestExt as _, SupportedVersions};
use matrix_sdk::ruma::events::room::EncryptedFile;
use matrix_sdk::ruma::{OwnedRoomId, OwnedUserId, RoomId, UserId};
use matrix_sdk::sync::RoomUpdates;
use matrix_sdk_base::crypto::AttachmentDecryptor;
use matrix_sdk_base::crypto::store::types::{RoomKeyBundleInfo, StoredRoomKeyBundleData};
use matrix_sdk_base::crypto::types::room_history::RoomKeyBundle;
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::task::JoinSet;
use tracing::Instrument as _;
use zeroize::Zeroizing;

use super::{Imported, Reader, membership};
use crate::account::actor::{AccountEvent, BusyGuard};
use crate::account::rows::{RoomKey, UserKey};
use crate::log_events;
use crate::storage::StoreKey;
use crate::storage::sealed::{Purpose, open, seal};

/// Where the list lies in the account's state store.
const OFFERS_KEY: &[u8] = b"rooms.history_offers.v1";

/// How long a bundle's file may take.
const FILE_WAITS: Duration = Duration::from_secs(300);

/// Older messages of a room that a person offers, as the room's notice shows
/// them.
#[derive(Clone, PartialEq, Eq)]
pub struct OfferedHistory {
    /// The offer.
    pub key: u64,
    /// Who offers.
    pub user: UserKey,
    /// Their name in the room, if they have one. Text they wrote.
    pub name: Option<String>,
    /// Their user ID, which the notice shows beside or in place of a name.
    pub user_id: String,
    /// How the user knows them; `None` for one that is being fetched and
    /// could not be approved any more.
    pub known_as: Option<KnownAs>,
    /// Where the offer stands.
    pub phase: OfferPhase,
}

impl std::fmt::Debug for OfferedHistory {
    /// Without the person.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OfferedHistory")
            .field("key", &self.key)
            .field("known_as", &self.known_as)
            .field("phase", &self.phase)
            .finish_non_exhaustive()
    }
}

/// What came of taking an offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    /// The keys are here: this many sessions that were not here before.
    Here {
        /// How many.
        sessions: usize,
    },
    /// Less is known of the person than the notice said. It shows what holds
    /// now, and nothing was fetched.
    ShowAgain(KnownAs),
}

/// Why nothing was taken. The messages name no identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TakeError {
    /// The offer is gone, or another one of the same person took its place.
    #[error("the offer is gone")]
    Gone,
    /// The person may not be believed as things stand.
    #[error("the offer can't be accepted")]
    Refused(OfferRefusal),
    /// It could not be fetched, and may be tried again.
    #[error("the messages' keys could not be fetched")]
    ForNow,
    /// The file is gone, too large, or holds nothing of use.
    #[error("the offer holds nothing that can be used")]
    ForGood,
}

/// What a take is answered with.
pub type TakeOutcome = Result<Taken, TakeError>;

/// The refusal as a written-out word, for the log outline and snapshots.
#[must_use]
pub const fn offer_refusal_name(why: OfferRefusal) -> &'static str {
    match why {
        OfferRefusal::OwnAccount => "own_account",
        OfferRefusal::AccountsNotRead => "accounts_not_read",
        OfferRefusal::NotJoined => "not_joined",
        OfferRefusal::SenderNotHere => "sender_not_here",
        OfferRefusal::Ignored => "ignored",
        OfferRefusal::DeviceUnknown => "device_unknown",
        OfferRefusal::DeviceNotSigned => "device_not_signed",
        OfferRefusal::IdentityChanged => "identity_changed",
    }
}

const fn outcome_name(outcome: &TakeOutcome) -> &'static str {
    match outcome {
        Ok(Taken::Here { .. }) => "taken",
        Ok(Taken::ShowAgain(_)) => "show_again",
        Err(TakeError::Gone) => "gone",
        Err(TakeError::Refused(why)) => offer_refusal_name(*why),
        Err(TakeError::ForNow) => "failed_for_now",
        Err(TakeError::ForGood) => "failed_for_good",
    }
}

/// Whoever waits for the end of a take, and the account's busy count with
/// it.
pub(in crate::account) struct Waits {
    pub(in crate::account) done: oneshot::Sender<TakeOutcome>,
    pub(in crate::account) busy: BusyGuard,
}

impl Waits {
    fn answer(self, outcome: TakeOutcome) {
        log_events::ended!(
            outcome.is_ok(), info | warn,
            name: log_events::ACCOUNT_HISTORY_TAKEN,
            outcome = outcome_name(&outcome)
        );
        let _gone = self.done.send(outcome);
        drop(self.busy);
    }
}

/// What the task is told.
pub(in crate::account) enum Note {
    /// A room's timeline opened.
    Opened(RoomKey),
    /// It closed.
    Closed(RoomKey),
    /// The user approves an offer.
    Take {
        key: u64,
        shown_as: KnownAs,
        waits: Waits,
    },
    /// The user doesn't want one.
    NotNow { key: u64 },
    /// The homeserver was asked for the devices of the sender of an offer the
    /// user approves.
    Asked {
        key: u64,
        shown_as: KnownAs,
        waits: Waits,
    },
    /// The file of an approved offer was read, or not.
    Read {
        key: u64,
        bundle: u64,
        details: Box<StoredRoomKeyBundleData>,
        file: Result<Box<RoomKeyBundle>, FetchEnd>,
        waits: Waits,
    },
    /// The members of a room were read.
    Members,
}

/// One offer as it is written down.
#[derive(Serialize, Deserialize)]
struct Written {
    room: OwnedRoomId,
    sender: OwnedUserId,
    /// The digest of the bundle's details.
    bundle: [u8; 32],
    known: bool,
    dismissed: bool,
}

/// The numbers the core knows bundles by: one for each digest, for as long
/// as an offer has it.
#[derive(Default)]
struct Bundles {
    numbers: HashMap<[u8; 32], u64>,
    next: u64,
}

impl Bundles {
    fn number(&mut self, digest: [u8; 32]) -> u64 {
        *self.numbers.entry(digest).or_insert_with(|| {
            self.next += 1;
            self.next
        })
    }

    fn digest(&self, number: u64) -> Option<[u8; 32]> {
        self.numbers
            .iter()
            .find_map(|(digest, of)| (*of == number).then_some(*digest))
    }

    /// Forgets the digests no offer has any more.
    fn keep(&mut self, offers: &Offers) {
        let used: HashSet<u64> = offers.offers().iter().map(|offer| offer.bundle).collect();
        self.numbers.retain(|_, number| used.contains(number));
    }
}

/// The digest that tells one bundle's details from another's.
fn digest(file: &EncryptedFile) -> [u8; 32] {
    let details = Zeroizing::new(serde_json::json!(file).to_string());
    *blake3::hash(details.as_bytes()).as_bytes()
}

type Arrivals = Pin<Box<dyn Stream<Item = RoomKeyBundleInfo> + Send>>;
type Changes = Pin<Box<dyn Stream<Item = ()> + Send>>;

/// The rooms to look for the senders of offers in, who were in none before.
#[derive(Default)]
enum Touched {
    #[default]
    Nowhere,
    Rooms(HashSet<OwnedRoomId>),
    /// Every room, and whom the user has verified.
    Everywhere,
}

/// The task that keeps an account's offers.
pub(in crate::account) struct Watch {
    reader: Reader,
    events: mpsc::UnboundedSender<AccountEvent>,
    /// The account's store key, which seals the list.
    key: Arc<StoreKey>,
    notes: mpsc::UnboundedReceiver<Note>,
    /// For the task's own work, which reports as a note.
    notify: mpsc::UnboundedSender<Note>,
    offers: Offers,
    bundles: Bundles,
    /// The list as the store has it.
    written: Vec<SavedOffer>,
    /// The rooms whose timeline is open, with what was told of each.
    open: HashMap<RoomKey, Vec<OfferedHistory>>,
    /// The rooms whose members were asked for.
    members: HashSet<RoomKey>,
    /// The rooms in which somebody may have come since `known_now` looked.
    touched: Touched,
    work: JoinSet<()>,
}

impl Watch {
    /// The task of the account `reader` reads. `notify` sends into `notes`.
    pub(in crate::account) fn new(
        reader: Reader,
        events: mpsc::UnboundedSender<AccountEvent>,
        key: Arc<StoreKey>,
        (notify, notes): (mpsc::UnboundedSender<Note>, mpsc::UnboundedReceiver<Note>),
    ) -> Self {
        Self {
            reader,
            events,
            key,
            notes,
            notify,
            offers: Offers::none(),
            bundles: Bundles::default(),
            written: Vec::new(),
            open: HashMap::new(),
            members: HashSet::new(),
            touched: Touched::Everywhere,
            work: JoinSet::new(),
        }
    }

    /// Runs for as long as the account does.
    pub(in crate::account) async fn run(mut self) {
        let client = self.reader.client.clone();
        // Heard before the store is looked into, so that no bundle falls
        // between the two.
        let Some(arrivals) = client.encryption().historic_room_key_stream().await else {
            return;
        };
        let mut arrivals: Arrivals = Box::pin(arrivals);
        let mut updates = client.subscribe_to_all_room_updates();
        let mut people = self.people().await;
        self.read().await;
        self.look_for_newer().await;
        self.settle().await;
        loop {
            // The user's word last: a bundle that arrived before it counts.
            tokio::select! {
                biased;
                info = arrivals.next() => {
                    let Some(info) = info else { return };
                    self.arrived(&info.room_id, &info.sender).await;
                }
                update = updates.recv() => match update {
                    Ok(update) => self.rooms_changed(&update),
                    Err(broadcast::error::RecvError::Lagged(_)) => self.rooms_missed(),
                    Err(broadcast::error::RecvError::Closed) => return,
                },
                Some(()) = people.next() => self.people_changed().await,
                note = self.notes.recv() => {
                    let Some(note) = note else { return };
                    self.take_note(note, &mut arrivals).await;
                }
            }
            self.settle().await;
        }
    }

    /// Says when something may have changed about people: an identity, a
    /// device, or who is ignored.
    async fn people(&self) -> Changes {
        let encryption = self.reader.client.encryption();
        let mut changes: Vec<Changes> = vec![Box::pin(
            self.reader
                .client
                .subscribe_to_ignore_user_list_changes()
                .map(|_list| ()),
        )];
        if let Ok(identities) = encryption.user_identities_stream().await {
            changes.push(Box::pin(identities.map(|_update| ())));
        }
        if let Ok(devices) = encryption.devices_stream().await {
            changes.push(Box::pin(devices.map(|_update| ())));
        }
        Box::pin(futures_util::stream::select_all(changes))
    }

    /// Reads the list the last run wrote. One that doesn't open is as good
    /// as none: what it held is still in the SDK's store.
    async fn read(&mut self) {
        let store = self.reader.client.state_store();
        let Ok(Some(sealed)) = store.get_custom_value(OFFERS_KEY).await else {
            return;
        };
        let list = open(self.key.as_bytes(), Purpose::HistoryOffers, &sealed)
            .ok()
            .and_then(|json| serde_json::from_slice::<Vec<Written>>(&json).ok())
            .unwrap_or_default();
        let saved: Vec<SavedOffer> = list
            .into_iter()
            .map(|offer| SavedOffer {
                room: self.reader.keys.room(&offer.room).0,
                sender: self.reader.keys.user(&offer.sender).0,
                bundle: self.bundles.number(offer.bundle),
                known: offer.known,
                dismissed: offer.dismissed,
            })
            .collect();
        self.offers = Offers::restored(&saved, self.offers.next_key());
        self.written = self.offers.saved();
    }

    /// Looks into the SDK's store for what the people with offers sent since:
    /// a bundle can come while nobody listens.
    async fn look_for_newer(&mut self) {
        let offers: Vec<(u64, u64)> = self
            .offers
            .offers()
            .iter()
            .map(|offer| (offer.room, offer.sender))
            .collect();
        for (room, sender) in offers {
            if let Some((room, sender)) = self.ids(room, sender) {
                self.arrived(&room, &sender).await;
            }
        }
    }

    fn ids(&self, room: u64, sender: u64) -> Option<(OwnedRoomId, OwnedUserId)> {
        let room = self.reader.keys.room_id(RoomKey(room))?;
        Some((room, self.reader.keys.user_id(UserKey(sender))?))
    }

    /// The details the SDK's store has of `sender`'s bundle for `room`.
    async fn details(&self, room: &RoomId, sender: &UserId) -> Option<StoredRoomKeyBundleData> {
        let store = &self.reader.parts.store;
        store
            .get_received_room_key_bundle_data(room, sender)
            .await
            .ok()?
    }

    /// A bundle of `sender` for `room` is in the SDK's store.
    async fn arrived(&mut self, room: &RoomId, sender: &UserId) {
        // First, since the SDK clears it once it took a bundle.
        let invite = self.invite(room).await;
        let Some(details) = self.details(room, sender).await else {
            return;
        };
        let facts = ArrivalFacts {
            whose: self.reader.whose(sender),
            ignored: self.reader.client.is_user_ignored(sender).await,
            known: self.known(room, sender).await,
            invite,
        };
        let bundle = self.bundles.number(digest(&details.bundle_data.file));
        let room = self.reader.keys.room(room).0;
        let sender = self.reader.keys.user(sender).0;
        let before = self.offers.offers().len();
        let _nothing = self.offers.step(OfferInput::Arrived {
            room,
            sender,
            bundle,
            facts,
        });
        tracing::debug!(
            name: log_events::ACCOUNT_HISTORY_OFFERED,
            known = facts.known,
            before,
            after = self.offers.offers().len()
        );
    }

    /// The invitation to `room` whose inviter's bundle the SDK takes by
    /// itself.
    async fn invite(&self, room: &RoomId) -> Option<InviteTaken> {
        let client = &self.reader.client;
        let details = client.get_pending_key_bundle_details_for_room(room).await;
        let details = details.ok()??;
        let since = details.invite_accepted_at.to_system_time()?.elapsed().ok();
        Some(InviteTaken {
            by: self.reader.keys.user(&details.inviter).0,
            ms_ago: since.map(|since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX)),
        })
    }

    /// Whether the account has reason to hear from `user`: they are in a room
    /// it has joined, `room` first, or the user has verified them. As far as
    /// the store has the rooms' members.
    async fn known(&self, room: &RoomId, user: &UserId) -> bool {
        let mut joined = self.reader.client.joined_rooms();
        joined.sort_by_key(|joined| joined.room_id() != room);
        is_in(&joined, user).await || self.reader.identity(user).await == PersonIdentity::Verified
    }

    /// What is known now of an offer of `sender` for `room`.
    async fn facts(&self, room: &RoomId, sender: &UserId) -> OfferFacts {
        let client = &self.reader.client;
        let known = client.get_room(room);
        let member = match &known {
            Some(room) => room.get_member_no_sync(sender).await.ok().flatten(),
            None => None,
        };
        let details = self.details(room, sender).await;
        let device = match details {
            Some(details) => {
                let devices = self.reader.devices(sender).await;
                let device = devices
                    .iter()
                    .find(|device| device.curve25519_key() == Some(details.sender_key));
                match device {
                    None => SenderDevice::Unknown,
                    Some(device) if device.is_cross_signed_by_owner() => SenderDevice::Signed,
                    Some(_) => SenderDevice::NotSigned,
                }
            }
            None => SenderDevice::Unknown,
        };
        OfferFacts {
            whose: self.reader.whose(sender),
            membership: known.map(|room| crate::account::actor::membership(room.state())),
            their_membership: member.and_then(|member| membership(member.membership())),
            ignored: client.is_user_ignored(sender).await,
            device,
            identity: self.reader.identity(sender).await,
        }
    }

    /// Forgets the offers of rooms the account has left, and notes where
    /// somebody may have come. What else changed in a room is asked anew when
    /// it is shown.
    fn rooms_changed(&mut self, update: &RoomUpdates) {
        if !matches!(self.touched, Touched::Everywhere) && self.unknown().next().is_some() {
            let rooms = update.joined.keys().cloned();
            match &mut self.touched {
                Touched::Rooms(touched) => touched.extend(rooms),
                Touched::Nowhere | Touched::Everywhere => {
                    self.touched = Touched::Rooms(rooms.collect());
                }
            }
        }
        for room in update.left.keys() {
            let room = self.reader.keys.room(room).0;
            let _nothing = self.offers.step(OfferInput::Left { room });
        }
    }

    /// The same after updates were missed: by the rooms as the store has
    /// them. A room it doesn't have is one the account is not in yet.
    fn rooms_missed(&mut self) {
        self.touched = Touched::Everywhere;
        let rooms: HashSet<u64> = self.offers.offers().iter().map(|o| o.room).collect();
        for room in rooms {
            let known = self
                .reader
                .keys
                .room_id(RoomKey(room))
                .and_then(|id| self.reader.client.get_room(&id));
            if known.is_some_and(|room| room.state() == matrix_sdk::RoomState::Left) {
                let _nothing = self.offers.step(OfferInput::Left { room });
            }
        }
    }

    /// Forgets the offers of people the account ignores now.
    async fn people_changed(&mut self) {
        self.touched = Touched::Everywhere;
        let senders: HashSet<u64> = self.offers.offers().iter().map(|o| o.sender).collect();
        for sender in senders {
            let Some(user) = self.reader.keys.user_id(UserKey(sender)) else {
                continue;
            };
            if self.reader.client.is_user_ignored(&user).await {
                let _nothing = self.offers.step(OfferInput::Ignored { sender });
            }
        }
    }

    async fn take_note(&mut self, note: Note, arrivals: &mut Arrivals) {
        match note {
            Note::Opened(room) => {
                self.open.entry(room).or_default();
            }
            Note::Closed(room) => {
                self.open.remove(&room);
            }
            Note::Members => self.touched = Touched::Everywhere,
            Note::NotNow { key } => {
                let _nothing = self.offers.step(OfferInput::NotNow { key });
            }
            Note::Take {
                key,
                shown_as,
                waits,
            } => self.ask_for_devices(key, shown_as, waits),
            Note::Asked {
                key,
                shown_as,
                waits,
            } => self.approved(key, shown_as, waits).await,
            Note::Read {
                key,
                bundle,
                details,
                file,
                waits,
            } => {
                // Whatever has arrived by now counts before the keys do.
                while let Some(Some(info)) = arrivals.next().now_or_never() {
                    self.arrived(&info.room_id, &info.sender).await;
                }
                if self.offers.wanted(key, bundle) {
                    self.file_read(key, &details, file, waits).await;
                } else {
                    waits.answer(Err(TakeError::Gone));
                }
            }
        }
    }

    fn offer(&self, key: u64) -> Option<(OwnedRoomId, OwnedUserId)> {
        let offer = self.offers.offers().iter().find(|offer| offer.key == key)?;
        self.ids(offer.room, offer.sender)
    }

    /// Asks the homeserver for the sender's devices before the approval is
    /// judged, beside the other inputs. An answer that doesn't come ends it.
    fn ask_for_devices(&mut self, key: u64, shown_as: KnownAs, waits: Waits) {
        let Some((_, sender)) = self.offer(key) else {
            waits.answer(Err(TakeError::Gone));
            return;
        };
        let reader = self.reader.clone();
        let notify = self.notify.clone();
        self.start(async move {
            if reader.ask_for_devices(&sender).await.is_err() {
                waits.answer(Err(TakeError::ForNow));
                return;
            }
            let _ended = notify.send(Note::Asked {
                key,
                shown_as,
                waits,
            });
        });
    }

    fn start(&mut self, work: impl Future<Output = ()> + Send + 'static) {
        while self.work.try_join_next().is_some() {}
        self.work.spawn(work.in_current_span());
    }

    /// The user approved an offer: fetches it, if the core says so.
    async fn approved(&mut self, key: u64, shown_as: KnownAs, waits: Waits) {
        let Some((room, sender)) = self.offer(key) else {
            waits.answer(Err(TakeError::Gone));
            return;
        };
        let now = self.facts(&room, &sender).await;
        let action = self
            .offers
            .step(OfferInput::Approved { key, shown_as, now });
        let bundle = match action {
            OfferAction::Fetch { bundle, .. } => bundle,
            OfferAction::Refused { why, .. } => {
                waits.answer(Err(TakeError::Refused(why)));
                return;
            }
            OfferAction::ShowAgain { known_as, .. } => {
                waits.answer(Ok(Taken::ShowAgain(known_as)));
                return;
            }
            // The offer is dismissed, or being fetched for another press.
            OfferAction::Nothing | OfferAction::Ended { .. } => {
                waits.answer(Err(TakeError::Gone));
                return;
            }
        };
        let Some(details) = self.details(&room, &sender).await else {
            self.ended(key, FetchEnd::FailedForGood);
            waits.answer(Err(TakeError::ForGood));
            return;
        };
        let stored = self.bundles.number(digest(&details.bundle_data.file));
        if !self.offers.wanted(key, stored) {
            // They sent another one since, which is an offer of its own.
            self.arrived(&room, &sender).await;
            waits.answer(Err(TakeError::Gone));
            return;
        }
        let reader = self.reader.clone();
        let notify = self.notify.clone();
        self.start(async move {
            let file = read_file(&reader, &details.bundle_data.file).await;
            let _ended = notify.send(Note::Read {
                key,
                bundle,
                details: Box::new(details),
                file: file.map(Box::new),
                waits,
            });
        });
    }

    fn ended(&mut self, key: u64, end: FetchEnd) {
        let _said = self.offers.step(OfferInput::Ended { key, end });
    }

    /// The file of a wanted offer is here, or not: imports what the core
    /// takes of it.
    async fn file_read(
        &mut self,
        key: u64,
        details: &StoredRoomKeyBundleData,
        file: Result<Box<RoomKeyBundle>, FetchEnd>,
        waits: Waits,
    ) {
        let imported = match file {
            Ok(bundle) => self.import(details, *bundle).await,
            Err(end) => Err(end),
        };
        let (end, outcome) = match imported {
            Ok(sessions) => (FetchEnd::Done, Ok(Taken::Here { sessions })),
            Err(FetchEnd::FailedForNow) => (FetchEnd::FailedForNow, Err(TakeError::ForNow)),
            Err(end) => (end, Err(TakeError::ForGood)),
        };
        self.ended(key, end);
        waits.answer(outcome);
    }

    /// Imports the keys the core takes of `bundle`, tells everyone who waits
    /// for keys, and says how many came that were not here.
    async fn import(
        &self,
        details: &StoredRoomKeyBundleData,
        mut bundle: RoomKeyBundle,
    ) -> Result<usize, FetchEnd> {
        let room = &details.bundle_data.room_id;
        let taken = match bundle_keys(&self.bundled(room, &bundle).await) {
            BundleAnswer::Take(places) => places,
            BundleAnswer::TooManyKeys | BundleAnswer::NothingUsable => {
                return Err(FetchEnd::FailedForGood);
            }
        };
        let taken: HashSet<usize> = taken.into_iter().collect();
        let mut place = 0;
        bundle.room_keys.retain(|_| {
            place += 1;
            taken.contains(&(place - 1))
        });
        // The core has not seen these, and the SDK would take them all.
        bundle.withheld.clear();
        let sessions: Vec<String> = bundle
            .room_keys
            .iter()
            .map(|key| key.session_id.clone())
            .collect();
        let machine = self.reader.machine().await.ok_or(FetchEnd::FailedForNow)?;
        let mut came = Box::pin(machine.store().room_keys_received_stream());
        machine
            .store()
            .receive_room_key_bundle(details, bundle, |_, _| {})
            .await
            .map_err(|_store| FetchEnd::FailedForNow)?;
        // The call says nothing where it took no key.
        let mut new = Vec::new();
        while let Some(Some(Ok(keys))) = came.next().now_or_never() {
            new.extend(keys.into_iter().map(|key| key.session_id));
        }
        if new.is_empty() && !self.held(room, &sessions).await {
            return Err(FetchEnd::FailedForGood);
        }
        self.tell(room, &new);
        Ok(new.len())
    }

    /// What the core asks about each key of a bundle.
    async fn bundled(&self, room: &RoomId, bundle: &RoomKeyBundle) -> Vec<BundledKey> {
        let own = match self.reader.client.user_id() {
            Some(own) => self.reader.devices(own).await,
            None => Vec::new(),
        };
        let mut sessions: HashMap<&str, u64> = HashMap::new();
        bundle
            .room_keys
            .iter()
            .map(|key| {
                let next = sessions.len() as u64;
                BundledKey {
                    for_room: key.room_id == room,
                    own_sender_key: own
                        .iter()
                        .any(|device| device.curve25519_key() == Some(key.sender_key)),
                    own_signing_key: own.iter().any(|device| {
                        device.ed25519_key().is_some_and(|own| {
                            key.sender_claimed_keys
                                .iter()
                                .any(|(_, claimed)| claimed.ed25519() == Some(own))
                        })
                    }),
                    session: *sessions.entry(&key.session_id).or_insert(next),
                }
            })
            .collect()
    }

    /// Whether the store has each of `sessions`.
    async fn held(&self, room: &RoomId, sessions: &[String]) -> bool {
        for session in sessions {
            let store = &self.reader.parts.store;
            if !matches!(
                store.get_inbound_group_session(room, session).await,
                Ok(Some(_))
            ) {
                return false;
            }
        }
        true
    }

    /// Tells everyone who waits for keys which came: the SDK's event cache,
    /// whose machine doesn't know, and Kyubi's own listeners.
    fn tell(&self, room: &RoomId, sessions: &[String]) {
        if sessions.is_empty() {
            return;
        }
        if let Some(cache) = self.reader.client.event_cache() {
            cache.request_decryption(DecryptionRetryRequest {
                room_id: room.to_owned(),
                utd_session_ids: sessions.iter().cloned().collect(),
                refresh_info_session_ids: std::collections::BTreeSet::new(),
            });
        }
        let _nobody = self.reader.parts.imported.0.send(Imported {
            room: room.to_owned(),
            sessions: sessions.into(),
        });
    }

    /// Writes the list down where it changed, and shows the open rooms what
    /// they show now.
    async fn settle(&mut self) {
        self.known_now().await;
        self.accepted().await;
        self.bundles.keep(&self.offers);
        let saved = self.offers.saved();
        if saved != self.written && self.write(&saved).await {
            self.written = saved;
        }
        let rooms: Vec<RoomKey> = self.open.keys().copied().collect();
        for room in rooms {
            self.show(room).await;
        }
    }

    /// The offers of people the account had no reason to hear from.
    fn unknown(&self) -> impl Iterator<Item = (u64, u64)> {
        let offers = self.offers.offers().iter();
        offers
            .filter(|offer| !offer.known && offer.phase == OfferPhase::Waiting)
            .map(|offer| (offer.room, offer.sender))
    }

    /// Gives the offers of people the account now has reason to hear from
    /// once more, so that they don't go first where there are too many.
    async fn known_now(&mut self) {
        let touched = std::mem::take(&mut self.touched);
        let rooms: Vec<Room> = match &touched {
            Touched::Nowhere => return,
            Touched::Rooms(ids) => {
                let client = &self.reader.client;
                ids.iter().filter_map(|id| client.get_room(id)).collect()
            }
            Touched::Everywhere => Vec::new(),
        };
        let unknown: Vec<(u64, u64)> = self.unknown().collect();
        for (room, sender) in unknown {
            let Some((room, sender)) = self.ids(room, sender) else {
                continue;
            };
            let known = match touched {
                Touched::Everywhere => self.known(&room, &sender).await,
                Touched::Rooms(_) | Touched::Nowhere => is_in(&rooms, &sender).await,
            };
            if known {
                self.arrived(&room, &sender).await;
            }
        }
    }

    /// Drops the offers of whoever's invitation the account accepted since:
    /// the SDK takes theirs.
    async fn accepted(&mut self) {
        let rooms: HashSet<u64> = self.offers.offers().iter().map(|o| o.room).collect();
        for room in rooms {
            let Some(id) = self.reader.keys.room_id(RoomKey(room)) else {
                continue;
            };
            if let Some(invite) = self.invite(&id).await
                && invite
                    .ms_ago
                    .is_some_and(|ms| ms < kyubi_core::history_share::SDK_TAKES_MS)
            {
                let sender = invite.by;
                let _nothing = self
                    .offers
                    .step(OfferInput::InvitationAccepted { room, sender });
            }
        }
    }

    async fn write(&self, saved: &[SavedOffer]) -> bool {
        let list: Vec<Written> = saved
            .iter()
            .filter_map(|offer| {
                let (room, sender) = self.ids(offer.room, offer.sender)?;
                Some(Written {
                    room,
                    sender,
                    bundle: self.bundles.digest(offer.bundle)?,
                    known: offer.known,
                    dismissed: offer.dismissed,
                })
            })
            .collect();
        let sealed = serde_json::to_vec(&list)
            .ok()
            .and_then(|json| seal(self.key.as_bytes(), Purpose::HistoryOffers, &json).ok());
        let Some(sealed) = sealed else { return false };
        let store = self.reader.client.state_store();
        store.set_custom_value(OFFERS_KEY, sealed).await.is_ok()
    }

    /// Tells the window what an open room shows, where that changed.
    async fn show(&mut self, room: RoomKey) {
        let of_room = self.offers.offers().iter().filter(|o| o.room == room.0);
        let offers: Vec<(u64, u64)> = of_room.map(|o| (o.key, o.sender)).collect();
        let mut facts = Vec::with_capacity(offers.len());
        if !offers.is_empty() {
            self.read_members(room);
        }
        for (key, sender) in offers {
            if let Some((room, sender)) = self.ids(room.0, sender) {
                let now = self.facts(&room, &sender).await;
                facts.push(FreshFacts { key, now });
            }
        }
        let mut shown = Vec::new();
        for offered in self.offers.shown(room.0, &facts) {
            let offer = offered.offer;
            let Some((id, sender)) = self.ids(offer.room, offer.sender) else {
                continue;
            };
            let member = match self.reader.client.get_room(&id) {
                Some(room) => room.get_member_no_sync(&sender).await.ok().flatten(),
                None => None,
            };
            shown.push(OfferedHistory {
                key: offer.key,
                user: UserKey(offer.sender),
                name: member.and_then(|member| member.display_name().map(ToOwned::to_owned)),
                user_id: sender.to_string(),
                known_as: offered.known_as,
                phase: offer.phase,
            });
        }
        if let Some(told) = self.open.get_mut(&room)
            && *told != shown
        {
            told.clone_from(&shown);
            let offers = shown;
            let _closed = self
                .events
                .send(AccountEvent::OfferedHistory { room, offers });
        }
    }

    /// Reads the members of an open room with offers, once: whether a sender
    /// is in the room is known only then.
    fn read_members(&mut self, room: RoomKey) {
        let known = self
            .reader
            .keys
            .room_id(room)
            .and_then(|id| self.reader.client.get_room(&id));
        let Some(joined) = known else { return };
        if joined.are_members_synced() || !self.members.insert(room) {
            return;
        }
        let notify = self.notify.clone();
        self.start(async move {
            if joined.sync_members().await.is_ok() {
                let _ended = notify.send(Note::Members);
            }
        });
    }
}

/// Whether `user` has joined one of `rooms`, as the store has them.
async fn is_in(rooms: &[Room], user: &UserId) -> bool {
    for room in rooms {
        let member = room.get_member_no_sync(user).await.ok().flatten();
        let here = member.and_then(|member| membership(member.membership()));
        if here == Some(Membership::Joined) {
            return true;
        }
    }
    false
}

/// Reads the file of a bundle from the homeserver, for as long as the core
/// agrees to its length, decrypts it and reads it as a bundle (inventory row
/// 88).
async fn read_file(reader: &Reader, file: &EncryptedFile) -> Result<RoomKeyBundle, FetchEnd> {
    let read = tokio::time::timeout(FILE_WAITS, download(reader, file))
        .await
        .map_err(|_late| FetchEnd::FailedForNow)??;
    let mut plain = Zeroizing::new(Vec::with_capacity(read.len()));
    let mut read = Cursor::new(read);
    AttachmentDecryptor::new(&mut read, file.clone().into())
        .map_err(|_malformed| FetchEnd::FailedForGood)?
        .read_to_end(&mut plain)
        .map_err(|_wrong_hash| FetchEnd::FailedForGood)?;
    serde_json::from_slice(&plain).map_err(|_no_bundle| FetchEnd::FailedForGood)
}

async fn download(reader: &Reader, file: &EncryptedFile) -> Result<Vec<u8>, FetchEnd> {
    let client = &reader.client;
    let versions: SupportedVersions = client
        .supported_versions()
        .await
        .map_err(|_no_answer| FetchEnd::FailedForNow)?;
    let request = get_content::v1::Request::from_uri(&file.url)
        .map_err(|_malformed| FetchEnd::FailedForGood)?;
    if !get_content::v1::Request::PATH_BUILDER.is_supported(&versions) {
        return Err(FetchEnd::FailedForNow);
    }
    let token = client.access_token().ok_or(FetchEnd::FailedForNow)?;
    let token = Zeroizing::new(token);
    let request = request
        .try_into_http_request::<Vec<u8>>(
            client.homeserver().as_str(),
            SendAccessToken::IfRequired(&token),
            Cow::Owned(versions),
        )
        .map_err(|_malformed| FetchEnd::FailedForGood)?;
    let url = request.uri().to_string();
    let file = reader
        .parts
        .downloads
        .read(&url, &token, download_goes_on)
        .await;
    file.map_err(|why| match why {
        kyubi_net::DownloadError::TooLong | kyubi_net::DownloadError::Status(404 | 410) => {
            FetchEnd::FailedForGood
        }
        kyubi_net::DownloadError::Status(_) | kyubi_net::DownloadError::Failed => {
            FetchEnd::FailedForNow
        }
    })
}

#[cfg(test)]
#[path = "../history_share_tests.rs"]
mod tests;
