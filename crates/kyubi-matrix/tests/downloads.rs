// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of fetching a message's whole file
//! (`kyubi_matrix::account::downloads`, D300 and D301) against matrix-sdk's
//! `MatrixMockServer`: a file to be saved comes from the authenticated
//! endpoint, decrypted and checked, named by what it is, and is not kept; an
//! image for the viewer is bounded by the core's limit, kept once it proved
//! to be one, and handed over as pixels; the account's own file that is
//! still being sent is read from its store; and an asker that goes away ends
//! the fetch. Every identifier is synthetic.

use std::io::{Cursor, Read as _};
use std::sync::Arc;
use std::time::Duration;

use kyubi_decoder::Palette;
use kyubi_matrix::account::actor::Busy;
use kyubi_matrix::account::avatars::AuthenticatedMedia;
use kyubi_matrix::account::downloads::{
    Downloads, InternetMark, NotFetched, NotSaved, ReceivedFile, SentFile, Writes,
};
use kyubi_matrix::account::pictures::Pictures;
use kyubi_matrix::account::previews::PreviewAnswer;
use kyubi_matrix::account::rows::{FileKind, Keys, RowFile, row};
use kyubi_matrix::storage::AcctId;
use matrix_sdk::Client;
use matrix_sdk::media::{MediaFormat, MediaRequestParameters};
use matrix_sdk::ruma::api::MatrixVersion;
use matrix_sdk::ruma::events::AnySyncTimelineEvent;
use matrix_sdk::ruma::events::room::MediaSource;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedMxcUri, RoomId, room_id};
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate, matchers};
use matrix_sdk_base::crypto::AttachmentEncryptor;
use matrix_sdk_base::media::store::IgnoreMediaRetentionPolicy;
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_ui::timeline::TimelineBuilder;
use serde_json::json;
use tokio::sync::oneshot;

use crate::mock_server::Server;

const MIB: u64 = 1024 * 1024;

/// A PNG of one pixel.
const PIXEL: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x68, 0x70, 0x50, 0x00,
    0x00, 0x02, 0x24, 0x00, 0xe1, 0xab, 0x59, 0x62, 0x27, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];

/// Where the homeserver has the file `id`.
fn download(id: &str) -> String {
    format!("/_matrix/client/v1/media/download/example.org/{id}")
}

/// The room every file is in.
fn joined() -> &'static RoomId {
    room_id!("!joined:example.org")
}

/// A homeserver, a client of it that is in the room, and one account's
/// fetches.
struct Account {
    server: Server,
    client: Client,
    keys: Keys,
    busy: Busy,
    downloads: Downloads,
}

impl Account {
    async fn new() -> Self {
        let server = Server::new().await;
        let client = server
            .client_builder()
            .server_versions(vec![MatrixVersion::V1_11])
            .build()
            .await;
        client
            .set_media_fetcher(Arc::new(AuthenticatedMedia::default()))
            .await;
        server
            .sync_room(&client, JoinedRoomBuilder::new(joined()))
            .await;
        let keys = Keys::default();
        let busy = Busy::default();
        let downloads = Downloads::new(
            client.clone(),
            AcctId::new_random(),
            keys.clone(),
            busy.clone(),
            None,
            Pictures::new(kyubi_decoder::Decoder::in_process()),
        );
        Self {
            server,
            client,
            keys,
            busy,
            downloads,
        }
    }

    /// Waits until the account counts no work. A fetch counts as work until
    /// just after its answer, so that nothing takes the account for idle
    /// before the asker has it.
    async fn rests(&self) {
        for _ in 0..200 {
            if self.busy.get() == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert_eq!(self.busy.get(), 0, "a fetch goes on with nobody waiting");
    }

    /// The homeserver answers for the file `id` with `answer`.
    async fn answers(&self, id: &str, answer: ResponseTemplate) {
        Mock::given(matchers::path(download(id)))
            .respond_with(answer)
            .mount(self.server.server())
            .await;
    }

    /// The homeserver has `bytes` as the file `id`.
    async fn serves(&self, id: &str, bytes: Vec<u8>) {
        let answer = ResponseTemplate::new(200).set_body_raw(bytes, "application/octet-stream");
        self.answers(id, answer).await;
    }

    /// Puts `plain`, encrypted, on the homeserver as `id`.
    async fn encrypted(&self, id: &str, plain: &[u8]) -> MediaSource {
        let mut reader = Cursor::new(plain);
        let mut encryptor = AttachmentEncryptor::new(&mut reader);
        let mut content = Vec::new();
        encryptor.read_to_end(&mut content).expect("it encrypts");
        let mut file = serde_json::to_value(encryptor.finish()).expect("the keys serialise");
        file["url"] = json!(format!("mxc://example.org/{id}"));
        self.serves(id, content).await;
        MediaSource::Encrypted(serde_json::from_value(file).expect("a file"))
    }

    /// Asks for `file` to be saved, and waits for the answer.
    async fn fetch(&mut self, file: &SentFile) -> Result<ReceivedFile, NotFetched> {
        let (done, answer) = oneshot::channel();
        let key = self.keys.file(file.clone());
        self.downloads.fetch(key, self.keys.room(joined()), done);
        in_time(answer).await
    }

    /// Asks for `file` for the viewer, and waits for the answer.
    async fn view(&mut self, file: &SentFile) -> PreviewAnswer {
        let (done, answer) = oneshot::channel();
        let key = self.keys.file(file.clone());
        self.downloads
            .view(key, self.keys.room(joined()), Palette::PAPER, done);
        in_time(answer).await
    }

    /// Puts `bytes` in the account's own store as the file of `source`.
    async fn stores(&self, source: &MediaSource, bytes: &[u8]) {
        let request = MediaRequestParameters {
            source: source.clone(),
            format: MediaFormat::File,
        };
        let store = self.client.media_store().lock().await;
        store
            .expect("the store opens")
            .add_media_content(&request, bytes.to_vec(), IgnoreMediaRetentionPolicy::Yes)
            .await
            .expect("it is kept");
    }

    /// How often the homeserver was asked for a file so far.
    async fn asked(&self) -> usize {
        self.server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|request| request.url.path().contains("/media/download/"))
            .count()
    }
}

async fn in_time<T>(answer: oneshot::Receiver<T>) -> T {
    tokio::time::timeout(Duration::from_secs(20), answer)
        .await
        .expect("an answer comes in time")
        .expect("the fetch runs")
}

/// The file at `source`, called `name`.
fn sent(source: MediaSource, name: &str) -> SentFile {
    SentFile {
        source,
        name: name.to_owned(),
        bytes: None,
        pending: false,
        own: false,
        picture: true,
        said: None,
    }
}

fn plain(id: &str) -> MediaSource {
    MediaSource::Plain(OwnedMxcUri::from(format!("mxc://example.org/{id}")))
}

/// Whether `answer` is the one pixel.
fn is_pixel(answer: &PreviewAnswer) -> bool {
    matches!(answer, PreviewAnswer::Loaded(p) if (p.width, p.height, p.rgba.len()) == (1, 1, 4))
}

/// `file`'s bytes, by way of the disk.
fn bytes_of(file: &ReceivedFile) -> Vec<u8> {
    let name = format!("kyubi-t0-saved-{}", AcctId::new_random().as_u128());
    let target = std::env::temp_dir().join(name);
    let mark = file.save(&target, false, &Writes::default());
    let again = file.save(&target, false, &Writes::default());
    let bytes = std::fs::read(&target);
    let _gone = std::fs::remove_file(&target);
    assert!(matches!(
        mark,
        Ok(InternetMark::Set | InternetMark::NoRoom | InternetMark::Unknown)
    ));
    assert_eq!(again, Err(NotSaved::Exists));
    bytes.expect("it is read")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_is_fetched_to_be_saved_and_named_by_what_it_is() {
    let mut account = Account::new().await;
    account.serves("fox", PIXEL.to_vec()).await;
    let file = sent(plain("fox"), "fox.exe");
    for asks in 1..=2 {
        let fetched = account.fetch(&file).await.expect("it is fetched");
        assert_eq!(fetched.name(), "fox.exe.png");
        assert_eq!(bytes_of(&fetched), PIXEL);
        // It is not kept: what the user saves is on their disk.
        assert_eq!(account.asked().await, asks);
    }
    let gone = sent(plain("gone"), "gone.png");
    assert_eq!(account.fetch(&gone).await, Err(NotFetched::Failed));
    account.rests().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_encrypted_file_is_decrypted_and_checked() {
    let mut account = Account::new().await;
    let source = account.encrypted("notes", b"The fox is in.\n").await;
    let fetched = account.fetch(&sent(source, "notes.md")).await;
    let fetched = fetched.expect("it is fetched");
    assert_eq!(fetched.name(), "notes.md");
    assert_eq!(bytes_of(&fetched), b"The fox is in.\n");

    // The keys of one file and the bytes of another.
    let other = Account::new().await;
    let source = other.encrypted("notes", b"Another file.\n").await;
    let refused = account.fetch(&sent(source, "notes.md")).await;
    assert_eq!(refused, Err(NotFetched::Altered));
}

/// The viewer draws an SVG by its bytes, larger than a message does, and one
/// over 1 MiB not at all, though it can be saved (D931).
#[tokio::test(flavor = "multi_thread")]
async fn the_viewer_draws_an_svg() {
    let mut account = Account::new().await;
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 2 1\"/>";
    account.serves("fox", svg.into()).await;
    let answer = account.view(&sent(plain("fox"), "fox.svg")).await;
    assert!(
        matches!(&answer, PreviewAnswer::Drawn(p, shown)
            if (p.width, p.height) == (2560, 1280) && shown.place.is_none()),
        "{answer:?}"
    );
    let mut large = svg.as_bytes().to_vec();
    large.resize(1_048_577, b' ');
    account.serves("large", large.clone()).await;
    let file = sent(plain("large"), "large.svg");
    assert_eq!(account.view(&file).await, PreviewAnswer::Refused);
    let saved = account.fetch(&file).await.expect("it is fetched");
    assert_eq!(bytes_of(&saved), large);
}

/// Where kyubi keeps the encrypted file of `source`. Everybody who can read
/// the message can work it out.
fn place_of(source: &MediaSource) -> MediaSource {
    let MediaSource::Encrypted(file) = source else {
        return source.clone();
    };
    let named = blake3::hash(json!(file).to_string().as_bytes());
    MediaSource::Plain(OwnedMxcUri::from(format!(
        "mxc://preview.invalid/{}",
        named.to_hex()
    )))
}

/// An event can't have a file kept in the place of another (B889): the server
/// would give the bytes, and the other file would be shown and saved so.
#[tokio::test(flavor = "multi_thread")]
async fn no_event_names_the_place_of_another_file() {
    let mut account = Account::new().await;
    let source = account.encrypted("hare", PIXEL).await;
    let place = place_of(&source);
    let id = match &place {
        MediaSource::Plain(uri) => uri.media_id().expect("a media ID").to_owned(),
        MediaSource::Encrypted(_) => String::new(),
    };
    let elsewhere = format!("/_matrix/client/v1/media/download/preview.invalid/{id}");
    Mock::given(matchers::path(elsewhere))
        .respond_with(ResponseTemplate::new(200).set_body_raw(PIXEL.to_vec(), "image/png"))
        .mount(account.server.server())
        .await;
    let crafted = sent(place, "fox.png");
    let hare = sent(source, "hare.png");
    assert_eq!(account.view(&crafted).await, PreviewAnswer::Failed);
    assert_eq!(account.fetch(&crafted).await, Err(NotFetched::Failed));
    assert_eq!(account.asked().await, 0);
    // The file itself comes from the homeserver, as nothing lies in its place.
    assert!(is_pixel(&account.view(&hare).await));
    assert_eq!(account.asked().await, 1);
    // Now it does, and the other event is still given nothing of it.
    assert_eq!(account.view(&crafted).await, PreviewAnswer::Failed);
    assert_eq!(account.fetch(&crafted).await, Err(NotFetched::Failed));
    assert_eq!(account.asked().await, 1);
}

/// What lies in an image's place in the store without having its hash is not
/// shown and does not stay there: the image is fetched and kept instead.
#[tokio::test(flavor = "multi_thread")]
async fn a_kept_image_is_compared_before_it_is_shown() {
    let mut account = Account::new().await;
    let source = account.encrypted("hare", PIXEL).await;
    account.stores(&place_of(&source), b"no picture").await;
    for _ in 0..2 {
        let answer = account.view(&sent(source.clone(), "hare.png")).await;
        assert!(is_pixel(&answer));
        assert_eq!(account.asked().await, 1);
    }
}

/// What lies in a file's place in the store without having its hash is not
/// saved: the file is fetched instead.
#[tokio::test(flavor = "multi_thread")]
async fn a_kept_file_is_compared_before_it_is_saved() {
    let mut account = Account::new().await;
    let source = account.encrypted("notes", b"The fox is in.\n").await;
    account
        .stores(&place_of(&source), b"The fox is out.\n")
        .await;
    let file = sent(source.clone(), "notes.md");
    let fetched = account.fetch(&file).await.expect("it is fetched");
    assert_eq!(bytes_of(&fetched), b"The fox is in.\n");
    assert_eq!(account.asked().await, 1);
    // One that has it is, with no request.
    account
        .stores(&place_of(&source), b"The fox is in.\n")
        .await;
    let kept = account.fetch(&file).await.expect("it is there");
    assert_eq!(
        kept.into_parts().expect("it may be sent on").0,
        b"The fox is in.\n"
    );
    assert_eq!(account.asked().await, 1);
}

/// Saving knows no limit, declared or true.
#[tokio::test(flavor = "multi_thread")]
async fn no_size_keeps_a_file_from_being_saved() {
    let mut account = Account::new().await;
    account.serves("fox", PIXEL.to_vec()).await;
    let mut file = sent(plain("fox"), "fox.png");
    file.bytes = Some(5000 * MIB);
    account.fetch(&file).await.expect("it is fetched");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_image_is_viewed_as_pixels_and_fetched_once() {
    let mut account = Account::new().await;
    account.serves("fox", PIXEL.to_vec()).await;
    let source = account.encrypted("hare", PIXEL).await;
    for (asks, file) in [sent(plain("fox"), "fox.png"), sent(source, "hare.png")]
        .iter()
        .enumerate()
    {
        for _ in 0..2 {
            assert!(is_pixel(&account.view(file).await));
            assert_eq!(account.asked().await, asks + 1);
        }
        // What was kept to be looked at is saved from there too.
        account.fetch(file).await.expect("it is fetched");
        assert_eq!(account.asked().await, asks + 1);
    }
}

/// Declared over the limit, an image is not fetched for the viewer; one that
/// proves to be over it is fetched once.
#[tokio::test(flavor = "multi_thread")]
async fn an_image_over_the_limit_is_not_viewed() {
    let mut account = Account::new().await;
    let mut large = PIXEL.to_vec();
    large.resize(usize::try_from(64 * MIB + 1).expect("it fits"), 0);
    account.serves("fox", large).await;
    let mut file = sent(plain("fox"), "fox.png");
    file.bytes = Some(64 * MIB + 1);
    assert_eq!(account.view(&file).await, PreviewAnswer::TooLarge);
    assert_eq!(account.asked().await, 0);
    file.bytes = Some(1000);
    for _ in 0..2 {
        assert_eq!(account.view(&file).await, PreviewAnswer::TooLarge);
        assert_eq!(account.asked().await, 1);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_no_image_is_not_viewed_and_not_kept() {
    let mut account = Account::new().await;
    account.serves("fox", b"No picture.".to_vec()).await;
    let file = sent(plain("fox"), "fox.png");
    for asks in 1..=2 {
        assert_eq!(account.view(&file).await, PreviewAnswer::Refused);
        assert_eq!(account.asked().await, asks);
    }
}

/// The account's own file that is still being sent comes from the store the
/// SDK put it in, and no request goes out for it.
#[tokio::test(flavor = "multi_thread")]
async fn an_unsent_file_is_read_from_the_accounts_own_store() {
    let mut account = Account::new().await;
    let uri = OwnedMxcUri::from("mxc://send-queue.localhost/txn".to_owned());
    let mut file = sent(MediaSource::Plain(uri), "fox.png");
    file.pending = true;
    assert_eq!(account.fetch(&file).await, Err(NotFetched::Failed));
    assert_eq!(account.view(&file).await, PreviewAnswer::Failed);
    account.stores(&file.source, PIXEL).await;
    account.fetch(&file).await.expect("it is fetched");
    assert!(is_pixel(&account.view(&file).await));
    assert_eq!(account.asked().await, 0);
}

/// Dropping the receiver ends the fetch, and so does the actor's stop.
#[tokio::test(flavor = "multi_thread")]
async fn a_fetch_ends_with_its_asker() {
    let mut account = Account::new().await;
    let slow = ResponseTemplate::new(200)
        .set_body_raw(PIXEL.to_vec(), "application/octet-stream")
        .set_delay(Duration::from_secs(60));
    account.answers("fox", slow).await;
    let key = account.keys.file(sent(plain("fox"), "fox.png"));
    let room = account.keys.room(joined());
    let (done, answer) = oneshot::channel();
    account.downloads.fetch(key, room, done);
    assert_eq!(account.busy.get(), 1);
    drop(answer);
    account.rests().await;

    let (done, answer) = oneshot::channel();
    account.downloads.view(key, room, Palette::PAPER, done);
    account.downloads.stop().await;
    assert!(answer.await.is_err(), "it was answered after the stop");
    assert_eq!(account.busy.get(), 0);
}

/// The file rows of the timeline, once there are `count`.
fn files(rows: Vec<RowFile>) -> Vec<(FileKind, String, Option<u64>, bool)> {
    let shown = |row: RowFile| (row.kind, row.name.to_string(), row.bytes, row.captioned);
    rows.into_iter().map(shown).collect()
}

/// A row says of its file what the event declares.
#[tokio::test(flavor = "multi_thread")]
async fn a_row_names_its_file() {
    let account = Account::new().await;
    account
        .server
        .mock_room_state_encryption()
        .plain()
        .mount()
        .await;
    let room = account.client.get_room(joined()).expect("it is joined");
    let timeline = TimelineBuilder::new(&room).build().await;
    let timeline = timeline.expect("a timeline");
    let event = |id: &str, msgtype: &str, body: &str| -> Raw<AnySyncTimelineEvent> {
        let mut content = json!({
            "msgtype": msgtype,
            "body": body,
            "url": "mxc://example.org/fox",
            "info": { "size": 1234 },
        });
        if msgtype != "m.audio" {
            content["filename"] = json!("fox.bin");
        }
        let event = json!({
            "type": "m.room.message",
            "event_id": id,
            "sender": "@alice:example.org",
            "origin_server_ts": 1_797_152_730_250_u64,
            "content": content,
        });
        Raw::new(&event).expect("it serialises").cast_unchecked()
    };
    let batch = JoinedRoomBuilder::new(joined())
        .add_timeline_event(event("$a:example.org", "m.image", "A fox"))
        .add_timeline_event(event("$b:example.org", "m.video", "fox.bin"))
        .add_timeline_event(event("$c:example.org", "m.audio", "fox.ogg"))
        .add_timeline_event(event("$d:example.org", "m.file", "A fox"))
        .add_timeline_event(event("$e:example.org", "m.text", "A fox"));
    account.server.sync_room(&account.client, batch).await;
    let key = account.keys.room(joined());
    let mut found = Vec::new();
    for _ in 0..200 {
        let items = timeline.items().await;
        let of = |item| {
            let row = row(&account.keys, key, 0, item, None);
            row.source.as_ref().and_then(|source| source.file.clone())
        };
        found = items.iter().filter_map(of).collect();
        if found.len() == 4 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let size = Some(1234);
    let bin = || "fox.bin".to_owned();
    assert_eq!(
        files(found),
        [
            (FileKind::Image, bin(), size, true),
            (FileKind::Video, bin(), size, false),
            (FileKind::Audio, "fox.ogg".to_owned(), size, false),
            (FileKind::File, bin(), size, true),
        ]
    );
}
