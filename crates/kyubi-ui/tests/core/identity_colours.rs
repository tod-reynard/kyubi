// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of identity colours (component 42 of verification.md, UC-10 to
//! UC-13) and of the palette's growth (component 47, PX-2 to PX-6), from
//! the shell that draws them, by neither Verus role
//! ([D77](../../../../docs/architecture.md#decision-records)). The growth is
//! checked in floating point, by Oklab and WCAG's ratio written here from
//! their published formulas, apart from the core's fixed point: a grown
//! colour is held to the gap and the anchors' contrast floor within the
//! difference of the two arithmetics.

use kyubi_core::identity::{
    FocusMark, Frame, Paint, Palette, can_frame, element_paint, focus_frame, identity_colour,
    mark_drawn,
};
use kyubi_core::palette::{Expansion, expand_palette};
use kyubi_core::rich_text::Rgb;
use kyubi_core::theme::{ThemeColours, user_colour};
use proptest::prelude::*;

/// A colour's Oklab lightness, a and b (Ottosson's formulas, in floating
/// point).
fn oklab(colour: Rgb) -> [f64; 3] {
    let linear = |c: u8| {
        let c = f64::from(c) / 255.;
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let (red, green, blue) = (
        linear(colour.red),
        linear(colour.green),
        linear(colour.blue),
    );
    let long = (0.412_221_470_8 * red + 0.536_335_565_0 * green + 0.051_445_992_9 * blue).cbrt();
    let medium = (0.211_903_498_2 * red + 0.680_699_545_7 * green + 0.107_396_956_6 * blue).cbrt();
    let short = (0.088_302_461_9 * red + 0.281_718_837_6 * green + 0.629_978_700_5 * blue).cbrt();
    [
        0.210_454_255_3 * long + 0.793_617_785 * medium - 0.004_072_046_8 * short,
        1.977_998_495_1 * long - 2.428_592_205 * medium + 0.450_593_709_9 * short,
        0.025_904_037_1 * long + 0.782_771_766_2 * medium - 0.808_675_766 * short,
    ]
}

fn distance(one: Rgb, other: Rgb) -> f64 {
    let (a, b) = (oklab(one), oklab(other));
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn chroma(colour: Rgb) -> f64 {
    let [_, a, b] = oklab(colour);
    a.hypot(b)
}

/// WCAG 2's contrast ratio of two colours.
fn ratio(one: Rgb, other: Rgb) -> f64 {
    let luminance = |c: Rgb| {
        let channel = |v: u8| {
            let v = f64::from(v) / 255.;
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(c.red) + 0.7152 * channel(c.green) + 0.0722 * channel(c.blue)
    };
    let (a, b) = (luminance(one), luminance(other));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

const fn rgb(hex: u32) -> Rgb {
    let [_, red, green, blue] = hex.to_be_bytes();
    Rgb { red, green, blue }
}

/// A theme of `surfaces`, its other colours black, which the growth does
/// not read.
fn theme(surfaces: [Rgb; 4]) -> ThemeColours {
    let [background, surface, surface_raised, overlay] = surfaces;
    let black = rgb(0);
    ThemeColours {
        background,
        surface,
        surface_raised,
        overlay,
        text: black,
        text_muted: black,
        text_disabled: black,
        link: black,
        focus_ring: black,
        border: black,
        accent: black,
        hint_label_text: black,
        hint_label_background: black,
    }
}

/// `kyubi-light`'s anchors and surfaces.
fn light() -> (Vec<Rgb>, ThemeColours) {
    let anchors = [
        0x009c_3535,
        0x0075_5902,
        0x003b_6e09,
        0x0012_702a,
        0x0000_6b6b,
        0x003d_58a8,
        0x0070_4699,
        0x008c_3b78,
    ];
    let surfaces = [0x00e7_ecec, 0x00f7_f9f9, 0x00ff_ffff, 0x00ff_ffff];
    (anchors.map(rgb).to_vec(), theme(surfaces.map(rgb)))
}

const BUILT_IN: Expansion = Expansion {
    allowed: true,
    lightness_band: 70_000,
    chroma_band: 50_000,
    gap: 40_000,
};

/// The two arithmetics differ by well under 0.001 per colour (0.0006 at
/// most over the grid in the specifier's model), so a distance by under
/// twice that.
const SLACK: f64 = 0.002;

/// What PX-3 to PX-6 promise of a grown palette, checked in floating point.
fn check_growth(anchors: &[Rgb], theme: &ThemeColours, bounds: Expansion, out: &[Rgb]) {
    assert!(out.len() >= anchors.len() && out.len() <= 512.max(anchors.len()));
    assert_eq!(out.get(..anchors.len()), Some(anchors), "PX-3");
    let surfaces = [
        theme.background,
        theme.surface,
        theme.surface_raised,
        theme.overlay,
    ];
    let gap = f64::from(bounds.gap) / 1e6;
    for (k, added) in out.iter().enumerate().skip(anchors.len()) {
        assert!(
            added.red % 5 == 0 && added.green % 5 == 0 && added.blue % 5 == 0,
            "PX-4 grid"
        );
        assert!(chroma(*added) >= 0.03 - SLACK, "PX-4 least chroma");
        for surface in surfaces {
            let floor = anchors
                .iter()
                .map(|a| ratio(*a, surface))
                .fold(f64::INFINITY, f64::min);
            assert!(
                ratio(*added, surface) >= floor * (1. - 1e-3),
                "PX-4 floor: colour {k}"
            );
        }
        for (j, other) in out.iter().enumerate() {
            if j != k {
                assert!(
                    distance(*added, *other) >= gap - SLACK,
                    "PX-5: colours {k} and {j}"
                );
            }
        }
    }
}

/// The built-in light theme grows to the 76 colours both models of the
/// core gave (2026-12-20), each held to PX-3 to PX-6.
#[test]
fn the_light_theme_grows_within_its_bounds() {
    let (anchors, theme) = light();
    let out = expand_palette(&anchors, &theme, BUILT_IN, true);
    assert_eq!(out.len(), 76);
    check_growth(&anchors, &theme, BUILT_IN, &out);
}

/// PX-2: no growth unless the theme allows it and the switch is on.
#[test]
fn no_growth_unless_the_theme_allows_it_and_the_switch_is_on() {
    let (anchors, theme) = light();
    let barred = Expansion {
        allowed: false,
        ..BUILT_IN
    };
    assert_eq!(expand_palette(&anchors, &theme, BUILT_IN, false), anchors);
    assert_eq!(expand_palette(&anchors, &theme, barred, true), anchors);
    assert_eq!(
        expand_palette(&[], &theme, BUILT_IN, true),
        Vec::<Rgb>::new()
    );
}

/// UC-10 and UC-11: an unexpanded palette takes the nearest hue, as
/// `user_colour` does, for every hue and level; an empty one gives none.
#[test]
fn an_unexpanded_palette_takes_the_nearest_hue() {
    let (anchors, _) = light();
    let palette = Palette::new(anchors.clone(), anchors.len());
    for seed in (0..92_160).step_by(7) {
        assert_eq!(
            identity_colour(seed, &palette),
            user_colour(seed, &anchors),
            "seed {seed}"
        );
    }
    assert_eq!(identity_colour(5, &Palette::new(Vec::new(), 0)), None);
}

/// UC-12 and UC-14, as a table written from D117, D493 and D414: a frame
/// only for the focused group of a centre of two or more, and every group of
/// the centre dimmed that has not the focus, by `Dim` alone.
#[test]
fn the_frame_of_every_case() {
    let marks = [
        FocusMark::Room,
        FocusMark::Accent,
        FocusMark::Neutral,
        FocusMark::Off,
        FocusMark::Dim,
        FocusMark::TabOnly,
    ];
    // Every combination of two facts, a mark and a room, for each count.
    for (facts, mark) in (0..4_u8).flat_map(|f| marks.map(|m| (f, m))) {
        let [in_centre, focused] = [1, 2].map(|bit| facts & bit != 0);
        for (groups, room) in (0..4_usize).flat_map(|g| [(g, None), (g, Some(42_u64))]) {
            let split = in_centre && groups >= 2;
            let want = match (mark, room) {
                (FocusMark::Dim, _) if in_centre && !focused => Frame::Dimmed,
                (FocusMark::TabOnly, _) if in_centre && !focused => Frame::Muted,
                _ if !split => Frame::Clear,
                (FocusMark::Off | FocusMark::Dim | FocusMark::TabOnly, _) => Frame::Clear,
                _ if !focused => Frame::Clear,
                (FocusMark::Accent, _) | (FocusMark::Room, None) => Frame::Accent,
                (FocusMark::Neutral, _) => Frame::Neutral,
                (FocusMark::Room, Some(seed)) => Frame::Identity(seed),
            };
            let got = focus_frame(in_centre, groups, focused, mark, room);
            assert!(got == want, "{facts:02b} {groups} {room:?}");
            let framed = !matches!(got, Frame::Clear | Frame::Dimmed | Frame::Muted);
            if in_centre && focused {
                assert_eq!(can_frame(mark, groups), framed, "{groups}");
            }
        }
    }
}

/// UC-14 in high contrast: a paler bar is no mark there (D400), dimming is
/// (D414), and every other mark is what it was.
#[test]
fn a_paler_bar_gives_way_to_a_frame() {
    for mark in [
        FocusMark::Room,
        FocusMark::Accent,
        FocusMark::Neutral,
        FocusMark::Off,
        FocusMark::Dim,
        FocusMark::TabOnly,
    ] {
        assert!(mark_drawn(mark, false) == mark);
        let high = if mark == FocusMark::TabOnly {
            FocusMark::Accent
        } else {
            mark
        };
        assert!(mark_drawn(mark, true) == high);
    }
}

/// UC-13: the identity colour only with the switch on and the seed known.
#[test]
fn the_paint_of_every_case() {
    assert!(element_paint(true, Some(9)) == Paint::Identity(9));
    assert!(element_paint(true, None) == Paint::Theme);
    assert!(element_paint(false, Some(9)) == Paint::Theme);
    assert!(element_paint(false, None) == Paint::Theme);
}

fn colour() -> impl Strategy<Value = Rgb> {
    any::<[u8; 3]>().prop_map(|[red, green, blue]| Rgb { red, green, blue })
}

proptest! {
    // Each case grows a palette over the whole grid, which takes a moment
    // in a debug build.
    #![proptest_config(ProptestConfig::with_cases(12))]

    /// PX-3 to PX-6 over random anchors, surfaces and bounds.
    #[test]
    fn a_random_theme_grows_within_its_bounds(
        anchors in proptest::collection::vec(colour(), 1..6),
        background in colour(),
        surface in colour(),
        lightness_band in 20_000_u32..120_000,
        chroma_band in 20_000_u32..120_000,
        gap in 30_000_u32..120_000,
    ) {
        let theme = theme([background, surface, surface, background]);
        let bounds = Expansion { allowed: true, lightness_band, chroma_band, gap };
        let out = expand_palette(&anchors, &theme, bounds, true);
        check_growth(&anchors, &theme, bounds, &out);
        let palette = Palette::new(out.clone(), anchors.len());
        for seed in [0, 1, 359, 360, 4_000, 92_159] {
            let place = identity_colour(seed, &palette);
            prop_assert!(place.is_some_and(|at| at < out.len()), "UC-11");
        }
    }
}
