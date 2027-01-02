// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the image previews (`kyubi_matrix::account::previews`, D190)
//! against matrix-sdk's `MatrixMockServer`: a plain image's preview is the
//! homeserver's thumbnail, from the authenticated endpoint, once; an
//! encrypted image's is the file or the sender's encrypted thumbnail,
//! decrypted; what the media settings hold back, and what is declared too
//! large, asks the homeserver for nothing until the user clicks; a file that
//! proves larger than allowed is neither kept nor fetched again unasked; and
//! an image still being sent is read from the account's own store. Every
//! identifier is synthetic.

use std::io::{Cursor, Read as _};
use std::sync::Arc;
use std::time::Duration;

use kyubi_core::animation::{ImageKind, MoveFacts, PicturePart};
use kyubi_core::attachment::{Naming, Unstrippable, Upload, UploadDest, attachment_permit};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::text_file::TextClaim;
use kyubi_decoder::Palette;
use kyubi_decoder::film::{Answer, Which};
use kyubi_matrix::account::actor::AccountEvent;
use kyubi_matrix::account::attachments::{self, RoomAttachments};
use kyubi_matrix::account::avatars::AuthenticatedMedia;
use kyubi_matrix::account::drawings::{CodeText, CodeWant, DrawnFor};
use kyubi_matrix::account::pictures::Pictures;
use kyubi_matrix::account::previews::{
    PlayAnswer, PlayWant, PreviewAnswer, PreviewFiles, PreviewKey, PreviewWant, Previews,
};
use kyubi_matrix::account::room_settings::{LookupFor, RoomSettingsLookups};
use kyubi_matrix::account::rows::{Keys, RowImage, row};
use kyubi_matrix::account::send_as::{SendAs, SendChecks};
use kyubi_matrix::storage::AcctId;
use kyubi_media::Prepared;
use matrix_sdk::Client;
use matrix_sdk::media::{MediaFormat, MediaRequestParameters};
use matrix_sdk::ruma::api::MatrixVersion;
use matrix_sdk::ruma::events::room::MediaSource;
use matrix_sdk::ruma::events::{AnySyncTimelineEvent, Mentions};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedMxcUri, RoomId, room_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate, matchers};
use matrix_sdk_base::crypto::AttachmentEncryptor;
use matrix_sdk_base::media::store::IgnoreMediaRetentionPolicy;
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_ui::timeline::{Timeline, TimelineBuilder};
use serde_json::{Value, json};
use tokio::sync::mpsc;

const MIB: u64 = 1024 * 1024;

/// A PNG of one pixel.
const PIXEL: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x68, 0x70, 0x50, 0x00,
    0x00, 0x02, 0x24, 0x00, 0xe1, 0xab, 0x59, 0x62, 0x27, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];

const THUMBNAILS: &str = "/_matrix/client/v1/media/thumbnail/example.org";
const DOWNLOADS: &str = "/_matrix/client/v1/media/download/example.org";

/// Where the homeserver has the file `id` of `origin`.
fn download(origin: &str, id: &str) -> String {
    format!("/_matrix/client/v1/media/download/{origin}/{id}")
}

/// The room every image is in.
fn joined() -> &'static RoomId {
    room_id!("!joined:example.org")
}

/// A settings route that answers `privacy.media.autoload` with `autoload` the
/// first time and with `then` after that, and whether other servers' media
/// may load.
pub(crate) fn settings(
    mut autoload: &'static str,
    then: &'static str,
    other_servers: bool,
) -> RoomSettingsLookups {
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let answer: Vec<Option<Value>> = lookup
                .keys
                .iter()
                .map(|key| match key.as_str() {
                    "privacy.media.autoload" => Some(json!(autoload)),
                    "privacy.media.autoload_other_servers" => Some(json!(other_servers)),
                    _ => None,
                })
                .collect();
            let _answered = lookup.reply.send(answer);
            autoload = then;
        }
    });
    route
}

/// A settings route of a room whose media loads, and whose limits are `first`
/// when they are first asked for and `then` after that: what loads by itself
/// and what loads at all, in megabytes.
fn limited(first: [u32; 2], then: [u32; 2]) -> RoomSettingsLookups {
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        let mut now = first;
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let answer: Vec<Option<Value>> = lookup
                .keys
                .iter()
                .map(|key| match key.as_str() {
                    "privacy.media.autoload" => Some(json!("joined")),
                    "privacy.media.autoload_other_servers" => Some(json!(true)),
                    "messages.media_limits.auto_mb" => Some(json!(now[0])),
                    "messages.media_limits.largest_mb" => Some(json!(now[1])),
                    _ => None,
                })
                .collect();
            let _answered = lookup.reply.send(answer);
            now = then;
        }
    });
    route
}

/// A homeserver, a client of it that is in the room, and one account's
/// preview loads.
struct Account {
    server: MatrixMockServer,
    client: Client,
    keys: Keys,
    previews: Previews,
    events: mpsc::UnboundedReceiver<AccountEvent>,
}

impl Account {
    /// With `privacy.media.autoload` at `autoload`.
    async fn new(autoload: &'static str) -> Self {
        Self::with(settings(autoload, autoload, true)).await
    }

    /// With `settings`.
    async fn with(settings: RoomSettingsLookups) -> Self {
        let server = MatrixMockServer::new().await;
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
        let (sender, events) = mpsc::unbounded_channel();
        let previews = Previews::new(
            client.clone(),
            AcctId::new_random(),
            keys.clone(),
            sender,
            Some(settings),
            Pictures::new(kyubi_decoder::Decoder::in_process()),
        );
        Self {
            server,
            client,
            keys,
            previews,
            events,
        }
    }

    /// The homeserver answers `path` with `bytes`.
    async fn serves(&self, path: String, bytes: Vec<u8>) {
        Mock::given(matchers::path(path))
            .respond_with(
                ResponseTemplate::new(200).set_body_raw(bytes, "application/octet-stream"),
            )
            .mount(self.server.server())
            .await;
    }

    /// Puts `plain`, encrypted, on the homeserver as `id`.
    async fn encrypted(&self, id: &str, plain: &[u8]) -> MediaSource {
        self.encrypted_of("example.org", id, plain).await
    }

    /// Puts `plain`, encrypted, on the homeserver as the file `id` of
    /// `origin`.
    async fn encrypted_of(&self, origin: &str, id: &str, plain: &[u8]) -> MediaSource {
        let mut reader = Cursor::new(plain);
        let mut encryptor = AttachmentEncryptor::new(&mut reader);
        let mut content = Vec::new();
        encryptor.read_to_end(&mut content).expect("it encrypts");
        let mut file = serde_json::to_value(encryptor.finish()).expect("the keys serialise");
        file["url"] = json!(format!("mxc://{origin}/{id}"));
        self.serves(download(origin, id), content).await;
        MediaSource::Encrypted(serde_json::from_value(file).expect("a file"))
    }

    /// Asks for the preview of `files`, and waits for its answer.
    async fn load(&mut self, files: &PreviewFiles, clicked: bool) -> PreviewAnswer {
        self.load_key(self.keys.preview(files.clone()), clicked)
            .await
    }

    /// Asks for `preview`, and waits for its answer.
    async fn load_key(&mut self, preview: PreviewKey, clicked: bool) -> PreviewAnswer {
        let want = self.want(preview, clicked);
        self.previews.load(vec![want]);
        self.answer(want).await
    }

    /// Asks for the drawing of the code `text`, and waits for its answer.
    async fn draw(&mut self, text: &str, clicked: bool) -> PreviewAnswer {
        let want = self.want(PreviewKey::of_code(text), clicked);
        let code = CodeWant {
            want,
            text: CodeText(text.into()),
            pooled: None,
        };
        self.previews.draw(vec![code]);
        self.answer(want).await
    }

    fn want(&self, preview: PreviewKey, clicked: bool) -> PreviewWant {
        PreviewWant {
            preview,
            room: self.keys.room(joined()),
            clicked,
            shown: false,
            palette: Palette::PAPER,
        }
    }

    /// Waits for the answer to `want`.
    async fn answer(&mut self, want: PreviewWant) -> PreviewAnswer {
        let event = tokio::time::timeout(Duration::from_secs(20), self.events.recv())
            .await
            .expect("an answer comes in time")
            .expect("the loads run");
        let (of, shown, answer) = match event {
            AccountEvent::Preview {
                preview,
                room,
                answer,
            } => Some((preview, room, answer)),
            _ => None,
        }
        .expect("a preview's answer");
        assert_eq!((of, shown), (want.preview, want.room));
        answer
    }

    /// The paths of the media the homeserver was asked for so far.
    async fn asked(&self) -> Vec<String> {
        self.server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .map(|request| request.url.path().to_owned())
            .filter(|path| path.contains("/media/thumbnail/") || path.contains("/media/download/"))
            .collect()
    }
}

/// An image of `source` and nothing else declared.
fn bare(source: MediaSource) -> PreviewFiles {
    PreviewFiles {
        image: source,
        bytes: None,
        thumbnail: None,
        thumbnail_bytes: None,
        pending: false,
        drawing: None,
        small: false,
    }
}

fn plain(id: &str) -> MediaSource {
    MediaSource::Plain(OwnedMxcUri::from(format!("mxc://example.org/{id}")))
}

/// Whether `answer` is the one pixel.
fn is_pixel(answer: &PreviewAnswer) -> bool {
    matches!(answer, PreviewAnswer::Loaded(p) if (p.width, p.height, p.rgba.len()) == (1, 1, 4))
}

/// `PIXEL` with zeros after its end, which a decoder ignores, `len` bytes
/// in all.
fn padded(len: u64) -> Vec<u8> {
    let mut bytes = PIXEL.to_vec();
    bytes.resize(usize::try_from(len).expect("it fits"), 0);
    bytes
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plain_image_is_shown_by_the_homeservers_thumbnail_once() {
    let mut account = Account::new("joined").await;
    let path = format!("{THUMBNAILS}/fox");
    account.serves(path.clone(), PIXEL.to_vec()).await;
    let mut files = bare(plain("fox"));
    files.bytes = Some(100 * MIB);
    files.thumbnail = Some(plain("small"));
    assert!(is_pixel(&account.load(&files, false).await));
    assert_eq!(account.asked().await, std::slice::from_ref(&path));
    // From the account's own cache the next time.
    assert!(is_pixel(&account.load(&files, false).await));
    assert_eq!(account.asked().await, [path]);
    // The size asked for says nothing of the window.
    let requests = account.server.server().received_requests().await;
    let query = requests
        .unwrap_or_default()
        .iter()
        .find(|request| request.url.path().contains("/thumbnail/"))
        .and_then(|request| request.url.query().map(str::to_owned))
        .unwrap_or_default();
    for part in ["width=800", "height=600", "method=scale", "animated=false"] {
        assert!(query.contains(part), "{part} in {query}");
    }
}

/// A small SVG that names its own size, by which it is shown (D932).
const SVG: &str = "\u{feff}<?xml version=\"1.0\"?>\n\
    <svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"12\">\
    <rect width=\"24\" height=\"12\" fill=\"red\"/></svg>";

/// Whether `answer` is `SVG`, drawn.
fn is_drawn(answer: &PreviewAnswer) -> bool {
    matches!(answer, PreviewAnswer::Drawn(p, shown)
        if (p.width, p.height) == (48, 24)
            && p.rgba.starts_with(&[255, 0, 0, 255])
            && shown.place.is_some_and(|place| (place.width, place.height) == (24, 12)))
}

/// A drawing is fetched itself, encrypted or not and whatever thumbnail there
/// is (D931), and kept.
#[tokio::test(flavor = "multi_thread")]
async fn a_drawing_is_fetched_itself_and_drawn() {
    let mut account = Account::new("joined").await;
    account.serves(format!("{DOWNLOADS}/fox"), SVG.into()).await;
    let mut files = bare(plain("fox"));
    files.drawing = Some(DrawnFor::Message { declared: None });
    files.thumbnail = Some(plain("small"));
    for _ in 0..2 {
        assert!(is_drawn(&account.load(&files, false).await));
        assert_eq!(account.asked().await, [format!("{DOWNLOADS}/fox")]);
    }

    let mut account = Account::new("joined").await;
    files.image = account.encrypted("photo", SVG.as_bytes()).await;
    files.thumbnail = Some(account.encrypted("small", PIXEL).await);
    files.thumbnail_bytes = Some(1000);
    assert!(is_drawn(&account.load(&files, false).await));
    assert_eq!(account.asked().await, [format!("{DOWNLOADS}/photo")]);

    // What declares a drawing and is a picture is shown as one.
    files.image = account.encrypted("other", PIXEL).await;
    assert!(is_pixel(&account.load(&files, false).await));
}

/// A code block is drawn where the room's media loads by itself, whoever's
/// server it came from, and else once the user asks (D932). Nothing goes out
/// for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_code_block_is_drawn_as_the_rooms_media_loads() {
    let mut open = Account::with(settings("joined", "joined", false)).await;
    assert!(is_drawn(&open.draw(SVG, false).await));
    let mut held = Account::new("never").await;
    assert_eq!(held.draw(SVG, false).await, PreviewAnswer::Held);
    assert!(is_drawn(&held.draw(SVG, true).await));
    for account in [&open, &held] {
        assert_eq!(account.asked().await, Vec::<String>::new());
    }
}

/// Code that is no SVG is refused, and only the user has it tried again.
#[tokio::test(flavor = "multi_thread")]
async fn code_that_is_not_drawn_is_refused() {
    let mut account = Account::new("joined").await;
    for clicked in [false, false, true] {
        let answer = account.draw("<svg", clicked).await;
        assert_eq!(answer, PreviewAnswer::Refused);
    }
}

/// While no decoding process starts, a code block is asked for again a few
/// times, and then its code is shown: no refusal, since that says nothing of
/// it (section 153). Once its message is gone nothing waits for it (D46).
#[tokio::test]
async fn code_waits_for_a_process() {
    let mut account = Account::new("joined").await;
    let gone = Pictures::new(kyubi_decoder::Decoder::default());
    let (sender, mut events) = mpsc::unbounded_channel();
    account.previews = Previews::new(
        account.client.clone(),
        AcctId::new_random(),
        account.keys.clone(),
        sender,
        Some(settings("joined", "joined", true)),
        gone,
    );
    let message: Arc<str> = Arc::from("the message");
    let code = CodeWant {
        want: account.want(PreviewKey::of_code(SVG), false),
        text: CodeText(SVG.into()),
        pooled: Some(Arc::downgrade(&message)),
    };
    let from = tokio::time::Instant::now();
    account.previews.draw(vec![code.clone()]);
    let event = events.recv().await;
    let answer = |event| match event {
        Some(AccountEvent::Preview { answer, .. }) => Some(answer),
        _ => None,
    };
    assert_eq!(answer(event), Some(PreviewAnswer::Failed));
    let waited = from.elapsed().as_secs();
    assert!((7..12).contains(&waited), "{waited} s");
    drop(message);
    let from = tokio::time::Instant::now();
    account.previews.draw(vec![code]);
    assert_eq!(answer(events.recv().await), Some(PreviewAnswer::Failed));
    assert!(from.elapsed().as_secs() < 7);
}

/// A drawing that is shown already is drawn in other colours from the file
/// the account has kept, also where the room's media waits for a click, and
/// is never fetched for it (D933).
#[tokio::test(flavor = "multi_thread")]
async fn new_colours_come_from_the_file_that_was_kept() {
    let mut account = Account::new("never").await;
    account.serves(format!("{DOWNLOADS}/fox"), SVG.into()).await;
    let mut files = bare(plain("fox"));
    files.drawing = Some(DrawnFor::Message { declared: None });
    let key = account.keys.preview(files.clone());
    let dark = Palette {
        dark: true,
        ..Palette::PAPER
    };
    let again = PreviewWant {
        shown: true,
        palette: dark,
        ..account.want(key, false)
    };
    account.previews.load(vec![again]);
    assert_eq!(account.answer(again).await, PreviewAnswer::Held);
    assert_eq!(account.asked().await, Vec::<String>::new());
    assert!(is_drawn(&account.load(&files, true).await));
    assert_eq!(account.asked().await.len(), 1);
    account.previews.load(vec![again]);
    let PreviewAnswer::Drawn(_, shown) = account.answer(again).await else {
        panic!("it is drawn");
    };
    assert!(shown.palette.dark, "it says in which colours");
    assert_eq!(account.asked().await.len(), 1);
}

/// The settings hold a drawing back as any picture, and one over 1 MiB is too
/// large, clicked or not: declared so, it is not fetched at all.
#[tokio::test(flavor = "multi_thread")]
async fn a_large_drawing_is_too_large_clicked_or_not() {
    let mut account = Account::new("never").await;
    let mut large = SVG.as_bytes().to_vec();
    large.resize(1_048_577, b' ');
    account.serves(format!("{DOWNLOADS}/fox"), large).await;
    let mut files = bare(plain("fox"));
    files.drawing = Some(DrawnFor::Message { declared: None });
    assert_eq!(account.load(&files, false).await, PreviewAnswer::Held);
    assert_eq!(account.asked().await, Vec::<String>::new());
    for _ in 0..2 {
        assert_eq!(account.load(&files, true).await, PreviewAnswer::TooLarge);
        assert_eq!(account.asked().await.len(), 1);
    }
    files.bytes = Some(1_048_577);
    assert_eq!(account.load(&files, true).await, PreviewAnswer::TooLarge);
    assert_eq!(account.asked().await.len(), 1);
}

/// What a homeserver sends as its thumbnail is never drawn, so no avatar,
/// custom emoji or pack's picture is (D931).
#[tokio::test(flavor = "multi_thread")]
async fn a_homeservers_thumbnail_is_never_drawn() {
    let mut account = Account::new("joined").await;
    account
        .serves(format!("{THUMBNAILS}/fox"), SVG.into())
        .await;
    for small in [false, true] {
        let files = PreviewFiles {
            small,
            ..bare(plain("fox"))
        };
        assert_eq!(account.load(&files, false).await, PreviewAnswer::Refused);
    }
}

/// A custom emoji is drawn as high as a line, and asks for no more (D510).
/// The settings hold it back as they do an image.
#[tokio::test(flavor = "multi_thread")]
async fn a_small_picture_asks_for_the_small_thumbnail() {
    let small = PreviewFiles {
        small: true,
        ..bare(plain("fox"))
    };
    let mut account = Account::new("never").await;
    assert_eq!(account.load(&small, false).await, PreviewAnswer::Held);
    assert_eq!(account.asked().await, Vec::<String>::new());

    let mut account = Account::new("joined").await;
    let path = format!("{THUMBNAILS}/fox");
    account.serves(path, PIXEL.to_vec()).await;
    assert!(is_pixel(&account.load(&small, false).await));
    let requests = account.server.server().received_requests().await;
    let requests = requests.unwrap_or_default();
    let mut queries = requests.iter().filter_map(|request| request.url.query());
    let asked = queries.any(|query| query.contains("width=320") && query.contains("height=240"));
    assert!(asked, "the small one");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_preview_the_settings_hold_back_loads_on_a_click() {
    let mut account = Account::new("never").await;
    let path = format!("{THUMBNAILS}/fox");
    account.serves(path.clone(), PIXEL.to_vec()).await;
    let files = bare(plain("fox"));
    assert_eq!(account.load(&files, false).await, PreviewAnswer::Held);
    assert_eq!(account.asked().await, Vec::<String>::new());
    assert!(is_pixel(&account.load(&files, true).await));
    assert_eq!(account.asked().await, [path]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_encrypted_image_is_shown_by_its_encrypted_thumbnail() {
    let mut account = Account::new("joined").await;
    let mut files = bare(account.encrypted("photo", PIXEL).await);
    // Undeclared, the image itself is fetched and measured after.
    assert!(is_pixel(&account.load(&files, false).await));
    assert_eq!(account.asked().await, [format!("{DOWNLOADS}/photo")]);

    // An unencrypted thumbnail of an encrypted image counts for nothing.
    let mut account = Account::new("joined").await;
    files.image = account.encrypted("photo", PIXEL).await;
    files.thumbnail = Some(plain("small"));
    assert!(is_pixel(&account.load(&files, false).await));
    assert_eq!(account.asked().await, [format!("{DOWNLOADS}/photo")]);

    let mut account = Account::new("joined").await;
    files.image = account.encrypted("photo", PIXEL).await;
    files.thumbnail = Some(account.encrypted("small", PIXEL).await);
    files.thumbnail_bytes = Some(1000);
    assert!(is_pixel(&account.load(&files, false).await));
    assert_eq!(account.asked().await, [format!("{DOWNLOADS}/small")]);
}

/// A small one that is encrypted, as a button's may be (D923), is no
/// thumbnail of the homeserver's: the file itself is, unless it says that it
/// is large.
#[tokio::test(flavor = "multi_thread")]
async fn a_small_encrypted_picture_is_its_file() {
    let mut account = Account::new("joined").await;
    let mut files = bare(account.encrypted("icon", PIXEL).await);
    files.small = true;
    files.bytes = Some(65 * MIB);
    assert_eq!(account.load(&files, false).await, PreviewAnswer::TooLarge);
    assert_eq!(account.asked().await, Vec::<String>::new());
    files.bytes = Some(1000);
    assert!(is_pixel(&account.load(&files, false).await));
    assert_eq!(account.asked().await, [format!("{DOWNLOADS}/icon")]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_large_encrypted_image_waits_for_a_click_or_is_never_fetched() {
    let mut account = Account::new("joined").await;
    let mut files = bare(account.encrypted("photo", PIXEL).await);
    files.bytes = Some(65 * MIB);
    for clicked in [false, true] {
        assert_eq!(account.load(&files, clicked).await, PreviewAnswer::TooLarge);
    }
    files.bytes = Some(9 * MIB);
    assert_eq!(account.load(&files, false).await, PreviewAnswer::Held);
    assert_eq!(account.asked().await, Vec::<String>::new());
    assert!(is_pixel(&account.load(&files, true).await));
}

/// The limits are the room's own, for what an event says of a file and for
/// what the file proves to be (D1202).
#[tokio::test(flavor = "multi_thread")]
async fn the_limits_of_the_room_count() {
    let mut account = Account::with(limited([1, 2], [1, 2])).await;
    let mut files = bare(account.encrypted("photo", PIXEL).await);
    files.bytes = Some(2 * MIB + 1);
    assert_eq!(account.load(&files, true).await, PreviewAnswer::TooLarge);
    files.bytes = Some(MIB + 1);
    assert_eq!(account.load(&files, false).await, PreviewAnswer::Held);
    assert_eq!(account.asked().await, Vec::<String>::new());
    assert!(is_pixel(&account.load(&files, true).await));

    let hidden = bare(account.encrypted("hidden", &padded(MIB + 1)).await);
    assert_eq!(account.load(&hidden, false).await, PreviewAnswer::Held);
    let huge = bare(account.encrypted("huge", &padded(2 * MIB + 1)).await);
    assert_eq!(account.load(&huge, true).await, PreviewAnswer::TooLarge);

    let mut account = Account::with(limited([16, 64], [16, 64])).await;
    let mut files = bare(account.encrypted("photo", PIXEL).await);
    files.bytes = Some(9 * MIB);
    assert!(is_pixel(&account.load(&files, false).await));
}

/// A preview that waited for its turn goes by the limits as they are then.
#[tokio::test(flavor = "multi_thread")]
async fn limits_lowered_while_a_preview_waits_count() {
    let mut account = Account::with(limited([8, 64], [1, 64])).await;
    let mut files = bare(account.encrypted("photo", PIXEL).await);
    files.bytes = Some(2 * MIB);
    assert_eq!(account.load(&files, false).await, PreviewAnswer::Held);
    assert_eq!(account.asked().await, Vec::<String>::new());
}

/// A thumbnail over 8 MiB waits for a click, which fetches it and never the
/// larger image.
#[tokio::test(flavor = "multi_thread")]
async fn a_large_thumbnail_comes_first_on_a_click() {
    for image in [Some(60 * MIB), Some(100 * MIB), None] {
        let mut account = Account::new("joined").await;
        let mut files = bare(account.encrypted("photo", PIXEL).await);
        files.bytes = image;
        files.thumbnail = Some(account.encrypted("small", &padded(8 * MIB + 1)).await);
        files.thumbnail_bytes = Some(8 * MIB + 1);
        assert_eq!(account.load(&files, false).await, PreviewAnswer::Held);
        assert_eq!(account.asked().await, Vec::<String>::new());
        assert!(is_pixel(&account.load(&files, true).await));
        assert_eq!(account.asked().await, [format!("{DOWNLOADS}/small")]);
    }
}

/// So does one whose size the event does not say, once it was measured: it
/// is not fetched again unasked.
#[tokio::test(flavor = "multi_thread")]
async fn a_thumbnail_that_proves_large_is_not_fetched_again_unasked() {
    let mut account = Account::new("joined").await;
    let mut files = bare(account.encrypted("photo", PIXEL).await);
    files.bytes = Some(60 * MIB);
    files.thumbnail = Some(account.encrypted("small", &padded(8 * MIB + 1)).await);
    for _ in 0..2 {
        assert_eq!(account.load(&files, false).await, PreviewAnswer::Held);
        assert_eq!(account.asked().await, [format!("{DOWNLOADS}/small")]);
    }
    assert!(is_pixel(&account.load(&files, true).await));
    assert_eq!(
        account.asked().await,
        [format!("{DOWNLOADS}/small"), format!("{DOWNLOADS}/small")]
    );
}

/// A sender who declares no size, or a false one, makes the account fetch
/// the file once; it is not kept, and not fetched again until the user
/// clicks.
#[tokio::test(flavor = "multi_thread")]
async fn an_image_that_proves_too_large_is_not_fetched_again_unasked() {
    let mut account = Account::new("joined").await;
    let mut files = bare(account.encrypted("photo", &padded(8 * MIB + 1)).await);
    files.bytes = Some(1000);
    for _ in 0..2 {
        assert_eq!(account.load(&files, false).await, PreviewAnswer::Held);
        assert_eq!(account.asked().await.len(), 1);
    }
    assert!(is_pixel(&account.load(&files, true).await));
    assert_eq!(account.asked().await.len(), 2, "it was not kept");
    // Kept now, and still over what loads by itself.
    assert_eq!(account.load(&files, false).await, PreviewAnswer::Held);
    assert_eq!(account.asked().await.len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thumbnail_that_proves_too_large_is_refused() {
    let mut account = Account::new("joined").await;
    account
        .serves(format!("{THUMBNAILS}/fox"), padded(8 * MIB + 1))
        .await;
    let files = bare(plain("fox"));
    for clicked in [false, true] {
        assert_eq!(account.load(&files, clicked).await, PreviewAnswer::TooLarge);
    }
}

/// The account's own image that is still being sent comes from the store
/// the SDK put it in, whatever the settings say; an event that only names
/// the same place is held back as any other.
#[tokio::test(flavor = "multi_thread")]
async fn an_unsent_image_is_read_from_the_accounts_own_store() {
    let mut account = Account::new("never").await;
    let uri = OwnedMxcUri::from("mxc://send-queue.localhost/txn".to_owned());
    let mut files = bare(MediaSource::Plain(uri));
    files.pending = true;
    assert_eq!(account.load(&files, false).await, PreviewAnswer::Failed);
    let request = MediaRequestParameters {
        source: files.image.clone(),
        format: MediaFormat::File,
    };
    account
        .client
        .media_store()
        .lock()
        .await
        .expect("the store opens")
        .add_media_content(&request, PIXEL.to_vec(), IgnoreMediaRetentionPolicy::Yes)
        .await
        .expect("it is kept");
    assert!(is_pixel(&account.load(&files, false).await));
    files.pending = false;
    assert_eq!(account.load(&files, false).await, PreviewAnswer::Held);
    assert_eq!(account.asked().await, Vec::<String>::new());
}

/// Another server's media waits where the settings say so, by the server of
/// the file that would be fetched, not of the image it stands for.
#[tokio::test(flavor = "multi_thread")]
async fn the_server_of_the_fetched_file_counts() {
    let mut account = Account::with(settings("joined", "joined", false)).await;
    let server = account.client.user_id().expect("it is logged in");
    let server = server.server_name().as_str().to_owned();
    let own = account.encrypted_of(&server, "own", PIXEL).await;
    let theirs = account
        .encrypted_of("other.example.net", "theirs", PIXEL)
        .await;
    let mut files = bare(own.clone());
    files.thumbnail = Some(theirs.clone());
    assert_eq!(account.load(&files, false).await, PreviewAnswer::Held);
    assert_eq!(account.asked().await, Vec::<String>::new());
    files.image = theirs;
    files.thumbnail = Some(own);
    assert!(is_pixel(&account.load(&files, false).await));
    assert_eq!(account.asked().await, [download(&server, "own")]);
}

/// The settings are read again after the wait, just before the request.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_that_waits_is_decided_again_before_it_goes_out() {
    let mut account = Account::with(settings("joined", "never", true)).await;
    account
        .serves(format!("{THUMBNAILS}/fox"), PIXEL.to_vec())
        .await;
    assert_eq!(
        account.load(&bare(plain("fox")), false).await,
        PreviewAnswer::Held
    );
    assert_eq!(account.asked().await, Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn no_request_goes_out_after_a_stop() {
    let mut account = Account::new("joined").await;
    let room = account.keys.room(joined());
    let wants = ["a", "b", "c", "d", "e", "f", "g", "h"].map(|id| PreviewWant {
        preview: account.keys.preview(bare(plain(id))),
        room,
        clicked: false,
        shown: false,
        palette: Palette::PAPER,
    });
    account.previews.load(wants.to_vec());
    account.previews.stop().await;
    let before = account.asked().await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(account.asked().await, before);
    // What was ended counts as on its way no longer.
    account
        .serves(format!("{THUMBNAILS}/a"), PIXEL.to_vec())
        .await;
    while account.events.try_recv().is_ok() {}
    assert!(is_pixel(&account.load(&bare(plain("a")), true).await));
}

/// An image asked for again while it is on its way, as the UI asks when the
/// account syncs again, is fetched and answered once.
#[tokio::test(flavor = "multi_thread")]
async fn an_image_on_its_way_is_not_fetched_twice() {
    let mut account = Account::new("joined").await;
    account
        .serves(format!("{THUMBNAILS}/fox"), PIXEL.to_vec())
        .await;
    let want = PreviewWant {
        preview: account.keys.preview(bare(plain("fox"))),
        room: account.keys.room(joined()),
        clicked: false,
        shown: false,
        palette: Palette::PAPER,
    };
    account.previews.load(vec![want]);
    account.previews.load(vec![want, want]);
    let first = tokio::time::timeout(Duration::from_secs(20), account.events.recv()).await;
    assert!(matches!(first, Ok(Some(AccountEvent::Preview { .. }))));
    let second = tokio::time::timeout(Duration::from_millis(1500), account.events.recv()).await;
    assert!(second.is_err(), "answered twice");
    assert_eq!(account.asked().await.len(), 1);
}

/// The server that has an encrypted file chooses its URI. Two files under
/// one URI, with keys of their own, are two images: the second is not drawn
/// from what was kept of the first, and fails its hash.
#[tokio::test(flavor = "multi_thread")]
async fn a_kept_file_answers_only_for_its_own_keys() {
    let mut account = Account::new("joined").await;
    let first = bare(account.encrypted("photo", PIXEL).await);
    assert!(is_pixel(&account.load(&first, false).await));
    assert!(is_pixel(&account.load(&first, false).await));
    assert_eq!(account.asked().await.len(), 1, "it was kept");
    let other = Account::new("joined").await;
    let second = bare(other.encrypted("photo", &padded(200)).await);
    assert_eq!(account.load(&second, false).await, PreviewAnswer::Failed);
    assert_eq!(account.asked().await.len(), 2);
}

/// The images of the live timeline's rows, once there are `count`.
async fn images(account: &Account, timeline: &Timeline, count: usize) -> Vec<RowImage> {
    let room = account.keys.room(joined());
    let mut found = Vec::new();
    for _ in 0..200 {
        found = timeline
            .items()
            .await
            .iter()
            .filter_map(|item| row(&account.keys, room, 0, item, None).source?.image)
            .collect();
        if found.len() == count {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(found.len(), count);
    found
}

/// Queues the pixel in the joined room as kyubi sends any attachment: under
/// both permits, through the one upload.
async fn send_pixel(account: &Account, timeline: &Timeline) {
    let acct = AcctId::new_random();
    let room = account.keys.room(joined());
    // Original quality, so that the pixel goes out as it is.
    let step = attachments::settings(RoomAttachments::DEFAULTS, Some(true), NetworkPolicy::Direct);
    let item = Prepared::new(PIXEL.to_vec(), &step).expect("a clean picture");
    let wanted = Upload {
        acct: kyubi_core::key_pool::AcctId::new(acct.as_u128()),
        dest: UploadDest::Room(room.0),
        item: item.item(),
        sniffed: item.sniffed(),
        caption: None,
        naming: Naming::Neutral,
    };
    let permit = attachment_permit(&wanted, item.inventory(), &[], Unstrippable::Refuse)
        .expect("a clean item gets the permit");
    let send = SendChecks::new(acct, None)
        .check(
            &account.client,
            &account.keys,
            SendAs::new(acct),
            room,
            LookupFor::Room,
            None,
        )
        .await
        .expect("the account's own joined room");
    attachments::upload(timeline.room(), None, send, permit, &item, Mentions::new())
        .await
        .expect("it is queued");
}

/// A row says of its image what the event declares, and only the account's
/// own message that is still being sent is read from the send queue's store:
/// an event of another user that names a file there is not.
#[tokio::test(flavor = "multi_thread")]
async fn a_row_names_its_image() {
    let mut account = Account::new("never").await;
    account
        .server
        .mock_room_state_encryption()
        .plain()
        .mount()
        .await;
    let room = account.client.get_room(joined()).expect("it is joined");
    let timeline = TimelineBuilder::new(&room)
        .build()
        .await
        .expect("a timeline");
    let image = |url: &str, id: &str| -> Raw<AnySyncTimelineEvent> {
        let event = json!({
            "type": "m.room.message",
            "event_id": id,
            "sender": "@alice:example.org",
            "origin_server_ts": 1_797_152_730_250_u64,
            "content": {
                "msgtype": "m.image",
                "body": "A fox",
                "filename": "fox.png",
                "url": url,
                "info": {
                    "w": 400, "h": 200, "size": 1234,
                    "thumbnail_url": "mxc://example.org/small",
                    "thumbnail_info": { "w": 40, "h": 20, "size": 99 },
                },
            },
        });
        Raw::new(&event).expect("it serialises").cast_unchecked()
    };
    account
        .server
        .sync_room(
            &account.client,
            JoinedRoomBuilder::new(joined())
                .add_timeline_event(image("mxc://example.org/fox", "$a:example.org"))
                .add_timeline_event(image("mxc://send-queue.localhost/txn", "$b:example.org")),
        )
        .await;
    let theirs = images(&account, &timeline, 2).await;
    for shown in &theirs {
        assert_eq!(shown.size, Some((400, 200)));
        assert_eq!(shown.bytes, Some(1234));
        assert!(shown.captioned);
        // Not `Failed`, which a pending file missing from the store is.
        let answer = account.load_key(shown.preview, false).await;
        assert_eq!(answer, PreviewAnswer::Held);
    }

    // Which file is fetched goes by the type the event declares (D931).
    let mut svg = image("mxc://example.org/svg", "$c:example.org")
        .deserialize_as_unchecked::<Value>()
        .expect("it is JSON");
    svg["content"]["info"]["mimetype"] = json!("Image/SVG+XML; charset=utf-8");
    let svg = Raw::new(&svg).expect("it serialises").cast_unchecked();
    account
        .server
        .sync_room(
            &account.client,
            JoinedRoomBuilder::new(joined()).add_timeline_event(svg),
        )
        .await;
    account.serves(format!("{DOWNLOADS}/svg"), SVG.into()).await;
    let drawing = images(&account, &timeline, 3).await[2];
    assert!(drawing.drawing, "the core's rule says how large it is");
    assert!(is_drawn(&account.load_key(drawing.preview, true).await));
    let asked = [format!("{DOWNLOADS}/svg")];
    assert_eq!(account.asked().await, asked);

    // The homeserver takes no upload, so the message stays on its way.
    send_pixel(&account, &timeline).await;
    let own = images(&account, &timeline, 4).await;
    let own = own.last().expect("the image being sent");
    assert!(!own.captioned);
    assert!(is_pixel(&account.load_key(own.preview, false).await));
    assert_eq!(account.asked().await, asked);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_no_image_is_refused() {
    let mut account = Account::new("joined").await;
    account
        .serves(format!("{THUMBNAILS}/fox"), b"<svg/>".to_vec())
        .await;
    assert_eq!(
        account.load(&bare(plain("fox")), false).await,
        PreviewAnswer::Refused
    );
    assert_eq!(
        account.load(&bare(plain("fox")), false).await,
        PreviewAnswer::Refused
    );
    assert_eq!(account.asked().await.len(), 1, "nor fetched again unasked");
    // The homeserver has no such file.
    assert_eq!(
        account.load(&bare(plain("gone")), false).await,
        PreviewAnswer::Failed
    );
}

/// An animated GIF of two plain frames of `side` pixels a side.
fn gif(side: u16) -> Vec<u8> {
    let mut file = Vec::new();
    {
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut file);
        for shade in [40, 200] {
            let pixels = image::RgbaImage::from_pixel(
                side.into(),
                side.into(),
                image::Rgba([shade, shade, shade, 255]),
            );
            encoder
                .encode_frame(image::Frame::new(pixels))
                .expect("a frame encodes");
        }
    }
    file
}

/// Of an image of which its event says nothing but that it is a GIF.
const GIF: MoveFacts = MoveFacts {
    stated: None,
    learned: None,
    part: PicturePart::Image,
    kind: ImageKind::Gif,
};

impl Account {
    /// Asks to play `files`, as `facts` and `pressed` say.
    async fn play(&mut self, files: &PreviewFiles, facts: MoveFacts, pressed: bool) -> PlayAnswer {
        let (done, answer) = tokio::sync::oneshot::channel();
        let want = PlayWant {
            preview: self.keys.preview(files.clone()),
            room: self.keys.room(joined()),
            facts,
            pressed,
            by_itself: false,
        };
        self.previews.play(want, done);
        tokio::time::timeout(Duration::from_secs(20), answer)
            .await
            .expect("an answer comes in time")
            .expect("the loads run")
    }
}

/// The shade of the next frame of `answer`'s player.
async fn next_shade(answer: &PlayAnswer) -> Option<u8> {
    let PlayAnswer::Playing(player) = answer else {
        return None;
    };
    let (done, frame) = tokio::sync::oneshot::channel();
    player.ask(Which::Next, (1, 1), move |answer| {
        let _waiting = done.send(answer);
    });
    match frame.await {
        Ok(Answer::Frame(frame)) => Some(frame.bgra.get_pixel(0, 0).0[0]),
        _ => None,
    }
}

/// An image that is to play is fetched whole, once, and then plays from the
/// account's own cache; its preview stays the homeserver's thumbnail (D751).
#[tokio::test(flavor = "multi_thread")]
async fn an_animated_image_is_fetched_whole_once() {
    let mut account = Account::new("joined").await;
    account
        .serves(download("example.org", "moving"), gif(8))
        .await;
    let files = bare(plain("moving"));
    for _ in 0..2 {
        let answer = account.play(&files, GIF, false).await;
        for shade in [40, 200, 40] {
            assert_eq!(next_shade(&answer).await, Some(shade));
        }
    }
    assert_eq!(account.asked().await, [download("example.org", "moving")]);
}

/// The encrypted one is decrypted, and what its preview fetched already is
/// not fetched again. Its preview says that it moves.
#[tokio::test(flavor = "multi_thread")]
async fn an_encrypted_animation_plays_from_its_preview() {
    let mut account = Account::new("joined").await;
    let files = bare(account.encrypted("moving", &gif(8)).await);
    let PreviewAnswer::Loaded(pixels) = account.load(&files, false).await else {
        panic!("the preview loads");
    };
    assert_eq!(pixels.moves, Some(true));
    let answer = account.play(&files, GIF, false).await;
    assert_eq!(next_shade(&answer).await, Some(40));
    assert_eq!(account.asked().await.len(), 1);
}

/// The pointer on an image is no click: what the settings hold back stays
/// so until play is pressed, and then nothing else is asked for.
#[tokio::test(flavor = "multi_thread")]
async fn hovering_fetches_nothing_that_is_held_back() {
    let mut account = Account::new("never").await;
    account
        .serves(download("example.org", "moving"), gif(8))
        .await;
    let files = bare(plain("moving"));
    let answer = account.play(&files, GIF, false).await;
    assert!(matches!(answer, PlayAnswer::Held), "{answer:?}");
    assert_eq!(account.asked().await, Vec::<String>::new());
    let answer = account.play(&files, GIF, true).await;
    assert_eq!(next_shade(&answer).await, Some(40));
    assert_eq!(account.asked().await.len(), 1);
}

/// A file said to be over 8 MiB waits for a press, and one over 64 MiB is
/// not fetched for one either.
#[tokio::test(flavor = "multi_thread")]
async fn a_large_animation_waits_for_a_press() {
    let mut account = Account::new("joined").await;
    account
        .serves(download("example.org", "moving"), gif(8))
        .await;
    let sized = |bytes: u64| PreviewFiles {
        bytes: Some(bytes),
        ..bare(plain("moving"))
    };
    let large = sized(8 * 1024 * 1024 + 1);
    let answer = account.play(&large, GIF, false).await;
    assert!(matches!(answer, PlayAnswer::Held), "{answer:?}");
    for pressed in [false, true] {
        let answer = account
            .play(&sized(64 * 1024 * 1024 + 1), GIF, pressed)
            .await;
        assert!(matches!(answer, PlayAnswer::TooLarge), "{answer:?}");
    }
    assert_eq!(account.asked().await, Vec::<String>::new());
    let answer = account.play(&large, GIF, true).await;
    assert_eq!(next_shade(&answer).await, Some(40));
}

/// A file found to be over 8 MiB, which its event did not say, does not play
/// under the pointer, and is not fetched for it a second time.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_hid_its_size_waits_too() {
    let mut account = Account::new("joined").await;
    let mut file = gif(8);
    file.resize(8 * 1024 * 1024 + 1, 0);
    account
        .serves(download("example.org", "moving"), file)
        .await;
    let files = bare(plain("moving"));
    for _ in 0..2 {
        let answer = account.play(&files, GIF, false).await;
        assert!(matches!(answer, PlayAnswer::Held), "{answer:?}");
    }
    assert_eq!(account.asked().await.len(), 1);
    let answer = account.play(&files, GIF, true).await;
    assert_eq!(next_shade(&answer).await, Some(40));
}

/// What proved to stand still, or to be no image, is not fetched again; and
/// what is not said to move is fetched only for a press.
#[tokio::test(flavor = "multi_thread")]
async fn a_still_image_is_tried_once() {
    let mut account = Account::new("joined").await;
    account
        .serves(download("example.org", "still"), PIXEL.to_vec())
        .await;
    account
        .serves(download("example.org", "junk"), b"no image".to_vec())
        .await;
    let png = MoveFacts {
        kind: ImageKind::Png,
        ..GIF
    };
    let still = bare(plain("still"));
    let answer = account.play(&still, png, false).await;
    assert!(
        matches!(answer, PlayAnswer::Held),
        "nothing was read, so nothing is proved: {answer:?}"
    );
    assert_eq!(account.asked().await, Vec::<String>::new());
    for (files, facts) in [(still, png), (bare(plain("junk")), GIF)] {
        let before = account.asked().await.len();
        for _ in 0..2 {
            let answer = account.play(&files, facts, true).await;
            assert!(matches!(answer, PlayAnswer::Still), "{answer:?}");
        }
        assert_eq!(account.asked().await.len(), before + 1);
    }
}

/// What the asker learnt of a file counts where these loads read nothing of
/// it: the media viewer read it, or an actor before this one.
#[tokio::test(flavor = "multi_thread")]
async fn what_the_asker_learnt_counts() {
    let mut account = Account::new("joined").await;
    account
        .serves(download("example.org", "moving"), gif(8))
        .await;
    let files = bare(plain("moving"));
    let mut facts = MoveFacts {
        kind: ImageKind::Jpeg,
        ..GIF
    };
    let answer = account.play(&files, facts, false).await;
    assert!(matches!(answer, PlayAnswer::Held), "{answer:?}");
    facts.learned = Some(true);
    let answer = account.play(&files, facts, false).await;
    assert_eq!(next_shade(&answer).await, Some(40));
}

/// An image drawn in two places at once is fetched once for both.
#[tokio::test(flavor = "multi_thread")]
async fn two_places_share_one_fetch() {
    let mut account = Account::new("joined").await;
    account
        .serves(download("example.org", "moving"), gif(8))
        .await;
    let want = PlayWant {
        preview: account.keys.preview(bare(plain("moving"))),
        room: account.keys.room(joined()),
        facts: GIF,
        pressed: false,
        by_itself: true,
    };
    let (first, one) = tokio::sync::oneshot::channel();
    let (second, other) = tokio::sync::oneshot::channel();
    account.previews.play(want, first);
    account.previews.play(want, second);
    for answer in [one, other] {
        let answer = answer.await.expect("the loads run");
        assert_eq!(next_shade(&answer).await, Some(40));
    }
    assert_eq!(account.asked().await.len(), 1);
}

/// An image of more pixels than any that plays is refused as too large.
#[tokio::test(flavor = "multi_thread")]
async fn an_animation_of_too_many_pixels_does_not_play() {
    let mut account = Account::new("joined").await;
    let mut file = gif(8);
    file[6..10].copy_from_slice(&[0x01, 0x0f, 0x70, 0x08]);
    account
        .serves(download("example.org", "moving"), file)
        .await;
    let answer = account.play(&bare(plain("moving")), GIF, true).await;
    assert!(matches!(answer, PlayAnswer::TooLarge), "{answer:?}");
}

/// A file that was sent as one and claims to be an SVG, by its type or by its
/// name, has a preview that fetches the file itself under the room's media
/// settings, and is a text besides (D1376). No other file has one.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_claims_to_be_an_svg_is_drawn() {
    let mut account = Account::new("never").await;
    account
        .server
        .mock_room_state_encryption()
        .plain()
        .mount()
        .await;
    let room = account.client.get_room(joined()).expect("it is joined");
    let timeline = TimelineBuilder::new(&room)
        .build()
        .await
        .expect("a timeline");
    let file = |name: &str, mime: Value, id: &str| -> Raw<AnySyncTimelineEvent> {
        let event = json!({
            "type": "m.room.message",
            "event_id": id,
            "sender": "@alice:example.org",
            "origin_server_ts": 1_797_152_730_250_u64,
            "content": {
                "msgtype": "m.file",
                "body": name,
                "url": "mxc://example.org/svg",
                "info": {
                    "size": SVG.len(), "mimetype": mime,
                    "thumbnail_url": "mxc://example.org/small",
                },
            },
        });
        Raw::new(&event).expect("it serialises").cast_unchecked()
    };
    account
        .server
        .sync_room(
            &account.client,
            JoinedRoomBuilder::new(joined())
                .add_timeline_event(file("a.SVG", Value::Null, "$a:example.org"))
                .add_timeline_event(file("b", json!("image/svg+xml"), "$b:example.org"))
                .add_timeline_event(file("c.txt", json!("text/plain"), "$c:example.org")),
        )
        .await;
    let at = account.keys.room(joined());
    let mut files = Vec::new();
    for _ in 0..200 {
        let items = timeline.items().await;
        let rows = items
            .iter()
            .map(|item| row(&account.keys, at, 0, item, None));
        files = rows
            .filter_map(|row| row.source?.file.clone())
            .collect::<Vec<_>>();
        if files.len() == 3 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let claims = files.iter().map(|file| file.drawing.is_some());
    assert_eq!(claims.collect::<Vec<_>>(), [true, true, false]);
    assert!(files.iter().all(|file| file.text != TextClaim::Nothing));

    account.serves(format!("{DOWNLOADS}/svg"), SVG.into()).await;
    let preview = files[0].drawing.expect("it claims to be one");
    let held = account.load_key(preview, false).await;
    assert_eq!(held, PreviewAnswer::Held);
    assert_eq!(account.asked().await, Vec::<String>::new());
    assert!(is_drawn(&account.load_key(preview, true).await));
    let asked = [format!("{DOWNLOADS}/svg")];
    assert_eq!(
        account.asked().await,
        asked,
        "never the sender's small picture"
    );
}
