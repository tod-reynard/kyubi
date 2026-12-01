// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The space chain: which spaces' layers apply to a room, found by walking
//! from the room to its primary parent and on
//! ([configuration.md](../../../../docs/configuration.md), *The space chain*).
//!
//! `kyubi-matrix` passes the raw facts it observed as a [`SpaceGraph`]: the
//! child and parent edges, which spaces the account has joined, the
//! `canonical` flags, each parent event's sender power level, the level each
//! space requires for `m.space.child`, and the `settings_parent` pins of the
//! account file. [`space_chain`] decides candidacy, parent-event validity and
//! the primary parent itself (SR-6).
//!
//! A room is named by its room ID as UTF-8 bytes. "The lowest room ID" is the
//! least in the lexicographic order of those bytes, which is the order of the
//! Unicode code points. A graph may name a room in several entries: a fact
//! holds when any entry of that room states it, so nothing depends on the
//! order the entries are listed in.
#[cfg(verus_only)]
use super::layer::bytes_model;
use super::seqs::{bytes_copy, bytes_eq, bytes_le};
#[cfg(verus_only)]
use super::seqs::{
    lemma_lex_le_antisymmetric, lemma_lex_le_reflexive, lemma_lex_le_total,
    lemma_lex_le_transitive, lex_le,
};
use vstd::prelude::*;

verus! {

/// The model of a [`ParentEvent`].
pub ghost struct ParentModel {
    /// The parent space the event names.
    pub parent: Seq<u8>,
    /// Its `canonical` flag.
    pub canonical: bool,
    /// The sender's power level in the parent space.
    pub sender_level: i64,
}

/// The model of a [`RoomFacts`].
pub ghost struct RoomModel {
    /// The room ID.
    pub id: Seq<u8>,
    /// The account has joined it and it is a space.
    pub joined_space: bool,
    /// The rooms its `m.space.child` events list.
    pub children: Seq<Seq<u8>>,
    /// The power level it requires for `m.space.child`.
    pub child_level: i64,
    /// Its `m.space.parent` events.
    pub parents: Seq<ParentModel>,
    /// The `settings_parent` pin of its table in the account file.
    pub settings_parent: Option<Seq<u8>>,
}

/// One entry of a space chain.
pub ghost struct HopModel {
    /// The space.
    pub space: Seq<u8>,
    /// What selected it.
    pub how: Hop,
}

/// The model of a [`SpaceChain`].
pub ghost struct ChainModel {
    /// The room the chain was walked from, for a room context.
    pub room: Option<Seq<u8>>,
    /// The spaces whose layers apply, nearest first.
    pub hops: Seq<HopModel>,
}

/// The models of a list of room IDs.
pub open spec fn ids_model(ids: Seq<Vec<u8>>) -> Seq<Seq<u8>> {
    Seq::new(ids.len(), |i: int| ids[i]@)
}

/// The models of a list of parent events.
pub open spec fn parents_model(parents: Seq<ParentEvent>) -> Seq<ParentModel> {
    Seq::new(parents.len(), |i: int| parents[i]@)
}

/// Whether an entry says the account has joined the space `p`.
pub open spec fn node_joined(node: RoomModel, p: Seq<u8>) -> bool {
    node.id == p && node.joined_space
}

/// Whether an entry of `p` lists the room `r` as a child.
pub open spec fn node_lists(node: RoomModel, p: Seq<u8>, r: Seq<u8>) -> bool {
    node.id == p && node.children.contains(r)
}

/// Whether an entry of `p` lets a sender of power level `level` send
/// `m.space.child`.
pub open spec fn node_lets_send(node: RoomModel, p: Seq<u8>, level: i64) -> bool {
    node.id == p && level >= node.child_level
}

/// Whether an entry of `r` pins `p` as its parent for settings.
pub open spec fn node_pins(node: RoomModel, r: Seq<u8>, p: Seq<u8>) -> bool {
    node.id == r && node.settings_parent == Some(p)
}

/// Whether an entry of `r` holds the parent event `event`.
pub open spec fn node_has_event(node: RoomModel, r: Seq<u8>, event: ParentModel) -> bool {
    node.id == r && node.parents.contains(event)
}

/// Whether the account has joined the space `p`.
pub open spec fn joined_space(g: Seq<RoomModel>, p: Seq<u8>) -> bool {
    exists|i: int| 0 <= i < g.len() && node_joined(#[trigger] g[i], p)
}

/// Whether the space `p` lists the room `r` in an `m.space.child` event.
pub open spec fn lists_child(g: Seq<RoomModel>, p: Seq<u8>, r: Seq<u8>) -> bool {
    exists|i: int| 0 <= i < g.len() && node_lists(#[trigger] g[i], p, r)
}

/// Whether a sender of power level `level` may send `m.space.child` in `p`.
pub open spec fn may_send_child(g: Seq<RoomModel>, p: Seq<u8>, level: i64) -> bool {
    exists|i: int| 0 <= i < g.len() && node_lets_send(#[trigger] g[i], p, level)
}

/// Whether the table of `r` pins `p` with `settings_parent`.
pub open spec fn pinned_to(g: Seq<RoomModel>, r: Seq<u8>, p: Seq<u8>) -> bool {
    exists|i: int| 0 <= i < g.len() && node_pins(#[trigger] g[i], r, p)
}

/// Whether the room `r` holds the parent event `event`.
pub open spec fn parent_event(g: Seq<RoomModel>, r: Seq<u8>, event: ParentModel) -> bool {
    exists|i: int| 0 <= i < g.len() && node_has_event(#[trigger] g[i], r, event)
}

/// SR-6. Parent-event validity: an `m.space.parent` event in `r` is valid
/// exactly when the parent lists `r` as a child, or the event's sender may
/// send `m.space.child` in the parent.
pub open spec fn event_valid(g: Seq<RoomModel>, r: Seq<u8>, event: ParentModel) -> bool {
    lists_child(g, event.parent, r) || may_send_child(g, event.parent, event.sender_level)
}

/// Whether `event` is a valid parent event of `r` that names `p`, and is
/// canonical when only canonical events are wanted.
pub open spec fn event_names(
    g: Seq<RoomModel>,
    r: Seq<u8>,
    p: Seq<u8>,
    canonical_only: bool,
    event: ParentModel,
) -> bool {
    &&& parent_event(g, r, event)
    &&& event.parent == p
    &&& canonical_only ==> event.canonical
    &&& event_valid(g, r, event)
}

/// Whether a valid parent event of `r` names `p`.
pub open spec fn named_by_parent(
    g: Seq<RoomModel>,
    r: Seq<u8>,
    p: Seq<u8>,
    canonical_only: bool,
) -> bool {
    exists|event: ParentModel| #[trigger] event_names(g, r, p, canonical_only, event)
}

/// SR-6. Candidacy: a candidate for `r` is a space the account has joined
/// that lists `r` as a child or is named by a valid parent event of `r`.
pub open spec fn candidate(g: Seq<RoomModel>, r: Seq<u8>, p: Seq<u8>) -> bool {
    joined_space(g, p) && (lists_child(g, p, r) || named_by_parent(g, r, p, false))
}

/// The candidates one rule of the primary-parent rule chooses among: those
/// the table of `r` pins, or those a valid canonical parent event names.
pub open spec fn chosen(g: Seq<RoomModel>, r: Seq<u8>, pinned: bool, p: Seq<u8>) -> bool {
    candidate(g, r, p) && if pinned {
        pinned_to(g, r, p)
    } else {
        named_by_parent(g, r, p, true)
    }
}

/// Whether `p` is the one a rule chooses: among its candidates, the lowest
/// room ID.
pub open spec fn is_least_chosen(g: Seq<RoomModel>, r: Seq<u8>, pinned: bool, p: Seq<u8>) -> bool {
    chosen(g, r, pinned, p) && forall|q: Seq<u8>| #[trigger]
        chosen(g, r, pinned, q) ==> lex_le(p, q)
}

/// The one a rule chooses.
pub open spec fn least_chosen(g: Seq<RoomModel>, r: Seq<u8>, pinned: bool) -> Seq<u8> {
    choose|p: Seq<u8>| is_least_chosen(g, r, pinned, p)
}

/// SR-6. The primary-parent rule: the pinned parent; otherwise, among the
/// candidates a valid canonical parent event names, the lowest room ID;
/// otherwise none (Q31).
pub open spec fn primary_parent(g: Seq<RoomModel>, r: Seq<u8>) -> Option<HopModel> {
    if exists|p: Seq<u8>| chosen(g, r, true, p) {
        Some(HopModel { space: least_chosen(g, r, true), how: Hop::Pin })
    } else if exists|p: Seq<u8>| chosen(g, r, false, p) {
        Some(HopModel { space: least_chosen(g, r, false), how: Hop::Canonical })
    } else {
        None
    }
}

/// SR-6. The walk: from `cur` to its primary parent and on, until a room has
/// no primary parent, its primary parent was already visited, or `fuel` hops
/// were taken.
pub open spec fn walk(g: Seq<RoomModel>, cur: Seq<u8>, visited: Seq<Seq<u8>>, fuel: nat) -> Seq<
    HopModel,
>
    decreases fuel,
{
    if fuel == 0 {
        Seq::empty()
    } else {
        match primary_parent(g, cur) {
            None => Seq::empty(),
            Some(hop) => if visited.contains(hop.space) {
                Seq::empty()
            } else {
                seq![hop] + walk(g, hop.space, visited.push(hop.space), (fuel - 1) as nat)
            },
        }
    }
}

/// SR-6. The space chain of a context. A room's chain is the walk from the
/// room, of at most 8 spaces. A space's chain starts with the space itself,
/// marked [`Hop::Own`], and continues with the walk from it, 8 entries at
/// most in all.
pub open spec fn spec_space_chain(
    g: Seq<RoomModel>,
    start: Seq<u8>,
    kind: StartKind,
) -> ChainModel {
    match kind {
        StartKind::Room => ChainModel { room: Some(start), hops: walk(g, start, seq![start], 8) },
        StartKind::Space => ChainModel {
            room: None,
            hops: seq![HopModel { space: start, how: Hop::Own }] + walk(g, start, seq![start], 7),
        },
    }
}

/// SR-13. Whether every hop from the context to the chain entry `depth` was
/// selected by a pin: no entry up to it was selected by a canonical parent
/// event alone.
pub open spec fn pinned_through(chain: ChainModel, depth: int) -> bool {
    &&& 0 <= depth < chain.hops.len()
    &&& forall|i: int| 0 <= i <= depth ==> !((#[trigger] chain.hops[i]).how is Canonical)
}

/// SR-6. Whether two graphs state the same facts.
pub open spec fn same_facts(a: Seq<RoomModel>, b: Seq<RoomModel>) -> bool {
    &&& forall|p: Seq<u8>|
        #![trigger joined_space(a, p)]
        #![trigger joined_space(b, p)]
        joined_space(a, p) == joined_space(b, p)
    &&& forall|p: Seq<u8>, r: Seq<u8>|
        #![trigger lists_child(a, p, r)]
        #![trigger lists_child(b, p, r)]
        lists_child(a, p, r) == lists_child(b, p, r)
    &&& forall|p: Seq<u8>, level: i64|
        #![trigger may_send_child(a, p, level)]
        #![trigger may_send_child(b, p, level)]
        may_send_child(a, p, level) == may_send_child(b, p, level)
    &&& forall|r: Seq<u8>, p: Seq<u8>|
        #![trigger pinned_to(a, r, p)]
        #![trigger pinned_to(b, r, p)]
        pinned_to(a, r, p) == pinned_to(b, r, p)
    &&& forall|r: Seq<u8>, event: ParentModel|
        #![trigger parent_event(a, r, event)]
        #![trigger parent_event(b, r, event)]
        parent_event(a, r, event) == parent_event(b, r, event)
}

/// One `m.space.parent` event of a room.
pub struct ParentEvent {
    /// The room ID of the parent space the event names, its state key.
    pub parent: Vec<u8>,
    /// The event's `canonical` flag.
    pub canonical: bool,
    /// The power level the event's sender has in the parent space.
    pub sender_level: i64,
}

impl View for ParentEvent {
    type V = ParentModel;

    open spec fn view(&self) -> ParentModel {
        ParentModel {
            parent: self.parent@,
            canonical: self.canonical,
            sender_level: self.sender_level,
        }
    }
}

/// What the account observed of one room or space.
pub struct RoomFacts {
    /// The room ID, as UTF-8 bytes.
    pub id: Vec<u8>,
    /// The account's membership is `join` and the room is a space. A space
    /// the account has not joined is no candidate, because the account
    /// cannot check its state.
    pub joined_space: bool,
    /// The room IDs its `m.space.child` events list.
    pub children: Vec<Vec<u8>>,
    /// The power level the room requires for sending `m.space.child`.
    pub child_level: i64,
    /// The room's `m.space.parent` events.
    pub parents: Vec<ParentEvent>,
    /// The reserved key `settings_parent` of the room's or space's table in
    /// the account file: the space the user pinned.
    pub settings_parent: Option<Vec<u8>>,
}

impl View for RoomFacts {
    type V = RoomModel;

    open spec fn view(&self) -> RoomModel {
        RoomModel {
            id: self.id@,
            joined_space: self.joined_space,
            children: ids_model(self.children@),
            child_level: self.child_level,
            parents: parents_model(self.parents@),
            settings_parent: bytes_model(self.settings_parent),
        }
    }
}

/// The space facts of one account, as `kyubi-matrix` observed them.
pub struct SpaceGraph {
    /// One entry for each room or space the facts speak of.
    pub rooms: Vec<RoomFacts>,
}

impl View for SpaceGraph {
    type V = Seq<RoomModel>;

    open spec fn view(&self) -> Seq<RoomModel> {
        Seq::new(self.rooms@.len(), |i: int| self.rooms@[i]@)
    }
}

/// What a context's chain is walked from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StartKind {
    /// An (account, room) context.
    Room,
    /// An (account, space) context: the space is the innermost entry of its
    /// own chain.
    Space,
}

/// What selected an entry of a space chain.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Hop {
    /// The entry is the context's own space, which no binding brought in.
    Own,
    /// A `settings_parent` pin selected it.
    Pin,
    /// A valid canonical parent event selected it, by the lowest room ID.
    Canonical,
}

/// One entry of a [`SpaceChain`].
struct ChainEntry {
    /// The space's room ID.
    space: Vec<u8>,
    /// What selected it.
    how: Hop,
}

impl View for ChainEntry {
    type V = HopModel;

    closed spec fn view(&self) -> HopModel {
        HopModel { space: self.space@, how: self.how }
    }
}

/// The models of a chain's entries.
spec fn hops_model(hops: Seq<ChainEntry>) -> Seq<HopModel> {
    Seq::new(hops.len(), |i: int| hops[i]@)
}

/// The space chain of a context: the spaces whose layers apply, nearest
/// first, each with what selected it. Only [`space_chain`] and
/// [`SpaceChain::none`] make one, so no caller can mark a hop as pinned
/// (SR-13).
pub struct SpaceChain {
    /// The room the chain was walked from, for a room context.
    room: Option<Vec<u8>>,
    /// The entries, nearest first.
    hops: Vec<ChainEntry>,
}

impl View for SpaceChain {
    type V = ChainModel;

    closed spec fn view(&self) -> ChainModel {
        ChainModel { room: bytes_model(self.room), hops: hops_model(self.hops@) }
    }
}

impl SpaceChain {
    /// SR-6. A chain has at most 8 entries.
    #[verifier::type_invariant]
    spec fn bounded(self) -> bool {
        self.hops@.len() <= 8
    }

    /// The chain of a context without a room or space: no space layer and no
    /// room layer applies to it.
    pub fn none() -> (chain: SpaceChain)
        ensures
            chain@ == (ChainModel { room: None, hops: Seq::empty() }),
    {
        let chain = SpaceChain { room: None, hops: Vec::new() };
        proof {
            assert(hops_model(chain.hops@) =~= Seq::<HopModel>::empty());
        }
        chain
    }

    /// The number of entries, at most 8.
    pub fn len(&self) -> (n: usize)
        ensures
            n == self@.hops.len(),
            n <= 8,
    {
        proof {
            use_type_invariant(self);
        }
        self.hops.len()
    }

    /// Whether the chain has no entry.
    pub fn is_empty(&self) -> (empty: bool)
        ensures
            empty == (self@.hops.len() == 0),
    {
        self.hops.len() == 0
    }

    /// The room ID of the entry `at`, counted from the nearest space.
    pub fn space(&self, at: usize) -> (id: Option<&[u8]>)
        ensures
            match id {
                Some(bytes) => at < self@.hops.len() && bytes@ == self@.hops[at as int].space,
                None => at >= self@.hops.len(),
            },
    {
        if at < self.hops.len() {
            Some(self.hops.as_slice()[at].space.as_slice())
        } else {
            None
        }
    }

    /// What selected the entry `at`, counted from the nearest space.
    pub fn how(&self, at: usize) -> (how: Option<Hop>)
        ensures
            match how {
                Some(h) => at < self@.hops.len() && h == self@.hops[at as int].how,
                None => at >= self@.hops.len(),
            },
    {
        if at < self.hops.len() {
            Some(self.hops.as_slice()[at].how)
        } else {
            None
        }
    }

    /// The room the chain was walked from, for a room context.
    pub fn room(&self) -> (id: Option<&[u8]>)
        ensures
            match id {
                Some(bytes) => self@.room == Some(bytes@),
                None => self@.room is None,
            },
    {
        match &self.room {
            Some(id) => Some(id.as_slice()),
            None => None,
        }
    }

    /// SR-13. Whether every hop from the context to the entry `depth` was
    /// selected by a pin.
    pub fn pinned_through(&self, depth: u8) -> (pinned: bool)
        ensures
            pinned == pinned_through(self@, depth as int),
    {
        let last = depth as usize;
        if last >= self.hops.len() {
            return false;
        }
        let mut i: usize = 0;
        while i <= last
            invariant
                last == depth,
                last < self.hops@.len(),
                i <= last + 1,
                forall|k: int| 0 <= k < i ==> !((#[trigger] self@.hops[k]).how is Canonical),
            decreases last + 1 - i,
        {
            if matches!(self.hops.as_slice()[i].how, Hop::Canonical) {
                proof {
                    assert(self@.hops[i as int].how is Canonical);
                }
                return false;
            }
            i += 1;
        }
        true
    }
}

/// Whether a list of room IDs holds `id`.
fn ids_contain(ids: &Vec<Vec<u8>>, id: &[u8]) -> (found: bool)
    ensures
        found == ids_model(ids@).contains(id@),
{
    let mut i: usize = 0;
    while i < ids.len()
        invariant
            i <= ids@.len(),
            forall|k: int| 0 <= k < i ==> #[trigger] ids_model(ids@)[k] != id@,
        decreases ids@.len() - i,
    {
        if bytes_eq(ids.as_slice()[i].as_slice(), id) {
            proof {
                assert(ids_model(ids@)[i as int] == id@);
            }
            return true;
        }
        proof {
            assert(ids_model(ids@)[i as int] != id@);
        }
        i += 1;
    }
    false
}

/// Whether the account has joined the space `p`.
fn is_joined_space(graph: &SpaceGraph, p: &[u8]) -> (found: bool)
    ensures
        found == joined_space(graph@, p@),
{
    let mut i: usize = 0;
    while i < graph.rooms.len()
        invariant
            i <= graph.rooms@.len(),
            forall|k: int| 0 <= k < i ==> !node_joined(#[trigger] graph@[k], p@),
        decreases graph.rooms@.len() - i,
    {
        let node = &graph.rooms.as_slice()[i];
        if node.joined_space && bytes_eq(node.id.as_slice(), p) {
            proof {
                assert(node_joined(graph@[i as int], p@));
            }
            return true;
        }
        i += 1;
    }
    false
}

/// Whether the space `p` lists the room `r` as a child.
fn does_list_child(graph: &SpaceGraph, p: &[u8], r: &[u8]) -> (found: bool)
    ensures
        found == lists_child(graph@, p@, r@),
{
    let mut i: usize = 0;
    while i < graph.rooms.len()
        invariant
            i <= graph.rooms@.len(),
            forall|k: int| 0 <= k < i ==> !node_lists(#[trigger] graph@[k], p@, r@),
        decreases graph.rooms@.len() - i,
    {
        let node = &graph.rooms.as_slice()[i];
        if bytes_eq(node.id.as_slice(), p) && ids_contain(&node.children, r) {
            proof {
                assert(node_lists(graph@[i as int], p@, r@));
            }
            return true;
        }
        i += 1;
    }
    false
}

/// Whether a sender of power level `level` may send `m.space.child` in `p`.
fn can_send_child(graph: &SpaceGraph, p: &[u8], level: i64) -> (found: bool)
    ensures
        found == may_send_child(graph@, p@, level),
{
    let mut i: usize = 0;
    while i < graph.rooms.len()
        invariant
            i <= graph.rooms@.len(),
            forall|k: int| 0 <= k < i ==> !node_lets_send(#[trigger] graph@[k], p@, level),
        decreases graph.rooms@.len() - i,
    {
        let node = &graph.rooms.as_slice()[i];
        if level >= node.child_level && bytes_eq(node.id.as_slice(), p) {
            proof {
                assert(node_lets_send(graph@[i as int], p@, level));
            }
            return true;
        }
        i += 1;
    }
    false
}

/// Whether the table of `r` pins `p`.
fn is_pinned_to(graph: &SpaceGraph, r: &[u8], p: &[u8]) -> (found: bool)
    ensures
        found == pinned_to(graph@, r@, p@),
{
    let mut i: usize = 0;
    while i < graph.rooms.len()
        invariant
            i <= graph.rooms@.len(),
            forall|k: int| 0 <= k < i ==> !node_pins(#[trigger] graph@[k], r@, p@),
        decreases graph.rooms@.len() - i,
    {
        let node = &graph.rooms.as_slice()[i];
        let pins = match &node.settings_parent {
            Some(pin) => bytes_eq(pin.as_slice(), p),
            None => false,
        };
        if pins && bytes_eq(node.id.as_slice(), r) {
            proof {
                assert(node_pins(graph@[i as int], r@, p@));
            }
            return true;
        }
        i += 1;
    }
    false
}

/// SR-6. Whether a parent event of `r` is valid.
fn is_event_valid(graph: &SpaceGraph, r: &[u8], event: &ParentEvent) -> (valid: bool)
    ensures
        valid == event_valid(graph@, r@, event@),
{
    does_list_child(graph, event.parent.as_slice(), r) || can_send_child(
        graph,
        event.parent.as_slice(),
        event.sender_level,
    )
}

/// Whether one of the events `events`, all parent events of `r`, is a valid
/// one that names `p`.
fn events_name(
    graph: &SpaceGraph,
    r: &[u8],
    p: &[u8],
    canonical_only: bool,
    events: &Vec<ParentEvent>,
) -> (found: bool)
    requires
        forall|j: int|
            0 <= j < events@.len() ==> parent_event(
                graph@,
                r@,
                #[trigger] parents_model(events@)[j],
            ),
    ensures
        found ==> named_by_parent(graph@, r@, p@, canonical_only),
        !found ==> forall|j: int|
            0 <= j < events@.len() ==> !event_names(
                graph@,
                r@,
                p@,
                canonical_only,
                #[trigger] parents_model(events@)[j],
            ),
{
    let mut j: usize = 0;
    while j < events.len()
        invariant
            j <= events@.len(),
            forall|k: int|
                0 <= k < events@.len() ==> parent_event(
                    graph@,
                    r@,
                    #[trigger] parents_model(events@)[k],
                ),
            forall|k: int|
                0 <= k < j ==> !event_names(
                    graph@,
                    r@,
                    p@,
                    canonical_only,
                    #[trigger] parents_model(events@)[k],
                ),
        decreases events@.len() - j,
    {
        let event = &events.as_slice()[j];
        proof {
            assert(parents_model(events@)[j as int] == event@);
        }
        if (!canonical_only || event.canonical) && bytes_eq(event.parent.as_slice(), p)
            && is_event_valid(graph, r, event) {
            proof {
                assert(event_names(graph@, r@, p@, canonical_only, event@));
            }
            return true;
        }
        j += 1;
    }
    false
}

/// Whether a valid parent event of `r` names `p`.
fn is_named_by_parent(graph: &SpaceGraph, r: &[u8], p: &[u8], canonical_only: bool) -> (found: bool)
    ensures
        found == named_by_parent(graph@, r@, p@, canonical_only),
{
    let mut i: usize = 0;
    while i < graph.rooms.len()
        invariant
            i <= graph.rooms@.len(),
            forall|k: int, event: ParentModel|
                0 <= k < i && node_has_event(#[trigger] graph@[k], r@, event)
                    ==> !#[trigger] event_names(graph@, r@, p@, canonical_only, event),
        decreases graph.rooms@.len() - i,
    {
        let node = &graph.rooms.as_slice()[i];
        if bytes_eq(node.id.as_slice(), r) {
            proof {
                assert forall|j: int| 0 <= j < node.parents@.len() implies parent_event(
                    graph@,
                    r@,
                    #[trigger] parents_model(node.parents@)[j],
                ) by {
                    assert(graph@[i as int].parents.contains(parents_model(node.parents@)[j]));
                    assert(node_has_event(graph@[i as int], r@, parents_model(node.parents@)[j]));
                }
            }
            if events_name(graph, r, p, canonical_only, &node.parents) {
                return true;
            }
            proof {
                assert forall|event: ParentModel|
                    node_has_event(graph@[i as int], r@, event) implies !#[trigger] event_names(
                    graph@,
                    r@,
                    p@,
                    canonical_only,
                    event,
                ) by {
                    let j = choose|j: int|
                        0 <= j < graph@[i as int].parents.len() && graph@[i as int].parents[j]
                            == event;
                    assert(parents_model(node.parents@)[j] == event);
                }
            }
        }
        i += 1;
    }
    proof {
        assert forall|event: ParentModel|
            !#[trigger] event_names(graph@, r@, p@, canonical_only, event) by {
            if parent_event(graph@, r@, event) {
                let k = choose|k: int|
                    0 <= k < graph@.len() && node_has_event(#[trigger] graph@[k], r@, event);
                assert(node_has_event(graph@[k], r@, event));
            }
        }
    }
    false
}

/// SR-6. Whether `p` is one of the candidates a rule chooses among.
fn is_chosen(graph: &SpaceGraph, r: &[u8], pinned: bool, p: &[u8]) -> (found: bool)
    ensures
        found == chosen(graph@, r@, pinned, p@),
{
    if !is_joined_space(graph, p) {
        return false;
    }
    if pinned {
        is_pinned_to(graph, r, p) && (does_list_child(graph, p, r) || is_named_by_parent(
            graph,
            r,
            p,
            false,
        ))
    } else {
        proof {
            // A valid canonical parent event is a valid parent event.
            if named_by_parent(graph@, r@, p@, true) {
                let event = choose|event: ParentModel| #[trigger]
                    event_names(graph@, r@, p@, true, event);
                assert(event_names(graph@, r@, p@, false, event));
            }
        }
        is_named_by_parent(graph, r, p, true)
    }
}

/// SR-6. The entry whose room ID is the lowest among the candidates a rule
/// chooses among.
fn least_candidate(graph: &SpaceGraph, r: &[u8], pinned: bool) -> (best: Option<usize>)
    ensures
        match best {
            Some(b) => b < graph@.len() && is_least_chosen(graph@, r@, pinned, graph@[b as int].id),
            None => forall|q: Seq<u8>| !#[trigger] chosen(graph@, r@, pinned, q),
        },
{
    let mut best: Option<usize> = None;
    let mut i: usize = 0;
    while i < graph.rooms.len()
        invariant
            i <= graph.rooms@.len(),
            graph@.len() == graph.rooms@.len(),
            match best {
                Some(b) => b < i && chosen(graph@, r@, pinned, graph@[b as int].id) && forall|
                    k: int,
                |
                    0 <= k < i && chosen(graph@, r@, pinned, (#[trigger] graph@[k]).id) ==> lex_le(
                        graph@[b as int].id,
                        graph@[k].id,
                    ),
                None => forall|k: int|
                    0 <= k < i ==> !chosen(graph@, r@, pinned, (#[trigger] graph@[k]).id),
            },
        decreases graph.rooms@.len() - i,
    {
        let id = graph.rooms.as_slice()[i].id.as_slice();
        proof {
            assert(graph@[i as int].id == id@);
        }
        if is_chosen(graph, r, pinned, id) {
            if let Some(b) = best {
                {
                    let old = graph.rooms.as_slice()[b].id.as_slice();
                    proof {
                        assert(graph@[b as int].id == old@);
                    }
                    if !bytes_le(old, id) {
                        proof {
                            lemma_lex_le_total(old@, id@);
                            lemma_lex_le_reflexive(id@);
                            assert forall|k: int|
                                0 <= k < i + 1 && chosen(
                                    graph@,
                                    r@,
                                    pinned,
                                    (#[trigger] graph@[k]).id,
                                ) implies lex_le(id@, graph@[k].id) by {
                                if k < i {
                                    lemma_lex_le_transitive(id@, old@, graph@[k].id);
                                }
                            }
                        }
                        best = Some(i);
                    }
                }
            } else {
                proof {
                    lemma_lex_le_reflexive(id@);
                }
                best = Some(i);
            }
        }
        i += 1;
    }
    proof {
        match best {
            Some(b) => {
                assert forall|q: Seq<u8>| #[trigger] chosen(graph@, r@, pinned, q) implies lex_le(
                    graph@[b as int].id,
                    q,
                ) by {
                    let k = choose|k: int|
                        0 <= k < graph@.len() && node_joined(#[trigger] graph@[k], q);
                    assert(chosen(graph@, r@, pinned, graph@[k].id));
                }
            },
            None => {
                assert forall|q: Seq<u8>| !#[trigger] chosen(graph@, r@, pinned, q) by {
                    if chosen(graph@, r@, pinned, q) {
                        let k = choose|k: int|
                            0 <= k < graph@.len() && node_joined(#[trigger] graph@[k], q);
                        assert(chosen(graph@, r@, pinned, graph@[k].id));
                    }
                }
            },
        }
    }
    best
}

/// The lowest room ID among a rule's candidates is one room ID.
proof fn lemma_least_chosen_is_unique(
    g: Seq<RoomModel>,
    r: Seq<u8>,
    pinned: bool,
    p: Seq<u8>,
    q: Seq<u8>,
)
    requires
        is_least_chosen(g, r, pinned, p),
        is_least_chosen(g, r, pinned, q),
    ensures
        p == q,
{
    lemma_lex_le_antisymmetric(p, q);
}

/// SR-6. The primary parent of `r`: the entry of the graph that names it,
/// and what selected it.
fn find_primary_parent(graph: &SpaceGraph, r: &[u8]) -> (found: Option<(usize, Hop)>)
    ensures
        match found {
            Some((at, how)) => at < graph@.len() && primary_parent(graph@, r@) == Some(
                HopModel { space: graph@[at as int].id, how },
            ),
            None => primary_parent(graph@, r@) is None,
        },
{
    match least_candidate(graph, r, true) {
        Some(at) => {
            proof {
                lemma_least_chosen_is_unique(
                    graph@,
                    r@,
                    true,
                    graph@[at as int].id,
                    least_chosen(graph@, r@, true),
                );
            }
            Some((at, Hop::Pin))
        },
        None => match least_candidate(graph, r, false) {
            Some(at) => {
                proof {
                    lemma_least_chosen_is_unique(
                        graph@,
                        r@,
                        false,
                        graph@[at as int].id,
                        least_chosen(graph@, r@, false),
                    );
                }
                Some((at, Hop::Canonical))
            },
            None => None,
        },
    }
}

/// SR-6. Selects the chain of spaces whose layers apply to a context, from
/// the raw space facts. `start` is the room ID of the context's room or
/// space.
///
/// It decides candidacy and parent-event validity itself, and at each room
/// takes the primary parent: the pinned parent, then the valid canonical
/// parents by lowest room ID, and otherwise none, so the chain ends there
/// (Q31). The walk keeps a visited set, so the chain repeats no space and
/// never holds the room it started from, and it has at most 8 entries. Each
/// entry records whether a pin selected it. The result is
/// `spec_space_chain` of the graph's facts, so it depends on them alone and
/// not on the order they are listed in.
pub fn space_chain(graph: &SpaceGraph, start: &[u8], kind: StartKind) -> (chain: SpaceChain)
    ensures
        chain@ == spec_space_chain(graph@, start@, kind),
{
    let mut hops: Vec<ChainEntry> = Vec::new();
    let mut visited: Vec<Vec<u8>> = Vec::new();
    visited.push(bytes_copy(start));
    let mut cur: Vec<u8> = bytes_copy(start);
    let mut fuel: u8 = 8;
    let room = match kind {
        StartKind::Room => Some(bytes_copy(start)),
        StartKind::Space => {
            hops.push(ChainEntry { space: bytes_copy(start), how: Hop::Own });
            fuel = 7;
            None
        },
    };
    let ghost target = spec_space_chain(graph@, start@, kind);
    proof {
        assert(ids_model(visited@) =~= seq![start@]);
        match kind {
            StartKind::Room => {
                assert(hops_model(hops@) =~= Seq::<HopModel>::empty());
                assert(target.hops =~= hops_model(hops@) + walk(
                    graph@,
                    cur@,
                    ids_model(visited@),
                    fuel as nat,
                ));
            },
            StartKind::Space => {
                assert(hops_model(hops@) =~= seq![HopModel { space: start@, how: Hop::Own }]);
            },
        }
    }
    while fuel > 0
        invariant
            hops@.len() + fuel <= 8,
            target.hops == hops_model(hops@) + walk(graph@, cur@, ids_model(visited@), fuel as nat),
        decreases fuel,
    {
        let ghost before = hops_model(hops@);
        let ghost seen = ids_model(visited@);
        match find_primary_parent(graph, cur.as_slice()) {
            None => {
                proof {
                    assert(before + Seq::<HopModel>::empty() =~= before);
                }
                fuel = 0;
            },
            Some((at, how)) => {
                let id = graph.rooms.as_slice()[at].id.as_slice();
                proof {
                    assert(graph@[at as int].id == id@);
                }
                if ids_contain(&visited, id) {
                    proof {
                        assert(before + Seq::<HopModel>::empty() =~= before);
                    }
                    fuel = 0;
                } else {
                    let ghost hop = HopModel { space: id@, how };
                    let ghost rest = walk(graph@, id@, seen.push(id@), (fuel - 1) as nat);
                    hops.push(ChainEntry { space: bytes_copy(id), how });
                    visited.push(bytes_copy(id));
                    cur = bytes_copy(id);
                    fuel -= 1;
                    proof {
                        assert(hops_model(hops@) =~= before.push(hop));
                        assert(ids_model(visited@) =~= seen.push(id@));
                        assert(before + (seq![hop] + rest) =~= before.push(hop) + rest);
                    }
                }
            },
        }
    }
    proof {
        assert(hops_model(hops@) + Seq::<HopModel>::empty() =~= hops_model(hops@));
    }
    SpaceChain { room, hops }
}

/// The walk takes at most `fuel` hops.
proof fn lemma_walk_is_bounded(g: Seq<RoomModel>, cur: Seq<u8>, visited: Seq<Seq<u8>>, fuel: nat)
    ensures
        walk(g, cur, visited, fuel).len() <= fuel,
    decreases fuel,
{
    hide(primary_parent);
    if fuel > 0 {
        match primary_parent(g, cur) {
            None => {},
            Some(hop) => {
                if !visited.contains(hop.space) {
                    lemma_walk_is_bounded(g, hop.space, visited.push(hop.space), (fuel - 1) as nat);
                }
            },
        }
    }
}

/// The walk enters no room it has visited, and no space twice.
proof fn lemma_walk_is_fresh(g: Seq<RoomModel>, cur: Seq<u8>, visited: Seq<Seq<u8>>, fuel: nat)
    ensures
        forall|i: int|
            0 <= i < walk(g, cur, visited, fuel).len() ==> !visited.contains(
                (#[trigger] walk(g, cur, visited, fuel)[i]).space,
            ),
        forall|i: int, j: int|
            #![trigger walk(g, cur, visited, fuel)[i], walk(g, cur, visited, fuel)[j]]
            0 <= i < j < walk(g, cur, visited, fuel).len() ==> walk(g, cur, visited, fuel)[i].space
                != walk(g, cur, visited, fuel)[j].space,
    decreases fuel,
{
    hide(primary_parent);
    if fuel > 0 {
        match primary_parent(g, cur) {
            None => {},
            Some(hop) => {
                if !visited.contains(hop.space) {
                    let seen = visited.push(hop.space);
                    let rest = walk(g, hop.space, seen, (fuel - 1) as nat);
                    let w = walk(g, cur, visited, fuel);
                    lemma_walk_is_fresh(g, hop.space, seen, (fuel - 1) as nat);
                    assert(w =~= seq![hop] + rest);
                    assert(seen[visited.len() as int] == hop.space);
                    assert forall|i: int| 0 <= i < w.len() implies !visited.contains(
                        (#[trigger] w[i]).space,
                    ) by {
                        if i > 0 {
                            assert(w[i] == rest[i - 1]);
                            if visited.contains(rest[i - 1].space) {
                                let k = choose|k: int|
                                    0 <= k < visited.len() && visited[k] == rest[i - 1].space;
                                assert(seen[k] == rest[i - 1].space);
                            }
                        }
                    }
                    assert forall|i: int, j: int|
                        #![trigger w[i], w[j]]
                        0 <= i < j < w.len() implies w[i].space != w[j].space by {
                        assert(w[j] == rest[j - 1]);
                        if i > 0 {
                            assert(w[i] == rest[i - 1]);
                        } else {
                            assert(!seen.contains(rest[j - 1].space));
                        }
                    }
                }
            },
        }
    }
}

/// Each entry of the walk is the primary parent of the room before it.
proof fn lemma_walk_follows_primary_parents(
    g: Seq<RoomModel>,
    cur: Seq<u8>,
    visited: Seq<Seq<u8>>,
    fuel: nat,
)
    ensures
        walk(g, cur, visited, fuel).len() > 0 ==> primary_parent(g, cur) == Some(
            walk(g, cur, visited, fuel)[0],
        ),
        forall|i: int|
            0 <= i && i + 1 < walk(g, cur, visited, fuel).len() ==> primary_parent(
                g,
                (#[trigger] walk(g, cur, visited, fuel)[i]).space,
            ) == Some(walk(g, cur, visited, fuel)[i + 1]),
        forall|i: int|
            0 <= i < walk(g, cur, visited, fuel).len() ==> !((#[trigger] walk(
                g,
                cur,
                visited,
                fuel,
            )[i]).how is Own),
    decreases fuel,
{
    hide(primary_parent);
    lemma_primary_parent_is_never_own(g, cur);
    if fuel > 0 {
        match primary_parent(g, cur) {
            None => {},
            Some(hop) => {
                if !visited.contains(hop.space) {
                    let seen = visited.push(hop.space);
                    let rest = walk(g, hop.space, seen, (fuel - 1) as nat);
                    let w = walk(g, cur, visited, fuel);
                    lemma_walk_follows_primary_parents(g, hop.space, seen, (fuel - 1) as nat);
                    assert(w =~= seq![hop] + rest);
                    assert forall|i: int| 0 <= i && i + 1 < w.len() implies primary_parent(
                        g,
                        (#[trigger] w[i]).space,
                    ) == Some(w[i + 1]) by {
                        assert(w[i + 1] == rest[i]);
                        if i > 0 {
                            assert(w[i] == rest[i - 1]);
                        }
                    }
                    assert forall|i: int| 0 <= i < w.len() implies !((
                    #[trigger] w[i]).how is Own) by {
                        if i > 0 {
                            assert(w[i] == rest[i - 1]);
                        }
                    }
                }
            },
        }
    }
}

/// The primary-parent rule never marks its choice as the context's own space.
proof fn lemma_primary_parent_is_never_own(g: Seq<RoomModel>, r: Seq<u8>)
    ensures
        primary_parent(g, r) matches Some(hop) ==> !(hop.how is Own),
{
}

/// The walk depends on the graph's facts alone.
proof fn lemma_walk_depends_on_facts(
    a: Seq<RoomModel>,
    b: Seq<RoomModel>,
    cur: Seq<u8>,
    visited: Seq<Seq<u8>>,
    fuel: nat,
)
    requires
        same_facts(a, b),
    ensures
        walk(a, cur, visited, fuel) == walk(b, cur, visited, fuel),
    decreases fuel,
{
    hide(primary_parent);
    lemma_primary_parent_depends_on_facts(a, b, cur);
    if fuel > 0 {
        match primary_parent(a, cur) {
            None => {},
            Some(hop) => {
                lemma_walk_depends_on_facts(
                    a,
                    b,
                    hop.space,
                    visited.push(hop.space),
                    (fuel - 1) as nat,
                );
            },
        }
    }
}

/// A rule's candidates depend on the graph's facts alone.
proof fn lemma_chosen_depends_on_facts(
    a: Seq<RoomModel>,
    b: Seq<RoomModel>,
    r: Seq<u8>,
    pinned: bool,
    p: Seq<u8>,
)
    requires
        same_facts(a, b),
    ensures
        chosen(a, r, pinned, p) == chosen(b, r, pinned, p),
{
    assert forall|canonical_only: bool, event: ParentModel|
        event_names(a, r, p, canonical_only, event) == event_names(
            b,
            r,
            p,
            canonical_only,
            event,
        ) by {
        assert(parent_event(a, r, event) == parent_event(b, r, event));
        assert(lists_child(a, event.parent, r) == lists_child(b, event.parent, r));
        assert(may_send_child(a, event.parent, event.sender_level) == may_send_child(
            b,
            event.parent,
            event.sender_level,
        ));
    }
    assert forall|canonical_only: bool|
        named_by_parent(a, r, p, canonical_only) == named_by_parent(b, r, p, canonical_only) by {
        if named_by_parent(a, r, p, canonical_only) {
            let event = choose|event: ParentModel| #[trigger]
                event_names(a, r, p, canonical_only, event);
            assert(event_names(b, r, p, canonical_only, event));
        }
        if named_by_parent(b, r, p, canonical_only) {
            let event = choose|event: ParentModel| #[trigger]
                event_names(b, r, p, canonical_only, event);
            assert(event_names(a, r, p, canonical_only, event));
        }
    }
    assert(joined_space(a, p) == joined_space(b, p));
    assert(lists_child(a, p, r) == lists_child(b, p, r));
    assert(pinned_to(a, r, p) == pinned_to(b, r, p));
    assert(named_by_parent(a, r, p, false) == named_by_parent(b, r, p, false));
    assert(named_by_parent(a, r, p, true) == named_by_parent(b, r, p, true));
}

/// The one a rule chooses depends on the graph's facts alone.
proof fn lemma_least_chosen_depends_on_facts(
    a: Seq<RoomModel>,
    b: Seq<RoomModel>,
    r: Seq<u8>,
    pinned: bool,
)
    requires
        same_facts(a, b),
        exists|p: Seq<u8>| is_least_chosen(a, r, pinned, p),
    ensures
        least_chosen(a, r, pinned) == least_chosen(b, r, pinned),
{
    let p = least_chosen(a, r, pinned);
    assert(is_least_chosen(a, r, pinned, p));
    lemma_chosen_depends_on_facts(a, b, r, pinned, p);
    assert forall|q: Seq<u8>| #[trigger] chosen(b, r, pinned, q) implies lex_le(p, q) by {
        lemma_chosen_depends_on_facts(a, b, r, pinned, q);
    }
    assert(is_least_chosen(b, r, pinned, p));
    lemma_least_chosen_is_unique(b, r, pinned, p, least_chosen(b, r, pinned));
}

/// The entry whose room ID is the lowest among the first `n` entries that a
/// rule may choose, or -1 when it may choose none of them.
spec fn best_upto(g: Seq<RoomModel>, r: Seq<u8>, pinned: bool, n: int) -> int
    decreases n,
{
    if n <= 0 {
        -1
    } else {
        let b = best_upto(g, r, pinned, n - 1);
        if !chosen(g, r, pinned, g[n - 1].id) {
            b
        } else if b < 0 {
            n - 1
        } else if lex_le(g[b].id, g[n - 1].id) {
            b
        } else {
            n - 1
        }
    }
}

/// What `best_upto` returns.
proof fn lemma_best_upto(g: Seq<RoomModel>, r: Seq<u8>, pinned: bool, n: int)
    requires
        0 <= n <= g.len(),
    ensures
        -1 <= best_upto(g, r, pinned, n) < n,
        best_upto(g, r, pinned, n) >= 0 ==> chosen(g, r, pinned, g[best_upto(g, r, pinned, n)].id),
        best_upto(g, r, pinned, n) >= 0 ==> forall|k: int|
            0 <= k < n && chosen(g, r, pinned, (#[trigger] g[k]).id) ==> lex_le(
                g[best_upto(g, r, pinned, n)].id,
                g[k].id,
            ),
        best_upto(g, r, pinned, n) < 0 ==> forall|k: int|
            0 <= k < n ==> !chosen(g, r, pinned, (#[trigger] g[k]).id),
    decreases n,
{
    hide(chosen);
    if n > 0 {
        lemma_best_upto(g, r, pinned, n - 1);
        let b = best_upto(g, r, pinned, n - 1);
        let last = g[n - 1].id;
        if chosen(g, r, pinned, last) {
            lemma_lex_le_reflexive(last);
            if b >= 0 && !lex_le(g[b].id, last) {
                lemma_lex_le_total(g[b].id, last);
                assert forall|k: int|
                    0 <= k < n && chosen(g, r, pinned, (#[trigger] g[k]).id) implies lex_le(
                    last,
                    g[k].id,
                ) by {
                    if k < n - 1 {
                        lemma_lex_le_transitive(last, g[b].id, g[k].id);
                    }
                }
            }
        }
    }
}

/// A space a rule may choose has an entry in the graph.
proof fn lemma_chosen_has_an_entry(g: Seq<RoomModel>, r: Seq<u8>, pinned: bool, q: Seq<u8>)
    requires
        chosen(g, r, pinned, q),
    ensures
        exists|k: int| 0 <= k < g.len() && (#[trigger] g[k]).id == q,
{
    let k = choose|k: int| 0 <= k < g.len() && node_joined(#[trigger] g[k], q);
    assert(g[k].id == q);
}

/// When a rule has a candidate, the one it chooses is a candidate with the
/// lowest room ID.
proof fn lemma_least_chosen_is_least(g: Seq<RoomModel>, r: Seq<u8>, pinned: bool)
    requires
        exists|p: Seq<u8>| chosen(g, r, pinned, p),
    ensures
        is_least_chosen(g, r, pinned, least_chosen(g, r, pinned)),
{
    hide(chosen);
    let n = g.len() as int;
    let p = choose|p: Seq<u8>| chosen(g, r, pinned, p);
    lemma_chosen_has_an_entry(g, r, pinned, p);
    lemma_best_upto(g, r, pinned, n);
    let b = best_upto(g, r, pinned, n);
    let k0 = choose|k: int| 0 <= k < g.len() && (#[trigger] g[k]).id == p;
    assert(chosen(g, r, pinned, g[k0].id));
    assert(b >= 0);
    assert forall|q: Seq<u8>| #[trigger] chosen(g, r, pinned, q) implies lex_le(g[b].id, q) by {
        lemma_chosen_has_an_entry(g, r, pinned, q);
        let k = choose|k: int| 0 <= k < g.len() && (#[trigger] g[k]).id == q;
        assert(chosen(g, r, pinned, g[k].id));
    }
    assert(is_least_chosen(g, r, pinned, g[b].id));
}

/// The primary parent depends on the graph's facts alone.
proof fn lemma_primary_parent_depends_on_facts(a: Seq<RoomModel>, b: Seq<RoomModel>, r: Seq<u8>)
    requires
        same_facts(a, b),
    ensures
        primary_parent(a, r) == primary_parent(b, r),
{
    assert forall|pinned: bool, p: Seq<u8>| chosen(a, r, pinned, p) == chosen(b, r, pinned, p) by {
        lemma_chosen_depends_on_facts(a, b, r, pinned, p);
    }
    if exists|p: Seq<u8>| chosen(a, r, true, p) {
        let p = choose|p: Seq<u8>| chosen(a, r, true, p);
        assert(chosen(b, r, true, p));
        lemma_least_chosen_is_least(a, r, true);
        lemma_least_chosen_depends_on_facts(a, b, r, true);
    } else {
        assert forall|p: Seq<u8>| !chosen(b, r, true, p) by {
            assert(chosen(a, r, true, p) == chosen(b, r, true, p));
        }
        if exists|p: Seq<u8>| chosen(a, r, false, p) {
            let p = choose|p: Seq<u8>| chosen(a, r, false, p);
            assert(chosen(b, r, false, p));
            lemma_least_chosen_is_least(a, r, false);
            lemma_least_chosen_depends_on_facts(a, b, r, false);
        } else {
            assert forall|p: Seq<u8>| !chosen(b, r, false, p) by {
                assert(chosen(a, r, false, p) == chosen(b, r, false, p));
            }
        }
    }
}

/// SR-6. The chain has at most 8 entries.
pub proof fn lemma_sr6_chain_has_at_most_eight_entries(
    g: Seq<RoomModel>,
    start: Seq<u8>,
    kind: StartKind,
)
    ensures
        spec_space_chain(g, start, kind).hops.len() <= 8,
{
    lemma_walk_is_bounded(g, start, seq![start], 8);
    lemma_walk_is_bounded(g, start, seq![start], 7);
}

/// SR-6. The chain repeats no space, and a room's chain never holds the room
/// itself. A space's chain holds the space once, as its own first entry.
pub proof fn lemma_sr6_chain_has_no_duplicates_and_not_the_room(
    g: Seq<RoomModel>,
    start: Seq<u8>,
    kind: StartKind,
)
    ensures
        forall|i: int, j: int|
            #![trigger spec_space_chain(g, start, kind).hops[i], spec_space_chain(g, start, kind).hops[j]]
            0 <= i < j < spec_space_chain(g, start, kind).hops.len() ==> spec_space_chain(
                g,
                start,
                kind,
            ).hops[i].space != spec_space_chain(g, start, kind).hops[j].space,
        kind is Room ==> forall|i: int|
            0 <= i < spec_space_chain(g, start, kind).hops.len() ==> (#[trigger] spec_space_chain(
                g,
                start,
                kind,
            ).hops[i]).space != start,
        kind is Space ==> spec_space_chain(g, start, kind).hops[0] == (HopModel {
            space: start,
            how: Hop::Own,
        }),
{
    let hops = spec_space_chain(g, start, kind).hops;
    let seen = seq![start];
    assert(seen[0] == start);
    match kind {
        StartKind::Room => {
            lemma_walk_is_fresh(g, start, seen, 8);
            assert forall|i: int| 0 <= i < hops.len() implies (#[trigger] hops[i]).space
                != start by {
                assert(!seen.contains(hops[i].space));
            }
        },
        StartKind::Space => {
            let w = walk(g, start, seen, 7);
            lemma_walk_is_fresh(g, start, seen, 7);
            assert forall|i: int, j: int|
                #![trigger hops[i], hops[j]]
                0 <= i < j < hops.len() implies hops[i].space != hops[j].space by {
                assert(hops[j] == w[j - 1]);
                if i > 0 {
                    assert(hops[i] == w[i - 1]);
                } else {
                    assert(!seen.contains(w[j - 1].space));
                }
            }
        },
    }
}

/// SR-6. Each entry is the primary parent of the one before it, and the
/// first is the primary parent of the room the walk started from. No entry
/// the walk adds is marked `Own`: each records `Pin` or `Canonical`, as
/// [`lemma_sr6_primary_parent_rule`] says of a primary parent.
pub proof fn lemma_sr6_each_entry_is_the_primary_parent(
    g: Seq<RoomModel>,
    start: Seq<u8>,
    kind: StartKind,
)
    ensures
        ({
            let hops = spec_space_chain(g, start, kind).hops;
            let first = if kind is Room {
                0int
            } else {
                1int
            };
            &&& hops.len() > first ==> primary_parent(g, start) == Some(hops[first])
            &&& forall|i: int|
                first <= i && i + 1 < hops.len() ==> primary_parent(g, (#[trigger] hops[i]).space)
                    == Some(hops[i + 1])
            &&& forall|i: int| first <= i < hops.len() ==> !((#[trigger] hops[i]).how is Own)
        }),
{
    hide(primary_parent);
    let hops = spec_space_chain(g, start, kind).hops;
    let seen = seq![start];
    match kind {
        StartKind::Room => {
            lemma_walk_follows_primary_parents(g, start, seen, 8);
        },
        StartKind::Space => {
            let w = walk(g, start, seen, 7);
            lemma_walk_follows_primary_parents(g, start, seen, 7);
            if hops.len() > 1 {
                assert(hops[1] == w[0]);
            }
            assert forall|i: int| 1 <= i && i + 1 < hops.len() implies primary_parent(
                g,
                (#[trigger] hops[i]).space,
            ) == Some(hops[i + 1]) by {
                assert(hops[i] == w[i - 1]);
                assert(hops[i + 1] == w[i - 1 + 1]);
            }
            assert forall|i: int| 1 <= i < hops.len() implies !((
            #[trigger] hops[i]).how is Own) by {
                assert(hops[i] == w[i - 1]);
            }
        },
    }
}

/// SR-6. A primary parent is a candidate. A pin selects it exactly when the
/// room's table pins a candidate, and then it is the pinned one; otherwise
/// a valid canonical parent event names it and it has the lowest room ID of
/// those.
pub proof fn lemma_sr6_primary_parent_rule(g: Seq<RoomModel>, r: Seq<u8>)
    ensures
        match primary_parent(g, r) {
            Some(hop) => {
                &&& candidate(g, r, hop.space)
                &&& hop.how is Pin <==> exists|p: Seq<u8>| chosen(g, r, true, p)
                &&& hop.how is Pin ==> pinned_to(g, r, hop.space)
                &&& hop.how is Canonical ==> named_by_parent(g, r, hop.space, true)
                &&& forall|q: Seq<u8>| #[trigger]
                    chosen(g, r, hop.how is Pin, q) ==> lex_le(hop.space, q)
            },
            None => forall|p: Seq<u8>| #[trigger]
                candidate(g, r, p) ==> !pinned_to(g, r, p) && !named_by_parent(g, r, p, true),
        },
{
    if exists|p: Seq<u8>| chosen(g, r, true, p) {
        lemma_least_chosen_is_least(g, r, true);
    } else if exists|p: Seq<u8>| chosen(g, r, false, p) {
        lemma_least_chosen_is_least(g, r, false);
    } else {
        assert forall|p: Seq<u8>| #[trigger] candidate(g, r, p) implies !pinned_to(g, r, p)
            && !named_by_parent(g, r, p, true) by {
            assert(!chosen(g, r, true, p));
            assert(!chosen(g, r, false, p));
        }
    }
}

/// SR-6. A room with no pinned candidate and no candidate that a valid
/// canonical parent event names has an empty chain, so no space layer
/// applies to it, however many spaces list it (Q31).
pub proof fn lemma_sr6_no_pin_and_no_canonical_parent_means_no_chain(
    g: Seq<RoomModel>,
    start: Seq<u8>,
)
    requires
        forall|p: Seq<u8>| #[trigger]
            candidate(g, start, p) ==> !pinned_to(g, start, p) && !named_by_parent(
                g,
                start,
                p,
                true,
            ),
    ensures
        spec_space_chain(g, start, StartKind::Room).hops.len() == 0,
{
    assert forall|p: Seq<u8>| !chosen(g, start, true, p) by {
        if candidate(g, start, p) {
            assert(!named_by_parent(g, start, p, true));
        }
    }
    assert forall|p: Seq<u8>| !chosen(g, start, false, p) by {
        if candidate(g, start, p) {
            assert(!named_by_parent(g, start, p, true));
        }
    }
}

/// SR-6. The chain is a function of the graph's facts alone: two graphs that
/// state the same facts give the same chain, in whatever order and in
/// however many entries they list them.
pub proof fn lemma_sr6_chain_depends_on_the_facts_alone(
    a: Seq<RoomModel>,
    b: Seq<RoomModel>,
    start: Seq<u8>,
    kind: StartKind,
)
    requires
        same_facts(a, b),
    ensures
        spec_space_chain(a, start, kind) == spec_space_chain(b, start, kind),
{
    lemma_walk_depends_on_facts(a, b, start, seq![start], 8);
    lemma_walk_depends_on_facts(a, b, start, seq![start], 7);
}

/// SR-6. Two graphs that list the same entries, in any order and any number
/// of times, state the same facts.
pub proof fn lemma_sr6_listing_order_changes_no_fact(a: Seq<RoomModel>, b: Seq<RoomModel>)
    requires
        forall|node: RoomModel| a.contains(node) <==> b.contains(node),
    ensures
        same_facts(a, b),
{
    lemma_entries_of_one_graph_are_in_the_other(a, b);
    lemma_entries_of_one_graph_are_in_the_other(b, a);
}

/// Every fact of `a` is a fact of `b` when every entry of `a` is in `b`.
proof fn lemma_entries_of_one_graph_are_in_the_other(a: Seq<RoomModel>, b: Seq<RoomModel>)
    requires
        forall|node: RoomModel| a.contains(node) ==> b.contains(node),
    ensures
        forall|p: Seq<u8>| #[trigger] joined_space(a, p) ==> joined_space(b, p),
        forall|p: Seq<u8>, r: Seq<u8>| #[trigger] lists_child(a, p, r) ==> lists_child(b, p, r),
        forall|p: Seq<u8>, level: i64| #[trigger]
            may_send_child(a, p, level) ==> may_send_child(b, p, level),
        forall|r: Seq<u8>, p: Seq<u8>| #[trigger] pinned_to(a, r, p) ==> pinned_to(b, r, p),
        forall|r: Seq<u8>, event: ParentModel| #[trigger]
            parent_event(a, r, event) ==> parent_event(b, r, event),
{
    assert forall|i: int| 0 <= i < a.len() implies exists|j: int|
        0 <= j < b.len() && b[j] == #[trigger] a[i] by {
        assert(a.contains(a[i]));
    }
    assert forall|p: Seq<u8>| #[trigger] joined_space(a, p) implies joined_space(b, p) by {
        let i = choose|i: int| 0 <= i < a.len() && node_joined(#[trigger] a[i], p);
        let j = choose|j: int| 0 <= j < b.len() && b[j] == a[i];
        assert(node_joined(b[j], p));
    }
    assert forall|p: Seq<u8>, r: Seq<u8>| #[trigger] lists_child(a, p, r) implies lists_child(
        b,
        p,
        r,
    ) by {
        let i = choose|i: int| 0 <= i < a.len() && node_lists(#[trigger] a[i], p, r);
        let j = choose|j: int| 0 <= j < b.len() && b[j] == a[i];
        assert(node_lists(b[j], p, r));
    }
    assert forall|p: Seq<u8>, level: i64| #[trigger]
        may_send_child(a, p, level) implies may_send_child(b, p, level) by {
        let i = choose|i: int| 0 <= i < a.len() && node_lets_send(#[trigger] a[i], p, level);
        let j = choose|j: int| 0 <= j < b.len() && b[j] == a[i];
        assert(node_lets_send(b[j], p, level));
    }
    assert forall|r: Seq<u8>, p: Seq<u8>| #[trigger] pinned_to(a, r, p) implies pinned_to(
        b,
        r,
        p,
    ) by {
        let i = choose|i: int| 0 <= i < a.len() && node_pins(#[trigger] a[i], r, p);
        let j = choose|j: int| 0 <= j < b.len() && b[j] == a[i];
        assert(node_pins(b[j], r, p));
    }
    assert forall|r: Seq<u8>, event: ParentModel| #[trigger]
        parent_event(a, r, event) implies parent_event(b, r, event) by {
        let i = choose|i: int| 0 <= i < a.len() && node_has_event(#[trigger] a[i], r, event);
        let j = choose|j: int| 0 <= j < b.len() && b[j] == a[i];
        assert(node_has_event(b[j], r, event));
    }
}

/// SR-13. A chain entry is pinned through exactly when every hop from the
/// context to it was selected by a pin: the context's own space counts, and
/// one hop a canonical parent event selected breaks it for every entry
/// above.
pub proof fn lemma_sr13_one_unpinned_hop_breaks_the_rest(chain: ChainModel, lower: int, depth: int)
    requires
        0 <= lower <= depth < chain.hops.len(),
    ensures
        pinned_through(chain, depth) ==> pinned_through(chain, lower),
        chain.hops[lower].how is Canonical ==> !pinned_through(chain, depth),
        pinned_through(chain, depth) <==> forall|i: int|
            0 <= i <= depth ==> (#[trigger] chain.hops[i]).how is Pin || chain.hops[i].how is Own,
{
}

} // verus!
