// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What the privacy dashboard says about an address that a homeserver saw
//! (D980 to D982): whether a line on the internet can have it, which record of
//! the table that comes with Kyubi holds it, which of six words its network
//! gets, whether that is a finding, and which networks the user marked as
//! their home network.
//!
//! Component 167 of [verification.md](../../../docs/verification.md),
//! properties AF-1 to AF-11.
//!
//! - [`plain`]: the IPv4 address that an IPv6 one only wraps;
//! - [`look_up`]: what a pair of tables has for an address that a line on the
//!   internet can have, asked of the right one at the right place;
//! - [`kind`]: the word for the network;
//! - [`sighting`]: whether that is a finding (the audit's
//!   [`AccountFacts::sighting`](crate::privacy_audit::AccountFacts::sighting));
//! - [`HomeNetworks`]: the networks the user marked.
//!
//! The shell reads the address from its text, unpacks the tables and gives
//! their bytes, whatever they are. A network is the number of its autonomous
//! system. Nothing here is written down but the marked numbers, and `Debug`
//! prints neither an address nor a number (D22).
use vstd::prelude::*;

verus! {

/// AF-8. How many networks the user can mark at most in one profile.
pub const MOST_HOMES: usize = 16;

// ---------------------------------------------------------------------------
// Addresses.
// ---------------------------------------------------------------------------
/// AF-1. The address itself: an IPv6 address of `::ffff:0:0/96` is the IPv4
/// address in its last 32 bits, and every other address is what it is.
pub closed spec fn spec_plain(address: Address) -> Address {
    match address {
        Address::V4(_) => address,
        Address::V6(bits) => if 0xffff_0000_0000 <= bits <= 0xffff_ffff_ffff {
            Address::V4((bits - 0xffff_0000_0000) as u32)
        } else {
            address
        },
    }
}

/// AF-2. Whether an IPv4 address can be one of a line on the internet: it is
/// in no block that IANA's registry of special-purpose IPv4 addresses (as
/// updated on 2026-12-08) says is not globally reachable, and it is not
/// multicast. The blocks by their first and last address.
pub closed spec fn spec_public_4(at: int) -> bool {
    // This network, private use, shared address space, loopback, link-local.
    &&& !(0x0000_0000 <= at <= 0x00ff_ffff)
    &&& !(0x0a00_0000 <= at <= 0x0aff_ffff)
    &&& !(0x6440_0000 <= at <= 0x647f_ffff)
    &&& !(0x7f00_0000 <= at <= 0x7fff_ffff)
    &&& !(0xa9fe_0000 <= at <= 0xa9fe_ffff)
    &&& !(0xac10_0000 <= at
        <= 0xac1f_ffff)
    // IETF protocol assignments, but for the two anycast addresses in it that
    // are globally reachable.
    &&& !(0xc000_0000 <= at <= 0xc000_0008)
    &&& !(0xc000_000b <= at
        <= 0xc000_00ff)
    // Documentation, the 6a44 relay, private use, benchmarking, documentation.
    &&& !(0xc000_0200 <= at <= 0xc000_02ff)
    &&& at != 0xc058_6302
    &&& !(0xc0a8_0000 <= at <= 0xc0a8_ffff)
    &&& !(0xc612_0000 <= at <= 0xc613_ffff)
    &&& !(0xc633_6400 <= at <= 0xc633_64ff)
    &&& !(0xcb00_7100 <= at
        <= 0xcb00_71ff)
    // Multicast, reserved and broadcast.
    &&& at <= 0xdfff_ffff
}

/// AF-2. Whether an IPv6 address can be one of a line on the internet: it is
/// in `2000::/3`, the only part of the address space from which IANA assigns
/// unicast addresses, or in the prefix that translators put before an IPv4
/// address, and in no block that IANA's registry of special-purpose IPv6
/// addresses (as updated on 2025-10-09) says is not globally reachable. The
/// blocks by their first and last address.
pub closed spec fn spec_public_6(at: int) -> bool {
    ||| 0x0064_ff9b_0000_0000_0000_0000_0000_0000 <= at <= 0x0064_ff9b_0000_0000_0000_0000_ffff_ffff
    ||| {
        &&& 0x2000_0000_0000_0000_0000_0000_0000_0000 <= at
            <= 0x3fff_ffff_ffff_ffff_ffff_ffff_ffff_ffff
        &&& !spec_protocol_only(at)
        // Documentation.
        &&& !(0x2001_0db8_0000_0000_0000_0000_0000_0000 <= at
            <= 0x2001_0db8_ffff_ffff_ffff_ffff_ffff_ffff)
        &&& !(0x3fff_0000_0000_0000_0000_0000_0000_0000 <= at
            <= 0x3fff_0fff_ffff_ffff_ffff_ffff_ffff_ffff)
    }
}

/// AF-2. Whether an address is in `2001::/23`, which is for protocols of the
/// IETF, and in none of the blocks in it that the registry has as globally
/// reachable or, for Teredo, does not have as unreachable.
pub closed spec fn spec_protocol_only(at: int) -> bool {
    &&& 0x2001_0000_0000_0000_0000_0000_0000_0000 <= at
        <= 0x2001_01ff_ffff_ffff_ffff_ffff_ffff_ffff
    // Teredo.
    &&& !(0x2001_0000_0000_0000_0000_0000_0000_0000 <= at
        <= 0x2001_0000_ffff_ffff_ffff_ffff_ffff_ffff)
    // Three anycast addresses, AMT and AS112.
    &&& !(0x2001_0001_0000_0000_0000_0000_0000_0001 <= at
        <= 0x2001_0001_0000_0000_0000_0000_0000_0003)
    &&& !(0x2001_0003_0000_0000_0000_0000_0000_0000 <= at
        <= 0x2001_0003_ffff_ffff_ffff_ffff_ffff_ffff)
    &&& !(0x2001_0004_0112_0000_0000_0000_0000_0000 <= at
        <= 0x2001_0004_0112_ffff_ffff_ffff_ffff_ffff)
    // ORCHIDv2 and the entity tags of drones, one after the other.
    &&& !(0x2001_0020_0000_0000_0000_0000_0000_0000 <= at
        <= 0x2001_003f_ffff_ffff_ffff_ffff_ffff_ffff)
}

/// AF-2. Whether a line on the internet can have the address.
pub closed spec fn spec_public(address: Address) -> bool {
    match spec_plain(address) {
        Address::V4(at) => spec_public_4(at as int),
        Address::V6(at) => spec_public_6(at as int),
    }
}

/// AF-2 a second time, for IPv4: by the four numbers of the address as it is
/// written, and by the prefixes as the registry writes them.
pub closed spec fn spec_public_by_parts_4(at: int) -> bool {
    let a = at / 16_777_216;
    let b = at / 65_536 % 256;
    let c = at / 256 % 256;
    let d = at % 256;
    // 0/8, 10/8 and 127/8; 224/4 and 240/4.
    &&& a != 0 && a != 10 && a != 127 && a
        < 224
    // 100.64/10, 169.254/16, 172.16/12 and 198.18/15.
    &&& a == 100 ==> b / 64 != 1
    &&& a == 169 ==> b != 254
    &&& a == 172 ==> b / 16 != 1
    &&& a == 198 ==> b / 2
        != 9
    // 192.0.0/24, 192.0.2/24, 192.88.99.2 and 192.168/16.
    &&& a == 192 && b == 0 ==> c != 2 && (c != 0 || d == 9 || d == 10)
    &&& a == 192 && b == 88 && c == 99 ==> d != 2
    &&& a == 192 ==> b != 168
    // 198.51.100/24 and 203.0.113/24.
    &&& a == 198 && b == 51 ==> c != 100
    &&& a == 203 && b == 0 ==> c != 113
}

/// AF-2 a second time, for IPv6: by the eight groups of the address as it is
/// written, and by the prefixes as the registry writes them.
pub closed spec fn spec_public_by_parts_6(at: int) -> bool {
    let a = at / 0x1_0000_0000_0000_0000_0000_0000_0000;
    let b = at / 0x1_0000_0000_0000_0000_0000_0000 % 0x1_0000;
    let c = at / 0x1_0000_0000_0000_0000_0000 % 0x1_0000;
    let d = at / 0x1_0000_0000_0000_0000 % 0x1_0000;
    let e = at / 0x1_0000_0000_0000 % 0x1_0000;
    let f = at / 0x1_0000_0000 % 0x1_0000;
    let g = at / 0x1_0000 % 0x1_0000;
    let h = at % 0x1_0000;
    // 64:ff9b::/96.
    ||| a == 0x64 && b == 0xff9b && c == 0 && d == 0 && e == 0 && f
        == 0
    // 2000::/3.
    ||| {
        &&& a / 0x2000
            == 1
        // 2001::/23, but for 2001::/32, 2001:1::1 to 2001:1::3, 2001:3::/32,
        // 2001:4:112::/48, 2001:20::/28 and 2001:30::/28.
        &&& a == 0x2001 && b / 0x200 == 0 ==> {
            ||| b == 0 || b == 3 || b / 16 == 2 || b / 16 == 3
            ||| b == 1 && c == 0 && d == 0 && e == 0 && f == 0 && g == 0 && 1 <= h <= 3
            ||| b == 4 && c == 0x112
        }
        // 2001:db8::/32 and 3fff::/20.
        &&& a == 0x2001 ==> b != 0xdb8
        &&& a == 0x3fff ==> b / 0x1000 != 0
    }
}

/// AF-2 a second time.
pub closed spec fn spec_public_by_parts(address: Address) -> bool {
    match spec_plain(address) {
        Address::V4(at) => spec_public_by_parts_4(at as int),
        Address::V6(at) => spec_public_by_parts_6(at as int),
    }
}

/// Which of the two tables of a pair an address is looked up in.
pub ghost enum Table {
    /// The one of IPv4 addresses.
    V4,
    /// The one of the first 64 bits of IPv6 addresses.
    V6,
}

/// Where an address is looked up.
pub ghost struct Place {
    /// In which table.
    pub table: Table,
    /// At which address of it.
    pub at: u64,
}

/// AF-3. Where an address is looked up: an IPv4 address by all of it, in the
/// table of these, and an IPv6 address by its first 64 bits, the part that
/// names a connection.
pub closed spec fn spec_place(address: Address) -> Place {
    match spec_plain(address) {
        Address::V4(at) => Place { table: Table::V4, at: at as u64 },
        Address::V6(at) => Place {
            table: Table::V6,
            at: (at as int / 0x1_0000_0000_0000_0000) as u64,
        },
    }
}

// ---------------------------------------------------------------------------
// Tables.
// ---------------------------------------------------------------------------
/// One record of a table: the addresses from `first` to `last`, both counted
/// in, have this value.
pub ghost struct RangeModel {
    /// The first address.
    pub first: int,
    /// The last address.
    pub last: int,
    /// The value.
    pub value: int,
}

impl RangeModel {
    /// Whether the address is one of the range.
    pub open spec fn holds(self, at: int) -> bool {
        self.first <= at <= self.last
    }
}

/// AF-4. The numbers that the bytes are, one after the other, each written
/// seven bits a byte, the lowest first, with 128 added to every byte but the
/// last (unsigned LEB128). Bytes at the end that end no number are none.
pub closed spec fn spec_numbers(bytes: Seq<u8>) -> Seq<int>
    decreases bytes.len(),
{
    if bytes.len() == 0 {
        Seq::empty()
    } else {
        let rest = spec_numbers(bytes.skip(1));
        if bytes[0] < 128 {
            seq![bytes[0] as int] + rest
        } else if rest.len() == 0 {
            Seq::empty()
        } else {
            seq![bytes[0] - 128 + 128 * rest[0]] + rest.skip(1)
        }
    }
}

/// AF-4. The ranges that the numbers are, three for each: how many addresses
/// are skipped from `from` on, how many the range has less one, and the value.
/// The next range counts from the end of this one. They end before the first
/// that goes past the largest address or whose value is past the largest
/// `u32`, whatever comes after it.
pub closed spec fn spec_ranges(numbers: Seq<int>, from: int) -> Seq<RangeModel>
    decreases numbers.len(),
{
    if numbers.len() < 3 {
        Seq::empty()
    } else {
        let first = from + numbers[0];
        let last = first + numbers[1];
        let value = numbers[2];
        if last > u64::MAX || value > u32::MAX {
            Seq::empty()
        } else {
            seq![RangeModel { first, last, value }] + spec_ranges(numbers.skip(3), last + 1)
        }
    }
}

/// AF-4. The ranges of a table.
pub closed spec fn spec_table(bytes: Seq<u8>) -> Seq<RangeModel> {
    spec_ranges(spec_numbers(bytes), 0)
}

/// AF-5. The value of the first range that holds the address.
pub closed spec fn spec_answer(ranges: Seq<RangeModel>, at: int) -> Option<int>
    decreases ranges.len(),
{
    if ranges.len() == 0 {
        None
    } else if ranges[0].holds(at) {
        Some(ranges[0].value)
    } else {
        spec_answer(ranges.skip(1), at)
    }
}

/// AF-11. What a pair of tables has for an address: nothing for one that is
/// not public, else the answer of the table that the address is looked up in,
/// at its place there.
pub closed spec fn spec_look_up(address: Address, v4: Seq<u8>, v6: Seq<u8>) -> Option<int> {
    if !spec_public(address) {
        None
    } else {
        let place = spec_place(address);
        let table = match place.table {
            Table::V4 => v4,
            Table::V6 => v6,
        };
        spec_answer(spec_table(table), place.at as int)
    }
}

/// AF-5, AF-11, a second time. Whether `value` is what the table has at the
/// address, by its ranges: the value of whichever holds the address, and none
/// exactly when no range does.
pub closed spec fn spec_has(table: Seq<u8>, at: int, value: Option<u32>) -> bool {
    let ranges = spec_table(table);
    &&& forall|i: int|
        0 <= i < ranges.len() && (#[trigger] ranges[i]).holds(at) ==> value is Some && value->0
            == ranges[i].value
    &&& value is None <==> forall|i: int|
        0 <= i < ranges.len() ==> !(#[trigger] ranges[i]).holds(at)
}

/// AF-4. Whether the ranges are some that a table can hold: ascending, none
/// over another, of addresses of 64 bits, with values of 32.
pub closed spec fn spec_sound_ranges(ranges: Seq<RangeModel>) -> bool {
    &&& forall|i: int|
        0 <= i < ranges.len() ==> {
            let range = #[trigger] ranges[i];
            0 <= range.first <= range.last <= 0xffff_ffff_ffff_ffff && 0 <= range.value
                <= 0xffff_ffff
        }
    &&& forall|i: int, j: int|
        0 <= i < j < ranges.len() ==> (#[trigger] ranges[i]).last < (#[trigger] ranges[j]).first
}

/// AF-4. A number as the script that makes the tables is to write it.
pub closed spec fn spec_written(number: int) -> Seq<u8>
    decreases number,
{
    if number < 128 {
        seq![number as u8]
    } else {
        seq![(number % 128 + 128) as u8] + spec_written(number / 128)
    }
}

/// AF-4. Where the addresses after these ranges begin.
pub closed spec fn spec_end(ranges: Seq<RangeModel>) -> int {
    if ranges.len() == 0 {
        0
    } else {
        ranges.last().last + 1
    }
}

/// AF-4. The table of these ranges, as the script is to write it. Built from
/// the ranges, where [`spec_table`] takes the bytes apart.
pub closed spec fn spec_packed(ranges: Seq<RangeModel>) -> Seq<u8>
    decreases ranges.len(),
{
    if ranges.len() == 0 {
        Seq::empty()
    } else {
        let before = ranges.drop_last();
        let range = ranges.last();
        spec_packed(before) + spec_written(range.first - spec_end(before)) + spec_written(
            range.last - range.first,
        ) + spec_written(range.value)
    }
}

// ---------------------------------------------------------------------------
// The word for the network, and what is a finding.
// ---------------------------------------------------------------------------
/// AF-6. The word for the network that an address is of.
pub closed spec fn spec_kind(
    address: Address,
    network: Option<u32>,
    homes: Seq<u32>,
    vpns: Seq<u32>,
    hosting: Seq<u32>,
) -> NetworkKind {
    if !spec_public(address) {
        NetworkKind::NotPublic
    } else {
        match network {
            None => NetworkKind::Unknown,
            Some(number) => if homes.contains(number) {
                NetworkKind::Home
            } else if vpns.contains(number) {
                NetworkKind::Vpn
            } else if hosting.contains(number) {
                NetworkKind::Hosting
            } else {
                NetworkKind::Other
            },
        }
    }
}

/// AF-7. What of the network is a finding.
pub closed spec fn spec_sighting(kind: NetworkKind, over_tor: bool, expects_vpn: bool) -> Option<
    Sighting,
> {
    match kind {
        NetworkKind::Home => Some(Sighting::Home),
        NetworkKind::Other => if expects_vpn && !over_tor {
            Some(Sighting::Unexpected)
        } else {
            None
        },
        NetworkKind::Vpn
        | NetworkKind::Hosting
        | NetworkKind::NotPublic
        | NetworkKind::Unknown => None,
    }
}

// ---------------------------------------------------------------------------
// The networks the user marked.
// ---------------------------------------------------------------------------
/// AF-8. Whether the numbers are a list of marked networks: none twice, and no
/// more than there may be.
pub closed spec fn spec_sound(numbers: Seq<u32>) -> bool {
    numbers.no_duplicates() && numbers.len() <= MOST_HOMES
}

/// AF-8. What is taken of numbers that were saved: each once, where it first
/// stands, until there are as many as there may be.
pub closed spec fn spec_restored(saved: Seq<u32>) -> Seq<u32>
    decreases saved.len(),
{
    if saved.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_restored(saved.drop_last());
        if before.contains(saved.last()) || before.len() >= MOST_HOMES {
            before
        } else {
            before.push(saved.last())
        }
    }
}

/// AF-9. What marking a network answers.
pub closed spec fn spec_marking(numbers: Seq<u32>, network: u32) -> Marking {
    if numbers.contains(network) {
        Marking::Already
    } else if numbers.len() >= MOST_HOMES {
        Marking::Full
    } else {
        Marking::Marked
    }
}

/// AF-9. The networks after one was marked: the new one stands last.
pub closed spec fn spec_with(numbers: Seq<u32>, network: u32) -> Seq<u32> {
    if spec_marking(numbers, network) is Marked {
        numbers.push(network)
    } else {
        numbers
    }
}

/// AF-9. The networks after the mark of one was taken off.
pub closed spec fn spec_without(numbers: Seq<u32>, network: u32) -> Seq<u32> {
    numbers.filter(|number: u32| number != network)
}

// ---------------------------------------------------------------------------
// The types.
// ---------------------------------------------------------------------------
/// An address, as `std::net::IpAddr` has it: the shell reads the text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Address {
    /// An IPv4 address, its first number in the highest bits.
    V4(u32),
    /// An IPv6 address, its first group in the highest bits.
    V6(u128),
}

/// The kind of network that an address is of (D981).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NetworkKind {
    /// One the user marked as their home network.
    Home,
    /// One that sells a VPN.
    Vpn,
    /// One that sells hosting.
    Hosting,
    /// No known VPN or hosting network, which says no more than that.
    Other,
    /// None: no line on the internet has the address.
    NotPublic,
    /// The table has no network for the address.
    Unknown,
}

/// Why it is a finding that a homeserver saw an account from a network (D982).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sighting {
    /// The user marked the network as their home network.
    Home,
    /// The account is expected to use a VPN, and the network is no known VPN
    /// or hosting network.
    Unexpected,
}

/// What came of marking a network.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Marking {
    /// It is marked now.
    Marked,
    /// It was marked already.
    Already,
    /// It is not marked, since as many are as can be ([`MOST_HOMES`]).
    Full,
}

/// The networks that the user marked as their home network in one profile, by
/// their numbers, in the order they were marked: none twice, and at most
/// [`MOST_HOMES`].
pub struct HomeNetworks {
    numbers: Vec<u32>,
}

impl View for HomeNetworks {
    type V = Seq<u32>;

    closed spec fn view(&self) -> Seq<u32> {
        self.numbers@
    }
}

// ---------------------------------------------------------------------------
// The decisions.
// ---------------------------------------------------------------------------
/// AF-1. The address itself: the IPv4 address where an IPv6 one only wraps it
/// (`::ffff:0:0/96`, as a homeserver that listens on IPv6 reports an IPv4
/// connection), and else the same. The other functions here do this by
/// themselves; the shell needs it to show the address. The function has no
/// precondition and never panics.
pub fn plain(address: Address) -> (itself: Address)
    ensures
        itself == spec_plain(address),
        // Of the 96 bits before the wrapped address the last 16 are ones and
        // the others zeros.
        address matches Address::V6(bits) ==> (itself is V4 <==> bits as int / 0x1_0000_0000
            == 0xffff),
        address matches Address::V6(bits) ==> (itself matches Address::V4(at) ==> at == bits as int
            % 0x1_0000_0000),
        address is V4 || itself is V6 ==> itself == address,
{
    address
}

/// AF-11. Looks up an address in a pair of tables, one of IPv4 addresses and
/// one of the first 64 bits of IPv6 addresses: the pair of the countries, or
/// the one of the networks.
///
/// `None` for an address that no line on the internet has (AF-2), whatever the
/// tables say. An IPv4 address is asked of `v4`, also when an IPv6 one wraps it
/// (AF-1), by all of it, and any other of `v6`, by its first 64 bits (AF-3).
/// The answer is the value of the range that holds it, or `None` when none does
/// (AF-5).
///
/// A table is records one after the other, each three numbers in unsigned
/// LEB128: how many addresses are skipped after the last one before, from 0
/// for the first record; how many addresses the range has, less one; and the
/// value. A table that is broken off, or that goes past the largest address or
/// value, answers for the ranges before the fault, and `None` after them
/// (AF-4).
///
/// It is to go through the bytes of the one table once, from the front, and to
/// allocate nothing. The function has no precondition and never panics,
/// whatever the bytes are.
pub fn look_up(address: Address, v4: &[u8], v6: &[u8]) -> (value: Option<u32>)
    ensures
        match value {
            Some(value) => spec_look_up(address, v4@, v6@) == Some(value as int),
            None => spec_look_up(address, v4@, v6@) is None,
        },
        // By the numbers and the prefixes as they are written.
        !spec_public_by_parts(address) ==> value is None,
        // By the ranges of the table: of an IPv4 address the one of these, at
        // all of it.
        address matches Address::V4(at) ==> spec_public_by_parts(address) ==> spec_has(
            v4@,
            at as int,
            value,
        ),
        // The same for a wrapped one, whose 96 upper bits are 0xffff: at the
        // last 32.
        address matches Address::V6(bits) ==> spec_public_by_parts(address) && bits as int
            / 0x1_0000_0000 == 0xffff ==> spec_has(v4@, bits as int % 0x1_0000_0000, value),
        // And of any other the table of IPv6 addresses, at the first 64 bits.
        address matches Address::V6(bits) ==> spec_public_by_parts(address) && bits as int
            / 0x1_0000_0000 != 0xffff ==> spec_has(
            v6@,
            bits as int / 0x1_0000_0000_0000_0000,
            value,
        ),
{
    let _ = (address, v4, v6);
    None
}

/// AF-6. Says which kind of network an address is of (D981), from the number
/// that [`look_up`] has for it in the tables of networks, the networks the user
/// marked, and those that are known to sell a VPN and hosting.
///
/// The first of the kinds that holds, in the order of the arguments, but that
/// an address which is not public is never anything else. The function has no
/// precondition and never panics.
pub fn kind(
    address: Address,
    network: Option<u32>,
    homes: &HomeNetworks,
    vpns: &[u32],
    hosting: &[u32],
) -> (kind: NetworkKind)
    ensures
        kind == spec_kind(address, network, homes@, vpns@, hosting@),
        kind is NotPublic <==> !spec_public_by_parts(address),
        kind is Unknown <==> spec_public_by_parts(address) && network is None,
        // A marked network is the user's home network, whatever else it is.
        kind is Home <==> spec_public_by_parts(address) && network is Some && exists|i: int|
            0 <= i < homes@.len() && #[trigger] homes@[i] == network->0,
        kind is Vpn <==> spec_public_by_parts(address) && network is Some && (exists|i: int|
            0 <= i < vpns@.len() && #[trigger] vpns@[i] == network->0) && !homes@.contains(
            network->0,
        ),
        kind is Hosting <==> spec_public_by_parts(address) && network is Some && (exists|i: int|
            0 <= i < hosting@.len() && #[trigger] hosting@[i] == network->0) && !homes@.contains(
            network->0,
        ) && !vpns@.contains(network->0),
{
    let _ = (address, network, homes, vpns, hosting);
    NetworkKind::Unknown
}

/// AF-7. Decides whether it is a finding that a homeserver saw an account from
/// a network of this kind, and why (D982). `over_tor` says whether the account
/// goes over Tor now, and `expects_vpn` is `privacy.expect_vpn` as it resolves
/// for the account.
///
/// The user's home network always is, whatever the route. One that is no known
/// VPN or hosting network is where a VPN is expected, which means nothing over
/// Tor. Nothing else is. The function has no precondition and never panics.
pub fn sighting(kind: NetworkKind, over_tor: bool, expects_vpn: bool) -> (seen: Option<Sighting>)
    ensures
        seen == spec_sighting(kind, over_tor, expects_vpn),
        seen == Some(Sighting::Home) <==> kind is Home,
        seen == Some(Sighting::Unexpected) <==> kind is Other && expects_vpn && !over_tor,
        kind is Vpn || kind is Hosting || kind is NotPublic || kind is Unknown ==> seen is None,
{
    let _ = (kind, over_tor, expects_vpn);
    None
}

impl HomeNetworks {
    /// AF-8. No number twice, and no more than there may be.
    #[verifier::type_invariant]
    closed spec fn inv(&self) -> bool {
        spec_sound(self.numbers@)
    }

    /// AF-8. The networks that were saved, or none for an empty list. What
    /// was saved here comes back as it was. Of any other numbers each is taken
    /// once, where it first stands, until there are [`MOST_HOMES`]. The
    /// function has no precondition and never panics.
    pub fn restored(saved: &[u32]) -> (homes: HomeNetworks)
        ensures
            homes@ == spec_restored(saved@),
            spec_sound(homes@),
            spec_sound(saved@) ==> homes@ == saved@,
            forall|network: u32| #[trigger] homes@.contains(network) ==> saved@.contains(network),
            homes@.len() < MOST_HOMES ==> forall|network: u32| #[trigger]
                saved@.contains(network) ==> homes@.contains(network),
    {
        let _ = saved;
        HomeNetworks { numbers: Vec::new() }
    }

    /// AF-8. The numbers of the networks, in the order they were marked, to be
    /// saved. The function has no precondition and never panics.
    pub fn numbers(&self) -> (numbers: &[u32])
        ensures
            numbers@ == self@,
            forall|i: int, j: int|
                0 <= i < j < numbers@.len() ==> #[trigger] numbers@[i] != #[trigger] numbers@[j],
            numbers@.len() <= 16,
    {
        let _ = &self.numbers;
        &[]
    }

    /// AF-9. Marks a network as the user's home network. One that is marked
    /// already stays where it stands, and past [`MOST_HOMES`] none is added,
    /// which the answer says. The function has no precondition and never
    /// panics.
    pub fn mark(&mut self, network: u32) -> (marking: Marking)
        ensures
            marking == spec_marking(old(self)@, network),
            final(self)@ == spec_with(old(self)@, network),
            // Answer by answer.
            marking is Already <==> old(self)@.contains(network),
            marking is Full <==> !old(self)@.contains(network) && old(self)@.len() == 16,
            marking is Marked ==> final(self)@.len() == old(self)@.len() + 1 && final(self)@.last()
                == network && final(self)@.drop_last() == old(self)@,
            !(marking is Marked) ==> final(self)@ == old(self)@,
            spec_sound(final(self)@),
    {
        let _ = (&self.numbers, network);
        Marking::Full
    }

    /// AF-9. Takes the mark off a network, and says whether it had one. The
    /// others stay, in their order. The function has no precondition and never
    /// panics.
    pub fn unmark(&mut self, network: u32) -> (was_marked: bool)
        ensures
            final(self)@ == spec_without(old(self)@, network),
            was_marked <==> old(self)@.contains(network),
            // The one place it stood at is gone, and nothing else.
            was_marked ==> exists|i: int|
                0 <= i < old(self)@.len() && #[trigger] old(self)@[i] == network && final(self)@
                    == old(self)@.remove(i),
            !was_marked ==> final(self)@ == old(self)@,
            !final(self)@.contains(network),
            spec_sound(final(self)@),
    {
        let _ = (&self.numbers, network);
        false
    }
}

// ---------------------------------------------------------------------------
// The properties.
// ---------------------------------------------------------------------------
/// The IPv4 address that is written `a.b.c.d`.
pub open spec fn spec_quad(a: int, b: int, c: int, d: int) -> Address {
    Address::V4((((a * 256 + b) * 256 + c) * 256 + d) as u32)
}

/// AF-1 in values: `::ffff:192.0.2.1` is 192.0.2.1, and the first and the last
/// address of that block. The addresses beside the block, `::192.0.2.1` and
/// `64:ff9b::192.0.2.1` are IPv6 addresses.
pub proof fn lemma_af1_wrapped_in_values()
    ensures
        spec_plain(Address::V6(0xffff_c000_0201)) == spec_quad(192, 0, 2, 1),
        spec_plain(Address::V6(0xffff_0000_0000)) == spec_quad(0, 0, 0, 0),
        spec_plain(Address::V6(0xffff_ffff_ffff)) == spec_quad(255, 255, 255, 255),
        spec_plain(Address::V6(0xfffe_ffff_ffff)) == Address::V6(0xfffe_ffff_ffff),
        spec_plain(Address::V6(0x1_0000_0000_0000)) == Address::V6(0x1_0000_0000_0000),
        spec_plain(Address::V6(0xc000_0201)) == Address::V6(0xc000_0201),
        spec_plain(Address::V6(0x0064_ff9b_0000_0000_0000_0000_c000_0201)) == Address::V6(
            0x0064_ff9b_0000_0000_0000_0000_c000_0201,
        ),
        spec_plain(spec_quad(192, 0, 2, 1)) == spec_quad(192, 0, 2, 1),
{
}

/// AF-2 in values, for IPv4: the first and the last address of each block, and
/// the ones beside it.
pub proof fn lemma_af2_ipv4_in_values()
    ensures
        ({
            let public = |a: int, b: int, c: int, d: int| spec_public(spec_quad(a, b, c, d));
            &&& !public(0, 0, 0, 0) && !public(0, 255, 255, 255) && public(1, 0, 0, 0)
            &&& public(9, 255, 255, 255) && !public(10, 0, 0, 0) && !public(10, 255, 255, 255)
                && public(11, 0, 0, 0)
            &&& public(100, 63, 255, 255) && !public(100, 64, 0, 0) && !public(100, 127, 255, 255)
                && public(100, 128, 0, 0)
            &&& public(126, 255, 255, 255) && !public(127, 0, 0, 1) && !public(127, 255, 255, 255)
                && public(128, 0, 0, 0)
            &&& public(169, 253, 255, 255) && !public(169, 254, 0, 0) && !public(169, 254, 255, 255)
                && public(169, 255, 0, 0)
            &&& public(172, 15, 255, 255) && !public(172, 16, 0, 0) && !public(172, 31, 255, 255)
                && public(172, 32, 0, 0)
            &&& public(191, 255, 255, 255) && !public(192, 0, 0, 0) && !public(192, 0, 0, 8)
                && public(192, 0, 0, 9) && public(192, 0, 0, 10) && !public(192, 0, 0, 170)
                && !public(192, 0, 0, 255) && public(192, 0, 1, 0)
            &&& public(192, 0, 1, 255) && !public(192, 0, 2, 0) && !public(192, 0, 2, 255)
                && public(192, 0, 3, 0)
            &&& public(192, 88, 99, 1) && !public(192, 88, 99, 2) && public(192, 88, 99, 3)
            &&& public(192, 167, 255, 255) && !public(192, 168, 0, 0) && !public(192, 168, 255, 255)
                && public(192, 169, 0, 0)
            &&& public(198, 17, 255, 255) && !public(198, 18, 0, 0) && !public(198, 19, 255, 255)
                && public(198, 20, 0, 0)
            &&& public(198, 51, 99, 255) && !public(198, 51, 100, 0) && !public(198, 51, 100, 255)
                && public(198, 51, 101, 0)
            &&& public(203, 0, 112, 255) && !public(203, 0, 113, 0) && !public(203, 0, 113, 255)
                && public(203, 0, 114, 0)
            &&& public(223, 255, 255, 255) && !public(224, 0, 0, 0) && !public(240, 0, 0, 0)
                && !public(255, 255, 255, 255)
        }),
{
}

/// AF-2 in values, for IPv6, wrapped addresses among them: those that no line
/// has, then those that one can have, each beside the block it is not of.
pub proof fn lemma_af2_ipv6_in_values()
    ensures
        ({
            let public = |at: u128| spec_public(Address::V6(at));
            // ::, ::1, and 192.168.0.1 and 8.8.8.8 wrapped.
            &&& !public(0) && !public(1) && !public(0xffff_c0a8_0001) && public(
                0xffff_0808_0808,
            )
            // 64:ff9b::/96 and 64:ff9b:1::/48.
            &&& public(0x0064_ff9b_0000_0000_0000_0000_0808_0808)
            &&& !public(
                0x0064_ff9b_0001_0000_0000_0000_0808_0808,
            )
            // 100::/64, 1fff:.., 5f00::/16, fc00::, fd00::1, fe80::1 and ff02::1.
            &&& !public(0x0100_0000_0000_0000_0000_0000_0000_0001)
            &&& !public(0x1fff_ffff_ffff_ffff_ffff_ffff_ffff_ffff)
            &&& !public(0x5f00_0000_0000_0000_0000_0000_0000_0001)
            &&& !public(0xfc00_0000_0000_0000_0000_0000_0000_0000)
            &&& !public(0xfd00_0000_0000_0000_0000_0000_0000_0001)
            &&& !public(0xfe80_0000_0000_0000_0000_0000_0000_0001)
            &&& !public(
                0xff02_0000_0000_0000_0000_0000_0000_0001,
            )
            // The ends of 2000::/3 that are in no block, and 4000::.
            &&& public(0x2000_0000_0000_0000_0000_0000_0000_0000)
            &&& public(0x3fff_ffff_ffff_ffff_ffff_ffff_ffff_ffff)
            &&& !public(
                0x4000_0000_0000_0000_0000_0000_0000_0000,
            )
            // In 2001::/23: Teredo, 2001:1::, 2001:1::1, 2001:1::3, 2001:1::4,
            // 2001:2::, 2001:3::, 2001:4:112::, 2001:4:113::, 2001:10::,
            // 2001:20::, 2001:3f:.., 2001:40:: and its end. Then 2001:200::.
            &&& public(0x2001_0000_0000_0000_0000_0000_0000_0001)
            &&& !public(0x2001_0001_0000_0000_0000_0000_0000_0000)
            &&& public(0x2001_0001_0000_0000_0000_0000_0000_0001)
            &&& public(0x2001_0001_0000_0000_0000_0000_0000_0003)
            &&& !public(0x2001_0001_0000_0000_0000_0000_0000_0004)
            &&& !public(0x2001_0002_0000_0000_0000_0000_0000_0001)
            &&& public(0x2001_0003_0000_0000_0000_0000_0000_0001)
            &&& public(0x2001_0004_0112_0000_0000_0000_0000_0001)
            &&& !public(0x2001_0004_0113_0000_0000_0000_0000_0001)
            &&& !public(0x2001_0010_0000_0000_0000_0000_0000_0001)
            &&& public(0x2001_0020_0000_0000_0000_0000_0000_0001)
            &&& public(0x2001_003f_ffff_ffff_ffff_ffff_ffff_ffff)
            &&& !public(0x2001_0040_0000_0000_0000_0000_0000_0000)
            &&& !public(0x2001_01ff_ffff_ffff_ffff_ffff_ffff_ffff)
            &&& public(
                0x2001_0200_0000_0000_0000_0000_0000_0000,
            )
            // Documentation, and what stands beside it. 6to4.
            &&& public(0x2001_0db7_ffff_ffff_ffff_ffff_ffff_ffff)
            &&& !public(0x2001_0db8_0000_0000_0000_0000_0000_0000)
            &&& !public(0x2001_0db8_ffff_ffff_ffff_ffff_ffff_ffff)
            &&& public(0x2001_0db9_0000_0000_0000_0000_0000_0000)
            &&& public(0x2002_0000_0000_0000_0000_0000_0000_0001)
            &&& public(0x3ffe_ffff_ffff_ffff_ffff_ffff_ffff_ffff)
            &&& !public(0x3fff_0000_0000_0000_0000_0000_0000_0000)
            &&& !public(0x3fff_0fff_ffff_ffff_ffff_ffff_ffff_ffff)
            &&& public(0x3fff_1000_0000_0000_0000_0000_0000_0000)
        }),
{
}

/// AF-3 in values: 1.2.3.4 written both ways, and the first and the last
/// address of one connection's 64 bits.
pub proof fn lemma_af3_places_in_values()
    ensures
        spec_place(spec_quad(1, 2, 3, 4)) == (Place { table: Table::V4, at: 0x0102_0304 }),
        spec_place(Address::V6(0xffff_0102_0304)) == (Place { table: Table::V4, at: 0x0102_0304 }),
        spec_place(Address::V6(0x2a00_0001_0002_0003_0000_0000_0000_0000)) == (Place {
            table: Table::V6,
            at: 0x2a00_0001_0002_0003,
        }),
        spec_place(Address::V6(0x2a00_0001_0002_0003_ffff_ffff_ffff_ffff)) == (Place {
            table: Table::V6,
            at: 0x2a00_0001_0002_0003,
        }),
{
}

/// AF-4. Whatever the bytes are, the ranges ascend and none lies over another,
/// so at most one holds an address.
pub proof fn lemma_af4_ranges_in_order(bytes: Seq<u8>)
    ensures
        spec_sound_ranges(spec_table(bytes)),
{
}

/// AF-4. A table that was written as the format says is read as it was meant:
/// from it come the ranges it was made of.
pub proof fn lemma_af4_read_back(ranges: Seq<RangeModel>)
    requires
        spec_sound_ranges(ranges),
    ensures
        spec_table(spec_packed(ranges)) == ranges,
{
}

/// AF-4. Ranges that were written well are read whatever bytes follow them.
pub proof fn lemma_af4_what_follows(ranges: Seq<RangeModel>, tail: Seq<u8>)
    requires
        spec_sound_ranges(ranges),
    ensures
        spec_table(spec_packed(ranges) + tail).len() >= ranges.len(),
        spec_table(spec_packed(ranges) + tail).take(ranges.len() as int) == ranges,
{
}

/// AF-4. A table that is broken off anywhere has the first ranges of the whole
/// one, and none of its own.
pub proof fn lemma_af4_broken_off(bytes: Seq<u8>, kept: int)
    requires
        0 <= kept <= bytes.len(),
    ensures
        spec_table(bytes.take(kept)).len() <= spec_table(bytes).len(),
        spec_table(bytes.take(kept)) == spec_table(bytes).take(
            spec_table(bytes.take(kept)).len() as int,
        ),
{
}

/// AF-4 and AF-5 in values. The first table skips five addresses and has the
/// value 1 for one, then skips 256 and has 300 for 128. It is asked at each
/// end of both ranges and beside them, and with its last byte gone.
pub proof fn lemma_af5_a_table_in_values()
    ensures
        ({
            let table = seq![0x05u8, 0x00, 0x01, 0x80, 0x02, 0x7f, 0xac, 0x02];
            let at = |address: int| spec_answer(spec_table(table), address);
            &&& spec_table(table) == seq![
                RangeModel { first: 5, last: 5, value: 1 },
                RangeModel { first: 262, last: 389, value: 300 },
            ]
            &&& at(0) is None && at(4) is None && at(5) == Some(1int) && at(6) is None
            &&& at(261) is None && at(262) == Some(300int) && at(389) == Some(300int)
            &&& at(390) is None && at(0xffff_ffff_ffff_ffff) is None
            &&& spec_table(table.take(7)) == seq![RangeModel { first: 5, last: 5, value: 1 }]
            &&& spec_table(table.take(2)).len() == 0
        }),
{
}

/// AF-4 in values, at the largest numbers: a value of 32 ones is read, and one
/// more is a fault, which the good record behind it does not mend; one range
/// can hold every address there is, and none stands behind it; and a number
/// written longer than it need be is read all the same.
pub proof fn lemma_af4_faults_in_values()
    ensures
        ({
            let all = seq![0xffu8, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01];
            let good = seq![0x00u8, 0x00, 0x07];
            &&& spec_table(seq![0x00u8, 0x00, 0xff, 0xff, 0xff, 0xff, 0x0f]) == seq![
                RangeModel { first: 0, last: 0, value: 0xffff_ffff },
            ]
            &&& spec_table(seq![0x00u8, 0x00, 0x80, 0x80, 0x80, 0x80, 0x10] + good).len() == 0
            &&& spec_table(seq![0x00u8] + all + seq![0x07u8] + good) == seq![
                RangeModel { first: 0, last: 0xffff_ffff_ffff_ffff, value: 7 },
            ]
            &&& spec_table(seq![0x01u8] + all + seq![0x07u8] + good).len() == 0
            &&& spec_table(seq![0x83u8, 0x00] + seq![0x00u8, 0x07]) == seq![
                RangeModel { first: 3, last: 3, value: 7 },
            ]
            &&& spec_table(Seq::empty()).len() == 0
        }),
{
}

/// AF-11 in values, over two tables that have a value for every address, so
/// that a wrong table or place gives a wrong one: 7 for 1.2.3.4 alone and 1 for
/// every other IPv4 address, and 9 for `2a00:1:2:3::/64` alone and 2 for every
/// other IPv6 address. 1.2.3.4 has 7 however it is written, and nothing in an
/// empty table, whatever the other has. The network of 64 bits has 9 at both of
/// its ends and 2 beside it. And 192.168.0.1, written both ways, `::1`, `fe80::1`
/// and `2001:db8::1` have nothing.
pub proof fn lemma_af11_the_right_table_in_values()
    ensures
        ({
            let v4 = spec_packed(
                seq![
                    RangeModel { first: 0, last: 0x0102_0303, value: 1 },
                    RangeModel { first: 0x0102_0304, last: 0x0102_0304, value: 7 },
                    RangeModel { first: 0x0102_0305, last: 0xffff_ffff, value: 1 },
                ],
            );
            let v6 = spec_packed(
                seq![
                    RangeModel { first: 0, last: 0x2a00_0001_0002_0002, value: 2 },
                    RangeModel {
                        first: 0x2a00_0001_0002_0003,
                        last: 0x2a00_0001_0002_0003,
                        value: 9,
                    },
                    RangeModel {
                        first: 0x2a00_0001_0002_0004,
                        last: 0xffff_ffff_ffff_ffff,
                        value: 2,
                    },
                ],
            );
            let none = Seq::<u8>::empty();
            let six = |at: u128| spec_look_up(Address::V6(at), v4, v6);
            &&& spec_look_up(spec_quad(1, 2, 3, 4), v4, v6) == Some(7int)
            &&& six(0xffff_0102_0304) == Some(7int)
            &&& spec_look_up(spec_quad(1, 2, 3, 5), v4, v6) == Some(1int)
            &&& six(0xffff_0102_0305) == Some(1int)
            &&& six(0x2a00_0001_0002_0003_0000_0000_0000_0000) == Some(9int)
            &&& six(0x2a00_0001_0002_0003_ffff_ffff_ffff_ffff) == Some(9int)
            &&& six(0x2a00_0001_0002_0004_0000_0000_0000_0000) == Some(2int)
            &&& spec_look_up(spec_quad(1, 2, 3, 4), none, v6) is None
            &&& spec_look_up(Address::V6(0xffff_0102_0304), none, v6) is None
            &&& spec_look_up(
                Address::V6(0x2a00_0001_0002_0003_0000_0000_0000_0000),
                v4,
                none,
            ) is None
            &&& spec_look_up(spec_quad(192, 168, 0, 1), v4, v6) is None
            &&& six(0xffff_c0a8_0001) is None && six(1) is None
            &&& six(0xfe80_0000_0000_0000_0000_0000_0000_0001) is None
            &&& six(0x2001_0db8_0000_0000_0000_0000_0000_0001) is None
        }),
{
}

/// AF-6 in values, by D981's sentences: the network 64500, marked, selling a
/// VPN and selling hosting, one after the other taken away; no network; and
/// private addresses, one of them wrapped, that are never anything else.
pub proof fn lemma_af6_kinds_in_values()
    ensures
        ({
            let there = spec_quad(8, 8, 8, 8);
            let private = spec_quad(192, 168, 0, 1);
            let wrapped = Address::V6(0xffff_c0a8_0001);
            let it = seq![64_499u32, 64_500];
            let not = seq![64_499u32, 64_501];
            let some = Some(64_500u32);
            &&& spec_kind(there, some, it, it, it) is Home
            &&& spec_kind(there, some, not, it, it) is Vpn
            &&& spec_kind(there, some, not, not, it) is Hosting
            &&& spec_kind(there, some, not, not, not) is Other
            &&& spec_kind(there, some, Seq::empty(), Seq::empty(), Seq::empty()) is Other
            &&& spec_kind(there, None, it, it, it) is Unknown
            &&& spec_kind(private, some, it, it, it) is NotPublic
            &&& spec_kind(wrapped, some, it, it, it) is NotPublic
            &&& spec_kind(private, None, it, it, it) is NotPublic
        }),
{
}

/// AF-7. From the address to the finding: where an account was seen is the
/// home network exactly when the address is public and its network marked,
/// whatever the account's route and settings are and whatever else is known of
/// the network. An address without a network, or one that is not public, is
/// never a finding. And over Tor, or where no VPN is expected, only the home
/// network is.
pub proof fn lemma_af7_what_a_mark_does(
    address: Address,
    network: Option<u32>,
    homes: Seq<u32>,
    vpns: Seq<u32>,
    hosting: Seq<u32>,
    over_tor: bool,
    expects_vpn: bool,
)
    ensures
        ({
            let seen = spec_sighting(
                spec_kind(address, network, homes, vpns, hosting),
                over_tor,
                expects_vpn,
            );
            &&& seen == Some(Sighting::Home) <==> spec_public_by_parts(address) && network is Some
                && homes.contains(network->0)
            &&& network is None || !spec_public_by_parts(address) ==> seen is None
            &&& over_tor || !expects_vpn ==> seen is None || seen == Some(Sighting::Home)
            &&& seen == Some(Sighting::Unexpected) ==> !vpns.contains(network->0)
                && !hosting.contains(network->0)
        }),
{
}

/// AF-8 in values: a number that was saved twice is taken once, where it first
/// stands, and of more than 16 the first 16.
pub proof fn lemma_af8_restored_in_values()
    ensures
        spec_restored(seq![7u32, 3, 7, 9, 3]) == seq![7u32, 3, 9],
        spec_restored(Seq::new(20, |i: int| i as u32)) == Seq::new(16, |i: int| i as u32),
{
}

/// AF-9. A mark that is taken off again leaves the list as it was, with the
/// networks that were marked since in their order, and a mark that is set
/// again stands last.
pub proof fn lemma_af9_off_again(numbers: Seq<u32>, network: u32, later: u32)
    requires
        spec_sound(numbers),
        !numbers.contains(network),
        later != network,
        numbers.len() <= 14,
    ensures
        spec_without(spec_with(numbers, network), network) == numbers,
        spec_without(spec_with(spec_with(numbers, network), later), network) == spec_with(
            numbers,
            later,
        ),
{
}

/// AF-9 in values: three networks marked one after the other, one of them
/// again, the first taken off, and a seventeenth.
pub proof fn lemma_af9_marks_in_values()
    ensures
        ({
            let full = Seq::new(16, |i: int| i as u32);
            &&& spec_with(spec_with(spec_with(Seq::empty(), 7), 3), 9) == seq![7u32, 3, 9]
            &&& spec_with(seq![7u32, 3, 9], 3) == seq![7u32, 3, 9]
            &&& spec_marking(seq![7u32, 3, 9], 3) is Already
            &&& spec_without(seq![7u32, 3, 9], 7) == seq![3u32, 9]
            &&& spec_without(seq![7u32, 3, 9], 8) == seq![7u32, 3, 9]
            &&& spec_marking(full, 16) is Full && spec_with(full, 16) == full
            &&& spec_marking(full, 15) is Already
            &&& spec_marking(full.drop_last(), 16) is Marked
        }),
{
}

} // verus!
