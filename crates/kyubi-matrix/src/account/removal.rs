// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Removing an account
//! ([accounts-and-crypto.md](../../../docs/accounts-and-crypto.md#removing-an-account)):
//! the effect of each step of a removal run. Whether a removal begins,
//! which step comes next and what a failed step does are the core's
//! (`kyubi_core::storage::Removals`, ST-13 to ST-17); the one `Removals` of
//! the process is the [`Manager`](super::manager::Manager)'s.
//!
//! Every effect here takes the step's [`RemovalTicket`], refuses a ticket
//! for another step, and acts on the ticket's account and no other: the
//! account is read from the ticket ([`ticket_acct`]), never passed beside
//! it. An effect that reaches an actor refuses a handle of another account.
//! Every effect can be carried out again after it failed or after it
//! succeeded: what is already gone counts as deleted.
//!
//! The steps and where they run:
//!
//! - `SignOut`: [`sign_out`], through the account's actor (`Client::logout`);
//! - `ClosePanels`: `kyubi-ui`, which runs the workspace edit
//!   `close_account` (LT-32);
//! - `StopActor`: [`stop_actor`], which answers once the actor's last task
//!   has ended and the key pool was told (KS-40);
//! - `DeleteSecrets`, `DeleteData`, `DeleteCache`, `DeleteSettings` and
//!   `DeleteEntry`: [`RemovalPlaces`], on a blocking thread, since keyring
//!   calls and directory deletions block.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use kyubi_core::add_account::Undo;
use kyubi_core::key_backup::brings_back;
use kyubi_core::storage::{RemovalStep, RemovalTicket};
use matrix_sdk::encryption::recovery::RecoveryState;
use tokio::sync::oneshot;

use super::actor::{AccountHandle, Command};
use crate::storage::{
    AccountBook, AcctId, BookError, SecretName, SecretStore, SessionError, StoreError,
};

/// What the key-loss check of "Remove account" read from the account's
/// client when the user confirmed (ST-16): each `None` when the read
/// failed, which the core counts as the worse case.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyLossFacts {
    /// `Recovery::is_last_device()`.
    pub last_device: Option<bool>,
    /// Whether recovery is set up and brings the messages back
    /// ([`recovery_keeps_messages`]).
    pub recovery_set_up: Option<bool>,
    /// Whether recovery is set up and would bring the messages back, were it
    /// not for room keys that are not in the backup, or may not be: of a room
    /// that was left out of it (D1421), or not sent yet.
    pub only_here: bool,
}

/// Whether what the SDK reports about recovery means that the account's old
/// messages can be read again after this device is gone. `Enabled` alone
/// does not: the SDK reports it as well when the account switched key
/// backup off (`Recovery::all_known_secrets_available`, matrix-sdk 0.20.1),
/// and then the recovery key brings back the identity and no message keys
/// (bug B264). So this device must also be backing its keys up, and hold none
/// that is not in the backup, which `some_here` says (BK-8).
#[must_use]
pub fn recovery_keeps_messages(
    recovery: RecoveryState,
    backing_up: bool,
    some_here: Option<bool>,
) -> Option<bool> {
    let recovery = match recovery {
        RecoveryState::Enabled => Some(true),
        RecoveryState::Disabled | RecoveryState::Incomplete => Some(false),
        RecoveryState::Unknown => None,
    };
    brings_back(recovery, Some(backing_up), some_here)
}

/// The channel a [`Command::ReadKeyLoss`] is answered on, for callers that
/// do not depend on tokio.
#[must_use]
pub fn key_loss_reply() -> (
    oneshot::Sender<KeyLossFacts>,
    oneshot::Receiver<KeyLossFacts>,
) {
    oneshot::channel()
}

/// A step could not be carried out. Messages name the step or the place,
/// never the account.
#[derive(Debug, thiserror::Error)]
pub enum StepError {
    /// The ticket is for another step than this effect carries out.
    #[error("the ticket is for another step")]
    WrongStep,
    /// The handle is another account's than the ticket's.
    #[error("the ticket is for another account")]
    WrongAccount,
    /// The actor has stopped, so it cannot sign the device out.
    #[error("the account is not connected")]
    ActorGone,
    /// The session could not be deleted from the secret store or its file.
    #[error("the account's session could not be deleted")]
    Session(#[source] SessionError),
    /// The store key could not be deleted from the secret store.
    #[error("the account's store key could not be deleted")]
    StoreKey(#[source] StoreError),
    /// A directory could not be deleted.
    #[error("the account's {0} directory could not be deleted")]
    Directory(&'static str, #[source] std::io::Error),
    /// The registry entry could not be deleted.
    #[error("the account's registry entry could not be deleted")]
    Entry(#[source] BookError),
}

/// The account a ticket is for, as the storage layer names it.
#[must_use]
pub fn ticket_acct(ticket: &RemovalTicket) -> AcctId {
    AcctId::from_u128(ticket.acct().raw())
}

/// The step's written-out name, for logs and snapshots.
#[must_use]
pub fn step_name(step: RemovalStep) -> &'static str {
    match step {
        RemovalStep::SignOut => "sign_out",
        RemovalStep::ClosePanels => "close_panels",
        RemovalStep::StopActor => "stop_actor",
        RemovalStep::DeleteSecrets => "delete_secrets",
        RemovalStep::DeleteData => "delete_data",
        RemovalStep::DeleteCache => "delete_cache",
        RemovalStep::DeleteSettings => "delete_settings",
        RemovalStep::DeleteEntry => "delete_entry",
    }
}

/// Refuses a ticket for another step than `step`.
fn expect_step(ticket: &RemovalTicket, step: RemovalStep) -> Result<(), StepError> {
    if ticket.step() == step {
        Ok(())
    } else {
        Err(StepError::WrongStep)
    }
}

/// Refuses a ticket for another step than `step`, or a handle of another
/// account than the ticket's.
fn expect_handle(
    ticket: &RemovalTicket,
    step: RemovalStep,
    handle: &dyn AccountHandle,
) -> Result<(), StepError> {
    expect_step(ticket, step)?;
    if handle.acct() == ticket_acct(ticket) {
        Ok(())
    } else {
        Err(StepError::WrongAccount)
    }
}

/// `SignOut`: asks the ticket's account's actor to sign the device out
/// (`Client::logout`, the account's authentication API). The answer is
/// `true` once the server accepted it; an actor that stops before it
/// answers counts as a sign-out that failed.
///
/// # Errors
///
/// A ticket for another step, a handle of another account, or an actor
/// that has stopped. Nothing was sent.
pub fn sign_out(
    ticket: &RemovalTicket,
    handle: &dyn AccountHandle,
) -> Result<oneshot::Receiver<bool>, StepError> {
    expect_handle(ticket, RemovalStep::SignOut, handle)?;
    let (done, answer) = oneshot::channel();
    handle
        .command(Command::SignOut { done })
        .map_err(|_gone| StepError::ActorGone)?;
    Ok(answer)
}

/// `StopActor`: asks the ticket's account's actor to stop, and answers once
/// its command loop and every task it ran have ended and the key pool was
/// told, so the rows the account decrypted for others revert and nothing
/// it ran writes the account's session or stores after this. An actor that
/// had already stopped is stopped: the receiver then answers at once with
/// its sender dropped, which means the same as an answer.
///
/// # Errors
///
/// A ticket for another step or a handle of another account.
pub fn stop_actor(
    ticket: &RemovalTicket,
    handle: &dyn AccountHandle,
) -> Result<oneshot::Receiver<()>, StepError> {
    expect_handle(ticket, RemovalStep::StopActor, handle)?;
    let (done, answer) = oneshot::channel();
    // A command the stopped actor cannot take is dropped with its sender,
    // which answers the receiver at once.
    let _sent = handle.command(Command::Stop { done });
    Ok(answer)
}

/// Where a removal's storage steps delete: the secret store the account's
/// entries are in, `<data>`, `<cache>`, `<config>` and the account book.
#[derive(Clone)]
pub struct RemovalPlaces {
    /// The secret store.
    pub store: Arc<dyn SecretStore>,
    /// `<data>`.
    pub data: PathBuf,
    /// `<cache>`.
    pub cache: PathBuf,
    /// `<config>`.
    pub config: PathBuf,
    /// The registry.
    pub book: Arc<AccountBook>,
}

impl std::fmt::Debug for RemovalPlaces {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemovalPlaces").finish_non_exhaustive()
    }
}

/// How many times a directory deletion is tried, and the pause between two
/// tries: about five seconds in all.
const DELETE_TRIES: u32 = 25;
const DELETE_PAUSE: std::time::Duration = std::time::Duration::from_millis(200);

/// Deletes `<root>/accounts/<acct-id>/` and everything under it; a
/// directory that is not there is deleted already. A failed deletion is
/// tried again for a few seconds: the stopped account's SQLite connections
/// close on a background thread (deadpool-sync 0.2.0), and Windows refuses
/// to delete a file that is still open. Blocking.
fn delete_account_dir(root: &Path, acct: AcctId, place: &'static str) -> Result<(), StepError> {
    let dir = root.join("accounts").join(acct.to_string());
    let mut tries = 1;
    loop {
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) if tries < DELETE_TRIES => {
                tries += 1;
                #[expect(
                    clippy::disallowed_methods,
                    reason = "a removal's deletions run on a blocking thread, never on an executor"
                )]
                std::thread::sleep(DELETE_PAUSE);
            }
            Err(e) => return Err(StepError::Directory(place, e)),
        }
    }
}

impl RemovalPlaces {
    /// `DeleteSecrets`: deletes the account's session (its keyring entry
    /// and `session.enc`), then its store key. With them gone nothing of
    /// the account can be started or opened, whatever a later step does.
    /// Blocking.
    ///
    /// # Errors
    ///
    /// A ticket for another step, or a store or file that cannot be
    /// written.
    pub fn delete_secrets(&self, ticket: &RemovalTicket) -> Result<(), StepError> {
        expect_step(ticket, RemovalStep::DeleteSecrets)?;
        self.secrets_of(ticket_acct(ticket))
    }

    /// Deletes `acct`'s session, then its store key.
    fn secrets_of(&self, acct: AcctId) -> Result<(), StepError> {
        crate::storage::session::delete(self.store.as_ref(), &self.data, acct)
            .map_err(StepError::Session)?;
        self.store
            .delete(SecretName::StoreKey(acct))
            .map_err(StepError::StoreKey)
    }

    /// Undoes what an add that stopped or failed made of `acct` here, as the
    /// core says (`kyubi_core::add_account::undo`, AA-2): the registry
    /// entry, and once it is gone the secrets and directories. It takes no
    /// ticket: the account was never there for the user to remove, and no
    /// actor of it runs. Blocking.
    ///
    /// # Errors
    ///
    /// The first step that failed; the ones after it are not tried, since an
    /// entry without its stores would be a broken account.
    pub(super) fn undo_add(&self, acct: AcctId, steps: Undo) -> Result<(), StepError> {
        if steps.remove_entry {
            self.book.remove(acct).map_err(StepError::Entry)?;
        }
        if steps.delete_stores {
            self.secrets_of(acct)?;
            delete_account_dir(&self.data, acct, "data")?;
            delete_account_dir(&self.cache, acct, "cache")?;
        }
        Ok(())
    }

    /// `DeleteData`: deletes `<data>/accounts/<acct-id>/`, the stores,
    /// kyubi's own caches and anything left of `session.enc`. Blocking.
    ///
    /// # Errors
    ///
    /// A ticket for another step, or a directory that cannot be deleted.
    pub fn delete_data(&self, ticket: &RemovalTicket) -> Result<(), StepError> {
        expect_step(ticket, RemovalStep::DeleteData)?;
        delete_account_dir(&self.data, ticket_acct(ticket), "data")
    }

    /// `DeleteCache`: deletes `<cache>/accounts/<acct-id>/`. Blocking.
    ///
    /// # Errors
    ///
    /// A ticket for another step, or a directory that cannot be deleted.
    pub fn delete_cache(&self, ticket: &RemovalTicket) -> Result<(), StepError> {
        expect_step(ticket, RemovalStep::DeleteCache)?;
        delete_account_dir(&self.cache, ticket_acct(ticket), "cache")
    }

    /// `DeleteSettings`: deletes `<config>/accounts/<acct-id>/`, the
    /// account's settings. Blocking.
    ///
    /// # Errors
    ///
    /// A ticket for another step, or a directory that cannot be deleted.
    pub fn delete_settings(&self, ticket: &RemovalTicket) -> Result<(), StepError> {
        expect_step(ticket, RemovalStep::DeleteSettings)?;
        delete_account_dir(&self.config, ticket_acct(ticket), "settings")
    }

    /// `DeleteEntry`: deletes the account's registry entry and writes the
    /// registry; the other entries' `order` stays as it is. Blocking.
    ///
    /// # Errors
    ///
    /// A ticket for another step, or a registry that cannot be written.
    pub fn delete_entry(&self, ticket: &RemovalTicket) -> Result<(), StepError> {
        expect_step(ticket, RemovalStep::DeleteEntry)?;
        self.book
            .remove(ticket_acct(ticket))
            .map_err(StepError::Entry)
    }

    /// Carries out a storage step by the ticket's step: one of the five
    /// above. Blocking.
    ///
    /// # Errors
    ///
    /// [`StepError::WrongStep`] for `SignOut`, `ClosePanels` and
    /// `StopActor`, which are not carried out here; otherwise the step's
    /// own error.
    pub fn carry_out(&self, ticket: &RemovalTicket) -> Result<(), StepError> {
        match ticket.step() {
            RemovalStep::DeleteSecrets => self.delete_secrets(ticket),
            RemovalStep::DeleteData => self.delete_data(ticket),
            RemovalStep::DeleteCache => self.delete_cache(ticket),
            RemovalStep::DeleteSettings => self.delete_settings(ticket),
            RemovalStep::DeleteEntry => self.delete_entry(ticket),
            RemovalStep::SignOut | RemovalStep::ClosePanels | RemovalStep::StopActor => {
                Err(StepError::WrongStep)
            }
        }
    }
}
