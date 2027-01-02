// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::person::device_reads`, which tells the
//! person panel whether a device can read what the account sends (component
//! 111 of verification.md; D77), against matrix-sdk-crypto 0.20.1 itself, as
//! kyubi's copy of it patches it (D444); `person_props.rs` checks the module's
//! other functions.
//!
//! Written by an agent that wrote neither the spec nor the proof and did not
//! read the specification functions, from D440 and the library's source.
//! What a device can read is not worked out here: the library is made to
//! share a room key and to answer key requests, and the panel's own answer,
//! through the shell's conversion, is held against what it did. Only the
//! reason for a key held back is told by the design's words, and it must fit
//! the code the library gives the device. Every identifier and key is
//! synthetic. Tested here, verified in `kyubi-core`.
//!
//! Since D444 a device blocked by hand gets no key under any setting and none
//! on request. The session that built that changed the two places here that
//! said otherwise, from D444's words.

use std::collections::{BTreeMap, BTreeSet};
use std::iter::successors;
use std::time::Duration;

use kyubi_core::person::{Cause, DeviceReads, Unsent};
use kyubi_matrix::account::SendTo;
use kyubi_matrix::account::actor::{AccountEvent, Busy};
use kyubi_matrix::account::person::{People, PersonCommand, PersonEvent, PersonIn};
use kyubi_matrix::account::rows::Keys;
use matrix_sdk::Client;
use matrix_sdk::encryption::LocalTrust;
use matrix_sdk::ruma::api::client::keys::claim_keys::v3::Response as KeysClaimed;
use matrix_sdk::ruma::api::client::keys::get_keys::v3::Response as KeysFound;
use matrix_sdk::ruma::api::client::sync::sync_events::DeviceLists;
use matrix_sdk::ruma::api::client::to_device::send_event_to_device::v3::Response as Delivered;
use matrix_sdk::ruma::events::room::message::RoomMessageEventContent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::to_device::DeviceIdOrAllDevices;
use matrix_sdk::ruma::{
    DeviceId, OwnedDeviceId, OwnedUserId, RoomId, TransactionId, UserId, room_id, user_id,
};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk_base::crypto::store::types::CrossSigningKeyExport;
use matrix_sdk_base::crypto::types::requests::{AnyOutgoingRequest, ToDeviceRequest};
use matrix_sdk_base::crypto::vodozemac::{
    Curve25519PublicKey, Curve25519SecretKey, Ed25519SecretKey,
};
use matrix_sdk_base::crypto::{
    DecryptionSettings, EncryptionSettings, EncryptionSyncChanges, OlmError, OlmMachine,
    SessionRecipientCollectionError, TrustRequirement,
};
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_test::event_factory::EventFactory;
use matrix_sdk_test::test_json::keys_query_sets::{
    KeyQueryResponseTemplate, KeyQueryResponseTemplateDeviceOptions,
};
use serde_json::{Value, json};
use tokio::sync::mpsc;

const BOTH: [bool; 2] = [false, true];

/// The other person.
fn ken() -> &'static UserId {
    user_id!("@ken:hs.test")
}

/// The room the panel is opened from.
fn tea() -> &'static RoomId {
    room_id!("!tea:hs.test")
}

/// How the account's own identity came to stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Own {
    /// It has none.
    Missing,
    /// It has one, which this device never verified.
    Unverified,
    /// This device verified it.
    Verified,
    /// This device verified it, and another took its place since.
    Replaced,
}

/// How Ken's identity came to stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Person {
    /// He has none.
    Missing,
    /// He has one the account never verified.
    Unverified,
    /// The account verified the one he has. Where the account's own was
    /// replaced after that, he is not verified any more.
    Verified,
    /// The account verified one, and he has another since.
    Changed,
}

fn next_own(own: Own) -> Option<Own> {
    match own {
        Own::Missing => Some(Own::Unverified),
        Own::Unverified => Some(Own::Verified),
        Own::Verified => Some(Own::Replaced),
        Own::Replaced => None,
    }
}

fn next_person(person: Person) -> Option<Person> {
    match person {
        Person::Missing => Some(Person::Unverified),
        Person::Unverified => Some(Person::Verified),
        Person::Verified => Some(Person::Changed),
        Person::Changed => None,
    }
}

/// Whether the account ever verified a person who came to stand so. Only an
/// account whose own identity is verified can.
fn was_verified(person: Person) -> bool {
    match person {
        Person::Missing | Person::Unverified => false,
        Person::Verified | Person::Changed => true,
    }
}

fn next_trust(trust: LocalTrust) -> Option<LocalTrust> {
    match trust {
        LocalTrust::Unset => Some(LocalTrust::Verified),
        LocalTrust::Verified => Some(LocalTrust::Ignored),
        LocalTrust::Ignored => Some(LocalTrust::BlackListed),
        LocalTrust::BlackListed => None,
    }
}

/// Every local trust state.
fn trusts() -> impl Iterator<Item = LocalTrust> {
    successors(Some(LocalTrust::Unset), |trust| next_trust(*trust))
}

fn next_send_to(send_to: SendTo) -> Option<SendTo> {
    match send_to {
        SendTo::VerifiedDevices => Some(SendTo::CrossSignedDevices),
        SendTo::CrossSignedDevices => Some(SendTo::AllDevices),
        SendTo::AllDevices => None,
    }
}

/// The answer after `reads`, by which the last tests know which they met.
fn next_reads(reads: DeviceReads) -> Option<DeviceReads> {
    match reads {
        DeviceReads::Reads => Some(DeviceReads::NotSigned),
        DeviceReads::NotSigned => Some(DeviceReads::NotVerified),
        DeviceReads::NotVerified => Some(DeviceReads::Blocked),
        DeviceReads::Blocked => Some(DeviceReads::IdentityChanged),
        DeviceReads::IdentityChanged => Some(DeviceReads::OnRequest),
        DeviceReads::OnRequest => Some(DeviceReads::NothingSent(Unsent::NoOwnIdentity)),
        DeviceReads::NothingSent(Unsent::NoOwnIdentity) => {
            Some(DeviceReads::NothingSent(Unsent::OwnUnverified))
        }
        DeviceReads::NothingSent(Unsent::OwnUnverified) => {
            Some(DeviceReads::NothingSent(Unsent::OwnerChanged))
        }
        DeviceReads::NothingSent(Unsent::OwnerChanged) => None,
    }
}

/// A device as the test makes it.
#[derive(Clone, Copy, Debug)]
struct Made {
    /// Its owner's self-signing key signed it.
    signed: bool,
    dehydrated: bool,
    trust: LocalTrust,
    /// What its keys are made from.
    seed: u8,
}

impl Made {
    /// Every kind of device, with its ID. `first` keeps the keys of two
    /// users' devices apart.
    fn all(first: u8) -> BTreeMap<OwnedDeviceId, Self> {
        let mut made = BTreeMap::new();
        for signed in BOTH {
            for dehydrated in BOTH {
                for trust in trusts() {
                    let at = u8::try_from(made.len()).expect("sixteen");
                    let seed = first + 3 * at;
                    let device = Self {
                        signed,
                        dehydrated,
                        trust,
                        seed,
                    };
                    made.insert(format!("DEVICE{seed}").into(), device);
                }
            }
        }
        assert_eq!(made.len(), 16);
        made
    }

    fn signing_key(self) -> Ed25519SecretKey {
        Ed25519SecretKey::from_slice(&[self.seed; 32])
    }

    fn sender_key(self) -> Curve25519PublicKey {
        Curve25519PublicKey::from(&Curve25519SecretKey::from_slice(&[self.seed + 1; 32]))
    }

    /// A one-time key as the homeserver would hand it out.
    fn one_time_key(self, user: &UserId, id: &DeviceId) -> Value {
        let key = Curve25519SecretKey::from_slice(&[self.seed + 2; 32]);
        let mut signed = json!({ "key": Curve25519PublicKey::from(&key).to_base64() });
        // One member and plain ASCII: canonical as it stands.
        let signature = self.signing_key().sign(signed.to_string().as_bytes());
        signed["signatures"] = json!({
            user.as_str(): { format!("ed25519:{id}"): signature.to_base64() }
        });
        json!({ "signed_curve25519:AAAAAQ": signed })
    }
}

/// The private keys of a cross-signing identity: master, self-signing and
/// user-signing.
fn identity(seed: u8) -> [Ed25519SecretKey; 3] {
    [seed, seed + 1, seed + 2].map(|seed| Ed25519SecretKey::from_slice(&[seed; 32]))
}

/// What a homeserver answers to a key query for `user`: the devices, signed
/// by the identity made from `seed`, and that identity if it is `published`.
/// With `verified_by` it has the signature of that user-signing key.
fn keys_of(
    user: &UserId,
    devices: &BTreeMap<OwnedDeviceId, Made>,
    seed: u8,
    published: bool,
    verified_by: Option<(&UserId, &Ed25519SecretKey)>,
) -> KeysFound {
    let [master, self_signing, user_signing] = identity(seed);
    let mut template = KeyQueryResponseTemplate::new(user.to_owned()).with_cross_signing_keys(
        master,
        self_signing,
        user_signing,
    );
    if let Some((by, key)) = verified_by {
        template = template.with_user_verification_signature(by, key);
    }
    for (id, made) in devices {
        let options = KeyQueryResponseTemplateDeviceOptions::new()
            .verified(made.signed)
            .dehydrated(made.dehydrated);
        template = template.with_device(id, &made.sender_key(), &made.signing_key(), options);
    }
    let mut found = template.build_response();
    if !published {
        found.master_keys.clear();
        found.self_signing_keys.clear();
        found.user_signing_keys.clear();
    }
    found
}

/// The account, and what it was made to know of one user.
struct Account {
    client: Client,
    machine: OlmMachine,
    /// Whose devices are looked at: Ken, or the account's own user.
    user: OwnedUserId,
    devices: BTreeMap<OwnedDeviceId, Made>,
    /// The user has an identity.
    published: bool,
    /// The account holds that identity as verified.
    verified: bool,
    /// The account did, and does not any more.
    changed: bool,
}

#[expect(clippy::panic, reason = "test helpers fail the test")]
impl Account {
    /// A fresh account in `!tea` with Ken, with an own identity that stands
    /// as `own`, and the devices of Ken, who stands as `ken_is`, or of the
    /// account's own user.
    async fn new(server: &MatrixMockServer, own: Own, ken_is: Option<Person>) -> Self {
        const OWN: u8 = 10;
        const OWN_LATER: u8 = 20;
        const KENS: u8 = 30;
        const KENS_LATER: u8 = 40;

        let client = server.client_builder().build().await;
        let me = client.user_id().expect("signed in").to_owned();
        let f = EventFactory::new().room(tea());
        let room = JoinedRoomBuilder::new(tea())
            .add_state_event(f.member(&me).sender(&me))
            .add_state_event(f.member(ken()).sender(ken()));
        server.sync_room(&client, room).await;
        let machine = client.olm_machine_for_testing().await.clone();
        let machine = machine.expect("signed in");

        let devices = Made::all(100);
        let none = BTreeMap::new();
        let mine = if ken_is.is_none() { &devices } else { &none };
        let learn = async |found: KeysFound| {
            let txn = TransactionId::new();
            let sent = machine.mark_request_as_sent(&txn, &found).await;
            sent.expect("the keys are well formed");
        };

        learn(keys_of(&me, mine, OWN, own != Own::Missing, None)).await;
        if matches!(own, Own::Verified | Own::Replaced) {
            let [master, self_signing, user_signing] = identity(OWN).map(|key| key.to_base64());
            let imported = machine.import_cross_signing_keys(CrossSigningKeyExport {
                master_key: Some(master),
                self_signing_key: Some(self_signing),
                user_signing_key: Some(user_signing),
            });
            imported.await.expect("they fit the public ones");
        }
        if let Some(ken_is) = ken_is {
            let [_, _, my_user_signing] = identity(OWN);
            let by_me = was_verified(ken_is).then_some((&*me, &my_user_signing));
            let published = ken_is != Person::Missing;
            learn(keys_of(ken(), &devices, KENS, published, by_me)).await;
            if ken_is == Person::Changed {
                learn(keys_of(ken(), &devices, KENS_LATER, true, None)).await;
            }
        }
        if own == Own::Replaced {
            learn(keys_of(&me, mine, OWN_LATER, true, None)).await;
        }

        let (published, verified, was) = match ken_is {
            None => (
                own != Own::Missing,
                own == Own::Verified,
                matches!(own, Own::Verified | Own::Replaced),
            ),
            Some(ken_is) => (
                ken_is != Person::Missing,
                ken_is == Person::Verified && own == Own::Verified,
                was_verified(ken_is),
            ),
        };
        let account = Self {
            client,
            machine,
            user: ken_is.map_or(me, |_| ken().to_owned()),
            devices,
            published,
            verified,
            changed: was && !verified,
        };
        account.check_identity().await;
        account.set_trusts().await;
        account.claim().await;
        account
    }

    fn own_user(&self) -> bool {
        self.user == self.machine.user_id()
    }

    /// The account did come to stand as the test meant it to.
    async fn check_identity(&self) {
        let identity = self.machine.get_identity(&self.user, None).await;
        let identity = identity.expect("the store is open");
        assert_eq!(identity.is_some(), self.published);
        let holds = identity.map(|it| (it.is_verified(), it.has_verification_violation()));
        assert_eq!(holds.unwrap_or_default(), (self.verified, self.changed));
    }

    async fn set_trust(&self, id: &DeviceId, trust: LocalTrust) {
        let device = self.machine.get_device(&self.user, id, None).await;
        let device = device.expect("the store is open").expect("a known device");
        device.set_local_trust(trust).await.expect("it is kept");
    }

    async fn set_trusts(&self) {
        for (id, made) in &self.devices {
            self.set_trust(id, made.trust).await;
        }
    }

    /// Opens an Olm session with each device, so that a key it is not sent is
    /// one the library holds back.
    async fn claim(&self) {
        let missing = async || {
            let users = [&*self.user].into_iter();
            let missing = self.machine.get_missing_sessions(users).await;
            missing.expect("the store is open")
        };
        let (txn, request) = missing().await.expect("no session yet");
        assert_eq!(request.one_time_keys[&self.user].len(), self.devices.len());
        let keys: BTreeMap<&DeviceId, Value> = self
            .devices
            .iter()
            .map(|(id, made)| (&**id, made.one_time_key(&self.user, id)))
            .collect();
        let keys = serde_json::from_value(json!({ self.user.as_str(): keys }));
        let claimed = KeysClaimed::new(keys.expect("one-time keys"));
        let sent = self.machine.mark_request_as_sent(&txn, &claimed).await;
        sent.expect("the keys are well formed");
        assert!(missing().await.is_none(), "a session with every device");
    }

    /// What the panel says of each device where the room keys go to
    /// `send_to`, and of the one the account runs on.
    async fn panel(&self, send_to: SendTo) -> BTreeMap<OwnedDeviceId, (DeviceReads, bool)> {
        let keys = Keys::default();
        let person = PersonIn {
            room: keys.room(tea()),
            user: keys.user(&self.user),
        };
        let (events, mut received) = mpsc::unbounded_channel();
        let mut people = People::new(self.client.clone(), keys, events, Busy::default(), send_to);
        people.command(PersonCommand::Open {
            person,
            cause: Cause::Restored,
        });
        let read = tokio::time::timeout(Duration::from_secs(20), received.recv());
        let read = read.await.expect("a reading in time");
        let Some(AccountEvent::Person(PersonEvent::Read {
            details: Some(details),
            ..
        })) = read
        else {
            panic!("the panel reads the person first");
        };
        people.stop().await;
        details
            .devices
            .iter()
            .map(|device| (device.id.as_str().into(), (device.reads, device.this)))
            .collect()
    }

    /// Makes the library share the key of `room`, new to it, where the keys
    /// go to `send_to`, and lets every device ask for that key.
    async fn send(&self, room: &RoomId, send_to: SendTo) -> Result<Sent, Unsent> {
        let settings = EncryptionSettings {
            sharing_strategy: send_to.strategy(),
            ..EncryptionSettings::default()
        };
        let users = BTreeSet::from([self.machine.user_id(), &self.user]);
        let shared = Box::pin(
            self.machine
                .share_room_key(room, users.into_iter(), settings),
        );
        let requests = match shared.await {
            Ok(requests) => requests,
            Err(OlmError::SessionRecipientCollectionError(error)) => {
                return Err(match error {
                    SessionRecipientCollectionError::CrossSigningNotSetup => Unsent::NoOwnIdentity,
                    SessionRecipientCollectionError::SendingFromUnverifiedDevice => {
                        Unsent::OwnUnverified
                    }
                    SessionRecipientCollectionError::VerifiedUserChangedIdentity(users) => {
                        assert!(users.iter().eq([&self.user]));
                        Unsent::OwnerChanged
                    }
                    SessionRecipientCollectionError::VerifiedUserHasUnsignedDevice(_) => {
                        panic!("kyubi never uses the strategy that says so")
                    }
                });
            }
            Err(error) => panic!("the library failed: {error}"),
        };
        let mut sent = Sent::default();
        for request in &requests {
            for (id, content) in self.messages(request) {
                match request.event_type.to_string().as_str() {
                    "m.room.encrypted" => assert!(sent.given.insert(id)),
                    "m.room_key.withheld" => {
                        let code = content["code"].as_str().expect("a code").to_owned();
                        assert!(sent.withheld.insert(id, code).is_none());
                    }
                    other => panic!("a room key is not shared by {other}"),
                }
            }
            self.delivered(&request.txn_id).await;
        }
        let session = self.write_and_read(room).await;
        sent.answered = self.ask(room, &session).await;
        Ok(sent)
    }

    async fn delivered(&self, txn: &TransactionId) {
        let answer = Delivered::new();
        let sent = self.machine.mark_request_as_sent(txn, &answer).await;
        sent.expect("the library sent it");
    }

    /// The device each message of `request` goes to, all of the user's.
    fn messages(&self, request: &ToDeviceRequest) -> Vec<(OwnedDeviceId, Value)> {
        assert!(request.messages.keys().all(|user| *user == self.user));
        let messages = request.messages.values().flatten();
        messages
            .map(|(to, content)| {
                let DeviceIdOrAllDevices::DeviceId(id) = to else {
                    panic!("a key goes to one device");
                };
                (
                    id.clone(),
                    content.deserialize_as_unchecked().expect("JSON"),
                )
            })
            .collect()
    }

    /// Encrypts a message in `room` and reads it again on the very device
    /// that wrote it. Returns the session it used.
    async fn write_and_read(&self, room: &RoomId) -> String {
        let message = RoomMessageEventContent::text_plain("Tea at four.");
        let written = self.machine.encrypt_room_event(room, message).await;
        let content: Value = written
            .expect("the key is shared")
            .content
            .deserialize_as_unchecked()
            .expect("JSON");
        let session = content["session_id"].as_str().expect("one").to_owned();
        let event = json!({
            "type": "m.room.encrypted",
            "event_id": "$tea:hs.test",
            "sender": self.machine.user_id(),
            "origin_server_ts": 1,
            "content": content,
        });
        let event = Raw::new(&event).expect("JSON").cast_unchecked();
        let read = Box::pin(self.machine.decrypt_room_event(&event, room, &TRUSTING));
        let read = read.await.expect("the writer reads its own message");
        assert!(read.event.json().get().contains("Tea at four."));
        session
    }

    /// Lets every device ask for the key of `session` by an
    /// `m.room_key_request`, and returns those the library answers. A
    /// dehydrated device is not made to: it runs nowhere, and the homeserver
    /// only keeps it (MSC3814). The library has no such rule, and would
    /// answer a request in the name of one the account holds as verified.
    async fn ask(&self, room: &RoomId, session: &str) -> BTreeSet<OwnedDeviceId> {
        let asking = self.devices.iter().filter(|(_, made)| !made.dehydrated);
        let events: Vec<_> = asking
            .map(|(id, _)| {
                let event = json!({
                    "type": "m.room_key_request",
                    "sender": self.user,
                    "content": {
                        "action": "request",
                        "request_id": format!("{room} {id}"),
                        "requesting_device_id": id,
                        "body": {
                            "algorithm": "m.megolm.v1.aes-sha2",
                            "room_id": room,
                            "session_id": session,
                            "sender_key": self.machine.identity_keys().curve25519.to_base64(),
                        },
                    },
                });
                Raw::new(&event).expect("JSON").cast_unchecked()
            })
            .collect();
        assert_eq!(events.len(), 8);
        let changes = EncryptionSyncChanges {
            to_device_events: events,
            changed_devices: &DeviceLists::new(),
            one_time_keys_counts: &BTreeMap::new(),
            unused_fallback_keys: None,
            next_batch_token: None,
        };
        let received = Box::pin(self.machine.receive_sync_changes(changes, &TRUSTING));
        received.await.expect("the requests are well formed");
        let mut answered = BTreeSet::new();
        for request in self.machine.outgoing_requests().await.expect("open") {
            if let AnyOutgoingRequest::ToDeviceRequest(answer) = request.request() {
                assert_eq!(answer.event_type.to_string(), "m.room.encrypted");
                for (id, _) in self.messages(answer) {
                    assert!(answered.insert(id), "one answer to one request");
                }
                self.delivered(request.request_id()).await;
            }
        }
        answered
    }

    /// Why the device is not sent the key, as the design tells the reasons
    /// apart: only what is true of the device, and only what the setting
    /// looks at ("devices the account trusts", "devices their owner's
    /// cross-signing identity signed", "every device that is not
    /// blacklisted"). A block counts under every setting (D444).
    fn reasons(&self, made: Made, send_to: SendTo) -> Vec<DeviceReads> {
        let signed = made.signed && self.published;
        let trusted = made.trust == LocalTrust::Verified || (signed && self.verified);
        let blocked = (made.trust == LocalTrust::BlackListed).then_some(DeviceReads::Blocked);
        let unsigned = (!signed).then_some(DeviceReads::NotSigned);
        let unverified = (!trusted).then_some(DeviceReads::NotVerified);
        let changed = (made.dehydrated && self.changed).then_some(DeviceReads::IdentityChanged);
        let looked_at = match send_to {
            SendTo::VerifiedDevices => vec![blocked, unverified],
            SendTo::CrossSignedDevices => vec![blocked, unsigned],
            SendTo::AllDevices => vec![blocked, unsigned, changed],
        };
        looked_at.into_iter().flatten().collect()
    }

    /// Holds the panel against the library for one setting, in a room of its
    /// own, the `number`th. Returns what the panel said.
    async fn compare(&self, number: usize, send_to: SendTo) -> Vec<DeviceReads> {
        let room = RoomId::parse(format!("!room{number}:hs.test")).expect("a room ID");
        let mut panel = self.panel(send_to).await;
        let said = panel.values().map(|(reads, _)| *reads).collect();
        let sent = self.send(&room, send_to).await;
        if self.own_user() {
            // `Account::write_and_read` read what was sent, if it was.
            let here = panel.remove(self.machine.device_id());
            let reads = match sent {
                Ok(_) => DeviceReads::Reads,
                Err(why) => DeviceReads::NothingSent(why),
            };
            assert_eq!(here, Some((reads, true)), "this device, {send_to:?}");
        }
        assert!(panel.keys().eq(self.devices.keys()), "every device is told");
        for (id, (says, this)) in panel {
            let made = self.devices[&id];
            let case = format!("{made:?} {send_to:?}");
            assert!(!this, "{case}");
            let sent = match &sent {
                Ok(sent) => sent,
                Err(why) => {
                    assert_eq!(says, DeviceReads::NothingSent(*why), "{case}");
                    continue;
                }
            };
            let given = sent.given.contains(&id);
            let code = sent.withheld.get(&id).map(String::as_str);
            let answered = sent.answered.contains(&id);
            assert_eq!(
                given,
                code.is_none(),
                "the library says one of the two: {case}"
            );
            if given {
                assert_eq!(says, DeviceReads::Reads, "{case}");
                assert!(answered || made.dehydrated, "it gets it again: {case}");
            } else if answered {
                assert_eq!(says, DeviceReads::OnRequest, "{case}");
            } else {
                let reasons = self.reasons(made, send_to);
                assert!(reasons.contains(&says), "{says:?}, not {reasons:?}: {case}");
                let blocked = match code {
                    Some("m.blacklisted") => true,
                    Some("m.unverified") => false,
                    code => panic!("held back for another reason, {code:?}: {case}"),
                };
                assert_eq!(says == DeviceReads::Blocked, blocked, "{case}");
            }
        }
        said
    }
}

/// What the library did with one room key.
#[derive(Debug, Default)]
struct Sent {
    /// The devices it sent the key to.
    given: BTreeSet<OwnedDeviceId>,
    /// The devices it told that they get none, with its code.
    withheld: BTreeMap<OwnedDeviceId, String>,
    /// The devices whose request for the key it answered.
    answered: BTreeSet<OwnedDeviceId>,
}

/// Reads whatever can be read.
const TRUSTING: DecryptionSettings = DecryptionSettings {
    sender_device_trust_requirement: TrustRequirement::Untrusted,
};

/// Every way the account's own identity can stand.
fn owns() -> impl Iterator<Item = Own> {
    successors(Some(Own::Missing), |own| next_own(*own))
}

/// Every value of `security.encryption.send_to`.
fn send_tos() -> impl Iterator<Item = SendTo> {
    successors(Some(SendTo::VerifiedDevices), |to| next_send_to(*to))
}

/// The answers `said` never has.
fn never_said(said: &[DeviceReads]) -> Vec<DeviceReads> {
    successors(Some(DeviceReads::Reads), |reads| next_reads(*reads))
        .filter(|reads| !said.contains(reads))
        .collect()
}

/// The panel says of each of Ken's devices what the library does: whether it
/// sends it the room key, or why it does not, or why nothing is sent at all.
/// For each setting, each way the two identities can stand, and devices
/// signed or not, dehydrated or not, in every local trust state. An account
/// that never verified its own identity can have verified nobody, so those
/// cases do not exist.
#[tokio::test(flavor = "multi_thread")]
async fn the_panel_says_what_the_library_does_for_another_persons_devices() {
    let server = MatrixMockServer::new().await;
    let mut said = Vec::new();
    let mut rooms = 0;
    for own in owns() {
        let could_verify = match own {
            Own::Missing | Own::Unverified => false,
            Own::Verified | Own::Replaced => true,
        };
        for ken_is in successors(Some(Person::Missing), |ken| next_person(*ken)) {
            if was_verified(ken_is) && !could_verify {
                continue;
            }
            let account = Box::pin(Account::new(&server, own, Some(ken_is))).await;
            for send_to in send_tos() {
                rooms += 1;
                said.extend(Box::pin(account.compare(rooms, send_to)).await);
            }
        }
    }
    assert_eq!(rooms, (2 * 2 + 2 * 4) * 3);
    // D440 has only "the account's own other devices" get a key they ask for.
    assert_eq!(never_said(&said), [DeviceReads::OnRequest]);
}

/// The same of the account's own user's devices, where a device that is not
/// sent the key may get it by asking: one the account holds as verified gets
/// any key it asks for (D440), unless it is blocked (D444). The device the
/// account runs on is there too, in every trust state.
#[tokio::test(flavor = "multi_thread")]
async fn the_panel_says_what_the_library_does_for_the_own_users_devices() {
    let server = MatrixMockServer::new().await;
    let mut said = Vec::new();
    let mut rooms = 0;
    for own in owns() {
        let account = Box::pin(Account::new(&server, own, None)).await;
        for trust in trusts() {
            account.set_trust(account.machine.device_id(), trust).await;
            for send_to in send_tos() {
                rooms += 1;
                said.extend(Box::pin(account.compare(rooms, send_to)).await);
            }
        }
    }
    assert_eq!(rooms, 4 * 4 * 3);
    // An own identity that was replaced is not verified, and the library
    // names that first.
    let never = [DeviceReads::NothingSent(Unsent::OwnerChanged)];
    assert_eq!(never_said(&said), never);
}
