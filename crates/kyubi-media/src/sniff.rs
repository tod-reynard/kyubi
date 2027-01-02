// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sniffing an item's type from its bytes, never from its name or
//! extension (step 1 of the image pipeline,
//! [privacy-and-security.md](../../../docs/privacy-and-security.md#images)).
//!
//! The answer is AT-1's `Sniffed`: a type on the fixed allow-list, or none.
//! Every later step reads the type from here, so a format kyubi does not
//! list (TIFF, EXR, BMP and the rest `image` could decode) has no entry and
//! is never decoded ([`crate::decode`]).

use kyubi_core::attachment::{MimeKey, Sniffed, Stem};

use crate::svg;

/// The type of `bytes`, from their leading signature. A type without an
/// entry on the allow-list sniffs as `mime: None`, sent as a `file`. An SVG
/// is a text here: only a file the user sends is read for more
/// ([`sniff_to_send`]).
#[must_use]
pub fn sniff(bytes: &[u8]) -> Sniffed {
    let mime = mime_of(bytes);
    Sniffed {
        stem: stem_of(mime),
        mime,
    }
}

/// [`sniff()`] of a file the user sends, which is parsed to see whether it is an
/// SVG ([D1375](../../../docs/architecture.md#decision-records)).
#[must_use]
pub fn sniff_to_send(bytes: &[u8]) -> Sniffed {
    let sniffed = sniff(bytes);
    if matches!(sniffed.mime, None | Some(MimeKey::Text)) && svg::is_svg(bytes) {
        return Sniffed {
            stem: Stem::Image,
            mime: Some(MimeKey::Svg),
        };
    }
    sniffed
}

/// What an item of a sniffed type is sent as. AT-1 takes the stem and the
/// extension as two facts from the shell; a voice message is recorded by
/// kyubi and never sniffed.
const fn stem_of(mime: Option<MimeKey>) -> Stem {
    match mime {
        Some(
            MimeKey::Jpeg
            | MimeKey::Png
            | MimeKey::Gif
            | MimeKey::Webp
            | MimeKey::Heic
            | MimeKey::Avif
            | MimeKey::Svg,
        ) => Stem::Image,
        Some(MimeKey::Mp4 | MimeKey::Webm | MimeKey::QuickTime) => Stem::Video,
        Some(MimeKey::Ogg | MimeKey::Mp3 | MimeKey::M4a | MimeKey::Flac | MimeKey::Wav) => {
            Stem::Audio
        }
        Some(MimeKey::Pdf | MimeKey::Zip | MimeKey::Text) | None => Stem::File,
    }
}

/// The MIME type an upload of a sniffed type declares: the allow-list's
/// entry as [privacy-and-security.md](../../../docs/privacy-and-security.md#file-names-bodies-and-generated-text)
/// writes it, and `application/octet-stream` for a type without one. This
/// writes the core's key out in the wire format and chooses nothing
/// (verification.md, exception class EX-5).
#[must_use]
pub const fn mime_type(mime: Option<MimeKey>) -> &'static str {
    match mime {
        Some(MimeKey::Jpeg) => "image/jpeg",
        Some(MimeKey::Png) => "image/png",
        Some(MimeKey::Gif) => "image/gif",
        Some(MimeKey::Webp) => "image/webp",
        Some(MimeKey::Heic) => "image/heic",
        Some(MimeKey::Avif) => "image/avif",
        Some(MimeKey::Svg) => "image/svg+xml",
        Some(MimeKey::Mp4) => "video/mp4",
        Some(MimeKey::Webm) => "video/webm",
        Some(MimeKey::QuickTime) => "video/quicktime",
        Some(MimeKey::Ogg) => "audio/ogg",
        Some(MimeKey::Mp3) => "audio/mpeg",
        Some(MimeKey::M4a) => "audio/mp4",
        Some(MimeKey::Flac) => "audio/flac",
        Some(MimeKey::Wav) => "audio/wav",
        Some(MimeKey::Pdf) => "application/pdf",
        Some(MimeKey::Zip) => "application/zip",
        Some(MimeKey::Text) => "text/plain",
        None => "application/octet-stream",
    }
}

/// The allow-list's types, for [`declared`].
const TYPES: [MimeKey; 17] = [
    MimeKey::Jpeg,
    MimeKey::Png,
    MimeKey::Gif,
    MimeKey::Webp,
    MimeKey::Heic,
    MimeKey::Avif,
    MimeKey::Mp4,
    MimeKey::Webm,
    MimeKey::QuickTime,
    MimeKey::Ogg,
    MimeKey::Mp3,
    MimeKey::M4a,
    MimeKey::Flac,
    MimeKey::Wav,
    MimeKey::Pdf,
    MimeKey::Zip,
    MimeKey::Text,
];

/// The type a message declares its file to be, for the name of a file whose
/// bytes are not at hand: one that is forwarded as it is (D1372). What the
/// allow-list doesn't have is a file without a type.
#[must_use]
pub fn declared(said: &str) -> Sniffed {
    let said = said.split(';').next().unwrap_or_default().trim();
    let mime = TYPES
        .into_iter()
        .find(|mime| mime_type(Some(*mime)).eq_ignore_ascii_case(said));
    Sniffed {
        stem: stem_of(mime),
        mime,
    }
}

fn mime_of(b: &[u8]) -> Option<MimeKey> {
    if b.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some(MimeKey::Jpeg);
    }
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(MimeKey::Png);
    }
    if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        return Some(MimeKey::Gif);
    }
    if b.starts_with(b"RIFF") {
        return match b.get(8..12) {
            Some(b"WEBP") => Some(MimeKey::Webp),
            Some(b"WAVE") => Some(MimeKey::Wav),
            _ => None,
        };
    }
    if b.get(4..8) == Some(b"ftyp") {
        return iso_bmff(b);
    }
    if b.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        // An EBML file is WebM when its header names that document type;
        // other Matroska files have no entry.
        let head = b.get(..64).unwrap_or(b);
        return head
            .windows(4)
            .any(|w| w == b"webm")
            .then_some(MimeKey::Webm);
    }
    if b.starts_with(b"OggS") {
        return Some(MimeKey::Ogg);
    }
    if b.starts_with(b"fLaC") {
        return Some(MimeKey::Flac);
    }
    if b.starts_with(b"ID3") || mpeg_layer3_sync(b) {
        return Some(MimeKey::Mp3);
    }
    if b.starts_with(b"%PDF-") {
        return Some(MimeKey::Pdf);
    }
    if b.starts_with(b"PK\x03\x04") || b.starts_with(b"PK\x05\x06") {
        return Some(MimeKey::Zip);
    }
    plain_text(b).then_some(MimeKey::Text)
}

/// An MPEG audio frame header of layer III: eleven set sync bits, then the
/// two layer bits `01`.
fn mpeg_layer3_sync(b: &[u8]) -> bool {
    matches!(b, [0xff, second, ..] if second & 0xe0 == 0xe0 && (second >> 1) & 0x03 == 0x01)
}

/// UTF-8 text with no control character but tab, line feed, form feed and
/// carriage return.
fn plain_text(b: &[u8]) -> bool {
    !b.is_empty()
        && std::str::from_utf8(b).is_ok()
        && b.iter()
            .all(|&c| c >= 0x20 && c != 0x7f || matches!(c, b'\t' | b'\n' | b'\r' | 0x0c))
}

/// An ISO base media file: the major brand of its `ftyp` box names it, or,
/// for the generic HEIF brands, the first compatible brand that does.
fn iso_bmff(b: &[u8]) -> Option<MimeKey> {
    let size = usize::try_from(u32::from_be_bytes(b.get(..4)?.try_into().ok()?)).ok()?;
    let major = b.get(8..12)?;
    if let Some(mime) = brand(major) {
        return Some(mime);
    }
    let end = size.min(b.len());
    b.get(16..end)?
        .as_chunks::<4>()
        .0
        .iter()
        .find_map(|compatible| match brand(compatible) {
            Some(mime @ (MimeKey::Heic | MimeKey::Avif)) => Some(mime),
            _ => None,
        })
}

fn brand(brand: &[u8]) -> Option<MimeKey> {
    match brand {
        b"heic" | b"heix" | b"heim" | b"heis" | b"hevc" | b"hevx" => Some(MimeKey::Heic),
        b"avif" | b"avis" => Some(MimeKey::Avif),
        b"qt  " => Some(MimeKey::QuickTime),
        b"M4A " | b"M4B " => Some(MimeKey::M4a),
        b"isom" | b"iso2" | b"iso3" | b"iso4" | b"iso5" | b"iso6" | b"mp41" | b"mp42" | b"avc1"
        | b"M4V " | b"dash" | b"mp71" => Some(MimeKey::Mp4),
        _ => None,
    }
}

/// Kani's bounded model checks (docs/testing-and-automation.md, 9. Bounded
/// model checking with Kani): what passes here is model-checked up to the
/// bound, not verified. Each harness checks every input of one fixed
/// length, which Kani finishes where one symbolic length did not.
#[cfg(kani)]
mod model_check {
    use super::{sniff, stem_of};

    /// Sniffing every input of `N` bytes answers without a panic, and the
    /// stem it answers is the one its type gives.
    fn sniffing_answers<const N: usize>() {
        let bytes: [u8; N] = kani::any();
        let sniffed = sniff(&bytes);
        assert!(sniffed.stem == stem_of(sniffed.mime));
    }

    /// Shorter than every signature but text and the MPEG sync.
    #[kani::proof]
    #[kani::unwind(5)]
    fn sniffing_3_bytes_answers() {
        sniffing_answers::<3>();
    }

    /// A RIFF form type or an `ftyp` major brand, and no more.
    #[kani::proof]
    #[kani::unwind(14)]
    fn sniffing_12_bytes_answers() {
        sniffing_answers::<12>();
    }

    /// An `ftyp` box with one compatible brand.
    #[kani::proof]
    #[kani::unwind(22)]
    fn sniffing_20_bytes_answers() {
        sniffing_answers::<20>();
    }
}

#[cfg(test)]
mod tests {
    use super::{TYPES, declared, mime_type};

    /// Every type Kyubi declares is read back as itself, whatever its case
    /// and its parameters; any other is no type at all.
    #[test]
    fn a_declared_type_is_read_back() {
        for mime in TYPES {
            let said = mime_type(Some(mime));
            for said in [said.to_owned(), format!("{}; a=b", said.to_uppercase())] {
                assert_eq!(declared(&said).mime, Some(mime), "{said}");
            }
        }
        for said in [
            "",
            "image",
            "image/jpeg2",
            "text/html",
            "application/octet-stream",
        ] {
            assert_eq!(declared(said).mime, None, "{said}");
        }
    }
}
