// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The fetches of single keys from the account's own backup (KS-42, D391),
//! as far as the requests that leave go: how many, for whom, and how they
//! end. Expected values come from accounts-and-crypto.md, "Backups and
//! their download", and D391. Every identifier is synthetic.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use kyubi_core::key_pool as policy;
use matrix_sdk::Client;
use matrix_sdk::ruma::{RoomId, room_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;

use super::{FETCHES_AT_A_TIME, Fetches, fetcher, fetcher_by};
use crate::account::BackupDownload;

/// The IDs of three Megolm sessions: any 32 bytes in base64 that are a
/// curve point will do.
const SESSIONS: [&str; 3] = [
    "64H7XKokIx0ASkYDHZKlT5zd/Zccz/cQspPNdvnNULA",
    "11qYAYKxCrfVS/7TyWQHOg7hcvPapiMlrwIaaPcHURo",
    "PUAXw+hDiVqStwqnTRt+vJyYLM8uxJaMwM1V8Sr0Zgw",
];

/// A client of the mock whose account has a backup and holds its key.
async fn with_backup(server: &MatrixMockServer) -> Client {
    let client = server.client_builder().build().await;
    server.mock_add_room_keys_version().ok().mount().await;
    client
        .encryption()
        .backups()
        .create()
        .await
        .expect("the backup is made");
    client
}

/// How many single keys the server was asked for.
async fn asked(server: &MatrixMockServer) -> usize {
    server
        .received_requests()
        .await
        .expect("the mock records requests")
        .iter()
        .filter(|request| request.url.path().contains("/room_keys/keys"))
        .count()
}

/// A page of rows of one session makes one request; once that has ended
/// with nothing, a row not seen before makes the next.
#[tokio::test(flavor = "multi_thread")]
async fn rows_of_one_session_make_one_request_at_a_time() {
    let server = MatrixMockServer::new().await;
    let client = with_backup(&server).await;
    let room = room_id!("!own:hs.test");
    let missing = policy::UtdReason::MissingSession;
    let (mut fetches, ends) = Fetches::new(BackupDownload::OnceAndPerMessage.plan());
    let task = tokio::spawn(fetcher(client, ends));

    for _row in 0..5 {
        fetches.row_seen(room, SESSIONS[0], missing, true);
    }
    // The mock has no answer for the request, a 404 without an error code.
    fetches.ended().await;
    assert_eq!(asked(&server).await, 1, "one request for the page");

    fetches.row_seen(room, SESSIONS[0], missing, false);
    fetches.row_seen(room, SESSIONS[0], missing, true);
    fetches.ended().await;
    assert_eq!(asked(&server).await, 2, "one more, for the new row alone");
    task.abort();
}

/// Under `once` no row fetches, and under neither value does an ID that is
/// no session's reach the server.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_asked_under_once_or_for_an_id_that_names_no_session() {
    let server = MatrixMockServer::new().await;
    let client = with_backup(&server).await;
    let room = room_id!("!own:hs.test");
    let missing = policy::UtdReason::MissingSession;

    let (mut once, ends) = Fetches::new(BackupDownload::Once.plan());
    let once_task = tokio::spawn(fetcher(client.clone(), ends));
    once.row_seen(room, SESSIONS[0], missing, true);

    let (mut fetches, ends) = Fetches::new(BackupDownload::OnceAndPerMessage.plan());
    let task = tokio::spawn(fetcher(client, ends));
    for id in ["..", "%2e%2e", "", "?version=1", "a/b"] {
        fetches.row_seen(room, id, missing, true);
    }
    // A fetch asked for after them all, so they would have gone out first.
    fetches.row_seen(room, SESSIONS[1], missing, true);
    fetches.ended().await;

    assert_eq!(asked(&server).await, 1, "the last row's request alone");
    assert!(
        tokio::time::timeout(Duration::from_millis(500), once.ended())
            .await
            .is_err(),
        "no fetch under `once`"
    );
    once_task.abort();
    task.abort();
}

/// Rows of many sessions share few requests at a time, and one that never
/// answers gives its place up.
#[tokio::test(flavor = "multi_thread")]
async fn few_fetches_run_at_a_time_and_a_silent_one_gives_way() {
    let (mut fetches, ends) = Fetches::new(BackupDownload::OnceAndPerMessage.plan());
    let running = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&running);
    let wait = Duration::from_secs(2);
    let task = tokio::spawn(fetcher_by(ends, wait, move |_of| {
        seen.fetch_add(1, Ordering::SeqCst);
        std::future::pending()
    }));

    // Twice as many rooms as fetches at a time, each with a row.
    for n in 0..FETCHES_AT_A_TIME * 2 {
        let room = RoomId::parse(format!("!own{n}:hs.test")).expect("a synthetic room ID");
        fetches.row_seen(&room, SESSIONS[2], policy::UtdReason::MissingSession, true);
    }
    tokio::time::sleep(wait / 4).await;
    assert_eq!(running.load(Ordering::SeqCst), FETCHES_AT_A_TIME);

    // Each ends as failed after its wait, so the rest get their turn.
    for _fetch in 0..FETCHES_AT_A_TIME * 2 {
        fetches.ended().await;
    }
    assert_eq!(running.load(Ordering::SeqCst), FETCHES_AT_A_TIME * 2);
    task.abort();
}
