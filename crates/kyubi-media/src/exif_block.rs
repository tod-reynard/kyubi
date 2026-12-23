// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An image's EXIF block, read within bounds (B580).
//!
//! `kamadak-exif` 0.6.2 has no limits of its own (`tiff.rs` and
//! `exifimpl.rs`, read 2026-12-23). Its directories may overlap, so a block
//! of 64 KB can name millions of entries, and any number of entries may
//! point at the same bytes, each of which gets a copy: text of zeros takes
//! 24 bytes of memory for each of its own. A picture somebody sends would
//! take gigabytes and end kyubi, since an allocation that fails aborts.
//!
//! So every block is walked here before the parser sees it ([`fits`]), and
//! one that names more than [`ENTRIES`] entries or [`VALUE_BYTES`] of
//! values is not read at all. That needs the block without the parse, which
//! `kamadak-exif` gives only for a JPEG; the other containers are searched
//! here, for the first block as its own readers do. A test compares the two
//! on every file it can make.
//!
//! Nothing here decides what is kept or shown: a block that is not read
//! counts as one that cannot be.

use std::io::Cursor;

use exif::{Error, Exif, Reader};

/// The most entries of all of a block's directories together. A photo has
/// around 100; the maker's own notes are one of them.
const ENTRIES: usize = 4096;
/// The most bytes all values together have, counted once for each entry
/// that names them.
const VALUE_BYTES: usize = 1024 * 1024;
/// The largest block of a HEIC or AVIF image that is read, as
/// `kamadak-exif` has it.
const HEIF_BLOCK: usize = 131_070;

const TOO_MUCH: Error = Error::InvalidFormat("More entries than kyubi reads");
const DAMAGED: Error = Error::InvalidFormat("Damaged container");

/// Reads the EXIF block `raw`, the TIFF structure. With `partly`, a block
/// that can be read in part gives that part as [`Error::PartialResult`].
///
/// # Errors
///
/// The parser's own, and [`Error::InvalidFormat`] for a block that names
/// more than kyubi reads.
pub(crate) fn read(raw: Vec<u8>, partly: bool) -> Result<Exif, Error> {
    if !fits(&raw) {
        return Err(TOO_MUCH);
    }
    Reader::new().continue_on_error(partly).read_raw(raw)
}

/// Reads the first EXIF block of a JPEG, PNG, WebP, HEIC or AVIF image.
///
/// # Errors
///
/// As [`read`], and [`Error::NotFound`] for an image without a block.
pub(crate) fn read_file(bytes: &[u8], partly: bool) -> Result<Exif, Error> {
    read(block(bytes)?, partly)
}

/// The first EXIF block of an image.
fn block(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    if bytes.starts_with(&[0xff, 0xd8]) {
        exif::get_exif_attr_from_jpeg(&mut Cursor::new(bytes))
    } else if let Some(chunks) = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n") {
        png(chunks)
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        webp(bytes)
    } else {
        heif(bytes)
    }
}

/// The data of the first `eXIf` chunk of a PNG file, whose chunks are
/// `rest`: each a length, a type, the data and a checksum.
fn png(mut rest: &[u8]) -> Result<Vec<u8>, Error> {
    while !rest.is_empty() {
        let len = size(be32(rest, 0).ok_or(DAMAGED)?)?;
        let kind = rest.get(4..8).ok_or(DAMAGED)?;
        let data = rest.get(8..).ok_or(DAMAGED)?;
        if kind == b"eXIf" {
            return Ok(data.get(..len).ok_or(DAMAGED)?.to_vec());
        }
        rest = len
            .checked_add(4)
            .and_then(|skip| data.get(skip..))
            .ok_or(DAMAGED)?;
    }
    Err(Error::NotFound("PNG"))
}

/// The data of the first `EXIF` chunk of the WebP file `bytes`: each chunk
/// is an ID, a length and the data, padded to an even length.
fn webp(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    let whole = size(le32(bytes, 4).ok_or(DAMAGED)?)?;
    let mut left = whole.checked_sub(4).ok_or(DAMAGED)?;
    let mut rest = bytes.get(12..).ok_or(DAMAGED)?;
    while left > 0 {
        let len = size(le32(rest, 4).ok_or(DAMAGED)?)?;
        left = left
            .checked_sub(8)
            .and_then(|left| left.checked_sub(len))
            .ok_or(DAMAGED)?;
        let data = rest.get(8..).ok_or(DAMAGED)?;
        if rest.starts_with(b"EXIF") {
            return Ok(data.get(..len).ok_or(DAMAGED)?.to_vec());
        }
        let pad = usize::from(len % 2 == 1 && left > 0);
        left -= pad;
        rest = data.get(len + pad..).ok_or(DAMAGED)?;
    }
    Err(Error::NotFound("WebP"))
}

/// The EXIF block of a HEIC or AVIF image (ISO/IEC 14496-12 and 23008-12):
/// the `meta` box lists the file's items in `iinf` and says in `iloc` where
/// the bytes of each are. The item of type `Exif` begins with the distance
/// from there to the block.
fn heif(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    let mut rest = bytes;
    let mut typed = false;
    while !rest.is_empty() {
        let (kind, body, after) = child(rest).ok_or(DAMAGED)?;
        match kind {
            b"ftyp" => typed = true,
            b"meta" if typed => {
                let mut item = item(bytes, body)?;
                let skip = size(be32(&item, 0).ok_or(DAMAGED)?)?;
                let start = skip.checked_add(4).ok_or(DAMAGED)?;
                if start > item.len() {
                    return Err(DAMAGED);
                }
                item.drain(..start);
                return Ok(item);
            }
            b"meta" => return Err(DAMAGED),
            _ => {}
        }
        rest = after;
    }
    Err(Error::NotFound("HEIF"))
}

/// The bytes of the item of type `Exif` of the file `bytes`, whose `meta`
/// box holds `meta`.
fn item(bytes: &[u8], meta: &[u8]) -> Result<Vec<u8>, Error> {
    // A version and flags, all of the version 0.
    if meta.first() != Some(&0) {
        return Err(DAMAGED);
    }
    let mut rest = meta.get(4..).ok_or(DAMAGED)?;
    let (mut data, mut places, mut id) = (None, None, None);
    while !rest.is_empty() {
        let (kind, body, after) = child(rest).ok_or(DAMAGED)?;
        match kind {
            b"idat" => data = Some(body),
            b"iloc" => places = Some(body),
            b"iinf" => id = exif_item(body).ok_or(DAMAGED)?.or(id),
            _ => {}
        }
        rest = after;
    }
    let id = id.ok_or(Error::NotFound("HEIF"))?;
    let (inside, extents) = places
        .and_then(|places| extents(places, id))
        .ok_or(DAMAGED)?;
    let source = if inside { data.ok_or(DAMAGED)? } else { bytes };
    let mut item = Vec::new();
    for (start, len) in extents {
        let start = usize::try_from(start).map_err(|_large| DAMAGED)?;
        let len = usize::try_from(len).map_err(|_large| DAMAGED)?;
        // No length means as far as the source goes.
        let part = if len == 0 {
            source.get(start..)
        } else {
            start
                .checked_add(len)
                .and_then(|end| source.get(start..end))
        };
        let part = part.ok_or(DAMAGED)?;
        if part.len() > HEIF_BLOCK - item.len() {
            return Err(TOO_MUCH);
        }
        item.extend_from_slice(part);
    }
    Ok(item)
}

/// The number of the last item of type `Exif` an `iinf` box lists, or
/// `None` for a damaged box.
#[expect(
    clippy::option_option,
    reason = "a damaged box and one that lists no such item differ"
)]
fn exif_item(body: &[u8]) -> Option<Option<u64>> {
    let mut fields = Fields(body);
    let version = fields.uint(4)? >> 24;
    let count = fields.uint(if version == 0 { 2 } else { 4 })?;
    let mut rest = fields.0;
    let mut found = None;
    for _ in 0..count {
        let (kind, entry, after) = child(rest)?;
        rest = after;
        if kind != b"infe" {
            continue;
        }
        let mut entry = Fields(entry);
        let id = match entry.uint(4)? >> 24 {
            2 => entry.uint(2)?,
            3 => entry.uint(4)?,
            _ => return None,
        };
        let _protection = entry.uint(2)?;
        if entry.0.get(..4)? == b"Exif" {
            found = Some(id);
        }
    }
    Some(found)
}

/// Where an item's bytes are: whether inside the `idat` box, and each part's
/// start and length.
type Extents = (bool, Vec<(u64, u64)>);

/// Where the bytes of the item `id` are, as an `iloc` box says.
fn extents(body: &[u8], id: u64) -> Option<Extents> {
    let mut fields = Fields(body);
    let version = fields.uint(4)? >> 24;
    let sizes = usize::try_from(fields.uint(2)?).ok()?;
    let (offset, length, base) = (sizes >> 12, sizes >> 8 & 15, sizes >> 4 & 15);
    let index = if version == 0 { 0 } else { sizes & 15 };
    let wide = match version {
        0 | 1 => 2,
        2 => 4,
        _ => return None,
    };
    let mut found = None;
    for _ in 0..fields.uint(wide)? {
        let this = fields.uint(wide)?;
        let method = if version == 0 {
            0
        } else {
            fields.uint(2)? & 15
        };
        let elsewhere = fields.uint(2)? != 0;
        if method == 0 && elsewhere {
            return None;
        }
        let from = fields.uint(base)?;
        let count = usize::try_from(fields.uint(2)?).ok()?;
        if this != id {
            let skipped = (index + offset + length).checked_mul(count)?;
            fields.0 = fields.0.get(skipped..)?;
            continue;
        }
        let mut parts = Vec::new();
        for _ in 0..count {
            let _index = fields.uint(index)?;
            let start = from.checked_add(fields.uint(offset)?)?;
            parts.push((start, fields.uint(length)?));
        }
        found = Some((method, parts));
    }
    match found? {
        (0, parts) => Some((false, parts)),
        (1, parts) => Some((true, parts)),
        _ => None,
    }
}

/// The first box of `rest`: its type, what is in it, and what follows it.
/// Its size counts its header; 1 stands for a longer size after the type,
/// and 0 for all there is.
fn child(rest: &[u8]) -> Option<(&[u8], &[u8], &[u8])> {
    let mut fields = Fields(rest);
    let short = fields.uint(4)?;
    let kind = fields.0.get(..4)?;
    fields.0 = fields.0.get(4..)?;
    let len = match short {
        0 => fields.0.len(),
        1 => usize::try_from(fields.uint(8)?.checked_sub(16)?).ok()?,
        size => usize::try_from(size.checked_sub(8)?).ok()?,
    };
    let (body, after) = fields.0.split_at_checked(len)?;
    Some((kind, body, after))
}

/// Big-endian numbers read one after the other.
struct Fields<'a>(&'a [u8]);

impl Fields<'_> {
    /// The next number of `wide` bytes: 0, which is no field and the number
    /// 0, 2, 4 or 8.
    fn uint(&mut self, wide: usize) -> Option<u64> {
        if !matches!(wide, 0 | 2 | 4 | 8) {
            return None;
        }
        let (number, rest) = self.0.split_at_checked(wide)?;
        self.0 = rest;
        Some(number.iter().fold(0, |sum, b| sum << 8 | u64::from(*b)))
    }
}

fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    let four = bytes.get(at..)?.first_chunk()?;
    Some(u32::from_be_bytes(*four))
}

fn le32(bytes: &[u8], at: usize) -> Option<u32> {
    let four = bytes.get(at..)?.first_chunk()?;
    Some(u32::from_le_bytes(*four))
}

fn size(number: u32) -> Result<usize, Error> {
    usize::try_from(number).map_err(|_large| DAMAGED)
}

/// Whether the block `raw` names no more entries and bytes of values than
/// kyubi reads. Every directory the parser would go to is walked: the first,
/// those that follow it, and those an entry points to, whatever directory
/// that entry is in. Each is counted every time it is reached, so a block
/// that leads in a circle does not fit either.
fn fits(raw: &[u8]) -> bool {
    let little = raw.starts_with(b"II");
    let u16_at = |at: usize| {
        let two = *raw.get(at..)?.first_chunk()?;
        Some(if little {
            u16::from_le_bytes(two)
        } else {
            u16::from_be_bytes(two)
        })
    };
    let u32_at = |at: usize| if little { le32(raw, at) } else { be32(raw, at) };
    let mut entries = 0_usize;
    let mut bytes = 0_usize;
    let mut waiting: Vec<usize> = Vec::new();
    waiting.extend(u32_at(4).and_then(|first| usize::try_from(first).ok()));
    while let Some(directory) = waiting.pop() {
        // A directory counts as one entry, for one that has none.
        entries += 1;
        let Some(count) = u16_at(directory) else {
            continue;
        };
        let mut at = directory + 2;
        for _ in 0..count {
            let (Some(tag), Some(kind), Some(many), Some(value)) =
                (u16_at(at), u16_at(at + 2), u32_at(at + 4), u32_at(at + 8))
            else {
                break;
            };
            entries += 1;
            let len = usize::try_from(many)
                .unwrap_or(usize::MAX)
                .saturating_mul(unit(kind));
            // A value that runs past the end is not read.
            if len <= raw.len() {
                bytes = bytes.saturating_add(len);
            }
            if entries > ENTRIES || bytes > VALUE_BYTES {
                return false;
            }
            // The directories of the camera's settings, of the place and of
            // the compatibility notes.
            if matches!(tag, 0x8769 | 0x8825 | 0xa005) {
                waiting.extend(pointed(raw, little, kind, len, value, at + 8));
            }
            at += 12;
        }
        waiting.extend(
            u32_at(at)
                .filter(|next| *next != 0)
                .and_then(|next| usize::try_from(next).ok()),
        );
        if entries > ENTRIES {
            return false;
        }
    }
    true
}

/// How many bytes one value of a field's type takes; 0 for a type the parser
/// does not read.
const fn unit(kind: u16) -> usize {
    match kind {
        1 | 2 | 6 | 7 => 1,
        3 | 8 => 2,
        4 | 9 | 11 => 4,
        5 | 10 | 12 => 8,
        _ => 0,
    }
}

/// Where an entry of type `kind` with `len` bytes of values points, if its
/// first value is a whole number. Up to four bytes stand in the entry itself,
/// at `own`; more stand where `value` says.
fn pointed(
    raw: &[u8],
    little: bool,
    kind: u16,
    len: usize,
    value: u32,
    own: usize,
) -> Option<usize> {
    let from = if len <= 4 {
        own
    } else {
        usize::try_from(value).ok()?
    };
    let wide = match kind {
        1 => 1,
        3 => 2,
        4 => 4,
        _ => return None,
    };
    if len < wide {
        return None;
    }
    let number = raw.get(from..from.checked_add(wide)?)?;
    let sum = |sum: usize, b: &u8| sum << 8 | usize::from(*b);
    Some(if little {
        number.iter().rev().fold(0, sum)
    } else {
        number.iter().fold(0, sum)
    })
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use exif::{Reader, Tag};
    use proptest::prelude::*;

    use super::{ENTRIES, block, fits, read_file};

    /// The files of the corpus an EXIF block can be in.
    const FILES: [&[u8]; 7] = [
        include_bytes!("../tests/corpus/photo-camera.jpg"),
        include_bytes!("../tests/corpus/photo-encoder.jpg"),
        include_bytes!("../tests/corpus/photo-motion.jpg"),
        include_bytes!("../tests/corpus/plain.png"),
        include_bytes!("../tests/corpus/screenshot.png"),
        include_bytes!("../tests/corpus/still.webp"),
        include_bytes!("../tests/corpus/animated.webp"),
    ];

    fn boxed(kind: [u8; 4], body: &[u8]) -> Vec<u8> {
        let size = u32::try_from(body.len() + 8).expect("small");
        [&size.to_be_bytes()[..], &kind, body].concat()
    }

    /// A HEIC file that holds `raw` in two parts: behind the `meta` box, or
    /// in its `idat` box.
    fn heic(raw: &[u8], inside: bool) -> Vec<u8> {
        let item = [&[0, 0, 0, 0][..], raw].concat();
        let half = item.len() / 2;
        let built = |base: usize| {
            let mut places = vec![1, 0, 0, 0, 0x44, 0x40, 0, 1, 0, 7];
            places.extend([0, u8::from(inside), 0, 0]);
            let long = |n: usize| u32::try_from(n).expect("small").to_be_bytes();
            places.extend(long(base));
            places.extend([0, 2]);
            for (start, len) in [(0, half), (half, item.len() - half)] {
                places.extend(long(start));
                places.extend(long(len));
            }
            let entry = boxed(*b"infe", b"\x02\0\0\0\0\x07\0\0Exif\0");
            let mut meta = vec![0; 4];
            meta.extend(boxed(*b"iinf", &[&[0, 0, 0, 0, 0, 1][..], &entry].concat()));
            meta.extend(boxed(*b"iloc", &places));
            if inside {
                meta.extend(boxed(*b"idat", &item));
            }
            let mut file = boxed(*b"ftyp", b"heic\0\0\0\0mif1heic");
            file.extend(boxed(*b"meta", &meta));
            file
        };
        if inside {
            return built(0);
        }
        let behind = built(0).len() + 8;
        let mut file = built(behind);
        file.extend(boxed(*b"mdat", &item));
        file
    }

    /// The block `kamadak-exif`'s own readers find in `file`, where it is
    /// one they can parse.
    fn theirs(file: &[u8]) -> Option<Vec<u8>> {
        let read = Reader::new()
            .continue_on_error(true)
            .read_from_container(&mut Cursor::new(file));
        match read {
            Ok(exif) => Some(exif.buf().to_vec()),
            Err(exif::Error::PartialResult(partial)) => Some(partial.into_inner().0.buf().to_vec()),
            Err(_none) => None,
        }
    }

    fn agrees(file: &[u8]) {
        if let Some(theirs) = theirs(file) {
            assert!(block(file).expect("there is one") == theirs);
        }
    }

    #[test]
    fn a_block_in_a_heic_file_is_read() {
        let raw = block(FILES[0]).expect("a photo has one");
        for inside in [false, true] {
            let file = heic(&raw, inside);
            assert!(theirs(&file).expect("they read it") == raw);
            assert!(block(&file).expect("kyubi reads it") == raw);
            let exif = read_file(&file, false).expect("it is whole");
            assert!(exif.fields().any(|field| field.tag == Tag::Model));
        }
    }

    /// A block of `count` entries in one directory, each of the type and
    /// count `value` gives, and after them `rest`.
    fn directory(count: u16, value: impl Fn(u16) -> [u8; 12], rest: usize) -> Vec<u8> {
        let mut raw = b"MM\0\x2a\0\0\0\x08".to_vec();
        raw.extend(count.to_be_bytes());
        for at in 0..count {
            raw.extend(value(at));
        }
        raw.resize(raw.len() + 4 + rest, 0);
        raw
    }

    /// One entry: its tag, type, count and value.
    fn entry(tag: u16, kind: u16, count: u32, value: u32) -> [u8; 12] {
        let mut entry = [0; 12];
        entry[..2].copy_from_slice(&tag.to_be_bytes());
        entry[2..4].copy_from_slice(&kind.to_be_bytes());
        entry[4..8].copy_from_slice(&count.to_be_bytes());
        entry[8..].copy_from_slice(&value.to_be_bytes());
        entry
    }

    #[test]
    fn a_block_that_names_too_much_is_not_read() {
        // One text of zeros, named by every entry.
        let same = |count| directory(count, |_| entry(0x10e, 2, 30_000, 8), 30_000);
        assert!(fits(&same(30)));
        assert!(!fits(&same(40)));
        // Directories that overlap: each entry points into the entries.
        let nested =
            |count: u16| directory(count, |at| entry(0x8769, 4, 1, 10 + 12 * u32::from(at)), 0);
        assert!(!fits(&nested(200)));
        // A directory that points at itself.
        assert!(!fits(&directory(1, |_| entry(0x8769, 4, 1, 8), 0)));
        // As many entries as fit.
        let small = |count| directory(count, |_| entry(0x112, 3, 1, 0), 0);
        let most = u16::try_from(ENTRIES - 1).expect("small");
        assert!(fits(&small(most)));
        assert!(!fits(&small(most + 1)));
    }

    /// Two bytes that make a block interesting more often than any two do.
    fn piece() -> impl Strategy<Value = [u8; 2]> {
        prop_oneof![
            any::<[u8; 2]>(),
            (0..64_u8).prop_map(|low| [0, low]),
            Just([0, 4]),
            Just([0, 1]),
            Just([0, 0]),
            Just([0x87, 0x69]),
            Just([0x88, 0x25]),
            Just([0xa0, 0x05]),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1024))]

        /// The search for the block finds what the parser's own finds, in
        /// files with bytes changed or cut off.
        #[test]
        fn a_changed_file_has_the_same_block(
            which in 0..FILES.len() + 2,
            changes in prop::collection::vec((0..600_usize, any::<u8>()), 0..4),
            cut in prop::option::of(0..2000_usize),
        ) {
            let mut file = match which.checked_sub(FILES.len()) {
                None => FILES[which].to_vec(),
                Some(inside) => heic(&block(FILES[0]).expect("a photo has one"), inside == 1),
            };
            for (at, byte) in changes {
                if let Some(old) = file.get_mut(at) {
                    *old = byte;
                }
            }
            file.truncate(cut.unwrap_or(usize::MAX));
            agrees(&file);
        }

        /// Whatever fits, the parser makes no more entries of it than are
        /// allowed; and a block this small, unless it leads in a circle, is
        /// never too much.
        #[test]
        fn a_block_that_fits_has_few_entries(
            pieces in prop::collection::vec(piece(), 0..200),
            little in any::<bool>(),
        ) {
            let mut raw = if little {
                b"II\x2a\0\x08\0\0\0".to_vec()
            } else {
                b"MM\0\x2a\0\0\0\x08".to_vec()
            };
            for mut piece in pieces {
                if little {
                    piece.reverse();
                }
                raw.extend(piece);
            }
            if fits(&raw) {
                let read = Reader::new().continue_on_error(true).read_raw(raw);
                let count = match read {
                    Ok(exif) => exif.fields().len(),
                    Err(exif::Error::PartialResult(partial)) => {
                        partial.into_inner().0.fields().len()
                    }
                    Err(_none) => 0,
                };
                prop_assert!(count <= ENTRIES);
            }
        }
    }
}

/// Kani's bounded model check (docs/testing-and-automation.md, 9. Bounded
/// model checking with Kani) of the walks written here: what passes is
/// model-checked up to the bound, not verified.
#[cfg(kani)]
mod model_check {
    use super::{child, pointed};

    /// The box at the start of any 20 bytes: reading it never panics, and
    /// its header, body and what follows are all the bytes there are.
    #[kani::proof]
    #[kani::unwind(10)]
    fn a_box_of_20_bytes_is_cut_whole() {
        let bytes: [u8; 20] = kani::any();
        if let Some((kind, body, after)) = child(&bytes) {
            assert!(kind.len() == 4);
            let header = bytes.len() - body.len() - after.len();
            assert!(header == 8 || header == 16);
        }
    }

    /// Where an entry of any type, length and value in any 16 bytes points:
    /// reading it never panics.
    #[kani::proof]
    #[kani::unwind(6)]
    fn an_entry_points_without_a_panic() {
        let raw: [u8; 16] = kani::any();
        let own: usize = kani::any();
        kani::assume(own <= raw.len());
        let _at = pointed(
            &raw,
            kani::any(),
            kani::any(),
            kani::any(),
            kani::any(),
            own,
        );
    }
}
