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
//! original name of [`super::NameSources`]. AT-1 to AT-32 are not changed by
//! either.
#[cfg(verus_only)]
use super::encode::{lemma_at32_a_drawing_is_webp, spec_encoded_as, spec_image_encoding};
use super::{MimeKey, extension};
#[cfg(verus_only)]
use super::{NameMode, Sniffed, Stem, spec_extension, spec_hex, spec_name_from, spec_stem};
use crate::registry::same_text;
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
    } else if extension == "svg"@ {
        Some(MimeKey::Svg)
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
    ) || ends_in(name, ".gif"@, ".GIF"@) || ends_in(name, ".svg"@, ".SVG"@) {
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
    let ghost before = samples@;
    let mut transparent = false;
    let mut at: usize = 0;
    while samples.len() - at >= 4
        invariant
            at <= samples@.len(),
            at % 4 == 0,
            samples@.len() == before.len(),
            forall|i: int| 0 <= i < at ==> #[trigger] samples@[i] == spec_written_sample(before, i),
            forall|i: int| at <= i < before.len() ==> #[trigger] samples@[i] == before[i],
            transparent ==> spec_transparent(before),
            !transparent ==> forall|i: int|
                0 <= i < at && i % 4 == 3 ==> #[trigger] before[i] == 255,
        decreases samples@.len() - at,
    {
        let alpha = samples[at + 3];
        if alpha != 255 {
            transparent = true;
            if alpha == 0 {
                samples[at] = 0;
                samples[at + 1] = 0;
                samples[at + 2] = 0;
            }
        }
        at += 4;
    }
    proof {
        lemma_pixel_by_pixel(before);
    }
    transparent
}

/// The samples of a pixel are written as its own alpha says, and a picture
/// is transparent when one of its pixels is.
proof fn lemma_pixel_by_pixel(samples: Seq<u8>)
    ensures
        forall|at: int|
            0 <= at < pixels(samples) ==> pixel(spec_cleared(samples), at) == (if (#[trigger] pixel(
                samples,
                at,
            )).3 == 0 {
                (0u8, 0u8, 0u8, 0u8)
            } else {
                pixel(samples, at)
            }),
        spec_transparent(samples) <==> exists|at: int|
            0 <= at < pixels(samples) && (#[trigger] pixel(samples, at)).3 < 255,
{
    if spec_transparent(samples) {
        let i = choose|i: int| 0 <= i < samples.len() && i % 4 == 3 && #[trigger] samples[i] != 255;
        assert(pixel(samples, i / 4).3 < 255);
    }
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
    proof {
        lemma_kept(original@, sent_as);
    }
    if original.is_empty() {
        return original.to_owned();
    }
    let chars = characters(original);
    let mut name = match last_stop(chars.as_slice()) {
        Some(at) => {
            let found = small_from(chars.as_slice(), at + 1);
            let format = image_format(found.as_str());
            if same_text(found.as_str(), extension(sent_as)) {
                return original.to_owned();
            }
            match format {
                Some(named) if same_type(named, sent_as) => return original.to_owned(),
                Some(_) => first(chars.as_slice(), at),
                None => original.to_owned(),
            }
        },
        None => original.to_owned(),
    };
    proof {
        assert(name@.push('.') + spec_extension(sent_as) =~= name@ + spec_dotted(sent_as));
    }
    name.push('.');
    name.push_str(extension(sent_as));
    name
}

/// Whether two types of the allow-list are the same: each has an extension
/// of its own.
fn same_type(one: MimeKey, other: MimeKey) -> (same: bool)
    ensures
        same == (one == other),
{
    same_text(extension(one), extension(other))
}

/// The characters of a name.
fn characters(name: &str) -> (chars: Vec<char>)
    ensures
        chars@ == name@,
{
    let mut chars: Vec<char> = Vec::new();
    for c in it: name.chars()
        invariant
            it.seq() == name@,
            chars@ == name@.subrange(0, it.index()),
    {
        chars.push(c);
    }
    chars
}

/// The place of the last full stop of a name, if it has one.
fn last_stop(name: &[char]) -> (at: Option<usize>)
    ensures
        match at {
            Some(at) => at < name@.len() && at < usize::MAX && spec_last_stop(name@) == Some(
                at as int,
            ),
            None => spec_last_stop(name@) is None,
        },
{
    proof {
        lemma_last_stop(name@);
    }
    let mut end = name.len();
    while end > 0
        invariant
            end <= name@.len(),
            is_last_stop(name@, spec_last_stop(name@)),
            forall|i: int| end <= i < name@.len() ==> #[trigger] name@[i] != '.',
        decreases end,
    {
        end -= 1;
        if name[end] == '.' {
            return Some(end);
        }
    }
    None
}

/// The characters of a name from a place on, in small letters.
fn small_from(name: &[char], from: usize) -> (small: String)
    requires
        from <= name@.len(),
    ensures
        small@ == name@.subrange(from as int, name@.len() as int).map_values(
            |c: char| spec_small(c),
        ),
{
    let ghost all = name@.subrange(from as int, name@.len() as int).map_values(
        |c: char| spec_small(c),
    );
    let mut small = String::new();
    let mut at = from;
    while at < name.len()
        invariant
            from <= at <= name@.len(),
            all == name@.subrange(from as int, name@.len() as int).map_values(
                |c: char| spec_small(c),
            ),
            small@ == all.subrange(0, at - from),
        decreases name@.len() - at,
    {
        let c = name[at].to_ascii_lowercase();
        small.push(c);
        at += 1;
    }
    small
}

/// The first `end` characters of a name.
fn first(name: &[char], end: usize) -> (beginning: String)
    requires
        end <= name@.len(),
    ensures
        beginning@ == name@.subrange(0, end as int),
{
    let mut beginning = String::new();
    let mut at: usize = 0;
    while at < end
        invariant
            at <= end <= name@.len(),
            beginning@ == name@.subrange(0, at as int),
        decreases end - at,
    {
        beginning.push(name[at]);
        at += 1;
    }
    beginning
}

/// The image format an extension in small letters names, if it names one.
fn image_format(extension: &str) -> (format: Option<MimeKey>)
    ensures
        format == spec_image_format(extension@),
{
    if same_text(extension, "jpg") || same_text(extension, "jpeg") || same_text(extension, "jpe")
        || same_text(extension, "jfif") {
        Some(MimeKey::Jpeg)
    } else if same_text(extension, "png") || same_text(extension, "apng") {
        Some(MimeKey::Png)
    } else if same_text(extension, "gif") {
        Some(MimeKey::Gif)
    } else if same_text(extension, "webp") {
        Some(MimeKey::Webp)
    } else if same_text(extension, "heic") || same_text(extension, "heif") {
        Some(MimeKey::Heic)
    } else if same_text(extension, "avif") {
        Some(MimeKey::Avif)
    } else if same_text(extension, "svg") {
        Some(MimeKey::Svg)
    } else {
        None
    }
}

/// Whether `at` is the place of the last full stop of a name, or `None` for
/// a name without one, said without recursion.
spec fn is_last_stop(name: Seq<char>, at: Option<int>) -> bool {
    match at {
        Some(at) => {
            &&& 0 <= at < name.len()
            &&& name[at] == '.'
            &&& forall|i: int| at < i < name.len() ==> #[trigger] name[i] != '.'
        },
        None => forall|i: int| 0 <= i < name.len() ==> #[trigger] name[i] != '.',
    }
}

/// `spec_last_stop` finds the last full stop.
proof fn lemma_last_stop(name: Seq<char>)
    ensures
        is_last_stop(name, spec_last_stop(name)),
    decreases name.len(),
{
    if name.len() > 0 && name.last() != '.' {
        let shorter = name.drop_last();
        lemma_last_stop(shorter);
        assert forall|i: int| 0 <= i < name.len() - 1 implies #[trigger] name[i] == shorter[i] by {}
    }
}

/// What follows the last full stop of a name, in small letters.
spec fn found_extension(name: Seq<char>) -> Option<Seq<char>> {
    match spec_last_stop(name) {
        Some(at) => Some(
            name.subrange(at + 1, name.len() as int).map_values(|c: char| spec_small(c)),
        ),
        None => None,
    }
}

/// Whether a text is small letters and digits alone.
spec fn is_plain(word: Seq<char>) -> bool {
    forall|i: int|
        0 <= i < word.len() ==> ('a' <= #[trigger] word[i] <= 'z') || ('0' <= word[i] <= '9')
}

/// Whether `given` is `word` in some case, and holds no full stop.
spec fn is_written(given: Seq<char>, word: Seq<char>) -> bool {
    &&& given.len() == word.len()
    &&& forall|i: int|
        0 <= i < given.len() ==> #[trigger] given[i] != '.' && spec_small(given[i]) == word[i]
}

/// Whether a word of small letters is given with its full stop in both
/// cases.
spec fn is_spelt(word: Seq<char>, small: Seq<char>, capital: Seq<char>) -> bool {
    &&& small == seq!['.'] + word
    &&& capital.len() == small.len()
    &&& capital[0] == '.'
    &&& forall|i: int|
        0 <= i < word.len() ==> 'a' <= #[trigger] word[i] <= 'z' && capital[i + 1] as int
            == word[i] as int - 32
}

/// A name put together of a stem, a full stop and an extension without one
/// has that extension.
proof fn lemma_joined(stem: Seq<char>, given: Seq<char>, word: Seq<char>)
    requires
        is_written(given, word),
    ensures
        spec_last_stop(stem + (seq!['.'] + given)) == Some(stem.len() as int),
        found_extension(stem + (seq!['.'] + given)) == Some(word),
{
    let name = stem + (seq!['.'] + given);
    lemma_last_stop(name);
    assert(name[stem.len() as int] == '.');
}

/// A name ends in a word and its full stop, in either case, exactly when
/// the word is its extension.
proof fn lemma_ends(name: Seq<char>, word: Seq<char>, small: Seq<char>, capital: Seq<char>)
    requires
        is_spelt(word, small, capital),
    ensures
        ends_in(name, small, capital) <==> found_extension(name) == Some(word),
{
    lemma_last_stop(name);
    let at = name.len() - small.len();
    if ends_in(name, small, capital) {
        let given = name.subrange(at + 1, name.len() as int);
        assert(name[at + 0] == '.');
        assert forall|i: int| 0 <= i < given.len() implies #[trigger] given[i] != '.' && spec_small(
            given[i],
        ) == word[i] by {
            assert(name[at + (i + 1)] == given[i]);
        }
        assert(name =~= name.subrange(0, at) + (seq!['.'] + given));
        lemma_joined(name.subrange(0, at), given, word);
    }
}

/// The image extensions, spelt.
proof fn lemma_words()
    ensures
        is_spelt("jpg"@, ".jpg"@, ".JPG"@),
        is_spelt("jpeg"@, ".jpeg"@, ".JPEG"@),
        is_spelt("jpe"@, ".jpe"@, ".JPE"@),
        is_spelt("jfif"@, ".jfif"@, ".JFIF"@),
        is_spelt("png"@, ".png"@, ".PNG"@),
        is_spelt("apng"@, ".apng"@, ".APNG"@),
        is_spelt("gif"@, ".gif"@, ".GIF"@),
        is_spelt("webp"@, ".webp"@, ".WEBP"@),
        is_spelt("heic"@, ".heic"@, ".HEIC"@),
        is_spelt("heif"@, ".heif"@, ".HEIF"@),
        is_spelt("avif"@, ".avif"@, ".AVIF"@),
        is_spelt("svg"@, ".svg"@, ".SVG"@),
{
    reveal_strlit("jpg");
    reveal_strlit(".jpg");
    reveal_strlit(".JPG");
    reveal_strlit("jpeg");
    reveal_strlit(".jpeg");
    reveal_strlit(".JPEG");
    reveal_strlit("jpe");
    reveal_strlit(".jpe");
    reveal_strlit(".JPE");
    reveal_strlit("jfif");
    reveal_strlit(".jfif");
    reveal_strlit(".JFIF");
    reveal_strlit("png");
    reveal_strlit(".png");
    reveal_strlit(".PNG");
    reveal_strlit("apng");
    reveal_strlit(".apng");
    reveal_strlit(".APNG");
    reveal_strlit("gif");
    reveal_strlit(".gif");
    reveal_strlit(".GIF");
    reveal_strlit("webp");
    reveal_strlit(".webp");
    reveal_strlit(".WEBP");
    reveal_strlit("heic");
    reveal_strlit(".heic");
    reveal_strlit(".HEIC");
    reveal_strlit("heif");
    reveal_strlit(".heif");
    reveal_strlit(".HEIF");
    reveal_strlit("avif");
    reveal_strlit(".avif");
    reveal_strlit(".AVIF");
    reveal_strlit("svg");
    reveal_strlit(".svg");
    reveal_strlit(".SVG");
    assert(".jpg"@ =~= seq!['.'] + "jpg"@);
    assert(".jpeg"@ =~= seq!['.'] + "jpeg"@);
    assert(".jpe"@ =~= seq!['.'] + "jpe"@);
    assert(".jfif"@ =~= seq!['.'] + "jfif"@);
    assert(".png"@ =~= seq!['.'] + "png"@);
    assert(".apng"@ =~= seq!['.'] + "apng"@);
    assert(".gif"@ =~= seq!['.'] + "gif"@);
    assert(".webp"@ =~= seq!['.'] + "webp"@);
    assert(".heic"@ =~= seq!['.'] + "heic"@);
    assert(".heif"@ =~= seq!['.'] + "heif"@);
    assert(".avif"@ =~= seq!['.'] + "avif"@);
    assert(".svg"@ =~= seq!['.'] + "svg"@);
}

/// The literal terms of WR-5 and WR-6 as the extension a name has.
proof fn lemma_literal_terms(name: Seq<char>)
    ensures
        says_jpeg(name) <==> (found_extension(name) matches Some(word) && spec_image_format(word)
            == Some(MimeKey::Jpeg)),
        says_webp(name) <==> found_extension(name) == Some("webp"@),
        image_tail(name) == match found_extension(name) {
            Some(word) => if spec_image_format(word) is Some {
                word.len() + 1
            } else {
                0
            },
            None => 0,
        },
{
    hide(ends_in);
    hide(found_extension);
    lemma_words();
    lemma_ends(name, "jpg"@, ".jpg"@, ".JPG"@);
    lemma_ends(name, "jpeg"@, ".jpeg"@, ".JPEG"@);
    lemma_ends(name, "jpe"@, ".jpe"@, ".JPE"@);
    lemma_ends(name, "jfif"@, ".jfif"@, ".JFIF"@);
    lemma_ends(name, "png"@, ".png"@, ".PNG"@);
    lemma_ends(name, "apng"@, ".apng"@, ".APNG"@);
    lemma_ends(name, "gif"@, ".gif"@, ".GIF"@);
    lemma_ends(name, "webp"@, ".webp"@, ".WEBP"@);
    lemma_ends(name, "heic"@, ".heic"@, ".HEIC"@);
    lemma_ends(name, "heif"@, ".heif"@, ".HEIF"@);
    lemma_ends(name, "avif"@, ".avif"@, ".AVIF"@);
    lemma_ends(name, "svg"@, ".svg"@, ".SVG"@);
    reveal_strlit("jpg");
    reveal_strlit("jpeg");
    reveal_strlit("jpe");
    reveal_strlit("jfif");
    reveal_strlit("png");
    reveal_strlit("apng");
    reveal_strlit("gif");
    reveal_strlit("webp");
    reveal_strlit("heic");
    reveal_strlit("heif");
    reveal_strlit("avif");
    reveal_strlit("svg");
}

/// The extensions of AT-1 are small letters and digits.
proof fn lemma_extensions_are_plain(mime: MimeKey)
    ensures
        is_plain(spec_extension(mime)),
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

/// A name with a type's extension put at its end has that extension.
proof fn lemma_dotted(stem: Seq<char>, sent_as: MimeKey)
    ensures
        spec_last_stop(stem + spec_dotted(sent_as)) == Some(stem.len() as int),
        found_extension(stem + spec_dotted(sent_as)) == Some(spec_extension(sent_as)),
{
    lemma_extensions_are_plain(sent_as);
    lemma_joined(stem, spec_extension(sent_as), spec_extension(sent_as));
}

/// The literal terms of [`kept_name`]'s contract, of the name the
/// specification gives.
proof fn lemma_kept(original: Seq<char>, sent_as: MimeKey)
    ensures
        ({
            let name = spec_kept_name(original, sent_as);
            &&& name.len() == 0 <==> original.len() == 0
            &&& sent_as is Jpeg && original.len() > 0 ==> says_jpeg(name)
            &&& sent_as is Webp && original.len() > 0 ==> says_webp(name)
            &&& sent_as is Jpeg ==> (name == original <==> original.len() == 0 || says_jpeg(
                original,
            ))
            &&& sent_as is Webp ==> (name == original <==> original.len() == 0 || says_webp(
                original,
            ))
            &&& name != original ==> name == original.subrange(
                0,
                original.len() - image_tail(original),
            ).push('.') + spec_extension(sent_as)
        }),
{
    hide(says_jpeg);
    hide(says_webp);
    hide(image_tail);
    hide(spec_last_stop);
    let name = spec_kept_name(original, sent_as);
    lemma_literal_terms(original);
    lemma_literal_terms(name);
    lemma_last_stop(original);
    let stem = original.subrange(0, original.len() - image_tail(original));
    lemma_dotted(stem, sent_as);
    if name != original {
        assert(name =~= stem + spec_dotted(sent_as));
    }
}

/// The name kept of a stem, a full stop and what follows it, `word` being
/// that in small letters.
proof fn lemma_kept_of(
    name: Seq<char>,
    stem: Seq<char>,
    given: Seq<char>,
    word: Seq<char>,
    sent_as: MimeKey,
)
    requires
        name =~= stem + (seq!['.'] + given),
        is_written(given, word),
    ensures
        spec_kept_name(name, sent_as) == if word == spec_extension(sent_as) || spec_image_format(
            word,
        ) == Some(sent_as) {
            name
        } else if spec_image_format(word) is Some {
            stem + spec_dotted(sent_as)
        } else {
            name + spec_dotted(sent_as)
        },
{
    lemma_joined(stem, given, word);
}

/// The name kept of a stem and an image extension with its full stop.
proof fn lemma_kept_image(
    stem: Seq<char>,
    word: Seq<char>,
    small: Seq<char>,
    capital: Seq<char>,
    sent_as: MimeKey,
)
    requires
        is_spelt(word, small, capital),
        spec_image_format(word) is Some,
    ensures
        spec_kept_name(stem + small, sent_as) == if word == spec_extension(sent_as)
            || spec_image_format(word) == Some(sent_as) {
            stem + small
        } else {
            stem + spec_dotted(sent_as)
        },
{
    lemma_kept_of(stem + small, stem, word, word, sent_as);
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

/// Clearing twice is clearing once: the alpha a sample is judged by stays.
proof fn lemma_cleared_twice(samples: Seq<u8>)
    ensures
        spec_cleared(spec_cleared(samples)) == spec_cleared(samples),
{
    let cleared = spec_cleared(samples);
    assert forall|i: int| 0 <= i < samples.len() implies spec_written_sample(cleared, i)
        == cleared[i] by {
        let alpha = i - i % 4 + 3;
        if alpha < samples.len() {
            assert(cleared[alpha] == samples[alpha]);
        }
    }
    assert(spec_cleared(cleared) =~= cleared);
}

/// A picture without a transparent pixel is left as it is.
proof fn lemma_opaque_stays(samples: Seq<u8>)
    ensures
        spec_cleared(samples) != samples ==> spec_transparent(samples),
{
    if !spec_transparent(samples) {
        assert(spec_cleared(samples) =~= samples);
    }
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
    let cleared = spec_cleared(samples);
    if spec_transparent(samples) {
        let i = choose|i: int| 0 <= i < samples.len() && i % 4 == 3 && #[trigger] samples[i] != 255;
        assert(cleared[i] != 255);
    }
    lemma_cleared_twice(samples);
    lemma_opaque_stays(samples);
}

/// One sample of a picture in two parts, the first of whole pixels, is
/// written as its own part has it written.
proof fn lemma_sample_in_its_part(first: Seq<u8>, second: Seq<u8>, i: int)
    requires
        first.len() % 4 == 0,
        0 <= i < first.len() + second.len(),
    ensures
        spec_written_sample(first + second, i) == if i < first.len() {
            spec_written_sample(first, i)
        } else {
            spec_written_sample(second, i - first.len())
        },
{
    let whole = first + second;
    let n = first.len() as int;
    let alpha = i - i % 4 + 3;
    if i < n {
        assert(alpha < n);
        assert(whole[alpha] == first[alpha]);
        assert(whole[i] == first[i]);
    } else {
        assert((i - n) % 4 == i % 4);
        assert(whole[i] == second[i - n]);
        if alpha < whole.len() {
            assert(whole[alpha] == second[alpha - n]);
        }
    }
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
    let whole = first + second;
    let n = first.len() as int;
    let parts = spec_cleared(first) + spec_cleared(second);
    assert forall|i: int| 0 <= i < whole.len() implies spec_cleared(whole)[i] == parts[i] by {
        lemma_sample_in_its_part(first, second, i);
    }
    assert(spec_cleared(whole) =~= parts);
    if spec_transparent(first) {
        let i = choose|i: int| 0 <= i < first.len() && i % 4 == 3 && #[trigger] first[i] != 255;
        assert(whole[i] != 255);
    }
    if spec_transparent(second) {
        let i = choose|i: int| 0 <= i < second.len() && i % 4 == 3 && #[trigger] second[i] != 255;
        assert(whole[n + i] != 255);
    }
    if spec_transparent(whole) {
        let i = choose|i: int| 0 <= i < whole.len() && i % 4 == 3 && #[trigger] whole[i] != 255;
        if i < n {
            assert(first[i] != 255);
        } else {
            assert(second[i - n] != 255);
        }
    }
}

/// A neutral name has the extension of its type, and says so.
proof fn lemma_neutral(stem: Seq<char>, mime: MimeKey)
    ensures
        mime is Jpeg ==> says_jpeg(stem.push('.') + spec_extension(mime)),
        mime is Webp ==> says_webp(stem.push('.') + spec_extension(mime)),
{
    let name = stem.push('.') + spec_extension(mime);
    assert(name =~= stem + spec_dotted(mime));
    lemma_dotted(stem, mime);
    lemma_literal_terms(name);
}

/// WR-4. The name a re-encoded picture is sent under says the format that is
/// sent, whichever way the user has it named, whatever bytes were drawn,
/// whatever the hash and whatever the original name is, an empty one
/// included: [`super::naming`] is given the kept name as the original one.
/// Where a source is absent there may be no name at all (AT-46).
pub proof fn lemma_wr4_the_name_sent_says_the_format(
    mode: NameMode,
    drawn: Option<Seq<u8>>,
    hash: Option<Seq<u8>>,
    original: Seq<char>,
)
    ensures
        spec_name_from(
            mode,
            drawn,
            hash,
            spec_kept_name(original, MimeKey::Jpeg),
            Sniffed { stem: Stem::Image, mime: Some(MimeKey::Jpeg) },
        ) matches Some(name) ==> says_jpeg(name),
        spec_name_from(
            mode,
            drawn,
            hash,
            spec_kept_name(original, MimeKey::Webp),
            Sniffed { stem: Stem::Image, mime: Some(MimeKey::Webp) },
        ) matches Some(name) ==> says_webp(name),
{
    lemma_kept(original, MimeKey::Jpeg);
    lemma_kept(original, MimeKey::Webp);
    let stem = spec_stem(Stem::Image);
    lemma_neutral(stem, MimeKey::Jpeg);
    lemma_neutral(stem, MimeKey::Webp);
    if let Some(bytes) = drawn {
        lemma_neutral(spec_hex(bytes), MimeKey::Jpeg);
        lemma_neutral(spec_hex(bytes), MimeKey::Webp);
    }
    if let Some(digest) = hash {
        lemma_neutral(spec_hex(digest.subrange(0, 8)), MimeKey::Jpeg);
        lemma_neutral(spec_hex(digest.subrange(0, 8)), MimeKey::Webp);
    }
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
    lemma_dotted(original, sent_as);
    if let Some(at) = spec_last_stop(original) {
        lemma_dotted(original.subrange(0, at), sent_as);
    }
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
        spec_kept_name(stem + ".svg"@, MimeKey::Jpeg) == stem + ".jpg"@,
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
        spec_kept_name(stem + ".svg"@, MimeKey::Webp) == stem + ".webp"@,
{
    lemma_words();
    lemma_kept_image(stem, "jpg"@, ".jpg"@, ".JPG"@, MimeKey::Jpeg);
    lemma_kept_image(stem, "jpg"@, ".jpg"@, ".JPG"@, MimeKey::Webp);
    lemma_kept_image(stem, "jpeg"@, ".jpeg"@, ".JPEG"@, MimeKey::Jpeg);
    lemma_kept_image(stem, "jpeg"@, ".jpeg"@, ".JPEG"@, MimeKey::Webp);
    lemma_kept_image(stem, "jpe"@, ".jpe"@, ".JPE"@, MimeKey::Jpeg);
    lemma_kept_image(stem, "jpe"@, ".jpe"@, ".JPE"@, MimeKey::Webp);
    lemma_kept_image(stem, "jfif"@, ".jfif"@, ".JFIF"@, MimeKey::Jpeg);
    lemma_kept_image(stem, "jfif"@, ".jfif"@, ".JFIF"@, MimeKey::Webp);
    lemma_kept_image(stem, "png"@, ".png"@, ".PNG"@, MimeKey::Jpeg);
    lemma_kept_image(stem, "png"@, ".png"@, ".PNG"@, MimeKey::Webp);
    lemma_kept_image(stem, "apng"@, ".apng"@, ".APNG"@, MimeKey::Jpeg);
    lemma_kept_image(stem, "apng"@, ".apng"@, ".APNG"@, MimeKey::Webp);
    lemma_kept_image(stem, "gif"@, ".gif"@, ".GIF"@, MimeKey::Jpeg);
    lemma_kept_image(stem, "gif"@, ".gif"@, ".GIF"@, MimeKey::Webp);
    lemma_kept_image(stem, "webp"@, ".webp"@, ".WEBP"@, MimeKey::Jpeg);
    lemma_kept_image(stem, "webp"@, ".webp"@, ".WEBP"@, MimeKey::Webp);
    lemma_kept_image(stem, "heic"@, ".heic"@, ".HEIC"@, MimeKey::Jpeg);
    lemma_kept_image(stem, "heic"@, ".heic"@, ".HEIC"@, MimeKey::Webp);
    lemma_kept_image(stem, "heif"@, ".heif"@, ".HEIF"@, MimeKey::Jpeg);
    lemma_kept_image(stem, "heif"@, ".heif"@, ".HEIF"@, MimeKey::Webp);
    lemma_kept_image(stem, "avif"@, ".avif"@, ".AVIF"@, MimeKey::Jpeg);
    lemma_kept_image(stem, "avif"@, ".avif"@, ".AVIF"@, MimeKey::Webp);
    lemma_kept_image(stem, "svg"@, ".svg"@, ".SVG"@, MimeKey::Jpeg);
    lemma_kept_image(stem, "svg"@, ".svg"@, ".SVG"@, MimeKey::Webp);
}

/// WR-7. A name without a full stop gets the extension, whatever it says.
pub proof fn lemma_wr7_a_name_without_a_full_stop(name: Seq<char>, sent_as: MimeKey)
    requires
        name.len() > 0,
        forall|i: int| 0 <= i < name.len() ==> #[trigger] name[i] != '.',
    ensures
        spec_kept_name(name, sent_as) == name.push('.') + spec_extension(sent_as),
{
    lemma_last_stop(name);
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
    reveal_strlit("Notes v1.2");
    reveal_strlit("Notes v1");
    reveal_strlit("2");
    reveal_strlit("screenshot.png");
    reveal_strlit("screenshot");
    reveal_strlit("png");
    reveal_strlit("Photo.PnG");
    reveal_strlit("Photo");
    reveal_strlit("PnG");
    reveal_strlit("Photo.JPG");
    reveal_strlit("JPG");
    reveal_strlit("jpg");
    reveal_strlit("Photo.JPeG");
    reveal_strlit("JPeG");
    reveal_strlit("jpeg");
    reveal_strlit("archive.zip");
    reveal_strlit("archive");
    reveal_strlit("zip");
    reveal_strlit("scan.bmp");
    reveal_strlit("scan");
    reveal_strlit("bmp");
    reveal_strlit("a.png.png");
    reveal_strlit("a.png");
    reveal_strlit("a.png.jpg");
    reveal_strlit("a.png.");
    reveal_strlit("");
    reveal_strlit("a.png ");
    reveal_strlit("a");
    reveal_strlit("png ");
    reveal_strlit("a.pngs");
    reveal_strlit("pngs");
    reveal_strlit("apng");
    reveal_strlit(".png");
    reveal_strlit(".jpg");
    reveal_strlit(".");
    reveal_strlit("Notes v1.2.jpg");
    reveal_strlit("screenshot.jpg");
    reveal_strlit("screenshot.webp");
    reveal_strlit("Photo.jpg");
    reveal_strlit("Photo.webp");
    reveal_strlit("archive.zip.webp");
    reveal_strlit("scan.bmp.jpg");
    reveal_strlit("a.png..jpg");
    reveal_strlit("a.png .jpg");
    reveal_strlit("a.pngs.jpg");
    reveal_strlit("apng.jpg");
    reveal_strlit("jpg.jpg");
    reveal_strlit("..jpg");
    reveal_strlit("webp");
    lemma_kept_of("Notes v1.2"@, "Notes v1"@, "2"@, "2"@, MimeKey::Jpeg);
    lemma_kept_of("screenshot.png"@, "screenshot"@, "png"@, "png"@, MimeKey::Jpeg);
    lemma_kept_of("screenshot.png"@, "screenshot"@, "png"@, "png"@, MimeKey::Webp);
    lemma_kept_of("Photo.PnG"@, "Photo"@, "PnG"@, "png"@, MimeKey::Jpeg);
    lemma_kept_of("Photo.JPG"@, "Photo"@, "JPG"@, "jpg"@, MimeKey::Jpeg);
    lemma_kept_of("Photo.JPeG"@, "Photo"@, "JPeG"@, "jpeg"@, MimeKey::Jpeg);
    lemma_kept_of("Photo.JPeG"@, "Photo"@, "JPeG"@, "jpeg"@, MimeKey::Webp);
    lemma_kept_of("archive.zip"@, "archive"@, "zip"@, "zip"@, MimeKey::Webp);
    lemma_kept_of("scan.bmp"@, "scan"@, "bmp"@, "bmp"@, MimeKey::Jpeg);
    lemma_kept_of("a.png.png"@, "a.png"@, "png"@, "png"@, MimeKey::Jpeg);
    lemma_kept_of("a.png.jpg"@, "a.png"@, "jpg"@, "jpg"@, MimeKey::Jpeg);
    lemma_kept_of("a.png."@, "a.png"@, ""@, ""@, MimeKey::Jpeg);
    lemma_kept_of("a.png "@, "a"@, "png "@, "png "@, MimeKey::Jpeg);
    lemma_kept_of("a.pngs"@, "a"@, "pngs"@, "pngs"@, MimeKey::Jpeg);
    lemma_wr7_a_name_without_a_full_stop("apng"@, MimeKey::Jpeg);
    lemma_wr7_a_name_without_a_full_stop("jpg"@, MimeKey::Jpeg);
    lemma_kept_of(".png"@, ""@, "png"@, "png"@, MimeKey::Jpeg);
    lemma_kept_of(".jpg"@, ""@, "jpg"@, "jpg"@, MimeKey::Jpeg);
    lemma_kept_of("."@, ""@, ""@, ""@, MimeKey::Jpeg);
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
    reveal_strlit("a.apng");
    reveal_strlit("a");
    reveal_strlit("apng");
    reveal_strlit("a.jfif");
    reveal_strlit("jfif");
    reveal_strlit("a.GIF");
    reveal_strlit("GIF");
    reveal_strlit("gif");
    reveal_strlit("a.HEIF");
    reveal_strlit("HEIF");
    reveal_strlit("heif");
    reveal_strlit("a.heif");
    reveal_strlit("a.MP4");
    reveal_strlit("MP4");
    reveal_strlit("mp4");
    reveal_strlit("a.gif");
    reveal_strlit("a.mp4");
    reveal_strlit("a.png");
    reveal_strlit("a.avif");
    reveal_strlit("a.mp4.webm");
    reveal_strlit("a.pdf");
    reveal_strlit("png");
    reveal_strlit("heic");
    reveal_strlit("avif");
    reveal_strlit("webm");
    reveal_strlit("pdf");
    lemma_kept_of("a.apng"@, "a"@, "apng"@, "apng"@, MimeKey::Png);
    lemma_kept_of("a.jfif"@, "a"@, "jfif"@, "jfif"@, MimeKey::Png);
    lemma_kept_of("a.GIF"@, "a"@, "GIF"@, "gif"@, MimeKey::Gif);
    lemma_kept_of("a.HEIF"@, "a"@, "HEIF"@, "heif"@, MimeKey::Heic);
    lemma_kept_of("a.heif"@, "a"@, "heif"@, "heif"@, MimeKey::Avif);
    lemma_kept_of("a.MP4"@, "a"@, "MP4"@, "mp4"@, MimeKey::Mp4);
    lemma_kept_of("a.gif"@, "a"@, "gif"@, "gif"@, MimeKey::Mp4);
    lemma_kept_of("a.mp4"@, "a"@, "mp4"@, "mp4"@, MimeKey::Webm);
    lemma_wr7_a_name_without_a_full_stop("a"@, MimeKey::Pdf);
}

/// WR-4 to WR-7 for an SVG (D1375): one sent as the picture of it is called after
/// the picture, which is a WebP with or without a transparent pixel (AT-32), one
/// sent as an SVG stays called one, and `svgz` is not the extension of an SVG.
pub proof fn lemma_wr6_an_svg_in_values(transparent: bool)
    ensures
        spec_encoded_as(spec_image_encoding(transparent, true)).mime == Some(MimeKey::Webp),
        spec_kept_name("logo.svg"@, MimeKey::Webp) == "logo.webp"@,
        spec_kept_name("logo.SVG"@, MimeKey::Webp) == "logo.webp"@,
        spec_kept_name("logo.SVG"@, MimeKey::Svg) == "logo.SVG"@,
        spec_kept_name("logo.png"@, MimeKey::Svg) == "logo.svg"@,
        spec_kept_name("logo.svgz"@, MimeKey::Webp) == "logo.svgz.webp"@,
{
    reveal_strlit("logo");
    reveal_strlit("svg");
    reveal_strlit("SVG");
    reveal_strlit("svgz");
    reveal_strlit("png");
    reveal_strlit("webp");
    reveal_strlit("logo.svg");
    reveal_strlit("logo.SVG");
    reveal_strlit("logo.png");
    reveal_strlit("logo.svgz");
    reveal_strlit("logo.webp");
    reveal_strlit("logo.svgz.webp");
    lemma_kept_of("logo.svg"@, "logo"@, "svg"@, "svg"@, MimeKey::Webp);
    lemma_kept_of("logo.SVG"@, "logo"@, "SVG"@, "svg"@, MimeKey::Webp);
    lemma_at32_a_drawing_is_webp(transparent);
    lemma_kept_of("logo.SVG"@, "logo"@, "SVG"@, "svg"@, MimeKey::Svg);
    lemma_kept_of("logo.png"@, "logo"@, "png"@, "png"@, MimeKey::Svg);
    lemma_kept_of("logo.svgz"@, "logo"@, "svgz"@, "svgz"@, MimeKey::Webp);
}

} // verus!
