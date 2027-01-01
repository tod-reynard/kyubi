// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What renaming and deleting a profile ask of the account manager (D243,
//! D244): the profile's accounts put under another name in one write of the
//! registry, and who they are, read from this computer alone.
//!
//! Which steps are taken, and in which order, is the core's
//! (`kyubi_core::profiles::work`), and carrying them out is `kyubi-ui`'s
//! stage's. The profile is not active meanwhile, so nothing here runs beside
//! an account of it.

use std::sync::{Arc, PoisonError};

use tokio::sync::oneshot;

use super::layouts::Op;
use super::manager::{Manager, read_keys, session_user};
use crate::log_events;
use crate::storage::{AccountBook, AcctId, BookError};

/// Whether the registry has been written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Written {
    /// It names the new profiles.
    Yes,
    /// It is as it was.
    No,
    /// Its writing failed and it cannot be read back: either may be.
    Unknown,
}

impl Written {
    const fn name(self) -> &'static str {
        match self {
            Self::Yes => "yes",
            Self::No => "no",
            Self::Unknown => "unknown",
        }
    }
}

/// An account of the registry, as the user knows it.
#[derive(Clone, PartialEq, Eq)]
pub struct Named {
    /// Its `acct-id`.
    pub acct: AcctId,
    /// Its label, "Account 2".
    pub label: String,
    /// Its homeserver.
    pub homeserver: String,
    /// Its user ID; none when its keys could not be read.
    pub user_id: Option<String>,
}

impl std::fmt::Debug for Named {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Named")
            .field("acct", &self.acct)
            .finish_non_exhaustive()
    }
}

impl Manager {
    /// How many accounts the registry names for `profile` now; none when it
    /// cannot be read.
    #[must_use]
    pub fn accounts_in(&self, profile: &str) -> Option<usize> {
        self.members(profile).map(|accounts| accounts.len())
    }

    /// The accounts the registry names for `profile` now, in no order; none
    /// when it cannot be read.
    #[must_use]
    pub fn members(&self, profile: &str) -> Option<Vec<AcctId>> {
        let registry = self.shared.book.registry().ok()?;
        let of = |entry: &crate::storage::registry::RegistryEntry| {
            (entry.profile == profile).then_some(entry.acct)
        };
        Some(registry.accounts.iter().filter_map(of).collect())
    }

    /// Who the accounts of `profile` are, in their order, whether or not it
    /// is active. Their sessions are read from this computer, and nothing is
    /// asked of a server. No answer when the registry cannot be read.
    pub fn named(&self, profile: &str) -> oneshot::Receiver<Vec<Named>> {
        let (tx, rx) = oneshot::channel();
        let shared = self.shared.clone();
        let profile = profile.to_owned();
        self.runtime.spawn(async move {
            let Ok(registry) = shared.book.registry() else {
                return;
            };
            let mut entries = registry.accounts;
            entries.retain(|entry| entry.profile == profile);
            entries.sort_by_key(|entry| entry.order);
            let mut named = Vec::with_capacity(entries.len());
            for entry in entries {
                let keys = read_keys(&shared, entry.acct).await;
                let user_id = keys.map(|(_key, session)| session_user(&session).to_string());
                named.push(Named {
                    acct: entry.acct,
                    label: entry.label,
                    homeserver: entry.homeserver,
                    user_id,
                });
            }
            let _heard = tx.send(named);
        });
        rx
    }

    /// Puts every account of `from`, which is not active, in `to`, in one
    /// write of the registry (D243), and forgets what was kept in memory of
    /// `from` and of its accounts under it.
    pub fn rename_profile(&self, from: &str, to: &str) -> oneshot::Receiver<Written> {
        // A login into the old name, which nothing should start any more, then
        // gets the defaults, which refuse it unless it uses Tor.
        let mut settings = self
            .shared
            .profiles
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        settings.remove(from);
        drop(settings);
        let (from, to) = (from.to_owned(), to.to_owned());
        let name = to.clone();
        self.reassign(
            move |book| book.rename_profile(&from, &to),
            move |_acct| Some(name.clone()),
        )
    }

    /// Puts each account of `moves`, none of which runs, in the profile named
    /// with it, in one write of the registry (D244).
    pub fn move_accounts(&self, moves: Vec<(AcctId, String)>) -> oneshot::Receiver<Written> {
        let to = moves.clone();
        self.reassign(
            move |book| book.set_profiles(&moves),
            move |acct| {
                let to = to.iter().find(|(moved, _)| *moved == acct);
                to.map(|(_, profile)| profile.clone())
            },
        )
    }

    fn reassign(
        &self,
        write: impl FnOnce(&AccountBook) -> Result<Vec<(AcctId, u32)>, BookError> + Send + 'static,
        to: impl Fn(AcctId) -> Option<String> + Send + 'static,
    ) -> oneshot::Receiver<Written> {
        let (tx, rx) = oneshot::channel();
        let shared = self.shared.clone();
        let windows = Arc::clone(&self.windows);
        self.runtime.spawn_blocking(move || {
            let (moved, written) = match write(&shared.book) {
                Ok(moved) => (moved, Written::Yes),
                Err(BookError::Unknown) => (Vec::new(), Written::Unknown),
                Err(_not_written) => (Vec::new(), Written::No),
            };
            let accounts = moved.len();
            for (acct, order) in moved {
                shared.key_pool.forget(acct);
                shared.own_users.forget(acct);
                if let Some(profile) = to(acct) {
                    shared.key_pool.register(acct, &profile, order);
                }
            }
            if written == Written::Yes {
                tracing::info!(
                    name: log_events::PROFILE_ACCOUNTS_MOVED,
                    accounts,
                    written = written.name()
                );
                // A set-aside copy of the windows' layouts names the old
                // profile, and may name the accounts' rooms under it.
                windows.push(Op::ClearRejected);
                windows.drain(&shared.book);
            } else {
                tracing::warn!(
                    name: log_events::PROFILE_ACCOUNTS_MOVED,
                    accounts,
                    written = written.name()
                );
            }
            let _heard = tx.send(written);
        });
        rx
    }
}
