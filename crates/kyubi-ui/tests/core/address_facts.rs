// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The tests of what an address says (AF-1 to AF-11, component 167) and of
//! when the dismissal of a sighting is over (PD-19, component 126),
//! written by neither Verus role
//! ([D77](../../../../docs/architecture.md#decision-records)) from D980 to
//! D982, IANA's registries of special-purpose addresses (read 2026-12-25)
//! and the format of a table as `scripts/build-network-tables.py` writes
//! it.

use std::net::{Ipv4Addr, Ipv6Addr};

use kyubi_core::address_facts::{
    Address, HomeNetworks, Marking, NetworkKind, Sighting, kind, look_up, sighting,
};
use kyubi_core::privacy_audit::{Kind, Mark, Severity, is_over};

/// Random numbers that are the same in every run: xorshift64*.
struct Draws(u64);

impl Draws {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, bound: u64) -> u64 {
        self.next() % bound
    }

    /// A number of 32 bits.
    fn short(&mut self) -> u32 {
        u32::try_from(self.next() >> 32).expect("32 bits")
    }

    fn byte(&mut self) -> u8 {
        self.next().to_le_bytes()[7]
    }
}

fn v4(text: &str) -> Address {
    Address::V4(text.parse::<Ipv4Addr>().expect("an address").to_bits())
}

fn v6(text: &str) -> Address {
    Address::V6(text.parse::<Ipv6Addr>().expect("an address").to_bits())
}

fn is_public(address: Address) -> bool {
    let none = HomeNetworks::restored(&[]);
    kind(address, Some(1), &none, &[], &[]) != NetworkKind::NotPublic
}

/// The blocks of IPv4 that are not reachable from everywhere, each by its
/// first and last address.
const NOT_PUBLIC_4: [(&str, &str); 14] = [
    ("0.0.0.0", "0.255.255.255"),
    ("10.0.0.0", "10.255.255.255"),
    ("100.64.0.0", "100.127.255.255"),
    ("127.0.0.0", "127.255.255.255"),
    ("169.254.0.0", "169.254.255.255"),
    ("172.16.0.0", "172.31.255.255"),
    ("192.0.0.0", "192.0.0.8"),
    ("192.0.0.11", "192.0.0.255"),
    ("192.0.2.0", "192.0.2.255"),
    ("192.168.0.0", "192.168.255.255"),
    ("198.18.0.0", "198.19.255.255"),
    ("198.51.100.0", "198.51.100.255"),
    ("203.0.113.0", "203.0.113.255"),
    ("224.0.0.0", "255.255.255.255"),
];

/// Both ends of every block and the addresses beside them, written both ways.
#[test]
fn the_registry_says_what_is_public() {
    let bits = |text: &str| text.parse::<Ipv4Addr>().expect("an address").to_bits();
    let blocks = NOT_PUBLIC_4.map(|(first, last)| (bits(first), bits(last)));
    let held = |at: u32| {
        let mut all = blocks.iter();
        all.any(|(first, last)| (*first..=*last).contains(&at))
    };
    for (first, last) in blocks {
        for at in [first, last, first.saturating_sub(1), last.saturating_add(1)] {
            let wrapped = Address::V6(0xffff_0000_0000 | u128::from(at));
            assert_eq!(is_public(Address::V4(at)), !held(at), "{at:#x}");
            assert_eq!(is_public(wrapped), !held(at), "{at:#x} wrapped");
        }
    }
    for at in ["8.8.8.8", "192.0.0.9", "192.0.0.10", "172.32.0.1"] {
        assert!(is_public(v4(at)), "{at}");
    }
    for at in [
        "::",
        "::1",
        "100::1",
        "fc00::",
        "fdff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
        "fe80::1",
        "ff02::1",
        "2001:db8::1",
        "3fff::1",
    ] {
        assert!(!is_public(v6(at)), "{at}");
    }
    for at in ["2001:4860:4860::8888", "2a00::1", "64:ff9b::808:808"] {
        assert!(is_public(v6(at)), "{at}");
    }
}

/// A number as a table holds it.
fn written(mut value: u64, table: &mut Vec<u8>) {
    while value >= 0x80 {
        table.push(value.to_le_bytes()[0] | 0x80);
        value >>= 7;
    }
    table.push(value.to_le_bytes()[0]);
}

/// A range of addresses, its ends included, and its value.
type Range = (u64, u64, u32);

/// A table and what it was made of.
struct Table {
    ranges: Vec<Range>,
    bytes: Vec<u8>,
    /// Where each record ends.
    ends: Vec<usize>,
}

impl Table {
    /// Random ranges from `first` on, ascending and apart, some touching.
    fn random(draws: &mut Draws, first: u64, step: u64) -> Self {
        let mut table = Self {
            ranges: Vec::new(),
            bytes: Vec::new(),
            ends: Vec::new(),
        };
        let (mut free, mut skip) = (0, first);
        for _ in 0..draws.below(12) {
            let (more, value) = (draws.below(step), draws.short());
            let from = free + skip;
            for number in [skip, more, u64::from(value)] {
                written(number, &mut table.bytes);
            }
            table.ranges.push((from, from + more, value));
            table.ends.push(table.bytes.len());
            free = from + more + 1;
            let touches = draws.below(3) == 0;
            skip = if touches { 0 } else { draws.below(step) };
        }
        table
    }

    /// The answer of the first `records` ranges, by a search.
    fn answer(&self, records: usize, at: u64) -> Option<u32> {
        let mut ranges = self.ranges[..records].iter();
        let held = ranges.find(|(from, to, _)| (*from..=*to).contains(&at));
        held.map(|(.., value)| *value)
    }

    /// Both ends of every range and what is beside them.
    fn edges(&self, first: u64) -> Vec<u64> {
        let ranges = self.ranges.iter();
        let ends = ranges.flat_map(|(from, to, _)| [from - 1, *from, *to, to + 1]);
        ends.chain([first]).collect()
    }
}

/// Random tables, whole and broken off at every byte, against a search
/// through the list of ranges. Both tables are given each time, so that an
/// address asked of the wrong one shows.
#[test]
fn a_table_answers_as_its_list_does() {
    // Public throughout: from 8.0.0.0, and from 2a00::.
    const FOUR: u64 = 0x0800_0000;
    const SIX: u64 = 0x2a00_0000_0000_0000;
    let mut draws = Draws(0x6b79_7562_6964_0167);
    let short = |at: u64| u32::try_from(at).expect("an IPv4 address");
    for _ in 0..300 {
        let four = Table::random(&mut draws, FOUR, 1_000_000);
        let six = Table::random(&mut draws, SIX, 1 << 40);
        for at in four.edges(FOUR) {
            let expected = four.answer(four.ranges.len(), at);
            let at = short(at);
            for address in [
                Address::V4(at),
                Address::V6(0xffff_0000_0000 | u128::from(at)),
            ] {
                let found = look_up(address, &four.bytes, &six.bytes);
                assert_eq!(found, expected);
            }
        }
        for at in six.edges(SIX) {
            // The last 64 bits say nothing.
            let address = Address::V6(u128::from(at) << 64 | u128::from(draws.next()));
            let found = look_up(address, &four.bytes, &six.bytes);
            assert_eq!(found, six.answer(six.ranges.len(), at));
        }
        for cut in 0..four.bytes.len() {
            let whole = four.ends.iter().filter(|end| **end <= cut).count();
            for at in four.edges(FOUR) {
                let found = look_up(Address::V4(short(at)), &four.bytes[..cut], &six.bytes);
                assert_eq!(found, four.answer(whole, at), "cut at {cut}");
            }
        }
    }
}

/// No address that is not public is looked up, whatever the table holds, and
/// no bytes make a look-up fail.
#[test]
fn any_bytes_are_a_table() {
    let mut everything = Vec::new();
    for number in [0, u64::from(u32::MAX), 7] {
        written(number, &mut everything);
    }
    assert_eq!(look_up(v4("8.8.8.8"), &everything, &[]), Some(7));
    assert_eq!(look_up(v4("10.0.0.1"), &everything, &[]), None);
    let mut draws = Draws(0x6b79_7562_6964_0982);
    for _ in 0..2_000 {
        let bytes: Vec<u8> = (0..draws.below(40)).map(|_| draws.byte()).collect();
        let _four = look_up(Address::V4(draws.short()), &bytes, &bytes);
        let wide = u128::from(draws.next()) << 64 | u128::from(draws.next());
        let _six = look_up(Address::V6(wide), &bytes, &bytes);
    }
}

/// Every kind under every route and expectation, and what comes before what.
#[test]
fn a_sighting_is_a_finding_at_home_or_without_the_vpn() {
    let homes = HomeNetworks::restored(&[1, 2]);
    let word = |network| kind(v4("8.8.8.8"), network, &homes, &[2, 3], &[1, 3, 4]);
    let inside = kind(v4("10.0.0.1"), Some(1), &homes, &[1], &[1]);
    for (told, expected) in [
        (word(Some(1)), NetworkKind::Home),
        (word(Some(2)), NetworkKind::Home),
        (word(Some(3)), NetworkKind::Vpn),
        (word(Some(4)), NetworkKind::Hosting),
        (word(Some(5)), NetworkKind::Other),
        (word(None), NetworkKind::Unknown),
        (inside, NetworkKind::NotPublic),
    ] {
        assert_eq!(told, expected);
        for (tor, expects) in [(false, false), (false, true), (true, false), (true, true)] {
            let due = match expected {
                NetworkKind::Home => Some(Sighting::Home),
                NetworkKind::Other if expects && !tor => Some(Sighting::Unexpected),
                NetworkKind::Vpn
                | NetworkKind::Hosting
                | NetworkKind::Other
                | NetworkKind::NotPublic
                | NetworkKind::Unknown => None,
            };
            assert_eq!(sighting(told, tor, expects), due);
        }
    }
}

/// Random runs of marks against a list kept by hand.
#[test]
fn the_marks_are_a_short_list_without_repeats() {
    let mut draws = Draws(0x6b79_7562_6964_0981);
    for _ in 0..100 {
        let mut homes = HomeNetworks::restored(&[]);
        let mut kept: Vec<u32> = Vec::new();
        for _ in 0..80 {
            let network = draws.short() % 24;
            let there = kept.contains(&network);
            if draws.below(3) == 0 {
                assert_eq!(homes.unmark(network), there);
                kept.retain(|other| *other != network);
            } else {
                let due = if there {
                    Marking::Already
                } else if kept.len() == 16 {
                    Marking::Full
                } else {
                    kept.push(network);
                    Marking::Marked
                };
                assert_eq!(homes.mark(network), due);
            }
            assert_eq!(homes.numbers(), kept);
            assert_eq!(HomeNetworks::restored(&kept).numbers(), kept);
        }
    }
    assert_eq!(HomeNetworks::restored(&[5, 6, 5]).numbers(), [5, 6]);
}

/// A dismissal of the home network is over once every account of it was
/// checked and the same finding is gone (D982); no other ever is.
#[test]
fn a_dismissal_ends_with_the_sighting() {
    let mut draws = Draws(0x6b79_7562_6964_0126);
    let mut over = 0;
    for _ in 0..20_000 {
        let mut mark = || Mark {
            kind: match draws.below(4) {
                0 => Kind::Bound,
                1 => Kind::Address,
                _ => Kind::HomeNetwork,
            },
            subject: draws.below(2),
            accounts: vec![draws.below(3)],
            room_accounts: Vec::new(),
            severity: Severity::High,
            count: 1,
            others: 0,
            name: false,
            stale: false,
            unsigned: false,
        };
        let dismissed = mark();
        let now = [mark(), mark()];
        let checked: Vec<u64> = (0..3).filter(|_| draws.below(2) == 0).collect();
        let still = now.iter().any(|other| {
            matches!(other.kind, Kind::HomeNetwork)
                && other.subject == dismissed.subject
                && other.accounts == dismissed.accounts
        });
        let due = matches!(dismissed.kind, Kind::HomeNetwork)
            && checked.contains(&dismissed.accounts[0])
            && !still;
        assert_eq!(is_over(&dismissed, &now, &checked), due);
        over += u32::from(due);
    }
    assert!((1_000..19_000).contains(&over), "both answers came up");
}
