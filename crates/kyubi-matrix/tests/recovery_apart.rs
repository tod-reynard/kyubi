// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests that an account goes on while its recovery is worked on (D1368):
//! its homeserver is slow to say whether it holds a key backup, which is the
//! first thing the setting up of recovery asks. Every identifier is
//! synthetic.

use std::time::Duration;

use kyubi_matrix::account::actor::{Command, Options};
use kyubi_matrix::account::crypto::{OtherUser, reply, secret_key};
use matrix_sdk::ruma::user_id;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use serde_json::json;
use tokio::sync::oneshot;
use tokio::sync::oneshot::error::TryRecvError::Empty;

use crate::actor_timelines::Account;

/// The homeserver says that it holds a backup, after `wait`, which ends the
/// setting up of recovery.
async fn slow_backup(account: &Account, wait: Duration) {
    let answer = ResponseTemplate::new(200)
        .set_delay(wait)
        .set_body_json(json!({
            "algorithm": "m.megolm_backup.v1.curve25519-aes-sha2",
            "auth_data": { "public_key": "made+up", "signatures": {} },
            "count": 1,
            "etag": "1",
            "version": "1",
        }));
    Mock::given(method("GET"))
        .and(path_regex("/room_keys/version$"))
        .respond_with(answer)
        .with_priority(1)
        .mount(account.server.server())
        .await;
}

/// Another command is carried out while recovery is set up, and what must
/// not cross it waits: it is answered afterwards, in its order.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_goes_on_while_its_recovery_is_set_up() {
    let mut account = Account::start_with("recovery-apart", 10, 5, Options::default()).await;
    account.settle().await;
    slow_backup(&account, Duration::from_secs(3)).await;

    let (done, mut set_up) = oneshot::channel();
    account.command(Command::EnableRecovery { done });
    let (done, mut loss) = oneshot::channel();
    account.command(Command::ReadKeyLoss { done });
    let (done, mut used) = reply();
    let key = secret_key("made up".to_owned());
    account.command(Command::Recover { key, done });

    let (done, status) = oneshot::channel();
    let user = OtherUser(user_id!("@bob:hs.test").to_owned());
    account.command(Command::IdentityStatus { user, done });
    let _known = account.answer(status).await;
    assert_eq!(set_up.try_recv().err(), Some(Empty), "it still asks");
    assert_eq!(loss.try_recv().err(), Some(Empty), "it waits for that");
    assert_eq!(used.try_recv().err(), Some(Empty), "it waits for that");

    let ended = account.answer(set_up).await;
    assert!(ended.is_err(), "the homeserver holds a backup already");
    let _facts = account.answer(loss).await;
    assert!(account.answer(used).await.is_err(), "the key is made up");
    account.stop().await;
}

/// A stop does not wait for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_ends_the_work_on_recovery() {
    let mut account = Account::start_with("recovery-stop", 10, 5, Options::default()).await;
    account.settle().await;
    slow_backup(&account, Duration::from_secs(60)).await;
    let (done, set_up) = oneshot::channel();
    account.command(Command::EnableRecovery { done });
    let (done, loss) = oneshot::channel();
    account.command(Command::ReadKeyLoss { done });
    let stopped = tokio::time::timeout(Duration::from_secs(20), account.stop()).await;
    assert!(stopped.is_ok(), "it stops at once");
    assert!(set_up.await.is_err(), "nobody answers any more");
    assert!(loss.await.is_err(), "nobody answers any more");
}
