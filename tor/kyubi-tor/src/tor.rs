// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The arti side: the one `TorClient`, its configuration, one
//! `isolated_client()` per slot, and the opener the bridge calls
//! ([privacy-and-security.md, The kyubi-tor helper](../../docs/privacy-and-security.md#the-kyubi-tor-helper)).

use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use arti_client::config::{CfgPath, TorClientConfigBuilder};
use arti_client::{
    BootstrapBehavior, DataStream, ErrorKind, HasKind, StreamPrefs, TorClient, TorClientConfig,
};
use kyubi_socks::handshake::{Authorized, ConnectOutcome};
use kyubi_socks::host::Host;
use tokio::sync::{Semaphore, watch};
use tor_linkspec::HasAddrs as _;
use tor_proto::client::stream::{ClientDataStreamCtrl, ClientStreamCtrl as _};
use tor_rtcompat::PreferredRuntime;

use crate::bridge::{Opened, Opener};
use crate::protocol::Hop;

/// The connection cap per slot
/// ([privacy-and-security.md](../../docs/privacy-and-security.md#the-socks5-subset)).
pub(crate) const SLOT_CONNECTION_CAP: usize = 256;

/// The arti client the helper runs.
pub(crate) type Tor = TorClient<PreferredRuntime>;

/// Where arti keeps its state and cache, from `--state-dir` and
/// `--cache-dir`, and the network it joins.
#[derive(Clone, Debug)]
pub(crate) struct Base {
    /// `--state-dir`.
    pub(crate) state_dir: PathBuf,
    /// `--cache-dir`.
    pub(crate) cache_dir: PathBuf,
    /// The configuration every `configure` starts from: an empty object,
    /// which is arti's defaults and the public Tor network, or, in a build
    /// with the `test-network` feature, the private network's file.
    pub(crate) network: serde_json::Map<String, serde_json::Value>,
}

/// Why a configuration was refused. The texts are arti's, which name the
/// option, never a value kyubi put there (inferred from tor-config's
/// `ConfigBuildError`).
#[derive(Debug)]
pub(crate) struct ConfigError(pub(crate) String);

/// The client's configuration for one `configure` message. It is built
/// through the configuration builder's serde form, so the bridge lines and
/// transports take arti's own parsing, then the directories are set as
/// `TorClientConfigBuilder::from_directories` sets them (arti-client 0.48.0
/// `config.rs`: `storage().cache_dir(..)` and `state_dir(..)` as literal
/// paths).
pub(crate) fn config(
    base: &Base,
    bridges: &[String],
    transports: &BTreeMap<String, String>,
) -> Result<TorClientConfig, ConfigError> {
    let mut object = base.network.clone();
    let transports: Vec<serde_json::Value> = transports
        .iter()
        .map(|(name, path)| {
            serde_json::json!({ "protocols": [name], "path": path, "run_on_startup": false })
        })
        .collect();
    let mut section = match object.remove("bridges") {
        Some(serde_json::Value::Object(existing)) => existing,
        _ => serde_json::Map::new(),
    };
    if !bridges.is_empty() {
        section.insert("bridges".to_owned(), serde_json::json!(bridges));
        section.insert("enabled".to_owned(), serde_json::json!(true));
    }
    if !transports.is_empty() {
        section.insert(
            "transports".to_owned(),
            serde_json::Value::Array(transports),
        );
    }
    object.insert("bridges".to_owned(), serde_json::Value::Object(section));
    object.remove("storage");
    let mut builder: TorClientConfigBuilder =
        serde_json::from_value(serde_json::Value::Object(object))
            .map_err(|e| ConfigError(format!("the configuration does not parse: {e}")))?;
    builder
        .storage()
        .cache_dir(CfgPath::new_literal(&base.cache_dir))
        .state_dir(CfgPath::new_literal(&base.state_dir));
    builder
        .build()
        .map_err(|e| ConfigError(format!("the configuration is refused: {e}")))
}

/// Makes the client, unbootstrapped, bootstrapping on demand.
pub(crate) async fn create(config: TorClientConfig) -> Result<Arc<Tor>, arti_client::Error> {
    TorClient::builder()
        .config(config)
        .bootstrap_behavior(BootstrapBehavior::OnDemand)
        .create_unbootstrapped_async()
        .await
}

/// One registered slot.
struct SlotEntry {
    client: Arc<Tor>,
    closed: watch::Sender<bool>,
    cap: Arc<Semaphore>,
    /// The streams opened for the slot, oldest first. Each is gone once its
    /// stream is, and holds neither the stream nor its circuit (D1351).
    streams: Vec<Weak<ClientDataStreamCtrl>>,
}

/// The slots' isolated clients, keyed by slot ID. The credential map lives
/// beside it, in the bridge's `Mutex<CredentialMap>`.
#[derive(Clone, Default)]
pub(crate) struct Slots {
    inner: Arc<Mutex<HashMap<u64, SlotEntry>>>,
    /// Whether the client was ever given bridges. A circuit made through one
    /// may outlive the configuration that had it, so this is never unset.
    bridged: Arc<AtomicBool>,
}

impl Slots {
    /// Registers a slot's isolated client.
    pub(crate) fn add(&self, slot: u64, client: Arc<Tor>) {
        let entry = SlotEntry {
            client,
            closed: watch::channel(false).0,
            cap: Arc::new(Semaphore::new(SLOT_CONNECTION_CAP)),
            streams: Vec::new(),
        };
        if let Some(old) = self.inner.lock().unwrap().insert(slot, entry) {
            old.closed.send_replace(true);
        }
    }

    /// Drops a slot and closes its open streams. Whether it existed.
    pub(crate) fn remove(&self, slot: u64) -> bool {
        match self.inner.lock().unwrap().remove(&slot) {
            Some(entry) => {
                entry.closed.send_replace(true);
                true
            }
            None => false,
        }
    }

    /// The client goes, or may go, through bridges from now on.
    pub(crate) fn uses_bridges(&self) {
        self.bridged.store(true, Ordering::Release);
    }

    /// Whether it was said that the client goes through bridges.
    pub(crate) fn has_bridges(&self) -> bool {
        self.bridged.load(Ordering::Acquire)
    }

    /// Notes a stream that was just opened for a slot.
    fn opened(&self, slot: u64, stream: &DataStream) {
        let Some(ctrl) = stream.client_stream_ctrl() else {
            return;
        };
        if let Some(entry) = self.inner.lock().unwrap().get_mut(&slot) {
            entry.streams.retain(|stream| stream.strong_count() > 0);
            entry.streams.push(Arc::downgrade(ctrl));
        }
    }

    /// The circuits that a slot's open streams use, each once and that of the
    /// newest stream first, as arti has them in memory. None for a slot that
    /// does not exist.
    pub(crate) fn circuits(&self, slot: u64) -> Vec<Vec<Hop>> {
        let streams: Vec<_> = {
            let slots = self.inner.lock().unwrap();
            let entry = slots.get(&slot);
            let streams = entry
                .into_iter()
                .flat_map(|entry| entry.streams.iter().rev());
            streams.filter_map(Weak::upgrade).collect()
        };
        let mut seen = Vec::new();
        for tunnel in streams.iter().filter_map(|stream| stream.tunnel()) {
            if !tunnel.is_closed() && !seen.iter().any(|known| Arc::ptr_eq(known, &tunnel)) {
                seen.push(tunnel);
            }
        }
        let bridged = self.has_bridges();
        seen.iter()
            .flat_map(|tunnel| tunnel.all_paths())
            .map(|path| {
                let hops = path.iter().map(|hop| {
                    let relay = hop.as_chan_target()?;
                    Some(relay.addrs().map(|at| at.ip()).collect())
                });
                told(bridged, hops)
            })
            .collect()
    }
}

/// A circuit's hops as they are told: those of a relay with its addresses,
/// one without as the onion service's part, and the first relay as a bridge
/// without its address where bridges are in use.
fn told(bridged: bool, hops: impl Iterator<Item = Option<Vec<IpAddr>>>) -> Vec<Hop> {
    hops.enumerate()
        .map(|(at, relay)| match relay {
            Some(_) if at == 0 && bridged => Hop::Bridge,
            Some(mut addresses) => {
                addresses.sort();
                addresses.dedup();
                Hop::Relay { addresses }
            }
            None => Hop::Onion,
        })
        .collect()
}

/// Opens streams through the slots' clients.
pub(crate) struct ArtiOpener {
    slots: Slots,
    prefs: StreamPrefs,
}

impl ArtiOpener {
    /// An opener over `slots`. Every stream may go to an onion service
    /// (privacy-and-security.md, Onion homeservers).
    pub(crate) fn new(slots: Slots) -> Self {
        let mut prefs = StreamPrefs::new();
        prefs.connect_to_onion_services(arti_client::config::BoolOrAuto::Explicit(true));
        Self { slots, prefs }
    }
}

impl Opener for ArtiOpener {
    type Stream = DataStream;

    async fn open(&self, grant: Authorized) -> Result<Opened<DataStream>, ConnectOutcome> {
        let slot = grant.slot().id;
        let (client, closed, cap) = {
            let slots = self.slots.inner.lock().unwrap();
            let entry = slots.get(&slot).ok_or(ConnectOutcome::Failed)?;
            (
                Arc::clone(&entry.client),
                entry.closed.subscribe(),
                Arc::clone(&entry.cap),
            )
        };
        let permit = cap
            .try_acquire_owned()
            .map_err(|_full| ConnectOutcome::Failed)?;
        let target = (target_host(grant.host())?, grant.port());
        let stream = client
            .connect_with_prefs(target, &self.prefs)
            .await
            .map_err(|e| outcome(e.kind()))?;
        self.slots.opened(slot, &stream);
        Ok(Opened {
            stream,
            closed,
            permit,
        })
    }
}

/// The host as arti takes it: text, never a resolved address. A domain name
/// stays a name, which the exit or the onion service resolves; an IP
/// literal becomes its text, which arti parses as an IP (arti-client 0.48.0
/// `address.rs`, `impl FromStr for Host`). arti takes a name as text alone,
/// and whether bytes are text is the standard library's to say (EX-3 of
/// [verification.md](../../../docs/verification.md#exception-classes)), so a
/// request for any other name fails. The core has granted it by then: a slot
/// for one destination stays pinned to that name, which nothing could have
/// reached.
pub(crate) fn target_host(host: &Host) -> Result<String, ConnectOutcome> {
    match host {
        Host::Domain(name) => {
            String::from_utf8(name.clone()).map_err(|_bad| ConnectOutcome::Failed)
        }
        Host::V4(octets) => Ok(Ipv4Addr::from(*octets).to_string()),
        Host::V6(octets) => Ok(Ipv6Addr::from(*octets).to_string()),
    }
}

/// Which of arti's connect errors count as "host unreachable" (`X'04'`);
/// every other is general failure (`X'01'`). A choice over a library type
/// (`tor_error::ErrorKind` 0.48.0), kept here, outside the verified crate,
/// and kept minimal: only the kinds whose documentation says the
/// destination, not Tor or the helper, could not be reached.
pub(crate) fn outcome(kind: ErrorKind) -> ConnectOutcome {
    match kind {
        ErrorKind::RemoteHostNotFound
        | ErrorKind::RemoteHostResolutionFailed
        | ErrorKind::RemoteConnectionRefused
        | ErrorKind::RemoteNetworkFailed
        | ErrorKind::RemoteNetworkTimeout
        | ErrorKind::OnionServiceNotFound
        | ErrorKind::OnionServiceNotRunning
        | ErrorKind::OnionServiceConnectionFailed => ConnectOutcome::HostUnreachable,
        _ => ConnectOutcome::Failed,
    }
}

/// Reads the private network's configuration (the `test-network` feature):
/// a JSON object in the form of `arti_client::TorClientConfig`'s builder.
#[cfg(feature = "test-network")]
pub(crate) fn read_network(
    path: &Path,
) -> Result<serde_json::Map<String, serde_json::Value>, ConfigError> {
    let text = std::fs::read_to_string(path)
        .map_err(|_io| ConfigError("the test network file cannot be read".to_owned()))?;
    match serde_json::from_str(&text) {
        Ok(serde_json::Value::Object(map)) => Ok(map),
        _ => Err(ConfigError(
            "the test network file is not a JSON object".to_owned(),
        )),
    }
}

/// The base without a test network: arti's own defaults.
pub(crate) fn base(state_dir: &Path, cache_dir: &Path) -> Base {
    Base {
        state_dir: state_dir.to_owned(),
        cache_dir: cache_dir.to_owned(),
        network: serde_json::Map::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_stay_text() {
        assert_eq!(
            target_host(&Host::Domain(b"hs.test".to_vec())),
            Ok("hs.test".to_owned())
        );
        assert_eq!(
            target_host(&Host::V4([127, 0, 0, 1])),
            Ok("127.0.0.1".to_owned())
        );
        let mut v6 = [0u8; 16];
        v6[15] = 1;
        assert_eq!(target_host(&Host::V6(v6)), Ok("::1".to_owned()));
        assert_eq!(
            target_host(&Host::Domain(vec![0xff, 0xfe])),
            Err(ConnectOutcome::Failed)
        );
    }

    #[test]
    fn only_destination_errors_are_unreachable() {
        assert_eq!(
            outcome(ErrorKind::RemoteHostNotFound),
            ConnectOutcome::HostUnreachable
        );
        assert_eq!(
            outcome(ErrorKind::OnionServiceNotFound),
            ConnectOutcome::HostUnreachable
        );
        assert_eq!(outcome(ErrorKind::TorAccessFailed), ConnectOutcome::Failed);
        assert_eq!(
            outcome(ErrorKind::ExitPolicyRejected),
            ConnectOutcome::Failed
        );
        assert_eq!(outcome(ErrorKind::Internal), ConnectOutcome::Failed);
    }

    #[test]
    fn a_bridge_is_told_without_its_address() {
        let relay = |last: u8| Some(vec![IpAddr::from([192, 0, 2, last])]);
        let known = |last: u8| Hop::Relay {
            addresses: vec![IpAddr::from([192, 0, 2, last])],
        };
        let path = || [relay(1), relay(2), relay(3), None].into_iter();
        assert_eq!(
            told(false, path()),
            [known(1), known(2), known(3), Hop::Onion]
        );
        assert_eq!(
            told(true, path()),
            [Hop::Bridge, known(2), known(3), Hop::Onion]
        );
        let twice = [Some(vec![[192, 0, 2, 1].into(); 2])].into_iter();
        assert_eq!(told(false, twice), [known(1)]);
    }

    #[test]
    fn an_unknown_slot_has_no_circuit() {
        assert_eq!(Slots::default().circuits(1), Vec::<Vec<Hop>>::new());
    }

    #[test]
    fn a_default_configuration_builds_with_the_given_directories() {
        let dir = std::env::temp_dir().join("kyubi-tor-config-test");
        let base = base(&dir.join("state"), &dir.join("cache"));
        config(&base, &[], &BTreeMap::new()).expect("arti's defaults build");
    }

    #[test]
    fn a_bridge_line_that_does_not_parse_is_refused() {
        let dir = std::env::temp_dir().join("kyubi-tor-config-test");
        let base = base(&dir.join("state"), &dir.join("cache"));
        let bad = vec!["not a bridge line".to_owned()];
        config(&base, &bad, &BTreeMap::new()).expect_err("a bad bridge line");
    }
}
