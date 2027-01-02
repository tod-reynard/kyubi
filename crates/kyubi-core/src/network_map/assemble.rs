// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Final graph assembly for [`super::build_graph`] (component 183, NM-1 to NM-9).
#![expect(
    clippy::semicolon_if_nothing_returned,
    reason = "a `proof` block that ends a unit function or branch is an expression to clippy, and verusfmt puts the semicolon clippy asks for on a line of its own"
)]
use super::edges::{build_account_edges, build_space_edges};
use super::people::build_people;
use super::rooms::{build_active_index, build_room_aggs};
use super::sort::clone_u64_slice;
use super::{
    ACTIVITY_SCORE_CEILING, AccountObs, Filter, GraphNode, MEMBER_SCORE_CEILING, MemberEdge,
    NetworkGraph, NodeKind, PersonObs, RoomObs, rate_tenths_per_day, score_log,
};
#[cfg(verus_only)]
use super::{
    NodeRef, spec_account_room_msgs, spec_build_graph_post, spec_emitted_account,
    spec_emitted_account_edge, spec_emitted_person, spec_emitted_person_edge, spec_emitted_room,
    spec_emitted_space, spec_has_node, spec_member_edge_lt, spec_member_edges_sorted,
    spec_node_matches, spec_node_ref_lt, spec_nodes_model, spec_nodes_sorted,
    spec_person_room_msgs, spec_rooms_model,
};
use vstd::prelude::*;

verus! {

/// Exec implementation of [`super::build_graph`], proving `spec_build_graph_post`.
pub(super) fn exec_build_graph(
    active_accounts: &[AccountObs],
    rooms: &[RoomObs],
    people: &[PersonObs],
    filter: &Filter,
) -> (graph: NetworkGraph)
    ensures
        spec_build_graph_post(active_accounts@, spec_rooms_model(rooms@), people@, filter@, graph@),
{
    let ghost accounts = active_accounts@;
    let ghost rm = spec_rooms_model(rooms@);
    let idx = build_active_index(active_accounts, filter);
    let aggs = build_room_aggs(Ghost(accounts), &idx, rooms, filter);
    let space_edges = build_space_edges(Ghost(accounts), &idx, rooms, &aggs, filter);
    let acct_edges = build_account_edges(Ghost(accounts), Ghost(rm), &idx, &aggs, people, filter);
    let (person_nodes, person_edges) = build_people(
        Ghost(accounts),
        Ghost(rm),
        &idx,
        &aggs,
        people,
        filter,
    );

    // 1. Account nodes (kind rank 0).
    let mut nodes: Vec<GraphNode> = Vec::new();
    let mut ai: usize = 0;
    while ai < idx.emitted_accounts.len()
        invariant
            ai <= idx.emitted_accounts@.len(),
            super::rooms::spec_active_index_ok(accounts, filter@, idx),
            nodes@.len() == ai,
            forall|k: int|
                0 <= k < ai ==> {
                    let n = #[trigger] spec_nodes_model(nodes@)[k];
                    &&& n.kind == NodeKind::Account
                    &&& n.id == idx.emitted_accounts@[k]
                    &&& spec_node_matches(accounts, rm, people@, filter@, n)
                },
        decreases idx.emitted_accounts@.len() - ai,
    {
        let acct = idx.emitted_accounts[ai];
        let seen_by: Vec<u64> = vec![acct];
        let node = GraphNode {
            id: acct,
            kind: NodeKind::Account,
            seen_by,
            members: 0,
            msgs_in_window: 0,
            msgs_per_day_tenths: 0,
            member_score: 0,
            activity_score: 0,
        };
        let ghost prev = nodes@;
        nodes.push(node);
        proof {
            assert(idx.emitted_accounts@.contains(acct));
            assert(seen_by@ =~= seq![acct]);
            assert(spec_node_matches(accounts, rm, people@, filter@, node@));
            assert forall|k: int| 0 <= k < ai + 1 implies {
                let n = #[trigger] spec_nodes_model(nodes@)[k];
                &&& n.kind == NodeKind::Account
                &&& n.id == idx.emitted_accounts@[k]
                &&& spec_node_matches(accounts, rm, people@, filter@, n)
            } by {
                if k < ai as int {
                    assert(nodes@[k] == prev[k]);
                    assert(spec_nodes_model(nodes@)[k] == spec_nodes_model(prev)[k]);
                } else {
                    assert(spec_nodes_model(nodes@)[k] == node@);
                }
            }
        }
        ai += 1;
    }
    let ghost acct_end = nodes@.len();
    proof {
        let nm = spec_nodes_model(nodes@);
        assert(spec_nodes_sorted(nm)) by {
            assert forall|p: int, q: int|
                #![trigger nm[p], nm[q]]
                0 <= p < q < nm.len() implies spec_node_ref_lt(
                NodeRef { kind: nm[p].kind, id: nm[p].id },
                NodeRef { kind: nm[q].kind, id: nm[q].id },
            ) by {
                assert(idx.emitted_accounts@[p] < idx.emitted_accounts@[q]);
            }
        }
        assert forall|a: u64|
            #![trigger spec_emitted_account(accounts, filter@, a)]
            spec_emitted_account(accounts, filter@, a) implies spec_has_node(
            nm,
            NodeKind::Account,
            a,
        ) by {
            assert(idx.emitted_accounts@.contains(a));
            let k = choose|k: int|
                0 <= k < idx.emitted_accounts@.len() && idx.emitted_accounts@[k] == a;
            assert(nm[k].kind == NodeKind::Account && nm[k].id == a);
        }
    }

    // 2. Space nodes (kind rank 1).
    let mut si: usize = 0;
    while si < aggs.len()
        invariant
            si <= aggs@.len(),
            rm == spec_rooms_model(rooms@),
            super::rooms::spec_room_aggs_ok(accounts, rm, filter@, aggs@),
            acct_end <= nodes@.len(),
            spec_nodes_sorted(spec_nodes_model(nodes@)),
            forall|k: int|
                0 <= k < nodes@.len() ==> spec_node_matches(
                    accounts,
                    rm,
                    people@,
                    filter@,
                    #[trigger] spec_nodes_model(nodes@)[k],
                ),
            forall|k: int|
                0 <= k < nodes@.len() ==> ((#[trigger] spec_nodes_model(nodes@)[k]).kind
                    == NodeKind::Account || (spec_nodes_model(nodes@)[k].kind == NodeKind::Space
                    && (si < aggs@.len() ==> spec_nodes_model(nodes@)[k].id
                    < aggs@[si as int].room))),
            forall|a: u64|
                #![trigger spec_emitted_account(accounts, filter@, a)]
                spec_emitted_account(accounts, filter@, a) ==> spec_has_node(
                    spec_nodes_model(nodes@),
                    NodeKind::Account,
                    a,
                ),
            forall|k: int|
                0 <= k < si && (#[trigger] aggs@[k]).emitted && aggs@[k].is_space ==> spec_has_node(
                    spec_nodes_model(nodes@),
                    NodeKind::Space,
                    aggs@[k].room,
                ),
        decreases aggs@.len() - si,
    {
        if aggs[si].emitted && aggs[si].is_space {
            let seen_by = clone_u64_slice(&aggs[si].seen_by);
            let member_score = score_log(aggs[si].members, MEMBER_SCORE_CEILING);
            let node = GraphNode {
                id: aggs[si].room,
                kind: NodeKind::Space,
                seen_by,
                members: aggs[si].members,
                msgs_in_window: aggs[si].msgs_in_window,
                msgs_per_day_tenths: 0,
                member_score,
                activity_score: 0,
            };
            let ghost prev = nodes@;
            let ghost prev_nm = spec_nodes_model(prev);
            nodes.push(node);
            proof {
                let nm = spec_nodes_model(nodes@);
                assert(spec_node_matches(accounts, rm, people@, filter@, node@));
                assert forall|k: int| 0 <= k < prev.len() implies nm[k] == prev_nm[k] by {
                    assert(nodes@[k] == prev[k]);
                }
                assert(nm[prev.len() as int] == node@);
                if si + 1 < aggs@.len() {
                    assert(aggs@[si as int].room < aggs@[si + 1].room);
                }
                assert(spec_nodes_sorted(nm)) by {
                    assert forall|p: int, q: int|
                        #![trigger nm[p], nm[q]]
                        0 <= p < q < nm.len() implies spec_node_ref_lt(
                        NodeRef { kind: nm[p].kind, id: nm[p].id },
                        NodeRef { kind: nm[q].kind, id: nm[q].id },
                    ) by {
                        if q < prev.len() {
                            assert(nm[p] == prev_nm[p] && nm[q] == prev_nm[q]);
                        }
                    }
                }
                assert forall|a: u64|
                    #![trigger spec_emitted_account(accounts, filter@, a)]
                    spec_emitted_account(accounts, filter@, a) implies spec_has_node(
                    nm,
                    NodeKind::Account,
                    a,
                ) by {
                    let k = choose|k: int|
                        0 <= k < prev_nm.len() && (#[trigger] prev_nm[k]).kind == NodeKind::Account
                            && prev_nm[k].id == a;
                    assert(nm[k] == prev_nm[k]);
                }
                assert forall|k: int|
                    0 <= k < si + 1 && (#[trigger] aggs@[k]).emitted
                        && aggs@[k].is_space implies spec_has_node(
                    nm,
                    NodeKind::Space,
                    aggs@[k].room,
                ) by {
                    if k < si as int {
                        let t = choose|t: int|
                            0 <= t < prev_nm.len() && (#[trigger] prev_nm[t]).kind
                                == NodeKind::Space && prev_nm[t].id == aggs@[k].room;
                        assert(nm[t] == prev_nm[t]);
                    } else {
                        assert(nm[prev.len() as int].kind == NodeKind::Space
                            && nm[prev.len() as int].id == aggs@[k].room);
                    }
                }
            }
        } else {
            proof {
                if si + 1 < aggs@.len() {
                    assert(aggs@[si as int].room < aggs@[si + 1].room);
                }
            }
        }
        si += 1;
    }

    // 3. Room nodes (kind rank 2).
    let mut ri: usize = 0;
    while ri < aggs.len()
        invariant
            ri <= aggs@.len(),
            rm == spec_rooms_model(rooms@),
            super::rooms::spec_room_aggs_ok(accounts, rm, filter@, aggs@),
            spec_nodes_sorted(spec_nodes_model(nodes@)),
            forall|k: int|
                0 <= k < nodes@.len() ==> spec_node_matches(
                    accounts,
                    rm,
                    people@,
                    filter@,
                    #[trigger] spec_nodes_model(nodes@)[k],
                ),
            forall|k: int|
                0 <= k < nodes@.len() ==> ((#[trigger] spec_nodes_model(nodes@)[k]).kind
                    == NodeKind::Account || spec_nodes_model(nodes@)[k].kind == NodeKind::Space || (
                spec_nodes_model(nodes@)[k].kind == NodeKind::Room && (ri < aggs@.len()
                    ==> spec_nodes_model(nodes@)[k].id < aggs@[ri as int].room))),
            forall|a: u64|
                #![trigger spec_emitted_account(accounts, filter@, a)]
                spec_emitted_account(accounts, filter@, a) ==> spec_has_node(
                    spec_nodes_model(nodes@),
                    NodeKind::Account,
                    a,
                ),
            forall|k: int|
                0 <= k < aggs@.len() && (#[trigger] aggs@[k]).emitted && aggs@[k].is_space
                    ==> spec_has_node(spec_nodes_model(nodes@), NodeKind::Space, aggs@[k].room),
            forall|k: int|
                0 <= k < ri && (#[trigger] aggs@[k]).emitted && !aggs@[k].is_space
                    ==> spec_has_node(spec_nodes_model(nodes@), NodeKind::Room, aggs@[k].room),
        decreases aggs@.len() - ri,
    {
        if aggs[ri].emitted && !aggs[ri].is_space {
            let seen_by = clone_u64_slice(&aggs[ri].seen_by);
            let rate = rate_tenths_per_day(
                aggs[ri].msgs_in_window,
                filter.window,
                aggs[ri].max_span_days,
            );
            let member_score = score_log(aggs[ri].members, MEMBER_SCORE_CEILING);
            let activity_score = score_log(rate, ACTIVITY_SCORE_CEILING);
            let node = GraphNode {
                id: aggs[ri].room,
                kind: NodeKind::Room,
                seen_by,
                members: aggs[ri].members,
                msgs_in_window: aggs[ri].msgs_in_window,
                msgs_per_day_tenths: rate,
                member_score,
                activity_score,
            };
            let ghost prev = nodes@;
            let ghost prev_nm = spec_nodes_model(prev);
            nodes.push(node);
            proof {
                let nm = spec_nodes_model(nodes@);
                assert(spec_node_matches(accounts, rm, people@, filter@, node@));
                assert forall|k: int| 0 <= k < prev.len() implies nm[k] == prev_nm[k] by {
                    assert(nodes@[k] == prev[k]);
                }
                assert(nm[prev.len() as int] == node@);
                if ri + 1 < aggs@.len() {
                    assert(aggs@[ri as int].room < aggs@[ri + 1].room);
                }
                assert(spec_nodes_sorted(nm)) by {
                    assert forall|p: int, q: int|
                        #![trigger nm[p], nm[q]]
                        0 <= p < q < nm.len() implies spec_node_ref_lt(
                        NodeRef { kind: nm[p].kind, id: nm[p].id },
                        NodeRef { kind: nm[q].kind, id: nm[q].id },
                    ) by {
                        if q < prev.len() {
                            assert(nm[p] == prev_nm[p] && nm[q] == prev_nm[q]);
                        }
                    }
                }
                assert forall|a: u64|
                    #![trigger spec_emitted_account(accounts, filter@, a)]
                    spec_emitted_account(accounts, filter@, a) implies spec_has_node(
                    nm,
                    NodeKind::Account,
                    a,
                ) by {
                    let k = choose|k: int|
                        0 <= k < prev_nm.len() && (#[trigger] prev_nm[k]).kind == NodeKind::Account
                            && prev_nm[k].id == a;
                    assert(nm[k] == prev_nm[k]);
                }
                assert forall|k: int|
                    0 <= k < aggs@.len() && (#[trigger] aggs@[k]).emitted
                        && aggs@[k].is_space implies spec_has_node(
                    nm,
                    NodeKind::Space,
                    aggs@[k].room,
                ) by {
                    let t = choose|t: int|
                        0 <= t < prev_nm.len() && (#[trigger] prev_nm[t]).kind == NodeKind::Space
                            && prev_nm[t].id == aggs@[k].room;
                    assert(nm[t] == prev_nm[t]);
                }
                assert forall|k: int|
                    0 <= k < ri + 1 && (#[trigger] aggs@[k]).emitted
                        && !aggs@[k].is_space implies spec_has_node(
                    nm,
                    NodeKind::Room,
                    aggs@[k].room,
                ) by {
                    if k < ri as int {
                        let t = choose|t: int|
                            0 <= t < prev_nm.len() && (#[trigger] prev_nm[t]).kind == NodeKind::Room
                                && prev_nm[t].id == aggs@[k].room;
                        assert(nm[t] == prev_nm[t]);
                    } else {
                        assert(nm[prev.len() as int].kind == NodeKind::Room
                            && nm[prev.len() as int].id == aggs@[k].room);
                    }
                }
            }
        } else {
            proof {
                if ri + 1 < aggs@.len() {
                    assert(aggs@[ri as int].room < aggs@[ri + 1].room);
                }
            }
        }
        ri += 1;
    }

    // 4. Person nodes (kind rank 3).
    let ghost pre_person_len = nodes@.len();
    let ghost pnm = spec_nodes_model(person_nodes@);
    let mut pi: usize = 0;
    while pi < person_nodes.len()
        invariant
            pi <= person_nodes@.len(),
            rm == spec_rooms_model(rooms@),
            pnm == spec_nodes_model(person_nodes@),
            super::rooms::spec_room_aggs_ok(accounts, rm, filter@, aggs@),
            spec_nodes_sorted(pnm),
            forall|k: int|
                0 <= k < pnm.len() ==> (#[trigger] pnm[k]).kind == NodeKind::Person
                    && spec_node_matches(accounts, rm, people@, filter@, pnm[k]),
            nodes@.len() == pre_person_len + pi,
            spec_nodes_sorted(spec_nodes_model(nodes@)),
            forall|k: int|
                0 <= k < pre_person_len ==> (#[trigger] spec_nodes_model(nodes@)[k]).kind
                    != NodeKind::Person,
            forall|k: int| 0 <= k < pi ==> spec_nodes_model(nodes@)[pre_person_len + k] == pnm[k],
            forall|k: int|
                0 <= k < nodes@.len() ==> spec_node_matches(
                    accounts,
                    rm,
                    people@,
                    filter@,
                    #[trigger] spec_nodes_model(nodes@)[k],
                ),
            forall|a: u64|
                #![trigger spec_emitted_account(accounts, filter@, a)]
                spec_emitted_account(accounts, filter@, a) ==> spec_has_node(
                    spec_nodes_model(nodes@),
                    NodeKind::Account,
                    a,
                ),
            forall|k: int|
                0 <= k < aggs@.len() && (#[trigger] aggs@[k]).emitted && aggs@[k].is_space
                    ==> spec_has_node(spec_nodes_model(nodes@), NodeKind::Space, aggs@[k].room),
            forall|k: int|
                0 <= k < aggs@.len() && (#[trigger] aggs@[k]).emitted && !aggs@[k].is_space
                    ==> spec_has_node(spec_nodes_model(nodes@), NodeKind::Room, aggs@[k].room),
        decreases person_nodes@.len() - pi,
    {
        let seen_by = clone_u64_slice(&person_nodes[pi].seen_by);
        let node = GraphNode {
            id: person_nodes[pi].id,
            kind: person_nodes[pi].kind,
            seen_by,
            members: person_nodes[pi].members,
            msgs_in_window: person_nodes[pi].msgs_in_window,
            msgs_per_day_tenths: person_nodes[pi].msgs_per_day_tenths,
            member_score: person_nodes[pi].member_score,
            activity_score: person_nodes[pi].activity_score,
        };
        let ghost prev = nodes@;
        let ghost prev_nm = spec_nodes_model(prev);
        nodes.push(node);
        proof {
            let nm = spec_nodes_model(nodes@);
            assert(node@ == pnm[pi as int]);
            assert forall|k: int| 0 <= k < prev.len() implies nm[k] == prev_nm[k] by {
                assert(nodes@[k] == prev[k]);
            }
            assert(nm[prev.len() as int] == pnm[pi as int]);
            assert(spec_nodes_sorted(nm)) by {
                assert forall|p: int, q: int|
                    #![trigger nm[p], nm[q]]
                    0 <= p < q < nm.len() implies spec_node_ref_lt(
                    NodeRef { kind: nm[p].kind, id: nm[p].id },
                    NodeRef { kind: nm[q].kind, id: nm[q].id },
                ) by {
                    if q < prev.len() {
                        assert(nm[p] == prev_nm[p] && nm[q] == prev_nm[q]);
                    } else if p >= pre_person_len {
                        assert(spec_node_ref_lt(
                            NodeRef {
                                kind: pnm[p - pre_person_len].kind,
                                id: pnm[p - pre_person_len].id,
                            },
                            NodeRef { kind: pnm[pi as int].kind, id: pnm[pi as int].id },
                        ));
                    }
                }
            }
            assert forall|a: u64|
                #![trigger spec_emitted_account(accounts, filter@, a)]
                spec_emitted_account(accounts, filter@, a) implies spec_has_node(
                nm,
                NodeKind::Account,
                a,
            ) by {
                let k = choose|k: int|
                    0 <= k < prev_nm.len() && (#[trigger] prev_nm[k]).kind == NodeKind::Account
                        && prev_nm[k].id == a;
                assert(nm[k] == prev_nm[k]);
            }
            assert forall|k: int|
                0 <= k < aggs@.len() && (#[trigger] aggs@[k]).emitted
                    && aggs@[k].is_space implies spec_has_node(
                nm,
                NodeKind::Space,
                aggs@[k].room,
            ) by {
                let t = choose|t: int|
                    0 <= t < prev_nm.len() && (#[trigger] prev_nm[t]).kind == NodeKind::Space
                        && prev_nm[t].id == aggs@[k].room;
                assert(nm[t] == prev_nm[t]);
            }
            assert forall|k: int|
                0 <= k < aggs@.len() && (#[trigger] aggs@[k]).emitted
                    && !aggs@[k].is_space implies spec_has_node(
                nm,
                NodeKind::Room,
                aggs@[k].room,
            ) by {
                let t = choose|t: int|
                    0 <= t < prev_nm.len() && (#[trigger] prev_nm[t]).kind == NodeKind::Room
                        && prev_nm[t].id == aggs@[k].room;
                assert(nm[t] == prev_nm[t]);
            }
        }
        pi += 1;
    }

    // 5. Merge account member edges (kind rank 0) + person member edges (kind rank 3).
    let mut member_edges: Vec<MemberEdge> = acct_edges;
    let ghost acct_edges_len = member_edges@.len();
    let mut pei: usize = 0;
    while pei < person_edges.len()
        invariant
            pei <= person_edges@.len(),
            rm == spec_rooms_model(rooms@),
            acct_edges_len <= member_edges@.len(),
            member_edges@.len() == acct_edges_len + pei,
            spec_member_edges_sorted(person_edges@),
            forall|k: int|
                0 <= k < person_edges@.len() ==> {
                    let e = #[trigger] person_edges@[k];
                    &&& e.member_kind == NodeKind::Person
                    &&& spec_emitted_person_edge(accounts, rm, people@, filter@, e.member, e.room)
                    &&& e.msgs_in_window == spec_person_room_msgs(
                        accounts,
                        rm,
                        people@,
                        e.member,
                        e.room,
                    )
                },
            spec_member_edges_sorted(member_edges@),
            forall|k: int|
                0 <= k < acct_edges_len ==> (#[trigger] member_edges@[k]).member_kind
                    == NodeKind::Account,
            forall|k: int| 0 <= k < pei ==> member_edges@[acct_edges_len + k] == person_edges@[k],
            forall|k: int|
                0 <= k < member_edges@.len() ==> {
                    let e = #[trigger] member_edges@[k];
                    ||| (e.member_kind == NodeKind::Account && spec_emitted_account_edge(
                        accounts,
                        rm,
                        filter@,
                        e.member,
                        e.room,
                    ) && e.msgs_in_window == spec_account_room_msgs(
                        accounts,
                        rm,
                        people@,
                        e.member,
                        e.room,
                    ))
                    ||| (e.member_kind == NodeKind::Person && spec_emitted_person_edge(
                        accounts,
                        rm,
                        people@,
                        filter@,
                        e.member,
                        e.room,
                    ) && e.msgs_in_window == spec_person_room_msgs(
                        accounts,
                        rm,
                        people@,
                        e.member,
                        e.room,
                    ))
                },
            forall|a: u64, r: u64|
                #![trigger spec_emitted_account_edge(accounts, rm, filter@, a, r)]
                spec_emitted_account_edge(accounts, rm, filter@, a, r) ==> exists|k: int|
                    0 <= k < acct_edges_len && (#[trigger] member_edges@[k]).member_kind
                        == NodeKind::Account && member_edges@[k].member == a
                        && member_edges@[k].room == r,
        decreases person_edges@.len() - pei,
    {
        let edge = person_edges[pei];
        let ghost prev = member_edges@;
        member_edges.push(edge);
        proof {
            assert forall|p: int, q: int|
                #![trigger member_edges@[p], member_edges@[q]]
                0 <= p < q < member_edges@.len() implies spec_member_edge_lt(
                member_edges@[p],
                member_edges@[q],
            ) by {
                if q < prev.len() {
                    assert(member_edges@[p] == prev[p] && member_edges@[q] == prev[q]);
                } else if p >= acct_edges_len {
                    assert(spec_member_edge_lt(
                        person_edges@[p - acct_edges_len],
                        person_edges@[pei as int],
                    ));
                }
            }
            assert forall|a: u64, r: u64|
                #![trigger spec_emitted_account_edge(accounts, rm, filter@, a, r)]
                spec_emitted_account_edge(accounts, rm, filter@, a, r) implies exists|k: int|
                0 <= k < acct_edges_len && (#[trigger] member_edges@[k]).member_kind
                    == NodeKind::Account && member_edges@[k].member == a && member_edges@[k].room
                    == r by {
                let k = choose|k: int|
                    0 <= k < acct_edges_len && (#[trigger] prev[k]).member_kind == NodeKind::Account
                        && prev[k].member == a && prev[k].room == r;
                assert(member_edges@[k] == prev[k]);
            }
        }
        pei += 1;
    }

    let graph = NetworkGraph { nodes, space_edges, member_edges };
    proof {
        let nm = spec_nodes_model(graph.nodes@);
        assert forall|r: u64|
            #![trigger spec_emitted_space(accounts, rm, filter@, r)]
            spec_emitted_space(accounts, rm, filter@, r) implies spec_has_node(
            nm,
            NodeKind::Space,
            r,
        ) by {
            let k = choose|k: int| 0 <= k < aggs@.len() && (#[trigger] aggs@[k]).room == r;
            assert(aggs@[k].emitted && aggs@[k].is_space);
        }
        assert forall|r: u64|
            #![trigger spec_emitted_room(accounts, rm, filter@, r)]
            spec_emitted_room(accounts, rm, filter@, r) implies spec_has_node(
            nm,
            NodeKind::Room,
            r,
        ) by {
            let k = choose|k: int| 0 <= k < aggs@.len() && (#[trigger] aggs@[k]).room == r;
            assert(aggs@[k].emitted && !aggs@[k].is_space);
        }
        assert forall|p: u64|
            #![trigger spec_emitted_person(accounts, rm, people@, filter@, p)]
            spec_emitted_person(accounts, rm, people@, filter@, p) implies spec_has_node(
            nm,
            NodeKind::Person,
            p,
        ) by {
            let k = choose|k: int|
                0 <= k < person_nodes@.len() && (#[trigger] pnm[k]).kind == NodeKind::Person
                    && pnm[k].id == p;
            assert(nm[pre_person_len + k] == pnm[k]);
        }
        assert forall|a: u64, r: u64|
            #![trigger spec_emitted_account_edge(accounts, rm, filter@, a, r)]
            spec_emitted_account_edge(accounts, rm, filter@, a, r) implies exists|i: int|
            0 <= i < graph.member_edges@.len() && (#[trigger] graph.member_edges@[i]).member_kind
                == NodeKind::Account && graph.member_edges@[i].member == a
                && graph.member_edges@[i].room == r by {
            let k = choose|k: int|
                0 <= k < acct_edges_len && (#[trigger] graph.member_edges@[k]).member_kind
                    == NodeKind::Account && graph.member_edges@[k].member == a
                    && graph.member_edges@[k].room == r;
            assert(0 <= k < graph.member_edges@.len());
        }
        assert forall|p: u64, r: u64|
            #![trigger spec_emitted_person_edge(accounts, rm, people@, filter@, p, r)]
            spec_emitted_person_edge(accounts, rm, people@, filter@, p, r) implies exists|i: int|
            0 <= i < graph.member_edges@.len() && (#[trigger] graph.member_edges@[i]).member_kind
                == NodeKind::Person && graph.member_edges@[i].member == p
                && graph.member_edges@[i].room == r by {
            let k = choose|k: int|
                0 <= k < person_edges@.len() && (#[trigger] person_edges@[k]).member_kind
                    == NodeKind::Person && person_edges@[k].member == p && person_edges@[k].room
                    == r;
            assert(graph.member_edges@[acct_edges_len + k] == person_edges@[k]);
        }
    }
    graph
}

} // verus!
