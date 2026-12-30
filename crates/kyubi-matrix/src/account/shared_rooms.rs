// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the accounts of a profile tell one another about the rooms that
//! several of them are in, so that one of them fetches a room's old messages
//! for all
//! ([D895](../../../../docs/architecture.md#decision-records)).
//!
//! Each account's task that fetches (`super::history`) puts on the
//! [`Board`] what it wants of each room and how far it has come. Who
//! fetches, and whose index a search asks, is `kyubi_core::history::shared`'s
//! to say from that (KR-1 to KR-13); section 192 of verification.md lists what
//! the shell has to keep to, points 1 to 7.
//!
//! There is one board for each profile (D134): nothing here reaches the
//! accounts of two. Nothing here is logged, and `Debug` prints no more than
//! the names of the types.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use kyubi_core::history::limits::cut_by_age;
use kyubi_core::history::shared::{Back, Keeper, Stake, TRANSIT_MS, gives_more, keeper};
use matrix_sdk::ruma::{OwnedRoomId, OwnedUserId, RoomId};
use matrix_sdk::{EncryptionState, Room};
use tokio::sync::watch;

use super::message_index::content::is_open;
use super::message_index::{Lending, MessageIndex};
use crate::storage::AcctId;

/// The boards of all profiles. Cheap to clone; all clones are one.
#[derive(Clone, Default)]
pub struct Boards(Arc<Mutex<HashMap<String, Board>>>);

impl std::fmt::Debug for Boards {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Boards").finish_non_exhaustive()
    }
}

impl Boards {
    /// The board of `profile`.
    #[must_use]
    pub fn profile(&self, profile: &str) -> Board {
        let mut boards = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        boards.entry(profile.to_owned()).or_default().clone()
    }

    /// Lets go of what `acct` said: it was removed, or is in another profile.
    pub(super) fn forget(&self, acct: AcctId) {
        let boards = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        for board in boards.values() {
            board.forget(acct);
        }
    }
}

/// What the accounts of one profile say.
#[derive(Clone, Default)]
pub struct Board {
    said: Arc<Mutex<Said>>,
    /// Counts up when what is said may change who fetches a room.
    changed: watch::Sender<u64>,
    /// How many times faster than the time answers are under way; only a
    /// test's.
    times: Option<u32>,
}

impl std::fmt::Debug for Board {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Board").finish_non_exhaustive()
    }
}

#[derive(Default)]
struct Said {
    /// A number for each person that an account ignores, the same for all.
    people: HashMap<OwnedUserId, u64>,
    /// The last of those numbers.
    next: u64,
    accounts: HashMap<AcctId, OfAccount>,
}

/// What one account says.
struct OfAccount {
    rooms: HashMap<OwnedRoomId, Wants>,
    ignored: Vec<u64>,
    index: Lending,
    /// When its homeserver last answered, or since when it runs.
    answered: Instant,
}

/// What an account wants of a room that it is in, and how far it is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Wants {
    pub back: Back,
    /// After how many days it deletes messages; `None` for never.
    pub kept: Option<u32>,
    /// Down to when its bottom gap was moved; 0 without one.
    pub oldest_ms: u64,
    /// Whether the room can be fetched once, as far as it knows.
    pub once: bool,
    pub refused: bool,
    /// Whether its homeserver gives nothing more below that gap.
    pub ended: bool,
    /// How many requests for the room failed since the last page.
    pub failures: u32,
}

impl Wants {
    /// Whether another account may see it otherwise when it is this than when
    /// it was `other`: a keeper that comes further stays it (KR-3).
    fn differs(self, other: Self) -> bool {
        let oldest_ms = self.oldest_ms;
        self.oldest_ms > other.oldest_ms || self != Self { oldest_ms, ..other }
    }
}

/// Whether the room is encrypted, and whether its history is open to every
/// member, as the client knows it now (point 4 of section 192). What is not
/// known counts as encrypted, and as closed.
pub(super) fn stands(room: &Room) -> (bool, bool) {
    let encrypted = !matches!(room.encryption_state(), EncryptionState::NotEncrypted);
    let visible = room.history_visibility();
    let open = visible.is_some_and(|who| is_open(Some(who.as_str())));
    (encrypted, open)
}

impl Board {
    fn with<T>(&self, work: impl FnOnce(&mut Said) -> T) -> T {
        work(&mut self.said.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// This board, with answers under way for a part of the time.
    #[must_use]
    pub fn hurried(mut self, times: u32) -> Self {
        self.times = Some(times);
        self
    }

    /// How long an answer is under way at most.
    pub(super) fn transit_ms(&self) -> u64 {
        TRANSIT_MS / u64::from(self.times.unwrap_or(1).max(1))
    }

    /// Hears of what may change who fetches a room.
    pub(super) fn changes(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }

    /// Says what `acct`, whose index is `index` and which ignores `ignored`,
    /// wants of its rooms, in place of what it said before.
    pub(super) fn say(
        &self,
        acct: AcctId,
        index: &MessageIndex,
        ignored: &BTreeSet<OwnedUserId>,
        rooms: HashMap<OwnedRoomId, Wants>,
    ) {
        let news = self.with(|said| {
            let mut numbers = Vec::with_capacity(ignored.len());
            for person in ignored {
                let number = said.people.entry(person.clone()).or_insert_with(|| {
                    said.next = said.next.saturating_add(1);
                    said.next
                });
                numbers.push(*number);
            }
            let now = OfAccount {
                rooms,
                ignored: numbers,
                index: index.lend(),
                answered: Instant::now(),
            };
            match said.accounts.get_mut(&acct) {
                None => {
                    said.accounts.insert(acct, now);
                    true
                }
                Some(before) => {
                    let news = before.ignored != now.ignored
                        || before.rooms.len() != now.rooms.len()
                        || now.rooms.iter().any(|(room, wants)| {
                            before.rooms.get(room).is_none_or(|was| wants.differs(*was))
                        });
                    before.rooms = now.rooms;
                    before.ignored = now.ignored;
                    before.index = now.index;
                    news
                }
            }
        });
        self.tell(news);
    }

    /// The homeserver of `acct` answered.
    pub(super) fn answered(&self, acct: AcctId) {
        self.with(|said| {
            if let Some(of_account) = said.accounts.get_mut(&acct) {
                of_account.answered = Instant::now();
            }
        });
    }

    /// Takes back what `acct` said of its rooms: it cannot tell any more.
    pub(super) fn take_back(&self, acct: AcctId) {
        let news = self.with(|said| {
            let of_account = said.accounts.get_mut(&acct);
            of_account.is_some_and(|of_account| !std::mem::take(&mut of_account.rooms).is_empty())
        });
        self.tell(news);
    }

    /// Lets go of all that `acct` said, and of whom nobody else ignores.
    fn forget(&self, acct: AcctId) {
        let news = self.with(|said| {
            let gone = said.accounts.remove(&acct).is_some();
            if gone {
                let still: BTreeSet<u64> = said
                    .accounts
                    .values()
                    .flat_map(|of_account| of_account.ignored.iter().copied())
                    .collect();
                said.people.retain(|_, number| still.contains(number));
            }
            gone
        });
        self.tell(news);
    }

    fn tell(&self, news: bool) {
        if news {
            self.changed
                .send_modify(|count| *count = count.wrapping_add(1));
        }
    }

    /// Who fetches what is below the bottom gap of `room` for `own`. `to_run`
    /// are the accounts of the profile that are to run, and `waited` is for
    /// how long `own` has been.
    pub(super) fn keeper(
        &self,
        own: AcctId,
        room: &RoomId,
        to_run: &BTreeSet<AcctId>,
        waited: Duration,
    ) -> Keeper {
        self.with(|said| {
            let mut stakes = Vec::new();
            let mut at = usize::MAX;
            for acct in to_run {
                let Some(of_account) = said.accounts.get(acct) else {
                    continue;
                };
                let Some(wants) = of_account.rooms.get(room) else {
                    continue;
                };
                if *acct == own {
                    at = stakes.len();
                }
                stakes.push(Stake {
                    acct: acct.as_u128(),
                    back: wants.back,
                    kept: wants.kept,
                    ignored: of_account.ignored.clone(),
                    oldest_ms: wants.oldest_ms,
                    able: gives_more(
                        wants.refused,
                        wants.ended,
                        wants.failures,
                        millis(of_account.answered.elapsed()),
                    ),
                    once: wants.once,
                });
            }
            let silent = to_run.iter().any(|acct| !said.accounts.contains_key(acct));
            keeper(&stakes, at, silent, millis(waited))
        })
    }

    /// The moment before which `own` deletes the messages of `room` for their
    /// age; none where it did not say what it wants of it.
    pub(super) fn cut_ms(&self, own: AcctId, room: &RoomId, now_ms: u64) -> Option<u64> {
        self.with(|said| {
            let wants = said.accounts.get(&own)?.rooms.get(room)?;
            Some(cut_by_age(wants.kept, now_ms))
        })
    }

    /// The index of `acct`, while its account runs.
    pub(super) fn index(&self, acct: AcctId) -> Option<MessageIndex> {
        self.with(|said| said.accounts.get(&acct)?.index.index())
    }
}

fn millis(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
#[path = "shared_rooms_tests.rs"]
mod tests;
