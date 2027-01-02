// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which room keys this device uploads to the key backup
//! ([D1421](../../../../docs/architecture.md#decision-records);
//! [accounts-and-crypto.md, Rooms left out of the backup](../../../../docs/accounts-and-crypto.md#rooms-left-out-of-the-backup)).
//!
//! The SDK asks the account's store for the keys to upload, a batch at a
//! time. The store asks here, and this asks the account's settings for each
//! room among them. What goes is the core's answer
//! (`kyubi_core::key_backup`, BK-1 to BK-6).
//!
//! The store is made before the client, and the client holds it. So the
//! settings are asked through a route that a task of the account serves
//! ([`BackupRooms::serve`]) for as long as it runs. Without it nothing is
//! uploaded.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use kyubi_core::key_backup::{Answer, Batch, Quiet, Told, batch, first_ask, told};
use matrix_sdk::encryption::backups::BackupState;
use matrix_sdk::ruma::{OwnedRoomId, RoomId};
use matrix_sdk::{Client, Room};
use matrix_sdk_base::crypto::olm::InboundGroupSession;
use matrix_sdk_base::crypto::store::{CryptoStore, DynCryptoStore, IntoCryptoStore};
use serde_json::Value;
use tokio::sync::{mpsc, watch};

use super::room_settings::{ManyInputs, RoomSettingsLookups, RoomsOwn};
use crate::log_events;
use crate::storage::AcctId;

/// Whether a room's keys go to the key backup.
const BACKUP_UPLOAD: &str = "security.encryption.backup_upload";

/// How long the settings have to answer. The SDK holds a lock of its own while
/// it waits; what has not answered by then is asked again after the next sync.
/// Counted anew with every answer that comes. Short in the tests, one of which
/// waits for it.
const ANSWERS_WITHIN: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 10 });

/// How many rooms are asked about at a time.
const AT_A_TIME: usize = 64;

/// How long a look that found nothing to upload is relied on. What a room's
/// setting depends on can change without a word to this: the room leaves a
/// space, or is a favourite no more.
const LOOK_HOLDS: Duration = Duration::from_secs(600);

/// How often a look begins again because the settings changed during it,
/// before it is left to the next sync.
const TRIES: usize = 3;

/// What a look asks of the account's settings.
struct Question {
    rooms: Vec<OwnedRoomId>,
    /// Takes the answers as they come, each with its room. One that can't be
    /// given is left out.
    answers: mpsc::UnboundedSender<(OwnedRoomId, Answer)>,
}

/// Which rooms' keys go to the key backup, shared by an account's store and
/// its actor.
#[derive(Clone)]
pub struct BackupRooms(Arc<Shared>);

struct Shared {
    quiet: Mutex<Quiet>,
    /// When the look that `quiet` remembers ended.
    looked: Mutex<Option<Instant>>,
    /// Whether the account's rooms have all come since it started.
    listed: AtomicBool,
    /// How many keys the last look passed over.
    kept: AtomicUsize,
    route: Mutex<Option<mpsc::UnboundedSender<Question>>>,
    /// Counts the changes of what the settings say.
    settings: watch::Sender<u64>,
}

impl std::fmt::Debug for BackupRooms {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackupRooms").finish_non_exhaustive()
    }
}

impl Default for BackupRooms {
    fn default() -> Self {
        Self(Arc::new(Shared {
            quiet: Mutex::new(Quiet::new()),
            looked: Mutex::new(None),
            listed: AtomicBool::new(false),
            kept: AtomicUsize::new(0),
            route: Mutex::new(None),
            settings: watch::Sender::new(0),
        }))
    }
}

fn locked<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

impl BackupRooms {
    /// A key was saved, or the state of the backup was reset. To call once
    /// that can be read.
    pub(crate) fn keys_changed(&self) {
        locked(&self.0.quiet).changed();
    }

    /// What the settings say may have changed. To call once that can be read.
    pub(crate) fn settings_changed(&self) {
        locked(&self.0.quiet).changed();
        self.0.settings.send_modify(|n| *n = n.wrapping_add(1));
    }

    /// The account's list of rooms is complete for this run. Until then a room
    /// may be in a space that the client has not heard of.
    pub(crate) fn rooms_listed(&self) {
        self.0.listed.store(true, Ordering::Release);
        self.settings_changed();
    }

    /// Tells of each change of the settings.
    pub(crate) fn watch_settings(&self) -> watch::Receiver<u64> {
        self.0.settings.subscribe()
    }

    /// The keys of `store` to upload to the backup `version` next, `limit` of
    /// them at most.
    ///
    /// # Errors
    ///
    /// When the store can't be read.
    pub(crate) async fn next<S: CryptoStore>(
        &self,
        store: &S,
        version: &str,
        limit: usize,
    ) -> Result<Vec<InboundGroupSession>, S::Error> {
        for _ in 0..TRIES {
            let settings = *self.0.settings.borrow();
            let keys = self.look(store, version, limit).await?;
            // A room that was left out while the others were asked about must
            // not go with what was read before.
            if keys.is_empty() || *self.0.settings.borrow() == settings {
                return Ok(keys);
            }
        }
        Ok(Vec::new())
    }

    /// One look at the keys of `store`, as [`Self::next`] has it.
    async fn look<S: CryptoStore>(
        &self,
        store: &S,
        version: &str,
        limit: usize,
    ) -> Result<Vec<InboundGroupSession>, S::Error> {
        let look = {
            let quiet = locked(&self.0.quiet);
            let looked = *locked(&self.0.looked);
            if quiet.quiet() && looked.is_some_and(|at| at.elapsed() < LOOK_HOLDS) {
                return Ok(Vec::new());
            }
            quiet.begin()
        };
        let mut asked = first_ask(limit, self.0.kept.load(Ordering::Relaxed));
        // What stays or could not be read is asked about once in a look. The
        // core reads on only where none of the rooms goes, so no answer that
        // one goes is older than the read it is for.
        let mut known = HashMap::new();
        loop {
            let keys = store
                .inbound_group_sessions_for_backup(version, asked)
                .await?;
            self.ask(&keys, &mut known).await;
            let answers: Vec<Answer> = keys
                .iter()
                .map(|key| known.get(key.room_id()).copied().unwrap_or(Answer::Unread))
                .collect();
            let next = batch(&answers, asked, limit);
            match next {
                Batch::More(more) => asked = more,
                Batch::Take(places) => {
                    let read = places.last().map_or(0, |last| last + 1);
                    self.0
                        .kept
                        .store(read.saturating_sub(places.len()), Ordering::Relaxed);
                    let mut places = places.into_iter().peekable();
                    return Ok(keys
                        .into_iter()
                        .enumerate()
                        .filter_map(|(at, key)| places.next_if_eq(&at).map(|_| key))
                        .collect());
                }
                Batch::Nothing { again } => {
                    self.0.kept.store(keys.len(), Ordering::Relaxed);
                    locked(&self.0.quiet).ended(look, &next);
                    *locked(&self.0.looked) = Some(Instant::now());
                    if !keys.is_empty() {
                        tracing::debug!(
                            name: log_events::ACCOUNT_BACKUP_KEPT,
                            keys = keys.len(),
                            rooms = known.len(),
                            unread = again
                        );
                    }
                    return Ok(Vec::new());
                }
            }
        }
    }

    /// Asks what the settings say of the rooms of `keys` that `known` lacks.
    async fn ask(&self, keys: &[InboundGroupSession], known: &mut HashMap<OwnedRoomId, Answer>) {
        let mut rooms: Vec<OwnedRoomId> = Vec::new();
        for key in keys {
            if !known.contains_key(key.room_id()) {
                known.insert(key.room_id().to_owned(), Answer::Unread);
                rooms.push(key.room_id().to_owned());
            }
        }
        if rooms.is_empty() {
            return;
        }
        self.answers(rooms, known).await;
    }

    /// Puts what the settings say of each of `rooms` into `known`; of fewer, or
    /// of none, where nobody gives the answers in time.
    async fn answers(&self, rooms: Vec<OwnedRoomId>, known: &mut HashMap<OwnedRoomId, Answer>) {
        let Some(route) = locked(&self.0.route).clone() else {
            return;
        };
        let (answers, mut answered) = mpsc::unbounded_channel();
        if route.send(Question { rooms, answers }).is_err() {
            return;
        }
        while let Ok(Some((room, answer))) =
            tokio::time::timeout(ANSWERS_WITHIN, answered.recv()).await
        {
            known.insert(room, answer);
        }
    }

    /// What the settings say of `room` now.
    pub(crate) async fn answer(&self, room: &RoomId) -> Answer {
        let mut known = HashMap::new();
        self.answers(vec![room.to_owned()], &mut known).await;
        known.remove(room).unwrap_or(Answer::Unread)
    }

    /// Answers the store's questions by the settings of the account `acct`,
    /// until the task that runs this is stopped. The route is there as soon as
    /// this returns.
    pub(crate) fn serve(
        &self,
        client: Client,
        acct: AcctId,
        lookups: Option<RoomSettingsLookups>,
    ) -> impl Future<Output = ()> + Send + 'static {
        let (route, mut questions) = mpsc::unbounded_channel::<Question>();
        *locked(&self.0.route) = Some(route);
        let shared = Arc::downgrade(&self.0);
        async move {
            while let Some(Question { rooms, answers }) = questions.recv().await {
                for rooms in rooms.chunks(AT_A_TIME) {
                    let Some(listed) = shared.upgrade().map(|s| s.listed.load(Ordering::Acquire))
                    else {
                        return;
                    };
                    if answers.is_closed() {
                        break;
                    }
                    for said in says(&client, acct, lookups.as_ref(), rooms, listed).await {
                        let _gone = answers.send(said);
                    }
                }
            }
        }
    }
}

/// What an account's actor needs of its key backup.
#[derive(Clone)]
pub struct BackupParts {
    rooms: BackupRooms,
    /// The account's key store, the one its client holds.
    store: Arc<DynCryptoStore>,
}

impl std::fmt::Debug for BackupParts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackupParts").finish_non_exhaustive()
    }
}

impl BackupParts {
    /// The parts of an account whose client holds `store`, which asks `rooms`.
    pub fn new(rooms: BackupRooms, store: impl IntoCryptoStore) -> Self {
        Self {
            rooms,
            store: store.into_crypto_store(),
        }
    }

    /// Which rooms' keys go.
    pub(crate) const fn rooms(&self) -> &BackupRooms {
        &self.rooms
    }

    /// The account's key store.
    pub(crate) fn store(&self) -> Arc<DynCryptoStore> {
        Arc::clone(&self.store)
    }

    /// Whether this device holds a room key that is not in its backup; none
    /// where that can't be read.
    pub(crate) async fn some_here(&self) -> Option<bool> {
        let counts = self.store.inbound_group_session_counts(None).await.ok()?;
        Some(counts.backed_up < counts.total)
    }

    /// Whether this device knows of keys of `room` in the backup.
    pub(crate) async fn earlier(&self, room: &RoomId) -> bool {
        self.store
            .get_inbound_group_sessions_by_room_id(room)
            .await
            .is_ok_and(|keys| keys.iter().any(InboundGroupSession::backed_up))
    }

    /// Where the keys of `room` go from this device, as the core has it
    /// (BK-7). Where they stay this reads every key of the room, which takes a
    /// while for a large one.
    pub(crate) async fn told(&self, room: &Room) -> Told {
        let encryption = room.encryption_state();
        let encrypted = (!encryption.is_unknown()).then(|| encryption.is_encrypted());
        let backing_up = backing_up(&room.client()).await;
        let answer = self.rooms.answer(room.room_id()).await;
        let goes = answer == Answer::Goes && backing_up == Some(true);
        let earlier = encrypted == Some(true) && !goes && self.earlier(room.room_id()).await;
        told(encrypted, backing_up, answer, earlier)
    }
}

/// Whether this device uploads room keys; none while the SDK sets that up.
pub(super) async fn backing_up(client: &Client) -> Option<bool> {
    let backups = client.encryption().backups();
    if backups.are_enabled().await {
        return Some(true);
    }
    match backups.state() {
        BackupState::Creating | BackupState::Enabling | BackupState::Resuming => None,
        _ => Some(false),
    }
}

/// What the account's settings say of each of `rooms`. An account that was
/// started without settings has none that could be read. `listed` is that the
/// client has heard of every room since the account started.
///
/// A yes counts only where it is sure: where everything it depends on is known
/// and could be read, or where nothing that is not known could change it. A
/// space that is not known yet may be the one that leaves the room out, and an
/// upload can't be taken back.
async fn says(
    client: &Client,
    acct: AcctId,
    lookups: Option<&RoomSettingsLookups>,
    rooms: &[OwnedRoomId],
    listed: bool,
) -> Vec<(OwnedRoomId, Answer)> {
    let Some(lookups) = lookups else {
        return Vec::new();
    };
    let (inputs, known) = ManyInputs::read_for_keys(client, rooms).await;
    let found = lookups
        .ask_rooms(&acct.to_string(), &inputs, BACKUP_UPLOAD)
        .await
        .unwrap_or_default();
    inputs
        .rooms()
        .zip(found)
        .map(|((room, _), found)| {
            let known = listed && known.contains(room);
            (room.to_owned(), answer_of(found.as_ref(), known))
        })
        .collect()
}

/// The answer that `found` gives of a room, of which everything the setting
/// depends on is `known` or not.
fn answer_of(found: Option<&RoomsOwn>, known: bool) -> Answer {
    match found {
        Some(RoomsOwn { value, certain, .. }) => match value {
            Value::Bool(true) if known || *certain => Answer::Goes,
            Value::Bool(false) => Answer::Stays,
            _ => Answer::Unread,
        },
        None => Answer::Unread,
    }
}

#[cfg(test)]
#[path = "backup_rooms_tests.rs"]
mod tests;
