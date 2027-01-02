// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reading a list of VPN exits
//! ([D1391](../../../docs/architecture.md#decision-records)): Mullvad's and
//! IVPN's as their servers write them, and the user's own as lines of text.
//!
//! What a list says is not believed: the core says which addresses it may
//! hold (`kyubi_core::vpn_exits::belongs`, VX-1) and how large it may be
//! (VX-10), and its names are cut to letters, digits and a few signs before
//! they are kept.

use std::net::Ipv4Addr;

use kyubi_core::vpn_exits::{Intake, belongs, take_list};
use serde::Deserialize;

use crate::storage::exits::{ExitSource, KeptExit, SOCKS_PORT};

/// The longest name or city that is kept, in characters.
const NAME_CHARS: usize = 64;

/// Why a list was not taken. The one that was kept before stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotTaken {
    /// It is longer than any list is.
    TooLarge,
    /// It has no exit that can be used.
    NothingUsable,
    /// It is no list of that kind.
    Unreadable,
}

/// A list as it was read: how many entries it has, and the usable ones.
struct Entries {
    count: usize,
    usable: Vec<KeptExit>,
}

/// Reads `bytes` as a list of `source`.
///
/// # Errors
///
/// Why it is not taken.
pub fn read_list(source: ExitSource, bytes: &[u8]) -> Result<Vec<KeptExit>, NotTaken> {
    let length = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    // One that is too long is not even parsed.
    if matches!(take_list(length, 0, 1), Intake::TooLarge) {
        return Err(NotTaken::TooLarge);
    }
    let mut entries = match source {
        ExitSource::Mullvad => mullvad(bytes),
        ExitSource::Ivpn => ivpn(bytes),
        ExitSource::Own => own(bytes),
    }
    .ok_or(NotTaken::Unreadable)?;
    let mut seen = std::collections::HashSet::new();
    entries
        .usable
        .retain(|exit| belongs(source.core(), exit.at()) && seen.insert((exit.address, exit.port)));
    let count = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
    match take_list(length, count(entries.count), count(entries.usable.len())) {
        Intake::TooLarge => Err(NotTaken::TooLarge),
        Intake::NothingUsable => Err(NotTaken::NothingUsable),
        Intake::Taken => Ok(entries.usable),
    }
}

/// `text` without anything that could pass for something else on the page or
/// turn the text around it.
fn plain(text: &str) -> String {
    let kept = text
        .chars()
        .filter(|c| c.is_alphanumeric() || " -_.,'()".contains(*c));
    kept.take(NAME_CHARS).collect::<String>().trim().to_owned()
}

fn plain_some(text: Option<String>) -> Option<String> {
    text.map(|text| plain(&text))
        .filter(|text| !text.is_empty())
}

/// The two letters of a country, in capitals.
fn letters(code: &str) -> Option<String> {
    let two = code.len() == 2 && code.bytes().all(|b| b.is_ascii_alphabetic());
    two.then(|| code.to_ascii_uppercase())
}

/// Reads each of `values` by itself, so that one entry of another shape does
/// not cost the others.
fn each<T: for<'de> Deserialize<'de>>(
    values: Vec<serde_json::Value>,
    read: impl Fn(T) -> Option<KeptExit>,
) -> Entries {
    Entries {
        count: values.len(),
        usable: values
            .into_iter()
            .filter_map(|value| read(serde_json::from_value(value).ok()?))
            .collect(),
    }
}

#[derive(Deserialize)]
struct MullvadProxy {
    online: bool,
    hostname: String,
    ipv4_address: Option<Ipv4Addr>,
    port: u16,
    location: Option<MullvadLocation>,
}

#[derive(Deserialize)]
struct MullvadLocation {
    city: Option<String>,
    /// Such as `ch-zrh`: the country's letters come first.
    code: Option<String>,
}

fn mullvad(bytes: &[u8]) -> Option<Entries> {
    let values = serde_json::from_slice(bytes).ok()?;
    Some(each(values, |proxy: MullvadProxy| {
        let (city, code) = proxy
            .location
            .map_or((None, None), |place| (place.city, place.code));
        Some(KeptExit {
            address: proxy.ipv4_address?,
            port: proxy.port,
            name: plain(&proxy.hostname),
            country: code.and_then(|code| letters(code.split('-').next()?)),
            city: plain_some(city),
            up: proxy.online,
        })
    }))
}

#[derive(Deserialize)]
struct IvpnAnswer {
    servers: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct IvpnServer {
    gateway: String,
    is_active: bool,
    in_maintenance: bool,
    country_code: Option<String>,
    city: Option<String>,
    /// Such as `socks5.ch1.gw.ivpn.net:10.1.0.5`: a name and an address,
    /// and no port.
    socks5: Option<String>,
}

fn ivpn(bytes: &[u8]) -> Option<Entries> {
    let answer: IvpnAnswer = serde_json::from_slice(bytes).ok()?;
    Some(each(answer.servers, |server: IvpnServer| {
        Some(KeptExit {
            address: server.socks5?.rsplit(':').next()?.parse().ok()?,
            port: SOCKS_PORT,
            name: plain(&server.gateway),
            country: server.country_code.as_deref().and_then(letters),
            city: plain_some(server.city),
            up: server.is_active && !server.in_maintenance,
        })
    }))
}

/// One exit a line: its address, with a port or without, then the letters of
/// its country and a name, each where there is one. `#` begins a comment.
fn own(bytes: &[u8]) -> Option<Entries> {
    let text = std::str::from_utf8(bytes).ok()?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let lines = text
        .lines()
        .map(|line| line.split('#').next().unwrap_or_default().trim())
        .filter(|line| !line.is_empty());
    let mut entries = Entries {
        count: 0,
        usable: Vec::new(),
    };
    for line in lines {
        entries.count += 1;
        entries.usable.extend(own_line(line));
    }
    Some(entries)
}

fn own_line(line: &str) -> Option<KeptExit> {
    let mut words = line
        .split([' ', '\t', ',', ';'])
        .filter(|word| !word.is_empty())
        .peekable();
    let first = words.next()?;
    let place = ["socks5h://", "socks5://"]
        .iter()
        .find_map(|scheme| first.strip_prefix(scheme))
        .unwrap_or(first);
    let place = place.strip_suffix('/').unwrap_or(place);
    // A name and a password have no place in a list, and no address parses
    // with them.
    let (address, port) = match place.split_once(':') {
        Some((address, port)) => (address, port.parse().ok()?),
        None => (place, SOCKS_PORT),
    };
    let country = words.next_if(|word| letters(word).is_some());
    Some(KeptExit {
        address: address.parse().ok()?,
        port,
        name: plain(&words.collect::<Vec<_>>().join(" ")),
        country: country.and_then(letters),
        city: None,
        up: true,
    })
}

#[cfg(test)]
#[path = "exit_lists_tests.rs"]
mod tests;
