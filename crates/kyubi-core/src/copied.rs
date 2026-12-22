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
    let _ = (from, to, masks);
    Vec::new()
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
}

} // verus!
