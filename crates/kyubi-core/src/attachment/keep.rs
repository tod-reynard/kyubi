// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The keep lists: which segments, chunks and blocks of an image survive
//! when its metadata is removed without re-encoding it.
//!
//! Component 17 of [verification.md](../../../../docs/verification.md),
//! properties AT-11 to AT-15. On the original-quality path, and for animated
//! images, kyubi keeps the encoded image and removes metadata by allow-list,
//! never by deny-list
//! ([privacy-and-security.md](../../../../docs/privacy-and-security.md#images)):
//! what is not named here is dropped. `kyubi-media` parses the file into its
//! parts, asks a verdict for each part in the file's order, asks
//! [`kept_places`] which of them it writes, and splices those bytes; it
//! compares no marker and no chunk type itself.
//!
//! A [`Verdict`] is `Keep`, `Drop` or `End`. `End` keeps the part and ends
//! the file: nothing after it is written, which is how data appended after a
//! JPEG's end-of-image marker, after a PNG's `IEND` or after a GIF's trailer
//! is dropped.
//!
//! [`webp_flags`] says which flags of a WebP file's `VP8X` chunk are kept
//! once the chunks they announce are gone.
#![expect(
    clippy::byte_char_slices,
    reason = "Verus gives a byte-string literal no value in a specification, and an array of byte literals has one"
)]
#![expect(
    clippy::manual_range_contains,
    reason = "the comparison is the range of marker codes, written as its spec function writes it"
)]
use crate::settings::bytes_eq;
use vstd::prelude::*;

verus! {

/// AT-11. Whether a JPEG marker belongs to the image's coding: the frame
/// headers, the Huffman, arithmetic and quantization tables, the restart
/// interval and markers, the start of image and of a scan, and the
/// hierarchical mode's segments. They are the codes `0xC0` to `0xDF` but
/// for `0xC8`, which is reserved, and `0xD9`, the end of image.
pub closed spec fn spec_jpeg_coding(marker: u8) -> bool {
    0xc0 <= marker <= 0xdf && marker != 0xc8 && marker != 0xd9
}

/// The bytes of `Adobe`, which an APP14 segment that sets the colour
/// transform begins with.
pub closed spec fn adobe() -> Seq<u8> {
    seq![0x41u8, 0x64u8, 0x6fu8, 0x62u8, 0x65u8]
}

/// AT-11. The verdict on one JPEG segment, from its marker code and its
/// data. The end-of-image marker ends the file. A coding segment is kept,
/// and so is an APP14 segment whose data begins with `Adobe`. Everything
/// else is dropped: APP0 to APP13, any other APP14, APP15, comments and
/// every reserved code.
pub closed spec fn spec_jpeg_verdict(marker: u8, data: Seq<u8>) -> Verdict {
    if marker == 0xd9 {
        Verdict::End
    } else if spec_jpeg_coding(marker) || (marker == 0xee && adobe().is_prefix_of(data)) {
        Verdict::Keep
    } else {
        Verdict::Drop
    }
}

/// AT-12. The types of the PNG chunks that are kept: the header, the
/// palette, the image data, transparency, the four colour chunks and the
/// three animation chunks.
pub closed spec fn spec_png_kept(kind: Seq<u8>) -> bool {
    kind == seq![b'I', b'H', b'D', b'R'] || kind == seq![b'P', b'L', b'T', b'E'] || kind == seq![
        b'I',
        b'D',
        b'A',
        b'T',
    ] || kind == seq![b't', b'R', b'N', b'S'] || kind == seq![b's', b'R', b'G', b'B'] || kind
        == seq![b'g', b'A', b'M', b'A'] || kind == seq![b'c', b'H', b'R', b'M'] || kind == seq![
        b'c',
        b'I',
        b'C',
        b'P',
    ] || kind == seq![b'a', b'c', b'T', b'L'] || kind == seq![b'f', b'c', b'T', b'L'] || kind
        == seq![b'f', b'd', b'A', b'T']
}

/// AT-12. The verdict on one PNG chunk, from its type as the four bytes the
/// file holds. `IEND` ends the file, a type on the list is kept, and every
/// other chunk is dropped: text chunks, `eXIf`, `tIME`, `iCCP`, `pHYs` and
/// any type the list does not name.
pub closed spec fn spec_png_verdict(kind: Seq<u8>) -> Verdict {
    if kind == seq![b'I', b'E', b'N', b'D'] {
        Verdict::End
    } else if spec_png_kept(kind) {
        Verdict::Keep
    } else {
        Verdict::Drop
    }
}

/// AT-13. The verdict on one WebP chunk, from its four-byte code. The
/// image, alpha and animation chunks are kept: `VP8 `, `VP8L`, `VP8X`,
/// `ALPH`, `ANIM` and `ANMF`. Every other chunk is dropped: `EXIF`, `XMP `,
/// `ICCP` and any code the list does not name. No chunk ends the file.
pub closed spec fn spec_webp_verdict(code: Seq<u8>) -> Verdict {
    if code == seq![b'V', b'P', b'8', b' '] || code == seq![b'V', b'P', b'8', b'L'] || code == seq![
        b'V',
        b'P',
        b'8',
        b'X',
    ] || code == seq![b'A', b'L', b'P', b'H'] || code == seq![b'A', b'N', b'I', b'M'] || code
        == seq![b'A', b'N', b'M', b'F'] {
        Verdict::Keep
    } else {
        Verdict::Drop
    }
}

/// The bytes of `NETSCAPE2.0`, the identifier and code of the application
/// extension that says how often a GIF loops.
pub closed spec fn netscape() -> Seq<u8> {
    seq![0x4eu8, 0x45u8, 0x54u8, 0x53u8, 0x43u8, 0x41u8, 0x50u8, 0x45u8, 0x32u8, 0x2eu8, 0x30u8]
}

/// AT-14. The verdict on one block of a GIF. The trailer (`0x3B`) ends the
/// file. An image (`0x2C`) is kept. Of the extensions (`0x21`), the graphic
/// control extension (`0xF9`) is kept, and the application extension
/// (`0xFF`) whose eleven bytes are `NETSCAPE2.0`, the loop count. Everything
/// else is dropped: comments, plain text, every other application
/// extension, and a block of any other kind.
pub closed spec fn spec_gif_verdict(block: GifBlock<'_>) -> Verdict {
    if block.introducer == 0x3b {
        Verdict::End
    } else if block.introducer == 0x2c {
        Verdict::Keep
    } else if block.introducer == 0x21 && (block.label == 0xf9 || (block.label == 0xff
        && block.application@ == netscape())) {
        Verdict::Keep
    } else {
        Verdict::Drop
    }
}

/// AT-15. Whether a part that ends the file stands among the first `count`.
pub closed spec fn spec_ended(verdicts: Seq<Verdict>, count: nat) -> bool
    decreases count,
{
    if count == 0 || count > verdicts.len() {
        false
    } else {
        spec_ended(verdicts, (count - 1) as nat) || verdicts[count - 1] is End
    }
}

/// AT-15. The parts written among the first `count`, by their places in the
/// list and in its order: every part that is not dropped and stands before
/// or at the first part that ends the file.
pub closed spec fn spec_kept_places(verdicts: Seq<Verdict>, count: nat) -> Seq<int>
    decreases count,
{
    if count == 0 || count > verdicts.len() {
        Seq::empty()
    } else {
        let before = spec_kept_places(verdicts, (count - 1) as nat);
        if spec_ended(verdicts, (count - 1) as nat) || verdicts[count - 1] is Drop {
            before
        } else {
            before.push(count - 1)
        }
    }
}

/// AT-13. The flags of a WebP file's `VP8X` chunk after stripping. The
/// alpha flag (`0x10`) and the animation flag (`0x02`) stay as they were,
/// since the chunks they announce are kept. The ICC flag (`0x20`), the XMP
/// flag (`0x04`) and the reserved bits are cleared, since those chunks are
/// dropped. The EXIF flag (`0x08`) is set exactly when kyubi puts its own
/// orientation block in (AT-17).
pub closed spec fn spec_webp_flags(flags: u8, orientation_block: bool) -> u8 {
    if orientation_block {
        (flags & 0x12) | 0x08
    } else {
        flags & 0x12
    }
}

/// What becomes of one part of a file whose metadata is removed by
/// allow-list.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// The part is written.
    Keep,
    /// The part is left out.
    Drop,
    /// The part is written and ends the file: nothing after it is.
    End,
}

/// One block of a GIF after its header, as the shell's reader found it.
#[derive(Clone, Copy)]
pub struct GifBlock<'a> {
    /// The byte the block starts with: `0x2C` an image, `0x21` an extension,
    /// `0x3B` the trailer.
    pub introducer: u8,
    /// An extension's label, the byte after the introducer; any value for a
    /// block that is no extension.
    pub label: u8,
    /// An application extension's identifier and authentication code, the
    /// eleven bytes of its first sub-block; empty for any other block.
    pub application: &'a [u8],
}

/// Whether `data` begins with `word`.
fn starts_with(data: &[u8], word: &[u8]) -> (r: bool)
    ensures
        r == word@.is_prefix_of(data@),
{
    if data.len() < word.len() {
        return false;
    }
    let mut at: usize = 0;
    while at < word.len()
        invariant
            word@.len() <= data@.len(),
            at <= word@.len(),
            forall|k: int| 0 <= k < at ==> data@[k] == word@[k],
        decreases word.len() - at,
    {
        if data[at] != word[at] {
            return false;
        }
        at += 1;
    }
    true
}

/// Decides what becomes of one JPEG segment. `marker` is the segment's
/// marker code, the byte after `0xFF`, and `data` the segment's data
/// without its length; only the first five bytes are read.
///
/// AT-11: the end-of-image marker (`0xD9`) is kept and ends the file. The
/// coding segments are kept (`0xC0` to `0xDF` but for the reserved `0xC8`),
/// and an APP14 segment (`0xEE`) whose data begins with `Adobe`. Everything
/// else is dropped. AT-8: no precondition, no panic.
pub fn jpeg_verdict(marker: u8, data: &[u8]) -> (verdict: Verdict)
    ensures
        verdict == spec_jpeg_verdict(marker, data@),
{
    let adobe_word: [u8; 5] = [0x41, 0x64, 0x6f, 0x62, 0x65];
    if marker == 0xd9 {
        Verdict::End
    } else if (0xc0 <= marker && marker <= 0xdf && marker != 0xc8) || (marker == 0xee
        && starts_with(data, adobe_word.as_slice())) {
        Verdict::Keep
    } else {
        Verdict::Drop
    }
}

/// Decides what becomes of one PNG chunk. `kind` is the chunk's type as the
/// four bytes the file holds.
///
/// AT-12: `IEND` is kept and ends the file. `IHDR`, `PLTE`, `IDAT`, `tRNS`,
/// `sRGB`, `gAMA`, `cHRM`, `cICP`, `acTL`, `fcTL` and `fdAT` are kept.
/// Every other chunk is dropped, a type of another length included; types
/// are compared byte for byte. AT-8: no precondition, no panic.
pub fn png_verdict(kind: &[u8]) -> (verdict: Verdict)
    ensures
        verdict == spec_png_verdict(kind@),
{
    let iend: [u8; 4] = [b'I', b'E', b'N', b'D'];
    let ihdr: [u8; 4] = [b'I', b'H', b'D', b'R'];
    let plte: [u8; 4] = [b'P', b'L', b'T', b'E'];
    let idat: [u8; 4] = [b'I', b'D', b'A', b'T'];
    let trns: [u8; 4] = [b't', b'R', b'N', b'S'];
    let srgb: [u8; 4] = [b's', b'R', b'G', b'B'];
    let gama: [u8; 4] = [b'g', b'A', b'M', b'A'];
    let chrm: [u8; 4] = [b'c', b'H', b'R', b'M'];
    let cicp: [u8; 4] = [b'c', b'I', b'C', b'P'];
    let actl: [u8; 4] = [b'a', b'c', b'T', b'L'];
    let fctl: [u8; 4] = [b'f', b'c', b'T', b'L'];
    let fdat: [u8; 4] = [b'f', b'd', b'A', b'T'];
    if bytes_eq(kind, iend.as_slice()) {
        Verdict::End
    } else if bytes_eq(kind, ihdr.as_slice()) || bytes_eq(kind, plte.as_slice()) || bytes_eq(
        kind,
        idat.as_slice(),
    ) || bytes_eq(kind, trns.as_slice()) || bytes_eq(kind, srgb.as_slice()) || bytes_eq(
        kind,
        gama.as_slice(),
    ) || bytes_eq(kind, chrm.as_slice()) || bytes_eq(kind, cicp.as_slice()) || bytes_eq(
        kind,
        actl.as_slice(),
    ) || bytes_eq(kind, fctl.as_slice()) || bytes_eq(kind, fdat.as_slice()) {
        Verdict::Keep
    } else {
        Verdict::Drop
    }
}

/// Decides what becomes of one WebP chunk. `code` is the chunk's four-byte
/// code as the file holds it, and the same question is asked of the chunks
/// inside an animation frame.
///
/// AT-13: `VP8 `, `VP8L`, `VP8X`, `ALPH`, `ANIM` and `ANMF` are kept, and
/// every other chunk is dropped; no chunk ends the file. Codes are compared
/// byte for byte. AT-8: no precondition, no panic.
pub fn webp_verdict(code: &[u8]) -> (verdict: Verdict)
    ensures
        verdict == spec_webp_verdict(code@),
        !(verdict is End),
{
    let vp8: [u8; 4] = [b'V', b'P', b'8', b' '];
    let vp8l: [u8; 4] = [b'V', b'P', b'8', b'L'];
    let vp8x: [u8; 4] = [b'V', b'P', b'8', b'X'];
    let alph: [u8; 4] = [b'A', b'L', b'P', b'H'];
    let anim: [u8; 4] = [b'A', b'N', b'I', b'M'];
    let anmf: [u8; 4] = [b'A', b'N', b'M', b'F'];
    if bytes_eq(code, vp8.as_slice()) || bytes_eq(code, vp8l.as_slice()) || bytes_eq(
        code,
        vp8x.as_slice(),
    ) || bytes_eq(code, alph.as_slice()) || bytes_eq(code, anim.as_slice()) || bytes_eq(
        code,
        anmf.as_slice(),
    ) {
        Verdict::Keep
    } else {
        Verdict::Drop
    }
}

/// Decides what becomes of one block of a GIF.
///
/// AT-14: the trailer is kept and ends the file; an image is kept; of the
/// extensions the graphic control extension and the `NETSCAPE2.0`
/// application extension are kept; everything else is dropped. AT-8: no
/// precondition, no panic.
pub fn gif_verdict(block: GifBlock<'_>) -> (verdict: Verdict)
    ensures
        verdict == spec_gif_verdict(block),
{
    let loop_word: [u8; 11] = [0x4e, 0x45, 0x54, 0x53, 0x43, 0x41, 0x50, 0x45, 0x32, 0x2e, 0x30];
    if block.introducer == 0x3b {
        Verdict::End
    } else if block.introducer == 0x2c || (block.introducer == 0x21 && (block.label == 0xf9 || (
    block.label == 0xff && bytes_eq(block.application, loop_word.as_slice())))) {
        Verdict::Keep
    } else {
        Verdict::Drop
    }
}

/// Names the parts of a file that are written, from the verdict on each
/// part in the file's order.
///
/// AT-15: the answer holds the places of the parts that are not dropped
/// and stand before or at the first part that ends the file, each once and
/// in order. So nothing after an `End` is written, a dropped part never is,
/// and every kept part before the end is. AT-8: no precondition, no panic.
pub fn kept_places(verdicts: &[Verdict]) -> (kept: Vec<usize>)
    ensures
        kept@.map_values(|i: usize| i as int) == spec_kept_places(verdicts@, verdicts@.len()),
{
    let mut kept: Vec<usize> = Vec::new();
    let mut at: usize = 0;
    while at < verdicts.len()
        invariant
            at <= verdicts@.len(),
            !spec_ended(verdicts@, at as nat),
            kept@.map_values(|i: usize| i as int) == spec_kept_places(verdicts@, at as nat),
        decreases verdicts.len() - at,
    {
        match verdicts[at] {
            Verdict::Keep => {
                kept.push(at);
            },
            Verdict::Drop => {},
            Verdict::End => {
                kept.push(at);
                proof {
                    lemma_nothing_after_the_end(verdicts@, (at + 1) as nat, verdicts@.len());
                }
                return kept;
            },
        }
        at += 1;
    }
    kept
}

/// Decides the flags byte of a WebP file's `VP8X` chunk after stripping.
/// `flags` is the byte the file holds, and `orientation_block` says whether
/// kyubi puts its own orientation block into the file (AT-17).
///
/// AT-13: the alpha and animation flags stay as they were; the ICC and XMP
/// flags and the reserved bits are cleared; the EXIF flag is set exactly
/// when the orientation block goes in. AT-8: no precondition, no panic.
pub fn webp_flags(flags: u8, orientation_block: bool) -> (kept: u8)
    ensures
        kept == spec_webp_flags(flags, orientation_block),
{
    if orientation_block {
        (flags & 0x12) | 0x08
    } else {
        flags & 0x12
    }
}

/// AT-11. Which JPEG segments survive, marker by marker. The end of image
/// ends the file. The start of image, the frame headers, the Huffman,
/// arithmetic and quantization tables, the restart interval and markers, a
/// scan's start and the number of lines are kept. APP0 to APP13, APP15 and
/// comments are dropped whatever they hold, and APP14 is kept only when its
/// data begins with `Adobe`.
pub proof fn lemma_at11_jpeg_keeps_only_the_coding_segments(marker: u8, data: Seq<u8>)
    ensures
        spec_jpeg_verdict(0xd9, data) is End,
        spec_jpeg_verdict(marker, data) is End <==> marker == 0xd9,
        spec_jpeg_verdict(0xd8, data) is Keep,
        spec_jpeg_verdict(0xc0, data) is Keep && spec_jpeg_verdict(0xc2, data) is Keep,
        spec_jpeg_verdict(0xc4, data) is Keep && spec_jpeg_verdict(0xcc, data) is Keep,
        spec_jpeg_verdict(0xda, data) is Keep && spec_jpeg_verdict(0xdb, data) is Keep,
        spec_jpeg_verdict(0xdc, data) is Keep && spec_jpeg_verdict(0xdd, data) is Keep,
        0xd0 <= marker <= 0xd7 ==> spec_jpeg_verdict(marker, data) is Keep,
        0xe0 <= marker <= 0xed || marker == 0xef ==> spec_jpeg_verdict(marker, data) is Drop,
        marker == 0xfe ==> spec_jpeg_verdict(marker, data) is Drop,
        marker < 0xc0 || marker == 0xc8 || marker >= 0xf0 ==> spec_jpeg_verdict(
            marker,
            data,
        ) is Drop,
        spec_jpeg_verdict(0xee, data) is Keep <==> data.len() >= 5 && data[0] == b'A' && data[1]
            == b'd' && data[2] == b'o' && data[3] == b'b' && data[4] == b'e',
        spec_jpeg_verdict(marker, data) is Keep ==> (0xc0 <= marker <= 0xdf) || marker == 0xee,
{
}

/// AT-12, AT-13, AT-14. Which chunks and blocks survive. A PNG's text
/// chunks, `eXIf`, `tIME`, `iCCP` and `pHYs` are dropped, and `IEND` ends
/// the file. A WebP's `EXIF`, `XMP ` and `ICCP` chunks are dropped, and no
/// chunk ends the file. A GIF's comments and its application extensions
/// other than the loop count are dropped, and the trailer ends the file.
pub proof fn lemma_at12_metadata_chunks_are_dropped(block: GifBlock<'_>)
    ensures
        spec_png_verdict(seq![b'I', b'E', b'N', b'D']) is End,
        spec_png_verdict(seq![b'I', b'D', b'A', b'T']) is Keep,
        spec_png_verdict(seq![b't', b'E', b'X', b't']) is Drop,
        spec_png_verdict(seq![b'z', b'T', b'X', b't']) is Drop,
        spec_png_verdict(seq![b'i', b'T', b'X', b't']) is Drop,
        spec_png_verdict(seq![b'e', b'X', b'I', b'f']) is Drop,
        spec_png_verdict(seq![b't', b'I', b'M', b'E']) is Drop,
        spec_png_verdict(seq![b'i', b'C', b'C', b'P']) is Drop,
        spec_png_verdict(seq![b'p', b'H', b'Y', b's']) is Drop,
        spec_webp_verdict(seq![b'V', b'P', b'8', b'X']) is Keep,
        spec_webp_verdict(seq![b'E', b'X', b'I', b'F']) is Drop,
        spec_webp_verdict(seq![b'X', b'M', b'P', b' ']) is Drop,
        spec_webp_verdict(seq![b'I', b'C', b'C', b'P']) is Drop,
        forall|code: Seq<u8>| !(#[trigger] spec_webp_verdict(code) is End),
        spec_gif_verdict(block) is End <==> block.introducer == 0x3b,
        block.introducer == 0x2c ==> spec_gif_verdict(block) is Keep,
        block.introducer == 0x21 && block.label == 0xfe ==> spec_gif_verdict(block) is Drop,
        block.introducer == 0x21 && block.label == 0x01 ==> spec_gif_verdict(block) is Drop,
        block.introducer == 0x21 && block.label == 0xf9 ==> spec_gif_verdict(block) is Keep,
        block.introducer == 0x21 && block.label == 0xff ==> (spec_gif_verdict(block) is Keep
            <==> block.application@ == netscape()),
        netscape() == seq![b'N', b'E', b'T', b'S', b'C', b'A', b'P', b'E', b'2', b'.', b'0'],
        adobe() == seq![b'A', b'd', b'o', b'b', b'e'],
{
}

/// AT-12. The PNG keep list as a bound over every chunk type, byte by byte.
/// A chunk is kept exactly when its type is four bytes long and is one of
/// eleven: the critical chunks `IHDR`, `PLTE` and `IDAT`; transparency,
/// `tRNS`; the four that place the colours, `sRGB`, `gAMA`, `cHRM` and
/// `cICP`; and the three of an animation, `acTL`, `fcTL` and `fdAT`. `IEND`
/// alone ends the file. So every other type is dropped, whether or not
/// anybody has heard of it: this is an allow-list, and one type more is not
/// this list.
pub proof fn lemma_at12_png_keeps_only_the_listed_types(kind: Seq<u8>)
    ensures
        spec_png_verdict(kind) is Keep <==> kind.len() == 4 && {
            // The critical chunks but for the end.
            ||| kind[0] == b'I' && kind[1] == b'H' && kind[2] == b'D' && kind[3] == b'R'
            ||| kind[0] == b'P' && kind[1] == b'L' && kind[2] == b'T' && kind[3] == b'E'
            ||| kind[0] == b'I' && kind[1] == b'D' && kind[2] == b'A' && kind[3]
                == b'T'
            // Transparency.
            ||| kind[0] == b't' && kind[1] == b'R' && kind[2] == b'N' && kind[3]
                == b'S'
            // Colour.
            ||| kind[0] == b's' && kind[1] == b'R' && kind[2] == b'G' && kind[3] == b'B'
            ||| kind[0] == b'g' && kind[1] == b'A' && kind[2] == b'M' && kind[3] == b'A'
            ||| kind[0] == b'c' && kind[1] == b'H' && kind[2] == b'R' && kind[3] == b'M'
            ||| kind[0] == b'c' && kind[1] == b'I' && kind[2] == b'C' && kind[3]
                == b'P'
            // Animation.
            ||| kind[0] == b'a' && kind[1] == b'c' && kind[2] == b'T' && kind[3] == b'L'
            ||| kind[0] == b'f' && kind[1] == b'c' && kind[2] == b'T' && kind[3] == b'L'
            ||| kind[0] == b'f' && kind[1] == b'd' && kind[2] == b'A' && kind[3] == b'T'
        },
        spec_png_verdict(kind) is End <==> kind.len() == 4 && kind[0] == b'I' && kind[1] == b'E'
            && kind[2] == b'N' && kind[3] == b'D',
{
    if kind.len() == 4 {
        assert(kind =~= seq![kind[0], kind[1], kind[2], kind[3]]);
    }
}

/// AT-13. The WebP keep list as a bound over every chunk code, byte by byte.
/// A chunk is kept exactly when its code is four bytes long and is one of
/// six: the image data `VP8 ` and `VP8L`, the header `VP8X`, the alpha plane
/// `ALPH`, and `ANIM` and `ANMF` of an animation. No chunk ends the file, so
/// every other code is dropped, whatever it is.
pub proof fn lemma_at13_webp_keeps_only_the_listed_codes(code: Seq<u8>)
    ensures
        spec_webp_verdict(code) is Keep <==> code.len() == 4 && {
            ||| code[0] == b'V' && code[1] == b'P' && code[2] == b'8' && (code[3] == b' ' || code[3]
                == b'L' || code[3] == b'X')
            ||| code[0] == b'A' && code[1] == b'L' && code[2] == b'P' && code[3] == b'H'
            ||| code[0] == b'A' && code[1] == b'N' && code[2] == b'I' && code[3] == b'M'
            ||| code[0] == b'A' && code[1] == b'N' && code[2] == b'M' && code[3] == b'F'
        },
        !(spec_webp_verdict(code) is End),
{
    if code.len() == 4 {
        assert(code =~= seq![code[0], code[1], code[2], code[3]]);
    }
}

/// AT-14. The GIF keep list as a bound over every block. A block is kept
/// exactly when it is an image (`0x2C`) or an extension (`0x21`) of one of
/// two kinds: the graphic control extension (`0xF9`), and the application
/// extension (`0xFF`) whose eleven bytes spell `NETSCAPE2.0`. The trailer
/// (`0x3B`) alone ends the file. So an extension with any other label, and a
/// block with any other introducer, is dropped.
pub proof fn lemma_at14_gif_keeps_only_the_listed_blocks(block: GifBlock<'_>)
    ensures
        spec_gif_verdict(block) is Keep <==> {
            let id = block.application@;
            ||| block.introducer == 0x2c
            ||| block.introducer == 0x21 && block.label == 0xf9
            ||| block.introducer == 0x21 && block.label == 0xff && id.len() == 11 && id[0] == b'N'
                && id[1] == b'E' && id[2] == b'T' && id[3] == b'S' && id[4] == b'C' && id[5] == b'A'
                && id[6] == b'P' && id[7] == b'E' && id[8] == b'2' && id[9] == b'.' && id[10]
                == b'0'
        },
        spec_gif_verdict(block) is End <==> block.introducer == 0x3b,
{
    let id = block.application@;
    if id.len() == 11 {
        assert(id =~= seq![
            id[0],
            id[1],
            id[2],
            id[3],
            id[4],
            id[5],
            id[6],
            id[7],
            id[8],
            id[9],
            id[10],
        ]);
    }
}

/// AT-15. The parts written are exactly the ones that are not dropped and
/// that no ending part stands before, each once and in the file's order.
pub proof fn lemma_at15_nothing_after_the_end_is_written(verdicts: Seq<Verdict>)
    ensures
        forall|i: int| #[trigger]
            spec_kept_places(verdicts, verdicts.len()).contains(i) <==> 0 <= i < verdicts.len()
                && !(verdicts[i] is Drop) && forall|j: int|
                0 <= j < i ==> !(#[trigger] verdicts[j] is End),
        forall|a: int, b: int|
            #![trigger spec_kept_places(verdicts, verdicts.len())[a], spec_kept_places(verdicts, verdicts.len())[b]]
            0 <= a < b < spec_kept_places(verdicts, verdicts.len()).len() ==> spec_kept_places(
                verdicts,
                verdicts.len(),
            )[a] < spec_kept_places(verdicts, verdicts.len())[b],
{
    lemma_kept_among_the_first(verdicts, verdicts.len());
}

/// Once a part that ends the file stands among the first `count`, it stands
/// among every longer prefix, and the parts after the first `count` add
/// nothing to the places written.
proof fn lemma_nothing_after_the_end(verdicts: Seq<Verdict>, count: nat, longer: nat)
    requires
        count <= longer <= verdicts.len(),
        spec_ended(verdicts, count),
    ensures
        spec_ended(verdicts, longer),
        spec_kept_places(verdicts, longer) == spec_kept_places(verdicts, count),
    decreases longer - count,
{
    if longer > count {
        lemma_nothing_after_the_end(verdicts, count, (longer - 1) as nat);
    }
}

/// AT-15's clauses for the first `count` parts: a part is ended exactly when
/// one of them ends the file; the places written are those of the parts
/// among them that are not dropped and that no ending part stands before,
/// each once, in order.
proof fn lemma_kept_among_the_first(verdicts: Seq<Verdict>, count: nat)
    requires
        count <= verdicts.len(),
    ensures
        spec_ended(verdicts, count) <==> exists|j: int|
            0 <= j < count && #[trigger] verdicts[j] is End,
        forall|i: int| #[trigger]
            spec_kept_places(verdicts, count).contains(i) <==> 0 <= i < count && !(
            verdicts[i] is Drop) && forall|j: int| 0 <= j < i ==> !(#[trigger] verdicts[j] is End),
        forall|k: int|
            0 <= k < spec_kept_places(verdicts, count).len() ==> 0 <= #[trigger] spec_kept_places(
                verdicts,
                count,
            )[k] < count,
        forall|a: int, b: int|
            #![trigger spec_kept_places(verdicts, count)[a], spec_kept_places(verdicts, count)[b]]
            0 <= a < b < spec_kept_places(verdicts, count).len() ==> spec_kept_places(
                verdicts,
                count,
            )[a] < spec_kept_places(verdicts, count)[b],
    decreases count,
{
    if count > 0 {
        let last = (count - 1) as int;
        lemma_kept_among_the_first(verdicts, (count - 1) as nat);
        let before = spec_kept_places(verdicts, (count - 1) as nat);
        let now = spec_kept_places(verdicts, count);
        if !(spec_ended(verdicts, (count - 1) as nat) || verdicts[last] is Drop) {
            assert forall|i: int| #[trigger]
                now.contains(i) <==> 0 <= i < count && !(verdicts[i] is Drop) && forall|j: int|
                    0 <= j < i ==> !(#[trigger] verdicts[j] is End) by {
                if i == last {
                    assert(now[before.len() as int] == last);
                } else if before.contains(i) {
                    let k = choose|k: int| 0 <= k < before.len() && before[k] == i;
                    assert(now[k] == i);
                }
            }
        }
    }
}

/// AT-13. The flags kept, bit by bit: the alpha and the animation flag are
/// the file's own; the ICC flag, the XMP flag and the three reserved bits
/// are clear; the EXIF flag is set exactly when the orientation block goes
/// in.
pub proof fn lemma_at13_only_the_alpha_and_animation_flags_stay(flags: u8, orientation_block: bool)
    ensures
        spec_webp_flags(flags, orientation_block) & 0x10 == flags & 0x10,
        spec_webp_flags(flags, orientation_block) & 0x02 == flags & 0x02,
        spec_webp_flags(flags, orientation_block) & 0x20 == 0,
        spec_webp_flags(flags, orientation_block) & 0x04 == 0,
        spec_webp_flags(flags, orientation_block) & 0xc1 == 0,
        spec_webp_flags(flags, orientation_block) & 0x08 != 0 <==> orientation_block,
{
    let kept = flags & 0x12;
    let marked = kept | 0x08;
    assert(kept & 0x10 == flags & 0x10 && kept & 0x02 == flags & 0x02 && kept & 0x20 == 0 && kept
        & 0x04 == 0 && kept & 0xc1 == 0 && kept & 0x08 == 0) by (bit_vector)
        requires
            kept == flags & 0x12,
    ;
    assert(marked & 0x10 == flags & 0x10 && marked & 0x02 == flags & 0x02 && marked & 0x20 == 0
        && marked & 0x04 == 0 && marked & 0xc1 == 0 && marked & 0x08 != 0) by (bit_vector)
        requires
            marked == (flags & 0x12) | 0x08,
    ;
}

} // verus!
