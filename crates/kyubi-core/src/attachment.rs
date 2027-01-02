// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Attachment decisions: what the content kyubi sends says besides what the
//! user wrote.
//!
//! Component 17 of [verification.md](../../../docs/verification.md),
//! properties AT-1 to AT-46 and AT-68. What kyubi sends carries metadata too: a local
//! file name, fallback text in the UI's language, a time that shows the
//! timezone (D16,
//! [privacy-and-security.md](../../../docs/privacy-and-security.md#metadata-in-content)).
//!
//! Four decisions are here. [`neutral_name`] gives the name a processed
//! item is sent under from its sniffed type alone, one of a small fixed set
//! (AT-1 to AT-3). [`outbound_name`] gives the name for the way it is to be
//! named, a [`Naming`]: that neutral name, sixteen hexadecimal digits that
//! write eight bytes the shell drew or the first eight of the hash of what
//! is sent, or the original name (D583; AT-4 and AT-42 to AT-44). [`naming`]
//! makes the [`Naming`] from the user's choice and what there is to name the
//! item from (AT-45), and none where that is missing (AT-46), and [`body_and_filename`] places the name in the event
//! (AT-4). [`attachment_permit`] issues the capability the upload path
//! takes, only for an item whose independent re-parse found nothing or
//! whose findings the user confirmed one by one (AT-6, AT-7), and for a
//! video only when there was something to confirm (AT-30).
//!
//! [`generated_text`] is the one table of generated text (AT-5): every
//! string kyubi writes for other people to read is a constant of it, with
//! the user's own text placed where the kind says and a number written in
//! decimal digits. The function takes no locale, so its answer is the same
//! whatever the UI language, and no kind takes a time.
//!
//! A new poll's fallback is the text matrix-sdk-ffi's `PollData::fallback_text`
//! builds, which the clients on those bindings send as
//! `org.matrix.msc1767.text`: the question, then a line `N. answer` for
//! each answer (`bindings/matrix-sdk-ffi/src/timeline/mod.rs` at the tag
//! `matrix-sdk-0.20.0`, read 2026-12-04). MSC3381's own example of a poll
//! start has the same shape. Sending it keeps kyubi's polls like theirs
//! (D23).
//!
//! The submodules hold the decisions of the processing step, which
//! `kyubi-media` asks before an item reaches the permit. `action` says what
//! is done with an item: re-encode it, strip it, leave it as it is, ask, or
//! refuse ([`attachment_action`], AT-9, AT-10 and AT-31). `keep` holds the keep
//! lists for the parts of a JPEG, PNG, WebP and GIF file and the flags of a
//! WebP file ([`jpeg_verdict`], [`png_verdict`], [`webp_verdict`],
//! [`gif_verdict`], [`kept_places`], [`webp_flags`]; AT-11 to AT-15).
//! `orient` holds the orientation transform and the one EXIF block kyubi
//! writes itself ([`orientation_transform`], [`orientation_exif`],
//! [`orientation_block`], [`orientation_of_block`]; AT-16 and AT-17).
//! `saved` gives the name the save dialog offers for a file someone sent
//! ([`saved_name`], AT-18, AT-19, AT-26 to AT-29, AT-33 to AT-41 and AT-68), and says
//! which characters are bidirectional controls ([`is_bidi`]). `encode` gives the size a re-encoded
//! image is scaled to and the format it is written in ([`scaled_size`],
//! [`image_encoding`], [`encoded_as`]; AT-20, AT-21, AT-23 and AT-32). `found` says which
//! parts of an image are findings: those a strip leaves out, but for a
//! JPEG's JFIF header ([`jpeg_benign`], [`found_places`]; AT-24 and AT-25).
//! `svg` is component 232, for D1375 and D1376: what a cleaned SVG keeps, how
//! large the picture of one is, and which received file claims to be one
//! ([`svg_element_kept`], [`svg_attribute`], [`svg_property_kept`],
//! [`svg_picture_side`], [`claims_drawing`]; SG-1 to SG-8).
//! `written` is component 96, for D290: what a re-encoded image's samples
//! are cleared of before they are written ([`clear_hidden`]), and what a
//! kept name becomes ([`kept_name`]; WR-1 to WR-8).
use crate::key_pool::AcctId;
use vstd::prelude::*;

mod action;
mod audio;
mod encode;
mod found;
mod keep;
mod orient;
mod saved;
mod svg;
mod video;
mod written;

pub use action::{Action, ActionFacts, Class, attachment_action};
pub use audio::{
    BoxVerdict, box_verdict, entry_verdict, flac_in_box_verdict, flac_verdict, format_known,
    hidden_sound, other_track, unnamed_bytes, wav_verdict,
};
pub use encode::{Encoding, Pixels, ScaleRefusal, encoded_as, image_encoding, scaled_size};
pub use found::{found_places, jpeg_benign};
pub use keep::{
    GifBlock, Verdict, gif_verdict, jpeg_verdict, kept_places, png_verdict, webp_flags,
    webp_verdict,
};
pub use orient::{
    Transform, orientation_block, orientation_exif, orientation_of_block, orientation_transform,
};
pub use saved::{is_bidi, saved_name};
#[cfg(verus_only)]
pub(crate) use svg::ends_in_svg;
pub use svg::{
    LEAST_SVG_SIDE, SVG_ADDRESSES, SVG_ATTRIBUTES, SVG_ELEMENTS, SVG_PICTURES, SVG_PRESENTATION,
    SVG_STYLE_ONLY, SvgAttribute, claims_drawing, svg_attribute, svg_element_kept,
    svg_picture_side, svg_property_kept,
};
pub use video::{
    TrackVerdict, apart, brand_known, edit_follows, hidden_pictures, inside, picture_entry_verdict,
    picture_format_known, plain_frame, sound_len, track_verdict, unnamed_parts, video_box_verdict,
    video_sound_known,
};
pub use written::{clear_hidden, kept_name};

verus! {

/// AT-1. The stem of a neutral name: what the item is sent as.
pub closed spec fn spec_stem(stem: Stem) -> Seq<char> {
    match stem {
        Stem::Image => "image"@,
        Stem::Video => "video"@,
        Stem::Audio => "audio"@,
        Stem::VoiceMessage => "voice-message"@,
        Stem::File => "file"@,
    }
}

/// AT-1. The extension of a sniffed type on the allow-list.
pub closed spec fn spec_extension(mime: MimeKey) -> Seq<char> {
    match mime {
        MimeKey::Jpeg => "jpg"@,
        MimeKey::Png => "png"@,
        MimeKey::Gif => "gif"@,
        MimeKey::Webp => "webp"@,
        MimeKey::Heic => "heic"@,
        MimeKey::Avif => "avif"@,
        MimeKey::Mp4 => "mp4"@,
        MimeKey::Webm => "webm"@,
        MimeKey::QuickTime => "mov"@,
        MimeKey::Ogg => "ogg"@,
        MimeKey::Mp3 => "mp3"@,
        MimeKey::M4a => "m4a"@,
        MimeKey::Flac => "flac"@,
        MimeKey::Wav => "wav"@,
        MimeKey::Pdf => "pdf"@,
        MimeKey::Zip => "zip"@,
        MimeKey::Text => "txt"@,
        MimeKey::Svg => "svg"@,
    }
}

/// AT-1, AT-3. The neutral outbound name of a processed item: its stem, a
/// full stop and the extension of its sniffed type, or `file.bin` when the
/// type has no entry on the allow-list. It is a function of the sniffed
/// type alone.
pub closed spec fn spec_neutral(sniffed: Sniffed) -> Seq<char> {
    match sniffed.mime {
        Some(mime) => spec_stem(sniffed.stem).push('.') + spec_extension(mime),
        None => "file.bin"@,
    }
}

/// AT-1. The finite set of neutral names: `file.bin`, and each stem with
/// each extension of the allow-list.
pub closed spec fn spec_name_language(name: Seq<char>) -> bool {
    name == "file.bin"@ || exists|stem: Stem, mime: MimeKey|
        name == #[trigger] spec_neutral(Sniffed { stem, mime: Some(mime) })
}

/// AT-1. The alphabet of neutral names: `a` to `z`, `0` to `9`, `.` and `-`.
pub closed spec fn spec_name_char(c: char) -> bool {
    ('a' <= c && c <= 'z') || ('0' <= c && c <= '9') || c == '.' || c == '-'
}

/// How an item is to be named, as a spec value. Only `Original` holds the
/// original name.
pub ghost enum NamingModel {
    /// By its sniffed type alone.
    Neutral,
    /// By bytes drawn at random.
    Random(Seq<u8>),
    /// By the first bytes of the hash of what is sent.
    Hash(Seq<u8>),
    /// By its original name.
    Original(Seq<char>),
}

/// AT-45, AT-46. The way of naming that a mode stands for, from the bytes
/// drawn, the whole hash and the original name: each mode takes what it is
/// named for, and nothing of the others. Of the hash it takes the first
/// eight bytes. There is no way when what the mode takes is absent.
pub closed spec fn spec_naming(
    mode: NameMode,
    drawn: Option<Seq<u8>>,
    hash: Option<Seq<u8>>,
    original: Seq<char>,
) -> Option<NamingModel> {
    match mode {
        NameMode::Neutral => Some(NamingModel::Neutral),
        NameMode::Random => match drawn {
            Some(bytes) => Some(NamingModel::Random(bytes)),
            None => None,
        },
        NameMode::Hash => match hash {
            Some(digest) => Some(NamingModel::Hash(digest.subrange(0, 8))),
            None => None,
        },
        NameMode::Original => Some(NamingModel::Original(original)),
    }
}

/// AT-45, AT-46. The name an item is sent under, straight from the mode and
/// what there is to name it from, or none. The lemmas over both steps,
/// [`naming`] and [`outbound_name`], are said of it.
pub closed spec fn spec_name_from(
    mode: NameMode,
    drawn: Option<Seq<u8>>,
    hash: Option<Seq<u8>>,
    original: Seq<char>,
    sniffed: Sniffed,
) -> Option<Seq<char>> {
    match spec_naming(mode, drawn, hash, original) {
        Some(way) => Some(spec_outbound_name(way, sniffed)),
        None => None,
    }
}

/// AT-42. The small hexadecimal digit of a value from 0 to 15.
pub closed spec fn spec_hex_digit(value: int) -> char {
    seq!['0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f'][value]
}

/// AT-42. Bytes in hexadecimal: two digits for each byte, the bytes in
/// their order and each byte's high digit first.
pub closed spec fn spec_hex(bytes: Seq<u8>) -> Seq<char> {
    Seq::new(
        2 * bytes.len(),
        |k: int|
            if k % 2 == 0 {
                spec_hex_digit((bytes[k / 2] as int) / 16)
            } else {
                spec_hex_digit((bytes[k / 2] as int) % 16)
            },
    )
}

/// AT-42. The name that writes bytes in hexadecimal: the digits, a full
/// stop and the extension of the sniffed type, or `bin` when the type has no
/// entry on the allow-list.
pub closed spec fn spec_hex_name(bytes: Seq<u8>, mime: Option<MimeKey>) -> Seq<char> {
    spec_hex(bytes).push('.') + match mime {
        Some(mime) => spec_extension(mime),
        None => "bin"@,
    }
}

/// AT-42. The value of a small hexadecimal digit, `0` to `9` or `a` to `f`,
/// and -1 for every other character.
pub open spec fn small_hex_value(c: char) -> int {
    if '0' <= c <= '9' {
        (c as u32) as int - 0x30
    } else if 'a' <= c <= 'f' {
        (c as u32) as int - 0x61 + 10
    } else {
        -1
    }
}

/// AT-42. Whether a name reads back as eight bytes and a type: its first
/// sixteen characters are small hexadecimal digits, of which the first two
/// give the first byte, the next two the second and so on, sixteen times
/// the first digit of a pair and the second; then a full stop; then the
/// type's extension, or `bin` without one, and nothing more. It is written
/// from the name back to the bytes, and does not use [`spec_hex_name`].
pub open spec fn reads_back(name: Seq<char>, bytes: Seq<u8>, mime: Option<MimeKey>) -> bool {
    &&& name.len() > 17
    &&& forall|k: int| 0 <= k < 16 ==> small_hex_value(#[trigger] name[k]) >= 0
    &&& forall|i: int|
        0 <= i < 8 ==> (#[trigger] bytes[i]) as int == 16 * small_hex_value(name[2 * i])
            + small_hex_value(name[2 * i + 1])
    &&& name[16] == '.'
    &&& mime matches Some(mime) ==> name.subrange(17, name.len() as int) == spec_extension(mime)
    &&& mime is None ==> name.subrange(17, name.len() as int) == seq!['b', 'i', 'n']
}

/// AT-2, AT-4, AT-42. The name an item is sent under, for a way of naming
/// it: the neutral name; the drawn bytes or those of the hash in
/// hexadecimal, with the type's extension; or the original name, for which
/// the neutral name stands in when it is empty.
pub closed spec fn spec_outbound_name(naming: NamingModel, sniffed: Sniffed) -> Seq<char> {
    match naming {
        NamingModel::Neutral => spec_neutral(sniffed),
        NamingModel::Random(bytes) => spec_hex_name(bytes, sniffed.mime),
        NamingModel::Hash(bytes) => spec_hex_name(bytes, sniffed.mime),
        NamingModel::Original(original) => if original.len() > 0 {
            original
        } else {
            spec_neutral(sniffed)
        },
    }
}

/// AT-4. `body` and `filename` of a media event, from the caption and the
/// name the item is sent under. With a caption that is not empty, `body` is
/// the caption and `filename` the name. Without one, `body` is the name and
/// `filename` is absent.
pub closed spec fn spec_body_filename(caption: Option<Seq<char>>, name: Seq<char>) -> (
    Seq<char>,
    Option<Seq<char>>,
) {
    match caption {
        Some(text) => if text.len() > 0 {
            (text, Some(name))
        } else {
            (name, None)
        },
        None => (name, None),
    }
}

/// Whether the user confirmed a finding: its ID is on the list of those
/// confirmed for the item.
pub closed spec fn spec_confirmed(confirmed: Seq<u64>, id: u64) -> bool {
    exists|k: int| 0 <= k < confirmed.len() && #[trigger] confirmed[k] == id
}

/// Whether the user confirmed every finding of a list.
pub closed spec fn spec_all_confirmed(findings: Seq<Finding>, confirmed: Seq<u64>) -> bool {
    forall|i: int|
        0 <= i < findings.len() ==> spec_confirmed(confirmed, (#[trigger] findings[i]).id)
}

/// AT-6. Whether an item may be uploaded: the independent re-parse
/// succeeded, and either it found nothing, or the policy is to ask and the
/// user confirmed every finding. A finding of any kind counts, `Unknown`
/// included, and a failed re-parse is never made good by a confirmation.
pub closed spec fn spec_clean_or_confirmed(
    inventory: InventoryModel,
    confirmed: Seq<u64>,
    policy: Unstrippable,
) -> bool {
    inventory.parse_ok && (inventory.findings.len() == 0 || (policy is Ask && spec_all_confirmed(
        inventory.findings,
        confirmed,
    )))
}

/// AT-30. Whether a sniffed type is a video's: `video/mp4`, `video/webm`
/// or `video/quicktime`, the three video types of the allow-list.
pub open spec fn spec_video_type(mime: Option<MimeKey>) -> bool {
    mime == Some(MimeKey::Mp4) || mime == Some(MimeKey::Webm) || mime == Some(MimeKey::QuickTime)
}

/// AT-30. Whether an item is a video: it is sent as one, or its sniffed
/// type is a video's. Either is enough, so that no pair of a stem and a
/// type passes a video as something else.
pub open spec fn spec_video(sniffed: Sniffed) -> bool {
    sniffed.stem is Video || spec_video_type(sniffed.mime)
}

/// AT-30. Whether an item may be uploaded, its type read: AT-6's rule,
/// and for a video an inventory that holds at least one finding. None of
/// kyubi's parsers sees everything a video can hold, so a video in which
/// nothing was found is not known to be clean, and with nothing listed
/// there is nothing the user could confirm. So a video is uploaded only
/// under `Ask`, and only after the user confirmed something.
pub closed spec fn spec_permitted(
    sniffed: Sniffed,
    inventory: InventoryModel,
    confirmed: Seq<u64>,
    policy: Unstrippable,
) -> bool {
    spec_clean_or_confirmed(inventory, confirmed, policy) && (spec_video(sniffed)
        ==> inventory.findings.len() > 0)
}

/// What the independent re-parse of a processed item found, as a spec
/// value.
pub ghost struct InventoryModel {
    /// What it found, in its order.
    pub findings: Seq<Finding>,
    /// Whether the re-parse succeeded.
    pub parse_ok: bool,
}

/// What is to be uploaded and how it is to be named, as a spec value.
pub ghost struct UploadModel {
    /// The account that uploads.
    pub acct: AcctId,
    /// Where the upload goes.
    pub dest: UploadDest,
    /// The processed item.
    pub item: u64,
    /// The item's sniffed type.
    pub sniffed: Sniffed,
    /// The caption, if the user wrote one.
    pub caption: Option<Seq<char>>,
    /// How it is to be named.
    pub naming: NamingModel,
}

/// The facts an [`AttachmentPermit`] was issued under.
pub ghost struct IssueFacts {
    /// What was to be uploaded.
    pub upload: UploadModel,
    /// What the re-parse found.
    pub inventory: InventoryModel,
    /// The findings the user confirmed for the item.
    pub confirmed: Seq<u64>,
    /// The policy for what cannot be stripped.
    pub policy: Unstrippable,
}

/// What an [`AttachmentPermit`] names.
pub ghost struct PermitModel {
    /// The account that uploads.
    pub acct: AcctId,
    /// Where the upload goes.
    pub dest: UploadDest,
    /// The processed item.
    pub item: u64,
    /// The name the item is sent under.
    pub name: Seq<char>,
    /// The event's `body`.
    pub body: Seq<char>,
    /// The event's `filename`, when it has one.
    pub filename: Option<Seq<char>>,
}

/// AT-7. What a permit says, given the facts it was issued under: the
/// inventory was clean or confirmed (AT-6) and, for a video, held a
/// finding (AT-30); the permit names the upload's account, destination and
/// item, and its name, `body` and `filename` are the ones the rules give
/// for that upload (AT-1 to AT-4).
pub closed spec fn spec_permit_ok(permit: PermitModel, issued: IssueFacts) -> bool {
    &&& spec_permitted(issued.upload.sniffed, issued.inventory, issued.confirmed, issued.policy)
    &&& permit.acct == issued.upload.acct
    &&& permit.dest == issued.upload.dest
    &&& permit.item == issued.upload.item
    &&& permit.name == spec_outbound_name(issued.upload.naming, issued.upload.sniffed)
    &&& (permit.body, permit.filename) == spec_body_filename(issued.upload.caption, permit.name)
}

/// AT-6, AT-30. Why an item gets no permit, for a sniffed type, an
/// inventory, a list of confirmed findings and a policy. A video whose
/// inventory lists nothing is refused as an item kyubi could not read:
/// what it holds is not known, and no confirmation admits it.
pub closed spec fn spec_refusal(
    sniffed: Sniffed,
    inventory: InventoryModel,
    confirmed: Seq<u64>,
    policy: Unstrippable,
    reason: NotClean,
) -> bool {
    match reason {
        NotClean::ParseFailed => !inventory.parse_ok || (spec_video(sniffed)
            && inventory.findings.len() == 0),
        NotClean::Refused => inventory.parse_ok && inventory.findings.len() > 0 && policy is Refuse,
        NotClean::Unconfirmed { finding } => inventory.parse_ok && policy is Ask && exists|i: int|
            0 <= i < inventory.findings.len() && (#[trigger] inventory.findings[i]).id == finding
                && !spec_confirmed(confirmed, finding) && forall|j: int|
                0 <= j < i ==> spec_confirmed(confirmed, (#[trigger] inventory.findings[j]).id),
    }
}

/// The text of an optional string.
pub closed spec fn spec_text_of(text: Option<String>) -> Option<Seq<char>> {
    match text {
        Some(text) => Some(text@),
        None => None,
    }
}

/// The text of an optional string slice.
pub closed spec fn spec_text_of_str(text: Option<&str>) -> Option<Seq<char>> {
    match text {
        Some(text) => Some(text@),
        None => None,
    }
}

/// The bytes of an optional array.
pub closed spec fn spec_bytes_of<const N: usize>(bytes: Option<[u8; N]>) -> Option<Seq<u8>> {
    match bytes {
        Some(bytes) => Some(bytes@),
        None => None,
    }
}

/// The way of naming, as a spec value, where there is one.
pub closed spec fn spec_way_of(way: Option<Naming<'_>>) -> Option<NamingModel> {
    match way {
        Some(way) => Some(way@),
        None => None,
    }
}

/// The decimal digit of a value below ten.
pub closed spec fn spec_digit(d: nat) -> char {
    (('0' as u8) + d) as char
}

/// AT-5. A number as kyubi writes it into generated text: decimal ASCII
/// digits, no sign, no separator and no leading zero. It is the same in
/// every locale.
pub closed spec fn spec_decimal(n: nat) -> Seq<char>
    decreases n,
{
    if n < 10 {
        seq![spec_digit(n)]
    } else {
        spec_decimal(n / 10).push(spec_digit(n % 10))
    }
}

/// The number a run of decimal digits stands for.
pub closed spec fn spec_numeral_value(digits: Seq<char>) -> nat
    decreases digits.len(),
{
    if digits.len() == 0 {
        0
    } else {
        10 * spec_numeral_value(digits.drop_last()) + ((digits.last() as u8) - ('0' as u8)) as nat
    }
}

/// AT-5. One answer's line of a poll's fallback: a line break, the answer's
/// number, a full stop, a space and the answer as the user wrote it.
pub closed spec fn spec_answer_line(number: nat, answer: Seq<char>) -> Seq<char> {
    seq!['\n'] + spec_decimal(number) + ". "@ + answer
}

/// AT-5. The lines of a poll's first `count` answers, numbered from 1.
pub closed spec fn spec_answer_lines(answers: Seq<Seq<char>>, count: nat) -> Seq<char>
    decreases count,
{
    if count == 0 || count > answers.len() {
        Seq::empty()
    } else {
        spec_answer_lines(answers, (count - 1) as nat) + spec_answer_line(count, answers[count - 1])
    }
}

/// What a generated text is made from: its kind, with the user's own text
/// where the kind has a place for it.
pub ghost enum GeneratedModel {
    /// The body of a voice message.
    VoiceMessage,
    /// The word a location's fallback starts with.
    Location,
    /// The body of a location shared without a description.
    LocationAttachment,
    /// The text of a new poll for clients that do not show polls.
    PollFallback {
        /// The question, as the user wrote it.
        question: Seq<char>,
        /// The answers, as the user wrote them, in the poll's order.
        answers: Seq<Seq<char>>,
    },
    /// The text of the event that ends a poll.
    PollEnd,
}

/// AT-5. The one table of generated text: each kind's fixed English
/// constant, and for a new poll the question followed by a numbered line
/// for each answer.
pub closed spec fn spec_generated(kind: GeneratedModel) -> Seq<char> {
    match kind {
        GeneratedModel::VoiceMessage => "Voice message"@,
        GeneratedModel::Location => "Location"@,
        GeneratedModel::LocationAttachment => "location attachment"@,
        GeneratedModel::PollFallback { question, answers } => question + spec_answer_lines(
            answers,
            answers.len(),
        ),
        GeneratedModel::PollEnd => "The poll has ended."@,
    }
}

/// The texts of a list of strings.
pub closed spec fn spec_texts(list: Seq<String>) -> Seq<Seq<char>> {
    Seq::new(list.len(), |i: int| list[i]@)
}

/// What a processed item is sent as: the first part of its neutral name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stem {
    /// An image: `image`.
    Image,
    /// A video: `video`.
    Video,
    /// An audio file: `audio`.
    Audio,
    /// A voice message kyubi recorded: `voice-message`.
    VoiceMessage,
    /// Any other file: `file`.
    File,
}

/// A sniffed MIME type on the fixed allow-list of types that give an
/// extension. A type that is not on it has no key.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MimeKey {
    /// `image/jpeg`: `jpg`.
    Jpeg,
    /// `image/png`: `png`.
    Png,
    /// `image/gif`: `gif`.
    Gif,
    /// `image/webp`: `webp`.
    Webp,
    /// `image/heic`: `heic`.
    Heic,
    /// `image/avif`: `avif`.
    Avif,
    /// `video/mp4`: `mp4`.
    Mp4,
    /// `video/webm`: `webm`.
    Webm,
    /// `video/quicktime`: `mov`.
    QuickTime,
    /// `audio/ogg`: `ogg`.
    Ogg,
    /// `audio/mpeg`: `mp3`.
    Mp3,
    /// `audio/mp4`: `m4a`.
    M4a,
    /// `audio/flac`: `flac`.
    Flac,
    /// `audio/wav`: `wav`.
    Wav,
    /// `application/pdf`: `pdf`.
    Pdf,
    /// `application/zip`: `zip`.
    Zip,
    /// `text/plain`: `txt`.
    Text,
    /// `image/svg+xml`: `svg`. Only a file of the user's own is called one
    /// (D1375); a received one is a text or has no key (AT-68).
    Svg,
}

/// The type of a processed item, sniffed from its bytes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Sniffed {
    /// What the item is sent as.
    pub stem: Stem,
    /// Its MIME type's entry on the allow-list, or `None` when it has none.
    pub mime: Option<MimeKey>,
}

/// The kind of a thing the independent re-parse found in a processed item.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FindingKind {
    /// A place: GPS coordinates.
    Location,
    /// The device: make, model, serial numbers.
    Device,
    /// A person: an owner, author, creator or editor.
    Person,
    /// A time or a timezone offset.
    Time,
    /// The software that wrote the file.
    Software,
    /// An embedded preview, which may show the image before a crop.
    Thumbnail,
    /// Other embedded data: a profile, text, comments, data after the end.
    Embedded,
    /// What a camera or an encoder may have written between the pictures of a
    /// video, which nothing here reads. Every video has it (D80, D855).
    Pictures,
    /// Something the parser could not classify.
    Unknown,
}

/// One thing the independent re-parse found in a processed item.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Finding {
    /// The finding's ID, which a confirmation names.
    pub id: u64,
    /// Its kind.
    pub kind: FindingKind,
}

/// What the independent re-parse of a processed item found.
pub struct Inventory {
    /// What it found, in its order.
    pub findings: Vec<Finding>,
    /// Whether the re-parse succeeded.
    pub parse_ok: bool,
}

impl View for Inventory {
    type V = InventoryModel;

    closed spec fn view(&self) -> InventoryModel {
        InventoryModel { findings: self.findings@, parse_ok: self.parse_ok }
    }
}

/// What to do with an item whose inventory is not clean
/// (`privacy.attachments.unstrippable`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Unstrippable {
    /// Ask the user to confirm each finding.
    Ask,
    /// Refuse the item.
    Refuse,
}

/// Where an upload goes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UploadDest {
    /// A message in a room, by the room's interned key.
    Room(u64),
    /// The account's profile avatar.
    ProfileAvatar,
    /// The avatar of a room or a space, by its interned key.
    RoomAvatar(u64),
    /// An image of the account's own image pack.
    UserImagePack,
    /// An image of a room's image pack, by the room's interned key.
    RoomImagePack(u64),
}

/// Which name an item is sent under (`privacy.attachments.filename_mode`,
/// and the choice of the review dialog for one send), from the safest to
/// the one that tells most (D583).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NameMode {
    /// The neutral name of its sniffed type.
    Neutral,
    /// Sixteen hexadecimal digits drawn at random for this upload.
    Random,
    /// The first sixteen hexadecimal digits of the SHA-256 of what is sent.
    Hash,
    /// Its original name.
    Original,
}

/// What there is to name an item from, whichever way is chosen. [`naming`]
/// takes from it what a [`NameMode`] needs, and gives no way where that is
/// absent, so a source the shell does not have is `None` and never a value
/// made up for it (AT-46).
#[derive(Clone, Copy)]
pub struct NameSources<'a> {
    /// Eight bytes from the operating system's randomness, drawn for this
    /// upload and used for no other. `None` when the system gave none.
    pub drawn: Option<[u8; 8]>,
    /// The whole SHA-256 of the bytes that are uploaded, after the
    /// processing step. For a file that is sent unchanged that is the hash
    /// of the file as the user gave it, which the review dialog says (Q871).
    /// `None` when it is not at hand.
    pub hash: Option<[u8; 32]>,
    /// The original name. For a re-encoded picture it is what
    /// [`kept_name`] made of it.
    pub original: &'a str,
}

/// How an item is to be named, with what that way needs and nothing else:
/// only [`Naming::Original`] holds the original name, so nothing made from
/// another way can hold a byte of it (AT-2). [`naming`] makes one.
#[derive(Clone, Copy)]
pub enum Naming<'a> {
    /// By its sniffed type alone.
    Neutral,
    /// By eight bytes drawn at random.
    Random([u8; 8]),
    /// By the first eight bytes of the SHA-256 of what is sent.
    Hash([u8; 8]),
    /// By its original name. An empty one counts as [`Naming::Neutral`].
    Original(&'a str),
}

impl View for Naming<'_> {
    type V = NamingModel;

    closed spec fn view(&self) -> NamingModel {
        match *self {
            Naming::Neutral => NamingModel::Neutral,
            Naming::Random(bytes) => NamingModel::Random(bytes@),
            Naming::Hash(bytes) => NamingModel::Hash(bytes@),
            Naming::Original(original) => NamingModel::Original(original@),
        }
    }
}

/// What is to be uploaded and how it is to be named.
#[derive(Clone, Copy)]
pub struct Upload<'a> {
    /// The account that uploads.
    pub acct: AcctId,
    /// Where the upload goes.
    pub dest: UploadDest,
    /// The handle `kyubi-media` gave the processed item.
    pub item: u64,
    /// The item's sniffed type.
    pub sniffed: Sniffed,
    /// The caption, if the user wrote one.
    pub caption: Option<&'a str>,
    /// How it is to be named, as [`naming`] gives it.
    pub naming: Naming<'a>,
}

impl View for Upload<'_> {
    type V = UploadModel;

    closed spec fn view(&self) -> UploadModel {
        UploadModel {
            acct: self.acct,
            dest: self.dest,
            item: self.item,
            sniffed: self.sniffed,
            caption: match self.caption {
                Some(text) => Some(text@),
                None => None,
            },
            naming: self.naming@,
        }
    }
}

/// Why an item gets no permit.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NotClean {
    /// What the item holds is not known: the independent re-parse failed,
    /// or (AT-30) the item is a video and the inventory lists nothing. No
    /// confirmation admits it.
    ParseFailed,
    /// The inventory holds a finding and the policy is to refuse.
    Refused,
    /// The user has not confirmed a finding: the first such one.
    Unconfirmed {
        /// The finding's ID.
        finding: u64,
    },
}

/// The permission to upload one processed item for an account. Its fields
/// are private and it cannot be copied: the only way to one is
/// [`attachment_permit`], and the upload path takes it by value (AT-7).
pub struct AttachmentPermit {
    /// The account that uploads.
    acct: AcctId,
    /// Where the upload goes.
    dest: UploadDest,
    /// The processed item.
    item: u64,
    /// The name the item is sent under.
    name: String,
    /// The event's `body`.
    body: String,
    /// The event's `filename`, when it has one.
    filename: Option<String>,
    /// The facts the permit was issued under. It is ghost state, erased
    /// from the built code; the underscore tells rustc the field is unread
    /// there on purpose.
    _issued: Ghost<IssueFacts>,
}

impl View for AttachmentPermit {
    type V = PermitModel;

    closed spec fn view(&self) -> PermitModel {
        PermitModel {
            acct: self.acct,
            dest: self.dest,
            item: self.item,
            name: self.name@,
            body: self.body@,
            filename: match self.filename {
                Some(name) => Some(name@),
                None => None,
            },
        }
    }
}

impl AttachmentPermit {
    /// The facts this permit was issued under.
    pub closed spec fn issued_under(self) -> IssueFacts {
        self._issued@
    }

    /// AT-7. The permit says what the rules gave for the facts it was
    /// issued under, and those facts allowed the upload.
    #[verifier::type_invariant]
    spec fn issued_for_a_clean_or_confirmed_item(self) -> bool {
        spec_permit_ok(self@, self._issued@)
    }

    /// The account that uploads.
    pub fn acct(&self) -> (acct: AcctId)
        ensures
            acct == self@.acct,
            spec_permit_ok(self@, self.issued_under()),
    {
        proof {
            use_type_invariant(self);
        }
        self.acct
    }

    /// Where the upload goes.
    pub fn dest(&self) -> (dest: UploadDest)
        ensures
            dest == self@.dest,
    {
        self.dest
    }

    /// The processed item whose bytes may be uploaded.
    pub fn item(&self) -> (item: u64)
        ensures
            item == self@.item,
    {
        self.item
    }

    /// The name the item is sent under. It is never empty (AT-4).
    pub fn name(&self) -> (name: &str)
        ensures
            name@ == self@.name,
            name@.len() > 0,
    {
        proof {
            use_type_invariant(self);
            lemma_at4_body_and_filename(
                self._issued@.upload.caption,
                self._issued@.upload.naming,
                self._issued@.upload.sniffed,
            );
        }
        self.name.as_str()
    }

    /// The event's `body`. It is never empty (AT-4).
    pub fn body(&self) -> (body: &str)
        ensures
            body@ == self@.body,
            body@.len() > 0,
    {
        proof {
            use_type_invariant(self);
            lemma_at4_body_and_filename(
                self._issued@.upload.caption,
                self._issued@.upload.naming,
                self._issued@.upload.sniffed,
            );
        }
        self.body.as_str()
    }

    /// The event's `filename`: the name the item is sent under when the
    /// event has a caption, and absent otherwise (AT-4).
    pub fn filename(&self) -> (filename: Option<&str>)
        ensures
            filename is Some <==> self@.filename is Some,
            filename matches Some(name) ==> self@.filename == Some(name@) && name@ == self@.name,
    {
        proof {
            use_type_invariant(self);
        }
        match &self.filename {
            Some(name) => Some(name.as_str()),
            None => None,
        }
    }
}

/// A text kyubi generates for other people to read.
#[derive(Clone, Copy)]
pub enum Generated<'a> {
    /// The body of a voice message kyubi recorded.
    VoiceMessage,
    /// The word a location's fallback text starts with.
    Location,
    /// The body of a location shared without a description.
    LocationAttachment,
    /// The text of a new poll for clients that do not show polls.
    PollFallback {
        /// The question.
        question: &'a str,
        /// The answers, in the poll's order.
        answers: &'a [String],
    },
    /// The text of the event that ends a poll.
    PollEnd,
}

impl View for Generated<'_> {
    type V = GeneratedModel;

    closed spec fn view(&self) -> GeneratedModel {
        match *self {
            Generated::VoiceMessage => GeneratedModel::VoiceMessage,
            Generated::Location => GeneratedModel::Location,
            Generated::LocationAttachment => GeneratedModel::LocationAttachment,
            Generated::PollFallback { question, answers } => GeneratedModel::PollFallback {
                question: question@,
                answers: spec_texts(answers@),
            },
            Generated::PollEnd => GeneratedModel::PollEnd,
        }
    }
}

/// The stem's text.
fn stem_text(stem: Stem) -> (text: &'static str)
    ensures
        text@ == spec_stem(stem),
{
    match stem {
        Stem::Image => "image",
        Stem::Video => "video",
        Stem::Audio => "audio",
        Stem::VoiceMessage => "voice-message",
        Stem::File => "file",
    }
}

/// The extension of a type on the allow-list.
fn extension(mime: MimeKey) -> (text: &'static str)
    ensures
        text@ == spec_extension(mime),
{
    match mime {
        MimeKey::Jpeg => "jpg",
        MimeKey::Png => "png",
        MimeKey::Gif => "gif",
        MimeKey::Webp => "webp",
        MimeKey::Heic => "heic",
        MimeKey::Avif => "avif",
        MimeKey::Mp4 => "mp4",
        MimeKey::Webm => "webm",
        MimeKey::QuickTime => "mov",
        MimeKey::Ogg => "ogg",
        MimeKey::Mp3 => "mp3",
        MimeKey::M4a => "m4a",
        MimeKey::Flac => "flac",
        MimeKey::Wav => "wav",
        MimeKey::Pdf => "pdf",
        MimeKey::Zip => "zip",
        MimeKey::Text => "txt",
        MimeKey::Svg => "svg",
    }
}

/// Gives the neutral outbound name of a processed item, from its sniffed
/// type alone.
///
/// - AT-1: the name is `file.bin`, or a stem, a full stop and an extension
///   of the allow-list: one of a finite set, in the alphabet `a` to `z`,
///   `0` to `9`, `.` and `-`.
/// - AT-2: the function takes no name, so no byte of the original name
///   reaches its answer.
/// - AT-3: a type with no entry on the allow-list gives `file.bin`.
/// - AT-8: no precondition, no panic.
pub fn neutral_name(sniffed: Sniffed) -> (name: String)
    ensures
        name@ == spec_neutral(sniffed),
        spec_name_language(name@),
        forall|k: int| 0 <= k < name@.len() ==> spec_name_char(#[trigger] name@[k]),
        1 <= name@.len() <= 18,
        sniffed.mime is None ==> name@ == "file.bin"@,
{
    proof {
        lemma_at1_names_are_few_and_plain(sniffed);
    }
    match sniffed.mime {
        Some(mime) => {
            let mut name = stem_text(sniffed.stem).to_owned();
            name.push('.');
            name.push_str(extension(mime));
            name
        },
        None => "file.bin".to_owned(),
    }
}

/// Gives the way an item is named, from the mode the user chose and what
/// there is to name it from. The review dialog asks it for each mode it
/// shows, and the account's actor for the permit.
///
/// - AT-45: `Neutral` takes nothing, `Random` the bytes that were drawn,
///   `Hash` the first eight bytes of the hash, in their order, and
///   `Original` the original name, and none takes anything of another.
/// - AT-46: `None` exactly when what the mode takes is absent: the drawn
///   bytes for `Random`, the hash for `Hash`. `Neutral` and `Original` always
///   have a way. The caller then sends nothing under that mode.
/// - AT-2: so the original name is in the answer for `Original` alone.
/// - AT-8: no precondition, no panic.
pub fn naming(mode: NameMode, sources: NameSources<'_>) -> (way: Option<Naming<'_>>)
    ensures
        spec_way_of(way) == spec_naming(
            mode,
            spec_bytes_of(sources.drawn),
            spec_bytes_of(sources.hash),
            sources.original@,
        ),
        way matches Some(chosen) ==> {
            &&& mode is Neutral <==> chosen is Neutral
            &&& mode is Random <==> chosen is Random
            &&& mode is Hash <==> chosen is Hash
            &&& mode is Original <==> chosen is Original
        },
        way matches Some(Naming::Random(bytes)) ==> {
            &&& sources.drawn is Some
            &&& bytes@ == sources.drawn->Some_0@
        },
        way matches Some(Naming::Hash(bytes)) ==> {
            &&& sources.hash is Some
            &&& forall|i: int| 0 <= i < 8 ==> #[trigger] bytes@[i] == sources.hash->Some_0@[i]
        },
        way matches Some(Naming::Original(original)) ==> original@ == sources.original@,
        way is None <==> (mode is Random && sources.drawn is None) || (mode is Hash
            && sources.hash is None),
{
    match mode {
        NameMode::Neutral => Some(Naming::Neutral),
        NameMode::Random => {
            let bytes = sources.drawn?;
            Some(Naming::Random(bytes))
        },
        NameMode::Hash => {
            let digest = sources.hash?;
            let first = [
                digest[0],
                digest[1],
                digest[2],
                digest[3],
                digest[4],
                digest[5],
                digest[6],
                digest[7],
            ];
            proof {
                assert(first@ =~= digest@.subrange(0, 8));
            }
            Some(Naming::Hash(first))
        },
        NameMode::Original => Some(Naming::Original(sources.original)),
    }
}

/// The small hexadecimal digit of a value below 16.
fn hex_digit(value: u8) -> (digit: char)
    requires
        value < 16,
    ensures
        digit == spec_hex_digit(value as int),
{
    match value {
        0 => '0',
        1 => '1',
        2 => '2',
        3 => '3',
        4 => '4',
        5 => '5',
        6 => '6',
        7 => '7',
        8 => '8',
        9 => '9',
        10 => 'a',
        11 => 'b',
        12 => 'c',
        13 => 'd',
        14 => 'e',
        _ => 'f',
    }
}

/// The name that writes eight bytes in hexadecimal.
fn hex_name(bytes: [u8; 8], mime: Option<MimeKey>) -> (name: String)
    ensures
        name@ == spec_hex_name(bytes@, mime),
{
    let mut name = String::new();
    let mut at: usize = 0;
    while at < 8
        invariant
            at <= 8,
            name@ == spec_hex(bytes@.take(at as int)),
        decreases 8 - at,
    {
        proof {
            lemma_hex_one_more(bytes@, at as int);
        }
        let byte = bytes[at];
        name.push(hex_digit(byte / 16));
        name.push(hex_digit(byte % 16));
        at += 1;
    }
    name.push('.');
    name.push_str(
        match mime {
            Some(mime) => extension(mime),
            None => "bin",
        },
    );
    name
}

/// Gives the name a processed item is sent under, for the way it is to be
/// named.
///
/// - AT-2: only [`Naming::Original`] holds the original name, so for every
///   other way no byte of it reaches the answer.
/// - AT-4: the neutral name for [`Naming::Neutral`], and the original name
///   for [`Naming::Original`], unless that is empty: then it is the neutral
///   name. The name is never empty.
/// - AT-42: for [`Naming::Random`] and [`Naming::Hash`], sixteen small
///   hexadecimal digits that write the eight bytes in their order, each
///   byte's high digit first, a full stop, and the extension of the sniffed
///   type, or `bin` when it has no entry on the allow-list.
/// - AT-8: no precondition, no panic.
pub fn outbound_name(naming: Naming<'_>, sniffed: Sniffed) -> (name: String)
    ensures
        name@ == spec_outbound_name(naming@, sniffed),
        name@.len() > 0,
        naming is Neutral ==> name@ == spec_neutral(sniffed),
        naming matches Naming::Random(bytes) ==> reads_back(name@, bytes@, sniffed.mime),
        naming matches Naming::Hash(bytes) ==> reads_back(name@, bytes@, sniffed.mime),
        naming matches Naming::Original(original) ==> {
            &&& original@.len() > 0 ==> name@ == original@
            &&& original@.len() == 0 ==> name@ == spec_neutral(sniffed)
        },
{
    match naming {
        Naming::Neutral => neutral_name(sniffed),
        Naming::Random(bytes) | Naming::Hash(bytes) => {
            proof {
                lemma_hex_name_reads_back(bytes@, sniffed.mime);
            }
            hex_name(bytes, sniffed.mime)
        },
        Naming::Original(original) => {
            if original.is_empty() {
                neutral_name(sniffed)
            } else {
                original.to_owned()
            }
        },
    }
}

/// Gives `body` and `filename` of the event that carries a processed item.
///
/// - AT-2: only [`Naming::Original`] holds the original name, so for every
///   other way no byte of it reaches the answer.
/// - AT-4: with a caption that is not empty, `body` is the caption and
///   `filename` is the name the item is sent under; without one, `body` is
///   that name and `filename` is absent. `body` is never empty.
/// - AT-8: no precondition, no panic.
pub fn body_and_filename(caption: Option<&str>, naming: Naming<'_>, sniffed: Sniffed) -> (answer: (
    String,
    Option<String>,
))
    ensures
        (answer.0@, spec_text_of(answer.1)) == spec_body_filename(
            spec_text_of_str(caption),
            spec_outbound_name(naming@, sniffed),
        ),
        naming is Neutral ==> (answer.0@, spec_text_of(answer.1)) == spec_body_filename(
            spec_text_of_str(caption),
            spec_neutral(sniffed),
        ),
        answer.0@.len() > 0,
{
    let name = outbound_name(naming, sniffed);
    match caption {
        Some(text) => {
            if text.is_empty() {
                (name, None)
            } else {
                (text.to_owned(), Some(name))
            }
        },
        None => (name, None),
    }
}

/// Whether a finding's ID is on the list of confirmed ones.
fn is_confirmed(confirmed: &[u64], id: u64) -> (found: bool)
    ensures
        found == spec_confirmed(confirmed@, id),
{
    let count = confirmed.len();
    let mut at: usize = 0;
    while at < count
        invariant
            count == confirmed@.len(),
            at <= count,
            forall|k: int| 0 <= k < at ==> confirmed@[k] != id,
        decreases count - at,
    {
        if confirmed[at] == id {
            return true;
        }
        at += 1;
    }
    false
}

/// AT-30. Whether an item is a video: sent as one, or of a video's type.
fn is_video(sniffed: Sniffed) -> (video: bool)
    ensures
        video == spec_video(sniffed),
{
    let typed = matches!(sniffed.mime, Some(MimeKey::Mp4 | MimeKey::Webm | MimeKey::QuickTime));
    matches!(sniffed.stem, Stem::Video) || typed
}

/// Decides whether a processed item may be uploaded, and under which name.
///
/// - AT-6: the answer is a permit exactly when the independent re-parse
///   succeeded and either it found nothing, or `policy` is `Ask` and every
///   finding is among `confirmed`, the findings the user confirmed for this
///   item. A failed re-parse gets none, whatever was confirmed, and a
///   finding of kind `Unknown` counts like any other. A refusal says why.
/// - AT-30 (D80, D840): a video gets a permit only when, besides, its
///   inventory holds at least one finding. So a video is uploaded only
///   under `Ask` and only after the user confirmed something, and a video
///   whose inventory lists nothing gets none, whatever `policy` and
///   `confirmed` are. An item is a video when its stem is `Video` or its
///   sniffed type is MP4, `WebM` or `QuickTime`. Every other item is judged
///   by AT-6 alone.
/// - AT-7: the permit names the upload's account, destination and item, and
///   the name, `body` and `filename` this function computed itself by AT-1
///   to AT-4 and AT-42 from the sniffed type, the caption and the way the
///   item is to be named.
/// - AT-8: no precondition, no panic.
///
/// # Errors
///
/// [`NotClean::ParseFailed`] when the re-parse failed, or when the item is
/// a video and the inventory lists nothing; [`NotClean::Refused`]
/// when it found something and `policy` is `Refuse`, and
/// [`NotClean::Unconfirmed`] with the first finding the user has not
/// confirmed when `policy` is `Ask`.
pub fn attachment_permit(
    upload: &Upload<'_>,
    inventory: &Inventory,
    confirmed: &[u64],
    policy: Unstrippable,
) -> (answer: Result<AttachmentPermit, NotClean>)
    ensures
// AT-6. Clean, or confirmed under `Ask`.

        answer is Ok <==> spec_permitted(upload@.sniffed, inventory@, confirmed@, policy),
        answer matches Err(reason) ==> spec_refusal(
            upload@.sniffed,
            inventory@,
            confirmed@,
            policy,
            reason,
        ),
        // AT-30 a second time, over the arguments themselves. A video that
        // gets a permit was asked about, held something to confirm, and the
        // user confirmed all of it, so at least one thing.
        (upload.sniffed.stem is Video || upload.sniffed.mime == Some(MimeKey::Mp4)
            || upload.sniffed.mime == Some(MimeKey::Webm) || upload.sniffed.mime == Some(
            MimeKey::QuickTime,
        )) && answer is Ok ==> {
            &&& policy is Ask
            &&& inventory.parse_ok
            &&& inventory.findings@.len() > 0
            &&& confirmed@.len() > 0
            &&& forall|i: int|
                0 <= i < inventory.findings@.len() ==> exists|k: int|
                    0 <= k < confirmed@.len() && #[trigger] confirmed@[k] == (
                    #[trigger] inventory.findings@[i]).id
        },
        // A video whose inventory lists nothing gets no permit, whatever the
        // policy and whatever was confirmed.
        (upload.sniffed.stem is Video || upload.sniffed.mime == Some(MimeKey::Mp4)
            || upload.sniffed.mime == Some(MimeKey::Webm) || upload.sniffed.mime == Some(
            MimeKey::QuickTime,
        )) && inventory.findings@.len() == 0 ==> answer matches Err(NotClean::ParseFailed),
        answer matches Err(NotClean::ParseFailed) <==> !inventory.parse_ok || ((
        upload.sniffed.stem is Video || upload.sniffed.mime == Some(MimeKey::Mp4)
            || upload.sniffed.mime == Some(MimeKey::Webm) || upload.sniffed.mime == Some(
            MimeKey::QuickTime,
        )) && inventory.findings@.len() == 0),
        // Every other item is judged as before (AT-6).
        !(upload.sniffed.stem is Video || upload.sniffed.mime == Some(MimeKey::Mp4)
            || upload.sniffed.mime == Some(MimeKey::Webm) || upload.sniffed.mime == Some(
            MimeKey::QuickTime,
        )) ==> (answer is Ok <==> spec_clean_or_confirmed(inventory@, confirmed@, policy)),
        // AT-7. The permit names what was asked for, under the rules' names.
        answer matches Ok(permit) ==> {
            &&& permit.issued_under() == (IssueFacts {
                upload: upload@,
                inventory: inventory@,
                confirmed: confirmed@,
                policy,
            })
            &&& spec_permit_ok(permit@, permit.issued_under())
            &&& permit@.acct == upload@.acct
            &&& permit@.dest == upload@.dest
            &&& permit@.item == upload@.item
            &&& permit@.name == spec_outbound_name(upload@.naming, upload@.sniffed)
            &&& (permit@.body, permit@.filename) == spec_body_filename(
                upload@.caption,
                permit@.name,
            )
        },
{
    if !inventory.parse_ok {
        return Err(NotClean::ParseFailed);
    }
    let count = inventory.findings.len();
    if count == 0 && is_video(upload.sniffed) {
        return Err(NotClean::ParseFailed);
    }
    if count > 0 {
        match policy {
            Unstrippable::Refuse => {
                return Err(NotClean::Refused);
            },
            Unstrippable::Ask => {
                let mut at: usize = 0;
                while at < count
                    invariant
                        inventory.parse_ok,
                        policy is Ask,
                        count == inventory.findings@.len(),
                        at <= count,
                        forall|j: int|
                            0 <= j < at ==> spec_confirmed(
                                confirmed@,
                                (#[trigger] inventory.findings@[j]).id,
                            ),
                    decreases count - at,
                {
                    let finding = inventory.findings.as_slice()[at].id;
                    if !is_confirmed(confirmed, finding) {
                        assert(inventory@.findings[at as int].id == finding);
                        return Err(NotClean::Unconfirmed { finding });
                    }
                    at += 1;
                }
            },
        }
    }
    proof {
        // Under `Ask`, the first finding is confirmed, so something is.
        if count > 0 {
            assert(spec_confirmed(confirmed@, inventory.findings@[0].id));
        }
    }
    let (body, filename) = body_and_filename(upload.caption, upload.naming, upload.sniffed);
    let name = outbound_name(upload.naming, upload.sniffed);
    let ghost issued = IssueFacts {
        upload: upload@,
        inventory: inventory@,
        confirmed: confirmed@,
        policy,
    };
    Ok(
        AttachmentPermit {
            acct: upload.acct,
            dest: upload.dest,
            item: upload.item,
            name,
            body,
            filename,
            _issued: Ghost(issued),
        },
    )
}

/// Appends a number in decimal.
fn push_decimal(out: &mut String, n: usize)
    ensures
        final(out)@ == old(out)@ + spec_decimal(n as nat),
    decreases n,
{
    if n >= 10 {
        push_decimal(out, n / 10);
    }
    let digit = match n % 10 {
        0 => '0',
        1 => '1',
        2 => '2',
        3 => '3',
        4 => '4',
        5 => '5',
        6 => '6',
        7 => '7',
        8 => '8',
        _ => '9',
    };
    out.push(digit);
}

/// Writes a text that kyubi generates for other people to read.
///
/// - AT-5: the text is the kind's entry of the one table,
///   `spec_generated`: a fixed English constant, or for a new poll the
///   question, then for each answer a line break, its number from 1 in
///   decimal digits, a full stop, a space and the answer. Nothing else is
///   written, and the function has no locale to read.
/// - AT-8: the function has no precondition, never panics and depends only
///   on its argument.
pub fn generated_text(kind: Generated<'_>) -> (text: String)
    ensures
        text@ == spec_generated(kind@),
{
    match kind {
        Generated::VoiceMessage => "Voice message".to_owned(),
        Generated::Location => "Location".to_owned(),
        Generated::LocationAttachment => "location attachment".to_owned(),
        Generated::PollEnd => "The poll has ended.".to_owned(),
        Generated::PollFallback { question, answers } => {
            let mut out = question.to_owned();
            let count = answers.len();
            let mut at: usize = 0;
            while at < count
                invariant
                    count == answers@.len(),
                    at <= count,
                    out@ == question@ + spec_answer_lines(spec_texts(answers@), at as nat),
                decreases count - at,
            {
                out.push('\n');
                push_decimal(&mut out, at + 1);
                out.push_str(". ");
                out.push_str(answers[at].as_str());
                at += 1;
            }
            out
        },
    }
}

/// AT-1, AT-3. Every neutral name is one of the finite set, is written in
/// the alphabet `a` to `z`, `0` to `9`, `.` and `-`, has between 1 and 18
/// characters, and is `file.bin` when the sniffed type has no entry on the
/// allow-list.
pub proof fn lemma_at1_names_are_few_and_plain(sniffed: Sniffed)
    ensures
        spec_name_language(spec_neutral(sniffed)),
        forall|k: int|
            0 <= k < spec_neutral(sniffed).len() ==> spec_name_char(
                #[trigger] spec_neutral(sniffed)[k],
            ),
        1 <= spec_neutral(sniffed).len() <= 18,
        sniffed.mime is None ==> spec_neutral(sniffed) == "file.bin"@,
{
    reveal_strlit("file.bin");
    match sniffed.mime {
        Some(mime) => {
            lemma_stem_is_plain(sniffed.stem);
            lemma_extension_is_plain(mime);
        },
        None => {},
    }
}

/// Every stem is written in the names' alphabet and has 4 to 13
/// characters.
proof fn lemma_stem_is_plain(stem: Stem)
    ensures
        4 <= spec_stem(stem).len() <= 13,
        forall|k: int|
            0 <= k < spec_stem(stem).len() ==> spec_name_char(#[trigger] spec_stem(stem)[k]),
{
    reveal_strlit("image");
    reveal_strlit("video");
    reveal_strlit("audio");
    reveal_strlit("voice-message");
    reveal_strlit("file");
}

/// Every extension of the allow-list is written in the names' alphabet and
/// has 3 or 4 characters.
proof fn lemma_extension_is_plain(mime: MimeKey)
    ensures
        3 <= spec_extension(mime).len() <= 4,
        forall|k: int|
            0 <= k < spec_extension(mime).len() ==> spec_name_char(
                #[trigger] spec_extension(mime)[k],
            ),
{
    reveal_strlit("jpg");
    reveal_strlit("png");
    reveal_strlit("gif");
    reveal_strlit("webp");
    reveal_strlit("heic");
    reveal_strlit("avif");
    reveal_strlit("mp4");
    reveal_strlit("webm");
    reveal_strlit("mov");
    reveal_strlit("ogg");
    reveal_strlit("mp3");
    reveal_strlit("m4a");
    reveal_strlit("flac");
    reveal_strlit("wav");
    reveal_strlit("pdf");
    reveal_strlit("zip");
    reveal_strlit("txt");
    reveal_strlit("svg");
}

/// AT-1. The extension of each sniffed type, character by character, as the
/// table of privacy-and-security.md (File names, bodies and generated text)
/// gives it; and its first examples of whole names, `image.jpg`, `video.mp4`
/// and `voice-message.ogg`.
pub proof fn lemma_at1_the_extension_of_each_type()
    ensures
        spec_extension(MimeKey::Jpeg) == seq!['j', 'p', 'g'],
        spec_extension(MimeKey::Png) == seq!['p', 'n', 'g'],
        spec_extension(MimeKey::Gif) == seq!['g', 'i', 'f'],
        spec_extension(MimeKey::Webp) == seq!['w', 'e', 'b', 'p'],
        spec_extension(MimeKey::Heic) == seq!['h', 'e', 'i', 'c'],
        spec_extension(MimeKey::Avif) == seq!['a', 'v', 'i', 'f'],
        spec_extension(MimeKey::Mp4) == seq!['m', 'p', '4'],
        spec_extension(MimeKey::Webm) == seq!['w', 'e', 'b', 'm'],
        spec_extension(MimeKey::QuickTime) == seq!['m', 'o', 'v'],
        spec_extension(MimeKey::Ogg) == seq!['o', 'g', 'g'],
        spec_extension(MimeKey::Mp3) == seq!['m', 'p', '3'],
        spec_extension(MimeKey::M4a) == seq!['m', '4', 'a'],
        spec_extension(MimeKey::Flac) == seq!['f', 'l', 'a', 'c'],
        spec_extension(MimeKey::Wav) == seq!['w', 'a', 'v'],
        spec_extension(MimeKey::Pdf) == seq!['p', 'd', 'f'],
        spec_extension(MimeKey::Zip) == seq!['z', 'i', 'p'],
        spec_extension(MimeKey::Text) == seq!['t', 'x', 't'],
        spec_extension(MimeKey::Svg) == seq!['s', 'v', 'g'],
        spec_neutral(Sniffed { stem: Stem::Image, mime: Some(MimeKey::Jpeg) }) == "image.jpg"@,
        spec_neutral(Sniffed { stem: Stem::Video, mime: Some(MimeKey::Mp4) }) == "video.mp4"@,
        spec_neutral(Sniffed { stem: Stem::VoiceMessage, mime: Some(MimeKey::Ogg) })
            == "voice-message.ogg"@,
        spec_neutral(Sniffed { stem: Stem::Audio, mime: Some(MimeKey::Ogg) }) == "audio.ogg"@,
        spec_neutral(Sniffed { stem: Stem::File, mime: Some(MimeKey::Pdf) }) == "file.pdf"@,
        spec_neutral(Sniffed { stem: Stem::Image, mime: Some(MimeKey::Svg) }) == "image.svg"@,
        spec_neutral(Sniffed { stem: Stem::File, mime: Some(MimeKey::Svg) }) == "file.svg"@,
{
    reveal_strlit("jpg");
    reveal_strlit("png");
    reveal_strlit("gif");
    reveal_strlit("webp");
    reveal_strlit("heic");
    reveal_strlit("avif");
    reveal_strlit("mp4");
    reveal_strlit("webm");
    reveal_strlit("mov");
    reveal_strlit("ogg");
    reveal_strlit("mp3");
    reveal_strlit("m4a");
    reveal_strlit("flac");
    reveal_strlit("wav");
    reveal_strlit("pdf");
    reveal_strlit("zip");
    reveal_strlit("txt");
    reveal_strlit("svg");
    reveal_strlit("image");
    reveal_strlit("video");
    reveal_strlit("audio");
    reveal_strlit("voice-message");
    reveal_strlit("file");
    reveal_strlit("image.jpg");
    reveal_strlit("video.mp4");
    reveal_strlit("voice-message.ogg");
    reveal_strlit("audio.ogg");
    reveal_strlit("file.pdf");
    reveal_strlit("image.svg");
    reveal_strlit("file.svg");
}

/// AT-4. The name, `body` and `filename` of an upload.
pub proof fn lemma_at4_body_and_filename(
    caption: Option<Seq<char>>,
    naming: NamingModel,
    sniffed: Sniffed,
)
    ensures
        ({
            let name = spec_outbound_name(naming, sniffed);
            let (body, filename) = spec_body_filename(caption, name);
            &&& name.len() > 0
            &&& naming is Neutral ==> name == spec_neutral(sniffed)
            &&& naming matches NamingModel::Original(original) ==> (if original.len() > 0 {
                name == original
            } else {
                name == spec_neutral(sniffed)
            })
            &&& body.len() > 0
            &&& (caption is Some && caption->Some_0.len() > 0) ==> body == caption->Some_0
                && filename == Some(name)
            &&& !(caption is Some && caption->Some_0.len() > 0) ==> body == name && filename is None
            &&& filename matches Some(sent) ==> sent == name
        }),
{
    lemma_at1_names_are_few_and_plain(sniffed);
}

/// AT-1. A neutral name's bytes are its characters: every byte of its
/// UTF-8 text is in `a` to `z`, `0` to `9`, `.` or `-`, one byte a
/// character.
pub proof fn lemma_at1_bytes_are_the_characters(sniffed: Sniffed)
    ensures
        vstd::utf8::encode_utf8(spec_neutral(sniffed)).len() == spec_neutral(sniffed).len(),
        forall|k: int|
            0 <= k < spec_neutral(sniffed).len() ==> (#[trigger] vstd::utf8::encode_utf8(
                spec_neutral(sniffed),
            )[k]) == spec_neutral(sniffed)[k] as u8 && spec_name_char(spec_neutral(sniffed)[k]),
{
    lemma_at1_names_are_few_and_plain(sniffed);
    let name = spec_neutral(sniffed);
    assert(vstd::utf8::is_ascii_chars(name)) by {
        assert forall|k: int| 0 <= k < name.len() implies '\0' <= #[trigger] name[k]
            <= '\u{7f}' by {
            assert(spec_name_char(name[k]));
        }
    }
    vstd::utf8::is_ascii_chars_encode_utf8(name);
}

/// AT-2. The original name never leaks: unless the user chose the original
/// name, whether there is a name, the name an item is sent under, and the `body` and `filename` made
/// from it, are the same for every original name.
pub proof fn lemma_at2_original_name_never_leaks(
    caption: Option<Seq<char>>,
    mode: NameMode,
    drawn: Option<Seq<u8>>,
    hash: Option<Seq<u8>>,
    sniffed: Sniffed,
    original: Seq<char>,
    other: Seq<char>,
)
    ensures
        !(mode is Original) ==> {
            let one = spec_name_from(mode, drawn, hash, original, sniffed);
            let two = spec_name_from(mode, drawn, hash, other, sniffed);
            &&& one == two
            &&& one is Some ==> spec_body_filename(caption, one->Some_0) == spec_body_filename(
                caption,
                two->Some_0,
            )
        },
{
}

/// The digits of one more byte: its high one, then its low one.
proof fn lemma_hex_one_more(bytes: Seq<u8>, at: int)
    requires
        0 <= at < bytes.len(),
    ensures
        spec_hex(bytes.take(at + 1)) == spec_hex(bytes.take(at)).push(
            spec_hex_digit(bytes[at] as int / 16),
        ).push(spec_hex_digit(bytes[at] as int % 16)),
{
}

/// A digit reads back as its value, and is in the neutral names' alphabet.
proof fn lemma_hex_digit_reads_back(value: int)
    requires
        0 <= value < 16,
    ensures
        small_hex_value(spec_hex_digit(value)) == value,
        spec_name_char(spec_hex_digit(value)),
{
}

/// The name that writes eight bytes reads back as them, has 20 or 21
/// characters, and is written in the alphabet of neutral names.
proof fn lemma_hex_name_reads_back(bytes: Seq<u8>, mime: Option<MimeKey>)
    requires
        bytes.len() == 8,
    ensures
        reads_back(spec_hex_name(bytes, mime), bytes, mime),
        20 <= spec_hex_name(bytes, mime).len() <= 21,
        forall|k: int|
            0 <= k < spec_hex_name(bytes, mime).len() ==> spec_name_char(
                #[trigger] spec_hex_name(bytes, mime)[k],
            ),
{
    let name = spec_hex_name(bytes, mime);
    let ending = spec_ending(mime);
    lemma_ending_is_plain(mime);
    assert forall|i: int| 0 <= i < 8 implies {
        &&& (#[trigger] bytes[i]) as int == 16 * small_hex_value(name[2 * i]) + small_hex_value(
            name[2 * i + 1],
        )
        &&& small_hex_value(name[2 * i]) >= 0 && spec_name_char(name[2 * i])
        &&& small_hex_value(name[2 * i + 1]) >= 0 && spec_name_char(name[2 * i + 1])
    } by {
        let byte = bytes[i] as int;
        lemma_hex_digit_reads_back(byte / 16);
        lemma_hex_digit_reads_back(byte % 16);
    }
    assert forall|k: int| 0 <= k < 16 implies small_hex_value(#[trigger] name[k]) >= 0
        && spec_name_char(name[k]) by {
        assert(k == 2 * (k / 2) || k == 2 * (k / 2) + 1);
    }
    assert(name.subrange(17, name.len() as int) =~= ending);
}

/// What stands after the full stop of a name of digits.
spec fn spec_ending(mime: Option<MimeKey>) -> Seq<char> {
    match mime {
        Some(mime) => spec_extension(mime),
        None => "bin"@,
    }
}

/// The ending of a name of digits is 3 or 4 characters of the neutral
/// names' alphabet, and the full stop before it is one too.
proof fn lemma_ending_is_plain(mime: Option<MimeKey>)
    ensures
        3 <= spec_ending(mime).len() <= 4,
        forall|k: int|
            0 <= k < spec_ending(mime).len() ==> spec_name_char(#[trigger] spec_ending(mime)[k]),
        "bin"@ == seq!['b', 'i', 'n'],
        spec_name_char('.'),
{
    reveal_strlit("bin");
    if let Some(mime) = mime {
        lemma_extension_is_plain(mime);
    }
}

/// AT-42. A name of hexadecimal digits reads back as the bytes it was made
/// from and the item's type, has 20 or 21 characters, and is written in the
/// alphabet of neutral names.
pub proof fn lemma_at42_a_name_of_digits(bytes: Seq<u8>, sniffed: Sniffed)
    requires
        bytes.len() == 8,
    ensures
        ({
            let name = spec_outbound_name(NamingModel::Random(bytes), sniffed);
            &&& reads_back(name, bytes, sniffed.mime)
            &&& 20 <= name.len() <= 21
            &&& forall|k: int| 0 <= k < name.len() ==> spec_name_char(#[trigger] name[k])
        }),
{
    lemma_hex_name_reads_back(bytes, sniffed.mime);
}

/// The name whose digits are every digit once and in order.
proof fn lemma_name_of_every_digit()
    ensures
        spec_hex_name(seq![0x01u8, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef], Some(MimeKey::Jpeg))
            == "0123456789abcdef.jpg"@,
{
    hide(spec_hex);
    assert(spec_hex(seq![0x01u8, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef]) == seq![
        '0',
        '1',
        '2',
        '3',
        '4',
        '5',
        '6',
        '7',
        '8',
        '9',
        'a',
        'b',
        'c',
        'd',
        'e',
        'f',
    ]) by (compute_only);
    reveal_strlit("jpg");
    reveal_strlit("0123456789abcdef.jpg");
}

/// The name of the first eight bytes of the SHA-256 of no bytes.
proof fn lemma_name_of_the_empty_digest()
    ensures
        spec_hex_name(seq![0xe3u8, 0xb0, 0xc4, 0x42, 0x98, 0xfc, 0x1c, 0x14], Some(MimeKey::Text))
            == "e3b0c44298fc1c14.txt"@,
{
    hide(spec_hex);
    assert(spec_hex(seq![0xe3u8, 0xb0, 0xc4, 0x42, 0x98, 0xfc, 0x1c, 0x14]) == seq![
        'e',
        '3',
        'b',
        '0',
        'c',
        '4',
        '4',
        '2',
        '9',
        '8',
        'f',
        'c',
        '1',
        'c',
        '1',
        '4',
    ]) by (compute_only);
    reveal_strlit("txt");
    reveal_strlit("e3b0c44298fc1c14.txt");
}

/// The name of the first eight bytes of the SHA-256 of `abc`.
proof fn lemma_name_of_the_digest_of_abc()
    ensures
        spec_hex_name(seq![0xbau8, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea], None)
            == "ba7816bf8f01cfea.bin"@,
{
    hide(spec_hex);
    assert(spec_hex(seq![0xbau8, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea]) == seq![
        'b',
        'a',
        '7',
        '8',
        '1',
        '6',
        'b',
        'f',
        '8',
        'f',
        '0',
        '1',
        'c',
        'f',
        'e',
        'a',
    ]) by (compute_only);
    reveal_strlit("bin");
    reveal_strlit("ba7816bf8f01cfea.bin");
}

/// The name of bytes whose digits begin with zeros.
proof fn lemma_name_that_begins_with_zeros()
    ensures
        spec_hex_name(seq![0x00u8, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0a], Some(MimeKey::Ogg))
            == "000000000000000a.ogg"@,
{
    hide(spec_hex);
    assert(spec_hex(seq![0x00u8, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0a]) == seq![
        '0',
        '0',
        '0',
        '0',
        '0',
        '0',
        '0',
        '0',
        '0',
        '0',
        '0',
        '0',
        '0',
        '0',
        '0',
        'a',
    ]) by (compute_only);
    reveal_strlit("ogg");
    reveal_strlit("000000000000000a.ogg");
}

/// The first eight bytes of a sequence, from its bytes one by one.
proof fn lemma_first_eight(first: Seq<u8>)
    requires
        first.len() == 8,
    ensures
        forall|digest: Seq<u8>|
            digest.len() == 32 && (forall|i: int| 0 <= i < 8 ==> digest[i] == first[i])
                ==> #[trigger] digest.subrange(0, 8) == first,
{
}

/// AT-42. Names in values: every digit once and in order, for a photo; the
/// whole SHA-256 of no bytes at all and of `abc` (the hash's own published
/// examples), of which the name has the first sixteen digits, for a text and
/// for a type without an entry; and bytes whose digits begin with zeros, for
/// a voice message.
pub proof fn lemma_at42_names_in_values()
    ensures
        spec_outbound_name(
            NamingModel::Random(seq![0x01u8, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef]),
            Sniffed { stem: Stem::Image, mime: Some(MimeKey::Jpeg) },
        ) == "0123456789abcdef.jpg"@,
        spec_name_from(
            NameMode::Hash,
            None,
            Some(
                seq![
                    0xe3u8,
                    0xb0,
                    0xc4,
                    0x42,
                    0x98,
                    0xfc,
                    0x1c,
                    0x14,
                    0x9a,
                    0xfb,
                    0xf4,
                    0xc8,
                    0x99,
                    0x6f,
                    0xb9,
                    0x24,
                    0x27,
                    0xae,
                    0x41,
                    0xe4,
                    0x64,
                    0x9b,
                    0x93,
                    0x4c,
                    0xa4,
                    0x95,
                    0x99,
                    0x1b,
                    0x78,
                    0x52,
                    0xb8,
                    0x55,
                ],
            ),
            "notes"@,
            Sniffed { stem: Stem::File, mime: Some(MimeKey::Text) },
        ) == Some("e3b0c44298fc1c14.txt"@),
        spec_name_from(
            NameMode::Hash,
            None,
            Some(
                seq![
                    0xbau8,
                    0x78,
                    0x16,
                    0xbf,
                    0x8f,
                    0x01,
                    0xcf,
                    0xea,
                    0x41,
                    0x41,
                    0x40,
                    0xde,
                    0x5d,
                    0xae,
                    0x22,
                    0x23,
                    0xb0,
                    0x03,
                    0x61,
                    0xa3,
                    0x96,
                    0x17,
                    0x7a,
                    0x9c,
                    0xb4,
                    0x10,
                    0xff,
                    0x61,
                    0xf2,
                    0x00,
                    0x15,
                    0xad,
                ],
            ),
            "notes"@,
            Sniffed { stem: Stem::File, mime: None },
        ) == Some("ba7816bf8f01cfea.bin"@),
        spec_outbound_name(
            NamingModel::Random(seq![0x00u8, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0a]),
            Sniffed { stem: Stem::VoiceMessage, mime: Some(MimeKey::Ogg) },
        ) == "000000000000000a.ogg"@,
{
    hide(spec_hex_name);
    lemma_name_of_every_digit();
    lemma_name_of_the_empty_digest();
    lemma_name_of_the_digest_of_abc();
    lemma_name_that_begins_with_zeros();
    lemma_first_eight(seq![0xe3u8, 0xb0, 0xc4, 0x42, 0x98, 0xfc, 0x1c, 0x14]);
    lemma_first_eight(seq![0xbau8, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea]);
}

/// A name reads back as one sequence of eight bytes only.
proof fn lemma_reads_back_one_way(
    name: Seq<char>,
    bytes: Seq<u8>,
    mime: Option<MimeKey>,
    others: Seq<u8>,
    other: Option<MimeKey>,
)
    requires
        bytes.len() == 8,
        others.len() == 8,
        reads_back(name, bytes, mime),
        reads_back(name, others, other),
    ensures
        bytes == others,
{
}

/// AT-43. Different bytes give different names, whatever the two items'
/// types are.
pub proof fn lemma_at43_different_bytes_different_names(
    bytes: Seq<u8>,
    others: Seq<u8>,
    sniffed: Sniffed,
    other: Sniffed,
)
    requires
        bytes.len() == 8,
        others.len() == 8,
        bytes != others,
    ensures
        spec_outbound_name(NamingModel::Random(bytes), sniffed) != spec_outbound_name(
            NamingModel::Random(others),
            other,
        ),
        spec_outbound_name(NamingModel::Hash(bytes), sniffed) != spec_outbound_name(
            NamingModel::Hash(others),
            other,
        ),
{
    lemma_hex_name_reads_back(bytes, sniffed.mime);
    lemma_hex_name_reads_back(others, other.mime);
    let name = spec_hex_name(bytes, sniffed.mime);
    if name == spec_hex_name(others, other.mime) {
        lemma_reads_back_one_way(name, bytes, sniffed.mime, others, other.mime);
    }
}

/// AT-44. A name does not say which way was chosen: the same eight bytes
/// give the same name whether they were drawn or are those of a hash.
pub proof fn lemma_at44_drawn_and_hashed_look_alike(bytes: Seq<u8>, sniffed: Sniffed)
    ensures
        spec_outbound_name(NamingModel::Random(bytes), sniffed) == spec_outbound_name(
            NamingModel::Hash(bytes),
            sniffed,
        ),
{
}

/// AT-45. Each way reads its own source and no other: over two sets of
/// sources, the neutral names are the same, the random ones are the same
/// exactly when the same bytes were drawn, the hashed ones exactly when the
/// digests begin alike, in their first eight bytes, and the original ones
/// exactly when the original names, neither of them empty, are the same.
pub proof fn lemma_at45_each_way_reads_its_own(
    mode: NameMode,
    sniffed: Sniffed,
    drawn: Seq<u8>,
    hash: Seq<u8>,
    original: Seq<char>,
    other_drawn: Seq<u8>,
    other_hash: Seq<u8>,
    other_original: Seq<char>,
)
    requires
        drawn.len() == 8,
        hash.len() == 32,
        other_drawn.len() == 8,
        other_hash.len() == 32,
    ensures
        ({
            let one = spec_name_from(mode, Some(drawn), Some(hash), original, sniffed);
            let two = spec_name_from(
                mode,
                Some(other_drawn),
                Some(other_hash),
                other_original,
                sniffed,
            );
            &&& one is Some && two is Some
            &&& mode is Neutral ==> one == two
            &&& mode is Random ==> (one == two <==> drawn == other_drawn)
            &&& mode is Hash ==> (one == two <==> forall|i: int|
                0 <= i < 8 ==> #[trigger] hash[i] == other_hash[i])
            &&& mode is Original && original.len() > 0 && other_original.len() > 0 ==> (one == two
                <==> original == other_original)
        }),
{
    let first = hash.subrange(0, 8);
    let other_first = other_hash.subrange(0, 8);
    if drawn != other_drawn {
        lemma_at43_different_bytes_different_names(drawn, other_drawn, sniffed, sniffed);
    }
    if first != other_first {
        lemma_at43_different_bytes_different_names(first, other_first, sniffed, sniffed);
    } else {
        assert forall|i: int| 0 <= i < 8 implies #[trigger] hash[i] == other_hash[i] by {
            assert(hash[i] == first[i]);
        }
    }
    if forall|i: int| 0 <= i < 8 ==> #[trigger] hash[i] == other_hash[i] {
        assert(first =~= other_first);
    }
}

/// AT-46. No bytes, no name, and nothing made up. With nothing drawn there
/// is no random name, also where the hash is at hand, and without the hash
/// no hashed one, also where bytes were drawn. The neutral and the original
/// name are there with neither. A source that a way does not take changes
/// nothing by being absent.
pub proof fn lemma_at46_no_bytes_no_name(
    drawn: Option<Seq<u8>>,
    hash: Option<Seq<u8>>,
    original: Seq<char>,
    sniffed: Sniffed,
)
    ensures
        spec_name_from(NameMode::Random, None, hash, original, sniffed) is None,
        spec_name_from(NameMode::Hash, drawn, None, original, sniffed) is None,
        spec_name_from(NameMode::Neutral, None, None, original, sniffed) == Some(
            spec_neutral(sniffed),
        ),
        original.len() > 0 ==> spec_name_from(NameMode::Original, None, None, original, sniffed)
            == Some(original),
        original.len() == 0 ==> spec_name_from(NameMode::Original, None, None, original, sniffed)
            == Some(spec_neutral(sniffed)),
        drawn is Some ==> spec_name_from(NameMode::Random, drawn, None, original, sniffed) is Some,
        hash is Some ==> spec_name_from(NameMode::Hash, None, hash, original, sniffed) is Some,
        spec_name_from(NameMode::Neutral, drawn, hash, original, sniffed) == spec_name_from(
            NameMode::Neutral,
            None,
            None,
            original,
            sniffed,
        ),
        spec_name_from(NameMode::Random, drawn, hash, original, sniffed) == spec_name_from(
            NameMode::Random,
            drawn,
            None,
            original,
            sniffed,
        ),
        spec_name_from(NameMode::Hash, drawn, hash, original, sniffed) == spec_name_from(
            NameMode::Hash,
            None,
            hash,
            original,
            sniffed,
        ),
        spec_name_from(NameMode::Original, drawn, hash, original, sniffed) == spec_name_from(
            NameMode::Original,
            None,
            None,
            original,
            sniffed,
        ),
{
}

/// AT-6. When an item may be uploaded. A failed re-parse never may. A
/// clean inventory may under either policy. Under `Refuse` only a clean
/// one may. An inventory with findings may only under `Ask`, and then only
/// when every finding is confirmed: one unconfirmed finding, of any kind,
/// `Unknown` included, is enough to refuse it.
pub proof fn lemma_at6_clean_or_confirmed(
    inventory: InventoryModel,
    confirmed: Seq<u64>,
    policy: Unstrippable,
)
    ensures
        !inventory.parse_ok ==> !spec_clean_or_confirmed(inventory, confirmed, policy),
        inventory.parse_ok && inventory.findings.len() == 0 ==> spec_clean_or_confirmed(
            inventory,
            confirmed,
            policy,
        ),
        policy is Refuse ==> (spec_clean_or_confirmed(inventory, confirmed, policy)
            <==> inventory.parse_ok && inventory.findings.len() == 0),
        spec_clean_or_confirmed(inventory, confirmed, policy) && inventory.findings.len() > 0
            ==> policy is Ask,
        forall|i: int|
            0 <= i < inventory.findings.len() && !spec_confirmed(
                confirmed,
                (#[trigger] inventory.findings[i]).id,
            ) ==> !spec_clean_or_confirmed(inventory, confirmed, policy),
        forall|id: u64|
            spec_confirmed(confirmed, id) <==> exists|k: int|
                0 <= k < confirmed.len() && #[trigger] confirmed[k] == id,
{
}

/// AT-6, as it stands since AT-30. A refusal's reason is true of the
/// item, and an item with a reason to refuse it may not be uploaded.
/// `ParseFailed` is the reason of a failed re-parse and of a video whose
/// inventory lists nothing; for an item that is no video it is the failed
/// re-parse alone, as before.
pub proof fn lemma_at6_a_refused_item_is_not_clean(
    sniffed: Sniffed,
    inventory: InventoryModel,
    confirmed: Seq<u64>,
    policy: Unstrippable,
    reason: NotClean,
)
    ensures
        spec_refusal(sniffed, inventory, confirmed, policy, reason) ==> !spec_permitted(
            sniffed,
            inventory,
            confirmed,
            policy,
        ),
        spec_refusal(sniffed, inventory, confirmed, policy, NotClean::ParseFailed)
            <==> !inventory.parse_ok || ((sniffed.stem is Video || sniffed.mime == Some(
            MimeKey::Mp4,
        ) || sniffed.mime == Some(MimeKey::Webm) || sniffed.mime == Some(MimeKey::QuickTime))
            && inventory.findings.len() == 0),
        spec_refusal(sniffed, inventory, confirmed, policy, NotClean::Refused)
            <==> inventory.parse_ok && inventory.findings.len() > 0 && policy is Refuse,
        // An item that may not be uploaded has a reason.
        !spec_permitted(sniffed, inventory, confirmed, policy) ==> exists|why: NotClean| #[trigger]
            spec_refusal(sniffed, inventory, confirmed, policy, why),
{
    if !spec_permitted(sniffed, inventory, confirmed, policy) {
        if !inventory.parse_ok || (spec_video(sniffed) && inventory.findings.len() == 0) {
            assert(spec_refusal(sniffed, inventory, confirmed, policy, NotClean::ParseFailed));
        } else if policy is Refuse {
            assert(spec_refusal(sniffed, inventory, confirmed, policy, NotClean::Refused));
        } else {
            let i = lemma_first_unconfirmed(
                inventory.findings,
                confirmed,
                inventory.findings.len() as int,
            );
            let finding = inventory.findings[i].id;
            assert(spec_refusal(
                sniffed,
                inventory,
                confirmed,
                policy,
                NotClean::Unconfirmed { finding },
            ));
        }
    }
}

/// The first of the first `n` findings that is not confirmed, when one of
/// them is not.
proof fn lemma_first_unconfirmed(findings: Seq<Finding>, confirmed: Seq<u64>, n: int) -> (i: int)
    requires
        0 <= n <= findings.len(),
        exists|i: int| 0 <= i < n && !spec_confirmed(confirmed, (#[trigger] findings[i]).id),
    ensures
        0 <= i < n,
        !spec_confirmed(confirmed, findings[i].id),
        forall|j: int| 0 <= j < i ==> spec_confirmed(confirmed, (#[trigger] findings[j]).id),
    decreases n,
{
    if exists|i: int| 0 <= i < n - 1 && !spec_confirmed(confirmed, (#[trigger] findings[i]).id) {
        lemma_first_unconfirmed(findings, confirmed, n - 1)
    } else {
        n - 1
    }
}

/// AT-30. No video without a confirmation. Which items are videos is a
/// list. A permitted item is clean or confirmed (AT-6 still holds of it),
/// and an item that is no video is permitted exactly when AT-6 says so. A
/// permitted video was asked about, held a finding, and the user confirmed
/// every one, so at least one. No video is permitted with nothing
/// confirmed, none under `Refuse`, and none whose inventory lists nothing.
pub proof fn lemma_at30_no_video_without_a_confirmation(
    sniffed: Sniffed,
    inventory: InventoryModel,
    confirmed: Seq<u64>,
    policy: Unstrippable,
)
    ensures
        spec_video(sniffed) <==> sniffed.stem is Video || sniffed.mime == Some(MimeKey::Mp4)
            || sniffed.mime == Some(MimeKey::Webm) || sniffed.mime == Some(MimeKey::QuickTime),
        spec_permitted(sniffed, inventory, confirmed, policy) ==> spec_clean_or_confirmed(
            inventory,
            confirmed,
            policy,
        ),
        !spec_video(sniffed) ==> (spec_permitted(sniffed, inventory, confirmed, policy)
            <==> spec_clean_or_confirmed(inventory, confirmed, policy)),
        spec_video(sniffed) && spec_permitted(sniffed, inventory, confirmed, policy) ==> {
            &&& policy is Ask
            &&& inventory.parse_ok
            &&& inventory.findings.len() > 0
            &&& confirmed.len() > 0
            &&& spec_all_confirmed(inventory.findings, confirmed)
        },
        spec_video(sniffed) ==> !spec_permitted(sniffed, inventory, Seq::<u64>::empty(), policy),
        spec_video(sniffed) && policy is Refuse ==> !spec_permitted(
            sniffed,
            inventory,
            confirmed,
            policy,
        ),
        spec_video(sniffed) && inventory.findings.len() == 0 ==> !spec_permitted(
            sniffed,
            inventory,
            confirmed,
            policy,
        ) && spec_refusal(sniffed, inventory, confirmed, policy, NotClean::ParseFailed),
{
    if inventory.findings.len() > 0 {
        // No empty list confirms the first finding, and a list that
        // confirms it is not empty.
        assert(!spec_confirmed(Seq::<u64>::empty(), inventory.findings[0].id));
        if spec_all_confirmed(inventory.findings, confirmed) {
            assert(spec_confirmed(confirmed, inventory.findings[0].id));
        }
    }
}

/// AT-30 in values. An MP4 video whose parse found nothing gets no permit,
/// under either policy and whatever is confirmed, and its reason is
/// `ParseFailed`; so do a `WebM` and a `QuickTime` video, an item sent as a
/// video whose type has no entry, and a `WebM` file sent as a file. The
/// same video with one finding, of kind `Unknown`, is permitted exactly
/// under `Ask` with that finding confirmed. A photo in which nothing was
/// found is permitted under either policy with nothing confirmed, as
/// before.
pub proof fn lemma_at30_videos_in_values()
    ensures
        ({
            let mp4 = Sniffed { stem: Stem::Video, mime: Some(MimeKey::Mp4) };
            let webm = Sniffed { stem: Stem::Video, mime: Some(MimeKey::Webm) };
            let mov = Sniffed { stem: Stem::Video, mime: Some(MimeKey::QuickTime) };
            let odd = Sniffed { stem: Stem::Video, mime: None };
            let filed = Sniffed { stem: Stem::File, mime: Some(MimeKey::Webm) };
            let jpeg = Sniffed { stem: Stem::Image, mime: Some(MimeKey::Jpeg) };
            let clean = InventoryModel { findings: Seq::<Finding>::empty(), parse_ok: true };
            let one = InventoryModel {
                findings: seq![Finding { id: 7, kind: FindingKind::Unknown }],
                parse_ok: true,
            };
            let none = Seq::<u64>::empty();
            &&& !spec_permitted(mp4, clean, none, Unstrippable::Ask)
            &&& !spec_permitted(mp4, clean, seq![7u64], Unstrippable::Ask)
            &&& !spec_permitted(mp4, clean, none, Unstrippable::Refuse)
            &&& spec_refusal(mp4, clean, seq![7u64], Unstrippable::Ask, NotClean::ParseFailed)
            &&& !spec_permitted(webm, clean, none, Unstrippable::Ask)
            &&& !spec_permitted(mov, clean, none, Unstrippable::Ask)
            &&& !spec_permitted(odd, clean, none, Unstrippable::Ask)
            &&& !spec_permitted(filed, clean, none, Unstrippable::Ask)
            &&& spec_permitted(mp4, one, seq![7u64], Unstrippable::Ask)
            &&& !spec_permitted(mp4, one, none, Unstrippable::Ask)
            &&& !spec_permitted(mp4, one, seq![8u64], Unstrippable::Ask)
            &&& !spec_permitted(mp4, one, seq![7u64], Unstrippable::Refuse)
            &&& spec_permitted(jpeg, clean, none, Unstrippable::Ask)
            &&& spec_permitted(jpeg, clean, none, Unstrippable::Refuse)
            &&& !spec_refusal(jpeg, clean, none, Unstrippable::Ask, NotClean::ParseFailed)
        }),
{
    let findings = seq![Finding { id: 7, kind: FindingKind::Unknown }];
    // The list [7] confirms the one finding; the empty list does not.
    assert(seq![7u64][0] == 7u64);
    assert(spec_confirmed(seq![7u64], findings[0].id));
    assert(spec_all_confirmed(findings, seq![7u64]));
    assert(!spec_confirmed(Seq::<u64>::empty(), findings[0].id));
}

/// AT-5. The texts without a place for the user's own: each is its
/// constant of the table, whatever else is true of the session.
pub proof fn lemma_at5_fixed_texts()
    ensures
        spec_generated(GeneratedModel::VoiceMessage) == "Voice message"@,
        spec_generated(GeneratedModel::Location) == "Location"@,
        spec_generated(GeneratedModel::LocationAttachment) == "location attachment"@,
        spec_generated(GeneratedModel::PollEnd) == "The poll has ended."@,
{
}

/// The lines of the first answers do not depend on the answers after them.
proof fn lemma_answer_lines_of_a_prefix(answers: Seq<Seq<char>>, answer: Seq<char>, count: nat)
    requires
        count <= answers.len(),
    ensures
        spec_answer_lines(answers.push(answer), count) == spec_answer_lines(answers, count),
    decreases count,
{
    if count > 0 {
        lemma_answer_lines_of_a_prefix(answers, answer, (count - 1) as nat);
    }
}

/// AT-5. A poll's fallback is the question and nothing else when the poll
/// has no answer, and each further answer adds exactly its line: a line
/// break, its number in decimal, a full stop, a space and the answer. So
/// the text holds the user's question and answers, the numbers and that
/// punctuation, and nothing else.
pub proof fn lemma_at5_poll_fallback_by_answer(
    question: Seq<char>,
    answers: Seq<Seq<char>>,
    answer: Seq<char>,
)
    ensures
        spec_generated(GeneratedModel::PollFallback { question, answers: Seq::empty() })
            == question,
        spec_generated(GeneratedModel::PollFallback { question, answers: answers.push(answer) })
            == spec_generated(GeneratedModel::PollFallback { question, answers }) + seq!['\n']
            + spec_decimal(answers.len() + 1) + ". "@ + answer,
{
    lemma_answer_lines_of_a_prefix(answers, answer, answers.len());
}

/// AT-5. A number in generated text is its decimal numeral: only the
/// digits `0` to `9`, at least one, no leading zero, and it reads back as
/// the number.
pub proof fn lemma_at5_decimal_is_the_numeral(n: nat)
    ensures
        spec_decimal(n).len() >= 1,
        forall|k: int|
            0 <= k < spec_decimal(n).len() ==> '0' <= #[trigger] spec_decimal(n)[k] <= '9',
        n > 0 ==> spec_decimal(n)[0] != '0',
        spec_numeral_value(spec_decimal(n)) == n,
    decreases n,
{
    if n < 10 {
        assert(spec_decimal(n).drop_last() =~= Seq::<char>::empty());
        assert(spec_numeral_value(spec_decimal(n).drop_last()) == 0);
    } else {
        lemma_at5_decimal_is_the_numeral(n / 10);
        assert(spec_decimal(n).drop_last() =~= spec_decimal(n / 10));
    }
}

} // verus!
