// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The profile network map (D1070): profile-isolated graph unification,
//! canonical vs. listed space-edge classification (matching
//! `settings::chain` SR-6), opposing-arc detection, deduplication and
//! deterministic ordering, shared-room max merging without double-counting,
//! single-account filtering, endpoint integrity, two-stage people capping,
//! monotone integer log scores, safe multi-account room opening, canonical
//! space hulls, keyboard selection stepping, and toolbar mode helpers.
//!
//! Component 183 of [verification.md](../../../docs/verification.md),
//! properties NM-1 to NM-13. All inputs and outputs are plain integers, enums
//! and vectors; no raw Matrix identifier enters or leaves this module.
#[cfg(verus_only)]
use vstd::arithmetic::div_mod::{lemma_div_is_ordered, lemma_div_is_ordered_by_denominator};
use vstd::prelude::*;
#[cfg(verus_only)]
use vstd::set_lib::lemma_len_subset;

mod assemble;
mod edges;
mod people;
mod people_sort;
mod rooms;
mod small;
mod sort;

verus! {

/// Default membership-count ceiling for `score_log` (NM-9).
pub const MEMBER_SCORE_CEILING: u64 = 500;

/// Default activity-rate ceiling for `score_log` in tenths of messages per day
/// (`1200` = `120.0 msgs/day`, NM-9).
pub const ACTIVITY_SCORE_CEILING: u64 = 1200;

// ---------------------------------------------------------------------------
// Ghost models and specification functions
// ---------------------------------------------------------------------------
/// Ghost model of [`RoomObs`].
pub ghost struct RoomObsModel {
    /// Interned key of the observing account.
    pub account: u64,
    /// Interned key of the room or space.
    pub room: u64,
    /// Whether the observer sees this room as a joined space.
    pub is_space: bool,
    /// Joined member count from the room summary.
    pub members: u64,
    /// Messages observed in the active time window.
    pub msgs_in_window: u64,
    /// Local observed history span in days (`0` treated as `1` in rate calculation).
    pub observed_span_days: u64,
    /// Power level required to send `m.space.child` in this space.
    pub child_level: i64,
    /// Child room or space keys listed in valid `m.space.child` events.
    pub children: Seq<u64>,
    /// Valid `m.space.parent` claims observed in this room.
    pub parents: Seq<ParentClaim>,
}

/// Ghost model of [`GraphNode`].
pub ghost struct GraphNodeModel {
    /// Opaque node ID within its kind.
    pub id: u64,
    /// Entity kind.
    pub kind: NodeKind,
    /// Sorted deduplicated active accounts observing this node.
    pub seen_by: Seq<u64>,
    /// Merged maximum member count (rooms and spaces; `0` otherwise).
    pub members: u64,
    /// Merged maximum message count in the active window (`0` for accounts).
    pub msgs_in_window: u64,
    /// Normalized activity rate in tenths of messages per day (`Room` only; `0` otherwise).
    pub msgs_per_day_tenths: u64,
    /// Log-bucketed membership score in `0..=1000` (rooms only; `0` otherwise).
    pub member_score: u16,
    /// Log-bucketed activity score in `0..=1000` (rooms only; `0` otherwise).
    pub activity_score: u16,
}

/// Ghost model of [`NetworkGraph`].
pub ghost struct NetworkGraphModel {
    /// Deterministically sorted, deduplicated nodes.
    pub nodes: Seq<GraphNodeModel>,
    /// Deterministically sorted, deduplicated directed space edges.
    pub space_edges: Seq<SpaceEdge>,
    /// Deterministically sorted, deduplicated membership edges.
    pub member_edges: Seq<MemberEdge>,
}

/// Ghost model of [`OpenDecision`].
pub ghost enum OpenDecisionModel {
    /// Open directly as this active account.
    OpenAs(u64),
    /// Prompt the user to choose among these sorted deduplicated active accounts.
    ChooseAccount(Seq<u64>),
    /// Room cannot be opened under the active accounts and filter.
    Unavailable,
}

/// Lift a sequence of [`RoomObs`] to their ghost models.
pub closed spec fn spec_rooms_model(rooms: Seq<RoomObs>) -> Seq<RoomObsModel> {
    Seq::new(rooms.len(), |i: int| rooms[i]@)
}

/// Lift a sequence of [`GraphNode`] to their ghost models.
pub closed spec fn spec_nodes_model(nodes: Seq<GraphNode>) -> Seq<GraphNodeModel> {
    Seq::new(nodes.len(), |i: int| nodes[i]@)
}

/// Rank of a [`NodeKind`] in deterministic output order
/// (`Account < Space < Room < Person`, NM-4).
pub closed spec fn spec_kind_rank(kind: NodeKind) -> int {
    match kind {
        NodeKind::Account => 0,
        NodeKind::Space => 1,
        NodeKind::Room => 2,
        NodeKind::Person => 3,
    }
}

/// Strict total order on [`NodeRef`]: kind rank first, then ascending `id` (NM-4).
pub closed spec fn spec_node_ref_lt(a: NodeRef, b: NodeRef) -> bool {
    spec_kind_rank(a.kind) < spec_kind_rank(b.kind) || (a.kind == b.kind && a.id < b.id)
}

/// Strict total order on [`SpaceEdge`] keys: ascending `(parent, child)` (NM-4).
pub closed spec fn spec_space_edge_lt(a: SpaceEdge, b: SpaceEdge) -> bool {
    a.parent < b.parent || (a.parent == b.parent && a.child < b.child)
}

/// Strict total order on [`MemberEdge`] keys: ascending
/// `(member_kind, member, room)` (NM-4).
pub closed spec fn spec_member_edge_lt(a: MemberEdge, b: MemberEdge) -> bool {
    spec_kind_rank(a.member_kind) < spec_kind_rank(b.member_kind) || (a.member_kind == b.member_kind
        && (a.member < b.member || (a.member == b.member && a.room < b.room)))
}

/// Whether a sequence of `u64` values is strictly ascending, implying no
/// duplicates (NM-4, NM-10).
pub closed spec fn spec_strictly_ascending_u64(s: Seq<u64>) -> bool {
    forall|i: int, j: int| #![trigger s[i], s[j]] 0 <= i < j < s.len() ==> s[i] < s[j]
}

/// Whether a sequence of [`NodeRef`] values is strictly ascending under
/// `spec_node_ref_lt` (NM-4, NM-11).
pub closed spec fn spec_strictly_ascending_node_refs(s: Seq<NodeRef>) -> bool {
    forall|i: int, j: int|
        #![trigger s[i], s[j]]
        0 <= i < j < s.len() ==> spec_node_ref_lt(s[i], s[j])
}

/// Whether `nodes` is strictly ascending by `(kind, id)` (NM-4).
pub closed spec fn spec_nodes_sorted(nodes: Seq<GraphNodeModel>) -> bool {
    forall|i: int, j: int|
        #![trigger nodes[i], nodes[j]]
        0 <= i < j < nodes.len() ==> spec_node_ref_lt(
            NodeRef { kind: nodes[i].kind, id: nodes[i].id },
            NodeRef { kind: nodes[j].kind, id: nodes[j].id },
        )
}

/// Whether `edges` is strictly ascending by `(parent, child)` (NM-4).
pub closed spec fn spec_space_edges_sorted(edges: Seq<SpaceEdge>) -> bool {
    forall|i: int, j: int|
        #![trigger edges[i], edges[j]]
        0 <= i < j < edges.len() ==> spec_space_edge_lt(edges[i], edges[j])
}

/// Whether `edges` is strictly ascending by `(member_kind, member, room)` (NM-4).
pub closed spec fn spec_member_edges_sorted(edges: Seq<MemberEdge>) -> bool {
    forall|i: int, j: int|
        #![trigger edges[i], edges[j]]
        0 <= i < j < edges.len() ==> spec_member_edge_lt(edges[i], edges[j])
}

/// Insert `x` into a strictly ascending `u64` sequence, dropping duplicates.
pub closed spec fn spec_insert_sorted_u64(s: Seq<u64>, x: u64) -> Seq<u64>
    decreases s.len(),
{
    if s.len() == 0 {
        seq![x]
    } else if x < s[0] {
        seq![x] + s
    } else if x == s[0] {
        s
    } else {
        seq![s[0]] + spec_insert_sorted_u64(s.skip(1), x)
    }
}

/// Insert `x` into a strictly ascending [`NodeRef`] sequence, dropping duplicates.
pub closed spec fn spec_insert_sorted_node_ref(s: Seq<NodeRef>, x: NodeRef) -> Seq<NodeRef>
    decreases s.len(),
{
    if s.len() == 0 {
        seq![x]
    } else if spec_node_ref_lt(x, s[0]) {
        seq![x] + s
    } else if x == s[0] {
        s
    } else {
        seq![s[0]] + spec_insert_sorted_node_ref(s.skip(1), x)
    }
}

/// NM-9. Power of two (`2^k`) on natural numbers.
pub closed spec fn spec_pow2(k: nat) -> nat
    decreases k,
{
    if k == 0 {
        1
    } else {
        2 * spec_pow2((k - 1) as nat)
    }
}

/// NM-9. Binary bit length of `x`: `0` for `0`, otherwise `floor(log2(x)) + 1`.
pub closed spec fn spec_bit_len(x: nat) -> nat
    decreases x,
{
    if x == 0 {
        0
    } else {
        1 + spec_bit_len(x / 2)
    }
}

/// NM-9. Piecewise-linear Q4 binary-log units: `0` for `0`; for `x >= 1`,
/// `16 * bit_len(x) + floor(16 * (x - 2^(bit_len(x) - 1)) / 2^(bit_len(x) - 1))`,
/// spanning `16..=1039` across `1..=u64::MAX`.
pub closed spec fn spec_log_units(x: nat) -> nat {
    if x == 0 {
        0
    } else {
        let bl = spec_bit_len(x);
        let p = spec_pow2((bl - 1) as nat);
        16 * bl + (((x - p) as nat) * 16) / p
    }
}

/// NM-9. Monotone integer log-bucketed score in `0..=1000`.
pub closed spec fn spec_score_log(value: u64, ceiling: u64) -> u16 {
    if value == 0 {
        0u16
    } else if ceiling == 0 || value >= ceiling {
        1000u16
    } else {
        let num = spec_log_units(value as nat);
        let den = spec_log_units(ceiling as nat);
        ((num * 1000) / den) as u16
    }
}

/// NM-1. Whether `acct` appears in `active_accounts`.
pub closed spec fn spec_is_active_account(accounts: Seq<AccountObs>, acct: u64) -> bool {
    exists|i: int| 0 <= i < accounts.len() && (#[trigger] accounts[i]).account == acct
}

/// NM-1. Whether `active_accounts` binds `acct` to `uid`.
pub closed spec fn spec_account_has_user(accounts: Seq<AccountObs>, acct: u64, uid: u64) -> bool {
    exists|i: int|
        0 <= i < accounts.len() && (#[trigger] accounts[i]).account == acct && accounts[i].user_id
            == uid
}

/// NM-1. Whether `uid` is the user ID of some active account (own-account
/// folding: never creates a `Person` node).
pub closed spec fn spec_is_own_user(accounts: Seq<AccountObs>, uid: u64) -> bool {
    exists|i: int| 0 <= i < accounts.len() && (#[trigger] accounts[i]).user_id == uid
}

/// NM-1, NM-6. Whether an `Account` node `acct` is emitted under `filter`.
pub closed spec fn spec_emitted_account(
    accounts: Seq<AccountObs>,
    filter: FilterModel,
    acct: u64,
) -> bool {
    spec_is_active_account(accounts, acct) && match filter.account {
        None => true,
        Some(a) => acct == a,
    }
}

/// NM-1. Whether active account `acct` has a `RoomObs` for `room`.
pub closed spec fn spec_account_observes_room(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    acct: u64,
    room: u64,
) -> bool {
    spec_is_active_account(accounts, acct) && exists|i: int|
        0 <= i < rooms.len() && (#[trigger] rooms[i]).account == acct && rooms[i].room == room
}

/// NM-1. Whether at least one active account observes `room`.
pub closed spec fn spec_active_room(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    room: u64,
) -> bool {
    exists|i: int|
        0 <= i < rooms.len() && spec_is_active_account(accounts, (#[trigger] rooms[i]).account)
            && rooms[i].room == room
}

/// NM-5. Whether any active observation marks `room` as a space.
pub closed spec fn spec_is_merged_space(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    room: u64,
) -> bool {
    exists|i: int|
        0 <= i < rooms.len() && spec_is_active_account(accounts, (#[trigger] rooms[i]).account)
            && rooms[i].room == room && rooms[i].is_space
}

/// NM-1, NM-6. Whether `room` (as a `Space` or `Room`) passes the account filter.
pub closed spec fn spec_emitted_room_or_space(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    filter: FilterModel,
    room: u64,
) -> bool {
    spec_active_room(accounts, rooms, room) && match filter.account {
        None => true,
        Some(a) => spec_account_observes_room(accounts, rooms, a, room),
    }
}

/// NM-1, NM-5, NM-6. Whether `room` is emitted as a `Space` node.
pub closed spec fn spec_emitted_space(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    filter: FilterModel,
    room: u64,
) -> bool {
    spec_emitted_room_or_space(accounts, rooms, filter, room) && spec_is_merged_space(
        accounts,
        rooms,
        room,
    )
}

/// NM-1, NM-5, NM-6. Whether `room` is emitted as a `Room` (non-space) node.
pub closed spec fn spec_emitted_room(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    filter: FilterModel,
    room: u64,
) -> bool {
    spec_emitted_room_or_space(accounts, rooms, filter, room) && !spec_is_merged_space(
        accounts,
        rooms,
        room,
    )
}

/// NM-5. Maximum `members` across active observations of `room` (`0` if none).
pub closed spec fn spec_room_max_members(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    room: u64,
) -> u64
    decreases rooms.len(),
{
    if rooms.len() == 0 {
        0
    } else {
        let prev = spec_room_max_members(accounts, rooms.drop_last(), room);
        let last = rooms.last();
        if spec_is_active_account(accounts, last.account) && last.room == room && last.members
            > prev {
            last.members
        } else {
            prev
        }
    }
}

/// NM-9. Effective normalization span in days:
/// `max(1, min(spec_window_days(window), max(1, observed_span_days)))`,
/// always in `1..=365`.
pub closed spec fn spec_effective_span_days(
    window: ActivityWindow,
    observed_span_days: u64,
) -> u64 {
    let w = spec_window_days(window);
    if observed_span_days == 0 {
        1u64
    } else if observed_span_days < w {
        observed_span_days
    } else {
        w
    }
}

/// NM-9. Normalized message rate in tenths of messages per day:
/// `floor(msgs * 10 / spec_effective_span_days(window, observed_span_days))`,
/// saturated at `u64::MAX`.
pub closed spec fn spec_rate_tenths_per_day(
    msgs: u64,
    window: ActivityWindow,
    observed_span_days: u64,
) -> u64 {
    let span = spec_effective_span_days(window, observed_span_days) as nat;
    let raw = ((msgs as nat) * 10nat) / span;
    if raw > u64::MAX as nat {
        u64::MAX
    } else {
        raw as u64
    }
}

/// NM-5, NM-9. Maximum `observed_span_days` across active observations of `room` (`0` if none).
pub closed spec fn spec_room_max_span_days(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    room: u64,
) -> u64
    decreases rooms.len(),
{
    if rooms.len() == 0 {
        0
    } else {
        let prev = spec_room_max_span_days(accounts, rooms.drop_last(), room);
        let last = rooms.last();
        if spec_is_active_account(accounts, last.account) && last.room == room
            && last.observed_span_days > prev {
            last.observed_span_days
        } else {
            prev
        }
    }
}

/// NM-5. Maximum `msgs_in_window` across active observations of `room` (`0` if none).
pub closed spec fn spec_room_max_msgs(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    room: u64,
) -> u64
    decreases rooms.len(),
{
    if rooms.len() == 0 {
        0
    } else {
        let prev = spec_room_max_msgs(accounts, rooms.drop_last(), room);
        let last = rooms.last();
        if spec_is_active_account(accounts, last.account) && last.room == room
            && last.msgs_in_window > prev {
            last.msgs_in_window
        } else {
            prev
        }
    }
}

/// NM-2. Whether an active space observation of `parent` lists `child` in `children`.
pub closed spec fn spec_space_lists_child(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    parent: u64,
    child: u64,
) -> bool {
    exists|i: int|
        0 <= i < rooms.len() && spec_is_active_account(accounts, (#[trigger] rooms[i]).account)
            && rooms[i].room == parent && rooms[i].is_space && rooms[i].children.contains(child)
}

/// NM-2, NM-5. Whether `sender_level` meets the minimum `child_level` across
/// active space observations of `parent` (matching `settings::chain` SR-6).
pub closed spec fn spec_space_allows_sender(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    parent: u64,
    sender_level: i64,
) -> bool {
    exists|i: int|
        0 <= i < rooms.len() && spec_is_active_account(accounts, (#[trigger] rooms[i]).account)
            && rooms[i].room == parent && rooms[i].is_space && sender_level >= rooms[i].child_level
}

/// NM-2. Whether one room observation holds a valid `m.space.parent` claim
/// naming `parent` (and requiring `canonical == true` when `canonical_only` is set).
pub closed spec fn spec_obs_valid_parent(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    obs: RoomObsModel,
    parent: u64,
    canonical_only: bool,
) -> bool {
    exists|j: int|
        0 <= j < obs.parents.len() && (#[trigger] obs.parents[j]).space == parent && (canonical_only
            ==> obs.parents[j].canonical) && (spec_space_lists_child(
            accounts,
            rooms,
            parent,
            obs.room,
        ) || spec_space_allows_sender(accounts, rooms, parent, obs.parents[j].sender_level))
}

/// NM-2. Whether `child` has a valid active `m.space.parent` claim naming
/// `parent` (matching `settings::chain` SR-6).
pub closed spec fn spec_has_valid_parent(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    parent: u64,
    child: u64,
    canonical_only: bool,
) -> bool {
    exists|i: int|
        0 <= i < rooms.len() && spec_is_active_account(accounts, (#[trigger] rooms[i]).account)
            && rooms[i].room == child && spec_obs_valid_parent(
            accounts,
            rooms,
            rooms[i],
            parent,
            canonical_only,
        )
}

/// NM-2, NM-4, NM-7. Whether a directed `SpaceEdge` `(parent -> child)` is emitted.
pub closed spec fn spec_space_edge_exists(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    filter: FilterModel,
    parent: u64,
    child: u64,
) -> bool {
    &&& filter.show_hierarchy
    &&& parent != child
    &&& spec_emitted_space(accounts, rooms, filter, parent)
    &&& spec_emitted_room_or_space(accounts, rooms, filter, child)
    &&& (spec_space_lists_child(accounts, rooms, parent, child) || spec_has_valid_parent(
        accounts,
        rooms,
        parent,
        child,
        false,
    ))
}

/// NM-2. The kind (`Canonical` vs. `Listed`) of a space edge `(parent -> child)`.
pub closed spec fn spec_space_edge_kind(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    parent: u64,
    child: u64,
) -> SpaceEdgeKind {
    if spec_has_valid_parent(accounts, rooms, parent, child, true) {
        SpaceEdgeKind::Canonical
    } else {
        SpaceEdgeKind::Listed
    }
}

/// NM-1, NM-6, NM-7. Whether an `Account -> Room` `MemberEdge` `(acct -> room)` is emitted.
pub closed spec fn spec_emitted_account_edge(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    filter: FilterModel,
    acct: u64,
    room: u64,
) -> bool {
    &&& spec_emitted_account(accounts, filter, acct)
    &&& spec_emitted_room_or_space(accounts, rooms, filter, room)
    &&& spec_account_observes_room(accounts, rooms, acct, room)
}

/// NM-1, NM-5. Folded maximum `msgs_in_window` for active account `acct` in `room`,
/// across all active `PersonObs` whose `account` observes `room` and whose `person`
/// matches `acct`'s `user_id` (`0` if none).
pub closed spec fn spec_account_room_msgs(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    acct: u64,
    room: u64,
) -> u64
    decreases people.len(),
{
    if people.len() == 0 {
        0
    } else {
        let prev = spec_account_room_msgs(accounts, rooms, people.drop_last(), acct, room);
        let last = people.last();
        if spec_account_observes_room(accounts, rooms, last.account, room) && last.room == room
            && spec_account_has_user(accounts, acct, last.person) && last.msgs_in_window > prev {
            last.msgs_in_window
        } else {
            prev
        }
    }
}

/// NM-1, NM-6. Whether active account `acct` observes non-own `person` in some room
/// that `acct` itself actively observes.
pub closed spec fn spec_account_observes_person(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    acct: u64,
    person: u64,
) -> bool {
    spec_is_active_account(accounts, acct) && !spec_is_own_user(accounts, person) && exists|k: int|
        0 <= k < people.len() && (#[trigger] people[k]).account == acct && people[k].person
            == person && spec_account_observes_room(accounts, rooms, acct, people[k].room)
}

/// NM-6. Whether `person` passes `filter.account`.
pub closed spec fn spec_person_passes_filter(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    person: u64,
) -> bool {
    match filter.account {
        None => true,
        Some(a) => spec_account_observes_person(accounts, rooms, people, a, person),
    }
}

/// NM-5. Merged maximum `msgs_in_window` for `person` in `room` across active
/// observations whose observing account itself observes `room`.
pub closed spec fn spec_person_room_msgs(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    person: u64,
    room: u64,
) -> u64
    decreases people.len(),
{
    if people.len() == 0 {
        0
    } else {
        let prev = spec_person_room_msgs(accounts, rooms, people.drop_last(), person, room);
        let last = people.last();
        if spec_account_observes_room(accounts, rooms, last.account, room) && last.person == person
            && last.room == room && last.msgs_in_window > prev {
            last.msgs_in_window
        } else {
            prev
        }
    }
}

/// NM-8 (D1071, D1273, D1298). Deterministic preference order for people
/// capping: the people who are kept first, then higher `msgs_in_window`, then more shared
/// candidate rooms, then lower `id`.
pub closed spec fn spec_better_person(
    kept: Seq<u64>,
    m1: u64,
    rooms1: nat,
    id1: u64,
    m2: u64,
    rooms2: nat,
    id2: u64,
) -> bool {
    if id1 == id2 {
        false
    } else if kept.contains(id1) != kept.contains(id2) {
        kept.contains(id1)
    } else {
        m1 > m2 || (m1 == m2 && rooms1 > rooms2) || (m1 == m2 && rooms1 == rooms2 && id1 < id2)
    }
}

/// NM-1, NM-6, NM-7, NM-8. Whether `(person, room)` is a pre-cap candidate `Person` edge.
pub closed spec fn spec_cand_person_edge(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    person: u64,
    room: u64,
) -> bool {
    &&& filter.show_people
    &&& !spec_is_own_user(accounts, person)
    &&& spec_emitted_room_or_space(accounts, rooms, filter, room)
    &&& spec_person_passes_filter(accounts, rooms, people, filter, person)
    &&& exists|k: int|
        0 <= k < people.len() && spec_account_observes_room(
            accounts,
            rooms,
            (#[trigger] people[k]).account,
            room,
        ) && people[k].person == person && people[k].room == room
}

/// Set of all person IDs appearing in `people` (finite).
pub closed spec fn spec_people_ids_set(people: Seq<PersonObs>) -> Set<u64> {
    Seq::new(people.len(), |k: int| people[k].person).to_set()
}

/// Set of all room/space IDs appearing in `rooms` (finite).
pub closed spec fn spec_room_ids_set(rooms: Seq<RoomObsModel>) -> Set<u64> {
    Seq::new(rooms.len(), |k: int| rooms[k].room).to_set()
}

/// NM-8 (D1071). Set of emitted rooms/spaces in which `person` is a candidate member.
pub closed spec fn spec_person_cand_rooms(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    person: u64,
) -> Set<u64> {
    spec_room_ids_set(rooms).filter(
        |r: u64| spec_cand_person_edge(accounts, rooms, people, filter, person, r),
    )
}

/// NM-8 (D1071). Number of distinct emitted rooms/spaces in which `person` is
/// a candidate member (used to rank multi-room bridges ahead of single-room
/// lurkers when message activity is tied).
pub closed spec fn spec_person_cand_room_count(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    person: u64,
) -> nat {
    spec_person_cand_rooms(accounts, rooms, people, filter, person).len()
}

/// NM-8. The set of candidate persons strictly outranking `person` in `room`.
pub closed spec fn spec_room_outranking_set(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    room: u64,
    person: u64,
) -> Set<u64> {
    spec_people_ids_set(people).filter(
        |q: u64|
            spec_cand_person_edge(accounts, rooms, people, filter, q, room) && spec_better_person(
                filter.kept,
                spec_person_room_msgs(accounts, rooms, people, q, room),
                spec_person_cand_room_count(accounts, rooms, people, filter, q),
                q,
                spec_person_room_msgs(accounts, rooms, people, person, room),
                spec_person_cand_room_count(accounts, rooms, people, filter, person),
                person,
            ),
    )
}

/// NM-8. Stage 1 (per-room candidate seeding cap): `(person, room)` survives
/// `max_people_per_room`.
pub closed spec fn spec_stage1_edge(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    person: u64,
    room: u64,
) -> bool {
    &&& spec_cand_person_edge(accounts, rooms, people, filter, person, room)
    &&& spec_room_outranking_set(accounts, rooms, people, filter, room, person).len()
        < filter.max_people_per_room
}

/// NM-8. Whether `person` survives Stage 1 in at least one emitted room.
pub closed spec fn spec_stage1_person(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    person: u64,
) -> bool {
    exists|k: int|
        0 <= k < people.len() && spec_stage1_edge(
            accounts,
            rooms,
            people,
            filter,
            person,
            (#[trigger] people[k]).room,
        )
}

/// NM-8 (D1273). Whether entry `n` of `people` is the first that names its room.
pub closed spec fn spec_first_of_room(people: Seq<PersonObs>, n: int) -> bool {
    forall|k: int| 0 <= k < n ==> (#[trigger] people[k]).room != people[n].room
}

/// Prefix helper for `spec_cand_person_total`: the sum over the rooms that
/// the first `n` entries name, each room once.
pub closed spec fn spec_cand_person_total_prefix(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    person: u64,
    n: int,
) -> nat
    decreases n,
{
    if n <= 0 || n > people.len() {
        0
    } else {
        let prev = spec_cand_person_total_prefix(accounts, rooms, people, filter, person, n - 1);
        let room = people[n - 1].room;
        if spec_first_of_room(people, n - 1) && spec_cand_person_edge(
            accounts,
            rooms,
            people,
            filter,
            person,
            room,
        ) {
            prev + spec_person_room_msgs(accounts, rooms, people, person, room) as nat
        } else {
            prev
        }
    }
}

/// NM-8 (D1273). Messages of `person` in all distinct candidate emitted rooms
/// together (`0` if none).
pub closed spec fn spec_cand_person_total(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    person: u64,
) -> nat {
    spec_cand_person_total_prefix(accounts, rooms, people, filter, person, people.len() as int)
}

/// `n`, or the most a `u64` holds where that is less.
pub open spec fn spec_saturated(n: nat) -> u64 {
    if n > u64::MAX {
        u64::MAX
    } else {
        n as u64
    }
}

/// NM-8 (D1273). Activity of `person` by which Stage 2 ranks: their messages in
/// all candidate emitted rooms together, saturated at `u64::MAX`.
pub closed spec fn spec_cand_person_msgs(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    person: u64,
) -> u64 {
    spec_saturated(spec_cand_person_total(accounts, rooms, people, filter, person))
}

/// NM-8. The set of Stage-1 surviving persons strictly outranking `person` globally.
pub closed spec fn spec_total_outranking_set(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    person: u64,
) -> Set<u64> {
    spec_people_ids_set(people).filter(
        |q: u64|
            spec_stage1_person(accounts, rooms, people, filter, q) && spec_better_person(
                filter.kept,
                spec_cand_person_msgs(accounts, rooms, people, filter, q),
                spec_person_cand_room_count(accounts, rooms, people, filter, q),
                q,
                spec_cand_person_msgs(accounts, rooms, people, filter, person),
                spec_person_cand_room_count(accounts, rooms, people, filter, person),
                person,
            ),
    )
}

/// NM-8. Stage 2 (global cap): `person` is emitted as a `Person` node.
pub closed spec fn spec_emitted_person(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    person: u64,
) -> bool {
    &&& spec_stage1_person(accounts, rooms, people, filter, person)
    &&& spec_total_outranking_set(accounts, rooms, people, filter, person).len()
        < filter.max_people_total
}

/// NM-8 (D1071). `(person, room)` is emitted as a `Person` `MemberEdge`.
///
/// Once `person` is emitted as a `Person` node, every candidate edge
/// `(person, room)` to an emitted room or space is emitted (never pruned by
/// another room's Stage-1 candidate cap).
pub closed spec fn spec_emitted_person_edge(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    person: u64,
    room: u64,
) -> bool {
    &&& spec_cand_person_edge(accounts, rooms, people, filter, person, room)
    &&& spec_emitted_person(accounts, rooms, people, filter, person)
}

/// Whether `nodes` contains a node with `(kind, id)`.
pub closed spec fn spec_has_node(nodes: Seq<GraphNodeModel>, kind: NodeKind, id: u64) -> bool {
    exists|i: int| 0 <= i < nodes.len() && (#[trigger] nodes[i]).kind == kind && nodes[i].id == id
}

/// NM-3. Whether `edges` contains a directed space edge `(parent -> child)`.
pub open spec fn spec_has_space_edge(edges: Seq<SpaceEdge>, parent: u64, child: u64) -> bool {
    exists|j: int|
        0 <= j < edges.len() && (#[trigger] edges[j]).parent == parent && edges[j].child == child
}

/// NM-8. Whether `edges` contains at least one `Person` membership edge for `person`.
pub open spec fn spec_has_person_edge(edges: Seq<MemberEdge>, person: u64) -> bool {
    exists|j: int|
        0 <= j < edges.len() && (#[trigger] edges[j]).member_kind == NodeKind::Person
            && edges[j].member == person
}

/// NM-8 (D1071). Whether `edges` contains the `Person` membership edge `(person -> room)`.
pub open spec fn spec_has_person_room_edge(edges: Seq<MemberEdge>, person: u64, room: u64) -> bool {
    exists|j: int|
        0 <= j < edges.len() && (#[trigger] edges[j]).member_kind == NodeKind::Person
            && edges[j].member == person && edges[j].room == room
}

/// NM-8 (D1273). Sum of the messages on the `Person` membership edges of `person`.
pub open spec fn spec_person_edges_total(edges: Seq<MemberEdge>, person: u64) -> nat
    decreases edges.len(),
{
    if edges.len() == 0 {
        0
    } else {
        let last = edges.last();
        spec_person_edges_total(edges.drop_last(), person) + if last.member_kind == NodeKind::Person
            && last.member == person {
            last.msgs_in_window as nat
        } else {
            0nat
        }
    }
}

/// NM-8. Count of `Person` nodes in `nodes`.
pub closed spec fn spec_count_person_nodes(nodes: Seq<GraphNodeModel>) -> nat
    decreases nodes.len(),
{
    if nodes.len() == 0 {
        0
    } else {
        spec_count_person_nodes(nodes.drop_last()) + if nodes.last().kind == NodeKind::Person {
            1nat
        } else {
            0nat
        }
    }
}

/// NM-8. Count of `Person` `MemberEdge`s targeting `room` in `edges`.
pub closed spec fn spec_count_person_edges_for_room(edges: Seq<MemberEdge>, room: u64) -> nat
    decreases edges.len(),
{
    if edges.len() == 0 {
        0
    } else {
        let last = edges.last();
        spec_count_person_edges_for_room(edges.drop_last(), room) + if last.member_kind
            == NodeKind::Person && last.room == room {
            1nat
        } else {
            0nat
        }
    }
}

/// NM-1 to NM-9. Whether a single node `n` has the exact required fields for
/// its `(kind, id)`.
pub closed spec fn spec_node_matches(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    n: GraphNodeModel,
) -> bool {
    &&& spec_strictly_ascending_u64(n.seen_by)
    &&& match n.kind {
        NodeKind::Account => {
            &&& spec_emitted_account(accounts, filter, n.id)
            &&& n.seen_by == seq![n.id]
            &&& n.members == 0
            &&& n.msgs_in_window == 0
            &&& n.msgs_per_day_tenths == 0
            &&& n.member_score == 0
            &&& n.activity_score == 0
        },
        NodeKind::Space => {
            &&& spec_emitted_space(accounts, rooms, filter, n.id)
            &&& (forall|a: u64|
                #![trigger n.seen_by.contains(a)]
                #![trigger spec_account_observes_room(accounts, rooms, a, n.id)]
                n.seen_by.contains(a) <==> spec_account_observes_room(accounts, rooms, a, n.id))
            &&& n.members == spec_room_max_members(accounts, rooms, n.id)
            &&& n.msgs_in_window == spec_room_max_msgs(accounts, rooms, n.id)
            &&& n.msgs_per_day_tenths == 0
            &&& n.member_score == spec_score_log(n.members, MEMBER_SCORE_CEILING)
            &&& n.activity_score == 0
        },
        NodeKind::Room => {
            &&& spec_emitted_room(accounts, rooms, filter, n.id)
            &&& (forall|a: u64|
                #![trigger n.seen_by.contains(a)]
                #![trigger spec_account_observes_room(accounts, rooms, a, n.id)]
                n.seen_by.contains(a) <==> spec_account_observes_room(accounts, rooms, a, n.id))
            &&& n.members == spec_room_max_members(accounts, rooms, n.id)
            &&& n.msgs_in_window == spec_room_max_msgs(accounts, rooms, n.id)
            &&& n.msgs_per_day_tenths == spec_rate_tenths_per_day(
                n.msgs_in_window,
                filter.window,
                spec_room_max_span_days(accounts, rooms, n.id),
            )
            &&& n.member_score == spec_score_log(n.members, MEMBER_SCORE_CEILING)
            &&& n.activity_score == spec_score_log(n.msgs_per_day_tenths, ACTIVITY_SCORE_CEILING)
        },
        NodeKind::Person => {
            &&& spec_emitted_person(accounts, rooms, people, filter, n.id)
            &&& (forall|a: u64|
                #![trigger n.seen_by.contains(a)]
                #![trigger spec_account_observes_person(accounts, rooms, people, a, n.id)]
                n.seen_by.contains(a) <==> spec_account_observes_person(
                    accounts,
                    rooms,
                    people,
                    a,
                    n.id,
                ))
            &&& n.members == 0
            &&& n.msgs_in_window == spec_cand_person_msgs(accounts, rooms, people, filter, n.id)
            &&& n.msgs_per_day_tenths == 0
            &&& n.member_score == 0
            &&& n.activity_score == 0
        },
    }
}

/// NM-1 to NM-9. Complete specification of `build_graph`'s output `g`.
/// Proved to uniquely determine `g` in `lemma_nm4_uniqueness`.
pub closed spec fn spec_build_graph_post(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    g: NetworkGraphModel,
) -> bool {
    &&& spec_nodes_sorted(g.nodes)
    &&& (forall|i: int|
        0 <= i < g.nodes.len() ==> spec_node_matches(
            accounts,
            rooms,
            people,
            filter,
            #[trigger] g.nodes[i],
        ))
    &&& (forall|a: u64| #[trigger]
        spec_emitted_account(accounts, filter, a) ==> spec_has_node(g.nodes, NodeKind::Account, a))
    &&& (forall|r: u64| #[trigger]
        spec_emitted_space(accounts, rooms, filter, r) ==> spec_has_node(
            g.nodes,
            NodeKind::Space,
            r,
        ))
    &&& (forall|r: u64| #[trigger]
        spec_emitted_room(accounts, rooms, filter, r) ==> spec_has_node(g.nodes, NodeKind::Room, r))
    &&& (forall|p: u64| #[trigger]
        spec_emitted_person(accounts, rooms, people, filter, p) ==> spec_has_node(
            g.nodes,
            NodeKind::Person,
            p,
        ))
    &&& spec_space_edges_sorted(g.space_edges)
    &&& (forall|i: int|
        0 <= i < g.space_edges.len() ==> {
            let e = #[trigger] g.space_edges[i];
            &&& spec_space_edge_exists(accounts, rooms, filter, e.parent, e.child)
            &&& e.kind == spec_space_edge_kind(accounts, rooms, e.parent, e.child)
            &&& e.has_opposite == spec_space_edge_exists(accounts, rooms, filter, e.child, e.parent)
        })
    &&& (forall|p: u64, c: u64| #[trigger]
        spec_space_edge_exists(accounts, rooms, filter, p, c) ==> exists|i: int|
            0 <= i < g.space_edges.len() && (#[trigger] g.space_edges[i]).parent == p
                && g.space_edges[i].child == c)
    &&& spec_member_edges_sorted(g.member_edges)
    &&& (forall|i: int|
        0 <= i < g.member_edges.len() ==> {
            let e = #[trigger] g.member_edges[i];
            ||| (e.member_kind == NodeKind::Account && spec_emitted_account_edge(
                accounts,
                rooms,
                filter,
                e.member,
                e.room,
            ) && e.msgs_in_window == spec_account_room_msgs(
                accounts,
                rooms,
                people,
                e.member,
                e.room,
            ))
            ||| (e.member_kind == NodeKind::Person && spec_emitted_person_edge(
                accounts,
                rooms,
                people,
                filter,
                e.member,
                e.room,
            ) && e.msgs_in_window == spec_person_room_msgs(
                accounts,
                rooms,
                people,
                e.member,
                e.room,
            ))
        })
    &&& (forall|a: u64, r: u64| #[trigger]
        spec_emitted_account_edge(accounts, rooms, filter, a, r) ==> exists|i: int|
            0 <= i < g.member_edges.len() && (#[trigger] g.member_edges[i]).member_kind
                == NodeKind::Account && g.member_edges[i].member == a && g.member_edges[i].room
                == r)
    &&& (forall|p: u64, r: u64| #[trigger]
        spec_emitted_person_edge(accounts, rooms, people, filter, p, r) ==> exists|i: int|
            0 <= i < g.member_edges.len() && (#[trigger] g.member_edges[i]).member_kind
                == NodeKind::Person && g.member_edges[i].member == p && g.member_edges[i].room == r)
}

/// NM-11. Whether `m` belongs in the canonical hull of `space_id` within `graph`.
pub closed spec fn spec_in_canonical_hull(
    graph: NetworkGraphModel,
    space_id: u64,
    m: NodeRef,
) -> bool {
    &&& spec_has_node(graph.nodes, NodeKind::Space, space_id)
    &&& (m == (NodeRef { kind: NodeKind::Space, id: space_id }) || ((m.kind == NodeKind::Space
        || m.kind == NodeKind::Room) && spec_has_node(graph.nodes, m.kind, m.id) && exists|e: int|
        0 <= e < graph.space_edges.len() && (#[trigger] graph.space_edges[e]).parent == space_id
            && graph.space_edges[e].child == m.id && graph.space_edges[e].kind
            == SpaceEdgeKind::Canonical))
}

/// Prefix helper building the sorted deduplicated canonical hull from `graph.nodes[..n]`.
pub closed spec fn spec_canonical_hull_prefix(
    graph: NetworkGraphModel,
    space_id: u64,
    n: int,
) -> Seq<NodeRef>
    decreases n,
{
    if n <= 0 || n > graph.nodes.len() {
        Seq::empty()
    } else {
        let prev = spec_canonical_hull_prefix(graph, space_id, n - 1);
        let node = graph.nodes[n - 1];
        let r = NodeRef { kind: node.kind, id: node.id };
        if spec_in_canonical_hull(graph, space_id, r) {
            spec_insert_sorted_node_ref(prev, r)
        } else {
            prev
        }
    }
}

/// NM-11. Sorted deduplicated canonical hull members of `space_id` in `graph`.
pub closed spec fn spec_canonical_hull(graph: NetworkGraphModel, space_id: u64) -> Seq<NodeRef> {
    if !spec_has_node(graph.nodes, NodeKind::Space, space_id) {
        Seq::empty()
    } else {
        spec_canonical_hull_prefix(graph, space_id, graph.nodes.len() as int)
    }
}

/// NM-10. Whether account `a` is both active and observing the room.
pub closed spec fn spec_eligible_account(active: Seq<u64>, seen_by: Seq<u64>, a: u64) -> bool {
    active.contains(a) && seen_by.contains(a)
}

/// NM-10. Sorted deduplicated list of eligible accounts in `active ∩ seen_by`.
pub closed spec fn spec_eligible_accounts(active: Seq<u64>, seen_by: Seq<u64>) -> Seq<u64>
    decreases active.len(),
{
    if active.len() == 0 {
        Seq::empty()
    } else {
        let prev = spec_eligible_accounts(active.drop_last(), seen_by);
        let a = active.last();
        if seen_by.contains(a) {
            spec_insert_sorted_u64(prev, a)
        } else {
            prev
        }
    }
}

/// NM-10. Safe multi-account open decision for a room.
pub closed spec fn spec_open_room_decision(
    active: Seq<u64>,
    seen_by: Seq<u64>,
    account_filter: Option<u64>,
) -> OpenDecisionModel {
    match account_filter {
        Some(a) => if spec_eligible_account(active, seen_by, a) {
            OpenDecisionModel::OpenAs(a)
        } else {
            OpenDecisionModel::Unavailable
        },
        None => {
            let eligible = spec_eligible_accounts(active, seen_by);
            if eligible.len() == 0 {
                OpenDecisionModel::Unavailable
            } else if eligible.len() == 1 {
                OpenDecisionModel::OpenAs(eligible[0])
            } else {
                OpenDecisionModel::ChooseAccount(eligible)
            }
        },
    }
}

/// NM-12. Subsequence of `nodes` whose kind is `NodeKind::Space`, preserving order.
pub closed spec fn spec_space_nodes(nodes: Seq<NodeRef>) -> Seq<NodeRef>
    decreases nodes.len(),
{
    if nodes.len() == 0 {
        Seq::empty()
    } else {
        let rest = spec_space_nodes(nodes.drop_last());
        if nodes.last().kind == NodeKind::Space {
            rest.push(nodes.last())
        } else {
            rest
        }
    }
}

/// NM-12. First index `i >= from` where `pool[i] == target`, or `None`.
pub closed spec fn spec_first_index_from(pool: Seq<NodeRef>, target: NodeRef, from: int) -> Option<
    int,
>
    decreases pool.len() - from,
{
    if from < 0 || from >= pool.len() {
        None
    } else if pool[from] == target {
        Some(from)
    } else {
        spec_first_index_from(pool, target, from + 1)
    }
}

/// NM-12. Target pool for `step_selection`: all `nodes` for `Next`/`Prev`, or
/// the `Space` subsequence for `SpaceNext`/`SpacePrev`.
pub closed spec fn spec_step_pool(nodes: Seq<NodeRef>, dir: StepDir) -> Seq<NodeRef> {
    match dir {
        StepDir::Next | StepDir::Prev => nodes,
        StepDir::SpaceNext | StepDir::SpacePrev => spec_space_nodes(nodes),
    }
}

/// NM-12. Deterministic keyboard selection step with wrap-around.
pub closed spec fn spec_step_selection(
    nodes: Seq<NodeRef>,
    current: Option<NodeRef>,
    dir: StepDir,
) -> Option<NodeRef> {
    let pool = spec_step_pool(nodes, dir);
    let forward = matches!(dir, StepDir::Next | StepDir::SpaceNext);
    if pool.len() == 0 {
        None
    } else {
        match current {
            None => Some(
                if forward {
                    pool[0]
                } else {
                    pool[pool.len() - 1]
                },
            ),
            Some(cur) => match spec_first_index_from(pool, cur, 0) {
                None => Some(
                    if forward {
                        pool[0]
                    } else {
                        pool[pool.len() - 1]
                    },
                ),
                Some(idx) => {
                    let next_idx = if forward {
                        if idx + 1 < pool.len() {
                            idx + 1
                        } else {
                            0
                        }
                    } else if idx == 0 {
                        pool.len() - 1
                    } else {
                        idx - 1
                    };
                    Some(pool[next_idx])
                },
            },
        }
    }
}

/// NM-13. Number of days represented by an [`ActivityWindow`].
pub closed spec fn spec_window_days(window: ActivityWindow) -> u64 {
    match window {
        ActivityWindow::Hours24 => 1,
        ActivityWindow::Days7 => 7,
        ActivityWindow::Days30 => 30,
        ActivityWindow::All => 365,
    }
}

/// NM-13. Next [`SizeMode`] in toolbar cycle order (`Dual -> Members -> Activity -> Dual`).
pub closed spec fn spec_next_size_mode(mode: SizeMode) -> SizeMode {
    match mode {
        SizeMode::Dual => SizeMode::Members,
        SizeMode::Members => SizeMode::Activity,
        SizeMode::Activity => SizeMode::Dual,
    }
}

/// NM-13. Next [`LabelMode`] in toolbar cycle order (`Auto -> All -> None -> Auto`).
pub closed spec fn spec_cycle_label_mode(mode: LabelMode) -> LabelMode {
    match mode {
        LabelMode::Auto => LabelMode::All,
        LabelMode::All => LabelMode::None,
        LabelMode::None => LabelMode::Auto,
    }
}

// ---------------------------------------------------------------------------
// Public exec types and View implementations
// ---------------------------------------------------------------------------
/// The four entity kinds shown on the network map.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    /// One of the active profile's own running accounts.
    Account,
    /// A joined Matrix space.
    Space,
    /// A joined non-space Matrix room (including direct messages).
    Room,
    /// A locally observed person who is not an own active account.
    Person,
}

/// An opaque handle identifying a node by kind and interned ID.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct NodeRef {
    /// The node's entity kind.
    pub kind: NodeKind,
    /// The interned ID within that kind.
    pub id: u64,
}

/// Classification of a directed `Space -> Child` hierarchy edge (NM-2).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SpaceEdgeKind {
    /// Child holds a valid `m.space.parent` naming the parent with `canonical: true`.
    Canonical,
    /// Listed via `m.space.child` or non-canonical valid `m.space.parent`.
    Listed,
}

/// Toolbar room-sizing mode (D1070).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SizeMode {
    /// Outer square encodes memberships; inner core encodes activity.
    Dual,
    /// Size by joined membership count alone.
    Members,
    /// Size by windowed message activity alone.
    Activity,
}

/// Toolbar activity lookback window (D1070).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActivityWindow {
    /// Last 24 hours (1 day).
    Hours24,
    /// Last 7 days.
    Days7,
    /// Last 30 days.
    Days30,
    /// Whole local history window (normalized as 365 days).
    All,
}

/// Toolbar node-label visibility mode (D1070).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LabelMode {
    /// Show labels by priority and zoom without overlap.
    Auto,
    /// Show all node labels.
    All,
    /// Hide non-hovered/non-selected labels.
    None,
}

/// Direction for deterministic keyboard selection stepping (NM-12).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StepDir {
    /// Next node in the visible list, wrapping around.
    Next,
    /// Previous node in the visible list, wrapping around.
    Prev,
    /// Next `Space` node in the visible list, wrapping around.
    SpaceNext,
    /// Previous `Space` node in the visible list, wrapping around.
    SpacePrev,
}

/// One valid `m.space.parent` event observed in a room (non-empty `via`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ParentClaim {
    /// Interned ID of the claimed parent space.
    pub space: u64,
    /// The event's `canonical` flag.
    pub canonical: bool,
    /// Sender's power level in `space` (`i64::MAX` for privileged creators,
    /// `i64::MIN` if not joined to `space`).
    pub sender_level: i64,
}

/// One active account's local observation of a joined room or space.
#[derive(Clone, PartialEq, Eq)]
pub struct RoomObs {
    /// Interned key of the observing account.
    pub account: u64,
    /// Interned key of the room or space.
    pub room: u64,
    /// Whether the room is a joined space (`Room::is_space()`).
    pub is_space: bool,
    /// Total joined member count (`Room::joined_members_count()`).
    pub members: u64,
    /// Local message count in the active window.
    pub msgs_in_window: u64,
    /// Local observed history span in days (`0` treated as `1` in rate normalization).
    pub observed_span_days: u64,
    /// Power level required to send `m.space.child` in this space.
    pub child_level: i64,
    /// Interned IDs of rooms listed by non-empty-`via` `m.space.child` events.
    pub children: Vec<u64>,
    /// Non-empty-`via` `m.space.parent` events observed in this room.
    pub parents: Vec<ParentClaim>,
}

impl View for RoomObs {
    type V = RoomObsModel;

    open spec fn view(&self) -> RoomObsModel {
        RoomObsModel {
            account: self.account,
            room: self.room,
            is_space: self.is_space,
            members: self.members,
            msgs_in_window: self.msgs_in_window,
            observed_span_days: self.observed_span_days,
            child_level: self.child_level,
            children: self.children@,
            parents: self.parents@,
        }
    }
}

/// One active account's local observation of a sender or member in a room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PersonObs {
    /// Interned key of the observing account.
    pub account: u64,
    /// Interned user ID of the observed person.
    pub person: u64,
    /// Interned key of the room.
    pub room: u64,
    /// Message count sent by `person` in `room` during the active window.
    pub msgs_in_window: u64,
}

/// One running account belonging to the active profile.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct AccountObs {
    /// Interned key of the account.
    pub account: u64,
    /// Interned user ID of the account's own MXID (for own-account folding).
    pub user_id: u64,
}

/// Filter and visibility settings passed to [`build_graph`].
#[derive(Clone, PartialEq, Eq)]
pub struct Filter {
    /// Optional single-account filter (`None` means all active-profile accounts).
    pub account: Option<u64>,
    /// Active activity lookback window for normalizing room `msgs_per_day_tenths` (NM-9).
    pub window: ActivityWindow,
    /// Whether to emit `SpaceEdge` hierarchy arcs.
    pub show_hierarchy: bool,
    /// Whether to emit `Person` nodes and `Person` `MemberEdge`s.
    pub show_people: bool,
    /// Maximum candidate `Person`s seeded per emitted room/space in Stage 1 (NM-8, D1071).
    pub max_people_per_room: usize,
    /// Maximum total `Person` nodes emitted across the graph (NM-8).
    pub max_people_total: usize,
    /// The people who rank before all others in both stages (NM-8, D1273,
    /// D1298), so that they stay on the map while the caps have room for
    /// them. Among each other they rank by activity, as others do.
    pub kept: Vec<u64>,
}

/// [`Filter`] as the specification reads it.
pub struct FilterModel {
    /// [`Filter::account`].
    pub account: Option<u64>,
    /// [`Filter::window`].
    pub window: ActivityWindow,
    /// [`Filter::show_hierarchy`].
    pub show_hierarchy: bool,
    /// [`Filter::show_people`].
    pub show_people: bool,
    /// [`Filter::max_people_per_room`].
    pub max_people_per_room: usize,
    /// [`Filter::max_people_total`].
    pub max_people_total: usize,
    /// [`Filter::kept`].
    pub kept: Seq<u64>,
}

impl View for Filter {
    type V = FilterModel;

    open spec fn view(&self) -> FilterModel {
        FilterModel {
            account: self.account,
            window: self.window,
            show_hierarchy: self.show_hierarchy,
            show_people: self.show_people,
            max_people_per_room: self.max_people_per_room,
            max_people_total: self.max_people_total,
            kept: self.kept@,
        }
    }
}

/// One normalized node in the output [`NetworkGraph`].
#[derive(Clone, PartialEq, Eq)]
pub struct GraphNode {
    /// Interned ID within `kind`.
    pub id: u64,
    /// Entity kind.
    pub kind: NodeKind,
    /// Sorted deduplicated active accounts observing this node.
    pub seen_by: Vec<u64>,
    /// Merged maximum member count (`0` for `Account` and `Person`).
    pub members: u64,
    /// Merged maximum message count in the active window, a `Person`'s in all
    /// their rooms together (`0` for `Account`).
    pub msgs_in_window: u64,
    /// Normalized activity rate in tenths of messages per day (`Room` only; `0` otherwise).
    pub msgs_per_day_tenths: u64,
    /// Integer log membership score in `0..=1000` (`Room` and `Space`; `0` otherwise).
    pub member_score: u16,
    /// Integer log activity score in `0..=1000` (`Room` only; `0` otherwise).
    pub activity_score: u16,
}

impl View for GraphNode {
    type V = GraphNodeModel;

    open spec fn view(&self) -> GraphNodeModel {
        GraphNodeModel {
            id: self.id,
            kind: self.kind,
            seen_by: self.seen_by@,
            members: self.members,
            msgs_in_window: self.msgs_in_window,
            msgs_per_day_tenths: self.msgs_per_day_tenths,
            member_score: self.member_score,
            activity_score: self.activity_score,
        }
    }
}

/// One directed hierarchy edge from a space to a child room or subspace.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SpaceEdge {
    /// Interned ID of the parent `Space` node.
    pub parent: u64,
    /// Interned ID of the child `Space` or `Room` node.
    pub child: u64,
    /// `Canonical` vs. `Listed` classification (NM-2).
    pub kind: SpaceEdgeKind,
    /// True iff the opposing edge `(child -> parent)` is also emitted (NM-3).
    pub has_opposite: bool,
}

/// One membership edge from an `Account` or `Person` to a `Room` or `Space`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct MemberEdge {
    /// Interned ID of the account or person.
    pub member: u64,
    /// Either `NodeKind::Account` or `NodeKind::Person`.
    pub member_kind: NodeKind,
    /// Interned ID of the target `Room` or `Space`.
    pub room: u64,
    /// Merged maximum message count in the active window for this edge.
    pub msgs_in_window: u64,
}

/// Normalized, deterministically sorted output of [`build_graph`].
#[derive(Clone, PartialEq, Eq)]
pub struct NetworkGraph {
    /// Emitted nodes sorted by `(kind, id)`.
    pub nodes: Vec<GraphNode>,
    /// Emitted directed space hierarchy edges sorted by `(parent, child)`.
    pub space_edges: Vec<SpaceEdge>,
    /// Emitted account and person membership edges sorted by `(member_kind, member, room)`.
    pub member_edges: Vec<MemberEdge>,
}

impl View for NetworkGraph {
    type V = NetworkGraphModel;

    open spec fn view(&self) -> NetworkGraphModel {
        NetworkGraphModel {
            nodes: spec_nodes_model(self.nodes@),
            space_edges: self.space_edges@,
            member_edges: self.member_edges@,
        }
    }
}

/// Decision for opening a room from the network map (NM-10).
#[derive(Clone, PartialEq, Eq)]
pub enum OpenDecision {
    /// Open directly as this active account.
    OpenAs(u64),
    /// Multiple active accounts see the room under `All accounts`; ask the user
    /// to pick among these sorted deduplicated accounts.
    ChooseAccount(Vec<u64>),
    /// The room cannot be opened under the active accounts and current filter.
    Unavailable,
}

impl View for OpenDecision {
    type V = OpenDecisionModel;

    open spec fn view(&self) -> OpenDecisionModel {
        match self {
            OpenDecision::OpenAs(a) => OpenDecisionModel::OpenAs(*a),
            OpenDecision::ChooseAccount(accts) => OpenDecisionModel::ChooseAccount(accts@),
            OpenDecision::Unavailable => OpenDecisionModel::Unavailable,
        }
    }
}

// ---------------------------------------------------------------------------
// Public exec functions
// ---------------------------------------------------------------------------
/// Computes normalized message rate in tenths of messages per day (NM-9, NM-13).
///
/// Uses `effective_span = max(1, min(window_days(window), max(1, observed_span_days)))`
/// (`1..=365`), returning `floor(msgs * 10 / effective_span)` saturated at `u64::MAX`.
///
/// - `0` messages maps to `0`.
/// - `observed_span_days == 0` uses span `1` and never divides by zero.
/// - Monotone non-decreasing in `msgs` (`lemma_nm9_rate_monotone`) and non-increasing
///   in `effective_span` (`lemma_nm9_rate_anti_monotone_span`).
/// - No precondition; never panics.
pub fn rate_tenths_per_day(msgs: u64, window: ActivityWindow, observed_span_days: u64) -> (tenths:
    u64)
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
    small::exec_rate_tenths_per_day(msgs, window, observed_span_days)
}

/// Computes a monotone integer log-bucketed score in `0..=1000` (NM-9, NM-13).
///
/// - `0` maps to `0`, and every positive value maps to a positive score.
/// - Any positive value with `ceiling == 0` or `value >= ceiling` maps to `1000`.
/// - Monotone non-decreasing in `value` for fixed `ceiling` (`lemma_nm9_score_monotone`).
/// - No precondition; never panics.
pub fn score_log(value: u64, ceiling: u64) -> (score: u16)
    ensures
        score == spec_score_log(value, ceiling),
        score <= 1000,
        score == 0 <==> value == 0,
        value > 0 && (ceiling == 0 || value >= ceiling) ==> score == 1000,
{
    small::exec_score_log(value, ceiling)
}

/// Builds the normalized, deterministically ordered network map graph from the
/// active profile's local observations and filter settings (NM-1 to NM-9, NM-13).
///
/// - NM-1: only accounts listed in `active_accounts` contribute; own accounts'
///   `user_id`s fold into `Account -> Room` edges and never emit `Person` nodes.
/// - NM-2: directed space edges are emitted when `filter.show_hierarchy` is true
///   and classified `Canonical` vs. `Listed` under the SR-6 power-level rule.
/// - NM-3: `has_opposite` holds iff the reverse directed edge is also emitted.
/// - NM-4: no self-loops, no duplicate nodes or edges, deterministic sort order.
/// - NM-5: shared rooms merge by maximum `members` and `msgs_in_window`, OR on
///   `is_space`, and minimum `child_level` across space observations.
/// - NM-6: when `filter.account == Some(a)`, every emitted node has `a` in
///   `seen_by`, every emitted `Account` node has `id == a`, and edges connect
///   emitted nodes.
/// - NM-7: every edge endpoint is an emitted node of the expected kind.
/// - NM-8: `!filter.show_people` or zero caps emit zero `Person` nodes/edges;
///   otherwise Stage 1 seeds up to `max_people_per_room` candidates per room
///   by their messages in it, and Stage 2 emits up to `max_people_total`
///   `Person` nodes by their messages in all emitted rooms together (D1273),
///   ties going to more candidate rooms and then to the lower id, preserving
///   every candidate `(person, room)` edge of each emitted person with no
///   orphan people (D1071). `filter.kept` rank first in both.
/// - NM-9: `Room` nodes carry `score_log` metrics in `0..=1000`, `Space` nodes
///   the one of their members (D1273), and other nodes `0`.
/// - NM-13: no precondition; never panics.
pub fn build_graph(
    active_accounts: &[AccountObs],
    rooms: &[RoomObs],
    people: &[PersonObs],
    filter: &Filter,
) -> (graph: NetworkGraph)
    ensures
        spec_build_graph_post(active_accounts@, spec_rooms_model(rooms@), people@, filter@, graph@),
        // NM-1. Profile boundary and own-account folding (direct clauses).
        forall|i: int|
            0 <= i < graph@.nodes.len() && (#[trigger] graph@.nodes[i]).kind == NodeKind::Account
                ==> spec_is_active_account(active_accounts@, graph@.nodes[i].id),
        forall|i: int, k: int|
            0 <= i < graph@.nodes.len() && 0 <= k < graph@.nodes[i].seen_by.len()
                ==> spec_is_active_account(active_accounts@, #[trigger] graph@.nodes[i].seen_by[k]),
        forall|i: int|
            0 <= i < graph@.nodes.len() && (#[trigger] graph@.nodes[i]).kind == NodeKind::Person
                ==> !spec_is_own_user(active_accounts@, graph@.nodes[i].id),
        // NM-2. Hierarchy toggle.
        !filter.show_hierarchy ==> graph@.space_edges.len() == 0,
        // NM-3. Opposing-arc detection directly on emitted space edges.
        forall|i: int|
            0 <= i < graph@.space_edges.len() ==> ((#[trigger] graph@.space_edges[i]).has_opposite
                <==> spec_has_space_edge(
                graph@.space_edges,
                graph@.space_edges[i].child,
                graph@.space_edges[i].parent,
            )),
        // NM-4. No self-loops, deterministic sorted order, no Space/Room ID collision.
        forall|i: int|
            0 <= i < graph@.space_edges.len() ==> (#[trigger] graph@.space_edges[i]).parent
                != graph@.space_edges[i].child,
        spec_nodes_sorted(graph@.nodes),
        spec_space_edges_sorted(graph@.space_edges),
        spec_member_edges_sorted(graph@.member_edges),
        forall|i: int|
            0 <= i < graph@.nodes.len() ==> spec_strictly_ascending_u64(
                (#[trigger] graph@.nodes[i]).seen_by,
            ),
        forall|i: int, j: int|
            #![trigger graph@.nodes[i], graph@.nodes[j]]
            0 <= i < graph@.nodes.len() && 0 <= j < graph@.nodes.len() && (graph@.nodes[i].kind
                == NodeKind::Space || graph@.nodes[i].kind == NodeKind::Room) && (
            graph@.nodes[j].kind == NodeKind::Space || graph@.nodes[j].kind == NodeKind::Room)
                && graph@.nodes[i].id == graph@.nodes[j].id ==> i == j,
        // NM-5. Shared-room metrics are the maximum across active observations, never the sum.
        forall|i: int|
            0 <= i < graph@.nodes.len() && ((#[trigger] graph@.nodes[i]).kind == NodeKind::Space
                || graph@.nodes[i].kind == NodeKind::Room) ==> (forall|k: int|
                0 <= k < rooms@.len() && spec_is_active_account(
                    active_accounts@,
                    (#[trigger] rooms@[k]).account,
                ) && rooms@[k].room == graph@.nodes[i].id ==> rooms@[k].members
                    <= graph@.nodes[i].members && rooms@[k].msgs_in_window
                    <= graph@.nodes[i].msgs_in_window),
        forall|i: int|
            0 <= i < graph@.nodes.len() && ((#[trigger] graph@.nodes[i]).kind == NodeKind::Space
                || graph@.nodes[i].kind == NodeKind::Room) ==> (exists|k: int|
                0 <= k < rooms@.len() && spec_is_active_account(
                    active_accounts@,
                    (#[trigger] rooms@[k]).account,
                ) && rooms@[k].room == graph@.nodes[i].id && rooms@[k].members
                    == graph@.nodes[i].members),
        forall|i: int|
            0 <= i < graph@.nodes.len() && ((#[trigger] graph@.nodes[i]).kind == NodeKind::Space
                || graph@.nodes[i].kind == NodeKind::Room) ==> (exists|k: int|
                0 <= k < rooms@.len() && spec_is_active_account(
                    active_accounts@,
                    (#[trigger] rooms@[k]).account,
                ) && rooms@[k].room == graph@.nodes[i].id && rooms@[k].msgs_in_window
                    == graph@.nodes[i].msgs_in_window),
        // NM-6. Single-account filter completeness.
        filter.account matches Some(a) ==> forall|i: int|
            0 <= i < graph@.nodes.len() ==> (#[trigger] graph@.nodes[i]).seen_by.contains(a),
        filter.account matches Some(a) ==> forall|i: int|
            0 <= i < graph@.nodes.len() && (#[trigger] graph@.nodes[i]).kind == NodeKind::Account
                ==> graph@.nodes[i].id == a,
        // NM-7. Endpoint integrity.
        forall|i: int|
            0 <= i < graph@.space_edges.len() ==> spec_has_node(
                graph@.nodes,
                NodeKind::Space,
                (#[trigger] graph@.space_edges[i]).parent,
            ),
        forall|i: int|
            0 <= i < graph@.space_edges.len() ==> (spec_has_node(
                graph@.nodes,
                NodeKind::Space,
                (#[trigger] graph@.space_edges[i]).child,
            ) || spec_has_node(graph@.nodes, NodeKind::Room, graph@.space_edges[i].child)),
        forall|i: int|
            0 <= i < graph@.member_edges.len() ==> ((#[trigger] graph@.member_edges[i]).member_kind
                == NodeKind::Account || graph@.member_edges[i].member_kind == NodeKind::Person),
        forall|i: int|
            0 <= i < graph@.member_edges.len() ==> spec_has_node(
                graph@.nodes,
                (#[trigger] graph@.member_edges[i]).member_kind,
                graph@.member_edges[i].member,
            ),
        forall|i: int|
            0 <= i < graph@.member_edges.len() ==> (spec_has_node(
                graph@.nodes,
                NodeKind::Space,
                (#[trigger] graph@.member_edges[i]).room,
            ) || spec_has_node(graph@.nodes, NodeKind::Room, graph@.member_edges[i].room)),
        // NM-8. People toggle, zero caps, global cap, non-orphan people, and
        // cross-room edge preservation (D1071).
        (!filter.show_people || filter.max_people_per_room == 0 || filter.max_people_total == 0)
            ==> forall|i: int|
            0 <= i < graph@.nodes.len() ==> (#[trigger] graph@.nodes[i]).kind != NodeKind::Person,
        (!filter.show_people || filter.max_people_per_room == 0 || filter.max_people_total == 0)
            ==> forall|i: int|
            0 <= i < graph@.member_edges.len() ==> (#[trigger] graph@.member_edges[i]).member_kind
                != NodeKind::Person,
        spec_count_person_nodes(graph@.nodes) <= filter.max_people_total,
        forall|r: u64| #[trigger]
            spec_count_person_edges_for_room(graph@.member_edges, r) <= filter.max_people_total,
        forall|i: int|
            0 <= i < graph@.nodes.len() && (#[trigger] graph@.nodes[i]).kind == NodeKind::Person
                ==> spec_has_person_edge(graph@.member_edges, graph@.nodes[i].id),
        forall|p: u64, r: u64|
            #![trigger spec_has_person_room_edge(graph@.member_edges, p, r)]
            spec_has_node(graph@.nodes, NodeKind::Person, p) && spec_cand_person_edge(
                active_accounts@,
                spec_rooms_model(rooms@),
                people@,
                filter@,
                p,
                r,
            ) ==> spec_has_person_room_edge(graph@.member_edges, p, r),
        forall|i: int, j: int|
            0 <= i < graph@.nodes.len() && (#[trigger] graph@.nodes[i]).kind == NodeKind::Person
                && 0 <= j < graph@.member_edges.len() && (
            #[trigger] graph@.member_edges[j]).member_kind == NodeKind::Person
                && graph@.member_edges[j].member == graph@.nodes[i].id
                ==> graph@.member_edges[j].msgs_in_window <= graph@.nodes[i].msgs_in_window,
        // A person's messages are those on all their edges together (D1273).
        forall|i: int|
            0 <= i < graph@.nodes.len() && (#[trigger] graph@.nodes[i]).kind == NodeKind::Person
                ==> graph@.nodes[i].msgs_in_window == spec_saturated(
                spec_person_edges_total(graph@.member_edges, graph@.nodes[i].id),
            ),
        // Who is kept is there, whoever else says more, while the caps have
        // room for all who are kept (D1273, D1298).
        forall|p: u64, r: u64|
            filter.kept@.contains(p) && filter.kept@.to_set().len() <= filter.max_people_per_room
                && filter.kept@.to_set().len() <= filter.max_people_total
                && #[trigger] spec_cand_person_edge(
                active_accounts@,
                spec_rooms_model(rooms@),
                people@,
                filter@,
                p,
                r,
            ) ==> spec_has_node(graph@.nodes, NodeKind::Person, p),
        // NM-9. Normalized activity rate, bounded scores, and none where there is no size.
        forall|i: int|
            0 <= i < graph@.nodes.len() ==> (#[trigger] graph@.nodes[i]).member_score <= 1000
                && graph@.nodes[i].activity_score <= 1000,
        forall|i: int|
            0 <= i < graph@.nodes.len() && (#[trigger] graph@.nodes[i]).kind != NodeKind::Room
                ==> graph@.nodes[i].msgs_per_day_tenths == 0 && graph@.nodes[i].activity_score == 0,
        forall|i: int|
            0 <= i < graph@.nodes.len() && ((#[trigger] graph@.nodes[i]).kind == NodeKind::Account
                || graph@.nodes[i].kind == NodeKind::Person) ==> graph@.nodes[i].member_score == 0,
        forall|i: int|
            0 <= i < graph@.nodes.len() && (#[trigger] graph@.nodes[i]).kind == NodeKind::Space
                ==> graph@.nodes[i].member_score == spec_score_log(
                graph@.nodes[i].members,
                MEMBER_SCORE_CEILING,
            ),
        forall|i: int|
            0 <= i < graph@.nodes.len() && (#[trigger] graph@.nodes[i]).kind == NodeKind::Room
                ==> graph@.nodes[i].msgs_per_day_tenths == spec_rate_tenths_per_day(
                graph@.nodes[i].msgs_in_window,
                filter.window,
                spec_room_max_span_days(
                    active_accounts@,
                    spec_rooms_model(rooms@),
                    graph@.nodes[i].id,
                ),
            ) && graph@.nodes[i].member_score == spec_score_log(
                graph@.nodes[i].members,
                MEMBER_SCORE_CEILING,
            ) && graph@.nodes[i].activity_score == spec_score_log(
                graph@.nodes[i].msgs_per_day_tenths,
                ACTIVITY_SCORE_CEILING,
            ),
{
    let graph = assemble::exec_build_graph(active_accounts, rooms, people, filter);
    proof {
        lemma_post_implies_properties(active_accounts@, rooms@, people@, filter@, graph@);
    }
    graph
}

/// Returns the sorted deduplicated members of `space_id`'s canonical hull
/// (NM-11, NM-13): empty iff `space_id` is not a `Space` node in `graph.nodes`;
/// otherwise `space_id` itself plus every `Space` or `Room` node in `graph.nodes`
/// with a `Canonical` space edge `(space_id -> child)` (never `Listed` edges).
///
/// No precondition; never panics.
pub fn canonical_hull_members(graph: &NetworkGraph, space_id: u64) -> (members: Vec<NodeRef>)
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
    small::exec_canonical_hull_members(graph, space_id)
}

/// Decides which active account opens a room from the network map (NM-10, NM-13).
///
/// - Under `Some(a)`: `OpenAs(a)` iff `a` is in both `active_accounts` and
///   `room_seen_by`; otherwise `Unavailable`.
/// - Under `None` (`All accounts`): `Unavailable` if no account is in both,
///   `OpenAs(a)` if exactly one is, and `ChooseAccount(eligible)` (sorted,
///   deduplicated, length >= 2) if two or more are.
/// - No precondition; never panics.
pub fn open_room_decision(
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
    small::exec_open_room_decision(active_accounts, room_seen_by, account_filter)
}

/// Steps keyboard selection deterministically with wrap-around (NM-12, NM-13).
///
/// - `Next`/`Prev` step over all of `nodes` (`None` iff `nodes.is_empty()`).
/// - `SpaceNext`/`SpacePrev` step over the `Space` subsequence of `nodes`
///   (`None` iff `nodes` contains no `Space`).
/// - Always returns an element of `nodes` when `Some`.
/// - No precondition; never panics.
pub fn step_selection(nodes: &[NodeRef], current: Option<NodeRef>, dir: StepDir) -> (next: Option<
    NodeRef,
>)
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
    small::exec_step_selection(nodes, current, dir)
}

/// Number of days in an [`ActivityWindow`] (NM-13). No precondition; never panics.
pub fn window_days(window: ActivityWindow) -> (days: u64)
    ensures
        days == spec_window_days(window),
        window == ActivityWindow::Hours24 ==> days == 1,
        window == ActivityWindow::Days7 ==> days == 7,
        window == ActivityWindow::Days30 ==> days == 30,
        window == ActivityWindow::All ==> days == 365,
{
    match window {
        ActivityWindow::Hours24 => 1,
        ActivityWindow::Days7 => 7,
        ActivityWindow::Days30 => 30,
        ActivityWindow::All => 365,
    }
}

/// Advances the room-sizing mode (`Dual -> Members -> Activity -> Dual`, NM-13).
/// No precondition; never panics.
pub fn next_size_mode(mode: SizeMode) -> (next: SizeMode)
    ensures
        next == spec_next_size_mode(mode),
        mode == SizeMode::Dual ==> next == SizeMode::Members,
        mode == SizeMode::Members ==> next == SizeMode::Activity,
        mode == SizeMode::Activity ==> next == SizeMode::Dual,
{
    match mode {
        SizeMode::Dual => SizeMode::Members,
        SizeMode::Members => SizeMode::Activity,
        SizeMode::Activity => SizeMode::Dual,
    }
}

/// Cycles the node-label visibility mode (`Auto -> All -> None -> Auto`, NM-13).
/// No precondition; never panics.
pub fn cycle_label_mode(mode: LabelMode) -> (next: LabelMode)
    ensures
        next == spec_cycle_label_mode(mode),
        mode == LabelMode::Auto ==> next == LabelMode::All,
        mode == LabelMode::All ==> next == LabelMode::None,
        mode == LabelMode::None ==> next == LabelMode::Auto,
{
    match mode {
        LabelMode::Auto => LabelMode::All,
        LabelMode::All => LabelMode::None,
        LabelMode::None => LabelMode::Auto,
    }
}

// ---------------------------------------------------------------------------
// Internal structural lemmas (supporting second statements and prover)
// ---------------------------------------------------------------------------
/// `spec_insert_sorted_u64` preserves all elements of `s` and adds `x`.
proof fn lemma_insert_sorted_u64_contains(s: Seq<u64>, x: u64)
    ensures
        spec_insert_sorted_u64(s, x).contains(x),
        forall|v: u64|
            #![trigger spec_insert_sorted_u64(s, x).contains(v)]
            #![trigger s.contains(v)]
            spec_insert_sorted_u64(s, x).contains(v) <==> (s.contains(v) || v == x),
    decreases s.len(),
{
    let res = spec_insert_sorted_u64(s, x);
    if s.len() == 0 {
        assert(res[0] == x);
    } else if x < s[0] {
        assert(res =~= seq![x] + s);
        assert(res[0] == x);
        assert forall|v: u64|
            #![trigger res.contains(v)]
            #![trigger s.contains(v)]
            res.contains(v) <==> (s.contains(v) || v == x) by {
            if res.contains(v) {
                let idx = choose|idx: int| 0 <= idx < res.len() && res[idx] == v;
                if idx == 0 {
                    assert(v == x);
                } else {
                    assert(s[idx - 1] == v);
                }
            }
            if v == x {
                assert(res[0] == v);
            } else if s.contains(v) {
                let idx = choose|idx: int| 0 <= idx < s.len() && s[idx] == v;
                assert(res[idx + 1] == v);
            }
        }
    } else if x == s[0] {
        assert(res == s);
        assert(s[0] == x);
    } else {
        let tail = s.skip(1);
        lemma_insert_sorted_u64_contains(tail, x);
        let ins = spec_insert_sorted_u64(tail, x);
        assert(res =~= seq![s[0]] + ins);
        let kx = choose|k: int| 0 <= k < ins.len() && ins[k] == x;
        assert(res[kx + 1] == x);
        assert forall|v: u64|
            #![trigger res.contains(v)]
            #![trigger s.contains(v)]
            res.contains(v) <==> (s.contains(v) || v == x) by {
            if res.contains(v) {
                let idx = choose|idx: int| 0 <= idx < res.len() && res[idx] == v;
                if idx == 0 {
                    assert(s[0] == v);
                } else {
                    assert(ins[idx - 1] == v);
                    assert(spec_insert_sorted_u64(tail, x).contains(v));
                    if tail.contains(v) {
                        let k = choose|k: int| 0 <= k < tail.len() && tail[k] == v;
                        assert(s[k + 1] == v);
                    }
                }
            }
            if v == x {
                assert(res[kx + 1] == x);
            } else if s.contains(v) {
                let idx = choose|idx: int| 0 <= idx < s.len() && s[idx] == v;
                if idx == 0 {
                    assert(res[0] == v);
                } else {
                    assert(tail[idx - 1] == v);
                    assert(tail.contains(v));
                    assert(spec_insert_sorted_u64(tail, x).contains(v));
                    let k = choose|k: int| 0 <= k < ins.len() && ins[k] == v;
                    assert(res[k + 1] == v);
                }
            }
        }
    }
}

/// `spec_insert_sorted_u64` preserves strict ascending order.
proof fn lemma_insert_sorted_u64_sorted(s: Seq<u64>, x: u64)
    requires
        spec_strictly_ascending_u64(s),
    ensures
        spec_strictly_ascending_u64(spec_insert_sorted_u64(s, x)),
    decreases s.len(),
{
    let res = spec_insert_sorted_u64(s, x);
    if s.len() == 0 {
        assert(res =~= seq![x]);
    } else if x < s[0] {
        assert(res =~= seq![x] + s);
        assert forall|i: int, j: int|
            #![trigger res[i], res[j]]
            0 <= i < j < res.len() implies res[i] < res[j] by {
            if i == 0 {
                if j == 1 {
                    assert(res[1] == s[0]);
                } else {
                    assert(s[0] < s[j - 1]);
                    assert(res[j] == s[j - 1]);
                }
            } else {
                assert(res[i] == s[i - 1]);
                assert(res[j] == s[j - 1]);
            }
        }
    } else if x == s[0] {
        assert(res == s);
    } else {
        let tail = s.skip(1);
        assert forall|i: int, j: int|
            #![trigger tail[i], tail[j]]
            0 <= i < j < tail.len() implies tail[i] < tail[j] by {
            assert(tail[i] == s[i + 1]);
            assert(tail[j] == s[j + 1]);
        }
        lemma_insert_sorted_u64_sorted(tail, x);
        lemma_insert_sorted_u64_contains(tail, x);
        let ins = spec_insert_sorted_u64(tail, x);
        assert(res =~= seq![s[0]] + ins);
        assert forall|i: int, j: int|
            #![trigger res[i], res[j]]
            0 <= i < j < res.len() implies res[i] < res[j] by {
            if i == 0 {
                let elem = ins[j - 1];
                assert(res[j] == elem);
                assert(spec_insert_sorted_u64(tail, x).contains(elem));
                if elem == x {
                    assert(s[0] < x);
                } else {
                    assert(tail.contains(elem));
                    let k = choose|k: int| 0 <= k < tail.len() && tail[k] == elem;
                    assert(tail[k] == s[k + 1]);
                    assert(s[0] < s[k + 1]);
                }
            } else {
                assert(res[i] == ins[i - 1]);
                assert(res[j] == ins[j - 1]);
            }
        }
    }
}

/// Two strictly ascending `u64` sequences with identical elements are equal.
proof fn lemma_strictly_ascending_u64_eq(a: Seq<u64>, b: Seq<u64>)
    requires
        spec_strictly_ascending_u64(a),
        spec_strictly_ascending_u64(b),
        forall|v: u64| a.contains(v) <==> b.contains(v),
    ensures
        a =~= b,
    decreases a.len(),
{
    if a.len() == 0 {
        if b.len() > 0 {
            assert(b.contains(b[0]));
            assert(a.contains(b[0]));
        }
    } else {
        assert(a.contains(a[0]));
        assert(b.contains(a[0]));
        let jb = choose|j: int| 0 <= j < b.len() && b[j] == a[0];
        assert(b.len() > 0);
        if jb > 0 {
            assert(b[0] < b[jb]);
            assert(b.contains(b[0]));
            assert(a.contains(b[0]));
            let ia = choose|i: int| 0 <= i < a.len() && a[i] == b[0];
            if ia > 0 {
                assert(a[0] < a[ia]);
            }
        }
        assert(a[0] == b[0]);
        let a1 = a.skip(1);
        let b1 = b.skip(1);
        assert forall|i: int, j: int| #![trigger a1[i], a1[j]] 0 <= i < j < a1.len() implies a1[i]
            < a1[j] by {
            assert(a1[i] == a[i + 1]);
            assert(a1[j] == a[j + 1]);
        }
        assert forall|i: int, j: int| #![trigger b1[i], b1[j]] 0 <= i < j < b1.len() implies b1[i]
            < b1[j] by {
            assert(b1[i] == b[i + 1]);
            assert(b1[j] == b[j + 1]);
        }
        assert forall|v: u64| a1.contains(v) <==> b1.contains(v) by {
            if a1.contains(v) {
                let i = choose|i: int| 0 <= i < a1.len() && a1[i] == v;
                assert(a[i + 1] == v);
                assert(a[0] < a[i + 1]);
                assert(b.contains(v));
                let j = choose|j: int| 0 <= j < b.len() && b[j] == v;
                assert(j > 0);
                assert(b1[j - 1] == v);
            }
            if b1.contains(v) {
                let j = choose|j: int| 0 <= j < b1.len() && b1[j] == v;
                assert(b[j + 1] == v);
                assert(b[0] < b[j + 1]);
                assert(a.contains(v));
                let i = choose|i: int| 0 <= i < a.len() && a[i] == v;
                assert(i > 0);
                assert(a1[i - 1] == v);
            }
        }
        lemma_strictly_ascending_u64_eq(a1, b1);
        assert(a =~= seq![a[0]] + a1);
        assert(b =~= seq![b[0]] + b1);
    }
}

/// `spec_eligible_accounts` is strictly ascending with exact membership `active ∩ seen_by`.
proof fn lemma_eligible_accounts_sound(active: Seq<u64>, seen_by: Seq<u64>)
    ensures
        spec_strictly_ascending_u64(spec_eligible_accounts(active, seen_by)),
        forall|a: u64|
            #![trigger spec_eligible_accounts(active, seen_by).contains(a)]
            #![trigger spec_eligible_account(active, seen_by, a)]
            spec_eligible_accounts(active, seen_by).contains(a) <==> spec_eligible_account(
                active,
                seen_by,
                a,
            ),
    decreases active.len(),
{
    if active.len() == 0 {
    } else {
        let rest = active.drop_last();
        lemma_eligible_accounts_sound(rest, seen_by);
        let prev = spec_eligible_accounts(rest, seen_by);
        let last = active.last();
        if seen_by.contains(last) {
            lemma_insert_sorted_u64_sorted(prev, last);
            lemma_insert_sorted_u64_contains(prev, last);
        }
        let res = spec_eligible_accounts(active, seen_by);
        assert forall|a: u64|
            #![trigger res.contains(a)]
            #![trigger spec_eligible_account(active, seen_by, a)]
            res.contains(a) <==> spec_eligible_account(active, seen_by, a) by {
            if seen_by.contains(last) {
                assert(res == spec_insert_sorted_u64(prev, last));
                assert(spec_insert_sorted_u64(prev, last).contains(a) <==> (prev.contains(a) || a
                    == last));
            } else {
                assert(res == prev);
            }
            if a == last {
                assert(active[active.len() - 1] == last);
                assert(active.contains(a));
                if !seen_by.contains(last) {
                    assert(!spec_eligible_account(rest, seen_by, a));
                    assert(!spec_eligible_accounts(rest, seen_by).contains(a));
                }
            } else {
                assert(active.contains(a) <==> rest.contains(a)) by {
                    if active.contains(a) {
                        let i = choose|i: int| 0 <= i < active.len() && active[i] == a;
                        assert(i < active.len() - 1);
                        assert(rest[i] == a);
                    }
                    if rest.contains(a) {
                        let i = choose|i: int| 0 <= i < rest.len() && rest[i] == a;
                        assert(active[i] == a);
                    }
                }
                assert(spec_eligible_account(active, seen_by, a) <==> spec_eligible_account(
                    rest,
                    seen_by,
                    a,
                ));
                assert(spec_eligible_accounts(rest, seen_by).contains(a) <==> spec_eligible_account(
                    rest,
                    seen_by,
                    a,
                ));
            }
        }
    }
}

/// `spec_insert_sorted_node_ref` preserves all elements of `s` and adds `x`.
proof fn lemma_insert_sorted_node_ref_contains(s: Seq<NodeRef>, x: NodeRef)
    ensures
        spec_insert_sorted_node_ref(s, x).contains(x),
        forall|v: NodeRef|
            #![trigger spec_insert_sorted_node_ref(s, x).contains(v)]
            #![trigger s.contains(v)]
            spec_insert_sorted_node_ref(s, x).contains(v) <==> (s.contains(v) || v == x),
    decreases s.len(),
{
    let res = spec_insert_sorted_node_ref(s, x);
    if s.len() == 0 {
        assert(res[0] == x);
    } else if spec_node_ref_lt(x, s[0]) {
        assert(res =~= seq![x] + s);
        assert(res[0] == x);
        assert forall|v: NodeRef|
            #![trigger res.contains(v)]
            #![trigger s.contains(v)]
            res.contains(v) <==> (s.contains(v) || v == x) by {
            if res.contains(v) {
                let idx = choose|idx: int| 0 <= idx < res.len() && res[idx] == v;
                if idx == 0 {
                    assert(v == x);
                } else {
                    assert(s[idx - 1] == v);
                }
            }
            if v == x {
                assert(res[0] == v);
            } else if s.contains(v) {
                let idx = choose|idx: int| 0 <= idx < s.len() && s[idx] == v;
                assert(res[idx + 1] == v);
            }
        }
    } else if x == s[0] {
        assert(res == s);
        assert(s[0] == x);
    } else {
        let tail = s.skip(1);
        lemma_insert_sorted_node_ref_contains(tail, x);
        let ins = spec_insert_sorted_node_ref(tail, x);
        assert(res =~= seq![s[0]] + ins);
        let kx = choose|k: int| 0 <= k < ins.len() && ins[k] == x;
        assert(res[kx + 1] == x);
        assert forall|v: NodeRef|
            #![trigger res.contains(v)]
            #![trigger s.contains(v)]
            res.contains(v) <==> (s.contains(v) || v == x) by {
            if res.contains(v) {
                let idx = choose|idx: int| 0 <= idx < res.len() && res[idx] == v;
                if idx == 0 {
                    assert(s[0] == v);
                } else {
                    assert(ins[idx - 1] == v);
                    assert(spec_insert_sorted_node_ref(tail, x).contains(v));
                    if tail.contains(v) {
                        let k = choose|k: int| 0 <= k < tail.len() && tail[k] == v;
                        assert(s[k + 1] == v);
                    }
                }
            }
            if v == x {
                assert(res[kx + 1] == x);
            } else if s.contains(v) {
                let idx = choose|idx: int| 0 <= idx < s.len() && s[idx] == v;
                if idx == 0 {
                    assert(res[0] == v);
                } else {
                    assert(tail[idx - 1] == v);
                    assert(tail.contains(v));
                    assert(spec_insert_sorted_node_ref(tail, x).contains(v));
                    let k = choose|k: int| 0 <= k < ins.len() && ins[k] == v;
                    assert(res[k + 1] == v);
                }
            }
        }
    }
}

/// `spec_insert_sorted_node_ref` preserves strict ascending order.
proof fn lemma_insert_sorted_node_ref_sorted(s: Seq<NodeRef>, x: NodeRef)
    requires
        spec_strictly_ascending_node_refs(s),
    ensures
        spec_strictly_ascending_node_refs(spec_insert_sorted_node_ref(s, x)),
    decreases s.len(),
{
    let res = spec_insert_sorted_node_ref(s, x);
    if s.len() == 0 {
        assert(res =~= seq![x]);
    } else if spec_node_ref_lt(x, s[0]) {
        assert(res =~= seq![x] + s);
        assert forall|i: int, j: int|
            #![trigger res[i], res[j]]
            0 <= i < j < res.len() implies spec_node_ref_lt(res[i], res[j]) by {
            if i == 0 {
                if j == 1 {
                    assert(res[1] == s[0]);
                } else {
                    assert(spec_node_ref_lt(s[0], s[j - 1]));
                    assert(res[j] == s[j - 1]);
                }
            } else {
                assert(res[i] == s[i - 1]);
                assert(res[j] == s[j - 1]);
            }
        }
    } else if x == s[0] {
        assert(res == s);
    } else {
        assert(spec_node_ref_lt(s[0], x));
        let tail = s.skip(1);
        assert forall|i: int, j: int|
            #![trigger tail[i], tail[j]]
            0 <= i < j < tail.len() implies spec_node_ref_lt(tail[i], tail[j]) by {
            assert(tail[i] == s[i + 1]);
            assert(tail[j] == s[j + 1]);
        }
        lemma_insert_sorted_node_ref_sorted(tail, x);
        lemma_insert_sorted_node_ref_contains(tail, x);
        let ins = spec_insert_sorted_node_ref(tail, x);
        assert(res =~= seq![s[0]] + ins);
        assert forall|i: int, j: int|
            #![trigger res[i], res[j]]
            0 <= i < j < res.len() implies spec_node_ref_lt(res[i], res[j]) by {
            if i == 0 {
                let elem = ins[j - 1];
                assert(res[j] == elem);
                assert(spec_insert_sorted_node_ref(tail, x).contains(elem));
                if elem == x {
                    assert(spec_node_ref_lt(s[0], x));
                } else {
                    assert(tail.contains(elem));
                    let k = choose|k: int| 0 <= k < tail.len() && tail[k] == elem;
                    assert(tail[k] == s[k + 1]);
                    assert(spec_node_ref_lt(s[0], s[k + 1]));
                }
            } else {
                assert(res[i] == ins[i - 1]);
                assert(res[j] == ins[j - 1]);
            }
        }
    }
}

/// Prefix soundness for `spec_canonical_hull_prefix`.
proof fn lemma_canonical_hull_prefix_sound(graph: NetworkGraphModel, space_id: u64, n: int)
    requires
        0 <= n <= graph.nodes.len(),
    ensures
        spec_strictly_ascending_node_refs(spec_canonical_hull_prefix(graph, space_id, n)),
        forall|m: NodeRef|
            #![trigger spec_canonical_hull_prefix(graph, space_id, n).contains(m)]
            #![trigger spec_in_canonical_hull(graph, space_id, m)]
            spec_canonical_hull_prefix(graph, space_id, n).contains(m) <==> (spec_in_canonical_hull(
                graph,
                space_id,
                m,
            ) && exists|i: int|
                0 <= i < n && (#[trigger] graph.nodes[i]).kind == m.kind && graph.nodes[i].id
                    == m.id),
    decreases n,
{
    if n == 0 {
    } else {
        lemma_canonical_hull_prefix_sound(graph, space_id, n - 1);
        let prev = spec_canonical_hull_prefix(graph, space_id, n - 1);
        let node = graph.nodes[n - 1];
        let r = NodeRef { kind: node.kind, id: node.id };
        if spec_in_canonical_hull(graph, space_id, r) {
            lemma_insert_sorted_node_ref_sorted(prev, r);
            lemma_insert_sorted_node_ref_contains(prev, r);
        }
        let res = spec_canonical_hull_prefix(graph, space_id, n);
        assert forall|m: NodeRef|
            #![trigger res.contains(m)]
            #![trigger spec_in_canonical_hull(graph, space_id, m)]
            res.contains(m) <==> (spec_in_canonical_hull(graph, space_id, m) && exists|i: int|
                0 <= i < n && (#[trigger] graph.nodes[i]).kind == m.kind && graph.nodes[i].id
                    == m.id) by {
            if spec_in_canonical_hull(graph, space_id, r) {
                assert(res == spec_insert_sorted_node_ref(prev, r));
                assert(spec_insert_sorted_node_ref(prev, r).contains(m) <==> (prev.contains(m) || m
                    == r));
            } else {
                assert(res == prev);
            }
            if res.contains(m) {
                if prev.contains(m) {
                    assert(spec_canonical_hull_prefix(graph, space_id, n - 1).contains(m));
                    let i = choose|i: int|
                        0 <= i < n - 1 && (#[trigger] graph.nodes[i]).kind == m.kind
                            && graph.nodes[i].id == m.id;
                    assert(0 <= i < n);
                } else {
                    assert(m == r);
                    assert(spec_in_canonical_hull(graph, space_id, r));
                    assert(graph.nodes[n - 1].kind == m.kind && graph.nodes[n - 1].id == m.id);
                }
            }
            if spec_in_canonical_hull(graph, space_id, m) && (exists|i: int|
                0 <= i < n && (#[trigger] graph.nodes[i]).kind == m.kind && graph.nodes[i].id
                    == m.id) {
                let i = choose|i: int|
                    0 <= i < n && (#[trigger] graph.nodes[i]).kind == m.kind && graph.nodes[i].id
                        == m.id;
                if i < n - 1 {
                    assert(spec_canonical_hull_prefix(graph, space_id, n - 1).contains(m));
                    assert(prev.contains(m));
                } else {
                    assert(i == n - 1);
                    assert(m == r);
                    assert(spec_in_canonical_hull(graph, space_id, r));
                }
            }
        }
    }
}

/// NM-11. `spec_canonical_hull` is strictly ascending and equals `spec_in_canonical_hull`.
pub proof fn lemma_nm11_canonical_hull_sound(graph: NetworkGraphModel, space_id: u64)
    ensures
        spec_strictly_ascending_node_refs(spec_canonical_hull(graph, space_id)),
        spec_canonical_hull(graph, space_id).len() == 0 <==> !spec_has_node(
            graph.nodes,
            NodeKind::Space,
            space_id,
        ),
        forall|m: NodeRef|
            #![trigger spec_canonical_hull(graph, space_id).contains(m)]
            #![trigger spec_in_canonical_hull(graph, space_id, m)]
            spec_canonical_hull(graph, space_id).contains(m) <==> spec_in_canonical_hull(
                graph,
                space_id,
                m,
            ),
{
    if spec_has_node(graph.nodes, NodeKind::Space, space_id) {
        lemma_canonical_hull_prefix_sound(graph, space_id, graph.nodes.len() as int);
        let hull = spec_canonical_hull(graph, space_id);
        let self_ref = NodeRef { kind: NodeKind::Space, id: space_id };
        assert(spec_in_canonical_hull(graph, space_id, self_ref));
        assert(hull.contains(self_ref));
        assert(hull.len() > 0);
    }
}

/// Bounds on `spec_pow2` and `spec_bit_len`.
proof fn lemma_pow2_bounds(x: nat)
    requires
        x > 0,
    ensures
        spec_bit_len(x) >= 1,
        spec_pow2((spec_bit_len(x) - 1) as nat) >= 1,
        spec_pow2((spec_bit_len(x) - 1) as nat) <= x,
        x < 2 * spec_pow2((spec_bit_len(x) - 1) as nat),
    decreases x,
{
    if x == 1 {
        assert(spec_bit_len(1) == 1);
        assert(spec_pow2(0) == 1);
    } else {
        lemma_pow2_bounds(x / 2);
        let k = (spec_bit_len(x / 2) - 1) as nat;
        assert(spec_bit_len(x) == 1 + spec_bit_len(x / 2));
        assert((spec_bit_len(x) - 1) as nat == k + 1);
        assert(spec_pow2(k + 1) == 2 * spec_pow2(k));
    }
}

/// `spec_bit_len` is monotone non-decreasing.
proof fn lemma_bit_len_monotone(a: nat, b: nat)
    requires
        a <= b,
    ensures
        spec_bit_len(a) <= spec_bit_len(b),
    decreases b,
{
    if a == 0 {
    } else {
        lemma_bit_len_monotone(a / 2, b / 2);
    }
}

/// `spec_bit_len` of any `u64` is at most 64.
proof fn lemma_bit_len_u64_bound(x: nat, k: nat)
    requires
        x < spec_pow2(k),
    ensures
        spec_bit_len(x) <= k,
    decreases k,
{
    if x == 0 {
    } else {
        assert(k > 0);
        assert(spec_pow2(k) == 2 * spec_pow2((k - 1) as nat));
        lemma_bit_len_u64_bound(x / 2, (k - 1) as nat);
    }
}

/// `spec_log_units` bounds and monotonicity.
proof fn lemma_log_units_monotone(a: nat, b: nat)
    requires
        a <= b,
    ensures
        spec_log_units(a) <= spec_log_units(b),
        a > 0 ==> spec_log_units(a) >= 16,
        b <= u64::MAX ==> spec_log_units(b) <= 1039,
{
    if b > 0 {
        lemma_pow2_bounds(b);
        let bl_b = spec_bit_len(b);
        let p_b = spec_pow2((bl_b - 1) as nat);
        assert((((b - p_b) as nat) * 16) / p_b <= 15) by (nonlinear_arith)
            requires
                p_b >= 1,
                p_b <= b,
                b < 2 * p_b,
        {}
        if b <= u64::MAX {
            assert(spec_pow2(64) == 0x1_0000_0000_0000_0000nat) by (compute_only);
            lemma_bit_len_u64_bound(b, 64);
            assert(bl_b <= 64);
            assert(spec_log_units(b) <= 16 * 64 + 15);
        }
    }
    if a == 0 {
    } else {
        lemma_pow2_bounds(a);
        lemma_pow2_bounds(b);
        lemma_bit_len_monotone(a, b);
        let bl_a = spec_bit_len(a);
        let bl_b = spec_bit_len(b);
        let p_a = spec_pow2((bl_a - 1) as nat);
        let p_b = spec_pow2((bl_b - 1) as nat);
        if bl_a == bl_b {
            assert(p_a == p_b);
            lemma_div_is_ordered(
                (((a - p_a) as nat) * 16) as int,
                (((b - p_a) as nat) * 16) as int,
                p_a as int,
            );
        } else {
            assert(bl_a + 1 <= bl_b);
            assert((((a - p_a) as nat) * 16) / p_a <= 15) by (nonlinear_arith)
                requires
                    p_a >= 1,
                    p_a <= a,
                    a < 2 * p_a,
            {}
            assert(spec_log_units(a) <= 16 * bl_a + 15);
            assert(16 * bl_a + 16 <= 16 * bl_b);
        }
    }
}

/// NM-5. Declarative characterization of `spec_room_max_members`,
/// `spec_room_max_msgs`, and `spec_room_max_span_days`.
pub proof fn lemma_nm5_room_max_is_maximum(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    room: u64,
)
    ensures
        forall|k: int|
            0 <= k < rooms.len() && spec_is_active_account(accounts, (#[trigger] rooms[k]).account)
                && rooms[k].room == room ==> rooms[k].members <= spec_room_max_members(
                accounts,
                rooms,
                room,
            ) && rooms[k].msgs_in_window <= spec_room_max_msgs(accounts, rooms, room)
                && rooms[k].observed_span_days <= spec_room_max_span_days(accounts, rooms, room),
        spec_active_room(accounts, rooms, room) ==> (exists|k: int|
            0 <= k < rooms.len() && spec_is_active_account(accounts, (#[trigger] rooms[k]).account)
                && rooms[k].room == room && rooms[k].members == spec_room_max_members(
                accounts,
                rooms,
                room,
            )),
        spec_active_room(accounts, rooms, room) ==> (exists|k: int|
            0 <= k < rooms.len() && spec_is_active_account(accounts, (#[trigger] rooms[k]).account)
                && rooms[k].room == room && rooms[k].msgs_in_window == spec_room_max_msgs(
                accounts,
                rooms,
                room,
            )),
        spec_active_room(accounts, rooms, room) ==> (exists|k: int|
            0 <= k < rooms.len() && spec_is_active_account(accounts, (#[trigger] rooms[k]).account)
                && rooms[k].room == room && rooms[k].observed_span_days == spec_room_max_span_days(
                accounts,
                rooms,
                room,
            )),
    decreases rooms.len(),
{
    if rooms.len() == 0 {
    } else {
        let rest = rooms.drop_last();
        lemma_nm5_room_max_is_maximum(accounts, rest, room);
        let last = rooms.last();
        let last_idx = rooms.len() - 1;
        assert(rooms[last_idx] == last);
        assert forall|k: int|
            0 <= k < rooms.len() && spec_is_active_account(accounts, (#[trigger] rooms[k]).account)
                && rooms[k].room == room implies rooms[k].members <= spec_room_max_members(
            accounts,
            rooms,
            room,
        ) && rooms[k].msgs_in_window <= spec_room_max_msgs(accounts, rooms, room)
            && rooms[k].observed_span_days <= spec_room_max_span_days(accounts, rooms, room) by {
            if k < last_idx {
                assert(rest[k] == rooms[k]);
            }
        }
        if spec_active_room(accounts, rooms, room) {
            if spec_is_active_account(accounts, last.account) && last.room == room {
                if last.members > spec_room_max_members(accounts, rest, room) || !spec_active_room(
                    accounts,
                    rest,
                    room,
                ) {
                    if !spec_active_room(accounts, rest, room) {
                        assert(spec_room_max_members(accounts, rest, room) == 0) by {
                            lemma_inactive_room_max_zero(accounts, rest, room);
                        }
                    }
                    assert(rooms[last_idx].members == spec_room_max_members(accounts, rooms, room));
                } else {
                    let k = choose|k: int|
                        0 <= k < rest.len() && spec_is_active_account(
                            accounts,
                            (#[trigger] rest[k]).account,
                        ) && rest[k].room == room && rest[k].members == spec_room_max_members(
                            accounts,
                            rest,
                            room,
                        );
                    assert(rooms[k] == rest[k]);
                }
                if last.msgs_in_window > spec_room_max_msgs(accounts, rest, room)
                    || !spec_active_room(accounts, rest, room) {
                    if !spec_active_room(accounts, rest, room) {
                        assert(spec_room_max_msgs(accounts, rest, room) == 0) by {
                            lemma_inactive_room_max_zero(accounts, rest, room);
                        }
                    }
                    assert(rooms[last_idx].msgs_in_window == spec_room_max_msgs(
                        accounts,
                        rooms,
                        room,
                    ));
                } else {
                    let k = choose|k: int|
                        0 <= k < rest.len() && spec_is_active_account(
                            accounts,
                            (#[trigger] rest[k]).account,
                        ) && rest[k].room == room && rest[k].msgs_in_window == spec_room_max_msgs(
                            accounts,
                            rest,
                            room,
                        );
                    assert(rooms[k] == rest[k]);
                }
                if last.observed_span_days > spec_room_max_span_days(accounts, rest, room)
                    || !spec_active_room(accounts, rest, room) {
                    if !spec_active_room(accounts, rest, room) {
                        assert(spec_room_max_span_days(accounts, rest, room) == 0) by {
                            lemma_inactive_room_max_zero(accounts, rest, room);
                        }
                    }
                    assert(rooms[last_idx].observed_span_days == spec_room_max_span_days(
                        accounts,
                        rooms,
                        room,
                    ));
                } else {
                    let k = choose|k: int|
                        0 <= k < rest.len() && spec_is_active_account(
                            accounts,
                            (#[trigger] rest[k]).account,
                        ) && rest[k].room == room && rest[k].observed_span_days
                            == spec_room_max_span_days(accounts, rest, room);
                    assert(rooms[k] == rest[k]);
                }
            } else {
                let w = choose|w: int|
                    0 <= w < rooms.len() && spec_is_active_account(
                        accounts,
                        (#[trigger] rooms[w]).account,
                    ) && rooms[w].room == room;
                assert(w < last_idx);
                assert(rest[w] == rooms[w]);
                assert(spec_active_room(accounts, rest, room));
                let km = choose|k: int|
                    0 <= k < rest.len() && spec_is_active_account(
                        accounts,
                        (#[trigger] rest[k]).account,
                    ) && rest[k].room == room && rest[k].members == spec_room_max_members(
                        accounts,
                        rest,
                        room,
                    );
                assert(rooms[km] == rest[km]);
                let ka = choose|k: int|
                    0 <= k < rest.len() && spec_is_active_account(
                        accounts,
                        (#[trigger] rest[k]).account,
                    ) && rest[k].room == room && rest[k].msgs_in_window == spec_room_max_msgs(
                        accounts,
                        rest,
                        room,
                    );
                assert(rooms[ka] == rest[ka]);
                let ks = choose|k: int|
                    0 <= k < rest.len() && spec_is_active_account(
                        accounts,
                        (#[trigger] rest[k]).account,
                    ) && rest[k].room == room && rest[k].observed_span_days
                        == spec_room_max_span_days(accounts, rest, room);
                assert(rooms[ks] == rest[ks]);
            }
        }
    }
}

/// Helper: an inactive room has `0` max members, `0` max messages, and `0` max span days.
proof fn lemma_inactive_room_max_zero(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    room: u64,
)
    requires
        !spec_active_room(accounts, rooms, room),
    ensures
        spec_room_max_members(accounts, rooms, room) == 0,
        spec_room_max_msgs(accounts, rooms, room) == 0,
        spec_room_max_span_days(accounts, rooms, room) == 0,
    decreases rooms.len(),
{
    if rooms.len() > 0 {
        let rest = rooms.drop_last();
        assert(!spec_active_room(accounts, rest, room)) by {
            if spec_active_room(accounts, rest, room) {
                let i = choose|i: int|
                    0 <= i < rest.len() && spec_is_active_account(
                        accounts,
                        (#[trigger] rest[i]).account,
                    ) && rest[i].room == room;
                assert(rooms[i] == rest[i]);
            }
        }
        lemma_inactive_room_max_zero(accounts, rest, room);
        let last_idx = rooms.len() - 1;
        assert(rooms[last_idx] == rooms.last());
    }
}

/// Every `people[k].person` belongs to `spec_people_ids_set(people)`.
proof fn lemma_people_ids_set_members(people: Seq<PersonObs>)
    ensures
        spec_people_ids_set(people).finite(),
        forall|k: int|
            0 <= k < people.len() ==> spec_people_ids_set(people).contains(
                (#[trigger] people[k]).person,
            ),
{
    let ids = Seq::new(people.len(), |k: int| people[k].person);
    ids.to_set_ensures();
    assert forall|k: int| 0 <= k < people.len() implies spec_people_ids_set(people).contains(
        (#[trigger] people[k]).person,
    ) by {
        assert(ids[k] == people[k].person);
        assert(ids.contains(people[k].person));
    }
}

/// Every room ID in `rooms` belongs to `spec_room_ids_set(rooms)`, which is finite.
proof fn lemma_room_ids_set_members(rooms: Seq<RoomObsModel>)
    ensures
        spec_room_ids_set(rooms).finite(),
        forall|k: int|
            0 <= k < rooms.len() ==> spec_room_ids_set(rooms).contains((#[trigger] rooms[k]).room),
{
    let ids = Seq::new(rooms.len(), |k: int| rooms[k].room);
    ids.to_set_ensures();
    assert forall|k: int| 0 <= k < rooms.len() implies spec_room_ids_set(rooms).contains(
        (#[trigger] rooms[k]).room,
    ) by {
        assert(ids[k] == rooms[k].room);
        assert(ids.contains(rooms[k].room));
    }
}

/// Sum of the messages of `person` over the rooms `rs`.
spec fn spec_rooms_sum(
    accounts: Seq<AccountObs>,
    rm: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    person: u64,
    rs: Seq<u64>,
) -> nat
    decreases rs.len(),
{
    if rs.len() == 0 {
        0
    } else {
        spec_rooms_sum(accounts, rm, people, person, rs.drop_last()) + spec_person_room_msgs(
            accounts,
            rm,
            people,
            person,
            rs.last(),
        ) as nat
    }
}

/// Taking one room out of `rs` takes its messages out of the sum.
proof fn lemma_rooms_sum_remove(
    accounts: Seq<AccountObs>,
    rm: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    person: u64,
    rs: Seq<u64>,
    i: int,
)
    requires
        0 <= i < rs.len(),
    ensures
        spec_rooms_sum(accounts, rm, people, person, rs) == spec_rooms_sum(
            accounts,
            rm,
            people,
            person,
            rs.remove(i),
        ) + spec_person_room_msgs(accounts, rm, people, person, rs[i]),
    decreases rs.len(),
{
    let rest = rs.drop_last();
    if i == rs.len() - 1 {
        assert(rs.remove(i) =~= rest);
    } else {
        lemma_rooms_sum_remove(accounts, rm, people, person, rest, i);
        assert(rs.remove(i).drop_last() =~= rest.remove(i));
        assert(rs.remove(i).last() == rs.last());
    }
}

/// The sum depends on which rooms there are alone, not on their order.
proof fn lemma_rooms_sum_same_rooms(
    accounts: Seq<AccountObs>,
    rm: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    person: u64,
    a: Seq<u64>,
    b: Seq<u64>,
)
    requires
        a.no_duplicates(),
        b.no_duplicates(),
        forall|r: u64|
            #![trigger a.contains(r)]
            #![trigger b.contains(r)]
            a.contains(r) <==> b.contains(r),
    ensures
        spec_rooms_sum(accounts, rm, people, person, a) == spec_rooms_sum(
            accounts,
            rm,
            people,
            person,
            b,
        ),
    decreases a.len(),
{
    if a.len() == 0 {
        if b.len() > 0 {
            assert(b.contains(b[0]));
            assert(a.contains(b[0]));
        }
    } else {
        let x = a.last();
        let rest = a.drop_last();
        assert(a[a.len() - 1] == x);
        assert(a.contains(x));
        assert(b.contains(x));
        let i = choose|i: int| 0 <= i < b.len() && b[i] == x;
        let br = b.remove(i);
        lemma_rooms_sum_remove(accounts, rm, people, person, b, i);
        assert(br.no_duplicates());
        assert forall|r: u64|
            #![trigger rest.contains(r)]
            #![trigger br.contains(r)]
            rest.contains(r) <==> br.contains(r) by {
            if rest.contains(r) {
                let k = choose|k: int| 0 <= k < rest.len() && rest[k] == r;
                assert(a[k] == r);
                assert(a.contains(r));
                assert(b.contains(r));
                let t = choose|t: int| 0 <= t < b.len() && b[t] == r;
                assert(t != i);
                if t < i {
                    assert(br[t] == r);
                } else {
                    assert(br[t - 1] == r);
                }
            }
            if br.contains(r) {
                let t = choose|t: int| 0 <= t < br.len() && br[t] == r;
                let tb = if t < i {
                    t
                } else {
                    t + 1
                };
                assert(b[tb] == r);
                assert(b.contains(r));
                assert(a.contains(r));
                let k = choose|k: int| 0 <= k < a.len() && a[k] == r;
                assert(k != a.len() - 1);
                assert(rest[k] == r);
            }
        }
        lemma_rooms_sum_same_rooms(accounts, rm, people, person, rest, br);
    }
}

/// The candidate rooms of `person` that the first `n` entries name, in the
/// order in which they are first named.
spec fn spec_first_cand_rooms(
    accounts: Seq<AccountObs>,
    rm: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    person: u64,
    n: int,
) -> Seq<u64>
    decreases n,
{
    if n <= 0 || n > people.len() {
        Seq::empty()
    } else {
        let prev = spec_first_cand_rooms(accounts, rm, people, filter, person, n - 1);
        let room = people[n - 1].room;
        if spec_first_of_room(people, n - 1) && spec_cand_person_edge(
            accounts,
            rm,
            people,
            filter,
            person,
            room,
        ) {
            prev.push(room)
        } else {
            prev
        }
    }
}

/// `spec_first_cand_rooms` names each candidate room of `people[..n]` once, and
/// `spec_cand_person_total_prefix` sums over it.
proof fn lemma_first_cand_rooms_props(
    accounts: Seq<AccountObs>,
    rm: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    person: u64,
    n: int,
)
    requires
        0 <= n <= people.len(),
    ensures
        spec_first_cand_rooms(accounts, rm, people, filter, person, n).no_duplicates(),
        forall|r: u64| #[trigger]
            spec_first_cand_rooms(accounts, rm, people, filter, person, n).contains(r) <==> (
            spec_cand_person_edge(accounts, rm, people, filter, person, r) && exists|k: int|
                0 <= k < n && (#[trigger] people[k]).room == r),
        spec_cand_person_total_prefix(accounts, rm, people, filter, person, n) == spec_rooms_sum(
            accounts,
            rm,
            people,
            person,
            spec_first_cand_rooms(accounts, rm, people, filter, person, n),
        ),
    decreases n,
{
    if n > 0 {
        lemma_first_cand_rooms_props(accounts, rm, people, filter, person, n - 1);
        let prev = spec_first_cand_rooms(accounts, rm, people, filter, person, n - 1);
        let cur = spec_first_cand_rooms(accounts, rm, people, filter, person, n);
        let room = people[n - 1].room;
        let named = spec_first_of_room(people, n - 1);
        if named && spec_cand_person_edge(accounts, rm, people, filter, person, room) {
            assert(!prev.contains(room));
            assert(cur.drop_last() =~= prev);
        }
        assert forall|r: u64| #[trigger]
            cur.contains(r) <==> (spec_cand_person_edge(accounts, rm, people, filter, person, r)
                && exists|k: int| 0 <= k < n && (#[trigger] people[k]).room == r) by {
            if cur.contains(r) {
                let t = choose|t: int| 0 <= t < cur.len() && cur[t] == r;
                if t < prev.len() {
                    assert(prev[t] == r);
                    assert(prev.contains(r));
                } else {
                    assert(people[n - 1].room == r);
                }
            }
            if spec_cand_person_edge(accounts, rm, people, filter, person, r) && exists|k: int|
                0 <= k < n && (#[trigger] people[k]).room == r {
                if exists|k: int| 0 <= k < n - 1 && (#[trigger] people[k]).room == r {
                    assert(prev.contains(r));
                    let t = choose|t: int| 0 <= t < prev.len() && prev[t] == r;
                    assert(cur[t] == r);
                } else {
                    assert(r == room);
                    assert(cur[prev.len() as int] == r);
                }
            }
        }
    }
}

/// `spec_cand_person_total` is the sum over any list that names each candidate
/// room of `person` once.
proof fn lemma_cand_person_total_over(
    accounts: Seq<AccountObs>,
    rm: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    person: u64,
    rs: Seq<u64>,
)
    requires
        rs.no_duplicates(),
        forall|r: u64| #[trigger]
            rs.contains(r) <==> spec_cand_person_edge(accounts, rm, people, filter, person, r),
    ensures
        spec_cand_person_total(accounts, rm, people, filter, person) == spec_rooms_sum(
            accounts,
            rm,
            people,
            person,
            rs,
        ),
        spec_cand_person_msgs(accounts, rm, people, filter, person) == spec_saturated(
            spec_rooms_sum(accounts, rm, people, person, rs),
        ),
{
    let n = people.len() as int;
    lemma_first_cand_rooms_props(accounts, rm, people, filter, person, n);
    let first = spec_first_cand_rooms(accounts, rm, people, filter, person, n);
    assert forall|r: u64|
        #![trigger first.contains(r)]
        #![trigger rs.contains(r)]
        first.contains(r) <==> rs.contains(r) by {
        if spec_cand_person_edge(accounts, rm, people, filter, person, r) {
            let k = choose|k: int|
                0 <= k < people.len() && spec_account_observes_room(
                    accounts,
                    rm,
                    (#[trigger] people[k]).account,
                    r,
                ) && people[k].person == person && people[k].room == r;
            assert(people[k].room == r);
        }
    }
    lemma_rooms_sum_same_rooms(accounts, rm, people, person, first, rs);
}

/// A candidate edge names a room that is in `spec_person_cand_rooms`.
proof fn lemma_cand_rooms_members(
    accounts: Seq<AccountObs>,
    rm: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    person: u64,
)
    ensures
        forall|r: u64| #[trigger]
            spec_person_cand_rooms(accounts, rm, people, filter, person).contains(r)
                <==> spec_cand_person_edge(accounts, rm, people, filter, person, r),
{
    lemma_room_ids_set_members(rm);
    assert forall|r: u64|
        spec_cand_person_edge(
            accounts,
            rm,
            people,
            filter,
            person,
            r,
        ) implies #[trigger] spec_person_cand_rooms(accounts, rm, people, filter, person).contains(
        r,
    ) by {
        let k = choose|k: int|
            0 <= k < people.len() && spec_account_observes_room(
                accounts,
                rm,
                (#[trigger] people[k]).account,
                r,
            ) && people[k].person == person && people[k].room == r;
        let a = people[k].account;
        assert(spec_account_observes_room(accounts, rm, a, r));
        let kr = choose|kr: int|
            0 <= kr < rm.len() && (#[trigger] rm[kr]).account == a && rm[kr].room == r;
        assert(spec_room_ids_set(rm).contains(rm[kr].room));
    }
}

/// Values helper: whoever is in one room alone has the messages of that room.
proof fn lemma_cand_person_msgs_one(
    accounts: Seq<AccountObs>,
    rm: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    person: u64,
    r1: u64,
)
    requires
        spec_person_cand_rooms(accounts, rm, people, filter, person) == Set::empty().insert(r1),
    ensures
        spec_cand_person_msgs(accounts, rm, people, filter, person) == spec_person_room_msgs(
            accounts,
            rm,
            people,
            person,
            r1,
        ),
{
    let rs = seq![r1];
    lemma_cand_rooms_members(accounts, rm, people, filter, person);
    assert forall|r: u64| #[trigger]
        rs.contains(r) <==> spec_cand_person_edge(accounts, rm, people, filter, person, r) by {
        assert(rs[0] == r1);
        assert(spec_person_cand_rooms(accounts, rm, people, filter, person).contains(r) <==> r
            == r1);
    }
    lemma_cand_person_total_over(accounts, rm, people, filter, person, rs);
    assert(rs.drop_last() =~= Seq::empty());
    assert(spec_rooms_sum(accounts, rm, people, person, Seq::empty()) == 0);
}

/// Values helper: whoever is in two rooms has the messages of both.
proof fn lemma_cand_person_msgs_two(
    accounts: Seq<AccountObs>,
    rm: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    person: u64,
    r1: u64,
    r2: u64,
)
    requires
        r1 != r2,
        spec_person_cand_rooms(accounts, rm, people, filter, person) == Set::empty().insert(
            r1,
        ).insert(r2),
    ensures
        spec_cand_person_msgs(accounts, rm, people, filter, person) == spec_saturated(
            spec_person_room_msgs(accounts, rm, people, person, r1) as nat + spec_person_room_msgs(
                accounts,
                rm,
                people,
                person,
                r2,
            ) as nat,
        ),
{
    let rs = seq![r1, r2];
    lemma_cand_rooms_members(accounts, rm, people, filter, person);
    assert forall|r: u64| #[trigger]
        rs.contains(r) <==> spec_cand_person_edge(accounts, rm, people, filter, person, r) by {
        assert(rs[0] == r1 && rs[1] == r2);
        assert(spec_person_cand_rooms(accounts, rm, people, filter, person).contains(r) <==> (r
            == r1 || r == r2));
    }
    lemma_cand_person_total_over(accounts, rm, people, filter, person, rs);
    assert(rs.drop_last() =~= seq![r1]);
    assert(seq![r1].drop_last() =~= Seq::empty());
    assert(spec_rooms_sum(accounts, rm, people, person, Seq::empty()) == 0);
    assert(spec_rooms_sum(accounts, rm, people, person, seq![r1]) == spec_person_room_msgs(
        accounts,
        rm,
        people,
        person,
        r1,
    ));
}

/// Rooms of the `Person` edges of `person`, in the order of `edges`.
spec fn spec_person_edge_rooms(edges: Seq<MemberEdge>, person: u64) -> Seq<u64>
    decreases edges.len(),
{
    if edges.len() == 0 {
        Seq::empty()
    } else {
        let rest = spec_person_edge_rooms(edges.drop_last(), person);
        let last = edges.last();
        if last.member_kind == NodeKind::Person && last.member == person {
            rest.push(last.room)
        } else {
            rest
        }
    }
}

/// In sorted `edges`, `spec_person_edge_rooms` names each room of `person` once,
/// and `spec_person_edges_total` sums over it.
proof fn lemma_person_edge_rooms_props(
    accounts: Seq<AccountObs>,
    rm: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    edges: Seq<MemberEdge>,
    person: u64,
)
    requires
        spec_member_edges_sorted(edges),
        forall|i: int|
            0 <= i < edges.len() && (#[trigger] edges[i]).member_kind == NodeKind::Person
                ==> edges[i].msgs_in_window == spec_person_room_msgs(
                accounts,
                rm,
                people,
                edges[i].member,
                edges[i].room,
            ),
    ensures
        spec_person_edge_rooms(edges, person).no_duplicates(),
        forall|r: u64| #[trigger]
            spec_person_edge_rooms(edges, person).contains(r) <==> exists|i: int|
                0 <= i < edges.len() && (#[trigger] edges[i]).member_kind == NodeKind::Person
                    && edges[i].member == person && edges[i].room == r,
        spec_person_edges_total(edges, person) == spec_rooms_sum(
            accounts,
            rm,
            people,
            person,
            spec_person_edge_rooms(edges, person),
        ),
    decreases edges.len(),
{
    if edges.len() > 0 {
        let rest = edges.drop_last();
        let last_idx = edges.len() - 1;
        assert forall|i: int, j: int|
            #![trigger rest[i], rest[j]]
            0 <= i < j < rest.len() implies spec_member_edge_lt(rest[i], rest[j]) by {
            assert(rest[i] == edges[i]);
            assert(rest[j] == edges[j]);
        }
        assert forall|i: int|
            0 <= i < rest.len() && (#[trigger] rest[i]).member_kind
                == NodeKind::Person implies rest[i].msgs_in_window == spec_person_room_msgs(
            accounts,
            rm,
            people,
            rest[i].member,
            rest[i].room,
        ) by {
            assert(rest[i] == edges[i]);
        }
        lemma_person_edge_rooms_props(accounts, rm, people, rest, person);
        let prev = spec_person_edge_rooms(rest, person);
        let cur = spec_person_edge_rooms(edges, person);
        let last = edges.last();
        assert(edges[last_idx] == last);
        if last.member_kind == NodeKind::Person && last.member == person {
            assert(!prev.contains(last.room)) by {
                if prev.contains(last.room) {
                    let k = choose|k: int|
                        0 <= k < rest.len() && (#[trigger] rest[k]).member_kind == NodeKind::Person
                            && rest[k].member == person && rest[k].room == last.room;
                    assert(edges[k] == rest[k]);
                    assert(spec_member_edge_lt(edges[k], edges[last_idx]));
                }
            }
            assert(cur.drop_last() =~= prev);
        }
        assert forall|r: u64| #[trigger]
            cur.contains(r) <==> exists|i: int|
                0 <= i < edges.len() && (#[trigger] edges[i]).member_kind == NodeKind::Person
                    && edges[i].member == person && edges[i].room == r by {
            if cur.contains(r) {
                let t = choose|t: int| 0 <= t < cur.len() && cur[t] == r;
                if t < prev.len() {
                    assert(prev[t] == r);
                    assert(prev.contains(r));
                    let k = choose|k: int|
                        0 <= k < rest.len() && (#[trigger] rest[k]).member_kind == NodeKind::Person
                            && rest[k].member == person && rest[k].room == r;
                    assert(edges[k] == rest[k]);
                } else {
                    assert(edges[last_idx].room == r);
                }
            }
            if exists|i: int|
                0 <= i < edges.len() && (#[trigger] edges[i]).member_kind == NodeKind::Person
                    && edges[i].member == person && edges[i].room == r {
                let k = choose|k: int|
                    0 <= k < edges.len() && (#[trigger] edges[k]).member_kind == NodeKind::Person
                        && edges[k].member == person && edges[k].room == r;
                if k < last_idx {
                    assert(rest[k] == edges[k]);
                    assert(prev.contains(r));
                    let t = choose|t: int| 0 <= t < prev.len() && prev[t] == r;
                    assert(cur[t] == r);
                } else {
                    assert(cur[prev.len() as int] == r);
                }
            }
        }
    }
}

/// No edge of a person has more messages than all their edges together.
proof fn lemma_person_edges_total_ge(edges: Seq<MemberEdge>, person: u64, j: int)
    requires
        0 <= j < edges.len(),
        edges[j].member_kind == NodeKind::Person,
        edges[j].member == person,
    ensures
        edges[j].msgs_in_window <= spec_person_edges_total(edges, person),
    decreases edges.len(),
{
    if j < edges.len() - 1 {
        assert(edges.drop_last()[j] == edges[j]);
        lemma_person_edges_total_ge(edges.drop_last(), person, j);
    }
}

/// Extract person IDs of `Person` nodes in `nodes`.
spec fn spec_person_node_ids(nodes: Seq<GraphNodeModel>) -> Seq<u64>
    decreases nodes.len(),
{
    if nodes.len() == 0 {
        Seq::empty()
    } else {
        let rest = spec_person_node_ids(nodes.drop_last());
        if nodes.last().kind == NodeKind::Person {
            rest.push(nodes.last().id)
        } else {
            rest
        }
    }
}

/// Extract person IDs of `Person` `MemberEdge`s targeting `room`.
spec fn spec_room_person_edge_ids(edges: Seq<MemberEdge>, room: u64) -> Seq<u64>
    decreases edges.len(),
{
    if edges.len() == 0 {
        Seq::empty()
    } else {
        let rest = spec_room_person_edge_ids(edges.drop_last(), room);
        let last = edges.last();
        if last.member_kind == NodeKind::Person && last.room == room {
            rest.push(last.member)
        } else {
            rest
        }
    }
}

/// `spec_person_node_ids` has length `spec_count_person_nodes`, exact membership,
/// and strict ascending order when `nodes` is sorted.
proof fn lemma_person_node_ids_props(nodes: Seq<GraphNodeModel>)
    requires
        spec_nodes_sorted(nodes),
    ensures
        spec_person_node_ids(nodes).len() == spec_count_person_nodes(nodes),
        spec_strictly_ascending_u64(spec_person_node_ids(nodes)),
        forall|p: u64|
            spec_person_node_ids(nodes).contains(p) <==> spec_has_node(nodes, NodeKind::Person, p),
    decreases nodes.len(),
{
    if nodes.len() == 0 {
    } else {
        let rest = nodes.drop_last();
        assert forall|i: int, j: int|
            #![trigger rest[i], rest[j]]
            0 <= i < j < rest.len() implies spec_node_ref_lt(
            NodeRef { kind: rest[i].kind, id: rest[i].id },
            NodeRef { kind: rest[j].kind, id: rest[j].id },
        ) by {
            assert(rest[i] == nodes[i]);
            assert(rest[j] == nodes[j]);
        }
        lemma_person_node_ids_props(rest);
        let prev = spec_person_node_ids(rest);
        let res = spec_person_node_ids(nodes);
        let last_idx = nodes.len() - 1;
        assert(nodes[last_idx] == nodes.last());
        if nodes.last().kind == NodeKind::Person {
            assert forall|i: int, j: int|
                #![trigger res[i], res[j]]
                0 <= i < j < res.len() implies res[i] < res[j] by {
                if j < res.len() - 1 {
                    assert(res[i] == prev[i]);
                    assert(res[j] == prev[j]);
                } else {
                    assert(prev.contains(res[i]));
                    let k = choose|k: int|
                        0 <= k < rest.len() && (#[trigger] rest[k]).kind == NodeKind::Person
                            && rest[k].id == res[i];
                    assert(nodes[k] == rest[k]);
                    assert(spec_node_ref_lt(
                        NodeRef { kind: nodes[k].kind, id: nodes[k].id },
                        NodeRef { kind: nodes[last_idx].kind, id: nodes[last_idx].id },
                    ));
                }
            }
        }
        assert forall|p: u64|
            #![trigger res.contains(p)]
            #![trigger spec_has_node(nodes, NodeKind::Person, p)]
            res.contains(p) <==> spec_has_node(nodes, NodeKind::Person, p) by {
            if res.contains(p) {
                let idx = choose|idx: int| 0 <= idx < res.len() && res[idx] == p;
                if idx < prev.len() {
                    assert(prev.contains(p));
                    let k = choose|k: int|
                        0 <= k < rest.len() && (#[trigger] rest[k]).kind == NodeKind::Person
                            && rest[k].id == p;
                    assert(nodes[k] == rest[k]);
                } else {
                    assert(nodes[last_idx].kind == NodeKind::Person && nodes[last_idx].id == p);
                }
            }
            if spec_has_node(nodes, NodeKind::Person, p) {
                let k = choose|k: int|
                    0 <= k < nodes.len() && (#[trigger] nodes[k]).kind == NodeKind::Person
                        && nodes[k].id == p;
                if k < last_idx {
                    assert(rest[k] == nodes[k]);
                    assert(prev.contains(p));
                    let idx = choose|idx: int| 0 <= idx < prev.len() && prev[idx] == p;
                    assert(res[idx] == p);
                } else {
                    assert(res[prev.len() as int] == p);
                }
            }
        }
    }
}

/// `spec_room_person_edge_ids` has length `spec_count_person_edges_for_room`,
/// exact membership, and strict ascending order when `edges` is sorted.
proof fn lemma_room_person_edge_ids_props(edges: Seq<MemberEdge>, room: u64)
    requires
        spec_member_edges_sorted(edges),
    ensures
        spec_room_person_edge_ids(edges, room).len() == spec_count_person_edges_for_room(
            edges,
            room,
        ),
        spec_strictly_ascending_u64(spec_room_person_edge_ids(edges, room)),
        forall|p: u64|
            spec_room_person_edge_ids(edges, room).contains(p) <==> exists|i: int|
                0 <= i < edges.len() && (#[trigger] edges[i]).member_kind == NodeKind::Person
                    && edges[i].member == p && edges[i].room == room,
    decreases edges.len(),
{
    if edges.len() == 0 {
    } else {
        let rest = edges.drop_last();
        assert forall|i: int, j: int|
            #![trigger rest[i], rest[j]]
            0 <= i < j < rest.len() implies spec_member_edge_lt(rest[i], rest[j]) by {
            assert(rest[i] == edges[i]);
            assert(rest[j] == edges[j]);
        }
        lemma_room_person_edge_ids_props(rest, room);
        let prev = spec_room_person_edge_ids(rest, room);
        let res = spec_room_person_edge_ids(edges, room);
        let last_idx = edges.len() - 1;
        assert(edges[last_idx] == edges.last());
        if edges.last().member_kind == NodeKind::Person && edges.last().room == room {
            assert forall|i: int, j: int|
                #![trigger res[i], res[j]]
                0 <= i < j < res.len() implies res[i] < res[j] by {
                if j < res.len() - 1 {
                    assert(res[i] == prev[i]);
                    assert(res[j] == prev[j]);
                } else {
                    assert(prev.contains(res[i]));
                    let k = choose|k: int|
                        0 <= k < rest.len() && (#[trigger] rest[k]).member_kind == NodeKind::Person
                            && rest[k].member == res[i] && rest[k].room == room;
                    assert(edges[k] == rest[k]);
                    assert(spec_member_edge_lt(edges[k], edges[last_idx]));
                }
            }
        }
        assert forall|p: u64|
            res.contains(p) <==> exists|i: int|
                0 <= i < edges.len() && (#[trigger] edges[i]).member_kind == NodeKind::Person
                    && edges[i].member == p && edges[i].room == room by {
            if res.contains(p) {
                let idx = choose|idx: int| 0 <= idx < res.len() && res[idx] == p;
                if idx < prev.len() {
                    assert(prev.contains(p));
                    let k = choose|k: int|
                        0 <= k < rest.len() && (#[trigger] rest[k]).member_kind == NodeKind::Person
                            && rest[k].member == p && rest[k].room == room;
                    assert(edges[k] == rest[k]);
                } else {
                    assert(edges[last_idx].member_kind == NodeKind::Person && edges[last_idx].member
                        == p && edges[last_idx].room == room);
                }
            }
            if exists|i: int|
                0 <= i < edges.len() && (#[trigger] edges[i]).member_kind == NodeKind::Person
                    && edges[i].member == p && edges[i].room == room {
                let k = choose|k: int|
                    0 <= k < edges.len() && (#[trigger] edges[k]).member_kind == NodeKind::Person
                        && edges[k].member == p && edges[k].room == room;
                if k < last_idx {
                    assert(rest[k] == edges[k]);
                    assert(prev.contains(p));
                    let idx = choose|idx: int| 0 <= idx < prev.len() && prev[idx] == p;
                    assert(res[idx] == p);
                } else {
                    assert(res[prev.len() as int] == p);
                }
            }
        }
    }
}

/// Find the worst-ranked element of a non-empty strictly ascending sequence `ids`
/// under `spec_better_person(kept, score(a), rooms(a), a, score(b), rooms(b), b)`.
proof fn lemma_find_worst_person(
    kept: Seq<u64>,
    ids: Seq<u64>,
    score: spec_fn(u64) -> u64,
    rooms: spec_fn(u64) -> nat,
) -> (worst: u64)
    requires
        ids.len() > 0,
        spec_strictly_ascending_u64(ids),
    ensures
        ids.contains(worst),
        forall|i: int|
            0 <= i < ids.len() && (#[trigger] ids[i]) != worst ==> spec_better_person(
                kept,
                score(ids[i]),
                rooms(ids[i]),
                ids[i],
                score(worst),
                rooms(worst),
                worst,
            ),
    decreases ids.len(),
{
    if ids.len() == 1 {
        assert(ids[0] == ids[0]);
        ids[0]
    } else {
        let rest = ids.drop_last();
        assert forall|i: int, j: int|
            #![trigger rest[i], rest[j]]
            0 <= i < j < rest.len() implies rest[i] < rest[j] by {
            assert(rest[i] == ids[i]);
            assert(rest[j] == ids[j]);
        }
        let w_rest = lemma_find_worst_person(kept, rest, score, rooms);
        let last = ids.last();
        let last_idx = ids.len() - 1;
        assert(ids[last_idx] == last);
        let kw = choose|k: int| 0 <= k < rest.len() && rest[k] == w_rest;
        assert(ids[kw] == w_rest);
        assert(w_rest < last);
        if spec_better_person(
            kept,
            score(w_rest),
            rooms(w_rest),
            w_rest,
            score(last),
            rooms(last),
            last,
        ) {
            assert forall|i: int|
                0 <= i < ids.len() && (#[trigger] ids[i]) != last implies spec_better_person(
                kept,
                score(ids[i]),
                rooms(ids[i]),
                ids[i],
                score(last),
                rooms(last),
                last,
            ) by {
                if ids[i] != w_rest {
                    assert(i < last_idx);
                    assert(rest[i] == ids[i]);
                    assert(spec_better_person(
                        kept,
                        score(ids[i]),
                        rooms(ids[i]),
                        ids[i],
                        score(w_rest),
                        rooms(w_rest),
                        w_rest,
                    ));
                }
            }
            last
        } else {
            assert(spec_better_person(
                kept,
                score(last),
                rooms(last),
                last,
                score(w_rest),
                rooms(w_rest),
                w_rest,
            ));
            assert forall|i: int|
                0 <= i < ids.len() && (#[trigger] ids[i]) != w_rest implies spec_better_person(
                kept,
                score(ids[i]),
                rooms(ids[i]),
                ids[i],
                score(w_rest),
                rooms(w_rest),
                w_rest,
            ) by {
                if i < last_idx {
                    assert(rest[i] == ids[i]);
                }
            }
            w_rest
        }
    }
}

/// Strictly ascending `u64` sequences have no duplicates.
proof fn lemma_strictly_ascending_no_dups(s: Seq<u64>)
    requires
        spec_strictly_ascending_u64(s),
    ensures
        s.no_duplicates(),
{
    assert forall|i: int, j: int| 0 <= i < s.len() && 0 <= j < s.len() && i != j implies s[i]
        != s[j] by {
        if i < j {
            assert(s[i] < s[j]);
        } else {
            assert(s[j] < s[i]);
        }
    }
}

/// Helper for `lemma_post_implies_properties`: NM-1, NM-2 and NM-4.
pub proof fn lemma_post_implies_nm1_nm2_nm4(
    accounts: Seq<AccountObs>,
    rm: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    g: NetworkGraphModel,
)
    requires
        spec_build_graph_post(accounts, rm, people, filter, g),
    ensures
        forall|i: int|
            0 <= i < g.nodes.len() && (#[trigger] g.nodes[i]).kind == NodeKind::Account
                ==> spec_is_active_account(accounts, g.nodes[i].id),
        forall|i: int, k: int|
            0 <= i < g.nodes.len() && 0 <= k < g.nodes[i].seen_by.len() ==> spec_is_active_account(
                accounts,
                #[trigger] g.nodes[i].seen_by[k],
            ),
        forall|i: int|
            0 <= i < g.nodes.len() && (#[trigger] g.nodes[i]).kind == NodeKind::Person
                ==> !spec_is_own_user(accounts, g.nodes[i].id),
        !filter.show_hierarchy ==> g.space_edges.len() == 0,
        forall|i: int|
            0 <= i < g.space_edges.len() ==> (#[trigger] g.space_edges[i]).parent
                != g.space_edges[i].child,
        forall|i: int|
            0 <= i < g.nodes.len() ==> spec_strictly_ascending_u64((#[trigger] g.nodes[i]).seen_by),
        forall|i: int, j: int|
            #![trigger g.nodes[i], g.nodes[j]]
            0 <= i < g.nodes.len() && 0 <= j < g.nodes.len() && (g.nodes[i].kind == NodeKind::Space
                || g.nodes[i].kind == NodeKind::Room) && (g.nodes[j].kind == NodeKind::Space
                || g.nodes[j].kind == NodeKind::Room) && g.nodes[i].id == g.nodes[j].id ==> i == j,
{
    assert forall|i: int| 0 <= i < g.nodes.len() implies spec_strictly_ascending_u64(
        (#[trigger] g.nodes[i]).seen_by,
    ) && (g.nodes[i].kind == NodeKind::Account ==> spec_is_active_account(accounts, g.nodes[i].id))
        && (g.nodes[i].kind == NodeKind::Person ==> !spec_is_own_user(accounts, g.nodes[i].id)) by {
        assert(spec_node_matches(accounts, rm, people, filter, g.nodes[i]));
    }
    assert forall|i: int, k: int|
        0 <= i < g.nodes.len() && 0 <= k < g.nodes[i].seen_by.len() implies spec_is_active_account(
        accounts,
        #[trigger] g.nodes[i].seen_by[k],
    ) by {
        assert(spec_node_matches(accounts, rm, people, filter, g.nodes[i]));
        let a = g.nodes[i].seen_by[k];
        assert(g.nodes[i].seen_by.contains(a));
    }
    if !filter.show_hierarchy && g.space_edges.len() > 0 {
        assert(spec_space_edge_exists(
            accounts,
            rm,
            filter,
            g.space_edges[0].parent,
            g.space_edges[0].child,
        ));
    }
    assert forall|i: int| 0 <= i < g.space_edges.len() implies (#[trigger] g.space_edges[i]).parent
        != g.space_edges[i].child by {
        assert(spec_space_edge_exists(
            accounts,
            rm,
            filter,
            g.space_edges[i].parent,
            g.space_edges[i].child,
        ));
    }
    assert forall|i: int, j: int|
        #![trigger g.nodes[i], g.nodes[j]]
        0 <= i < g.nodes.len() && 0 <= j < g.nodes.len() && (g.nodes[i].kind == NodeKind::Space
            || g.nodes[i].kind == NodeKind::Room) && (g.nodes[j].kind == NodeKind::Space
            || g.nodes[j].kind == NodeKind::Room) && g.nodes[i].id == g.nodes[j].id implies i
        == j by {
        assert(spec_node_matches(accounts, rm, people, filter, g.nodes[i]));
        assert(spec_node_matches(accounts, rm, people, filter, g.nodes[j]));
        assert(g.nodes[i].kind == g.nodes[j].kind);
        if i < j {
            assert(spec_node_ref_lt(
                NodeRef { kind: g.nodes[i].kind, id: g.nodes[i].id },
                NodeRef { kind: g.nodes[j].kind, id: g.nodes[j].id },
            ));
        } else if j < i {
            assert(spec_node_ref_lt(
                NodeRef { kind: g.nodes[j].kind, id: g.nodes[j].id },
                NodeRef { kind: g.nodes[i].kind, id: g.nodes[i].id },
            ));
        }
    }
}

/// Helper for `lemma_post_implies_properties`: NM-3 opposing-arc detection.
pub proof fn lemma_post_implies_nm3(
    accounts: Seq<AccountObs>,
    rm: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    g: NetworkGraphModel,
)
    requires
        spec_build_graph_post(accounts, rm, people, filter, g),
    ensures
        forall|i: int|
            0 <= i < g.space_edges.len() ==> ((#[trigger] g.space_edges[i]).has_opposite
                <==> spec_has_space_edge(
                g.space_edges,
                g.space_edges[i].child,
                g.space_edges[i].parent,
            )),
{
    assert forall|i: int| 0 <= i < g.space_edges.len() implies ((
    #[trigger] g.space_edges[i]).has_opposite <==> spec_has_space_edge(
        g.space_edges,
        g.space_edges[i].child,
        g.space_edges[i].parent,
    )) by {
        let e = g.space_edges[i];
        if e.has_opposite {
            assert(spec_space_edge_exists(accounts, rm, filter, e.child, e.parent));
            let j = choose|j: int|
                0 <= j < g.space_edges.len() && (#[trigger] g.space_edges[j]).parent == e.child
                    && g.space_edges[j].child == e.parent;
            assert(g.space_edges[j].parent == e.child && g.space_edges[j].child == e.parent);
        }
        if spec_has_space_edge(g.space_edges, e.child, e.parent) {
            let j = choose|j: int|
                0 <= j < g.space_edges.len() && (#[trigger] g.space_edges[j]).parent == e.child
                    && g.space_edges[j].child == e.parent;
            assert(spec_space_edge_exists(
                accounts,
                rm,
                filter,
                g.space_edges[j].parent,
                g.space_edges[j].child,
            ));
        }
    }
}

/// Helper for `lemma_post_implies_properties`: NM-5, NM-6 and NM-7.
pub proof fn lemma_post_implies_nm5_to_nm7(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObs>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    g: NetworkGraphModel,
)
    requires
        spec_build_graph_post(accounts, spec_rooms_model(rooms), people, filter, g),
    ensures
        forall|i: int|
            0 <= i < g.nodes.len() && ((#[trigger] g.nodes[i]).kind == NodeKind::Space
                || g.nodes[i].kind == NodeKind::Room) ==> (forall|k: int|
                0 <= k < rooms.len() && spec_is_active_account(
                    accounts,
                    (#[trigger] rooms[k]).account,
                ) && rooms[k].room == g.nodes[i].id ==> rooms[k].members <= g.nodes[i].members
                    && rooms[k].msgs_in_window <= g.nodes[i].msgs_in_window),
        forall|i: int|
            0 <= i < g.nodes.len() && ((#[trigger] g.nodes[i]).kind == NodeKind::Space
                || g.nodes[i].kind == NodeKind::Room) ==> (exists|k: int|
                0 <= k < rooms.len() && spec_is_active_account(
                    accounts,
                    (#[trigger] rooms[k]).account,
                ) && rooms[k].room == g.nodes[i].id && rooms[k].members == g.nodes[i].members),
        forall|i: int|
            0 <= i < g.nodes.len() && ((#[trigger] g.nodes[i]).kind == NodeKind::Space
                || g.nodes[i].kind == NodeKind::Room) ==> (exists|k: int|
                0 <= k < rooms.len() && spec_is_active_account(
                    accounts,
                    (#[trigger] rooms[k]).account,
                ) && rooms[k].room == g.nodes[i].id && rooms[k].msgs_in_window
                    == g.nodes[i].msgs_in_window),
        filter.account matches Some(a) ==> forall|i: int|
            0 <= i < g.nodes.len() ==> (#[trigger] g.nodes[i]).seen_by.contains(a),
        filter.account matches Some(a) ==> forall|i: int|
            0 <= i < g.nodes.len() && (#[trigger] g.nodes[i]).kind == NodeKind::Account
                ==> g.nodes[i].id == a,
        forall|i: int|
            0 <= i < g.space_edges.len() ==> spec_has_node(
                g.nodes,
                NodeKind::Space,
                (#[trigger] g.space_edges[i]).parent,
            ),
        forall|i: int|
            0 <= i < g.space_edges.len() ==> (spec_has_node(
                g.nodes,
                NodeKind::Space,
                (#[trigger] g.space_edges[i]).child,
            ) || spec_has_node(g.nodes, NodeKind::Room, g.space_edges[i].child)),
        forall|i: int|
            0 <= i < g.member_edges.len() ==> ((#[trigger] g.member_edges[i]).member_kind
                == NodeKind::Account || g.member_edges[i].member_kind == NodeKind::Person),
        forall|i: int|
            0 <= i < g.member_edges.len() ==> spec_has_node(
                g.nodes,
                (#[trigger] g.member_edges[i]).member_kind,
                g.member_edges[i].member,
            ),
        forall|i: int|
            0 <= i < g.member_edges.len() ==> (spec_has_node(
                g.nodes,
                NodeKind::Space,
                (#[trigger] g.member_edges[i]).room,
            ) || spec_has_node(g.nodes, NodeKind::Room, g.member_edges[i].room)),
{
    let rm = spec_rooms_model(rooms);
    assert forall|i: int|
        0 <= i < g.nodes.len() && ((#[trigger] g.nodes[i]).kind == NodeKind::Space
            || g.nodes[i].kind == NodeKind::Room) implies (forall|k: int|
        0 <= k < rooms.len() && spec_is_active_account(accounts, (#[trigger] rooms[k]).account)
            && rooms[k].room == g.nodes[i].id ==> rooms[k].members <= g.nodes[i].members
            && rooms[k].msgs_in_window <= g.nodes[i].msgs_in_window) && (exists|k: int|
        0 <= k < rooms.len() && spec_is_active_account(accounts, (#[trigger] rooms[k]).account)
            && rooms[k].room == g.nodes[i].id && rooms[k].members == g.nodes[i].members) && (exists|
        k: int,
    |
        0 <= k < rooms.len() && spec_is_active_account(accounts, (#[trigger] rooms[k]).account)
            && rooms[k].room == g.nodes[i].id && rooms[k].msgs_in_window
            == g.nodes[i].msgs_in_window) by {
        assert(spec_node_matches(accounts, rm, people, filter, g.nodes[i]));
        lemma_nm5_room_max_is_maximum(accounts, rm, g.nodes[i].id);
        assert forall|k: int|
            0 <= k < rooms.len() && spec_is_active_account(accounts, (#[trigger] rooms[k]).account)
                && rooms[k].room == g.nodes[i].id implies rooms[k].members <= g.nodes[i].members
            && rooms[k].msgs_in_window <= g.nodes[i].msgs_in_window by {
            assert(rm[k] == rooms[k]@);
        }
        let km = choose|k: int|
            0 <= k < rm.len() && spec_is_active_account(accounts, (#[trigger] rm[k]).account)
                && rm[k].room == g.nodes[i].id && rm[k].members == g.nodes[i].members;
        assert(rooms[km].account == rm[km].account && rooms[km].room == rm[km].room
            && rooms[km].members == rm[km].members);
        let ka = choose|k: int|
            0 <= k < rm.len() && spec_is_active_account(accounts, (#[trigger] rm[k]).account)
                && rm[k].room == g.nodes[i].id && rm[k].msgs_in_window == g.nodes[i].msgs_in_window;
        assert(rooms[ka].account == rm[ka].account && rooms[ka].room == rm[ka].room
            && rooms[ka].msgs_in_window == rm[ka].msgs_in_window);
    }
    if let Some(a) = filter.account {
        assert forall|i: int| 0 <= i < g.nodes.len() implies (
        #[trigger] g.nodes[i]).seen_by.contains(a) by {
            assert(spec_node_matches(accounts, rm, people, filter, g.nodes[i]));
            if g.nodes[i].kind == NodeKind::Account {
                assert(g.nodes[i].seen_by[0] == a);
            }
        }
    }
    assert forall|i: int| 0 <= i < g.space_edges.len() implies spec_has_node(
        g.nodes,
        NodeKind::Space,
        (#[trigger] g.space_edges[i]).parent,
    ) && (spec_has_node(g.nodes, NodeKind::Space, g.space_edges[i].child) || spec_has_node(
        g.nodes,
        NodeKind::Room,
        g.space_edges[i].child,
    )) by {
        let e = g.space_edges[i];
        assert(spec_space_edge_exists(accounts, rm, filter, e.parent, e.child));
        if spec_is_merged_space(accounts, rm, e.child) {
            assert(spec_emitted_space(accounts, rm, filter, e.child));
        } else {
            assert(spec_emitted_room(accounts, rm, filter, e.child));
        }
    }
    assert forall|i: int| 0 <= i < g.member_edges.len() implies spec_has_node(
        g.nodes,
        (#[trigger] g.member_edges[i]).member_kind,
        g.member_edges[i].member,
    ) && (spec_has_node(g.nodes, NodeKind::Space, g.member_edges[i].room) || spec_has_node(
        g.nodes,
        NodeKind::Room,
        g.member_edges[i].room,
    )) by {
        let e = g.member_edges[i];
        if spec_is_merged_space(accounts, rm, e.room) {
            assert(spec_emitted_space(accounts, rm, filter, e.room));
        } else {
            assert(spec_emitted_room(accounts, rm, filter, e.room));
        }
    }
}

/// Helper for `lemma_post_implies_properties`: NM-8 total people cap and non-orphan invariant.
pub proof fn lemma_post_implies_nm8_total(
    accounts: Seq<AccountObs>,
    rm: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    g: NetworkGraphModel,
)
    requires
        spec_build_graph_post(accounts, rm, people, filter, g),
    ensures
        (!filter.show_people || filter.max_people_per_room == 0 || filter.max_people_total == 0)
            ==> forall|i: int|
            0 <= i < g.nodes.len() ==> (#[trigger] g.nodes[i]).kind != NodeKind::Person,
        (!filter.show_people || filter.max_people_per_room == 0 || filter.max_people_total == 0)
            ==> forall|i: int|
            0 <= i < g.member_edges.len() ==> (#[trigger] g.member_edges[i]).member_kind
                != NodeKind::Person,
        spec_count_person_nodes(g.nodes) <= filter.max_people_total,
        forall|i: int|
            0 <= i < g.nodes.len() && (#[trigger] g.nodes[i]).kind == NodeKind::Person
                ==> spec_has_person_edge(g.member_edges, g.nodes[i].id),
{
    if !filter.show_people || filter.max_people_per_room == 0 || filter.max_people_total == 0 {
        assert forall|i: int| 0 <= i < g.nodes.len() implies (#[trigger] g.nodes[i]).kind
            != NodeKind::Person by {
            assert(spec_node_matches(accounts, rm, people, filter, g.nodes[i]));
        }
        assert forall|i: int| 0 <= i < g.member_edges.len() implies (
        #[trigger] g.member_edges[i]).member_kind != NodeKind::Person by {
            let e = g.member_edges[i];
            if e.member_kind == NodeKind::Person {
                assert(spec_emitted_person_edge(accounts, rm, people, filter, e.member, e.room));
            }
        }
    }
    lemma_person_node_ids_props(g.nodes);
    let ps = spec_person_node_ids(g.nodes);
    if ps.len() > 0 {
        let score = |p: u64| spec_cand_person_msgs(accounts, rm, people, filter, p);
        let rc = |p: u64| spec_person_cand_room_count(accounts, rm, people, filter, p);
        let worst = lemma_find_worst_person(filter.kept, ps, score, rc);
        assert(spec_has_node(g.nodes, NodeKind::Person, worst));
        let iw = choose|i: int|
            0 <= i < g.nodes.len() && (#[trigger] g.nodes[i]).kind == NodeKind::Person
                && g.nodes[i].id == worst;
        assert(spec_node_matches(accounts, rm, people, filter, g.nodes[iw]));
        let tset = spec_total_outranking_set(accounts, rm, people, filter, worst);
        lemma_people_ids_set_members(people);
        lemma_strictly_ascending_no_dups(ps);
        ps.unique_seq_to_set();
        ps.to_set_ensures();
        let others = ps.to_set().remove(worst);
        assert(others.subset_of(tset)) by {
            assert forall|q: u64| others.contains(q) implies tset.contains(q) by {
                assert(ps.contains(q));
                let kq = choose|k: int| 0 <= k < ps.len() && ps[k] == q;
                assert(q != worst);
                assert(spec_better_person(
                    filter.kept,
                    score(q),
                    rc(q),
                    q,
                    score(worst),
                    rc(worst),
                    worst,
                ));
                assert(spec_has_node(g.nodes, NodeKind::Person, q));
                let iq = choose|i: int|
                    0 <= i < g.nodes.len() && (#[trigger] g.nodes[i]).kind == NodeKind::Person
                        && g.nodes[i].id == q;
                assert(spec_node_matches(accounts, rm, people, filter, g.nodes[iq]));
                let k1 = choose|k1: int|
                    0 <= k1 < people.len() && spec_stage1_edge(
                        accounts,
                        rm,
                        people,
                        filter,
                        q,
                        (#[trigger] people[k1]).room,
                    );
                let r1 = people[k1].room;
                let k2 = choose|k2: int|
                    0 <= k2 < people.len() && spec_account_observes_room(
                        accounts,
                        rm,
                        (#[trigger] people[k2]).account,
                        r1,
                    ) && people[k2].person == q && people[k2].room == r1;
                assert(spec_people_ids_set(people).contains(people[k2].person));
            }
        }
        lemma_len_subset(others, tset);
        assert(others.len() == ps.len() - 1);
        assert(tset.len() < filter.max_people_total);
    }
    assert forall|i: int|
        0 <= i < g.nodes.len() && (#[trigger] g.nodes[i]).kind
            == NodeKind::Person implies spec_has_person_edge(g.member_edges, g.nodes[i].id) by {
        assert(spec_node_matches(accounts, rm, people, filter, g.nodes[i]));
        let p = g.nodes[i].id;
        let k = choose|k: int|
            0 <= k < people.len() && spec_stage1_edge(
                accounts,
                rm,
                people,
                filter,
                p,
                (#[trigger] people[k]).room,
            );
        assert(spec_emitted_person_edge(accounts, rm, people, filter, p, people[k].room));
        let j = choose|j: int|
            0 <= j < g.member_edges.len() && (#[trigger] g.member_edges[j]).member_kind
                == NodeKind::Person && g.member_edges[j].member == p && g.member_edges[j].room
                == people[k].room;
        assert(g.member_edges[j].member_kind == NodeKind::Person && g.member_edges[j].member == p);
    }
}

/// Helper for `lemma_post_implies_properties`: NM-8 per-room edge bound and
/// cross-room edge completeness (D1071).
pub proof fn lemma_post_implies_nm8_per_room(
    accounts: Seq<AccountObs>,
    rm: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    g: NetworkGraphModel,
)
    requires
        spec_build_graph_post(accounts, rm, people, filter, g),
        spec_count_person_nodes(g.nodes) <= filter.max_people_total,
    ensures
        forall|r: u64| #[trigger]
            spec_count_person_edges_for_room(g.member_edges, r) <= filter.max_people_total,
        forall|p: u64, r: u64|
            #![trigger spec_has_person_room_edge(g.member_edges, p, r)]
            spec_has_node(g.nodes, NodeKind::Person, p) && spec_cand_person_edge(
                accounts,
                rm,
                people,
                filter,
                p,
                r,
            ) ==> spec_has_person_room_edge(g.member_edges, p, r),
{
    lemma_person_node_ids_props(g.nodes);
    let all_ps = spec_person_node_ids(g.nodes);
    lemma_strictly_ascending_no_dups(all_ps);
    all_ps.unique_seq_to_set();
    all_ps.to_set_ensures();

    assert forall|r: u64| #[trigger]
        spec_count_person_edges_for_room(g.member_edges, r) <= filter.max_people_total by {
        lemma_room_person_edge_ids_props(g.member_edges, r);
        let ps = spec_room_person_edge_ids(g.member_edges, r);
        lemma_strictly_ascending_no_dups(ps);
        ps.unique_seq_to_set();
        ps.to_set_ensures();
        assert(ps.to_set().subset_of(all_ps.to_set())) by {
            assert forall|q: u64| ps.to_set().contains(q) implies all_ps.to_set().contains(q) by {
                assert(ps.contains(q));
                let ie = choose|i: int|
                    0 <= i < g.member_edges.len() && (#[trigger] g.member_edges[i]).member_kind
                        == NodeKind::Person && g.member_edges[i].member == q
                        && g.member_edges[i].room == r;
                assert(spec_emitted_person_edge(accounts, rm, people, filter, q, r));
                assert(spec_has_node(g.nodes, NodeKind::Person, q));
                assert(all_ps.contains(q));
            }
        }
        lemma_len_subset(ps.to_set(), all_ps.to_set());
    }

    assert forall|p: u64, r: u64|
        #![trigger spec_has_person_room_edge(g.member_edges, p, r)]
        spec_has_node(g.nodes, NodeKind::Person, p) && spec_cand_person_edge(
            accounts,
            rm,
            people,
            filter,
            p,
            r,
        ) implies spec_has_person_room_edge(g.member_edges, p, r) by {
        let i = choose|i: int|
            0 <= i < g.nodes.len() && (#[trigger] g.nodes[i]).kind == NodeKind::Person
                && g.nodes[i].id == p;
        assert(spec_node_matches(accounts, rm, people, filter, g.nodes[i]));
        assert(spec_emitted_person_edge(accounts, rm, people, filter, p, r));
        let j = choose|j: int|
            0 <= j < g.member_edges.len() && (#[trigger] g.member_edges[j]).member_kind
                == NodeKind::Person && g.member_edges[j].member == p && g.member_edges[j].room == r;
        assert(g.member_edges[j].member_kind == NodeKind::Person && g.member_edges[j].member == p
            && g.member_edges[j].room == r);
    }
}

/// Of those who are kept only others who are kept can rank before one of them,
/// so they are fewer than all who are kept (NM-8, D1298).
proof fn lemma_fewer_than_kept_before(kept: Seq<u64>, p: u64, before: Set<u64>)
    requires
        kept.contains(p),
        forall|q: u64| #[trigger] before.contains(q) ==> kept.contains(q) && q != p,
    ensures
        before.len() < kept.to_set().len(),
{
    let others = kept.to_set().remove(p);
    assert(kept.to_set().contains(p));
    assert(before.subset_of(others));
    lemma_len_subset(before, others);
}

/// Helper for `lemma_post_implies_properties`: a person's messages are those on
/// their edges together, and who is kept is emitted (NM-8, D1273).
proof fn lemma_post_implies_nm8_totals_and_kept(
    accounts: Seq<AccountObs>,
    rm: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    g: NetworkGraphModel,
)
    requires
        spec_build_graph_post(accounts, rm, people, filter, g),
    ensures
        forall|i: int, j: int|
            0 <= i < g.nodes.len() && (#[trigger] g.nodes[i]).kind == NodeKind::Person && 0 <= j
                < g.member_edges.len() && (#[trigger] g.member_edges[j]).member_kind
                == NodeKind::Person && g.member_edges[j].member == g.nodes[i].id
                ==> g.member_edges[j].msgs_in_window <= g.nodes[i].msgs_in_window,
        forall|i: int|
            0 <= i < g.nodes.len() && (#[trigger] g.nodes[i]).kind == NodeKind::Person
                ==> g.nodes[i].msgs_in_window == spec_saturated(
                spec_person_edges_total(g.member_edges, g.nodes[i].id),
            ),
        forall|p: u64, r: u64|
            filter.kept.contains(p) && filter.kept.to_set().len() <= filter.max_people_per_room
                && filter.kept.to_set().len() <= filter.max_people_total
                && #[trigger] spec_cand_person_edge(accounts, rm, people, filter, p, r)
                ==> spec_has_node(g.nodes, NodeKind::Person, p),
{
    assert forall|i: int|
        0 <= i < g.nodes.len() && (#[trigger] g.nodes[i]).kind
            == NodeKind::Person implies g.nodes[i].msgs_in_window == spec_saturated(
        spec_person_edges_total(g.member_edges, g.nodes[i].id),
    ) by {
        assert(spec_node_matches(accounts, rm, people, filter, g.nodes[i]));
        let p = g.nodes[i].id;
        lemma_person_edge_rooms_props(accounts, rm, people, g.member_edges, p);
        let rs = spec_person_edge_rooms(g.member_edges, p);
        assert forall|r: u64| #[trigger]
            rs.contains(r) <==> spec_cand_person_edge(accounts, rm, people, filter, p, r) by {
            if rs.contains(r) {
                let j = choose|j: int|
                    0 <= j < g.member_edges.len() && (#[trigger] g.member_edges[j]).member_kind
                        == NodeKind::Person && g.member_edges[j].member == p
                        && g.member_edges[j].room == r;
                assert(spec_emitted_person_edge(accounts, rm, people, filter, p, r));
            }
            if spec_cand_person_edge(accounts, rm, people, filter, p, r) {
                assert(spec_emitted_person_edge(accounts, rm, people, filter, p, r));
            }
        }
        lemma_cand_person_total_over(accounts, rm, people, filter, p, rs);
    }
    assert forall|i: int, j: int|
        0 <= i < g.nodes.len() && (#[trigger] g.nodes[i]).kind == NodeKind::Person && 0 <= j
            < g.member_edges.len() && (#[trigger] g.member_edges[j]).member_kind == NodeKind::Person
            && g.member_edges[j].member == g.nodes[i].id implies g.member_edges[j].msgs_in_window
        <= g.nodes[i].msgs_in_window by {
        lemma_person_edges_total_ge(g.member_edges, g.nodes[i].id, j);
    }
    assert forall|p: u64, r: u64|
        filter.kept.contains(p) && filter.kept.to_set().len() <= filter.max_people_per_room
            && filter.kept.to_set().len() <= filter.max_people_total
            && #[trigger] spec_cand_person_edge(
            accounts,
            rm,
            people,
            filter,
            p,
            r,
        ) implies spec_has_node(g.nodes, NodeKind::Person, p) by {
        lemma_fewer_than_kept_before(
            filter.kept,
            p,
            spec_room_outranking_set(accounts, rm, people, filter, r, p),
        );
        lemma_fewer_than_kept_before(
            filter.kept,
            p,
            spec_total_outranking_set(accounts, rm, people, filter, p),
        );
        assert(spec_stage1_edge(accounts, rm, people, filter, p, r));
        let k = choose|k: int|
            0 <= k < people.len() && spec_account_observes_room(
                accounts,
                rm,
                (#[trigger] people[k]).account,
                r,
            ) && people[k].person == p && people[k].room == r;
        assert(people[k].room == r);
        assert(spec_stage1_person(accounts, rm, people, filter, p));
        assert(spec_emitted_person(accounts, rm, people, filter, p));
    }
}

/// Helper for `lemma_post_implies_properties`: NM-9 node rate and score bounds.
pub proof fn lemma_post_implies_nm9(
    accounts: Seq<AccountObs>,
    rm: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    g: NetworkGraphModel,
)
    requires
        spec_build_graph_post(accounts, rm, people, filter, g),
    ensures
        forall|i: int|
            0 <= i < g.nodes.len() ==> (#[trigger] g.nodes[i]).member_score <= 1000
                && g.nodes[i].activity_score <= 1000,
        forall|i: int|
            0 <= i < g.nodes.len() && (#[trigger] g.nodes[i]).kind != NodeKind::Room
                ==> g.nodes[i].msgs_per_day_tenths == 0 && g.nodes[i].activity_score == 0,
        forall|i: int|
            0 <= i < g.nodes.len() && ((#[trigger] g.nodes[i]).kind == NodeKind::Account
                || g.nodes[i].kind == NodeKind::Person) ==> g.nodes[i].member_score == 0,
        forall|i: int|
            0 <= i < g.nodes.len() && (#[trigger] g.nodes[i]).kind == NodeKind::Space
                ==> g.nodes[i].member_score == spec_score_log(
                g.nodes[i].members,
                MEMBER_SCORE_CEILING,
            ),
        forall|i: int|
            0 <= i < g.nodes.len() && (#[trigger] g.nodes[i]).kind == NodeKind::Room
                ==> g.nodes[i].msgs_per_day_tenths == spec_rate_tenths_per_day(
                g.nodes[i].msgs_in_window,
                filter.window,
                spec_room_max_span_days(accounts, rm, g.nodes[i].id),
            ) && g.nodes[i].member_score == spec_score_log(g.nodes[i].members, MEMBER_SCORE_CEILING)
                && g.nodes[i].activity_score == spec_score_log(
                g.nodes[i].msgs_per_day_tenths,
                ACTIVITY_SCORE_CEILING,
            ),
{
    assert forall|i: int| 0 <= i < g.nodes.len() implies (#[trigger] g.nodes[i]).member_score
        <= 1000 && g.nodes[i].activity_score <= 1000 by {
        assert(spec_node_matches(accounts, rm, people, filter, g.nodes[i]));
        if g.nodes[i].kind == NodeKind::Room {
            lemma_nm9_score_bounds(g.nodes[i].members, MEMBER_SCORE_CEILING);
            lemma_nm9_score_bounds(g.nodes[i].msgs_per_day_tenths, ACTIVITY_SCORE_CEILING);
        } else if g.nodes[i].kind == NodeKind::Space {
            lemma_nm9_score_bounds(g.nodes[i].members, MEMBER_SCORE_CEILING);
        }
    }
}

/// Consistency check and prover helper: `spec_build_graph_post` implies every
/// direct literal `ensures` clause of `build_graph` (NM-1 through NM-9).
pub proof fn lemma_post_implies_properties(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObs>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    g: NetworkGraphModel,
)
    requires
        spec_build_graph_post(accounts, spec_rooms_model(rooms), people, filter, g),
    ensures
// NM-1.

        forall|i: int|
            0 <= i < g.nodes.len() && (#[trigger] g.nodes[i]).kind == NodeKind::Account
                ==> spec_is_active_account(accounts, g.nodes[i].id),
        forall|i: int, k: int|
            0 <= i < g.nodes.len() && 0 <= k < g.nodes[i].seen_by.len() ==> spec_is_active_account(
                accounts,
                #[trigger] g.nodes[i].seen_by[k],
            ),
        forall|i: int|
            0 <= i < g.nodes.len() && (#[trigger] g.nodes[i]).kind == NodeKind::Person
                ==> !spec_is_own_user(accounts, g.nodes[i].id),
        // NM-2.
        !filter.show_hierarchy ==> g.space_edges.len() == 0,
        // NM-3.
        forall|i: int|
            0 <= i < g.space_edges.len() ==> ((#[trigger] g.space_edges[i]).has_opposite
                <==> spec_has_space_edge(
                g.space_edges,
                g.space_edges[i].child,
                g.space_edges[i].parent,
            )),
        // NM-4.
        forall|i: int|
            0 <= i < g.space_edges.len() ==> (#[trigger] g.space_edges[i]).parent
                != g.space_edges[i].child,
        forall|i: int|
            0 <= i < g.nodes.len() ==> spec_strictly_ascending_u64((#[trigger] g.nodes[i]).seen_by),
        forall|i: int, j: int|
            #![trigger g.nodes[i], g.nodes[j]]
            0 <= i < g.nodes.len() && 0 <= j < g.nodes.len() && (g.nodes[i].kind == NodeKind::Space
                || g.nodes[i].kind == NodeKind::Room) && (g.nodes[j].kind == NodeKind::Space
                || g.nodes[j].kind == NodeKind::Room) && g.nodes[i].id == g.nodes[j].id ==> i == j,
        // NM-5.
        forall|i: int|
            0 <= i < g.nodes.len() && ((#[trigger] g.nodes[i]).kind == NodeKind::Space
                || g.nodes[i].kind == NodeKind::Room) ==> (forall|k: int|
                0 <= k < rooms.len() && spec_is_active_account(
                    accounts,
                    (#[trigger] rooms[k]).account,
                ) && rooms[k].room == g.nodes[i].id ==> rooms[k].members <= g.nodes[i].members
                    && rooms[k].msgs_in_window <= g.nodes[i].msgs_in_window),
        forall|i: int|
            0 <= i < g.nodes.len() && ((#[trigger] g.nodes[i]).kind == NodeKind::Space
                || g.nodes[i].kind == NodeKind::Room) ==> (exists|k: int|
                0 <= k < rooms.len() && spec_is_active_account(
                    accounts,
                    (#[trigger] rooms[k]).account,
                ) && rooms[k].room == g.nodes[i].id && rooms[k].members == g.nodes[i].members),
        forall|i: int|
            0 <= i < g.nodes.len() && ((#[trigger] g.nodes[i]).kind == NodeKind::Space
                || g.nodes[i].kind == NodeKind::Room) ==> (exists|k: int|
                0 <= k < rooms.len() && spec_is_active_account(
                    accounts,
                    (#[trigger] rooms[k]).account,
                ) && rooms[k].room == g.nodes[i].id && rooms[k].msgs_in_window
                    == g.nodes[i].msgs_in_window),
        // NM-6.
        filter.account matches Some(a) ==> forall|i: int|
            0 <= i < g.nodes.len() ==> (#[trigger] g.nodes[i]).seen_by.contains(a),
        filter.account matches Some(a) ==> forall|i: int|
            0 <= i < g.nodes.len() && (#[trigger] g.nodes[i]).kind == NodeKind::Account
                ==> g.nodes[i].id == a,
        // NM-7.
        forall|i: int|
            0 <= i < g.space_edges.len() ==> spec_has_node(
                g.nodes,
                NodeKind::Space,
                (#[trigger] g.space_edges[i]).parent,
            ),
        forall|i: int|
            0 <= i < g.space_edges.len() ==> (spec_has_node(
                g.nodes,
                NodeKind::Space,
                (#[trigger] g.space_edges[i]).child,
            ) || spec_has_node(g.nodes, NodeKind::Room, g.space_edges[i].child)),
        forall|i: int|
            0 <= i < g.member_edges.len() ==> ((#[trigger] g.member_edges[i]).member_kind
                == NodeKind::Account || g.member_edges[i].member_kind == NodeKind::Person),
        forall|i: int|
            0 <= i < g.member_edges.len() ==> spec_has_node(
                g.nodes,
                (#[trigger] g.member_edges[i]).member_kind,
                g.member_edges[i].member,
            ),
        forall|i: int|
            0 <= i < g.member_edges.len() ==> (spec_has_node(
                g.nodes,
                NodeKind::Space,
                (#[trigger] g.member_edges[i]).room,
            ) || spec_has_node(g.nodes, NodeKind::Room, g.member_edges[i].room)),
        // NM-8.
        (!filter.show_people || filter.max_people_per_room == 0 || filter.max_people_total == 0)
            ==> forall|i: int|
            0 <= i < g.nodes.len() ==> (#[trigger] g.nodes[i]).kind != NodeKind::Person,
        (!filter.show_people || filter.max_people_per_room == 0 || filter.max_people_total == 0)
            ==> forall|i: int|
            0 <= i < g.member_edges.len() ==> (#[trigger] g.member_edges[i]).member_kind
                != NodeKind::Person,
        spec_count_person_nodes(g.nodes) <= filter.max_people_total,
        forall|r: u64| #[trigger]
            spec_count_person_edges_for_room(g.member_edges, r) <= filter.max_people_total,
        forall|i: int|
            0 <= i < g.nodes.len() && (#[trigger] g.nodes[i]).kind == NodeKind::Person
                ==> spec_has_person_edge(g.member_edges, g.nodes[i].id),
        forall|p: u64, r: u64|
            #![trigger spec_has_person_room_edge(g.member_edges, p, r)]
            spec_has_node(g.nodes, NodeKind::Person, p) && spec_cand_person_edge(
                accounts,
                spec_rooms_model(rooms),
                people,
                filter,
                p,
                r,
            ) ==> spec_has_person_room_edge(g.member_edges, p, r),
        forall|i: int, j: int|
            0 <= i < g.nodes.len() && (#[trigger] g.nodes[i]).kind == NodeKind::Person && 0 <= j
                < g.member_edges.len() && (#[trigger] g.member_edges[j]).member_kind
                == NodeKind::Person && g.member_edges[j].member == g.nodes[i].id
                ==> g.member_edges[j].msgs_in_window <= g.nodes[i].msgs_in_window,
        forall|i: int|
            0 <= i < g.nodes.len() && (#[trigger] g.nodes[i]).kind == NodeKind::Person
                ==> g.nodes[i].msgs_in_window == spec_saturated(
                spec_person_edges_total(g.member_edges, g.nodes[i].id),
            ),
        forall|p: u64, r: u64|
            filter.kept.contains(p) && filter.kept.to_set().len() <= filter.max_people_per_room
                && filter.kept.to_set().len() <= filter.max_people_total
                && #[trigger] spec_cand_person_edge(
                accounts,
                spec_rooms_model(rooms),
                people,
                filter,
                p,
                r,
            ) ==> spec_has_node(g.nodes, NodeKind::Person, p),
        // NM-9.
        forall|i: int|
            0 <= i < g.nodes.len() ==> (#[trigger] g.nodes[i]).member_score <= 1000
                && g.nodes[i].activity_score <= 1000,
        forall|i: int|
            0 <= i < g.nodes.len() && (#[trigger] g.nodes[i]).kind != NodeKind::Room
                ==> g.nodes[i].msgs_per_day_tenths == 0 && g.nodes[i].activity_score == 0,
        forall|i: int|
            0 <= i < g.nodes.len() && ((#[trigger] g.nodes[i]).kind == NodeKind::Account
                || g.nodes[i].kind == NodeKind::Person) ==> g.nodes[i].member_score == 0,
        forall|i: int|
            0 <= i < g.nodes.len() && (#[trigger] g.nodes[i]).kind == NodeKind::Space
                ==> g.nodes[i].member_score == spec_score_log(
                g.nodes[i].members,
                MEMBER_SCORE_CEILING,
            ),
        forall|i: int|
            0 <= i < g.nodes.len() && (#[trigger] g.nodes[i]).kind == NodeKind::Room
                ==> g.nodes[i].msgs_per_day_tenths == spec_rate_tenths_per_day(
                g.nodes[i].msgs_in_window,
                filter.window,
                spec_room_max_span_days(accounts, spec_rooms_model(rooms), g.nodes[i].id),
            ) && g.nodes[i].member_score == spec_score_log(g.nodes[i].members, MEMBER_SCORE_CEILING)
                && g.nodes[i].activity_score == spec_score_log(
                g.nodes[i].msgs_per_day_tenths,
                ACTIVITY_SCORE_CEILING,
            ),
{
    let rm = spec_rooms_model(rooms);
    lemma_post_implies_nm1_nm2_nm4(accounts, rm, people, filter, g);
    lemma_post_implies_nm3(accounts, rm, people, filter, g);
    lemma_post_implies_nm5_to_nm7(accounts, rooms, people, filter, g);
    lemma_post_implies_nm8_total(accounts, rm, people, filter, g);
    lemma_post_implies_nm8_per_room(accounts, rm, people, filter, g);
    lemma_post_implies_nm8_totals_and_kept(accounts, rm, people, filter, g);
    lemma_post_implies_nm9(accounts, rm, people, filter, g);
}

/// Helper: two strictly sorted `GraphNodeModel` sequences whose elements satisfy
/// `spec_node_matches` and cover the exact same `(kind, id)` set are equal.
proof fn lemma_sorted_nodes_unique(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    a: Seq<GraphNodeModel>,
    b: Seq<GraphNodeModel>,
)
    requires
        spec_nodes_sorted(a),
        spec_nodes_sorted(b),
        forall|i: int|
            0 <= i < a.len() ==> spec_node_matches(
                accounts,
                rooms,
                people,
                filter,
                #[trigger] a[i],
            ),
        forall|i: int|
            0 <= i < b.len() ==> spec_node_matches(
                accounts,
                rooms,
                people,
                filter,
                #[trigger] b[i],
            ),
        forall|k: NodeKind, id: u64|
            #![trigger spec_has_node(a, k, id)]
            #![trigger spec_has_node(b, k, id)]
            spec_has_node(a, k, id) <==> spec_has_node(b, k, id),
    ensures
        a =~= b,
    decreases a.len(),
{
    if a.len() == 0 {
        if b.len() > 0 {
            assert(spec_has_node(b, b[0].kind, b[0].id));
            assert(spec_has_node(a, b[0].kind, b[0].id));
        }
    } else {
        assert(spec_has_node(a, a[0].kind, a[0].id));
        assert(spec_has_node(b, a[0].kind, a[0].id));
        let jb = choose|j: int|
            0 <= j < b.len() && (#[trigger] b[j]).kind == a[0].kind && b[j].id == a[0].id;
        if jb > 0 {
            assert(spec_node_ref_lt(
                NodeRef { kind: b[0].kind, id: b[0].id },
                NodeRef { kind: b[jb].kind, id: b[jb].id },
            ));
            assert(spec_has_node(b, b[0].kind, b[0].id));
            assert(spec_has_node(a, b[0].kind, b[0].id));
            let ia = choose|i: int|
                0 <= i < a.len() && (#[trigger] a[i]).kind == b[0].kind && a[i].id == b[0].id;
            if ia > 0 {
                assert(spec_node_ref_lt(
                    NodeRef { kind: a[0].kind, id: a[0].id },
                    NodeRef { kind: a[ia].kind, id: a[ia].id },
                ));
            }
        }
        assert(a[0].kind == b[0].kind && a[0].id == b[0].id);
        assert(spec_node_matches(accounts, rooms, people, filter, a[0]));
        assert(spec_node_matches(accounts, rooms, people, filter, b[0]));
        lemma_strictly_ascending_u64_eq(a[0].seen_by, b[0].seen_by);
        assert(a[0] == b[0]);
        let a1 = a.skip(1);
        let b1 = b.skip(1);
        assert forall|i: int, j: int|
            #![trigger a1[i], a1[j]]
            0 <= i < j < a1.len() implies spec_node_ref_lt(
            NodeRef { kind: a1[i].kind, id: a1[i].id },
            NodeRef { kind: a1[j].kind, id: a1[j].id },
        ) by {
            assert(a1[i] == a[i + 1]);
            assert(a1[j] == a[j + 1]);
        }
        assert forall|i: int, j: int|
            #![trigger b1[i], b1[j]]
            0 <= i < j < b1.len() implies spec_node_ref_lt(
            NodeRef { kind: b1[i].kind, id: b1[i].id },
            NodeRef { kind: b1[j].kind, id: b1[j].id },
        ) by {
            assert(b1[i] == b[i + 1]);
            assert(b1[j] == b[j + 1]);
        }
        assert forall|i: int| 0 <= i < a1.len() implies spec_node_matches(
            accounts,
            rooms,
            people,
            filter,
            #[trigger] a1[i],
        ) by {
            assert(a1[i] == a[i + 1]);
        }
        assert forall|i: int| 0 <= i < b1.len() implies spec_node_matches(
            accounts,
            rooms,
            people,
            filter,
            #[trigger] b1[i],
        ) by {
            assert(b1[i] == b[i + 1]);
        }
        assert forall|k: NodeKind, id: u64|
            #![trigger spec_has_node(a1, k, id)]
            #![trigger spec_has_node(b1, k, id)]
            spec_has_node(a1, k, id) <==> spec_has_node(b1, k, id) by {
            if spec_has_node(a1, k, id) {
                let i = choose|i: int|
                    0 <= i < a1.len() && (#[trigger] a1[i]).kind == k && a1[i].id == id;
                assert(a[i + 1] == a1[i]);
                assert(spec_node_ref_lt(
                    NodeRef { kind: a[0].kind, id: a[0].id },
                    NodeRef { kind: a[i + 1].kind, id: a[i + 1].id },
                ));
                assert(spec_has_node(b, k, id));
                let j = choose|j: int|
                    0 <= j < b.len() && (#[trigger] b[j]).kind == k && b[j].id == id;
                assert(j > 0);
                assert(b1[j - 1] == b[j]);
            }
            if spec_has_node(b1, k, id) {
                let j = choose|j: int|
                    0 <= j < b1.len() && (#[trigger] b1[j]).kind == k && b1[j].id == id;
                assert(b[j + 1] == b1[j]);
                assert(spec_node_ref_lt(
                    NodeRef { kind: b[0].kind, id: b[0].id },
                    NodeRef { kind: b[j + 1].kind, id: b[j + 1].id },
                ));
                assert(spec_has_node(a, k, id));
                let i = choose|i: int|
                    0 <= i < a.len() && (#[trigger] a[i]).kind == k && a[i].id == id;
                assert(i > 0);
                assert(a1[i - 1] == a[i]);
            }
        }
        lemma_sorted_nodes_unique(accounts, rooms, people, filter, a1, b1);
        assert(a =~= seq![a[0]] + a1);
        assert(b =~= seq![b[0]] + b1);
    }
}

/// Helper: two strictly sorted `SpaceEdge` sequences with identical elements are equal.
proof fn lemma_sorted_space_edges_unique(a: Seq<SpaceEdge>, b: Seq<SpaceEdge>)
    requires
        spec_space_edges_sorted(a),
        spec_space_edges_sorted(b),
        forall|e: SpaceEdge| a.contains(e) <==> b.contains(e),
    ensures
        a =~= b,
    decreases a.len(),
{
    if a.len() == 0 {
        if b.len() > 0 {
            assert(b.contains(b[0]));
            assert(a.contains(b[0]));
        }
    } else {
        assert(a.contains(a[0]));
        assert(b.contains(a[0]));
        let jb = choose|j: int| 0 <= j < b.len() && b[j] == a[0];
        if jb > 0 {
            assert(spec_space_edge_lt(b[0], b[jb]));
            assert(b.contains(b[0]));
            assert(a.contains(b[0]));
            let ia = choose|i: int| 0 <= i < a.len() && a[i] == b[0];
            if ia > 0 {
                assert(spec_space_edge_lt(a[0], a[ia]));
            }
        }
        assert(a[0] == b[0]);
        let a1 = a.skip(1);
        let b1 = b.skip(1);
        assert forall|i: int, j: int|
            #![trigger a1[i], a1[j]]
            0 <= i < j < a1.len() implies spec_space_edge_lt(a1[i], a1[j]) by {
            assert(a1[i] == a[i + 1]);
            assert(a1[j] == a[j + 1]);
        }
        assert forall|i: int, j: int|
            #![trigger b1[i], b1[j]]
            0 <= i < j < b1.len() implies spec_space_edge_lt(b1[i], b1[j]) by {
            assert(b1[i] == b[i + 1]);
            assert(b1[j] == b[j + 1]);
        }
        assert forall|e: SpaceEdge| a1.contains(e) <==> b1.contains(e) by {
            if a1.contains(e) {
                let i = choose|i: int| 0 <= i < a1.len() && a1[i] == e;
                assert(a[i + 1] == e);
                assert(spec_space_edge_lt(a[0], a[i + 1]));
                assert(b.contains(e));
                let j = choose|j: int| 0 <= j < b.len() && b[j] == e;
                assert(j > 0);
                assert(b1[j - 1] == e);
            }
            if b1.contains(e) {
                let j = choose|j: int| 0 <= j < b1.len() && b1[j] == e;
                assert(b[j + 1] == e);
                assert(spec_space_edge_lt(b[0], b[j + 1]));
                assert(a.contains(e));
                let i = choose|i: int| 0 <= i < a.len() && a[i] == e;
                assert(i > 0);
                assert(a1[i - 1] == e);
            }
        }
        lemma_sorted_space_edges_unique(a1, b1);
        assert(a =~= seq![a[0]] + a1);
        assert(b =~= seq![b[0]] + b1);
    }
}

/// Helper: two strictly sorted `MemberEdge` sequences with identical elements are equal.
proof fn lemma_sorted_member_edges_unique(a: Seq<MemberEdge>, b: Seq<MemberEdge>)
    requires
        spec_member_edges_sorted(a),
        spec_member_edges_sorted(b),
        forall|e: MemberEdge| a.contains(e) <==> b.contains(e),
    ensures
        a =~= b,
    decreases a.len(),
{
    if a.len() == 0 {
        if b.len() > 0 {
            assert(b.contains(b[0]));
            assert(a.contains(b[0]));
        }
    } else {
        assert(a.contains(a[0]));
        assert(b.contains(a[0]));
        let jb = choose|j: int| 0 <= j < b.len() && b[j] == a[0];
        if jb > 0 {
            assert(spec_member_edge_lt(b[0], b[jb]));
            assert(b.contains(b[0]));
            assert(a.contains(b[0]));
            let ia = choose|i: int| 0 <= i < a.len() && a[i] == b[0];
            if ia > 0 {
                assert(spec_member_edge_lt(a[0], a[ia]));
            }
        }
        assert(a[0] == b[0]);
        let a1 = a.skip(1);
        let b1 = b.skip(1);
        assert forall|i: int, j: int|
            #![trigger a1[i], a1[j]]
            0 <= i < j < a1.len() implies spec_member_edge_lt(a1[i], a1[j]) by {
            assert(a1[i] == a[i + 1]);
            assert(a1[j] == a[j + 1]);
        }
        assert forall|i: int, j: int|
            #![trigger b1[i], b1[j]]
            0 <= i < j < b1.len() implies spec_member_edge_lt(b1[i], b1[j]) by {
            assert(b1[i] == b[i + 1]);
            assert(b1[j] == b[j + 1]);
        }
        assert forall|e: MemberEdge| a1.contains(e) <==> b1.contains(e) by {
            if a1.contains(e) {
                let i = choose|i: int| 0 <= i < a1.len() && a1[i] == e;
                assert(a[i + 1] == e);
                assert(spec_member_edge_lt(a[0], a[i + 1]));
                assert(b.contains(e));
                let j = choose|j: int| 0 <= j < b.len() && b[j] == e;
                assert(j > 0);
                assert(b1[j - 1] == e);
            }
            if b1.contains(e) {
                let j = choose|j: int| 0 <= j < b1.len() && b1[j] == e;
                assert(b[j + 1] == e);
                assert(spec_member_edge_lt(b[0], b[j + 1]));
                assert(a.contains(e));
                let i = choose|i: int| 0 <= i < a.len() && a[i] == e;
                assert(i > 0);
                assert(a1[i - 1] == e);
            }
        }
        lemma_sorted_member_edges_unique(a1, b1);
        assert(a =~= seq![a[0]] + a1);
        assert(b =~= seq![b[0]] + b1);
    }
}

// ---------------------------------------------------------------------------
// Property lemmas (second statements for NM-1 through NM-13)
// ---------------------------------------------------------------------------
/// NM-1 in values: inactive account observations never contribute nodes,
/// `seen_by` entries, or `Person` edges; own-account `PersonObs` folds into the
/// `Account -> Room` edge and never creates a `Person` node.
pub proof fn lemma_nm1_profile_boundary_and_own_folding_in_values()
    ensures
        ({
            let accounts = seq![AccountObs { account: 1, user_id: 100 }];
            let rooms = seq![
                RoomObsModel {
                    account: 1,
                    room: 10,
                    is_space: false,
                    members: 20,
                    msgs_in_window: 5,
                    observed_span_days: 1,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 2,
                    room: 10,
                    is_space: false,
                    members: 999,
                    msgs_in_window: 999,
                    observed_span_days: 365,
                    child_level: 0,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 2,
                    room: 99,
                    is_space: true,
                    members: 50,
                    msgs_in_window: 10,
                    observed_span_days: 30,
                    child_level: 0,
                    children: seq![10],
                    parents: Seq::empty(),
                },
            ];
            let people = seq![
                PersonObs { account: 1, person: 100, room: 10, msgs_in_window: 4 },
                PersonObs { account: 1, person: 100, room: 10, msgs_in_window: 7 },
                PersonObs { account: 2, person: 100, room: 10, msgs_in_window: 999 },
                PersonObs { account: 2, person: 500, room: 10, msgs_in_window: 50 },
            ];
            let filter = FilterModel {
                account: None,
                window: ActivityWindow::Days7,
                show_hierarchy: true,
                show_people: true,
                max_people_per_room: 12,
                max_people_total: 400,
                kept: Seq::empty(),
            };
            let expected = NetworkGraphModel {
                nodes: seq![
                    GraphNodeModel {
                        id: 1,
                        kind: NodeKind::Account,
                        seen_by: seq![1],
                        members: 0,
                        msgs_in_window: 0,
                        msgs_per_day_tenths: 0,
                        member_score: 0,
                        activity_score: 0,
                    },
                    GraphNodeModel {
                        id: 10,
                        kind: NodeKind::Room,
                        seen_by: seq![1],
                        members: 20,
                        msgs_in_window: 5,
                        msgs_per_day_tenths: 50,
                        member_score: spec_score_log(20, MEMBER_SCORE_CEILING),
                        activity_score: spec_score_log(50, ACTIVITY_SCORE_CEILING),
                    },
                ],
                space_edges: Seq::empty(),
                member_edges: seq![
                    MemberEdge {
                        member: 1,
                        member_kind: NodeKind::Account,
                        room: 10,
                        msgs_in_window: 7,
                    },
                ],
            };
            &&& spec_build_graph_post(accounts, rooms, people, filter, expected)
            &&& !spec_is_active_account(accounts, 2)
            &&& !spec_active_room(accounts, rooms, 99)
            &&& !spec_emitted_person(accounts, rooms, people, filter, 100)
            &&& !spec_emitted_person(accounts, rooms, people, filter, 500)
            &&& spec_account_room_msgs(accounts, rooms, people, 1, 10) == 7
        }),
{
    let accounts = seq![AccountObs { account: 1, user_id: 100 }];
    let rooms = seq![
        RoomObsModel {
            account: 1,
            room: 10,
            is_space: false,
            members: 20,
            msgs_in_window: 5,
            observed_span_days: 1,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 2,
            room: 10,
            is_space: false,
            members: 999,
            msgs_in_window: 999,
            observed_span_days: 365,
            child_level: 0,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 2,
            room: 99,
            is_space: true,
            members: 50,
            msgs_in_window: 10,
            observed_span_days: 30,
            child_level: 0,
            children: seq![10],
            parents: Seq::empty(),
        },
    ];
    let people = seq![
        PersonObs { account: 1, person: 100, room: 10, msgs_in_window: 4 },
        PersonObs { account: 1, person: 100, room: 10, msgs_in_window: 7 },
        PersonObs { account: 2, person: 100, room: 10, msgs_in_window: 999 },
        PersonObs { account: 2, person: 500, room: 10, msgs_in_window: 50 },
    ];
    let filter = FilterModel {
        account: None,
        window: ActivityWindow::Days7,
        show_hierarchy: true,
        show_people: true,
        max_people_per_room: 12,
        max_people_total: 400,
        kept: Seq::empty(),
    };
    let expected = NetworkGraphModel {
        nodes: seq![
            GraphNodeModel {
                id: 1,
                kind: NodeKind::Account,
                seen_by: seq![1],
                members: 0,
                msgs_in_window: 0,
                msgs_per_day_tenths: 0,
                member_score: 0,
                activity_score: 0,
            },
            GraphNodeModel {
                id: 10,
                kind: NodeKind::Room,
                seen_by: seq![1],
                members: 20,
                msgs_in_window: 5,
                msgs_per_day_tenths: 50,
                member_score: spec_score_log(20, MEMBER_SCORE_CEILING),
                activity_score: spec_score_log(50, ACTIVITY_SCORE_CEILING),
            },
        ],
        space_edges: Seq::empty(),
        member_edges: seq![
            MemberEdge { member: 1, member_kind: NodeKind::Account, room: 10, msgs_in_window: 7 },
        ],
    };
    assert(accounts[0].account == 1 && accounts[0].user_id == 100);
    assert(rooms[0].account == 1 && rooms[0].room == 10);
    assert(rooms[1].account == 2 && rooms[2].account == 2);
    assert(people[0].person == 100 && people[1].person == 100);
    assert(spec_account_observes_room(accounts, rooms, 1, 10));
    assert(!spec_account_observes_room(accounts, rooms, 2, 10));
    assert(spec_room_max_members(accounts, rooms, 10) == 20) by {
        reveal_with_fuel(spec_room_max_members, 4);
    }
    assert(spec_room_max_msgs(accounts, rooms, 10) == 5) by {
        reveal_with_fuel(spec_room_max_msgs, 4);
    }
    assert(spec_room_max_span_days(accounts, rooms, 10) == 1) by {
        reveal_with_fuel(spec_room_max_span_days, 4);
    }
    assert(spec_rate_tenths_per_day(5, ActivityWindow::Days7, 1) == 50) by (compute_only);
    assert(spec_account_room_msgs(accounts, rooms, people, 1, 10) == 7) by {
        reveal_with_fuel(spec_account_room_msgs, 5);
    }
    assert forall|a: u64|
        #![trigger expected.nodes[1].seen_by.contains(a)]
        #![trigger spec_account_observes_room(accounts, rooms, a, 10)]
        expected.nodes[1].seen_by.contains(a) <==> spec_account_observes_room(
            accounts,
            rooms,
            a,
            10,
        ) by {
        if a == 1 {
            assert(expected.nodes[1].seen_by[0] == 1);
            assert(accounts[0].account == 1);
            assert(rooms[0].account == 1 && rooms[0].room == 10);
        } else {
            if expected.nodes[1].seen_by.contains(a) {
                let idx = choose|idx: int|
                    0 <= idx < expected.nodes[1].seen_by.len() && expected.nodes[1].seen_by[idx]
                        == a;
                assert(idx == 0);
            }
        }
    }
    assert forall|a: u64, r: u64| #[trigger]
        spec_emitted_account_edge(accounts, rooms, filter, a, r) implies exists|i: int|
        0 <= i < expected.member_edges.len() && (#[trigger] expected.member_edges[i]).member_kind
            == NodeKind::Account && expected.member_edges[i].member == a
            && expected.member_edges[i].room == r by {
        assert(a == 1 && r == 10);
        assert(expected.member_edges[0].member_kind == NodeKind::Account
            && expected.member_edges[0].member == 1 && expected.member_edges[0].room == 10);
    }
}

/// NM-1/NM-6 in values (stale `PersonObs`): a `PersonObs` whose `account` does
/// not observe `room` is ignored even when another active account observes
/// `room`, never leaking into `seen_by`, `Person` nodes, room activity counts,
/// own-account edge counts, or `filter.account == Some(a)`.
pub proof fn lemma_nm1_stale_person_obs_unobserved_room_in_values()
    ensures
        ({
            let accounts = seq![
                AccountObs { account: 1, user_id: 100 },
                AccountObs { account: 2, user_id: 200 },
            ];
            // Account 2 observes room 20; account 1 left room 20.
            let rooms = seq![
                RoomObsModel {
                    account: 2,
                    room: 20,
                    is_space: false,
                    members: 5,
                    msgs_in_window: 10,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
            ];
            // Stale MessageIndex entries from account 1 for room 20 alongside valid account 2 entry.
            let people = seq![
                PersonObs { account: 1, person: 300, room: 20, msgs_in_window: 500 },
                PersonObs { account: 2, person: 301, room: 20, msgs_in_window: 10 },
                PersonObs { account: 1, person: 301, room: 20, msgs_in_window: 999 },
                PersonObs { account: 1, person: 200, room: 20, msgs_in_window: 888 },
            ];
            let f_all = FilterModel {
                account: None,
                window: ActivityWindow::Days7,
                show_hierarchy: true,
                show_people: true,
                max_people_per_room: 12,
                max_people_total: 400,
                kept: Seq::empty(),
            };
            let f_acct1 = FilterModel {
                account: Some(1),
                window: ActivityWindow::Days7,
                show_hierarchy: true,
                show_people: true,
                max_people_per_room: 12,
                max_people_total: 400,
                kept: Seq::empty(),
            };
            &&& !spec_account_observes_room(accounts, rooms, 1, 20)
            &&& spec_account_observes_room(accounts, rooms, 2, 20)
            &&& !spec_account_observes_person(accounts, rooms, people, 1, 300)
            &&& !spec_account_observes_person(accounts, rooms, people, 1, 301)
            &&& spec_account_observes_person(accounts, rooms, people, 2, 301)
            &&& !spec_cand_person_edge(accounts, rooms, people, f_all, 300, 20)
            &&& !spec_emitted_person(accounts, rooms, people, f_all, 300)
            &&& !spec_emitted_person(accounts, rooms, people, f_acct1, 300)
            &&& spec_person_room_msgs(accounts, rooms, people, 300, 20) == 0
            &&& spec_person_room_msgs(accounts, rooms, people, 301, 20) == 10
            &&& spec_account_room_msgs(accounts, rooms, people, 2, 20) == 0
            &&& spec_emitted_person(accounts, rooms, people, f_all, 301)
        }),
{
    let accounts = seq![
        AccountObs { account: 1, user_id: 100 },
        AccountObs { account: 2, user_id: 200 },
    ];
    let rooms = seq![
        RoomObsModel {
            account: 2,
            room: 20,
            is_space: false,
            members: 5,
            msgs_in_window: 10,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
    ];
    let people = seq![
        PersonObs { account: 1, person: 300, room: 20, msgs_in_window: 500 },
        PersonObs { account: 2, person: 301, room: 20, msgs_in_window: 10 },
        PersonObs { account: 1, person: 301, room: 20, msgs_in_window: 999 },
        PersonObs { account: 1, person: 200, room: 20, msgs_in_window: 888 },
    ];
    let f_all = FilterModel {
        account: None,
        window: ActivityWindow::Days7,
        show_hierarchy: true,
        show_people: true,
        max_people_per_room: 12,
        max_people_total: 400,
        kept: Seq::empty(),
    };
    assert(accounts[0].account == 1 && accounts[1].account == 2);
    assert(rooms[0].account == 2 && rooms[0].room == 20);
    assert(people[1].account == 2 && people[1].person == 301 && people[1].room == 20);
    assert(!spec_account_observes_room(accounts, rooms, 1, 20));
    assert(spec_account_observes_room(accounts, rooms, 2, 20));
    assert(spec_person_room_msgs(accounts, rooms, people, 300, 20) == 0) by {
        reveal_with_fuel(spec_person_room_msgs, 5);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 301, 20) == 10) by {
        reveal_with_fuel(spec_person_room_msgs, 5);
    }
    assert(spec_account_room_msgs(accounts, rooms, people, 2, 20) == 0) by {
        reveal_with_fuel(spec_account_room_msgs, 5);
    }
    lemma_people_ids_set_members(people);
    assert(spec_cand_person_edge(accounts, rooms, people, f_all, 301, 20));
    assert(spec_room_outranking_set(accounts, rooms, people, f_all, 20, 301) =~= Set::empty());
    assert(spec_stage1_edge(accounts, rooms, people, f_all, 301, 20));
    assert(spec_total_outranking_set(accounts, rooms, people, f_all, 301) =~= Set::empty());
}

/// NM-2 in values: all five SR-6 space-edge cases (listed by child alone,
/// canonical validated by child listing despite low sender level, canonical
/// validated by sender level at boundary, listed by non-canonical parent at
/// boundary, rejected parent below child level) and `!show_hierarchy`.
pub proof fn lemma_nm2_canonical_vs_listed_in_values()
    ensures
        ({
            let accounts = seq![AccountObs { account: 1, user_id: 100 }];
            let rooms =
                seq![
            // Space 10 requires child_level 50, lists rooms 20 and 21.

                RoomObsModel {
                    account: 1,
                    room: 10,
                    is_space: true,
                    members: 5,
                    msgs_in_window: 0,
                    observed_span_days: 7,
                    child_level: 50,
                    children: seq![20, 21],
                    parents: Seq::empty(),
                },
                // Room 20: listed only -> Listed.
                RoomObsModel {
                    account: 1,
                    room: 20,
                    is_space: false,
                    members: 5,
                    msgs_in_window: 0,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                // Room 21: listed + canonical parent with sender_level 0 -> Canonical.
                RoomObsModel {
                    account: 1,
                    room: 21,
                    is_space: false,
                    members: 5,
                    msgs_in_window: 0,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: seq![ParentClaim { space: 10, canonical: true, sender_level: 0 }],
                },
                // Room 22: unlisted + canonical parent at sender_level 50 -> Canonical.
                RoomObsModel {
                    account: 1,
                    room: 22,
                    is_space: false,
                    members: 5,
                    msgs_in_window: 0,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: seq![ParentClaim { space: 10, canonical: true, sender_level: 50 }],
                },
                // Room 23: unlisted + non-canonical parent at sender_level 50 -> Listed.
                RoomObsModel {
                    account: 1,
                    room: 23,
                    is_space: false,
                    members: 5,
                    msgs_in_window: 0,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: seq![ParentClaim { space: 10, canonical: false, sender_level: 50 }],
                },
                // Room 24: unlisted + canonical parent at sender_level 49 -> no edge.
                RoomObsModel {
                    account: 1,
                    room: 24,
                    is_space: false,
                    members: 5,
                    msgs_in_window: 0,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: seq![ParentClaim { space: 10, canonical: true, sender_level: 49 }],
                },
            ];
            let f_on = FilterModel {
                account: None,
                window: ActivityWindow::Days7,
                show_hierarchy: true,
                show_people: false,
                max_people_per_room: 0,
                max_people_total: 0,
                kept: Seq::empty(),
            };
            let f_off = FilterModel {
                account: None,
                window: ActivityWindow::Days7,
                show_hierarchy: false,
                show_people: false,
                max_people_per_room: 0,
                max_people_total: 0,
                kept: Seq::empty(),
            };
            &&& spec_space_edge_exists(accounts, rooms, f_on, 10, 20)
            &&& spec_space_edge_kind(accounts, rooms, 10, 20) == SpaceEdgeKind::Listed
            &&& spec_space_edge_exists(accounts, rooms, f_on, 10, 21)
            &&& spec_space_edge_kind(accounts, rooms, 10, 21) == SpaceEdgeKind::Canonical
            &&& spec_space_edge_exists(accounts, rooms, f_on, 10, 22)
            &&& spec_space_edge_kind(accounts, rooms, 10, 22) == SpaceEdgeKind::Canonical
            &&& spec_space_edge_exists(accounts, rooms, f_on, 10, 23)
            &&& spec_space_edge_kind(accounts, rooms, 10, 23) == SpaceEdgeKind::Listed
            &&& !spec_space_edge_exists(accounts, rooms, f_on, 10, 24)
            &&& !spec_space_edge_exists(accounts, rooms, f_off, 10, 20)
            &&& !spec_space_edge_exists(accounts, rooms, f_off, 10, 21)
        }),
{
    let accounts = seq![AccountObs { account: 1, user_id: 100 }];
    let rooms = seq![
        RoomObsModel {
            account: 1,
            room: 10,
            is_space: true,
            members: 5,
            msgs_in_window: 0,
            observed_span_days: 7,
            child_level: 50,
            children: seq![20, 21],
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 1,
            room: 20,
            is_space: false,
            members: 5,
            msgs_in_window: 0,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 1,
            room: 21,
            is_space: false,
            members: 5,
            msgs_in_window: 0,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: seq![ParentClaim { space: 10, canonical: true, sender_level: 0 }],
        },
        RoomObsModel {
            account: 1,
            room: 22,
            is_space: false,
            members: 5,
            msgs_in_window: 0,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: seq![ParentClaim { space: 10, canonical: true, sender_level: 50 }],
        },
        RoomObsModel {
            account: 1,
            room: 23,
            is_space: false,
            members: 5,
            msgs_in_window: 0,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: seq![ParentClaim { space: 10, canonical: false, sender_level: 50 }],
        },
        RoomObsModel {
            account: 1,
            room: 24,
            is_space: false,
            members: 5,
            msgs_in_window: 0,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: seq![ParentClaim { space: 10, canonical: true, sender_level: 49 }],
        },
    ];
    assert(accounts[0].account == 1);
    assert(rooms[0].children[0] == 20 && rooms[0].children[1] == 21);
    assert(rooms[2].parents[0].space == 10);
    assert(rooms[3].parents[0].space == 10);
    assert(rooms[4].parents[0].space == 10);
    assert(rooms[5].parents[0].space == 10);
}

/// NM-3 in values: opposing 2-cycle spaces both set `has_opposite == true`,
/// while a one-way arc and a 3-cycle set `has_opposite == false`.
pub proof fn lemma_nm3_opposing_arcs_in_values()
    ensures
        ({
            let accounts = seq![AccountObs { account: 1, user_id: 100 }];
            // S1 <-> S2 (mutual), S2 -> S3 -> S1 (not mutual with S3).
            let rooms = seq![
                RoomObsModel {
                    account: 1,
                    room: 1,
                    is_space: true,
                    members: 2,
                    msgs_in_window: 0,
                    observed_span_days: 7,
                    child_level: 50,
                    children: seq![2],
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 1,
                    room: 2,
                    is_space: true,
                    members: 2,
                    msgs_in_window: 0,
                    observed_span_days: 7,
                    child_level: 50,
                    children: seq![1, 3],
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 1,
                    room: 3,
                    is_space: true,
                    members: 2,
                    msgs_in_window: 0,
                    observed_span_days: 7,
                    child_level: 50,
                    children: seq![1],
                    parents: Seq::empty(),
                },
            ];
            let filter = FilterModel {
                account: None,
                window: ActivityWindow::Days7,
                show_hierarchy: true,
                show_people: false,
                max_people_per_room: 0,
                max_people_total: 0,
                kept: Seq::empty(),
            };
            let expected = NetworkGraphModel {
                nodes: seq![
                    GraphNodeModel {
                        id: 1,
                        kind: NodeKind::Account,
                        seen_by: seq![1],
                        members: 0,
                        msgs_in_window: 0,
                        msgs_per_day_tenths: 0,
                        member_score: 0,
                        activity_score: 0,
                    },
                    GraphNodeModel {
                        id: 1,
                        kind: NodeKind::Space,
                        seen_by: seq![1],
                        members: 2,
                        msgs_in_window: 0,
                        msgs_per_day_tenths: 0,
                        member_score: 201,
                        activity_score: 0,
                    },
                    GraphNodeModel {
                        id: 2,
                        kind: NodeKind::Space,
                        seen_by: seq![1],
                        members: 2,
                        msgs_in_window: 0,
                        msgs_per_day_tenths: 0,
                        member_score: 201,
                        activity_score: 0,
                    },
                    GraphNodeModel {
                        id: 3,
                        kind: NodeKind::Space,
                        seen_by: seq![1],
                        members: 2,
                        msgs_in_window: 0,
                        msgs_per_day_tenths: 0,
                        member_score: 201,
                        activity_score: 0,
                    },
                ],
                space_edges: seq![
                    SpaceEdge {
                        parent: 1,
                        child: 2,
                        kind: SpaceEdgeKind::Listed,
                        has_opposite: true,
                    },
                    SpaceEdge {
                        parent: 2,
                        child: 1,
                        kind: SpaceEdgeKind::Listed,
                        has_opposite: true,
                    },
                    SpaceEdge {
                        parent: 2,
                        child: 3,
                        kind: SpaceEdgeKind::Listed,
                        has_opposite: false,
                    },
                    SpaceEdge {
                        parent: 3,
                        child: 1,
                        kind: SpaceEdgeKind::Listed,
                        has_opposite: false,
                    },
                ],
                member_edges: seq![
                    MemberEdge {
                        member: 1,
                        member_kind: NodeKind::Account,
                        room: 1,
                        msgs_in_window: 0,
                    },
                    MemberEdge {
                        member: 1,
                        member_kind: NodeKind::Account,
                        room: 2,
                        msgs_in_window: 0,
                    },
                    MemberEdge {
                        member: 1,
                        member_kind: NodeKind::Account,
                        room: 3,
                        msgs_in_window: 0,
                    },
                ],
            };
            spec_build_graph_post(accounts, rooms, Seq::empty(), filter, expected)
        }),
{
    assert(spec_score_log(2, 500) == 201) by (compute_only);
    let accounts = seq![AccountObs { account: 1, user_id: 100 }];
    let rooms = seq![
        RoomObsModel {
            account: 1,
            room: 1,
            is_space: true,
            members: 2,
            msgs_in_window: 0,
            observed_span_days: 7,
            child_level: 50,
            children: seq![2],
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 1,
            room: 2,
            is_space: true,
            members: 2,
            msgs_in_window: 0,
            observed_span_days: 7,
            child_level: 50,
            children: seq![1, 3],
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 1,
            room: 3,
            is_space: true,
            members: 2,
            msgs_in_window: 0,
            observed_span_days: 7,
            child_level: 50,
            children: seq![1],
            parents: Seq::empty(),
        },
    ];
    assert(accounts[0].account == 1);
    assert(rooms[0].children[0] == 2);
    assert(rooms[1].children[0] == 1 && rooms[1].children[1] == 3);
    assert(rooms[2].children[0] == 1);
    assert(spec_room_max_members(accounts, rooms, 1) == 2) by {
        reveal_with_fuel(spec_room_max_members, 4);
    }
    assert(spec_room_max_members(accounts, rooms, 2) == 2) by {
        reveal_with_fuel(spec_room_max_members, 4);
    }
    assert(spec_room_max_members(accounts, rooms, 3) == 2) by {
        reveal_with_fuel(spec_room_max_members, 4);
    }
    assert(spec_room_max_msgs(accounts, rooms, 1) == 0) by {
        reveal_with_fuel(spec_room_max_msgs, 4);
    }
    assert(spec_room_max_msgs(accounts, rooms, 2) == 0) by {
        reveal_with_fuel(spec_room_max_msgs, 4);
    }
    assert(spec_room_max_msgs(accounts, rooms, 3) == 0) by {
        reveal_with_fuel(spec_room_max_msgs, 4);
    }
}

/// NM-4 relational uniqueness: `spec_build_graph_post` uniquely determines the
/// entire output `NetworkGraphModel` (zero slack, deterministic output).
pub proof fn lemma_nm4_uniqueness(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    g1: NetworkGraphModel,
    g2: NetworkGraphModel,
)
    requires
        spec_build_graph_post(accounts, rooms, people, filter, g1),
        spec_build_graph_post(accounts, rooms, people, filter, g2),
    ensures
        g1.nodes =~= g2.nodes,
        g1.space_edges =~= g2.space_edges,
        g1.member_edges =~= g2.member_edges,
{
    assert forall|k: NodeKind, id: u64|
        #![trigger spec_has_node(g1.nodes, k, id)]
        #![trigger spec_has_node(g2.nodes, k, id)]
        spec_has_node(g1.nodes, k, id) <==> spec_has_node(g2.nodes, k, id) by {
        if spec_has_node(g1.nodes, k, id) {
            let i = choose|i: int|
                0 <= i < g1.nodes.len() && (#[trigger] g1.nodes[i]).kind == k && g1.nodes[i].id
                    == id;
            assert(spec_node_matches(accounts, rooms, people, filter, g1.nodes[i]));
        }
        if spec_has_node(g2.nodes, k, id) {
            let i = choose|i: int|
                0 <= i < g2.nodes.len() && (#[trigger] g2.nodes[i]).kind == k && g2.nodes[i].id
                    == id;
            assert(spec_node_matches(accounts, rooms, people, filter, g2.nodes[i]));
        }
    }
    lemma_sorted_nodes_unique(accounts, rooms, people, filter, g1.nodes, g2.nodes);
    assert forall|e: SpaceEdge| g1.space_edges.contains(e) <==> g2.space_edges.contains(e) by {
        if g1.space_edges.contains(e) {
            let i = choose|i: int| 0 <= i < g1.space_edges.len() && g1.space_edges[i] == e;
            assert(spec_space_edge_exists(accounts, rooms, filter, e.parent, e.child));
            let j = choose|j: int|
                0 <= j < g2.space_edges.len() && (#[trigger] g2.space_edges[j]).parent == e.parent
                    && g2.space_edges[j].child == e.child;
            assert(g2.space_edges[j] == e);
        }
        if g2.space_edges.contains(e) {
            let j = choose|j: int| 0 <= j < g2.space_edges.len() && g2.space_edges[j] == e;
            assert(spec_space_edge_exists(accounts, rooms, filter, e.parent, e.child));
            let i = choose|i: int|
                0 <= i < g1.space_edges.len() && (#[trigger] g1.space_edges[i]).parent == e.parent
                    && g1.space_edges[i].child == e.child;
            assert(g1.space_edges[i] == e);
        }
    }
    lemma_sorted_space_edges_unique(g1.space_edges, g2.space_edges);
    assert forall|e: MemberEdge| g1.member_edges.contains(e) <==> g2.member_edges.contains(e) by {
        if g1.member_edges.contains(e) {
            let i = choose|i: int| 0 <= i < g1.member_edges.len() && g1.member_edges[i] == e;
            if e.member_kind == NodeKind::Account {
                assert(spec_emitted_account_edge(accounts, rooms, filter, e.member, e.room));
                let j = choose|j: int|
                    0 <= j < g2.member_edges.len() && (#[trigger] g2.member_edges[j]).member_kind
                        == NodeKind::Account && g2.member_edges[j].member == e.member
                        && g2.member_edges[j].room == e.room;
                assert(g2.member_edges[j] == e);
            } else {
                assert(spec_emitted_person_edge(accounts, rooms, people, filter, e.member, e.room));
                let j = choose|j: int|
                    0 <= j < g2.member_edges.len() && (#[trigger] g2.member_edges[j]).member_kind
                        == NodeKind::Person && g2.member_edges[j].member == e.member
                        && g2.member_edges[j].room == e.room;
                assert(g2.member_edges[j] == e);
            }
        }
        if g2.member_edges.contains(e) {
            let j = choose|j: int| 0 <= j < g2.member_edges.len() && g2.member_edges[j] == e;
            if e.member_kind == NodeKind::Account {
                assert(spec_emitted_account_edge(accounts, rooms, filter, e.member, e.room));
                let i = choose|i: int|
                    0 <= i < g1.member_edges.len() && (#[trigger] g1.member_edges[i]).member_kind
                        == NodeKind::Account && g1.member_edges[i].member == e.member
                        && g1.member_edges[i].room == e.room;
                assert(g1.member_edges[i] == e);
            } else {
                assert(spec_emitted_person_edge(accounts, rooms, people, filter, e.member, e.room));
                let i = choose|i: int|
                    0 <= i < g1.member_edges.len() && (#[trigger] g1.member_edges[i]).member_kind
                        == NodeKind::Person && g1.member_edges[i].member == e.member
                        && g1.member_edges[i].room == e.room;
                assert(g1.member_edges[i] == e);
            }
        }
    }
    lemma_sorted_member_edges_unique(g1.member_edges, g2.member_edges);
}

/// NM-4 in values: a space that lists itself and claims itself as canonical
/// parent never produces a self-loop, and duplicate observations collapse.
pub proof fn lemma_nm4_self_loop_and_dedup_in_values()
    ensures
        ({
            let accounts = seq![
                AccountObs { account: 2, user_id: 200 },
                AccountObs { account: 1, user_id: 100 },
                AccountObs { account: 1, user_id: 100 },
            ];
            let rooms = seq![
                RoomObsModel {
                    account: 1,
                    room: 10,
                    is_space: true,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 0,
                    children: seq![10],
                    parents: seq![ParentClaim { space: 10, canonical: true, sender_level: 100 }],
                },
            ];
            let filter = FilterModel {
                account: None,
                window: ActivityWindow::Days7,
                show_hierarchy: true,
                show_people: false,
                max_people_per_room: 0,
                max_people_total: 0,
                kept: Seq::empty(),
            };
            !spec_space_edge_exists(accounts, rooms, filter, 10, 10)
        }),
{
}

/// NM-5 in values: two accounts in one shared room take `max` (never sum) for
/// `members`, `msgs_in_window`, and `observed_span_days`, OR for `is_space`,
/// and `min` for `child_level`.
pub proof fn lemma_nm5_shared_room_max_not_sum_in_values()
    ensures
        ({
            let accounts = seq![
                AccountObs { account: 2, user_id: 200 },
                AccountObs { account: 1, user_id: 100 },
            ];
            let rooms = seq![
                RoomObsModel {
                    account: 1,
                    room: 10,
                    is_space: false,
                    members: 10,
                    msgs_in_window: 30,
                    observed_span_days: 3,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 2,
                    room: 10,
                    is_space: false,
                    members: 15,
                    msgs_in_window: 20,
                    observed_span_days: 14,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                // Space 20: account 1 sees child_level 50, account 2 sees child_level 10.
                RoomObsModel {
                    account: 1,
                    room: 20,
                    is_space: true,
                    members: 8,
                    msgs_in_window: 2,
                    observed_span_days: 10,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 2,
                    room: 20,
                    is_space: true,
                    members: 12,
                    msgs_in_window: 4,
                    observed_span_days: 5,
                    child_level: 10,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
            ];
            &&& spec_room_max_members(accounts, rooms, 10) == 15
            &&& spec_room_max_members(accounts, rooms, 10) != 25
            &&& spec_room_max_msgs(accounts, rooms, 10) == 30
            &&& spec_room_max_msgs(accounts, rooms, 10) != 50
            &&& spec_room_max_span_days(accounts, rooms, 10) == 14
            &&& spec_room_max_span_days(accounts, rooms, 10) != 17
            &&& spec_space_allows_sender(accounts, rooms, 20, 10)
            &&& spec_space_allows_sender(accounts, rooms, 20, 20)
            &&& !spec_space_allows_sender(accounts, rooms, 20, 9)
        }),
{
    let accounts = seq![
        AccountObs { account: 2, user_id: 200 },
        AccountObs { account: 1, user_id: 100 },
    ];
    let rooms = seq![
        RoomObsModel {
            account: 1,
            room: 10,
            is_space: false,
            members: 10,
            msgs_in_window: 30,
            observed_span_days: 3,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 2,
            room: 10,
            is_space: false,
            members: 15,
            msgs_in_window: 20,
            observed_span_days: 14,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 1,
            room: 20,
            is_space: true,
            members: 8,
            msgs_in_window: 2,
            observed_span_days: 10,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 2,
            room: 20,
            is_space: true,
            members: 12,
            msgs_in_window: 4,
            observed_span_days: 5,
            child_level: 10,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
    ];
    assert(accounts[0].account == 2 && accounts[1].account == 1);
    assert(rooms[3].account == 2 && rooms[3].room == 20 && rooms[3].child_level == 10);
    assert(spec_room_max_members(accounts, rooms, 10) == 15) by {
        reveal_with_fuel(spec_room_max_members, 5);
    }
    assert(spec_room_max_msgs(accounts, rooms, 10) == 30) by {
        reveal_with_fuel(spec_room_max_msgs, 5);
    }
    assert(spec_room_max_span_days(accounts, rooms, 10) == 14) by {
        reveal_with_fuel(spec_room_max_span_days, 5);
    }
}

/// NM-5 in values (person max & space OR): two active accounts observing the
/// same person in a shared room merge by `max` (never `sum`), and conflicting
/// `is_space` observations (`true` vs. `false`) merge by logical OR (not AND).
pub proof fn lemma_nm5_person_max_and_space_or_in_values()
    ensures
        ({
            let accounts = seq![
                AccountObs { account: 1, user_id: 100 },
                AccountObs { account: 2, user_id: 200 },
            ];
            let rooms = seq![
                RoomObsModel {
                    account: 1,
                    room: 10,
                    is_space: false,
                    members: 10,
                    msgs_in_window: 20,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 2,
                    room: 10,
                    is_space: false,
                    members: 10,
                    msgs_in_window: 20,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                // Room 30: account 1 reports is_space: true, account 2 reports is_space: false.
                RoomObsModel {
                    account: 1,
                    room: 30,
                    is_space: true,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 2,
                    room: 30,
                    is_space: false,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
            ];
            let people = seq![
                PersonObs { account: 1, person: 500, room: 10, msgs_in_window: 10 },
                PersonObs { account: 2, person: 500, room: 10, msgs_in_window: 10 },
                PersonObs { account: 1, person: 501, room: 10, msgs_in_window: 10 },
                PersonObs { account: 2, person: 501, room: 10, msgs_in_window: 18 },
            ];
            let filter = FilterModel {
                account: None,
                window: ActivityWindow::Days7,
                show_hierarchy: true,
                show_people: true,
                max_people_per_room: 12,
                max_people_total: 400,
                kept: Seq::empty(),
            };
            &&& spec_person_room_msgs(accounts, rooms, people, 500, 10) == 10
            &&& spec_person_room_msgs(accounts, rooms, people, 500, 10) != 20
            &&& spec_person_room_msgs(accounts, rooms, people, 501, 10) == 18
            &&& spec_person_room_msgs(accounts, rooms, people, 501, 10) != 28
            &&& spec_is_merged_space(accounts, rooms, 30)
            &&& spec_emitted_space(accounts, rooms, filter, 30)
            &&& !spec_emitted_room(accounts, rooms, filter, 30)
        }),
{
    let accounts = seq![
        AccountObs { account: 1, user_id: 100 },
        AccountObs { account: 2, user_id: 200 },
    ];
    let rooms = seq![
        RoomObsModel {
            account: 1,
            room: 10,
            is_space: false,
            members: 10,
            msgs_in_window: 20,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 2,
            room: 10,
            is_space: false,
            members: 10,
            msgs_in_window: 20,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 1,
            room: 30,
            is_space: true,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 2,
            room: 30,
            is_space: false,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
    ];
    let people = seq![
        PersonObs { account: 1, person: 500, room: 10, msgs_in_window: 10 },
        PersonObs { account: 2, person: 500, room: 10, msgs_in_window: 10 },
        PersonObs { account: 1, person: 501, room: 10, msgs_in_window: 10 },
        PersonObs { account: 2, person: 501, room: 10, msgs_in_window: 18 },
    ];
    assert(accounts[0].account == 1 && accounts[1].account == 2);
    assert(rooms[0].account == 1 && rooms[0].room == 10);
    assert(rooms[1].account == 2 && rooms[1].room == 10);
    assert(rooms[2].account == 1 && rooms[2].room == 30 && rooms[2].is_space);
    assert(spec_account_observes_room(accounts, rooms, 1, 10));
    assert(spec_account_observes_room(accounts, rooms, 2, 10));
    assert(spec_person_room_msgs(accounts, rooms, people, 500, 10) == 10) by {
        reveal_with_fuel(spec_person_room_msgs, 5);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 501, 10) == 18) by {
        reveal_with_fuel(spec_person_room_msgs, 5);
    }
}

/// NM-6 and NM-7 in values: single-account filter retains only nodes with `a`
/// in `seen_by` (keeping shared `seen_by` `[1, 2]` on shared room `10`), drops
/// edges targeting filtered-out or unjoined rooms, and produces an empty graph
/// when filtering to an inactive account.
pub proof fn lemma_nm6_nm7_filter_and_endpoints_in_values()
    ensures
        ({
            let accounts = seq![
                AccountObs { account: 1, user_id: 100 },
                AccountObs { account: 2, user_id: 200 },
            ];
            let rooms =
                seq![
            // Space 10 shared by accounts 1 and 2, lists room 20 (account 2 only) and 999 (unjoined).

                RoomObsModel {
                    account: 1,
                    room: 10,
                    is_space: true,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 50,
                    children: seq![20, 999],
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 2,
                    room: 10,
                    is_space: true,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 50,
                    children: seq![20],
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 2,
                    room: 20,
                    is_space: false,
                    members: 3,
                    msgs_in_window: 0,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
            ];
            let people = seq![
                PersonObs { account: 2, person: 300, room: 10, msgs_in_window: 5 },
                PersonObs { account: 1, person: 301, room: 888, msgs_in_window: 9 },
            ];
            let f_acct1 = FilterModel {
                account: Some(1),
                window: ActivityWindow::Days7,
                show_hierarchy: true,
                show_people: true,
                max_people_per_room: 12,
                max_people_total: 400,
                kept: Seq::empty(),
            };
            let f_inactive = FilterModel {
                account: Some(99),
                window: ActivityWindow::Days7,
                show_hierarchy: true,
                show_people: true,
                max_people_per_room: 12,
                max_people_total: 400,
                kept: Seq::empty(),
            };
            let expected_acct1 = NetworkGraphModel {
                nodes: seq![
                    GraphNodeModel {
                        id: 1,
                        kind: NodeKind::Account,
                        seen_by: seq![1],
                        members: 0,
                        msgs_in_window: 0,
                        msgs_per_day_tenths: 0,
                        member_score: 0,
                        activity_score: 0,
                    },
                    GraphNodeModel {
                        id: 10,
                        kind: NodeKind::Space,
                        seen_by: seq![1, 2],
                        members: 5,
                        msgs_in_window: 1,
                        msgs_per_day_tenths: 0,
                        member_score: 327,
                        activity_score: 0,
                    },
                ],
                space_edges: Seq::empty(),
                member_edges: seq![
                    MemberEdge {
                        member: 1,
                        member_kind: NodeKind::Account,
                        room: 10,
                        msgs_in_window: 0,
                    },
                ],
            };
            let expected_empty = NetworkGraphModel {
                nodes: Seq::empty(),
                space_edges: Seq::empty(),
                member_edges: Seq::empty(),
            };
            &&& spec_build_graph_post(accounts, rooms, people, f_acct1, expected_acct1)
            &&& spec_build_graph_post(accounts, rooms, people, f_inactive, expected_empty)
            &&& !spec_space_edge_exists(accounts, rooms, f_acct1, 10, 20)
            &&& !spec_space_edge_exists(accounts, rooms, f_acct1, 10, 999)
            &&& !spec_emitted_person(accounts, rooms, people, f_acct1, 300)
            &&& !spec_emitted_person(accounts, rooms, people, f_acct1, 301)
        }),
{
    assert(spec_score_log(5, 500) == 327) by (compute_only);
    let accounts = seq![
        AccountObs { account: 1, user_id: 100 },
        AccountObs { account: 2, user_id: 200 },
    ];
    let rooms = seq![
        RoomObsModel {
            account: 1,
            room: 10,
            is_space: true,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 50,
            children: seq![20, 999],
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 2,
            room: 10,
            is_space: true,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 50,
            children: seq![20],
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 2,
            room: 20,
            is_space: false,
            members: 3,
            msgs_in_window: 0,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
    ];
    let people = seq![
        PersonObs { account: 2, person: 300, room: 10, msgs_in_window: 5 },
        PersonObs { account: 1, person: 301, room: 888, msgs_in_window: 9 },
    ];
    let f_acct1 = FilterModel {
        account: Some(1),
        window: ActivityWindow::Days7,
        show_hierarchy: true,
        show_people: true,
        max_people_per_room: 12,
        max_people_total: 400,
        kept: Seq::empty(),
    };
    let expected_acct1 = NetworkGraphModel {
        nodes: seq![
            GraphNodeModel {
                id: 1,
                kind: NodeKind::Account,
                seen_by: seq![1],
                members: 0,
                msgs_in_window: 0,
                msgs_per_day_tenths: 0,
                member_score: 0,
                activity_score: 0,
            },
            GraphNodeModel {
                id: 10,
                kind: NodeKind::Space,
                seen_by: seq![1, 2],
                members: 5,
                msgs_in_window: 1,
                msgs_per_day_tenths: 0,
                member_score: 327,
                activity_score: 0,
            },
        ],
        space_edges: Seq::empty(),
        member_edges: seq![
            MemberEdge { member: 1, member_kind: NodeKind::Account, room: 10, msgs_in_window: 0 },
        ],
    };
    assert(accounts[0].account == 1 && accounts[1].account == 2);
    assert(rooms[0].account == 1 && rooms[0].room == 10);
    assert(rooms[1].account == 2 && rooms[1].room == 10);
    assert(rooms[2].account == 2 && rooms[2].room == 20);
    assert(spec_room_max_members(accounts, rooms, 10) == 5) by {
        reveal_with_fuel(spec_room_max_members, 4);
    }
    assert(spec_room_max_msgs(accounts, rooms, 10) == 1) by {
        reveal_with_fuel(spec_room_max_msgs, 4);
    }
    assert(spec_account_room_msgs(accounts, rooms, people, 1, 10) == 0) by {
        reveal_with_fuel(spec_account_room_msgs, 3);
    }
    assert forall|a: u64, r: u64| #[trigger]
        spec_emitted_account_edge(accounts, rooms, f_acct1, a, r) implies exists|i: int|
        0 <= i < expected_acct1.member_edges.len() && (
        #[trigger] expected_acct1.member_edges[i]).member_kind == NodeKind::Account
            && expected_acct1.member_edges[i].member == a && expected_acct1.member_edges[i].room
            == r by {
        assert(a == 1 && r == 10);
        assert(expected_acct1.member_edges[0].member_kind == NodeKind::Account
            && expected_acct1.member_edges[0].member == 1 && expected_acct1.member_edges[0].room
            == 10);
    }
}

/// NM-8 in values: per-room cap prefers higher `msgs_in_window` then lower `id`,
/// global cap trims across rooms, `!show_people` drops all people while keeping
/// account edges, and `0` caps emit zero people.
pub proof fn lemma_nm8_people_cap_in_values()
    ensures
        ({
            let accounts = seq![AccountObs { account: 1, user_id: 100 }];
            let rooms = seq![
                RoomObsModel {
                    account: 1,
                    room: 10,
                    is_space: false,
                    members: 10,
                    msgs_in_window: 30,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 1,
                    room: 20,
                    is_space: false,
                    members: 10,
                    msgs_in_window: 30,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
            ];
            // Room 10: person 20 (10 msgs), person 10 (10 msgs -> tie-break wins!), person 5 (5 msgs).
            // Room 20: person 30 (15 msgs).
            let people = seq![
                PersonObs { account: 1, person: 20, room: 10, msgs_in_window: 10 },
                PersonObs { account: 1, person: 10, room: 10, msgs_in_window: 10 },
                PersonObs { account: 1, person: 5, room: 10, msgs_in_window: 5 },
                PersonObs { account: 1, person: 30, room: 20, msgs_in_window: 15 },
            ];
            let f_per_room_1 = FilterModel {
                account: None,
                window: ActivityWindow::Days7,
                show_hierarchy: false,
                show_people: true,
                max_people_per_room: 1,
                max_people_total: 10,
                kept: Seq::empty(),
            };
            let f_total_1 = FilterModel {
                account: None,
                window: ActivityWindow::Days7,
                show_hierarchy: false,
                show_people: true,
                max_people_per_room: 1,
                max_people_total: 1,
                kept: Seq::empty(),
            };
            let f_hidden = FilterModel {
                account: None,
                window: ActivityWindow::Days7,
                show_hierarchy: false,
                show_people: false,
                max_people_per_room: 12,
                max_people_total: 400,
                kept: Seq::empty(),
            };
            // Under max_people_per_room == 1, total == 10:
            // Room 10 keeps person 10 (beats 20 by lower id, beats 5 by higher msgs);
            // Room 20 keeps person 30.
            &&& spec_emitted_person(accounts, rooms, people, f_per_room_1, 10)
            &&& !spec_emitted_person(accounts, rooms, people, f_per_room_1, 20)
            &&& !spec_emitted_person(accounts, rooms, people, f_per_room_1, 5)
            &&& spec_emitted_person(
                accounts,
                rooms,
                people,
                f_per_room_1,
                30,
            )
            // Under max_people_per_room == 1, total == 1:
            // Person 30 (15 msgs) beats Person 10 (10 msgs).
            &&& spec_emitted_person(accounts, rooms, people, f_total_1, 30)
            &&& !spec_emitted_person(accounts, rooms, people, f_total_1, 10)
            &&& !spec_emitted_person_edge(accounts, rooms, people, f_total_1, 10, 10)
            &&& spec_emitted_person_edge(
                accounts,
                rooms,
                people,
                f_total_1,
                30,
                20,
            )
            // Under show_people == false: no person, account edge still emitted.
            &&& !spec_emitted_person(accounts, rooms, people, f_hidden, 10)
            &&& !spec_emitted_person(accounts, rooms, people, f_hidden, 30)
            &&& spec_emitted_account_edge(accounts, rooms, f_hidden, 1, 10)
        }),
{
    let accounts = seq![AccountObs { account: 1, user_id: 100 }];
    let rooms = seq![
        RoomObsModel {
            account: 1,
            room: 10,
            is_space: false,
            members: 10,
            msgs_in_window: 30,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 1,
            room: 20,
            is_space: false,
            members: 10,
            msgs_in_window: 30,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
    ];
    let people = seq![
        PersonObs { account: 1, person: 20, room: 10, msgs_in_window: 10 },
        PersonObs { account: 1, person: 10, room: 10, msgs_in_window: 10 },
        PersonObs { account: 1, person: 5, room: 10, msgs_in_window: 5 },
        PersonObs { account: 1, person: 30, room: 20, msgs_in_window: 15 },
    ];
    let f_per_room_1 = FilterModel {
        account: None,
        window: ActivityWindow::Days7,
        show_hierarchy: false,
        show_people: true,
        max_people_per_room: 1,
        max_people_total: 10,
        kept: Seq::empty(),
    };
    let f_total_1 = FilterModel {
        account: None,
        window: ActivityWindow::Days7,
        show_hierarchy: false,
        show_people: true,
        max_people_per_room: 1,
        max_people_total: 1,
        kept: Seq::empty(),
    };
    assert(accounts[0].account == 1 && accounts[0].user_id == 100);
    assert(rooms[0].room == 10 && rooms[1].room == 20);
    assert(spec_account_observes_room(accounts, rooms, 1, 10));
    assert(spec_account_observes_room(accounts, rooms, 1, 20));
    assert(people[0].person == 20 && people[1].person == 10 && people[2].person == 5
        && people[3].person == 30);
    lemma_people_ids_set_members(people);
    lemma_room_ids_set_members(rooms);
    assert(spec_person_room_msgs(accounts, rooms, people, 20, 10) == 10) by {
        reveal_with_fuel(spec_person_room_msgs, 5);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 10, 10) == 10) by {
        reveal_with_fuel(spec_person_room_msgs, 5);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 5, 10) == 5) by {
        reveal_with_fuel(spec_person_room_msgs, 5);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 30, 20) == 15) by {
        reveal_with_fuel(spec_person_room_msgs, 5);
    }
    assert(spec_person_cand_rooms(accounts, rooms, people, f_per_room_1, 10)
        =~= Set::empty().insert(10u64));
    assert(spec_person_cand_rooms(accounts, rooms, people, f_per_room_1, 20)
        =~= Set::empty().insert(10u64));
    assert(spec_person_cand_rooms(accounts, rooms, people, f_per_room_1, 5) =~= Set::empty().insert(
        10u64,
    ));
    assert(spec_person_cand_rooms(accounts, rooms, people, f_per_room_1, 30)
        =~= Set::empty().insert(20u64));
    // Stage 1 outranking sets under f_per_room_1.
    assert(spec_room_outranking_set(accounts, rooms, people, f_per_room_1, 10, 10)
        =~= Set::empty());
    assert(spec_room_outranking_set(accounts, rooms, people, f_per_room_1, 10, 20)
        =~= Set::empty().insert(10u64));
    assert(spec_room_outranking_set(accounts, rooms, people, f_per_room_1, 10, 5)
        =~= Set::empty().insert(10u64).insert(20u64));
    assert(spec_room_outranking_set(accounts, rooms, people, f_per_room_1, 20, 30)
        =~= Set::empty());
    assert(spec_stage1_edge(accounts, rooms, people, f_per_room_1, 10, 10));
    assert(!spec_stage1_edge(accounts, rooms, people, f_per_room_1, 20, 10));
    assert(!spec_stage1_edge(accounts, rooms, people, f_per_room_1, 5, 10));
    assert(spec_stage1_edge(accounts, rooms, people, f_per_room_1, 30, 20));
    lemma_cand_person_msgs_one(accounts, rooms, people, f_per_room_1, 10, 10);
    assert(spec_cand_person_msgs(accounts, rooms, people, f_per_room_1, 10) == 10);
    lemma_cand_person_msgs_one(accounts, rooms, people, f_per_room_1, 30, 20);
    assert(spec_cand_person_msgs(accounts, rooms, people, f_per_room_1, 30) == 15);
    assert(spec_total_outranking_set(accounts, rooms, people, f_per_room_1, 30) =~= Set::empty());
    assert(spec_total_outranking_set(accounts, rooms, people, f_per_room_1, 10)
        =~= Set::empty().insert(30u64));
    // Stage 1 and Stage 2 under f_total_1.
    assert(spec_person_cand_rooms(accounts, rooms, people, f_total_1, 10) =~= Set::empty().insert(
        10u64,
    ));
    assert(spec_person_cand_rooms(accounts, rooms, people, f_total_1, 20) =~= Set::empty().insert(
        10u64,
    ));
    assert(spec_person_cand_rooms(accounts, rooms, people, f_total_1, 5) =~= Set::empty().insert(
        10u64,
    ));
    assert(spec_person_cand_rooms(accounts, rooms, people, f_total_1, 30) =~= Set::empty().insert(
        20u64,
    ));
    assert(spec_room_outranking_set(accounts, rooms, people, f_total_1, 10, 10) =~= Set::empty());
    assert(spec_room_outranking_set(accounts, rooms, people, f_total_1, 10, 20)
        =~= Set::empty().insert(10u64));
    assert(spec_room_outranking_set(accounts, rooms, people, f_total_1, 10, 5)
        =~= Set::empty().insert(10u64).insert(20u64));
    assert(spec_room_outranking_set(accounts, rooms, people, f_total_1, 20, 30) =~= Set::empty());
    assert(spec_stage1_edge(accounts, rooms, people, f_total_1, 10, 10));
    assert(spec_stage1_edge(accounts, rooms, people, f_total_1, 30, 20));
    lemma_cand_person_msgs_one(accounts, rooms, people, f_total_1, 10, 10);
    assert(spec_cand_person_msgs(accounts, rooms, people, f_total_1, 10) == 10);
    lemma_cand_person_msgs_one(accounts, rooms, people, f_total_1, 30, 20);
    assert(spec_cand_person_msgs(accounts, rooms, people, f_total_1, 30) == 15);
    assert(spec_total_outranking_set(accounts, rooms, people, f_total_1, 30) =~= Set::empty());
    assert(spec_total_outranking_set(accounts, rooms, people, f_total_1, 10)
        =~= Set::empty().insert(30u64));
}

/// NM-8 in values (Stage-2 sum vs. peak, cross-room preservation, and zero
/// caps): a person present in two rooms is ranked by the sum of both (not by
/// the peak, by which Person 30 would come before Person 10, D1273), emitted people keep edges to both rooms, and setting `max_people_per_room == 0`
/// or `max_people_total == 0` emits zero people.
pub proof fn lemma_nm8_stage2_multiroom_and_zero_caps_in_values()
    ensures
        ({
            let accounts = seq![AccountObs { account: 1, user_id: 100 }];
            let rooms = seq![
                RoomObsModel {
                    account: 1,
                    room: 10,
                    is_space: false,
                    members: 10,
                    msgs_in_window: 30,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 1,
                    room: 20,
                    is_space: false,
                    members: 10,
                    msgs_in_window: 30,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
            ];
            // Room 10 Stage 1 (cap 2): keeps person 20 (20) & person 10 (10), drops person 30 (5).
            // Room 20 Stage 1 (cap 2): keeps person 30 (15) & person 10 (10), drops person 20 (5).
            // Stage 2 (cap 2): together 20 -> 25, 10 -> 20, 30 -> 20, so 30 is dropped by its id,
            // and emitted people 20 & 10 keep ALL candidate edges (including (20, 20)).
            let people = seq![
                PersonObs { account: 1, person: 20, room: 10, msgs_in_window: 20 },
                PersonObs { account: 1, person: 10, room: 10, msgs_in_window: 10 },
                PersonObs { account: 1, person: 30, room: 10, msgs_in_window: 5 },
                PersonObs { account: 1, person: 30, room: 20, msgs_in_window: 15 },
                PersonObs { account: 1, person: 10, room: 20, msgs_in_window: 10 },
                PersonObs { account: 1, person: 20, room: 20, msgs_in_window: 5 },
            ];
            let f_2_2 = FilterModel {
                account: None,
                window: ActivityWindow::Days7,
                show_hierarchy: false,
                show_people: true,
                max_people_per_room: 2,
                max_people_total: 2,
                kept: Seq::empty(),
            };
            let f_zero_room = FilterModel {
                account: None,
                window: ActivityWindow::Days7,
                show_hierarchy: false,
                show_people: true,
                max_people_per_room: 0,
                max_people_total: 10,
                kept: Seq::empty(),
            };
            let f_zero_total = FilterModel {
                account: None,
                window: ActivityWindow::Days7,
                show_hierarchy: false,
                show_people: true,
                max_people_per_room: 10,
                max_people_total: 0,
                kept: Seq::empty(),
            };
            &&& spec_cand_person_msgs(accounts, rooms, people, f_2_2, 10) == 20
            &&& spec_cand_person_msgs(accounts, rooms, people, f_2_2, 20) == 25
            &&& spec_cand_person_msgs(accounts, rooms, people, f_2_2, 30) == 20
            &&& spec_emitted_person(accounts, rooms, people, f_2_2, 20)
            &&& spec_emitted_person(accounts, rooms, people, f_2_2, 10)
            &&& !spec_emitted_person(accounts, rooms, people, f_2_2, 30)
            &&& spec_emitted_person_edge(accounts, rooms, people, f_2_2, 20, 10)
            &&& spec_emitted_person_edge(accounts, rooms, people, f_2_2, 20, 20)
            &&& spec_emitted_person_edge(accounts, rooms, people, f_2_2, 10, 10)
            &&& spec_emitted_person_edge(accounts, rooms, people, f_2_2, 10, 20)
            &&& !spec_emitted_person(accounts, rooms, people, f_zero_room, 10)
            &&& !spec_emitted_person(accounts, rooms, people, f_zero_room, 20)
            &&& !spec_emitted_person(accounts, rooms, people, f_zero_room, 30)
            &&& !spec_emitted_person(accounts, rooms, people, f_zero_total, 10)
            &&& !spec_emitted_person(accounts, rooms, people, f_zero_total, 20)
            &&& !spec_emitted_person(accounts, rooms, people, f_zero_total, 30)
        }),
{
    let accounts = seq![AccountObs { account: 1, user_id: 100 }];
    let rooms = seq![
        RoomObsModel {
            account: 1,
            room: 10,
            is_space: false,
            members: 10,
            msgs_in_window: 30,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 1,
            room: 20,
            is_space: false,
            members: 10,
            msgs_in_window: 30,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
    ];
    let people = seq![
        PersonObs { account: 1, person: 20, room: 10, msgs_in_window: 20 },
        PersonObs { account: 1, person: 10, room: 10, msgs_in_window: 10 },
        PersonObs { account: 1, person: 30, room: 10, msgs_in_window: 5 },
        PersonObs { account: 1, person: 30, room: 20, msgs_in_window: 15 },
        PersonObs { account: 1, person: 10, room: 20, msgs_in_window: 10 },
        PersonObs { account: 1, person: 20, room: 20, msgs_in_window: 5 },
    ];
    let f_2_2 = FilterModel {
        account: None,
        window: ActivityWindow::Days7,
        show_hierarchy: false,
        show_people: true,
        max_people_per_room: 2,
        max_people_total: 2,
        kept: Seq::empty(),
    };
    assert(accounts[0].account == 1 && accounts[0].user_id == 100);
    assert(rooms[0].room == 10 && rooms[1].room == 20);
    assert(spec_account_observes_room(accounts, rooms, 1, 10));
    assert(spec_account_observes_room(accounts, rooms, 1, 20));
    assert(people[0].person == 20 && people[1].person == 10 && people[2].person == 30);
    assert(people[3].person == 30 && people[4].person == 10 && people[5].person == 20);
    lemma_people_ids_set_members(people);
    lemma_room_ids_set_members(rooms);
    assert(spec_person_room_msgs(accounts, rooms, people, 20, 10) == 20) by {
        reveal_with_fuel(spec_person_room_msgs, 7);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 10, 10) == 10) by {
        reveal_with_fuel(spec_person_room_msgs, 7);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 30, 10) == 5) by {
        reveal_with_fuel(spec_person_room_msgs, 7);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 30, 20) == 15) by {
        reveal_with_fuel(spec_person_room_msgs, 7);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 10, 20) == 10) by {
        reveal_with_fuel(spec_person_room_msgs, 7);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 20, 20) == 5) by {
        reveal_with_fuel(spec_person_room_msgs, 7);
    }
    assert(spec_person_cand_rooms(accounts, rooms, people, f_2_2, 10) =~= Set::empty().insert(
        10u64,
    ).insert(20u64));
    assert(spec_person_cand_rooms(accounts, rooms, people, f_2_2, 20) =~= Set::empty().insert(
        10u64,
    ).insert(20u64));
    assert(spec_person_cand_rooms(accounts, rooms, people, f_2_2, 30) =~= Set::empty().insert(
        10u64,
    ).insert(20u64));
    assert(spec_room_outranking_set(accounts, rooms, people, f_2_2, 10, 20) =~= Set::empty());
    assert(spec_room_outranking_set(accounts, rooms, people, f_2_2, 10, 10) =~= Set::empty().insert(
        20u64,
    ));
    assert(spec_room_outranking_set(accounts, rooms, people, f_2_2, 10, 30) =~= Set::empty().insert(
        20u64,
    ).insert(10u64));
    assert(spec_room_outranking_set(accounts, rooms, people, f_2_2, 20, 30) =~= Set::empty());
    assert(spec_room_outranking_set(accounts, rooms, people, f_2_2, 20, 10) =~= Set::empty().insert(
        30u64,
    ));
    assert(spec_room_outranking_set(accounts, rooms, people, f_2_2, 20, 20) =~= Set::empty().insert(
        30u64,
    ).insert(10u64));
    assert(spec_stage1_edge(accounts, rooms, people, f_2_2, 20, 10));
    assert(spec_stage1_edge(accounts, rooms, people, f_2_2, 10, 10));
    assert(!spec_stage1_edge(accounts, rooms, people, f_2_2, 30, 10));
    assert(spec_stage1_edge(accounts, rooms, people, f_2_2, 30, 20));
    assert(spec_stage1_edge(accounts, rooms, people, f_2_2, 10, 20));
    assert(!spec_stage1_edge(accounts, rooms, people, f_2_2, 20, 20));
    lemma_cand_person_msgs_two(accounts, rooms, people, f_2_2, 10, 10, 20);
    assert(spec_cand_person_msgs(accounts, rooms, people, f_2_2, 10) == 20);
    lemma_cand_person_msgs_two(accounts, rooms, people, f_2_2, 20, 10, 20);
    assert(spec_cand_person_msgs(accounts, rooms, people, f_2_2, 20) == 25);
    lemma_cand_person_msgs_two(accounts, rooms, people, f_2_2, 30, 10, 20);
    assert(spec_cand_person_msgs(accounts, rooms, people, f_2_2, 30) == 20);
    assert(spec_total_outranking_set(accounts, rooms, people, f_2_2, 20) =~= Set::empty());
    assert(spec_total_outranking_set(accounts, rooms, people, f_2_2, 10) =~= Set::empty().insert(
        20u64,
    ));
    assert(spec_total_outranking_set(accounts, rooms, people, f_2_2, 30) =~= Set::empty().insert(
        20u64,
    ).insert(10u64));
}

/// NM-8 in values (D1071): cross-room edges of an emitted person survive even
/// when another room's Stage-1 cap dropped that person, AND their candidate
/// activity includes that Stage-1-dropped room (so Person 20 with 80 msgs
/// in Room 10 and 1 msg in Room 20 beats Person 30 with 10 msgs in Room 30).
pub proof fn lemma_nm8_cross_room_edges_preserved_in_values()
    ensures
        ({
            let accounts = seq![AccountObs { account: 1, user_id: 100 }];
            let rooms = seq![
                RoomObsModel {
                    account: 1,
                    room: 10,
                    is_space: false,
                    members: 50,
                    msgs_in_window: 100,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 1,
                    room: 20,
                    is_space: false,
                    members: 2,
                    msgs_in_window: 5,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 1,
                    room: 30,
                    is_space: false,
                    members: 10,
                    msgs_in_window: 10,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
            ];
            let people = seq![
                PersonObs { account: 1, person: 50, room: 10, msgs_in_window: 100 },
                PersonObs { account: 1, person: 20, room: 10, msgs_in_window: 80 },
                PersonObs { account: 1, person: 20, room: 20, msgs_in_window: 1 },
                PersonObs { account: 1, person: 30, room: 30, msgs_in_window: 10 },
            ];
            let f_1_2 = FilterModel {
                account: None,
                window: ActivityWindow::Days7,
                show_hierarchy: false,
                show_people: true,
                max_people_per_room: 1,
                max_people_total: 2,
                kept: Seq::empty(),
            };
            &&& spec_stage1_edge(accounts, rooms, people, f_1_2, 50, 10)
            &&& !spec_stage1_edge(accounts, rooms, people, f_1_2, 20, 10)
            &&& spec_stage1_edge(accounts, rooms, people, f_1_2, 20, 20)
            &&& spec_stage1_edge(accounts, rooms, people, f_1_2, 30, 30)
            &&& spec_cand_person_msgs(accounts, rooms, people, f_1_2, 20) == 81
            &&& spec_cand_person_msgs(accounts, rooms, people, f_1_2, 30) == 10
            &&& spec_emitted_person(accounts, rooms, people, f_1_2, 50)
            &&& spec_emitted_person(accounts, rooms, people, f_1_2, 20)
            &&& !spec_emitted_person(accounts, rooms, people, f_1_2, 30)
            &&& spec_emitted_person_edge(accounts, rooms, people, f_1_2, 20, 10)
            &&& spec_emitted_person_edge(accounts, rooms, people, f_1_2, 20, 20)
        }),
{
    let accounts = seq![AccountObs { account: 1, user_id: 100 }];
    let rooms = seq![
        RoomObsModel {
            account: 1,
            room: 10,
            is_space: false,
            members: 50,
            msgs_in_window: 100,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 1,
            room: 20,
            is_space: false,
            members: 2,
            msgs_in_window: 5,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 1,
            room: 30,
            is_space: false,
            members: 10,
            msgs_in_window: 10,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
    ];
    let people = seq![
        PersonObs { account: 1, person: 50, room: 10, msgs_in_window: 100 },
        PersonObs { account: 1, person: 20, room: 10, msgs_in_window: 80 },
        PersonObs { account: 1, person: 20, room: 20, msgs_in_window: 1 },
        PersonObs { account: 1, person: 30, room: 30, msgs_in_window: 10 },
    ];
    let f_1_2 = FilterModel {
        account: None,
        window: ActivityWindow::Days7,
        show_hierarchy: false,
        show_people: true,
        max_people_per_room: 1,
        max_people_total: 2,
        kept: Seq::empty(),
    };
    assert(accounts[0].account == 1 && accounts[0].user_id == 100);
    assert(rooms[0].room == 10 && rooms[1].room == 20 && rooms[2].room == 30);
    assert(spec_account_observes_room(accounts, rooms, 1, 10));
    assert(spec_account_observes_room(accounts, rooms, 1, 20));
    assert(spec_account_observes_room(accounts, rooms, 1, 30));
    assert(people[0].person == 50 && people[1].person == 20 && people[2].person == 20
        && people[3].person == 30);
    lemma_people_ids_set_members(people);
    lemma_room_ids_set_members(rooms);
    assert(spec_person_room_msgs(accounts, rooms, people, 50, 10) == 100) by {
        reveal_with_fuel(spec_person_room_msgs, 5);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 20, 10) == 80) by {
        reveal_with_fuel(spec_person_room_msgs, 5);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 20, 20) == 1) by {
        reveal_with_fuel(spec_person_room_msgs, 5);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 30, 30) == 10) by {
        reveal_with_fuel(spec_person_room_msgs, 5);
    }
    assert(spec_person_cand_rooms(accounts, rooms, people, f_1_2, 50) =~= Set::empty().insert(
        10u64,
    ));
    assert(spec_person_cand_rooms(accounts, rooms, people, f_1_2, 20) =~= Set::empty().insert(
        10u64,
    ).insert(20u64));
    assert(spec_person_cand_rooms(accounts, rooms, people, f_1_2, 30) =~= Set::empty().insert(
        30u64,
    ));
    assert(spec_room_outranking_set(accounts, rooms, people, f_1_2, 10, 50) =~= Set::empty());
    assert(spec_room_outranking_set(accounts, rooms, people, f_1_2, 10, 20) =~= Set::empty().insert(
        50u64,
    ));
    assert(spec_room_outranking_set(accounts, rooms, people, f_1_2, 20, 20) =~= Set::empty());
    assert(spec_room_outranking_set(accounts, rooms, people, f_1_2, 30, 30) =~= Set::empty());
    assert(spec_stage1_edge(accounts, rooms, people, f_1_2, 50, 10));
    assert(!spec_stage1_edge(accounts, rooms, people, f_1_2, 20, 10));
    assert(spec_stage1_edge(accounts, rooms, people, f_1_2, 20, 20));
    assert(spec_stage1_edge(accounts, rooms, people, f_1_2, 30, 30));
    lemma_cand_person_msgs_one(accounts, rooms, people, f_1_2, 50, 10);
    assert(spec_cand_person_msgs(accounts, rooms, people, f_1_2, 50) == 100);
    lemma_cand_person_msgs_two(accounts, rooms, people, f_1_2, 20, 10, 20);
    assert(spec_cand_person_msgs(accounts, rooms, people, f_1_2, 20) == 81);
    lemma_cand_person_msgs_one(accounts, rooms, people, f_1_2, 30, 30);
    assert(spec_cand_person_msgs(accounts, rooms, people, f_1_2, 30) == 10);
    assert(spec_total_outranking_set(accounts, rooms, people, f_1_2, 50) =~= Set::empty());
    assert(spec_total_outranking_set(accounts, rooms, people, f_1_2, 20) =~= Set::empty().insert(
        50u64,
    ));
    assert(spec_total_outranking_set(accounts, rooms, people, f_1_2, 30) =~= Set::empty().insert(
        50u64,
    ).insert(20u64));
}

/// NM-8 in values (D1273): a person's rooms count together, each once however
/// many accounts see it, so 6 and 6 come before 10 in one room; who is kept
/// ranks before both with a single message; and keeping somebody who is not
/// there changes nothing.
#[verifier::spinoff_prover]
pub proof fn lemma_nm8_totals_and_kept_in_values()
    ensures
        ({
            let accounts = seq![
                AccountObs { account: 1, user_id: 100 },
                AccountObs { account: 2, user_id: 200 },
            ];
            let rooms = seq![
                RoomObsModel {
                    account: 1,
                    room: 10,
                    is_space: false,
                    members: 9,
                    msgs_in_window: 20,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 2,
                    room: 10,
                    is_space: false,
                    members: 9,
                    msgs_in_window: 20,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 1,
                    room: 20,
                    is_space: false,
                    members: 9,
                    msgs_in_window: 20,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 1,
                    room: 30,
                    is_space: false,
                    members: 9,
                    msgs_in_window: 20,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
            ];
            let people = seq![
                PersonObs { account: 1, person: 40, room: 10, msgs_in_window: 6 },
                PersonObs { account: 2, person: 40, room: 10, msgs_in_window: 4 },
                PersonObs { account: 1, person: 40, room: 20, msgs_in_window: 6 },
                PersonObs { account: 1, person: 50, room: 30, msgs_in_window: 10 },
                PersonObs { account: 1, person: 60, room: 30, msgs_in_window: 1 },
                PersonObs { account: 1, person: 40, room: 99, msgs_in_window: 100 },
            ];
            let f_none = FilterModel {
                account: None,
                window: ActivityWindow::Days7,
                show_hierarchy: false,
                show_people: true,
                max_people_per_room: 1,
                max_people_total: 1,
                kept: Seq::empty(),
            };
            let f_60 = FilterModel {
                account: None,
                window: ActivityWindow::Days7,
                show_hierarchy: false,
                show_people: true,
                max_people_per_room: 1,
                max_people_total: 1,
                kept: seq![60],
            };
            let f_99 = FilterModel {
                account: None,
                window: ActivityWindow::Days7,
                show_hierarchy: false,
                show_people: true,
                max_people_per_room: 1,
                max_people_total: 1,
                kept: seq![99],
            };
            &&& spec_cand_person_msgs(accounts, rooms, people, f_none, 40) == 12
            &&& spec_cand_person_msgs(accounts, rooms, people, f_none, 50) == 10
            &&& spec_emitted_person(accounts, rooms, people, f_none, 40)
            &&& !spec_emitted_person(accounts, rooms, people, f_none, 50)
            &&& !spec_emitted_person(accounts, rooms, people, f_none, 60)
            &&& spec_emitted_person(accounts, rooms, people, f_60, 60)
            &&& spec_emitted_person_edge(accounts, rooms, people, f_60, 60, 30)
            &&& !spec_emitted_person(accounts, rooms, people, f_60, 40)
            &&& !spec_emitted_person(accounts, rooms, people, f_60, 50)
            &&& spec_emitted_person(accounts, rooms, people, f_99, 40)
            &&& !spec_emitted_person(accounts, rooms, people, f_99, 50)
            &&& !spec_emitted_person(accounts, rooms, people, f_99, 60)
            &&& !spec_emitted_person(
                accounts,
                rooms,
                people,
                f_99,
                99,
            )
            // The most a number holds, where the sum is more.
            &&& spec_saturated(18446744073709551616) == 18446744073709551615
            &&& spec_saturated(18446744073709551615) == 18446744073709551615
        }),
{
    let accounts = seq![
        AccountObs { account: 1, user_id: 100 },
        AccountObs { account: 2, user_id: 200 },
    ];
    let rooms = seq![
        RoomObsModel {
            account: 1,
            room: 10,
            is_space: false,
            members: 9,
            msgs_in_window: 20,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 2,
            room: 10,
            is_space: false,
            members: 9,
            msgs_in_window: 20,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 1,
            room: 20,
            is_space: false,
            members: 9,
            msgs_in_window: 20,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 1,
            room: 30,
            is_space: false,
            members: 9,
            msgs_in_window: 20,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
    ];
    let people = seq![
        PersonObs { account: 1, person: 40, room: 10, msgs_in_window: 6 },
        PersonObs { account: 2, person: 40, room: 10, msgs_in_window: 4 },
        PersonObs { account: 1, person: 40, room: 20, msgs_in_window: 6 },
        PersonObs { account: 1, person: 50, room: 30, msgs_in_window: 10 },
        PersonObs { account: 1, person: 60, room: 30, msgs_in_window: 1 },
        PersonObs { account: 1, person: 40, room: 99, msgs_in_window: 100 },
    ];
    let f_none = FilterModel {
        account: None,
        window: ActivityWindow::Days7,
        show_hierarchy: false,
        show_people: true,
        max_people_per_room: 1,
        max_people_total: 1,
        kept: Seq::empty(),
    };
    let f_60 = FilterModel {
        account: None,
        window: ActivityWindow::Days7,
        show_hierarchy: false,
        show_people: true,
        max_people_per_room: 1,
        max_people_total: 1,
        kept: seq![60],
    };
    let f_99 = FilterModel {
        account: None,
        window: ActivityWindow::Days7,
        show_hierarchy: false,
        show_people: true,
        max_people_per_room: 1,
        max_people_total: 1,
        kept: seq![99],
    };
    assert(accounts[0].account == 1 && accounts[1].account == 2);
    assert(accounts[0].user_id == 100 && accounts[1].user_id == 200);
    assert(rooms[0].room == 10 && rooms[1].room == 10 && rooms[2].room == 20 && rooms[3].room
        == 30);
    assert(rooms[1].account == 2);
    assert(spec_account_observes_room(accounts, rooms, 1, 10));
    assert(spec_account_observes_room(accounts, rooms, 2, 10));
    assert(spec_account_observes_room(accounts, rooms, 1, 20));
    assert(spec_account_observes_room(accounts, rooms, 1, 30));
    assert(people[0].person == 40 && people[1].person == 40 && people[2].person == 40);
    assert(people[3].person == 50 && people[4].person == 60);
    assert(people[5].person == 40 && people[5].room == 99);
    assert(!spec_account_observes_room(accounts, rooms, 1, 99));
    lemma_people_ids_set_members(people);
    lemma_room_ids_set_members(rooms);
    assert(spec_person_room_msgs(accounts, rooms, people, 40, 10) == 6) by {
        reveal_with_fuel(spec_person_room_msgs, 7);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 40, 20) == 6) by {
        reveal_with_fuel(spec_person_room_msgs, 7);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 50, 30) == 10) by {
        reveal_with_fuel(spec_person_room_msgs, 7);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 60, 30) == 1) by {
        reveal_with_fuel(spec_person_room_msgs, 7);
    }
    assert(spec_person_cand_rooms(accounts, rooms, people, f_none, 40) =~= Set::empty().insert(
        10u64,
    ).insert(20u64));
    lemma_cand_person_msgs_two(accounts, rooms, people, f_none, 40, 10, 20);
    assert(spec_person_cand_rooms(accounts, rooms, people, f_none, 50) =~= Set::empty().insert(
        30u64,
    ));
    lemma_cand_person_msgs_one(accounts, rooms, people, f_none, 50, 30);
    assert(spec_person_cand_rooms(accounts, rooms, people, f_none, 60) =~= Set::empty().insert(
        30u64,
    ));
    lemma_cand_person_msgs_one(accounts, rooms, people, f_none, 60, 30);
    assert(spec_room_outranking_set(accounts, rooms, people, f_none, 10, 40) =~= Set::empty());
    assert(spec_room_outranking_set(accounts, rooms, people, f_none, 30, 50) =~= Set::empty());
    assert(spec_room_outranking_set(accounts, rooms, people, f_none, 30, 60)
        =~= Set::empty().insert(50u64));
    assert(spec_stage1_edge(accounts, rooms, people, f_none, 40, 10));
    assert(spec_stage1_edge(accounts, rooms, people, f_none, 50, 30));
    assert(!spec_stage1_edge(accounts, rooms, people, f_none, 60, 30));
    assert(spec_total_outranking_set(accounts, rooms, people, f_none, 40) =~= Set::empty());
    assert(spec_total_outranking_set(accounts, rooms, people, f_none, 50) =~= Set::empty().insert(
        40u64,
    ));
    assert(spec_person_cand_rooms(accounts, rooms, people, f_60, 40) =~= Set::empty().insert(
        10u64,
    ).insert(20u64));
    lemma_cand_person_msgs_two(accounts, rooms, people, f_60, 40, 10, 20);
    assert(spec_person_cand_rooms(accounts, rooms, people, f_60, 50) =~= Set::empty().insert(
        30u64,
    ));
    lemma_cand_person_msgs_one(accounts, rooms, people, f_60, 50, 30);
    assert(spec_person_cand_rooms(accounts, rooms, people, f_60, 60) =~= Set::empty().insert(
        30u64,
    ));
    lemma_cand_person_msgs_one(accounts, rooms, people, f_60, 60, 30);
    assert(f_60.kept[0] == 60);
    assert(f_60.kept.contains(60));
    assert(spec_room_outranking_set(accounts, rooms, people, f_60, 10, 40) =~= Set::empty());
    assert(spec_room_outranking_set(accounts, rooms, people, f_60, 30, 50) =~= Set::empty().insert(
        60u64,
    ));
    assert(spec_room_outranking_set(accounts, rooms, people, f_60, 30, 60) =~= Set::empty());
    assert(spec_stage1_edge(accounts, rooms, people, f_60, 40, 10));
    assert(!spec_stage1_edge(accounts, rooms, people, f_60, 50, 30));
    assert(spec_stage1_edge(accounts, rooms, people, f_60, 60, 30));
    assert(people[4].room == 30);
    assert(spec_total_outranking_set(accounts, rooms, people, f_60, 60) =~= Set::empty());
    assert(spec_total_outranking_set(accounts, rooms, people, f_60, 40) =~= Set::empty().insert(
        60u64,
    ));
    assert(FilterModel { kept: Seq::empty(), ..f_99 } == f_none);
    assert forall|who: u64| #[trigger]
        spec_emitted_person(accounts, rooms, people, f_99, who) == spec_emitted_person(
            accounts,
            rooms,
            people,
            f_none,
            who,
        ) by {
        lemma_nm8_kept_elsewhere_changes_nothing(accounts, rooms, people, f_99, who);
    }
}

/// NM-8 (D1273, D1298): keeping people who are in no room on the map changes
/// nothing for anybody.
pub proof fn lemma_nm8_kept_elsewhere_changes_nothing(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    person: u64,
)
    requires
        forall|k: u64, r: u64| #[trigger]
            spec_cand_person_edge(accounts, rooms, people, filter, k, r) ==> !filter.kept.contains(
                k,
            ),
    ensures
        spec_emitted_person(accounts, rooms, people, filter, person) == spec_emitted_person(
            accounts,
            rooms,
            people,
            FilterModel { kept: Seq::empty(), ..filter },
            person,
        ),
{
    lemma_nm8_kept_as_a_set(accounts, rooms, people, filter, Seq::empty(), person);
}

/// NM-8 (D1298): only who of those in a room on the map is kept counts. In which
/// order they are named, how often, and who else is named changes nothing for
/// anybody.
pub proof fn lemma_nm8_kept_as_a_set(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    kept: Seq<u64>,
    person: u64,
)
    requires
        forall|q: u64, r: u64| #[trigger]
            spec_cand_person_edge(accounts, rooms, people, filter, q, r) ==> filter.kept.contains(q)
                == kept.contains(q),
    ensures
        spec_emitted_person(accounts, rooms, people, filter, person) == spec_emitted_person(
            accounts,
            rooms,
            people,
            FilterModel { kept, ..filter },
            person,
        ),
{
    let other = FilterModel { kept, ..filter };
    assert forall|q: u64, r: u64| #[trigger]
        spec_cand_person_edge(accounts, rooms, people, filter, q, r) == spec_cand_person_edge(
            accounts,
            rooms,
            people,
            other,
            q,
            r,
        ) by {}
    assert forall|q: u64| #[trigger]
        spec_person_cand_room_count(accounts, rooms, people, filter, q)
            == spec_person_cand_room_count(accounts, rooms, people, other, q) by {
        assert(spec_person_cand_rooms(accounts, rooms, people, filter, q)
            =~= spec_person_cand_rooms(accounts, rooms, people, other, q));
    }
    assert forall|q: u64| #[trigger]
        spec_cand_person_msgs(accounts, rooms, people, filter, q) == spec_cand_person_msgs(
            accounts,
            rooms,
            people,
            other,
            q,
        ) by {
        lemma_total_prefix_ignores_kept(accounts, rooms, people, filter, q, people.len() as int);
        lemma_total_prefix_ignores_kept(accounts, rooms, people, other, q, people.len() as int);
        assert(FilterModel { kept: Seq::empty(), ..other } == FilterModel {
            kept: Seq::empty(),
            ..filter
        });
    }
    assert forall|q: u64, r: u64| #[trigger]
        spec_stage1_edge(accounts, rooms, people, filter, q, r) == spec_stage1_edge(
            accounts,
            rooms,
            people,
            other,
            q,
            r,
        ) by {
        if spec_cand_person_edge(accounts, rooms, people, filter, q, r) {
            assert forall|x: u64|
                spec_room_outranking_set(accounts, rooms, people, filter, r, q).contains(x)
                    == spec_room_outranking_set(accounts, rooms, people, other, r, q).contains(
                    x,
                ) by {
                assert(spec_cand_person_edge(accounts, rooms, people, filter, x, r)
                    == spec_cand_person_edge(accounts, rooms, people, other, x, r));
            }
            assert(spec_room_outranking_set(accounts, rooms, people, filter, r, q)
                =~= spec_room_outranking_set(accounts, rooms, people, other, r, q));
        }
    }
    assert forall|q: u64| #[trigger]
        spec_stage1_person(accounts, rooms, people, filter, q) == spec_stage1_person(
            accounts,
            rooms,
            people,
            other,
            q,
        ) by {
        if spec_stage1_person(accounts, rooms, people, filter, q) {
            let k = choose|k: int|
                0 <= k < people.len() && spec_stage1_edge(
                    accounts,
                    rooms,
                    people,
                    filter,
                    q,
                    (#[trigger] people[k]).room,
                );
            assert(spec_stage1_edge(accounts, rooms, people, other, q, people[k].room));
        }
        if spec_stage1_person(accounts, rooms, people, other, q) {
            let k = choose|k: int|
                0 <= k < people.len() && spec_stage1_edge(
                    accounts,
                    rooms,
                    people,
                    other,
                    q,
                    (#[trigger] people[k]).room,
                );
            assert(spec_stage1_edge(accounts, rooms, people, filter, q, people[k].room));
        }
    }
    if spec_stage1_person(accounts, rooms, people, filter, person) {
        assert forall|q: u64| #[trigger]
            spec_stage1_person(accounts, rooms, people, filter, q) implies filter.kept.contains(q)
            == kept.contains(q) by {
            let k = choose|k: int|
                0 <= k < people.len() && spec_stage1_edge(
                    accounts,
                    rooms,
                    people,
                    filter,
                    q,
                    (#[trigger] people[k]).room,
                );
            assert(spec_cand_person_edge(accounts, rooms, people, filter, q, people[k].room));
        }
        assert forall|x: u64|
            spec_total_outranking_set(accounts, rooms, people, filter, person).contains(x)
                == spec_total_outranking_set(accounts, rooms, people, other, person).contains(
                x,
            ) by {
            assert(spec_stage1_person(accounts, rooms, people, filter, x) == spec_stage1_person(
                accounts,
                rooms,
                people,
                other,
                x,
            ));
        }
        assert(spec_total_outranking_set(accounts, rooms, people, filter, person)
            =~= spec_total_outranking_set(accounts, rooms, people, other, person));
    }
}

/// NM-8 in values (D1298): with room for two, two quiet people who are kept
/// are there and the busiest is not; with one kept the busiest is the other;
/// and with room for one the busier of the two who are kept.
#[verifier::spinoff_prover]
pub proof fn lemma_nm8_several_kept_in_values()
    ensures
        ({
            let accounts = seq![AccountObs { account: 1, user_id: 100 }];
            let rooms = seq![
                RoomObsModel {
                    account: 1,
                    room: 10,
                    is_space: false,
                    members: 9,
                    msgs_in_window: 20,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
            ];
            let people = seq![
                PersonObs { account: 1, person: 40, room: 10, msgs_in_window: 9 },
                PersonObs { account: 1, person: 50, room: 10, msgs_in_window: 1 },
                PersonObs { account: 1, person: 60, room: 10, msgs_in_window: 3 },
            ];
            let f = |cap: usize, kept: Seq<u64>|
                FilterModel {
                    account: None,
                    window: ActivityWindow::Days7,
                    show_hierarchy: false,
                    show_people: true,
                    max_people_per_room: cap,
                    max_people_total: cap,
                    kept,
                };
            let there = |cap: usize, kept: Seq<u64>, who: u64|
                spec_emitted_person(accounts, rooms, people, f(cap, kept), who);
            &&& !there(2, seq![60, 50], 40)
            &&& there(2, seq![60, 50], 50)
            &&& there(2, seq![60, 50], 60)
            &&& there(2, seq![60], 40)
            &&& !there(2, seq![60], 50)
            &&& there(2, seq![60], 60)
            &&& !there(1, seq![50, 60], 40)
            &&& !there(1, seq![50, 60], 50)
            &&& there(1, seq![50, 60], 60)
        }),
{
    let both = seq![60u64, 50u64];
    let turned = seq![50u64, 60u64];
    assert(turned[0] == 50 && turned[1] == 60);
    assert(turned.contains(60) && turned.contains(50) && !turned.contains(40));
    let one = seq![60u64];
    assert(both[0] == 60 && both[1] == 50 && one[0] == 60);
    assert(both.contains(60) && both.contains(50) && !both.contains(40));
    assert(one.contains(60) && !one.contains(50) && !one.contains(40));
    lemma_three_in_one_room(2, both);
    lemma_three_in_one_room(2, one);
    lemma_three_in_one_room(1, turned);
}

/// For [`lemma_nm8_several_kept_in_values`]: of three people in one room with
/// 9, 1 and 3 messages, who is there goes by how many rank before them.
#[verifier::spinoff_prover]
proof fn lemma_three_in_one_room(cap: usize, kept: Seq<u64>)
    requires
        !kept.contains(40),
        kept.contains(60),
    ensures
        ({
            let accounts = seq![AccountObs { account: 1, user_id: 100 }];
            let rooms = seq![
                RoomObsModel {
                    account: 1,
                    room: 10,
                    is_space: false,
                    members: 9,
                    msgs_in_window: 20,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
            ];
            let people = seq![
                PersonObs { account: 1, person: 40, room: 10, msgs_in_window: 9 },
                PersonObs { account: 1, person: 50, room: 10, msgs_in_window: 1 },
                PersonObs { account: 1, person: 60, room: 10, msgs_in_window: 3 },
            ];
            let filter = FilterModel {
                account: None,
                window: ActivityWindow::Days7,
                show_hierarchy: false,
                show_people: true,
                max_people_per_room: cap,
                max_people_total: cap,
                kept,
            };
            let there = |who: u64| spec_emitted_person(accounts, rooms, people, filter, who);
            &&& there(40) == (if kept.contains(50) {
                cap > 2
            } else {
                cap > 1
            })
            &&& there(50) == (if kept.contains(50) {
                cap > 1
            } else {
                cap > 2
            })
            &&& there(60) == (cap > 0)
        }),
{
    let accounts = seq![AccountObs { account: 1, user_id: 100 }];
    let rooms = seq![
        RoomObsModel {
            account: 1,
            room: 10,
            is_space: false,
            members: 9,
            msgs_in_window: 20,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
    ];
    let people = seq![
        PersonObs { account: 1, person: 40, room: 10, msgs_in_window: 9 },
        PersonObs { account: 1, person: 50, room: 10, msgs_in_window: 1 },
        PersonObs { account: 1, person: 60, room: 10, msgs_in_window: 3 },
    ];
    let filter = FilterModel {
        account: None,
        window: ActivityWindow::Days7,
        show_hierarchy: false,
        show_people: true,
        max_people_per_room: cap,
        max_people_total: cap,
        kept,
    };
    assert(accounts[0].account == 1 && accounts[0].user_id == 100);
    assert(rooms[0].room == 10);
    assert(spec_account_observes_room(accounts, rooms, 1, 10));
    assert(people[0].person == 40 && people[1].person == 50 && people[2].person == 60);
    assert(people[0].room == 10 && people[1].room == 10 && people[2].room == 10);
    lemma_people_ids_set_members(people);
    lemma_room_ids_set_members(rooms);
    assert(spec_person_room_msgs(accounts, rooms, people, 40, 10) == 9) by {
        reveal_with_fuel(spec_person_room_msgs, 4);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 50, 10) == 1) by {
        reveal_with_fuel(spec_person_room_msgs, 4);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 60, 10) == 3) by {
        reveal_with_fuel(spec_person_room_msgs, 4);
    }
    let before = |who: u64|
        if who == 40 {
            if kept.contains(50) {
                Set::empty().insert(50u64).insert(60u64)
            } else {
                Set::empty().insert(60u64)
            }
        } else if who == 50 {
            if kept.contains(50) {
                Set::empty().insert(60u64)
            } else {
                Set::empty().insert(40u64).insert(60u64)
            }
        } else {
            Set::empty()
        };
    assert forall|who: u64|
        who == 40 || who == 50 || who == 60 implies #[trigger] spec_person_cand_rooms(
        accounts,
        rooms,
        people,
        filter,
        who,
    ) == Set::empty().insert(10u64) by {
        assert(spec_cand_person_edge(accounts, rooms, people, filter, who, 10));
        assert(spec_person_cand_rooms(accounts, rooms, people, filter, who) =~= Set::empty().insert(
            10u64,
        ));
    }
    lemma_cand_person_msgs_one(accounts, rooms, people, filter, 40, 10);
    lemma_cand_person_msgs_one(accounts, rooms, people, filter, 50, 10);
    lemma_cand_person_msgs_one(accounts, rooms, people, filter, 60, 10);
    assert(spec_room_outranking_set(accounts, rooms, people, filter, 10, 40) =~= before(40));
    assert(spec_room_outranking_set(accounts, rooms, people, filter, 10, 50) =~= before(50));
    assert(spec_room_outranking_set(accounts, rooms, people, filter, 10, 60) =~= before(60));
    assert forall|who: u64|
        who == 40 || who == 50 || who == 60 implies #[trigger] spec_stage1_person(
        accounts,
        rooms,
        people,
        filter,
        who,
    ) == (before(who).len() < cap) by {
        assert(spec_stage1_edge(accounts, rooms, people, filter, who, 10) == (before(who).len()
            < cap));
    }
    assert forall|who: u64|
        who == 40 || who == 50 || who == 60 implies #[trigger] spec_emitted_person(
        accounts,
        rooms,
        people,
        filter,
        who,
    ) == (before(who).len() < cap) by {
        if before(who).len() < cap {
            assert(spec_total_outranking_set(accounts, rooms, people, filter, who).subset_of(
                before(who),
            ));
            lemma_len_subset(
                spec_total_outranking_set(accounts, rooms, people, filter, who),
                before(who),
            );
        }
    }
}

/// Whom the filter keeps has no part in how much anybody wrote.
proof fn lemma_total_prefix_ignores_kept(
    accounts: Seq<AccountObs>,
    rooms: Seq<RoomObsModel>,
    people: Seq<PersonObs>,
    filter: FilterModel,
    person: u64,
    n: int,
)
    ensures
        spec_cand_person_total_prefix(accounts, rooms, people, filter, person, n)
            == spec_cand_person_total_prefix(
            accounts,
            rooms,
            people,
            FilterModel { kept: Seq::empty(), ..filter },
            person,
            n,
        ),
    decreases n,
{
    if 0 < n <= people.len() {
        lemma_total_prefix_ignores_kept(accounts, rooms, people, filter, person, n - 1);
    }
}

/// NM-8 in values (D1071, D89 Finding 2): `spec_person_cand_room_count` counts
/// distinct emitted candidate rooms alone:
/// 1. Multi-account duplicate observations of the same room do not inflate count.
/// 2. Filtered-out (`filter.account`) and stale (unjoined) rooms are excluded.
/// 3. Candidate rooms where a person lost Stage 1 still count toward bridges.
pub proof fn lemma_nm8_cand_room_count_distinct_and_filtered_in_values()
    ensures
        ({
            let accounts = seq![
                AccountObs { account: 1, user_id: 100 },
                AccountObs { account: 2, user_id: 200 },
            ];
            let rooms = seq![
                RoomObsModel {
                    account: 1,
                    room: 10,
                    is_space: false,
                    members: 10,
                    msgs_in_window: 0,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 2,
                    room: 10,
                    is_space: false,
                    members: 10,
                    msgs_in_window: 0,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 2,
                    room: 20,
                    is_space: false,
                    members: 10,
                    msgs_in_window: 0,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
            ];
            let people_dup = seq![
                PersonObs { account: 1, person: 40, room: 10, msgs_in_window: 0 },
                PersonObs { account: 2, person: 40, room: 10, msgs_in_window: 0 },
                PersonObs { account: 2, person: 40, room: 20, msgs_in_window: 0 },
                PersonObs { account: 1, person: 40, room: 99, msgs_in_window: 0 },
                PersonObs { account: 1, person: 10, room: 10, msgs_in_window: 0 },
            ];
            let f_acct1 = FilterModel {
                account: Some(1),
                window: ActivityWindow::Days7,
                show_hierarchy: false,
                show_people: true,
                max_people_per_room: 1,
                max_people_total: 10,
                kept: Seq::empty(),
            };
            let people_s1 = seq![
                PersonObs { account: 1, person: 50, room: 10, msgs_in_window: 100 },
                PersonObs { account: 1, person: 40, room: 10, msgs_in_window: 0 },
                PersonObs { account: 2, person: 40, room: 20, msgs_in_window: 0 },
                PersonObs { account: 2, person: 10, room: 20, msgs_in_window: 0 },
            ];
            let f_all = FilterModel {
                account: None,
                window: ActivityWindow::Days7,
                show_hierarchy: false,
                show_people: true,
                max_people_per_room: 1,
                max_people_total: 10,
                kept: Seq::empty(),
            };
            &&& spec_person_cand_room_count(accounts, rooms, people_dup, f_acct1, 40) == 1
            &&& spec_person_cand_room_count(accounts, rooms, people_dup, f_acct1, 10) == 1
            &&& spec_stage1_edge(accounts, rooms, people_dup, f_acct1, 10, 10)
            &&& !spec_stage1_edge(accounts, rooms, people_dup, f_acct1, 40, 10)
            &&& spec_person_cand_room_count(accounts, rooms, people_s1, f_all, 40) == 2
            &&& spec_person_cand_room_count(accounts, rooms, people_s1, f_all, 10) == 1
            &&& !spec_stage1_edge(accounts, rooms, people_s1, f_all, 40, 10)
            &&& spec_stage1_edge(accounts, rooms, people_s1, f_all, 40, 20)
            &&& !spec_stage1_edge(accounts, rooms, people_s1, f_all, 10, 20)
        }),
{
    let accounts = seq![
        AccountObs { account: 1, user_id: 100 },
        AccountObs { account: 2, user_id: 200 },
    ];
    let rooms = seq![
        RoomObsModel {
            account: 1,
            room: 10,
            is_space: false,
            members: 10,
            msgs_in_window: 0,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 2,
            room: 10,
            is_space: false,
            members: 10,
            msgs_in_window: 0,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 2,
            room: 20,
            is_space: false,
            members: 10,
            msgs_in_window: 0,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
    ];
    let people_dup = seq![
        PersonObs { account: 1, person: 40, room: 10, msgs_in_window: 0 },
        PersonObs { account: 2, person: 40, room: 10, msgs_in_window: 0 },
        PersonObs { account: 2, person: 40, room: 20, msgs_in_window: 0 },
        PersonObs { account: 1, person: 40, room: 99, msgs_in_window: 0 },
        PersonObs { account: 1, person: 10, room: 10, msgs_in_window: 0 },
    ];
    let f_acct1 = FilterModel {
        account: Some(1),
        window: ActivityWindow::Days7,
        show_hierarchy: false,
        show_people: true,
        max_people_per_room: 1,
        max_people_total: 10,
        kept: Seq::empty(),
    };
    let people_s1 = seq![
        PersonObs { account: 1, person: 50, room: 10, msgs_in_window: 100 },
        PersonObs { account: 1, person: 40, room: 10, msgs_in_window: 0 },
        PersonObs { account: 2, person: 40, room: 20, msgs_in_window: 0 },
        PersonObs { account: 2, person: 10, room: 20, msgs_in_window: 0 },
    ];
    let f_all = FilterModel {
        account: None,
        window: ActivityWindow::Days7,
        show_hierarchy: false,
        show_people: true,
        max_people_per_room: 1,
        max_people_total: 10,
        kept: Seq::empty(),
    };
    assert(accounts[0].account == 1 && accounts[0].user_id == 100);
    assert(accounts[1].account == 2 && accounts[1].user_id == 200);
    assert(rooms[0].room == 10 && rooms[1].room == 10 && rooms[2].room == 20);
    assert(spec_account_observes_room(accounts, rooms, 1, 10));
    assert(spec_account_observes_room(accounts, rooms, 2, 10));
    assert(spec_account_observes_room(accounts, rooms, 2, 20));
    assert(!spec_account_observes_room(accounts, rooms, 1, 20));
    assert(!spec_account_observes_room(accounts, rooms, 1, 99));
    lemma_room_ids_set_members(rooms);
    assert(people_dup[0].person == 40 && people_dup[4].person == 10);
    lemma_people_ids_set_members(people_dup);
    assert(spec_person_room_msgs(accounts, rooms, people_dup, 40, 10) == 0) by {
        reveal_with_fuel(spec_person_room_msgs, 6);
    }
    assert(spec_person_room_msgs(accounts, rooms, people_dup, 10, 10) == 0) by {
        reveal_with_fuel(spec_person_room_msgs, 6);
    }
    assert(spec_person_cand_rooms(accounts, rooms, people_dup, f_acct1, 40) =~= Set::empty().insert(
        10u64,
    ));
    assert(spec_person_cand_rooms(accounts, rooms, people_dup, f_acct1, 10) =~= Set::empty().insert(
        10u64,
    ));
    assert(spec_room_outranking_set(accounts, rooms, people_dup, f_acct1, 10, 10) =~= Set::empty());
    assert(spec_room_outranking_set(accounts, rooms, people_dup, f_acct1, 10, 40)
        =~= Set::empty().insert(10u64));
    assert(people_s1[0].person == 50 && people_s1[1].person == 40 && people_s1[2].person == 40
        && people_s1[3].person == 10);
    lemma_people_ids_set_members(people_s1);
    assert(spec_person_room_msgs(accounts, rooms, people_s1, 50, 10) == 100) by {
        reveal_with_fuel(spec_person_room_msgs, 5);
    }
    assert(spec_person_room_msgs(accounts, rooms, people_s1, 40, 10) == 0) by {
        reveal_with_fuel(spec_person_room_msgs, 5);
    }
    assert(spec_person_room_msgs(accounts, rooms, people_s1, 40, 20) == 0) by {
        reveal_with_fuel(spec_person_room_msgs, 5);
    }
    assert(spec_person_room_msgs(accounts, rooms, people_s1, 10, 20) == 0) by {
        reveal_with_fuel(spec_person_room_msgs, 5);
    }
    assert(spec_person_cand_rooms(accounts, rooms, people_s1, f_all, 50) =~= Set::empty().insert(
        10u64,
    ));
    assert(spec_person_cand_rooms(accounts, rooms, people_s1, f_all, 40) =~= Set::empty().insert(
        10u64,
    ).insert(20u64));
    assert(spec_person_cand_rooms(accounts, rooms, people_s1, f_all, 10) =~= Set::empty().insert(
        20u64,
    ));
    assert(spec_room_outranking_set(accounts, rooms, people_s1, f_all, 10, 50) =~= Set::empty());
    assert(spec_room_outranking_set(accounts, rooms, people_s1, f_all, 10, 40)
        =~= Set::empty().insert(50u64));
    assert(spec_room_outranking_set(accounts, rooms, people_s1, f_all, 20, 40) =~= Set::empty());
    assert(spec_room_outranking_set(accounts, rooms, people_s1, f_all, 20, 10)
        =~= Set::empty().insert(40u64));
}

/// NM-8 in values (D1071): when message counts are tied, shared candidate room
/// count breaks ties ahead of lower `id` in both Stage 1 and Stage 2, while
/// equal message count AND equal room count still prefer lower `id`.
pub proof fn lemma_nm8_shared_rooms_tiebreak_in_values()
    ensures
        ({
            let accounts = seq![AccountObs { account: 1, user_id: 100 }];
            let rooms = seq![
                RoomObsModel {
                    account: 1,
                    room: 10,
                    is_space: false,
                    members: 10,
                    msgs_in_window: 0,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 1,
                    room: 20,
                    is_space: false,
                    members: 10,
                    msgs_in_window: 0,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 1,
                    room: 30,
                    is_space: false,
                    members: 10,
                    msgs_in_window: 0,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
            ];
            // Person 10: 0 msgs, 1 room (room 10).
            // Person 40: 0 msgs, 2 rooms (rooms 10 & 20) -> beats Person 10 in room 10!
            // Person 30: 0 msgs, 1 room (room 30) -> loses Stage 2 to Person 40 (2 rooms > 1 room).
            // Person 25: 0 msgs, 1 room (room 30) -> ties Person 30 on (0, 1), beats 30 by lower id.
            let people = seq![
                PersonObs { account: 1, person: 10, room: 10, msgs_in_window: 0 },
                PersonObs { account: 1, person: 40, room: 10, msgs_in_window: 0 },
                PersonObs { account: 1, person: 40, room: 20, msgs_in_window: 0 },
                PersonObs { account: 1, person: 30, room: 30, msgs_in_window: 0 },
                PersonObs { account: 1, person: 25, room: 30, msgs_in_window: 0 },
            ];
            let f_1_1 = FilterModel {
                account: None,
                window: ActivityWindow::Days7,
                show_hierarchy: false,
                show_people: true,
                max_people_per_room: 1,
                max_people_total: 1,
                kept: Seq::empty(),
            };
            let f_1_2 = FilterModel {
                account: None,
                window: ActivityWindow::Days7,
                show_hierarchy: false,
                show_people: true,
                max_people_per_room: 1,
                max_people_total: 2,
                kept: Seq::empty(),
            };
            &&& spec_stage1_edge(accounts, rooms, people, f_1_2, 40, 10)
            &&& !spec_stage1_edge(accounts, rooms, people, f_1_2, 10, 10)
            &&& spec_stage1_edge(accounts, rooms, people, f_1_2, 25, 30)
            &&& !spec_stage1_edge(accounts, rooms, people, f_1_2, 30, 30)
            &&& spec_emitted_person(accounts, rooms, people, f_1_1, 40)
            &&& !spec_emitted_person(accounts, rooms, people, f_1_1, 25)
            &&& spec_emitted_person(accounts, rooms, people, f_1_2, 40)
            &&& spec_emitted_person(accounts, rooms, people, f_1_2, 25)
        }),
{
    let accounts = seq![AccountObs { account: 1, user_id: 100 }];
    let rooms = seq![
        RoomObsModel {
            account: 1,
            room: 10,
            is_space: false,
            members: 10,
            msgs_in_window: 0,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 1,
            room: 20,
            is_space: false,
            members: 10,
            msgs_in_window: 0,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 1,
            room: 30,
            is_space: false,
            members: 10,
            msgs_in_window: 0,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
    ];
    let people = seq![
        PersonObs { account: 1, person: 10, room: 10, msgs_in_window: 0 },
        PersonObs { account: 1, person: 40, room: 10, msgs_in_window: 0 },
        PersonObs { account: 1, person: 40, room: 20, msgs_in_window: 0 },
        PersonObs { account: 1, person: 30, room: 30, msgs_in_window: 0 },
        PersonObs { account: 1, person: 25, room: 30, msgs_in_window: 0 },
    ];
    let f_1_1 = FilterModel {
        account: None,
        window: ActivityWindow::Days7,
        show_hierarchy: false,
        show_people: true,
        max_people_per_room: 1,
        max_people_total: 1,
        kept: Seq::empty(),
    };
    let f_1_2 = FilterModel {
        account: None,
        window: ActivityWindow::Days7,
        show_hierarchy: false,
        show_people: true,
        max_people_per_room: 1,
        max_people_total: 2,
        kept: Seq::empty(),
    };
    assert(accounts[0].account == 1 && accounts[0].user_id == 100);
    assert(rooms[0].room == 10 && rooms[1].room == 20 && rooms[2].room == 30);
    assert(spec_account_observes_room(accounts, rooms, 1, 10));
    assert(spec_account_observes_room(accounts, rooms, 1, 20));
    assert(spec_account_observes_room(accounts, rooms, 1, 30));
    assert(people[0].person == 10 && people[1].person == 40 && people[2].person == 40
        && people[3].person == 30 && people[4].person == 25);
    lemma_people_ids_set_members(people);
    lemma_room_ids_set_members(rooms);
    assert(spec_person_room_msgs(accounts, rooms, people, 10, 10) == 0) by {
        reveal_with_fuel(spec_person_room_msgs, 6);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 40, 10) == 0) by {
        reveal_with_fuel(spec_person_room_msgs, 6);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 40, 20) == 0) by {
        reveal_with_fuel(spec_person_room_msgs, 6);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 30, 30) == 0) by {
        reveal_with_fuel(spec_person_room_msgs, 6);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 25, 30) == 0) by {
        reveal_with_fuel(spec_person_room_msgs, 6);
    }
    // Check under f_1_2
    assert(spec_person_cand_rooms(accounts, rooms, people, f_1_2, 10) =~= Set::empty().insert(
        10u64,
    ));
    assert(spec_person_cand_rooms(accounts, rooms, people, f_1_2, 40) =~= Set::empty().insert(
        10u64,
    ).insert(20u64));
    assert(spec_person_cand_rooms(accounts, rooms, people, f_1_2, 30) =~= Set::empty().insert(
        30u64,
    ));
    assert(spec_person_cand_rooms(accounts, rooms, people, f_1_2, 25) =~= Set::empty().insert(
        30u64,
    ));
    assert(spec_room_outranking_set(accounts, rooms, people, f_1_2, 10, 40) =~= Set::empty());
    assert(spec_room_outranking_set(accounts, rooms, people, f_1_2, 10, 10) =~= Set::empty().insert(
        40u64,
    ));
    assert(spec_room_outranking_set(accounts, rooms, people, f_1_2, 20, 40) =~= Set::empty());
    assert(spec_room_outranking_set(accounts, rooms, people, f_1_2, 30, 25) =~= Set::empty());
    assert(spec_room_outranking_set(accounts, rooms, people, f_1_2, 30, 30) =~= Set::empty().insert(
        25u64,
    ));
    assert(spec_stage1_edge(accounts, rooms, people, f_1_2, 40, 10));
    assert(!spec_stage1_edge(accounts, rooms, people, f_1_2, 10, 10));
    assert(spec_stage1_edge(accounts, rooms, people, f_1_2, 40, 20));
    assert(spec_stage1_edge(accounts, rooms, people, f_1_2, 25, 30));
    assert(!spec_stage1_edge(accounts, rooms, people, f_1_2, 30, 30));
    lemma_cand_person_msgs_two(accounts, rooms, people, f_1_2, 40, 10, 20);
    assert(spec_cand_person_msgs(accounts, rooms, people, f_1_2, 40) == 0);
    lemma_cand_person_msgs_one(accounts, rooms, people, f_1_2, 25, 30);
    assert(spec_cand_person_msgs(accounts, rooms, people, f_1_2, 25) == 0);
    assert(spec_total_outranking_set(accounts, rooms, people, f_1_2, 40) =~= Set::empty());
    assert(spec_total_outranking_set(accounts, rooms, people, f_1_2, 25) =~= Set::empty().insert(
        40u64,
    ));
    // Check under f_1_1
    assert(spec_person_cand_rooms(accounts, rooms, people, f_1_1, 10) =~= Set::empty().insert(
        10u64,
    ));
    assert(spec_person_cand_rooms(accounts, rooms, people, f_1_1, 40) =~= Set::empty().insert(
        10u64,
    ).insert(20u64));
    assert(spec_person_cand_rooms(accounts, rooms, people, f_1_1, 30) =~= Set::empty().insert(
        30u64,
    ));
    assert(spec_person_cand_rooms(accounts, rooms, people, f_1_1, 25) =~= Set::empty().insert(
        30u64,
    ));
    assert(spec_room_outranking_set(accounts, rooms, people, f_1_1, 10, 40) =~= Set::empty());
    assert(spec_room_outranking_set(accounts, rooms, people, f_1_1, 10, 10) =~= Set::empty().insert(
        40u64,
    ));
    assert(spec_room_outranking_set(accounts, rooms, people, f_1_1, 20, 40) =~= Set::empty());
    assert(spec_room_outranking_set(accounts, rooms, people, f_1_1, 30, 25) =~= Set::empty());
    assert(spec_room_outranking_set(accounts, rooms, people, f_1_1, 30, 30) =~= Set::empty().insert(
        25u64,
    ));
    assert(spec_stage1_edge(accounts, rooms, people, f_1_1, 40, 10));
    assert(!spec_stage1_edge(accounts, rooms, people, f_1_1, 10, 10));
    assert(spec_stage1_edge(accounts, rooms, people, f_1_1, 40, 20));
    assert(spec_stage1_edge(accounts, rooms, people, f_1_1, 25, 30));
    assert(!spec_stage1_edge(accounts, rooms, people, f_1_1, 30, 30));
    lemma_cand_person_msgs_two(accounts, rooms, people, f_1_1, 40, 10, 20);
    assert(spec_cand_person_msgs(accounts, rooms, people, f_1_1, 40) == 0);
    lemma_cand_person_msgs_one(accounts, rooms, people, f_1_1, 25, 30);
    assert(spec_cand_person_msgs(accounts, rooms, people, f_1_1, 25) == 0);
    assert(spec_total_outranking_set(accounts, rooms, people, f_1_1, 40) =~= Set::empty());
    assert(spec_total_outranking_set(accounts, rooms, people, f_1_1, 25) =~= Set::empty().insert(
        40u64,
    ));
}

/// NM-9 relational monotonicity: `spec_rate_tenths_per_day` is non-decreasing in `msgs`.
pub proof fn lemma_nm9_rate_monotone(
    m1: u64,
    m2: u64,
    window: ActivityWindow,
    observed_span_days: u64,
)
    requires
        m1 <= m2,
    ensures
        spec_rate_tenths_per_day(m1, window, observed_span_days) <= spec_rate_tenths_per_day(
            m2,
            window,
            observed_span_days,
        ),
{
    let span = spec_effective_span_days(window, observed_span_days) as nat;
    assert(1 <= span <= 365);
    lemma_div_is_ordered(((m1 as nat) * 10nat) as int, ((m2 as nat) * 10nat) as int, span as int);
    assert(((m1 as nat) * 10nat) / span <= ((m2 as nat) * 10nat) / span);
}

/// NM-9 relational anti-monotonicity: a longer effective span never increases
/// the normalized activity rate for a given message count.
pub proof fn lemma_nm9_rate_anti_monotone_span(
    msgs: u64,
    w1: ActivityWindow,
    s1: u64,
    w2: ActivityWindow,
    s2: u64,
)
    requires
        spec_effective_span_days(w1, s1) <= spec_effective_span_days(w2, s2),
    ensures
        spec_rate_tenths_per_day(msgs, w2, s2) <= spec_rate_tenths_per_day(msgs, w1, s1),
{
    let d1 = spec_effective_span_days(w1, s1) as nat;
    let d2 = spec_effective_span_days(w2, s2) as nat;
    assert(1 <= d1 && d1 <= d2 && d2 <= 365);
    lemma_div_is_ordered_by_denominator(((msgs as nat) * 10nat) as int, d1 as int, d2 as int);
    assert(((msgs as nat) * 10nat) / d2 <= ((msgs as nat) * 10nat) / d1);
}

/// NM-9 in values (activity-rate normalization): a bursty 1-day room (40 msgs / 1d
/// = 40.0/d) outscores a year-long room (1460 msgs / 365d = 4.0/d); zero span
/// clamps to 1 day; span clamps above by `window_days(window)`; overflow saturates
/// at `u64::MAX`.
pub proof fn lemma_nm9_rate_in_values()
    ensures
        spec_rate_tenths_per_day(40, ActivityWindow::Hours24, 1) == 400,
        spec_rate_tenths_per_day(1460, ActivityWindow::All, 365) == 40,
        spec_score_log(
            spec_rate_tenths_per_day(40, ActivityWindow::Hours24, 1),
            ACTIVITY_SCORE_CEILING,
        ) > spec_score_log(
            spec_rate_tenths_per_day(1460, ActivityWindow::All, 365),
            ACTIVITY_SCORE_CEILING,
        ),
        spec_effective_span_days(ActivityWindow::Days30, 0) == 1,
        spec_rate_tenths_per_day(5, ActivityWindow::Days30, 0) == 50,
        spec_rate_tenths_per_day(0, ActivityWindow::Days30, 0) == 0,
        spec_effective_span_days(ActivityWindow::Days7, 100) == 7,
        spec_rate_tenths_per_day(70, ActivityWindow::Days7, 100) == 100,
        spec_effective_span_days(ActivityWindow::Days30, 3) == 3,
        spec_rate_tenths_per_day(30, ActivityWindow::Days30, 3) == 100,
        spec_rate_tenths_per_day(u64::MAX, ActivityWindow::Hours24, 1) == u64::MAX,
        spec_rate_tenths_per_day(u64::MAX, ActivityWindow::Days7, 7) == u64::MAX,
{
    assert(spec_rate_tenths_per_day(40, ActivityWindow::Hours24, 1) == 400) by (compute_only);
    assert(spec_rate_tenths_per_day(1460, ActivityWindow::All, 365) == 40) by (compute_only);
    assert(spec_score_log(400, 1200) == 859) by (compute_only);
    assert(spec_score_log(40, 1200) == 561) by (compute_only);
    assert(spec_effective_span_days(ActivityWindow::Days30, 0) == 1) by (compute_only);
    assert(spec_rate_tenths_per_day(5, ActivityWindow::Days30, 0) == 50) by (compute_only);
    assert(spec_rate_tenths_per_day(0, ActivityWindow::Days30, 0) == 0) by (compute_only);
    assert(spec_effective_span_days(ActivityWindow::Days7, 100) == 7) by (compute_only);
    assert(spec_rate_tenths_per_day(70, ActivityWindow::Days7, 100) == 100) by (compute_only);
    assert(spec_effective_span_days(ActivityWindow::Days30, 3) == 3) by (compute_only);
    assert(spec_rate_tenths_per_day(30, ActivityWindow::Days30, 3) == 100) by (compute_only);
    assert(spec_rate_tenths_per_day(u64::MAX, ActivityWindow::Hours24, 1) == u64::MAX)
        by (compute_only);
    assert(spec_rate_tenths_per_day(u64::MAX, ActivityWindow::Days7, 7) == u64::MAX)
        by (compute_only);
}

/// NM-9 bounds: `spec_score_log` is always in `0..=1000`, `0` iff `value == 0`,
/// and `1000` whenever `value > 0 && (ceiling == 0 || value >= ceiling)`.
pub proof fn lemma_nm9_score_bounds(value: u64, ceiling: u64)
    ensures
        spec_score_log(value, ceiling) <= 1000,
        spec_score_log(value, ceiling) == 0 <==> value == 0,
        value > 0 && (ceiling == 0 || value >= ceiling) ==> spec_score_log(value, ceiling) == 1000,
{
    if value > 0 && ceiling > 0 && value < ceiling {
        lemma_log_units_monotone(value as nat, ceiling as nat);
        let num = spec_log_units(value as nat);
        let den = spec_log_units(ceiling as nat);
        assert(16 <= num <= den <= 1039);
        assert(1 <= (num * 1000) / den <= 1000) by (nonlinear_arith)
            requires
                16 <= num,
                num <= den,
                den <= 1039,
        {}
    }
}

/// NM-9 relational monotonicity: `spec_score_log` is non-decreasing in `value`.
pub proof fn lemma_nm9_score_monotone(v1: u64, v2: u64, ceiling: u64)
    requires
        v1 <= v2,
    ensures
        spec_score_log(v1, ceiling) <= spec_score_log(v2, ceiling),
{
    lemma_nm9_score_bounds(v1, ceiling);
    lemma_nm9_score_bounds(v2, ceiling);
    if v1 == 0 {
    } else if ceiling == 0 || v2 >= ceiling {
    } else {
        lemma_log_units_monotone(v1 as nat, v2 as nat);
        lemma_log_units_monotone(v2 as nat, ceiling as nat);
        let n1 = spec_log_units(v1 as nat);
        let n2 = spec_log_units(v2 as nat);
        let den = spec_log_units(ceiling as nat);
        assert(16 <= n1 && n1 <= n2 && n2 <= den && den <= 1039);
        lemma_div_is_ordered((n1 * 1000) as int, (n2 * 1000) as int, den as int);
        assert((n1 * 1000) / den <= (n2 * 1000) / den);
        assert((n1 * 1000) / den <= 1000 && (n2 * 1000) / den <= 1000) by (nonlinear_arith)
            requires
                16 <= n1,
                n1 <= n2,
                n2 <= den,
                den <= 1039,
        {}
    }
}

/// NM-9 relational anti-monotonicity in `ceiling`: a higher positive ceiling
/// never increases the score of a given value.
pub proof fn lemma_nm9_score_anti_monotone_ceiling(value: u64, c1: u64, c2: u64)
    requires
        0 < c1 <= c2,
    ensures
        spec_score_log(value, c2) <= spec_score_log(value, c1),
{
    lemma_nm9_score_bounds(value, c1);
    lemma_nm9_score_bounds(value, c2);
    if value == 0 || value >= c1 {
    } else {
        lemma_log_units_monotone(value as nat, c1 as nat);
        lemma_log_units_monotone(c1 as nat, c2 as nat);
        let num = spec_log_units(value as nat);
        let d1 = spec_log_units(c1 as nat);
        let d2 = spec_log_units(c2 as nat);
        assert(16 <= num && num <= d1 && d1 <= d2 && d2 <= 1039);
        lemma_div_is_ordered_by_denominator((num * 1000) as int, d1 as int, d2 as int);
        assert((num * 1000) / d2 <= (num * 1000) / d1);
        assert((num * 1000) / d2 <= 1000 && (num * 1000) / d1 <= 1000) by (nonlinear_arith)
            requires
                16 <= num,
                num <= d1,
                d1 <= d2,
                d2 <= 1039,
        {}
    }
}

/// NM-9 in values: exact piecewise-linear Q4 log scores at key milestones.
pub proof fn lemma_nm9_score_in_values()
    ensures
        spec_score_log(0, MEMBER_SCORE_CEILING) == 0,
        spec_score_log(1, MEMBER_SCORE_CEILING) == 100,
        spec_score_log(10, MEMBER_SCORE_CEILING) == 427,
        spec_score_log(50, MEMBER_SCORE_CEILING) == 660,
        spec_score_log(200, MEMBER_SCORE_CEILING) == 861,
        spec_score_log(500, MEMBER_SCORE_CEILING) == 1000,
        spec_score_log(5000, MEMBER_SCORE_CEILING) == 1000,
        spec_score_log(10, ACTIVITY_SCORE_CEILING) == 382,
        spec_score_log(1200, ACTIVITY_SCORE_CEILING) == 1000,
        spec_score_log(0, 0) == 0,
        spec_score_log(1, 0) == 1000,
{
    assert(spec_score_log(0, 500) == 0) by (compute_only);
    assert(spec_score_log(1, 500) == 100) by (compute_only);
    assert(spec_score_log(10, 500) == 427) by (compute_only);
    assert(spec_score_log(50, 500) == 660) by (compute_only);
    assert(spec_score_log(200, 500) == 861) by (compute_only);
    assert(spec_score_log(500, 500) == 1000) by (compute_only);
    assert(spec_score_log(5000, 500) == 1000) by (compute_only);
    assert(spec_score_log(10, 1200) == 382) by (compute_only);
    assert(spec_score_log(1200, 1200) == 1000) by (compute_only);
    assert(spec_score_log(0, 0) == 0) by (compute_only);
    assert(spec_score_log(1, 0) == 1000) by (compute_only);
}

/// NM-10 relational safety: under `All accounts` (`None`), when two distinct
/// accounts are both active and observe the room, `spec_open_room_decision`
/// always returns `ChooseAccount` and never silently picks one account.
pub proof fn lemma_nm10_never_picks_silently(active: Seq<u64>, seen_by: Seq<u64>, a: u64, b: u64)
    requires
        a != b,
        spec_eligible_account(active, seen_by, a),
        spec_eligible_account(active, seen_by, b),
    ensures
        spec_open_room_decision(active, seen_by, None) is ChooseAccount,
{
    lemma_eligible_accounts_sound(active, seen_by);
    let elig = spec_eligible_accounts(active, seen_by);
    assert(elig.contains(a));
    assert(elig.contains(b));
    let ia = choose|i: int| 0 <= i < elig.len() && elig[i] == a;
    let ib = choose|i: int| 0 <= i < elig.len() && elig[i] == b;
    assert(ia != ib);
    assert(elig.len() >= 2);
}

/// NM-10 in values: empty, sole observer, multi-observer unsorted/duplicated,
/// inactive-only observer, and single-account filter cases.
pub proof fn lemma_nm10_open_room_in_values()
    ensures
        spec_open_room_decision(seq![1u64, 2u64], seq![], None) == OpenDecisionModel::Unavailable,
        spec_open_room_decision(seq![1u64, 2u64], seq![9u64], None)
            == OpenDecisionModel::Unavailable,
        spec_open_room_decision(seq![1u64, 2u64], seq![2u64, 9u64], None)
            == OpenDecisionModel::OpenAs(2),
        spec_open_room_decision(seq![3u64, 1u64, 3u64], seq![3u64, 1u64], None)
            == OpenDecisionModel::ChooseAccount(seq![1u64, 3u64]),
        spec_open_room_decision(seq![1u64, 2u64], seq![1u64, 2u64], Some(2))
            == OpenDecisionModel::OpenAs(2),
        spec_open_room_decision(seq![1u64, 2u64], seq![1u64], Some(2))
            == OpenDecisionModel::Unavailable,
        spec_open_room_decision(seq![1u64], seq![1u64, 2u64], Some(2))
            == OpenDecisionModel::Unavailable,
{
    let a12 = seq![1u64, 2u64];
    assert(spec_eligible_accounts(a12, Seq::empty()) =~= Seq::empty()) by {
        reveal_with_fuel(spec_eligible_accounts, 3);
    }
    assert(spec_eligible_accounts(a12, seq![9u64]) =~= Seq::empty()) by {
        reveal_with_fuel(spec_eligible_accounts, 3);
    }
    assert(spec_eligible_accounts(a12, seq![2u64, 9u64]) =~= seq![2u64]) by {
        assert(seq![2u64, 9u64][0] == 2u64);
        reveal_with_fuel(spec_eligible_accounts, 3);
        reveal_with_fuel(spec_insert_sorted_u64, 3);
    }
    let a313 = seq![3u64, 1u64, 3u64];
    let s31 = seq![3u64, 1u64];
    assert(s31[0] == 3u64 && s31[1] == 1u64);
    assert(spec_eligible_accounts(a313, s31) =~= seq![1u64, 3u64]) by {
        reveal_with_fuel(spec_eligible_accounts, 4);
        reveal_with_fuel(spec_insert_sorted_u64, 4);
    }
    assert(a12[1] == 2u64 && seq![1u64, 2u64][1] == 2u64);
}

/// NM-11 in values: canonical hull includes `space_id` plus its direct
/// `Canonical` children (`Space` and `Room`) present in `graph.nodes`, excludes
/// `Listed` children, dangling edges, and non-room/space nodes, and returns
/// empty for non-spaces or absent IDs.
pub proof fn lemma_nm11_hull_in_values()
    ensures
        ({
            let g = NetworkGraphModel {
                nodes: seq![
                    GraphNodeModel {
                        id: 1,
                        kind: NodeKind::Account,
                        seen_by: seq![1],
                        members: 0,
                        msgs_in_window: 0,
                        msgs_per_day_tenths: 0,
                        member_score: 0,
                        activity_score: 0,
                    },
                    GraphNodeModel {
                        id: 10,
                        kind: NodeKind::Space,
                        seen_by: seq![1],
                        members: 5,
                        msgs_in_window: 0,
                        msgs_per_day_tenths: 0,
                        member_score: 0,
                        activity_score: 0,
                    },
                    GraphNodeModel {
                        id: 11,
                        kind: NodeKind::Space,
                        seen_by: seq![1],
                        members: 3,
                        msgs_in_window: 0,
                        msgs_per_day_tenths: 0,
                        member_score: 0,
                        activity_score: 0,
                    },
                    GraphNodeModel {
                        id: 20,
                        kind: NodeKind::Room,
                        seen_by: seq![1],
                        members: 4,
                        msgs_in_window: 2,
                        msgs_per_day_tenths: 0,
                        member_score: 0,
                        activity_score: 0,
                    },
                    GraphNodeModel {
                        id: 30,
                        kind: NodeKind::Room,
                        seen_by: seq![1],
                        members: 4,
                        msgs_in_window: 2,
                        msgs_per_day_tenths: 0,
                        member_score: 0,
                        activity_score: 0,
                    },
                    GraphNodeModel {
                        id: 50,
                        kind: NodeKind::Person,
                        seen_by: seq![1],
                        members: 0,
                        msgs_in_window: 2,
                        msgs_per_day_tenths: 0,
                        member_score: 0,
                        activity_score: 0,
                    },
                ],
                space_edges: seq![
                    SpaceEdge {
                        parent: 10,
                        child: 11,
                        kind: SpaceEdgeKind::Canonical,
                        has_opposite: false,
                    },
                    SpaceEdge {
                        parent: 10,
                        child: 20,
                        kind: SpaceEdgeKind::Canonical,
                        has_opposite: false,
                    },
                    SpaceEdge {
                        parent: 10,
                        child: 30,
                        kind: SpaceEdgeKind::Listed,
                        has_opposite: false,
                    },
                    SpaceEdge {
                        parent: 10,
                        child: 40,
                        kind: SpaceEdgeKind::Canonical,
                        has_opposite: false,
                    },
                    SpaceEdge {
                        parent: 10,
                        child: 50,
                        kind: SpaceEdgeKind::Canonical,
                        has_opposite: false,
                    },
                ],
                member_edges: Seq::empty(),
            };
            let s10 = NodeRef { kind: NodeKind::Space, id: 10 };
            let s11 = NodeRef { kind: NodeKind::Space, id: 11 };
            let r20 = NodeRef { kind: NodeKind::Room, id: 20 };
            let r30 = NodeRef { kind: NodeKind::Room, id: 30 };
            let r40 = NodeRef { kind: NodeKind::Room, id: 40 };
            let p50 = NodeRef { kind: NodeKind::Person, id: 50 };
            &&& spec_canonical_hull(g, 10) =~= seq![s10, s11, r20]
            &&& !spec_canonical_hull(g, 10).contains(r30)
            &&& !spec_canonical_hull(g, 10).contains(r40)
            &&& !spec_canonical_hull(g, 10).contains(p50)
            &&& spec_canonical_hull(g, 20) =~= Seq::empty()
            &&& spec_canonical_hull(g, 99) =~= Seq::empty()
        }),
{
    let g = NetworkGraphModel {
        nodes: seq![
            GraphNodeModel {
                id: 1,
                kind: NodeKind::Account,
                seen_by: seq![1],
                members: 0,
                msgs_in_window: 0,
                msgs_per_day_tenths: 0,
                member_score: 0,
                activity_score: 0,
            },
            GraphNodeModel {
                id: 10,
                kind: NodeKind::Space,
                seen_by: seq![1],
                members: 5,
                msgs_in_window: 0,
                msgs_per_day_tenths: 0,
                member_score: 0,
                activity_score: 0,
            },
            GraphNodeModel {
                id: 11,
                kind: NodeKind::Space,
                seen_by: seq![1],
                members: 3,
                msgs_in_window: 0,
                msgs_per_day_tenths: 0,
                member_score: 0,
                activity_score: 0,
            },
            GraphNodeModel {
                id: 20,
                kind: NodeKind::Room,
                seen_by: seq![1],
                members: 4,
                msgs_in_window: 2,
                msgs_per_day_tenths: 0,
                member_score: 0,
                activity_score: 0,
            },
            GraphNodeModel {
                id: 30,
                kind: NodeKind::Room,
                seen_by: seq![1],
                members: 4,
                msgs_in_window: 2,
                msgs_per_day_tenths: 0,
                member_score: 0,
                activity_score: 0,
            },
            GraphNodeModel {
                id: 50,
                kind: NodeKind::Person,
                seen_by: seq![1],
                members: 0,
                msgs_in_window: 2,
                msgs_per_day_tenths: 0,
                member_score: 0,
                activity_score: 0,
            },
        ],
        space_edges: seq![
            SpaceEdge {
                parent: 10,
                child: 11,
                kind: SpaceEdgeKind::Canonical,
                has_opposite: false,
            },
            SpaceEdge {
                parent: 10,
                child: 20,
                kind: SpaceEdgeKind::Canonical,
                has_opposite: false,
            },
            SpaceEdge { parent: 10, child: 30, kind: SpaceEdgeKind::Listed, has_opposite: false },
            SpaceEdge {
                parent: 10,
                child: 40,
                kind: SpaceEdgeKind::Canonical,
                has_opposite: false,
            },
            SpaceEdge {
                parent: 10,
                child: 50,
                kind: SpaceEdgeKind::Canonical,
                has_opposite: false,
            },
        ],
        member_edges: Seq::empty(),
    };
    assert(g.nodes[1].kind == NodeKind::Space && g.nodes[1].id == 10);
    assert(g.nodes[2].kind == NodeKind::Space && g.nodes[2].id == 11);
    assert(g.nodes[3].kind == NodeKind::Room && g.nodes[3].id == 20);
    assert(g.space_edges[0].child == 11 && g.space_edges[1].child == 20);
    let s10 = NodeRef { kind: NodeKind::Space, id: 10 };
    let s11 = NodeRef { kind: NodeKind::Space, id: 11 };
    let r20 = NodeRef { kind: NodeKind::Room, id: 20 };
    assert(spec_in_canonical_hull(g, 10, s10));
    assert(spec_in_canonical_hull(g, 10, s11));
    assert(spec_in_canonical_hull(g, 10, r20));
    assert(!spec_in_canonical_hull(g, 10, NodeRef { kind: NodeKind::Account, id: 1 }));
    assert(!spec_in_canonical_hull(g, 10, NodeRef { kind: NodeKind::Room, id: 30 }));
    assert(!spec_in_canonical_hull(g, 10, NodeRef { kind: NodeKind::Person, id: 50 }));
    assert(spec_canonical_hull_prefix(g, 10, 6) =~= seq![s10, s11, r20]) by {
        reveal_with_fuel(spec_canonical_hull_prefix, 7);
        reveal_with_fuel(spec_insert_sorted_node_ref, 4);
    }
}

/// Helper: `spec_first_index_from` returns `Some(i)` for the unique index `i`
/// of a no-duplicate sequence.
proof fn lemma_first_index_unique(pool: Seq<NodeRef>, idx: int, from: int)
    requires
        pool.no_duplicates(),
        0 <= from <= idx < pool.len(),
    ensures
        spec_first_index_from(pool, pool[idx], from) == Some(idx),
    decreases idx - from,
{
    if from == idx {
    } else {
        assert(pool[from] != pool[idx]);
        lemma_first_index_unique(pool, idx, from + 1);
    }
}

/// NM-12 relational round-trip: on a duplicate-free list, stepping `Next` then
/// `Prev` from any member returns to that exact member.
pub proof fn lemma_nm12_next_prev_roundtrip(nodes: Seq<NodeRef>, idx: int)
    requires
        nodes.no_duplicates(),
        0 <= idx < nodes.len(),
    ensures
        ({
            let fwd = spec_step_selection(nodes, Some(nodes[idx]), StepDir::Next);
            spec_step_selection(nodes, fwd, StepDir::Prev) == Some(nodes[idx])
        }),
{
    lemma_first_index_unique(nodes, idx, 0);
    let next_idx = if idx + 1 < nodes.len() {
        idx + 1
    } else {
        0
    };
    lemma_first_index_unique(nodes, next_idx, 0);
}

/// NM-12 in values: empty list, wrap-around forward and backward, `None` and
/// absent `current`, and `SpaceNext`/`SpacePrev` over mixed nodes and room-only lists.
pub proof fn lemma_nm12_step_selection_in_values()
    ensures
        ({
            let a1 = NodeRef { kind: NodeKind::Account, id: 1 };
            let s1 = NodeRef { kind: NodeKind::Space, id: 10 };
            let r1 = NodeRef { kind: NodeKind::Room, id: 20 };
            let s2 = NodeRef { kind: NodeKind::Space, id: 11 };
            let list = seq![a1, s1, r1, s2];
            let rooms_only = seq![r1];
            &&& spec_step_selection(Seq::empty(), None, StepDir::Next) is None
            &&& spec_step_selection(Seq::empty(), Some(s1), StepDir::Prev) is None
            &&& spec_step_selection(list, None, StepDir::Next) == Some(a1)
            &&& spec_step_selection(list, None, StepDir::Prev) == Some(s2)
            &&& spec_step_selection(list, Some(s2), StepDir::Next) == Some(a1)
            &&& spec_step_selection(list, Some(a1), StepDir::Prev) == Some(s2)
            &&& spec_step_selection(list, Some(s1), StepDir::Next) == Some(r1)
            &&& spec_step_selection(list, Some(r1), StepDir::Prev) == Some(s1)
            &&& spec_step_selection(list, Some(r1), StepDir::SpaceNext) == Some(s1)
            &&& spec_step_selection(list, Some(r1), StepDir::SpacePrev) == Some(s2)
            &&& spec_step_selection(list, Some(s1), StepDir::SpaceNext) == Some(s2)
            &&& spec_step_selection(list, Some(s2), StepDir::SpaceNext) == Some(s1)
            &&& spec_step_selection(list, Some(s1), StepDir::SpacePrev) == Some(s2)
            &&& spec_step_selection(rooms_only, Some(r1), StepDir::SpaceNext) is None
            &&& spec_step_selection(rooms_only, None, StepDir::SpacePrev) is None
        }),
{
    let a1 = NodeRef { kind: NodeKind::Account, id: 1 };
    let s1 = NodeRef { kind: NodeKind::Space, id: 10 };
    let r1 = NodeRef { kind: NodeKind::Room, id: 20 };
    let s2 = NodeRef { kind: NodeKind::Space, id: 11 };
    let list = seq![a1, s1, r1, s2];
    let rooms_only = seq![r1];
    assert(spec_space_nodes(list) =~= seq![s1, s2]) by {
        reveal_with_fuel(spec_space_nodes, 5);
    }
    assert(spec_space_nodes(rooms_only) =~= Seq::empty()) by {
        reveal_with_fuel(spec_space_nodes, 2);
    }
    reveal_with_fuel(spec_first_index_from, 5);
}

/// NM-13 in values and cycle relations: toolbar windows are strictly increasing
/// (`1 < 7 < 30 < 365`) and both mode cycles return to the start in 3 steps.
pub proof fn lemma_nm13_mode_cycles_and_windows(size_mode: SizeMode, label_mode: LabelMode)
    ensures
        spec_window_days(ActivityWindow::Hours24) == 1,
        spec_window_days(ActivityWindow::Days7) == 7,
        spec_window_days(ActivityWindow::Days30) == 30,
        spec_window_days(ActivityWindow::All) == 365,
        spec_window_days(ActivityWindow::Hours24) < spec_window_days(ActivityWindow::Days7),
        spec_window_days(ActivityWindow::Days7) < spec_window_days(ActivityWindow::Days30),
        spec_window_days(ActivityWindow::Days30) < spec_window_days(ActivityWindow::All),
        spec_next_size_mode(spec_next_size_mode(spec_next_size_mode(size_mode))) == size_mode,
        spec_next_size_mode(size_mode) != size_mode,
        spec_cycle_label_mode(spec_cycle_label_mode(spec_cycle_label_mode(label_mode)))
            == label_mode,
        spec_cycle_label_mode(label_mode) != label_mode,
{
}

/// NM-1 in values: what one own account sees of another one's messages counts
/// for that other one, at the most any of them saw, and for itself not.
pub proof fn lemma_nm1_own_messages_from_any_account_in_values()
    ensures
        ({
            let accounts = seq![
                AccountObs { account: 1, user_id: 100 },
                AccountObs { account: 2, user_id: 200 },
            ];
            let rooms = seq![
                RoomObsModel {
                    account: 1,
                    room: 10,
                    is_space: false,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 2,
                    room: 10,
                    is_space: false,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
            ];
            let people = seq![
                PersonObs { account: 1, person: 100, room: 10, msgs_in_window: 4 },
                PersonObs { account: 2, person: 100, room: 10, msgs_in_window: 9 },
            ];
            &&& spec_account_room_msgs(accounts, rooms, people, 1, 10) == 9
            &&& spec_account_room_msgs(accounts, rooms, people, 2, 10) == 0
        }),
{
    let accounts = seq![
        AccountObs { account: 1, user_id: 100 },
        AccountObs { account: 2, user_id: 200 },
    ];
    let rooms = seq![
        RoomObsModel {
            account: 1,
            room: 10,
            is_space: false,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 2,
            room: 10,
            is_space: false,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
    ];
    let people = seq![
        PersonObs { account: 1, person: 100, room: 10, msgs_in_window: 4 },
        PersonObs { account: 2, person: 100, room: 10, msgs_in_window: 9 },
    ];
    assert(accounts[0].account == 1 && accounts[1].account == 2);
    assert(rooms[0].account == 1 && rooms[1].account == 2);
    reveal_with_fuel(spec_account_room_msgs, 4);
    assert(people.drop_last()[0] == people[0]);
    assert(people.last() == people[1]);
    assert(people.drop_last().last() == people[0]);
}

/// NM-1 in values: of an account that isn't active nothing counts for the
/// hierarchy: no child it lists, no level that it knows, no claim of a parent,
/// nor that it takes a room for a space.
pub proof fn lemma_nm1_inactive_hierarchy_in_values()
    ensures
        ({
            let accounts = seq![AccountObs { account: 1, user_id: 100 }];
            let rooms = seq![
                RoomObsModel {
                    account: 1,
                    room: 10,
                    is_space: true,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 2,
                    room: 10,
                    is_space: true,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 0,
                    children: seq![20],
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 1,
                    room: 20,
                    is_space: false,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: seq![ParentClaim { space: 10, canonical: true, sender_level: 10 }],
                },
                RoomObsModel {
                    account: 2,
                    room: 20,
                    is_space: true,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: seq![ParentClaim { space: 10, canonical: true, sender_level: 100 }],
                },
            ];
            &&& !spec_space_lists_child(accounts, rooms, 10, 20)
            &&& !spec_space_allows_sender(accounts, rooms, 10, 10)
            &&& !spec_has_valid_parent(accounts, rooms, 10, 20, false)
            &&& !spec_is_merged_space(accounts, rooms, 20)
            &&& !spec_space_edge_exists(
                accounts,
                rooms,
                FilterModel {
                    account: None,
                    window: ActivityWindow::Days7,
                    show_hierarchy: true,
                    show_people: true,
                    max_people_per_room: 12,
                    max_people_total: 400,
                    kept: Seq::empty(),
                },
                10,
                20,
            )
        }),
{
    let accounts = seq![AccountObs { account: 1, user_id: 100 }];
    let rooms = seq![
        RoomObsModel {
            account: 1,
            room: 10,
            is_space: true,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 2,
            room: 10,
            is_space: true,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 0,
            children: seq![20],
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 1,
            room: 20,
            is_space: false,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: seq![ParentClaim { space: 10, canonical: true, sender_level: 10 }],
        },
        RoomObsModel {
            account: 2,
            room: 20,
            is_space: true,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: seq![ParentClaim { space: 10, canonical: true, sender_level: 100 }],
        },
    ];
    assert(accounts[0].account == 1);
    assert(rooms[1].children[0] == 20);
    assert(rooms[3].parents[0].space == 10);
}

/// NM-2 in values: an account that doesn't know a room as a space adds neither
/// children nor a level, though another does know it as one.
pub proof fn lemma_nm2_who_sees_no_space_lists_nothing_in_values()
    ensures
        ({
            let accounts = seq![
                AccountObs { account: 1, user_id: 100 },
                AccountObs { account: 2, user_id: 200 },
            ];
            let rooms = seq![
                RoomObsModel {
                    account: 1,
                    room: 10,
                    is_space: true,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 2,
                    room: 10,
                    is_space: false,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 0,
                    children: seq![20],
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 1,
                    room: 20,
                    is_space: false,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: seq![ParentClaim { space: 10, canonical: true, sender_level: 10 }],
                },
            ];
            &&& spec_is_merged_space(accounts, rooms, 10)
            &&& !spec_space_lists_child(accounts, rooms, 10, 20)
            &&& !spec_space_allows_sender(accounts, rooms, 10, 10)
            &&& !spec_space_edge_exists(
                accounts,
                rooms,
                FilterModel {
                    account: None,
                    window: ActivityWindow::Days7,
                    show_hierarchy: true,
                    show_people: true,
                    max_people_per_room: 12,
                    max_people_total: 400,
                    kept: Seq::empty(),
                },
                10,
                20,
            )
        }),
{
    let accounts = seq![
        AccountObs { account: 1, user_id: 100 },
        AccountObs { account: 2, user_id: 200 },
    ];
    let rooms = seq![
        RoomObsModel {
            account: 1,
            room: 10,
            is_space: true,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 2,
            room: 10,
            is_space: false,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 0,
            children: seq![20],
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 1,
            room: 20,
            is_space: false,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: seq![ParentClaim { space: 10, canonical: true, sender_level: 10 }],
        },
    ];
    assert(accounts[0].account == 1 && accounts[1].account == 2);
    assert(rooms[0].is_space);
    assert(rooms[1].children[0] == 20);
    assert(rooms[2].parents[0].space == 10);
}

/// NM-2 in values: a canonical claim of somebody who may not make it isn't made
/// good by another claim that is valid and not canonical.
pub proof fn lemma_nm2_the_canonical_claim_is_valid_itself_in_values()
    ensures
        ({
            let accounts = seq![AccountObs { account: 1, user_id: 100 }];
            let rooms = seq![
                RoomObsModel {
                    account: 1,
                    room: 10,
                    is_space: true,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 1,
                    room: 20,
                    is_space: false,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: seq![
                        ParentClaim { space: 10, canonical: true, sender_level: 0 },
                        ParentClaim { space: 10, canonical: false, sender_level: 50 },
                    ],
                },
            ];
            &&& spec_space_edge_exists(
                accounts,
                rooms,
                FilterModel {
                    account: None,
                    window: ActivityWindow::Days7,
                    show_hierarchy: true,
                    show_people: true,
                    max_people_per_room: 12,
                    max_people_total: 400,
                    kept: Seq::empty(),
                },
                10,
                20,
            )
            &&& spec_space_edge_kind(accounts, rooms, 10, 20) == SpaceEdgeKind::Listed
        }),
{
    let accounts = seq![AccountObs { account: 1, user_id: 100 }];
    let rooms = seq![
        RoomObsModel {
            account: 1,
            room: 10,
            is_space: true,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 1,
            room: 20,
            is_space: false,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: seq![
                ParentClaim { space: 10, canonical: true, sender_level: 0 },
                ParentClaim { space: 10, canonical: false, sender_level: 50 },
            ],
        },
    ];
    assert(accounts[0].account == 1);
    assert(rooms[0].room == 10 && rooms[1].room == 20);
    assert(rooms[1].parents[0].space == 10 && rooms[1].parents[1].space == 10);
    assert(spec_space_allows_sender(accounts, rooms, 10, 50));
    assert(spec_obs_valid_parent(accounts, rooms, rooms[1], 10, false));
}

/// NM-6 in values: with one account chosen, the edges between what it sees are
/// those that any active account knows of.
pub proof fn lemma_nm6_a_filter_keeps_what_others_saw_in_values()
    ensures
        ({
            let accounts = seq![
                AccountObs { account: 1, user_id: 100 },
                AccountObs { account: 2, user_id: 200 },
            ];
            let rooms = seq![
                RoomObsModel {
                    account: 1,
                    room: 10,
                    is_space: true,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 2,
                    room: 10,
                    is_space: true,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 50,
                    children: seq![20],
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 1,
                    room: 20,
                    is_space: false,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 2,
                    room: 20,
                    is_space: false,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
            ];
            let people = seq![
                PersonObs { account: 1, person: 300, room: 10, msgs_in_window: 5 },
                PersonObs { account: 2, person: 300, room: 20, msgs_in_window: 7 },
            ];
            let f1 = FilterModel {
                account: Some(1),
                window: ActivityWindow::Days7,
                show_hierarchy: true,
                show_people: true,
                max_people_per_room: 12,
                max_people_total: 400,
                kept: Seq::empty(),
            };
            &&& spec_space_edge_exists(accounts, rooms, f1, 10, 20)
            &&& spec_cand_person_edge(accounts, rooms, people, f1, 300, 10)
            &&& spec_cand_person_edge(accounts, rooms, people, f1, 300, 20)
        }),
{
    let accounts = seq![
        AccountObs { account: 1, user_id: 100 },
        AccountObs { account: 2, user_id: 200 },
    ];
    let rooms = seq![
        RoomObsModel {
            account: 1,
            room: 10,
            is_space: true,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 2,
            room: 10,
            is_space: true,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 50,
            children: seq![20],
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 1,
            room: 20,
            is_space: false,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 2,
            room: 20,
            is_space: false,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
    ];
    let people = seq![
        PersonObs { account: 1, person: 300, room: 10, msgs_in_window: 5 },
        PersonObs { account: 2, person: 300, room: 20, msgs_in_window: 7 },
    ];
    let f1 = FilterModel {
        account: Some(1),
        window: ActivityWindow::Days7,
        show_hierarchy: true,
        show_people: true,
        max_people_per_room: 12,
        max_people_total: 400,
        kept: Seq::empty(),
    };
    assert(accounts[0].account == 1 && accounts[1].account == 2);
    assert(rooms[0].account == 1 && rooms[1].account == 2 && rooms[2].account == 1
        && rooms[3].account == 2);
    assert(rooms[1].children[0] == 20);
    assert(people[0].person == 300 && people[1].person == 300);
    assert(spec_account_observes_room(accounts, rooms, 1, 10));
    assert(spec_account_observes_room(accounts, rooms, 2, 20));
}

/// NM-8 in values: the place in a room goes to who wrote more there, not to who
/// wrote more elsewhere.
pub proof fn lemma_nm8_in_a_room_its_messages_count_in_values()
    ensures
        ({
            let accounts = seq![AccountObs { account: 1, user_id: 100 }];
            let rooms = seq![
                RoomObsModel {
                    account: 1,
                    room: 10,
                    is_space: false,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 1,
                    room: 20,
                    is_space: false,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
            ];
            let people = seq![
                PersonObs { account: 1, person: 40, room: 10, msgs_in_window: 5 },
                PersonObs { account: 1, person: 40, room: 20, msgs_in_window: 50 },
                PersonObs { account: 1, person: 50, room: 10, msgs_in_window: 10 },
            ];
            let f = FilterModel {
                account: None,
                window: ActivityWindow::Days7,
                show_hierarchy: false,
                show_people: true,
                max_people_per_room: 1,
                max_people_total: 10,
                kept: Seq::empty(),
            };
            &&& spec_stage1_edge(accounts, rooms, people, f, 50, 10)
            &&& !spec_stage1_edge(accounts, rooms, people, f, 40, 10)
        }),
{
    let accounts = seq![AccountObs { account: 1, user_id: 100 }];
    let rooms = seq![
        RoomObsModel {
            account: 1,
            room: 10,
            is_space: false,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 1,
            room: 20,
            is_space: false,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
    ];
    let people = seq![
        PersonObs { account: 1, person: 40, room: 10, msgs_in_window: 5 },
        PersonObs { account: 1, person: 40, room: 20, msgs_in_window: 50 },
        PersonObs { account: 1, person: 50, room: 10, msgs_in_window: 10 },
    ];
    let f = FilterModel {
        account: None,
        window: ActivityWindow::Days7,
        show_hierarchy: false,
        show_people: true,
        max_people_per_room: 1,
        max_people_total: 10,
        kept: Seq::empty(),
    };
    lemma_people_ids_set_members(people);
    assert(accounts[0].account == 1);
    assert(rooms[0].room == 10 && rooms[1].room == 20);
    assert(people[0].person == 40 && people[1].person == 40 && people[2].person == 50);
    assert(spec_account_observes_room(accounts, rooms, 1, 10));
    assert(spec_account_observes_room(accounts, rooms, 1, 20));
    assert(spec_person_room_msgs(accounts, rooms, people, 40, 10) == 5) by {
        reveal_with_fuel(spec_person_room_msgs, 5);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 50, 10) == 10) by {
        reveal_with_fuel(spec_person_room_msgs, 5);
    }
    assert(spec_cand_person_edge(accounts, rooms, people, f, 40, 10));
    assert(spec_cand_person_edge(accounts, rooms, people, f, 50, 10));
    assert(spec_room_outranking_set(accounts, rooms, people, f, 10, 50) =~= Set::empty());
    assert(spec_room_outranking_set(accounts, rooms, people, f, 10, 40).contains(50));
    assert(spec_room_outranking_set(accounts, rooms, people, f, 10, 40) =~= Set::empty().insert(
        50u64,
    ));
}

/// NM-11: whatever a hull holds besides the space is its own canonical child,
/// and not a child's.
pub proof fn lemma_nm11_a_hull_holds_direct_children(
    graph: NetworkGraphModel,
    space_id: u64,
    m: NodeRef,
)
    requires
        spec_canonical_hull(graph, space_id).contains(m),
        m != (NodeRef { kind: NodeKind::Space, id: space_id }),
    ensures
        exists|e: int|
            0 <= e < graph.space_edges.len() && (#[trigger] graph.space_edges[e]).parent == space_id
                && graph.space_edges[e].child == m.id && graph.space_edges[e].kind
                == SpaceEdgeKind::Canonical,
{
    lemma_nm11_canonical_hull_sound(graph, space_id);
}

/// NM-4: accounts, spaces, rooms, people, whatever their numbers.
pub proof fn lemma_nm4_order_of_kinds(a: u64, b: u64)
    ensures
        spec_node_ref_lt(
            NodeRef { kind: NodeKind::Account, id: a },
            NodeRef { kind: NodeKind::Space, id: b },
        ),
        spec_node_ref_lt(
            NodeRef { kind: NodeKind::Space, id: a },
            NodeRef { kind: NodeKind::Room, id: b },
        ),
        spec_node_ref_lt(
            NodeRef { kind: NodeKind::Room, id: a },
            NodeRef { kind: NodeKind::Person, id: b },
        ),
{
}

/// NM-12 in values: a node that is listed twice is stepped from where it stands
/// first.
pub proof fn lemma_nm12_first_of_duplicates_in_values()
    ensures
        ({
            let a = NodeRef { kind: NodeKind::Account, id: 1 };
            let s = NodeRef { kind: NodeKind::Space, id: 10 };
            let r = NodeRef { kind: NodeKind::Room, id: 20 };
            spec_step_selection(seq![a, s, a, r], Some(a), StepDir::Next) == Some(s)
        }),
{
    reveal_with_fuel(spec_first_index_from, 5);
}

/// NM-8 in values: a person is seen in a space as in a room.
pub proof fn lemma_nm8_people_of_spaces_in_values()
    ensures
        ({
            let accounts = seq![AccountObs { account: 1, user_id: 100 }];
            let rooms = seq![
                RoomObsModel {
                    account: 1,
                    room: 10,
                    is_space: true,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
            ];
            let people = seq![PersonObs { account: 1, person: 300, room: 10, msgs_in_window: 5 }];
            &&& spec_cand_person_edge(
                accounts,
                rooms,
                people,
                FilterModel {
                    account: None,
                    window: ActivityWindow::Days7,
                    show_hierarchy: true,
                    show_people: true,
                    max_people_per_room: 12,
                    max_people_total: 400,
                    kept: Seq::empty(),
                },
                300,
                10,
            )
        }),
{
    let accounts = seq![AccountObs { account: 1, user_id: 100 }];
    let rooms = seq![
        RoomObsModel {
            account: 1,
            room: 10,
            is_space: true,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
    ];
    let people = seq![PersonObs { account: 1, person: 300, room: 10, msgs_in_window: 5 }];
    assert(accounts[0].account == 1);
    assert(rooms[0].room == 10 && people[0].person == 300);
    assert(spec_account_observes_room(accounts, rooms, 1, 10));
}

/// NM-8 in values: nine messages in one room come before one in each of two.
pub proof fn lemma_nm8_messages_before_rooms_in_values()
    ensures
        ({
            let accounts = seq![AccountObs { account: 1, user_id: 100 }];
            let rooms = seq![
                RoomObsModel {
                    account: 1,
                    room: 10,
                    is_space: false,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 1,
                    room: 20,
                    is_space: false,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
                RoomObsModel {
                    account: 1,
                    room: 30,
                    is_space: false,
                    members: 5,
                    msgs_in_window: 1,
                    observed_span_days: 7,
                    child_level: 50,
                    children: Seq::empty(),
                    parents: Seq::empty(),
                },
            ];
            let people = seq![
                PersonObs { account: 1, person: 40, room: 10, msgs_in_window: 1 },
                PersonObs { account: 1, person: 40, room: 20, msgs_in_window: 1 },
                PersonObs { account: 1, person: 50, room: 30, msgs_in_window: 9 },
            ];
            let f = FilterModel {
                account: None,
                window: ActivityWindow::Days7,
                show_hierarchy: false,
                show_people: true,
                max_people_per_room: 1,
                max_people_total: 1,
                kept: Seq::empty(),
            };
            &&& spec_emitted_person(accounts, rooms, people, f, 50)
            &&& !spec_emitted_person(accounts, rooms, people, f, 40)
        }),
{
    let accounts = seq![AccountObs { account: 1, user_id: 100 }];
    let rooms = seq![
        RoomObsModel {
            account: 1,
            room: 10,
            is_space: false,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 1,
            room: 20,
            is_space: false,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
        RoomObsModel {
            account: 1,
            room: 30,
            is_space: false,
            members: 5,
            msgs_in_window: 1,
            observed_span_days: 7,
            child_level: 50,
            children: Seq::empty(),
            parents: Seq::empty(),
        },
    ];
    let people = seq![
        PersonObs { account: 1, person: 40, room: 10, msgs_in_window: 1 },
        PersonObs { account: 1, person: 40, room: 20, msgs_in_window: 1 },
        PersonObs { account: 1, person: 50, room: 30, msgs_in_window: 9 },
    ];
    let f = FilterModel {
        account: None,
        window: ActivityWindow::Days7,
        show_hierarchy: false,
        show_people: true,
        max_people_per_room: 1,
        max_people_total: 1,
        kept: Seq::empty(),
    };
    lemma_people_ids_set_members(people);
    lemma_room_ids_set_members(rooms);
    assert(accounts[0].account == 1);
    assert(rooms[0].room == 10 && rooms[1].room == 20 && rooms[2].room == 30);
    assert(people[0].person == 40 && people[1].person == 40 && people[2].person == 50);
    assert(spec_account_observes_room(accounts, rooms, 1, 10));
    assert(spec_account_observes_room(accounts, rooms, 1, 20));
    assert(spec_account_observes_room(accounts, rooms, 1, 30));
    assert(spec_person_room_msgs(accounts, rooms, people, 40, 10) == 1) by {
        reveal_with_fuel(spec_person_room_msgs, 5);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 40, 20) == 1) by {
        reveal_with_fuel(spec_person_room_msgs, 5);
    }
    assert(spec_person_room_msgs(accounts, rooms, people, 50, 30) == 9) by {
        reveal_with_fuel(spec_person_room_msgs, 5);
    }
    assert(spec_cand_person_edge(accounts, rooms, people, f, 40, 10));
    assert(spec_cand_person_edge(accounts, rooms, people, f, 40, 20));
    assert(spec_cand_person_edge(accounts, rooms, people, f, 50, 30));
    assert(!spec_cand_person_edge(accounts, rooms, people, f, 40, 30));
    assert(!spec_cand_person_edge(accounts, rooms, people, f, 50, 10));
    assert(!spec_cand_person_edge(accounts, rooms, people, f, 50, 20));
    assert(spec_person_cand_rooms(accounts, rooms, people, f, 40) =~= Set::empty().insert(
        10u64,
    ).insert(20u64));
    assert(spec_person_cand_rooms(accounts, rooms, people, f, 50) =~= Set::empty().insert(30u64));
    assert(spec_cand_person_msgs(accounts, rooms, people, f, 40) == 2) by {
        lemma_cand_person_msgs_two(accounts, rooms, people, f, 40, 10, 20);
    }
    assert(spec_cand_person_msgs(accounts, rooms, people, f, 50) == 9) by {
        lemma_cand_person_msgs_one(accounts, rooms, people, f, 50, 30);
    }
    assert(spec_room_outranking_set(accounts, rooms, people, f, 30, 50) =~= Set::empty());
    assert(spec_stage1_edge(accounts, rooms, people, f, 50, 30));
    assert(spec_total_outranking_set(accounts, rooms, people, f, 50) =~= Set::empty());
    assert(spec_total_outranking_set(accounts, rooms, people, f, 40) =~= Set::empty().insert(
        50u64,
    ));
}

} // verus!
