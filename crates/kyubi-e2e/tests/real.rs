// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T1a, the real-server tier
//! ([testing-and-automation.md](../../../docs/testing-and-automation.md#tiers)):
//! scripted peers against the throwaway tuwunel that `just e2e` starts and
//! seeds, and kyubi's own account: logged in through kyubi's constructors
//! and driven through its actor's `AccountHandle`, with no window.
//!
//! Every test here is `#[ignore]`d, so `just test` lists it as skipped
//! instead of running it without a server. `just e2e` runs them with
//! `--run-ignored only` and the fixture's path in `KYUBI_E2E_FIXTURE`.
//! Without that variable a test fails; it never passes vacuously.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use eyeball_im::Vector;
use kyubi_core::egress::Stage;
use kyubi_core::network::Environment;
use kyubi_e2e_peer::{Fixture, Peer};
use kyubi_matrix::account::actor::{
    self, AccountEvent, AccountHandle as _, ActorHandle, Command, SessionWriter,
};
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::account::rows::{RoomEntry, RoomKey, RowContent, SendState, TimelineRow};
use kyubi_matrix::account::spaces::HierarchyUpdate;
use kyubi_matrix::account::{AccountDirs, ClientSpec, login_password, url_parts};
use kyubi_matrix::storage::{
    AcctId, FileStore, NetworkPolicy, SecretStore, SessionPlace, StoreKey,
};
use tokio::sync::{mpsc, oneshot};

/// A settings route that answers each of `values` the same for every room,
/// and nothing for any other setting, but that no room is read-only.
pub(crate) fn settings_route(
    values: Vec<(&'static str, serde_json::Value)>,
) -> RoomSettingsLookups {
    let (lookups, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let value = |key: &String| {
                let found = values.iter().find(|(k, _)| k == key);
                match found {
                    Some((_, value)) => Some(value.clone()),
                    // Unread counts as read-only (D350) and as kept out of
                    // messages to several rooms (D237), which would refuse
                    // the tests' writes.
                    None if [
                        "writing.composer.read_only",
                        "writing.several_rooms.keep_out",
                    ]
                    .contains(&key.as_str()) =>
                    {
                        Some(false.into())
                    }
                    None => None,
                }
            };
            let answer = lookup.keys.iter().map(value).collect();
            let _answered = lookup.reply.send(answer);
        }
    });
    lookups
}

pub(crate) fn fixture() -> Fixture {
    let path = std::env::var_os("KYUBI_E2E_FIXTURE")
        .map(PathBuf::from)
        .expect("KYUBI_E2E_FIXTURE should name the fixture file `just e2e` wrote");
    Fixture::load(&path).expect("the fixture file should load")
}

/// A fresh synthetic user for one test, registered through the
/// registration-token stage (Q91).
async fn register(fixture: &Fixture, role: &str) -> Peer {
    let localpart = format!("{role}-{}", fixture.run_id);
    Peer::register(
        &fixture.homeserver,
        &localpart,
        "synthetic-password",
        &fixture.registration_token,
        None,
    )
    .await
    .expect("registration through the token stage should succeed")
}

/// Two peers register, one creates a room and invites the other, the
/// invitee joins and sends, and the creator reads the message back.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn two_peers_exchange_a_message() {
    let fixture = fixture();
    let alice = register(&fixture, "msg-a").await;
    let bob = register(&fixture, "msg-b").await;
    let bob_id = bob.user_id().expect("a registered peer has a user ID");

    let room = alice
        .create_room("exchange", std::slice::from_ref(&bob_id))
        .await
        .expect("room creation should succeed");
    bob.join(&room).await.expect("the invitee should join");
    let body = format!("hello from msg-b {}", fixture.run_id);
    let sent = bob
        .send_text(&room, &body)
        .await
        .expect("send should succeed");

    let (seen, sender) = alice
        .wait_for_text(&room, &body, Duration::from_secs(20))
        .await
        .expect("the creator should see the message");
    assert_eq!(seen, sent);
    assert_eq!(sender, bob_id);
}

/// A seeded peer logs in with its password and finds the seeded message
/// room, and a message sent there reaches the other seeded peer.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn seeded_peers_share_the_general_room() {
    let fixture = fixture();
    let room = fixture
        .room("general")
        .expect("the default scenario has a general room");
    let login = |role: &str| {
        let user = fixture.user(role).expect("the role is seeded");
        Peer::login(&fixture.homeserver, &user.localpart, &user.password, None)
    };
    let a = login("peer-a").await.expect("peer-a should log in");
    let b = login("peer-b").await.expect("peer-b should log in");
    a.sync_once().await.expect("peer-a should sync");
    let body = format!("seeded hello {}", fixture.run_id);
    a.send_text(&room.room_id, &body)
        .await
        .expect("peer-a should send in general");
    let (_, sender) = b
        .wait_for_text(&room.room_id, &body, Duration::from_secs(20))
        .await
        .expect("peer-b should see the message");
    assert_eq!(Some(sender), a.user_id());
}

/// Q7 for tuwunel: a client built with `VersionBuilder::Discover`, as kyubi
/// builds its own (D13), gets a simplified sliding-sync response whose list
/// carries a room the user just created.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn simplified_sliding_sync_lists_a_new_room() {
    let fixture = fixture();
    let peer = register(&fixture, "ss-a").await;
    let room = peer
        .create_room("sliding", &[])
        .await
        .expect("room creation should succeed");
    let rooms = peer
        .sliding_sync_rooms()
        .await
        .expect("a simplified sliding-sync request should succeed");
    assert!(
        rooms.contains(&room),
        "the sliding-sync response should carry the new room"
    );
}

/// kyubi's own account, as the T1a tests drive it: kyubi's constructors
/// (`login_password`, `build_client`, `make_http_client`) and its actor,
/// reached only through `AccountHandle`, with the session persisted in a
/// fixture credential store in a temporary root.
pub(crate) struct Kyubi {
    _root: TempRoot,
    pub(crate) handle: ActorHandle,
    /// The account's client, kept only to watch what its own sync hands
    /// over (`polls.rs`: the echo of a response carries its transaction).
    /// Commands go through `handle` alone.
    pub(crate) client: matrix_sdk::Client,
    events: mpsc::UnboundedReceiver<AccountEvent>,
    pub(crate) rooms: Vector<RoomEntry>,
    pub(crate) rows: Vector<TimelineRow>,
    /// Every space browser update, in arrival order (`spaces.rs`).
    pub(crate) hierarchy: Vec<(u64, HierarchyUpdate)>,
    /// Every thread event, in arrival order (`threads.rs`).
    pub(crate) threads: Vec<kyubi_matrix::account::threads::ThreadEvent>,
    /// Each list of who asks to join a room, in arrival order
    /// (`knocking.rs`, D742).
    pub(crate) requests: Vec<kyubi_matrix::account::requests::RoomRequests>,
    /// What became of the account's own requests to join, in order (D741).
    pub(crate) answered: Vec<kyubi_matrix::account::requests::Answered>,
    /// The pinned-events lists the actor sent, in order.
    pub(crate) pins: Vec<kyubi_matrix::account::pins::PinEvent>,
    /// How each preview of a room stood, in order (D730).
    pub(crate) previews: Vec<kyubi_matrix::account::room_preview::PreviewState>,
    /// The event-focused timelines' events, in order (D68).
    pub(crate) focused: Vec<kyubi_matrix::account::focused::FocusEvent>,
    /// Each room-scope settings answer, in order (D54).
    pub(crate) room_settings: Vec<(
        RoomKey,
        kyubi_matrix::account::room_settings::RoomSettingValues,
    )>,
}

/// A temporary data root, removed on drop.
struct TempRoot(PathBuf);

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.0);
    }
}

impl Kyubi {
    /// Logs the fixture's `kyubi-a` in through kyubi's constructors with
    /// the harness allowlist naming the fixture's homeserver, persists the
    /// session, and starts the actor.
    async fn login(fixture: &Fixture, name: &str) -> Self {
        Self::login_as(fixture, "kyubi-a", name).await
    }

    /// Logs the fixture's user `role` in, as [`Self::login`] does
    /// `kyubi-a`.
    pub(crate) async fn login_as(fixture: &Fixture, role: &str, name: &str) -> Self {
        Self::login_with(fixture, role, name, kyubi_matrix::account::Threading::Off).await
    }

    /// Logs the fixture's user `role` in, as [`Self::login_as`] does, with
    /// the account's client built with `threading`.
    pub(crate) async fn login_with(
        fixture: &Fixture,
        role: &str,
        name: &str,
        threading: kyubi_matrix::account::Threading,
    ) -> Self {
        Self::login_full(fixture, role, name, threading, None).await
    }

    /// Logs the fixture's user `role` in, as [`Self::login_with`] does, with
    /// the actor's room-scope settings lookups sent to `room_settings`.
    pub(crate) async fn login_full(
        fixture: &Fixture,
        role: &str,
        name: &str,
        threading: kyubi_matrix::account::Threading,
        room_settings: Option<RoomSettingsLookups>,
    ) -> Self {
        let user = fixture
            .user(role)
            .expect("the default scenario seeds the kyubi users");
        Self::login_credentials(
            fixture,
            &user.localpart,
            &user.password,
            name,
            threading,
            room_settings,
        )
        .await
    }

    /// Logs the user `localpart` in with `password`, as [`Self::login_full`]
    /// does a fixture user: for a user a test registers itself, whose
    /// cross-signing identity this login bootstraps.
    pub(crate) async fn login_credentials(
        fixture: &Fixture,
        localpart: &str,
        password: &str,
        name: &str,
        threading: kyubi_matrix::account::Threading,
        room_settings: Option<RoomSettingsLookups>,
    ) -> Self {
        let root =
            TempRoot(std::env::temp_dir().join(format!("kyubi-t1a-{name}-{}", fixture.run_id)));
        let acct = AcctId::new_random();
        let store: Arc<dyn SecretStore> =
            Arc::new(FileStore::new(&root.0.join("secrets")).expect("fixture store"));
        let key = Arc::new(StoreKey::create(store.as_ref(), acct).expect("store key"));
        let dirs = AccountDirs::new(&root.0.join("data"), &root.0.join("cache"), acct);
        let harness = vec![url_parts(&fixture.homeserver, "harness").expect("harness URL")];
        let spec = ClientSpec {
            homeserver: &fixture.homeserver,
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
            threading,
            versions: kyubi_matrix::account::Versions::Discover,
        };
        let (client, session) = login_password(&spec, localpart, password, &|_host| {})
            .await
            .expect("kyubi logs in to the harness through its own constructors");
        let place = kyubi_matrix::storage::session::persist(
            store.as_ref(),
            &dirs.data,
            acct,
            &key,
            &session,
        )
        .expect("the session is persisted");
        assert_eq!(
            place,
            SessionPlace::Keyring,
            "a password session fits the entry"
        );
        let writer = SessionWriter {
            store,
            data: dirs.data.clone(),
            acct,
            key,
        };
        let options = actor::Options {
            room_settings,
            ..actor::Options::default()
        };
        let watched = client.clone();
        let (handle, events) = actor::start_with(acct, client, writer, options)
            .await
            .expect("the actor starts");
        Self {
            _root: root,
            handle,
            client: watched,
            events,
            rooms: Vector::new(),
            rows: Vector::new(),
            hierarchy: Vec::new(),
            threads: Vec::new(),
            requests: Vec::new(),
            answered: Vec::new(),
            pins: Vec::new(),
            previews: Vec::new(),
            focused: Vec::new(),
            room_settings: Vec::new(),
        }
    }

    /// Applies events until `done` holds or 30 s pass.
    pub(crate) async fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        self.until_within(30, what, done).await;
    }

    /// Applies events until `done` holds or `seconds` pass.
    #[expect(
        clippy::panic,
        reason = "a test helper that fails the test with what it waited for"
    )]
    pub(crate) async fn until_within(
        &mut self,
        seconds: u64,
        what: &str,
        done: impl Fn(&Self) -> bool,
    ) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(seconds);
        while !done(self) {
            let event = tokio::time::timeout_at(deadline, self.events.recv())
                .await
                .unwrap_or_else(|_| panic!("timed out waiting for {what}"))
                .expect("the actor is running");
            match event {
                AccountEvent::Rooms(diffs) => {
                    for diff in diffs {
                        diff.apply(&mut self.rooms);
                    }
                }
                AccountEvent::Timeline { diffs, .. } => {
                    for diff in diffs {
                        diff.apply(&mut self.rows);
                    }
                }
                AccountEvent::State(_)
                | AccountEvent::Spaces(_)
                | AccountEvent::OutsideSpaces(_)
                | AccountEvent::SpaceOrderNotShared
                | AccountEvent::TabRooms { .. }
                | AccountEvent::Verification { .. }
                | AccountEvent::Recovery(_)
                | AccountEvent::Backup(_)
                | AccountEvent::Device(_)
                | AccountEvent::Identities
                | AccountEvent::IdentityReset(_)
                | AccountEvent::NewRecoveryKey(_)
                | AccountEvent::TorRequired
                | AccountEvent::DatabaseShut
                | AccountEvent::InviteFailed { .. }
                | AccountEvent::ServerFacts(_)
                | AccountEvent::RoomFacts { .. }
                | AccountEvent::Notification(_)
                | AccountEvent::ReadUpTo { .. }
                | AccountEvent::ReadThere(_)
                | AccountEvent::Deleted(_)
                | AccountEvent::Arrived(_)
                | AccountEvent::Activity(_)
                | AccountEvent::Unread(_)
                | AccountEvent::Looks(_)
                | AccountEvent::Members(_)
                | AccountEvent::Moderation(_)
                | AccountEvent::Search(_)
                | AccountEvent::History(_)
                | AccountEvent::RoomInfo(_)
                | AccountEvent::Person(_)
                | AccountEvent::Typing { .. }
                | AccountEvent::RedactRights { .. }
                | AccountEvent::OfferedHistory { .. }
                | AccountEvent::LackingKeys { .. }
                | AccountEvent::SharingAhead(_)
                | AccountEvent::AheadNotNoted { .. }
                | AccountEvent::Held { .. }
                | AccountEvent::IdentityNotice { .. }
                | AccountEvent::OwnIdentity { .. }
                | AccountEvent::SpaceChildren(_)
                | AccountEvent::SpaceSettings { .. }
                | AccountEvent::Levels(_)
                | AccountEvent::RoomMentions(_)
                | AccountEvent::AccountMuted(_)
                | AccountEvent::Profile(_)
                | AccountEvent::Avatar { .. }
                | AccountEvent::AvatarsPutOff { .. }
                | AccountEvent::Quotes { .. }
                | AccountEvent::Preview { .. }
                | AccountEvent::TextPreview { .. }
                | AccountEvent::FileFacts { .. }
                | AccountEvent::OlderPhotos(_)
                | AccountEvent::Upload(_)
                | AccountEvent::Waits(_)
                | AccountEvent::KeysSaved { .. }
                | AccountEvent::ImagePacks { .. }
                | AccountEvent::BotCommands { .. }
                | AccountEvent::ReactionUses(_)
                | AccountEvent::Mutes(_)
                | AccountEvent::PutOut(_)
                | AccountEvent::DeletedByOthers(_)
                | AccountEvent::PutOutNotifies(_)
                | AccountEvent::Invited(_)
                | AccountEvent::NetworkPulse(_)
                | AccountEvent::NetworkChanged
                | AccountEvent::ServiceStatus { .. } => {}
                AccountEvent::Focused(event) => self.focused.push(event),
                AccountEvent::Requests(list) => self.requests.push(list),
                AccountEvent::Answered(answered) => self.answered.push(answered),
                AccountEvent::RoomSettings { room, values, .. } => {
                    self.room_settings.push((room, values));
                }
                AccountEvent::Hierarchy { browser, update } => {
                    self.hierarchy.push((browser, update));
                }
                AccountEvent::Threads(event) => self.threads.push(event),
                AccountEvent::Pins(event) => self.pins.push(event),
                AccountEvent::RoomPreview(state) => self.previews.push(state),
            }
        }
    }

    /// Waits for the room list to show `name` and opens its timeline.
    pub(crate) async fn open(&mut self, name: &str) -> RoomKey {
        self.until("the room in the room list", |k| {
            k.rooms.iter().any(|e| e.name == name)
        })
        .await;
        let room = self
            .rooms
            .iter()
            .find(|e| e.name == name)
            .map(|e| e.room)
            .expect("the room is listed");
        self.handle
            .command(Command::OpenTimeline {
                room,
                claims: kyubi_matrix::account::filter::TimelineClaims::none(),
            })
            .expect("the actor takes commands");
        self.handle
            .command(Command::FetchTimelines)
            .expect("the actor takes commands");
        room
    }

    fn shows(&self, body: &str) -> bool {
        self.rows
            .iter()
            .any(|r| matches!(&r.content, RowContent::Message { body: b, .. } if b == body))
    }
}

/// T1a, kyubi's own account: the fixture account `kyubi-a` logs in through
/// kyubi's constructors, its actor opens the seeded `general` room from the
/// room list and sends through the send queue, and the scripted peer
/// `peer-a` reads the message.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn kyubi_actor_logs_in_sends_and_a_peer_reads_it() {
    let fixture = fixture();
    let mut kyubi = Kyubi::login(&fixture, "send").await;
    let room = kyubi.open("general").await;
    let body = format!("from kyubi's actor {}", fixture.run_id);
    let (done, sent) = oneshot::channel();
    kyubi
        .handle
        .command(Command::SendText {
            send_as: kyubi_matrix::account::send_as::SendAs::new(kyubi.handle.acct()),
            room,
            body: body.clone().into(),
            done,
        })
        .expect("the actor takes commands");
    sent.await
        .expect("the actor answers")
        .expect("the message is queued");
    kyubi.until("the local echo", |k| k.shows(&body)).await;

    let general = fixture.room("general").expect("the general room");
    let peer = fixture.user("peer-a").expect("peer-a");
    let peer = Peer::login(&fixture.homeserver, &peer.localpart, &peer.password, None)
        .await
        .expect("peer-a logs in");
    let (_, sender) = peer
        .wait_for_text(&general.room_id, &body, Duration::from_secs(30))
        .await
        .expect("peer-a reads kyubi's message");
    let kyubi_user = fixture.user("kyubi-a").expect("kyubi-a");
    assert_eq!(sender, kyubi_user.user_id, "sent by kyubi's account");
}

/// T1a, kyubi's own account: the actor answers a request for older rows of
/// an open timeline with how it went (`Command::Paginate`, which the
/// timeline panel's paging watch hears, verification.md §36), and a room
/// whose timeline is not open with a failure.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn the_actor_answers_a_request_for_older_rows() {
    use kyubi_matrix::account::actor::PageAnswer;
    let fixture = fixture();
    let mut kyubi = Kyubi::login(&fixture, "page").await;
    let room = kyubi.open("general").await;
    kyubi
        .until("the timeline to open", |k| !k.rows.is_empty())
        .await;
    let (done, answer) = actor::page_reply();
    kyubi
        .handle
        .command(Command::Paginate { room, done })
        .expect("the actor takes commands");
    let answer = tokio::time::timeout(Duration::from_secs(30), answer)
        .await
        .expect("answered in time")
        .expect("answered");
    assert!(
        matches!(answer, PageAnswer::Loaded { .. }),
        "the page loads: {answer:?}"
    );
    let (done, answer) = actor::page_reply();
    kyubi
        .handle
        .command(Command::Paginate {
            room: RoomKey(u64::MAX),
            done,
        })
        .expect("the actor takes commands");
    let answer = tokio::time::timeout(Duration::from_secs(30), answer)
        .await
        .expect("answered in time")
        .expect("answered");
    assert_eq!(answer, PageAnswer::Failed, "no open timeline");
}

/// T1a, kyubi's own account: a message the scripted peer `peer-b` sends to
/// `general` arrives in kyubi's timeline rows through sync.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_peer_message_reaches_kyubis_timeline_rows() {
    let fixture = fixture();
    let mut kyubi = Kyubi::login(&fixture, "read").await;
    kyubi.open("general").await;
    kyubi
        .until("the timeline to open", |k| !k.rows.is_empty())
        .await;
    let general = fixture.room("general").expect("the general room");
    let peer = fixture.user("peer-b").expect("peer-b");
    let peer = Peer::login(&fixture.homeserver, &peer.localpart, &peer.password, None)
        .await
        .expect("peer-b logs in");
    peer.sync_once().await.expect("peer-b syncs");
    let body = format!("from peer-b to kyubi {}", fixture.run_id);
    peer.send_text(&general.room_id, &body)
        .await
        .expect("peer-b sends");
    kyubi
        .until("peer-b's message in kyubi's rows", |k| k.shows(&body))
        .await;
    let row = kyubi
        .rows
        .iter()
        .find(|r| matches!(&r.content, RowContent::Message { body: b, .. } if *b == body))
        .expect("the row");
    assert!(!row.own, "the row is not kyubi's own");
    assert_eq!(row.send_state, SendState::Remote);
}
