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
use matrix_sdk::ruma::UserId;
use tokio::sync::{mpsc, oneshot};
use tracing::Instrument as _;
use zeroize::Zeroizing;

use super::actor::{
    self, AccountEvent, AccountState, ActorHandle, FactsTimer, Halt, Pending, SessionWriter,
    StateCell, Waited,
};
use super::adding::tor_required;
pub use super::adding::{
    AddControl, AddError, AddFailed, AddFailure, AddNews, AddRun, LoginBy, NewLogin, PasswordLogin,
    Started, left_name,
};
use super::layouts::{Op, WindowsWriter};
use super::notify::ProfileInterners;
use super::own_users::OwnUsers;
use super::removal::{RemovalPlaces, step_name, ticket_acct};
use super::room_settings::RoomSettingsLookups;
use super::tor_service::{AccountTor, TorService};
use super::{
    AccountDirs, BackupDownload, BuildError, ClientSpec, LoginError, ReceiveFrom, SendTo,
    Threading, Versions,
};
use crate::key_pool::KeyPool;
use crate::log_events;
use crate::storage::{
    AccountBook, AcctId, Added, NetworkPolicy, RegistryEntry, SecretStore, StoreError, StoreKey,
    StoredSession,
};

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
    pub(super) shared: Shared,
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
pub(super) struct Shared {
    pub(super) store: Arc<dyn SecretStore>,
    pub(super) data: PathBuf,
    pub(super) cache: PathBuf,
    pub(super) harness: Arc<[UrlParts]>,
    pub(super) env: Environment,
    pub(super) book: Arc<AccountBook>,
    pub(super) known_servers: Option<KnownServerHook>,
    profiles: Arc<Mutex<HashMap<String, ClientSettings>>>,
    /// By profile, the signal that `network.require_tor` came on for it.
    tor_required: Arc<Mutex<HashMap<String, Halt>>>,
    pub(super) detect_environment: bool,
    pub(super) key_pool: KeyPool,
    pub(super) room_settings: Option<RoomSettingsLookups>,
    pub(super) notify: ProfileInterners,
    /// The user IDs of the accounts whose session was read in this run, by
    /// profile (KV-13 to KV-16).
    pub(super) own_users: OwnUsers,
    /// The Tor helper of the `tor` accounts, when kyubi has one.
    pub(super) tor: Option<TorService>,
    /// How long a server may take over the browser's answer:
    /// [`super::adding::ANSWER_LIMIT`], or less in a test.
    pub(super) answer_limit: Duration,
}

impl Shared {
    /// The client settings of an account of `profile` that has none of its
    /// own: the profile's, or the defaults, which refuse an account without
    /// Tor, for a profile the manager was not told of.
    pub(super) fn profile_settings(&self, profile: &str) -> ClientSettings {
        self.profiles
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(profile)
            .copied()
            .unwrap_or_default()
    }

    /// The signal that `network.require_tor` came on for `profile` in this
    /// run.
    pub(super) fn tor_required(&self, profile: &str) -> Halt {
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
                tor: None,
                answer_limit: super::adding::ANSWER_LIMIT,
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

    /// Adds an account (accounts-and-crypto.md, Adding an account): the
    /// login over the account's own route, the session persisted, the actor
    /// started. See [`super::adding`].
    pub fn add(&self, login: NewLogin) -> AddRun {
        super::adding::start(&self.runtime, login, self.shared.clone())
    }

    /// [`Self::add`] for a password login of a `direct` account that nobody
    /// stops.
    pub fn add_password(
        &self,
        login: PasswordLogin,
    ) -> oneshot::Receiver<Result<Started, AddFailed>> {
        self.add(login.into()).outcome
    }

    /// Gives the manager the helper its `tor` accounts reach their servers
    /// through. Without one, a `tor` account waits for Tor, and a login
    /// over it is refused.
    #[must_use]
    pub fn with_tor(mut self, tor: TorService) -> Self {
        self.shared.tor = Some(tor);
        self
    }

    /// Has a login through the browser wait `limit` for the server's answer,
    /// for a test of a server that gives none.
    #[must_use]
    pub fn with_answer_limit(mut self, limit: Duration) -> Self {
        self.shared.answer_limit = limit;
        self
    }

    /// The application's Tor helper, for the window to show its status and
    /// to restart it.
    #[must_use]
    pub fn tor(&self) -> Option<&TorService> {
        self.shared.tor.as_ref()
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
    // A `tor-external` account's slots are made for it here and kept in
    // memory only; build_client reads them for that policy alone.
    let Ok(slots) = SocksSlots::random() else {
        tracing::warn!(name: log_events::ACCOUNT_RESTORE_FAILED, step = "seed");
        let _stepped = state.stopped();
        return;
    };
    launch(
        &shared,
        settings,
        Launch {
            acct: entry.acct,
            homeserver: entry.homeserver,
            network: entry.network,
            profile: entry.profile,
            key: Arc::new(key),
            slots,
            tor: None,
            session,
            pending,
            state,
            facts_timer,
            // Its handle was there before it started, and stops it.
            halt: None,
        },
    )
    .await;
}

/// An account of the registry whose session is stored: what it is started
/// with, at application start and after its login.
pub(super) struct Launch {
    pub acct: AcctId,
    pub homeserver: String,
    pub network: NetworkPolicy,
    pub profile: String,
    pub key: Arc<StoreKey>,
    /// A `tor-external` account's slots.
    pub slots: SocksSlots,
    /// A `tor` account's lease, when its login already has one.
    pub tor: Option<AccountTor>,
    pub session: StoredSession,
    /// Where the account's commands wait and its events go.
    pub pending: Pending,
    /// The account's state, `Starting`.
    pub state: StateCell,
    pub facts_timer: FactsTimer,
    /// For an account that was just logged in and does not use Tor: the
    /// signal that "require Tor" came on.
    pub halt: Option<Halt>,
}

/// Builds the account's client, restores its session and starts its actor.
/// A failure is the account's state, and told as an event.
pub(super) async fn launch(shared: &Shared, settings: ClientSettings, start: Launch) {
    let Launch {
        acct,
        homeserver,
        network,
        profile,
        key,
        slots,
        tor,
        session,
        mut pending,
        state,
        facts_timer,
        halt,
    } = start;
    let dirs = AccountDirs::new(&shared.data, &shared.cache, acct);
    let spec = ClientSpec {
        homeserver: &homeserver,
        network: &network,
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
    // Before a helper is started for the account (NP-5).
    if let Err(refused) = super::may_start(&spec) {
        not_started(&LoginError::Build(refused), &pending, &state);
        return;
    }
    // Declared after `pending`, so dropped before it: a `Stop` is answered
    // once the helper has the account's slots no more.
    let mut tor = tor;
    if network == NetworkPolicy::Tor && tor.is_none() {
        // AS-11: without a helper a `tor` account waits for Tor.
        let Some(service) = &shared.tor else {
            let _waits = state.bridge_reported(network.kind(), BridgeReport::Down);
            return;
        };
        let Ok(lease) = service.lease(false) else {
            tracing::warn!(name: log_events::ACCOUNT_RESTORE_FAILED, step = "seed");
            let _stepped = state.stopped();
            return;
        };
        tor = Some(lease);
    }
    let client = loop {
        if let Some(tor) = &tor
            && tor.lease().access().is_none()
        {
            // AS-11, before anything is built.
            let _waits = state.bridge_reported(network.kind(), BridgeReport::Down);
            match pending.hold(&state, tor.lease().opened()).await {
                (Waited::Stopped, _) => return,
                (Waited::Done, Some(true)) => {}
                (Waited::Done, _) => {
                    // The supervisor is gone, which ends every account's.
                    let _stepped = state.stopped();
                    return;
                }
            }
            let _starts = state.bridge_reported(network.kind(), BridgeReport::Ready);
        }
        let spec = ClientSpec {
            tor: tor.as_ref().map(AccountTor::lease),
            ..spec
        };
        let restoring = super::restore(&spec, session.clone());
        let (_waited, built) = Box::pin(pending.hold(&state, restoring)).await;
        match built {
            None => return,
            Some(Ok(client)) => break client,
            // Tor went away between the gate's opening and the build.
            Some(Err(LoginError::Build(BuildError::Tor(_)))) if tor.is_some() => {}
            Some(Err(e)) => {
                not_started(&e, &pending, &state);
                return;
            }
        }
    };
    let writer = SessionWriter {
        store: Arc::clone(&shared.store),
        data: shared.data.clone(),
        acct,
        key,
    };
    let options = actor::Options {
        pool: Some(shared.key_pool.clone()),
        // The value the client was built with, read back from it (KS-22
        // reads it), so the pool and the client cannot differ.
        receive_from: built_receive_from(&client),
        room_settings: shared.room_settings.clone(),
        notify: Some(shared.notify.profile(&profile)),
        facts_timer: Some(facts_timer),
        own_users: Some(shared.own_users.profile(&profile)),
        restart_bounds: None,
        threading: settings.threading,
        halt,
        tor,
    };
    if actor::start_prepared(pending, state.clone(), client, writer, options)
        .await
        .is_err()
    {
        tracing::warn!(name: log_events::ACCOUNT_RESTORE_FAILED, step = "actor");
        let _stepped = state.stopped();
    }
}

/// Reports an account whose client was not built or whose session was not
/// restored.
fn not_started(error: &LoginError, pending: &Pending, state: &StateCell) {
    if matches!(error, LoginError::Build(BuildError::Unsupported)) {
        tracing::warn!(name: log_events::ACCOUNT_RESTORE_FAILED, step = "build");
        // The server's answer lacks simplified sliding sync (AS-13).
        let _stepped = state.server_checked(false);
        return;
    }
    let refused_for_tor = tor_required(error);
    let step = match error {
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
}

/// The `encryption.receive_from` `client` was built with, from its
/// decryption settings.
fn built_receive_from(client: &matrix_sdk::Client) -> ReceiveFrom {
    ReceiveFrom::of_requirement(client.decryption_settings().sender_device_trust_requirement)
}
