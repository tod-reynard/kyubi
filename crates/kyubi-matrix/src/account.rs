// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! One account's `matrix_sdk::Client`: the single function that builds it,
//! password login and session restore
//! ([accounts-and-crypto.md](../../docs/accounts-and-crypto.md#building-an-accounts-client)),
//! and the account actor in [`actor`].
//!
//! [`build_client`] asks the core twice before anything touches the
//! network: `kyubi_core::network::policy_check` whether the account may
//! start at all (NP-1 to NP-8, with the harness allowlist the caller
//! passes), then `kyubi_core::egress::route` for the permit that
//! `kyubi_net::make_http_client` turns into the account's HTTP client
//! (D16, D20). The SDK client always gets that client through
//! `.http_client(..)`, so its own proxy, User-Agent and TLS settings never
//! apply (D23).

pub mod actor;
pub mod adding;
pub mod advice;
mod arrivals;
pub mod attachments;
pub mod avatars;
pub mod backup_rooms;
pub mod bots;
pub mod broadcast;
pub mod buttons;
#[cfg(test)]
mod buttons_property_tests;
pub mod changes;
mod counts;
pub mod crypto;
mod databases;
pub mod deed;
pub mod deleting;
pub mod device;
pub mod device_blocks;
pub mod devices;
pub mod downloads;
pub mod drafts;
pub mod drawings;
pub mod edits;
pub mod encrypted_state;
pub mod everyone;
pub mod exits;
pub mod exposure;
mod faces;
pub mod facts;
pub mod file_facts;
pub mod filter;
pub mod focused;
mod heard;
pub mod held;
pub mod history;
pub mod history_share;
pub mod identities;
pub mod identity_reset;
pub mod image_packs;
pub mod invited;
mod keep_out;
pub mod key_export;
pub mod knocking;
mod late;
mod late_keys;
pub mod latest;
pub mod layouts;
pub(crate) mod lending;
pub mod levels;
mod link_servers;
pub mod linked;
pub mod links;
pub mod login;
pub mod long_messages;
pub mod look;
pub mod manager;
pub mod mark_read;
mod media_rules;
pub mod members;
pub mod membership;
pub mod mentions;
pub mod message_acts;
pub mod message_index;
mod missed;
pub mod moderation;
pub mod network_changes;
pub mod network_map;
pub mod network_members;
pub mod new_room;
pub mod newcomers;
pub mod notify;
pub mod one_line;
pub mod own_deleted;
pub mod own_member;
pub mod own_reads;
pub mod own_users;
pub mod pace;
pub mod person;
pub mod pictures;
pub mod pins;
pub mod poll_start;
pub mod polls;
pub mod previews;
pub mod profile_work;
pub mod put_out;
pub mod quiet;
pub mod quotes;
pub mod reach;
mod reaction_uses;
pub mod reactions;
pub mod read_only;
pub mod read_together;
mod readers;
pub mod receipts;
mod received;
mod recovering;
pub mod removal;
pub mod reporting;
pub mod requests;
pub mod resend_state;
pub mod restart;
pub mod room_addresses;
pub mod room_admin;
pub mod room_info;
pub mod room_picture;
pub mod room_preview;
pub mod room_settings;
pub mod room_upgrade;
pub mod rows;
mod runtime;
pub mod same_file;
pub mod saved;
mod sealed_changes;
pub mod search;
pub mod send_as;
pub mod services;
pub mod several_rooms;
pub mod shared_rooms;
mod space_children;
pub mod space_edits;
mod space_list;
pub mod spaces;
mod state_writes;
pub mod steer;
pub mod streams;
pub mod texts;
pub mod threads;
pub mod topic;
pub mod tor_service;
pub mod trust;
mod typing;
pub mod unread;
pub mod uploads;
pub mod waits;
pub mod wake;

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use kyubi_core::egress::{Destination, EgressPermit, EgressSettings, OsFetch, Stage, Transport};
use kyubi_core::network::{Environment, PolicyRefusals, UrlParts};
pub use kyubi_net::KeyExchange;
use kyubi_net::tor::{TorLease, TorUnavailable};
use kyubi_net::{ClientInputs, ConnectGate, SocksEndpoint, SocksSlots, TorAccess};
use matrix_sdk::encryption::{BackupDownloadStrategy, EncryptionSettings};
use matrix_sdk::sliding_sync::VersionBuilder;
use matrix_sdk::store::StoreConfig;
use matrix_sdk::{
    AuthSession, Client, ClientBuildError, SqliteCryptoStore, SqliteEventCacheStore,
    SqliteMediaStore, SqliteStateStore, SqliteStoreConfig, ThreadingSupport,
};
use matrix_sdk_base::cross_process_lock::CrossProcessLockConfig;
use matrix_sdk_base::crypto::{CollectStrategy, DecryptionSettings, TrustRequirement};

use self::avatars::AuthenticatedMedia;
use self::backup_rooms::BackupParts;
use self::history_share::HistoryParts;
use self::message_index::MessageIndex;
pub use self::runtime::{of_this_thread, this_thread_is_of};
use self::trust::TrustStore;
use crate::storage::{AcctId, NetworkPolicy, StoreKey, StoredSession};

/// What the core is told of `network.connections.default_policy` when it admits an
/// account: the setting only preselects a connection in the form for a new
/// account ([`advice::Offer`]), and no permit depends on it.
pub const DEFAULT_POLICY_DEFAULT: kyubi_core::egress::NetworkPolicy =
    kyubi_core::egress::NetworkPolicy::Direct;

/// How long a login that gave another user than the one typed waits for
/// the server to take the new device's logout.
const SIGN_OUT_LIMIT: Duration = Duration::from_secs(20);

/// An account's directories: the state and crypto stores under
/// `<data>/accounts/<acct-id>/sdk/`, the event-cache and media stores under
/// `<cache>/accounts/<acct-id>/`. Named by `acct-id` only.
#[derive(Clone, Debug)]
pub struct AccountDirs {
    /// `<data>`, where the session file may live.
    pub data: PathBuf,
    /// `<data>/accounts/<acct-id>/sdk/`.
    pub sdk: PathBuf,
    /// `<cache>/accounts/<acct-id>/`.
    pub cache: PathBuf,
}

impl AccountDirs {
    /// The directories of `acct` under `data` and `cache`.
    #[must_use]
    pub fn new(data: &Path, cache: &Path, acct: AcctId) -> Self {
        let name = acct.to_string();
        Self {
            data: data.to_owned(),
            sdk: data.join("accounts").join(&name).join("sdk"),
            cache: cache.join("accounts").join(name),
        }
    }
}

/// What [`build_client`] needs: the account's homeserver and policy as the
/// registry holds them, the stage, the inputs of the core's account
/// decision, and the store.
pub struct ClientSpec<'a> {
    /// On the onboarding stage, the server name or homeserver URL as the
    /// user typed it, which [`build_client`] resolves through
    /// `.well-known` discovery; on the account stage, the homeserver URL
    /// resolved at login, as the registry stores it.
    pub homeserver: &'a str,
    /// The account's network policy.
    pub network: &'a NetworkPolicy,
    /// Onboarding (discovery and login) or the running account.
    pub stage: Stage,
    /// The system kyubi runs on, from `kyubi_net`'s detection.
    pub env: Environment,
    /// The harness homeservers: empty outside a development build under a
    /// data-root override with a harness file (D26). Which list is in force
    /// is the caller's input from the core, never chosen here.
    pub harness: &'a [UrlParts],
    /// The account's directories.
    pub dirs: &'a AccountDirs,
    /// The account's store key (D14).
    pub store_key: &'a StoreKey,
    /// The credentials of the account's SOCKS slots, for `tor-external`:
    /// generated once per account with [`SocksSlots::random`] and kept in
    /// memory only. `None` for the other policies; a `tor-external` account
    /// without them builds no client (D6).
    pub socks: Option<&'a SocksSlots>,
    /// For `tor`: the account's lease from the `kyubi-tor` supervisor,
    /// which holds its slots' credentials and its connect gate and tells
    /// the helper's port once it is ready. A `tor` account without one
    /// builds no client (D6).
    pub tor: Option<&'a TorLease>,
    /// The resolved `network.connections.ipv4_only` (D43): an input of the core's
    /// egress decision, which then binds a `direct` client to IPv4 (EG-15).
    pub ipv4_only: bool,
    /// The resolved `network.tor.required`: while it is on, the core refuses
    /// a `direct` or `proxy` account (NP-4, EG-7), before any request.
    pub require_tor: bool,
    /// The resolved `network.tor.detect_environment` of the application
    /// scope: `policy_check` reads the system in force from it and `env`,
    /// and a plain system while it is off (NP-9).
    pub detect_environment: bool,
    /// The resolved `network.connections.key_exchange` (D720): the key exchange the
    /// client's TLS handshakes offer first, from the first request of a
    /// login on.
    pub key_exchange: KeyExchange,
    /// The resolved `security.encryption.backup_download`, read when the client is
    /// built: the SDK fixes its backup download strategy then.
    pub backup_download: BackupDownload,
    /// The resolved `security.encryption.receive_from`, read when the client is
    /// built: the SDK fixes its decryption settings then. The key pool reads
    /// the value the client was built with (KS-22).
    pub receive_from: ReceiveFrom,
    /// The resolved `security.encryption.send_to`, read when the client is built:
    /// the SDK fixes its room-key recipient strategy then.
    pub send_to: SendTo,
    /// Whether threads are compiled in, and `messages.threads.subscriptions`, read when
    /// the client is built: the SDK fixes its threading support then, so a change
    /// applies at the account's next start
    /// ([features-and-mscs.md](../../docs/features-and-mscs.md#threads)).
    pub threading: Threading,
    /// Where the client's sliding-sync version comes from.
    pub versions: Versions,
}

/// Where [`build_client`] takes the client's sliding-sync version from
/// (D13; [Q71](../../docs/open-questions.md#settled-by-a-test-or-prototype)).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Versions {
    /// `VersionBuilder::Discover`: `build()` fetches `/versions` from the
    /// server. A login does, as the onboarding client must.
    #[default]
    Discover,
    /// The `/versions` answer the account's own state store holds, which the
    /// SDK keeps from the last request it made with the account's token
    /// (`Client::supported_versions`, matrix-sdk 0.20.0 `client/mod.rs`
    /// L2643-L2735), fetched from the server only when the store holds none.
    /// The version is then chosen from it as `Discover` chooses. A restore at
    /// application start builds this way, so an account restores without
    /// the network and lists the rooms its store holds.
    Stored,
}

/// The threading support an account's client is built with: off unless the
/// threads module is compiled in ([features-and-mscs.md](../../docs/features-and-mscs.md#threads)).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Threading {
    /// `ThreadingSupport::Disabled`: thread replies stay in the main
    /// timeline and its unread counts.
    #[default]
    Off,
    /// `ThreadingSupport::Enabled`: per-thread receipts and unread counts.
    On {
        /// `messages.threads.subscriptions`: take MSC4306 thread subscriptions and
        /// the MSC4308 sliding-sync extension into account. The SDK still
        /// uses them only where the server advertises `org.matrix.msc4306`.
        subscriptions: bool,
    },
}

impl Threading {
    fn support(self) -> ThreadingSupport {
        match self {
            Self::Off => ThreadingSupport::Disabled,
            Self::On { subscriptions } => ThreadingSupport::Enabled {
                with_subscriptions: subscriptions,
            },
        }
    }
}

/// `security.encryption.receive_from`
/// ([accounts-and-crypto.md](../../docs/accounts-and-crypto.md#strict-trust-for-pooled-results-q10)):
/// the trust the account requires of a sender's device before its client
/// returns a decrypted event (MSC4153). The app resolves the setting in
/// each account's own context when it builds the account's client.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReceiveFrom {
    /// `cross-signed`: the sender's device must be signed by its owner's
    /// cross-signing identity.
    CrossSigned,
    /// `cross-signed-or-legacy`: that, or a session from before the SDK
    /// recorded sender data.
    CrossSignedOrLegacy,
    /// `any-device`: any device, the default since D135. The timeline draws
    /// the SDK's shield on a row whose sender's device is not trusted.
    #[default]
    AnyDevice,
}

impl ReceiveFrom {
    /// The SDK's trust requirement for this value.
    #[must_use]
    pub fn requirement(self) -> TrustRequirement {
        match self {
            Self::CrossSigned => TrustRequirement::CrossSigned,
            Self::CrossSignedOrLegacy => TrustRequirement::CrossSignedOrLegacy,
            Self::AnyDevice => TrustRequirement::Untrusted,
        }
    }

    /// The value a built client's trust requirement stands for, the inverse
    /// of [`ReceiveFrom::requirement`]: what the client was built with, read
    /// back from `Client::decryption_settings()`.
    #[must_use]
    pub fn of_requirement(requirement: TrustRequirement) -> Self {
        match requirement {
            TrustRequirement::CrossSigned => Self::CrossSigned,
            TrustRequirement::CrossSignedOrLegacy => Self::CrossSignedOrLegacy,
            TrustRequirement::Untrusted => Self::AnyDevice,
        }
    }
}

/// `security.encryption.send_to`
/// ([accounts-and-crypto.md](../../docs/accounts-and-crypto.md#excluding-insecure-devices-msc4153)):
/// which devices the account shares its room keys with when it sends
/// (MSC4153). The app resolves the setting in each account's own context
/// when it builds the account's client.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(
    clippy::enum_variant_names,
    reason = "each variant is the value `security.encryption.send_to` names, ending in devices"
)]
pub enum SendTo {
    /// `verified-devices`: devices the account trusts, by verification or
    /// through a verified owner who signed them.
    VerifiedDevices,
    /// `cross-signed-devices`: devices their owner's cross-signing identity
    /// signed. A user without an identity gets no keys.
    #[default]
    CrossSignedDevices,
    /// `all-devices`: every device that is not blacklisted.
    AllDevices,
}

impl SendTo {
    /// The SDK's recipient strategy for this value.
    #[must_use]
    pub fn strategy(self) -> CollectStrategy {
        match self {
            Self::VerifiedDevices => CollectStrategy::OnlyTrustedDevices,
            Self::CrossSignedDevices => CollectStrategy::IdentityBasedStrategy,
            Self::AllDevices => CollectStrategy::AllDevices,
        }
    }
}

/// `security.encryption.backup_download`
/// ([accounts-and-crypto.md](../../docs/accounts-and-crypto.md#backups-and-their-download)):
/// when the account downloads room keys from its key backup. The setting's
/// own type lives in `kyubi-settings`; the caller converts it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BackupDownload {
    /// The whole backup once, when a new backup key is enabled.
    #[default]
    Once,
    /// The whole backup once, and also a missing key per undecryptable row
    /// of the account's own timeline. The per-row fetch is kyubi's own call
    /// to `Backups::download_room_key`, asked of the core's key-pool policy
    /// (KS-42), never the SDK's `AfterDecryptionFailure`, whose task would
    /// also fetch for a pooled attempt (D46, D391).
    OnceAndPerMessage,
}

impl BackupDownload {
    /// What the setting downloads, as the core's `download_plan` says
    /// (KS-25).
    pub(crate) fn plan(self) -> kyubi_core::key_pool::DownloadPlan {
        kyubi_core::key_pool::download_plan(match self {
            Self::Once => kyubi_core::key_pool::BackupDownload::Once,
            Self::OnceAndPerMessage => kyubi_core::key_pool::BackupDownload::OnceAndPerMessage,
        })
    }

    /// The SDK strategy the client is built with: `OneShot` for both values
    /// (accounts-and-crypto.md, Backups and their download). One client has
    /// one strategy, and only `OneShot` downloads the whole backup
    /// (`Backups::maybe_enable_backups`, matrix-sdk 0.20.0
    /// `encryption/backups/mod.rs`) without the per-message task that
    /// `AfterDecryptionFailure` starts. The core's `download_plan` decides
    /// (KS-25); its plan always downloads the whole backup once, and
    /// `Manual`, which downloads nothing by itself, stands for any other
    /// answer.
    #[must_use]
    pub fn strategy(self) -> BackupDownloadStrategy {
        if self.plan().one_shot {
            BackupDownloadStrategy::OneShot
        } else {
            BackupDownloadStrategy::Manual
        }
    }
}

/// Why no client was built. Messages name the step, never the server.
#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    /// The homeserver or proxy URL does not parse.
    #[error("the {0} URL is not a valid URL")]
    BadUrl(&'static str),
    /// The core refused the account (NP-1 to NP-8).
    #[error("the account may not start: {0:?}")]
    Refused(PolicyRefusals),
    /// The core denied the request (EG-1 to EG-13).
    #[error("the egress decision denied the homeserver request")]
    Denied,
    /// `kyubi-net` built no client.
    #[error("no HTTP client")]
    Http(#[source] kyubi_net::ClientError),
    /// The server does not offer simplified sliding sync (D13): the account
    /// state `Unsupported`.
    #[error("the server does not support simplified sliding sync")]
    Unsupported,
    /// The store held no `/versions` answer and the server gave none
    /// ([`Versions::Stored`]).
    #[error("the server's supported versions could not be read")]
    Versions(#[source] matrix_sdk::HttpError),
    /// A `tor` account has no supervisor lease, or the helper is not
    /// available.
    #[error("Tor is not available for this account")]
    Tor(#[source] Option<TorUnavailable>),
    /// The account's databases could not be made ready to be opened with
    /// their key (D630).
    #[error("the account's databases could not be opened")]
    Databases(#[source] kyubi_sqlite::OpenError),
    /// One of the account's databases may not be opened in this run, so that
    /// nothing hides that it is gone (DB-1, DB-4; Q920).
    #[error("a database of the account may not be opened")]
    DatabaseShut,
    /// matrix-sdk refused the build for another reason.
    #[error("matrix-sdk could not build the client")]
    Build(#[source] ClientBuildError),
}

/// Splits a URL into the parts the core compares (EX-5: the URL library
/// parses, the core decides).
///
/// # Errors
///
/// [`BuildError::BadUrl`] with `what` when the text is not a URL with a
/// host.
pub fn url_parts(text: &str, what: &'static str) -> Result<UrlParts, BuildError> {
    let url = matrix_sdk::reqwest::Url::parse(text).map_err(|_parse| BuildError::BadUrl(what))?;
    let host = url.host_str().ok_or(BuildError::BadUrl(what))?;
    Ok(UrlParts {
        scheme: url.scheme().to_owned(),
        host: host.to_owned(),
        port: url.port(),
    })
}

/// The URL matrix-sdk 0.20.0 contacts first when it resolves `text` as a
/// server name or a homeserver URL (`server_name_or_homeserver_url`;
/// `discover_homeserver_from_server_name_or_url` in
/// `client/builder/homeserver_config.rs`): for text that is a server name
/// once a leading `http://` or `https://` and trailing slashes are trimmed
/// (`sanitize_server_name`), that name under `http` when the text starts
/// with `http://` and under `https` otherwise, where it asks for
/// `/.well-known/matrix/client` and, failing that, for `/versions`; for any
/// other text, the text itself as a URL, where it asks for `/versions`.
/// Input conversion only: the core judges the parts (EX-5).
///
/// # Errors
///
/// [`BuildError::BadUrl`] when neither reading gives a URL with a host.
pub fn first_contact(text: &str) -> Result<UrlParts, BuildError> {
    match matrix_sdk::sanitize_server_name(text) {
        Ok(name) => {
            let scheme = if text.starts_with("http://") {
                "http"
            } else {
                "https"
            };
            url_parts(&format!("{scheme}://{name}"), "homeserver")
        }
        Err(_not_a_name) => url_parts(text, "homeserver"),
    }
}

/// What [`admit`] hands to `kyubi-net`: the homeserver permit, the core's
/// answer for the operating system's revocation fetches, and the SOCKS
/// endpoint of a Tor policy.
struct Admitted {
    permit: EgressPermit,
    os_revocation: Option<EgressPermit>,
    socks_endpoint: Option<SocksEndpoint>,
    gate: Option<ConnectGate>,
}

/// Whether an account that runs under `policy` may go on once
/// `network.tor.required` resolves to `require_tor` for it: the core's
/// answer for its homeserver, the one destination no account does without
/// (EG-7, which agrees with NP-4).
#[must_use]
pub fn may_stay_connected(policy: kyubi_core::egress::NetworkPolicy, require_tor: bool) -> bool {
    kyubi_core::egress::route(
        policy,
        Destination::Homeserver,
        Transport::Tcp,
        Stage::Account,
        false,
        EgressSettings {
            third_party_on: false,
            require_tor,
            ipv4_only: false,
        },
    )
    .is_ok()
}

/// The parts of the address of `network`'s proxy or SOCKS server, for the
/// two connections that have one.
fn endpoint(network: &NetworkPolicy) -> Result<Option<UrlParts>, BuildError> {
    match network {
        NetworkPolicy::Direct | NetworkPolicy::Tor => Ok(None),
        NetworkPolicy::Proxy { url, .. } => url_parts(url, "proxy").map(Some),
        NetworkPolicy::TorExternal { external_socks } => {
            url_parts(external_socks, "proxy").map(Some)
        }
    }
}

/// The core's answers for one homeserver: whether the account may start
/// with it, then the permit for its route, then whether the operating
/// system may fetch revocation data for its certificates (inventory row 8).
/// The one place they are asked, so an added input to `policy_check` lands
/// here alone. Answers the two permits and the proxy URL's parts.
fn decide(
    spec: &ClientSpec<'_>,
    homeserver: &UrlParts,
) -> Result<(EgressPermit, Option<EgressPermit>, Option<UrlParts>), BuildError> {
    let policy = spec.network.kind();
    let proxy = endpoint(spec.network)?;
    let answer = kyubi_core::network::policy_check(
        homeserver,
        policy,
        proxy.as_ref(),
        spec.require_tor,
        spec.env,
        spec.detect_environment,
        DEFAULT_POLICY_DEFAULT,
        spec.harness,
    );
    if !answer.may_start {
        return Err(BuildError::Refused(answer.refusals));
    }
    let settings = EgressSettings {
        third_party_on: false,
        require_tor: spec.require_tor,
        ipv4_only: spec.ipv4_only,
    };
    let permit = kyubi_core::egress::route(
        policy,
        Destination::Homeserver,
        Transport::Tcp,
        spec.stage,
        false,
        settings,
    )
    .map_err(|_denial| BuildError::Denied)?;
    // A denial here is an answer, not a failure: the client then verifies
    // against bundled roots and the OS fetches nothing (EG-9).
    let os_revocation = kyubi_core::egress::route(
        policy,
        Destination::OperatingSystem(OsFetch::Revocation),
        Transport::Tcp,
        spec.stage,
        false,
        settings,
    )
    .ok();
    Ok((permit, os_revocation, proxy))
}

/// Asks the core whether the account may start with the homeserver first
/// contacted, before anything of it is made or started. [`build_client`]
/// asks again; a `tor` account's helper is started in between, and must not
/// start for an account the core refuses (NP-5).
///
/// # Errors
///
/// As [`build_client`], for what the core refuses and for addresses that
/// are none.
pub fn may_start(spec: &ClientSpec<'_>) -> Result<(), BuildError> {
    let first = if spec.stage == Stage::Onboarding {
        first_contact(spec.homeserver)?
    } else {
        url_parts(spec.homeserver, "homeserver")?
    };
    decide(spec, &first).map(|_permits| ())
}

/// [`decide`] for the homeserver first contacted, then, for a Tor policy,
/// where its SOCKS server is.
async fn admit(spec: &ClientSpec<'_>, homeserver: &UrlParts) -> Result<Admitted, BuildError> {
    let (permit, os_revocation, proxy) = decide(spec, homeserver)?;
    // Where the SOCKS server is: the helper's loopback port for `tor`, once
    // the supervisor says it is ready and the account's gate is open; the
    // `socks5h` URL the user entered for `tor-external` (the core checked
    // its scheme). A missing one leaves `None`, and kyubi-net refuses.
    let (socks_endpoint, gate) = match (spec.network, &proxy) {
        (NetworkPolicy::Tor, _) => {
            let lease = spec.tor.ok_or(BuildError::Tor(None))?;
            let access = lease.ready().await.map_err(|e| BuildError::Tor(Some(e)))?;
            (Some(access.endpoint), Some(access.gate))
        }
        // The core refused a `tor-external` URL without a port (NP-8).
        (NetworkPolicy::TorExternal { .. }, Some(parts)) => (
            parts.port.map(|port| SocksEndpoint::new(&parts.host, port)),
            None,
        ),
        _ => (None, None),
    };
    Ok(Admitted {
        permit,
        os_revocation,
        socks_endpoint,
        gate,
    })
}

/// Builds the account's `matrix_sdk::Client`: the one place kyubi does.
/// The core admits the account and issues the permit, `kyubi-net` builds
/// the HTTP client for it, and the builder gets that client, the encrypted
/// SQLite stores under the account's key (D14), sliding-sync discovery
/// (D13) and kyubi's crypto settings, every other default as the SDK sets
/// it. With [`Versions::Discover`] `build()` fetches `/versions` through
/// that client; with [`Versions::Stored`] the version comes from the store's
/// `/versions` answer, and the network is used only when it holds none.
///
/// On the onboarding stage the spec's homeserver is what the user typed, a
/// server name or a URL, and the SDK resolves it
/// (`server_name_or_homeserver_url`): the core first judges the host the
/// SDK contacts first ([`first_contact`]), where it asks for
/// `/.well-known/matrix/client` (inventory row 2); `build()` asks nothing
/// of the host the answer names, and the core judges that host before the
/// client's first request to it, `/versions`. A refusal there drops the
/// client unused. The login response's own `well_known` never moves the
/// homeserver (`respect_login_well_known(false)`), so every
/// homeserver the client talks to is one the core admitted; an OAuth
/// server's endpoints are judged at the login (`login::browser_page`). The account stage takes the
/// URL resolved at login as it is.
///
/// # Errors
///
/// [`BuildError::Refused`] or [`BuildError::Denied`] when the core says
/// no, for the host first contacted or the one discovery names;
/// [`BuildError::Unsupported`] when the server lacks simplified sliding
/// sync; the other variants when a library fails.
pub async fn build_client(spec: &ClientSpec<'_>) -> Result<Client, BuildError> {
    let (client, _unattended) = build_client_telling(spec, &|_host| {}).await?;
    Ok(client)
}

/// Hears the host of every server an account is about to talk to or turns
/// out to belong to: the log redactor's, which replaces only the names it
/// knows (privacy-and-security.md, Logs and the verified redactor).
pub type TellHost<'a> = &'a (dyn Fn(&str) + Send + Sync);

/// [`build_client`], telling `tell` each host before the client's first
/// request to it, since the request's own log records hold its URL: the
/// host first contacted, then the one discovery names. The message index
/// follows the client's event cache (D890), and takes in what it writes once
/// it is attended.
#[expect(
    clippy::disallowed_methods,
    reason = "the one sanctioned matrix_sdk::Client constructor; it always calls .http_client(..)"
)]
async fn build_client_telling(
    spec: &ClientSpec<'_>,
    tell: TellHost<'_>,
) -> Result<(Client, Beside), BuildError> {
    let discover = spec.stage == Stage::Onboarding;
    let first = if discover {
        first_contact(spec.homeserver)?
    } else {
        url_parts(spec.homeserver, "homeserver")?
    };
    tell(&first.host);
    let admitted = admit(spec, &first).await?;
    // A `tor` account's slots are its lease's; a `tor-external` account's
    // are the caller's.
    let slots = match (spec.network, spec.tor) {
        (NetworkPolicy::Tor, Some(lease)) => Some(lease.slots()),
        (NetworkPolicy::Tor, None) => None,
        _ => spec.socks,
    };
    let tor = match (&admitted.socks_endpoint, slots) {
        (Some(endpoint), Some(slots)) => Some(TorAccess { endpoint, slots }),
        _ => None,
    };
    let http = kyubi_net::make_http_client(
        admitted.permit,
        ClientInputs {
            tor,
            os_revocation: admitted.os_revocation,
            gate: admitted.gate,
            // The core read the URL's scheme (NP-3); kyubi-net uses it for a
            // user-proxy permit alone.
            proxy: match spec.network {
                NetworkPolicy::Proxy { url, .. } => Some(url),
                _ => None,
            },
            key_exchange: spec.key_exchange,
            no_redirects: false,
        },
    )
    .map_err(BuildError::Http)?;
    let downloads = http.downloads();
    // Held by the client, whose stores can open no database without it.
    let databases = databases::open(spec.dirs, spec.store_key).await?;
    let (stores, index, crypto) = open_stores(spec, databases.clone()).await?;
    // `None` asks nothing of the network in `build()`; the version is set
    // below, before anything syncs. Discovery takes it after the core has
    // judged the discovered host.
    let version_builder = match (discover, spec.versions) {
        (false, Versions::Discover) => VersionBuilder::Discover,
        (true, _) | (false, Versions::Stored) => VersionBuilder::None,
    };
    let builder = Client::builder();
    let builder = if discover {
        builder.server_name_or_homeserver_url(spec.homeserver)
    } else {
        builder.homeserver_url(spec.homeserver)
    };
    let client = builder
        .respect_login_well_known(false)
        .http_client(http.into_reqwest())
        .media_fetcher(Arc::new(AuthenticatedMedia::default()))
        .store_config(stores)
        .cross_process_store_config(store_locks())
        .sliding_sync_version_builder(version_builder)
        .handle_refresh_tokens()
        // Every account gets a cross-signing identity and a key backup, and
        // downloads backed-up keys as `security.encryption.backup_download` says
        // (accounts-and-crypto.md, Settings fixed when the Client is built).
        // The onboarding client makes neither by itself: the SDK would start
        // on them as the login is answered, before `login_password` has seen
        // whose account it is.
        .with_encryption_settings(EncryptionSettings {
            auto_enable_cross_signing: matches!(spec.stage, Stage::Account),
            auto_enable_backups: matches!(spec.stage, Stage::Account),
            backup_download_strategy: spec.backup_download.strategy(),
        })
        // MSC4153: the account's `security.encryption.send_to` and
        // `security.encryption.receive_from` (matrix-sdk.md, Building a Client; D135).
        .with_room_key_recipient_strategy(spec.send_to.strategy())
        .with_decryption_settings(DecryptionSettings {
            sender_device_trust_requirement: spec.receive_from.requirement(),
        })
        .with_enable_share_history_on_invite(true)
        // `messages.threads.subscriptions` at account start.
        .with_threading_support(spec.threading.support())
        // The SDK's default today, said here because the navigator's latest
        // messages rest on it (D175): with it on, every synced room without
        // a message to show would ask the homeserver for older ones.
        .with_enable_automatic_back_pagination(false)
        .build()
        .await
        .map_err(|e| match e {
            ClientBuildError::SlidingSyncVersion(_) => BuildError::Unsupported,
            other => BuildError::Build(other),
        })?;
    client.add_event_handler_context(databases);
    if discover {
        // The host `.well-known` named, or the one first contacted when
        // there was none: the core judges it before anything is sent to
        // it. Its permits are not kept; the client already holds the
        // route's.
        let resolved = url_parts(client.homeserver().as_str(), "homeserver")?;
        tell(&resolved.host);
        let _admitted = decide(spec, &resolved)?;
    }
    if discover || spec.versions == Versions::Stored {
        // Discovery asks the server it resolved; a restore takes the store's
        // answer, or the server's when it holds none. The SDK's own choice
        // between the stable and the unstable version follows, as
        // `Discover` makes it in `build()`.
        let supported = if discover {
            // With the retry limit `build()` gives its own `/versions` and
            // `.well-known` requests, `RequestConfig::short_retry()`: the
            // client's default retries a failing server for up to 15
            // minutes (`make_backoff`).
            client
                .fetch_server_versions(Some(matrix_sdk::config::RequestConfig::short_retry()))
                .await
                .map(|response| response.as_supported_versions())
        } else {
            client.supported_versions().await
        }
        .map_err(BuildError::Versions)?;
        let version = VersionBuilder::Discover
            .build(Some(&supported))
            .map_err(|_none| BuildError::Unsupported)?;
        client.set_sliding_sync_version(version);
    }
    let beside = Beside {
        index,
        history: HistoryParts::new(Arc::clone(&crypto), downloads),
        backup: BackupParts::new(crypto.backup_rooms().clone(), Arc::clone(&crypto)),
        trust: crypto,
    };
    Ok((client, beside))
}

/// What the account's actor holds beside the client it was made with.
#[derive(Clone, Debug)]
pub struct Beside {
    /// The message index that follows the client's event cache (D890).
    pub index: MessageIndex,
    /// What sharing history needs (D1103).
    pub history: HistoryParts,
    /// Which rooms' keys go to the key backup (D1421).
    pub backup: BackupParts,
    /// The account's key store, with Kyubi's own record of its keys (D1414).
    pub trust: Arc<TrustStore>,
}

/// How the stores tell this process from another one with the same account:
/// as the SDK's builder does by itself. Kyubi runs once for each data folder.
fn store_locks() -> CrossProcessLockConfig {
    CrossProcessLockConfig::multi_process("main")
}

/// Opens the account's stores under its key, the state and the keys in one
/// directory and what can be fetched again in the other: what the SDK's
/// `sqlite_store_with_config_and_cache_path` does (matrix-sdk 0.20.1,
/// `client/builder/mod.rs`, `build_store_config`), but that the message
/// index stands between the event cache and its store, and Kyubi's record of
/// the account's keys before the key store (D1415).
///
/// A database from before matrix-sdk 0.21 never gives the disk space of what
/// is deleted back. `convert_to_incremental_auto_vacuum` would write it once
/// more for that, and is left off: it can lose the database (D1171).
async fn open_stores(
    spec: &ClientSpec<'_>,
    databases: databases::Held,
) -> Result<(StoreConfig, MessageIndex, Arc<TrustStore>), BuildError> {
    let kept = SqliteStoreConfig::with_low_memory_config(&spec.dirs.sdk)
        .key(Some(spec.store_key.as_bytes()));
    let cached = kept.clone().path(&spec.dirs.cache);
    let (state, crypto, events, media) = tokio::try_join!(
        SqliteStateStore::open_with_config(&kept),
        SqliteCryptoStore::open_with_config(&kept),
        SqliteEventCacheStore::open_with_config(&cached),
        SqliteMediaStore::open_with_config(&cached),
    )
    .map_err(|e| BuildError::Build(e.into()))?;
    let index = MessageIndex::open_held(&spec.dirs.cache, Some(databases)).await;
    let crypto = Arc::new(TrustStore::new(crypto, spec.store_key.again()));
    let stores = StoreConfig::new(store_locks())
        .state_store(state)
        .crypto_store(Arc::clone(&crypto))
        .event_cache_store(index.watch(events))
        .media_store(media);
    Ok((stores, index, crypto))
}

/// Logging in failed.
#[derive(Debug, thiserror::Error)]
pub enum LoginError {
    /// The client could not be built.
    #[error("the client could not be built")]
    Build(#[source] BuildError),
    /// The server refused the login.
    #[error("the server refused the login")]
    Rejected(#[source] Box<matrix_sdk::Error>),
    /// The server refused what the browser brought back.
    #[error("the server refused the browser's answer")]
    GrantRejected(#[source] Box<matrix_sdk::Error>),
    /// The server had not answered the login in time.
    #[error("the server did not answer the login")]
    TimedOut,
    /// The server did not say which logins it offers.
    #[error("the server did not say which logins it offers")]
    Offers,
    /// The server gave no page for a login through the browser.
    #[error("the server gave no login page")]
    Page,
    /// The login returned no session to keep.
    #[error("the login produced no session")]
    NoSession,
    /// The server accepted the login, and what follows it failed: the
    /// server holds the new device.
    #[error("the account could not be set up after the login")]
    Accepted(#[source] Box<LoginError>),
    /// The server logged in another user than the whole user ID that was
    /// typed. `signed_out` says whether its new device was signed out again.
    #[error("the server logged in another user than the one typed")]
    OtherUser {
        /// Whether the server took the logout of the new device.
        signed_out: bool,
    },
    /// Restoring the session on the account's own client failed.
    #[error("the session could not be restored")]
    Restore(#[source] Box<matrix_sdk::Error>),
}

/// The homeserver URL resolved at login, as the registry records it: the
/// URL the user typed when the client's homeserver is that URL, so an
/// account added by URL keeps it as written, and otherwise the URL
/// discovery resolved the typed server name to.
#[must_use]
pub fn resolved_homeserver(typed: &str, client: &Client) -> String {
    let resolved = client.homeserver();
    match matrix_sdk::reqwest::Url::parse(typed) {
        Ok(url) if url == resolved => typed.to_owned(),
        _ => resolved.to_string(),
    }
}

/// Logs in with a password and returns the account's running client and
/// its session (accounts-and-crypto.md, Adding an account, steps 1 to 5).
/// `spec.homeserver` is what the user typed, a server name or a URL: the
/// onboarding client resolves it, and the account's client is built for
/// the homeserver it resolved to ([`resolved_homeserver`] on the returned
/// client gives the URL to record).
/// The onboarding client logs in, sending no `initial_device_display_name`
/// (D23), and gives the account a cross-signing identity if it has none; it
/// is then dropped, and the account's client is built from the same stores
/// on the account stage, restores the session and sets up the key backup.
/// When `user` is a whole user ID, it is also what the login is checked
/// against: a server that answers with another user's session has the new
/// device signed out again, and nothing is created on that user's account.
/// The attempt's store directories stay, as after any failed add.
/// `tell` hears each host before the first request to it, the server part
/// of `user` when it is a whole user ID, and the server part of the user ID
/// the server answered with, each without a port.
///
/// # Errors
///
/// When the onboarding client cannot be built or the server refuses the
/// login; [`LoginError::OtherUser`] when it logged in another user than the
/// one typed; and [`LoginError::Accepted`] when the server accepted it and
/// the session is missing, or the account's client cannot be built or
/// restored.
pub async fn login_password(
    spec: &ClientSpec<'_>,
    user: &str,
    password: &str,
    tell: TellHost<'_>,
) -> Result<(Client, StoredSession), LoginError> {
    if let Ok(typed) = ruma::UserId::parse(user) {
        tell(typed.server_name().host());
    }
    let client = login::onboard(spec, tell)
        .await
        .map_err(LoginError::Build)?;
    login::password(&client, user, password).await?;
    let (Some(session), Some(given)) = (login::stored_session(&client), client.user_id()) else {
        return Err(LoginError::Accepted(Box::new(LoginError::NoSession)));
    };
    tell(given.server_name().host());
    if user.starts_with('@') && !kyubi_core::add_account::same_user(user, given.as_str()) {
        let signed_out = sign_out(&client).await;
        return Err(LoginError::OtherUser { signed_out });
    }
    login::publish(&client, Some(password)).await;
    // The homeserver discovery resolved, which the core admitted; the
    // account's client talks to it and the registry records it.
    let homeserver = resolved_homeserver(spec.homeserver, &client);
    drop(client);
    // The onboarding attempt is over: its throwaway slot goes
    // (privacy-and-security.md, Onboarding).
    if let Some(lease) = spec.tor {
        lease.remove_throwaway();
    }
    let account = ClientSpec {
        homeserver: &homeserver,
        stage: Stage::Account,
        ..*spec
    };
    let (client, _unattended) = restore(&account, session.clone())
        .await
        .map_err(|e| LoginError::Accepted(Box::new(e)))?;
    Ok((client, session))
}

/// Signs a new device out again, and says whether the server confirmed it.
/// The SDK asks again for as long as the server answers with a failure of
/// its own, so the wait has an end here.
async fn sign_out(client: &Client) -> bool {
    tokio::time::timeout(SIGN_OUT_LIMIT, client.logout())
        .await
        .is_ok_and(|answer| answer.is_ok())
}

/// Builds the account's client on the account stage and restores a stored
/// session into it, once. What comes beside it is for the account's actor.
///
/// # Errors
///
/// When the client cannot be built or the session not restored.
pub async fn restore(
    spec: &ClientSpec<'_>,
    session: impl Into<AuthSession>,
) -> Result<(Client, Beside), LoginError> {
    let (client, beside) = build_client_telling(spec, &|_host| {})
        .await
        .map_err(LoginError::Build)?;
    client
        .restore_session(session)
        .await
        .map_err(|e| LoginError::Restore(Box::new(e)))?;
    Ok((client, beside))
}

impl fmt::Debug for ClientSpec<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientSpec")
            .field("network", self.network)
            .field("harness_entries", &self.harness.len())
            .field("backup_download", &self.backup_download)
            .field("receive_from", &self.receive_from)
            .field("send_to", &self.send_to)
            .field("threading", &self.threading)
            .field("versions", &self.versions)
            .finish_non_exhaustive()
    }
}
