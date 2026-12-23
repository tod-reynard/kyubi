// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The account manager the UI adds accounts through: it runs the login on
//! kyubi's tokio runtime and hands back a started actor's [`AccountHandle`](super::actor::AccountHandle)
//! and event stream, so no view awaits a tokio future or holds a client
//! ([architecture.md](../../../docs/architecture.md#runtimes-and-threads)).
//!
//! What the manager is given, it does not choose: the secret store, the
//! harness list and the system kyubi runs on are inputs `kyubi` takes from
//! the core's decisions at startup.
//!
//! The manager also holds the process's one `kyubi_core::storage::Removals`
//! (ST-13): [`Manager::begin_removal`] and [`Manager::removal_done`] ask it,
//! and [`Manager::delete`] carries out a removal's storage steps
//! ([`super::removal`]).
//!
//! At application start [`Manager::restore_listing`] lists the registry's
//! accounts, before any key is read, then reads their keys and starts
//! each where the core says
//! ([accounts-and-crypto.md](../../../docs/accounts-and-crypto.md#restoring-at-startup)):
//! `at_restore` gives each its first state (AS-9), and one
//! `startup_schedule` call over one OS seed for each account that starts
//! gives each its delay (D11, TM-1 to TM-5). The shell only waits.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kyubi_core::account_state::BridgeReport;
use kyubi_core::egress::Stage;
use kyubi_core::network::{Environment, UrlParts};
use kyubi_core::storage::{
    RemovalFacts, RemovalKind, RemovalNext, RemovalRefusal, RemovalTicket, Removals,
};
use kyubi_core::timing::{Draw, startup_schedule};
use kyubi_net::SocksSlots;
use matrix_sdk::ClientBuildError;
use matrix_sdk::ruma::UserId;
use matrix_sdk::ruma::api::error::ErrorKind;
use tokio::sync::{mpsc, oneshot};
use tracing::Instrument as _;
use zeroize::Zeroizing;

use super::actor::{
    self, AccountEvent, AccountState, ActorHandle, FactsTimer, Halt, Pending, SessionWriter,
    StartError, StateCell, Waited,
};
use super::layouts::{Op, WindowsWriter};
use super::notify::ProfileInterners;
use super::own_users::OwnUsers;
use super::removal::{RemovalPlaces, step_name, ticket_acct};
use super::room_settings::RoomSettingsLookups;
use super::{
    AccountDirs, BackupDownload, BuildError, ClientSpec, LoginError, ReceiveFrom, SendTo,
    Threading, Versions, login_password,
};
use crate::key_pool::KeyPool;
use crate::log_events;
use crate::storage::{
    AccountBook, AcctId, Added, BookError, NetworkPolicy, RegistryEntry, SecretStore, SessionError,
    StoreError, StoreKey, StoredSession,
};

/// A password login to run.
pub struct PasswordLogin {
    /// The server name or homeserver URL as the user typed it; the login
    /// resolves it (`.well-known` discovery).
    pub homeserver: String,
    /// The user name or full user ID. A login that gives another user than
    /// a full user ID names adds no account.
    pub user: String,
    /// The password; dropped once the login and the SDK's encryption setup,
    /// which answers the server's challenge with it, are over and the
    /// account's client is built.
    pub password: String,
    /// The profile of the window the login was started from, which the
    /// account joins (D37).
    pub profile: String,
}

impl std::fmt::Debug for PasswordLogin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasswordLogin").finish_non_exhaustive()
    }
}

/// A newly added account, running.
pub struct Started {
    /// The account's `acct-id`.
    pub acct: AcctId,
    /// Its user ID, for the window to draw and nothing else (D92).
    pub user_id: Option<String>,
    /// The actor's handle.
    pub handle: ActorHandle,
    /// The actor's events, for the UI to drain.
    pub events: mpsc::UnboundedReceiver<AccountEvent>,
    /// The homeserver the account is on, as the registry records it (the
    /// URL resolved at login), for the automation endpoint's
    /// fixture-session check.
    pub homeserver: String,
    /// The label and order the registry gave it.
    pub added: Added,
    /// The profile it belongs to.
    pub profile: String,
    /// Its network policy, as the registry records it.
    pub network: NetworkPolicy,
}

/// Why an account was not added. Messages name the step only.
#[derive(Debug, thiserror::Error)]
pub enum AddError {
    /// The store key could not be made.
    #[error("the store key could not be created")]
    Key(#[source] StoreError),
    /// Login failed, or the core refused the homeserver.
    #[error("the login failed")]
    Login(#[source] LoginError),
    /// The core refused the account because `network.require_tor` is on and
    /// it would not use Tor (NP-4). Nothing was sent, or, when the setting
    /// came on during the login, nothing more.
    #[error("network.require_tor is on, and the new account would not use Tor")]
    TorRequired,
    /// The session could not be stored.
    #[error("the session could not be stored")]
    Session(#[source] SessionError),
    /// The account could not be recorded in the registry.
    #[error("the account could not be recorded in the registry")]
    Registry(#[source] BookError),
    /// The actor did not start.
    #[error("the account actor did not start")]
    Start(#[source] StartError),
    /// The runtime dropped the task.
    #[error("the login task ended without an answer")]
    Dropped,
    /// No seed could be drawn for the account's server-facts timer.
    #[error("no random seed for the account's timer")]
    Seed(#[source] StoreError),
}

/// Why an account was not added, as far as a person can act on it: what the
/// add-account form says. It names no server and no user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddFailure {
    /// The homeserver is neither a server name nor a URL.
    Address,
    /// The core refused the homeserver (NP-1, NP-2): not `https`, or an
    /// onion service without Tor.
    NotAllowed,
    /// No Matrix homeserver answered at that address.
    NoServer,
    /// The server offers no simplified sliding sync (D13).
    NoSlidingSync,
    /// `network.require_tor` is on (NP-4).
    TorRequired,
    /// The server refused the user name or the password.
    Credentials,
    /// The server asks to wait before another try.
    TooManyTries,
    /// The server takes no password login.
    NoPasswordLogin,
    /// The server closed or locked the user's account.
    Closed,
    /// The server answered that it did not complete the login, for another
    /// reason.
    Login,
    /// No answer to the login was read, so the server may have accepted it
    /// and hold a new device of the user's.
    Unclear,
    /// The server logged in another user than the one typed, and signed the
    /// new device out again.
    OtherUser,
    /// The server logged in another user than the one typed, and did not
    /// take the logout, so it holds a new device of that other user's.
    OtherUserSignedIn,
    /// The server accepted the login, so it holds a new device of the
    /// user's, and the account could not be kept here.
    SignedIn,
    /// This computer could not set the account up, and no login was sent.
    Local,
}

impl AddFailure {
    /// The failure's name, for the semantic snapshot.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Address => "address",
            Self::NotAllowed => "not_allowed",
            Self::NoServer => "no_server",
            Self::NoSlidingSync => "no_sliding_sync",
            Self::TorRequired => "tor_required",
            Self::Credentials => "credentials",
            Self::TooManyTries => "too_many_tries",
            Self::NoPasswordLogin => "no_password_login",
            Self::Closed => "closed",
            Self::Login => "login",
            Self::Unclear => "unclear",
            Self::OtherUser => "other_user",
            Self::OtherUserSignedIn => "other_user_signed_in",
            Self::SignedIn => "signed_in",
            Self::Local => "local",
        }
    }

    /// Converts the server's error code for a refused login (Client-Server
    /// API, `POST /_matrix/client/v3/login`). `broken` says the server
    /// answered with its own fault (a 5xx status), whatever its code.
    fn from_code(kind: Option<&ErrorKind>, broken: bool) -> Self {
        match kind {
            _ if broken => Self::Login,
            Some(ErrorKind::Forbidden) => Self::Credentials,
            Some(ErrorKind::LimitExceeded(_)) => Self::TooManyTries,
            Some(ErrorKind::Unrecognized | ErrorKind::Unknown) => Self::NoPasswordLogin,
            Some(ErrorKind::UserDeactivated | ErrorKind::UserLocked) => Self::Closed,
            _ => Self::Login,
        }
    }
}

impl AddError {
    /// What the failure comes to, for the form.
    #[must_use]
    pub fn failure(&self) -> AddFailure {
        match self {
            Self::TorRequired => AddFailure::TorRequired,
            Self::Login(LoginError::Build(error)) => match error {
                BuildError::BadUrl(_) => AddFailure::Address,
                BuildError::Refused(_) | BuildError::Denied => AddFailure::NotAllowed,
                BuildError::Unsupported => AddFailure::NoSlidingSync,
                // The stores are opened before the server is asked.
                BuildError::Http(_)
                | BuildError::Tor(_)
                | BuildError::Build(ClientBuildError::SqliteStore(_)) => AddFailure::Local,
                BuildError::Versions(_) | BuildError::Build(_) => AddFailure::NoServer,
            },
            Self::Login(LoginError::Rejected(error)) => {
                error
                    .as_client_api_error()
                    .map_or(AddFailure::Unclear, |answer| {
                        AddFailure::from_code(
                            answer.error_kind(),
                            answer.status_code.is_server_error(),
                        )
                    })
            }
            // A dropped task may have been past the login or not.
            Self::Dropped => AddFailure::Unclear,
            Self::Login(LoginError::OtherUser { signed_out: true }) => AddFailure::OtherUser,
            Self::Login(LoginError::OtherUser { signed_out: false }) => {
                AddFailure::OtherUserSignedIn
            }
            Self::Login(
                LoginError::Accepted(_) | LoginError::NoSession | LoginError::Restore(_),
            )
            | Self::Session(_)
            | Self::Registry(_)
            | Self::Start(_) => AddFailure::SignedIn,
            Self::Key(_) | Self::Seed(_) => AddFailure::Local,
        }
    }

    /// The step that failed, for the log.
    fn step(&self) -> &'static str {
        match self {
            Self::Key(_) => "key",
            Self::Login(LoginError::Build(_)) => "client",
            Self::Login(LoginError::Rejected(_)) => "login",
            Self::Login(LoginError::OtherUser { .. }) => "user",
            Self::Login(_) => "account_client",
            Self::TorRequired => "require_tor",
            Self::Session(_) => "session",
            Self::Registry(_) => "registry",
            Self::Start(_) => "actor",
            Self::Dropped => "task",
            Self::Seed(_) => "seed",
        }
    }
}

impl From<LoginError> for AddError {
    fn from(error: LoginError) -> Self {
        if tor_required(&error) {
            Self::TorRequired
        } else {
            Self::Login(error)
        }
    }
}

/// Whether the core refused the account by `network.require_tor` (NP-4).
fn tor_required(error: &LoginError) -> bool {
    matches!(error, LoginError::Build(BuildError::Refused(r)) if r.require_tor)
}

/// Told each server name an account brings, for the log redactor's known
/// names (D33): the homeserver's host and the server part of the user ID.
pub type KnownServerHook = Arc<dyn Fn(&str) + Send + Sync>;

/// The settings an account's client is built with, resolved in one
/// context: a restored account's own, where its profile's and its own
/// layers count, or for a new login its profile's, as its account layer is
/// still empty (D145,
/// [features-and-mscs.md](../../../docs/features-and-mscs.md#threads)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientSettings {
    /// `network.require_tor`: while it is on, the core refuses the account
    /// unless it uses Tor (NP-4).
    pub require_tor: bool,
    /// `network.direct.ipv4_only` (D43): the core then binds a `direct`
    /// client to IPv4 (EG-15).
    pub ipv4_only: bool,
    /// `encryption.backup_download`.
    pub backup_download: BackupDownload,
    /// `encryption.receive_from`: the client's trust requirement, and the
    /// value the key pool keeps for the account's actor.
    pub receive_from: ReceiveFrom,
    /// `encryption.send_to`: the client's room-key recipient strategy.
    pub send_to: SendTo,
    /// `features.threads` and `threads.subscriptions`.
    pub threading: Threading,
}

/// Each setting's default, except the two that decide how an account may
/// reach the network: those are on, so that an account whose settings
/// nobody resolved is refused rather than connected (NP-4).
impl Default for ClientSettings {
    fn default() -> Self {
        Self {
            require_tor: true,
            ipv4_only: true,
            backup_download: BackupDownload::default(),
            receive_from: ReceiveFrom::default(),
            send_to: SendTo::default(),
            threading: Threading::default(),
        }
    }
}

/// What the restore at application start is given.
#[derive(Clone, Debug, Default)]
pub struct RestoreInputs {
    /// The resolved `privacy.timing.startup_delay_max_secs`: the longest
    /// delay before an account starts (D11).
    pub max_secs: u32,
    /// Each account's client settings, resolved in its own context. An
    /// account missing here is built with its profile's
    /// ([`Manager::with_profile`]).
    pub accounts: HashMap<AcctId, ClientSettings>,
}

/// An account of the registry as the restore lists it, in the registry's
/// `order`.
pub struct Restored {
    /// The account's `acct-id`.
    pub acct: AcctId,
    /// Its user ID, for the window to draw and nothing else (D92); `None`
    /// when its session was not read (a paused or locked account).
    pub user_id: Option<String>,
    /// Its handle, which works from the start: commands wait until its
    /// actor runs, and are answered as by a gone actor when it never does
    /// in this run (paused, locked, or stopped before it started).
    pub handle: ActorHandle,
    /// Its events, for the UI to drain; the first is its state.
    pub events: mpsc::UnboundedReceiver<AccountEvent>,
    /// The state the core gave it from its registry entry (AS-9).
    pub state: AccountState,
    /// How long after the schedule's start it starts, in seconds, for an
    /// account the schedule holds (TM-1).
    pub wait: Option<u32>,
    /// The homeserver it is on, as the registry holds it.
    pub homeserver: String,
    /// Its label and order.
    pub added: Added,
    /// The profile it belongs to.
    pub profile: String,
    /// Its network policy, as the registry records it.
    pub network: NetworkPolicy,
}

impl std::fmt::Debug for Restored {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Restored")
            .field("acct", &self.acct)
            .field("state", &self.state)
            .field("wait", &self.wait)
            .finish_non_exhaustive()
    }
}

/// An account of the registry as the restore lists it first, from its
/// registry entry alone, before any of its keys is read, in the registry's
/// `order` ([`Manager::restore_listing_with`]).
pub struct Listed {
    /// The account's `acct-id`.
    pub acct: AcctId,
    /// Its handle, as [`Restored::handle`].
    pub handle: ActorHandle,
    /// Its events, as [`Restored::events`]: the first is the state the core
    /// gives it once its keys were read.
    pub events: mpsc::UnboundedReceiver<AccountEvent>,
    /// The state the core gives its entry if its keys are read (AS-9):
    /// paused for an entry that is not enabled, starting for one that is.
    /// The state it takes is its first event.
    pub state: AccountState,
    /// The homeserver it is on, as the registry holds it.
    pub homeserver: String,
    /// Its label and order.
    pub added: Added,
    /// The profile it belongs to.
    pub profile: String,
    /// Its network policy, as the registry records it.
    pub network: NetworkPolicy,
}

impl std::fmt::Debug for Listed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Listed")
            .field("acct", &self.acct)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

/// What reading a listed account's keys gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeysRead {
    /// The account's `acct-id`.
    pub acct: AcctId,
    /// As [`Restored::user_id`].
    pub user_id: Option<String>,
    /// As [`Restored::state`].
    pub state: AccountState,
    /// As [`Restored::wait`].
    pub wait: Option<u32>,
}

/// A restore's two answers: the registry's accounts, before any key is
/// read, and then what reading their keys gave. Neither is sent when the
/// registry cannot be read, or on a second restore: the channels close,
/// so that no caller takes that for an empty registry.
pub struct Listing {
    /// The accounts, before any key is read.
    pub rows: oneshot::Receiver<Vec<Listed>>,
    /// What reading their keys gave, once every key was read.
    pub read: oneshot::Receiver<Vec<KeysRead>>,
}

pub use super::layouts::WindowsRead;

/// Where a restore's seeds come from: the OS random source in the app,
/// [`crate::storage::keys::random_seed`]; a test gives its own. Each
/// starting account takes two in the registry's order: its start delay's,
/// then its server-facts timer's.
pub type Seeds = Box<dyn FnMut() -> Result<u64, StoreError> + Send>;

/// Adds and starts accounts on the tokio runtime it was given, and holds
/// the process's removals.
pub struct Manager {
    runtime: tokio::runtime::Handle,
    shared: Shared,
    /// `<config>`, where an account's settings are.
    config: PathBuf,
    /// The one removal run of the process (ST-13).
    removals: Mutex<Removals>,
    /// What the restore at start is given, until it runs: it runs once.
    restore: Mutex<Option<RestoreInputs>>,
    /// The one writer of the windows' saved layouts (D110).
    windows: Arc<WindowsWriter>,
}

/// What every login the manager runs is given.
#[derive(Clone)]
struct Shared {
    store: Arc<dyn SecretStore>,
    data: PathBuf,
    cache: PathBuf,
    harness: Arc<[UrlParts]>,
    env: Environment,
    book: Arc<AccountBook>,
    known_servers: Option<KnownServerHook>,
    profiles: Arc<Mutex<HashMap<String, ClientSettings>>>,
    /// By profile, the signal that `network.require_tor` came on for it.
    tor_required: Arc<Mutex<HashMap<String, Halt>>>,
    detect_environment: bool,
    key_pool: KeyPool,
    room_settings: Option<RoomSettingsLookups>,
    notify: ProfileInterners,
    /// The user IDs of the accounts whose session was read in this run, by
    /// profile (KV-13 to KV-16).
    own_users: OwnUsers,
}

impl Shared {
    /// The client settings of an account of `profile` that has none of its
    /// own: the profile's, or the defaults, which refuse an account without
    /// Tor, for a profile the manager was not told of.
    fn profile_settings(&self, profile: &str) -> ClientSettings {
        self.profiles
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(profile)
            .copied()
            .unwrap_or_default()
    }

    /// The signal that `network.require_tor` came on for `profile` in this
    /// run.
    fn tor_required(&self, profile: &str) -> Halt {
        self.tor_required
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(profile.to_owned())
            .or_default()
            .clone()
    }
}

impl std::fmt::Debug for Manager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Manager")
            .field("harness_entries", &self.shared.harness.len())
            .finish_non_exhaustive()
    }
}

impl Manager {
    /// A manager whose accounts keep their secrets in `store`, their files
    /// under `data` and `cache` and their settings under `config`, admitted
    /// against `harness`.
    #[expect(
        clippy::too_many_arguments,
        reason = "each is one place or input every login and removal is given"
    )]
    pub fn new(
        runtime: tokio::runtime::Handle,
        store: Arc<dyn SecretStore>,
        data: PathBuf,
        cache: PathBuf,
        config: PathBuf,
        harness: Vec<UrlParts>,
        env: Environment,
        book: Arc<AccountBook>,
    ) -> Self {
        Self {
            runtime,
            config,
            removals: Mutex::new(Removals::idle()),
            restore: Mutex::new(None),
            windows: Arc::default(),
            shared: Shared {
                store,
                data,
                cache,
                harness: harness.into(),
                env,
                book,
                known_servers: None,
                profiles: Arc::default(),
                tor_required: Arc::default(),
                detect_environment: true,
                key_pool: KeyPool::new(),
                room_settings: None,
                notify: ProfileInterners::default(),
                own_users: OwnUsers::new(),
            },
        }
    }

    /// Gives the manager the client settings of `profile`, resolved for the
    /// profile: a login into it takes them, and so does a restored account
    /// of it that [`RestoreInputs`] does not name. They are read when the
    /// manager is built, so a change takes effect when kyubi next starts,
    /// but for `network.require_tor` turned on ([`Self::require_tor`]).
    /// An account of a profile the manager was never told of gets
    /// [`ClientSettings::default`], which refuses it unless it uses Tor.
    #[must_use]
    pub fn with_profile(self, profile: &str, settings: ClientSettings) -> Self {
        self.shared
            .profiles
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(profile.to_owned(), settings);
        self
    }

    /// `network.require_tor` resolves to on for `profile` now: from here on
    /// a login into it is refused unless it uses Tor (NP-4), one under way
    /// ends where it stands, and an account that was just logged in stops
    /// before its sync starts. The accounts that run already are stopped
    /// through their handles. There is no way back in the run, since
    /// turning the setting off takes effect when kyubi next starts.
    pub fn require_tor(&self, profile: &str) {
        if let Some(settings) = self
            .shared
            .profiles
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_mut(profile)
        {
            settings.require_tor = true;
        }
        // After the setting: a login that reads it as off hears the signal.
        self.shared.tor_required(profile).give();
    }

    /// Applies the resolved `network.tor.detect_environment` of the
    /// application scope to the accounts this manager adds: the core reads
    /// the system they run on as a plain one while it is off (NP-9). The
    /// value is read once, when the manager is built; until then it has its
    /// default, on.
    #[must_use]
    pub fn with_detect_environment(mut self, detect_environment: bool) -> Self {
        self.shared.detect_environment = detect_environment;
        self
    }

    /// Sends the room-scope settings lookups of the accounts this manager
    /// adds to `lookups` (D54), which the window serves against its
    /// settings store.
    #[must_use]
    pub fn with_room_settings(mut self, lookups: RoomSettingsLookups) -> Self {
        self.shared.room_settings = Some(lookups);
        self
    }

    /// Puts the accounts this manager adds in `pool` (D46), and registers
    /// every account the registry already lists, with its profile and
    /// order, so the pool's facts name each registered account.
    #[must_use]
    pub fn with_key_pool(mut self, pool: KeyPool) -> Self {
        if let Ok(registry) = self.shared.book.registry() {
            for entry in &registry.accounts {
                pool.register(entry.acct, &entry.profile, entry.order);
            }
        }
        self.shared.key_pool = pool;
        self
    }

    /// The key pool of the accounts this manager adds, for the window to
    /// tell it `key_pool.enabled` as resolved for each profile.
    #[must_use]
    pub fn key_pool(&self) -> &KeyPool {
        &self.shared.key_pool
    }

    /// Calls `hook` with the hosts of every account's servers, without a
    /// port and each before the first request to it: the host a login
    /// contacts first, the homeserver discovery names, and the server part
    /// of the account's user ID, as soon as each is known.
    #[must_use]
    pub fn with_known_servers(mut self, hook: KnownServerHook) -> Self {
        self.shared.known_servers = Some(hook);
        self
    }

    /// Gives the restore at application start its inputs; until then
    /// [`Self::restore_listing`] lists nothing.
    #[must_use]
    pub fn with_restore(self, inputs: RestoreInputs) -> Self {
        *self.restore.lock().unwrap_or_else(PoisonError::into_inner) = Some(inputs);
        self
    }

    /// Restores the registry's accounts, once per process, with the OS
    /// random source's seeds; see [`Self::restore_listing_with`].
    pub fn restore_listing(&self) -> Listing {
        self.restore_listing_with(Box::new(crate::storage::keys::random_seed))
    }

    /// Restores the registry's accounts as [`Self::restore_listing_with`]
    /// does, and answers the list once every key was read: each account
    /// with what reading its keys gave.
    pub fn restore_with(&self, seeds: Seeds) -> oneshot::Receiver<Vec<Restored>> {
        let Listing { rows, read } = self.restore_listing_with(seeds);
        let (tx, rx) = oneshot::channel();
        self.runtime.spawn(async move {
            // No answer is no listing: the channel closes unanswered.
            let (Ok(rows), Ok(read)) = (rows.await, read.await) else {
                return;
            };
            let restored = rows
                .into_iter()
                .map(|row| {
                    let keys = read.iter().find(|r| r.acct == row.acct);
                    Restored {
                        acct: row.acct,
                        user_id: keys.and_then(|k| k.user_id.clone()),
                        handle: row.handle,
                        events: row.events,
                        state: keys.map_or(row.state, |k| k.state),
                        wait: keys.and_then(|k| k.wait),
                        homeserver: row.homeserver,
                        added: row.added,
                        profile: row.profile,
                        network: row.network,
                    }
                })
                .collect();
            let _answered = tx.send(restored);
        });
        rx
    }

    /// Restores the registry's accounts (accounts-and-crypto.md, Restoring
    /// at startup): lists every entry in `order` from the registry alone,
    /// with its handle and events, before any key is read, so that what
    /// needs only the accounts' places (a window's saved layout, D110)
    /// waits on no secret store; then reads the keys of each enabled entry,
    /// gives each account the state the core gives it (AS-9), as its first
    /// event too, and answers what the reads gave. Every account the core
    /// put in `Starting` gets two seeds from `seeds`, one for its start
    /// delay and one for its server-facts timer, and one
    /// `startup_schedule` call over the first ones gives each its delay
    /// (D11). Each account then waits its delay, counted from the
    /// schedule's start, before anything of it is built: its connect gate
    /// is asked (AS-11), its client built from the store's `/versions`
    /// answer, so without the network too (Q71), its session restored and
    /// its actor started. A registry that cannot be read, a second call and
    /// a call before [`Self::with_restore`] give no answer at all: both
    /// channels close, so that no caller takes that for an empty registry.
    pub fn restore_listing_with(&self, seeds: Seeds) -> Listing {
        let (rows_tx, rows) = oneshot::channel();
        let (read_tx, read) = oneshot::channel();
        let inputs = self
            .restore
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(inputs) = inputs {
            let shared = self.shared.clone();
            self.runtime
                .spawn(restore_all(shared, inputs, seeds, rows_tx, read_tx));
        } else {
            tracing::warn!(name: log_events::ACCOUNT_RESTORE_FAILED, step = "no_inputs");
        }
        Listing { rows, read }
    }

    /// Names `<config>`, whose `accounts/<acct-id>/` a removal's
    /// `DeleteSettings` deletes.
    #[must_use]
    pub fn with_config(mut self, config: PathBuf) -> Self {
        self.config = config;
        self
    }

    /// Reads the windows' saved layouts, `<data>/session/windows.enc`
    /// (D110), on a blocking thread. A file that does not open under the
    /// state key is set aside as `windows.enc.rejected-<n>` before the
    /// answer, so the next save does not overwrite the only copy; one that
    /// could not be read, or a registry that was not read as it is on disk,
    /// turns restoring and saving off for the run
    /// ([ui-and-keyboard.md, Persistence](../../../../docs/ui-and-keyboard.md#persistence)).
    pub fn load_window_layouts(&self) -> oneshot::Receiver<WindowsRead> {
        let (tx, rx) = oneshot::channel();
        let book = Arc::clone(&self.shared.book);
        let windows = Arc::clone(&self.windows);
        drop(self.runtime.spawn_blocking(move || {
            let _answered = tx.send(windows.read(&book));
        }));
        rx
    }

    /// Reads the windows' saved layouts as [`Self::load_window_layouts`]
    /// does, on the calling thread: what a start reads before its window
    /// opens, so that the window opens at its profile's saved bounds
    /// (D121). Blocking, but brief: the registry and one small file are
    /// read and opened under the state key, which is already in memory, and
    /// no write can be queued before the window exists.
    pub fn read_window_layouts(&self) -> WindowsRead {
        self.windows.read(&self.shared.book)
    }

    /// Seals `plaintext` under the state key and writes it as the windows'
    /// saved layouts, after every operation queued before it; answers
    /// whether it was written. Of consecutive writes only the latest is
    /// carried out, and none after a set-aside that failed. The plaintext
    /// is zeroed once sealed.
    pub fn save_window_layouts(&self, plaintext: Vec<u8>) -> oneshot::Receiver<bool> {
        let (done, rx) = oneshot::channel();
        self.windows_op(Op::Write {
            plaintext: Zeroizing::new(plaintext),
            done,
        });
        rx
    }

    /// Sets the windows' saved layouts aside, as a load whose report was
    /// not "as written" has it done before the first save: `reason` is a
    /// written-out word for the log. It lands before every write asked
    /// after it. Answers whether the file is out of the way (also when
    /// there was none).
    pub fn set_window_layouts_aside(&self, reason: &'static str) -> oneshot::Receiver<bool> {
        let (done, rx) = oneshot::channel();
        self.windows_op(Op::SetAside { reason, done });
        rx
    }

    /// Queues `op` for the windows' one writer and has it carried out on a
    /// blocking thread, in order with the others.
    fn windows_op(&self, op: Op) {
        self.windows.push(op);
        let book = Arc::clone(&self.shared.book);
        let windows = Arc::clone(&self.windows);
        drop(self.runtime.spawn_blocking(move || windows.drain(&book)));
    }

    fn removals(&self) -> MutexGuard<'_, Removals> {
        // A panic elsewhere cannot leave the run half changed: `Removals`
        // changes only inside its own verified functions.
        self.removals.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The account whose removal runs, if one does.
    #[must_use]
    pub fn removing(&self) -> Option<AcctId> {
        self.removals()
            .running()
            .map(|acct| AcctId::from_u128(acct.raw()))
    }

    /// Asks the core whether the removal of `acct` begins (ST-13, ST-16),
    /// and answers the ticket of its first step. `facts` are what the
    /// dialog and the account's client gave when the user confirmed.
    ///
    /// # Errors
    ///
    /// The core's refusal: another removal runs, or the keys are at stake
    /// and the user has not confirmed. Nothing changed.
    pub fn begin_removal(
        &self,
        acct: AcctId,
        facts: RemovalFacts,
    ) -> Result<RemovalTicket, RemovalRefusal> {
        let ticket = self
            .removals()
            .begin(kyubi_core::key_pool::AcctId::new(acct.as_u128()), facts)?;
        tracing::info!(
            name: log_events::ACCOUNT_REMOVAL_BEGAN,
            kind = match facts.kind {
                RemovalKind::Remove => "remove",
                RemovalKind::ForgetLocally => "forget_locally",
            },
            keep_settings = facts.keep_settings
        );
        Ok(ticket)
    }

    /// Hands back the ticket of a step that was carried out, with whether it
    /// succeeded, and answers what the core says follows (ST-14, ST-15). A
    /// finished run also takes the account out of the key pool's facts.
    pub fn removal_done(&self, ticket: RemovalTicket, ok: bool) -> RemovalNext {
        let step = ticket.step();
        let acct = ticket_acct(&ticket);
        let next = self.removals().done(ticket, ok);
        tracing::info!(
            name: log_events::ACCOUNT_REMOVAL_STEP,
            step = step_name(step),
            ok,
            next = match &next {
                RemovalNext::Do(_) => "step",
                RemovalNext::Finished => "finished",
                RemovalNext::Failed(_) => "failed",
                RemovalNext::NotRunning => "not_running",
            }
        );
        if matches!(next, RemovalNext::Finished) {
            self.shared.key_pool.forget(acct);
            self.shared.own_users.forget(acct);
            // A set-aside copy of the windows' layouts may name the account
            // and its rooms; the next save writes the file without them.
            self.windows_op(Op::ClearRejected);
        }
        next
    }

    /// Carries out one of a removal's storage steps (`DeleteSecrets`,
    /// `DeleteData`, `DeleteCache`, `DeleteSettings`, `DeleteEntry`) on a
    /// blocking thread, and hands the ticket back with whether the step
    /// succeeded. A ticket for another step is handed back as failed.
    pub fn delete(&self, ticket: RemovalTicket) -> oneshot::Receiver<(RemovalTicket, bool)> {
        let (tx, rx) = oneshot::channel();
        let places = RemovalPlaces {
            store: Arc::clone(&self.shared.store),
            data: self.shared.data.clone(),
            cache: self.shared.cache.clone(),
            config: self.config.clone(),
            book: Arc::clone(&self.shared.book),
        };
        drop(self.runtime.spawn_blocking(move || {
            let ok = places.carry_out(&ticket).is_ok();
            let _answered = tx.send((ticket, ok));
        }));
        rx
    }

    /// Adds a `direct` account by password login (accounts-and-crypto.md,
    /// Adding an account): a fresh `acct-id` and store key, the login
    /// through kyubi's constructors, the session persisted, the actor
    /// started. The answer arrives on the returned channel.
    pub fn add_password(
        &self,
        login: PasswordLogin,
    ) -> oneshot::Receiver<Result<Started, AddError>> {
        let (tx, rx) = oneshot::channel();
        let shared = self.shared.clone();
        self.runtime.spawn(async move {
            let result = Box::pin(add(login, shared)).await;
            if let Err(error) = &result {
                tracing::warn!(
                    name: log_events::ACCOUNT_ADD_FAILED,
                    step = error.step(),
                    failure = error.failure().name(),
                );
            }
            let _answered = tx.send(result);
        });
        rx
    }
}

/// An account the schedule holds, until its delay ends.
struct Start {
    entry: RegistryEntry,
    key: StoreKey,
    session: StoredSession,
    pending: Pending,
    state: StateCell,
    /// The account's server-facts timer, with its own seed.
    facts_timer: FactsTimer,
}

/// The core's name for an account.
fn core_acct(acct: AcctId) -> kyubi_core::key_pool::AcctId {
    kyubi_core::key_pool::AcctId::new(acct.as_u128())
}

/// The user ID a stored session is for.
fn session_user(session: &StoredSession) -> &UserId {
    match session {
        StoredSession::Matrix(s) => &s.meta.user_id,
        StoredSession::OAuth(s) => &s.user.meta.user_id,
    }
}

/// Reads `acct`'s store key and session; `None` when either is missing or
/// cannot be read, which makes the account locked (AS-9).
async fn read_keys(shared: &Shared, acct: AcctId) -> Option<(StoreKey, StoredSession)> {
    let store = Arc::clone(&shared.store);
    let data = shared.data.clone();
    let read = tokio::task::spawn_blocking(move || {
        let key = StoreKey::read(store.as_ref(), acct).ok()??;
        let session = crate::storage::session::load(store.as_ref(), &data, acct, &key).ok()??;
        Some((key, session))
    })
    .await
    .ok()
    .flatten();
    if read.is_none() {
        tracing::warn!(name: log_events::ACCOUNT_RESTORE_FAILED, step = "keys");
    }
    read
}

async fn restore_all(
    shared: Shared,
    inputs: RestoreInputs,
    mut seeds: Seeds,
    rows_tx: oneshot::Sender<Vec<Listed>>,
    read_tx: oneshot::Sender<Vec<KeysRead>>,
) {
    // A registry that cannot be read is not an empty one: no answer is
    // sent, and the window restores no layout and saves none (D110).
    let Ok(registry) = shared.book.registry() else {
        tracing::warn!(name: log_events::ACCOUNT_RESTORE_FAILED, step = "registry");
        return;
    };
    let mut entries = registry.accounts;
    entries.sort_by_key(|entry| entry.order);
    // The accounts are listed from the registry alone, before any key is
    // read: a secret store that waits (a locked keyring) holds back only
    // what needs the keys.
    let mut rows: Vec<Listed> = Vec::new();
    let mut prepared: Vec<(RegistryEntry, Pending)> = Vec::new();
    for entry in entries {
        let (handle, pending, events) = actor::prepare(entry.acct);
        rows.push(Listed {
            acct: entry.acct,
            handle,
            events,
            state: kyubi_core::account_state::at_restore(entry.enabled, true),
            homeserver: entry.homeserver.clone(),
            added: Added {
                label: entry.label.clone(),
                order: entry.order,
            },
            profile: entry.profile.clone(),
            network: entry.network.clone(),
        });
        prepared.push((entry, pending));
    }
    if rows_tx.send(rows).is_err() {
        tracing::warn!(name: log_events::ACCOUNT_RESTORE_FAILED, step = "listing");
    }
    let mut read: Vec<KeysRead> = Vec::new();
    let mut starts: HashMap<AcctId, Start> = HashMap::new();
    let mut draws: Vec<Draw> = Vec::new();
    for (entry, pending) in prepared {
        // A paused account's keys are not read (AS-9).
        let keys = if entry.enabled {
            read_keys(&shared, entry.acct).await
        } else {
            None
        };
        let state = StateCell::restored(pending.events(), entry.enabled, keys.is_some());
        let first = state.get();
        read.push(KeysRead {
            acct: entry.acct,
            user_id: keys
                .as_ref()
                .map(|(_key, session)| session_user(session).to_string()),
            state: first,
            wait: None,
        });
        // Before any client is built: a request's log records hold its URL
        // (privacy-and-security.md, Logs and the verified redactor).
        if let Some(hook) = &shared.known_servers {
            if let Ok(parts) = super::url_parts(&entry.homeserver, "homeserver") {
                hook(&parts.host);
            }
            if let Some((_key, session)) = &keys {
                hook(session_user(session).server_name().host());
            }
        }
        // Every account whose session was read is one of the profile's
        // own users from now on, whether or not it starts in this run.
        if let Some((_key, session)) = &keys {
            shared
                .own_users
                .record(entry.acct, &entry.profile, session_user(session));
        }
        // The accounts the core put in `Starting` are the ones scheduled.
        let (AccountState::Starting, Some((key, session))) = (first, keys) else {
            continue;
        };
        // One seed for the start delay, one for the server-facts timer
        // (D11): neither depends on the other or on another account's.
        let (Ok(seed), Ok(timer_seed)) = (seeds(), seeds()) else {
            tracing::warn!(name: log_events::ACCOUNT_RESTORE_FAILED, step = "seed");
            let _stepped = state.stopped();
            continue;
        };
        draws.push(Draw {
            account: core_acct(entry.acct),
            seed,
        });
        starts.insert(
            entry.acct,
            Start {
                entry,
                key,
                session,
                pending,
                state,
                facts_timer: FactsTimer::with_seed(timer_seed),
            },
        );
    }
    // One call for every account that starts: each delay is its own seed's,
    // within the bounds (TM-1, TM-2, TM-4). Each wait counts from here.
    let steps = startup_schedule(&draws, inputs.max_secs);
    let begun = tokio::time::Instant::now();
    for step in &steps {
        let acct = AcctId::from_u128(step.account.raw());
        if let Some(keys) = read.iter_mut().find(|r| r.acct == acct) {
            keys.wait = Some(step.wait);
        }
    }
    tracing::info!(
        name: log_events::ACCOUNT_RESTORE_LISTED,
        accounts = read.len(),
        starting = steps.len()
    );
    let _answered = read_tx.send(read);
    for step in steps {
        let acct = AcctId::from_u128(step.account.raw());
        let Some(start) = starts.remove(&acct) else {
            continue;
        };
        let settings = inputs
            .accounts
            .get(&acct)
            .copied()
            .unwrap_or_else(|| shared.profile_settings(&start.entry.profile));
        let at = begun + Duration::from_secs(u64::from(step.wait));
        let span = tracing::span!(
            tracing::Level::INFO,
            log_events::ACCOUNT_SPAN,
            acct = %acct
        );
        tokio::spawn(start_restored(shared.clone(), settings, start, at).instrument(span));
    }
}

/// Starts one restored account once its delay has passed: everything of it
/// waits until `at`.
async fn start_restored(
    shared: Shared,
    settings: ClientSettings,
    start: Start,
    at: tokio::time::Instant,
) {
    let Start {
        entry,
        key,
        session,
        mut pending,
        state,
        facts_timer,
    } = start;
    if pending.hold(&state, tokio::time::sleep_until(at)).await.0 == Waited::Stopped {
        return;
    }
    // AS-11, before anything is built. No account holds a lease from the
    // `kyubi-tor` supervisor, which the app does not start yet (TODO.md, the
    // `kyubi-tor` helper), so the gate reports `Down`: a `tor` account waits
    // for Tor, and the core leaves every other policy's account as it was.
    let bridged = state.bridge_reported(entry.network.kind(), BridgeReport::Down);
    if bridged.next != AccountState::Starting {
        return;
    }
    let key = Arc::new(key);
    let dirs = AccountDirs::new(&shared.data, &shared.cache, entry.acct);
    // A `tor-external` account's slots are made for it here and kept in
    // memory only; build_client reads them for that policy alone.
    let Ok(slots) = SocksSlots::random() else {
        tracing::warn!(name: log_events::ACCOUNT_RESTORE_FAILED, step = "seed");
        let _stepped = state.stopped();
        return;
    };
    let spec = ClientSpec {
        homeserver: &entry.homeserver,
        network: &entry.network,
        stage: Stage::Account,
        env: shared.env,
        harness: &shared.harness,
        dirs: &dirs,
        store_key: &key,
        socks: Some(&slots),
        tor: None,
        ipv4_only: settings.ipv4_only,
        require_tor: settings.require_tor,
        detect_environment: shared.detect_environment,
        backup_download: settings.backup_download,
        receive_from: settings.receive_from,
        send_to: settings.send_to,
        threading: settings.threading,
        versions: Versions::Stored,
    };
    let (_waited, built) = Box::pin(pending.hold(&state, super::restore(&spec, session))).await;
    let Some(built) = built else {
        return;
    };
    let client = match built {
        Ok(client) => client,
        Err(LoginError::Build(BuildError::Unsupported)) => {
            tracing::warn!(name: log_events::ACCOUNT_RESTORE_FAILED, step = "build");
            // The server's answer lacks simplified sliding sync (AS-13).
            let _stepped = state.server_checked(false);
            return;
        }
        Err(e) => {
            let refused_for_tor = tor_required(&e);
            let step = match e {
                _ if refused_for_tor => "require_tor",
                LoginError::Build(_) => "build",
                _ => "session",
            };
            tracing::warn!(name: log_events::ACCOUNT_RESTORE_FAILED, step);
            if refused_for_tor {
                // The window says why; a closed window has no reader.
                let _told = pending.events().send(AccountEvent::TorRequired);
            }
            // The actor ends before it ran (Q227).
            let _stepped = state.stopped();
            return;
        }
    };
    let writer = SessionWriter {
        store: Arc::clone(&shared.store),
        data: shared.data.clone(),
        acct: entry.acct,
        key,
    };
    let options = actor::Options {
        pool: Some(shared.key_pool.clone()),
        // The value the client was built with, read back from it (KS-22
        // reads it), so the pool and the client cannot differ.
        receive_from: built_receive_from(&client),
        room_settings: shared.room_settings.clone(),
        notify: Some(shared.notify.profile(&entry.profile)),
        facts_timer: Some(facts_timer),
        own_users: Some(shared.own_users.profile(&entry.profile)),
        restart_bounds: None,
        // Its handle was there before it started, and stops it.
        halt: None,
    };
    if actor::start_prepared(pending, state.clone(), client, writer, options)
        .await
        .is_err()
    {
        tracing::warn!(name: log_events::ACCOUNT_RESTORE_FAILED, step = "actor");
        let _stepped = state.stopped();
    }
}

/// The `encryption.receive_from` `client` was built with, from its
/// decryption settings.
fn built_receive_from(client: &matrix_sdk::Client) -> ReceiveFrom {
    ReceiveFrom::of_requirement(client.decryption_settings().sender_device_trust_requirement)
}

async fn add(login: PasswordLogin, shared: Shared) -> Result<Started, AddError> {
    // Before the setting is read, so that no change falls between.
    let tor_required = shared.tor_required(&login.profile);
    let settings = shared.profile_settings(&login.profile);
    let Shared {
        store,
        data,
        cache,
        harness,
        env,
        book,
        known_servers: known,
        profiles: _,
        tor_required: _,
        detect_environment,
        key_pool,
        room_settings,
        notify,
        own_users,
    } = shared;
    let harness: &[UrlParts] = &harness;
    // Drawn first, so a failed draw leaves nothing behind.
    let facts_timer = FactsTimer::draw().map_err(AddError::Seed)?;
    let acct = AcctId::new_random();
    let key_store = Arc::clone(&store);
    let key = tokio::task::spawn_blocking(move || StoreKey::create(key_store.as_ref(), acct))
        .await
        .map_err(|_join| AddError::Dropped)?
        .map_err(AddError::Key)?;
    let key = Arc::new(key);
    let dirs = AccountDirs::new(&data, &cache, acct);
    let network = NetworkPolicy::Direct;
    let spec = ClientSpec {
        homeserver: &login.homeserver,
        network: &network,
        stage: Stage::Account,
        env,
        harness,
        dirs: &dirs,
        store_key: &key,
        socks: None,
        tor: None,
        ipv4_only: settings.ipv4_only,
        require_tor: settings.require_tor,
        detect_environment,
        backup_download: settings.backup_download,
        receive_from: settings.receive_from,
        send_to: settings.send_to,
        threading: settings.threading,
        versions: Versions::Discover,
    };
    let tell = |host: &str| {
        if let Some(hook) = &known {
            hook(host);
        }
    };
    // The new account does not use Tor, so "require Tor" turned on
    // meanwhile ends the login where it stands (NP-4).
    let (client, session) =
        Box::pin(tor_required.unless(login_password(&spec, &login.user, &login.password, &tell)))
            .await
            .ok_or(AddError::TorRequired)?
            .map_err(AddError::from)?;
    drop(login.password);
    // The homeserver the typed server name or URL resolved to, which the
    // core admitted: the registry records it and every later start uses it.
    let resolved = super::resolved_homeserver(&login.homeserver, &client);
    let persist_store = Arc::clone(&store);
    let persist_key = Arc::clone(&key);
    let persist_data = data.clone();
    tokio::task::spawn_blocking(move || {
        crate::storage::session::persist(
            persist_store.as_ref(),
            &persist_data,
            acct,
            &persist_key,
            &session,
        )
    })
    .await
    .map_err(|_join| AddError::Dropped)?
    .map_err(AddError::Session)?;
    // The registry entry, once the session is stored: an entry without its
    // session would be a locked account (accounts-and-crypto.md, States).
    let profile = login.profile.clone();
    let homeserver = resolved.clone();
    let recorded = network.clone();
    let book_after = Arc::clone(&book);
    let added =
        tokio::task::spawn_blocking(move || book.add(acct, &homeserver, recorded, &profile))
            .await
            .map_err(|_join| AddError::Dropped)?
            .map_err(AddError::Registry)?;
    let writer = SessionWriter {
        store,
        data,
        acct,
        key,
    };
    key_pool.register(acct, &login.profile, added.order);
    let user_id = client.user_id().map(ToString::to_string);
    if let Some(user) = client.user_id() {
        own_users.record(acct, &login.profile, user);
    }
    let pool_after = key_pool.clone();
    let own_after = own_users.clone();
    let options = actor::Options {
        pool: Some(key_pool),
        receive_from: built_receive_from(&client),
        room_settings,
        notify: Some(notify.profile(&login.profile)),
        facts_timer: Some(facts_timer),
        own_users: Some(own_users.profile(&login.profile)),
        restart_bounds: None,
        halt: Some(tor_required),
    };
    let (handle, events) = match actor::start_with(acct, client, writer, options).await {
        Ok(started) => started,
        Err(e) => {
            // The entry was written before the start; an account that never
            // ran must not stay listed. Its secrets and directories stay
            // (TODO.md, Removing an account).
            let entry_removed = tokio::task::spawn_blocking(move || book_after.remove(acct))
                .await
                .is_ok_and(|removed| removed.is_ok());
            pool_after.forget(acct);
            own_after.forget(acct);
            tracing::warn!(name: log_events::ACCOUNT_START_FAILED, entry_removed);
            return Err(AddError::Start(e));
        }
    };
    Ok(Started {
        acct,
        user_id,
        handle,
        events,
        homeserver: resolved,
        added,
        profile: login.profile,
        network,
    })
}

#[cfg(test)]
mod tests {
    use super::{AddError, AddFailure, BuildError, ErrorKind, LoginError};

    /// A refused login is told by the server's code: the form must not say
    /// "wrong password" of a server that answered something else.
    #[test]
    fn a_refused_login_is_told_by_the_servers_code() {
        for (kind, wanted) in [
            (Some(ErrorKind::Forbidden), AddFailure::Credentials),
            (Some(ErrorKind::UserDeactivated), AddFailure::Closed),
            (Some(ErrorKind::Unrecognized), AddFailure::NoPasswordLogin),
            (Some(ErrorKind::NotFound), AddFailure::Login),
            (None, AddFailure::Login),
        ] {
            assert_eq!(
                AddFailure::from_code(kind.as_ref(), false),
                wanted,
                "{kind:?}"
            );
        }
        // A server's own fault says nothing of what it offers.
        assert_eq!(
            AddFailure::from_code(Some(&ErrorKind::Unknown), true),
            AddFailure::Login
        );
    }

    /// What went wrong before any login says which part of the form to
    /// look at.
    #[test]
    fn a_client_that_was_not_built_says_why() {
        let failure = |error| AddError::from(LoginError::Build(error)).failure();
        assert_eq!(
            failure(BuildError::BadUrl("homeserver")),
            AddFailure::Address
        );
        assert_eq!(failure(BuildError::Unsupported), AddFailure::NoSlidingSync);
        assert_eq!(AddError::TorRequired.failure(), AddFailure::TorRequired);
        assert_eq!(AddError::Dropped.failure(), AddFailure::Unclear);
        // The same failure once the server had accepted the login.
        let after = LoginError::Accepted(Box::new(LoginError::Build(BuildError::Unsupported)));
        assert_eq!(AddError::from(after).failure(), AddFailure::SignedIn);
    }
}
