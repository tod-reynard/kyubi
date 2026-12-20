// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! A theme's identity palette grown from its anchors: component 47 of
//! [verification.md](../../../docs/verification.md), properties PX-1 to
//! PX-8 (D116, D117).
//!
//! A theme carries a few anchors, its own feel. When the theme allows it and
//! the user's switch is on, [`expand_palette`] adds to them colours of the
//! sRGB grid of step 5 that lie near the lightness and chroma the anchors
//! have at their hue, have at least the anchors' contrast on each of the
//! theme's four surfaces, and keep at least the theme's gap from every other
//! colour: each added colour is the one farthest from all colours before it,
//! until none is the gap away. Colours are compared in Oklab, computed here
//! in fixed point with integer cube roots, so every machine grows the same
//! palette and nothing is floating point.
//!
//! The contracts are stated against the specification functions of this
//! module and of [`crate::theme`] (the hue of UC-3 and BC-1's contrast), and
//! a second time in other terms: the D117 statements as clauses of their
//! own, and the lemmas at the end in values.
use crate::rich_text::Rgb;
#[cfg(verus_only)]
use crate::rich_text::{spec_linear, spec_luminance};
use crate::theme::ThemeColours;
#[cfg(verus_only)]
use crate::theme::{Need, spec_hue, spec_meets};
use vstd::prelude::*;

verus! {

/// PX-1. Whether `root` is the cube root of `x` rounded down: the largest
/// whole number whose cube is at most `x`.
pub closed spec fn spec_is_cube_root(x: int, root: int) -> bool {
    0 <= root && root * root * root <= x && x < (root + 1) * (root + 1) * (root + 1)
}

/// PX-1. The cube root of `x`, for `x` from 0, rounded down.
pub closed spec fn spec_cube_root(x: int) -> int {
    choose|root: int| spec_is_cube_root(x, root)
}

/// PX-1. Whether `root` is the square root of `x` rounded down.
pub closed spec fn spec_is_square_root(x: int, root: int) -> bool {
    0 <= root && root * root <= x && x < (root + 1) * (root + 1)
}

/// PX-1. The square root of `x`, for `x` from 0, rounded down.
pub closed spec fn spec_square_root(x: int) -> int {
    choose|root: int| spec_is_square_root(x, root)
}

/// PX-1. `x` divided by `unit` and rounded to the nearest whole number, a
/// half up. `unit` is positive, and the division of a negative `x` rounds
/// toward minus infinity before the half is added.
pub closed spec fn spec_round(x: int, unit: int) -> int {
    (x + unit / 2) / unit
}

/// PX-1. A colour's cone responses `l`, `m` and `s` before their cube roots,
/// in units of 10^-18: Ottosson's Oklab matrix M1, in ten-thousand-millionths,
/// over HS-7's linear values of the channels, in ten-thousandths.
pub closed spec fn spec_lms(colour: Rgb) -> (int, int, int) {
    let r = spec_linear(colour.red as int);
    let g = spec_linear(colour.green as int);
    let b = spec_linear(colour.blue as int);
    (
        10_000 * (4_122_214_708 * r + 5_363_355_650 * g + 514_459_929 * b),
        10_000 * (2_119_034_982 * r + 6_806_995_457 * g + 1_073_969_566 * b),
        10_000 * (883_024_619 * r + 2_817_188_376 * g + 6_299_787_005 * b),
    )
}

/// PX-1. A colour in Oklab, as lightness `L`, `a` and `b`, in millionths:
/// the cube roots of the cone responses rounded down, in millionths, through
/// Ottosson's matrix M2, in ten-thousand-millionths, each rounded to the
/// nearest millionth. White is about (1,000,000, 0, 0) and black (0, 0, 0).
pub closed spec fn spec_lab(colour: Rgb) -> (int, int, int) {
    let (l, m, s) = spec_lms(colour);
    let l = spec_cube_root(l);
    let m = spec_cube_root(m);
    let s = spec_cube_root(s);
    (
        spec_round(2_104_542_553 * l + 7_936_177_850 * m - 40_720_468 * s, 10_000_000_000),
        spec_round(19_779_984_951 * l - 24_285_922_050 * m + 4_505_937_099 * s, 10_000_000_000),
        spec_round(259_040_371 * l + 7_827_717_662 * m - 8_086_757_660 * s, 10_000_000_000),
    )
}

/// PX-1. A colour's Oklab lightness, in millionths.
pub closed spec fn spec_lightness(colour: Rgb) -> int {
    spec_lab(colour).0
}

/// PX-1. A colour's Oklab chroma, the length of its (`a`, `b`), in
/// millionths, rounded down.
pub closed spec fn spec_chroma(colour: Rgb) -> int {
    let (_, a, b) = spec_lab(colour);
    spec_square_root(a * a + b * b)
}

/// PX-5. The square of the Oklab distance of two colours, in
/// millionths squared.
pub closed spec fn spec_distance2(one: Rgb, other: Rgb) -> int {
    let (l1, a1, b1) = spec_lab(one);
    let (l2, a2, b2) = spec_lab(other);
    (l1 - l2) * (l1 - l2) + (a1 - a2) * (a1 - a2) + (b1 - b2) * (b1 - b2)
}

/// PX-4. The number of colours of the sRGB grid of step 5: 52 values a
/// channel, 0, 5, ..., 255.
pub open spec fn spec_grid_len() -> int {
    140_608
}

/// PX-4. The colour at place `n` of the grid, red slowest and blue fastest:
/// place 0 is black, 51 is blue, 52 is (0, 5, 0), 2,704 is (5, 0, 0) and
/// 140,607 is white.
pub closed spec fn spec_grid(n: int) -> Rgb {
    Rgb {
        red: (5 * (n / 2_704)) as u8,
        green: (5 * (n / 52 % 52)) as u8,
        blue: (5 * (n % 52)) as u8,
    }
}

/// PX-4. The least chroma of an added colour, 0.03 in millionths: a colour
/// paler than that is nearly grey and has no hue to be told by.
pub open spec fn spec_least_chroma() -> int {
    30_000
}

/// PX-6. The most colours an expanded palette holds.
pub open spec fn spec_most_colours() -> int {
    512
}

/// How a theme bounds the growth of its palette from its anchors (D117).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Expansion {
    /// Whether the theme lets its palette grow at all.
    pub allowed: bool,
    /// How far an added colour's Oklab lightness may lie from the anchors'
    /// at its hue, in millionths: 70,000 in the built-in themes.
    pub lightness_band: u32,
    /// How far its Oklab chroma may lie from the anchors' at its hue, in
    /// millionths: 50,000 in the built-in themes.
    pub chroma_band: u32,
    /// The least Oklab distance of an added colour from every other colour
    /// of the palette, in millionths: 40,000 in the built-in themes.
    pub gap: u32,
}

/// PX-5. The square of the gap an added colour keeps, in millionths
/// squared; a gap of 0 counts as one millionth, so that no colour is added
/// twice.
pub closed spec fn spec_gap2(bounds: Expansion) -> int {
    if bounds.gap == 0 {
        1
    } else {
        bounds.gap as int * bounds.gap as int
    }
}

/// PX-2. Whether the palette grows: the theme allows it, the user's switch
/// is on, and there are anchors, fewer than the most colours a palette may
/// hold.
pub closed spec fn spec_expanding(anchors: Seq<Rgb>, bounds: Expansion, on: bool) -> bool {
    bounds.allowed && on && 0 < anchors.len() < spec_most_colours()
}

/// PX-4. How far back round the wheel hue `to` lies from hue `from`, in
/// hundredths of a degree: 0 when they are the same, and less than a turn.
pub closed spec fn spec_back(from: int, to: int) -> int {
    (from - to) % 36_000
}

/// PX-4. How far ahead round the wheel hue `to` lies from hue `from`: more
/// than 0 and at most a turn, a whole turn when they are the same.
pub closed spec fn spec_ahead(from: int, to: int) -> int {
    let ahead = (to - from) % 36_000;
    if ahead == 0 {
        36_000
    } else {
        ahead
    }
}

/// PX-4. Whether the anchor point at `i` is the one at or before hue `h`:
/// none lies a shorter way back, and none before it in the list as short.
/// A point is (hue, lightness, chroma).
pub closed spec fn spec_is_before(points: Seq<(int, int, int)>, h: int, i: int) -> bool {
    &&& 0 <= i < points.len()
    &&& forall|j: int|
        0 <= j < points.len() ==> spec_back(h, points[i].0) <= spec_back(
            h,
            (#[trigger] points[j]).0,
        )
    &&& forall|j: int|
        0 <= j < i ==> spec_back(h, points[i].0) < spec_back(h, (#[trigger] points[j]).0)
}

/// PX-4. Whether the anchor point at `i` is the one after hue `h`: none lies
/// a shorter way ahead, and none before it in the list as short.
pub closed spec fn spec_is_after(points: Seq<(int, int, int)>, h: int, i: int) -> bool {
    &&& 0 <= i < points.len()
    &&& forall|j: int|
        0 <= j < points.len() ==> spec_ahead(h, points[i].0) <= spec_ahead(
            h,
            (#[trigger] points[j]).0,
        )
    &&& forall|j: int|
        0 <= j < i ==> spec_ahead(h, points[i].0) < spec_ahead(h, (#[trigger] points[j]).0)
}

/// The absolute value of `x`.
pub closed spec fn spec_abs(x: int) -> int {
    if x >= 0 {
        x
    } else {
        -x
    }
}

/// PX-4. Whether a lightness and a chroma at hue `h` lie within the bands
/// around the anchors' curve: the lightness and chroma of the anchor points
/// either side of `h`, the one at or before it and the one after it,
/// interpolated by hue. With `p` the way back to the one before and `span`
/// the way from it to the one after, the curve's lightness is
/// `L_a + p (L_b - L_a) / span`; the comparison is multiplied out by `span`,
/// so nothing is rounded. Points must not be empty.
pub closed spec fn spec_within_band(
    points: Seq<(int, int, int)>,
    h: int,
    lightness: int,
    chroma: int,
    lightness_band: int,
    chroma_band: int,
) -> bool {
    let a = points[choose|i: int| spec_is_before(points, h, i)];
    let b = points[choose|i: int| spec_is_after(points, h, i)];
    let p = spec_back(h, a.0);
    let span = p + spec_ahead(h, b.0);
    &&& spec_abs(lightness * span - a.1 * span - p * (b.1 - a.1)) <= lightness_band * span
    &&& spec_abs(chroma * span - a.2 * span - p * (b.2 - a.2)) <= chroma_band * span
}

/// PX-4. The anchors as points: each one's hue (UC-3), Oklab lightness and
/// chroma.
pub closed spec fn spec_anchor_points(anchors: Seq<Rgb>) -> Seq<(int, int, int)> {
    anchors.map_values(|c: Rgb| (spec_hue(c), spec_lightness(c), spec_chroma(c)))
}

/// PX-4. Whether `colour` has at least the contrast `anchor` has against
/// `surface`: WCAG's ratio (L1 + 0.05) / (L2 + 0.05) of the colour and the
/// surface is at least the anchor's, over HS-7's luminance, multiplied out.
pub closed spec fn spec_as_contrasting(colour: Rgb, anchor: Rgb, surface: Rgb) -> bool {
    let c = spec_luminance(colour) + 5_000_000;
    let a = spec_luminance(anchor) + 5_000_000;
    let s = spec_luminance(surface) + 5_000_000;
    let (c_light, c_dark) = if c >= s {
        (c, s)
    } else {
        (s, c)
    };
    let (a_light, a_dark) = if a >= s {
        (a, s)
    } else {
        (s, a)
    };
    c_light * a_dark >= a_light * c_dark
}

/// PX-4. The four surfaces of BC-2 a colour is drawn on.
pub closed spec fn spec_surfaces(theme: ThemeColours) -> Seq<Rgb> {
    seq![theme.background, theme.surface, theme.surface_raised, theme.overlay]
}

/// PX-4. Whether `colour` has on `surface` at least the contrast of the
/// anchor with the least there: at least that of some anchor.
pub closed spec fn spec_above_floor_on(anchors: Seq<Rgb>, colour: Rgb, surface: Rgb) -> bool {
    exists|a: int| 0 <= a < anchors.len() && spec_as_contrasting(colour, anchors[a], surface)
}

/// PX-4. Whether a colour may be added: its chroma is at least 0.03, its
/// lightness and chroma lie within the theme's bands around the anchors'
/// curve at its hue, and on each surface it has at least the contrast of the
/// anchor with the least there.
pub closed spec fn spec_candidate(
    anchors: Seq<Rgb>,
    theme: ThemeColours,
    bounds: Expansion,
    colour: Rgb,
) -> bool {
    &&& spec_chroma(colour) >= spec_least_chroma()
    &&& spec_within_band(
        spec_anchor_points(anchors),
        spec_hue(colour),
        spec_lightness(colour),
        spec_chroma(colour),
        bounds.lightness_band as int,
        bounds.chroma_band as int,
    )
    &&& forall|s: int|
        0 <= s < 4 ==> spec_above_floor_on(anchors, colour, #[trigger] spec_surfaces(theme)[s])
}

/// PX-6. The square of the distance from `colour` to the nearest colour of
/// `colours`; 0 for no colours.
pub closed spec fn spec_nearest2(colours: Seq<Rgb>, colour: Rgb) -> int
    decreases colours.len(),
{
    if colours.len() == 0 {
        0
    } else {
        let last = spec_distance2(colours.last(), colour);
        if colours.len() == 1 {
            last
        } else {
            let rest = spec_nearest2(colours.drop_last(), colour);
            if rest <= last {
                rest
            } else {
                last
            }
        }
    }
}

/// PX-6. Whether the grid's colour at `n` is the one added after the
/// colours `before`: it may be added, no colour that may be added is farther
/// from its nearest colour of `before`, none before it in the grid is as
/// far, and it is at least the gap from every colour of `before`.
pub closed spec fn spec_is_pick(
    anchors: Seq<Rgb>,
    theme: ThemeColours,
    bounds: Expansion,
    before: Seq<Rgb>,
    n: int,
) -> bool {
    &&& 0 <= n < spec_grid_len()
    &&& spec_candidate(anchors, theme, bounds, spec_grid(n))
    &&& spec_nearest2(before, spec_grid(n)) >= spec_gap2(bounds)
    &&& forall|m: int|
        0 <= m < spec_grid_len() && spec_candidate(anchors, theme, bounds, #[trigger] spec_grid(m))
            ==> spec_nearest2(before, spec_grid(m)) <= spec_nearest2(before, spec_grid(n))
    &&& forall|m: int|
        0 <= m < n && spec_candidate(anchors, theme, bounds, #[trigger] spec_grid(m))
            ==> spec_nearest2(before, spec_grid(m)) < spec_nearest2(before, spec_grid(n))
}

/// PX-6. Whether the colour at place `k` of `out` is the pick after the
/// colours before it.
pub closed spec fn spec_added_by_pick(
    anchors: Seq<Rgb>,
    theme: ThemeColours,
    bounds: Expansion,
    out: Seq<Rgb>,
    k: int,
) -> bool {
    exists|n: int|
        spec_is_pick(anchors, theme, bounds, out.subrange(0, k), n) && out[k] == spec_grid(n)
}

/// PX-2, PX-3, PX-6. Whether `out` is the palette grown from `anchors`:
/// the anchors unchanged when the palette does not grow; else the anchors,
/// then each colour the pick after the ones before it, until the palette
/// holds the most colours it may or no colour that may be added is the gap
/// from all of it.
pub closed spec fn spec_expansion(
    anchors: Seq<Rgb>,
    theme: ThemeColours,
    bounds: Expansion,
    on: bool,
    out: Seq<Rgb>,
) -> bool {
    if !spec_expanding(anchors, bounds, on) {
        out == anchors
    } else {
        &&& anchors.len() <= out.len() <= spec_most_colours()
        &&& out.subrange(0, anchors.len() as int) == anchors
        &&& forall|k: int|
            anchors.len() <= k < out.len() ==> #[trigger] spec_added_by_pick(
                anchors,
                theme,
                bounds,
                out,
                k,
            )
        &&& out.len() < spec_most_colours() ==> forall|m: int|
            0 <= m < spec_grid_len() && spec_candidate(
                anchors,
                theme,
                bounds,
                #[trigger] spec_grid(m),
            ) ==> spec_nearest2(out, spec_grid(m)) < spec_gap2(bounds)
    }
}

/// Grows a theme's palette from its anchors (D116, D117), at theme load.
/// `anchors` is the theme's list of anchor colours, `theme` its colours (of
/// which the four surfaces count), `bounds` what the theme allows, and `on`
/// the user's switch for it.
///
/// - PX-1: colours are compared in Oklab in fixed point.
/// - PX-2: the anchors come back unchanged unless the theme allows growth,
///   the switch is on, and there are anchors, fewer than 512.
/// - PX-3: the anchors are the palette's first colours, in their order.
/// - PX-4: an added colour is of the grid of step 5, of chroma at least
///   0.03, within the theme's bands around the anchors' lightness and chroma
///   at its hue, and on each surface it meets every contrast need (BC-1)
///   that all the anchors meet there.
/// - PX-5: an added colour is at least the theme's gap from every other.
/// - PX-6: each added colour is the one farthest from all before it, the
///   first in the grid of those as far; the palette holds at most 512.
/// - PX-7: below 512, every colour that may be added is within the gap of
///   one of the palette's.
/// - PX-8: the function has no precondition and never panics.
pub fn expand_palette(anchors: &[Rgb], theme: &ThemeColours, bounds: Expansion, on: bool) -> (out:
    Vec<Rgb>)
    ensures
// PX-2, PX-3 and PX-6: the palette grown.

        spec_expansion(anchors@, *theme, bounds, on, out@),
        // PX-2 in literal terms.
        !(bounds.allowed && on) ==> out@ == anchors@,
        anchors@.len() == 0 ==> out@.len() == 0,
        anchors@.len() >= 512 ==> out@ == anchors@,
        // PX-3 in literal terms.
        anchors@.len() <= out@.len(),
        forall|k: int| 0 <= k < anchors@.len() ==> #[trigger] out@[k] == anchors@[k],
        // PX-6: at most 512, unless the anchors alone are more.
        anchors@.len() < 512 ==> out@.len() <= 512,
        // PX-4: every added colour is of the grid of step 5,
        forall|k: int|
            anchors@.len() <= k < out@.len() ==> (#[trigger] out@[k]).red % 5 == 0 && out@[k].green
                % 5 == 0 && out@[k].blue % 5 == 0,
        // of chroma at least 0.03,
        forall|k: int|
            anchors@.len() <= k < out@.len() ==> spec_chroma(#[trigger] out@[k]) >= 30_000,
        // within the bands at its hue,
        forall|k: int|
            anchors@.len() <= k < out@.len() ==> spec_within_band(
                spec_anchor_points(anchors@),
                spec_hue(#[trigger] out@[k]),
                spec_lightness(out@[k]),
                spec_chroma(out@[k]),
                bounds.lightness_band as int,
                bounds.chroma_band as int,
            ),
        // and on each surface meets each contrast need (BC-1) that every
        // anchor meets there.
        forall|k: int, s: int, need: Need|
            anchors@.len() <= k < out@.len() && 0 <= s < 4 && (forall|a: int|
                0 <= a < anchors@.len() ==> spec_meets(anchors@[a], spec_surfaces(*theme)[s], need))
                ==> #[trigger] spec_meets(out@[k], spec_surfaces(*theme)[s], need),
        // PX-5: every added colour is at least the gap from every colour
        // before it, anchors included.
        forall|i: int, j: int|
            0 <= i < j < out@.len() && anchors@.len() <= j ==> spec_distance2(
                #[trigger] out@[i],
                #[trigger] out@[j],
            ) >= spec_gap2(bounds),
        // PX-6, farthest first: each added colour is no farther from the
        // colours before it than the one added before it was.
        forall|k: int|
            anchors@.len() <= k && k + 1 < out@.len() ==> spec_nearest2(
                out@.subrange(0, k),
                #[trigger] out@[k],
            ) >= spec_nearest2(out@.subrange(0, k + 1), out@[k + 1]),
        // PX-7: while the palette may grow, every colour that may be added
        // is within the gap of one of its colours.
        spec_expanding(anchors@, bounds, on) && out@.len() < 512 ==> forall|m: int|
            0 <= m < spec_grid_len() && spec_candidate(
                anchors@,
                *theme,
                bounds,
                #[trigger] spec_grid(m),
            ) ==> exists|i: int|
                0 <= i < out@.len() && spec_distance2(out@[i], spec_grid(m)) < spec_gap2(bounds),
{
    // A stub (D71): the verus-prover writes the body. It grows nothing and
    // drops the anchors, which the contract refuses for any anchor.
    let _ = (anchors, theme, bounds, on);
    Vec::new()
}

/// PX-1, in values: cube roots and square roots of a few numbers, rounded
/// down, the cube root of 10^18 among them, which white's cone responses
/// are close to.
pub proof fn lemma_px1_roots_in_values()
    ensures
        spec_cube_root(0) == 0,
        spec_cube_root(7) == 1,
        spec_cube_root(8) == 2,
        spec_cube_root(26) == 2,
        spec_cube_root(27) == 3,
        spec_cube_root(1_000_000_000_000_000_000) == 1_000_000,
        spec_cube_root(999_999_999_999_999_999) == 999_999,
        spec_square_root(0) == 0,
        spec_square_root(15) == 3,
        spec_square_root(16) == 4,
        spec_square_root(1_000_000_000_000) == 1_000_000,
{
}

/// PX-1, in values: the Oklab of black is (0, 0, 0), and of white, red,
/// green and blue within a thousandth of the reference values Ottosson's
/// matrices give in floating point, (1, 0, 0), (0.627955, 0.224863,
/// 0.125846), (0.866440, -0.233885, 0.179499) and (0.452014, -0.032457,
/// -0.311528); of the mid grey (128, 128, 128) and of (200, 100, 50) and
/// (30, 60, 90), whose channels the transfer function and every coefficient
/// reach, within a thousandth of (0.599871, 0, 0), (0.613838, 0.100451,
/// 0.100742) and (0.348209, -0.021718, -0.060113). A grey has a chroma below
/// a thousandth.
pub proof fn lemma_px1_the_primaries_in_values()
    ensures
        spec_abs(spec_lab(Rgb { red: 128, green: 128, blue: 128 }).0 - 599_871) <= 1_000,
        spec_abs(spec_lab(Rgb { red: 200, green: 100, blue: 50 }).0 - 613_838) <= 1_000,
        spec_abs(spec_lab(Rgb { red: 200, green: 100, blue: 50 }).1 - 100_451) <= 1_000,
        spec_abs(spec_lab(Rgb { red: 200, green: 100, blue: 50 }).2 - 100_742) <= 1_000,
        spec_abs(spec_lab(Rgb { red: 30, green: 60, blue: 90 }).0 - 348_209) <= 1_000,
        spec_abs(spec_lab(Rgb { red: 30, green: 60, blue: 90 }).1 + 21_718) <= 1_000,
        spec_abs(spec_lab(Rgb { red: 30, green: 60, blue: 90 }).2 + 60_113) <= 1_000,
        spec_lab(Rgb { red: 0, green: 0, blue: 0 }) == (0int, 0int, 0int),
        spec_abs(spec_lab(Rgb { red: 255, green: 255, blue: 255 }).0 - 1_000_000) <= 1_000,
        spec_abs(spec_lab(Rgb { red: 255, green: 255, blue: 255 }).1) <= 1_000,
        spec_abs(spec_lab(Rgb { red: 255, green: 255, blue: 255 }).2) <= 1_000,
        spec_abs(spec_lab(Rgb { red: 255, green: 0, blue: 0 }).0 - 627_955) <= 1_000,
        spec_abs(spec_lab(Rgb { red: 255, green: 0, blue: 0 }).1 - 224_863) <= 1_000,
        spec_abs(spec_lab(Rgb { red: 255, green: 0, blue: 0 }).2 - 125_846) <= 1_000,
        spec_abs(spec_lab(Rgb { red: 0, green: 255, blue: 0 }).0 - 866_440) <= 1_000,
        spec_abs(spec_lab(Rgb { red: 0, green: 255, blue: 0 }).1 + 233_885) <= 1_000,
        spec_abs(spec_lab(Rgb { red: 0, green: 255, blue: 0 }).2 - 179_499) <= 1_000,
        spec_abs(spec_lab(Rgb { red: 0, green: 0, blue: 255 }).0 - 452_014) <= 1_000,
        spec_abs(spec_lab(Rgb { red: 0, green: 0, blue: 255 }).1 + 32_457) <= 1_000,
        spec_abs(spec_lab(Rgb { red: 0, green: 0, blue: 255 }).2 + 311_528) <= 1_000,
        spec_chroma(Rgb { red: 128, green: 128, blue: 128 }) < 1_000,
{
}

/// PX-4, in values: the grid's first and last colours, and the steps of each
/// channel.
pub proof fn lemma_px4_the_grid_in_values()
    ensures
        spec_grid(0) == (Rgb { red: 0, green: 0, blue: 0 }),
        spec_grid(51) == (Rgb { red: 0, green: 0, blue: 255 }),
        spec_grid(52) == (Rgb { red: 0, green: 5, blue: 0 }),
        spec_grid(2_704) == (Rgb { red: 5, green: 0, blue: 0 }),
        spec_grid(140_607) == (Rgb { red: 255, green: 255, blue: 255 }),
        spec_grid(140_606) == (Rgb { red: 255, green: 255, blue: 250 }),
{
}

/// PX-4, in values: the band around two anchor points, one at red's hue
/// (lightness 0.5, chroma 0.1) and one at cyan's (0.7, 0.2). Half way
/// between them either way round the curve is at (0.6, 0.15); at an
/// anchor's own hue it is the anchor's; one point alone gives the same
/// curve at every hue; and of two points at one hue the first counts.
pub proof fn lemma_px4_band_cases()
    ensures
        spec_within_band(spec_two_points(), 9_000, 670_000, 150_000, 70_000, 50_000),
        spec_within_band(spec_two_points(), 9_000, 530_000, 100_000, 70_000, 50_000),
        !spec_within_band(spec_two_points(), 9_000, 670_001, 150_000, 70_000, 50_000),
        !spec_within_band(spec_two_points(), 9_000, 600_000, 99_999, 70_000, 50_000),
        spec_within_band(spec_two_points(), 27_000, 600_000, 150_000, 0, 0),
        !spec_within_band(spec_two_points(), 27_000, 600_001, 150_000, 0, 0),
        spec_within_band(spec_two_points(), 0, 500_000, 100_000, 0, 0),
        spec_within_band(spec_two_points(), 18_000, 700_000, 200_000, 0, 0),
        spec_within_band(spec_two_points(), 4_500, 550_000, 125_000, 0, 0),
        spec_within_band(seq![(12_000int, 600_000int, 120_000int)], 30_000, 600_000, 120_000, 0, 0),
        spec_within_band(seq![(12_000int, 600_000int, 120_000int)], 12_000, 600_000, 120_000, 0, 0),
        !spec_within_band(
            seq![(12_000int, 600_000int, 120_000int)],
            30_000,
            600_000,
            120_001,
            0,
            0,
        ),
        spec_within_band(spec_twin_points(), 0, 400_000, 100_000, 0, 0),
        !spec_within_band(spec_twin_points(), 0, 600_000, 100_000, 0, 0),
{
}

/// Two anchor points for `lemma_px4_band_cases`: red's hue at lightness 0.5
/// and chroma 0.1, cyan's at 0.7 and 0.2.
pub closed spec fn spec_two_points() -> Seq<(int, int, int)> {
    seq![(0int, 500_000int, 100_000int), (18_000int, 700_000int, 200_000int)]
}

/// Two anchor points of one hue for `lemma_px4_band_cases`.
pub closed spec fn spec_twin_points() -> Seq<(int, int, int)> {
    seq![(0int, 400_000int, 100_000int), (0int, 600_000int, 100_000int)]
}

/// PX-4, BC-1: a colour at least as contrasting on a surface as an anchor
/// meets every need the anchor meets there.
pub proof fn lemma_px4_as_contrasting_meets_what_the_anchor_meets(
    colour: Rgb,
    anchor: Rgb,
    surface: Rgb,
    need: Need,
)
    requires
        spec_as_contrasting(colour, anchor, surface),
        spec_meets(anchor, surface, need),
    ensures
        spec_meets(colour, surface, need),
{
}

/// PX-4, in values: the floor on a surface is the anchor with the least
/// contrast there, not the most. With black and white as anchors, a mid grey
/// is above the floor on white, where white itself has none; with black
/// alone it is not. With no anchors nothing is above it.
pub proof fn lemma_px4_floor_is_the_least_anchor()
    ensures
        spec_above_floor_on(
            seq![Rgb { red: 0, green: 0, blue: 0 }, Rgb { red: 255, green: 255, blue: 255 }],
            Rgb { red: 128, green: 128, blue: 128 },
            Rgb { red: 255, green: 255, blue: 255 },
        ),
        !spec_above_floor_on(
            seq![Rgb { red: 0, green: 0, blue: 0 }],
            Rgb { red: 128, green: 128, blue: 128 },
            Rgb { red: 255, green: 255, blue: 255 },
        ),
        !spec_above_floor_on(
            Seq::<Rgb>::empty(),
            Rgb { red: 0, green: 0, blue: 0 },
            Rgb { red: 255, green: 255, blue: 255 },
        ),
{
}

/// PX-4, in values: on white, black is as contrasting as any colour and
/// white as none but white; on black, white is as contrasting as any colour;
/// a colour is as contrasting as itself.
pub proof fn lemma_px4_contrast_cases(colour: Rgb)
    ensures
        spec_as_contrasting(
            Rgb { red: 0, green: 0, blue: 0 },
            colour,
            Rgb { red: 255, green: 255, blue: 255 },
        ),
        spec_as_contrasting(
            Rgb { red: 255, green: 255, blue: 255 },
            colour,
            Rgb { red: 0, green: 0, blue: 0 },
        ),
        spec_as_contrasting(colour, colour, Rgb { red: 0, green: 0, blue: 0 }),
        !spec_as_contrasting(
            Rgb { red: 255, green: 255, blue: 255 },
            Rgb { red: 0, green: 0, blue: 0 },
            Rgb { red: 255, green: 255, blue: 255 },
        ),
{
}

} // verus!
