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
        let kept = self.kept();
        (0..self.parts.len())
            .filter(|i| !kept.contains(i))
            .collect()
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
            let webp = &listing.webp.as_ref()?.file;
            let mut one = webp.clone();
            let chunk = webp.chunks().get(place)?.clone();
            *one.chunks_mut() = vec![chunk];
            one.exif()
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
        if let Some((_, frame)) = webp.frames.iter().find(|(at, _)| *at == place) {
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

fn jpeg(b: &[u8]) -> Option<Listing> {
    let mut parts = Vec::new();
    let mut at = 0;
    loop {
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
        let verdict = jpeg_verdict(marker, b.get(data)?);
        parts.push(Part {
            verdict,
            span: start..end,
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
    let header = data.slice(..16.min(data.len()));
    if header.len() < 16 {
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
        chunks.push((webp_verdict(code), data.slice(at..end)));
        at = end;
    }
    Some(FrameChunks { header, chunks })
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
