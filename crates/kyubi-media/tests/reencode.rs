// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The independent test of the size and the format of a re-encoded image
//! (component 17 of verification.md, AT-20, AT-21, AT-23 and AT-32), written
//! by neither Verus role ([D77](../../../docs/architecture.md#decision-records)).
//! Every expected value comes from step 5 and step 6 of the image pipeline
//! ([privacy-and-security.md, Images](../../../docs/privacy-and-security.md#images)),
//! the owner's answer to Q260 (D85) and TODO.md's item "The size and format
//! of a re-encoded image", never from the specification's functions. The
//! rounding is worked out here in exact fractions, as the distance of each
//! whole number from the quotient, and not by the core's formula.
//!
//! What is not here: the parts that go through the real decoder and encoder
//! wait on `kyubi-media`'s re-encode calling the core, and that waits on
//! Q305 and Q306 (TODO.md).

use kyubi_core::attachment::{
    Encoding, MimeKey, Pixels, ScaleRefusal, Sniffed, Stem, encoded_as, image_encoding,
    neutral_name, scaled_size,
};

/// The short edge a scaled image gets: the whole number nearest to
/// `short * bound / long`, a half going upwards, and never below 1. The two
/// whole numbers either side of the quotient are compared by their distance
/// from it, in units of `1 / long`, so nothing is rounded on the way.
fn nearest_short(short: u32, long: u32, bound: u32) -> u32 {
    let numerator = u128::from(short) * u128::from(bound);
    let long = u128::from(long);
    let below = numerator / long;
    let above = below + 1;
    // Distances from the quotient, times `long`.
    let from_below = numerator - below * long;
    let from_above = above * long - numerator;
    let nearest = if from_above <= from_below {
        above
    } else {
        below
    };
    let nearest = nearest.max(1);
    u32::try_from(nearest).expect("the short edge is no longer than the bound")
}

/// What the design asks of one image: its size, or that it is refused, and
/// why.
fn expected(
    width: u32,
    height: u32,
    bound: Option<u32>,
    original_quality: bool,
) -> Result<Pixels, Option<ScaleRefusal>> {
    // An image without pixels has nothing to encode; which refusal it gets
    // is not the design's, so only that it is refused is checked.
    if width == 0 || height == 0 {
        return Err(None);
    }
    // Original quality keeps the image as it is (step 5, "unless the user
    // picks original quality"), so no bound is asked for (Q260 (2)).
    if original_quality {
        return Ok(Pixels { width, height });
    }
    // Q260 (2), confirmed in D85: a bound that cannot be read, or of 0,
    // refuses the image.
    let bound = match bound {
        None => return Err(Some(ScaleRefusal::Unread)),
        Some(0) => return Err(Some(ScaleRefusal::Zero)),
        Some(bound) => bound,
    };
    // "Downscale": an image already within the bound keeps its size.
    if width <= bound && height <= bound {
        return Ok(Pixels { width, height });
    }
    // Q260 (1): the long edge is the bound exactly, the short edge the
    // nearest whole pixel, a half upwards and never less than 1.
    if width >= height {
        Ok(Pixels {
            width: bound,
            height: nearest_short(height, width, bound),
        })
    } else {
        Ok(Pixels {
            width: nearest_short(width, height, bound),
            height: bound,
        })
    }
}

fn show(size: Result<Pixels, ScaleRefusal>) -> String {
    match size {
        Ok(Pixels { width, height }) => format!("{width}x{height}"),
        Err(ScaleRefusal::Empty) => "refused, empty".to_owned(),
        Err(ScaleRefusal::Unread) => "refused, bound unread".to_owned(),
        Err(ScaleRefusal::Zero) => "refused, bound 0".to_owned(),
    }
}

/// Asks the core about one image and compares its answer with the design's,
/// and with AT-20 said of the answer alone. Returns whether it was scaled.
fn check(width: u32, height: u32, bound: Option<u32>, original_quality: bool) -> bool {
    let answer = scaled_size(width, height, bound, original_quality);
    let case = format!(
        "{width}x{height} under {bound:?}, original quality {original_quality}: {}",
        show(answer)
    );
    match expected(width, height, bound, original_quality) {
        Ok(size) => assert_eq!(show(answer), show(Ok(size)), "{case}"),
        Err(None) => {
            let refused = answer.is_err();
            assert!(refused, "{case}");
        }
        Err(Some(refusal)) => assert_eq!(show(answer), show(Err(refusal)), "{case}"),
    }
    // AT-20 of the answer itself: unless original quality was asked for,
    // neither side is above the bound, and no answer comes without a bound.
    if let Ok(Pixels {
        width: to_width,
        height: to_height,
    }) = answer
    {
        assert!(to_width >= 1 && to_height >= 1, "{case}");
        if !original_quality {
            let bound = bound.expect("no size is answered without a bound");
            assert!(to_width <= bound && to_height <= bound, "{case}");
        }
        return (to_width, to_height) != (width, height);
    }
    false
}

/// Every width and height up to 40, the empty ones included, under every
/// bound up to 40, read and not, with and without original quality.
#[test]
fn at20_at21_at23_every_size_up_to_40_against_exact_fractions() {
    let mut scaled = 0_u32;
    let mut cases = 0_u32;
    for width in 0..=40 {
        for height in 0..=40 {
            let bounds = (0..=40).map(Some).chain([None]);
            for bound in bounds {
                for original_quality in [false, true] {
                    cases += 1;
                    if check(width, height, bound, original_quality) {
                        scaled += 1;
                    }
                }
            }
        }
    }
    assert_eq!(cases, 41 * 41 * 42 * 2);
    // The table reaches the scaling rule, not only the refusals.
    assert!(scaled > 10_000, "{scaled} scaled");
}

/// Sides around 16,384 (the bound's upper end since D85) and around the
/// largest a side can be, under bounds at both ends of their range and
/// beyond it.
#[test]
fn at20_at21_at23_sides_around_16384_and_the_largest() {
    let sides = [
        1,
        2,
        3,
        2047,
        2048,
        2049,
        16_383,
        16_384,
        16_385,
        32_768,
        u32::MAX / 2,
        u32::MAX - 1,
        u32::MAX,
    ];
    let bounds = [
        None,
        Some(0),
        Some(1),
        Some(2),
        Some(2048),
        Some(16_383),
        Some(16_384),
        Some(16_385),
        Some(u32::MAX - 1),
        Some(u32::MAX),
    ];
    let mut scaled = 0_u32;
    for width in sides {
        for height in sides {
            for bound in bounds {
                for original_quality in [false, true] {
                    if check(width, height, bound, original_quality) {
                        scaled += 1;
                    }
                }
            }
        }
    }
    assert!(scaled > 100, "{scaled} scaled");
}

/// The design's own cases, each worked out by hand from step 5 and Q260.
#[test]
fn at20_at21_at23_the_designs_cases() {
    let default = Some(2048);
    let cases: [(u32, u32, Option<u32>, bool, &str); 23] = [
        // A 4:3 photo, landscape and portrait: 3000 * 2048 / 4000 = 1536.
        (4000, 3000, default, false, "2048x1536"),
        (3000, 4000, default, false, "1536x2048"),
        // Within the bound, and at it: kept as it is ("downscale").
        (1920, 1080, default, false, "1920x1080"),
        (2048, 2048, default, false, "2048x2048"),
        (2048, 1, default, false, "2048x1"),
        // A square above the bound: both edges become the bound.
        (4096, 4096, default, false, "2048x2048"),
        // 3072 * 2048 / 4608 = 1365.33..., down to 1365.
        (4608, 3072, default, false, "2048x1365"),
        // 3 * 2048 / 4096 = 1.5, a half: upwards, to 2.
        (4096, 3, default, false, "2048x2"),
        // 1 * 2048 / 4096 = 0.5, a half: upwards, to 1.
        (4096, 1, default, false, "2048x1"),
        // A thin strip: 1 * 2048 / 100000 = 0.02, at least one pixel.
        (100_000, 1, default, false, "2048x1"),
        (1, 100_000, default, false, "1x2048"),
        // A panorama: 100 * 2048 / 10000 = 20.48, down to 20.
        (10_000, 100, default, false, "2048x20"),
        // Original quality keeps the size, with or without a bound.
        (4000, 3000, default, true, "4000x3000"),
        (4000, 3000, None, true, "4000x3000"),
        (4000, 3000, Some(0), true, "4000x3000"),
        // A bound that could not be read, or of 0, refuses the image, even
        // one within any bound; neither is "no limit", and 2048 does not
        // stand in.
        (4000, 3000, None, false, "refused, bound unread"),
        (10, 10, None, false, "refused, bound unread"),
        (4000, 3000, Some(0), false, "refused, bound 0"),
        (1, 1, Some(0), false, "refused, bound 0"),
        // The bound's own range since D85 is 1 to 16384.
        (5, 3, Some(1), false, "1x1"),
        (16_385, 100, Some(16_384), false, "16384x100"),
        (16_384, 16_383, Some(16_384), false, "16384x16383"),
        (32_768, 16_383, Some(16_384), false, "16384x8192"),
    ];
    for (width, height, bound, original_quality, wanted) in cases {
        assert_eq!(
            show(scaled_size(width, height, bound, original_quality)),
            wanted,
            "{width}x{height} under {bound:?}, original quality {original_quality}"
        );
    }
}

/// AT-32: JPEG when no pixel is transparent, lossless WebP when one is
/// (step 6, D85), and each sent as its own type, so no output is a PNG.
#[test]
fn at32_both_formats_and_what_they_are_sent_as() {
    assert!(matches!(image_encoding(false), Encoding::Jpeg));
    assert!(matches!(image_encoding(true), Encoding::Webp));

    let jpeg = encoded_as(Encoding::Jpeg);
    let webp = encoded_as(Encoding::Webp);
    assert!(matches!(
        jpeg,
        Sniffed {
            stem: Stem::Image,
            mime: Some(MimeKey::Jpeg),
        }
    ));
    assert!(matches!(
        webp,
        Sniffed {
            stem: Stem::Image,
            mime: Some(MimeKey::Webp),
        }
    ));
    assert_eq!(neutral_name(jpeg), "image.jpg");
    assert_eq!(neutral_name(webp), "image.webp");

    // Through both functions, as the re-encode will ask them: an opaque
    // image is a JPEG and a transparent one a WebP, and neither is a PNG.
    for transparent in [false, true] {
        let sent_as = encoded_as(image_encoding(transparent));
        assert!(matches!(sent_as.stem, Stem::Image));
        assert!(!matches!(sent_as.mime, Some(MimeKey::Png)));
        let name = neutral_name(sent_as);
        if transparent {
            assert_eq!(name, "image.webp");
        } else {
            assert_eq!(name, "image.jpg");
        }
    }
}
