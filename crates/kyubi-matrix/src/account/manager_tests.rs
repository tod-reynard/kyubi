// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the manager alone sees of its accounts. Restores and logins are
//! tested from outside, in `tests/restore.rs` and `tests/adding.rs`.

use matrix_sdk::authentication::matrix::MatrixSession;
use matrix_sdk::ruma::{owned_device_id, user_id};
use matrix_sdk::{SessionMeta, SessionTokens};

use super::*;
use crate::storage::secrets::{FileStore, SecretName};

fn session(user: &UserId) -> StoredSession {
    StoredSession::Matrix(MatrixSession {
        meta: SessionMeta {
            user_id: user.to_owned(),
            device_id: owned_device_id!("DEVICE"),
        },
        tokens: SessionTokens {
            access_token: "synthetic".to_owned(),
            refresh_token: None,
        },
    })
}

/// B1242: an account counts as the user's own though its profile was not
/// opened in this run; and while one of the accounts can't be read, no list
/// says that somebody is none of them.
#[tokio::test]
async fn accounts_of_a_closed_profile_are_the_users_own() {
    let mut raw = [0u8; 8];
    getrandom::fill(&mut raw).expect("randomness");
    let name = format!("kyubi-manager-{:016x}", u64::from_le_bytes(raw));
    let dir = std::env::temp_dir().join(name);
    let store = Arc::new(FileStore::new(&dir.join("secrets")).expect("fixture store"));
    let data = dir.join("data");
    let book = AccountBook::open(store.as_ref(), &data).expect("book");
    let users = [user_id!("@hana:hs.test"), user_id!("@yuki:hs.test")];
    let network = NetworkPolicy::Tor;
    for (user, profile) in users.into_iter().zip(["home", "work"]) {
        let acct = AcctId::new_random();
        StoreKey::create(store.as_ref(), acct).expect("store key");
        let bytes = session(user).to_bytes().expect("session bytes");
        store
            .set(SecretName::Session(acct), &bytes)
            .expect("session");
        book.add(acct, "https://hs.test", network.clone(), profile)
            .expect("entry");
    }
    let manager = Manager::new(
        tokio::runtime::Handle::current(),
        store,
        data,
        dir.join("cache"),
        dir.join("config"),
        Vec::new(),
        Environment::Plain,
        Arc::new(book),
    );
    let accounts = every_account(&manager.shared);
    assert_eq!(
        accounts.read().await,
        Some(users.map(ToOwned::to_owned).to_vec())
    );
    let locked = AcctId::new_random();
    let book = &manager.shared.book;
    book.add(locked, "https://hs.test", network, "locked")
        .expect("entry");
    assert_eq!(accounts.read().await, None);
    drop(manager);
    let _left = std::fs::remove_dir_all(&dir);
}
