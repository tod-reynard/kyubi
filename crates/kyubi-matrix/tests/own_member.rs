// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the account's own name and picture in one room
//! (`kyubi_matrix::account::own_member`, D469) against a homeserver that
//! holds its member event: only that event is written, only while it says
//! that the account is in the room, with every other field as it was, and a
//! picture goes out clean or not at all.

use std::sync::{Arc, Mutex};

use image::{Rgba, RgbaImage};
use kyubi_decoder::Decoder;
use kyubi_matrix::account::attachments::PictureError;
use kyubi_matrix::account::moderation::{Failure, stopper};
use kyubi_matrix::account::own_member::{OwnChange, OwnChanged, OwnError, change_own};
use kyubi_matrix::account::pictures::Pictures;
use kyubi_matrix::account::read_only::{HeldBack, ReadOnly};
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::account::rows::Keys;
use kyubi_matrix::storage::AcctId;
use matrix_sdk::Client;
use matrix_sdk::ruma::RoomId;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::path_regex;
use matrix_sdk::test_utils::wiremock::{Mock, Request, Respond, ResponseTemplate};
use matrix_sdk_test::JoinedRoomBuilder;
use serde_json::{Value, json};

const ROOM: &str = "!room:a.example";

/// What the homeserver holds of the account, and what it was sent.
/// A request: its path and its body.
type Sent = (String, Vec<u8>);

#[derive(Clone, Default)]
struct Held {
    member: Arc<Mutex<Value>>,
    profile: Arc<Mutex<Option<Value>>>,
    /// Whether an account without a profile is not found, or unreadable.
    no_profile: Arc<Mutex<bool>>,
    /// Each request that is no plain read: its path and its body.
    sent: Arc<Mutex<Vec<Sent>>>,
    /// How many writes are answered with a pause first; the account is out
    /// of the room after it.
    removed_in_a_pause: Arc<Mutex<bool>>,
}

impl Respond for Held {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let ok = |body: Value| ResponseTemplate::new(200).set_body_json(body);
        let path = request.url.path().to_owned();
        if request.method.as_str() == "GET" {
            if path.ends_with("/config") {
                return ok(json!({ "m.upload.size": 1_000_000 }));
            }
            if path.contains("/profile/") {
                return match self.profile.lock().expect("lock").clone() {
                    Some(profile) => ok(profile),
                    None if *self.no_profile.lock().expect("lock") => ResponseTemplate::new(404)
                        .set_body_json(json!({ "errcode": "M_NOT_FOUND", "error": "none" })),
                    None => ResponseTemplate::new(500),
                };
            }
            return ok(self.member.lock().expect("lock").clone());
        }
        let body = request.body.clone();
        if std::mem::take(&mut *self.removed_in_a_pause.lock().expect("lock")) {
            *self.member.lock().expect("lock") = json!({ "membership": "leave" });
            return ResponseTemplate::new(429).set_body_json(json!({
                "errcode": "M_LIMIT_EXCEEDED", "error": "slow down", "retry_after_ms": 1,
            }));
        }
        self.sent.lock().expect("lock").push((path.clone(), body));
        if path.contains("/upload") {
            return ok(json!({ "content_uri": "mxc://a.example/new" }));
        }
        ok(json!({ "event_id": "$new" }))
    }
}

struct Fixture {
    _server: MatrixMockServer,
    client: Client,
    keys: Keys,
    held: Held,
}

/// An account whose member event is `member`.
async fn fixture(member: Value) -> Fixture {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let held = Held::default();
    *held.member.lock().expect("lock") = member;
    *held.profile.lock().expect("lock") =
        Some(json!({ "displayname": "Everywhere", "avatar_url": "mxc://a.example/face" }));
    Mock::given(path_regex(
        r"^/_matrix/(client/v1/media/config|client/v3/(rooms/[^/]+/state/m\.room\.member/.*|profile/.*)|media/[^/]+/upload.*)$",
    ))
    .respond_with(held.clone())
    .mount(server.server())
    .await;
    server
        .sync_room(&client, JoinedRoomBuilder::new(id()))
        .await;
    Fixture {
        _server: server,
        client,
        keys: Keys::default(),
        held,
    }
}

fn id() -> &'static RoomId {
    <&RoomId>::try_from(ROOM).expect("room ID")
}

impl Fixture {
    async fn change(&self, change: OwnChange) -> Result<OwnChanged, OwnError> {
        self.change_in(change, None).await
    }

    async fn change_in(
        &self,
        change: OwnChange,
        settings: Option<RoomSettingsLookups>,
    ) -> Result<OwnChanged, OwnError> {
        let acct = AcctId::new_random();
        let gate = ReadOnly::new(self.client.clone(), self.keys.clone(), acct, settings);
        let (_stopper, stop) = stopper();
        let room = self.keys.room(id());
        change_own(
            &self.client,
            &self.keys,
            &gate,
            &Pictures::new(Decoder::in_process_with(decoded)),
            acct,
            room,
            change,
            stop,
        )
        .await
    }

    fn sent(&self) -> Vec<Sent> {
        self.held.sent.lock().expect("lock").clone()
    }

    /// The one member event that was written.
    fn written(&self) -> Value {
        let sent = self.sent();
        let mut events = sent.iter().filter(|(path, _)| path.contains("/state/"));
        let (path, body) = events.next().expect("an event");
        assert_eq!(events.next(), None, "one event");
        let me = self.client.user_id().expect("logged in").as_str();
        assert!(path.replace("%40", "@").replace("%3A", ":").ends_with(me));
        serde_json::from_slice(body).expect("JSON")
    }
}

fn joined() -> Value {
    json!({
        "membership": "join", "displayname": "Everywhere",
        "avatar_url": "mxc://a.example/face", "is_direct": true, "org.example.other": 7,
        "reason": "hello", "join_authorised_via_users_server": "@ada:a.example",
    })
}

/// The checksum of a PNG chunk.
fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
            (crc >> 1) ^ (0xEDB8_8320 * (crc & 1))
        })
    })
}

/// A PNG of one colour with a text chunk that names a place.
fn picture() -> Vec<u8> {
    let mut bytes = Vec::new();
    image::DynamicImage::new_rgb8(4, 4)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .expect("a picture");
    let text = b"tEXtComment\0Example Street 1";
    let mut chunk = u32::try_from(text.len() - 4)
        .expect("small")
        .to_be_bytes()
        .to_vec();
    chunk.extend(text);
    chunk.extend(crc(text).to_be_bytes());
    // Behind the signature and the header chunk.
    bytes.splice(33..33, chunk);
    bytes
}

/// A name takes the place of the one before, and every other field stays but
/// those of the join itself.
#[tokio::test]
async fn a_name_changes_only_the_name() {
    let own = fixture(joined()).await;
    let came = own.change(OwnChange::Name("Here".to_owned())).await;
    assert_eq!(came, Ok(OwnChanged::Done));
    assert_eq!(
        own.written(),
        json!({
            "membership": "join", "displayname": "Here", "avatar_url": "mxc://a.example/face",
            "is_direct": true, "org.example.other": 7,
        })
    );
}

/// Whoever is not in the room is not joined by it, not even when removed
/// while the homeserver wanted a pause.
#[tokio::test]
async fn nobody_is_joined_by_a_name() {
    for membership in ["invite", "leave", "ban", "knock", "odd"] {
        let own = fixture(json!({ "membership": membership })).await;
        for change in [
            OwnChange::Name("Here".to_owned()),
            OwnChange::AccountName,
            OwnChange::Picture(picture()),
        ] {
            assert_eq!(own.change(change).await, Err(OwnError::NotJoined));
        }
        assert_eq!(own.sent(), [], "{membership}");
    }
    let own = fixture(joined()).await;
    *own.held.removed_in_a_pause.lock().expect("lock") = true;
    let came = own.change(OwnChange::Name("Here".to_owned())).await;
    assert_eq!(came, Err(OwnError::NotJoined));
    assert_eq!(own.sent(), []);
}

/// In a room the user keeps read-only (D350) nothing is changed, and no
/// picture is uploaded.
#[tokio::test]
async fn a_read_only_room_holds_it_back() {
    let own = fixture(joined()).await;
    for change in [
        OwnChange::Name("Here".to_owned()),
        OwnChange::AccountName,
        OwnChange::Picture(picture()),
        OwnChange::AccountPicture,
    ] {
        let (route, mut lookups) = RoomSettingsLookups::channel();
        tokio::spawn(async move {
            while let Some(request) = lookups.recv().await {
                if let Some(lookup) = request.into_lookup() {
                    let read_only = vec![Some(json!(true)); lookup.keys.len()];
                    let _gone = lookup.reply.send(read_only);
                }
            }
        });
        let held_back = Failure::HeldBack(HeldBack::ReadOnly);
        let came = own.change_in(change, Some(route)).await;
        assert_eq!(came, Err(OwnError::Failed(held_back)));
    }
    assert_eq!(own.sent(), []);
}

/// Back to the account's own: its value now, or none. One that cannot be
/// read changes nothing.
#[tokio::test]
async fn the_accounts_own_comes_back() {
    let mut member = joined();
    member["displayname"] = json!("Here");
    let own = fixture(member.clone()).await;
    assert_eq!(
        own.change(OwnChange::AccountPicture).await,
        Ok(OwnChanged::Same)
    );
    assert_eq!(own.sent(), []);
    assert_eq!(
        own.change(OwnChange::AccountName).await,
        Ok(OwnChanged::Done)
    );
    assert_eq!(own.written()["displayname"], "Everywhere");

    let own = fixture(member.clone()).await;
    *own.held.profile.lock().expect("lock") = Some(json!({}));
    assert_eq!(
        own.change(OwnChange::AccountName).await,
        Ok(OwnChanged::Done)
    );
    assert_eq!(own.written().get("displayname"), None);

    // A homeserver may know no profile of an account that never set one.
    let own = fixture(member.clone()).await;
    *own.held.profile.lock().expect("lock") = None;
    *own.held.no_profile.lock().expect("lock") = true;
    assert_eq!(
        own.change(OwnChange::AccountName).await,
        Ok(OwnChanged::Done)
    );
    assert_eq!(own.written().get("displayname"), None);

    let own = fixture(member).await;
    *own.held.profile.lock().expect("lock") = None;
    assert_eq!(
        own.change(OwnChange::AccountName).await,
        Err(OwnError::AccountUnread)
    );
    assert_eq!(own.sent(), []);
}

/// A picture is uploaded without what it said of a place, and then shown.
#[tokio::test]
async fn a_picture_goes_out_clean() {
    let own = fixture(joined()).await;
    let file = picture();
    assert!(file.windows(6).any(|part| part == b"Street"));
    assert_eq!(
        own.change(OwnChange::Picture(file)).await,
        Ok(OwnChanged::Done)
    );
    let sent = own.sent();
    let (path, bytes) = &sent[0];
    assert!(path.ends_with("/upload"), "{path}");
    assert!(kyubi_media::sniff(bytes).mime.is_some(), "still a picture");
    assert!(!bytes.windows(6).any(|part| part == b"Street"));
    assert_eq!(own.written()["avatar_url"], "mxc://a.example/new");
    assert_eq!(own.written()["displayname"], "Everywhere");
}

/// A HEIC file, which says where it was taken, and stands for a red picture.
const HEIC: &[u8] = b"\0\0\0\x18ftypheic\0\0\0\0mif1heicStreet";

fn decoded(file: &[u8]) -> Option<RgbaImage> {
    (file == HEIC).then(|| RgbaImage::from_pixel(16, 16, Rgba([200, 30, 30, 255])))
}

/// A HEIC picture is uploaded as one that every client shows, and one that
/// can't be decoded not at all (D856).
#[tokio::test]
async fn a_heic_picture_goes_out_as_a_jpeg() {
    let own = fixture(joined()).await;
    let broken = OwnChange::Picture(HEIC[..24].to_vec());
    assert_eq!(
        own.change(broken).await,
        Err(OwnError::Picture(PictureError::Unreadable))
    );
    assert_eq!(own.sent(), []);

    assert_eq!(
        own.change(OwnChange::Picture(HEIC.to_vec())).await,
        Ok(OwnChanged::Done)
    );
    let (_, bytes) = &own.sent()[0];
    let mime = kyubi_media::sniff(bytes).mime;
    assert_eq!(mime, Some(kyubi_core::attachment::MimeKey::Jpeg));
    assert!(!bytes.windows(6).any(|part| part == b"Street"));
}

/// What is no picture is not uploaded.
#[tokio::test]
async fn only_a_picture_is_uploaded() {
    let own = fixture(joined()).await;
    for file in [b"%PDF-1.7 hello".to_vec(), Vec::new(), b"hello".to_vec()] {
        let came = own.change(OwnChange::Picture(file)).await;
        assert_eq!(came, Err(OwnError::Picture(PictureError::NotAPicture)));
    }
    let came = own
        .change(OwnChange::Picture(picture()[..60].to_vec()))
        .await;
    assert_eq!(came, Err(OwnError::Picture(PictureError::Unreadable)));
    assert_eq!(own.sent(), []);
}
