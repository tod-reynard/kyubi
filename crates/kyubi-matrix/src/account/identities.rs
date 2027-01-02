// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Whose identity changed, what a room says of it and what that holds back
//! ([D870 to D873](../../../../docs/architecture.md#decision-records);
//! [accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md#when-somebodys-identity-changes)).
//!
//! One task of the account (`Watch`) reads the identity of everybody the
//! SDK follows once after a start, and of each person again whose identity
//! the SDK says is new or changed, and those of a room's members it did not
//! follow then. From the store alone: nothing here asks the homeserver, but
//! for the members of a room that is opened or written in, and that only
//! while somebody's changed identity could hold it back. Where a person stands, what a room says, what is held back and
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
use futures_util::stream::FuturesUnordered;
use kyubi_core::identity_change::{
    Answer, Hold, IdentityFacts, Notice, Outgoing, Owed, Seen, Settlement, Standing, held, notice,
    own_alert, remembers, settle, standing, still_owed,
};
use kyubi_core::notify::RoomEncryption;
use kyubi_core::person::{BlockAct, SendTo};
use kyubi_core::person_block::settled_by_block;
use matrix_sdk::encryption::identities::UserIdentity as OuterIdentity;
use matrix_sdk::ruma::events::room::encryption::SyncRoomEncryptionEvent;
use matrix_sdk::ruma::events::room::member::{MembershipState, SyncRoomMemberEvent};
use matrix_sdk::ruma::{OwnedRoomId, OwnedUserId, UserId};
use matrix_sdk::{Client, Room, RoomMemberships};
use matrix_sdk_base::crypto::types::MasterPubkey;
use matrix_sdk_base::crypto::{PersonBlocks, RoomIdentityProvider as _, UserIdentity};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot, watch};

use super::actor::AccountEvent;
use super::crypto::{CryptoError, CryptoOutcome};
use super::notify::encryption;
use super::read_only::HeldBack;
use super::rows::{Keys, Person, RoomKey, UserKey};
use super::trust::TrustStore;
use crate::fault::{self, Cause};
use crate::log_events;
use crate::storage::StoreKey;
use crate::storage::sealed::{Purpose, open, seal};

/// The state-store key of the verifications that are owed. It names no
/// identifier, and not the client.
const OWED_KEY: &[u8] = b"identity.owed.v1";

/// How long an encrypted message to a room waits for its members. The
/// request goes on after that, for the next one.
const MEMBERS_WAIT: Duration = Duration::from_secs(5);

/// The steps an error of the account's stores names.
const READING: &str = "identity read";
const SETTLING: &str = "change of a remembered identity";
const OWING: &str = "write of an owed verification";
const BLOCKING: &str = "block of a person";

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
    /// Settle a room's notice by blocking each person it was about (D1301).
    Block {
        /// Whom, and the identity that was shown.
        people: Vec<(UserKey, Seen)>,
        /// Answered when it is done for everybody.
        done: oneshot::Sender<CryptoOutcome>,
    },
    /// Block a person for this account with all their devices, those it
    /// learns of later too, or lift the block of them all (D1301).
    BlockPerson {
        /// Whom.
        who: UserKey,
        /// Which way.
        act: BlockAct,
        /// Answered when that is stored.
        done: oneshot::Sender<CryptoOutcome>,
    },
    /// The user takes note that the account's own identity was replaced.
    NoteOwn {
        /// The number of the identity that was shown
        /// ([`AccountEvent::OwnIdentity`]).
        shown: u64,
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

/// The number of a person and their master key that were not seen before.
fn number() -> u64 {
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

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
    /// Everybody whose latest reading succeeded, whether or not they have an
    /// identity.
    read: HashSet<OwnedUserId>,
    /// The own identity, or what is owed, could not be read, on which
    /// everybody's standing hangs.
    baseless: bool,
    /// Whether this device trusts the account's own identity.
    own_verified: bool,
    /// The account's own master key and its number.
    own_key: Option<(String, u64)>,
    /// The number of the own identity, where it replaced one this device
    /// had trusted.
    own_replaced: Option<u64>,
    /// Whether a reset of it runs here.
    resetting: bool,
    /// What the window was told of it.
    own_told: Option<u64>,
    /// The rooms that were opened, with what the window was told of each.
    rooms: HashMap<RoomKey, Option<IdentityNotice>>,
    /// The rooms whose members the homeserver is being asked for.
    loading: HashSet<OwnedRoomId>,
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
    /// What the opened rooms say, since somebody stands elsewhere now.
    Moved,
    /// A room that was opened, whose notice the window wants.
    Opened(Room),
    /// The same, before the homeserver may be asked about it.
    Shown(Room),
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
    /// Kyubi's own record of whom the account verified (D1414).
    trust: Option<Arc<TrustStore>>,
    state: Arc<Mutex<State>>,
    /// Held while a person's identity is read and acted on, so that what an
    /// answer does is done to the identity it was decided about.
    turn: Arc<tokio::sync::Mutex<()>>,
    look: mpsc::UnboundedSender<Look>,
    /// The rooms whose members are to be asked for, and the word that one
    /// of these requests has ended.
    loads: mpsc::UnboundedSender<Room>,
    loaded: watch::Sender<()>,
    /// Whether everything the SDK has told of was read.
    settled: watch::Receiver<bool>,
    /// The word that what is owed, or who is blocked, changed.
    owing: watch::Sender<()>,
}

/// The task that follows the account's identities.
pub(crate) struct Watch {
    identities: Identities,
    looks: mpsc::UnboundedReceiver<Look>,
    loads: mpsc::UnboundedReceiver<Room>,
    settled: watch::Sender<bool>,
}

/// What the [`Watch`] has yet to do.
#[derive(Default)]
struct Due {
    people: BTreeSet<OwnedUserId>,
    rooms: HashMap<RoomKey, Room>,
    everybody: bool,
    own: bool,
    /// Whether what the opened rooms say may have changed.
    moved: bool,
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
        trust: Option<Arc<TrustStore>>,
    ) -> (Self, Watch) {
        let (look, looks) = mpsc::unbounded_channel();
        let (loads, to_load) = mpsc::unbounded_channel();
        let (settled, is_settled) = watch::channel(false);
        let identities = Self {
            client,
            keys,
            send_to: super::person::rule(send_to),
            events,
            key,
            trust,
            state: Arc::default(),
            turn: Arc::default(),
            look,
            loads,
            loaded: watch::Sender::new(()),
            settled: is_settled,
            owing: watch::Sender::new(()),
        };
        let watch = Watch {
            identities: identities.clone(),
            looks,
            loads: to_load,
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

    /// Has the window told what `room`, which was just opened, says. Its
    /// members are asked for where somebody is warned of.
    pub(crate) fn opened(&self, room: &Room) {
        self.ask(Look::Opened(room.clone()));
    }

    /// As [`Self::opened`], from what the account's store has alone.
    pub(crate) fn shown(&self, room: &Room) {
        self.ask(Look::Shown(room.clone()));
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
        self.check_where(what, room, encryption(room)).await
    }

    /// As [`Self::check`], in a room whose encryption is, or is about to be,
    /// `encryption`.
    ///
    /// # Errors
    ///
    /// As those of [`Self::check`].
    pub(super) async fn check_where(
        &self,
        what: Outgoing,
        room: &Room,
        encryption: RoomEncryption,
    ) -> Result<(), HeldBack> {
        // What holds back nothing, whoever is in the room, is not looked at.
        if self.held(what, &[Standing::Broken], encryption).is_none() {
            return Ok(());
        }
        let mut settled = self.settled.clone();
        // An account that is stopping sends nothing.
        let settled = settled.wait_for(|settled| *settled).await;
        settled.map_err(|_stopped| HeldBack::IdentityUnread)?;
        // Somebody could hold the message back, so it counts who is here.
        // The SDK asks for the same list before it encrypts.
        let (baseless, warned) = {
            let state = self.state();
            let mut warned = state.warned().into_iter();
            let holds = |seen: Seen| self.held(what, &[seen.standing], encryption).is_some();
            (state.baseless, warned.any(|(_, seen)| holds(seen)))
        };
        if baseless {
            self.ask(Look::Everybody);
            return Err(HeldBack::IdentityUnread);
        }
        let listed = !warned || self.members_known(room).await;
        let members = self.members(room).await?;
        self.read_missing(&members).await;
        let (standings, read) = {
            let state = self.state();
            let known = members.iter().filter_map(|user| state.people.get(user));
            let standings: Vec<Standing> = known.map(|known| known.seen.standing).collect();
            let read = members.iter().all(|user| state.read.contains(user));
            (standings, read)
        };
        let refused = match self.held(what, &standings, encryption) {
            Some(Hold::Broken) => HeldBack::IdentityBroken,
            Some(Hold::Lapsed) => HeldBack::VerificationLapsed,
            None if listed && read => return Ok(()),
            None => return Err(HeldBack::IdentityUnread),
        };
        // The members may have come in only now, and then the room has not
        // said yet why it holds back, nor how to settle it.
        self.ask(Look::Room(room.clone()));
        Err(refused)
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
        let member = room.get_member_no_sync(user).await.map_err(|e| {
            unread("member", &e);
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
    ///
    /// # Errors
    ///
    /// The first that came up; the others are carried out all the same.
    /// [`HeldBack::IdentityMoved`] where somebody stands elsewhere by now
    /// and there still is something to say of them.
    pub(super) async fn answer(
        &self,
        answer: Answer,
        people: Vec<(UserKey, Seen)>,
    ) -> CryptoOutcome {
        let mut outcome = Ok(());
        for (user, shown) in people {
            let done = self.answer_for(answer, user, shown).await;
            outcome = outcome.and(done);
        }
        outcome
    }

    async fn answer_for(&self, answer: Answer, user: UserKey, shown: Seen) -> CryptoOutcome {
        let user = self.keys.user_id(user).ok_or(CryptoError::UnknownUser)?;
        let turn = self.turn.lock().await;
        let Some((identity, now)) = self.read(&user).await? else {
            return Ok(());
        };
        let settlement = settle(answer, shown, now);
        let done = self.carry_out(&user, &identity, settlement).await;
        drop(turn);
        self.ask(Look::Person(user));
        if shown != now && now.standing != Standing::Fine {
            return Err(HeldBack::IdentityMoved.into());
        }
        done
    }

    /// Blocks each of `people`, and settles what was said of them: whom the
    /// core lets out of it, for the identity they were shown, is not blocked
    /// (D1301).
    ///
    /// # Errors
    ///
    /// [`CryptoError::NobodyBlocked`] where what was said of them no longer
    /// holds, [`CryptoError::BlockedInPart`] where that, or a failure, is so
    /// for some of them, and [`CryptoError::BlockedNotSettled`] where they
    /// are all blocked and something is still said of them. Else why the
    /// first could not be blocked.
    pub(super) async fn block(&self, people: Vec<(UserKey, Seen)>) -> CryptoOutcome {
        let (mut blocked, mut settled, mut failed) = (0_usize, Ok(()), Ok(()));
        for (user, shown) in people {
            match self.block_for(user, shown).await {
                Ok(done) => {
                    blocked += 1;
                    settled = settled.and(done);
                }
                Err(error) => failed = failed.and(Err(error)),
            }
        }
        match (failed, settled) {
            (Ok(()), Ok(())) => Ok(()),
            (Ok(()), Err(_)) => Err(CryptoError::BlockedNotSettled),
            (Err(_), _) if blocked > 0 => Err(CryptoError::BlockedInPart),
            (Err(error), _) => Err(error),
        }
    }

    /// Blocks one of them. An error says that they are not blocked, and the
    /// outcome within whether what was said of them is settled.
    async fn block_for(&self, user: UserKey, shown: Seen) -> Result<CryptoOutcome, CryptoError> {
        let user = self.keys.user_id(user).ok_or(CryptoError::UnknownUser)?;
        let turn = self.turn.lock().await;
        let now = self.read(&user).await?.map(|(_, now)| now);
        let wanted = now.is_some_and(|now| settled_by_block(shown, now) != Settlement::Nothing);
        let blocked = if wanted {
            self.set_block(&user, BlockAct::Set).await
        } else {
            Err(CryptoError::NobodyBlocked)
        };
        let settled = match blocked {
            Ok(()) => Ok(self.settle_blocked(&user, shown).await),
            Err(error) => Err(error),
        };
        drop(turn);
        self.ask(Look::Person(user));
        settled
    }

    /// Settles what was said of somebody who is blocked by now. Another
    /// identity may have come in while the block was stored, which the user
    /// was not shown, so how they stand is read again. The caller holds the
    /// turn.
    async fn settle_blocked(&self, user: &UserId, shown: Seen) -> CryptoOutcome {
        let Some((identity, now)) = self.read(user).await? else {
            return Ok(());
        };
        if shown != now && now.standing != Standing::Fine {
            return Err(HeldBack::IdentityMoved.into());
        }
        self.carry_out(user, &identity, settled_by_block(shown, now))
            .await
    }

    /// Blocks a person for the account, or lifts the block, whatever is said
    /// of their identity.
    ///
    /// # Errors
    ///
    /// [`CryptoError::NoIdentity`] where neither they nor the account have
    /// one, and [`CryptoError::Failed`] where the store does not take it.
    pub(super) async fn block_person(&self, who: UserKey, act: BlockAct) -> CryptoOutcome {
        let user = self.keys.user_id(who).ok_or(CryptoError::UnknownUser)?;
        self.set_block(&user, act).await
    }

    async fn set_block(&self, user: &UserId, act: BlockAct) -> CryptoOutcome {
        let done = match self.person_blocks(user).await {
            Ok(blocks) => blocks
                .set(user, act == BlockAct::Set)
                .await
                .map_err(CryptoError::at(BLOCKING)),
            Err(error) => Err(error),
        };
        log_events::ended!(
            done.is_ok(), info | warn,
            name: log_events::ACCOUNT_PERSON_BLOCKED,
            act = match act {
                BlockAct::Set => "block_all",
                BlockAct::Lift => "unblock_all",
            },
            outcome = match &done {
                Ok(()) => "done",
                Err(CryptoError::Failed { .. }) => "store",
                Err(_) => "no_identity",
            }
        );
        // Also where it failed: some devices may be blocked by then.
        self.owing.send_replace(());
        done
    }

    /// Whether the account blocks `user` with all their devices. `None`
    /// where that cannot be read, or nobody can be blocked so.
    pub(super) async fn blocks(&self, user: &UserId) -> Option<bool> {
        let read = match self.person_blocks(user).await {
            Ok(blocks) => blocks
                .contains(user)
                .await
                .map_err(CryptoError::at(READING)),
            Err(error) => Err(error),
        };
        match read {
            Ok(blocked) => Some(blocked),
            Err(CryptoError::NoIdentity | CryptoError::UnknownRoom) => None,
            Err(error) => {
                unread("blocks", &error);
                None
            }
        }
    }

    /// The people the account blocks. The SDK gives them out through an
    /// identity, any identity: the account's own, or that of `user`.
    async fn person_blocks(&self, user: &UserId) -> Result<PersonBlocks, CryptoError> {
        let own = self.client.user_id().ok_or(CryptoError::NoSession)?;
        for whose in [own, user] {
            if let Some(identity) = self.identity(whose).await? {
                return Ok(identity.person_blocks());
            }
        }
        Err(CryptoError::NoIdentity)
    }

    /// Does what a verification with `user` needs first (D873): writes that
    /// theirs is owed and takes the old one back, where it no longer counts.
    /// `shown` is the identity of the notice the user asked from.
    ///
    /// # Errors
    ///
    /// [`HeldBack::IdentityMoved`] where that is no longer how they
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
        // The reading has had the rooms told, where it brought this up.
        if shown != now {
            return Err(HeldBack::IdentityMoved.into());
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
                if let Some(trust) = &self.trust {
                    trust.let_go(user).await;
                }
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
    /// `shown` is the number of the identity the alert was about.
    ///
    /// # Errors
    ///
    /// [`HeldBack::IdentityMoved`] where it was replaced once more since.
    pub(super) async fn note_own(&self, shown: u64) -> CryptoOutcome {
        let _turn = self.turn.lock().await;
        let own = self.client.user_id().ok_or(CryptoError::NoSession)?;
        // The next look at it tells the window.
        self.ask(Look::Person(own.to_owned()));
        self.read_own(own).await?;
        match self.state().own_replaced {
            None => return Ok(()),
            Some(now) if now != shown => return Err(HeldBack::IdentityMoved.into()),
            Some(_) => {}
        }
        let identity = self.client.encryption().get_user_identity(own).await;
        let identity = identity.map_err(CryptoError::at(READING))?;
        identity
            .ok_or(CryptoError::NoIdentity)?
            .withdraw_verification()
            .await
            .map_err(CryptoError::at(SETTLING))?;
        tracing::info!(name: log_events::ACCOUNT_IDENTITY_SETTLED, what = "own_noted");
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
        // One that does not open is no word that nothing is owed: whose
        // verification it held back a room for is not known, so nobody
        // counts as read.
        let owed = match sealed {
            None => OwedPeople::new(),
            Some(sealed) => open(self.key.as_bytes(), Purpose::OwedVerifications, &sealed)
                .map_err(CryptoError::at(READING))
                .and_then(|json| serde_json::from_slice(&json).map_err(CryptoError::at(READING)))?,
        };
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
        self.owing.send_replace(());
        Ok(())
    }

    /// A beat each time it changed whose verification is owed, or whom the
    /// account blocks.
    pub(super) fn owed_changes(&self) -> watch::Receiver<()> {
        self.owing.subscribe()
    }

    /// Whether a verification of `user` is owed: they stand as before it was
    /// asked for (D873), which the SDK no longer says. Where that could not
    /// be read, anybody not verified counts as one.
    pub(super) async fn owes(&self, user: &UserId) -> bool {
        let owed = self.read_owed().await;
        let identity = match self.identity(user).await {
            Ok(Some(identity)) => identity,
            Ok(None) => return false,
            Err(error) => {
                unread("owed", &error);
                return true;
            }
        };
        if let Err(error) = owed {
            unread("owed", &error);
            return !identity.is_verified();
        }
        let state = self.state();
        let owed = state.owed.as_ref().and_then(|owed| owed.get(user));
        still_owed(facts(
            &identity,
            state.own_verified,
            owed.copied().map(Into::into),
        ))
    }

    /// Reads where another `user` stands now, and does what follows from it
    /// by itself: has the SDK remember the key of a verified person, and
    /// drops what is owed no longer. `None` where the account has no
    /// identity of theirs. The caller holds the turn.
    async fn read(&self, user: &UserId) -> Result<Option<(UserIdentity, Seen)>, CryptoError> {
        let result = self.read_now(user).await;
        if let Err(e) = &result {
            unread("identity", e);
            self.state().read.remove(user);
        } else {
            self.state().read.insert(user.to_owned());
        }
        result
    }

    async fn read_now(&self, user: &UserId) -> Result<Option<(UserIdentity, Seen)>, CryptoError> {
        self.read_owed().await?;
        let identity = self.identity(user).await?;
        let Some(identity) = identity else {
            // The next identity of theirs is a first one (CK-7).
            let before = self.state().people.remove(user);
            self.tell_if_moved(before.map(|known| known.seen), None);
            return Ok(None);
        };
        let master = master(&identity);
        let (before, facts, key) = {
            let state = self.state();
            let before = state.people.get(user);
            let key = before
                .filter(|known| known.master == master)
                .map_or_else(number, |known| known.seen.key);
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
        self.tell_if_moved(before, Some(seen));
        Ok(Some((identity, seen)))
    }

    /// Has the opened rooms looked at again where what is to be said of a
    /// person changed with a reading, whoever asked for it.
    fn tell_if_moved(&self, before: Option<Seen>, now: Option<Seen>) {
        let said = |seen: Option<Seen>| seen.filter(|seen| seen.standing != Standing::Fine);
        if said(before) != said(now) {
            self.ask(Look::Moved);
        }
    }

    /// The other people in `room`, joined or invited, from the store.
    async fn members(&self, room: &Room) -> Result<Vec<OwnedUserId>, HeldBack> {
        let store = self.client.state_store();
        let members = store
            .get_user_ids(room.room_id(), RoomMemberships::ACTIVE)
            .await;
        let mut members = members.map_err(|e| {
            unread("member", &e);
            HeldBack::IdentityUnread
        })?;
        members.retain(|user| self.client.user_id() != Some(user));
        Ok(members)
    }

    /// Reads those of `members` who were not read yet. The SDK tells of an
    /// identity only when it is new or changed, so it says nothing where it
    /// starts to follow somebody whose changed identity it had stored for
    /// another reason.
    async fn read_missing(&self, members: &[OwnedUserId]) {
        let missing: Vec<&OwnedUserId> = {
            let state = self.state();
            if state.baseless {
                return;
            }
            let missing = members.iter().filter(|user| !state.read.contains(*user));
            missing.collect()
        };
        for user in missing {
            let _turn = self.turn.lock().await;
            if !self.state().read.contains(user) {
                // A failure is noted, and logged, by the reading.
                let _read = self.read(user).await;
            }
        }
    }

    /// Has the homeserver asked for the members of `room`, unless it is
    /// being asked already.
    fn load_members(&self, room: &Room) {
        if self.state().loading.insert(room.room_id().to_owned()) {
            let _asked = self.loads.send(room.clone());
        }
    }

    /// Whether all members of `room` are known, waiting a while for them.
    async fn members_known(&self, room: &Room) -> bool {
        if room.are_members_synced() {
            return true;
        }
        let mut loaded = self.loaded.subscribe();
        self.load_members(room);
        let ended = async {
            while self.state().loading.contains(room.room_id()) && loaded.changed().await.is_ok() {}
        };
        let _in_time = tokio::time::timeout(MEMBERS_WAIT, ended).await;
        room.are_members_synced()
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
        let room = self.client.rooms().into_iter().next();
        let room = room.ok_or(CryptoError::UnknownRoom)?;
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
        let key = identity.as_ref().map(|own| {
            let master = text(own.master_key());
            let known = state.own_key.take().filter(|(known, _)| *known == master);
            known.unwrap_or_else(|| (master, number()))
        });
        state.own_verified = identity.as_ref().is_some_and(OuterIdentity::is_verified);
        let replaced = identity.is_some_and(|own| own.has_verification_violation());
        state.own_replaced = key.as_ref().map(|(_, key)| *key).filter(|_| replaced);
        state.own_key = key;
        Ok(())
    }

    /// What `room` says now.
    async fn notice(&self, room: &Room) -> Result<Option<IdentityNotice>, HeldBack> {
        let encryption = encryption(room);
        if encryption != RoomEncryption::NotEncrypted {
            self.read_missing(&self.members(room).await?).await;
        }
        let warned = self.state().warned();
        let mut people = Vec::new();
        for (user, seen) in warned {
            if let Some(person) = self.member(room, &user).await? {
                people.push(ChangedPerson { person, seen });
            }
        }
        let standings: Vec<Standing> = people.iter().map(|p| p.seen.standing).collect();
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
    pub(crate) async fn run(mut self) {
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
        let (_ended, loads) = mpsc::unbounded_channel();
        let loads = std::mem::replace(&mut self.loads, loads);
        let loading = load(self.identities.clone(), loads);
        tokio::select! {
            () = told => {}
            () = loading => {}
            () = self.work() => {}
        }
    }

    async fn work(mut self) {
        let mut due = Due {
            everybody: true,
            ..Due::default()
        };
        loop {
            if std::mem::take(&mut due.everybody) {
                due.own = true;
                due.people.extend(self.everybody().await);
            }
            // Whom the queue names is read before anything is said.
            loop {
                match self.looks.try_recv() {
                    Ok(look) => self.take(look, &mut due),
                    Err(mpsc::error::TryRecvError::Empty) => break,
                    Err(mpsc::error::TryRecvError::Disconnected) => return,
                }
            }
            if due.everybody {
                continue;
            }
            if std::mem::take(&mut due.own) && !self.own() {
                return;
            }
            if let Some(user) = due.people.pop_first() {
                let _turn = self.identities.turn.lock().await;
                // A failure is noted, and logged, by the reading.
                let _read = self.identities.read(&user).await;
                continue;
            }
            self.settled.send_replace(true);
            if std::mem::take(&mut due.moved) {
                let opened: Vec<RoomKey> = self.identities.state().rooms.keys().copied().collect();
                for key in opened {
                    let id = self.identities.keys.room_id(key);
                    if let Some(room) = id.and_then(|id| self.identities.client.get_room(&id)) {
                        due.rooms.insert(key, room);
                    }
                }
            }
            for (key, room) in due.rooms.drain() {
                if !self.say(key, &room).await {
                    return;
                }
            }
            let Some(look) = self.looks.recv().await else {
                return;
            };
            self.take(look, &mut due);
        }
    }

    /// Notes what a look asks for.
    fn take(&self, look: Look, due: &mut Due) {
        match look {
            Look::Person(user) if self.identities.client.user_id() == Some(&user) => {
                // Whether anybody is verified hangs on the own identity.
                self.settled.send_replace(false);
                due.everybody = true;
            }
            Look::Person(user) => {
                self.settled.send_replace(false);
                due.people.insert(user);
            }
            Look::Everybody => {
                self.settled.send_replace(false);
                due.everybody = true;
            }
            Look::Moved => due.moved = true,
            Look::Own => due.own = true,
            Look::Shown(room) => {
                let key = self.identities.keys.room(room.room_id());
                self.identities.state().rooms.entry(key).or_default();
                due.rooms.insert(key, room);
            }
            Look::Opened(room) => {
                let ids = &self.identities;
                let key = ids.keys.room(room.room_id());
                ids.state().rooms.entry(key).or_default();
                // A thread that is opened alone loads no members.
                let warned = !ids.state().warned().is_empty();
                if warned
                    && !room.are_members_synced()
                    && encryption(&room) != RoomEncryption::NotEncrypted
                {
                    ids.load_members(&room);
                }
                due.rooms.insert(key, room);
            }
            Look::Room(room) => {
                let key = self.identities.keys.room(room.room_id());
                if self.identities.state().rooms.contains_key(&key) {
                    due.rooms.insert(key, room);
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
        state.baseless = read.is_err();
        // Whom the SDK follows is read ahead of time alone: a room's members
        // are read when the room is opened or written in.
        if let Err(e) = &read {
            unread("own", e);
        }
        if let Err(e) = &tracked {
            unread("list", e);
        }
        let mut people: BTreeSet<OwnedUserId> = tracked.unwrap_or_default().into_iter().collect();
        people.extend(state.owed.iter().flat_map(|owed| owed.keys().cloned()));
        // Those the SDK does not follow and who were read all the same, as
        // for a profile.
        people.extend(state.people.keys().cloned());
        people.remove(own);
        people
    }

    /// Tells the window whether the alert about the own identity stands, and
    /// for which, if that changed. Whether anybody listens.
    fn own(&self) -> bool {
        let ids = &self.identities;
        let mut state = ids.state();
        let alert = own_alert(state.own_replaced.is_some(), state.resetting);
        let replaced = state.own_replaced.filter(|_| alert);
        if replaced == state.own_told {
            return true;
        }
        state.own_told = replaced;
        drop(state);
        tracing::warn!(name: log_events::ACCOUNT_OWN_IDENTITY, replaced = alert);
        ids.events
            .send(AccountEvent::OwnIdentity { replaced })
            .is_ok()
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
        tracing::debug!(
            name: log_events::ACCOUNT_IDENTITY_NOTICE,
            room = key.0,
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
fn master(identity: &UserIdentity) -> String {
    text(match identity {
        UserIdentity::Own(own) => own.master_key(),
        UserIdentity::Other(other) => other.master_key(),
    })
}

fn text(master: &MasterPubkey) -> String {
    master
        .get_first_key()
        .map_or_else(String::new, |key| key.to_base64())
}

/// Asks the homeserver for the members of each room that comes in, several
/// at a time, and has what the room says looked at after. A request is
/// never given up for its slowness: on a slow homeserver the next message
/// would else start from nothing.
async fn load(identities: Identities, mut rooms: mpsc::UnboundedReceiver<Room>) {
    let mut loading = FuturesUnordered::new();
    loop {
        tokio::select! {
            room = rooms.recv() => {
                let Some(room) = room else {
                    return;
                };
                loading.push(async move {
                    // Whether it worked, the room says.
                    let _synced = room.sync_members().await;
                    room
                });
            }
            Some(room) = loading.next(), if !loading.is_empty() => {
                identities.state().loading.remove(room.room_id());
                identities.loaded.send_replace(());
                identities.ask(Look::Room(room));
            }
        }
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

fn unread(what: &'static str, error: &(dyn std::error::Error + 'static)) {
    let Cause { why, status, code } = fault::cause(error);
    tracing::warn!(name: log_events::ACCOUNT_IDENTITY_UNREAD, what, why, status, code);
}

#[cfg(test)]
#[path = "identities_tests.rs"]
mod tests;
