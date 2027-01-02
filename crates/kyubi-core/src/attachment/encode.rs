// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The size and the format of a re-encoded image.
//!
//! Component 17 of [verification.md](../../../../docs/verification.md),
//! properties AT-20, AT-21, AT-23 and AT-32. A still image that
//! [`super::attachment_action`] says to re-encode is decoded, turned
//! upright, converted to sRGB, and then
//! ([privacy-and-security.md](../../../../docs/privacy-and-security.md#images),
//! steps 5 and 6) scaled "to a long edge of
//! `privacy.attachments.max_dimension` (2048 px), unless the user picks
//! original quality" and encoded as "JPEG at
//! `privacy.attachments.jpeg_quality` (85) when no pixel is transparent, or
//! lossless WebP when one is" (D85, the owner's answer of 2026-12-13 to
//! Q260). A picture drawn from an SVG is a lossless WebP always (D1375).
//! Until D85 the format was AT-22's: PNG for an image with an alpha
//! channel and JPEG for one without.
//!
//! `kyubi-media` asks [`scaled_size`] for the size, resizes the decoded
//! image to exactly that width and height, asks [`image_encoding`] for the
//! format with whether a pixel it is about to write is transparent and
//! whether the image was drawn from an SVG, and
//! writes the image in the format answered. [`encoded_as`] is the type the
//! output is then sent as, which gives its neutral name (AT-1). An image for
//! which `scaled_size` answers a refusal is not encoded and not sent.
//!
//! A pixel is transparent when its alpha sample, in the eight bits it is
//! written with, is below 255. The core is given the answer and not the
//! pixels: the shell looks at the image as it will be written, after the
//! orientation, the conversion to sRGB and the resize. An image without an
//! alpha channel has no transparent pixel. The JPEG quality is the
//! setting's and no function here decides it.
//!
//! The scale keeps the long edge at the bound exactly and rounds the short
//! edge to the nearest whole pixel, a half upwards, and never to nothing.
//! The bound is the setting as it was read: a value that could not be read
//! is `None` and refuses the image, and so does 0, which is no size. Neither
//! is taken as "no limit".
#[cfg(verus_only)]
use super::spec_neutral;
use super::{MimeKey, Sniffed, Stem};
use vstd::prelude::*;

verus! {

/// AT-21. The short edge of a scaled image: the whole number nearest to
/// `short * bound / long`, a half rounded up, and at least 1.
pub closed spec fn spec_scaled_short(short: int, long: int, bound: int) -> int {
    let nearest = (2 * short * bound + long) / (2 * long);
    if nearest < 1 {
        1
    } else {
        nearest
    }
}

/// AT-20, AT-21, AT-23. The size an image is encoded at, or why it has
/// none. The first that fits: an image without pixels is refused; with
/// original quality the size is the image's own; a bound that could not be
/// read, or that is 0, refuses the image; an image within the bound keeps
/// its size; and any other image gets the bound as its long edge and
/// [`spec_scaled_short`] as its short edge.
pub closed spec fn spec_scaled_size(
    width: u32,
    height: u32,
    max_dimension: Option<u32>,
    original_quality: bool,
) -> Result<Pixels, ScaleRefusal> {
    if width == 0 || height == 0 {
        Err(ScaleRefusal::Empty)
    } else if original_quality {
        Ok(Pixels { width, height })
    } else {
        match max_dimension {
            None => Err(ScaleRefusal::Unread),
            Some(bound) => if bound == 0 {
                Err(ScaleRefusal::Zero)
            } else if width <= bound && height <= bound {
                Ok(Pixels { width, height })
            } else if width >= height {
                Ok(
                    Pixels {
                        width: bound,
                        height: spec_scaled_short(height as int, width as int, bound as int) as u32,
                    },
                )
            } else {
                Ok(
                    Pixels {
                        width: spec_scaled_short(width as int, height as int, bound as int) as u32,
                        height: bound,
                    },
                )
            },
        }
    }
}

/// AT-21, in literal terms. `scaled` is the short edge of an image of
/// `short` by `long` pixels whose long edge becomes `bound`: at least one
/// pixel, more than half a pixel's worth above nothing nearer, and, unless
/// it is the one pixel an image always keeps, no more than half a pixel
/// above `short * bound / long`. Both comparisons are multiplied through by
/// `2 * long`, so no division is written.
pub open spec fn nearest_short(scaled: int, short: int, long: int, bound: int) -> bool {
    &&& scaled >= 1
    &&& 2 * short * bound - long < 2 * scaled * long
    &&& (scaled == 1 || 2 * scaled * long <= 2 * short * bound + long)
}

/// AT-32. The format of a re-encoded image: lossless WebP when a pixel of
/// it is transparent or when it is the picture of a drawing (D1375), JPEG
/// otherwise.
pub closed spec fn spec_image_encoding(transparent: bool, drawing: bool) -> Encoding {
    if transparent || drawing {
        Encoding::Webp
    } else {
        Encoding::Jpeg
    }
}

/// AT-32. What a re-encoded image is sent as: an image of its format's own
/// type.
pub closed spec fn spec_encoded_as(encoding: Encoding) -> Sniffed {
    Sniffed {
        stem: Stem::Image,
        mime: Some(
            match encoding {
                Encoding::Jpeg => MimeKey::Jpeg,
                Encoding::Webp => MimeKey::Webp,
            },
        ),
    }
}

/// The size of an image, in pixels.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Pixels {
    /// The number of pixels in a row.
    pub width: u32,
    /// The number of rows.
    pub height: u32,
}

/// Why an image has no size to be encoded at.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ScaleRefusal {
    /// The image has no pixels: its width or its height is 0.
    Empty,
    /// `privacy.attachments.max_dimension` could not be read, and original
    /// quality was not asked for.
    Unread,
    /// `privacy.attachments.max_dimension` was read as 0, and original
    /// quality was not asked for.
    Zero,
}

/// The format a re-encoded image is written in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    /// JPEG: an image none of whose pixels is transparent.
    Jpeg,
    /// Lossless WebP: an image with a transparent pixel.
    Webp,
}

/// Decides the size a re-encoded image is encoded at. `width` and `height`
/// are the decoded image's, after its orientation was applied;
/// `max_dimension` is `privacy.attachments.max_dimension` as it was read,
/// `None` when the read failed; `original_quality` is what
/// [`super::attachment_action`] was told for the item.
///
/// - AT-20: unless original quality was asked for, neither side of the
///   answer is greater than the bound, and without a bound there is no
///   answer.
/// - AT-21: the image keeps its size exactly when original quality was
///   asked for or neither side is greater than the bound. Otherwise its
///   long edge becomes the bound and its short edge the whole number
///   nearest to `short * bound / long`, a half upwards, and at least 1.
/// - AT-23: `Empty` for an image without pixels, whatever else is given;
///   then, without original quality, `Unread` for a bound that could not be
///   read and `Zero` for a bound of 0. No precondition, no panic.
///
/// # Errors
///
/// The [`ScaleRefusal`] that says why the image is not encoded.
pub fn scaled_size(
    width: u32,
    height: u32,
    max_dimension: Option<u32>,
    original_quality: bool,
) -> (size: Result<Pixels, ScaleRefusal>)
    ensures
        size == spec_scaled_size(width, height, max_dimension, original_quality),
        // AT-23. The three refusals, each exactly when it applies.
        size == Err::<Pixels, ScaleRefusal>(ScaleRefusal::Empty) <==> width == 0 || height == 0,
        size == Err::<Pixels, ScaleRefusal>(ScaleRefusal::Unread) <==> width > 0 && height > 0
            && !original_quality && max_dimension is None,
        size == Err::<Pixels, ScaleRefusal>(ScaleRefusal::Zero) <==> width > 0 && height > 0
            && !original_quality && max_dimension == Some(0u32),
        size matches Ok(to) ==> {
            // AT-20. Never above the bound, unless original quality was
            // asked for.
            &&& !original_quality ==> (max_dimension matches Some(bound) && to.width <= bound
                && to.height
                <= bound)
            // AT-21. Left at its size exactly when nothing asks for less.
            &&& to.width == width && to.height == height <==> original_quality || (
            max_dimension matches Some(bound) && width <= bound && height
                <= bound)
            // AT-21. Scaled: the long edge is the bound, and the short edge
            // the nearest whole number of pixels.
            &&& !original_quality ==> (max_dimension matches Some(bound) ==> (width > bound
                || height > bound ==> {
                &&& width >= height ==> to.width == bound && nearest_short(
                    to.height as int,
                    height as int,
                    width as int,
                    bound as int,
                )
                &&& width < height ==> to.height == bound && nearest_short(
                    to.width as int,
                    width as int,
                    height as int,
                    bound as int,
                )
            }))
        },
{
    if width == 0 || height == 0 {
        return Err(ScaleRefusal::Empty);
    }
    if original_quality {
        return Ok(Pixels { width, height });
    }
    match max_dimension {
        None => Err(ScaleRefusal::Unread),
        Some(0) => Err(ScaleRefusal::Zero),
        Some(bound) => {
            let size = bounded_size(width, height, bound);
            proof {
                if width >= height && width > bound {
                    lemma_at21_the_rounding(height as int, width as int, bound as int);
                }
                if width < height && height > bound {
                    lemma_at21_the_rounding(width as int, height as int, bound as int);
                }
            }
            Ok(size)
        },
    }
}

/// AT-20, AT-21. The size of an image with pixels under a bound that was
/// read and is not 0, without original quality.
fn bounded_size(width: u32, height: u32, bound: u32) -> (size: Pixels)
    requires
        width > 0,
        height > 0,
        bound > 0,
    ensures
        Ok::<Pixels, ScaleRefusal>(size) == spec_scaled_size(width, height, Some(bound), false),
{
    if width <= bound && height <= bound {
        Pixels { width, height }
    } else if width >= height {
        Pixels { width: bound, height: scaled_short(height, width, bound) }
    } else {
        Pixels { width: scaled_short(width, height, bound), height: bound }
    }
}

/// AT-21. The short edge of an image of `short` by `long` pixels whose long
/// edge becomes `bound`, as `spec_scaled_short` computes it. The product
/// is taken in 64 bits and the sum in 128, where neither wraps.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the quotient is at most `short`, a `u32`, which the proof shows"
)]
fn scaled_short(short: u32, long: u32, bound: u32) -> (scaled: u32)
    requires
        0 < short <= long,
        0 < bound < long,
    ensures
        scaled as int == spec_scaled_short(short as int, long as int, bound as int),
{
    proof {
        assert(short as int * bound as int <= 0xffff_ffff * 0xffff_ffff) by (nonlinear_arith)
            requires
                0 <= short <= 0xffff_ffff,
                0 <= bound <= 0xffff_ffff,
        ;
        assert(2 * (short as int * bound as int) == 2 * short as int * bound as int)
            by (nonlinear_arith);
        lemma_at21_the_rounding(short as int, long as int, bound as int);
    }
    let product = u64::from(short) * u64::from(bound);
    let sum = 2 * u128::from(product) + u128::from(long);
    let nearest = sum / (2 * u128::from(long));
    if nearest < 1 {
        1
    } else {
        nearest as u32
    }
}

/// Decides the format a re-encoded image is written in. `transparent` is
/// whether any pixel of the image, as it is about to be written, is
/// transparent: whether an alpha sample of its eight-bit pixels is below
/// 255. For an image without an alpha channel it is `false`. `drawing` is
/// whether the image was drawn from an SVG (D1375), which stands on white and so
/// often has no transparent pixel; JPEG would blur its lines and letters.
///
/// - AT-32: lossless WebP exactly when a pixel is transparent or the image
///   is a drawing's, JPEG exactly when neither is so.
/// - AT-23: no precondition, no panic.
pub fn image_encoding(transparent: bool, drawing: bool) -> (encoding: Encoding)
    ensures
        encoding == spec_image_encoding(transparent, drawing),
        // AT-32. A drawing is WebP. Of any other, WebP with a transparent pixel
        // and JPEG without one.
        drawing ==> encoding is Webp,
        !drawing ==> (encoding is Webp <==> transparent),
        encoding is Jpeg <==> !transparent && !drawing,
{
    if transparent || drawing {
        Encoding::Webp
    } else {
        Encoding::Jpeg
    }
}

/// The type a re-encoded image is sent as, which
/// [`super::neutral_name`] names it by.
///
/// - AT-32: an image, of the type of the format it was written in:
///   `image/jpeg` for JPEG and `image/webp` for WebP, so its neutral name is
///   `image.jpg` or `image.webp`. Never `image/png`.
/// - AT-23: no precondition, no panic.
pub fn encoded_as(encoding: Encoding) -> (sniffed: Sniffed)
    ensures
        sniffed == spec_encoded_as(encoding),
        // AT-32. An image of the format's own type.
        sniffed.stem is Image,
        encoding is Jpeg <==> sniffed.mime == Some(MimeKey::Jpeg),
        encoding is Webp <==> sniffed.mime == Some(MimeKey::Webp),
{
    let mime = match encoding {
        Encoding::Jpeg => MimeKey::Jpeg,
        Encoding::Webp => MimeKey::Webp,
    };
    Sniffed { stem: Stem::Image, mime: Some(mime) }
}

/// AT-21. The rounding. For an image that is scaled, the short edge the
/// rule computes meets the literal statement, and it is the only number
/// that does. It is at least one pixel, no greater than the short edge it
/// came from, and no greater than the bound. A square stays square.
pub proof fn lemma_at21_the_rounding(short: int, long: int, bound: int)
    requires
        0 < short <= long,
        0 < bound < long,
    ensures
        nearest_short(spec_scaled_short(short, long, bound), short, long, bound),
        forall|other: int| #[trigger]
            nearest_short(other, short, long, bound) ==> other == spec_scaled_short(
                short,
                long,
                bound,
            ),
        1 <= spec_scaled_short(short, long, bound) <= short,
        spec_scaled_short(short, long, bound) <= bound,
        short == long ==> spec_scaled_short(short, long, bound) == bound,
{
    let x = 2 * short * bound + long;
    let d = 2 * long;
    let q = x / d;
    let r = x % d;
    vstd::arithmetic::div_mod::lemma_fundamental_div_mod(x, d);
    vstd::arithmetic::div_mod::lemma_mod_pos_bound(x, d);
    let scaled = spec_scaled_short(short, long, bound);
    // The quotient is not negative, and at most the short edge and the bound.
    assert(q <= short) by (nonlinear_arith)
        requires
            x == d * q + r,
            0 <= r,
            d == 2 * long,
            x == 2 * short * bound + long,
            0 < short,
            0 < bound < long,
    ;
    assert(q <= bound) by (nonlinear_arith)
        requires
            x == d * q + r,
            0 <= r,
            d == 2 * long,
            x == 2 * short * bound + long,
            0 < short <= long,
            0 < bound,
    ;
    // Any number that meets the literal statement is the quotient, or 1
    // when the quotient is 0 or 1.
    assert forall|other: int| #[trigger] nearest_short(other, short, long, bound) implies other
        == scaled by {
        assert(q <= other) by (nonlinear_arith)
            requires
                x == d * q + r,
                0 <= r,
                d == 2 * long,
                x == 2 * short * bound + long,
                2 * short * bound - long < 2 * other * long,
                0 < long,
        ;
        if other != 1 {
            assert(other <= q) by (nonlinear_arith)
                requires
                    x == d * q + r,
                    r < d,
                    d == 2 * long,
                    x == 2 * short * bound + long,
                    2 * other * long <= 2 * short * bound + long,
                    0 < long,
            ;
        }
    }
    // The number the rule computes meets the literal statement.
    assert(2 * short * bound - long < 2 * scaled * long) by (nonlinear_arith)
        requires
            x == d * q + r,
            r < d,
            d == 2 * long,
            x == 2 * short * bound + long,
            0 < long,
            q <= scaled,
    ;
    if q >= 1 {
        assert(2 * scaled * long <= 2 * short * bound + long) by (nonlinear_arith)
            requires
                x == d * q + r,
                0 <= r,
                d == 2 * long,
                x == 2 * short * bound + long,
                scaled == q,
        ;
    }
    if short == long {
        assert(q == bound) by (nonlinear_arith)
            requires
                x == d * q + r,
                0 <= r < d,
                d == 2 * long,
                x == 2 * long * bound + long,
                0 < long,
        ;
    }
}

/// AT-20, AT-21. No answer is larger than the image on either side, none
/// has an empty side, and none turns a wide image into a tall one or a tall
/// one into a wide one. Unless original quality was asked for, no answer
/// has a side above the bound. And with original quality the bound is not
/// looked at.
pub proof fn lemma_at20_never_larger_never_above_the_bound(
    width: u32,
    height: u32,
    max_dimension: Option<u32>,
    original_quality: bool,
)
    ensures
        spec_scaled_size(width, height, max_dimension, original_quality) matches Ok(to) ==> {
            &&& 1 <= to.width <= width
            &&& 1 <= to.height <= height
            &&& width >= height ==> to.width >= to.height
            &&& width <= height ==> to.width <= to.height
            &&& !original_quality ==> (max_dimension matches Some(bound) && to.width <= bound
                && to.height <= bound)
        },
        spec_scaled_size(width, height, max_dimension, true) == spec_scaled_size(
            width,
            height,
            None,
            true,
        ),
{
    if let Some(bound) = max_dimension {
        lemma_rounding_where_scaled(width, height, bound);
    }
}

/// The rounding lemma for the side an image is scaled by, under `bound`.
proof fn lemma_rounding_where_scaled(width: u32, height: u32, bound: u32)
    ensures
        width > 0 && height > 0 && bound > 0 && width >= height && width > bound ==> {
            &&& 1 <= spec_scaled_short(height as int, width as int, bound as int) <= height
            &&& spec_scaled_short(height as int, width as int, bound as int) <= bound
            &&& height == width ==> spec_scaled_short(height as int, width as int, bound as int)
                == bound
        },
        width > 0 && height > 0 && bound > 0 && width < height && height > bound ==> {
            &&& 1 <= spec_scaled_short(width as int, height as int, bound as int) <= width
            &&& spec_scaled_short(width as int, height as int, bound as int) <= bound
        },
{
    if width > 0 && height > 0 && bound > 0 {
        if width >= height && width > bound {
            lemma_at21_the_rounding(height as int, width as int, bound as int);
        }
        if width < height && height > bound {
            lemma_at21_the_rounding(width as int, height as int, bound as int);
        }
    }
}

/// A greater bound gives no shorter short edge.
proof fn lemma_scaled_short_grows(short: int, long: int, low: int, high: int)
    requires
        0 < short <= long,
        0 < low <= high < long,
    ensures
        spec_scaled_short(short, long, low) <= spec_scaled_short(short, long, high),
{
    assert(2 * short * low + long <= 2 * short * high + long) by (nonlinear_arith)
        requires
            0 < short,
            low <= high,
    ;
    vstd::arithmetic::div_mod::lemma_div_is_ordered(
        2 * short * low + long,
        2 * short * high + long,
        2 * long,
    );
}

/// AT-21. An image turned a quarter turn gets the answer turned: the rule
/// does not prefer one side.
pub proof fn lemma_at21_turned(
    width: u32,
    height: u32,
    max_dimension: Option<u32>,
    original_quality: bool,
)
    ensures
        spec_scaled_size(width, height, max_dimension, original_quality) matches Ok(to)
            ==> spec_scaled_size(height, width, max_dimension, original_quality) == Ok::<
            Pixels,
            ScaleRefusal,
        >(Pixels { width: to.height, height: to.width }),
        spec_scaled_size(width, height, max_dimension, original_quality) matches Err(why)
            ==> spec_scaled_size(height, width, max_dimension, original_quality) == Err::<
            Pixels,
            ScaleRefusal,
        >(why),
{
    if let Some(bound) = max_dimension {
        lemma_rounding_where_scaled(width, height, bound);
    }
}

/// AT-20. A greater bound never gives a smaller image, on either side.
pub proof fn lemma_at20_a_greater_bound_gives_no_less(width: u32, height: u32, low: u32, high: u32)
    requires
        low <= high,
    ensures
        spec_scaled_size(width, height, Some(low), false) matches Ok(small) ==> (spec_scaled_size(
            width,
            height,
            Some(high),
            false,
        ) matches Ok(large) && small.width <= large.width && small.height <= large.height),
{
    lemma_rounding_where_scaled(width, height, low);
    lemma_rounding_where_scaled(width, height, high);
    if width > 0 && height > 0 && low > 0 {
        if width >= height && width > high {
            lemma_scaled_short_grows(height as int, width as int, low as int, high as int);
        }
        if width < height && height > high {
            lemma_scaled_short_grows(width as int, height as int, low as int, high as int);
        }
    }
}

/// AT-20, AT-21, AT-23 in values, at the default bound of 2048 and at
/// small ones. 4000 by 3000 becomes 2048 by 1536, and turned, 1536 by 2048.
/// An image within the bound keeps its size, one at the bound too. 6000 by
/// 4000 gives 1365.33 and so 1365. 4096 by 2731 gives 1365.5, and the half
/// goes up. 5 by 3 under a bound of 2 gives 1.2 and so 1, and 4 by 3 gives
/// 1.5 and so 2. 8 by 4 under a bound of 5 gives 2.5 and so 3: the half
/// goes up to an odd number too. A strip of 16384 by 1 keeps one row. 5000
/// by 4999 becomes a square. With original quality the size is the image's
/// own, read bound or not. Without it an unread bound and a bound of 0
/// refuse, and an image without pixels is refused first.
pub proof fn lemma_at21_cases()
    ensures
        spec_scaled_size(4000, 3000, Some(2048u32), false) == Ok::<Pixels, ScaleRefusal>(
            Pixels { width: 2048, height: 1536 },
        ),
        spec_scaled_size(3000, 4000, Some(2048u32), false) == Ok::<Pixels, ScaleRefusal>(
            Pixels { width: 1536, height: 2048 },
        ),
        spec_scaled_size(1920, 1080, Some(2048u32), false) == Ok::<Pixels, ScaleRefusal>(
            Pixels { width: 1920, height: 1080 },
        ),
        spec_scaled_size(2048, 2048, Some(2048u32), false) == Ok::<Pixels, ScaleRefusal>(
            Pixels { width: 2048, height: 2048 },
        ),
        spec_scaled_size(6000, 4000, Some(2048u32), false) == Ok::<Pixels, ScaleRefusal>(
            Pixels { width: 2048, height: 1365 },
        ),
        spec_scaled_size(4096, 2731, Some(2048u32), false) == Ok::<Pixels, ScaleRefusal>(
            Pixels { width: 2048, height: 1366 },
        ),
        spec_scaled_size(5, 3, Some(2u32), false) == Ok::<Pixels, ScaleRefusal>(
            Pixels { width: 2, height: 1 },
        ),
        spec_scaled_size(4, 3, Some(2u32), false) == Ok::<Pixels, ScaleRefusal>(
            Pixels { width: 2, height: 2 },
        ),
        spec_scaled_size(8, 4, Some(5u32), false) == Ok::<Pixels, ScaleRefusal>(
            Pixels { width: 5, height: 3 },
        ),
        spec_scaled_size(16384, 1, Some(2048u32), false) == Ok::<Pixels, ScaleRefusal>(
            Pixels { width: 2048, height: 1 },
        ),
        spec_scaled_size(5000, 4999, Some(2048u32), false) == Ok::<Pixels, ScaleRefusal>(
            Pixels { width: 2048, height: 2048 },
        ),
        spec_scaled_size(4000, 3000, Some(2048u32), true) == Ok::<Pixels, ScaleRefusal>(
            Pixels { width: 4000, height: 3000 },
        ),
        spec_scaled_size(4000, 3000, None, true) == Ok::<Pixels, ScaleRefusal>(
            Pixels { width: 4000, height: 3000 },
        ),
        spec_scaled_size(4000, 3000, None, false) == Err::<Pixels, ScaleRefusal>(
            ScaleRefusal::Unread,
        ),
        spec_scaled_size(4000, 3000, Some(0u32), false) == Err::<Pixels, ScaleRefusal>(
            ScaleRefusal::Zero,
        ),
        spec_scaled_size(0, 3000, Some(2048u32), true) == Err::<Pixels, ScaleRefusal>(
            ScaleRefusal::Empty,
        ),
        spec_scaled_size(0, 3000, None, false) == Err::<Pixels, ScaleRefusal>(ScaleRefusal::Empty),
{
    assert((2 * 3000 * 2048 + 4000) / (2 * 4000) == 1536) by (compute_only);
    assert((2 * 4000 * 2048 + 6000) / (2 * 6000) == 1365) by (compute_only);
    assert((2 * 2731 * 2048 + 4096) / (2 * 4096) == 1366) by (compute_only);
    assert((2 * 3 * 2 + 5) / (2 * 5) == 1) by (compute_only);
    assert((2 * 3 * 2 + 4) / (2 * 4) == 2) by (compute_only);
    assert((2 * 4 * 5 + 8) / (2 * 8) == 3) by (compute_only);
    assert((2 * 1 * 2048 + 16384) / (2 * 16384) == 0) by (compute_only);
    assert((2 * 4999 * 2048 + 5000) / (2 * 5000) == 2048) by (compute_only);
}

/// AT-32 in values. An image with a transparent pixel is written as
/// lossless WebP and sent as `image.webp`; one without is written as JPEG
/// and sent as `image.jpg`, unless it is a drawing's, which is WebP either way.
pub proof fn lemma_at32_formats()
    ensures
        spec_image_encoding(true, false) == Encoding::Webp,
        spec_image_encoding(false, false) == Encoding::Jpeg,
        spec_image_encoding(true, true) == Encoding::Webp,
        spec_image_encoding(false, true) == Encoding::Webp,
        spec_encoded_as(Encoding::Webp) == (Sniffed {
            stem: Stem::Image,
            mime: Some(MimeKey::Webp),
        }),
        spec_encoded_as(Encoding::Jpeg) == (Sniffed {
            stem: Stem::Image,
            mime: Some(MimeKey::Jpeg),
        }),
        spec_neutral(spec_encoded_as(spec_image_encoding(true, false))) == "image.webp"@,
        spec_neutral(spec_encoded_as(spec_image_encoding(false, false))) == "image.jpg"@,
        spec_neutral(spec_encoded_as(spec_image_encoding(false, true))) == "image.webp"@,
{
    reveal_strlit("image");
    reveal_strlit("webp");
    reveal_strlit("jpg");
    reveal_strlit("image.webp");
    reveal_strlit("image.jpg");
    assert(spec_neutral(spec_encoded_as(Encoding::Webp)) =~= "image.webp"@);
    assert(spec_neutral(spec_encoded_as(Encoding::Jpeg)) =~= "image.jpg"@);
}

/// AT-32, from the type sent back to the pixels, for an image that is no
/// drawing's. A re-encoded image is sent
/// as `image/jpeg` exactly when none of its pixels is transparent and as
/// `image/webp` exactly when one is; it is an image either way, and never
/// `image/png`, which AT-22 sent until D85. Two images get one format
/// exactly when they agree on whether a pixel is transparent.
pub proof fn lemma_at32_jpeg_only_without_a_transparent_pixel(transparent: bool, other: bool)
    ensures
        spec_encoded_as(spec_image_encoding(transparent, false)).stem is Image,
        spec_encoded_as(spec_image_encoding(transparent, false)).mime == Some(MimeKey::Jpeg)
            <==> !transparent,
        spec_encoded_as(spec_image_encoding(transparent, false)).mime == Some(MimeKey::Webp)
            <==> transparent,
        spec_encoded_as(spec_image_encoding(transparent, false)).mime != Some(MimeKey::Png),
        spec_image_encoding(transparent, false) == spec_image_encoding(other, false)
            <==> transparent == other,
{
}

/// AT-32, D1375. The picture of a drawing is sent as `image/webp`, whether or not
/// a pixel of it is transparent.
pub proof fn lemma_at32_a_drawing_is_webp(transparent: bool)
    ensures
        spec_encoded_as(spec_image_encoding(transparent, true)) == (Sniffed {
            stem: Stem::Image,
            mime: Some(MimeKey::Webp),
        }),
{
}

} // verus!
