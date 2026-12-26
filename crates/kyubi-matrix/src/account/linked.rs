// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the user's own accounts have in common that others could see: a
//! homeserver, an address, a display name, rooms (D590;
//! [verification.md §126](../../../../docs/verification.md#126-the-privacy-audit)).
//!
//! Everything is compared as a number made from it ([`number`]), so that
//! nothing here holds a name or a room ID, and no account's client is asked
//! about another's. The homeserver and the route of every account are the
//! registry's. Its display name and its rooms are recorded here by its own
//! actor while it runs, and stay until kyubi ends or the account goes: an
//! account of a profile that was not active since kyubi started has none
//! ([`Links::unread`]). Nothing is written to disk and nothing is logged.
//!
//! Whether something in common is a finding is `kyubi_core::privacy_audit`'s
//! to say. Accounts of other profiles are never told apart in the answer.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use kyubi_core::privacy_audit::{Elsewhere, RoomFacts};
use tokio::sync::watch;

use crate::storage::AcctId;

/// What a number stands for, so that equal texts of two kinds differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    /// A homeserver.
    Server,
    /// The address servers see.
    Address,
    /// A display name.
    Name,
    /// A room.
    Room,
    /// A device, by its ID.
    Device,
    /// A device with the name it has.
    NamedDevice,
    /// An account, by its `acct-id`.
    Account,
    /// A setting, by its key.
    Setting,
    /// A network, by its number.
    Network,
}

impl Of {
    const fn domain(self) -> &'static [u8] {
        match self {
            Self::Server => b"server\0",
            Self::Address => b"address\0",
            Self::Name => b"name\0",
            Self::Room => b"room\0",
            Self::Device => b"device\0",
            Self::NamedDevice => b"named device\0",
            Self::Account => b"account\0",
            Self::Setting => b"setting\0",
            Self::Network => b"network\0",
        }
    }
}

/// The number that stands for `text`: the first eight bytes of a BLAKE3
/// hash, the same in every run. It stays in memory and in the sealed
/// `windows.enc` (D593), since a short text can be guessed from it.
#[must_use]
pub fn number(of: Of, text: &str) -> u64 {
    let mut hasher = blake3::Hasher::new();
    hasher.update(of.domain());
    hasher.update(text.as_bytes());
    let mut first = [0_u8; 8];
    first.copy_from_slice(&hasher.finalize().as_bytes()[..8]);
    u64::from_le_bytes(first)
}

/// What is known of an account's display name.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Name {
    /// Its homeserver has not said.
    #[default]
    Unknown,
    /// It has none.
    Unset,
    /// It has the name with this number.
    Is(u64),
}

impl Name {
    const fn number(self) -> Option<u64> {
        match self {
            Self::Is(name) => Some(name),
            Self::Unknown | Self::Unset => None,
        }
    }
}

/// What one account's actor recorded.
#[derive(Clone, Default)]
struct Known {
    name: Name,
    rooms: Option<HashSet<u64>>,
}

/// What the accounts that ran in this process recorded. Cheap to clone; all
/// clones are one table.
#[derive(Clone, Default)]
pub struct Linked {
    known: Arc<Mutex<HashMap<AcctId, Known>>>,
    /// Marked at every change, so that a window hears of what accounts of
    /// other profiles recorded.
    changed: watch::Sender<()>,
}

impl std::fmt::Debug for Linked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Linked")
            .field("accounts", &self.lock().len())
            .finish()
    }
}

impl Linked {
    fn lock(&self) -> MutexGuard<'_, HashMap<AcctId, Known>> {
        // Plain data: a panic elsewhere leaves no half-made entry.
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Records the display name `acct` has, or that it has none. Two names
    /// that differ in case or in the white space around them count as one.
    pub fn record_name(&self, acct: AcctId, name: Option<&str>) {
        let name = name
            .map(|name| name.trim().to_lowercase())
            .filter(|name| !name.is_empty());
        let name = name.map_or(Name::Unset, |name| Name::Is(number(Of::Name, &name)));
        let before = std::mem::replace(&mut self.lock().entry(acct).or_default().name, name);
        if before != name {
            self.touch();
        }
    }

    /// Records the rooms `acct` is in, by ID, in the place of those it
    /// recorded before.
    pub fn record_rooms<'r>(&self, acct: AcctId, rooms: impl Iterator<Item = &'r str>) {
        let rooms: Option<HashSet<_>> = Some(rooms.map(|room| number(Of::Room, room)).collect());
        let changed = {
            let mut known = self.lock();
            let held = &mut known.entry(acct).or_default().rooms;
            let changed = *held != rooms;
            *held = rooms;
            changed
        };
        if changed {
            self.touch();
        }
    }

    /// Forgets `acct`, which was removed.
    pub fn forget(&self, acct: AcctId) {
        self.lock().remove(&acct);
        self.touch();
    }

    /// Says that what accounts have in common may have changed, as after a
    /// move to another profile.
    pub fn touch(&self) {
        self.changed.send_replace(());
    }

    /// Hears of every later change.
    #[must_use]
    pub fn changes(&self) -> watch::Receiver<()> {
        self.changed.subscribe()
    }

    /// What the accounts of one profile, `own`, have in common with each
    /// other and with the accounts of the others.
    #[must_use]
    pub fn links(&self, own: &[Place], others: &[Place]) -> Links {
        let known = self.lock();
        let of = |place: &Place| known.get(&place.acct).cloned().unwrap_or_default();
        let mut rooms: HashMap<u64, RoomFacts> = HashMap::new();
        for (at, place) in own.iter().enumerate() {
            for room in of(place).rooms.into_iter().flatten() {
                rooms.entry(room).or_default().accounts.push(at);
            }
        }
        let mut elsewhere = Elsewhere::default();
        let mut unread = 0;
        for place in others {
            let known = of(place);
            elsewhere.servers.push(place.server);
            elsewhere.addresses.extend(place.address);
            elsewhere.names.extend(known.name.number());
            unread += usize::from(known.rooms.is_none() || known.name == Name::Unknown);
            for room in known.rooms.into_iter().flatten() {
                if let Some(facts) = rooms.get_mut(&room) {
                    facts.elsewhere = true;
                }
            }
        }
        Links {
            unnamed: own
                .iter()
                .filter(|place| of(place).name == Name::Unknown)
                .count(),
            unreadable: false,
            accounts: own
                .iter()
                .map(|place| LinkFacts {
                    server: place.server,
                    address: place.address,
                    name: of(place).name.number(),
                })
                .collect(),
            elsewhere,
            // A room of one account alone says nothing.
            rooms: rooms
                .into_values()
                .filter(|room| room.accounts.len() > 1 || room.elsewhere)
                .collect(),
            unread,
        }
    }
}

/// Where the registry says an account is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// The account.
    pub acct: AcctId,
    /// The number of its homeserver.
    pub server: u64,
    /// The number of the address servers see it come from; none for an
    /// account over Tor, which has circuits of its own.
    pub address: Option<u64>,
}

/// What stands for one account of the profile asked about.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LinkFacts {
    /// The number of its homeserver.
    pub server: u64,
    /// The number of the address servers see it come from.
    pub address: Option<u64>,
    /// The number of its display name, if it has one and it is known.
    pub name: Option<u64>,
}

/// What [`Linked::links`] answers.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Links {
    /// The accounts asked about, in the order asked.
    pub accounts: Vec<LinkFacts>,
    /// What the accounts of other profiles have, one entry for each.
    pub elsewhere: Elsewhere,
    /// The rooms with more than one account in them.
    pub rooms: Vec<RoomFacts>,
    /// How many accounts of other profiles have recorded no rooms, or not
    /// what they are called.
    pub unread: usize,
    /// How many of the accounts asked about have not recorded what they are
    /// called.
    pub unnamed: usize,
    /// Whether the registry could not be read, so that nothing was compared.
    pub unreadable: bool,
}

impl std::fmt::Debug for Links {
    /// Without the numbers.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Links")
            .field("accounts", &self.accounts.len())
            .field("rooms", &self.rooms.len())
            .field("unread", &self.unread)
            .field("unnamed", &self.unnamed)
            .field("unreadable", &self.unreadable)
            .finish_non_exhaustive()
    }
}
