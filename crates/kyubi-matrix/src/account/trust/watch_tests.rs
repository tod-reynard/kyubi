// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kyubi's record of an account's keys and its answers beside matrix-sdk's
//! (D1414 to D1417), for accounts built by Kyubi's own constructor against
//! matrix-sdk's `MatrixMockServer`, with real keys. What matrix-sdk gets
//! wrong is made by writing it into its store. Every identifier is synthetic.

use std::path::PathBuf;
use std::sync::Mutex;

use kyubi_core::network::Environment;
use kyubi_core::own_master::Came;
use matrix_sdk::ruma::events::secret::request::SecretName;
use matrix_sdk::ruma::{DeviceId, device_id, room_id, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, Request, ResponseTemplate};
use matrix_sdk_base::crypto::secret_storage::SecretStorageKey;
use matrix_sdk_base::crypto::store::types::{BackupDecryptionKey, Changes, IdentityChanges};
use matrix_sdk_base::crypto::vodozemac::Ed25519SecretKey;
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_test::event_factory::EventFactory;
use secrecy::SecretString;
use serde_json::{Value, json};

use super::super::Compared;
use super::super::named_keys;
use super::super::signed::spelled;
use super::*;
use crate::account::recovering::use_key;
use crate::account::{
    AccountDirs, BackupDownload, ClientSpec, KeyExchange, ReceiveFrom, Stage, Threading, Versions,
    restore, url_parts,
};
use crate::storage::registry::NetworkPolicy;
use crate::storage::{AcctId, FileStore, StoreKey};

/// Where the record is kept. A change of it would make every account's first
/// look anew, and take a private key that was sent for one that was found.
const KEPT_UNDER: &str = "identity.evidence.v1";

fn hana() -> &'static UserId {
    user_id!("@hana:hs.test")
}

fn yuki() -> &'static UserId {
    user_id!("@yuki:hs.test")
}

/// One account.
struct Side {
    uri: String,
    user: OwnedUserId,
    device: &'static DeviceId,
    number: u32,
    acct: AcctId,
    dir: PathBuf,
    watch: Watch,
}

impl Drop for Side {
    fn drop(&mut self) {
        let _left = std::fs::remove_dir_all(&self.dir);
    }
}

impl Side {
    /// Signs `user` in at `server` as its client number `number`. The account
    /// makes its identity by itself if it has none.
    async fn new(
        server: &MatrixMockServer,
        user: &UserId,
        device: &'static DeviceId,
        number: u32,
    ) -> Self {
        // Makes the server know the token; the client it would build is not
        // Kyubi's.
        let _unused = server.client_builder_for_crypto_end_to_end(user, device);
        let acct = AcctId::new_random();
        let dir = std::env::temp_dir().join(format!("kyubi-trust-{acct}"));
        let secrets = FileStore::new(&dir.join("secrets")).expect("a fixture store");
        let store_key = StoreKey::create(&secrets, acct).expect("a key");
        let watch = started(&server.uri(), user, device, number, acct, &dir, store_key).await;
        let side = Self {
            uri: server.uri(),
            user: user.to_owned(),
            device,
            number,
            acct,
            dir,
            watch,
        };
        server.mock_sync().ok_and_run(side.client(), |_| {}).await;
        side
    }

    /// Starts anew on the same data.
    async fn restart(&mut self) {
        let secrets = FileStore::new(&self.dir.join("secrets")).expect("a fixture store");
        let store_key = StoreKey::read(&secrets, self.acct)
            .expect("a fixture store")
            .expect("the key is there");
        self.watch = started(
            &self.uri,
            &self.user,
            self.device,
            self.number,
            self.acct,
            &self.dir,
            store_key,
        )
        .await;
    }

    fn client(&self) -> &Client {
        &self.watch.client
    }

    fn store(&self) -> &TrustStore {
        &self.watch.store
    }

    async fn record(&self) -> Record {
        self.store().record().await.expect("it can be read")
    }

    /// The identity of `user` as matrix-sdk has it stored.
    async fn identity(&self, user: &UserId) -> UserIdentityData {
        let identity = self.store().inner().get_user_identity(user).await;
        identity.expect("the store is open").expect("it is known")
    }

    /// Lets the account hear that the keys of `user` changed.
    async fn learns(&self, server: &MatrixMockServer, user: &UserId) {
        for _ in 0..2 {
            server
                .mock_sync()
                .ok_and_run(self.client(), |sync| {
                    sync.add_change_device(user);
                })
                .await;
        }
    }

    /// Shares an encrypted room with Yuki, whose keys it follows from then on.
    async fn meets_yuki(&self, server: &MatrixMockServer) {
        let f = EventFactory::new().room(room_id!("!tea:hs.test"));
        let room = JoinedRoomBuilder::new(room_id!("!tea:hs.test"))
            .add_state_event(f.member(hana()).sender(hana()))
            .add_state_event(f.member(yuki()).sender(yuki()))
            .add_state_event(f.room_encryption().sender(hana()));
        server.sync_room(self.client(), room).await;
        self.learns(server, yuki()).await;
    }

    /// Where the two answers about `look` differ.
    async fn differs(&self, look: Look) -> Vec<Difference> {
        let mut own = self.watch.own().await.expect("it can be read");
        let mine = self.watch.own_master(&mut own).await;
        let reason = mine.as_ref().err().copied();
        let judge = Judge::new(&own.me, own.identity.as_ref(), mine.ok(), &own.record);
        self.watch.look(&look, &own, reason, &judge).await.1
    }

    /// matrix-sdk's store says that the own identity is verified, whatever it
    /// is: what a flaw in a verification would do.
    async fn is_fooled(&self) {
        let identity = self.identity(&self.user).await;
        identity
            .own()
            .expect("it is the own one")
            .mark_as_verified();
        let changed = Changes {
            identities: IdentityChanges {
                changed: vec![identity],
                ..IdentityChanges::default()
            },
            ..Changes::default()
        };
        self.store()
            .save_changes(changed)
            .await
            .expect("it is stored");
    }

    /// The account's user resets their identity at another device of theirs,
    /// or whoever has their password does. Returns that device, which is the
    /// server's client number `number`.
    async fn is_replaced(&self, server: &MatrixMockServer, number: u32) -> Self {
        let other = Self::new(server, &self.user, device_id!("OTHERDEVICE"), number).await;
        cross_sign(other.client()).await;
        self.learns(server, &self.user).await;
        other
    }
}

async fn started(
    uri: &str,
    user: &UserId,
    device: &DeviceId,
    number: u32,
    acct: AcctId,
    dir: &std::path::Path,
    store_key: StoreKey,
) -> Watch {
    let dirs = AccountDirs::new(&dir.join("data"), &dir.join("cache"), acct);
    let harness = [url_parts(uri, "harness").expect("harness URL")];
    let store_key = Arc::new(store_key);
    let spec = ClientSpec {
        homeserver: uri,
        network: &NetworkPolicy::Direct,
        stage: Stage::Account,
        env: Environment::Plain,
        harness: &harness,
        dirs: &dirs,
        store_key: &store_key,
        socks: None,
        tor: None,
        ipv4_only: false,
        require_tor: false,
        detect_environment: true,
        key_exchange: KeyExchange::default(),
        backup_download: BackupDownload::Once,
        receive_from: ReceiveFrom::CrossSignedOrLegacy,
        send_to: SendTo::CrossSignedDevices,
        threading: Threading::Off,
        versions: Versions::Discover,
    };
    let session = matrix_sdk::authentication::matrix::MatrixSession {
        meta: matrix_sdk::SessionMeta {
            user_id: user.to_owned(),
            device_id: device.to_owned(),
        },
        tokens: matrix_sdk::SessionTokens {
            access_token: format!("TOKEN_{number}"),
            refresh_token: None,
        },
    };
    let (client, beside) = restore(&spec, session).await.expect("the account starts");
    client
        .encryption()
        .wait_for_e2ee_initialization_tasks()
        .await;
    Watch::new(client, beside.trust, SendTo::CrossSignedDevices).expect("nobody else looks")
}

async fn server() -> MatrixMockServer {
    let server = MatrixMockServer::new().await;
    let versions = server.mock_versions().with_simplified_sliding_sync();
    versions.ok().mount().await;
    server.mock_crypto_endpoints_preset().await;
    server
}

/// Gives the account of `client` a new identity.
async fn cross_sign(client: &Client) {
    let made = client.encryption().reset_cross_signing().await;
    let asked = made.expect("the mock takes the keys");
    assert!(asked.is_none(), "the mock asks for no password");
}

/// An account that made its identity itself keeps its key, and knows it again
/// after a restart. The two answers about its own things agree.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_identity_made_here_is_the_accounts_own() {
    let server = server().await;
    let mut side = Side::new(&server, hana(), device_id!("HANADEVICE"), 0).await;
    let master = judge::master_of(&side.identity(hana()).await).expect("one master key");
    for _ in 0..2 {
        assert_eq!(side.differs(Look::Own).await, []);
        assert_eq!(side.differs(Look::Person(hana().to_owned())).await, []);
        let record = side.record().await;
        assert!(record.own == Some(master.into()), "the key is kept");
        let held = record.held.map(kyubi_core::own_master::Held::from);
        let made = kyubi_core::own_master::Held {
            gives: master,
            came: Came::Made,
        };
        assert_eq!(held, Some(made));
        side.restart().await;
    }
}

/// An account from before the record has its private key counted as found,
/// once; what is on the disk says nothing in plain text.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_key_from_before_the_record_counts_as_found() {
    let server = server().await;
    let mut side = Side::new(&server, hana(), device_id!("HANADEVICE"), 0).await;
    let inner = side.store().inner();
    let gone = inner.remove_custom_value(KEPT_UNDER).await;
    gone.expect("the store is open");
    side.restart().await;
    let held = side
        .record()
        .await
        .held
        .map(kyubi_core::own_master::Held::from);
    let came = held.map(|held| held.came);
    assert_eq!(came, Some(Came::Found));
    assert_eq!(side.differs(Look::Own).await, []);
    assert!(side.record().await.own.is_some(), "it is kept from now on");

    let kept = side.store().inner().get_custom_value(KEPT_UNDER).await;
    let kept = kept.expect("the store is open").expect("it is there");
    assert!(
        serde_json::from_slice::<Value>(&kept).is_err(),
        "the record is sealed"
    );
}

/// A record that doesn't open is no first look: nothing is taken for found,
/// nothing is written over it, and no answer is given.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_record_that_does_not_open_is_left_alone() {
    let server = server().await;
    let mut side = Side::new(&server, hana(), device_id!("HANADEVICE"), 0).await;
    let broken = b"not sealed by this account".to_vec();
    let stored = side.store().inner();
    let stored = stored.set_custom_value(KEPT_UNDER, broken.clone()).await;
    stored.expect("the store is open");
    side.restart().await;
    assert!(side.store().record().await.is_none());
    assert!(side.watch.own().await.is_none());
    assert!(!side.store().change(|record| record.own = None).await);
    let kept = side.store().inner().get_custom_value(KEPT_UNDER).await;
    assert_eq!(kept.expect("the store is open"), Some(broken));
}

/// An identity that somebody put in the place of the own one is not the
/// account's, though matrix-sdk were to say that it is; and a private key for
/// it that another device sent changes nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_replaced_identity_is_not_the_accounts_own() {
    let server = server().await;
    let side = Side::new(&server, hana(), device_id!("HANADEVICE"), 0).await;
    assert_eq!(side.differs(Look::Own).await, []);
    let other = side.is_replaced(&server, 1).await;
    assert_eq!(
        side.differs(Look::Own).await,
        [],
        "matrix-sdk doesn't trust it either"
    );
    side.is_fooled().await;
    assert_eq!(side.differs(Look::Own).await, [("own", "other_key")]);

    // Without a record of the old key it is the sent one that counts for
    // nothing.
    let private = other.store().inner().load_identity().await;
    let private = private.expect("the store is open");
    let sent = Changes {
        private_identity: private,
        ..Changes::default()
    };
    side.store().save_changes(sent).await.expect("it is stored");
    side.store().change(|record| record.own = None).await;
    assert_eq!(side.differs(Look::Own).await, [("own", "only_sent")]);
    assert!(side.record().await.own.is_none());
}

/// The own identity counts after a comparison with the user's other device
/// that they said yes to, and after no other.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_comparison_speaks_for_the_new_identity() {
    let server = server().await;
    let side = Side::new(&server, hana(), device_id!("HANADEVICE"), 0).await;
    assert_eq!(side.differs(Look::Own).await, [], "its key is kept");
    let _other = side.is_replaced(&server, 1).await;
    side.is_fooled().await;
    let covered = named_keys(&side.identity(hana()).await);
    assert_eq!(covered.len(), 1);
    let compared = |with: &UserId, shown: &[u8], covered: &[_]| Compared {
        with: with.to_owned(),
        shown: shown.to_vec(),
        confirmed: vec![1, 2, 3, 4, 5, 6, 7],
        covered: covered.to_vec(),
    };
    let seen = [1, 2, 3, 4, 5, 6, 7];
    for wrong in [
        compared(yuki(), &seen, &covered),
        compared(hana(), &[7, 6, 5, 4, 3, 2, 1], &covered),
        compared(hana(), &[], &covered),
        compared(hana(), &seen, &[]),
    ] {
        side.store().compared(hana(), wrong).await;
        assert_eq!(side.differs(Look::Own).await, [("own", "other_key")]);
    }
    let right = compared(hana(), &seen, &covered);
    side.store().compared(hana(), right).await;
    assert_eq!(side.differs(Look::Own).await, []);
}

/// The secret storage of an account on the homeserver, with a recovery key.
struct Storage {
    key: SecretStorageKey,
    events: Arc<Mutex<HashMap<String, Value>>>,
}

impl Storage {
    /// Makes one of the secrets of `of`, which nobody has synced yet.
    async fn new(server: &MatrixMockServer, of: &Side) -> Self {
        let key = SecretStorageKey::new();
        let private = of.store().inner().load_identity().await;
        let private = private.expect("the store is open").expect("it has one");
        let mut events = HashMap::from([
            (
                "m.secret_storage.default_key".to_owned(),
                json!({ "key": key.key_id() }),
            ),
            (
                format!("m.secret_storage.key.{}", key.key_id()),
                serde_json::to_value(key.event_content()).expect("it is JSON"),
            ),
        ]);
        for name in [
            SecretName::CrossSigningMasterKey,
            SecretName::CrossSigningSelfSigningKey,
            SecretName::CrossSigningUserSigningKey,
        ] {
            let secret = private.export_secret(&name).await;
            let secret = secret.expect("it has the private key");
            let sealed = key.encrypt(secret.as_bytes().to_vec(), &name);
            let sealed = json!({ "encrypted": { (key.key_id()): sealed } });
            events.insert(name.as_str().to_owned(), sealed);
        }
        let events = Arc::new(Mutex::new(events));
        let served = Arc::clone(&events);
        Mock::given(method("GET"))
            .and(path_regex("/account_data/"))
            .respond_with(move |request: &Request| {
                let name = request.url.path().rsplit('/').next().unwrap_or_default();
                match served.lock().expect("no panic").get(name) {
                    Some(content) => ResponseTemplate::new(200).set_body_json(content),
                    None => ResponseTemplate::new(404)
                        .set_body_json(json!({ "errcode": "M_NOT_FOUND", "error": "" })),
                }
            })
            .mount(server.server())
            .await;
        Self { key, events }
    }

    /// Gives it to the account with a sync.
    async fn comes(&self, server: &MatrixMockServer, side: &Side) {
        let events = self.events.lock().expect("no panic").clone();
        server
            .mock_sync()
            .ok_and_run(side.client(), |sync| {
                for (name, content) in events {
                    sync.add_custom_global_account_data(json!({
                        "type": name,
                        "content": content,
                    }));
                }
            })
            .await;
    }

    async fn is_used(&self, side: &Side) {
        let key = SecretString::from(self.key.to_base58());
        let used = use_key(side.client(), Some(side.store()), &key).await;
        used.expect("the key fits");
    }
}

/// The key that the user's recovery key opened is theirs, and a recovery that
/// went well is no evidence by itself: where Kyubi couldn't see what the key
/// opened, the key it brought counts as sent, until it sees that.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_the_recovery_key_opens_is_the_accounts_own() {
    let server = server().await;
    let side = Side::new(&server, hana(), device_id!("HANADEVICE"), 0).await;
    assert_eq!(side.differs(Look::Own).await, [], "its key is kept");
    let other = side.is_replaced(&server, 1).await;
    let storage = Storage::new(&server, &other).await;
    let came = async || {
        let held = side.record().await.held;
        held.map(|held| kyubi_core::own_master::Held::from(held).came)
    };

    storage.is_used(&side).await;
    assert_eq!(came().await, Some(Came::Sent));
    assert_eq!(side.differs(Look::Own).await, [("own", "other_key")]);

    storage.comes(&server, &side).await;
    storage.is_used(&side).await;
    assert_eq!(came().await, Some(Came::Recovered));
    assert_eq!(side.differs(Look::Own).await, []);
}

/// A wrong recovery key opens nothing. What the right one opens of the key
/// backup is noted too. Nothing is asked of the homeserver for either.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_a_recovery_key_opens_is_read_without_asking() {
    let server = server().await;
    let side = Side::new(&server, hana(), device_id!("HANADEVICE"), 0).await;
    let storage = Storage::new(&server, &side).await;
    let backup = BackupDecryptionKey::new();
    let name = SecretName::RecoveryKey;
    let sealed = storage
        .key
        .encrypt(backup.to_base64().as_bytes().to_vec(), &name);
    let sealed = json!({ "encrypted": { (storage.key.key_id()): sealed } });
    let mut events = storage.events.lock().expect("no panic").clone();
    events.insert(name.as_str().to_owned(), sealed);
    *storage.events.lock().expect("no panic") = events;
    storage.comes(&server, &side).await;
    let asked = async || {
        let requests = server.server().received_requests().await;
        requests.expect("the mock keeps them").len()
    };
    let before = asked().await;
    let wrong = SecretStorageKey::new().to_base58();
    assert!(!side.store().opens(side.client(), &wrong).await);
    assert!(side.record().await.backup.is_none());
    let right = storage.key.to_base58();
    assert!(side.store().opens(side.client(), &right).await);
    side.store().recovered().await;
    assert_eq!(asked().await, before);
    let public = backup.megolm_v1_public_key().to_base64();
    let opened = side.record().await.backup.map(Into::into);
    assert_eq!(opened, spelled(&public));
}

/// A person is verified by the two answers alike, and who sent a room key is
/// known by the chain to that very device alone. Once the own identity is one
/// that somebody else put there, they are verified by matrix-sdk's answer
/// alone.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_person_is_verified_by_the_own_identity_alone() {
    let server = server().await;
    let side = Side::new(&server, hana(), device_id!("HANADEVICE"), 0).await;
    let friend = Side::new(&server, yuki(), device_id!("YUKIDEVICE"), 1).await;
    side.meets_yuki(&server).await;
    let person = || Look::Person(yuki().to_owned());
    assert_eq!(side.differs(person()).await, []);
    assert!(side.record().await.people.is_empty(), "not verified yet");
    let sender = |agreement: [u8; 32], signing, first_hand, verified| {
        Look::Sender(Box::new(SessionSender {
            user: yuki().to_owned(),
            signing,
            agreement,
            first_hand,
            verified,
        }))
    };
    let device = friend.store().inner().get_own_device().await;
    let device = device.expect("it has one");
    let signing = *device.ed25519_key().expect("a key").as_bytes();
    let agreement = device.curve25519_key().expect("a key").to_bytes();
    assert_eq!(
        side.differs(sender(agreement, signing, true, false)).await,
        []
    );
    assert_eq!(
        side.differs(sender(agreement, signing, true, true)).await,
        [("sender", "signed")]
    );

    let identity = side.client().encryption().get_user_identity(yuki()).await;
    let identity = identity.expect("the store is open").expect("known");
    identity.verify().await.expect("the mock takes it");
    side.learns(&server, yuki()).await;
    assert_eq!(side.differs(person()).await, []);
    let people = side.record().await.people;
    assert_eq!(
        people.keys().collect::<Vec<_>>(),
        [yuki()],
        "the yes is kept"
    );
    for (look, differ) in [
        (sender(agreement, signing, true, true), vec![]),
        (
            sender(signing, signing, true, true),
            vec![("sender", "unknown")],
        ),
        (
            sender(agreement, agreement, true, true),
            vec![("sender", "unknown")],
        ),
        (
            sender(agreement, signing, false, true),
            vec![("sender", "unknown")],
        ),
    ] {
        assert_eq!(side.differs(look).await, differ);
    }

    let other = side.is_replaced(&server, 2).await;
    side.is_fooled().await;
    // The new identity signs Yuki's, which whoever put it there can do.
    let identity = side.client().encryption().get_user_identity(yuki()).await;
    let identity = identity.expect("the store is open").expect("known");
    if !identity.is_verified() {
        other.meets_yuki(&server).await;
        let theirs = other.client().encryption().get_user_identity(yuki()).await;
        let theirs = theirs.expect("the store is open").expect("known");
        theirs.verify().await.expect("the mock takes it");
        side.learns(&server, yuki()).await;
    }
    assert_eq!(
        side.differs(person()).await,
        [("person", "not_verified"), ("device", "no_own_master")]
    );
}

/// A difference is said when it is seen a second time, and once in a run.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_difference_is_said_once_and_not_at_first_sight() {
    let server = server().await;
    let side = Side::new(&server, hana(), device_id!("HANADEVICE"), 0).await;
    assert_eq!(side.differs(Look::Own).await, []);
    let _other = side.is_replaced(&server, 1).await;
    side.is_fooled().await;
    let (mut turns, mut said, mut last) = (HashMap::new(), HashSet::new(), Last::default());
    let seen = vec![(Look::Own, false)];
    let more = side
        .watch
        .turn(seen, &mut turns, &mut said, &mut last)
        .await;
    assert!(
        more.iter()
            .any(|look| matches!(look, Look::Person(user) if *user == *hana())),
        "what hangs from it is looked at too"
    );
    assert!(said.is_empty());
    assert!(
        turns
            .remove(&Look::Own)
            .expect("it is looked at again")
            .differed
    );
    for _ in 0..2 {
        let again = vec![(Look::Own, true)];
        side.watch
            .turn(again, &mut turns, &mut said, &mut last)
            .await;
        assert_eq!(said.len(), 1);
        assert!(turns.is_empty(), "and then left alone");
    }
}

/// The key backup is the account's where its master key signed it, by what the
/// homeserver says, or where the recovery key opened it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_backup_needs_the_master_keys_word() {
    let server = server().await;
    let side = Side::new(&server, hana(), device_id!("HANADEVICE"), 0).await;
    assert_eq!(side.differs(Look::Backup).await, [], "there is none");
    let made: Arc<Mutex<Option<Value>>> = Arc::default();
    let keep = Arc::clone(&made);
    Mock::given(method("POST"))
        .and(path_regex("/room_keys/version$"))
        .respond_with(move |request: &Request| {
            *keep.lock().expect("no panic") = request.body_json().ok();
            ResponseTemplate::new(200).set_body_json(json!({ "version": "1" }))
        })
        .mount(server.server())
        .await;
    let unsigned = Arc::new(Mutex::new(false));
    let (says, hide) = (Arc::clone(&made), Arc::clone(&unsigned));
    Mock::given(method("GET"))
        .and(path_regex("/room_keys/version$"))
        .respond_with(move |_: &Request| {
            let made = says.lock().expect("no panic").clone();
            let Some(mut made) = made else {
                let none = json!({ "errcode": "M_NOT_FOUND", "error": "" });
                return ResponseTemplate::new(404).set_body_json(none);
            };
            if *hide.lock().expect("no panic") {
                made["auth_data"]["signatures"] = json!({});
            }
            made["version"] = json!("1");
            made["etag"] = json!("1");
            made["count"] = json!(0);
            ResponseTemplate::new(200).set_body_json(made)
        })
        .mount(server.server())
        .await;
    let backups = side.client().encryption().backups();
    backups.create().await.expect("the mock takes it");
    assert!(backups.are_enabled().await);
    assert_eq!(side.differs(Look::Backup).await, []);
    // What was said and held is kept, so the homeserver isn't asked again.
    *unsigned.lock().expect("no panic") = true;
    assert_eq!(side.differs(Look::Backup).await, []);
    side.store()
        .change(|record| record.backup_says = None)
        .await;
    assert_eq!(
        side.differs(Look::Backup).await,
        [("backup", "not_vouched")]
    );
    let keys = side.store().inner().load_backup_keys().await;
    let private = keys.expect("the store is open").decryption_key;
    let opened = opens_as(&private.expect("it is in use").to_base64());
    side.store()
        .change(|record| record.backup = opened.map(Into::into))
        .await;
    assert_eq!(side.differs(Look::Backup).await, [], "and nobody is asked");
}

/// A backup whose signed part says more than ruma knows of is read whole.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_backup_may_say_more_than_is_known() {
    let server = server().await;
    let side = Side::new(&server, hana(), device_id!("HANADEVICE"), 0).await;
    Mock::given(method("POST"))
        .and(path_regex("/room_keys/version$"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "version": "1" })))
        .mount(server.server())
        .await;
    let missing = json!({ "errcode": "M_NOT_FOUND", "error": "" });
    Mock::given(method("GET"))
        .and(path_regex("/room_keys/version$"))
        .respond_with(ResponseTemplate::new(404).set_body_json(missing))
        .mount(server.server())
        .await;
    let backups = side.client().encryption().backups();
    backups.create().await.expect("the mock takes it");
    let keys = side.store().inner().load_backup_keys().await;
    let private = keys.expect("the store is open").decryption_key;
    let public = private.expect("it is in use").megolm_v1_public_key();
    let mut says = json!({
        "public_key": public.to_base64(),
        "private_key_salt": "from another client",
        "private_key_iterations": 500_000,
    });
    let text = ruma::CanonicalJsonValue::try_from(says.clone());
    let text = text.expect("it is canonical").to_string();
    let private = side.store().inner().load_identity().await;
    let private = private.expect("the store is open").expect("it has one");
    let secret = private
        .export_secret(&SecretName::CrossSigningMasterKey)
        .await;
    let secret = Ed25519SecretKey::from_base64(&secret.expect("it has it")).expect("a key");
    let by = format!("ed25519:{}", secret.public_key().to_base64());
    says["signatures"] = json!({ (hana()): { (by): secret.sign(text.as_bytes()).to_base64() } });
    Mock::given(method("GET"))
        .and(path_regex("/room_keys/version$"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "algorithm": "m.megolm_backup.v1.curve25519-aes-sha2",
            "auth_data": says,
            "version": "1",
            "etag": "1",
            "count": 0,
        })))
        .with_priority(1)
        .mount(server.server())
        .await;
    assert_eq!(side.differs(Look::Backup).await, []);
    assert!(side.record().await.backup_says.is_some());
}

/// A private key that came while the record could not be written is no find of
/// a first look afterwards, and one that matrix-sdk stores with a changed
/// identity was not made here.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_key_that_could_not_be_noted_is_not_found() {
    let server = server().await;
    let side = Side::new(&server, hana(), device_id!("HANADEVICE"), 0).await;
    let other = side.is_replaced(&server, 1).await;
    let came = async |side: &Side| {
        let held = side.record().await.held;
        held.map(|held| kyubi_core::own_master::Held::from(held).came)
    };
    let sends = async |changed: Vec<UserIdentityData>| {
        let private = other.store().inner().load_identity().await;
        let changes = Changes {
            private_identity: private.expect("the store is open"),
            identities: IdentityChanges {
                changed,
                ..IdentityChanges::default()
            },
            ..Changes::default()
        };
        let stored = side.store().save_changes(changes).await;
        stored.expect("the store is open");
    };
    sends(vec![side.identity(hana()).await]).await;
    assert_eq!(came(&side).await, Some(Came::Sent));

    // Another account's record stands for one that can't be read for now.
    let inner = side.store().inner();
    let broken = inner.set_custom_value(KEPT_UNDER, b"broken".to_vec()).await;
    broken.expect("the store is open");
    side.store().forget().await;
    sends(Vec::new()).await;
    assert!(side.store().record().await.is_none());
    let gone = inner.remove_custom_value(KEPT_UNDER).await;
    gone.expect("the store is open");
    assert_eq!(came(&side).await, Some(Came::Sent));
}
