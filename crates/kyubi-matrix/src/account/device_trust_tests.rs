// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What an account says of its own devices (D1300), with real cross-signing
//! identities on matrix-sdk's `MatrixMockServer`. Every identifier is
//! synthetic.

use std::time::Duration;

use kyubi_core::device_trust::{DeviceTrust, vouched_for};
use matrix_sdk::Client;
use matrix_sdk::encryption::VerificationState;
use matrix_sdk::ruma::{DeviceId, device_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path};
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use serde_json::json;
use tokio::sync::mpsc;

use super::{DeviceStatus, device_status, watch_status};
use crate::account::actor::AccountEvent;
use crate::account::devices;
use crate::account::rows::Keys;

/// Lets `client` hear that its own user's devices changed, and ask for them.
async fn learn(server: &MatrixMockServer, client: &Client) {
    for _ in 0..2 {
        let sync = server.mock_sync();
        sync.ok_and_run(client, |sync| {
            sync.add_change_device(client.user_id().expect("signed in"));
        })
        .await;
    }
}

/// What the account manager of `client` says of `device`.
async fn listed(client: &Client, device: &DeviceId) -> Option<DeviceTrust> {
    let keys = Keys::default();
    let list = devices::list(client, &keys, false).await.expect("answered");
    let key = keys.device(device);
    let device = list.devices.iter().find(|one| one.key == key);
    device.expect("the server lists it").trust
}

/// The next that is said of the device.
async fn said(events: &mut mpsc::UnboundedReceiver<AccountEvent>) -> DeviceStatus {
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let AccountEvent::Device(status) = events.recv().await.expect("it runs") {
                return status;
            }
        }
    })
    .await
    .expect("something is said of the device")
}

/// A tablet that the account's identity signed, as the homeserver tells it,
/// has not verified that identity. It calls neither itself nor the device
/// the identity came from verified, and says what changed once it has.
#[tokio::test(flavor = "multi_thread")]
async fn a_signature_alone_verifies_no_device_of_ones_own() {
    let server = MatrixMockServer::new().await;
    server.mock_crypto_endpoints_preset().await;
    let (desk, _bob) = server.set_up_alice_and_bob_for_encryption().await;
    let desk_id = desk.device_id().expect("signed in");
    let signing = desk.encryption().bootstrap_cross_signing(None).await;
    signing.expect("the mock takes the keys");
    learn(&server, &desk).await;
    let [tablet_id, lost_id] = [device_id!("TABLET"), device_id!("LOST")];
    let tablet = server.set_up_new_device_for_encryption(&desk, tablet_id, Vec::new());
    let tablet = tablet.await;
    let _lost = server
        .set_up_new_device_for_encryption(&desk, lost_id, Vec::new())
        .await;
    learn(&server, &desk).await;
    let user = desk.user_id().expect("signed in");
    let seen = desk.encryption().get_device(user, tablet_id).await;
    let seen = seen.expect("the store is open").expect("the desk knows it");
    seen.verify().await.expect("the mock takes the signature");
    for client in [&desk, &tablet] {
        learn(&server, client).await;
    }
    let all = [desk_id, tablet_id, lost_id].map(|id| json!({ "device_id": id }));
    Mock::given(method("GET"))
        .and(path("/_matrix/client/v3/devices"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "devices": all })))
        .mount(server.server())
        .await;

    let encryption = tablet.encryption();
    let signed = encryption.verification_state().get();
    assert_eq!(signed, VerificationState::Verified, "the SDK's word");
    let status = device_status(&tablet, signed).await;
    assert_eq!(status, DeviceStatus::Unverified);
    for id in [desk_id, tablet_id] {
        assert_eq!(listed(&tablet, id).await, Some(DeviceTrust::OwnUnverified));
        assert_eq!(listed(&desk, id).await, Some(DeviceTrust::Verified));
    }
    for client in [&desk, &tablet] {
        let lost = listed(client, lost_id).await;
        assert_eq!(lost, Some(DeviceTrust::NotSigned));
    }

    let (events, mut received) = mpsc::unbounded_channel();
    let watch = tokio::spawn(watch_status(tablet.clone(), events));
    assert_eq!(said(&mut received).await, DeviceStatus::Unverified);
    let identity = encryption.get_user_identity(user).await;
    let identity = identity.expect("the store is open").expect("it is known");
    identity.verify().await.expect("the mock takes it");
    assert_eq!(said(&mut received).await, DeviceStatus::Verified);
    for id in [desk_id, tablet_id] {
        assert_eq!(listed(&tablet, id).await, Some(DeviceTrust::Verified));
    }
    // Another identity takes its place, as a homeserver could make one up,
    // and has signed the tablet too: for the SDK nothing changed.
    let reset = desk.encryption().reset_cross_signing().await;
    assert!(reset.expect("the mock takes the keys").is_none());
    learn(&server, &desk).await;
    let seen = desk.encryption().get_device(user, tablet_id).await;
    let seen = seen.expect("the store is open").expect("the desk knows it");
    seen.verify().await.expect("the mock takes the signature");
    learn(&server, &tablet).await;
    assert_eq!(said(&mut received).await, DeviceStatus::Unverified);
    assert_eq!(
        encryption.verification_state().get(),
        VerificationState::Verified,
        "the SDK's word"
    );
    for id in [desk_id, tablet_id] {
        let trust = listed(&tablet, id).await.expect("its keys are known");
        assert!(!vouched_for(trust), "{trust:?}");
    }
    watch.abort();
}
