// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Orientation: which transform an image's EXIF orientation names, and the
//! one EXIF block kyubi writes itself.
//!
//! Component 17 of [verification.md](../../../../docs/verification.md),
//! properties AT-16 and AT-17. A photo's pixels are stored as the sensor
//! read them, with an EXIF `Orientation` value that says how to turn them
//! upright. Re-encoding applies that transform to the pixels and writes no
//! EXIF at all. The original-quality path cannot turn pixels, and its keep
//! lists drop the file's EXIF whole (AT-11 to AT-13), so there kyubi puts
//! back a block of its own that holds the orientation and nothing else
//! ([privacy-and-security.md](../../../../docs/privacy-and-security.md#images)).
//!
//! [`orientation_transform`] reads the tag's value. [`orientation_exif`] is
//! the table of the eight constant blocks, one for each transform, and
//! [`orientation_block`] says which of them a stripped image gets: none when
//! it is upright already. [`orientation_of_block`] recognises exactly the
//! eight blocks, so that the re-parse of what kyubi wrote can tell its own
//! block from a finding.
//!
//! A block is the TIFF structure alone, 26 bytes, as img-parts 0.4.2 takes
//! it for all three formats (`set_exif`: it writes `Exif\0\0` before it in
//! a JPEG's APP1 segment and nothing before it in a PNG's `eXIf` chunk and a
//! WebP's `EXIF` chunk; read in the registry on 2026-12-07).
use vstd::prelude::*;

verus! {

/// AT-16. The transform an EXIF orientation value names. The values 1 to 8
/// name the eight transforms in the order of the EXIF table; every other
/// value names none.
pub closed spec fn spec_transform(tag: u16) -> Transform {
    if tag == 2 {
        Transform::FlipHorizontal
    } else if tag == 3 {
        Transform::Rotate180
    } else if tag == 4 {
        Transform::FlipVertical
    } else if tag == 5 {
        Transform::Rotate90FlipH
    } else if tag == 6 {
        Transform::Rotate90
    } else if tag == 7 {
        Transform::Rotate270FlipH
    } else if tag == 8 {
        Transform::Rotate270
    } else {
        Transform::Upright
    }
}

/// AT-16. The EXIF orientation value of a transform, 1 to 8.
pub closed spec fn spec_exif_value(transform: Transform) -> u8 {
    match transform {
        Transform::Upright => 1,
        Transform::FlipHorizontal => 2,
        Transform::Rotate180 => 3,
        Transform::FlipVertical => 4,
        Transform::Rotate90FlipH => 5,
        Transform::Rotate90 => 6,
        Transform::Rotate270FlipH => 7,
        Transform::Rotate270 => 8,
    }
}

/// AT-17. The block kyubi writes for a transform: a big-endian TIFF header,
/// one image file directory with one entry, `Orientation` (tag `0x0112`,
/// type SHORT, count 1) with the transform's value, and no next directory.
pub closed spec fn spec_orientation_exif(transform: Transform) -> Seq<u8> {
    seq![
        0x4du8,
        0x4du8,
        0x00u8,
        0x2au8,
        0x00u8,
        0x00u8,
        0x00u8,
        0x08u8,
        0x00u8,
        0x01u8,
        0x01u8,
        0x12u8,
        0x00u8,
        0x03u8,
        0x00u8,
        0x00u8,
        0x00u8,
        0x01u8,
        0x00u8,
        spec_exif_value(transform),
        0x00u8,
        0x00u8,
        0x00u8,
        0x00u8,
        0x00u8,
        0x00u8,
    ]
}

/// AT-17. The block a stripped image gets for its orientation value: none
/// when the value names no transform, and the transform's block otherwise.
pub closed spec fn spec_orientation_block(tag: u16) -> Option<Seq<u8>> {
    if spec_transform(tag) is Upright {
        None
    } else {
        Some(spec_orientation_exif(spec_transform(tag)))
    }
}

/// AT-17. The transform whose block some bytes are, if they are one of the
/// eight blocks.
pub closed spec fn spec_orientation_of_block(bytes: Seq<u8>) -> Option<Transform> {
    if bytes.len() == 26 && 1 <= bytes[19] <= 8 && bytes == spec_orientation_exif(
        spec_transform(bytes[19] as u16),
    ) {
        Some(spec_transform(bytes[19] as u16))
    } else {
        None
    }
}

/// How to turn an image's stored pixels upright, by the names the `image`
/// crate gives the eight EXIF orientations.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Transform {
    /// EXIF 1: the pixels are upright as stored.
    Upright,
    /// EXIF 2: mirror left to right.
    FlipHorizontal,
    /// EXIF 3: turn by a half turn.
    Rotate180,
    /// EXIF 4: mirror top to bottom.
    FlipVertical,
    /// EXIF 5: a quarter turn clockwise, then mirror left to right.
    Rotate90FlipH,
    /// EXIF 6: a quarter turn clockwise.
    Rotate90,
    /// EXIF 7: three quarter turns clockwise, then mirror left to right.
    Rotate270FlipH,
    /// EXIF 8: three quarter turns clockwise.
    Rotate270,
}

/// The EXIF orientation value of a transform.
fn exif_value(transform: Transform) -> (value: u8)
    ensures
        value == spec_exif_value(transform),
        1 <= value <= 8,
{
    match transform {
        Transform::Upright => 1,
        Transform::FlipHorizontal => 2,
        Transform::Rotate180 => 3,
        Transform::FlipVertical => 4,
        Transform::Rotate90FlipH => 5,
        Transform::Rotate90 => 6,
        Transform::Rotate270FlipH => 7,
        Transform::Rotate270 => 8,
    }
}

/// Decides which transform turns an image upright, from the value of its
/// EXIF `Orientation` tag. The shell passes the value as it read it, and 1
/// for an image without the tag.
///
/// AT-16: the values 1 to 8 give the eight transforms of the EXIF table, 1
/// being no transform; any other value gives no transform either, as for an
/// image without the tag. AT-8: no precondition, no panic.
pub fn orientation_transform(tag: u16) -> (transform: Transform)
    ensures
        transform == spec_transform(tag),
        transform is Upright <==> !(2 <= tag <= 8),
        2 <= tag <= 8 ==> spec_exif_value(transform) == tag,
{
    match tag {
        2 => Transform::FlipHorizontal,
        3 => Transform::Rotate180,
        4 => Transform::FlipVertical,
        5 => Transform::Rotate90FlipH,
        6 => Transform::Rotate90,
        7 => Transform::Rotate270FlipH,
        8 => Transform::Rotate270,
        _ => Transform::Upright,
    }
}

/// Writes the block of a transform: one of the eight constant byte strings.
///
/// AT-17: the block is 26 bytes, a TIFF header and one directory whose one
/// entry is `Orientation` with the transform's value; it holds no other tag,
/// no thumbnail and no second directory, and the eight blocks differ in one
/// byte alone. AT-8: no precondition, no panic.
pub fn orientation_exif(transform: Transform) -> (block: Vec<u8>)
    ensures
        block@ == spec_orientation_exif(transform),
        block@.len() == 26,
{
    let bytes: [u8; 26] = [
        0x4d,
        0x4d,
        0x00,
        0x2a,
        0x00,
        0x00,
        0x00,
        0x08,
        0x00,
        0x01,
        0x01,
        0x12,
        0x00,
        0x03,
        0x00,
        0x00,
        0x00,
        0x01,
        0x00,
        exif_value(transform),
        0x00,
        0x00,
        0x00,
        0x00,
        0x00,
        0x00,
    ];
    let source = bytes.as_slice();
    let mut block: Vec<u8> = Vec::new();
    let mut at: usize = 0;
    while at < source.len()
        invariant
            source@ == spec_orientation_exif(transform),
            at <= source@.len(),
            block@ == source@.subrange(0, at as int),
        decreases source.len() - at,
    {
        block.push(source[at]);
        at += 1;
    }
    block
}

/// Decides which block a stripped image gets, from the value of the EXIF
/// `Orientation` tag the original had.
///
/// AT-17: an image whose value names no transform, 1 or a value outside 1
/// to 8, gets none, so an upright image carries no EXIF at all. Any other
/// gets the block of its transform. AT-8: no precondition, no panic.
pub fn orientation_block(tag: u16) -> (block: Option<Vec<u8>>)
    ensures
        block is Some <==> 2 <= tag <= 8,
        block matches Some(bytes) ==> spec_orientation_block(tag) == Some(bytes@),
        block is None ==> spec_orientation_block(tag) is None,
{
    let transform = orientation_transform(tag);
    if matches!(transform, Transform::Upright) {
        None
    } else {
        Some(orientation_exif(transform))
    }
}

/// Decides whether an EXIF block is one of kyubi's own, and for which
/// transform. `bytes` is the TIFF structure the re-parse found in a
/// processed image.
///
/// AT-17: the answer names a transform exactly when the bytes are that
/// transform's block, byte for byte. A block with any other byte, another
/// length, another tag or another value is none of kyubi's, and is a
/// finding like any other EXIF. AT-8: no precondition, no panic.
pub fn orientation_of_block(bytes: &[u8]) -> (transform: Option<Transform>)
    ensures
        transform == spec_orientation_of_block(bytes@),
        transform matches Some(found) ==> bytes@ == spec_orientation_exif(found),
{
    if bytes.len() != 26 {
        return None;
    }
    // A value outside 1 to 8 names no transform, and the upright block's
    // value, 1, is then not the one found.

    let transform = orientation_transform(u16::from(bytes[19]));
    let own = orientation_exif(transform);
    let mut at: usize = 0;
    while at < 26
        invariant
            bytes@.len() == 26,
            own@ == spec_orientation_exif(transform),
            transform == spec_transform(bytes@[19] as u16),
            at <= 26,
            forall|k: int| 0 <= k < at ==> bytes@[k] == own@[k],
        decreases 26 - at,
    {
        if bytes[at] != own.as_slice()[at] {
            return None;
        }
        at += 1;
    }
    proof {
        assert(bytes@ =~= own@);
    }
    Some(transform)
}

/// AT-16. The eight values and nothing else: 1 to 8 name the transforms of
/// the EXIF table, each a different one, and the value of each transform
/// names it again; 0 and every value above 8 name no transform.
pub proof fn lemma_at16_the_eight_orientations(tag: u16, transform: Transform)
    ensures
        spec_transform(1) is Upright,
        spec_transform(2) is FlipHorizontal,
        spec_transform(3) is Rotate180,
        spec_transform(4) is FlipVertical,
        spec_transform(5) is Rotate90FlipH,
        spec_transform(6) is Rotate90,
        spec_transform(7) is Rotate270FlipH,
        spec_transform(8) is Rotate270,
        tag == 0 || tag > 8 ==> spec_transform(tag) is Upright,
        1 <= spec_exif_value(transform) <= 8,
        spec_transform(spec_exif_value(transform) as u16) == transform,
        1 <= tag <= 8 ==> spec_exif_value(spec_transform(tag)) == tag,
{
}

/// AT-17. What a block holds: 26 bytes, the big-endian TIFF header `MM`, 42
/// and the directory's offset 8; one entry, tag `0x0112`, type 3, count 1,
/// whose value is the transform's; and a next-directory offset of 0. Two
/// transforms have the same block only when they are the same transform.
pub proof fn lemma_at17_a_block_holds_the_orientation_alone(transform: Transform, other: Transform)
    ensures
        spec_orientation_exif(transform).len() == 26,
        spec_orientation_exif(transform).subrange(0, 8) == seq![
            0x4du8,
            0x4du8,
            0x00u8,
            0x2au8,
            0x00u8,
            0x00u8,
            0x00u8,
            0x08u8,
        ],
        spec_orientation_exif(transform).subrange(8, 18) == seq![
            0x00u8,
            0x01u8,
            0x01u8,
            0x12u8,
            0x00u8,
            0x03u8,
            0x00u8,
            0x00u8,
            0x00u8,
            0x01u8,
        ],
        spec_orientation_exif(transform)[18] == 0 && spec_orientation_exif(transform)[19]
            == spec_exif_value(transform),
        spec_orientation_exif(transform).subrange(20, 26) == seq![
            0x00u8,
            0x00u8,
            0x00u8,
            0x00u8,
            0x00u8,
            0x00u8,
        ],
        spec_orientation_exif(transform) == spec_orientation_exif(other) ==> transform == other,
        forall|k: int|
            0 <= k < 26 && k != 19 ==> spec_orientation_exif(transform)[k] == spec_orientation_exif(
                other,
            )[k],
{
}

/// AT-17. A block reads back as its transform, and nothing else is read as
/// one: the recogniser answers a transform exactly for that transform's
/// block. An upright image gets no block, and every other value gets its
/// transform's.
pub proof fn lemma_at17_only_the_eight_blocks_are_recognised(
    bytes: Seq<u8>,
    transform: Transform,
    tag: u16,
)
    ensures
        spec_orientation_of_block(spec_orientation_exif(transform)) == Some(transform),
        spec_orientation_of_block(bytes) == Some(transform) <==> bytes == spec_orientation_exif(
            transform,
        ),
        spec_orientation_block(tag) is None <==> !(2 <= tag <= 8),
        spec_orientation_block(tag) matches Some(block) ==> spec_orientation_of_block(block)
            == Some(spec_transform(tag)),
{
}

} // verus!
