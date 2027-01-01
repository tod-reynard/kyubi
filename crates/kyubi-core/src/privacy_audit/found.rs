// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! That the privacy audit's walk over the lists gives exactly the lines that
//! D590's table has, row by row. Lemmas alone (component 126, PD-1 to PD-7).
#[cfg(verus_only)]
use super::order::lemma_at_the_first_holder;
#[cfg(verus_only)]
use super::places::{lemma_collect, lemma_exactly_the_places, lemma_places};
#[cfg(verus_only)]
use super::{
    Facts, FindingModel, ListedModel, SettingFacts, Severity, Shared, spec_audit, spec_bound_at,
    spec_collect, spec_common_at, spec_device_at, spec_exactly, spec_foreign, spec_foreign_holders,
    spec_holders, spec_home_network_at, spec_in_room, spec_is_found, spec_key_pool, spec_looser_at,
    spec_looser_rooms, spec_looser_rooms_of, spec_no_passphrase, spec_number, spec_pictures_at,
    spec_places, spec_plain_chats_at, spec_relaxed_at, spec_rooms_elsewhere_at, spec_same,
    spec_shared_room, spec_shared_rooms, spec_sharer, spec_so_many, spec_time_zone_at, spec_value,
};
use vstd::prelude::*;

verus! {

/// Whether a walk over the places before `upto` gives the line.
spec fn spec_given(
    at: spec_fn(int) -> Option<FindingModel>,
    severity: Severity,
    upto: int,
    line: ListedModel,
) -> bool {
    line.severity == severity && exists|p: int|
        0 <= p < upto && #[trigger] at(p) == Some(line.finding)
}

/// Whether some walk of the list gives the line.
spec fn spec_given_by_some(facts: Facts, line: ListedModel) -> bool {
    let n = facts.accounts@.len() as int;
    let devices = facts.devices@.len() as int;
    let common = |what: Shared, across: bool, severity: Severity|
        spec_given(|a: int| spec_common_at(facts, what, across, a), severity, n, line);
    let device = |severity: Severity|
        spec_given(|d: int| spec_device_at(facts, severity, d), severity, devices, line);
    ||| common(Shared::Address, true, Severity::High)
    ||| common(Shared::Name, true, Severity::High)
    ||| common(Shared::Server, true, Severity::Medium)
    ||| spec_given(|a: int| spec_rooms_elsewhere_at(facts, a), Severity::Medium, n, line)
    ||| common(Shared::Address, false, Severity::Info)
    ||| common(Shared::Name, false, Severity::Info)
    ||| common(Shared::Server, false, Severity::Info)
    ||| spec_given(|once: int| spec_shared_rooms(facts), Severity::Info, 1, line)
    ||| spec_given(|once: int| spec_key_pool(facts), Severity::Info, 1, line)
    ||| device(Severity::High)
    ||| device(Severity::Medium)
    ||| device(Severity::Info)
    ||| spec_given(|a: int| spec_time_zone_at(facts, a), Severity::High, n, line)
    ||| spec_given(|a: int| spec_pictures_at(facts, true, a), Severity::High, n, line)
    ||| spec_given(|a: int| spec_home_network_at(facts, a), Severity::High, n, line)
    ||| spec_given(|a: int| spec_pictures_at(facts, false, a), Severity::Medium, n, line)
    ||| spec_given(|a: int| spec_bound_at(facts, a), Severity::Info, n, line)
    ||| spec_given(|a: int| spec_plain_chats_at(facts, a), Severity::Medium, n, line)
    ||| spec_given(
        |s: int| spec_relaxed_at(facts, s),
        Severity::Medium,
        facts.settings@.len() as int,
        line,
    )
    ||| spec_given(|once: int| spec_no_passphrase(facts), Severity::Info, 1, line)
}

/// What a walk collects is what it gives.
proof fn lemma_collected_is_given(
    at: spec_fn(int) -> Option<FindingModel>,
    severity: Severity,
    upto: int,
    line: ListedModel,
)
    ensures
        spec_collect(at, severity, upto).contains(line) <==> spec_given(at, severity, upto, line),
{
    lemma_collect(at, severity, upto);
    let run = spec_collect(at, severity, upto);
    if run.contains(line) {
        let j = choose|j: int| 0 <= j < run.len() && run[j] == line;
    }
    if spec_given(at, severity, upto, line) {
        let p = choose|p: int| 0 <= p < upto && #[trigger] at(p) == Some(line.finding);
    }
}

/// Two lists joined hold what either holds.
broadcast proof fn lemma_joined_lists_hold(
    a: Seq<ListedModel>,
    b: Seq<ListedModel>,
    line: ListedModel,
)
    ensures
        #[trigger] (a + b).contains(line) <==> a.contains(line) || b.contains(line),
{
    if a.contains(line) {
        let j = choose|j: int| 0 <= j < a.len() && a[j] == line;
        assert((a + b)[j] == line);
    }
    if b.contains(line) {
        let j = choose|j: int| 0 <= j < b.len() && b[j] == line;
        assert((a + b)[a.len() + j] == line);
    }
}

/// The list holds what some walk of it gives.
#[verifier::spinoff_prover]
proof fn lemma_audit_holds_what_is_given(facts: Facts, line: ListedModel)
    ensures
        spec_audit(facts).contains(line) <==> spec_given_by_some(facts, line),
{
    hide(spec_collect);
    hide(spec_given);
    hide(spec_common_at);
    hide(spec_rooms_elsewhere_at);
    hide(spec_shared_rooms);
    hide(spec_key_pool);
    hide(spec_device_at);
    hide(spec_relaxed_at);
    hide(spec_pictures_at);
    hide(spec_home_network_at);
    hide(spec_bound_at);
    hide(spec_time_zone_at);
    hide(spec_plain_chats_at);
    hide(spec_no_passphrase);
    broadcast use lemma_joined_lists_hold;

    use Severity::*;
    use Shared::*;
    let n = facts.accounts@.len() as int;
    let d = facts.devices@.len() as int;
    let s = facts.settings@.len() as int;
    lemma_collected_is_given(|a: int| spec_common_at(facts, Address, true, a), High, n, line);
    lemma_collected_is_given(|a: int| spec_common_at(facts, Name, true, a), High, n, line);
    lemma_collected_is_given(|a: int| spec_common_at(facts, Server, true, a), Medium, n, line);
    lemma_collected_is_given(|a: int| spec_rooms_elsewhere_at(facts, a), Medium, n, line);
    lemma_collected_is_given(|a: int| spec_common_at(facts, Address, false, a), Info, n, line);
    lemma_collected_is_given(|a: int| spec_common_at(facts, Name, false, a), Info, n, line);
    lemma_collected_is_given(|a: int| spec_common_at(facts, Server, false, a), Info, n, line);
    lemma_collected_is_given(|once: int| spec_shared_rooms(facts), Info, 1, line);
    lemma_collected_is_given(|once: int| spec_key_pool(facts), Info, 1, line);
    lemma_collected_is_given(|x: int| spec_device_at(facts, High, x), High, d, line);
    lemma_collected_is_given(|x: int| spec_device_at(facts, Medium, x), Medium, d, line);
    lemma_collected_is_given(|x: int| spec_device_at(facts, Info, x), Info, d, line);
    lemma_collected_is_given(|a: int| spec_time_zone_at(facts, a), High, n, line);
    lemma_collected_is_given(|a: int| spec_pictures_at(facts, true, a), High, n, line);
    lemma_collected_is_given(|a: int| spec_home_network_at(facts, a), High, n, line);
    lemma_collected_is_given(|a: int| spec_pictures_at(facts, false, a), Medium, n, line);
    lemma_collected_is_given(|a: int| spec_bound_at(facts, a), Info, n, line);
    lemma_collected_is_given(|a: int| spec_plain_chats_at(facts, a), Medium, n, line);
    lemma_collected_is_given(|x: int| spec_relaxed_at(facts, x), Medium, s, line);
    lemma_collected_is_given(|once: int| spec_no_passphrase(facts), Info, 1, line);
}

/// The number of accounts of other profiles that the walk counts is the one
/// the table asks for.
pub(super) proof fn lemma_counted_elsewhere(facts: Facts, what: Shared, value: u64)
    ensures
        forall|count: int| #[trigger]
            spec_so_many(count, spec_foreign(facts, what), value) <==> count
                == spec_foreign_holders(facts, what, value),
        spec_foreign_holders(facts, what, value) >= 0,
{
    let list = spec_foreign(facts, what);
    lemma_places(spec_same(list, value), list.len() as int);
}

/// The accounts that have the value of one of them are exactly those with an
/// equal entry.
proof fn lemma_holders_by_entry(facts: Facts, what: Shared, value: u64, accounts: Seq<int>)
    requires
        accounts.len() > 0,
        0 <= accounts[0] < facts.accounts@.len(),
        spec_value(facts, what, accounts[0]) == Some(value),
    ensures
        ({
            let all = facts.accounts@.len() as int;
            let first = facts.accounts@[accounts[0]];
            (accounts == spec_holders(facts, what, value, all)) == match what {
                Shared::Address => spec_exactly(
                    accounts,
                    all,
                    |a: int| facts.accounts@[a].address == first.address,
                ),
                Shared::Name => spec_exactly(
                    accounts,
                    all,
                    |a: int| facts.accounts@[a].name == first.name,
                ),
                Shared::Server => spec_exactly(
                    accounts,
                    all,
                    |a: int| facts.accounts@[a].server == first.server,
                ),
            }
        }),
{
    let all = facts.accounts@.len() as int;
    let first = facts.accounts@[accounts[0]];
    let holds = |a: int| spec_value(facts, what, a) == Some(value);
    match what {
        Shared::Address => lemma_exactly_the_places(
            accounts,
            all,
            holds,
            |a: int| facts.accounts@[a].address == first.address,
        ),
        Shared::Name => lemma_exactly_the_places(
            accounts,
            all,
            holds,
            |a: int| facts.accounts@[a].name == first.name,
        ),
        Shared::Server => lemma_exactly_the_places(
            accounts,
            all,
            holds,
            |a: int| facts.accounts@[a].server == first.server,
        ),
    }
}

/// PD-1. What accounts have in common, by the walk and by the table.
proof fn lemma_common_found(
    facts: Facts,
    what: Shared,
    across: bool,
    severity: Severity,
    line: ListedModel,
)
    requires
        severity == match (what, across) {
            (Shared::Server, true) => Severity::Medium,
            (_, true) => Severity::High,
            _ => Severity::Info,
        },
    ensures
        spec_given(
            |a: int| spec_common_at(facts, what, across, a),
            severity,
            facts.accounts@.len() as int,
            line,
        ) <==> spec_is_found(facts, line) && line.finding is Common && line.finding->what == what
            && (line.finding->elsewhere >= 1) == across,
{
    let n = facts.accounts@.len() as int;
    let at = |a: int| spec_common_at(facts, what, across, a);
    if spec_given(at, severity, n, line) {
        let i = choose|i: int| 0 <= i < n && #[trigger] at(i) == Some(line.finding);
        let value = spec_value(facts, what, i)->0;
        lemma_at_the_first_holder(facts, what, across, i);
        lemma_counted_elsewhere(facts, what, value);
        lemma_holders_by_entry(facts, what, value, spec_holders(facts, what, value, n));
    }
    if spec_is_found(facts, line) && line.finding is Common && line.finding->what == what && (
    line.finding->elsewhere >= 1) == across {
        let accounts = line.finding->Common_accounts;
        let i = accounts[0];
        assert(accounts.contains(i));
        let value = spec_value(facts, what, i)->0;
        lemma_counted_elsewhere(facts, what, value);
        lemma_holders_by_entry(facts, what, value, accounts);
        let holds = |a: int| spec_value(facts, what, a) == Some(value);
        lemma_places(holds, i);
        let earlier = spec_places(holds, i);
        if earlier.len() > 0 {
            assert(accounts.contains(earlier[0]));
            let k = choose|k: int| 0 <= k < accounts.len() && accounts[k] == earlier[0];
        }
        assert(at(i) == Some(line.finding));
    }
}

/// PD-2. A room is shared exactly when at least two accounts are in it.
proof fn lemma_shared_by_two(facts: Facts, room: int)
    ensures
        (spec_number(facts.accounts@.len() as int, |a: int| spec_in_room(facts, room, a)) >= 2)
            == spec_shared_room(facts, room),
{
    let there = |a: int| spec_in_room(facts, room, a);
    let n = facts.accounts@.len() as int;
    lemma_places(there, n);
    let places = spec_places(there, n);
    if places.len() >= 2 {
        assert(places[0] < places[1]);
    }
    if spec_shared_room(facts, room) {
        let (a, b) = choose|a: int, b: int|
            a != b && #[trigger] spec_in_room(facts, room, a) && #[trigger] spec_in_room(
                facts,
                room,
                b,
            );
        assert(places.contains(a) && places.contains(b));
        let i = choose|i: int| 0 <= i < places.len() && places[i] == a;
        let j = choose|j: int| 0 <= j < places.len() && places[j] == b;
    }
}

/// PD-2. The rooms that accounts share, by the walk and by the table.
proof fn lemma_shared_rooms_found(facts: Facts, line: ListedModel)
    requires
        line.finding is SharedRooms,
    ensures
        (line.severity is Info && spec_shared_rooms(facts) == Some(line.finding))
            <==> spec_is_found(facts, line),
{
    let n = facts.accounts@.len() as int;
    let m = facts.rooms@.len() as int;
    let shared = |r: int| spec_shared_room(facts, r);
    let by_two = |r: int| spec_number(n, |a: int| spec_in_room(facts, r, a)) >= 2;
    assert forall|r: int| 0 <= r < m implies #[trigger] shared(r) == by_two(r) by {
        lemma_shared_by_two(facts, r);
    }
    lemma_exactly_the_places(Seq::empty(), m, shared, by_two);
    let sharer = |a: int| spec_sharer(facts, a);
    let with_another = |a: int|
        exists|r: int, b: int|
            0 <= r < facts.rooms@.len() && b != a && #[trigger] spec_in_room(facts, r, b)
                && spec_in_room(facts, r, a);
    assert forall|a: int| 0 <= a < n implies #[trigger] sharer(a) == with_another(a) by {
        if spec_sharer(facts, a) {
            let r = choose|r: int|
                0 <= r < m && spec_shared_room(facts, r) && #[trigger] spec_in_room(facts, r, a);
            let (x, y) = choose|x: int, y: int|
                x != y && #[trigger] spec_in_room(facts, r, x) && #[trigger] spec_in_room(
                    facts,
                    r,
                    y,
                );
            let b = if x == a {
                y
            } else {
                x
            };
        }
    }
    lemma_exactly_the_places(line.finding->SharedRooms_accounts, n, sharer, with_another);
    let rooms = spec_places(shared, m);
    let sharers = spec_places(sharer, n);
    if rooms.len() > 0 {
        lemma_places(shared, m);
        lemma_places(sharer, n);
        let r = rooms[0];
        let (x, y) = choose|x: int, y: int|
            x != y && #[trigger] spec_in_room(facts, r, x) && #[trigger] spec_in_room(facts, r, y);
        assert(sharer(x) && sharer(y));
        assert(sharers.contains(x) && sharers.contains(y));
        let i = choose|i: int| 0 <= i < sharers.len() && sharers[i] == x;
        let j = choose|j: int| 0 <= j < sharers.len() && sharers[j] == y;
    }
}

/// PD-2. The rooms of an account that another profile is in, by the walk and
/// by the table.
proof fn lemma_rooms_elsewhere_found(facts: Facts, line: ListedModel, account: int)
    requires
        line.finding is RoomsElsewhere,
        line.finding->RoomsElsewhere_account == account,
        0 <= account < facts.accounts@.len(),
    ensures
        (line.severity is Medium && spec_rooms_elsewhere_at(facts, account) == Some(line.finding))
            <==> spec_is_found(facts, line),
{
    lemma_exactly_the_places(
        Seq::empty(),
        facts.rooms@.len() as int,
        |room: int| facts.rooms@[room].elsewhere && spec_in_room(facts, room, account),
        |r: int| spec_in_room(facts, r, account) && facts.rooms@[r].elsewhere,
    );
}

/// How many rooms each account has with a looser value, in the terms of the
/// table.
spec fn spec_rooms_by_account(setting: SettingFacts, all: int) -> Seq<int> {
    Seq::new(
        all as nat,
        |a: int|
            if a < setting.accounts@.len() {
                setting.accounts@[a].rooms as int
            } else {
                0
            },
    )
}

/// PD-5. The sum that the walk makes is that of the table, and is more than
/// zero exactly when some account has such a room.
proof fn lemma_sum_of_rooms(setting: SettingFacts, all: int)
    requires
        0 <= all,
    ensures
        spec_looser_rooms_of(setting, all) == spec_rooms_by_account(setting, all).fold_left(
            0int,
            |before: int, more: int| before + more,
        ),
        (spec_looser_rooms_of(setting, all) > 0) == (spec_places(
            |a: int| spec_looser_rooms(setting, a) > 0,
            all,
        ).len() > 0),
        spec_looser_rooms_of(setting, all) >= 0,
    decreases all,
{
    if all > 0 {
        lemma_sum_of_rooms(setting, all - 1);
        assert(spec_rooms_by_account(setting, all).drop_last() =~= spec_rooms_by_account(
            setting,
            all - 1,
        ));
    }
}

/// PD-5. A setting that is less safe than its default, by the walk and by the
/// table.
proof fn lemma_relaxed_found(facts: Facts, line: ListedModel, setting: int)
    requires
        line.finding is Relaxed,
        line.finding->setting == setting,
        0 <= setting < facts.settings@.len(),
    ensures
        (line.severity is Medium && spec_relaxed_at(facts, setting) == Some(line.finding))
            <==> spec_is_found(facts, line),
{
    let one = facts.settings@[setting];
    let n = facts.accounts@.len() as int;
    lemma_sum_of_rooms(one, n);
    lemma_exactly_the_places(
        line.finding->Relaxed_accounts,
        n,
        |a: int| spec_looser_at(one, a),
        |a: int| a >= one.accounts@.len() || one.accounts@[a].looser,
    );
    lemma_exactly_the_places(
        line.finding->room_accounts,
        n,
        |a: int| spec_looser_rooms(one, a) > 0,
        |a: int| a < one.accounts@.len() && one.accounts@[a].rooms >= 1,
    );
}

/// PD-1 to PD-6, PD-17, PD-20. The list holds exactly the lines of the table.
pub(super) proof fn lemma_audit_holds_what_is_found(facts: Facts, line: ListedModel)
    ensures
        spec_audit(facts).contains(line) <==> spec_is_found(facts, line),
{
    use Severity::*;
    use Shared::*;
    lemma_audit_holds_what_is_given(facts, line);
    let n = facts.accounts@.len() as int;
    lemma_common_found(facts, Address, true, High, line);
    lemma_common_found(facts, Name, true, High, line);
    lemma_common_found(facts, Server, true, Medium, line);
    lemma_common_found(facts, Address, false, Info, line);
    lemma_common_found(facts, Name, false, Info, line);
    lemma_common_found(facts, Server, false, Info, line);
    // Each arm names its walk at the place the line is about.
    match line.finding {
        FindingModel::Common { .. } => {},
        FindingModel::SharedRooms { .. } => {
            lemma_shared_rooms_found(facts, line);
            let at = |once: int| spec_shared_rooms(facts);
        },
        FindingModel::KeyPool { accounts } => {
            let on = |a: int| facts.accounts@[a].pool;
            lemma_exactly_the_places(accounts, n, on, on);
            let at = |once: int| spec_key_pool(facts);
            assert(at(0) == spec_key_pool(facts));
        },
        FindingModel::RoomsElsewhere { account, .. } => {
            if 0 <= account < n {
                lemma_rooms_elsewhere_found(facts, line, account);
            }
            let at = |a: int| spec_rooms_elsewhere_at(facts, a);
            assert(at(account) == spec_rooms_elsewhere_at(facts, account));
        },
        FindingModel::Device { device, .. } => {
            let high = |d: int| spec_device_at(facts, High, d);
            let medium = |d: int| spec_device_at(facts, Medium, d);
            let info = |d: int| spec_device_at(facts, Info, d);
            assert(high(device) == spec_device_at(facts, High, device));
            assert(medium(device) == spec_device_at(facts, Medium, device));
            assert(info(device) == spec_device_at(facts, Info, device));
        },
        FindingModel::TimeZone { account } => {
            let at = |a: int| spec_time_zone_at(facts, a);
            assert(at(account) == spec_time_zone_at(facts, account));
        },
        FindingModel::Bound { account, .. } => {
            let at = |a: int| spec_bound_at(facts, a);
            assert(at(account) == spec_bound_at(facts, account));
        },
        FindingModel::PlainChats { account, .. } => {
            let at = |a: int| spec_plain_chats_at(facts, a);
            assert(at(account) == spec_plain_chats_at(facts, account));
        },
        FindingModel::Pictures { account, .. } => {
            let placed = |a: int| spec_pictures_at(facts, true, a);
            let others = |a: int| spec_pictures_at(facts, false, a);
            assert(placed(account) == spec_pictures_at(facts, true, account));
            assert(others(account) == spec_pictures_at(facts, false, account));
        },
        FindingModel::HomeNetwork { account, .. } => {
            let at = |a: int| spec_home_network_at(facts, a);
            assert(at(account) == spec_home_network_at(facts, account));
        },
        FindingModel::Relaxed { setting, .. } => {
            if 0 <= setting < facts.settings@.len() {
                lemma_relaxed_found(facts, line, setting);
            }
            let at = |s: int| spec_relaxed_at(facts, s);
            assert(at(setting) == spec_relaxed_at(facts, setting));
        },
        FindingModel::NoPassphrase => {
            let at = |once: int| spec_no_passphrase(facts);
            assert(at(0) == spec_no_passphrase(facts));
        },
    }
}

} // verus!
