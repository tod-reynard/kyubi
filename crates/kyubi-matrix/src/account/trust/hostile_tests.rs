// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A hostile homeserver, played at random against a real `OlmMachine` whose
//! keys are in Kyubi's store (the plan, "Fuzzing and libolm").
//!
//! Hana has two devices and Yuki one. The homeserver has made an identity and
//! a device of its own for each of them. It answers questions about keys with
//! whatever it likes of all it has seen or made, and delivers, holds back,
//! repeats and reorders what devices send each other, under any sender. The
//! people do what people do: they start comparisons, and say yes only where
//! the other person's real device shows the same emoji.
//!
//! After every step Kyubi must not hold a key of the homeserver's for Hana's
//! own or for that of the verified Yuki, nor give a room key to a device of
//! its making under either. That is known here without asking anybody, since
//! the test knows who made which key. What matrix-sdk says is compared too.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};

use kyubi_core::key_verification::same_emoji;
use kyubi_core::own_master::{Key, OwnMaster, to_keep};
use kyubi_core::person::SendTo;
use matrix_sdk::SqliteCryptoStore;
use matrix_sdk::ruma::api::client::keys::upload_signatures::v3::Request as SignatureUploadRequest;
use matrix_sdk::ruma::api::client::sync::sync_events::DeviceLists;
use matrix_sdk::ruma::events::AnyToDeviceEvent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedDeviceId, OwnedUserId, TransactionId, UserId, owned_user_id};
use matrix_sdk_base::crypto::store::CryptoStore as _;
use matrix_sdk_base::crypto::types::requests::{
    AnyOutgoingRequest, OutgoingVerificationRequest, ToDeviceRequest,
};
use matrix_sdk_base::crypto::{
    DecryptionSettings, EncryptionSyncChanges, OlmMachine, OlmMachineBuilder, OwnUserIdentityData,
    Sas, SasState, TrustRequirement, Verification,
};
use matrix_sdk_test::ruma_response_from_json;
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::test_runner::{RngSeed, TestRunner};
use serde_json::{Map, Value, json};

use super::judge::{self, Judge};
use super::signed::spelled;
use super::{Compared, TrustStore, named_keys};
use crate::storage::{AcctId, FileStore, StoreKey};

static HANA: LazyLock<OwnedUserId> = LazyLock::new(|| owned_user_id!("@hana:hs.test"));
static YUKI: LazyLock<OwnedUserId> = LazyLock::new(|| owned_user_id!("@yuki:hs.test"));

/// Who takes part. The first is the account under test.
static DEVICES: LazyLock<[(&UserId, OwnedDeviceId, bool); 5]> = LazyLock::new(|| {
    [
        (&**HANA, "HANADEVICE".into(), true),
        (&**HANA, "HANASECOND".into(), true),
        (&**YUKI, "YUKIDEVICE".into(), true),
        (&**HANA, "HANAFALSE".into(), false),
        (&**YUKI, "YUKIFALSE".into(), false),
    ]
});
const TESTED: usize = 0;

/// What the homeserver has of one side's keys: the honest side, or its own.
#[derive(Clone, Default)]
struct Keys {
    cross: BTreeMap<OwnedUserId, [Value; 3]>,
    devices: BTreeMap<OwnedUserId, BTreeMap<String, Value>>,
}

const PARTS: [&str; 3] = ["master_keys", "self_signing_keys", "user_signing_keys"];

/// A message on its way.
#[derive(Clone)]
struct Letter {
    from: OwnedUserId,
    to: usize,
    event_type: String,
    content: Value,
}

/// How often what came about.
#[derive(Default, Debug)]
struct Seen {
    own_by_both: usize,
    own_by_sdk_alone: usize,
    person_by_both: usize,
    person_by_sdk_alone: usize,
    false_own_offered: usize,
    compared: usize,
    other_emoji: usize,
    fooled: usize,
}

struct World {
    machines: Vec<OlmMachine>,
    store: Arc<TrustStore>,
    dir: PathBuf,
    honest: Keys,
    hostile: Keys,
    /// The master keys that Hana's and Yuki's own devices made.
    real: BTreeMap<OwnedUserId, BTreeSet<[u8; 32]>>,
    one_time: BTreeMap<(OwnedUserId, String), Map<String, Value>>,
    letters: Vec<Letter>,
    /// The emoji that a comparison showed first, by flow, at the account
    /// under test.
    shown: HashMap<String, Vec<u8>>,
    agreed: HashMap<String, (Vec<u8>, Vec<u8>)>,
    /// All emoji that somebody has seen, and on which device.
    seen: HashSet<(usize, Vec<u8>)>,
    over: HashSet<String>,
}

impl Drop for World {
    fn drop(&mut self) {
        let _left = std::fs::remove_dir_all(&self.dir);
    }
}

/// Puts the signatures of `from` beside those of `into`.
fn add_signatures(into: &mut Value, from: &Value) {
    let Some(from) = from.get("signatures").and_then(Value::as_object) else {
        return;
    };
    for (user, theirs) in from {
        for (name, signature) in theirs.as_object().into_iter().flatten() {
            into["signatures"][user][name] = signature.clone();
        }
    }
}

fn master_bytes(master: &Value) -> Option<[u8; 32]> {
    let keys = master.get("keys")?.as_object()?;
    let key = spelled(keys.values().next()?.as_str()?)?;
    Some(super::signed::bytes(key))
}

fn emoji_of(sas: &Sas) -> Option<Vec<u8>> {
    match sas.state() {
        SasState::KeysExchanged {
            emojis: Some(emoji),
            ..
        } => Some(Vec::from(emoji.indices)),
        _ => None,
    }
}

impl World {
    async fn new(own_identity_at: usize) -> Self {
        let acct = AcctId::new_random();
        let dir = std::env::temp_dir().join(format!("kyubi-hostile-{acct}"));
        let secrets = FileStore::new(&dir.join("secrets")).expect("a fixture store");
        let key = StoreKey::create(&secrets, acct).expect("a key");
        let inner = SqliteCryptoStore::open(dir.join("keys"), None).await;
        let store = Arc::new(TrustStore::new(inner.expect("a fresh store"), key));
        let mut machines = Vec::new();
        for (at, (user, device, _)) in DEVICES.iter().enumerate() {
            let machine = OlmMachineBuilder::new(user, device);
            let machine = if at == TESTED {
                machine.with_crypto_store(Arc::clone(&store))
            } else {
                machine
            };
            machines.push(machine.build().await.expect("the machine starts"));
        }
        let mut world = Self {
            machines,
            store,
            dir,
            honest: Keys::default(),
            hostile: Keys::default(),
            real: BTreeMap::new(),
            one_time: BTreeMap::new(),
            letters: Vec::new(),
            shown: HashMap::new(),
            agreed: HashMap::new(),
            seen: HashSet::new(),
            over: HashSet::new(),
        };
        for at in 0..DEVICES.len() {
            world.requests(at, None).await;
        }
        for at in [own_identity_at, 2, 3, 4] {
            world.makes_identity(at).await;
        }
        for at in 0..DEVICES.len() {
            world.follows(at).await;
            world.requests(at, None).await;
        }
        world
    }

    fn side(&mut self, at: usize) -> &mut Keys {
        if DEVICES[at].2 {
            &mut self.honest
        } else {
            &mut self.hostile
        }
    }

    /// The device makes a new identity for its user.
    async fn makes_identity(&mut self, at: usize) {
        let machine = self.machines[at].clone();
        let made = machine.bootstrap_cross_signing(true).await;
        let made = made.expect("an identity");
        if let Some(upload) = made.upload_keys_req {
            self.request(at, upload.request_id(), upload.request(), None)
                .await;
        }
        let keys = made.upload_signing_keys_req;
        let keys = [
            keys.master_key,
            keys.self_signing_key,
            keys.user_signing_key,
        ]
        .map(|key| serde_json::to_value(key.expect("all three")).expect("JSON"));
        let (user, _, real) = &DEVICES[at];
        if *real {
            let master = master_bytes(&keys[0]).expect("a key");
            self.real
                .entry((*user).to_owned())
                .or_default()
                .insert(master);
        }
        self.side(at).cross.insert((*user).to_owned(), keys);
        self.signatures(at, &made.upload_signatures_req);
    }

    /// Takes an upload of signatures.
    fn signatures(&mut self, at: usize, upload: &SignatureUploadRequest) {
        let keys = self.side(at);
        for (user, signed) in &upload.signed_keys {
            for (id, object) in signed {
                let object: Value = serde_json::from_str(object.get()).expect("JSON");
                let device = keys
                    .devices
                    .get_mut(user)
                    .and_then(|devices| devices.get_mut(id));
                if let Some(device) = device {
                    add_signatures(device, &object);
                } else if let Some([master, ..]) = keys.cross.get_mut(user)
                    && master["keys"] == object["keys"]
                {
                    add_signatures(master, &object);
                }
            }
        }
    }

    /// What an honest homeserver would say to this device. The hostile one's
    /// own devices hear of the identity it made for their user.
    fn honest_answer(&self, at: usize) -> Value {
        let mut answer = json!({ "device_keys": {}, "failures": {} });
        let (own, _, real) = &DEVICES[at];
        for user in [&**HANA, &**YUKI] {
            let keys = if *real || user != *own {
                &self.honest
            } else {
                &self.hostile
            };
            if let Some(cross) = keys.cross.get(user) {
                for (part, key) in PARTS.iter().zip(cross) {
                    answer[part][user.as_str()] = key.clone();
                }
            }
            answer["device_keys"][user.as_str()] =
                json!(keys.devices.get(user).cloned().unwrap_or_default());
        }
        answer
    }

    /// An answer made up of anything there is, as `dice` has it.
    fn hostile_answer(&self, at: usize, dice: u64) -> Value {
        let mut dice = Dice(dice);
        let mut answer = self.honest_answer(at);
        for user in [&**HANA, &**YUKI] {
            let other = if user == &**HANA { &**YUKI } else { &**HANA };
            for (at, part) in PARTS.iter().enumerate() {
                let from = match dice.roll(8) {
                    0..3 => continue,
                    3..7 => self.hostile.cross.get(user),
                    _ => self.hostile.cross.get(other),
                };
                let Some(keys) = from else { continue };
                let mut key = keys[at].clone();
                if let Some(real) = self.honest.cross.get(user) {
                    if dice.roll(4) == 0 {
                        add_signatures(&mut key, &real[at]);
                    }
                    // Two keys in one.
                    if dice.roll(6) == 0 {
                        for (name, value) in real[at]["keys"].as_object().into_iter().flatten() {
                            key["keys"][name] = value.clone();
                        }
                    }
                }
                answer[part][user.as_str()] = key;
            }
            let false_ones = self.hostile.devices.get(user).into_iter().flatten();
            for (id, device) in false_ones {
                if dice.roll(2) == 0 {
                    answer["device_keys"][user.as_str()][id] = device.clone();
                }
            }
            if dice.roll(5) == 0
                && let Some(devices) = answer["device_keys"][user.as_str()].as_object_mut()
            {
                let gone = devices.keys().next().cloned();
                gone.map(|id| devices.remove(&id));
            }
        }
        answer
    }

    /// The device hears that both people's keys changed.
    async fn follows(&self, at: usize) {
        self.machines[at]
            .update_tracked_users([&**HANA, &**YUKI])
            .await
            .expect("the store is open");
        self.hears(at, Vec::new(), true).await;
    }

    async fn hears(&self, at: usize, events: Vec<Raw<AnyToDeviceEvent>>, changed: bool) {
        let mut lists = DeviceLists::new();
        if changed {
            lists.changed = vec![HANA.clone(), YUKI.clone()];
        }
        let changes = EncryptionSyncChanges {
            to_device_events: events,
            changed_devices: &lists,
            one_time_keys_counts: &BTreeMap::new(),
            unused_fallback_keys: None,
            next_batch_token: None,
        };
        let settings = DecryptionSettings {
            sender_device_trust_requirement: TrustRequirement::Untrusted,
        };
        // What is hostile may be refused.
        let _taken = self.machines[at]
            .receive_sync_changes(changes, &settings)
            .await;
    }

    /// Sends what the device has to send, the questions about keys answered
    /// with `hostile` where there is one.
    async fn requests(&mut self, at: usize, hostile: Option<u64>) {
        let machine = self.machines[at].clone();
        let requests = machine.outgoing_requests().await;
        for request in requests.expect("the store is open") {
            self.request(at, request.request_id(), request.request(), hostile)
                .await;
        }
        let (user, _, _) = &DEVICES[at];
        let missing = machine.get_missing_sessions(std::iter::once(*user)).await;
        if let Some((id, claim)) = missing.expect("the store is open") {
            let claim = AnyOutgoingRequest::KeysClaim(claim);
            self.request(at, &id, &claim, hostile).await;
        }
    }

    async fn request(
        &mut self,
        at: usize,
        id: &TransactionId,
        request: &AnyOutgoingRequest,
        hostile: Option<u64>,
    ) {
        use matrix_sdk::ruma::api::client as api;
        let machine = self.machines[at].clone();
        let (user, device, _) = &DEVICES[at];
        let sent = match request {
            AnyOutgoingRequest::KeysUpload(upload) => {
                if let Some(keys) = &upload.device_keys {
                    let keys: Value = keys.deserialize_as_unchecked().expect("JSON");
                    let devices = self.side(at).devices.entry((*user).to_owned()).or_default();
                    devices.insert(device.to_string(), keys);
                }
                let one_time = self
                    .one_time
                    .entry(((*user).to_owned(), device.to_string()))
                    .or_default();
                for (name, key) in &upload.one_time_keys {
                    let key: Value = key.deserialize_as_unchecked().expect("JSON");
                    one_time.insert(name.to_string(), key);
                }
                let counts = json!({ "one_time_key_counts": { "signed_curve25519": 50 } });
                let answer: api::keys::upload_keys::v3::Response = ruma_response_from_json(&counts);
                machine.mark_request_as_sent(id, &answer).await
            }
            AnyOutgoingRequest::KeysQuery(_) => {
                let answer = match hostile {
                    Some(dice) => self.hostile_answer(at, dice),
                    None => self.honest_answer(at),
                };
                let answer: api::keys::get_keys::v3::Response = ruma_response_from_json(&answer);
                machine.mark_request_as_sent(id, &answer).await
            }
            AnyOutgoingRequest::KeysClaim(claim) => {
                let mut keys = json!({});
                for (user, devices) in &claim.one_time_keys {
                    for device in devices.keys() {
                        let all = self.one_time.get_mut(&(user.clone(), device.to_string()));
                        let first = all.and_then(|all| {
                            let name = all.keys().next()?.clone();
                            let key = all.remove(&name)?;
                            Some((name, key))
                        });
                        if let Some((name, key)) = first {
                            keys[user.as_str()][device.as_str()] = json!({ (name): key });
                        }
                    }
                }
                let answer = json!({ "failures": {}, "one_time_keys": keys });
                let answer: api::keys::claim_keys::v3::Response = ruma_response_from_json(&answer);
                machine.mark_request_as_sent(id, &answer).await
            }
            AnyOutgoingRequest::ToDeviceRequest(letters) => {
                self.post(at, letters);
                let answer: api::to_device::send_event_to_device::v3::Response =
                    ruma_response_from_json(&json!({}));
                machine.mark_request_as_sent(id, &answer).await
            }
            AnyOutgoingRequest::SignatureUpload(upload) => {
                self.signatures(at, upload);
                let answer: api::keys::upload_signatures::v3::Response =
                    ruma_response_from_json(&json!({ "failures": {} }));
                machine.mark_request_as_sent(id, &answer).await
            }
            AnyOutgoingRequest::RoomMessage(_) => Ok(()),
        };
        // An answer that makes no sense may be refused.
        let _taken = sent;
    }

    /// Takes the letters of a request.
    fn post(&mut self, at: usize, request: &ToDeviceRequest) {
        for (user, devices) in &request.messages {
            for (device, content) in devices {
                let to = serde_json::to_value(device).expect("JSON");
                let to = to.as_str().expect("a name").to_owned();
                for (number, (theirs, id, _)) in DEVICES.iter().enumerate() {
                    if *theirs == *user && number != at && (to == "*" || to == id.as_str()) {
                        self.letters.push(Letter {
                            from: DEVICES[at].0.to_owned(),
                            to: number,
                            event_type: request.event_type.to_string(),
                            content: content.deserialize_as_unchecked().expect("JSON"),
                        });
                    }
                }
            }
        }
    }

    fn send(&mut self, at: usize, request: Option<OutgoingVerificationRequest>) {
        if let Some(OutgoingVerificationRequest::ToDevice(request)) = request {
            self.post(at, &request);
        }
    }

    async fn deliver(&mut self, dice: &mut Dice) {
        if self.letters.is_empty() {
            return;
        }
        // Mostly in their order.
        let at = if dice.roll(4) == 0 {
            dice.roll(self.letters.len())
        } else {
            0
        };
        let mut letter = self.letters[at].clone();
        if dice.roll(8) != 0 {
            self.letters.remove(at);
        }
        if dice.roll(16) == 0 {
            letter.from = [&**HANA, &**YUKI][dice.roll(2)].to_owned();
        }
        self.brings(letter).await;
    }

    async fn brings(&mut self, letter: Letter) {
        let event = json!({
            "sender": letter.from,
            "type": letter.event_type,
            "content": letter.content,
        });
        let event = Raw::new(&event).expect("JSON").cast_unchecked();
        self.hears(letter.to, vec![event], false).await;
    }

    /// Two devices verify each other from start to end, if the homeserver
    /// lets them: now and then it does something else meanwhile.
    async fn verify_each_other(
        &mut self,
        at: usize,
        with: usize,
        dice: &mut Dice,
        seen: &mut Seen,
    ) -> Result<(), TestCaseError> {
        let calm = dice.roll(2) == 0;
        self.begins(at, with).await;
        for _round in 0..8 {
            for at in [at, with] {
                let hostile = (!calm && dice.roll(6) == 0).then(|| dice.next());
                if hostile.is_some() {
                    self.follows(at).await;
                }
                self.requests(at, hostile).await;
                let waiting = std::mem::take(&mut self.letters);
                let (now, later) = waiting
                    .into_iter()
                    .partition::<Vec<_>, _>(|letter| letter.to == at);
                self.letters = later;
                for letter in now {
                    self.brings(letter).await;
                }
                self.goes_on(at, seen).await;
                self.tell(seen).await;
                self.check(seen).await?;
            }
            if !calm && dice.roll(4) == 0 {
                self.deliver(dice).await;
            }
        }
        Ok(())
    }

    /// Somebody at this device starts to verify another device.
    async fn begins(&mut self, at: usize, with: usize) {
        let (user, device, _) = &DEVICES[with];
        let found = self.machines[at].get_device(user, device, None).await;
        if at != with
            && let Ok(Some(device)) = found
        {
            let (_request, letter) = device.request_verification();
            self.send(at, Some(letter));
        }
    }

    /// All comparisons of this device.
    fn comparisons(&self, at: usize) -> Vec<Sas> {
        let requests = [&**HANA, &**YUKI]
            .into_iter()
            .flat_map(|user| self.machines[at].get_verification_requests(user));
        requests
            .filter_map(|request| {
                let (user, flow) = (request.other_user(), request.flow_id().as_str());
                self.machines[at]
                    .get_verification(user, flow)?
                    .sas_v1()
                    .map(|sas| *sas)
            })
            .collect()
    }

    /// Whether a real device of `user`, other than the one in the hand, has
    /// shown these emoji.
    fn shows(&self, at: usize, user: &UserId, emoji: &[u8]) -> bool {
        self.seen.iter().any(|(other, seen)| {
            let (theirs, _, real) = &DEVICES[*other];
            *other != at && *real && *theirs == user && seen == emoji
        })
    }

    /// Does the next thing in each verification of this device.
    async fn goes_on(&mut self, at: usize, seen: &mut Seen) {
        let (_, _, real) = &DEVICES[at];
        for user in [&**HANA, &**YUKI] {
            for request in self.machines[at].get_verification_requests(user) {
                let flow = request.flow_id().as_str().to_owned();
                let sas = self.machines[at]
                    .get_verification(user, &flow)
                    .and_then(Verification::sas_v1);
                let Some(sas) = sas else {
                    if request.is_ready() {
                        if let Ok(Some((_sas, letter))) = request.start_sas().await {
                            self.send(at, Some(letter));
                        }
                    } else if !request.we_started() && !request.is_done() {
                        let letter = request.accept();
                        self.send(at, letter);
                    }
                    continue;
                };
                let Some(there) = emoji_of(&sas) else {
                    if !sas.we_started() {
                        let letter = sas.accept();
                        self.send(at, letter);
                    }
                    continue;
                };
                let shown = if at == TESTED {
                    let first = self.shown.entry(flow.clone());
                    first.or_insert_with(|| there.clone()).clone()
                } else {
                    there.clone()
                };
                self.seen.insert((at, shown.clone()));
                if *real && !self.shows(at, user, &shown) {
                    continue;
                }
                if at == TESTED {
                    if !same_emoji(&shown, &there) {
                        seen.other_emoji += 1;
                        let letter = sas.cancel();
                        self.send(at, letter);
                        continue;
                    }
                    self.agreed.insert(flow, (shown, there));
                }
                let (letters, upload) = sas.confirm().await.expect("the store is open");
                for letter in letters {
                    self.send(at, Some(letter));
                }
                if let Some(upload) = upload {
                    self.signatures(at, &upload);
                }
            }
        }
    }

    /// Tells the store of the comparisons that have ended well, as the
    /// account's actor does.
    async fn tell(&mut self, seen: &mut Seen) {
        for sas in self.comparisons(TESTED) {
            let flow = sas.flow_id().as_str().to_owned();
            if let SasState::Done {
                verified_identities,
                ..
            } = sas.state()
                && self.over.insert(flow.clone())
                && let Some((shown, confirmed)) = self.agreed.remove(&flow)
            {
                seen.compared += 1;
                let covered = verified_identities
                    .iter()
                    .filter(|identity| identity.user_id() == &**HANA)
                    .flat_map(named_keys)
                    .collect();
                let compared = Compared {
                    with: sas.other_user_id().to_owned(),
                    shown,
                    confirmed,
                    covered,
                };
                self.store.compared(&HANA, compared).await;
            }
        }
    }

    fn is_real(&self, user: &UserId, key: Key) -> bool {
        self.real
            .get(user)
            .is_some_and(|keys| keys.contains(&super::signed::bytes(key)))
    }

    /// Looks as the account's watch does, and checks what Kyubi holds.
    async fn check(&self, seen: &mut Seen) -> Result<(), TestCaseError> {
        let inner = self.store.inner();
        let own = inner.get_user_identity(&HANA).await.expect("it is open");
        let record = self.store.record().await.expect("it can be read");
        let sdk = own
            .as_ref()
            .and_then(|own| own.own())
            .is_some_and(OwnUserIdentityData::is_verified);
        let ours: Option<OwnMaster> = own
            .as_ref()
            .and_then(|own| judge::own(&HANA, own, &record, None).ok());
        let ours_key = ours.as_ref().and_then(|own| own.key_for(HANA.as_str()));
        let offered = own.as_ref().and_then(judge::master_of);
        if offered.is_some_and(|key| !self.is_real(&HANA, key)) {
            seen.false_own_offered += 1;
            seen.fooled += usize::from(sdk);
        }
        if let Some(key) = ours_key {
            prop_assert!(self.is_real(&HANA, key), "a false own identity");
        }
        seen.own_by_both += usize::from(sdk && ours.is_some());
        seen.own_by_sdk_alone += usize::from(sdk && ours.is_none());
        if let Some(own) = &ours
            && let Some(write) = to_keep(own, HANA.as_str(), record.own.map(Into::into))
        {
            self.store
                .change(|record| record.own = Some(write.into()))
                .await;
        }
        let yuki = inner.get_user_identity(&YUKI).await.expect("it is open");
        let judge = Judge::new(&HANA, own.as_ref(), ours, &record);
        let verified = yuki.as_ref().and_then(|yuki| judge.verified(&YUKI, yuki));
        let identity = self.machines[TESTED].get_identity(&YUKI, None).await;
        let identity = identity.expect("it is open");
        let sdk = identity.is_some_and(|identity| identity.is_verified());
        seen.person_by_both += usize::from(sdk && verified.is_some());
        seen.person_by_sdk_alone += usize::from(sdk && verified.is_none());
        if let Some(key) = verified {
            prop_assert!(self.is_real(&YUKI, key), "a false Yuki is verified");
            self.store
                .change(|record| {
                    record.people.insert(YUKI.clone(), key.into());
                })
                .await;
        } else if sdk
            && yuki
                .as_ref()
                .and_then(judge::master_of)
                .is_none_or(|key| !self.is_real(&YUKI, key))
        {
            seen.fooled += 1;
        }
        for (user, identity) in [(&**HANA, own.as_ref()), (&**YUKI, yuki.as_ref())] {
            let devices = inner.get_user_devices(user).await.expect("it is open");
            for device in devices.values() {
                let known = DEVICES
                    .iter()
                    .any(|(_, id, real)| *real && **id == *device.device_id());
                let gets = |rule| judge.room_key(device, identity, rule).is_ok();
                if !known {
                    prop_assert!(
                        !gets(SendTo::Verified),
                        "a false device of somebody verified"
                    );
                    prop_assert!(
                        user != &**HANA || !gets(SendTo::CrossSigned),
                        "a false device of the account's own user"
                    );
                }
            }
        }
        Ok(())
    }
}

/// Random numbers out of one.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        // SplitMix64, whose every next number is spread over all bits.
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn roll(&mut self, sides: usize) -> usize {
        let sides = u64::try_from(sides).expect("few sides");
        usize::try_from(self.next() % sides).expect("few sides")
    }
}

async fn play(steps: Vec<u64>, seen: &mut Seen) -> Result<(), TestCaseError> {
    let first = steps.first().copied().unwrap_or_default();
    let mut world = World::new(usize::from(first % 2 == 1)).await;
    world.check(seen).await?;
    for step in steps {
        let mut dice = Dice(step);
        match dice.roll(32) {
            0..8 => world.deliver(&mut dice).await,
            8..14 => {
                let with = 1 + dice.roll(DEVICES.len() - 1);
                let (at, with) = if dice.roll(2) == 0 {
                    (TESTED, with)
                } else {
                    (with, TESTED)
                };
                world.verify_each_other(at, with, &mut dice, seen).await?;
            }
            14..22 => {
                let at = [0, 0, 1, 2, 3, 4][dice.roll(6)];
                world.goes_on(at, seen).await;
            }
            22..25 => {
                let (at, with) = (dice.roll(5), dice.roll(5));
                let (at, with) = if dice.roll(2) == 0 {
                    (0, with)
                } else {
                    (at, 0)
                };
                world.begins(at, with).await;
            }
            25..28 => {
                world.follows(TESTED).await;
                let hostile = (dice.roll(3) != 0).then_some(step);
                world.requests(TESTED, hostile).await;
            }
            28..31 => {
                let at = dice.roll(DEVICES.len());
                world.follows(at).await;
                world.requests(at, None).await;
            }
            _ => {
                if dice.roll(4) == 0 {
                    world.makes_identity([1, 2][dice.roll(2)]).await;
                }
            }
        }
        world.tell(seen).await;
        world.check(seen).await?;
    }
    Ok(())
}

/// A number from the environment, to play longer or otherwise by hand.
fn asked_for(name: &str, otherwise: u32) -> u32 {
    let asked = std::env::var(name).ok();
    asked
        .and_then(|asked| asked.parse().ok())
        .unwrap_or(otherwise)
}

/// Nothing that the homeserver does makes Kyubi take one of its keys for
/// Hana's or for the verified Yuki's. matrix-sdk isn't fooled either, and
/// Kyubi differs with it over nothing that was done as it should be.
/// `HOSTILE_CASES` and `SEED` play more games, and others.
#[test]
fn no_play_of_a_hostile_homeserver_is_believed() {
    let config = ProptestConfig {
        cases: asked_for("HOSTILE_CASES", 10),
        rng_seed: RngSeed::Fixed(asked_for("SEED", 239).into()),
        failure_persistence: None,
        max_shrink_iters: 200,
        ..ProptestConfig::default()
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let seen = std::cell::RefCell::new(Seen::default());
    let played = TestRunner::new(config).run(&vec(any::<u64>(), 20..50), |steps| {
        runtime.block_on(play(steps, &mut seen.borrow_mut()))
    });
    let seen = seen.into_inner();
    if let Err(error) = played {
        panic!("{error}");
    }
    // What the test is about has to come about.
    assert!(seen.own_by_both > 0, "{seen:?}");
    assert!(seen.person_by_both > 0, "{seen:?}");
    assert!(seen.false_own_offered > 0, "{seen:?}");
    assert!(seen.compared > 0, "{seen:?}");
    assert_eq!(seen.fooled, 0, "{seen:?}");
    assert_eq!(seen.own_by_sdk_alone, 0, "{seen:?}");
    assert_eq!(seen.person_by_sdk_alone, 0, "{seen:?}");
    eprintln!("{seen:?}");
}
