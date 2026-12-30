// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The user IDs of the user's own accounts: the list an actor gives
//! `kyubi_core::key_verification`'s `request_permit` and `party`, so that no
//! account verifies interactively with another of the user's accounts (KV-13
//! to KV-16), and `reach`, so that none invites another without a question
//! (KV-23 to KV-25;
//! [verification.md §25](../../../../docs/verification.md#25-verification-actions);
//! [accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md#cross-verifying-own-accounts-optional-off)).
//! Both take the accounts of every profile (D821). Who a notification is
//! from goes by the accounts of one profile alone.
//!
//! The manager records an account's user ID as soon as it reads the
//! account's session: at a restore, before the start delay, and after a
//! login. Before the first account of any profile starts it reads the
//! sessions of all the others too, paused ones and those of profiles that
//! are not active. An entry stays while the account is paused or stopped,
//! moves with it to another profile, and goes when a removal finishes. A
//! locked account, whose session cannot be read, has no entry: the list
//! holds the accounts whose user ID kyubi can read, and is given to the
//! core as read. That leaves such an account's user to the rule for anyone
//! else, which is what kyubi did before the list existed; the design's
//! reading that a locked account makes the list unread waits on
//! [Q258](../../../../docs/open-questions.md#for-the-user) (2).
//!
//! Sharing a room's older messages takes no such list: [`OwnUsers::all`]
//! reads the sessions of the accounts that have no entry, of every profile,
//! and where one of them can't be read nobody gets keys (D1100).
//!
//! User IDs are identifiers: nothing here logs them, and `Debug` gives
//! counts only.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;

use matrix_sdk::ruma::{OwnedUserId, UserId};

use crate::storage::AcctId;

/// One account's entry.
struct Entry {
    acct: AcctId,
    profile: String,
    user: OwnedUserId,
}

/// The user IDs of every account whose session kyubi read in this run, with
/// each account's profile. Cheap to clone; all clones are one list.
#[derive(Clone, Default)]
pub struct OwnUsers {
    inner: Arc<Mutex<Vec<Entry>>>,
    /// The accounts whose session could not be read for [`Self::all`], and
    /// when that was.
    unread: Arc<tokio::sync::Mutex<HashMap<AcctId, Instant>>>,
}

/// How long [`OwnUsers::all`] doesn't try again to read a session that could
/// not be read. An account that is unlocked is recorded at once.
const UNREAD_FOR: Duration = Duration::from_secs(60);

impl std::fmt::Debug for OwnUsers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OwnUsers")
            .field("accounts", &self.lock().len())
            .finish()
    }
}

impl OwnUsers {
    /// An empty list.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Entry>> {
        // The list is plain data; a panic elsewhere leaves no half-made
        // entry.
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Records `acct`'s user ID, read from its session, and its profile.
    /// Recording it again replaces both.
    pub fn record(&self, acct: AcctId, profile: &str, user: &UserId) {
        let mut entries = self.lock();
        if let Some(entry) = entries.iter_mut().find(|e| e.acct == acct) {
            profile.clone_into(&mut entry.profile);
            user.clone_into(&mut entry.user);
        } else {
            entries.push(Entry {
                acct,
                profile: profile.to_owned(),
                user: user.to_owned(),
            });
        }
    }

    /// Whether the list holds `acct`.
    #[must_use]
    pub fn has(&self, acct: AcctId) -> bool {
        self.lock().iter().any(|e| e.acct == acct)
    }

    /// Notes that `acct`, if the list holds it, is `profile`'s now.
    pub fn moved(&self, acct: AcctId, profile: &str) {
        if let Some(entry) = self.lock().iter_mut().find(|e| e.acct == acct) {
            profile.clone_into(&mut entry.profile);
        }
    }

    /// Forgets `acct`, whose removal finished.
    pub fn forget(&self, acct: AcctId) {
        self.lock().retain(|e| e.acct != acct);
    }

    /// The user IDs of all of `accounts`, each with its profile, whether or
    /// not its profile was opened in this run: `read` gets the ID of one that
    /// is not recorded yet out of its session. `None` if one can't be read,
    /// since the list then says of nobody that they are not on it (Q258).
    pub async fn all<F>(
        &self,
        accounts: &[(AcctId, String)],
        read: impl Fn(AcctId) -> F,
    ) -> Option<Vec<OwnedUserId>>
    where
        F: Future<Output = Option<OwnedUserId>>,
    {
        let recorded = |acct: AcctId| self.lock().iter().any(|e| e.acct == acct);
        if !accounts.iter().all(|(acct, _)| recorded(*acct)) {
            // One reader at a time: a session is opened once.
            let mut unread = self.unread.lock().await;
            for (acct, profile) in accounts {
                if recorded(*acct) {
                    continue;
                }
                let lately = unread.get(acct).map(Instant::elapsed);
                if lately.is_some_and(|since| since < UNREAD_FOR) {
                    return None;
                }
                let Some(user) = read(*acct).await else {
                    unread.insert(*acct, Instant::now());
                    return None;
                };
                unread.remove(acct);
                self.record(*acct, profile, &user);
            }
        }
        // With one that is being removed, which `accounts` has no more.
        Some(self.lock().iter().map(|e| e.user.clone()).collect())
    }

    /// Whether `user` is the user ID of a recorded account, in any profile.
    #[must_use]
    pub fn holds(&self, user: &str) -> bool {
        self.lock().iter().any(|e| e.user == user)
    }

    /// The handle an actor of `profile` reads the list through.
    #[must_use]
    pub fn profile(&self, profile: &str) -> ProfileUsers {
        ProfileUsers {
            users: self.clone(),
            profile: profile.to_owned(),
        }
    }
}

type ReadsAll = dyn Fn() -> BoxFuture<'static, Option<Vec<OwnedUserId>>> + Send + Sync;

/// Reads the user IDs of every account kyubi holds, of every profile, for
/// what may go to none of them (D46, D821). `None` where one of them can't be
/// read. It stays on this computer.
#[derive(Clone)]
pub struct EveryAccount(Arc<ReadsAll>);

impl std::fmt::Debug for EveryAccount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EveryAccount").finish_non_exhaustive()
    }
}

impl EveryAccount {
    /// Reads them by `read`.
    pub fn new<F>(read: impl Fn() -> F + Send + Sync + 'static) -> Self
    where
        F: Future<Output = Option<Vec<OwnedUserId>>> + Send + 'static,
    {
        Self(Arc::new(move || Box::pin(read())))
    }

    /// The user IDs as they are now.
    pub async fn read(&self) -> Option<Vec<OwnedUserId>> {
        (self.0)().await
    }
}

/// The user IDs of one profile's accounts, as an actor of that profile
/// reads them.
#[derive(Clone)]
pub struct ProfileUsers {
    users: OwnUsers,
    profile: String,
}

impl std::fmt::Debug for ProfileUsers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProfileUsers").finish_non_exhaustive()
    }
}

impl ProfileUsers {
    /// The user IDs of the profile's accounts recorded now, the reading
    /// account's own among them, in no particular order.
    #[must_use]
    pub fn read(&self) -> Vec<OwnedUserId> {
        self.users
            .lock()
            .iter()
            .filter(|e| e.profile == self.profile)
            .map(|e| e.user.clone())
            .collect()
    }

    /// The user IDs of the accounts of every profile recorded now, in no
    /// particular order.
    #[must_use]
    pub fn read_every(&self) -> Vec<OwnedUserId> {
        self.users.lock().iter().map(|e| e.user.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use matrix_sdk::ruma::user_id;

    use super::*;

    /// Accounts of other profiles are read where they are not recorded, once;
    /// while one can't be read there is no list, and it is not tried again at
    /// every question. Recorded meanwhile, it counts at once.
    #[tokio::test]
    async fn all_reads_who_is_not_recorded() {
        let users = OwnUsers::new();
        let [hana, yuki, mio] = [
            user_id!("@hana:hs.test"),
            user_id!("@yuki:hs.test"),
            user_id!("@mio:hs.test"),
        ];
        let [first, second, third] = [(); 3].map(|()| AcctId::new_random());
        users.record(first, "home", hana);
        let accounts = [
            (first, "home".to_owned()),
            (second, "work".to_owned()),
            (third, "work".to_owned()),
        ];
        let reads = AtomicUsize::new(0);
        let read = |acct| {
            reads.fetch_add(1, Ordering::Relaxed);
            std::future::ready((acct == second).then(|| yuki.to_owned()))
        };
        for _ in 0..3 {
            assert_eq!(users.all(&accounts, read).await, None);
        }
        assert_eq!(reads.load(Ordering::Relaxed), 2);
        users.record(third, "work", mio);
        let all = users.all(&accounts, read).await.expect("all are known");
        assert_eq!(all, [hana, yuki, mio]);
        assert_eq!(reads.load(Ordering::Relaxed), 2);
        assert_eq!(users.profile("home").read(), [hana]);
    }
}
