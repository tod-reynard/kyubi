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
        decreases edits.len() - place,
    {
        if valid_edit(parent, own, &edits[place]) {
            let stays = match applied {
                Some(held) => earlier(&edits[place].stamp, &edits[held].stamp),
                None => false,
            };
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
    let mut next: Vec<usize> = Vec::new();
    let mut k: usize = 0;
    let mut put = false;
    while k < order.len()
        decreases order.len() - k,
    {
        if !put && reaction_before(reactions, place, order[k]) {
            next.push(place);
            put = true;
        }
        next.push(order[k]);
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
    let mut senders: Vec<usize> = Vec::new();
    let mut mine: Option<usize> = None;
    let mut k: usize = 0;
    while k < order.len()
        decreases order.len() - k,
    {
        let place = order[k];
        if reactions[place].key == key {
            senders.push(place);
            if reactions[place].sender == own {
                mine = Some(place);
            }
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
        decreases reactions.len() - place,
    {
        if stands(parent, own, reactions, place) {
            order = placed(reactions, order.as_slice(), place);
        }
        place += 1;
    }
    let places = order.as_slice();
    let mut row: Vec<ReactionGroup> = Vec::new();
    let mut k: usize = 0;
    while k < places.len()
        decreases places.len() - k,
    {
        let key = reactions[places[k]].key;
        if !key_met(reactions, places, k, key) {
            row.push(group_of(reactions, places, own, key));
        }
        k += 1;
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
}

} // verus!
