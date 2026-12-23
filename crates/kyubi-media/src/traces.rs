// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a file gives away, with its values, for the details of a message
//! ([D580](../../../docs/architecture.md#decision-records);
//! [verification.md §125](../../../docs/verification.md#125-what-a-file-gives-away)).
//!
//! The inventory of what the user sends names kinds alone and asks about
//! everything a strip would leave out. This reader is for looking: it also
//! gives the values, and leaves out what says nothing of anybody. It uses
//! the same parsers: the `parts` module for the structure of a JPEG, PNG,
//! WebP or GIF, `kamadak-exif` for an EXIF block and `nom-exif` for a
//! video's tracks. Which kind a tag is, the core says
//! ([`kyubi_core::exposure::exif_kind`], [`kyubi_core::exposure::track_kind`]).
//!
//! Every value is text somebody else may have written. It is cut to
//! [`VALUE_CHARS`] and cleaned of control characters and of the characters
//! that turn the direction of text. No `Debug` output holds one, and nothing
//! here logs.

use std::fmt;
use std::io::Cursor;

use exif::{Context, Exif, Field, In, Rational, Reader, Tag, Value};
use kyubi_core::attachment::{MimeKey, is_bidi};
use kyubi_core::exposure::{TagGroup, TraceKind, TrackTag, exif_kind, track_kind};

use crate::decode::ImageFormat;
use crate::parts;
use crate::sniff::sniff;

/// The most characters of one value that are kept.
pub const VALUE_CHARS: usize = 120;

/// The most values kept of one kind. A file can hold any number of comments.
const VALUES: usize = 8;

/// One kind of thing a file holds, and what it says.
#[derive(Clone, PartialEq, Eq)]
pub struct Trace {
    /// The kind.
    pub kind: TraceKind,
    /// The values found, cleaned and cut; empty where there is only the kind
    /// to name.
    pub values: Vec<String>,
}

impl fmt::Debug for Trace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Trace")
            .field("kind", &self.kind)
            .field("values", &self.values.len())
            .finish()
    }
}

/// What a file holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Traces {
    /// Each kind once, in the order of [`ORDER`].
    pub found: Vec<Trace>,
    /// Something in the file was not read, so it may hold more than this.
    pub unread: bool,
}

/// The order the kinds are listed in: what matters most first.
const ORDER: [TraceKind; 10] = [
    TraceKind::Place,
    TraceKind::Person,
    TraceKind::Serial,
    TraceKind::Time,
    TraceKind::Software,
    TraceKind::Thumbnail,
    TraceKind::Other,
    TraceKind::Camera,
    TraceKind::Lens,
    TraceKind::Exposure,
];

impl Traces {
    const fn new() -> Self {
        Self {
            found: Vec::new(),
            unread: false,
        }
    }

    /// The kinds alone.
    #[must_use]
    pub fn kinds(&self) -> Vec<TraceKind> {
        self.found.iter().map(|trace| trace.kind).collect()
    }

    /// The trace of `kind`, added if it is not there.
    fn of(&mut self, kind: TraceKind) -> &mut Trace {
        let at = self
            .found
            .iter()
            .position(|trace| trace.kind == kind)
            .unwrap_or_else(|| {
                self.found.push(Trace {
                    kind,
                    values: Vec::new(),
                });
                self.found.len() - 1
            });
        &mut self.found[at]
    }

    /// Names `kind`.
    fn name(&mut self, kind: TraceKind) {
        self.of(kind);
    }

    /// Names `kind` with a value, which is cleaned first. The same value is
    /// kept once.
    fn say(&mut self, kind: TraceKind, value: &str) {
        let value = clean(value);
        let trace = self.of(kind);
        if !value.is_empty() && trace.values.len() < VALUES && !trace.values.contains(&value) {
            trace.values.push(value);
        }
    }

    /// Something is there that kyubi names and does not read.
    fn unread(&mut self, name: &str) {
        self.unread = true;
        self.say(TraceKind::Other, name);
    }

    fn sorted(mut self) -> Self {
        self.found
            .sort_by_key(|trace| ORDER.iter().position(|kind| *kind == trace.kind));
        self
    }
}

/// `text` on one line, without control characters and characters that turn
/// the direction of text, cut to [`VALUE_CHARS`].
fn clean(text: &str) -> String {
    let mut out = String::new();
    let mut length = 0;
    let mut gap = false;
    for c in text.chars() {
        if c.is_whitespace() || c.is_control() {
            gap = !out.is_empty();
            continue;
        }
        // The core's list has the characters that open and close a run of
        // text; the marks have no width and turn it too.
        if is_bidi(c)
            || matches!(
                c,
                '\u{200e}' | '\u{200f}' | '\u{61c}' | '\u{200b}' | '\u{feff}'
            )
        {
            continue;
        }
        if length >= VALUE_CHARS {
            out.push('…');
            break;
        }
        if gap {
            out.push(' ');
            length += 1;
            gap = false;
        }
        out.push(c);
        length += 1;
    }
    out
}

/// What the file `bytes` holds, or `None` when it is of a type kyubi does not
/// read for this: a sound, a document, an archive, or anything unknown.
///
/// A file of a type kyubi reads whose metadata cannot be read is never
/// reported as empty: it holds other data, and more than is said.
#[must_use]
pub fn traces(bytes: &[u8]) -> Option<Traces> {
    let mime = sniff(bytes).mime;
    if let Some(format) = ImageFormat::of(mime) {
        return Some(image(format, bytes).sorted());
    }
    match mime {
        // An XMP item is not seen.
        Some(MimeKey::Heic | MimeKey::Avif) => {
            let mut traces = Traces::new();
            traces.unread = true;
            exif_of(bytes, &mut traces);
            Some(traces.sorted())
        }
        Some(MimeKey::Mp4 | MimeKey::QuickTime) => Some(video(bytes).sorted()),
        _ => None,
    }
}

/// A JPEG, PNG, WebP or GIF image: its EXIF block, and the parts a strip
/// would leave out.
fn image(format: ImageFormat, bytes: &[u8]) -> Traces {
    let mut traces = Traces::new();
    let Some(listing) = parts::list(format, bytes) else {
        traces.unread(DAMAGED);
        // The block may be whole where the picture is not.
        exif_of(bytes, &mut traces);
        return traces;
    };
    let mut blocks = 0;
    let last = listing.parts.len().saturating_sub(1);
    for place in listing.dropped() {
        if parts::exif_payload(format, bytes, &listing, place).is_some() {
            blocks += 1;
            continue;
        }
        let own = listing
            .parts
            .get(place)
            .and_then(|part| bytes.get(part.span.clone()))
            .unwrap_or_default();
        let ended = listing
            .parts
            .iter()
            .take(place)
            .any(|part| part.verdict == kyubi_core::attachment::Verdict::End);
        if place == last && ended {
            traces.unread("data after the end of the picture");
            continue;
        }
        match format {
            ImageFormat::Jpeg => jpeg_part(own, &mut traces),
            ImageFormat::Png => png_part(own, &mut traces),
            ImageFormat::Webp => webp_part(own, &mut traces),
            ImageFormat::Gif => gif_part(own, &mut traces),
        }
    }
    if listing.frame_drops() > 0 {
        traces.unread(UNKNOWN);
    }
    if blocks > 1 {
        traces.unread("a second EXIF block");
    }
    if blocks > 0 {
        exif_of(bytes, &mut traces);
    }
    traces
}

const DAMAGED: &str = "metadata that could not be read";
const UNKNOWN: &str = "data kyubi does not know";
const XMP: &str = "XMP data";
const COMMENT: &str = "a comment";

/// A JPEG segment that is no EXIF block: `0xFF`, the marker, two bytes of
/// length, the data.
fn jpeg_part(part: &[u8], traces: &mut Traces) {
    let marker = part.get(1).copied().unwrap_or_default();
    let data = part.get(4..).unwrap_or_default();
    match marker {
        // JFIF: the version, the unit and two densities, then the size of a
        // small copy, 0 by 0 where there is none.
        0xe0 if data.starts_with(b"JFIF\0") => {
            if data.get(12..14).is_some_and(|size| size != [0, 0]) {
                traces.name(TraceKind::Thumbnail);
            }
        }
        0xe0 if data.starts_with(b"JFXX\0") => traces.name(TraceKind::Thumbnail),
        0xe1 if data.starts_with(b"http://ns.adobe.com/") => traces.unread(XMP),
        0xe2 if data.starts_with(b"ICC_PROFILE\0") => {}
        0xe2 if data.starts_with(b"MPF\0") => traces.unread("another picture in the same file"),
        0xed => traces.unread("Photoshop or IPTC data"),
        0xfe => traces.unread(COMMENT),
        _ => traces.unread(UNKNOWN),
    }
}

/// A PNG chunk that is no EXIF block: four bytes of length, the type, the
/// data, a checksum.
fn png_part(part: &[u8], traces: &mut Traces) {
    let kind = part.get(4..8).unwrap_or_default();
    let data = part.get(8..).unwrap_or_default();
    match kind {
        b"iCCP" | b"pHYs" | b"bKGD" | b"hIST" | b"sBIT" | b"sPLT" | b"sTER" => {}
        b"tIME" => match data {
            [high, low, month, day, hour, minute, second, ..] => {
                let year = u16::from_be_bytes([*high, *low]);
                traces.say(
                    TraceKind::Time,
                    &format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} UTC"),
                );
            }
            _ => traces.name(TraceKind::Time),
        },
        b"iTXt" if data.starts_with(b"XML:com.adobe.xmp\0") => traces.unread(XMP),
        b"tEXt" | b"zTXt" | b"iTXt" => traces.unread("text"),
        _ => traces.unread(UNKNOWN),
    }
}

/// A WebP chunk that is no EXIF block: its ID, then its size and data.
fn webp_part(part: &[u8], traces: &mut Traces) {
    match part.get(..4).unwrap_or_default() {
        b"ICCP" => {}
        b"XMP " => traces.unread(XMP),
        _ => traces.unread(UNKNOWN),
    }
}

/// A GIF extension: `0x21`, its label, and for an application's the length
/// and the name.
fn gif_part(part: &[u8], traces: &mut Traces) {
    let label = part.get(1).copied().unwrap_or_default();
    let name = part.get(3..14).unwrap_or_default();
    match label {
        0xfe => traces.unread(COMMENT),
        0x01 => traces.unread("text"),
        0xff if name == b"ICCRGBG1012" => {}
        0xff if name == b"XMP DataXMP" => traces.unread(XMP),
        _ => traces.unread(UNKNOWN),
    }
}

/// Reads the EXIF block of the file `bytes`. A block that can be read in
/// part gives that part, and is said to hold more.
fn exif_of(bytes: &[u8], traces: &mut Traces) {
    let read = Reader::new()
        .continue_on_error(true)
        .read_from_container(&mut Cursor::new(bytes));
    match read {
        Ok(exif) => exif_fields(&exif, traces),
        Err(exif::Error::NotFound(_)) => {}
        Err(exif::Error::PartialResult(partial)) => {
            let (exif, _errors) = partial.into_inner();
            exif_fields(&exif, traces);
            traces.unread(DAMAGED);
        }
        Err(_unreadable) => traces.unread(DAMAGED),
    }
}

/// The directory of a field, as the core's table of tags knows it. Every
/// directory after the first is of a copy, and so is what hangs from it.
fn group(field: &Field) -> TagGroup {
    if field.ifd_num != In::PRIMARY {
        return TagGroup::Thumbnail;
    }
    match field.tag.context() {
        Context::Gps => TagGroup::Gps,
        Context::Interop => TagGroup::Interop,
        Context::Exif => TagGroup::Exif,
        _ => TagGroup::Image,
    }
}

fn exif_fields(exif: &Exif, traces: &mut Traces) {
    camera(exif, traces);
    lens(exif, traces);
    place(exif, traces);
    times(exif, traces);
    exposure(exif, traces);
    for field in exif.fields() {
        if says_nothing(field) {
            continue;
        }
        let Some(kind) = exif_kind(group(field), field.tag.number()) else {
            continue;
        };
        match kind {
            // Named by the functions above, with their values, and only
            // where the coordinates are ones.
            TraceKind::Place if field.tag != Tag::GPSAreaInformation => {}
            TraceKind::Camera
            | TraceKind::Lens
            | TraceKind::Exposure
            | TraceKind::Time
            | TraceKind::Thumbnail => traces.name(kind),
            TraceKind::Serial => {
                let of = match field.tag {
                    Tag::LensSerialNumber => "lens",
                    Tag::ImageUniqueID => "picture",
                    _ => "camera",
                };
                match text_of(field) {
                    Some(number) => traces.say(kind, &format!("{of} {number}")),
                    None => traces.name(kind),
                }
            }
            TraceKind::Place | TraceKind::Person | TraceKind::Software => match text_of(field) {
                Some(text) => traces.say(kind, &text),
                None => traces.name(kind),
            },
            TraceKind::Other => other(field, traces),
        }
    }
}

/// A field with no value in it: blank text, no numbers at all, or fractions
/// that are none (0/0 is how a phone writes that it does not know).
fn says_nothing(field: &Field) -> bool {
    match &field.value {
        Value::Ascii(lines) => lines
            .iter()
            .all(|line| clean(&String::from_utf8_lossy(line)).is_empty()),
        Value::Rational(numbers) => numbers.iter().all(|n| n.denom == 0),
        Value::SRational(numbers) => numbers.iter().all(|n| n.denom == 0),
        Value::Undefined(bytes, _) | Value::Byte(bytes) => {
            bytes.iter().all(|b| matches!(b, 0 | b' '))
        }
        _ => false,
    }
}

/// The text of a field that holds some.
fn text_of(field: &Field) -> Option<String> {
    let text = match &field.value {
        Value::Ascii(lines) => lines
            .iter()
            .map(|line| String::from_utf8_lossy(line).into_owned())
            .collect::<Vec<_>>()
            .join(" "),
        // `GPSAreaInformation`, `UserComment`: eight bytes name the encoding.
        Value::Undefined(bytes, _) => match bytes.split_at_checked(8) {
            Some((b"ASCII\0\0\0" | &[0, 0, 0, 0, 0, 0, 0, 0], text)) => {
                String::from_utf8_lossy(text).into_owned()
            }
            _ => return None,
        },
        // Windows' own tags: UTF-16, little-endian.
        Value::Byte(bytes) if matches!(field.tag.number(), 0x9c9b..=0x9c9f) => {
            let (pairs, _odd) = bytes.as_chunks::<2>();
            let units = pairs.iter().map(|pair| u16::from_le_bytes(*pair));
            char::decode_utf16(units)
                .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                .collect()
        }
        _ => return None,
    };
    let text = clean(&text);
    (!text.is_empty()).then_some(text)
}

/// The text of `tag` of the primary picture.
fn text(exif: &Exif, tag: Tag) -> Option<String> {
    exif.get_field(tag, In::PRIMARY).and_then(text_of)
}

/// The make and the model as one name: a model mostly begins with its make.
fn made(make: Option<String>, model: Option<String>) -> Option<String> {
    match (make, model) {
        (Some(make), Some(model)) => {
            let starts = model
                .get(..make.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(&make));
            Some(if starts {
                model
            } else {
                format!("{make} {model}")
            })
        }
        (make, model) => make.or(model),
    }
}

fn camera(exif: &Exif, traces: &mut Traces) {
    if let Some(name) = made(text(exif, Tag::Make), text(exif, Tag::Model)) {
        traces.say(TraceKind::Camera, &name);
    }
}

fn lens(exif: &Exif, traces: &mut Traces) {
    if let Some(name) = made(text(exif, Tag::LensMake), text(exif, Tag::LensModel)) {
        traces.say(TraceKind::Lens, &name);
    } else if let Some(field) = exif.get_field(Tag::LensSpecification, In::PRIMARY)
        && !says_nothing(field)
    {
        traces.say(
            TraceKind::Lens,
            &field.display_value().with_unit(exif).to_string(),
        );
    }
}

/// The settings a photographer would name. The kind also covers the rest of
/// what a camera notes of the shot, which is not listed.
fn exposure(exif: &Exif, traces: &mut Traces) {
    for (tag, before, after) in [
        (Tag::ExposureTime, "", ""),
        (Tag::FNumber, "", ""),
        (Tag::PhotographicSensitivity, "ISO ", ""),
        (Tag::FocalLength, "", ""),
        (Tag::FocalLengthIn35mmFilm, "", " in 35 mm film"),
    ] {
        if let Some(field) = exif.get_field(tag, In::PRIMARY)
            && !says_nothing(field)
        {
            let value = field.display_value().with_unit(exif);
            traces.say(TraceKind::Exposure, &format!("{before}{value}{after}"));
        }
    }
}

/// The times, the moment the picture was taken first, each with its offset.
fn times(exif: &Exif, traces: &mut Traces) {
    for (time, offset) in [
        (Tag::DateTimeOriginal, Tag::OffsetTimeOriginal),
        (Tag::DateTimeDigitized, Tag::OffsetTimeDigitized),
        (Tag::DateTime, Tag::OffsetTime),
    ] {
        let Some(field) = exif.get_field(time, In::PRIMARY) else {
            continue;
        };
        if says_nothing(field) {
            continue;
        }
        let value = field.display_value();
        match text(exif, offset) {
            Some(offset) => traces.say(TraceKind::Time, &format!("{value} {offset}")),
            None => traces.say(TraceKind::Time, &value.to_string()),
        }
    }
}

/// The coordinates of the picture and of where it points to.
fn place(exif: &Exif, traces: &mut Traces) {
    for (latitude, south, longitude, west, before) in [
        (
            Tag::GPSLatitude,
            Tag::GPSLatitudeRef,
            Tag::GPSLongitude,
            Tag::GPSLongitudeRef,
            "",
        ),
        (
            Tag::GPSDestLatitude,
            Tag::GPSDestLatitudeRef,
            Tag::GPSDestLongitude,
            Tag::GPSDestLongitudeRef,
            "towards ",
        ),
    ] {
        let north = degrees(exif, latitude, south, b'S');
        let east = degrees(exif, longitude, west, b'W');
        match (north, east) {
            (Some(north), Some(east)) => {
                if let Some(place) = coordinates(north, east) {
                    traces.say(TraceKind::Place, &format!("{before}{place}"));
                }
            }
            // One of the two is less than a place and still says something
            // of it.
            (Some(one), None) | (None, Some(one)) if one != 0.0 => {
                traces.name(TraceKind::Place);
            }
            _ => {}
        }
    }
}

/// Two coordinates in degrees, or `None` for 0, 0, which is what is written
/// where there is no place.
fn coordinates(north: f64, east: f64) -> Option<String> {
    (north != 0.0 || east != 0.0).then(|| format!("{north:.5}, {east:.5}"))
}

/// A coordinate in degrees: degrees, minutes and seconds, negative where the
/// field `sign` says `negative`.
fn degrees(exif: &Exif, tag: Tag, sign: Tag, negative: u8) -> Option<f64> {
    let field = exif.get_field(tag, In::PRIMARY)?;
    let Value::Rational(numbers) = &field.value else {
        return None;
    };
    let mut sum = 0.0;
    let mut scale = 1.0;
    // The first must be a number; minutes or seconds may be left out.
    for (at, number) in numbers.iter().take(3).enumerate() {
        if let Some(number) = finite(*number) {
            sum += number / scale;
        } else if at == 0 {
            return None;
        }
        scale *= 60.0;
    }
    if numbers.is_empty() {
        return None;
    }
    let turned = exif
        .get_field(sign, In::PRIMARY)
        .is_some_and(|field| match &field.value {
            Value::Ascii(lines) => lines
                .first()
                .and_then(|line| line.first())
                .is_some_and(|c| c.eq_ignore_ascii_case(&negative)),
            _ => false,
        });
    Some(if turned { -sum } else { sum })
}

fn finite(number: Rational) -> Option<f64> {
    (number.denom != 0).then(|| number.to_f64())
}

/// A field of no other kind: its name and, where it is text, the text.
fn other(field: &Field, traces: &mut Traces) {
    if field.tag == Tag::MakerNote {
        traces.unread("the camera maker's own notes");
        return;
    }
    let name = match field.tag {
        Tag::ImageDescription => "description",
        Tag::UserComment => "comment",
        tag => match tag.number() {
            0x9c9b => "title",
            0x9c9c => "comment",
            0x9c9e => "keywords",
            0x9c9f => "subject",
            _ => {
                if tag.description().is_none() {
                    traces.unread(UNKNOWN);
                } else {
                    traces.say(TraceKind::Other, "other notes of the camera");
                }
                return;
            }
        },
    };
    match text_of(field) {
        Some(text) => traces.say(TraceKind::Other, &format!("{name}: {text}")),
        None => traces.say(TraceKind::Other, &format!("a {name}")),
    }
}

/// The core's name for what nom-exif calls `tag`.
const fn track_tag(tag: nom_exif::TrackInfoTag) -> TrackTag {
    use nom_exif::TrackInfoTag as Tag;
    match tag {
        Tag::Make => TrackTag::Make,
        Tag::Model => TrackTag::Model,
        Tag::Software => TrackTag::Software,
        Tag::CreateDate => TrackTag::CreateDate,
        Tag::DurationMs => TrackTag::DurationMs,
        Tag::Width => TrackTag::Width,
        Tag::Height => TrackTag::Height,
        Tag::GpsIso6709 => TrackTag::Place,
        Tag::Author => TrackTag::Author,
        _ => TrackTag::Unknown,
    }
}

/// An MP4 or `QuickTime` video: what nom-exif reads of its tracks. Its boxes
/// can hold more, so it is always said to.
fn video(bytes: &[u8]) -> Traces {
    use nom_exif::{EntryValue, MediaParser, MediaSource, TrackInfoTag};

    let mut traces = Traces::new();
    traces.unread = true;
    let info = MediaSource::from_memory(bytes.to_vec())
        .and_then(|source| MediaParser::new().parse_track(source));
    let Ok(info) = info else {
        traces.unread(DAMAGED);
        return traces;
    };
    let text = |tag| match info.get(tag) {
        Some(EntryValue::Text(text)) => Some(clean(text)).filter(|text| !text.is_empty()),
        _ => None,
    };
    // Where the parser reads the coordinates, they are written as a
    // picture's are.
    let place = info
        .gps_info()
        .and_then(|gps| gps.latitude_decimal().zip(gps.longitude_decimal()));
    if let Some((north, east)) = place
        && let Some(place) = coordinates(north, east)
    {
        traces.say(TraceKind::Place, &place);
    }
    for (tag, value) in info.iter() {
        let Some(kind) = track_kind(track_tag(tag)) else {
            continue;
        };
        let value = match kind {
            TraceKind::Camera => made(text(TrackInfoTag::Make), text(TrackInfoTag::Model)),
            TraceKind::Place if place.is_some() => None,
            // The container counts from 1904, and 0 is "not known".
            TraceKind::Time => Some(value.to_string()).filter(|t| !t.starts_with("1904-01-01")),
            TraceKind::Other => {
                traces.unread(UNKNOWN);
                None
            }
            _ => text(tag),
        };
        if let Some(value) = value {
            traces.say(kind, &value);
        }
    }
    traces
}
