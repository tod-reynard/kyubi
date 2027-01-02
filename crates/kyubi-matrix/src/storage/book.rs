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

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use kyubi_core::storage::StateKeyAction;
use kyubi_core::vpn_exits::{Moment, Rules, changes_itself};
use zeroize::Zeroizing;

use super::account_settings::{self, Locked};
use super::exits::{Drawn, ExitSettings, ExitSource, Exits, KeptList, ListFacts, Seeker};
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
    /// The lists of VPN exits could not be read or written, or do not open
    /// under the state key.
    #[error("the lists of VPN exits could not be read or written")]
    Exits(#[source] SealError),
    /// Another account got the exit meanwhile (D1390).
    #[error("another account has that VPN exit")]
    ExitTaken,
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

/// The lists of VPN exits, read when they are first needed.
#[derive(Default)]
struct KnownExits {
    kept: Option<Exits>,
    drawn: Drawn,
}

/// What became of the exits that change when a profile is activated.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Redrawn {
    /// How many accounts got another exit.
    pub changed: usize,
    /// How many kept theirs, since there was no other.
    pub kept: usize,
}

/// The state key and the registry of one data directory.
pub struct AccountBook {
    data: PathBuf,
    key: StateKey,
    registry: Mutex<Registry>,
    /// Locked while `registry` is, and after it.
    exits: Mutex<KnownExits>,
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
            exits: Mutex::default(),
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
    /// entry is not kept in memory either. [`BookError::ExitTaken`] when
    /// another account has the exit `network` is.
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
        self.take_exit(&registry, acct, &network)?;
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
        // Before the entry, without which this step counts as done.
        self.leave_exits(&registry, acct)?;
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
    /// its connection in memory too, and [`BookError::ExitTaken`] when
    /// another account has the exit `network` is.
    pub fn set_network(&self, acct: AcctId, network: &NetworkPolicy) -> Result<bool, BookError> {
        let mut registry = self
            .registry
            .lock()
            .map_err(|_poison| BookError::Poisoned)?;
        if !registry.accounts.iter().any(|entry| entry.acct == acct) {
            return Ok(false);
        }
        self.take_exit(&registry, acct, network)?;
        self.set_in(&mut registry, acct, |entry| entry.network = network.clone())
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
        self.set_in(&mut registry, acct, change)
    }

    fn set_in(
        &self,
        registry: &mut Registry,
        acct: AcctId,
        change: impl FnOnce(&mut RegistryEntry),
    ) -> Result<bool, BookError> {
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

/// The lists of VPN exits and who has which (D1390, D1391). Each call blocks:
/// make it from `spawn_blocking`.
impl AccountBook {
    /// Runs `act` on the registry and the exits, both locked. The exits are
    /// read first, if they were not yet.
    fn with_exits<T>(
        &self,
        act: impl FnOnce(&mut Registry, &mut Exits, &mut Drawn) -> Result<T, BookError>,
    ) -> Result<T, BookError> {
        let mut registry = self
            .registry
            .lock()
            .map_err(|_poison| BookError::Poisoned)?;
        self.exits_beside(|exits, drawn| act(&mut registry, exits, drawn))
    }

    /// The same for one who holds the registry's lock.
    fn exits_beside<T>(
        &self,
        act: impl FnOnce(&mut Exits, &mut Drawn) -> Result<T, BookError>,
    ) -> Result<T, BookError> {
        let mut known = self.exits.lock().map_err(|_poison| BookError::Poisoned)?;
        let KnownExits { kept, drawn } = &mut *known;
        let exits = match kept {
            Some(exits) => exits,
            None => kept.insert(Exits::load(&self.data, &self.key).map_err(BookError::Exits)?),
        };
        act(exits, drawn)
    }

    /// Writes `next` and puts it in the place of `exits`.
    fn save_exits(&self, exits: &mut Exits, next: Exits) -> Result<(), BookError> {
        next.save(&self.data, &self.key).map_err(BookError::Exits)?;
        *exits = next;
        Ok(())
    }

    /// Notes that `acct` is about to get the exit `network` is, if it is one,
    /// unless it is another's by now (VX-4), and that it had the one it
    /// leaves. It is written before the registry, so that no exit an account
    /// had is forgotten.
    fn take_exit(
        &self,
        registry: &Registry,
        acct: AcctId,
        network: &NetworkPolicy,
    ) -> Result<(), BookError> {
        let mut accounts = registry.accounts.iter();
        let entry = accounts.find(|entry| entry.acct == acct);
        let leaves = entry.map(|entry| &entry.network);
        let gets = network.exit().is_some();
        if !gets && leaves.is_none_or(|network| network.exit().is_none()) {
            self.release_exit(Seeker::Account(acct));
            return Ok(());
        }
        let noted = self.exits_beside(|exits, drawn| {
            let free = exits.free(registry, drawn, (acct, None), network);
            if gets && free.is_none() {
                return Err(BookError::ExitTaken);
            }
            let mut next = exits.clone();
            let left = leaves.is_some_and(|network| next.note(acct, network));
            if next.note(acct, network) || left {
                self.save_exits(exits, next)?;
            }
            drawn.release(Seeker::Account(acct));
            Ok(())
        });
        // What the lists say keeps nobody at an exit.
        if gets { noted } else { Ok(()) }
    }

    /// Holds the exit `network` is, if it is one, for `acct`, which is about
    /// to log in through it, until the account is added or
    /// [`Self::release_exit`]. `from` is the form it was drawn for, which
    /// may hold it beside the account.
    ///
    /// # Errors
    ///
    /// When another account has it or it is held for another, or when that
    /// is not known.
    pub fn claim_exit(
        &self,
        acct: AcctId,
        from: Option<Seeker>,
        network: &NetworkPolicy,
    ) -> Result<(), BookError> {
        if network.exit().is_none() {
            return Ok(());
        }
        self.with_exits(|registry, exits, drawn| {
            let free = exits.free(registry, drawn, (acct, from), network);
            drawn.hold(Seeker::Account(acct), free.ok_or(BookError::ExitTaken)?);
            Ok(())
        })
    }

    /// Whether `network` is an exit that `acct` may not have, as far as that
    /// is known without a wait: this may be asked from a window. What is not
    /// known now is refused when it is written.
    #[must_use]
    pub fn exit_is_taken(&self, acct: AcctId, network: &NetworkPolicy) -> bool {
        if network.exit().is_none() {
            return false;
        }
        let (Ok(registry), Ok(known)) = (self.registry.try_lock(), self.exits.try_lock()) else {
            return false;
        };
        let KnownExits { kept, drawn } = &*known;
        kept.as_ref().is_some_and(|exits| {
            let free = exits.free(&registry, drawn, (acct, None), network);
            free.is_none()
        })
    }

    /// Takes the name of `acct`, which is being removed, off the exits it
    /// had, the one it has now among them. A file that does not open names
    /// nobody to this installation.
    fn leave_exits(&self, registry: &Registry, acct: AcctId) -> Result<(), BookError> {
        let mut accounts = registry.accounts.iter();
        let entry = accounts.find(|entry| entry.acct == acct);
        let left = self.exits_beside(|exits, drawn| {
            drawn.release(Seeker::Account(acct));
            let mut next = exits.clone();
            if let Some(entry) = entry {
                next.note(acct, &entry.network);
            }
            if next.removed(acct) {
                self.save_exits(exits, next)?;
            }
            Ok(())
        });
        match left {
            Err(BookError::Exits(SealError::Unreadable)) => Ok(()),
            left => left,
        }
    }

    /// What is known of each kept list.
    ///
    /// # Errors
    ///
    /// When they cannot be read.
    pub fn exit_lists(&self) -> Result<Vec<ListFacts>, BookError> {
        self.with_exits(|_registry, exits, _drawn| Ok(exits.facts()))
    }

    /// Keeps `list` in the place of the last one of its source. Lists that do
    /// not open under the state key are given up for it.
    ///
    /// # Errors
    ///
    /// When it cannot be written; the last one stays.
    pub fn keep_exits(&self, list: KeptList) -> Result<(), BookError> {
        self.give_up_unreadable()?;
        self.with_exits(|_registry, exits, _drawn| {
            let mut next = exits.clone();
            next.keep(list);
            self.save_exits(exits, next)
        })
    }

    /// Forgets the list of `source` and which of its exits were used. The
    /// accounts that have one of them keep it.
    ///
    /// # Errors
    ///
    /// When that cannot be written; the list stays.
    pub fn forget_exits(&self, source: ExitSource) -> Result<(), BookError> {
        self.give_up_unreadable()?;
        self.with_exits(|_registry, exits, _drawn| {
            let mut next = exits.clone();
            next.forget(source);
            self.save_exits(exits, next)
        })
    }

    /// Begins anew where the file is there and does not open. One that could
    /// not be read at all is left alone.
    fn give_up_unreadable(&self) -> Result<(), BookError> {
        match self.exit_lists() {
            Err(BookError::Exits(SealError::Unreadable)) => {
                let mut known = self.exits.lock().map_err(|_poison| BookError::Poisoned)?;
                known.kept = Some(Exits::default());
                Ok(())
            }
            read => read.map(drop),
        }
    }

    /// Draws an exit of `source`'s list for `seeker`, by `rules` and `seed`,
    /// and holds it for them until an account has it, another is drawn for
    /// them or [`Self::release_exit`]. None where no exit is left that they
    /// may have.
    ///
    /// # Errors
    ///
    /// When the lists cannot be read: who has which exit is then not known.
    pub fn draw_exit(
        &self,
        source: ExitSource,
        seeker: Seeker,
        rules: &Rules,
        seed: u64,
    ) -> Result<Option<NetworkPolicy>, BookError> {
        self.with_exits(|registry, exits, drawn| {
            let Some(exit) = exits.draw(source, seeker, registry, drawn, rules, seed) else {
                return Ok(None);
            };
            let network = exit.policy(source);
            drawn.hold(seeker, exit.held());
            Ok(Some(network))
        })
    }

    /// Holds no exit for `seeker` any more.
    pub fn release_exit(&self, seeker: Seeker) {
        if let Ok(mut known) = self.exits.lock() {
            known.drawn.release(seeker);
        }
    }

    /// Gives each account of `profile`, which is being activated, another
    /// exit where its setting asks for that (VX-8), one after the other.
    /// Where there is no other, it keeps the one it has. Takes a seed of
    /// `seeds` for each that changes, and no other.
    ///
    /// # Errors
    ///
    /// When the lists cannot be read, or the registry or they cannot be
    /// written: every account then keeps what it has.
    pub fn redraw_exits<E>(
        &self,
        profile: &str,
        settings: &HashMap<AcctId, ExitSettings>,
        mut seeds: impl FnMut() -> Result<u64, E>,
    ) -> Result<Redrawn, BookError> {
        let changes = |entry: &RegistryEntry| {
            let change = settings.get(&entry.acct)?;
            let exit = entry.network.exit();
            let asked = changes_itself(change.change, exit.is_some(), Moment::Activated);
            (asked && entry.profile == profile).then_some((exit?.list, &change.rules))
        };
        let mut of_it = self.registry()?.accounts;
        of_it.retain(|entry| changes(entry).is_some());
        if of_it.is_empty() {
            return Ok(Redrawn::default());
        }
        of_it.sort_by_key(|entry| entry.order);
        self.with_exits(|registry, exits, drawn| {
            let mut redrawn = Redrawn::default();
            let mut next = registry.clone();
            let mut noted = exits.clone();
            for acct in of_it.iter().map(|entry| entry.acct) {
                let Some(entry) = next.accounts.iter().find(|entry| entry.acct == acct) else {
                    continue;
                };
                let Some((source, rules)) = changes(entry) else {
                    continue;
                };
                let seeker = Seeker::Account(acct);
                let exit = seeds()
                    .ok()
                    .and_then(|seed| noted.draw(source, seeker, &next, drawn, rules, seed));
                let Some(network) = exit.map(|exit| exit.policy(source)) else {
                    redrawn.kept += 1;
                    continue;
                };
                if let Some(entry) = next.accounts.iter_mut().find(|entry| entry.acct == acct) {
                    noted.note(acct, &entry.network);
                    noted.note(acct, &network);
                    entry.network = network;
                    redrawn.changed += 1;
                }
            }
            if redrawn.changed > 0 {
                self.save_exits(exits, noted)?;
                next.save(&self.data, &self.key)
                    .map_err(BookError::Registry)?;
                *registry = next;
            }
            Ok(redrawn)
        })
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
