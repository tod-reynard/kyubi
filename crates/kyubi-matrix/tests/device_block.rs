// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests that a blocked device gets no room key (D444), with real keys:
//! `OlmMachine`s that talk through matrix-sdk's `MatrixMockServer`. They hold
//! kyubi's copy of matrix-sdk-crypto (`crates/matrix-sdk-crypto`) to the six
//! changes it makes, and fail when a copy of a newer version leaves one out.
//! The last of them blocks a person, with the devices they add later (D1301).
//! Where a key could go out, that is under every value of
//! `security.encryption.send_to`. Alice blocks Bob's tablet;
//! his phone, which stays, is the control. Every identifier is synthetic.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kyubi_matrix::account::SendTo;
use matrix_sdk::encryption::LocalTrust;
use matrix_sdk::encryption::verification::{
    SasState, SasVerification, Verification, VerificationRequestState,
};
use matrix_sdk::ruma::api::client::keys::get_keys;
use matrix_sdk::ruma::events::AnySyncTimelineEvent;
use matrix_sdk::ruma::events::key::verification::VerificationMethod;
use matrix_sdk::ruma::events::room::encrypted::OriginalSyncRoomEncryptedEvent;
use matrix_sdk::ruma::events::room::message::RoomMessageEventContent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{
    DeviceId, OwnedEventId, OwnedUserId, RoomId, UserId, device_id, event_id, room_id, user_id,
};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, Request, ResponseTemplate};
use matrix_sdk::{Client, encryption::identities::Device};
use matrix_sdk_base::crypto::{PersonBlocks, RoomIdentityProvider as _};
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_test::event_factory::EventFactory;
use serde_json::{Value, json};

use crate::mock_server::Server;

const SEND_TO: [SendTo; 3] = [
    SendTo::AllDevices,
    SendTo::CrossSignedDevices,
    SendTo::VerifiedDevices,
];

fn alice_id() -> &'static UserId {
    user_id!("@alice:hs.test")
}

fn bob_id() -> &'static UserId {
    user_id!("@bob:hs.test")
}

fn tablet_id() -> &'static DeviceId {
    device_id!("TABLET")
}

fn phone_id() -> &'static DeviceId {
    device_id!("PHONE")
}

fn tea() -> &'static RoomId {
    room_id!("!tea:hs.test")
}

/// A directory of the test's own, removed at its end.
struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("kyubi-t0-{}", uuid::Uuid::new_v4())))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        drop(std::fs::remove_dir_all(&self.0));
    }
}

/// A message to a device, as it reaches it.
#[derive(Debug)]
struct Sent {
    to: String,
    device: String,
    event: Value,
}

/// What was sent to devices and not handed on yet.
type Traffic = Arc<Mutex<Vec<Sent>>>;

/// Takes what is sent to devices, for [`World::deliver`] to hand on. A message
/// to all of a user's devices is lost: only a device that asks Bob's own other
/// devices for a key sends one, and what they give it is no matter of
/// Alice's.
async fn carry(server: &MatrixMockServer, tokens: [(String, OwnedUserId); 3], traffic: &Traffic) {
    let traffic = Arc::clone(traffic);
    Mock::given(method("PUT"))
        .and(path_regex("/sendToDevice/"))
        .respond_with(move |request: &Request| {
            let token = request.headers.get("authorization");
            let token = token
                .and_then(|token| token.to_str().ok())
                .expect("a token");
            let sender = tokens.iter().find(|(known, _)| known == token);
            let sender = &sender.expect("one of the three").1;
            let path = request.url.path_segments().expect("a path");
            let kind = path.rev().nth(1).expect("a type");
            let body: Value = request.body_json().expect("JSON");
            let mut traffic = traffic.lock().expect("no test panicked");
            for (to, devices) in body["messages"].as_object().expect("messages") {
                for (device, content) in devices.as_object().expect("devices") {
                    traffic.push(Sent {
                        to: to.clone(),
                        device: device.clone(),
                        event: json!({"type": kind, "sender": sender, "content": content}),
                    });
                }
            }
            ResponseTemplate::new(200).set_body_json(json!({}))
        })
        .mount(server.server())
        .await;
}

/// Alice, and Bob with two devices that he signed. Alice has verified him, so
/// both get her keys under every value of `send_to`.
struct World {
    server: Server,
    traffic: Traffic,
    alice: Client,
    tablet: Client,
    phone: Client,
    store: Temp,
    send_to: SendTo,
}

impl World {
    async fn new(send_to: SendTo) -> Self {
        let server = Server::new().await;
        server.mock_crypto_endpoints_preset().await;
        server
            .mock_room_state_encryption()
            .encrypted()
            .mount()
            .await;
        let f = EventFactory::new().room(tea());
        server
            .mock_get_members()
            .ok(vec![
                f.member(alice_id())
                    .event_id(event_id!("$alice:hs.test"))
                    .into_raw(),
                f.member(bob_id())
                    .event_id(event_id!("$bob:hs.test"))
                    .into_raw(),
            ])
            .mount()
            .await;
        let store = Temp::new();
        let alice = alice(&server, send_to, &store).await;
        let [tablet, phone] = [tablet_id(), phone_id()]
            .map(|device| server.client_builder_for_crypto_end_to_end(bob_id(), device));
        let (tablet, phone) = (tablet.build().await, phone.build().await);
        let traffic = Traffic::default();
        let tokens = [&alice, &tablet, &phone].map(|client| {
            let token = client.access_token().expect("signed in");
            (
                format!("Bearer {token}"),
                client.user_id().expect("signed in").to_owned(),
            )
        });
        carry(&server, tokens, &traffic).await;
        let world = Self {
            server,
            traffic,
            alice,
            tablet,
            phone,
            store,
            send_to,
        };
        world.meet().await;
        world
            .join(tea(), &[&world.alice, &world.tablet, &world.phone])
            .await;
        world
    }

    /// Everybody learns of everybody, Bob signs both his devices, and Alice
    /// verifies him.
    async fn meet(&self) {
        for client in [&self.tablet, &self.phone, &self.alice] {
            let everyone = [alice_id(), bob_id()];
            client.update_tracked_users_for_testing(everyone).await;
            self.hear_of(client, bob_id()).await;
        }
        for client in [&self.alice, &self.tablet] {
            let signing = client.encryption().bootstrap_cross_signing(None).await;
            signing.expect("the mock takes the keys");
        }
        self.hear_of(&self.tablet, bob_id()).await;
        let phone = known(&self.tablet, phone_id()).await;
        phone.verify().await.expect("the mock takes the signature");
        for client in [&self.alice, &self.tablet, &self.phone] {
            self.hear_of(client, alice_id()).await;
            self.hear_of(client, bob_id()).await;
        }
        let bob = self.alice.encryption().get_user_identity(bob_id()).await;
        let bob = bob.expect("the store is open").expect("Alice knows Bob");
        bob.verify().await.expect("the mock takes the signature");
        self.hear_of(&self.alice, bob_id()).await;
        for device in [tablet_id(), phone_id()] {
            let device = known(&self.alice, device).await;
            assert!(device.is_verified_with_cross_signing(), "through Bob");
        }
    }

    /// Lets `client` hear that `user`'s devices changed, and ask for them.
    async fn hear_of(&self, client: &Client, user: &UserId) {
        for _ in 0..2 {
            self.server
                .mock_sync()
                .ok_and_run(client, |sync| {
                    sync.add_change_device(user);
                })
                .await;
        }
    }

    async fn join(&self, room: &RoomId, clients: &[&Client]) {
        let f = EventFactory::new().room(room).sender(alice_id());
        for client in clients {
            let mut builder = JoinedRoomBuilder::new(room)
                .add_state_event(f.member(alice_id()))
                .add_state_event(f.room_encryption());
            if clients.len() > 1 {
                builder = builder.add_state_event(f.member(bob_id()).sender(bob_id()));
            }
            self.server.sync_room(client, builder).await;
        }
    }

    /// Alice says something in a room, and it is what the homeserver got.
    async fn say(&self, room: &RoomId) -> Raw<AnySyncTimelineEvent> {
        let id = OwnedEventId::try_from(format!("${}:hs.test", uuid::Uuid::new_v4()));
        let (sent, sending) = self
            .server
            .mock_room_send()
            .ok_with_capture(id.expect("an event ID"), alice_id());
        let sending = sending.mock_once().mount_as_scoped().await;
        let room = self.alice.get_room(room).expect("Alice is in it");
        let text = RoomMessageEventContent::text_plain("Tea at four");
        room.send(text).await.expect("the mock takes it");
        let event = sent.await.expect("it was sent");
        // A guard dropped late in a poll can spin for ever (`mock_server`).
        tokio::task::yield_now().await;
        drop(sending);
        event
    }

    /// Hands `client` what was sent to it, and whether it can then read.
    #[expect(
        clippy::disallowed_methods,
        reason = "what the library itself reads of an invented room is what is tested"
    )]
    async fn reads(&self, client: &Client, event: &Raw<AnySyncTimelineEvent>) -> bool {
        self.deliver(client).await;
        let room = client.get_room(tea()).expect("Bob is in it");
        let read = room
            .decrypt_event(
                event.cast_ref_unchecked::<OriginalSyncRoomEncryptedEvent>(),
                None,
            )
            .await;
        read.expect("the store is open").encryption_info().is_some()
    }

    async fn deliver(&self, client: &Client) {
        let user = client.user_id().expect("signed in").as_str();
        let device = client.device_id().expect("signed in").as_str();
        let waiting: Vec<Sent> = {
            let mut traffic = self.traffic.lock().expect("no test panicked");
            let its = |sent: &mut Sent| sent.to == user && sent.device == device;
            traffic.extract_if(.., its).collect()
        };
        self.server
            .mock_sync()
            .ok_and_run(client, |sync| {
                for sent in waiting {
                    sync.add_to_device_event(sent.event);
                }
            })
            .await;
    }

    /// What was sent to one of Bob's devices and not handed on yet: each
    /// message's type, and the code of one that says a key is withheld.
    fn waiting_for(&self, device: &DeviceId) -> Vec<(String, Option<String>)> {
        let traffic = self.traffic.lock().expect("no test panicked");
        let text = |value: &Value| value.as_str().map(str::to_owned);
        traffic
            .iter()
            .filter(|sent| sent.to == bob_id().as_str() && sent.device == device.as_str())
            .map(|sent| {
                let kind = text(&sent.event["type"]).expect("a type");
                (kind, text(&sent.event["content"]["code"]))
            })
            .collect()
    }

    fn sealed_for(&self, device: &DeviceId) -> usize {
        let waiting = self.waiting_for(device);
        waiting
            .iter()
            .filter(|(kind, _)| kind == "m.room.encrypted")
            .count()
    }

    fn forget_traffic(&self) {
        self.traffic.lock().expect("no test panicked").clear();
    }

    /// Alice blocks the tablet, or lifts its block, as kyubi does.
    async fn set(&self, trust: LocalTrust) {
        let tablet = known(&self.alice, tablet_id()).await;
        tablet
            .set_local_trust(trust)
            .await
            .expect("the store is open");
    }

    async fn blocked(&self) -> bool {
        known(&self.alice, tablet_id()).await.is_blacklisted()
    }

    /// Bob's `device` asks Alice's for the key of `event`, and she answers or
    /// does not.
    async fn asks_for(&self, device: &DeviceId, event: &Raw<AnySyncTimelineEvent>) {
        let content: Value = event.get_field("content").expect("JSON").expect("content");
        let alice = known(&self.tablet_or(device), device_id!("LAPTOP")).await;
        let sender_key = alice.curve25519_key().expect("it has one").to_base64();
        self.server
            .mock_sync()
            .ok_and_run(&self.alice, |sync| {
                sync.add_to_device_event(json!({
                    "type": "m.room_key_request",
                    "sender": bob_id(),
                    "content": {
                        "action": "request",
                        "requesting_device_id": device,
                        "request_id": uuid::Uuid::new_v4().to_string(),
                        "body": {
                            "algorithm": "m.megolm.v1.aes-sha2",
                            "room_id": tea(),
                            "session_id": content["session_id"],
                            "sender_key": sender_key,
                        },
                    },
                }));
            })
            .await;
        // The answer goes out with the next sync.
        self.server
            .mock_sync()
            .ok_and_run(&self.alice, |_| {})
            .await;
    }

    fn tablet_or(&self, device: &DeviceId) -> Client {
        if device == tablet_id() {
            self.tablet.clone()
        } else {
            self.phone.clone()
        }
    }
}

async fn alice(server: &MatrixMockServer, send_to: SendTo, store: &Temp) -> Client {
    server
        .client_builder_for_crypto_end_to_end(alice_id(), device_id!("LAPTOP"))
        .on_builder(|builder| {
            builder
                .sqlite_store(&store.0, None)
                .with_room_key_recipient_strategy(send_to.strategy())
                .with_enable_share_history_on_invite(true)
        })
        .build()
        .await
}

/// A device in `client`'s store, Alice's laptop or one of Bob's.
async fn known(client: &Client, device: &DeviceId) -> Device {
    let user = if device == device_id!("LAPTOP") {
        alice_id()
    } else {
        bob_id()
    };
    let device = client.encryption().get_device(user, device).await;
    device.expect("the store is open").expect("it is known")
}

fn session(event: &Raw<AnySyncTimelineEvent>) -> String {
    let content: Value = event.get_field("content").expect("JSON").expect("content");
    content["session_id"]
        .as_str()
        .expect("it is encrypted")
        .to_owned()
}

/// From the next message on the blocked device gets no key, is told so, and
/// cannot read, while the person's other device can. The room key it had is
/// not used again. What it could read it still can. Once the block is lifted
/// it reads what comes next, and not what was said meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn a_blocked_device_reads_nothing_new_under_any_setting() {
    for send_to in SEND_TO {
        let w = World::new(send_to).await;
        let first = w.say(tea()).await;
        let second = w.say(tea()).await;
        assert_eq!(
            session(&first),
            session(&second),
            "one key while all is well"
        );
        assert!(w.reads(&w.tablet, &second).await, "{send_to:?}");
        assert!(w.reads(&w.phone, &second).await, "{send_to:?}");

        w.set(LocalTrust::BlackListed).await;
        let third = w.say(tea()).await;
        assert_ne!(session(&second), session(&third), "{send_to:?}: a new key");
        assert_eq!(
            w.waiting_for(tablet_id()),
            [(
                "m.room_key.withheld".to_owned(),
                Some("m.blacklisted".to_owned())
            )],
            "{send_to:?}"
        );
        assert!(!w.reads(&w.tablet, &third).await, "{send_to:?}");
        assert!(w.reads(&w.phone, &third).await, "{send_to:?}");
        assert!(
            w.reads(&w.tablet, &first).await,
            "{send_to:?}: it had the key"
        );

        w.set(LocalTrust::Unset).await;
        let fourth = w.say(tea()).await;
        assert!(w.reads(&w.tablet, &fourth).await, "{send_to:?}: lifted");
        assert!(!w.reads(&w.tablet, &third).await, "{send_to:?}: not before");
    }
}

/// A device that was given a key may ask for it again. Once it is blocked it
/// is not answered, also before the next message has made a new key.
#[tokio::test(flavor = "multi_thread")]
async fn a_blocked_device_that_asks_for_a_key_gets_none() {
    for send_to in SEND_TO {
        let w = World::new(send_to).await;
        let said = w.say(tea()).await;
        for device in [tablet_id(), phone_id()] {
            w.forget_traffic();
            w.asks_for(device, &said).await;
            assert_eq!(w.sealed_for(device), 1, "{send_to:?}: answered");
        }
        w.set(LocalTrust::BlackListed).await;
        for (device, answers) in [(tablet_id(), 0), (phone_id(), 1)] {
            w.forget_traffic();
            w.asks_for(device, &said).await;
            assert_eq!(w.sealed_for(device), answers, "{send_to:?}");
        }
    }
}

/// An invitation shares the keys of what was said before with the invited
/// person's devices, but for a blocked one.
#[tokio::test(flavor = "multi_thread")]
async fn a_blocked_device_is_left_out_of_a_rooms_shared_history() {
    for send_to in SEND_TO {
        for blocked in [false, true] {
            let w = World::new(send_to).await;
            let garden = room_id!("!garden:hs.test");
            w.join(garden, &[&w.alice]).await;
            Mock::given(method("GET"))
                .and(path_regex("/room_keys/version$"))
                .respond_with(ResponseTemplate::new(404).set_body_json(json!({
                    "errcode": "M_NOT_FOUND", "error": "No backup"
                })))
                .mount(w.server.server())
                .await;
            Mock::given(method("GET"))
                .and(path_regex("/media/config$"))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                    "m.upload.size": 1_000_000
                })))
                .mount(w.server.server())
                .await;
            for (path, answer) in [
                ("/upload$", json!({"content_uri": "mxc://hs.test/bundle"})),
                ("/invite$", json!({})),
            ] {
                Mock::given(method("POST"))
                    .and(path_regex(path))
                    .respond_with(ResponseTemplate::new(200).set_body_json(answer))
                    .mount(w.server.server())
                    .await;
            }
            if blocked {
                w.set(LocalTrust::BlackListed).await;
            }
            // Bob is no member yet, whatever the mock says of the other room.
            w.say(garden).await;
            w.forget_traffic();
            let room = w.alice.get_room(garden).expect("Alice is in it");
            room.invite_user_by_id(bob_id()).await.expect("invited");
            assert_eq!(w.sealed_for(phone_id()), 1, "{send_to:?}");
            let tablet = usize::from(!blocked);
            assert_eq!(w.sealed_for(tablet_id()), tablet, "{send_to:?} {blocked}");
        }
    }
}

/// Verifying a person's device by comparing emoji marks it as verified, but
/// lifts no block.
#[tokio::test(flavor = "multi_thread")]
async fn a_verification_lifts_no_block() {
    for (before, after) in [
        (LocalTrust::Unset, LocalTrust::Verified),
        (LocalTrust::BlackListed, LocalTrust::BlackListed),
    ] {
        let w = World::new(SendTo::CrossSignedDevices).await;
        w.set(before).await;
        let device = known(&w.alice, tablet_id()).await;
        let methods = vec![VerificationMethod::SasV1];
        let asked = device.request_verification_with_methods(methods).await;
        let asked = asked.expect("the mock takes it");
        w.deliver(&w.tablet).await;
        let bobs = w.tablet.encryption();
        let bobs = bobs
            .get_verification_request(alice_id(), asked.flow_id())
            .await;
        let bobs = bobs.expect("Bob was asked");
        bobs.accept().await.expect("the mock takes it");
        w.back_to_alice().await;
        let alices = asked.start_sas().await.expect("the mock takes it");
        let alices = alices.expect("both can compare emoji");
        w.deliver(&w.tablet).await;
        let VerificationRequestState::Transitioned {
            verification: Verification::SasV1(bobs),
        } = bobs.state()
        else {
            panic!("Bob's side has not begun");
        };
        bobs.accept().await.expect("the mock takes it");
        w.back_to_alice().await;
        w.deliver(&w.tablet).await;
        w.back_to_alice().await;
        assert!(alices.emoji().is_some() && alices.emoji() == bobs.emoji());
        for side in [&alices, &bobs] {
            side.confirm().await.expect("the mock takes it");
        }
        for _ in 0..2 {
            w.back_to_alice().await;
            w.deliver(&w.tablet).await;
        }
        assert!(done(&alices) && done(&bobs), "{before:?}");
        let device = known(&w.alice, tablet_id()).await;
        assert_eq!(device.local_trust_state(), after);
    }
}

fn done(sas: &SasVerification) -> bool {
    matches!(sas.state(), SasState::Done { .. })
}

impl World {
    async fn back_to_alice(&self) {
        self.deliver(&self.alice).await;
    }
}

/// A homeserver that leaves a device out of an answer and names it again later
/// lifts no block, and neither does a new start of kyubi. A device that is not
/// blocked is forgotten, as before.
#[tokio::test(flavor = "multi_thread")]
async fn a_block_outlives_a_homeservers_answers_and_a_new_start() {
    for blocked in [false, true] {
        let mut w = World::new(SendTo::CrossSignedDevices).await;
        if blocked {
            w.set(LocalTrust::BlackListed).await;
        }
        let left_out = Arc::new(AtomicBool::new(true));
        let answers = Arc::clone(&left_out);
        Mock::given(method("POST"))
            .and(path_regex("/keys/query$"))
            .and(move |_: &Request| answers.load(Ordering::SeqCst))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "device_keys": { "@bob:hs.test": {} }
            })))
            .with_priority(1)
            .mount(w.server.server())
            .await;
        w.hear_of(&w.alice, bob_id()).await;
        let encryption = w.alice.encryption();
        let phone = encryption.get_device(bob_id(), phone_id()).await;
        assert!(phone.expect("the store is open").is_none(), "forgotten");
        let tablet = encryption.get_device(bob_id(), tablet_id()).await;
        let tablet = tablet.expect("the store is open");
        assert_eq!(tablet.is_some(), blocked);
        assert!(tablet.is_none_or(|tablet| tablet.is_blacklisted()));
        drop(encryption);

        left_out.store(false, Ordering::SeqCst);
        w.hear_of(&w.alice, bob_id()).await;
        assert_eq!(w.blocked().await, blocked, "named again");
        assert!(!known(&w.alice, phone_id()).await.is_blacklisted());

        w.alice = alice(&w.server, w.send_to, &w.store).await;
        assert_eq!(w.blocked().await, blocked, "started again");
    }
}

/// A block set or lifted while an answer about the person's devices is taken
/// in stays as the user left it. The answer changes both devices, so each is
/// written again from a copy read before; the act falls somewhere in between.
#[tokio::test(flavor = "multi_thread")]
async fn a_block_set_while_an_answer_is_taken_in_stays() {
    let w = World::new(SendTo::CrossSignedDevices).await;
    let mut ask = get_keys::v3::Request::new();
    ask.device_keys.insert(bob_id().to_owned(), Vec::new());
    let answer = w.alice.send(ask).await.expect("the mock answers");
    let bobs = serde_json::to_value(&answer.device_keys[bob_id()]).expect("JSON");
    let round = Arc::new(AtomicU64::new(0));
    let named = Arc::clone(&round);
    Mock::given(method("POST"))
        .and(path_regex("/keys/query$"))
        .respond_with(move |_: &Request| {
            let mut bobs = bobs.clone();
            for device in [tablet_id(), phone_id()] {
                let name = named.fetch_add(1, Ordering::SeqCst);
                bobs[device.as_str()]["unsigned"] =
                    json!({ "device_display_name": name.to_string() });
            }
            ResponseTemplate::new(200)
                .set_body_json(json!({ "device_keys": { "@bob:hs.test": bobs } }))
        })
        .with_priority(1)
        .mount(w.server.server())
        .await;
    let encryption = w.alice.encryption();
    let mut undone = Vec::new();
    for round in 0..40_u64 {
        let trust = if round % 2 == 0 {
            LocalTrust::BlackListed
        } else {
            LocalTrust::Unset
        };
        let act = async {
            tokio::time::sleep(Duration::from_micros(500 + round * 100)).await;
            w.set(trust).await;
        };
        let (asked, ()) = tokio::join!(encryption.request_user_identity(bob_id()), act);
        asked.expect("the mock answers");
        if w.blocked().await != (round % 2 == 0) {
            undone.push(round);
        }
    }
    assert!(undone.is_empty(), "undone in rounds {undone:?}");
    let tablet = known(&w.alice, tablet_id()).await;
    assert_ne!(tablet.display_name(), None, "the answers were taken in");
}

impl World {
    /// The people Alice blocks, as kyubi reaches them.
    async fn blocks(&self) -> PersonBlocks {
        let room = self.alice.get_room(tea()).expect("Alice is in it");
        let own = room.user_identity(alice_id()).await;
        own.expect("she has an identity").person_blocks()
    }

    async fn block_bob(&self, blocked: bool) {
        let set = self.blocks().await.set(bob_id(), blocked).await;
        set.expect("the store is open");
    }

    async fn bob_blocked(&self) -> bool {
        let blocked = self.blocks().await.contains(bob_id()).await;
        blocked.expect("the store is open")
    }

    /// Which of Bob's devices Alice's store has, and whether each is blocked.
    async fn bobs(&self) -> [Option<bool>; 2] {
        let encryption = self.alice.encryption();
        let mut found = [None; 2];
        for (at, device) in [tablet_id(), phone_id()].into_iter().enumerate() {
            let device = encryption.get_device(bob_id(), device).await;
            let device = device.expect("the store is open");
            found[at] = device.map(|device| device.is_blacklisted());
        }
        found
    }

    /// While the switch is on, the homeserver names none of Bob's devices.
    async fn leave_out_bob(&self) -> Arc<AtomicBool> {
        let left_out = Arc::new(AtomicBool::new(true));
        let answers = Arc::clone(&left_out);
        Mock::given(method("POST"))
            .and(path_regex("/keys/query$"))
            .and(move |_: &Request| answers.load(Ordering::SeqCst))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "device_keys": { "@bob:hs.test": {} }
            })))
            .with_priority(1)
            .mount(self.server.server())
            .await;
        left_out
    }
}

/// A person who is blocked gets no key with any device, those that Alice's
/// store learns of only afterwards too, under any setting and after a new
/// start. Lifting the block lifts it from them all.
#[tokio::test(flavor = "multi_thread")]
async fn a_blocked_persons_later_devices_read_nothing_either() {
    for send_to in SEND_TO {
        let mut w = World::new(send_to).await;
        let left_out = w.leave_out_bob().await;
        w.hear_of(&w.alice, bob_id()).await;
        assert_eq!(w.bobs().await, [None; 2], "forgotten");
        w.block_bob(true).await;
        left_out.store(false, Ordering::SeqCst);
        w.hear_of(&w.alice, bob_id()).await;
        assert_eq!(w.bobs().await, [Some(true); 2], "{send_to:?}: new");
        let said = w.say(tea()).await;
        assert!(!w.reads(&w.tablet, &said).await, "{send_to:?}");
        assert!(!w.reads(&w.phone, &said).await, "{send_to:?}");

        w.block_bob(false).await;
        assert!(!w.bob_blocked().await);
        assert_eq!(w.bobs().await, [Some(false); 2]);
        let said = w.say(tea()).await;
        assert!(w.reads(&w.tablet, &said).await, "{send_to:?}: lifted");
        assert!(w.reads(&w.phone, &said).await, "{send_to:?}: lifted");

        w.block_bob(true).await;
        w.alice = alice(&w.server, w.send_to, &w.store).await;
        assert!(w.bob_blocked().await, "started again");
        assert_eq!(w.bobs().await, [Some(true); 2]);
    }
}

/// One device of a blocked person can be let in by itself, and stays so until
/// the person is blocked once more. Lifting the block of the person also lifts
/// one that was set on a device alone.
#[tokio::test(flavor = "multi_thread")]
async fn one_device_of_a_blocked_person_can_be_let_in() {
    let w = World::new(SendTo::CrossSignedDevices).await;
    w.block_bob(true).await;
    assert_eq!(w.bobs().await, [Some(true); 2]);
    w.set(LocalTrust::Unset).await;
    w.hear_of(&w.alice, bob_id()).await;
    assert_eq!(w.bobs().await, [Some(false), Some(true)]);
    assert!(w.bob_blocked().await);
    let said = w.say(tea()).await;
    assert!(w.reads(&w.tablet, &said).await);
    assert!(!w.reads(&w.phone, &said).await);
    w.block_bob(true).await;
    assert_eq!(w.bobs().await, [Some(true); 2], "blocked once more");

    w.block_bob(false).await;
    w.set(LocalTrust::BlackListed).await;
    w.block_bob(false).await;
    assert_eq!(w.bobs().await, [Some(false); 2]);
}

/// A device that comes in while its owner is being blocked is blocked too,
/// whichever is first.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_comes_in_during_the_block_is_blocked() {
    let w = World::new(SendTo::CrossSignedDevices).await;
    let left_out = w.leave_out_bob().await;
    let encryption = w.alice.encryption();
    let blocks = w.blocks().await;
    let mut slipped = Vec::new();
    for round in 0..30_u64 {
        w.block_bob(false).await;
        left_out.store(true, Ordering::SeqCst);
        let asked = encryption.request_user_identity(bob_id()).await;
        asked.expect("the mock answers");
        assert_eq!(w.bobs().await, [None; 2], "forgotten");
        left_out.store(false, Ordering::SeqCst);
        let act = async {
            tokio::time::sleep(Duration::from_micros(500 + round * 150)).await;
            blocks.set(bob_id(), true).await
        };
        let (asked, set) = tokio::join!(encryption.request_user_identity(bob_id()), act);
        asked.expect("the mock answers");
        set.expect("the store is open");
        if w.bobs().await != [Some(true); 2] {
            slipped.push(round);
        }
    }
    assert!(slipped.is_empty(), "not blocked in rounds {slipped:?}");
}

/// Where the list of blocked people does not read, nobody counts as not
/// blocked: no new device is taken in, and the list is not written over.
#[tokio::test(flavor = "multi_thread")]
async fn an_unreadable_list_of_blocked_people_lets_nobody_in() {
    let w = World::new(SendTo::CrossSignedDevices).await;
    let left_out = w.leave_out_bob().await;
    w.hear_of(&w.alice, bob_id()).await;
    let machine = w.alice.olm_machine_for_testing().await.clone();
    let store = machine.expect("Alice is signed in");
    let key = "blocked_users.v1";
    let broken = store.store().set_custom_value(key, b"?".to_vec()).await;
    broken.expect("the store is open");
    left_out.store(false, Ordering::SeqCst);
    w.hear_of(&w.alice, bob_id()).await;
    assert_eq!(w.bobs().await, [None; 2]);
    let blocks = w.blocks().await;
    let _unread = blocks.contains(bob_id()).await.unwrap_err();
    assert!(blocks.set(bob_id(), true).await.is_err());
    assert!(blocks.set(bob_id(), false).await.is_err());
    let kept = store.store().get_custom_value(key).await;
    assert_eq!(kept.expect("the store is open").as_deref(), Some(&b"?"[..]));
}

/// A change that stops half way, at the list of blocked people, leaves every
/// device blocked and never the person without their devices: blocking writes
/// the devices first, and lifting the list.
#[tokio::test(flavor = "multi_thread")]
async fn a_block_that_stops_half_way_leaves_the_devices_blocked() {
    let w = World::new(SendTo::CrossSignedDevices).await;
    let file = w.store.0.join("matrix-sdk-crypto.sqlite3");
    let database = rusqlite::Connection::open(file).expect("the store is a file");
    let refuse = |what: &str, row: &str| {
        database.execute_batch(&format!(
            "DROP TRIGGER IF EXISTS refuse; CREATE TRIGGER refuse BEFORE {what} ON kv \
             WHEN {row}.key = 'blocked_users.v1' BEGIN SELECT RAISE(ABORT, 'full'); END;"
        ))
    };
    refuse("INSERT", "NEW").expect("it is not encrypted");
    let blocks = w.blocks().await;
    assert!(blocks.set(bob_id(), true).await.is_err());
    assert!(!w.bob_blocked().await);
    assert_eq!(w.bobs().await, [Some(true); 2], "the devices come first");

    refuse("DELETE", "OLD").expect("it is not encrypted");
    w.block_bob(true).await;
    assert!(blocks.set(bob_id(), false).await.is_err());
    assert!(w.bob_blocked().await);
    assert_eq!(w.bobs().await, [Some(true); 2], "the devices come last");
}
