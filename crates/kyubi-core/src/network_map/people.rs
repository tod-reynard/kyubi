// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Two-stage people capping and `Person` node/edge construction for
//! `kyubi-core::network_map` (component 183, NM-1, NM-4 to NM-8).
#![expect(
    clippy::semicolon_if_nothing_returned,
    reason = "a `proof` block that ends a unit function or branch is an expression to clippy, and verusfmt puts the semicolon clippy asks for on a line of its own"
)]
use super::people_sort::{
    PersonScore, Stage1Edge, binary_search_person_score_id, sort_person_scores_by_id,
    sort_person_scores_desc, sort_stage1_edges,
};
#[cfg(verus_only)]
use super::people_sort::{
    lemma_cand_person_msgs_is_max, lemma_cand_person_room_count_from_slice,
    lemma_stage1_ranked_outranking, lemma_stage2_ranked_outranking, spec_person_scores_by_id,
    spec_person_scores_distinct, spec_stage1_edge_lt, spec_stage1_edges_distinct,
    spec_stage1_edges_sorted,
};
use super::rooms::{
    ActiveIndex, RoomAgg, agg_account_observes_room, agg_emitted_room_or_space, is_own_user,
};
#[cfg(verus_only)]
use super::rooms::{spec_active_index_ok, spec_room_aggs_ok};
use super::sort::{Pair, binary_search_pair, extract_seconds_for_first, sort_dedup_pairs};
#[cfg(verus_only)]
use super::sort::{lemma_push_contains, spec_pair_lt, spec_pairs_sorted};
use super::{AccountObs, Filter, GraphNode, MemberEdge, NodeKind, PersonObs, RoomObsModel};
#[cfg(verus_only)]
use super::{
    spec_account_observes_person, spec_account_observes_room, spec_cand_person_edge,
    spec_cand_person_msgs, spec_emitted_person, spec_emitted_person_edge, spec_is_active_account,
    spec_is_own_user, spec_member_edge_lt, spec_member_edges_sorted, spec_node_matches,
    spec_nodes_model, spec_nodes_sorted, spec_person_cand_room_count, spec_person_passes_filter,
    spec_person_room_msgs, spec_stage1_edge, spec_stage1_person,
};
use vstd::prelude::*;

verus! {

/// Collects sorted deduplicated `(person, account)` pairs matching
/// `spec_account_observes_person`.
fn collect_person_seen_pairs(
    Ghost(accounts): Ghost<Seq<AccountObs>>,
    Ghost(rm): Ghost<Seq<RoomObsModel>>,
    Ghost(filter): Ghost<Filter>,
    idx: &ActiveIndex,
    aggs: &[RoomAgg],
    people: &[PersonObs],
) -> (pairs: Vec<Pair>)
    requires
        spec_active_index_ok(accounts, filter, *idx),
        spec_room_aggs_ok(accounts, rm, filter, aggs@),
    ensures
        spec_pairs_sorted(pairs@),
        forall|p: u64, a: u64|
            #![trigger pairs@.contains(Pair { first: p, second: a })]
            #![trigger spec_account_observes_person(accounts, rm, people@, a, p)]
            pairs@.contains(Pair { first: p, second: a }) <==> spec_account_observes_person(
                accounts,
                rm,
                people@,
                a,
                p,
            ),
{
    let mut collected: Vec<Pair> = Vec::new();
    let mut k: usize = 0;
    while k < people.len()
        invariant
            k <= people@.len(),
            spec_active_index_ok(accounts, filter, *idx),
            spec_room_aggs_ok(accounts, rm, filter, aggs@),
            forall|pair: Pair|
                #![trigger collected@.contains(pair)]
                collected@.contains(pair) <==> (spec_is_active_account(accounts, pair.second)
                    && !spec_is_own_user(accounts, pair.first) && exists|i: int|
                    0 <= i < k && (#[trigger] people@[i]).account == pair.second
                        && people@[i].person == pair.first && spec_account_observes_room(
                        accounts,
                        rm,
                        pair.second,
                        people@[i].room,
                    )),
        decreases people@.len() - k,
    {
        let po = people[k];
        if !is_own_user(Ghost(accounts), Ghost(filter), idx, po.person)
            && agg_account_observes_room(
            Ghost(accounts),
            Ghost(rm),
            Ghost(filter),
            aggs,
            po.account,
            po.room,
        ) {
            let pair = Pair { first: po.person, second: po.account };
            let ghost prev = collected@;
            collected.push(pair);
            proof {
                lemma_push_contains(prev, pair);
                assert forall|pr: Pair|
                    #![trigger collected@.contains(pr)]
                    collected@.contains(pr) <==> (spec_is_active_account(accounts, pr.second)
                        && !spec_is_own_user(accounts, pr.first) && exists|i: int|
                        0 <= i < k + 1 && (#[trigger] people@[i]).account == pr.second
                            && people@[i].person == pr.first && spec_account_observes_room(
                            accounts,
                            rm,
                            pr.second,
                            people@[i].room,
                        )) by {
                    if collected@.contains(pr) {
                        if prev.contains(pr) {
                            let i = choose|i: int|
                                0 <= i < k && (#[trigger] people@[i]).account == pr.second
                                    && people@[i].person == pr.first && spec_account_observes_room(
                                    accounts,
                                    rm,
                                    pr.second,
                                    people@[i].room,
                                );
                            assert(0 <= i < k + 1);
                        } else {
                            assert(pr == pair);
                            assert(people@[k as int] == po);
                        }
                    }
                    if spec_is_active_account(accounts, pr.second) && !spec_is_own_user(
                        accounts,
                        pr.first,
                    ) && exists|i: int|
                        0 <= i < k + 1 && (#[trigger] people@[i]).account == pr.second
                            && people@[i].person == pr.first && spec_account_observes_room(
                            accounts,
                            rm,
                            pr.second,
                            people@[i].room,
                        ) {
                        let i = choose|i: int|
                            0 <= i < k + 1 && (#[trigger] people@[i]).account == pr.second
                                && people@[i].person == pr.first && spec_account_observes_room(
                                accounts,
                                rm,
                                pr.second,
                                people@[i].room,
                            );
                        if i < k as int {
                            assert(prev.contains(pr));
                        } else {
                            assert(pr == pair);
                        }
                    }
                }
            }
        } else {
            proof {
                assert forall|pr: Pair|
                    #![trigger collected@.contains(pr)]
                    collected@.contains(pr) <==> (spec_is_active_account(accounts, pr.second)
                        && !spec_is_own_user(accounts, pr.first) && exists|i: int|
                        0 <= i < k + 1 && (#[trigger] people@[i]).account == pr.second
                            && people@[i].person == pr.first && spec_account_observes_room(
                            accounts,
                            rm,
                            pr.second,
                            people@[i].room,
                        )) by {
                    if spec_is_active_account(accounts, pr.second) && !spec_is_own_user(
                        accounts,
                        pr.first,
                    ) && exists|i: int|
                        0 <= i < k + 1 && (#[trigger] people@[i]).account == pr.second
                            && people@[i].person == pr.first && spec_account_observes_room(
                            accounts,
                            rm,
                            pr.second,
                            people@[i].room,
                        ) {
                        let i = choose|i: int|
                            0 <= i < k + 1 && (#[trigger] people@[i]).account == pr.second
                                && people@[i].person == pr.first && spec_account_observes_room(
                                accounts,
                                rm,
                                pr.second,
                                people@[i].room,
                            );
                        assert(i < k as int);
                    }
                }
            }
        }
        k += 1;
    }

    sort_dedup_pairs(&collected)
}

/// Checks `spec_person_passes_filter` using `person_seen_pairs`.
fn person_passes_filter_exec(
    Ghost(accounts): Ghost<Seq<AccountObs>>,
    Ghost(rm): Ghost<Seq<RoomObsModel>>,
    Ghost(people): Ghost<Seq<PersonObs>>,
    person_seen_pairs: &[Pair],
    filter: &Filter,
    person: u64,
) -> (ok: bool)
    requires
        spec_pairs_sorted(person_seen_pairs@),
        forall|p: u64, a: u64|
            #![trigger person_seen_pairs@.contains(Pair { first: p, second: a })]
            #![trigger spec_account_observes_person(accounts, rm, people, a, p)]
            person_seen_pairs@.contains(Pair { first: p, second: a })
                <==> spec_account_observes_person(accounts, rm, people, a, p),
    ensures
        ok == spec_person_passes_filter(accounts, rm, people, *filter, person),
{
    if let Some(a) = filter.account {
        binary_search_pair(person_seen_pairs, person, a).is_some()
    } else {
        true
    }
}

/// Collects sorted deduplicated `(room, person)` candidate pairs matching
/// `spec_cand_person_edge`, together with each candidate's `spec_person_room_msgs`.
fn collect_cand_person_edges(
    Ghost(accounts): Ghost<Seq<AccountObs>>,
    Ghost(rm): Ghost<Seq<RoomObsModel>>,
    idx: &ActiveIndex,
    aggs: &[RoomAgg],
    people: &[PersonObs],
    person_seen_pairs: &[Pair],
    filter: &Filter,
) -> (res: (Vec<Pair>, Vec<u64>))
    requires
        filter.show_people,
        spec_active_index_ok(accounts, *filter, *idx),
        spec_room_aggs_ok(accounts, rm, *filter, aggs@),
        spec_pairs_sorted(person_seen_pairs@),
        forall|p: u64, a: u64|
            #![trigger person_seen_pairs@.contains(Pair { first: p, second: a })]
            #![trigger spec_account_observes_person(accounts, rm, people@, a, p)]
            person_seen_pairs@.contains(Pair { first: p, second: a })
                <==> spec_account_observes_person(accounts, rm, people@, a, p),
    ensures
        spec_pairs_sorted(res.0@),
        res.1@.len() == res.0@.len(),
        forall|r: u64, p: u64|
            #![trigger res.0@.contains(Pair { first: r, second: p })]
            #![trigger spec_cand_person_edge(accounts, rm, people@, *filter, p, r)]
            res.0@.contains(Pair { first: r, second: p }) <==> spec_cand_person_edge(
                accounts,
                rm,
                people@,
                *filter,
                p,
                r,
            ),
        forall|i: int|
            0 <= i < res.0@.len() ==> (#[trigger] res.1@[i]) == spec_person_room_msgs(
                accounts,
                rm,
                people@,
                res.0@[i].second,
                res.0@[i].first,
            ),
{
    let mut raw_rp: Vec<Pair> = Vec::new();
    let mut k: usize = 0;
    while k < people.len()
        invariant
            k <= people@.len(),
            filter.show_people,
            spec_active_index_ok(accounts, *filter, *idx),
            spec_room_aggs_ok(accounts, rm, *filter, aggs@),
            spec_pairs_sorted(person_seen_pairs@),
            forall|p: u64, a: u64|
                #![trigger person_seen_pairs@.contains(Pair { first: p, second: a })]
                #![trigger spec_account_observes_person(accounts, rm, people@, a, p)]
                person_seen_pairs@.contains(Pair { first: p, second: a })
                    <==> spec_account_observes_person(accounts, rm, people@, a, p),
            forall|pair: Pair|
                #![trigger raw_rp@.contains(pair)]
                raw_rp@.contains(pair) <==> (!spec_is_own_user(accounts, pair.second)
                    && super::spec_emitted_room_or_space(accounts, rm, *filter, pair.first)
                    && spec_person_passes_filter(accounts, rm, people@, *filter, pair.second)
                    && exists|i: int|
                    0 <= i < k && spec_account_observes_room(
                        accounts,
                        rm,
                        (#[trigger] people@[i]).account,
                        pair.first,
                    ) && people@[i].person == pair.second && people@[i].room == pair.first),
        decreases people@.len() - k,
    {
        let po = people[k];
        let ok = !is_own_user(Ghost(accounts), Ghost(*filter), idx, po.person)
            && agg_emitted_room_or_space(Ghost(accounts), Ghost(rm), Ghost(*filter), aggs, po.room)
            && agg_account_observes_room(
            Ghost(accounts),
            Ghost(rm),
            Ghost(*filter),
            aggs,
            po.account,
            po.room,
        ) && person_passes_filter_exec(
            Ghost(accounts),
            Ghost(rm),
            Ghost(people@),
            person_seen_pairs,
            filter,
            po.person,
        );
        if ok {
            let pair = Pair { first: po.room, second: po.person };
            let ghost prev = raw_rp@;
            raw_rp.push(pair);
            proof {
                lemma_push_contains(prev, pair);
                assert forall|pr: Pair|
                    #![trigger raw_rp@.contains(pr)]
                    raw_rp@.contains(pr) <==> (!spec_is_own_user(accounts, pr.second)
                        && super::spec_emitted_room_or_space(accounts, rm, *filter, pr.first)
                        && spec_person_passes_filter(accounts, rm, people@, *filter, pr.second)
                        && exists|i: int|
                        0 <= i < k + 1 && spec_account_observes_room(
                            accounts,
                            rm,
                            (#[trigger] people@[i]).account,
                            pr.first,
                        ) && people@[i].person == pr.second && people@[i].room == pr.first) by {
                    if raw_rp@.contains(pr) {
                        if prev.contains(pr) {
                            let i = choose|i: int|
                                0 <= i < k && spec_account_observes_room(
                                    accounts,
                                    rm,
                                    (#[trigger] people@[i]).account,
                                    pr.first,
                                ) && people@[i].person == pr.second && people@[i].room == pr.first;
                            assert(0 <= i < k + 1);
                        } else {
                            assert(pr == pair);
                            assert(people@[k as int] == po);
                        }
                    }
                    if !spec_is_own_user(accounts, pr.second) && super::spec_emitted_room_or_space(
                        accounts,
                        rm,
                        *filter,
                        pr.first,
                    ) && spec_person_passes_filter(accounts, rm, people@, *filter, pr.second)
                        && exists|i: int|
                        0 <= i < k + 1 && spec_account_observes_room(
                            accounts,
                            rm,
                            (#[trigger] people@[i]).account,
                            pr.first,
                        ) && people@[i].person == pr.second && people@[i].room == pr.first {
                        let i = choose|i: int|
                            0 <= i < k + 1 && spec_account_observes_room(
                                accounts,
                                rm,
                                (#[trigger] people@[i]).account,
                                pr.first,
                            ) && people@[i].person == pr.second && people@[i].room == pr.first;
                        if i < k as int {
                            assert(prev.contains(pr));
                        } else {
                            assert(pr == pair);
                        }
                    }
                }
            }
        } else {
            proof {
                assert forall|pr: Pair|
                    #![trigger raw_rp@.contains(pr)]
                    raw_rp@.contains(pr) <==> (!spec_is_own_user(accounts, pr.second)
                        && super::spec_emitted_room_or_space(accounts, rm, *filter, pr.first)
                        && spec_person_passes_filter(accounts, rm, people@, *filter, pr.second)
                        && exists|i: int|
                        0 <= i < k + 1 && spec_account_observes_room(
                            accounts,
                            rm,
                            (#[trigger] people@[i]).account,
                            pr.first,
                        ) && people@[i].person == pr.second && people@[i].room == pr.first) by {
                    if !spec_is_own_user(accounts, pr.second) && super::spec_emitted_room_or_space(
                        accounts,
                        rm,
                        *filter,
                        pr.first,
                    ) && spec_person_passes_filter(accounts, rm, people@, *filter, pr.second)
                        && exists|i: int|
                        0 <= i < k + 1 && spec_account_observes_room(
                            accounts,
                            rm,
                            (#[trigger] people@[i]).account,
                            pr.first,
                        ) && people@[i].person == pr.second && people@[i].room == pr.first {
                        let i = choose|i: int|
                            0 <= i < k + 1 && spec_account_observes_room(
                                accounts,
                                rm,
                                (#[trigger] people@[i]).account,
                                pr.first,
                            ) && people@[i].person == pr.second && people@[i].room == pr.first;
                        assert(i < k as int);
                    }
                }
            }
        }
        k += 1;
    }

    let cand_rp = sort_dedup_pairs(&raw_rp);

    let mut cand_msgs: Vec<u64> = Vec::new();
    let mut mi: usize = 0;
    while mi < cand_rp.len()
        invariant
            mi <= cand_rp@.len(),
            cand_msgs@.len() == mi,
            forall|i: int| 0 <= i < mi ==> cand_msgs@[i] == 0,
        decreases cand_rp@.len() - mi,
    {
        cand_msgs.push(0);
        mi += 1;
    }

    let mut pi: usize = 0;
    while pi < people.len()
        invariant
            pi <= people@.len(),
            spec_room_aggs_ok(accounts, rm, *filter, aggs@),
            spec_pairs_sorted(cand_rp@),
            cand_msgs@.len() == cand_rp@.len(),
            forall|i: int|
                0 <= i < cand_rp@.len() ==> (#[trigger] cand_msgs@[i]) == spec_person_room_msgs(
                    accounts,
                    rm,
                    people@.take(pi as int),
                    cand_rp@[i].second,
                    cand_rp@[i].first,
                ),
        decreases people@.len() - pi,
    {
        let ghost pref = people@.take(pi as int);
        let ghost next_pref = people@.take(pi + 1);
        let po = people[pi];
        if agg_account_observes_room(
            Ghost(accounts),
            Ghost(rm),
            Ghost(*filter),
            aggs,
            po.account,
            po.room,
        ) {
            if let Some(c_idx) = binary_search_pair(&cand_rp, po.room, po.person) {
                if po.msgs_in_window > cand_msgs[c_idx] {
                    cand_msgs.set(c_idx, po.msgs_in_window);
                }
                proof {
                    assert(next_pref.drop_last() =~= pref);
                    assert(next_pref.last() == po);
                    assert forall|i: int| 0 <= i < cand_rp@.len() implies (#[trigger] cand_msgs@[i])
                        == spec_person_room_msgs(
                        accounts,
                        rm,
                        next_pref,
                        cand_rp@[i].second,
                        cand_rp@[i].first,
                    ) by {
                        if i != c_idx as int {
                            if cand_rp@[i].first == po.room && cand_rp@[i].second == po.person {
                                if i < c_idx as int {
                                    assert(spec_pair_lt(cand_rp@[i], cand_rp@[c_idx as int]));
                                } else {
                                    assert(spec_pair_lt(cand_rp@[c_idx as int], cand_rp@[i]));
                                }
                                assert(false);
                            }
                        }
                    }
                }
            } else {
                proof {
                    assert(next_pref.drop_last() =~= pref);
                    assert(next_pref.last() == po);
                    assert forall|i: int| 0 <= i < cand_rp@.len() implies (#[trigger] cand_msgs@[i])
                        == spec_person_room_msgs(
                        accounts,
                        rm,
                        next_pref,
                        cand_rp@[i].second,
                        cand_rp@[i].first,
                    ) by {
                        if cand_rp@[i].first == po.room && cand_rp@[i].second == po.person {
                            assert(cand_rp@[i] == (Pair { first: po.room, second: po.person }));
                            assert(cand_rp@.contains(Pair { first: po.room, second: po.person }));
                            assert(false);
                        }
                    }
                }
            }
        } else {
            proof {
                assert(next_pref.drop_last() =~= pref);
                assert(next_pref.last() == po);
            }
        }
        pi += 1;
    }

    proof {
        assert(people@.take(people@.len() as int) =~= people@);
    }
    (cand_rp, cand_msgs)
}

/// Sorts candidate `(room, person)` edges by `(person, room)` and computes each
/// candidate person's `(peak_msgs, candidate_room_count)` strictly ascending by `id` (D1071).
fn build_cand_pr_and_stats(
    Ghost(accounts): Ghost<Seq<AccountObs>>,
    Ghost(rm): Ghost<Seq<RoomObsModel>>,
    Ghost(people): Ghost<Seq<PersonObs>>,
    Ghost(filter): Ghost<Filter>,
    cand_rp: &[Pair],
    cand_msgs: &[u64],
) -> (res: (Vec<Stage1Edge>, Vec<PersonScore>))
    requires
        spec_pairs_sorted(cand_rp@),
        cand_msgs@.len() == cand_rp@.len(),
        forall|r: u64, p: u64|
            #![trigger cand_rp@.contains(Pair { first: r, second: p })]
            #![trigger spec_cand_person_edge(accounts, rm, people, filter, p, r)]
            cand_rp@.contains(Pair { first: r, second: p }) <==> spec_cand_person_edge(
                accounts,
                rm,
                people,
                filter,
                p,
                r,
            ),
        forall|i: int|
            0 <= i < cand_rp@.len() ==> (#[trigger] cand_msgs@[i]) == spec_person_room_msgs(
                accounts,
                rm,
                people,
                cand_rp@[i].second,
                cand_rp@[i].first,
            ),
    ensures
        spec_stage1_edges_sorted(res.0@),
        forall|i: int|
            0 <= i < res.0@.len() ==> {
                let e = #[trigger] res.0@[i];
                &&& spec_cand_person_edge(accounts, rm, people, filter, e.person, e.room)
                &&& e.msgs == spec_person_room_msgs(accounts, rm, people, e.person, e.room)
            },
        forall|p: u64, r: u64|
            #![trigger spec_cand_person_edge(accounts, rm, people, filter, p, r)]
            spec_cand_person_edge(accounts, rm, people, filter, p, r) ==> exists|i: int|
                0 <= i < res.0@.len() && (#[trigger] res.0@[i]).person == p && res.0@[i].room == r,
        spec_person_scores_by_id(res.1@),
        forall|i: int|
            0 <= i < res.1@.len() ==> {
                let s = #[trigger] res.1@[i];
                &&& s.msgs == spec_cand_person_msgs(accounts, rm, people, filter, s.id)
                &&& s.rooms as nat == spec_person_cand_room_count(
                    accounts,
                    rm,
                    people,
                    filter,
                    s.id,
                )
            },
        forall|p: u64, r: u64|
            #![trigger spec_cand_person_edge(accounts, rm, people, filter, p, r)]
            spec_cand_person_edge(accounts, rm, people, filter, p, r) ==> exists|i: int|
                0 <= i < res.1@.len() && (#[trigger] res.1@[i]).id == p,
{
    let mut raw_edges: Vec<Stage1Edge> = Vec::new();
    let mut i: usize = 0;
    while i < cand_rp.len()
        invariant
            i <= cand_rp@.len(),
            cand_msgs@.len() == cand_rp@.len(),
            spec_pairs_sorted(cand_rp@),
            raw_edges@.len() == i,
            forall|k: int|
                0 <= k < i ==> (#[trigger] raw_edges@[k]) == (Stage1Edge {
                    person: cand_rp@[k].second,
                    room: cand_rp@[k].first,
                    msgs: cand_msgs@[k],
                }),
        decreases cand_rp@.len() - i,
    {
        raw_edges.push(
            Stage1Edge { person: cand_rp[i].second, room: cand_rp[i].first, msgs: cand_msgs[i] },
        );
        i += 1;
    }

    proof {
        assert(spec_stage1_edges_distinct(raw_edges@)) by {
            assert forall|a: int, b: int|
                #![trigger raw_edges@[a], raw_edges@[b]]
                0 <= a < b < raw_edges@.len() implies (raw_edges@[a].person != raw_edges@[b].person
                || raw_edges@[a].room != raw_edges@[b].room) by {
                assert(spec_pair_lt(cand_rp@[a], cand_rp@[b]));
            }
        }
    }

    let cand_pr = sort_stage1_edges(&raw_edges);
    proof {
        assert forall|k: int| 0 <= k < cand_pr@.len() implies {
            let e = #[trigger] cand_pr@[k];
            &&& spec_cand_person_edge(accounts, rm, people, filter, e.person, e.room)
            &&& e.msgs == spec_person_room_msgs(accounts, rm, people, e.person, e.room)
        } by {
            assert(cand_pr@.contains(cand_pr@[k]));
            assert(raw_edges@.contains(cand_pr@[k]));
            let m = choose|m: int| 0 <= m < raw_edges@.len() && raw_edges@[m] == cand_pr@[k];
            assert(cand_rp@[m] == (Pair { first: cand_pr@[k].room, second: cand_pr@[k].person }));
            assert(cand_rp@.contains(Pair { first: cand_pr@[k].room, second: cand_pr@[k].person }));
        }
        assert forall|p: u64, r: u64|
            #![trigger spec_cand_person_edge(accounts, rm, people, filter, p, r)]
            spec_cand_person_edge(accounts, rm, people, filter, p, r) implies exists|k: int|
            0 <= k < cand_pr@.len() && (#[trigger] cand_pr@[k]).person == p && cand_pr@[k].room
                == r by {
            assert(cand_rp@.contains(Pair { first: r, second: p }));
            let m = choose|m: int|
                0 <= m < cand_rp@.len() && cand_rp@[m] == (Pair { first: r, second: p });
            assert(raw_edges@[m].person == p && raw_edges@[m].room == r);
            assert(raw_edges@.contains(raw_edges@[m]));
            assert(cand_pr@.contains(raw_edges@[m]));
            let k = choose|k: int| 0 <= k < cand_pr@.len() && cand_pr@[k] == raw_edges@[m];
            assert(cand_pr@[k].person == p && cand_pr@[k].room == r);
        }
    }

    let mut cand_stats: Vec<PersonScore> = Vec::new();
    let mut start: usize = 0;
    while start < cand_pr.len()
        invariant
            start <= cand_pr@.len(),
            spec_stage1_edges_sorted(cand_pr@),
            start > 0 && start < cand_pr@.len() ==> cand_pr@[start - 1].person
                < cand_pr@[start as int].person,
            forall|k: int|
                0 <= k < cand_pr@.len() ==> {
                    let e = #[trigger] cand_pr@[k];
                    &&& spec_cand_person_edge(accounts, rm, people, filter, e.person, e.room)
                    &&& e.msgs == spec_person_room_msgs(accounts, rm, people, e.person, e.room)
                },
            forall|p: u64, r: u64|
                #![trigger spec_cand_person_edge(accounts, rm, people, filter, p, r)]
                spec_cand_person_edge(accounts, rm, people, filter, p, r) ==> exists|k: int|
                    0 <= k < cand_pr@.len() && (#[trigger] cand_pr@[k]).person == p
                        && cand_pr@[k].room == r,
            spec_person_scores_by_id(cand_stats@),
            cand_stats@.len() > 0 && start < cand_pr@.len() ==> cand_stats@.last().id
                < cand_pr@[start as int].person,
            forall|k: int|
                0 <= k < cand_stats@.len() ==> {
                    let s = #[trigger] cand_stats@[k];
                    &&& s.msgs == spec_cand_person_msgs(accounts, rm, people, filter, s.id)
                    &&& s.rooms as nat == spec_person_cand_room_count(
                        accounts,
                        rm,
                        people,
                        filter,
                        s.id,
                    )
                },
            forall|p: u64, r: u64|
                #![trigger spec_cand_person_edge(accounts, rm, people, filter, p, r)]
                spec_cand_person_edge(accounts, rm, people, filter, p, r) && (start < cand_pr@.len()
                    ==> p < cand_pr@[start as int].person) ==> exists|k: int|
                    0 <= k < cand_stats@.len() && (#[trigger] cand_stats@[k]).id == p,
        decreases cand_pr@.len() - start,
    {
        let person = cand_pr[start].person;
        let mut peak: u64 = cand_pr[start].msgs;
        let mut end: usize = start + 1;
        while end < cand_pr.len() && cand_pr[end].person == person
            invariant
                start < end <= cand_pr@.len(),
                spec_stage1_edges_sorted(cand_pr@),
                person == cand_pr@[start as int].person,
                forall|k: int| start <= k < end ==> (#[trigger] cand_pr@[k]).person == person,
                forall|k: int| start <= k < end ==> (#[trigger] cand_pr@[k]).msgs <= peak,
                exists|k: int|
                    start <= k < end && (#[trigger] cand_pr@[k]).person == person
                        && cand_pr@[k].msgs == peak,
            decreases cand_pr@.len() - end,
        {
            if cand_pr[end].msgs > peak {
                peak = cand_pr[end].msgs;
            }
            end += 1;
        }
        let rooms = end - start;
        proof {
            if end < cand_pr@.len() {
                assert(spec_stage1_edge_lt(cand_pr@[end - 1], cand_pr@[end as int]));
                assert(person < cand_pr@[end as int].person);
            }
            assert forall|r: u64|
                #![trigger spec_cand_person_edge(accounts, rm, people, filter, person, r)]
                spec_cand_person_edge(
                    accounts,
                    rm,
                    people,
                    filter,
                    person,
                    r,
                ) implies spec_person_room_msgs(accounts, rm, people, person, r) <= peak by {
                let k = choose|k: int|
                    0 <= k < cand_pr@.len() && (#[trigger] cand_pr@[k]).person == person
                        && cand_pr@[k].room == r;
                if k < start as int {
                    assert(start > 0);
                    if k < start - 1 {
                        assert(spec_stage1_edge_lt(cand_pr@[k], cand_pr@[start - 1]));
                    }
                    assert(cand_pr@[k].person <= cand_pr@[start - 1].person);
                    assert(false);
                }
                if k >= end as int {
                    assert(end < cand_pr@.len());
                    if k > end as int {
                        assert(spec_stage1_edge_lt(cand_pr@[end as int], cand_pr@[k]));
                    }
                    assert(cand_pr@[k].person >= cand_pr@[end as int].person);
                    assert(false);
                }
                assert(cand_pr@[k].msgs <= peak);
            }
            let kw = choose|k: int|
                start <= k < end && (#[trigger] cand_pr@[k]).person == person && cand_pr@[k].msgs
                    == peak;
            assert(spec_cand_person_edge(accounts, rm, people, filter, person, cand_pr@[kw].room));
            assert(spec_person_room_msgs(accounts, rm, people, person, cand_pr@[kw].room) == peak);
            lemma_cand_person_msgs_is_max(accounts, rm, people, filter, person, peak);
            lemma_cand_person_room_count_from_slice(
                accounts,
                rm,
                people,
                filter,
                cand_pr@,
                start as int,
                end as int,
                person,
            );
        }

        let ghost prev_stats = cand_stats@;
        cand_stats.push(PersonScore { id: person, msgs: peak, rooms });
        proof {
            assert forall|a: int, b: int|
                #![trigger cand_stats@[a], cand_stats@[b]]
                0 <= a < b < cand_stats@.len() implies cand_stats@[a].id < cand_stats@[b].id by {
                if b == prev_stats.len() as int && a < prev_stats.len() - 1 {
                    assert(prev_stats[a].id < prev_stats[prev_stats.len() - 1].id);
                }
            }
            assert forall|p: u64, r: u64|
                #![trigger spec_cand_person_edge(accounts, rm, people, filter, p, r)]
                spec_cand_person_edge(accounts, rm, people, filter, p, r) && (end < cand_pr@.len()
                    ==> p < cand_pr@[end as int].person) implies exists|k: int|
                0 <= k < cand_stats@.len() && (#[trigger] cand_stats@[k]).id == p by {
                if p < person {
                    let k = choose|k: int|
                        0 <= k < prev_stats.len() && (#[trigger] prev_stats[k]).id == p;
                    assert(cand_stats@[k] == prev_stats[k]);
                } else if p == person {
                    assert(cand_stats@[prev_stats.len() as int].id == person);
                } else {
                    let k = choose|k: int|
                        0 <= k < cand_pr@.len() && (#[trigger] cand_pr@[k]).person == p
                            && cand_pr@[k].room == r;
                    assert(k >= end as int) by {
                        if k < start as int {
                            assert(spec_stage1_edge_lt(cand_pr@[k], cand_pr@[start as int]));
                        }
                    }
                    assert(end < cand_pr@.len());
                    if k > end as int {
                        assert(spec_stage1_edge_lt(cand_pr@[end as int], cand_pr@[k]));
                    }
                    assert(p >= cand_pr@[end as int].person);
                    assert(false);
                }
            }
        }
        start = end;
    }

    (cand_pr, cand_stats)
}

/// Runs Stage 1 per-room capping (`filter.max_people_per_room`) and returns
/// surviving edges strictly sorted by `(person, room)`.
fn run_stage1_caps(
    Ghost(accounts): Ghost<Seq<AccountObs>>,
    Ghost(rm): Ghost<Seq<RoomObsModel>>,
    Ghost(people): Ghost<Seq<PersonObs>>,
    cand_rp: &[Pair],
    cand_msgs: &[u64],
    cand_stats: &[PersonScore],
    filter: &Filter,
) -> (stage1_sorted: Vec<Stage1Edge>)
    requires
        spec_pairs_sorted(cand_rp@),
        cand_msgs@.len() == cand_rp@.len(),
        forall|r: u64, p: u64|
            #![trigger cand_rp@.contains(Pair { first: r, second: p })]
            #![trigger spec_cand_person_edge(accounts, rm, people, *filter, p, r)]
            cand_rp@.contains(Pair { first: r, second: p }) <==> spec_cand_person_edge(
                accounts,
                rm,
                people,
                *filter,
                p,
                r,
            ),
        forall|i: int|
            0 <= i < cand_rp@.len() ==> (#[trigger] cand_msgs@[i]) == spec_person_room_msgs(
                accounts,
                rm,
                people,
                cand_rp@[i].second,
                cand_rp@[i].first,
            ),
        spec_person_scores_by_id(cand_stats@),
        forall|i: int|
            0 <= i < cand_stats@.len() ==> (#[trigger] cand_stats@[i]).rooms as nat
                == spec_person_cand_room_count(accounts, rm, people, *filter, cand_stats@[i].id),
        forall|p: u64, r: u64|
            #![trigger spec_cand_person_edge(accounts, rm, people, *filter, p, r)]
            spec_cand_person_edge(accounts, rm, people, *filter, p, r) ==> exists|i: int|
                0 <= i < cand_stats@.len() && (#[trigger] cand_stats@[i]).id == p,
    ensures
        spec_stage1_edges_sorted(stage1_sorted@),
        forall|i: int|
            0 <= i < stage1_sorted@.len() ==> {
                let e = #[trigger] stage1_sorted@[i];
                &&& spec_stage1_edge(accounts, rm, people, *filter, e.person, e.room)
                &&& e.msgs == spec_person_room_msgs(accounts, rm, people, e.person, e.room)
            },
        forall|p: u64, r: u64|
            #![trigger spec_stage1_edge(accounts, rm, people, *filter, p, r)]
            spec_stage1_edge(accounts, rm, people, *filter, p, r) ==> exists|i: int|
                0 <= i < stage1_sorted@.len() && (#[trigger] stage1_sorted@[i]).person == p
                    && stage1_sorted@[i].room == r,
{
    let mut stage1_raw: Vec<Stage1Edge> = Vec::new();
    let mut start: usize = 0;
    while start < cand_rp.len()
        invariant
            start <= cand_rp@.len(),
            spec_pairs_sorted(cand_rp@),
            cand_msgs@.len() == cand_rp@.len(),
            start > 0 && start < cand_rp@.len() ==> cand_rp@[start - 1].first
                < cand_rp@[start as int].first,
            forall|r: u64, p: u64|
                #![trigger cand_rp@.contains(Pair { first: r, second: p })]
                #![trigger spec_cand_person_edge(accounts, rm, people, *filter, p, r)]
                cand_rp@.contains(Pair { first: r, second: p }) <==> spec_cand_person_edge(
                    accounts,
                    rm,
                    people,
                    *filter,
                    p,
                    r,
                ),
            forall|i: int|
                0 <= i < cand_rp@.len() ==> (#[trigger] cand_msgs@[i]) == spec_person_room_msgs(
                    accounts,
                    rm,
                    people,
                    cand_rp@[i].second,
                    cand_rp@[i].first,
                ),
            spec_person_scores_by_id(cand_stats@),
            forall|i: int|
                0 <= i < cand_stats@.len() ==> (#[trigger] cand_stats@[i]).rooms as nat
                    == spec_person_cand_room_count(
                    accounts,
                    rm,
                    people,
                    *filter,
                    cand_stats@[i].id,
                ),
            forall|p: u64, r: u64|
                #![trigger spec_cand_person_edge(accounts, rm, people, *filter, p, r)]
                spec_cand_person_edge(accounts, rm, people, *filter, p, r) ==> exists|i: int|
                    0 <= i < cand_stats@.len() && (#[trigger] cand_stats@[i]).id == p,
            spec_stage1_edges_distinct(stage1_raw@),
            forall|i: int|
                0 <= i < stage1_raw@.len() ==> {
                    let e = #[trigger] stage1_raw@[i];
                    &&& spec_stage1_edge(accounts, rm, people, *filter, e.person, e.room)
                    &&& e.msgs == spec_person_room_msgs(accounts, rm, people, e.person, e.room)
                    &&& (start < cand_rp@.len() ==> e.room < cand_rp@[start as int].first)
                },
            forall|p: u64, r: u64|
                #![trigger spec_stage1_edge(accounts, rm, people, *filter, p, r)]
                spec_stage1_edge(accounts, rm, people, *filter, p, r) && (start < cand_rp@.len()
                    ==> r < cand_rp@[start as int].first) ==> exists|i: int|
                    0 <= i < stage1_raw@.len() && (#[trigger] stage1_raw@[i]).person == p
                        && stage1_raw@[i].room == r,
        decreases cand_rp@.len() - start,
    {
        let room = cand_rp[start].first;
        let mut group: Vec<PersonScore> = Vec::new();
        let mut end: usize = start;
        while end < cand_rp.len() && cand_rp[end].first == room
            invariant
                start <= end <= cand_rp@.len(),
                spec_pairs_sorted(cand_rp@),
                cand_msgs@.len() == cand_rp@.len(),
                forall|r: u64, p: u64|
                    #![trigger cand_rp@.contains(Pair { first: r, second: p })]
                    #![trigger spec_cand_person_edge(accounts, rm, people, *filter, p, r)]
                    cand_rp@.contains(Pair { first: r, second: p }) <==> spec_cand_person_edge(
                        accounts,
                        rm,
                        people,
                        *filter,
                        p,
                        r,
                    ),
                spec_person_scores_by_id(cand_stats@),
                forall|i: int|
                    0 <= i < cand_stats@.len() ==> (#[trigger] cand_stats@[i]).rooms as nat
                        == spec_person_cand_room_count(
                        accounts,
                        rm,
                        people,
                        *filter,
                        cand_stats@[i].id,
                    ),
                forall|p: u64, r: u64|
                    #![trigger spec_cand_person_edge(accounts, rm, people, *filter, p, r)]
                    spec_cand_person_edge(accounts, rm, people, *filter, p, r) ==> exists|i: int|
                        0 <= i < cand_stats@.len() && (#[trigger] cand_stats@[i]).id == p,
                room == cand_rp@[start as int].first,
                forall|k: int| start <= k < end ==> (#[trigger] cand_rp@[k]).first == room,
                group@.len() == end - start,
                forall|t: int|
                    0 <= t < group@.len() ==> {
                        let g = #[trigger] group@[t];
                        &&& g.id == cand_rp@[start + t].second
                        &&& g.msgs == cand_msgs@[start + t]
                        &&& g.rooms as nat == spec_person_cand_room_count(
                            accounts,
                            rm,
                            people,
                            *filter,
                            g.id,
                        )
                    },
            decreases cand_rp@.len() - end,
        {
            let p = cand_rp[end].second;
            proof {
                assert(cand_rp@.contains(Pair { first: room, second: p })) by {
                    assert(cand_rp@[end as int] == (Pair { first: room, second: p }));
                }
                assert(spec_cand_person_edge(accounts, rm, people, *filter, p, room));
            }
            let rooms = if let Some(ci) = binary_search_person_score_id(cand_stats, p) {
                cand_stats[ci].rooms
            } else {
                proof {
                    assert(false);
                }
                0
            };
            group.push(PersonScore { id: p, msgs: cand_msgs[end], rooms });
            end += 1;
        }

        proof {
            assert(spec_person_scores_distinct(group@)) by {
                assert forall|a: int, b: int|
                    #![trigger group@[a], group@[b]]
                    0 <= a < b < group@.len() implies group@[a].id != group@[b].id by {
                    assert(spec_pair_lt(cand_rp@[start + a], cand_rp@[start + b]));
                    assert(cand_rp@[start + a].first == room && cand_rp@[start + b].first == room);
                }
            }
        }

        let ranked = sort_person_scores_desc(&group);
        proof {
            assert forall|i: int| 0 <= i < ranked@.len() implies spec_cand_person_edge(
                accounts,
                rm,
                people,
                *filter,
                (#[trigger] ranked@[i]).id,
                room,
            ) && ranked@[i].msgs == spec_person_room_msgs(accounts, rm, people, ranked@[i].id, room)
                && ranked@[i].rooms as nat == spec_person_cand_room_count(
                accounts,
                rm,
                people,
                *filter,
                ranked@[i].id,
            ) by {
                assert(ranked@.contains(ranked@[i]));
                assert(group@.contains(ranked@[i]));
                let t = choose|t: int| 0 <= t < group@.len() && group@[t] == ranked@[i];
                assert(cand_rp@[start + t] == (Pair { first: room, second: ranked@[i].id }));
                assert(cand_rp@.contains(Pair { first: room, second: ranked@[i].id }));
            }
            assert forall|p: u64|
                #![trigger spec_cand_person_edge(accounts, rm, people, *filter, p, room)]
                spec_cand_person_edge(accounts, rm, people, *filter, p, room) implies exists|i: int|

                0 <= i < ranked@.len() && (#[trigger] ranked@[i]).id == p by {
                assert(cand_rp@.contains(Pair { first: room, second: p }));
                let k = choose|k: int|
                    0 <= k < cand_rp@.len() && cand_rp@[k] == (Pair { first: room, second: p });
                if k < start as int {
                    assert(start > 0);
                    if k < start - 1 {
                        assert(spec_pair_lt(cand_rp@[k], cand_rp@[start - 1]));
                    }
                    assert(cand_rp@[k].first <= cand_rp@[start - 1].first);
                    assert(cand_rp@[start - 1].first < room);
                    assert(false);
                }
                if k >= end as int {
                    assert(end < cand_rp@.len());
                    assert(cand_rp@[start as int].first <= cand_rp@[end as int].first) by {
                        if start < end {
                            assert(spec_pair_lt(cand_rp@[start as int], cand_rp@[end as int]));
                        }
                    }
                    assert(cand_rp@[end as int].first > room);
                    if k > end as int {
                        assert(spec_pair_lt(cand_rp@[end as int], cand_rp@[k]));
                    }
                    assert(false);
                }
                let t = k - start;
                assert(group@[t].id == p);
                assert(group@.contains(group@[t]));
                assert(ranked@.contains(group@[t]));
                let i = choose|i: int| 0 <= i < ranked@.len() && ranked@[i] == group@[t];
                assert(ranked@[i].id == p);
            }
            lemma_stage1_ranked_outranking(accounts, rm, people, *filter, room, ranked@);
        }

        let keep = if ranked.len() < filter.max_people_per_room {
            ranked.len()
        } else {
            filter.max_people_per_room
        };
        let ghost prev_raw = stage1_raw@;
        let mut ji: usize = 0;
        while ji < keep
            invariant
                ji <= keep <= ranked@.len(),
                keep <= filter.max_people_per_room,
                end <= cand_rp@.len(),
                start < end,
                spec_pairs_sorted(cand_rp@),
                room == cand_rp@[start as int].first,
                end < cand_rp@.len() ==> room < cand_rp@[end as int].first,
                super::people_sort::spec_person_scores_desc(ranked@),
                forall|i: int|
                    0 <= i < ranked@.len() ==> {
                        &&& spec_cand_person_edge(
                            accounts,
                            rm,
                            people,
                            *filter,
                            (#[trigger] ranked@[i]).id,
                            room,
                        )
                        &&& ranked@[i].msgs == spec_person_room_msgs(
                            accounts,
                            rm,
                            people,
                            ranked@[i].id,
                            room,
                        )
                        &&& super::spec_room_outranking_set(
                            accounts,
                            rm,
                            people,
                            *filter,
                            room,
                            ranked@[i].id,
                        ).len() == i as nat
                    },
                stage1_raw@.len() == prev_raw.len() + ji,
                forall|t: int|
                    0 <= t < prev_raw.len() ==> stage1_raw@[t] == (#[trigger] prev_raw[t]),
                forall|t: int|
                    #![trigger ranked@[t]]
                    0 <= t < ji ==> stage1_raw@[prev_raw.len() + t] == (Stage1Edge {
                        person: ranked@[t].id,
                        room,
                        msgs: ranked@[t].msgs,
                    }),
                spec_stage1_edges_distinct(prev_raw),
                forall|t: int| 0 <= t < prev_raw.len() ==> (#[trigger] prev_raw[t]).room < room,
            decreases keep - ji,
        {
            let ps = ranked[ji];
            stage1_raw.push(Stage1Edge { person: ps.id, room, msgs: ps.msgs });
            ji += 1;
        }

        proof {
            if end < cand_rp@.len() {
                assert(spec_pair_lt(cand_rp@[end - 1], cand_rp@[end as int]));
                assert(cand_rp@[end - 1].first == room);
                assert(room < cand_rp@[end as int].first);
            }
            assert(spec_stage1_edges_distinct(stage1_raw@)) by {
                assert forall|a: int, b: int|
                    #![trigger stage1_raw@[a], stage1_raw@[b]]
                    0 <= a < b < stage1_raw@.len() implies (stage1_raw@[a].person
                    != stage1_raw@[b].person || stage1_raw@[a].room != stage1_raw@[b].room) by {
                    if b < prev_raw.len() {
                        assert(stage1_raw@[a] == prev_raw[a] && stage1_raw@[b] == prev_raw[b]);
                    } else if a < prev_raw.len() {
                        let tb = b - prev_raw.len();
                        assert(stage1_raw@[a] == prev_raw[a]);
                        assert(stage1_raw@[a].room < room);
                        assert(stage1_raw@[prev_raw.len() + tb] == (Stage1Edge {
                            person: ranked@[tb].id,
                            room,
                            msgs: ranked@[tb].msgs,
                        }));
                        assert(stage1_raw@[b].room == room);
                    } else {
                        let ia = a - prev_raw.len();
                        let ib = b - prev_raw.len();
                        assert(stage1_raw@[prev_raw.len() + ia] == (Stage1Edge {
                            person: ranked@[ia].id,
                            room,
                            msgs: ranked@[ia].msgs,
                        }));
                        assert(stage1_raw@[prev_raw.len() + ib] == (Stage1Edge {
                            person: ranked@[ib].id,
                            room,
                            msgs: ranked@[ib].msgs,
                        }));
                        assert(super::spec_better_person(
                            ranked@[ia].msgs,
                            ranked@[ia].rooms as nat,
                            ranked@[ia].id,
                            ranked@[ib].msgs,
                            ranked@[ib].rooms as nat,
                            ranked@[ib].id,
                        ));
                    }
                }
            }
            assert forall|i: int| 0 <= i < stage1_raw@.len() implies {
                let e = #[trigger] stage1_raw@[i];
                &&& spec_stage1_edge(accounts, rm, people, *filter, e.person, e.room)
                &&& e.msgs == spec_person_room_msgs(accounts, rm, people, e.person, e.room)
                &&& (end < cand_rp@.len() ==> e.room < cand_rp@[end as int].first)
            } by {
                if i < prev_raw.len() {
                    assert(stage1_raw@[i] == prev_raw[i]);
                } else {
                    let t = i - prev_raw.len();
                    assert(stage1_raw@[prev_raw.len() + t] == (Stage1Edge {
                        person: ranked@[t].id,
                        room,
                        msgs: ranked@[t].msgs,
                    }));
                    assert(stage1_raw@[i].person == ranked@[t].id && stage1_raw@[i].room == room);
                }
            }
            assert forall|p: u64, r: u64|
                #![trigger spec_stage1_edge(accounts, rm, people, *filter, p, r)]
                spec_stage1_edge(accounts, rm, people, *filter, p, r) && (end < cand_rp@.len() ==> r
                    < cand_rp@[end as int].first) implies exists|i: int|
                0 <= i < stage1_raw@.len() && (#[trigger] stage1_raw@[i]).person == p
                    && stage1_raw@[i].room == r by {
                if r < room {
                    let i = choose|i: int|
                        0 <= i < prev_raw.len() && (#[trigger] prev_raw[i]).person == p
                            && prev_raw[i].room == r;
                    assert(stage1_raw@[i] == prev_raw[i]);
                } else if r == room {
                    assert(spec_cand_person_edge(accounts, rm, people, *filter, p, room));
                    let t = choose|t: int|
                        0 <= t < ranked@.len() && (#[trigger] ranked@[t]).id == p;
                    assert(t < filter.max_people_per_room);
                    assert(t < keep as int);
                    assert(stage1_raw@[prev_raw.len() + t].person == p && stage1_raw@[prev_raw.len()
                        + t].room == room);
                } else {
                    assert(cand_rp@.contains(Pair { first: r, second: p }));
                    let k = choose|k: int|
                        0 <= k < cand_rp@.len() && cand_rp@[k] == (Pair { first: r, second: p });
                    assert(k >= end as int) by {
                        if k < start as int {
                            assert(spec_pair_lt(cand_rp@[k], cand_rp@[start as int]));
                        }
                    }
                    assert(end < cand_rp@.len());
                    if k > end as int {
                        assert(spec_pair_lt(cand_rp@[end as int], cand_rp@[k]));
                    }
                    assert(r >= cand_rp@[end as int].first);
                    assert(false);
                }
            }
        }
        start = end;
    }

    let stage1_sorted = sort_stage1_edges(&stage1_raw);
    proof {
        assert forall|i: int| 0 <= i < stage1_sorted@.len() implies {
            let e = #[trigger] stage1_sorted@[i];
            &&& spec_stage1_edge(accounts, rm, people, *filter, e.person, e.room)
            &&& e.msgs == spec_person_room_msgs(accounts, rm, people, e.person, e.room)
        } by {
            assert(stage1_sorted@.contains(stage1_sorted@[i]));
            assert(stage1_raw@.contains(stage1_sorted@[i]));
            let k = choose|k: int|
                0 <= k < stage1_raw@.len() && stage1_raw@[k] == stage1_sorted@[i];
            assert(stage1_raw@[k] == stage1_sorted@[i]);
        }
        assert forall|p: u64, r: u64|
            #![trigger spec_stage1_edge(accounts, rm, people, *filter, p, r)]
            spec_stage1_edge(accounts, rm, people, *filter, p, r) implies exists|i: int|
            0 <= i < stage1_sorted@.len() && (#[trigger] stage1_sorted@[i]).person == p
                && stage1_sorted@[i].room == r by {
            let k = choose|k: int|
                0 <= k < stage1_raw@.len() && (#[trigger] stage1_raw@[k]).person == p
                    && stage1_raw@[k].room == r;
            assert(stage1_raw@.contains(stage1_raw@[k]));
            assert(stage1_sorted@.contains(stage1_raw@[k]));
            let i = choose|i: int|
                0 <= i < stage1_sorted@.len() && stage1_sorted@[i] == stage1_raw@[k];
            assert(stage1_sorted@[i].person == p && stage1_sorted@[i].room == r);
        }
    }
    stage1_sorted
}

/// Runs Stage 2 global capping (`filter.max_people_total`) and returns emitted
/// persons strictly ascending by `id` with their peak candidate activity and
/// candidate room count.
fn run_stage2_caps(
    Ghost(accounts): Ghost<Seq<AccountObs>>,
    Ghost(rm): Ghost<Seq<RoomObsModel>>,
    Ghost(people): Ghost<Seq<PersonObs>>,
    stage1_sorted: &[Stage1Edge],
    cand_stats: &[PersonScore],
    filter: &Filter,
) -> (emitted_people: Vec<PersonScore>)
    requires
        spec_stage1_edges_sorted(stage1_sorted@),
        forall|i: int|
            0 <= i < stage1_sorted@.len() ==> {
                let e = #[trigger] stage1_sorted@[i];
                &&& spec_stage1_edge(accounts, rm, people, *filter, e.person, e.room)
                &&& e.msgs == spec_person_room_msgs(accounts, rm, people, e.person, e.room)
            },
        forall|p: u64, r: u64|
            #![trigger spec_stage1_edge(accounts, rm, people, *filter, p, r)]
            spec_stage1_edge(accounts, rm, people, *filter, p, r) ==> exists|i: int|
                0 <= i < stage1_sorted@.len() && (#[trigger] stage1_sorted@[i]).person == p
                    && stage1_sorted@[i].room == r,
        spec_person_scores_by_id(cand_stats@),
        forall|i: int|
            0 <= i < cand_stats@.len() ==> {
                let s = #[trigger] cand_stats@[i];
                &&& s.msgs == spec_cand_person_msgs(accounts, rm, people, *filter, s.id)
                &&& s.rooms as nat == spec_person_cand_room_count(
                    accounts,
                    rm,
                    people,
                    *filter,
                    s.id,
                )
            },
        forall|p: u64, r: u64|
            #![trigger spec_cand_person_edge(accounts, rm, people, *filter, p, r)]
            spec_cand_person_edge(accounts, rm, people, *filter, p, r) ==> exists|i: int|
                0 <= i < cand_stats@.len() && (#[trigger] cand_stats@[i]).id == p,
    ensures
        spec_person_scores_by_id(emitted_people@),
        forall|i: int|
            0 <= i < emitted_people@.len() ==> {
                let e = #[trigger] emitted_people@[i];
                &&& spec_emitted_person(accounts, rm, people, *filter, e.id)
                &&& e.msgs == spec_cand_person_msgs(accounts, rm, people, *filter, e.id)
                &&& e.rooms as nat == spec_person_cand_room_count(
                    accounts,
                    rm,
                    people,
                    *filter,
                    e.id,
                )
            },
        forall|p: u64|
            #![trigger spec_emitted_person(accounts, rm, people, *filter, p)]
            spec_emitted_person(accounts, rm, people, *filter, p) ==> exists|i: int|
                0 <= i < emitted_people@.len() && (#[trigger] emitted_people@[i]).id == p,
{
    let mut stage1_people: Vec<PersonScore> = Vec::new();
    let mut start: usize = 0;
    while start < stage1_sorted.len()
        invariant
            start <= stage1_sorted@.len(),
            spec_stage1_edges_sorted(stage1_sorted@),
            start > 0 && start < stage1_sorted@.len() ==> stage1_sorted@[start - 1].person
                < stage1_sorted@[start as int].person,
            forall|i: int|
                0 <= i < stage1_sorted@.len() ==> {
                    let e = #[trigger] stage1_sorted@[i];
                    &&& spec_stage1_edge(accounts, rm, people, *filter, e.person, e.room)
                    &&& e.msgs == spec_person_room_msgs(accounts, rm, people, e.person, e.room)
                },
            forall|p: u64, r: u64|
                #![trigger spec_stage1_edge(accounts, rm, people, *filter, p, r)]
                spec_stage1_edge(accounts, rm, people, *filter, p, r) ==> exists|i: int|
                    0 <= i < stage1_sorted@.len() && (#[trigger] stage1_sorted@[i]).person == p
                        && stage1_sorted@[i].room == r,
            spec_person_scores_by_id(cand_stats@),
            forall|i: int|
                0 <= i < cand_stats@.len() ==> {
                    let s = #[trigger] cand_stats@[i];
                    &&& s.msgs == spec_cand_person_msgs(accounts, rm, people, *filter, s.id)
                    &&& s.rooms as nat == spec_person_cand_room_count(
                        accounts,
                        rm,
                        people,
                        *filter,
                        s.id,
                    )
                },
            forall|p: u64, r: u64|
                #![trigger spec_cand_person_edge(accounts, rm, people, *filter, p, r)]
                spec_cand_person_edge(accounts, rm, people, *filter, p, r) ==> exists|i: int|
                    0 <= i < cand_stats@.len() && (#[trigger] cand_stats@[i]).id == p,
            spec_person_scores_by_id(stage1_people@),
            stage1_people@.len() > 0 && start < stage1_sorted@.len() ==> stage1_people@.last().id
                < stage1_sorted@[start as int].person,
            forall|i: int|
                0 <= i < stage1_people@.len() ==> {
                    let e = #[trigger] stage1_people@[i];
                    &&& spec_stage1_person(accounts, rm, people, *filter, e.id)
                    &&& e.msgs == spec_cand_person_msgs(accounts, rm, people, *filter, e.id)
                    &&& e.rooms as nat == spec_person_cand_room_count(
                        accounts,
                        rm,
                        people,
                        *filter,
                        e.id,
                    )
                },
            forall|p: u64|
                #![trigger spec_stage1_person(accounts, rm, people, *filter, p)]
                spec_stage1_person(accounts, rm, people, *filter, p) && (start
                    < stage1_sorted@.len() ==> p < stage1_sorted@[start as int].person) ==> exists|
                    i: int,
                |
                    0 <= i < stage1_people@.len() && (#[trigger] stage1_people@[i]).id == p,
        decreases stage1_sorted@.len() - start,
    {
        let person = stage1_sorted[start].person;
        let mut end: usize = start + 1;
        while end < stage1_sorted.len() && stage1_sorted[end].person == person
            invariant
                start < end <= stage1_sorted@.len(),
                spec_stage1_edges_sorted(stage1_sorted@),
                person == stage1_sorted@[start as int].person,
                forall|k: int| start <= k < end ==> (#[trigger] stage1_sorted@[k]).person == person,
            decreases stage1_sorted@.len() - end,
        {
            end += 1;
        }

        proof {
            if end < stage1_sorted@.len() {
                assert(spec_stage1_edge_lt(stage1_sorted@[end - 1], stage1_sorted@[end as int]));
                assert(person < stage1_sorted@[end as int].person);
            }
            let r0 = stage1_sorted@[start as int].room;
            assert(spec_stage1_edge(accounts, rm, people, *filter, person, r0));
            assert(spec_cand_person_edge(accounts, rm, people, *filter, person, r0));
            let k0 = choose|k0: int|
                0 <= k0 < people.len() && super::spec_account_observes_room(
                    accounts,
                    rm,
                    (#[trigger] people[k0]).account,
                    r0,
                ) && people[k0].person == person && people[k0].room == r0;
            assert(people[k0].room == r0);
            assert(spec_stage1_person(accounts, rm, people, *filter, person));
        }

        let ps = if let Some(ci) = binary_search_person_score_id(cand_stats, person) {
            cand_stats[ci]
        } else {
            proof {
                assert(false);
            }
            PersonScore { id: person, msgs: 0, rooms: 0 }
        };

        let ghost prev_people = stage1_people@;
        stage1_people.push(ps);
        proof {
            assert forall|a: int, b: int|
                #![trigger stage1_people@[a], stage1_people@[b]]
                0 <= a < b < stage1_people@.len() implies stage1_people@[a].id
                < stage1_people@[b].id by {
                if b == prev_people.len() as int && a < prev_people.len() - 1 {
                    assert(prev_people[a].id < prev_people[prev_people.len() - 1].id);
                }
            }
            assert forall|p: u64|
                #![trigger spec_stage1_person(accounts, rm, people, *filter, p)]
                spec_stage1_person(accounts, rm, people, *filter, p) && (end < stage1_sorted@.len()
                    ==> p < stage1_sorted@[end as int].person) implies exists|i: int|
                0 <= i < stage1_people@.len() && (#[trigger] stage1_people@[i]).id == p by {
                if p < person {
                    let i = choose|i: int|
                        0 <= i < prev_people.len() && (#[trigger] prev_people[i]).id == p;
                    assert(stage1_people@[i] == prev_people[i]);
                } else if p == person {
                    assert(stage1_people@[prev_people.len() as int].id == person);
                } else {
                    let k0 = choose|k0: int|
                        0 <= k0 < people.len() && spec_stage1_edge(
                            accounts,
                            rm,
                            people,
                            *filter,
                            p,
                            (#[trigger] people[k0]).room,
                        );
                    let r0 = people[k0].room;
                    let k = choose|k: int|
                        0 <= k < stage1_sorted@.len() && (#[trigger] stage1_sorted@[k]).person == p
                            && stage1_sorted@[k].room == r0;
                    assert(k >= end as int) by {
                        if k < start as int {
                            assert(spec_stage1_edge_lt(
                                stage1_sorted@[k],
                                stage1_sorted@[start as int],
                            ));
                        }
                    }
                    assert(end < stage1_sorted@.len());
                    if k > end as int {
                        assert(spec_stage1_edge_lt(stage1_sorted@[end as int], stage1_sorted@[k]));
                    }
                    assert(p >= stage1_sorted@[end as int].person);
                    assert(false);
                }
            }
        }
        start = end;
    }

    proof {
        assert(spec_person_scores_distinct(stage1_people@)) by {
            assert forall|a: int, b: int|
                #![trigger stage1_people@[a], stage1_people@[b]]
                0 <= a < b < stage1_people@.len() implies stage1_people@[a].id
                != stage1_people@[b].id by {
                assert(stage1_people@[a].id < stage1_people@[b].id);
            }
        }
    }

    let ranked = sort_person_scores_desc(&stage1_people);
    proof {
        assert forall|i: int| 0 <= i < ranked@.len() implies spec_stage1_person(
            accounts,
            rm,
            people,
            *filter,
            (#[trigger] ranked@[i]).id,
        ) && ranked@[i].msgs == spec_cand_person_msgs(accounts, rm, people, *filter, ranked@[i].id)
            && ranked@[i].rooms as nat == spec_person_cand_room_count(
            accounts,
            rm,
            people,
            *filter,
            ranked@[i].id,
        ) by {
            assert(ranked@.contains(ranked@[i]));
            assert(stage1_people@.contains(ranked@[i]));
            let k = choose|k: int| 0 <= k < stage1_people@.len() && stage1_people@[k] == ranked@[i];
            assert(stage1_people@[k] == ranked@[i]);
        }
        assert forall|p: u64|
            #![trigger spec_stage1_person(accounts, rm, people, *filter, p)]
            spec_stage1_person(accounts, rm, people, *filter, p) implies exists|i: int|
            0 <= i < ranked@.len() && (#[trigger] ranked@[i]).id == p by {
            let k = choose|k: int|
                0 <= k < stage1_people@.len() && (#[trigger] stage1_people@[k]).id == p;
            assert(stage1_people@.contains(stage1_people@[k]));
            assert(ranked@.contains(stage1_people@[k]));
            let i = choose|i: int| 0 <= i < ranked@.len() && ranked@[i] == stage1_people@[k];
            assert(ranked@[i].id == p);
        }
        lemma_stage2_ranked_outranking(accounts, rm, people, *filter, ranked@);
    }

    let keep = if ranked.len() < filter.max_people_total {
        ranked.len()
    } else {
        filter.max_people_total
    };
    let mut top: Vec<PersonScore> = Vec::new();
    let mut ti: usize = 0;
    while ti < keep
        invariant
            ti <= keep <= ranked@.len(),
            keep <= filter.max_people_total,
            top@.len() == ti,
            forall|k: int| 0 <= k < ti ==> top@[k] == ranked@[k],
        decreases keep - ti,
    {
        top.push(ranked[ti]);
        ti += 1;
    }

    proof {
        assert(spec_person_scores_distinct(top@)) by {
            assert forall|a: int, b: int|
                #![trigger top@[a], top@[b]]
                0 <= a < b < top@.len() implies top@[a].id != top@[b].id by {
                assert(super::spec_better_person(
                    ranked@[a].msgs,
                    ranked@[a].rooms as nat,
                    ranked@[a].id,
                    ranked@[b].msgs,
                    ranked@[b].rooms as nat,
                    ranked@[b].id,
                ));
            }
        }
    }

    let emitted_people = sort_person_scores_by_id(&top);
    proof {
        assert forall|i: int| 0 <= i < emitted_people@.len() implies {
            let e = #[trigger] emitted_people@[i];
            &&& spec_emitted_person(accounts, rm, people, *filter, e.id)
            &&& e.msgs == spec_cand_person_msgs(accounts, rm, people, *filter, e.id)
            &&& e.rooms as nat == spec_person_cand_room_count(accounts, rm, people, *filter, e.id)
        } by {
            assert(emitted_people@.contains(emitted_people@[i]));
            assert(top@.contains(emitted_people@[i]));
            let k = choose|k: int| 0 <= k < top@.len() && top@[k] == emitted_people@[i];
            assert(ranked@[k] == emitted_people@[i]);
            assert(k < filter.max_people_total);
        }
        assert forall|p: u64|
            #![trigger spec_emitted_person(accounts, rm, people, *filter, p)]
            spec_emitted_person(accounts, rm, people, *filter, p) implies exists|i: int|
            0 <= i < emitted_people@.len() && (#[trigger] emitted_people@[i]).id == p by {
            let k = choose|k: int| 0 <= k < ranked@.len() && (#[trigger] ranked@[k]).id == p;
            assert(k < filter.max_people_total);
            assert(k < keep as int);
            assert(top@[k] == ranked@[k]);
            assert(top@.contains(top@[k]));
            assert(emitted_people@.contains(top@[k]));
            let i = choose|i: int| 0 <= i < emitted_people@.len() && emitted_people@[i] == top@[k];
            assert(emitted_people@[i].id == p);
        }
    }
    emitted_people
}

/// Builds the sorted `Person` nodes and `Person` `MemberEdge`s under `filter`.
pub(super) fn build_people(
    Ghost(accounts): Ghost<Seq<AccountObs>>,
    Ghost(rm): Ghost<Seq<RoomObsModel>>,
    idx: &ActiveIndex,
    aggs: &[RoomAgg],
    people: &[PersonObs],
    filter: &Filter,
) -> (res: (Vec<GraphNode>, Vec<MemberEdge>))
    requires
        spec_active_index_ok(accounts, *filter, *idx),
        spec_room_aggs_ok(accounts, rm, *filter, aggs@),
    ensures
        spec_nodes_sorted(spec_nodes_model(res.0@)),
        forall|i: int|
            0 <= i < res.0@.len() ==> {
                let n = #[trigger] spec_nodes_model(res.0@)[i];
                &&& n.kind == NodeKind::Person
                &&& spec_node_matches(accounts, rm, people@, *filter, n)
            },
        forall|p: u64|
            #![trigger spec_emitted_person(accounts, rm, people@, *filter, p)]
            spec_emitted_person(accounts, rm, people@, *filter, p) ==> exists|i: int|
                0 <= i < res.0@.len() && (#[trigger] spec_nodes_model(res.0@)[i]).kind
                    == NodeKind::Person && spec_nodes_model(res.0@)[i].id == p,
        spec_member_edges_sorted(res.1@),
        forall|i: int|
            0 <= i < res.1@.len() ==> {
                let e = #[trigger] res.1@[i];
                &&& e.member_kind == NodeKind::Person
                &&& spec_emitted_person_edge(accounts, rm, people@, *filter, e.member, e.room)
                &&& e.msgs_in_window == spec_person_room_msgs(
                    accounts,
                    rm,
                    people@,
                    e.member,
                    e.room,
                )
            },
        forall|p: u64, r: u64|
            #![trigger spec_emitted_person_edge(accounts, rm, people@, *filter, p, r)]
            spec_emitted_person_edge(accounts, rm, people@, *filter, p, r) ==> exists|i: int|
                0 <= i < res.1@.len() && (#[trigger] res.1@[i]).member_kind == NodeKind::Person
                    && res.1@[i].member == p && res.1@[i].room == r,
{
    if !filter.show_people || filter.max_people_per_room == 0 || filter.max_people_total == 0 {
        return (Vec::new(), Vec::new());
    }
    let person_seen_pairs = collect_person_seen_pairs(
        Ghost(accounts),
        Ghost(rm),
        Ghost(*filter),
        idx,
        aggs,
        people,
    );
    let (cand_rp, cand_msgs) = collect_cand_person_edges(
        Ghost(accounts),
        Ghost(rm),
        idx,
        aggs,
        people,
        &person_seen_pairs,
        filter,
    );
    let (cand_pr, cand_stats) = build_cand_pr_and_stats(
        Ghost(accounts),
        Ghost(rm),
        Ghost(people@),
        Ghost(*filter),
        &cand_rp,
        &cand_msgs,
    );
    let stage1_sorted = run_stage1_caps(
        Ghost(accounts),
        Ghost(rm),
        Ghost(people@),
        &cand_rp,
        &cand_msgs,
        &cand_stats,
        filter,
    );
    let emitted_people = run_stage2_caps(
        Ghost(accounts),
        Ghost(rm),
        Ghost(people@),
        &stage1_sorted,
        &cand_stats,
        filter,
    );

    let mut nodes: Vec<GraphNode> = Vec::new();
    let mut ni: usize = 0;
    while ni < emitted_people.len()
        invariant
            ni <= emitted_people@.len(),
            spec_pairs_sorted(person_seen_pairs@),
            forall|p: u64, a: u64|
                #![trigger person_seen_pairs@.contains(Pair { first: p, second: a })]
                #![trigger spec_account_observes_person(accounts, rm, people@, a, p)]
                person_seen_pairs@.contains(Pair { first: p, second: a })
                    <==> spec_account_observes_person(accounts, rm, people@, a, p),
            spec_person_scores_by_id(emitted_people@),
            forall|i: int|
                0 <= i < emitted_people@.len() ==> {
                    let e = #[trigger] emitted_people@[i];
                    &&& spec_emitted_person(accounts, rm, people@, *filter, e.id)
                    &&& e.msgs == spec_cand_person_msgs(accounts, rm, people@, *filter, e.id)
                },
            nodes@.len() == ni,
            forall|k: int|
                0 <= k < ni ==> {
                    let n = #[trigger] spec_nodes_model(nodes@)[k];
                    &&& n.kind == NodeKind::Person
                    &&& n.id == emitted_people@[k].id
                    &&& spec_node_matches(accounts, rm, people@, *filter, n)
                },
        decreases emitted_people@.len() - ni,
    {
        let ps = emitted_people[ni];
        let seen_by = extract_seconds_for_first(&person_seen_pairs, ps.id);
        let node = GraphNode {
            id: ps.id,
            kind: NodeKind::Person,
            seen_by,
            members: 0,
            msgs_in_window: ps.msgs,
            msgs_per_day_tenths: 0,
            member_score: 0,
            activity_score: 0,
        };
        let ghost prev_nodes = nodes@;
        nodes.push(node);
        proof {
            assert forall|k: int| 0 <= k < ni + 1 implies {
                let n = #[trigger] spec_nodes_model(nodes@)[k];
                &&& n.kind == NodeKind::Person
                &&& n.id == emitted_people@[k].id
                &&& spec_node_matches(accounts, rm, people@, *filter, n)
            } by {
                if k < ni as int {
                    assert(nodes@[k] == prev_nodes[k]);
                    assert(spec_nodes_model(nodes@)[k] == spec_nodes_model(prev_nodes)[k]);
                } else {
                    assert(spec_nodes_model(nodes@)[k] == node@);
                }
            }
        }
        ni += 1;
    }

    let mut edges: Vec<MemberEdge> = Vec::new();
    let mut ei: usize = 0;
    while ei < cand_pr.len()
        invariant
            ei <= cand_pr@.len(),
            spec_stage1_edges_sorted(cand_pr@),
            forall|i: int|
                0 <= i < cand_pr@.len() ==> {
                    let e = #[trigger] cand_pr@[i];
                    &&& spec_cand_person_edge(accounts, rm, people@, *filter, e.person, e.room)
                    &&& e.msgs == spec_person_room_msgs(accounts, rm, people@, e.person, e.room)
                },
            spec_person_scores_by_id(emitted_people@),
            forall|i: int|
                0 <= i < emitted_people@.len() ==> spec_emitted_person(
                    accounts,
                    rm,
                    people@,
                    *filter,
                    (#[trigger] emitted_people@[i]).id,
                ),
            forall|p: u64|
                #![trigger spec_emitted_person(accounts, rm, people@, *filter, p)]
                spec_emitted_person(accounts, rm, people@, *filter, p) ==> exists|i: int|
                    0 <= i < emitted_people@.len() && (#[trigger] emitted_people@[i]).id == p,
            spec_member_edges_sorted(edges@),
            edges@.len() > 0 && ei < cand_pr@.len() ==> (edges@.last().member
                < cand_pr@[ei as int].person || (edges@.last().member == cand_pr@[ei as int].person
                && edges@.last().room < cand_pr@[ei as int].room)),
            forall|k: int|
                0 <= k < edges@.len() ==> {
                    let e = #[trigger] edges@[k];
                    &&& e.member_kind == NodeKind::Person
                    &&& spec_emitted_person_edge(accounts, rm, people@, *filter, e.member, e.room)
                    &&& e.msgs_in_window == spec_person_room_msgs(
                        accounts,
                        rm,
                        people@,
                        e.member,
                        e.room,
                    )
                },
            forall|k: int|
                0 <= k < ei && spec_emitted_person(
                    accounts,
                    rm,
                    people@,
                    *filter,
                    (#[trigger] cand_pr@[k]).person,
                ) ==> exists|j: int|
                    0 <= j < edges@.len() && (#[trigger] edges@[j]).member_kind == NodeKind::Person
                        && edges@[j].member == cand_pr@[k].person && edges@[j].room
                        == cand_pr@[k].room,
        decreases cand_pr@.len() - ei,
    {
        let se = cand_pr[ei];
        let ghost prev_edges = edges@;
        if binary_search_person_score_id(&emitted_people, se.person).is_some() {
            let edge = MemberEdge {
                member: se.person,
                member_kind: NodeKind::Person,
                room: se.room,
                msgs_in_window: se.msgs,
            };
            edges.push(edge);
            proof {
                if ei + 1 < cand_pr@.len() {
                    assert(spec_stage1_edge_lt(cand_pr@[ei as int], cand_pr@[ei + 1]));
                }
                assert forall|a: int, b: int|
                    #![trigger edges@[a], edges@[b]]
                    0 <= a < b < edges@.len() implies spec_member_edge_lt(edges@[a], edges@[b]) by {
                    if b == prev_edges.len() as int && a < prev_edges.len() - 1 {
                        assert(spec_member_edge_lt(
                            prev_edges[a],
                            prev_edges[prev_edges.len() - 1],
                        ));
                    }
                }
                assert forall|k: int|
                    0 <= k < ei + 1 && spec_emitted_person(
                        accounts,
                        rm,
                        people@,
                        *filter,
                        (#[trigger] cand_pr@[k]).person,
                    ) implies exists|j: int|
                    0 <= j < edges@.len() && (#[trigger] edges@[j]).member_kind == NodeKind::Person
                        && edges@[j].member == cand_pr@[k].person && edges@[j].room
                        == cand_pr@[k].room by {
                    if k < ei as int {
                        let j = choose|j: int|
                            0 <= j < prev_edges.len() && (#[trigger] prev_edges[j]).member_kind
                                == NodeKind::Person && prev_edges[j].member == cand_pr@[k].person
                                && prev_edges[j].room == cand_pr@[k].room;
                        assert(edges@[j] == prev_edges[j]);
                    } else {
                        assert(edges@[prev_edges.len() as int] == edge);
                    }
                }
            }
        } else {
            proof {
                if edges@.len() > 0 && ei + 1 < cand_pr@.len() {
                    assert(spec_stage1_edge_lt(cand_pr@[ei as int], cand_pr@[ei + 1]));
                }
                assert(!spec_emitted_person(accounts, rm, people@, *filter, se.person));
            }
        }
        ei += 1;
    }

    proof {
        let nm = spec_nodes_model(nodes@);
        assert forall|a: int, b: int|
            #![trigger nm[a], nm[b]]
            0 <= a < b < nm.len() implies super::spec_node_ref_lt(
            super::NodeRef { kind: nm[a].kind, id: nm[a].id },
            super::NodeRef { kind: nm[b].kind, id: nm[b].id },
        ) by {
            assert(emitted_people@[a].id < emitted_people@[b].id);
        }
        assert forall|p: u64|
            #![trigger spec_emitted_person(accounts, rm, people@, *filter, p)]
            spec_emitted_person(accounts, rm, people@, *filter, p) implies exists|i: int|
            0 <= i < nodes@.len() && (#[trigger] spec_nodes_model(nodes@)[i]).kind
                == NodeKind::Person && spec_nodes_model(nodes@)[i].id == p by {
            let k = choose|k: int|
                0 <= k < emitted_people@.len() && (#[trigger] emitted_people@[k]).id == p;
            assert(spec_nodes_model(nodes@)[k].kind == NodeKind::Person && spec_nodes_model(
                nodes@,
            )[k].id == p);
        }
        assert forall|p: u64, r: u64|
            #![trigger spec_emitted_person_edge(accounts, rm, people@, *filter, p, r)]
            spec_emitted_person_edge(accounts, rm, people@, *filter, p, r) implies exists|i: int|
            0 <= i < edges@.len() && (#[trigger] edges@[i]).member_kind == NodeKind::Person
                && edges@[i].member == p && edges@[i].room == r by {
            let k = choose|k: int|
                0 <= k < cand_pr@.len() && (#[trigger] cand_pr@[k]).person == p && cand_pr@[k].room
                    == r;
            assert(spec_emitted_person(accounts, rm, people@, *filter, cand_pr@[k].person));
            let j = choose|j: int|
                0 <= j < edges@.len() && (#[trigger] edges@[j]).member_kind == NodeKind::Person
                    && edges@[j].member == cand_pr@[k].person && edges@[j].room == cand_pr@[k].room;
            assert(edges@[j].member_kind == NodeKind::Person && edges@[j].member == p
                && edges@[j].room == r);
        }
    }
    (nodes, edges)
}

} // verus!
