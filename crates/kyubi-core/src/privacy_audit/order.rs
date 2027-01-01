// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! That the privacy audit's list is in order: each of its runs is, and each
//! stands behind the one before it. Lemmas alone (component 126, PD-7).
#[cfg(verus_only)]
use super::places::{lemma_collect, lemma_places};
#[cfg(verus_only)]
use super::{
    Facts, FindingModel, ListedModel, Severity, Shared, spec_audit, spec_before, spec_between,
    spec_bound_at, spec_collect, spec_common_at, spec_device_at, spec_devices, spec_holders,
    spec_home_network_at, spec_input_place, spec_key_pool, spec_no_passphrase, spec_pictures_at,
    spec_places, spec_plain_chats_at, spec_profile, spec_relaxed_at, spec_rooms_elsewhere_at,
    spec_row, spec_section, spec_section_place, spec_settings, spec_shared_rooms,
    spec_time_zone_at, spec_value, spec_weight,
};
use vstd::prelude::*;

verus! {

/// Where a run of the list stands: by section, severity and row, as one
/// number.
spec fn spec_run_key(section: int, severity: Severity, row: int) -> int {
    section * 1000 - spec_weight(severity) * 100 + row
}

/// Where a line stands, as the number of its run.
spec fn spec_line_key(line: ListedModel) -> int {
    spec_run_key(
        spec_section_place(spec_section(line.finding)),
        line.severity,
        spec_row(line.finding),
    )
}

/// Whether every line stands before every later one.
pub(super) open spec fn spec_ordered(list: Seq<ListedModel>) -> bool {
    forall|j: int, k: int|
        0 <= j < k < list.len() ==> spec_before(#[trigger] list[j], #[trigger] list[k])
}

/// Whether the list is one run: every line has this section, severity and
/// row.
spec fn spec_one_run(list: Seq<ListedModel>, section: int, severity: Severity, row: int) -> bool {
    forall|j: int|
        0 <= j < list.len() ==> {
            let line = #[trigger] list[j];
            spec_section_place(spec_section(line.finding)) == section && line.severity == severity
                && spec_row(line.finding) == row
        }
}

/// Whether no line stands behind the run with this number.
spec fn spec_up_to(list: Seq<ListedModel>, key: int) -> bool {
    forall|j: int| 0 <= j < list.len() ==> spec_line_key(#[trigger] list[j]) <= key
}

/// An ordered run behind an ordered list of earlier runs makes an ordered
/// list.
proof fn lemma_next_run(
    list: Seq<ListedModel>,
    run: Seq<ListedModel>,
    key: int,
    section: int,
    severity: Severity,
    row: int,
)
    requires
        spec_ordered(list),
        spec_up_to(list, key),
        spec_ordered(run),
        spec_one_run(run, section, severity, row),
        key < spec_run_key(section, severity, row),
    ensures
        spec_ordered(list + run),
        spec_up_to(list + run, spec_run_key(section, severity, row)),
{
    let both = list + run;
    assert forall|j: int| 0 <= j < both.len() implies spec_line_key(#[trigger] both[j])
        <= spec_run_key(section, severity, row) by {
        if j < list.len() {
            assert(both[j] == list[j]);
        } else {
            assert(both[j] == run[j - list.len()]);
        }
    }
    assert forall|j: int, k: int| 0 <= j < k < both.len() implies spec_before(
        #[trigger] both[j],
        #[trigger] both[k],
    ) by {
        if k < list.len() {
            assert(both[j] == list[j] && both[k] == list[k]);
        } else if j >= list.len() {
            assert(both[j] == run[j - list.len()] && both[k] == run[k - list.len()]);
        } else {
            assert(both[j] == list[j] && both[k] == run[k - list.len()]);
            assert(spec_line_key(list[j]) <= key);
            assert(spec_line_key(run[k - list.len()]) == spec_run_key(section, severity, row));
        }
    }
}

/// The findings of a walk are an ordered run when each is about its place and
/// all are of one section and row.
proof fn lemma_collected_run(
    at: spec_fn(int) -> Option<FindingModel>,
    severity: Severity,
    upto: int,
    section: int,
    row: int,
)
    requires
        forall|p: int|
            0 <= p < upto && (#[trigger] at(p)) is Some ==> spec_input_place(at(p)->0) == p
                && spec_section_place(spec_section(at(p)->0)) == section && spec_row(at(p)->0)
                == row,
    ensures
        spec_ordered(spec_collect(at, severity, upto)),
        spec_one_run(spec_collect(at, severity, upto), section, severity, row),
{
    lemma_collect(at, severity, upto);
    let run = spec_collect(at, severity, upto);
    assert forall|j: int| 0 <= j < run.len() implies {
        let line = #[trigger] run[j];
        spec_section_place(spec_section(line.finding)) == section && line.severity == severity
            && spec_row(line.finding) == row
    } by {
        let p = choose|p: int| 0 <= p < upto && #[trigger] at(p) == Some(run[j].finding);
        assert(at(p) is Some);
    }
}

/// A finding of what accounts have in common stands at the first of them.
pub(super) proof fn lemma_at_the_first_holder(
    facts: Facts,
    what: Shared,
    across: bool,
    account: int,
)
    requires
        0 <= account < facts.accounts@.len(),
        spec_common_at(facts, what, across, account) is Some,
    ensures
        ({
            let value = spec_value(facts, what, account)->0;
            let holders = spec_holders(facts, what, value, facts.accounts@.len() as int);
            holders.len() > 0 && holders[0] == account
        }),
{
    let value = spec_value(facts, what, account)->0;
    let holds = |a: int| spec_value(facts, what, a) == Some(value);
    let all = facts.accounts@.len() as int;
    lemma_places(holds, all);
    lemma_places(holds, account);
    let holders = spec_places(holds, all);
    assert(holders.contains(account));
    if holders[0] < account {
        assert(holds(holders[0]));
        assert(spec_places(holds, account).contains(holders[0]));
    }
    let k = choose|k: int| 0 <= k < holders.len() && holders[k] == account;
    if k > 0 {
        assert(holders[0] < holders[k]);
    }
}

/// What accounts have in common is an ordered run.
proof fn lemma_common_run(facts: Facts, what: Shared, across: bool, severity: Severity)
    ensures
        ({
            let run = spec_collect(
                |a: int| spec_common_at(facts, what, across, a),
                severity,
                facts.accounts@.len() as int,
            );
            spec_ordered(run) && spec_one_run(
                run,
                1,
                severity,
                match what {
                    Shared::Address => 1,
                    Shared::Name => 2,
                    Shared::Server => 3,
                },
            )
        }),
{
    let at = |a: int| spec_common_at(facts, what, across, a);
    let all = facts.accounts@.len() as int;
    let row = match what {
        Shared::Address => 1,
        Shared::Name => 2,
        Shared::Server => 3,
    };
    assert forall|p: int| 0 <= p < all && (#[trigger] at(p)) is Some implies spec_input_place(
        at(p)->0,
    ) == p && spec_section_place(spec_section(at(p)->0)) == 1 && spec_row(at(p)->0) == row by {
        lemma_at_the_first_holder(facts, what, across, p);
    }
    lemma_collected_run(at, severity, all, 1, row);
}

/// What links accounts is in order, and in the first section.
proof fn lemma_between_in_order(facts: Facts)
    ensures
        spec_ordered(spec_between(facts)),
        spec_up_to(spec_between(facts), spec_run_key(1, Severity::Info, 11)),
{
    use Severity::*;
    use Shared::*;
    let n = facts.accounts@.len() as int;
    let common = |what: Shared, across: bool, severity: Severity|
        spec_collect(|a: int| spec_common_at(facts, what, across, a), severity, n);
    lemma_common_run(facts, Address, true, High);
    lemma_common_run(facts, Name, true, High);
    lemma_common_run(facts, Server, true, Medium);
    lemma_common_run(facts, Address, false, Info);
    lemma_common_run(facts, Name, false, Info);
    lemma_common_run(facts, Server, false, Info);
    let elsewhere = |a: int| spec_rooms_elsewhere_at(facts, a);
    lemma_collected_run(elsewhere, Medium, n, 1, 4);
    let shared = |once: int| spec_shared_rooms(facts);
    lemma_collected_run(shared, Info, 1, 1, 4);
    let pool = |once: int| spec_key_pool(facts);
    lemma_collected_run(pool, Info, 1, 1, 11);
    let list = common(Address, true, High);
    lemma_next_run(Seq::empty(), list, 0, 1, High, 1);
    assert(Seq::empty() + list =~= list);
    lemma_next_run(list, common(Name, true, High), spec_run_key(1, High, 1), 1, High, 2);
    let list = list + common(Name, true, High);
    lemma_next_run(list, common(Server, true, Medium), spec_run_key(1, High, 2), 1, Medium, 3);
    let list = list + common(Server, true, Medium);
    let run = spec_collect(elsewhere, Medium, n);
    lemma_next_run(list, run, spec_run_key(1, Medium, 3), 1, Medium, 4);
    let list = list + run;
    lemma_next_run(list, common(Address, false, Info), spec_run_key(1, Medium, 4), 1, Info, 1);
    let list = list + common(Address, false, Info);
    lemma_next_run(list, common(Name, false, Info), spec_run_key(1, Info, 1), 1, Info, 2);
    let list = list + common(Name, false, Info);
    lemma_next_run(list, common(Server, false, Info), spec_run_key(1, Info, 2), 1, Info, 3);
    let list = list + common(Server, false, Info);
    let run = spec_collect(shared, Info, 1);
    lemma_next_run(list, run, spec_run_key(1, Info, 3), 1, Info, 4);
    let list = list + run;
    lemma_next_run(list, spec_collect(pool, Info, 1), spec_run_key(1, Info, 4), 1, Info, 11);
}

/// PD-7. The whole list is in order.
pub(super) proof fn lemma_audit_in_order(facts: Facts)
    ensures
        spec_ordered(spec_audit(facts)),
{
    use Severity::*;
    let n = facts.accounts@.len() as int;
    lemma_between_in_order(facts);
    let list = spec_between(facts);
    let count = facts.devices@.len() as int;
    let devices = |severity: Severity|
        spec_collect(|d: int| spec_device_at(facts, severity, d), severity, count);
    lemma_collected_run(|d: int| spec_device_at(facts, High, d), High, count, 2, 5);
    lemma_next_run(list, devices(High), spec_run_key(1, Info, 11), 2, High, 5);
    let list = list + devices(High);
    lemma_collected_run(|d: int| spec_device_at(facts, Medium, d), Medium, count, 2, 5);
    lemma_next_run(list, devices(Medium), spec_run_key(2, High, 5), 2, Medium, 5);
    let list = list + devices(Medium);
    lemma_collected_run(|d: int| spec_device_at(facts, Info, d), Info, count, 2, 5);
    lemma_next_run(list, devices(Info), spec_run_key(2, Medium, 5), 2, Info, 5);
    let list = list + devices(Info);
    let zones = |a: int| spec_time_zone_at(facts, a);
    lemma_collected_run(zones, High, n, 3, 6);
    let zones = spec_collect(zones, High, n);
    lemma_next_run(list, zones, spec_run_key(2, Info, 5), 3, High, 6);
    let list = list + zones;
    let placed = |a: int| spec_pictures_at(facts, true, a);
    lemma_collected_run(placed, High, n, 3, 7);
    let placed = spec_collect(placed, High, n);
    lemma_next_run(list, placed, spec_run_key(3, High, 6), 3, High, 7);
    let list = list + placed;
    let homes = |a: int| spec_home_network_at(facts, a);
    lemma_collected_run(homes, High, n, 3, 12);
    let homes = spec_collect(homes, High, n);
    lemma_next_run(list, homes, spec_run_key(3, High, 7), 3, High, 12);
    let list = list + homes;
    let pictures = |a: int| spec_pictures_at(facts, false, a);
    lemma_collected_run(pictures, Medium, n, 3, 7);
    let pictures = spec_collect(pictures, Medium, n);
    lemma_next_run(list, pictures, spec_run_key(3, High, 12), 3, Medium, 7);
    let list = list + pictures;
    let bound = |a: int| spec_bound_at(facts, a);
    lemma_collected_run(bound, Info, n, 3, 8);
    let bound = spec_collect(bound, Info, n);
    lemma_next_run(list, bound, spec_run_key(3, Medium, 7), 3, Info, 8);
    let list = list + bound;
    let chats = |a: int| spec_plain_chats_at(facts, a);
    lemma_collected_run(chats, Medium, n, 4, 9);
    let chats = spec_collect(chats, Medium, n);
    lemma_next_run(list, chats, spec_run_key(3, Info, 8), 4, Medium, 9);
    let list = list + chats;
    let relaxed = |s: int| spec_relaxed_at(facts, s);
    let count = facts.settings@.len() as int;
    lemma_collected_run(relaxed, Medium, count, 4, 10);
    let relaxed = spec_collect(relaxed, Medium, count);
    lemma_next_run(list, relaxed, spec_run_key(4, Medium, 9), 4, Medium, 10);
    let list = list + relaxed;
    let open = |once: int| spec_no_passphrase(facts);
    lemma_collected_run(open, Info, 1, 4, 13);
    let open = spec_collect(open, Info, 1);
    lemma_next_run(list, open, spec_run_key(4, Medium, 10), 4, Info, 13);
    let list = list + open;
    assert(spec_devices(facts) =~= devices(High) + devices(Medium) + devices(Info));
    assert(spec_profile(facts) =~= zones + placed + homes + pictures + bound);
    assert(spec_settings(facts) =~= chats + relaxed + open);
    assert(spec_audit(facts) =~= list);
}

} // verus!
