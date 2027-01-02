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
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kyubi_core::key_backup::{Answer, Batch, Quiet, Told, batch, first_ask, told};
use matrix_sdk::encryption::backups::BackupState;
use matrix_sdk::ruma::{OwnedRoomId, RoomId};
use matrix_sdk::{Client, Room};
use matrix_sdk_base::crypto::olm::InboundGroupSession;
use matrix_sdk_base::crypto::store::{CryptoStore, DynCryptoStore, IntoCryptoStore};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot, watch};

use super::room_settings::{self, RoomSettingsLookups};
use crate::log_events;
use crate::storage::AcctId;

/// Whether a room's keys go to the key backup.
const BACKUP_UPLOAD: &str = "security.encryption.backup_upload";

/// How long the settings have to answer. The SDK holds a lock of its own while
/// it waits; what has not answered by then is asked again after the next sync.
const ANSWERS_WITHIN: Duration = Duration::from_secs(10);

/// What a look asks of the account's settings.
struct Question {
    rooms: Vec<OwnedRoomId>,
    /// One answer for each room, in order.
    answers: oneshot::Sender<Vec<Answer>>,
}

/// Which rooms' keys go to the key backup, shared by an account's store and
/// its actor.
#[derive(Clone)]
pub struct BackupRooms(Arc<Shared>);

struct Shared {
    quiet: Mutex<Quiet>,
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
        let look = {
            let quiet = locked(&self.0.quiet);
            if quiet.quiet() {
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
        for (room, answer) in rooms.iter().zip(self.answers(rooms.clone()).await) {
            known.insert(room.clone(), answer);
        }
    }

    /// What the settings say of each of `rooms`; fewer answers, or none, where
    /// nobody gives them in time.
    async fn answers(&self, rooms: Vec<OwnedRoomId>) -> Vec<Answer> {
        let Some(route) = locked(&self.0.route).clone() else {
            return Vec::new();
        };
        let (answers, answered) = oneshot::channel();
        if route.send(Question { rooms, answers }).is_err() {
            return Vec::new();
        }
        match tokio::time::timeout(ANSWERS_WITHIN, answered).await {
            Ok(Ok(answers)) => answers,
            Ok(Err(_)) | Err(_) => Vec::new(),
        }
    }

    /// What the settings say of `room` now.
    pub(crate) async fn answer(&self, room: &RoomId) -> Answer {
        let answers = self.answers(vec![room.to_owned()]).await;
        answers.first().copied().unwrap_or(Answer::Unread)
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
        async move {
            while let Some(Question { rooms, answers }) = questions.recv().await {
                let mut read = Vec::with_capacity(rooms.len());
                for room in &rooms {
                    if answers.is_closed() {
                        break;
                    }
                    read.push(says(&client, acct, lookups.as_ref(), room).await);
                }
                let _gone = answers.send(read);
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
async fn backing_up(client: &Client) -> Option<bool> {
    let backups = client.encryption().backups();
    if backups.are_enabled().await {
        return Some(true);
    }
    match backups.state() {
        BackupState::Creating | BackupState::Enabling | BackupState::Resuming => None,
        _ => Some(false),
    }
}

/// What the account's settings say of `room`. An account that was started
/// without settings has none that could be read.
async fn says(
    client: &Client,
    acct: AcctId,
    lookups: Option<&RoomSettingsLookups>,
    room: &RoomId,
) -> Answer {
    let Some(lookups) = lookups else {
        return Answer::Unread;
    };
    let inputs = match client.get_room(room) {
        Some(room) => room_settings::read_inputs(client, &room).await,
        // A room it has left or forgotten.
        None => room_settings::stranger_inputs(client, room).await,
    };
    let values = lookups
        .ask(&acct.to_string(), &inputs, &[BACKUP_UPLOAD.to_owned()])
        .await;
    answer_of(values)
}

/// The answer that a lookup's `values` give.
fn answer_of(values: Option<Vec<Option<Value>>>) -> Answer {
    match values.and_then(|values| values.into_iter().next().flatten()) {
        Some(Value::Bool(true)) => Answer::Goes,
        Some(Value::Bool(false)) => Answer::Stays,
        _ => Answer::Unread,
    }
}

#[cfg(test)]
#[path = "backup_rooms_tests.rs"]
mod tests;
