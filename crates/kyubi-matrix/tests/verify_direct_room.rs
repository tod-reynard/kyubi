// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A verification request goes only into a direct room the account already
//! shares with the other user
//! ([accounts-and-crypto.md, Verification](../../../docs/accounts-and-crypto.md#verification);
//! [D47](../../../docs/architecture.md#decision-records)).
//!
//! D47 has kyubi make the direct room itself and wait for the other user's
//! join and for `m.direct` before it sends the request. When that wait ends
//! and what a cancel of it undoes are core decisions not yet specified
//! (TODO.md, "The wait before a verification request in a new direct
//! room"), so until then the actor refuses a request to a user it shares no
//! direct room with: no room is made, no request is sent, and the answer is
//! `CryptoError::NoDirectRoom`. With a direct room the SDK knows, the
//! request goes into that room as before, and still no room is made. Both
//! drive an account's actor against `MatrixMockServer`; every ID is
//! synthetic.

use std::sync::Arc;
use std::time::Duration;

use kyubi_core::egress::Stage;
use kyubi_core::network::Environment;
use kyubi_matrix::account::actor::{self, AccountHandle as _, Command, Options, SessionWriter};
use kyubi_matrix::account::crypto::{CryptoError, FlowOutcome, OtherUser, flow_reply};
use kyubi_matrix::account::own_users::OwnUsers;
use kyubi_matrix::account::{AccountDirs, ClientSpec, build_client, url_parts};
use kyubi_matrix::storage::{AcctId, FileStore, NetworkPolicy, SecretStore, StoreKey};
use matrix_sdk::authentication::matrix::MatrixSession;
use matrix_sdk::ruma::{event_id, owned_device_id, room_id, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{body_string_contains, method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use matrix_sdk::{Client, SessionMeta, SessionTokens};
use matrix_sdk_base::crypto::vodozemac::Ed25519SecretKey;
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_test::event_factory::EventFactory;
use matrix_sdk_test::test_json::keys_query_sets::KeyQueryResponseTemplate;

/// The other user, who has a cross-signing identity.
const CAROL: &str = "@carol:hs.test";

/// A restored client of `@alice:hs.test` on `server`, with its session
/// writer and its temporary directory.
async fn alice(server: &MatrixMockServer) -> (Client, SessionWriter, std::path::PathBuf) {
    let mut raw = [0u8; 8];
    getrandom::fill(&mut raw).expect("randomness");
    let dir = std::env::temp_dir().join(format!(
        "kyubi-t0-verify-direct-room-{:016x}",
        u64::from_le_bytes(raw)
    ));
    let acct = AcctId::new_random();
    let store = FileStore::new(&dir.join("secrets")).expect("fixture store");
    let key = StoreKey::create(&store, acct).expect("store key");
    let dirs = AccountDirs::new(&dir.join("data"), &dir.join("cache"), acct);
    let uri = server.uri();
    let harness = [url_parts(&uri, "harness").expect("harness URL")];
    let spec = ClientSpec {
        homeserver: &uri,
        network: &NetworkPolicy::Direct,
        stage: Stage::Account,
        env: Environment::Plain,
        harness: &harness,
        dirs: &dirs,
        store_key: &key,
        socks: None,
        tor: None,
        ipv4_only: false,
        require_tor: false,
        detect_environment: true,
        key_exchange: kyubi_matrix::account::KeyExchange::default(),
        backup_download: kyubi_matrix::account::BackupDownload::Once,
        receive_from: kyubi_matrix::account::ReceiveFrom::CrossSignedOrLegacy,
        send_to: kyubi_matrix::account::SendTo::CrossSignedDevices,
        threading: kyubi_matrix::account::Threading::Off,
        versions: kyubi_matrix::account::Versions::Discover,
    };
    let client = build_client(&spec).await.expect("build");
    client
        .restore_session(MatrixSession {
            meta: SessionMeta {
                user_id: user_id!("@alice:hs.test").to_owned(),
                device_id: owned_device_id!("ALICEDEV"),
            },
            tokens: SessionTokens {
                access_token: "TOKEN".to_owned(),
                refresh_token: None,
            },
        })
        .await
        .expect("restore");
    let writer = SessionWriter {
        store: Arc::new(store) as Arc<dyn SecretStore>,
        data: dir.join("data"),
        acct,
        key: Arc::new(key),
    };
    (client, writer, dir)
}

/// The `/keys/query` answer for Carol: a cross-signing identity, signed
/// with fixed synthetic keys.
fn carol_keys() -> serde_json::Value {
    let response = KeyQueryResponseTemplate::new(user_id!("@carol:hs.test").to_owned())
        .with_cross_signing_keys(
            Ed25519SecretKey::from_slice(b"master12master12master12master12"),
            Ed25519SecretKey::from_slice(b"self1234self1234self1234self1234"),
            Ed25519SecretKey::from_slice(b"user1234user1234user1234user1234"),
        )
        .build_response();
    serde_json::json!({
        "device_keys": response.device_keys,
        "master_keys": response.master_keys,
        "self_signing_keys": response.self_signing_keys,
        "user_signing_keys": response.user_signing_keys,
        "failures": {},
    })
}

/// Mounts what every test here needs: the versions, an empty sliding sync,
/// Carol's keys, and no room creation at all.
async fn mount_common(server: &MatrixMockServer) {
    server
        .mock_versions()
        .with_simplified_sliding_sync()
        .ok()
        .mount()
        .await;
    server
        .mock_sliding_sync()
        .ok_json(serde_json::json!({ "pos": "0" }))
        .mount()
        .await;
    Mock::given(method("POST"))
        .and(path_regex(r"/keys/query$"))
        .and(body_string_contains(CAROL))
        .respond_with(ResponseTemplate::new(200).set_body_json(carol_keys()))
        .named("Carol's keys")
        .mount(server.server())
        .await;
    server
        .mock_create_room()
        .expect_any_access_token()
        .ok()
        .never()
        .named("a room creation")
        .mount()
        .await;
}

/// Starts Alice's actor on `client`, asks it to request Carol's
/// verification and waits for the answer; then stops the actor.
async fn ask_carol(client: Client, writer: SessionWriter, options: Options) -> FlowOutcome {
    let (handle, _events) = actor::start_with(writer.acct, client, writer, options)
        .await
        .expect("the actor starts");
    let (done, answer) = flow_reply();
    handle
        .command(Command::RequestVerification {
            user: OtherUser(user_id!("@carol:hs.test").to_owned()),
            done,
        })
        .expect("the actor runs");
    let outcome = tokio::time::timeout(Duration::from_secs(30), answer)
        .await
        .expect("answered in time")
        .expect("answered");
    let (done, stopped) = tokio::sync::oneshot::channel();
    handle
        .command(Command::Stop { done })
        .expect("the actor runs");
    stopped.await.expect("the actor stopped");
    outcome
}

/// With no direct room shared with Carol, the request is refused with
/// `NoDirectRoom` once her identity is fetched: no room is created and no
/// event is sent.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_to_a_user_who_shares_no_direct_room_makes_no_room() {
    let server = MatrixMockServer::new().await;
    mount_common(&server).await;
    server
        .mock_room_send()
        .expect_any_access_token()
        .ok(event_id!("$request:hs.test"))
        .never()
        .named("a sent event")
        .mount()
        .await;
    let (client, writer, dir) = alice(&server).await;

    let outcome = ask_carol(client, writer, Options::default()).await;
    assert!(
        matches!(outcome, Err(CryptoError::NoDirectRoom)),
        "refused for want of a direct room: {outcome:?}"
    );

    // The mocks' expectations are checked when the server drops.
    drop(server);
    let _removed = std::fs::remove_dir_all(dir);
}

/// Mounts what a direct room with Carol needs, and syncs it into `client`:
/// joined by both and listed in `m.direct`.
async fn share_direct_room(server: &MatrixMockServer, client: &Client) {
    let dm = room_id!("!dm:hs.test");
    let alice_id = user_id!("@alice:hs.test");
    let carol = user_id!("@carol:hs.test");
    let f = EventFactory::new();
    server
        .mock_get_members()
        .expect_any_access_token()
        .ok(vec![
            f.member(alice_id).sender(alice_id).room(dm).into_raw(),
            f.member(carol).sender(carol).room(dm).into_raw(),
        ])
        .mount()
        .await;
    server
        .mock_room_state_encryption()
        .expect_any_access_token()
        .plain()
        .mount()
        .await;
    server
        .mock_sync()
        .ok_and_run(client, |builder| {
            builder
                .add_global_account_data(f.direct().add_user(carol, dm))
                .add_joined_room(
                    JoinedRoomBuilder::new(dm)
                        .add_state_event(f.member(alice_id).sender(alice_id))
                        .add_state_event(f.member(carol).sender(carol)),
                );
        })
        .await;
    assert!(
        client.get_dm_room(carol).is_some(),
        "the SDK counts the room as the direct room with Carol"
    );
}

/// The key queries for Carol the server has had.
async fn carol_queries(server: &MatrixMockServer) -> usize {
    server
        .server()
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|r| {
            r.url.path().ends_with("/keys/query")
                && String::from_utf8_lossy(&r.body).contains(CAROL)
        })
        .count()
}

/// KV-14, KV-17, "When the shell asks": a permit for the key query is none
/// for the request. Carol signs in as another account of the profile while
/// the homeserver still answers the key query for her; the request is
/// refused with `OwnAccount`, and nothing is sent into the direct room.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_that_signs_in_during_the_key_query_is_asked_nothing() {
    let server = MatrixMockServer::new().await;
    Mock::given(method("POST"))
        .and(path_regex(r"/keys/query$"))
        .and(body_string_contains(CAROL))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(carol_keys())
                .set_delay(Duration::from_secs(3)),
        )
        .with_priority(1)
        .named("Carol's keys, slowly")
        .mount(server.server())
        .await;
    mount_common(&server).await;
    server
        .mock_room_send()
        .expect_any_access_token()
        .ok(event_id!("$request:hs.test"))
        .never()
        .named("a request")
        .mount()
        .await;
    let (client, writer, dir) = alice(&server).await;
    share_direct_room(&server, &client).await;
    let own = OwnUsers::new();
    own.record(writer.acct, "default", user_id!("@alice:hs.test"));
    let options = Options {
        own_users: Some(own.profile("default")),
        linked: None,
        ..Options::default()
    };
    let before = carol_queries(&server).await;

    let asked = ask_carol(client, writer, options);
    let signs_in = async {
        while carol_queries(&server).await == before {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        own.record(AcctId::new_random(), "default", user_id!("@carol:hs.test"));
    };
    let (outcome, ()) = tokio::join!(asked, signs_in);
    assert!(
        matches!(outcome, Err(CryptoError::OwnAccount)),
        "refused at the request: {outcome:?}"
    );

    drop(server);
    let _removed = std::fs::remove_dir_all(dir);
}

/// With a direct room shared with Carol, joined by both and listed in
/// `m.direct`, the request is sent into it, once, and the answer names a
/// flow; still no room is created.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_to_a_user_who_shares_a_direct_room_is_sent_there() {
    let server = MatrixMockServer::new().await;
    mount_common(&server).await;
    server
        .mock_room_send()
        .expect_any_access_token()
        .ok(event_id!("$request:hs.test"))
        .expect(1)
        .named("the request")
        .mount()
        .await;
    let (client, writer, dir) = alice(&server).await;
    share_direct_room(&server, &client).await;

    let outcome = ask_carol(client, writer, Options::default()).await;
    assert!(outcome.is_ok(), "the request is sent: {outcome:?}");

    drop(server);
    let _removed = std::fs::remove_dir_all(dir);
}
