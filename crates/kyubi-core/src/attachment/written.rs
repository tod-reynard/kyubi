// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a re-encoded picture is written with.
//!
//! Component 96 of [verification.md](../../../../docs/verification.md),
//! properties WR-1 to WR-8, for
//! [D290](../../../../docs/architecture.md#decision-records). Two decisions
//! stand between the resize of a picture that
//! [`super::attachment_action`] says to re-encode and the bytes that are
//! sent.
//!
//! [`clear_hidden`] is about the picture's samples: "a pixel of alpha 0 is
//! written as transparent black", since a lossless WebP would otherwise
//! carry a colour that nobody sees, and it answers whether a pixel is
//! transparent, which is what [`super::image_encoding`] takes (AT-32).
//! [`kept_name`] is about the picture's name: when the user keeps the
//! original one, "an extension of an image format is replaced by the one of
//! the format written, unless it already names that format, and a name
//! without one gets it added".
//!
//! `kyubi-media` calls `clear_hidden` once for a picture with an alpha
//! channel, on the eight-bit RGBA samples it is about to write, straight
//! alpha, after the resize, and changes no sample afterwards. It gives
//! `kept_name`'s answer to [`super::outbound_name`],
//! [`super::body_and_filename`] and [`super::attachment_permit`] as the
//! original name. AT-1 to AT-32 are not changed by either.
use super::{MimeKey, Sniffed, Stem, neutral_name};
#[cfg(verus_only)]
use super::{spec_extension, spec_outbound_name};
use vstd::prelude::*;

verus! {

/// How many whole pixels a run of RGBA samples holds: four samples each.
pub open spec fn pixels(samples: Seq<u8>) -> int {
    samples.len() as int / 4
}

/// One pixel of a run of RGBA samples: its red, its green, its blue and its
/// alpha.
pub open spec fn pixel(samples: Seq<u8>, at: int) -> (u8, u8, u8, u8) {
    (samples[4 * at], samples[4 * at + 1], samples[4 * at + 2], samples[4 * at + 3])
}

/// WR-1, WR-2. One sample as it is written: 0 when it belongs to a whole
/// pixel whose alpha sample is 0, and as it was otherwise.
pub closed spec fn spec_written_sample(samples: Seq<u8>, i: int) -> u8 {
    let alpha = i - i % 4 + 3;
    if alpha < samples.len() && samples[alpha] == 0 {
        0
    } else {
        samples[i]
    }
}

/// WR-1, WR-2. A picture's samples as they are written: each as
/// [`spec_written_sample`] gives it.
pub closed spec fn spec_cleared(samples: Seq<u8>) -> Seq<u8> {
    Seq::new(samples.len(), |i: int| spec_written_sample(samples, i))
}

/// WR-3. Whether a pixel of a picture is transparent: whether a sample that
/// is a whole pixel's fourth is not 255.
pub closed spec fn spec_transparent(samples: Seq<u8>) -> bool {
    exists|i: int| 0 <= i < samples.len() && i % 4 == 3 && #[trigger] samples[i] != 255
}

/// An ASCII capital letter as its small letter, and any other character as
/// it is.
pub closed spec fn spec_small(c: char) -> char {
    if 'A' <= c && c <= 'Z' {
        ((c as u8) + 32) as char
    } else {
        c
    }
}

/// The place of the last full stop of a name, if it has one.
pub closed spec fn spec_last_stop(name: Seq<char>) -> Option<int>
    decreases name.len(),
{
    if name.len() == 0 {
        None
    } else if name.last() == '.' {
        Some(name.len() - 1)
    } else {
        spec_last_stop(name.drop_last())
    }
}

/// D290. The image format an extension names, given without its full stop
/// and in small letters; `None` for a text that is no image extension.
pub closed spec fn spec_image_format(extension: Seq<char>) -> Option<MimeKey> {
    if extension == "jpg"@ || extension == "jpeg"@ || extension == "jpe"@ || extension == "jfif"@ {
        Some(MimeKey::Jpeg)
    } else if extension == "png"@ || extension == "apng"@ {
        Some(MimeKey::Png)
    } else if extension == "gif"@ {
        Some(MimeKey::Gif)
    } else if extension == "webp"@ {
        Some(MimeKey::Webp)
    } else if extension == "heic"@ || extension == "heif"@ {
        Some(MimeKey::Heic)
    } else if extension == "avif"@ {
        Some(MimeKey::Avif)
    } else {
        None
    }
}

/// WR-7. A full stop and the extension of a type (AT-1).
pub closed spec fn spec_dotted(mime: MimeKey) -> Seq<char> {
    seq!['.'] + spec_extension(mime)
}

/// WR-4 to WR-7. The name a re-encoded picture keeps. An empty name stays
/// empty. A name's extension is what follows its last full stop, read in
/// small letters. When it is the extension of the type sent, or names the
/// image format sent, the name stays. When it names another image format,
/// the type's extension takes its place. Any other name, and one without a
/// full stop, gets a full stop and the type's extension at its end.
pub closed spec fn spec_kept_name(original: Seq<char>, sent_as: MimeKey) -> Seq<char> {
    if original.len() == 0 {
        original
    } else {
        match spec_last_stop(original) {
            Some(at) => {
                let extension = original.subrange(at + 1, original.len() as int).map_values(
                    |c: char| spec_small(c),
                );
                if extension == spec_extension(sent_as) || spec_image_format(extension) == Some(
                    sent_as,
                ) {
                    original
                } else if spec_image_format(extension) is Some {
                    original.subrange(0, at) + spec_dotted(sent_as)
                } else {
                    original + spec_dotted(sent_as)
                }
            },
            None => original + spec_dotted(sent_as),
        }
    }
}

/// Whether a name ends in a text, each character of it as `small` or as
/// `capital` has it. The two are the same text in its two cases.
pub open spec fn ends_in(name: Seq<char>, small: Seq<char>, capital: Seq<char>) -> bool {
    &&& name.len() >= small.len()
    &&& forall|i: int|
        0 <= i < small.len() ==> {
            ||| #[trigger] name[name.len() - small.len() + i] == small[i]
            ||| name[name.len() - small.len() + i] == capital[i]
        }
}

/// WR-5, in literal terms. Whether a name says that it is a JPEG.
pub open spec fn says_jpeg(name: Seq<char>) -> bool {
    ||| ends_in(name, ".jpg"@, ".JPG"@)
    ||| ends_in(name, ".jpeg"@, ".JPEG"@)
    ||| ends_in(name, ".jpe"@, ".JPE"@)
    ||| ends_in(name, ".jfif"@, ".JFIF"@)
}

/// WR-5, in literal terms. Whether a name says that it is a WebP.
pub open spec fn says_webp(name: Seq<char>) -> bool {
    ends_in(name, ".webp"@, ".WEBP"@)
}

/// WR-6, in literal terms. How many characters at the end of a name are an
/// image extension and its full stop; 0 when it ends in none.
pub open spec fn image_tail(name: Seq<char>) -> int {
    if ends_in(name, ".jpg"@, ".JPG"@) || ends_in(name, ".jpe"@, ".JPE"@) || ends_in(
        name,
        ".png"@,
        ".PNG"@,
    ) || ends_in(name, ".gif"@, ".GIF"@) {
        4
    } else if ends_in(name, ".jpeg"@, ".JPEG"@) || ends_in(name, ".jfif"@, ".JFIF"@) || ends_in(
        name,
        ".apng"@,
        ".APNG"@,
    ) || ends_in(name, ".webp"@, ".WEBP"@) || ends_in(name, ".heic"@, ".HEIC"@) || ends_in(
        name,
        ".heif"@,
        ".HEIF"@,
    ) || ends_in(name, ".avif"@, ".AVIF"@) {
        5
    } else {
        0
    }
}

/// Clears what nobody can see of a picture that is about to be written, and
/// answers whether a pixel of it is transparent. `samples` are the
/// picture's eight-bit RGBA samples, straight alpha, row after row, after
/// the resize.
///
/// - WR-1: a pixel of alpha 0 becomes `0, 0, 0, 0`.
/// - WR-2: every other pixel keeps its four samples, a pixel of alpha 1
///   too; there are as many samples as before; and samples after the last
///   whole pixel stay as they are.
/// - WR-3: the answer is whether any pixel's alpha is below 255. Samples
///   after the last whole pixel count for nothing. It is what
///   [`super::image_encoding`] takes.
/// - WR-8: no precondition, no panic, for any number of samples.
pub fn clear_hidden(samples: &mut [u8]) -> (transparent: bool)
    ensures
        final(samples)@ == spec_cleared(old(samples)@),
        transparent == spec_transparent(old(samples)@),
        // WR-1. A pixel nobody can see becomes transparent black.
        forall|at: int|
            0 <= at < pixels(old(samples)@) && (#[trigger] pixel(old(samples)@, at)).3 == 0
                ==> pixel(final(samples)@, at) == (0u8, 0u8, 0u8, 0u8),
        // WR-2. Every other pixel stays, and so does the rest.
        forall|at: int|
            0 <= at < pixels(old(samples)@) && (#[trigger] pixel(old(samples)@, at)).3 != 0
                ==> pixel(final(samples)@, at) == pixel(old(samples)@, at),
        final(samples)@.len() == old(samples)@.len(),
        forall|i: int|
            4 * pixels(old(samples)@) <= i < old(samples)@.len() ==> #[trigger] final(samples)@[i]
                == old(samples)@[i],
        // WR-3. Transparent exactly when a pixel's alpha is below 255.
        transparent <==> exists|at: int|
            0 <= at < pixels(old(samples)@) && (#[trigger] pixel(old(samples)@, at)).3 < 255,
{
    !samples.is_empty()
}

/// Gives the name a re-encoded picture keeps when the user keeps its
/// original one: `original` is that name and `sent_as` the type the picture
/// is sent as (the MIME type of [`super::encoded_as`], so JPEG or WebP).
///
/// - WR-4: the answer ends in an extension of the type sent, and it is
///   empty exactly when `original` is, which counts as a name that is not
///   kept (AT-4).
/// - WR-5: the name is unchanged exactly when it already names the type
///   sent: `.jpg`, `.jpeg`, `.jpe` or `.jfif` for JPEG, `.webp` for WebP,
///   in any ASCII case.
/// - WR-6: an extension of another image format, in any ASCII case, is
///   replaced by the type's, and nothing before it changes.
/// - WR-7: any other name gets a full stop and the type's extension.
/// - WR-8: no precondition, no panic, for every type of the allow-list.
pub fn kept_name(original: &str, sent_as: MimeKey) -> (name: String)
    ensures
        name@ == spec_kept_name(original@, sent_as),
        // WR-4. Empty exactly when the original is.
        name@.len() == 0 <==> original@.len() == 0,
        sent_as is Jpeg && original@.len() > 0 ==> says_jpeg(name@),
        sent_as is Webp && original@.len() > 0 ==> says_webp(name@),
        // WR-5. Unchanged exactly when it says so already.
        sent_as is Jpeg ==> (name@ == original@ <==> original@.len() == 0 || says_jpeg(original@)),
        sent_as is Webp ==> (name@ == original@ <==> original@.len() == 0 || says_webp(original@)),
        // WR-6, WR-7. Changed: all of the name but an image extension, and
        // then a full stop and the type's extension.
        name@ != original@ ==> name@ == original@.subrange(
            0,
            original@.len() - image_tail(original@),
        ).push('.') + spec_extension(sent_as),
{
    if original.is_empty() {
        original.to_owned()
    } else {
        neutral_name(Sniffed { stem: Stem::Image, mime: Some(sent_as) })
    }
}

/// WR-1, WR-2, WR-3 in values. An erased pixel (alpha 0) loses its colour,
/// and one of alpha 1 keeps it, as an opaque one does. Two samples after the
/// last whole pixel stay, and three do, the last of them a 0 where the next
/// pixel's blue would be. A pixel of alpha 254 makes a picture transparent;
/// a run of opaque ones, a run without a whole pixel and a colour sample of
/// 0 do not.
pub proof fn lemma_wr1_cases()
    ensures
        spec_cleared(seq![10u8, 20, 30, 0, 11, 21, 31, 1, 12, 22, 32, 255]) == seq![
            0u8,
            0,
            0,
            0,
            11,
            21,
            31,
            1,
            12,
            22,
            32,
            255,
        ],
        spec_cleared(seq![10u8, 20, 30, 0, 9, 0]) == seq![0u8, 0, 0, 0, 9, 0],
        spec_cleared(seq![10u8, 20, 30, 255, 9, 8, 0]) == seq![10u8, 20, 30, 255, 9, 8, 0],
        spec_transparent(seq![10u8, 20, 30, 255, 11, 21, 31, 254]),
        spec_transparent(seq![10u8, 20, 30, 0]),
        !spec_transparent(seq![0u8, 0, 0, 255, 11, 21, 31, 255]),
        !spec_transparent(seq![10u8, 20, 30, 255, 9, 8, 0]),
        !spec_transparent(Seq::<u8>::empty()),
{
}

/// WR-1, WR-2, WR-3 together. No alpha sample changes, so a picture is as
/// transparent after the clearing as before it, and the answer may be read
/// from either. Clearing twice is clearing once. And a picture of which
/// anything was cleared is transparent, so it is never written as a JPEG
/// (AT-32).
pub proof fn lemma_wr3_clearing_changes_no_alpha(samples: Seq<u8>)
    ensures
        forall|i: int|
            0 <= i < samples.len() && i % 4 == 3 ==> #[trigger] spec_cleared(samples)[i]
                == samples[i],
        spec_transparent(spec_cleared(samples)) == spec_transparent(samples),
        spec_cleared(spec_cleared(samples)) == spec_cleared(samples),
        spec_cleared(samples) != samples ==> spec_transparent(samples),
{
}

/// WR-1, WR-2, WR-3 of a picture in two parts, the first of whole pixels: a
/// pixel is judged by itself, wherever it stands.
pub proof fn lemma_wr2_part_by_part(first: Seq<u8>, second: Seq<u8>)
    requires
        first.len() % 4 == 0,
    ensures
        spec_cleared(first + second) == spec_cleared(first) + spec_cleared(second),
        spec_transparent(first + second) == (spec_transparent(first) || spec_transparent(second)),
{
}

/// WR-4. The name a re-encoded picture is sent under says the format that is
/// sent, whether the user keeps the original name or not and whatever it is,
/// an empty one included: [`super::outbound_name`] is given the kept name as
/// the original one.
pub proof fn lemma_wr4_the_name_sent_says_the_format(keep_name: bool, original: Seq<char>)
    ensures
        says_jpeg(
            spec_outbound_name(
                keep_name,
                Sniffed { stem: Stem::Image, mime: Some(MimeKey::Jpeg) },
                spec_kept_name(original, MimeKey::Jpeg),
            ),
        ),
        says_webp(
            spec_outbound_name(
                keep_name,
                Sniffed { stem: Stem::Image, mime: Some(MimeKey::Webp) },
                spec_kept_name(original, MimeKey::Webp),
            ),
        ),
{
}

/// WR-4, WR-5. A name that was kept once for a type is kept as it is the
/// second time, for every type of the allow-list.
pub proof fn lemma_wr5_twice_is_once(original: Seq<char>, sent_as: MimeKey)
    ensures
        spec_kept_name(spec_kept_name(original, sent_as), sent_as) == spec_kept_name(
            original,
            sent_as,
        ),
{
}

/// WR-5, WR-6. Every image extension after every stem, the empty one
/// included, for the two formats a picture is re-encoded to.
pub proof fn lemma_wr6_every_extension(stem: Seq<char>)
    ensures
        spec_kept_name(stem + ".jpg"@, MimeKey::Jpeg) == stem + ".jpg"@,
        spec_kept_name(stem + ".jpeg"@, MimeKey::Jpeg) == stem + ".jpeg"@,
        spec_kept_name(stem + ".jpe"@, MimeKey::Jpeg) == stem + ".jpe"@,
        spec_kept_name(stem + ".jfif"@, MimeKey::Jpeg) == stem + ".jfif"@,
        spec_kept_name(stem + ".png"@, MimeKey::Jpeg) == stem + ".jpg"@,
        spec_kept_name(stem + ".apng"@, MimeKey::Jpeg) == stem + ".jpg"@,
        spec_kept_name(stem + ".gif"@, MimeKey::Jpeg) == stem + ".jpg"@,
        spec_kept_name(stem + ".webp"@, MimeKey::Jpeg) == stem + ".jpg"@,
        spec_kept_name(stem + ".heic"@, MimeKey::Jpeg) == stem + ".jpg"@,
        spec_kept_name(stem + ".heif"@, MimeKey::Jpeg) == stem + ".jpg"@,
        spec_kept_name(stem + ".avif"@, MimeKey::Jpeg) == stem + ".jpg"@,
        spec_kept_name(stem + ".jpg"@, MimeKey::Webp) == stem + ".webp"@,
        spec_kept_name(stem + ".jpeg"@, MimeKey::Webp) == stem + ".webp"@,
        spec_kept_name(stem + ".jpe"@, MimeKey::Webp) == stem + ".webp"@,
        spec_kept_name(stem + ".jfif"@, MimeKey::Webp) == stem + ".webp"@,
        spec_kept_name(stem + ".png"@, MimeKey::Webp) == stem + ".webp"@,
        spec_kept_name(stem + ".apng"@, MimeKey::Webp) == stem + ".webp"@,
        spec_kept_name(stem + ".gif"@, MimeKey::Webp) == stem + ".webp"@,
        spec_kept_name(stem + ".webp"@, MimeKey::Webp) == stem + ".webp"@,
        spec_kept_name(stem + ".heic"@, MimeKey::Webp) == stem + ".webp"@,
        spec_kept_name(stem + ".heif"@, MimeKey::Webp) == stem + ".webp"@,
        spec_kept_name(stem + ".avif"@, MimeKey::Webp) == stem + ".webp"@,
{
}

/// WR-7. A name without a full stop gets the extension, whatever it says.
pub proof fn lemma_wr7_a_name_without_a_full_stop(name: Seq<char>, sent_as: MimeKey)
    requires
        name.len() > 0,
        forall|i: int| 0 <= i < name.len() ==> #[trigger] name[i] != '.',
    ensures
        spec_kept_name(name, sent_as) == name.push('.') + spec_extension(sent_as),
{
}

/// WR-4 to WR-7 in values: D290's example, and the readings of
/// verification.md section 96. Capitals count as small letters. A number, a
/// format that is no image's and an image format outside the list are part
/// of the name. Only the last extension is looked at, and only at the very
/// end of the name. `apng` alone is a name, and `.png` an extension without
/// one.
pub proof fn lemma_wr7_cases()
    ensures
        spec_kept_name("Notes v1.2"@, MimeKey::Jpeg) == "Notes v1.2.jpg"@,
        spec_kept_name("screenshot.png"@, MimeKey::Jpeg) == "screenshot.jpg"@,
        spec_kept_name("screenshot.png"@, MimeKey::Webp) == "screenshot.webp"@,
        spec_kept_name("Photo.PnG"@, MimeKey::Jpeg) == "Photo.jpg"@,
        spec_kept_name("Photo.JPG"@, MimeKey::Jpeg) == "Photo.JPG"@,
        spec_kept_name("Photo.JPeG"@, MimeKey::Jpeg) == "Photo.JPeG"@,
        spec_kept_name("Photo.JPeG"@, MimeKey::Webp) == "Photo.webp"@,
        spec_kept_name("archive.zip"@, MimeKey::Webp) == "archive.zip.webp"@,
        spec_kept_name("scan.bmp"@, MimeKey::Jpeg) == "scan.bmp.jpg"@,
        spec_kept_name("a.png.png"@, MimeKey::Jpeg) == "a.png.jpg"@,
        spec_kept_name("a.png.jpg"@, MimeKey::Jpeg) == "a.png.jpg"@,
        spec_kept_name("a.png."@, MimeKey::Jpeg) == "a.png..jpg"@,
        spec_kept_name("a.png "@, MimeKey::Jpeg) == "a.png .jpg"@,
        spec_kept_name("a.pngs"@, MimeKey::Jpeg) == "a.pngs.jpg"@,
        spec_kept_name("apng"@, MimeKey::Jpeg) == "apng.jpg"@,
        spec_kept_name("jpg"@, MimeKey::Jpeg) == "jpg.jpg"@,
        spec_kept_name(".png"@, MimeKey::Jpeg) == ".jpg"@,
        spec_kept_name(".jpg"@, MimeKey::Jpeg) == ".jpg"@,
        spec_kept_name("."@, MimeKey::Jpeg) == "..jpg"@,
        spec_kept_name(""@, MimeKey::Jpeg) == ""@,
{
}

/// WR-4 to WR-7 for the types a picture is not re-encoded to, in values: a
/// name that ends in the type's own extension stays, `.apng` says PNG and
/// `.heif` HEIC, another image extension is replaced and any other kept.
pub proof fn lemma_wr7_cases_of_other_types()
    ensures
        spec_kept_name("a.apng"@, MimeKey::Png) == "a.apng"@,
        spec_kept_name("a.jfif"@, MimeKey::Png) == "a.png"@,
        spec_kept_name("a.GIF"@, MimeKey::Gif) == "a.GIF"@,
        spec_kept_name("a.HEIF"@, MimeKey::Heic) == "a.HEIF"@,
        spec_kept_name("a.heif"@, MimeKey::Avif) == "a.avif"@,
        spec_kept_name("a.MP4"@, MimeKey::Mp4) == "a.MP4"@,
        spec_kept_name("a.gif"@, MimeKey::Mp4) == "a.mp4"@,
        spec_kept_name("a.mp4"@, MimeKey::Webm) == "a.mp4.webm"@,
        spec_kept_name("a"@, MimeKey::Pdf) == "a.pdf"@,
{
}

} // verus!
