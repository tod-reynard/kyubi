// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Space hierarchy edges (`SpaceEdge`) and account membership edges
//! (`Account -> Room` `MemberEdge`) for `kyubi-core::network_map` (component
//! 183, NM-1 to NM-7).
#![expect(
    clippy::semicolon_if_nothing_returned,
    reason = "a `proof` block that ends a unit function or branch is an expression to clippy, and verusfmt puts the semicolon clippy asks for on a line of its own"
)]
use super::rooms::{
    ActiveIndex, RoomAgg, agg_account_observes_room, agg_emitted_room_or_space, agg_emitted_space,
    agg_space_allows_sender, is_active_account,
};
#[cfg(verus_only)]
use super::rooms::{spec_active_index_ok, spec_room_aggs_ok};
use super::sort::{Pair, binary_search_pair, lower_bound_pair_first, sort_dedup_pairs};
#[cfg(verus_only)]
use super::sort::{lemma_push_contains, spec_pair_lt, spec_pairs_sorted};
use super::{
    AccountObs, Filter, FilterModel, MemberEdge, NodeKind, PersonObs, RoomObs, RoomObsModel,
    SpaceEdge, SpaceEdgeKind,
};
#[cfg(verus_only)]
use super::{
    spec_account_has_user, spec_account_observes_room, spec_account_room_msgs, spec_active_room,
    spec_emitted_account, spec_emitted_account_edge, spec_emitted_room_or_space,
    spec_emitted_space, spec_has_valid_parent, spec_is_active_account, spec_member_edge_lt,
    spec_member_edges_sorted, spec_obs_valid_parent, spec_rooms_model, spec_space_allows_sender,
    spec_space_edge_exists, spec_space_edge_kind, spec_space_edge_lt, spec_space_edges_sorted,
    spec_space_lists_child,
};
use vstd::prelude::*;

verus! {

/// Intermediate space-edge candidate before deduplication and canonical-flag OR merge.
#[derive(Clone, Copy, PartialEq, Eq)]
struct EdgeCand {
    parent: u64,
    child: u64,
    canonical: bool,
}

/// Strict order on [`EdgeCand`] keys `(parent, child)`.
spec fn spec_edge_cand_lt(a: EdgeCand, b: EdgeCand) -> bool {
    a.parent < b.parent || (a.parent == b.parent && a.child < b.child)
}

/// Strictly ascending sequence of [`EdgeCand`] by `(parent, child)`.
spec fn spec_edge_cands_sorted(s: Seq<EdgeCand>) -> bool {
    forall|i: int, j: int|
        #![trigger s[i], s[j]]
        0 <= i < j < s.len() ==> spec_edge_cand_lt(s[i], s[j])
}

/// Whether `s` contains an [`EdgeCand`] with `(parent, child)`.
spec fn spec_has_edge_cand(s: Seq<EdgeCand>, p: u64, c: u64) -> bool {
    exists|i: int| 0 <= i < s.len() && (#[trigger] s[i]).parent == p && s[i].child == c
}

/// Whether `s` contains a canonical [`EdgeCand`] with `(parent, child)`.
spec fn spec_has_canon_edge_cand(s: Seq<EdgeCand>, p: u64, c: u64) -> bool {
    exists|i: int|
        0 <= i < s.len() && (#[trigger] s[i]).parent == p && s[i].child == c && s[i].canonical
}

/// Exec key comparison matching `spec_edge_cand_lt`.
fn edge_cand_lt_exec(a: EdgeCand, b: EdgeCand) -> (lt: bool)
    ensures
        lt == spec_edge_cand_lt(a, b),
{
    a.parent < b.parent || (a.parent == b.parent && a.child < b.child)
}

/// Binary search for `(parent, child)` in strictly sorted `EdgeCand` slice.
fn binary_search_edge_cand(sorted: &[EdgeCand], parent: u64, child: u64) -> (found: Option<usize>)
    requires
        spec_edge_cands_sorted(sorted@),
    ensures
        found matches Some(i) ==> i < sorted@.len() && sorted@[i as int].parent == parent
            && sorted@[i as int].child == child,
        found is Some <==> spec_has_edge_cand(sorted@, parent, child),
{
    let key = EdgeCand { parent, child, canonical: false };
    let mut lo: usize = 0;
    let mut hi: usize = sorted.len();
    while lo < hi
        invariant
            lo <= hi <= sorted@.len(),
            key == (EdgeCand { parent, child, canonical: false }),
            spec_edge_cands_sorted(sorted@),
            forall|k: int| 0 <= k < lo ==> spec_edge_cand_lt(#[trigger] sorted@[k], key),
            forall|k: int|
                hi <= k < sorted@.len() ==> spec_edge_cand_lt(key, #[trigger] sorted@[k]),
        decreases hi - lo,
    {
        let mid = lo + (hi - lo) / 2;
        if edge_cand_lt_exec(sorted[mid], key) {
            proof {
                assert forall|k: int| 0 <= k < mid + 1 implies spec_edge_cand_lt(
                    #[trigger] sorted@[k],
                    key,
                ) by {
                    if k < mid as int {
                        assert(spec_edge_cand_lt(sorted@[k], sorted@[mid as int]));
                    }
                }
            }
            lo = mid + 1;
        } else if edge_cand_lt_exec(key, sorted[mid]) {
            proof {
                assert forall|k: int| mid <= k < sorted@.len() implies spec_edge_cand_lt(
                    key,
                    #[trigger] sorted@[k],
                ) by {
                    if k > mid as int {
                        assert(spec_edge_cand_lt(sorted@[mid as int], sorted@[k]));
                    }
                }
            }
            hi = mid;
        } else {
            return Some(mid);
        }
    }
    None
}

/// Merges two strictly sorted `EdgeCand` slices, combining `canonical` by logical OR on duplicate keys.
fn merge_edge_cands(a: &[EdgeCand], b: &[EdgeCand]) -> (out: Vec<EdgeCand>)
    requires
        spec_edge_cands_sorted(a@),
        spec_edge_cands_sorted(b@),
    ensures
        spec_edge_cands_sorted(out@),
        forall|p: u64, c: u64|
            #![trigger spec_has_edge_cand(out@, p, c)]
            #![trigger spec_has_edge_cand(a@, p, c)]
            #![trigger spec_has_edge_cand(b@, p, c)]
            spec_has_edge_cand(out@, p, c) <==> (spec_has_edge_cand(a@, p, c) || spec_has_edge_cand(
                b@,
                p,
                c,
            )),
        forall|p: u64, c: u64|
            #![trigger spec_has_canon_edge_cand(out@, p, c)]
            #![trigger spec_has_canon_edge_cand(a@, p, c)]
            #![trigger spec_has_canon_edge_cand(b@, p, c)]
            spec_has_canon_edge_cand(out@, p, c) <==> (spec_has_canon_edge_cand(a@, p, c)
                || spec_has_canon_edge_cand(b@, p, c)),
{
    let mut out: Vec<EdgeCand> = Vec::new();
    let mut i: usize = 0;
    let mut j: usize = 0;
    while i < a.len() || j < b.len()
        invariant
            i <= a@.len(),
            j <= b@.len(),
            spec_edge_cands_sorted(a@),
            spec_edge_cands_sorted(b@),
            spec_edge_cands_sorted(out@),
            out@.len() > 0 ==> (i < a@.len() ==> spec_edge_cand_lt(out@.last(), a@[i as int])),
            out@.len() > 0 ==> (j < b@.len() ==> spec_edge_cand_lt(out@.last(), b@[j as int])),
            forall|p: u64, c: u64|
                #![trigger spec_has_edge_cand(out@, p, c)]
                #![trigger spec_has_edge_cand(a@.take(i as int), p, c)]
                #![trigger spec_has_edge_cand(b@.take(j as int), p, c)]
                spec_has_edge_cand(out@, p, c) <==> (spec_has_edge_cand(a@.take(i as int), p, c)
                    || spec_has_edge_cand(b@.take(j as int), p, c)),
            forall|p: u64, c: u64|
                #![trigger spec_has_canon_edge_cand(out@, p, c)]
                #![trigger spec_has_canon_edge_cand(a@.take(i as int), p, c)]
                #![trigger spec_has_canon_edge_cand(b@.take(j as int), p, c)]
                spec_has_canon_edge_cand(out@, p, c) <==> (spec_has_canon_edge_cand(
                    a@.take(i as int),
                    p,
                    c,
                ) || spec_has_canon_edge_cand(b@.take(j as int), p, c)),
        decreases (a@.len() - i) + (b@.len() - j),
    {
        if i < a.len() && (j == b.len() || edge_cand_lt_exec(a[i], b[j])) {
            let item = a[i];
            let ghost prev_out = out@;
            out.push(item);
            proof {
                let ai = a@.take(i as int);
                let ai1 = a@.take(i + 1);
                assert(ai1 =~= ai.push(item));
                if i + 1 < a@.len() {
                    assert(spec_edge_cand_lt(a@[i as int], a@[i + 1]));
                }
                assert forall|p: int, q: int|
                    #![trigger out@[p], out@[q]]
                    0 <= p < q < out@.len() implies spec_edge_cand_lt(out@[p], out@[q]) by {
                    if q == prev_out.len() as int && p < prev_out.len() - 1 {
                        assert(spec_edge_cand_lt(prev_out[p], prev_out[prev_out.len() - 1]));
                    }
                }
                assert forall|p: u64, c: u64|
                    #![trigger spec_has_edge_cand(out@, p, c)]
                    #![trigger spec_has_edge_cand(ai1, p, c)]
                    #![trigger spec_has_edge_cand(b@.take(j as int), p, c)]
                    spec_has_edge_cand(out@, p, c) <==> (spec_has_edge_cand(ai1, p, c)
                        || spec_has_edge_cand(b@.take(j as int), p, c)) by {
                    if spec_has_edge_cand(out@, p, c) {
                        let k = choose|k: int|
                            0 <= k < out@.len() && (#[trigger] out@[k]).parent == p && out@[k].child
                                == c;
                        if k < prev_out.len() {
                            assert(prev_out[k] == out@[k]);
                            assert(spec_has_edge_cand(prev_out, p, c));
                            if spec_has_edge_cand(ai, p, c) {
                                let t = choose|t: int|
                                    0 <= t < ai.len() && (#[trigger] ai[t]).parent == p
                                        && ai[t].child == c;
                                assert(ai1[t] == ai[t]);
                            }
                        } else {
                            assert(ai1[i as int] == item);
                        }
                    }
                    if spec_has_edge_cand(ai1, p, c) {
                        let t = choose|t: int|
                            0 <= t < ai1.len() && (#[trigger] ai1[t]).parent == p && ai1[t].child
                                == c;
                        if t < i as int {
                            assert(ai[t] == ai1[t]);
                            assert(spec_has_edge_cand(prev_out, p, c));
                            let k = choose|k: int|
                                0 <= k < prev_out.len() && (#[trigger] prev_out[k]).parent == p
                                    && prev_out[k].child == c;
                            assert(out@[k] == prev_out[k]);
                        } else {
                            assert(out@[prev_out.len() as int] == item);
                        }
                    } else if spec_has_edge_cand(b@.take(j as int), p, c) {
                        assert(spec_has_edge_cand(prev_out, p, c));
                        let k = choose|k: int|
                            0 <= k < prev_out.len() && (#[trigger] prev_out[k]).parent == p
                                && prev_out[k].child == c;
                        assert(out@[k] == prev_out[k]);
                    }
                }
                assert forall|p: u64, c: u64|
                    #![trigger spec_has_canon_edge_cand(out@, p, c)]
                    #![trigger spec_has_canon_edge_cand(ai1, p, c)]
                    #![trigger spec_has_canon_edge_cand(b@.take(j as int), p, c)]
                    spec_has_canon_edge_cand(out@, p, c) <==> (spec_has_canon_edge_cand(ai1, p, c)
                        || spec_has_canon_edge_cand(b@.take(j as int), p, c)) by {
                    if spec_has_canon_edge_cand(out@, p, c) {
                        let k = choose|k: int|
                            0 <= k < out@.len() && (#[trigger] out@[k]).parent == p && out@[k].child
                                == c && out@[k].canonical;
                        if k < prev_out.len() {
                            assert(prev_out[k] == out@[k]);
                            assert(spec_has_canon_edge_cand(prev_out, p, c));
                            if spec_has_canon_edge_cand(ai, p, c) {
                                let t = choose|t: int|
                                    0 <= t < ai.len() && (#[trigger] ai[t]).parent == p
                                        && ai[t].child == c && ai[t].canonical;
                                assert(ai1[t] == ai[t]);
                            }
                        } else {
                            assert(ai1[i as int] == item);
                        }
                    }
                    if spec_has_canon_edge_cand(ai1, p, c) {
                        let t = choose|t: int|
                            0 <= t < ai1.len() && (#[trigger] ai1[t]).parent == p && ai1[t].child
                                == c && ai1[t].canonical;
                        if t < i as int {
                            assert(ai[t] == ai1[t]);
                            assert(spec_has_canon_edge_cand(prev_out, p, c));
                            let k = choose|k: int|
                                0 <= k < prev_out.len() && (#[trigger] prev_out[k]).parent == p
                                    && prev_out[k].child == c && prev_out[k].canonical;
                            assert(out@[k] == prev_out[k]);
                        } else {
                            assert(out@[prev_out.len() as int] == item);
                        }
                    } else if spec_has_canon_edge_cand(b@.take(j as int), p, c) {
                        assert(spec_has_canon_edge_cand(prev_out, p, c));
                        let k = choose|k: int|
                            0 <= k < prev_out.len() && (#[trigger] prev_out[k]).parent == p
                                && prev_out[k].child == c && prev_out[k].canonical;
                        assert(out@[k] == prev_out[k]);
                    }
                }
            }
            i += 1;
        } else if j < b.len() && (i == a.len() || edge_cand_lt_exec(b[j], a[i])) {
            let item = b[j];
            let ghost prev_out = out@;
            out.push(item);
            proof {
                let bj = b@.take(j as int);
                let bj1 = b@.take(j + 1);
                assert(bj1 =~= bj.push(item));
                if j + 1 < b@.len() {
                    assert(spec_edge_cand_lt(b@[j as int], b@[j + 1]));
                }
                assert forall|p: int, q: int|
                    #![trigger out@[p], out@[q]]
                    0 <= p < q < out@.len() implies spec_edge_cand_lt(out@[p], out@[q]) by {
                    if q == prev_out.len() as int && p < prev_out.len() - 1 {
                        assert(spec_edge_cand_lt(prev_out[p], prev_out[prev_out.len() - 1]));
                    }
                }
                assert forall|p: u64, c: u64|
                    #![trigger spec_has_edge_cand(out@, p, c)]
                    #![trigger spec_has_edge_cand(a@.take(i as int), p, c)]
                    #![trigger spec_has_edge_cand(bj1, p, c)]
                    spec_has_edge_cand(out@, p, c) <==> (spec_has_edge_cand(a@.take(i as int), p, c)
                        || spec_has_edge_cand(bj1, p, c)) by {
                    if spec_has_edge_cand(out@, p, c) {
                        let k = choose|k: int|
                            0 <= k < out@.len() && (#[trigger] out@[k]).parent == p && out@[k].child
                                == c;
                        if k < prev_out.len() {
                            assert(prev_out[k] == out@[k]);
                            assert(spec_has_edge_cand(prev_out, p, c));
                            if spec_has_edge_cand(bj, p, c) {
                                let t = choose|t: int|
                                    0 <= t < bj.len() && (#[trigger] bj[t]).parent == p
                                        && bj[t].child == c;
                                assert(bj1[t] == bj[t]);
                            }
                        } else {
                            assert(bj1[j as int] == item);
                        }
                    }
                    if spec_has_edge_cand(bj1, p, c) {
                        let t = choose|t: int|
                            0 <= t < bj1.len() && (#[trigger] bj1[t]).parent == p && bj1[t].child
                                == c;
                        if t < j as int {
                            assert(bj[t] == bj1[t]);
                            assert(spec_has_edge_cand(prev_out, p, c));
                            let k = choose|k: int|
                                0 <= k < prev_out.len() && (#[trigger] prev_out[k]).parent == p
                                    && prev_out[k].child == c;
                            assert(out@[k] == prev_out[k]);
                        } else {
                            assert(out@[prev_out.len() as int] == item);
                        }
                    } else if spec_has_edge_cand(a@.take(i as int), p, c) {
                        assert(spec_has_edge_cand(prev_out, p, c));
                        let k = choose|k: int|
                            0 <= k < prev_out.len() && (#[trigger] prev_out[k]).parent == p
                                && prev_out[k].child == c;
                        assert(out@[k] == prev_out[k]);
                    }
                }
                assert forall|p: u64, c: u64|
                    #![trigger spec_has_canon_edge_cand(out@, p, c)]
                    #![trigger spec_has_canon_edge_cand(a@.take(i as int), p, c)]
                    #![trigger spec_has_canon_edge_cand(bj1, p, c)]
                    spec_has_canon_edge_cand(out@, p, c) <==> (spec_has_canon_edge_cand(
                        a@.take(i as int),
                        p,
                        c,
                    ) || spec_has_canon_edge_cand(bj1, p, c)) by {
                    if spec_has_canon_edge_cand(out@, p, c) {
                        let k = choose|k: int|
                            0 <= k < out@.len() && (#[trigger] out@[k]).parent == p && out@[k].child
                                == c && out@[k].canonical;
                        if k < prev_out.len() {
                            assert(prev_out[k] == out@[k]);
                            assert(spec_has_canon_edge_cand(prev_out, p, c));
                            if spec_has_canon_edge_cand(bj, p, c) {
                                let t = choose|t: int|
                                    0 <= t < bj.len() && (#[trigger] bj[t]).parent == p
                                        && bj[t].child == c && bj[t].canonical;
                                assert(bj1[t] == bj[t]);
                            }
                        } else {
                            assert(bj1[j as int] == item);
                        }
                    }
                    if spec_has_canon_edge_cand(bj1, p, c) {
                        let t = choose|t: int|
                            0 <= t < bj1.len() && (#[trigger] bj1[t]).parent == p && bj1[t].child
                                == c && bj1[t].canonical;
                        if t < j as int {
                            assert(bj[t] == bj1[t]);
                            assert(spec_has_canon_edge_cand(prev_out, p, c));
                            let k = choose|k: int|
                                0 <= k < prev_out.len() && (#[trigger] prev_out[k]).parent == p
                                    && prev_out[k].child == c && prev_out[k].canonical;
                            assert(out@[k] == prev_out[k]);
                        } else {
                            assert(out@[prev_out.len() as int] == item);
                        }
                    } else if spec_has_canon_edge_cand(a@.take(i as int), p, c) {
                        assert(spec_has_canon_edge_cand(prev_out, p, c));
                        let k = choose|k: int|
                            0 <= k < prev_out.len() && (#[trigger] prev_out[k]).parent == p
                                && prev_out[k].child == c && prev_out[k].canonical;
                        assert(out@[k] == prev_out[k]);
                    }
                }
            }
            j += 1;
        } else {
            let item = EdgeCand {
                parent: a[i].parent,
                child: a[i].child,
                canonical: a[i].canonical || b[j].canonical,
            };
            let ghost prev_out = out@;
            out.push(item);
            proof {
                assert(a@[i as int].parent == b@[j as int].parent && a@[i as int].child
                    == b@[j as int].child);
                let ai = a@.take(i as int);
                let ai1 = a@.take(i + 1);
                let bj = b@.take(j as int);
                let bj1 = b@.take(j + 1);
                assert(ai1 =~= ai.push(a@[i as int]));
                assert(bj1 =~= bj.push(b@[j as int]));
                if i + 1 < a@.len() {
                    assert(spec_edge_cand_lt(a@[i as int], a@[i + 1]));
                }
                if j + 1 < b@.len() {
                    assert(spec_edge_cand_lt(b@[j as int], b@[j + 1]));
                }
                assert forall|p: int, q: int|
                    #![trigger out@[p], out@[q]]
                    0 <= p < q < out@.len() implies spec_edge_cand_lt(out@[p], out@[q]) by {
                    if q == prev_out.len() as int && p < prev_out.len() - 1 {
                        assert(spec_edge_cand_lt(prev_out[p], prev_out[prev_out.len() - 1]));
                    }
                }
                assert forall|p: u64, c: u64|
                    #![trigger spec_has_edge_cand(out@, p, c)]
                    #![trigger spec_has_edge_cand(ai1, p, c)]
                    #![trigger spec_has_edge_cand(bj1, p, c)]
                    spec_has_edge_cand(out@, p, c) <==> (spec_has_edge_cand(ai1, p, c)
                        || spec_has_edge_cand(bj1, p, c)) by {
                    if spec_has_edge_cand(out@, p, c) {
                        let k = choose|k: int|
                            0 <= k < out@.len() && (#[trigger] out@[k]).parent == p && out@[k].child
                                == c;
                        if k < prev_out.len() {
                            assert(prev_out[k] == out@[k]);
                            assert(spec_has_edge_cand(prev_out, p, c));
                            if spec_has_edge_cand(ai, p, c) {
                                let t = choose|t: int|
                                    0 <= t < ai.len() && (#[trigger] ai[t]).parent == p
                                        && ai[t].child == c;
                                assert(ai1[t] == ai[t]);
                            } else {
                                let t = choose|t: int|
                                    0 <= t < bj.len() && (#[trigger] bj[t]).parent == p
                                        && bj[t].child == c;
                                assert(bj1[t] == bj[t]);
                            }
                        } else {
                            assert(ai1[i as int] == a@[i as int]);
                        }
                    }
                    if spec_has_edge_cand(ai1, p, c) {
                        let t = choose|t: int|
                            0 <= t < ai1.len() && (#[trigger] ai1[t]).parent == p && ai1[t].child
                                == c;
                        if t < i as int {
                            assert(ai[t] == ai1[t]);
                            assert(spec_has_edge_cand(prev_out, p, c));
                            let k = choose|k: int|
                                0 <= k < prev_out.len() && (#[trigger] prev_out[k]).parent == p
                                    && prev_out[k].child == c;
                            assert(out@[k] == prev_out[k]);
                        } else {
                            assert(out@[prev_out.len() as int] == item);
                        }
                    } else if spec_has_edge_cand(bj1, p, c) {
                        let t = choose|t: int|
                            0 <= t < bj1.len() && (#[trigger] bj1[t]).parent == p && bj1[t].child
                                == c;
                        if t < j as int {
                            assert(bj[t] == bj1[t]);
                            assert(spec_has_edge_cand(prev_out, p, c));
                            let k = choose|k: int|
                                0 <= k < prev_out.len() && (#[trigger] prev_out[k]).parent == p
                                    && prev_out[k].child == c;
                            assert(out@[k] == prev_out[k]);
                        } else {
                            assert(out@[prev_out.len() as int] == item);
                        }
                    }
                }
                assert forall|p: u64, c: u64|
                    #![trigger spec_has_canon_edge_cand(out@, p, c)]
                    #![trigger spec_has_canon_edge_cand(ai1, p, c)]
                    #![trigger spec_has_canon_edge_cand(bj1, p, c)]
                    spec_has_canon_edge_cand(out@, p, c) <==> (spec_has_canon_edge_cand(ai1, p, c)
                        || spec_has_canon_edge_cand(bj1, p, c)) by {
                    if spec_has_canon_edge_cand(out@, p, c) {
                        let k = choose|k: int|
                            0 <= k < out@.len() && (#[trigger] out@[k]).parent == p && out@[k].child
                                == c && out@[k].canonical;
                        if k < prev_out.len() {
                            assert(prev_out[k] == out@[k]);
                            assert(spec_has_canon_edge_cand(prev_out, p, c));
                            if spec_has_canon_edge_cand(ai, p, c) {
                                let t = choose|t: int|
                                    0 <= t < ai.len() && (#[trigger] ai[t]).parent == p
                                        && ai[t].child == c && ai[t].canonical;
                                assert(ai1[t] == ai[t]);
                            } else {
                                let t = choose|t: int|
                                    0 <= t < bj.len() && (#[trigger] bj[t]).parent == p
                                        && bj[t].child == c && bj[t].canonical;
                                assert(bj1[t] == bj[t]);
                            }
                        } else if a@[i as int].canonical {
                            assert(ai1[i as int] == a@[i as int]);
                        } else {
                            assert(b@[j as int].canonical);
                            assert(bj1[j as int] == b@[j as int]);
                        }
                    }
                    if spec_has_canon_edge_cand(ai1, p, c) {
                        let t = choose|t: int|
                            0 <= t < ai1.len() && (#[trigger] ai1[t]).parent == p && ai1[t].child
                                == c && ai1[t].canonical;
                        if t < i as int {
                            assert(ai[t] == ai1[t]);
                            assert(spec_has_canon_edge_cand(prev_out, p, c));
                            let k = choose|k: int|
                                0 <= k < prev_out.len() && (#[trigger] prev_out[k]).parent == p
                                    && prev_out[k].child == c && prev_out[k].canonical;
                            assert(out@[k] == prev_out[k]);
                        } else {
                            assert(out@[prev_out.len() as int] == item);
                        }
                    } else if spec_has_canon_edge_cand(bj1, p, c) {
                        let t = choose|t: int|
                            0 <= t < bj1.len() && (#[trigger] bj1[t]).parent == p && bj1[t].child
                                == c && bj1[t].canonical;
                        if t < j as int {
                            assert(bj[t] == bj1[t]);
                            assert(spec_has_canon_edge_cand(prev_out, p, c));
                            let k = choose|k: int|
                                0 <= k < prev_out.len() && (#[trigger] prev_out[k]).parent == p
                                    && prev_out[k].child == c && prev_out[k].canonical;
                            assert(out@[k] == prev_out[k]);
                        } else {
                            assert(out@[prev_out.len() as int] == item);
                        }
                    }
                }
            }
            i += 1;
            j += 1;
        }
    }
    proof {
        assert(a@.take(a@.len() as int) =~= a@);
        assert(b@.take(b@.len() as int) =~= b@);
    }
    out
}

/// Merge-sorts and deduplicates `xs[from..to]`, combining `canonical` by logical OR.
fn sort_merge_edge_cands_range(xs: &[EdgeCand], from: usize, to: usize) -> (out: Vec<EdgeCand>)
    requires
        from <= to <= xs@.len(),
    ensures
        spec_edge_cands_sorted(out@),
        forall|p: u64, c: u64|
            #![trigger spec_has_edge_cand(out@, p, c)]
            #![trigger spec_has_edge_cand(xs@.subrange(from as int, to as int), p, c)]
            spec_has_edge_cand(out@, p, c) <==> spec_has_edge_cand(
                xs@.subrange(from as int, to as int),
                p,
                c,
            ),
        forall|p: u64, c: u64|
            #![trigger spec_has_canon_edge_cand(out@, p, c)]
            #![trigger spec_has_canon_edge_cand(xs@.subrange(from as int, to as int), p, c)]
            spec_has_canon_edge_cand(out@, p, c) <==> spec_has_canon_edge_cand(
                xs@.subrange(from as int, to as int),
                p,
                c,
            ),
    decreases to - from,
{
    let len = to - from;
    if len == 0 {
        return Vec::new();
    }
    if len == 1 {
        let out: Vec<EdgeCand> = vec![xs[from]];
        proof {
            assert(out@ =~= xs@.subrange(from as int, to as int));
        }
        return out;
    }
    let mid = from + len / 2;
    let left = sort_merge_edge_cands_range(xs, from, mid);
    let right = sort_merge_edge_cands_range(xs, mid, to);
    let merged = merge_edge_cands(&left, &right);
    proof {
        let s1 = xs@.subrange(from as int, mid as int);
        let s2 = xs@.subrange(mid as int, to as int);
        let full = xs@.subrange(from as int, to as int);
        assert(full =~= s1 + s2);
        assert forall|p: u64, c: u64|
            #![trigger spec_has_edge_cand(merged@, p, c)]
            #![trigger spec_has_edge_cand(full, p, c)]
            spec_has_edge_cand(merged@, p, c) <==> spec_has_edge_cand(full, p, c) by {
            if spec_has_edge_cand(s1, p, c) {
                let k = choose|k: int|
                    0 <= k < s1.len() && (#[trigger] s1[k]).parent == p && s1[k].child == c;
                assert(full[k] == s1[k]);
            }
            if spec_has_edge_cand(s2, p, c) {
                let k = choose|k: int|
                    0 <= k < s2.len() && (#[trigger] s2[k]).parent == p && s2[k].child == c;
                assert(full[s1.len() + k] == s2[k]);
            }
            if spec_has_edge_cand(full, p, c) {
                let k = choose|k: int|
                    0 <= k < full.len() && (#[trigger] full[k]).parent == p && full[k].child == c;
                if k < s1.len() {
                    assert(s1[k] == full[k]);
                } else {
                    assert(s2[k - s1.len()] == full[k]);
                }
            }
        }
        assert forall|p: u64, c: u64|
            #![trigger spec_has_canon_edge_cand(merged@, p, c)]
            #![trigger spec_has_canon_edge_cand(full, p, c)]
            spec_has_canon_edge_cand(merged@, p, c) <==> spec_has_canon_edge_cand(full, p, c) by {
            if spec_has_canon_edge_cand(s1, p, c) {
                let k = choose|k: int|
                    0 <= k < s1.len() && (#[trigger] s1[k]).parent == p && s1[k].child == c
                        && s1[k].canonical;
                assert(full[k] == s1[k]);
            }
            if spec_has_canon_edge_cand(s2, p, c) {
                let k = choose|k: int|
                    0 <= k < s2.len() && (#[trigger] s2[k]).parent == p && s2[k].child == c
                        && s2[k].canonical;
                assert(full[s1.len() + k] == s2[k]);
            }
            if spec_has_canon_edge_cand(full, p, c) {
                let k = choose|k: int|
                    0 <= k < full.len() && (#[trigger] full[k]).parent == p && full[k].child == c
                        && full[k].canonical;
                if k < s1.len() {
                    assert(s1[k] == full[k]);
                } else {
                    assert(s2[k - s1.len()] == full[k]);
                }
            }
        }
    }
    merged
}

/// Merge-sorts and deduplicates `xs`, combining `canonical` by logical OR.
fn sort_merge_edge_cands(xs: &[EdgeCand]) -> (out: Vec<EdgeCand>)
    ensures
        spec_edge_cands_sorted(out@),
        forall|p: u64, c: u64|
            #![trigger spec_has_edge_cand(out@, p, c)]
            #![trigger spec_has_edge_cand(xs@, p, c)]
            spec_has_edge_cand(out@, p, c) <==> spec_has_edge_cand(xs@, p, c),
        forall|p: u64, c: u64|
            #![trigger spec_has_canon_edge_cand(out@, p, c)]
            #![trigger spec_has_canon_edge_cand(xs@, p, c)]
            spec_has_canon_edge_cand(out@, p, c) <==> spec_has_canon_edge_cand(xs@, p, c),
{
    let out = sort_merge_edge_cands_range(xs, 0, xs.len());
    proof {
        assert(xs@.subrange(0, xs@.len() as int) =~= xs@);
    }
    out
}

/// Collects sorted deduplicated `(parent, child)` pairs where an active space
/// observation of `parent` lists `child` in `children`.
fn collect_listed_child_pairs(
    Ghost(accounts): Ghost<Seq<AccountObs>>,
    Ghost(filter): Ghost<FilterModel>,
    idx: &ActiveIndex,
    rooms: &[RoomObs],
) -> (pairs: Vec<Pair>)
    requires
        spec_active_index_ok(accounts, filter, *idx),
    ensures
        spec_pairs_sorted(pairs@),
        forall|p: u64, c: u64|
            #![trigger pairs@.contains(Pair { first: p, second: c })]
            #![trigger spec_space_lists_child(accounts, spec_rooms_model(rooms@), p, c)]
            pairs@.contains(Pair { first: p, second: c }) <==> spec_space_lists_child(
                accounts,
                spec_rooms_model(rooms@),
                p,
                c,
            ),
{
    let ghost rm = spec_rooms_model(rooms@);
    let mut collected: Vec<Pair> = Vec::new();
    let mut i: usize = 0;
    while i < rooms.len()
        invariant
            i <= rooms@.len(),
            rm == spec_rooms_model(rooms@),
            spec_active_index_ok(accounts, filter, *idx),
            forall|pair: Pair|
                #![trigger collected@.contains(pair)]
                collected@.contains(pair) <==> exists|k: int|
                    0 <= k < i && spec_is_active_account(accounts, (#[trigger] rm[k]).account)
                        && rm[k].room == pair.first && rm[k].is_space && rm[k].children.contains(
                        pair.second,
                    ),
        decreases rooms@.len() - i,
    {
        if rooms[i].is_space && is_active_account(
            Ghost(accounts),
            Ghost(filter),
            idx,
            rooms[i].account,
        ) {
            let parent = rooms[i].room;
            let mut j: usize = 0;
            while j < rooms[i].children.len()
                invariant
                    i < rooms@.len(),
                    j <= rooms@[i as int].children@.len(),
                    rm == spec_rooms_model(rooms@),
                    rm[i as int] == rooms@[i as int]@,
                    parent == rm[i as int].room,
                    rm[i as int].is_space,
                    spec_is_active_account(accounts, rm[i as int].account),
                    forall|pair: Pair|
                        #![trigger collected@.contains(pair)]
                        collected@.contains(pair) <==> ((exists|k: int|
                            0 <= k < i && spec_is_active_account(
                                accounts,
                                (#[trigger] rm[k]).account,
                            ) && rm[k].room == pair.first && rm[k].is_space
                                && rm[k].children.contains(pair.second)) || (pair.first == parent
                            && rm[i as int].children.take(j as int).contains(pair.second))),
                decreases rooms@[i as int].children@.len() - j,
            {
                let child = rooms[i].children[j];
                let pair = Pair { first: parent, second: child };
                let ghost prev = collected@;
                collected.push(pair);
                proof {
                    lemma_push_contains(prev, pair);
                    lemma_push_contains(rm[i as int].children.take(j as int), child);
                    assert(rm[i as int].children.take(j + 1) =~= rm[i as int].children.take(
                        j as int,
                    ).push(child));
                }
                j += 1;
            }
            proof {
                assert(rm[i as int].children.take(rooms@[i as int].children@.len() as int)
                    =~= rm[i as int].children);
                assert forall|pair: Pair|
                    #![trigger collected@.contains(pair)]
                    collected@.contains(pair) <==> exists|k: int|
                        0 <= k < i + 1 && spec_is_active_account(
                            accounts,
                            (#[trigger] rm[k]).account,
                        ) && rm[k].room == pair.first && rm[k].is_space && rm[k].children.contains(
                            pair.second,
                        ) by {
                    if collected@.contains(pair) {
                        if exists|k: int|
                            0 <= k < i && spec_is_active_account(
                                accounts,
                                (#[trigger] rm[k]).account,
                            ) && rm[k].room == pair.first && rm[k].is_space
                                && rm[k].children.contains(pair.second) {
                            let k = choose|k: int|
                                0 <= k < i && spec_is_active_account(
                                    accounts,
                                    (#[trigger] rm[k]).account,
                                ) && rm[k].room == pair.first && rm[k].is_space
                                    && rm[k].children.contains(pair.second);
                            assert(0 <= k < i + 1);
                        } else {
                            assert(rm[i as int].room == pair.first
                                && rm[i as int].children.contains(pair.second));
                        }
                    }
                    if exists|k: int|
                        0 <= k < i + 1 && spec_is_active_account(
                            accounts,
                            (#[trigger] rm[k]).account,
                        ) && rm[k].room == pair.first && rm[k].is_space && rm[k].children.contains(
                            pair.second,
                        ) {
                        let k = choose|k: int|
                            0 <= k < i + 1 && spec_is_active_account(
                                accounts,
                                (#[trigger] rm[k]).account,
                            ) && rm[k].room == pair.first && rm[k].is_space
                                && rm[k].children.contains(pair.second);
                        if k == i as int {
                            assert(pair.first == parent && rm[i as int].children.contains(
                                pair.second,
                            ));
                        }
                    }
                }
            }
        } else {
            proof {
                assert(rm[i as int] == rooms@[i as int]@);
                assert forall|pair: Pair|
                    #![trigger collected@.contains(pair)]
                    collected@.contains(pair) <==> exists|k: int|
                        0 <= k < i + 1 && spec_is_active_account(
                            accounts,
                            (#[trigger] rm[k]).account,
                        ) && rm[k].room == pair.first && rm[k].is_space && rm[k].children.contains(
                            pair.second,
                        ) by {
                    if exists|k: int|
                        0 <= k < i + 1 && spec_is_active_account(
                            accounts,
                            (#[trigger] rm[k]).account,
                        ) && rm[k].room == pair.first && rm[k].is_space && rm[k].children.contains(
                            pair.second,
                        ) {
                        let k = choose|k: int|
                            0 <= k < i + 1 && spec_is_active_account(
                                accounts,
                                (#[trigger] rm[k]).account,
                            ) && rm[k].room == pair.first && rm[k].is_space
                                && rm[k].children.contains(pair.second);
                        assert(k < i as int);
                    }
                }
            }
        }
        i += 1;
    }

    sort_dedup_pairs(&collected)
}

/// Builds the deterministically sorted `SpaceEdge` vector matching
/// `spec_space_edge_exists`, `spec_space_edge_kind`, and `has_opposite`.
pub(super) fn build_space_edges(
    Ghost(accounts): Ghost<Seq<AccountObs>>,
    idx: &ActiveIndex,
    rooms: &[RoomObs],
    aggs: &[RoomAgg],
    filter: &Filter,
) -> (edges: Vec<SpaceEdge>)
    requires
        spec_active_index_ok(accounts, filter@, *idx),
        spec_room_aggs_ok(accounts, spec_rooms_model(rooms@), filter@, aggs@),
    ensures
        spec_space_edges_sorted(edges@),
        forall|i: int|
            0 <= i < edges@.len() ==> {
                let e = #[trigger] edges@[i];
                let rm = spec_rooms_model(rooms@);
                &&& spec_space_edge_exists(accounts, rm, filter@, e.parent, e.child)
                &&& e.kind == spec_space_edge_kind(accounts, rm, e.parent, e.child)
                &&& e.has_opposite == spec_space_edge_exists(
                    accounts,
                    rm,
                    filter@,
                    e.child,
                    e.parent,
                )
            },
        forall|p: u64, c: u64|
            #![trigger spec_space_edge_exists(accounts, spec_rooms_model(rooms@), filter@, p, c)]
            spec_space_edge_exists(accounts, spec_rooms_model(rooms@), filter@, p, c) ==> exists|
                i: int,
            |
                0 <= i < edges@.len() && (#[trigger] edges@[i]).parent == p && edges@[i].child == c,
{
    let ghost rm = spec_rooms_model(rooms@);
    if !filter.show_hierarchy {
        return Vec::new();
    }
    let listed_pairs = collect_listed_child_pairs(Ghost(accounts), Ghost(filter@), idx, rooms);

    // Part 1: candidates from m.space.child listings (canonical = false).
    let mut cands_raw: Vec<EdgeCand> = Vec::new();
    let mut li: usize = 0;
    while li < listed_pairs.len()
        invariant
            li <= listed_pairs@.len(),
            rm == spec_rooms_model(rooms@),
            filter.show_hierarchy,
            spec_room_aggs_ok(accounts, rm, filter@, aggs@),
            spec_pairs_sorted(listed_pairs@),
            forall|p: u64, c: u64|
                #![trigger listed_pairs@.contains(Pair { first: p, second: c })]
                #![trigger spec_space_lists_child(accounts, rm, p, c)]
                listed_pairs@.contains(Pair { first: p, second: c }) <==> spec_space_lists_child(
                    accounts,
                    rm,
                    p,
                    c,
                ),
            forall|p: u64, c: u64|
                #![trigger spec_has_edge_cand(cands_raw@, p, c)]
                spec_has_edge_cand(cands_raw@, p, c) <==> (p != c && spec_emitted_space(
                    accounts,
                    rm,
                    filter@,
                    p,
                ) && spec_emitted_room_or_space(accounts, rm, filter@, c) && listed_pairs@.take(
                    li as int,
                ).contains(Pair { first: p, second: c })),
            forall|p: u64, c: u64|
                #![trigger spec_has_canon_edge_cand(cands_raw@, p, c)]
                !spec_has_canon_edge_cand(cands_raw@, p, c),
        decreases listed_pairs@.len() - li,
    {
        let pair = listed_pairs[li];
        let p = pair.first;
        let c = pair.second;
        let ghost prev = cands_raw@;
        if p != c && agg_emitted_space(Ghost(accounts), Ghost(rm), Ghost(filter@), aggs, p)
            && agg_emitted_room_or_space(Ghost(accounts), Ghost(rm), Ghost(filter@), aggs, c) {
            let cand = EdgeCand { parent: p, child: c, canonical: false };
            cands_raw.push(cand);
            proof {
                lemma_push_contains(listed_pairs@.take(li as int), pair);
                assert(listed_pairs@.take(li + 1) =~= listed_pairs@.take(li as int).push(pair));
                assert forall|pp: u64, cc: u64|
                    #![trigger spec_has_edge_cand(cands_raw@, pp, cc)]
                    spec_has_edge_cand(cands_raw@, pp, cc) <==> (pp != cc && spec_emitted_space(
                        accounts,
                        rm,
                        filter@,
                        pp,
                    ) && spec_emitted_room_or_space(accounts, rm, filter@, cc)
                        && listed_pairs@.take(li + 1).contains(Pair { first: pp, second: cc })) by {
                    if spec_has_edge_cand(cands_raw@, pp, cc) {
                        let k = choose|k: int|
                            0 <= k < cands_raw@.len() && (#[trigger] cands_raw@[k]).parent == pp
                                && cands_raw@[k].child == cc;
                        if k < prev.len() {
                            assert(prev[k] == cands_raw@[k]);
                            assert(spec_has_edge_cand(prev, pp, cc));
                        } else {
                            assert(pp == p && cc == c);
                        }
                    }
                    if pp != cc && spec_emitted_space(accounts, rm, filter@, pp)
                        && spec_emitted_room_or_space(accounts, rm, filter@, cc)
                        && listed_pairs@.take(li + 1).contains(Pair { first: pp, second: cc }) {
                        if listed_pairs@.take(li as int).contains(Pair { first: pp, second: cc }) {
                            assert(spec_has_edge_cand(prev, pp, cc));
                            let k = choose|k: int|
                                0 <= k < prev.len() && (#[trigger] prev[k]).parent == pp
                                    && prev[k].child == cc;
                            assert(cands_raw@[k] == prev[k]);
                        } else {
                            assert(pp == p && cc == c);
                            assert(cands_raw@[prev.len() as int] == cand);
                        }
                    }
                }
                assert forall|pp: u64, cc: u64|
                    #![trigger spec_has_canon_edge_cand(cands_raw@, pp, cc)]
                    !spec_has_canon_edge_cand(cands_raw@, pp, cc) by {
                    if spec_has_canon_edge_cand(cands_raw@, pp, cc) {
                        let k = choose|k: int|
                            0 <= k < cands_raw@.len() && (#[trigger] cands_raw@[k]).parent == pp
                                && cands_raw@[k].child == cc && cands_raw@[k].canonical;
                        if k < prev.len() {
                            assert(prev[k] == cands_raw@[k]);
                            assert(spec_has_canon_edge_cand(prev, pp, cc));
                        }
                    }
                }
            }
        } else {
            proof {
                lemma_push_contains(listed_pairs@.take(li as int), pair);
                assert(listed_pairs@.take(li + 1) =~= listed_pairs@.take(li as int).push(pair));
            }
        }
        li += 1;
    }

    proof {
        assert(listed_pairs@.take(listed_pairs@.len() as int) =~= listed_pairs@);
    }

    // Part 2: candidates from valid m.space.parent claims.
    let mut ri: usize = 0;
    while ri < rooms.len()
        invariant
            ri <= rooms@.len(),
            rm == spec_rooms_model(rooms@),
            filter.show_hierarchy,
            spec_active_index_ok(accounts, filter@, *idx),
            spec_room_aggs_ok(accounts, rm, filter@, aggs@),
            spec_pairs_sorted(listed_pairs@),
            forall|p: u64, c: u64|
                #![trigger listed_pairs@.contains(Pair { first: p, second: c })]
                #![trigger spec_space_lists_child(accounts, rm, p, c)]
                listed_pairs@.contains(Pair { first: p, second: c }) <==> spec_space_lists_child(
                    accounts,
                    rm,
                    p,
                    c,
                ),
            forall|p: u64, c: u64|
                #![trigger spec_has_edge_cand(cands_raw@, p, c)]
                spec_has_edge_cand(cands_raw@, p, c) <==> (p != c && spec_emitted_space(
                    accounts,
                    rm,
                    filter@,
                    p,
                ) && spec_emitted_room_or_space(accounts, rm, filter@, c) && (
                spec_space_lists_child(accounts, rm, p, c) || exists|k: int|
                    0 <= k < ri && spec_is_active_account(accounts, (#[trigger] rm[k]).account)
                        && rm[k].room == c && spec_obs_valid_parent(
                        accounts,
                        rm,
                        rm[k],
                        p,
                        false,
                    ))),
            forall|p: u64, c: u64|
                #![trigger spec_has_canon_edge_cand(cands_raw@, p, c)]
                spec_has_canon_edge_cand(cands_raw@, p, c) <==> (p != c && spec_emitted_space(
                    accounts,
                    rm,
                    filter@,
                    p,
                ) && spec_emitted_room_or_space(accounts, rm, filter@, c) && exists|k: int|
                    0 <= k < ri && spec_is_active_account(accounts, (#[trigger] rm[k]).account)
                        && rm[k].room == c && spec_obs_valid_parent(accounts, rm, rm[k], p, true)),
        decreases rooms@.len() - ri,
    {
        let acct = rooms[ri].account;
        let child = rooms[ri].room;
        if is_active_account(Ghost(accounts), Ghost(filter@), idx, acct)
            && agg_emitted_room_or_space(Ghost(accounts), Ghost(rm), Ghost(filter@), aggs, child) {
            let mut pi: usize = 0;
            while pi < rooms[ri].parents.len()
                invariant
                    ri < rooms@.len(),
                    pi <= rooms@[ri as int].parents@.len(),
                    rm == spec_rooms_model(rooms@),
                    rm[ri as int] == rooms@[ri as int]@,
                    filter.show_hierarchy,
                    spec_active_index_ok(accounts, filter@, *idx),
                    spec_room_aggs_ok(accounts, rm, filter@, aggs@),
                    spec_pairs_sorted(listed_pairs@),
                    child == rm[ri as int].room,
                    spec_is_active_account(accounts, rm[ri as int].account),
                    spec_emitted_room_or_space(accounts, rm, filter@, child),
                    forall|p: u64, c: u64|
                        #![trigger listed_pairs@.contains(Pair { first: p, second: c })]
                        #![trigger spec_space_lists_child(accounts, rm, p, c)]
                        listed_pairs@.contains(Pair { first: p, second: c })
                            <==> spec_space_lists_child(accounts, rm, p, c),
                    forall|p: u64, c: u64|
                        #![trigger spec_has_edge_cand(cands_raw@, p, c)]
                        spec_has_edge_cand(cands_raw@, p, c) <==> (p != c && spec_emitted_space(
                            accounts,
                            rm,
                            filter@,
                            p,
                        ) && spec_emitted_room_or_space(accounts, rm, filter@, c) && (
                        spec_space_lists_child(accounts, rm, p, c) || (exists|k: int|
                            0 <= k < ri && spec_is_active_account(
                                accounts,
                                (#[trigger] rm[k]).account,
                            ) && rm[k].room == c && spec_obs_valid_parent(
                                accounts,
                                rm,
                                rm[k],
                                p,
                                false,
                            )) || (c == child && exists|j: int|
                            0 <= j < pi && (#[trigger] rm[ri as int].parents[j]).space == p && (
                            spec_space_lists_child(accounts, rm, p, child)
                                || spec_space_allows_sender(
                                accounts,
                                rm,
                                p,
                                rm[ri as int].parents[j].sender_level,
                            ))))),
                    forall|p: u64, c: u64|
                        #![trigger spec_has_canon_edge_cand(cands_raw@, p, c)]
                        spec_has_canon_edge_cand(cands_raw@, p, c) <==> (p != c
                            && spec_emitted_space(accounts, rm, filter@, p)
                            && spec_emitted_room_or_space(accounts, rm, filter@, c) && ((exists|
                            k: int,
                        |
                            0 <= k < ri && spec_is_active_account(
                                accounts,
                                (#[trigger] rm[k]).account,
                            ) && rm[k].room == c && spec_obs_valid_parent(
                                accounts,
                                rm,
                                rm[k],
                                p,
                                true,
                            )) || (c == child && exists|j: int|
                            0 <= j < pi && (#[trigger] rm[ri as int].parents[j]).space == p
                                && rm[ri as int].parents[j].canonical && (spec_space_lists_child(
                                accounts,
                                rm,
                                p,
                                child,
                            ) || spec_space_allows_sender(
                                accounts,
                                rm,
                                p,
                                rm[ri as int].parents[j].sender_level,
                            ))))),
                decreases rooms@[ri as int].parents@.len() - pi,
            {
                let claim = rooms[ri].parents[pi];
                let parent = claim.space;
                let ghost prev = cands_raw@;
                let ok_valid = parent != child && agg_emitted_space(
                    Ghost(accounts),
                    Ghost(rm),
                    Ghost(filter@),
                    aggs,
                    parent,
                ) && (binary_search_pair(&listed_pairs, parent, child).is_some()
                    || agg_space_allows_sender(
                    Ghost(accounts),
                    Ghost(rm),
                    Ghost(filter@),
                    aggs,
                    parent,
                    claim.sender_level,
                ));
                if ok_valid {
                    let cand = EdgeCand { parent, child, canonical: claim.canonical };
                    cands_raw.push(cand);
                    proof {
                        assert forall|p: u64, c: u64|
                            #![trigger spec_has_edge_cand(cands_raw@, p, c)]
                            spec_has_edge_cand(cands_raw@, p, c) <==> (p != c && spec_emitted_space(
                                accounts,
                                rm,
                                filter@,
                                p,
                            ) && spec_emitted_room_or_space(accounts, rm, filter@, c) && (
                            spec_space_lists_child(accounts, rm, p, c) || (exists|k: int|
                                0 <= k < ri && spec_is_active_account(
                                    accounts,
                                    (#[trigger] rm[k]).account,
                                ) && rm[k].room == c && spec_obs_valid_parent(
                                    accounts,
                                    rm,
                                    rm[k],
                                    p,
                                    false,
                                )) || (c == child && exists|j: int|
                                0 <= j < pi + 1 && (#[trigger] rm[ri as int].parents[j]).space == p
                                    && (spec_space_lists_child(accounts, rm, p, child)
                                    || spec_space_allows_sender(
                                    accounts,
                                    rm,
                                    p,
                                    rm[ri as int].parents[j].sender_level,
                                ))))) by {
                            if spec_has_edge_cand(cands_raw@, p, c) {
                                let t = choose|t: int|
                                    0 <= t < cands_raw@.len() && (#[trigger] cands_raw@[t]).parent
                                        == p && cands_raw@[t].child == c;
                                if t < prev.len() {
                                    assert(prev[t] == cands_raw@[t]);
                                    assert(spec_has_edge_cand(prev, p, c));
                                    if c == child && exists|j: int|
                                        0 <= j < pi && (#[trigger] rm[ri as int].parents[j]).space
                                            == p && (spec_space_lists_child(accounts, rm, p, child)
                                            || spec_space_allows_sender(
                                            accounts,
                                            rm,
                                            p,
                                            rm[ri as int].parents[j].sender_level,
                                        )) {
                                        let j = choose|j: int|
                                            0 <= j < pi && (
                                            #[trigger] rm[ri as int].parents[j]).space == p && (
                                            spec_space_lists_child(accounts, rm, p, child)
                                                || spec_space_allows_sender(
                                                accounts,
                                                rm,
                                                p,
                                                rm[ri as int].parents[j].sender_level,
                                            ));
                                        assert(0 <= j < pi + 1);
                                    }
                                } else {
                                    assert(p == parent && c == child);
                                    assert(rm[ri as int].parents[pi as int] == claim);
                                }
                            }
                            if p != c && spec_emitted_space(accounts, rm, filter@, p)
                                && spec_emitted_room_or_space(accounts, rm, filter@, c) && (
                            spec_space_lists_child(accounts, rm, p, c) || (exists|k: int|
                                0 <= k < ri && spec_is_active_account(
                                    accounts,
                                    (#[trigger] rm[k]).account,
                                ) && rm[k].room == c && spec_obs_valid_parent(
                                    accounts,
                                    rm,
                                    rm[k],
                                    p,
                                    false,
                                )) || (c == child && exists|j: int|
                                0 <= j < pi + 1 && (#[trigger] rm[ri as int].parents[j]).space == p
                                    && (spec_space_lists_child(accounts, rm, p, child)
                                    || spec_space_allows_sender(
                                    accounts,
                                    rm,
                                    p,
                                    rm[ri as int].parents[j].sender_level,
                                )))) {
                                if c == child && p == parent {
                                    assert(cands_raw@[prev.len() as int] == cand);
                                } else {
                                    if c == child && exists|j: int|
                                        0 <= j < pi + 1 && (
                                        #[trigger] rm[ri as int].parents[j]).space == p && (
                                        spec_space_lists_child(accounts, rm, p, child)
                                            || spec_space_allows_sender(
                                            accounts,
                                            rm,
                                            p,
                                            rm[ri as int].parents[j].sender_level,
                                        )) {
                                        let j = choose|j: int|
                                            0 <= j < pi + 1 && (
                                            #[trigger] rm[ri as int].parents[j]).space == p && (
                                            spec_space_lists_child(accounts, rm, p, child)
                                                || spec_space_allows_sender(
                                                accounts,
                                                rm,
                                                p,
                                                rm[ri as int].parents[j].sender_level,
                                            ));
                                        assert(j < pi as int);
                                    }
                                    assert(spec_has_edge_cand(prev, p, c));
                                    let t = choose|t: int|
                                        0 <= t < prev.len() && (#[trigger] prev[t]).parent == p
                                            && prev[t].child == c;
                                    assert(cands_raw@[t] == prev[t]);
                                }
                            }
                        }
                        assert forall|p: u64, c: u64|
                            #![trigger spec_has_canon_edge_cand(cands_raw@, p, c)]
                            spec_has_canon_edge_cand(cands_raw@, p, c) <==> (p != c
                                && spec_emitted_space(accounts, rm, filter@, p)
                                && spec_emitted_room_or_space(accounts, rm, filter@, c) && ((exists|
                                k: int,
                            |
                                0 <= k < ri && spec_is_active_account(
                                    accounts,
                                    (#[trigger] rm[k]).account,
                                ) && rm[k].room == c && spec_obs_valid_parent(
                                    accounts,
                                    rm,
                                    rm[k],
                                    p,
                                    true,
                                )) || (c == child && exists|j: int|
                                0 <= j < pi + 1 && (#[trigger] rm[ri as int].parents[j]).space == p
                                    && rm[ri as int].parents[j].canonical && (
                                spec_space_lists_child(accounts, rm, p, child)
                                    || spec_space_allows_sender(
                                    accounts,
                                    rm,
                                    p,
                                    rm[ri as int].parents[j].sender_level,
                                ))))) by {
                            if spec_has_canon_edge_cand(cands_raw@, p, c) {
                                let t = choose|t: int|
                                    0 <= t < cands_raw@.len() && (#[trigger] cands_raw@[t]).parent
                                        == p && cands_raw@[t].child == c && cands_raw@[t].canonical;
                                if t < prev.len() {
                                    assert(prev[t] == cands_raw@[t]);
                                    assert(spec_has_canon_edge_cand(prev, p, c));
                                    if c == child && exists|j: int|
                                        0 <= j < pi && (#[trigger] rm[ri as int].parents[j]).space
                                            == p && rm[ri as int].parents[j].canonical && (
                                        spec_space_lists_child(accounts, rm, p, child)
                                            || spec_space_allows_sender(
                                            accounts,
                                            rm,
                                            p,
                                            rm[ri as int].parents[j].sender_level,
                                        )) {
                                        let j = choose|j: int|
                                            0 <= j < pi && (
                                            #[trigger] rm[ri as int].parents[j]).space == p
                                                && rm[ri as int].parents[j].canonical && (
                                            spec_space_lists_child(accounts, rm, p, child)
                                                || spec_space_allows_sender(
                                                accounts,
                                                rm,
                                                p,
                                                rm[ri as int].parents[j].sender_level,
                                            ));
                                        assert(0 <= j < pi + 1);
                                    }
                                } else {
                                    assert(p == parent && c == child && claim.canonical);
                                    assert(rm[ri as int].parents[pi as int] == claim);
                                }
                            }
                            if p != c && spec_emitted_space(accounts, rm, filter@, p)
                                && spec_emitted_room_or_space(accounts, rm, filter@, c) && ((exists|
                                k: int,
                            |
                                0 <= k < ri && spec_is_active_account(
                                    accounts,
                                    (#[trigger] rm[k]).account,
                                ) && rm[k].room == c && spec_obs_valid_parent(
                                    accounts,
                                    rm,
                                    rm[k],
                                    p,
                                    true,
                                )) || (c == child && exists|j: int|
                                0 <= j < pi + 1 && (#[trigger] rm[ri as int].parents[j]).space == p
                                    && rm[ri as int].parents[j].canonical && (
                                spec_space_lists_child(accounts, rm, p, child)
                                    || spec_space_allows_sender(
                                    accounts,
                                    rm,
                                    p,
                                    rm[ri as int].parents[j].sender_level,
                                )))) {
                                if c == child && p == parent && claim.canonical {
                                    assert(cands_raw@[prev.len() as int] == cand);
                                } else {
                                    if c == child && exists|j: int|
                                        0 <= j < pi + 1 && (
                                        #[trigger] rm[ri as int].parents[j]).space == p
                                            && rm[ri as int].parents[j].canonical && (
                                        spec_space_lists_child(accounts, rm, p, child)
                                            || spec_space_allows_sender(
                                            accounts,
                                            rm,
                                            p,
                                            rm[ri as int].parents[j].sender_level,
                                        )) {
                                        let j = choose|j: int|
                                            0 <= j < pi + 1 && (
                                            #[trigger] rm[ri as int].parents[j]).space == p
                                                && rm[ri as int].parents[j].canonical && (
                                            spec_space_lists_child(accounts, rm, p, child)
                                                || spec_space_allows_sender(
                                                accounts,
                                                rm,
                                                p,
                                                rm[ri as int].parents[j].sender_level,
                                            ));
                                        assert(j < pi as int);
                                    }
                                    assert(spec_has_canon_edge_cand(prev, p, c));
                                    let t = choose|t: int|
                                        0 <= t < prev.len() && (#[trigger] prev[t]).parent == p
                                            && prev[t].child == c && prev[t].canonical;
                                    assert(cands_raw@[t] == prev[t]);
                                }
                            }
                        }
                    }
                } else {
                    proof {
                        assert forall|p: u64, c: u64|
                            #![trigger spec_has_edge_cand(cands_raw@, p, c)]
                            spec_has_edge_cand(cands_raw@, p, c) <==> (p != c && spec_emitted_space(
                                accounts,
                                rm,
                                filter@,
                                p,
                            ) && spec_emitted_room_or_space(accounts, rm, filter@, c) && (
                            spec_space_lists_child(accounts, rm, p, c) || (exists|k: int|
                                0 <= k < ri && spec_is_active_account(
                                    accounts,
                                    (#[trigger] rm[k]).account,
                                ) && rm[k].room == c && spec_obs_valid_parent(
                                    accounts,
                                    rm,
                                    rm[k],
                                    p,
                                    false,
                                )) || (c == child && exists|j: int|
                                0 <= j < pi + 1 && (#[trigger] rm[ri as int].parents[j]).space == p
                                    && (spec_space_lists_child(accounts, rm, p, child)
                                    || spec_space_allows_sender(
                                    accounts,
                                    rm,
                                    p,
                                    rm[ri as int].parents[j].sender_level,
                                ))))) by {
                            if c == child && exists|j: int|
                                0 <= j < pi && (#[trigger] rm[ri as int].parents[j]).space == p && (
                                spec_space_lists_child(accounts, rm, p, child)
                                    || spec_space_allows_sender(
                                    accounts,
                                    rm,
                                    p,
                                    rm[ri as int].parents[j].sender_level,
                                )) {
                                let j = choose|j: int|
                                    0 <= j < pi && (#[trigger] rm[ri as int].parents[j]).space == p
                                        && (spec_space_lists_child(accounts, rm, p, child)
                                        || spec_space_allows_sender(
                                        accounts,
                                        rm,
                                        p,
                                        rm[ri as int].parents[j].sender_level,
                                    ));
                                assert(0 <= j < pi + 1);
                            }
                            if p != c && spec_emitted_space(accounts, rm, filter@, p) && c == child
                                && exists|j: int|
                                0 <= j < pi + 1 && (#[trigger] rm[ri as int].parents[j]).space == p
                                    && (spec_space_lists_child(accounts, rm, p, child)
                                    || spec_space_allows_sender(
                                    accounts,
                                    rm,
                                    p,
                                    rm[ri as int].parents[j].sender_level,
                                )) {
                                let j = choose|j: int|
                                    0 <= j < pi + 1 && (#[trigger] rm[ri as int].parents[j]).space
                                        == p && (spec_space_lists_child(accounts, rm, p, child)
                                        || spec_space_allows_sender(
                                        accounts,
                                        rm,
                                        p,
                                        rm[ri as int].parents[j].sender_level,
                                    ));
                                assert(j < pi as int);
                            }
                        }
                        assert forall|p: u64, c: u64|
                            #![trigger spec_has_canon_edge_cand(cands_raw@, p, c)]
                            spec_has_canon_edge_cand(cands_raw@, p, c) <==> (p != c
                                && spec_emitted_space(accounts, rm, filter@, p)
                                && spec_emitted_room_or_space(accounts, rm, filter@, c) && ((exists|
                                k: int,
                            |
                                0 <= k < ri && spec_is_active_account(
                                    accounts,
                                    (#[trigger] rm[k]).account,
                                ) && rm[k].room == c && spec_obs_valid_parent(
                                    accounts,
                                    rm,
                                    rm[k],
                                    p,
                                    true,
                                )) || (c == child && exists|j: int|
                                0 <= j < pi + 1 && (#[trigger] rm[ri as int].parents[j]).space == p
                                    && rm[ri as int].parents[j].canonical && (
                                spec_space_lists_child(accounts, rm, p, child)
                                    || spec_space_allows_sender(
                                    accounts,
                                    rm,
                                    p,
                                    rm[ri as int].parents[j].sender_level,
                                ))))) by {
                            if c == child && exists|j: int|
                                0 <= j < pi && (#[trigger] rm[ri as int].parents[j]).space == p
                                    && rm[ri as int].parents[j].canonical && (
                                spec_space_lists_child(accounts, rm, p, child)
                                    || spec_space_allows_sender(
                                    accounts,
                                    rm,
                                    p,
                                    rm[ri as int].parents[j].sender_level,
                                )) {
                                let j = choose|j: int|
                                    0 <= j < pi && (#[trigger] rm[ri as int].parents[j]).space == p
                                        && rm[ri as int].parents[j].canonical && (
                                    spec_space_lists_child(accounts, rm, p, child)
                                        || spec_space_allows_sender(
                                        accounts,
                                        rm,
                                        p,
                                        rm[ri as int].parents[j].sender_level,
                                    ));
                                assert(0 <= j < pi + 1);
                            }
                            if p != c && spec_emitted_space(accounts, rm, filter@, p) && c == child
                                && exists|j: int|
                                0 <= j < pi + 1 && (#[trigger] rm[ri as int].parents[j]).space == p
                                    && rm[ri as int].parents[j].canonical && (
                                spec_space_lists_child(accounts, rm, p, child)
                                    || spec_space_allows_sender(
                                    accounts,
                                    rm,
                                    p,
                                    rm[ri as int].parents[j].sender_level,
                                )) {
                                let j = choose|j: int|
                                    0 <= j < pi + 1 && (#[trigger] rm[ri as int].parents[j]).space
                                        == p && rm[ri as int].parents[j].canonical && (
                                    spec_space_lists_child(accounts, rm, p, child)
                                        || spec_space_allows_sender(
                                        accounts,
                                        rm,
                                        p,
                                        rm[ri as int].parents[j].sender_level,
                                    ));
                                assert(j < pi as int);
                            }
                        }
                    }
                }
                pi += 1;
            }
            proof {
                assert forall|p: u64, c: u64|
                    #![trigger spec_has_edge_cand(cands_raw@, p, c)]
                    spec_has_edge_cand(cands_raw@, p, c) <==> (p != c && spec_emitted_space(
                        accounts,
                        rm,
                        filter@,
                        p,
                    ) && spec_emitted_room_or_space(accounts, rm, filter@, c) && (
                    spec_space_lists_child(accounts, rm, p, c) || exists|k: int|
                        0 <= k < ri + 1 && spec_is_active_account(
                            accounts,
                            (#[trigger] rm[k]).account,
                        ) && rm[k].room == c && spec_obs_valid_parent(
                            accounts,
                            rm,
                            rm[k],
                            p,
                            false,
                        ))) by {
                    if c == child && spec_obs_valid_parent(accounts, rm, rm[ri as int], p, false) {
                        assert(rm[ri as int].room == c);
                    }
                    if exists|k: int|
                        0 <= k < ri + 1 && spec_is_active_account(
                            accounts,
                            (#[trigger] rm[k]).account,
                        ) && rm[k].room == c && spec_obs_valid_parent(
                            accounts,
                            rm,
                            rm[k],
                            p,
                            false,
                        ) {
                        let k = choose|k: int|
                            0 <= k < ri + 1 && spec_is_active_account(
                                accounts,
                                (#[trigger] rm[k]).account,
                            ) && rm[k].room == c && spec_obs_valid_parent(
                                accounts,
                                rm,
                                rm[k],
                                p,
                                false,
                            );
                        if k == ri as int {
                            assert(c == child);
                        }
                    }
                }
                assert forall|p: u64, c: u64|
                    #![trigger spec_has_canon_edge_cand(cands_raw@, p, c)]
                    spec_has_canon_edge_cand(cands_raw@, p, c) <==> (p != c && spec_emitted_space(
                        accounts,
                        rm,
                        filter@,
                        p,
                    ) && spec_emitted_room_or_space(accounts, rm, filter@, c) && exists|k: int|
                        0 <= k < ri + 1 && spec_is_active_account(
                            accounts,
                            (#[trigger] rm[k]).account,
                        ) && rm[k].room == c && spec_obs_valid_parent(
                            accounts,
                            rm,
                            rm[k],
                            p,
                            true,
                        )) by {
                    if c == child && spec_obs_valid_parent(accounts, rm, rm[ri as int], p, true) {
                        assert(rm[ri as int].room == c);
                    }
                    if exists|k: int|
                        0 <= k < ri + 1 && spec_is_active_account(
                            accounts,
                            (#[trigger] rm[k]).account,
                        ) && rm[k].room == c && spec_obs_valid_parent(
                            accounts,
                            rm,
                            rm[k],
                            p,
                            true,
                        ) {
                        let k = choose|k: int|
                            0 <= k < ri + 1 && spec_is_active_account(
                                accounts,
                                (#[trigger] rm[k]).account,
                            ) && rm[k].room == c && spec_obs_valid_parent(
                                accounts,
                                rm,
                                rm[k],
                                p,
                                true,
                            );
                        if k == ri as int {
                            assert(c == child);
                        }
                    }
                }
            }
        } else {
            proof {
                assert(rm[ri as int] == rooms@[ri as int]@);
                assert forall|p: u64, c: u64|
                    #![trigger spec_has_edge_cand(cands_raw@, p, c)]
                    spec_has_edge_cand(cands_raw@, p, c) <==> (p != c && spec_emitted_space(
                        accounts,
                        rm,
                        filter@,
                        p,
                    ) && spec_emitted_room_or_space(accounts, rm, filter@, c) && (
                    spec_space_lists_child(accounts, rm, p, c) || exists|k: int|
                        0 <= k < ri + 1 && spec_is_active_account(
                            accounts,
                            (#[trigger] rm[k]).account,
                        ) && rm[k].room == c && spec_obs_valid_parent(
                            accounts,
                            rm,
                            rm[k],
                            p,
                            false,
                        ))) by {
                    if p != c && spec_emitted_space(accounts, rm, filter@, p)
                        && spec_emitted_room_or_space(accounts, rm, filter@, c) && exists|k: int|
                        0 <= k < ri + 1 && spec_is_active_account(
                            accounts,
                            (#[trigger] rm[k]).account,
                        ) && rm[k].room == c && spec_obs_valid_parent(
                            accounts,
                            rm,
                            rm[k],
                            p,
                            false,
                        ) {
                        let k = choose|k: int|
                            0 <= k < ri + 1 && spec_is_active_account(
                                accounts,
                                (#[trigger] rm[k]).account,
                            ) && rm[k].room == c && spec_obs_valid_parent(
                                accounts,
                                rm,
                                rm[k],
                                p,
                                false,
                            );
                        assert(k < ri as int);
                    }
                }
                assert forall|p: u64, c: u64|
                    #![trigger spec_has_canon_edge_cand(cands_raw@, p, c)]
                    spec_has_canon_edge_cand(cands_raw@, p, c) <==> (p != c && spec_emitted_space(
                        accounts,
                        rm,
                        filter@,
                        p,
                    ) && spec_emitted_room_or_space(accounts, rm, filter@, c) && exists|k: int|
                        0 <= k < ri + 1 && spec_is_active_account(
                            accounts,
                            (#[trigger] rm[k]).account,
                        ) && rm[k].room == c && spec_obs_valid_parent(
                            accounts,
                            rm,
                            rm[k],
                            p,
                            true,
                        )) by {
                    if p != c && spec_emitted_space(accounts, rm, filter@, p)
                        && spec_emitted_room_or_space(accounts, rm, filter@, c) && exists|k: int|
                        0 <= k < ri + 1 && spec_is_active_account(
                            accounts,
                            (#[trigger] rm[k]).account,
                        ) && rm[k].room == c && spec_obs_valid_parent(
                            accounts,
                            rm,
                            rm[k],
                            p,
                            true,
                        ) {
                        let k = choose|k: int|
                            0 <= k < ri + 1 && spec_is_active_account(
                                accounts,
                                (#[trigger] rm[k]).account,
                            ) && rm[k].room == c && spec_obs_valid_parent(
                                accounts,
                                rm,
                                rm[k],
                                p,
                                true,
                            );
                        assert(k < ri as int);
                    }
                }
            }
        }
        ri += 1;
    }

    let merged = sort_merge_edge_cands(&cands_raw);
    let mut edges: Vec<SpaceEdge> = Vec::new();
    let mut ei: usize = 0;
    while ei < merged.len()
        invariant
            ei <= merged@.len(),
            rm == spec_rooms_model(rooms@),
            filter.show_hierarchy,
            spec_edge_cands_sorted(merged@),
            forall|p: u64, c: u64|
                #![trigger spec_has_edge_cand(merged@, p, c)]
                #![trigger spec_space_edge_exists(accounts, rm, filter@, p, c)]
                spec_has_edge_cand(merged@, p, c) <==> spec_space_edge_exists(
                    accounts,
                    rm,
                    filter@,
                    p,
                    c,
                ),
            forall|p: u64, c: u64|
                #![trigger spec_has_canon_edge_cand(merged@, p, c)]
                spec_has_canon_edge_cand(merged@, p, c) <==> (spec_space_edge_exists(
                    accounts,
                    rm,
                    filter@,
                    p,
                    c,
                ) && spec_has_valid_parent(accounts, rm, p, c, true)),
            edges@.len() == ei,
            forall|k: int|
                0 <= k < ei ==> {
                    let e = #[trigger] edges@[k];
                    &&& e.parent == merged@[k].parent
                    &&& e.child == merged@[k].child
                    &&& spec_space_edge_exists(accounts, rm, filter@, e.parent, e.child)
                    &&& e.kind == spec_space_edge_kind(accounts, rm, e.parent, e.child)
                    &&& e.has_opposite == spec_space_edge_exists(
                        accounts,
                        rm,
                        filter@,
                        e.child,
                        e.parent,
                    )
                },
        decreases merged@.len() - ei,
    {
        let cand = merged[ei];
        let has_opposite = binary_search_edge_cand(&merged, cand.child, cand.parent).is_some();
        let kind = if cand.canonical {
            SpaceEdgeKind::Canonical
        } else {
            SpaceEdgeKind::Listed
        };
        proof {
            assert(spec_has_edge_cand(merged@, cand.parent, cand.child));
            assert(cand.canonical <==> spec_has_canon_edge_cand(merged@, cand.parent, cand.child))
                by {
                if spec_has_canon_edge_cand(merged@, cand.parent, cand.child) {
                    let k = choose|k: int|
                        0 <= k < merged@.len() && (#[trigger] merged@[k]).parent == cand.parent
                            && merged@[k].child == cand.child && merged@[k].canonical;
                    if k < ei as int {
                        assert(spec_edge_cand_lt(merged@[k], merged@[ei as int]));
                    } else if k > ei as int {
                        assert(spec_edge_cand_lt(merged@[ei as int], merged@[k]));
                    }
                    assert(k == ei as int);
                }
            }
        }
        edges.push(SpaceEdge { parent: cand.parent, child: cand.child, kind, has_opposite });
        ei += 1;
    }

    proof {
        assert forall|i: int, j: int|
            #![trigger edges@[i], edges@[j]]
            0 <= i < j < edges@.len() implies spec_space_edge_lt(edges@[i], edges@[j]) by {
            assert(spec_edge_cand_lt(merged@[i], merged@[j]));
        }
        assert forall|p: u64, c: u64|
            #![trigger spec_space_edge_exists(accounts, rm, filter@, p, c)]
            spec_space_edge_exists(accounts, rm, filter@, p, c) implies exists|i: int|
            0 <= i < edges@.len() && (#[trigger] edges@[i]).parent == p && edges@[i].child == c by {
            assert(spec_has_edge_cand(merged@, p, c));
            let k = choose|k: int|
                0 <= k < merged@.len() && (#[trigger] merged@[k]).parent == p && merged@[k].child
                    == c;
            assert(edges@[k].parent == p && edges@[k].child == c);
        }
    }
    edges
}

/// Checks whether `acct` passes `filter.account`.
fn filter_allows_account(filter: &Filter, acct: u64) -> (ok: bool)
    ensures
        ok == match filter.account {
            None => true,
            Some(a) => acct == a,
        },
{
    if let Some(a) = filter.account {
        acct == a
    } else {
        true
    }
}

/// Builds the sorted `Account -> Room` `MemberEdge` vector with own-account
/// message counts folded by maximum (`spec_account_room_msgs`).
pub(super) fn build_account_edges(
    Ghost(accounts): Ghost<Seq<AccountObs>>,
    Ghost(rm): Ghost<Seq<RoomObsModel>>,
    idx: &ActiveIndex,
    aggs: &[RoomAgg],
    people: &[PersonObs],
    filter: &Filter,
) -> (edges: Vec<MemberEdge>)
    requires
        spec_active_index_ok(accounts, filter@, *idx),
        spec_room_aggs_ok(accounts, rm, filter@, aggs@),
    ensures
        spec_member_edges_sorted(edges@),
        forall|i: int|
            0 <= i < edges@.len() ==> {
                let e = #[trigger] edges@[i];
                &&& e.member_kind == NodeKind::Account
                &&& spec_emitted_account_edge(accounts, rm, filter@, e.member, e.room)
                &&& e.msgs_in_window == spec_account_room_msgs(
                    accounts,
                    rm,
                    people@,
                    e.member,
                    e.room,
                )
            },
        forall|a: u64, r: u64|
            #![trigger spec_emitted_account_edge(accounts, rm, filter@, a, r)]
            spec_emitted_account_edge(accounts, rm, filter@, a, r) ==> exists|i: int|
                0 <= i < edges@.len() && (#[trigger] edges@[i]).member_kind == NodeKind::Account
                    && edges@[i].member == a && edges@[i].room == r,
{
    // Collect emitted (account, room) pairs.
    let mut raw_pairs: Vec<Pair> = Vec::new();
    let mut ai: usize = 0;
    while ai < aggs.len()
        invariant
            ai <= aggs@.len(),
            spec_room_aggs_ok(accounts, rm, filter@, aggs@),
            forall|pair: Pair|
                #![trigger raw_pairs@.contains(pair)]
                raw_pairs@.contains(pair) <==> (spec_emitted_account_edge(
                    accounts,
                    rm,
                    filter@,
                    pair.first,
                    pair.second,
                ) && exists|k: int| 0 <= k < ai && (#[trigger] aggs@[k]).room == pair.second),
        decreases aggs@.len() - ai,
    {
        if aggs[ai].emitted {
            let room = aggs[ai].room;
            let mut si: usize = 0;
            while si < aggs[ai].seen_by.len()
                invariant
                    ai < aggs@.len(),
                    si <= aggs@[ai as int].seen_by@.len(),
                    spec_room_aggs_ok(accounts, rm, filter@, aggs@),
                    room == aggs@[ai as int].room,
                    aggs@[ai as int].emitted,
                    forall|pair: Pair|
                        #![trigger raw_pairs@.contains(pair)]
                        raw_pairs@.contains(pair) <==> (spec_emitted_account_edge(
                            accounts,
                            rm,
                            filter@,
                            pair.first,
                            pair.second,
                        ) && ((exists|k: int|
                            0 <= k < ai && (#[trigger] aggs@[k]).room == pair.second) || (
                        pair.second == room && aggs@[ai as int].seen_by@.take(si as int).contains(
                            pair.first,
                        )))),
                decreases aggs@[ai as int].seen_by@.len() - si,
            {
                let acct = aggs[ai].seen_by[si];
                let ghost prev = raw_pairs@;
                if filter_allows_account(filter, acct) {
                    let pair = Pair { first: acct, second: room };
                    raw_pairs.push(pair);
                    proof {
                        assert(aggs@[ai as int].seen_by@.contains(acct));
                        assert(spec_account_observes_room(accounts, rm, acct, room));
                        assert(spec_emitted_account(accounts, filter@, acct));
                        assert(spec_emitted_account_edge(accounts, rm, filter@, acct, room));
                        lemma_push_contains(prev, pair);
                        lemma_push_contains(aggs@[ai as int].seen_by@.take(si as int), acct);
                        assert(aggs@[ai as int].seen_by@.take(si + 1)
                            =~= aggs@[ai as int].seen_by@.take(si as int).push(acct));
                    }
                } else {
                    proof {
                        lemma_push_contains(aggs@[ai as int].seen_by@.take(si as int), acct);
                        assert(aggs@[ai as int].seen_by@.take(si + 1)
                            =~= aggs@[ai as int].seen_by@.take(si as int).push(acct));
                    }
                }
                si += 1;
            }
            proof {
                assert(aggs@[ai as int].seen_by@.take(aggs@[ai as int].seen_by@.len() as int)
                    =~= aggs@[ai as int].seen_by@);
                assert forall|pair: Pair|
                    #![trigger raw_pairs@.contains(pair)]
                    raw_pairs@.contains(pair) <==> (spec_emitted_account_edge(
                        accounts,
                        rm,
                        filter@,
                        pair.first,
                        pair.second,
                    ) && exists|k: int|
                        0 <= k < ai + 1 && (#[trigger] aggs@[k]).room == pair.second) by {
                    if raw_pairs@.contains(pair) {
                        if exists|k: int| 0 <= k < ai && (#[trigger] aggs@[k]).room == pair.second {
                            let k = choose|k: int|
                                0 <= k < ai && (#[trigger] aggs@[k]).room == pair.second;
                            assert(0 <= k < ai + 1);
                        } else {
                            assert(aggs@[ai as int].room == pair.second);
                        }
                    }
                    if spec_emitted_account_edge(accounts, rm, filter@, pair.first, pair.second)
                        && exists|k: int|
                        0 <= k < ai + 1 && (#[trigger] aggs@[k]).room == pair.second {
                        let k = choose|k: int|
                            0 <= k < ai + 1 && (#[trigger] aggs@[k]).room == pair.second;
                        if k == ai as int {
                            assert(pair.second == room);
                            assert(aggs@[ai as int].seen_by@.contains(pair.first));
                        }
                    }
                }
            }
        } else {
            proof {
                assert forall|pair: Pair|
                    #![trigger raw_pairs@.contains(pair)]
                    raw_pairs@.contains(pair) <==> (spec_emitted_account_edge(
                        accounts,
                        rm,
                        filter@,
                        pair.first,
                        pair.second,
                    ) && exists|k: int|
                        0 <= k < ai + 1 && (#[trigger] aggs@[k]).room == pair.second) by {
                    if spec_emitted_account_edge(accounts, rm, filter@, pair.first, pair.second)
                        && exists|k: int|
                        0 <= k < ai + 1 && (#[trigger] aggs@[k]).room == pair.second {
                        let k = choose|k: int|
                            0 <= k < ai + 1 && (#[trigger] aggs@[k]).room == pair.second;
                        assert(k < ai as int);
                    }
                }
            }
        }
        ai += 1;
    }

    let acct_room_pairs = sort_dedup_pairs(&raw_pairs);
    proof {
        assert forall|a: u64, r: u64|
            #![trigger acct_room_pairs@.contains(Pair { first: a, second: r })]
            #![trigger spec_emitted_account_edge(accounts, rm, filter@, a, r)]
            acct_room_pairs@.contains(Pair { first: a, second: r }) <==> spec_emitted_account_edge(
                accounts,
                rm,
                filter@,
                a,
                r,
            ) by {
            if spec_emitted_account_edge(accounts, rm, filter@, a, r) {
                assert(spec_active_room(accounts, rm, r));
            }
        }
    }

    // Fold own-account message counts from `people` by max.
    let mut msgs: Vec<u64> = Vec::new();
    let mut mi: usize = 0;
    while mi < acct_room_pairs.len()
        invariant
            mi <= acct_room_pairs@.len(),
            msgs@.len() == mi,
            forall|k: int| 0 <= k < mi ==> msgs@[k] == 0,
        decreases acct_room_pairs@.len() - mi,
    {
        msgs.push(0);
        mi += 1;
    }

    let mut pi: usize = 0;
    while pi < people.len()
        invariant
            pi <= people@.len(),
            spec_active_index_ok(accounts, filter@, *idx),
            spec_room_aggs_ok(accounts, rm, filter@, aggs@),
            spec_pairs_sorted(acct_room_pairs@),
            msgs@.len() == acct_room_pairs@.len(),
            forall|e: int|
                #![trigger acct_room_pairs@[e]]
                0 <= e < acct_room_pairs@.len() ==> msgs@[e] == spec_account_room_msgs(
                    accounts,
                    rm,
                    people@.take(pi as int),
                    acct_room_pairs@[e].first,
                    acct_room_pairs@[e].second,
                ),
        decreases people@.len() - pi,
    {
        let ghost pref = people@.take(pi as int);
        let ghost next_pref = people@.take(pi + 1);
        let po = people[pi];
        if agg_account_observes_room(
            Ghost(accounts),
            Ghost(rm),
            Ghost(filter@),
            aggs,
            po.account,
            po.room,
        ) {
            let lo = lower_bound_pair_first(&idx.user_to_accts, po.person);
            let ghost base_msgs = msgs@;
            let mut j: usize = lo;
            while j < idx.user_to_accts.len() && idx.user_to_accts[j].first == po.person
                invariant
                    lo <= j <= idx.user_to_accts@.len(),
                    pi < people@.len(),
                    po == people@[pi as int],
                    pref == people@.take(pi as int),
                    next_pref == people@.take(pi + 1),
                    spec_active_index_ok(accounts, filter@, *idx),
                    spec_pairs_sorted(acct_room_pairs@),
                    spec_account_observes_room(accounts, rm, po.account, po.room),
                    forall|k: int|
                        0 <= k < lo ==> (#[trigger] idx.user_to_accts@[k]).first < po.person,
                    forall|k: int|
                        lo <= k < idx.user_to_accts@.len() ==> (
                        #[trigger] idx.user_to_accts@[k]).first >= po.person,
                    forall|k: int|
                        lo <= k < j ==> (#[trigger] idx.user_to_accts@[k]).first == po.person,
                    base_msgs.len() == acct_room_pairs@.len(),
                    msgs@.len() == acct_room_pairs@.len(),
                    forall|e: int|
                        #![trigger acct_room_pairs@[e]]
                        0 <= e < acct_room_pairs@.len() ==> base_msgs[e] == spec_account_room_msgs(
                            accounts,
                            rm,
                            pref,
                            acct_room_pairs@[e].first,
                            acct_room_pairs@[e].second,
                        ),
                    forall|e: int|
                        #![trigger acct_room_pairs@[e]]
                        0 <= e < acct_room_pairs@.len() ==> {
                            let acct = acct_room_pairs@[e].first;
                            let room = acct_room_pairs@[e].second;
                            let seen_acct = exists|t: int|
                                lo <= t < j && (#[trigger] idx.user_to_accts@[t]).second == acct;
                            msgs@[e] == if room == po.room && seen_acct && po.msgs_in_window
                                > base_msgs[e] {
                                po.msgs_in_window
                            } else {
                                base_msgs[e]
                            }
                        },
                decreases idx.user_to_accts@.len() - j,
            {
                let acct = idx.user_to_accts[j].second;
                let ghost prev_msgs = msgs@;
                if let Some(e_idx) = binary_search_pair(&acct_room_pairs, acct, po.room) {
                    if po.msgs_in_window > msgs[e_idx] {
                        msgs.set(e_idx, po.msgs_in_window);
                    }
                    proof {
                        assert forall|e: int|
                            #![trigger acct_room_pairs@[e]]
                            0 <= e < acct_room_pairs@.len() implies {
                            let a = acct_room_pairs@[e].first;
                            let r = acct_room_pairs@[e].second;
                            let seen_acct = exists|t: int|
                                lo <= t < j + 1 && (#[trigger] idx.user_to_accts@[t]).second == a;
                            msgs@[e] == if r == po.room && seen_acct && po.msgs_in_window
                                > base_msgs[e] {
                                po.msgs_in_window
                            } else {
                                base_msgs[e]
                            }
                        } by {
                            let a = acct_room_pairs@[e].first;
                            let r = acct_room_pairs@[e].second;
                            if e == e_idx as int {
                                assert(a == acct && r == po.room);
                                assert(idx.user_to_accts@[j as int].second == acct);
                            } else {
                                assert(msgs@[e] == prev_msgs[e]);
                                if r == po.room && a == acct {
                                    assert(acct_room_pairs@[e] == acct_room_pairs@[e_idx as int]);
                                    if e < e_idx as int {
                                        assert(spec_pair_lt(
                                            acct_room_pairs@[e],
                                            acct_room_pairs@[e_idx as int],
                                        ));
                                    } else {
                                        assert(spec_pair_lt(
                                            acct_room_pairs@[e_idx as int],
                                            acct_room_pairs@[e],
                                        ));
                                    }
                                    assert(false);
                                }
                                if exists|t: int|
                                    lo <= t < j && (#[trigger] idx.user_to_accts@[t]).second == a {
                                    let t = choose|t: int|
                                        lo <= t < j && (#[trigger] idx.user_to_accts@[t]).second
                                            == a;
                                    assert(lo <= t < j + 1);
                                }
                            }
                        }
                    }
                } else {
                    proof {
                        assert forall|e: int|
                            #![trigger acct_room_pairs@[e]]
                            0 <= e < acct_room_pairs@.len() implies {
                            let a = acct_room_pairs@[e].first;
                            let r = acct_room_pairs@[e].second;
                            let seen_acct = exists|t: int|
                                lo <= t < j + 1 && (#[trigger] idx.user_to_accts@[t]).second == a;
                            msgs@[e] == if r == po.room && seen_acct && po.msgs_in_window
                                > base_msgs[e] {
                                po.msgs_in_window
                            } else {
                                base_msgs[e]
                            }
                        } by {
                            let a = acct_room_pairs@[e].first;
                            let r = acct_room_pairs@[e].second;
                            if r == po.room && a == acct {
                                assert(acct_room_pairs@[e] == (Pair {
                                    first: acct,
                                    second: po.room,
                                }));
                                assert(acct_room_pairs@.contains(
                                    Pair { first: acct, second: po.room },
                                ));
                                assert(false);
                            }
                            if exists|t: int|
                                lo <= t < j && (#[trigger] idx.user_to_accts@[t]).second == a {
                                let t = choose|t: int|
                                    lo <= t < j && (#[trigger] idx.user_to_accts@[t]).second == a;
                                assert(lo <= t < j + 1);
                            }
                        }
                    }
                }
                j += 1;
            }
            proof {
                assert(next_pref.drop_last() =~= pref);
                assert(next_pref.last() == po);
                assert forall|e: int|
                    #![trigger acct_room_pairs@[e]]
                    0 <= e < acct_room_pairs@.len() implies msgs@[e] == spec_account_room_msgs(
                    accounts,
                    rm,
                    next_pref,
                    acct_room_pairs@[e].first,
                    acct_room_pairs@[e].second,
                ) by {
                    let a = acct_room_pairs@[e].first;
                    let r = acct_room_pairs@[e].second;
                    let seen_acct = exists|t: int|
                        lo <= t < j && (#[trigger] idx.user_to_accts@[t]).second == a;
                    assert(seen_acct <==> spec_account_has_user(accounts, a, po.person)) by {
                        if seen_acct {
                            let t = choose|t: int|
                                lo <= t < j && (#[trigger] idx.user_to_accts@[t]).second == a;
                            assert(idx.user_to_accts@[t] == (Pair { first: po.person, second: a }));
                            assert(idx.user_to_accts@.contains(
                                Pair { first: po.person, second: a },
                            ));
                        }
                        if spec_account_has_user(accounts, a, po.person) {
                            assert(idx.user_to_accts@.contains(
                                Pair { first: po.person, second: a },
                            ));
                            let t = choose|t: int|
                                0 <= t < idx.user_to_accts@.len() && idx.user_to_accts@[t] == (
                                Pair { first: po.person, second: a });
                            assert(lo <= t);
                            if t >= j as int {
                                assert(j < idx.user_to_accts@.len());
                                assert(idx.user_to_accts@[j as int].first > po.person);
                                if t > j as int {
                                    assert(spec_pair_lt(
                                        idx.user_to_accts@[j as int],
                                        idx.user_to_accts@[t],
                                    ));
                                }
                                assert(false);
                            }
                            assert(idx.user_to_accts@[t].second == a);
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

    let mut edges: Vec<MemberEdge> = Vec::new();
    let mut ei: usize = 0;
    while ei < acct_room_pairs.len()
        invariant
            ei <= acct_room_pairs@.len(),
            spec_pairs_sorted(acct_room_pairs@),
            msgs@.len() == acct_room_pairs@.len(),
            forall|a: u64, r: u64|
                #![trigger acct_room_pairs@.contains(Pair { first: a, second: r })]
                #![trigger spec_emitted_account_edge(accounts, rm, filter@, a, r)]
                acct_room_pairs@.contains(Pair { first: a, second: r })
                    <==> spec_emitted_account_edge(accounts, rm, filter@, a, r),
            forall|e: int|
                0 <= e < acct_room_pairs@.len() ==> (#[trigger] msgs@[e]) == spec_account_room_msgs(
                    accounts,
                    rm,
                    people@,
                    acct_room_pairs@[e].first,
                    acct_room_pairs@[e].second,
                ),
            edges@.len() == ei,
            forall|k: int|
                0 <= k < ei ==> {
                    let e = #[trigger] edges@[k];
                    &&& e.member_kind == NodeKind::Account
                    &&& e.member == acct_room_pairs@[k].first
                    &&& e.room == acct_room_pairs@[k].second
                    &&& spec_emitted_account_edge(accounts, rm, filter@, e.member, e.room)
                    &&& e.msgs_in_window == spec_account_room_msgs(
                        accounts,
                        rm,
                        people@,
                        e.member,
                        e.room,
                    )
                },
        decreases acct_room_pairs@.len() - ei,
    {
        let pair = acct_room_pairs[ei];
        let count = msgs[ei];
        proof {
            assert(acct_room_pairs@.contains(pair));
        }
        edges.push(
            MemberEdge {
                member: pair.first,
                member_kind: NodeKind::Account,
                room: pair.second,
                msgs_in_window: count,
            },
        );
        ei += 1;
    }

    proof {
        assert forall|i: int, j: int|
            #![trigger edges@[i], edges@[j]]
            0 <= i < j < edges@.len() implies spec_member_edge_lt(edges@[i], edges@[j]) by {
            assert(spec_pair_lt(acct_room_pairs@[i], acct_room_pairs@[j]));
        }
        assert forall|a: u64, r: u64|
            #![trigger spec_emitted_account_edge(accounts, rm, filter@, a, r)]
            spec_emitted_account_edge(accounts, rm, filter@, a, r) implies exists|i: int|
            0 <= i < edges@.len() && (#[trigger] edges@[i]).member_kind == NodeKind::Account
                && edges@[i].member == a && edges@[i].room == r by {
            assert(acct_room_pairs@.contains(Pair { first: a, second: r }));
            let k = choose|k: int|
                0 <= k < acct_room_pairs@.len() && acct_room_pairs@[k] == (Pair {
                    first: a,
                    second: r,
                });
            assert(edges@[k].member_kind == NodeKind::Account && edges@[k].member == a
                && edges@[k].room == r);
        }
    }
    edges
}

} // verus!
