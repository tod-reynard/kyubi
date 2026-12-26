// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! EXIF through `kamadak-exif`, the parser D51 chose for images because it
//! shares no code with img-parts, which the strip writes with, or with
//! nom-exif, which reads video
//! ([D51](../../../docs/architecture.md#decision-records)).
//!
//! It gives two things: the `Orientation` value the core turns into a
//! transform or a block (AT-16, AT-17), and the kinds of what an EXIF block
//! holds, for the inventory. The kinds are what the review panel says was
//! found; AT-6 treats every kind alike, so no answer of the core depends on
//! them. A field whose tag `kamadak-exif` does not know becomes `Unknown`.
//!
//! Every block goes through the `exif_block` module, which refuses one that
//! would take more memory than a photo's does.

use exif::{Context, Exif, In, Tag};
use kyubi_core::attachment::{FindingKind, orientation_of_block};

use crate::exif_block;

/// The value of the `Orientation` tag of the primary image in a raw EXIF
/// block (the TIFF structure), or 0 when there is none or the block cannot
/// be read: the core reads 0, like every value outside 1 to 8, as no
/// transform.
pub(crate) fn orientation_value(raw: &[u8]) -> u16 {
    exif_block::read(raw.to_vec(), false)
        .ok()
        .as_ref()
        .and_then(|exif| exif.get_field(Tag::Orientation, In::PRIMARY))
        .and_then(|field| field.value.get_uint(0))
        .and_then(|value| u16::try_from(value).ok())
        .unwrap_or(0)
}

/// The `Orientation` value of the file `bytes` (JPEG, PNG, WebP or HEIF).
pub(crate) fn file_orientation_value(bytes: &[u8]) -> u16 {
    exif_block::read_file(bytes, false)
        .ok()
        .and_then(|exif| exif.get_field(Tag::Orientation, In::PRIMARY).cloned())
        .and_then(|field| field.value.get_uint(0))
        .and_then(|value| u16::try_from(value).ok())
        .unwrap_or(0)
}

/// What kamadak-exif found in the file `bytes`.
pub(crate) enum Found {
    /// No EXIF block, or only the orientation block kyubi writes, which the
    /// core recognises byte for byte (AT-17).
    Nothing,
    /// The kinds of the fields of an EXIF block, each once, in the order
    /// first seen.
    Kinds(Vec<FindingKind>),
    /// A block that could not be read.
    Unreadable,
}

/// Reads the EXIF block of the file `bytes`, and lists what it holds.
pub(crate) fn found(bytes: &[u8]) -> Found {
    match exif_block::read_file(bytes, false) {
        Ok(exif) => kinds(&exif),
        Err(exif::Error::NotFound(_)) => Found::Nothing,
        Err(_unreadable) => Found::Unreadable,
    }
}

fn kinds(exif: &Exif) -> Found {
    if orientation_of_block(exif.buf()).is_some() {
        return Found::Nothing;
    }
    let mut kinds = Vec::new();
    for field in exif.fields() {
        let kind = kind_of(field.tag, field.ifd_num);
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    if kinds.is_empty() {
        // A block with no field still says something was written there.
        kinds.push(FindingKind::Embedded);
    }
    Found::Kinds(kinds)
}

/// The kind of thing a field tells, from the list in
/// [privacy-and-security.md](../../../docs/privacy-and-security.md#images):
/// GPS, device and serial numbers, owner, times and offsets, software, the
/// thumbnail's directory.
fn kind_of(tag: Tag, ifd: In) -> FindingKind {
    if ifd == In::THUMBNAIL {
        return FindingKind::Thumbnail;
    }
    if tag.context() == Context::Gps {
        return FindingKind::Location;
    }
    match tag {
        Tag::Make
        | Tag::Model
        | Tag::BodySerialNumber
        | Tag::LensMake
        | Tag::LensModel
        | Tag::LensSerialNumber
        | Tag::LensSpecification
        | Tag::ImageUniqueID => FindingKind::Device,
        Tag::Artist | Tag::Copyright | Tag::CameraOwnerName => FindingKind::Person,
        Tag::DateTime
        | Tag::DateTimeOriginal
        | Tag::DateTimeDigitized
        | Tag::OffsetTime
        | Tag::OffsetTimeOriginal
        | Tag::OffsetTimeDigitized
        | Tag::SubSecTime
        | Tag::SubSecTimeOriginal
        | Tag::SubSecTimeDigitized => FindingKind::Time,
        Tag::Software => FindingKind::Software,
        known if known.description().is_some() => FindingKind::Embedded,
        _ => FindingKind::Unknown,
    }
}
