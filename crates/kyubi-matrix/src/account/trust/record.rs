// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What Kyubi itself knows of an account's keys (D1414, D1417), as it is
//! kept in the account's key store.

use std::collections::BTreeMap;

use kyubi_core::own_master::{Came, Held, Key};
use matrix_sdk::ruma::OwnedUserId;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::signed::{bytes, key};

/// A public key as it is stored.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct StoredKey([u8; 32]);

impl From<Key> for StoredKey {
    fn from(from: Key) -> Self {
        Self(bytes(from))
    }
}

impl From<StoredKey> for Key {
    fn from(from: StoredKey) -> Self {
        key(from.0)
    }
}

/// How the private master key came, as it is stored.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StoredCame {
    Made,
    Recovered,
    Found,
    Sent,
}

/// The private master key that was noted last.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct StoredHeld {
    gives: StoredKey,
    came: StoredCame,
}

impl From<Held> for StoredHeld {
    fn from(held: Held) -> Self {
        let came = match held.came {
            Came::Made => StoredCame::Made,
            Came::Recovered => StoredCame::Recovered,
            Came::Found => StoredCame::Found,
            Came::Sent => StoredCame::Sent,
        };
        Self {
            gives: held.gives.into(),
            came,
        }
    }
}

impl From<StoredHeld> for Held {
    fn from(held: StoredHeld) -> Self {
        let came = match held.came {
            StoredCame::Made => Came::Made,
            StoredCame::Recovered => Came::Recovered,
            StoredCame::Found => Came::Found,
            StoredCame::Sent => Came::Sent,
        };
        Self {
            gives: held.gives.into(),
            came,
        }
    }
}

/// The record. That there is one, if an empty one, says that Kyubi has
/// looked at the account's keys.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Record {
    /// The account's own master key, written only from
    /// `kyubi_core::own_master::to_keep`.
    pub(super) own: Option<StoredKey>,
    /// The private master key in the store, and how it came.
    pub(super) held: Option<StoredHeld>,
    /// The public key of the backup whose private key the recovery key
    /// opened last.
    pub(super) backup: Option<StoredKey>,
    /// What the homeserver said of a backup that the own master key signed,
    /// signatures and all, so that it isn't asked at every start.
    pub(super) backup_says: Option<Value>,
    /// Who the account verified, and under which master key, until the user
    /// lets that go (D870).
    pub(super) people: BTreeMap<OwnedUserId, StoredKey>,
}
