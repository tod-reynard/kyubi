// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the one attachment upload
//! (`kyubi_matrix::account::attachments::upload`) against matrix-sdk's
//! `MatrixMockServer`
//! ([verification.md §17](../../../docs/verification.md#17-attachment-decisions),
//! AT-4 and AT-7): the media event carries exactly the name, `body` and
//! `filename` of the core's `AttachmentPermit`, the upload carries the
//! processed bytes, their size and dimensions and no file name, and a permit for another item, room or
//! account uploads nothing. That no other path uploads is
//! `kyubi-e2e`'s inventory test and clippy's `disallowed-methods`. Every
//! identifier and file is synthetic.

use std::fmt::Write as _;
use std::time::Duration;

use kyubi_core::attachment::{
    AttachmentPermit, NameMode, Naming, Unstrippable, Upload, UploadDest, attachment_permit,
    orientation_block,
};
use kyubi_core::egress::NetworkPolicy;
use kyubi_matrix::account::actor::SendError;
use kyubi_matrix::account::attachments::{Review, Reviewed, RoomAttachments, settings, upload};
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::account::rows::{Keys, RoomKey};
use kyubi_matrix::account::send_as::{SendAs, SendChecks};
use kyubi_matrix::storage::AcctId;
use kyubi_media::{Done, Prepared};
use matrix_sdk::Client;
use matrix_sdk::ruma::events::Mentions;
use matrix_sdk::ruma::{UInt, event_id, mxc_uri, room_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_ui::timeline::{Timeline, TimelineBuilder};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// The media repository's upload path. The client's own `POST /keys/upload`
/// is not an attachment.
const MEDIA_UPLOAD: &str = "/_matrix/media/v3/upload";

/// A plain text file: the step leaves it as it is, and finds nothing.
const NOTE: &[u8] = b"A note with no metadata.\n";

/// A PNG of one pixel.
const PIXEL: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x68, 0x70, 0x50, 0x00,
    0x00, 0x02, 0x24, 0x00, 0xe1, 0xab, 0x59, 0x62, 0x27, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];

/// A client that has joined one unencrypted room, with its timeline.
struct Room {
    server: MatrixMockServer,
    client: Client,
    keys: Keys,
    room: RoomKey,
    timeline: Timeline,
    acct: AcctId,
}

async fn room() -> Room {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let id = room_id!("!attach:hs.test");
    let sdk_room = server.sync_room(&client, JoinedRoomBuilder::new(id)).await;
    server.mock_room_state_encryption().plain().mount().await;
    // matrix-sdk 0.20.0 asks for the server's `m.upload.size` before every
    // upload (`Client::load_or_fetch_max_upload_size`), on the authenticated
    // endpoint or the legacy one as the server's versions say.
    server
        .mock_authenticated_media_config()
        .ok_default()
        .mount()
        .await;
    server.mock_media_config().ok(UInt::MAX).mount().await;
    let timeline = TimelineBuilder::new(&sdk_room)
        .build()
        .await
        .expect("a timeline");
    let keys = Keys::default();
    Room {
        room: keys.room(id),
        server,
        client,
        keys,
        timeline,
        acct: AcctId::new_random(),
    }
}

fn core_acct(acct: AcctId) -> kyubi_core::key_pool::AcctId {
    kyubi_core::key_pool::AcctId::new(acct.as_u128())
}

fn prepared() -> Prepared {
    let room = RoomAttachments {
        unstrippable: Unstrippable::Refuse,
        ..RoomAttachments::DEFAULTS
    };
    let step = settings(room, Some(false), NetworkPolicy::Direct);
    let prepared = Prepared::new(NOTE.to_vec(), &step).expect("a text file needs no step");
    assert_eq!(prepared.done(), Done::AsIs);
    prepared
}

/// The core's permit for `item` in `dest`, as the actor asks for it.
fn permit(
    r: &Room,
    item: &Prepared,
    dest: UploadDest,
    caption: Option<&str>,
    naming: Naming<'_>,
) -> AttachmentPermit {
    let upload = Upload {
        acct: core_acct(r.acct),
        dest,
        item: item.item(),
        sniffed: item.sniffed(),
        caption,
        naming,
    };
    attachment_permit(&upload, item.inventory(), &[], Unstrippable::Refuse)
        .expect("a clean item gets the permit")
}

impl Room {
    async fn send_permit(&self) -> kyubi_core::send::SendPermit {
        SendChecks::new(self.acct, None)
            .check(
                &self.client,
                &self.keys,
                SendAs::new(self.acct),
                self.room,
                LookupFor::Room,
                None,
            )
            .await
            .expect("the account's own joined room")
    }

    /// The media events sent, as JSON.
    async fn until_sent(&self) -> Vec<Value> {
        for _ in 0..200 {
            let sent = self.requests("PUT", "/send/m.room.message/").await;
            if !sent.is_empty() {
                return sent.into_iter().map(|(_, body)| body).collect();
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Vec::new()
    }

    /// The requests of `method` whose path contains `part`: their query and
    /// body.
    async fn requests(&self, method: &str, part: &str) -> Vec<(Option<String>, Value)> {
        self.server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| r.method.as_str() == method && r.url.path().contains(part))
            .map(|r| {
                (
                    r.url.query().map(str::to_owned),
                    serde_json::from_slice(&r.body).unwrap_or(Value::Null),
                )
            })
            .collect()
    }

    async fn uploads(&self) -> Vec<Vec<u8>> {
        self.server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| r.method.as_str() == "POST" && r.url.path().contains(MEDIA_UPLOAD))
            .map(|r| r.body.clone())
            .collect()
    }
}

/// Without a caption the event's `body` is the neutral name and it has no
/// `filename`; the upload carries the file's bytes, its MIME type, and no
/// name.
#[tokio::test(flavor = "multi_thread")]
async fn the_event_carries_the_permits_name_and_no_original_name() {
    let r = room().await;
    r.server
        .mock_upload()
        .expect_mime_type("text/plain")
        .ok(mxc_uri!("mxc://hs.test/note"))
        .mount()
        .await;
    r.server
        .mock_room_send()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    let item = prepared();
    let permit = permit(&r, &item, UploadDest::Room(r.room.0), None, Naming::Neutral);
    assert_eq!(permit.name(), "file.txt");
    upload(
        r.timeline.room(),
        None,
        r.send_permit().await,
        permit,
        &item,
        Mentions::new(),
    )
    .await
    .expect("queued");
    let sent = r.until_sent().await;
    let event = sent.first().expect("the media event was sent");
    assert_eq!(event["msgtype"], "m.file");
    assert_eq!(event["body"], "file.txt");
    assert!(event.get("filename").is_none(), "{event}");
    assert_eq!(event["info"]["mimetype"], "text/plain");
    assert_eq!(event["info"]["size"], NOTE.len());
    assert!(!event.to_string().contains("notes"), "{event}");
    assert_eq!(r.uploads().await, vec![NOTE.to_vec()]);
    for (query, _) in r.requests("POST", MEDIA_UPLOAD).await {
        assert!(
            !query.unwrap_or_default().contains("filename"),
            "the upload names no file"
        );
    }
}

/// A photo of 3 by 2 pixels as a phone writes one: lying on its side, with
/// what stands it up and a comment in the file.
#[expect(
    clippy::disallowed_methods,
    reason = "the test decodes a picture it made"
)]
pub(crate) fn photo() -> Vec<u8> {
    let image = kyubi_media::prepare(kyubi_media::ImageFormat::Png, PIXEL).expect("a PNG");
    let target = kyubi_media::EncodeTarget {
        width: 3,
        height: 2,
        format: kyubi_media::OutputFormat::Jpeg { quality: 90 },
    };
    let mut jpeg = kyubi_media::encode(&image, target).expect("a JPEG");
    // Behind the start marker: EXIF whose orientation is 6, and a comment.
    let mut block = b"Exif\0\0".to_vec();
    block.extend(orientation_block(6).expect("a turn"));
    let mut segments = vec![0xff, 0xe1];
    segments.extend(u16::try_from(block.len() + 2).expect("short").to_be_bytes());
    segments.extend(block);
    segments.extend(b"\xff\xfe\x00\x0dsecret note");
    jpeg.splice(2..2, segments);
    jpeg
}

/// A picture sent with the registered defaults: the event's `info` has the
/// size, width and height of the JPEG that was uploaded, not those of the
/// file it was made from, and neither holds what the file said beside its
/// pixels. A kept name says the format that is sent (D290).
#[tokio::test(flavor = "multi_thread")]
#[expect(
    clippy::disallowed_methods,
    reason = "the test decodes a picture it made"
)]
async fn a_picture_goes_out_re_encoded_with_its_own_size() {
    let r = room().await;
    r.server
        .mock_upload()
        .expect_mime_type("image/jpeg")
        .ok(mxc_uri!("mxc://hs.test/photo"))
        .mount()
        .await;
    r.server
        .mock_room_send()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    let file = photo();
    assert_eq!(
        kyubi_media::dimensions(kyubi_media::ImageFormat::Jpeg, &file),
        Some((2, 3)),
        "the file lies on its side"
    );
    let step = settings(RoomAttachments::DEFAULTS, None, NetworkPolicy::Direct);
    let item = Prepared::new(file.clone(), &step).expect("re-encoded");
    assert_eq!(item.done(), Done::ReEncoded);
    let name = item.kept_name("Photo 1.HEIC");
    let wanted = Upload {
        acct: core_acct(r.acct),
        dest: UploadDest::Room(r.room.0),
        item: item.item(),
        sniffed: item.sniffed(),
        caption: None,
        naming: Naming::Original(&name),
    };
    let permit = attachment_permit(&wanted, item.inventory(), &[], Unstrippable::Refuse)
        .expect("nothing is left to find");
    upload(
        r.timeline.room(),
        None,
        r.send_permit().await,
        permit,
        &item,
        Mentions::new(),
    )
    .await
    .expect("queued");
    let sent = r.until_sent().await;
    let event = sent.first().expect("the media event was sent");
    let uploads = r.uploads().await;
    let uploaded = uploads.first().expect("one upload");
    assert_eq!(event["msgtype"], "m.image");
    assert_eq!(event["body"], "Photo 1.jpg");
    assert_eq!(event["info"]["size"], uploaded.len());
    assert_ne!(uploaded.len(), file.len());
    assert_eq!(event["info"]["w"], 2);
    assert_eq!(event["info"]["h"], 3);
    let info = event["info"].as_object().expect("an object");
    let mut fields: Vec<&str> = info.keys().map(String::as_str).collect();
    fields.sort_unstable();
    assert_eq!(fields, ["h", "mimetype", "size", "w"], "and nothing else");
    assert!(!uploaded.windows(6).any(|w| w == b"secret"));
}

/// The attachment settings are taken only when every one was read and is a
/// value its setting takes: no default stands in for one that is not
/// (Q306).
#[test]
fn one_unread_setting_stops_them_all() {
    let good = || {
        [
            json!(true),
            json!(false),
            json!("hash"),
            json!("refuse"),
            json!("when-unclean"),
            json!(1200),
            json!(70),
        ]
        .map(Some)
    };
    let read = RoomAttachments::from_values(&good()).expect("every value reads");
    assert_eq!((read.max_dimension, read.jpeg_quality), (1200, 70));
    assert_eq!(read.filename_mode, NameMode::Hash);
    for (word, mode) in [
        ("neutral", NameMode::Neutral),
        ("random", NameMode::Random),
        ("original", NameMode::Original),
    ] {
        let mut values = good();
        values[2] = Some(json!(word));
        let read = RoomAttachments::from_values(&values).expect("a way of naming");
        assert_eq!(read.filename_mode, mode);
    }
    for at in 0..good().len() {
        let mut values = good();
        values[at] = None;
        assert_eq!(RoomAttachments::from_values(&values), None, "{at} unread");
    }
    for (at, wrong) in [
        (2, json!(true)),
        (2, json!("Hash")),
        (2, json!("keep")),
        (5, json!(0)),
        (5, json!(16_385)),
        (5, json!(-1)),
        (5, json!("2048")),
        (5, json!(4_294_968_320_u64)),
        (6, json!(0)),
        (6, json!(101)),
        (6, json!(341)),
        (6, json!(84.5)),
    ] {
        let mut values = good();
        values[at] = Some(wrong.clone());
        assert_eq!(
            RoomAttachments::from_values(&values),
            None,
            "{wrong} is none"
        );
    }
    let defaults = RoomAttachments::DEFAULTS;
    assert_eq!((defaults.max_dimension, defaults.jpeg_quality), (2048, 85));
    assert_eq!(defaults.filename_mode, NameMode::Neutral);
}

/// `given`, prepared under `step`'s settings, as the review panel gets it.
fn review_of(name: &str, given: &[u8], original_quality: Option<bool>) -> (Review, Vec<u8>) {
    let step = settings(
        RoomAttachments::DEFAULTS,
        original_quality,
        NetworkPolicy::Direct,
    );
    let item = Prepared::new(given.to_vec(), &step).expect("prepared");
    let sent = item.bytes().to_vec();
    let review = Review {
        item: 1,
        sniffed: item.sniffed(),
        done: item.done(),
        findings: item.inventory().findings.clone(),
        parse_ok: item.inventory().parse_ok,
        len: sent.len(),
        dimensions: None,
        animated: false,
        picture: None,
        svg: None,
        mime_type: "",
        original_quality: original_quality == Some(true),
        room: RoomAttachments::DEFAULTS,
        drawn: None,
        reviewed: Reviewed::new(name, Sha256::digest(given).into(), item),
    };
    (review, sent)
}

/// A hash names the bytes that are uploaded, so of a picture that was
/// written again it is not the hash of the user's own file; of a file that
/// is sent as it is, it is, and the panel is told (D583, Q871). Without
/// random bytes there is no random name, and none stands in for it.
#[test]
fn a_hash_is_of_what_is_sent() {
    let named = |bytes: &[u8], extension: &str| {
        let digest: [u8; 32] = Sha256::digest(bytes).into();
        let digits: String = digest[..8].iter().fold(String::new(), |mut text, byte| {
            write!(text, "{byte:02x}").expect("a string takes it");
            text
        });
        Some(format!("{digits}.{extension}"))
    };
    let file = photo();
    let (review, sent) = review_of("Photo 1.HEIC", &file, None);
    assert_ne!(sent, file, "written again");
    assert_eq!(review.sent_name(NameMode::Hash), named(&sent, "jpg"));
    assert_ne!(review.sent_name(NameMode::Hash), named(&file, "jpg"));
    assert!(!review.unchanged());
    assert_eq!(
        review.sent_name(NameMode::Original).as_deref(),
        Some("Photo 1.jpg")
    );
    assert_eq!(
        review.sent_name(NameMode::Neutral).as_deref(),
        Some("image.jpg")
    );
    assert_eq!(review.sent_name(NameMode::Random), None);

    let (review, sent) = review_of("notes.txt", NOTE, None);
    assert_eq!(sent, NOTE);
    assert_eq!(review.sent_name(NameMode::Hash), named(NOTE, "txt"));
    assert!(review.unchanged());
}

/// With a caption the caption is the `body` and the name the `filename`;
/// a kept original name is sent as the user chose.
#[tokio::test(flavor = "multi_thread")]
async fn a_caption_is_the_body_and_a_kept_name_the_filename() {
    let r = room().await;
    r.server
        .mock_upload()
        .ok(mxc_uri!("mxc://hs.test/note"))
        .mount()
        .await;
    r.server
        .mock_room_send()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    let item = prepared();
    let own = Naming::Original("notes 2001-02-03.txt");
    let permit = permit(&r, &item, UploadDest::Room(r.room.0), Some("Minutes"), own);
    upload(
        r.timeline.room(),
        None,
        r.send_permit().await,
        permit,
        &item,
        Mentions::new(),
    )
    .await
    .expect("queued");
    let sent = r.until_sent().await;
    let event = sent.first().expect("the media event was sent");
    assert_eq!(event["body"], "Minutes");
    assert_eq!(event["filename"], "notes 2001-02-03.txt");
    assert_eq!(event["m.mentions"], serde_json::json!({}), "nobody (D410)");
}

/// A permit for another item, another room or another account uploads
/// nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_permit_for_something_else_uploads_nothing() {
    let r = room().await;
    // Another item than the one uploaded.
    let other = prepared();
    let for_other = permit(
        &r,
        &other,
        UploadDest::Room(r.room.0),
        None,
        Naming::Neutral,
    );
    let refused = upload(
        r.timeline.room(),
        None,
        r.send_permit().await,
        for_other,
        &prepared(),
        Mentions::new(),
    )
    .await;
    assert!(
        matches!(refused, Err(SendError::PermitMismatch)),
        "{refused:?}"
    );
    // The item uploaded, for another room or another destination.
    for dest in [UploadDest::Room(r.room.0 + 1), UploadDest::ProfileAvatar] {
        let item = prepared();
        let elsewhere = permit(&r, &item, dest, None, Naming::Neutral);
        let refused = upload(
            r.timeline.room(),
            None,
            r.send_permit().await,
            elsewhere,
            &item,
            Mentions::new(),
        )
        .await;
        assert!(
            matches!(refused, Err(SendError::PermitMismatch)),
            "{refused:?}"
        );
    }
    // The item uploaded, for another account.
    let item = prepared();
    let wrong_acct = {
        let upload = Upload {
            acct: core_acct(AcctId::new_random()),
            dest: UploadDest::Room(r.room.0),
            item: item.item(),
            sniffed: item.sniffed(),
            caption: None,
            naming: Naming::Neutral,
        };
        attachment_permit(&upload, item.inventory(), &[], Unstrippable::Refuse).expect("clean")
    };
    let refused = upload(
        r.timeline.room(),
        None,
        r.send_permit().await,
        wrong_acct,
        &item,
        Mentions::new(),
    )
    .await;
    assert!(
        matches!(refused, Err(SendError::PermitMismatch)),
        "{refused:?}"
    );
    assert!(r.uploads().await.is_empty(), "nothing was uploaded");
}
