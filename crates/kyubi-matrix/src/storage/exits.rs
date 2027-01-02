// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The lists of VPN exits, `<data>/exits.enc`, and which exit an account has
//! or had ([D1390, D1391](../../../docs/architecture.md#decision-records)),
//! sealed under the state key (D32).
//!
//! This module converts: lists and accounts into what the core draws from
//! (`kyubi_core::vpn_exits`), and the core's answer back into an account's
//! network policy. [`AccountBook`](super::book::AccountBook) holds the file
//! and the registry, and asks the core under one lock.

use std::collections::HashMap;
use std::fmt;
use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use kyubi_core::vpn_exits::{Country, Endpoint, Exit, ExitChange, ExitList, Other, Rules};
use serde::{Deserialize, Serialize};

use super::keys::StateKey;
use super::registry::{NetworkPolicy, Registry};
use super::sealed::{Purpose, SealError, read_sealed, write_sealed};
use super::secrets::AcctId;

/// The file's name under `<data>`.
pub const EXITS_FILE: &str = "exits.enc";

/// The document's format version.
const VERSION: u32 = 1;

/// The port of a SOCKS5 proxy whose address names none.
pub(crate) const SOCKS_PORT: u16 = 1080;

/// Whose list an exit is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExitSource {
    /// Mullvad's.
    Mullvad,
    /// IVPN's.
    Ivpn,
    /// The user's own, loaded from a file.
    Own,
}

impl ExitSource {
    /// Each of them, as the sheet lists them.
    pub const ALL: [Self; 3] = [Self::Mullvad, Self::Ivpn, Self::Own];

    /// The list as the core names it.
    #[must_use]
    pub const fn core(self) -> ExitList {
        match self {
            Self::Mullvad => ExitList::Mullvad,
            Self::Ivpn => ExitList::Ivpn,
            Self::Own => ExitList::Own,
        }
    }

    /// The word for it in the log and in snapshots.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Mullvad => "mullvad",
            Self::Ivpn => "ivpn",
            Self::Own => "own",
        }
    }
}

/// Whom an exit is drawn for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Seeker {
    /// An account.
    Account(AcctId),
    /// A form for an account that is not there yet.
    Form(u64),
}

impl Seeker {
    /// A form nothing was drawn for yet.
    #[must_use]
    pub fn form() -> Self {
        static FORMS: AtomicU64 = AtomicU64::new(0);
        Self::Form(FORMS.fetch_add(1, Ordering::Relaxed))
    }

    const fn acct(self) -> Option<AcctId> {
        match self {
            Self::Account(acct) => Some(acct),
            Self::Form(_) => None,
        }
    }
}

/// What an account's settings say of its exit (`network.vpn_exits`), as they
/// resolve for it.
#[derive(Clone, PartialEq, Eq)]
pub struct ExitSettings {
    /// Which exits it may have.
    pub rules: Rules,
    /// When it gets another by itself.
    pub change: ExitChange,
}

/// Settings nobody read: nothing is drawn by them, and nothing changes.
impl Default for ExitSettings {
    fn default() -> Self {
        Self {
            rules: Rules::Unread,
            change: ExitChange::Unread,
        }
    }
}

impl fmt::Debug for ExitSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExitSettings").finish_non_exhaustive()
    }
}

/// What the sheet says of a kept list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListFacts {
    /// Whose it is.
    pub source: ExitSource,
    /// When it was fetched or loaded, in seconds since 1970.
    pub fetched: u64,
    /// How many exits it has.
    pub exits: usize,
    /// How many of them it says are up.
    pub up: usize,
    /// In how many countries they stand.
    pub countries: usize,
}

/// The exits that were drawn and that no account has yet, by whom they are
/// for. In memory alone.
///
/// Whoever holds one got it while nobody else had or held it, and nobody
/// else gets it from then on. Only a form and the account that is being
/// added with it may hold the same one.
#[derive(Default)]
pub(super) struct Drawn(HashMap<Seeker, Other>);

impl Drawn {
    pub(super) fn hold(&mut self, seeker: Seeker, exit: Other) {
        self.0.insert(seeker, exit);
    }

    pub(super) fn release(&mut self, seeker: Seeker) {
        self.0.remove(&seeker);
    }

    pub(super) fn of(&self, seeker: Seeker) -> Option<Endpoint> {
        self.0.get(&seeker).map(|exit| exit.at)
    }

    /// What is held for anybody but `seeker`, which counts as theirs.
    pub(super) fn others(&self, seeker: Seeker) -> impl Iterator<Item = Other> {
        let others = self.0.iter().filter(move |(of, _)| **of != seeker);
        others.map(|(_, exit)| *exit)
    }
}

/// What an account's registry entry keeps of the exit it has, beside its
/// address: whose list it is of and what that list says of it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExitMark {
    /// Whose list it came from.
    pub list: ExitSource,
    /// The list's name for it.
    pub name: String,
    /// The two letters of its country, in capitals.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    /// Its city.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub city: Option<String>,
}

impl ExitMark {
    /// What the page calls it: its name without the provider's domain, and
    /// where it stands.
    #[must_use]
    pub fn words(&self) -> String {
        let name = short_name(&self.name);
        let place: Vec<&str> = [self.city.as_deref(), self.country.as_deref()]
            .into_iter()
            .flatten()
            .collect();
        match (name.is_empty(), place.is_empty()) {
            (false, false) => format!("{name} ({})", place.join(", ")),
            (false, true) => name.to_owned(),
            (true, false) => place.join(", "),
            (true, true) => "an exit without a name".to_owned(),
        }
    }
}

impl fmt::Debug for ExitMark {
    // Where an account leaves from is nobody's business; Debug says whose
    // list it is of.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExitMark")
            .field("list", &self.list)
            .finish_non_exhaustive()
    }
}

/// `name` without its provider's domain.
fn short_name(name: &str) -> &str {
    [".relays.mullvad.net", ".gw.ivpn.net"]
        .iter()
        .find_map(|domain| name.strip_suffix(domain))
        .unwrap_or(name)
}

/// One exit of a kept list.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptExit {
    /// The address of its proxy, inside the VPN.
    pub address: Ipv4Addr,
    /// The proxy's port.
    pub port: u16,
    /// The list's name for it: for a provider's list a host name.
    pub name: String,
    /// The two letters of its country, in capitals.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    /// Its city.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub city: Option<String>,
    /// Whether the list says that it works.
    pub up: bool,
}

impl fmt::Debug for KeptExit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeptExit").finish_non_exhaustive()
    }
}

impl KeptExit {
    /// Its address as the core reads it.
    #[must_use]
    pub fn at(&self) -> Endpoint {
        Endpoint {
            addr: u32::from(self.address),
            port: self.port,
        }
    }

    /// It as one that somebody has.
    pub(super) fn held(&self) -> Other {
        Other {
            at: self.at(),
            country: country(self.country.as_deref()),
            now: true,
        }
    }

    fn core(&self) -> Exit {
        Exit {
            at: self.at(),
            country: country(self.country.as_deref()),
            up: self.up,
        }
    }

    /// The network policy of an account that leaves through it. The host's
    /// name is resolved at the exit (`socks5h`).
    pub(super) fn policy(&self, list: ExitSource) -> NetworkPolicy {
        NetworkPolicy::Proxy {
            url: format!("socks5h://{}:{}", self.address, self.port),
            exit: Some(ExitMark {
                list,
                name: self.name.clone(),
                country: self.country.clone(),
                city: self.city.clone(),
            }),
        }
    }
}

/// The core's country of two letters; none for anything else.
#[must_use]
pub fn country(code: Option<&str>) -> Option<Country> {
    match code?.as_bytes() {
        [first, second] => Country::new(*first, *second),
        _ => None,
    }
}

/// A list as it was last fetched or loaded.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptList {
    /// Whose it is.
    pub source: ExitSource,
    /// When, in seconds since 1970.
    pub fetched: u64,
    /// Its usable exits, in the list's order.
    pub exits: Vec<KeptExit>,
}

impl KeptList {
    /// What the sheet says of it.
    #[must_use]
    pub fn facts(&self) -> ListFacts {
        let mut countries: Vec<&str> = self
            .exits
            .iter()
            .filter_map(|exit| exit.country.as_deref())
            .collect();
        countries.sort_unstable();
        countries.dedup();
        ListFacts {
            source: self.source,
            fetched: self.fetched,
            exits: self.exits.len(),
            up: self.exits.iter().filter(|exit| exit.up).count(),
            countries: countries.len(),
        }
    }
}

impl fmt::Debug for KeptList {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.facts().fmt(f)
    }
}

/// An exit that an account was given.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Had {
    /// Which account; none once it was removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    acct: Option<AcctId>,
    list: ExitSource,
    address: Ipv4Addr,
    port: u16,
}

/// The file's content.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exits {
    lists: Vec<KeptList>,
    had: Vec<Had>,
}

impl fmt::Debug for Exits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Exits")
            .field("lists", &self.lists.len())
            .finish_non_exhaustive()
    }
}

#[derive(Serialize, Deserialize)]
struct Document {
    version: u32,
    #[serde(flatten)]
    exits: Exits,
}

impl Exits {
    /// Reads `<data>/exits.enc`; empty when there is none yet.
    pub(super) fn load(data: &Path, key: &StateKey) -> Result<Self, SealError> {
        let Some(plain) = read_sealed(&data.join(EXITS_FILE), key.as_bytes(), Purpose::Exits)?
        else {
            return Ok(Self::default());
        };
        let document: Document =
            serde_json::from_slice(&plain).map_err(|_json| SealError::Unreadable)?;
        if document.version != VERSION {
            return Err(SealError::Unreadable);
        }
        Ok(document.exits)
    }

    /// Seals it and replaces `<data>/exits.enc`.
    pub(super) fn save(&self, data: &Path, key: &StateKey) -> Result<(), SealError> {
        let document = Document {
            version: VERSION,
            exits: self.clone(),
        };
        let plain = zeroize::Zeroizing::new(
            serde_json::to_vec(&document).map_err(|_json| SealError::Unreadable)?,
        );
        write_sealed(
            &data.join(EXITS_FILE),
            key.as_bytes(),
            Purpose::Exits,
            &plain,
        )
    }

    /// The list of `source`, if it is kept.
    #[must_use]
    pub fn list(&self, source: ExitSource) -> Option<&KeptList> {
        self.lists.iter().find(|list| list.source == source)
    }

    /// Puts `list` in the place of the one that was kept of its source.
    pub(super) fn keep(&mut self, list: KeptList) {
        self.lists.retain(|kept| kept.source != list.source);
        self.lists.push(list);
    }

    /// Forgets the list of `source`, and who had which of its exits.
    pub(super) fn forget(&mut self, source: ExitSource) {
        self.lists.retain(|kept| kept.source != source);
        self.had.retain(|had| had.list != source);
    }

    /// Notes that `acct` was given the exit of `network`, if it has one.
    /// Answers whether that was new.
    pub(super) fn note(&mut self, acct: AcctId, network: &NetworkPolicy) -> bool {
        let NetworkPolicy::Proxy {
            exit: Some(mark), ..
        } = network
        else {
            return false;
        };
        let Some(at) = self.endpoint(network) else {
            return false;
        };
        let had = Had {
            acct: Some(acct),
            list: mark.list,
            address: Ipv4Addr::from(at.addr),
            port: at.port,
        };
        let new = !self.had.contains(&had);
        if new {
            self.had.push(had);
        }
        new
    }

    /// Takes the name of `acct`, which was removed, off what it had. Answers
    /// whether it had something.
    pub(super) fn removed(&mut self, acct: AcctId) -> bool {
        let mut any = false;
        for had in &mut self.had {
            if had.acct == Some(acct) {
                had.acct = None;
                any = true;
            }
        }
        any
    }

    /// The address that `network` leaves by, where it is a proxy: as its URL
    /// has it, or for a host name that a kept list knows, the one it has
    /// there.
    fn endpoint(&self, network: &NetworkPolicy) -> Option<Endpoint> {
        let NetworkPolicy::Proxy { url, .. } = network else {
            return None;
        };
        let url = matrix_sdk::reqwest::Url::parse(url).ok()?;
        let host = url.host_str()?;
        let address = host.parse::<Ipv4Addr>().ok().or_else(|| {
            let name = host.strip_prefix("socks5.").unwrap_or(host);
            let mut exits = self.lists.iter().flat_map(|list| &list.exits);
            exits
                .find(|exit| exit.name.eq_ignore_ascii_case(name))
                .map(|exit| exit.address)
        })?;
        Some(Endpoint {
            addr: u32::from(address),
            port: url.port_or_known_default().unwrap_or(SOCKS_PORT),
        })
    }

    /// What the core is told of every account but `acct`: the exit each has
    /// now, whatever its profile and whether or not it rests, and those it
    /// had before.
    fn others(&self, registry: &Registry, acct: Option<AcctId>) -> Vec<Other> {
        let now = registry
            .accounts
            .iter()
            .filter(|entry| Some(entry.acct) != acct)
            .filter_map(|entry| {
                let at = self.endpoint(&entry.network)?;
                Some(Other {
                    at,
                    country: country(self.country_of(&entry.network, at).as_deref()),
                    now: true,
                })
            });
        let before = self
            .had
            .iter()
            // One of a removed account is nobody's own.
            .filter(|had| had.acct.is_none() || had.acct != acct)
            .map(|had| Other {
                at: Endpoint {
                    addr: u32::from(had.address),
                    port: had.port,
                },
                country: None,
                now: false,
            });
        now.chain(before).collect()
    }

    /// The country of an exit: the one its account keeps, or for an address
    /// that was typed the one a kept list has.
    fn country_of(&self, network: &NetworkPolicy, at: Endpoint) -> Option<String> {
        if let NetworkPolicy::Proxy {
            exit: Some(mark), ..
        } = network
        {
            return mark.country.clone();
        }
        let mut exits = self.lists.iter().flat_map(|list| &list.exits);
        exits
            .find(|exit| exit.at() == at)
            .and_then(|exit| exit.country.clone())
    }

    /// What the sheet says of each kept list.
    pub(super) fn facts(&self) -> Vec<ListFacts> {
        let of = |source| self.list(source).map(KeptList::facts);
        ExitSource::ALL.into_iter().filter_map(of).collect()
    }

    /// Draws an exit of `source`'s list for `seeker`, as the core says
    /// (VX-3 to VX-6).
    pub(super) fn draw(
        &self,
        source: ExitSource,
        seeker: Seeker,
        registry: &Registry,
        drawn: &Drawn,
        rules: &Rules,
        seed: u64,
    ) -> Option<KeptExit> {
        let held = drawn.of(seeker);
        let has = self.own(registry, seeker.acct());
        let own = has.or(held);
        let mut others = self.others(registry, seeker.acct());
        others.extend(drawn.others(seeker));
        // Another one is neither the one the account has nor the one that
        // was drawn for it last.
        others.extend(held.filter(|_| has.is_some()).map(|at| Other {
            at,
            country: None,
            now: true,
        }));
        let entries = self.entries(source);
        let at = kyubi_core::vpn_exits::draw(source.core(), &entries, own, &others, rules, seed)?;
        self.list(source)?.exits.get(at).cloned()
    }

    /// The address `acct` leaves by now.
    fn own(&self, registry: &Registry, acct: Option<AcctId>) -> Option<Endpoint> {
        let acct = acct?;
        let entry = registry.accounts.iter().find(|entry| entry.acct == acct)?;
        self.endpoint(&entry.network)
    }

    /// The exit of `network`, which is for `acct`, where no other account
    /// has it now (VX-4) and it is held for nobody but `acct` and `from`.
    pub(super) fn free(
        &self,
        registry: &Registry,
        drawn: &Drawn,
        (acct, from): (AcctId, Option<Seeker>),
        network: &NetworkPolicy,
    ) -> Option<Other> {
        let at = self.endpoint(network)?;
        let seeker = Seeker::Account(acct);
        let mut others = self.others(registry, Some(acct));
        // What the account has or holds was nobody else's when it got it.
        let its = [self.own(registry, Some(acct)), drawn.of(seeker)];
        if !its.contains(&Some(at)) {
            let held = drawn.0.iter();
            let held = held.filter(|(of, _)| **of != seeker && Some(**of) != from);
            others.extend(held.map(|(_, exit)| *exit));
        }
        kyubi_core::vpn_exits::still_free(at, &others).then(|| Other {
            at,
            country: country(self.country_of(network, at).as_deref()),
            now: true,
        })
    }

    /// The entries of `source`'s list as the core reads them.
    fn entries(&self, source: ExitSource) -> Vec<Exit> {
        self.list(source)
            .map(|list| list.exits.iter().map(KeptExit::core).collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
#[path = "exits_tests.rs"]
mod tests;
