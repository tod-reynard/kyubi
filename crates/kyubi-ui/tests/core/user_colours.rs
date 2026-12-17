// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the colour a sender gets (component 42 of verification.md,
//! UC-1 to UC-4), from the shell that draws it, by neither Verus role
//! ([D77](../../../../docs/architecture.md#decision-records)). The hues are
//! known before the colours are: each colour is made from its hue, so no
//! second hue formula is checked against the first.

use kyubi_core::rich_text::Rgb;
use kyubi_core::theme::user_colour;

/// The pure colour of a hue that is a multiple of 60 degrees, darkened and
/// greyed by `low` and `high`, which keep the hue.
fn of_hue(sixth: u32, low: u8, high: u8) -> Rgb {
    let (r, g, b) = match sixth {
        0 => (high, low, low),
        1 => (high, high, low),
        2 => (low, high, low),
        3 => (low, high, high),
        4 => (low, low, high),
        _ => (high, low, high),
    };
    Rgb {
        red: r,
        green: g,
        blue: b,
    }
}

/// Every seed below two turns, over every list of three of the six hues:
/// the nearest round the wheel, the first of two as near.
#[test]
fn a_sender_gets_the_nearest_hue() {
    for list in 0..6 * 6 * 6_u32 {
        let hues = [list % 6, list / 6 % 6, list / 36];
        let colours = [
            of_hue(hues[0], 0, 255),
            of_hue(hues[1], 90, 200),
            of_hue(hues[2], 13, 14),
        ];
        for seed in 0..720_u32 {
            let apart = |sixth: u32| {
                let one_way = (seed % 360).abs_diff(sixth * 60);
                one_way.min(360 - one_way)
            };
            // `min_by_key` gives the first of several as near.
            let nearest = (0..3).min_by_key(|at| hues.get(*at).map(|sixth| apart(*sixth)));
            assert_eq!(
                user_colour(seed.into(), &colours),
                nearest,
                "seed {seed} over {hues:?}"
            );
        }
    }
}

#[test]
fn no_colours_give_none_and_a_grey_counts_as_red() {
    assert_eq!(user_colour(7, &[]), None);
    let grey = Rgb {
        red: 80,
        green: 80,
        blue: 80,
    };
    let colours = [of_hue(3, 0, 255), grey];
    assert_eq!(user_colour(10, &colours), Some(1));
    assert_eq!(user_colour(170, &colours), Some(0));
}
