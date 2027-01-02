// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of looking at messages' files for what they give away
//! (`kyubi_matrix::account::file_facts`, D580 to D582) against matrix-sdk's
//! `MatrixMockServer`: nobody else's file is downloaded for it, no value of
//! theirs crosses to the UI, and the account's own pictures are downloaded
//! once, one at a time, after their wait and under the rules of then. Every
//! identifier, name and place is synthetic.

use std::io::{Cursor, Read as _};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kyubi_core::exposure::{CheckOwn, OWN_FETCH_BYTES, TraceKind};
use kyubi_matrix::account::actor::{AccountEvent, Busy};
use kyubi_matrix::account::avatars::AuthenticatedMedia;
use kyubi_matrix::account::downloads::{Downloads, FileKey, SentFile};
use kyubi_matrix::account::file_facts::{
    FileAnswer, FileFacts, FileLooks, FileWant, OlderPhotos, OlderPhotosAsk,
};
use kyubi_matrix::account::pictures::Pictures;
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::account::rows::Keys;
use kyubi_matrix::account::same_file::Said;
use kyubi_matrix::storage::AcctId;
use matrix_sdk::Client;
use matrix_sdk::media::{MediaFormat, MediaRequestParameters};
use matrix_sdk::ruma::api::MatrixVersion;
use matrix_sdk::ruma::events::room::{ImageInfo, MediaSource};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedMxcUri, RoomId, event_id, room_id, uint};
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate, matchers};
use matrix_sdk_base::crypto::AttachmentEncryptor;
use matrix_sdk_base::media::store::IgnoreMediaRetentionPolicy;
use matrix_sdk_test::JoinedRoomBuilder;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

use crate::mock_server::Server;

/// A photo with a made-up place, person, serial number, time and camera
/// (`scripts/media-corpus.sh` of `kyubi-media`).
const PHOTO: &[u8] = include_bytes!("../../kyubi-media/tests/corpus/photo-camera.jpg");
/// Text the photo holds.
const SECRETS: [&str; 3] = ["Corpus Person", "SERIAL-CORPUS", "12.34"];

fn joined() -> &'static RoomId {
    room_id!("!joined:example.org")
}

/// The settings the lookups answer.
#[derive(Clone)]
struct Settings {
    check_own: Value,
    mark: Value,
    autoload: Value,
}

/// A second room of the account, once it was joined.
fn other() -> &'static RoomId {
    room_id!("!other:example.org")
}

/// A room's ID without its marks, for the event IDs of a test.
fn local(room: &RoomId) -> &str {
    let room = room.as_str().trim_start_matches('!');
    room.split(':').next().expect("it has a first part")
}

struct Account {
    /// Whether the account may delete others' messages.
    moderator: bool,
    server: Server,
    client: Client,
    keys: Keys,
    looks: FileLooks,
    downloads: Downloads,
    events: mpsc::UnboundedReceiver<AccountEvent>,
    settings: Arc<Mutex<Settings>>,
}

impl Account {
    /// An account in one room, which may delete others' messages there or
    /// not, and whose own pictures wait `wait_ms`.
    async fn new(check_own: &str, mark: bool, moderator: bool, wait_ms: fn(u64) -> u64) -> Self {
        let settings = Arc::new(Mutex::new(Settings {
            check_own: json!(check_own),
            mark: json!(mark),
            autoload: json!("joined"),
        }));
        let server = Server::new().await;
        let client = server
            .client_builder()
            .server_versions(vec![MatrixVersion::V1_11])
            .build()
            .await;
        client
            .set_media_fetcher(Arc::new(AuthenticatedMedia::default()))
            .await;
        let room = with_levels(joined(), &client, moderator);
        sync(&server, &client, room).await;
        let (route, mut asked) = RoomSettingsLookups::channel();
        let served = Arc::clone(&settings);
        tokio::spawn(async move {
            while let Some(request) = asked.recv().await {
                let Some(lookup) = request.into_lookup() else {
                    continue;
                };
                let now = served.lock().expect("no test panicked with it").clone();
                let answer: Vec<Option<Value>> = lookup
                    .keys
                    .iter()
                    .map(|key| match key.as_str() {
                        "privacy.media.check_own" => Some(now.check_own.clone()),
                        "privacy.media.mark_exposed" => Some(now.mark.clone()),
                        "privacy.media.autoload" => Some(now.autoload.clone()),
                        "privacy.media.autoload_other_servers" => Some(json!(true)),
                        _ => None,
                    })
                    .collect();
                let _answered = lookup.reply.send(answer);
            }
        });
        let keys = Keys::default();
        let (sender, events) = mpsc::unbounded_channel();
        let acct = AcctId::new_random();
        let busy = Busy::default();
        let downloads = Downloads::new(
            client.clone(),
            acct,
            keys.clone(),
            busy.clone(),
            Some(route.clone()),
            Pictures::new(kyubi_decoder::Decoder::in_process()),
        );
        let looks = FileLooks::new(
            client.clone(),
            acct,
            keys.clone(),
            sender,
            busy,
            Some(route),
            &downloads,
        )
        .waiting(wait_ms);
        Self {
            moderator,
            server,
            client,
            keys,
            looks,
            downloads,
            events,
            settings,
        }
    }

    fn set(&self, change: impl FnOnce(&mut Settings)) {
        change(&mut self.settings.lock().expect("no test panicked with it"));
    }

    async fn serves(&self, id: &str, answer: ResponseTemplate) {
        Mock::given(matchers::path(format!(
            "/_matrix/client/v1/media/download/example.org/{id}"
        )))
        .respond_with(answer)
        .mount(self.server.server())
        .await;
    }

    /// Puts `bytes` in the account's own media cache as the file `id`.
    async fn has(&self, id: &str, bytes: &[u8]) {
        self.stores(plain(id), bytes).await;
    }

    /// The same, as the file of `source`.
    async fn stores(&self, source: MediaSource, bytes: &[u8]) {
        let request = MediaRequestParameters {
            source,
            format: MediaFormat::File,
        };
        let store = self.client.media_store().lock().await;
        store
            .expect("the store opens")
            .add_media_content(&request, bytes.to_vec(), IgnoreMediaRetentionPolicy::Yes)
            .await
            .expect("it is kept");
    }

    fn look(&mut self, file: FileKey, asked: bool) {
        let room = self.keys.room(joined());
        self.looks.look(vec![FileWant { file, room, asked }]);
    }

    /// The next answer. A count of the older photos may still come before
    /// it, also after a stop.
    #[expect(clippy::panic, reason = "a test helper that fails the test")]
    async fn answer(&mut self) -> FileAnswer {
        loop {
            let event = tokio::time::timeout(Duration::from_secs(20), self.events.recv())
                .await
                .expect("an answer comes in time")
                .expect("the looks go on");
            match event {
                AccountEvent::FileFacts { answer, .. } => return answer,
                AccountEvent::OlderPhotos(_) => {}
                other => panic!("not an answer: {other:?}"),
            }
        }
    }

    /// Has the event cache keep a message for each of `pictures`, the newest
    /// last: whether the account sent it, the file's name on the server, and
    /// the size it declares.
    async fn posted(&self, pictures: &[(bool, &str, u64)]) {
        self.posted_in(joined(), pictures).await;
    }

    /// The same in `room`, which the account joins with it.
    async fn posted_in(&self, room: &RoomId, pictures: &[(bool, &str, u64)]) {
        self.client.event_cache().expect("the cache is there");
        let own = self.client.user_id().expect("it is signed in");
        let name = local(room);
        let mut room = with_levels(room, &self.client, self.moderator);
        for (at, (mine, id, bytes)) in pictures.iter().enumerate() {
            let event = json!({
                "type": "m.room.message",
                "event_id": format!("${id}-{name}:example.org"),
                "sender": if *mine { own.as_str() } else { "@fox:example.org" },
                "origin_server_ts": 10 + at,
                "content": {
                    "msgtype": "m.image",
                    "body": "photo.jpg",
                    "url": format!("mxc://example.org/{id}"),
                    "info": { "size": bytes, "mimetype": "image/jpeg" },
                },
            });
            let event = Raw::new(&event).expect("it serialises").cast_unchecked();
            room = room.add_timeline_event(event);
        }
        sync(&self.server, &self.client, room).await;
    }

    /// Has the message of [`Self::posted_in`] with the picture `id` deleted.
    async fn deleted_in(&self, room: &RoomId, id: &str) {
        let own = self.client.user_id().expect("it is signed in");
        let name = local(room);
        let message = format!("${id}-{name}:example.org");
        let redaction = json!({
            "type": "m.room.redaction",
            "event_id": format!("$no-{id}-{name}:example.org"),
            "sender": own,
            "origin_server_ts": 100,
            "redacts": message,
            "content": { "redacts": message },
        });
        let event = Raw::new(&redaction)
            .expect("it serialises")
            .cast_unchecked();
        let room = JoinedRoomBuilder::new(room).add_timeline_event(event);
        sync(&self.server, &self.client, room).await;
    }

    /// Waits until the homeserver was asked for `count` files.
    async fn asked_for(&self, count: usize) {
        for _ in 0..1000 {
            if self.requests().await.len() == count {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(self.requests().await.len(), count);
    }

    /// Counts or checks the older pictures, and waits until no check runs.
    /// Every report until then, and what was said of files meanwhile.
    async fn older(&mut self, ask: OlderPhotosAsk) -> (Vec<OlderPhotos>, Vec<FileAnswer>) {
        self.looks.older(ask);
        self.until(|older| !older.running).await
    }

    async fn until(
        &mut self,
        done: impl Fn(OlderPhotos) -> bool,
    ) -> (Vec<OlderPhotos>, Vec<FileAnswer>) {
        let (mut reports, mut answers) = (Vec::new(), Vec::new());
        loop {
            let event = tokio::time::timeout(Duration::from_secs(20), self.events.recv());
            match event.await.expect("a report comes").expect("it runs") {
                AccountEvent::OlderPhotos(older) => {
                    reports.push(older);
                    if done(older) {
                        return (reports, answers);
                    }
                }
                AccountEvent::FileFacts { answer, .. } => answers.push(answer),
                _ => {}
            }
        }
    }

    async fn ask(&mut self, file: FileKey, asked: bool) -> FileAnswer {
        self.look(file, asked);
        self.answer().await
    }

    /// The files the homeserver was asked for so far, whole or not.
    async fn requests(&self) -> Vec<String> {
        self.server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .map(|request| request.url.path().to_owned())
            .filter(|path| path.contains("/media/"))
            .collect()
    }
}

/// The first events of `room`, in which the account may delete others'
/// messages or not.
fn with_levels(room: &RoomId, client: &Client, moderator: bool) -> JoinedRoomBuilder {
    let own = client.user_id().expect("it is signed in").to_string();
    let level = if moderator { 50 } else { 0 };
    let levels = json!({
        "type": "m.room.power_levels",
        "event_id": "$levels:example.org",
        "sender": "@admin:example.org",
        "origin_server_ts": 1,
        "state_key": "",
        "content": { "redact": 50, "users": { "@admin:example.org": 100, own: level } },
    });
    // Without its first event a room has no power levels to the SDK.
    let create = json!({
        "type": "m.room.create",
        "event_id": "$create:example.org",
        "sender": "@admin:example.org",
        "origin_server_ts": 0,
        "state_key": "",
        "content": { "room_version": "11" },
    });
    let state =
        [create, levels].map(|event| Raw::new(&event).expect("it serialises").cast_unchecked());
    JoinedRoomBuilder::new(room).add_state_bulk(state)
}

/// Has the account hear of `room`. Unconstrained, or the mock that is dropped
/// after it can spin for ever: it waits for its lock inside this poll, which
/// tokio stops serving once the poll has used its budget up.
async fn sync(server: &Server, client: &Client, room: JoinedRoomBuilder) {
    tokio::task::unconstrained(server.sync_room(client, room)).await;
}

fn plain(id: &str) -> MediaSource {
    MediaSource::Plain(OwnedMxcUri::from(format!("mxc://example.org/{id}")))
}

/// The file of a message of [`Account::posted_in`], with what that says of it:
/// a key stands for both.
fn photo(id: &str, own: bool) -> SentFile {
    let mut info = ImageInfo::new();
    info.size = Some(uint!(100_000));
    info.mimetype = Some("image/jpeg".to_owned());
    SentFile {
        source: plain(id),
        name: "photo.jpg".to_owned(),
        bytes: Some(100_000),
        pending: false,
        own,
        picture: true,
        said: Some(Said::Image(info)),
    }
}

fn ok() -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(PHOTO.to_vec(), "image/jpeg")
}

#[expect(clippy::panic, reason = "a test helper that fails the test")]
fn facts(answer: FileAnswer) -> FileFacts {
    match answer {
        FileAnswer::Facts(facts) => facts,
        other => panic!("nothing was read: {other:?}"),
    }
}

/// Every string an answer carries.
fn text(facts: &FileFacts) -> String {
    facts
        .found
        .iter()
        .flat_map(|found| found.values.clone())
        .collect::<Vec<_>>()
        .join("\n")
}

const fn at_once(_random: u64) -> u64 {
    0
}

const fn soon(_random: u64) -> u64 {
    700
}

/// Somebody else's file is looked at only when the user asks, only where it
/// is here, and what it says of a person, a place or a time stays behind.
#[tokio::test(flavor = "multi_thread")]
async fn anothers_file_is_named_by_kind_and_never_downloaded() {
    let mut account = Account::new("fetch", false, true, at_once).await;
    account.serves("away", ok()).await;
    let away = account.keys.file(photo("away", false));
    assert_eq!(account.ask(away, false).await, FileAnswer::NotLooked);
    assert_eq!(
        account.ask(away, true).await,
        FileAnswer::NotHere { waits: false }
    );
    account.has("here", PHOTO).await;
    let here = account.keys.file(photo("here", false));
    assert_eq!(account.ask(here, false).await, FileAnswer::NotLooked);
    let found = facts(account.ask(here, true).await);
    assert!(!found.own);
    assert!(found.kinds().contains(&TraceKind::Place));
    for one in &found.found {
        let shown = matches!(
            one.kind,
            TraceKind::Camera | TraceKind::Lens | TraceKind::Exposure
        );
        assert_eq!(one.held, !shown, "{:?}", one.kind);
        assert_eq!(one.values.is_empty(), !shown, "{:?}", one.kind);
    }
    for secret in SECRETS {
        assert!(!text(&found).contains(secret));
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(account.requests().await, Vec::<String>::new());
}

/// The mark needs the setting and the power to delete, and downloads nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_moderators_mark_needs_the_setting_and_the_power() {
    for (mark, moderator) in [(true, true), (true, false), (false, true)] {
        let mut account = Account::new("fetch", mark, moderator, at_once).await;
        account.has("here", PHOTO).await;
        let here = account.keys.file(photo("here", false));
        let answer = account.ask(here, false).await;
        if mark && moderator {
            let found = facts(answer);
            assert_eq!((found.mark, found.may_delete), (Some(true), true));
            for secret in SECRETS {
                assert!(!text(&found).contains(secret));
            }
        } else {
            assert_eq!(answer, FileAnswer::NotLooked);
        }
        assert_eq!(account.requests().await, Vec::<String>::new());
    }
}

/// An own picture is downloaded once, read in full, and kept.
#[tokio::test(flavor = "multi_thread")]
async fn an_own_picture_is_downloaded_once_and_read_in_full() {
    let mut account = Account::new("fetch", false, false, at_once).await;
    account.serves("mine", ok()).await;
    let mine = account.keys.file(photo("mine", true));
    assert_eq!(
        account.ask(mine, false).await,
        FileAnswer::NotHere { waits: true }
    );
    let found = facts(account.answer().await);
    assert!(found.own);
    assert_eq!(found.check_own, Some(CheckOwn::Fetch));
    assert!(found.found.iter().all(|one| !one.held));
    for secret in SECRETS {
        assert!(text(&found).contains(secret));
    }
    // From memory from now on.
    facts(account.ask(mine, false).await);
    assert_eq!(account.requests().await.len(), 1);
}

/// The pictures come one at a time, each after a wait of its own.
#[tokio::test(flavor = "multi_thread")]
async fn own_pictures_come_one_at_a_time() {
    let mut account = Account::new("fetch", false, false, soon).await;
    let slow = ok().set_delay(Duration::from_millis(400));
    let ids = ["one", "two"];
    for id in ids {
        account.serves(id, slow.clone()).await;
    }
    for id in ids {
        let file = account.keys.file(photo(id, true));
        assert_eq!(
            account.ask(file, false).await,
            FileAnswer::NotHere { waits: true }
        );
    }
    assert_eq!(account.requests().await.len(), 0, "each waits first");
    facts(account.answer().await);
    assert_eq!(account.requests().await.len(), 1, "one at a time");
    facts(account.answer().await);
    let asked = account.requests().await;
    assert!(asked[0].ends_with("/one") && asked[1].ends_with("/two"));
}

/// What the rules say when the wait is over counts.
#[tokio::test(flavor = "multi_thread")]
async fn a_picture_is_left_alone_when_the_rules_change_while_it_waits() {
    for change in [
        (|now: &mut Settings| now.check_own = json!("never")) as fn(&mut Settings),
        |now| now.check_own = json!("downloaded"),
        |now| now.autoload = json!("never"),
    ] {
        let mut account = Account::new("fetch", false, false, soon).await;
        account.serves("mine", ok()).await;
        let mine = account.keys.file(photo("mine", true));
        assert_eq!(
            account.ask(mine, false).await,
            FileAnswer::NotHere { waits: true }
        );
        account.set(change);
        assert!(matches!(
            account.answer().await,
            FileAnswer::NotLooked | FileAnswer::NotHere { waits: false }
        ));
        assert_eq!(account.requests().await, Vec::<String>::new());
        // Nothing was asked, so it can be wanted again.
        account.set(|now| {
            now.check_own = json!("fetch");
            now.autoload = json!("joined");
        });
        assert_eq!(
            account.ask(mine, false).await,
            FileAnswer::NotHere { waits: true }
        );
        facts(account.answer().await);
    }
}

/// A picture that could not be downloaded is not asked for again.
#[tokio::test(flavor = "multi_thread")]
async fn a_download_that_failed_is_not_repeated() {
    let mut account = Account::new("fetch", false, false, at_once).await;
    account.serves("mine", ResponseTemplate::new(404)).await;
    let mine = account.keys.file(photo("mine", true));
    assert_eq!(
        account.ask(mine, false).await,
        FileAnswer::NotHere { waits: true }
    );
    for _ in 0..3 {
        assert_eq!(account.answer().await, FileAnswer::NotHere { waits: false });
        account.look(mine, false);
    }
    assert_eq!(account.answer().await, FileAnswer::NotHere { waits: false });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(account.requests().await.len(), 1);
}

/// `never` and `downloaded` ask the homeserver for nothing, and neither does
/// a picture that is too large, declares no size, is still being sent or is
/// no picture.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_downloaded_that_the_rules_leave_out() {
    for (check_own, answer) in [
        ("never", FileAnswer::NotLooked),
        ("downloaded", FileAnswer::NotHere { waits: false }),
    ] {
        let mut account = Account::new(check_own, false, false, at_once).await;
        let mine = account.keys.file(photo("mine", true));
        assert_eq!(account.ask(mine, false).await, answer);
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(account.requests().await, Vec::<String>::new());
    }
    let mut account = Account::new("fetch", false, false, at_once).await;
    let changes: [fn(&mut SentFile); 4] = [
        |file| file.bytes = Some(OWN_FETCH_BYTES + 1),
        |file| file.bytes = None,
        |file| file.pending = true,
        |file| file.picture = false,
    ];
    for change in changes {
        let mut file = photo("mine", true);
        change(&mut file);
        let file = account.keys.file(file);
        assert_eq!(
            account.ask(file, false).await,
            FileAnswer::NotHere { waits: false }
        );
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(account.requests().await, Vec::<String>::new());
}

/// A file larger than it declares is neither read nor kept.
#[tokio::test(flavor = "multi_thread")]
async fn a_picture_larger_than_it_says_is_not_read() {
    let mut account = Account::new("fetch", false, false, at_once).await;
    let mut large = PHOTO.to_vec();
    large.resize(usize::try_from(OWN_FETCH_BYTES + 1).expect("it fits"), 0);
    let answer = ResponseTemplate::new(200).set_body_raw(large, "image/jpeg");
    account.serves("mine", answer).await;
    let mine = account.keys.file(photo("mine", true));
    assert_eq!(
        account.ask(mine, false).await,
        FileAnswer::NotHere { waits: true }
    );
    assert_eq!(account.answer().await, FileAnswer::NotHere { waits: false });
    assert_eq!(
        account.ask(mine, true).await,
        FileAnswer::NotHere { waits: false }
    );
    assert_eq!(account.requests().await.len(), 1);
}

/// A file is read as it passes by to be saved, if its details are open: the
/// account does not keep it.
#[tokio::test(flavor = "multi_thread")]
async fn a_saved_file_is_read_only_while_its_details_are_open() {
    let mut account = Account::new("fetch", false, false, at_once).await;
    account.serves("closed", ok()).await;
    account.serves("open", ok()).await;
    let room = account.keys.room(joined());
    for (id, open) in [("closed", false), ("open", true)] {
        let file = account.keys.file(photo(id, false));
        account.ask(file, open).await;
        let (done, saved) = oneshot::channel();
        account.downloads.fetch(file, room, done);
        saved.await.expect("the fetch runs").expect("it is fetched");
        let answer = account.ask(file, true).await;
        assert_eq!(matches!(answer, FileAnswer::Facts(_)), open);
    }
}

/// Ended, the looks go on with nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_account_downloads_nothing() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    fn wait(_random: u64) -> u64 {
        STARTED.store(true, Ordering::SeqCst);
        300
    }
    let mut account = Account::new("fetch", false, false, wait).await;
    let mine = account.keys.file(photo("mine", true));
    account.ask(mine, false).await;
    while !STARTED.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    account.looks.stop().await;
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(account.requests().await, Vec::<String>::new());
}

/// The source of `bytes`, encrypted, as the event names it.
fn encrypted(id: &str, bytes: &[u8]) -> MediaSource {
    let mut reader = Cursor::new(bytes);
    let mut encryptor = AttachmentEncryptor::new(&mut reader);
    let mut content = Vec::new();
    encryptor.read_to_end(&mut content).expect("it encrypts");
    let mut file = serde_json::to_value(encryptor.finish()).expect("the keys serialise");
    file["url"] = json!(format!("mxc://example.org/{id}"));
    MediaSource::Encrypted(serde_json::from_value(file).expect("a file"))
}

/// A picture this device sent into an encrypted room is read from the SDK's
/// copy of it. The SDK keeps that by its URI, which the server chose, so
/// another file there counts for nothing.
#[tokio::test(flavor = "multi_thread")]
async fn an_encrypted_picture_sent_from_here_is_not_fetched_back() {
    let mut account = Account::new("downloaded", false, false, at_once).await;
    let sent = SentFile {
        source: encrypted("sent", PHOTO),
        ..photo("sent", true)
    };
    account.stores(sent.source.clone(), PHOTO).await;
    let sent = account.keys.file(sent);
    facts(account.ask(sent, false).await);

    let mut other = PHOTO.to_vec();
    other.push(0);
    let swapped = SentFile {
        source: encrypted("swapped", PHOTO),
        ..photo("swapped", true)
    };
    account.stores(swapped.source.clone(), &other).await;
    let swapped = account.keys.file(swapped);
    assert_eq!(
        account.ask(swapped, false).await,
        FileAnswer::NotHere { waits: false }
    );
    assert_eq!(account.requests().await, Vec::<String>::new());
}

/// A picture whose message is deleted while it waits is not downloaded.
#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_picture_is_not_downloaded() {
    for deleted in [false, true] {
        let mut account = Account::new("fetch", false, false, soon).await;
        account.client.event_cache().expect("the cache is there");
        account.serves("mine", ok()).await;
        let own = account
            .client
            .user_id()
            .expect("it is signed in")
            .to_owned();
        let event = json!({
            "type": "m.room.message",
            "event_id": "$picture:example.org",
            "sender": own,
            "origin_server_ts": 2,
            "content": { "msgtype": "m.image", "body": "photo.jpg", "url": "mxc://example.org/mine" },
        });
        let synced = |event: Value| {
            let event = Raw::new(&event).expect("it serialises").cast_unchecked();
            JoinedRoomBuilder::new(joined()).add_timeline_event(event)
        };
        sync(&account.server, &account.client, synced(event)).await;
        let mine = account.keys.file(photo("mine", true));
        account
            .keys
            .holds(event_id!("$picture:example.org"), mine, 2);
        assert_eq!(
            account.ask(mine, false).await,
            FileAnswer::NotHere { waits: true }
        );
        if deleted {
            let redaction = json!({
                "type": "m.room.redaction",
                "event_id": "$redaction:example.org",
                "sender": own,
                "origin_server_ts": 3,
                "redacts": "$picture:example.org",
                "content": { "redacts": "$picture:example.org" },
            });
            sync(&account.server, &account.client, synced(redaction)).await;
        }
        let answer = account.answer().await;
        assert_eq!(matches!(answer, FileAnswer::Facts(_)), !deleted);
        assert_eq!(account.requests().await.len(), usize::from(!deleted));
    }
}

/// The last word on whether the details are open counts, whichever look ends
/// last, and a closed file is not read as it is saved.
#[tokio::test(flavor = "multi_thread")]
async fn a_look_goes_by_whether_the_details_are_open_now() {
    let mut account = Account::new("fetch", false, false, at_once).await;
    account.has("here", PHOTO).await;
    let here = account.keys.file(photo("here", false));
    account.look(here, false);
    account.look(here, true);
    let answers = [account.answer().await, account.answer().await];
    assert!(matches!(answers[1], FileAnswer::Facts(_)), "{answers:?}");

    account.serves("closed", ok()).await;
    let closed = account.keys.file(photo("closed", false));
    account.ask(closed, true).await;
    assert_eq!(account.ask(closed, false).await, FileAnswer::NotLooked);
    let (done, saved) = oneshot::channel();
    let room = account.keys.room(joined());
    account.downloads.fetch(closed, room, done);
    saved.await.expect("the fetch runs").expect("it is fetched");
    assert_eq!(
        account.ask(closed, true).await,
        FileAnswer::NotHere { waits: false }
    );
}

/// An own picture of a type kyubi does not read is kept too, so that it is
/// not fetched again after a restart.
#[tokio::test(flavor = "multi_thread")]
async fn a_picture_that_cannot_be_read_is_fetched_once() {
    let mut account = Account::new("fetch", false, false, at_once).await;
    let bitmap = ResponseTemplate::new(200).set_body_raw(b"BM no picture".to_vec(), "image/bmp");
    account.serves("mine", bitmap).await;
    let mine = account.keys.file(photo("mine", true));
    account.ask(mine, false).await;
    assert_eq!(account.answer().await, FileAnswer::NotRead);
    let request = MediaRequestParameters {
        source: plain("mine"),
        format: MediaFormat::File,
    };
    let store = account.client.media_store().lock().await;
    let kept = store
        .expect("the store opens")
        .get_media_content(&request)
        .await;
    assert!(kept.expect("the store reads").is_some());
}

/// Where the settings cannot be read, nothing is downloaded and nothing is
/// marked.
#[tokio::test(flavor = "multi_thread")]
async fn settings_that_cannot_be_read_download_and_mark_nothing() {
    let mut account = Account::new("fetch", true, true, at_once).await;
    account.set(|now| {
        now.check_own = json!("often");
        now.mark = json!("yes");
    });
    account.serves("mine", ok()).await;
    let mine = account.keys.file(photo("mine", true));
    account.ask(mine, false).await;
    account.has("theirs", PHOTO).await;
    let theirs = account.keys.file(photo("theirs", false));
    assert_eq!(account.ask(theirs, false).await, FileAnswer::NotLooked);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(account.requests().await, Vec::<String>::new());
}

const fn counted(missing: usize) -> OlderPhotos {
    OlderPhotos {
        missing: Some(missing),
        left: 0,
        running: false,
    }
}

/// The check the user starts downloads their own older pictures, where a
/// drawn message would not (`downloaded`, media on a click), the newest
/// first and each once; it reads what is here, and leaves out other
/// people's, too large ones and those without a size. Counting downloads
/// nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_check_downloads_the_older_pictures_that_are_missing() {
    let mut account = Account::new("downloaded", false, false, at_once).await;
    account.set(|now| now.autoload = json!("never"));
    account.has("here", PHOTO).await;
    for id in ["old", "new", "theirs", "large"] {
        account.serves(id, ok()).await;
    }
    account
        .posted(&[
            (true, "old", 100_000),
            (true, "here", 100_000),
            (false, "theirs", 100_000),
            (true, "large", OWN_FETCH_BYTES + 1),
            (true, "new", 100_000),
        ])
        .await;
    let (reports, _) = account.older(OlderPhotosAsk::Count).await;
    assert_eq!(reports, [counted(2)]);
    assert_eq!(account.requests().await, Vec::<String>::new());

    let (reports, answers) = account.older(OlderPhotosAsk::Check).await;
    let left: Vec<_> = reports.iter().map(|older| older.left).collect();
    assert_eq!(left, [0, 2, 1, 0, 0]);
    let read = answers.iter().filter(|a| matches!(a, FileAnswer::Facts(_)));
    assert_eq!((read.count(), answers.len()), (3, 3));
    let asked = account.requests().await;
    assert!(asked.len() == 2 && asked[0].ends_with("/new") && asked[1].ends_with("/old"));
    assert_eq!(reports.last(), Some(&counted(0)), "it counts at the end");
    let running = &reports[..reports.len() - 1];
    assert!(running.iter().all(|older| older.missing.is_none()));

    let (reports, answers) = account.older(OlderPhotosAsk::Check).await;
    assert!(reports.iter().all(|older| older.left == 0) && answers.is_empty());
    assert_eq!(account.requests().await.len(), 2);
}

/// A room whose setting is `never`, or cannot be read, has nothing
/// downloaded, also when the user starts a check.
#[tokio::test(flavor = "multi_thread")]
async fn a_check_leaves_out_the_rooms_that_say_never() {
    for check_own in ["never", "often"] {
        let mut account = Account::new(check_own, false, false, at_once).await;
        account.serves("mine", ok()).await;
        account.posted(&[(true, "mine", 100_000)]).await;
        let (reports, _) = account.older(OlderPhotosAsk::Check).await;
        assert_eq!(reports.last(), Some(&counted(0)));
        assert_eq!(account.requests().await, Vec::<String>::new());
    }
}

/// A stop starts no further download, also where a drawn message would, and
/// a second press while a check runs starts no second one. A picture posted
/// meanwhile is not covered.
#[tokio::test(flavor = "multi_thread")]
async fn a_check_ends_when_the_user_stops_it() {
    let mut account = Account::new("fetch", false, false, soon).await;
    for id in ["one", "two", "three", "late"] {
        account.serves(id, ok()).await;
    }
    let posted = ["three", "two", "one"].map(|id| (true, id, 100_000));
    account.posted(&posted).await;
    account.looks.older(OlderPhotosAsk::Check);
    account.until(|older| older.left == 3).await;
    account.looks.older(OlderPhotosAsk::Check);
    account.posted(&[(true, "late", 100_000)]).await;
    account.until(|older| older.left == 2).await;
    assert_eq!(account.requests().await.len(), 1);
    let (reports, _) = account.older(OlderPhotosAsk::Stop).await;
    // The three that are left: the late one as well.
    assert_eq!(reports.last(), Some(&counted(3)));
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(account.requests().await.len(), 1);
}

/// A download that failed is tried again by the next check alone: not by the
/// one it failed in, and not when its message is drawn, also after a check
/// that was stopped before it came to it. One that is too large never is.
#[tokio::test(flavor = "multi_thread")]
async fn only_another_check_tries_a_failed_picture_again() {
    let mut account = Account::new("fetch", false, false, soon).await;
    account.serves("mine", ResponseTemplate::new(404)).await;
    let large = vec![0; usize::try_from(OWN_FETCH_BYTES).expect("it fits") + 1];
    let large = ResponseTemplate::new(200).set_body_raw(large, "image/jpeg");
    account.serves("large", large).await;
    let pictures = [(true, "mine", 100_000), (true, "large", 100_000)];
    account.posted(&pictures).await;
    let (reports, _) = account.older(OlderPhotosAsk::Check).await;
    assert_eq!(reports.last(), Some(&counted(1)));
    assert_eq!(account.requests().await.len(), 2);

    account.looks.older(OlderPhotosAsk::Check);
    account.until(|older| older.left == 1).await;
    let (reports, _) = account.older(OlderPhotosAsk::Stop).await;
    assert_eq!(reports.last(), Some(&counted(1)));
    let mine = account.keys.file(photo("mine", true));
    assert_eq!(
        account.ask(mine, false).await,
        FileAnswer::NotHere { waits: false }
    );
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(account.requests().await.len(), 2);

    account.older(OlderPhotosAsk::Check).await;
    let asked = account.requests().await;
    assert!(asked.len() == 3 && asked[2].ends_with("/mine"));
}

/// Both lists together download one picture at a time, and one that is in
/// both once.
#[tokio::test(flavor = "multi_thread")]
async fn a_check_and_a_drawn_message_share_one_download_at_a_time() {
    let mut account = Account::new("fetch", false, false, at_once).await;
    let slow = || ok().set_delay(Duration::from_millis(600));
    account.serves("drawn", slow()).await;
    account.serves("old", slow()).await;
    let pictures = [(true, "old", 100_000), (true, "drawn", 100_000)];
    account.posted(&pictures).await;
    let began = std::time::Instant::now();
    let drawn = account.keys.file(photo("drawn", true));
    account.look(drawn, false);
    account.older(OlderPhotosAsk::Check).await;
    assert_eq!(account.requests().await.len(), 2);
    assert!(began.elapsed() >= Duration::from_millis(1200));
}

/// A picture that waits in a check's list is judged anew when its turn
/// comes: not downloaded where the setting became `never` or its message
/// was deleted meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn a_check_goes_by_the_rules_at_a_pictures_turn() {
    for deleted in [false, true] {
        let mut account = Account::new("downloaded", false, false, soon).await;
        account.serves("mine", ok()).await;
        account.posted(&[(true, "mine", 100_000)]).await;
        account.looks.older(OlderPhotosAsk::Check);
        account.until(|older| older.left == 1).await;
        if deleted {
            account.deleted_in(joined(), "mine").await;
        } else {
            account.set(|now| now.check_own = json!("never"));
        }
        let (reports, _) = account.until(|older| !older.running).await;
        assert_eq!(reports.last(), Some(&counted(0)));
        assert_eq!(account.requests().await, Vec::<String>::new());
    }
}

/// A picture sent to two rooms is downloaded once, for whichever still has
/// it, and not when it was deleted in both.
#[tokio::test(flavor = "multi_thread")]
async fn a_picture_deleted_in_one_room_counts_for_the_other() {
    for (deleted, downloads) in [
        (vec![], 1),
        (vec![joined()], 1),
        (vec![other()], 1),
        (vec![joined(), other()], 0),
    ] {
        let mut account = Account::new("downloaded", false, false, soon).await;
        account.serves("mine", ok()).await;
        for room in [joined(), other()] {
            account.posted_in(room, &[(true, "mine", 100_000)]).await;
        }
        account.looks.older(OlderPhotosAsk::Check);
        account.until(|older| older.left == 1).await;
        for room in deleted {
            account.deleted_in(room, "mine").await;
        }
        let (_, answers) = account.until(|older| !older.running).await;
        assert_eq!(answers.len(), 2, "each room is told");
        assert_eq!(account.requests().await.len(), downloads);
    }
}

/// Drawn in a room where its message was deleted, a picture is not
/// downloaded, although another room still has it.
#[tokio::test(flavor = "multi_thread")]
async fn a_picture_deleted_where_it_is_drawn_is_not_downloaded() {
    let mut account = Account::new("fetch", false, false, soon).await;
    account.serves("mine", ok()).await;
    for room in [joined(), other()] {
        account.posted_in(room, &[(true, "mine", 100_000)]).await;
    }
    account.older(OlderPhotosAsk::Count).await;
    let mine = account.keys.file(photo("mine", true));
    assert_eq!(
        account.ask(mine, false).await,
        FileAnswer::NotHere { waits: true }
    );
    account.deleted_in(joined(), "mine").await;
    account.answer().await;
    assert_eq!(account.requests().await, Vec::<String>::new());
}

/// Stopped while a download runs, a check keeps that one and starts no
/// other.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_lets_the_download_that_runs_end() {
    let mut account = Account::new("downloaded", false, false, at_once).await;
    let slow = ok().set_delay(Duration::from_millis(600));
    for id in ["one", "two"] {
        account.serves(id, slow.clone()).await;
    }
    let pictures = [(true, "one", 100_000), (true, "two", 100_000)];
    account.posted(&pictures).await;
    account.looks.older(OlderPhotosAsk::Check);
    account.asked_for(1).await;
    let (reports, answers) = account.older(OlderPhotosAsk::Stop).await;
    assert_eq!(reports.last(), Some(&counted(1)));
    assert!(matches!(answers[..], [FileAnswer::Facts(_)]));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(account.requests().await.len(), 1);
}

/// A message drawn while a check waits for its picture is told that it will
/// come. After a stop the room's own setting decides alone: with
/// `downloaded` it does not come, with `fetch` it does.
#[tokio::test(flavor = "multi_thread")]
async fn after_a_stop_the_rooms_setting_decides_for_a_drawn_message() {
    for check_own in ["downloaded", "fetch"] {
        let mut account = Account::new(check_own, false, false, soon).await;
        account.serves("mine", ok()).await;
        account.posted(&[(true, "mine", 100_000)]).await;
        account.looks.older(OlderPhotosAsk::Check);
        account.until(|older| older.left == 1).await;
        let mine = account.keys.file(photo("mine", true));
        assert_eq!(
            account.ask(mine, false).await,
            FileAnswer::NotHere { waits: true }
        );
        let (_, answers) = account.older(OlderPhotosAsk::Stop).await;
        let waits = check_own == "fetch";
        assert_eq!(answers, [FileAnswer::NotHere { waits }]);
        if waits {
            facts(account.answer().await);
        } else {
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        assert_eq!(account.requests().await.len(), usize::from(waits));
    }
}

/// A check that waits for the download of a drawn message ends as soon as
/// the user stops it.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_does_not_wait_for_a_drawn_messages_download() {
    let mut account = Account::new("fetch", false, false, at_once).await;
    let slow = ok().set_delay(Duration::from_secs(5));
    account.serves("drawn", slow).await;
    account.serves("old", ok()).await;
    let drawn = account.keys.file(photo("drawn", true));
    account.look(drawn, false);
    account.asked_for(1).await;
    account.posted(&[(true, "old", 100_000)]).await;
    account.looks.older(OlderPhotosAsk::Check);
    account.until(|older| older.left == 1).await;
    let began = std::time::Instant::now();
    account.older(OlderPhotosAsk::Stop).await;
    assert!(began.elapsed() < Duration::from_secs(3));
    assert_eq!(account.requests().await.len(), 1);
}
