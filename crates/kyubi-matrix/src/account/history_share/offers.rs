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
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use futures_util::{FutureExt as _, Stream, StreamExt as _};
use kyubi_core::history_ahead::{
    AcceptedSpace, Door, RoomOpen, Unasked, UnaskedFacts, taken_unasked,
};
use kyubi_core::history_share::{
    ArrivalFacts, BundleAnswer, BundledKey, FetchEnd, FreshFacts, InviteTaken, KnownAs, Offer,
    OfferAction, OfferFacts, OfferInput, OfferPhase, OfferRefusal, Offers, SavedOffer,
    SenderDevice, bundle_keys, download_goes_on,
};
use kyubi_core::room_list::Membership;
use kyubi_core::tasks::put_off;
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

use super::ahead::door;
use super::own_joins::{Joined, OwnJoinings};
use super::{Imported, Reader, membership};
use crate::account::actor::{AccountEvent, BusyGuard};
use crate::account::rows::{RoomKey, UserKey};
use crate::log_events;
use crate::storage::StoreKey;
use crate::storage::sealed::{Purpose, open, seal};

/// Where the list lies in the account's state store.
const OFFERS_KEY: &[u8] = b"rooms.history_offers.v1";

/// Where the notes of this device's own joinings lie there.
const OWN_JOINS_KEY: &[u8] = b"rooms.own_joins.v1";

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
    /// The user approved it before, and it is being fetched.
    #[error("the offer is being fetched")]
    UnderWay,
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
        Err(TakeError::UnderWay) => "under_way",
        Err(TakeError::Refused(why)) => offer_refusal_name(*why),
        Err(TakeError::ForNow) => "failed_for_now",
        Err(TakeError::ForGood) => "failed_for_good",
    }
}

/// Whoever waits for the end of a take, and the account's busy count with
/// it.
pub(in crate::account) struct Waits {
    /// Who asked for it; nobody where it is taken without a question.
    asked: Option<(oneshot::Sender<TakeOutcome>, BusyGuard)>,
    /// How often the file didn't come before.
    had: u32,
    /// Lives for as long as the take does.
    _alive: Arc<()>,
}

impl Waits {
    pub(in crate::account) fn asked(done: oneshot::Sender<TakeOutcome>, busy: BusyGuard) -> Self {
        Self {
            asked: Some((done, busy)),
            had: 0,
            _alive: Arc::default(),
        }
    }

    /// Nobody waits (D1107). What is given back lives as long as the take.
    fn unasked() -> (Self, Weak<()>) {
        let alive = Arc::default();
        let under_way = Arc::downgrade(&alive);
        let waits = Self {
            asked: None,
            had: 0,
            _alive: alive,
        };
        (waits, under_way)
    }

    fn answer(self, outcome: TakeOutcome) {
        log_events::ended!(
            outcome.is_ok(), info | warn,
            name: log_events::ACCOUNT_HISTORY_TAKEN,
            asked = self.asked.is_some(),
            outcome = outcome_name(&outcome)
        );
        if let Some((done, _busy)) = self.asked {
            let _gone = done.send(outcome);
        }
    }
}

/// How long an offer from whoever invited the account to a space isn't asked
/// about while the homeserver is asked who they are. The SDK repeats that for
/// minutes where the homeserver fails.
const INVITER_WAIT: Duration = Duration::from_secs(30);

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
        file: Result<Box<RoomKeyBundle>, NotRead>,
        waits: Waits,
    },
    /// The pause is over after the file of an offer that is taken without a
    /// question didn't come.
    Again { key: u64, waits: Waits },
    /// The members of a room were read, or somebody's devices.
    Members,
    /// The user opened a room, or came back to it.
    Visited(RoomKey),
    /// They are not there any more.
    Left(RoomKey),
    /// This device joined a room.
    Joined(Joined),
    /// It accepted this person's invitation to a space, whose identity can be
    /// read now.
    Accepted { space: OwnedRoomId, by: OwnedUserId },
    /// The homeserver takes long to say who that person is.
    Unanswered { space: OwnedRoomId },
    /// A take that nobody asked for could not begin.
    Over,
}

/// Why a bundle's file was not read.
pub(in crate::account) struct NotRead {
    end: FetchEnd,
    /// Whether another try soon may go better: the connection broke, or the
    /// homeserver failed. Not where it asked for a pause or took too long.
    soon: bool,
}

impl From<FetchEnd> for NotRead {
    fn from(end: FetchEnd) -> Self {
        Self { end, soon: false }
    }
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
    declined: bool,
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
    let mut hash = blake3::Hasher::new();
    // Straight into the hash: the file's key stands in the details, and is
    // written nowhere else. Neither the hash nor these details can fail.
    let _written = serde_json::to_writer(&mut hash, file);
    *hash.finalize().as_bytes()
}

type Arrivals = Pin<Box<dyn Stream<Item = RoomKeyBundleInfo> + Send>>;

/// The rooms in which something changed since they were looked at.
#[derive(Default)]
enum Touched {
    #[default]
    Nowhere,
    Rooms(HashSet<OwnedRoomId>),
    /// Every room, and whom the user has verified.
    Everywhere,
}

impl Touched {
    fn add(&mut self, rooms: impl Iterator<Item = OwnedRoomId>) {
        match self {
            Self::Everywhere => {}
            Self::Rooms(touched) => touched.extend(rooms),
            Self::Nowhere => {
                let rooms: HashSet<OwnedRoomId> = rooms.collect();
                if !rooms.is_empty() {
                    *self = Self::Rooms(rooms);
                }
            }
        }
    }
}

/// A look whether the account now has reason to hear from people it knew
/// nothing of, one person at a time: anybody can send bundles that name
/// invented rooms, and what the user presses must not wait for them all.
struct Search {
    /// The rooms to look in, or everywhere.
    rooms: Option<Vec<Room>>,
    /// Whom to look for yet, each once.
    senders: Vec<u64>,
}

/// What the core said of taking an offer without a question, and of what.
struct Judged {
    answer: Unasked,
    facts: UnaskedFacts,
    door: Door,
    accepted: Vec<AcceptedSpace>,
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
    /// The rooms whose timeline is open, with what was told of each since.
    open: HashMap<RoomKey, Option<Vec<OfferedHistory>>>,
    /// The rooms whose members were asked for.
    members: HashSet<RoomKey>,
    /// The people of open rooms whose devices were asked for.
    devices: HashSet<OwnedUserId>,
    /// The rooms in which somebody may have come since the last search.
    touched: Touched,
    /// The rooms with offers that the account may have joined by an
    /// invitation since `accepted` looked.
    joined: Touched,
    search: Option<Search>,
    /// What this device joined itself, and whose invitations it accepted.
    own: OwnJoinings,
    /// The key the next offer had when the user last opened each open room:
    /// every offer below it was there by then.
    visited: HashMap<RoomKey, u64>,
    /// The offers taken without a question since the user last opened their
    /// rooms, each tried once. Those still under way are not shown.
    unasked: HashMap<u64, Weak<()>>,
    /// The room the user is in now.
    there: Option<RoomKey>,
    /// The spaces to which this device accepted an invitation, and whose, while
    /// the homeserver is asked for that person's identity. Until then nobody
    /// knows whether what they offer is taken without a question.
    accepting: Vec<(OwnedRoomId, OwnedUserId)>,
    work: JoinSet<()>,
}

/// The first key of a start's offers. Every start has 2^40 of its own, so a
/// notice that a window still has from before names none of the new offers.
fn first_key() -> u64 {
    static STARTS: AtomicU64 = AtomicU64::new(0);
    STARTS.fetch_add(1, Ordering::Relaxed) << 40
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
            offers: Offers::restored(&[], first_key()),
            bundles: Bundles::default(),
            written: Vec::new(),
            open: HashMap::new(),
            members: HashSet::new(),
            devices: HashSet::new(),
            touched: Touched::Everywhere,
            joined: Touched::Everywhere,
            search: None,
            own: OwnJoinings::default(),
            visited: HashMap::new(),
            unasked: HashMap::new(),
            there: None,
            accepting: Vec::new(),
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
        let mut people = self.reader.people_changes().await;
        self.read().await;
        self.read_own().await;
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
                    Ok(update) => {
                        self.rooms_changed(&update);
                        self.left(&update).await;
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => self.rooms_missed(),
                    Err(broadcast::error::RecvError::Closed) => return,
                },
                Some(_) = people.next() => {
                    // One answer of the homeserver says so several times.
                    while let Some(Some(_)) = people.next().now_or_never() {}
                    self.people_changed().await;
                }
                note = self.notes.recv() => {
                    let Some(note) = note else { return };
                    self.take_note(note, &mut arrivals).await;
                }
                () = std::future::ready(()), if self.search.is_some() => {
                    if !self.look_for_one().await {
                        continue;
                    }
                }
            }
            self.settle().await;
        }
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
                declined: offer.declined,
            })
            .collect();
        self.offers = Offers::restored(&saved, self.offers.next_key());
        self.written = self.offers.saved();
    }

    /// Reads which rooms this device joined. Without that every offer waits
    /// for a yes.
    async fn read_own(&mut self) {
        let store = self.reader.client.state_store();
        let Ok(Some(sealed)) = store.get_custom_value(OWN_JOINS_KEY).await else {
            return;
        };
        let own = open(self.key.as_bytes(), Purpose::OwnJoins, &sealed);
        let own = own.ok().and_then(|json| serde_json::from_slice(&json).ok());
        self.own = own.unwrap_or_default();
    }

    async fn write_own(&self) {
        let sealed = serde_json::to_vec(&self.own)
            .ok()
            .and_then(|json| seal(self.key.as_bytes(), Purpose::OwnJoins, &json).ok());
        if let Some(sealed) = sealed {
            let store = self.reader.client.state_store();
            // Where it can't be written, a restart asks about these offers.
            let _unwritten = store.set_custom_value(OWN_JOINS_KEY, sealed).await;
        }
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
            whose: self.reader.whose(sender).await,
            ignored: self.reader.client.is_user_ignored(sender).await,
            known: self.known(Some(room), sender).await,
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
    async fn known(&self, room: Option<&RoomId>, user: &UserId) -> bool {
        let client = &self.reader.client;
        let mut joined = client.joined_rooms();
        joined.sort_by_key(|joined| Some(joined.room_id()) != room);
        if is_in(&joined, user).await {
            return true;
        }
        let identity = client.encryption().get_user_identity(user).await;
        identity
            .ok()
            .flatten()
            .is_some_and(|identity| identity.is_verified())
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
            whose: self.reader.whose(sender).await,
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
        if self.unknown().next().is_some() {
            self.touched.add(update.joined.keys().cloned());
        }
        let offered: HashSet<u64> = self.offers.offers().iter().map(|o| o.room).collect();
        if !offered.is_empty() {
            let keys = &self.reader.keys;
            let rooms = update.joined.keys();
            let rooms = rooms.filter(|room| offered.contains(&keys.room(room).0));
            self.joined.add(rooms.cloned());
        }
        for room in update.left.keys() {
            let room = self.reader.keys.room(room).0;
            let _nothing = self.offers.step(OfferInput::Left { room });
        }
    }

    /// Forgets this device's own joining of the rooms the account has left.
    async fn left(&mut self, update: &RoomUpdates) {
        let mut any = false;
        for room in update.left.keys() {
            any |= self.own.left(room);
        }
        if any {
            self.write_own().await;
        }
    }

    /// The same after updates were missed: by the rooms as the store has
    /// them. A room it doesn't have is one the account is not in yet.
    fn rooms_missed(&mut self) {
        self.touched = Touched::Everywhere;
        self.joined = Touched::Everywhere;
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
                // Told again whatever it is: a window that opens a room anew
                // may still have what held the last time.
                self.open.insert(room, None);
            }
            Note::Closed(room) => {
                self.open.remove(&room);
                self.visited.remove(&room);
            }
            Note::Left(room) => {
                self.there = self.there.filter(|there| *there != room);
            }
            Note::Visited(room) => {
                self.there = Some(room);
                self.visited.insert(room, self.offers.next_key());
                let of_room = self.offers.offers().iter().filter(|o| o.room == room.0);
                let of_room: HashSet<u64> = of_room.map(|offer| offer.key).collect();
                self.unasked.retain(|key, under_way| {
                    !of_room.contains(key) || under_way.strong_count() > 0
                });
            }
            Note::Joined(joined) => self.own_joined(&joined).await,
            Note::Unanswered { space } => self.accepting.retain(|(of, _)| *of != space),
            Note::Accepted { space, by } => {
                self.accepting.retain(|(of, _)| *of != space);
                if let Some(identity) = self.reader.identity_key(&by).await {
                    self.own.accepted(space, by, identity);
                    self.write_own().await;
                }
            }
            Note::Over => {}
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
            Note::Again { key, waits } => self.again(key, waits).await,
        }
    }

    /// Takes an offer once more whose file didn't come, if it is still one to
    /// take without a question as things stand now (B1498).
    async fn again(&mut self, key: u64, waits: Waits) {
        let offer = self.offers.offers().iter().find(|offer| offer.key == key);
        // It may be gone, done with, or being fetched since.
        let Some(offer) = offer.filter(|offer| matches!(offer.phase, OfferPhase::Failed)) else {
            waits.answer(Err(TakeError::Gone));
            return;
        };
        // As it stood before the file was asked for.
        let offer = Offer {
            phase: OfferPhase::Waiting,
            ..*offer
        };
        let room = RoomKey(offer.room);
        if self.open.contains_key(&room)
            && let Some((id, sender)) = self.ids(offer.room, offer.sender)
        {
            let now = self.facts(&id, &sender).await;
            if let Some(Judged {
                answer: Unasked::Take(shown_as),
                ..
            }) = self.judge(&offer, now).await
            {
                self.ask_for_devices(key, shown_as, waits);
                return;
            }
        }
        waits.answer(Err(TakeError::ForNow));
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
                let _ended = notify.send(Note::Over);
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
                let fetching = |offer: &&Offer| {
                    offer.key == key && matches!(offer.phase, OfferPhase::Fetching)
                };
                let under_way = self.offers.offers().iter().find(fetching).is_some();
                waits.answer(Err(if under_way {
                    TakeError::UnderWay
                } else {
                    TakeError::Gone
                }));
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
        file: Result<Box<RoomKeyBundle>, NotRead>,
        mut waits: Waits,
    ) {
        let soon = file.as_ref().is_err_and(|why| why.soon);
        let imported = match file {
            Ok(bundle) => self.import(details, *bundle).await,
            Err(why) => Err(why.end),
        };
        let (end, outcome) = match imported {
            Ok(sessions) => (FetchEnd::Done, Ok(Taken::Here { sessions })),
            Err(FetchEnd::FailedForNow) => (FetchEnd::FailedForNow, Err(TakeError::ForNow)),
            Err(end) => (end, Err(TakeError::ForGood)),
        };
        self.ended(key, end);
        let pause = put_off(0, None, None, waits.had);
        if soon && waits.asked.is_none() && pause.again {
            waits.had += 1;
            let notify = self.notify.clone();
            self.start(async move {
                tokio::time::sleep(Duration::from_millis(pause.until_ms)).await;
                let _ended = notify.send(Note::Again { key, waits });
            });
        } else {
            waits.answer(outcome);
        }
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
        self.start_search();
        self.accepted().await;
        self.bundles.keep(&self.offers);
        let saved = self.offers.saved();
        if saved != self.written && self.write(&saved).await {
            self.written = saved;
        }
        let rooms: Vec<RoomKey> = self.open.keys().copied().collect();
        for room in rooms {
            // Read once for both: what is learned between the two would show a
            // question about an offer that is taken without one (B1427).
            let facts = self.fresh(room).await;
            let coming = self.take_unasked(room, &facts).await;
            self.show(room, &facts, &coming).await;
        }
    }

    /// The offers of people the account had no reason to hear from, but for
    /// those that are done with or being fetched.
    fn unknown(&self) -> impl Iterator<Item = (u64, u64)> {
        let offers = self.offers.offers().iter();
        offers
            .filter(|offer| {
                !offer.known && matches!(offer.phase, OfferPhase::Waiting | OfferPhase::Failed)
            })
            .map(|offer| (offer.room, offer.sender))
    }

    /// Starts to look whether the account now has reason to hear from
    /// anybody it had none to, where something changed since the last look
    /// and that is over.
    fn start_search(&mut self) {
        if self.search.is_some() {
            return;
        }
        let rooms = match std::mem::take(&mut self.touched) {
            Touched::Nowhere => return,
            Touched::Rooms(ids) => {
                let client = &self.reader.client;
                Some(ids.iter().filter_map(|id| client.get_room(id)).collect())
            }
            Touched::Everywhere => None,
        };
        let senders: HashSet<u64> = self.unknown().map(|(_, sender)| sender).collect();
        if !senders.is_empty() {
            let senders = senders.into_iter().collect();
            self.search = Some(Search { rooms, senders });
        }
    }

    /// Looks for one more person, gives their offers once more if the account
    /// has reason to hear from them, so that they don't go first where there
    /// are too many, and says whether anything came of it.
    async fn look_for_one(&mut self) -> bool {
        let Some(search) = &mut self.search else {
            return false;
        };
        let Some(sender) = search.senders.pop() else {
            // What was touched meanwhile is next.
            self.search = None;
            return true;
        };
        let Some(user) = self.reader.keys.user_id(UserKey(sender)) else {
            return false;
        };
        let known = match &self.search {
            Some(Search {
                rooms: Some(rooms), ..
            }) => is_in(rooms, &user).await,
            _ => self.known(None, &user).await,
        };
        if !known {
            return false;
        }
        let unknown = self.unknown().filter(|(_, of)| *of == sender);
        let rooms: Vec<u64> = unknown.map(|(room, _)| room).collect();
        for room in rooms {
            if let Some(room) = self.reader.keys.room_id(RoomKey(room)) {
                self.arrived(&room, &user).await;
            }
        }
        true
    }

    /// Drops the offers of whoever's invitation the account accepted since:
    /// the SDK takes theirs.
    async fn accepted(&mut self) {
        let rooms: HashSet<OwnedRoomId> = match std::mem::take(&mut self.joined) {
            Touched::Nowhere => return,
            Touched::Rooms(rooms) => rooms,
            Touched::Everywhere => {
                let offers = self.offers.offers().iter();
                let keys = &self.reader.keys;
                offers
                    .filter_map(|o| keys.room_id(RoomKey(o.room)))
                    .collect()
            }
        };
        for id in rooms {
            let room = self.reader.keys.room(&id).0;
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
                    declined: offer.declined,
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

    /// This device joined a room or a space.
    async fn own_joined(&mut self, joined: &Joined) {
        self.own.joined(joined);
        self.write_own().await;
        let known = self.reader.client.get_room(&joined.room);
        let Some(by) = joined.by.clone() else {
            return;
        };
        if !known.is_some_and(|room| room.is_space()) {
            return;
        }
        let space = joined.room.clone();
        let reader = self.reader.clone();
        let notify = self.notify.clone();
        self.accepting.push((space.clone(), by.clone()));
        self.start(async move {
            {
                let mut asked = std::pin::pin!(reader.ask_for_devices(&by));
                let answer = tokio::time::timeout(INVITER_WAIT, asked.as_mut()).await;
                if answer.is_err() {
                    let space = space.clone();
                    let _ended = notify.send(Note::Unanswered { space });
                    let _asked = asked.await;
                }
            }
            // Without an answer the identity the store has counts, if any.
            let _ended = notify.send(Note::Accepted { space, by });
        });
    }

    /// Takes the offers of an open room that came with an invitation to a
    /// space (D1107), as the core says. Gives those that nobody is to be asked
    /// about now (B1428): what will be taken once the user is in the room, as
    /// long as they aren't, and what may be once the homeserver has said who
    /// invited the account to the space.
    async fn take_unasked(&mut self, room: RoomKey, facts: &[FreshFacts]) -> HashSet<u64> {
        let mut coming = HashSet::new();
        let there = self.there == Some(room);
        // One that was tried and failed is asked about while they are there.
        let of_room = self.offers.offers().iter().filter(|offer| {
            offer.room == room.0
                && matches!(offer.phase, OfferPhase::Waiting)
                && !(there && self.unasked.contains_key(&offer.key))
        });
        let offers: Vec<Offer> = of_room.copied().collect();
        for offer in offers {
            let Some((_, sender)) = self.ids(offer.room, offer.sender) else {
                continue;
            };
            let Some(fresh) = facts.iter().find(|fresh| fresh.key == offer.key) else {
                continue;
            };
            let Some(judged) = self.judge(&offer, fresh.now).await else {
                return coming;
            };
            let Judged {
                answer,
                facts,
                door,
                mut accepted,
            } = judged;
            match answer {
                Unasked::Take(shown_as) if !self.unasked.contains_key(&offer.key) => {
                    let (waits, under_way) = Waits::unasked();
                    self.unasked.insert(offer.key, under_way);
                    self.ask_for_devices(offer.key, shown_as, waits);
                }
                Unasked::Take(_) | Unasked::WhenOpened if !there => {
                    coming.insert(offer.key);
                }
                Unasked::Take(_) | Unasked::WhenOpened => {}
                Unasked::Ask => {
                    // As it is if the inviter turns out to be who sends this.
                    let asked = self.accepting.iter().filter(|(_, by)| *by == sender);
                    accepted.extend(asked.map(|(space, _)| AcceptedSpace {
                        space: self.reader.keys.room(space).0,
                        by: offer.sender,
                        identity: 0,
                        still_in: true,
                    }));
                    let facts = UnaskedFacts {
                        key: Some(0),
                        ..facts
                    };
                    if taken_unasked(&offer, &facts, &door, &accepted) != Unasked::Ask {
                        coming.insert(offer.key);
                    }
                }
            }
        }
        coming
    }

    /// What the core says of taking an offer without a question, as things
    /// stand. `None` where this device didn't join the room.
    async fn judge(&self, offer: &Offer, now: OfferFacts) -> Option<Judged> {
        let (id, sender) = self.ids(offer.room, offer.sender)?;
        let own = self.own.own(&id)?;
        let reader = &self.reader;
        let known = reader.client.get_room(&id)?;
        let key = reader.identity_key(&sender).await;
        let open = match self.visited.get(&RoomKey(offer.room)) {
            Some(next) if offer.key < *next => RoomOpen::After,
            _ => RoomOpen::Before,
        };
        let facts = UnaskedFacts {
            now,
            key: key.is_some().then_some(0),
            joined_ms_ago: Some(own.0),
            invited_to_room: Some(own.1),
            open,
        };
        let accepted = self
            .own
            .for_core(&reader.client, &reader.keys, key.as_deref(), 0);
        let door = door(reader, &known);
        Some(Judged {
            answer: taken_unasked(offer, &facts, &door, &accepted),
            facts,
            door,
            accepted,
        })
    }

    /// Whether an offer is being taken without a question.
    fn goes_by_itself(&self, offer: u64) -> bool {
        let under_way = self.unasked.get(&offer);
        under_way.is_some_and(|under_way| under_way.strong_count() > 0)
    }

    /// What is known now of each offer of an open room. What is missing about
    /// their senders is asked for.
    async fn fresh(&mut self, room: RoomKey) -> Vec<FreshFacts> {
        let of_room = self.offers.offers().iter().filter(|o| o.room == room.0);
        let offers: Vec<(u64, u64)> = of_room.map(|o| (o.key, o.sender)).collect();
        let mut facts = Vec::with_capacity(offers.len());
        if !offers.is_empty() {
            self.read_members(room);
        }
        for (key, sender) in offers {
            if let Some((room, sender)) = self.ids(room.0, sender) {
                let now = self.facts(&room, &sender).await;
                if now.device == SenderDevice::Unknown
                    && now.their_membership == Some(Membership::Joined)
                    && !now.ignored
                {
                    self.read_devices(&sender);
                }
                facts.push(FreshFacts { key, now });
            }
        }
        facts
    }

    /// Tells the window what an open room shows, where that changed: nothing of
    /// what is `coming` by itself.
    async fn show(&mut self, room: RoomKey, facts: &[FreshFacts], coming: &HashSet<u64>) {
        let mut shown = Vec::new();
        for offered in self.offers.shown(room.0, facts) {
            let offer = offered.offer;
            if self.goes_by_itself(offer.key) || coming.contains(&offer.key) {
                continue;
            }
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
            && told.as_ref() != Some(&shown)
        {
            *told = Some(shown.clone());
            let offers = shown;
            let _closed = self
                .events
                .send(AccountEvent::OfferedHistory { room, offers });
        }
    }

    /// Asks for the devices of a member of an open room who offers messages,
    /// once: the SDK asks for them too, but only after a later sync, and
    /// until then nobody knows whether their device is one they signed.
    fn read_devices(&mut self, sender: &UserId) {
        if !self.devices.insert(sender.to_owned()) {
            return;
        }
        let reader = self.reader.clone();
        let sender = sender.to_owned();
        let notify = self.notify.clone();
        self.start(async move {
            if reader.ask_for_devices(&sender).await.is_ok() {
                let _ended = notify.send(Note::Members);
            }
        });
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
async fn read_file(reader: &Reader, file: &EncryptedFile) -> Result<RoomKeyBundle, NotRead> {
    let read = tokio::time::timeout(FILE_WAITS, download(reader, file))
        .await
        .map_err(|_late| FetchEnd::FailedForNow)??;
    let mut plain = Zeroizing::new(Vec::with_capacity(read.len()));
    let mut read = Cursor::new(read);
    AttachmentDecryptor::new(&mut read, file.clone().into())
        .map_err(|_malformed| FetchEnd::FailedForGood)?
        .read_to_end(&mut plain)
        .map_err(|_wrong_hash| FetchEnd::FailedForGood)?;
    serde_json::from_slice(&plain).map_err(|_no_bundle| FetchEnd::FailedForGood.into())
}

async fn download(reader: &Reader, file: &EncryptedFile) -> Result<Vec<u8>, NotRead> {
    let client = &reader.client;
    let versions: SupportedVersions = client
        .supported_versions()
        .await
        .map_err(|_no_answer| FetchEnd::FailedForNow)?;
    let request = get_content::v1::Request::from_uri(&file.url)
        .map_err(|_malformed| FetchEnd::FailedForGood)?;
    if !get_content::v1::Request::PATH_BUILDER.is_supported(&versions) {
        return Err(FetchEnd::FailedForNow.into());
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
            FetchEnd::FailedForGood.into()
        }
        kyubi_net::DownloadError::Status(500..)
        | kyubi_net::DownloadError::NotReached
        | kyubi_net::DownloadError::Failed => NotRead {
            end: FetchEnd::FailedForNow,
            soon: true,
        },
        kyubi_net::DownloadError::Status(_) => FetchEnd::FailedForNow.into(),
    })
}

#[cfg(test)]
#[path = "../history_share_tests.rs"]
pub(super) mod tests;
