// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of a room's older messages given to somebody already in it
//! (D1100 to D1103), against matrix-sdk's `MatrixMockServer`: two accounts
//! built by Kyubi's own constructor, with real keys, where one has joined by
//! itself and lacks the messages from before. Every identifier is synthetic.

use std::path::PathBuf;
use std::sync::Mutex;

use matrix_sdk::Client;
use matrix_sdk::ruma::events::room::encrypted::OriginalSyncRoomEncryptedEvent;
use matrix_sdk::ruma::events::room::history_visibility::HistoryVisibility;
use matrix_sdk::ruma::events::room::message::RoomMessageEventContent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{
    DeviceId, OwnedDeviceId, RoomVersionId, device_id, event_id, mxc_uri, room_id, user_id,
};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_test::event_factory::EventFactory;
use serde_json::{Value, json};

use super::super::{History, HistoryCommand, ShareEnd, ShareError, share_reply, take_reply};
use super::*;
use crate::account::actor::Busy;
use crate::account::rows::Keys;
use crate::account::{
    AccountDirs, BackupDownload, ClientSpec, KeyExchange, ReceiveFrom, SendTo, Stage, Threading,
    Versions, restore, url_parts,
};
use crate::storage::AcctId;
use crate::storage::registry::NetworkPolicy;
use crate::storage::secrets::FileStore;
use kyubi_core::history_share::{ShareRefusal, ShareYes};
use kyubi_core::network::Environment;

const WAIT: Duration = Duration::from_secs(20);

fn tea() -> &'static RoomId {
    room_id!("!tea:hs.test")
}

fn hana() -> &'static UserId {
    user_id!("@hana:hs.test")
}

fn yuki() -> &'static UserId {
    user_id!("@yuki:hs.test")
}

fn mio() -> &'static UserId {
    user_id!("@mio:hs.test")
}

/// One account with the task that keeps its offers.
struct Side {
    client: Client,
    keys: Keys,
    parts: super::super::HistoryParts,
    store_key: Arc<StoreKey>,
    history: History,
    events: mpsc::UnboundedReceiver<AccountEvent>,
    busy: Busy,
    dir: PathBuf,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Side {
    fn drop(&mut self) {
        self.task.abort();
        let _left = std::fs::remove_dir_all(&self.dir);
    }
}

impl Side {
    /// Signs `user` in at `server` as its client number `number`, through
    /// the constructor every account goes through.
    async fn new(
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
        let parts = beside.history;
        let busy = Busy::default();
        let (history, events, task) = watch(&client, &keys, &parts, &store_key, &busy, send_to);
        Self {
            client,
            keys,
            parts,
            store_key,
            history,
            events,
            busy,
            dir,
            task,
        }
    }

    /// Stops the task and starts it anew on the same store, as a restart
    /// does.
    async fn restart(&mut self) {
        self.task.abort();
        let _ended = (&mut self.task).await;
        self.keys = Keys::default();
        (self.history, self.events, self.task) = watch(
            &self.client,
            &self.keys,
            &self.parts,
            &self.store_key,
            &self.busy,
            SendTo::CrossSignedDevices,
        );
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

    /// Takes an offer as the notice shows it.
    async fn take(&self, offer: &OfferedHistory) -> TakeOutcome {
        let (done, answer) = take_reply();
        let taken = self.history.command(HistoryCommand::Take {
            key: offer.key,
            shown_as: offer.known_as.expect("it can be taken"),
            done,
        });
        assert!(taken.is_none(), "the account's task does it");
        tokio::time::timeout(WAIT, answer)
            .await
            .expect("a take is answered in time")
            .expect("a take is answered")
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
    tokio::task::JoinHandle<()>,
);

fn watch(
    client: &Client,
    keys: &Keys,
    parts: &super::super::HistoryParts,
    store_key: &Arc<StoreKey>,
    busy: &Busy,
    send_to: SendTo,
) -> Watched {
    let reader = Reader {
        client: client.clone(),
        keys: keys.clone(),
        parts: parts.clone(),
        send_to,
        own_users: None,
    };
    let (tell, events) = mpsc::unbounded_channel();
    let key = Arc::clone(store_key);
    let (history, watch) = History::new(Some(reader), tell, key, busy.clone());
    let task = tokio::spawn(watch.expect("there are parts").run());
    (history, events, task)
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
}

impl Tea {
    /// The room's history is open as `visibility` says. Mio is in it too, whose
    /// device no identity has signed.
    async fn new(visibility: HistoryVisibility) -> Self {
        let server = MatrixMockServer::new().await;
        let versions = server.mock_versions().with_simplified_sliding_sync();
        versions.ok().mount().await;
        server.mock_crypto_endpoints_preset().await;
        let config = server.mock_authenticated_media_config();
        config.ok_default().mount().await;
        let (uploads, to_device) = capture(&server).await;
        let send_to = SendTo::CrossSignedDevices;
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
        let joined = |f: &EventFactory| {
            JoinedRoomBuilder::new(tea())
                .add_state_event(f.create(hana(), RoomVersionId::V11))
                .add_state_event(f.member(hana()))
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

type Captured = (Arc<Mutex<Vec<Vec<u8>>>>, Arc<Mutex<Vec<Value>>>);

/// Takes uploads and to-device messages, and keeps them.
async fn capture(server: &MatrixMockServer) -> Captured {
    let uploads = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&uploads);
    Mock::given(method("POST"))
        .and(path_regex("^/_matrix/media/v3/upload"))
        .respond_with(move |request: &matrix_sdk::test_utils::wiremock::Request| {
            let mut kept = kept.lock().expect("no panic");
            kept.push(request.body.clone());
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
    (uploads, to_device)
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
/// away after one. What the person sends later is a new offer.
#[tokio::test(flavor = "multi_thread")]
async fn offers_and_answers_outlast_a_restart() {
    let mut tea = Tea::new(HistoryVisibility::Shared).await;
    let offer = tea.given().await;
    tea.yuki.restart().await;
    tea.yuki.history.opened(tea.yuki.room());
    let again = tea.yuki.offered().await;
    assert_eq!(again.user_id, offer.user_id);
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
