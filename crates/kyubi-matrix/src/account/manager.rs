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
use super::{AccountDirs, ClientSpec, LoginError, login_password};
use crate::storage::{AcctId, NetworkPolicy, SecretStore, SessionError, StoreError, StoreKey};

/// A password login to run.
pub struct PasswordLogin {
    /// The homeserver URL.
    pub homeserver: String,
    /// The user name or full user ID.
    pub user: String,
    /// The password; dropped once the login request is sent.
    pub password: String,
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
    store: Arc<dyn SecretStore>,
    data: PathBuf,
    cache: PathBuf,
    harness: Arc<[UrlParts]>,
    env: Environment,
    known_servers: Option<KnownServerHook>,
}

impl std::fmt::Debug for Manager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Manager")
            .field("harness_entries", &self.harness.len())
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
    ) -> Self {
        Self {
            runtime,
            store,
            data,
            cache,
            harness: harness.into(),
            env,
            known_servers: None,
        }
    }

    /// Calls `hook` with the server names of every account added.
    #[must_use]
    pub fn with_known_servers(mut self, hook: KnownServerHook) -> Self {
        self.known_servers = Some(hook);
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
        let store = Arc::clone(&self.store);
        let data = self.data.clone();
        let cache = self.cache.clone();
        let harness = Arc::clone(&self.harness);
        let env = self.env;
        let known = self.known_servers.clone();
        self.runtime.spawn(async move {
            let result = add(login, store, data, cache, &harness, env, known).await;
            let _answered = tx.send(result);
        });
        rx
    }
}

async fn add(
    login: PasswordLogin,
    store: Arc<dyn SecretStore>,
    data: PathBuf,
    cache: PathBuf,
    harness: &[UrlParts],
    env: Environment,
    known: Option<KnownServerHook>,
) -> Result<Started, AddError> {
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
    let writer = SessionWriter {
        store,
        data,
        acct,
        key,
    };
    let (handle, events) = actor::start(acct, client, writer)
        .await
        .map_err(AddError::Start)?;
    Ok(Started {
        acct,
        handle,
        events,
        homeserver: login.homeserver,
    })
}
