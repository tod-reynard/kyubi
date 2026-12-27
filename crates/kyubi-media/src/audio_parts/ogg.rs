// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An Ogg file ([RFC 3533](https://www.rfc-editor.org/rfc/rfc3533)) of one
//! Vorbis, Opus or Speex stream: pages that hold packets, the second of which
//! is the comments with the name of the software that wrote them.
//!
//! `lofty` takes the comments out and leaves that name. It is written over
//! with spaces of the same number, so no page moves.

use std::ops::Range;

use kyubi_core::attachment::FindingKind;

use super::{Cleaned, le_len, le32};

/// One page: all of it, and the packet data in it.
struct Page {
    whole: Range<usize>,
    /// The lengths of the pieces of packets; one below 255 ends its packet.
    laces: Range<usize>,
    data: usize,
}

pub(super) fn clean(bytes: &[u8]) -> Option<Cleaned> {
    let mut out = Cleaned::of(bytes);
    let mut pages = Vec::new();
    let mut at = 0;
    let mut serial = None;
    let mut ended = false;
    while at < bytes.len() {
        let Some(page) = page(bytes, at) else {
            if bytes[at..].windows(4).any(|w| w == b"OggS") {
                // Something between pages, or a page without its end.
                out.add(FindingKind::Unknown);
            } else {
                out.bytes.truncate(at);
                out.add(FindingKind::Embedded);
            }
            break;
        };
        at = page.whole.end;
        // A second stream, beside the first or behind it, has comments of
        // its own.
        let own = le32(bytes, page.whole.start + 14);
        // Its serial number can be the same, but only the first page begins a
        // stream and only the last one ends it.
        let flags = bytes[page.whole.start + 5];
        let first = pages.is_empty();
        if *serial.get_or_insert(own) != own || ended || first != (flags & 2 != 0) {
            out.add(FindingKind::Unknown);
        }
        ended = flags & 4 != 0;
        pages.push(page);
    }
    if let Some(first) = pages.first()
        && bytes
            .get(first.data..first.whole.end)?
            .starts_with(b"Speex   ")
    {
        // Speex also names its version in the first packet.
        out.blank(first.data + 8..first.data + 28, 0, FindingKind::Software);
    }
    let comments = second_packet(bytes, &pages)?;
    blank_comments(bytes, &comments, &mut out)?;
    // A page says its checksum, which the new bytes change.
    for page in &pages {
        if out.bytes.get(page.whole.clone()) != bytes.get(page.whole.clone()) {
            let page = out.bytes.get_mut(page.whole.clone())?;
            page[22..26].fill(0);
            let sum = checksum(page);
            page[22..26].copy_from_slice(&sum.to_le_bytes());
        }
    }
    Some(out)
}

/// How many bytes of the file are packets other than the comments.
pub(crate) fn sound_len(bytes: &[u8]) -> Option<usize> {
    let mut pages = Vec::new();
    let mut at = 0;
    while let Some(page) = page(bytes, at) {
        at = page.whole.end;
        pages.push(page);
    }
    let all: usize = pages.iter().map(|p| p.whole.end - p.data).sum();
    all.checked_sub(second_packet(bytes, &pages)?.len())
}

/// The page at `at`, where a whole one stands there.
fn page(bytes: &[u8], at: usize) -> Option<Page> {
    let head = bytes.get(at..at + 27)?;
    if !head.starts_with(b"OggS\0") {
        return None;
    }
    let laces = at + 27..at + 27 + usize::from(head[26]);
    let data = laces.end;
    let len: usize = bytes
        .get(laces.clone())?
        .iter()
        .map(|l| usize::from(*l))
        .sum();
    (data + len <= bytes.len()).then_some(Page {
        whole: at..data + len,
        laces,
        data,
    })
}

/// Where each byte of the second packet stands in the file.
fn second_packet(bytes: &[u8], pages: &[Page]) -> Option<Vec<usize>> {
    let mut packet = 0;
    let mut places = Vec::new();
    for page in pages {
        let mut at = page.data;
        for lace in bytes.get(page.laces.clone())? {
            let to = at + usize::from(*lace);
            if packet == 1 {
                places.extend(at..to);
            }
            at = to;
            if *lace < 255 {
                packet += 1;
                if packet == 2 {
                    return Some(places);
                }
            }
        }
    }
    None
}

/// Blanks the software's name, and reports comments that are still there and
/// anything behind them.
fn blank_comments(bytes: &[u8], places: &[usize], out: &mut Cleaned) -> Option<()> {
    let packet: Vec<u8> = places
        .iter()
        .filter_map(|at| bytes.get(*at).copied())
        .collect();
    let (head, vorbis): (usize, _) = if packet.starts_with(b"\x03vorbis") {
        (7, true)
    } else if packet.starts_with(b"OpusTags") {
        (8, false)
    } else {
        // Speex writes the name at once.
        (0, false)
    };
    let name = head + 4..(head + 4).checked_add(le_len(&packet, head)?)?;
    let count = le32(&packet, name.end)?;
    for at in places.get(name.clone())? {
        out.blank(*at..*at + 1, b' ', FindingKind::Software);
    }
    if count > 0 {
        out.add(FindingKind::Embedded);
        return Some(());
    }
    // Vorbis ends with a byte that is 1.
    let rest = name.end + 4 + usize::from(vorbis);
    for at in places.get(rest..).unwrap_or_default() {
        out.blank(*at..*at + 1, 0, FindingKind::Embedded);
    }
    Some(())
}

/// The checksum of a page whose own field for it holds zeros.
pub(super) fn checksum(page: &[u8]) -> u32 {
    page.iter().fold(0, |crc, b| {
        (0..8).fold(crc ^ (u32::from(*b) << 24), |c: u32, _| {
            if c & 0x8000_0000 == 0 {
                c << 1
            } else {
                (c << 1) ^ 0x04c1_1db7
            }
        })
    })
}
