// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a copy of a message's text is made of, when some of it is a masked
//! spoiler (D207): what is copied is what is shown.
//!
//! Component 86 of [verification.md](../../../docs/verification.md),
//! properties PC-1 to PC-9.
//!
//! [`copied_pieces`] takes the stretch of one drawn block that is copied, as
//! byte offsets into the block's text, and the block's masked stretches, and
//! answers the pieces the copy is made of, in order. The shell copies the
//! bytes of a text piece and writes "(spoiler)" for a masked one, so no text
//! piece holds an offset that any mask hides, whatever the masks are.
use core::ops::Range;
use vstd::prelude::*;

verus! {

/// Whether the offset `at` is in the stretch from `from` up to and without
/// `to`.
pub closed spec fn spec_in(from: usize, to: usize, at: int) -> bool {
    from <= at < to
}

/// PC-1 and PC-2. Whether some mask hides the offset `at`: it starts at or
/// before it and ends after it. A mask that ends where it starts, or before
/// it, hides nothing.
pub closed spec fn spec_masked(masks: Seq<Range<usize>>, at: int) -> bool {
    exists|i: int| 0 <= i < masks.len() && (#[trigger] masks[i]).start <= at < masks[i].end
}

/// PC-5. Whether a mask that hides something starts at the offset `at`.
pub closed spec fn spec_mask_starts(masks: Seq<Range<usize>>, at: int) -> bool {
    exists|i: int|
        0 <= i < masks.len() && (#[trigger] masks[i]).start == at && masks[i].start < masks[i].end
}

/// PC-5. Whether a copy is cut at the offset `at`, between the offset before
/// it and itself: a mask starts there, or the text goes on there after a
/// mask.
pub closed spec fn spec_cut(masks: Seq<Range<usize>>, at: int) -> bool {
    spec_mask_starts(masks, at) || (spec_masked(masks, at - 1) && !spec_masked(masks, at))
}

/// PC-1 to PC-5. Whether `pieces` is what a copy of the stretch from `from`
/// up to `to` is made of under these masks: nothing when the stretch holds
/// nothing; otherwise pieces that each hold something, the first from the
/// stretch's start, each next one from the end of the one before, and the
/// last up to the stretch's end, cut exactly where [`spec_cut`] says, and
/// each masked exactly when its first offset is.
pub closed spec fn spec_copied(
    from: usize,
    to: usize,
    masks: Seq<Range<usize>>,
    pieces: Seq<Piece>,
) -> bool {
    if from >= to {
        pieces.len() == 0
    } else {
        &&& pieces.len() > 0
        &&& pieces[0].from == from
        &&& pieces[pieces.len() - 1].to == to
        &&& forall|k: int|
            0 <= k < pieces.len() ==> {
                &&& (#[trigger] pieces[k]).from < pieces[k].to
                &&& pieces[k].masked == spec_masked(masks, pieces[k].from as int)
                &&& k > 0 ==> spec_cut(masks, pieces[k].from as int)
            }
        &&& forall|j: int, k: int|
            0 <= j < k < pieces.len() && k == j + 1 ==> (#[trigger] pieces[j]).to == (
            #[trigger] pieces[k]).from
        &&& forall|k: int, at: int|
            0 <= k < pieces.len() && (#[trigger] pieces[k]).from < at < pieces[k].to
                ==> !#[trigger] spec_cut(masks, at)
    }
}

/// PC-4. The part of a mask that lies in the stretch from `from` up to `to`,
/// as the piece that stands for it. A mask of which the stretch takes in
/// nothing has a part that ends where it starts, or before it.
pub closed spec fn spec_part(from: usize, to: usize, mask: Range<usize>) -> Piece {
    Piece {
        from: if from < mask.start {
            mask.start
        } else {
            from
        },
        to: if mask.end < to {
            mask.end
        } else {
            to
        },
        masked: true,
    }
}

/// The masks are in the order of their starts.
spec fn spec_rising(masks: Seq<Range<usize>>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < masks.len() ==> (#[trigger] masks[i]).start <= (#[trigger] masks[j]).start
}

/// Every mask hides something.
spec fn spec_none_empty(masks: Seq<Range<usize>>) -> bool {
    forall|i: int| 0 <= i < masks.len() ==> (#[trigger] masks[i]).start < masks[i].end
}

/// What the pass over rising masks knows once it has read `count` of them and
/// has made the pieces up to `at`: the masks read start at or before `at`, and
/// what they hide from there on ends at `reach`; the masks left start at `at`
/// or after it, unless no piece is made yet; and past the stretch's start a
/// mask starts at `at`.
spec fn spec_walked(
    from: usize,
    masks: Seq<Range<usize>>,
    count: int,
    at: usize,
    reach: usize,
) -> bool {
    &&& forall|i: int| 0 <= i < count ==> (#[trigger] masks[i]).start <= at && masks[i].end <= reach
    &&& reach <= at || exists|i: int| 0 <= i < count && (#[trigger] masks[i]).end == reach
    &&& forall|i: int| count <= i < masks.len() ==> at <= from || at <= (#[trigger] masks[i]).start
    &&& at > from ==> spec_mask_starts(masks, at as int)
}

/// Between `at` and `upto` the text is hidden up to `reach` and in the clear
/// from there on, no mask starts after `at`, and past the stretch's start the
/// copy is cut at `at`.
spec fn spec_plain(
    from: usize,
    masks: Seq<Range<usize>>,
    at: usize,
    reach: usize,
    upto: usize,
) -> bool {
    &&& forall|x: int| at <= x < upto ==> (#[trigger] spec_masked(masks, x) <==> x < reach)
    &&& forall|x: int| at < x < upto ==> !#[trigger] spec_mask_starts(masks, x)
    &&& at > from ==> spec_cut(masks, at as int)
}

/// Whether `piece` can stand in a copy of a stretch that starts at `from`: it
/// holds something, it is masked exactly when its first offset is, and the
/// copy is cut where it starts, unless the stretch starts there, and not
/// inside it.
spec fn spec_fits(from: usize, masks: Seq<Range<usize>>, piece: Piece) -> bool {
    &&& from <= piece.from < piece.to
    &&& piece.masked == spec_masked(masks, piece.from as int)
    &&& piece.from > from ==> spec_cut(masks, piece.from as int)
    &&& forall|x: int| piece.from < x < piece.to ==> !#[trigger] spec_cut(masks, x)
}

/// A piece of a copy: a stretch of the block's text, and what stands for it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Piece {
    /// The byte offset the piece starts at.
    pub from: usize,
    /// The byte offset the piece ends before.
    pub to: usize,
    /// Whether the piece is a masked spoiler, for which "(spoiler)" is
    /// copied. Otherwise the text at its offsets is.
    pub masked: bool,
}

/// The masks that hide something, in the order of their starts. Each mask is
/// put in its place from the end, so masks that rise already take one step
/// each.
fn rising_masks(masks: &[Range<usize>]) -> (rising: Vec<Range<usize>>)
    ensures
        spec_rising(rising@),
        spec_none_empty(rising@),
        forall|i: int|
            0 <= i < masks@.len() && (#[trigger] masks@[i]).start < masks@[i].end
                ==> rising@.contains(masks@[i]),
        forall|i: int| 0 <= i < rising@.len() ==> masks@.contains(#[trigger] rising@[i]),
{
    let mut rising: Vec<Range<usize>> = Vec::new();
    let mut next: usize = 0;
    while next < masks.len()
        invariant
            next <= masks@.len(),
            spec_rising(rising@),
            spec_none_empty(rising@),
            forall|i: int|
                0 <= i < next && (#[trigger] masks@[i]).start < masks@[i].end ==> rising@.contains(
                    masks@[i],
                ),
            forall|i: int| 0 <= i < rising@.len() ==> masks@.contains(#[trigger] rising@[i]),
        decreases masks@.len() - next,
    {
        let start = masks[next].start;
        let end = masks[next].end;
        if start < end {
            let mut place = rising.len();
            while place > 0 && rising[place - 1].start > start
                invariant
                    place <= rising@.len(),
                    forall|i: int|
                        place <= i < rising@.len() ==> start <= (#[trigger] rising@[i]).start,
                decreases place,
            {
                place -= 1;
            }
            proof {
                lemma_inserted(rising@, place as int, Range { start, end });
            }
            rising.insert(place, start..end);
        }
        next += 1;
    }
    rising
}

/// Adds the pieces from `at` up to `upto` to a copy made up to `at`: what is
/// hidden, up to `reach`, and the text after it.
fn push_up_to(
    pieces: &mut Vec<Piece>,
    at: usize,
    reach: usize,
    upto: usize,
    Ghost(from): Ghost<usize>,
    Ghost(masks): Ghost<Seq<Range<usize>>>,
)
    requires
        from <= at <= upto,
        spec_copied(from, at, masks, old(pieces)@),
        spec_plain(from, masks, at, reach, upto),
    ensures
        spec_copied(from, upto, masks, final(pieces)@),
{
    let mut at = at;
    if at < reach && at < upto {
        let end = if reach < upto {
            reach
        } else {
            upto
        };
        let piece = Piece { from: at, to: end, masked: true };
        pieces.push(piece);
        at = end;
    }
    if at < upto {
        let piece = Piece { from: at, to: upto, masked: false };
        proof {
            lemma_next(from, at, masks, pieces@, piece);
        }
        pieces.push(piece);
    }
}

/// The pieces of a stretch that holds something, in one pass over masks that
/// hide something and are in the order of their starts.
fn pieces_over(from: usize, to: usize, masks: &[Range<usize>]) -> (pieces: Vec<Piece>)
    requires
        from < to,
        spec_rising(masks@),
        spec_none_empty(masks@),
    ensures
        spec_copied(from, to, masks@, pieces@),
{
    let mut pieces: Vec<Piece> = Vec::new();
    let mut at = from;
    let mut reach = from;
    let mut next: usize = 0;
    while next < masks.len() && masks[next].start < to
        invariant
            from <= at < to,
            next <= masks@.len(),
            spec_rising(masks@),
            spec_none_empty(masks@),
            spec_copied(from, at, masks@, pieces@),
            spec_walked(from, masks@, next as int, at, reach),
        decreases masks@.len() - next,
    {
        let start = if from < masks[next].start {
            masks[next].start
        } else {
            from
        };
        proof {
            lemma_plain(from, masks@, next as int, at, reach, start);
        }
        push_up_to(&mut pieces, at, reach, start, Ghost(from), Ghost(masks@));
        if reach < masks[next].end {
            reach = masks[next].end;
        }
        at = start;
        next += 1;
    }
    push_up_to(&mut pieces, at, reach, to, Ghost(from), Ghost(masks@));
    pieces
}

/// The pieces of any stretch under any masks.
fn pieces_under(from: usize, to: usize, masks: &[Range<usize>]) -> (pieces: Vec<Piece>)
    ensures
        spec_copied(from, to, masks@, pieces@),
{
    if from >= to {
        return Vec::new();
    }
    let rising = rising_masks(masks);
    let pieces = pieces_over(from, to, rising.as_slice());
    proof {
        lemma_pc8_how_masks_are_listed_is_no_matter(from, to, masks@, rising@, pieces@);
    }
    pieces
}

/// Decides what a copy of a stretch of a block's text is made of. `from` and
/// `to` are the byte offsets the stretch starts at and ends before, and
/// `masks` the byte offsets of the block's masked stretches, in any order.
/// The pieces come in the order they are copied in. The function reads no
/// text and does not know its length.
///
/// - PC-1: a text piece holds no offset that a mask hides.
/// - PC-2: a masked piece holds only offsets that a mask hides.
/// - PC-3: every offset of the stretch is in exactly one piece, the pieces
///   hold no other, and they stand in the text's order.
/// - PC-4: where no two masks overlap, there is one masked piece for each
///   mask the stretch takes in, whole or in part.
/// - PC-5: whatever the masks, a copy is cut where text and mask meet and
///   where a mask starts, and nowhere else.
/// - PC-6: a piece starts and ends at `from`, at `to`, or at an end of a
///   mask that lies between them.
/// - PC-7: a stretch that ends where it starts, or before it, gives no
///   piece; one that no mask touches is one text piece.
/// - PC-8: the order of the masks, repeats, and masks that hide nothing
///   change no answer.
/// - PC-9: the function has no precondition and never panics.
pub fn copied_pieces(from: usize, to: usize, masks: &[Range<usize>]) -> (pieces: Vec<Piece>)
    ensures
        spec_copied(from, to, masks@, pieces@),
        // PC-1. A text piece ends before a mask or starts after it, for
        // every mask that hides something.
        forall|k: int, i: int|
            0 <= k < pieces@.len() && 0 <= i < masks@.len() && !(#[trigger] pieces@[k]).masked && (
            #[trigger] masks@[i]).start < masks@[i].end ==> pieces@[k].to <= masks@[i].start
                || masks@[i].end <= pieces@[k].from,
        // PC-2. Each offset of a masked piece is one that a mask hides.
        forall|k: int, at: int|
            0 <= k < pieces@.len() && (#[trigger] pieces@[k]).masked && #[trigger] spec_in(
                pieces@[k].from,
                pieces@[k].to,
                at,
            ) ==> exists|i: int|
                0 <= i < masks@.len() && (#[trigger] masks@[i]).start <= at < masks@[i].end,
        // PC-3. An offset is in the stretch exactly when it is in a piece,
        // and a piece ends before every later one starts.
        forall|at: int| #[trigger]
            spec_in(from, to, at) <==> exists|k: int|
                0 <= k < pieces@.len() && #[trigger] spec_in(pieces@[k].from, pieces@[k].to, at),
        forall|k: int| 0 <= k < pieces@.len() ==> (#[trigger] pieces@[k]).from < pieces@[k].to,
        forall|j: int, k: int|
            0 <= j < k < pieces@.len() ==> (#[trigger] pieces@[j]).to <= (
            #[trigger] pieces@[k]).from,
        // PC-5. No text piece follows a text piece; a masked piece that
        // follows a masked piece starts where a mask does; and a mask that
        // starts inside the stretch starts a piece.
        forall|j: int, k: int|
            0 <= j < k < pieces@.len() && k == j + 1 && !(#[trigger] pieces@[j]).masked ==> (
            #[trigger] pieces@[k]).masked,
        forall|j: int, k: int|
            0 <= j < k < pieces@.len() && k == j + 1 && (#[trigger] pieces@[j]).masked && (
            #[trigger] pieces@[k]).masked ==> exists|i: int|
                0 <= i < masks@.len() && (#[trigger] masks@[i]).start == pieces@[k].from
                    && masks@[i].start < masks@[i].end,
        forall|i: int|
            0 <= i < masks@.len() && from < (#[trigger] masks@[i]).start < to && masks@[i].start
                < masks@[i].end ==> exists|k: int|
                0 <= k < pieces@.len() && (#[trigger] pieces@[k]).from == masks@[i].start,
        // PC-6. A piece starts where the stretch does or at an end of a mask
        // that hides something, and ends where the stretch does or at such
        // an end.
        forall|k: int|
            0 <= k < pieces@.len() ==> (#[trigger] pieces@[k]).from == from || exists|i: int|
                0 <= i < masks@.len() && (#[trigger] masks@[i]).start < masks@[i].end && (
                pieces@[k].from == masks@[i].start || pieces@[k].from == masks@[i].end),
        forall|k: int|
            0 <= k < pieces@.len() ==> (#[trigger] pieces@[k]).to == to || exists|i: int|
                0 <= i < masks@.len() && (#[trigger] masks@[i]).start < masks@[i].end && (
                pieces@[k].to == masks@[i].start || pieces@[k].to == masks@[i].end),
        // PC-7. No piece exactly when the stretch holds nothing, and one text
        // piece when it holds something and no mask touches it.
        pieces@.len() == 0 <==> from >= to,
        from < to && (forall|i: int|
            0 <= i < masks@.len() ==> (#[trigger] masks@[i]).start >= masks@[i].end || masks@[i].end
                <= from || to <= masks@[i].start) ==> pieces@.len() == 1 && pieces@[0] == (Piece {
            from,
            to,
            masked: false,
        }),
{
    // Unfolded beside the literal clauses, `spec_copied` spends the rlimit.
    hide(spec_copied);
    let pieces = pieces_under(from, to, masks);
    proof {
        lemma_what_is_hidden(from, to, masks@, pieces@);
        lemma_each_offset_once(from, to, masks@, pieces@);
        lemma_where_it_is_cut(from, to, masks@, pieces@);
        lemma_where_pieces_end(from, to, masks@, pieces@);
        lemma_text_alone(from, to, masks@, pieces@);
    }
    pieces
}

/// A mask put into rising masks between those that start no later and those
/// that start no earlier leaves them rising, and adds itself alone.
proof fn lemma_inserted(list: Seq<Range<usize>>, place: int, mask: Range<usize>)
    requires
        0 <= place <= list.len(),
        spec_rising(list),
        place > 0 ==> list[place - 1].start <= mask.start,
        forall|i: int| place <= i < list.len() ==> mask.start <= (#[trigger] list[i]).start,
    ensures
        spec_rising(list.insert(place, mask)),
        list.insert(place, mask).contains(mask),
        forall|held: Range<usize>| #[trigger]
            list.contains(held) ==> list.insert(place, mask).contains(held),
        forall|i: int|
            0 <= i < list.insert(place, mask).len() ==> (#[trigger] list.insert(place, mask)[i])
                == mask || list.contains(list.insert(place, mask)[i]),
{
    let out = list.insert(place, mask);
    assert(out.len() == list.len() + 1);
    assert(out[place] == mask);
    assert forall|held: Range<usize>| #[trigger] list.contains(held) implies out.contains(held) by {
        let i = choose|i: int| 0 <= i < list.len() && list[i] == held;
        if i < place {
            assert(out[i] == held);
        } else {
            assert(out[i + 1] == held);
        }
    }
}

/// The next stretch the pass makes pieces of is a plain one: up to `upto`,
/// before which no mask that is left starts, only the masks read decide.
proof fn lemma_plain(
    from: usize,
    masks: Seq<Range<usize>>,
    count: int,
    at: usize,
    reach: usize,
    upto: usize,
)
    requires
        0 <= count <= masks.len(),
        spec_none_empty(masks),
        spec_walked(from, masks, count, at, reach),
        forall|i: int|
            count <= i < masks.len() ==> upto <= at || upto <= (#[trigger] masks[i]).start,
    ensures
        spec_plain(from, masks, at, reach, upto),
{
}

/// A copy up to `at` and a piece that fits from there are a copy up to the
/// piece's end.
proof fn lemma_next(
    from: usize,
    at: usize,
    masks: Seq<Range<usize>>,
    pieces: Seq<Piece>,
    piece: Piece,
)
    requires
        spec_copied(from, at, masks, pieces),
        piece.from == at,
        spec_fits(from, masks, piece),
    ensures
        spec_copied(from, piece.to, masks, pieces.push(piece)),
{
}

/// A piece ends before every later one starts.
proof fn lemma_in_order(
    from: usize,
    to: usize,
    masks: Seq<Range<usize>>,
    pieces: Seq<Piece>,
    j: int,
    k: int,
)
    requires
        spec_copied(from, to, masks, pieces),
        0 <= j < k < pieces.len(),
    ensures
        pieces[j].to <= pieces[k].from,
    decreases k - j,
{
    if j < k - 1 {
        lemma_in_order(from, to, masks, pieces, j, k - 1);
    }
}

/// A piece lies in the stretch.
proof fn lemma_inside(from: usize, to: usize, masks: Seq<Range<usize>>, pieces: Seq<Piece>, k: int)
    requires
        spec_copied(from, to, masks, pieces),
        0 <= k < pieces.len(),
    ensures
        from <= pieces[k].from,
        pieces[k].to <= to,
{
    let last = pieces.len() - 1;
    if 0 < k {
        lemma_in_order(from, to, masks, pieces, 0, k);
    }
    if k < last {
        lemma_in_order(from, to, masks, pieces, k, last);
    }
}

/// Every offset of a piece is hidden exactly when its first is, since nothing
/// is cut inside it.
proof fn lemma_one_kind(
    from: usize,
    to: usize,
    masks: Seq<Range<usize>>,
    pieces: Seq<Piece>,
    k: int,
    at: int,
)
    requires
        spec_copied(from, to, masks, pieces),
        0 <= k < pieces.len(),
        pieces[k].from <= at < pieces[k].to,
    ensures
        spec_masked(masks, at) == pieces[k].masked,
    decreases at - pieces[k].from,
{
    if pieces[k].from < at {
        lemma_one_kind(from, to, masks, pieces, k, at - 1);
        assert(!spec_cut(masks, at));
    }
}

/// The piece that holds an offset of the stretch, looked for from the piece
/// `k` on.
proof fn lemma_piece_at(
    from: usize,
    to: usize,
    masks: Seq<Range<usize>>,
    pieces: Seq<Piece>,
    at: int,
    k: int,
) -> (found: int)
    requires
        spec_copied(from, to, masks, pieces),
        0 <= k < pieces.len(),
        pieces[k].from <= at < to,
    ensures
        k <= found < pieces.len(),
        pieces[found].from <= at < pieces[found].to,
    decreases pieces.len() - k,
{
    if at < pieces[k].to {
        k
    } else {
        lemma_piece_at(from, to, masks, pieces, at, k + 1)
    }
}

/// PC-1 and PC-2, as [`copied_pieces`] states them in literal terms.
proof fn lemma_what_is_hidden(from: usize, to: usize, masks: Seq<Range<usize>>, pieces: Seq<Piece>)
    requires
        spec_copied(from, to, masks, pieces),
    ensures
        forall|k: int, i: int|
            0 <= k < pieces.len() && 0 <= i < masks.len() && !(#[trigger] pieces[k]).masked && (
            #[trigger] masks[i]).start < masks[i].end ==> pieces[k].to <= masks[i].start
                || masks[i].end <= pieces[k].from,
        forall|k: int, at: int|
            0 <= k < pieces.len() && (#[trigger] pieces[k]).masked && #[trigger] spec_in(
                pieces[k].from,
                pieces[k].to,
                at,
            ) ==> exists|i: int|
                0 <= i < masks.len() && (#[trigger] masks[i]).start <= at < masks[i].end,
{
    assert forall|k: int, i: int|
        0 <= k < pieces.len() && 0 <= i < masks.len() && !(#[trigger] pieces[k]).masked && (
        #[trigger] masks[i]).start < masks[i].end implies pieces[k].to <= masks[i].start
        || masks[i].end <= pieces[k].from by {
        if masks[i].start < pieces[k].to && pieces[k].from < masks[i].end {
            let at = if pieces[k].from < masks[i].start {
                masks[i].start
            } else {
                pieces[k].from
            };
            lemma_one_kind(from, to, masks, pieces, k, at as int);
        }
    }
    assert forall|k: int, at: int|
        0 <= k < pieces.len() && (#[trigger] pieces[k]).masked && #[trigger] spec_in(
            pieces[k].from,
            pieces[k].to,
            at,
        ) implies exists|i: int|
        0 <= i < masks.len() && (#[trigger] masks[i]).start <= at < masks[i].end by {
        lemma_one_kind(from, to, masks, pieces, k, at);
    }
}

/// PC-3, as [`copied_pieces`] states it in literal terms.
proof fn lemma_each_offset_once(
    from: usize,
    to: usize,
    masks: Seq<Range<usize>>,
    pieces: Seq<Piece>,
)
    requires
        spec_copied(from, to, masks, pieces),
    ensures
        forall|at: int| #[trigger]
            spec_in(from, to, at) <==> exists|k: int|
                0 <= k < pieces.len() && #[trigger] spec_in(pieces[k].from, pieces[k].to, at),
        forall|k: int| 0 <= k < pieces.len() ==> (#[trigger] pieces[k]).from < pieces[k].to,
        forall|j: int, k: int|
            0 <= j < k < pieces.len() ==> (#[trigger] pieces[j]).to <= (#[trigger] pieces[k]).from,
{
    assert forall|at: int| #[trigger] spec_in(from, to, at) implies exists|k: int|
        0 <= k < pieces.len() && #[trigger] spec_in(pieces[k].from, pieces[k].to, at) by {
        let k = lemma_piece_at(from, to, masks, pieces, at, 0);
        assert(spec_in(pieces[k].from, pieces[k].to, at));
    }
    assert forall|k: int, at: int|
        0 <= k < pieces.len() && #[trigger] spec_in(
            pieces[k].from,
            pieces[k].to,
            at,
        ) implies spec_in(from, to, at) by {
        lemma_inside(from, to, masks, pieces, k);
    }
    assert forall|j: int, k: int| 0 <= j < k < pieces.len() implies (#[trigger] pieces[j]).to <= (
    #[trigger] pieces[k]).from by {
        lemma_in_order(from, to, masks, pieces, j, k);
    }
}

/// PC-5, as [`copied_pieces`] states it in literal terms.
proof fn lemma_where_it_is_cut(from: usize, to: usize, masks: Seq<Range<usize>>, pieces: Seq<Piece>)
    requires
        spec_copied(from, to, masks, pieces),
    ensures
        forall|j: int, k: int|
            0 <= j < k < pieces.len() && k == j + 1 && !(#[trigger] pieces[j]).masked ==> (
            #[trigger] pieces[k]).masked,
        forall|j: int, k: int|
            0 <= j < k < pieces.len() && k == j + 1 && (#[trigger] pieces[j]).masked && (
            #[trigger] pieces[k]).masked ==> exists|i: int|
                0 <= i < masks.len() && (#[trigger] masks[i]).start == pieces[k].from
                    && masks[i].start < masks[i].end,
        forall|i: int|
            0 <= i < masks.len() && from < (#[trigger] masks[i]).start < to && masks[i].start
                < masks[i].end ==> exists|k: int|
                0 <= k < pieces.len() && (#[trigger] pieces[k]).from == masks[i].start,
{
    assert forall|j: int, k: int|
        0 <= j < k < pieces.len() && k == j + 1 && !(#[trigger] pieces[j]).masked implies (
    #[trigger] pieces[k]).masked by {
        lemma_one_kind(from, to, masks, pieces, j, pieces[k].from - 1);
    }
    assert forall|i: int|
        0 <= i < masks.len() && from < (#[trigger] masks[i]).start < to && masks[i].start
            < masks[i].end implies exists|k: int|
        0 <= k < pieces.len() && (#[trigger] pieces[k]).from == masks[i].start by {
        let k = lemma_piece_at(from, to, masks, pieces, masks[i].start as int, 0);
        assert(spec_cut(masks, masks[i].start as int));
    }
}

/// PC-6, as [`copied_pieces`] states it in literal terms.
proof fn lemma_where_pieces_end(
    from: usize,
    to: usize,
    masks: Seq<Range<usize>>,
    pieces: Seq<Piece>,
)
    requires
        spec_copied(from, to, masks, pieces),
    ensures
        forall|k: int|
            0 <= k < pieces.len() ==> (#[trigger] pieces[k]).from == from || exists|i: int|
                0 <= i < masks.len() && (#[trigger] masks[i]).start < masks[i].end && (
                pieces[k].from == masks[i].start || pieces[k].from == masks[i].end),
        forall|k: int|
            0 <= k < pieces.len() ==> (#[trigger] pieces[k]).to == to || exists|i: int|
                0 <= i < masks.len() && (#[trigger] masks[i]).start < masks[i].end && (pieces[k].to
                    == masks[i].start || pieces[k].to == masks[i].end),
{
    assert forall|k: int| 0 <= k < pieces.len() implies (#[trigger] pieces[k]).to == to || exists|
        i: int,
    |
        0 <= i < masks.len() && (#[trigger] masks[i]).start < masks[i].end && (pieces[k].to
            == masks[i].start || pieces[k].to == masks[i].end) by {
        if k + 1 < pieces.len() {
            assert(pieces[k].to == pieces[k + 1].from);
        }
    }
}

/// PC-7, as [`copied_pieces`] states it in literal terms. A second piece
/// would start at a cut inside the stretch.
proof fn lemma_text_alone(from: usize, to: usize, masks: Seq<Range<usize>>, pieces: Seq<Piece>)
    requires
        spec_copied(from, to, masks, pieces),
    ensures
        pieces.len() == 0 <==> from >= to,
        from < to && (forall|i: int|
            0 <= i < masks.len() ==> (#[trigger] masks[i]).start >= masks[i].end || masks[i].end
                <= from || to <= masks[i].start) ==> pieces.len() == 1 && pieces[0] == (Piece {
            from,
            to,
            masked: false,
        }),
{
    if pieces.len() > 1 {
        lemma_inside(from, to, masks, pieces, 1);
    }
}

/// Where no two masks overlap, the part of a mask that the stretch takes in
/// is one piece.
proof fn lemma_part_is_a_piece(
    from: usize,
    to: usize,
    masks: Seq<Range<usize>>,
    pieces: Seq<Piece>,
    i: int,
) -> (k: int)
    requires
        spec_copied(from, to, masks, pieces),
        forall|i: int, j: int|
            0 <= i < j < masks.len() && (#[trigger] masks[i]).start < masks[i].end && (
            #[trigger] masks[j]).start < masks[j].end ==> masks[i].end <= masks[j].start
                || masks[j].end <= masks[i].start,
        0 <= i < masks.len(),
        spec_part(from, to, masks[i]).from < spec_part(from, to, masks[i]).to,
    ensures
        0 <= k < pieces.len(),
        pieces[k] == spec_part(from, to, masks[i]),
{
    let part = spec_part(from, to, masks[i]);
    let k = lemma_piece_at(from, to, masks, pieces, part.from as int, 0);
    lemma_inside(from, to, masks, pieces, k);
    assert(spec_masked(masks, part.from as int));
    if pieces[k].from < part.from {
        assert(spec_cut(masks, part.from as int));
    }
    if pieces[k].to < part.to {
        // The next piece would start at a mask inside this one.
        let at = pieces[k].to;
        assert(at == pieces[k + 1].from);
    }
    if part.to < pieces[k].to {
        // Another mask would hide the offset this one ends before.
        let at = part.to as int;
        assert(!spec_cut(masks, at));
    }
    k
}

/// Masks that hide the same and start at the same offsets give the same
/// pieces.
proof fn lemma_same_copy(
    from: usize,
    to: usize,
    one: Seq<Range<usize>>,
    other: Seq<Range<usize>>,
    pieces: Seq<Piece>,
)
    requires
        spec_copied(from, to, one, pieces),
        forall|at: int| #[trigger] spec_masked(other, at) == spec_masked(one, at),
        forall|at: int| #[trigger] spec_mask_starts(other, at) == spec_mask_starts(one, at),
    ensures
        spec_copied(from, to, other, pieces),
{
    assert forall|at: int| #[trigger] spec_cut(other, at) == spec_cut(one, at) by {}
}

/// Two pieces that start together in two copies of one stretch do not end
/// apart: the longer one would hold a cut.
proof fn lemma_end_no_later(
    from: usize,
    to: usize,
    masks: Seq<Range<usize>>,
    one: Seq<Piece>,
    other: Seq<Piece>,
    k: int,
)
    requires
        spec_copied(from, to, masks, one),
        spec_copied(from, to, masks, other),
        0 <= k < one.len(),
        k < other.len(),
        one[k].from == other[k].from,
    ensures
        other[k].to <= one[k].to,
{
    if one[k].to < other[k].to {
        lemma_inside(from, to, masks, other, k);
        assert(spec_cut(masks, one[k + 1].from as int));
    }
}

/// Two copies of one stretch have the same piece at each place.
proof fn lemma_same_piece(
    from: usize,
    to: usize,
    masks: Seq<Range<usize>>,
    one: Seq<Piece>,
    other: Seq<Piece>,
    k: int,
)
    requires
        spec_copied(from, to, masks, one),
        spec_copied(from, to, masks, other),
        0 <= k < one.len(),
    ensures
        k < other.len(),
        one[k] == other[k],
    decreases k,
{
    if k > 0 {
        lemma_same_piece(from, to, masks, one, other, k - 1);
        lemma_inside(from, to, masks, one, k);
    }
    lemma_end_no_later(from, to, masks, one, other, k);
    lemma_end_no_later(from, to, masks, other, one, k);
}

/// PC-4. One piece for each spoiler: where no two masks that hide something
/// overlap, as the shell's never do, each mask of which the stretch takes in
/// anything is one masked piece, its part in the stretch, and there is no
/// other masked piece. The parts of two masks share no offset, so by PC-3
/// they are different pieces and stand in the text's order.
pub proof fn lemma_pc4_one_piece_for_each_mask(
    from: usize,
    to: usize,
    masks: Seq<Range<usize>>,
    pieces: Seq<Piece>,
)
    requires
        spec_copied(from, to, masks, pieces),
        forall|i: int, j: int|
            0 <= i < j < masks.len() && (#[trigger] masks[i]).start < masks[i].end && (
            #[trigger] masks[j]).start < masks[j].end ==> masks[i].end <= masks[j].start
                || masks[j].end <= masks[i].start,
    ensures
        forall|i: int|
            0 <= i < masks.len() && spec_part(from, to, #[trigger] masks[i]).from < spec_part(
                from,
                to,
                masks[i],
            ).to ==> exists|k: int|
                0 <= k < pieces.len() && #[trigger] pieces[k] == spec_part(from, to, masks[i]),
        forall|k: int|
            0 <= k < pieces.len() && (#[trigger] pieces[k]).masked ==> exists|i: int|
                0 <= i < masks.len() && pieces[k] == spec_part(from, to, #[trigger] masks[i]),
{
    assert forall|i: int|
        0 <= i < masks.len() && spec_part(from, to, #[trigger] masks[i]).from < spec_part(
            from,
            to,
            masks[i],
        ).to implies exists|k: int|
        0 <= k < pieces.len() && #[trigger] pieces[k] == spec_part(from, to, masks[i]) by {
        lemma_part_is_a_piece(from, to, masks, pieces, i);
    }
    assert forall|k: int| 0 <= k < pieces.len() && (#[trigger] pieces[k]).masked implies exists|
        i: int,
    |
        0 <= i < masks.len() && pieces[k] == spec_part(from, to, #[trigger] masks[i]) by {
        let at = pieces[k].from as int;
        let i = choose|i: int|
            0 <= i < masks.len() && (#[trigger] masks[i]).start <= at < masks[i].end;
        lemma_inside(from, to, masks, pieces, k);
        let found = lemma_part_is_a_piece(from, to, masks, pieces, i);
        if found < k {
            lemma_in_order(from, to, masks, pieces, found, k);
        } else if k < found {
            lemma_in_order(from, to, masks, pieces, k, found);
        }
    }
}

/// PC-6. Where the stretch and every mask that hides something start and end
/// on character boundaries, so does every piece, so that the shell can cut
/// the text there: `boundary` stands for any such property of offsets.
pub proof fn lemma_pc6_pieces_end_on_boundaries(
    from: usize,
    to: usize,
    masks: Seq<Range<usize>>,
    pieces: Seq<Piece>,
    boundary: spec_fn(usize) -> bool,
)
    requires
        spec_copied(from, to, masks, pieces),
        boundary(from),
        boundary(to),
        forall|i: int|
            0 <= i < masks.len() && (#[trigger] masks[i]).start < masks[i].end ==> boundary(
                masks[i].start,
            ) && boundary(masks[i].end),
    ensures
        forall|k: int|
            0 <= k < pieces.len() ==> boundary((#[trigger] pieces[k]).from) && boundary(
                pieces[k].to,
            ),
{
    assert forall|k: int| 0 <= k < pieces.len() implies boundary((#[trigger] pieces[k]).from)
        && boundary(pieces[k].to) by {
        if k + 1 < pieces.len() {
            assert(pieces[k].to == pieces[k + 1].from);
        }
    }
}

/// PC-8. What the masks hide decides, and not how they are listed: two lists
/// that hold the same masks, but for those that hide nothing, in any order
/// and any number of times, give the same pieces.
pub proof fn lemma_pc8_how_masks_are_listed_is_no_matter(
    from: usize,
    to: usize,
    one: Seq<Range<usize>>,
    other: Seq<Range<usize>>,
    pieces: Seq<Piece>,
)
    requires
        forall|i: int|
            0 <= i < one.len() && (#[trigger] one[i]).start < one[i].end ==> other.contains(one[i]),
        forall|i: int|
            0 <= i < other.len() && (#[trigger] other[i]).start < other[i].end ==> one.contains(
                other[i],
            ),
    ensures
        spec_copied(from, to, one, pieces) <==> spec_copied(from, to, other, pieces),
{
    if spec_copied(from, to, one, pieces) {
        lemma_same_copy(from, to, one, other, pieces);
    }
    if spec_copied(from, to, other, pieces) {
        lemma_same_copy(from, to, other, one, pieces);
    }
}

/// PC-9. One answer: two answers for the same stretch and the same masks are
/// the same, so the contract leaves nothing of the answer open.
pub proof fn lemma_pc9_the_answer_is_the_only_one(
    from: usize,
    to: usize,
    masks: Seq<Range<usize>>,
    one: Seq<Piece>,
    other: Seq<Piece>,
)
    requires
        spec_copied(from, to, masks, one),
        spec_copied(from, to, masks, other),
    ensures
        one == other,
{
    if one.len() > 0 {
        lemma_same_piece(from, to, masks, one, other, one.len() - 1);
    }
    if other.len() > 0 {
        lemma_same_piece(from, to, masks, other, one, other.len() - 1);
    }
    assert forall|k: int| 0 <= k < one.len() implies one[k] == other[k] by {
        lemma_same_piece(from, to, masks, one, other, k);
    }
}

/// A mask, for the examples below.
pub closed spec fn spec_mask(start: usize, end: usize) -> Range<usize> {
    Range { start, end }
}

/// A text piece, for the examples below.
pub closed spec fn spec_text(from: usize, to: usize) -> Piece {
    Piece { from, to, masked: false }
}

/// A masked piece, for the examples below.
pub closed spec fn spec_hidden(from: usize, to: usize) -> Piece {
    Piece { from, to, masked: true }
}

/// One piece that fits is a copy.
proof fn lemma_one_fit(from: usize, masks: Seq<Range<usize>>, a: Piece)
    requires
        from == a.from,
        spec_fits(from, masks, a),
    ensures
        spec_copied(from, a.to, masks, seq![a]),
{
}

/// Two pieces that fit are a copy.
proof fn lemma_two_fit(from: usize, masks: Seq<Range<usize>>, a: Piece, b: Piece)
    requires
        from == a.from,
        a.to == b.from,
        spec_fits(from, masks, a),
        spec_fits(from, masks, b),
    ensures
        spec_copied(from, b.to, masks, seq![a, b]),
{
    lemma_one_fit(from, masks, a);
}

/// Three pieces that fit are a copy.
proof fn lemma_three_fit(from: usize, masks: Seq<Range<usize>>, a: Piece, b: Piece, c: Piece)
    requires
        from == a.from,
        a.to == b.from,
        b.to == c.from,
        spec_fits(from, masks, a),
        spec_fits(from, masks, b),
        spec_fits(from, masks, c),
    ensures
        spec_copied(from, c.to, masks, seq![a, b, c]),
{
    lemma_two_fit(from, masks, a, b);
}

/// Four pieces that fit are a copy.
proof fn lemma_four_fit(
    from: usize,
    masks: Seq<Range<usize>>,
    a: Piece,
    b: Piece,
    c: Piece,
    d: Piece,
)
    requires
        from == a.from,
        a.to == b.from,
        b.to == c.from,
        c.to == d.from,
        spec_fits(from, masks, a),
        spec_fits(from, masks, b),
        spec_fits(from, masks, c),
        spec_fits(from, masks, d),
    ensures
        spec_copied(from, d.to, masks, seq![a, b, c, d]),
{
    lemma_three_fit(from, masks, a, b, c);
}

/// Five pieces that fit are a copy.
proof fn lemma_five_fit(
    from: usize,
    masks: Seq<Range<usize>>,
    a: Piece,
    b: Piece,
    c: Piece,
    d: Piece,
    e: Piece,
)
    requires
        from == a.from,
        a.to == b.from,
        b.to == c.from,
        c.to == d.from,
        d.to == e.from,
        spec_fits(from, masks, a),
        spec_fits(from, masks, b),
        spec_fits(from, masks, c),
        spec_fits(from, masks, d),
        spec_fits(from, masks, e),
    ensures
        spec_copied(from, e.to, masks, seq![a, b, c, d, e]),
{
    lemma_four_fit(from, masks, a, b, c, d);
}

/// A stretch that holds nothing gives an empty copy.
proof fn lemma_nothing(from: usize, to: usize, masks: Seq<Range<usize>>)
    requires
        from >= to,
    ensures
        spec_copied(from, to, masks, Seq::empty()),
{
}

/// What one mask hides, and where it starts.
proof fn lemma_one_mask(masks: Seq<Range<usize>>, a: Range<usize>)
    requires
        masks == seq![a],
    ensures
        forall|at: int| #[trigger] spec_masked(masks, at) <==> a.start <= at < a.end,
        forall|at: int| #[trigger]
            spec_mask_starts(masks, at) <==> a.start == at && a.start < a.end,
{
    assert(masks.len() == 1 && masks[0] == a);
}

/// PC-1 to PC-5 and PC-7 in stretches written out, over masks as the shell
/// has them. The first is a block without a spoiler, which is all text. With
/// PC-9 each answer is the only one.
pub proof fn lemma_pc_spoilers_in_values()
    ensures
        spec_copied(0, 5, Seq::empty(), seq![spec_text(0, 5)]),
        // The whole of a block with a spoiler in it.
        spec_copied(
            0,
            10,
            seq![spec_mask(3, 8)],
            seq![spec_text(0, 3), spec_hidden(3, 8), spec_text(8, 10)],
        ),
        // Whichever part of it is taken in: its middle, its start, its end,
        // its first or last offset alone, and exactly the spoiler.
        spec_copied(4, 7, seq![spec_mask(3, 8)], seq![spec_hidden(4, 7)]),
        spec_copied(0, 5, seq![spec_mask(3, 8)], seq![spec_text(0, 3), spec_hidden(3, 5)]),
        spec_copied(5, 10, seq![spec_mask(3, 8)], seq![spec_hidden(5, 8), spec_text(8, 10)]),
        spec_copied(2, 4, seq![spec_mask(3, 8)], seq![spec_text(2, 3), spec_hidden(3, 4)]),
        spec_copied(7, 9, seq![spec_mask(3, 8)], seq![spec_hidden(7, 8), spec_text(8, 9)]),
        spec_copied(3, 8, seq![spec_mask(3, 8)], seq![spec_hidden(3, 8)]),
        // Up to the spoiler and from its end on: none of it.
        spec_copied(0, 3, seq![spec_mask(3, 8)], seq![spec_text(0, 3)]),
        spec_copied(8, 10, seq![spec_mask(3, 8)], seq![spec_text(8, 10)]),
        // Two spoilers, with text between them and with none.
        spec_copied(
            0,
            9,
            seq![spec_mask(1, 3), spec_mask(6, 8)],
            seq![
                spec_text(0, 1),
                spec_hidden(1, 3),
                spec_text(3, 6),
                spec_hidden(6, 8),
                spec_text(8, 9),
            ],
        ),
        spec_copied(
            3,
            9,
            seq![spec_mask(2, 4), spec_mask(4, 6)],
            seq![spec_hidden(3, 4), spec_hidden(4, 6), spec_text(6, 9)],
        ),
        // Nothing selected, inside a spoiler too, and a stretch that ends
        // before it starts.
        spec_copied(5, 5, seq![spec_mask(3, 8)], Seq::empty()),
        spec_copied(9, 2, seq![spec_mask(3, 8)], Seq::empty()),
{
    hide(spec_copied);
    lemma_one_fit(0, Seq::empty(), spec_text(0, 5));
    let masks = seq![spec_mask(3, 8)];
    lemma_one_mask(masks, spec_mask(3, 8));
    lemma_three_fit(0, masks, spec_text(0, 3), spec_hidden(3, 8), spec_text(8, 10));
    lemma_one_fit(4, masks, spec_hidden(4, 7));
    lemma_two_fit(0, masks, spec_text(0, 3), spec_hidden(3, 5));
    lemma_two_fit(5, masks, spec_hidden(5, 8), spec_text(8, 10));
    lemma_two_fit(2, masks, spec_text(2, 3), spec_hidden(3, 4));
    lemma_two_fit(7, masks, spec_hidden(7, 8), spec_text(8, 9));
    lemma_one_fit(3, masks, spec_hidden(3, 8));
    lemma_one_fit(0, masks, spec_text(0, 3));
    lemma_one_fit(8, masks, spec_text(8, 10));
    lemma_nothing(5, 5, masks);
    lemma_nothing(9, 2, masks);
    let masks = seq![spec_mask(1, 3), spec_mask(6, 8)];
    lemma_five_fit(
        0,
        masks,
        spec_text(0, 1),
        spec_hidden(1, 3),
        spec_text(3, 6),
        spec_hidden(6, 8),
        spec_text(8, 9),
    );
    let masks = seq![spec_mask(2, 4), spec_mask(4, 6)];
    lemma_three_fit(3, masks, spec_hidden(3, 4), spec_hidden(4, 6), spec_text(6, 9));
}

/// PC-1 to PC-5 and PC-8 in stretches written out, over masks the shell never
/// has. The first lists the later mask first. With PC-9 each answer is the
/// only one.
pub proof fn lemma_pc_other_masks_in_values()
    ensures
        spec_copied(
            0,
            9,
            seq![spec_mask(6, 8), spec_mask(1, 3)],
            seq![
                spec_text(0, 1),
                spec_hidden(1, 3),
                spec_text(3, 6),
                spec_hidden(6, 8),
                spec_text(8, 9),
            ],
        ),
        // Two that overlap: the second piece starts where the second mask
        // does, and what either hides stays hidden.
        spec_copied(
            0,
            9,
            seq![spec_mask(2, 6), spec_mask(4, 8)],
            seq![spec_text(0, 2), spec_hidden(2, 4), spec_hidden(4, 8), spec_text(8, 9)],
        ),
        // One inside another, listed after it and before it.
        spec_copied(
            0,
            9,
            seq![spec_mask(2, 8), spec_mask(4, 5)],
            seq![spec_text(0, 2), spec_hidden(2, 4), spec_hidden(4, 8), spec_text(8, 9)],
        ),
        spec_copied(
            0,
            9,
            seq![spec_mask(4, 5), spec_mask(2, 8)],
            seq![spec_text(0, 2), spec_hidden(2, 4), spec_hidden(4, 8), spec_text(8, 9)],
        ),
        // One mask twice, and two that start together.
        spec_copied(
            0,
            5,
            seq![spec_mask(2, 4), spec_mask(2, 4)],
            seq![spec_text(0, 2), spec_hidden(2, 4), spec_text(4, 5)],
        ),
        spec_copied(
            0,
            9,
            seq![spec_mask(2, 4), spec_mask(2, 7)],
            seq![spec_text(0, 2), spec_hidden(2, 7), spec_text(7, 9)],
        ),
        // Masks that hide nothing, in the text and inside another mask.
        spec_copied(0, 9, seq![spec_mask(3, 3), spec_mask(7, 2)], seq![spec_text(0, 9)]),
        spec_copied(0, 9, seq![spec_mask(4, 4), spec_mask(0, 9)], seq![spec_hidden(0, 9)]),
        // Masks past the stretch's end, up to the last offset there is.
        spec_copied(
            2,
            10,
            seq![spec_mask(8, usize::MAX), spec_mask(12, 14)],
            seq![spec_text(2, 8), spec_hidden(8, 10)],
        ),
        spec_copied(
            0,
            usize::MAX,
            seq![spec_mask(0, usize::MAX)],
            seq![spec_hidden(0, usize::MAX)],
        ),
{
    hide(spec_copied);
    let masks = seq![spec_mask(6, 8), spec_mask(1, 3)];
    lemma_five_fit(
        0,
        masks,
        spec_text(0, 1),
        spec_hidden(1, 3),
        spec_text(3, 6),
        spec_hidden(6, 8),
        spec_text(8, 9),
    );
    let masks = seq![spec_mask(2, 6), spec_mask(4, 8)];
    lemma_four_fit(
        0,
        masks,
        spec_text(0, 2),
        spec_hidden(2, 4),
        spec_hidden(4, 8),
        spec_text(8, 9),
    );
    let masks = seq![spec_mask(2, 8), spec_mask(4, 5)];
    lemma_four_fit(
        0,
        masks,
        spec_text(0, 2),
        spec_hidden(2, 4),
        spec_hidden(4, 8),
        spec_text(8, 9),
    );
    let masks = seq![spec_mask(4, 5), spec_mask(2, 8)];
    lemma_four_fit(
        0,
        masks,
        spec_text(0, 2),
        spec_hidden(2, 4),
        spec_hidden(4, 8),
        spec_text(8, 9),
    );
    let masks = seq![spec_mask(2, 4), spec_mask(2, 4)];
    lemma_three_fit(0, masks, spec_text(0, 2), spec_hidden(2, 4), spec_text(4, 5));
    let masks = seq![spec_mask(2, 4), spec_mask(2, 7)];
    lemma_three_fit(0, masks, spec_text(0, 2), spec_hidden(2, 7), spec_text(7, 9));
    let masks = seq![spec_mask(3, 3), spec_mask(7, 2)];
    lemma_one_fit(0, masks, spec_text(0, 9));
    let masks = seq![spec_mask(4, 4), spec_mask(0, 9)];
    lemma_one_fit(0, masks, spec_hidden(0, 9));
    let masks = seq![spec_mask(8, usize::MAX), spec_mask(12, 14)];
    lemma_two_fit(2, masks, spec_text(2, 8), spec_hidden(8, 10));
    let masks = seq![spec_mask(0, usize::MAX)];
    lemma_one_mask(masks, spec_mask(0, usize::MAX));
    lemma_one_fit(0, masks, spec_hidden(0, usize::MAX));
}

} // verus!
