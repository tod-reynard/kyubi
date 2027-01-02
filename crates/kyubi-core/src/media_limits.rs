// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! How large a received picture, drawing or text file may be to be shown, as
//! the user has it in the settings (D1202).
//!
//! Component 197 of [verification.md](../../../docs/verification.md), "The
//! limits of received media", properties BL-1 to BL-7, for D1202 of
//! [architecture.md](../../../docs/architecture.md#decision-records). The
//! shell resolves the six settings `messages.media_limits.*` for a room, gives
//! them to [`MediaLimits::of`] as they are, whatever a file of settings says,
//! and hands the [`MediaLimits`] to every function that compares a size with
//! one of them: [`crate::egress::preview_fetch`],
//! [`crate::egress::preview_limit`] and [`crate::egress::preview_over`],
//! [`crate::received::image_fetch`] and [`crate::received::image_kept`],
//! [`crate::text_file::text_fetch`] and [`crate::text_file::text_kept`],
//! [`crate::animation::file_step`],
//! [`crate::decoding::drawing::request_drawing`] and
//! [`crate::decoding::code_block::draws_block`].
//!
//! Where there are no settings to read, [`MediaLimits::defaults`] has what
//! holds then. The ranges and the defaults of the settings are the constants
//! here, for the settings' schema too. Each least value is 1.
use vstd::prelude::*;

#[cfg(verus_only)]
use crate::decoding::MOST_FILE_BYTES;

verus! {

/// BL-4. `messages.media_limits.auto_mb` without a setting.
pub const AUTO_MB: u32 = 8;

/// BL-4. `messages.media_limits.largest_mb` without a setting.
pub const LARGEST_MB: u32 = 64;

/// BL-4. `messages.media_limits.svg_mb` without a setting.
pub const SVG_MB: u32 = 1;

/// BL-4. `messages.media_limits.svg_seconds` without a setting.
pub const SVG_SECONDS: u32 = 2;

/// BL-4. `messages.media_limits.text_preview_kb` without a setting.
pub const TEXT_PREVIEW_KB: u32 = 256;

/// BL-4. `messages.media_limits.text_mb` without a setting.
pub const TEXT_MB: u32 = 4;

/// BL-1. The most that `auto_mb` and `largest_mb` count: 256. Such a file
/// and the 512 MiB that the decoders may take beside it are all that fits in the
/// 768 MiB of a decoding process (D850). It is under
/// [`crate::decoding::MOST_FILE_BYTES`].
pub const MOST_PICTURE_MB: u32 = 256;

/// BL-1. The most that `svg_mb` counts.
pub const MOST_SVG_MB: u32 = 16;

/// BL-1. The most that `svg_seconds` counts.
pub const MOST_SVG_SECONDS: u32 = 30;

/// BL-1. The most that `text_preview_kb` counts.
pub const MOST_TEXT_PREVIEW_KB: u32 = 4_096;

/// BL-1. The most that `text_mb` counts.
pub const MOST_TEXT_MB: u32 = 64;

/// BL-1. What a number of a setting counts as that goes from 1 to `most`.
pub closed spec fn spec_counts_as(number: u32, most: u32) -> int {
    if number == 0 {
        1
    } else if number > most {
        most as int
    } else {
        number as int
    }
}

/// BL-3. The smaller of two limits.
pub closed spec fn spec_smaller(one: int, other: int) -> int {
    if one <= other {
        one
    } else {
        other
    }
}

/// BL-1. A setting's number, held to its range from 1 to `most`.
fn counts_as(number: u32, most: u32) -> (r: u32)
    requires
        most >= 1,
    ensures
        r == spec_counts_as(number, most),
        1 <= r <= most,
{
    if number == 0 {
        1
    } else if number > most {
        most
    } else {
        number
    }
}

/// BL-3. The smaller of two limits.
fn smaller(one: u64, other: u64) -> (r: u64)
    ensures
        r == spec_smaller(one as int, other as int),
{
    if one <= other {
        one
    } else {
        other
    }
}

/// BL-1 to BL-3. The limits that six numbers of settings stand for.
pub closed spec fn spec_media_limits(numbers: MediaNumbers) -> MediaLimits {
    let largest = spec_counts_as(numbers.largest_mb, MOST_PICTURE_MB) * 1024 * 1024;
    let auto = spec_counts_as(numbers.auto_mb, MOST_PICTURE_MB) * 1024 * 1024;
    let text = spec_counts_as(numbers.text_mb, MOST_TEXT_MB) * 1024 * 1024;
    let preview = spec_counts_as(numbers.text_preview_kb, MOST_TEXT_PREVIEW_KB) * 1024;
    MediaLimits {
        auto: spec_smaller(auto, largest) as u64,
        largest: largest as u64,
        svg: (spec_counts_as(numbers.svg_mb, MOST_SVG_MB) * 1024 * 1024) as u64,
        svg_ms: (spec_counts_as(numbers.svg_seconds, MOST_SVG_SECONDS) * 1000) as u64,
        text_preview: spec_smaller(preview, text) as u64,
        text: text as u64,
    }
}

/// BL-4. The limits where no setting says anything.
pub closed spec fn spec_default_limits() -> MediaLimits {
    spec_media_limits(
        MediaNumbers {
            auto_mb: AUTO_MB,
            largest_mb: LARGEST_MB,
            svg_mb: SVG_MB,
            svg_seconds: SVG_SECONDS,
            text_preview_kb: TEXT_PREVIEW_KB,
            text_mb: TEXT_MB,
        },
    )
}

/// The six settings `messages.media_limits.*` of one room, as the resolver gives
/// them. Any number may stand in each.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct MediaNumbers {
    /// `auto_mb`: a picture or an animation that loads without a click.
    pub auto_mb: u32,
    /// `largest_mb`: one that loads on a click, and one in the viewer.
    pub largest_mb: u32,
    /// `svg_mb`: an SVG picture, as it was sent.
    pub svg_mb: u32,
    /// `svg_seconds`: how long one SVG picture may be drawn.
    pub svg_seconds: u32,
    /// `text_preview_kb`: a text file whose beginning the timeline shows.
    pub text_preview_kb: u32,
    /// `text_mb`: a text file that the viewer shows.
    pub text_mb: u32,
}

/// What a received file may have to be shown, in bytes, and how long a drawing
/// may take, in milliseconds. Only [`MediaLimits::of`] and
/// [`MediaLimits::defaults`] make one, so every one is within the core's
/// ceilings (BL-1) and in order (BL-3).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct MediaLimits {
    auto: u64,
    largest: u64,
    svg: u64,
    svg_ms: u64,
    text_preview: u64,
    text: u64,
}

impl MediaLimits {
    /// BL-2. The most bytes of a picture that loads without a click.
    pub closed spec fn spec_auto_bytes(self) -> u64 {
        self.auto
    }

    /// BL-2. The most bytes of a picture that is shown at all.
    pub closed spec fn spec_largest_bytes(self) -> u64 {
        self.largest
    }

    /// BL-2. The most bytes of a drawing.
    pub closed spec fn spec_svg_bytes(self) -> u64 {
        self.svg
    }

    /// BL-2. The most milliseconds for a drawing.
    pub closed spec fn spec_svg_ms(self) -> u64 {
        self.svg_ms
    }

    /// BL-2. The most bytes of a text file that is shown in the timeline.
    pub closed spec fn spec_text_preview_bytes(self) -> u64 {
        self.text_preview
    }

    /// BL-2. The most bytes of a text file that is shown at all.
    pub closed spec fn spec_text_bytes(self) -> u64 {
        self.text
    }

    /// BL-1, BL-3. The ranges and the order, in literal terms. It is open, since
    /// the lemmas of other modules ask it of the limits they speak of.
    pub open spec fn spec_in_bounds(self) -> bool {
        &&& 1_048_576 <= self.spec_auto_bytes() <= self.spec_largest_bytes() <= 268_435_456
        &&& 1_048_576 <= self.spec_svg_bytes() <= 16_777_216
        &&& 1_000 <= self.spec_svg_ms() <= 30_000
        &&& 1_024 <= self.spec_text_preview_bytes() <= 4_194_304
        &&& 1_048_576 <= self.spec_text_bytes() <= 67_108_864
        &&& self.spec_text_preview_bytes() <= self.spec_text_bytes()
    }

    /// BL-5. Whether none of these limits is over the other's.
    pub open spec fn spec_nowhere_over(self, other: MediaLimits) -> bool {
        &&& self.spec_auto_bytes() <= other.spec_auto_bytes()
        &&& self.spec_largest_bytes() <= other.spec_largest_bytes()
        &&& self.spec_svg_bytes() <= other.spec_svg_bytes()
        &&& self.spec_svg_ms() <= other.spec_svg_ms()
        &&& self.spec_text_preview_bytes() <= other.spec_text_preview_bytes()
        &&& self.spec_text_bytes() <= other.spec_text_bytes()
    }

    /// BL-1, BL-3. There are no others.
    #[verifier::type_invariant]
    spec fn held(self) -> bool {
        self.spec_in_bounds()
    }

    /// The limits for six numbers as settings give them.
    ///
    /// - BL-1: each is held to its range first: below 1 it counts as 1, and above
    ///   its ceiling as the ceiling.
    /// - BL-2: 1 MB is 1,048,576 bytes, 1 KB is 1,024 and 1 second 1,000
    ///   milliseconds.
    /// - BL-3: where the limit for a picture that loads by itself would be over
    ///   the one for any picture, the latter counts for both, and so it is with
    ///   the two of text files. The larger of each pair is never changed by the
    ///   other.
    /// - BL-7: no precondition, never panics, never overflows.
    pub fn of(numbers: MediaNumbers) -> (limits: MediaLimits)
        ensures
            limits == spec_media_limits(numbers),
            limits.spec_in_bounds(),
            // BL-1, BL-2. The four that follow no other, case by case.
            numbers.largest_mb == 0 ==> limits.spec_largest_bytes() == 1_048_576,
            1 <= numbers.largest_mb <= 256 ==> limits.spec_largest_bytes() == numbers.largest_mb
                * 1_048_576,
            numbers.largest_mb > 256 ==> limits.spec_largest_bytes() == 268_435_456,
            numbers.svg_mb == 0 ==> limits.spec_svg_bytes() == 1_048_576,
            1 <= numbers.svg_mb <= 16 ==> limits.spec_svg_bytes() == numbers.svg_mb * 1_048_576,
            numbers.svg_mb > 16 ==> limits.spec_svg_bytes() == 16_777_216,
            numbers.svg_seconds == 0 ==> limits.spec_svg_ms() == 1_000,
            1 <= numbers.svg_seconds <= 30 ==> limits.spec_svg_ms() == numbers.svg_seconds * 1_000,
            numbers.svg_seconds > 30 ==> limits.spec_svg_ms() == 30_000,
            numbers.text_mb == 0 ==> limits.spec_text_bytes() == 1_048_576,
            1 <= numbers.text_mb <= 64 ==> limits.spec_text_bytes() == numbers.text_mb * 1_048_576,
            numbers.text_mb > 64 ==> limits.spec_text_bytes() == 67_108_864,
            // BL-3. The other two, by the settings' own numbers.
            numbers.auto_mb == 0 ==> limits.spec_auto_bytes() == 1_048_576,
            1 <= numbers.auto_mb <= 256 && numbers.auto_mb <= numbers.largest_mb
                ==> limits.spec_auto_bytes() == numbers.auto_mb * 1_048_576,
            numbers.auto_mb > 256 || numbers.auto_mb >= numbers.largest_mb
                ==> limits.spec_auto_bytes() == limits.spec_largest_bytes(),
            numbers.text_preview_kb == 0 ==> limits.spec_text_preview_bytes() == 1_024,
            1 <= numbers.text_preview_kb <= 4_096 && numbers.text_preview_kb * 1_024
                <= limits.spec_text_bytes() ==> limits.spec_text_preview_bytes()
                == numbers.text_preview_kb * 1_024,
            numbers.text_preview_kb * 1_024 > limits.spec_text_bytes() && numbers.text_mb < 4
                ==> limits.spec_text_preview_bytes() == limits.spec_text_bytes(),
            numbers.text_preview_kb > 4_096 && numbers.text_mb >= 4
                ==> limits.spec_text_preview_bytes() == 4_194_304,
    {
        let largest = u64::from(counts_as(numbers.largest_mb, MOST_PICTURE_MB)) * 1024 * 1024;
        let auto = u64::from(counts_as(numbers.auto_mb, MOST_PICTURE_MB)) * 1024 * 1024;
        let text = u64::from(counts_as(numbers.text_mb, MOST_TEXT_MB)) * 1024 * 1024;
        let preview = u64::from(counts_as(numbers.text_preview_kb, MOST_TEXT_PREVIEW_KB)) * 1024;
        MediaLimits {
            auto: smaller(auto, largest),
            largest,
            svg: u64::from(counts_as(numbers.svg_mb, MOST_SVG_MB)) * 1024 * 1024,
            svg_ms: u64::from(counts_as(numbers.svg_seconds, MOST_SVG_SECONDS)) * 1000,
            text_preview: smaller(preview, text),
            text,
        }
    }

    /// The limits where no setting says anything, or none can be read.
    ///
    /// - BL-4: what [`MediaLimits::of`] makes of the six default numbers.
    /// - BL-7: no precondition, never panics.
    pub fn defaults() -> (limits: MediaLimits)
        ensures
            limits == spec_default_limits(),
            // BL-4. In literal terms: 8 MiB, 64 MiB, 1 MiB, two seconds,
            // 256 KiB and 4 MiB.
            limits.spec_auto_bytes() == 8_388_608,
            limits.spec_largest_bytes() == 67_108_864,
            limits.spec_svg_bytes() == 1_048_576,
            limits.spec_svg_ms() == 2_000,
            limits.spec_text_preview_bytes() == 262_144,
            limits.spec_text_bytes() == 4_194_304,
    {
        MediaLimits::of(
            MediaNumbers {
                auto_mb: AUTO_MB,
                largest_mb: LARGEST_MB,
                svg_mb: SVG_MB,
                svg_seconds: SVG_SECONDS,
                text_preview_kb: TEXT_PREVIEW_KB,
                text_mb: TEXT_MB,
            },
        )
    }

    /// The most bytes of a picture or an animation that loads without a click.
    ///
    /// BL-3: never more than [`MediaLimits::largest_bytes`]. BL-7: no
    /// precondition, never panics.
    pub fn auto_bytes(&self) -> (bytes: u64)
        ensures
            bytes == self.spec_auto_bytes(),
            1_048_576 <= bytes <= self.spec_largest_bytes(),
    {
        proof {
            use_type_invariant(self);
        }
        self.auto
    }

    /// The most bytes of a picture or an animation that loads on a click, and of
    /// one in the viewer.
    ///
    /// BL-1: never more than 256 MiB. BL-7: no precondition, never panics.
    pub fn largest_bytes(&self) -> (bytes: u64)
        ensures
            bytes == self.spec_largest_bytes(),
            1_048_576 <= bytes <= 268_435_456,
            self.spec_auto_bytes() <= bytes,
    {
        proof {
            use_type_invariant(self);
        }
        self.largest
    }

    /// The most bytes of a drawing, as it was sent.
    ///
    /// BL-1: never more than 16 MiB. BL-7: no precondition, never panics.
    pub fn svg_bytes(&self) -> (bytes: u64)
        ensures
            bytes == self.spec_svg_bytes(),
            1_048_576 <= bytes <= 16_777_216,
    {
        proof {
            use_type_invariant(self);
        }
        self.svg
    }

    /// How many milliseconds one drawing may take.
    ///
    /// BL-1: from one second to thirty. BL-7: no precondition, never panics.
    pub fn svg_ms(&self) -> (limit: u64)
        ensures
            limit == self.spec_svg_ms(),
            1_000 <= limit <= 30_000,
    {
        proof {
            use_type_invariant(self);
        }
        self.svg_ms
    }

    /// The most bytes of a text file whose beginning the timeline shows.
    ///
    /// BL-3: never more than [`MediaLimits::text_bytes`]. BL-7: no precondition,
    /// never panics.
    pub fn text_preview_bytes(&self) -> (bytes: u64)
        ensures
            bytes == self.spec_text_preview_bytes(),
            1_024 <= bytes <= 4_194_304,
            bytes <= self.spec_text_bytes(),
    {
        proof {
            use_type_invariant(self);
        }
        self.text_preview
    }

    /// The most bytes of a text file that the viewer shows.
    ///
    /// BL-1: never more than 64 MiB. BL-7: no precondition, never panics.
    pub fn text_bytes(&self) -> (bytes: u64)
        ensures
            bytes == self.spec_text_bytes(),
            1_048_576 <= bytes <= 67_108_864,
            self.spec_text_preview_bytes() <= bytes,
    {
        proof {
            use_type_invariant(self);
        }
        self.text
    }
}

/// BL-4. The defaults in values, and that they are limits like any other. The
/// modules that compare with one call it for what their own values rest on.
pub proof fn lemma_bl4_the_defaults_in_values()
    ensures
        ({
            let limits = spec_default_limits();
            &&& limits.spec_in_bounds()
            &&& limits.spec_auto_bytes() == 8_388_608
            &&& limits.spec_largest_bytes() == 67_108_864
            &&& limits.spec_svg_bytes() == 1_048_576
            &&& limits.spec_svg_ms() == 2_000
            &&& limits.spec_text_preview_bytes() == 262_144
            &&& limits.spec_text_bytes() == 4_194_304
        }),
{
}

/// BL-1 to BL-3, in values, as auto, largest, drawing, milliseconds, preview and
/// text: the least of each setting and the most of it, one less than that and one
/// more, and as much as fits a number; a picture that loads by itself over, at and
/// under the largest; and a preview of a text over and under what the viewer shows.
pub proof fn lemma_bl2_limits_in_values()
    ensures
        ({
            let of = |
                auto_mb: u32,
                largest_mb: u32,
                svg_mb: u32,
                svg_seconds: u32,
                kb: u32,
                mb: u32,
            |
                {
                    let limits = spec_media_limits(
                        MediaNumbers {
                            auto_mb,
                            largest_mb,
                            svg_mb,
                            svg_seconds,
                            text_preview_kb: kb,
                            text_mb: mb,
                        },
                    );
                    (
                        limits.spec_auto_bytes(),
                        limits.spec_largest_bytes(),
                        limits.spec_svg_bytes(),
                        limits.spec_svg_ms(),
                        limits.spec_text_preview_bytes(),
                        limits.spec_text_bytes(),
                    )
                };
            let most = u32::MAX;
            // The ends of every range.
            &&& of(1, 1, 1, 1, 1, 1) == (
                1_048_576u64,
                1_048_576u64,
                1_048_576u64,
                1_000u64,
                1_024u64,
                1_048_576u64,
            )
            &&& of(0, 0, 0, 0, 0, 0) == of(1, 1, 1, 1, 1, 1)
            &&& of(256, 256, 16, 30, 4_096, 64) == (
                268_435_456u64,
                268_435_456u64,
                16_777_216u64,
                30_000u64,
                4_194_304u64,
                67_108_864u64,
            )
            &&& of(255, 256, 15, 29, 4_095, 64) == (
                267_386_880u64,
                268_435_456u64,
                15_728_640u64,
                29_000u64,
                4_193_280u64,
                67_108_864u64,
            )
            &&& of(257, 257, 17, 31, 4_097, 65) == of(256, 256, 16, 30, 4_096, 64)
            &&& of(most, most, most, most, most, most) == of(
                256,
                256,
                16,
                30,
                4_096,
                64,
            )
            // What loads by itself is never over what loads on a click.
            &&& of(100, 20, 1, 2, 256, 4).0 == 20_971_520
            &&& of(100, 20, 1, 2, 256, 4).1 == 20_971_520
            &&& of(20, 20, 1, 2, 256, 4).0 == 20_971_520
            &&& of(19, 20, 1, 2, 256, 4).0 == 19_922_944
            &&& of(600, 0, 1, 2, 256, 4).0 == 1_048_576
            &&& of(0, 600, 1, 2, 256, 4).1
                == 268_435_456
            // Nor is a text's preview over what the viewer shows.
            &&& of(8, 64, 1, 2, 4_096, 1).4 == 1_048_576
            &&& of(8, 64, 1, 2, 4_096, 1).5 == 1_048_576
            &&& of(8, 64, 1, 2, 1_025, 1).4 == 1_048_576
            &&& of(8, 64, 1, 2, 1_023, 1).4 == 1_047_552
            &&& of(8, 64, 1, 2, most, 3).4 == 3_145_728
            &&& of(8, 64, 1, 2, most, 5).4 == 4_194_304
        }),
{
}

/// BL-5. A larger number of a setting lowers no limit, whatever the others are,
/// so nobody who raises one gets less for it.
pub proof fn lemma_bl5_a_larger_number_lowers_nothing(fewer: MediaNumbers, more: MediaNumbers)
    requires
        fewer.auto_mb <= more.auto_mb,
        fewer.largest_mb <= more.largest_mb,
        fewer.svg_mb <= more.svg_mb,
        fewer.svg_seconds <= more.svg_seconds,
        fewer.text_preview_kb <= more.text_preview_kb,
        fewer.text_mb <= more.text_mb,
    ensures
        spec_media_limits(fewer).spec_nowhere_over(spec_media_limits(more)),
{
}

/// BL-6. Whatever the settings say, no file is accepted that could not be handed
/// to a decoding process for its size (DC-3).
pub proof fn lemma_bl6_what_is_accepted_may_be_handed_over(numbers: MediaNumbers)
    ensures
        ({
            let limits = spec_media_limits(numbers);
            &&& limits.spec_in_bounds()
            &&& limits.spec_auto_bytes() <= MOST_FILE_BYTES
            &&& limits.spec_largest_bytes() <= MOST_FILE_BYTES
            &&& limits.spec_svg_bytes() <= MOST_FILE_BYTES
            &&& limits.spec_text_preview_bytes() <= MOST_FILE_BYTES
            &&& limits.spec_text_bytes() <= MOST_FILE_BYTES
        }),
{
}

} // verus!
