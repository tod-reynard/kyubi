// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The walk of the privacy audit over the shell's lists (component 126, PD-1
//! to PD-7). The rooms, of which there may be many thousands, are gone
//! through once; every other list is short.
#[cfg(verus_only)]
use super::places::{
    lemma_among_ints, lemma_collect_one_more, lemma_no_more_places, lemma_same_places,
};
use super::{
    DeviceFacts, DeviceName, Facts, Finding, Listed, STALE_AFTER_MS, SettingFacts, Severity,
    Shared, weight,
};
#[cfg(verus_only)]
use super::{
    FindingModel, ListedModel, spec_audit, spec_between, spec_bound_at, spec_collect,
    spec_common_at, spec_device_at, spec_device_severity, spec_devices, spec_foreign,
    spec_foreign_holders, spec_holders, spec_home_network_at, spec_in_room, spec_ints,
    spec_key_pool, spec_looser_at, spec_looser_rooms, spec_looser_rooms_of, spec_no_passphrase,
    spec_pictures_at, spec_places, spec_plain_chats_at, spec_profile, spec_relaxed_at,
    spec_rooms_elsewhere_at, spec_same, spec_settings, spec_shared_room, spec_shared_rooms,
    spec_sharer, spec_stale, spec_time_zone_at, spec_unsigned, spec_value, spec_views,
};
use crate::address_facts::Sighting;
use vstd::prelude::*;

verus! {

// ---------------------------------------------------------------------------
// The rooms, in one pass.
// ---------------------------------------------------------------------------
/// What the rooms come to, for the profile and for each of its accounts.
struct RoomCounts {
    /// How many rooms have more than one of the accounts.
    shared: usize,
    /// Which accounts are in one of these rooms.
    sharers: Vec<bool>,
    /// In how many rooms with an account of another profile each account is.
    elsewhere: Vec<usize>,
}

/// Which rooms accounts of the profile share.
spec fn spec_shared(facts: Facts) -> spec_fn(int) -> bool {
    |room: int| spec_shared_room(facts, room)
}

/// Which rooms the account is in with an account of another profile.
spec fn spec_with_another_profile(facts: Facts, account: int) -> spec_fn(int) -> bool {
    |room: int| facts.rooms@[room].elsewhere && spec_in_room(facts, room, account)
}

/// Whether the account is in a shared room among the first `upto`.
spec fn spec_shares_before(facts: Facts, account: int, upto: int) -> bool {
    exists|room: int|
        0 <= room < upto && spec_shared_room(facts, room) && #[trigger] spec_in_room(
            facts,
            room,
            account,
        )
}

impl RoomCounts {
    /// Whether these are the numbers of the first `upto` rooms.
    spec fn counts(self, facts: Facts, upto: int) -> bool {
        &&& self.shared == spec_places(spec_shared(facts), upto).len()
        &&& self.sharers@.len() == facts.accounts@.len()
        &&& self.elsewhere@.len() == facts.accounts@.len()
        &&& forall|a: int|
            0 <= a < facts.accounts@.len() ==> #[trigger] self.sharers@[a] == spec_shares_before(
                facts,
                a,
                upto,
            )
        &&& forall|a: int|
            0 <= a < facts.accounts@.len() ==> #[trigger] self.elsewhere@[a] == spec_places(
                spec_with_another_profile(facts, a),
                upto,
            ).len()
    }
}

/// Whether two different places before `all` are among the members.
spec fn spec_two_of(members: Seq<usize>, all: nat) -> bool {
    exists|j: int, k: int|
        0 <= j < members.len() && 0 <= k < members.len() && #[trigger] members[j]
            != #[trigger] members[k] && members[j] < all && members[k] < all
}

/// Whether two different accounts are among the members. A place from
/// `all` on is no account's.
fn has_two(members: &[usize], all: usize) -> (two: bool)
    ensures
        two == spec_two_of(members@, all as nat),
{
    let mut first: Option<usize> = None;
    let mut k: usize = 0;
    while k < members.len()
        invariant
            k <= members@.len(),
            first is None ==> forall|j: int| 0 <= j < k ==> #[trigger] members@[j] >= all,
            first matches Some(one) ==> one < all && (exists|j: int|
                0 <= j < k && #[trigger] members@[j] == one) && forall|j: int|
                0 <= j < k ==> #[trigger] members@[j] >= all || members@[j] == one,
        decreases members@.len() - k,
    {
        let member = members[k];
        if member < all {
            if let Some(one) = first {
                if one != member {
                    return true;
                }
            } else {
                first = Some(member);
            }
        }
        k += 1;
    }
    false
}

/// Marks each account that is a member.
fn mark_members(flags: &mut Vec<bool>, members: &[usize])
    ensures
        final(flags)@.len() == old(flags)@.len(),
        forall|a: int|
            0 <= a < old(flags)@.len() ==> #[trigger] final(flags)@[a] == (old(flags)@[a] || exists|
                j: int,
            |
                0 <= j < members@.len() && #[trigger] members@[j] == a),
{
    let ghost before = flags@;
    let mut k: usize = 0;
    while k < members.len()
        invariant
            k <= members@.len(),
            flags@.len() == before.len(),
            forall|a: int|
                0 <= a < before.len() ==> #[trigger] flags@[a] == (before[a] || exists|j: int|
                    0 <= j < k && #[trigger] members@[j] == a),
        decreases members@.len() - k,
    {
        let member = members[k];
        if member < flags.len() {
            flags.set(member, true);
        }
        k += 1;
    }
}

/// Counts one more for each account that is a member, once however often it
/// is named. `last` holds the number of the room each account was last
/// counted for, from 1, and `room` is this one's.
fn count_members(counts: &mut Vec<usize>, last: &mut Vec<usize>, members: &[usize], room: usize)
    requires
        old(counts)@.len() == old(last)@.len(),
        forall|a: int| 0 <= a < old(last)@.len() ==> #[trigger] old(last)@[a] < room,
        forall|a: int| 0 <= a < old(counts)@.len() ==> #[trigger] old(counts)@[a] < room,
    ensures
        final(counts)@.len() == old(counts)@.len(),
        final(last)@.len() == old(last)@.len(),
        forall|a: int| 0 <= a < old(last)@.len() ==> #[trigger] final(last)@[a] <= room,
        forall|a: int|
            0 <= a < old(counts)@.len() ==> #[trigger] final(counts)@[a] == old(counts)@[a] + if (
            exists|j: int| 0 <= j < members@.len() && #[trigger] members@[j] == a) {
                1int
            } else {
                0
            },
{
    let ghost before = counts@;
    let mut k: usize = 0;
    while k < members.len()
        invariant
            k <= members@.len(),
            counts@.len() == before.len(),
            last@.len() == before.len(),
            forall|a: int| 0 <= a < before.len() ==> #[trigger] before[a] < room,
            forall|a: int| 0 <= a < before.len() ==> #[trigger] last@[a] <= room,
            forall|a: int|
                0 <= a < before.len() ==> ((#[trigger] last@[a] == room) <==> exists|j: int|
                    0 <= j < k && #[trigger] members@[j] == a),
            forall|a: int|
                0 <= a < before.len() ==> #[trigger] counts@[a] == before[a] + if last@[a] == room {
                    1int
                } else {
                    0
                },
        decreases members@.len() - k,
    {
        let member = members[k];
        if member < last.len() && last[member] != room {
            last.set(member, room);
            let count = counts[member];
            counts.set(member, count + 1);
        }
        k += 1;
    }
}

/// Goes through the rooms once.
fn count_rooms(facts: &Facts) -> (counted: RoomCounts)
    ensures
        counted.counts(*facts, facts.rooms@.len() as int),
{
    let all = facts.accounts.len();
    let mut sharers: Vec<bool> = Vec::new();
    let mut elsewhere: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = Vec::new();
    let mut a: usize = 0;
    while a < all
        invariant
            a <= all,
            sharers@.len() == a,
            elsewhere@.len() == a,
            last@.len() == a,
            forall|b: int| 0 <= b < a ==> !#[trigger] sharers@[b],
            forall|b: int| 0 <= b < a ==> #[trigger] elsewhere@[b] == 0,
            forall|b: int| 0 <= b < a ==> #[trigger] last@[b] == 0,
        decreases all - a,
    {
        sharers.push(false);
        elsewhere.push(0);
        last.push(0);
        a += 1;
    }
    let mut counted = RoomCounts { shared: 0, sharers, elsewhere };
    let mut r: usize = 0;
    while r < facts.rooms.len()
        invariant
            r <= facts.rooms@.len(),
            all == facts.accounts@.len(),
            counted.counts(*facts, r as int),
            last@.len() == all,
            forall|b: int| 0 <= b < all ==> #[trigger] last@[b] <= r,
        decreases facts.rooms@.len() - r,
    {
        let room = &facts.rooms[r];
        let members = room.accounts.as_slice();
        proof {
            lemma_no_more_places(spec_shared(*facts), r as int);
            assert forall|b: int| 0 <= b < all implies #[trigger] counted.elsewhere@[b] <= r by {
                lemma_no_more_places(spec_with_another_profile(*facts, b), r as int);
            }
            lemma_members_of_the_room(*facts, r as int);
        }
        if has_two(members, all) {
            counted.shared += 1;
            mark_members(&mut counted.sharers, members);
        }
        if room.elsewhere {
            count_members(&mut counted.elsewhere, &mut last, members, r + 1);
        }
        proof {
            assert forall|b: int| 0 <= b < all implies #[trigger] counted.sharers@[b]
                == spec_shares_before(*facts, b, r + 1) by {
                assert(spec_in_room(*facts, r as int, b) <==> exists|j: int|
                    0 <= j < members@.len() && #[trigger] members@[j] == b);
            }
        }
        r += 1;
    }
    counted
}

/// Who is in a room, by the entries of its list.
proof fn lemma_members_of_the_room(facts: Facts, room: int)
    ensures
        forall|a: int| #[trigger]
            spec_in_room(facts, room, a) <==> 0 <= a < facts.accounts@.len() && exists|j: int|
                0 <= j < facts.rooms@[room].accounts@.len()
                    && #[trigger] facts.rooms@[room].accounts@[j] == a,
        spec_shared_room(facts, room) <==> spec_two_of(
            facts.rooms@[room].accounts@,
            facts.accounts@.len(),
        ),
{
    let members = facts.rooms@[room].accounts@;
    let all = facts.accounts@.len();
    assert forall|a: int| #[trigger]
        spec_in_room(facts, room, a) <==> 0 <= a < all && exists|j: int|
            0 <= j < members.len() && #[trigger] members[j] == a by {
        lemma_among_ints(members, a);
    }
    if spec_two_of(members, all) {
        let (j, k) = choose|j: int, k: int|
            0 <= j < members.len() && 0 <= k < members.len() && #[trigger] members[j]
                != #[trigger] members[k] && members[j] < all && members[k] < all;
        assert(spec_in_room(facts, room, members[j] as int));
        assert(spec_in_room(facts, room, members[k] as int));
    }
}

// ---------------------------------------------------------------------------
// Which accounts.
// ---------------------------------------------------------------------------
/// A question about an account.
#[derive(Clone, Copy)]
enum Which {
    /// Whether it has this value.
    Holds(Shared, u64),
    /// Whether its key pool is on.
    Pool,
    /// Whether it is in a room with another account.
    Sharer,
    /// Whether its value of the setting at this place is looser.
    Looser(usize),
    /// Whether rooms of its set a looser value of the setting at this place.
    LooserRooms(usize),
}

/// What the question asks, in the words of the specification.
spec fn spec_which(facts: Facts, which: Which) -> spec_fn(int) -> bool {
    match which {
        Which::Holds(what, value) => |a: int| spec_value(facts, what, a) == Some(value),
        Which::Pool => |a: int| facts.accounts@[a].pool,
        Which::Sharer => |a: int| spec_sharer(facts, a),
        Which::Looser(s) => {
            let setting = facts.settings@[s as int];
            |a: int| spec_looser_at(setting, a)
        },
        Which::LooserRooms(s) => {
            let setting = facts.settings@[s as int];
            |a: int| spec_looser_rooms(setting, a) > 0
        },
    }
}

/// Whether the question is about a setting there is.
spec fn spec_asks_of(facts: Facts, which: Which) -> bool {
    match which {
        Which::Looser(s) | Which::LooserRooms(s) => s < facts.settings@.len(),
        _ => true,
    }
}

/// What the account has of `what`.
fn value_of(facts: &Facts, what: Shared, account: usize) -> (value: Option<u64>)
    requires
        account < facts.accounts@.len(),
    ensures
        value == spec_value(*facts, what, account as int),
{
    let account = &facts.accounts[account];
    match what {
        Shared::Address => account.address,
        Shared::Name => account.name,
        Shared::Server => Some(account.server),
    }
}

/// How many rooms of the account set a looser value.
fn looser_rooms(setting: &SettingFacts, account: usize) -> (rooms: u32)
    ensures
        rooms == spec_looser_rooms(*setting, account as int),
{
    if account < setting.accounts.len() {
        setting.accounts[account].rooms
    } else {
        0
    }
}

/// Answers a question about an account.
fn holds(facts: &Facts, counted: &RoomCounts, which: Which, account: usize) -> (yes: bool)
    requires
        account < facts.accounts@.len(),
        spec_asks_of(*facts, which),
        counted.counts(*facts, facts.rooms@.len() as int),
    ensures
        yes == spec_which(*facts, which)(account as int),
{
    match which {
        Which::Holds(what, wanted) => match value_of(facts, what, account) {
            Some(value) => value == wanted,
            None => false,
        },
        Which::Pool => facts.accounts[account].pool,
        Which::Sharer => counted.sharers[account],
        Which::Looser(s) => {
            let setting = &facts.settings[s];
            account >= setting.accounts.len() || setting.accounts[account].looser
        },
        Which::LooserRooms(s) => looser_rooms(&facts.settings[s], account) > 0,
    }
}

/// The accounts before `upto` of which the answer is yes.
fn accounts_before(facts: &Facts, counted: &RoomCounts, which: Which, upto: usize) -> (places: Vec<
    usize,
>)
    requires
        upto <= facts.accounts@.len(),
        spec_asks_of(*facts, which),
        counted.counts(*facts, facts.rooms@.len() as int),
    ensures
        spec_ints(places@) == spec_places(spec_which(*facts, which), upto as int),
{
    let mut places: Vec<usize> = Vec::new();
    let mut a: usize = 0;
    while a < upto
        invariant
            a <= upto <= facts.accounts@.len(),
            spec_asks_of(*facts, which),
            counted.counts(*facts, facts.rooms@.len() as int),
            spec_ints(places@) == spec_places(spec_which(*facts, which), a as int),
        decreases upto - a,
    {
        if holds(facts, counted, which, a) {
            places.push(a);
        }
        a += 1;
    }
    places
}

/// How many accounts of other profiles have the value, or the largest number
/// there is.
fn foreign_holders(facts: &Facts, what: Shared, value: u64) -> (count: u32)
    ensures
        count == spec_foreign_holders(*facts, what, value),
{
    let list = match what {
        Shared::Address => facts.elsewhere.addresses.as_slice(),
        Shared::Name => facts.elsewhere.names.as_slice(),
        Shared::Server => facts.elsewhere.servers.as_slice(),
    };
    let ghost same = spec_same(list@, value);
    let mut count: u32 = 0;
    let mut i: usize = 0;
    while i < list.len()
        invariant
            i <= list@.len(),
            same == spec_same(list@, value),
            count == if spec_places(same, i as int).len() > u32::MAX {
                u32::MAX as int
            } else {
                spec_places(same, i as int).len() as int
            },
        decreases list@.len() - i,
    {
        if list[i] == value {
            count = count.saturating_add(1);
        }
        i += 1;
    }
    count
}

/// How many rooms of all accounts set a looser value, or the largest number
/// there is.
fn all_looser_rooms(setting: &SettingFacts, all: usize) -> (rooms: u32)
    ensures
        rooms == if spec_looser_rooms_of(*setting, all as int) > u32::MAX {
            u32::MAX as int
        } else {
            spec_looser_rooms_of(*setting, all as int)
        },
{
    let mut rooms: u32 = 0;
    let mut a: usize = 0;
    while a < all
        invariant
            a <= all,
            rooms == if spec_looser_rooms_of(*setting, a as int) > u32::MAX {
                u32::MAX as int
            } else {
                spec_looser_rooms_of(*setting, a as int)
            },
        decreases all - a,
    {
        rooms = rooms.saturating_add(looser_rooms(setting, a));
        a += 1;
    }
    rooms
}

// ---------------------------------------------------------------------------
// The findings of one place.
// ---------------------------------------------------------------------------
/// A finding that may be absent, as the specification reads it.
spec fn spec_finding(finding: Option<Finding>) -> Option<FindingModel> {
    match finding {
        Some(finding) => Some(finding@),
        None => None,
    }
}

/// PD-1. What the account is the first to have in common with others.
fn common_at(
    facts: &Facts,
    counted: &RoomCounts,
    what: Shared,
    across: bool,
    account: usize,
) -> (finding: Option<Finding>)
    requires
        account < facts.accounts@.len(),
        counted.counts(*facts, facts.rooms@.len() as int),
    ensures
        spec_finding(finding) == spec_common_at(*facts, what, across, account as int),
{
    let value = value_of(facts, what, account)?;
    let which = Which::Holds(what, value);
    let elsewhere = foreign_holders(facts, what, value);
    let earlier = accounts_before(facts, counted, which, account);
    let accounts = accounts_before(facts, counted, which, facts.accounts.len());
    if earlier.is_empty() && (elsewhere > 0) == across && (across || accounts.len() >= 2) {
        Some(Finding::Common { what, accounts, elsewhere })
    } else {
        None
    }
}

/// PD-2. The rooms that accounts of the profile share.
fn shared_rooms(facts: &Facts, counted: &RoomCounts) -> (finding: Option<Finding>)
    requires
        counted.counts(*facts, facts.rooms@.len() as int),
    ensures
        spec_finding(finding) == spec_shared_rooms(*facts),
{
    if counted.shared > 0 {
        let accounts = accounts_before(facts, counted, Which::Sharer, facts.accounts.len());
        Some(Finding::SharedRooms { accounts, rooms: counted.shared })
    } else {
        None
    }
}

/// PD-2. The key pool, when it is on for several accounts.
fn key_pool(facts: &Facts, counted: &RoomCounts) -> (finding: Option<Finding>)
    requires
        counted.counts(*facts, facts.rooms@.len() as int),
    ensures
        spec_finding(finding) == spec_key_pool(*facts),
{
    let accounts = accounts_before(facts, counted, Which::Pool, facts.accounts.len());
    if accounts.len() >= 2 {
        Some(Finding::KeyPool { accounts })
    } else {
        None
    }
}

/// PD-3. Whether the device was not seen for long.
fn is_stale(device: &DeviceFacts) -> (stale: bool)
    ensures
        stale == spec_stale(*device),
{
    match device.seen {
        Some(seen) => !device.this && device.asked >= seen && device.asked - seen >= STALE_AFTER_MS,
        None => false,
    }
}

/// PD-3, PD-6. What there is to say of the device, when that is as serious
/// as `severity`.
fn device_at(facts: &Facts, severity: Severity, at: usize) -> (finding: Option<Finding>)
    requires
        at < facts.devices@.len(),
    ensures
        spec_finding(finding) == spec_device_at(*facts, severity, at as int),
{
    let device = &facts.devices[at];
    let stale = is_stale(device);
    let unsigned = !device.this && matches!(device.signed, Some(false));
    let (name, reached) = match device.name {
        DeviceName::Reveals => (true, Severity::High),
        DeviceName::Software => (true, Severity::Medium),
        DeviceName::Other if stale || unsigned => (true, Severity::Medium),
        DeviceName::Other => (true, Severity::Info),
        DeviceName::Unnamed => (false, Severity::Medium),
    };
    if (name || stale || unsigned) && weight(reached) == weight(severity) {
        Some(Finding::Device { device: at, account: device.account, name, stale, unsigned })
    } else {
        None
    }
}

/// PD-5. A setting that is less safe than its default.
fn relaxed_at(facts: &Facts, counted: &RoomCounts, at: usize) -> (finding: Option<Finding>)
    requires
        at < facts.settings@.len(),
        counted.counts(*facts, facts.rooms@.len() as int),
    ensures
        spec_finding(finding) == spec_relaxed_at(*facts, at as int),
{
    let all = facts.accounts.len();
    let accounts = accounts_before(facts, counted, Which::Looser(at), all);
    let in_rooms = all_looser_rooms(&facts.settings[at], all);
    if !accounts.is_empty() || in_rooms > 0 {
        let room_accounts = accounts_before(facts, counted, Which::LooserRooms(at), all);
        Some(Finding::Relaxed { setting: at, accounts, room_accounts, in_rooms })
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// The runs of the list.
// ---------------------------------------------------------------------------
/// One kind of finding, looked for at every place of one list.
#[derive(Clone, Copy)]
enum Run {
    /// What accounts have in common, with another profile or without.
    Common(Shared, bool),
    /// The rooms of an account with another profile.
    RoomsElsewhere,
    /// The rooms of several accounts, once.
    SharedRooms,
    /// The key pool, once.
    KeyPool,
    /// The devices that are as serious.
    Devices(Severity),
    /// The time zones.
    TimeZones,
    /// The pictures, those with a place or the others.
    Pictures(bool),
    /// The networks where a homeserver saw the user.
    HomeNetworks,
    /// The bound addresses.
    Bound,
    /// The chats without encryption.
    PlainChats,
    /// The settings.
    Relaxed,
    /// That there is no passphrase, once.
    NoPassphrase,
}

/// What the run finds at a place, in the words of the specification.
spec fn spec_run(facts: Facts, run: Run) -> spec_fn(int) -> Option<FindingModel> {
    match run {
        Run::Common(what, across) => |a: int| spec_common_at(facts, what, across, a),
        Run::RoomsElsewhere => |a: int| spec_rooms_elsewhere_at(facts, a),
        Run::SharedRooms => |once: int| spec_shared_rooms(facts),
        Run::KeyPool => |once: int| spec_key_pool(facts),
        Run::Devices(severity) => |d: int| spec_device_at(facts, severity, d),
        Run::TimeZones => |a: int| spec_time_zone_at(facts, a),
        Run::Pictures(placed) => |a: int| spec_pictures_at(facts, placed, a),
        Run::HomeNetworks => |a: int| spec_home_network_at(facts, a),
        Run::Bound => |a: int| spec_bound_at(facts, a),
        Run::PlainChats => |a: int| spec_plain_chats_at(facts, a),
        Run::Relaxed => |s: int| spec_relaxed_at(facts, s),
        Run::NoPassphrase => |once: int| spec_no_passphrase(facts),
    }
}

/// How many places the run looks at.
spec fn spec_run_length(facts: Facts, run: Run) -> int {
    match run {
        Run::SharedRooms | Run::KeyPool | Run::NoPassphrase => 1,
        Run::Devices(_) => facts.devices@.len() as int,
        Run::Relaxed => facts.settings@.len() as int,
        _ => facts.accounts@.len() as int,
    }
}

/// How many places the run looks at.
fn run_length(facts: &Facts, run: Run) -> (length: usize)
    ensures
        length == spec_run_length(*facts, run),
{
    match run {
        Run::SharedRooms | Run::KeyPool | Run::NoPassphrase => 1,
        Run::Devices(_) => facts.devices.len(),
        Run::Relaxed => facts.settings.len(),
        _ => facts.accounts.len(),
    }
}

/// What the run finds at a place.
fn find(facts: &Facts, counted: &RoomCounts, run: Run, at: usize) -> (finding: Option<Finding>)
    requires
        at < spec_run_length(*facts, run),
        counted.counts(*facts, facts.rooms@.len() as int),
    ensures
        spec_finding(finding) == spec_run(*facts, run)(at as int),
{
    match run {
        Run::Common(what, across) => common_at(facts, counted, what, across, at),
        Run::RoomsElsewhere if counted.elsewhere[at] > 0 => Some(
            Finding::RoomsElsewhere { account: at, rooms: counted.elsewhere[at] },
        ),
        Run::SharedRooms => shared_rooms(facts, counted),
        Run::KeyPool => key_pool(facts, counted),
        Run::Devices(severity) => device_at(facts, severity, at),
        Run::TimeZones if facts.accounts[at].timezone => Some(Finding::TimeZone { account: at }),
        Run::Pictures(placed) => {
            let places = facts.accounts[at].places;
            let others = facts.accounts[at].others;
            if (places > 0) == placed && (places > 0 || others > 0) {
                Some(Finding::Pictures { account: at, places, others })
            } else {
                None
            }
        },
        Run::HomeNetworks => {
            let sighting = facts.accounts[at].sighting?;
            Some(Finding::HomeNetwork { account: at, marked: matches!(sighting, Sighting::Home) })
        },
        Run::Bound if facts.accounts[at].bound > 0 => Some(
            Finding::Bound { account: at, count: facts.accounts[at].bound },
        ),
        Run::PlainChats if facts.accounts[at].plain_chats > 0 => Some(
            Finding::PlainChats { account: at, count: facts.accounts[at].plain_chats },
        ),
        Run::Relaxed => relaxed_at(facts, counted, at),
        Run::NoPassphrase if matches!(facts.passphrase, Some(false)) => Some(Finding::NoPassphrase),
        Run::RoomsElsewhere
        | Run::TimeZones
        | Run::Bound
        | Run::PlainChats
        | Run::NoPassphrase => None,
    }
}

/// Adds what the run finds, in the order of its places.
fn add(facts: &Facts, counted: &RoomCounts, run: Run, severity: Severity, listed: &mut Vec<Listed>)
    requires
        counted.counts(*facts, facts.rooms@.len() as int),
    ensures
        spec_views(final(listed)@) == spec_views(old(listed)@) + spec_collect(
            spec_run(*facts, run),
            severity,
            spec_run_length(*facts, run),
        ),
{
    let ghost head = spec_views(listed@);
    let ghost found = spec_run(*facts, run);
    let length = run_length(facts, run);
    let mut at: usize = 0;
    while at < length
        invariant
            at <= length,
            length == spec_run_length(*facts, run),
            found == spec_run(*facts, run),
            counted.counts(*facts, facts.rooms@.len() as int),
            spec_views(listed@) == head + spec_collect(found, severity, at as int),
        decreases length - at,
    {
        proof {
            lemma_collect_one_more(head, found, severity, at as int);
        }
        if let Some(finding) = find(facts, counted, run, at) {
            let line = Listed { finding, severity };
            listed.push(line);
        }
        at += 1;
    }
}

/// PD-1, PD-2. What links accounts, the most serious first.
fn add_between(facts: &Facts, counted: &RoomCounts, listed: &mut Vec<Listed>)
    requires
        counted.counts(*facts, facts.rooms@.len() as int),
    ensures
        spec_views(final(listed)@) == spec_views(old(listed)@) + spec_between(*facts),
{
    add(facts, counted, Run::Common(Shared::Address, true), Severity::High, listed);
    add(facts, counted, Run::Common(Shared::Name, true), Severity::High, listed);
    add(facts, counted, Run::Common(Shared::Server, true), Severity::Medium, listed);
    add(facts, counted, Run::RoomsElsewhere, Severity::Medium, listed);
    add(facts, counted, Run::Common(Shared::Address, false), Severity::Info, listed);
    add(facts, counted, Run::Common(Shared::Name, false), Severity::Info, listed);
    add(facts, counted, Run::Common(Shared::Server, false), Severity::Info, listed);
    add(facts, counted, Run::SharedRooms, Severity::Info, listed);
    add(facts, counted, Run::KeyPool, Severity::Info, listed);
}

/// PD-3. What there is to say of the devices, the most serious first.
fn add_devices(facts: &Facts, counted: &RoomCounts, listed: &mut Vec<Listed>)
    requires
        counted.counts(*facts, facts.rooms@.len() as int),
    ensures
        spec_views(final(listed)@) == spec_views(old(listed)@) + spec_devices(*facts),
{
    add(facts, counted, Run::Devices(Severity::High), Severity::High, listed);
    add(facts, counted, Run::Devices(Severity::Medium), Severity::Medium, listed);
    add(facts, counted, Run::Devices(Severity::Info), Severity::Info, listed);
}

/// PD-4, PD-17. What the public profiles give away, and where the user is
/// seen, the most serious first.
fn add_profile(facts: &Facts, counted: &RoomCounts, listed: &mut Vec<Listed>)
    requires
        counted.counts(*facts, facts.rooms@.len() as int),
    ensures
        spec_views(final(listed)@) == spec_views(old(listed)@) + spec_profile(*facts),
{
    add(facts, counted, Run::TimeZones, Severity::High, listed);
    add(facts, counted, Run::Pictures(true), Severity::High, listed);
    add(facts, counted, Run::HomeNetworks, Severity::High, listed);
    add(facts, counted, Run::Pictures(false), Severity::Medium, listed);
    add(facts, counted, Run::Bound, Severity::Info, listed);
}

/// PD-5, PD-20. What is less safe than it could be here, the most serious
/// first.
fn add_settings(facts: &Facts, counted: &RoomCounts, listed: &mut Vec<Listed>)
    requires
        counted.counts(*facts, facts.rooms@.len() as int),
    ensures
        spec_views(final(listed)@) == spec_views(old(listed)@) + spec_settings(*facts),
{
    add(facts, counted, Run::PlainChats, Severity::Medium, listed);
    add(facts, counted, Run::Relaxed, Severity::Medium, listed);
    add(facts, counted, Run::NoPassphrase, Severity::Info, listed);
}

/// PD-1 to PD-7, PD-17, PD-20. Everything that is a finding, in the order of
/// the dashboard.
pub(super) fn walk(facts: &Facts) -> (listed: Vec<Listed>)
    ensures
        spec_views(listed@) == spec_audit(*facts),
{
    let counted = count_rooms(facts);
    let mut listed: Vec<Listed> = Vec::new();
    add_between(facts, &counted, &mut listed);
    add_devices(facts, &counted, &mut listed);
    add_profile(facts, &counted, &mut listed);
    add_settings(facts, &counted, &mut listed);
    listed
}

} // verus!
