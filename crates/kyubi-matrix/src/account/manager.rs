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

use std::path::PathBuf;
use std::sync::Arc;

use kyubi_core::egress::Stage;
use kyubi_core::network::{Environment, UrlParts};
use tokio::sync::{mpsc, oneshot};

use super::actor::{self, AccountEvent, ActorHandle, SessionWriter, StartError};
use super::notify::ProfileInterners;
use super::room_settings::RoomSettingsLookups;
use super::{
    AccountDirs, BackupDownload, ClientSpec, LoginError, ReceiveFrom, Threading, login_password,
};
use crate::key_pool::KeyPool;
use crate::storage::{
    AccountBook, AcctId, Added, BookError, NetworkPolicy, SecretStore, SessionError, StoreError,
    StoreKey,
};

/// A password login to run.
pub struct PasswordLogin {
    /// The homeserver URL.
    pub homeserver: String,
    /// The user name or full user ID.
    pub user: String,
    /// The password; dropped once the login request is sent.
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
    /// The actor's handle.
    pub handle: ActorHandle,
    /// The actor's events, for the UI to drain.
    pub events: mpsc::UnboundedReceiver<AccountEvent>,
    /// The homeserver the account is on, as it was entered, for the
    /// automation endpoint's fixture-session check.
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
}

/// Told each server name an account brings, for the log redactor's known
/// names (D33): the homeserver's host and the server part of the user ID.
pub type KnownServerHook = Arc<dyn Fn(&str) + Send + Sync>;

/// Adds and starts accounts on the tokio runtime it was given.
pub struct Manager {
    runtime: tokio::runtime::Handle,
    shared: Shared,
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
    ipv4_only: bool,
    detect_environment: bool,
    backup_download: BackupDownload,
    receive_from: ReceiveFrom,
    threading: Threading,
    key_pool: KeyPool,
    room_settings: Option<RoomSettingsLookups>,
    notify: ProfileInterners,
}

impl std::fmt::Debug for Manager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Manager")
            .field("harness_entries", &self.shared.harness.len())
            .finish_non_exhaustive()
    }
}

impl Manager {
    /// A manager whose accounts keep their secrets in `store` and their
    /// files under `data` and `cache`, admitted against `harness`.
    pub fn new(
        runtime: tokio::runtime::Handle,
        store: Arc<dyn SecretStore>,
        data: PathBuf,
        cache: PathBuf,
        harness: Vec<UrlParts>,
        env: Environment,
        book: Arc<AccountBook>,
    ) -> Self {
        Self {
            runtime,
            shared: Shared {
                store,
                data,
                cache,
                harness: harness.into(),
                env,
                book,
                known_servers: None,
                ipv4_only: false,
                detect_environment: true,
                backup_download: BackupDownload::Once,
                receive_from: ReceiveFrom::default(),
                threading: Threading::Off,
                key_pool: KeyPool::new(),
                room_settings: None,
                notify: ProfileInterners::default(),
            },
        }
    }

    /// Applies the resolved `network.direct.ipv4_only` (D43) to the accounts
    /// this manager adds: the core then binds their `direct` clients to
    /// IPv4 (EG-15). The value is read once, when the manager is built.
    #[must_use]
    pub fn with_ipv4_only(mut self, ipv4_only: bool) -> Self {
        self.shared.ipv4_only = ipv4_only;
        self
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

    /// Applies the resolved `encryption.backup_download` to the accounts this
    /// manager adds; their clients are built with it.
    #[must_use]
    pub fn with_backup_download(mut self, backup_download: BackupDownload) -> Self {
        self.shared.backup_download = backup_download;
        self
    }

    /// Applies `features.threads` and `threads.subscriptions`, as resolved
    /// when the manager is built, to the accounts this manager adds: their
    /// clients are built with that threading support
    /// ([features-and-mscs.md](../../../docs/features-and-mscs.md#threads)).
    #[must_use]
    pub fn with_threading(mut self, threading: Threading) -> Self {
        self.shared.threading = threading;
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

    /// Calls `hook` with the server names of every account added.
    #[must_use]
    pub fn with_known_servers(mut self, hook: KnownServerHook) -> Self {
        self.shared.known_servers = Some(hook);
        self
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
            let result = add(login, shared).await;
            let _answered = tx.send(result);
        });
        rx
    }
}

async fn add(login: PasswordLogin, shared: Shared) -> Result<Started, AddError> {
    let Shared {
        store,
        data,
        cache,
        harness,
        env,
        book,
        known_servers: known,
        ipv4_only,
        detect_environment,
        backup_download,
        receive_from,
        threading,
        key_pool,
        room_settings,
        notify,
    } = shared;
    let harness: &[UrlParts] = &harness;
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
        ipv4_only,
        detect_environment,
        backup_download,
        receive_from,
        threading,
    };
    let (client, session) = login_password(&spec, &login.user, &login.password)
        .await
        .map_err(AddError::Login)?;
    drop(login.password);
    if let Some(hook) = known {
        if let Ok(parts) = super::url_parts(&login.homeserver, "homeserver") {
            hook(&parts.host);
        }
        if let Some(user) = client.user_id() {
            hook(user.server_name().as_str());
        }
    }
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
    let homeserver = login.homeserver.clone();
    let recorded = network.clone();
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
    let options = actor::Options {
        pool: Some(key_pool),
        receive_from,
        room_settings,
        notify: Some(notify.profile(&login.profile)),
    };
    let (handle, events) = actor::start_with(acct, client, writer, options)
        .await
        .map_err(AddError::Start)?;
    Ok(Started {
        acct,
        handle,
        events,
        homeserver: login.homeserver,
        added,
        profile: login.profile,
        network,
    })
}
