// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The privacy dashboard's decisions (D590 to D593, D982, D985): what of the
//! accounts of the window's profile is a finding, and that kyubi has no
//! passphrase, how serious it is and in which order it stands; whether a
//! setting is less safe than its default and how that is undone; what a
//! device's public name gives away; and what a dismissal covers.
//!
//! Component 126 of [verification.md](../../../docs/verification.md),
//! properties PD-1 to PD-20.
//!
//! No text and no identifier enters [`audit`]. An account, a device and a
//! setting are their places in the shell's lists, and an address, a display
//! name and a homeserver are numbers of which only the equality is read.
//! [`name_kind`] alone reads text, a device's name and the user's own
//! strings, and answers without either. Of another profile nothing is known
//! here but how many of its accounts are concerned.
//!
//! What is not known is never a reason for a finding. What the shell forgot
//! to pass is read as the worse case, so that a mistake shows a finding too
//! many and not one too few.
//!
//! The types, the specification and the smaller decisions are here; `walk`
//! goes through the lists for [`audit`], `names` holds the words for apps and
//! systems, and `found`, `order` and `places` hold lemmas alone. How the
//! homeserver's list of devices follows the account's own store is
//! [`devices`]' (PD-15, PD-16).
pub mod devices;

mod found;
mod names;
mod order;
mod places;
mod walk;

#[cfg(verus_only)]
use self::found::{lemma_audit_holds_what_is_found, lemma_counted_elsewhere};
use self::names::{blank, holds_software};
#[cfg(verus_only)]
use self::order::lemma_audit_in_order;
#[cfg(verus_only)]
use self::places::{lemma_exactly_the_places, lemma_places};
use self::walk::walk;
use crate::address_facts::Sighting;
use crate::device_name::Verdict;
#[cfg(verus_only)]
use crate::device_name::{
    lemma_dn6_what_flags_a_name, lemma_dn6_what_occurs, spec_flags, spec_fold, spec_occurs_at,
    spec_texts,
};
#[cfg(verus_only)]
use crate::settings::ValueModel;
#[cfg(verus_only)]
use crate::settings::at_least_as_safe;
use crate::settings::{SafeOrder, Value};
use vstd::prelude::*;
#[cfg(verus_only)]
use vstd::utf8::is_ascii_chars_encode_utf8;

verus! {

/// PD-3. How long another device was not seen when that is a finding: 90
/// days, in milliseconds.
pub const STALE_AFTER_MS: u64 = 7_776_000_000;

/// PD-9. How many words for apps and systems a device's name is searched for.
pub const SOFTWARE_WORDS: usize = 48;

// ---------------------------------------------------------------------------
// The model.
// ---------------------------------------------------------------------------
/// A [`Finding`] as the specification reads it: the same, over sequences and
/// integers.
pub ghost enum FindingModel {
    /// [`Finding::Common`].
    Common {
        /// What the accounts have in common.
        what: Shared,
        /// The accounts of this profile that have it.
        accounts: Seq<int>,
        /// How many accounts of other profiles have it too, at most the largest
        /// `u32`.
        elsewhere: int,
    },
    /// [`Finding::SharedRooms`].
    SharedRooms {
        /// The accounts that share a room.
        accounts: Seq<int>,
        /// How many rooms are shared.
        rooms: int,
    },
    /// [`Finding::RoomsElsewhere`].
    RoomsElsewhere {
        /// The account.
        account: int,
        /// How many of its rooms.
        rooms: int,
    },
    /// [`Finding::KeyPool`].
    KeyPool {
        /// The accounts whose key pool is on.
        accounts: Seq<int>,
    },
    /// [`Finding::Device`].
    Device {
        /// The device.
        device: int,
        /// The account it belongs to.
        account: int,
        /// Whether its name is a reason.
        name: bool,
        /// Whether it was not seen for long.
        stale: bool,
        /// Whether the account's identity did not sign it.
        unsigned: bool,
    },
    /// [`Finding::TimeZone`].
    TimeZone {
        /// The account.
        account: int,
    },
    /// [`Finding::Bound`].
    Bound {
        /// The account.
        account: int,
        /// How many addresses.
        count: int,
    },
    /// [`Finding::PlainChats`].
    PlainChats {
        /// The account.
        account: int,
        /// How many chats.
        count: int,
    },
    /// [`Finding::Pictures`].
    Pictures {
        /// The account.
        account: int,
        /// How many pictures say where they were taken.
        places: int,
        /// How many carry only other data.
        others: int,
    },
    /// [`Finding::HomeNetwork`].
    HomeNetwork {
        /// The account.
        account: int,
        /// Whether the user marked the network.
        marked: bool,
    },
    /// [`Finding::Relaxed`].
    Relaxed {
        /// The setting.
        setting: int,
        /// The accounts whose value is looser.
        accounts: Seq<int>,
        /// The accounts with rooms that set a looser value.
        room_accounts: Seq<int>,
        /// How many rooms do, at most the largest `u32`.
        in_rooms: int,
    },
    /// [`Finding::NoPassphrase`].
    NoPassphrase,
}

/// A [`Listed`] as the specification reads it.
pub ghost struct ListedModel {
    /// The finding.
    pub finding: FindingModel,
    /// How serious it is.
    pub severity: Severity,
}

/// A [`Mark`] as the specification reads it.
pub ghost struct MarkModel {
    /// Which finding it is.
    pub kind: Kind,
    /// Which setting, device, address, name or homeserver.
    pub subject: u64,
    /// The accounts concerned.
    pub accounts: Seq<u64>,
    /// The accounts with rooms concerned.
    pub room_accounts: Seq<u64>,
    /// How serious it was.
    pub severity: Severity,
    /// Its number.
    pub count: u32,
    /// Its second number.
    pub others: u32,
    /// Whether a device's name was a reason.
    pub name: bool,
    /// Whether a device was not seen for long.
    pub stale: bool,
    /// Whether a device was not signed.
    pub unsigned: bool,
}

/// The places in a list as integers.
pub closed spec fn spec_ints(places: Seq<usize>) -> Seq<int> {
    Seq::new(places.len(), |i: int| places[i] as int)
}

/// The findings of a list as the specification reads them.
pub closed spec fn spec_views(listed: Seq<Listed>) -> Seq<ListedModel> {
    Seq::new(listed.len(), |i: int| listed[i]@)
}

/// The places before `upto` of which `which` holds, ascending.
pub closed spec fn spec_places(which: spec_fn(int) -> bool, upto: int) -> Seq<int>
    decreases upto,
{
    if upto <= 0 {
        Seq::empty()
    } else if which(upto - 1) {
        spec_places(which, upto - 1).push(upto - 1)
    } else {
        spec_places(which, upto - 1)
    }
}

/// The findings of the places before `upto`, in the order of the places, each
/// as serious as `severity`.
pub closed spec fn spec_collect(
    at: spec_fn(int) -> Option<FindingModel>,
    severity: Severity,
    upto: int,
) -> Seq<ListedModel>
    decreases upto,
{
    if upto <= 0 {
        Seq::empty()
    } else {
        match at(upto - 1) {
            Some(finding) => spec_collect(at, severity, upto - 1).push(
                ListedModel { finding, severity },
            ),
            None => spec_collect(at, severity, upto - 1),
        }
    }
}

/// PD-1. What the account has of `what`, or `None` when it has none or it is
/// not known.
pub closed spec fn spec_value(facts: Facts, what: Shared, account: int) -> Option<u64> {
    match what {
        Shared::Address => facts.accounts@[account].address,
        Shared::Name => facts.accounts@[account].name,
        Shared::Server => Some(facts.accounts@[account].server),
    }
}

/// PD-1. What the accounts of other profiles have of `what`.
pub closed spec fn spec_foreign(facts: Facts, what: Shared) -> Seq<u64> {
    match what {
        Shared::Address => facts.elsewhere.addresses@,
        Shared::Name => facts.elsewhere.names@,
        Shared::Server => facts.elsewhere.servers@,
    }
}

/// PD-1. Which entries of the list are the value.
pub closed spec fn spec_same(list: Seq<u64>, value: u64) -> spec_fn(int) -> bool {
    |i: int| list[i] == value
}

/// PD-1. How many accounts of other profiles have the value: the entries that
/// are equal to it, at most the largest `u32`.
pub closed spec fn spec_foreign_holders(facts: Facts, what: Shared, value: u64) -> int {
    let list = spec_foreign(facts, what);
    let count = spec_places(spec_same(list, value), list.len() as int).len();
    if count > u32::MAX {
        u32::MAX as int
    } else {
        count as int
    }
}

/// PD-1. The accounts among the first `upto` that have the value.
pub closed spec fn spec_holders(facts: Facts, what: Shared, value: u64, upto: int) -> Seq<int> {
    spec_places(|a: int| spec_value(facts, what, a) == Some(value), upto)
}

/// PD-1. The finding that stands at the first account that has a value: the
/// others that have it, when there is another in this profile or in another.
/// `across` asks for those that an account of another profile has too, or for
/// the others.
pub closed spec fn spec_common_at(facts: Facts, what: Shared, across: bool, account: int) -> Option<
    FindingModel,
> {
    match spec_value(facts, what, account) {
        Some(value) => {
            let accounts = spec_holders(facts, what, value, facts.accounts@.len() as int);
            let elsewhere = spec_foreign_holders(facts, what, value);
            if spec_holders(facts, what, value, account).len() == 0 && (elsewhere > 0) == across
                && (across || accounts.len() >= 2) {
                Some(FindingModel::Common { what, accounts, elsewhere })
            } else {
                None
            }
        },
        None => None,
    }
}

/// PD-2. Whether the account is in the room, however often the room names it.
/// A place that no account has names nobody.
pub closed spec fn spec_in_room(facts: Facts, room: int, account: int) -> bool {
    0 <= account < facts.accounts@.len() && spec_ints(facts.rooms@[room].accounts@).contains(
        account,
    )
}

/// PD-2. Whether two different accounts of the profile are in the room.
pub closed spec fn spec_shared_room(facts: Facts, room: int) -> bool {
    exists|a: int, b: int|
        a != b && #[trigger] spec_in_room(facts, room, a) && #[trigger] spec_in_room(facts, room, b)
}

/// PD-2. Whether the account is in some room that is shared.
pub closed spec fn spec_sharer(facts: Facts, account: int) -> bool {
    exists|room: int|
        0 <= room < facts.rooms@.len() && spec_shared_room(facts, room) && #[trigger] spec_in_room(
            facts,
            room,
            account,
        )
}

/// PD-2. The rooms that accounts of this profile share, as one finding.
pub closed spec fn spec_shared_rooms(facts: Facts) -> Option<FindingModel> {
    let rooms = spec_places(
        |room: int| spec_shared_room(facts, room),
        facts.rooms@.len() as int,
    ).len();
    if rooms > 0 {
        Some(
            FindingModel::SharedRooms {
                accounts: spec_places(|a: int| spec_sharer(facts, a), facts.accounts@.len() as int),
                rooms: rooms as int,
            },
        )
    } else {
        None
    }
}

/// PD-2. The account's rooms that an account of another profile is in too.
pub closed spec fn spec_rooms_elsewhere_at(facts: Facts, account: int) -> Option<FindingModel> {
    let rooms = spec_places(
        |room: int| facts.rooms@[room].elsewhere && spec_in_room(facts, room, account),
        facts.rooms@.len() as int,
    ).len();
    if rooms > 0 {
        Some(FindingModel::RoomsElsewhere { account, rooms: rooms as int })
    } else {
        None
    }
}

/// PD-2. The accounts of the profile whose key pool is on, when there are
/// several: each may read with the keys of the others.
pub closed spec fn spec_key_pool(facts: Facts) -> Option<FindingModel> {
    let accounts = spec_places(|a: int| facts.accounts@[a].pool, facts.accounts@.len() as int);
    if accounts.len() >= 2 {
        Some(FindingModel::KeyPool { accounts })
    } else {
        None
    }
}

/// PD-3. Whether the device was not seen for long: it is another one, when it
/// was seen is known, and that was 90 days or more before the homeserver said
/// so.
pub closed spec fn spec_stale(device: DeviceFacts) -> bool {
    !device.this && match device.seen {
        Some(seen) => device.asked - seen >= STALE_AFTER_MS,
        None => false,
    }
}

/// PD-3. Whether the device is another one that the account's identity is
/// known not to have signed.
pub closed spec fn spec_unsigned(device: DeviceFacts) -> bool {
    !device.this && device.signed == Some(false)
}

/// PD-6. How serious a device is that has a reason: by its name, or by the
/// two others when they are the more serious.
pub closed spec fn spec_device_severity(device: DeviceFacts) -> Severity {
    match device.name {
        DeviceName::Reveals => Severity::High,
        DeviceName::Software => Severity::Medium,
        DeviceName::Other | DeviceName::Unnamed => if spec_stale(device) || spec_unsigned(device) {
            Severity::Medium
        } else {
            Severity::Info
        },
    }
}

/// PD-3. What there is to say of a device, when that is as serious as
/// `severity`.
pub closed spec fn spec_device_at(facts: Facts, severity: Severity, at: int) -> Option<
    FindingModel,
> {
    let device = facts.devices@[at];
    let name = !(device.name is Unnamed);
    let stale = spec_stale(device);
    let unsigned = spec_unsigned(device);
    if (name || stale || unsigned) && spec_device_severity(device) == severity {
        Some(
            FindingModel::Device {
                device: at,
                account: device.account as int,
                name,
                stale,
                unsigned,
            },
        )
    } else {
        None
    }
}

/// PD-4. The time zone that the account's public profile gives.
pub closed spec fn spec_time_zone_at(facts: Facts, account: int) -> Option<FindingModel> {
    if facts.accounts@[account].timezone {
        Some(FindingModel::TimeZone { account })
    } else {
        None
    }
}

/// PD-4. The addresses and phone numbers bound to the account.
pub closed spec fn spec_bound_at(facts: Facts, account: int) -> Option<FindingModel> {
    let count = facts.accounts@[account].bound;
    if count > 0 {
        Some(FindingModel::Bound { account, count: count as int })
    } else {
        None
    }
}

/// PD-4. The account's own pictures that still carry data, of those accounts
/// where some picture says where it was taken, or of those where none does.
pub closed spec fn spec_pictures_at(facts: Facts, placed: bool, account: int) -> Option<
    FindingModel,
> {
    let places = facts.accounts@[account].places;
    let others = facts.accounts@[account].others;
    if (places > 0) == placed && (places > 0 || others > 0) {
        Some(FindingModel::Pictures { account, places: places as int, others: others as int })
    } else {
        None
    }
}

/// PD-17. That the account's homeserver saw it from the user's home network, or
/// from one that is no VPN where a VPN is expected.
pub closed spec fn spec_home_network_at(facts: Facts, account: int) -> Option<FindingModel> {
    match facts.accounts@[account].sighting {
        Some(sighting) => Some(FindingModel::HomeNetwork { account, marked: sighting is Home }),
        None => None,
    }
}

/// PD-5. The account's direct chats without encryption.
pub closed spec fn spec_plain_chats_at(facts: Facts, account: int) -> Option<FindingModel> {
    let count = facts.accounts@[account].plain_chats;
    if count > 0 {
        Some(FindingModel::PlainChats { account, count: count as int })
    } else {
        None
    }
}

/// PD-5. Whether the account's value of the setting is looser than the
/// default. One that the shell passed nothing for counts as looser.
pub closed spec fn spec_looser_at(setting: SettingFacts, account: int) -> bool {
    account < setting.accounts@.len() ==> setting.accounts@[account].looser
}

/// PD-5. How many of the account's rooms and spaces set a looser value.
pub closed spec fn spec_looser_rooms(setting: SettingFacts, account: int) -> int {
    if account < setting.accounts@.len() {
        setting.accounts@[account].rooms as int
    } else {
        0
    }
}

/// PD-5. How many rooms and spaces of the first `upto` accounts do.
pub closed spec fn spec_looser_rooms_of(setting: SettingFacts, upto: int) -> int
    decreases upto,
{
    if upto <= 0 {
        0
    } else {
        spec_looser_rooms_of(setting, upto - 1) + spec_looser_rooms(setting, upto - 1)
    }
}

/// PD-5. A setting that is less safe than its default, for an account or in
/// single rooms.
pub closed spec fn spec_relaxed_at(facts: Facts, at: int) -> Option<FindingModel> {
    let setting = facts.settings@[at];
    let upto = facts.accounts@.len() as int;
    let accounts = spec_places(|a: int| spec_looser_at(setting, a), upto);
    let rooms = spec_looser_rooms_of(setting, upto);
    if accounts.len() > 0 || rooms > 0 {
        Some(
            FindingModel::Relaxed {
                setting: at,
                accounts,
                room_accounts: spec_places(|a: int| spec_looser_rooms(setting, a) > 0, upto),
                in_rooms: if rooms > u32::MAX {
                    u32::MAX as int
                } else {
                    rooms
                },
            },
        )
    } else {
        None
    }
}

/// PD-20. That kyubi has no passphrase, where that is known.
pub closed spec fn spec_no_passphrase(facts: Facts) -> Option<FindingModel> {
    match facts.passphrase {
        Some(false) => Some(FindingModel::NoPassphrase),
        _ => None,
    }
}

/// PD-1, PD-2, PD-6, PD-7. What links accounts, the most serious first.
pub closed spec fn spec_between(facts: Facts) -> Seq<ListedModel> {
    let n = facts.accounts@.len() as int;
    let common = |what: Shared, across: bool, severity: Severity|
        spec_collect(|a: int| spec_common_at(facts, what, across, a), severity, n);
    common(Shared::Address, true, Severity::High) + common(Shared::Name, true, Severity::High)
        + common(Shared::Server, true, Severity::Medium) + spec_collect(
        |a: int| spec_rooms_elsewhere_at(facts, a),
        Severity::Medium,
        n,
    ) + common(Shared::Address, false, Severity::Info) + common(Shared::Name, false, Severity::Info)
        + common(Shared::Server, false, Severity::Info) + spec_collect(
        |once: int| spec_shared_rooms(facts),
        Severity::Info,
        1,
    ) + spec_collect(|once: int| spec_key_pool(facts), Severity::Info, 1)
}

/// PD-3, PD-6, PD-7. What there is to say of the devices, the most serious
/// first.
pub closed spec fn spec_devices(facts: Facts) -> Seq<ListedModel> {
    let some = |severity: Severity|
        spec_collect(
            |d: int| spec_device_at(facts, severity, d),
            severity,
            facts.devices@.len() as int,
        );
    some(Severity::High) + some(Severity::Medium) + some(Severity::Info)
}

/// PD-4, PD-6, PD-7, PD-17. What the public profiles and what hangs on them
/// give away, and where the user is seen, the most serious first.
pub closed spec fn spec_profile(facts: Facts) -> Seq<ListedModel> {
    let n = facts.accounts@.len() as int;
    spec_collect(|a: int| spec_time_zone_at(facts, a), Severity::High, n) + spec_collect(
        |a: int| spec_pictures_at(facts, true, a),
        Severity::High,
        n,
    ) + spec_collect(|a: int| spec_home_network_at(facts, a), Severity::High, n) + spec_collect(
        |a: int| spec_pictures_at(facts, false, a),
        Severity::Medium,
        n,
    ) + spec_collect(|a: int| spec_bound_at(facts, a), Severity::Info, n)
}

/// PD-5, PD-6, PD-7, PD-20. What is less safe than it could be here, the most
/// serious first.
pub closed spec fn spec_settings(facts: Facts) -> Seq<ListedModel> {
    spec_collect(
        |a: int| spec_plain_chats_at(facts, a),
        Severity::Medium,
        facts.accounts@.len() as int,
    ) + spec_collect(
        |s: int| spec_relaxed_at(facts, s),
        Severity::Medium,
        facts.settings@.len() as int,
    ) + spec_collect(|once: int| spec_no_passphrase(facts), Severity::Info, 1)
}

/// PD-1 to PD-7, PD-17, PD-20. The list of the dashboard.
pub closed spec fn spec_audit(facts: Facts) -> Seq<ListedModel> {
    spec_between(facts) + spec_devices(facts) + spec_profile(facts) + spec_settings(facts)
}

/// PD-7. The part of the dashboard that a finding stands in.
pub closed spec fn spec_section(finding: FindingModel) -> Section {
    match finding {
        FindingModel::Common { .. } => Section::Between,
        FindingModel::SharedRooms { .. } => Section::Between,
        FindingModel::RoomsElsewhere { .. } => Section::Between,
        FindingModel::KeyPool { .. } => Section::Between,
        FindingModel::Device { .. } => Section::Devices,
        FindingModel::TimeZone { .. } => Section::Profile,
        FindingModel::Bound { .. } => Section::Profile,
        FindingModel::Pictures { .. } => Section::Profile,
        FindingModel::HomeNetwork { .. } => Section::Profile,
        FindingModel::PlainChats { .. } => Section::Settings,
        FindingModel::Relaxed { .. } => Section::Settings,
        FindingModel::NoPassphrase => Section::Settings,
    }
}

// ---------------------------------------------------------------------------
// The same rules a second time, in the terms of D590's table.
// ---------------------------------------------------------------------------
/// Whether `places` lists exactly the places before `upto` of which `which`
/// holds, ascending, so each once.
pub closed spec fn spec_exactly(places: Seq<int>, upto: int, which: spec_fn(int) -> bool) -> bool {
    &&& forall|j: int, k: int|
        0 <= j < k < places.len() ==> #[trigger] places[j] < #[trigger] places[k]
    &&& forall|p: int| #[trigger] places.contains(p) <==> 0 <= p < upto && which(p)
}

/// How many places before `upto` there are of which `which` holds, as the
/// size of a set.
pub closed spec fn spec_number(upto: int, which: spec_fn(int) -> bool) -> int {
    Set::<int>::range(0, upto).filter(which).len() as int
}

/// PD-1. Whether `count` is how many entries of the list are the value, by the
/// size of a set, or the largest `u32` when there are more.
pub closed spec fn spec_so_many(count: int, list: Seq<u64>, value: u64) -> bool {
    let there = spec_number(list.len() as int, spec_same(list, value));
    count == if there > 0xffff_ffff {
        0xffff_ffff
    } else {
        there
    }
}

/// PD-1 to PD-6. Whether a line of the dashboard holds of the facts, with
/// everything it says. Written from the rows of D590's table, finding by
/// finding, where [`spec_audit`] walks the lists.
pub closed spec fn spec_is_found(facts: Facts, line: ListedModel) -> bool {
    let all = facts.accounts@.len() as int;
    match line.finding {
        FindingModel::Common { what, accounts, elsewhere } => {
            &&& accounts.len() >= 1
            &&& accounts.len() >= 2 || elsewhere >= 1
            &&& match what {
                Shared::Address => {
                    let address = facts.accounts@[accounts[0]].address;
                    &&& address is Some
                    &&& spec_so_many(elsewhere, facts.elsewhere.addresses@, address->0)
                    &&& spec_exactly(accounts, all, |a: int| facts.accounts@[a].address == address)
                    &&& line.severity == if elsewhere >= 1 {
                        Severity::High
                    } else {
                        Severity::Info
                    }
                },
                Shared::Name => {
                    let name = facts.accounts@[accounts[0]].name;
                    &&& name is Some
                    &&& spec_so_many(elsewhere, facts.elsewhere.names@, name->0)
                    &&& spec_exactly(accounts, all, |a: int| facts.accounts@[a].name == name)
                    &&& line.severity == if elsewhere >= 1 {
                        Severity::High
                    } else {
                        Severity::Info
                    }
                },
                Shared::Server => {
                    let server = facts.accounts@[accounts[0]].server;
                    &&& spec_so_many(elsewhere, facts.elsewhere.servers@, server)
                    &&& spec_exactly(accounts, all, |a: int| facts.accounts@[a].server == server)
                    &&& line.severity == if elsewhere >= 1 {
                        Severity::Medium
                    } else {
                        Severity::Info
                    }
                },
            }
        },
        FindingModel::SharedRooms { accounts, rooms } => {
            &&& accounts.len() >= 2
            &&& rooms >= 1
            &&& rooms == spec_number(
                facts.rooms@.len() as int,
                |r: int| spec_number(all, |a: int| spec_in_room(facts, r, a)) >= 2,
            )
            &&& spec_exactly(
                accounts,
                all,
                |a: int|
                    exists|r: int, b: int|
                        0 <= r < facts.rooms@.len() && b != a && #[trigger] spec_in_room(
                            facts,
                            r,
                            b,
                        ) && spec_in_room(facts, r, a),
            )
            &&& line.severity is Info
        },
        FindingModel::RoomsElsewhere { account, rooms } => {
            &&& 0 <= account < all
            &&& rooms >= 1
            &&& rooms == spec_number(
                facts.rooms@.len() as int,
                |r: int| spec_in_room(facts, r, account) && facts.rooms@[r].elsewhere,
            )
            &&& line.severity is Medium
        },
        FindingModel::KeyPool { accounts } => {
            &&& accounts.len() >= 2
            &&& spec_exactly(accounts, all, |a: int| facts.accounts@[a].pool)
            &&& line.severity is Info
        },
        FindingModel::Device { device, account, name, stale, unsigned } => {
            let one = facts.devices@[device];
            &&& 0 <= device < facts.devices@.len()
            &&& account == one.account
            &&& name || stale || unsigned
            &&& name <==> one.name is Reveals || one.name is Software
                || one.name is Other
            // 90 days of 86,400 seconds.
            &&& stale <==> !one.this && one.seen is Some && one.seen->0 + 90 * 86_400_000
                <= one.asked
            &&& unsigned <==> !one.this && one.signed is Some && !one.signed->0
            &&& line.severity is High <==> one.name is Reveals
            &&& line.severity is Info <==> one.name is Other && !stale && !unsigned
        },
        FindingModel::TimeZone { account } => {
            &&& 0 <= account < all
            &&& facts.accounts@[account].timezone
            &&& line.severity is High
        },
        FindingModel::Bound { account, count } => {
            &&& 0 <= account < all
            &&& 1 <= count == facts.accounts@[account].bound
            &&& line.severity is Info
        },
        FindingModel::PlainChats { account, count } => {
            &&& 0 <= account < all
            &&& 1 <= count == facts.accounts@[account].plain_chats
            &&& line.severity is Medium
        },
        FindingModel::Pictures { account, places, others } => {
            &&& 0 <= account < all
            &&& places == facts.accounts@[account].places
            &&& others == facts.accounts@[account].others
            &&& places + others >= 1
            &&& line.severity is High <==> places >= 1
            &&& line.severity is Medium <==> places == 0
        },
        FindingModel::HomeNetwork { account, marked } => {
            &&& 0 <= account < all
            &&& facts.accounts@[account].sighting == Some(
                if marked {
                    Sighting::Home
                } else {
                    Sighting::Unexpected
                },
            )
            &&& line.severity is High
        },
        FindingModel::Relaxed { setting, accounts, room_accounts, in_rooms } => {
            let one = facts.settings@[setting];
            &&& 0 <= setting < facts.settings@.len()
            &&& accounts.len() >= 1 || room_accounts.len() >= 1
            &&& spec_exactly(
                accounts,
                all,
                |a: int| a >= one.accounts@.len() || one.accounts@[a].looser,
            )
            &&& spec_exactly(
                room_accounts,
                all,
                |a: int| a < one.accounts@.len() && one.accounts@[a].rooms >= 1,
            )
            // The sum, or the largest number there is when it is larger.
            &&& in_rooms == {
                let sum = Seq::new(
                    all as nat,
                    |a: int|
                        if a < one.accounts@.len() {
                            one.accounts@[a].rooms as int
                        } else {
                            0
                        },
                ).fold_left(0int, |before: int, more: int| before + more);
                if sum <= 0xffff_ffff {
                    sum
                } else {
                    0xffff_ffff
                }
            }
            &&& line.severity is Medium
        },
        FindingModel::NoPassphrase => {
            &&& facts.passphrase is Some
            &&& !facts.passphrase->0
            &&& line.severity is Info
        },
    }
}

/// PD-7. Where a section stands.
pub closed spec fn spec_section_place(section: Section) -> int {
    match section {
        Section::Between => 1,
        Section::Devices => 2,
        Section::Profile => 3,
        Section::Settings => 4,
    }
}

/// PD-6. How serious a severity is, as a number: the higher, the more.
pub closed spec fn spec_weight(severity: Severity) -> int {
    match severity {
        Severity::High => 3,
        Severity::Medium => 2,
        Severity::Info => 1,
    }
}

/// PD-7. Where a finding's row stands in D590's table, among the rows of its
/// section that can be as serious. What D982 and D985 added stands behind
/// them (PD-17, PD-20).
pub closed spec fn spec_row(finding: FindingModel) -> int {
    match finding {
        FindingModel::Common { what: Shared::Address, .. } => 1,
        FindingModel::Common { what: Shared::Name, .. } => 2,
        FindingModel::Common { what: Shared::Server, .. } => 3,
        FindingModel::RoomsElsewhere { .. } => 4,
        FindingModel::SharedRooms { .. } => 4,
        FindingModel::Device { .. } => 5,
        FindingModel::TimeZone { .. } => 6,
        FindingModel::Pictures { .. } => 7,
        FindingModel::Bound { .. } => 8,
        FindingModel::PlainChats { .. } => 9,
        FindingModel::Relaxed { .. } => 10,
        FindingModel::KeyPool { .. } => 11,
        FindingModel::HomeNetwork { .. } => 12,
        FindingModel::NoPassphrase => 13,
    }
}

/// PD-7. The place in the shell's lists that a finding is about: its account,
/// the first of several, its device or its setting.
pub closed spec fn spec_input_place(finding: FindingModel) -> int {
    match finding {
        FindingModel::Common { accounts, .. } => accounts[0],
        FindingModel::SharedRooms { .. } => 0,
        FindingModel::KeyPool { .. } => 0,
        FindingModel::RoomsElsewhere { account, .. } => account,
        FindingModel::Device { device, .. } => device,
        FindingModel::TimeZone { account } => account,
        FindingModel::Bound { account, .. } => account,
        FindingModel::PlainChats { account, .. } => account,
        FindingModel::Pictures { account, .. } => account,
        FindingModel::HomeNetwork { account, .. } => account,
        FindingModel::Relaxed { setting, .. } => setting,
        FindingModel::NoPassphrase => 0,
    }
}

/// PD-7. Whether the line `a` stands before the line `b`: by section, then
/// the more serious one, then by the rows of D590's table, then by the order
/// of the shell's lists.
pub closed spec fn spec_before(a: ListedModel, b: ListedModel) -> bool {
    let section_a = spec_section_place(spec_section(a.finding));
    let section_b = spec_section_place(spec_section(b.finding));
    ||| section_a < section_b
    ||| section_a == section_b && spec_weight(a.severity) > spec_weight(b.severity)
    ||| section_a == section_b && a.severity == b.severity && spec_row(a.finding) < spec_row(
        b.finding,
    )
    ||| section_a == section_b && a.severity == b.severity && spec_row(a.finding) == spec_row(
        b.finding,
    ) && spec_input_place(a.finding) < spec_input_place(b.finding)
}

// ---------------------------------------------------------------------------
// Device names.
// ---------------------------------------------------------------------------
/// PD-9. Words 0 to 15 for apps and systems: Matrix clients.
#[verifier::opaque]
pub closed spec fn spec_software_0(i: int) -> Seq<char> {
    if i == 0 {
        "element"@
    } else if i == 1 {
        "schildi"@
    } else if i == 2 {
        "fluffychat"@
    } else if i == 3 {
        "nheko"@
    } else if i == 4 {
        "neochat"@
    } else if i == 5 {
        "cinny"@
    } else if i == 6 {
        "fractal"@
    } else if i == 7 {
        "quaternion"@
    } else if i == 8 {
        "gomuks"@
    } else if i == 9 {
        "iamb"@
    } else if i == 10 {
        "hydrogen"@
    } else if i == 11 {
        "syphon"@
    } else if i == 12 {
        "beeper"@
    } else if i == 13 {
        "commet"@
    } else if i == 14 {
        "thunderbird"@
    } else {
        "kyubi"@
    }
}

/// PD-9. Words 16 to 31: browsers and what they are built on, and computers.
#[verifier::opaque]
pub closed spec fn spec_software_1(i: int) -> Seq<char> {
    if i == 16 {
        "firefox"@
    } else if i == 17 {
        "chrome"@
    } else if i == 18 {
        "chromium"@
    } else if i == 19 {
        "safari"@
    } else if i == 20 {
        "vivaldi"@
    } else if i == 21 {
        "mozilla"@
    } else if i == 22 {
        "webkit"@
    } else if i == 23 {
        "electron"@
    } else if i == 24 {
        "browser"@
    } else if i == 25 {
        "windows"@
    } else if i == 26 {
        "macos"@
    } else if i == 27 {
        "mac os"@
    } else if i == 28 {
        "macbook"@
    } else if i == 29 {
        "macintosh"@
    } else if i == 30 {
        "imac"@
    } else {
        "linux"@
    }
}

/// PD-9. Words 32 to 47: systems, and phones by which one tells the system.
#[verifier::opaque]
pub closed spec fn spec_software_2(i: int) -> Seq<char> {
    if i == 32 {
        "ubuntu"@
    } else if i == 33 {
        "debian"@
    } else if i == 34 {
        "fedora"@
    } else if i == 35 {
        "nixos"@
    } else if i == 36 {
        "freebsd"@
    } else if i == 37 {
        "whonix"@
    } else if i == 38 {
        "android"@
    } else if i == 39 {
        "grapheneos"@
    } else if i == 40 {
        "lineageos"@
    } else if i == 41 {
        "sailfish"@
    } else if i == 42 {
        "iphone"@
    } else if i == 43 {
        "ipad"@
    } else if i == 44 {
        "ios"@
    } else if i == 45 {
        "samsung"@
    } else if i == 46 {
        "galaxy"@
    } else {
        "pixel"@
    }
}

/// PD-9. The words for apps and systems, in the order they are looked for.
/// All are lowercase, and none stands in a name that
/// [`crate::device_name::generate`] gives.
pub closed spec fn spec_software() -> Seq<Seq<char>> {
    Seq::new(
        48,
        |i: int|
            if i < 16 {
                spec_software_0(i)
            } else if i < 32 {
                spec_software_1(i)
            } else {
                spec_software_2(i)
            },
    )
}

/// PD-9. A name that says nothing: it holds no character but white space, or
/// none at all.
pub closed spec fn spec_blank(name: Seq<char>) -> bool {
    forall|i: int| 0 <= i < name.len() ==> vstd::std_specs::char::is_white_space(#[trigger] name[i])
}

/// PD-9. Whether some entry of the list stands in the name, as DN-6 has it:
/// anywhere in it, ASCII letters compared without their case.
pub closed spec fn spec_holds_one(name: Seq<char>, list: Seq<Seq<char>>) -> bool {
    exists|k: int| #[trigger] spec_flags(name, list, k)
}

/// PD-9. What a device's public name gives away.
pub closed spec fn spec_name_kind(name: Option<Seq<char>>, own: Seq<Seq<char>>) -> DeviceName {
    match name {
        None => DeviceName::Unnamed,
        Some(name) => if spec_blank(name) {
            DeviceName::Unnamed
        } else if spec_holds_one(name, own) {
            DeviceName::Reveals
        } else if spec_holds_one(name, spec_software()) {
            DeviceName::Software
        } else {
            DeviceName::Other
        },
    }
}

/// The text of a name that may be absent.
pub closed spec fn spec_text(name: Option<&str>) -> Option<Seq<char>> {
    match name {
        Some(text) => Some(text@),
        None => None,
    }
}

// ---------------------------------------------------------------------------
// Restoring a default.
// ---------------------------------------------------------------------------
/// PD-10. Whether what the profile inherits is looser than the default: the
/// value of a profile it extends, or without one the application's.
pub closed spec fn spec_inherits_looser(places: Places) -> bool {
    match places.base {
        Some(looser) => looser,
        None => places.application == Some(true),
    }
}

/// PD-10. Whether a looser value stays in force that restoring the default
/// does not take away: one that holds for the whole process, or the
/// application's for a setting that no profile may hold. What a profile or an
/// account has of such a setting is ignored, so it stands over nothing.
pub closed spec fn spec_left(places: Places, in_profile: bool) -> bool {
    ||| places.policy == Some(true)
    ||| places.session == Some(true)
    ||| places.command_line == Some(true)
    ||| !in_profile && places.application == Some(true)
}

/// PD-10. What restoring a setting's default does.
pub closed spec fn spec_undo(places: Places, in_profile: bool) -> Undoing {
    // A value of the profile's own that is safe enough stands over what it
    // inherits, and stays.
    let over = spec_inherits_looser(places) && places.profile != Some(false);
    Undoing {
        profile: if over && in_profile {
            OwnValue::SetDefault
        } else if places.profile == Some(true) {
            OwnValue::Remove
        } else {
            OwnValue::Keep
        },
        account: places.account == Some(true),
        held: spec_left(places, in_profile),
    }
}

/// PD-10. The value a setting has at each place, as a number: the higher, the
/// less safe. What [`Places`] says of each, before it is judged.
pub ghost struct PlaceValues {
    /// In the application's file.
    pub application: Option<int>,
    /// In the nearest profile that this one extends.
    pub base: Option<int>,
    /// In the profile's own file.
    pub profile: Option<int>,
    /// In the account's file.
    pub account: Option<int>,
    /// On the command line.
    pub command_line: Option<int>,
    /// By a toggle of this session.
    pub session: Option<int>,
    /// By a policy.
    pub policy: Option<int>,
}

/// PD-10. A place judged against the default.
pub closed spec fn spec_judged(value: Option<int>, default: int) -> Option<bool> {
    match value {
        Some(value) => Some(value > default),
        None => None,
    }
}

/// PD-10. All places judged against the default.
pub closed spec fn spec_judged_all(values: PlaceValues, default: int) -> Places {
    Places {
        application: spec_judged(values.application, default),
        base: spec_judged(values.base, default),
        profile: spec_judged(values.profile, default),
        account: spec_judged(values.account, default),
        command_line: spec_judged(values.command_line, default),
        session: spec_judged(values.session, default),
        policy: spec_judged(values.policy, default),
    }
}

/// PD-10. The value the account has outside any room: that of the narrowest
/// place that sets one (configuration.md, *Layer order*, for a setting that is
/// replaced), or the default. What stands in a profile or in an account is
/// ignored when the setting's max scope is broader than that.
pub closed spec fn spec_effective(
    values: PlaceValues,
    default: int,
    in_profile: bool,
    in_account: bool,
) -> int {
    if values.policy is Some {
        values.policy->0
    } else if values.session is Some {
        values.session->0
    } else if values.command_line is Some {
        values.command_line->0
    } else if in_account && values.account is Some {
        values.account->0
    } else if in_profile && values.profile is Some {
        values.profile->0
    } else if in_profile && values.base is Some {
        values.base->0
    } else if values.application is Some {
        values.application->0
    } else {
        default
    }
}

/// PD-10. The values once the shell did what the answer says.
pub closed spec fn spec_undone(values: PlaceValues, default: int, undoing: Undoing) -> PlaceValues {
    PlaceValues {
        application: values.application,
        base: values.base,
        profile: match undoing.profile {
            OwnValue::Keep => values.profile,
            OwnValue::Remove => None,
            OwnValue::SetDefault => Some(default),
        },
        account: if undoing.account {
            None
        } else {
            values.account
        },
        command_line: values.command_line,
        session: values.session,
        policy: values.policy,
    }
}

// ---------------------------------------------------------------------------
// Dismissals.
// ---------------------------------------------------------------------------
/// PD-11. Which finding it is, whomever it concerns.
pub closed spec fn spec_kind(finding: FindingModel) -> Kind {
    match finding {
        FindingModel::Common { what: Shared::Address, .. } => Kind::Address,
        FindingModel::Common { what: Shared::Name, .. } => Kind::Name,
        FindingModel::Common { what: Shared::Server, .. } => Kind::Server,
        FindingModel::SharedRooms { .. } => Kind::SharedRooms,
        FindingModel::RoomsElsewhere { .. } => Kind::RoomsElsewhere,
        FindingModel::KeyPool { .. } => Kind::KeyPool,
        FindingModel::Device { .. } => Kind::Device,
        FindingModel::TimeZone { .. } => Kind::TimeZone,
        FindingModel::Bound { .. } => Kind::Bound,
        FindingModel::PlainChats { .. } => Kind::PlainChats,
        FindingModel::Pictures { .. } => Kind::Pictures,
        FindingModel::HomeNetwork { .. } => Kind::HomeNetwork,
        FindingModel::Relaxed { .. } => Kind::Relaxed,
        FindingModel::NoPassphrase => Kind::NoPassphrase,
    }
}

/// PD-11, PD-20. The accounts a finding is about: none for the passphrase,
/// which is that of the whole installation.
pub closed spec fn spec_concerned(finding: FindingModel) -> Seq<int> {
    match finding {
        FindingModel::Common { accounts, .. } => accounts,
        FindingModel::SharedRooms { accounts, .. } => accounts,
        FindingModel::KeyPool { accounts } => accounts,
        FindingModel::RoomsElsewhere { account, .. } => seq![account],
        FindingModel::Device { account, .. } => seq![account],
        FindingModel::TimeZone { account } => seq![account],
        FindingModel::Bound { account, .. } => seq![account],
        FindingModel::PlainChats { account, .. } => seq![account],
        FindingModel::Pictures { account, .. } => seq![account],
        FindingModel::HomeNetwork { account, .. } => seq![account],
        FindingModel::Relaxed { accounts, .. } => accounts,
        FindingModel::NoPassphrase => Seq::empty(),
    }
}

/// PD-11. The accounts whose rooms a finding is about.
pub closed spec fn spec_concerned_rooms(finding: FindingModel) -> Seq<int> {
    match finding {
        FindingModel::Relaxed { room_accounts, .. } => room_accounts,
        _ => Seq::empty(),
    }
}

/// PD-11, PD-18. The number whose growth brings a finding back. That the user
/// marked the network counts as one more than that it is only no known VPN.
pub closed spec fn spec_growing(finding: FindingModel) -> int {
    match finding {
        FindingModel::Common { elsewhere, .. } => elsewhere,
        FindingModel::Bound { count, .. } => count,
        FindingModel::PlainChats { count, .. } => count,
        FindingModel::Pictures { places, .. } => places,
        FindingModel::HomeNetwork { marked, .. } => if marked {
            1
        } else {
            0
        },
        FindingModel::Relaxed { in_rooms, .. } => in_rooms,
        _ => 0,
    }
}

/// PD-11. The stable numbers of the accounts at these places.
pub closed spec fn spec_ids(ids: Seq<u64>, places: Seq<int>) -> Seq<u64> {
    Seq::new(places.len(), |i: int| ids[places[i]])
}

/// PD-11. Whether every account at these places has a stable number.
pub closed spec fn spec_numbered(places: Seq<int>, ids: Seq<u64>) -> bool {
    forall|i: int| 0 <= i < places.len() ==> 0 <= #[trigger] places[i] < ids.len()
}

/// PD-11. What a dismissal keeps of a finding, or nothing when an account it
/// concerns has no stable number.
pub closed spec fn spec_mark(line: ListedModel, ids: Seq<u64>, subject: u64) -> Option<MarkModel> {
    let finding = line.finding;
    let concerned = spec_concerned(finding);
    let rooms = spec_concerned_rooms(finding);
    if spec_numbered(concerned, ids) && spec_numbered(rooms, ids) {
        Some(
            MarkModel {
                kind: spec_kind(finding),
                subject: if finding is Common || finding is Device || finding is Relaxed
                    || finding is HomeNetwork {
                    subject
                } else {
                    0
                },
                accounts: spec_ids(ids, concerned),
                room_accounts: spec_ids(ids, rooms),
                severity: line.severity,
                count: spec_growing(finding) as u32,
                others: match finding {
                    FindingModel::Pictures { others, .. } => others as u32,
                    _ => 0,
                },
                name: finding is Device && finding->name,
                stale: finding is Device && finding->stale,
                unsigned: finding is Device && finding->unsigned,
            },
        )
    } else {
        None
    }
}

/// A mark that may be absent, as the specification reads it.
pub closed spec fn spec_mark_view(mark: Option<Mark>) -> Option<MarkModel> {
    match mark {
        Some(mark) => Some(mark@),
        None => None,
    }
}

/// PD-12. Whether every member of `these` is one of `those`.
pub closed spec fn spec_among(these: Seq<u64>, those: Seq<u64>) -> bool {
    forall|id: u64| #[trigger] these.contains(id) ==> those.contains(id)
}

/// PD-12. Whether the dismissal of one finding covers another: the same
/// finding of the same thing, for no other account, no greater,
/// no more serious and with no other reason.
pub closed spec fn spec_covers(dismissed: MarkModel, now: MarkModel) -> bool {
    &&& dismissed.kind == now.kind
    &&& dismissed.subject == now.subject
    &&& spec_among(now.accounts, dismissed.accounts)
    &&& spec_among(now.room_accounts, dismissed.room_accounts)
    &&& spec_weight(now.severity) <= spec_weight(dismissed.severity)
    &&& now.count <= dismissed.count
    &&& now.others <= dismissed.others
    &&& now.name ==> dismissed.name
    &&& now.stale ==> dismissed.stale
    &&& now.unsigned ==> dismissed.unsigned
}

/// The marks of a list as the specification reads them.
pub closed spec fn spec_marks(marks: Seq<Mark>) -> Seq<MarkModel> {
    Seq::new(marks.len(), |i: int| marks[i]@)
}

/// PD-19. Whether two marks are of the same finding about the same thing for
/// the same accounts, however it stands with it.
pub closed spec fn spec_same_finding(a: MarkModel, b: MarkModel) -> bool {
    &&& a.kind == b.kind
    &&& a.subject == b.subject
    &&& spec_among(a.accounts, b.accounts)
    &&& spec_among(b.accounts, a.accounts)
}

/// PD-19. Whether a kept dismissal is over: it is of a network that a
/// homeserver saw, the homeserver of each of its accounts has answered since,
/// and the finding it was made for is not listed any more.
pub closed spec fn spec_over(dismissed: MarkModel, now: Seq<MarkModel>, checked: Seq<u64>) -> bool {
    &&& dismissed.kind is HomeNetwork
    &&& spec_among(dismissed.accounts, checked)
    &&& !exists|i: int| 0 <= i < now.len() && spec_same_finding(dismissed, #[trigger] now[i])
}

/// PD-13. Whether the line at `at` counts in the window bar: it is as serious
/// as can be, and is not said to be dismissed.
pub closed spec fn spec_open_at(listed: Seq<Listed>, dismissed: Seq<bool>, at: int) -> bool {
    listed[at].severity is High && !(at < dismissed.len() && dismissed[at])
}

// ---------------------------------------------------------------------------
// The types.
// ---------------------------------------------------------------------------
/// How serious a finding is: by who can use it (D590).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// It links accounts of two profiles, or says who or where the user is
    /// to people outside.
    High,
    /// It narrows that down, or is easy to do away with.
    Medium,
    /// Worth knowing, and may be wanted.
    Info,
}

/// What several accounts can have in common.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Shared {
    /// The address that their homeservers see.
    Address,
    /// The public display name.
    Name,
    /// The homeserver.
    Server,
}

/// What a device's public name gives away.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeviceName {
    /// The device has no public name, or a blank one.
    Unnamed,
    /// It holds one of the user's own strings: the computer's name, the
    /// user's name on it, the account's user name or its homeserver.
    Reveals,
    /// It says which app or system the device runs.
    Software,
    /// It is some other name.
    Other,
}

/// What is known of one account of the profile.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct AccountFacts {
    /// A number for its homeserver: equal exactly for equal homeservers.
    pub server: u64,
    /// A number for the address its homeserver sees: equal exactly for
    /// accounts whose homeservers see one address. `None` over Tor with
    /// circuits of its own, or when it is not known.
    pub address: Option<u64>,
    /// A number for its public display name. `None` when it has none or it is
    /// not known.
    pub name: Option<u64>,
    /// Whether its public profile is known to give a time zone.
    pub timezone: bool,
    /// How many e-mail addresses and phone numbers are known to be bound to
    /// it.
    pub bound: u32,
    /// How many direct chats without encryption it has joined.
    pub plain_chats: u32,
    /// How many of its own pictures that kyubi looked at say where they were
    /// taken.
    pub places: u32,
    /// How many of them carry other data and no place.
    pub others: u32,
    /// Whether its key pool is on.
    pub pool: bool,
    /// Whether its homeserver last saw it from a network that is a finding
    /// (D982), as [`sighting`](crate::address_facts::sighting) says. `None`
    /// also when the homeserver was not asked, or gave no address.
    pub sighting: Option<Sighting>,
}

/// What the accounts of other profiles have, without saying which of them.
/// The numbers are those of [`AccountFacts`]. Each list has one entry for each
/// of these accounts of which it is known, so two that have the same are two
/// equal entries; the order says nothing.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Elsewhere {
    /// Their homeservers.
    pub servers: Vec<u64>,
    /// The addresses their homeservers see.
    pub addresses: Vec<u64>,
    /// Their display names.
    pub names: Vec<u64>,
}

/// A room that several of the user's accounts are in.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct RoomFacts {
    /// Which accounts of this profile are in it, as places in
    /// [`Facts::accounts`], in any order. One that is named twice counts
    /// once, and a place that no account has counts for nothing.
    pub accounts: Vec<usize>,
    /// Whether an account of another profile is in it.
    pub elsewhere: bool,
}

/// What is known of one device of an account.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DeviceFacts {
    /// The account, as a place in [`Facts::accounts`].
    pub account: usize,
    /// Whether it is the device that kyubi is.
    pub this: bool,
    /// What its public name gives away, as [`name_kind`] says.
    pub name: DeviceName,
    /// When it was last seen, in milliseconds since the Unix epoch, or `None`
    /// when that is not known.
    pub seen: Option<u64>,
    /// When the homeserver gave the answer that `seen` is from, in the same
    /// measure. It counts for nothing without `seen`.
    pub asked: u64,
    /// Whether the account's identity signed it, or `None` when the identity
    /// is not known. A device without device keys is not signed.
    pub signed: Option<bool>,
}

/// How a setting stands for one account.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct SettingAt {
    /// Whether the value it has for the account outside any room is looser
    /// than the default, as [`is_looser`] says.
    pub looser: bool,
    /// How many of the account's rooms and spaces set a looser value of their
    /// own.
    pub rooms: u32,
}

/// What is known of one setting with a safety order.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct SettingFacts {
    /// One entry for each account, in the order of [`Facts::accounts`]. For
    /// an account without an entry the value counts as looser; an entry past
    /// the accounts counts for nothing.
    pub accounts: Vec<SettingAt>,
}

/// Everything that [`audit`] looks at.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Facts {
    /// The accounts of the window's profile, in the order the shell shows
    /// them.
    pub accounts: Vec<AccountFacts>,
    /// What the accounts of other profiles have.
    pub elsewhere: Elsewhere,
    /// The rooms that several accounts are in, each once.
    pub rooms: Vec<RoomFacts>,
    /// The devices of the profile's accounts.
    pub devices: Vec<DeviceFacts>,
    /// The settings that are compared with their defaults.
    pub settings: Vec<SettingFacts>,
    /// Whether kyubi's keys are behind a passphrase of its own (D634): for the
    /// whole installation, whatever the accounts are. `Some(false)` when they
    /// lie in the system's keyring, and `None` when that is not known or there
    /// can be no passphrase, as in a test session.
    pub passphrase: Option<bool>,
}

/// One thing that is exposed. Accounts, devices and settings are places in
/// the lists of [`Facts`], and several accounts stand in ascending order.
#[derive(Clone, PartialEq, Eq)]
pub enum Finding {
    /// Accounts have one address, display name or homeserver.
    Common {
        /// What they have in common.
        what: Shared,
        /// The accounts of this profile that have it, all of them.
        accounts: Vec<usize>,
        /// How many accounts of other profiles have it too; the largest number
        /// there is when there are more.
        elsewhere: u32,
    },
    /// Accounts of this profile are in the same rooms.
    SharedRooms {
        /// The accounts that are in some room with another one.
        accounts: Vec<usize>,
        /// How many rooms have more than one of them.
        rooms: usize,
    },
    /// An account of another profile is in some of this account's rooms.
    RoomsElsewhere {
        /// The account.
        account: usize,
        /// In how many.
        rooms: usize,
    },
    /// The key pool is on for several accounts, so that each may read with the
    /// keys of the others.
    KeyPool {
        /// The accounts for which it is on, all of them.
        accounts: Vec<usize>,
    },
    /// A device gives something away, or should not be there any more.
    Device {
        /// The device.
        device: usize,
        /// The account it belongs to, as its facts have it. That may be the
        /// place of no account, when they do.
        account: usize,
        /// Whether its public name is a reason.
        name: bool,
        /// Whether it was not seen for 90 days when the homeserver was asked.
        stale: bool,
        /// Whether the account's identity did not sign it.
        unsigned: bool,
    },
    /// The account's public profile gives a time zone.
    TimeZone {
        /// The account.
        account: usize,
    },
    /// E-mail addresses or phone numbers are bound to the account.
    Bound {
        /// The account.
        account: usize,
        /// How many.
        count: u32,
    },
    /// The account has direct chats without encryption.
    PlainChats {
        /// The account.
        account: usize,
        /// How many.
        count: u32,
    },
    /// The account's own pictures carry data of their own.
    Pictures {
        /// The account.
        account: usize,
        /// How many say where they were taken.
        places: u32,
        /// How many carry only other data.
        others: u32,
    },
    /// The account's homeserver saw it from where the user is.
    HomeNetwork {
        /// The account.
        account: usize,
        /// Whether the user marked the network as their home network. If not,
        /// it is no known VPN or hosting network, where a VPN is expected.
        marked: bool,
    },
    /// A setting is less safe than its default.
    Relaxed {
        /// The setting.
        setting: usize,
        /// The accounts whose value is looser outside any room.
        accounts: Vec<usize>,
        /// The accounts with rooms or spaces that set a looser value.
        room_accounts: Vec<usize>,
        /// How many rooms and spaces do, of all accounts together; the
        /// largest number there is when there are more.
        in_rooms: u32,
    },
    /// Kyubi has no passphrase of its own, so its keys lie in the system's
    /// keyring, which other programs of the user may be able to read (D985).
    /// It is about the installation, and names no account.
    NoPassphrase,
}

impl View for Finding {
    type V = FindingModel;

    closed spec fn view(&self) -> FindingModel {
        match *self {
            Finding::Common { what, accounts, elsewhere } => FindingModel::Common {
                what,
                accounts: spec_ints(accounts@),
                elsewhere: elsewhere as int,
            },
            Finding::SharedRooms { accounts, rooms } => FindingModel::SharedRooms {
                accounts: spec_ints(accounts@),
                rooms: rooms as int,
            },
            Finding::RoomsElsewhere { account, rooms } => FindingModel::RoomsElsewhere {
                account: account as int,
                rooms: rooms as int,
            },
            Finding::KeyPool { accounts } => FindingModel::KeyPool {
                accounts: spec_ints(accounts@),
            },
            Finding::Device { device, account, name, stale, unsigned } => FindingModel::Device {
                device: device as int,
                account: account as int,
                name,
                stale,
                unsigned,
            },
            Finding::TimeZone { account } => FindingModel::TimeZone { account: account as int },
            Finding::Bound { account, count } => FindingModel::Bound {
                account: account as int,
                count: count as int,
            },
            Finding::PlainChats { account, count } => FindingModel::PlainChats {
                account: account as int,
                count: count as int,
            },
            Finding::Pictures { account, places, others } => FindingModel::Pictures {
                account: account as int,
                places: places as int,
                others: others as int,
            },
            Finding::HomeNetwork { account, marked } => FindingModel::HomeNetwork {
                account: account as int,
                marked,
            },
            Finding::Relaxed {
                setting,
                accounts,
                room_accounts,
                in_rooms,
            } => FindingModel::Relaxed {
                setting: setting as int,
                accounts: spec_ints(accounts@),
                room_accounts: spec_ints(room_accounts@),
                in_rooms: in_rooms as int,
            },
            Finding::NoPassphrase => FindingModel::NoPassphrase,
        }
    }
}

/// A finding, with how serious it is.
#[derive(Clone, PartialEq, Eq)]
pub struct Listed {
    /// The finding.
    pub finding: Finding,
    /// How serious it is.
    pub severity: Severity,
}

impl View for Listed {
    type V = ListedModel;

    closed spec fn view(&self) -> ListedModel {
        ListedModel { finding: self.finding@, severity: self.severity }
    }
}

/// A part of the dashboard, in the order they stand.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Section {
    /// What links accounts with each other.
    Between,
    /// The accounts' devices.
    Devices,
    /// The public profiles, bound addresses, pictures, and where a homeserver
    /// saw the user.
    Profile,
    /// Chats without encryption, settings, and that kyubi has no passphrase.
    Settings,
}

/// Where a setting has a value, outside any room, and whether that value is
/// looser than the default as [`is_looser`] says: `None` where a place sets
/// none, `Some(true)` for a looser one and `Some(false)` for any other.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Places {
    /// The application's file.
    pub application: Option<bool>,
    /// A profile that this one extends, the nearest that sets a value. What
    /// is built in for this profile counts here too.
    pub base: Option<bool>,
    /// The profile's own file.
    pub profile: Option<bool>,
    /// The account's file.
    pub account: Option<bool>,
    /// The command line.
    pub command_line: Option<bool>,
    /// A toggle of this session.
    pub session: Option<bool>,
    /// A policy, the last that sets a value: the user's lock file, the
    /// machine's, or a derived one.
    pub policy: Option<bool>,
}

/// What becomes of a setting's value in the profile's own file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OwnValue {
    /// Whatever is there stays, or nothing.
    Keep,
    /// The value is taken out.
    Remove,
    /// The default is written there, in place of a value or anew.
    SetDefault,
}

/// What restoring a setting's default does for one account. Nothing in it
/// changes another profile.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Undoing {
    /// What becomes of the value in the profile's file.
    pub profile: OwnValue,
    /// Whether the value in the account's file is taken out.
    pub account: bool,
    /// Whether a looser value is left that this cannot undo without reaching
    /// other profiles, which the shell tells the user.
    pub held: bool,
}

/// Which finding a dismissal is of. Each is a name of its own in the file the
/// dismissals are kept in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// [`Finding::Common`] of an address.
    Address,
    /// [`Finding::Common`] of a display name.
    Name,
    /// [`Finding::Common`] of a homeserver.
    Server,
    /// [`Finding::SharedRooms`].
    SharedRooms,
    /// [`Finding::RoomsElsewhere`].
    RoomsElsewhere,
    /// [`Finding::KeyPool`].
    KeyPool,
    /// [`Finding::Device`].
    Device,
    /// [`Finding::TimeZone`].
    TimeZone,
    /// [`Finding::Bound`].
    Bound,
    /// [`Finding::PlainChats`].
    PlainChats,
    /// [`Finding::Pictures`].
    Pictures,
    /// [`Finding::HomeNetwork`].
    HomeNetwork,
    /// [`Finding::Relaxed`].
    Relaxed,
    /// [`Finding::NoPassphrase`].
    NoPassphrase,
}

/// What a dismissal keeps of the finding it is of. It holds nothing that is
/// good only until kyubi ends: accounts and settings are not places in a
/// list here.
#[derive(Clone, PartialEq, Eq)]
pub struct Mark {
    /// Which finding it is.
    pub kind: Kind,
    /// The shell's stable number for the setting, by its key, for the device,
    /// by its ID and its name, for the address, the display name or the
    /// homeserver that accounts have in common, or for the network that a
    /// homeserver saw. 0 for every other finding.
    pub subject: u64,
    /// The stable numbers of the accounts it is about: none for
    /// [`Finding::NoPassphrase`], nor for a setting that only rooms loosen.
    pub accounts: Vec<u64>,
    /// For a setting, those of the accounts with rooms that loosen it.
    pub room_accounts: Vec<u64>,
    /// How serious it was.
    pub severity: Severity,
    /// The number whose growth brings it back: accounts of other profiles that
    /// have the same in common, bound addresses, chats, pictures that say a
    /// place, or rooms with a looser value; and 1 for a network that the user
    /// marked. 0 for every other finding, those of rooms among them.
    pub count: u32,
    /// For pictures, how many carry only other data.
    pub others: u32,
    /// For a device, whether its name was a reason.
    pub name: bool,
    /// For a device, whether it was not seen for long.
    pub stale: bool,
    /// For a device, whether it was not signed.
    pub unsigned: bool,
}

impl View for Mark {
    type V = MarkModel;

    closed spec fn view(&self) -> MarkModel {
        MarkModel {
            kind: self.kind,
            subject: self.subject,
            accounts: self.accounts@,
            room_accounts: self.room_accounts@,
            severity: self.severity,
            count: self.count,
            others: self.others,
            name: self.name,
            stale: self.stale,
            unsigned: self.unsigned,
        }
    }
}

// ---------------------------------------------------------------------------
// The decisions.
// ---------------------------------------------------------------------------
/// Lists what is exposed, from what is known.
///
/// - PD-1: an address, a display name or a homeserver is one finding for all
///   accounts of the profile that have it, when two of them do or an account
///   of another profile does.
/// - PD-2: the rooms that accounts of the profile share are one finding, and
///   those an account shares with another profile one for each account; so is
///   the key pool, when it is on for two accounts of the profile or more.
/// - PD-3: a device is a finding for its name, and another device than this
///   one also when it had not been seen for 90 days when the homeserver was
///   asked, or is not signed.
/// - PD-4: a time zone, bound addresses, and pictures that carry data.
/// - PD-5: chats without encryption, and a setting that is looser than its
///   default for an account or in rooms.
/// - PD-6: each is as serious as D590's table says.
/// - PD-17: that a homeserver saw an account from the user's home network, or
///   from no VPN where one is expected, one finding for each account.
/// - PD-20: that kyubi is known to have no passphrase, as the last line, once
///   whatever the accounts are, and also where there are none.
/// - PD-7: the list holds everything that is a finding, nothing else and
///   nothing twice, by section, the more serious first, then by the rows of
///   the table and the order of the shell's lists.
/// - PD-14: the function has no precondition and never panics, whatever
///   places and numbers the facts hold.
pub fn audit(facts: &Facts) -> (listed: Vec<Listed>)
    ensures
        spec_views(listed@) == spec_audit(*facts),
        // PD-1 to PD-6. Exactly what holds of the facts, as the rows of
        // D590's table say it.
        forall|line: ListedModel| #[trigger]
            spec_views(listed@).contains(line) <==> spec_is_found(*facts, line),
        // PD-7. In order, so nothing stands twice.
        forall|j: int, k: int|
            0 <= j < k < listed@.len() ==> spec_before(
                (#[trigger] listed@[j])@,
                (#[trigger] listed@[k])@,
            ),
        // PD-20. The last line says that there is no passphrase, exactly when
        // that is known, and no other line does.
        forall|i: int|
            0 <= i < listed@.len() ==> ((#[trigger] listed@[i]).finding is NoPassphrase
                <==> facts.passphrase == Some(false) && i == listed@.len() - 1),
        facts.passphrase == Some(false) ==> listed@.len() > 0 && listed@.last().severity is Info,
{
    let listed = walk(facts);
    proof {
        assert forall|line: ListedModel| #[trigger]
            spec_views(listed@).contains(line) <==> spec_is_found(*facts, line) by {
            lemma_audit_holds_what_is_found(*facts, line);
        }
        lemma_audit_in_order(*facts);
        assert forall|j: int, k: int| 0 <= j < k < listed@.len() implies spec_before(
            (#[trigger] listed@[j])@,
            (#[trigger] listed@[k])@,
        ) by {
            assert(spec_views(listed@)[j] == listed@[j]@);
            assert(spec_views(listed@)[k] == listed@[k]@);
        }
        lemma_last_line(*facts);
        assert forall|i: int| 0 <= i < listed@.len() implies ((
        #[trigger] listed@[i]).finding is NoPassphrase <==> facts.passphrase == Some(false) && i
            == listed@.len() - 1) by {
            assert(spec_views(listed@)[i] == listed@[i]@);
        }
    }
    listed
}

/// Says which part of the dashboard a finding stands in.
///
/// - PD-7: what links accounts stands first, then devices, then public
///   profiles, then what is less safe than it could be here. [`audit`] lists
///   the findings of one section together.
/// - PD-14: the function has no precondition and never panics.
pub fn section(finding: &Finding) -> (part: Section)
    ensures
        part == spec_section(finding@),
        // PD-7. Each section, by the findings in it.
        part is Between <==> finding is Common || finding is SharedRooms
            || finding is RoomsElsewhere || finding is KeyPool,
        part is Devices <==> finding is Device,
        part is Profile <==> finding is TimeZone || finding is Bound || finding is Pictures
            || finding is HomeNetwork,
        part is Settings <==> finding is PlainChats || finding is Relaxed
            || finding is NoPassphrase,
{
    match finding {
        Finding::Common { .. }
        | Finding::SharedRooms { .. }
        | Finding::RoomsElsewhere { .. }
        | Finding::KeyPool { .. } => Section::Between,
        Finding::Device { .. } => Section::Devices,
        Finding::TimeZone { .. }
        | Finding::Bound { .. }
        | Finding::Pictures { .. }
        | Finding::HomeNetwork { .. } => Section::Profile,
        Finding::PlainChats { .. }
        | Finding::Relaxed { .. }
        | Finding::NoPassphrase => Section::Settings,
    }
}

/// The models of a list's elements.
spec fn spec_members(list: Seq<Value>) -> Seq<ValueModel> {
    Seq::new(list.len(), |i: int| list[i]@)
}

/// Whether every member of one list is a member of the other.
fn all_members(these: &[Value], those: &[Value]) -> (all: bool)
    ensures
        all == forall|e: ValueModel| #[trigger]
            spec_members(these@).contains(e) ==> spec_members(those@).contains(e),
{
    let ghost members = spec_members(these@);
    let ghost others = spec_members(those@);
    let mut i: usize = 0;
    while i < these.len()
        invariant
            i <= these@.len(),
            members == spec_members(these@),
            others == spec_members(those@),
            forall|m: int| 0 <= m < i ==> others.contains(#[trigger] members[m]),
        decreases these@.len() - i,
    {
        let member = &these[i];
        let mut found = false;
        let mut j: usize = 0;
        while j < those.len() && !found
            invariant
                j <= those@.len(),
                others == spec_members(those@),
                found ==> others.contains(member@),
                !found ==> forall|m: int| 0 <= m < j ==> #[trigger] others[m] != member@,
            decreases those@.len() - j,
        {
            found = those[j].same(member);
            proof {
                assert(others[j as int] == those@[j as int]@);
            }
            j += 1;
        }
        proof {
            assert(members[i as int] == member@);
        }
        if !found {
            proof {
                assert(members.contains(member@));
            }
            return false;
        }
        i += 1;
    }
    true
}

/// Decides whether a value of a setting is looser than the setting's default:
/// not at least as safe by the setting's safety order (SR-3).
///
/// - PD-8: the default is not looser than itself, nor is a stricter value; a
///   value that the order cannot compare, such as a list that is neither
///   within the default nor holds it, is looser. A value of another shape
///   than the order's is the least safe of all.
/// - PD-14: the function has no precondition and never panics.
pub fn is_looser(order: SafeOrder, value: &Value, default: &Value) -> (looser: bool)
    ensures
        looser == !at_least_as_safe(order, value@, default@),
        // PD-8. Order by order, where both have its shape.
        order is Bool && value@ is Bool && default@ is Bool ==> (looser <==> default@->Bool_0
            == order->Bool_0 && value@->Bool_0 != order->Bool_0),
        order is Enum && value@ is Enum && default@ is Enum ==> (looser <==> value@->Enum_0
            > default@->Enum_0),
        order is Lower && value@ is Int && default@ is Int ==> (looser <==> value@->Int_0
            > default@->Int_0),
        order is Higher && value@ is Int && default@ is Int ==> (looser <==> value@->Int_0
            < default@->Int_0),
        order is Subset && value@ is List && default@ is List ==> (looser <==> exists|e: ValueModel|
         #[trigger]
            value@->List_0.contains(e) && !default@->List_0.contains(e)),
        order is Superset && value@ is List && default@ is List ==> (looser <==> exists|
            e: ValueModel,
        | #[trigger]
            default@->List_0.contains(e) && !value@->List_0.contains(e)),
        // PD-8. A text and a map have no order, so they are the least safe.
        value@ is Str || value@ is Map ==> (looser <==> match order {
            SafeOrder::Bool(_) => default@ is Bool,
            SafeOrder::Enum => default@ is Enum,
            SafeOrder::Lower | SafeOrder::Higher => default@ is Int,
            SafeOrder::Subset | SafeOrder::Superset => default@ is List,
        }),
{
    proof {
        if let Value::List(list) = value {
            assert(value@->List_0 =~= spec_members(list@));
        }
        if let Value::List(list) = default {
            assert(default@->List_0 =~= spec_members(list@));
        }
    }
    match (order, value, default) {
        (SafeOrder::Bool(safe), Value::Bool(now), Value::Bool(set)) => *set == safe && *now != safe,
        (SafeOrder::Enum, Value::Enum(now), Value::Enum(set)) => *now > *set,
        (SafeOrder::Lower, Value::Int(now), Value::Int(set)) => *now > *set,
        (SafeOrder::Higher, Value::Int(now), Value::Int(set)) => *now < *set,
        (SafeOrder::Subset, Value::List(now), Value::List(set)) => !all_members(now, set),
        (SafeOrder::Superset, Value::List(now), Value::List(set)) => !all_members(set, now),
        // A value of another shape than the order's is the least safe.
        (SafeOrder::Bool(_), _, Value::Bool(_))
        | (SafeOrder::Enum, _, Value::Enum(_))
        | (SafeOrder::Lower | SafeOrder::Higher, _, Value::Int(_))
        | (SafeOrder::Subset | SafeOrder::Superset, _, Value::List(_)) => true,
        _ => false,
    }
}

/// Says what a device's public name gives away. `own` holds the user's own
/// strings: the computer's name, the user's name on it, the account's user
/// name and its homeserver, those that are known.
///
/// - PD-9: without a name, or with one of white space alone, nothing. A name
///   that holds one of the user's own strings reveals it, whatever else it
///   says; any other that holds a word for an app or a system says that; and
///   the rest are other names. Both lists are matched as
///   [`check_typed`](crate::device_name::check_typed) matches (DN-6).
/// - PD-14: the function has no precondition and never panics.
pub fn name_kind(name: Option<&str>, own: &[String]) -> (kind: DeviceName)
    ensures
        kind == spec_name_kind(spec_text(name), spec_texts(own@)),
        // PD-9. Nothing is given away exactly by no name and by a blank one.
        kind is Unnamed <==> (name is None || forall|i: int|
            0 <= i < name->0@.len() ==> vstd::std_specs::char::is_white_space(
                #[trigger] name->0@[i],
            )),
        // PD-9. One of the user's own strings in it comes before anything.
        !(kind is Unnamed) ==> (kind is Reveals <==> exists|k: int| #[trigger]
            spec_flags(name->0@, spec_texts(own@), k)),
        // PD-9. Then a word for an app or a system, and what is left.
        kind is Software ==> exists|k: int| #[trigger] spec_flags(name->0@, spec_software(), k),
        kind is Other ==> forall|k: int| !#[trigger] spec_flags(name->0@, spec_software(), k),
{
    let Some(name) = name else {
        return DeviceName::Unnamed;
    };
    if blank(name) {
        return DeviceName::Unnamed;
    }
    match crate::device_name::check_typed(name, own) {
        Verdict::Flagged(_) => DeviceName::Reveals,
        Verdict::Clear => if holds_software(name) {
            DeviceName::Software
        } else {
            DeviceName::Other
        },
    }
}

/// Whether a place sets a value that is looser.
fn is_yes(place: Option<bool>) -> (yes: bool)
    ensures
        yes == (place == Some(true)),
{
    matches!(place, Some(true))
}

/// Decides what "restore the default" does to a setting for one account of
/// the profile (D592). `places` says where it has a value, outside any room,
/// and whether that is looser than the default; `in_profile` whether the
/// setting may be set in a profile at all (its max scope).
///
/// The answer for the profile's file is the same whichever of the profile's
/// accounts is asked for, so doing it once for each of them does no harm.
///
/// - PD-10: a looser value in the account's or the profile's file is taken
///   out; over a looser one that the profile inherits, its own file gets the
///   default; a policy's, the command line's and a session toggle's are left,
///   and so is the application's where no profile may hold the setting, and
///   the answer says so. No value that is not looser is touched or stood
///   over.
/// - PD-14: the function has no precondition and never panics.
pub fn undo(places: Places, in_profile: bool) -> (undoing: Undoing)
    ensures
        undoing == spec_undo(places, in_profile),
        // PD-10. The default is written over a looser value that is
        // inherited, unless the profile holds a value that is not looser.
        undoing.profile is SetDefault <==> in_profile && (places.base == Some(true) || (
        places.base is None && places.application == Some(true))) && (places.profile is None
            || places.profile == Some(true)),
        // PD-10. Its own looser value is taken out where nothing looser would
        // come through.
        undoing.profile is Remove <==> places.profile == Some(true) && (!in_profile || places.base
            == Some(false) || (places.base is None && places.application != Some(true))),
        undoing.account <==> places.account == Some(true),
        // PD-10. What is left is said, whatever else has a value.
        places.command_line == Some(true) ==> undoing.held,
        places.session == Some(true) ==> undoing.held,
        places.policy == Some(true) ==> undoing.held,
        !in_profile && places.application == Some(true) ==> undoing.held,
        undoing.held ==> places.command_line == Some(true) || places.session == Some(true)
            || places.policy == Some(true) || (!in_profile && places.application == Some(true)),
{
    let inherits_looser = match places.base {
        Some(looser) => looser,
        None => is_yes(places.application),
    };
    let over = inherits_looser && !matches!(places.profile, Some(false));
    let profile = if over && in_profile {
        OwnValue::SetDefault
    } else if is_yes(places.profile) {
        OwnValue::Remove
    } else {
        OwnValue::Keep
    };
    let held = is_yes(places.policy) || is_yes(places.session) || is_yes(places.command_line) || (
    !in_profile && is_yes(places.application));
    Undoing { profile, account: is_yes(places.account), held }
}

/// The stable numbers of the accounts at these places, if each has one.
fn numbers_of(places: &[usize], ids: &[u64]) -> (numbers: Option<Vec<u64>>)
    ensures
        numbers is Some <==> spec_numbered(spec_ints(places@), ids@),
        numbers is Some <==> forall|i: int|
            0 <= i < places@.len() ==> (#[trigger] places@[i]) < ids@.len(),
        numbers matches Some(numbers) ==> {
            &&& numbers@ == spec_ids(ids@, spec_ints(places@))
            &&& numbers@.len() == places@.len()
            &&& forall|i: int|
                0 <= i < places@.len() ==> numbers@[i] == ids@[#[trigger] places@[i] as int]
        },
{
    let ghost ints = spec_ints(places@);
    let mut numbers: Vec<u64> = Vec::new();
    let mut i: usize = 0;
    while i < places.len()
        invariant
            i <= places@.len(),
            ints == spec_ints(places@),
            numbers@.len() == i,
            forall|j: int| 0 <= j < i ==> (#[trigger] places@[j]) < ids@.len(),
            forall|j: int| 0 <= j < i ==> numbers@[j] == ids@[#[trigger] places@[j] as int],
        decreases places@.len() - i,
    {
        let place = places[i];
        proof {
            assert(ints[i as int] == place);
        }
        if place >= ids.len() {
            return None;
        }
        numbers.push(ids[place]);
        i += 1;
    }
    Some(numbers)
}

/// The stable number of one account, if it has one.
fn number_of(place: usize, ids: &[u64]) -> (numbers: Option<Vec<u64>>)
    ensures
        numbers is Some <==> spec_numbered(seq![place as int], ids@),
        numbers is Some <==> place < ids@.len(),
        numbers matches Some(numbers) ==> numbers@ == spec_ids(ids@, seq![place as int]) && numbers@
            == seq![ids@[place as int]],
{
    proof {
        assert(seq![place as int][0] == place);
    }
    if place < ids.len() {
        let numbers = vec![ids[place]];
        Some(numbers)
    } else {
        None
    }
}

/// Makes the mark by which a finding is known again: what a dismissal of it
/// keeps, and what an earlier dismissal is held against. `ids` holds a stable
/// number for each account, in the order of [`Facts::accounts`], and
/// `subject` one for the setting, by its key, for the device, by its ID and
/// its name, for the address, the display name or the homeserver in common, or
/// for the network of [`Finding::HomeNetwork`], by its number. It is not read
/// for any other finding.
///
/// `None` when an account of the finding has no number in `ids`: such a
/// finding cannot be dismissed, and nothing covers it.
///
/// - PD-11: the mark holds the finding's kind, its accounts by their numbers,
///   what they have in common, how serious it is, a device's reasons, and the
///   number whose growth brings it back. The number of rooms that accounts
///   share is not one of those (D593), so it is not kept.
/// - PD-18: for a network a homeserver saw it holds that network, and whether
///   the user marked it.
/// - PD-20: that there is no passphrase has a mark whatever `ids` holds, and
///   it holds nothing but its kind and severity.
/// - PD-14: the function has no precondition and never panics.
pub fn mark(listed: &Listed, ids: &[u64], subject: u64) -> (mark: Option<Mark>)
    ensures
        spec_mark_view(mark) == spec_mark(listed@, ids@, subject),
        // PD-11. There is one exactly when each account has a number.
        mark is Some <==> match listed.finding {
            Finding::Common { accounts, .. } => forall|i: int|
                0 <= i < accounts@.len() ==> (#[trigger] accounts@[i]) < ids@.len(),
            Finding::SharedRooms { accounts, .. } => forall|i: int|
                0 <= i < accounts@.len() ==> (#[trigger] accounts@[i]) < ids@.len(),
            Finding::KeyPool { accounts } => forall|i: int|
                0 <= i < accounts@.len() ==> (#[trigger] accounts@[i]) < ids@.len(),
            Finding::Relaxed { accounts, room_accounts, .. } => {
                &&& forall|i: int|
                    0 <= i < accounts@.len() ==> (#[trigger] accounts@[i]) < ids@.len()
                &&& forall|i: int|
                    0 <= i < room_accounts@.len() ==> (#[trigger] room_accounts@[i]) < ids@.len()
            },
            Finding::RoomsElsewhere { account, .. } => account < ids@.len(),
            Finding::Device { account, .. } => account < ids@.len(),
            Finding::TimeZone { account } => account < ids@.len(),
            Finding::Bound { account, .. } => account < ids@.len(),
            Finding::PlainChats { account, .. } => account < ids@.len(),
            Finding::Pictures { account, .. } => account < ids@.len(),
            Finding::HomeNetwork { account, .. } => account < ids@.len(),
            // PD-20. It concerns no account that could lack one.
            Finding::NoPassphrase => true,
        },
        // PD-11. What it holds, finding by finding.
        mark matches Some(m) ==> {
            let plain = m.count == 0 && m.others == 0;
            let no_reason = !m.name && !m.stale && !m.unsigned;
            let no_subject = m.subject == 0 && m.room_accounts@.len() == 0;
            &&& m.severity == listed.severity
            &&& match listed.finding {
                Finding::Common { what, accounts, elsewhere } => {
                    &&& m.kind == match what {
                        Shared::Address => Kind::Address,
                        Shared::Name => Kind::Name,
                        Shared::Server => Kind::Server,
                    }
                    &&& m.accounts@.len() == accounts@.len()
                    &&& forall|i: int|
                        0 <= i < accounts@.len() ==> m.accounts@[i]
                            == ids@[#[trigger] accounts@[i] as int]
                    &&& m.subject == subject && m.room_accounts@.len() == 0
                    &&& m.count == elsewhere && m.others == 0
                    &&& no_reason
                },
                Finding::SharedRooms { accounts, .. } => {
                    &&& m.kind is SharedRooms
                    &&& m.accounts@.len() == accounts@.len()
                    &&& forall|i: int|
                        0 <= i < accounts@.len() ==> m.accounts@[i]
                            == ids@[#[trigger] accounts@[i] as int]
                    &&& plain && no_reason && no_subject
                },
                Finding::KeyPool { accounts } => {
                    &&& m.kind is KeyPool
                    &&& m.accounts@.len() == accounts@.len()
                    &&& forall|i: int|
                        0 <= i < accounts@.len() ==> m.accounts@[i]
                            == ids@[#[trigger] accounts@[i] as int]
                    &&& plain && no_reason && no_subject
                },
                Finding::RoomsElsewhere { account, .. } => {
                    &&& m.kind is RoomsElsewhere
                    &&& m.accounts@ == seq![ids@[account as int]]
                    &&& plain && no_reason && no_subject
                },
                Finding::Device { account, name, stale, unsigned, .. } => {
                    &&& m.kind is Device
                    &&& m.accounts@ == seq![ids@[account as int]]
                    &&& m.subject == subject && m.room_accounts@.len() == 0
                    &&& m.name == name && m.stale == stale && m.unsigned == unsigned
                    &&& plain
                },
                Finding::TimeZone { account } => {
                    &&& m.kind is TimeZone
                    &&& m.accounts@ == seq![ids@[account as int]]
                    &&& plain && no_reason && no_subject
                },
                Finding::Bound { account, count } => {
                    &&& m.kind is Bound
                    &&& m.accounts@ == seq![ids@[account as int]]
                    &&& m.count == count && m.others == 0
                    &&& no_reason && no_subject
                },
                Finding::PlainChats { account, count } => {
                    &&& m.kind is PlainChats
                    &&& m.accounts@ == seq![ids@[account as int]]
                    &&& m.count == count && m.others == 0
                    &&& no_reason && no_subject
                },
                Finding::Pictures { account, places, others } => {
                    &&& m.kind is Pictures
                    &&& m.accounts@ == seq![ids@[account as int]]
                    &&& m.count == places && m.others == others
                    &&& no_reason && no_subject
                },
                Finding::HomeNetwork { account, marked } => {
                    &&& m.kind is HomeNetwork
                    &&& m.accounts@ == seq![ids@[account as int]]
                    &&& m.subject == subject && m.room_accounts@.len() == 0
                    &&& m.count == 1 <==> marked
                    &&& m.count == 0 <==> !marked
                    &&& m.others == 0
                    &&& no_reason
                },
                Finding::Relaxed { accounts, room_accounts, in_rooms, .. } => {
                    &&& m.kind is Relaxed
                    &&& m.subject == subject
                    &&& m.accounts@.len() == accounts@.len()
                    &&& forall|i: int|
                        0 <= i < accounts@.len() ==> m.accounts@[i]
                            == ids@[#[trigger] accounts@[i] as int]
                    &&& m.room_accounts@.len() == room_accounts@.len()
                    &&& forall|i: int|
                        0 <= i < room_accounts@.len() ==> m.room_accounts@[i]
                            == ids@[#[trigger] room_accounts@[i] as int]
                    &&& m.count == in_rooms && m.others == 0
                    &&& no_reason
                },
                Finding::NoPassphrase => {
                    &&& m.kind is NoPassphrase
                    &&& m.accounts@.len() == 0
                    &&& plain && no_reason && no_subject
                },
            }
        },
{
    let mut mark = Mark {
        kind: Kind::Address,
        subject: 0,
        accounts: Vec::new(),
        room_accounts: Vec::new(),
        severity: listed.severity,
        count: 0,
        others: 0,
        name: false,
        stale: false,
        unsigned: false,
    };
    proof {
        assert(mark.room_accounts@ =~= spec_ids(ids@, Seq::empty()));
    }
    match &listed.finding {
        Finding::Common { what, accounts, elsewhere } => {
            mark.kind = match what {
                Shared::Address => Kind::Address,
                Shared::Name => Kind::Name,
                Shared::Server => Kind::Server,
            };
            mark.subject = subject;
            mark.accounts = numbers_of(accounts, ids)?;
            mark.count = *elsewhere;
        },
        Finding::SharedRooms { accounts, .. } => {
            mark.kind = Kind::SharedRooms;
            mark.accounts = numbers_of(accounts, ids)?;
        },
        Finding::RoomsElsewhere { account, .. } => {
            mark.kind = Kind::RoomsElsewhere;
            mark.accounts = number_of(*account, ids)?;
        },
        Finding::KeyPool { accounts } => {
            mark.kind = Kind::KeyPool;
            mark.accounts = numbers_of(accounts, ids)?;
        },
        Finding::Device { account, name, stale, unsigned, .. } => {
            mark.kind = Kind::Device;
            mark.subject = subject;
            mark.accounts = number_of(*account, ids)?;
            mark.name = *name;
            mark.stale = *stale;
            mark.unsigned = *unsigned;
        },
        Finding::TimeZone { account } => {
            mark.kind = Kind::TimeZone;
            mark.accounts = number_of(*account, ids)?;
        },
        Finding::Bound { account, count } => {
            mark.kind = Kind::Bound;
            mark.accounts = number_of(*account, ids)?;
            mark.count = *count;
        },
        Finding::PlainChats { account, count } => {
            mark.kind = Kind::PlainChats;
            mark.accounts = number_of(*account, ids)?;
            mark.count = *count;
        },
        Finding::Pictures { account, places, others } => {
            mark.kind = Kind::Pictures;
            mark.accounts = number_of(*account, ids)?;
            mark.count = *places;
            mark.others = *others;
        },
        Finding::HomeNetwork { account, marked } => {
            mark.kind = Kind::HomeNetwork;
            mark.subject = subject;
            mark.accounts = number_of(*account, ids)?;
            if *marked {
                mark.count = 1;
            }
        },
        Finding::Relaxed { accounts, room_accounts, in_rooms, .. } => {
            mark.kind = Kind::Relaxed;
            mark.subject = subject;
            mark.accounts = numbers_of(accounts, ids)?;
            mark.room_accounts = numbers_of(room_accounts, ids)?;
            mark.count = *in_rooms;
        },
        Finding::NoPassphrase => {
            mark.kind = Kind::NoPassphrase;
        },
    }
    Some(mark)
}

/// How serious a severity is, as a number.
fn weight(severity: Severity) -> (weight: u8)
    ensures
        weight == spec_weight(severity),
{
    match severity {
        Severity::High => 3,
        Severity::Medium => 2,
        Severity::Info => 1,
    }
}

/// Whether two kinds are the same.
fn same_kind(a: Kind, b: Kind) -> (same: bool)
    ensures
        same == (a == b),
{
    matches!(
        (a, b),
        (Kind::Address, Kind::Address) | (Kind::Name, Kind::Name) | (Kind::Server, Kind::Server)
            | (Kind::SharedRooms, Kind::SharedRooms) | (Kind::RoomsElsewhere, Kind::RoomsElsewhere)
            | (Kind::KeyPool, Kind::KeyPool) | (Kind::Device, Kind::Device)
            | (Kind::TimeZone, Kind::TimeZone) | (Kind::Bound, Kind::Bound)
            | (Kind::PlainChats, Kind::PlainChats) | (Kind::Pictures, Kind::Pictures)
            | (Kind::HomeNetwork, Kind::HomeNetwork) | (Kind::Relaxed, Kind::Relaxed)
            | (Kind::NoPassphrase, Kind::NoPassphrase)
    )
}

/// Whether every one of these numbers is one of those.
fn among(these: &[u64], those: &[u64]) -> (all: bool)
    ensures
        all == spec_among(these@, those@),
        all == forall|i: int| 0 <= i < these@.len() ==> those@.contains(#[trigger] these@[i]),
{
    let mut i: usize = 0;
    while i < these.len()
        invariant
            i <= these@.len(),
            forall|m: int| 0 <= m < i ==> those@.contains(#[trigger] these@[m]),
        decreases these@.len() - i,
    {
        let id = these[i];
        let mut j: usize = 0;
        while j < those.len() && those[j] != id
            invariant
                j <= those@.len(),
                forall|m: int| 0 <= m < j ==> #[trigger] those@[m] != id,
            decreases those@.len() - j,
        {
            j += 1;
        }
        if j == those.len() {
            proof {
                assert(these@.contains(id));
            }
            return false;
        }
        i += 1;
    }
    true
}

/// Decides whether a dismissal covers a finding as it is now, both by their
/// marks. The shell also asks it which dismissals to forget when the user
/// brings a finding back.
///
/// - PD-12: it does exactly when it is the same finding, of the same setting,
///   device, address, name, homeserver or network, and nothing got worse: no
///   account joined, one of another profile included, no number grew, it is
///   not more serious, and a device has no reason it did not have.
/// - PD-14: the function has no precondition and never panics.
pub fn covers(dismissed: &Mark, now: &Mark) -> (covered: bool)
    ensures
        covered == spec_covers(dismissed@, now@),
        // PD-12. What brings a finding back, one by one.
        dismissed.kind != now.kind ==> !covered,
        dismissed.subject != now.subject ==> !covered,
        forall|i: int|
            0 <= i < now.accounts@.len() && !dismissed.accounts@.contains(
                #[trigger] now.accounts@[i],
            ) ==> !covered,
        forall|i: int|
            0 <= i < now.room_accounts@.len() && !dismissed.room_accounts@.contains(
                #[trigger] now.room_accounts@[i],
            ) ==> !covered,
        now.severity is High && !(dismissed.severity is High) ==> !covered,
        now.severity is Medium && dismissed.severity is Info ==> !covered,
        now.count > dismissed.count ==> !covered,
        now.others > dismissed.others ==> !covered,
        now.name && !dismissed.name ==> !covered,
        now.stale && !dismissed.stale ==> !covered,
        now.unsigned && !dismissed.unsigned ==> !covered,
{
    same_kind(dismissed.kind, now.kind) && dismissed.subject == now.subject && among(
        &now.accounts,
        &dismissed.accounts,
    ) && among(&now.room_accounts, &dismissed.room_accounts) && weight(now.severity) <= weight(
        dismissed.severity,
    ) && now.count <= dismissed.count && now.others <= dismissed.others && (!now.name
        || dismissed.name) && (!now.stale || dismissed.stale) && (!now.unsigned
        || dismissed.unsigned)
}

/// Decides whether a finding is dismissed: some dismissal covers it. `now` is
/// what [`mark`] gives for it.
///
/// - PD-12: one dismissal has to cover all of it; two that cover a part each
///   do not. A finding without a mark is not dismissed.
/// - PD-14: the function has no precondition and never panics.
pub fn is_dismissed(dismissals: &[Mark], now: Option<&Mark>) -> (dismissed: bool)
    ensures
        dismissed == (now matches Some(now) && exists|i: int|
            0 <= i < dismissals@.len() && spec_covers(#[trigger] dismissals@[i]@, now@)),
        now is None ==> !dismissed,
        dismissals@.len() == 0 ==> !dismissed,
{
    let Some(mark) = now else {
        return false;
    };
    let mut i: usize = 0;
    while i < dismissals.len()
        invariant
            i <= dismissals@.len(),
            now == Some(mark),
            forall|j: int| 0 <= j < i ==> !spec_covers(#[trigger] dismissals@[j]@, mark@),
        decreases dismissals@.len() - i,
    {
        if covers(&dismissals[i], mark) {
            return true;
        }
        i += 1;
    }
    false
}

/// Decides whether a kept dismissal is over, so that the shell forgets it: the
/// sighting it was made for is past (D982). `now` holds the marks of all the
/// findings that [`audit`] lists now, dismissed ones among them, and `checked`
/// the stable numbers of the accounts whose homeserver has answered since it was
/// dismissed, with or without an address, and `now` is of these answers.
///
/// - PD-19: a dismissal of [`Finding::HomeNetwork`] is over when the homeserver
///   of all its accounts has answered and none of the findings listed now is
///   the same one, for the same accounts and network. When the network is seen
///   again later, the finding is then a new one. No other dismissal is ever
///   over by this, nor one for an account that was not checked.
/// - PD-14: the function has no precondition and never panics.
pub fn is_over(dismissed: &Mark, now: &[Mark], checked: &[u64]) -> (over: bool)
    ensures
        over == spec_over(dismissed@, spec_marks(now@), checked@),
        // PD-19. What keeps a dismissal, one by one.
        !(dismissed.kind is HomeNetwork) ==> !over,
        forall|i: int|
            0 <= i < dismissed.accounts@.len() && !checked@.contains(
                #[trigger] dismissed.accounts@[i],
            ) ==> !over,
        forall|i: int|
            0 <= i < now@.len() && (#[trigger] now@[i]).kind is HomeNetwork && now@[i].subject
                == dismissed.subject && now@[i].accounts@.to_set() == dismissed.accounts@.to_set()
                ==> !over,
        // PD-19. And nothing else does.
        dismissed.kind is HomeNetwork && dismissed.accounts@.to_set().subset_of(checked@.to_set())
            && (forall|i: int|
            0 <= i < now@.len() && (#[trigger] now@[i]).kind is HomeNetwork ==> now@[i].subject
                != dismissed.subject || now@[i].accounts@.to_set() != dismissed.accounts@.to_set())
            ==> over,
{
    proof {
        lemma_among_is_subset(dismissed.accounts@, checked@);
    }
    if !same_kind(dismissed.kind, Kind::HomeNetwork) || !among(&dismissed.accounts, checked) {
        return false;
    }
    let mut i: usize = 0;
    while i < now.len()
        invariant
            i <= now@.len(),
            dismissed.kind is HomeNetwork,
            forall|j: int|
                0 <= j < i ==> !spec_same_finding(dismissed@, #[trigger] spec_marks(now@)[j]),
            forall|j: int|
                0 <= j < i && (#[trigger] now@[j]).kind is HomeNetwork && now@[j].subject
                    == dismissed.subject ==> now@[j].accounts@.to_set()
                    != dismissed.accounts@.to_set(),
        decreases now@.len() - i,
    {
        let one = &now[i];
        proof {
            assert(spec_marks(now@)[i as int] == one@);
            lemma_among_is_subset(dismissed.accounts@, one.accounts@);
            lemma_among_is_subset(one.accounts@, dismissed.accounts@);
        }
        if same_kind(dismissed.kind, one.kind) && dismissed.subject == one.subject && among(
            &dismissed.accounts,
            &one.accounts,
        ) && among(&one.accounts, &dismissed.accounts) {
            proof {
                assert(dismissed.accounts@.to_set() =~= one.accounts@.to_set());
            }
            return false;
        }
        i += 1;
    }
    true
}

/// PD-19. That the numbers of one list are all in another, as sets have it.
proof fn lemma_among_is_subset(these: Seq<u64>, those: Seq<u64>)
    ensures
        spec_among(these, those) <==> these.to_set().subset_of(those.to_set()),
{
    if these.to_set().subset_of(those.to_set()) {
        assert forall|i: int| 0 <= i < these.len() implies those.contains(#[trigger] these[i]) by {
            assert(these.to_set().contains(these[i]));
        }
    }
}

/// Counts what the window bar says: the findings as serious as can be that
/// are not dismissed. `dismissed` says of each line of `listed` whether it is
/// ([`is_dismissed`]).
///
/// - PD-13: a line that `dismissed` says nothing about counts as open, and
///   what it says past the list counts for nothing.
/// - PD-14: the function has no precondition and never panics.
pub fn open_high(listed: &[Listed], dismissed: &[bool]) -> (open: usize)
    ensures
        open == spec_places(
            |i: int| spec_open_at(listed@, dismissed@, i),
            listed@.len() as int,
        ).len(),
        // PD-13. As the size of a set.
        open == spec_number(
            listed@.len() as int,
            |i: int|
                listed@[i].severity == Severity::High && (i >= dismissed@.len() || !dismissed@[i]),
        ),
        // PD-13. The bar says nothing exactly when every High one is
        // dismissed.
        open == 0 <==> forall|i: int|
            0 <= i < listed@.len() && (#[trigger] listed@[i]).severity is High ==> i
                < dismissed@.len() && dismissed@[i],
{
    let ghost counts = |i: int| spec_open_at(listed@, dismissed@, i);
    let mut open: usize = 0;
    let mut i: usize = 0;
    while i < listed.len()
        invariant
            i <= listed@.len(),
            counts == |i: int| spec_open_at(listed@, dismissed@, i),
            open == spec_places(counts, i as int).len(),
            open <= i,
        decreases listed@.len() - i,
    {
        let is_dismissed = i < dismissed.len() && dismissed[i];
        if matches!(listed[i].severity, Severity::High) && !is_dismissed {
            open += 1;
        }
        i += 1;
    }
    proof {
        let all = listed@.len() as int;
        lemma_places(counts, all);
        lemma_exactly_the_places(
            Seq::empty(),
            all,
            counts,
            |i: int|
                listed@[i].severity == Severity::High && (i >= dismissed@.len() || !dismissed@[i]),
        );
        let places = spec_places(counts, all);
        if open == 0 {
            assert forall|i: int|
                0 <= i < listed@.len() && (#[trigger] listed@[i]).severity is High implies i
                < dismissed@.len() && dismissed@[i] by {
                if counts(i) {
                    assert(places.contains(i));
                }
            }
        } else {
        }
    }
    open
}

// ---------------------------------------------------------------------------
// The properties.
// ---------------------------------------------------------------------------
/// PD-20. The last line, and no other, says that there is no passphrase,
/// where that is known.
proof fn lemma_last_line(facts: Facts)
    ensures
        ({
            let list = spec_audit(facts);
            &&& facts.passphrase == Some(false) ==> list.len() > 0 && list.last() == ListedModel {
                finding: FindingModel::NoPassphrase,
                severity: Severity::Info,
            }
            &&& forall|i: int|
                0 <= i < list.len() ==> ((#[trigger] list[i]).finding is NoPassphrase
                    <==> facts.passphrase == Some(false) && i == list.len() - 1)
        }),
{
    let list = spec_audit(facts);
    lemma_audit_in_order(facts);
    reveal_with_fuel(spec_collect, 2);
    assert forall|i: int| 0 <= i < list.len() implies ((#[trigger] list[i]).finding is NoPassphrase
        <==> facts.passphrase == Some(false) && i == list.len() - 1) by {
        if list[i].finding is NoPassphrase {
            lemma_audit_holds_what_is_found(facts, list[i]);
            // Two such lines would be equal, and none stands before itself.
            if i < list.len() - 1 {
                assert(spec_before(list[i], list[list.len() - 1]));
            }
        }
    }
}

/// PD-1 to PD-6. The list holds exactly the lines that hold of the facts, as
/// D590's table has them.
pub proof fn lemma_pa7_everything_and_nothing_else(facts: Facts, line: ListedModel)
    ensures
        spec_audit(facts).contains(line) <==> spec_is_found(facts, line),
{
    lemma_audit_holds_what_is_found(facts, line);
}

/// PD-7. The list is in order: each line stands before every later one, and
/// no line before itself, so none stands twice.
pub proof fn lemma_pa7_in_order(facts: Facts)
    ensures
        forall|j: int, k: int|
            0 <= j < k < spec_audit(facts).len() ==> spec_before(
                #[trigger] spec_audit(facts)[j],
                #[trigger] spec_audit(facts)[k],
            ),
        forall|line: ListedModel| !#[trigger] spec_before(line, line),
{
    lemma_audit_in_order(facts);
}

/// An account of a homeserver of its own, over Tor, of which nothing is
/// exposed.
pub closed spec fn spec_quiet(server: u64) -> AccountFacts {
    AccountFacts {
        server,
        address: None,
        name: None,
        timezone: false,
        bound: 0,
        plain_chats: 0,
        places: 0,
        others: 0,
        pool: false,
        sighting: None,
    }
}

/// A walk that finds nothing collects nothing.
proof fn lemma_nothing_collected(
    at: spec_fn(int) -> Option<FindingModel>,
    severity: Severity,
    upto: int,
)
    requires
        forall|p: int| 0 <= p < upto ==> (#[trigger] at(p)) is None,
    ensures
        spec_collect(at, severity, upto) == Seq::<ListedModel>::empty(),
    decreases upto,
{
    if upto > 0 {
        lemma_nothing_collected(at, severity, upto - 1);
    }
}

/// The line of a finding, or none.
spec fn spec_line(finding: Option<FindingModel>, severity: Severity) -> Seq<ListedModel> {
    match finding {
        Some(finding) => seq![ListedModel { finding, severity }],
        None => Seq::empty(),
    }
}

/// What a walk over two places collects.
proof fn lemma_two_collected(at: spec_fn(int) -> Option<FindingModel>, severity: Severity)
    ensures
        spec_collect(at, severity, 2) == spec_line(at(0), severity) + spec_line(at(1), severity),
{
    reveal_with_fuel(spec_collect, 3);
    assert(spec_collect(at, severity, 1) =~= spec_line(at(0), severity));
    assert(spec_collect(at, severity, 2) =~= spec_line(at(0), severity) + spec_line(
        at(1),
        severity,
    ));
}

/// What a walk over four places collects.
proof fn lemma_four_collected(at: spec_fn(int) -> Option<FindingModel>, severity: Severity)
    ensures
        spec_collect(at, severity, 4) == spec_line(at(0), severity) + spec_line(at(1), severity)
            + spec_line(at(2), severity) + spec_line(at(3), severity),
{
    reveal_with_fuel(spec_collect, 3);
    lemma_two_collected(at, severity);
    let two = spec_line(at(0), severity) + spec_line(at(1), severity);
    assert(spec_collect(at, severity, 3) =~= two + spec_line(at(2), severity));
    assert(spec_collect(at, severity, 4) =~= two + spec_line(at(2), severity) + spec_line(
        at(3),
        severity,
    ));
}

/// Whether the accounts have nothing in common, with each other or with
/// another profile, there are no rooms, devices or settings, and kyubi is not
/// known to have no passphrase.
spec fn spec_apart(facts: Facts) -> bool {
    &&& forall|a: int|
        0 <= a < facts.accounts@.len() ==> {
            let account = #[trigger] facts.accounts@[a];
            account.address is None && account.name is None && !account.pool
        }
    &&& forall|a: int, b: int|
        0 <= a < b < facts.accounts@.len() ==> (#[trigger] facts.accounts@[a]).server != (
        #[trigger] facts.accounts@[b]).server
    &&& facts.elsewhere.servers@.len() == 0
    &&& facts.rooms@.len() == 0
    &&& facts.devices@.len() == 0
    &&& facts.settings@.len() == 0
    &&& facts.passphrase != Some(false)
}

/// Accounts that are apart have nothing in common that is a finding.
proof fn lemma_nothing_in_common(facts: Facts, what: Shared, across: bool, severity: Severity)
    requires
        spec_apart(facts),
    ensures
        spec_collect(
            |a: int| spec_common_at(facts, what, across, a),
            severity,
            facts.accounts@.len() as int,
        ) == Seq::<ListedModel>::empty(),
{
    let all = facts.accounts@.len() as int;
    let at = |a: int| spec_common_at(facts, what, across, a);
    assert forall|a: int| 0 <= a < all implies (#[trigger] at(a)) is None by {
        if what is Server {
            let value = facts.accounts@[a].server;
            let has = |b: int| spec_value(facts, what, b) == Some(value);
            lemma_places(has, all);
            let holders = spec_places(has, all);
            if holders.len() >= 2 {
                assert(holders[0] < holders[1]);
                assert(has(holders[0]) && has(holders[1]));
            }
        }
    }
    lemma_nothing_collected(at, severity, all);
}

/// Of accounts that are apart the list holds what their profiles give away,
/// and their chats without encryption.
proof fn lemma_only_the_profiles(facts: Facts)
    requires
        spec_apart(facts),
    ensures
        spec_audit(facts) == spec_profile(facts) + spec_collect(
            |a: int| spec_plain_chats_at(facts, a),
            Severity::Medium,
            facts.accounts@.len() as int,
        ),
{
    let all = facts.accounts@.len() as int;
    lemma_nothing_in_common(facts, Shared::Address, true, Severity::High);
    lemma_nothing_in_common(facts, Shared::Name, true, Severity::High);
    lemma_nothing_in_common(facts, Shared::Server, true, Severity::Medium);
    lemma_nothing_in_common(facts, Shared::Address, false, Severity::Info);
    lemma_nothing_in_common(facts, Shared::Name, false, Severity::Info);
    lemma_nothing_in_common(facts, Shared::Server, false, Severity::Info);
    lemma_nothing_collected(|a: int| spec_rooms_elsewhere_at(facts, a), Severity::Medium, all);
    lemma_nothing_collected(|once: int| spec_shared_rooms(facts), Severity::Info, 1);
    let on = |a: int| facts.accounts@[a].pool;
    lemma_places(on, all);
    assert(spec_places(on, all).len() == 0) by {
        if spec_places(on, all).len() > 0 {
            assert(on(spec_places(on, all)[0]));
        }
    }
    lemma_nothing_collected(|once: int| spec_key_pool(facts), Severity::Info, 1);
    assert(spec_between(facts) =~= Seq::empty());
    assert(spec_devices(facts) =~= Seq::empty());
    assert(spec_audit(facts) =~= spec_profile(facts) + spec_collect(
        |a: int| spec_plain_chats_at(facts, a),
        Severity::Medium,
        all,
    ));
}

/// PD-1, PD-6 and PD-7 in values. Three accounts. The first two are on one
/// homeserver and have one display name, which two accounts of other profiles
/// have too. The first and the third have one address, and the second is on
/// Tor. The third is on a homeserver that an account of another profile is
/// on. The numbers of an address, a name and a homeserver may be equal
/// without meaning anything.
pub proof fn lemma_pa1_in_common_in_values(facts: Facts)
    requires
        facts.accounts@ == seq![
            AccountFacts { address: Some(7), name: Some(3), ..spec_quiet(1) },
            AccountFacts { name: Some(3), ..spec_quiet(1) },
            AccountFacts { address: Some(7), name: Some(1), ..spec_quiet(2) },
        ],
        facts.elsewhere.servers@ == seq![2u64, 3, 7],
        facts.elsewhere.addresses@ == seq![1u64, 2, 3],
        facts.elsewhere.names@ == seq![9u64, 3, 3],
        facts.rooms@.len() == 0,
        facts.devices@.len() == 0,
        facts.settings@.len() == 0,
        facts.passphrase != Some(false),
    ensures
        spec_audit(facts) == seq![
            ListedModel {
                finding: FindingModel::Common {
                    what: Shared::Name,
                    accounts: seq![0int, 1],
                    elsewhere: 2,
                },
                severity: Severity::High,
            },
            ListedModel {
                finding: FindingModel::Common {
                    what: Shared::Server,
                    accounts: seq![2int],
                    elsewhere: 1,
                },
                severity: Severity::Medium,
            },
            ListedModel {
                finding: FindingModel::Common {
                    what: Shared::Address,
                    accounts: seq![0int, 2],
                    elsewhere: 0,
                },
                severity: Severity::Info,
            },
            ListedModel {
                finding: FindingModel::Common {
                    what: Shared::Server,
                    accounts: seq![0int, 1],
                    elsewhere: 0,
                },
                severity: Severity::Info,
            },
        ],
{
    reveal_with_fuel(spec_collect, 9);
    reveal_with_fuel(spec_places, 9);
    assert(spec_holders(facts, Shared::Name, 1, 3) =~= seq![2int]);
    assert(spec_holders(facts, Shared::Address, 7, 3) =~= seq![0int, 2]);
    assert(spec_holders(facts, Shared::Server, 1, 3) =~= seq![0int, 1]);
    assert(spec_holders(facts, Shared::Server, 2, 3) =~= seq![2int]);
    assert(spec_devices(facts) =~= Seq::empty());
}

/// PD-2, PD-6 and PD-7 in values, of four accounts and six rooms: one with
/// the first two; one that names the second twice; one that names the first
/// and a place no account has; one with the third and an account of another
/// profile; one with the first two and an account of another profile; and one
/// with an account of another profile alone. Two rooms are shared, by the
/// first two accounts. The fourth is in none.
pub proof fn lemma_pa2_rooms_in_values(facts: Facts)
    requires
        facts.accounts@ == seq![spec_quiet(1), spec_quiet(2), spec_quiet(3), spec_quiet(4)],
        facts.elsewhere.servers@.len() == 0,
        facts.elsewhere.addresses@.len() == 0,
        facts.elsewhere.names@.len() == 0,
        facts.rooms@.len() == 6,
        facts.rooms@[0].accounts@ == seq![1usize, 0],
        !facts.rooms@[0].elsewhere,
        facts.rooms@[1].accounts@ == seq![1usize, 1],
        !facts.rooms@[1].elsewhere,
        facts.rooms@[2].accounts@ == seq![0usize, 4],
        !facts.rooms@[2].elsewhere,
        facts.rooms@[3].accounts@ == seq![2usize],
        facts.rooms@[3].elsewhere,
        facts.rooms@[4].accounts@ == seq![0usize, 1],
        facts.rooms@[4].elsewhere,
        facts.rooms@[5].accounts@.len() == 0,
        facts.rooms@[5].elsewhere,
        facts.devices@.len() == 0,
        facts.settings@.len() == 0,
        facts.passphrase != Some(false),
    ensures
        spec_audit(facts) == seq![
            ListedModel {
                finding: FindingModel::RoomsElsewhere { account: 0, rooms: 1 },
                severity: Severity::Medium,
            },
            ListedModel {
                finding: FindingModel::RoomsElsewhere { account: 1, rooms: 1 },
                severity: Severity::Medium,
            },
            ListedModel {
                finding: FindingModel::RoomsElsewhere { account: 2, rooms: 1 },
                severity: Severity::Medium,
            },
            ListedModel {
                finding: FindingModel::SharedRooms { accounts: seq![0int, 1], rooms: 2 },
                severity: Severity::Info,
            },
        ],
{
    reveal_with_fuel(spec_collect, 9);
    reveal_with_fuel(spec_places, 9);
    assert forall|r: int, a: int| 0 <= r < 6 implies #[trigger] spec_in_room(facts, r, a) == ((r
        == 0 && (a == 0 || a == 1)) || (r == 1 && a == 1) || (r == 2 && a == 0) || (r == 3 && a
        == 2) || (r == 4 && (a == 0 || a == 1))) by {
        let list = facts.rooms@[r].accounts@;
        if 0 < list.len() {
            assert(spec_ints(list)[0] == list[0]);
        }
        if 1 < list.len() {
            assert(spec_ints(list)[1] == list[1]);
        }
    }
    assert(spec_in_room(facts, 0, 0) && spec_in_room(facts, 0, 1));
    assert(spec_in_room(facts, 4, 0) && spec_in_room(facts, 4, 1));
    assert(!spec_shared_room(facts, 1) && !spec_shared_room(facts, 2));
    assert(!spec_sharer(facts, 2) && !spec_sharer(facts, 3));
    assert(spec_places(|a: int| spec_sharer(facts, a), 4) =~= seq![0int, 1]);
    assert(spec_key_pool(facts) is None);
    assert(spec_profile(facts) =~= Seq::empty());
}

/// PD-2, PD-6 and PD-7 in values, of three accounts, by how many have the key
/// pool on: with it on for the first and the third it is one finding, which
/// names both and not the second; on for one of them alone it is none.
pub proof fn lemma_pa2_key_pool_in_values(facts: Facts, third: bool)
    requires
        facts.accounts@ == seq![
            AccountFacts { pool: true, ..spec_quiet(1) },
            spec_quiet(2),
            AccountFacts { pool: third, ..spec_quiet(3) },
        ],
        facts.elsewhere.servers@.len() == 0,
        facts.elsewhere.addresses@.len() == 0,
        facts.elsewhere.names@.len() == 0,
        facts.rooms@.len() == 0,
        facts.devices@.len() == 0,
        facts.settings@.len() == 0,
        facts.passphrase != Some(false),
    ensures
        spec_audit(facts) == if third {
            seq![
                ListedModel {
                    finding: FindingModel::KeyPool { accounts: seq![0int, 2] },
                    severity: Severity::Info,
                },
            ]
        } else {
            Seq::empty()
        },
{
    reveal_with_fuel(spec_collect, 9);
    reveal_with_fuel(spec_places, 9);
    assert(spec_places(|a: int| facts.accounts@[a].pool, 3) =~= if third {
        seq![0int, 2]
    } else {
        seq![0int]
    });
}

/// PD-3, PD-6 and PD-7 in values, asked for 100 days after the epoch. This
/// device, unsigned and long not seen, says nothing without a name. Of others:
/// one last seen exactly 90 days ago; one a millisecond later, signed or not
/// known; one that is not known to be seen or signed; one with a name that
/// says little, and unsigned; one seen after the answer; this device with a
/// name that reveals who the user is; and one last seen when the third was,
/// by an answer that came a millisecond before the others.
pub proof fn lemma_pa3_devices_in_values(facts: Facts)
    requires
        facts.accounts@ == seq![spec_quiet(1)],
        facts.elsewhere.servers@.len() == 0,
        facts.elsewhere.addresses@.len() == 0,
        facts.elsewhere.names@.len() == 0,
        facts.rooms@.len() == 0,
        facts.settings@.len() == 0,
        facts.passphrase != Some(false),
        facts.devices@ == {
            let other = DeviceFacts {
                account: 0,
                this: false,
                name: DeviceName::Unnamed,
                seen: None,
                asked: 8_640_000_000,
                signed: None,
            };
            seq![
                DeviceFacts { this: true, seen: Some(0), signed: Some(false), ..other },
                DeviceFacts { name: DeviceName::Other, seen: Some(864_000_001), ..other },
                DeviceFacts { seen: Some(864_000_000), signed: Some(true), ..other },
                other,
                DeviceFacts { name: DeviceName::Other, signed: Some(false), ..other },
                DeviceFacts { name: DeviceName::Software, seen: Some(u64::MAX), ..other },
                DeviceFacts { this: true, name: DeviceName::Reveals, seen: Some(0), ..other },
                DeviceFacts { seen: Some(864_000_000), asked: 8_639_999_999, ..other },
            ]
        },
    ensures
        ({
            let line = |device: int, name: bool, stale: bool, unsigned: bool, severity: Severity|
                ListedModel {
                    finding: FindingModel::Device { device, account: 0, name, stale, unsigned },
                    severity,
                };
            spec_audit(facts) == seq![
                line(6, true, false, false, Severity::High),
                line(2, false, true, false, Severity::Medium),
                line(4, true, false, true, Severity::Medium),
                line(5, true, false, false, Severity::Medium),
                line(1, true, false, false, Severity::Info),
            ]
        }),
{
    reveal_with_fuel(spec_collect, 9);
    reveal_with_fuel(spec_places, 9);
}

/// PD-4, PD-5, PD-6 and PD-7 in values, of two accounts. The first has two
/// bound addresses, three chats without encryption and four pictures with
/// other data; the second gives a time zone and has one picture that says a
/// place and five with other data.
pub proof fn lemma_pa4_profiles_in_values(facts: Facts)
    requires
        facts.accounts@ == seq![
            AccountFacts { bound: 2, plain_chats: 3, others: 4, ..spec_quiet(1) },
            AccountFacts { timezone: true, places: 1, others: 5, ..spec_quiet(2) },
        ],
        facts.elsewhere.servers@.len() == 0,
        facts.elsewhere.addresses@.len() == 0,
        facts.elsewhere.names@.len() == 0,
        facts.rooms@.len() == 0,
        facts.devices@.len() == 0,
        facts.settings@.len() == 0,
        facts.passphrase != Some(false),
    ensures
        spec_audit(facts) == seq![
            ListedModel {
                finding: FindingModel::TimeZone { account: 1 },
                severity: Severity::High,
            },
            ListedModel {
                finding: FindingModel::Pictures { account: 1, places: 1, others: 5 },
                severity: Severity::High,
            },
            ListedModel {
                finding: FindingModel::Pictures { account: 0, places: 0, others: 4 },
                severity: Severity::Medium,
            },
            ListedModel {
                finding: FindingModel::Bound { account: 0, count: 2 },
                severity: Severity::Info,
            },
            ListedModel {
                finding: FindingModel::PlainChats { account: 0, count: 3 },
                severity: Severity::Medium,
            },
        ],
{
    hide(spec_collect);
    lemma_only_the_profiles(facts);
    let zones = |a: int| spec_time_zone_at(facts, a);
    let placed = |a: int| spec_pictures_at(facts, true, a);
    let homes = |a: int| spec_home_network_at(facts, a);
    let pictures = |a: int| spec_pictures_at(facts, false, a);
    let bound = |a: int| spec_bound_at(facts, a);
    let chats = |a: int| spec_plain_chats_at(facts, a);
    lemma_two_collected(zones, Severity::High);
    lemma_two_collected(placed, Severity::High);
    lemma_two_collected(homes, Severity::High);
    lemma_two_collected(pictures, Severity::Medium);
    lemma_two_collected(bound, Severity::Info);
    lemma_two_collected(chats, Severity::Medium);
}

/// PD-17, PD-6 and PD-7 in values, of four accounts. The homeserver saw the
/// first from no VPN where one is expected, the second from a network the user
/// marked, and nothing is known of the third. The fourth was seen from a marked
/// network too, gives a time zone, and has pictures with a place, bound
/// addresses and chats without encryption, which stand before and behind.
pub proof fn lemma_pd17_home_networks_in_values(facts: Facts)
    requires
        facts.accounts@ == seq![
            AccountFacts { sighting: Some(Sighting::Unexpected), ..spec_quiet(1) },
            AccountFacts { sighting: Some(Sighting::Home), ..spec_quiet(2) },
            spec_quiet(3),
            AccountFacts {
                sighting: Some(Sighting::Home),
                timezone: true,
                places: 1,
                bound: 2,
                plain_chats: 3,
                ..spec_quiet(4)
            },
        ],
        facts.elsewhere.servers@.len() == 0,
        facts.elsewhere.addresses@.len() == 0,
        facts.elsewhere.names@.len() == 0,
        facts.rooms@.len() == 0,
        facts.devices@.len() == 0,
        facts.settings@.len() == 0,
        facts.passphrase != Some(false),
    ensures
        spec_audit(facts) == seq![
            ListedModel {
                finding: FindingModel::TimeZone { account: 3 },
                severity: Severity::High,
            },
            ListedModel {
                finding: FindingModel::Pictures { account: 3, places: 1, others: 0 },
                severity: Severity::High,
            },
            ListedModel {
                finding: FindingModel::HomeNetwork { account: 0, marked: false },
                severity: Severity::High,
            },
            ListedModel {
                finding: FindingModel::HomeNetwork { account: 1, marked: true },
                severity: Severity::High,
            },
            ListedModel {
                finding: FindingModel::HomeNetwork { account: 3, marked: true },
                severity: Severity::High,
            },
            ListedModel {
                finding: FindingModel::Bound { account: 3, count: 2 },
                severity: Severity::Info,
            },
            ListedModel {
                finding: FindingModel::PlainChats { account: 3, count: 3 },
                severity: Severity::Medium,
            },
        ],
{
    hide(spec_collect);
    lemma_only_the_profiles(facts);
    let zones = |a: int| spec_time_zone_at(facts, a);
    let placed = |a: int| spec_pictures_at(facts, true, a);
    let homes = |a: int| spec_home_network_at(facts, a);
    let pictures = |a: int| spec_pictures_at(facts, false, a);
    let bound = |a: int| spec_bound_at(facts, a);
    let chats = |a: int| spec_plain_chats_at(facts, a);
    lemma_four_collected(zones, Severity::High);
    lemma_four_collected(placed, Severity::High);
    lemma_four_collected(homes, Severity::High);
    lemma_four_collected(pictures, Severity::Medium);
    lemma_four_collected(bound, Severity::Info);
    lemma_four_collected(chats, Severity::Medium);
}

/// PD-5, PD-6 and PD-7 in values, of two accounts and five settings: one
/// loosened for both; one that nobody loosened, with an entry too many that
/// did; one loosened for the second account and in rooms of both; one
/// loosened in rooms of the first alone; and one the shell passed nothing
/// about for the second account.
pub proof fn lemma_pa5_settings_in_values(facts: Facts)
    requires
        facts.accounts@ == seq![spec_quiet(1), spec_quiet(2)],
        facts.elsewhere.servers@.len() == 0,
        facts.elsewhere.addresses@.len() == 0,
        facts.elsewhere.names@.len() == 0,
        facts.rooms@.len() == 0,
        facts.devices@.len() == 0,
        facts.settings@.len() == 5,
        facts.settings@[0].accounts@ == seq![
            SettingAt { looser: true, rooms: 0 },
            SettingAt { looser: true, rooms: 0 },
        ],
        facts.settings@[1].accounts@ == seq![
            SettingAt { looser: false, rooms: 0 },
            SettingAt { looser: false, rooms: 0 },
            SettingAt { looser: true, rooms: 9 },
        ],
        facts.settings@[2].accounts@ == seq![
            SettingAt { looser: false, rooms: 2 },
            SettingAt { looser: true, rooms: u32::MAX },
        ],
        facts.settings@[3].accounts@ == seq![
            SettingAt { looser: false, rooms: 2 },
            SettingAt { looser: false, rooms: 0 },
        ],
        facts.settings@[4].accounts@ == seq![SettingAt { looser: false, rooms: 0 }],
        facts.passphrase != Some(false),
    ensures
        ({
            let line = |setting: int, accounts: Seq<int>, room_accounts: Seq<int>, in_rooms: int|
                ListedModel {
                    finding: FindingModel::Relaxed { setting, accounts, room_accounts, in_rooms },
                    severity: Severity::Medium,
                };
            spec_audit(facts) == seq![
                line(0, seq![0int, 1], Seq::empty(), 0),
                line(2, seq![1int], seq![0int, 1], 0xffff_ffff),
                line(3, Seq::empty(), seq![0int], 2),
                line(4, seq![1int], Seq::empty(), 0),
            ]
        }),
{
    reveal_with_fuel(spec_collect, 9);
    reveal_with_fuel(spec_places, 9);
    reveal_with_fuel(spec_looser_rooms_of, 4);
    assert(spec_devices(facts) =~= Seq::empty());
    assert(spec_relaxed_at(facts, 0) == Some(
        FindingModel::Relaxed {
            setting: 0,
            accounts: seq![0int, 1],
            room_accounts: Seq::<int>::empty(),
            in_rooms: 0,
        },
    )) by {
        let setting = facts.settings@[0];
        assert(spec_places(|a: int| spec_looser_at(setting, a), 2) =~= seq![0int, 1]);
    }
    assert(spec_relaxed_at(facts, 2) == Some(
        FindingModel::Relaxed {
            setting: 2,
            accounts: seq![1int],
            room_accounts: seq![0int, 1],
            in_rooms: 0xffff_ffff,
        },
    ));
    assert(spec_relaxed_at(facts, 3) == Some(
        FindingModel::Relaxed {
            setting: 3,
            accounts: Seq::<int>::empty(),
            room_accounts: seq![0int],
            in_rooms: 2,
        },
    ));
    assert(spec_relaxed_at(facts, 4) == Some(
        FindingModel::Relaxed {
            setting: 4,
            accounts: seq![1int],
            room_accounts: Seq::<int>::empty(),
            in_rooms: 0,
        },
    ));
}

/// PD-20, PD-6 and PD-7 in values, of two accounts and one setting. The first
/// account has two bound addresses, and the second a chat without encryption
/// and a looser value. That there is no passphrase is the last line, behind
/// them all; that there is one, and that it is not known, is none.
pub proof fn lemma_pd20_no_passphrase_in_values(facts: Facts)
    requires
        facts.accounts@ == seq![
            AccountFacts { bound: 2, ..spec_quiet(1) },
            AccountFacts { plain_chats: 1, ..spec_quiet(2) },
        ],
        facts.elsewhere.servers@.len() == 0,
        facts.elsewhere.addresses@.len() == 0,
        facts.elsewhere.names@.len() == 0,
        facts.rooms@.len() == 0,
        facts.devices@.len() == 0,
        facts.settings@.len() == 1,
        facts.settings@[0].accounts@ == seq![
            SettingAt { looser: false, rooms: 0 },
            SettingAt { looser: true, rooms: 0 },
        ],
    ensures
        ({
            let bound = ListedModel {
                finding: FindingModel::Bound { account: 0, count: 2 },
                severity: Severity::Info,
            };
            let chats = ListedModel {
                finding: FindingModel::PlainChats { account: 1, count: 1 },
                severity: Severity::Medium,
            };
            let relaxed = ListedModel {
                finding: FindingModel::Relaxed {
                    setting: 0,
                    accounts: seq![1int],
                    room_accounts: Seq::empty(),
                    in_rooms: 0,
                },
                severity: Severity::Medium,
            };
            let open = ListedModel {
                finding: FindingModel::NoPassphrase,
                severity: Severity::Info,
            };
            &&& facts.passphrase == Some(false) ==> spec_audit(facts) == seq![
                bound,
                chats,
                relaxed,
                open,
            ]
            &&& facts.passphrase == Some(true) ==> spec_audit(facts) == seq![bound, chats, relaxed]
            &&& facts.passphrase is None ==> spec_audit(facts) == seq![bound, chats, relaxed]
        }),
{
    reveal_with_fuel(spec_collect, 9);
    reveal_with_fuel(spec_places, 9);
    reveal_with_fuel(spec_looser_rooms_of, 4);
    assert(spec_devices(facts) =~= Seq::empty());
}

/// Who is in which rooms does not depend on the passphrase.
proof fn lemma_rooms_without_passphrase(one: Facts, other: Facts)
    requires
        other == (Facts { passphrase: other.passphrase, ..one }),
    ensures
        spec_shared_rooms(one) == spec_shared_rooms(other),
        forall|a: int| #[trigger]
            spec_rooms_elsewhere_at(one, a) == spec_rooms_elsewhere_at(other, a),
{
    assert forall|r: int, a: int|
        #![trigger spec_in_room(one, r, a)]
        #![trigger spec_in_room(other, r, a)]
        spec_in_room(one, r, a) == spec_in_room(other, r, a) by {}
    assert forall|r: int|
        #![trigger spec_shared_room(one, r)]
        #![trigger spec_shared_room(other, r)]
        spec_shared_room(one, r) == spec_shared_room(other, r) by {}
    assert((|r: int| spec_shared_room(one, r)) =~= (|r: int| spec_shared_room(other, r)));
    assert((|a: int| spec_sharer(one, a)) =~= (|a: int| spec_sharer(other, a)));
    assert forall|a: int| #[trigger]
        spec_rooms_elsewhere_at(one, a) == spec_rooms_elsewhere_at(other, a) by {
        assert((|r: int| one.rooms@[r].elsewhere && spec_in_room(one, r, a)) =~= (|r: int|
            other.rooms@[r].elsewhere && spec_in_room(other, r, a)));
    }
}

/// What accounts have in common does not depend on the passphrase.
proof fn lemma_common_without_passphrase(one: Facts, other: Facts, what: Shared, across: bool)
    requires
        other == (Facts { passphrase: other.passphrase, ..one }),
    ensures
        (|a: int| spec_common_at(one, what, across, a)) == (|a: int|
            spec_common_at(other, what, across, a)),
{
    assert forall|a: int| #[trigger]
        spec_common_at(one, what, across, a) == spec_common_at(other, what, across, a) by {
        if let Some(value) = spec_value(one, what, a) {
            assert((|b: int| spec_value(one, what, b) == Some(value)) =~= (|b: int|
                spec_value(other, what, b) == Some(value)));
        }
    }
}

/// Nothing of the list but its last run depends on the passphrase.
proof fn lemma_the_rest_without_passphrase(one: Facts, other: Facts)
    requires
        other == (Facts { passphrase: other.passphrase, ..one }),
    ensures
        spec_between(one) == spec_between(other),
        spec_devices(one) == spec_devices(other),
        spec_profile(one) == spec_profile(other),
        (|a: int| spec_plain_chats_at(one, a)) == (|a: int| spec_plain_chats_at(other, a)),
        (|s: int| spec_relaxed_at(one, s)) == (|s: int| spec_relaxed_at(other, s)),
{
    lemma_rooms_without_passphrase(one, other);
    lemma_common_without_passphrase(one, other, Shared::Address, true);
    lemma_common_without_passphrase(one, other, Shared::Name, true);
    lemma_common_without_passphrase(one, other, Shared::Server, true);
    lemma_common_without_passphrase(one, other, Shared::Address, false);
    lemma_common_without_passphrase(one, other, Shared::Name, false);
    lemma_common_without_passphrase(one, other, Shared::Server, false);
    assert((|a: int| spec_rooms_elsewhere_at(one, a)) =~= (|a: int|
        spec_rooms_elsewhere_at(other, a)));
    assert((|d: int| spec_device_at(one, Severity::High, d)) =~= (|d: int|
        spec_device_at(other, Severity::High, d)));
    assert((|d: int| spec_device_at(one, Severity::Medium, d)) =~= (|d: int|
        spec_device_at(other, Severity::Medium, d)));
    assert((|d: int| spec_device_at(one, Severity::Info, d)) =~= (|d: int|
        spec_device_at(other, Severity::Info, d)));
    assert((|a: int| spec_time_zone_at(one, a)) =~= (|a: int| spec_time_zone_at(other, a)));
    assert((|a: int| spec_pictures_at(one, true, a)) =~= (|a: int|
        spec_pictures_at(other, true, a)));
    assert((|a: int| spec_pictures_at(one, false, a)) =~= (|a: int|
        spec_pictures_at(other, false, a)));
    assert((|a: int| spec_home_network_at(one, a)) =~= (|a: int| spec_home_network_at(other, a)));
    assert((|a: int| spec_bound_at(one, a)) =~= (|a: int| spec_bound_at(other, a)));
}

/// PD-20. Nothing else of the list depends on the passphrase, whatever the
/// facts are: without one the list is the same, line by line, with one more at
/// its end; and that there is one, and that it is not known, are the same. Of
/// a profile without accounts it is the only line.
pub proof fn lemma_pd20_one_line_more_and_no_other(facts: Facts)
    ensures
        ({
            let without = spec_audit(Facts { passphrase: Some(false), ..facts });
            let with = spec_audit(Facts { passphrase: Some(true), ..facts });
            let unknown = spec_audit(Facts { passphrase: None, ..facts });
            let line = ListedModel {
                finding: FindingModel::NoPassphrase,
                severity: Severity::Info,
            };
            &&& without == with.push(line)
            &&& unknown == with
            &&& facts.accounts@.len() == 0 && facts.devices@.len() == 0 && facts.settings@.len()
                == 0 ==> without == seq![line]
        }),
{
    let without = Facts { passphrase: Some(false), ..facts };
    let with = Facts { passphrase: Some(true), ..facts };
    let unknown = Facts { passphrase: None, ..facts };
    lemma_the_rest_without_passphrase(with, without);
    lemma_the_rest_without_passphrase(with, unknown);
    reveal_with_fuel(spec_collect, 2);
    let line = ListedModel { finding: FindingModel::NoPassphrase, severity: Severity::Info };
    assert(spec_audit(without) =~= spec_audit(with).push(line));
    if facts.accounts@.len() == 0 && facts.devices@.len() == 0 && facts.settings@.len() == 0 {
        assert(spec_shared_rooms(with) is None) by {
            let shared = |r: int| spec_shared_room(with, r);
            let all = with.rooms@.len() as int;
            lemma_places(shared, all);
            if spec_places(shared, all).len() > 0 {
                assert(shared(spec_places(shared, all)[0]));
            }
        }
    }
}

/// PD-6. The account of another profile alone makes a finding between
/// accounts more than worth knowing: without one, none is, whatever the
/// accounts of this profile share.
pub proof fn lemma_pa6_only_another_profile_makes_it_serious(facts: Facts, line: ListedModel)
    requires
        facts.elsewhere.servers@.len() == 0,
        facts.elsewhere.addresses@.len() == 0,
        facts.elsewhere.names@.len() == 0,
        forall|r: int| 0 <= r < facts.rooms@.len() ==> !(#[trigger] facts.rooms@[r]).elsewhere,
        spec_audit(facts).contains(line),
        spec_section(line.finding) is Between,
    ensures
        line.severity is Info,
{
    lemma_audit_holds_what_is_found(facts, line);
    if let FindingModel::Common { what, accounts, .. } = line.finding {
        lemma_counted_elsewhere(facts, what, spec_value(facts, what, accounts[0])->0);
    }
    if let FindingModel::RoomsElsewhere { account, .. } = line.finding {
        let there = |r: int| spec_in_room(facts, r, account) && facts.rooms@[r].elsewhere;
        lemma_places(there, facts.rooms@.len() as int);
        let rooms = spec_places(there, facts.rooms@.len() as int);
        assert(there(rooms[0]));
    }
}

/// PD-8 in values: a public receipt over its default of none and the other
/// way about; the media autoload's three values over the middle one, its
/// default; a limit; and an allow-list against one that shares a member with
/// it. No value is looser than itself.
pub proof fn lemma_pa8_looser_in_values(order: SafeOrder, value: ValueModel)
    ensures
        at_least_as_safe(order, value, value),
        !at_least_as_safe(SafeOrder::Bool(false), ValueModel::Bool(true), ValueModel::Bool(false)),
        at_least_as_safe(SafeOrder::Bool(false), ValueModel::Bool(false), ValueModel::Bool(true)),
        !at_least_as_safe(SafeOrder::Bool(true), ValueModel::Bool(false), ValueModel::Bool(true)),
        at_least_as_safe(SafeOrder::Enum, ValueModel::Enum(0), ValueModel::Enum(1)),
        !at_least_as_safe(SafeOrder::Enum, ValueModel::Enum(2), ValueModel::Enum(1)),
        !at_least_as_safe(SafeOrder::Lower, ValueModel::Int(46), ValueModel::Int(45)),
        at_least_as_safe(SafeOrder::Lower, ValueModel::Int(44), ValueModel::Int(45)),
        !at_least_as_safe(SafeOrder::Higher, ValueModel::Int(44), ValueModel::Int(45)),
        !at_least_as_safe(
            SafeOrder::Subset,
            ValueModel::List(seq![ValueModel::Int(1), ValueModel::Int(3)]),
            ValueModel::List(seq![ValueModel::Int(1), ValueModel::Int(2)]),
        ),
        !at_least_as_safe(
            SafeOrder::Superset,
            ValueModel::List(seq![ValueModel::Int(1), ValueModel::Int(3)]),
            ValueModel::List(seq![ValueModel::Int(1), ValueModel::Int(2)]),
        ),
{
    let one = seq![ValueModel::Int(1), ValueModel::Int(3)];
    let other = seq![ValueModel::Int(1), ValueModel::Int(2)];
    assert(one.contains(ValueModel::Int(3)) && !other.contains(ValueModel::Int(3)));
    assert(other.contains(ValueModel::Int(2)) && !one.contains(ValueModel::Int(2)));
    assert(ValueModel::List(one)->List_0 == one && ValueModel::List(other)->List_0 == other);
}

/// PD-9 in values, for a user whose own string is `sam`. No name, an empty
/// one and one of spaces give nothing away. `Element on LINUX` says what the
/// device runs, `Sams Linux` first of all whose it is, and `ok` says neither;
/// without strings of the user's own, `Sams Linux` still says the system.
pub proof fn lemma_pa9_names_in_values()
    ensures
        ({
            let own = seq![seq!['s', 'a', 'm']];
            let none = Seq::<Seq<char>>::empty();
            let element = seq![
                'E',
                'l',
                'e',
                'm',
                'e',
                'n',
                't',
                ' ',
                'o',
                'n',
                ' ',
                'L',
                'I',
                'N',
                'U',
                'X',
            ];
            let sams = seq!['S', 'a', 'm', 's', ' ', 'L', 'i', 'n', 'u', 'x'];
            &&& spec_name_kind(None, own) is Unnamed
            &&& spec_name_kind(Some(Seq::empty()), own) is Unnamed
            &&& spec_name_kind(Some(seq![' ', '\u{3000}']), own) is Unnamed
            &&& spec_name_kind(Some(element), own) is Software
            &&& spec_name_kind(Some(sams), own) is Reveals
            &&& spec_name_kind(Some(sams), none) is Software
            &&& spec_name_kind(Some(seq!['o', 'k']), own) is Other
        }),
{
    let own = seq![seq!['s', 'a', 'm']];
    let none = Seq::<Seq<char>>::empty();
    let words = spec_software();
    let element = seq![
        'E',
        'l',
        'e',
        'm',
        'e',
        'n',
        't',
        ' ',
        'o',
        'n',
        ' ',
        'L',
        'I',
        'N',
        'U',
        'X',
    ];
    let sams = seq!['S', 'a', 'm', 's', ' ', 'L', 'i', 'n', 'u', 'x'];
    let ok = seq!['o', 'k'];
    reveal(spec_software_0);
    reveal(spec_software_1);
    reveal_strlit("element");
    reveal_strlit("linux");
    let bytes = |text: Seq<char>| vstd::utf8::encode_utf8(text);
    is_ascii_chars_encode_utf8(element);
    is_ascii_chars_encode_utf8(sams);
    is_ascii_chars_encode_utf8(ok);
    is_ascii_chars_encode_utf8(own[0]);
    is_ascii_chars_encode_utf8(words[0]);
    is_ascii_chars_encode_utf8(words[31]);
    lemma_dn6_what_occurs(bytes(sams), bytes(own[0]), 0);
    lemma_dn6_what_flags_a_name(sams, own, 0);
    assert(spec_occurs_at(bytes(sams), bytes(own[0]), 0));
    lemma_dn6_what_occurs(bytes(element), bytes(words[0]), 0);
    lemma_dn6_what_flags_a_name(element, words, 0);
    lemma_dn6_what_occurs(bytes(sams), bytes(words[31]), 5);
    lemma_dn6_what_flags_a_name(sams, words, 31);
    assert(spec_occurs_at(bytes(sams), bytes(words[31]), 5));
    // No byte of `Element on LINUX` is an S of either case.
    assert forall|k: int| !#[trigger] spec_flags(element, own, k) by {
        lemma_dn6_what_flags_a_name(element, own, k);
        assert forall|at: int| !#[trigger] spec_occurs_at(bytes(element), bytes(own[0]), at) by {
            lemma_dn6_what_occurs(bytes(element), bytes(own[0]), at);
        }
    }
    assert forall|k: int| !#[trigger] spec_flags(sams, none, k) by {
        lemma_dn6_what_flags_a_name(sams, none, k);
    }
    // `ok` is shorter than every entry.
    assert(bytes(ok).len() == 2 && bytes(own[0]).len() == 3);
    assert forall|k: int| !#[trigger] spec_flags(ok, own, k) by {
        lemma_dn6_what_flags_a_name(ok, own, k);
        assert forall|at: int| !#[trigger] spec_occurs_at(bytes(ok), bytes(own[0]), at) by {
            lemma_dn6_what_occurs(bytes(ok), bytes(own[0]), at);
        }
    }
    assert forall|k: int| !#[trigger] spec_flags(ok, words, k) by {
        lemma_dn6_what_flags_a_name(ok, words, k);
        if 0 <= k < 48 {
            lemma_pa9_the_words(k);
            is_ascii_chars_encode_utf8(words[k]);
            assert forall|at: int| !#[trigger] spec_occurs_at(bytes(ok), bytes(words[k]), at) by {
                lemma_dn6_what_occurs(bytes(ok), bytes(words[k]), at);
            }
        }
    }
}

/// PD-9. No word of the list is so short that it stands in names by chance:
/// each has at least three characters, all of them small letters but for one
/// space.
pub proof fn lemma_pa9_the_words(i: int)
    requires
        0 <= i < 48,
    ensures
        spec_software().len() == SOFTWARE_WORDS,
        spec_software()[i].len() >= 3,
        forall|k: int|
            0 <= k < spec_software()[i].len() ==> 'a' <= #[trigger] spec_software()[i][k] <= 'z'
                || spec_software()[i][k] == ' ',
{
    reveal(spec_software_0);
    reveal(spec_software_1);
    reveal(spec_software_2);
    reveal_strlit("element");
    reveal_strlit("schildi");
    reveal_strlit("fluffychat");
    reveal_strlit("nheko");
    reveal_strlit("neochat");
    reveal_strlit("cinny");
    reveal_strlit("fractal");
    reveal_strlit("quaternion");
    reveal_strlit("gomuks");
    reveal_strlit("iamb");
    reveal_strlit("hydrogen");
    reveal_strlit("syphon");
    reveal_strlit("beeper");
    reveal_strlit("commet");
    reveal_strlit("thunderbird");
    reveal_strlit("kyubi");
    reveal_strlit("firefox");
    reveal_strlit("chrome");
    reveal_strlit("chromium");
    reveal_strlit("safari");
    reveal_strlit("vivaldi");
    reveal_strlit("mozilla");
    reveal_strlit("webkit");
    reveal_strlit("electron");
    reveal_strlit("browser");
    reveal_strlit("windows");
    reveal_strlit("macos");
    reveal_strlit("mac os");
    reveal_strlit("macbook");
    reveal_strlit("macintosh");
    reveal_strlit("imac");
    reveal_strlit("linux");
    reveal_strlit("ubuntu");
    reveal_strlit("debian");
    reveal_strlit("fedora");
    reveal_strlit("nixos");
    reveal_strlit("freebsd");
    reveal_strlit("whonix");
    reveal_strlit("android");
    reveal_strlit("grapheneos");
    reveal_strlit("lineageos");
    reveal_strlit("sailfish");
    reveal_strlit("iphone");
    reveal_strlit("ipad");
    reveal_strlit("ios");
    reveal_strlit("samsung");
    reveal_strlit("galaxy");
    reveal_strlit("pixel");
}

/// PD-10. What restoring the default comes to, with the values themselves in
/// the places. The account then has the default or a safer value, unless the
/// answer says that something is left. An account that had one already keeps
/// that very value: restoring never loosens anything. And what is left is on
/// the command line, in a policy, in a toggle of the session, or in the
/// application's file for a setting that no profile may hold. It does not
/// matter what stands, ignored, in a profile or an account that may not hold
/// the setting.
pub proof fn lemma_pa10_the_default_or_safer(
    values: PlaceValues,
    default: int,
    in_profile: bool,
    in_account: bool,
)
    requires
        in_account ==> in_profile,
    ensures
        ({
            let undoing = spec_undo(spec_judged_all(values, default), in_profile);
            let after = spec_undone(values, default, undoing);
            let had = spec_effective(values, default, in_profile, in_account);
            let has = spec_effective(after, default, in_profile, in_account);
            let looser = |value: Option<int>| value is Some && value->0 > default;
            &&& !undoing.held ==> has <= default
            &&& had <= default ==> has == had
            &&& undoing.held ==> looser(values.command_line) || looser(values.policy) || looser(
                values.session,
            ) || (!in_profile && looser(values.application))
        }),
{
}

/// PD-10 in values, by D592's sentences: a looser value in the account's
/// file, in the profile's, in the application's, in both of these, and by a
/// toggle; one the application's file loosens and the profile holds safe; one
/// a policy holds; and one of a setting that no profile may hold, also where
/// the profile, one it extends and the account hold a safe value of it, which
/// is ignored.
pub proof fn lemma_pa10_places_in_values()
    ensures
        ({
            let nowhere = Places {
                application: None,
                base: None,
                profile: None,
                account: None,
                command_line: None,
                session: None,
                policy: None,
            };
            let nothing = Undoing { profile: OwnValue::Keep, account: false, held: false };
            &&& spec_undo(nowhere, true) == nothing
            &&& spec_undo(Places { account: Some(true), ..nowhere }, true) == Undoing {
                account: true,
                ..nothing
            }
            &&& spec_undo(Places { profile: Some(true), ..nowhere }, true) == Undoing {
                profile: OwnValue::Remove,
                ..nothing
            }
            &&& spec_undo(Places { application: Some(true), ..nowhere }, true) == Undoing {
                profile: OwnValue::SetDefault,
                ..nothing
            }
            &&& spec_undo(Places { application: Some(true), profile: Some(true), ..nowhere }, true)
                == Undoing { profile: OwnValue::SetDefault, ..nothing }
            &&& spec_undo(Places { application: Some(true), profile: Some(false), ..nowhere }, true)
                == nothing
            &&& spec_undo(Places { base: Some(true), ..nowhere }, true) == Undoing {
                profile: OwnValue::SetDefault,
                ..nothing
            }
            &&& spec_undo(Places { application: Some(true), base: Some(false), ..nowhere }, true)
                == nothing
            &&& spec_undo(Places { session: Some(true), ..nowhere }, true) == Undoing {
                held: true,
                ..nothing
            }
            &&& spec_undo(Places { policy: Some(true), ..nowhere }, true) == Undoing {
                held: true,
                ..nothing
            }
            &&& spec_undo(Places { application: Some(true), ..nowhere }, false) == Undoing {
                held: true,
                ..nothing
            }
            &&& spec_undo(
                Places {
                    application: Some(true),
                    base: Some(false),
                    profile: Some(false),
                    account: Some(false),
                    ..nowhere
                },
                false,
            ) == Undoing { held: true, ..nothing }
        }),
{
}

/// PD-12. A dismissal covers the finding it was made of, and what a covered
/// one would cover: a finding that got less twice is still dismissed.
pub proof fn lemma_pa12_a_dismissal_covers_its_own(a: MarkModel, b: MarkModel, c: MarkModel)
    ensures
        spec_covers(a, a),
        spec_covers(a, b) && spec_covers(b, c) ==> spec_covers(a, c),
{
}

/// PD-11 and PD-12, from the finding to its dismissal, by D593's sentences.
/// Of accounts with the numbers 10, 20 and 30: two that share a display name
/// are dismissed, and stay so when one of them drops out; not when the third
/// joins, nor when another profile's account has the name too, nor when a
/// second one has, nor when what they share is another name. Shared rooms that
/// become more stay dismissed, unless another account shares one, and so does
/// the key pool until it is on for another. Bound addresses that become more
/// come back.
pub proof fn lemma_pa12_what_brings_a_finding_back(subject: u64, other: u64)
    requires
        subject != other,
    ensures
        ({
            let ids = seq![10u64, 20, 30];
            let covers = |dismissed: ListedModel, now: ListedModel|
                spec_covers(spec_mark(dismissed, ids, subject)->0, spec_mark(now, ids, subject)->0);
            let name = |accounts: Seq<int>, elsewhere: int|
                ListedModel {
                    finding: FindingModel::Common { what: Shared::Name, accounts, elsewhere },
                    severity: if elsewhere > 0 {
                        Severity::High
                    } else {
                        Severity::Info
                    },
                };
            let pool = |accounts: Seq<int>|
                ListedModel {
                    finding: FindingModel::KeyPool { accounts },
                    severity: Severity::Info,
                };
            let rooms = |accounts: Seq<int>, rooms: int|
                ListedModel {
                    finding: FindingModel::SharedRooms { accounts, rooms },
                    severity: Severity::Info,
                };
            let bound = |count: int|
                ListedModel {
                    finding: FindingModel::Bound { account: 1, count },
                    severity: Severity::Info,
                };
            let two = seq![0int, 1];
            let three = seq![0int, 1, 2];
            &&& covers(name(three, 0), name(two, 0))
            &&& !covers(name(two, 0), name(three, 0))
            &&& !covers(name(two, 0), name(two, 1))
            &&& !covers(name(two, 1), name(two, 2))
            &&& covers(name(two, 2), name(two, 1))
            &&& covers(name(two, 1), name(two, 0))
            &&& !spec_covers(
                spec_mark(name(two, 0), ids, subject)->0,
                spec_mark(name(two, 0), ids, other)->0,
            )
            &&& covers(pool(three), pool(two))
            &&& !covers(pool(two), pool(three))
            &&& covers(rooms(two, 1), rooms(two, 500))
            &&& !covers(rooms(two, 5), rooms(three, 5))
            &&& covers(bound(2), bound(2))
            &&& covers(bound(2), bound(1))
            &&& !covers(bound(2), bound(3))
            &&& !covers(bound(2), rooms(two, 1))
        }),
{
    let ids = seq![10u64, 20, 30];
    let two = spec_ids(ids, seq![0int, 1]);
    let three = spec_ids(ids, seq![0int, 1, 2]);
    assert(three[0] == 10 && three[1] == 20 && three[2] == 30);
    assert(three.contains(10) && three.contains(20) && three.contains(30));
}

/// PD-11 and PD-12 for a device and a setting. A device that was dismissed
/// for its age comes back when it is found unsigned, and with another number
/// from the shell, which is what a new name gives it. A setting comes back
/// for a room more, for an account whose value is now looser itself, and for
/// one whose rooms are; not for another setting's sake.
pub proof fn lemma_pa12_devices_and_settings_come_back(one: u64, other: u64)
    requires
        one != other,
    ensures
        ({
            let ids = seq![10u64, 20];
            let covers = |dismissed: ListedModel, now: ListedModel|
                spec_covers(spec_mark(dismissed, ids, one)->0, spec_mark(now, ids, one)->0);
            let device = |stale: bool, unsigned: bool|
                ListedModel {
                    finding: FindingModel::Device {
                        device: 0,
                        account: 0,
                        name: false,
                        stale,
                        unsigned,
                    },
                    severity: Severity::Medium,
                };
            let setting = |accounts: Seq<int>, room_accounts: Seq<int>, in_rooms: int|
                ListedModel {
                    finding: FindingModel::Relaxed {
                        setting: 0,
                        accounts,
                        room_accounts,
                        in_rooms,
                    },
                    severity: Severity::Medium,
                };
            let none = Seq::<int>::empty();
            &&& covers(device(true, true), device(true, false))
            &&& !covers(device(true, false), device(true, true))
            &&& !spec_covers(
                spec_mark(device(true, false), ids, one)->0,
                spec_mark(device(true, false), ids, other)->0,
            )
            &&& covers(setting(seq![0int], seq![1int], 3), setting(seq![0int], seq![1int], 2))
            &&& !covers(setting(seq![0int], seq![1int], 3), setting(seq![0int], seq![1int], 4))
            &&& !covers(setting(none, seq![1int], 3), setting(seq![1int], seq![1int], 3))
            &&& !covers(setting(none, seq![1int], 3), setting(none, seq![0int], 3))
            &&& !spec_covers(
                spec_mark(setting(seq![0int], none, 0), ids, one)->0,
                spec_mark(setting(seq![0int], none, 0), ids, other)->0,
            )
        }),
{
    let ids = seq![10u64, 20];
    let first = spec_ids(ids, seq![0int]);
    let second = spec_ids(ids, seq![1int]);
    assert(first[0] == 10 && second[0] == 20);
    assert(first.contains(10) && second.contains(20) && !second.contains(10));
}

/// PD-18, from the finding to its dismissal. That a homeserver saw the first
/// of two accounts from a network, by the shell's number `one` for it, was
/// dismissed. It stays dismissed for that network, also when the user takes
/// the mark off it; and it comes back when the network is another one, when
/// the user marks it since then, and for the other account. A time zone's
/// dismissal does not cover it, nor it a time zone.
pub proof fn lemma_pd18_another_network_comes_back(one: u64, other: u64)
    requires
        one != other,
    ensures
        ({
            let ids = seq![10u64, 20];
            let seen = |account: int, marked: bool|
                ListedModel {
                    finding: FindingModel::HomeNetwork { account, marked },
                    severity: Severity::High,
                };
            let zone = ListedModel {
                finding: FindingModel::TimeZone { account: 0 },
                severity: Severity::High,
            };
            let covers = |dismissed: ListedModel, now: ListedModel, network: u64|
                spec_covers(spec_mark(dismissed, ids, one)->0, spec_mark(now, ids, network)->0);
            &&& spec_mark(seen(0, true), ids, one) is Some
            &&& covers(seen(0, true), seen(0, true), one)
            &&& covers(seen(0, false), seen(0, false), one)
            &&& covers(seen(0, true), seen(0, false), one)
            &&& !covers(seen(0, false), seen(0, true), one)
            &&& !covers(seen(0, true), seen(0, true), other)
            &&& !covers(seen(0, false), seen(0, false), other)
            &&& !covers(seen(0, true), seen(1, true), one)
            &&& !covers(seen(0, true), zone, one)
            &&& !covers(zone, seen(0, true), one)
        }),
{
    let ids = seq![10u64, 20];
    let first = spec_ids(ids, seq![0int]);
    let second = spec_ids(ids, seq![1int]);
    assert(first[0] == 10 && second[0] == 20);
    assert(first.contains(10) && second.contains(20) && !first.contains(20));
}

/// The number of one account is among others when it is one of them.
proof fn lemma_one_among(one: u64, those: Seq<u64>)
    ensures
        spec_among(seq![one], those) <==> those.contains(one),
{
    assert(seq![one][0] == one);
    assert(seq![one].contains(one));
}

/// What a filter leaves of two marks.
proof fn lemma_two_filtered(first: MarkModel, second: MarkModel, stays: spec_fn(MarkModel) -> bool)
    ensures
        seq![first, second].filter(stays) == match (stays(first), stays(second)) {
            (true, true) => seq![first, second],
            (true, false) => seq![first],
            (false, true) => seq![second],
            (false, false) => Seq::empty(),
        },
{
    let both = seq![first, second];
    reveal(Seq::filter);
    assert(both.drop_last() =~= seq![first]);
    assert(seq![first].drop_last() =~= Seq::empty());
    assert(Seq::<MarkModel>::empty().filter(stays) =~= Seq::empty());
    assert(seq![first].filter(stays) =~= if stays(first) {
        seq![first]
    } else {
        Seq::empty()
    });
}

/// PD-19 in values: which sightings keep the dismissal of one, by the shell's
/// numbers `one` and `other` for two networks and 10 and 20 for two accounts.
/// The account's own sighting of that network does, whether it is marked now
/// or not. That of the other account does not, nor that of another network,
/// nor another finding of the account. While the account's homeserver has not
/// answered, whatever the other's did, the dismissal stays. And the dismissal
/// of a time zone or of a device is never over.
pub proof fn lemma_pd19_what_keeps_a_dismissal(one: u64, other: u64)
    requires
        one != other,
    ensures
        ({
            let ids = seq![10u64, 20];
            let mark = |finding: FindingModel, subject: u64|
                spec_mark(ListedModel { finding, severity: Severity::High }, ids, subject)->0;
            let seen = |account: int, marked: bool, network: u64|
                mark(FindingModel::HomeNetwork { account, marked }, network);
            let zone = mark(FindingModel::TimeZone { account: 0 }, 0);
            let device = mark(
                FindingModel::Device {
                    device: 0,
                    account: 0,
                    name: true,
                    stale: false,
                    unsigned: false,
                },
                one,
            );
            let none = Seq::<MarkModel>::empty();
            let kept = seen(0, false, one);
            let both = seq![10u64, 20];
            &&& spec_over(kept, none, seq![10u64]) && spec_over(kept, none, both)
            &&& !spec_over(kept, none, Seq::empty()) && !spec_over(kept, none, seq![20u64])
            &&& !spec_over(kept, seq![zone, kept], both)
            &&& !spec_over(kept, seq![seen(0, true, one)], both)
            &&& !spec_over(seen(0, true, one), seq![kept], both)
            &&& spec_over(kept, seq![zone, seen(1, false, one)], both)
            &&& spec_over(kept, seq![seen(0, false, other), device], both)
            &&& !spec_over(zone, none, both) && !spec_over(device, none, both)
        }),
{
    let ids = seq![10u64, 20];
    let first = spec_ids(ids, seq![0int]);
    let second = spec_ids(ids, seq![1int]);
    assert(first =~= seq![10u64] && second =~= seq![20u64]);
    lemma_one_among(10, first);
    lemma_one_among(10, second);
    lemma_one_among(20, first);
    lemma_one_among(10, ids);
    lemma_one_among(10, Seq::empty());
    assert(first[0] == 10 && second[0] == 20 && ids[0] == 10);
    let mark = |finding: FindingModel, subject: u64|
        spec_mark(ListedModel { finding, severity: Severity::High }, ids, subject)->0;
    let seen = |account: int, marked: bool, network: u64|
        mark(FindingModel::HomeNetwork { account, marked }, network);
    let zone = mark(FindingModel::TimeZone { account: 0 }, 0);
    let device = mark(
        FindingModel::Device { device: 0, account: 0, name: true, stale: false, unsigned: false },
        one,
    );
    let kept = seen(0, false, one);
    assert(spec_same_finding(kept, seq![zone, kept][1]));
    assert(spec_same_finding(kept, seq![seen(0, true, one)][0]));
    assert(spec_same_finding(seen(0, true, one), seq![kept][0]));
}

/// PD-19, the story it is for (D982). An account's homeserver saw it from the
/// network `home` before there was a VPN. The finding was dismissed, and so was
/// the account's time zone. A check that sees `home` again leaves both
/// dismissals, and so does one that only another account's homeserver answers.
/// Then a check sees the VPN, the finding is gone, and its dismissal goes with
/// it, the time zone's not. When the VPN drops and `home` is seen again, the
/// finding is not dismissed, where the dismissal would still have covered it.
pub proof fn lemma_pd19_seen_at_home_again(home: u64, marked: bool)
    ensures
        ({
            let ids = seq![10u64, 20];
            let mark = |finding: FindingModel, subject: u64|
                spec_mark(ListedModel { finding, severity: Severity::High }, ids, subject)->0;
            let sighting = mark(FindingModel::HomeNetwork { account: 0, marked }, home);
            let zone = mark(FindingModel::TimeZone { account: 0 }, 0);
            // What a check leaves of the dismissals, and what they cover.
            let after = |kept: Seq<MarkModel>, now: Seq<MarkModel>, checked: Seq<u64>|
                kept.filter(|one: MarkModel| !spec_over(one, now, checked));
            let is_dismissed = |kept: Seq<MarkModel>, now: MarkModel|
                exists|i: int| 0 <= i < kept.len() && spec_covers(#[trigger] kept[i], now);
            let kept = seq![sighting, zone];
            let at_home = after(kept, seq![zone, sighting], seq![10u64, 20]);
            let not_asked = after(at_home, seq![zone], seq![20u64]);
            let over_vpn = after(not_asked, seq![zone], seq![10u64]);
            &&& at_home == kept && not_asked == kept
            &&& is_dismissed(not_asked, sighting) && is_dismissed(not_asked, zone)
            &&& over_vpn == seq![zone]
            &&& !is_dismissed(over_vpn, sighting) && is_dismissed(over_vpn, zone)
        }),
{
    let ids = seq![10u64, 20];
    let first = spec_ids(ids, seq![0int]);
    assert(first =~= seq![10u64]);
    lemma_one_among(10, first);
    lemma_one_among(10, ids);
    lemma_one_among(10, seq![20u64]);
    assert(first[0] == 10 && ids[0] == 10 && seq![20u64][0] == 20);
    let mark = |finding: FindingModel, subject: u64|
        spec_mark(ListedModel { finding, severity: Severity::High }, ids, subject)->0;
    let sighting = mark(FindingModel::HomeNetwork { account: 0, marked }, home);
    let zone = mark(FindingModel::TimeZone { account: 0 }, 0);
    let kept = seq![sighting, zone];
    let both = seq![zone, sighting];
    assert(spec_same_finding(sighting, both[1]));
    lemma_two_filtered(sighting, zone, |one: MarkModel| !spec_over(one, both, ids));
    lemma_two_filtered(sighting, zone, |one: MarkModel| !spec_over(one, seq![zone], seq![20u64]));
    lemma_two_filtered(sighting, zone, |one: MarkModel| !spec_over(one, seq![zone], seq![10u64]));
    assert(spec_covers(kept[0], sighting) && spec_covers(kept[1], zone));
    assert(spec_covers(seq![zone][0], zone));
}

/// PD-20, from the finding to its dismissal. There is a mark of it whatever
/// numbers the accounts have. Once dismissed it stays so, also when accounts
/// come and go, which changes `ids`, and whatever number the shell passes for
/// what it is about; and no check ends its dismissal. It covers no other
/// finding, and the dismissal of no other covers it.
pub proof fn lemma_pd20_dismissed_for_good(
    ids: Seq<u64>,
    subject: u64,
    later_ids: Seq<u64>,
    later_subject: u64,
    now: Seq<MarkModel>,
    checked: Seq<u64>,
    other: ListedModel,
)
    requires
        !(other.finding is NoPassphrase),
    ensures
        ({
            let line = ListedModel {
                finding: FindingModel::NoPassphrase,
                severity: Severity::Info,
            };
            let kept = spec_mark(line, ids, subject);
            let later = spec_mark(line, later_ids, later_subject);
            &&& kept is Some && later is Some
            &&& spec_covers(kept->0, later->0)
            &&& !spec_over(kept->0, now, checked)
            &&& spec_mark(other, ids, subject) matches Some(mark) ==> !spec_covers(kept->0, mark)
                && !spec_covers(mark, kept->0)
        }),
{
}

/// PD-11. An account without a stable number leaves the finding without a
/// mark, so it cannot be dismissed.
pub proof fn lemma_pa11_no_number_no_mark(line: ListedModel, ids: Seq<u64>, subject: u64, p: int)
    requires
        spec_concerned(line.finding).contains(p) || spec_concerned_rooms(line.finding).contains(p),
        p < 0 || p >= ids.len(),
    ensures
        spec_mark(line, ids, subject) is None,
{
}

} // verus!
