// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Fetching lists of VPN exits and drawing from them
//! ([D1390, D1391](../../../docs/architecture.md#decision-records);
//! [verification.md §234](../../../docs/verification.md#234-vpn-exits)).
//!
//! A list is asked for when the user presses for it and at no other time,
//! and only through the VPN whose list it is: by way of the proxy that the
//! server the computer is connected to runs inside the tunnel, which the
//! core names (VX-2). There is no second way, so without the VPN nothing is
//! fetched. The answer is read as `crate::exit_lists` says and kept sealed.

use std::io::Read as _;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use futures_util::future::BoxFuture;
use kyubi_core::egress::{
    Destination, EgressPermit, EgressSettings, NetworkPolicy as Policy, Stage, Transport, route,
};
use kyubi_core::vpn_exits::{Endpoint, FetchLists, LIST_BYTES, Rules, fetch_route};
use kyubi_net::{ClientInputs, DownloadError, KeyExchange};
use tokio::sync::oneshot;

use super::manager::{Manager, Shared};
use crate::exit_lists::{NotTaken, read_list};
use crate::log_events;
use crate::storage::exits::{ExitSource, KeptList, ListFacts, Seeker};
use crate::storage::{BookError, NetworkPolicy, SealError};

/// How long a list may take to come.
const FETCH_LIMIT: Duration = Duration::from_secs(30);

/// Where a provider has its list (D1391, looked at 2027-01-01).
#[must_use]
pub const fn list_url(source: ExitSource) -> Option<&'static str> {
    match source {
        ExitSource::Mullvad => Some("https://api.mullvad.net/network/v1-beta1/socks-proxies"),
        ExitSource::Ivpn => Some("https://api.ivpn.net/v5/servers/stats"),
        ExitSource::Own => None,
    }
}

/// The host that is asked for a provider's list, for the button that asks.
#[must_use]
pub const fn list_host(source: ExitSource) -> Option<&'static str> {
    match source {
        ExitSource::Mullvad => Some("api.mullvad.net"),
        ExitSource::Ivpn => Some("api.ivpn.net"),
        ExitSource::Own => None,
    }
}

/// Why there is no new list, or no exit. What was kept before stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoExits {
    /// The user's settings don't allow the request.
    NotAllowed,
    /// Nothing answered inside the VPN: it is off, or another one.
    NoTunnel,
    /// The provider's server did not give its list.
    NoAnswer,
    /// What came, or the file, is no list that can be used.
    NotTaken(NotTaken),
    /// The file the user chose could not be read.
    NoFile,
    /// What kyubi keeps of exits could not be read or written.
    NotKept,
}

impl NoExits {
    /// What the log and a snapshot call it.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::NotAllowed => "not_allowed",
            Self::NoTunnel => "no_tunnel",
            Self::NoAnswer => "no_answer",
            Self::NotTaken(NotTaken::TooLarge) => "too_large",
            Self::NotTaken(NotTaken::NothingUsable) => "nothing_usable",
            Self::NotTaken(NotTaken::Unreadable) => "unreadable",
            Self::NoFile => "no_file",
            Self::NotKept => "not_kept",
        }
    }
}

/// One request for a list: whose, the proxy it goes through, the core's
/// permit for it, and the key exchange its TLS offers first.
pub struct ListAsk {
    /// Whose list.
    pub source: ExitSource,
    /// The proxy inside the VPN.
    pub through: Endpoint,
    permit: EgressPermit,
    key_exchange: KeyExchange,
}

/// What asks for a list. The app has [`fetch`]; a test answers by itself.
pub type Fetcher =
    Arc<dyn Fn(ListAsk) -> BoxFuture<'static, Result<Vec<u8>, NoExits>> + Send + Sync>;

/// Asks the provider's server.
pub(super) fn fetcher() -> Fetcher {
    Arc::new(|ask| {
        Box::pin(async move {
            let url = list_url(ask.source).ok_or(NoExits::NotAllowed)?;
            fetch(ask, url).await
        })
    })
}

async fn fetch(ask: ListAsk, url: &str) -> Result<Vec<u8>, NoExits> {
    let proxy = format!(
        "socks5h://{}:{}",
        Ipv4Addr::from(ask.through.addr),
        ask.through.port
    );
    let client = kyubi_net::make_http_client(
        ask.permit,
        ClientInputs {
            proxy: Some(&proxy),
            key_exchange: ask.key_exchange,
            // The button names the host that is asked, and no other is.
            no_redirects: true,
            ..ClientInputs::default()
        },
    )
    .map_err(|_not_built| NoExits::NotAllowed)?;
    let downloads = client.downloads();
    let read = downloads.read_public(url, |read| read <= LIST_BYTES);
    match tokio::time::timeout(FETCH_LIMIT, read).await {
        Ok(Ok(list)) => Ok(list),
        Ok(Err(DownloadError::TooLong)) => Err(NoExits::NotTaken(NotTaken::TooLarge)),
        // The system gives up on an address that nothing answers at after
        // about two minutes, so a tunnel that is off ends here as well.
        Ok(Err(DownloadError::NotReached)) | Err(_) => Err(NoExits::NoTunnel),
        Ok(Err(DownloadError::Status(_) | DownloadError::Failed)) => Err(NoExits::NoAnswer),
    }
}

/// The permit for asking a provider for its list, and the proxy it goes
/// through; none where the settings say no.
fn allowed(
    source: ExitSource,
    setting: FetchLists,
    require_tor: bool,
    key_exchange: KeyExchange,
) -> Option<ListAsk> {
    let permit = route(
        Policy::Proxy,
        Destination::ThirdParty,
        Transport::Tcp,
        Stage::Account,
        true,
        EgressSettings {
            third_party_on: setting == FetchLists::WhenAsked,
            require_tor,
            ipv4_only: false,
        },
    )
    .ok()?;
    let through = fetch_route(setting, true, source.core(), &permit)?;
    Some(ListAsk {
        source,
        through,
        permit,
        key_exchange,
    })
}

/// Reads the file at `path`, and one byte more than a list may have.
fn read_file(path: &std::path::Path) -> Result<Vec<u8>, NoExits> {
    let file = std::fs::File::open(path).map_err(|_named| NoExits::NoFile)?;
    let mut bytes = Vec::new();
    file.take(LIST_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_named| NoExits::NoFile)?;
    Ok(bytes)
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Reads and keeps what came of `source`'s list, and says how that went.
/// Blocking.
fn keep(
    shared: &Shared,
    source: ExitSource,
    came: Result<Vec<u8>, NoExits>,
) -> Result<Vec<ListFacts>, NoExits> {
    let kept = came
        .and_then(|bytes| read_list(source, &bytes).map_err(NoExits::NotTaken))
        .and_then(|exits| {
            let list = KeptList {
                source,
                fetched: now(),
                exits,
            };
            shared
                .book
                .keep_exits(list)
                .and_then(|()| shared.book.exit_lists())
                .map_err(|_unwritten| NoExits::NotKept)
        });
    let exits = kept.as_ref().ok().and_then(|lists| {
        let list = lists.iter().find(|list| list.source == source);
        list.map(|list| list.exits)
    });
    log_events::ended!(
        kept.is_ok(), info | warn,
        name: log_events::EXITS_LIST_TAKEN,
        list = source.word(),
        exits = exits.unwrap_or_default(),
        reason = kept.as_ref().err().map_or("none", |why| why.word())
    );
    kept
}

/// Whether `error` says that no list is known rather than that one could not
/// be read: one sealed under a key that is gone counts as none.
fn none_known(error: &BookError) -> bool {
    matches!(error, BookError::Exits(SealError::Unreadable))
}

impl Manager {
    /// Asks for lists with `fetcher` instead of the providers' servers, for
    /// a test.
    #[must_use]
    pub fn with_exit_fetcher(mut self, fetcher: Fetcher) -> Self {
        self.shared.exit_fetcher = fetcher;
        self
    }

    /// Runs `act` on a blocking thread and answers what it gave.
    fn of_exits<T: Send + 'static>(
        &self,
        act: impl FnOnce(&Shared) -> T + Send + 'static,
    ) -> oneshot::Receiver<T> {
        let (tx, rx) = oneshot::channel();
        let shared = self.shared.clone();
        drop(self.runtime.spawn_blocking(move || {
            let _heard = tx.send(act(&shared));
        }));
        rx
    }

    /// What is known of the kept lists.
    pub fn exit_lists(&self) -> oneshot::Receiver<Result<Vec<ListFacts>, NoExits>> {
        self.of_exits(|shared| match shared.book.exit_lists() {
            Err(error) if none_known(&error) => Ok(Vec::new()),
            lists => lists.map_err(|_unread| NoExits::NotKept),
        })
    }

    /// Fetches the list of `source` through its VPN, since the user pressed
    /// for it in a window of `profile`, whose `network.vpn_exits.fetch_lists`
    /// is `setting`. Answers what is kept afterwards.
    pub fn fetch_exits(
        &self,
        source: ExitSource,
        setting: FetchLists,
        profile: &str,
    ) -> oneshot::Receiver<Result<Vec<ListFacts>, NoExits>> {
        let (tx, rx) = oneshot::channel();
        let of_profile = self.shared.profile_settings(profile);
        let ask = allowed(
            source,
            setting,
            of_profile.require_tor,
            of_profile.key_exchange,
        );
        let shared = self.shared.clone();
        self.runtime.spawn(async move {
            let came = match ask {
                Some(ask) => (shared.exit_fetcher)(ask).await,
                None => Err(NoExits::NotAllowed),
            };
            let kept = tokio::task::spawn_blocking(move || keep(&shared, source, came)).await;
            let _heard = tx.send(kept.unwrap_or(Err(NoExits::NotKept)));
        });
        rx
    }

    /// Takes the file at `path` as the user's own list. Answers what is kept
    /// afterwards.
    pub fn load_exits(&self, path: PathBuf) -> oneshot::Receiver<Result<Vec<ListFacts>, NoExits>> {
        self.of_exits(move |shared| keep(shared, ExitSource::Own, read_file(&path)))
    }

    /// Forgets the list of `source`, and which of its exits were used.
    /// Answers what is kept afterwards.
    pub fn forget_exits(
        &self,
        source: ExitSource,
    ) -> oneshot::Receiver<Result<Vec<ListFacts>, NoExits>> {
        self.of_exits(move |shared| {
            let forgotten = shared.book.forget_exits(source);
            log_events::ended!(
                forgotten.is_ok(), info | warn,
                name: log_events::EXITS_LIST_FORGOTTEN,
                list = source.word(),
                ok = forgotten.is_ok()
            );
            forgotten
                .and_then(|()| shared.book.exit_lists())
                .map_err(|_unwritten| NoExits::NotKept)
        })
    }

    /// Draws an exit of `source`'s list for `seeker` by `rules`, and holds
    /// it for them. None where the list has none left that they may have.
    pub fn draw_exit(
        &self,
        source: ExitSource,
        seeker: Seeker,
        rules: Rules,
    ) -> oneshot::Receiver<Result<Option<NetworkPolicy>, NoExits>> {
        self.of_exits(move |shared| {
            let drawn = match crate::storage::keys::random_seed() {
                Ok(seed) => shared
                    .book
                    .draw_exit(source, seeker, &rules, seed)
                    .map_err(|_unread| NoExits::NotKept),
                Err(_no_randomness) => Err(NoExits::NotKept),
            };
            log_events::ended!(
                drawn.is_ok(), info | warn,
                name: log_events::EXITS_DRAWN,
                list = source.word(),
                found = matches!(drawn, Ok(Some(_))),
                ok = drawn.is_ok()
            );
            drawn
        })
    }

    /// Holds no exit for `seeker` any more, which was closed.
    pub fn release_exit(&self, seeker: Seeker) {
        drop(self.of_exits(move |shared| shared.book.release_exit(seeker)));
    }
}

#[cfg(test)]
#[path = "exits_tests.rs"]
mod tests;
