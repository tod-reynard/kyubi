// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The settings store's vault over the account book: each account's own
//! settings, sealed under the state key
//! ([D620](../../../docs/architecture.md#decision-records)).

use std::io::{Error, ErrorKind};
use std::sync::Arc;

use kyubi_matrix::storage::account_settings::Locked;
use kyubi_matrix::storage::rooms::RoomsRead;
use kyubi_matrix::storage::{AccountBook, AcctId, SealError};
use kyubi_settings::accounts::{AccountVault, Held, SealedText, VaultLock};
use zeroize::Zeroizing;

/// The vault of the accounts in a book.
pub(crate) struct BookVault(pub(crate) Arc<AccountBook>);

/// A name that is not an `acct-id` never becomes a path.
fn acct(account: &str) -> std::io::Result<AcctId> {
    AcctId::parse(account).map_err(|_name| Error::from(ErrorKind::InvalidInput))
}

impl AccountVault for BookVault {
    fn lock(&self, account: &str) -> std::io::Result<VaultLock> {
        Ok(Box::new(
            self.0.lock_settings(acct(account)?, Locked::Account)?,
        ))
    }

    fn read(&self, account: &str) -> Held {
        let Ok(acct) = acct(account) else {
            return Held::Unread;
        };
        match self.0.read_settings(acct) {
            RoomsRead::Missing => Held::Missing,
            RoomsRead::Text(document) => {
                SealedText::from_document(&document).map_or(Held::Unread, Held::Text)
            }
            RoomsRead::Unread => Held::Unread,
        }
    }

    fn write(&self, account: &str, text: &SealedText) -> std::io::Result<()> {
        let document = Zeroizing::new(text.document());
        self.0
            .write_settings(acct(account)?, &document)
            .map_err(|e| match e {
                SealError::Io(_, e) => e,
                other => Error::other(other),
            })
    }

    fn discard(&self, account: &str) -> std::io::Result<()> {
        self.0.discard_settings(acct(account)?)
    }
}
