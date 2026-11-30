// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Q37: does a serialized session fit Windows Credential Manager?
//!
//! `session_from_a_password_login_fits_the_credential_blob` measures the
//! bytes kyubi would store for a real password login against the harness
//! tuwunel. It runs in `just e2e`'s real tier.
//!
//! `real_keyring_q37_round_trip` writes that session, and a value one byte
//! over the limit, to the real Windows Credential Manager under a service
//! of its own (`kyubi-test-q37`, never `kyubi`), reads them back and
//! deletes them. It touches the user's keyring, so `just e2e` leaves it
//! out; run it on purpose with
//! `cargo nextest run -p kyubi-e2e --run-ignored only -E 'test(real_keyring_q37)'`
//! and `KYUBI_E2E_FIXTURE` set, as `just e2e --keep` leaves it.

use std::path::PathBuf;

use kyubi_e2e_peer::{Fixture, Peer};
use kyubi_matrix::storage::StoredSession;

/// Windows Credential Manager's limit on a credential blob
/// (`CRED_MAX_CREDENTIAL_BLOB_SIZE`).
const CRED_MAX_CREDENTIAL_BLOB_SIZE: usize = 2560;

fn fixture() -> Fixture {
    let path = std::env::var_os("KYUBI_E2E_FIXTURE")
        .map(PathBuf::from)
        .expect("KYUBI_E2E_FIXTURE should name the fixture file `just e2e` wrote");
    Fixture::load(&path).expect("the fixture file should load")
}

/// The session kyubi would store after a password login, from a fresh
/// login of a seeded user.
async fn password_login_session(fixture: &Fixture) -> StoredSession {
    let user = fixture.user("peer-b").expect("peer-b is seeded");
    let peer = Peer::login(&fixture.homeserver, &user.localpart, &user.password, None)
        .await
        .expect("peer-b should log in");
    let session = peer
        .client()
        .matrix_auth()
        .session()
        .expect("a password login has a Matrix session");
    StoredSession::Matrix(session)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn session_from_a_password_login_fits_the_credential_blob() {
    let fixture = fixture();
    let bytes = password_login_session(&fixture)
        .await
        .to_bytes()
        .expect("the session should serialize");
    eprintln!(
        "Q37: a tuwunel password-login session serializes to {} bytes (limit {CRED_MAX_CREDENTIAL_BLOB_SIZE})",
        bytes.len()
    );
    assert!(bytes.len() <= CRED_MAX_CREDENTIAL_BLOB_SIZE);
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
#[ignore = "writes to the real Windows Credential Manager; run it on purpose (see the module docs)"]
async fn real_keyring_q37_round_trip() {
    use kyubi_matrix::storage::{AcctId, OsKeyring, SecretName, SecretStore, StoreError};

    /// Deletes the test's entries however the test ends.
    struct Cleanup<'a>(&'a OsKeyring, AcctId);
    impl Drop for Cleanup<'_> {
        fn drop(&mut self) {
            let _session = self.0.delete(SecretName::Session(self.1));
            let _key = self.0.delete(SecretName::StoreKey(self.1));
        }
    }

    let fixture = fixture();
    let bytes = password_login_session(&fixture)
        .await
        .to_bytes()
        .expect("the session should serialize");
    let keyring = OsKeyring::open("kyubi-test-q37").expect("Credential Manager should open");
    let acct = AcctId::new_random();
    let _cleanup = Cleanup(&keyring, acct);

    keyring
        .set(SecretName::Session(acct), &bytes)
        .expect("the session should fit");
    let read = keyring
        .get(SecretName::Session(acct))
        .expect("the entry should be readable")
        .expect("the entry should exist");
    assert_eq!(read.as_slice(), bytes.as_slice());
    let attributes = keyring
        .attributes(SecretName::Session(acct))
        .expect("the attributes should be readable");
    assert_eq!(
        attributes.get("persistence").map(String::as_str),
        Some("Local"),
        "entries must not roam (Enterprise persistence)"
    );

    let at_limit = vec![b'x'; CRED_MAX_CREDENTIAL_BLOB_SIZE];
    keyring
        .set(SecretName::StoreKey(acct), &at_limit)
        .expect("a value at the limit should fit");
    let over = vec![b'x'; CRED_MAX_CREDENTIAL_BLOB_SIZE + 1];
    assert!(matches!(
        keyring.set(SecretName::StoreKey(acct), &over),
        Err(StoreError::TooLarge)
    ));

    keyring
        .delete(SecretName::Session(acct))
        .expect("the entry should delete");
    assert!(
        keyring
            .get(SecretName::Session(acct))
            .expect("the store should answer")
            .is_none()
    );
}
