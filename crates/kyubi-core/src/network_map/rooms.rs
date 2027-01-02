// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Active-account indexing and room/space observation aggregation for
//! `kyubi-core::network_map` (component 183, NM-1, NM-2, NM-5, NM-6).
#![expect(
    clippy::semicolon_if_nothing_returned,
    reason = "a `proof` block that ends a unit function or branch is an expression to clippy, and verusfmt puts the semicolon clippy asks for on a line of its own"
)]
use super::sort::{
    Pair, binary_search_u64, clone_u64_slice, extract_seconds_for_first, sort_dedup_pairs,
    sort_dedup_u64,
};
#[cfg(verus_only)]
use super::sort::{lemma_push_contains, spec_pairs_sorted};
use super::{AccountObs, Filter, FilterModel, RoomObs, RoomObsModel};
#[cfg(verus_only)]
use super::{
    spec_account_has_user, spec_account_observes_room, spec_active_room, spec_emitted_account,
    spec_emitted_room_or_space, spec_emitted_space, spec_is_active_account, spec_is_merged_space,
    spec_is_own_user, spec_room_max_members, spec_room_max_msgs, spec_room_max_span_days,
    spec_rooms_model, spec_space_allows_sender, spec_strictly_ascending_u64,
};
use vstd::prelude::*;

verus! {

/// Precomputed sorted indices over `active_accounts` and `filter`.
pub(super) struct ActiveIndex {
    /// Sorted deduplicated active account IDs.
    pub active_ids: Vec<u64>,
    /// Sorted deduplicated own `user_id`s across active accounts.
    pub own_user_ids: Vec<u64>,
    /// Sorted deduplicated `(user_id, account)` bindings.
    pub user_to_accts: Vec<Pair>,
    /// Sorted deduplicated emitted `Account` node IDs under `filter`.
    pub emitted_accounts: Vec<u64>,
}

/// Complete specification of [`ActiveIndex`].
pub(super) open spec fn spec_active_index_ok(
    accounts: Seq<AccountObs>,
    filter: FilterModel,
    idx: ActiveIndex,
) -> bool {
    &&& spec_strictly_ascending_u64(idx.active_ids@)
    &&& (forall|a: u64|
        #![trigger idx.active_ids@.contains(a)]
        #![trigger spec_is_active_account(accounts, a)]
        idx.active_ids@.contains(a) <==> spec_is_active_account(accounts, a))
    &&& spec_strictly_ascending_u64(idx.own_user_ids@)
    &&& (forall|u: u64|
        #![trigger idx.own_user_ids@.contains(u)]
        #![trigger spec_is_own_user(accounts, u)]
        idx.own_user_ids@.contains(u) <==> spec_is_own_user(accounts, u))
    &&& spec_pairs_sorted(idx.user_to_accts@)
    &&& (forall|a: u64, u: u64|
        #![trigger idx.user_to_accts@.contains(Pair { first: u, second: a })]
        #![trigger spec_account_has_user(accounts, a, u)]
        idx.user_to_accts@.contains(Pair { first: u, second: a }) <==> spec_account_has_user(
            accounts,
            a,
            u,
        ))
    &&& spec_strictly_ascending_u64(idx.emitted_accounts@)
    &&& (forall|a: u64|
        #![trigger idx.emitted_accounts@.contains(a)]
        #![trigger spec_emitted_account(accounts, filter, a)]
        idx.emitted_accounts@.contains(a) <==> spec_emitted_account(accounts, filter, a))
}

/// Builds sorted lookup tables over `active_accounts`.
pub(super) fn build_active_index(active_accounts: &[AccountObs], filter: &Filter) -> (idx:
    ActiveIndex)
    ensures
        spec_active_index_ok(active_accounts@, filter@, idx),
{
    let mut raw_accts: Vec<u64> = Vec::new();
    let mut raw_users: Vec<u64> = Vec::new();
    let mut raw_pairs: Vec<Pair> = Vec::new();
    let mut i: usize = 0;
    while i < active_accounts.len()
        invariant
            i <= active_accounts@.len(),
            forall|a: u64|
                #![trigger raw_accts@.contains(a)]
                raw_accts@.contains(a) <==> exists|k: int|
                    0 <= k < i && (#[trigger] active_accounts@[k]).account == a,
            forall|u: u64|
                #![trigger raw_users@.contains(u)]
                raw_users@.contains(u) <==> exists|k: int|
                    0 <= k < i && (#[trigger] active_accounts@[k]).user_id == u,
            forall|p: Pair|
                #![trigger raw_pairs@.contains(p)]
                raw_pairs@.contains(p) <==> exists|k: int|
                    0 <= k < i && (#[trigger] active_accounts@[k]).user_id == p.first
                        && active_accounts@[k].account == p.second,
        decreases active_accounts@.len() - i,
    {
        let obs = active_accounts[i];
        let pair = Pair { first: obs.user_id, second: obs.account };
        let ghost prev_accts = raw_accts@;
        let ghost prev_users = raw_users@;
        let ghost prev_pairs = raw_pairs@;
        raw_accts.push(obs.account);
        raw_users.push(obs.user_id);
        raw_pairs.push(pair);
        proof {
            lemma_push_contains(prev_accts, obs.account);
            lemma_push_contains(prev_users, obs.user_id);
            lemma_push_contains(prev_pairs, pair);
            assert forall|a: u64|
                #![trigger raw_accts@.contains(a)]
                raw_accts@.contains(a) <==> exists|k: int|
                    0 <= k < i + 1 && (#[trigger] active_accounts@[k]).account == a by {
                if raw_accts@.contains(a) {
                    if prev_accts.contains(a) {
                        let k = choose|k: int|
                            0 <= k < i && (#[trigger] active_accounts@[k]).account == a;
                        assert(0 <= k < i + 1);
                    } else {
                        assert(active_accounts@[i as int].account == a);
                    }
                }
                if exists|k: int| 0 <= k < i + 1 && (#[trigger] active_accounts@[k]).account == a {
                    let k = choose|k: int|
                        0 <= k < i + 1 && (#[trigger] active_accounts@[k]).account == a;
                    if k < i as int {
                        assert(prev_accts.contains(a));
                    } else {
                        assert(a == obs.account);
                    }
                }
            }
            assert forall|u: u64|
                #![trigger raw_users@.contains(u)]
                raw_users@.contains(u) <==> exists|k: int|
                    0 <= k < i + 1 && (#[trigger] active_accounts@[k]).user_id == u by {
                if raw_users@.contains(u) {
                    if prev_users.contains(u) {
                        let k = choose|k: int|
                            0 <= k < i && (#[trigger] active_accounts@[k]).user_id == u;
                        assert(0 <= k < i + 1);
                    } else {
                        assert(active_accounts@[i as int].user_id == u);
                    }
                }
                if exists|k: int| 0 <= k < i + 1 && (#[trigger] active_accounts@[k]).user_id == u {
                    let k = choose|k: int|
                        0 <= k < i + 1 && (#[trigger] active_accounts@[k]).user_id == u;
                    if k < i as int {
                        assert(prev_users.contains(u));
                    } else {
                        assert(u == obs.user_id);
                    }
                }
            }
            assert forall|p: Pair|
                #![trigger raw_pairs@.contains(p)]
                raw_pairs@.contains(p) <==> exists|k: int|
                    0 <= k < i + 1 && (#[trigger] active_accounts@[k]).user_id == p.first
                        && active_accounts@[k].account == p.second by {
                if raw_pairs@.contains(p) {
                    if prev_pairs.contains(p) {
                        let k = choose|k: int|
                            0 <= k < i && (#[trigger] active_accounts@[k]).user_id == p.first
                                && active_accounts@[k].account == p.second;
                        assert(0 <= k < i + 1);
                    } else {
                        assert(active_accounts@[i as int].user_id == p.first
                            && active_accounts@[i as int].account == p.second);
                    }
                }
                if exists|k: int|
                    0 <= k < i + 1 && (#[trigger] active_accounts@[k]).user_id == p.first
                        && active_accounts@[k].account == p.second {
                    let k = choose|k: int|
                        0 <= k < i + 1 && (#[trigger] active_accounts@[k]).user_id == p.first
                            && active_accounts@[k].account == p.second;
                    if k < i as int {
                        assert(prev_pairs.contains(p));
                    } else {
                        assert(p == pair);
                    }
                }
            }
        }
        i += 1;
    }

    let active_ids = sort_dedup_u64(&raw_accts);
    let own_user_ids = sort_dedup_u64(&raw_users);
    let user_to_accts = sort_dedup_pairs(&raw_pairs);
    let emitted_accounts = if let Some(a) = filter.account {
        let mut one: Vec<u64> = Vec::new();
        if binary_search_u64(&active_ids, a).is_some() {
            one.push(a);
            proof {
                assert(one@[0] == a);
            }
        }
        one
    } else {
        clone_u64_slice(&active_ids)
    };
    proof {
        assert forall|a: u64|
            #![trigger emitted_accounts@.contains(a)]
            #![trigger spec_emitted_account(active_accounts@, filter@, a)]
            emitted_accounts@.contains(a) <==> spec_emitted_account(
                active_accounts@,
                filter@,
                a,
            ) by {
            if let Some(fa) = filter.account {
                if emitted_accounts@.contains(a) {
                    let k = choose|k: int|
                        0 <= k < emitted_accounts@.len() && emitted_accounts@[k] == a;
                    assert(k == 0);
                    assert(a == fa);
                    assert(active_ids@.contains(fa));
                }
                if spec_emitted_account(active_accounts@, filter@, a) {
                    assert(a == fa);
                    assert(active_ids@.contains(fa));
                    assert(emitted_accounts@[0] == a);
                }
            }
        }
    }
    ActiveIndex { active_ids, own_user_ids, user_to_accts, emitted_accounts }
}

/// Checks whether `acct` is active using `idx`.
pub(super) fn is_active_account(
    Ghost(accounts): Ghost<Seq<AccountObs>>,
    Ghost(filter): Ghost<FilterModel>,
    idx: &ActiveIndex,
    acct: u64,
) -> (res: bool)
    requires
        spec_active_index_ok(accounts, filter, *idx),
    ensures
        res == spec_is_active_account(accounts, acct),
{
    binary_search_u64(&idx.active_ids, acct).is_some()
}

/// Checks whether `uid` is an own active account's `user_id` using `idx`.
pub(super) fn is_own_user(
    Ghost(accounts): Ghost<Seq<AccountObs>>,
    Ghost(filter): Ghost<FilterModel>,
    idx: &ActiveIndex,
    uid: u64,
) -> (res: bool)
    requires
        spec_active_index_ok(accounts, filter, *idx),
    ensures
        res == spec_is_own_user(accounts, uid),
{
    binary_search_u64(&idx.own_user_ids, uid).is_some()
}

/// Whether `sender_level` satisfies an optional minimum `child_level`.
pub(super) open spec fn spec_min_allows(min_level: Option<i64>, sender_level: i64) -> bool {
    match min_level {
        None => false,
        Some(m) => sender_level >= m,
    }
}

/// Copyable scalar accumulators for one active room during aggregation.
#[derive(Clone, Copy, PartialEq, Eq)]
struct RoomMetrics {
    is_space: bool,
    members: u64,
    msgs_in_window: u64,
    max_span_days: u64,
    min_child_level: Option<i64>,
}

/// Aggregated state for one active room or space.
pub(super) struct RoomAgg {
    pub room: u64,
    pub is_space: bool,
    pub members: u64,
    pub msgs_in_window: u64,
    pub max_span_days: u64,
    pub min_child_level: Option<i64>,
    pub seen_by: Vec<u64>,
    pub emitted: bool,
}

/// Complete specification of the sorted [`RoomAgg`] table.
pub(super) open spec fn spec_room_aggs_ok(
    accounts: Seq<AccountObs>,
    rm: Seq<RoomObsModel>,
    filter: FilterModel,
    aggs: Seq<RoomAgg>,
) -> bool {
    &&& (forall|i: int, j: int|
        #![trigger aggs[i], aggs[j]]
        0 <= i < j < aggs.len() ==> aggs[i].room < aggs[j].room)
    &&& (forall|r: u64|
        #![trigger spec_active_room(accounts, rm, r)]
        spec_active_room(accounts, rm, r) <==> exists|i: int|
            0 <= i < aggs.len() && (#[trigger] aggs[i]).room == r)
    &&& (forall|i: int|
        0 <= i < aggs.len() ==> {
            let a = #[trigger] aggs[i];
            &&& spec_active_room(accounts, rm, a.room)
            &&& a.is_space == spec_is_merged_space(accounts, rm, a.room)
            &&& a.members == spec_room_max_members(accounts, rm, a.room)
            &&& a.msgs_in_window == spec_room_max_msgs(accounts, rm, a.room)
            &&& a.max_span_days == spec_room_max_span_days(accounts, rm, a.room)
            &&& (forall|sl: i64|
                #![trigger spec_min_allows(a.min_child_level, sl)]
                #![trigger spec_space_allows_sender(accounts, rm, a.room, sl)]
                spec_min_allows(a.min_child_level, sl) <==> spec_space_allows_sender(
                    accounts,
                    rm,
                    a.room,
                    sl,
                ))
            &&& spec_strictly_ascending_u64(a.seen_by@)
            &&& (forall|acct: u64|
                #![trigger a.seen_by@.contains(acct)]
                #![trigger spec_account_observes_room(accounts, rm, acct, a.room)]
                a.seen_by@.contains(acct) <==> spec_account_observes_room(
                    accounts,
                    rm,
                    acct,
                    a.room,
                ))
            &&& a.emitted == spec_emitted_room_or_space(accounts, rm, filter, a.room)
        })
}

/// Collects sorted deduplicated active room IDs and `(room, account)` pairs.
fn collect_active_rooms_and_pairs(
    Ghost(accounts): Ghost<Seq<AccountObs>>,
    Ghost(filter): Ghost<FilterModel>,
    idx: &ActiveIndex,
    rooms: &[RoomObs],
) -> (res: (Vec<u64>, Vec<Pair>))
    requires
        spec_active_index_ok(accounts, filter, *idx),
    ensures
        spec_strictly_ascending_u64(res.0@),
        forall|r: u64|
            #![trigger res.0@.contains(r)]
            #![trigger spec_active_room(accounts, spec_rooms_model(rooms@), r)]
            res.0@.contains(r) <==> spec_active_room(accounts, spec_rooms_model(rooms@), r),
        spec_pairs_sorted(res.1@),
        forall|r: u64, a: u64|
            #![trigger res.1@.contains(Pair { first: r, second: a })]
            #![trigger spec_account_observes_room(accounts, spec_rooms_model(rooms@), a, r)]
            res.1@.contains(Pair { first: r, second: a }) <==> spec_account_observes_room(
                accounts,
                spec_rooms_model(rooms@),
                a,
                r,
            ),
{
    let ghost rm = spec_rooms_model(rooms@);
    let mut raw_rooms: Vec<u64> = Vec::new();
    let mut raw_pairs: Vec<Pair> = Vec::new();
    let mut k: usize = 0;
    while k < rooms.len()
        invariant
            k <= rooms@.len(),
            rm == spec_rooms_model(rooms@),
            spec_active_index_ok(accounts, filter, *idx),
            forall|r: u64|
                #![trigger raw_rooms@.contains(r)]
                raw_rooms@.contains(r) <==> exists|i: int|
                    0 <= i < k && spec_is_active_account(accounts, (#[trigger] rm[i]).account)
                        && rm[i].room == r,
            forall|p: Pair|
                #![trigger raw_pairs@.contains(p)]
                raw_pairs@.contains(p) <==> (spec_is_active_account(accounts, p.second) && exists|
                    i: int,
                |
                    0 <= i < k && (#[trigger] rm[i]).account == p.second && rm[i].room == p.first),
        decreases rooms@.len() - k,
    {
        let acct = rooms[k].account;
        let room = rooms[k].room;
        if is_active_account(Ghost(accounts), Ghost(filter), idx, acct) {
            let pair = Pair { first: room, second: acct };
            let ghost prev_rooms = raw_rooms@;
            let ghost prev_pairs = raw_pairs@;
            raw_rooms.push(room);
            raw_pairs.push(pair);
            proof {
                assert(rm[k as int] == rooms@[k as int]@);
                lemma_push_contains(prev_rooms, room);
                lemma_push_contains(prev_pairs, pair);
                assert forall|r: u64|
                    #![trigger raw_rooms@.contains(r)]
                    raw_rooms@.contains(r) <==> exists|i: int|
                        0 <= i < k + 1 && spec_is_active_account(
                            accounts,
                            (#[trigger] rm[i]).account,
                        ) && rm[i].room == r by {
                    if raw_rooms@.contains(r) {
                        if prev_rooms.contains(r) {
                            let i = choose|i: int|
                                0 <= i < k && spec_is_active_account(
                                    accounts,
                                    (#[trigger] rm[i]).account,
                                ) && rm[i].room == r;
                            assert(0 <= i < k + 1);
                        } else {
                            assert(rm[k as int].room == r);
                        }
                    }
                    if exists|i: int|
                        0 <= i < k + 1 && spec_is_active_account(
                            accounts,
                            (#[trigger] rm[i]).account,
                        ) && rm[i].room == r {
                        let i = choose|i: int|
                            0 <= i < k + 1 && spec_is_active_account(
                                accounts,
                                (#[trigger] rm[i]).account,
                            ) && rm[i].room == r;
                        if i < k as int {
                            assert(prev_rooms.contains(r));
                        } else {
                            assert(r == room);
                        }
                    }
                }
                assert forall|p: Pair|
                    #![trigger raw_pairs@.contains(p)]
                    raw_pairs@.contains(p) <==> (spec_is_active_account(accounts, p.second)
                        && exists|i: int|
                        0 <= i < k + 1 && (#[trigger] rm[i]).account == p.second && rm[i].room
                            == p.first) by {
                    if raw_pairs@.contains(p) {
                        if prev_pairs.contains(p) {
                            let i = choose|i: int|
                                0 <= i < k && (#[trigger] rm[i]).account == p.second && rm[i].room
                                    == p.first;
                            assert(0 <= i < k + 1);
                        } else {
                            assert(p == pair);
                            assert(rm[k as int].account == p.second && rm[k as int].room
                                == p.first);
                        }
                    }
                    if spec_is_active_account(accounts, p.second) && exists|i: int|
                        0 <= i < k + 1 && (#[trigger] rm[i]).account == p.second && rm[i].room
                            == p.first {
                        let i = choose|i: int|
                            0 <= i < k + 1 && (#[trigger] rm[i]).account == p.second && rm[i].room
                                == p.first;
                        if i < k as int {
                            assert(prev_pairs.contains(p));
                        } else {
                            assert(p == pair);
                        }
                    }
                }
            }
        } else {
            proof {
                assert(rm[k as int] == rooms@[k as int]@);
                assert forall|r: u64|
                    #![trigger raw_rooms@.contains(r)]
                    raw_rooms@.contains(r) <==> exists|i: int|
                        0 <= i < k + 1 && spec_is_active_account(
                            accounts,
                            (#[trigger] rm[i]).account,
                        ) && rm[i].room == r by {
                    if exists|i: int|
                        0 <= i < k + 1 && spec_is_active_account(
                            accounts,
                            (#[trigger] rm[i]).account,
                        ) && rm[i].room == r {
                        let i = choose|i: int|
                            0 <= i < k + 1 && spec_is_active_account(
                                accounts,
                                (#[trigger] rm[i]).account,
                            ) && rm[i].room == r;
                        assert(i < k as int);
                    }
                }
                assert forall|p: Pair|
                    #![trigger raw_pairs@.contains(p)]
                    raw_pairs@.contains(p) <==> (spec_is_active_account(accounts, p.second)
                        && exists|i: int|
                        0 <= i < k + 1 && (#[trigger] rm[i]).account == p.second && rm[i].room
                            == p.first) by {
                    if spec_is_active_account(accounts, p.second) && exists|i: int|
                        0 <= i < k + 1 && (#[trigger] rm[i]).account == p.second && rm[i].room
                            == p.first {
                        let i = choose|i: int|
                            0 <= i < k + 1 && (#[trigger] rm[i]).account == p.second && rm[i].room
                                == p.first;
                        assert(i < k as int);
                    }
                }
            }
        }
        k += 1;
    }

    let sorted_rooms = sort_dedup_u64(&raw_rooms);
    let sorted_pairs = sort_dedup_pairs(&raw_pairs);
    (sorted_rooms, sorted_pairs)
}

/// Computes merged scalar metrics for each room in `active_room_ids` in one pass.
fn accumulate_room_metrics(
    Ghost(accounts): Ghost<Seq<AccountObs>>,
    Ghost(filter): Ghost<FilterModel>,
    idx: &ActiveIndex,
    rooms: &[RoomObs],
    active_room_ids: &[u64],
) -> (metrics: Vec<RoomMetrics>)
    requires
        spec_active_index_ok(accounts, filter, *idx),
        spec_strictly_ascending_u64(active_room_ids@),
        forall|r: u64|
            #![trigger active_room_ids@.contains(r)]
            #![trigger spec_active_room(accounts, spec_rooms_model(rooms@), r)]
            active_room_ids@.contains(r) <==> spec_active_room(
                accounts,
                spec_rooms_model(rooms@),
                r,
            ),
    ensures
        metrics@.len() == active_room_ids@.len(),
        forall|j: int|
            0 <= j < active_room_ids@.len() ==> {
                let r = active_room_ids@[j];
                let m = #[trigger] metrics@[j];
                let rm = spec_rooms_model(rooms@);
                &&& m.is_space == spec_is_merged_space(accounts, rm, r)
                &&& m.members == spec_room_max_members(accounts, rm, r)
                &&& m.msgs_in_window == spec_room_max_msgs(accounts, rm, r)
                &&& m.max_span_days == spec_room_max_span_days(accounts, rm, r)
                &&& (forall|sl: i64|
                    #![trigger spec_min_allows(m.min_child_level, sl)]
                    #![trigger spec_space_allows_sender(accounts, rm, r, sl)]
                    spec_min_allows(m.min_child_level, sl) <==> spec_space_allows_sender(
                        accounts,
                        rm,
                        r,
                        sl,
                    ))
            },
{
    let ghost rm = spec_rooms_model(rooms@);
    let mut metrics: Vec<RoomMetrics> = Vec::new();
    let mut init_i: usize = 0;
    while init_i < active_room_ids.len()
        invariant
            init_i <= active_room_ids@.len(),
            metrics@.len() == init_i,
            forall|j: int|
                0 <= j < init_i ==> (#[trigger] metrics@[j]) == (RoomMetrics {
                    is_space: false,
                    members: 0,
                    msgs_in_window: 0,
                    max_span_days: 0,
                    min_child_level: None,
                }),
        decreases active_room_ids@.len() - init_i,
    {
        metrics.push(
            RoomMetrics {
                is_space: false,
                members: 0,
                msgs_in_window: 0,
                max_span_days: 0,
                min_child_level: None,
            },
        );
        init_i += 1;
    }

    let mut k: usize = 0;
    while k < rooms.len()
        invariant
            k <= rooms@.len(),
            rm == spec_rooms_model(rooms@),
            spec_active_index_ok(accounts, filter, *idx),
            spec_strictly_ascending_u64(active_room_ids@),
            forall|r: u64|
                #![trigger active_room_ids@.contains(r)]
                #![trigger spec_active_room(accounts, rm, r)]
                active_room_ids@.contains(r) <==> spec_active_room(accounts, rm, r),
            metrics@.len() == active_room_ids@.len(),
            forall|j: int|
                0 <= j < active_room_ids@.len() ==> {
                    let r = active_room_ids@[j];
                    let m = #[trigger] metrics@[j];
                    let pref = rm.take(k as int);
                    &&& m.is_space == spec_is_merged_space(accounts, pref, r)
                    &&& m.members == spec_room_max_members(accounts, pref, r)
                    &&& m.msgs_in_window == spec_room_max_msgs(accounts, pref, r)
                    &&& m.max_span_days == spec_room_max_span_days(accounts, pref, r)
                    &&& (forall|sl: i64|
                        #![trigger spec_min_allows(m.min_child_level, sl)]
                        #![trigger spec_space_allows_sender(accounts, pref, r, sl)]
                        spec_min_allows(m.min_child_level, sl) <==> spec_space_allows_sender(
                            accounts,
                            pref,
                            r,
                            sl,
                        ))
                },
        decreases rooms@.len() - k,
    {
        let ghost pref = rm.take(k as int);
        let ghost next_pref = rm.take(k + 1);
        let acct = rooms[k].account;
        let room = rooms[k].room;
        if is_active_account(Ghost(accounts), Ghost(filter), idx, acct) {
            proof {
                assert(rm[k as int] == rooms@[k as int]@);
                assert(spec_active_room(accounts, rm, room));
                assert(active_room_ids@.contains(room));
            }
            if let Some(r_idx) = binary_search_u64(active_room_ids, room) {
                let cur = metrics[r_idx];
                let next_is_space = cur.is_space || rooms[k].is_space;
                let next_members = if rooms[k].members > cur.members {
                    rooms[k].members
                } else {
                    cur.members
                };
                let next_msgs = if rooms[k].msgs_in_window > cur.msgs_in_window {
                    rooms[k].msgs_in_window
                } else {
                    cur.msgs_in_window
                };
                let next_span = if rooms[k].observed_span_days > cur.max_span_days {
                    rooms[k].observed_span_days
                } else {
                    cur.max_span_days
                };
                let next_min_level = if rooms[k].is_space {
                    if let Some(prev_min) = cur.min_child_level {
                        if rooms[k].child_level < prev_min {
                            Some(rooms[k].child_level)
                        } else {
                            Some(prev_min)
                        }
                    } else {
                        Some(rooms[k].child_level)
                    }
                } else {
                    cur.min_child_level
                };
                let updated = RoomMetrics {
                    is_space: next_is_space,
                    members: next_members,
                    msgs_in_window: next_msgs,
                    max_span_days: next_span,
                    min_child_level: next_min_level,
                };
                let ghost prev_metrics = metrics@;
                metrics.set(r_idx, updated);
                proof {
                    assert(next_pref.drop_last() =~= pref);
                    assert(next_pref.last() == rm[k as int]);
                    assert(next_pref[k as int] == rm[k as int]);
                    assert forall|j: int| 0 <= j < active_room_ids@.len() implies {
                        let r = active_room_ids@[j];
                        let m = #[trigger] metrics@[j];
                        &&& m.is_space == spec_is_merged_space(accounts, next_pref, r)
                        &&& m.members == spec_room_max_members(accounts, next_pref, r)
                        &&& m.msgs_in_window == spec_room_max_msgs(accounts, next_pref, r)
                        &&& m.max_span_days == spec_room_max_span_days(accounts, next_pref, r)
                        &&& (forall|sl: i64|
                            #![trigger spec_min_allows(m.min_child_level, sl)]
                            #![trigger spec_space_allows_sender(accounts, next_pref, r, sl)]
                            spec_min_allows(m.min_child_level, sl) <==> spec_space_allows_sender(
                                accounts,
                                next_pref,
                                r,
                                sl,
                            ))
                    } by {
                        let r = active_room_ids@[j];
                        let pm = prev_metrics[j];
                        let m = metrics@[j];
                        if j != r_idx as int {
                            if j < r_idx as int {
                                assert(active_room_ids@[j] < active_room_ids@[r_idx as int]);
                            } else {
                                assert(active_room_ids@[r_idx as int] < active_room_ids@[j]);
                            }
                            assert(r != room);
                            assert(m == pm);
                        } else {
                            assert(r == room);
                            assert(m == updated);
                        }
                        if spec_is_merged_space(accounts, pref, r) {
                            let w = choose|w: int|
                                0 <= w < pref.len() && spec_is_active_account(
                                    accounts,
                                    (#[trigger] pref[w]).account,
                                ) && pref[w].room == r && pref[w].is_space;
                            assert(next_pref[w] == pref[w]);
                        }
                        if spec_is_merged_space(accounts, next_pref, r) {
                            let w = choose|w: int|
                                0 <= w < next_pref.len() && spec_is_active_account(
                                    accounts,
                                    (#[trigger] next_pref[w]).account,
                                ) && next_pref[w].room == r && next_pref[w].is_space;
                            if w < k as int {
                                assert(pref[w] == next_pref[w]);
                            }
                        }
                        assert forall|sl: i64|
                            #![trigger spec_min_allows(m.min_child_level, sl)]
                            #![trigger spec_space_allows_sender(accounts, next_pref, r, sl)]
                            spec_min_allows(m.min_child_level, sl) <==> spec_space_allows_sender(
                                accounts,
                                next_pref,
                                r,
                                sl,
                            ) by {
                            if spec_space_allows_sender(accounts, pref, r, sl) {
                                let w = choose|w: int|
                                    0 <= w < pref.len() && spec_is_active_account(
                                        accounts,
                                        (#[trigger] pref[w]).account,
                                    ) && pref[w].room == r && pref[w].is_space && sl
                                        >= pref[w].child_level;
                                assert(next_pref[w] == pref[w]);
                            }
                            if spec_space_allows_sender(accounts, next_pref, r, sl) {
                                let w = choose|w: int|
                                    0 <= w < next_pref.len() && spec_is_active_account(
                                        accounts,
                                        (#[trigger] next_pref[w]).account,
                                    ) && next_pref[w].room == r && next_pref[w].is_space && sl
                                        >= next_pref[w].child_level;
                                if w < k as int {
                                    assert(pref[w] == next_pref[w]);
                                    assert(spec_space_allows_sender(accounts, pref, r, sl));
                                }
                            }
                        }
                    }
                }
            }
        } else {
            proof {
                assert(rm[k as int] == rooms@[k as int]@);
                assert(next_pref.drop_last() =~= pref);
                assert(next_pref.last() == rm[k as int]);
                assert forall|j: int| 0 <= j < active_room_ids@.len() implies {
                    let r = active_room_ids@[j];
                    let m = #[trigger] metrics@[j];
                    &&& m.is_space == spec_is_merged_space(accounts, next_pref, r)
                    &&& m.members == spec_room_max_members(accounts, next_pref, r)
                    &&& m.msgs_in_window == spec_room_max_msgs(accounts, next_pref, r)
                    &&& m.max_span_days == spec_room_max_span_days(accounts, next_pref, r)
                    &&& (forall|sl: i64|
                        #![trigger spec_min_allows(m.min_child_level, sl)]
                        #![trigger spec_space_allows_sender(accounts, next_pref, r, sl)]
                        spec_min_allows(m.min_child_level, sl) <==> spec_space_allows_sender(
                            accounts,
                            next_pref,
                            r,
                            sl,
                        ))
                } by {
                    let r = active_room_ids@[j];
                    let m = metrics@[j];
                    if spec_is_merged_space(accounts, pref, r) {
                        let w = choose|w: int|
                            0 <= w < pref.len() && spec_is_active_account(
                                accounts,
                                (#[trigger] pref[w]).account,
                            ) && pref[w].room == r && pref[w].is_space;
                        assert(next_pref[w] == pref[w]);
                    }
                    if spec_is_merged_space(accounts, next_pref, r) {
                        let w = choose|w: int|
                            0 <= w < next_pref.len() && spec_is_active_account(
                                accounts,
                                (#[trigger] next_pref[w]).account,
                            ) && next_pref[w].room == r && next_pref[w].is_space;
                        assert(w < k as int);
                        assert(pref[w] == next_pref[w]);
                    }
                    assert forall|sl: i64|
                        #![trigger spec_min_allows(m.min_child_level, sl)]
                        #![trigger spec_space_allows_sender(accounts, next_pref, r, sl)]
                        spec_min_allows(m.min_child_level, sl) <==> spec_space_allows_sender(
                            accounts,
                            next_pref,
                            r,
                            sl,
                        ) by {
                        if spec_space_allows_sender(accounts, pref, r, sl) {
                            let w = choose|w: int|
                                0 <= w < pref.len() && spec_is_active_account(
                                    accounts,
                                    (#[trigger] pref[w]).account,
                                ) && pref[w].room == r && pref[w].is_space && sl
                                    >= pref[w].child_level;
                            assert(next_pref[w] == pref[w]);
                        }
                        if spec_space_allows_sender(accounts, next_pref, r, sl) {
                            let w = choose|w: int|
                                0 <= w < next_pref.len() && spec_is_active_account(
                                    accounts,
                                    (#[trigger] next_pref[w]).account,
                                ) && next_pref[w].room == r && next_pref[w].is_space && sl
                                    >= next_pref[w].child_level;
                            assert(w < k as int);
                            assert(pref[w] == next_pref[w]);
                        }
                    }
                }
            }
        }
        k += 1;
    }

    proof {
        assert(rm.take(rooms@.len() as int) =~= rm);
    }
    metrics
}

/// Builds the complete sorted [`RoomAgg`] table for all active rooms/spaces.
pub(super) fn build_room_aggs(
    Ghost(accounts): Ghost<Seq<AccountObs>>,
    idx: &ActiveIndex,
    rooms: &[RoomObs],
    filter: &Filter,
) -> (aggs: Vec<RoomAgg>)
    requires
        spec_active_index_ok(accounts, filter@, *idx),
    ensures
        spec_room_aggs_ok(accounts, spec_rooms_model(rooms@), filter@, aggs@),
{
    let ghost rm = spec_rooms_model(rooms@);
    let (active_room_ids, room_acct_pairs) = collect_active_rooms_and_pairs(
        Ghost(accounts),
        Ghost(filter@),
        idx,
        rooms,
    );
    let metrics = accumulate_room_metrics(
        Ghost(accounts),
        Ghost(filter@),
        idx,
        rooms,
        &active_room_ids,
    );
    let mut aggs: Vec<RoomAgg> = Vec::new();
    let mut i: usize = 0;
    while i < active_room_ids.len()
        invariant
            i <= active_room_ids@.len(),
            rm == spec_rooms_model(rooms@),
            spec_strictly_ascending_u64(active_room_ids@),
            spec_pairs_sorted(room_acct_pairs@),
            metrics@.len() == active_room_ids@.len(),
            forall|r: u64|
                #![trigger active_room_ids@.contains(r)]
                #![trigger spec_active_room(accounts, rm, r)]
                active_room_ids@.contains(r) <==> spec_active_room(accounts, rm, r),
            forall|r: u64, a: u64|
                #![trigger room_acct_pairs@.contains(Pair { first: r, second: a })]
                #![trigger spec_account_observes_room(accounts, rm, a, r)]
                room_acct_pairs@.contains(Pair { first: r, second: a })
                    <==> spec_account_observes_room(accounts, rm, a, r),
            forall|j: int|
                0 <= j < active_room_ids@.len() ==> {
                    let r = active_room_ids@[j];
                    let m = #[trigger] metrics@[j];
                    &&& m.is_space == spec_is_merged_space(accounts, rm, r)
                    &&& m.members == spec_room_max_members(accounts, rm, r)
                    &&& m.msgs_in_window == spec_room_max_msgs(accounts, rm, r)
                    &&& m.max_span_days == spec_room_max_span_days(accounts, rm, r)
                    &&& (forall|sl: i64|
                        #![trigger spec_min_allows(m.min_child_level, sl)]
                        #![trigger spec_space_allows_sender(accounts, rm, r, sl)]
                        spec_min_allows(m.min_child_level, sl) <==> spec_space_allows_sender(
                            accounts,
                            rm,
                            r,
                            sl,
                        ))
                },
            aggs@.len() == i,
            forall|j: int| 0 <= j < i ==> (#[trigger] aggs@[j]).room == active_room_ids@[j],
            forall|j: int|
                0 <= j < i ==> {
                    let a = #[trigger] aggs@[j];
                    &&& spec_active_room(accounts, rm, a.room)
                    &&& a.is_space == spec_is_merged_space(accounts, rm, a.room)
                    &&& a.members == spec_room_max_members(accounts, rm, a.room)
                    &&& a.msgs_in_window == spec_room_max_msgs(accounts, rm, a.room)
                    &&& a.max_span_days == spec_room_max_span_days(accounts, rm, a.room)
                    &&& (forall|sl: i64|
                        #![trigger spec_min_allows(a.min_child_level, sl)]
                        #![trigger spec_space_allows_sender(accounts, rm, a.room, sl)]
                        spec_min_allows(a.min_child_level, sl) <==> spec_space_allows_sender(
                            accounts,
                            rm,
                            a.room,
                            sl,
                        ))
                    &&& spec_strictly_ascending_u64(a.seen_by@)
                    &&& (forall|acct: u64|
                        #![trigger a.seen_by@.contains(acct)]
                        #![trigger spec_account_observes_room(accounts, rm, acct, a.room)]
                        a.seen_by@.contains(acct) <==> spec_account_observes_room(
                            accounts,
                            rm,
                            acct,
                            a.room,
                        ))
                    &&& a.emitted == spec_emitted_room_or_space(accounts, rm, filter@, a.room)
                },
        decreases active_room_ids@.len() - i,
    {
        let room = active_room_ids[i];
        let m = metrics[i];
        let seen_by = extract_seconds_for_first(&room_acct_pairs, room);
        let emitted = if let Some(fa) = filter.account {
            binary_search_u64(&seen_by, fa).is_some()
        } else {
            true
        };
        proof {
            assert(active_room_ids@.contains(room));
            assert(spec_active_room(accounts, rm, room));
        }
        aggs.push(
            RoomAgg {
                room,
                is_space: m.is_space,
                members: m.members,
                msgs_in_window: m.msgs_in_window,
                max_span_days: m.max_span_days,
                min_child_level: m.min_child_level,
                seen_by,
                emitted,
            },
        );
        i += 1;
    }

    proof {
        assert forall|r: u64|
            #![trigger spec_active_room(accounts, rm, r)]
            spec_active_room(accounts, rm, r) <==> exists|j: int|
                0 <= j < aggs@.len() && (#[trigger] aggs@[j]).room == r by {
            if spec_active_room(accounts, rm, r) {
                assert(active_room_ids@.contains(r));
                let j = choose|j: int| 0 <= j < active_room_ids@.len() && active_room_ids@[j] == r;
                assert(aggs@[j].room == r);
            }
        }
    }
    aggs
}

/// Binary search for `room` in `aggs`.
pub(super) fn find_room_agg(
    Ghost(accounts): Ghost<Seq<AccountObs>>,
    Ghost(rm): Ghost<Seq<RoomObsModel>>,
    Ghost(filter): Ghost<FilterModel>,
    aggs: &[RoomAgg],
    room: u64,
) -> (found: Option<usize>)
    requires
        spec_room_aggs_ok(accounts, rm, filter, aggs@),
    ensures
        found matches Some(i) ==> i < aggs@.len() && aggs@[i as int].room == room,
        found is Some <==> spec_active_room(accounts, rm, room),
{
    let mut lo: usize = 0;
    let mut hi: usize = aggs.len();
    while lo < hi
        invariant
            lo <= hi <= aggs@.len(),
            spec_room_aggs_ok(accounts, rm, filter, aggs@),
            forall|k: int| 0 <= k < lo ==> (#[trigger] aggs@[k]).room < room,
            forall|k: int| hi <= k < aggs@.len() ==> room < (#[trigger] aggs@[k]).room,
        decreases hi - lo,
    {
        let mid = lo + (hi - lo) / 2;
        if aggs[mid].room == room {
            return Some(mid);
        }
        if aggs[mid].room < room {
            proof {
                assert forall|k: int| 0 <= k < mid + 1 implies (#[trigger] aggs@[k]).room
                    < room by {
                    if k < mid as int {
                        assert(aggs@[k].room < aggs@[mid as int].room);
                    }
                }
            }
            lo = mid + 1;
        } else {
            proof {
                assert forall|k: int| mid <= k < aggs@.len() implies room < (
                #[trigger] aggs@[k]).room by {
                    if k > mid as int {
                        assert(aggs@[mid as int].room < aggs@[k].room);
                    }
                }
            }
            hi = mid;
        }
    }
    None
}

/// Checks `spec_account_observes_room(accounts, rm, acct, room)` via `aggs`.
pub(super) fn agg_account_observes_room(
    Ghost(accounts): Ghost<Seq<AccountObs>>,
    Ghost(rm): Ghost<Seq<RoomObsModel>>,
    Ghost(filter): Ghost<FilterModel>,
    aggs: &[RoomAgg],
    acct: u64,
    room: u64,
) -> (res: bool)
    requires
        spec_room_aggs_ok(accounts, rm, filter, aggs@),
    ensures
        res == spec_account_observes_room(accounts, rm, acct, room),
{
    if let Some(i) = find_room_agg(Ghost(accounts), Ghost(rm), Ghost(filter), aggs, room) {
        binary_search_u64(&aggs[i].seen_by, acct).is_some()
    } else {
        proof {
            if spec_account_observes_room(accounts, rm, acct, room) {
                let k = choose|k: int|
                    0 <= k < rm.len() && (#[trigger] rm[k]).account == acct && rm[k].room == room;
                assert(spec_is_active_account(accounts, rm[k].account));
                assert(spec_active_room(accounts, rm, room));
            }
        }
        false
    }
}

/// Checks `spec_emitted_room_or_space(accounts, rm, filter, room)` via `aggs`.
pub(super) fn agg_emitted_room_or_space(
    Ghost(accounts): Ghost<Seq<AccountObs>>,
    Ghost(rm): Ghost<Seq<RoomObsModel>>,
    Ghost(filter): Ghost<FilterModel>,
    aggs: &[RoomAgg],
    room: u64,
) -> (res: bool)
    requires
        spec_room_aggs_ok(accounts, rm, filter, aggs@),
    ensures
        res == spec_emitted_room_or_space(accounts, rm, filter, room),
{
    if let Some(i) = find_room_agg(Ghost(accounts), Ghost(rm), Ghost(filter), aggs, room) {
        aggs[i].emitted
    } else {
        false
    }
}

/// Checks `spec_emitted_space(accounts, rm, filter, room)` via `aggs`.
pub(super) fn agg_emitted_space(
    Ghost(accounts): Ghost<Seq<AccountObs>>,
    Ghost(rm): Ghost<Seq<RoomObsModel>>,
    Ghost(filter): Ghost<FilterModel>,
    aggs: &[RoomAgg],
    room: u64,
) -> (res: bool)
    requires
        spec_room_aggs_ok(accounts, rm, filter, aggs@),
    ensures
        res == spec_emitted_space(accounts, rm, filter, room),
{
    if let Some(i) = find_room_agg(Ghost(accounts), Ghost(rm), Ghost(filter), aggs, room) {
        aggs[i].emitted && aggs[i].is_space
    } else {
        false
    }
}

/// Checks `spec_space_allows_sender(accounts, rm, parent, sender_level)` via `aggs`.
pub(super) fn agg_space_allows_sender(
    Ghost(accounts): Ghost<Seq<AccountObs>>,
    Ghost(rm): Ghost<Seq<RoomObsModel>>,
    Ghost(filter): Ghost<FilterModel>,
    aggs: &[RoomAgg],
    parent: u64,
    sender_level: i64,
) -> (res: bool)
    requires
        spec_room_aggs_ok(accounts, rm, filter, aggs@),
    ensures
        res == spec_space_allows_sender(accounts, rm, parent, sender_level),
{
    if let Some(i) = find_room_agg(Ghost(accounts), Ghost(rm), Ghost(filter), aggs, parent) {
        let res = if let Some(min_lvl) = aggs[i].min_child_level {
            sender_level >= min_lvl
        } else {
            false
        };
        proof {
            assert(res == spec_min_allows(aggs@[i as int].min_child_level, sender_level));
        }
        res
    } else {
        proof {
            if spec_space_allows_sender(accounts, rm, parent, sender_level) {
                let k = choose|k: int|
                    0 <= k < rm.len() && spec_is_active_account(
                        accounts,
                        (#[trigger] rm[k]).account,
                    ) && rm[k].room == parent && rm[k].is_space && sender_level
                        >= rm[k].child_level;
                assert(spec_active_room(accounts, rm, parent));
            }
        }
        false
    }
}

} // verus!
