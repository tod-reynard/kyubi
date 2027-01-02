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
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eyeball_im::Vector;
use kyubi_core::device_name::NameDialog;
use kyubi_core::egress::Stage;
use kyubi_core::history_ahead::AfterJoin;
use kyubi_core::history_share::ShareYes;
use kyubi_core::identity_reset::ResetStep;
use kyubi_core::key_pool::EnabledRead;
use kyubi_core::moderation::Act;
use kyubi_core::network::Environment;
use kyubi_e2e_peer::relay::{Fault, Relay};
use kyubi_e2e_peer::{Fixture, Peer, PeerError};
use kyubi_matrix::account::actor::{
    self, AccountEvent, AccountHandle as _, ActorHandle, Command, SendError, SendOutcome,
    SessionWriter, ShownIn,
};
use kyubi_matrix::account::crypto::{
    CryptoError, CryptoOutcome, DeviceStatus, FlowKey, FlowOutcome, IdentityOutcome,
    IdentityStatus, InviteKey, Invitee, OtherUser, RecoveryKey, VerificationStep,
};
use kyubi_matrix::account::edits::{Change, ChangeMessage, Place};
use kyubi_matrix::account::history_share::ahead::{
    AheadChoice, AheadPlan, AheadRun, AheadStep, LackingKeys,
};
use kyubi_matrix::account::history_share::offers::{OfferedHistory, TakeOutcome, Taken};
use kyubi_matrix::account::history_share::{HistoryCommand, ShareEnd, ShareOutcome};
use kyubi_matrix::account::identities::{IdentityChange, IdentityNotice};
use kyubi_matrix::account::identity_reset::{
    Cause, Outcome, ResetMove, ResetReport, ResetStage, Said,
};
use kyubi_matrix::account::key_export::{KeyFileCommand, LoadedKeys, SavedKeys};
use kyubi_matrix::account::links::{LinkCommand, LinkOutcome};
use kyubi_matrix::account::members::{MembersCommand, Membership};
use kyubi_matrix::account::moderation::{self, Answer, Batch, ModerationCommand};
use kyubi_matrix::account::own_users::{EveryAccount, OwnUsers};
use kyubi_matrix::account::pins::{PinCommand, PinError, PinOutcome};
use kyubi_matrix::account::read_only::HeldBack;
use kyubi_matrix::account::removal::KeyLossFacts;
use kyubi_matrix::account::reporting::{ReportCommand, ReportError, ReportOutcome, Subject};
use kyubi_matrix::account::room_settings::{RoomRequest, RoomSettingsLookups, RoomsOwn};
use kyubi_matrix::account::rows::{
    RoomEntry, RoomKey, RowContent, RowKey, RowPool, SendFailure, SendState, TimelineRow,
};
use kyubi_matrix::account::send_as::{SendAs, Target};
use kyubi_matrix::account::steer::stopper;
use kyubi_matrix::account::threads::{ThreadCommand, ThreadEvent, ThreadKey};
use kyubi_matrix::account::trust::TrustStore;
use kyubi_matrix::account::{
    AccountDirs, BackupDownload, ClientSpec, ReceiveFrom, login_password, restore, url_parts,
};
use kyubi_matrix::key_pool::{KeyLookup, KeyPool};
use kyubi_matrix::reason::Reason;
use kyubi_matrix::storage::{AcctId, FileStore, NetworkPolicy, SecretStore, StoreKey};
use kyubi_settings::Registry;
use matrix_sdk::encryption::identities::Device;
use matrix_sdk::encryption::verification::{SasVerification, Verification, VerificationRequest};
use matrix_sdk::ruma::events::room::member::MembershipState;
use matrix_sdk::ruma::{OwnedRoomId, OwnedUserId};
use secrecy::SecretString;
use serde_json::json;
use tokio::sync::{mpsc, oneshot};

use crate::real::settings_route;

/// How long one scenario step may take.
const STEP: Duration = Duration::from_secs(60);

/// How long a step of an in-room verification may take. No step waits for
/// one of kyubi's long polls (Q125, D394); the emoji's spans two of the
/// peer's events.
const IN_ROOM_STEP: Duration = STEP;

/// How long kyubi may take to see what the encryption sync brings: a
/// peer's to-device verification request, or a device-list change. On CI
/// run 47000394719 (2026-12-03) the own-device request took longer than
/// [`STEP`] to arrive and the rerun passed: to-device events come with
/// sliding sync's long poll.
const TO_DEVICE_STEP: Duration = Duration::from_secs(150);

/// How long to wait before a device asks a second time to verify another.
/// matrix-sdk drops a request whose sending device it has not stored yet
/// (Q247). A device that has just logged in may ask before kyubi's key query
/// for it has returned, or kyubi may not know of it at all because it was
/// starting (B457; see [`announce_devices`]). Longer than one long poll
/// (Q125).
const ASK_AGAIN: Duration = Duration::from_secs(40);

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
pub(crate) struct User {
    pub(crate) localpart: String,
    pub(crate) password: String,
    pub(crate) user_id: OwnedUserId,
}

pub(crate) async fn new_user(fixture: &Fixture, role: &str) -> User {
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
    acct: AcctId,
    handle: ActorHandle,
    events: mpsc::UnboundedReceiver<AccountEvent>,
    rooms: Vector<RoomEntry>,
    rows: HashMap<RoomKey, Vector<TimelineRow>>,
    steps: Vec<(FlowKey, VerificationStep)>,
    device: Option<DeviceStatus>,
    failed_invites: Vec<InviteKey>,
    /// Where the identity reset stands, as last reported.
    reset: Option<ResetReport>,
    /// The recovery key a reset gave out.
    new_key: Option<RecoveryKey>,
    /// The rows of each open thread timeline.
    threads: HashMap<ThreadKey, Vector<TimelineRow>>,
    /// What others offer to share of each room (D1101).
    offers: HashMap<RoomKey, Vec<OfferedHistory>>,
    /// What went along with invitations to spaces (D1104).
    ahead: Vec<AheadRun>,
    /// Who lacks keys of each room (D1105).
    lacking: HashMap<RoomKey, Vec<LackingKeys>>,
    /// What the open rooms say of changed identities.
    notices: HashMap<RoomKey, IdentityNotice>,
    /// Kyubi's own record of who is trusted, where the account has one.
    trust: Option<Arc<TrustStore>>,
}

impl Account {
    /// Logs `user` in to `homeserver` (the fixture's, or a relay in front of
    /// it), with that URL as the harness allowlist, and starts the actor.
    async fn login(homeserver: &str, user: &User, name: &str, backup: BackupDownload) -> Self {
        Self::login_with(
            homeserver,
            user,
            name,
            How {
                backup,
                kept: Some(Kept::default()),
                ..How::default()
            },
        )
        .await
    }

    /// Logs in as [`Account::login`] does, with the client and actor built
    /// as `how` says.
    async fn login_with(homeserver: &str, user: &User, name: &str, how: How) -> Self {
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
            require_tor: false,
            detect_environment: true,
            key_exchange: kyubi_matrix::account::KeyExchange::default(),
            backup_download: how.backup,
            receive_from: how.receive_from,
            send_to: kyubi_matrix::account::SendTo::CrossSignedDevices,
            threading: kyubi_matrix::account::Threading::Off,
            versions: kyubi_matrix::account::Versions::Discover,
        };
        let (client, session) = login_password(&spec, &user.localpart, &user.password, &|_host| {})
            .await
            .expect("kyubi logs in to the harness through its own constructors");
        // As the account manager does it: sharing and the key backup need the
        // store that the client holds. The first client makes the account's
        // key backup, and one cut off there would leave a backup that the
        // second knows nothing of.
        client
            .encryption()
            .wait_for_e2ee_initialization_tasks()
            .await;
        drop(client);
        let (client, beside) = restore(&spec, session).await.expect("the session restores");
        let trust = Some(Arc::clone(&beside.trust));
        let mut history = None;
        let mut own_users = None;
        if how.shares_history {
            // And the list of the user's own accounts.
            // Of the accounts in this test each kyubi holds its own alone.
            let held = vec![user.user_id.clone()];
            let every = EveryAccount::new(move || {
                let held = held.clone();
                async move { Some(held) }
            });
            history = Some(beside.history.with_accounts(every));
            let users = OwnUsers::new();
            users.record(acct, "own", &user.user_id);
            own_users = Some(users.profile("own"));
        }
        let writer = SessionWriter {
            store,
            data: dirs.data.clone(),
            acct,
            key,
        };
        let pool = how.pool.map(|(pool, profile, order)| {
            pool.register(acct, profile, order);
            pool
        });
        let options = actor::Options {
            pool,
            receive_from: how.receive_from,
            backup_download: how.backup,
            send_to: kyubi_matrix::account::SendTo::CrossSignedDevices,
            room_settings: match (how.confirm_send, how.kept) {
                (Some(value), _) => Some(settings_route(vec![
                    ("writing.composer.confirm_send", json!(value)),
                    ("writing.composer.markdown", json!(true)),
                ])),
                (None, Some(kept)) => Some(kept.route()),
                (None, None) => None,
            },
            notify: None,
            facts_timer: None,
            own_users,
            linked: None,
            index: None,
            sharing: history,
            backup: Some(beside.backup),
            indexes: None,
            restart_bounds: None,
            history_times: None,
            threading: kyubi_matrix::account::Threading::Off,
            tor: None,
            halt: None,
            decoder: kyubi_decoder::Decoder::in_process(),
            trust: trust.clone(),
        };
        let (handle, events) = actor::start_with(acct, client, writer, options)
            .await
            .expect("the actor starts");
        Self {
            _root: root,
            acct,
            handle,
            events,
            rooms: Vector::new(),
            rows: HashMap::new(),
            steps: Vec::new(),
            device: None,
            failed_invites: Vec::new(),
            reset: None,
            new_key: None,
            threads: HashMap::new(),
            offers: HashMap::new(),
            ahead: Vec::new(),
            lacking: HashMap::new(),
            notices: HashMap::new(),
            trust,
        }
    }

    fn apply(&mut self, event: AccountEvent) {
        match event {
            AccountEvent::Rooms(diffs) => {
                for diff in diffs {
                    diff.apply(&mut self.rooms);
                }
            }
            AccountEvent::Timeline { room, diffs, .. } => {
                let rows = self.rows.entry(room).or_default();
                for diff in diffs {
                    diff.apply(rows);
                }
            }
            AccountEvent::Verification { flow, step } => self.steps.push((flow, step)),
            AccountEvent::Device(status) => self.device = Some(status),
            AccountEvent::IdentityNotice { room, notice } => {
                self.notices.remove(&room);
                self.notices.extend(notice.map(|notice| (room, notice)));
            }
            AccountEvent::InviteFailed { invite, .. } => self.failed_invites.push(invite),
            AccountEvent::IdentityReset(report) => self.reset = Some(report),
            AccountEvent::NewRecoveryKey(key) => self.new_key = Some(key),
            AccountEvent::OfferedHistory { room, offers } => {
                self.offers.insert(room, offers);
            }
            AccountEvent::SharingAhead(run) => self.ahead.push(run),
            AccountEvent::LackingKeys { room, people } => {
                self.lacking.insert(room, people);
            }
            AccountEvent::Threads(ThreadEvent::Timeline { thread, diffs, .. }) => {
                let rows = self.threads.entry(thread).or_default();
                for diff in diffs {
                    diff.apply(rows);
                }
            }
            AccountEvent::State(_)
            | AccountEvent::Spaces(_)
            | AccountEvent::OutsideSpaces(_)
            | AccountEvent::SpaceOrderNotShared
            | AccountEvent::TabRooms { .. }
            | AccountEvent::TorRequired
            | AccountEvent::DatabaseShut
            | AccountEvent::Recovery(_)
            | AccountEvent::Backup(_)
            | AccountEvent::Identities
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
            | AccountEvent::RoomSettings { .. }
            | AccountEvent::SpaceSettings { .. }
            | AccountEvent::Levels(_)
            | AccountEvent::RoomMentions(_)
            | AccountEvent::AccountMuted(_)
            | AccountEvent::Hierarchy { .. }
            | AccountEvent::SpaceChildren(_)
            | AccountEvent::Profile(_)
            | AccountEvent::Avatar { .. }
            | AccountEvent::AvatarsPutOff { .. }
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
            | AccountEvent::Threads(_)
            | AccountEvent::Pins(_)
            | AccountEvent::Quotes { .. }
            | AccountEvent::Focused(_)
            | AccountEvent::Members(_)
            | AccountEvent::Moderation(_)
            | AccountEvent::Requests(_)
            | AccountEvent::Answered(_)
            | AccountEvent::Search(_)
            | AccountEvent::History(_)
            | AccountEvent::RoomInfo(_)
            | AccountEvent::Person(_)
            | AccountEvent::RoomPreview(_)
            | AccountEvent::NetworkPulse(_)
            | AccountEvent::NetworkChanged
            | AccountEvent::Typing { .. }
            | AccountEvent::Mutes(_)
            | AccountEvent::PutOut(_)
            | AccountEvent::DeletedByOthers(_)
            | AccountEvent::PutOutNotifies(_)
            | AccountEvent::Invited(_)
            | AccountEvent::RedactRights { .. }
            | AccountEvent::Held { .. }
            | AccountEvent::AheadNotNoted { .. }
            | AccountEvent::OwnIdentity { .. }
            | AccountEvent::ServiceStatus { .. } => {}
        }
    }

    /// Applies events until `done` holds or a step's time passes.
    async fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        self.until_within(what, STEP, done).await;
    }

    /// Applies events until `done` holds or `within` passes.
    async fn until_within(&mut self, what: &str, within: Duration, done: impl Fn(&Self) -> bool) {
        assert!(
            self.reaches(within, done).await,
            "timed out waiting for {what}; the open rooms show {}",
            self.outline()
        );
    }

    /// What the open rooms show, in counts and without a name: the messages,
    /// the rows without a key and the others, and where each offer of older
    /// messages stands.
    fn outline(&self) -> String {
        let rooms = self.rows.iter().map(|(room, rows)| {
            let count =
                |of: fn(&RowContent) -> bool| rows.iter().filter(|r| of(&r.content)).count();
            let messages = count(|c| matches!(c, RowContent::Message { .. }));
            let locked = count(|c| matches!(c, RowContent::Undecryptable));
            let others = rows.len() - messages - locked;
            let offers = self.offers.get(room).into_iter().flatten();
            let offers: Vec<_> = offers.map(|offer| offer.phase).collect();
            format!("{messages} messages, {locked} locked, {others} others, offers {offers:?}")
        });
        rooms.collect::<Vec<_>>().join("; ")
    }

    /// Applies events until `done` holds or `within` passes, and tells
    /// whether it held.
    async fn reaches(&mut self, within: Duration, done: impl Fn(&Self) -> bool) -> bool {
        let deadline = tokio::time::Instant::now() + within;
        while !done(self) {
            let Ok(event) = tokio::time::timeout_at(deadline, self.events.recv()).await else {
                return false;
            };
            self.apply(event.expect("the actor is running"));
        }
        true
    }

    /// Whether another device of the user has asked to verify this one,
    /// waiting [`ASK_AGAIN`] for it.
    async fn was_asked(&mut self) -> bool {
        self.reaches(ASK_AGAIN, |a| {
            a.steps
                .iter()
                .any(|(_, s)| matches!(s, VerificationStep::Requested { own_user: true }))
        })
        .await
    }

    /// Applies every event already queued.
    fn drain(&mut self) {
        while let Ok(event) = self.events.try_recv() {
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

    /// Stops the actor and waits until it has ended.
    async fn stop(self) {
        let (done, stopped) = oneshot::channel();
        self.handle
            .command(Command::Stop { done })
            .expect("the actor runs");
        stopped.await.expect("the actor stopped");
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
            .command(Command::OpenTimeline {
                room,
                claims: kyubi_matrix::account::filter::TimelineClaims::none(),
            })
            .expect("the actor takes commands");
        self.handle
            .command(Command::FetchTimelines)
            .expect("the actor takes commands");
    }

    /// The one direct room the account is in.
    fn direct_room(&self) -> RoomKey {
        let direct = self.rooms.iter().find(|e| e.direct);
        direct.expect("a direct room").room
    }

    /// Whether the actor takes a message for `room`.
    async fn try_send(&self, room: RoomKey, body: &str) -> Result<(), SendError> {
        let (done, sent) = oneshot::channel();
        self.handle
            .command(Command::SendText {
                send_as: SendAs::new(self.acct),
                room,
                body: body.to_owned().into(),
                done,
            })
            .expect("the actor takes commands");
        sent.await.expect("the actor answers")
    }

    async fn send(&mut self, room: RoomKey, body: &str) {
        let taken = self.try_send(room, body).await;
        taken.expect("the message is queued");
        self.until("the message to be sent", |a| {
            a.rows.get(&room).is_some_and(|rows| {
                rows.iter().any(|r| {
                    matches!(r.send_state, SendState::Sent | SendState::Remote)
                        && matches!(&r.content, RowContent::Message { body: b, .. } if b == body)
                })
            })
        })
        .await;
    }

    /// The row of `room` showing `body`, if there is one.
    fn row_of(&self, room: RoomKey, body: &str) -> Option<&TimelineRow> {
        self.rows
            .get(&room)?
            .iter()
            .find(|r| matches!(&r.content, RowContent::Message { body: b, .. } if b == body))
    }

    /// The row of `room` with `key`, if there is one.
    fn row_by_key(&self, room: RoomKey, key: RowKey) -> Option<&TimelineRow> {
        self.rows.get(&room)?.iter().find(|r| r.key == key)
    }

    fn shows(&self, body: &str) -> bool {
        self.rows
            .values()
            .flatten()
            .any(|r| matches!(&r.content, RowContent::Message { body: b, .. } if b == body))
    }

    /// The latest step of the flow that matches `pick`, waiting for it.
    async fn step(&mut self, what: &str, pick: impl Fn(&VerificationStep) -> bool) -> FlowKey {
        self.step_within(what, STEP, pick).await
    }

    /// As [`Self::step`], allowing `within` for the step to arrive.
    async fn step_within(
        &mut self,
        what: &str,
        within: Duration,
        pick: impl Fn(&VerificationStep) -> bool,
    ) -> FlowKey {
        self.until_within(what, within, |a| a.steps.iter().any(|(_, s)| pick(s)))
            .await;
        self.steps
            .iter()
            .rev()
            .find(|(_, s)| pick(s))
            .map(|(f, _)| *f)
            .expect("the step was seen")
    }

    /// The numbers of the emoji the flow showed last.
    fn emoji(&self, flow: FlowKey) -> Vec<u8> {
        let shown = self.steps.iter().rev().find_map(|(f, step)| match step {
            VerificationStep::Emoji(emoji) if *f == flow => {
                Some(emoji.iter().map(|emoji| emoji.number).collect())
            }
            _ => None,
        });
        shown.expect("the flow shows emoji")
    }

    /// Says yes to the emoji the flow showed last.
    async fn confirm(&mut self, flow: FlowKey) {
        let shown = self.emoji(flow);
        self.flow_command(|done| Command::ConfirmSas { flow, shown, done })
            .await;
    }

    /// Whether Kyubi's own record speaks for the account's identity.
    async fn vouches(&self, user: &User) -> bool {
        let trust = self.trust.as_ref().expect("the account keeps a record");
        trust.vouches_for_own(&user.user_id).await
    }

    async fn flow_command(&mut self, make: impl FnOnce(oneshot::Sender<CryptoOutcome>) -> Command) {
        let outcome: CryptoOutcome = self.ask(make).await;
        outcome.expect("the verification command succeeds");
    }

    /// Makes a move in the account's identity reset, which the actor takes.
    async fn reset_move(&mut self, by_user: ResetMove) {
        let taken: CryptoOutcome = self
            .ask(|done| Command::ResetIdentity { by_user, done })
            .await;
        taken.expect("the reset takes the move");
    }

    /// Waits until the reset stands at `stage` and says `said`.
    #[expect(
        clippy::panic,
        reason = "a test helper that fails the test with what it waited for"
    )]
    async fn reset_until(&mut self, stage: ResetStage, said: Option<Said>) {
        let deadline = tokio::time::Instant::now() + STEP;
        while !self
            .reset
            .as_ref()
            .is_some_and(|r| r.stage == stage && r.said == said)
        {
            let event = tokio::time::timeout_at(deadline, self.events.recv()).await;
            let Ok(event) = event else {
                panic!(
                    "timed out waiting for the reset to reach {stage:?}, {said:?}; it is at {:?}",
                    self.reset
                );
            };
            self.apply(event.expect("the actor is running"));
        }
    }

    /// Uses `key` on this account's device.
    async fn recover(&mut self, key: &RecoveryKey) -> CryptoOutcome {
        self.ask(|done| Command::Recover {
            key: SecretString::from(key.expose().to_owned()),
            done,
        })
        .await
    }

    /// Sends a verification command that the flow's step does not take and
    /// checks that the actor refuses it.
    async fn refused(
        &mut self,
        what: &str,
        make: impl FnOnce(oneshot::Sender<CryptoOutcome>) -> Command,
    ) {
        let outcome: CryptoOutcome = self.ask(make).await;
        assert!(
            matches!(outcome, Err(CryptoError::NotAllowed)),
            "{what} is refused at this step"
        );
    }

    /// Asks the actor for its stored view of `user`'s identity until `want`
    /// holds or a step's time passes.
    async fn identity_until(
        &mut self,
        user: &OwnedUserId,
        what: &str,
        want: impl Fn(IdentityStatus) -> bool,
    ) {
        let deadline = tokio::time::Instant::now() + STEP;
        loop {
            let status: IdentityOutcome = self
                .ask(|done| Command::IdentityStatus {
                    user: OtherUser(user.clone()),
                    done,
                })
                .await;
            if want(status.expect("kyubi reads the identity from its store")) {
                return;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "timed out waiting for {what}"
            );
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }
}

/// How a test account's client and actor are built.
#[derive(Default)]
struct How {
    backup: BackupDownload,
    receive_from: ReceiveFrom,
    /// The pool, the account's profile and its registry order.
    pool: Option<(KeyPool, &'static str, u32)>,
    /// `writing.composer.confirm_send` for every room; none, and the account has no
    /// settings route.
    confirm_send: Option<&'static str>,
    /// Whether it can share a room's older messages and take them (D1100).
    shares_history: bool,
    /// The rooms whose keys stay out of the backup, every other room's going;
    /// none, and without `confirm_send` no setting can be read, so that no key
    /// goes (D1421).
    kept: Option<Kept>,
}

/// The rooms for which `security.encryption.backup_upload` is off.
#[derive(Clone, Default)]
struct Kept(Arc<Mutex<Vec<OwnedRoomId>>>);

impl Kept {
    fn set(&self, rooms: &[&OwnedRoomId]) {
        *self.0.lock().expect("no holder panics") = rooms.iter().copied().cloned().collect();
    }

    /// Answers as the settings store would with nothing set but these rooms,
    /// and no question before a send, which a test would have to answer.
    fn route(self) -> RoomSettingsLookups {
        let registry = Registry::collect().expect("the settings are well formed");
        let defaults = registry.defaults().expect("every default is a value");
        let (lookups, mut asked) = RoomSettingsLookups::channel();
        tokio::spawn(async move {
            while let Some(request) = asked.recv().await {
                let kept = self.0.lock().expect("no holder panics").clone();
                let lookup = match request {
                    RoomRequest::Lookup(lookup) => lookup,
                    RoomRequest::Rooms(lookup)
                        if lookup.key == "security.encryption.backup_upload" =>
                    {
                        let own = |(room, _): &(OwnedRoomId, _)| {
                            Some(RoomsOwn {
                                value: json!(!kept.contains(room)),
                                own: kept.contains(room),
                                locked: false,
                                certain: false,
                            })
                        };
                        let answer = lookup.rooms.iter().map(own).collect();
                        let _answered = lookup.reply.send(answer);
                        continue;
                    }
                    _ => continue,
                };
                let goes = lookup.room_id.is_none_or(|room| !kept.contains(&room));
                let value = |key: &String| match key.as_str() {
                    "security.encryption.backup_upload" => Some(json!(goes)),
                    "writing.composer.confirm_send" => Some(json!("never")),
                    key => defaults.get(key).cloned(),
                };
                let answer = lookup.keys.iter().map(value).collect();
                let _answered = lookup.reply.send(answer);
            }
        });
        lookups
    }
}

impl How {
    /// In `pool`, in `profile`, at `order`.
    fn pooled(
        pool: &KeyPool,
        profile: &'static str,
        order: u32,
        receive_from: ReceiveFrom,
    ) -> Self {
        Self {
            receive_from,
            pool: Some((pool.clone(), profile, order)),
            ..Self::default()
        }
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

/// Logs one more device of `user`'s in, which has the homeserver announce the
/// user's devices as changed: an account that missed one while it was
/// starting (B457) asks for them all again.
async fn announce_devices(fixture: &Fixture, user: &User) {
    let extra = Peer::login(&fixture.homeserver, &user.localpart, &user.password, None)
        .await
        .expect("one more device logs in");
    let own = extra.client().device_id().expect("a device").to_owned();
    peer_until(&extra, "its keys on the server", async || {
        let devices = extra
            .client()
            .encryption()
            .get_user_devices(&user.user_id)
            .await
            .expect("the device list");
        devices.get(&own).is_some()
    })
    .await;
}

/// The device of `user`'s that is not the peer's own, once the peer knows it.
async fn other_device(peer: &Peer, user: &User) -> Device {
    let own = peer.client().device_id().expect("a device").to_owned();
    let other = Mutex::new(None);
    peer_until(peer, "the user's other device", async || {
        let devices = peer
            .client()
            .encryption()
            .get_user_devices(&user.user_id)
            .await
            .expect("the device list");
        let found = devices.devices().find(|d| d.device_id() != own);
        let seen = found.is_some();
        *other.lock().unwrap() = found;
        seen
    })
    .await;
    other.into_inner().unwrap().expect("the other device")
}

/// Whether the peer's store, as last synced, holds `user`'s identity as
/// verified: its own user-signing signature over that user's master key,
/// which it holds once its homeserver serves the signature back.
async fn peer_trusts_identity(peer: &Peer, user: &OwnedUserId) -> bool {
    peer.client()
        .encryption()
        .get_user_identity(user)
        .await
        .ok()
        .flatten()
        .is_some_and(|identity| identity.is_verified())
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
/// trusting each other's device. Along the way the actor refuses each
/// command the flow's step does not take (`kyubi_core::key_verification`).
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
    let device = other_device(&peer, &user).await;
    let mut request = device
        .request_verification()
        .await
        .expect("the peer asks to verify kyubi's device");
    if !kyubi.was_asked().await {
        request.cancel().await.expect("the peer takes it back");
        announce_devices(&fixture, &user).await;
        tokio::time::sleep(Duration::from_secs(3)).await;
        request = device
            .request_verification()
            .await
            .expect("the peer asks again");
    }

    let flow = kyubi
        .step_within("the incoming request", TO_DEVICE_STEP, |s| {
            matches!(s, VerificationStep::Requested { own_user: true })
        })
        .await;
    let unknown = FlowKey(u64::MAX);
    let missing: CryptoOutcome = kyubi
        .ask(|done| Command::ConfirmSas {
            flow: unknown,
            shown: Vec::new(),
            done,
        })
        .await;
    assert!(
        matches!(missing, Err(CryptoError::UnknownFlow)),
        "a flow the actor does not hold is unknown"
    );
    kyubi
        .refused("starting SAS before the request is accepted", |done| {
            Command::StartSas { flow, done }
        })
        .await;
    kyubi
        .refused("accepting SAS before there is one", |done| {
            Command::AcceptSas { flow, done }
        })
        .await;
    kyubi
        .refused("confirming before there are emoji", |done| {
            Command::ConfirmSas {
                flow,
                shown: Vec::new(),
                done,
            }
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
        .refused("confirming before the keys are exchanged", |done| {
            Command::ConfirmSas {
                flow,
                shown: Vec::new(),
                done,
            }
        })
        .await;
    kyubi
        .refused("accepting the request again", |done| {
            Command::AcceptVerification { flow, done }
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

    kyubi.confirm(flow).await;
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
    kyubi
        .refused("cancelling a finished flow", |done| {
            Command::CancelVerification { flow, done }
        })
        .await;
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

/// Two users who can verify each other in a direct room they share: the
/// peer's, and kyubi's, whose account is signed in at `homeserver`.
struct Pair {
    peer: Peer,
    peer_user: User,
    kyubi: Account,
    kyubi_user: User,
    direct: OwnedRoomId,
}

async fn pair(fixture: &Fixture, homeserver: &str) -> Pair {
    let kyubi_user = new_user(fixture, "verify-a").await;
    let peer_user = new_user(fixture, "peer-a").await;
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
    let mut kyubi = Account::login(homeserver, &kyubi_user, "verify-a", BackupDownload::Once).await;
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
    Pair {
        peer,
        peer_user,
        kyubi,
        kyubi_user,
        direct,
    }
}

/// Has kyubi ask the peer to verify, and returns the request on both sides.
async fn ask_the_peer(pair: &mut Pair) -> (FlowKey, VerificationRequest) {
    let user = OtherUser(pair.peer_user.user_id.clone());
    ask_the_peer_by(pair, |done| Command::RequestVerification { user, done }).await
}

/// The same, by the command `ask` makes.
async fn ask_the_peer_by(
    pair: &mut Pair,
    ask: impl FnOnce(oneshot::Sender<FlowOutcome>) -> Command,
) -> (FlowKey, VerificationRequest) {
    let Pair {
        peer,
        kyubi,
        direct,
        ..
    } = pair;
    let mut requests = peer.verification_requests();

    let requested: FlowOutcome = kyubi.ask(ask).await;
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
        Some(&**direct),
        "the request is in the direct room the two share"
    );
    (flow, request)
}

/// Takes kyubi's `request` through SAS, until each side trusts the other's
/// identity. Returns the peer's SAS.
async fn verify_each_other(
    pair: &mut Pair,
    flow: FlowKey,
    request: &VerificationRequest,
) -> SasVerification {
    let sas = compare_with_the_peer(pair, flow, request).await;
    let Pair {
        peer,
        peer_user,
        kyubi,
        kyubi_user,
        ..
    } = pair;
    kyubi.confirm(flow).await;
    sas.confirm().await.expect("the peer confirms");
    peer_until_within(peer, "the peer's SAS to finish", IN_ROOM_STEP, async || {
        sas.is_done()
    })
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
    kyubi
        .identity_until(
            &peer_user.user_id,
            "kyubi to trust the peer's identity",
            |s| s == IdentityStatus::Verified,
        )
        .await;
    peer_until(peer, "the peer to trust kyubi's identity", async || {
        peer_trusts_identity(peer, &kyubi_user.user_id).await
    })
    .await;
    sas
}

/// Takes kyubi's `request` through SAS, until both sides show the emoji.
/// Returns the peer's SAS.
async fn compare_with_the_peer(
    pair: &mut Pair,
    flow: FlowKey,
    request: &VerificationRequest,
) -> SasVerification {
    let Pair {
        peer,
        kyubi,
        kyubi_user,
        ..
    } = pair;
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
    let peer_sas = Mutex::new(None);
    peer_until(peer, "kyubi's SAS start at the peer", async || {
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
    peer_until_within(peer, "the peer's emoji", IN_ROOM_STEP, async || {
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
    sas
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
    let mut pair = pair(&fixture, &fixture.homeserver).await;
    let (flow, request) = ask_the_peer(&mut pair).await;
    let sas = verify_each_other(&mut pair, flow, &request).await;
    let Pair {
        peer, kyubi_user, ..
    } = &pair;
    let kyubi_device = peer
        .client()
        .encryption()
        .get_device(&kyubi_user.user_id, sas.other_device().device_id())
        .await
        .expect("the device")
        .expect("kyubi's device");
    assert!(kyubi_device.is_verified(), "the peer trusts kyubi's device");
}

/// A yes is for the emoji that the user saw (KV-26, D1416): one that names
/// others ends the verification, and nobody is verified by it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_yes_to_other_emoji_verifies_nobody() {
    let fixture = fixture();
    let mut pair = pair(&fixture, &fixture.homeserver).await;
    let (flow, request) = ask_the_peer(&mut pair).await;
    let sas = compare_with_the_peer(&mut pair, flow, &request).await;
    let Pair {
        peer,
        peer_user,
        kyubi,
        ..
    } = &mut pair;
    let there = kyubi.emoji(flow);
    let mut other = there.clone();
    other[6] = (other[6] + 1) % 64;
    let refused: CryptoOutcome = kyubi
        .ask(|done| Command::ConfirmSas {
            flow,
            shown: other,
            done,
        })
        .await;
    assert!(
        matches!(refused, Err(CryptoError::OtherEmoji)),
        "{refused:?}"
    );
    peer_until_within(peer, "the peer to hear the end", IN_ROOM_STEP, async || {
        sas.is_cancelled()
    })
    .await;
    let after: CryptoOutcome = kyubi
        .ask(|done| Command::ConfirmSas {
            flow,
            shown: there,
            done,
        })
        .await;
    assert!(after.is_err(), "it is over");
    kyubi
        .identity_until(&peer_user.user_id, "the peer to stay unverified", |s| {
            s != IdentityStatus::Verified
        })
        .await;
}

/// Somebody the account verified resets their identity (D870 to D873): the
/// room says so and holds back what is encrypted, in the timeline and as
/// the actor's answer. The new verification goes out in the direct room all
/// the same, which matrix-sdk alone would refuse, the room stays held back
/// while it runs, and once it is through it says nothing and sends again.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_verified_users_reset_holds_back_until_they_are_verified_again() {
    let fixture = fixture();
    let mut pair = pair(&fixture, &fixture.homeserver).await;
    let (flow, request) = ask_the_peer(&mut pair).await;
    let _sas = verify_each_other(&mut pair, flow, &request).await;

    let room = pair.kyubi.direct_room();
    pair.kyubi.open(room);
    pair.kyubi.send(room, "before").await;
    pair.peer
        .reset_cross_signing(&pair.peer_user.password)
        .await
        .expect("the peer resets its identity");
    // The homeserver tells of the change with the peer's next sync at most.
    pair.kyubi
        .until("the room to say that the identity changed", |a| {
            a.notices
                .get(&room)
                .is_some_and(|n| n.change == IdentityChange::Broken && n.holds)
        })
        .await;
    let refused = |outcome: Result<(), SendError>| {
        assert!(
            matches!(outcome, Err(SendError::HeldBack(HeldBack::IdentityBroken))),
            "{outcome:?}"
        );
    };
    refused(pair.kyubi.try_send(room, "to whom?").await);

    let notice = pair.kyubi.notices[&room].clone();
    let [person] = notice.people.as_slice() else {
        panic!("the peer alone: {notice:?}");
    };
    let (user, seen) = (person.person.user, person.seen);
    let (flow, request) = ask_the_peer_by(&mut pair, |done| Command::RequestMemberVerification {
        user,
        shown: Some(seen),
        done,
    })
    .await;
    refused(pair.kyubi.try_send(room, "still?").await);
    let _sas = verify_each_other(&mut pair, flow, &request).await;
    pair.kyubi
        .until("the room to say nothing more", |a| {
            !a.notices.contains_key(&room)
        })
        .await;
    pair.kyubi.send(room, "after").await;
}

/// The other side's "ready" handled before the key that opens it moves the
/// flow on once the key is there (B451), and what the SDK then answers
/// leaves at once, not when the encryption's sync asks again (B450).
///
/// The relay holds that sync's answer back, and with it the key. The peer
/// sends one key for all its messages here, so the rest of the flow meets
/// no late key.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_ready_that_comes_before_its_key_is_read_again() {
    let fixture = fixture();
    let relay = Relay::start(upstream(&fixture))
        .await
        .expect("the relay starts");
    let mut pair = pair(&fixture, relay.url()).await;
    let (flow, request) = ask_the_peer(&mut pair).await;
    let Pair {
        peer,
        mut kyubi,
        kyubi_user,
        ..
    } = pair;
    let asked = relay.count("POST", "/_matrix/client/v3/keys/query");
    let signed = relay.count("POST", "/_matrix/client/v3/keys/signatures/upload");
    let ready = |a: &Account| {
        a.steps
            .iter()
            .any(|(f, s)| *f == flow && matches!(s, VerificationStep::Ready))
    };
    relay.fail_holding(Fault::LateOnce, "POST", SYNC, "\"conn_id\":\"encryption\"");
    // The sync that waits now ends on its own, after 30 seconds at most.
    tokio::time::timeout(STEP, async {
        while !relay.late() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the encryption's sync asks again");
    request.accept().await.expect("the peer accepts");
    // Time for the message to come; without it the test proves less, and
    // still passes.
    assert!(
        !kyubi.reaches(Duration::from_secs(3), ready).await,
        "no key, no step"
    );
    relay.relay_all();
    kyubi.until("the request to be ready", ready).await;

    // The encryption's sync catches up, and sends what waits each time it
    // asks again; then it waits for 30 seconds.
    tokio::time::sleep(Duration::from_secs(3)).await;
    kyubi
        .flow_command(|done| Command::StartSas { flow, done })
        .await;
    let sas = Mutex::new(None);
    peer_until(&peer, "kyubi's SAS start at the peer", async || {
        let verification = peer
            .client()
            .encryption()
            .get_verification(&kyubi_user.user_id, request.flow_id())
            .await;
        *sas.lock().unwrap() = verification.and_then(Verification::sas);
        sas.lock().unwrap().is_some()
    })
    .await;
    let sas = sas.into_inner().unwrap().expect("the peer's SAS");
    sas.accept().await.expect("the peer accepts SAS");
    // Kyubi's key is one of the replies.
    let soon = Duration::from_secs(15);
    peer_until_within(&peer, "kyubi's key at the peer", soon, async || {
        sas.emoji().is_some()
    })
    .await;
    kyubi
        .until("kyubi's emoji", |a| {
            a.steps
                .iter()
                .any(|(f, s)| *f == flow && matches!(s, VerificationStep::Emoji(_)))
        })
        .await;

    // So is its signature of the peer's identity, after the last step.
    sas.confirm().await.expect("the peer confirms");
    kyubi.confirm(flow).await;
    peer_until_within(&peer, "kyubi's signature", soon, async || {
        relay.count("POST", "/_matrix/client/v3/keys/signatures/upload") > signed
    })
    .await;
    // The short syncs are one connection: only its first request has the SDK
    // ask for everyone's devices again (B452). One or two are seen, and 15
    // with a connection for each.
    let asked = relay.count("POST", "/_matrix/client/v3/keys/query") - asked;
    assert!(asked <= 5, "{asked} requests for devices in one flow");
}

/// A request that comes before the room key that opens it is shown once the
/// key is there (D395, Q247). The peer writes it under a new key, and the
/// relay holds the encryption's sync back, and with it the key.
///
/// The user has declined a request of the peer just before. That one is not
/// read again: the SDK has forgotten it by then, passes over the account's
/// own refusal, and would cancel the two together (B455).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_request_that_comes_before_its_key_is_shown() {
    let fixture = fixture();
    let relay = Relay::start(upstream(&fixture))
        .await
        .expect("the relay starts");
    let kyubi_user = new_user(&fixture, "verify-l").await;
    let peer_user = new_user(&fixture, "peer-l").await;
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
    let mut kyubi =
        Account::login(relay.url(), &kyubi_user, "verify-l", BackupDownload::Once).await;
    kyubi
        .until("kyubi's device to be cross-signed", |a| {
            a.device == Some(DeviceStatus::Verified)
        })
        .await;
    let name = format!("direct-{}", random_tag());
    let direct = peer
        .create_direct_room(&name, &kyubi_user.user_id)
        .await
        .expect("the peer opens a direct room with kyubi");
    let at_kyubi = kyubi.room(&name).await;
    kyubi.join(at_kyubi).await;
    // Kyubi's first message fetches the peer's device and identity, and the
    // peer reads up to it before it writes itself, as in the test above.
    kyubi.open(at_kyubi);
    kyubi.send(at_kyubi, "hello from kyubi").await;
    kyubi
        .identity_until(&peer_user.user_id, "the peer's identity at kyubi", |s| {
            s != IdentityStatus::Unknown
        })
        .await;
    peer.wait_for_text(&direct, "hello from kyubi", STEP)
        .await
        .expect("the peer sees kyubi's message");

    let encryption = peer.client().encryption();
    let identity = encryption
        .request_user_identity(&kyubi_user.user_id)
        .await
        .expect("the peer asks for kyubi's identity")
        .expect("kyubi's identity");
    let asked = |a: &Account| {
        let steps = a.steps.iter();
        steps
            .filter(|(_, s)| matches!(s, VerificationStep::Requested { .. }))
            .count()
    };
    let cancelled = |a: &Account| {
        let steps = a.steps.iter();
        steps
            .filter(|(_, s)| matches!(s, VerificationStep::Cancelled { .. }))
            .count()
    };
    let first = identity
        .request_verification()
        .await
        .expect("the peer asks kyubi");
    assert_eq!(
        first.room_id(),
        Some(&*direct),
        "the peer asks in the direct room"
    );
    kyubi.until("the first request", |a| asked(a) == 1).await;
    let flow = kyubi
        .steps
        .iter()
        .find(|(_, s)| matches!(s, VerificationStep::Requested { .. }))
        .map(|(flow, _)| *flow)
        .expect("the first request's flow");
    kyubi
        .flow_command(|done| Command::CancelVerification { flow, done })
        .await;
    kyubi.until("its end", |a| cancelled(a) == 1).await;
    peer_until(&peer, "its end at the peer", async || first.is_cancelled()).await;

    relay.fail_holding(Fault::LateOnce, "POST", SYNC, "\"conn_id\":\"encryption\"");
    tokio::time::timeout(STEP, async {
        while !relay.late() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the encryption's sync asks again");
    let at_peer = peer.client().get_room(&direct).expect("the peer's room");
    at_peer
        .discard_room_key()
        .await
        .expect("the peer drops its room key");
    let _second = identity
        .request_verification()
        .await
        .expect("the peer asks kyubi again");
    kyubi
        .until("a message kyubi has no key for", |a| {
            a.rows
                .get(&at_kyubi)
                .is_some_and(|rows| rows.iter().any(|r| r.content == RowContent::Undecryptable))
        })
        .await;
    assert_eq!(asked(&kyubi), 1, "no key, no request");
    relay.relay_all();
    kyubi.until("the second request", |a| asked(a) == 2).await;
    // Time for the looks that follow, and for what they could spoil.
    let spoiled = |a: &Account| asked(a) != 2 || cancelled(a) != 1;
    assert!(
        !kyubi.reaches(Duration::from_secs(8), spoiled).await,
        "the second request stands and the first stays away"
    );
}

/// A request to a user who shares no direct room with the account is
/// refused, and nothing reaches the other user: D47 has kyubi make the room
/// and wait for the join first, and when that wait ends is not specified
/// in the core yet (TODO.md, "The wait before a verification request in a
/// new direct room"). The peer has an identity, so the refusal comes after
/// the key query, at the room; the peer is invited to nothing.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_request_to_a_user_who_shares_no_direct_room_invites_them_to_nothing() {
    let fixture = fixture();
    let kyubi_user = new_user(&fixture, "verify-c").await;
    let peer_user = new_user(&fixture, "peer-c").await;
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
        "verify-c",
        BackupDownload::Once,
    )
    .await;

    let requested: FlowOutcome = kyubi
        .ask(|done| Command::RequestVerification {
            user: OtherUser(peer_user.user_id.clone()),
            done,
        })
        .await;
    assert!(
        matches!(requested, Err(CryptoError::NoDirectRoom)),
        "refused for want of a direct room: {requested:?}"
    );
    peer.sync_once().await.expect("the peer syncs");
    assert!(
        peer.client().invited_rooms().is_empty(),
        "the peer is invited to no room"
    );
}

/// Verification requested by another user: a peer user asks a kyubi
/// account to verify in the direct room the two share and starts SAS,
/// through `kyubi_e2e_peer::verify`, the code `kyubi-ctl peer <role>
/// verify <room> <role>` runs. Kyubi accepts the request and the SAS,
/// sees the emoji the peer saw and confirms; the peer's side finishes,
/// kyubi trusts the peer's device, and each user's identity ends verified
/// by the other, all through the one flow.
///
/// Kyubi can decrypt the request the moment its sync brings it: matrix-sdk
/// 0.20.0 hands an in-room request to its verification machine only if it
/// decrypts then, and never again (Q247). Before this setup the test timed
/// out waiting for the request in CI runs 47927032527, 47929876229 and
/// 48941235591. A traced run (48952279897) showed why: the request was the
/// peer's first event in the room, so it came with a new room key, and
/// kyubi's room list brought the event 10 ms after the peer sent it, while
/// the key, which comes with the encryption sync, came 43 ms later still.
/// So the two first exchange a message each in the room, and the request
/// goes out under a room key kyubi already holds.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_peer_user_asks_kyubi_to_verify_in_the_room_they_share() {
    use kyubi_e2e_peer::verify::{Emoji, Side, Verify};

    let fixture = fixture();
    let kyubi_user = new_user(&fixture, "verify-b").await;
    let peer_user = new_user(&fixture, "peer-b").await;
    let peer = Peer::login(
        &fixture.homeserver,
        &peer_user.localpart,
        &peer_user.password,
        None,
    )
    .await
    .expect("the peer logs in");
    // The peer's device keys and identity exist before kyubi first fetches
    // them, so `Verify::run` bootstraps nothing later; the SDK also takes
    // the identities a SAS verifies when the SAS starts.
    peer.bootstrap_cross_signing(&peer_user.password)
        .await
        .expect("the peer sets up cross-signing");
    let mut kyubi = Account::login(
        &fixture.homeserver,
        &kyubi_user,
        "verify-b",
        BackupDownload::Once,
    )
    .await;
    kyubi
        .until("kyubi's device to be cross-signed", |a| {
            a.device == Some(DeviceStatus::Verified)
        })
        .await;
    let name = format!("direct-{}", random_tag());
    let direct = peer
        .create_direct_room(&name, &kyubi_user.user_id)
        .await
        .expect("the peer opens a direct room with kyubi");
    let at_kyubi = kyubi.room(&name).await;
    kyubi.join(at_kyubi).await;
    // Kyubi's first send into the room queries the keys of every member it
    // does not track yet, so its store holds the peer's device and identity
    // before the peer's room key comes: under `cross-signed-or-legacy` a key
    // from a device kyubi knows nothing of does not decrypt.
    kyubi.open(at_kyubi);
    kyubi.send(at_kyubi, "hello from kyubi").await;
    kyubi
        .identity_until(&peer_user.user_id, "the peer's identity at kyubi", |s| {
            s != IdentityStatus::Unknown
        })
        .await;
    // The peer reads up to kyubi's message first. Its first sync of the
    // room can be `limited`, which marks the room's members missing, and its
    // next send then reloads them and discards its room key (matrix-sdk-base
    // 0.20.0 `sync_v2.rs`, `receive_all_members`). Done here, before its
    // message, the key that message shares is the one the request reuses.
    peer.wait_for_text(&direct, "hello from kyubi", STEP)
        .await
        .expect("the peer sees kyubi's message");
    // The peer's message shares its room key for the room with kyubi's
    // device, and the request reuses that key. Kyubi showing the message
    // decrypted means the key has come.
    let from_peer = "hello from the peer";
    peer.send_text(&direct, from_peer)
        .await
        .expect("the peer sends into the direct room");
    kyubi
        .until_within("the peer's message, decrypted", TO_DEVICE_STEP, |a| {
            a.row_of(at_kyubi, from_peer).is_some()
        })
        .await;

    let (shown_tx, mut shown_rx) = mpsc::unbounded_channel::<Vec<Emoji>>();
    // Both sides in one task: the peer's side syncs the peer while kyubi's
    // waits on its actor's events.
    let peer_side = Verify {
        peer: &peer,
        room: &direct,
        side: Side::Request(kyubi_user.user_id.clone()),
        password: &peer_user.password,
        timeout: IN_ROOM_STEP * 4,
    }
    .run(|emoji| {
        let _sent = shown_tx.send(emoji.to_vec());
    });
    let kyubi_side = async {
        let flow = kyubi
            .step_within("the peer's request", IN_ROOM_STEP, |s| {
                matches!(s, VerificationStep::Requested { own_user: false })
            })
            .await;
        kyubi
            .flow_command(|done| Command::AcceptVerification { flow, done })
            .await;
        kyubi
            .until_within("the peer's SAS start", IN_ROOM_STEP, |a| {
                a.steps
                    .iter()
                    .any(|(f, s)| *f == flow && matches!(s, VerificationStep::SasStarted))
            })
            .await;
        kyubi
            .flow_command(|done| Command::AcceptSas { flow, done })
            .await;
        let peer_emoji: Vec<String> = tokio::time::timeout(IN_ROOM_STEP, shown_rx.recv())
            .await
            .expect("the peer shows its emoji in time")
            .expect("the peer's emoji")
            .into_iter()
            .map(|e| e.symbol)
            .collect();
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
        assert_eq!(kyubi_emoji.len(), 7, "seven emoji");
        assert_eq!(kyubi_emoji, peer_emoji, "both sides show the same emoji");
        kyubi.confirm(flow).await;
        flow
    };
    let (verified, flow) = tokio::join!(peer_side, kyubi_side);
    let verified = verified.expect("the peer's side finishes");
    assert!(verified.done, "the peer's SAS finished");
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
    // The peer's `identity_verified` is read once as its side ends, before
    // the signatures come back, so both sides are asked until they hold.
    kyubi
        .identity_until(
            &peer_user.user_id,
            "kyubi to trust the peer's identity",
            |s| s == IdentityStatus::Verified,
        )
        .await;
    peer_until(&peer, "the peer to trust kyubi's identity", async || {
        peer_trusts_identity(&peer, &kyubi_user.user_id).await
    })
    .await;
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

    let recorded = How {
        backup: BackupDownload::Once,
        ..How::default()
    };
    let mut second = Account::login_with(&fixture.homeserver, &user, "backup-2", recorded).await;
    assert!(!second.vouches(&user).await, "nothing speaks for it yet");
    let recovered: CryptoOutcome = second
        .ask(|done| Command::Recover {
            key: SecretString::from(key.expose().to_owned()),
            done,
        })
        .await;
    recovered.expect("the second device recovers with the key");
    // The SDK counts the device as verified only after a `/keys/query`
    // that lists it signed, and recovery's signature reaches that query
    // through the device-list change the next encryption sync reports,
    // which comes with sliding sync's long poll.
    second
        .until_within(
            "the second device to be cross-signed",
            TO_DEVICE_STEP,
            |a| a.device == Some(DeviceStatus::Verified),
        )
        .await;
    assert!(second.vouches(&user).await, "the recovery key opened it");
    let room = second.room("backup-room").await;
    second.open(room);
    second
        .until("the old messages to decrypt on the new device", |a| {
            bodies.iter().all(|b| a.shows(b))
        })
        .await;
}

/// `security.encryption.backup_upload` off for one room (D1421): a device that
/// recovers reads the other room and not this one, while the first device is
/// gone. Before that, the first device says that it holds keys nothing brings
/// back. A file with the room's keys does, and then they go to the backup from
/// the second device, where the setting is on.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_room_left_out_of_the_backup_is_read_from_a_file_alone() {
    let fixture = fixture();
    let hs = &fixture.homeserver;
    let user = new_user(&fixture, "keep").await;
    let kept = Kept::default();
    let how = |kept: &Kept| How {
        kept: Some(kept.clone()),
        ..How::default()
    };
    let mut first = Account::login_with(hs, &user, "keep-1", how(&kept)).await;
    let (stays, goes) = (
        format!("stays here {}", fixture.run_id),
        format!("goes up {}", fixture.run_id),
    );
    let (_a, stays_id, stays_room) =
        room_with_history(&fixture, &mut first, &user, "keep-stays", &[]).await;
    // Before its first key, which would go to the backup at once.
    kept.set(&[&stays_id]);
    first.send(stays_room, &stays).await;
    let _goes = room_with_history(&fixture, &mut first, &user, "keep-goes", &[&goes]).await;
    let key: Result<RecoveryKey, CryptoError> =
        first.ask(|done| Command::EnableRecovery { done }).await;
    let key = key.expect("recovery is set up");
    let facts: KeyLossFacts = first.ask(|done| Command::ReadKeyLoss { done }).await;
    assert_eq!((facts.recovery_set_up, facts.only_here), (Some(true), true));

    let folder = TempRoot(std::env::temp_dir().join(format!("kyubi-keys-{}", random_tag())));
    let path = folder.0.join("keys.txt");
    let passphrase = || SecretString::from("a long passphrase".to_owned());
    let saved: SavedKeys = first
        .ask(|done| {
            Command::KeyFile(KeyFileCommand::Save {
                room: Some(stays_room),
                passphrase: passphrase(),
                path: path.clone(),
                done,
            })
        })
        .await;
    assert_eq!(saved, Ok(1));
    // Or it would give the second device the key itself.
    first.stop().await;

    let mut second = Account::login_with(hs, &user, "keep-2", how(&Kept::default())).await;
    let recovered: CryptoOutcome = second
        .ask(|done| Command::Recover {
            key: SecretString::from(key.expose().to_owned()),
            done,
        })
        .await;
    recovered.expect("the second device recovers with the key");
    for name in ["keep-stays", "keep-goes"] {
        let room = second.room(name).await;
        second.open(room);
    }
    let room = second.room("keep-stays").await;
    second
        .until("the other room to decrypt, and this one not", |a| {
            let rows = a.rows.get(&room);
            a.shows(&goes)
                && rows
                    .is_some_and(|rows| rows.iter().any(|r| r.content == RowContent::Undecryptable))
        })
        .await;
    assert!(!second.shows(&stays));

    let loaded: LoadedKeys = second
        .ask(|done| {
            Command::KeyFile(KeyFileCommand::Load {
                passphrase: passphrase(),
                path: path.clone(),
                done,
            })
        })
        .await;
    assert_eq!(loaded.map(|l| (l.new, l.all)), Ok((1, 1)));
    second
        .until("the file's key to open the message", |a| a.shows(&stays))
        .await;
    let facts: KeyLossFacts = second.ask(|done| Command::ReadKeyLoss { done }).await;
    assert_eq!(facts.recovery_set_up, Some(true), "every key is backed up");
}

/// `security.encryption.backup_download`: a second device recovers while the server
/// fails the download of the whole backup, so it holds the backup's key and
/// no room key. Under `once-and-per-message` each row it then opens has its
/// key fetched from the backup, and shows its message (KS-42); under `once`
/// the rows stay undecryptable until the user asks for one's key (D773). No
/// other device of the user runs then.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_row_fetches_its_key_from_the_backup_when_the_setting_says_so() {
    let fixture = fixture();
    let user = new_user(&fixture, "fetch").await;
    let hs = &fixture.homeserver;
    let mut first = Account::login(hs, &user, "fetch-1", BackupDownload::Once).await;
    let bodies = [
        format!("to fetch one {}", fixture.run_id),
        format!("to fetch two {}", fixture.run_id),
    ];
    let refs: Vec<&str> = bodies.iter().map(String::as_str).collect();
    let (_creator, _room_id, _room) =
        room_with_history(&fixture, &mut first, &user, "fetch-room", &refs).await;
    let key: Result<RecoveryKey, CryptoError> =
        first.ask(|done| Command::EnableRecovery { done }).await;
    let key = key.expect("recovery is set up, every key backed up");
    // A device that runs answers another's request for a key itself.
    first.stop().await;

    let relay = Relay::start(upstream(&fixture))
        .await
        .expect("the relay starts");
    // The whole backup is asked for with a query alone; one session's key
    // has a path of its own.
    relay.fail(Fault::Refuse, "GET", "/_matrix/client/v3/room_keys/keys?");
    for (name, backup) in [
        ("fetch-2", BackupDownload::Once),
        ("fetch-3", BackupDownload::OnceAndPerMessage),
    ] {
        let refused = relay.refused();
        let pool = KeyPool::new();
        let how = How {
            backup,
            ..How::pooled(&pool, "fetch", 0, ReceiveFrom::default())
        };
        let mut device = Account::login_with(relay.url(), &user, name, how).await;
        device.recover(&key).await.expect("the device recovers");
        assert!(relay.refused() > refused, "the whole download was refused");
        let room = device.room("fetch-room").await;
        device.open(room);
        if backup == BackupDownload::OnceAndPerMessage {
            device
                .until("each row's key to be fetched", |a| {
                    bodies.iter().all(|b| a.shows(b))
                })
                .await;
            device.stop().await;
            continue;
        }
        device
            .until("the rows to be there", |a| {
                a.rows.get(&room).is_some_and(|rows| {
                    let locked = rows
                        .iter()
                        .filter(|r| r.content == RowContent::Undecryptable);
                    locked.count() == bodies.len()
                })
            })
            .await;
        tokio::time::sleep(Duration::from_secs(3)).await;
        device.drain();
        assert!(
            !bodies.iter().any(|b| device.shows(b)),
            "nothing fetches under `once`"
        );
        // The user asks for one message, and the key opens both (D773).
        let row = device.rows.get(&room).and_then(|rows| {
            rows.iter()
                .find(|r| r.content == RowContent::Undecryptable)
                .map(|r| r.key)
        });
        let row = row.expect("a locked row");
        let shown_in = ShownIn::Room;
        let answer: KeyLookup = device
            .ask(|done| Command::LookForKey {
                room,
                shown_in,
                row,
                done,
            })
            .await;
        assert_eq!(answer, KeyLookup::KeyCame);
        device
            .until("the messages of that key to decrypt", |a| {
                bodies.iter().all(|b| a.shows(b))
            })
            .await;
        device.stop().await;
    }
}

/// Verifying a new device with one already verified: the new device asks
/// the account's other devices (`Command::RequestOwnVerification`), both
/// compare the same emoji and confirm, and the new one is then verified and
/// has the backup's key from the other, with which it loads the keys of the
/// messages sent before it existed. An account with no other verified
/// device has nobody to ask, and is told so.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_second_device_verified_by_the_first_reads_old_messages() {
    let fixture = fixture();
    let user = new_user(&fixture, "own-verify").await;
    let mut first = Account::login(
        &fixture.homeserver,
        &user,
        "own-verify-1",
        BackupDownload::Once,
    )
    .await;
    let bodies = [format!("before the second device {}", fixture.run_id)];
    let refs: Vec<&str> = bodies.iter().map(String::as_str).collect();
    let (_creator, _room_id, _room) =
        room_with_history(&fixture, &mut first, &user, "own-verify-room", &refs).await;
    let key: Result<RecoveryKey, CryptoError> =
        first.ask(|done| Command::EnableRecovery { done }).await;
    key.expect("recovery is set up, every key backed up");
    first
        .until("the first device to be cross-signed", |a| {
            a.device == Some(DeviceStatus::Verified)
        })
        .await;
    let alone: FlowOutcome = first
        .ask(|done| Command::RequestOwnVerification { done })
        .await;
    assert!(
        matches!(alone, Err(CryptoError::NoOtherDevice)),
        "an only device has no other to ask"
    );

    let recorded = How {
        backup: BackupDownload::Once,
        ..How::default()
    };
    let mut second =
        Account::login_with(&fixture.homeserver, &user, "own-verify-2", recorded).await;
    second
        .until("the second device reported unverified", |a| {
            a.device == Some(DeviceStatus::Unverified)
        })
        .await;
    let asked: FlowOutcome = second
        .ask(|done| Command::RequestOwnVerification { done })
        .await;
    let mut at_second = asked.expect("the first device is asked");
    let again: FlowOutcome = second
        .ask(|done| Command::RequestOwnVerification { done })
        .await;
    assert!(
        !second.vouches(&user).await,
        "nothing speaks for the identity yet"
    );
    assert!(
        matches!(again, Err(CryptoError::AlreadyVerifying)),
        "a second request would have the SDK cancel both"
    );
    if !first.was_asked().await {
        second
            .flow_command(|done| Command::CancelVerification {
                flow: at_second,
                done,
            })
            .await;
        announce_devices(&fixture, &user).await;
        tokio::time::sleep(Duration::from_secs(3)).await;
        let asked: FlowOutcome = second
            .ask(|done| Command::RequestOwnVerification { done })
            .await;
        at_second = asked.expect("the first device is asked again");
    }
    let at_first = first
        .step_within("the request at the first device", TO_DEVICE_STEP, |s| {
            matches!(s, VerificationStep::Requested { own_user: true })
        })
        .await;
    first
        .flow_command(|done| Command::AcceptVerification {
            flow: at_first,
            done,
        })
        .await;
    second
        .step_within("the request to be accepted", TO_DEVICE_STEP, |s| {
            matches!(s, VerificationStep::Ready)
        })
        .await;
    second
        .flow_command(|done| Command::StartSas {
            flow: at_second,
            done,
        })
        .await;
    first
        .step_within("the SAS at the first device", TO_DEVICE_STEP, |s| {
            matches!(s, VerificationStep::SasStarted)
        })
        .await;
    first
        .flow_command(|done| Command::AcceptSas {
            flow: at_first,
            done,
        })
        .await;
    let mut compared = Vec::new();
    for (account, flow) in [(&mut first, at_first), (&mut second, at_second)] {
        account
            .step_within("the emoji", TO_DEVICE_STEP, |s| {
                matches!(s, VerificationStep::Emoji(_))
            })
            .await;
        let shown: Vec<String> = account
            .steps
            .iter()
            .find_map(|(f, s)| match s {
                VerificationStep::Emoji(e) if *f == flow => {
                    Some(e.iter().map(|e| e.symbol.clone()).collect())
                }
                _ => None,
            })
            .expect("the flow's emoji");
        compared.push(shown);
        account.confirm(flow).await;
    }
    assert_eq!(compared.first().map(Vec::len), Some(7), "seven emoji");
    assert_eq!(compared.first(), compared.last(), "the same on both");
    second
        .until_within(
            "the second device to be cross-signed",
            TO_DEVICE_STEP,
            |a| a.device == Some(DeviceStatus::Verified),
        )
        .await;
    assert!(second.vouches(&user).await, "the comparison speaks for it");
    let room = second.room("own-verify-room").await;
    second.open(room);
    second
        .until_within(
            "the old messages to decrypt on the second device",
            TO_DEVICE_STEP,
            |a| bodies.iter().all(|b| a.shows(b)),
        )
        .await;
}

/// The identity reset (D390) on a device with neither another device to ask
/// nor the recovery key. The server asks for the password: a wrong one and a
/// cancel leave the account as it was, so the old recovery key still
/// recovers another device. With the right one the reset goes on to its end:
/// the device is verified by the new identity, which the other devices are
/// not; a new recovery key comes; and only that one recovers a device then.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_reset_gives_a_new_identity_and_deletes_nothing_before_it() {
    let fixture = fixture();
    let user = new_user(&fixture, "reset").await;
    let hs = &fixture.homeserver;
    let mut first = Account::login(hs, &user, "reset-1", BackupDownload::Once).await;
    let old: Result<RecoveryKey, CryptoError> =
        first.ask(|done| Command::EnableRecovery { done }).await;
    let old = old.expect("recovery is set up");

    let mut lost = Account::login(hs, &user, "reset-2", BackupDownload::Once).await;
    lost.until("the new device reported unverified", |a| {
        a.device == Some(DeviceStatus::Unverified)
    })
    .await;
    lost.reset_move(ResetMove::Confirm).await;
    lost.reset_until(ResetStage::Password, None).await;
    let recovering = lost.recover(&old).await;
    assert!(
        matches!(recovering, Err(CryptoError::Resetting)),
        "recovery waits for the reset to end"
    );
    lost.reset_move(ResetMove::password("not the password".to_owned()))
        .await;
    lost.reset_until(ResetStage::Password, Some(Said::WrongPassword))
        .await;
    lost.reset_move(ResetMove::Cancel).await;
    let cancelled = Said::Ended(Outcome::Unchanged(Cause::Cancelled));
    lost.reset_until(ResetStage::Idle, Some(cancelled)).await;

    let mut third = Account::login(hs, &user, "reset-3", BackupDownload::Once).await;
    third
        .recover(&old)
        .await
        .expect("the old key still recovers: nothing was deleted");

    lost.reset_move(ResetMove::Confirm).await;
    lost.reset_until(ResetStage::Password, None).await;
    lost.reset_move(ResetMove::password(user.password.clone()))
        .await;
    let finished = Said::Ended(Outcome::Finished);
    lost.reset_until(ResetStage::Idle, Some(finished)).await;
    lost.until("a new recovery key", |a| a.new_key.is_some())
        .await;
    lost.until_within("the device to be verified", TO_DEVICE_STEP, |a| {
        a.device == Some(DeviceStatus::Verified)
    })
    .await;
    first
        .until_within(
            "the first device to lose its standing",
            TO_DEVICE_STEP,
            |a| a.device == Some(DeviceStatus::Unverified),
        )
        .await;

    let new = lost.new_key.take().expect("the new recovery key");
    let mut fourth = Account::login(hs, &user, "reset-4", BackupDownload::Once).await;
    fourth
        .recover(&old)
        .await
        .expect_err("the old key opens nothing any more");
    fourth
        .recover(&new)
        .await
        .expect("the new key recovers a device");
    // Some of these runs meet B336, and the account then asks again.
    fourth
        .until_within("the recovered device, verified", TO_DEVICE_STEP, |a| {
            a.device == Some(DeviceStatus::Verified)
        })
        .await;
}

/// The path matrix-sdk asks for users' keys at.
const KEYS_QUERY: &str = "/_matrix/client/v3/keys/query";

/// The path both of an account's syncs go to.
const SYNC: &str = "/_matrix/client/unstable/org.matrix.simplified_msc3575/sync";

/// The path it uploads signatures of devices and identities at.
const SIGNATURES: &str = "/_matrix/client/v3/keys/signatures/upload";

/// Logs a second device of the user's in through `relay`, waits until the
/// homeserver has its keys, and leaves the relay holding an answer from then:
/// it names both devices, and no signature on the new one. The relay asks for
/// it itself: the accounts nearly always ask once the new keys are there, but
/// one run of the suite waited for that in vain.
async fn login_unsigned(relay: &Relay, user: &User, name: &str) -> Account {
    relay.fail(Fault::Keep, "POST", KEYS_QUERY);
    let account = Account::login(relay.url(), user, name, BackupDownload::Once).await;
    let both = |answer: String| answer.matches("\"device_id\":").count() == 2;
    tokio::time::timeout(STEP, async {
        while !relay.kept().is_some_and(both) {
            tokio::time::sleep(Duration::from_millis(200)).await;
            relay.keep_again().await;
        }
    })
    .await
    .expect("an answer names both devices");
    relay.relay_all();
    account
}

/// A device whose keys reach the homeserver after an account that starts has
/// asked for its user's keys, and before its first sync is answered, is in
/// neither answer (B457). The account asks once more after it came online
/// (D396, IR-25), so that device can ask to verify it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_device_added_while_an_account_starts_is_known() {
    let fixture = fixture();
    let relay = Relay::start(upstream(&fixture))
        .await
        .expect("the relay starts");
    let user = new_user(&fixture, "between").await;
    relay.fail(Fault::Detain, "POST", SYNC);
    let mut kyubi = Account::login(relay.url(), &user, "between", BackupDownload::Once).await;
    // The account asks beside its first sync; the count stands still once
    // all it asks for then has been asked.
    let asked = tokio::time::timeout(STEP, async {
        let mut before = 0;
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let now = relay.count("POST", KEYS_QUERY);
            if now > 0 && now == before {
                return now;
            }
            before = now;
        }
    })
    .await
    .expect("the account asks for its user's keys");

    let peer = Peer::login(&fixture.homeserver, &user.localpart, &user.password, None)
        .await
        .expect("the other device logs in");
    let device = other_device(&peer, &user).await;
    assert_eq!(
        relay.count("POST", KEYS_QUERY),
        asked,
        "the account has not asked since the other device came"
    );
    relay.relay_all();
    tokio::time::sleep(Duration::from_secs(8)).await;
    let _request = device
        .request_verification()
        .await
        .expect("the other device asks to verify the account's");
    assert!(
        kyubi.was_asked().await,
        "the account knows the device that asks"
    );
}

/// A device that has read as verified turns unverified when an answer to an
/// older key query is handled last (B336). The account holds its
/// self-signing key, so it asks for its own keys again (D393, IR-20).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_device_that_an_old_answer_made_unverified_heals() {
    let fixture = fixture();
    let relay = Relay::start(upstream(&fixture))
        .await
        .expect("the relay starts");
    let user = new_user(&fixture, "stale").await;
    let hs = &fixture.homeserver;
    let mut first = Account::login(relay.url(), &user, "stale-1", BackupDownload::Once).await;
    let key: Result<RecoveryKey, CryptoError> =
        first.ask(|done| Command::EnableRecovery { done }).await;
    let key = key.expect("recovery is set up");

    let mut second = login_unsigned(&relay, &user, "stale-2").await;
    second.recover(&key).await.expect("the key recovers");
    second
        .until("the recovered device, verified", |a| {
            a.device == Some(DeviceStatus::Verified)
        })
        .await;

    // Another device's keys make the second ask, and it gets the answer from
    // before it was signed, also when it asks about them once more.
    relay.fail(Fault::Repeat, "POST", KEYS_QUERY);
    let _third = Account::login(hs, &user, "stale-3", BackupDownload::Once).await;
    second
        .until_within("the old answer to count", TO_DEVICE_STEP, |a| {
            a.device == Some(DeviceStatus::Unverified)
        })
        .await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    relay.relay_all();
    second
        .until("the device to be verified again", |a| {
            a.device == Some(DeviceStatus::Verified)
        })
        .await;
}

/// A recovery that imports the private keys and cannot store the device's
/// signature leaves the device unsigned on the server too (B336). It holds
/// the self-signing key, so it signs itself when it asks again (D393).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_device_whose_signature_was_lost_signs_itself() {
    let fixture = fixture();
    let relay = Relay::start(upstream(&fixture))
        .await
        .expect("the relay starts");
    let user = new_user(&fixture, "unsigned").await;
    let mut first = Account::login(relay.url(), &user, "unsigned-1", BackupDownload::Once).await;
    let key: Result<RecoveryKey, CryptoError> =
        first.ask(|done| Command::EnableRecovery { done }).await;
    let key = key.expect("recovery is set up");

    let mut second = login_unsigned(&relay, &user, "unsigned-2").await;
    relay.fail(Fault::Refuse, "POST", SIGNATURES);
    let _failed = second
        .recover(&key)
        .await
        .expect_err("the signature is refused");
    assert_eq!(relay.refused(), 1, "one signature was refused");
    relay.relay_all();
    second
        .until("the device to be verified", |a| {
            a.device == Some(DeviceStatus::Verified)
        })
        .await;
}

/// A reset that begins while the account's request for its own keys is out
/// ends that request first (IR-23). Its answer is from before the server took
/// the new keys; handled after that, it would have the SDK throw them away
/// (B333).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_reset_ends_the_request_for_the_own_keys() {
    let fixture = fixture();
    let relay = Relay::start(upstream(&fixture))
        .await
        .expect("the relay starts");
    let user = new_user(&fixture, "beside").await;
    let mut first = Account::login(relay.url(), &user, "beside-1", BackupDownload::Once).await;
    let key: Result<RecoveryKey, CryptoError> =
        first.ask(|done| Command::EnableRecovery { done }).await;
    let key = key.expect("recovery is set up");
    let mut second = login_unsigned(&relay, &user, "beside-2").await;
    // Past the question of its start (D396), which is not the one meant here.
    tokio::time::sleep(Duration::from_secs(8)).await;
    relay.fail(Fault::Refuse, "POST", SIGNATURES);
    let _failed = second
        .recover(&key)
        .await
        .expect_err("the signature is refused");

    // The device holds its key and is unsigned: it asks after 5 s, when
    // nothing else asks any more.
    relay.relay_all();
    tokio::time::sleep(Duration::from_secs(3)).await;
    relay.fail(Fault::LateOnce, "POST", KEYS_QUERY);
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(relay.late(), "the request is out");
    second.reset_move(ResetMove::Confirm).await;
    second.reset_until(ResetStage::Password, None).await;
    second
        .reset_move(ResetMove::password(user.password.clone()))
        .await;
    let finished = Said::Ended(Outcome::Finished);
    second.reset_until(ResetStage::Idle, Some(finished)).await;
    second
        .until("the device to be verified", |a| {
            a.device == Some(DeviceStatus::Verified)
        })
        .await;
    // The old answer comes now, if anything still waits for it.
    relay.relay_all();
    tokio::time::sleep(Duration::from_secs(2)).await;
    let renewed: Result<RecoveryKey, CryptoError> =
        second.ask(|done| Command::RenewRecoveryKey { done }).await;
    let _key = renewed.expect("the account still holds its private keys");
    // Sync rested for the reset, so the account is online anew: the question
    // that was dropped is asked again (D396).
    let before = relay.count("POST", KEYS_QUERY);
    tokio::time::timeout(Duration::from_secs(15), async {
        while relay.count("POST", KEYS_QUERY) == before {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the account asks after the reset");
}

/// A reset whose steps fail after the server took the new keys (IR-6,
/// IR-16): the old backup's deletion is refused, and then the answer to the
/// new backup is lost, so that it is on the server and nobody holds its key.
/// Each time the reset stops and the retry goes on from there; the lost
/// backup is deleted before another is made.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_reset_that_stops_goes_on_where_it_stopped() {
    const VERSION: &str = "/_matrix/client/v3/room_keys/version";
    let fixture = fixture();
    let relay = Relay::start(upstream(&fixture))
        .await
        .expect("the relay starts");
    let user = new_user(&fixture, "reset-stop").await;
    let hs = &fixture.homeserver;
    let mut first = Account::login(hs, &user, "stop-1", BackupDownload::Once).await;
    let old: Result<RecoveryKey, CryptoError> =
        first.ask(|done| Command::EnableRecovery { done }).await;
    old.expect("recovery is set up");

    let mut lost = Account::login(relay.url(), &user, "stop-2", BackupDownload::Once).await;
    relay.fail(Fault::Refuse, "DELETE", VERSION);
    lost.reset_move(ResetMove::Confirm).await;
    lost.reset_until(ResetStage::Password, None).await;
    lost.reset_move(ResetMove::password(user.password.clone()))
        .await;
    let at_deletion = ResetStage::Stopped {
        at: ResetStep::DeleteBackup,
    };
    lost.reset_until(at_deletion, None).await;
    assert!(relay.refused() >= 1, "the deletion was refused");
    let recovery: Result<RecoveryKey, CryptoError> =
        lost.ask(|done| Command::EnableRecovery { done }).await;
    assert!(
        matches!(recovery, Err(CryptoError::Resetting)),
        "a stopped reset is finished first"
    );

    relay.fail(Fault::LoseAnswer, "POST", VERSION);
    lost.reset_move(ResetMove::Retry).await;
    let at_recovery = ResetStage::Stopped {
        at: ResetStep::SetUpRecovery,
    };
    lost.reset_until(at_recovery, None).await;
    // Whatever the SDK says of recovery by now, nobody holds the new key.
    let (done, answer) = oneshot::channel();
    lost.handle
        .command(Command::ReadKeyLoss { done })
        .expect("the actor runs");
    let facts = answer.await.expect("the actor answers");
    assert_eq!(facts.recovery_set_up, Some(false));
    relay.relay_all();
    lost.reset_move(ResetMove::Retry).await;
    lost.reset_until(at_deletion, None).await;
    assert!(lost.new_key.is_none(), "no key before the end");
    lost.reset_move(ResetMove::Retry).await;
    let finished = Said::Ended(Outcome::Finished);
    lost.reset_until(ResetStage::Idle, Some(finished)).await;
    lost.until("a new recovery key", |a| a.new_key.is_some())
        .await;
}

/// A new recovery key without a reset: only a device on which recovery is
/// enabled makes one; the old key then opens nothing, and the new one
/// recovers a device, which reads the messages backed up before it was made.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_new_recovery_key_takes_the_old_ones_place() {
    let fixture = fixture();
    let user = new_user(&fixture, "renew").await;
    let hs = &fixture.homeserver;
    let mut first = Account::login(hs, &user, "renew-1", BackupDownload::Once).await;
    let body = format!("backed up under the first key {}", fixture.run_id);
    let (_creator, _room_id, _room) =
        room_with_history(&fixture, &mut first, &user, "renew-room", &[&body]).await;
    let none: Result<RecoveryKey, CryptoError> =
        first.ask(|done| Command::RenewRecoveryKey { done }).await;
    assert!(
        matches!(none, Err(CryptoError::NoRecovery)),
        "there is no key to replace yet"
    );
    let old: Result<RecoveryKey, CryptoError> =
        first.ask(|done| Command::EnableRecovery { done }).await;
    let old = old.expect("recovery is set up");
    let new: Result<RecoveryKey, CryptoError> =
        first.ask(|done| Command::RenewRecoveryKey { done }).await;
    let new = new.expect("a new key is made");

    let mut second = Account::login(hs, &user, "renew-2", BackupDownload::Once).await;
    second
        .recover(&old)
        .await
        .expect_err("the old key opens nothing any more");
    second
        .recover(&new)
        .await
        .expect("the new key recovers the device");
    let room = second.room("renew-room").await;
    second.open(room);
    second
        .until("the backed-up message to decrypt", |a| a.shows(&body))
        .await;
}

/// MSC4268: a kyubi account invites another kyubi account into an encrypted
/// room with history shared on invite and a reason, which the invitee is
/// shown (D463); the invitee joins through its own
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
            reason: Reason::given("for the plans"),
            own: None,
            done,
        })
        .await;
    invited.expect("the invite with history shared is sent, and its reason after it");

    let at_invitee = invitee.room("history-room").await;
    // The SDK's invitation comes without the reason, and the one that
    // replaces it brings it.
    let mut why = None;
    for _ in 0..50 {
        let (done, read) = oneshot::channel();
        let command = Command::ReadInvitation {
            room: at_invitee,
            done,
        };
        invitee.handle.command(command).expect("the actor runs");
        why = read
            .await
            .expect("the actor answers")
            .and_then(|i| i.reason);
        if why.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert_eq!(
        why.as_ref().map(|why| why.text.as_str()),
        Some("for the plans")
    );
    invitee.join(at_invitee).await;
    invitee.open(at_invitee);
    // The join imports the history keys only if the inviter's to-device
    // bundle has already arrived. Otherwise matrix-sdk 0.20.0's
    // `BundleReceiverTask` imports them when the bundle comes down sync
    // (`Client::finish_join_room`, `encryption/tasks.rs`), so the wait is
    // a to-device one.
    invitee
        .until_within(
            "the history to decrypt for the invitee",
            TO_DEVICE_STEP,
            |k| bodies.iter().all(|b| k.shows(b)),
        )
        .await;
    // MSC4268 has a client say whose word that is (B1240).
    let by = Some(a.user_id.to_string());
    assert_eq!(sharers(&invitee, at_invitee, &bodies), [by.clone(), by]);
}

/// The rows of the older messages `bodies` that `a` shows in `room`, each as
/// the user ID and name of who shared its key.
fn sharers(a: &Account, room: RoomKey, bodies: &[String]) -> Vec<Option<String>> {
    let shared = |body: &String| {
        let source = a.row_of(room, body)?.source.as_ref()?;
        let shared = source.shared.as_ref()?;
        Some(shared.by.user_id().to_owned())
    };
    bodies.iter().map(shared).collect()
}

/// D1100 to D1102, in the case the design starts from: a room of a space
/// that its members join by themselves. Whoever joined can read nothing said
/// before; another member shares the keys, nothing is fetched until the user
/// says so, and each message then says who shared its key.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_member_shares_history_with_somebody_who_joined_through_the_space() {
    let fixture = fixture();
    let a = new_user(&fixture, "keys-a").await;
    let b = new_user(&fixture, "keys-b").await;
    let how = || How {
        shares_history: true,
        ..How::default()
    };
    let mut sharer = Account::login_with(&fixture.homeserver, &a, "keys-a", how()).await;
    let mut joiner = Account::login_with(&fixture.homeserver, &b, "keys-b", how()).await;
    let creator = new_user(&fixture, "keys-space").await;
    let peer = Peer::login(
        &fixture.homeserver,
        &creator.localpart,
        &creator.password,
        None,
    )
    .await
    .expect("the creator logs in");
    let both = [a.user_id.clone(), b.user_id.clone()];
    let space = peer
        .create_space("keys-space", &both, &[])
        .await
        .expect("the creator makes a space");
    let room_id = peer
        .create_space_members_room("keys-room", &space)
        .await
        .expect("the creator makes a room for its members");

    let at_sharer = joined_through_the_space(&mut sharer, &room_id).await;
    let bodies = [
        format!("before one {}", fixture.run_id),
        format!("before two {}", fixture.run_id),
    ];
    for body in &bodies {
        sharer.send(at_sharer, body).await;
    }
    let at_joiner = joined_through_the_space(&mut joiner, &room_id).await;
    joiner
        .until("the older messages, which it cannot read", |k| {
            let rows = k.rows.get(&at_joiner);
            let hidden = |r: &&TimelineRow| matches!(r.content, RowContent::Undecryptable);
            rows.is_some_and(|rows| rows.iter().filter(hidden).count() == bodies.len())
        })
        .await;

    let deadline = tokio::time::Instant::now() + STEP;
    let person = loop {
        let members = sharer
            .ask(|done| {
                Command::Members(MembersCommand::Everybody {
                    room: at_sharer,
                    done,
                })
            })
            .await;
        let found = members
            .into_iter()
            .flatten()
            .find(|m| m.user_id == b.user_id && m.membership == Membership::Joined);
        if let Some(member) = found {
            break member.user;
        }
        assert!(tokio::time::Instant::now() < deadline, "the joiner is seen");
        tokio::time::sleep(Duration::from_millis(250)).await;
    };
    let share = |yes| {
        move |done| {
            Command::ShareHistory(HistoryCommand::Share {
                room: at_sharer,
                user: person,
                yes,
                done,
            })
        }
    };
    let first: ShareOutcome = sharer.ask(share(ShareYes::NotAsked)).await;
    let Ok(ShareEnd::Ask(mentions)) = first else {
        unreachable!("the user is asked first: {first:?}");
    };
    let sent = sharer.ask(share(ShareYes::Answered(mentions))).await;
    assert!(
        matches!(sent, Ok(ShareEnd::Sent { devices: 1, sessions }) if sessions >= 1),
        "{sent:?}"
    );

    joiner
        .until_within("the offer", TO_DEVICE_STEP, |k| {
            k.offers.get(&at_joiner).is_some_and(|o| !o.is_empty())
        })
        .await;
    let offer = joiner.offers[&at_joiner][0].clone();
    assert_eq!(offer.user_id, a.user_id.as_str());
    assert!(!joiner.shows(&bodies[0]), "nothing is fetched unasked");
    let shown_as = offer.known_as.expect("it can be approved");
    let taken: TakeOutcome = joiner
        .ask(|done| {
            Command::ShareHistory(HistoryCommand::Take {
                key: offer.key,
                shown_as,
                done,
            })
        })
        .await;
    assert!(
        matches!(taken, Ok(Taken::Here { sessions }) if sessions >= 1),
        "{taken:?}"
    );
    joiner
        .until("the older messages to decrypt", |k| {
            bodies.iter().all(|b| k.shows(b)) && k.offers[&at_joiner].is_empty()
        })
        .await;
    let by = Some(a.user_id.to_string());
    assert_eq!(
        sharers(&joiner, at_joiner, &bodies),
        [by.clone(), by],
        "each says who shared its key"
    );
    assert_eq!(sharers(&sharer, at_sharer, &bodies), [None, None]);
}

/// Has `account` accept the invitation to `keys-space` and then join
/// `room_id` by itself, which that space's members may, and opens it.
async fn joined_through_the_space(account: &mut Account, room_id: &OwnedRoomId) -> RoomKey {
    let space = account.room("keys-space").await;
    account.join(space).await;
    joined_by_link(account, room_id, "keys-room").await
}

/// Has `account` join `room_id`, which has the name `name`, by its address,
/// and opens it as the user does.
async fn joined_by_link(account: &mut Account, room_id: &OwnedRoomId, name: &str) -> RoomKey {
    let server = room_id.server_name().map_or("localhost", |s| s.as_str());
    let link = format!("https://matrix.to/#/{room_id}?via={server}");
    let opened: LinkOutcome = account
        .ask(|done| {
            Command::Links(LinkCommand::Open {
                href: link,
                confirmed: true,
                reason: None,
                own: None,
                done,
            })
        })
        .await;
    opened.expect("a member of the space joins the room");
    let room = account.room(name).await;
    account.open(room);
    account
        .handle
        .command(Command::ShareHistory(HistoryCommand::Visited { room }))
        .expect("the actor takes commands");
    room
}

/// D1104 to D1107: an invitation to a space takes the older messages of the
/// two rooms ticked on it along. Whoever accepts it reads both after joining
/// them, without a question. A message that somebody wrote in between is
/// missing, the inviter's room says so, and sharing from there closes the
/// gap.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_space_invitation_shares_the_history_of_its_rooms() {
    let fixture = fixture();
    let a = new_user(&fixture, "ahead-a").await;
    let b = new_user(&fixture, "ahead-b").await;
    let how = || How {
        shares_history: true,
        ..How::default()
    };
    let mut inviter = Account::login_with(&fixture.homeserver, &a, "ahead-a", how()).await;
    let mut invited = Account::login_with(&fixture.homeserver, &b, "ahead-b", how()).await;
    let creator = new_user(&fixture, "ahead-space").await;
    let peer = Peer::login(
        &fixture.homeserver,
        &creator.localpart,
        &creator.password,
        None,
    )
    .await
    .expect("the creator logs in");
    let space_id = peer
        .create_space("keys-space", std::slice::from_ref(&a.user_id), &[])
        .await
        .expect("the creator makes a space");
    let names = ["ahead-one", "ahead-two"];
    let mut ids = Vec::new();
    for name in names {
        let room = peer
            .create_space_members_room(name, &space_id)
            .await
            .expect("the creator makes a room for its members");
        peer.add_child(&space_id, &room)
            .await
            .expect("the space lists the room");
        ids.push(room);
    }
    let space = inviter.room("keys-space").await;
    inviter.join(space).await;
    let bodies = names.map(|name| format!("before in {name} {}", fixture.run_id));
    let mut rooms = Vec::new();
    for (at, name) in names.into_iter().enumerate() {
        let room = joined_by_link(&mut inviter, &ids[at], name).await;
        inviter.send(room, &bodies[at]).await;
        rooms.push(room);
    }

    let person = inviter
        .ask(|done| {
            Command::Moderation(ModerationCommand::Person {
                id: b.user_id.to_string(),
                done,
            })
        })
        .await
        .expect("it is a user ID");
    let deadline = tokio::time::Instant::now() + STEP;
    let plan = loop {
        let plans: Vec<AheadPlan> = inviter
            .ask(|done| {
                Command::ShareHistory(HistoryCommand::AheadRooms {
                    spaces: vec![space],
                    people: vec![person],
                    done,
                })
            })
            .await;
        let whole = |p: &AheadPlan| p.rooms.len() == 2 && p.people[0].1.is_some();
        if let Some(plan) = plans.into_iter().find(whole) {
            break plan;
        }
        assert!(tokio::time::Instant::now() < deadline, "both rooms can go");
        tokio::time::sleep(Duration::from_millis(250)).await;
    };
    let (_stopper, stop) = stopper();
    let (answers, mut answered) = mpsc::unbounded_channel();
    inviter
        .handle
        .command(Command::Moderation(ModerationCommand::Act {
            batch: Batch {
                act: Act::Invite,
                pairs: vec![moderation::Pair {
                    room: space,
                    user: person,
                    agreed: None,
                    own: None,
                }],
                reason: None,
                answers: false,
                pattern: false,
                yes: false,
                unshared: false,
                ahead: vec![Arc::new(AheadChoice {
                    space,
                    rooms: plan.rooms.iter().map(|room| (*room, true)).collect(),
                    after_join: AfterJoin::Ask,
                    people: vec![(person, plan.people[0].1.expect("it is known"))],
                })],
            },
            stop,
            answers,
        }))
        .expect("the actor takes commands");
    assert_eq!(answered.recv().await, Some((0, Answer::Done)));
    inviter
        .until("the rooms to go", |k| !k.ahead.is_empty())
        .await;
    let mut run = inviter.ahead.remove(0);
    for at in 0..2 {
        let step = tokio::time::timeout(STEP, run.steps.recv())
            .await
            .expect("a room goes in time");
        assert_eq!(step, Some((at, AheadStep::Shared(1))));
    }

    // What the creator writes now has a key that nobody shared.
    let between = format!("in between {}", fixture.run_id);
    peer.send_text(&ids[0], &between)
        .await
        .expect("the creator writes");
    inviter
        .until("the creator's message", |k| k.shows(&between))
        .await;

    let at_invited = invited.room("keys-space").await;
    invited.join(at_invited).await;
    let first = joined_by_link(&mut invited, &ids[0], names[0]).await;
    invited
        .until_within("the first room to be read", TO_DEVICE_STEP, |k| {
            k.shows(&bodies[0])
        })
        .await;
    let second = joined_by_link(&mut invited, &ids[1], names[1]).await;
    invited
        .until_within("the second room to be read", TO_DEVICE_STEP, |k| {
            k.shows(&bodies[1])
        })
        .await;
    let asked = |k: &Account, room| k.offers.get(&room).is_some_and(|o| !o.is_empty());
    assert!(!asked(&invited, first) && !asked(&invited, second));
    let by = Some(a.user_id.to_string());
    assert_eq!(sharers(&invited, first, &bodies[..1]), [by]);
    assert!(!invited.shows(&between), "that key was not shared");

    inviter
        .until("the room to say who lacks keys", |k| {
            k.lacking.get(&rooms[0]).is_some_and(|l| !l.is_empty())
        })
        .await;
    let lacking = &inviter.lacking[&rooms[0]];
    assert_eq!(lacking.len(), 1);
    assert_eq!((lacking[0].user, lacking[0].sessions), (person, 1));
    assert!(lacking[0].last_ms.is_some());
    let share = |yes| {
        let room = rooms[0];
        move |done| {
            Command::ShareHistory(HistoryCommand::Share {
                room,
                user: person,
                yes,
                done,
            })
        }
    };
    let Ok(ShareEnd::Ask(mentions)) = inviter.ask(share(ShareYes::NotAsked)).await else {
        unreachable!("a share by hand asks");
    };
    let sent: ShareOutcome = inviter.ask(share(ShareYes::Answered(mentions))).await;
    assert!(matches!(sent, Ok(ShareEnd::Sent { .. })), "{sent:?}");
    inviter
        .until("nobody to lack keys", |k| k.lacking[&rooms[0]].is_empty())
        .await;
    invited
        .until_within("the message in between", TO_DEVICE_STEP, |k| {
            k.shows(&between)
        })
        .await;
    assert!(
        inviter.lacking.get(&rooms[1]).is_none_or(Vec::is_empty),
        "the second room lacks nothing"
    );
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
            reason: None,
            own: None,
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
    // A to-device wait, as in `msc4268_invite_shares_history_with_the_invitee`:
    // the bundle may come down sync after the join. CI run 49177882196 timed
    // out here after STEP once; its rerun passed.
    invitee
        .until_within(
            "the retried invite's history to decrypt",
            TO_DEVICE_STEP,
            |k| k.shows(&body),
        )
        .await;
    let done_again: CryptoOutcome = inviter
        .ask(|done| Command::RetryInvite { invite, done })
        .await;
    assert!(
        matches!(done_again, Err(CryptoError::UnknownInvite)),
        "a sent invite is forgotten"
    );
    let plain_again: CryptoOutcome = inviter
        .ask(|done| Command::InviteWithoutHistory { invite, done })
        .await;
    assert!(
        matches!(plain_again, Err(CryptoError::UnknownInvite)),
        "a sent invite cannot be sent again without history"
    );
    let never = InviteKey(u64::MAX);
    let unknown: CryptoOutcome = inviter
        .ask(|done| Command::InviteWithoutHistory {
            invite: never,
            done,
        })
        .await;
    assert!(
        matches!(unknown, Err(CryptoError::UnknownInvite)),
        "a key that names no failed invite sends nothing"
    );

    // A second failure, sent without history: the invite reaches the peer
    // with no bundle upload, and the peer gets no keys for the history.
    relay.refuse_uploads(true);
    let refused_before = relay.refused();
    let failed: CryptoOutcome = inviter
        .ask(|done| Command::Invite {
            room,
            user: Invitee(c.user_id.clone()),
            reason: None,
            own: None,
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

/// An invite into a room the account does not know is refused before the
/// core sees it: the answer is `UnknownRoom`, no failure is reported, and
/// nothing is kept for a retry or an invite without history, under the key
/// the invite would have taken or any other.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn invite_into_an_unknown_room_keeps_nothing() {
    let fixture = fixture();
    let a = new_user(&fixture, "nowhere-a").await;
    let b = new_user(&fixture, "nowhere-b").await;
    let mut inviter =
        Account::login(&fixture.homeserver, &a, "nowhere-a", BackupDownload::Once).await;
    let refused: CryptoOutcome = inviter
        .ask(|done| Command::Invite {
            room: RoomKey(u64::MAX),
            user: Invitee(b.user_id.clone()),
            reason: None,
            own: None,
            done,
        })
        .await;
    assert!(
        matches!(refused, Err(CryptoError::UnknownRoom)),
        "an invite into a room the account does not know is refused"
    );
    // The key the core would have given the invite is the first, and an
    // arbitrary one names nothing either.
    for invite in [InviteKey(0), InviteKey(u64::MAX)] {
        let retried: CryptoOutcome = inviter
            .ask(|done| Command::RetryInvite { invite, done })
            .await;
        assert!(
            matches!(retried, Err(CryptoError::UnknownInvite)),
            "no failed invite is kept to retry"
        );
        let plain: CryptoOutcome = inviter
            .ask(|done| Command::InviteWithoutHistory { invite, done })
            .await;
        assert!(
            matches!(plain, Err(CryptoError::UnknownInvite)),
            "no failed invite is kept to send without history"
        );
    }
    // The actor sends an event before it answers, so everything it sent
    // is already queued.
    inviter.drain();
    assert!(
        inviter.failed_invites.is_empty(),
        "no failed invite is reported"
    );
}

/// The display name `GET /devices` gives the one device of `peer`'s user
/// that is not `peer`'s own: `None` when there is no other device, and
/// `Some(None)` when there is one without a name.
async fn other_device_name(peer: &Peer) -> Option<Option<String>> {
    let own = peer.client().device_id().expect("the peer has a device");
    let others: Vec<_> = peer
        .client()
        .devices()
        .await
        .expect("GET /devices answers")
        .devices
        .into_iter()
        .filter(|d| d.device_id != own)
        .collect();
    assert!(
        others.len() <= 1,
        "the user has one device beside the peer's at most"
    );
    others.into_iter().next().map(|d| d.display_name)
}

/// Renames kyubi's device through its actor, as the account manager's
/// dialog `dialog` does, and returns the answer.
async fn rename_device(
    kyubi: &mut Account,
    dialog: &mut NameDialog,
    name: &str,
    anyway: bool,
) -> kyubi_matrix::account::device::RenameOutcome {
    let ask = dialog
        .ask(name.to_owned(), anyway)
        .expect("the dialog is at its field");
    kyubi
        .ask(|done| {
            Command::RenameDevice(kyubi_matrix::account::device::RenameCommand {
                device: None,
                ask,
                done,
            })
        })
        .await
}

/// The E2EE scenario's device-name steps for a password login
/// ([D23](../../../docs/architecture.md#decision-records)): after the
/// login, `GET /devices` lists kyubi's device with no display name. A
/// rename the actor refuses (a name of spaces alone; a name holding the
/// account's localpart that the user has not confirmed) reaches the server
/// not at all, and one it lets go is what `GET /devices` then shows, byte
/// for byte. A name the user confirmed goes as typed. A name the user takes
/// away leaves none or a blank one, and what kyubi says of it is what the
/// server then has (D545). The warning the dialog
/// shows first is the view tests'; the OAuth steps wait on an OAuth login
/// (Q12).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_password_login_names_no_device_and_a_sent_name_reaches_the_server() {
    use kyubi_core::device_name::RemovalOutcome;
    use kyubi_matrix::account::device::{Avoided, RemoveNameCommand, RenameError, name_dialog};

    let fixture = fixture();
    let user = new_user(&fixture, "rename").await;
    let mut kyubi =
        Account::login(&fixture.homeserver, &user, "rename", BackupDownload::Once).await;
    let reader = Peer::login(&fixture.homeserver, &user.localpart, &user.password, None)
        .await
        .expect("a second device of the user logs in to read the device list");
    assert_eq!(
        other_device_name(&reader).await,
        Some(None),
        "after the password login the server lists kyubi's device with no display name"
    );

    let dialog = |kyubi: &Account| {
        let mut dialog = name_dialog(kyubi.acct);
        assert!(dialog.go_on(), "past the warning");
        dialog
    };
    let mut first = dialog(&kyubi);
    let blank = rename_device(&mut kyubi, &mut first, "  ", false).await;
    assert!(
        matches!(blank, Err(RenameError::Blank)),
        "a name of spaces alone is refused"
    );
    let holds = format!("desk of {}", user.localpart);
    let mut flagging = dialog(&kyubi);
    let flagged = rename_device(&mut kyubi, &mut flagging, &holds, false).await;
    let Err(RenameError::Flagged(flag)) = flagged else {
        panic!("a name holding the localpart is refused until the user confirms it");
    };
    assert_eq!(Avoided::of(&flag), Avoided::Localpart);
    assert!(flagging.flagged(flag), "the dialog shows the flag");
    assert_eq!(
        other_device_name(&reader).await,
        Some(None),
        "neither refused name reached the server"
    );

    let typed = format!("lantern {}", random_tag());
    let mut naming = dialog(&kyubi);
    rename_device(&mut kyubi, &mut naming, &typed, false)
        .await
        .expect("a name that holds nothing it is checked against is sent");
    assert_eq!(
        other_device_name(&reader).await,
        Some(Some(typed)),
        "the server shows the name as typed"
    );
    rename_device(&mut kyubi, &mut flagging, &holds, true)
        .await
        .expect("a flagged name the user confirmed is sent");
    assert_eq!(
        other_device_name(&reader).await,
        Some(Some(holds)),
        "the confirmed name is sent as typed"
    );

    let mut removing = dialog(&kyubi);
    assert!(removing.propose_removal(), "the question is open");
    let ask = removing.confirm_removal().expect("the user says yes");
    let outcome = kyubi
        .ask(|done| {
            Command::RemoveDeviceName(RemoveNameCommand {
                device: None,
                ask,
                done,
            })
        })
        .await;
    let left = match outcome {
        RemovalOutcome::NoName { already: false } => None,
        RemovalOutcome::EmptyName { already: false } => Some(String::new()),
        other => panic!("the name was not taken away: {other:?}"),
    };
    assert_eq!(
        other_device_name(&reader).await,
        Some(left),
        "the server has what kyubi says it has"
    );
    reader.logout().await.expect("the reading device logs out");
}

/// The first steps of "Remove account" against the server
/// ([verification.md §20](../../../docs/verification.md#20-storage-decisions)):
/// `SignOut` on a running actor answers `true` once the server accepted
/// it, and the device is then gone from `GET /devices`; `Stop` is answered
/// once the actor has ended, its events end, and it takes no command after.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn sign_out_ends_the_device_on_the_server_and_stop_ends_the_actor() {
    let fixture = fixture();
    let user = new_user(&fixture, "signout").await;
    let mut kyubi =
        Account::login(&fixture.homeserver, &user, "signout", BackupDownload::Once).await;
    let reader = Peer::login(&fixture.homeserver, &user.localpart, &user.password, None)
        .await
        .expect("a second device of the user logs in to read the device list");
    assert!(
        other_device_name(&reader).await.is_some(),
        "the server lists kyubi's device"
    );

    let signed_out: bool = kyubi.ask(|done| Command::SignOut { done }).await;
    assert!(signed_out, "the server accepted the sign-out");
    assert_eq!(
        other_device_name(&reader).await,
        None,
        "the signed-out device is gone from the server"
    );

    // Not through `ask`: the actor's events end with the stop, perhaps
    // before its answer is read.
    let (done, stopped) = oneshot::channel();
    kyubi
        .handle
        .command(Command::Stop { done })
        .expect("the running actor takes the stop");
    tokio::time::timeout(STEP, stopped)
        .await
        .expect("the stop is answered in time")
        .expect("the stop is answered, not dropped");
    tokio::time::timeout(STEP, async { while kyubi.events.recv().await.is_some() {} })
        .await
        .expect("the stopped actor's events end");
    assert!(
        kyubi.handle.command(Command::Shutdown).is_err(),
        "the stopped actor takes no command"
    );
    reader.logout().await.expect("the reading device logs out");
}

/// The profile the pool tests' accounts share.
const PROFILE: &str = "default";

/// A peer that creates an encrypted room with `shared` history, inviting
/// `invite`, and the room's ID.
async fn pool_room(fixture: &Fixture, name: &str, invite: &[OwnedUserId]) -> (Peer, OwnedRoomId) {
    let creator = new_user(fixture, "creator").await;
    let peer = Peer::login(
        &fixture.homeserver,
        &creator.localpart,
        &creator.password,
        None,
    )
    .await
    .expect("the creator logs in");
    let room = peer
        .create_encrypted_room(name, invite)
        .await
        .expect("the creator makes an encrypted room");
    (peer, room)
}

/// Whether `row` is shown from the pool, decrypted by `by`.
fn shown_by(row: &TimelineRow, by: AcctId) -> bool {
    matches!(row.pool, Some(RowPool::Shown { by: b, .. }) if b == by)
}

/// The local key pool (D46): A and B, two kyubi accounts of one profile.
/// A sends in an encrypted room before B is invited, so B's server serves
/// B the message and B's device never got its key. B's row is shown
/// decrypted by A's client and marked with A as the decrypter. Replying to
/// and reacting to it is refused until confirmed (KS-24). With
/// `security.key_pool.enabled` off the row reverts to undecryptable at once; on
/// again, it is asked again and shown. B confirms its first send of a
/// session: the pool's question comes before that one, so a reply the pool
/// refuses leaves the session unconfirmed (bug B57).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn key_pool_decrypts_for_another_account_of_the_profile() {
    let fixture = fixture();
    let a = new_user(&fixture, "pool-a").await;
    let b = new_user(&fixture, "pool-b").await;
    let pool = KeyPool::new();
    pool.set_enabled(PROFILE, EnabledRead::Value(true));
    let how = |order| How::pooled(&pool, PROFILE, order, ReceiveFrom::CrossSignedOrLegacy);
    let mut first = Account::login_with(&fixture.homeserver, &a, "pool-a", how(0)).await;
    let how_b = How {
        confirm_send: Some("first-in-session"),
        ..how(1)
    };
    let mut second = Account::login_with(&fixture.homeserver, &b, "pool-b", how_b).await;

    let name = format!("pool-{}", random_tag());
    let (peer, room_id) = pool_room(&fixture, &name, std::slice::from_ref(&a.user_id)).await;
    let at_a = first.room(&name).await;
    first.join(at_a).await;
    first.open(at_a);
    // Formatted, so that the test sees the pool pass the formatted body on,
    // which is what hides a spoiler (B440).
    let secret = format!("**pooled** {}", random_tag());
    first.send(at_a, &secret).await;

    // B is invited only now, so A's session was never shared with B.
    peer.invite(&room_id, &b.user_id)
        .await
        .expect("the creator invites B");
    let at_b = second.room(&name).await;
    second.join(at_b).await;
    second.open(at_b);
    let by = first.acct;
    second
        .until("B's row shown from the pool", |s| {
            s.row_of(at_b, &secret).is_some_and(|r| shown_by(r, by))
        })
        .await;
    let shown = second.row_of(at_b, &secret).expect("the row");
    let html = shown.rich_html().expect("the row keeps its formatting");
    assert!(html.contains("<strong>pooled</strong>"));
    let row = shown.key;

    // Acting on a pooled row asks first: unconfirmed, the actor refuses.
    let as_b = second.acct;
    let as_b_confirmed = SendAs {
        confirmed_for: Some(as_b),
        ..SendAs::new(as_b)
    };
    let refused: SendOutcome = second
        .ask(|done| Command::SendReply {
            send_as: as_b_confirmed,
            room: at_b,
            thread: None,
            row,
            target: Target {
                acct: as_b,
                room: at_b,
            },
            body: "unconfirmed".to_owned().into(),
            notify: true,
            confirmed: false,
            done,
        })
        .await;
    assert!(
        matches!(refused, Err(SendError::NeedsConfirmation)),
        "an unconfirmed reply to a pooled row is refused"
    );
    let refused: SendOutcome = second
        .ask(|done| Command::React {
            send_as: SendAs::new(as_b),
            room: at_b,
            thread: None,
            row,
            target: Target {
                acct: as_b,
                room: at_b,
            },
            key: "\u{1f44d}".to_owned(),
            confirmed: false,
            done,
        })
        .await;
    assert!(
        matches!(refused, Err(SendError::NeedsConfirmation)),
        "an unconfirmed reaction to a pooled row is refused"
    );
    // So does deleting it (D250), before its rights are looked at.
    let refused: SendOutcome = second
        .ask(|done| {
            Command::ChangeMessage(ChangeMessage {
                send_as: SendAs::new(as_b),
                target: Target {
                    acct: as_b,
                    room: at_b,
                },
                place: Place {
                    room: at_b,
                    thread: None,
                    row,
                },
                change: Change::Delete {
                    confirmed: false,
                    unsent: false,
                    reason: None,
                },
                done,
            })
        })
        .await;
    assert!(
        matches!(refused, Err(SendError::NeedsConfirmation)),
        "an unconfirmed deletion of a pooled row is refused"
    );
    // Pinning, unpinning and reporting it ask first too (D56, KS-24).
    let refused: PinOutcome = second
        .ask(|done| {
            Command::Pins(PinCommand::Pin {
                room: at_b,
                rows: vec![row],
                confirmed: false,
                done,
            })
        })
        .await;
    assert!(
        matches!(refused, Err(PinError::NeedsConfirmation)),
        "an unconfirmed pin of a pooled row is refused"
    );
    let refused: PinOutcome = second
        .ask(|done| {
            Command::Pins(PinCommand::Unpin {
                room: at_b,
                rows: vec![row],
                confirmed: false,
                done,
            })
        })
        .await;
    assert!(
        matches!(refused, Err(PinError::NeedsConfirmation)),
        "an unconfirmed unpin of a pooled row is refused"
    );
    for subject in [Subject::Event(row), Subject::Sender(row)] {
        let refused: ReportOutcome = second
            .ask(|done| {
                Command::Report(ReportCommand {
                    room: at_b,
                    subject,
                    reason: String::new(),
                    confirmed: false,
                    done,
                })
            })
            .await;
        assert!(
            matches!(refused, Err(ReportError::NeedsConfirmation)),
            "an unconfirmed report by a pooled row is refused"
        );
    }
    // The refused reply carried the send-as confirmation and did not use
    // it up: the session's first send still asks.
    let refused: SendOutcome = second
        .ask(|done| Command::SendReply {
            send_as: SendAs::new(as_b),
            room: at_b,
            thread: None,
            row,
            target: Target {
                acct: as_b,
                room: at_b,
            },
            body: "no account confirmed".into(),
            notify: true,
            confirmed: true,
            done,
        })
        .await;
    assert!(
        matches!(refused, Err(SendError::ConfirmSend)),
        "the session's first send asks which account sends"
    );
    let reply = format!("reply {}", random_tag());
    let sent: SendOutcome = second
        .ask(|done| Command::SendReply {
            send_as: as_b_confirmed,
            room: at_b,
            thread: None,
            row,
            target: Target {
                acct: as_b,
                room: at_b,
            },
            body: reply.clone().into(),
            notify: true,
            confirmed: true,
            done,
        })
        .await;
    sent.expect("a confirmed reply is queued");
    second
        .until("the reply sent", |s| {
            s.row_of(at_b, &reply)
                .is_some_and(|r| matches!(r.send_state, SendState::Sent | SendState::Remote))
        })
        .await;

    // Off: the row reverts at once, its plaintext dropped.
    pool.set_enabled(PROFILE, EnabledRead::Value(false));
    second
        .until("B's row undecryptable again", |s| {
            s.row_by_key(at_b, row)
                .is_some_and(|r| r.content == RowContent::Undecryptable && r.pool.is_none())
        })
        .await;
    // On again: asked again and shown.
    pool.set_enabled(PROFILE, EnabledRead::Value(true));
    second
        .until("B's row shown again", |s| {
            s.row_of(at_b, &secret).is_some_and(|r| shown_by(r, by))
        })
        .await;
}

/// Q10, strict trust for pooled results (KS-22): A on `any-device` and B on
/// `cross-signed`, one profile. A peer whose device no identity signs sends
/// first, then S, a cross-signed kyubi account of another profile; A
/// decrypts both. B hides the first, which A accepted only because A
/// trusts any device, and shows the second, which A reports as an
/// unverified cross-signed identity. S holds the second message's session
/// but is in another profile, so it is never asked.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn key_pool_hides_what_the_requesters_trust_setting_refuses() {
    let fixture = fixture();
    let a = new_user(&fixture, "lax-a").await;
    let b = new_user(&fixture, "strict-b").await;
    let s = new_user(&fixture, "sender-s").await;
    let pool = KeyPool::new();
    pool.set_enabled(PROFILE, EnabledRead::Value(true));
    pool.set_enabled("other", EnabledRead::Value(true));
    let mut first = Account::login_with(
        &fixture.homeserver,
        &a,
        "lax-a",
        How::pooled(&pool, PROFILE, 0, ReceiveFrom::AnyDevice),
    )
    .await;
    let mut second = Account::login_with(
        &fixture.homeserver,
        &b,
        "strict-b",
        How::pooled(&pool, PROFILE, 1, ReceiveFrom::CrossSigned),
    )
    .await;
    let mut sender = Account::login_with(
        &fixture.homeserver,
        &s,
        "sender-s",
        How::pooled(&pool, "other", 2, ReceiveFrom::CrossSignedOrLegacy),
    )
    .await;

    let name = format!("trust-{}", random_tag());
    let (peer, room_id) = pool_room(&fixture, &name, &[a.user_id.clone(), s.user_id.clone()]).await;
    let at_a = first.room(&name).await;
    first.join(at_a).await;
    first.open(at_a);
    let at_s = sender.room(&name).await;
    sender.join(at_s).await;
    sender.open(at_s);
    peer_until(&peer, "A and S joined, as the peer sees them", async || {
        membership_is(&peer, &room_id, &a.user_id, &MembershipState::Join).await
            && membership_is(&peer, &room_id, &s.user_id, &MembershipState::Join).await
    })
    .await;
    let unsigned = format!("from an unsigned device {}", random_tag());
    peer.send_text(&room_id, &unsigned)
        .await
        .expect("the peer sends");
    let signed = format!("from a cross-signed identity {}", random_tag());
    sender.send(at_s, &signed).await;
    first
        .until("A decrypts both", |f| {
            f.row_of(at_a, &unsigned).is_some() && f.row_of(at_a, &signed).is_some()
        })
        .await;

    peer.invite(&room_id, &b.user_id)
        .await
        .expect("the creator invites B");
    let at_b = second.room(&name).await;
    second.join(at_b).await;
    second.open(at_b);
    let by = first.acct;
    second
        .until(
            "B shows the signed sender's message, hides the other",
            |s| {
                let shown = s.row_of(at_b, &signed).is_some_and(|r| shown_by(r, by));
                let hidden = s.rows.get(&at_b).is_some_and(|rows| {
                    rows.iter().any(|r| {
                        r.content == RowContent::Undecryptable
                            && matches!(r.pool, Some(RowPool::Hidden { by: h }) if h == by)
                    })
                });
                shown && hidden
            },
        )
        .await;
    assert!(
        !second.shows(&unsigned),
        "B never shows the unsigned sender's message"
    );
}

/// Q34, re-decryption across the pool (KS-27): S, a kyubi account of
/// another profile, sends before A or B is in the room; B joins later, so
/// its row waits, and A, not in the room, cannot decrypt it. S then invites
/// A with MSC4268 history sharing; A joins and receives the session, and
/// B's open timeline shows the row decrypted by A without being opened
/// again.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn key_pool_asks_again_when_another_account_receives_the_key() {
    let fixture = fixture();
    let a = new_user(&fixture, "late-a").await;
    let b = new_user(&fixture, "wait-b").await;
    let s = new_user(&fixture, "share-s").await;
    let pool = KeyPool::new();
    pool.set_enabled(PROFILE, EnabledRead::Value(true));
    pool.set_enabled("other", EnabledRead::Value(true));
    let mut first = Account::login_with(
        &fixture.homeserver,
        &a,
        "late-a",
        How::pooled(&pool, PROFILE, 0, ReceiveFrom::CrossSignedOrLegacy),
    )
    .await;
    let mut second = Account::login_with(
        &fixture.homeserver,
        &b,
        "wait-b",
        How::pooled(&pool, PROFILE, 1, ReceiveFrom::CrossSignedOrLegacy),
    )
    .await;
    let mut sender = Account::login_with(
        &fixture.homeserver,
        &s,
        "share-s",
        How::pooled(&pool, "other", 2, ReceiveFrom::CrossSignedOrLegacy),
    )
    .await;

    let name = format!("later-{}", random_tag());
    let (peer, room_id) = pool_room(&fixture, &name, std::slice::from_ref(&s.user_id)).await;
    let at_s = sender.room(&name).await;
    sender.join(at_s).await;
    sender.open(at_s);
    let secret = format!("before A or B {}", random_tag());
    sender.send(at_s, &secret).await;

    peer.invite(&room_id, &b.user_id)
        .await
        .expect("the creator invites B");
    let at_b = second.room(&name).await;
    second.join(at_b).await;
    second.open(at_b);
    second
        .until("B's row undecryptable, waiting", |s| {
            s.rows.get(&at_b).is_some_and(|rows| {
                rows.iter()
                    .any(|r| r.content == RowContent::Undecryptable && r.pool.is_none())
            })
        })
        .await;
    let waiting: Vec<RowKey> = second.rows.get(&at_b).map_or_else(Vec::new, |rows| {
        rows.iter()
            .filter(|r| r.content == RowContent::Undecryptable)
            .map(|r| r.key)
            .collect()
    });

    // A gets S's device keys first, as MSC4268 requires of the invitee.
    acquaint(&peer, &mut sender, &s, &mut first, &a).await;
    let invited: CryptoOutcome = sender
        .ask(|done| Command::Invite {
            room: at_s,
            user: Invitee(a.user_id.clone()),
            reason: None,
            own: None,
            done,
        })
        .await;
    invited.expect("S invites A, sharing history");
    let at_a = first.room(&name).await;
    first.join(at_a).await;

    let by = first.acct;
    second
        .until_within("B's waiting row decrypted by A", IN_ROOM_STEP, |s| {
            s.row_of(at_b, &secret).is_some_and(|r| shown_by(r, by))
        })
        .await;
    let row = second.row_of(at_b, &secret).expect("the row").key;
    assert!(
        waiting.contains(&row),
        "the same row that waited, in the timeline opened before"
    );
}

/// A device left behind (TODO.md, "An encrypted send failed after another
/// session left devices behind"). A user's first kyubi login bootstraps the
/// cross-signing identity, and its session is left running and never
/// logged out, as the T1b `kyubi-ctl` session left `kyubi-b`'s. A second
/// login on a fresh data root is a device that identity never signed, and
/// it holds none of the identity's private keys: under
/// `IdentityBasedStrategy` (MSC4153, `security.encryption.send_to`'s default) the
/// SDK refuses to encrypt from it (`SendingFromUnverifiedDevice`). The
/// account says its device is unverified, and the row says why it was not
/// sent, while the first device sends in the same room.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_second_device_that_is_not_verified_says_why_its_send_fails() {
    let fixture = fixture();
    let user = new_user(&fixture, "leftover").await;
    let mut first = Account::login(
        &fixture.homeserver,
        &user,
        "leftover-1",
        BackupDownload::Once,
    )
    .await;
    let name = format!("leftover-{}", random_tag());
    let (_peer, _room_id, _at_first) = room_with_history(
        &fixture,
        &mut first,
        &user,
        &name,
        &["from the first device"],
    )
    .await;

    let mut second = Account::login(
        &fixture.homeserver,
        &user,
        "leftover-2",
        BackupDownload::Once,
    )
    .await;
    second
        .until("the second device reported unverified", |a| {
            a.device == Some(DeviceStatus::Unverified)
        })
        .await;
    let room = second.room(&name).await;
    second.open(room);
    let body = format!("from the second device {}", random_tag());
    let (done, queued) = oneshot::channel();
    second
        .handle
        .command(Command::SendText {
            send_as: SendAs::new(second.acct),
            room,
            body: body.clone().into(),
            done,
        })
        .expect("the actor takes commands");
    queued
        .await
        .expect("the actor answers")
        .expect("the message is queued");
    second
        .until("the send to fail, saying why", |a| {
            a.row_of(room, &body)
                .is_some_and(|r| r.send_state == SendState::Failed(SendFailure::UnverifiedDevice))
        })
        .await;
    // The first device, which the identity signed, still sends there.
    let at_first = first.room(&name).await;
    first.send(at_first, "the first device still sends").await;
}

/// The local key pool in a thread panel (D46): A starts a thread and
/// replies in it in an encrypted room before B is invited, so B's device
/// has no key for either. B opens the thread from the root's row, and its
/// thread timeline shows the reply decrypted by A's client, marked with A
/// as the decrypter, as B's room timeline does.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn key_pool_decrypts_a_thread_for_another_account() {
    let fixture = fixture();
    let a = new_user(&fixture, "tpool-a").await;
    let b = new_user(&fixture, "tpool-b").await;
    let pool = KeyPool::new();
    pool.set_enabled(PROFILE, EnabledRead::Value(true));
    let how = |order| How::pooled(&pool, PROFILE, order, ReceiveFrom::CrossSignedOrLegacy);
    let mut first = Account::login_with(&fixture.homeserver, &a, "tpool-a", how(0)).await;
    let mut second = Account::login_with(&fixture.homeserver, &b, "tpool-b", how(1)).await;

    let name = format!("tpool-{}", random_tag());
    let (peer, room_id) = pool_room(&fixture, &name, std::slice::from_ref(&a.user_id)).await;
    let at_a = first.room(&name).await;
    first.join(at_a).await;
    first.open(at_a);
    let root = format!("thread root {}", random_tag());
    first.send(at_a, &root).await;
    let root_row = first.row_of(at_a, &root).expect("A's root row").key;
    let thread: Option<ThreadKey> = first
        .ask(|done| {
            Command::Threads(ThreadCommand::Resolve {
                room: at_a,
                row: root_row,
                done,
            })
        })
        .await;
    let thread = thread.expect("the root's thread");
    // A thread reply goes through the thread's open timeline.
    first
        .handle
        .command(Command::Threads(ThreadCommand::Open { room: at_a, thread }))
        .expect("the actor takes commands");
    first
        .until("A's thread timeline", |s| s.threads.contains_key(&thread))
        .await;
    let reply = format!("thread reply {}", random_tag());
    let acct = first.acct;
    let sent: Result<(), kyubi_matrix::account::threads::ThreadError> = first
        .ask(|done| {
            Command::Threads(ThreadCommand::Send {
                send_as: SendAs::new(acct),
                target: Target { acct, room: at_a },
                room: at_a,
                thread,
                body: reply.clone().into(),
                confirmed: false,
                done,
            })
        })
        .await;
    sent.expect("A's reply in the thread is queued");
    first
        .until("A's reply sent in its thread", |s| {
            s.threads.values().flatten().any(|r| {
                matches!(r.send_state, SendState::Sent | SendState::Remote)
                    && matches!(&r.content, RowContent::Message { body, .. } if *body == reply)
            })
        })
        .await;

    // B is invited only now, so A's session was never shared with B.
    peer.invite(&room_id, &b.user_id)
        .await
        .expect("the creator invites B");
    let at_b = second.room(&name).await;
    second.join(at_b).await;
    second.open(at_b);
    let by = first.acct;
    second
        .until("B's root row shown from the pool", |s| {
            s.row_of(at_b, &root).is_some_and(|r| shown_by(r, by))
        })
        .await;
    let b_root = second.row_of(at_b, &root).expect("B's root row").key;
    let b_thread: Option<ThreadKey> = second
        .ask(|done| {
            Command::Threads(ThreadCommand::Resolve {
                room: at_b,
                row: b_root,
                done,
            })
        })
        .await;
    let b_thread = b_thread.expect("B resolves the root's thread");
    second
        .handle
        .command(Command::Threads(ThreadCommand::Open {
            room: at_b,
            thread: b_thread,
        }))
        .expect("the actor takes commands");
    second
        .until("B's thread reply shown from the pool", |s| {
            s.threads.get(&b_thread).is_some_and(|rows| {
                rows.iter().any(|r| {
                    shown_by(r, by)
                        && matches!(&r.content, RowContent::Message { body, .. } if *body == reply)
                })
            })
        })
        .await;

    // KS-24 on a thread reply: B's root came from A's keys, so B's reply in
    // the thread is refused without the user's confirmation and queued with
    // it.
    let b_acct = second.acct;
    let b_send = |body: &str, confirmed: bool| {
        let body = body.to_owned();
        move |done| {
            Command::Threads(ThreadCommand::Send {
                send_as: SendAs::new(b_acct),
                target: Target {
                    acct: b_acct,
                    room: at_b,
                },
                room: at_b,
                thread: b_thread,
                body: body.into(),
                confirmed,
                done,
            })
        }
    };
    let refused: Result<(), kyubi_matrix::account::threads::ThreadError> =
        second.ask(b_send("an unconfirmed reply", false)).await;
    assert!(
        matches!(
            refused,
            Err(kyubi_matrix::account::threads::ThreadError::NeedsConfirmation)
        ),
        "an unconfirmed reply to a pooled root is refused"
    );
    let b_reply = format!("B's confirmed reply {}", random_tag());
    let sent: Result<(), kyubi_matrix::account::threads::ThreadError> =
        second.ask(b_send(&b_reply, true)).await;
    sent.expect("B's confirmed reply is queued");
    second
        .until("B's confirmed reply in its thread", |s| {
            s.threads.get(&b_thread).is_some_and(|rows| {
                rows.iter().any(
                    |r| matches!(&r.content, RowContent::Message { body, .. } if *body == b_reply),
                )
            })
        })
        .await;
}

/// How a member leaves the room in a key-rotation test.
#[derive(Clone, Copy)]
enum Departure {
    /// The member leaves.
    Leave,
    /// The room's creator bans the member.
    Ban,
}

/// A peer user with a cross-signing identity of its own, so kyubi's
/// `IdentityBasedStrategy` (MSC4153) shares room keys with its device.
async fn signed_peer(fixture: &Fixture, role: &str) -> (User, Peer) {
    let user = new_user(fixture, role).await;
    let peer = Peer::login(&fixture.homeserver, &user.localpart, &user.password, None)
        .await
        .expect("the peer logs in");
    peer.bootstrap_cross_signing(&user.password)
        .await
        .expect("the peer sets up cross-signing");
    (user, peer)
}

/// The Megolm session the kyubi message `body` was sent under, as `peer`,
/// who decrypts it, reads it.
async fn session_of(peer: &Peer, room: &OwnedRoomId, body: &str) -> String {
    let (event, _sender) = peer
        .wait_for_text(room, body, STEP)
        .await
        .expect("the peer decrypts kyubi's message");
    let event = peer
        .client()
        .get_room(room)
        .expect("the peer knows the room")
        .event(&event, None)
        .await
        .expect("the peer fetches the event");
    event
        .encryption_info()
        .and_then(|info| info.session_id())
        .map(ToOwned::to_owned)
        .expect("the message was decrypted from a Megolm session")
}

/// The key-rotation scenario: a kyubi account sends twice in an encrypted
/// room it shares with two peer users, one of them then leaves or is
/// banned, and the account sends again once it has seen that. The two
/// first messages share a session, the third has a new one, and the
/// remaining peer decrypts all three.
async fn key_rotation(departure: Departure, role: &str) {
    let fixture = fixture();
    let user = new_user(&fixture, role).await;
    let mut kyubi = Account::login(&fixture.homeserver, &user, role, BackupDownload::Once).await;
    let (_bob_user, bob) = signed_peer(&fixture, "rotate-stays").await;
    let (carl_user, carl) = signed_peer(&fixture, "rotate-goes").await;
    let name = format!("{role}-{}", random_tag());
    let room_id = bob
        .create_encrypted_room(&name, &[user.user_id.clone(), carl_user.user_id.clone()])
        .await
        .expect("the peer makes the encrypted room");
    carl.join(&room_id).await.expect("the second peer joins");
    let room = kyubi.room(&name).await;
    kyubi.join(room).await;
    kyubi.open(room);

    let tag = random_tag();
    let bodies = [
        format!("before one {tag}"),
        format!("before two {tag}"),
        format!("after {tag}"),
    ];
    kyubi.send(room, &bodies[0]).await;
    kyubi.send(room, &bodies[1]).await;
    let first = session_of(&bob, &room_id, &bodies[0]).await;
    let second = session_of(&bob, &room_id, &bodies[1]).await;
    assert_eq!(first, second, "the sends before the change share a session");

    match departure {
        Departure::Leave => carl.leave(&room_id).await.expect("the second peer leaves"),
        Departure::Ban => bob
            .client()
            .get_room(&room_id)
            .expect("the creator knows the room")
            .ban_user(&carl_user.user_id, None)
            .await
            .expect("the creator bans the second peer"),
    }
    // A message after the change, which kyubi's sync brings after the
    // membership event: once kyubi shows it, it has seen the change.
    let marker = format!("marker {tag}");
    bob.send_text(&room_id, &marker)
        .await
        .expect("the peer sends after the change");
    kyubi
        .until("the message after the change", |a| a.shows(&marker))
        .await;

    kyubi.send(room, &bodies[2]).await;
    let third = session_of(&bob, &room_id, &bodies[2]).await;
    assert_ne!(
        third, first,
        "the send after the member went uses a new session"
    );
}

/// Key rotation, a member leaves: the kyubi account's next message in the
/// room is sent under a new Megolm session (testing-and-automation.md,
/// E2EE scenarios).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_member_who_leaves_starts_a_new_session_for_the_next_message() {
    key_rotation(Departure::Leave, "rotate-leave").await;
}

/// Key rotation, a member is banned: as for a leave, the kyubi account's
/// next message is sent under a new Megolm session.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_member_who_is_banned_starts_a_new_session_for_the_next_message() {
    key_rotation(Departure::Ban, "rotate-ban").await;
}
