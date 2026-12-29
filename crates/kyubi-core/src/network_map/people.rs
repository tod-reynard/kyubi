// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Frozen spec stub for `people` pending D1071 proof (component 183, NM-8).
use super::rooms::{ActiveIndex, RoomAgg};
#[cfg(verus_only)]
use super::rooms::{spec_active_index_ok, spec_room_aggs_ok};
use super::{AccountObs, Filter, GraphNode, MemberEdge, NodeKind, PersonObs, RoomObsModel};
#[cfg(verus_only)]
use super::{
    spec_emitted_person, spec_emitted_person_edge, spec_member_edges_sorted, spec_node_matches,
    spec_nodes_model, spec_nodes_sorted, spec_person_room_msgs,
};
use vstd::prelude::*;

verus! {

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
    let _ = (idx, aggs, people, filter);
    (Vec::new(), Vec::new())
}

} // verus!
