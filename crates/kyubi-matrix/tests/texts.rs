// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the text files in messages (`kyubi_matrix::account::texts`,
//! D570) against matrix-sdk's `MatrixMockServer`: the beginning of a small
//! one loads for its card, once, and from the authenticated endpoint; what
//! names no size, is too large, claims to be something else or is held back
//! by the room's settings asks the homeserver for nothing until the user
//! opens it; an encrypted one is decrypted and checked; bytes that are no
//! text are neither shown, kept nor fetched again; and the account's own file
//! that is still being sent is read from its store. Every identifier is
//! synthetic.

use std::io::{Cursor, Read as _};
use std::sync::Arc;
use std::time::Duration;

use kyubi_core::text_file::TextClaim;
use kyubi_matrix::account::actor::{AccountEvent, Busy};
use kyubi_matrix::account::avatars::AuthenticatedMedia;
use kyubi_matrix::account::downloads::{FileKey, SentFile};
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::account::rows::{Keys, row};
use kyubi_matrix::account::texts::{NoText, TextHead, TextWant, Texts};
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
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

use crate::actor_timelines::STEP;
use crate::mock_server::Server;

const KIB: usize = 1024;

fn joined() -> &'static RoomId {
    room_id!("!joined:example.org")
}

/// A settings route that answers `privacy.media.autoload` with `first` once
/// and with `then` after that.
fn settings(first: &'static str, then: &'static str) -> RoomSettingsLookups {
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        let mut autoload = first;
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let answer: Vec<Option<Value>> = lookup
                .keys
                .iter()
                .map(|key| match key.as_str() {
                    "privacy.media.autoload" => Some(json!(autoload)),
                    "privacy.media.autoload_other_servers" => Some(json!(true)),
                    _ => None,
                })
                .collect();
            let _answered = lookup.reply.send(answer);
            autoload = then;
        }
    });
    route
}

/// A homeserver, a client of it that is in the room, and one account's
/// loads of text files.
struct Account {
    server: Server,
    client: Client,
    keys: Keys,
    busy: Busy,
    texts: Texts,
    events: mpsc::UnboundedReceiver<AccountEvent>,
}

impl Account {
    async fn new() -> Self {
        Self::with(settings("joined", "joined")).await
    }

    async fn with(settings: RoomSettingsLookups) -> Self {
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
        let (sender, events) = mpsc::unbounded_channel();
        let texts = Texts::new(
            client.clone(),
            AcctId::new_random(),
            keys.clone(),
            sender,
            busy.clone(),
            Some(settings),
        );
        Self {
            server,
            client,
            keys,
            busy,
            texts,
            events,
        }
    }

    /// The homeserver has `bytes` as the file `id`.
    async fn serves(&self, id: &str, bytes: Vec<u8>) {
        self.serves_after(id, bytes, Duration::ZERO).await;
    }

    /// The same, with an answer that takes `delay` to come.
    async fn serves_after(&self, id: &str, bytes: Vec<u8>, delay: Duration) {
        let path = format!("/_matrix/client/v1/media/download/example.org/{id}");
        let answer = ResponseTemplate::new(200)
            .set_body_raw(bytes, "application/octet-stream")
            .set_delay(delay);
        Mock::given(matchers::path(path))
            .respond_with(answer)
            .mount(self.server.server())
            .await;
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

    fn want(&self, file: &SentFile) -> TextWant {
        TextWant {
            file: self.keys.text_file(file.clone()),
            room: self.keys.room(joined()),
        }
    }

    /// Asks for `file`'s card, and waits for the answer.
    async fn card(&mut self, file: &SentFile) -> Result<TextHead, NoText> {
        let want = self.want(file);
        self.card_of(want).await
    }

    async fn card_of(&mut self, want: TextWant) -> Result<TextHead, NoText> {
        self.texts.load(vec![want]);
        self.answer(want.file).await
    }

    /// The next answer for a card, which is `of`'s.
    async fn answer(&mut self, of: FileKey) -> Result<TextHead, NoText> {
        let next = tokio::time::timeout(Duration::from_secs(20), self.events.recv());
        let next = next.await.expect("an answer comes in time");
        let found = match next {
            Some(AccountEvent::TextPreview { file, answer, .. }) => Some((file, answer)),
            _ => None,
        };
        let (file, answer) = found.expect("nothing else is told");
        assert_eq!(file, of);
        answer
    }

    /// Opens `file` in the viewer, and waits for its text.
    async fn open(&mut self, file: &SentFile) -> Result<String, NoText> {
        let want = self.want(file);
        self.open_of(want).await
    }

    async fn open_of(&mut self, want: TextWant) -> Result<String, NoText> {
        let (done, answer) = oneshot::channel();
        self.texts.view(want.file, want.room, done);
        tokio::time::timeout(Duration::from_secs(20), answer)
            .await
            .expect("an answer comes in time")
            .expect("the fetch runs")
            .map(|text| text.0.to_string())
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
            .filter(|request| request.url.path().contains("/media/"))
            .count()
    }
}

/// A text file at `source` that declares `bytes`.
fn sent(source: MediaSource, bytes: Option<u64>) -> SentFile {
    SentFile {
        source,
        name: "notes.txt".to_owned(),
        bytes,
        pending: false,
        own: false,
        picture: false,
        said: None,
    }
}

fn plain(id: &str) -> MediaSource {
    MediaSource::Plain(OwnedMxcUri::from(format!("mxc://example.org/{id}")))
}

fn head(lines: &str, left: usize) -> TextHead {
    TextHead {
        lines: Arc::from(lines),
        left,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_card_shows_the_first_lines_and_the_viewer_all_of_them() {
    let mut account = Account::new().await;
    let long = "x".repeat(300);
    let text = format!("fox\r\n{long}\n\n4\n5\n6\n7\n8\n9\n10\n11\n12\n");
    account.serves("fox", text.clone().into_bytes()).await;
    let file = sent(plain("fox"), Some(400));
    let cut = "x".repeat(200);
    let shown = head(&format!("fox\n{cut}\n\n4\n5\n6\n7\n8\n9\n10"), 2);
    for _ in 0..2 {
        assert_eq!(account.card(&file).await, Ok(shown.clone()));
        assert_eq!(account.open(&file).await.as_ref(), Ok(&text));
        assert_eq!(account.asked().await, 1, "it is fetched once");
    }
    account.serves("short", b"one\ntwo".to_vec()).await;
    let short = sent(plain("short"), Some(7));
    assert_eq!(account.card(&short).await, Ok(head("one\ntwo", 0)));
    account.serves("empty", Vec::new()).await;
    let empty = sent(plain("empty"), Some(0));
    assert_eq!(account.card(&empty).await, Ok(head("", 0)));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_encrypted_text_is_decrypted_and_checked() {
    let mut account = Account::new().await;
    let source = account.encrypted("notes", b"The fox is in.\n").await;
    let file = sent(source, Some(15));
    assert_eq!(account.card(&file).await, Ok(head("The fox is in.", 0)));
    assert_eq!(account.open(&file).await.as_deref(), Ok("The fox is in.\n"));
    assert_eq!(account.asked().await, 1);
    // The keys of one file and the bytes of another.
    let other = Account::new().await;
    let source = other.encrypted("notes", b"Another fox.\n").await;
    let file = sent(source, Some(13));
    assert_eq!(account.card(&file).await, Err(NoText::Failed));
    assert_eq!(account.open(&file).await, Err(NoText::Failed));
}

/// What does not load by itself asks for nothing until it is opened.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_of_no_known_size_or_a_large_one_loads_when_it_is_opened() {
    let mut account = Account::new().await;
    account.serves("fox", b"fox\n".to_vec()).await;
    for bytes in [None, Some(256 * 1024 + 1)] {
        let file = sent(plain("fox"), bytes);
        assert_eq!(account.card(&file).await, Err(NoText::NotLoaded));
    }
    assert_eq!(account.asked().await, 0);
    let file = sent(plain("fox"), None);
    assert_eq!(account.open(&file).await.as_deref(), Ok("fox\n"));
    // Its size is known now.
    assert_eq!(account.card(&file).await, Ok(head("fox", 0)));
    assert_eq!(account.asked().await, 1);
    let file = sent(plain("fox"), Some(4 * 1024 * 1024 + 1));
    assert_eq!(account.open(&file).await, Err(NoText::TooLarge));
    assert_eq!(account.card(&file).await, Err(NoText::TooLarge));
    assert_eq!(account.asked().await, 1);
}

/// A file that declares less than it is.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_proves_larger_is_not_fetched_again_for_it() {
    let mut account = Account::new().await;
    account.serves("fox", vec![b'x'; 256 * KIB + 1]).await;
    let file = sent(plain("fox"), Some(10));
    for _ in 0..2 {
        assert_eq!(account.card(&file).await, Err(NoText::NotLoaded));
        assert_eq!(account.asked().await, 1);
    }
    let text = account.open(&file).await.expect("it opens");
    assert_eq!(text.len(), 256 * KIB + 1);
    assert_eq!(account.asked().await, 2);

    account.serves("hare", vec![b'x'; 4096 * KIB + 1]).await;
    let file = sent(plain("hare"), Some(10));
    for _ in 0..2 {
        assert_eq!(account.open(&file).await, Err(NoText::TooLarge));
        assert_eq!(account.card(&file).await, Err(NoText::TooLarge));
        assert_eq!(account.asked().await, 3);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn bytes_that_are_no_text_are_refused_once() {
    let mut account = Account::new().await;
    let none: [&[u8]; 5] = [
        b"MZ\0\0",
        b"\xff\xfeM",
        b"fox\xc3",
        b"\xff\xfe\x00\xd8",
        b"\xfe\xff\0\0",
    ];
    for (i, bytes) in none.into_iter().enumerate() {
        let id = format!("fox{i}");
        account.serves(&id, bytes.to_vec()).await;
        let file = sent(plain(&id), Some(4));
        assert_eq!(account.card(&file).await, Err(NoText::NotText), "{i}");
        assert_eq!(account.open(&file).await, Err(NoText::NotText), "{i}");
        assert_eq!(account.asked().await, i + 1);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_text_with_a_byte_order_mark_is_read_by_it() {
    let mut account = Account::new().await;
    let unit = |of: fn(u16) -> [u8; 2]| {
        let units = "\u{feff}狐 🦊\n".encode_utf16();
        units.flat_map(of).collect::<Vec<u8>>()
    };
    let bodies = [
        "\u{feff}狐 🦊\n".as_bytes().to_vec(),
        unit(u16::to_le_bytes),
        unit(u16::to_be_bytes),
    ];
    for (i, body) in bodies.into_iter().enumerate() {
        let id = format!("fox{i}");
        account.serves(&id, body).await;
        let file = sent(plain(&id), Some(12));
        assert_eq!(account.open(&file).await.as_deref(), Ok("狐 🦊\n"), "{i}");
    }
}

/// A file that does not claim to be text is never asked for here.
#[tokio::test(flavor = "multi_thread")]
async fn another_file_is_not_looked_at() {
    let mut account = Account::new().await;
    account.serves("fox", b"fox\n".to_vec()).await;
    let file = sent(plain("fox"), Some(4));
    let claimed = account.want(&file);
    let want = TextWant {
        file: account.keys.file(file),
        room: claimed.room,
    };
    assert_ne!(want.file, claimed.file);
    assert_eq!(account.card_of(want).await, Err(NoText::NotText));
    assert_eq!(account.open_of(want).await, Err(NoText::NotText));
    assert_eq!(account.asked().await, 0);
    // The same file in an event that claims it to be text.
    assert_eq!(account.open_of(claimed).await.as_deref(), Ok("fox\n"));
}

/// The room's settings hold a card back, also one that the store has, and
/// opening the file is the user's own wish.
#[tokio::test(flavor = "multi_thread")]
async fn the_rooms_settings_hold_back_a_card_and_not_the_viewer() {
    let mut account = Account::with(settings("never", "never")).await;
    account.serves("fox", b"fox\n".to_vec()).await;
    let file = sent(plain("fox"), Some(4));
    assert_eq!(account.card(&file).await, Err(NoText::Held));
    assert_eq!(account.asked().await, 0);
    assert_eq!(account.open(&file).await.as_deref(), Ok("fox\n"));
    assert_eq!(account.card(&file).await, Err(NoText::Held));
    assert_eq!(account.asked().await, 1);
}

/// The settings are read again after a request's random wait.
#[tokio::test(flavor = "multi_thread")]
async fn a_card_that_waits_is_decided_again_before_its_request() {
    let mut account = Account::with(settings("joined", "never")).await;
    account.serves("fox", b"fox\n".to_vec()).await;
    let file = sent(plain("fox"), Some(4));
    assert_eq!(account.card(&file).await, Err(NoText::Held));
    assert_eq!(account.asked().await, 0);
}

/// Two asks for one card have one answer.
#[tokio::test(flavor = "multi_thread")]
async fn a_card_on_its_way_is_not_asked_for_twice() {
    let mut account = Account::new().await;
    account.serves("fox", b"fox\n".to_vec()).await;
    let want = account.want(&sent(plain("fox"), Some(4)));
    account.texts.load(vec![want, want]);
    account.texts.load(vec![want]);
    assert_eq!(account.answer(want.file).await, Ok(head("fox", 0)));
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert!(account.events.is_empty(), "one answer");
    assert_eq!(account.asked().await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unsent_file_is_read_from_the_accounts_own_store() {
    let mut account = Account::new().await;
    let uri = OwnedMxcUri::from("mxc://send-queue.localhost/txn".to_owned());
    let mut file = sent(MediaSource::Plain(uri), Some(4));
    file.pending = true;
    assert_eq!(account.card(&file).await, Err(NoText::Failed));
    account.stores(&file.source, b"fox\n").await;
    assert_eq!(account.card(&file).await, Ok(head("fox", 0)));
    assert_eq!(account.open(&file).await.as_deref(), Ok("fox\n"));
    assert_eq!(account.asked().await, 0);
}

/// Nothing goes out after the actor's stop, and a viewer that closes ends its
/// fetch.
#[tokio::test(flavor = "multi_thread")]
async fn loads_end_with_the_account_and_with_their_asker() {
    // Longer than the test may take: only its asker's leaving ends the load.
    const HELD_BACK: Duration = Duration::from_secs(600);
    let mut account = Account::new().await;
    account
        .serves_after("fox", b"fox\n".to_vec(), HELD_BACK)
        .await;
    let want = account.want(&sent(plain("fox"), Some(4)));
    let (done, answer) = oneshot::channel();
    account.texts.view(want.file, want.room, done);
    tokio::time::timeout(STEP, async {
        while account.asked().await == 0 {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("the file is asked for");
    assert_eq!(account.busy.get(), 1);
    drop(answer);
    tokio::time::timeout(STEP, async {
        while account.busy.get() != 0 {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("the load ends");
    let before = account.asked().await;
    let other = account.want(&sent(plain("hare"), Some(4)));
    account.texts.load(vec![other]);
    account.texts.stop().await;
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert_eq!(account.asked().await, before);
}

/// A row says what its file claims to be, and only an `m.file` claims to be
/// text.
#[tokio::test(flavor = "multi_thread")]
async fn a_row_says_whether_its_file_claims_to_be_text() {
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
    let cases = [
        ("m.file", "fox.rs", None, TextClaim::Text),
        ("m.file", "README.md", None, TextClaim::Markdown),
        ("m.file", "fox", Some("text/plain"), TextClaim::Text),
        (
            "m.file",
            "fox.pdf",
            Some("application/pdf"),
            TextClaim::Nothing,
        ),
        ("m.image", "fox.txt", Some("text/plain"), TextClaim::Nothing),
    ];
    let mut batch = JoinedRoomBuilder::new(joined());
    for (i, (msgtype, name, mimetype, _)) in cases.iter().enumerate() {
        let mut info = json!({ "size": 4 });
        if let Some(mimetype) = mimetype {
            info["mimetype"] = json!(mimetype);
        }
        let event = json!({
            "type": "m.room.message",
            "event_id": format!("${i}:example.org"),
            "sender": "@alice:example.org",
            "origin_server_ts": 1_797_152_730_250_u64,
            "content": {
                "msgtype": msgtype,
                "body": name,
                "url": "mxc://example.org/fox",
                "info": info,
            },
        });
        let event: Raw<AnySyncTimelineEvent> =
            Raw::new(&event).expect("it serialises").cast_unchecked();
        batch = batch.add_timeline_event(event);
    }
    account.server.sync_room(&account.client, batch).await;
    let key = account.keys.room(joined());
    let mut found = Vec::new();
    for _ in 0..200 {
        let items = timeline.items().await;
        let of = |item| {
            let row = row(&account.keys, key, 0, item, None);
            let file = row.source.as_ref()?.file.clone()?;
            Some((file.name.to_string(), file.text))
        };
        found = items.iter().filter_map(of).collect();
        if found.len() == cases.len() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(found.len(), cases.len());
    for ((name, claim), (_, sent_as, _, expected)) in found.iter().zip(&cases) {
        assert_eq!(name, sent_as);
        assert!(claim == expected, "{name}");
    }
}
