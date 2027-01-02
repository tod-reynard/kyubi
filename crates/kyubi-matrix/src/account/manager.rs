// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The account manager the UI adds accounts through: it runs the login on
//! kyubi's tokio runtime and hands back a started actor's
//! [`AccountHandle`] and event stream, so no view awaits a tokio future or
//! holds a client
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
//! When a profile is activated (D134), [`Manager::activate`] lists the
//! registry's accounts of that profile, before any key is read, then reads
//! their keys and starts each where the core says
//! ([accounts-and-crypto.md](../../../docs/accounts-and-crypto.md#restoring-at-startup)):
//! `connect_when::begin` gives each its first state (CW-1, AS-9), and `own_delay` its delay
//! from an OS seed of its own, none unless its setting asks for one (PF-9).
//! The shell only waits. No account of another profile is read, listed or
//! started. [`Manager::deactivate`] answers once every actor of a profile
//! has ended, and only then can the profile be activated again.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kyubi_core::account_state::BridgeReport;
use kyubi_core::connect_when::{self, Act, StartMode};
use kyubi_core::egress::Stage;
use kyubi_core::network::{Environment, UrlParts};
use kyubi_core::profiles::{Exit, Phase, own_delay};
use kyubi_core::storage::{
    RemovalFacts, RemovalKind, RemovalNext, RemovalRefusal, RemovalTicket, Removals,
};
use kyubi_decoder::Decoder;
use kyubi_net::SocksSlots;
use matrix_sdk::ruma::UserId;
use tokio::sync::{mpsc, oneshot, watch};
use tracing::Instrument as _;
use zeroize::Zeroizing;

use super::actor::{
    self, AccountEvent, AccountHandle, AccountState, ActorHandle, Command, FactsTimer, Halt,
    KeyTable, Pending, SessionWriter, StateCell, Waited,
};
use super::adding::tor_required;
pub use super::adding::{
    AddControl, AddError, AddFailed, AddFailure, AddNews, AddRun, LoginBy, NewLogin, PasswordLogin,
    Started, left_name,
};
use super::history::ProfileIndexes;
use super::layouts::{Op, WindowsWriter};
use super::linked::{Linked, Links, Of, Place, number};
use super::notify::ProfileInterners;
use super::own_users::{EveryAccount, OwnUsers};
use super::removal::{RemovalPlaces, step_name, ticket_acct};
use super::restart::Restarts;
use super::room_settings::RoomSettingsLookups;
use super::runtime::Runtimes;
use super::shared_rooms::Boards;
use super::tor_service::{AccountTor, TorService};
use super::{
    AccountDirs, BackupDownload, BuildError, ClientSpec, KeyExchange, LoginError, ReceiveFrom,
    SendTo, Threading, Versions,
};
use crate::fault::{Cause, Fault};
use crate::key_pool::KeyPool;
use crate::log_events;
use crate::storage::book::Redrawn;
use crate::storage::exits::ExitSettings;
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
    /// `network.tor.required`: while it is on, the core refuses the account
    /// unless it uses Tor (NP-4).
    pub require_tor: bool,
    /// `network.connections.ipv4_only` (D43): the core then binds a `direct`
    /// client to IPv4 (EG-15).
    pub ipv4_only: bool,
    /// `network.connections.key_exchange` (D720): the key exchange the client's TLS
    /// handshakes offer first.
    pub key_exchange: KeyExchange,
    /// `security.encryption.backup_download`.
    pub backup_download: BackupDownload,
    /// `security.encryption.receive_from`: the client's trust requirement, and the
    /// value the key pool keeps for the account's actor.
    pub receive_from: ReceiveFrom,
    /// `security.encryption.send_to`: the client's room-key recipient strategy.
    pub send_to: SendTo,
    /// Threads, with `messages.threads.subscriptions`.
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
            key_exchange: KeyExchange::default(),
            backup_download: BackupDownload::default(),
            receive_from: ReceiveFrom::default(),
            send_to: SendTo::default(),
            threading: Threading::default(),
        }
    }
}

/// What the activation of a profile is given.
#[derive(Clone, Debug, Default)]
pub struct RestoreInputs {
    /// The resolved `privacy.timing.startup_delay_max_secs`: the longest
    /// delay before an account of [`Self::spread`] starts.
    pub max_secs: u32,
    /// Each account's client settings, resolved in its own context. An
    /// account missing here is built with its profile's
    /// ([`Manager::with_profile`]).
    pub accounts: HashMap<AcctId, ClientSettings>,
    /// The accounts whose resolved `privacy.timing.within_profile` is on
    /// (D134): each waits a random delay of its own before it starts. Every
    /// other account starts at once.
    pub spread: HashSet<AcctId>,
    /// Each account's `accounts.connection.start_mode` (D595). An account missing here
    /// has one that is not known, which is a reason to rest; without the
    /// whole table, as where no settings are read, each starts with its
    /// profile.
    pub modes: Option<HashMap<AcctId, StartMode>>,
    /// What each account's settings say of its VPN exit (D1390). One that is
    /// missing here keeps the exit it has.
    pub exits: HashMap<AcctId, ExitSettings>,
}

impl RestoreInputs {
    /// How `acct` starts with its profile.
    pub(super) fn mode_of(&self, acct: AcctId) -> StartMode {
        self.modes.as_ref().map_or(StartMode::Auto, |modes| {
            modes.get(&acct).copied().unwrap_or(StartMode::Unread)
        })
    }
}

/// An account of an activated profile, in the registry's `order`.
pub struct Restored {
    /// The account's `acct-id`.
    pub acct: AcctId,
    /// Its user ID, for the window to draw and nothing else (D92); `None`
    /// when its session could not be read (a locked account).
    pub user_id: Option<String>,
    /// Its handle, which works from the start: commands wait until its
    /// actor runs, and are answered as by a gone actor when it never does
    /// in this run (paused, locked, or stopped before it started).
    pub handle: ActorHandle,
    /// Its events, for the UI to drain; the first is its state.
    pub events: mpsc::UnboundedReceiver<AccountEvent>,
    /// The state the core gave it from its registry entry (AS-9).
    pub state: AccountState,
    /// How long after its profile's activation it starts, in seconds, for
    /// an account that starts (PF-9).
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
/// `order` ([`Manager::activate_with`]).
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
    /// The state it takes is its first event. Stopped for one that is
    /// `held`.
    pub state: AccountState,
    /// Whether a change of its connection left it stopped, so that it is
    /// not started here either (AE-3).
    pub held: bool,
    /// Whether the user lets it connect: false once they paused it (D594).
    pub enabled: bool,
    /// Whether the registry could not be written when the user last paused
    /// or connected it, so that the next start of kyubi does not know of it.
    pub unsaved: bool,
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

/// The host and port of a proxy, which are what a server sees of it; the
/// whole text where it has none.
fn proxy_endpoint(url: &str) -> String {
    matrix_sdk::reqwest::Url::parse(url)
        .ok()
        .and_then(|url| {
            let host = url.host_str()?.to_ascii_lowercase();
            Some(match url.port_or_known_default() {
                Some(port) => format!("{host}:{port}"),
                None => host,
            })
        })
        .unwrap_or_else(|| url.to_owned())
}

/// An activation's two answers: the profile's accounts, before any key is
/// read, and then what reading their keys gave. Neither is sent when the
/// registry cannot be read, or for a profile that is active already: the
/// channels close, so that no caller takes that for a profile without
/// accounts.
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
    pub(super) runtime: tokio::runtime::Handle,
    pub(super) shared: Shared,
    /// `<config>`, where an account's settings are.
    config: PathBuf,
    /// The one removal run of the process (ST-13).
    removals: Mutex<Removals>,
    /// The profiles whose accounts run, or ran and have not all answered
    /// their stop: none of them is activated a second time, which would
    /// open an account's stores twice.
    pub(super) active: Arc<Mutex<HashSet<String>>>,
    /// The one writer of the windows' saved layouts (D110).
    pub(super) windows: Arc<WindowsWriter>,
    /// The accounts that are restarted in place (D541).
    pub(super) restarts: Arc<Restarts>,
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
    /// Each profile's client settings, for a login into it. They are read
    /// anew when the window activates a profile or starts a login.
    pub(super) profiles: Arc<Mutex<HashMap<String, ClientSettings>>>,
    /// By profile, the signal that `network.tor.required` came on for it
    /// since it was last activated.
    pub(super) tor_required: Arc<Mutex<HashMap<String, Halt>>>,
    pub(super) detect_environment: bool,
    pub(super) key_pool: KeyPool,
    pub(super) room_settings: Option<RoomSettingsLookups>,
    pub(super) notify: ProfileInterners,
    /// The user IDs of the accounts whose session was read in this run, by
    /// profile (KV-13 to KV-16).
    pub(super) own_users: OwnUsers,
    /// What the accounts of each profile say of the rooms they share (D895).
    pub(super) boards: Boards,
    /// What the accounts that ran have in common (D590).
    pub(super) linked: Linked,
    /// The accounts that still wait for their start delay: nothing of them
    /// has been built.
    waiting: Arc<Mutex<HashSet<AcctId>>>,
    /// The accounts that a change of their connection left stopped (AE-3):
    /// for as long as kyubi runs they start only when the user asks for
    /// that by itself, in whichever profile they are.
    held: Arc<Mutex<HashSet<AcctId>>>,
    /// The state of each account that was listed or added in this run, as
    /// its last actor holds or left it.
    states: Arc<Mutex<HashMap<AcctId, StateCell>>>,
    /// Whether an account is enabled, where the registry could not be
    /// written to say so: this run goes by it.
    unsaved: Arc<Mutex<HashMap<AcctId, bool>>>,
    /// The runtimes of the accounts that run or are being added.
    pub(super) runtimes: Runtimes,
    /// Whether kyubi is quitting: no account starts from then on.
    closing: Arc<AtomicBool>,
    /// The Tor helper of the `tor` accounts, when kyubi has one.
    pub(super) tor: Option<TorService>,
    /// What decodes the pictures every account receives (D850).
    decoder: Decoder,
    /// How long a server may take over the browser's answer:
    /// [`super::adding::ANSWER_LIMIT`], or less in a test.
    pub(super) answer_limit: Duration,
    /// What asks the VPN providers for their lists of exits (D1391).
    pub(super) exit_fetcher: super::exits::Fetcher,
}

impl Shared {
    fn waiting(&self) -> MutexGuard<'_, HashSet<AcctId>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn held(&self) -> MutexGuard<'_, HashSet<AcctId>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps `state` as that of `acct`.
    pub(super) fn keep_state(&self, acct: AcctId, state: StateCell) {
        self.states
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(acct, state);
    }

    /// The state `acct` is in, or its last actor left it in; stopped for one
    /// that nothing was listed for.
    pub(super) fn last_state(&self, acct: AcctId) -> AccountState {
        self.states
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&acct)
            .map_or(AccountState::Stopped, StateCell::get)
    }

    /// Notes what `acct` is, enabled or not, where the registry does not
    /// hold it; none once it does.
    pub(super) fn unsaved(&self, acct: AcctId, enabled: Option<bool>) {
        let mut unsaved = self.unsaved.lock().unwrap_or_else(PoisonError::into_inner);
        match enabled {
            Some(enabled) => unsaved.insert(acct, enabled),
            None => unsaved.remove(&acct),
        };
    }

    /// Whether `acct` is enabled although the registry says otherwise, or
    /// the other way round.
    fn unsaved_of(&self, acct: AcctId) -> Option<bool> {
        self.unsaved
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&acct)
            .copied()
    }

    /// Whether `acct` is enabled in this run; none where the registry has no
    /// such account or cannot be read.
    pub(super) fn enabled(&self, acct: AcctId) -> Option<bool> {
        let accounts = self.book.registry().ok()?.accounts;
        let entry = accounts.iter().find(|entry| entry.acct == acct)?;
        Some(self.unsaved_of(acct).unwrap_or(entry.enabled))
    }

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

    /// The signal that `network.tor.required` came on for `profile`
    /// since it was last activated.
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
            active: Arc::default(),
            windows: Arc::default(),
            restarts: Arc::default(),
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
                boards: Boards::default(),
                linked: Linked::default(),
                waiting: Arc::default(),
                held: Arc::default(),
                states: Arc::default(),
                unsaved: Arc::default(),
                runtimes: Runtimes::default(),
                closing: Arc::default(),
                tor: None,
                decoder: Decoder::default(),
                answer_limit: super::adding::ANSWER_LIMIT,
                exit_fetcher: super::exits::fetcher(),
            },
        }
    }

    /// Gives the manager the client settings of `profile`, resolved for the
    /// profile: a login into it takes them, and so does a restored account
    /// of it that [`RestoreInputs`] does not name. A client keeps what it
    /// was built with, so a change takes effect when the account next
    /// starts, but for `network.tor.required` turned on
    /// ([`Self::require_tor`]). An account of a profile the manager was never
    /// told of gets
    /// [`ClientSettings::default`], which refuses it unless it uses Tor.
    pub fn set_profile(&self, profile: &str, settings: ClientSettings) {
        self.shared
            .profiles
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(profile.to_owned(), settings);
    }

    /// [`Self::set_profile`], for a manager that is being built.
    #[must_use]
    pub fn with_profile(self, profile: &str, settings: ClientSettings) -> Self {
        self.set_profile(profile, settings);
        self
    }

    /// `network.tor.required` resolves to on for `profile` now: from here on
    /// a login into it is refused unless it uses Tor (NP-4), one under way
    /// ends where it stands, and an account that was just logged in stops
    /// before its sync starts. The accounts that run already are stopped
    /// through their handles. There is no way back until the
    /// profile is activated again, which is when turning the setting off takes
    /// effect.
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

    /// Decodes the pictures the accounts this manager adds receive with
    /// `decoder` (D850). Without it none is shown.
    #[must_use]
    pub fn with_decoder(mut self, decoder: Decoder) -> Self {
        self.shared.decoder = decoder;
        self
    }

    /// What decodes the pictures the accounts receive, for the pictures the
    /// window draws by itself.
    #[must_use]
    pub fn decoder(&self) -> Decoder {
        self.shared.decoder.clone()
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
    /// tell it `security.key_pool.enabled` as resolved for each profile.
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

    /// Keeps the user IDs of the accounts whose session is read in `users`,
    /// which the log's layer reads too: it must tell a record about one of
    /// them from one about somebody else (D772).
    #[must_use]
    pub fn with_own_users(mut self, users: OwnUsers) -> Self {
        self.shared.own_users = users;
        self
    }

    /// Where servers see each profile's accounts come from, by the network
    /// policy the registry has for each: two accounts with one proxy have
    /// its number in common, however they sign in to it. Empty when the
    /// registry cannot be read.
    pub fn exits(&self) -> BTreeMap<String, Vec<Exit>> {
        let Ok(registry) = self.shared.book.registry() else {
            return BTreeMap::new();
        };
        let mut proxies: Vec<String> = Vec::new();
        let mut exits: BTreeMap<String, Vec<Exit>> = BTreeMap::new();
        for entry in &registry.accounts {
            let exit = match &entry.network {
                NetworkPolicy::Direct => Exit::Direct,
                NetworkPolicy::Tor | NetworkPolicy::TorExternal { .. } => Exit::Isolated,
                NetworkPolicy::Proxy { url, .. } => {
                    let endpoint = proxy_endpoint(url);
                    let at = proxies
                        .iter()
                        .position(|known| *known == endpoint)
                        .unwrap_or_else(|| {
                            proxies.push(endpoint);
                            proxies.len() - 1
                        });
                    Exit::Proxy(u32::try_from(at).unwrap_or(u32::MAX))
                }
            };
            exits.entry(entry.profile.clone()).or_default().push(exit);
        }
        exits
    }

    /// What `accounts`, accounts of `profile`, have in common with each
    /// other and with those of the other profiles, for the privacy dashboard
    /// (D590). Reads the registry in memory and what running accounts
    /// recorded, and asks no account.
    pub fn links(&self, profile: &str, accounts: &[AcctId]) -> Links {
        let Ok(registry) = self.shared.book.registry() else {
            return Links {
                unreadable: true,
                ..Links::default()
            };
        };
        let place = |entry: &RegistryEntry| Place {
            acct: entry.acct,
            server: number(Of::Server, entry.homeserver.trim_end_matches('/')),
            address: match &entry.network {
                NetworkPolicy::Direct => Some(number(Of::Address, "direct")),
                NetworkPolicy::Tor | NetworkPolicy::TorExternal { .. } => None,
                NetworkPolicy::Proxy { url, .. } => Some(number(Of::Address, &proxy_endpoint(url))),
            },
        };
        let own: Vec<Place> = accounts
            .iter()
            .map(|acct| {
                let entry = registry.accounts.iter().find(|entry| entry.acct == *acct);
                // One the registry does not list is like no other.
                entry.map_or_else(
                    || Place {
                        acct: *acct,
                        server: number(Of::Account, &acct.to_string()),
                        address: None,
                    },
                    place,
                )
            })
            .collect();
        let others: Vec<Place> = registry
            .accounts
            .iter()
            .filter(|entry| entry.profile != profile)
            .map(place)
            .collect();
        self.shared.linked.links(&own, &others)
    }

    /// Hears of every change of what [`Self::links`] compares.
    #[must_use]
    pub fn links_changed(&self) -> watch::Receiver<()> {
        self.shared.linked.changes()
    }

    /// Activates `profile` (D134) with the OS random source's seeds; see
    /// [`Self::activate_with`].
    pub fn activate(&self, profile: &str, inputs: RestoreInputs) -> Listing {
        self.activate_with(profile, inputs, Box::new(crate::storage::keys::random_seed))
    }

    /// Activates `profile` as [`Self::activate_with`] does, and answers the
    /// list once every key was read: each account with what reading its keys
    /// gave.
    pub fn restore_with(
        &self,
        profile: &str,
        inputs: RestoreInputs,
        seeds: Seeds,
    ) -> oneshot::Receiver<Vec<Restored>> {
        let Listing { rows, read } = self.activate_with(profile, inputs, seeds);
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

    /// Activates `profile` (accounts-and-crypto.md, Restoring at startup):
    /// lists the registry's entries of that profile in `order` from the
    /// registry alone, with their handles and events, before any key is
    /// read, so that what needs only the accounts' places (a window's saved
    /// layout, D110) waits on no secret store; then reads the keys of each
    /// enabled entry, gives each account the state the core gives it (AS-9),
    /// as its first event too, and answers what the reads gave. Every
    /// account the core put in `Starting` gets two seeds from `seeds`, one
    /// for its start delay and one for its server-facts timer, and
    /// `own_delay` gives it its delay: none unless [`RestoreInputs::spread`]
    /// names it (PF-9). Each account then waits its delay, counted from one
    /// moment for all, before anything of it is built: its connect gate is
    /// asked (AS-11), its client built from the store's `/versions` answer,
    /// so without the network too (Q71), its session restored and its actor
    /// started. No entry of another profile is listed, and none of their
    /// keys read. A registry that cannot be read, and a profile that is
    /// active or whose accounts have not all stopped, give no answer at all:
    /// both channels close, so that no caller takes that for a profile
    /// without accounts.
    pub fn activate_with(&self, profile: &str, inputs: RestoreInputs, seeds: Seeds) -> Listing {
        let (rows_tx, rows) = oneshot::channel();
        let (read_tx, read) = oneshot::channel();
        let fresh = self
            .active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(profile.to_owned());
        if fresh {
            // Its settings were read for this, so an earlier signal is old.
            self.shared
                .tor_required
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(profile);
            let shared = self.shared.clone();
            let profile = profile.to_owned();
            self.runtime.spawn(restore_all(
                shared, profile, None, inputs, seeds, rows_tx, read_tx,
            ));
        } else {
            passed_over("active");
        }
        Listing { rows, read }
    }

    /// Starts one account that [`Self::move_account`] put in `profile`, which
    /// is active and so does not list it by itself, as
    /// [`Self::activate_with`] starts a profile's own. An inactive profile
    /// gives no answer: its next activation lists the account.
    pub fn start_moved(
        &self,
        acct: AcctId,
        profile: &str,
        inputs: RestoreInputs,
        seeds: Seeds,
    ) -> Listing {
        let (rows_tx, rows) = oneshot::channel();
        let (read_tx, read) = oneshot::channel();
        let active = self
            .active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(profile);
        if active {
            self.runtime.spawn(restore_all(
                self.shared.clone(),
                profile.to_owned(),
                Some(Only { acct, again: None }),
                inputs,
                seeds,
                rows_tx,
                read_tx,
            ));
        } else {
            account_span(acct).in_scope(|| passed_over("inactive"));
        }
        Listing { rows, read }
    }

    /// Puts the account of `handle` in `profile` (D242): stops its actor and
    /// waits for it to end, so that nothing of it runs in its old profile,
    /// then writes the registry. What was kept in memory of the account in
    /// its old profile (its place among the profile's own users and in its
    /// key pool, and set-aside copies of the windows' layouts) is forgotten.
    /// Answers whether the registry was written; if not, the account stays
    /// where it was, stopped.
    pub fn move_account(
        &self,
        handle: Arc<dyn AccountHandle>,
        profile: &str,
    ) -> oneshot::Receiver<bool> {
        let (done, moved) = oneshot::channel();
        let shared = self.shared.clone();
        let windows = Arc::clone(&self.windows);
        let profile = profile.to_owned();
        self.runtime.spawn(async move {
            let acct = handle.acct();
            let (stop, stopped) = oneshot::channel();
            let _sent = handle.command(Command::Stop { done: stop });
            // A gone actor drops the question, which means the same.
            let _answered_or_gone = stopped.await;
            let book = Arc::clone(&shared.book);
            let to = profile.clone();
            let written = tokio::task::spawn_blocking(move || book.set_profile(acct, &to))
                .await
                .is_ok_and(|written| matches!(written, Ok(true)));
            if written {
                shared.key_pool.forget(acct);
                shared.own_users.moved(acct, &profile);
                shared.boards.forget(acct);
                shared.linked.touch();
                if let Some(entry) = shared.book.registry().ok().and_then(|registry| {
                    let mut accounts = registry.accounts.into_iter();
                    accounts.find(|entry| entry.acct == acct)
                }) {
                    shared.key_pool.register(acct, &profile, entry.order);
                }
                windows.push(Op::ClearRejected);
                let book = Arc::clone(&shared.book);
                drop(tokio::task::spawn_blocking(move || windows.drain(&book)));
            }
            log_events::ended!(
                written, info | warn,
                name: log_events::ACCOUNT_MOVED,
                ok = written
            );
            let _heard = done.send(written);
        });
        moved
    }

    /// Moves `acct` to the place of `onto` among the accounts of its profile
    /// (D941), in the registry and in the key pool, whose order it is too.
    /// No account stops. Answers whether the registry was written, and each
    /// account with its number as the registry then has them.
    pub fn arrange_account(
        &self,
        acct: AcctId,
        onto: AcctId,
    ) -> oneshot::Receiver<(bool, Vec<(AcctId, u32)>)> {
        let (done, arranged) = oneshot::channel();
        let shared = self.shared.clone();
        drop(self.runtime.spawn_blocking(move || {
            let placed = shared.book.arrange(acct, onto).ok().flatten();
            for (acct, order) in placed.iter().flatten() {
                shared.key_pool.reorder(*acct, *order);
            }
            log_events::ended!(
                placed.is_some(), info | warn,
                name: log_events::ACCOUNT_ARRANGED,
                ok = placed.is_some()
            );
            let registry = shared.book.registry().unwrap_or_default();
            let orders = registry.accounts.iter().map(|e| (e.acct, e.order));
            let _heard = done.send((placed.is_some(), orders.collect()));
        }));
        arranged
    }

    /// Disconnects `profile` (D134): asks each of `accounts`, the profile's
    /// own, to stop, one that `inputs` spreads after its own random delay
    /// and the others at once, and answers once the last has ended, so the
    /// profile's stores are closed. One that still waits for its start delay
    /// is stopped at once, and so never starts. With all ended, the
    /// profile's stores are closed and it may be activated again. An
    /// account whose actor has already gone has ended. The caller holds no
    /// other account of the profile: one it left out would run on.
    pub fn deactivate(
        &self,
        profile: &str,
        accounts: Vec<Arc<dyn AccountHandle>>,
        inputs: &RestoreInputs,
        mut seeds: Seeds,
    ) -> oneshot::Receiver<()> {
        let (done, ended) = oneshot::channel();
        let active = Arc::clone(&self.active);
        let restarts = Arc::clone(&self.restarts);
        let leaves = restarts.leave(profile);
        let profile = profile.to_owned();
        let count = accounts.len();
        let stops: Vec<_> = accounts
            .into_iter()
            .map(|account| {
                let spread = inputs.spread.contains(&account.acct())
                    && !self.shared.waiting().contains(&account.acct());
                // An account that is to wait and has no seed to wait by
                // stops at once: nothing may keep it connected.
                let wait = match seeds() {
                    Ok(seed) => own_delay(spread, seed, inputs.max_secs),
                    Err(_) => 0,
                };
                async move {
                    if wait > 0 {
                        tokio::time::sleep(Duration::from_secs(u64::from(wait))).await;
                    }
                    let (done, stopped) = oneshot::channel();
                    let _sent = account.command(Command::Stop { done });
                    // A gone actor drops the question, which means the same.
                    let _answered_or_gone = stopped.await;
                }
            })
            .collect();
        self.runtime.spawn(async move {
            futures_util::future::join_all(stops).await;
            // One that was being restarted has another actor by now, which
            // the caller may not have heard of.
            restarts.stop_started(&profile).await;
            active
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&profile);
            drop(leaves);
            tracing::info!(name: log_events::PROFILE_STOPPED, accounts = count);
            let _heard = done.send(());
        });
        ended
    }

    /// Kyubi is quitting: an account that has not started yet, such as one
    /// that waits for its start delay, does not start any more.
    pub fn close(&self) {
        self.shared.closing.store(true, Ordering::SeqCst);
    }

    /// Ends every account where it stands, as kyubi quits, once the writes
    /// they have begun are done: a session whose tokens were just refreshed
    /// is lost with its write. It waits five seconds at most, and blocks its
    /// thread for as long.
    pub fn end(&self) {
        self.close();
        // A connection the user has just changed is written before the end:
        // the next run would else go on with the old one (D541).
        self.restarts.wait(RESTART_GRACE);
        self.shared.runtimes.end_all();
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
        log_events::ended!(
            ok, info | warn,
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
            self.shared.boards.forget(acct);
            self.shared.linked.forget(acct);
            self.shared.unsaved(acct, None);
            self.shared
                .states
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&acct);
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

/// An account that starts, until its delay ends.
struct Start {
    entry: RegistryEntry,
    key: StoreKey,
    session: StoredSession,
    pending: Pending,
    state: StateCell,
    /// The account's server-facts timer, with its own seed.
    facts_timer: FactsTimer,
    /// Whether the user asked for this very start, which then waits for no
    /// random delay at the Tor helper.
    asked_for: bool,
}

/// The one account a restore is for.
pub(super) struct Only {
    pub(super) acct: AcctId,
    /// For an account whose actor is replaced in its place (D541, D594):
    /// what its last actor's keys name, and what it is replaced for.
    pub(super) again: Option<(KeyTable, Opening)>,
}

/// What an account is listed for, with what the core is asked of its first
/// state (verification.md §146).
#[derive(Clone, Copy)]
pub(super) enum Opening {
    /// Its profile is connected, or it was moved into one that is.
    WithProfile,
    /// Its client is built anew: the state its last actor left it in.
    Again(AccountState),
    /// The user paused or connected it, or it paused by itself: the state
    /// before.
    Act(AccountState, Act),
}

impl Opening {
    /// The account's first state, given whether its `keys` can be read. Its
    /// profile is connected.
    fn first(self, enabled: bool, mode: StartMode, keys: bool) -> AccountState {
        match self {
            Self::WithProfile => connect_when::begin(enabled, mode, keys).state(),
            Self::Again(last) => connect_when::after_restart(Phase::Active, last, keys),
            Self::Act(last, Act::Connected { .. }) => {
                connect_when::after_act(last, enabled, Act::Connected { keys }).state
            }
            Self::Act(last, act) => connect_when::after_act(last, enabled, act).state,
        }
    }
}

/// The user ID a stored session is for.
pub(super) fn session_user(session: &StoredSession) -> &UserId {
    match session {
        StoredSession::Matrix(s) => &s.meta.user_id,
        StoredSession::OAuth(s) => &s.user.meta.user_id,
    }
}

/// The span that names `acct` in the log, for what is done for an account
/// before its actor runs.
fn account_span(acct: AcctId) -> tracing::Span {
    tracing::span!(
        tracing::Level::INFO,
        log_events::ACCOUNT_SPAN,
        acct = %acct
    )
}

/// Logs that an account, or with no account's span all of them, did not
/// start at `step`.
fn not_restored(step: &'static str, fault: Fault) {
    let Fault { why, status, code } = fault;
    tracing::error!(name: log_events::ACCOUNT_RESTORE_FAILED, step, why, status, code);
}

/// Logs that a start was passed over at `step`, because it had been asked
/// for already or nobody waits for it any more.
fn passed_over(step: &'static str) {
    let Cause { why, status, code } = Cause::default();
    tracing::warn!(name: log_events::ACCOUNT_RESTORE_FAILED, step, why, status, code);
}

/// Reads `acct`'s store key and session; `None` when either is missing or
/// cannot be read, which makes the account locked (AS-9).
pub(super) async fn read_keys(shared: &Shared, acct: AcctId) -> Option<(StoreKey, StoredSession)> {
    match open_keys(shared, acct).await {
        Ok(read) => Some(read),
        Err(fault) => {
            account_span(acct).in_scope(|| not_restored("keys", fault));
            None
        }
    }
}

/// [`read_keys`], for whoever says themself what it means that they can't be
/// read.
async fn open_keys(shared: &Shared, acct: AcctId) -> Result<(StoreKey, StoredSession), Fault> {
    let store = Arc::clone(&shared.store);
    let data = shared.data.clone();
    tokio::task::spawn_blocking(move || {
        let key = StoreKey::read(store.as_ref(), acct)
            .map_err(|e| Fault::of(&e))?
            .ok_or(Fault::plain("no_key"))?;
        let session = crate::storage::session::load(store.as_ref(), &data, acct, &key)
            .map_err(|e| Fault::of(&e))?
            .ok_or(Fault::plain("no_session"))?;
        Ok((key, session))
    })
    .await
    .unwrap_or(Err(Fault::plain("panicked")))
}

/// Reads who every account of the registry is, also those whose profile was
/// not opened in this run: their sessions are read, and nothing of them
/// starts (D134).
fn every_account(shared: &Shared) -> EveryAccount {
    let shared = shared.clone();
    EveryAccount::new(move || {
        let shared = shared.clone();
        async move {
            let registry = shared.book.registry().ok()?;
            let accounts: Vec<(AcctId, String)> = registry
                .accounts
                .into_iter()
                .map(|entry| (entry.acct, entry.profile))
                .collect();
            let user = |acct| {
                let shared = &shared;
                async move {
                    let (_key, session) = open_keys(shared, acct).await.ok()?;
                    Some(session_user(&session).to_owned())
                }
            };
            shared.own_users.all(&accounts, user).await
        }
    })
}

/// Records the user of each of `accounts` that the list of the user's own
/// does not hold yet: a paused account and those of a profile that is not
/// active count as well (D821). It reads their sessions on this computer and
/// nothing else of them: no client is built, and their keys are dropped. An
/// account whose session cannot be read stays out.
async fn know_users(shared: &Shared, accounts: Vec<(AcctId, String)>) {
    let shared = shared.clone();
    let known = tokio::task::spawn_blocking(move || {
        for (acct, profile) in accounts {
            if shared.own_users.has(acct) {
                continue;
            }
            let store = shared.store.as_ref();
            let Ok(Some(key)) = StoreKey::read(store, acct) else {
                continue;
            };
            let session = crate::storage::session::load(store, &shared.data, acct, &key);
            if let Ok(Some(session)) = session {
                shared
                    .own_users
                    .record(acct, &profile, session_user(&session));
            }
        }
    })
    .await;
    if let Err(error) = known {
        let Cause { why, status, code } = crate::fault::cause(&error);
        tracing::warn!(name: log_events::ACCOUNT_RESTORE_FAILED, step = "own_users", why, status, code);
    }
}

/// Gives the accounts of `profile`, which is being activated, other VPN exits
/// where their settings ask for that (VX-8): before any of them is listed,
/// and so before one connects.
async fn redraw_exits(
    shared: &Shared,
    profile: &str,
    settings: HashMap<AcctId, ExitSettings>,
    mut seeds: Seeds,
) -> Seeds {
    let (book, profile) = (Arc::clone(&shared.book), profile.to_owned());
    let drawn = tokio::task::spawn_blocking(move || {
        let redrawn = book.redraw_exits(&profile, &settings, &mut seeds);
        (redrawn, seeds)
    })
    .await;
    let Ok((redrawn, seeds)) = drawn else {
        not_restored("exits", Fault::plain("panicked"));
        return Box::new(crate::storage::keys::random_seed);
    };
    let ok = redrawn.is_ok();
    let Redrawn { changed, kept } = redrawn.unwrap_or_default();
    if changed > 0 {
        shared.linked.touch();
    }
    if changed > 0 || kept > 0 || !ok {
        log_events::ended!(
            ok, info | warn,
            name: log_events::EXITS_CHANGED,
            changed,
            kept,
            ok
        );
    }
    seeds
}

pub(super) async fn restore_all(
    shared: Shared,
    profile: String,
    only: Option<Only>,
    inputs: RestoreInputs,
    mut seeds: Seeds,
    rows_tx: oneshot::Sender<Vec<Listed>>,
    read_tx: oneshot::Sender<Vec<KeysRead>>,
) {
    if only.is_none() {
        seeds = redraw_exits(&shared, &profile, inputs.exits.clone(), seeds).await;
    }
    // A registry that cannot be read is not an empty one: no answer is
    // sent, and the window restores no layout and saves none (D110).
    let registry = match shared.book.registry() {
        Ok(registry) => registry,
        Err(error) => {
            not_restored("registry", Fault::of(&error));
            return;
        }
    };
    let mut entries = registry.accounts;
    let every: Vec<(AcctId, String)> = entries
        .iter()
        .map(|entry| (entry.acct, entry.profile.clone()))
        .collect();
    // An inactive profile's accounts are not even prepared (D134).
    let of_one = only.as_ref().map(|only| only.acct);
    entries
        .retain(|entry| entry.profile == profile && of_one.is_none_or(|acct| entry.acct == acct));
    // The user asked for this one start, which is of one account.
    let again = only.and_then(|only| only.again);
    let asked_for = again.is_some();
    let (mut table, opening) = match again {
        Some((table, opening)) => (Some(table), opening),
        None => (None, Opening::WithProfile),
    };
    entries.sort_by_key(|entry| entry.order);
    // The accounts are listed from the registry alone, before any key is
    // read: a secret store that waits (a locked keyring) holds back only
    // what needs the keys.
    let mut rows: Vec<Listed> = Vec::new();
    let mut prepared: Vec<(RegistryEntry, Pending, bool)> = Vec::new();
    for entry in entries {
        let (handle, pending, events) =
            actor::prepare_with(entry.acct, table.take().unwrap_or_default());
        let held = shared.held().contains(&entry.acct);
        let unsaved = shared.unsaved_of(entry.acct);
        let enabled = unsaved.unwrap_or(entry.enabled);
        let expected = opening.first(enabled, inputs.mode_of(entry.acct), true);
        rows.push(Listed {
            acct: entry.acct,
            handle,
            events,
            state: if held {
                kyubi_core::account_state::after_stop(expected)
            } else {
                expected
            },
            held,
            enabled,
            unsaved: unsaved.is_some(),
            homeserver: entry.homeserver.clone(),
            added: Added {
                label: entry.label.clone(),
                order: entry.order,
            },
            profile: entry.profile.clone(),
            network: entry.network.clone(),
        });
        prepared.push((entry, pending, enabled));
    }
    if rows_tx.send(rows).is_err() {
        passed_over("listing");
    }
    let mut read: Vec<KeysRead> = Vec::new();
    let mut starts: Vec<(Start, u32)> = Vec::new();
    for (entry, pending, enabled) in prepared {
        let first = |keys| opening.first(enabled, inputs.mode_of(entry.acct), keys);
        // Of an account that rests they give its name alone, and are
        // dropped here (D597): its state does not depend on them (CW-1).
        let keys = read_keys(&shared, entry.acct).await;
        let state = StateCell::restored(pending.events(), first(keys.is_some()));
        shared.keep_state(entry.acct, state.clone());
        let held = shared.held().contains(&entry.acct);
        if held {
            let _stepped = state.stopped();
        }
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
        // The accounts the core put in `Starting` are the ones scheduled;
        // a held one has stopped.
        let (AccountState::Starting, Some((key, session))) = (first, keys) else {
            continue;
        };
        // One seed for the start delay, one for the server-facts timer
        // (D11): neither depends on the other or on another account's.
        let (Ok(seed), Ok(timer_seed)) = (seeds(), seeds()) else {
            account_span(entry.acct)
                .in_scope(|| not_restored("seed", Fault::plain("no_randomness")));
            let _stepped = state.stopped();
            continue;
        };
        // The account's own delay, which no other account's setting or seed
        // enters (PF-9).
        let wait = own_delay(inputs.spread.contains(&entry.acct), seed, inputs.max_secs);
        if let Some(keys) = read.last_mut() {
            keys.wait = Some(wait);
        }
        starts.push((
            Start {
                entry,
                key,
                session,
                pending,
                state,
                facts_timer: FactsTimer::with_seed(timer_seed),
                asked_for,
            },
            wait,
        ));
    }
    // Before any account starts, and so before one can invite another.
    know_users(&shared, every).await;
    // Each wait counts from here.
    let begun = tokio::time::Instant::now();
    tracing::info!(
        name: log_events::ACCOUNT_RESTORE_LISTED,
        accounts = read.len(),
        starting = starts.len()
    );
    // Before the answer, after which the profile may be disconnected.
    shared
        .waiting()
        .extend(starts.iter().map(|(start, _)| start.entry.acct));
    let _answered = read_tx.send(read);
    for (start, wait) in starts {
        let acct = start.entry.acct;
        let settings = inputs
            .accounts
            .get(&acct)
            .copied()
            .unwrap_or_else(|| shared.profile_settings(&start.entry.profile));
        let at = begun + Duration::from_secs(u64::from(wait));
        let starts = start_restored(shared.clone(), settings, start, at);
        tokio::spawn(starts.instrument(account_span(acct)));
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
        asked_for,
    } = start;
    let waited = pending.hold(&state, tokio::time::sleep_until(at)).await.0;
    shared.waiting().remove(&entry.acct);
    if waited == Waited::Stopped {
        return;
    }
    if shared.closing.load(Ordering::SeqCst) {
        let _stepped = state.stopped();
        return;
    }
    // A `tor-external` account's slots are made for it here and kept in
    // memory only; build_client reads them for that policy alone.
    let Ok(slots) = SocksSlots::random() else {
        not_restored("seed", Fault::plain("no_randomness"));
        let _stepped = state.stopped();
        return;
    };
    launch(
        shared,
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
            asked_for,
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
    /// Whether the user asked for this start just now.
    pub asked_for: bool,
    /// For an account that was just logged in and does not use Tor: the
    /// signal that "require Tor" came on.
    pub halt: Option<Halt>,
}

/// How long an account that is to end at once may take over ending in
/// order, such as handing a token to the secret store, before its runtime
/// ends with whatever it still sends.
const CUT: Duration = Duration::from_secs(2);

/// How long a quit waits for a restart under way, whose account has [`CUT`]
/// to end before its new connection is written.
const RESTART_GRACE: Duration = Duration::from_secs(4);

/// Runs the account on a runtime of its own until its actor has ended or was
/// not started, then ends the runtime with everything of the account that is
/// left in it, and answers the actor's stops last (D233). An actor that is
/// told to end and has not within [`CUT`] ends with the runtime.
pub(super) async fn launch(shared: Shared, settings: ClientSettings, mut start: Launch) {
    let runtime = match shared.runtimes.start(start.acct) {
        Ok(runtime) => runtime,
        Err(error) => {
            not_restored("runtime", Fault::of(&error));
            let _stepped = start.state.stopped();
            return;
        }
    };
    let (acct, state, pool) = (start.acct, start.state.clone(), shared.key_pool.clone());
    let halts = start.pending.halts(start.halt.clone());
    let mut left = start.pending.leave_stops();
    runtime
        .handle()
        .spawn(launch_here(shared, settings, start).in_current_span());
    let ended = tokio::select! {
        biased;
        stops = &mut left => Some(stops),
        () = async {
            halts.wait().await;
            tokio::time::sleep(CUT).await;
        } => None,
    };
    runtime.end().await;
    let stops = if let Some(stops) = ended {
        stops
    } else {
        // What the actor does last, had it come to it.
        pool.stopped(acct);
        let _stepped = state.stopped();
        left.await
    };
    if let Ok(stops) = stops {
        stops.answer();
    }
}

/// Builds the account's client, restores its session and starts its actor,
/// all on the runtime this runs on. A failure is the account's state, and
/// told as an event.
async fn launch_here(shared: Shared, settings: ClientSettings, start: Launch) {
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
        asked_for,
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
        key_exchange: settings.key_exchange,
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
        let Ok(lease) = service.lease(asked_for) else {
            not_restored("seed", Fault::plain("no_randomness"));
            let _stepped = state.stopped();
            return;
        };
        tor = Some(lease);
    }
    let (client, beside) = loop {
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
            Some(Ok(restored)) => break restored,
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
        backup_download: settings.backup_download,
        send_to: settings.send_to,
        room_settings: shared.room_settings.clone(),
        notify: Some(shared.notify.profile(&profile)),
        facts_timer: Some(facts_timer),
        own_users: Some(shared.own_users.profile(&profile)),
        linked: Some(shared.linked.clone()),
        restart_bounds: None,
        history_times: None,
        threading: settings.threading,
        halt,
        tor,
        index: Some(beside.index),
        indexes: Some(ProfileIndexes::new(
            Arc::clone(&shared.book),
            shared.cache.clone(),
            profile.clone(),
            shared.boards.profile(&profile),
        )),
        sharing: Some(beside.history.with_accounts(every_account(&shared))),
        backup: Some(beside.backup),
        trust: Some(beside.trust),
        decoder: shared.decoder.clone(),
    };
    if let Err(error) = actor::start_prepared(pending, state.clone(), client, writer, options).await
    {
        not_restored("actor", Fault::of(&error));
        let _stepped = state.stopped();
    }
}

/// Reports an account whose client was not built or whose session was not
/// restored.
fn not_started(error: &LoginError, pending: &Pending, state: &StateCell) {
    if matches!(error, LoginError::Build(BuildError::Unsupported)) {
        not_restored("build", Fault::of(error));
        // The server's answer lacks simplified sliding sync (AS-13).
        let _stepped = state.server_checked(false);
        return;
    }
    let refused_for_tor = tor_required(error);
    let step = match error {
        _ if refused_for_tor => "require_tor",
        LoginError::Build(BuildError::Databases(_) | BuildError::DatabaseShut) => "databases",
        LoginError::Build(_) => "build",
        _ => "session",
    };
    not_restored(step, Fault::of(error));
    if refused_for_tor {
        // The window says why; a closed window has no reader.
        let _told = pending.events().send(AccountEvent::TorRequired);
    }
    if matches!(error, LoginError::Build(BuildError::DatabaseShut)) {
        let _told = pending.events().send(AccountEvent::DatabaseShut);
    }
    // The actor ends before it ran (Q227).
    let _stepped = state.stopped();
}

/// The `security.encryption.receive_from` `client` was built with, from its
/// decryption settings.
fn built_receive_from(client: &matrix_sdk::Client) -> ReceiveFrom {
    ReceiveFrom::of_requirement(client.decryption_settings().sender_device_trust_requirement)
}

#[cfg(test)]
#[path = "manager_tests.rs"]
mod tests;
