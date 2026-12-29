// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Verified exec implementations of the smaller `kyubi-core::network_map`
//! functions: `rate_tenths_per_day`, `score_log`, `canonical_hull_members`,
//! `open_room_decision`, and `step_selection` (component 183, NM-9 to NM-13).
#![expect(
    clippy::semicolon_if_nothing_returned,
    reason = "a `proof` block that ends a unit function or branch is an expression to clippy, and verusfmt puts the semicolon clippy asks for on a line of its own"
)]
use super::sort::{binary_search_u64, contains_u64_linear, sort_dedup_node_refs, sort_dedup_u64};
#[cfg(verus_only)]
use super::sort::{lemma_push_contains, lemma_strictly_ascending_node_refs_eq};
use super::{
    ActivityWindow, NetworkGraph, NodeKind, NodeRef, OpenDecision, SpaceEdgeKind, StepDir,
    window_days,
};
#[cfg(verus_only)]
use super::{
    lemma_bit_len_u64_bound, lemma_eligible_accounts_sound, lemma_log_units_monotone,
    lemma_nm9_score_bounds, lemma_nm10_never_picks_silently, lemma_nm11_canonical_hull_sound,
    lemma_pow2_bounds, lemma_strictly_ascending_u64_eq, spec_bit_len, spec_canonical_hull,
    spec_effective_span_days, spec_eligible_account, spec_eligible_accounts, spec_first_index_from,
    spec_has_node, spec_in_canonical_hull, spec_log_units, spec_open_room_decision, spec_pow2,
    spec_rate_tenths_per_day, spec_score_log, spec_space_nodes, spec_step_pool,
    spec_step_selection, spec_strictly_ascending_node_refs, spec_strictly_ascending_u64,
};
use vstd::prelude::*;

verus! {

/// Narrow a `u128` already proved `<= u64::MAX` to `u64`.
#[expect(clippy::cast_possible_truncation, reason = "precondition bounds x <= u64::MAX")]
fn narrow_u128_to_u64(x: u128) -> (y: u64)
    requires
        x <= u64::MAX as u128,
    ensures
        y as u128 == x,
{
    x as u64
}

/// Narrow a `u64` already proved `<= u16::MAX` to `u16`.
#[expect(clippy::cast_possible_truncation, reason = "precondition bounds x <= u16::MAX")]
fn narrow_u64_to_u16(x: u64) -> (y: u16)
    requires
        x <= u16::MAX as u64,
    ensures
        y as u64 == x,
{
    x as u16
}

/// Exec implementation of [`super::rate_tenths_per_day`].
pub(super) fn exec_rate_tenths_per_day(
    msgs: u64,
    window: ActivityWindow,
    observed_span_days: u64,
) -> (tenths: u64)
    ensures
        tenths == spec_rate_tenths_per_day(msgs, window, observed_span_days),
        msgs == 0 ==> tenths == 0,
        msgs > 0 && observed_span_days == 0 ==> (tenths as nat == if (msgs as nat) * 10
            > u64::MAX as nat {
            u64::MAX as nat
        } else {
            (msgs as nat) * 10
        }),
        ((msgs as nat) * 10) / (spec_effective_span_days(window, observed_span_days) as nat)
            <= u64::MAX as nat ==> tenths as nat == ((msgs as nat) * 10) / (
        spec_effective_span_days(window, observed_span_days) as nat),
        ((msgs as nat) * 10) / (spec_effective_span_days(window, observed_span_days) as nat)
            > u64::MAX as nat ==> tenths == u64::MAX,
{
    let w = window_days(window);
    let span: u64 = if observed_span_days == 0 {
        1
    } else if observed_span_days < w {
        observed_span_days
    } else {
        w
    };
    let num: u128 = u128::from(msgs) * 10u128;
    let den: u128 = u128::from(span);
    let raw: u128 = num / den;
    proof {
        assert(span == spec_effective_span_days(window, observed_span_days));
        assert(1 <= span <= 365);
        assert(raw as nat == ((msgs as nat) * 10nat) / (span as nat));
    }
    if raw > u128::from(u64::MAX) {
        u64::MAX
    } else {
        narrow_u128_to_u64(raw)
    }
}

/// Computes `spec_log_units(x)` in `u64` for `x > 0` (`16..=1039`).
fn log_units_exec(x: u64) -> (units: u64)
    requires
        x > 0,
    ensures
        units as nat == spec_log_units(x as nat),
        16 <= units <= 1039,
{
    proof {
        assert(spec_pow2(64) == 0x1_0000_0000_0000_0000nat) by (compute_only);
        lemma_bit_len_u64_bound(x as nat, 64);
    }
    let mut bl: u64 = 1;
    let mut p: u64 = 1;
    let mut rem: u64 = x;
    while rem > 1
        invariant
            x > 0,
            rem >= 1,
            p >= 1,
            1 <= bl <= 64,
            spec_bit_len(x as nat) <= 64,
            p as nat == spec_pow2((bl - 1) as nat),
            (rem as nat) * (p as nat) <= x as nat,
            spec_bit_len(x as nat) == (bl - 1) + spec_bit_len(rem as nat),
        decreases rem,
    {
        proof {
            lemma_pow2_bounds(rem as nat);
            assert(spec_bit_len(rem as nat) == 1 + spec_bit_len((rem / 2) as nat));
            assert(spec_bit_len((rem / 2) as nat) >= 1) by {
                lemma_pow2_bounds((rem / 2) as nat);
            }
            assert(bl + 1 <= 64);
            assert((2 * (p as nat)) <= (rem as nat) * (p as nat)) by (nonlinear_arith)
                requires
                    rem >= 2,
                    p >= 1,
            {}
            assert((((rem / 2) as nat) * (2 * (p as nat))) <= (rem as nat) * (p as nat))
                by (nonlinear_arith)
                requires
                    rem >= 2,
                    p >= 1,
            {}
            assert(spec_pow2(bl as nat) == 2 * spec_pow2((bl - 1) as nat));
        }
        rem /= 2;
        bl += 1;
        p *= 2;
    }
    proof {
        assert(rem == 1);
        assert(spec_bit_len(0) == 0);
        assert(spec_bit_len(1) == 1);
        assert(bl as nat == spec_bit_len(x as nat));
        assert(p as nat == spec_pow2((bl - 1) as nat));
        lemma_pow2_bounds(x as nat);
        assert(p <= x);
        assert((x as nat) < 2 * (p as nat));
    }
    let diff: u64 = x - p;
    let frac_u128: u128 = (u128::from(diff) * 16u128) / u128::from(p);
    proof {
        assert(frac_u128 as nat == (((x - p) as nat) * 16nat) / (p as nat));
        assert(frac_u128 <= 15) by (nonlinear_arith)
            requires
                p >= 1,
                diff < p,
                frac_u128 as nat == ((diff as nat) * 16nat) / (p as nat),
        {}
    }
    let frac: u64 = narrow_u128_to_u64(frac_u128);
    let units: u64 = 16 * bl + frac;
    proof {
        assert(units as nat == spec_log_units(x as nat));
        assert(16 <= units <= 1039);
    }
    units
}

/// Exec implementation of [`super::score_log`].
pub(super) fn exec_score_log(value: u64, ceiling: u64) -> (score: u16)
    ensures
        score == spec_score_log(value, ceiling),
        score <= 1000,
        score == 0 <==> value == 0,
        value > 0 && (ceiling == 0 || value >= ceiling) ==> score == 1000,
{
    proof {
        lemma_nm9_score_bounds(value, ceiling);
    }
    if value == 0 {
        return 0;
    }
    if ceiling == 0 || value >= ceiling {
        return 1000;
    }
    let num = log_units_exec(value);
    let den = log_units_exec(ceiling);
    proof {
        lemma_log_units_monotone(value as nat, ceiling as nat);
        assert(16 <= num <= den <= 1039);
    }
    let raw: u64 = (num * 1000) / den;
    proof {
        assert(raw <= 1000) by (nonlinear_arith)
            requires
                16 <= num,
                num <= den,
                den <= 1039,
                raw as nat == ((num as nat) * 1000nat) / (den as nat),
        {}
    }
    narrow_u64_to_u16(raw)
}

/// Exec implementation of [`super::canonical_hull_members`].
pub(super) fn exec_canonical_hull_members(graph: &NetworkGraph, space_id: u64) -> (members: Vec<
    NodeRef,
>)
    ensures
        members@ == spec_canonical_hull(graph@, space_id),
        members@.len() == 0 <==> !spec_has_node(graph@.nodes, NodeKind::Space, space_id),
        spec_strictly_ascending_node_refs(members@),
        forall|m: NodeRef|
            #![trigger members@.contains(m)]
            #![trigger spec_in_canonical_hull(graph@, space_id, m)]
            members@.contains(m) <==> spec_in_canonical_hull(graph@, space_id, m),
        forall|i: int|
            0 <= i < members@.len() ==> ((#[trigger] members@[i]).kind == NodeKind::Space
                || members@[i].kind == NodeKind::Room),
{
    let mut has_space = false;
    let mut i: usize = 0;
    while i < graph.nodes.len()
        invariant
            i <= graph.nodes@.len(),
            has_space <==> exists|k: int|
                0 <= k < i && (#[trigger] graph@.nodes[k]).kind == NodeKind::Space
                    && graph@.nodes[k].id == space_id,
        decreases graph.nodes@.len() - i,
    {
        if matches!(graph.nodes[i].kind, NodeKind::Space) && graph.nodes[i].id == space_id {
            has_space = true;
            proof {
                assert(graph@.nodes[i as int].kind == NodeKind::Space && graph@.nodes[i as int].id
                    == space_id);
            }
        }
        i += 1;
    }
    if !has_space {
        proof {
            assert(!spec_has_node(graph@.nodes, NodeKind::Space, space_id));
        }
        return Vec::new();
    }
    proof {
        assert(spec_has_node(graph@.nodes, NodeKind::Space, space_id));
    }

    let mut raw_children: Vec<u64> = Vec::new();
    let mut e: usize = 0;
    while e < graph.space_edges.len()
        invariant
            e <= graph.space_edges@.len(),
            forall|c: u64|
                #![trigger raw_children@.contains(c)]
                raw_children@.contains(c) <==> exists|k: int|
                    0 <= k < e && (#[trigger] graph@.space_edges[k]).parent == space_id
                        && graph@.space_edges[k].child == c && graph@.space_edges[k].kind
                        == SpaceEdgeKind::Canonical,
        decreases graph.space_edges@.len() - e,
    {
        let edge = graph.space_edges[e];
        if edge.parent == space_id && matches!(edge.kind, SpaceEdgeKind::Canonical) {
            let ghost prev = raw_children@;
            raw_children.push(edge.child);
            proof {
                lemma_push_contains(prev, edge.child);
                assert forall|c: u64|
                    #![trigger raw_children@.contains(c)]
                    raw_children@.contains(c) <==> exists|k: int|
                        0 <= k < e + 1 && (#[trigger] graph@.space_edges[k]).parent == space_id
                            && graph@.space_edges[k].child == c && graph@.space_edges[k].kind
                            == SpaceEdgeKind::Canonical by {
                    if raw_children@.contains(c) {
                        if prev.contains(c) {
                            let k = choose|k: int|
                                0 <= k < e && (#[trigger] graph@.space_edges[k]).parent == space_id
                                    && graph@.space_edges[k].child == c
                                    && graph@.space_edges[k].kind == SpaceEdgeKind::Canonical;
                            assert(0 <= k < e + 1);
                        } else {
                            assert(c == edge.child);
                            assert(graph@.space_edges[e as int].child == c);
                        }
                    }
                    if exists|k: int|
                        0 <= k < e + 1 && (#[trigger] graph@.space_edges[k]).parent == space_id
                            && graph@.space_edges[k].child == c && graph@.space_edges[k].kind
                            == SpaceEdgeKind::Canonical {
                        let k = choose|k: int|
                            0 <= k < e + 1 && (#[trigger] graph@.space_edges[k]).parent == space_id
                                && graph@.space_edges[k].child == c && graph@.space_edges[k].kind
                                == SpaceEdgeKind::Canonical;
                        if k < e as int {
                            assert(prev.contains(c));
                        } else {
                            assert(c == edge.child);
                        }
                    }
                }
            }
        }
        e += 1;
    }
    let canon_children = sort_dedup_u64(&raw_children);

    let mut raw_members: Vec<NodeRef> = Vec::new();
    let mut n: usize = 0;
    while n < graph.nodes.len()
        invariant
            n <= graph.nodes@.len(),
            spec_has_node(graph@.nodes, NodeKind::Space, space_id),
            spec_strictly_ascending_u64(canon_children@),
            forall|c: u64|
                #![trigger canon_children@.contains(c)]
                canon_children@.contains(c) <==> exists|k: int|
                    0 <= k < graph@.space_edges.len() && (#[trigger] graph@.space_edges[k]).parent
                        == space_id && graph@.space_edges[k].child == c
                        && graph@.space_edges[k].kind == SpaceEdgeKind::Canonical,
            forall|m: NodeRef|
                #![trigger raw_members@.contains(m)]
                raw_members@.contains(m) <==> (spec_in_canonical_hull(graph@, space_id, m)
                    && exists|k: int|
                    0 <= k < n && (#[trigger] graph@.nodes[k]).kind == m.kind && graph@.nodes[k].id
                        == m.id),
        decreases graph.nodes@.len() - n,
    {
        let kind = graph.nodes[n].kind;
        let id = graph.nodes[n].id;
        let is_self = matches!(kind, NodeKind::Space) && id == space_id;
        let is_child = matches!(kind, NodeKind::Space | NodeKind::Room) && binary_search_u64(
            &canon_children,
            id,
        ).is_some();
        let node_ref = NodeRef { kind, id };
        if is_self || is_child {
            let ghost prev = raw_members@;
            raw_members.push(node_ref);
            proof {
                assert(graph@.nodes[n as int].kind == kind && graph@.nodes[n as int].id == id);
                assert(spec_in_canonical_hull(graph@, space_id, node_ref));
                lemma_push_contains(prev, node_ref);
                assert forall|m: NodeRef|
                    #![trigger raw_members@.contains(m)]
                    raw_members@.contains(m) <==> (spec_in_canonical_hull(graph@, space_id, m)
                        && exists|k: int|
                        0 <= k < n + 1 && (#[trigger] graph@.nodes[k]).kind == m.kind
                            && graph@.nodes[k].id == m.id) by {
                    if raw_members@.contains(m) {
                        if prev.contains(m) {
                            let k = choose|k: int|
                                0 <= k < n && (#[trigger] graph@.nodes[k]).kind == m.kind
                                    && graph@.nodes[k].id == m.id;
                            assert(0 <= k < n + 1);
                        } else {
                            assert(m == node_ref);
                            assert(graph@.nodes[n as int].kind == m.kind
                                && graph@.nodes[n as int].id == m.id);
                        }
                    }
                    if spec_in_canonical_hull(graph@, space_id, m) && exists|k: int|
                        0 <= k < n + 1 && (#[trigger] graph@.nodes[k]).kind == m.kind
                            && graph@.nodes[k].id == m.id {
                        let k = choose|k: int|
                            0 <= k < n + 1 && (#[trigger] graph@.nodes[k]).kind == m.kind
                                && graph@.nodes[k].id == m.id;
                        if k < n as int {
                            assert(prev.contains(m));
                        } else {
                            assert(m == node_ref);
                        }
                    }
                }
            }
        } else {
            proof {
                assert(!spec_in_canonical_hull(graph@, space_id, node_ref));
                assert forall|m: NodeRef|
                    #![trigger raw_members@.contains(m)]
                    raw_members@.contains(m) <==> (spec_in_canonical_hull(graph@, space_id, m)
                        && exists|k: int|
                        0 <= k < n + 1 && (#[trigger] graph@.nodes[k]).kind == m.kind
                            && graph@.nodes[k].id == m.id) by {
                    if spec_in_canonical_hull(graph@, space_id, m) && exists|k: int|
                        0 <= k < n + 1 && (#[trigger] graph@.nodes[k]).kind == m.kind
                            && graph@.nodes[k].id == m.id {
                        let k = choose|k: int|
                            0 <= k < n + 1 && (#[trigger] graph@.nodes[k]).kind == m.kind
                                && graph@.nodes[k].id == m.id;
                        if k == n as int {
                            assert(m == node_ref);
                        }
                    }
                }
            }
        }
        n += 1;
    }

    let members = sort_dedup_node_refs(&raw_members);
    proof {
        lemma_nm11_canonical_hull_sound(graph@, space_id);
        assert forall|m: NodeRef|
            #![trigger members@.contains(m)]
            #![trigger spec_in_canonical_hull(graph@, space_id, m)]
            members@.contains(m) <==> spec_in_canonical_hull(graph@, space_id, m) by {
            if spec_in_canonical_hull(graph@, space_id, m) {
                assert(spec_has_node(graph@.nodes, m.kind, m.id));
            }
        }
        lemma_strictly_ascending_node_refs_eq(members@, spec_canonical_hull(graph@, space_id));
        assert forall|idx: int| 0 <= idx < members@.len() implies (#[trigger] members@[idx]).kind
            == NodeKind::Space || members@[idx].kind == NodeKind::Room by {
            assert(members@.contains(members@[idx]));
        }
    }
    members
}

/// Exec implementation of [`super::open_room_decision`].
pub(super) fn exec_open_room_decision(
    active_accounts: &[u64],
    room_seen_by: &[u64],
    account_filter: Option<u64>,
) -> (decision: OpenDecision)
    ensures
        decision@ == spec_open_room_decision(active_accounts@, room_seen_by@, account_filter),
        account_filter matches Some(a) ==> (decision == OpenDecision::OpenAs(a)
            <==> spec_eligible_account(active_accounts@, room_seen_by@, a)),
        account_filter matches Some(a) ==> (decision == OpenDecision::Unavailable
            <==> !spec_eligible_account(active_accounts@, room_seen_by@, a)),
        account_filter is None ==> (decision == OpenDecision::Unavailable <==> forall|a: u64|
            !spec_eligible_account(active_accounts@, room_seen_by@, a)),
        account_filter is None ==> (forall|a: u64|
            decision == OpenDecision::OpenAs(a) <==> (#[trigger] spec_eligible_account(
                active_accounts@,
                room_seen_by@,
                a,
            ) && forall|b: u64| #[trigger]
                spec_eligible_account(active_accounts@, room_seen_by@, b) ==> b == a)),
        decision matches OpenDecision::ChooseAccount(accts) ==> {
            &&& account_filter is None
            &&& accts@.len() >= 2
            &&& spec_strictly_ascending_u64(accts@)
            &&& forall|a: u64|
                #![trigger accts@.contains(a)]
                #![trigger spec_eligible_account(active_accounts@, room_seen_by@, a)]
                accts@.contains(a) <==> spec_eligible_account(active_accounts@, room_seen_by@, a)
        },
        account_filter is None && (exists|a: u64, b: u64|
            a != b && spec_eligible_account(active_accounts@, room_seen_by@, a)
                && spec_eligible_account(active_accounts@, room_seen_by@, b))
            ==> decision is ChooseAccount,
{
    if let Some(a) = account_filter {
        if contains_u64_linear(active_accounts, a) && contains_u64_linear(room_seen_by, a) {
            return OpenDecision::OpenAs(a);
        }
        return OpenDecision::Unavailable;
    }
    let sorted_seen = sort_dedup_u64(room_seen_by);
    let mut collected: Vec<u64> = Vec::new();
    let mut i: usize = 0;
    while i < active_accounts.len()
        invariant
            i <= active_accounts@.len(),
            spec_strictly_ascending_u64(sorted_seen@),
            forall|a: u64|
                #![trigger sorted_seen@.contains(a)]
                #![trigger room_seen_by@.contains(a)]
                sorted_seen@.contains(a) <==> room_seen_by@.contains(a),
            forall|a: u64|
                #![trigger collected@.contains(a)]
                collected@.contains(a) <==> (active_accounts@.take(i as int).contains(a)
                    && room_seen_by@.contains(a)),
        decreases active_accounts@.len() - i,
    {
        let a = active_accounts[i];
        let ghost prev = collected@;
        if binary_search_u64(&sorted_seen, a).is_some() {
            collected.push(a);
            proof {
                lemma_push_contains(prev, a);
                lemma_push_contains(active_accounts@.take(i as int), a);
                assert(active_accounts@.take(i + 1) =~= active_accounts@.take(i as int).push(a));
            }
        } else {
            proof {
                lemma_push_contains(active_accounts@.take(i as int), a);
                assert(active_accounts@.take(i + 1) =~= active_accounts@.take(i as int).push(a));
            }
        }
        i += 1;
    }

    let eligible = sort_dedup_u64(&collected);
    proof {
        assert(active_accounts@.take(active_accounts@.len() as int) =~= active_accounts@);
        lemma_eligible_accounts_sound(active_accounts@, room_seen_by@);
        lemma_strictly_ascending_u64_eq(
            eligible@,
            spec_eligible_accounts(active_accounts@, room_seen_by@),
        );
        if exists|a: u64, b: u64|
            a != b && spec_eligible_account(active_accounts@, room_seen_by@, a)
                && spec_eligible_account(active_accounts@, room_seen_by@, b) {
            let (a, b): (u64, u64) = choose|a: u64, b: u64|
                a != b && spec_eligible_account(active_accounts@, room_seen_by@, a)
                    && spec_eligible_account(active_accounts@, room_seen_by@, b);
            lemma_nm10_never_picks_silently(active_accounts@, room_seen_by@, a, b);
        }
    }

    match eligible.len() {
        0 => {
            proof {
                assert forall|a: u64|
                    !spec_eligible_account(active_accounts@, room_seen_by@, a) by {
                    if spec_eligible_account(active_accounts@, room_seen_by@, a) {
                        assert(eligible@.contains(a));
                    }
                }
            }
            OpenDecision::Unavailable
        },
        1 => {
            let only = eligible[0];
            proof {
                assert(eligible@.contains(only));
                assert(spec_eligible_account(active_accounts@, room_seen_by@, only));
                assert forall|b: u64| #[trigger]
                    spec_eligible_account(active_accounts@, room_seen_by@, b) implies b == only by {
                    assert(eligible@.contains(b));
                    let k = choose|k: int| 0 <= k < eligible@.len() && eligible@[k] == b;
                    assert(k == 0);
                }
            }
            OpenDecision::OpenAs(only)
        },
        _ => {
            proof {
                assert(eligible@[0] < eligible@[1]);
                assert(eligible@.contains(eligible@[0]));
                assert(eligible@.contains(eligible@[1]));
                assert(spec_eligible_account(active_accounts@, room_seen_by@, eligible@[0]));
                assert(spec_eligible_account(active_accounts@, room_seen_by@, eligible@[1]));
            }
            OpenDecision::ChooseAccount(eligible)
        },
    }
}

/// Properties of `spec_space_nodes`.
proof fn lemma_space_nodes_props(nodes: Seq<NodeRef>)
    ensures
        spec_space_nodes(nodes).len() == 0 <==> forall|i: int|
            0 <= i < nodes.len() ==> (#[trigger] nodes[i]).kind != NodeKind::Space,
        forall|n: NodeRef|
            #![trigger spec_space_nodes(nodes).contains(n)]
            spec_space_nodes(nodes).contains(n) ==> (nodes.contains(n) && n.kind
                == NodeKind::Space),
    decreases nodes.len(),
{
    if nodes.len() > 0 {
        let rest = nodes.drop_last();
        lemma_space_nodes_props(rest);
        let last = nodes.last();
        let last_idx = nodes.len() - 1;
        assert(nodes[last_idx] == last);
        if last.kind == NodeKind::Space {
            lemma_push_contains(spec_space_nodes(rest), last);
            assert forall|n: NodeRef|
                #![trigger spec_space_nodes(nodes).contains(n)]
                spec_space_nodes(nodes).contains(n) implies (nodes.contains(n) && n.kind
                == NodeKind::Space) by {
                if n == last {
                    assert(nodes[last_idx] == n);
                } else {
                    assert(spec_space_nodes(rest).contains(n));
                    let k = choose|k: int| 0 <= k < rest.len() && rest[k] == n;
                    assert(nodes[k] == n);
                }
            }
        } else {
            assert forall|n: NodeRef|
                #![trigger spec_space_nodes(nodes).contains(n)]
                spec_space_nodes(nodes).contains(n) implies (nodes.contains(n) && n.kind
                == NodeKind::Space) by {
                let k = choose|k: int| 0 <= k < rest.len() && rest[k] == n;
                assert(nodes[k] == n);
            }
            assert forall|i: int|
                0 <= i < nodes.len() && spec_space_nodes(nodes).len() == 0 implies (
            #[trigger] nodes[i]).kind != NodeKind::Space by {
                if i < last_idx {
                    assert(rest[i] == nodes[i]);
                }
            }
            if forall|i: int|
                0 <= i < nodes.len() ==> (#[trigger] nodes[i]).kind != NodeKind::Space {
                assert forall|i: int| 0 <= i < rest.len() implies (#[trigger] rest[i]).kind
                    != NodeKind::Space by {
                    assert(nodes[i] == rest[i]);
                }
            }
        }
    }
}

/// Collects the order-preserving `Space` subsequence of `nodes`.
fn collect_space_nodes(nodes: &[NodeRef]) -> (spaces: Vec<NodeRef>)
    ensures
        spaces@ == spec_space_nodes(nodes@),
{
    let mut spaces: Vec<NodeRef> = Vec::new();
    let mut i: usize = 0;
    while i < nodes.len()
        invariant
            i <= nodes@.len(),
            spaces@ == spec_space_nodes(nodes@.take(i as int)),
        decreases nodes@.len() - i,
    {
        if matches!(nodes[i].kind, NodeKind::Space) {
            spaces.push(nodes[i]);
        }
        proof {
            let next_take = nodes@.take(i + 1);
            assert(next_take.drop_last() =~= nodes@.take(i as int));
            assert(next_take.last() == nodes@[i as int]);
        }
        i += 1;
    }
    proof {
        assert(nodes@.take(nodes@.len() as int) =~= nodes@);
    }
    spaces
}

/// Exec structural equality for [`NodeRef`].
fn node_ref_eq(a: NodeRef, b: NodeRef) -> (eq: bool)
    ensures
        eq == (a == b),
{
    let kind_eq =
        matches!(
        (a.kind, b.kind),
        (NodeKind::Account, NodeKind::Account)
            | (NodeKind::Space, NodeKind::Space)
            | (NodeKind::Room, NodeKind::Room)
            | (NodeKind::Person, NodeKind::Person)
    );
    kind_eq && a.id == b.id
}

/// First index of `target` in `pool`, matching `spec_first_index_from(pool@, target, 0)`.
fn first_index_of(pool: &[NodeRef], target: NodeRef) -> (found: Option<usize>)
    ensures
        match found {
            None => spec_first_index_from(pool@, target, 0) is None,
            Some(idx) => idx < pool@.len() && spec_first_index_from(pool@, target, 0) == Some(
                idx as int,
            ),
        },
{
    let mut i: usize = 0;
    while i < pool.len()
        invariant
            i <= pool@.len(),
            spec_first_index_from(pool@, target, 0) == spec_first_index_from(
                pool@,
                target,
                i as int,
            ),
        decreases pool@.len() - i,
    {
        if node_ref_eq(pool[i], target) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Steps one element forward or backward with wrap-around in `pool`.
fn step_in_pool(pool: &[NodeRef], current: Option<NodeRef>, forward: bool) -> (next: Option<
    NodeRef,
>)
    ensures
        pool@.len() == 0 ==> next is None,
        pool@.len() > 0 ==> (next matches Some(n) && pool@.contains(n)),
        pool@.len() > 0 ==> next == match current {
            None => Some(
                if forward {
                    pool@[0]
                } else {
                    pool@[pool@.len() - 1]
                },
            ),
            Some(cur) => match spec_first_index_from(pool@, cur, 0) {
                None => Some(
                    if forward {
                        pool@[0]
                    } else {
                        pool@[pool@.len() - 1]
                    },
                ),
                Some(idx) => {
                    let next_idx = if forward {
                        if idx + 1 < pool@.len() {
                            idx + 1
                        } else {
                            0
                        }
                    } else if idx == 0 {
                        pool@.len() - 1
                    } else {
                        idx - 1
                    };
                    Some(pool@[next_idx])
                },
            },
        },
{
    if pool.is_empty() {
        return None;
    }
    let found = if let Some(cur) = current {
        first_index_of(pool, cur)
    } else {
        None
    };
    let next_idx: usize = if let Some(idx) = found {
        if forward {
            if idx < pool.len() - 1 {
                idx + 1
            } else {
                0
            }
        } else if idx == 0 {
            pool.len() - 1
        } else {
            idx - 1
        }
    } else if forward {
        0
    } else {
        pool.len() - 1
    };
    let chosen = pool[next_idx];
    proof {
        assert(pool@[next_idx as int] == chosen);
        assert(pool@.contains(chosen));
    }
    Some(chosen)
}

/// Exec implementation of [`super::step_selection`].
pub(super) fn exec_step_selection(
    nodes: &[NodeRef],
    current: Option<NodeRef>,
    dir: StepDir,
) -> (next: Option<NodeRef>)
    ensures
        next == spec_step_selection(nodes@, current, dir),
        (dir == StepDir::Next || dir == StepDir::Prev) ==> (next is None <==> nodes@.len() == 0),
        (dir == StepDir::SpaceNext || dir == StepDir::SpacePrev) ==> (next is None <==> forall|
            i: int,
        |
            0 <= i < nodes@.len() ==> (#[trigger] nodes@[i]).kind != NodeKind::Space),
        next matches Some(n) ==> nodes@.contains(n),
        next matches Some(n) ==> ((dir == StepDir::SpaceNext || dir == StepDir::SpacePrev)
            ==> n.kind == NodeKind::Space),
{
    let forward = matches!(dir, StepDir::Next | StepDir::SpaceNext);
    match dir {
        StepDir::Next | StepDir::Prev => {
            proof {
                assert(spec_step_pool(nodes@, dir) == nodes@);
            }
            step_in_pool(nodes, current, forward)
        },
        StepDir::SpaceNext | StepDir::SpacePrev => {
            let spaces = collect_space_nodes(nodes);
            proof {
                assert(spec_step_pool(nodes@, dir) == spaces@);
                lemma_space_nodes_props(nodes@);
            }
            step_in_pool(&spaces, current, forward)
        },
    }
}

} // verus!
