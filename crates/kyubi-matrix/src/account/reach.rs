// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The question before one of the user's accounts invites another, or
//! starts a direct chat with one ([D821](../../../../docs/architecture.md#decision-records),
//! KV-23 to KV-25,
//! [verification.md §25](../../../../docs/verification.md#25-verification-actions)):
//! both homeservers then see that the two belong together.
//!
//! Every invitation a command sends goes through [`Reaches::permit`] first:
//! the invite dialog's and those of a batch, and the room a direct chat is
//! made in. It asks the core with the accounts of every profile as they are
//! then. Where the core asks, nothing is sent and the command answers with
//! an [`OwnAsked`]; the interface shows the question and sends the command
//! again with it. The answer comes with the one command that names the room
//! and serves no other: a failed invite alone keeps it, for another try of
//! the same person in the same room.
//!
//! An `OwnAsked` holds an interned key and no identifier.

pub use kyubi_core::key_verification::ReachStep;
use kyubi_core::key_verification::{Reach, ReachQuestion, reach};
use matrix_sdk::Client;
use matrix_sdk::ruma::{OwnedUserId, UserId};

use super::own_users::ProfileUsers;
use super::rows::{Keys, UserKey};
use crate::storage::AcctId;

/// What the user is asked before an invitation to another of their accounts
/// goes out, and what they have agreed to once it comes back with a command.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct OwnAsked {
    /// The account that would invite.
    acct: AcctId,
    /// Whom.
    user: UserKey,
    step: ReachStep,
    unread: bool,
}

impl OwnAsked {
    /// Whom the account would invite.
    #[must_use]
    pub const fn user(&self) -> UserKey {
        self.user
    }

    /// Whether the user's accounts could not be read, so that this may be
    /// one of them or not.
    #[must_use]
    pub const fn unread(&self) -> bool {
        self.unread
    }

    /// The question before account `acct` takes `step` with `user`.
    #[must_use]
    pub const fn new(acct: AcctId, user: UserKey, step: ReachStep, unread: bool) -> Self {
        Self {
            acct,
            user,
            step,
            unread,
        }
    }
}

impl std::fmt::Debug for OwnAsked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OwnAsked").finish_non_exhaustive()
    }
}

/// What one account asks the core with.
#[derive(Clone)]
pub struct Reaches {
    acct: AcctId,
    own_users: Option<ProfileUsers>,
    keys: Keys,
}

impl Reaches {
    /// For account `acct`; without a list no user is one of the user's own.
    #[must_use]
    pub const fn new(acct: AcctId, own_users: Option<ProfileUsers>, keys: Keys) -> Self {
        Self {
            acct,
            own_users,
            keys,
        }
    }

    /// Lets the account of `client` invite `user`, or start a direct chat
    /// with them: to be asked right before the request, with what the user
    /// `agreed` to.
    ///
    /// # Errors
    ///
    /// The question the user has to agree to first. Nothing may be sent.
    pub fn permit(
        &self,
        client: &Client,
        user: &UserId,
        step: ReachStep,
        agreed: Option<OwnAsked>,
    ) -> Result<(), OwnAsked> {
        let core = |acct: AcctId| kyubi_core::key_pool::AcctId::new(acct.as_u128());
        let own: Vec<OwnedUserId> = self
            .own_users
            .as_ref()
            .map_or_default(ProfileUsers::read_every);
        let list: Vec<&[u8]> = own.iter().map(|own| own.as_bytes()).collect();
        // A key that names nobody is no agreement.
        let agreed = agreed.and_then(|asked| Some((asked, self.keys.user_id(asked.user)?)));
        let answer = reach(
            core(self.acct),
            client.user_id().map_or(b"", UserId::as_bytes),
            user.as_bytes(),
            Some(&list),
            step,
            agreed.as_ref().map(|(asked, other)| ReachQuestion {
                account: core(asked.acct),
                other: other.as_bytes(),
                step: asked.step,
                unread: asked.unread,
            }),
        );
        let unread = match answer {
            Reach::Goes(permit) => {
                if permit.spend(core(self.acct), step) == Some(user.as_bytes()) {
                    return Ok(());
                }
                // Not reached: the permit is for this account, step and user
                // (KV-25). Nothing goes without one.
                false
            }
            Reach::Asks(question) => question.unread,
        };
        Err(OwnAsked::new(self.acct, self.keys.user(user), step, unread))
    }
}
