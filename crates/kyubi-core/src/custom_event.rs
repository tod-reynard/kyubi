// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Module-side aggregation: which edit of a custom event applies, and how a
//! reaction row is grouped.
//!
//! Component 39 of [verification.md](../../../docs/verification.md),
//! properties CE-1 to CE-13
//! ([features-and-mscs.md](../../../docs/features-and-mscs.md#limits-of-the-module-path)).
//! matrix-sdk applies no edit to an item of a type it does not know, and
//! whether it fills such an item's reactions is not settled (Q49). So the
//! service that aggregates for a feature module keeps the events that
//! relate to such an item, converts the item to a [`Parent`] and each
//! related event to an [`EditSeen`] or a [`ReactionSeen`], and asks:
//!
//! - [`applied_edit`], which of the edits replaces the item's content. The
//!   rules are the Matrix specification's (v1.19, "Event replacements"):
//!   only a valid edit applies, and of the valid ones the most recent, by
//!   `origin_server_ts` and then by the larger event ID;
//! - [`reaction_row`], the item's reactions as groups, one for each key,
//!   with one count for each user (v1.19, "Event annotations and
//!   reactions"), the earliest group and the earliest user first.
//!
//! An event of the account's own that is still on its way counts at once,
//! as the latest. Both functions take everything the service holds for the
//! item and answer places into what they were given: an answer is good for
//! that list alone. Rooms, users, event types and reaction keys are the
//! shell's interned keys. An event's ID comes as its bytes, since the order
//! reads it, and nothing here is written to a log.
use vstd::prelude::*;

verus! {

/// CE-4. Whether the event ID `a` comes before the event ID `b` from place
/// `at` on, the bytes before `at` being the same in both: at the first
/// place where they differ `a` has the lower byte, or `a` ends there and
/// `b` goes on.
pub closed spec fn spec_id_before_from(a: Seq<u8>, b: Seq<u8>, at: int) -> bool
    decreases a.len() - at,
{
    if at < 0 || at >= b.len() {
        false
    } else if at >= a.len() {
        true
    } else if a[at] != b[at] {
        a[at] < b[at]
    } else {
        spec_id_before_from(a, b, at + 1)
    }
}

/// CE-4. Whether the event ID `a` comes before the event ID `b`, in the
/// order of their bytes.
pub closed spec fn spec_id_before(a: Seq<u8>, b: Seq<u8>) -> bool {
    spec_id_before_from(a, b, 0)
}

/// CE-4. Whether the event stamped `a` is earlier than the event stamped
/// `b`. An event that has arrived is earlier than one still on its way,
/// and of two that are on their way neither is earlier. Of two that have
/// arrived the one with the lower timestamp is earlier, and of two with
/// one timestamp the one whose ID comes first.
pub closed spec fn spec_earlier(a: Stamp<'_>, b: Stamp<'_>) -> bool {
    if a.pending || b.pending {
        !a.pending && b.pending
    } else {
        a.ts < b.ts || (a.ts == b.ts && spec_id_before(a.id@, b.id@))
    }
}

/// CE-2. Whether an event can be edited at all: it is not redacted, it is
/// no state event, and it is not itself an edit.
pub closed spec fn spec_editable(parent: Parent) -> bool {
    !parent.redacted && !parent.state && !parent.replaces
}

/// CE-1. Whether an edit is valid for the event it names: the event can be
/// edited; the edit is of the same room, the same sender and the same
/// type; it is no state event, has an `m.new_content`, and is not
/// redacted; an edit of an encrypted event is encrypted; and an edit still
/// on its way is the account's own.
pub closed spec fn spec_valid_edit(parent: Parent, own: u64, edit: EditSeen<'_>) -> bool {
    &&& spec_editable(parent)
    &&& edit.room == parent.room
    &&& edit.sender == parent.sender
    &&& edit.kind == parent.kind
    &&& !edit.state
    &&& edit.new_content
    &&& !edit.redacted
    &&& (parent.encrypted ==> edit.encrypted)
    &&& (edit.stamp.pending ==> edit.sender == own)
}

/// CE-3. Whether the edit at place `other` takes the place of the edit at
/// place `this`: it is valid, and it is the more recent of the two, or
/// neither is more recent and it was given later.
pub closed spec fn spec_edit_overtakes(
    parent: Parent,
    own: u64,
    edits: Seq<EditSeen<'_>>,
    other: int,
    this: int,
) -> bool {
    &&& spec_valid_edit(parent, own, edits[other])
    &&& (spec_earlier(edits[this].stamp, edits[other].stamp) || (!spec_earlier(
        edits[other].stamp,
        edits[this].stamp,
    ) && this < other))
}

/// CE-2 and CE-3. Whether `applied` is the answer for an event and its
/// edits: the place of a valid edit that no other edit takes the place of,
/// or nothing where no edit is valid.
pub closed spec fn spec_applied(
    parent: Parent,
    own: u64,
    edits: Seq<EditSeen<'_>>,
    applied: Option<usize>,
) -> bool {
    match applied {
        Some(place) => {
            &&& place < edits.len()
            &&& spec_valid_edit(parent, own, edits[place as int])
            &&& forall|other: int|
                0 <= other < edits.len() ==> !#[trigger] spec_edit_overtakes(
                    parent,
                    own,
                    edits,
                    other,
                    place as int,
                )
        },
        None => forall|i: int|
            0 <= i < edits.len() ==> !spec_valid_edit(parent, own, #[trigger] edits[i]),
    }
}

/// CE-7. Whether an event can carry reactions: it is not redacted, and it
/// is itself neither an edit nor an annotation.
pub closed spec fn spec_annotatable(parent: Parent) -> bool {
    !parent.redacted && !parent.replaces && !parent.annotates
}

/// CE-7. Whether a reaction is counted: the event it names can carry
/// reactions; the reaction is of the same room; it is not redacted and
/// its sender is not ignored; and a reaction still on its way is the
/// account's own.
pub closed spec fn spec_counted(parent: Parent, own: u64, reaction: ReactionSeen<'_>) -> bool {
    &&& spec_annotatable(parent)
    &&& reaction.room == parent.room
    &&& !reaction.redacted
    &&& !reaction.ignored
    &&& (reaction.stamp.pending ==> reaction.sender == own)
}

/// CE-9. Whether the reaction at place `p` comes before the reaction at
/// place `q`: it is the earlier of the two, or neither is earlier and it
/// was given first.
pub closed spec fn spec_reaction_before(reactions: Seq<ReactionSeen<'_>>, p: int, q: int) -> bool {
    spec_earlier(reactions[p].stamp, reactions[q].stamp) || (!spec_earlier(
        reactions[q].stamp,
        reactions[p].stamp,
    ) && p < q)
}

/// CE-8. Whether the reaction at place `i` stands for its sender under its
/// key: it is counted, and it comes before every other counted reaction of
/// the same sender with the same key.
pub closed spec fn spec_stands(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    i: int,
) -> bool {
    &&& 0 <= i < reactions.len()
    &&& spec_counted(parent, own, reactions[i])
    &&& forall|j: int|
        0 <= j < reactions.len() && j != i && spec_counted(parent, own, #[trigger] reactions[j])
            && reactions[j].sender == reactions[i].sender && reactions[j].key == reactions[i].key
            ==> spec_reaction_before(reactions, i, j)
}

/// CE-10. Whether `mine` is the account's own place among a group's
/// places: the place of a reaction the account sent, or nothing where the
/// account sent none of them.
pub closed spec fn spec_mine(
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    senders: Seq<usize>,
    mine: Option<usize>,
) -> bool {
    match mine {
        Some(place) => senders.contains(place) && reactions[place as int].sender == own,
        None => forall|k: int|
            0 <= k < senders.len() ==> reactions[(#[trigger] senders[k]) as int].sender != own,
    }
}

/// CE-7 to CE-10. Whether `row` is the reaction row of an event: its
/// groups hold places of reactions that stand for their sender under the
/// group's key, and every such place; no group is empty and no two have
/// one key; within a group, and from group to group by their first
/// places, each place comes before the next; and each group names the
/// account's own place.
pub closed spec fn spec_row(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    row: Seq<ReactionGroup>,
) -> bool {
    &&& forall|g: int, k: int|
        0 <= g < row.len() && 0 <= k < row[g].senders@.len() ==> {
            &&& spec_stands(parent, own, reactions, (#[trigger] row[g].senders@[k]) as int)
            &&& reactions[row[g].senders@[k] as int].key == row[g].key
        }
    &&& forall|i: int|
        0 <= i < reactions.len() && #[trigger] spec_stands(parent, own, reactions, i) ==> exists|
            g: int,
            k: int,
        |
            0 <= g < row.len() && 0 <= k < row[g].senders@.len() && (
            #[trigger] row[g].senders@[k]) as int == i
    &&& forall|g: int| 0 <= g < row.len() ==> (#[trigger] row[g]).senders@.len() > 0
    &&& forall|g: int, h: int|
        0 <= g < h < row.len() ==> (#[trigger] row[g]).key != (#[trigger] row[h]).key
    &&& forall|g: int, j: int, k: int|
        0 <= g < row.len() && 0 <= j < k < row[g].senders@.len() ==> spec_reaction_before(
            reactions,
            (#[trigger] row[g].senders@[j]) as int,
            (#[trigger] row[g].senders@[k]) as int,
        )
    &&& forall|g: int, h: int|
        0 <= g < h < row.len() ==> spec_reaction_before(
            reactions,
            (#[trigger] row[g]).senders@[0] as int,
            (#[trigger] row[h]).senders@[0] as int,
        )
    &&& forall|g: int|
        0 <= g < row.len() ==> spec_mine(own, reactions, (#[trigger] row[g]).senders@, row[g].mine)
}

/// Where an event stands among the events that relate to one item.
#[derive(Clone, Copy)]
pub struct Stamp<'a> {
    /// Whether the event is still on its way: the account queued or sent
    /// it and the homeserver has not returned it yet. Its `ts` and `id`
    /// are then not read.
    pub pending: bool,
    /// The event's `origin_server_ts`.
    pub ts: u64,
    /// The event's ID as its bytes.
    pub id: &'a [u8],
}

/// The event that edits and reactions relate to, as the service that
/// aggregates for a feature module holds it.
#[derive(Clone, Copy)]
pub struct Parent {
    /// The room the event arrived in.
    pub room: u64,
    /// The event's sender.
    pub sender: u64,
    /// The event's type, after decryption where it was decrypted.
    pub kind: u64,
    /// Whether the event has a `state_key`.
    pub state: bool,
    /// Whether the event's own relation has the `rel_type` `m.replace`.
    pub replaces: bool,
    /// Whether the event's own relation has the `rel_type` `m.annotation`.
    pub annotates: bool,
    /// Whether the event arrived encrypted.
    pub encrypted: bool,
    /// Whether the event is redacted.
    pub redacted: bool,
}

/// An event that names another as the one it replaces.
#[derive(Clone, Copy)]
pub struct EditSeen<'a> {
    /// Where the edit stands among the edits.
    pub stamp: Stamp<'a>,
    /// The room the edit arrived in, or is sent to.
    pub room: u64,
    /// The edit's sender.
    pub sender: u64,
    /// The edit's type, after decryption where it was decrypted.
    pub kind: u64,
    /// Whether the edit has a `state_key`.
    pub state: bool,
    /// Whether the edit's content, decrypted where the edit is encrypted,
    /// has an `m.new_content`. It is `false` for an edit that could not be
    /// decrypted.
    pub new_content: bool,
    /// Whether the edit arrived encrypted, or is sent encrypted.
    pub encrypted: bool,
    /// Whether the edit is redacted.
    pub redacted: bool,
}

/// An `m.reaction` event that names another as the one it annotates.
#[derive(Clone, Copy)]
pub struct ReactionSeen<'a> {
    /// Where the reaction stands among the reactions.
    pub stamp: Stamp<'a>,
    /// The room the reaction arrived in, or is sent to.
    pub room: u64,
    /// The reaction's sender.
    pub sender: u64,
    /// The reaction's key.
    pub key: u64,
    /// Whether the reaction is redacted.
    pub redacted: bool,
    /// Whether the reaction's sender is on the account's list of ignored
    /// users.
    pub ignored: bool,
}

/// One group of a reaction row: the users who reacted with one key.
pub struct ReactionGroup {
    /// The key.
    pub key: u64,
    /// The places of the reactions that are counted, one for each user,
    /// the earliest first. The group's count is their number.
    pub senders: Vec<usize>,
    /// The place of the account's own reaction among them, if it has one.
    pub mine: Option<usize>,
}

/// Whether the event ID `a` comes before the event ID `b`.
fn id_before(a: &[u8], b: &[u8]) -> (before: bool)
    ensures
        before == spec_id_before(a@, b@),
{
    let mut at: usize = 0;
    while at < a.len() && at < b.len()
        invariant
            at <= a.len(),
            at <= b.len(),
            spec_id_before(a@, b@) == spec_id_before_from(a@, b@, at as int),
        decreases a.len() - at,
    {
        if a[at] != b[at] {
            return a[at] < b[at];
        }
        at += 1;
    }
    at < b.len()
}

/// Whether the event stamped `a` is earlier than the event stamped `b`.
fn earlier(a: &Stamp<'_>, b: &Stamp<'_>) -> (before: bool)
    ensures
        before == spec_earlier(*a, *b),
{
    if a.pending || b.pending {
        !a.pending && b.pending
    } else if a.ts != b.ts {
        a.ts < b.ts
    } else {
        id_before(a.id, b.id)
    }
}

/// Whether an edit is valid for the event it names.
fn valid_edit(parent: &Parent, own: u64, edit: &EditSeen<'_>) -> (valid: bool)
    ensures
        valid == spec_valid_edit(*parent, own, *edit),
{
    !parent.redacted && !parent.state && !parent.replaces && edit.room == parent.room && edit.sender
        == parent.sender && edit.kind == parent.kind && !edit.state && edit.new_content
        && !edit.redacted && (!parent.encrypted || edit.encrypted) && (!edit.stamp.pending
        || edit.sender == own)
}

/// Decides which edit of an event replaces its content, from the event,
/// the account's own user and the edits held. The answer is a place into
/// `edits`, or `None` where the event's own content shows.
///
/// - CE-1: only a valid edit applies: one of the event's room, sender and
///   type, that is no state event, has an `m.new_content` and is not
///   redacted, that is encrypted where the event is, and that is the
///   account's own where it is still on its way.
/// - CE-2: no edit applies to a redacted event, a state event or an edit,
///   and none applies exactly when none is valid.
/// - CE-3: of the valid edits the most recent applies: one still on its
///   way before any that arrived, then the latest timestamp, then the
///   larger event ID; of edits the order does not tell apart, the one
///   given last.
/// - CE-13: the function has no precondition and never panics.
pub fn applied_edit(parent: &Parent, own: u64, edits: &[EditSeen<'_>]) -> (applied: Option<usize>)
    ensures
        spec_applied(*parent, own, edits@, applied),
{
    let mut applied: Option<usize> = None;
    let mut place: usize = 0;
    while place < edits.len()
        invariant
            place <= edits.len(),
            spec_applied_upto(*parent, own, edits@, applied, place as int),
        decreases edits.len() - place,
    {
        if valid_edit(parent, own, &edits[place]) {
            let stays = match applied {
                Some(held) => earlier(&edits[place].stamp, &edits[held].stamp),
                None => false,
            };
            proof {
                lemma_edit_step(*parent, own, edits@, applied, place, stays);
            }
            if !stays {
                applied = Some(place);
            }
        }
        place += 1;
    }
    applied
}

/// Whether a reaction is counted.
fn counted(parent: &Parent, own: u64, reaction: &ReactionSeen<'_>) -> (counts: bool)
    ensures
        counts == spec_counted(*parent, own, *reaction),
{
    !parent.redacted && !parent.replaces && !parent.annotates && reaction.room == parent.room
        && !reaction.redacted && !reaction.ignored && (!reaction.stamp.pending || reaction.sender
        == own)
}

/// Whether the reaction at place `p` comes before the reaction at `q`.
fn reaction_before(reactions: &[ReactionSeen<'_>], p: usize, q: usize) -> (before: bool)
    requires
        p < reactions@.len(),
        q < reactions@.len(),
    ensures
        before == spec_reaction_before(reactions@, p as int, q as int),
{
    earlier(&reactions[p].stamp, &reactions[q].stamp) || (!earlier(
        &reactions[q].stamp,
        &reactions[p].stamp,
    ) && p < q)
}

/// Whether the reaction at place `i` stands for its sender under its key.
fn stands(parent: &Parent, own: u64, reactions: &[ReactionSeen<'_>], i: usize) -> (stands: bool)
    requires
        i < reactions@.len(),
    ensures
        stands == spec_stands(*parent, own, reactions@, i as int),
{
    if !counted(parent, own, &reactions[i]) {
        return false;
    }
    let mut j: usize = 0;
    while j < reactions.len()
        invariant
            i < reactions.len(),
            j <= reactions.len(),
            spec_counted(*parent, own, reactions@[i as int]),
            forall|m: int|
                0 <= m < j && m != i && spec_counted(*parent, own, #[trigger] reactions@[m])
                    && reactions@[m].sender == reactions@[i as int].sender && reactions@[m].key
                    == reactions@[i as int].key ==> spec_reaction_before(reactions@, i as int, m),
        decreases reactions.len() - j,
    {
        if j != i && counted(parent, own, &reactions[j]) && reactions[j].sender
            == reactions[i].sender && reactions[j].key == reactions[i].key && !reaction_before(
            reactions,
            i,
            j,
        ) {
            return false;
        }
        j += 1;
    }
    true
}

/// The places with the place `place` put in before the first place it
/// comes before.
fn placed(reactions: &[ReactionSeen<'_>], order: &[usize], place: usize) -> (next: Vec<usize>)
    requires
        place < reactions@.len(),
        forall|k: int| 0 <= k < order@.len() ==> (#[trigger] order@[k]) < reactions@.len(),
        forall|k: int| 0 <= k < order@.len() ==> (#[trigger] order@[k]) != place,
        forall|j: int, k: int|
            0 <= j < k < order@.len() ==> spec_reaction_before(
                reactions@,
                (#[trigger] order@[j]) as int,
                (#[trigger] order@[k]) as int,
            ),
    ensures
        next@.len() == order@.len() + 1,
        next@.contains(place),
        forall|k: int| 0 <= k < order@.len() ==> next@.contains(#[trigger] order@[k]),
        forall|k: int|
            0 <= k < next@.len() ==> (#[trigger] next@[k]) == place || order@.contains(next@[k]),
        forall|j: int, k: int|
            0 <= j < k < next@.len() ==> spec_reaction_before(
                reactions@,
                (#[trigger] next@[j]) as int,
                (#[trigger] next@[k]) as int,
            ),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    let mut next: Vec<usize> = Vec::new();
    let mut k: usize = 0;
    let mut put = false;
    while k < order.len()
        invariant
            k <= order.len(),
            place < reactions.len(),
            forall|m: int| 0 <= m < order@.len() ==> (#[trigger] order@[m]) < reactions@.len(),
            forall|m: int| 0 <= m < order@.len() ==> (#[trigger] order@[m]) != place,
            forall|j: int, m: int|
                0 <= j < m < order@.len() ==> spec_reaction_before(
                    reactions@,
                    (#[trigger] order@[j]) as int,
                    (#[trigger] order@[m]) as int,
                ),
            next@.len() == k + if put {
                1int
            } else {
                0int
            },
            put ==> next@.contains(place),
            forall|m: int| 0 <= m < k ==> next@.contains(#[trigger] order@[m]),
            forall|m: int|
                0 <= m < next@.len() ==> (#[trigger] next@[m]) == place || order@.contains(
                    next@[m],
                ),
            forall|j: int, m: int|
                0 <= j < m < next@.len() ==> spec_reaction_before(
                    reactions@,
                    (#[trigger] next@[j]) as int,
                    (#[trigger] next@[m]) as int,
                ),
            forall|m: int, j: int|
                0 <= m < next@.len() && k <= j < order@.len() ==> spec_reaction_before(
                    reactions@,
                    (#[trigger] next@[m]) as int,
                    (#[trigger] order@[j]) as int,
                ),
            !put ==> forall|m: int|
                0 <= m < next@.len() ==> spec_reaction_before(
                    reactions@,
                    (#[trigger] next@[m]) as int,
                    place as int,
                ),
        decreases order.len() - k,
    {
        proof {
            let first = order@[k as int] as int;
            assert forall|j: int| k < j < order@.len() implies spec_reaction_before(
                reactions@,
                place as int,
                #[trigger] order@[j] as int,
            ) || !spec_reaction_before(reactions@, place as int, first) by {
                lemma_reaction_order(reactions@, place as int, first, order@[j] as int);
            }
        }
        if !put && reaction_before(reactions, place, order[k]) {
            next.push(place);
            put = true;
        }
        next.push(order[k]);
        proof {
            broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

        }
        k += 1;
    }
    if !put {
        next.push(place);
    }
    next
}

/// Whether one of the places before `upto` in `order` holds a reaction
/// with the key `key`.
fn key_met(reactions: &[ReactionSeen<'_>], order: &[usize], upto: usize, key: u64) -> (met: bool)
    requires
        upto <= order@.len(),
        forall|k: int| 0 <= k < order@.len() ==> (#[trigger] order@[k]) < reactions@.len(),
    ensures
        met == exists|k: int| 0 <= k < upto && reactions@[(#[trigger] order@[k]) as int].key == key,
{
    let mut k: usize = 0;
    while k < upto
        invariant
            k <= upto,
            upto <= order@.len(),
            forall|m: int| 0 <= m < order@.len() ==> (#[trigger] order@[m]) < reactions@.len(),
            forall|m: int| 0 <= m < k ==> reactions@[(#[trigger] order@[m]) as int].key != key,
        decreases upto - k,
    {
        if reactions[order[k]].key == key {
            return true;
        }
        k += 1;
    }
    false
}

/// The group of the key `key`: the places of `order` that hold a reaction
/// with it, in their order, and the account's own among them.
fn group_of(reactions: &[ReactionSeen<'_>], order: &[usize], own: u64, key: u64) -> (group:
    ReactionGroup)
    requires
        forall|k: int| 0 <= k < order@.len() ==> (#[trigger] order@[k]) < reactions@.len(),
        forall|j: int, k: int|
            0 <= j < k < order@.len() ==> spec_reaction_before(
                reactions@,
                (#[trigger] order@[j]) as int,
                (#[trigger] order@[k]) as int,
            ),
    ensures
        group.key == key,
        forall|k: int|
            0 <= k < group.senders@.len() ==> order@.contains(#[trigger] group.senders@[k])
                && reactions@[group.senders@[k] as int].key == key,
        forall|k: int|
            0 <= k < order@.len() && reactions@[(#[trigger] order@[k]) as int].key == key
                ==> group.senders@.contains(order@[k]),
        forall|j: int, k: int|
            0 <= j < k < group.senders@.len() ==> spec_reaction_before(
                reactions@,
                (#[trigger] group.senders@[j]) as int,
                (#[trigger] group.senders@[k]) as int,
            ),
        spec_mine(own, reactions@, group.senders@, group.mine),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    let mut senders: Vec<usize> = Vec::new();
    let mut mine: Option<usize> = None;
    let mut k: usize = 0;
    while k < order.len()
        invariant
            k <= order.len(),
            forall|m: int| 0 <= m < order@.len() ==> (#[trigger] order@[m]) < reactions@.len(),
            forall|j: int, m: int|
                0 <= j < m < order@.len() ==> spec_reaction_before(
                    reactions@,
                    (#[trigger] order@[j]) as int,
                    (#[trigger] order@[m]) as int,
                ),
            forall|m: int|
                0 <= m < senders@.len() ==> order@.contains(#[trigger] senders@[m])
                    && reactions@[senders@[m] as int].key == key,
            forall|m: int|
                0 <= m < k && reactions@[(#[trigger] order@[m]) as int].key == key
                    ==> senders@.contains(order@[m]),
            forall|j: int, m: int|
                0 <= j < m < senders@.len() ==> spec_reaction_before(
                    reactions@,
                    (#[trigger] senders@[j]) as int,
                    (#[trigger] senders@[m]) as int,
                ),
            forall|m: int, j: int|
                0 <= m < senders@.len() && k <= j < order@.len() ==> spec_reaction_before(
                    reactions@,
                    (#[trigger] senders@[m]) as int,
                    (#[trigger] order@[j]) as int,
                ),
            spec_mine(own, reactions@, senders@, mine),
        decreases order.len() - k,
    {
        let place = order[k];
        if reactions[place].key == key {
            senders.push(place);
            if reactions[place].sender == own {
                mine = Some(place);
            }
        }
        proof {
            broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

        }
        k += 1;
    }
    ReactionGroup { key, senders, mine }
}

/// Decides the reaction row of an event, from the event, the account's own
/// user and the reactions held. The answer is the row's groups, the first
/// to draw first, each with places into `reactions`.
///
/// - CE-7: a reaction is counted when the event can carry reactions (it is
///   not redacted and is neither an edit nor an annotation) and the
///   reaction is of the event's room, not redacted, not sent by an ignored
///   user, and the account's own where it is still on its way.
/// - CE-8: there is one group for each key a counted reaction has, and in
///   it one place for each user who sent one, whatever the number of that
///   user's reactions with the key.
/// - CE-9: the groups stand in the order of their earliest reactions, and
///   so do the users within a group: by timestamp, then by event ID, a
///   reaction still on its way last.
/// - CE-10: a group names the place of the account's own reaction exactly
///   when the account is one of its users.
/// - CE-13: the function has no precondition and never panics.
pub fn reaction_row(parent: &Parent, own: u64, reactions: &[ReactionSeen<'_>]) -> (row: Vec<
    ReactionGroup,
>)
    ensures
        spec_row(*parent, own, reactions@, row@),
{
    let mut order: Vec<usize> = Vec::new();
    let mut place: usize = 0;
    while place < reactions.len()
        invariant
            place <= reactions.len(),
            forall|m: int| 0 <= m < order@.len() ==> (#[trigger] order@[m]) < place,
            forall|m: int|
                0 <= m < order@.len() ==> spec_stands(
                    *parent,
                    own,
                    reactions@,
                    (#[trigger] order@[m]) as int,
                ),
            forall|i: int|
                0 <= i < place && #[trigger] spec_stands(*parent, own, reactions@, i)
                    ==> order@.contains(i as usize),
            forall|j: int, m: int|
                0 <= j < m < order@.len() ==> spec_reaction_before(
                    reactions@,
                    (#[trigger] order@[j]) as int,
                    (#[trigger] order@[m]) as int,
                ),
        decreases reactions.len() - place,
    {
        if stands(parent, own, reactions, place) {
            order = placed(reactions, order.as_slice(), place);
        }
        place += 1;
    }
    let places = order.as_slice();
    let mut row: Vec<ReactionGroup> = Vec::new();
    // For each group, the place in `places` of its key's first reaction;
    // for each place passed, the group of its key.
    let ghost mut firsts: Seq<int> = Seq::empty();
    let ghost mut groups: Seq<int> = Seq::empty();
    let mut k: usize = 0;
    while k < places.len()
        invariant
            k <= places.len(),
            spec_places(*parent, own, reactions@, places@),
            firsts.len() == row@.len(),
            groups.len() == k,
            spec_firsts(reactions@, places@, row@, firsts, k as int),
            forall|m: int|
                0 <= m < k ==> 0 <= #[trigger] groups[m] < row@.len() && row@[groups[m]].key
                    == reactions@[places@[m] as int].key,
            forall|g: int|
                0 <= g < row@.len() ==> spec_group(reactions@, places@, own, #[trigger] row@[g]),
        decreases places.len() - k,
    {
        let key = reactions[places[k]].key;
        if !key_met(reactions, places, k, key) {
            let group = group_of(reactions, places, own, key);
            proof {
                firsts = firsts.push(k as int);
            }
            row.push(group);
        }
        proof {
            if exists|m: int| 0 <= m < k && reactions@[(#[trigger] places@[m]) as int].key == key {
                let m = choose|m: int|
                    0 <= m < k && reactions@[(#[trigger] places@[m]) as int].key == key;
                assert(row@[groups[m]].key == key);
            } else {
                assert(row@[row@.len() - 1].key == key);
            }
            groups =
            groups.push(choose|g: int| 0 <= g < row@.len() && (#[trigger] row@[g]).key == key);
        }
        k += 1;
    }
    proof {
        lemma_row_built(*parent, own, reactions@, places@, row@, firsts, groups);
    }
    row
}

/// CE-1. What a valid edit is. The first six conditions are the Matrix
/// specification's for a replacement (v1.19, "Validity of replacement
/// events"); the rest are that a redacted event has no edit and a redacted
/// edit is none, that an edit of an encrypted event is encrypted, and that
/// only the account's own edit counts before the homeserver returned it.
pub proof fn lemma_ce1_what_a_valid_edit_is(parent: Parent, own: u64, edit: EditSeen<'_>)
    ensures
        spec_valid_edit(parent, own, edit) <==> {
            &&& edit.room == parent.room
            &&& edit.sender == parent.sender
            &&& edit.kind == parent.kind
            &&& !parent.state && !edit.state
            &&& !parent.replaces
            &&& edit.new_content
            &&& !parent.redacted && !edit.redacted
            &&& (parent.encrypted ==> edit.encrypted)
            &&& (edit.stamp.pending ==> edit.sender == own)
        },
        spec_editable(parent) <==> !parent.redacted && !parent.state && !parent.replaces,
{
}

/// CE-1. Only a valid edit applies.
pub proof fn lemma_ce1_only_a_valid_edit_applies(
    parent: Parent,
    own: u64,
    edits: Seq<EditSeen<'_>>,
    place: usize,
)
    requires
        spec_applied(parent, own, edits, Some(place)),
    ensures
        place < edits.len(),
        spec_valid_edit(parent, own, edits[place as int]),
{
}

/// CE-2. No edit applies exactly when none of the edits is valid. So none
/// applies to an event that is redacted, to a state event, or to an event
/// that is itself an edit, whatever edits name it.
pub proof fn lemma_ce2_no_edit_applies_exactly_when_none_is_valid(
    parent: Parent,
    own: u64,
    edits: Seq<EditSeen<'_>>,
    applied: Option<usize>,
)
    requires
        spec_applied(parent, own, edits, applied),
    ensures
        applied is None <==> forall|i: int|
            0 <= i < edits.len() ==> !spec_valid_edit(parent, own, #[trigger] edits[i]),
        parent.redacted || parent.state || parent.replaces ==> applied is None,
{
}

/// CE-3. The most recent valid edit applies: no valid edit is later than
/// the one that applies. So where a valid edit is still on its way, the
/// one that applies is too; of edits that have arrived none has a later
/// timestamp, and none with the same timestamp a larger event ID; and of
/// edits the order does not tell apart the one given last applies.
pub proof fn lemma_ce3_the_most_recent_valid_edit_applies(
    parent: Parent,
    own: u64,
    edits: Seq<EditSeen<'_>>,
    place: usize,
    other: int,
)
    requires
        spec_applied(parent, own, edits, Some(place)),
        0 <= other < edits.len(),
        spec_valid_edit(parent, own, edits[other]),
    ensures
        ({
            let applied = edits[place as int].stamp;
            let valid = edits[other].stamp;
            &&& !spec_earlier(applied, valid)
            &&& valid.pending ==> applied.pending
            &&& !applied.pending ==> valid.ts <= applied.ts
            &&& !applied.pending && valid.ts == applied.ts ==> !spec_id_before(
                applied.id@,
                valid.id@,
            )
            &&& !spec_earlier(valid, applied) ==> other <= place
        }),
{
    assert(!spec_edit_overtakes(parent, own, edits, other, place as int));
}

/// CE-4. Event IDs are ordered by their bytes: `a` comes before `b`
/// exactly when the two are the same up to some place where `a` ends and
/// `b` goes on, or where `a` has the lower byte. Of two IDs exactly one
/// comes before the other, unless they are the same, and the order
/// carries over an ID in between.
pub proof fn lemma_ce4_ids_are_ordered_by_their_bytes(a: Seq<u8>, b: Seq<u8>, c: Seq<u8>)
    ensures
        spec_id_before(a, b) <==> exists|at: int|
            0 <= at <= a.len() && at <= b.len() && #[trigger] a.take(at) == b.take(at) && (if at
                == a.len() {
                at < b.len()
            } else {
                at < b.len() && a[at] < b[at]
            }),
        !(spec_id_before(a, b) && spec_id_before(b, a)),
        !spec_id_before(a, b) && !spec_id_before(b, a) <==> a == b,
        spec_id_before(a, b) && spec_id_before(b, c) ==> spec_id_before(a, c),
{
    lemma_id_first_difference(a, b, 0);
    lemma_id_order(a, b, c);
}

/// CE-4. The order of events is a total order up to events it does not
/// tell apart: no event is earlier than itself, of two events at most one
/// is earlier, the order carries over an event in between, and so does
/// being told apart by it. It tells two events apart unless both are still
/// on their way, or both have arrived with one timestamp and one ID.
pub proof fn lemma_ce4_the_order_of_events(a: Stamp<'_>, b: Stamp<'_>, c: Stamp<'_>)
    ensures
        !spec_earlier(a, a),
        spec_earlier(a, b) ==> !spec_earlier(b, a),
        spec_earlier(a, b) && spec_earlier(b, c) ==> spec_earlier(a, c),
        spec_earlier(a, b) ==> spec_earlier(a, c) || spec_earlier(c, b),
        !spec_earlier(a, b) && !spec_earlier(b, a) <==> (a.pending && b.pending) || (!a.pending
            && !b.pending && a.ts == b.ts && a.id@ == b.id@),
        // What the order reads.
        !a.pending && b.pending ==> spec_earlier(a, b),
        a.pending ==> !spec_earlier(a, b),
        !a.pending && !b.pending && a.ts < b.ts ==> spec_earlier(a, b),
        !a.pending && !b.pending && a.ts == b.ts ==> (spec_earlier(a, b) <==> spec_id_before(
            a.id@,
            b.id@,
        )),
{
    lemma_id_order(a.id@, b.id@, c.id@);
    lemma_id_order(c.id@, a.id@, b.id@);
}

/// CE-5. One answer: two answers for the same event and edits are the same
/// answer. So the answer does not depend on how it is searched for.
pub proof fn lemma_ce5_one_edit_applies(
    parent: Parent,
    own: u64,
    edits: Seq<EditSeen<'_>>,
    one: Option<usize>,
    other: Option<usize>,
)
    requires
        spec_applied(parent, own, edits, one),
        spec_applied(parent, own, edits, other),
    ensures
        one == other,
{
    if let Some(p) = one {
        if let Some(q) = other {
            assert(!spec_edit_overtakes(parent, own, edits, q as int, p as int));
            assert(!spec_edit_overtakes(parent, own, edits, p as int, q as int));
        }
    }
}

/// CE-6. The order in which the edits are given decides only between
/// edits that are still on their way. Take two lists that hold the same
/// edits, each in any order and any number of times: `there` names for
/// each place of the first a place of the second with the same edit, and
/// `back` the other way. They have an answer together or not at all, and
/// their answers are both still on their way, or have one timestamp and
/// one event ID.
pub proof fn lemma_ce6_the_order_given_does_not_decide(
    parent: Parent,
    own: u64,
    held: Seq<EditSeen<'_>>,
    again: Seq<EditSeen<'_>>,
    there: Seq<int>,
    back: Seq<int>,
    one: Option<usize>,
    other: Option<usize>,
)
    requires
        spec_applied(parent, own, held, one),
        spec_applied(parent, own, again, other),
        there.len() == held.len(),
        forall|i: int|
            0 <= i < held.len() ==> 0 <= #[trigger] there[i] < again.len() && again[there[i]]
                == held[i],
        back.len() == again.len(),
        forall|k: int|
            0 <= k < again.len() ==> 0 <= #[trigger] back[k] < held.len() && held[back[k]]
                == again[k],
    ensures
        one is None <==> other is None,
        one matches Some(p) ==> (other matches Some(q) ==> {
            let first = held[p as int].stamp;
            let second = again[q as int].stamp;
            &&& first.pending == second.pending
            &&& !first.pending ==> first.ts == second.ts && first.id@ == second.id@
        }),
{
    if let Some(p) = one {
        let there_p = there[p as int];
        if let Some(q) = other {
            let back_q = back[q as int];
            assert(!spec_edit_overtakes(parent, own, held, back_q, p as int));
            assert(!spec_edit_overtakes(parent, own, again, there_p, q as int));
            lemma_ce4_the_order_of_events(
                held[p as int].stamp,
                again[q as int].stamp,
                held[p as int].stamp,
            );
        }
    } else if let Some(q) = other {
        // The place in `held` of the edit that applies to `again`: a valid
        // edit, so `held` has an answer too.
        let back_q = back[q as int];
    }
}

/// CE-7. What is counted, and that nothing else is in a row: every place
/// of a row holds a counted reaction with its group's key.
pub proof fn lemma_ce7_only_counted_reactions_are_in_a_row(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    row: Seq<ReactionGroup>,
    g: int,
    k: int,
)
    requires
        spec_row(parent, own, reactions, row),
        0 <= g < row.len(),
        0 <= k < row[g].senders@.len(),
    ensures
        ({
            let place = row[g].senders@[k] as int;
            &&& 0 <= place < reactions.len()
            &&& reactions[place].key == row[g].key
            &&& spec_counted(parent, own, reactions[place])
            &&& reactions[place].room == parent.room
            &&& !reactions[place].redacted
            &&& !reactions[place].ignored
            &&& reactions[place].stamp.pending ==> reactions[place].sender == own
            &&& !parent.redacted && !parent.replaces && !parent.annotates
        }),
        forall|reaction: ReactionSeen<'_>| #[trigger]
            spec_counted(parent, own, reaction) <==> {
                &&& !parent.redacted && !parent.replaces && !parent.annotates
                &&& reaction.room == parent.room
                &&& !reaction.redacted
                &&& !reaction.ignored
                &&& (reaction.stamp.pending ==> reaction.sender == own)
            },
{
}

/// CE-7. No row for an event that carries no reactions: the row of an
/// event that is redacted, or is itself an edit or an annotation, is
/// empty, whatever reactions name it.
pub proof fn lemma_ce7_no_row_for_an_event_that_carries_none(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    row: Seq<ReactionGroup>,
)
    requires
        spec_row(parent, own, reactions, row),
    ensures
        parent.redacted || parent.replaces || parent.annotates ==> row.len() == 0,
        spec_annotatable(parent) <==> !parent.redacted && !parent.replaces && !parent.annotates,
{
    if row.len() > 0 {
        assert(spec_stands(parent, own, reactions, row[0].senders@[0] as int));
    }
}

/// CE-8. One count for a user and key: a group holds no place twice and no
/// two places of one user, and no two groups have one key.
pub proof fn lemma_ce8_one_count_for_a_user_and_key(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    row: Seq<ReactionGroup>,
    g: int,
    j: int,
    k: int,
)
    requires
        spec_row(parent, own, reactions, row),
        0 <= g < row.len(),
        0 <= j < k < row[g].senders@.len(),
    ensures
        row[g].senders@[j] != row[g].senders@[k],
        reactions[row[g].senders@[j] as int].sender != reactions[row[g].senders@[k] as int].sender,
        row[g].senders@.len() <= reactions.len(),
        forall|h: int| 0 <= h < row.len() && h != g ==> (#[trigger] row[h]).key != row[g].key,
{
    let p = row[g].senders@[j] as int;
    let q = row[g].senders@[k] as int;
    lemma_reaction_order(reactions, p, q, p);
    lemma_in_order_once(reactions, row[g].senders@);
    assert forall|m: int| 0 <= m < row[g].senders@.len() implies (#[trigger] row[g].senders@[m])
        < reactions.len() by {}
    lemma_places_fit(row[g].senders@, reactions.len() as int);
}

/// CE-8. Every counted reaction is counted once: a counted reaction's key
/// has a group, and the group holds a place of the reaction's sender. The
/// reaction there is no later than this one, and where the order does not
/// tell the two apart it was given no later.
pub proof fn lemma_ce8_every_counted_reaction_has_its_place(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    row: Seq<ReactionGroup>,
    i: int,
)
    requires
        spec_row(parent, own, reactions, row),
        0 <= i < reactions.len(),
        spec_counted(parent, own, reactions[i]),
    ensures
        exists|g: int, k: int|
            0 <= g < row.len() && 0 <= k < row[g].senders@.len() && row[g].key == reactions[i].key
                && reactions[(#[trigger] row[g].senders@[k]) as int].sender == reactions[i].sender
                && !spec_earlier(reactions[i].stamp, reactions[row[g].senders@[k] as int].stamp)
                && (!spec_earlier(reactions[row[g].senders@[k] as int].stamp, reactions[i].stamp)
                ==> row[g].senders@[k] as int <= i),
{
    let place = lemma_counted_place(parent, own, reactions, row, i);
}

/// CE-9. The order: within a group no place holds a reaction earlier than
/// the place before it, the first place of a group holds the earliest
/// counted reaction with the group's key, and no group's first reaction is
/// earlier than that of the group before it.
pub proof fn lemma_ce9_the_earliest_first(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    row: Seq<ReactionGroup>,
    g: int,
)
    requires
        spec_row(parent, own, reactions, row),
        0 <= g < row.len(),
    ensures
        row[g].senders@.len() > 0,
        forall|j: int, k: int|
            0 <= j < k < row[g].senders@.len() ==> !spec_earlier(
                reactions[(#[trigger] row[g].senders@[k]) as int].stamp,
                reactions[(#[trigger] row[g].senders@[j]) as int].stamp,
            ),
        forall|i: int|
            0 <= i < reactions.len() && spec_counted(parent, own, #[trigger] reactions[i])
                && reactions[i].key == row[g].key ==> !spec_earlier(
                reactions[i].stamp,
                reactions[row[g].senders@[0] as int].stamp,
            ),
        forall|h: int|
            g < h < row.len() ==> !spec_earlier(
                reactions[(#[trigger] row[h]).senders@[0] as int].stamp,
                reactions[row[g].senders@[0] as int].stamp,
            ),
{
    assert forall|j: int, k: int| 0 <= j < k < row[g].senders@.len() implies !spec_earlier(
        reactions[(#[trigger] row[g].senders@[k]) as int].stamp,
        reactions[(#[trigger] row[g].senders@[j]) as int].stamp,
    ) by {
        lemma_reaction_order(
            reactions,
            row[g].senders@[j] as int,
            row[g].senders@[k] as int,
            row[g].senders@[j] as int,
        );
    }
    assert forall|i: int|
        0 <= i < reactions.len() && spec_counted(parent, own, #[trigger] reactions[i])
            && reactions[i].key == row[g].key implies !spec_earlier(
        reactions[i].stamp,
        reactions[row[g].senders@[0] as int].stamp,
    ) by {
        let place = lemma_counted_place(parent, own, reactions, row, i);
        let first = row[g].senders@[0] as int;
        let found = row[g].senders@[place.1] as int;
        lemma_ce4_the_order_of_events(
            reactions[i].stamp,
            reactions[first].stamp,
            reactions[found].stamp,
        );
    }
    assert forall|h: int| g < h < row.len() implies !spec_earlier(
        reactions[(#[trigger] row[h]).senders@[0] as int].stamp,
        reactions[row[g].senders@[0] as int].stamp,
    ) by {
        lemma_reaction_order(
            reactions,
            row[g].senders@[0] as int,
            row[h].senders@[0] as int,
            row[g].senders@[0] as int,
        );
    }
}

/// CE-9. A reaction that is no earlier than any counted one moves nothing:
/// the row with it has every group of the row without it, at the same
/// place and with the same key, each with its places as they stood and at
/// most the new one after them, and at most one new group after them all.
pub proof fn lemma_ce9_a_later_reaction_moves_nothing(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    added: ReactionSeen<'_>,
    row: Seq<ReactionGroup>,
    after: Seq<ReactionGroup>,
)
    requires
        spec_row(parent, own, reactions, row),
        spec_row(parent, own, reactions.push(added), after),
        forall|i: int|
            0 <= i < reactions.len() && spec_counted(parent, own, #[trigger] reactions[i])
                ==> !spec_earlier(added.stamp, reactions[i].stamp),
    ensures
        row.len() <= after.len() <= row.len() + 1,
        forall|g: int|
            0 <= g < row.len() ==> (#[trigger] after[g]).key == row[g].key
                && row[g].senders@.is_prefix_of(after[g].senders@) && after[g].senders@.len()
                <= row[g].senders@.len() + 1,
        after.len() == row.len() + 1 ==> after[row.len() as int].senders@.len() == 1,
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    let more = reactions.push(added);
    let n = reactions.len() as int;
    let before = |p: usize, q: usize| spec_reaction_before(more, p as int, q as int);
    assert forall|p: usize, q: usize| #[trigger] before(p, q) implies !before(q, p) by {
        lemma_reaction_order(more, p as int, q as int, p as int);
    }
    let fr = spec_firsts_of(row);
    let fa = spec_firsts_of(after);
    assert forall|g: int| 0 <= g < row.len() implies spec_stands(
        parent,
        own,
        reactions,
        #[trigger] fr[g] as int,
    ) by {}
    assert forall|j: int, k: int| 0 <= j < k < fr.len() implies before(
        #[trigger] fr[j],
        #[trigger] fr[k],
    ) by {}
    assert forall|j: int, k: int| 0 <= j < k < fa.len() implies before(
        #[trigger] fa[j],
        #[trigger] fa[k],
    ) by {}
    assert forall|h: int| 0 <= h < after.len() implies spec_stands(
        parent,
        own,
        more,
        #[trigger] fa[h] as int,
    ) && more[fa[h] as int].key == after[h].key by {}
    assert forall|x: usize| (x as int) < n implies (fa.contains(x) <==> fr.contains(x)) by {
        if fa.contains(x) {
            let h = choose|h: int| 0 <= h < fa.len() && fa[h] == x;
            lemma_added_keeps(parent, own, reactions, added, x as int);
            let place = lemma_row_place(parent, own, reactions, row, x as int);
            lemma_added_first(parent, own, reactions, added, row, after, place.0);
            assert(fr[place.0] == x);
        }
        if fr.contains(x) {
            let g = choose|g: int| 0 <= g < fr.len() && fr[g] == x;
            let h = lemma_added_first(parent, own, reactions, added, row, after, g);
            assert(fa[h] == x);
        }
    }
    assert forall|x: usize| fr.contains(x) implies (x as int) < n by {
        let g = choose|g: int| 0 <= g < fr.len() && fr[g] == x;
    }
    assert forall|x: usize| fa.contains(x) implies (x as int) <= n by {
        let h = choose|h: int| 0 <= h < fa.len() && fa[h] == x;
    }
    if exists|k: int| 0 <= k < fa.len() && fa[k] as int == n {
        let k = choose|k: int| 0 <= k < fa.len() && fa[k] as int == n;
        let z = fa[k];
        let u = fr.push(z);
        assert forall|j: int, m: int| 0 <= j < m < u.len() implies before(
            #[trigger] u[j],
            #[trigger] u[m],
        ) by {}
        assert forall|x: usize|
            #![trigger fa.contains(x)]
            #![trigger u.contains(x)]
            fa.contains(x) <==> u.contains(x) by {}
        lemma_one_list(before, fa, u);
        assert forall|g: int| 0 <= g < row.len() implies #[trigger] fa[g] == fr[g] by {}
    } else {
        assert forall|x: usize|
            #![trigger fa.contains(x)]
            #![trigger fr.contains(x)]
            fa.contains(x) <==> fr.contains(x) by {}
        lemma_one_list(before, fa, fr);
    }
    assert forall|g: int| 0 <= g < row.len() implies (#[trigger] after[g]).key == row[g].key
        && row[g].senders@.is_prefix_of(after[g].senders@) && after[g].senders@.len()
        <= row[g].senders@.len() + 1 by {
        let h = lemma_added_first(parent, own, reactions, added, row, after, g);
        if h != g {
            if h < g {
                assert(before(fa[h], fa[g]));
            } else {
                assert(before(fa[g], fa[h]));
            }
        }
        lemma_added_group(parent, own, reactions, added, row, after, g, g);
    }
    if after.len() == row.len() + 1 {
        let last = row.len() as int;
        if after[last].senders@.len() > 1 {
            let y = after[last].senders@[1];
            lemma_reaction_order(more, y as int, y as int, y as int);
            let place = lemma_row_place(parent, own, reactions, row, y as int);
        }
    }
}

/// CE-10. The account's own reaction: a group names a place exactly when a
/// counted reaction with the group's key is the account's own, and the
/// place it names is one of the group's and holds a reaction of the
/// account's.
pub proof fn lemma_ce10_the_accounts_own_reaction(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    row: Seq<ReactionGroup>,
    g: int,
)
    requires
        spec_row(parent, own, reactions, row),
        0 <= g < row.len(),
    ensures
        row[g].mine is Some <==> exists|i: int|
            0 <= i < reactions.len() && spec_counted(parent, own, #[trigger] reactions[i])
                && reactions[i].key == row[g].key && reactions[i].sender == own,
        row[g].mine matches Some(place) ==> row[g].senders@.contains(place)
            && reactions[place as int].sender == own,
{
    if exists|i: int|
        0 <= i < reactions.len() && spec_counted(parent, own, #[trigger] reactions[i])
            && reactions[i].key == row[g].key && reactions[i].sender == own {
        let i = choose|i: int|
            0 <= i < reactions.len() && spec_counted(parent, own, #[trigger] reactions[i])
                && reactions[i].key == row[g].key && reactions[i].sender == own;
        lemma_counted_place(parent, own, reactions, row, i);
    }
}

/// CE-11. One row: two rows of the same event and reactions are the same
/// row, group for group. So the row does not depend on how it is put
/// together.
pub proof fn lemma_ce11_the_row_is_the_only_one(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    one: Seq<ReactionGroup>,
    other: Seq<ReactionGroup>,
)
    requires
        spec_row(parent, own, reactions, one),
        spec_row(parent, own, reactions, other),
    ensures
        one.len() == other.len(),
        forall|g: int|
            0 <= g < one.len() ==> (#[trigger] one[g]).key == other[g].key && one[g].senders@
                == other[g].senders@ && one[g].mine == other[g].mine,
{
    lemma_first_places(parent, own, reactions, one, other);
    assert(spec_firsts_of(one).len() == spec_firsts_of(other).len());
    assert forall|g: int| 0 <= g < one.len() implies (#[trigger] one[g]).key == other[g].key
        && one[g].senders@ == other[g].senders@ && one[g].mine == other[g].mine by {
        lemma_group_found(parent, own, reactions, one, other, g);
        assert(spec_firsts_of(one)[g] == spec_firsts_of(other)[g]);
        assert forall|j: int, k: int| 0 <= j < k < one[g].senders@.len() implies reactions[(
        #[trigger] one[g].senders@[j]) as int].sender != reactions[(
        #[trigger] one[g].senders@[k]) as int].sender by {
            lemma_ce8_one_count_for_a_user_and_key(parent, own, reactions, one, g, j, k);
        }
    }
}

/// CE-12. The order in which the reactions are given decides nothing once
/// all have arrived. Take two lists that hold the same reactions, each in
/// any order and any number of times (`there` names for each place of the
/// first a place of the second with the same reaction, and `back` the
/// other way), none still on its way, and in which one event ID at one
/// timestamp is one user's reaction with one key. Their rows have the same
/// keys in the same order, and under each key the same users in the same
/// order, by the same reactions.
pub proof fn lemma_ce12_the_order_given_does_not_decide(
    parent: Parent,
    own: u64,
    held: Seq<ReactionSeen<'_>>,
    again: Seq<ReactionSeen<'_>>,
    there: Seq<int>,
    back: Seq<int>,
    one: Seq<ReactionGroup>,
    other: Seq<ReactionGroup>,
)
    requires
        spec_row(parent, own, held, one),
        spec_row(parent, own, again, other),
        there.len() == held.len(),
        forall|i: int|
            0 <= i < held.len() ==> 0 <= #[trigger] there[i] < again.len() && again[there[i]]
                == held[i],
        back.len() == again.len(),
        forall|k: int|
            0 <= k < again.len() ==> 0 <= #[trigger] back[k] < held.len() && held[back[k]]
                == again[k],
        forall|i: int| 0 <= i < held.len() ==> !(#[trigger] held[i]).stamp.pending,
        forall|i: int, j: int|
            0 <= i < held.len() && 0 <= j < held.len() && (#[trigger] held[i]).stamp.ts == (
            #[trigger] held[j]).stamp.ts && held[i].stamp.id@ == held[j].stamp.id@
                ==> held[i].sender == held[j].sender && held[i].key == held[j].key,
    ensures
        one.len() == other.len(),
        forall|g: int|
            0 <= g < one.len() ==> (#[trigger] one[g]).key == other[g].key && one[g].senders@.len()
                == other[g].senders@.len() && (one[g].mine is Some <==> other[g].mine is Some),
        forall|g: int, k: int|
            0 <= g < one.len() && 0 <= k < one[g].senders@.len() ==> {
                let first = held[(#[trigger] one[g].senders@[k]) as int];
                let second = again[other[g].senders@[k] as int];
                &&& first.sender == second.sender
                &&& first.stamp.ts == second.stamp.ts
                &&& first.stamp.id@ == second.stamp.id@
            },
{
    assert(spec_told_apart(again)) by {
        assert forall|k: int| 0 <= k < again.len() implies !(#[trigger] again[k]).stamp.pending by {
            assert(held[back[k]] == again[k]);
        }
        assert forall|i: int, j: int|
            0 <= i < again.len() && 0 <= j < again.len() && (#[trigger] again[i]).stamp.ts == (
            #[trigger] again[j]).stamp.ts && again[i].stamp.id@
                == again[j].stamp.id@ implies again[i].sender == again[j].sender && again[i].key
            == again[j].key by {
            assert(held[back[i]] == again[i]);
            assert(held[back[j]] == again[j]);
        }
    }
    lemma_first_values(parent, own, held, again, there, back, one, other);
    assert(spec_first_values(held, one).len() == spec_first_values(again, other).len());
    assert forall|g: int| 0 <= g < one.len() implies (#[trigger] one[g]).key == other[g].key
        && one[g].senders@.len() == other[g].senders@.len() && (one[g].mine is Some
        <==> other[g].mine is Some) by {
        lemma_ce12_group(parent, own, held, again, there, back, one, other, g);
        assert(spec_values(held, one[g].senders@).len() == spec_values(
            again,
            other[g].senders@,
        ).len());
    }
    assert forall|g: int, k: int| 0 <= g < one.len() && 0 <= k < one[g].senders@.len() implies {
        let first = held[(#[trigger] one[g].senders@[k]) as int];
        let second = again[other[g].senders@[k] as int];
        &&& first.sender == second.sender
        &&& first.stamp.ts == second.stamp.ts
        &&& first.stamp.id@ == second.stamp.id@
    } by {
        lemma_ce12_group(parent, own, held, again, there, back, one, other, g);
        assert(spec_values(held, one[g].senders@)[k] == spec_values(again, other[g].senders@)[k]);
    }
}

/// No event ID comes before itself from place `at` on.
proof fn lemma_id_irreflexive(a: Seq<u8>, at: int)
    requires
        0 <= at,
    ensures
        !spec_id_before_from(a, a, at),
    decreases a.len() - at,
{
    if at < a.len() {
        lemma_id_irreflexive(a, at + 1);
    }
}

/// Of two event IDs, at most one comes before the other from place `at` on.
proof fn lemma_id_asymmetric(a: Seq<u8>, b: Seq<u8>, at: int)
    requires
        0 <= at,
    ensures
        spec_id_before_from(a, b, at) ==> !spec_id_before_from(b, a, at),
    decreases a.len() - at,
{
    if at < a.len() && at < b.len() && a[at] == b[at] {
        lemma_id_asymmetric(a, b, at + 1);
    }
}

/// The order of event IDs from place `at` on carries over an ID in between.
proof fn lemma_id_transitive(a: Seq<u8>, b: Seq<u8>, c: Seq<u8>, at: int)
    requires
        0 <= at,
    ensures
        spec_id_before_from(a, b, at) && spec_id_before_from(b, c, at) ==> spec_id_before_from(
            a,
            c,
            at,
        ),
    decreases a.len() - at,
{
    if at < a.len() && at < b.len() && at < c.len() && a[at] == b[at] && b[at] == c[at] {
        lemma_id_transitive(a, b, c, at + 1);
    }
}

/// Two event IDs that agree before place `at`, neither of which comes
/// before the other from there on, are one ID.
proof fn lemma_id_total(a: Seq<u8>, b: Seq<u8>, at: int)
    requires
        0 <= at <= a.len(),
        at <= b.len(),
        forall|j: int| 0 <= j < at ==> a[j] == b[j],
    ensures
        !spec_id_before_from(a, b, at) && !spec_id_before_from(b, a, at) ==> a == b,
    decreases a.len() - at,
{
    if at < a.len() && at < b.len() && a[at] == b[at] {
        lemma_id_total(a, b, at + 1);
    }
}

/// The order of event IDs: none comes before itself, of two at most one
/// comes before the other, it carries over an ID in between, and it tells
/// two IDs apart unless they are one.
proof fn lemma_id_order(a: Seq<u8>, b: Seq<u8>, c: Seq<u8>)
    ensures
        !spec_id_before(a, a),
        spec_id_before(a, b) ==> !spec_id_before(b, a),
        spec_id_before(a, b) && spec_id_before(b, c) ==> spec_id_before(a, c),
        !spec_id_before(a, b) && !spec_id_before(b, a) <==> a == b,
{
    lemma_id_irreflexive(a, 0);
    lemma_id_asymmetric(a, b, 0);
    lemma_id_transitive(a, b, c, 0);
    lemma_id_total(a, b, 0);
}

/// From place `start` on, where `a` and `b` agree before it, `a` comes
/// before `b` exactly when there is a first place where they differ and
/// `a` ends there or has the lower byte.
proof fn lemma_id_first_difference(a: Seq<u8>, b: Seq<u8>, start: int)
    requires
        0 <= start <= a.len(),
        start <= b.len(),
        a.take(start) =~= b.take(start),
    ensures
        spec_id_before_from(a, b, start) <==> exists|at: int|
            0 <= at <= a.len() && at <= b.len() && #[trigger] a.take(at) == b.take(at) && (if at
                == a.len() {
                at < b.len()
            } else {
                at < b.len() && a[at] < b[at]
            }),
    decreases a.len() - start,
{
    if start == b.len() {
        assert forall|at: int|
            0 <= at <= a.len() && at <= b.len() && #[trigger] a.take(at) == b.take(at) implies !(
        if at == a.len() {
            at < b.len()
        } else {
            at < b.len() && a[at] < b[at]
        }) by {
            if at < a.len() && at < b.len() {
                assert(a.take(start)[at] == b.take(start)[at]);
            }
        }
    } else if start == a.len() {
    } else if a[start] != b[start] {
        if !(a[start] < b[start]) {
            assert forall|at: int|
                0 <= at <= a.len() && at <= b.len() && #[trigger] a.take(at) == b.take(
                    at,
                ) implies !(if at == a.len() {
                at < b.len()
            } else {
                at < b.len() && a[at] < b[at]
            }) by {
                if at < start {
                    assert(a.take(start)[at] == b.take(start)[at]);
                } else if at > start {
                    assert(a.take(at)[start] == b.take(at)[start]);
                }
            }
        }
    } else {
        assert(a.take(start + 1) =~= b.take(start + 1)) by {
            assert forall|j: int| 0 <= j < start implies a[j] == b[j] by {
                assert(a.take(start)[j] == b.take(start)[j]);
            }
        }
        lemma_id_first_difference(a, b, start + 1);
    }
}

/// `spec_applied` over the first `upto` edits: what `applied_edit`'s pass
/// holds at each place.
spec fn spec_applied_upto(
    parent: Parent,
    own: u64,
    edits: Seq<EditSeen<'_>>,
    applied: Option<usize>,
    upto: int,
) -> bool {
    match applied {
        Some(place) => {
            &&& place < upto
            &&& spec_valid_edit(parent, own, edits[place as int])
            &&& forall|other: int|
                0 <= other < upto ==> !#[trigger] spec_edit_overtakes(
                    parent,
                    own,
                    edits,
                    other,
                    place as int,
                )
        },
        None => forall|i: int| 0 <= i < upto ==> !spec_valid_edit(parent, own, #[trigger] edits[i]),
    }
}

/// A step of `applied_edit`'s pass over a valid edit: the answer so far
/// stays where the new edit is earlier than it, and the new edit takes its
/// place otherwise.
proof fn lemma_edit_step(
    parent: Parent,
    own: u64,
    edits: Seq<EditSeen<'_>>,
    applied: Option<usize>,
    place: usize,
    stays: bool,
)
    requires
        place < edits.len(),
        spec_valid_edit(parent, own, edits[place as int]),
        spec_applied_upto(parent, own, edits, applied, place as int),
        stays == (match applied {
            Some(held) => spec_earlier(edits[place as int].stamp, edits[held as int].stamp),
            None => false,
        }),
    ensures
        stays ==> spec_applied_upto(parent, own, edits, applied, place + 1),
        !stays ==> spec_applied_upto(parent, own, edits, Some(place), place + 1),
{
    let new = edits[place as int].stamp;
    lemma_ce4_the_order_of_events(new, new, new);
    if let Some(held) = applied {
        let old = edits[held as int].stamp;
        lemma_ce4_the_order_of_events(new, old, new);
        if !stays {
            assert forall|other: int|
                0 <= other < place + 1 implies !#[trigger] spec_edit_overtakes(
                parent,
                own,
                edits,
                other,
                place as int,
            ) by {
                if other < place && spec_valid_edit(parent, own, edits[other]) {
                    assert(!spec_edit_overtakes(parent, own, edits, other, held as int));
                    lemma_ce4_the_order_of_events(new, edits[other].stamp, old);
                }
            }
        }
    } else {
        assert forall|other: int| 0 <= other < place + 1 implies !#[trigger] spec_edit_overtakes(
            parent,
            own,
            edits,
            other,
            place as int,
        ) by {}
    }
}

/// The order of places: none comes before itself, of two at most one comes
/// before the other, it carries over a place in between, it orders every
/// two places, and a place before another holds a reaction no later than
/// the other's.
proof fn lemma_reaction_order(reactions: Seq<ReactionSeen<'_>>, p: int, q: int, r: int)
    ensures
        !spec_reaction_before(reactions, p, p),
        spec_reaction_before(reactions, p, q) ==> !spec_reaction_before(reactions, q, p),
        spec_reaction_before(reactions, p, q) && spec_reaction_before(reactions, q, r)
            ==> spec_reaction_before(reactions, p, r),
        p != q ==> spec_reaction_before(reactions, p, q) || spec_reaction_before(reactions, q, p),
        spec_reaction_before(reactions, p, q) ==> !spec_earlier(
            reactions[q].stamp,
            reactions[p].stamp,
        ),
{
    let a = reactions[p].stamp;
    let b = reactions[q].stamp;
    let c = reactions[r].stamp;
    lemma_ce4_the_order_of_events(a, b, c);
}

/// What `reaction_row`'s first pass leaves: the places of the reactions
/// that stand, each once, in their order.
spec fn spec_places(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    places: Seq<usize>,
) -> bool {
    &&& forall|m: int| 0 <= m < places.len() ==> (#[trigger] places[m]) < reactions.len()
    &&& forall|m: int|
        0 <= m < places.len() ==> spec_stands(parent, own, reactions, (#[trigger] places[m]) as int)
    &&& forall|i: int|
        0 <= i < reactions.len() && #[trigger] spec_stands(parent, own, reactions, i)
            ==> places.contains(i as usize)
    &&& forall|j: int, m: int|
        0 <= j < m < places.len() ==> spec_reaction_before(
            reactions,
            (#[trigger] places[j]) as int,
            (#[trigger] places[m]) as int,
        )
}

/// For each group of `row`, `firsts` names the place in `places`, before
/// `upto`, of the first reaction with the group's key, and the groups
/// stand in the order of those places.
spec fn spec_firsts(
    reactions: Seq<ReactionSeen<'_>>,
    places: Seq<usize>,
    row: Seq<ReactionGroup>,
    firsts: Seq<int>,
    upto: int,
) -> bool {
    &&& forall|g: int|
        0 <= g < row.len() ==> 0 <= #[trigger] firsts[g] < upto && row[g].key
            == reactions[places[firsts[g]] as int].key
    &&& forall|g: int, m: int|
        0 <= g < row.len() && 0 <= m < firsts[g] ==> reactions[(#[trigger] places[m]) as int].key
            != (#[trigger] row[g]).key
    &&& forall|g: int, h: int|
        0 <= g < h < row.len() ==> (#[trigger] firsts[g]) < (#[trigger] firsts[h])
}

/// What `group_of` answers for the group's key.
spec fn spec_group(
    reactions: Seq<ReactionSeen<'_>>,
    order: Seq<usize>,
    own: u64,
    group: ReactionGroup,
) -> bool {
    &&& forall|k: int|
        0 <= k < group.senders@.len() ==> order.contains(#[trigger] group.senders@[k])
            && reactions[group.senders@[k] as int].key == group.key
    &&& forall|k: int|
        0 <= k < order.len() && reactions[(#[trigger] order[k]) as int].key == group.key
            ==> group.senders@.contains(order[k])
    &&& forall|j: int, k: int|
        0 <= j < k < group.senders@.len() ==> spec_reaction_before(
            reactions,
            (#[trigger] group.senders@[j]) as int,
            (#[trigger] group.senders@[k]) as int,
        )
    &&& spec_mine(own, reactions, group.senders@, group.mine)
}

/// Of the groups `reaction_row` built, the first reaction of an earlier
/// group comes before that of a later one.
proof fn lemma_groups_in_order(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    places: Seq<usize>,
    row: Seq<ReactionGroup>,
    firsts: Seq<int>,
    g: int,
    h: int,
)
    requires
        spec_places(parent, own, reactions, places),
        firsts.len() == row.len(),
        spec_firsts(reactions, places, row, firsts, places.len() as int),
        forall|f: int| 0 <= f < row.len() ==> spec_group(reactions, places, own, #[trigger] row[f]),
        0 <= g < h < row.len(),
    ensures
        row[g].senders@.len() > 0,
        row[h].senders@.len() > 0,
        spec_reaction_before(reactions, row[g].senders@[0] as int, row[h].senders@[0] as int),
{
    let sg = row[g].senders@;
    let sh = row[h].senders@;
    let fg = firsts[g];
    // Where the later group's key first stands: no place before it has the
    // key, so its first place is after `x`.
    let fh = firsts[h];
    let x = places[fg];
    let j = choose|j: int| 0 <= j < sg.len() && sg[j] == x;
    if j > 0 {
        lemma_reaction_order(reactions, sg[0] as int, x as int, sh[0] as int);
    }
}

/// `reaction_row`'s second pass, done, gives the row.
proof fn lemma_row_built(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    places: Seq<usize>,
    row: Seq<ReactionGroup>,
    firsts: Seq<int>,
    groups: Seq<int>,
)
    requires
        reactions.len() <= usize::MAX,
        spec_places(parent, own, reactions, places),
        firsts.len() == row.len(),
        groups.len() == places.len(),
        spec_firsts(reactions, places, row, firsts, places.len() as int),
        forall|m: int|
            0 <= m < places.len() ==> 0 <= #[trigger] groups[m] < row.len() && row[groups[m]].key
                == reactions[places[m] as int].key,
        forall|f: int| 0 <= f < row.len() ==> spec_group(reactions, places, own, #[trigger] row[f]),
    ensures
        spec_row(parent, own, reactions, row),
{
    assert forall|g: int, k: int| 0 <= g < row.len() && 0 <= k < row[g].senders@.len() implies {
        &&& spec_stands(parent, own, reactions, (#[trigger] row[g].senders@[k]) as int)
        &&& reactions[row[g].senders@[k] as int].key == row[g].key
    } by {
        let m = choose|m: int| 0 <= m < places.len() && places[m] == row[g].senders@[k];
    }
    assert forall|i: int|
        0 <= i < reactions.len() && #[trigger] spec_stands(
            parent,
            own,
            reactions,
            i,
        ) implies exists|g: int, k: int|
        0 <= g < row.len() && 0 <= k < row[g].senders@.len() && (
        #[trigger] row[g].senders@[k]) as int == i by {
        let m = choose|m: int| 0 <= m < places.len() && places[m] == i as usize;
        let g = groups[m];
        let k = choose|k: int| 0 <= k < row[g].senders@.len() && row[g].senders@[k] == places[m];
    }
    assert forall|g: int| 0 <= g < row.len() implies (#[trigger] row[g]).senders@.len() > 0 by {
        assert(row[g].senders@.contains(places[firsts[g]]));
    }
    assert forall|g: int, h: int| 0 <= g < h < row.len() implies (#[trigger] row[g]).key != (
    #[trigger] row[h]).key by {}
    assert forall|g: int, j: int, k: int|
        0 <= g < row.len() && 0 <= j < k < row[g].senders@.len() implies spec_reaction_before(
        reactions,
        (#[trigger] row[g].senders@[j]) as int,
        (#[trigger] row[g].senders@[k]) as int,
    ) by {}
    assert forall|g: int, h: int| 0 <= g < h < row.len() implies spec_reaction_before(
        reactions,
        (#[trigger] row[g]).senders@[0] as int,
        (#[trigger] row[h]).senders@[0] as int,
    ) by {
        lemma_groups_in_order(parent, own, reactions, places, row, firsts, g, h);
    }
    assert forall|g: int| 0 <= g < row.len() implies spec_mine(
        own,
        reactions,
        (#[trigger] row[g]).senders@,
        row[g].mine,
    ) by {}
}

/// Two lists of the same items, each in an order in which no item comes
/// before one that comes before it, are one list.
proof fn lemma_one_list<A>(before: spec_fn(A, A) -> bool, one: Seq<A>, other: Seq<A>)
    requires
        forall|x: A, y: A| #[trigger] before(x, y) ==> !before(y, x),
        forall|j: int, k: int|
            0 <= j < k < one.len() ==> before(#[trigger] one[j], #[trigger] one[k]),
        forall|j: int, k: int|
            0 <= j < k < other.len() ==> before(#[trigger] other[j], #[trigger] other[k]),
        forall|x: A|
            #![trigger one.contains(x)]
            #![trigger other.contains(x)]
            one.contains(x) <==> other.contains(x),
    ensures
        one == other,
    decreases one.len(),
{
    if one.len() == 0 {
        if other.len() > 0 {
            assert(other.contains(other[0]));
        }
    } else {
        assert(one.contains(one[0]));
        assert(other.contains(other[0]));
        let rest = one.drop_first();
        let others = other.drop_first();
        assert forall|x: A|
            #![trigger rest.contains(x)]
            #![trigger others.contains(x)]
            rest.contains(x) <==> others.contains(x) by {
            if rest.contains(x) {
                assert(one.contains(x));
                let k = choose|k: int| 0 <= k < other.len() && other[k] == x;
                assert(others[k - 1] == x);
            }
            if others.contains(x) {
                assert(other.contains(x));
                let k = choose|k: int| 0 <= k < one.len() && one[k] == x;
                assert(rest[k - 1] == x);
            }
        }
        lemma_one_list(before, rest, others);
        assert(other =~= seq![other[0]] + others);
    }
}

/// A list where each place comes before every later one holds no place
/// twice.
proof fn lemma_in_order_once(reactions: Seq<ReactionSeen<'_>>, places: Seq<usize>)
    requires
        forall|j: int, k: int|
            0 <= j < k < places.len() ==> spec_reaction_before(
                reactions,
                (#[trigger] places[j]) as int,
                (#[trigger] places[k]) as int,
            ),
    ensures
        places.no_duplicates(),
{
    assert forall|j: int, k: int|
        0 <= j < places.len() && 0 <= k < places.len() && j != k implies places[j] != places[k] by {
        if j < k {
            lemma_reaction_order(reactions, places[j] as int, places[k] as int, places[j] as int);
        } else {
            lemma_reaction_order(reactions, places[k] as int, places[j] as int, places[k] as int);
        }
    }
}

/// Places that are all below `n`, none twice, are at most `n`.
proof fn lemma_places_fit(places: Seq<usize>, n: int)
    requires
        0 <= n,
        places.no_duplicates(),
        forall|k: int| 0 <= k < places.len() ==> (#[trigger] places[k]) < n,
    ensures
        places.len() <= n,
{
    let ints = places.map_values(|x: usize| x as int);
    assert forall|i: int, j: int|
        0 <= i < ints.len() && 0 <= j < ints.len() && i != j implies ints[i] != ints[j] by {}
    ints.unique_seq_to_set();
    let range = vstd::set_lib::set_int_range(0, n);
    assert forall|x: int| #[trigger] ints.to_set().contains(x) implies range.contains(x) by {}
    vstd::set_lib::lemma_len_subset(ints.to_set(), range);
}

/// The place in `row` of a reaction that stands.
proof fn lemma_row_place(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    row: Seq<ReactionGroup>,
    i: int,
) -> (place: (int, int))
    requires
        spec_row(parent, own, reactions, row),
        0 <= i < reactions.len(),
        spec_stands(parent, own, reactions, i),
    ensures
        0 <= place.0 < row.len(),
        0 <= place.1 < row[place.0].senders@.len(),
        row[place.0].senders@[place.1] as int == i,
        row[place.0].key == reactions[i].key,
{
    let (g, k) = choose|g: int, k: int|
        0 <= g < row.len() && 0 <= k < row[g].senders@.len() && (
        #[trigger] row[g].senders@[k]) as int == i;
    (g, k)
}

/// A group holds exactly the places of the reactions that stand under its
/// key.
proof fn lemma_group_holds(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    row: Seq<ReactionGroup>,
    g: int,
    x: usize,
)
    requires
        spec_row(parent, own, reactions, row),
        0 <= g < row.len(),
    ensures
        row[g].senders@.contains(x) <==> spec_stands(parent, own, reactions, x as int)
            && reactions[x as int].key == row[g].key,
{
}

/// The least of the counted reactions before `n` that `sender` sent with
/// `key`, in the order of places, or -1 where there is none.
proof fn lemma_least(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    sender: u64,
    key: u64,
    n: int,
) -> (least: int)
    requires
        0 <= n <= reactions.len(),
    ensures
        least == -1 ==> forall|j: int|
            0 <= j < n ==> !(spec_counted(parent, own, #[trigger] reactions[j])
                && reactions[j].sender == sender && reactions[j].key == key),
        least != -1 ==> {
            &&& 0 <= least < n
            &&& spec_counted(parent, own, reactions[least])
            &&& reactions[least].sender == sender
            &&& reactions[least].key == key
            &&& forall|j: int|
                0 <= j < n && j != least && spec_counted(parent, own, #[trigger] reactions[j])
                    && reactions[j].sender == sender && reactions[j].key == key
                    ==> spec_reaction_before(reactions, least, j)
        },
    decreases n,
{
    if n == 0 {
        -1
    } else {
        let prev = lemma_least(parent, own, reactions, sender, key, n - 1);
        let i = n - 1;
        if spec_counted(parent, own, reactions[i]) && reactions[i].sender == sender
            && reactions[i].key == key {
            if prev == -1 {
                i
            } else if spec_reaction_before(reactions, i, prev) {
                assert forall|j: int|
                    0 <= j < n && j != i && spec_counted(parent, own, #[trigger] reactions[j])
                        && reactions[j].sender == sender && reactions[j].key
                        == key implies spec_reaction_before(reactions, i, j) by {
                    lemma_reaction_order(reactions, i, prev, j);
                }
                i
            } else {
                prev
            }
        } else {
            prev
        }
    }
}

/// Where a counted reaction is counted: a place of the row under the
/// reaction's key, of a reaction of its sender that is no later than it,
/// and given no later where the order does not tell the two apart.
proof fn lemma_counted_place(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    row: Seq<ReactionGroup>,
    i: int,
) -> (place: (int, int))
    requires
        spec_row(parent, own, reactions, row),
        0 <= i < reactions.len(),
        spec_counted(parent, own, reactions[i]),
    ensures
        0 <= place.0 < row.len(),
        0 <= place.1 < row[place.0].senders@.len(),
        row[place.0].key == reactions[i].key,
        reactions[row[place.0].senders@[place.1] as int].sender == reactions[i].sender,
        !spec_earlier(reactions[i].stamp, reactions[row[place.0].senders@[place.1] as int].stamp),
        !spec_earlier(reactions[row[place.0].senders@[place.1] as int].stamp, reactions[i].stamp)
            ==> row[place.0].senders@[place.1] as int <= i,
{
    let least = lemma_least(
        parent,
        own,
        reactions,
        reactions[i].sender,
        reactions[i].key,
        reactions.len() as int,
    );
    let place = lemma_row_place(parent, own, reactions, row, least);
    lemma_reaction_order(reactions, least, i, least);
    place
}

/// The places of each group's first reaction.
spec fn spec_firsts_of(row: Seq<ReactionGroup>) -> Seq<usize> {
    row.map_values(|group: ReactionGroup| group.senders@[0])
}

/// Two rows of the same reactions hold the same places under one key.
proof fn lemma_same_key_same_group(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    one: Seq<ReactionGroup>,
    other: Seq<ReactionGroup>,
    g: int,
    h: int,
)
    requires
        spec_row(parent, own, reactions, one),
        spec_row(parent, own, reactions, other),
        0 <= g < one.len(),
        0 <= h < other.len(),
        one[g].key == other[h].key,
    ensures
        one[g].senders@ == other[h].senders@,
{
    let before = |p: usize, q: usize| spec_reaction_before(reactions, p as int, q as int);
    assert forall|p: usize, q: usize| #[trigger] before(p, q) implies !before(q, p) by {
        lemma_reaction_order(reactions, p as int, q as int, p as int);
    }
    assert forall|x: usize|
        #![trigger one[g].senders@.contains(x)]
        #![trigger other[h].senders@.contains(x)]
        one[g].senders@.contains(x) <==> other[h].senders@.contains(x) by {}
    lemma_one_list(before, one[g].senders@, other[h].senders@);
}

/// The group of another row with the key of a group of this one, and its
/// places, which are this group's.
proof fn lemma_group_found(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    one: Seq<ReactionGroup>,
    other: Seq<ReactionGroup>,
    g: int,
) -> (h: int)
    requires
        spec_row(parent, own, reactions, one),
        spec_row(parent, own, reactions, other),
        0 <= g < one.len(),
    ensures
        0 <= h < other.len(),
        other[h].key == one[g].key,
        other[h].senders@ == one[g].senders@,
        one[g].senders@.len() > 0,
{
    let x = one[g].senders@[0];
    let place = lemma_row_place(parent, own, reactions, other, x as int);
    lemma_same_key_same_group(parent, own, reactions, one, other, g, place.0);
    place.0
}

/// Two rows of the same reactions have their groups' first places in one
/// order.
proof fn lemma_first_places(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    one: Seq<ReactionGroup>,
    other: Seq<ReactionGroup>,
)
    requires
        spec_row(parent, own, reactions, one),
        spec_row(parent, own, reactions, other),
    ensures
        spec_firsts_of(one) == spec_firsts_of(other),
{
    let before = |p: usize, q: usize| spec_reaction_before(reactions, p as int, q as int);
    assert forall|p: usize, q: usize| #[trigger] before(p, q) implies !before(q, p) by {
        lemma_reaction_order(reactions, p as int, q as int, p as int);
    }
    let first = spec_firsts_of(one);
    let second = spec_firsts_of(other);
    assert forall|j: int, k: int| 0 <= j < k < first.len() implies before(
        #[trigger] first[j],
        #[trigger] first[k],
    ) by {}
    assert forall|j: int, k: int| 0 <= j < k < second.len() implies before(
        #[trigger] second[j],
        #[trigger] second[k],
    ) by {}
    assert forall|x: usize|
        #![trigger first.contains(x)]
        #![trigger second.contains(x)]
        first.contains(x) <==> second.contains(x) by {
        if first.contains(x) {
            let g = choose|g: int| 0 <= g < first.len() && first[g] == x;
            let h = lemma_group_found(parent, own, reactions, one, other, g);
            assert(second[h] == x);
        }
        if second.contains(x) {
            let h = choose|h: int| 0 <= h < second.len() && second[h] == x;
            let g = lemma_group_found(parent, own, reactions, other, one, h);
            assert(first[g] == x);
        }
    }
    lemma_one_list(before, first, second);
}

/// A group names the same own place in any answer, as no two of its places
/// hold reactions of one user.
proof fn lemma_mine_once(
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    senders: Seq<usize>,
    one: Option<usize>,
    other: Option<usize>,
)
    requires
        spec_mine(own, reactions, senders, one),
        spec_mine(own, reactions, senders, other),
        forall|j: int, k: int|
            0 <= j < k < senders.len() ==> reactions[(#[trigger] senders[j]) as int].sender
                != reactions[(#[trigger] senders[k]) as int].sender,
    ensures
        one == other,
{
}

/// A reaction added no earlier than any counted one leaves each place
/// before it as it was: the same reaction, standing exactly when it stood,
/// and before the new place where it is counted.
proof fn lemma_added_keeps(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    added: ReactionSeen<'_>,
    i: int,
)
    requires
        forall|j: int|
            0 <= j < reactions.len() && spec_counted(parent, own, #[trigger] reactions[j])
                ==> !spec_earlier(added.stamp, reactions[j].stamp),
        0 <= i < reactions.len(),
    ensures
        reactions.push(added)[i] == reactions[i],
        spec_stands(parent, own, reactions.push(added), i) <==> spec_stands(
            parent,
            own,
            reactions,
            i,
        ),
        spec_counted(parent, own, reactions[i]) ==> spec_reaction_before(
            reactions.push(added),
            i,
            reactions.len() as int,
        ),
{
    let more = reactions.push(added);
    if spec_stands(parent, own, reactions, i) {
        assert forall|j: int|
            0 <= j < more.len() && j != i && spec_counted(parent, own, #[trigger] more[j])
                && more[j].sender == more[i].sender && more[j].key
                == more[i].key implies spec_reaction_before(more, i, j) by {}
    }
    if spec_stands(parent, own, more, i) {
        assert forall|j: int|
            0 <= j < reactions.len() && j != i && spec_counted(parent, own, #[trigger] reactions[j])
                && reactions[j].sender == reactions[i].sender && reactions[j].key
                == reactions[i].key implies spec_reaction_before(reactions, i, j) by {
            assert(spec_reaction_before(more, i, j));
        }
    }
}

/// Under a reaction added no earlier than any counted one, the group of a
/// key in the row with it holds the places of that key's group in the row
/// without it, and at most the new place after them.
proof fn lemma_added_group(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    added: ReactionSeen<'_>,
    row: Seq<ReactionGroup>,
    after: Seq<ReactionGroup>,
    g: int,
    h: int,
)
    requires
        spec_row(parent, own, reactions, row),
        spec_row(parent, own, reactions.push(added), after),
        forall|i: int|
            0 <= i < reactions.len() && spec_counted(parent, own, #[trigger] reactions[i])
                ==> !spec_earlier(added.stamp, reactions[i].stamp),
        0 <= g < row.len(),
        0 <= h < after.len(),
        row[g].key == after[h].key,
    ensures
        after[h].senders@ == row[g].senders@ || (after[h].senders@.len() == row[g].senders@.len()
            + 1 && after[h].senders@.drop_last() == row[g].senders@
            && after[h].senders@.last() as int == reactions.len()),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    let more = reactions.push(added);
    let n = reactions.len() as int;
    let before = |p: usize, q: usize| spec_reaction_before(more, p as int, q as int);
    assert forall|p: usize, q: usize| #[trigger] before(p, q) implies !before(q, p) by {
        lemma_reaction_order(more, p as int, q as int, p as int);
    }
    let s = row[g].senders@;
    let t = after[h].senders@;
    assert forall|j: int, k: int| 0 <= j < k < s.len() implies before(
        #[trigger] s[j],
        #[trigger] s[k],
    ) by {}
    assert forall|x: usize| (x as int) < n implies (t.contains(x) <==> s.contains(x)) by {
        lemma_added_keeps(parent, own, reactions, added, x as int);
    }
    assert forall|x: usize| s.contains(x) implies (x as int) < n by {}
    assert forall|x: usize| t.contains(x) implies (x as int) <= n by {}
    if exists|k: int| 0 <= k < t.len() && t[k] as int == n {
        let k = choose|k: int| 0 <= k < t.len() && t[k] as int == n;
        let z = t[k];
        let u = s.push(z);
        assert forall|j: int, m: int| 0 <= j < m < u.len() implies before(
            #[trigger] u[j],
            #[trigger] u[m],
        ) by {}
        assert forall|x: usize|
            #![trigger t.contains(x)]
            #![trigger u.contains(x)]
            t.contains(x) <==> u.contains(x) by {}
        lemma_one_list(before, t, u);
    } else {
        assert forall|x: usize|
            #![trigger t.contains(x)]
            #![trigger s.contains(x)]
            t.contains(x) <==> s.contains(x) by {}
        lemma_one_list(before, t, s);
    }
}

/// Under a reaction added no earlier than any counted one, the group of a
/// row's key in the row with it starts at the same place.
proof fn lemma_added_first(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    added: ReactionSeen<'_>,
    row: Seq<ReactionGroup>,
    after: Seq<ReactionGroup>,
    g: int,
) -> (h: int)
    requires
        spec_row(parent, own, reactions, row),
        spec_row(parent, own, reactions.push(added), after),
        forall|i: int|
            0 <= i < reactions.len() && spec_counted(parent, own, #[trigger] reactions[i])
                ==> !spec_earlier(added.stamp, reactions[i].stamp),
        0 <= g < row.len(),
    ensures
        0 <= h < after.len(),
        after[h].key == row[g].key,
        row[g].senders@.len() > 0,
        after[h].senders@.len() > 0,
        after[h].senders@[0] == row[g].senders@[0],
{
    let x = row[g].senders@[0] as int;
    let place = lemma_row_place(parent, own, reactions.push(added), after, x);
    lemma_added_group(parent, own, reactions, added, row, after, g, place.0);
    place.0
}

/// A reaction as CE-12 compares it across two lists: its sender, its
/// timestamp and its event ID.
spec fn spec_value(reaction: ReactionSeen<'_>) -> (u64, u64, Seq<u8>) {
    (reaction.sender, reaction.stamp.ts, reaction.stamp.id@)
}

/// The order of reactions that have arrived, by timestamp and then by
/// event ID.
spec fn spec_value_before(v: (u64, u64, Seq<u8>), w: (u64, u64, Seq<u8>)) -> bool {
    v.1 < w.1 || (v.1 == w.1 && spec_id_before(v.2, w.2))
}

/// The reactions at the places of `places`, as CE-12 compares them.
spec fn spec_values(reactions: Seq<ReactionSeen<'_>>, places: Seq<usize>) -> Seq<
    (u64, u64, Seq<u8>),
> {
    places.map_values(|place: usize| spec_value(reactions[place as int]))
}

/// The reactions at the first places of a row's groups, as CE-12 compares
/// them.
spec fn spec_first_values(reactions: Seq<ReactionSeen<'_>>, row: Seq<ReactionGroup>) -> Seq<
    (u64, u64, Seq<u8>),
> {
    row.map_values(|group: ReactionGroup| spec_value(reactions[group.senders@[0] as int]))
}

/// `there` names for each place of `held` a place of `again` with the same
/// reaction.
spec fn spec_same_reactions(
    held: Seq<ReactionSeen<'_>>,
    again: Seq<ReactionSeen<'_>>,
    there: Seq<int>,
) -> bool {
    &&& there.len() == held.len()
    &&& forall|i: int|
        0 <= i < held.len() ==> 0 <= #[trigger] there[i] < again.len() && again[there[i]] == held[i]
}

/// None of the reactions is on its way, and one event ID at one timestamp
/// is one user's reaction with one key.
spec fn spec_told_apart(reactions: Seq<ReactionSeen<'_>>) -> bool {
    &&& forall|i: int| 0 <= i < reactions.len() ==> !(#[trigger] reactions[i]).stamp.pending
    &&& forall|i: int, j: int|
        0 <= i < reactions.len() && 0 <= j < reactions.len() && (#[trigger] reactions[i]).stamp.ts
            == (#[trigger] reactions[j]).stamp.ts && reactions[i].stamp.id@
            == reactions[j].stamp.id@ ==> reactions[i].sender == reactions[j].sender
            && reactions[i].key == reactions[j].key
}

/// Of two reactions that have arrived with another timestamp or ID, the
/// one at a place before the other's is the earlier.
proof fn lemma_before_values(reactions: Seq<ReactionSeen<'_>>, p: int, q: int)
    requires
        !reactions[p].stamp.pending,
        !reactions[q].stamp.pending,
        spec_reaction_before(reactions, p, q),
        !(reactions[p].stamp.ts == reactions[q].stamp.ts && reactions[p].stamp.id@
            == reactions[q].stamp.id@),
    ensures
        spec_value_before(spec_value(reactions[p]), spec_value(reactions[q])),
{
    lemma_ce4_the_order_of_events(reactions[p].stamp, reactions[q].stamp, reactions[p].stamp);
}

/// Within a group of a row of reactions told apart, each reaction is
/// earlier than the next.
proof fn lemma_values_in_order(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    row: Seq<ReactionGroup>,
    g: int,
)
    requires
        spec_row(parent, own, reactions, row),
        spec_told_apart(reactions),
        0 <= g < row.len(),
    ensures
        forall|j: int, k: int|
            0 <= j < k < row[g].senders@.len() ==> spec_value_before(
                #[trigger] spec_values(reactions, row[g].senders@)[j],
                #[trigger] spec_values(reactions, row[g].senders@)[k],
            ),
{
    let values = spec_values(reactions, row[g].senders@);
    assert forall|j: int, k: int| 0 <= j < k < row[g].senders@.len() implies spec_value_before(
        #[trigger] values[j],
        #[trigger] values[k],
    ) by {
        let p = row[g].senders@[j] as int;
        let q = row[g].senders@[k] as int;
        lemma_ce8_one_count_for_a_user_and_key(parent, own, reactions, row, g, j, k);
        lemma_before_values(reactions, p, q);
    }
}

/// The first reactions of a row of reactions told apart: each earlier than
/// the next.
proof fn lemma_first_values_in_order(
    parent: Parent,
    own: u64,
    reactions: Seq<ReactionSeen<'_>>,
    row: Seq<ReactionGroup>,
)
    requires
        spec_row(parent, own, reactions, row),
        spec_told_apart(reactions),
    ensures
        forall|g: int, h: int|
            0 <= g < h < row.len() ==> spec_value_before(
                #[trigger] spec_first_values(reactions, row)[g],
                #[trigger] spec_first_values(reactions, row)[h],
            ),
{
    let values = spec_first_values(reactions, row);
    assert forall|g: int, h: int| 0 <= g < h < row.len() implies spec_value_before(
        #[trigger] values[g],
        #[trigger] values[h],
    ) by {
        let p = row[g].senders@[0] as int;
        let q = row[h].senders@[0] as int;
        lemma_before_values(reactions, p, q);
    }
}

/// A reaction that stands in one list and one that stands in the other,
/// of one user under one key, are the same reaction.
proof fn lemma_standing_agree(
    parent: Parent,
    own: u64,
    held: Seq<ReactionSeen<'_>>,
    again: Seq<ReactionSeen<'_>>,
    there: Seq<int>,
    back: Seq<int>,
    x: int,
    y: int,
)
    requires
        spec_same_reactions(held, again, there),
        spec_same_reactions(again, held, back),
        0 <= x < held.len(),
        0 <= y < again.len(),
        spec_stands(parent, own, held, x),
        spec_stands(parent, own, again, y),
        held[x].sender == again[y].sender,
        held[x].key == again[y].key,
        !held[x].stamp.pending,
    ensures
        spec_value(held[x]) == spec_value(again[y]),
{
    // Each reaction's copy in the other list: each stands, so neither is
    // later than the other's copy.
    let to = there[x];
    let from = back[y];
    lemma_ce4_the_order_of_events(held[x].stamp, again[y].stamp, held[x].stamp);
}

/// A reaction that stands in one list has a place in the other list's row,
/// under its key, of a reaction of its sender that stands there.
proof fn lemma_standing_found(
    parent: Parent,
    own: u64,
    held: Seq<ReactionSeen<'_>>,
    again: Seq<ReactionSeen<'_>>,
    there: Seq<int>,
    other: Seq<ReactionGroup>,
    x: int,
) -> (place: (int, int))
    requires
        spec_row(parent, own, again, other),
        spec_same_reactions(held, again, there),
        0 <= x < held.len(),
        spec_counted(parent, own, held[x]),
    ensures
        0 <= place.0 < other.len(),
        0 <= place.1 < other[place.0].senders@.len(),
        other[place.0].key == held[x].key,
        again[other[place.0].senders@[place.1] as int].sender == held[x].sender,
        spec_stands(parent, own, again, other[place.0].senders@[place.1] as int),
{
    let place = lemma_counted_place(parent, own, again, other, there[x]);
    place
}

/// Under one key, the rows of two lists of the same reactions, told apart,
/// hold the same reactions in the same order.
proof fn lemma_group_values(
    parent: Parent,
    own: u64,
    held: Seq<ReactionSeen<'_>>,
    again: Seq<ReactionSeen<'_>>,
    there: Seq<int>,
    back: Seq<int>,
    one: Seq<ReactionGroup>,
    other: Seq<ReactionGroup>,
    g: int,
    h: int,
)
    requires
        spec_row(parent, own, held, one),
        spec_row(parent, own, again, other),
        spec_same_reactions(held, again, there),
        spec_same_reactions(again, held, back),
        spec_told_apart(held),
        spec_told_apart(again),
        0 <= g < one.len(),
        0 <= h < other.len(),
        one[g].key == other[h].key,
    ensures
        spec_values(held, one[g].senders@) == spec_values(again, other[h].senders@),
{
    let first = spec_values(held, one[g].senders@);
    let second = spec_values(again, other[h].senders@);
    let before = |v: (u64, u64, Seq<u8>), w: (u64, u64, Seq<u8>)| spec_value_before(v, w);
    assert forall|v: (u64, u64, Seq<u8>), w: (u64, u64, Seq<u8>)| #[trigger]
        before(v, w) implies !before(w, v) by {
        lemma_id_order(v.2, w.2, v.2);
    }
    lemma_values_in_order(parent, own, held, one, g);
    lemma_values_in_order(parent, own, again, other, h);
    assert forall|j: int, k: int| 0 <= j < k < first.len() implies before(
        #[trigger] first[j],
        #[trigger] first[k],
    ) by {}
    assert forall|j: int, k: int| 0 <= j < k < second.len() implies before(
        #[trigger] second[j],
        #[trigger] second[k],
    ) by {}
    assert forall|v: (u64, u64, Seq<u8>)|
        #![trigger first.contains(v)]
        #![trigger second.contains(v)]
        first.contains(v) <==> second.contains(v) by {
        if first.contains(v) {
            let j = choose|j: int| 0 <= j < first.len() && first[j] == v;
            let x = one[g].senders@[j] as int;
            let place = lemma_standing_found(parent, own, held, again, there, other, x);
            let y = other[h].senders@[place.1] as int;
            lemma_standing_agree(parent, own, held, again, there, back, x, y);
            assert(second[place.1] == v);
        }
        if second.contains(v) {
            let k = choose|k: int| 0 <= k < second.len() && second[k] == v;
            let y = other[h].senders@[k] as int;
            let place = lemma_standing_found(parent, own, again, held, back, one, y);
            let x = one[g].senders@[place.1] as int;
            lemma_standing_agree(parent, own, again, held, back, there, y, x);
            assert(first[place.1] == v);
        }
    }
    lemma_one_list(before, first, second);
}

/// The group of the other row under the key of a group of this one, with
/// the same reactions.
proof fn lemma_group_values_found(
    parent: Parent,
    own: u64,
    held: Seq<ReactionSeen<'_>>,
    again: Seq<ReactionSeen<'_>>,
    there: Seq<int>,
    back: Seq<int>,
    one: Seq<ReactionGroup>,
    other: Seq<ReactionGroup>,
    g: int,
) -> (h: int)
    requires
        spec_row(parent, own, held, one),
        spec_row(parent, own, again, other),
        spec_same_reactions(held, again, there),
        spec_same_reactions(again, held, back),
        spec_told_apart(held),
        spec_told_apart(again),
        0 <= g < one.len(),
    ensures
        0 <= h < other.len(),
        other[h].key == one[g].key,
        one[g].senders@.len() > 0,
        spec_values(held, one[g].senders@) == spec_values(again, other[h].senders@),
        spec_first_values(held, one)[g] == spec_first_values(again, other)[h],
{
    let x = one[g].senders@[0] as int;
    let place = lemma_standing_found(parent, own, held, again, there, other, x);
    let h = place.0;
    lemma_group_values(parent, own, held, again, there, back, one, other, g, h);
    assert(spec_values(held, one[g].senders@)[0] == spec_values(again, other[h].senders@)[0]);
    h
}

/// The rows of two lists of the same reactions, told apart, have their
/// groups' first reactions in one order.
proof fn lemma_first_values(
    parent: Parent,
    own: u64,
    held: Seq<ReactionSeen<'_>>,
    again: Seq<ReactionSeen<'_>>,
    there: Seq<int>,
    back: Seq<int>,
    one: Seq<ReactionGroup>,
    other: Seq<ReactionGroup>,
)
    requires
        spec_row(parent, own, held, one),
        spec_row(parent, own, again, other),
        spec_same_reactions(held, again, there),
        spec_same_reactions(again, held, back),
        spec_told_apart(held),
        spec_told_apart(again),
    ensures
        spec_first_values(held, one) == spec_first_values(again, other),
{
    let first = spec_first_values(held, one);
    let second = spec_first_values(again, other);
    let before = |v: (u64, u64, Seq<u8>), w: (u64, u64, Seq<u8>)| spec_value_before(v, w);
    assert forall|v: (u64, u64, Seq<u8>), w: (u64, u64, Seq<u8>)| #[trigger]
        before(v, w) implies !before(w, v) by {
        lemma_id_order(v.2, w.2, v.2);
    }
    lemma_first_values_in_order(parent, own, held, one);
    lemma_first_values_in_order(parent, own, again, other);
    assert forall|j: int, k: int| 0 <= j < k < first.len() implies before(
        #[trigger] first[j],
        #[trigger] first[k],
    ) by {}
    assert forall|j: int, k: int| 0 <= j < k < second.len() implies before(
        #[trigger] second[j],
        #[trigger] second[k],
    ) by {}
    assert forall|v: (u64, u64, Seq<u8>)|
        #![trigger first.contains(v)]
        #![trigger second.contains(v)]
        first.contains(v) <==> second.contains(v) by {
        if first.contains(v) {
            let g = choose|g: int| 0 <= g < first.len() && first[g] == v;
            lemma_group_values_found(parent, own, held, again, there, back, one, other, g);
        }
        if second.contains(v) {
            let h = choose|h: int| 0 <= h < second.len() && second[h] == v;
            lemma_group_values_found(parent, own, again, held, back, there, other, one, h);
        }
    }
    lemma_one_list(before, first, second);
}

/// CE-12 for one group: the same key, and the same reactions in the same
/// order, one of them the account's own exactly when one is in the other.
proof fn lemma_ce12_group(
    parent: Parent,
    own: u64,
    held: Seq<ReactionSeen<'_>>,
    again: Seq<ReactionSeen<'_>>,
    there: Seq<int>,
    back: Seq<int>,
    one: Seq<ReactionGroup>,
    other: Seq<ReactionGroup>,
    g: int,
)
    requires
        spec_row(parent, own, held, one),
        spec_row(parent, own, again, other),
        spec_same_reactions(held, again, there),
        spec_same_reactions(again, held, back),
        spec_told_apart(held),
        spec_told_apart(again),
        spec_first_values(held, one) == spec_first_values(again, other),
        0 <= g < one.len(),
    ensures
        one[g].key == other[g].key,
        spec_values(held, one[g].senders@) == spec_values(again, other[g].senders@),
        one[g].mine is Some <==> other[g].mine is Some,
{
    assert(spec_first_values(again, other).len() == other.len());
    assert(spec_first_values(held, one)[g] == spec_first_values(again, other)[g]);
    let x = one[g].senders@[0] as int;
    let y = other[g].senders@[0] as int;
    assert(held[x].key == held[back[y]].key);
    lemma_group_values(parent, own, held, again, there, back, one, other, g, g);
    let first = spec_values(held, one[g].senders@);
    let second = spec_values(again, other[g].senders@);
    assert(second.len() == other[g].senders@.len());
    if let Some(p) = one[g].mine {
        let k = choose|k: int| 0 <= k < one[g].senders@.len() && one[g].senders@[k] == p;
        assert(first[k] == second[k]);
    }
    if let Some(q) = other[g].mine {
        let k = choose|k: int| 0 <= k < other[g].senders@.len() && other[g].senders@[k] == q;
        assert(first[k] == second[k]);
    }
}

} // verus!
