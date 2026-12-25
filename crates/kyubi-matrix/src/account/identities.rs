// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Whose identity changed, what a room says of it and what that holds back
//! ([D870 to D873](../../../../docs/architecture.md#decision-records);
//! [accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md#when-somebodys-identity-changes)).
//!
//! One task of the account ([`Watch`]) reads the identity of everybody the
//! SDK follows once after a start, and of each person again whose identity
//! the SDK says is new or changed. From the store alone: nothing here asks
//! the homeserver, but for the members of a room before the first encrypted
//! message to it, and that only while somebody's changed identity could hold
//! it back. Where a person stands, what a room says, what is held back and
//! what an answer does are the core's answers
//! (`kyubi_core::identity_change`, CK-1 to CK-10).
//!
//! That a verification is owed (D873) is one value in the account's SDK
//! state store, sealed as the drafts are, since the store keeps custom
//! values as given.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::StreamExt as _;
use kyubi_core::identity_change::{
    Answer, Hold, IdentityFacts, Notice, Outgoing, Owed, Seen, Settlement, Standing, held, notice,
    own_alert, remembers, settle, standing, still_owed,
};
use kyubi_core::notify::RoomEncryption;
use kyubi_core::person::SendTo;
use matrix_sdk::ruma::events::room::encryption::SyncRoomEncryptionEvent;
use matrix_sdk::ruma::events::room::member::{MembershipState, SyncRoomMemberEvent};
use matrix_sdk::ruma::{OwnedUserId, UserId};
use matrix_sdk::{Client, Room};
use matrix_sdk_base::crypto::{RoomIdentityProvider as _, UserIdentity};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot, watch};

use super::actor::AccountEvent;
use super::crypto::{CryptoError, CryptoOutcome};
use super::read_only::HeldBack;
use super::rows::{Keys, Person, RoomKey, UserKey};
use crate::log_events;
use crate::storage::StoreKey;
use crate::storage::sealed::{Purpose, open, seal};

/// The state-store key of the verifications that are owed. It names no
/// identifier, and not the client.
const OWED_KEY: &[u8] = b"identity.owed.v1";

/// How long the first encrypted message to a room waits for its members.
const MEMBERS_WAIT: Duration = Duration::from_secs(5);

/// The steps an error of the account's stores names.
const READING: &str = "identity read";
const SETTLING: &str = "change of a remembered identity";
const OWING: &str = "write of an owed verification";

/// The number given last to a person and their master key, in all accounts:
/// none is given a second time.
static LAST: AtomicU64 = AtomicU64::new(0);

/// What became of the identities a notice is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdentityChange {
    /// Somebody the account never verified has another identity.
    Reset,
    /// Somebody the account had verified has another identity.
    Broken,
    /// The account's verification of somebody no longer counts, since its
    /// own identity was reset.
    Lapsed,
}

impl IdentityChange {
    /// Its name in a snapshot and in the log outline.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Reset => "reset",
            Self::Broken => "broken",
            Self::Lapsed => "lapsed",
        }
    }
}

/// One of the people a notice is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedPerson {
    /// Who, as the room knows them.
    pub person: Person,
    /// The identity the notice is about, which an answer gives back.
    pub seen: Seen,
}

/// What an encrypted room says about its members' identities.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentityNotice {
    /// What became of them.
    pub change: IdentityChange,
    /// Whose: one person where it is [`IdentityChange::Broken`], and never
    /// nobody.
    pub people: Vec<ChangedPerson>,
    /// Whether the account sends nothing encrypted into the room meanwhile.
    pub holds: bool,
}

/// An answer of the user's to what the account said of an identity.
#[derive(Debug)]
pub enum IdentityCommand {
    /// Settle a room's notice, for each person it was about.
    Settle {
        /// The answer.
        answer: Answer,
        /// Whom, and the identity that was shown.
        people: Vec<(UserKey, Seen)>,
        /// Answered when it is done for everybody.
        done: oneshot::Sender<CryptoOutcome>,
    },
    /// The user takes note that the account's own identity was replaced.
    NoteOwn {
        /// Answered when that is stored.
        done: oneshot::Sender<CryptoOutcome>,
    },
}

/// How a person stood when a new verification was asked for, as stored.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StoredOwed {
    Broken,
    Lapsed,
}

impl From<Owed> for StoredOwed {
    fn from(owed: Owed) -> Self {
        match owed {
            Owed::Broken => Self::Broken,
            Owed::Lapsed => Self::Lapsed,
        }
    }
}

impl From<StoredOwed> for Owed {
    fn from(owed: StoredOwed) -> Self {
        match owed {
            StoredOwed::Broken => Self::Broken,
            StoredOwed::Lapsed => Self::Lapsed,
        }
    }
}

type OwedPeople = BTreeMap<OwnedUserId, StoredOwed>;

/// What was last read of a person who has an identity.
struct Known {
    /// Their master key.
    master: String,
    /// The number of the two, and where the person stands.
    seen: Seen,
}

/// What the account knows of everybody's identities.
#[derive(Default)]
struct State {
    /// The verifications that are owed; `None` until they are read.
    owed: Option<OwedPeople>,
    /// The people whose identity was read.
    people: HashMap<OwnedUserId, Known>,
    /// Those whose identity could not be read.
    unread: HashSet<OwnedUserId>,
    /// Whom the SDK follows could not be read.
    unlisted: bool,
    /// Somebody's identity was asked for while the account had no room, and
    /// so no way to it.
    roomless: bool,
    /// Whether this device trusts the account's own identity.
    own_verified: bool,
    /// Whether the own identity was replaced by one this device does not
    /// trust.
    own_replaced: bool,
    /// Whether a reset of it runs here.
    resetting: bool,
    /// What the window was told of it.
    own_told: bool,
    /// The rooms that were opened, with what the window was told of each.
    rooms: HashMap<RoomKey, Option<IdentityNotice>>,
}

impl State {
    /// The people something is to be said of, in the order of their user
    /// IDs, which does not change between two readings.
    fn warned(&self) -> Vec<(OwnedUserId, Seen)> {
        let mut warned: Vec<_> = self
            .people
            .iter()
            .filter(|(_, known)| known.seen.standing != Standing::Fine)
            .map(|(user, known)| (user.clone(), known.seen))
            .collect();
        warned.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        warned
    }
}

/// What the [`Watch`] is asked to look at.
enum Look {
    /// A person's identity.
    Person(OwnedUserId),
    /// Everybody's.
    Everybody,
    /// A room that was opened, whose notice the window wants.
    Opened(Room),
    /// A room whose members or encryption changed.
    Room(Room),
    /// The alert about the account's own identity.
    Own,
}

/// The identities of one account's people, for its actor and for the check
/// before each send.
#[derive(Clone)]
pub struct Identities {
    client: Client,
    keys: Keys,
    send_to: SendTo,
    events: mpsc::UnboundedSender<AccountEvent>,
    key: Arc<StoreKey>,
    state: Arc<Mutex<State>>,
    /// Held while a person's identity is read and acted on, so that what an
    /// answer does is done to the identity it was decided about.
    turn: Arc<tokio::sync::Mutex<()>>,
    look: mpsc::UnboundedSender<Look>,
    /// Whether everything the SDK has told of was read.
    settled: watch::Receiver<bool>,
}

/// The task that follows the account's identities.
pub(crate) struct Watch {
    identities: Identities,
    looks: mpsc::UnboundedReceiver<Look>,
    settled: watch::Sender<bool>,
}

impl Identities {
    /// The identities of the account of `client`, and the [`Watch`] that is
    /// to run for them.
    pub(crate) fn new(
        client: Client,
        keys: Keys,
        send_to: super::SendTo,
        events: mpsc::UnboundedSender<AccountEvent>,
        key: Arc<StoreKey>,
    ) -> (Self, Watch) {
        let (look, looks) = mpsc::unbounded_channel();
        let (settled, is_settled) = watch::channel(false);
        let identities = Self {
            client,
            keys,
            send_to: super::person::rule(send_to),
            events,
            key,
            state: Arc::default(),
            turn: Arc::default(),
            look,
            settled: is_settled,
        };
        let watch = Watch {
            identities: identities.clone(),
            looks,
            settled,
        };
        (identities, watch)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn ask(&self, look: Look) {
        let _asked = self.look.send(look);
    }

    /// Has the window told what `room`, which was just opened, says.
    pub(crate) fn opened(&self, room: &Room) {
        self.ask(Look::Opened(room.clone()));
    }

    /// Has `room` looked at again, whose members were loaded.
    pub(crate) fn members_loaded(&self, room: &Room) {
        self.ask(Look::Room(room.clone()));
    }

    /// Notes whether a reset of the account's own identity runs here.
    pub(crate) fn resetting(&self, resetting: bool) {
        self.state().resetting = resetting;
        self.ask(Look::Own);
    }

    /// Refuses `what`, which is about to go out into `room`, while a
    /// member's changed identity holds it back.
    ///
    /// # Errors
    ///
    /// Why the core holds it back, or [`HeldBack::IdentityUnread`] where a
    /// member's identity, or who the members are, could not be read.
    pub(super) async fn check(&self, what: Outgoing, room: &Room) -> Result<(), HeldBack> {
        let encryption = encryption(room);
        // What holds back nothing, whoever is in the room, is not looked at.
        if self.held(what, &[Standing::Broken], encryption).is_none() {
            return Ok(());
        }
        let mut settled = self.settled.clone();
        // An account that is stopping sends nothing.
        settled
            .wait_for(|settled| *settled)
            .await
            .map_err(|_| HeldBack::IdentityUnread)?;
        let (mut looked, unlisted) = {
            let state = self.state();
            let mut looked: Vec<(OwnedUserId, Option<Seen>)> = state
                .warned()
                .into_iter()
                .filter(|(_, seen)| self.held(what, &[seen.standing], encryption).is_some())
                .map(|(user, seen)| (user, Some(seen)))
                .collect();
            looked.extend(state.unread.iter().map(|user| (user.clone(), None)));
            (looked, state.unlisted || state.roomless)
        };
        if unlisted {
            self.ask(Look::Everybody);
            return Err(HeldBack::IdentityUnread);
        }
        if looked.is_empty() {
            return Ok(());
        }
        // Somebody could hold the message back, so it counts who is here.
        // The SDK asks for the same list before it encrypts.
        let listed = room.are_members_synced()
            || matches!(
                tokio::time::timeout(MEMBERS_WAIT, room.sync_members()).await,
                Ok(Ok(()))
            );
        let mut standings = Vec::new();
        let mut unread = Vec::new();
        for (user, seen) in looked.drain(..) {
            if self.member(room, &user).await?.is_some() {
                match seen {
                    Some(seen) => standings.push(seen.standing),
                    None => unread.push(user),
                }
            }
        }
        match self.held(what, &standings, encryption) {
            Some(Hold::Broken) => Err(HeldBack::IdentityBroken),
            Some(Hold::Lapsed) => Err(HeldBack::VerificationLapsed),
            None if listed && unread.is_empty() => Ok(()),
            None => {
                for user in unread {
                    self.ask(Look::Person(user));
                }
                Err(HeldBack::IdentityUnread)
            }
        }
    }

    fn held(
        &self,
        what: Outgoing,
        standings: &[Standing],
        encryption: RoomEncryption,
    ) -> Option<Hold> {
        held(what, standings, self.send_to, encryption)
    }

    /// `user` as a member of `room`, joined or invited, from the store.
    async fn member(&self, room: &Room, user: &UserId) -> Result<Option<Person>, HeldBack> {
        let member = room.get_member_no_sync(user).await.map_err(|_| {
            unread("member");
            HeldBack::IdentityUnread
        })?;
        Ok(member
            .filter(|member| {
                matches!(
                    member.membership(),
                    MembershipState::Join | MembershipState::Invite
                )
            })
            .map(|member| {
                let name = member.display_name().map(ToOwned::to_owned);
                Person::new(&self.keys, user, name, member.avatar_url())
            }))
    }

    /// Carries out the user's `answer` for each of `people`, as the core
    /// decides for the identity they were shown.
    pub(super) async fn answer(
        &self,
        answer: Answer,
        people: Vec<(UserKey, Seen)>,
    ) -> CryptoOutcome {
        for (user, shown) in people {
            let user = self.keys.user_id(user).ok_or(CryptoError::UnknownUser)?;
            let turn = self.turn.lock().await;
            if let Some((identity, now)) = self.read(&user).await? {
                self.carry_out(&user, &identity, settle(answer, shown, now))
                    .await?;
            }
            drop(turn);
            self.ask(Look::Person(user));
        }
        Ok(())
    }

    /// Does what a verification with `user` needs first (D873): writes that
    /// theirs is owed and takes the old one back, where it no longer counts.
    /// `shown` is the identity of the notice the user asked from.
    ///
    /// # Errors
    ///
    /// [`CryptoError::IdentityMoved`] where that is no longer how they
    /// stand, and [`CryptoError::Failed`] where a store does not take it: no
    /// verification may start then.
    pub(super) async fn before_verifying(
        &self,
        user: &UserId,
        shown: Option<Seen>,
    ) -> CryptoOutcome {
        let turn = self.turn.lock().await;
        let Some((identity, now)) = self.read(user).await? else {
            return Ok(());
        };
        let shown = shown.unwrap_or(now);
        if shown != now {
            return Err(CryptoError::IdentityMoved);
        }
        let done = self
            .carry_out(user, &identity, settle(Answer::VerifyAgain, shown, now))
            .await;
        drop(turn);
        self.ask(Look::Person(user.to_owned()));
        done
    }

    /// Carries out what the core made of an answer, on the `identity` it was
    /// decided about. The caller holds the turn.
    async fn carry_out(
        &self,
        user: &UserId,
        identity: &UserIdentity,
        settlement: Settlement,
    ) -> CryptoOutcome {
        match settlement {
            Settlement::Nothing => return Ok(()),
            Settlement::Remember => identity.pin().await.map_err(CryptoError::at(SETTLING))?,
            // Taken back first: one that is still owed holds the rooms back,
            // and the user can answer again.
            Settlement::Withdraw => {
                identity
                    .withdraw_verification()
                    .await
                    .map_err(CryptoError::at(SETTLING))?;
                self.owe(user, None).await?;
            }
            // Written first, so that nothing opens in between.
            Settlement::Owe(owed) => {
                self.owe(user, Some(owed)).await?;
                identity
                    .withdraw_verification()
                    .await
                    .map_err(CryptoError::at(SETTLING))?;
            }
        }
        tracing::info!(name: log_events::ACCOUNT_IDENTITY_SETTLED, what = settled_name(settlement));
        Ok(())
    }

    /// Takes note of the account's own replaced identity: this device no
    /// longer counts as having trusted the one before.
    pub(super) async fn note_own(&self) -> CryptoOutcome {
        let _turn = self.turn.lock().await;
        let own = self.client.user_id().ok_or(CryptoError::NoSession)?;
        let identity = self
            .client
            .encryption()
            .get_user_identity(own)
            .await
            .map_err(CryptoError::at(READING))?
            .ok_or(CryptoError::NoIdentity)?;
        if identity.has_verification_violation() {
            identity
                .withdraw_verification()
                .await
                .map_err(CryptoError::at(SETTLING))?;
            tracing::info!(name: log_events::ACCOUNT_IDENTITY_SETTLED, what = "own_noted");
        }
        self.ask(Look::Person(own.to_owned()));
        Ok(())
    }

    /// Reads the verifications that are owed, unless they were read before.
    async fn read_owed(&self) -> Result<(), CryptoError> {
        if self.state().owed.is_some() {
            return Ok(());
        }
        let sealed = self
            .client
            .state_store()
            .get_custom_value(OWED_KEY)
            .await
            .map_err(CryptoError::at(READING))?;
        // What does not open was sealed with another key than the account's:
        // it is not this account's record.
        let owed = sealed
            .and_then(|sealed| open(self.key.as_bytes(), Purpose::OwedVerifications, &sealed).ok())
            .and_then(|json| serde_json::from_slice(&json).ok())
            .unwrap_or_default();
        self.state().owed.get_or_insert(owed);
        Ok(())
    }

    /// Writes that a verification of `user` is owed, or no longer is.
    async fn owe(&self, user: &UserId, owed: Option<Owed>) -> CryptoOutcome {
        self.read_owed().await?;
        let mut all = self.state().owed.clone().unwrap_or_default();
        let had = match owed {
            Some(owed) => all.insert(user.to_owned(), owed.into()).is_some(),
            None => all.remove(user).is_some(),
        };
        if owed.is_none() && !had {
            return Ok(());
        }
        let store = self.client.state_store();
        if all.is_empty() {
            store
                .remove_custom_value(OWED_KEY)
                .await
                .map_err(CryptoError::at(OWING))?;
        } else {
            let sealed = serde_json::to_vec(&all)
                .map_err(CryptoError::at(OWING))
                .and_then(|json| {
                    seal(self.key.as_bytes(), Purpose::OwedVerifications, &json)
                        .map_err(CryptoError::at(OWING))
                })?;
            store
                .set_custom_value(OWED_KEY, sealed)
                .await
                .map_err(CryptoError::at(OWING))?;
        }
        self.state().owed = Some(all);
        Ok(())
    }

    /// Reads where another `user` stands now, and does what follows from it
    /// by itself: has the SDK remember the key of a verified person, and
    /// drops what is owed no longer. `None` where the account has no
    /// identity of theirs. The caller holds the turn.
    async fn read(&self, user: &UserId) -> Result<Option<(UserIdentity, Seen)>, CryptoError> {
        let result = self.read_now(user).await;
        let mut state = self.state();
        if result.is_err() {
            unread("identity");
            state.unread.insert(user.to_owned());
        } else {
            state.unread.remove(user);
        }
        drop(state);
        result
    }

    async fn read_now(&self, user: &UserId) -> Result<Option<(UserIdentity, Seen)>, CryptoError> {
        self.read_owed().await?;
        let identity = self.identity(user).await?;
        let Some(identity) = identity else {
            // The next identity of theirs is a first one (CK-7).
            self.state().people.remove(user);
            return Ok(None);
        };
        let master = master(&identity)
            .get_first_key()
            .map(|key| key.to_base64())
            .unwrap_or_default();
        let (before, facts, key) = {
            let state = self.state();
            let before = state.people.get(user);
            let key = before
                .filter(|known| known.master == master)
                .map_or_else(|| LAST.fetch_add(1, Ordering::Relaxed) + 1, |k| k.seen.key);
            let owed = state.owed.as_ref().and_then(|owed| owed.get(user));
            let facts = facts(&identity, state.own_verified, owed.copied().map(Into::into));
            (before.map(|known| known.seen), facts, key)
        };
        let seen = Seen {
            key,
            standing: standing(facts),
        };
        if remembers(before, key, facts) {
            identity.pin().await.map_err(CryptoError::at(SETTLING))?;
        }
        if facts.owed.is_some() && !still_owed(facts) {
            self.owe(user, None).await?;
        }
        self.state()
            .people
            .insert(user.to_owned(), Known { master, seen });
        Ok(Some((identity, seen)))
    }

    /// What the account's store has of the identity of `user`. Whether their
    /// key is the one remembered is told by the SDK's inner identity alone,
    /// which it gives out through a room, any room; it answers a failed
    /// reading as no identity there, so the outer one is read first.
    async fn identity(&self, user: &UserId) -> Result<Option<UserIdentity>, CryptoError> {
        let known = self
            .client
            .encryption()
            .get_user_identity(user)
            .await
            .map_err(CryptoError::at(READING))?;
        if known.is_none() {
            return Ok(None);
        }
        let Some(room) = self.client.rooms().into_iter().next() else {
            self.state().roomless = true;
            return Err(CryptoError::UnknownRoom);
        };
        let identity = room.user_identity(user).await;
        identity.map(Some).ok_or(CryptoError::NoIdentity)
    }

    /// Reads the account's own identity.
    async fn read_own(&self, own: &UserId) -> Result<(), CryptoError> {
        let identity = self
            .client
            .encryption()
            .get_user_identity(own)
            .await
            .map_err(CryptoError::at(READING))?;
        let mut state = self.state();
        state.own_verified = identity.as_ref().is_some_and(|own| own.is_verified());
        state.own_replaced = identity.is_some_and(|own| own.has_verification_violation());
        Ok(())
    }

    /// What `room` says now.
    async fn notice(&self, room: &Room) -> Result<Option<IdentityNotice>, HeldBack> {
        let warned = self.state().warned();
        let mut people = Vec::new();
        for (user, seen) in warned {
            if let Some(person) = self.member(room, &user).await? {
                people.push(ChangedPerson { person, seen });
            }
        }
        let standings: Vec<Standing> = people.iter().map(|p| p.seen.standing).collect();
        let encryption = encryption(room);
        let (change, places) = match notice(&standings, encryption) {
            Notice::Nothing => return Ok(None),
            Notice::Broken(place) => (IdentityChange::Broken, vec![place]),
            Notice::Lapsed(places) => (IdentityChange::Lapsed, places),
            Notice::Reset(places) => (IdentityChange::Reset, places),
        };
        Ok(Some(IdentityNotice {
            change,
            people: places
                .into_iter()
                .filter_map(|place| people.get(place).cloned())
                .collect(),
            holds: self
                .held(Outgoing::Message, &standings, encryption)
                .is_some(),
        }))
    }
}

impl Watch {
    /// Runs until the client or the account's listener is gone.
    pub(crate) async fn run(self) {
        let client = self.identities.client.clone();
        let look = self.identities.look.clone();
        // Subscribed before anything is read, so that no change falls in
        // between. The SDK keeps twenty changes for a slow listener and
        // drops the others in silence, so they are taken as they come.
        let changes = client.encryption().user_identities_stream().await;
        let told = async {
            let Ok(changes) = changes else {
                // Without a session there is nothing to follow.
                return std::future::pending().await;
            };
            let mut changes = std::pin::pin!(changes);
            while let Some(update) = changes.next().await {
                for user in update.new.into_keys().chain(update.changed.into_keys()) {
                    let _asked = look.send(Look::Person(user));
                }
            }
        };
        let look = self.identities.look.clone();
        let members = client.add_event_handler(move |_: SyncRoomMemberEvent, room: Room| {
            let look = look.clone();
            async move {
                let _asked = look.send(Look::Room(room));
            }
        });
        let look = self.identities.look.clone();
        let encryption = client.add_event_handler(move |_: SyncRoomEncryptionEvent, room: Room| {
            let look = look.clone();
            async move {
                let _asked = look.send(Look::Room(room));
            }
        });
        let _handlers = [members, encryption].map(|handle| client.event_handler_drop_guard(handle));
        tokio::select! {
            () = told => {}
            () = self.work() => {}
        }
    }

    async fn work(mut self) {
        let mut people = BTreeSet::new();
        let mut rooms: HashMap<RoomKey, Room> = HashMap::new();
        let mut everybody = true;
        let mut own = false;
        // Whether what the opened rooms say may have changed.
        let mut moved = false;
        loop {
            if std::mem::take(&mut everybody) {
                own = true;
                people.extend(self.everybody().await);
            }
            // Whom the queue names is read before anything is said.
            loop {
                match self.looks.try_recv() {
                    Ok(look) => {
                        self.take(look, &mut people, &mut rooms, &mut everybody, &mut own);
                    }
                    Err(mpsc::error::TryRecvError::Empty) => break,
                    Err(mpsc::error::TryRecvError::Disconnected) => return,
                }
            }
            if everybody {
                continue;
            }
            if std::mem::take(&mut own) && !self.own().await {
                return;
            }
            if let Some(user) = people.pop_first() {
                moved |= self.person(&user).await;
                continue;
            }
            self.settled.send_replace(true);
            if std::mem::take(&mut moved) {
                let opened: Vec<RoomKey> = self.identities.state().rooms.keys().copied().collect();
                for key in opened {
                    let id = self.identities.keys.room_id(key);
                    if let Some(room) = id.and_then(|id| self.identities.client.get_room(&id)) {
                        rooms.insert(key, room);
                    }
                }
            }
            for (key, room) in rooms.drain() {
                if !self.say(key, &room).await {
                    return;
                }
            }
            let Some(look) = self.looks.recv().await else {
                return;
            };
            self.take(look, &mut people, &mut rooms, &mut everybody, &mut own);
        }
    }

    /// Notes what a look asks for.
    fn take(
        &self,
        look: Look,
        people: &mut BTreeSet<OwnedUserId>,
        rooms: &mut HashMap<RoomKey, Room>,
        everybody: &mut bool,
        own: &mut bool,
    ) {
        match look {
            Look::Person(user) if self.identities.client.user_id() == Some(&user) => {
                // Whether anybody is verified hangs on the own identity.
                self.settled.send_replace(false);
                *everybody = true;
            }
            Look::Person(user) => {
                self.settled.send_replace(false);
                people.insert(user);
            }
            Look::Everybody => {
                self.settled.send_replace(false);
                *everybody = true;
            }
            Look::Own => *own = true,
            Look::Opened(room) => {
                if self.identities.state().roomless {
                    self.settled.send_replace(false);
                    *everybody = true;
                }
                let key = self.identities.keys.room(room.room_id());
                self.identities.state().rooms.entry(key).or_default();
                rooms.insert(key, room);
            }
            Look::Room(room) => {
                let key = self.identities.keys.room(room.room_id());
                if self.identities.state().rooms.contains_key(&key) {
                    rooms.insert(key, room);
                }
            }
        }
    }

    /// Everybody whose identity may have to be told of: whom the SDK follows
    /// and who owes a verification. Reads the own identity first.
    async fn everybody(&self) -> BTreeSet<OwnedUserId> {
        let ids = &self.identities;
        let Some(own) = ids.client.user_id() else {
            return BTreeSet::new();
        };
        let _turn = ids.turn.lock().await;
        let tracked = ids.client.encryption().tracked_users().await;
        let read = ids.read_own(own).await.and(ids.read_owed().await);
        let mut state = ids.state();
        state.roomless = false;
        state.unlisted = read.is_err() || tracked.is_err();
        if state.unlisted {
            unread("list");
        }
        let mut people: BTreeSet<OwnedUserId> = tracked.unwrap_or_default().into_iter().collect();
        people.extend(state.owed.iter().flat_map(|owed| owed.keys().cloned()));
        // Those the SDK does not follow and who were read all the same, as
        // for a profile.
        people.extend(state.people.keys().cloned());
        people.remove(own);
        people
    }

    /// Reads a person's identity again. Whether what is to be said of them
    /// changed.
    async fn person(&self, user: &OwnedUserId) -> bool {
        let ids = &self.identities;
        let stood = |ids: &Identities| {
            let state = ids.state();
            let seen = state.people.get(user).map(|known| known.seen);
            seen.filter(|seen| seen.standing != Standing::Fine)
        };
        let _turn = ids.turn.lock().await;
        let before = stood(ids);
        // A failure is noted, and logged, by the reading.
        let _read = ids.read(user).await;
        stood(ids) != before
    }

    /// Tells the window whether the alert about the own identity stands, if
    /// that changed. Whether anybody listens.
    async fn own(&self) -> bool {
        let ids = &self.identities;
        let mut state = ids.state();
        let alert = own_alert(state.own_replaced, state.resetting);
        if alert == state.own_told {
            return true;
        }
        state.own_told = alert;
        drop(state);
        tracing::warn!(name: log_events::ACCOUNT_OWN_IDENTITY, replaced = alert);
        let event = AccountEvent::OwnIdentity { replaced: alert };
        ids.events.send(event).is_ok()
    }

    /// Tells the window what an opened room says, if that changed. Whether
    /// anybody listens.
    async fn say(&self, key: RoomKey, room: &Room) -> bool {
        let ids = &self.identities;
        // What could not be read is logged; what was said stands.
        let Ok(notice) = ids.notice(room).await else {
            return true;
        };
        {
            let mut state = ids.state();
            let told = state.rooms.entry(key).or_default();
            if *told == notice {
                return true;
            }
            told.clone_from(&notice);
        }
        tracing::info!(
            name: log_events::ACCOUNT_IDENTITY_NOTICE,
            change = notice.as_ref().map_or("none", |n| n.change.name()),
            people = notice.as_ref().map_or(0, |n| n.people.len()),
            holds = notice.as_ref().is_some_and(|n| n.holds)
        );
        let event = AccountEvent::IdentityNotice { room: key, notice };
        ids.events.send(event).is_ok()
    }
}

/// What the SDK has of a person's `identity`, for the core.
fn facts(identity: &UserIdentity, own_verified: bool, owed: Option<Owed>) -> IdentityFacts {
    let verified = identity.is_verified();
    IdentityFacts {
        known: true,
        verified,
        was_verified: identity.was_previously_verified(),
        new_key: matches!(identity, UserIdentity::Other(other) if other.identity_needs_user_approval()),
        own_verified,
        owed,
    }
}

/// The master key of `identity`: public, and an identifier all the same, so
/// it stays here.
fn master(identity: &UserIdentity) -> &matrix_sdk_base::crypto::types::MasterPubkey {
    match identity {
        UserIdentity::Own(own) => own.master_key(),
        UserIdentity::Other(other) => other.master_key(),
    }
}

/// What the client knows of the room's encryption, as it is.
pub(super) fn encryption(room: &Room) -> RoomEncryption {
    let state = room.encryption_state();
    if state.is_unknown() {
        RoomEncryption::Unknown
    } else if state.is_encrypted() {
        RoomEncryption::Encrypted
    } else {
        RoomEncryption::NotEncrypted
    }
}

const fn settled_name(settlement: Settlement) -> &'static str {
    match settlement {
        Settlement::Nothing => "nothing",
        Settlement::Remember => "remembered",
        Settlement::Withdraw => "withdrawn",
        Settlement::Owe(_) => "owed",
    }
}

fn unread(what: &'static str) {
    tracing::warn!(name: log_events::ACCOUNT_IDENTITY_UNREAD, what);
}

#[cfg(test)]
#[path = "identities_tests.rs"]
mod tests;
