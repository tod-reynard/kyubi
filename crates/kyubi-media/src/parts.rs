// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The parts of a JPEG, PNG, WebP or GIF file in the file's order, the
//! core's verdict on each, and the strip that writes the parts the core
//! keeps (AT-11 to AT-15, AT-17;
//! [verification.md §17](../../../docs/verification.md#17-attachment-decisions)).
//!
//! This module finds where each part begins and ends, which is the format's
//! structure, and hands the core the facts the keep lists read: a JPEG
//! segment's marker and data, a PNG chunk's type, a WebP chunk's code, a
//! GIF block's introducer, label and application name. The verdicts, which
//! parts are written ([`kept_places`]), the `VP8X` flags and the orientation
//! block are the core's answers; nothing here compares a marker, a chunk type
//! or a flag to decide what stays. Bytes after the part that ends a file are
//! listed as one more part, with the verdict `Drop`: they belong to no part
//! a keep list names, and AT-15 writes nothing after the end in any case.
//!
//! The JPEG walk is kyubi's own because img-parts 0.4.2's `Jpeg` lists
//! segments only up to the first start of scan and keeps the rest of the
//! file, later scans, tables and trailing data included, as one opaque
//! block (`jpeg/image.rs`, read 2026-12-07). The GIF walk is kyubi's own
//! because img-parts reads no GIF. PNG and WebP chunks come from img-parts.

use std::ops::Range;

use img_parts::jpeg::Jpeg;
use img_parts::png::Png;
use img_parts::riff::{RiffChunk, RiffContent};
use img_parts::webp::{CHUNK_ANMF, CHUNK_EXIF, CHUNK_VP8X, WebP};
use img_parts::{Bytes, ImageEXIF};
use kyubi_core::attachment::{
    GifBlock, Verdict, gif_verdict, jpeg_verdict, kept_places, png_verdict, webp_flags,
    webp_verdict,
};

use crate::decode::ImageFormat;

/// One part of a file: the core's verdict on it and where its bytes are.
#[derive(Clone, Debug)]
pub(crate) struct Part {
    /// The keep list's verdict.
    pub verdict: Verdict,
    /// The part's bytes in the file, all of them: marker or header, data,
    /// and for a JPEG scan the entropy-coded data after it.
    pub span: Range<usize>,
}

/// A file listed as a header the format requires, then its parts.
#[derive(Clone, Debug)]
pub(crate) struct Listing {
    /// The bytes before the first part: a PNG signature, a GIF header with
    /// its screen descriptor and global colour table. Empty for a JPEG,
    /// whose start-of-image marker is a part.
    pub head: Range<usize>,
    /// The parts, in the file's order.
    pub parts: Vec<Part>,
    /// For a GIF, how many images it holds.
    pub images: usize,
    /// For a WebP file, the parsed RIFF structure the strip rewrites.
    webp: Option<WebPListing>,
}

#[derive(Clone, Debug)]
struct WebPListing {
    file: WebP,
    /// The verdicts on the chunks inside each animation frame, by the
    /// frame's place among the top-level chunks.
    frames: Vec<(usize, FrameChunks)>,
}

#[derive(Clone, Debug)]
struct FrameChunks {
    /// The frame header before the frame's chunks.
    header: Bytes,
    /// Each chunk's bytes as the frame holds them, with its verdict.
    chunks: Vec<(Verdict, Bytes)>,
}

impl Listing {
    /// The places of the parts the core keeps.
    pub(crate) fn kept(&self) -> Vec<usize> {
        let verdicts: Vec<Verdict> = self.parts.iter().map(|p| p.verdict).collect();
        kept_places(&verdicts)
    }

    /// The places of the parts a strip leaves out: those the keep list drops
    /// and those after the end.
    pub(crate) fn dropped(&self) -> Vec<usize> {
        // Both run in the file's order, so one pass is enough: a file can
        // have millions of parts (B581).
        let mut kept = self.kept().into_iter().peekable();
        (0..self.parts.len())
            .filter(|place| kept.next_if_eq(place).is_none())
            .collect()
    }

    /// The place of the last part, where that is the bytes after the part
    /// that ends the file.
    pub(crate) fn after_end(&self) -> Option<usize> {
        let last = self.parts.len().checked_sub(1)?;
        self.parts
            .iter()
            .take(last)
            .any(|part| part.verdict == Verdict::End)
            .then_some(last)
    }

    /// Whether the parts inside a WebP animation frame include one the
    /// keep list drops.
    pub(crate) fn frame_drops(&self) -> usize {
        self.webp.as_ref().map_or(0, |w| {
            w.frames
                .iter()
                .map(|(_, frame)| {
                    let verdicts: Vec<Verdict> = frame.chunks.iter().map(|c| c.0).collect();
                    frame.chunks.len() - kept_places(&verdicts).len()
                })
                .sum()
        })
    }
}

/// Lists `bytes` as a file of `format`, or `None` when its structure
/// cannot be read.
pub(crate) fn list(format: ImageFormat, bytes: &[u8]) -> Option<Listing> {
    match format {
        ImageFormat::Jpeg => jpeg(bytes),
        ImageFormat::Png => png(bytes),
        ImageFormat::Webp => webp(bytes),
        ImageFormat::Gif => gif(bytes),
    }
}

/// The payload of part `place` if the format's library reads it as an
/// EXIF block: an APP1 segment with the EXIF prefix, an `eXIf` chunk, an
/// `EXIF` chunk. Each part is read on its own, wrapped in the smallest
/// file of its format.
pub(crate) fn exif_payload(
    format: ImageFormat,
    bytes: &[u8],
    listing: &Listing,
    place: usize,
) -> Option<Bytes> {
    let part = listing.parts.get(place)?;
    let own = bytes.get(part.span.clone())?;
    match format {
        ImageFormat::Jpeg => {
            // The file's own start-of-image marker, the part, and an
            // end-of-image marker, which img-parts reads up to before it
            // answers.
            let mut one = Vec::with_capacity(own.len() + 4);
            one.extend_from_slice(bytes.get(..2)?);
            one.extend_from_slice(own);
            one.extend_from_slice(&[0xff, 0xd9]);
            Jpeg::from_bytes(Bytes::from(one)).ok()?.exif()
        }
        ImageFormat::Png => {
            let mut one = bytes.get(listing.head.clone())?.to_vec();
            one.extend_from_slice(own);
            Png::from_bytes(Bytes::from(one)).ok()?.exif()
        }
        ImageFormat::Webp => {
            let chunk = listing.webp.as_ref()?.file.chunks().get(place)?.clone();
            let one = RiffContent::List {
                kind: Some(*b"WEBP"),
                subchunks: vec![chunk],
            };
            WebP::new(RiffChunk::new(*b"RIFF", one)).ok()?.exif()
        }
        ImageFormat::Gif => None,
    }
}

/// Writes the parts the core keeps, and the orientation block `block`
/// where the format's reader finds it. `None` when the file cannot be
/// rewritten, which for a WebP file is a block with no `VP8X` chunk to
/// flag it.
pub(crate) fn strip(
    format: ImageFormat,
    bytes: &[u8],
    listing: &Listing,
    block: Option<Vec<u8>>,
) -> Option<Vec<u8>> {
    if let Some(webp) = &listing.webp {
        return strip_webp(webp, listing, block);
    }
    let mut out = bytes.get(listing.head.clone())?.to_vec();
    for place in listing.kept() {
        out.extend_from_slice(bytes.get(listing.parts.get(place)?.span.clone())?);
    }
    let Some(block) = block else {
        return Some(out);
    };
    match format {
        ImageFormat::Jpeg => {
            let mut file = Jpeg::from_bytes(Bytes::from(out)).ok()?;
            file.set_exif(Some(Bytes::from(block)));
            Some(file.encoder().bytes().to_vec())
        }
        ImageFormat::Png => {
            let mut file = Png::from_bytes(Bytes::from(out)).ok()?;
            file.set_exif(Some(Bytes::from(block)));
            Some(file.encoder().bytes().to_vec())
        }
        // A GIF has no EXIF and so no orientation to carry; a WebP file
        // was handled above.
        ImageFormat::Gif | ImageFormat::Webp => None,
    }
}

fn strip_webp(webp: &WebPListing, listing: &Listing, block: Option<Vec<u8>>) -> Option<Vec<u8>> {
    let kept = listing.kept();
    let mut file = webp.file.clone();
    let mut chunks = Vec::with_capacity(kept.len() + 1);
    for place in kept {
        let mut chunk = webp.file.chunks().get(place)?.clone();
        // The frames are in the file's order.
        if let Ok(at) = webp.frames.binary_search_by_key(&place, |(at, _)| *at)
            && let Some((_, frame)) = webp.frames.get(at)
        {
            let verdicts: Vec<Verdict> = frame.chunks.iter().map(|c| c.0).collect();
            let mut data = frame.header.to_vec();
            for inner in kept_places(&verdicts) {
                data.extend_from_slice(&frame.chunks.get(inner)?.1);
            }
            *chunk.content_mut() = RiffContent::Data(Bytes::from(data));
        }
        chunks.push(chunk);
    }
    let inserted = block.is_some();
    if let Some(block) = block {
        chunks.push(RiffChunk::new(
            CHUNK_EXIF,
            RiffContent::Data(Bytes::from(block)),
        ));
    }
    let vp8x = chunks.iter_mut().find(|c| c.id() == CHUNK_VP8X);
    match vp8x.map(RiffChunk::content_mut) {
        Some(RiffContent::Data(data)) if !data.is_empty() => {
            let mut flagged = data.to_vec();
            flagged[0] = webp_flags(flagged[0], inserted);
            *data = Bytes::from(flagged);
        }
        // A simple (lossy or lossless) file has no flags; it can only hold
        // an EXIF block once it is an extended one, which it never was
        // when it carried no EXIF to read an orientation from.
        _ if inserted => return None,
        _ => {}
    }
    *file.chunks_mut() = chunks;
    Some(file.encoder().bytes().to_vec())
}

/// A JPEG marker with no length and no data: the start and end of image,
/// the restart markers and `TEM` (ITU-T T.81, Table B.1).
const fn lengthless(marker: u8) -> bool {
    matches!(marker, 0x01 | 0xd0..=0xd9)
}

/// A marker followed by entropy-coded data: the start of a scan and the
/// restart markers inside one.
const fn entropy_follows(marker: u8) -> bool {
    matches!(marker, 0xda | 0xd0..=0xd7)
}

/// The marker at or after `at` with its data, and with the entropy-coded data
/// of a scan. Before it there may be fill bytes alone. `None` where the file
/// is broken there or at its end.
fn jpeg_part(b: &[u8], at: usize) -> Option<Part> {
    if *b.get(at)? != 0xff {
        return None;
    }
    // Fill bytes: any number of 0xFF before the marker code.
    let mut start = at;
    while b.get(start + 1) == Some(&0xff) {
        start += 1;
    }
    let marker = *b.get(start + 1)?;
    let mut end = start + 2;
    let data = if lengthless(marker) {
        end..end
    } else {
        let len = usize::from(u16::from_be_bytes([*b.get(end)?, *b.get(end + 1)?]));
        if len < 2 || end + len > b.len() {
            return None;
        }
        let data = end + 2..end + len;
        end += len;
        data
    };
    if entropy_follows(marker) {
        // Entropy-coded data runs to the next marker: a 0xFF that is
        // neither stuffing (0xFF00) nor followed by another fill byte.
        loop {
            match (b.get(end), b.get(end + 1)) {
                (Some(0xff), Some(&next)) if next != 0x00 => break,
                (Some(_), _) => end += 1,
                (None, _) => return None,
            }
        }
    }
    Some(Part {
        verdict: jpeg_verdict(marker, b.get(data)?),
        span: start..end,
    })
}

fn jpeg(b: &[u8]) -> Option<Listing> {
    let mut parts = Vec::new();
    let mut at = 0;
    loop {
        let part = jpeg_part(b, at)?;
        at = part.span.end;
        let last = part.verdict == Verdict::End;
        parts.push(part);
        if last {
            break;
        }
    }
    if at < b.len() {
        parts.push(Part {
            verdict: Verdict::Drop,
            span: at..b.len(),
        });
    }
    Some(Listing {
        head: 0..0,
        parts,
        images: 0,
        webp: None,
    })
}

fn png(b: &[u8]) -> Option<Listing> {
    let file = Png::from_bytes(Bytes::copy_from_slice(b)).ok()?;
    let head = 0..8;
    let mut at = head.end;
    let mut parts = Vec::with_capacity(file.chunks().len() + 1);
    for chunk in file.chunks() {
        let end = at + chunk.len();
        parts.push(Part {
            verdict: png_verdict(&chunk.kind()),
            span: at..end,
        });
        at = end;
    }
    if at > b.len() {
        return None;
    }
    if at < b.len() {
        parts.push(Part {
            verdict: Verdict::Drop,
            span: at..b.len(),
        });
    }
    Some(Listing {
        head,
        parts,
        images: 0,
        webp: None,
    })
}

fn webp(b: &[u8]) -> Option<Listing> {
    let file = WebP::from_bytes(Bytes::copy_from_slice(b)).ok()?;
    // RIFF header: "RIFF", the size and "WEBP".
    let mut at = 12;
    let mut parts = Vec::with_capacity(file.chunks().len() + 1);
    let mut frames = Vec::new();
    for (place, chunk) in file.chunks().iter().enumerate() {
        let end = at + usize::try_from(chunk.len()).ok()?;
        parts.push(Part {
            verdict: webp_verdict(&chunk.id()),
            span: at..end,
        });
        at = end;
        if chunk.id() == CHUNK_ANMF {
            frames.push((place, frame_chunks(chunk.content().data()?)?));
        }
    }
    // The RIFF chunk's own length counts its 8-byte header.
    let riff_end = usize::try_from(file.len()).ok()?;
    if at != riff_end || riff_end > b.len() {
        return None;
    }
    if riff_end < b.len() {
        parts.push(Part {
            verdict: Verdict::Drop,
            span: riff_end..b.len(),
        });
    }
    Some(Listing {
        head: 0..12,
        parts,
        images: 0,
        webp: Some(WebPListing { file, frames }),
    })
}

/// The chunks inside an `ANMF` chunk's data: a 16-byte frame header (its
/// place, size, duration and flags), then RIFF chunks of an ID, a
/// little-endian size, the data and a pad byte to an even length.
fn frame_chunks(data: &Bytes) -> Option<FrameChunks> {
    let spans = frame_chunk_spans(data)?;
    Some(FrameChunks {
        header: data.slice(..16),
        chunks: spans
            .into_iter()
            .map(|(verdict, span)| (verdict, data.slice(span)))
            .collect(),
    })
}

/// Where each chunk of an `ANMF` chunk's data lies, after its 16-byte
/// frame header, with the core's verdict on it; `None` when the header is
/// short or a chunk runs past the end.
fn frame_chunk_spans(data: &[u8]) -> Option<Vec<(Verdict, Range<usize>)>> {
    if data.len() < 16 {
        return None;
    }
    let mut at = 16;
    let mut chunks = Vec::new();
    while at < data.len() {
        let code = data.get(at..at + 4)?;
        let size = u32::from_le_bytes(data.get(at + 4..at + 8)?.try_into().ok()?);
        let size = usize::try_from(size).ok()?;
        let end = at + 8 + size + size % 2;
        if end > data.len() {
            return None;
        }
        chunks.push((webp_verdict(code), at..end));
        at = end;
    }
    Some(chunks)
}

/// Whether a WebP file is as large as what it says of itself (B688):
/// `image-webp` 0.2.4 takes memory for two claims before it looks further,
/// and cannot be given a limit through `image` 0.25.10.
///
/// - A colour profile or an EXIF block gets the size its chunk claims, up to
///   4 GiB. Here it must lie within the file.
/// - A lossy frame gets the size its own header claims, up to 400 MB, and is
///   compared with the picture's size only once it is decoded. Here it must
///   be no larger than the picture, whose size the decoder's limits judge.
///
/// The decoder looks for chunks at the places this walk visits.
pub(crate) fn webp_claims_fit(b: &[u8]) -> bool {
    let canvas = match b.get(12..30) {
        Some(head) if head.starts_with(b"VP8X") => Some((
            u32::from_le_bytes([head[12], head[13], head[14], 0]) + 1,
            u32::from_le_bytes([head[15], head[16], head[17], 0]) + 1,
        )),
        _ => None,
    };
    let mut at = 12;
    while let Some((code, data, next)) = webp_chunk(b, at) {
        let fits = match &code {
            b"ICCP" | b"EXIF" => data.end <= b.len(),
            b"VP8 " => webp_frame_fits(b, data.start, canvas),
            // An animation's frame: 16 bytes, then chunks of its own.
            b"ANMF" => {
                let frame = &b[..data.end.min(b.len())];
                let mut at = data.start.saturating_add(16);
                let mut fits = true;
                while let Some((code, data, next)) = webp_chunk(frame, at) {
                    fits &= code != *b"VP8 " || webp_frame_fits(b, data.start, canvas);
                    at = next;
                }
                fits
            }
            _ => true,
        };
        if !fits {
            return false;
        }
        at = next;
    }
    true
}

/// The RIFF chunk whose header is at `at`: its code, where its data would
/// lie, which may be past the end of `b`, and where the next chunk begins.
fn webp_chunk(b: &[u8], at: usize) -> Option<([u8; 4], Range<usize>, usize)> {
    let head = b.get(at..)?.get(..8)?;
    let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
    let end = (at + 8).saturating_add(size);
    let code = [head[0], head[1], head[2], head[3]];
    Some((code, at + 8..end, end.saturating_add(size % 2)))
}

/// Whether the lossy frame whose data begins at `at` is no larger than
/// `canvas`. A frame too short to say its size is the decoder's to refuse.
fn webp_frame_fits(b: &[u8], at: usize, canvas: Option<(u32, u32)>) -> bool {
    match (canvas, b.get(at..).and_then(|frame| frame.get(6..10))) {
        (Some((width, height)), Some(size)) => {
            u32::from(u16::from_le_bytes([size[0], size[1]]) & 0x3fff) <= width
                && u32::from(u16::from_le_bytes([size[2], size[3]]) & 0x3fff) <= height
        }
        _ => true,
    }
}

fn gif(b: &[u8]) -> Option<Listing> {
    // The header ("GIF87a" or "GIF89a") and the logical screen descriptor,
    // whose packed byte says whether a global colour table follows.
    let packed = *b.get(10)?;
    let mut at = 13 + colour_table(packed);
    if at > b.len() {
        return None;
    }
    let head = 0..at;
    let mut parts = Vec::new();
    let mut images = 0;
    loop {
        let introducer = *b.get(at)?;
        let (label, application, end) = match introducer {
            // An extension: its label, then data sub-blocks; an application
            // extension's first sub-block is its eleven-byte name.
            0x21 => {
                let label = *b.get(at + 1)?;
                let application = match b.get(at + 2) {
                    Some(&11) if label == 0xff => b.get(at + 3..at + 14)?,
                    _ => &[][..],
                };
                (label, application, sub_blocks(b, at + 2)?)
            }
            // An image: its descriptor, a local colour table, the LZW code
            // size and the data sub-blocks.
            0x2c => {
                images += 1;
                let table = colour_table(*b.get(at + 9)?);
                (0, &[][..], sub_blocks(b, at + 10 + table + 1)?)
            }
            // The trailer, one byte.
            0x3b => (0, &[][..], at + 1),
            // A block of no known kind has no length to skip by.
            _ => return None,
        };
        let verdict = gif_verdict(GifBlock {
            introducer,
            label,
            application,
        });
        parts.push(Part {
            verdict,
            span: at..end,
        });
        at = end;
        if verdict == Verdict::End {
            break;
        }
    }
    if at < b.len() {
        parts.push(Part {
            verdict: Verdict::Drop,
            span: at..b.len(),
        });
    }
    Some(Listing {
        head,
        parts,
        images,
        webp: None,
    })
}

/// The size of the colour table a GIF packed byte announces.
fn colour_table(packed: u8) -> usize {
    if packed & 0x80 == 0 {
        0
    } else {
        3 << ((packed & 0x07) + 1)
    }
}

/// The end of the data sub-blocks starting at `at`: each a size byte and
/// that many bytes, ended by a size of zero.
fn sub_blocks(b: &[u8], mut at: usize) -> Option<usize> {
    loop {
        let size = usize::from(*b.get(at)?);
        at += 1;
        if size == 0 {
            return Some(at);
        }
        at += size;
        if at > b.len() {
            return None;
        }
    }
}

/// Kani's bounded model checks (docs/testing-and-automation.md, 9. Bounded
/// model checking with Kani) of the walks written here: what passes is
/// model-checked up to the bound, not verified. The PNG and WebP walks are
/// img-parts' own and are not checked; the chunks of a WebP animation frame
/// are kyubi's.
///
/// Each harness checks every file of one fixed length, a few lengths per
/// walk, or one step of a walk from anywhere in it. A file of symbolic
/// length did not finish in 40 minutes on 2026-12-18, and an 18-byte GIF
/// lost its runner while solving (probably to memory). The harnesses check the listings, not `strip`: Kani unrolls
/// the recursive clone of img-parts' RIFF chunks that `strip` can reach,
/// which did not finish, and with a copy of the kept parts even the 4-byte
/// check lost its runner within three minutes. They call
/// [`frame_chunk_spans`], not `frame_chunks`, whose `Bytes` reference
/// counting is as costly. A listing is held in `ManuallyDrop` because its drop glue reaches those
/// chunks too: the harness drops its parts itself, and leaves only its
/// WebP field, which is `None` for these formats and owns nothing.
#[cfg(kani)]
mod model_check {
    use std::mem::ManuallyDrop;

    use super::{Listing, frame_chunk_spans, gif, jpeg, jpeg_part, webp_claims_fit};

    /// Checks that `listing` lists `bytes` in order: the head first, then
    /// parts that are not empty and do not overlap, the last ending the
    /// file. With `fill`, only 0xFF fill bytes may lie between two parts;
    /// without, none.
    fn lists_in_order(listing: &Listing, bytes: &[u8], fill: bool) {
        assert!(listing.head.start == 0);
        assert!(listing.head.end <= bytes.len());
        assert!(!listing.parts.is_empty());
        let mut at = listing.head.end;
        for part in &listing.parts {
            assert!(at <= part.span.start);
            assert!(part.span.start < part.span.end);
            assert!(part.span.end <= bytes.len());
            if fill {
                assert!(bytes[at..part.span.start].iter().all(|&b| b == 0xff));
            } else {
                assert!(at == part.span.start);
            }
            at = part.span.end;
        }
        assert!(at == bytes.len());
    }

    /// Checks `listing` with [`lists_in_order`], then drops its parts. The
    /// rest of the listing is never dropped (see the module's comment).
    fn check(listing: Option<Listing>, bytes: &[u8], fill: bool) {
        let mut listing = ManuallyDrop::new(listing);
        if let Some(listing) = listing.as_mut() {
            assert!(listing.webp.is_none());
            lists_in_order(listing, bytes, fill);
            drop(std::mem::take(&mut listing.parts));
        }
    }

    /// Every JPEG of `N` bytes: the walk never panics or loops, and a
    /// listing covers every byte but the fill bytes before a marker.
    fn jpeg_of<const N: usize>() {
        let file: [u8; N] = kani::any();
        check(jpeg(&file), &file, true);
    }

    /// The shortest whole JPEG: start and end of image.
    #[kani::proof]
    #[kani::unwind(6)]
    fn a_jpeg_of_4_bytes_lists_every_byte_but_fill() {
        jpeg_of::<4>();
    }

    /// One step of the walk over a JPEG, from anywhere in every file of 12
    /// bytes: it never panics or loops, what it lists is not empty and lies
    /// in the file, and before it there are only fill bytes. [`jpeg`] takes
    /// each step from where the last ended. The whole walk over a file with
    /// room for a segment took the solver between three minutes and more
    /// memory than a runner has, by what else had changed in the workspace.
    #[kani::proof]
    #[kani::unwind(13)]
    fn a_part_of_a_jpeg_follows_fill_bytes_alone() {
        let file: [u8; 12] = kani::any();
        let at: usize = kani::any();
        kani::assume(at <= file.len());
        if let Some(part) = jpeg_part(&file, at) {
            assert!(at <= part.span.start);
            assert!(part.span.start + 2 <= part.span.end);
            assert!(part.span.end <= file.len());
            // Any of them, and so all.
            let between: usize = kani::any();
            if at <= between && between < part.span.start {
                assert!(file[between] == 0xff);
            }
        }
    }

    /// Every GIF of `N` bytes: the walk never panics or loops, and a
    /// listing covers every byte after its head without a gap.
    fn gif_of<const N: usize>() {
        let file: [u8; N] = kani::any();
        let listing = gif(&file);
        if let Some(listing) = &listing {
            assert!(listing.images <= listing.parts.len());
        }
        check(listing, &file, false);
    }

    /// The header with no colour table, then the trailer.
    #[kani::proof]
    #[kani::unwind(16)]
    fn a_gif_of_14_bytes_lists_every_byte() {
        gif_of::<14>();
    }

    /// Room for an extension without data sub-blocks. Four bytes follow
    /// the head, so no loop runs more than five times; an unwind of 19
    /// lost its runner while solving (probably to memory).
    #[kani::proof]
    #[kani::unwind(7)]
    fn a_gif_of_17_bytes_lists_every_byte() {
        gif_of::<17>();
    }

    /// The data of every WebP animation frame of `N` bytes: reading its
    /// chunks never panics, and the chunks it reads follow the 16-byte
    /// header without a gap, each a whole chunk of even length.
    fn frame_of<const N: usize>() {
        let data: [u8; N] = kani::any();
        if let Some(chunks) = frame_chunk_spans(&data) {
            let mut at = 16;
            for (_, span) in &chunks {
                assert!(span.start == at);
                assert!(span.len() >= 8 && span.len() % 2 == 0);
                at = span.end;
            }
            assert!(at == N);
        }
    }

    /// A header too short for a frame.
    #[kani::proof]
    #[kani::unwind(6)]
    fn a_frame_of_12_bytes_reads_as_whole_chunks() {
        frame_of::<12>();
    }

    /// A header and one empty chunk.
    #[kani::proof]
    #[kani::unwind(6)]
    fn a_frame_of_24_bytes_reads_as_whole_chunks() {
        frame_of::<24>();
    }

    /// A header and room for two chunks, or one with data and a pad byte.
    #[kani::proof]
    #[kani::unwind(6)]
    fn a_frame_of_40_bytes_reads_as_whole_chunks() {
        frame_of::<40>();
    }

    /// Every file of `N` bytes: the walk never panics or loops for ever, and
    /// a profile or an EXIF block that is the first or the second chunk and
    /// claims more than the file holds is found.
    fn claims_of<const N: usize>() {
        let file: [u8; N] = kani::any();
        let fits = webp_claims_fit(&file);
        let claims = |at: usize| {
            let size = u32::from_le_bytes([file[at + 4], file[at + 5], file[at + 6], file[at + 7]]);
            let named = file[at..at + 4] == *b"ICCP" || file[at..at + 4] == *b"EXIF";
            (named, size as usize)
        };
        let (named, size) = claims(12);
        if named && size > N - 20 {
            assert!(!fits);
        }
        if N >= 28 && size == 0 {
            let (named, size) = claims(20);
            if named && size > N - 28 {
                assert!(!fits);
            }
        }
        if N < 28 && !(named && size > N - 20) {
            assert!(fits);
        }
    }

    /// One chunk with no data.
    #[kani::proof]
    #[kani::unwind(5)]
    fn a_webp_of_20_bytes_holds_what_it_claims() {
        claims_of::<20>();
    }

    /// Two chunks and a few bytes.
    #[kani::proof]
    #[kani::unwind(5)]
    fn a_webp_of_32_bytes_holds_what_it_claims() {
        claims_of::<32>();
    }
}
