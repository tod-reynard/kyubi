// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Image packs (D510, D511): which are listed and in which order, what an
//! image of one is for, what a custom emoji in a message is called, and when a
//! room's packs are asked for again.
//!
//! Component 118 of [verification.md](../../../docs/verification.md),
//! properties IP-1 to IP-7. The shell gives each room and each state key a
//! number of its own, so no identifier comes in here. A picture's name is a
//! stranger's text: the answer says where in it the name stands, and nothing
//! here is written to a log.
use vstd::prelude::*;

verus! {

/// One sight of an image pack: a place it was found in, under one of the two
/// names its event may have.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PackSeen {
    /// The shell's number for the room the pack is of. The account's own pack
    /// has one that no room has.
    pub room: u64,
    /// The shell's number for its state key. With `room` it says which pack
    /// this is.
    pub key: u64,
    /// How near the pack is here: 0 the account's own, 1 enabled for every
    /// room, 2 the room's, 3 and up the spaces', the nearest first.
    pub place: u32,
    /// Whether it came under the proposal's older event name.
    pub older: bool,
}

/// What an image, or a whole pack, says it is for. Neither set means that it
/// says nothing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PackUse {
    /// In a message's text and as a reaction.
    pub emoji: bool,
    /// As a sticker.
    pub stickers: bool,
}

/// Where the name of a custom emoji stands, from the byte `from` up to the
/// byte `to`, which is not part of it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PictureName {
    /// In the `title`.
    Title {
        /// The first byte of the name.
        from: usize,
        /// The byte behind its last.
        to: usize,
    },
    /// In the `alt`: the title has none.
    Alt {
        /// The first byte of the name.
        from: usize,
        /// The byte behind its last.
        to: usize,
    },
    /// Neither has one.
    Unnamed,
}

/// How long a room's packs are not asked for again, in milliseconds (D511).
pub const PACKS_ASK_MS: u64 = 600_000;

/// IP-1. Whether two entries are of one pack.
pub open spec fn spec_same_pack(a: PackSeen, b: PackSeen) -> bool {
    a.room == b.room && a.key == b.key
}

/// IP-2. The entry that gives a pack its place, by a walk over the entries:
/// one that is nearer than the best so far takes over, one as near does not.
pub closed spec fn spec_placed(seen: Seq<PackSeen>, pack: PackSeen) -> Option<int>
    decreases seen.len(),
{
    if seen.len() == 0 {
        None
    } else {
        let before = spec_placed(seen.drop_last(), pack);
        if !spec_same_pack(seen.last(), pack) {
            before
        } else {
            match before {
                None => Some(seen.len() - 1),
                Some(at) => if seen.last().place < seen[at].place {
                    Some(seen.len() - 1)
                } else {
                    before
                },
            }
        }
    }
}

/// IP-3. The entry a pack is listed by, by a walk over the entries: the first
/// one, until one under the specification's name takes over from an older one.
pub closed spec fn spec_shown(seen: Seq<PackSeen>, pack: PackSeen) -> Option<int>
    decreases seen.len(),
{
    if seen.len() == 0 {
        None
    } else {
        let before = spec_shown(seen.drop_last(), pack);
        if !spec_same_pack(seen.last(), pack) {
            before
        } else {
            match before {
                None => Some(seen.len() - 1),
                Some(at) => if seen[at].older && !seen.last().older {
                    Some(seen.len() - 1)
                } else {
                    before
                },
            }
        }
    }
}

/// IP-2. Whether the pack of the entry `i` is listed before that of `j`, by
/// the entries that give the two their places.
pub closed spec fn spec_placed_before(seen: Seq<PackSeen>, i: int, j: int) -> bool {
    match (spec_placed(seen, seen[i]), spec_placed(seen, seen[j])) {
        (Some(a), Some(b)) => seen[a].place < seen[b].place || (seen[a].place == seen[b].place && a
            < b),
        _ => false,
    }
}

/// IP-2 and IP-3, by the walks: each pack is listed by the entry
/// [`spec_shown`] finds, in the order of [`spec_placed_before`].
pub closed spec fn spec_walked(seen: Seq<PackSeen>, list: Seq<usize>) -> bool {
    &&& forall|k: int|
        0 <= k < list.len() ==> spec_shown(seen, seen[#[trigger] list[k] as int]) == Some(
            list[k] as int,
        )
    &&& forall|k: int, l: int|
        #![trigger list[k], list[l]]
        0 <= k < l < list.len() ==> spec_placed_before(seen, list[k] as int, list[l] as int)
}

/// IP-1. Whether the pack of the entry `i` is in the list.
pub open spec fn spec_is_listed(seen: Seq<PackSeen>, list: Seq<usize>, i: int) -> bool {
    exists|k: int| 0 <= k < list.len() && spec_same_pack(seen[#[trigger] list[k] as int], seen[i])
}

/// IP-1, in the terms of the entries: the list holds entries, one of every
/// pack that was seen and never two of one pack.
pub open spec fn spec_each_once(seen: Seq<PackSeen>, list: Seq<usize>) -> bool {
    &&& forall|k: int| 0 <= k < list.len() ==> (#[trigger] list[k]) < seen.len()
    &&& forall|i: int| 0 <= i < seen.len() ==> #[trigger] spec_is_listed(seen, list, i)
    &&& forall|k: int, l: int|
        #![trigger list[k], list[l]]
        0 <= k < l < list.len() ==> !spec_same_pack(seen[list[k] as int], seen[list[l] as int])
}

/// IP-2, in the terms of the entries: some entry of the pack of `i` is nearer
/// than every entry of the pack of `j`, or as near and before it.
pub open spec fn spec_nearer(seen: Seq<PackSeen>, i: int, j: int) -> bool {
    exists|a: int|
        #![trigger seen[a]]
        0 <= a < seen.len() && spec_same_pack(seen[a], seen[i]) && forall|b: int|
            #![trigger seen[b]]
            0 <= b < seen.len() && spec_same_pack(seen[b], seen[j]) ==> seen[a].place
                < seen[b].place || (seen[a].place == seen[b].place && a < b)
}

/// IP-2, in the terms of the entries: every pack in the list is nearer than
/// those behind it.
pub open spec fn spec_nearest_first(seen: Seq<PackSeen>, list: Seq<usize>) -> bool {
    forall|k: int, l: int|
        #![trigger list[k], list[l]]
        0 <= k < l < list.len() ==> spec_nearer(seen, list[k] as int, list[l] as int)
}

/// IP-3, in the terms of the entries: `at` is its pack's first entry under
/// the specification's name, or its first entry where all are older ones.
pub open spec fn spec_best_of_pack(seen: Seq<PackSeen>, at: int) -> bool {
    forall|j: int|
        #![trigger seen[j]]
        0 <= j < seen.len() && spec_same_pack(seen[j], seen[at]) ==> if seen[at].older {
            seen[j].older && at <= j
        } else {
            seen[j].older || at <= j
        }
}

/// IP-1 to IP-3, in the terms of the entries.
pub open spec fn spec_listing(seen: Seq<PackSeen>, list: Seq<usize>) -> bool {
    &&& spec_each_once(seen, list)
    &&& spec_nearest_first(seen, list)
    &&& forall|k: int| 0 <= k < list.len() ==> spec_best_of_pack(seen, #[trigger] list[k] as int)
}

/// IP-4. What an image is for: what it says itself, or else what its pack
/// says, or else both.
pub closed spec fn spec_image_use(image: PackUse, pack: PackUse) -> PackUse {
    if image.emoji || image.stickers {
        image
    } else if pack.emoji || pack.stickers {
        pack
    } else {
        PackUse { emoji: true, stickers: true }
    }
}

/// IP-5. Whether a byte is cut off a name's ends: a colon, or ASCII white
/// space as HTML has it.
pub closed spec fn spec_cut_off(byte: u8) -> bool {
    byte == 0x3a || byte == 0x20 || byte == 0x09 || byte == 0x0a || byte == 0x0c || byte == 0x0d
}

/// IP-5. How many bytes are cut off the start of a text.
pub closed spec fn spec_name_from(text: Seq<u8>) -> int
    decreases text.len(),
{
    if text.len() == 0 || !spec_cut_off(text[0]) {
        0
    } else {
        1 + spec_name_from(text.drop_first())
    }
}

/// IP-5. Where the bytes that are cut off the end of a text begin.
pub closed spec fn spec_name_to(text: Seq<u8>) -> int
    decreases text.len(),
{
    if text.len() == 0 || !spec_cut_off(text.last()) {
        text.len() as int
    } else {
        spec_name_to(text.drop_last())
    }
}

/// IP-5. Where a custom emoji's name stands.
pub closed spec fn spec_picture_name(title: Seq<u8>, alt: Seq<u8>) -> PictureName {
    if spec_name_from(title) < spec_name_to(title) {
        PictureName::Title {
            from: spec_name_from(title) as usize,
            to: spec_name_to(title) as usize,
        }
    } else if spec_name_from(alt) < spec_name_to(alt) {
        PictureName::Alt { from: spec_name_from(alt) as usize, to: spec_name_to(alt) as usize }
    } else {
        PictureName::Unnamed
    }
}

/// IP-5, in literal terms: a colon, a space, or one of the control characters
/// from the tab to the carriage return but for the vertical tab.
pub open spec fn spec_colon_or_space(byte: u8) -> bool {
    byte == 0x3a || byte == 0x20 || (0x09 <= byte <= 0x0d && byte != 0x0b)
}

/// IP-5, in literal terms: nothing but colons and white space, or nothing.
pub open spec fn spec_nothing_left(text: Seq<u8>) -> bool {
    forall|i: int| 0 <= i < text.len() ==> spec_colon_or_space(#[trigger] text[i])
}

/// IP-5, in literal terms: `from` up to `to` is not empty, begins and ends
/// with neither a colon nor white space, and nothing else stands around it.
pub open spec fn spec_name_at(text: Seq<u8>, from: usize, to: usize) -> bool {
    &&& from < to <= text.len()
    &&& !spec_colon_or_space(text[from as int])
    &&& !spec_colon_or_space(text[to - 1])
    &&& forall|i: int| 0 <= i < from ==> spec_colon_or_space(#[trigger] text[i])
    &&& forall|i: int| to <= i < text.len() ==> spec_colon_or_space(#[trigger] text[i])
}

/// IP-5. Whether everything outside `from` up to `to` is ASCII. Where the
/// text is UTF-8, both are then character boundaries, so a `str` may be cut
/// there.
pub open spec fn spec_ascii_around(text: Seq<u8>, from: usize, to: usize) -> bool {
    forall|i: int| 0 <= i < from || to <= i < text.len() ==> (#[trigger] text[i]) < 0x80
}

/// IP-6. Whether a room's packs are asked for.
pub closed spec fn spec_packs_due(asked: Option<u64>, now: u64) -> bool {
    match asked {
        None => true,
        Some(at) => now < at || now - at >= PACKS_ASK_MS,
    }
}

/// What [`spec_placed`] finds, in the terms of the entries: the pack's nearest
/// entry, and of those as near the first.
proof fn lemma_placed(seen: Seq<PackSeen>, pack: PackSeen)
    ensures
        match spec_placed(seen, pack) {
            None => forall|j: int|
                0 <= j < seen.len() ==> !spec_same_pack(#[trigger] seen[j], pack),
            Some(at) => 0 <= at < seen.len() && spec_same_pack(seen[at], pack) && forall|j: int|
                0 <= j < seen.len() && spec_same_pack(#[trigger] seen[j], pack) ==> seen[at].place
                    < seen[j].place || (seen[at].place == seen[j].place && at <= j),
        },
    decreases seen.len(),
{
    if seen.len() > 0 {
        let before = seen.drop_last();
        lemma_placed(before, pack);
        assert forall|j: int| 0 <= j < seen.len() - 1 implies seen[j] == before[j] by {}
    }
}

/// What [`spec_shown`] finds, in the terms of the entries: one of the pack
/// that is [`spec_best_of_pack`].
proof fn lemma_shown(seen: Seq<PackSeen>, pack: PackSeen)
    ensures
        match spec_shown(seen, pack) {
            None => forall|j: int|
                0 <= j < seen.len() ==> !spec_same_pack(#[trigger] seen[j], pack),
            Some(at) => 0 <= at < seen.len() && spec_same_pack(seen[at], pack) && spec_best_of_pack(
                seen,
                at,
            ),
        },
    decreases seen.len(),
{
    if seen.len() > 0 {
        let before = seen.drop_last();
        lemma_shown(before, pack);
        assert forall|j: int| 0 <= j < seen.len() - 1 implies seen[j] == before[j] by {}
    }
}

/// Two entries of one pack have one place and are listed by one entry.
proof fn lemma_one_pack(seen: Seq<PackSeen>, a: PackSeen, b: PackSeen)
    requires
        spec_same_pack(a, b),
    ensures
        spec_placed(seen, a) == spec_placed(seen, b),
        spec_shown(seen, a) == spec_shown(seen, b),
    decreases seen.len(),
{
    if seen.len() > 0 {
        lemma_one_pack(seen.drop_last(), a, b);
    }
}

/// `order` holds those of the first `n` entries that give a pack its place,
/// the nearest first, and as near ones as they stand in `seen`.
spec fn spec_in_order(seen: Seq<PackSeen>, order: Seq<usize>, n: int) -> bool {
    &&& forall|k: int|
        0 <= k < order.len() ==> (#[trigger] order[k]) < n && spec_placed(
            seen,
            seen[order[k] as int],
        ) == Some(order[k] as int)
    &&& forall|k: int, l: int|
        #![trigger order[k], order[l]]
        0 <= k < l < order.len() ==> seen[order[k] as int].place < seen[order[l] as int].place || (
        seen[order[k] as int].place == seen[order[l] as int].place && order[k] < order[l])
    &&& forall|i: int|
        0 <= i < n && #[trigger] spec_placed(seen, seen[i]) == Some(i) ==> spec_holds(order, i)
}

/// Whether `i` is in the order.
spec fn spec_holds(order: Seq<usize>, i: int) -> bool {
    exists|k: int| 0 <= k < order.len() && #[trigger] order[k] == i
}

/// The entry `i` goes into the order behind those as near or nearer.
proof fn lemma_inserted(
    seen: Seq<PackSeen>,
    before: Seq<usize>,
    after: Seq<usize>,
    at: int,
    i: usize,
)
    requires
        i < seen.len(),
        0 <= at <= before.len(),
        after.len() == before.len() + 1,
        after[at] == i,
        forall|k: int| 0 <= k < at ==> #[trigger] after[k] == before[k],
        forall|k: int| at < k < after.len() ==> #[trigger] after[k] == before[k - 1],
        spec_in_order(seen, before, i as int),
        spec_placed(seen, seen[i as int]) == Some(i as int),
        forall|k: int|
            0 <= k < at ==> seen[#[trigger] before[k] as int].place <= seen[i as int].place,
        at < before.len() ==> seen[before[at] as int].place > seen[i as int].place,
    ensures
        spec_in_order(seen, after, i + 1),
{
    hide(spec_placed);
    assert forall|j: int|
        0 <= j < i + 1 && #[trigger] spec_placed(seen, seen[j]) == Some(j) implies spec_holds(
        after,
        j,
    ) by {
        if j < i {
            assert(spec_holds(before, j));
            let k = choose|k: int| 0 <= k < before.len() && #[trigger] before[k] == j;
            assert(after[if k < at {
                k
            } else {
                k + 1
            }] == j);
        }
    }
}

/// The entries that show the packs, in the order of those that place them,
/// are the answer.
proof fn lemma_listing(seen: Seq<PackSeen>, order: Seq<usize>, list: Seq<usize>)
    requires
        spec_in_order(seen, order, seen.len() as int),
        list.len() == order.len(),
        forall|k: int|
            0 <= k < list.len() ==> spec_shown(seen, seen[order[k] as int]) == Some(
                #[trigger] list[k] as int,
            ),
    ensures
        spec_walked(seen, list),
        spec_listing(seen, list),
{
    assert forall|k: int| 0 <= k < list.len() implies {
        &&& (#[trigger] list[k]) < seen.len()
        &&& order[k] < seen.len()
        &&& spec_same_pack(seen[list[k] as int], seen[order[k] as int])
        &&& spec_best_of_pack(seen, list[k] as int)
        &&& spec_shown(seen, seen[list[k] as int]) == Some(list[k] as int)
        &&& spec_placed(seen, seen[list[k] as int]) == Some(order[k] as int)
    } by {
        lemma_shown(seen, seen[order[k] as int]);
        lemma_one_pack(seen, seen[list[k] as int], seen[order[k] as int]);
    }
    assert forall|i: int| 0 <= i < seen.len() implies #[trigger] spec_is_listed(seen, list, i) by {
        lemma_placed(seen, seen[i]);
        let at = spec_placed(seen, seen[i])->Some_0;
        lemma_one_pack(seen, seen[at], seen[i]);
        let k = choose|k: int| 0 <= k < order.len() && #[trigger] order[k] == at;
        assert(spec_same_pack(seen[list[k] as int], seen[i]));
    }
    assert forall|k: int, l: int| #![trigger list[k], list[l]] 0 <= k < l < list.len() implies {
        &&& !spec_same_pack(seen[list[k] as int], seen[list[l] as int])
        &&& spec_nearer(seen, list[k] as int, list[l] as int)
    } by {
        if spec_same_pack(seen[list[k] as int], seen[list[l] as int]) {
            lemma_one_pack(seen, seen[list[k] as int], seen[list[l] as int]);
        }
        lemma_placed(seen, seen[list[l] as int]);
    }
}

/// Whether two entries are of one pack.
fn is_same_pack(a: PackSeen, b: PackSeen) -> (r: bool)
    ensures
        r == spec_same_pack(a, b),
{
    a.room == b.room && a.key == b.key
}

/// Whether the entry `at` gives its pack its place: none of the pack is
/// nearer, and none before it as near.
fn gives_place(seen: &[PackSeen], at: usize) -> (r: bool)
    requires
        at < seen.len(),
    ensures
        r <==> spec_placed(seen@, seen[at as int]) == Some(at as int),
{
    proof {
        lemma_placed(seen@, seen[at as int]);
    }
    let mut j: usize = 0;
    while j < seen.len()
        invariant
            j <= seen.len(),
            at < seen.len(),
            forall|k: int|
                0 <= k < j && spec_same_pack(#[trigger] seen[k], seen[at as int])
                    ==> seen[at as int].place < seen[k].place || (seen[at as int].place
                    == seen[k].place && at <= k),
        decreases seen.len() - j,
    {
        if is_same_pack(seen[j], seen[at]) && (seen[j].place < seen[at].place || (seen[j].place
            == seen[at].place && j < at)) {
            proof {
                lemma_placed(seen@, seen[at as int]);
            }
            return false;
        }
        j += 1;
    }
    true
}

/// The entry that the pack of the entry `at` is listed by.
fn shown_by(seen: &[PackSeen], at: usize) -> (r: usize)
    requires
        at < seen.len(),
    ensures
        spec_shown(seen@, seen[at as int]) == Some(r as int),
{
    proof {
        lemma_shown(seen@, seen[at as int]);
    }
    let mut first: usize = at;
    let mut j: usize = 0;
    while j < seen.len()
        invariant
            j <= seen.len(),
            at < seen.len(),
            first < seen.len(),
            spec_same_pack(seen[first as int], seen[at as int]),
            first < j || first == at,
            forall|k: int|
                0 <= k < j && spec_same_pack(#[trigger] seen[k], seen[at as int])
                    ==> if seen[first as int].older {
                    seen[k].older && first <= k
                } else {
                    seen[k].older || first <= k
                },
        decreases seen.len() - j,
    {
        if is_same_pack(seen[j], seen[at]) && ((seen[first].older && !seen[j].older) || (
        seen[first].older == seen[j].older && j < first)) {
            first = j;
        }
        j += 1;
    }
    first
}

/// Decides which packs are listed and in what order (D511). The answer holds
/// indices into `seen`.
///
/// - IP-1: every pack that was seen is listed exactly once.
/// - IP-2: a pack stands where its nearest entry puts it, whichever name that
///   came under, and of packs as near the one whose first such entry stands
///   first in `seen` is first.
/// - IP-3: a pack is listed by its first entry under the specification's
///   name, or by its first entry where all came under the older one.
/// - IP-7: the function has no precondition and never panics.
pub fn pack_list(seen: &[PackSeen]) -> (list: Vec<usize>)
    ensures
        spec_walked(seen@, list@),
        spec_listing(seen@, list@),
{
    let mut order: Vec<usize> = Vec::new();
    let mut i: usize = 0;
    while i < seen.len()
        invariant
            i <= seen.len(),
            spec_in_order(seen@, order@, i as int),
        decreases seen.len() - i,
    {
        if gives_place(seen, i) {
            let mut at: usize = 0;
            while at < order.len() && seen[order[at]].place <= seen[i].place
                invariant
                    i < seen.len(),
                    at <= order.len(),
                    spec_in_order(seen@, order@, i as int),
                    forall|k: int|
                        0 <= k < at ==> seen[#[trigger] order[k] as int].place
                            <= seen[i as int].place,
                decreases order.len() - at,
            {
                at += 1;
            }
            proof {
                lemma_inserted(seen@, order@, order@.insert(at as int, i), at as int, i);
            }
            order.insert(at, i);
        }
        i += 1;
    }
    let mut list: Vec<usize> = Vec::new();
    let mut n: usize = 0;
    while n < order.len()
        invariant
            n <= order.len(),
            list.len() == n,
            spec_in_order(seen@, order@, seen@.len() as int),
            forall|k: int|
                0 <= k < n ==> spec_shown(seen@, seen[order[k] as int]) == Some(
                    #[trigger] list[k] as int,
                ),
        decreases order.len() - n,
    {
        list.push(shown_by(seen, order[n]));
        n += 1;
    }
    proof {
        lemma_listing(seen@, order@, list@);
    }
    list
}

/// Decides what an image of a pack is for (D511): an emoji, a sticker or both.
///
/// - IP-4: what the image says, or else what its pack says, or else both.
/// - IP-7: the function has no precondition and never panics.
pub fn image_use(image: PackUse, pack: PackUse) -> (r: PackUse)
    ensures
        r == spec_image_use(image, pack),
        // IP-4, by each use: the pack is heard only where the image says
        // nothing, and one use alone in either shuts out the other.
        r.emoji <==> image.emoji || (!image.stickers && (pack.emoji || !pack.stickers)),
        r.stickers <==> image.stickers || (!image.emoji && (pack.stickers || !pack.emoji)),
{
    if image.emoji || image.stickers {
        image
    } else if pack.emoji || pack.stickers {
        pack
    } else {
        PackUse { emoji: true, stickers: true }
    }
}

/// Where the two walks of IP-5 end, in the terms of the bytes: all before the
/// one and behind the other is cut off, and what they stop at is not.
proof fn lemma_walks(text: Seq<u8>)
    ensures
        0 <= spec_name_from(text) <= text.len(),
        0 <= spec_name_to(text) <= text.len(),
        forall|i: int| 0 <= i < spec_name_from(text) ==> spec_cut_off(#[trigger] text[i]),
        forall|i: int| spec_name_to(text) <= i < text.len() ==> spec_cut_off(#[trigger] text[i]),
        spec_name_from(text) < text.len() ==> !spec_cut_off(text[spec_name_from(text)]),
        spec_name_to(text) > 0 ==> !spec_cut_off(text[spec_name_to(text) - 1]),
    decreases text.len(),
{
    if text.len() > 0 {
        let rest = text.drop_first();
        lemma_walks(rest);
        assert forall|i: int| 1 <= i < text.len() implies #[trigger] text[i] == rest[i - 1] by {}
        let before = text.drop_last();
        lemma_walks(before);
        assert forall|i: int| 0 <= i < text.len() - 1 implies #[trigger] text[i] == before[i] by {}
    }
}

/// Whether a byte is cut off a name's ends.
fn is_cut_off(byte: u8) -> (r: bool)
    ensures
        r == spec_cut_off(byte),
{
    matches!(byte, 0x3a | 0x20 | 0x09 | 0x0a | 0x0c | 0x0d)
}

/// Where the name in a text stands, if it holds one.
fn name_in(text: &[u8]) -> (r: Option<(usize, usize)>)
    ensures
        match r {
            Some((from, to)) => {
                &&& from == spec_name_from(text@)
                &&& to == spec_name_to(text@)
                &&& spec_name_at(text@, from, to)
            },
            None => spec_name_from(text@) >= spec_name_to(text@) && spec_nothing_left(text@),
        },
{
    proof {
        lemma_walks(text@);
    }
    let mut from: usize = 0;
    while from < text.len() && is_cut_off(text[from])
        invariant
            from <= text.len(),
            forall|i: int| 0 <= i < from ==> spec_cut_off(#[trigger] text[i]),
        decreases text.len() - from,
    {
        from += 1;
    }
    let mut to: usize = text.len();
    while to > from && is_cut_off(text[to - 1])
        invariant
            from <= to <= text.len(),
            forall|i: int| to <= i < text.len() ==> spec_cut_off(#[trigger] text[i]),
        decreases to,
    {
        to -= 1;
    }
    if from < to {
        Some((from, to))
    } else {
        None
    }
}

/// Decides what a custom emoji in a message is called (D510): where in the
/// `title` of its `img`, or else in its `alt`, both given as UTF-8, the name
/// stands.
///
/// - IP-5: the title without the colons and the ASCII white space at its ends,
///   or else, where nothing is left of it, the alt without them, or else no
///   name. What is left out of the text is ASCII, so the two places are
///   character boundaries.
/// - IP-7: the function has no precondition and never panics.
pub fn picture_name(title: &[u8], alt: &[u8]) -> (r: PictureName)
    ensures
        r == spec_picture_name(title@, alt@),
        // IP-5, each answer in the terms of the bytes.
        r matches PictureName::Title { from, to } ==> {
            &&& spec_name_at(title@, from, to)
            &&& spec_ascii_around(title@, from, to)
        },
        r matches PictureName::Alt { from, to } ==> {
            &&& spec_nothing_left(title@)
            &&& spec_name_at(alt@, from, to)
            &&& spec_ascii_around(alt@, from, to)
        },
        r is Unnamed ==> spec_nothing_left(title@) && spec_nothing_left(alt@),
{
    if let Some((from, to)) = name_in(title) {
        PictureName::Title { from, to }
    } else if let Some((from, to)) = name_in(alt) {
        PictureName::Alt { from, to }
    } else {
        PictureName::Unnamed
    }
}

/// Decides whether the packs of a room are asked for (D511). `asked` is when
/// they last were, whatever came of it, and `now` the time, both in
/// milliseconds on one clock.
///
/// - IP-6: they are when they never were, when that is ten minutes ago or
///   more, and when the clock went back since.
/// - IP-7: the function has no precondition and never panics.
pub fn packs_due(asked: Option<u64>, now: u64) -> (due: bool)
    ensures
        due == spec_packs_due(asked, now),
        // IP-6. They are not exactly in the ten minutes from the last time.
        asked is None ==> due,
        asked matches Some(at) ==> (!due <==> at <= now < at + 600_000),
{
    match asked {
        None => true,
        Some(at) => now < at || now - at >= PACKS_ASK_MS,
    }
}

/// IP-1 to IP-3, a worked example. The room's pack (7, 1), the pack (9, 1)
/// that the older name enables for every room and that a space has under the
/// specification's, the account's own (1, 0), the room's (7, 1) again under
/// the older name, and the room's (7, 2) under the older name alone.
pub open spec fn spec_example() -> Seq<PackSeen> {
    seq![
        PackSeen { room: 7, key: 1, place: 2, older: false },
        PackSeen { room: 9, key: 1, place: 1, older: true },
        PackSeen { room: 9, key: 1, place: 3, older: false },
        PackSeen { room: 1, key: 0, place: 0, older: false },
        PackSeen { room: 7, key: 1, place: 2, older: true },
        PackSeen { room: 7, key: 2, place: 2, older: true },
    ]
}

/// IP-1 to IP-3, by example: the account's own pack, the enabled one by its
/// entry of the space, the room's by its first entry, and the room's other.
/// Not the enabled one where its space stands (IP-2), nor by its older entry
/// (IP-3), nor without the pack that has the older name alone (IP-1).
pub proof fn lemma_ip1_to_ip3_by_example()
    ensures
        spec_listing(spec_example(), seq![3usize, 2, 0, 5]),
        spec_walked(spec_example(), seq![3usize, 2, 0, 5]),
        !spec_listing(spec_example(), seq![3usize, 0, 5, 2]),
        !spec_listing(spec_example(), seq![3usize, 1, 0, 5]),
        !spec_listing(spec_example(), seq![3usize, 2, 0]),
{
    hide(spec_placed);
    hide(spec_shown);
    let seen = spec_example();
    assert forall|i: int|
        #![trigger spec_placed(seen, seen[i])]
        #![trigger spec_shown(seen, seen[i])]
        0 <= i < 6 implies {
        &&& spec_placed(seen, seen[i]) == Some(seq![0int, 1, 1, 3, 0, 5][i])
        &&& spec_shown(seen, seen[i]) == Some(seq![0int, 2, 2, 3, 0, 5][i])
    } by {
        lemma_placed(seen, seen[i]);
        lemma_shown(seen, seen[i]);
        assert(seen[0].place == 2 && seen[1].place == 1 && seen[2].place == 3);
        assert(seen[3].place == 0 && seen[4].place == 2 && seen[5].place == 2);
    }
    lemma_listing(seen, seq![3usize, 1, 0, 5], seq![3usize, 2, 0, 5]);
    let far = seq![3usize, 0, 5, 2];
    assert(!spec_nearer(seen, far[1] as int, far[3] as int)) by {
        assert(seen[1].place == 1);
    }
    let older = seq![3usize, 1, 0, 5];
    assert(!spec_best_of_pack(seen, older[1] as int)) by {
        assert(!seen[2].older);
    }
    assert(!spec_is_listed(seen, seq![3usize, 2, 0], 5));
}

/// IP-2, by example: of two packs as near, the one seen first stands first,
/// also where the entry it is listed by came after the other pack.
pub proof fn lemma_ip2_as_near_by_example()
    ensures
        ({
            let seen = seq![
                PackSeen { room: 4, key: 0, place: 2, older: true },
                PackSeen { room: 4, key: 1, place: 2, older: false },
                PackSeen { room: 4, key: 0, place: 2, older: false },
            ];
            &&& spec_listing(seen, seq![2usize, 1])
            &&& spec_walked(seen, seq![2usize, 1])
            &&& !spec_listing(seen, seq![1usize, 2])
        }),
{
    let seen = seq![
        PackSeen { room: 4, key: 0, place: 2, older: true },
        PackSeen { room: 4, key: 1, place: 2, older: false },
        PackSeen { room: 4, key: 0, place: 2, older: false },
    ];
    assert forall|i: int|
        #![trigger spec_placed(seen, seen[i])]
        #![trigger spec_shown(seen, seen[i])]
        0 <= i < 3 implies {
        &&& spec_placed(seen, seen[i]) == Some(seq![0int, 1, 0][i])
        &&& spec_shown(seen, seen[i]) == Some(seq![2int, 1, 2][i])
    } by {
        lemma_placed(seen, seen[i]);
        lemma_shown(seen, seen[i]);
    }
    lemma_listing(seen, seq![0usize, 1], seq![2usize, 1]);
    let swapped = seq![1usize, 2];
    assert(!spec_nearer(seen, swapped[0] as int, swapped[1] as int)) by {
        assert(seen[0].place == 2);
    }
}

/// IP-5, by example: `:fox:` is "fox"; ` a:b ` keeps the colon within; `: :`
/// has no name, so the alt `fox` gives it; a no-break space is not cut off;
/// and with neither there is none.
pub proof fn lemma_ip5_by_example()
    ensures
        spec_picture_name(seq![0x3au8, 0x66, 0x6f, 0x78, 0x3a], Seq::<u8>::empty()) == (
        PictureName::Title { from: 1, to: 4 }),
        spec_picture_name(seq![0x20u8, 0x61, 0x3a, 0x62, 0x20], seq![0x66u8]) == (
        PictureName::Title { from: 1, to: 4 }),
        spec_picture_name(seq![0x3au8, 0x20, 0x3a], seq![0x66u8, 0x6f, 0x78]) == (PictureName::Alt {
            from: 0,
            to: 3,
        }),
        spec_picture_name(seq![0xc2u8, 0xa0], seq![0x66u8]) == (PictureName::Title {
            from: 0,
            to: 2,
        }),
        spec_picture_name(Seq::<u8>::empty(), Seq::<u8>::empty()) is Unnamed,
{
    reveal_with_fuel(spec_name_from, 6);
    reveal_with_fuel(spec_name_to, 6);
}

/// IP-6, in values: asked at 1,000, the packs are not due at once nor at
/// 600,999, and are at 601,000 and at 999; and none of it at the clock's end.
pub proof fn lemma_ip6_in_values()
    ensures
        !spec_packs_due(Some(1_000), 1_000),
        !spec_packs_due(Some(1_000), 600_999),
        spec_packs_due(Some(1_000), 601_000),
        spec_packs_due(Some(1_000), 999),
        spec_packs_due(None, 0),
        !spec_packs_due(Some(u64::MAX), u64::MAX),
{
}

} // verus!
