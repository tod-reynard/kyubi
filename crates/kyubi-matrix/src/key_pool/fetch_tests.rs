// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The fetches of single keys from the account's own backup (KS-42, D391),
//! as far as the requests that leave go: how many, for whom, and how they
//! end. Expected values come from accounts-and-crypto.md, "Backups and
//! their download", D391 and D773. Every identifier is synthetic.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use kyubi_core::key_pool as policy;
use matrix_sdk::Client;
use matrix_sdk::ruma::{RoomId, owned_event_id, owned_user_id, room_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;

use tokio::sync::oneshot;

use super::{FETCHES_AT_A_TIME, Fetches, KeyLookup, Sighting, fetcher, fetcher_by, seen_again};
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

/// A page of rows of one session makes one request; once that has failed, a
/// row not seen before makes the next.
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

/// The outcomes a scripted backup gives, in order, one a request.
type Script = Arc<std::sync::Mutex<Vec<policy::FetchOutcome>>>;

/// The fetches of an account whose backup answers as `script` says, how
/// many requests it got, and the clock they read, in milliseconds.
fn scripted(
    setting: BackupDownload,
    script: &[policy::FetchOutcome],
) -> (Fetches, Arc<AtomicUsize>, Arc<AtomicU64>) {
    let clock = Arc::new(AtomicU64::new(7));
    let read = Arc::clone(&clock);
    let (fetches, ends) = Fetches::timed(setting.plan(), move || read.load(Ordering::SeqCst));
    let requests = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&requests);
    let script: Script = Arc::new(std::sync::Mutex::new(script.to_vec()));
    tokio::spawn(fetcher_by(ends, Duration::from_secs(60), move |_of| {
        let place = count.fetch_add(1, Ordering::SeqCst);
        let outcome = script.lock().expect("the script")[place];
        std::future::ready(outcome)
    }));
    (fetches, requests, clock)
}

/// An hour in milliseconds.
const HOUR: u64 = 60 * 60 * 1000;

/// D773: once the backup had no key, no row of the session asks for an hour,
/// and then one shown before does, however the request after the hour ends.
#[tokio::test]
async fn a_session_the_backup_had_no_key_for_rests_an_hour() {
    use policy::FetchOutcome::{Failed, KeyReturned, NotInBackup};
    let room = room_id!("!own:hs.test");
    let missing = policy::UtdReason::MissingSession;
    let (mut fetches, requests, clock) = scripted(
        BackupDownload::OnceAndPerMessage,
        &[NotInBackup, Failed, KeyReturned],
    );
    let asked = || requests.load(Ordering::SeqCst);

    fetches.row_seen(room, SESSIONS[0], missing, true);
    fetches.ended().await;
    clock.fetch_add(HOUR - 1, Ordering::SeqCst);
    fetches.row_seen(room, SESSIONS[0], missing, true);
    assert!(!fetches.may_ask_again(room, SESSIONS[0]));
    tokio::task::yield_now().await;
    assert_eq!(asked(), 1, "a new row within the hour asks nothing");

    clock.fetch_add(1, Ordering::SeqCst);
    assert!(fetches.may_ask_again(room, SESSIONS[0]));
    fetches.row_seen(room, SESSIONS[0], missing, false);
    fetches.ended().await;
    assert_eq!(asked(), 2, "a row seen before asks after the hour");
    fetches.row_seen(room, SESSIONS[0], missing, false);
    fetches.ended().await;
    assert_eq!(asked(), 3, "and again after that request failed");
    clock.fetch_add(HOUR * 2, Ordering::SeqCst);
    assert!(!fetches.may_ask_again(room, SESSIONS[0]), "a key came");
}

/// D773: the user's request goes out within the hour and under `once`, waits
/// for one that is out instead of sending a second, and hears the outcome;
/// for a row no key would cure nothing is sent.
#[tokio::test]
async fn the_user_may_ask_at_any_time_and_hears_the_outcome() {
    use policy::FetchOutcome::{KeyReturned, NoBackup, NotInBackup};
    let room = room_id!("!own:hs.test");
    let missing = policy::UtdReason::MissingSession;
    for setting in [BackupDownload::Once, BackupDownload::OnceAndPerMessage] {
        let (mut fetches, requests, _clock) =
            scripted(setting, &[NotInBackup, NoBackup, KeyReturned]);
        for (nth, expected) in [
            KeyLookup::NotInBackup,
            KeyLookup::NoBackup,
            KeyLookup::KeyCame,
        ]
        .into_iter()
        .enumerate()
        {
            let (first, heard) = oneshot::channel();
            let (second, heard_too) = oneshot::channel();
            fetches.asked_by_hand(room, SESSIONS[0], missing, first);
            fetches.asked_by_hand(room, SESSIONS[0], missing, second);
            fetches.ended().await;
            assert_eq!(heard.await, Ok(expected));
            assert_eq!(heard_too.await, Ok(expected));
            assert_eq!(requests.load(Ordering::SeqCst), nth + 1);
        }
        for (session, reason) in [
            (SESSIONS[1], policy::UtdReason::SenderNotTrusted),
            (SESSIONS[1], policy::UtdReason::Other),
            ("..", missing),
        ] {
            let (done, heard) = oneshot::channel();
            fetches.asked_by_hand(room, session, reason, done);
            assert_eq!(heard.await, Ok(KeyLookup::NoKeyHelps));
        }
        assert_eq!(requests.load(Ordering::SeqCst), 3);
    }
}

/// The user's request is the next to go out while a page of rows waits its
/// turn, both for a session of its own and for one whose fetch waits among
/// them; for one that is out nothing changes. No session is fetched twice.
#[tokio::test]
async fn the_user_s_request_is_the_next_to_go_out() {
    let missing = policy::UtdReason::MissingSession;
    let pages = FETCHES_AT_A_TIME * 2;
    let room = |n: usize| RoomId::parse(format!("!own{n}:hs.test")).expect("a synthetic room ID");
    for (by_hand, next) in [
        (pages, pages),
        (pages - 1, pages - 1),
        (0, FETCHES_AT_A_TIME),
    ] {
        let (mut fetches, ends) = Fetches::new(BackupDownload::OnceAndPerMessage.plan());
        let order = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = Arc::clone(&order);
        let places = Arc::new(tokio::sync::Semaphore::new(0));
        let free = Arc::clone(&places);
        let task = tokio::spawn(fetcher_by(ends, Duration::from_secs(60), move |of| {
            seen.lock().expect("the order").push(of.0);
            let free = Arc::clone(&free);
            async move {
                free.acquire().await.expect("a place").forget();
                policy::FetchOutcome::KeyReturned
            }
        }));
        for n in 0..pages {
            fetches.row_seen(&room(n), SESSIONS[0], missing, true);
        }
        while order.lock().expect("the order").len() < FETCHES_AT_A_TIME {
            tokio::task::yield_now().await;
        }
        let (done, heard) = oneshot::channel();
        fetches.asked_by_hand(&room(by_hand), SESSIONS[0], missing, done);
        places.add_permits(pages + 1);
        let fetched = pages.max(by_hand + 1);
        for _fetch in 0..fetched {
            fetches.ended().await;
        }
        assert_eq!(heard.await, Ok(KeyLookup::KeyCame));
        {
            let mut order = order.lock().expect("the order");
            assert_eq!(order[FETCHES_AT_A_TIME], room(next));
            assert_eq!(order.len(), fetched);
            order.sort();
            order.dedup();
            assert_eq!(order.len(), fetched, "each once");
        }
        task.abort();
    }
}

/// What the user's request is told the core of a row: a trust refusal stands
/// whatever the client still holds, a session held with no reason starts at
/// a later message, and a row held decrypted needs nothing.
#[test]
fn a_request_by_hand_reads_why_the_row_is_not_decrypted() {
    use policy::OwnDecryption::{Decrypted, Failed, Unknown};
    use policy::UtdReason::{MissingSession, SenderNotTrusted, UnknownIndex};
    for (shown, held, expected) in [
        (MissingSession, Failed(MissingSession), Some(MissingSession)),
        (MissingSession, Failed(UnknownIndex), Some(UnknownIndex)),
        (
            MissingSession,
            Failed(SenderNotTrusted),
            Some(SenderNotTrusted),
        ),
        (MissingSession, Unknown, Some(UnknownIndex)),
        (MissingSession, Decrypted, None),
        (
            SenderNotTrusted,
            Failed(MissingSession),
            Some(SenderNotTrusted),
        ),
        (SenderNotTrusted, Unknown, Some(SenderNotTrusted)),
    ] {
        assert_eq!(super::reason_by_hand(shown, held), expected);
    }
}

/// A row whose sight was taken has its key asked for again an hour after
/// the backup had none, with the reason the client holds: here, that it has
/// no key for the session.
#[tokio::test(flavor = "multi_thread")]
async fn a_row_seen_before_is_asked_for_after_the_hour() {
    use policy::FetchOutcome::{KeyReturned, NotInBackup};
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let room = room_id!("!own:hs.test");
    server.sync_joined_room(&client, room).await;
    let row = Sighting {
        room: room.to_owned(),
        event: owned_event_id!("$locked:hs.test"),
        session: Some(SESSIONS[0].to_owned()),
        sender: owned_user_id!("@peer:hs.test"),
        raw: None,
    };
    for (setting, after) in [
        (BackupDownload::OnceAndPerMessage, 2),
        (BackupDownload::Once, 0),
    ] {
        let (mut fetches, requests, clock) = scripted(setting, &[NotInBackup, KeyReturned]);
        let missing = policy::UtdReason::MissingSession;
        fetches.row_seen(room, SESSIONS[0], missing, true);
        if after > 0 {
            fetches.ended().await;
        }
        seen_again(&client, &mut fetches, &row).await;
        clock.fetch_add(HOUR, Ordering::SeqCst);
        seen_again(&client, &mut fetches, &row).await;
        if after > 0 {
            fetches.ended().await;
        }
        assert_eq!(requests.load(Ordering::SeqCst), after);
    }
}
