// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the avatar loads (`kyubi_matrix::account::avatars`) against
//! matrix-sdk's `MatrixMockServer`: an avatar in a joined room comes from
//! the authenticated thumbnail endpoint, once, as a PNG kyubi wrote; one in
//! an invite, one under `privacy.media.autoload = never`, one of another
//! server under `autoload_other_servers = false` and one of a room the
//! account does not know ask the homeserver for nothing; and a homeserver
//! without the authenticated endpoints is asked for no media at all, where
//! the SDK's own fetcher would turn to the endpoints anyone may read. A
//! request that waits is decided again before it goes out, none goes out
//! after a stop, and only the account's own avatar loads without a room. An
//! encrypted file is decrypted, as the SDK's own fetcher does it.
//! Every identifier is synthetic.

use std::io::{Cursor, Read as _};
use std::sync::Arc;
use std::time::Duration;

use kyubi_matrix::account::actor::AccountEvent;
use kyubi_matrix::account::avatars::{
    AuthenticatedMedia, AvatarAsk, AvatarKey, AvatarWant, Avatars,
};
use kyubi_matrix::account::build_client;
use kyubi_matrix::account::pictures::Pictures;
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::account::rows::{Keys, RoomKey};
use kyubi_matrix::storage::AcctId;
use matrix_sdk::Client;
use matrix_sdk::media::{MediaFormat, MediaRequestParameters};
use matrix_sdk::ruma::api::MatrixVersion;
use matrix_sdk::ruma::events::room::{EncryptedFile, MediaSource};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{MxcUri, OwnedMxcUri, RoomId, mxc_uri, room_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate, matchers};
use matrix_sdk_base::crypto::AttachmentEncryptor;
use matrix_sdk_test::{InvitedRoomBuilder, JoinedRoomBuilder, LeftRoomBuilder};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::databases::{Fixture, restore};

/// A PNG of one pixel.
const PIXEL: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x68, 0x70, 0x50, 0x00,
    0x00, 0x02, 0x24, 0x00, 0xe1, 0xab, 0x59, 0x62, 0x27, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];

/// A settings route that answers the two media settings.
fn settings(autoload: &str, other_servers: bool) -> RoomSettingsLookups {
    let autoload = autoload.to_owned();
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
        }
    });
    route
}

/// A client of `server` that fetches media as kyubi's do.
async fn client(server: &MatrixMockServer, versions: Vec<MatrixVersion>) -> Client {
    client_with(server, versions, AuthenticatedMedia::default()).await
}

/// The same, with `fetcher`.
async fn client_with(
    server: &MatrixMockServer,
    versions: Vec<MatrixVersion>,
    fetcher: AuthenticatedMedia,
) -> Client {
    let client = server
        .client_builder()
        .server_versions(versions)
        .build()
        .await;
    client.set_media_fetcher(Arc::new(fetcher)).await;
    client
}

/// Every thumbnail and download the homeserver has, with and without
/// authentication, answers the pixel.
async fn media(server: &MatrixMockServer) {
    Mock::given(matchers::path_regex(
        "^/_matrix/(client/v1/media|media/v3)/(thumbnail|download)/",
    ))
    .respond_with(ResponseTemplate::new(200).set_body_raw(PIXEL, "image/png"))
    .mount(server.server())
    .await;
}

/// The paths of the media the homeserver was asked for.
async fn asked(server: &MatrixMockServer) -> Vec<String> {
    server
        .server()
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .map(|request| request.url.path().to_owned())
        .filter(|path| path.contains("/media/"))
        .collect()
}

/// An avatar that is asked for, in `room` or as the account's own.
fn anew(avatar: AvatarKey, room: Option<RoomKey>) -> AvatarAsk {
    let asks = true;
    AvatarAsk {
        want: AvatarWant { avatar, room, asks },
        anew: true,
    }
}

/// Longer than a request waits before it goes out.
const A_WHILE: Duration = Duration::from_millis(1800);

/// Asks for the avatar `uri` shown in `room`, and waits for it a moment.
async fn load(
    client: &Client,
    room: &RoomId,
    uri: &MxcUri,
    settings: impl Into<Option<RoomSettingsLookups>>,
) -> Option<Vec<u8>> {
    load_as(client, room, uri, settings, true).await
}

/// As [`load`], from the homeserver only if `asks`.
async fn load_as(
    client: &Client,
    room: &RoomId,
    uri: &MxcUri,
    settings: impl Into<Option<RoomSettingsLookups>>,
    asks: bool,
) -> Option<Vec<u8>> {
    let keys = Keys::default();
    let (events, mut sent) = mpsc::unbounded_channel();
    let avatar = keys.avatar(uri);
    let mut avatars = Avatars::new(
        client.clone(),
        AcctId::new_random(),
        keys.clone(),
        events,
        settings.into(),
        Pictures::new(kyubi_decoder::Decoder::in_process()),
    );
    let mut ask = anew(avatar, Some(keys.room(room)));
    ask.want.asks = asks;
    avatars.load(&[ask]);
    match tokio::time::timeout(A_WHILE, sent.recv()).await {
        Ok(Some(AccountEvent::Avatar { avatar: of, image })) => {
            assert_eq!(of, avatar);
            Some(image.0.to_vec())
        }
        _ => None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_avatar_of_a_joined_room_comes_from_the_authenticated_endpoint() {
    let server = MatrixMockServer::new().await;
    media(&server).await;
    let client = client(&server, vec![MatrixVersion::V1_11]).await;
    let room = room_id!("!joined:example.org");
    server
        .sync_room(&client, JoinedRoomBuilder::new(room))
        .await;
    let uri = mxc_uri!("mxc://other.example.net/face");
    let png = load(&client, room, uri, settings("joined", true))
        .await
        .expect("it loads");
    assert_eq!(png.get(..4), Some(&b"\x89PNG"[..]));
    let path = "/_matrix/client/v1/media/thumbnail/other.example.net/face";
    assert_eq!(asked(&server).await, [path]);

    // From the account's own cache the next time.
    assert!(
        load(&client, room, uri, settings("joined", true))
            .await
            .is_some()
    );
    assert_eq!(asked(&server).await, [path]);
}

/// What only the store is asked for, as the network map does for everybody it
/// draws (D1294), comes from there or not at all.
#[tokio::test(flavor = "multi_thread")]
async fn a_picture_of_the_store_alone_asks_the_homeserver_for_nothing() {
    let server = MatrixMockServer::new().await;
    media(&server).await;
    let client = client(&server, vec![MatrixVersion::V1_11]).await;
    let room = room_id!("!joined:example.org");
    server
        .sync_room(&client, JoinedRoomBuilder::new(room))
        .await;
    let uri = mxc_uri!("mxc://other.example.net/face");
    let held = || load_as(&client, room, uri, settings("joined", true), false);
    assert_eq!(held().await, None);
    assert_eq!(asked(&server).await, Vec::<String>::new());

    let loaded = load(&client, room, uri, settings("joined", true)).await;
    assert!(loaded.is_some());
    assert_eq!(held().await, loaded);
    assert_eq!(asked(&server).await.len(), 1);
}

/// A room the account is not in and reads all the same (D730): what loads
/// everywhere loads there too.
#[tokio::test(flavor = "multi_thread")]
async fn an_avatar_of_a_previewed_room_loads_where_all_do() {
    let server = MatrixMockServer::new().await;
    media(&server).await;
    let client = client(&server, vec![MatrixVersion::V1_11]).await;
    let unknown = room_id!("!unknown:example.org");
    let uri = mxc_uri!("mxc://other.example.net/face");
    assert!(
        load(&client, unknown, uri, settings("all", true))
            .await
            .is_some()
    );
    assert_eq!(asked(&server).await.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_held_avatar_asks_the_homeserver_for_nothing() {
    let server = MatrixMockServer::new().await;
    media(&server).await;
    let client = client(&server, vec![MatrixVersion::V1_11]).await;
    let joined = room_id!("!joined:example.org");
    let invited = room_id!("!invited:example.org");
    let left = room_id!("!left:example.org");
    server
        .sync_room(&client, JoinedRoomBuilder::new(joined))
        .await;
    server
        .sync_room(&client, InvitedRoomBuilder::new(invited))
        .await;
    server.sync_room(&client, LeftRoomBuilder::new(left)).await;
    let other = mxc_uri!("mxc://other.example.net/face");
    for (room, uri, settings) in [
        (invited, other, settings("joined", true)),
        (left, other, settings("joined", true)),
        (joined, other, settings("never", true)),
        (joined, other, settings("joined", false)),
        // A room the account does not know.
        (
            room_id!("!unknown:example.org"),
            other,
            settings("joined", true),
        ),
    ] {
        assert_eq!(load(&client, room, uri, settings).await, None);
    }
    // Without the settings, and with a route whose other end is gone.
    assert_eq!(load(&client, joined, other, None).await, None);
    let (gone, _) = RoomSettingsLookups::channel();
    assert_eq!(load(&client, joined, other, gone).await, None);
    assert_eq!(asked(&server).await, Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_homeservers_own_media_setting_holds_avatars_back() {
    let server = MatrixMockServer::new().await;
    media(&server).await;
    let client = client(&server, vec![MatrixVersion::V1_11]).await;
    let room = room_id!("!joined:example.org");
    server
        .sync_room(&client, JoinedRoomBuilder::new(room))
        .await;
    server
        .mock_sync()
        .ok_and_run(&client, |builder| {
            builder.add_custom_global_account_data(json!({
                "type": "m.media_preview_config",
                "content": { "media_previews": "off", "invite_avatars": "off" },
            }));
        })
        .await;
    let uri = mxc_uri!("mxc://other.example.net/face");
    assert_eq!(
        load(&client, room, uri, settings("joined", true)).await,
        None
    );
    assert_eq!(asked(&server).await, Vec::<String>::new());
}

/// Bug B61 through the client's store: the room's event is read before the
/// account's, each under both names, and a value that is no text holds the
/// media back. That value is `null` here: an event with any other, such as
/// `false`, matrix-sdk 0.20.1 drops before its store (bug B270). The avatar
/// of a member in a joined room goes by `media_previews`.
#[tokio::test(flavor = "multi_thread")]
async fn a_media_setting_is_read_from_the_room_then_the_account() {
    const STABLE: &str = "m.media_preview_config";
    const UNSTABLE: &str = "io.element.msc4278.media_preview_config";
    let server = MatrixMockServer::new().await;
    media(&server).await;
    let room = room_id!("!joined:example.org");
    let event =
        |kind: &str, value: &Value| json!({ "type": kind, "content": { "media_previews": value } });
    let (on, off, no) = (json!("on"), json!("off"), Value::Null);
    for (in_room, in_account, loads) in [
        (vec![(STABLE, &no)], vec![(STABLE, &on)], false),
        (vec![(STABLE, &off)], vec![(STABLE, &on)], false),
        (vec![(STABLE, &on)], vec![(STABLE, &off)], true),
        (vec![(UNSTABLE, &off)], vec![(STABLE, &on)], false),
        (vec![(STABLE, &on), (UNSTABLE, &off)], vec![], true),
        (vec![], vec![(STABLE, &no)], false),
        (vec![], vec![(STABLE, &on), (UNSTABLE, &off)], true),
        (vec![], vec![(UNSTABLE, &no)], false),
    ] {
        let client = client(&server, vec![MatrixVersion::V1_11]).await;
        let mut joined = JoinedRoomBuilder::new(room);
        for (kind, value) in &in_room {
            let raw = Raw::new(&event(kind, value)).expect("JSON");
            joined = joined.add_account_data(raw.cast_unchecked());
        }
        server
            .mock_sync()
            .ok_and_run(&client, |builder| {
                builder.add_joined_room(joined);
                for (kind, value) in &in_account {
                    builder.add_custom_global_account_data(event(kind, value));
                }
            })
            .await;
        let uri = mxc_uri!("mxc://other.example.net/face");
        let loaded = load(&client, room, uri, settings("joined", true)).await;
        assert_eq!(loaded.is_some(), loads, "{in_room:?} {in_account:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_that_waits_is_decided_again_before_it_goes_out() {
    let server = MatrixMockServer::new().await;
    media(&server).await;
    let client = client(&server, vec![MatrixVersion::V1_11]).await;
    let room = room_id!("!joined:example.org");
    server
        .sync_room(&client, JoinedRoomBuilder::new(room))
        .await;
    // `joined` when the avatar is asked for, `never` from then on.
    let (route, mut lookups) = RoomSettingsLookups::channel();
    let answered = tokio::spawn(async move {
        let mut autoload = "joined";
        let mut count = 0;
        while let Some(request) = lookups.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let answer = vec![Some(json!(autoload)), Some(json!(true))];
            let _answered = lookup.reply.send(answer);
            autoload = "never";
            count += 1;
        }
        count
    });
    let uri = mxc_uri!("mxc://other.example.net/face");
    assert_eq!(load(&client, room, uri, route).await, None);
    assert_eq!(asked(&server).await, Vec::<String>::new());
    assert_eq!(answered.await.expect("the route ends"), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn no_request_goes_out_after_a_stop() {
    let server = MatrixMockServer::new().await;
    media(&server).await;
    let client = client(&server, vec![MatrixVersion::V1_11]).await;
    let room = room_id!("!joined:example.org");
    server
        .sync_room(&client, JoinedRoomBuilder::new(room))
        .await;
    let keys = Keys::default();
    let (events, mut sent) = mpsc::unbounded_channel();
    let mut avatars = Avatars::new(
        client.clone(),
        AcctId::new_random(),
        keys.clone(),
        events,
        Some(settings("joined", true)),
        Pictures::new(kyubi_decoder::Decoder::in_process()),
    );
    let asks = ["a", "b", "c", "d", "e", "f", "g", "h"].map(|id| {
        let uri = OwnedMxcUri::from(format!("mxc://example.org/{id}"));
        anew(keys.avatar(&uri), Some(keys.room(room)))
    });
    avatars.load(&asks);
    avatars.stop().await;
    let before = asked(&server).await;
    drop(avatars);
    // No load holds the events' sender any more.
    while sent.try_recv().is_ok() {}
    assert!(matches!(
        sent.try_recv(),
        Err(mpsc::error::TryRecvError::Disconnected)
    ));
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(asked(&server).await, before);
}

/// A homeserver that answers every thumbnail with `answer`, an account in a
/// room there, and the account's loads.
async fn slow(answer: ResponseTemplate) -> Slow<MatrixMockServer> {
    let server = MatrixMockServer::new().await;
    Mock::given(matchers::path_regex("/media/"))
        .respond_with(answer)
        .mount(server.server())
        .await;
    let client = client(&server, vec![MatrixVersion::V1_11]).await;
    let room = room_id!("!joined:example.org");
    server
        .sync_room(&client, JoinedRoomBuilder::new(room))
        .await;
    loads(server, client)
}

/// The loads of an account whose client is `client`, of `server`.
fn loads<S>(server: S, client: Client) -> Slow<S> {
    let keys = Keys::default();
    let (events, sent) = mpsc::unbounded_channel();
    let avatars = Avatars::new(
        client,
        AcctId::new_random(),
        keys.clone(),
        events,
        Some(settings("joined", true)),
        Pictures::new(kyubi_decoder::Decoder::in_process()),
    );
    Slow {
        server,
        keys,
        sent,
        avatars,
    }
}

struct Slow<S> {
    server: S,
    keys: Keys,
    sent: mpsc::UnboundedReceiver<AccountEvent>,
    avatars: Avatars,
}

impl<S> Slow<S> {
    /// Asks for the avatars `names` in the room.
    fn ask(&self, names: impl Iterator<Item = String>) -> Vec<AvatarAsk> {
        let room = self.keys.room(room_id!("!joined:example.org"));
        names
            .map(|name| {
                let uri = OwnedMxcUri::from(format!("mxc://example.org/{name}"));
                anew(self.keys.avatar(&uri), Some(room))
            })
            .collect()
    }
}

/// D1155: what the last frame drew is fetched before what was asked for
/// earlier and waits still.
#[tokio::test(flavor = "multi_thread")]
async fn the_newest_avatars_are_fetched_first() {
    let answer = ResponseTemplate::new(200)
        .set_body_raw(PIXEL, "image/png")
        .set_delay(Duration::from_millis(300));
    let mut slow = slow(answer).await;
    let passed = slow.ask((0..60).map(|n| format!("passed{n}")));
    slow.avatars.load(&passed);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let shown = slow.ask((0..4).map(|n| format!("shown{n}")));
    slow.avatars.load(&shown);
    let mut came = 0;
    while came < 64 {
        let event = tokio::time::timeout(Duration::from_secs(20), slow.sent.recv())
            .await
            .expect("the loads go on");
        came += usize::from(matches!(event, Some(AccountEvent::Avatar { .. })));
    }
    let order = asked(&slow.server).await;
    assert_eq!(order.len(), 64);
    let last = order
        .iter()
        .rposition(|path| path.contains("/shown"))
        .expect("they were asked for");
    assert!(last < 56, "{last} of 64");
}

/// D1155: at most 256 wait. Those that don't are named, and no others.
#[tokio::test(flavor = "multi_thread")]
async fn avatars_beyond_the_limit_are_put_off_and_named() {
    let answer = ResponseTemplate::new(200)
        .set_body_raw(PIXEL, "image/png")
        .set_delay(Duration::from_secs(60));
    let mut slow = slow(answer).await;
    let first = slow.ask((0..200).map(|n| format!("first{n}")));
    slow.avatars.load(&first);
    assert!(slow.sent.try_recv().is_err(), "they all may wait");
    let second = slow.ask((0..100).map(|n| format!("second{n}")));
    slow.avatars.load(&second);
    let Ok(AccountEvent::AvatarsPutOff { wants }) = slow.sent.try_recv() else {
        panic!("some are put off");
    };
    // Up to four may have begun already, and then as many more may wait.
    assert!((40..=44).contains(&wants.len()), "{}", wants.len());
    // And those may be among the last.
    let last = first
        .get(200 - wants.len() - 4..)
        .expect("200 were asked for");
    assert!(
        wants
            .iter()
            .all(|want| last.iter().any(|ask| ask.want == *want)),
        "the last of the older batch"
    );
    slow.avatars.stop().await;
}

/// D1155: an account that has the images in its store shows what is on the
/// screen first too, puts off what is too many, and asks for none.
#[tokio::test(flavor = "multi_thread")]
async fn stored_avatars_keep_to_the_order_and_the_limit() {
    // The store in memory keeps too few.
    let fixture = Fixture::new().await;
    let client = build_client(&fixture.spec())
        .await
        .expect("the client is built");
    restore(&client).await;
    let room = JoinedRoomBuilder::new(room_id!("!joined:example.org"));
    fixture.server.sync_room(&client, room).await;
    media(&fixture.server).await;
    let mut slow = loads(fixture, client);
    let passed = slow.ask((0..250).map(|n| format!("passed{n}")));
    let more = slow.ask((0..250).map(|n| format!("more{n}")));
    let shown = slow.ask((0..4).map(|n| format!("shown{n}")));
    for part in [&passed, &more, &shown] {
        slow.avatars.load(part);
        let mut came = 0;
        while came < part.len() {
            let event = tokio::time::timeout(Duration::from_secs(20), slow.sent.recv())
                .await
                .expect("the loads go on");
            came += usize::from(matches!(event, Some(AccountEvent::Avatar { .. })));
        }
    }
    let before = asked(&slow.server.server).await.len();
    assert_eq!(before, 504);

    for part in [&passed, &more, &shown] {
        slow.avatars.load(part);
    }
    let mut came = Vec::new();
    let mut put_off = 0;
    while came.len() + put_off < 504 {
        match tokio::time::timeout(Duration::from_secs(20), slow.sent.recv()).await {
            Ok(Some(AccountEvent::Avatar { avatar, .. })) => came.push(avatar),
            Ok(Some(AccountEvent::AvatarsPutOff { wants })) => put_off += wants.len(),
            other => panic!("the loads go on: {}", other.is_ok()),
        }
    }
    assert!(put_off > 200, "{put_off}");
    let last = came
        .iter()
        .rposition(|avatar| shown.iter().any(|ask| ask.want.avatar == *avatar))
        .expect("they came");
    assert!(last * 2 < came.len(), "{last} of {}", came.len());
    assert_eq!(asked(&slow.server.server).await.len(), before, "no request");
}

/// Loads that fail make way for others, and go out in an order of their own
/// and not in that of the list: another account that shows the same room has
/// the same list (D11).
#[tokio::test(flavor = "multi_thread")]
async fn avatars_that_fail_make_way_in_an_order_of_their_own() {
    let answer = ResponseTemplate::new(404)
        .set_body_json(json!({ "errcode": "M_NOT_FOUND", "error": "gone" }));
    let mut slow = slow(answer).await;
    let asks = slow.ask((0..24).map(|n| format!("n{n}-")));
    slow.avatars.load(&asks);
    tokio::time::sleep(A_WHILE).await;
    let order = asked(&slow.server).await;
    assert_eq!(order.len(), 24, "each was asked for");
    // Four at a time could pass each other by a few places.
    let moved = (0..24_usize)
        .filter(|n| {
            let name = format!("/n{n}-");
            let at = order.iter().position(|path| path.contains(&name));
            at.is_some_and(|at| at.abs_diff(*n) > 4)
        })
        .count();
    assert!(moved > 0, "the order of the list");
}

/// D1155: one asked for anew while it is fetched begins no second request,
/// and is tried once more when it did not come.
#[tokio::test(flavor = "multi_thread")]
async fn an_avatar_asked_for_anew_is_tried_once_more() {
    let answer = ResponseTemplate::new(404)
        .set_body_json(json!({ "errcode": "M_NOT_FOUND", "error": "gone" }))
        .set_delay(Duration::from_millis(600));
    let mut slow = slow(answer).await;
    let asks = slow.ask(std::iter::once("one".to_owned()));
    slow.avatars.load(&asks);
    while asked(&slow.server).await.is_empty() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    slow.avatars.load(&asks);
    slow.avatars.load(&asks);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(asked(&slow.server).await.len(), 1, "one at a time");
    tokio::time::sleep(A_WHILE + A_WHILE).await;
    assert_eq!(asked(&slow.server).await.len(), 2, "once more, and no more");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thumbnail_over_the_limit_is_neither_shown_nor_kept() {
    let server = MatrixMockServer::new().await;
    let mut big = PIXEL.to_vec();
    big.resize(8 * 1024 * 1024 + 1, 0);
    Mock::given(matchers::path_regex("/media/"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(big, "image/png"))
        .mount(server.server())
        .await;
    let client = client(&server, vec![MatrixVersion::V1_11]).await;
    let room = room_id!("!joined:example.org");
    server
        .sync_room(&client, JoinedRoomBuilder::new(room))
        .await;
    let uri = mxc_uri!("mxc://example.org/big");
    for times in 1..=2 {
        assert_eq!(
            load(&client, room, uri, settings("joined", true)).await,
            None
        );
        assert_eq!(asked(&server).await.len(), times, "it is not cached");
    }
}

/// Only the account's own avatar loads without a room, and `never` holds it
/// back too.
#[tokio::test(flavor = "multi_thread")]
async fn only_the_own_avatar_loads_without_a_room() {
    let server = MatrixMockServer::new().await;
    media(&server).await;
    let client = client(&server, vec![MatrixVersion::V1_11]).await;
    let user = client.user_id().expect("it is logged in").to_owned();
    Mock::given(matchers::path_regex("^/_matrix/client/v3/profile/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "avatar_url": "mxc://example.org/own",
            "displayname": "Own",
        })))
        .mount(server.server())
        .await;
    for (autoload, loads) in [("never", false), ("joined", true)] {
        let keys = Keys::default();
        let (events, mut sent) = mpsc::unbounded_channel();
        let mut avatars = Avatars::new(
            client.clone(),
            AcctId::new_random(),
            keys.clone(),
            events,
            Some(settings(autoload, true)),
            Pictures::new(kyubi_decoder::Decoder::in_process()),
        );
        avatars.own_profile().await;
        let mut own = None;
        while let Ok(AccountEvent::Profile(profile)) = sent.try_recv() {
            assert_eq!(profile.user_id, user.as_str());
            own = profile.face.avatar;
        }
        let own = own.expect("the profile names an avatar");
        assert_eq!(own, keys.avatar(mxc_uri!("mxc://example.org/own")));
        let other = keys.avatar(mxc_uri!("mxc://example.org/other"));
        avatars.load(&[other, own].map(|avatar| anew(avatar, None)));
        let mut shown = Vec::new();
        while let Ok(Some(event)) = tokio::time::timeout(A_WHILE, sent.recv()).await {
            if let AccountEvent::Avatar { avatar, .. } = event {
                shown.push(avatar);
            }
        }
        assert_eq!(shown, if loads { vec![own] } else { Vec::new() });
    }
    let path = "/_matrix/client/v1/media/thumbnail/example.org/own";
    assert_eq!(asked(&server).await, [path]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_homeserver_without_authenticated_media_is_asked_for_none() {
    let server = MatrixMockServer::new().await;
    media(&server).await;
    let client = client(&server, vec![MatrixVersion::V1_5]).await;
    let room = room_id!("!joined:example.org");
    server
        .sync_room(&client, JoinedRoomBuilder::new(room))
        .await;
    let uri = mxc_uri!("mxc://other.example.net/face");
    assert_eq!(load(&client, room, uri, settings("all", true)).await, None);
    let file = encrypted_file(&server, b"keys", Duration::ZERO).await;
    fetch(&client, file)
        .await
        .expect_err("nor for an encrypted file");
    assert_eq!(asked(&server).await, Vec::<String>::new());
}

/// Fetches an encrypted file as the SDK fetches a bundle of room keys.
async fn fetch(client: &Client, file: EncryptedFile) -> matrix_sdk::Result<Vec<u8>> {
    let request = MediaRequestParameters {
        source: MediaSource::Encrypted(Box::new(file)),
        format: MediaFormat::File,
    };
    client.media().get_media_content(&request, false).await
}

/// Puts `plain`, encrypted, on the homeserver, which answers it after
/// `delay`, and gives the file that names it with the keys of its
/// encryption.
async fn encrypted_file(server: &MatrixMockServer, plain: &[u8], delay: Duration) -> EncryptedFile {
    let mut reader = Cursor::new(plain);
    let mut encryptor = AttachmentEncryptor::new(&mut reader);
    let mut content = Vec::new();
    encryptor.read_to_end(&mut content).expect("it encrypts");
    let mut file = serde_json::to_value(encryptor.finish()).expect("the keys serialise");
    file["url"] = json!("mxc://example.org/file");
    Mock::given(matchers::path(
        "/_matrix/client/v1/media/download/example.org/file",
    ))
    .respond_with(
        ResponseTemplate::new(200)
            .set_body_raw(content, "application/octet-stream")
            .set_delay(delay),
    )
    .mount(server.server())
    .await;
    serde_json::from_value(file).expect("a file")
}

#[tokio::test(flavor = "multi_thread")]
async fn an_encrypted_file_is_decrypted_and_checked() {
    let server = MatrixMockServer::new().await;
    let client = client(&server, vec![MatrixVersion::V1_11]).await;
    let plain = b"the keys of a room's history";
    let file = encrypted_file(&server, plain, Duration::ZERO).await;
    assert_eq!(
        fetch(&client, file.clone()).await.expect("it decrypts"),
        plain
    );
    assert_eq!(
        asked(&server).await,
        ["/_matrix/client/v1/media/download/example.org/file"]
    );

    // Another file's hash does not fit this content.
    let mut other = serde_json::to_value(&file).expect("a file serialises");
    other["hashes"]["sha256"] = json!("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
    let other = serde_json::from_value(other).expect("a file");
    fetch(&client, other).await.expect_err("the hash differs");
}

/// Joining a room waits for the inviter's bundle of room keys, so a server
/// that does not answer must not hold the account.
#[tokio::test(flavor = "multi_thread")]
async fn an_encrypted_file_that_does_not_come_is_given_up_on() {
    let server = MatrixMockServer::new().await;
    let client = client_with(
        &server,
        vec![MatrixVersion::V1_11],
        AuthenticatedMedia::with_file_timeout(Duration::from_millis(200)),
    )
    .await;
    let file = encrypted_file(&server, b"keys", Duration::from_secs(120)).await;
    tokio::time::timeout(Duration::from_secs(30), fetch(&client, file))
        .await
        .expect("it gives up by itself")
        .expect_err("nothing came");
}
