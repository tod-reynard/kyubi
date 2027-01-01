// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which country and network an address belongs to, from tables that ship
//! with kyubi
//! ([D980, D981](../../../docs/architecture.md#decision-records)).
//!
//! Nobody is asked and nothing is sent. `scripts/build-network-tables.py`
//! makes the tables, whose format is the core's (`kyubi_core::address_facts`,
//! component 167). They are unpacked for one look-up, which takes a moment
//! and some megabytes, and dropped again: call [`origins`] off the
//! interface's thread.
//!
//! An address and what is known of it say where the user is: neither is in
//! any `Debug` output, log or error here.

use std::io::Read as _;
use std::net::{IpAddr, SocketAddr};

use brotli_decompressor::Decompressor;
use kyubi_core::address_facts::{self, Address, HomeNetworks, NetworkKind};

/// The files of `assets/networks`.
macro_rules! table {
    ($name:literal) => {
        include_bytes!(concat!("../assets/networks/", $name))
    };
}

const COUNTRY_V4: &[u8] = table!("country-v4.br");
const COUNTRY_V6: &[u8] = table!("country-v6.br");
const NETWORK_V4: &[u8] = table!("network-v4.br");
const NETWORK_V6: &[u8] = table!("network-v6.br");
const NAMES: &[u8] = table!("names.br");
const VPN: &str = include_str!("../assets/networks/vpn.txt");
const HOSTING: &str = include_str!("../assets/networks/hosting.txt");
const SOURCES: &str = include_str!("../assets/networks/sources.toml");

/// Where an address belongs.
#[derive(Clone, PartialEq, Eq)]
pub struct Origin {
    address: Address,
    /// The country's two letters.
    country: Option<[char; 2]>,
    /// The network's number, which a mark of the user's keeps.
    pub network: Option<u32>,
    /// What the network's owner is called.
    pub name: Option<String>,
}

impl std::fmt::Debug for Origin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Origin").finish_non_exhaustive()
    }
}

impl Origin {
    /// Which kind of network it is, by the core's rule (D981), for a user
    /// who marked `homes`.
    #[must_use]
    pub fn kind(&self, homes: &HomeNetworks) -> NetworkKind {
        let (vpns, hosting) = (numbers(VPN), numbers(HOSTING));
        address_facts::kind(self.address, self.network, homes, &vpns, &hosting)
    }

    /// The country's English name, or its two letters where it has none.
    #[must_use]
    pub fn country(&self) -> Option<String> {
        let letters = self.country?;
        // A flag is its country's letters, each as a regional indicator.
        let flag: String = letters
            .iter()
            .filter_map(|letter| {
                let at = u32::from(*letter).checked_sub(u32::from('A'))?;
                char::from_u32(u32::from('\u{1F1E6}') + at)
            })
            .collect();
        let named = emojis::get(&flag).and_then(|flag| flag.name().strip_prefix("flag: "));
        Some(named.map_or_else(|| letters.iter().collect(), str::to_owned))
    }
}

/// The day the tables were made, as `2026-12-25`.
#[must_use]
pub fn day() -> &'static str {
    let mut lines = SOURCES.lines();
    let day = lines.find_map(|line| line.strip_prefix("day = \"")?.strip_suffix('"'));
    day.unwrap_or("unknown")
}

/// Looks up each of `seen`, the addresses as homeservers wrote them; none for
/// a text that is no address. Unpacks the tables it needs, which blocks.
#[must_use]
pub fn origins(seen: &[&str]) -> Vec<Option<Origin>> {
    let addresses: Vec<Option<Address>> = seen.iter().map(|text| parse(text)).collect();
    let (mut v4, mut v6) = (false, false);
    for address in addresses.iter().flatten() {
        match address_facts::plain(*address) {
            Address::V4(_) => v4 = true,
            Address::V6(_) => v6 = true,
        }
    }
    let table = |wanted: bool, packed| if wanted { unpacked(packed) } else { Vec::new() };
    let look_up = |packed_v4, packed_v6| -> Vec<Option<u32>> {
        let (v4, v6) = (table(v4, packed_v4), table(v6, packed_v6));
        let each = addresses.iter();
        each.map(|address| address_facts::look_up((*address)?, &v4, &v6))
            .collect()
    };
    let countries = look_up(COUNTRY_V4, COUNTRY_V6);
    let networks = look_up(NETWORK_V4, NETWORK_V6);
    let names = names(&networks);
    let found = addresses.into_iter().zip(countries).zip(networks);
    found
        .map(|((address, country), network)| {
            let name = network.and_then(|network| {
                let named = names.iter().find(|(number, _)| *number == network);
                named.map(|(_, name)| name.clone())
            });
            Some(Origin {
                address: address?,
                country: country.and_then(letters),
                network,
                name,
            })
        })
        .collect()
}

/// An address as a homeserver may write it: alone, or with a port.
fn parse(text: &str) -> Option<Address> {
    let text = text.trim();
    let alone = text.parse::<IpAddr>().ok();
    let ip = alone.or_else(|| Some(text.parse::<SocketAddr>().ok()?.ip()))?;
    Some(match ip {
        IpAddr::V4(ip) => Address::V4(ip.to_bits()),
        IpAddr::V6(ip) => Address::V6(ip.to_bits()),
    })
}

/// The two letters that the tables keep as a number of base 26.
fn letters(country: u32) -> Option<[char; 2]> {
    let letter = |at: u32| char::from_u32(u32::from('A') + at);
    let first = country / 26;
    if first >= 26 {
        return None;
    }
    Some([letter(first)?, letter(country % 26)?])
}

/// What a table holds. The files are part of the program and a test unpacks
/// each; one that broke all the same ends where it broke, and what is after
/// that is not known.
fn unpacked(packed: &[u8]) -> Vec<u8> {
    let mut table = Vec::new();
    let _broken = Decompressor::new(packed, 0).read_to_end(&mut table);
    table
}

/// The names of `networks`, each with its number.
fn names(networks: &[Option<u32>]) -> Vec<(u32, String)> {
    if networks.iter().all(Option::is_none) {
        return Vec::new();
    }
    let table = unpacked(NAMES);
    let mut number = 0_u32;
    let mut found = Vec::new();
    for line in table.split(|byte| *byte == b'\n') {
        let Some((more, name)) = std::str::from_utf8(line)
            .ok()
            .and_then(|line| line.split_once(' '))
        else {
            continue;
        };
        number = number.saturating_add(more.parse().unwrap_or(0));
        if networks.contains(&Some(number)) && !name.is_empty() {
            found.push((number, name.to_owned()));
        }
    }
    found
}

/// The numbers of a list, one a line.
fn numbers(list: &str) -> Vec<u32> {
    list.lines().filter_map(|line| line.parse().ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Addresses of public services, whose networks are well known.
    const KNOWN: [(&str, u32, &str); 5] = [
        ("8.8.8.8", 15169, "Google"),
        ("::ffff:8.8.8.8", 15169, "Google"),
        ("8.8.8.8:443", 15169, "Google"),
        ("2001:4860:4860::8888", 15169, "Google"),
        ("9.9.9.9", 19281, "Quad9"),
    ];

    #[test]
    fn well_known_addresses_are_found() {
        let seen: Vec<&str> = KNOWN.iter().map(|(seen, ..)| *seen).collect();
        let found = origins(&seen);
        for ((_, network, name), found) in KNOWN.iter().zip(found) {
            let found = found.expect("it is an address");
            assert_eq!(found.network, Some(*network));
            let named = found.name.as_deref();
            assert!(named.is_some_and(|named| named.contains(name)), "{name}");
            assert!(found.country().is_some());
        }
    }

    /// What is no address on the internet has no origin, and a text that is
    /// no address has none at all.
    #[test]
    fn what_is_not_public_is_not_looked_up() {
        let found = origins(&["192.168.1.1", "fd00::1", "a proxy", ""]);
        let homes = HomeNetworks::restored(&[]);
        for found in &found[..2] {
            let found = found.as_ref().expect("it is an address");
            assert_eq!((found.network, found.country()), (None, None));
            assert_eq!(found.kind(&homes), NetworkKind::NotPublic);
        }
        assert!(found[2..].iter().all(Option::is_none));
    }

    /// The word for a network: one marked as home comes before the lists.
    #[test]
    fn the_lists_tell_the_kind() {
        let origin = |network| Origin {
            address: Address::V4(0x0808_0808),
            country: None,
            network,
            name: None,
        };
        let (vpn, hosting) = (numbers(VPN), numbers(HOSTING));
        assert!(!vpn.is_empty() && !hosting.is_empty());
        let none = HomeNetworks::restored(&[]);
        let home = HomeNetworks::restored(&vpn[..1]);
        assert_eq!(origin(Some(vpn[0])).kind(&none), NetworkKind::Vpn);
        assert_eq!(origin(Some(vpn[0])).kind(&home), NetworkKind::Home);
        let only = hosting.iter().find(|network| !vpn.contains(network));
        assert_eq!(origin(only.copied()).kind(&none), NetworkKind::Hosting);
        assert_eq!(origin(Some(u32::MAX)).kind(&none), NetworkKind::Other);
        assert_eq!(origin(None).kind(&none), NetworkKind::Unknown);
    }

    /// Every table unpacks to its end, holds whole records and gives values
    /// that mean something.
    #[test]
    fn the_tables_are_whole() {
        for (packed, bits, countries) in [
            (COUNTRY_V4, 32, true),
            (COUNTRY_V6, 64, true),
            (NETWORK_V4, 32, false),
            (NETWORK_V6, 64, false),
        ] {
            let mut table = Vec::new();
            let whole = Decompressor::new(packed, 0).read_to_end(&mut table);
            whole.expect("it unpacks to its end");
            let mut numbers = Vec::new();
            let (mut value, mut shift) = (0_u128, 0);
            for byte in table {
                value |= u128::from(byte & 0x7f) << shift;
                shift += 7;
                if byte & 0x80 == 0 {
                    numbers.push(value);
                    (value, shift) = (0, 0);
                }
            }
            assert!(shift == 0 && numbers.len().is_multiple_of(3) && numbers.len() > 300_000);
            let mut free = 0_u128;
            for [skip, more, value] in numbers.as_chunks().0 {
                free += skip + more + 1;
                assert!(free <= 1 << bits);
                let value = u32::try_from(*value).expect("a value has 32 bits");
                assert!(!countries || letters(value).is_some());
            }
        }
    }

    #[test]
    fn a_country_has_its_name() {
        let origin = |country| Origin {
            address: Address::V4(0),
            country: Some(country),
            network: None,
            name: None,
        };
        assert_eq!(origin(['J', 'P']).country().as_deref(), Some("Japan"));
        assert_eq!(origin(['Z', 'Q']).country().as_deref(), Some("ZQ"));
    }

    #[test]
    fn the_tables_have_a_day() {
        let day = day();
        assert!(day.len() == 10 && day.split('-').count() == 3, "{day}");
    }

    #[test]
    fn debug_output_says_nothing() {
        let found = origins(&["8.8.8.8"]);
        assert_eq!(format!("{found:?}"), "[Some(Origin { .. })]");
    }
}
