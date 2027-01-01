// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The account book: the installation's state key and the sealed account
//! registry, opened once at startup and written whenever an account is
//! added or removed (D32;
//! [accounts-and-crypto.md](../../../docs/accounts-and-crypto.md#the-account-registry-and-acct-ids)).
//!
//! What to do about the state key at startup is the core's
//! `state_key_action` (ST-8, ST-18); a new account's label number and order are
//! the core's `next_account_label` (ST-6) and `next_order` (ST-7). This
//! module reads the facts, asks, and carries out the answers. Writes are
//! serialized by one lock, held from reading the registry in memory to
//! the atomic rename of the sealed file, so two logins that finish at
//! once never lose an entry.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use kyubi_core::storage::StateKeyAction;
use zeroize::Zeroizing;

use super::account_settings::{self, Locked};
use super::keys::StateKey;
use super::registry::{NetworkPolicy, REGISTRY_FILE, Registry, RegistryEntry, RegistryError};
use super::rooms::RoomsRead;
use super::sealed::SealError;
use super::secrets::{AcctId, SecretStore, StoreError};

/// The prefix of a default label; the number after it is the core's.
const LABEL_PREFIX: &str = "Account ";

/// Opening the book or adding an account to it failed. Messages name the
/// step, never an account.
#[derive(Debug, thiserror::Error)]
pub enum BookError {
    /// The secret store could not be read or written.
    #[error("the state key could not be read or stored")]
    Key(#[source] StoreError),
    /// The registry could not be read, sealed or written.
    #[error("the account registry could not be read or written")]
    Registry(#[source] RegistryError),
    /// A registry that only a lost key opened could not be set aside.
    #[error("the unreadable account registry could not be set aside")]
    SetAside(#[source] std::io::Error),
    /// The store has no key for the registry that is there, and is not one
    /// whose missing key means that it was lost: the root held accounts
    /// before the harness file was put there, or the fixture store lost its
    /// key. Nothing was changed (ST-18).
    #[error(
        "this data root holds accounts that its secret store has no key for, as when a harness \
         file is put beside them; nothing in it was changed"
    )]
    NotThisStores,
    /// It could not be told whether there is a registry.
    #[error("could not look for the account registry")]
    Look(#[source] std::io::Error),
    /// Every label number or every order is taken (ST-6, ST-7).
    #[error("no label number or order is left for a new account")]
    Exhausted,
    /// The registry was to be written and that failed, and it cannot be read
    /// back to see which of the two is on the disk.
    #[error("it is not known whether the account registry was written")]
    Unknown,
    /// The account registry is there, and the key it is sealed under is not.
    #[error("the key of the account registry is not in the key storage")]
    NoKey,
    /// The lock was poisoned by a panic in another writer.
    #[error("the account registry lock was poisoned")]
    Poisoned,
}

/// What an added account was given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Added {
    /// The default label, "Account N".
    pub label: String,
    /// Its position in account lists.
    pub order: u32,
}

/// The state key and the registry of one data directory.
pub struct AccountBook {
    data: PathBuf,
    key: StateKey,
    registry: Mutex<Registry>,
    set_aside: Option<PathBuf>,
}

impl std::fmt::Debug for AccountBook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountBook")
            .field("set_aside", &self.set_aside.is_some())
            .finish_non_exhaustive()
    }
}

impl AccountBook {
    /// Opens the book of `data`: asks the core what to do about the state
    /// key, given which store it is, whether it holds one and whether a
    /// registry file exists, and does it. Nothing on the disk or in the store
    /// is created or changed before the core has answered. A registry that only a lost key opened is
    /// renamed aside untouched (`accounts.enc.set-aside-<n>`) and a fresh
    /// one started; [`Self::set_aside`] then names it, so the caller can
    /// tell the user.
    ///
    /// # Errors
    ///
    /// [`BookError::NotThisStores`] when the core refuses, with
    /// nothing changed; when the store or the file system fails; or when the registry is
    /// there with its key but does not open, which this module never
    /// replaces.
    pub fn open(store: &dyn SecretStore, data: &Path) -> Result<Self, BookError> {
        let key = StateKey::read(store).map_err(BookError::Key)?;
        let file = data.join(REGISTRY_FILE);
        // A look that fails stops the start: taken for "no", it would have a
        // fresh key and registry made beside the accounts that are there.
        let exists = file.try_exists().map_err(BookError::Look)?;
        let (key, registry, set_aside) =
            match kyubi_core::storage::state_key_action(store.kind(), key.is_some(), exists) {
                StateKeyAction::Refuse => return Err(BookError::NotThisStores),
                StateKeyAction::UseExisting => {
                    let key = key.ok_or(BookError::Key(StoreError::BadName))?;
                    let registry = Registry::load(data, &key)
                        .map_err(BookError::Registry)?
                        .unwrap_or_default();
                    (key, registry, None)
                }
                StateKeyAction::CreateFresh => (
                    StateKey::create(store).map_err(BookError::Key)?,
                    Registry::default(),
                    None,
                ),
                StateKeyAction::SetAsideRegistry => {
                    let aside = free_aside_name(data);
                    std::fs::rename(&file, &aside).map_err(BookError::SetAside)?;
                    (
                        StateKey::create(store).map_err(BookError::Key)?,
                        Registry::default(),
                        Some(aside),
                    )
                }
            };
        Ok(Self {
            data: data.to_owned(),
            key,
            registry: Mutex::new(registry),
            set_aside,
        })
    }

    /// Opens the book of `data` for a program that only works on accounts
    /// that are there, such as `kyubi config edit`: it makes no key and no
    /// registry, and moves none aside. `None` when there is no account yet.
    ///
    /// # Errors
    ///
    /// As [`Self::open`], and [`BookError::NoKey`] when a registry is there
    /// and its key is not.
    pub fn open_existing(store: &dyn SecretStore, data: &Path) -> Result<Option<Self>, BookError> {
        let key = StateKey::read(store).map_err(BookError::Key)?;
        let exists = data
            .join(REGISTRY_FILE)
            .try_exists()
            .map_err(BookError::Look)?;
        match kyubi_core::storage::state_key_action(store.kind(), key.is_some(), exists) {
            StateKeyAction::Refuse => Err(BookError::NotThisStores),
            StateKeyAction::UseExisting if exists => Self::open(store, data).map(Some),
            StateKeyAction::UseExisting | StateKeyAction::CreateFresh => Ok(None),
            StateKeyAction::SetAsideRegistry => Err(BookError::NoKey),
        }
    }

    /// The file an unreadable registry was moved to at opening, if one was.
    #[must_use]
    pub fn set_aside(&self) -> Option<&Path> {
        self.set_aside.as_deref()
    }

    /// A copy of the registry as it stands.
    ///
    /// # Errors
    ///
    /// [`BookError::Poisoned`] when a writer panicked.
    pub fn registry(&self) -> Result<Registry, BookError> {
        Ok(self
            .registry
            .lock()
            .map_err(|_poison| BookError::Poisoned)?
            .clone())
    }

    /// Records a new account in `profile`, enabled, with the label number
    /// and order the core gives, and writes the sealed registry before
    /// returning. Blocking: call it from `spawn_blocking`.
    ///
    /// # Errors
    ///
    /// [`BookError::Exhausted`] when the core has no number or order left;
    /// otherwise when the registry cannot be written, in which case the
    /// entry is not kept in memory either.
    pub fn add(
        &self,
        acct: AcctId,
        homeserver: &str,
        network: NetworkPolicy,
        profile: &str,
    ) -> Result<Added, BookError> {
        let mut registry = self
            .registry
            .lock()
            .map_err(|_poison| BookError::Poisoned)?;
        let used: Vec<u32> = registry
            .accounts
            .iter()
            .filter_map(|e| e.label.strip_prefix(LABEL_PREFIX)?.parse().ok())
            .collect();
        let orders: Vec<u32> = registry.accounts.iter().map(|e| e.order).collect();
        let number = kyubi_core::storage::next_account_label(&used);
        let order = kyubi_core::storage::next_order(&orders).ok_or(BookError::Exhausted)?;
        if number == 0 {
            return Err(BookError::Exhausted);
        }
        let label = format!("{LABEL_PREFIX}{number}");
        let mut next = registry.clone();
        next.accounts.push(RegistryEntry {
            acct,
            label: label.clone(),
            homeserver: homeserver.to_owned(),
            network,
            order,
            enabled: true,
            profile: profile.to_owned(),
        });
        next.save(&self.data, &self.key)
            .map_err(BookError::Registry)?;
        *registry = next;
        Ok(Added { label, order })
    }

    /// Deletes `acct`'s entry and writes the sealed registry before
    /// returning; the other entries, their `order` among them, stay as they
    /// are. An entry that is not
    /// there is already deleted, and the registry is not written, so a
    /// removal's last step can be carried out again. Blocking: call it from
    /// `spawn_blocking`.
    ///
    /// # Errors
    ///
    /// When the registry cannot be written, in which case the entry is kept
    /// in memory too.
    pub fn remove(&self, acct: AcctId) -> Result<(), BookError> {
        let mut registry = self
            .registry
            .lock()
            .map_err(|_poison| BookError::Poisoned)?;
        if !registry.accounts.iter().any(|e| e.acct == acct) {
            return Ok(());
        }
        let mut next = registry.clone();
        next.accounts.retain(|e| e.acct != acct);
        next.save(&self.data, &self.key)
            .map_err(BookError::Registry)?;
        *registry = next;
        Ok(())
    }

    /// Records that `acct` belongs to `profile` from now on, and writes the
    /// sealed registry before returning; nothing else of its entry changes.
    /// Answers whether it is there. Blocking: call it from `spawn_blocking`.
    ///
    /// # Errors
    ///
    /// When the registry cannot be written, in which case the entry keeps
    /// its profile in memory too.
    pub fn set_profile(&self, acct: AcctId, profile: &str) -> Result<bool, BookError> {
        self.set(acct, |entry| profile.clone_into(&mut entry.profile))
    }

    /// Records that every account of profile `from` belongs to `to` from now
    /// on, in one write of the sealed registry, and answers which they are,
    /// with their `order` (D243). Blocking: call it from `spawn_blocking`.
    ///
    /// # Errors
    ///
    /// When the registry was not written, in which case every entry keeps its
    /// profile in memory too; [`BookError::Unknown`] when that cannot be
    /// told.
    pub fn rename_profile(&self, from: &str, to: &str) -> Result<Vec<(AcctId, u32)>, BookError> {
        self.reassign(|entry| (entry.profile == from).then(|| to.to_owned()))
    }

    /// Records that each account of `moves` belongs to the profile named with
    /// it from now on, in one write of the sealed registry, and answers which
    /// were there, with their `order` (D244). Blocking: call it from
    /// `spawn_blocking`.
    ///
    /// # Errors
    ///
    /// As [`Self::rename_profile`].
    pub fn set_profiles(
        &self,
        moves: &[(AcctId, String)],
    ) -> Result<Vec<(AcctId, u32)>, BookError> {
        self.reassign(|entry| {
            let to = moves.iter().find(|(acct, _)| *acct == entry.acct);
            to.map(|(_, profile)| profile.clone())
        })
    }

    /// Puts every account that `to` answers a profile for in that profile,
    /// in one write.
    fn reassign(
        &self,
        to: impl Fn(&RegistryEntry) -> Option<String>,
    ) -> Result<Vec<(AcctId, u32)>, BookError> {
        let mut registry = self
            .registry
            .lock()
            .map_err(|_poison| BookError::Poisoned)?;
        let mut next = registry.clone();
        let mut changed = Vec::new();
        for entry in &mut next.accounts {
            if let Some(profile) = to(entry) {
                entry.profile = profile;
                changed.push((entry.acct, entry.order));
            }
        }
        if changed.is_empty() {
            return Ok(changed);
        }
        if let Err(failed) = next.save(&self.data, &self.key) {
            // The new file may be in place all the same, if the last step
            // alone failed. What follows takes the old settings away or the
            // new ones, so it goes by what the file says.
            match Registry::load(&self.data, &self.key) {
                Ok(Some(there)) if there == next => {}
                Ok(Some(there)) if there == *registry => return Err(BookError::Registry(failed)),
                _ => return Err(BookError::Unknown),
            }
        }
        *registry = next;
        Ok(changed)
    }

    /// Gives the account's entry the connection `network` and writes the
    /// registry (D541). Answers whether it is there. Blocking: call it from
    /// `spawn_blocking`.
    ///
    /// # Errors
    ///
    /// When the registry cannot be written, in which case the entry keeps
    /// its connection in memory too.
    pub fn set_network(&self, acct: AcctId, network: &NetworkPolicy) -> Result<bool, BookError> {
        self.set(acct, |entry| entry.network = network.clone())
    }

    /// Moves `acct` to the place of `onto` among the accounts of its profile
    /// (D941), with the numbers the core deals out (`arrange_accounts`,
    /// RA-10), and writes the registry. Answers each account of the profile
    /// with its number, in the order they stand in afterwards; `None` where
    /// the two are not in one profile or the core has no number left, and
    /// nothing is written then. Blocking: call it from `spawn_blocking`.
    ///
    /// # Errors
    ///
    /// When the registry cannot be written, in which case the accounts keep
    /// their places in memory too.
    pub fn arrange(
        &self,
        acct: AcctId,
        onto: AcctId,
    ) -> Result<Option<Vec<(AcctId, u32)>>, BookError> {
        let mut registry = self
            .registry
            .lock()
            .map_err(|_poison| BookError::Poisoned)?;
        let Some(profile) = registry
            .accounts
            .iter()
            .find(|e| e.acct == acct)
            .map(|e| e.profile.clone())
        else {
            return Ok(None);
        };
        let mut rail: Vec<(u64, &RegistryEntry)> = (0..)
            .zip(&registry.accounts)
            .filter(|(_, e)| e.profile == profile)
            .collect();
        rail.sort_by_key(|(_, e)| e.order);
        let place = |acct| rail.iter().position(|(_, e)| e.acct == acct);
        let (Some(from), Some(to)) = (place(acct), place(onto)) else {
            return Ok(None);
        };
        let numbers: Vec<(u64, u32)> = rail.iter().map(|(at, e)| (*at, e.order)).collect();
        let Some(arranged) = kyubi_core::rail_order::arrange_accounts(&numbers, from, to) else {
            return Ok(None);
        };
        let mut next = registry.clone();
        let mut placed = Vec::new();
        for (entry, at) in next.accounts.iter_mut().zip(0_u64..) {
            if let Some((_, order)) = arranged.iter().find(|(id, _)| *id == at) {
                entry.order = *order;
                placed.push((entry.acct, entry.order));
            }
        }
        placed.sort_by_key(|(_, order)| *order);
        if arranged != numbers {
            next.save(&self.data, &self.key)
                .map_err(BookError::Registry)?;
            *registry = next;
        }
        Ok(Some(placed))
    }

    /// Has the account's entry say whether the account is `enabled`, and
    /// writes the registry where that is something else (D594). Answers
    /// whether it is there. Blocking: call it from `spawn_blocking`.
    ///
    /// # Errors
    ///
    /// When the registry cannot be written, in which case the entry stays as
    /// it was in memory too.
    pub fn set_enabled(&self, acct: AcctId, enabled: bool) -> Result<bool, BookError> {
        let registry = self.registry()?;
        match registry.accounts.iter().find(|entry| entry.acct == acct) {
            Some(entry) if entry.enabled == enabled => Ok(true),
            Some(_) => self.set(acct, |entry| entry.enabled = enabled),
            None => Ok(false),
        }
    }

    /// Changes the account's entry and writes the registry.
    fn set(
        &self,
        acct: AcctId,
        change: impl FnOnce(&mut RegistryEntry),
    ) -> Result<bool, BookError> {
        let mut registry = self
            .registry
            .lock()
            .map_err(|_poison| BookError::Poisoned)?;
        let mut next = registry.clone();
        let Some(entry) = next.accounts.iter_mut().find(|e| e.acct == acct) else {
            return Ok(false);
        };
        change(entry);
        next.save(&self.data, &self.key)
            .map_err(BookError::Registry)?;
        *registry = next;
        Ok(true)
    }
}

impl AccountBook {
    /// Reads the windows' saved layouts, opened under the state key
    /// (`super::windows`). Blocking: call it from `spawn_blocking`.
    ///
    /// # Errors
    ///
    /// When the file cannot be read or does not open under the key.
    pub fn read_windows(&self) -> Result<Option<Zeroizing<Vec<u8>>>, SealError> {
        super::windows::read(&self.data, self.key.as_bytes())
    }

    /// Writes the windows' saved layouts, sealed under the state key.
    /// Blocking: call it from `spawn_blocking`.
    ///
    /// # Errors
    ///
    /// When it cannot be sealed or written; the file there stays.
    pub fn write_windows(&self, plaintext: &[u8]) -> Result<(), SealError> {
        super::windows::write(&self.data, self.key.as_bytes(), plaintext)
    }

    /// Sets the windows' saved layouts aside as `windows.enc.rejected-<n>`
    /// (`super::windows::set_aside`). Blocking: call it from
    /// `spawn_blocking`.
    ///
    /// # Errors
    ///
    /// When the rename fails.
    pub fn set_windows_aside(&self) -> std::io::Result<Option<PathBuf>> {
        super::windows::set_aside(&self.data)
    }

    /// Deletes the set-aside copies of the windows' saved layouts
    /// (`super::windows::clear_rejected`). Blocking: call it from
    /// `spawn_blocking`.
    ///
    /// # Errors
    ///
    /// When the directory cannot be listed or a copy cannot be deleted.
    pub fn clear_windows_rejected(&self) -> std::io::Result<usize> {
        super::windows::clear_rejected(&self.data)
    }
}

impl AccountBook {
    /// Reads `acct`'s own settings (`super::account_settings`). Blocking.
    #[must_use]
    pub fn read_settings(&self, acct: AcctId) -> RoomsRead {
        account_settings::read(&self.data, acct, &self.key)
    }

    /// Seals and writes `acct`'s own settings. Blocking.
    ///
    /// # Errors
    ///
    /// When they cannot be sealed or written; the file there stays.
    pub fn write_settings(
        &self,
        acct: AcctId,
        document: &Zeroizing<String>,
    ) -> Result<(), SealError> {
        account_settings::write(&self.data, acct, &self.key, document)
    }

    /// Sets `acct`'s own settings aside, still sealed. Blocking.
    ///
    /// # Errors
    ///
    /// When the file cannot be renamed.
    pub fn discard_settings(&self, acct: AcctId) -> std::io::Result<()> {
        account_settings::discard(&self.data, acct)
    }

    /// Keeps other programs from changing settings of `acct`
    /// (`super::account_settings::lock`). Blocking.
    ///
    /// # Errors
    ///
    /// When the lock file cannot be made or locked.
    pub fn lock_settings(
        &self,
        acct: AcctId,
        what: Locked,
    ) -> std::io::Result<Option<std::fs::File>> {
        account_settings::lock(&self.data, acct, what)
    }
}

/// `accounts.enc.set-aside-<n>` for the least `n` from 1 not yet used.
fn free_aside_name(data: &Path) -> PathBuf {
    let mut n: u32 = 1;
    loop {
        let candidate = data.join(format!("{REGISTRY_FILE}.set-aside-{n}"));
        if !candidate.exists() || n == u32::MAX {
            return candidate;
        }
        n += 1;
    }
}
