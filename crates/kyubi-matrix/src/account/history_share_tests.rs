// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of a room's older messages given to somebody already in it
//! (D1100 to D1103), against matrix-sdk's `MatrixMockServer`: two accounts
//! built by Kyubi's own constructor, with real keys, where one has joined by
//! itself and lacks the messages from before. Every identifier is synthetic.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use matrix_sdk::Client;
use matrix_sdk::encryption::LocalTrust;
use matrix_sdk::ruma::events::room::encrypted::OriginalSyncRoomEncryptedEvent;
use matrix_sdk::ruma::events::room::history_visibility::HistoryVisibility;
use matrix_sdk::ruma::events::room::message::RoomMessageEventContent;
use matrix_sdk::ruma::events::{AnySyncTimelineEvent, AnyTimelineEvent};
use matrix_sdk::ruma::room::{AllowRule, JoinRule, Restricted};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{
    DeviceId, OwnedDeviceId, RoomVersionId, device_id, event_id, mxc_uri, room_id, user_id,
};
use matrix_sdk::test_utils::mocks::{MatrixMockServer, RoomMessagesResponseTemplate};
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use matrix_sdk_test::event_factory::EventFactory;
use matrix_sdk_test::{InvitedRoomBuilder, JoinedRoomBuilder, LeftRoomBuilder};
use matrix_sdk_ui::timeline::{TimelineBuilder, TimelineItem};
use serde_json::{Value, json};

use super::super::{History, HistoryCommand, ShareEnd, ShareError, share_reply, take_reply};
use super::*;
use crate::account::actor::Busy;
use crate::account::changes::{Was, What};
use crate::account::encrypted_state;
use crate::account::identities::Identities;
use crate::account::own_users::EveryAccount;
use crate::account::read_only::{HeldBack, READ_ONLY, ReadOnly};
use crate::account::room_settings::RoomSettingsLookups;
use crate::account::rows::{self, Keys, RowContent, Shield};
use crate::account::sealed_changes::SealedChanges;
use crate::account::steer::Turns;
use crate::account::{
    AccountDirs, BackupDownload, ClientSpec, KeyExchange, ReceiveFrom, SendTo, Stage, Threading,
    Versions, restore, url_parts,
};
use crate::storage::AcctId;
use crate::storage::registry::NetworkPolicy;
use crate::storage::secrets::FileStore;
use kyubi_core::history_share::{PersonIdentity, ShareRefusal, ShareYes};
use kyubi_core::network::Environment;

const WAIT: Duration = Duration::from_secs(60);

fn tea() -> &'static RoomId {
    room_id!("!tea:hs.test")
}

pub(in crate::account::history_share) fn hana() -> &'static UserId {
    user_id!("@hana:hs.test")
}

pub(in crate::account::history_share) fn yuki() -> &'static UserId {
    user_id!("@yuki:hs.test")
}

fn mio() -> &'static UserId {
    user_id!("@mio:hs.test")
}

/// One account with the task that keeps its offers.
pub(in crate::account::history_share) struct Side {
    pub(in crate::account::history_share) client: Client,
    pub(in crate::account::history_share) keys: Keys,
    parts: super::super::HistoryParts,
    /// Whom Kyubi's accounts are of, `None` where that can't be read.
    pub(in crate::account::history_share) accounts: Arc<Mutex<Option<Vec<OwnedUserId>>>>,
    store_key: Arc<StoreKey>,
    pub(in crate::account::history_share) history: History,
    pub(in crate::account::history_share) events: mpsc::UnboundedReceiver<AccountEvent>,
    pub(in crate::account::history_share) read_only: ReadOnly,
    /// The settings that `read_only` asks from the next start on.
    lookups: Option<RoomSettingsLookups>,
    pub(in crate::account::history_share) turns: Turns,
    busy: Busy,
    dir: PathBuf,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Drop for Side {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
        let _left = std::fs::remove_dir_all(&self.dir);
    }
}

impl Side {
    /// Signs `user` in at `server` as its client number `number`, through
    /// the constructor every account goes through.
    pub(in crate::account::history_share) async fn new(
        server: &MatrixMockServer,
        user: &UserId,
        device: &DeviceId,
        number: u32,
        send_to: SendTo,
    ) -> Self {
        // Makes the server know the token; the client it would build is not
        // Kyubi's.
        let _unused = server.client_builder_for_crypto_end_to_end(user, device);
        let mut raw = [0u8; 8];
        getrandom::fill(&mut raw).expect("randomness");
        let name = format!("kyubi-history-{:016x}", u64::from_le_bytes(raw));
        let dir = std::env::temp_dir().join(name);
        let acct = AcctId::new_random();
        let secrets = FileStore::new(&dir.join("secrets")).expect("fixture store");
        let store_key = Arc::new(StoreKey::create(&secrets, acct).expect("store key"));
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
            store_key: &store_key,
            socks: None,
            tor: None,
            ipv4_only: false,
            require_tor: false,
            detect_environment: true,
            key_exchange: KeyExchange::default(),
            backup_download: BackupDownload::Once,
            receive_from: ReceiveFrom::CrossSignedOrLegacy,
            send_to,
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
        let keys = Keys::default();
        // Kyubi holds this one account, until a test says otherwise.
        let accounts = Arc::new(Mutex::new(Some(vec![user.to_owned()])));
        let held = Arc::clone(&accounts);
        let parts = beside.history.with_accounts(EveryAccount::new(move || {
            let held = held.lock().expect("no panic").clone();
            async move { held }
        }));
        let busy = Busy::default();
        let read_only = ReadOnly::new(client.clone(), keys.clone(), acct, None);
        let turns = Turns::default();
        let beside = (read_only.clone(), turns.clone());
        let watched = watch(&client, &keys, &parts, &store_key, &busy, send_to, beside);
        let (history, events, tasks) = watched;
        Self {
            client,
            keys,
            parts,
            accounts,
            store_key,
            history,
            events,
            read_only,
            lookups: None,
            turns,
            busy,
            dir,
            tasks,
        }
    }

    /// Stops the task and starts it anew on the same store, as a restart
    /// does.
    pub(in crate::account::history_share) async fn restart(&mut self) {
        for task in std::mem::take(&mut self.tasks) {
            task.abort();
            let _ended = task.await;
        }
        self.keys = Keys::default();
        self.read_only = ReadOnly::new(
            self.client.clone(),
            self.keys.clone(),
            AcctId::new_random(),
            self.lookups.clone(),
        );
        (self.history, self.events, self.tasks) = watch(
            &self.client,
            &self.keys,
            &self.parts,
            &self.store_key,
            &self.busy,
            SendTo::CrossSignedDevices,
            (self.read_only.clone(), self.turns.clone()),
        );
    }

    /// Starts anew with `writing.composer.read_only` as `quiet` says at any time.
    async fn restart_reading_only(&mut self, quiet: Arc<AtomicBool>) {
        let (route, mut asked) = RoomSettingsLookups::channel();
        tokio::spawn(async move {
            while let Some(request) = asked.recv().await {
                let Some(lookup) = request.into_lookup() else {
                    continue;
                };
                let quiet = json!(quiet.load(Ordering::SeqCst));
                let answers = lookup.keys.iter();
                let answers = answers.map(|key| (key == READ_ONLY).then(|| quiet.clone()));
                let _answered = lookup.reply.send(answers.collect());
            }
        });
        self.lookups = Some(route);
        self.restart().await;
    }

    fn room(&self) -> RoomKey {
        self.keys.room(tea())
    }

    /// Shares the room with `user`.
    async fn share(&self, user: &UserId, yes: ShareYes) -> super::super::ShareOutcome {
        let (done, answer) = share_reply();
        let share = self.history.command(HistoryCommand::Share {
            room: self.room(),
            user: self.keys.user(user),
            yes,
            done,
        });
        share.expect("a share takes a task").await;
        answer.await.expect("a share is answered")
    }

    /// The accounts that Kyubi holds are these, or can't be read.
    fn holds(&self, users: Option<&[&UserId]>) {
        let users = users.map(|users| users.iter().map(|user| (*user).to_owned()).collect());
        *self.accounts.lock().expect("no panic") = users;
    }

    /// Takes an offer as the notice shows it.
    async fn take(&self, offer: &OfferedHistory) -> TakeOutcome {
        let answer = self.press_get(offer);
        tokio::time::timeout(WAIT, answer)
            .await
            .expect("a take is answered in time")
            .expect("a take is answered")
    }

    fn press_get(&self, offer: &OfferedHistory) -> oneshot::Receiver<TakeOutcome> {
        let (done, answer) = take_reply();
        let taken = self.history.command(HistoryCommand::Take {
            key: offer.key,
            shown_as: offer.known_as.expect("it can be taken"),
            done,
        });
        assert!(taken.is_none(), "the account's task does it");
        answer
    }

    /// What the room's notice shows next.
    async fn told(&mut self) -> Vec<OfferedHistory> {
        let next = async {
            loop {
                if let Some(AccountEvent::OfferedHistory { room, offers }) =
                    self.events.recv().await
                {
                    assert_eq!(room, self.keys.room(tea()));
                    return offers;
                }
            }
        };
        tokio::time::timeout(WAIT, next)
            .await
            .expect("the room's offers change")
    }

    /// What the notice shows once it shows one offer that waits.
    async fn offered(&mut self) -> OfferedHistory {
        loop {
            if let [offer] = self.told().await.as_slice()
                && offer.phase == OfferPhase::Waiting
                && offer.known_as.is_some()
            {
                return offer.clone();
            }
        }
    }

    /// Whether the account can read `event`.
    #[expect(
        clippy::disallowed_methods,
        reason = "looks whether an invented account got the key"
    )]
    async fn reads(&self, event: &Raw<OriginalSyncRoomEncryptedEvent>) -> bool {
        let room = self.client.get_room(tea()).expect("in the room");
        room.decrypt_event(event, None)
            .await
            .is_ok_and(|event| event.encryption_info().is_some())
    }
}

type Watched = (
    History,
    mpsc::UnboundedReceiver<AccountEvent>,
    Vec<tokio::task::JoinHandle<()>>,
);

fn watch(
    client: &Client,
    keys: &Keys,
    parts: &super::super::HistoryParts,
    store_key: &Arc<StoreKey>,
    busy: &Busy,
    send_to: SendTo,
    (read_only, turns): (ReadOnly, Turns),
) -> Watched {
    let reader = Reader {
        read_only: Some(read_only.clone()),
        client: client.clone(),
        keys: keys.clone(),
        parts: parts.clone(),
        send_to,
        identities: None,
    };
    let (tell, events) = mpsc::unbounded_channel();
    let key = Arc::clone(store_key);
    let (history, tasks) = History::new(Some(reader), tell, key, busy.clone(), read_only, turns);
    let tasks = tasks.expect("there are parts");
    let tasks = vec![
        tokio::spawn(tasks.offers.run()),
        tokio::spawn(tasks.ahead.run()),
    ];
    (history, events, tasks)
}

/// Hana and Yuki in an encrypted room, where Hana wrote a message before
/// Yuki joined, by no invitation.
struct Tea {
    server: MatrixMockServer,
    hana: Side,
    yuki: Side,
    /// Hana's message, as it was sent.
    message: Raw<OriginalSyncRoomEncryptedEvent>,
    /// What was uploaded, the newest last.
    uploads: Arc<Mutex<Vec<Vec<u8>>>>,
    /// The to-device requests that were not yet handed on.
    to_device: Arc<Mutex<Vec<Value>>>,
    /// What happens while the next file is uploaded.
    meanwhile: Meanwhile,
}

impl Tea {
    /// The room's history is open as `visibility` says. Mio is in it too, whose
    /// device no identity has signed.
    async fn new(visibility: HistoryVisibility) -> Self {
        Self::sending(visibility, SendTo::CrossSignedDevices).await
    }

    /// The same, where the accounts give keys to `send_to`.
    async fn sending(visibility: HistoryVisibility, send_to: SendTo) -> Self {
        let server = MatrixMockServer::new().await;
        let versions = server.mock_versions().with_simplified_sliding_sync();
        versions.ok().mount().await;
        server.mock_crypto_endpoints_preset().await;
        let config = server.mock_authenticated_media_config();
        config.ok_default().mount().await;
        let (uploads, to_device, meanwhile) = capture(&server).await;
        let hana_device: OwnedDeviceId = device_id!("HANADEVICE").to_owned();
        let yuki_device: OwnedDeviceId = device_id!("YUKIDEVICE").to_owned();
        let hana_side = Side::new(&server, hana(), &hana_device, 0, send_to).await;
        let yuki_side = Side::new(&server, yuki(), &yuki_device, 1, send_to).await;
        for side in [&hana_side.client, &yuki_side.client] {
            // Every account of Kyubi's makes its identity by itself.
            side.encryption().wait_for_e2ee_initialization_tasks().await;
            server.mock_sync().ok_and_run(side, |_| {}).await;
        }
        let mio_device = device_id!("MIODEVICE");
        let mio_client = server.client_builder_for_crypto_end_to_end(mio(), mio_device);
        let mio_client = mio_client.build().await;
        server.mock_sync().ok_and_run(&mio_client, |_| {}).await;
        let f = EventFactory::new().room(tea()).sender(hana());
        let members = server.mock_get_members();
        members
            .ignore_access_token()
            .ok(vec![f.member(hana()).into_raw()])
            .up_to_n_times(1)
            .mount()
            .await;
        let room = JoinedRoomBuilder::new(tea())
            .add_state_event(f.create(hana(), RoomVersionId::V11))
            .add_state_event(f.member(hana()))
            .add_state_event(f.room_encryption())
            .add_state_event(f.room_history_visibility(visibility.clone()));
        let hana_room = server.sync_room(&hana_side.client, room).await;
        let (sent, send) = server
            .mock_room_send()
            .ignore_access_token()
            .ok_with_capture(event_id!("$older"), hana());
        send.mount().await;
        hana_room
            .send(RoomMessageEventContent::text_plain("the kettle is on"))
            .await
            .expect("the message goes");
        let message: Raw<OriginalSyncRoomEncryptedEvent> =
            sent.await.expect("it was sent").cast_unchecked();
        // Yuki joins by themself.
        let both = [
            f.member(hana()),
            f.member(yuki()).sender(yuki()),
            f.member(mio()).sender(mio()),
        ];
        let both: Vec<_> = both.into_iter().map(Into::into).collect();
        let members = server.mock_get_members().ignore_access_token();
        members.ok(both).mount().await;
        // A homeserver tells of no other member before one speaks.
        let joined = |f: &EventFactory| {
            JoinedRoomBuilder::new(tea())
                .add_state_event(f.create(hana(), RoomVersionId::V11))
                .add_state_event(f.room_encryption())
                .add_state_event(f.room_history_visibility(visibility.clone()))
                .add_state_event(f.member(yuki()).sender(yuki()))
        };
        server.sync_room(&yuki_side.client, joined(&f)).await;
        let came = JoinedRoomBuilder::new(tea())
            .add_timeline_event(f.member(yuki()).sender(yuki()).event_id(event_id!("$came")))
            .add_timeline_event(f.member(mio()).sender(mio()).event_id(event_id!("$too")));
        server.sync_room(&hana_side.client, came).await;
        Self {
            server,
            hana: hana_side,
            yuki: yuki_side,
            message,
            uploads,
            to_device,
            meanwhile,
        }
    }

    /// Hands Yuki what was sent to their device, and serves the file.
    async fn deliver(&self) {
        let events = std::mem::take(&mut *self.to_device.lock().expect("no panic"));
        assert!(!events.is_empty(), "something was sent");
        let sync = self.server.mock_sync();
        sync.ok_and_run(&self.yuki.client, |sync| {
            for event in events {
                sync.add_to_device_event(event);
            }
        })
        .await;
    }

    /// Serves `file` at every address.
    async fn serve(&self, file: Vec<u8>) {
        let download = self.server.mock_authed_media_download();
        download
            .expect_any_access_token()
            .ok_bytes(file)
            .mount()
            .await;
    }

    fn uploaded(&self) -> Vec<u8> {
        let uploads = self.uploads.lock().expect("no panic");
        uploads.last().expect("a file was uploaded").clone()
    }
}

pub(in crate::account::history_share) type Meanwhile = Arc<Mutex<Option<Box<dyn FnOnce() + Send>>>>;
pub(in crate::account::history_share) type Captured =
    (Arc<Mutex<Vec<Vec<u8>>>>, Arc<Mutex<Vec<Value>>>, Meanwhile);

/// Takes uploads and to-device messages, and keeps them.
pub(in crate::account::history_share) async fn capture(server: &MatrixMockServer) -> Captured {
    let uploads = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&uploads);
    let meanwhile = Meanwhile::default();
    let next = Arc::clone(&meanwhile);
    Mock::given(method("POST"))
        .and(path_regex("^/_matrix/media/v3/upload"))
        .respond_with(move |request: &matrix_sdk::test_utils::wiremock::Request| {
            let mut kept = kept.lock().expect("no panic");
            kept.push(request.body.clone());
            if let Some(happens) = next.lock().expect("no panic").take() {
                happens();
            }
            let uri = mxc_uri!("mxc://hs.test/bundle");
            ResponseTemplate::new(200).set_body_json(json!({ "content_uri": uri }))
        })
        .mount(server.server())
        .await;
    let to_device = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&to_device);
    Mock::given(method("PUT"))
        .and(path_regex("^/_matrix/client/.*/sendToDevice/"))
        .respond_with(move |request: &matrix_sdk::test_utils::wiremock::Request| {
            let body: Value = request.body_json().expect("JSON");
            let mut segments = request.url.path_segments().expect("a path");
            let kind = segments.nth(4).expect("a type").to_owned();
            let devices = body["messages"][yuki().as_str()].as_object();
            let contents = devices.into_iter().flat_map(serde_json::Map::values);
            let events = contents
                .map(|content| json!({ "type": kind, "sender": hana(), "content": content }));
            kept.lock().expect("no panic").extend(events);
            ResponseTemplate::new(200).set_body_json(json!({}))
        })
        .mount(server.server())
        .await;
    (uploads, to_device, meanwhile)
}

/// The account of `client` has to ask for a key of Yuki's device before it
/// can write to it, and the homeserver takes `waits` for the answer. Gives how
/// often it was asked.
pub(in crate::account::history_share) async fn slow_claims(
    server: &MatrixMockServer,
    client: &Client,
    waits: Duration,
) -> Arc<AtomicU64> {
    use matrix_sdk::ruma::OneTimeKeyAlgorithm;
    use matrix_sdk::ruma::api::client::keys::claim_keys;
    let device = device_id!("YUKIDEVICE").to_owned();
    let of = BTreeMap::from([(device, OneTimeKeyAlgorithm::SignedCurve25519)]);
    let of = BTreeMap::from([(yuki().to_owned(), of)]);
    let claimed = client.send(claim_keys::v3::Request::new(of)).await;
    let keys = claimed.expect("Yuki has keys").one_time_keys;
    let answer = ResponseTemplate::new(200)
        .set_body_json(json!({ "one_time_keys": keys }))
        .set_delay(waits);
    let asked = Arc::new(AtomicU64::new(0));
    let count = Arc::clone(&asked);
    Mock::given(method("POST"))
        .and(path_regex("^/_matrix/client/.*/keys/claim"))
        .respond_with(move |_: &matrix_sdk::test_utils::wiremock::Request| {
            count.fetch_add(1, Ordering::Relaxed);
            answer.clone()
        })
        .with_priority(1)
        .mount(server.server())
        .await;
    asked
}

impl Tea {
    /// Hana gives Yuki the older messages, and the file is served.
    /// Yuki's room is open.
    async fn given(&mut self) -> OfferedHistory {
        self.send().await;
        self.serve(self.uploaded()).await;
        self.yuki.history.opened(self.yuki.room());
        self.deliver().await;
        self.yuki.offered().await
    }

    async fn send(&self) {
        let sent = self.hana.share(yuki(), ShareYes::Skipped).await;
        let went = ShareEnd::Sent {
            devices: 1,
            sessions: 1,
        };
        assert_eq!(sent, Ok(went));
    }

    fn nothing_went(&self) -> bool {
        let uploads = self.uploads.lock().expect("no panic").is_empty();
        uploads && self.to_device.lock().expect("no panic").is_empty()
    }
}

/// Somebody joined by themself; a member gives them the keys after one
/// question, and nothing opens before they say yes. Whoever waits for keys
/// is told which came.
#[tokio::test(flavor = "multi_thread")]
async fn somebody_already_in_the_room_reads_the_older_messages_after_a_yes() {
    let mut tea = Tea::new(HistoryVisibility::Shared).await;
    assert!(tea.hana.reads(&tea.message).await);
    assert!(!tea.yuki.reads(&tea.message).await);
    // The question first, and nothing goes.
    let asks = tea.hana.share(yuki(), ShareYes::NotAsked).await;
    let Ok(ShareEnd::Ask(mentions)) = asks else {
        panic!("a question comes first, not {asks:?}")
    };
    assert!(tea.nothing_went());
    let sent = tea.hana.share(yuki(), ShareYes::Answered(mentions)).await;
    let went = ShareEnd::Sent {
        devices: 1,
        sessions: 1,
    };
    assert_eq!(sent, Ok(went));
    let imported = tea.yuki.parts.imported();
    let came = super::super::keys_received(&tea.yuki.client, Some(&imported)).await;
    let mut came = came.expect("the client has encryption");
    tea.serve(tea.uploaded()).await;
    tea.yuki.history.opened(tea.yuki.room());
    tea.deliver().await;
    let offer = tea.yuki.offered().await;
    assert_eq!(offer.user_id, hana().as_str());
    assert!(!tea.yuki.reads(&tea.message).await, "nothing without a yes");
    let taken = tea.yuki.take(&offer).await;
    assert_eq!(taken, Ok(Taken::Here { sessions: 1 }));
    assert!(tea.yuki.reads(&tea.message).await);
    let told = came.next().now_or_never().flatten().flatten();
    let told = told.expect("the keys were told");
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].0, room_id!("!tea:hs.test"));
    let fetching = tea.yuki.told().await;
    assert_eq!(fetching[0].phase, OfferPhase::Fetching);
    assert_eq!(tea.yuki.told().await, Vec::new(), "the notice goes");
    assert_eq!((tea.hana.busy.get(), tea.yuki.busy.get()), (0, 0));
}

/// D1098, B1490: a room's encrypted name, which is locked for whoever joined
/// by themself, is read as soon as they take the older messages' keys.
#[tokio::test(flavor = "multi_thread")]
async fn an_encrypted_room_name_is_read_with_the_shared_keys() {
    let mut tea = Tea::new(HistoryVisibility::Shared).await;
    // Hana named the room with the key of their message.
    let name = Raw::new(&json!({ "name": "Kettle" })).expect("content");
    let hana_client = tea.hana.client.clone();
    let machine = hana_client.olm_machine_for_testing().await;
    let content = machine
        .as_ref()
        .expect("the client has its encryption")
        .encrypt_state_event_raw(
            room_id!("!tea:hs.test"),
            "m.room.name",
            "",
            &name.cast_unchecked(),
        )
        .await
        .expect("the key is there");
    drop(machine);
    let state = |kind: &str, key: &str, id: &str, content: Value| {
        let event = json!({
            "type": kind,
            "state_key": key,
            "event_id": id,
            "sender": hana(),
            "origin_server_ts": 1,
            "content": content,
        });
        Raw::new(&event).expect("an event").cast_unchecked()
    };
    let encryption = json!({
        "algorithm": "m.megolm.v1.aes-sha2",
        "io.element.msc4362.encrypt_state_events": true,
    });
    let content = serde_json::from_str(content.json().get()).expect("JSON");

    let client = tea.yuki.client.clone();
    let updates = client.subscribe_to_all_room_updates();
    let reader = encrypted_state::Reader::start(encrypted_state::Parts {
        client: client.clone(),
        keys: tea.yuki.keys.clone(),
        key: Arc::clone(&tea.yuki.store_key),
        busy: Busy::default(),
        imported: Some(tea.yuki.parts.imported()),
    });
    tea.yuki.tasks.push(tokio::spawn(reader.await.run(updates)));
    let mut shown = tea.yuki.keys.sealed_state().changes();
    let told = JoinedRoomBuilder::new(room_id!("!tea:hs.test")).add_state_bulk([
        state("m.room.encryption", "", "$encryption", encryption),
        state("m.room.encrypted", "m.room.name:", "$name", content),
    ]);
    let room = tea.server.sync_room(&client, told).await;
    tokio::time::timeout(WAIT, shown.changed())
        .await
        .expect("the reader has looked at the room")
        .expect("it goes on");
    let named = |tea: &Tea| encrypted_state::set_name(&tea.yuki.keys, &room);
    assert_eq!(named(&tea), None, "there is no key for it yet");

    let offer = tea.given().await;
    assert_eq!(named(&tea), None, "nothing without a yes");
    let taken = tea.yuki.take(&offer).await;
    assert_eq!(taken, Ok(Taken::Here { sessions: 1 }));
    let read = async {
        while named(&tea).is_none() {
            shown.changed().await.expect("the reader goes on");
        }
    };
    tokio::time::timeout(WAIT, read)
        .await
        .expect("the name is read with the keys that came");
    assert_eq!(named(&tea).as_deref(), Some("Kettle"));
}

/// D1098: a change under somebody else's name than its key's has no line,
/// from a sync and from history, also where nobody can parse it; and what
/// such a one is said to have set before is not named.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_under_another_name_than_its_keys_has_no_line() {
    let tea = Tea::new(HistoryVisibility::Shared).await;
    let client = tea.hana.client.clone();
    let machine = client.olm_machine_for_testing().await;
    let machine = machine.as_ref().expect("the client has its encryption");
    let sealed = async |id: &str, sender: &UserId, content: Value, unsigned: Value| {
        let content = Raw::new(&content).expect("content").cast_unchecked();
        let content = machine
            .encrypt_state_event_raw(room_id!("!tea:hs.test"), "m.room.name", "", &content)
            .await
            .expect("the key is there");
        json!({
            "type": "m.room.encrypted",
            "state_key": "m.room.name:",
            "event_id": id,
            "sender": sender,
            "origin_server_ts": 1,
            "content": content,
            "unsigned": unsigned,
        })
    };
    let name = |name: &str| json!({ "name": name });
    let none = || json!({});
    let first = sealed("$first", hana(), name("Pot"), none()).await;
    let after = |sender: &UserId| {
        json!({
            "prev_content": first["content"],
            "prev_sender": sender,
            "replaces_state": "$first",
        })
    };
    let live = [
        sealed("$own", hana(), name("Kettle"), after(hana())).await,
        sealed("$before", hana(), name("Kettle"), after(mio())).await,
        sealed("$forged", mio(), name("Pan"), none()).await,
    ];
    let older = [
        sealed("$old-own", hana(), name("Cup"), none()).await,
        sealed("$old-forged", mio(), name("Pan"), none()).await,
        sealed("$old-odd", mio(), json!({ "name": 5 }), none()).await,
    ];

    let raw = |event: &Value| Raw::new(event).expect("an event").cast_unchecked();
    let page = RoomMessagesResponseTemplate::default();
    let messages = tea.server.mock_room_messages().ignore_access_token();
    let page = page.events(
        older
            .iter()
            .map(raw)
            .collect::<Vec<Raw<AnyTimelineEvent>>>(),
    );
    messages.ok(page).mount().await;
    let mut told = JoinedRoomBuilder::new(room_id!("!tea:hs.test"))
        .set_timeline_prev_batch("older")
        .set_timeline_limited();
    for event in &live {
        told = told.add_timeline_event(raw(event).cast::<AnySyncTimelineEvent>());
    }
    let room = tea.server.sync_room(&client, told).await;
    let timeline = TimelineBuilder::new(&room).build().await;
    let timeline = timeline.expect("a timeline");
    timeline.paginate_backwards(10).await.expect("a page");

    let keys = &tea.hana.keys;
    let changes = SealedChanges::new(keys.clone());
    // The timeline takes the page in on a task of its own.
    let all = async {
        loop {
            let items = timeline.items().await;
            let events = items.iter().filter(|item| item.as_event().is_some());
            if events.count() >= live.len() + older.len() {
                return items;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let items = tokio::time::timeout(WAIT, all).await.expect("all come");
    changes.learn(&room, items.iter()).await;
    let said = |id: &str| {
        let is = |item: &&Arc<TimelineItem>| {
            let event = item.as_event().and_then(|event| event.event_id());
            event.is_some_and(|event| event == id)
        };
        let item = items
            .iter()
            .find(is)
            .unwrap_or_else(|| panic!("{id} is there"));
        let mut row = rows::row(keys, RoomKey(1), 0, item, None);
        changes.attach(item, &mut row);
        let source = row.source.expect("an event");
        let RowContent::Change(change) = row.content else {
            assert!(source.shield == Shield::None, "nothing is vouched for");
            return None;
        };
        assert!(source.encrypted);
        let What::Value(swap) = &change.what else {
            panic!("{id}: locked {}", change.what == What::Locked);
        };
        let before = match &swap.before {
            Was::NotSaid => "?",
            Was::Unset => "nothing",
            Was::Set(before) => before,
        };
        let after = swap.after.as_deref().expect("a new name");
        Some(format!("{before} > {after}"))
    };
    for (id, words) in [
        ("$own", Some("Pot > Kettle")),
        ("$before", Some("? > Kettle")),
        ("$forged", None),
        ("$old-own", Some("? > Cup")),
        ("$old-forged", None),
        ("$old-odd", None),
    ] {
        assert_eq!(said(id).as_deref(), words, "{id}");
    }
}

/// A room whose history isn't open to new members, or somebody whose
/// identity is unknown: nothing is uploaded, whatever the user says.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_goes_where_the_rules_are_against_it() {
    for (visibility, to, why) in [
        (
            HistoryVisibility::Joined,
            yuki(),
            ShareRefusal::HistoryClosed,
        ),
        (HistoryVisibility::Shared, mio(), ShareRefusal::NoIdentity),
        (HistoryVisibility::Shared, hana(), ShareRefusal::Yourself),
    ] {
        let tea = Tea::new(visibility).await;
        for yes in [ShareYes::NotAsked, ShareYes::Skipped] {
            let outcome = tea.hana.share(to, yes).await;
            assert_eq!(outcome, Err(ShareError::Refused(why)));
        }
        assert!(tea.nothing_went());
    }
}

/// Messages from a time when the room's history was closed stay closed
/// after it was opened.
#[tokio::test(flavor = "multi_thread")]
async fn messages_from_a_closed_time_do_not_go() {
    let tea = Tea::new(HistoryVisibility::Joined).await;
    let f = EventFactory::new()
        .room(room_id!("!tea:hs.test"))
        .sender(hana());
    let opened = f.room_history_visibility(HistoryVisibility::Shared);
    let room = JoinedRoomBuilder::new(room_id!("!tea:hs.test"))
        .add_timeline_event(opened.event_id(event_id!("$opened")));
    tea.server.sync_room(&tea.hana.client, room).await;
    let outcome = tea.hana.share(yuki(), ShareYes::Skipped).await;
    assert_eq!(outcome, Err(ShareError::Refused(ShareRefusal::NoKeys)));
    assert!(tea.nothing_went());
}

/// An offer is there after a restart, and one the user doesn't want stays
/// away after one. What the person sends later is a new offer. A key from
/// before the restart, which a window may still show, names none of them.
#[tokio::test(flavor = "multi_thread")]
async fn offers_and_answers_outlast_a_restart() {
    let mut tea = Tea::new(HistoryVisibility::Shared).await;
    let offer = tea.given().await;
    tea.yuki.restart().await;
    tea.yuki.history.opened(tea.yuki.room());
    let again = tea.yuki.offered().await;
    assert_eq!(again.user_id, offer.user_id);
    assert_eq!(tea.yuki.take(&offer).await, Err(TakeError::Gone));
    let no = HistoryCommand::NotNow { key: again.key };
    assert!(tea.yuki.history.command(no).is_none());
    assert_eq!(tea.yuki.told().await, Vec::new());
    tea.yuki.restart().await;
    tea.yuki.history.opened(tea.yuki.room());
    // Told only where something is shown: the newer one is the first.
    tea.send().await;
    tea.deliver().await;
    let newer = tea.yuki.offered().await;
    let taken = tea.yuki.take(&newer).await;
    assert_eq!(taken, Err(TakeError::ForGood), "the older file is served");
}

/// An approval counts for the offer the notice showed: once the person sent
/// another one, the older one is gone.
#[tokio::test(flavor = "multi_thread")]
async fn a_yes_to_an_older_offer_takes_no_newer_one() {
    let mut tea = Tea::new(HistoryVisibility::Shared).await;
    let older = tea.given().await;
    tea.send().await;
    tea.deliver().await;
    let newer = tea.yuki.offered().await;
    assert_ne!(older.key, newer.key);
    assert_eq!(tea.yuki.take(&older).await, Err(TakeError::Gone));
    assert!(!tea.yuki.reads(&tea.message).await);
}

/// A server that fails for now leaves the offer standing; a file that is
/// not what was sent, or is longer than any bundle, ends it.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_does_not_come_can_be_tried_again() {
    let mut tea = Tea::new(HistoryVisibility::Shared).await;
    tea.send().await;
    let file = tea.uploaded();
    let download = path_regex("^/_matrix/client/v1/media/download/");
    let busy = Mock::given(method("GET"))
        .and(download)
        .respond_with(ResponseTemplate::new(503))
        .mount_as_scoped(tea.server.server())
        .await;
    tea.yuki.history.opened(tea.yuki.room());
    tea.deliver().await;
    let offer = tea.yuki.offered().await;
    assert_eq!(tea.yuki.take(&offer).await, Err(TakeError::ForNow));
    assert_eq!(tea.fetched().await, 1, "the user can press again");
    drop(busy);
    tea.serve(file).await;
    let taken = tea.yuki.take(&offer).await;
    assert_eq!(taken, Ok(Taken::Here { sessions: 1 }));
}

/// A file of another length or content than the sender's opens nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_changed_or_endless_file_brings_nothing() {
    let most = usize::try_from(kyubi_core::history_share::MOST_BUNDLE_BYTES);
    let endless = vec![0; most.expect("fits") + 1];
    for served in [b"something else".to_vec(), endless] {
        let mut tea = Tea::new(HistoryVisibility::Shared).await;
        tea.send().await;
        tea.serve(served).await;
        tea.yuki.history.opened(tea.yuki.room());
        tea.deliver().await;
        let offer = tea.yuki.offered().await;
        assert_eq!(tea.yuki.take(&offer).await, Err(TakeError::ForGood));
        assert!(!tea.yuki.reads(&tea.message).await);
    }
}

/// Another account of the user's, whatever profile it is of, neither gets
/// keys nor gives any; and nobody does while one of the accounts can't be
/// read, since they may be that one. An offer waits until it can.
#[tokio::test(flavor = "multi_thread")]
async fn no_key_moves_between_own_accounts() {
    let mut tea = Tea::new(HistoryVisibility::Shared).await;
    for (held, why) in [
        (Some([hana(), yuki()].as_slice()), ShareRefusal::OwnAccount),
        (None, ShareRefusal::AccountsNotRead),
    ] {
        tea.hana.holds(held);
        for yes in [ShareYes::NotAsked, ShareYes::Skipped] {
            let outcome = tea.hana.share(yuki(), yes).await;
            assert_eq!(outcome, Err(ShareError::Refused(why)));
        }
        assert!(tea.nothing_went());
    }
    tea.hana.holds(Some(&[hana(), mio()]));
    let offer = tea.given().await;
    tea.yuki.holds(None);
    let refused = Err(TakeError::Refused(OfferRefusal::AccountsNotRead));
    assert_eq!(tea.yuki.take(&offer).await, refused);
    assert_eq!(tea.yuki.told().await, Vec::new());
    tea.yuki.holds(Some(&[yuki()]));
    tea.yuki.history.opened(tea.yuki.room());
    let again = tea.yuki.offered().await;
    assert_eq!(again.key, offer.key, "it was kept");
    tea.yuki.holds(Some(&[yuki(), hana()]));
    // The offer is gone where the account looked at it again by itself first.
    let taken = tea.yuki.take(&again).await;
    let refused = Err(TakeError::Refused(OfferRefusal::OwnAccount));
    assert!(
        taken == refused || taken == Err(TakeError::Gone),
        "{taken:?}"
    );
    assert!(!tea.yuki.reads(&tea.message).await);
}

/// An account without a way to read who Kyubi's accounts are shares nothing.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_that_knows_no_others_shares_nothing() {
    let mut tea = Tea::new(HistoryVisibility::Shared).await;
    tea.hana.parts.accounts = None;
    tea.hana.restart().await;
    let outcome = tea.hana.share(yuki(), ShareYes::Skipped).await;
    let refused = ShareError::Refused(ShareRefusal::AccountsNotRead);
    assert_eq!(outcome, Err(refused));
    assert!(tea.nothing_went());
}

/// What changes while the file is uploaded counts: its key then goes
/// nowhere, and the file alone opens nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_during_the_upload_keeps_the_key_here() {
    let tea = Tea::new(HistoryVisibility::Shared).await;
    let accounts = Arc::clone(&tea.hana.accounts);
    *tea.meanwhile.lock().expect("no panic") = Some(Box::new(move || {
        let both = vec![hana().to_owned(), yuki().to_owned()];
        *accounts.lock().expect("no panic") = Some(both);
    }));
    let outcome = tea.hana.share(yuki(), ShareYes::Skipped).await;
    let refused = ShareError::Refused(ShareRefusal::OwnAccount);
    assert_eq!(outcome, Err(refused));
    assert_eq!(tea.uploads.lock().expect("no panic").len(), 1);
    assert!(tea.to_device.lock().expect("no panic").is_empty());
}

/// So does the user's own word that the account only reads there: the room was
/// not read-only when they confirmed it (B1423).
#[tokio::test(flavor = "multi_thread")]
async fn a_room_made_read_only_during_the_upload_keeps_the_key_here() {
    let mut tea = Tea::new(HistoryVisibility::Shared).await;
    let quiet = Arc::new(AtomicBool::new(false));
    tea.hana.restart_reading_only(Arc::clone(&quiet)).await;
    *tea.meanwhile.lock().expect("no panic") = Some(Box::new(move || {
        quiet.store(true, Ordering::SeqCst);
    }));
    let outcome = tea.hana.share(yuki(), ShareYes::Skipped).await;
    assert_eq!(outcome, Err(ShareError::HeldBack(HeldBack::ReadOnly)));
    assert_eq!(tea.uploads.lock().expect("no panic").len(), 1);
    assert!(tea.to_device.lock().expect("no panic").is_empty());
}

/// A device that the user blocks while the homeserver is asked for one of its
/// keys, the last request before the message, gets nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_blocked_in_the_last_moment_gets_nothing() {
    let tea = Tea::new(HistoryVisibility::Shared).await;
    let waits = Duration::from_secs(1);
    let asked = slow_claims(&tea.server, &tea.hana.client, waits).await;
    let blocks = async {
        while asked.load(Ordering::Relaxed) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let encryption = tea.hana.client.encryption();
        let device = encryption
            .get_device(yuki(), device_id!("YUKIDEVICE"))
            .await;
        let device = device.expect("the store reads").expect("a known device");
        let blocked = device.set_local_trust(LocalTrust::BlackListed).await;
        blocked.expect("it is blocked");
    };
    let share = tea.hana.share(yuki(), ShareYes::Skipped);
    let (outcome, ()) = tokio::join!(share, blocks);
    assert_eq!(outcome, Err(ShareError::Failed("changed")));
    tokio::time::sleep(waits).await;
    assert!(tea.to_device.lock().expect("no panic").is_empty());
}

/// *Not now*, or a newer offer, while the file is on its way: its keys are
/// not taken.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_nobody_wants_any_more_opens_nothing() {
    for newer in [false, true] {
        let mut tea = Tea::new(HistoryVisibility::Shared).await;
        tea.send().await;
        let slow = ResponseTemplate::new(200)
            .set_body_bytes(tea.uploaded())
            .set_delay(Duration::from_secs(3));
        Mock::given(method("GET"))
            .and(path_regex("^/_matrix/client/v1/media/download/"))
            .respond_with(slow)
            .mount(tea.server.server())
            .await;
        tea.yuki.history.opened(tea.yuki.room());
        tea.deliver().await;
        let offer = tea.yuki.offered().await;
        let answer = tea.yuki.press_get(&offer);
        assert_eq!(tea.yuki.told().await[0].phase, OfferPhase::Fetching);
        assert_eq!(tea.yuki.take(&offer).await, Err(TakeError::UnderWay));
        if newer {
            tea.send().await;
            tea.deliver().await;
            assert_ne!(tea.yuki.offered().await.key, offer.key);
        } else {
            let no = HistoryCommand::NotNow { key: offer.key };
            assert!(tea.yuki.history.command(no).is_none());
            assert_eq!(tea.yuki.told().await, Vec::new());
        }
        assert_eq!(answer.await.expect("answered"), Err(TakeError::Gone));
        assert!(!tea.yuki.reads(&tea.message).await);
    }
}

/// Of a bundle that says more than its room's keys, only those are taken: no
/// key of another room, none said to be of the account's own device, and no
/// word on what is withheld.
#[tokio::test(flavor = "multi_thread")]
async fn only_the_rooms_keys_of_other_people_are_taken() {
    let mut tea = Tea::new(HistoryVisibility::Shared).await;
    tea.given().await;
    let room = room_id!("!tea:hs.test");
    let reader = Reader {
        read_only: None,
        client: tea.yuki.client.clone(),
        keys: tea.yuki.keys.clone(),
        parts: tea.yuki.parts.clone(),
        send_to: SendTo::CrossSignedDevices,
        identities: None,
    };
    let (tell, _events) = mpsc::unbounded_channel();
    let key = Arc::clone(&tea.yuki.store_key);
    let (_history, tasks) = History::new(
        Some(reader.clone()),
        tell,
        key,
        Busy::default(),
        tea.yuki.read_only.clone(),
        Turns::default(),
    );
    let watch = tasks.expect("there are parts").offers;
    let details = watch.details(room, hana()).await;
    let details = details.expect("the offer is in the store");
    let file = read_file(&reader, &details.bundle_data.file).await;
    let Ok(file) = file else {
        panic!("the file is served")
    };
    let bundle = serde_json::to_value(file).expect("JSON");
    let good = &bundle["room_keys"][0];
    let own = tea.yuki.client.encryption().get_own_device().await;
    let own = own.expect("the store is open").expect("it has a device");
    let mut foreign = good.clone();
    foreign["room_id"] = json!("!other:hs.test");
    let mut own_key = good.clone();
    own_key["sender_key"] = json!(own.curve25519_key().expect("a key").to_base64());
    let mut own_signed = good.clone();
    let signing = own.ed25519_key().expect("a key").to_base64();
    own_signed["sender_claimed_keys"] = json!({ "ed25519": signing });
    let withheld = json!([{
        "algorithm": "m.megolm.v1.aes-sha2",
        "code": "m.history_not_shared",
        "reason": "Not shared",
        "room_id": room,
        "session_id": "ANOTHERSESSION",
        "sender_key": good["sender_key"],
        "from_device": "HANADEVICE",
    }]);
    let take = async |keys: &[&Value]| {
        let bundle = json!({ "room_keys": keys, "withheld": withheld });
        let bundle = serde_json::from_value(bundle).expect("a bundle");
        watch.import(&details, bundle).await
    };
    let bad = take(&[&foreign, &own_key, &own_signed]).await;
    assert!(matches!(bad, Err(FetchEnd::FailedForGood)));
    assert!(!tea.yuki.reads(&tea.message).await);
    let some = take(&[&foreign, good, &own_key]).await;
    assert!(matches!(some, Ok(1)));
    assert!(tea.yuki.reads(&tea.message).await);
    let store = &tea.yuki.parts.store;
    let other = store
        .get_inbound_group_sessions_by_room_id(room_id!("!other:hs.test"))
        .await;
    assert_eq!(other.expect("the store is open").len(), 0);
    let said = store.get_withheld_sessions_by_room_id(room).await;
    assert!(said.expect("the store is open").is_empty());
}

/// How large the file of a long-lived room is, and how long both sides take:
/// 5,000 sessions, a tenth of the most that a recipient takes. Its numbers
/// are in accounts-and-crypto.md.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement, not a check"]
async fn the_size_and_time_of_five_thousand_sessions() {
    use matrix_sdk_base::crypto::vodozemac::megolm::{
        GroupSession, InboundGroupSession, SessionConfig,
    };
    let room = tea();
    let mut tea = Tea::new(HistoryVisibility::Shared).await;
    tea.given().await;
    let reader = Reader {
        read_only: None,
        client: tea.yuki.client.clone(),
        keys: tea.yuki.keys.clone(),
        parts: tea.yuki.parts.clone(),
        send_to: SendTo::CrossSignedDevices,
        identities: None,
    };
    let (tell, _events) = mpsc::unbounded_channel();
    let (_history, tasks) = History::new(
        Some(reader.clone()),
        tell,
        Arc::clone(&tea.yuki.store_key),
        Busy::default(),
        tea.yuki.read_only.clone(),
        Turns::default(),
    );
    let watch = tasks.expect("there are parts").offers;
    let details = watch.details(room, hana()).await;
    let details = details.expect("the offer is in the store");
    let file = read_file(&reader, &details.bundle_data.file).await;
    let Ok(file) = file else {
        panic!("the file is served")
    };
    let good = serde_json::to_value(file).expect("JSON")["room_keys"][0].take();
    let keys: Vec<Value> = (0..5_000)
        .map(|_| {
            let config = SessionConfig::version_1();
            let key = GroupSession::new(config).session_key();
            let mut session = InboundGroupSession::new(&key, config);
            let mut one = good.clone();
            one["session_id"] = json!(session.session_id());
            let first = session.export_at(0).expect("it starts there");
            one["session_key"] = json!(first.to_base64());
            one
        })
        .collect();
    let bundle = json!({ "room_keys": keys, "withheld": [] });
    let bundle = serde_json::from_value(bundle).expect("a bundle");
    let from = std::time::Instant::now();
    let Ok(taken) = watch.import(&details, bundle).await else {
        panic!("they are taken")
    };
    let import = from.elapsed();
    assert_eq!(taken, 5_000);
    let from = std::time::Instant::now();
    let key = tea.yuki.room();
    let made = reader.bundle(key.0, room, None).await;
    let made = made.expect("the store is open");
    let sessions = made.room_keys.len();
    let file = super::super::written(made).expect("it fits");
    let make = from.elapsed();
    println!(
        "{sessions} sessions, {} bytes, made in {make:?}, taken in {import:?}",
        file.len()
    );
}

/// A device that the person didn't sign gets nothing, which the question
/// says; and none does once the user blocked the only one they signed.
#[tokio::test(flavor = "multi_thread")]
async fn only_signed_and_unblocked_devices_get_the_keys() {
    let tea = Tea::new(HistoryVisibility::Shared).await;
    let tablet = device_id!("YUKITABLET");
    let tablet = tea
        .server
        .client_builder_for_crypto_end_to_end(yuki(), tablet);
    let tablet = tablet.build().await;
    tea.server.mock_sync().ok_and_run(&tablet, |_| {}).await;
    let asks = tea.hana.share(yuki(), ShareYes::NotAsked).await;
    let Ok(ShareEnd::Ask(mentions)) = asks else {
        panic!("a question comes first, not {asks:?}")
    };
    assert_eq!((mentions.not_signed, mentions.blocked), (1, 0));
    tea.send().await;
    assert_eq!(tea.to_device.lock().expect("no panic").len(), 1);
    let encryption = tea.hana.client.encryption();
    let device = encryption
        .get_device(yuki(), device_id!("YUKIDEVICE"))
        .await;
    let device = device.expect("the store is open").expect("known");
    let block = LocalTrust::BlackListed;
    device.set_local_trust(block).await.expect("it is kept");
    let outcome = tea.hana.share(yuki(), ShareYes::Skipped).await;
    let refused = ShareError::Refused(ShareRefusal::DevicesBlocked);
    assert_eq!(outcome, Err(refused));
    assert_eq!(tea.uploads.lock().expect("no panic").len(), 1);
}

/// An account that gives keys to verified people only does so here too, and
/// a verified person whose identity changed gets none.
#[tokio::test(flavor = "multi_thread")]
async fn verified_people_only_and_as_they_were_verified() {
    let tea = Tea::sending(HistoryVisibility::Shared, SendTo::VerifiedDevices).await;
    let outcome = tea.hana.share(yuki(), ShareYes::Skipped).await;
    let refused = ShareError::Refused(ShareRefusal::VerifiedPeopleOnly);
    assert_eq!(outcome, Err(refused));
    assert!(tea.nothing_went());
    let identity = tea
        .hana
        .client
        .encryption()
        .request_user_identity(yuki())
        .await;
    let identity = identity.expect("the server answers").expect("known");
    identity.verify().await.expect("Hana's identity signs it");
    tea.send().await;
    // Yuki starts over with a new identity.
    let encryption = tea.yuki.client.encryption();
    let reset = encryption.bootstrap_cross_signing(None).await;
    reset.expect("the mock takes the keys");
    let outcome = tea.hana.share(yuki(), ShareYes::Skipped).await;
    let refused = ShareError::Refused(ShareRefusal::IdentityChanged);
    assert_eq!(outcome, Err(refused));
    assert_eq!(tea.uploads.lock().expect("no panic").len(), 1);
}

/// A person whose identity changed stands as they did while their new
/// verification is only asked for (D873), though the SDK forgets that it
/// changed: they get no older messages until they are verified or the user
/// goes on without (B1664).
#[tokio::test(flavor = "multi_thread")]
async fn a_verification_that_was_only_asked_for_opens_nothing() {
    let tea = Tea::new(HistoryVisibility::Shared).await;
    let hana = &tea.hana;
    let encryption = hana.client.encryption();
    let identity = encryption.request_user_identity(yuki()).await;
    let identity = identity.expect("the server answers").expect("known");
    identity.verify().await.expect("Hana's identity signs it");
    tea.send().await;
    let reset = tea.yuki.client.encryption().reset_cross_signing().await;
    reset.expect("the mock takes the keys");
    let changed = encryption.request_user_identity(yuki()).await;
    changed.expect("the server answers").expect("known");
    let (events, _received) = mpsc::unbounded_channel();
    let (identities, _watch) = Identities::new(
        hana.client.clone(),
        hana.keys.clone(),
        SendTo::CrossSignedDevices,
        events,
        Arc::clone(&hana.store_key),
        None,
    );
    let reader = Reader {
        read_only: None,
        client: hana.client.clone(),
        keys: hana.keys.clone(),
        parts: hana.parts.clone(),
        send_to: SendTo::CrossSignedDevices,
        identities: Some(identities.clone()),
    };
    assert_eq!(reader.identity(yuki()).await, PersonIdentity::Changed);
    let mut told = reader.people_changes().await;
    let asked = identities.before_verifying(yuki(), None).await;
    asked.expect("the store takes it");
    let sdk = encryption.get_user_identity(yuki()).await;
    let sdk = sdk.expect("the store is open").expect("known");
    assert!(
        !sdk.has_verification_violation(),
        "the SDK has forgotten it"
    );
    assert_eq!(reader.identity(yuki()).await, PersonIdentity::Changed);
    let heard = tokio::time::timeout(Duration::from_secs(20), async {
        while told.next().await.expect("the account runs").is_some() {}
    });
    heard.await.expect("what is owed is told too");
    sdk.verify()
        .await
        .expect("Hana's identity signs the new one");
    let now = encryption.request_user_identity(yuki()).await;
    now.expect("the server answers").expect("known");
    assert_eq!(reader.identity(yuki()).await, PersonIdentity::Verified);
}

/// The account's key backup is read for a share the user wants, not for the
/// question; once it was read whole, never again. While it fails, the keys
/// that are here go.
#[tokio::test(flavor = "multi_thread")]
async fn the_backup_is_read_once_the_user_wants_to_share() {
    let tea = Tea::new(HistoryVisibility::Shared).await;
    let server = &tea.server;
    server.mock_room_keys_version().none().mount().await;
    server.mock_add_room_keys_version().ok().mount().await;
    let backups = tea.hana.client.encryption().backups();
    backups.create().await.expect("a backup is made");
    let asked = Arc::new(Mutex::new(0));
    let backup = |status: u16| {
        let asked = Arc::clone(&asked);
        Mock::given(method("GET"))
            .and(path_regex("/room_keys/keys/"))
            .respond_with(move |_: &matrix_sdk::test_utils::wiremock::Request| {
                *asked.lock().expect("no panic") += 1;
                ResponseTemplate::new(status).set_body_json(json!({ "sessions": {} }))
            })
    };
    let count = || *asked.lock().expect("no panic");
    let fails = backup(400).mount_as_scoped(server.server()).await;
    let asks = tea.hana.share(yuki(), ShareYes::NotAsked).await;
    assert!(matches!(asks, Ok(ShareEnd::Ask(_))));
    assert_eq!(count(), 0);
    tea.send().await;
    assert_eq!(count(), 1);
    drop(fails);
    backup(200).mount(server.server()).await;
    tea.send().await;
    tea.send().await;
    assert_eq!(count(), 2);
}

/// The list of what is withheld only explains, so it stays behind where the
/// file would be longer than a recipient reads.
#[test]
fn a_bundle_that_is_too_long_goes_without_what_is_withheld() {
    use super::super::written;
    let most = usize::try_from(kyubi_core::history_share::MOST_BUNDLE_BYTES).expect("fits");
    let withheld = |length: usize| {
        let entry = json!({
            "algorithm": "m.megolm.v1.aes-sha2",
            "code": "m.history_not_shared",
            "reason": "Not shared",
            "room_id": tea(),
            "session_id": "S".repeat(length),
            "sender_key": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            "from_device": "HANADEVICE",
        });
        let bundle = json!({ "room_keys": [], "withheld": [entry] });
        serde_json::from_value::<RoomKeyBundle>(bundle).expect("a bundle")
    };
    let short = written(withheld(10)).expect("it fits");
    assert!(String::from_utf8_lossy(&short).contains("history_not_shared"));
    let long = written(withheld(most)).expect("it fits without them");
    assert!(!String::from_utf8_lossy(&long).contains("history_not_shared"));
}

/// Whoever opens a room is told what is offered in it even where that is
/// nothing: a window may still show what held before (B1246).
#[tokio::test(flavor = "multi_thread")]
async fn an_open_room_is_told_even_that_nothing_is_offered() {
    let mut tea = Tea::new(HistoryVisibility::Shared).await;
    tea.yuki.history.opened(tea.yuki.room());
    assert_eq!(tea.yuki.told().await, Vec::new());
    let offer = tea.given().await;
    tea.yuki.history.opened(tea.yuki.room());
    assert_eq!(tea.yuki.told().await, vec![offer]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_offer_from_somebody_new_shows_without_another_sync() {
    let mut tea = Tea::new(HistoryVisibility::Shared).await;
    tea.send().await;
    tea.deliver().await;
    let encryption = tea.yuki.client.encryption();
    let device = encryption.get_device(hana(), device_id!("HANADEVICE"));
    let device = device.await.expect("the store answers");
    assert!(device.is_none(), "nobody asked for Hana's devices yet");

    tea.yuki.history.opened(tea.yuki.room());
    tea.yuki.offered().await;
}

fn house() -> &'static RoomId {
    room_id!("!house:hs.test")
}

impl Tea {
    /// Yuki accepted `by`'s invitation to a space whose members may join the
    /// room, and joined the room `ago` since, invited to it or not.
    async fn came_by_the_space(&self, by: &UserId, ago: Duration, invited: bool) {
        self.comes_by_the_space(by, ago, invited).await;
        // The invitation counts once the homeserver has said who `by` is and the
        // account wrote that down. Mio has no identity to wait for.
        let spaces = usize::from(by != mio());
        let noted = async {
            while self.own_joinings().await != (2, spaces) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        let noted = tokio::time::timeout(WAIT, noted).await;
        noted.expect("both joinings are written down");
    }

    /// The same, while the homeserver may still be asked who `by` is.
    async fn comes_by_the_space(&self, by: &UserId, ago: Duration, invited: bool) {
        let f = EventFactory::new().sender(by);
        let client = &self.yuki.client;
        let invitation = InvitedRoomBuilder::new(house())
            .add_state_event(f.create(by, RoomVersionId::V11).with_space_type())
            .add_state_event(f.member(by).invited(yuki()));
        let sync = self.server.mock_sync();
        sync.ok_and_run(client, |sync| {
            sync.add_invited_room(invitation);
        })
        .await;
        let joins = self.yuki.history.own_joins().expect("there are parts");
        let before = joins.before(Some(house())).await;
        let space = JoinedRoomBuilder::new(house())
            .add_state_event(f.create(by, RoomVersionId::V11).with_space_type())
            .add_state_event(f.member(by))
            .add_state_event(f.member(yuki()).sender(yuki()));
        self.server.sync_room(client, space).await;
        before.over(house());
        let f = EventFactory::new().room(tea()).sender(hana());
        let of_house = AllowRule::room_membership(house().to_owned());
        let rule = JoinRule::Restricted(Restricted::new(vec![of_house]));
        let opened = JoinedRoomBuilder::new(tea()).add_state_event(f.room_join_rules(rule));
        self.server.sync_room(client, opened).await;
        let now = crate::account::notify::now_ms().expect("after the epoch");
        let ago = u64::try_from(ago.as_millis()).expect("a short time");
        self.yuki.history.note(Note::Joined(Joined {
            room: tea().to_owned(),
            invited,
            by: invited.then(|| by.to_owned()),
            at_ms: now - ago,
        }));
    }

    /// How many joinings and accepted invitations to spaces Yuki's account has
    /// written down.
    async fn own_joinings(&self) -> (usize, usize) {
        let store = self.yuki.client.state_store();
        let sealed = store.get_custom_value(OWN_JOINS_KEY).await;
        let Some(sealed) = sealed.expect("the store answers") else {
            return (0, 0);
        };
        let key = self.yuki.store_key.as_bytes();
        let written = open(key, Purpose::OwnJoins, &sealed).expect("it opens");
        let written: Value = serde_json::from_slice(&written).expect("it is JSON");
        let count = |what: &str| written[what].as_array().map_or(0, Vec::len);
        (count("rooms"), count("spaces"))
    }

    fn visit(&self) {
        let room = self.yuki.room();
        let visited = self.yuki.history.command(HistoryCommand::Visited { room });
        assert!(visited.is_none());
    }

    fn leave(&self) {
        let room = self.yuki.room();
        let left = self.yuki.history.command(HistoryCommand::Left { room });
        assert!(left.is_none());
    }

    /// Yuki reads the message, and the notice said nothing all the while.
    async fn read_unasked(&mut self) {
        let read = async {
            while !self.yuki.reads(&self.message).await {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        let read = tokio::time::timeout(WAIT, read).await;
        read.expect("the keys come by themselves");
        while let Ok(event) = self.yuki.events.try_recv() {
            if let AccountEvent::OfferedHistory { offers, .. } = event {
                assert_eq!(offers, Vec::new(), "nothing is asked");
            }
        }
    }

    /// Keys that are taken without a question have come, and the homeserver
    /// answers so many requests for their file with `status`, or all.
    async fn fetching(status: u16, times: Option<u64>) -> Self {
        let tea = Box::pin(Self::new(HistoryVisibility::Shared)).await;
        tea.came_by_the_space(hana(), Duration::from_secs(60), false)
            .await;
        tea.yuki.history.opened(tea.yuki.room());
        tea.send().await;
        tea.serve(tea.uploaded()).await;
        let fails = Mock::given(method("GET"))
            .and(path_regex("^/_matrix/client/v1/media/download/"))
            .respond_with(ResponseTemplate::new(status))
            .with_priority(1);
        let fails = match times {
            Some(times) => fails.up_to_n_times(times),
            None => fails,
        };
        fails.mount(tea.server.server()).await;
        tea.deliver().await;
        tea
    }

    /// The first offer that the notice shows.
    async fn failed(&mut self) -> OfferedHistory {
        loop {
            if let [offer] = self.yuki.told().await.as_slice() {
                return offer.clone();
            }
        }
    }

    /// How often a file was fetched.
    async fn fetched(&self) -> usize {
        let requests = self.server.server().received_requests().await;
        let requests = requests.expect("they are recorded");
        let files = requests.iter();
        files
            .filter(|request| request.url.path().contains("/media/download/"))
            .count()
    }
}

/// Keys from whoever's invitation to the room's space was accepted are taken
/// without a question, but only once the user opens the room. A restart
/// forgets none of it.
#[tokio::test(flavor = "multi_thread")]
async fn what_came_with_a_space_invitation_is_taken_when_the_room_opens() {
    let mut tea = Tea::new(HistoryVisibility::Shared).await;
    tea.came_by_the_space(hana(), Duration::from_secs(7_200), false)
        .await;
    tea.send().await;
    tea.serve(tea.uploaded()).await;
    tea.deliver().await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    tea.yuki.restart().await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(tea.fetched().await, 0, "it waits for the user");
    // In the app's order: a room is open before the user is known to be there,
    // and until then it asks nothing (B1428).
    tea.yuki.history.opened(tea.yuki.room());
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(tea.fetched().await, 0, "an open room is not a visit");
    tea.visit();
    tea.read_unasked().await;
    assert_eq!(tea.fetched().await, 1);
}

/// A file that doesn't come at first is fetched again by itself, and nothing
/// is asked meanwhile (B1498). The room was joined just now, and the user did
/// nothing in it yet.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_taken_without_a_question_is_tried_again() {
    let mut tea = Tea::fetching(503, Some(1)).await;
    tea.read_unasked().await;
    assert_eq!(tea.fetched().await, 2);
}

/// After five more tries the notice offers it, and so it does at once where
/// the homeserver asks for a pause.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_never_comes_is_asked_about() {
    for (status, tries) in [(503, 6), (429, 1)] {
        let mut tea = Tea::fetching(status, None).await;
        assert_eq!(tea.failed().await.phase, OfferPhase::Failed);
        assert_eq!(tea.fetched().await, tries, "{status}");
    }
}

/// Each try is judged by what holds then: nothing is fetched again once the
/// room is closed, or the account left the space that the keys came with.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_is_not_tried_again_where_it_would_not_be_taken() {
    for closed in [true, false] {
        let mut tea = Tea::fetching(503, Some(1)).await;
        let asked = async {
            while tea.fetched().await == 0 {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        let asked = tokio::time::timeout(WAIT, asked).await;
        asked.expect("the file is fetched");
        let room = tea.yuki.room();
        if closed {
            tea.yuki.history.closed(room);
            tokio::time::sleep(Duration::from_secs(6)).await;
            tea.yuki.history.opened(room);
        } else {
            let client = &tea.yuki.client;
            let left = LeftRoomBuilder::new(house());
            tea.server.sync_room(client, left).await;
        }
        let offer = tea.failed().await;
        assert_eq!(offer.phase, OfferPhase::Failed);
        assert_eq!(tea.fetched().await, 1);
        let taken = tea.yuki.take(&offer).await;
        assert!(matches!(taken, Ok(Taken::Here { .. })));
    }
}

/// What comes for a room that is still open while the user is elsewhere isn't
/// asked about, and is taken once they are back (B1428).
#[tokio::test(flavor = "multi_thread")]
async fn a_room_the_user_left_asks_nothing() {
    let mut tea = Tea::new(HistoryVisibility::Shared).await;
    tea.came_by_the_space(hana(), Duration::from_secs(7_200), false)
        .await;
    tea.yuki.history.opened(tea.yuki.room());
    tea.visit();
    tea.leave();
    tea.send().await;
    tea.serve(tea.uploaded()).await;
    tea.deliver().await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(tea.fetched().await, 0);
    tea.visit();
    tea.read_unasked().await;
}

/// While the homeserver is asked who the person is whose invitation to the
/// space was accepted, nothing is asked about what they offer either (B1428).
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_asked_while_the_inviter_is_looked_up() {
    use matrix_sdk::ruma::api::client::keys::get_keys;
    let mut tea = Tea::new(HistoryVisibility::Shared).await;
    tea.send().await;
    tea.serve(tea.uploaded()).await;
    let client = tea.yuki.client.clone();
    let known = client.encryption().request_user_identity(hana()).await;
    assert!(known.expect("the mock answers").is_some());
    let mut ask = get_keys::v3::Request::new();
    ask.device_keys = BTreeMap::from([(hana().to_owned(), Vec::new())]);
    let keys = client.send(ask).await.expect("the mock answers");
    let keys = json!({
        "device_keys": keys.device_keys,
        "master_keys": keys.master_keys,
        "self_signing_keys": keys.self_signing_keys,
    });
    let slow = ResponseTemplate::new(200)
        .set_body_json(keys)
        .set_delay(Duration::from_secs(3));
    Mock::given(method("POST"))
        .and(path_regex("^/_matrix/client/.*/keys/query"))
        .respond_with(slow)
        .with_priority(1)
        .mount(tea.server.server())
        .await;
    tea.yuki.history.opened(tea.yuki.room());
    tea.comes_by_the_space(hana(), Duration::from_secs(60), false)
        .await;
    // On a machine that takes longer for this than the homeserver for its answer
    // the test sees less, and doesn't fail.
    let joined = async {
        while tea.own_joinings().await.0 != 2 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let joined = tokio::time::timeout(WAIT, joined).await;
    joined.expect("both joinings are written down");
    tea.deliver().await;
    tea.read_unasked().await;
}

/// While the room is open, such keys are taken as they come in the first hour
/// after the joining. Later they wait until the user opens the room again.
#[tokio::test(flavor = "multi_thread")]
async fn keys_that_come_late_to_an_open_room_wait() {
    let mut tea = Tea::new(HistoryVisibility::Shared).await;
    tea.came_by_the_space(hana(), Duration::from_secs(60), false)
        .await;
    tea.yuki.history.opened(tea.yuki.room());
    tea.visit();
    tea.send().await;
    tea.serve(tea.uploaded()).await;
    tea.deliver().await;
    tea.read_unasked().await;

    let mut tea = Tea::new(HistoryVisibility::Shared).await;
    tea.came_by_the_space(hana(), Duration::from_secs(7_200), false)
        .await;
    tea.visit();
    let _offer = tea.given().await;
    assert_eq!(tea.fetched().await, 0);
    tea.visit();
    let read = async {
        while !tea.yuki.reads(&tea.message).await {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let read = tokio::time::timeout(WAIT, read).await;
    read.expect("the user opened it again");
}

/// Somebody else's invitation to the space, one to the room itself, or a
/// joining of days ago: the offer waits for a yes.
#[tokio::test(flavor = "multi_thread")]
async fn other_keys_are_asked_about_in_a_room_of_a_space_too() {
    let day = Duration::from_hours(24);
    for (by, ago, invited) in [
        (mio(), Duration::ZERO, false),
        (hana(), Duration::ZERO, true),
        (hana(), day, false),
    ] {
        let mut tea = Tea::new(HistoryVisibility::Shared).await;
        tea.came_by_the_space(by, ago, invited).await;
        let _offer = tea.given().await;
        tea.visit();
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_eq!(tea.fetched().await, 0);
        assert!(!tea.yuki.reads(&tea.message).await);
    }
}
