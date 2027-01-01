// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A WAV file: a RIFF header, then chunks of a name, a little-endian length,
//! the data and a pad byte to an even length.

use kyubi_core::attachment::{FindingKind, Verdict, wav_verdict};

use super::{Cleaned, be32, le_len};

pub(super) fn clean(bytes: &[u8]) -> Option<Cleaned> {
    if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut out = Cleaned {
        bytes: bytes.get(..12)?.to_vec(),
        found: Vec::new(),
    };
    // A file written as it was recorded can hold a length of 0 or one that is
    // too long; then the chunks run to the file's end.
    let said = le_len(bytes, 4)?.checked_add(8)?;
    let end = if (13..bytes.len()).contains(&said) {
        said
    } else {
        bytes.len()
    };
    // The names kept so far: at most three.
    let mut seen = Vec::new();
    let mut at = 12;
    while at < end {
        let whole = be32(bytes, at)
            .zip(le_len(bytes, at + 4))
            .and_then(|(code, len)| {
                let to = at.checked_add(8)?.checked_add(len)?;
                (to <= end).then_some((code, len, to))
            });
        let Some((code, len, to)) = whole else {
            // Not a chunk, or one without its end: it stays, unread.
            out.add(FindingKind::Unknown);
            out.bytes.extend_from_slice(&bytes[at..]);
            return resized(out);
        };
        match wav_verdict(code, seen.contains(&code)) {
            Verdict::Keep => {
                seen.push(code);
                if holds_more(&bytes[at..to]) {
                    out.add(FindingKind::Unknown);
                }
                if len == 0 && to < bytes.len() {
                    // A recording that was cut off can say that it has no
                    // samples, and they follow.
                    out.add(FindingKind::Unknown);
                    out.bytes.extend_from_slice(&bytes[at..]);
                    return resized(out);
                }
                out.bytes.extend_from_slice(&bytes[at..to]);
                if len % 2 == 1 {
                    if bytes[..end].get(to).is_some_and(|pad| *pad != 0) {
                        out.add(FindingKind::Embedded);
                    }
                    out.bytes.push(0);
                }
            }
            Verdict::Drop | Verdict::End => out.add(FindingKind::Embedded),
        }
        at = to + len % 2;
    }
    if end < bytes.len() {
        out.add(FindingKind::Embedded);
    }
    resized(out)
}

/// Whether a chunk that says how to read the samples is longer than that takes.
fn holds_more(chunk: &[u8]) -> bool {
    let data = &chunk[8..];
    match &chunk[..4] {
        b"fact" => data.len() > 4,
        // Sixteen bytes, the length of what follows for this format, and that.
        b"fmt " => {
            let more = data.get(16..18).map_or(0, |len| {
                2 + usize::from(u16::from_le_bytes([len[0], len[1]]))
            });
            data.len() > 16 + more
        }
        _ => false,
    }
}

/// Writes the file's length into its header.
fn resized(mut out: Cleaned) -> Option<Cleaned> {
    let size = u32::try_from(out.bytes.len() - 8).ok()?;
    out.bytes[4..8].copy_from_slice(&size.to_le_bytes());
    Some(out)
}
