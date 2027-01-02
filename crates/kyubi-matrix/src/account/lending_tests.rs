// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An encrypted file that another account of the profile has is not
//! downloaded again where the profile says so, and else it is (D1205). Two
//! clients of one mock homeserver, each with a seat in the pool of accounts;
//! "asked" counts the downloads that reached the homeserver. Every
//! identifier is synthetic.

use std::io::{Cursor, Read as _};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use matrix_sdk::Client;
use matrix_sdk::media::{MediaFormat, MediaRequestParameters, MediaThumbnailSettings};
use matrix_sdk::ruma::events::room::{EncryptedFile, MediaSource};
use matrix_sdk::ruma::{OwnedMxcUri, room_id, uint};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk_base::crypto::AttachmentEncryptor;
use matrix_sdk_base::media::store::IgnoreMediaRetentionPolicy;
use serde_json::{Value, json};
use tokio::task::JoinHandle;

use super::super::downloads::{NotFetched, fetched};
use super::super::media_rules::MediaGate;
use super::super::received::{self, Body};
use super::super::room_settings::{RoomRequest, RoomSettingsLookups};
use super::super::rows::{Keys, RoomKey};
use super::super::{BackupDownload, ReceiveFrom};
use super::SHARE;
use crate::key_pool::{KeyPool, SeatTasks, spawn, take_seat};
use crate::storage::AcctId;

/// What the encrypted file holds.
const FILE: &[u8] = b"what the file holds";

/// The other account: whether anybody answers for it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Other {
    Answers,
    Silent,
}

struct Scene {
    server: MatrixMockServer,
    pool: KeyPool,
    /// The account that asks, and its room.
    client: Client,
    gate: MediaGate,
    room: RoomKey,
    /// `privacy.media.autoload`, as the next lookup answers it.
    autoload: Arc<Mutex<&'static str>>,
    /// The account that may have the file.
    other: Client,
    other_acct: AcctId,
    tasks: Vec<JoinHandle<()>>,
    /// The work of an account that is silent, never done.
    _undone: Vec<SeatTasks>,
    /// The encrypted file, which the homeserver serves.
    file: MediaRequestParameters,
}

impl Drop for Scene {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

impl Scene {
    /// Two running accounts, the other one in `profile` and the asking one in
    /// "p", whose setting is `share`.
    async fn new(share: Option<bool>, profile: &str) -> Self {
        Self::with(share, profile, Other::Answers).await
    }

    async fn with(share: Option<bool>, profile: &str, answers: Other) -> Self {
        let server = MatrixMockServer::new().await;
        let (file, served) = sealed("closed");
        server
            .mock_authed_media_download()
            .expect_any_access_token()
            .ok_bytes(served)
            .mount()
            .await;
        let client = server.client_builder().build().await;
        let other = server.client_builder().build().await;
        let (acct, other_acct) = (AcctId::new_random(), AcctId::new_random());
        let pool = KeyPool::new();
        pool.register(acct, "p", 0);
        pool.register(other_acct, profile, 1);
        let (keys, mut tasks, mut undone) = (Keys::default(), Vec::new(), Vec::new());
        let mut seats = Vec::new();
        for (acct, client) in [(acct, &client), (other_acct, &other)] {
            let from = ReceiveFrom::CrossSignedOrLegacy;
            let taken = take_seat(&pool, acct, from, client, None).await;
            let (seat, work) = taken.expect("a seat");
            if acct == other_acct && answers == Other::Silent {
                undone.push(work);
            } else {
                let once = BackupDownload::Once;
                tasks.extend(spawn(&seat, work, acct, client, once, &keys));
            }
            seats.push(seat);
        }
        let (route, mut asked) = RoomSettingsLookups::channel();
        let autoload = Arc::new(Mutex::new("all"));
        let now = Arc::clone(&autoload);
        tasks.push(tokio::spawn(async move {
            while let Some(lookup) = asked.recv().await.and_then(RoomRequest::into_lookup) {
                let values = lookup.keys.iter().map(|key| match key.as_str() {
                    SHARE => share.map(Value::from),
                    "privacy.media.autoload" => Some(json!(*now.lock().expect("no panic"))),
                    "privacy.media.autoload_other_servers" => Some(json!(true)),
                    _ => None,
                });
                let values = values.collect();
                let _answered = lookup.reply.send(values);
            }
        }));
        let room = keys.room(room_id!("!room:hs.test"));
        let seat = seats.into_iter().next();
        let gate = MediaGate::new(client.clone(), acct, keys, Some(route)).with_seat(seat);
        Self {
            server,
            pool,
            client,
            gate,
            room,
            autoload,
            other,
            other_acct,
            tasks,
            _undone: undone,
            file,
        }
    }

    /// Puts `bytes` in the other account's store as the file it downloaded.
    async fn other_has(&self, bytes: &[u8]) {
        let bytes = Arc::new(bytes.to_vec());
        let body = Body::fetched(self.other_acct, &self.file, bytes);
        received::keep(&self.other, &body).await;
    }

    /// What the asking account gets for `request`, which the user `clicked`
    /// or not.
    async fn gets(
        &self,
        request: &MediaRequestParameters,
        clicked: bool,
    ) -> Result<Vec<u8>, NotFetched> {
        let (client, gate) = (&self.client, &self.gate);
        let wait = Duration::from_secs(20);
        fetched(client, gate, request, self.room, clicked, wait).await
    }

    /// The asking account has the file, and the homeserver was asked for it
    /// `times`.
    async fn has_it_after(&self, times: usize) {
        let file = self.gets(&self.file, false).await;
        assert_eq!(file.expect("the file"), FILE);
        assert_eq!(self.asked().await, times);
    }

    /// How many downloads reached the homeserver.
    async fn asked(&self) -> usize {
        let requests = self.server.server().received_requests().await;
        let requests = requests.expect("they are recorded");
        let download = |path: &str| path.contains("/media/download/");
        requests.iter().filter(|r| download(r.url.path())).count()
    }
}

fn address(id: &str) -> OwnedMxcUri {
    OwnedMxcUri::from(format!("mxc://hs.test/{id}"))
}

/// The request for [`FILE`] as a message in an encrypted room names it, and
/// what the homeserver has of it.
fn sealed(id: &str) -> (MediaRequestParameters, Vec<u8>) {
    let mut reader = Cursor::new(FILE);
    let mut sealing = AttachmentEncryptor::new(&mut reader);
    let mut served = Vec::new();
    sealing.read_to_end(&mut served).expect("it is encrypted");
    let mut file = serde_json::to_value(sealing.finish()).expect("the keys serialise");
    file["url"] = json!(address(id));
    let file: EncryptedFile = serde_json::from_value(file).expect("a file");
    let request = MediaRequestParameters {
        source: MediaSource::Encrypted(Box::new(file)),
        format: MediaFormat::File,
    };
    (request, served)
}

#[tokio::test]
async fn what_another_account_has_is_not_downloaded_again() {
    let scene = Scene::new(Some(true), "p").await;
    // What nobody has comes from the homeserver.
    scene.has_it_after(1).await;
    scene.other_has(FILE).await;
    scene.has_it_after(1).await;
}

/// Off, without an answer, or in two profiles, each account asks its own
/// homeserver.
#[tokio::test]
async fn nothing_is_shared_by_default_or_between_profiles() {
    for (share, profile) in [(Some(false), "p"), (None, "p"), (Some(true), "q")] {
        let scene = Scene::new(share, profile).await;
        scene.other_has(FILE).await;
        scene.has_it_after(1).await;
    }
}

/// An account that stopped lends nothing, and keeps nobody waiting.
#[tokio::test]
async fn an_account_that_stopped_is_passed_over() {
    let scene = Scene::new(Some(true), "p").await;
    scene.other_has(FILE).await;
    scene.pool.stopped(scene.other_acct);
    scene.has_it_after(1).await;
}

/// What the rules of the room hold is not lent either.
#[tokio::test]
async fn what_waits_for_a_click_is_not_lent() {
    let scene = Scene::new(Some(true), "p").await;
    scene.other_has(FILE).await;
    *scene.autoload.lock().expect("no panic") = "never";
    let unasked = scene.gets(&scene.file, false).await;
    assert!(matches!(unasked, Err(NotFetched::Held)));
    let clicked = scene.gets(&scene.file, true).await.ok();
    assert_eq!(clicked.as_deref(), Some(FILE));
    assert_eq!(scene.asked().await, 0);
}

/// An account that doesn't answer is waited for no longer than `WAIT`, and a
/// rule the user changes meanwhile counts.
#[tokio::test]
async fn a_silent_account_is_given_up_and_the_rules_are_read_again() {
    let scene = Scene::with(Some(true), "p", Other::Silent).await;
    scene.has_it_after(1).await;
    let change = async {
        tokio::time::sleep(super::WAIT / 4).await;
        *scene.autoload.lock().expect("no panic") = "never";
    };
    let (got, ()) = tokio::join!(scene.gets(&scene.file, false), change);
    assert!(matches!(got, Err(NotFetched::Held)));
    assert_eq!(scene.asked().await, 1, "the homeserver is not asked again");
}

/// Bytes that have not the hash the event gives are not lent, and stay with
/// the account that has them: another account's event takes nothing away.
#[tokio::test]
async fn bytes_with_another_hash_are_not_lent_and_stay() {
    let scene = Scene::new(Some(true), "p").await;
    scene.other_has(b"something else").await;
    assert_eq!(received::lent(&scene.other, &scene.file).await, None);
    let store = scene.other.media_store().lock().await.expect("a store");
    let place = received::kept_as(&scene.file);
    let there = store.get_media_content(&place).await.expect("it is read");
    assert!(there.is_some());
}

/// The SDK keeps what an account sent encrypted in the clear, under the bare
/// address. An event without encryption that names this address gets none of
/// it, in whatever format it asks.
#[tokio::test]
async fn what_an_account_sent_encrypted_is_lent_to_no_plain_event() {
    let scene = Scene::new(Some(true), "p").await;
    let small = MediaThumbnailSettings::new(uint!(800), uint!(600));
    for format in [MediaFormat::File, MediaFormat::Thumbnail(small)] {
        let plain = MediaRequestParameters {
            source: MediaSource::Plain(address("closed")),
            format,
        };
        let store = scene.other.media_store().lock().await.expect("a store");
        let keep = IgnoreMediaRetentionPolicy::No;
        let kept = store.add_media_content(&plain, FILE.to_vec(), keep).await;
        kept.expect("it is kept");
        drop(store);
        assert_eq!(received::lent(&scene.other, &plain).await, None);
        let got = scene.gets(&plain, true).await;
        assert_ne!(got.ok().as_deref(), Some(FILE));
    }
}
