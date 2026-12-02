// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T1a, the end-to-end encryption scenarios
//! ([testing-and-automation.md](../../../docs/testing-and-automation.md#e2ee-scenarios)):
//! kyubi's own accounts, logged in through `login_password` and
//! `build_client` and driven through their actors' `AccountHandle` only,
//! against the throwaway tuwunel that `just e2e` starts, with scripted
//! peers for the other side.
//!
//! Each test registers its own users (`<role>-<run-id><random>`), so the
//! seeded fixture accounts, which other tests log in to at the same time,
//! never race these tests' cross-signing bootstraps. Every test is
//! `#[ignore]`d like the rest of T1a and fails without `KYUBI_E2E_FIXTURE`.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use eyeball_im::Vector;
use kyubi_core::egress::Stage;
use kyubi_core::network::Environment;
use kyubi_e2e_peer::relay::Relay;
use kyubi_e2e_peer::{Fixture, Peer, PeerError};
use kyubi_matrix::account::actor::{
    self, AccountEvent, AccountHandle as _, ActorHandle, Command, SessionWriter,
};
use kyubi_matrix::account::crypto::{
    CryptoError, CryptoOutcome, DeviceStatus, FlowKey, FlowOutcome, IdentityOutcome,
    IdentityStatus, InviteKey, Invitee, OtherUser, RecoveryKey, VerificationStep,
};
use kyubi_matrix::account::rows::{RoomEntry, RoomKey, RowContent, SendState, TimelineRow};
use kyubi_matrix::account::{AccountDirs, BackupDownload, ClientSpec, login_password, url_parts};
use kyubi_matrix::storage::{AcctId, FileStore, NetworkPolicy, SecretStore, StoreKey};
use matrix_sdk::encryption::verification::{SasVerification, Verification};
use matrix_sdk::ruma::events::room::member::MembershipState;
use matrix_sdk::ruma::{OwnedRoomId, OwnedUserId};
use secrecy::SecretString;
use tokio::sync::{mpsc, oneshot};

/// How long one scenario step may take.
const STEP: Duration = Duration::from_secs(60);

/// How long a step of an in-room verification may take. Against tuwunel
/// v2.1.0 the peer's event sometimes reaches kyubi one sliding-sync long
/// poll (30 seconds) late, and the emoji wait spans two of the peer's
/// events (Q125).
const IN_ROOM_STEP: Duration = Duration::from_secs(150);

fn fixture() -> Fixture {
    let path = std::env::var_os("KYUBI_E2E_FIXTURE")
        .map(PathBuf::from)
        .expect("KYUBI_E2E_FIXTURE should name the fixture file `just e2e` wrote");
    Fixture::load(&path).expect("the fixture file should load")
}

/// Eight random hex digits, so a test run against a live stack can repeat.
fn random_tag() -> String {
    use std::fmt::Write as _;
    let mut raw = [0u8; 4];
    getrandom::fill(&mut raw).expect("randomness");
    raw.iter().fold(String::new(), |mut s, b| {
        let _infallible = write!(s, "{b:02x}");
        s
    })
}

/// A synthetic user registered for one test, logged out again so it holds
/// no device.
struct User {
    localpart: String,
    password: String,
    user_id: OwnedUserId,
}

async fn new_user(fixture: &Fixture, role: &str) -> User {
    let suffix = random_tag();
    let localpart = format!("{role}-{}{suffix}", fixture.run_id);
    let password = format!("synthetic-{suffix}");
    let peer = Peer::register(
        &fixture.homeserver,
        &localpart,
        &password,
        &fixture.registration_token,
        None,
    )
    .await
    .expect("registration through the token stage should succeed");
    let user_id = peer.user_id().expect("a registered peer has a user ID");
    peer.logout()
        .await
        .expect("the registering session logs out");
    User {
        localpart,
        password,
        user_id,
    }
}

/// A temporary data root, removed on drop.
struct TempRoot(PathBuf);

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.0);
    }
}

/// One kyubi account: logged in through kyubi's constructors, driven
/// through its actor's `AccountHandle`, with the actor's events applied as
/// the UI would.
struct Account {
    _root: TempRoot,
    handle: ActorHandle,
    events: mpsc::UnboundedReceiver<AccountEvent>,
    rooms: Vector<RoomEntry>,
    rows: HashMap<RoomKey, Vector<TimelineRow>>,
    steps: Vec<(FlowKey, VerificationStep)>,
    device: Option<DeviceStatus>,
    failed_invites: Vec<InviteKey>,
}

impl Account {
    /// Logs `user` in to `homeserver` (the fixture's, or a relay in front of
    /// it), with that URL as the harness allowlist, and starts the actor.
    async fn login(homeserver: &str, user: &User, name: &str, backup: BackupDownload) -> Self {
        let tag = random_tag();
        let root = TempRoot(std::env::temp_dir().join(format!("kyubi-e2ee-{name}-{tag}")));
        let acct = AcctId::new_random();
        let store: Arc<dyn SecretStore> =
            Arc::new(FileStore::new(&root.0.join("secrets")).expect("fixture store"));
        let key = Arc::new(StoreKey::create(store.as_ref(), acct).expect("store key"));
        let dirs = AccountDirs::new(&root.0.join("data"), &root.0.join("cache"), acct);
        let harness = vec![url_parts(homeserver, "harness").expect("harness URL")];
        let spec = ClientSpec {
            homeserver,
            network: &NetworkPolicy::Direct,
            stage: Stage::Account,
            env: Environment::Plain,
            harness: &harness,
            dirs: &dirs,
            store_key: &key,
            socks: None,
            tor: None,
            ipv4_only: false,
            backup_download: backup,
        };
        let (client, _session) = login_password(&spec, &user.localpart, &user.password)
            .await
            .expect("kyubi logs in to the harness through its own constructors");
        let writer = SessionWriter {
            store,
            data: dirs.data.clone(),
            acct,
            key,
        };
        let (handle, events) = actor::start(acct, client, writer)
            .await
            .expect("the actor starts");
        Self {
            _root: root,
            handle,
            events,
            rooms: Vector::new(),
            rows: HashMap::new(),
            steps: Vec::new(),
            device: None,
            failed_invites: Vec::new(),
        }
    }

    fn apply(&mut self, event: AccountEvent) {
        match event {
            AccountEvent::Rooms(diffs) => {
                for diff in diffs {
                    diff.apply(&mut self.rooms);
                }
            }
            AccountEvent::Timeline { room, diffs } => {
                let rows = self.rows.entry(room).or_default();
                for diff in diffs {
                    diff.apply(rows);
                }
            }
            AccountEvent::Verification { flow, step } => self.steps.push((flow, step)),
            AccountEvent::Device(status) => self.device = Some(status),
            AccountEvent::InviteFailed { invite, .. } => self.failed_invites.push(invite),
            AccountEvent::State(_)
            | AccountEvent::Spaces(_)
            | AccountEvent::TabRooms { .. }
            | AccountEvent::Recovery(_)
            | AccountEvent::Backup(_) => {}
        }
    }

    /// Applies events until `done` holds or a step's time passes.
    async fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        self.until_within(what, STEP, done).await;
    }

    /// Applies events until `done` holds or `within` passes.
    #[expect(
        clippy::panic,
        reason = "a test helper that fails the test with what it waited for"
    )]
    async fn until_within(&mut self, what: &str, within: Duration, done: impl Fn(&Self) -> bool) {
        let deadline = tokio::time::Instant::now() + within;
        while !done(self) {
            let event = tokio::time::timeout_at(deadline, self.events.recv())
                .await
                .unwrap_or_else(|_| panic!("timed out waiting for {what}"))
                .expect("the actor is running");
            self.apply(event);
        }
    }

    /// Sends a command made with a reply channel and waits for the answer,
    /// applying events meanwhile.
    async fn ask<T>(&mut self, make: impl FnOnce(oneshot::Sender<T>) -> Command) -> T {
        let (done, answer) = oneshot::channel();
        self.handle
            .command(make(done))
            .expect("the actor takes commands");
        let mut answer = std::pin::pin!(answer);
        let deadline = tokio::time::Instant::now() + STEP;
        loop {
            tokio::select! {
                reply = &mut answer => return reply.expect("the actor answers"),
                event = self.events.recv() => self.apply(event.expect("the actor is running")),
                () = tokio::time::sleep_until(deadline) => {
                    #[expect(clippy::panic, reason = "a test helper that fails the test")]
                    { panic!("the actor did not answer in time") }
                }
            }
        }
    }

    async fn room(&mut self, name: &str) -> RoomKey {
        self.until("the room in the room list", |a| {
            a.rooms.iter().any(|e| e.name == name)
        })
        .await;
        self.rooms
            .iter()
            .find(|e| e.name == name)
            .map(|e| e.room)
            .expect("the room is listed")
    }

    async fn join(&mut self, room: RoomKey) {
        let joined: CryptoOutcome = self.ask(|done| Command::Join { room, done }).await;
        joined.expect("the account joins the room it was invited to");
    }

    fn open(&self, room: RoomKey) {
        self.handle
            .command(Command::OpenTimeline { room })
            .expect("the actor takes commands");
    }

    async fn send(&mut self, room: RoomKey, body: &str) {
        let (done, sent) = oneshot::channel();
        self.handle
            .command(Command::SendText {
                room,
                body: body.to_owned(),
                done,
            })
            .expect("the actor takes commands");
        sent.await
            .expect("the actor answers")
            .expect("the message is queued");
        self.until("the message to be sent", |a| {
            a.rows.get(&room).is_some_and(|rows| {
                rows.iter().any(|r| {
                    r.send_state == SendState::Sent
                        && matches!(&r.content, RowContent::Message { body: b } if b == body)
                })
            })
        })
        .await;
    }

    fn shows(&self, body: &str) -> bool {
        self.rows
            .values()
            .flatten()
            .any(|r| matches!(&r.content, RowContent::Message { body: b } if b == body))
    }

    /// The latest step of the flow that matches `pick`, waiting for it.
    async fn step(&mut self, what: &str, pick: impl Fn(&VerificationStep) -> bool) -> FlowKey {
        self.until(what, |a| a.steps.iter().any(|(_, s)| pick(s)))
            .await;
        self.steps
            .iter()
            .rev()
            .find(|(_, s)| pick(s))
            .map(|(f, _)| *f)
            .expect("the step was seen")
    }

    async fn flow_command(&mut self, make: impl FnOnce(oneshot::Sender<CryptoOutcome>) -> Command) {
        let outcome: CryptoOutcome = self.ask(make).await;
        outcome.expect("the verification command succeeds");
    }
}

/// The address of the fixture's loopback homeserver.
fn upstream(fixture: &Fixture) -> SocketAddr {
    let port = fixture
        .homeserver
        .rsplit(':')
        .next()
        .and_then(|p| p.trim_end_matches('/').parse::<u16>().ok())
        .expect("the harness URL ends in a port");
    SocketAddr::from(([127, 0, 0, 1], port))
}

/// Syncs a peer until `done` holds or a step's time passes.
async fn peer_until(peer: &Peer, what: &str, done: impl AsyncFn() -> bool) {
    peer_until_within(peer, what, STEP, done).await;
}

/// Syncs a peer until `done` holds or `within` passes.
async fn peer_until_within(
    peer: &Peer,
    what: &str,
    within: Duration,
    done: impl AsyncFn() -> bool,
) {
    let deadline = tokio::time::Instant::now() + within;
    loop {
        peer.sync_once().await.expect("the peer syncs");
        if done().await {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );
    }
}

/// A peer creates an encrypted room with `shared` history and invites the
/// kyubi account, which joins, opens it and sends `bodies`.
async fn room_with_history(
    fixture: &Fixture,
    kyubi: &mut Account,
    kyubi_user: &User,
    name: &str,
    bodies: &[&str],
) -> (Peer, OwnedRoomId, RoomKey) {
    let creator = new_user(fixture, "creator").await;
    let peer = Peer::login(
        &fixture.homeserver,
        &creator.localpart,
        &creator.password,
        None,
    )
    .await
    .expect("the creator logs in");
    let room_id = peer
        .create_encrypted_room(name, std::slice::from_ref(&kyubi_user.user_id))
        .await
        .expect("the creator makes an encrypted room");
    let room = kyubi.room(name).await;
    kyubi.join(room).await;
    kyubi.open(room);
    for body in bodies {
        kyubi.send(room, body).await;
    }
    (peer, room_id, room)
}

/// Puts two kyubi accounts in a fresh encrypted room that `creator` makes,
/// and has the second send there. Sending makes its client fetch the
/// first's device keys and identity, which it needs before it accepts an
/// MSC4268 bundle from the first under `CrossSignedOrLegacy`: the SDK
/// refuses a to-device bundle from a device it cannot check
/// (`UnverifiedSenderDevice`), and the inviter sends the bundle before the
/// invite, so the invitee cannot have fetched the keys because of it.
async fn acquaint(creator: &Peer, first: &mut Account, a: &User, second: &mut Account, b: &User) {
    let name = format!("acquaint-{}", random_tag());
    creator
        .create_encrypted_room(&name, &[a.user_id.clone(), b.user_id.clone()])
        .await
        .expect("the creator makes the shared room");
    let at_first = first.room(&name).await;
    first.join(at_first).await;
    let at_second = second.room(&name).await;
    second.join(at_second).await;
    second.open(at_second);
    second.send(at_second, "hello").await;
}

/// Whether `user`'s membership in the room, as `peer` last synced it, is
/// `membership`.
async fn membership_is(
    peer: &Peer,
    room: &OwnedRoomId,
    user: &OwnedUserId,
    membership: &MembershipState,
) -> bool {
    let Some(room) = peer.client().get_room(room) else {
        return false;
    };
    let _synced = room.sync_members().await;
    matches!(room.get_member_no_sync(user).await, Ok(Some(m)) if m.membership() == membership)
}

/// Verification: a peer device of the kyubi account's own user asks to
/// verify kyubi's device; kyubi accepts, accepts the emoji verification the
/// peer starts, sees the same seven emoji and confirms; both sides end
/// trusting each other's device.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn sas_verification_between_a_peer_device_and_kyubi_ends_trusted() {
    let fixture = fixture();
    let user = new_user(&fixture, "verify").await;
    let mut kyubi =
        Account::login(&fixture.homeserver, &user, "verify", BackupDownload::Once).await;
    kyubi
        .until("kyubi's device to be cross-signed", |a| {
            a.device == Some(DeviceStatus::Verified)
        })
        .await;

    let peer = Peer::login(&fixture.homeserver, &user.localpart, &user.password, None)
        .await
        .expect("the peer device logs in");
    let own = peer.client().device_id().expect("a device").to_owned();
    let kyubi_device = std::sync::Mutex::new(None);
    peer_until(
        &peer,
        "kyubi's device in the peer's device list",
        async || {
            let devices = peer
                .client()
                .encryption()
                .get_user_devices(&user.user_id)
                .await
                .expect("the device list");
            let found = devices.devices().find(|d| d.device_id() != own);
            let seen = found.is_some();
            *kyubi_device.lock().unwrap() = found;
            seen
        },
    )
    .await;
    let device = kyubi_device.into_inner().unwrap().expect("kyubi's device");
    let request = device
        .request_verification()
        .await
        .expect("the peer asks to verify kyubi's device");

    let flow = kyubi
        .step("the incoming request", |s| {
            matches!(s, VerificationStep::Requested { own_user: true })
        })
        .await;
    kyubi
        .flow_command(|done| Command::AcceptVerification { flow, done })
        .await;
    peer_until(&peer, "the request to be ready", async || {
        request.is_ready()
    })
    .await;
    let sas: SasVerification = request
        .start_sas()
        .await
        .expect("the peer starts SAS")
        .expect("SAS is offered");
    kyubi
        .step("the peer's SAS start", |s| {
            matches!(s, VerificationStep::SasStarted)
        })
        .await;
    kyubi
        .flow_command(|done| Command::AcceptSas { flow, done })
        .await;
    peer_until(&peer, "the peer's emoji", async || sas.emoji().is_some()).await;
    kyubi
        .step("kyubi's emoji", |s| matches!(s, VerificationStep::Emoji(_)))
        .await;
    let kyubi_emoji: Vec<String> = kyubi
        .steps
        .iter()
        .find_map(|(f, s)| match s {
            VerificationStep::Emoji(e) if *f == flow => {
                Some(e.iter().map(|e| e.symbol.clone()).collect())
            }
            _ => None,
        })
        .expect("kyubi's emoji");
    let peer_emoji: Vec<String> = sas
        .emoji()
        .expect("the peer's emoji")
        .iter()
        .map(|e| e.symbol.to_owned())
        .collect();
    assert_eq!(kyubi_emoji.len(), 7, "seven emoji");
    assert_eq!(kyubi_emoji, peer_emoji, "both sides show the same emoji");

    kyubi
        .flow_command(|done| Command::ConfirmSas { flow, done })
        .await;
    sas.confirm().await.expect("the peer confirms");
    peer_until(&peer, "the peer's SAS to finish", async || sas.is_done()).await;
    kyubi
        .step("kyubi's SAS to finish", |s| {
            matches!(s, VerificationStep::SasDone { .. })
        })
        .await;
    assert!(
        kyubi.steps.iter().any(|(f, s)| *f == flow
            && matches!(
                s,
                VerificationStep::SasDone {
                    other_device_verified: true
                }
            )),
        "kyubi trusts the peer's device"
    );
    let seen_by_peer = peer
        .client()
        .encryption()
        .get_device(&user.user_id, device.device_id())
        .await
        .expect("the device")
        .expect("kyubi's device");
    assert!(seen_by_peer.is_verified(), "the peer trusts kyubi's device");
    // Kyubi's device holds the identity's self-signing key, so its trust is
    // a signature on the peer's device that the server now serves.
    peer_until(
        &peer,
        "kyubi's signature on the peer's device",
        async || {
            peer.client()
                .encryption()
                .get_own_device()
                .await
                .ok()
                .flatten()
                .is_some_and(|d| d.is_cross_signed_by_owner())
        },
    )
    .await;
}

/// Verification between two users: a kyubi account asks a peer user to
/// verify, which sends the request in the direct room the two share (the
/// spec has two users verify in a room); the peer accepts, kyubi starts
/// SAS, the peer accepts it, both see the same seven emoji and confirm.
/// Each ends trusting the other's device and, through a signature of its
/// user-signing key, the other's identity.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn sas_verification_between_two_users_verifies_both_identities() {
    let fixture = fixture();
    let kyubi_user = new_user(&fixture, "verify-a").await;
    let peer_user = new_user(&fixture, "peer-a").await;
    // The peer needs a cross-signing identity of its own before kyubi
    // fetches it: the SDK takes the identities a SAS verifies when the SAS
    // starts.
    let peer = Peer::login(
        &fixture.homeserver,
        &peer_user.localpart,
        &peer_user.password,
        None,
    )
    .await
    .expect("the peer logs in");
    peer.bootstrap_cross_signing(&peer_user.password)
        .await
        .expect("the peer sets up cross-signing");
    let mut kyubi = Account::login(
        &fixture.homeserver,
        &kyubi_user,
        "verify-a",
        BackupDownload::Once,
    )
    .await;
    kyubi
        .until("kyubi's device to be cross-signed", |a| {
            a.device == Some(DeviceStatus::Verified)
        })
        .await;
    // The SDK drops an in-room request from a device it does not know, so
    // the peer fetches kyubi's identity and devices first.
    peer_until(&peer, "kyubi's identity at the peer", async || {
        peer.client()
            .encryption()
            .request_user_identity(&kyubi_user.user_id)
            .await
            .ok()
            .flatten()
            .is_some()
    })
    .await;
    // A direct room the two already share, which kyubi joined: a request
    // sent while the other user is only invited to a new direct room never
    // reached a matrix-sdk peer against tuwunel (Q124).
    let name = format!("direct-{}", random_tag());
    let direct = peer
        .create_direct_room(&name, &kyubi_user.user_id)
        .await
        .expect("the peer opens a direct room with kyubi");
    let at_kyubi = kyubi.room(&name).await;
    kyubi.join(at_kyubi).await;
    // The SDK finds the direct room through kyubi's `m.direct`, which the
    // join uploads and only a later sync brings back: `Account::mark_as_dm`
    // does not update the local copy.
    kyubi
        .until("kyubi to list the room as direct", |a| {
            a.rooms.iter().any(|e| e.room == at_kyubi && e.direct)
        })
        .await;
    let mut requests = peer.verification_requests();

    let requested: FlowOutcome = kyubi
        .ask(|done| Command::RequestVerification {
            user: OtherUser(peer_user.user_id.clone()),
            done,
        })
        .await;
    let flow = requested.expect("kyubi asks the peer to verify");
    let deadline = tokio::time::Instant::now() + STEP;
    let request = loop {
        peer.sync_once().await.expect("the peer syncs");
        if let Ok(request) = requests.try_recv() {
            break request;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for kyubi's request at the peer"
        );
    };
    assert!(!request.is_self_verification(), "a request between users");
    assert_eq!(
        request.room_id(),
        Some(direct.as_ref()),
        "the request is in the direct room the two share"
    );
    request.accept().await.expect("the peer accepts");
    kyubi
        .until("the request to be ready", |a| {
            a.steps
                .iter()
                .any(|(f, s)| *f == flow && matches!(s, VerificationStep::Ready))
        })
        .await;
    kyubi
        .flow_command(|done| Command::StartSas { flow, done })
        .await;
    let peer_sas = std::sync::Mutex::new(None);
    peer_until(&peer, "kyubi's SAS start at the peer", async || {
        let sas = peer
            .client()
            .encryption()
            .get_verification(&kyubi_user.user_id, request.flow_id())
            .await
            .and_then(Verification::sas);
        let seen = sas.is_some();
        *peer_sas.lock().unwrap() = sas;
        seen
    })
    .await;
    let sas = peer_sas.into_inner().unwrap().expect("the peer's SAS");
    sas.accept().await.expect("the peer accepts SAS");
    // The peer moves on only while it syncs, so it waits first; kyubi's
    // events reach it at once, and kyubi's wait covers the peer's.
    peer_until_within(&peer, "the peer's emoji", IN_ROOM_STEP, async || {
        sas.emoji().is_some()
    })
    .await;
    kyubi
        .until_within("kyubi's emoji", IN_ROOM_STEP, |a| {
            a.steps
                .iter()
                .any(|(f, s)| *f == flow && matches!(s, VerificationStep::Emoji(_)))
        })
        .await;
    let kyubi_emoji: Vec<String> = kyubi
        .steps
        .iter()
        .find_map(|(f, s)| match s {
            VerificationStep::Emoji(e) if *f == flow => {
                Some(e.iter().map(|e| e.symbol.clone()).collect())
            }
            _ => None,
        })
        .expect("kyubi's emoji");
    let peer_emoji: Vec<String> = sas
        .emoji()
        .expect("the peer's emoji")
        .iter()
        .map(|e| e.symbol.to_owned())
        .collect();
    assert_eq!(kyubi_emoji.len(), 7, "seven emoji");
    assert_eq!(kyubi_emoji, peer_emoji, "both sides show the same emoji");

    kyubi
        .flow_command(|done| Command::ConfirmSas { flow, done })
        .await;
    sas.confirm().await.expect("the peer confirms");
    peer_until_within(
        &peer,
        "the peer's SAS to finish",
        IN_ROOM_STEP,
        async || sas.is_done(),
    )
    .await;
    kyubi
        .until_within("kyubi's SAS to finish", IN_ROOM_STEP, |a| {
            a.steps
                .iter()
                .any(|(f, s)| *f == flow && matches!(s, VerificationStep::SasDone { .. }))
        })
        .await;
    assert!(
        kyubi.steps.iter().any(|(f, s)| *f == flow
            && matches!(
                s,
                VerificationStep::SasDone {
                    other_device_verified: true
                }
            )),
        "kyubi trusts the peer's device"
    );

    // Each side's trust in the other's identity is its own user-signing
    // signature over the other's master key, which its store holds once its
    // homeserver serves the signature back.
    let deadline = tokio::time::Instant::now() + STEP;
    loop {
        let status: IdentityOutcome = kyubi
            .ask(|done| Command::IdentityStatus {
                user: OtherUser(peer_user.user_id.clone()),
                done,
            })
            .await;
        if status.expect("kyubi reads the peer's identity") == IdentityStatus::Verified {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for kyubi to trust the peer's identity"
        );
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    peer_until(&peer, "the peer to trust kyubi's identity", async || {
        peer.client()
            .encryption()
            .get_user_identity(&kyubi_user.user_id)
            .await
            .ok()
            .flatten()
            .is_some_and(|identity| identity.is_verified())
    })
    .await;
    let kyubi_device = peer
        .client()
        .encryption()
        .get_device(&kyubi_user.user_id, sas.other_device().device_id())
        .await
        .expect("the device")
        .expect("kyubi's device");
    assert!(kyubi_device.is_verified(), "the peer trusts kyubi's device");
}

/// Key backup and recovery: a kyubi account sends in an encrypted room and
/// sets up recovery; a second kyubi device of the same user restores with
/// the recovery key, and the old messages decrypt there.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_second_device_recovers_and_reads_old_messages_from_the_backup() {
    let fixture = fixture();
    let user = new_user(&fixture, "backup").await;
    let mut first =
        Account::login(&fixture.homeserver, &user, "backup-1", BackupDownload::Once).await;
    let bodies = [
        format!("backed up one {}", fixture.run_id),
        format!("backed up two {}", fixture.run_id),
    ];
    let refs: Vec<&str> = bodies.iter().map(String::as_str).collect();
    let (_creator, _room_id, _room) =
        room_with_history(&fixture, &mut first, &user, "backup-room", &refs).await;
    let key: Result<RecoveryKey, CryptoError> =
        first.ask(|done| Command::EnableRecovery { done }).await;
    let key = key.expect("recovery is set up, every key backed up");
    assert!(!key.expose().is_empty(), "a recovery key is given out");

    let mut second =
        Account::login(&fixture.homeserver, &user, "backup-2", BackupDownload::Once).await;
    let recovered: CryptoOutcome = second
        .ask(|done| Command::Recover {
            key: SecretString::from(key.expose().to_owned()),
            done,
        })
        .await;
    recovered.expect("the second device recovers with the key");
    second
        .until("the second device to be cross-signed", |a| {
            a.device == Some(DeviceStatus::Verified)
        })
        .await;
    let room = second.room("backup-room").await;
    second.open(room);
    second
        .until("the old messages to decrypt on the new device", |a| {
            bodies.iter().all(|b| a.shows(b))
        })
        .await;
}

/// MSC4268: a kyubi account invites another kyubi account into an encrypted
/// room with history shared on invite; the invitee joins through its own
/// actor and decrypts the messages sent before it was invited.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn msc4268_invite_shares_history_with_the_invitee() {
    let fixture = fixture();
    let a = new_user(&fixture, "share-a").await;
    let b = new_user(&fixture, "share-b").await;
    let mut inviter =
        Account::login(&fixture.homeserver, &a, "share-a", BackupDownload::Once).await;
    let mut invitee =
        Account::login(&fixture.homeserver, &b, "share-b", BackupDownload::Once).await;
    let bodies = [
        format!("history one {}", fixture.run_id),
        format!("history two {}", fixture.run_id),
    ];
    let refs: Vec<&str> = bodies.iter().map(String::as_str).collect();
    let (creator, _room_id, room) =
        room_with_history(&fixture, &mut inviter, &a, "history-room", &refs).await;
    acquaint(&creator, &mut inviter, &a, &mut invitee, &b).await;
    let invited: CryptoOutcome = inviter
        .ask(|done| Command::Invite {
            room,
            user: Invitee(b.user_id.clone()),
            done,
        })
        .await;
    invited.expect("the invite with history shared is sent");

    let at_invitee = invitee.room("history-room").await;
    invitee.join(at_invitee).await;
    invitee.open(at_invitee);
    invitee
        .until("the history to decrypt for the invitee", |k| {
            bodies.iter().all(|b| k.shows(b))
        })
        .await;
}

/// MSC4268's failure path (Q70): the history share fails (the relay in
/// front of the inviter refuses its bundle upload), so the invite is not
/// sent and the failure is kept for the user's choice. A retry while it
/// still fails fails again; a retry once uploads work invites with history,
/// and the invitee reads it. A second failed invite sent without history
/// reaches its invitee, who gets no keys.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn msc4268_failed_share_offers_retry_and_invite_without_history() {
    let fixture = fixture();
    let relay = Relay::start(upstream(&fixture))
        .await
        .expect("the relay starts");
    let a = new_user(&fixture, "fail-a").await;
    let b = new_user(&fixture, "fail-b").await;
    let c = new_user(&fixture, "fail-c").await;
    let mut inviter = Account::login(relay.url(), &a, "fail-a", BackupDownload::Once).await;
    let mut invitee = Account::login(&fixture.homeserver, &b, "fail-b", BackupDownload::Once).await;
    let body = format!("before the failed invite {}", fixture.run_id);
    let (creator, room_id, room) =
        room_with_history(&fixture, &mut inviter, &a, "failure-room", &[&body]).await;
    acquaint(&creator, &mut inviter, &a, &mut invitee, &b).await;

    // The share fails: nothing is sent, and the failure waits for a choice.
    relay.refuse_uploads(true);
    let failed: CryptoOutcome = inviter
        .ask(|done| Command::Invite {
            room,
            user: Invitee(b.user_id.clone()),
            done,
        })
        .await;
    let Err(CryptoError::InviteFailed(invite)) = failed else {
        unreachable!("the invite fails when its history share does");
    };
    assert!(relay.refused() >= 1, "the bundle upload was refused");
    inviter
        .until("the failed invite to be reported", |k| {
            k.failed_invites.contains(&invite)
        })
        .await;
    creator.sync_once().await.expect("the creator syncs");
    assert!(
        !membership_is(&creator, &room_id, &b.user_id, &MembershipState::Invite).await,
        "no invite was sent after the failed share"
    );

    // Retry while uploads still fail: the same failure, kept under its key.
    let again: CryptoOutcome = inviter
        .ask(|done| Command::RetryInvite { invite, done })
        .await;
    assert!(
        matches!(again, Err(CryptoError::InviteFailed(k)) if k == invite),
        "a retry that fails again keeps the same invite"
    );

    // Retry once uploads work: history is shared, and the invitee reads it.
    relay.refuse_uploads(false);
    let retried: CryptoOutcome = inviter
        .ask(|done| Command::RetryInvite { invite, done })
        .await;
    retried.expect("the retry shares history and invites");
    let at_invitee = invitee.room("failure-room").await;
    invitee.join(at_invitee).await;
    invitee.open(at_invitee);
    invitee
        .until("the retried invite's history to decrypt", |k| {
            k.shows(&body)
        })
        .await;
    let done_again: CryptoOutcome = inviter
        .ask(|done| Command::RetryInvite { invite, done })
        .await;
    assert!(
        matches!(done_again, Err(CryptoError::UnknownInvite)),
        "a sent invite is forgotten"
    );

    // A second failure, sent without history: the invite reaches the peer
    // with no bundle upload, and the peer gets no keys for the history.
    relay.refuse_uploads(true);
    let refused_before = relay.refused();
    let failed: CryptoOutcome = inviter
        .ask(|done| Command::Invite {
            room,
            user: Invitee(c.user_id.clone()),
            done,
        })
        .await;
    let Err(CryptoError::InviteFailed(second)) = failed else {
        unreachable!("the second invite fails when its history share does");
    };
    let refused_by_share = relay.refused();
    assert!(
        refused_by_share > refused_before,
        "its bundle upload was refused"
    );
    let plain: CryptoOutcome = inviter
        .ask(|done| Command::InviteWithoutHistory {
            invite: second,
            done,
        })
        .await;
    plain.expect("the invite without history is sent while uploads still fail");
    assert_eq!(
        relay.refused(),
        refused_by_share,
        "the invite without history uploads nothing"
    );
    let peer = Peer::login(&fixture.homeserver, &c.localpart, &c.password, None)
        .await
        .expect("the third user logs in");
    peer_until(&peer, "the invite without history", async || {
        peer.client()
            .get_room(&room_id)
            .is_some_and(|r| r.state() == matrix_sdk::RoomState::Invited)
    })
    .await;
    peer.join(&room_id).await.expect("the third user joins");
    let read = peer
        .wait_for_text(&room_id, &body, Duration::from_secs(10))
        .await;
    assert!(
        matches!(read, Err(PeerError::Timeout(_))),
        "an invitee without history cannot decrypt the old message"
    );
}
